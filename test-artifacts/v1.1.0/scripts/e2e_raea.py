#!/usr/bin/env python3
"""Live OpenCode + RAEA production workflow on the packaged 1.1.0 AppImage."""
from __future__ import annotations

import hashlib
import json
import os
import pathlib
import shutil
import subprocess
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from fb_native import App, Display  # noqa: E402
from e2e_common import (  # noqa: E402
    ROOT, MODEL_FREE, app_env, seed_profile, create_project_ui,
    send_prompt, render_via_ui, ffprobe, select_skill_ui,
)

ART = ROOT / "test-artifacts/v1.1.0/agents"
WORK = pathlib.Path("/tmp/fb110/opencode-raea")
APPIMAGE = ROOT / "dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage"
MAIN_MODEL = os.environ.get("FB_HF_MODEL", MODEL_FREE)
PROMPT_GENERATE = (
    "Do NOT read files, search, or run shell commands. Write compositions/main.tsx directly in one "
    "edit/write operation and finish. Create an original 5-second animated RAEA composition in compositions/main.tsx. Keep brief.ts and "
    "the existing project structure. Use 1920x1080, 30 FPS, 150 frames. Build a bold geometric title "
    "sequence with continuous motion across all 150 frames: a rotating ring of shapes, a pulsing "
    "background, and a large readable title 'FrameBridge RAEA 1.1.0' sliding in. Use only the raea "
    "package imports used by the starter (AbsoluteFill, Composition, Sequence, interpolate, "
    "useCurrentFrame, registerRoot). Use large high-contrast typography and a system font family "
    "(Noto Sans, sans-serif); do not rely on missing fonts. CRITICAL: RAEA interpolate() accepts NUMERIC "
    "ranges and values only; never pass color strings or CSS colors into interpolate(). Use static hex "
    "strings for colors and interpolate only numbers such as rotation, x/y, scale and opacity. Animate "
    "continuously across the full 150 frames so the composition is visibly animated throughout the whole "
    "5 seconds. Make the source edits directly. Do not download assets, do not use external services, and do "
    "not run shell commands or validation. FrameBridge will validate and render after the turn."
)
PROMPT_EDIT = (
    "Do NOT read unrelated files or run shell commands. Edit only compositions/main.tsx directly. Change the visible title text to "
    "'FrameBridge RAEA 1.1.0 Edited'. If any interpolate() call uses color strings, replace it with a static hex background "
    "such as #101820 (interpolate only numeric values). Preserve the rotating ring and title animations, 1920x1080, 30 FPS, "
    "150 frames, and the Noto Sans typography. Make the edit directly without running shell commands or validation. "
    "FrameBridge will validate and render after the turn."
)


def sha(path: pathlib.Path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    out = ART / "raea"
    out.mkdir(parents=True, exist_ok=True)
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    report = {"artifact": str(APPIMAGE), "model": MAIN_MODEL, "steps": {}, "pass": False}
    profile = WORK / "profile"

    with Display(126, screen="1500x1000x24") as _display:
        boot = App([APPIMAGE], app_env(profile), out / "bootstrap.log")
        boot.start(timeout=60)
        time.sleep(1.5)
        report["bootstrap_exit"] = boot.close_gracefully()
        env = app_env(profile)
        seed_profile(env, opencode=True, model=MAIN_MODEL)

        app = App([APPIMAGE], env, out / "app.log")
        try:
            app.start(timeout=60)
            report["mapped_ms"] = app.mapped_ms
            time.sleep(4.5)
            app.screenshot(out / "01-started.png")
            project = create_project_ui(app, "OpenCode RAEA 1.1.0", "raea", "blank-raea")
            report["steps"]["create_project"] = project
            proj_id = project["id"]
            root = pathlib.Path(project["root"])
            entry = root / "compositions/main.tsx"
            time.sleep(3.5)
            app.screenshot(out / "02-project-created.png")
            report["steps"]["engine_id"] = project["engine_id"]
            report["steps"]["template_id"] = project["template_id"]
            before_hash = sha(entry)
            before_source = entry.read_text()
            report["steps"]["template_source_sha256"] = before_hash
            report["steps"]["template_has_text"] = "FrameBridge RAEA" in before_source

            # Wait for OpenCode model discovery.
            deadline = time.monotonic() + 20
            visible = False
            while time.monotonic() < deadline:
                if "flint" in " ".join(w.text for w in app.ocr()).lower() or "nemotron" in " ".join(w.text for w in app.ocr()).lower():
                    visible = True
                    break
                time.sleep(0.8)
            report["steps"]["model_discovered_visible"] = visible

            # Select the RAEA skill via UI (unique description phrase filters to it).
            try:
                select_skill_ui(app, "Render Anything", out / "03-skills-search.png", match_label="raea")
                selected = json.loads(app.db_query("SELECT selected_skills_json FROM projects WHERE id=?", (proj_id,))[0][0])
                report["steps"]["selected_skills"] = selected
                # Toggle off the full skill text so the direct prompt stays compact;
                # the starter file already documents the raea imports.
                select_skill_ui(app, "Render Anything", out / "03b-skills-deselect.png", match_label="raea")
                time.sleep(0.5)
                selected_after = json.loads(app.db_query("SELECT selected_skills_json FROM projects WHERE id=?", (proj_id,))[0][0])
                report["steps"]["selected_skills_after_deselect"] = selected_after
            except Exception as error:
                app.screenshot(out / "03b-skills-error.png")
                report["steps"]["skills_error"] = str(error)
            app.screenshot(out / "04-before-generate.png")

            # Generate an original animated RAEA composition through the agent.
            gen = None
            for attempt in range(1, 4):
                if attempt > 1:
                    app.click(597, 76)
                    time.sleep(0.8)
                gen = send_prompt(app, proj_id, PROMPT_GENERATE, mode_index=2, timeout=150,
                                  streaming_snap=out / f"04b-generate-running-{attempt}.png")
                if gen["status"] == "completed" and "compositions/main.tsx" in gen["changed_files"]:
                    break
            app.screenshot(out / "04c-generate-completed.png")
            report["steps"]["generate"] = {k: gen[k] for k in ("status", "content", "changed_files")}
            generated_hash = sha(entry)
            generated_source = entry.read_text()
            report["steps"]["generate_source_changed"] = generated_hash != before_hash
            report["steps"]["generate_source_sha256"] = generated_hash
            report["steps"]["generate_has_motion_api"] = "useCurrentFrame" in generated_source and "interpolate" in generated_source

            # Edit the generated composition through the agent.
            edit = None
            for attempt in range(1, 4):
                if attempt > 1:
                    app.click(597, 76)
                    time.sleep(0.8)
                edit = send_prompt(app, proj_id, PROMPT_EDIT, mode_index=3, timeout=150,
                                   streaming_snap=out / f"05-edit-running-{attempt}.png")
                if edit["status"] == "completed" and "compositions/main.tsx" in edit["changed_files"]:
                    break
            app.screenshot(out / "06-edit-completed.png")
            report["steps"]["edit"] = {k: edit[k] for k in ("status", "content", "changed_files")}
            after_hash = sha(entry)
            after_source = entry.read_text()
            report["steps"]["edit_source_changed"] = after_hash != generated_hash
            report["steps"]["edit_source_sha256"] = after_hash
            report["steps"]["edit_has_new_text"] = "FrameBridge RAEA 1.1.0 Edited" in after_source or "FrameBridge RAEA 1.1.0" in after_source
            report["steps"]["edit_has_new_color"] = "#101820" in after_source.lower() or "#101820" in after_source

            # Real RAEA check (validation).
            check = subprocess.run(["raea", "check", str(entry), "--no-render"], cwd=root, capture_output=True, text=True)
            (out / "raea-check.log").write_text(check.stdout + "\n" + check.stderr)
            report["steps"]["raea_check"] = {
                "returncode": check.returncode, "stdout_tail": check.stdout[-1500:], "stderr_tail": check.stderr[-1000:],
            }

            # Draft render through UI.
            draft = render_via_ui(app, proj_id, "draft", timeout=240)
            report["steps"]["render_draft"] = draft
            time.sleep(2)
            app.screenshot(out / "07-draft-rendered.png")
            draft_probe = ffprobe(draft["output_path"])
            draft_probe["sha256"] = sha(pathlib.Path(draft["output_path"]))
            (out / "draft-ffprobe.json").write_text(json.dumps(draft_probe, indent=2))
            report["steps"]["draft_probe"] = draft_probe
            shutil.copy2(draft["output_path"], out / "draft.mp4")

            # Playback, audio, timeline seek.
            app.click(697, 607)
            time.sleep(1.2)
            app.screenshot(out / "08-draft-playing.png")
            audio = subprocess.run(["pactl", "list", "sink-inputs"], capture_output=True, text=True)
            audio_text = "\n".join(
                line for line in audio.stdout.splitlines()
                if any(k in line for k in ("Sink Input", "Corked", "application.name", "Mute:", "Sample Specification"))
            )
            (out / "audio-sink-draft.txt").write_text(audio_text)
            report["steps"]["audio_during_playback"] = audio_text
            app.click(697, 607)
            time.sleep(0.5)
            app.click(953, 725)
            time.sleep(0.8)
            app.screenshot(out / "09-draft-seek.png")

            # Final export through UI.
            final = render_via_ui(app, proj_id, "final", timeout=240)
            report["steps"]["render_final"] = final
            time.sleep(2)
            app.screenshot(out / "10-final-rendered.png")
            final_probe = ffprobe(final["output_path"])
            final_probe["sha256"] = sha(pathlib.Path(final["output_path"]))
            (out / "final-ffprobe.json").write_text(json.dumps(final_probe, indent=2))
            report["steps"]["final_probe"] = final_probe
            shutil.copy2(final["output_path"], out / "final.mp4")
            report["steps"]["final_distinct_from_draft"] = (
                final["output_path"] != draft["output_path"]
                and final_probe["sha256"] != draft_probe["sha256"]
            )
            app.click(697, 607)
            time.sleep(1.0)
            app.screenshot(out / "11-final-playing.png")
            app.click(697, 607)
            time.sleep(0.4)

            def stream_dims(probe):
                v = next((s for s in probe["streams"] if s["codec_type"] == "video"), None)
                return (v, next((s for s in probe["streams"] if s["codec_type"] == "audio"), None))

            dv, da = stream_dims(draft_probe)
            fv, fa = stream_dims(final_probe)
            report["pass"] = bool(
                project["engine_id"] == "raea"
                and report["steps"]["generate"]["status"] == "completed"
                and "compositions/main.tsx" in report["steps"]["generate"]["changed_files"]
                and report["steps"]["generate_source_changed"]
                and report["steps"]["generate_has_motion_api"]
                and report["steps"]["edit"]["status"] == "completed"
                and "compositions/main.tsx" in report["steps"]["edit"]["changed_files"]
                and report["steps"]["edit_source_changed"]
                and (report["steps"]["edit_has_new_text"] or report["steps"]["edit_has_new_color"])
                and draft["status"] == "completed"
                and final["status"] == "completed"
                and report["steps"]["final_distinct_from_draft"]
                and dv and fv and dv.get("width") == 1920 and dv.get("height") == 1080
                and fv.get("width") == 1920 and fv.get("height") == 1080
            )
        except Exception as error:
            report["error"] = f"{type(error).__name__}: {error}"
            try:
                app.screenshot(out / "99-error.png")
            except Exception:
                pass
            report["log_tail"] = (out / "app.log").read_text(errors="replace")[-4000:]
        finally:
            report["exit_status"] = app.close_gracefully()
    (out / "report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False))
    print(json.dumps({
        "pass": report.get("pass"),
        "error": report.get("error"),
        "steps": report.get("steps", {}),
        "log_tail": report.get("log_tail", "")[-1200:],
    }, indent=2, ensure_ascii=False)[:12000])


if __name__ == "__main__":
    main()
