"""Shared helpers for native packaged-app E2E verification."""
from __future__ import annotations

import json
import os
import pathlib
import sqlite3
import subprocess
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from fb_native import App, Display, xdg_env  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parents[3]
MODEL_FREE = "opencode/nemotron-3.5-lightning-free"
HF_CLI = "/tmp/framebridge-stabilization/bin/hyperframes-cli"


def app_env(profile: pathlib.Path, extra: dict | None = None):
    merged = {
        **os.environ,
        "FRAMEBRIDGE_HYPERFRAMES_CLI": HF_CLI,
        "HYPERFRAMES_TELEMETRY_DISABLED": "1",
        "APPIMAGE_EXTRACT_AND_RUN": "1",
        **{k: v for k, v in (extra or {}).items() if v is not None},
    }
    return xdg_env(profile, merged)


def with_format_env(env: dict, binary_path: pathlib.Path):
    """For extracted AppImage binary, reproduce AppRun library/GStreamer environment."""
    appdir = binary_path.parent.parent.parent
    if binary_path.name == "AppRun" or "squashfs-root" in str(binary_path):
        env["APPDIR"] = str(appdir)
        ld = f"{appdir}/usr/lib"
        env["LD_LIBRARY_PATH"] = ld + (":" + env["LD_LIBRARY_PATH"] if env.get("LD_LIBRARY_PATH") else "")
        env["PATH"] = f"{appdir}/usr/bin:" + env.get("PATH", "")
    return env


def bootstrap_profile(app: App, profile: pathlib.Path):
    """Launch once to create the real schema/XDG layout, then close cleanly."""
    env = app_env(profile)
    app.env = env
    app.start(timeout=60)
    time.sleep(1.2)
    status = app.close_gracefully()
    return status


def seed_profile(
    env: dict,
    *,
    opencode: bool = True,
    model: str = MODEL_FREE,
    extra_profiles: list[tuple] | None = None,
    secrets: dict | None = None,
    custom_engines: dict[str, dict] | None = None,
    layout: dict | None = None,
):
    data = pathlib.Path(env["XDG_DATA_HOME"]) / "framebridge-rust-studio"
    config = pathlib.Path(env["XDG_CONFIG_HOME"]) / "framebridge-rust-studio"
    db = data / "framebridge.db"
    now = "2026-12-20T00:00:00Z"
    with sqlite3.connect(db) as c:
        c.execute("DELETE FROM agent_profiles")
        if opencode:
            c.execute(
                "INSERT INTO agent_profiles (id,name,adapter_kind,executable_path,args_json,input_mode,model_arg_flag,env_json,working_dir_override,timeout_secs,endpoint_url,secret_ref,default_model,last_used_model,manual_models_json,is_default,created_at,updated_at,adapter_options_json) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                (
                    "prof-opencode", "OpenCode", "opencode", "/home/tho/.opencode/bin/opencode",
                    "[]", "arg", "-m", "{}", None, 300, None, None,
                    model, model, "[]", 1, now, now, None,
                ),
            )
        for row in extra_profiles or []:
            c.execute(row[0], row[1])
        if layout is not None:
            c.execute(
                "INSERT OR REPLACE INTO app_preferences (key,value_json,updated_at) VALUES (?,?,?)",
                ("layout", json.dumps(layout), now),
            )
        c.commit()
    if secrets is not None:
        (config / "secrets.json").write_text(json.dumps({"secrets": secrets}, indent=2))
        (config / "secrets.json").chmod(0o600)
    if custom_engines:
        (config / "engines").mkdir(parents=True, exist_ok=True)
        for filename, cfg in custom_engines.items():
            (config / "engines" / filename).write_text(json.dumps(cfg, indent=2))
    return db


def log_tail(path: pathlib.Path, limit=4000):
    try:
        return path.read_text(errors="replace")[-limit:]
    except OSError:
        return ""


def create_project_ui(app: App, name: str, engine: str = "hyperframes", template: str | None = None):
    """Create a project through the real New Video Project modal."""
    app.click(68, 121)
    time.sleep(0.8)
    app.paste(name)
    if engine == "raea":
        app.click(720, 366)
        time.sleep(0.5)
        # FlatSelect keyboard navigation: HyperFrames (index 0) -> RAEA (index 1).
        app.key("Down")
        app.key("Return")
        time.sleep(0.7)
    if template:
        # Click a template card by visible title text.
        if template == "vertical-short-hyperframes":
            app.click(850, 440)
        elif template == "mech-pixel-short":
            app.click(850, 520)
        elif template == "blank-raea":
            app.click(640, 440)
        elif template == "vertical-short-raea":
            app.click(850, 440)
        else:
            app.click(640, 440)
    time.sleep(0.3)
    click_lime_button(app, "Create & Initialize", timeout=5)
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        rows = app.db_query("SELECT id,name,root_path,engine_id,template_id FROM projects ORDER BY created_at DESC")
        if rows and rows[0][1] == name:
            return {"id": rows[0][0], "name": rows[0][1], "root": rows[0][2], "engine_id": rows[0][3], "template_id": rows[0][4]}
        time.sleep(0.2)
    raise TimeoutError(f"Project {name} not created via UI; screenshot saved")


def get_only_project(app: App):
    rows = app.db_query("SELECT id,name,root_path,engine_id FROM projects ORDER BY created_at DESC LIMIT 1")
    assert rows, "No project in isolated DB"
    return {"id": rows[0][0], "name": rows[0][1], "root": rows[0][2], "engine_id": rows[0][3]}


def set_task_mode(app: App, index: int):
    """Select a native task-mode option: chat=0 plan=1 generate=2 edit=3 review=4 render=5."""
    app.click(380, 855)
    time.sleep(0.25)
    app.key("Home")
    for _ in range(index):
        app.key("Down")
    app.key("Return")
    time.sleep(0.35)


def send_prompt(app: App, project_id: str, text: str, mode_index: int | None = None,
                timeout: int = 300, streaming_snap: pathlib.Path | None = None):
    """Send a prompt from the real composer and wait for a final assistant row."""
    before = app.db_query(
        "SELECT COUNT(*) FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id=? AND m.role='assistant'",
        (project_id,),
    )[0][0]
    if mode_index is not None:
        set_task_mode(app, mode_index)
    app.click(410, 738)
    time.sleep(0.15)
    app.paste(text)
    app.key("Return", "Control_L")
    # Wait for the placeholder assistant row to exist in SQLite.
    app.wait_db(
        "SELECT COUNT(*) FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id=? AND m.role='assistant'",
        lambda rows: rows[0][0] > before,
        params=(project_id,),
        timeout=20,
    )
    # Capture a streaming/running screenshot shortly after launch.
    if streaming_snap:
        time.sleep(1.5)
        app.screenshot(streaming_snap)
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        rows = app.db_query(
            "SELECT m.id,m.status,m.content,m.changed_files_json,m.logs_json,m.created_at, m.session_id "
            "FROM messages m JOIN sessions s ON s.id=m.session_id "
            "WHERE s.project_id=? AND m.role='assistant' ORDER BY m.rowid DESC LIMIT 1",
            (project_id,),
        )
        if rows:
            last = rows[0]
            if last[1] not in ("running", "connected", "queued", ""):
                try:
                    changed = json.loads(last[3] or "[]")
                except json.JSONDecodeError:
                    changed = []
                return {
                    "id": last[0], "status": last[1], "content": last[2],
                    "changed_files": changed, "logs": json.loads(last[4] or "[]")[-20:],
                    "session_id": last[6],
                }
        time.sleep(0.5)
    raise TimeoutError(f"Assistant response timed out after {timeout}s; last={last!r}; log={log_tail(ART_LOG)}")


ART_LOG = pathlib.Path("/tmp/fb110/app.log")


def find_lime_button(app: App, label: str):
    """Locate a lime action button by segmenting lime components and OCR-ing each crop."""
    from PIL import Image, ImageOps
    import numpy as np
    tmp = pathlib.Path(f"/tmp/fb-lime-{os.getpid()}-{time.time_ns()}.png")
    app.screenshot(tmp)
    try:
        rgb = np.array(Image.open(tmp).convert("RGB")).astype(int)
        mask = (rgb[:, :, 1] > 170) & (rgb[:, :, 0] > 120) & (rgb[:, :, 2] < 190) & (rgb[:, :, 1] - rgb[:, :, 2] > 50)
        h, w = mask.shape
        seen = np.zeros_like(mask, bool)
        components = []
        ys, xs = np.where(mask)
        for y0, x0 in zip(ys, xs):
            if seen[y0, x0]:
                continue
            stack = [(y0, x0)]
            seen[y0, x0] = True
            pts = []
            while stack:
                y, x = stack.pop()
                pts.append((y, x))
                for dy in (-1, 0, 1):
                    for dx in (-1, 0, 1):
                        yy, xx = y + dy, x + dx
                        if 0 <= yy < h and 0 <= xx < w and mask[yy, xx] and not seen[yy, xx]:
                            seen[yy, xx] = True
                            stack.append((yy, xx))
            if len(pts) > 350:
                yy = [a for a, b in pts]
                xx = [b for a, b in pts]
                components.append((min(xx), min(yy), max(xx), max(yy)))
        img = Image.open(tmp).convert("L")
        norm_label = " ".join(label.lower().split())
        for left, top, right, bottom in components:
            crop = img.crop((left, top, right + 1, bottom + 1))
            crop = ImageOps.invert(crop).resize((crop.width * 3, crop.height * 3))
            ocr_path = tmp.with_suffix(".crop.png")
            crop.save(ocr_path)
            text = subprocess.run(
                ["tesseract", str(ocr_path), "stdout", "--psm", "6"],
                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
            ).stdout
            ocr_path.unlink(missing_ok=True)
            norm_text = " ".join(text.lower().split())
            if norm_label in norm_text:
                tmp.unlink(missing_ok=True)
                return (left + right) // 2, (top + bottom) // 2
        tmp.unlink(missing_ok=True)
        return None
    except Exception:
        tmp.unlink(missing_ok=True)
        raise


def click_lime_button(app: App, label: str, timeout: float = 5):
    deadline = time.monotonic() + timeout
    while True:
        point = find_lime_button(app, label)
        if point:
            app.click(*point)
            return point
        if time.monotonic() >= deadline:
            raise LookupError(f"Lime button not found: {label}")
        time.sleep(0.4)


def render_via_ui(app: App, project_id: str, quality: str, timeout: int = 180):
    """Select Draft/Final in the preview bar and click Render/Export."""
    labels = ["Draft", "Bản nháp"] if quality == "draft" else ["Final", "Chính thức"]
    current = app.ocr()
    current_tokens = [w.text.strip(".,:;()[]{}") for w in current]
    # Ensure the FlatSelect currently shows the requested quality.
    if quality == "final":
        # Find the quality trigger: the Draft word to the right of Refresh on the
        # preview bar (badges/descriptions can also contain the word Draft).
        refresh = next(
            (w for w in current if w.text.strip().lower() == "refresh" and w.top < 150),
            None,
        )
        draft_word = None
        if refresh is not None:
            draft_word = next(
                (
                    w for w in current
                    if w.text.strip() in ("Draft", "Bản nháp")
                    and w.left > refresh.left
                    and abs(w.top - refresh.top) < 30
                ),
                None,
            )
        if draft_word is not None:
            app.click(draft_word.cx, draft_word.cy)
            time.sleep(0.4)
            # FlatSelect keyboard: Down moves from Draft (index 0) to Final (index 1).
            app.key("Down")
            app.key("Return")
            time.sleep(0.5)
    before = app.db_query(
        "SELECT COUNT(*) FROM render_jobs WHERE project_id=? AND quality=?", (project_id, quality)
    )[0][0]
    label = "Render Draft" if quality == "draft" else "Export Final"
    try:
        click_lime_button(app, label, timeout=4)
    except LookupError:
        click_lime_button(app, "Xuất Nháp" if quality == "draft" else "Xuất Chính thức", timeout=4)
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        rows = app.db_query(
            "SELECT id,status,output_path,error,quality,started_at,finished_at FROM render_jobs "
            "WHERE project_id=? AND quality=? ORDER BY started_at DESC",
            (project_id, quality),
        )
        if len(rows) > before and rows[0][1] != "running":
            return {
                "id": rows[0][0], "status": rows[0][1], "output_path": rows[0][2],
                "error": rows[0][3], "quality": rows[0][4],
            }
        time.sleep(0.5)
    raise TimeoutError(f"Render {quality} timed out; log={log_tail(ART_LOG)}")


def ffprobe(path: str | pathlib.Path):
    out = subprocess.check_output(
        [
            "ffprobe", "-v", "error", "-show_entries",
            "format=duration,size,bit_rate:stream=index,codec_type,codec_name,width,height,r_frame_rate,sample_rate,channels",
            "-of", "json", str(path),
        ],
        text=True,
    )
    return json.loads(out)


def process_tree(root_pid: int):
    children = {}
    rows = {}
    for path in pathlib.Path("/proc").glob("[0-9]*/stat"):
        try:
            raw = path.read_text()
            name = raw[raw.index("(") + 1 : raw.rindex(")")]
            fields = raw[raw.rindex(")") + 2 :].split()
            pid = int(path.parent.name)
            rows[pid] = (int(fields[1]), name)
            children.setdefault(int(fields[1]), []).append(pid)
        except (OSError, ValueError, IndexError):
            pass
    result = [root_pid]
    for pid in result:
        result.extend(children.get(pid, []))
    return [(pid, rows.get(pid, (None, "?"))[1]) for pid in result if pid in rows]


def matching_processes(pattern: str):
    result = []
    for path in pathlib.Path("/proc").glob("[0-9]*/cmdline"):
        try:
            cmd = path.read_bytes().replace(b"\x00", b" ").decode("utf-8", "replace")
            if pattern in cmd and "python" not in cmd.split()[0] and "grep" not in cmd:
                result.append((int(path.parent.name), cmd.strip()))
        except OSError:
            pass
    return result


def open_model_menu(app: App, snap: pathlib.Path | None = None):
    """Open the model SearchableSelect and verify its search field is visible."""
    for _ in range(3):
        app.click(420, 820)
        time.sleep(0.8)
        words = app.ocr()
        if snap:
            app.screenshot(snap)
        if any("discovered" in w.text.lower() or "manual" in w.text.lower() for w in words):
            # Click the menu search input (not the banner) to guarantee focus.
            app.click(330, 474)
            time.sleep(0.2)
            return
    raise RuntimeError("Model menu did not open")


def select_model_by_search(app: App, query: str, snap_prefix: pathlib.Path | None = None):
    open_model_menu(app, pathlib.Path(str(snap_prefix) + "-menu.png") if snap_prefix else None)
    app.type_text(query)
    time.sleep(0.8)
    if snap_prefix:
        app.screenshot(pathlib.Path(str(snap_prefix) + "-search.png"))
    app.key("Return")
    time.sleep(0.8)
    if snap_prefix:
        app.screenshot(pathlib.Path(str(snap_prefix) + "-selected.png"))


def add_manual_model_ui(app: App, manual_id: str):
    open_model_menu(app)
    app.click(320, 784)
    time.sleep(0.2)
    app.type_text(manual_id)
    time.sleep(0.3)
    app.click(527, 784)
    time.sleep(0.8)


def select_skill_ui(app: App, query: str, snap: pathlib.Path | None = None,
                    match_label: str | None = None):
    app.click(585, 815)
    time.sleep(0.6)
    try:
        app.click(420, 586)
        time.sleep(0.2)
        app.key("a", "Control_L")
        app.key("BackSpace")
        app.type_text(query)
        time.sleep(0.9)
        if snap:
            app.screenshot(snap)
        label = (match_label or query).lower()
        words = app.ocr()
        matches = [w for w in words if w.text.lower().strip(".,;:()[]") == label and w.top > 610]
        if not matches:
            matches = [w for w in words if label in w.text.lower() and w.top > 610]
        if not matches:
            raise LookupError(f"Skill option {label!r} not found in popover")
        word = matches[0]
        app.click(max(320, word.cx), word.cy)
        time.sleep(0.7)
    finally:
        app.key("Escape")
        time.sleep(0.4)

def seed_fixture_project(env: dict, name: str = "Package Fixture"):
    """Create a realistic project with a real H.264/AAC MP4 for playback checks."""
    data = pathlib.Path(env["XDG_DATA_HOME"]) / "framebridge-rust-studio"
    root = data / "projects" / "package-fixture"
    (root / "out").mkdir(parents=True, exist_ok=True)
    (root / "assets").mkdir(exist_ok=True)
    (root / "index.html").write_text(
        "<!doctype html><html><body><div id=\"root\" data-composition-id=\"pkg\" "
        "data-width=\"640\" data-height=\"360\" data-fps=\"30\" data-duration=\"4\">"
        "<section class=\"clip\" id=\"pkg-scene\" data-start=\"0\" data-duration=\"4\">Package Fixture</section>"
        "</div></body></html>\n"
    )
    mp4 = root / "out/draft_fixture.mp4"
    if not mp4.exists():
        subprocess.run(
            [
                "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y",
                "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=4",
                "-f", "lavfi", "-i", "sine=f=523:d=4",
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac",
                "-ac", "2", "-ar", "48000", "-movflags", "+faststart", str(mp4),
            ],
            stdin=subprocess.DEVNULL,
            check=True,
        )
    now = "2026-12-20T00:00:00Z"
    db = data / "framebridge.db"
    with sqlite3.connect(db) as c:
        c.execute(
            "INSERT OR REPLACE INTO projects (id,name,root_path,engine_id,agent_profile_id,model_id,selected_skills_json,archived,template_id,created_at,updated_at,last_opened_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
            ("pkg-fixture", name, str(root), "hyperframes", "prof-opencode", MODEL_FREE, "[]", 0, "blank-hyperframes", now, now, now),
        )
        c.execute(
            "INSERT OR REPLACE INTO render_jobs (id,project_id,engine_id,quality,entry_file,output_path,status,error,started_at,finished_at) VALUES (?,?,?,?,?,?,?,?,?,?)",
            ("pkg-render", "pkg-fixture", "hyperframes", "draft", str(root / "index.html"), str(mp4), "completed", None, now, now),
        )
        c.commit()
    return {"id": "pkg-fixture", "name": name, "root": str(root), "mp4": str(mp4)}
