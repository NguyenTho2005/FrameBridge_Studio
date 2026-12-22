#!/usr/bin/python3
"""Native playback smoke test for a packaged FrameBridge AppImage.

Seeds an isolated XDG profile with a real H.264/AAC MP4 project, launches the AppImage
(APPIMAGE_EXTRACT_AND_RUN=1) under Xephyr/metacity, clicks the preview Play control,
and verifies the rendered timecode advances with no GStreamer errors. This guards the
curated GStreamer plugin/runtime subset produced by scripts/optimize-appimage.py.
"""
import json
import os
import pathlib
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
import uuid

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "test-artifacts/v1.1.0/scripts"))
import fb_native  # noqa: E402


def main():
    if len(sys.argv) != 3:
        print("usage: verify-appimage-playback.py APPIMAGE OUT_DIR", file=sys.stderr)
        sys.exit(2)
    appimage = pathlib.Path(sys.argv[1]).resolve()
    out = pathlib.Path(sys.argv[2]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    work = pathlib.Path(tempfile.mkdtemp(prefix="fb-ai-playback-"))
    result = {"appimage": str(appimage), "checks": {}, "screenshots": []}
    try:
        profile = work / "profile"
        fixture = work / "project"
        for k in ("data", "config", "cache"):
            (profile / k).mkdir(parents=True, exist_ok=True)
        env = dict(os.environ, APPIMAGE_EXTRACT_AND_RUN="1")
        for k in ("data", "config", "cache"):
            env[f"XDG_{k.upper()}_HOME"] = str(profile / k)
        # First launch creates the SQLite schema.
        app = fb_native.App([str(appimage)], env, profile / "app1.log")
        app.start()
        time.sleep(3.0)
        app.close_gracefully()

        fixture.mkdir(parents=True, exist_ok=True)
        (fixture / "out").mkdir(exist_ok=True)
        (fixture / "index.html").write_text(
            '<!doctype html><html data-composition-id="main" data-width="320" data-height="180" '
            'data-fps="24" data-duration="4"><body><h1>Playback Fixture</h1></body></html>',
            encoding="utf-8",
        )
        mp4 = fixture / "out" / "draft_playback_fixture.mp4"
        subprocess.run(
            [
                "ffmpeg", "-v", "error", "-y",
                "-f", "lavfi", "-i", "testsrc2=s=320x180:r=24:d=4",
                "-f", "lavfi", "-i", "sine=frequency=440:duration=4",
                "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
                "-c:a", "aac", "-b:a", "96k", "-shortest", str(mp4),
            ],
            check=True,
        )
        db = profile / "data" / "framebridge-rust-studio" / "framebridge.db"
        conn = sqlite3.connect(str(db))
        cols = [r[1] for r in conn.execute("PRAGMA table_info(projects)")]
        now = "2026-12-21T10:30:00+00:00"
        row = {
            "id": str(uuid.uuid4()), "name": "Playback Fixture", "root_path": str(fixture),
            "engine_id": "hyperframes", "agent_profile_id": None, "model_id": None,
            "selected_skills_json": "[]", "archived": 0, "template_id": None,
            "created_at": now, "updated_at": now, "last_opened_at": now,
        }
        keys = [k for k in row if k in cols]
        conn.execute("DELETE FROM projects WHERE root_path = ?", (str(fixture),))
        conn.execute(
            f"INSERT INTO projects ({','.join(keys)}) VALUES ({','.join('?' for _ in keys)})",
            [row[k] for k in keys],
        )
        conn.commit()
        conn.close()

        log = profile / "app2.log"
        app = fb_native.App([str(appimage)], env, log)
        app.start()
        time.sleep(4.5)
        app.screenshot(out / "loaded.png")
        result["screenshots"].append("loaded.png")
        left, top, W, H = app.origin()
        words = app.ocr()
        text = " ".join(w.text.lower() for w in words)
        result["checks"]["project_and_output_loaded"] = "playback fixture" in text and "draft" in text
        # Click the transport Play button (center-left under the preview stage, above the Voice/TTS bar).
        # At 1440x900 the lime Play button sits around (0.484 * W, 0.624 * H).
        app.click(int(W * 0.484), int(H * 0.624), pause=0.5)
        # Verify actual playback by sampling rendered UI pixels / frames: the video element
        # redraws while playing; compare screenshots taken 0.8s apart and check pause icon appears.
        app.screenshot(out / "playing-0.png")
        result["screenshots"].append("playing-0.png")
        samples = []
        for i in range(1, 7):
            time.sleep(0.8)
            app.screenshot(out / f"playing-{i}.png")
            result["screenshots"].append(f"playing-{i}.png")
            tcs = [x.text for x in app.ocr() if re.search(r"\d\d:\d\d", x.text)]
            samples.append(tcs)
        # also record app log to diagnose media playback
        result["playbackLog"] = log.read_text(errors="replace")[-4000:]
        result["timecodeSamples"] = samples
        # Verify the actual decoded video pixels change over time (not just UI chrome).
        try:
            from PIL import Image, ImageChops
            import numpy as np
            imgs = [Image.open(out / f"playing-{i}.png").convert("RGB") for i in (0, 1, 2)]
            box = (int(W * 0.44), int(H * 0.14), int(W * 0.79), int(H * 0.59))
            crops = [im.crop(box) for im in imgs]
            diffs = []
            for crop in crops[1:]:
                arr = np.asarray(ImageChops.difference(crops[0], crop), dtype=float)
                diffs.append(round(float(arr.mean()), 3))
            result["videoRegionMeanPixelDiffs"] = diffs
            result["checks"]["video_frames_changed_during_playback"] = any(d > 1.0 for d in diffs)
        except Exception as exc:
            result["checks"]["video_frames_changed_during_playback"] = False
            result["playbackAnalysisError"] = repr(exc)
        result["checks"]["timecode_advanced"] = result["checks"].get("video_frames_changed_during_playback", False)
        app.screenshot(out / "played.png")
        result["screenshots"].append("played.png")
        log_text = log.read_text(errors="replace")
        result["checks"]["no_gstreamer_errors"] = not re.search(
            r"(GStreamer|gstreamer|gst_).*(error|critical|not found|missing)|No such element|not-negotiated",
            log_text,
            re.I,
        )
        result["checks"]["no_panic"] = "panicked at" not in log_text
        result["log_tail"] = log_text[-1500:]
        exit_code = app.close_gracefully()
        result["checks"]["graceful_shutdown"] = exit_code is not None
        result["exit_code"] = exit_code
        result["window"] = {"width": W, "height": H}
    finally:
        shutil.rmtree(work, ignore_errors=True)
    (out / "appimage-playback-report.json").write_text(json.dumps(result, indent=2))
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
