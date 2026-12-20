#!/usr/bin/env python3
"""Probe: closing the window during an active agent run must exit cleanly and leave no child."""
from __future__ import annotations

import json
import pathlib
import sqlite3
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from fb_native import App, Display  # noqa: E402
from e2e_common import (  # noqa: E402
    ROOT, app_env, process_tree, seed_fixture_project, seed_profile,
)

ART = ROOT / "test-artifacts/v1.1.0/agents"
APPIMAGE = ROOT / "dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage"
WORK = pathlib.Path("/tmp/fb110/shutdown-probe")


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
    args = ["-c", "import sys,time; prompt=sys.argv[1]; print('Close probe agent: '+prompt,flush=True); time.sleep(30)", "{prompt}"]
    now = "2026-12-20T00:00:00Z"
    with sqlite3.connect(db) as c:
        c.execute(
            "INSERT OR REPLACE INTO agent_profiles (id,name,adapter_kind,executable_path,args_json,input_mode,model_arg_flag,env_json,working_dir_override,timeout_secs,endpoint_url,secret_ref,default_model,last_used_model,manual_models_json,is_default,created_at,updated_at,adapter_options_json) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            ("shutdown-cancel", "Shutdown Cancel", "custom_cli", "/usr/bin/python3", json.dumps(args), "arg", None, "{}", None, 55, None, None, None, None, "[]", 0, now, now, json.dumps(options)),
        )
        c.commit()


def matching_children(root_pid: int):
    out = []
    for pid, name in process_tree(root_pid):
        try:
            cmd = pathlib.Path(f"/proc/{pid}/cmdline").read_bytes().replace(b"\0", b" ").decode("utf-8", "replace").strip()
        except OSError:
            cmd = ""
        out.append({"pid": pid, "name": name, "cmd": cmd[:300]})
    return out


def main():
    import shutil
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    report = {"artifact": str(APPIMAGE), "pass": False}
    profile = WORK / "profile"
    with Display(142, screen="1500x1000x24"):
        env = app_env(profile, {"APPIMAGE_EXTRACT_AND_RUN": "1"})
        boot = App([APPIMAGE], env, ART / "shutdown-probe-bootstrap.log")
        boot.start(timeout=60)
        time.sleep(1.3)
        boot.close_gracefully()
        seed_profile(env, opencode=True)
        seed_cancel_profile(env)
        seed_fixture_project(env, "Shutdown Probe")
        with sqlite3.connect(pathlib.Path(env["XDG_DATA_HOME"]) / "framebridge-rust-studio/framebridge.db") as c:
            c.execute("UPDATE projects SET agent_profile_id='shutdown-cancel' WHERE id='pkg-fixture'")
            c.commit()
        app = App([APPIMAGE], env, ART / "shutdown-probe-app.log")
        try:
            app.start(timeout=60)
            time.sleep(5)
            app.click(410, 738)
            app.paste("hold-open")
            app.key("Return", "Control_L")
            deadline = time.monotonic() + 20
            while time.monotonic() < deadline:
                rows = app.db_query(
                    "SELECT status FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id='pkg-fixture' AND m.role='assistant' ORDER BY m.rowid DESC LIMIT 1"
                )
                if rows and rows[0][0] == "running":
                    break
                time.sleep(0.3)
            time.sleep(1.2)
            before = matching_children(app.proc.pid)
            report["before_close"] = {
                "app_pid": app.proc.pid,
                "message_status": app.db_query(
                    "SELECT status FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id='pkg-fixture' AND m.role='assistant' ORDER BY m.rowid DESC LIMIT 1"
                ),
                "children": before,
                "agent_child_active": any("hold-open" in item["cmd"] for item in before),
            }
            app.screenshot(ART / "shutdown-probe-before-close.png")
            started = time.monotonic()
            report["exit_status"] = app.close_gracefully(timeout=15)
            report["close_seconds"] = round(time.monotonic() - started, 2)
            time.sleep(1.0)
            report["app_alive_after_close"] = pathlib.Path(f"/proc/{app.proc.pid}").exists()
            alive = []
            for item in before:
                if pathlib.Path(f"/proc/{item['pid']}").exists():
                    alive.append(item)
            leftovers = []
            for path in pathlib.Path("/proc").glob("[0-9]*/cmdline"):
                try:
                    cmd = path.read_bytes().replace(b"\0", b" ").decode("utf-8", "replace")
                except OSError:
                    continue
                if "hold-open" in cmd and "python" in cmd and path.parent.name != str(pathlib.Path(__name__).parent):
                    leftovers.append({"pid": int(path.parent.name), "cmd": cmd[:300]})
            report["alive_tracked_pids_after_close"] = alive
            report["hold_open_processes_after_close"] = leftovers
            report["pass"] = bool(
                report.get("exit_status") == 0
                and not report["app_alive_after_close"]
                and report["before_close"]["agent_child_active"]
                and not alive
                and not leftovers
            )
        except Exception as error:
            report["error"] = f"{type(error).__name__}: {error}"
            try:
                app.screenshot(ART / "shutdown-probe-error.png")
            except Exception:
                pass
            report["exit_status"] = app.close_gracefully()
    (ART / "shutdown-probe-report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False))
    print(json.dumps(report, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
