#!/usr/bin/env python3
"""Live adapter matrix through the native FrameBridge composer (isolated profile)."""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import shutil
import socket
import sqlite3
import subprocess
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "test-artifacts/v1.1.0/scripts"))
from fb_native import App, Display, xdg_env  # noqa: E402
from e2e_common import seed_fixture_project  # noqa: E402
import gi  # noqa: E402
gi.require_version("Gdk", "3.0")
gi.require_version("GdkX11", "3.0")
from gi.repository import Gdk, GdkX11  # noqa: E402

NOW = "2026-12-23T00:00:00Z"
RPC_SCRIPT = r'''
import json, sys
for line in sys.stdin:
    line = line.strip()
    if not line: continue
    try: req = json.loads(line)
    except Exception: continue
    method = req.get("method"); rid = req.get("id")
    if method == "models":
        print(json.dumps({"jsonrpc":"2.0","id":rid,"result":[{"id":"qa-local-rpc-model","name":"QA Local RPC"}]}), flush=True)
    elif method == "reply":
        prompt = (req.get("params") or {}).get("prompt", "")
        print(json.dumps({"jsonrpc":"2.0","method":"update","params":{"delta":"RPC streamed reply: " + prompt}}), flush=True)
        print(json.dumps({"jsonrpc":"2.0","id":rid,"result":{}}), flush=True)
        print(json.dumps({"jsonrpc":"2.0","method":"update","params":{"done":True}}), flush=True)
'''
HTTP_SERVER = r'''
import json, sys
from http.server import BaseHTTPRequestHandler, HTTPServer
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def _json(self, code, obj):
        data = json.dumps(obj).encode()
        self.send_response(code); self.send_header("Content-Type","application/json"); self.send_header("Content-Length",str(len(data))); self.end_headers(); self.wfile.write(data)
    def do_GET(self):
        if self.path.endswith("/models"): self._json(200, {"data":[{"id":"qa-local-http-model","name":"QA Local HTTP"}]})
        else: self._json(404, {"error":"not found"})
    def do_POST(self):
        n = int(self.headers.get("Content-Length","0")); body = json.loads(self.rfile.read(n) or b"{}")
        self.send_response(200); self.send_header("Content-Type","text/event-stream"); self.end_headers()
        for chunk in ("HTTP adapter streamed: ", body.get("messages",[{}])[-1].get("content","")):
            self.wfile.write(("data: " + json.dumps({"choices":[{"delta":{"content":chunk}}]}) + "\n\n").encode()); self.wfile.flush()
        self.wfile.write(b"data: [DONE]\n\n"); self.wfile.flush()
print("READY", flush=True)
HTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
'''


def free_port():
    s = socket.socket(); s.bind(("127.0.0.1", 0)); p = s.getsockname()[1]; s.close(); return p


def insert_profile(db, pid, name, kind, executable, args, input_mode="arg", model_flag=None, default_model=None,
                   timeout=75, endpoint=None, secret_ref=None, options=None):
    with sqlite3.connect(db) as c:
        c.execute(
            "INSERT OR REPLACE INTO agent_profiles (id,name,adapter_kind,executable_path,args_json,input_mode,model_arg_flag,env_json,working_dir_override,timeout_secs,endpoint_url,secret_ref,default_model,last_used_model,manual_models_json,is_default,created_at,updated_at,adapter_options_json) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            (pid, name, kind, executable, json.dumps(args), input_mode, model_flag, "{}", None, timeout, endpoint, secret_ref,
             default_model, default_model, "[]", 0, NOW, NOW, json.dumps(options) if options is not None else None),
        )
        c.commit()


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("binary", type=pathlib.Path)
    ap.add_argument("out", type=pathlib.Path)
    ap.add_argument("--display", type=int, default=202)
    ap.add_argument("--only", default="")
    ap.add_argument("--check-custom-cli-environment", action="store_true")
    ap.add_argument("--check-custom-cli-filesystem", action="store_true")
    args = ap.parse_args()
    if args.check_custom_cli_filesystem:
        args.check_custom_cli_environment = True
    if args.check_custom_cli_environment:
        args.only = "custom_cli"
    cli_environment = {}
    cli_script = "import sys; print('Custom CLI heard: '+sys.argv[1], flush=True)"
    cli_expected = "Custom CLI heard: hello custom cli"
    if args.check_custom_cli_environment:
        cli_script = (
            "import os; print('ambient credential ' + "
            "('inherited' if 'FRAMEBRIDGE_CREDENTIAL_CANARY' in os.environ else 'isolated'), flush=True)"
        )
        cli_script += "; print('explicit mapping ' + ('available' if os.environ.get('FRAMEBRIDGE_EXPLICIT_DEST') == 'test-mapped' else 'missing'), flush=True)"
        cli_expected = "ambient credential isolated\nexplicit mapping available"
        cli_environment = {"FRAMEBRIDGE_EXPLICIT_DEST": "FRAMEBRIDGE_EXPLICIT_SOURCE"}
    binary = args.binary.resolve(strict=True); out = args.out.resolve(); out.mkdir(parents=True, exist_ok=True)
    work = pathlib.Path(f"/tmp/fb-softneo-agents-{os.getpid()}")
    shutil.rmtree(work, ignore_errors=True); work.mkdir(parents=True)
    rpc_script = work / "rpc_agent.py"; rpc_script.write_text(RPC_SCRIPT)
    http_script = work / "http_agent.py"; http_script.write_text(HTTP_SERVER)
    port = free_port()
    http_log = (out / "http-server.log").open("w")
    http_proc = subprocess.Popen([sys.executable, str(http_script), str(port)], stdout=http_log, stderr=subprocess.STDOUT, text=True)
    for _ in range(50):
        if (out / "http-server.log").exists() and "READY" in (out / "http-server.log").read_text():
            break
        time.sleep(0.1)
    profile = work / "profile"
    report = {"binary": str(binary), "profiles": {}, "startedAt": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}
    try:
        with Display(args.display, "1700x1100x24"):
            env = xdg_env(profile, {**os.environ})
            if args.check_custom_cli_environment:
                env["FRAMEBRIDGE_CREDENTIAL_CANARY"] = "synthetic-only"
                env["FRAMEBRIDGE_EXPLICIT_SOURCE"] = "test-mapped"
            if binary.suffix == ".AppImage":
                env.setdefault("APPIMAGE_EXTRACT_AND_RUN", "1")
            boot = App([binary], env, work / "bootstrap.log")
            boot.start(timeout=90); time.sleep(1.2); boot.close_gracefully()
            with sqlite3.connect(str(profile / "data/framebridge-rust-studio/framebridge.db")) as c:
                c.execute("DELETE FROM agent_profiles")
                c.commit()
            db = profile / "data/framebridge-rust-studio/framebridge.db"
            fixture = seed_fixture_project(env, "Agent Matrix Fixture")
            if args.check_custom_cli_filesystem:
                outside = work / "host-canary.txt"
                outside.write_text("synthetic-only")
                root = pathlib.Path(fixture["root"])
                (root / "host-link.txt").symlink_to(outside)
                cli_script += "\n" + f"""from pathlib import Path
outside = Path({str(outside)!r})
cwd = Path.cwd()
assert (cwd / "index.html").is_file()
assert not outside.exists()
assert not (cwd / "host-link.txt").exists()
assert os.environ["HOME"] == "/run/framebridge-home"
assert not Path("/run/user/{os.getuid()}").exists()
try:
    (cwd / "unexpected-write.txt").write_text("must be read-only")
except OSError:
    pass
else:
    raise RuntimeError("Chat workspace was writable")
Path("/tmp/framebridge-sandbox-check").touch()
print("filesystem isolated", flush=True)"""
                cli_expected += "\nfilesystem isolated"
            with sqlite3.connect(str(db)) as c:
                c.execute("DELETE FROM agent_profiles")
                c.commit()
            insert_profile(db, "qa-codex", "QA Codex", "codex", "/home/tho/.nvm/versions/node/v24.20.0/bin/codex", [], model_flag="-m")
            insert_profile(db, "qa-agy", "QA Antigravity", "agy", "/home/tho/.local/bin/agy", [], model_flag="--model", default_model="gemini-4-carbon-low")
            insert_profile(db, "qa-gemini", "QA Gemini", "gemini", "/home/tho/.local/bin/gemini", [], model_flag="-m")
            insert_profile(db, "qa-claude", "QA Claude", "claude", "/home/tho/.local/bin/claude", [], model_flag="--model")
            insert_profile(db, "qa-xkiro", "QA xKiro", "xkiro", "/home/tho/.xkcode/bin/xkcode", [], model_flag=None)
            insert_profile(db, "qa-custom-cli", "QA Custom CLI", "custom_cli", "/usr/bin/python3",
                           ["-c", cli_script, "{prompt}"],
                           options={"versionArgs": ["--version"], "authArgs": [], "modelsArgs": [], "modelsPath": None, "completionPath": None,
                                    "sessionArg": None, "modelArg": None, "workingDirectory": None, "inputMode": "arg", "output": None, "timeoutSeconds": 45,
                                    "environment": cli_environment, "compatibleSkills": [], "terminalArgs": [], "modifiesFiles": False, "response": None, "rpc": None}, timeout=45)
            insert_profile(db, "qa-custom-rpc", "QA Custom RPC", "custom_rpc", "/usr/bin/python3", [str(rpc_script)],
                           options={"timeoutSeconds": 45, "modifiesFiles": False, "rpc": {"method": "reply", "params": {"prompt": "{prompt}"}, "eventMethod": "update", "modelsMethod": "models"}, "response": {"delta": "/delta", "completion": "/done"}}, timeout=45)
            insert_profile(db, "qa-custom-http", "QA Custom HTTP", "custom_http", None, [], input_mode="sse", default_model="qa-local-http-model",
                           endpoint=f"http://127.0.0.1:{port}/v1", secret_ref="qa-http-secret",
                           options={"inputMode": "sse", "completionPath": "chat/completions", "modelsPath": "models", "timeoutSeconds": 45, "modifiesFiles": False}, timeout=45)
            cfg = profile / "config/framebridge-rust-studio"; cfg.mkdir(parents=True, exist_ok=True)
            (cfg / "secrets.json").write_text(json.dumps({"secrets": {"qa-http-secret": "sk-qa-local-test-secret"}})); (cfg / "secrets.json").chmod(0o600)
            app = App([binary], env, work / "app.log")
            try:
                app.start(timeout=90); app.resize(1440, 900); time.sleep(4.5)
                gdk_display = Gdk.Display.open(os.environ["DISPLAY"])
                def fast_shot(path):
                    left, top, width, height = app.origin()
                    win = GdkX11.X11Window.foreign_new_for_display(gdk_display, int(app.wid, 16))
                    pix = Gdk.pixbuf_get_from_window(win, 0, 0, width, height)
                    pix.savev(str(path), "png", [], [])
                app.screenshot = fast_shot
                cases = [
                    ("custom_cli", "QA Custom CLI", "hello custom cli", cli_expected, 40),
                    ("custom_rpc", "QA Custom RPC", "hello rpc", "RPC streamed reply", 40),
                    ("custom_http", "QA Custom HTTP", "hello http", "HTTP adapter streamed", 40),
                    ("codex", "QA Codex", "Reply with the single word FrameBridge and nothing else.", "FrameBridge", 120),
                    ("agy", "QA Antigravity", "Reply with the single word FrameBridge and nothing else.", "FrameBridge", 120),
                    ("xkiro", "QA xKiro", "Reply with the single word FrameBridge and nothing else.", "FrameBridge", 90),
                    ("claude", "QA Claude", "Reply with the single word FrameBridge.", "FrameBridge", 45),
                    ("gemini", "QA Gemini", "Reply with the single word FrameBridge.", "FrameBridge", 45),
                ]
                for key, label, prompt, expected, timeout in cases:
                    if args.only and key not in args.only.split(","):
                        continue
                    entry = {"label": label}
                    try:
                        # fresh session
                        app.click(595, 97, pause=0.4)
                        app.click(511, 775, pause=0.45)
                        time.sleep(0.25)
                        app.paste(label)
                        time.sleep(0.4)
                        app.key("Return")
                        time.sleep(0.7)
                        sel = app.db_query("SELECT agent_profile_id, model_id FROM projects WHERE id='pkg-fixture'")
                        entry["profileSelected"] = sel[0][0] if sel else None
                        before = app.db_query("SELECT COUNT(*) FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id='pkg-fixture' AND m.role='assistant'")[0][0]
                        app.click(400, 710, pause=0.25)
                        app.key("a", "Control_L")
                        app.paste(prompt)
                        time.sleep(0.3)
                        app.key("Return", "Control_L")
                        started = time.time()
                        row = None
                        while time.time() - started < timeout:
                            rows = app.db_query(
                                "SELECT m.status,m.content FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id='pkg-fixture' AND m.role='assistant' ORDER BY m.rowid DESC LIMIT 1")
                            count = app.db_query("SELECT COUNT(*) FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id='pkg-fixture' AND m.role='assistant'")[0][0]
                            if rows and count > before:
                                row = rows[0]
                                if row[0] not in ("running", "connected", "awaiting_permission", "queued", ""):
                                    break
                            time.sleep(0.5)
                        entry["elapsedSeconds"] = round(time.time() - started, 2)
                        entry["status"] = row[0] if row else "NO_MESSAGE"
                        entry["content"] = (row[1] if row else "")[-1000:]
                        ok = bool(row and row[0] == "completed" and expected.lower() in (row[1] or "").lower())
                        entry["result"] = "PASS" if ok else ("BLOCKED" if row and row[0] in ("failed", "cancelled", "interrupted") and any(k in (row[1] or "").lower() for k in ("quota", "not logged in", "login", "auth", "paid", "trust", "credential", "429")) else "FAIL")
                        app.screenshot(out / f"{key}.png")
                    except Exception as exc:
                        entry["error"] = f"{type(exc).__name__}: {exc}"
                        entry["result"] = "FAIL"
                    report["profiles"][key] = entry
                    print(key, entry.get("result"), entry.get("status"), (entry.get("content") or entry.get("error") or "")[:160].replace("\n", " "), flush=True)
                report["exitStatus"] = app.close_gracefully()
            except Exception as exc:
                report["fatalError"] = f"{type(exc).__name__}: {exc}"
                try:
                    report["exitStatus"] = app.close_gracefully()
                except Exception:
                    app.proc.terminate()
    finally:
        http_proc.terminate()
        try:
            http_proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            http_proc.kill()
        http_log.close()
    report["finishedAt"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    (out / "agents.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    print(json.dumps({k: v.get("result") for k, v in report["profiles"].items()}, indent=2))
    if args.check_custom_cli_environment:
        return 0 if report["profiles"].get("custom_cli", {}).get("result") == "PASS" else 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
