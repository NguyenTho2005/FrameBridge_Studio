"""Native desktop stress test with two isolated CLI fixtures and real HyperFrames exports.
Run from the repository root. Never uses the user's database or provider credentials.
"""

import argparse
import json
import runpy
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, "test-artifacts/v1.1.0/scripts")
from e2e_common import seed_fixture_project, seed_profile
from fb_native import App, Display, xdg_env

Sampler = runpy.run_path("scripts/soak-soft-neo.py")["Sampler"]
insert_profile = runpy.run_path("scripts/verify-soft-neo-agents.py")["insert_profile"]
cli = """import time,sys,os
print(os.getcwd(),flush=True)
for step in range(28):
    time.sleep(1)
    print('step',step,flush=True)
print('Done',sys.argv[1][-45:])
"""
parser = argparse.ArgumentParser()
parser.add_argument("out", type=Path)
parser.add_argument("--seconds", type=int, default=1800)
parser.add_argument("--idle-secs", type=int, default=5)
parser.add_argument("--agents-only", action="store_true", help="Run the same agent and project-switch workload without exports")
parser.add_argument("--three-agents", action="store_true")
parser.add_argument("--mixed-engines", action="store_true")
parser.add_argument("--long-export", action="store_true")
parser.add_argument("--display", type=int, default=271)
parser.add_argument(
    "--binary", default="src-tauri/target/release/framebridge-rust-studio"
)
args = parser.parse_args()
if args.agents_only and (args.mixed_engines or args.long_export):
    parser.error("--agents-only cannot be combined with render scenarios")
out = args.out.resolve()
out.mkdir(exist_ok=True, parents=True)
work = Path(tempfile.mkdtemp(prefix="fb-pair-"))
print(work, flush=True)


def seed(env):
    db = seed_profile(
        env, opencode=True, layout={"themeMode": "dark", "language": "en"}
    )
    root = Path(seed_fixture_project(env, "E2E-Aeri")["root"])
    other = root.parent / "capcraft"
    shutil.copytree(root, other)
    for folder, label in [(root, "Aeri"), (other, "CapCraft")]:
        html = folder / "index.html"
        source = html.read_text().replace("Package Fixture", label)
        if args.long_export and folder == root:
            source = source.replace('data-duration="4"', 'data-duration="60"')
        elif args.mixed_engines and folder == root:
            source = source.replace('data-duration="4"', 'data-duration="60"')
        html.write_text(source)
    if args.three_agents:
        third = root.parent / "lotus"
        shutil.copytree(root, third)
    insert_profile(
        db,
        "qa-cli",
        "QA local",
        "custom_cli",
        "/usr/bin/python3",
        [
            "-c",
            cli.replace("range(28)", "range(34)") if args.three_agents else cli,
            "{prompt}",
        ],
        options={
            "timeoutSeconds": 60,
            "modifiesFiles": False,
            "inputMode": "arg",
            "versionArgs": ["--version"],
        },
    )
    with sqlite3.connect(db) as c:
        c.execute(
            """insert into projects (id,name,root_path,engine_id,agent_profile_id,model_id,
          selected_skills_json,archived,template_id,created_at,updated_at,last_opened_at)
          select 'cap','E2E-CapCraft',?,engine_id,agent_profile_id,model_id,'[]',0,
          template_id,created_at,updated_at,'2026-01-01' from projects""",
            (str(other),),
        )
        if args.three_agents:
            c.execute(
                """insert into projects (id,name,root_path,engine_id,agent_profile_id,model_id,
              selected_skills_json,archived,template_id,created_at,updated_at,last_opened_at)
              select 'lotus','E2E-Lotus',?,engine_id,agent_profile_id,model_id,'[]',0,
              template_id,created_at,updated_at,'2025-01-01' from projects where id='cap'""",
                (str(third),),
            )
        if args.mixed_engines:
            (other / "index.html").unlink()
            (other / "compositions").mkdir()
            (
                other / "compositions/main.tsx"
            ).write_text("""import {AbsoluteFill,Composition,registerRoot,useCurrentFrame} from "raea";
function Scene(){
  const f = useCurrentFrame();
  return <AbsoluteFill style={{background:"#19191f",color:"#f4f3ee",alignItems:"center",justifyContent:"center",fontSize:46}}>
    <div style={{position:"absolute",left:0,top:0,height:360,width:640*(f+1)/180,background:"#454052"}}/><span style={{position:"relative"}}>CapCraft</span>
  </AbsoluteFill>;
}
registerRoot(() => <Composition id="main" width={640} height={360} fps={30} durationInFrames={180} component={Scene}/>);
""")
            c.execute(
                "update projects set engine_id='raea',template_id='blank-raea' where id='cap'"
            )
        c.execute("update projects set agent_profile_id='qa-cli',model_id=null")
        c.execute(
            "insert or replace into app_preferences values ('productionConcurrency',?,datetime('now'))",
            (
                json.dumps(
                    {"projects": 3, "agents": 3}
                    if args.three_agents
                    else {"renders": 2 if args.mixed_engines else 1}
                ),
            ),
        )
    return db, {"pkg-fixture": root, "cap": other}


def exercise(app, db, roots):
    sampler = Sampler(app)
    start = time.monotonic()

    def sample(label):
        if app.proc.poll() is not None:
            raise RuntimeError(f"Desktop exited before {label}, exit={app.proc.returncode}")
        row = sampler.snapshot(label)
        row["elapsed"] = round(time.monotonic() - start, 2)
        row["queued"] = app.db_query(
            "select count(*) from render_jobs where status='queued'"
        )[0][0]
        with (out / "samples.jsonl").open("a") as f:
            print(json.dumps(row), file=f)

    def ask(name):
        app.click(400, 710)
        app.key("a", "Control_L")
        app.paste("Reply with only the project name " + name, pause=1.2)
        time.sleep(0.6)
        app.key("Return", "Control_L")
        time.sleep(1.4)

    def latest():
        return app.db_query("""select s.project_id,m.status,m.content from messages m
          join sessions s on s.id=m.session_id where m.role='assistant' order by m.rowid desc limit 2""")

    def select(name):
        # Recents can reorder while the first project streams. Confirm that
        # the requested project actually opened before typing into its chat.
        opened = "select name, last_opened_at from projects order by last_opened_at desc limit 1"
        previous = app.db_query(opened)[0]
        for _ in range(4):
            words = app.ocr(psm=11)
            found = [
                w
                for w in words
                if w.left < 120
                and 255 < w.top < 510
                and name in w.text.lower()
                and "project" not in w.text.lower()
            ]
            if found:
                word = found[0]
                print(f"select({name}) clicking ({word.cx}, {word.cy}) word={word.text!r}", flush=True)
                app.click(word.cx, word.cy, pause=0.6)
                try:
                    app.wait_db(
                        opened,
                        lambda rows: rows[0] != previous and name in rows[0][0].lower(),
                        timeout=8,
                    )
                except TimeoutError:
                    continue
                return
        raise RuntimeError(f"Project switch to {name} was not confirmed, latest project: {app.db_query(opened)}")

    def launch():
        import numpy as np
        from PIL import Image, ImageOps

        probe = out / "_launch_probe.png"
        crop_path = out / "_launch_crop.png"
        try:
            def find_render_btn():
                app.screenshot(probe)
                with Image.open(probe) as im:
                    px = np.asarray(im.convert("RGB"), dtype=np.int16)[72:160, 620:1150]
                yy, xx = np.where(np.max(np.abs(px - [213, 246, 138]), axis=2) < 40)
                if len(xx) > 100:
                    return (
                        620 + int(xx.min()),
                        620 + int(xx.max()),
                        72 + int(yy.min()),
                        72 + int(yy.max()),
                    )
                return None

            btn = find_render_btn()
            if btn is None:
                print("WARN: dismissing modal before launch", flush=True)
                app.key("Escape", pause=0.45)
                btn = find_render_btn()
            if btn is None:
                rx0, rx1, ry0, ry1 = 826, 934, 114, 139
            else:
                rx0, rx1, ry0, ry1 = btn
            cy = (ry0 + ry1) // 2
            print(f"launch() render btn=({rx0},{ry0})..({rx1},{ry1}) quality_click=({rx0 - 55},{cy})", flush=True)
            app.click(rx0 - 55, cy, pause=0.45)

            clicked_final = False
            dx0, dy0, dx1, dy1 = max(0, rx0 - 150), ry1, rx0 + 25, ry1 + 120
            app.screenshot(probe)
            with Image.open(probe) as im:
                crop = im.crop((dx0, dy0, dx1, dy1)).convert("L")
                inv = ImageOps.invert(crop)
                big = inv.resize(
                    (inv.width * 2, inv.height * 2),
                    Image.Resampling.BICUBIC,
                )
                big.save(crop_path)
            tsv = subprocess.check_output(
                ["tesseract", str(crop_path), "stdout", "--psm", "11", "tsv"],
                stderr=subprocess.DEVNULL,
                text=True,
            )
            for line in tsv.splitlines()[1:]:
                cols = line.split("\t")
                if len(cols) < 12 or "final" not in cols[11].lower():
                    continue
                try:
                    conf = float(cols[10])
                except ValueError:
                    continue
                if conf >= 25:
                    fx = dx0 + (int(cols[6]) + int(cols[8]) // 2) // 2
                    fy = dy0 + (int(cols[7]) + int(cols[9]) // 2) // 2
                    print(f"launch() clicking Final OCR={cols[11]!r} at ({fx},{fy})", flush=True)
                    app.click(fx, fy, pause=0.35)
                    clicked_final = True
                    break
            if not clicked_final:
                print("launch() Final OCR miss; falling back to End+Return", flush=True)
                app.key("End")
                app.key("Return")
                time.sleep(0.35)
            lx = (rx0 + rx1) // 2
            print(f"launch() clicking Export Final at ({lx},{cy})", flush=True)
            app.click(lx, cy, pause=0.8)
        finally:
            probe.unlink(missing_ok=True)
            crop_path.unlink(missing_ok=True)

    def click_stop():
        import numpy as np
        from PIL import Image

        probe = out / "_stop_probe.png"
        app.screenshot(probe)
        try:
            with Image.open(probe) as im:
                px = np.asarray(im.convert("RGB"), dtype=np.int16)[810:875, 480:625]
            yy, xx = np.where(np.max(np.abs(px - [247, 175, 211]), axis=2) < 28)
            if len(xx) > 100:
                sx, sy = 480 + int(np.median(xx)), 810 + int(np.median(yy))
                print(f"click_stop() color click ({sx},{sy})", flush=True)
                app.click(sx, sy, pause=0.7)
                return
        finally:
            probe.unlink(missing_ok=True)
        words = app.ocr(psm=11)
        found = [
            w
            for w in words
            if w.left > 460 and w.top > 790 and "stop" in w.text.lower()
        ]
        if found:
            print(f"click_stop() ocr click ({found[0].cx},{found[0].cy})", flush=True)
            app.click(found[0].cx, found[0].cy, pause=0.7)
        else:
            print("click_stop() fallback click (565,844)", flush=True)
            app.click(565, 844, pause=0.7)

    def exports(after):
        return app.db_query("""select project_id,status,output_path from render_jobs
              where rowid > ? and quality='final' order by rowid""", (after,))

    def launch_for(project_id):
        after = app.db_query("select coalesce(max(rowid),0) from render_jobs")[0][0]
        sql = "select project_id,quality,status from render_jobs where rowid > ? order by rowid"
        for _ in range(2):
            launch()
            # A miss must not masquerade as a previous cycle's successful export.
            try:
                rows = app.wait_db(sql, lambda rows: rows, params=(after,), timeout=6)
            except TimeoutError:
                rows = app.db_query(sql, (after,))
                if not rows:
                    app.key("Escape", pause=0.4)
                    continue
            assert len(rows) == 1 and rows[0][:2] == (project_id, "final"), rows
            return
        raise RuntimeError("No new render job for " + project_id)

    sample("baseline")
    with sqlite3.connect(db) as lock:
        lock.execute("BEGIN IMMEDIATE")
        app.click(85, 349, pause=6)
        app.screenshot(out / "locked.png")
    app.wait_db(
        "select last_opened_at from projects where id='cap'",
        lambda r: r[0][0] != "2026-01-01",
        timeout=5,
    )
    select("aeri")
    cycle = 0
    while time.monotonic() - start < args.seconds or cycle == 0:
        ask("Aeri")
        sample("single")
        select("capcraft")
        ask("CapCraft")
        sample("pair")
        rows = latest()
        assert {(p, s) for p, s, _ in rows} == {
            ("cap", "running"),
            ("pkg-fixture", "running"),
        }, rows
        if not cycle:
            app.screenshot(out / "both.png")
        if args.three_agents:
            select("lotus")
            ask("Lotus")
            sample("triple")
            sql = """select s.project_id,m.status,m.content from messages m
              join sessions s on s.id=m.session_id where m.role='assistant'"""
            assert {p for p, status, _ in app.db_query(sql) if status == "running"} == {
                "cap",
                "pkg-fixture",
                "lotus",
            }
            app.screenshot(out / "three.png")
            app.wait_db(
                sql,
                lambda rows: all(status == "completed" for _, status, _ in rows),
                timeout=42,
            )
            for project, _, content in app.db_query(sql):
                assert str(roots.get(project, roots["cap"].parent / "lotus")) in content
            assert app.db_query("pragma integrity_check") == [("ok",)]
            sample("recovery")
            return
        select("aeri")
        if cycle % 3 == 0:
            click_stop()
        for _ in range(45):
            rows = latest()
            if all(s != "running" for _, s, _ in rows):
                break
            time.sleep(1)
        for p, s, text in rows:
            expected = (
                "cancelled" if p == "pkg-fixture" and cycle % 3 == 0 else "completed"
            )
            assert s == expected and (s == "cancelled" or str(roots[p]) in text), rows
        sample("agents-ended")
        if not cycle:
            app.screenshot(out / "cancel.png")
        if cycle % 3 == 0 and not args.agents_only:
            after = app.db_query("select coalesce(max(rowid),0) from render_jobs")[0][0]
            launch_for("pkg-fixture")
            select("capcraft")
            launch_for("cap")
            sample("exports")
            if not cycle:
                if args.mixed_engines:
                    assert {(p, s) for p, s, _ in exports(after)} == {
                        ("pkg-fixture", "running"),
                        ("cap", "running"),
                    }, exports(after)
                elif args.long_export:
                    assert {(p, s) for p, s, _ in exports(after)} == {
                        ("pkg-fixture", "running"),
                        ("cap", "queued"),
                    }, exports(after)
                app.screenshot(out / "queued.png")
            for tick in range(90):
                jobs = exports(after)
                if len(jobs) == 2 and all(
                    s not in ("running", "queued") for _, s, _ in jobs
                ):
                    break
                if not cycle and tick in (1, 3, 6):
                    app.screenshot(out / f"progress-{tick}.png")
                time.sleep(1)
            assert {p for p, _, _ in jobs} == set(roots), jobs
            for p, s, path in jobs:
                assert s == "completed" and Path(path).is_relative_to(roots[p]), jobs
                subprocess.run(
                    ["ffmpeg", "-v", "error", "-xerror", "-i", path, "-f", "null", "-"],
                    check=True,
                )
            if not cycle:
                app.screenshot(out / "exported.png")
                for p, _, path in jobs:
                    shutil.copyfile(path, out / (p + ".mp4"))
            select("aeri")
        assert app.db_query("pragma integrity_check") == [("ok",)]
        sample("recovery")
        cycle += 1
        print(cycle, round(time.monotonic() - start), flush=True)
    idle_end = time.monotonic() + max(0, args.idle_secs)
    idle_step = 0
    while time.monotonic() < idle_end:
        time.sleep(min(15, max(1, idle_end - time.monotonic())))
        idle_step += 1
        sample(f"idle-{idle_step}")
    sample("idle")
    print(
        "cycles",
        cycle,
        "exports",
        app.db_query("select count(*) from render_jobs where quality='final'"),
    )


with Display(args.display, "1700x1100x24"):
    env = xdg_env(work / "profile")
    env["FRAMEBRIDGE_HYPERFRAMES_CLI"] = str(
        Path.home() / ".config/HyperFrames/agent-cli/bin/hyperframes"
    )
    boot = App([args.binary], env, work / "boot.log")
    boot.start()
    time.sleep(2)
    boot.close_gracefully()
    db, roots = seed(env)
    app = App([args.binary], env, work / "app.log")
    app.start()
    try:
        app.resize(1440, 900)
        time.sleep(5)
        exercise(app, db, roots)
    except Exception:
        app.screenshot(out / "failure.png")
        raise
    finally:
        exit_status = app.close_gracefully()
    if exit_status:
        raise RuntimeError(f"Desktop exit {exit_status}")
