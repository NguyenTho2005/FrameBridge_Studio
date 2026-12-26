"""Run from repo root with output folder name and unused X display number.
Uses isolated native profiles, a local RPC fixture, real ZeroTTS, network media and HyperFrames.
"""

import runpy
import shutil
import sqlite3
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, "test-artifacts/v1.1.0/scripts")
import hashlib
import json
import re
import subprocess

from e2e_common import seed_fixture_project, seed_profile
from fb_native import App, Display, xdg_env

work = Path(tempfile.mkdtemp(prefix="fb-two-"))
print(work, flush=True)
out = Path("docs/verification/v1.5.4/concurrency") / sys.argv[1]
out.mkdir(exist_ok=True, parents=True)
with Display(int(sys.argv[2]), "1700x1100x24"):
    env = xdg_env(work / "profile")
    env["FRAMEBRIDGE_HYPERFRAMES_CLI"] = str(
        Path.home() / ".config/HyperFrames/agent-cli/bin/hyperframes"
    )
    binary = "src-tauri/target/release/framebridge-rust-studio"
    boot = App([binary], env, work / "boot.log")
    boot.start()
    time.sleep(2)
    boot.close_gracefully()
    db = seed_profile(
        env,
        model="opencode/mimo-v2.6-flash-free",
        layout={"themeMode": "dark", "language": "en"},
    )
    f = seed_fixture_project(env, "E2E-Aeri")
    root = Path(f["root"])
    other = root.parent / "capcraft"
    shutil.copytree(root, other)
    with sqlite3.connect(db) as c:
        c.execute(
            "insert into projects (id,name,root_path,engine_id,agent_profile_id,model_id,selected_skills_json,archived,template_id,created_at,updated_at,last_opened_at) select 'cap','E2E-CapCraft',?,engine_id,agent_profile_id,model_id,'[]',0,template_id,created_at,updated_at,'2026-01-01' from projects",
            (str(other),),
        )
    insert = runpy.run_path("scripts/verify-soft-neo-agents.py")["insert_profile"]
    runpy.run_path("scripts/verify-soft-neo-live.py")["seed_zerotts"](work / "profile")
    insert(
        db,
        "qa-rpc",
        "Studio QA",
        "custom_rpc",
        "/usr/bin/python3",
        [str(Path(__file__).resolve().parent / "fixtures/production-rpc.py")],
        timeout=200,
        options={
            "timeoutSeconds": 200,
            "modifiesFiles": True,
            "rpc": {
                "method": "reply",
                "params": {"prompt": "{prompt}"},
                "toolBroker": True,
                "eventMethod": "update",
                "modelsMethod": "models",
            },
            "response": {"delta": "/delta", "completion": "/done"},
        },
    )
    with sqlite3.connect(db) as c:
        c.execute("update projects set agent_profile_id='qa-rpc',model_id=null")
    with sqlite3.connect(db) as c:
        c.execute(
            """insert or replace into app_preferences values ('productionConcurrency','{"renders":1}',datetime('now'))"""
        )
    app = App([binary], env, work / "app.log")
    app.start()
    app.resize(1440, 900)
    time.sleep(5)

    def ask(name):
        prompt = "Create a video about " + name + " with local narration and image."
        app.click(400, 710)
        app.key("a", "Control_L")
        app.paste(prompt)
        time.sleep(0.3)
        app.key("Return", "Control_L")
        time.sleep(1)

    def check():
        rows = app.db_query(
            "select s.project_id,s.agent_profile_id,m.status,substr(m.content,-90) from messages m join sessions s on s.id=m.session_id where m.role='assistant'"
        )
        print(time.time(), rows, flush=True)
        return rows

    try:
        app.screenshot(out / "start.png")
        ask("Aeri")
        time.sleep(1)
        app.click(90, 377, pause=1.8)
        ask("CapCraft")
        app.screenshot(out / "both.png")
        selected = "capcraft"
        count = 0
        overlap = False
        for i in range(125):
            rows = check()
            overlap |= len(rows) == 2 and all(row[2] == "running" for row in rows)
            if len(rows) == 2 and all(
                r[2] in ("completed", "failed", "cancelled", "source_unchanged")
                for r in rows
            ):
                break
            shot = work / "current.png"
            app.screenshot(shot)
            words = app.ocr(image=shot)
            # This isolated QA profile runs only the local test adapter with three fixed broker calls.
            approve = [
                w
                for w in words
                if "approve" in w.text.lower() and 280 < w.cx < 425 and 240 < w.cy < 690
            ]
            if approve:
                count += 1
                shutil.copy(shot, out / f"approval-{count}.png")
                app.click(approve[0].cx, approve[0].cy, pause=0.8)
            else:
                other = "aeri" if selected == "capcraft" else "capcraft"
                hits = [
                    w
                    for w in words
                    if other in w.text.lower()
                    and w.left < 125
                    and 250 < w.top < 417
                    and "project" not in w.text.lower()
                ]
                if hits:
                    app.click(86, hits[0].cy, pause=1.2)
                    selected = other
            time.sleep(0.6)
        app.screenshot(out / "end.png")
        assert overlap and {(p, s, text) for p, _, s, text in rows} == {
            ("pkg-fixture", "completed", "Rendered Aeri"),
            ("cap", "completed", "Rendered CapCraft"),
        }, rows
        assert app.db_query("pragma integrity_check") == [("ok",)]
        jobs = app.db_query(
            "select project_id,status,output_path from render_jobs where quality='final'"
        )
        assert len(jobs) == 2 and {p for p, _, _ in jobs} == {"pkg-fixture", "cap"}, (
            jobs
        )
        report = {}
        for project, status, path in jobs:
            folder = root if project == "pkg-fixture" else root.parent / "capcraft"
            assert status == "completed" and Path(path).resolve().is_relative_to(
                folder.resolve()
            )
            source = (folder / "index.html").read_text()
            files = [
                (folder / f).resolve() for f in re.findall(r'src="([^"]+)"', source)
            ]
            assert all(f.is_relative_to(folder.resolve()) for f in files)
            assert {f.suffix for f in files} == {".wav", ".png"}
            subprocess.run(
                [
                    "ffmpeg",
                    "-v",
                    "error",
                    "-xerror",
                    "-i",
                    path,
                    "-map",
                    "0:v:0",
                    "-map",
                    "0:a:0",
                    "-f",
                    "null",
                    "-",
                ],
                check=True,
            )
            shutil.copyfile(path, out / (folder.name + ".mp4"))
            report[project] = {
                f.suffix: hashlib.sha256(f.read_bytes()).hexdigest()
                for f in files + [Path(path)]
            }
        for extension in [".mp4", ".wav", ".png"]:
            assert report["pkg-fixture"][extension] != report["cap"][extension]
        (out / "verified.json").write_text(json.dumps(report, indent=2))
    finally:
        print(app.close_gracefully())
