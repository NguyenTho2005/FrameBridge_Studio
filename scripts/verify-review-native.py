#!/usr/bin/python3
"""Native Xephyr/metacity smoke verification for the new review panels and workspace tabs.

Launches the real FrameBridge binary with isolated XDG directories, seeds one isolated project,
opens both review panels, verifies visible localized controls through OCR, and saves evidence.
"""
import json
import os
import pathlib
import sqlite3
import sys
import time
import uuid

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "test-artifacts/v1.1.0/scripts"))
import fb_native  # noqa: E402


def launch(binary, out_dir, profile):
    env = dict(os.environ)
    for k in ("data", "config", "cache"):
        d = profile / k
        d.mkdir(parents=True, exist_ok=True)
        env[f"XDG_{k.upper()}_HOME"] = str(d)
    log = profile / "app.log"
    app = fb_native.App([str(binary)], env, log)
    app.start()
    return app, env, log


def seed_project(env, out_dir):
    data_dir = pathlib.Path(env["XDG_DATA_HOME"]) / "framebridge-rust-studio"
    db = data_dir / "framebridge.db"
    project_root = out_dir / "fixture-project"
    project_root.mkdir(parents=True, exist_ok=True)
    (project_root / "index.html").write_text(
        "<!doctype html><html><body><h1>FrameBridge native review fixture</h1></body></html>",
        encoding="utf-8",
    )
    (project_root / "notes.md").write_text("Creative brief: clean flat-vector educational short.\n", encoding="utf-8")
    (project_root / "out").mkdir(exist_ok=True)
    now = "2026-12-21T09:00:00+00:00"
    pid = str(uuid.uuid4())
    conn = sqlite3.connect(str(db))
    try:
        cols = [r[1] for r in conn.execute("PRAGMA table_info(projects)")]
        row = {
            "id": pid,
            "name": "Native Review Fixture",
            "root_path": str(project_root),
            "engine_id": "hyperframes",
            "agent_profile_id": None,
            "model_id": None,
            "selected_skills_json": "[]",
            "archived": 0,
            "template_id": None,
            "created_at": now,
            "updated_at": now,
            "last_opened_at": now,
        }
        conn.execute("DELETE FROM projects WHERE root_path = ?", (str(project_root),))
        keys = [k for k in row if k in cols]
        conn.execute(
            f"INSERT INTO projects ({','.join(keys)}) VALUES ({','.join('?' for _ in keys)})",
            [row[k] for k in keys],
        )
        conn.commit()
    finally:
        conn.close()
    return pid, project_root


def click_word(app, predicate, timeout=8, pause=0.4):
    deadline = time.monotonic() + timeout
    while True:
        words = app.ocr()
        for w in words:
            if predicate(w):
                app.click(w.cx, w.cy, pause=pause)
                return w
        if time.monotonic() >= deadline:
            raise LookupError("OCR word predicate not found")
        time.sleep(0.4)


def main():
    binary = pathlib.Path(sys.argv[1]).resolve()
    out_dir = pathlib.Path(sys.argv[2]).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    report = {"binary": str(binary), "checks": {}, "screenshots": []}

    with fb_native.Display(int(os.environ.get("FRAMEBRIDGE_TEST_DISPLAY", "146")), "1600x1000x24"):
        profile = out_dir / "profile"
        app, env, log = launch(binary, out_dir, profile)
        try:
            time.sleep(3.0)
            app.close_gracefully()
        except Exception:
            app = None
        try:
            app, env, log = launch(binary, out_dir, profile)
            report["mapped_ms"] = app.mapped_ms
            time.sleep(4.0)
            project_id, project_root = seed_project(env, out_dir)
            # restart so the seeded project is loaded as the recent active project
            app.close_gracefully()
            app, env, log = launch(binary, out_dir, profile)
            time.sleep(4.5)
            report["mapped_ms_with_project"] = app.mapped_ms

            def shot(name):
                path = out_dir / name
                app.screenshot(path)
                report["screenshots"].append(name)
                return path

            # Video Studio + project
            shot("01-video-studio-project.png")
            words = app.ocr()
            texts = " ".join(w.text.lower() for w in words)
            report["checks"]["studio_project_loaded"] = "native review fixture" in texts or "fixture" in texts

            # Open Studio AI Review panel via compact control near preview/render actions
            try:
                left, top, width, height = app.origin()
                w = click_word(
                    app,
                    lambda w: "review" in w.text.lower()
                    and 55 < w.cy < 190
                    and width * 0.35 < w.cx < width * 0.85,
                    timeout=8,
                )
                time.sleep(1.8)
                shot("02-studio-review-panel-en-dark.png")
                line_words = " ".join(x.text.lower() for x in app.ocr())
                report["checks"]["studio_review_panel_opened"] = any(
                    s in line_words for s in ("review draft", "review scene", "auto-refine", "self-refine", "review current")
                )
                report["checks"]["studio_review_panel_ocr_sample"] = line_words[:600]
            except Exception as exc:
                report["checks"]["studio_review_panel_error"] = repr(exc)

            # Dashboard + Script Studio tabs regression smoke
            try:
                app.click_text("Dashboard", timeout=6)
                time.sleep(1.5)
                shot("03-dashboard.png")
                line_words = " ".join(x.text.lower() for x in app.ocr())
                report["checks"]["dashboard_loads"] = any(
                    s in line_words for s in ("production hub", "recent projects", "projects", "new project")
                )
            except Exception as exc:
                report["checks"]["dashboard_error"] = repr(exc)
            try:
                app.click_text("Script Studio", timeout=6)
                time.sleep(1.5)
                shot("04-script-studio.png")
                line_words = " ".join(x.text.lower() for x in app.ocr())
                report["checks"]["script_studio_loads"] = any(
                    s in line_words for s in ("script", "storyboard", "scenes", "screenplay")
                )
            except Exception as exc:
                report["checks"]["script_studio_error"] = repr(exc)

            # Video Editor tab
            try:
                left, top, width, height = app.origin()
                app.click_text("Video Editor", timeout=6)
                # Wait for the lazy workspace chunk to render past its loading placeholder
                deadline = time.monotonic() + 25
                while time.monotonic() < deadline:
                    time.sleep(1.0)
                    words = " ".join(w.text.lower() for w in app.ocr())
                    if "export" in words or "command" in words or "timeline" in words:
                        break
                time.sleep(2.0)
                raw = log.read_text(errors="replace")
                report["checks"]["nle_lazy_runtime_initialized"] = "NLE Video Editor runtime lazily initialized" in raw
                shot("05-video-editor.png")

                # Open NLE AI Review panel (toolbar button sits just left of Settings/Export).
                try:
                    export_word = None
                    deadline = time.monotonic() + 8
                    while time.monotonic() < deadline and export_word is None:
                        for w in app.ocr():
                            if "export" in w.text.lower() and w.cy < 130:
                                export_word = w
                                break
                        if export_word is None:
                            time.sleep(0.4)
                    if export_word is None:
                        raise LookupError("Export toolbar button not found")
                    app.click(export_word.cx - 135, export_word.cy, pause=0.4)
                    time.sleep(1.8)
                    shot("06-nle-review-panel-en-dark.png")
                    line_words = " ".join(x.text.lower() for x in app.ocr())
                    report["checks"]["nle_review_panel_opened"] = any(
                        s in line_words for s in ("self-refinement", "review only", "auto-fix", "budget", "analyze timeline")
                    )
                    report["checks"]["nle_review_panel_ocr_sample"] = line_words[:600]
                except Exception as exc:
                    report["checks"]["nle_review_panel_error"] = repr(exc)

                # Toggle language to Vietnamese while panel is open
                try:
                    click_word(
                        app,
                        lambda w: "en" in w.text.lower() and w.cy < 55 and w.cx > width * 0.65,
                        timeout=6,
                    )
                    time.sleep(1.8)
                    shot("07-nle-review-panel-vi-dark.png")
                    line_words = " ".join(x.text.lower() for x in app.ocr())
                    report["checks"]["nle_review_panel_vi_opened"] = any(
                        s in line_words for s in ("tự tinh chỉnh", "tinh chinh", "chỉ đánh giá", "chi danh gia", "tự sửa", "ngân sách", "ngansach", "đánh giá", "danh gia")
                    )
                    report["checks"]["nle_review_panel_vi_ocr_sample"] = line_words[:600]
                    # toggle back to EN
                    try:
                        click_word(
                            app,
                            lambda w: ("vi" in w.text.lower() or "en" in w.text.lower())
                            and w.cy < 55
                            and w.cx > width * 0.65,
                            timeout=4,
                        )
                    except Exception:
                        pass
                except Exception as exc:
                    report["checks"]["nle_review_panel_vi_error"] = repr(exc)
            except Exception as exc:
                report["checks"]["nle_error"] = repr(exc)

            # close gracefully and confirm exit
            exit_code = app.close_gracefully()
            report["checks"]["graceful_shutdown"] = exit_code is not None
            report["exit_code"] = exit_code
            raw = log.read_text(errors="replace")
            report["checks"]["no_panic_in_log"] = "panicked at" not in raw
            report["log_tail"] = raw[-2500:]
        finally:
            if app and app.proc and app.proc.poll() is None:
                app.proc.terminate()
                try:
                    app.proc.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    app.proc.kill()

    (out_dir / "native-review-report.json").write_text(json.dumps(report, indent=2))
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
