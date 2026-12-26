import json
import sys
from pathlib import Path


def send(**packet):
    print(json.dumps({"jsonrpc": "2.0", **packet}), flush=True)


def recv():
    return json.loads(sys.stdin.readline())


start = recv()
if start["method"] == "models":
    send(id=start["id"], result=[{"id": "fixture", "name": "Fixture"}])
    sys.exit()
send(id=start["id"], result={})
here = Path.cwd()
assert here.name in ("package-fixture", "capcraft")
name = "Aeri" if here.name == "package-fixture" else "CapCraft"


def log(v):
    with open(here / "rpc-results.txt", "a") as f:
        print(json.dumps(v, ensure_ascii=False)[:800], file=f)


def call(name, args):
    send(
        id=name,
        method="framebridge/tools/call",
        params={"name": name, "arguments": args},
    )
    reply = recv()
    log(reply)
    return reply.get("result", {})


send(id="list", method="framebridge/tools/list")
names = [t["name"] for t in recv()["result"]["tools"]]
log(names)
assert "framebridge_render_video" in names
wav = call(
    "framebridge_generate_speech",
    {"text": "Xin chào, đây là dự án " + name + ".", "model_id": "zerotts-vi-onnx"},
)
asset = "1f680" if name == "Aeri" else "1f3a5"
pic = call(
    "framebridge_media_download",
    {
        "url": "https://raw.githubusercontent.com/twitter/twemoji/v14.0.2/assets/72x72/"
        + asset
        + ".png",
        "author": "Twitter and other contributors",
        "license": "CC BY 4.0",
        "licenseUrl": "https://creativecommons.org/licenses/by/4.0/",
        "attribution": "Twemoji by Twitter and other contributors, CC BY 4.0, github.com/twitter/twemoji",
    },
)
if "audioPath" not in wav or "asset" not in pic:
    send(
        method="update",
        params={"delta": "Required tool failed. See rpc-results.txt", "done": True},
    )
    sys.exit()
voice = Path(wav["audioPath"]).relative_to(here)
image = pic["asset"]["relativePath"]
assert (here / image).is_file() and (here / voice).is_file()
source = f"""<!doctype html><html><head><meta charset="utf-8"></head><body style="margin:0;background:#171721;color:#f4f3ee;font-family:sans-serif">
<div id="root" data-composition-id="main" data-width="640" data-height="360" data-fps="30" data-duration="4">
<section class="clip" id="intro" data-start="0" data-duration="4" style="width:640px;height:360px;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:24px">
<img src="{image}" style="width:72px;height:72px"><b style="font-size:54px">{name}</b>
<div style="font-size:24px;color:#d5f68a">Xin chào, đây là dự án {name}.</div>
<small>Twemoji · Twitter and other contributors · CC BY 4.0 · github.com/twitter/twemoji</small></section>
<audio id="speech" src="{voice}" data-start="0" data-duration="{min(wav["durationMs"] / 1000, 4)}" data-track-index="1"></audio></div></body></html>"""
(here / "index.html").write_text(source)
out = call("framebridge_render_video", {"quality": "final"})
send(
    method="update",
    params={
        "delta": "Rendered " + name
        if out.get("job", {}).get("status") == "completed"
        else "Render failed",
        "done": True,
    },
)
