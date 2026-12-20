#!/usr/bin/env python3
"""Native package matrix: AppImage (FUSE + extract-and-run), DEB, RPM on isolated profiles."""
from __future__ import annotations

import json
import os
import pathlib
import shutil
import subprocess
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from fb_native import App, Display, extract_deb, extract_rpm  # noqa: E402
from e2e_common import (  # noqa: E402
    ROOT, app_env, seed_profile, seed_fixture_project, ffprobe, process_tree,
)

ART = ROOT / "test-artifacts/v1.1.0/packages/native"
WORK = pathlib.Path("/tmp/fb110/matrix")
PKG = ROOT / "dist-packages"
APPIMAGE = PKG / "framebridge-rust-studio_1.1.0_amd64.AppImage"
DEB = PKG / "framebridge-rust-studio_1.1.0_amd64.deb"
RPM = PKG / "framebridge-rust-studio-1.1.0-1.x86_64.rpm"


def audio_sink():
    result = subprocess.run(["pactl", "list", "sink-inputs"], capture_output=True, text=True)
    return "\n".join(
        line for line in result.stdout.splitlines()
        if any(k in line for k in ("Sink Input", "Corked", "application.name", "Mute:", "Sample Specification"))
    )


def run_ui_checks(kind: str, argv, profile: pathlib.Path, env_extra: dict | None = None,
                  timeout: int = 60):
    out = ART / kind
    out.mkdir(parents=True, exist_ok=True)
    env = app_env(profile, env_extra)
    if env_extra and any(v is None for v in env_extra.values()):
        for k, v in env_extra.items():
            if v is None:
                env.pop(k, None)
    log_path = out / "launch.log"
    app = App(argv, env, log_path, cwd=WORK)
    result = {"kind": kind, "argv": [str(a) for a in argv]}
    try:
        app.start(timeout=timeout)
        result["mapped_ms"] = app.mapped_ms
        time.sleep(7.0)
        app.screenshot(out / "01-startup.png")
        texts = " ".join(w.text for w in app.ocr())
        result["startup_ocr"] = texts[:800]
        result["window_px"] = app.origin()[2:]
        result["project_visible"] = "Package" in texts and "Fixture" in texts
        result["hyperframes_visible"] = "HyperFrames" in texts
        # Engine discovery via Settings -> Engines tab.
        try:
            app.click(1372, 22)
            time.sleep(0.8)
            app.click_text("Engines", exact=True, timeout=4)
            time.sleep(0.8)
            app.screenshot(out / "02-settings-engines.png")
            eng_text = " ".join(w.text for w in app.ocr())
            result["engine_settings_visible"] = "HyperFrames" in eng_text and "RAEA" in eng_text
            result["engine_ocr"] = eng_text[:600]
            app.key("Escape")
            time.sleep(0.7)
        except Exception as error:
            result["engine_settings_error"] = str(error)
            try:
                app.key("Escape")
            except Exception:
                pass
        # Playback audio + transport + timeline seek.
        try:
            app.click(697, 607)
            time.sleep(1.2)
            app.screenshot(out / "03-playing.png")
            audio = audio_sink()
            (out / "audio-sink.txt").write_text(audio)
            result["audio_sink"] = audio
            result["audio_active"] = "Corked: no" in audio and "framebridge" in audio.lower()
            before_words = " ".join(w.text for w in app.ocr())
            app.click(697, 607)
            time.sleep(0.5)
            app.click(953, 725)
            time.sleep(0.8)
            app.screenshot(out / "04-seek.png")
            after_words = " ".join(w.text for w in app.ocr())
            result["seek_screenshots_differ"] = (out / "03-playing.png").stat().st_size != (out / "04-seek.png").stat().st_size
            result["timecode_after_seek"] = [w for w in after_words.split() if ":" in w and "." in w][:8]
            result["play_settings_log_clean"] = "appsink" not in log_path.read_text(errors="replace").lower()
        except Exception as error:
            result["playback_error"] = str(error)
            app.screenshot(out / "03b-playback-error.png")
        # Media panel lists the rendered output and clicking it switches preview.
        try:
            app.click_text("draft_fixture.mp4", timeout=4)
            time.sleep(0.8)
            app.screenshot(out / "05-media-selected.png")
            result["media_listed"] = True
        except Exception as error:
            result["media_listed"] = False
            result["media_error"] = str(error)
        result["exit_status"] = app.close_gracefully()
        result["children_after_close"] = [
            {"pid": pid, "name": name}
            for pid, name in process_tree(app.proc.pid)
            if pid != app.proc.pid and app.proc.poll() is not None
        ] if app.proc.poll() is None else []
        # Confirm no leftover app process.
        time.sleep(0.5)
        alive = pathlib.Path(f"/proc/{app.proc.pid}").exists()
        result["process_alive_after_close"] = alive
    except Exception as error:
        result["error"] = f"{type(error).__name__}: {error}"
        try:
            app.screenshot(out / "99-error.png")
        except Exception:
            pass
        result["log_tail"] = log_path.read_text(errors="replace")[-2500:] if log_path.exists() else ""
        app.kill()
    # Reopen the same package/profile to verify project persistence.
    try:
        reopen = App(argv, env, out / "reopen.log", cwd=WORK)
        reopen.start(timeout=timeout)
        time.sleep(7.0)
        reopen.screenshot(out / "06-reopened.png")
        re_text = " ".join(w.text for w in reopen.ocr())
        result["reopen_project_visible"] = "Package" in re_text and "Fixture" in re_text
        result["reopen_exit_status"] = reopen.close_gracefully()
    except Exception as error:
        result["reopen_error"] = f"{type(error).__name__}: {error}"
        if (out / "reopen.log").exists():
            result["reopen_log_tail"] = (out / "reopen.log").read_text(errors="replace")[-1500:]
    result["pass"] = bool(
        result.get("project_visible")
        and result.get("hyperframes_visible")
        and result.get("engine_settings_visible")
        and result.get("audio_active")
        and result.get("seek_screenshots_differ")
        and result.get("media_listed")
        and result.get("reopen_project_visible")
        and result.get("exit_status") == 0
        and not result.get("process_alive_after_close")
    )
    return result


def main():
    ART.mkdir(parents=True, exist_ok=True)
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    report = {"appimage": {}, "deb": {}, "rpm": {}, "pass": False}

    deb_bin = extract_deb(DEB, WORK / "deb")
    rpm_bin = extract_rpm(RPM, WORK / "rpm")

    def prep_profile(label: str):
        profile = WORK / label / "profile"
        env = app_env(profile)
        # Bootstrap creates the real schema before seeding.
        if label.startswith("appimage"):
            boot_argv = [APPIMAGE]
            env = app_env(profile, {"APPIMAGE_EXTRACT_AND_RUN": "1"})
        elif label.startswith("deb"):
            boot_argv = [deb_bin]
        else:
            boot_argv = [rpm_bin]
        boot = App(boot_argv, env, WORK / label / "bootstrap.log")
        boot.start(timeout=60)
        time.sleep(1.3)
        boot.close_gracefully()
        seed_profile(env, opencode=True)
        fixture = seed_fixture_project(env, "Package Fixture")
        return profile, fixture, env

    with Display(131, screen="1500x1000x24") as _display:
        # --- AppImage direct FUSE ---
        profile, fixture, _ = prep_profile("appimage-fuse")
        fuse_env = app_env(profile)
        fuse_env.pop("APPIMAGE_EXTRACT_AND_RUN", None)
        fuse_env.pop("APPDIR", None)
        fuse_env.pop("APPIMAGE", None)
        out = ART / "appimage-fuse"
        out.mkdir(parents=True, exist_ok=True)
        fuse_result = {"kind": "appimage-fuse"}
        # Probe direct FUSE launch first.
        probe = App([APPIMAGE], fuse_env, out / "fuse-probe.log")
        try:
            probe.start(timeout=35)
            probe.mapped_ms = probe.mapped_ms
            fuse_result["fuse_mapped_ms"] = probe.mapped_ms
            probe.close_gracefully()
            fuse_result["direct_fuse_available"] = True
        except Exception as error:
            fuse_result["direct_fuse_available"] = False
            fuse_result["direct_fuse_error"] = f"{type(error).__name__}: {error}"
            fuse_result["fuse_log_tail"] = (out / "fuse-probe.log").read_text(errors="replace")[-1500:]
            probe.kill()
        if fuse_result["direct_fuse_available"]:
            # FUSE works: run full checks through direct FUSE.
            fuse_result = run_ui_checks("appimage-fuse", [APPIMAGE], profile, {"APPIMAGE_EXTRACT_AND_RUN": None})
            fuse_result["direct_fuse_available"] = True
        report["appimage"]["direct_fuse"] = fuse_result

        # --- AppImage extract-and-run ---
        profile, fixture, _ = prep_profile("appimage-extract")
        ext = run_ui_checks("appimage-extract", [APPIMAGE], profile, {"APPIMAGE_EXTRACT_AND_RUN": "1"})
        ext["runtime_mode"] = "extract-and-run"
        report["appimage"]["extract_and_run"] = ext
        report["appimage"]["fixture_ffprobe"] = ffprobe(fixture["mp4"])
        report["appimage"]["pass"] = bool(ext.get("pass"))

        # --- DEB extracted ---
        profile, fixture, _ = prep_profile("deb")
        report["deb"] = run_ui_checks("deb", [deb_bin], profile)
        report["deb"]["system_install"] = "UNVERIFIED (no authorized sudo/package-manager installation performed)"

        # --- RPM extracted ---
        profile, fixture, _ = prep_profile("rpm")
        report["rpm"] = run_ui_checks("rpm", [rpm_bin], profile)
        report["rpm"]["system_install"] = "UNVERIFIED (no RPM-based host or authorized system installation available)"

        report["pass"] = bool(
            report["appimage"]["pass"]
            and (not report["appimage"]["direct_fuse"].get("direct_fuse_available")
                 or report["appimage"]["direct_fuse"].get("pass"))
            and report["deb"].get("pass") and report["rpm"].get("pass")
        )
    (ART / "matrix-report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False))
    print(json.dumps(report, indent=2, ensure_ascii=False)[:16000])


if __name__ == "__main__":
    main()
