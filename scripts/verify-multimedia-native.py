#!/usr/bin/python3
"""Native Xephyr multimedia regression matrix for FrameBridge Studio packages.

Drives the real packaged application (Video Studio media panel + preview/transport) with
isolated XDG profiles. Verifies actual decoded frames and audio streams over WebKitGTK/GStreamer,
not just standalone GStreamer pipelines:
  * video formats/containers: H.264/AAC MP4, HEVC/AAC MP4, AV1/AAC MP4, VP8/Opus WebM,
    VP9/Opus WebM, H.264/AAC MOV, ProRes MOV, H.264/AAC MKV, H.264/Opus MKV, H.264/MP3 MP4,
    H.264/FLAC MKV, H.264/PCM MOV, H.264/Vorbis MKV
  * audio-only inline playback: MP3, WAV, FLAC, M4A/AAC, OGG/Vorbis
  * preview transport pause/seek and real HyperFrames-rendered output preview

Generated fixtures live under OUT_DIR/fixtures; reports/screenshots under OUT_DIR.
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
import tempfile
import time
import uuid

from PIL import Image, ImageChops
import numpy as np

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "test-artifacts/v1.1.0/scripts"))
import fb_native  # noqa: E402

VIDEO_FIXTURES = [
    "h264_aac.mp4",
    "hevc_aac.mp4",
    "av1_aac.mp4",
    "vp8_opus.webm",
    "vp9_opus.webm",
    "h264_aac.mov",
    "prores.mov",
    "h264_aac.mkv",
    "h264_opus.mkv",
    "h264_mp3.mp4",
    "h264_flac.mkv",
    "h264_pcm.mov",
    "h264_vorbis.mkv",
]
AUDIO_FIXTURES = ["tone.mp3", "tone.wav", "tone.flac", "tone.m4a", "tone.ogg"]


def run(cmd, **kwargs):
    return subprocess.run(cmd, check=True, **kwargs)


def generate_fixtures(fixtures: pathlib.Path) -> None:
    fixtures.mkdir(parents=True, exist_ok=True)
    lavfi_v = "testsrc2=s=320x180:r=24:d=2"
    lavfi_a = "sine=frequency=440:duration=2"

    def make(name: str, args: list[str]) -> None:
        out = fixtures / name
        if out.exists() and out.stat().st_size > 0:
            return
        run(["ffmpeg", "-v", "error", "-y", *args, str(out)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    v_h264 = ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"]
    a_aac = ["-c:a", "aac", "-b:a", "96k", "-shortest"]
    make("h264_aac.mp4", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, *v_h264, *a_aac])
    make("hevc_aac.mp4", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, "-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "log-level=error", "-pix_fmt", "yuv420p", "-tag:v", "hvc1", *a_aac])
    make("av1_aac.mp4", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, "-c:v", "libsvtav1", "-preset", "12", "-pix_fmt", "yuv420p", *a_aac])
    make("vp8_opus.webm", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, "-c:v", "libvpx", "-b:v", "400k", "-c:a", "libopus", "-b:a", "64k", "-shortest"])
    make("vp9_opus.webm", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, "-c:v", "libvpx-vp9", "-b:v", "400k", "-deadline", "realtime", "-cpu-used", "8", "-c:a", "libopus", "-b:a", "64k", "-shortest"])
    make("prores.mov", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, "-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le", "-c:a", "pcm_s16le", "-shortest"])
    make("h264_aac.mov", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, *v_h264, *a_aac])
    make("h264_aac.mkv", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, *v_h264, *a_aac])
    make("h264_opus.mkv", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, *v_h264, "-c:a", "libopus", "-b:a", "64k", "-shortest"])
    make("h264_mp3.mp4", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, *v_h264, "-c:a", "libmp3lame", "-b:a", "96k", "-shortest"])
    make("h264_flac.mkv", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, *v_h264, "-c:a", "flac", "-strict", "-2", "-shortest"])
    make("h264_pcm.mov", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, *v_h264, "-c:a", "pcm_s16le", "-shortest"])
    make("h264_vorbis.mkv", ["-f", "lavfi", "-i", lavfi_v, "-f", "lavfi", "-i", lavfi_a, *v_h264, "-c:a", "libvorbis", "-b:a", "96k", "-shortest"])
    make("tone.mp3", ["-f", "lavfi", "-i", lavfi_a, "-c:a", "libmp3lame", "-b:a", "96k"])
    make("tone.wav", ["-f", "lavfi", "-i", lavfi_a, "-c:a", "pcm_s16le"])
    make("tone.flac", ["-f", "lavfi", "-i", lavfi_a, "-c:a", "flac"])
    make("tone.m4a", ["-f", "lavfi", "-i", lavfi_a, "-c:a", "aac", "-b:a", "96k"])
    make("tone.ogg", ["-f", "lavfi", "-i", lavfi_a, "-c:a", "libvorbis", "-b:a", "96k"])


def prepare_profile(work: pathlib.Path, fixture: pathlib.Path) -> tuple[pathlib.Path, pathlib.Path]:
    profile = work / "profile"
    project = work / "project"
    (project / "assets").mkdir(parents=True)
    (project / "out").mkdir()
    shutil.copy2(fixture, project / "assets" / fixture.name)
    (project / "index.html").write_text("<!doctype html><html><body>fixture</body></html>")
    for k in ("data", "config", "cache"):
        (profile / k).mkdir(parents=True, exist_ok=True)
    return profile, project


def launch_env(profile: pathlib.Path, app_path: pathlib.Path) -> dict:
    env = dict(os.environ)
    for k in ("data", "config", "cache"):
        env[f"XDG_{k.upper()}_HOME"] = str(profile / k)
    if app_path.suffix == ".AppImage":
        env.setdefault("APPIMAGE_EXTRACT_AND_RUN", "1")
    return env


def app_argv(path: pathlib.Path) -> list[str]:
    return [str(path / "AppRun")] if path.is_dir() else [str(path)]


def seed_project(profile: pathlib.Path, project: pathlib.Path, app_path: pathlib.Path, env: dict, display_env: dict | None = None) -> None:
    # First launch creates the SQLite schema.
    env2 = dict(env)
    if display_env:
        env2.update(display_env)
    app = fb_native.App(app_argv(app_path), env2, profile / "app1.log")
    app.start()
    time.sleep(2.5)
    app.close_gracefully()
    db = profile / "data/framebridge-rust-studio/framebridge.db"
    conn = sqlite3.connect(str(db))
    try:
        cols = [r[1] for r in conn.execute("PRAGMA table_info(projects)")]
        now = "2026-12-21T12:00:00+00:00"
        row = {
            "id": str(uuid.uuid4()), "name": "MM Audit Fixture", "root_path": str(project),
            "engine_id": "hyperframes", "agent_profile_id": None, "model_id": None,
            "selected_skills_json": "[]", "archived": 0, "template_id": None,
            "created_at": now, "updated_at": now, "last_opened_at": now,
        }
        keys = [k for k in row if k in cols]
        conn.execute("DELETE FROM projects WHERE root_path = ?", (str(project),))
        conn.execute(
            f"INSERT INTO projects ({','.join(keys)}) VALUES ({','.join('?' for _ in keys)})",
            [row[k] for k in keys],
        )
        conn.commit()
    finally:
        conn.close()


def pulse_inputs() -> str:
    try:
        return subprocess.run(["pactl", "list", "short", "sink-inputs"], capture_output=True, text=True, timeout=3).stdout.strip()
    except Exception as exc:
        return f"ERR {exc}"


def locate_play_button(shot: pathlib.Path) -> tuple[int, int]:
    arr = np.asarray(Image.open(shot).convert("RGB")).astype(int)
    hh, ww, _ = arr.shape
    yy, xx = np.mgrid[0:hh, 0:ww]
    mask = (arr[:, :, 0] > 170) & (arr[:, :, 1] > 220) & (arr[:, :, 2] < 160) & (xx > ww * 0.44) & (xx < ww * 0.60) & (yy > hh * 0.55) & (yy < hh * 0.78)
    ys, xs = np.where(mask)
    if len(xs) == 0:
        raise RuntimeError(f"play button not found in {shot}")
    return int(xs.mean()), int(ys.mean())


def open_app_with_fixture(app_path: pathlib.Path, profile: pathlib.Path, env: dict, log: pathlib.Path, display_env: dict | None = None) -> fb_native.App:
    env2 = dict(env)
    if display_env:
        env2.update(display_env)
    app = fb_native.App(app_argv(app_path), env2, log)
    app.start()
    time.sleep(4.5)
    return app


def test_video(app_path: pathlib.Path, fixture: pathlib.Path, out_dir: pathlib.Path, display_env: dict, base_pulse: str = "") -> dict:
    work = pathlib.Path(tempfile.mkdtemp(prefix="fb-mm-v-", dir=out_dir))
    try:
        profile, project = prepare_profile(work, fixture)
        env = launch_env(profile, app_path)
        seed_project(profile, project, app_path, env, display_env)
        log = profile / "app2.log"
        app = open_app_with_fixture(app_path, profile, env, log, display_env)
        try:
            left, top, W, H = app.origin()
            d = out_dir / "screens" / fixture.name.replace(".", "_")
            d.mkdir(parents=True, exist_ok=True)
            loaded = d / "loaded.png"
            app.screenshot(loaded)
            loaded_text = " ".join(w.text.lower() for w in app.ocr())
            px, py = locate_play_button(loaded)
            pulse_before = pulse_inputs()
            app.click(px, py, pause=0.35)
            samples = []
            pulse_during = []
            for i in range(4):
                time.sleep(0.45)
                p = d / f"play-{i}.png"
                app.screenshot(p)
                samples.append(p)
                pulse_during.append(pulse_inputs())
            im0 = Image.open(loaded).convert("RGB")
            box = (int(im0.width * 0.452), int(im0.height * 0.175), int(im0.width * 0.779), int(im0.height * 0.506))
            # Measure the picture, excluding static pillarboxes on portrait clips.
            width, height = map(int, subprocess.check_output([
                "ffprobe", "-v", "error", "-select_streams", "v:0",
                "-show_entries", "stream=width,height", "-of", "csv=p=0", str(fixture),
            ], text=True).strip().split(","))
            if 0 < width < height:
                center = (box[0] + box[2]) // 2
                half = max(1, int((box[3] - box[1]) * width / height / 2))
                box = (center - half, box[1], center + half, box[3])
            crops = [im0.crop(box)] + [Image.open(p).convert("RGB").crop(box) for p in samples]
            diffs = [round(float(np.asarray(ImageChops.difference(crops[0], c), dtype=float).mean()), 3) for c in crops[1:]]
            pair_diffs = [round(float(np.asarray(ImageChops.difference(crops[i], crops[i + 1]), dtype=float).mean()), 3) for i in range(1, len(crops) - 1)]
            play_means = [round(float(np.asarray(c, dtype=float).mean()), 2) for c in crops[1:]]
            play_stds = [round(float(np.asarray(c, dtype=float).std()), 2) for c in crops[1:]]
            raw = log.read_text(errors="replace")
            warnings = [line for line in raw.splitlines() if re.search(r"(not found|No such|not-negotiated|missing plugin)", line, re.I)]
            # A static error pane or first frame can differ from the cached poster.
            # Moving fixtures must also change between post-click samples.
            video_played = (max(pair_diffs) > 0.5 and max(diffs) > 2.0
                            and max(play_means) > 15.0 and max(play_stds) > 5.0)
            audio_started = any(p and p != base_pulse for p in pulse_during)
            return {
                "fixture": fixture.name,
                "sampleRegion": box,
                "videoFramesDecoded": video_played,
                "audioStreamStarted": audio_started,
                "pulseBeforeClick": pulse_before,
                "pulseDuringPlayback": pulse_during,
                "videoRegionMeanDiffs": diffs,
                "playPairDiffs": pair_diffs,
                "playFrameMeans": play_means,
                "playFrameStds": play_stds,
                "codecErrorInUi": "codec error" in loaded_text or "codec error" in " ".join(w.text.lower() for w in app.ocr()),
                "gstreamerWarnings": warnings[:5],
                "exitCode": app.close_gracefully(),
            }
        finally:
            if app.proc and app.proc.poll() is None:
                app.proc.terminate()
    finally:
        shutil.rmtree(work, ignore_errors=True)


def test_audio(app_path: pathlib.Path, fixture: pathlib.Path, out_dir: pathlib.Path, display_env: dict, base_pulse: str = "") -> dict:
    work = pathlib.Path(tempfile.mkdtemp(prefix="fb-mm-a-", dir=out_dir))
    try:
        profile, project = prepare_profile(work, fixture)
        env = launch_env(profile, app_path)
        seed_project(profile, project, app_path, env, display_env)
        log = profile / "app2.log"
        app = open_app_with_fixture(app_path, profile, env, log, display_env)
        try:
            left, top, W, H = app.origin()
            d = out_dir / "screens" / ("audio_" + fixture.name.replace(".", "_"))
            d.mkdir(parents=True, exist_ok=True)
            # Select the audio fixture row via OCR (layout rows shift with filter chip wrapping).
            fixture_hits = [w for w in app.ocr() if fixture.name.lower() in w.text.lower() and w.cx > int(W * 0.78)]
            if fixture_hits:
                app.click(fixture_hits[0].cx, fixture_hits[0].cy, pause=0.9)
            else:
                app.click(int(W * 0.865), int(H * 0.435), pause=0.9)
            time.sleep(0.8)
            selected = d / "selected.png"
            app.screenshot(selected)
            selected_text = " ".join(w.text.lower() for w in app.ocr())
            pulse_before = pulse_inputs()
            # Native <audio controls> play button in the inline quick preview panel.
            app.click(int(W * 0.822), int(H * 0.953), pause=0.45)
            samples = []
            pulse_during = []
            for i in range(4):
                time.sleep(0.45)
                p = d / f"play-{i}.png"
                app.screenshot(p)
                samples.append(p)
                pulse_during.append(pulse_inputs())
            box = (int(W * 0.79), int(H * 0.88), int(W * 0.99), int(H * 0.985))
            crops = [Image.open(selected).convert("RGB").crop(box)] + [Image.open(p).convert("RGB").crop(box) for p in samples]
            diffs = [round(float(np.asarray(ImageChops.difference(crops[0], c), dtype=float).mean()), 3) for c in crops[1:]]
            after_text = " ".join(w.text.lower() for w in app.ocr())
            raw = log.read_text(errors="replace")
            warnings = [line for line in raw.splitlines() if re.search(r"(not found|No such|not-negotiated|missing plugin)", line, re.I)]
            duration_visible = re.search(r"\b0?0:02\b", selected_text + " " + after_text)
            audio_played = max(diffs) > 0.3 and duration_visible is not None
            return {
                "fixture": fixture.name,
                "audioPlayback": audio_played,
                "inlinePlayerProgressMeanDiffs": diffs,
                "pulseBeforeNew": bool(pulse_before and pulse_before != base_pulse),
                "pulseDuringNew": any(p and p != base_pulse for p in pulse_during),
                "pulseBeforeRaw": pulse_before,
                "pulseDuringRaw": pulse_during,
                "codecErrorInUi": "codec error" in selected_text,
                "gstreamerWarnings": warnings[:5],
                "exitCode": app.close_gracefully(),
            }
        finally:
            if app.proc and app.proc.poll() is None:
                app.proc.terminate()
    finally:
        shutil.rmtree(work, ignore_errors=True)


def test_seek(app_path: pathlib.Path, fixture: pathlib.Path, out_dir: pathlib.Path, display_env: dict) -> dict:
    work = pathlib.Path(tempfile.mkdtemp(prefix="fb-mm-s-", dir=out_dir))
    try:
        profile, project = prepare_profile(work, fixture)
        env = launch_env(profile, app_path)
        seed_project(profile, project, app_path, env, display_env)
        log = profile / "app2.log"
        app = open_app_with_fixture(app_path, profile, env, log, display_env)
        try:
            left, top, W, H = app.origin()
            d = out_dir / "screens" / "seek"
            d.mkdir(parents=True, exist_ok=True)
            app.screenshot(d / "before.png")
            before_ocr = " ".join(w.text for w in app.ocr())
            im = np.asarray(Image.open(d / "before.png").convert("RGB")).astype(int)
            hh, ww, _ = im.shape
            # Find the white seek thumb in the preview transport slider row.
            white = (im[:, :, 0] > 200) & (im[:, :, 1] > 200) & (im[:, :, 2] > 200)
            yy, xx = np.mgrid[0:hh, 0:ww]
            region = white & (xx > ww * 0.44) & (xx < ww * 0.56) & (yy > hh * 0.628) & (yy < hh * 0.648)
            ys, xs = np.where(region)
            if len(xs) == 0:
                raise RuntimeError("seek thumb not found")
            thumb_x, thumb_y = int(xs.mean()), int(ys.mean())
            # Click ~60% along the timeline slider (track extends right from thumb).
            seek_x = int(thumb_x + (ww * 0.64 - thumb_x) * 0.55)
            app.click(seek_x, thumb_y, pause=0.8)
            app.screenshot(d / "after-seek.png")
            after_ocr = " ".join(w.text for w in app.ocr())
            box = (int(ww * 0.452), int(hh * 0.175), int(ww * 0.779), int(hh * 0.506))
            b = Image.open(d / "before.png").convert("RGB").crop(box)
            a = Image.open(d / "after-seek.png").convert("RGB").crop(box)
            diff = round(float(np.asarray(ImageChops.difference(b, a), dtype=float).mean()), 3)
            times = re.findall(r"00:0[0-9]\.[0-9]{2}", after_ocr)
            return {
                "seekClickedAt": [seek_x, thumb_y],
                "videoFrameChanged": diff > 2.0,
                "frameMeanDiff": diff,
                "timeBefore": before_ocr[:200],
                "timeAfter": times[:6],
                "exitCode": app.close_gracefully(),
            }
        finally:
            if app.proc and app.proc.poll() is None:
                app.proc.terminate()
    finally:
        shutil.rmtree(work, ignore_errors=True)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--app", type=pathlib.Path, required=True, help="AppImage or extracted AppDir (squashfs-root)")
    ap.add_argument("--out", type=pathlib.Path, required=True)
    ap.add_argument("--display", type=int, default=158)
    ap.add_argument("--only", default="all", choices=["all", "videos", "audio", "seek", "hyperframes"])
    ap.add_argument("--hyperframes-video", type=pathlib.Path)
    args = ap.parse_args()
    app_path = args.app.resolve()
    out_dir = args.out.resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    fixtures = out_dir / "fixtures"
    generate_fixtures(fixtures)
    report = {"app": str(app_path), "display": args.display, "results": {}}
    with fb_native.Display(args.display, "1600x1000x24"):
        display_env = {"DISPLAY": os.environ["DISPLAY"], "XAUTHORITY": os.environ.get("XAUTHORITY", "")}
        if args.only in ("all", "videos", "hyperframes"):
            video_names = VIDEO_FIXTURES if args.only in ("all", "videos") else []
            extra = None
            if args.hyperframes_video:
                extra = fixtures / "hyperframes_preview.mp4"
                shutil.copy2(args.hyperframes_video, extra)
                video_names = video_names + [extra.name]
            report["results"]["videos"] = {}
            for name in video_names:
                base_pulse = pulse_inputs()
                res = test_video(app_path, fixtures / name, out_dir, display_env, base_pulse)
                report["results"]["videos"][name] = res
                print(f"[video] {name}: decoded={res['videoFramesDecoded']} audio={res['audioStreamStarted']} err={res['codecErrorInUi']} exit={res['exitCode']}", flush=True)
        if args.only in ("all", "audio"):
            report["results"]["audio"] = {}
            for name in AUDIO_FIXTURES:
                base_pulse = pulse_inputs()
                res = test_audio(app_path, fixtures / name, out_dir, display_env, base_pulse)
                report["results"]["audio"][name] = res
                print(f"[audio] {name}: playback={res['audioPlayback']} pulse={res['pulseDuringNew']} err={res['codecErrorInUi']} exit={res['exitCode']}", flush=True)
        if args.only in ("all", "seek"):
            res = test_seek(app_path, fixtures / "h264_aac.mp4", out_dir, display_env)
            report["results"]["seek"] = res
            print(f"[seek] changed={res['videoFrameChanged']} diff={res['frameMeanDiff']} times={res['timeAfter']} exit={res['exitCode']}", flush=True)
    (out_dir / "multimedia-native-report.json").write_text(json.dumps(report, indent=2))
    print(f"REPORT {out_dir / 'multimedia-native-report.json'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
