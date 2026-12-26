#!/usr/bin/env python3
"""Native GUI verification for FrameBridge Studio v1.5.4 Soft Neo-Brutalism refinement.

Drives the real Tauri binary in an isolated Xephyr display + isolated XDG profile.
Captures dark/light workspaces, dialogs, dropdowns, tooltip, responsive matrix,
tactile motion offsets, theme pixels, script/NLE persistence, TTS generation and
motion-mode preferences. No production user data is touched.
"""
from __future__ import annotations

import argparse
import json
import os
import pathlib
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


def load_rgb(path: pathlib.Path) -> np.ndarray:
    return np.array(Image.open(path).convert("RGB")).astype(int)


def color_boxes(img: np.ndarray, rgb, tol=8, region=None, min_area=80):
    """Connected boxes for pixels near `rgb` (row-run union, no extra deps)."""
    x0, y0, x1, y1 = region if region else (0, 0, img.shape[1], img.shape[0])
    sub = img[y0:y1, x0:x1]
    mask = (
        (abs(sub[:, :, 0] - rgb[0]) <= tol)
        & (abs(sub[:, :, 2] - rgb[2]) <= tol)
        & (abs(sub[:, :, 1] - rgb[1]) <= tol)
    )
    active = []
    finished = []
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
            out.append(
                {
                    "left": b[0] + x0,
                    "top": b[2] + y0,
                    "right": b[1] + x0,
                    "bottom": b[3] + y0,
                    "area": area,
                    "cx": (b[0] + b[1]) // 2 + x0,
                    "cy": (b[2] + b[3]) // 2 + y0,
                }
            )
    return sorted(out, key=lambda b: -b["area"])


def wait(seconds: float):
    time.sleep(seconds)


class Driver:
    def __init__(self, app: App, out: pathlib.Path):
        self.app = app
        self.out = out
        self.current = "studio"
        self.shots: list[str] = []

    def shot(self, name: str) -> pathlib.Path:
        path = self.out / name
        self.app.screenshot(path)
        self.shots.append(name)
        return path

    def responsive_shot(self, label: str, w: int, h: int, theme: str) -> dict:
        geo = self.app.resize(w, h)
        name = f"responsive-{label}-{w}x{h}-{theme}.png"
        expected = (25, 25, 31) if theme == "dark" else (243, 240, 231)
        # A resized WebKit window can briefly show GTK's blank backing surface.
        for attempt in range(6):
            wait(0.65)
            self.app.screenshot(self.out / name)
            with Image.open(self.out / name) as frame:
                bg = frame.getpixel((5, 5))[:3]
                if frame.size == (w, h) and bg == expected:
                    self.shots.append(name)
                    return {"actual": list(geo), "size": [w, h], "bg": list(bg), "retries": attempt}
        raise AssertionError(f"{name} did not settle, size={frame.size}, background={bg}")

    def img(self, name: str) -> np.ndarray:
        return load_rgb(self.shot(name))

    def click_tab(self, name: str):
        with_bot = {"dashboard": 450, "studio": 576, "script": 707, "editor": 838, "audio": 969}
        no_bot = {"dashboard": 469, "studio": 593, "script": 725, "editor": 855, "audio": 986}
        coords = with_bot if self.current == "studio" else no_bot
        self.app.click(coords[name], 35, pause=0.25)
        self.current = name
        wait(1.1 if name != "editor" else 2.2)

    def click_right(self, name: str):
        with_bot = {"theme": 1169, "lang": 1220, "terminal": 1239, "about": 1310, "settings": 1352, "bot": 1394}
        no_bot = {"theme": 1210, "lang": 1260, "terminal": 1281, "about": 1350, "settings": 1392}
        coords = with_bot if self.current == "studio" else no_bot
        self.app.click(coords[name], 35, pause=0.35)

    def layout(self) -> dict:
        rows = self.app.db_query("SELECT value_json FROM app_preferences WHERE key='layout'")
        return json.loads(rows[0][0]) if rows else {}

    def theme_pixel(self, shot_path: pathlib.Path):
        img = load_rgb(shot_path)
        return [int(v) for v in img[5, 5]]

    def find_lime(self, path: pathlib.Path, region, min_area=120, tol=12):
        boxes = color_boxes(load_rgb(path), LIME, tol=tol, region=region, min_area=min_area)
        return boxes


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("binary", type=pathlib.Path)
    ap.add_argument("out", type=pathlib.Path)
    ap.add_argument("--display", type=int, default=188)
    ap.add_argument("--screenshots-only", action="store_true")
    args = ap.parse_args()
    binary = args.binary.resolve(strict=True)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    work = pathlib.Path(f"/tmp/fb-softneo-ui-{os.getpid()}")
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    report: dict = {
        "binary": str(binary),
        "checks": {},
        "screenshots": [],
        "failures": [],
        "startedAt": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }

    def check(name: str, ok: bool, detail=None):
        report["checks"][name] = {"status": "PASS" if ok else "FAIL", "detail": detail}
        if not ok:
            report["failures"].append({"check": name, "detail": detail})
        print(("PASS " if ok else "FAIL ") + name + (f" :: {detail}" if detail is not None else ""), flush=True)

    profile = work / "profile"
    with Display(args.display, "2700x1640x24"):
        env = xdg_env(profile, {**os.environ, "FRAMEBRIDGE_BENCH_RAF": "1"})
        if binary.suffix == ".AppImage":
            env.setdefault("APPIMAGE_EXTRACT_AND_RUN", "1")
        boot = App([binary], env, work / "bootstrap.log")
        boot.start(timeout=90)
        wait(1.3)
        report["bootstrapExit"] = boot.close_gracefully()
        seed_profile(env, opencode=True)
        # Reuse the user's installed local ZeroTTS model read-only inside the isolated test profile.
        user_db = pathlib.Path.home() / ".local/share/framebridge-rust-studio/framebridge.db"
        user_audio = pathlib.Path.home() / ".local/share/framebridge-rust-studio/audio"
        if user_db.is_file() and (user_audio / "models").is_dir():
            with sqlite3.connect(user_db.as_uri() + "?mode=ro", uri=True) as src:
                cols = [r[1] for r in src.execute("PRAGMA table_info(audio_models)")]
                row = src.execute("SELECT * FROM audio_models WHERE id='zerotts-vi-onnx'").fetchone()
            if row:
                test_data = profile / "data/framebridge-rust-studio"
                (test_data / "audio").mkdir(parents=True, exist_ok=True)
                for sub in ("models", "runtimes"):
                    link = test_data / "audio" / sub
                    if not link.exists() and (user_audio / sub).is_dir():
                        link.symlink_to(user_audio / sub, target_is_directory=True)
                with sqlite3.connect(str(test_data / "framebridge.db")) as dst:
                    dst.execute(f"INSERT OR REPLACE INTO audio_models ({','.join(cols)}) VALUES ({','.join('?' for _ in cols)})", row)
                    dst.commit()
                report["zeroTtsSource"] = {"installPath": row[cols.index("install_path")] if "install_path" in cols else None}
        project = seed_fixture_project(env, "Redesign Verification Project With A Very Long Name For Overflow Checks")
        report["fixture"] = project
        app = App([binary], env, work / "app.log")
        try:
            app.start(timeout=90)
            app.resize(1440, 900)
            wait(4.5)
            d = Driver(app, out)

            # ---------- Dark workspace screenshots ----------
            d.current = "studio"
            dark_pixels = {}
            for ws, label in (
                ("studio", "video-studio"),
                ("script", "script-studio"),
                ("editor", "video-editor"),
                ("audio", "audio-studio"),
                ("dashboard", "dashboard"),
            ):
                d.click_tab(ws)
                p = d.shot(f"after-dark-{label}-1440x900.png")
                dark_pixels[ws] = d.theme_pixel(p)
            check("dark_background_token", dark_pixels["script"] == [25, 25, 31] or max(abs(a - b) for a, b in zip(dark_pixels["script"], [25, 25, 31])) <= 2, dark_pixels)

            # ---------- Light workspace screenshots ----------
            d.click_tab("studio")
            d.click_right("theme")  # dark -> light
            wait(0.9)
            mode_after_theme = d.layout().get("themeMode")
            check("theme_cycle_dark_to_light", mode_after_theme == "light", mode_after_theme)
            light_pixels = {}
            for ws, label in (
                ("studio", "video-studio"),
                ("script", "script-studio"),
                ("editor", "video-editor"),
                ("audio", "audio-studio"),
                ("dashboard", "dashboard"),
            ):
                d.click_tab(ws)
                p = d.shot(f"after-light-{label}-1440x900.png")
                light_pixels[ws] = d.theme_pixel(p)
            check("light_background_token", max(abs(a - b) for a, b in zip(light_pixels["script"], [243, 240, 231])) <= 2, light_pixels)

            # Theme cycle light -> system -> dark persistence
            d.click_tab("studio")
            d.click_right("theme")
            wait(0.7)
            mode_sys = d.layout().get("themeMode")
            d.click_right("theme")
            wait(0.7)
            mode_dark = d.layout().get("themeMode")
            check("theme_cycle_full", mode_sys == "system" and mode_dark == "dark", {"system": mode_sys, "dark": mode_dark})
            d.shot("after-dark-studio-restored.png")

            # ---------- Dialogs, dropdown, terminal, tooltip ----------
            d.click_right("settings")
            wait(0.9)
            d.shot("dialog-settings-dark.png")
            # Appearance & Perf tab (rightmost tab in modal)
            app.click(1034, 370, pause=0.7)
            settings_image = d.shot("dialog-settings-appearance-dark.png")
            motion_row = [w for w in app.ocr(image=settings_image) if 800 < w.cx < 1115
                          and w.text.lower() == "motion" and 490 < w.cy < 710]
            check("settings_dialog_opens", bool(motion_row))
            if not motion_row:
                raise RuntimeError("Motion controls not visible in performance settings")
            motion_y = motion_row[0].cy

            # Motion modes: Full (active) -> Reduced -> Off -> Full
            motion_modes = {}
            app.click(950, motion_y, pause=0.45)  # Reduced Motion
            wait(0.5)
            motion_modes["reduced"] = d.layout().get("motionMode")
            app.click(1060, motion_y, pause=0.45)  # Motion Off
            wait(0.5)
            motion_modes["off"] = d.layout().get("motionMode")
            d.shot("dialog-motion-off.png")
            app.click(852, motion_y, pause=0.45)  # Full Motion
            wait(0.5)
            motion_modes["full"] = d.layout().get("motionMode")
            check("motion_modes_persist", motion_modes == {"reduced": "reduced", "off": "off", "full": "full"}, motion_modes)
            app.key("Escape")
            wait(0.6)

            d.click_right("about")
            wait(0.8)
            d.shot("dialog-about-dark.png")
            app.key("Escape")
            wait(0.5)

            # New project modal from sidebar
            app.click(62, 141, pause=0.7)
            d.shot("dialog-new-project-dark.png")
            app.key("Escape")
            wait(0.5)

            # Dropdown menu in studio (model selector)
            d.click_tab("studio")
            app.click(420, 799, pause=0.8)
            d.shot("dropdown-model-dark.png")
            app.key("Escape")
            wait(0.4)

            # Terminal drawer
            d.click_right("terminal")
            wait(1.8)
            d.shot("terminal-drawer-dark.png")
            d.click_right("terminal")
            wait(0.6)

            # Tooltip layer on settings icon
            app.move(1352, 35)
            wait(1.2)
            d.shot("tooltip-settings-dark.png")
            app.move(650, 500)
            wait(0.3)

            # ---------- Tactile motion measurement (active Video Studio tab, idempotent click) ----------
            motion = {}
            try:
                VIDEO_TAB = (69, 64, 82)
                def video_tab_box(path):
                    boxes = color_boxes(load_rgb(path), VIDEO_TAB, tol=6, region=(420, 5, 700, 78), min_area=1500)
                    return boxes[0] if boxes else None

                app.move(300, 400)
                wait(0.3)
                rest = d.shot("motion-button-rest.png")
                btn = video_tab_box(rest)
                if btn:
                    app.move(btn["cx"], btn["cy"])
                    wait(0.35)
                    hover_path = d.shot("motion-button-hover.png")
                    hover = video_tab_box(hover_path)
                    x0, y0, _, _ = app.origin()
                    app.xt.XTestFakeMotionEvent(app.dpy, -1, x0 + btn["cx"], y0 + btn["cy"], 0)
                    app.x.XFlush(app.dpy)
                    wait(0.06)
                    app.xt.XTestFakeButtonEvent(app.dpy, 1, 1, 0)
                    app.x.XFlush(app.dpy)
                    wait(0.24)
                    pressed = video_tab_box(d.shot("motion-button-pressed.png"))
                    app.xt.XTestFakeButtonEvent(app.dpy, 1, 0, 0)
                    app.x.XFlush(app.dpy)
                    wait(0.36)
                    released = video_tab_box(d.shot("motion-button-released.png"))
                    motion = {"rest": btn, "hover": hover, "pressed": pressed, "released": released}
                    if hover and pressed and released:
                        offsets = {
                            "hover": hover["top"] - btn["top"],
                            "press": pressed["top"] - btn["top"],
                            "release": released["top"] - btn["top"],
                        }
                        motion["offsetPx"] = offsets
                        check(
                            "tactile_motion_offsets",
                            offsets["hover"] <= 0 and offsets["press"] >= 1 and abs(offsets["release"]) <= 1,
                            offsets,
                        )
                    else:
                        check("tactile_motion_offsets", False, motion)
                else:
                    check("tactile_motion_offsets", False, "active Video Studio tab not detected")
            except Exception as exc:
                check("tactile_motion_offsets", False, f"{type(exc).__name__}: {exc}")

            # ---------- Script Studio persistence ----------
            try:
                d.click_tab("script")
                marker = "REDESIGN-E2E-SCRIPT-1701"
                app.click(650, 560, pause=0.25)
                app.paste(marker)
                wait(0.25)
                app.click(611, 172, pause=0.8)  # Save
                row = app.wait_db(
                    "SELECT script_text FROM script_docs WHERE project_id=?",
                    lambda rows: rows if rows and marker in rows[0][0] else None,
                    (project["id"],), timeout=8,
                )
                check("script_studio_save_roundtrip", marker in row[0][0], row[0][0][-40:])
                d.shot("script-studio-saved.png")
            except Exception as exc:
                check("script_studio_save_roundtrip", False, f"{type(exc).__name__}: {exc}")

            # ---------- NLE editor: text clip, timeline, context menu, export modal ----------
            try:
                d.click_tab("editor")
                nle_db = profile / "data/framebridge-rust-studio/video-editor/nle.db"
                check("nle_lazy_initialized", nle_db.exists(), str(nle_db))
                # Add a text clip from the Text rail tab
                app.click(42, 295, pause=0.6)
                app.click(180, 192, pause=0.8)
                deadline = time.monotonic() + 10
                clip_count = 0
                while time.monotonic() < deadline:
                    try:
                        with sqlite3.connect(str(nle_db), timeout=5) as conn:
                            rows = conn.execute("SELECT timeline_json FROM nle_projects ORDER BY updated_at DESC LIMIT 1").fetchall()
                        if rows and rows[0][0]:
                            tl = json.loads(rows[0][0])
                            clip_count = sum(len(tr.get("clips", [])) for tr in tl.get("tracks", []))
                            if clip_count > 0:
                                break
                    except sqlite3.Error:
                        pass
                    time.sleep(0.3)
                rows = [(clip_count,)]
                check("nle_timeline_clip_created", clip_count >= 1, {"clips": clip_count})
                d.shot("nle-timeline-clip-dark.png")
                # Click clip + right-click context menu
                app.click(200, 704, pause=0.5)
                d.shot("nle-timeline-selected-dark.png")
                x0, y0, _, _ = app.origin()
                app.xt.XTestFakeMotionEvent(app.dpy, -1, x0 + 200, y0 + 704, 0)
                app.x.XFlush(app.dpy)
                wait(0.15)
                app.xt.XTestFakeButtonEvent(app.dpy, 3, 1, 0)
                app.xt.XTestFakeButtonEvent(app.dpy, 3, 0, 0)
                app.x.XFlush(app.dpy)
                wait(0.6)
                d.shot("nle-context-menu-dark.png")
                app.move(900, 300)
                wait(0.4)
                # Export modal
                app.click(1368, 103, pause=0.9)
                export_shot = d.shot("dialog-nle-export-dark.png")
                export_img = load_rgb(export_shot)
                # Require the undimmed primary action inside the dialog and a dimmed topbar.
                modal_open = bool(color_boxes(export_img, LIME, region=(910, 550, 1060, 640), min_area=800)
                                  and export_img[30, 75].max() < 80)
                app.click(150, 250, pause=0.7)  # backdrop click closes modal
                app.move(700, 400)
                wait(0.3)
                d.shot("nle-after-export-modal.png")
                check("nle_export_dialog_opens", modal_open, {"scrimPixel": [int(v) for v in export_img[300, 30]]})
            except Exception as exc:
                check("nle_timeline_clip_created", False, f"{type(exc).__name__}: {exc}")
                d.shot("nle-error.png")

            # ---------- Audio Studio: model manager + live Edge TTS ----------
            try:
                d.click_tab("audio")
                d.shot("audio-tts-dark.png")
                app.click(100, 578, pause=0.9)  # Model Manager
                d.shot("audio-model-manager-dark.png")
                app.click(100, 173, pause=0.9)  # TTS view
                # Select the installed local ZeroTTS engine (first catalog entry) through the real select control.
                app.click(620, 193, pause=0.35)
                app.key("Home")
                app.key("Return")
                wait(0.9)
                app.click(600, 405, pause=0.25)
                tts_text = "Xin chào từ FrameBridge Studio bản thiết kế Soft Neo Brutalism."
                app.paste(tts_text)
                wait(0.35)
                before = app.db_query("SELECT COUNT(*) FROM audio_assets")[0][0]
                # detect enabled lime Generate Speech button in center panel
                probe = d.img("audio-tts-ready-dark.png")
                boxes = color_boxes(probe, LIME, tol=10, region=(250, 430, 1110, 640), min_area=800)
                # choose the rightmost wide button (sliders are thin/low area)
                buttons = [b for b in boxes if (b["right"] - b["left"]) > 70 and (b["bottom"] - b["top"]) > 20]
                if not buttons:
                    raise RuntimeError(f"Generate Speech button not found: {boxes[:4]}")
                btn = sorted(buttons, key=lambda b: b["left"])[-1]
                app.click(btn["cx"], btn["cy"], pause=0.3)
                rows = app.wait_db(
                    "SELECT file_path,model_id,duration_ms FROM audio_assets ORDER BY created_at DESC LIMIT 1",
                    lambda r: r if app.db_query("SELECT COUNT(*) FROM audio_assets")[0][0] > before and r and r[0][0] and pathlib.Path(r[0][0]).is_file() else None,
                    timeout=90,
                )
                wav = pathlib.Path(rows[0][0])
                probe_v = json.loads(
                    subprocess.check_output(
                        ["ffprobe", "-v", "error", "-show_entries", "stream=codec_name,sample_rate:format=duration", "-of", "json", str(wav)],
                        text=True,
                    )
                )
                vol = subprocess.run(
                    ["ffmpeg", "-hide_banner", "-i", str(wav), "-af", "volumedetect", "-f", "null", "-"],
                    capture_output=True, text=True, check=True,
                ).stderr
                import re as _re
                mean = _re.search(r"mean_volume: (-?[\d.]+) dB", vol)
                d.shot("audio-tts-generated-dark.png")
                check(
                    "audio_live_local_tts_generation",
                    wav.exists() and probe_v["format"]["duration"] and float(probe_v["format"]["duration"]) > 0.4 and mean and float(mean.group(1)) > -45,
                    {"path": str(wav), "model": rows[0][1], "durationMs": rows[0][2], "probe": probe_v, "meanVolumeDb": float(mean.group(1)) if mean else None},
                )
            except Exception as exc:
                check("audio_live_local_tts_generation", False, f"{type(exc).__name__}: {exc}")
                d.shot("audio-tts-error.png")

            # ---------- Preview playback + timeline seek ----------
            try:
                d.click_tab("studio")
                wait(1.0)
                stage_before = app.screenshot(work / "frame-before.png")
                img_before = load_rgb(work / "frame-before.png")
                # Play button in preview transport (transport row below canvas; lime circle around x=700,y=546?)
                # Find lime round play button in center column
                lime_boxes = color_boxes(img_before, LIME, tol=16, region=(630, 480, 1140, 600), min_area=80)
                if not lime_boxes:
                    raise RuntimeError("Preview play button not found")
                play = lime_boxes[0]
                app.click(play["cx"], play["cy"], pause=0.2)
                wait(1.4)
                app.screenshot(work / "frame-playing.png")
                img_playing = load_rgb(work / "frame-playing.png")
                diff = float(np.abs(img_playing[120:460, 660:1090] - img_before[120:460, 660:1090]).mean())
                def playhead_x(img):
                    # playhead uses coral #FF8F84 in dark theme inside the timeline region
                    sub = img[690:790, 760:1140]
                    m = (abs(sub[:, :, 0] - 255) <= 25) & (abs(sub[:, :, 1] - 143) <= 30) & (abs(sub[:, :, 2] - 132) <= 30)
                    cols = m.sum(axis=0)
                    hits = np.where(cols >= 12)[0]
                    return int(760 + hits[0]) if len(hits) else None
                px_before, px_after = playhead_x(img_before), playhead_x(img_playing)
                app.click(play["cx"], play["cy"], pause=0.2)
                d.shot("studio-preview-playing.png")
                moved = px_before is not None and px_after is not None and px_after > px_before + 15
                check("preview_playback_moves_frames", diff > 0.8 and moved, {"meanPixelDiff": round(diff, 2), "playheadBefore": px_before, "playheadAfter": px_after})
            except Exception as exc:
                check("preview_playback_moves_frames", False, f"{type(exc).__name__}: {exc}")

            # ---------- Responsive matrix (both themes, all sizes) ----------
            if not args.screenshots_only:
                sizes = [(1024, 768), (1280, 720), (1366, 768), (1440, 900), (1600, 900), (1920, 1080), (2560, 1440)]
                responsive = {}
                try:
                    # ensure dark theme
                    if d.layout().get("themeMode") != "dark":
                        d.click_tab("studio")
                        for _ in range(3):
                            if d.layout().get("themeMode", "dark") == "dark": break
                            d.click_right("theme")
                            wait(0.4)
                    for ws, label in (("studio", "video-studio"), ("script", "script-studio"), ("editor", "video-editor"), ("audio", "audio-studio"), ("dashboard", "dashboard")):
                        app.resize(1440, 900)
                        wait(0.5)
                        d.click_tab(ws)
                        responsive[ws] = {}
                        for w, h in sizes:
                            responsive[ws][f"{w}x{h}"] = d.responsive_shot(label, w, h, "dark")
                        app.resize(1440, 900)
                        wait(0.4)
                    # Light theme key breakpoints for every workspace
                    app.resize(1440, 900)
                    wait(0.4)
                    d.click_tab("studio")
                    d.click_right("theme")  # dark -> light
                    wait(0.7)
                    light_sizes = sizes
                    for ws, label in (("studio", "video-studio"), ("script", "script-studio"), ("editor", "video-editor"), ("audio", "audio-studio"), ("dashboard", "dashboard")):
                        app.resize(1440, 900)
                        wait(0.5)
                        d.click_tab(ws)
                        for w, h in light_sizes:
                            responsive[ws][f"{w}x{h}-light"] = d.responsive_shot(label, w, h, "light")
                        app.resize(1440, 900)
                        wait(0.4)
                    report["responsive"] = responsive
                    check("responsive_matrix_captured", all(len(v) == len(sizes) + len(light_sizes) for v in responsive.values()), {k: len(v) for k, v in responsive.items()})
                except Exception as exc:
                    check("responsive_matrix_captured", False, f"{type(exc).__name__}: {exc}")
                app.resize(1440, 900)
                wait(0.4)

            report["exitStatus"] = app.close_gracefully()
        except Exception as exc:
            report["fatalError"] = f"{type(exc).__name__}: {exc}"
            try:
                d.shot("fatal-error.png")
            except Exception:
                pass
            try:
                report["exitStatus"] = app.close_gracefully()
            except Exception:
                app.proc.terminate()
        report["appLogTail"] = (work / "app.log").read_text(errors="replace")[-2500:]
    report["screenshots"] = sorted(p.name for p in out.glob("*.png"))
    report["finishedAt"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    report["pass"] = bool(not report["failures"] and "fatalError" not in report and report.get("exitStatus") == 0)
    (out / "ui-e2e.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    print(json.dumps({"pass": report["pass"], "failures": report["failures"], "exit": report.get("exitStatus"), "fatal": report.get("fatalError")}, indent=2))
    return 0 if report["pass"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
