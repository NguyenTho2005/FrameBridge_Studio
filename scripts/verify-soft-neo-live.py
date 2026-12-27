#!/usr/bin/env python3
"""Live E2E: real OpenCode ACP agent + FrameBridge broker tools + HyperFrames render.

Uses an isolated profile/XDG tree. Requires the installed ZeroTTS local model (read-only)
to avoid dependence on the external Edge TTS service during automated runs.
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

import gi  # noqa: E402
gi.require_version("Gdk", "3.0")
gi.require_version("GdkX11", "3.0")
from gi.repository import Gdk, GdkX11  # noqa: E402

LIME = (213, 246, 138)
SCRIPT = (255, 213, 129)


def load_rgb(path):
    return np.array(Image.open(path).convert("RGB")).astype(int)


def color_boxes(img, rgb, tol=10, region=None, min_area=200):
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
            out.append({"left": b[0] + x0, "top": b[2] + y0, "right": b[1] + x0, "bottom": b[3] + y0,
                        "area": area, "cx": (b[0] + b[1]) // 2 + x0, "cy": (b[2] + b[3]) // 2 + y0})
    return sorted(out, key=lambda b: -b["area"])


def seed_zerotts(profile: pathlib.Path):
    user_db = pathlib.Path.home() / ".local/share/framebridge-rust-studio/framebridge.db"
    user_audio = pathlib.Path.home() / ".local/share/framebridge-rust-studio/audio"
    with sqlite3.connect(user_db.as_uri() + "?mode=ro", uri=True) as src:
        cols = [r[1] for r in src.execute("PRAGMA table_info(audio_models)")]
        row = src.execute("SELECT * FROM audio_models WHERE id='zerotts-vi-onnx'").fetchone()
    if not row:
        raise RuntimeError("ZeroTTS local model is not installed on this host")
    test_data = profile / "data/framebridge-rust-studio"
    (test_data / "audio").mkdir(parents=True, exist_ok=True)
    for sub in ("models", "runtimes"):
        link = test_data / "audio" / sub
        if not link.exists():
            link.symlink_to(user_audio / sub, target_is_directory=True)
    with sqlite3.connect(str(test_data / "framebridge.db")) as dst:
        dst.execute(f"INSERT OR REPLACE INTO audio_models ({','.join(cols)}) VALUES ({','.join('?' for _ in cols)})", row)
        dst.execute("INSERT OR REPLACE INTO audio_settings(key,value_json,updated_at) VALUES('default_tts_model',?,datetime('now'))", (json.dumps("zerotts-vi-onnx"),))
        dst.commit()


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("binary", type=pathlib.Path)
    ap.add_argument("out", type=pathlib.Path)
    ap.add_argument("--display", type=int, default=197)
    ap.add_argument("--model", default="opencode/mimo-v2.6-flash-free")
    args = ap.parse_args()
    if not re.fullmatch(r"opencode/[a-z0-9.-]+-free", args.model):
        ap.error("This scenario requires a free OpenCode model")
    binary = args.binary.resolve(strict=True)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    work = pathlib.Path(f"/tmp/fb-softneo-live-{os.getpid()}")
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True, mode=0o700)
    report: dict = {"binary": str(binary), "checks": {}, "approvals": [], "startedAt": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}

    def check(name, ok, detail=None):
        report["checks"][name] = {"status": "PASS" if ok else "FAIL", "detail": detail}
        print(("PASS " if ok else "FAIL ") + name + (f" :: {str(detail)[:220]}" if detail is not None else ""), flush=True)

    profile = work / "profile"
    with Display(args.display, "1700x1100x24"):
        env = xdg_env(profile, {**os.environ})
        if binary.suffix == ".AppImage":
            env.setdefault("APPIMAGE_EXTRACT_AND_RUN", "1")
        hf_cli = pathlib.Path.home() / ".config/HyperFrames/agent-cli/bin/hyperframes"
        if hf_cli.is_file():
            env["FRAMEBRIDGE_HYPERFRAMES_CLI"] = str(hf_cli)
        boot = App([binary], env, work / "bootstrap.log")
        boot.start(timeout=90)
        time.sleep(1.2)
        boot.close_gracefully()
        live_model = args.model
        report["model"] = live_model
        seed_profile(env, opencode=True, model=live_model)
        seed_zerotts(profile)
        project = seed_fixture_project(env, "Soft Neo Live OpenCode Project")
        launcher = work / "isolated-opencode"
        shutil.copyfile(ROOT / "scripts/opencode-test-sandbox.py", launcher)
        launcher.chmod(0o700)
        subprocess.run([launcher, "--version"], check=True, timeout=15)
        with sqlite3.connect(str(profile / "data/framebridge-rust-studio/framebridge.db")) as _db:
            _db.execute("UPDATE agent_profiles SET executable_path=? WHERE id='prof-opencode'", (str(launcher),))
            _db.execute("UPDATE projects SET model_id=? WHERE id=?", (live_model, project["id"]))
            _db.commit()
        root = pathlib.Path(project["root"])
        (root / "assets").mkdir(exist_ok=True)
        shutil.copyfile(ROOT / "src-tauri/vendor/gsap-3.14.2.min.js", root / "assets/gsap-3.14.2.min.js")
        # Initial minimal composition (agent will replace it using real broker assets)
        (root / "index.html").write_text(
            '<!doctype html><html><head><meta charset="utf-8"></head><body>'
            '<div id="root" data-composition-id="main" data-width="640" data-height="360" data-fps="30" data-duration="4">Initial</div>'
            '<script src="./assets/gsap-3.14.2.min.js"></script>'
            '<script>window.__timelines = window.__timelines || {}; window.__timelines.main = gsap.timeline({paused:true});</script>'
            '</body></html>\n', encoding="utf-8")
        app = App([binary], env, work / "app.log")
        try:
            app.start(timeout=90)
            app.resize(1440, 900)
            time.sleep(4.5)
            # Reuse one Gdk display connection so frequent approval polling cannot exhaust X clients.
            _gdk_display = Gdk.Display.open(os.environ["DISPLAY"])
            def _fast_screenshot(path):
                left, top, width, height = app.origin()
                win = GdkX11.X11Window.foreign_new_for_display(_gdk_display, int(app.wid, 16))
                pix = Gdk.pixbuf_get_from_window(win, 0, 0, width, height)
                if pix is None:
                    raise RuntimeError("Unable to capture window")
                pix.savev(str(path), "png", [], [])
            app.screenshot = _fast_screenshot
            app.screenshot(out / "01-started.png")

            prompt = (
                "Create a HyperFrames video using only FrameBridge broker tools and project-local edits. Stop and report missing capabilities if any tool is unavailable. "
                "Call framebridge_media_search once for a public-domain photograph of the Moon, then call "
                "framebridge_media_download once to save a public-domain image into this project's assets (approved=true when asked). "
                "Then call framebridge_generate_speech once with the local ZeroTTS model to create Vietnamese narration: "
                "'Xin chào, đây là video kiểm thử FrameBridge Studio.' "
                "Then edit index.html into a 4-second 640x360 HyperFrames composition: keep the root element "
                '<div id="root" data-composition-id="main" data-width="640" data-height="360" data-fps="30" data-duration="4">. '
                "Reference the downloaded image with a project-relative path (assets/media/...) and the generated WAV with a project-relative path "
                "inside an <audio> tag using data-start=\"0\" and data-duration=\"4\" (or the WAV filename with data-start). "
                "Add a visible Vietnamese title caption and keep the existing local GSAP script ./assets/gsap-3.14.2.min.js with a single paused "
                "window.__timelines.main timeline animating only transform/opacity. Reply with the image path and WAV path."
            )
            app.click(450, 700, pause=0.25)
            app.paste(prompt)
            time.sleep(0.4)
            app.key("Return", "Control_L")
            # Wait for placeholder assistant row
            deadline = time.time() + 20
            while time.time() < deadline:
                if app.db_query("SELECT COUNT(*) FROM messages WHERE role='assistant'")[0][0] >= 1:
                    break
                time.sleep(0.4)
            # Drive approvals and wait for completion
            started = time.time()
            seen = 0
            last_click = 0.0
            status = None
            content = ""
            while time.time() - started < 900:
                rows = app.db_query("SELECT id,status,content FROM messages WHERE role='assistant' ORDER BY rowid DESC LIMIT 1")
                if rows:
                    _, status, content = rows[0]
                    if status not in ("running", "connected", "awaiting_permission", "queued", ""):
                        break
                now = time.time()
                if seen < 5 and now - last_click > 3:
                    last_click = now
                    probe_path = work / "approval-probe.png"
                    app.screenshot(probe_path)
                    card = dict(left=270, right=625, top=90, bottom=690)
                    words = [w for w in app.ocr(image=probe_path) if 270 < w.cx < 625 and 90 < w.cy < 690]
                    label = " ".join(w.text.lower() for w in words)
                    if "requests permission" in label and any(
                        phrase in label.split("requests permission")[-1].split("approve")[0]
                        for phrase in ("zerotts", "download", "search public")
                    ):
                        approve = [w for w in words if w.text.lower().endswith("approve") and any(
                            v.text.lower() == "once" and abs(v.cy-w.cy)<8 and 0<v.cx-w.cx<90 for v in words)]
                        if approve:
                            w = approve[0]
                            shot = out / f"approval-{seen + 1}.png"
                            app.screenshot(shot)
                            before_msg = app.db_query("SELECT status FROM messages WHERE role='assistant' ORDER BY rowid DESC LIMIT 1")
                            app.click(w.cx, w.cy, pause=0.9)
                            seen += 1
                            last_click = time.time()
                            report["approvals"].append({"index": seen, "ocrWord": w.text, "xy": [w.cx, w.cy], "card": card, "messageStatus": before_msg[0][0] if before_msg else None})
                            print("approved", seen, w.text, flush=True)
                            continue
                time.sleep(0.5)
            app.screenshot(out / "03-agent-finished.png")
            report["promptResult"] = {"status": status, "content": (content or "")[-3000:], "approvals": seen, "elapsedSeconds": round(time.time() - started, 2)}
            check("opencode_live_turn_completed", status == "completed", {"status": status, "approvals": seen, "elapsed": report["promptResult"]["elapsedSeconds"]})

            # Validate real generated assets and source edit
            index_src = (root / "index.html").read_text(errors="replace")
            wavs = sorted(root.rglob("framebridge-narration-*.wav")) + sorted(root.rglob("*.wav"))
            wavs = sorted(set(wavs))
            images = [p for p in (root / "assets").rglob("*") if p.is_file() and p.suffix.lower() in (".png", ".jpg", ".jpeg", ".webp", ".svg") and "gsap" not in p.name]
            audio_assets = app.db_query("SELECT file_path,model_id,duration_ms FROM audio_assets ORDER BY created_at DESC LIMIT 3")
            report["assets"] = {"wavs": [str(p) for p in wavs], "images": [str(p) for p in images], "audioAssets": audio_assets}
            check("live_media_downloaded", bool(images), [str(p) for p in images[:3]])
            check("live_tts_generated", bool(wavs) and any(r[1] == "zerotts-vi-onnx" for r in audio_assets), audio_assets)
            index_uses_wav = ".wav" in index_src
            index_uses_image = any(p.name in index_src for p in images)
            check("opencode_edited_composition", ("data-composition-id=\"main\"" in index_src or "data-composition-id='main'" in index_src) and index_uses_wav and index_uses_image,
                  {"usesWav": index_uses_wav, "usesImage": index_uses_image})
            if wavs:
                probe = subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "stream=codec_name,sample_rate:format=duration", "-of", "json", str(wavs[-1])], text=True)
                vol = subprocess.run(["ffmpeg", "-hide_banner", "-i", str(wavs[-1]), "-af", "volumedetect", "-f", "null", "-"], capture_output=True, text=True, check=True).stderr
                m = re.search(r"mean_volume: (-?[\d.]+) dB", vol)
                report["ttsProbe"] = {"probe": json.loads(probe), "meanVolumeDb": float(m.group(1)) if m else None}
                check("live_tts_audible", bool(m) and float(m.group(1)) > -45, report["ttsProbe"])

            if status != "completed" or not (wavs and images and index_uses_wav and index_uses_image):
                raise RuntimeError("Incomplete production turn, refusing to render the seed composition")
            # Render draft + final through UI
            renders = []
            try:
                for quality in ("draft", "final"):
                    if quality == "final":
                        app.click(771, 126, pause=0.35)  # quality FlatSelect trigger
                        app.key("End")
                        app.key("Return")
                        time.sleep(0.35)
                        app.screenshot(out / "04-final-quality.png")
                    before = app.db_query("SELECT COUNT(*) FROM render_jobs")[0][0]
                    img_path = work / f"render-probe-{quality}.png"
                    app.screenshot(img_path)
                    boxes = color_boxes(load_rgb(img_path), LIME, tol=45, region=(620, 76, 1150, 150), min_area=1200)
                    if not boxes:
                        raise RuntimeError("Render Draft button not found")
                    btn = boxes[0]
                    t0 = time.time()
                    app.click(btn["cx"], btn["cy"], pause=0.5)
                    rows = app.wait_db(
                        "SELECT id,quality,status,output_path,error FROM render_jobs ORDER BY started_at DESC LIMIT 1",
                        lambda r: r if app.db_query("SELECT COUNT(*) FROM render_jobs")[0][0] > before and r and r[0][2] not in ("running", "queued") else None,
                        timeout=180, interval=0.5,
                    )
                    job = {"quality": rows[0][1], "status": rows[0][2], "output": rows[0][3], "error": rows[0][4], "seconds": round(time.time() - t0, 2)}
                    if job["status"] in ("completed", "success") and job["output"] and pathlib.Path(job["output"]).is_file():
                        out_mp4 = pathlib.Path(job["output"])
                        probe = json.loads(subprocess.check_output(
                            ["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,codec_name:format=duration", "-of", "json", str(out_mp4)], text=True))
                        vol = subprocess.run(["ffmpeg", "-hide_banner", "-i", str(out_mp4), "-af", "volumedetect", "-f", "null", "-"], capture_output=True, text=True, check=True).stderr
                        m = re.search(r"mean_volume: (-?[\d.]+) dB", vol)
                        job.update({"bytes": out_mp4.stat().st_size, "probe": probe, "meanVolumeDb": float(m.group(1)) if m else None})
                        # copy a deliverable sample into evidence folder
                        sample = out / f"opencode-hyperframes-{rows[0][1]}.mp4"
                        shutil.copyfile(out_mp4, sample)
                        job["evidence"] = sample.name
                        job["durationSeconds"] = float(probe["format"]["duration"])
                    renders.append(job)
                    app.screenshot(out / f"05-render-{quality}.png")
                report["renders"] = renders
                check("hyperframes_mp4_with_real_audio",
                      len(renders) == 2 and all(r["status"] in ("completed", "success") and r.get("meanVolumeDb") is not None and r["meanVolumeDb"] > -45 and {"video", "audio"} <= {s["codec_type"] for s in r.get("probe", {}).get("streams", [])} for r in renders),
                      renders)
            except Exception as exc:
                report["renders"] = renders
                check("hyperframes_mp4_with_real_audio", False, f"{type(exc).__name__}: {exc}")

            report["exitStatus"] = app.close_gracefully()
        except Exception as exc:
            report["fatalError"] = f"{type(exc).__name__}: {exc}"
            try:
                app.screenshot(out / "fatal-error.png")
                report["exitStatus"] = app.close_gracefully()
            except Exception:
                app.proc.terminate()
        report["appLogTail"] = (work / "app.log").read_text(errors="replace")[-2500:] if (work / "app.log").exists() else ""
    report["pass"] = all(v["status"] == "PASS" for v in report["checks"].values()) and "fatalError" not in report and report.get("exitStatus") == 0
    report["finishedAt"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    (out / "live-opencode.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    print(json.dumps({"pass": report["pass"], "checks": {k: v["status"] for k, v in report["checks"].items()}, "exit": report.get("exitStatus"), "fatal": report.get("fatalError")}, indent=2))
    return 0 if report["pass"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
