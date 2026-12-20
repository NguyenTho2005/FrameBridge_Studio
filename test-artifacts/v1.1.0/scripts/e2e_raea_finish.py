#!/usr/bin/env python3
"""Finish the RAEA final-package workflow: agent edit fixes SVG/readability, then validate + render."""
from __future__ import annotations

import hashlib
import json
import pathlib
import shutil
import subprocess
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from fb_native import App, Display  # noqa: E402
from e2e_common import ROOT, app_env, send_prompt, render_via_ui, ffprobe  # noqa: E402

ART = ROOT / "test-artifacts/v1.1.0/agents/raea"
APPIMAGE = ROOT / "dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage"
PROMPT_FIX = (
    "Do NOT run shell commands; edit only compositions/main.tsx directly. Fix the RAEA readability issue: the title "
    "text currently overflows the frame. Keep the SVG wrapper, brighter #1e293b background, pulsing circle, and the "
    "rotating ring of 12 colored circles exactly as they are. Change ONLY the title <text>: keep the text "
    "'FrameBridge RAEA 1.1.0 Edited', set x={960} (remove horizontal x sliding), textAnchor=\"middle\", y animate "
    "with interpolate(f,[0,150],[520,560]), fontSize={96}, fontWeight={900}, fill=\"#ffffff\", "
    "fontFamily=\"Noto Sans, sans-serif\", opacity interpolate(f,[0,150],[0.45,1]). It must fit completely inside "
    "the 1920x1080 frame at every frame and stay out of the top UI zone. Use numeric interpolate only. "
    "Keep Composition id=\"main\" 1920x1080 30fps 150 frames. Finish after writing the file."
)


def sha(path: pathlib.Path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def frames(path: pathlib.Path):
    out = {}
    for t in (0.3, 1.5, 2.8, 4.5):
        raw = subprocess.check_output([
            "ffmpeg", "-v", "error", "-ss", str(t), "-i", str(path), "-frames:v", "1",
            "-f", "rawvideo", "-pix_fmt", "rgb24", "-",
        ])
        out[str(t)] = hashlib.md5(raw).hexdigest()
    return out


def main():
    profile = pathlib.Path("/tmp/fb110/opencode-raea/profile")
    report = {"artifact": str(APPIMAGE), "steps": {}, "pass": False}
    with Display(141, screen="1500x1000x24"):
        env = app_env(profile, {"APPIMAGE_EXTRACT_AND_RUN": "1"})
        app = App([APPIMAGE], env, ART / "finish-app.log")
        try:
            app.start(timeout=60)
            report["mapped_ms"] = app.mapped_ms
            time.sleep(7.5)
            app.screenshot(ART / "20-finish-start.png")
            proj = app.db_query("SELECT id,root_path,model_id FROM projects ORDER BY rowid DESC LIMIT 1")[0]
            project_id, root = proj[0], pathlib.Path(proj[1])
            report["project"] = {"id": project_id, "root": str(root), "model_id": proj[2]}
            entry = root / "compositions/main.tsx"
            before_hash = sha(entry)
            report["steps"]["before_sha256"] = before_hash

            fix = send_prompt(app, project_id, PROMPT_FIX, mode_index=3, timeout=150,
                              streaming_snap=ART / "21-finish-edit-running.png")
            report["steps"]["edit"] = {k: fix[k] for k in ("status", "content", "changed_files")}
            app.screenshot(ART / "22-finish-edit-completed.png")
            after_source = entry.read_text()
            after_hash = sha(entry)
            report["steps"]["edit_source_changed"] = after_hash != before_hash
            report["steps"]["edit_source_sha256"] = after_hash
            report["steps"]["has_svg_wrapper"] = "<svg" in after_source
            report["steps"]["has_large_title"] = "fontSize" in after_source and "160" in after_source
            report["steps"]["no_color_interpolate"] = not any(
            "interpolate(" in line and ("[\"#" in line or "['#" in line)
            for line in after_source.splitlines()
        )

            check = subprocess.run(["raea", "check", str(entry), "--no-render"], cwd=root, capture_output=True, text=True)
            (ART / "raea-check-final.log").write_text(check.stdout + "\n" + check.stderr)
            report["steps"]["raea_check"] = {
                "returncode": check.returncode, "stdout_tail": check.stdout[-1500:], "stderr_tail": check.stderr[-500:],
            }

            draft = render_via_ui(app, project_id, "draft", timeout=180)
            report["steps"]["render_draft"] = draft
            if draft["status"] == "completed" and draft["output_path"]:
                dprobe = ffprobe(draft["output_path"])
                dprobe["sha256"] = sha(pathlib.Path(draft["output_path"]))
                (ART / "draft-ffprobe.json").write_text(json.dumps(dprobe, indent=2))
                report["steps"]["draft_probe"] = dprobe
                report["steps"]["draft_frames"] = frames(pathlib.Path(draft["output_path"]))
                shutil.copy2(draft["output_path"], ART / "draft.mp4")
                time.sleep(2)
                app.screenshot(ART / "23-finish-draft-rendered.png")
                app.click(697, 607)
                time.sleep(1.2)
                app.screenshot(ART / "24-finish-draft-playing.png")
                app.click(697, 607)
                time.sleep(0.5)
                app.click(953, 725)
                time.sleep(0.8)
                app.screenshot(ART / "25-finish-draft-seek.png")

                final = render_via_ui(app, project_id, "final", timeout=180)
                report["steps"]["render_final"] = final
                if final["status"] == "completed" and final["output_path"]:
                    fprobe = ffprobe(final["output_path"])
                    fprobe["sha256"] = sha(pathlib.Path(final["output_path"]))
                    (ART / "final-ffprobe.json").write_text(json.dumps(fprobe, indent=2))
                    report["steps"]["final_probe"] = fprobe
                    report["steps"]["final_frames"] = frames(pathlib.Path(final["output_path"]))
                    shutil.copy2(final["output_path"], ART / "final.mp4")
                    report["steps"]["final_distinct_from_draft"] = (
                        final["output_path"] != draft["output_path"] and fprobe["sha256"] != dprobe["sha256"]
                    )
                    time.sleep(2)
                    app.screenshot(ART / "26-finish-final-rendered.png")
                    app.click(697, 607)
                    time.sleep(1.2)
                    app.screenshot(ART / "27-finish-final-playing.png")
                    app.click(697, 607)
                    time.sleep(0.4)
            report["pass"] = bool(
                report["steps"].get("edit", {}).get("status") == "completed"
                and "compositions/main.tsx" in report["steps"].get("edit", {}).get("changed_files", [])
                and report["steps"].get("edit_source_changed")
                and report["steps"].get("has_svg_wrapper")
                and report["steps"].get("no_color_interpolate")
                and report["steps"].get("raea_check", {}).get("returncode") == 0
                and report["steps"].get("render_draft", {}).get("status") == "completed"
                and report["steps"].get("render_final", {}).get("status") == "completed"
                and report["steps"].get("final_distinct_from_draft")
                and len(set(report["steps"].get("draft_frames", {}).values())) >= 3
                and len(set(report["steps"].get("final_frames", {}).values())) >= 3
                and report["steps"].get("draft_probe", {}).get("streams", [{}])[0].get("width") == 1920
                and report["steps"].get("draft_probe", {}).get("streams", [{}])[0].get("height") == 1080
                and report["steps"].get("final_probe", {}).get("streams", [{}])[0].get("width") == 1920
                and report["steps"].get("final_probe", {}).get("streams", [{}])[0].get("height") == 1080
            )
            report["exit_status"] = app.close_gracefully()
        except Exception as error:
            report["error"] = f"{type(error).__name__}: {error}"
            try:
                app.screenshot(ART / "29-finish-error.png")
            except Exception:
                pass
            report["exit_status"] = app.close_gracefully()
    (ART / "finish-report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False))
    print(json.dumps(report, indent=2, ensure_ascii=False)[:10000])


if __name__ == "__main__":
    main()
