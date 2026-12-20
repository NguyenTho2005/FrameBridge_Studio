#!/usr/bin/env python3
"""Repeated-interaction long-session soak on the packaged 1.1.0 AppImage."""
from __future__ import annotations

import json
import pathlib
import shutil
import sqlite3
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from fb_native import App, Display  # noqa: E402
from e2e_common import (  # noqa: E402
    ROOT, MODEL_FREE, app_env, seed_profile, seed_fixture_project, process_tree,
)

ART = ROOT / "test-artifacts/v1.1.0/performance"
WORK = pathlib.Path("/tmp/fb110/soak")
APPIMAGE = ROOT / "dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage"
DURATION = int(sys.argv[1]) if len(sys.argv) > 1 else 900
NOW = "2026-12-20T00:00:00Z"


def seed_cancel_profile(env: dict):
    data = pathlib.Path(env["XDG_DATA_HOME"]) / "framebridge-rust-studio"
    db = data / "framebridge.db"
    options = {
        "versionArgs": ["--version"], "authArgs": [], "modelsArgs": [],
        "modelsPath": None, "completionPath": None, "sessionArg": None,
        "modelArg": None, "workingDirectory": None, "inputMode": "arg",
        "output": None, "timeoutSeconds": 55, "environment": {},
        "compatibleSkills": [], "terminalArgs": [], "modifiesFiles": False,
        "response": None, "rpc": None,
    }
    args = ["-c", "import sys,time; prompt=sys.argv[1]; print('Soak cancel agent: '+prompt,flush=True); time.sleep(30 if prompt=='hold-open' else 0)", "{prompt}"]
    with sqlite3.connect(db) as c:
        c.execute(
            "INSERT OR REPLACE INTO agent_profiles (id,name,adapter_kind,executable_path,args_json,input_mode,model_arg_flag,env_json,working_dir_override,timeout_secs,endpoint_url,secret_ref,default_model,last_used_model,manual_models_json,is_default,created_at,updated_at,adapter_options_json) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            ("soak-cancel", "Soak Cancel", "custom_cli", "/usr/bin/python3", json.dumps(args), "arg", None, "{}", None, 55, None, None, None, None, "[]", 0, NOW, NOW, json.dumps(options)),
        )
        c.commit()


def select_agent_profile(app: App, query: str):
    app.click(520, 792)
    time.sleep(0.5)
    app.type_text(query)
    time.sleep(0.4)
    app.key("Return")
    time.sleep(0.5)


def seed_second_project(app: App, env: dict):
    # Duplicate the fixture project row with a second directory + MP4.
    data = pathlib.Path(env["XDG_DATA_HOME"]) / "framebridge-rust-studio"
    src = data / "projects/package-fixture"
    dst = data / "projects/soak-second"
    shutil.copytree(src, dst, dirs_exist_ok=True)
    mp4 = dst / "out/draft_fixture.mp4"
    with sqlite3.connect(data / "framebridge.db") as c:
        c.execute(
            "INSERT OR REPLACE INTO projects (id,name,root_path,engine_id,agent_profile_id,model_id,selected_skills_json,archived,template_id,created_at,updated_at,last_opened_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
            ("soak-second", "Soak Second Project", str(dst), "hyperframes", "prof-opencode", MODEL_FREE, "[]", 0, "blank-hyperframes", NOW, NOW, NOW),
        )
        c.execute(
            "INSERT OR REPLACE INTO render_jobs (id,project_id,engine_id,quality,entry_file,output_path,status,error,started_at,finished_at) VALUES (?,?,?,?,?,?,?,?,?,?)",
            ("soak-render-2", "soak-second", "hyperframes", "draft", str(dst / "index.html"), str(mp4), "completed", None, NOW, NOW),
        )
        c.commit()


def memory_snapshot(app: App):
    rows = []
    for pid, name in process_tree(app.proc.pid):
        try:
            text = pathlib.Path(f"/proc/{pid}/smaps_rollup").read_text()
            vals = {}
            for line in text.splitlines():
                if line.startswith("Pss:"):
                    vals["pss_kib"] = int(line.split()[1])
                elif line.startswith("Rss:"):
                    vals["rss_kib"] = int(line.split()[1])
            rows.append({"pid": pid, "name": name, **vals})
        except OSError:
            pass
    webkit_web = sum(r.get("pss_kib", 0) for r in rows if "WebKitWeb" in r["name"])
    webkit_net = sum(r.get("pss_kib", 0) for r in rows if "WebKitNetwork" in r["name"])
    backend = sum(r.get("pss_kib", 0) for r in rows if r["name"].startswith("framebridge-rus"))
    shells = [r["name"] for r in rows if r["name"] in ("bash", "sh", "zsh")]
    other = sum(r.get("pss_kib", 0) for r in rows) - webkit_web - webkit_net - backend
    return {
        "time": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "total_pss_kib": sum(r.get("pss_kib", 0) for r in rows),
        "total_rss_kib": sum(r.get("rss_kib", 0) for r in rows),
        "backend_pss_kib": backend,
        "webkit_web_pss_kib": webkit_web,
        "webkit_network_pss_kib": webkit_net,
        "other_pss_kib": other,
        "process_count": len(rows),
        "shells": shells,
        "processes": rows,
    }


def main():
    ART.mkdir(parents=True, exist_ok=True)
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    report = {"duration_target_seconds": DURATION, "samples": [], "actions": {}, "pass": False}
    profile = WORK / "profile"
    with Display(138, screen="1500x1000x24"):
        env = app_env(profile, {"APPIMAGE_EXTRACT_AND_RUN": "1"})
        boot = App([APPIMAGE], env, ART / "soak-bootstrap.log")
        boot.start(timeout=60)
        time.sleep(1.3)
        boot.close_gracefully()
        seed_profile(env, opencode=True)
        seed_cancel_profile(env)
        seed_fixture_project(env, "Soak Fixture")
        seed_second_project(None, env)
        app = App([APPIMAGE], env, ART / "soak-app.log")
        actions = {"project_switch": 0, "play_pause": 0, "seek": 0, "model_dropdown": 0,
                   "terminal_toggle": 0, "theme_switch": 0, "media_select": 0, "agent_switch": 0,
                   "agent_cancel": 0}
        cancel_failures = []
        started = time.monotonic()
        try:
            app.start(timeout=60)
            time.sleep(5)
            report["mapped_ms"] = app.mapped_ms
            first = memory_snapshot(app)
            report["samples"].append({"cycle": 0, "elapsed_s": 0, **first})
            cycle = 0
            next_sample = 30
            terminal_open = False
            while time.monotonic() - started < DURATION:
                cycle += 1
                # Switch projects in the sidebar (2 projects: first row ~256, second ~343).
                app.click(90, 256); time.sleep(0.5)
                app.click(90, 343); time.sleep(0.5)
                app.click(90, 256); time.sleep(0.5)
                actions["project_switch"] += 2
                # Play / pause and timeline seek.
                app.click(697, 607); time.sleep(0.8)
                app.click(697, 607); time.sleep(0.3)
                actions["play_pause"] += 1
                app.click(953, 725); time.sleep(0.4)
                actions["seek"] += 1
                # Open/close model dropdown.
                app.click(420, 820); time.sleep(0.35)
                app.key("Escape"); time.sleep(0.2)
                actions["model_dropdown"] += 1
                # Select a media item in the list.
                app.click(1250, 264); time.sleep(0.35)
                actions["media_select"] += 1
                # Toggle terminal (every cycle) and verify single shell.
                app.key("grave", "Control_L"); time.sleep(0.6)
                terminal_open = not terminal_open
                app.key("grave", "Control_L"); time.sleep(0.4)
                terminal_open = not terminal_open
                actions["terminal_toggle"] += 1
                # Cycle theme.
                app.click(1135, 22); time.sleep(0.25)
                actions["theme_switch"] += 1
                # Agent profile switch every 4 cycles; cancellation every 8 cycles.
                if cycle % 8 == 0:
                    select_agent_profile(app, "Soak Cancel")
                    actions["agent_switch"] += 1
                    before = app.db_query(
                        "SELECT COUNT(*) FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id='pkg-fixture' AND m.role='assistant'"
                    )[0][0]
                    app.click(410, 738)
                    app.paste("hold-open")
                    app.key("Return", "Control_L")
                    app.wait_db(
                        "SELECT COUNT(*) FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id='pkg-fixture' AND m.role='assistant'",
                        lambda rows: rows[0][0] > before, params=(), timeout=15,
                    )
                    time.sleep(0.7)
                    app.click(565, 855)
                    time.sleep(1.0)
                    status = app.db_query(
                        "SELECT status FROM messages m JOIN sessions s ON s.id=m.session_id "
                        "WHERE s.project_id='pkg-fixture' AND m.role='assistant' ORDER BY m.rowid DESC LIMIT 1"
                    )[0][0]
                    leftovers = []
                    for pid, name in process_tree(app.proc.pid):
                        try:
                            cmd = pathlib.Path(f"/proc/{pid}/cmdline").read_bytes().replace(b"\0", b" ").decode("utf-8", "replace")
                        except OSError:
                            continue
                        if "hold-open" in cmd and pid != app.proc.pid:
                            leftovers.append({"pid": pid, "name": name})
                    if status not in ("cancelled", "interrupted") or leftovers:
                        cancel_failures.append({"cycle": cycle, "status": status, "leftovers": leftovers})
                    actions["agent_cancel"] += 1
                    select_agent_profile(app, "OpenCode")
                    actions["agent_switch"] += 1
                elif cycle % 4 == 0:
                    select_agent_profile(app, "OpenCode")
                    actions["agent_switch"] += 1
                elapsed = time.monotonic() - started
                if elapsed >= next_sample or cycle == 1:
                    snap = memory_snapshot(app)
                    report["samples"].append({"cycle": cycle, "elapsed_s": round(elapsed, 1), **snap})
                    print(json.dumps({k: snap[k] for k in ("total_pss_kib", "backend_pss_kib", "webkit_web_pss_kib", "process_count", "shells")}) + f" t={elapsed:.0f}s cycle={cycle}", flush=True)
                    next_sample = elapsed + 30
                time.sleep(1.0)
            report["actions"] = actions
            report["cancel_failures"] = cancel_failures
            report["cycles"] = cycle
            report["elapsed_seconds"] = round(time.monotonic() - started, 1)
            final = memory_snapshot(app)
            report["final"] = final
            report["exit_status"] = app.close_gracefully()
            time.sleep(1)
            report["app_alive_after_close"] = pathlib.Path(f"/proc/{app.proc.pid}").exists()
            # Leak/process assessment.
            samples = report["samples"]
            first_pss = samples[0]["total_pss_kib"]
            last_pss = samples[-1]["total_pss_kib"]
            peak_pss = max(s["total_pss_kib"] for s in samples)
            report["memory_summary_mib"] = {
                "start": round(first_pss / 1024, 1),
                "end": round(last_pss / 1024, 1),
                "peak": round(peak_pss / 1024, 1),
                "delta": round((last_pss - first_pss) / 1024, 1),
            }
            report["pass"] = bool(
                report["exit_status"] == 0
                and not report["app_alive_after_close"]
                and all(s["process_count"] <= 5 for s in samples)
                and all(len(s["shells"]) <= 1 for s in samples)
                and not cancel_failures
            )
        except Exception as error:
            report["error"] = f"{type(error).__name__}: {error}"
            try:
                app.screenshot(ART / "soak-error.png")
            except Exception:
                pass
            report["samples"].append({"cycle": cycle if "cycle" in locals() else 0, **memory_snapshot(app)})
            report["exit_status"] = app.close_gracefully()
    (ART / "soak-report.json").write_text(json.dumps(report, indent=2))
    print(json.dumps({k: v for k, v in report.items() if k not in ("samples", "final")}, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
