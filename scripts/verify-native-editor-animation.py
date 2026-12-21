#!/usr/bin/python3
"""Seed a disposable CLI project and measure a keyframed title in native X11 preview."""
import json
import os
import subprocess
import sys
import time
from pathlib import Path

repo = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(repo / "test-artifacts/v1.1.0/scripts"))
import fb_native
from gi.repository import GdkPixbuf

if len(sys.argv) != 3:
    raise SystemExit("Usage: scripts/verify-native-editor-animation.py BINARY NEW_OUTPUT_DIR")
binary = Path(sys.argv[1]).resolve(strict=True)
out = Path(sys.argv[2]).resolve()
out.mkdir()
with fb_native.Display(int(os.environ.get("FRAMEBRIDGE_TEST_DISPLAY", "197")), "1500x1000x24"):
    env = dict(os.environ)
    for category in ("DATA", "CONFIG", "CACHE"):
        path = out / category.lower()
        path.mkdir()
        env[f"XDG_{category}_HOME"] = str(path)

    def tool(name, args):
        return json.loads(subprocess.check_output([binary, "--nle-exec", f"editor.{name}", json.dumps(args)], env=env))

    project = tool("create_project", {"name":"Native Preview Fixture"})
    result = tool("apply_transaction", {"confirmed":True,"transaction":{
        "schema_version":"1.0","project_id":project["id"],"base_revision":project["revision"],"description":"Controlled preview fixture",
        "operations":[
            {"type":"add_text","text":"PREVIEW","time_us":0,"duration_us":6_000_000,"animation":"none","output_ref":"title"},
            {"type":"add_keyframe","clip_id":"$ref:title","property":"x","time_us":0,"value":-0.25,"easing":"bezier","bezier":[0.42,0,0.58,1]},
            {"type":"add_keyframe","clip_id":"$ref:title","property":"x","time_us":4_000_000,"value":0.25},
        ]}})
    assert result["project"]["revision"] > project["revision"]
    app = fb_native.App([binary], env, out / "app.log").start()

    def center_of_title(screenshot):
        pix = GdkPixbuf.Pixbuf.new_from_file(str(screenshot))
        pixels, stride, channels = pix.get_pixels(), pix.get_rowstride(), pix.get_n_channels()
        xs = []
        for y in range(240, 460):
            for x in range(320, 814):
                at = y * stride + x * channels
                if min(pixels[at:at+3]) > 180:
                    xs.append(x)
        assert len(xs) > 20, f"Preview title not visible in {screenshot}"
        return round(sum(xs) / len(xs), 2)

    try:
        time.sleep(6)
        _, _, width, height = app.origin()
        assert (width, height) == (1440, 900), "Fixture uses the default desktop window size"
        app.click(round(width * .568), 22, pause=6)
        start = out / "animation-start.png"
        app.screenshot(start)
        app.click(400, 676, pause=1.2)
        end = out / "animation-end.png"
        app.screenshot(end)
        x0, x1 = map(center_of_title, (start, end))
        # A normalized offset difference of 0.5 spans half the 528 px preview canvas.
        assert abs((x1 - x0) - 264) <= 8, (x0, x1)
        (out / "animation-result.json").write_text(json.dumps({"revision": result["project"]["revision"],
            "startTitleCenterPx": x0,"endTitleCenterPx": x1,"measuredMovementPx": round(x1-x0,2)},indent=2))
    finally:
        app.proc.terminate()
        app.proc.wait(timeout=10)
