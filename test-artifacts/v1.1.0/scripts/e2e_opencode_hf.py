#!/usr/bin/env python3
"""Live OpenCode + HyperFrames production workflow on the packaged 1.1.0 AppImage."""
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
    ROOT, MODEL_FREE, HF_CLI, app_env, seed_profile, create_project_ui,
    send_prompt, render_via_ui, ffprobe, matching_processes, process_tree,
    open_model_menu, select_model_by_search, add_manual_model_ui, select_skill_ui,
)

ART = ROOT / "test-artifacts/v1.1.0/agents"
WORK = pathlib.Path("/tmp/fb110/opencode-hf")
MAIN_MODEL = os.environ.get("FB_HF_MODEL", MODEL_FREE)
MAIN_MODEL_SHORT = MAIN_MODEL.split("/", 1)[-1]
APPIMAGE = ROOT / "dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage"

PROMPT_GENERATE = (
    "Do NOT use any tools to read files, search, or run shell commands. Write index.html directly "
    "in one edit/write operation and finish. Create an original five-second geometric motion composition in index.html: an amber sun "
    "rises above a turquoise horizon, with three animated arcs. Use FrameBridge's supplied local GSAP "
    "script `<script src=\"assets/gsap-3.14.2.min.js\" integrity=\"sha384-sG0Hv1tP1lZCk9KQmrIbY/XNwi+OY84GQqhMscbnsoBFqAz8KNCil1kvfL3Hbbk2\"></script>` "
    "and the exact root `<div id=\"root\" data-composition-id=\"main\" data-width=\"1080\" data-height=\"1920\" data-fps=\"30\" data-duration=\"5\">`. "
    "Give #sun a visible CSS position (top: 0 or 100px; never a negative top), keep #arc1/#arc2/#arc3 visible inside the frame, and give every timed element a stable id and single class=\"clip\". "
    "Use exactly ONE paused GSAP timeline and run EVERY tween in parallel from time 0 with a full 5-second duration, matching this structure: "
    "`const tl = gsap.timeline({paused:true}); tl.fromTo(\"#sun\",{y:-200,opacity:0},{y:1400,opacity:1,duration:5,ease:\"none\"},0); "
    "tl.fromTo(\"#arc1\",{rotation:-90,x:-300,opacity:0},{rotation:0,x:0,opacity:1,duration:5,ease:\"none\"},0); "
    "tl.fromTo(\"#arc2\",{rotation:-45,x:-300,opacity:0},{rotation:0,x:0,opacity:1,duration:5,ease:\"none\"},0); "
    "tl.fromTo(\"#arc3\",{rotation:45,x:-300,opacity:0},{rotation:0,x:0,opacity:1,duration:5,ease:\"none\"},0); window.__timelines.main = tl;`. "
    "Do not create extra timelines or overwrite window.__timelines.main. Animate ONLY transform and opacity properties with GSAP; never animate layout properties and never put CSS transforms on animated elements. "
    "Make the edit directly without downloading assets or running shell validation. Write index.html once and finish."
)
PROMPT_EDIT = (
    "Do NOT use shell commands or read unrelated files. Edit only index.html directly. Change the amber sun color to bright lime (#7DFF6A), change the arc "
    "colors to vivid magenta (#FF00AA), and change the horizon/background color to deep violet (#3B0A5A). "
    "Preserve the root attributes data-composition-id=\"main\", data-width=\"1080\", data-height=\"1920\", data-fps=\"30\", data-duration=\"5\", "
    "all visible element positions, all parallel 5-second tween durations from time 0, the paused window.__timelines.main timeline, and the exact local GSAP "
    "script tag with its integrity attribute. Make the edit directly without running shell commands or validation. FrameBridge will validate and render after the turn."
)
PROMPT_CANCEL = (
    "Read index.html and explain every single animation property and timing in very long detail. "
    "Do not modify any files. Do not run shell commands."
)


def sha(path: pathlib.Path):
    import hashlib
    return hashlib.sha256(path.read_bytes()).hexdigest()

def sample_frames(path: str) -> dict:
    frames = {}
    for t in (0.3, 1.5, 2.8, 4.5):
        raw = subprocess.check_output([
            "ffmpeg", "-v", "error", "-ss", str(t), "-i", path, "-frames:v", "1",
            "-f", "rawvideo", "-pix_fmt", "rgb24", "-",
        ])
        pixels = list(raw)
        n = len(pixels) // 3
        mean = sum(pixels) / len(pixels)
        frames[str(t)] = {"md5": hashlib.md5(raw).hexdigest(), "mean": round(mean, 2)}
    return frames




def main():
    out = ART / "hyperframes"
    out.mkdir(parents=True, exist_ok=True)
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    report = {"artifact": str(APPIMAGE), "model": MAIN_MODEL, "steps": {}, "pass": False}
    profile = WORK / "profile"

    with Display(125, screen="1500x1000x24") as _display:
        # 1. Bootstrap real profile/DB from the packaged AppImage once.
        boot = App([APPIMAGE], app_env(profile), out / "bootstrap.log")
        boot.start(timeout=60)
        time.sleep(1.5)
        report["bootstrap_exit"] = boot.close_gracefully()
        env = app_env(profile)
        db = seed_profile(env, opencode=True, model=MAIN_MODEL)
        report["profile_db"] = str(db)

        app = App([APPIMAGE], env, out / "app.log")
        try:
            app.start(timeout=60)
            report["mapped_ms"] = app.mapped_ms
            time.sleep(4.5)
            app.screenshot(out / "01-started.png")

            # --- Agent/model/skill UI checks ---
            project = create_project_ui(app, "OpenCode HyperFrames 1.1.0", "hyperframes", "vertical-short-hyperframes")
            report["steps"]["create_project"] = project
            time.sleep(3.5)
            app.screenshot(out / "02-project-created.png")
            proj_id = project["id"]
            root = pathlib.Path(project["root"])
            index = root / "index.html"
            template_hash = sha(index)
            report["steps"]["template_source_sha256"] = template_hash

            # Wait for discovered model label in UI.
            deadline = time.monotonic() + 20
            model_visible = False
            while time.monotonic() < deadline:
                text = " ".join(w.text for w in app.ocr())
                if MAIN_MODEL_SHORT[:12].lower() in text.lower() or "nemotron" in text.lower():
                    model_visible = True
                    break
                time.sleep(0.8)
            report["steps"]["model_discovered_visible"] = model_visible

            # Open model menu, verify catalog count/search, select a different free model then back.
            select_model_by_search(app, "deepseek-v4.1-flash-free", out / "04-model-search")
            sel1 = app.db_query("SELECT model_id FROM projects WHERE id=?", (proj_id,))
            report["steps"]["model_selection_changed_to"] = sel1[0][0] if sel1 else None
            # Switch back to the proven free model.
            select_model_by_search(app, MAIN_MODEL_SHORT, out / "05-model-selected")
            sel2 = app.db_query("SELECT model_id FROM projects WHERE id=?", (proj_id,))
            report["steps"]["model_selected_final"] = sel2[0][0] if sel2 else None

            # Manual model configuration via the model menu footer.
            manual_ok = False
            try:
                add_manual_model_ui(app, "opencode/manual-qa-model-1.1.0")
                manual = app.db_query("SELECT manual_models_json FROM agent_profiles WHERE id='prof-opencode'")[0][0]
                manual_project = app.db_query("SELECT model_id FROM projects WHERE id=?", (proj_id,))[0][0]
                manual_ok = "opencode/manual-qa-model-1.1.0" in manual and manual_project == "opencode/manual-qa-model-1.1.0"
                report["steps"]["manual_model"] = {"manual_models": manual, "project_model": manual_project}
                # Restore the proven free model.
                select_model_by_search(app, MAIN_MODEL_SHORT, out / "05b-model-restored")
            except Exception as error:
                app.screenshot(out / "05c-manual-model-error.png")
                report["steps"]["manual_model_error"] = str(error)
            report["steps"]["manual_model_ok"] = manual_ok

            # Select the HyperFrames skill through the skills popover.
            skills_ok = False
            try:
                select_skill_ui(app, "hyperframes", out / "06-skills-search.png")
                selected = json.loads(app.db_query("SELECT selected_skills_json FROM projects WHERE id=?", (proj_id,))[0][0])
                skills_ok = any("hyperframes" in skill.lower() for skill in selected)
                report["steps"]["selected_skills"] = selected
                # Toggle the skill back off so the generation prompt stays compact
                # (FrameBridge still injects the mandatory pinned-GSAP/rules block).
                select_skill_ui(app, "hyperframes", out / "06c-skills-deselect.png")
                time.sleep(0.5)
                selected_after = json.loads(app.db_query("SELECT selected_skills_json FROM projects WHERE id=?", (proj_id,))[0][0])
                report["steps"]["selected_skills_after_deselect"] = selected_after
            except Exception as error:
                app.screenshot(out / "06b-skills-error.png")
                report["steps"]["skills_error"] = str(error)
            report["steps"]["skill_selection_ok"] = skills_ok
            app.screenshot(out / "07-before-chat.png")

            # --- Chat + streaming + continuation ---
            app.screenshot(out / "08-chat-input.png")
            chat = send_prompt(app, proj_id, "Xin chào, hãy cho tôi biết bạn đang sử dụng agent và model nào.",
                               timeout=150, streaming_snap=out / "09-chat-running.png")
            app.screenshot(out / "10-chat-completed.png")
            report["steps"]["chat"] = {k: chat[k] for k in ("status", "content", "changed_files", "session_id")}
            session_row = app.db_query("SELECT external_session_id FROM sessions WHERE id=?", (chat["session_id"],))
            report["steps"]["chat_external_session"] = session_row[0][0] if session_row else None
            cont = send_prompt(app, proj_id, "Tóm tắt bằng một câu ngắn nội dung câu trả lời trước của bạn.",
                               timeout=150, streaming_snap=out / "11-continuation-running.png")
            app.screenshot(out / "12-continuation-completed.png")
            report["steps"]["continuation"] = {k: cont[k] for k in ("status", "content", "changed_files", "session_id")}
            report["steps"]["continuation_same_session"] = cont["session_id"] == chat["session_id"]
            session_row2 = app.db_query("SELECT external_session_id FROM sessions WHERE id=?", (cont["session_id"],))
            report["steps"]["continuation_external_session"] = session_row2[0][0] if session_row2 else None

            # --- Generate (real source edit; retry transient provider stalls in fresh sessions) ---
            gen = None
            for attempt in range(1, 4):
                if attempt > 1:
                    app.click(597, 76)  # new session
                    time.sleep(0.8)
                gen = send_prompt(app, proj_id, PROMPT_GENERATE, mode_index=2, timeout=150,
                                  streaming_snap=out / f"13-generate-running-{attempt}.png")
                if gen["status"] == "completed" and "index.html" in gen["changed_files"]:
                    break
            app.screenshot(out / "14-generate-completed.png")
            report["steps"]["generate"] = {k: gen[k] for k in ("status", "content", "changed_files")}
            generated_hash = sha(index)
            source_after_generate = index.read_text()
            report["steps"]["generate_source_changed"] = generated_hash != template_hash
            report["steps"]["generate_source_sha256"] = generated_hash
            report["steps"]["generate_has_pinned_gsap"] = (
                'src="assets/gsap-3.14.2.min.js"' in source_after_generate
                and "sha384-sG0Hv1tP1lZCk9KQmrIbY/XNwi+OY84GQqhMscbnsoBFqAz8KNCil1kvfL3Hbbk2" in source_after_generate
            )
            report["steps"]["generate_has_timeline"] = "window.__timelines" in source_after_generate
            # Real HyperFrames CLI lint (validation).
            lint = subprocess.run([HF_CLI, "lint", str(root)], cwd=root, capture_output=True, text=True)
            (out / "hyperframes-lint.log").write_text(lint.stdout + "\n" + lint.stderr)
            report["steps"]["hyperframes_lint"] = {
                "returncode": lint.returncode, "stdout_tail": lint.stdout[-1200:], "stderr_tail": lint.stderr[-500:],
            }

            # --- Draft render through UI ---
            draft = render_via_ui(app, proj_id, "draft", timeout=180)
            report["steps"]["render_draft"] = draft
            time.sleep(2)
            app.screenshot(out / "15-draft-rendered.png")
            draft_probe = ffprobe(draft["output_path"])
            draft_probe["sha256"] = sha(pathlib.Path(draft["output_path"]))
            (out / "draft-ffprobe.json").write_text(json.dumps(draft_probe, indent=2))
            report["steps"]["draft_probe"] = draft_probe
            draft_frames = sample_frames(draft["output_path"])
            report["steps"]["draft_frames"] = draft_frames
            report["steps"]["draft_animated"] = len({v["md5"] for v in draft_frames.values()}) >= 3
            shutil.copy2(draft["output_path"], out / "draft.mp4")

            # --- Playback / audio / seek / speed / volume / fullscreen ---
            app.click(697, 607)  # play
            time.sleep(2.0)
            app.screenshot(out / "16-draft-playing.png")
            audio = subprocess.run(["pactl", "list", "sink-inputs"], capture_output=True, text=True)
            audio_text = "\n".join(
                line for line in audio.stdout.splitlines()
                if any(k in line for k in ("Sink Input", "Corked", "application.name", "Mute:", "Sample Specification"))
            )
            (out / "audio-sink-draft.txt").write_text(audio_text)
            report["steps"]["audio_during_playback"] = audio_text
            app.click(697, 607)  # pause
            time.sleep(0.6)
            app.screenshot(out / "17-draft-paused.png")
            # Seek via timeline click.
            app.click(953, 725)
            time.sleep(0.8)
            app.screenshot(out / "18-draft-seek.png")
            seek_ocr = " ".join(w.text for w in app.ocr())
            report["steps"]["seek_ocr_tail"] = seek_ocr[:800]
            # Seek via transport range slider.
            app.click(800, 632)
            time.sleep(0.5)
            app.screenshot(out / "19-draft-slider-seek.png")
            # Playback speed menu -> 2x.
            try:
                app.click(955, 632)
                time.sleep(0.5)
                app.screenshot(out / "20-speed-menu.png")
                app.click_text("2x", timeout=3)
                time.sleep(0.5)
                app.screenshot(out / "21-speed-2x.png")
                report["steps"]["speed_menu_ok"] = True
                app.click(697, 607)
                time.sleep(0.8)
                app.screenshot(out / "22-speed-playing.png")
                app.click(697, 607)
                time.sleep(0.4)
            except Exception as error:
                report["steps"]["speed_menu_error"] = str(error)
            # Volume slider click.
            app.click(1055, 632)
            time.sleep(0.4)
            app.screenshot(out / "23-volume-changed.png")
            # Fullscreen button.
            try:
                app.click(1110, 632)
                time.sleep(0.8)
                app.screenshot(out / "24-fullscreen.png")
                report["steps"]["fullscreen_window"] = app.origin()
                app.key("Escape")
                time.sleep(0.6)
                app.screenshot(out / "25-fullscreen-exit.png")
                report["steps"]["fullscreen_exit_window"] = app.origin()
            except Exception as error:
                report["steps"]["fullscreen_error"] = str(error)
            # Repeated playback + switching to draft output via Media panel item.
            app.click(697, 607)
            time.sleep(0.7)
            app.click(697, 607)
            time.sleep(0.4)
            app.screenshot(out / "26-repeated-playback.png")

            # --- Edit workflow (real source change; retry transient provider stalls) ---
            edit = None
            for attempt in range(1, 4):
                if attempt > 1:
                    app.click(597, 76)
                    time.sleep(0.8)
                edit = send_prompt(app, proj_id, PROMPT_EDIT, mode_index=3, timeout=150,
                                   streaming_snap=out / f"27-edit-running-{attempt}.png")
                if edit["status"] == "completed" and "index.html" in edit["changed_files"]:
                    break
            app.screenshot(out / "28-edit-completed.png")
            report["steps"]["edit"] = {k: edit[k] for k in ("status", "content", "changed_files")}
            edited_source = index.read_text()
            edited_hash = sha(index)
            report["steps"]["edit_source_changed"] = edited_hash != generated_hash
            report["steps"]["edit_source_sha256"] = edited_hash
            report["steps"]["edit_contains_requested_colors"] = any(
                color.lower() in edited_source.lower() for color in ("#7DFF6A", "#FF00AA", "#3B0A5A")
            )
            lint2 = subprocess.run([HF_CLI, "lint", str(root)], cwd=root, capture_output=True, text=True)
            (out / "hyperframes-lint-after-edit.log").write_text(lint2.stdout + "\n" + lint2.stderr)
            report["steps"]["hyperframes_lint_after_edit"] = {
                "returncode": lint2.returncode, "stdout_tail": lint2.stdout[-1200:], "stderr_tail": lint2.stderr[-500:],
            }

            # --- Final render through UI and playback ---
            final = render_via_ui(app, proj_id, "final", timeout=180)
            report["steps"]["render_final"] = final
            time.sleep(2)
            app.screenshot(out / "29-final-rendered.png")
            final_probe = ffprobe(final["output_path"])
            final_probe["sha256"] = sha(pathlib.Path(final["output_path"]))
            (out / "final-ffprobe.json").write_text(json.dumps(final_probe, indent=2))
            report["steps"]["final_probe"] = final_probe
            final_frames = sample_frames(final["output_path"])
            report["steps"]["final_frames"] = final_frames
            report["steps"]["final_animated"] = len({v["md5"] for v in final_frames.values()}) >= 3
            report["steps"]["final_differs_visually_from_draft"] = (
                final_frames["2.8"]["md5"] != draft_frames["2.8"]["md5"]
            )
            shutil.copy2(final["output_path"], out / "final.mp4")
            report["steps"]["final_distinct_from_draft"] = (
                final["output_path"] != draft["output_path"]
                and final_probe["sha256"] != draft_probe["sha256"]
            )
            app.click(697, 607)
            time.sleep(1.0)
            app.screenshot(out / "30-final-playing.png")
            app.click(697, 607)
            time.sleep(0.4)

            # --- Cancellation check (Opencode process stopped, no orphan) ---
            cancel_result = {}
            try:
                # New session for cancellation check (plus button in agent panel header).
                app.click(597, 76)
                time.sleep(0.8)
                app.screenshot(out / "31-cancel-new-session.png")
                before_assistant = app.db_query(
                    "SELECT COUNT(*) FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id=? AND m.role='assistant'",
                    (proj_id,),
                )[0][0]
                set_mode_chat = 0
                # choose Chat mode
                app.click(380, 855)
                time.sleep(0.25)
                app.key("Home")
                app.key("Return")
                time.sleep(0.25)
                app.click(410, 738)
                app.paste(PROMPT_CANCEL)
                app.key("Return", "Control_L")
                app.wait_db(
                    "SELECT COUNT(*) FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id=? AND m.role='assistant'",
                    lambda rows: rows[0][0] > before_assistant, params=(proj_id,), timeout=15,
                )
                time.sleep(1.2)
                # Stop button replaces Send in the same footer area.
                app.click(565, 855)
                time.sleep(1.0)
                app.screenshot(out / "32-cancelled.png")
                cancel_row = app.db_query(
                    "SELECT status, content FROM messages m JOIN sessions s ON s.id=m.session_id "
                    "WHERE s.project_id=? AND m.role='assistant' ORDER BY m.rowid DESC LIMIT 1",
                    (proj_id,),
                )[0]
                time.sleep(2.0)
                leftover = []
                for pid, name in process_tree(app.proc.pid):
                    try:
                        cmd = pathlib.Path(f"/proc/{pid}/cmdline").read_bytes().replace(b"\0", b" ").decode("utf-8", "replace")
                    except OSError:
                        cmd = name
                    if "opencode" in cmd and "serve" not in cmd:
                        leftover.append({"pid": pid, "name": name, "cmd": cmd[:200]})
                cancel_result = {"status": cancel_row[0], "content": cancel_row[1][:200], "leftover_children": leftover}
            except Exception as error:
                app.screenshot(out / "32-cancel-error.png")
                cancel_result = {"error": str(error)}
            report["steps"]["cancellation"] = cancel_result

            report["pass"] = bool(
                report["steps"]["generate"]["status"] == "completed"
                and "index.html" in report["steps"]["generate"]["changed_files"]
                and report["steps"]["generate_source_changed"]
                and report["steps"]["generate_has_pinned_gsap"]
                and report["steps"]["generate_has_timeline"]
                and report["steps"]["hyperframes_lint"]["returncode"] == 0
                and report["steps"]["render_draft"]["status"] == "completed"
                and report["steps"]["render_final"]["status"] == "completed"
                and report["steps"]["edit"]["status"] == "completed"
                and "index.html" in report["steps"]["edit"]["changed_files"]
                and report["steps"]["edit_source_changed"]
                and report["steps"]["final_distinct_from_draft"]
                and report["steps"]["draft_animated"]
                and report["steps"]["final_animated"]
                and report["steps"]["final_differs_visually_from_draft"]
                and report["steps"]["chat"]["status"] == "completed"
                and report["steps"]["continuation"]["status"] == "completed"
                and report["steps"]["continuation_same_session"]
                and draft_probe["streams"][0].get("width") == 1080
                and draft_probe["streams"][0].get("height") == 1920
                and final_probe["streams"][0].get("width") == 1080
                and final_probe["streams"][0].get("height") == 1920
                and report["steps"].get("cancellation", {}).get("status") in ("cancelled", "interrupted")
                and not report["steps"].get("cancellation", {}).get("leftover_children")
            )
        except Exception as error:
            report["error"] = f"{type(error).__name__}: {error}"
            try:
                app.screenshot(out / "99-error.png")
            except Exception:
                pass
            report["log_tail"] = pathlib.Path(out / "app.log").read_text(errors="replace")[-4000:]
        finally:
            report["exit_status"] = app.close_gracefully()
    (out / "report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False))
    print(json.dumps({
        "pass": report.get("pass"),
        "error": report.get("error"),
        "steps": {k: (v if not isinstance(v, dict) or len(str(v)) < 600 else {kk: vv for kk, vv in v.items() if kk not in ("content",)}) for k, v in report.get("steps", {}).items()},
        "log_tail": report.get("log_tail", "")[-1500:],
    }, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
