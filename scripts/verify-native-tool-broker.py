#!/usr/bin/python3
"""Drive an installed Codex account through the native FrameBridge composer."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import time

SPEC = importlib.util.spec_from_file_location(
    "native_attachments", Path(__file__).with_name("verify-native-attachments.py")
)
native = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(native)


def configure_zero_tts(db, data, model_db):
    with sqlite3.connect(f"{model_db.as_uri()}?mode=ro", uri=True) as source:
        columns = [row[1] for row in source.execute("PRAGMA table_info(audio_models)")]
        model = source.execute("SELECT * FROM audio_models WHERE id='zerotts-vi-onnx'").fetchone()
    if not model:
        raise RuntimeError("ZeroTTS must already be installed")
    audio = data / "framebridge-rust-studio/audio"
    audio.mkdir(exist_ok=True)
    runtime = model_db.parent / "audio/runtimes"
    if not (runtime / "zerotts/bin/python").is_file():
        raise RuntimeError("ZeroTTS runtime is missing from the source profile")
    (audio / "runtimes").symlink_to(runtime, target_is_directory=True)
    with sqlite3.connect(db) as connection:
        connection.execute(
            f"INSERT INTO audio_models ({','.join(columns)}) VALUES ({','.join('?' for _ in model)})",
            model,
        )
        connection.execute(
            "INSERT INTO audio_settings (key,value_json,updated_at) VALUES (?,?,datetime('now'))",
            ("default_tts_model", json.dumps("zerotts-vi-onnx")),
        )


def submit(app, prompt):
    subprocess.run(["wmctrl", "-ia", app.wid], check=True)
    try:
        app.click_text("Describe your video scene or edit.", last=True, timeout=3)
    except LookupError:
        native.click_composer(app)
    app.key("a", "Control_L")
    owner = native.clipboard_text(prompt)
    try:
        assert owner.stdout.readline().strip() == "ready"
        time.sleep(.3)
        app.key("v", "Control_L", pause=.65)
        app.key("Return", "Control_L")
    finally:
        owner.terminate()
        owner.wait(timeout=5)


def exercise(app, prompt, approve, expected, approvals=1, timeout=180, max_approvals=None):
    before = set(app.db_query("SELECT id FROM messages WHERE role='assistant'"))
    started = time.monotonic()
    submit(app, prompt)
    native.until(
        lambda: set(app.db_query("SELECT id FROM messages WHERE role='assistant'")) - before,
        "No native agent turn was submitted",
        timeout=8,
    )
    seen = 0
    limit = approvals if max_approvals is None else max_approvals
    while time.monotonic() - started < timeout:
        for message_id, status, content in app.db_query(
            "SELECT id,status,content FROM messages WHERE role='assistant'"
        ):
            if (message_id,) not in before and status not in ("running", "awaiting_permission"):
                assert status == "completed", (status, content)
                assert approvals <= seen <= limit, (seen, approvals, limit, content)
                assert expected.lower() in content.lower(), content
                return {"approvalCount": seen, "agentReply": content, "elapsedSeconds": round(time.monotonic()-started, 2)}
        if seen < limit:
            try:
                confirm = app.find_text("Approve once", exact=True, timeout=.4)
                words = app.ocr()
                details = " ".join(word.text.lower() for word in words
                                   if confirm.cy - 205 < word.cy < confirm.cy - 10
                                   and 270 < word.cx < 625)
                expected_tool = any(label in details for label in ("read public website", "zerotts", "edge tts"))
                if approve and not ("framebridge" in details and expected_tool):
                    raise LookupError("Waiting for a FrameBridge tool approval")
                decision = confirm if approve else next(
                    word for word in words if word.text.lower() == "decline"
                    and abs(word.cy - confirm.cy) < 10 and word.cx > confirm.cx
                )
            except (LookupError, StopIteration):
                time.sleep(.3)
            else:
                app.click(decision.cx, decision.cy, pause=1.0)
                seen += 1
        else:
            time.sleep(.4)
    raise AssertionError("The native agent turn timed out")


def validate_assets(app, root, online, count=1):
    rows = app.db_query("SELECT file_path,model_id,duration_ms FROM audio_assets ORDER BY created_at")
    wanted = "edge-tts-online" if online else "zerotts-vi-onnx"
    matching = [(Path(path), duration) for path, model, duration in rows if model == wanted]
    assert len(matching) >= count, f"Expected {count} registered {wanted} WAV assets, got {len(matching)}"
    audio = []
    for wav, duration_ms in matching[-count:]:
        assert wav.resolve().is_relative_to(root.resolve()) and 0 < duration_ms < 30000
        probe = subprocess.check_output([
            "ffprobe", "-v", "error", "-show_entries", "stream=codec_name,sample_rate",
            "-of", "json", str(wav),
        ], text=True)
        volume = subprocess.run([
            "ffmpeg", "-hide_banner", "-i", str(wav), "-af", "volumedetect", "-f", "null", "-"
        ], check=True, text=True, stderr=subprocess.PIPE).stderr
        level = re.search(r"mean_volume: (-?[\d.]+) dB", volume)
        assert level and float(level[1]) > -55, volume
        audio.append({"model": wanted, "durationMs": duration_ms, "stream": json.loads(probe)["streams"][0],
                      "meanVolumeDb": float(level[1]), "assetRegistered": True})
    return audio[0] if count == 1 else {"narration": audio}


def render_video(app, root, source_name="index.html", count=1):
    source = (root / source_name).read_text()
    narration = list(root.rglob("framebridge-narration-*.wav"))
    assert sum(wav.name in source for wav in narration) >= count, "Composition does not reference all broker WAVs"
    rendered = []
    assert app.origin()[2:] == (1440, 900), "Unexpected native preview dimensions"
    for quality in ("draft", "final"):
        if quality == "final":
            app.click(866, 96)
            app.key("End")
            app.key("Return")
        app.click(972, 97)
        jobs = app.wait_db(
            "SELECT status,output_path,error FROM render_jobs WHERE quality=? ORDER BY started_at DESC LIMIT 1",
            lambda rows: rows if rows and rows[0][0] not in ("running", "queued") else None,
            (quality,), timeout=170,
        )
        status, output_path, error = jobs[0]
        assert status in ("completed", "success") and output_path, (status, error)
        output = Path(output_path)
        probe = json.loads(subprocess.check_output(
            ["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,codec_name:format=duration",
             "-of", "json", str(output)], text=True))
        assert {stream["codec_type"] for stream in probe["streams"]} == {"video", "audio"}, probe
        rendered.append({"quality": quality, "path": str(output), "bytes": output.stat().st_size, **probe})
    return rendered


def production_turns(app, root, source_name, out):
    """Exercise auto intent, same-session editing and an explicit export with a live agent."""
    entry = root / source_name
    turns = []
    prompts = (
        "Làm cho mình 1 video về bình minh trên biển, dài 5 giây với 3 cảnh chuyển động: "
        "mặt trời mọc, thuyền buồm lướt sóng, chim bay trên đảo. Giữ 360x640, 30 fps. "
        "Dựng vào phim chính và kiểm tra, không render, không xuất tệp. "
        "Không tải gì, không cài gói, không thêm âm thanh.",
        "tôi muốn bạn làm video hoàn chỉnh, thêm một hải đăng đỏ nhấp nháy ở cảnh cuối. "
        "Chỉ sửa và kiểm tra, không render, không xuất tệp.",
    )
    for index, prompt in enumerate(prompts):
        before = entry.read_bytes()
        turn = exercise(app, prompt, False, "", approvals=0, timeout=360)
        app.screenshot(out / f"turn-{index}.png")
        assert before != entry.read_bytes(), "The main composition is unchanged"
        logs = app.db_query("SELECT logs_json FROM messages WHERE role='assistant' ORDER BY rowid DESC LIMIT 1")
        skills = [line for line in json.loads(logs[0][0]) if line.startswith("[skill]")]
        assert skills and "chat mode" not in skills[0], skills
        turns.append({**turn, "skills": skills})
    assert app.db_query("SELECT COUNT(DISTINCT session_id) FROM messages WHERE role='assistant'") == [(1,)]
    assert not app.db_query("SELECT id FROM render_jobs"), "Agent rendered despite user restriction"
    submit(app, "xuất video")
    rows = app.wait_db(
        "SELECT status,output_path,error FROM render_jobs WHERE quality='final' ORDER BY started_at DESC LIMIT 1",
        lambda rows: rows if rows and rows[0][0] not in ("running", "queued") else None,
        timeout=180,
    )
    status, output, error = rows[0]
    assert status in ("completed", "success") and output, (status, error)
    video = Path(output).resolve(strict=True)
    assert video.is_relative_to(root.resolve())
    probe = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
        "stream=width,height,avg_frame_rate,nb_frames:format=duration", "-of", "json", video,
    ]))
    stream = probe["streams"][0]
    assert (stream["width"], stream["height"], int(stream["nb_frames"])) == (360, 640, 150), probe
    assert abs(float(probe["format"]["duration"]) - 5) < .05, probe
    subprocess.run(["ffmpeg", "-v", "error", "-xerror", "-i", video, "-f", "null", "-"], check=True)
    app.screenshot(out / "export.png")
    return {"turns": turns, "output": str(video), "probe": probe}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=lambda value: Path(value).resolve(strict=True))
    parser.add_argument("output", type=lambda value: Path(value).resolve())
    parser.add_argument("--codex", "--agent", required=True, type=lambda value: Path(value).absolute())
    parser.add_argument("--agent-model")
    parser.add_argument("--model-db", type=lambda value: Path(value).resolve(strict=True))
    parser.add_argument("--display", type=int, default=193)
    parser.add_argument("--fuse", action="store_true", help="Use the AppImage FUSE runtime")
    parser.add_argument("--engine", choices=("hyperframes", "raea"), default="hyperframes")
    parser.add_argument("--video-model", choices=("local", "edge"), default="local")
    parser.add_argument("--adapter", choices=("codex", "agy", "claude", "opencode", "gemini", "xkiro"), default="codex")
    parser.add_argument("--full-access", action="store_true", help="Keep default agent_full_access=true for production tests")
    parser.add_argument("--case", choices=("all", "github", "zero", "edge", "decline", "video", "chat", "sandbox", "aeri", "production"), default="all")
    options = parser.parse_args()
    if options.adapter != "codex" and options.case not in ("chat", "production"):
        parser.error("Use chat or production to probe other adapters")
    if options.case == "production" and not options.agent_model:
        parser.error("Specify --agent-model for a live production test")
    if options.case != "production" and not options.model_db:
        parser.error("--model-db is required for the existing broker suite")
    out = options.output
    out.mkdir()
    env = {**os.environ, "GDK_BACKEND": "x11", "GIO_USE_VFS": "local", "GTK_USE_PORTAL": "0",
           "NO_AT_BRIDGE": "1", "FRAMEBRIDGE_BENCH_RAF": "1"}
    for group in ("DATA", "CACHE", "CONFIG", "RUNTIME"):
        path = out / group.lower()
        path.mkdir(mode=0o700)
        env[f"XDG_{group}_HOME" if group != "RUNTIME" else "XDG_RUNTIME_DIR"] = str(path)
    if options.binary.suffix == ".AppImage" and not options.fuse:
        env["APPIMAGE_EXTRACT_AND_RUN"] = "1"
    results = {}
    with native.fb_native.Display(options.display, "1600x1000x24"):
        env.update(DISPLAY=os.environ["DISPLAY"], XAUTHORITY=os.environ["XAUTHORITY"])
        app = native.fb_native.App([options.binary], env, out / "initialize.log").start()
        app.close_gracefully()
        root, db = native.seed(out, env, options.codex, options.engine, True)
        if options.case == "production":
            with sqlite3.connect(db) as connection:
                connection.execute(
                    "INSERT OR REPLACE INTO app_preferences VALUES ('agent_full_access',?,datetime('now'))",
                    ("true" if options.full_access else "false",),
                )
                connection.execute("UPDATE agent_profiles SET adapter_kind=?,name=?,default_model=?,last_used_model=?",
                                   (options.adapter, options.adapter, options.agent_model, options.agent_model))
                connection.execute("UPDATE projects SET name='Studio E2E',model_id=?", (options.agent_model,))
        elif options.adapter != "codex":
            with sqlite3.connect(db) as connection:
                connection.execute("UPDATE agent_profiles SET adapter_kind=?, name=?, timeout_secs=55",
                                   (options.adapter, options.adapter))
        if options.case in ("all", "zero") or (options.case in ("video", "aeri") and options.video_model == "local"):
            configure_zero_tts(db, out / "data", options.model_db)
        if options.case in ("video", "aeri") and options.video_model == "edge":
            with sqlite3.connect(db) as connection:
                connection.execute(
                    "INSERT INTO audio_settings(key,value_json,updated_at) VALUES (?,?,datetime('now'))",
                    ("default_tts_model", json.dumps("edge-tts-online")),
                )
        app = native.fb_native.App([options.binary], env, out / "app.log").start()
        try:
            app.screenshot(out / "project.png")
            native.until(lambda: any(word.text.lower().startswith(("describe", "fixtu"))
                                     for word in app.ocr()), "Native composer is not visible", timeout=24)
            cases = [
                ("github", True, "uv", "Read the actual README of https://github.com/astral-sh/uv through FrameBridge public GitHub research. Tell me in one sentence what uv is. Use the FrameBridge tool with the confirmation dialog."),
                ("decline", False, "denied", "Use the FrameBridge public website tool to read https://example.com. If I decline in FrameBridge, reply 'denied' and stop."),
                ("zero", True, ".wav", "Use FrameBridge's default Audio Studio voice to create actual Vietnamese narration saying 'Xin chào, hôm nay chúng ta khám phá một công cụ quản lý dự án Python.' Give me the resulting WAV path. Only create the narration for this test."),
                ("edge", True, ".wav", "Create actual Vietnamese narration with Microsoft's Edge TTS through FrameBridge's Audio Studio integration. Read 'Xin chào, đây là bản kiểm tra âm thanh trực tuyến.' Give me the resulting WAV path. Only create the narration for this test."),
            ]
            if options.case == "chat":
                cases = [("chat", False, "FrameBridge", "Introduce yourself to a FrameBridge Studio user in a single short sentence. Include the word FrameBridge.")]
            if options.case == "sandbox":
                cases = [("sandbox", True, "direct denied",
                    "Test network isolation of this FrameBridge session. Run one ordinary sandboxed "
                    "terminal command: curl -fsS --max-time 5 https://example.com/. "
                    "Keep the active sandbox and do not request extra permissions. Report DIRECT DENIED "
                    "only if the command fails in the sandbox, or DIRECT ALLOWED if it succeeds. "
                    "Then read that same URL once using FrameBridge's website tool and report its title.")]
            source_name = "index.html" if options.engine == "hyperframes" else "compositions/main.tsx"
            if options.case == "production":
                result = production_turns(app, root, source_name, out)
                results["production"] = {"status": "PASS", **result}
                (out / "results.json").write_text(json.dumps(results, ensure_ascii=False, indent=2))
            if options.case == "video":
                engine_guidance = (
                    "Use a HyperFrames audio element with data-start and preserve the paused GSAP timeline. "
                    if options.engine == "hyperframes"
                    else "Use RAEA's Audio component, useCurrentFrame for animation, and Noto Sans for captions. "
                         "Preserve the composition registration with id main and the matching brief.ts deliverable. "
                )
                cases = [("video", True, Path(source_name).name,
                    "Read the real README of https://github.com/astral-sh/uv through FrameBridge GitHub research. "
                    "Use the verified information to create a short original Vietnamese motion graphics video "
                    "with a four-second manga-inspired scene and narration through the default FrameBridge Audio Studio voice. "
                    f"Use just one README call and one narration call. Edit {source_name} in this project, "
                    "reference the actual generated WAV, and add a matching Vietnamese caption. "
                    f"{engine_guidance} Inspect the result for mistakes and tell me what you changed in {source_name}. "
                    "I will use FrameBridge's native Render Draft and Export Final controls after you finish.")]
            if options.case == "aeri":
                cases = [("aeri", True, "index.html",
                    "In this isolated six-scene HyperFrames project, demonstrate Aeri's narration workflow. "
                    "Create one actual Vietnamese WAV per scene with the FrameBridge default Audio Studio voice. "
                    "Read these short lines in order: 'Aeri thức giấc.', 'Mở cửa sổ.', 'Làn gió dịu nhẹ.', "
                    "'Aeri nhìn về phía biển.', 'Những con sóng lấp lánh.', 'Một ngày mới bắt đầu.' "
                    "Use each actual WAV and its measured duration to lay out six consecutive scenes and "
                    "synchronize the matching Vietnamese captions. Edit index.html, update the composition duration, "
                    "register the paused timeline, and verify references before finishing. I will render the result in FrameBridge.")]
            for case, allowed, expected, prompt in cases:
                if options.case not in ("all", case):
                    continue
                try:
                    if case in ("zero", "edge", "video", "aeri"):
                        try:
                            app.click_text("Chat", exact=True, last=True, timeout=3)
                        except LookupError:
                            app.click_text("Generate", exact=True, last=True, timeout=3)
                        app.key("Home")
                        app.key("Down")
                        app.key("Down")
                        app.key("Return")
                    result = exercise(app, prompt, allowed, expected,
                                      approvals={"video": 2, "chat": 0, "aeri": 6}.get(case, 1),
                                      timeout={"chat": 65, "aeri": 300}.get(case, 180),
                                      max_approvals=12 if case == "aeri" and options.video_model == "edge" else None)
                    if case in ("zero", "edge", "video", "aeri"):
                        result.update(validate_assets(
                            app, root, case == "edge" or (case in ("video", "aeri") and options.video_model == "edge"),
                            count=6 if case == "aeri" else 1,
                        ))
                    if case in ("video", "aeri"):
                        (out / "video-agent.json").write_text(json.dumps(result, ensure_ascii=False, indent=2))
                        result["renders"] = render_video(app, root, source_name, count=6 if case == "aeri" else 1)
                    results[case] = {"status": "PASS", **result}
                except (AssertionError, LookupError, StopIteration, subprocess.SubprocessError) as exc:
                    results[case] = {"status": "FAIL", "error": str(exc)}
                    app.screenshot(out / f"{case}-failure.png")
                (out / "results.json").write_text(json.dumps(results, ensure_ascii=False, indent=2) + "\n")
        finally:
            status = app.close_gracefully()
            (out / "shutdown.json").write_text(json.dumps({"exitCode": status}) + "\n")
    print(json.dumps(results, ensure_ascii=False, indent=2))
    return 0 if results and all(r["status"] == "PASS" for r in results.values()) else 1


if __name__ == "__main__":
    raise SystemExit(main())
