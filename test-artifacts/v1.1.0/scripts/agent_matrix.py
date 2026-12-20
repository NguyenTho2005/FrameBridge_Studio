#!/usr/bin/env python3
"""Agent compatibility matrix on the packaged 1.1.0 AppImage."""
from __future__ import annotations

import json
import pathlib
import shutil
import socket
import subprocess
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from fb_native import App, Display  # noqa: E402
from e2e_common import (  # noqa: E402
    ROOT, MODEL_FREE, app_env, seed_profile, seed_fixture_project, send_prompt, process_tree,
)

ART = ROOT / "test-artifacts/v1.1.0/agents"
WORK = pathlib.Path("/tmp/fb110/agent-matrix")
APPIMAGE = ROOT / "dist-packages/framebridge-rust-studio_1.1.0_amd64.AppImage"
NOW = "2026-12-20T00:00:00Z"

RPC_SCRIPT = r'''
import json, sys
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        req = json.loads(line)
    except Exception:
        continue
    method = req.get("method")
    rid = req.get("id")
    if method == "models":
        print(json.dumps({"jsonrpc": "2.0", "id": rid, "result": [{"id": "qa-local-rpc-model", "name": "QA Local RPC"}]}), flush=True)
    elif method == "reply":
        prompt = (req.get("params") or {}).get("prompt", "")
        print(json.dumps({"jsonrpc": "2.0", "method": "update", "params": {"delta": "RPC streamed reply: " + prompt}}), flush=True)
        print(json.dumps({"jsonrpc": "2.0", "id": rid, "result": {}}), flush=True)
        print(json.dumps({"jsonrpc": "2.0", "method": "update", "params": {"done": True}}), flush=True)
'''

HTTP_SERVER = r'''
import json, sys
from http.server import BaseHTTPRequestHandler, HTTPServer
class H(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass
    def _json(self, code, obj):
        data = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
    def do_GET(self):
        if self.path.endswith("/models"):
            self._json(200, {"data": [{"id": "qa-local-http-model", "name": "QA Local HTTP"}]})
        else:
            self._json(404, {"error": "not found"})
    def do_POST(self):
        n = int(self.headers.get("Content-Length", "0"))
        body = json.loads(self.rfile.read(n) or b"{}")
        auth = self.headers.get("Authorization", "")
        auth_scheme = auth.split(" ", 1)[0] if auth else "none"
        print("POST", self.path, "auth_scheme=" + auth_scheme, "auth_present=" + str(bool(auth)), "stream=" + str(body.get("stream")), "model=" + str(body.get("model")), flush=True)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        chunks = ["HTTP adapter streamed: ", body.get("messages", [{}])[-1].get("content", "")]
        for chunk in chunks:
            payload = {"choices": [{"delta": {"content": chunk}}]}
            self.wfile.write(("data: " + json.dumps(payload) + "\n\n").encode())
            self.wfile.flush()
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()
server = HTTPServer(("127.0.0.1", int(sys.argv[1])), H)
print("READY", flush=True)
server.serve_forever()
'''


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def insert_profile(db, pid, name, kind, executable, args, input_mode="arg", model_flag=None,
                   default_model=None, timeout=75, endpoint=None, secret_ref=None,
                   options=None, is_default=0):
    import sqlite3
    with sqlite3.connect(db) as c:
        c.execute(
            "INSERT OR REPLACE INTO agent_profiles (id,name,adapter_kind,executable_path,args_json,input_mode,model_arg_flag,env_json,working_dir_override,timeout_secs,endpoint_url,secret_ref,default_model,last_used_model,manual_models_json,is_default,created_at,updated_at,adapter_options_json) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            (
                pid, name, kind, executable, json.dumps(args), input_mode, model_flag, "{}", None,
                timeout, endpoint, secret_ref, default_model, default_model, "[]", is_default, NOW, NOW,
                json.dumps(options) if options is not None else None,
            ),
        )
        c.commit()


def select_agent_profile(app: App, query: str, snap: pathlib.Path | None = None):
    app.click(520, 792)
    time.sleep(0.8)
    if snap:
        app.screenshot(snap)
    app.type_text(query)
    time.sleep(0.7)
    app.key("Return")
    time.sleep(0.8)


def main():
    out = ART / "matrix"
    out.mkdir(parents=True, exist_ok=True)
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    rpc_script = WORK / "rpc_agent.py"
    rpc_script.write_text(RPC_SCRIPT)
    http_script = WORK / "http_agent.py"
    http_script.write_text(HTTP_SERVER)
    port = free_port()
    http_log = (out / "http-server.log").open("w")
    http_proc = subprocess.Popen(
        [sys.executable, str(http_script), str(port)],
        stdout=http_log, stderr=subprocess.STDOUT, text=True,
    )
    for _ in range(50):
        if "READY" in (out / "http-server.log").read_text():
            break
        time.sleep(0.1)

    report = {"artifact": str(APPIMAGE), "profiles": {}, "pass": False}
    profile = WORK / "profile"
    try:
        with Display(135, screen="1500x1000x24"):
            env = app_env(profile, {"APPIMAGE_EXTRACT_AND_RUN": "1"})
            boot = App([APPIMAGE], env, out / "bootstrap.log")
            boot.start(timeout=60)
            time.sleep(1.3)
            boot.close_gracefully()
            db = seed_profile(
                env, opencode=True,
                secrets={"qa-http-secret": "sk-qa-local-test-secret"},
            )
            seed_fixture_project(env, "Agent Matrix Fixture")
            insert_profile(db, "qa-codex", "QA Codex", "codex", "/home/tho/.nvm/versions/node/v24.20.0/bin/codex", [], model_flag="-m")
            insert_profile(db, "qa-agy", "QA Antigravity", "agy", "/home/tho/.local/bin/agy", [], model_flag="--model")
            insert_profile(db, "qa-gemini", "QA Gemini", "gemini", "/home/tho/.local/bin/gemini", [], model_flag="-m")
            insert_profile(db, "qa-claude", "QA Claude", "claude", "/home/tho/.local/bin/claude", [], model_flag="--model")
            insert_profile(db, "qa-xkiro", "QA xKiro", "xkiro", "/home/tho/.xkcode/bin/xkcode", [], model_flag=None)
            insert_profile(
                db, "qa-custom-cli", "QA Custom CLI", "custom_cli", "/usr/bin/python3",
                ["-c", "import sys,time; prompt=sys.argv[1]; print('Custom CLI heard: '+prompt,flush=True); time.sleep(30 if prompt=='hold-open' else 0)", "{prompt}"],
                options={
                    "versionArgs": ["--version"], "authArgs": [], "modelsArgs": [],
                    "modelsPath": None, "completionPath": None, "sessionArg": None,
                    "modelArg": None, "workingDirectory": None, "inputMode": "arg",
                    "output": None, "timeoutSeconds": 55, "environment": {},
                    "compatibleSkills": [], "terminalArgs": [], "modifiesFiles": False,
                    "response": None, "rpc": None,
                },
                timeout=55,
            )
            insert_profile(
                db, "qa-custom-rpc", "QA Custom RPC", "custom_rpc", "/usr/bin/python3",
                [str(rpc_script)],
                options={
                    "timeoutSeconds": 55, "modifiesFiles": False,
                    "rpc": {"method": "reply", "params": {"prompt": "{prompt}"}, "eventMethod": "update", "modelsMethod": "models"},
                    "response": {"delta": "/delta", "completion": "/done"},
                },
                timeout=55,
            )
            insert_profile(
                db, "qa-custom-http", "QA Custom HTTP", "custom_http", None, [],
                input_mode="sse", default_model="qa-local-http-model",
                endpoint=f"http://127.0.0.1:{port}/v1", secret_ref="qa-http-secret",
                options={"inputMode": "sse", "completionPath": "chat/completions", "modelsPath": "models", "timeoutSeconds": 55, "modifiesFiles": False},
                timeout=55,
            )

            app = App([APPIMAGE], env, out / "app.log")
            try:
                app.start(timeout=60)
                time.sleep(4.5)
                project_id = app.db_query("SELECT id FROM projects WHERE id='pkg-fixture'")[0][0]
                app.screenshot(out / "01-start.png")

                # Built-in agents: one live chat attempt each (respect external quota/auth limits).
                for query, pid, label in [
                    ("QA Codex", "qa-codex", "codex"),
                    ("QA Antigravity", "qa-agy", "agy"),
                    ("QA Gemini", "qa-gemini", "gemini"),
                    ("QA Claude", "qa-claude", "claude"),
                    ("QA xKiro", "qa-xkiro", "xkiro"),
                ]:
                    entry = {}
                    try:
                        select_agent_profile(app, query, out / f"select-{label}.png")
                        sel = app.db_query("SELECT agent_profile_id, model_id FROM projects WHERE id=?", (project_id,))
                        entry["profile_selected"] = sel and sel[0][0] == pid
                        entry["project_model"] = sel[0][1] if sel else None
                        res = send_prompt(app, project_id, "Xin chào, trả lời ngắn gọn.", timeout=90)
                        entry.update({k: res[k] for k in ("status", "content", "changed_files")})
                        entry["content"] = entry["content"][:600]
                        app.screenshot(out / f"chat-{label}.png")
                    except Exception as error:
                        entry["error"] = f"{type(error).__name__}: {error}"
                        try:
                            app.screenshot(out / f"chat-{label}-error.png")
                        except Exception:
                            pass
                    report["profiles"][label] = entry
                    print(label, entry.get("status"), entry.get("error"), entry.get("content", "")[:180], flush=True)

                # Custom CLI: chat, cancellation, recovery, no orphan.
                custom = {}
                try:
                    select_agent_profile(app, "QA Custom CLI", out / "select-custom-cli.png")
                    res = send_prompt(app, project_id, "hello custom cli", timeout=40)
                    custom["chat"] = {k: res[k] for k in ("status", "content")}
                    # Start hold-open then click Stop via coordinates (danger button replaces Send).
                    before = app.db_query(
                        "SELECT COUNT(*) FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id=? AND m.role='assistant'",
                        (project_id,),
                    )[0][0]
                    app.click(380, 855)
                    time.sleep(0.25)
                    app.key("Home")
                    app.key("Return")
                    time.sleep(0.25)
                    app.click(410, 738)
                    app.paste("hold-open")
                    app.key("Return", "Control_L")
                    app.wait_db(
                        "SELECT COUNT(*) FROM messages m JOIN sessions s ON s.id=m.session_id WHERE s.project_id=? AND m.role='assistant'",
                        lambda rows: rows[0][0] > before, params=(project_id,), timeout=15,
                    )
                    time.sleep(1.0)
                    app.click(565, 855)  # Stop button
                    time.sleep(1.5)
                    row = app.db_query(
                        "SELECT status, content FROM messages m JOIN sessions s ON s.id=m.session_id "
                        "WHERE s.project_id=? AND m.role='assistant' ORDER BY m.rowid DESC LIMIT 1",
                        (project_id,),
                    )[0]
                    custom["cancel_status"] = row[0]
                    custom["cancel_content"] = row[1][:200]
                    time.sleep(1.5)
                    leftovers = []
                    for pid, name in process_tree(app.proc.pid):
                        try:
                            cmd = pathlib.Path(f"/proc/{pid}/cmdline").read_bytes().replace(b"\0", b" ").decode("utf-8", "replace")
                        except OSError:
                            continue
                        if "hold-open" in cmd and pid != app.proc.pid:
                            leftovers.append({"pid": pid, "name": name, "cmd": cmd[:160]})
                    custom["orphans"] = leftovers
                    app.screenshot(out / "custom-cli-cancelled.png")
                    rec = send_prompt(app, project_id, "hello after cancel", timeout=40)
                    custom["recovery"] = {k: rec[k] for k in ("status", "content")}
                except Exception as error:
                    custom["error"] = f"{type(error).__name__}: {error}"
                report["profiles"]["custom_cli"] = custom

                # Custom JSON-RPC adapter.
                rpc = {}
                try:
                    select_agent_profile(app, "QA Custom RPC", out / "select-custom-rpc.png")
                    res = send_prompt(app, project_id, "hello rpc", timeout=40)
                    rpc = {k: res[k] for k in ("status", "content", "changed_files")}
                except Exception as error:
                    rpc = {"error": f"{type(error).__name__}: {error}"}
                report["profiles"]["custom_rpc"] = rpc

                # Custom HTTP SSE adapter.
                http = {}
                try:
                    select_agent_profile(app, "QA Custom HTTP", out / "select-custom-http.png")
                    res = send_prompt(app, project_id, "hello http", timeout=40)
                    http = {k: res[k] for k in ("status", "content", "changed_files")}
                    app.screenshot(out / "custom-http-chat.png")
                except Exception as error:
                    http = {"error": f"{type(error).__name__}: {error}"}
                report["profiles"]["custom_http"] = http
                report["http_server_log"] = (out / "http-server.log").read_text()
                report["exit_status"] = app.close_gracefully()
            except Exception as error:
                report["error"] = f"{type(error).__name__}: {error}"
                try:
                    app.screenshot(out / "99-error.png")
                except Exception:
                    pass
                report["exit_status"] = app.close_gracefully()
    finally:
        http_proc.terminate()
        try:
            http_proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            http_proc.kill()
        http_log.close()

    p = report["profiles"]
    report["pass"] = bool(
        p.get("custom_cli", {}).get("chat", {}).get("status") == "completed"
        and "Custom CLI heard" in p.get("custom_cli", {}).get("chat", {}).get("content", "")
        and p.get("custom_cli", {}).get("cancel_status") in ("cancelled", "interrupted")
        and not p.get("custom_cli", {}).get("orphans")
        and p.get("custom_cli", {}).get("recovery", {}).get("status") == "completed"
        and "Custom CLI heard: hello after cancel" in p.get("custom_cli", {}).get("recovery", {}).get("content", "")
        and p.get("custom_rpc", {}).get("status") == "completed"
        and "RPC streamed reply" in p.get("custom_rpc", {}).get("content", "")
        and p.get("custom_http", {}).get("status") == "completed"
        and "HTTP adapter streamed" in p.get("custom_http", {}).get("content", "")
        and report.get("exit_status") == 0
    )
    (ART / "agent-matrix-report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False))
    print(json.dumps(report, indent=2, ensure_ascii=False)[:12000])


if __name__ == "__main__":
    main()
