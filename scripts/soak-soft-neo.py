#!/usr/bin/env python3
"""Active stress + soak test for FrameBridge Studio v1.5.4 Soft Neo-Brutalism refinement.

Runs 500 workspace switches, 100 Audio Studio open/close cycles, 100 dropdown cycles,
50 theme switches, 50 project switches, repeated TTS, agent cancellation, preview
playback and draft rendering, then an active soak (default 30 minutes) sampling PSS,
RSS, CPU, process count, file descriptors and GPU memory when available.
"""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import shutil
import sqlite3
import subprocess
import sys
import time

import numpy as np
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "test-artifacts/v1.1.0/scripts"))
from fb_native import App, Display, xdg_env  # noqa: E402
from e2e_common import seed_profile, seed_fixture_project  # noqa: E402

LIME = (213, 246, 138)
VIDEO = (216, 202, 255)
MEDIA = (189, 212, 255)
EFFECTS = (247, 175, 211)
NOW = "2026-12-23T00:00:00Z"


def load_rgb(path: pathlib.Path) -> np.ndarray:
    return np.array(Image.open(path).convert("RGB")).astype(int)


def color_boxes(img: np.ndarray, rgb, tol=10, region=None, min_area=120):
    x0, y0, x1, y1 = region if region else (0, 0, img.shape[1], img.shape[0])
    sub = img[y0:y1, x0:x1]
    mask = (
        (abs(sub[:, :, 0] - rgb[0]) <= tol)
        & (abs(sub[:, :, 1] - rgb[1]) <= tol)
        & (abs(sub[:, :, 2] - rgb[2]) <= tol)
    )
    active, finished = [], []
    for yy in range(mask.shape[0]):
        xs = np.where(mask[yy])[0]
        if len(xs) == 0:
            runs = []
        else:
            splits = np.where(np.diff(xs) > 1)[0] + 1
            runs = [(int(g[0]), int(g[-1])) for g in np.split(xs, splits) if len(g) >= 2]
        used = [False] * len(runs)
        new = []
        for b in active:
            matched, best = None, 0
            for i, (a, c) in enumerate(runs):
                if used[i]:
                    continue
                ov = min(b[1], c) - max(b[0], a)
                if ov > best and ov > 0.4 * min(b[1] - b[0] + 1, c - a + 1):
                    best, matched = ov, i
            if matched is not None:
                a, c = runs[matched]
                used[matched] = True
                b[0], b[1] = min(b[0], a), max(b[1], c)
                b[3] = yy
                new.append(b)
            else:
                finished.append(b)
        for i, (a, c) in enumerate(runs):
            if not used[i]:
                new.append([a, c, yy, yy])
        active = new
    finished.extend(active)
    out = []
    for b in finished:
        area = (b[1] - b[0] + 1) * (b[3] - b[2] + 1)
        if area >= min_area:
            out.append({
                "left": b[0] + x0, "top": b[2] + y0, "right": b[1] + x0, "bottom": b[3] + y0,
                "area": area, "cx": (b[0] + b[1]) // 2 + x0, "cy": (b[2] + b[3]) // 2 + y0,
            })
    return sorted(out, key=lambda b: -b["area"])


def gpu_vram_mb():
    try:
        out = subprocess.check_output(
            ["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"],
            text=True, timeout=3,
        ).strip().splitlines()
        return [int(x.strip()) for x in out if x.strip()]
    except Exception:
        return None


def process_tree(root_pid: int):
    children = {}
    root = None
    for path in pathlib.Path("/proc").glob("[0-9]*/stat"):
        try:
            prefix, tail = path.read_text().rsplit(") ", 1)
            pid_s, name = prefix.split(" (", 1)
            fields = tail.split()
            pid = int(pid_s)
            entry = (pid, name, int(fields[11]) + int(fields[12]))
            children.setdefault(int(fields[1]), []).append(entry)
            if pid == root_pid:
                root = entry
        except (OSError, ValueError, IndexError):
            continue
    if root is None:
        return []
    tree = [root]
    for pid, _, _ in tree:
        tree.extend(children.get(pid, []))
    return tree


def process_identity(pid: int):
    try:
        fields = pathlib.Path(f"/proc/{pid}/stat").read_text().rsplit(") ", 1)[1].split()
        return fields[19] if fields[0] != "Z" else None
    except (OSError, IndexError):
        return None


def surviving_workers(workers, grace=3):
    deadline = time.monotonic() + grace
    while True:
        live = [{"pid": pid, "name": name} for pid, name, started in workers
                if started is not None and process_identity(pid) == started]
        if not live or time.monotonic() >= deadline:
            return live
        time.sleep(0.1)


def proc_details(pid: int):
    try:
        smaps = pathlib.Path(f"/proc/{pid}/smaps_rollup").read_text()
        vals = dict(re.findall(r"^(Pss|Rss|Pss_Anon|Pss_File|Pss_Shmem):\s+(\d+)", smaps, re.M))
        pss, rss = int(vals.get("Pss", 0)), int(vals.get("Rss", 0))
    except OSError:
        vals = {}
        pss = rss = 0
    try:
        fds = len(list(pathlib.Path(f"/proc/{pid}/fd").iterdir()))
    except OSError:
        fds = 0
    return pss, rss, fds, {field.lower() + "_kib": int(vals[field])
                           for field in ("Pss_Anon", "Pss_File", "Pss_Shmem") if field in vals}


def socket_count(pid: int):
    try:
        sockets = 0
        for fd in pathlib.Path(f"/proc/{pid}/fd").iterdir():
            try:
                sockets += os.readlink(fd).startswith("socket:[")
            except FileNotFoundError:
                continue
        return sockets
    except OSError:
        return None


class Sampler:
    def __init__(self, app: App):
        self.app = app
        self.prev = {}

    def snapshot(self, label="", extra=None):
        tree = process_tree(self.app.proc.pid)
        rows = []
        current = {}
        clk = os.sysconf("SC_CLK_TCK")
        for pid, name, ticks in tree:
            pss, rss, fds, breakdown = proc_details(pid)
            cpu = None
            if pid in self.prev:
                dt, dticks = time.monotonic() - self.prev[pid][0], ticks - self.prev[pid][1]
                if dt > 0:
                    cpu = round(100.0 * dticks / clk / dt, 2)
            current[pid] = (time.monotonic(), ticks)
            try:
                state = pathlib.Path(f"/proc/{pid}/stat").read_text().rsplit(") ", 1)[1].split()[0]
            except (OSError, IndexError):
                state = None
            rows.append({"pid": pid, "name": name, "state": state, "pss_kib": pss,
                         "rss_kib": rss, "fds": fds, "sockets": socket_count(pid), "cpu_percent": cpu, **breakdown})
        self.prev = current
        out = {
            "time": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            "label": label,
            "runningRenders": self.app.db_query("SELECT count(*) FROM render_jobs WHERE status='running'")[0][0],
            "messages": self.app.db_query(
                "SELECT count(*), sum(length(content)), sum(length(logs_json)), "
                "sum(status IN ('running','awaiting_permission')) FROM messages"
            )[0],
            "total_pss_kib": sum(r["pss_kib"] for r in rows),
            "total_rss_kib": sum(r["rss_kib"] for r in rows),
            "total_fds": sum(r["fds"] for r in rows),
            "process_count": len(rows),
            "processes": rows,
            "gpu_vram_mb": gpu_vram_mb(),
        }
        if extra:
            out.update(extra)
        return out


def seed_model_zerotts(profile: pathlib.Path):
    user_db = pathlib.Path.home() / ".local/share/framebridge-rust-studio/framebridge.db"
    user_audio = pathlib.Path.home() / ".local/share/framebridge-rust-studio/audio"
    if not user_db.is_file():
        return False
    with sqlite3.connect(user_db.as_uri() + "?mode=ro", uri=True) as src:
        cols = [r[1] for r in src.execute("PRAGMA table_info(audio_models)")]
        row = src.execute("SELECT * FROM audio_models WHERE id='zerotts-vi-onnx'").fetchone()
    if not row:
        return False
    test_data = profile / "data/framebridge-rust-studio"
    (test_data / "audio").mkdir(parents=True, exist_ok=True)
    for sub in ("models", "runtimes"):
        link = test_data / "audio" / sub
        if not link.exists() and (user_audio / sub).is_dir():
            link.symlink_to(user_audio / sub, target_is_directory=True)
    with sqlite3.connect(str(test_data / "framebridge.db")) as dst:
        dst.execute(f"INSERT OR REPLACE INTO audio_models ({','.join(cols)}) VALUES ({','.join('?' for _ in cols)})", row)
        dst.commit()
    return True


def seed_second_project(env: dict):
    data = pathlib.Path(env["XDG_DATA_HOME"]) / "framebridge-rust-studio"
    src = data / "projects/package-fixture"
    dst = data / "projects/soak-second-project"
    if dst.exists():
        shutil.rmtree(dst)
    shutil.copytree(src, dst)
    mp4 = dst / "out/draft_fixture.mp4"
    with sqlite3.connect(data / "framebridge.db") as c:
        c.execute(
            "INSERT OR REPLACE INTO projects (id,name,root_path,engine_id,agent_profile_id,model_id,selected_skills_json,archived,template_id,created_at,updated_at,last_opened_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
            ("soak-second", "Second Soak Project With A Very Long Name", str(dst), "hyperframes", "prof-opencode", "opencode/nemotron-3.5-lightning-free", "[]", 0, "blank-hyperframes", NOW, NOW, NOW),
        )
        c.commit()


def seed_cancel_profile(env: dict):
    data = pathlib.Path(env["XDG_DATA_HOME"]) / "framebridge-rust-studio"
    db = data / "framebridge.db"
    options = {
        "versionArgs": ["--version"], "authArgs": [], "modelsArgs": [], "modelsPath": None,
        "completionPath": None, "sessionArg": None, "modelArg": None, "workingDirectory": None,
        "inputMode": "arg", "output": None, "timeoutSeconds": 55, "environment": {},
        "compatibleSkills": [], "terminalArgs": [], "modifiesFiles": False, "response": None, "rpc": None,
    }
    args = ["-c", "import sys,time; prompt=sys.argv[1]; print('Soak cancel agent: '+prompt,flush=True); time.sleep(30 if prompt=='hold-open' else 0)", "{prompt}"]
    with sqlite3.connect(db) as c:
        c.execute(
            "INSERT OR REPLACE INTO agent_profiles (id,name,adapter_kind,executable_path,args_json,input_mode,model_arg_flag,env_json,working_dir_override,timeout_secs,endpoint_url,secret_ref,default_model,last_used_model,manual_models_json,is_default,created_at,updated_at,adapter_options_json) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            ("soak-cancel", "Soak Cancel", "custom_cli", "/usr/bin/python3", json.dumps(args), "arg", None, "{}", None, 55, None, None, None, None, "[]", 0, NOW, NOW, json.dumps(options)),
        )
        c.commit()


class UI:
    def __init__(self, app: App, work: pathlib.Path):
        self.app = app
        self.work = work
        self.current = "studio"
        self.theme = "dark"

    def tab(self, name: str, pause=0.14):
        with_bot = {"dashboard": 450, "studio": 576, "script": 707, "editor": 838, "audio": 969}
        no_bot = {"dashboard": 469, "studio": 593, "script": 725, "editor": 855, "audio": 986}
        self.app.click((with_bot if self.current == "studio" else no_bot)[name], 35, pause=pause)
        self.current = name

    def right(self, name: str, pause=0.14):
        with_bot = {"theme": 1169, "lang": 1220, "terminal": 1239, "about": 1310, "settings": 1352, "bot": 1394}
        no_bot = {"theme": 1210, "lang": 1260, "terminal": 1281, "about": 1350, "settings": 1392}
        self.app.click((with_bot if self.current == "studio" else no_bot)[name], 35, pause=pause)

    def theme_mode(self):
        rows = self.app.db_query("SELECT value_json FROM app_preferences WHERE key='layout'")
        return json.loads(rows[0][0]).get("themeMode") if rows else None

    def ensure_dark(self):
        if self.current != "studio":
            self.tab("studio", pause=0.25)
        for _ in range(4):
            if self.theme_mode() == "dark":
                return
            self.right("theme", pause=0.25)
            time.sleep(0.25)

    def shot_rgb(self, name="probe.png"):
        path = self.work / name
        self.app.screenshot(path)
        return load_rgb(path)

    def select_agent(self, query: str):
        self.app.click(523, 761, pause=0.45)
        time.sleep(0.2)
        self.app.paste(query)
        time.sleep(0.35)
        self.app.key("Return")
        time.sleep(0.55)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("binary", type=pathlib.Path)
    ap.add_argument("out", type=pathlib.Path)
    ap.add_argument("--duration", type=int, default=1800)
    ap.add_argument("--display", type=int, default=190)
    ap.add_argument("--quick", action="store_true")
    ap.add_argument("--project-switches", type=int, default=50)
    ap.add_argument("--gentle", action="store_true", help="realistic-cadence active soak")
    args = ap.parse_args()
    binary = args.binary.resolve(strict=True)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    work = pathlib.Path(f"/tmp/fb-softneo-soak-{os.getpid()}")
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    if args.quick:
        counts = {"workspace": 6, "audio_toggle": 4, "dropdown": 4, "theme": 4, "project": 4}
        duration = min(args.duration, 20)
    else:
        counts = {"workspace": 500, "audio_toggle": 100, "dropdown": 100, "theme": 50, "project": args.project_switches}
        duration = args.duration
    report = {
        "binary": str(binary), "durationTargetSeconds": duration, "countsTarget": counts,
        "actions": {}, "samples": [], "stress": {}, "errors": [], "startedAt": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }
    profile = work / "profile"
    hf_cli = pathlib.Path.home() / ".config/HyperFrames/agent-cli/bin/hyperframes"
    with Display(args.display, "1700x1100x24"):
        env = xdg_env(profile, {**os.environ})
        if binary.suffix == ".AppImage":
            env.setdefault("APPIMAGE_EXTRACT_AND_RUN", "1")
        if hf_cli.is_file():
            env["FRAMEBRIDGE_HYPERFRAMES_CLI"] = str(hf_cli)
        boot = App([binary], env, work / "bootstrap.log")
        boot.start(timeout=90)
        time.sleep(1.2)
        boot.close_gracefully()
        seed_profile(env, opencode=True)
        report["zeroTtsSeeded"] = seed_model_zerotts(profile)
        seed_fixture_project(env, "Soak Fixture Project With A Long Project Name")
        seed_second_project(env)
        seed_cancel_profile(env)
        app = App([binary], env, work / "app.log")
        sampler = Sampler(app)
        try:
            app.start(timeout=90)
            app.resize(1440, 900)
            time.sleep(4.5)
            ui = UI(app, work)
            report["initial"] = sampler.snapshot("initial")
            actions = {"workspace_switch": 0, "audio_open_close": 0, "dropdown_open_close": 0, "theme_switch": 0, "project_switch": 0,
                       "tts_generations": 0, "agent_cancellations": 0, "preview_play_pauses": 0, "renders": 0, "soak_actions": 0}
            started = time.monotonic()

            # ---------- 500 workspace switches ----------
            ws_cycle = ["dashboard", "studio", "script", "editor", "audio"]
            t0 = time.monotonic()
            for i in range(counts["workspace"]):
                ui.tab(ws_cycle[i % len(ws_cycle)], pause=0.42 if ws_cycle[i % len(ws_cycle)] != "editor" else 0.65)
                actions["workspace_switch"] += 1
            report["stress"]["workspaceSwitch"] = {"count": actions["workspace_switch"], "seconds": round(time.monotonic() - t0, 2), "snapshot": sampler.snapshot("after-workspace")}

            # ensure studio for subsequent steps
            ui.tab("studio", pause=0.4)
            time.sleep(0.5)

            # ---------- 100 Audio Studio open/close ----------
            t0 = time.monotonic()
            for i in range(counts["audio_toggle"]):
                if ui.current != "studio":
                    ui.tab("studio", pause=0.2)
                ui.tab("audio", pause=0.45)
                ui.tab("studio", pause=0.45)
                actions["audio_open_close"] += 1
            report["stress"]["audioStudioToggle"] = {"count": actions["audio_open_close"], "seconds": round(time.monotonic() - t0, 2), "snapshot": sampler.snapshot("after-audio-toggle")}
            time.sleep(0.4)

            # ---------- 100 dropdown open/close ----------
            t0 = time.monotonic()
            for i in range(counts["dropdown"]):
                app.click(420, 799, pause=0.25)
                app.key("Escape", pause=0.25)
                actions["dropdown_open_close"] += 1
            report["stress"]["dropdown"] = {"count": actions["dropdown_open_close"], "seconds": round(time.monotonic() - t0, 2), "snapshot": sampler.snapshot("after-dropdown")}

            # ---------- 50 theme switches ----------
            t0 = time.monotonic()
            for i in range(counts["theme"]):
                ui.right("theme", pause=0.35)
                actions["theme_switch"] += 1
            ui.ensure_dark()
            time.sleep(0.5)
            report["stress"]["theme"] = {"count": actions["theme_switch"], "seconds": round(time.monotonic() - t0, 2), "snapshot": sampler.snapshot("after-theme")}

            # ---------- 50 project switches ----------
            t0 = time.monotonic()
            # Theme changes can leave a partially faded sidebar for several frames.
            stable_frames = 0
            for attempt in range(80):
                img = ui.shot_rgb("project-probe.png")
                boxes = color_boxes(img, (69, 64, 82), tol=5, region=(15, 247, 245, 850), min_area=1500)
                stable_frames = stable_frames + 1 if boxes else 0
                if stable_frames >= 5:
                    break
                time.sleep(0.25)
            if not boxes:
                raise RuntimeError("Sidebar selected project card not found")
            active_center = boxes[0]
            app.key("Escape", pause=0.8)
            bottom_click = (85, active_center["top"] + 94)
            for i in range(counts["project"]):
                # Selecting the bottom card flips the two projects to the top (ordered by last_opened_at),
                # so every click genuinely switches project.
                query = "SELECT id FROM projects ORDER BY last_opened_at DESC, updated_at DESC LIMIT 1"
                previous = app.db_query(query)
                for attempt in range(3):
                    if app.db_query(query) != previous:
                        break
                    app.click(*bottom_click, pause=0.7)
                    try:
                        app.wait_db(query, lambda rows: rows if rows and rows != previous else None, timeout=5)
                        break
                    except TimeoutError:
                        report.setdefault("missedClicks", []).append({"index":i, "attempt":attempt})
                        app.screenshot(out / f"project-timeout-{i}-{attempt}.png")
                        if attempt == 2:
                            raise
                actions["project_switch"] += 1
            # Make sure the fixture project (pkg-fixture) is active for the agent-cancel / render checks.
            for _ in range(4):
                top_row = app.db_query("SELECT id FROM projects ORDER BY last_opened_at DESC, updated_at DESC LIMIT 1")
                if top_row and top_row[0][0] == "pkg-fixture":
                    break
                app.click(*bottom_click, pause=0.25)
            report["activeProjectAfterSwitch"] = app.db_query("SELECT id FROM projects ORDER BY last_opened_at DESC, updated_at DESC LIMIT 1")
            ui.current = "studio"
            time.sleep(0.6)
            report["stress"]["projectSwitch"] = {"count": actions["project_switch"], "seconds": round(time.monotonic() - t0, 2), "firstCard": active_center, "snapshot": sampler.snapshot("after-project-switch")}

            # ---------- repeated preview playback ----------
            try:
                img = ui.shot_rgb("play-probe.png")
                play_boxes = color_boxes(img, LIME, tol=16, region=(650, 470, 1140, 620), min_area=80)
                if not play_boxes:
                    raise RuntimeError("preview play button not found")
                play = play_boxes[0]
                t0 = time.monotonic()
                for i in range(6 if not args.quick else 2):
                    app.click(play["cx"], play["cy"], pause=0.35)
                    app.click(play["cx"], play["cy"], pause=0.25)
                    actions["preview_play_pauses"] += 1
                report["stress"]["previewPlayback"] = {"count": actions["preview_play_pauses"], "seconds": round(time.monotonic() - t0, 2)}
            except Exception as exc:
                report["errors"].append({"stage": "preview", "error": f"{type(exc).__name__}: {exc}"})

            # ---------- repeated TTS generation (real local ZeroTTS) ----------
            tts_assets = []
            try:
                for i in range(3 if not args.quick else 1):
                    ui.tab("audio", pause=0.9)
                    app.click(100, 173, pause=0.6)  # TTS view
                    app.click(620, 193, pause=0.25)  # engine select
                    app.key("Home")
                    app.key("Return")
                    time.sleep(0.7)
                    app.click(600, 405, pause=0.2)
                    app.key("a", "Control_L", pause=0.1)
                    app.paste(f"Kiểm tra tổng hợp giọng nói lần {i + 1} trong bài kiểm tra bền bỉ.")
                    time.sleep(0.3)
                    before = app.db_query("SELECT COUNT(*) FROM audio_assets")[0][0]
                    img = ui.shot_rgb(f"tts-probe-{i}.png")
                    boxes = [b for b in color_boxes(img, LIME, tol=10, region=(250, 430, 1110, 640), min_area=1200) if (b["right"] - b["left"]) > 70 and (b["bottom"] - b["top"]) > 20]
                    if not boxes:
                        raise RuntimeError("Generate Speech button not found")
                    btn = sorted(boxes, key=lambda b: b["left"])[-1]
                    app.click(btn["cx"], btn["cy"], pause=0.25)
                    rows = app.wait_db(
                        "SELECT file_path,model_id,duration_ms FROM audio_assets ORDER BY created_at DESC LIMIT 1",
                        lambda r: r if app.db_query("SELECT COUNT(*) FROM audio_assets")[0][0] > before and r and r[0][0] and pathlib.Path(r[0][0]).is_file() else None,
                        timeout=60,
                    )
                    tts_assets.append({"path": rows[0][0], "model": rows[0][1], "durationMs": rows[0][2]})
                    actions["tts_generations"] += 1
                report["stress"]["tts"] = {"count": actions["tts_generations"], "assets": tts_assets}
            except Exception as exc:
                report["errors"].append({"stage": "tts", "error": f"{type(exc).__name__}: {exc}"})
            ui.tab("studio", pause=0.6)

            # ---------- repeated agent cancellation ----------
            cancel_results = []
            try:
                for i in range(3 if not args.quick else 1):
                    ui.select_agent("Soak Cancel")
                    before = app.db_query(
                        "SELECT COUNT(*) FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id='pkg-fixture' AND m.role='assistant'"
                    )[0][0]
                    app.click(450, 700, pause=0.2)
                    app.key("a", "Control_L")
                    app.paste("hold-open")
                    app.key("Return", "Control_L")
                    app.wait_db(
                        "SELECT COUNT(*) FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id='pkg-fixture' AND m.role='assistant'",
                        lambda rows: rows[0][0] > before, timeout=12,
                    )
                    time.sleep(0.8)
                    img = ui.shot_rgb(f"cancel-probe-{i}.png")
                    stop_boxes = color_boxes(img, EFFECTS, tol=20, region=(470, 805, 625, 880), min_area=120)
                    if stop_boxes:
                        app.click(stop_boxes[0]["cx"], stop_boxes[0]["cy"], pause=0.5)
                    else:
                        app.click(565, 841, pause=0.5)  # fallback
                    time.sleep(1.1)
                    row = app.db_query(
                        "SELECT status FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id='pkg-fixture' AND m.role='assistant' ORDER BY m.rowid DESC LIMIT 1"
                    )[0]
                    leftovers = []
                    for pid, name, _ in process_tree(app.proc.pid):
                        try:
                            cmd = pathlib.Path(f"/proc/{pid}/cmdline").read_bytes().replace(b"\0", b" ").decode("utf-8", "replace")
                        except OSError:
                            continue
                        if "hold-open" in cmd and pid != app.proc.pid:
                            leftovers.append({"pid": pid, "name": name})
                    cancel_results.append({"status": row[0], "orphans": leftovers})
                    actions["agent_cancellations"] += 1
                    ui.select_agent("OpenCode")
                report["stress"]["agentCancellation"] = {"count": actions["agent_cancellations"], "results": cancel_results}
            except Exception as exc:
                report["errors"].append({"stage": "agent_cancel", "error": f"{type(exc).__name__}: {exc}", "results": cancel_results})
                try:
                    ui.select_agent("OpenCode")
                except Exception:
                    pass
            ui.current = "studio"

            # ---------- repeated draft rendering through UI ----------
            renders = []
            try:
                for i in range(2 if not args.quick else 1):
                    ui.tab("studio", pause=0.4)
                    before = app.db_query("SELECT COUNT(*) FROM render_jobs")[0][0]
                    img = ui.shot_rgb(f"render-probe-{i}.png")
                    boxes = color_boxes(img, LIME, tol=45, region=(620, 76, 1150, 145), min_area=1200)
                    if not boxes:
                        raise RuntimeError("Render Draft button not found")
                    btn = boxes[0]
                    t_render = time.monotonic()
                    app.click(btn["cx"], btn["cy"], pause=0.4)
                    rows = app.wait_db(
                        "SELECT id,status,output_path,error FROM render_jobs ORDER BY started_at DESC LIMIT 1",
                        lambda r: r if app.db_query("SELECT COUNT(*) FROM render_jobs")[0][0] > before and r and r[0][1] not in ("running", "queued") else None,
                        timeout=120, interval=0.5,
                    )
                    renders.append({"status": rows[0][1], "output": rows[0][2], "error": rows[0][3], "seconds": round(time.monotonic() - t_render, 2)})
                    actions["renders"] += 1
                    if rows[0][1] not in ("completed", "success"):
                        break
                report["stress"]["rendering"] = {"count": actions["renders"], "jobs": renders}
            except Exception as exc:
                report["errors"].append({"stage": "render", "error": f"{type(exc).__name__}: {exc}", "jobs": renders})

            report["stress"]["postStressSnapshot"] = sampler.snapshot("post-stress")
            report["actions"] = actions
            ui.ensure_dark()

            # ---------- Active soak ----------
            soak_started = time.monotonic()
            last_sample = -1e9
            sample_interval = 10 if args.quick else 30
            step = 0
            while time.monotonic() - soak_started < duration:
                step += 1
                try:
                    if args.gentle:
                        ws_every, theme_every, dd_every, play_every = 10, 55, 60, 65
                    else:
                        ws_every, theme_every, dd_every, play_every = 4, 12, 12, 12
                    if step % ws_every == 1:
                        ws_cycle = ["dashboard", "studio", "script", "editor", "audio"]
                        ui.tab(ws_cycle[(step // ws_every) % len(ws_cycle)], pause=0.12)
                        actions["soak_actions"] += 1
                    elif step % theme_every == 2:
                        if ui.current != "studio":
                            ui.tab("studio", pause=0.12)
                        ui.right("theme", pause=0.35)
                        actions["soak_actions"] += 1
                    elif step % dd_every == 6:
                        if ui.current != "studio":
                            ui.tab("studio", pause=0.12)
                        app.click(420, 799, pause=0.1)
                        app.key("Escape", pause=0.1)
                        actions["soak_actions"] += 1
                    elif step % play_every == 10:
                        if ui.current != "studio":
                            ui.tab("studio", pause=0.12)
                        img = ui.shot_rgb("soak-play-probe.png")
                        play_boxes = color_boxes(img, LIME, tol=16, region=(650, 470, 1140, 620), min_area=80)
                        if play_boxes:
                            app.click(play_boxes[0]["cx"], play_boxes[0]["cy"], pause=0.25)
                            app.click(play_boxes[0]["cx"], play_boxes[0]["cy"], pause=0.2)
                            actions["soak_actions"] += 1
                except Exception as exc:
                    report["errors"].append({"stage": "soak_action", "error": f"{type(exc).__name__}: {exc}"})
                elapsed = time.monotonic() - soak_started
                if elapsed - last_sample >= sample_interval or not report["samples"]:
                    report["samples"].append({**sampler.snapshot("soak"), "elapsed_s": round(elapsed, 1)})
                    last_sample = elapsed
                time.sleep(max(0.05, min(1.0, duration - (time.monotonic() - soak_started))))
            report["samples"].append({**sampler.snapshot("soak-final"), "elapsed_s": round(time.monotonic() - soak_started, 1)})
            report["soakDurationSeconds"] = round(time.monotonic() - soak_started, 1)
            report["actions"] = actions
            # Snapshot identities before shutdown. After exit, children may be reparented.
            workers = [(pid, name, process_identity(pid))
                       for pid, name, _ in process_tree(app.proc.pid) if pid != app.proc.pid]
            report["exitStatus"] = app.close_gracefully()
            report["orphanProcesses"] = surviving_workers(workers)
        except Exception as exc:
            report["errors"].append({"stage": "fatal", "error": f"{type(exc).__name__}: {exc}"})
            try:
                report["exitStatus"] = app.close_gracefully()
            except Exception:
                app.proc.terminate()
        report["appLogTail"] = (work / "app.log").read_text(errors="replace")[-1500:] if (work / "app.log").exists() else ""

    # ---------- verdict ----------
    samples = report["samples"]
    if samples:
        first, last = samples[0], samples[-1]
        def core(s):
            rows = [p for p in s["processes"] if p["pid"] == app.proc.pid or p["name"].startswith("WebKit")]
            return sum(p["pss_kib"] for p in rows), sum(p["fds"] for p in rows), len(rows)
        c0, c1 = core(first), core(last)
        report["memory"] = {
            "firstPssMiB": round(first["total_pss_kib"] / 1024, 2),
            "lastPssMiB": round(last["total_pss_kib"] / 1024, 2),
            "deltaPssMiB": round((last["total_pss_kib"] - first["total_pss_kib"]) / 1024, 2),
            "maxPssMiB": round(max(s["total_pss_kib"] for s in samples) / 1024, 2),
            "coreFirstPssMiB": round(c0[0] / 1024, 2),
            "coreLastPssMiB": round(c1[0] / 1024, 2),
            "coreDeltaPssMiB": round((c1[0] - c0[0]) / 1024, 2),
            "coreFirstFds": c0[1], "coreLastFds": c1[1], "coreProcs": c1[2],
            "firstFds": first["total_fds"],
            "lastFds": last["total_fds"],
            "firstProcs": first["process_count"],
            "lastProcs": last["process_count"],
            "maxProcs": max(s["process_count"] for s in samples),
            "gpuVramMb": last.get("gpu_vram_mb"),
        }
    actions = report.get("actions", {})
    errors_ok = not report["errors"]
    checks = {
        "counts": all(actions.get(k, 0) >= v for k, v in {
            "workspace_switch": counts["workspace"], "audio_open_close": counts["audio_toggle"],
            "dropdown_open_close": counts["dropdown"], "theme_switch": counts["theme"], "project_switch": counts["project"],
            "tts_generations": 3 if not args.quick else 1, "agent_cancellations": 3 if not args.quick else 1,
            "preview_play_pauses": 6 if not args.quick else 2, "renders": 2 if not args.quick else 1,
        }.items()),
        "soakDuration": report.get("soakDurationSeconds", 0) >= duration - 1,
        "exitZero": report.get("exitStatus") == 0,
        "noErrors": errors_ok,
        "noOrphans": not report.get("orphanProcesses"),
        "noPersistentZombies": not any(
            {p["pid"] for p in a["processes"] if p["state"] == "Z"} &
            {p["pid"] for p in b["processes"] if p["state"] == "Z"}
            for a, b in zip(samples, samples[1:])
        ),
        "memoryStable": bool(samples) and (
            report["memory"]["coreDeltaPssMiB"] if args.gentle else report["memory"]["deltaPssMiB"]) < 100,
        "fdsStable": bool(samples) and abs(
            (report["memory"]["coreLastFds"] - report["memory"]["coreFirstFds"]) if args.gentle
            else (samples[-1]["total_fds"] - samples[0]["total_fds"])) <= 12,
    }
    report["verdict"] = checks
    report["pass"] = all(checks.values())
    report["finishedAt"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    (out / "soak-report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    print(json.dumps({"pass": report["pass"], "verdict": checks, "memory": report.get("memory"), "duration": report.get("soakDurationSeconds"), "errors": report["errors"][:4]}, indent=2, ensure_ascii=False))
    return 0 if report["pass"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
