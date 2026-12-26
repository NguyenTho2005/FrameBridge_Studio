#!/usr/bin/python3
"""Exercise the packaged Tauri composer with X11 clipboard ownership and Nemo XDND."""
import argparse
import json
import importlib.util
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
import secrets
import shutil
import time
import uuid

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "test-artifacts/v1.1.0/scripts"))
import fb_native

benchmark_spec = importlib.util.spec_from_file_location("native_benchmark", ROOT / "scripts/benchmark-linux.py")
benchmark = importlib.util.module_from_spec(benchmark_spec)
benchmark_spec.loader.exec_module(benchmark)


def until(function, label, timeout=12):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = function()
        if value:
            return value
        time.sleep(.15)
    raise AssertionError(label)


def seed(output, env, agent, engine, generate=False):
    root = output / "fixture-project"
    root.mkdir()
    if engine == "raea":
        (root / "compositions").mkdir()
        (root / "brief.ts").write_text('export default { title: "Attachment Fixture", deliverables: [{name: "main", composition: "compositions/main.tsx"}] };')
        (root / "compositions/main.tsx").write_text('''import { AbsoluteFill, Composition, registerRoot } from "raea";
const Scene = () => <AbsoluteFill style={{background:"#101020"}}/>;
registerRoot(() => <Composition id="main" width={360} height={640} fps={30} durationInFrames={150} component={Scene}/>);
''')
    elif generate:
        (root / "index.html").write_text("""<!doctype html><html lang="en">
<head><meta charset="utf-8"><title>Native attachments fixture</title>
<style>html,body { margin: 0; overflow: hidden } #root { position: relative; width: 360px; height: 640px; background: #101020; color: white; }</style></head>
<body><div id="root" data-composition-id="main" data-width="360" data-height="640" data-fps="30" data-duration="5"><h1>Native attachments fixture</h1></div>
<script>window.__timelines = window.__timelines || {};</script>
</body></html>""")
    else:
        (root / "index.html").write_text("<!doctype html><html><body>Native attachments fixture</body></html>")
    db = Path(env["XDG_DATA_HOME"]) / "framebridge-rust-studio/framebridge.db"
    project, profile = str(uuid.uuid4()), str(uuid.uuid4())
    timestamp = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    adapter_kind = "codex" if agent else "custom_cli"
    if agent:
        executable = str(agent)
    else:
        executable = str(output / "fixture-agent")
        Path(executable).write_text(
            "#!/usr/bin/python3\nimport json, pathlib, re, sys\n"
            "prompt = sys.argv[-1]\n"
            "manifest = json.JSONDecoder().raw_decode(prompt.split('Selected attachments (JSON): ', 1)[1])[0]\n"
            "assert all(pathlib.Path(a['reference']).is_file() for a in manifest)\n"
            "assert any(pathlib.Path(a['reference']).read_bytes().startswith(b'\\x89PNG') for a in manifest)\n"
            "print('Attachment transport fixture verified ' + str(len(manifest)) + ' readable files')\n"
        )
        Path(executable).chmod(0o700)
    with sqlite3.connect(db) as connection:
        connection.execute(
            """INSERT INTO agent_profiles(id, name, adapter_kind, executable_path, is_default,
               created_at, updated_at) VALUES (?, ?, ?, ?, 1, ?, ?)""",
            (profile, "Attachment test", adapter_kind, executable, timestamp, timestamp),
        )
        connection.execute(
            """INSERT INTO projects(id, name, root_path, engine_id, agent_profile_id, created_at, updated_at, last_opened_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?)""",
            (project, "Attachment Fixture", str(root), engine, profile, timestamp, timestamp, timestamp),
        )
    return root, db


def clipboard_text(text):
    return subprocess.Popen(
        ["/usr/bin/python3", "-c",
         "import gi,sys; gi.require_version('Gtk','3.0'); "
         "from gi.repository import Gtk,Gdk; "
         "c=Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD); "
         "c.set_text(sys.argv[1],-1); print('ready',flush=True); Gtk.main()", text],
        stdout=subprocess.PIPE, text=True,
    )


def clipboard_image(path):
    return subprocess.Popen(
        ["/usr/bin/python3", "-c",
         "import gi,sys; gi.require_version('Gtk','3.0'); "
         "from gi.repository import Gtk,Gdk,GdkPixbuf; "
         "c=Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD); "
         "c.set_image(GdkPixbuf.Pixbuf.new_from_file(sys.argv[1])); "
         "print('ready',flush=True); Gtk.main()", str(path)],
        stdout=subprocess.PIPE, text=True,
    )


def click_composer(app):
    _, _, width, height = app.origin()
    assert width == 1440 and height == 900, "Unexpected size for default native composer coordinates"
    subprocess.run(["wmctrl", "-ia", app.wid], check=True)
    app.click(320, height - 170)


def window_ids():
    return {line.split()[0] for line in subprocess.check_output(["wmctrl", "-l"], text=True).splitlines()}


def nemo_drag(app, env, fixtures, names, destination, during=None, source_x=960, after_drop=None):
    previous = window_ids()
    log = open(fixtures.parent / "nemo.log", "a")
    bus = fixtures.parent / "isolated-session.conf"
    # Prevent portal or keyring activation from reusing the user's desktop session.
    bus.write_text("""<busconfig>
      <type>session</type><listen>unix:tmpdir=/tmp</listen>
      <policy context="default">
        <allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/>
      </policy>
    </busconfig>""")
    process = subprocess.Popen(
        ["dbus-run-session", f"--config-file={bus}", "--", "nemo", "--no-desktop", str(fixtures)],
        env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True,
    )
    original = app.wid
    try:
        wid = until(lambda: next(iter(window_ids() - previous), None), "Nemo did not open", timeout=25)
        subprocess.run(["wmctrl", "-ir", wid, "-e", f"0,{source_x},80,510,650"], check=True)
        time.sleep(1)
        app.wid = wid
        app.key("2", "Control_L")
        time.sleep(.4)
        words = app.ocr()
        targets = []
        normalize = lambda text: re.sub(r"[^a-z0-9]", "", text.lower())
        for name in names:
            word = next((word for word in words if normalize(word.text) == normalize(name)), None)
            if not word:
                word = next((word for word in app.ocr(psm=6) if normalize(word.text) == normalize(name)), None)
            if word:
                targets.append((word.cx, word.cy))
            else:
                # Nemo's default detail view uses a fixed row grid for these short fixture lists.
                entries = sorted(file.name for file in fixtures.iterdir())
                assert name in entries and len(entries) <= 12
                app.screenshot(fixtures.parent / "nemo-locate.png")
                targets.append((222, 111 + 25 * entries.index(name)))
        for i, (x, y) in enumerate(targets):
            if i == 0:
                app.click(x, y)
            else:
                ctrl = app.x.XKeysymToKeycode(app.dpy, app.x.XStringToKeysym(b"Control_L"))
                app.xt.XTestFakeKeyEvent(app.dpy, ctrl, 1, 0)
                app.click(x, y)
                app.xt.XTestFakeKeyEvent(app.dpy, ctrl, 0, 0)
                app.x.XFlush(app.dpy)
        x, y = targets[0]
        left, top, _, _ = app.origin()
        app.wid = original
        app_left, app_top, _, _ = app.origin()
        x, y = left + x - app_left, top + y - app_top
        if destination == "clipboard":
            app.key("c", "Control_L")
            subprocess.run(["wmctrl", "-ia", original], check=True)
            click_composer(app)
            app.key("v", "Control_L", pause=.5)
        else:
            # Selecting and starting the drag must be separate clicks under GTK.
            time.sleep(.55)
            app.move(x, y)
            time.sleep(.12)
            app.xt.XTestFakeButtonEvent(app.dpy, 1, 1, 0)
            app.x.XFlush(app.dpy)
            for n in range(1, 29):
                app.move(round(x + (destination[0] - x) * n / 28), round(y + (destination[1] - y) * n / 28))
                time.sleep(.025)
            if during:
                during()
            app.xt.XTestFakeButtonEvent(app.dpy, 1, 0, 0)
            app.x.XFlush(app.dpy)
            if after_drop:
                after_drop()
            time.sleep(.3)
    finally:
        app.wid = original
        if process.poll() is None:
            os.killpg(process.pid, 15)
            process.wait(timeout=5)
        log.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=lambda v: Path(v).resolve(strict=True))
    parser.add_argument("output", type=lambda v: Path(v).resolve())
    parser.add_argument("--codex", type=lambda v: Path(v).absolute(), help="Use a configured Codex account with a randomized visual fixture")
    parser.add_argument("--clipboard-only", action="store_true")
    parser.add_argument("--stress", action="store_true", help="Exercise a 512 MiB file and cancel a 2 GiB native video import")
    parser.add_argument("--script-studio", action="store_true", help="Give Codex a native document attachment in Script Studio")
    parser.add_argument("--narration", type=lambda value: Path(value).resolve(strict=True), help="Use a real WAV as the NLE linked audio fixture")
    parser.add_argument("--nle", action="store_true", help="Verify linked media and a confirmed Codex timeline transaction")
    parser.add_argument("--generate", choices=("hyperframes", "raea"), help="Send the attached image to Codex and validate/render the resulting project")
    args = parser.parse_args()
    if (args.generate or args.nle or args.script_studio) and not args.codex:
        parser.error("The live workspace scenarios require --codex")
    out = args.output
    out.mkdir()
    results = {"session": "X11 / Xephyr", "checks": {}, "latencyMs": {}}
    env = {**os.environ, "GDK_BACKEND": "x11", "FRAMEBRIDGE_BENCH_RAF": "1",
           "GIO_USE_VFS": "local", "GTK_USE_PORTAL": "0", "NO_AT_BRIDGE": "1"}
    runtime = out / "runtime"
    runtime.mkdir(mode=0o700)
    env["XDG_RUNTIME_DIR"] = str(runtime)
    if args.binary.suffix == ".AppImage":
        env["APPIMAGE_EXTRACT_AND_RUN"] = "1"
    for group in ("DATA", "CACHE", "CONFIG"):
        path = out / group.lower()
        path.mkdir()
        env[f"XDG_{group}_HOME"] = str(path)

    def record(name, action):
        first_cpu = {pid: ticks for pid, _, ticks in benchmark.process_tree(app.proc.pid)}
        start = time.monotonic()
        try:
            action()
            results["checks"][name] = "PASS"
        except (AssertionError, LookupError, sqlite3.Error, subprocess.SubprocessError) as error:
            results["checks"][name] = f"FAIL: {error}"
            app.screenshot(out / f"failed-{name}.png")
        finally:
            elapsed = time.monotonic() - start
            results["latencyMs"][name] = round(elapsed * 1000)
            tree = benchmark.process_tree(app.proc.pid)
            delta = sum(max(0, ticks - first_cpu.get(pid, 0)) for pid, _, ticks in tree)
            results.setdefault("resources", {})[name] = {
                "cpuPercent": round(100 * delta / os.sysconf("SC_CLK_TCK") / elapsed, 2),
                "processTreePssKiB": sum(benchmark.memory(pid)["pss_kib"] or 0 for pid, _, _ in tree),
            }
            results["frameSamples"] = re.findall(r"fb_raf_metrics (.*)", (out / "app.log").read_text())
            (out / "results.json").write_text(json.dumps(results, indent=2))

    with fb_native.Display(int(os.environ.get("FRAMEBRIDGE_TEST_DISPLAY", "191")), "1600x1000x24"):
        env.update(DISPLAY=os.environ["DISPLAY"], XAUTHORITY=os.environ["XAUTHORITY"])
        app = fb_native.App([args.binary], env, out / "initialize.log").start()
        app.close_gracefully()
        root, db = seed(out, env, args.codex, args.generate or "hyperframes", bool(args.generate))
        nle_project = None
        if args.nle:
            nle_project = json.loads(subprocess.check_output([args.binary, "--nle-exec", "editor.create_project",
                '{"name":"Native NLE Attachment Fixture"}'], env=env))
        app = fb_native.App([args.binary], env, out / "app.log").start()
        try:
            try:
                until(lambda: any(
                    word.text.lower().startswith(("describe", "fixtu")) for word in app.ocr()
                ), "Seeded composer is not visible", timeout=24)
            finally:
                app.screenshot(out / "01-project.png")
            assets = root / "assets/attachments"
            fixtures = out / "source-files"
            fixtures.mkdir()
            screenshot = out / "clipboard-source.png"
            app.screenshot(screenshot)
            (fixtures / "notes.txt").write_text("FrameBridge attachment sentinel document")
            (fixtures / "brief.md").write_text("FrameBridge attachment sentinel creative brief")
            (fixtures / "outside.txt").write_text("Drop outside the composer")
            (fixtures / "manual.md").write_text("Second file-manager URI in the clipboard")
            (fixtures / "blocked.exe").write_bytes(b"not executable, deliberately unsupported")
            subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=lime:s=128x96:d=1",
                            "-c:v", "libx264", "-pix_fmt", "yuv420p", str(fixtures / "motion.mp4")], check=True)
            if args.narration:
                shutil.copyfile(args.narration, fixtures / "sound.wav")
            else:
                subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=d=1",
                                str(fixtures / "sound.wav")], check=True)

            def image_paste():
                click_composer(app)
                owner = clipboard_image(screenshot)
                try:
                    assert owner.stdout.readline().strip() == "ready"
                    time.sleep(.35)
                    app.key("v", "Control_L", pause=.4)
                    imported = until(lambda: next(iter(assets.glob("*.png")), None), "Clipboard PNG was never persisted")
                    assert imported.read_bytes().startswith(b"\x89PNG")
                    until(lambda: list((out / "data/framebridge-rust-studio/previews").glob("attachment-*.jpg")), "Thumbnail missing")
                    until(lambda: any("attachment" in w.text.lower() and w.cx < 640 for w in app.ocr()), "Attachment card was not visible")
                    app.screenshot(out / "02-image-pasted.png")
                    app.key("v", "Control_L", pause=.8)
                    assert len(list(assets.glob("*.png"))) == 1, "Duplicate clipboard image was copied twice"
                finally:
                    owner.terminate()
                    owner.wait(timeout=5)

            def text_paste():
                click_composer(app)
                owner = clipboard_text("NATIVE TEXT SENTINEL")
                try:
                    assert owner.stdout.readline().strip() == "ready"
                    time.sleep(.35)
                    app.key("v", "Control_L", pause=.65)
                    until(lambda: "SENTINEL" in " ".join(word.text.upper() for word in app.ocr()), "Text paste not found in composer")
                    app.screenshot(out / "native-text.png")
                finally:
                    owner.terminate()
                    owner.wait(timeout=5)

            def payload(response_timeout=12):
                click_composer(app)
                expected = None
                if args.codex:
                    import cairo
                    shapes = ("circle", "square")
                    colors = {"red": (1, 0, 0), "green": (0, .72, 0), "blue": (0, .2, 1)}
                    color = secrets.choice(tuple(colors))
                    shape = secrets.choice(shapes)
                    count = 2 + secrets.randbelow(4)
                    expected = (color, shape, str(count))
                    canvas = cairo.ImageSurface(cairo.FORMAT_RGB24, 640, 240)
                    context = cairo.Context(canvas)
                    context.set_source_rgb(1, 1, 1)
                    context.paint()
                    context.set_source_rgb(*colors[color])
                    for index in range(count):
                        x = 65 + index * 115
                        if shape == "circle":
                            context.arc(x, 120, 35, 0, 6.2832)
                        else:
                            context.rectangle(x - 35, 85, 70, 70)
                        context.fill()
                    reference = out / "vision-canvas.png"
                    canvas.write_to_png(str(reference))
                    owner = clipboard_image(reference)
                    try:
                        assert owner.stdout.readline().strip() == "ready"
                        time.sleep(.35)
                        app.key("v", "Control_L", pause=.65)
                        until(lambda: len(list(assets.glob("*.png"))) == 2, "Randomized image did not persist")
                    finally:
                        owner.terminate()
                        owner.wait(timeout=5)
                app.key("a", "Control_L")
                app.type_text("Describe the color shape and count of the shapes in the second image." if args.codex else "Verify attachments")
                app.key("Return", "Control_L")
                def query():
                    with sqlite3.connect(db) as connection:
                        row = connection.execute("SELECT content, attachments_json FROM messages WHERE role='user' ORDER BY created_at DESC LIMIT 1").fetchone()
                        answer = connection.execute("SELECT content,status FROM messages WHERE role='assistant' ORDER BY created_at DESC LIMIT 1").fetchone()
                        if not row or not answer or answer[1] == "running":
                            return None
                        return row, answer
                user, answer = until(query, "Agent result not recorded", response_timeout)
                assert any(str(assets) in value for value in json.loads(user[1])), user
                assert answer[1] == "completed", answer
                if expected:
                    results["randomizedVisionExpected"] = expected
                    results["agentResponse"] = answer[0]
                    response = answer[0].lower()
                    number = {"2": "two", "3": "three", "4": "four", "5": "five"}[expected[2]]
                    assert expected[0] in response and expected[1] in response and (expected[2] in response or number in response), answer
                else:
                    assert "Attachment transport fixture verified" in answer[0], answer
                    results["agentResponse"] = answer[0]

            def script_document():
                marker = "FBR-" + secrets.token_hex(4)
                (fixtures / "script-notes.txt").write_text(
                    f'The narrator must read the launch phrase {marker} as the first line.\n'
                )
                try:
                    app.click_text("Script Studio", exact=True, timeout=3, pause=2)
                except LookupError:
                    assert app.origin()[2:] == (1440, 900)
                    app.click(699, 22, pause=2)
                app.click(480, 310)
                app.type_text("Use the attachment to write a short original video script. Include its exact narrator launch phrase.")
                nemo_drag(app, env, fixtures, ["script-notes.txt"], (480, 310))
                path = until(lambda: next(iter(assets.glob("*script-notes.txt")), None), "Script Studio did not import the document")
                app.screenshot(out / "script-document.png")
                app.click(510, 150)

                def response():
                    with sqlite3.connect(db) as connection:
                        row = connection.execute("SELECT content,status FROM messages WHERE role='assistant' ORDER BY created_at DESC LIMIT 1").fetchone()
                        return row if row and row[1] != "running" else None

                answer = until(response, "No Script Studio agent result was recorded", 120)
                with sqlite3.connect(db) as connection:
                    attachments = connection.execute("SELECT attachments_json FROM messages WHERE role='user'").fetchone()[0]
                assert str(path) in json.loads(attachments), attachments
                assert answer[1] == "completed" and marker.lower() in answer[0].lower(), answer
                results["documentMarker"] = marker
                results["agentResponse"] = answer[0]

            def nle_link_and_edit():
                try:
                    app.click_text("Video Editor", exact=True, timeout=3)
                except LookupError:
                    assert app.origin()[2:] == (1440, 900)
                    app.click(822, 22)

                def locate(pattern, x=1100):
                    return next((w for w in app.ocr() if w.cx > x and re.search(pattern, w.text, re.I)), None)

                time.sleep(3)
                composer = (1170, 544)
                nemo_drag(app, env, fixtures, ["motion.mp4", "sound.wav"], composer, source_x=45)
                nle_db = Path(env["XDG_DATA_HOME"]) / "framebridge-rust-studio/video-editor/nle.db"

                def linked_assets():
                    with sqlite3.connect(nle_db) as connection:
                        entries = connection.execute("SELECT id, source_path, managed_copy FROM nle_media_assets WHERE project_id=?",
                                                     (nle_project["id"],)).fetchall()
                    return entries if len(entries) == 2 else None

                linked = until(linked_assets, "Video Editor did not link both assets")
                assert all(not entry[2] and Path(entry[1]).parent == fixtures for entry in linked), linked
                app.screenshot(out / "nle-linked-media.png")
                app.click(1178, 229)
                app.key("Home")
                app.key("Down")
                app.key("Return")
                app.click(*composer)
                app.type_text("Add the attached video and attached audio to the timeline at zero seconds. Use the attached project asset IDs. Return one valid editing transaction for confirmation.")
                app.key("Return")
                def find_apply():
                    button = locate(r"^Apply")
                    if button:
                        return button
                    app.move(1260, 475)
                    for _ in range(8):
                        app.xt.XTestFakeButtonEvent(app.dpy, 5, 1, 0)
                        app.xt.XTestFakeButtonEvent(app.dpy, 5, 0, 0)
                    app.x.XFlush(app.dpy)
                    return None
                def plan_controls():
                    apply = locate(r"^Apply")
                    if apply:
                        return apply.cx, apply.cy
                    dismiss = locate(r"^Dismiss")
                    if dismiss and app.origin()[2:] == (1440, 900):
                        return dismiss.cx - 132, dismiss.cy
                    find_apply()
                    return None

                apply = until(plan_controls, "The native Apply Plan button was not identified", 180)
                app.click(*apply)

                def committed():
                    with sqlite3.connect(nle_db) as connection:
                        row = connection.execute("SELECT revision,timeline_json FROM nle_projects WHERE id=?",
                                                 (nle_project["id"],)).fetchone()
                    return row if row and row[0] > nle_project["revision"] else None

                revision, timeline = until(committed, "The confirmed NLE edit was not committed", 16)
                assert all(entry[0] in timeline for entry in linked), "The timeline does not reference both selected linked assets"
                results["nleRevision"] = revision
                app.screenshot(out / "nle-confirmed-timeline.png")

            def generate_from_attachment():
                image_path = fixtures / "green-graphic.png"
                subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "color=0x22be3b:s=360x640",
                    "-frames:v", "1", "-threads", "1", str(image_path)], check=True)
                owner = clipboard_image(image_path)
                try:
                    assert owner.stdout.readline().strip() == "ready"
                    time.sleep(.35)
                    click_composer(app)
                    app.key("v", "Control_L", pause=.65)
                    imported = until(lambda: next(iter(assets.glob("*.png")), None), "Generation image did not persist")
                finally:
                    owner.terminate()
                    owner.wait(timeout=5)
                app.click(394, 855)
                app.key("Home")
                app.key("Down")
                app.key("Down")
                app.key("Return")
                click_composer(app)
                brief = "Create an original five-second vertical animation. Use the attached image as the full-screen background in the output. Add a short animated title above it. Keep the exact local asset reference and make the background visible throughout."
                if args.generate == "hyperframes":
                    brief += " Keep the starter root element and its explicit composition dimensions and duration. Register the paused timeline on window.__timelines.main. Put the image element directly inside the composition root."
                # Insert an ordinary application draft through the desktop clipboard. Keystrokes submit the request.
                owner = clipboard_text(brief)
                try:
                    assert owner.stdout.readline().strip() == "ready"
                    time.sleep(.35)
                    app.key("v", "Control_L", pause=.75)
                finally:
                    owner.terminate()
                    owner.wait(timeout=5)
                app.key("Return", "Control_L")

                def outcome():
                    with sqlite3.connect(db) as connection:
                        row = connection.execute("SELECT content,status FROM messages WHERE role='assistant' ORDER BY created_at DESC LIMIT 1").fetchone()
                        return row if row and row[1] != "running" else None

                answer = until(outcome, "Generation did not finish", 180)
                results["generationAgentResponse"] = answer
                assert answer[1] == "completed", answer
                source = root / ("index.html" if args.generate == "hyperframes" else "compositions/main.tsx")
                assert imported.name in source.read_text(), f"Missing asset reference in {source.name}"
                with sqlite3.connect(db) as connection:
                    project_id = connection.execute("SELECT id FROM projects").fetchone()[0]
                parameters = json.dumps({"project_id": project_id})

                def studio(tool):
                    return json.loads(subprocess.check_output([args.binary, "--studio-exec", f"studio.{tool}", parameters],
                        env=env, timeout=160))

                validation = studio("validate_composition")
                results["compositionValidation"] = validation
                assert validation["valid"], validation
                render = studio("request_draft_render")
                results["render"] = render
                video = next(iter((root / "out").glob("*.mp4")), None)
                assert video is not None and video.stat().st_size > 1024, render
                raw = subprocess.check_output(["ffmpeg", "-v", "error", "-ss", "2.5", "-i", str(video),
                    "-frames:v", "1", "-vf", "scale=96:96", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
                pixels = zip(raw[::3], raw[1::3], raw[2::3])
                green_fraction = sum(1 for r, g, b in pixels if g > 135 and g > r + 65 and g > b + 65) / (96 * 96)
                results["attachedGraphicPixelFraction"] = green_fraction
                assert green_fraction > .45, green_fraction

            if args.script_studio:
                record("scriptStudioDocumentDelivery", script_document)
            elif args.nle:
                record("nleLinkedMediaAndConfirmedEdit", nle_link_and_edit)
            elif args.generate:
                record("liveGeneratedAssetRender", generate_from_attachment)
            else:
                record("systemTextPaste", text_paste)
                record("systemScreenshotPaste", image_paste)

                def draft_switch():
                    script_tab = min([w for w in app.ocr() if w.text.strip().lower() == "script" and w.cy < 60], key=lambda w: w.cx)
                    app.click(script_tab.cx, script_tab.cy)
                    until(lambda: any(w.text.lower().strip(":") == "idea" for w in app.ocr()), "Script workspace was not visible", timeout=15)
                    video_tab = min([w for w in app.ocr() if w.text.strip().lower() == "studio" and w.cy < 60 and w.cx < 720], key=lambda w: w.cx)
                    app.click(video_tab.cx, video_tab.cy)
                    def restored():
                        words = " ".join(word.text.lower() for word in app.ocr() if 280 < word.cx < 615 and word.cy > 600)
                        return "clipboard" in words and "sentinel" in words
                    until(restored, "Returning to Video Studio did not restore the image and prompt")
                    app.screenshot(out / "draft-restored.png")

                record("workspaceDraftSwitch", draft_switch)

                def file_references():
                    nemo_drag(app, env, fixtures, ["notes.txt", "manual.md"], "clipboard")
                    for name in ("notes.txt", "manual.md"):
                        until(lambda: list(assets.glob("*" + name)), "Nemo clipboard URI was not imported: " + name)
                    words = app.ocr()
                    prompt = " ".join(word.text for word in words if 285 < word.cx < 605 and 710 < word.cy < 770)
                    assert "SENTINEL" in prompt and "/tmp/" not in prompt, prompt

                def drop_mixed():
                    _, _, _, height = app.origin()
                    dest = (352, height - 158)
                    def hover():
                        time.sleep(.5)
                        app.screenshot(out / "03-drop-hover.png")
                    nemo_drag(app, env, fixtures, ["brief.md", "motion.mp4", "sound.wav"], dest, during=hover)
                    for name in ("brief.md", "motion.mp4", "sound.wav"):
                        until(lambda: list(assets.glob("*" + name)), "Nemo did not import " + name)
                    app.screenshot(out / "04-drop-result.png")

                if not args.clipboard_only:
                    record("nemoClipboardFileReference", file_references)
                    record("nemoNativeMixedDrop", drop_mixed)

                    def outside():
                        expected = sorted(assets.glob("*"))
                        nemo_drag(app, env, fixtures, ["outside.txt"], (780, 260))
                        assert sorted(assets.glob("*")) == expected, "Outside drop changed the attachment directory"
                    record("dropOutsideComposer", outside)

                    def unsupported():
                        _, _, _, height = app.origin()
                        nemo_drag(app, env, fixtures, ["blocked.exe"], (352, height - 158))
                        until(lambda: "unsupported" in " ".join(w.text.lower() for w in app.ocr()), "Unsupported file error was not displayed")
                        assert not list(assets.glob("*.exe"))
                        app.screenshot(out / "05-unsupported.png")

                    record("agentAttachmentDelivery", lambda: payload(180 if args.codex else 20))
                    if args.stress:
                        def large_import():
                            large = fixtures / "large.mp4"
                            shutil.copyfile(fixtures / "motion.mp4", large)
                            with large.open("ab") as stream:
                                stream.truncate(512 * 1024 * 1024)
                            dropped_at = []
                            nemo_drag(app, env, fixtures, ["large.mp4"], (352, 742), after_drop=lambda: dropped_at.append(time.monotonic()))
                            persisted = until(lambda: next(iter(assets.glob("*large.mp4")), None), "Large video import did not finish", 40)
                            assert persisted.stat().st_size == large.stat().st_size
                            results["largeFilePublishMs"] = round((time.monotonic() - dropped_at[0]) * 1000)
                            time.sleep(1)
                            app.screenshot(out / "large-video.png")
                            app.click(552, 640, pause=.4)
                            assert persisted.is_file(), "Clearing the draft removed a registered asset"

                        def cancel_import():
                            cancelled = fixtures / "cancel.mp4"
                            shutil.copyfile(fixtures / "motion.mp4", cancelled)
                            with cancelled.open("ab") as stream:
                                stream.truncate(2 * 1024 * 1024 * 1024)
                            def cancel():
                                time.sleep(.22)
                                app.click(552, 640, pause=.1)
                            nemo_drag(app, env, fixtures, ["cancel.mp4"], (352, 742), after_drop=cancel)
                            time.sleep(3)
                            assert not list(assets.glob("*cancel.mp4")), "The cancelled video was published"
                            assert not list(assets.glob(".*.part")), "A partial file remains after cancellation"

                        record("largeVideoDropAndRemove", large_import)
                        record("cancelActiveVideoImport", cancel_import)
                    record("unsupportedFileDrop", unsupported)
                else:
                    record("agentAttachmentDelivery", lambda: payload(180 if args.codex else 20))
        finally:
            app.close_gracefully()
    if any(value != "PASS" for value in results["checks"].values()):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
