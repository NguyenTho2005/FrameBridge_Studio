//! Unified Agent Client Protocol (ACP) v1 stdio JSON-RPC 2.0 adapter.
//! Connects Antigravity (`agy acp`), OpenCode (`opencode acp`), Gemini CLI (`gemini --acp`),
//! xKCode (`xkcode acp`), and custom ACP manifests (`custom_acp`) to FrameBridge's
//! per-run loopback Streamable-HTTP MCP Tool Broker without modifying user global configs
//! or disabling agent sandboxes.
use super::{
    resolve_profile_bin, sanitize_env_overrides, AgentInvocationRequest, BuiltCliCommand,
    ParsedAgentLine,
};
use crate::{
    agents::{broker_mcp_http::BrokerMcpHttpServer, runner::AgentRunManager},
    error::{AppError, AppResult},
};
use serde_json::{json, Value};
use std::process::Stdio;
use tokio::{
    io::{AsyncWriteExt, BufReader},
    process::Command,
    sync::{mpsc, watch},
};

fn build_acp_command(request: &AgentInvocationRequest) -> AppResult<BuiltCliCommand> {
    let kind = request.profile.adapter_kind.as_str();
    let (default_bin, args) = match kind {
        "agy" => ("agy", vec!["acp".into()]),
        "opencode" => ("opencode", vec!["acp".into()]),
        // Never pass --skip-trust or --yolo: strictly respect Gemini CLI folder trust policy.
        "gemini" => ("gemini", vec!["--acp".into()]),
        "xkiro" => ("xkcode", vec!["acp".into()]),
        "custom_acp" => ("", request.profile.args.clone()),
        other => {
            return Err(AppError::Validation(format!(
                "Adapter '{other}' does not use ACP transport"
            )))
        }
    };
    let executable = resolve_profile_bin(&request.profile, default_bin)?;
    Ok(BuiltCliCommand {
        executable,
        args,
        stdin_payload: None,
        extra_env: if kind == "opencode" {
            super::opencode::restricted_env(request)?
        } else {
            sanitize_env_overrides(&request.profile, &request.project_dir)
        },
    })
}

use crate::platform::ProcessGroupGuard as AcpProcessGroup;

fn permission_outcome(params: &Value, allow: bool) -> Value {
    // Never promote a single decision to an "always" grant or invent option IDs.
    let wanted = if allow { "allow_once" } else { "reject_once" };
    let id = params.get("options").and_then(Value::as_array)
        .and_then(|options| options.iter().find(|o| o["kind"] == wanted))
        .and_then(|o| o.get("optionId")?.as_str())
        .filter(|id| !id.is_empty());
    match id {
        Some(id) => json!({"outcome":"selected","optionId":id}),
        None => json!({"outcome":"cancelled"}),
    }
}

fn is_framebridge_mcp_call(tool_call: &Value) -> bool {
    let server = tool_call
        .pointer("/args/ServerName")
        .or_else(|| tool_call.pointer("/args/serverName"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let name = tool_call.get("name").and_then(Value::as_str).unwrap_or("");
    let tool_name = tool_call
        .pointer("/args/ToolName")
        .or_else(|| tool_call.pointer("/args/toolName"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if matches!(tool_call.get("kind").and_then(Value::as_str), Some("execute" | "edit" | "delete" | "move")) {
        return false;
    }
    // A display title can contain a tool name as ordinary text.
    if !server.is_empty() {
        return server == "framebridge" && tool_name.starts_with("framebridge_");
    }
    name.starts_with("mcp__framebridge__framebridge_") || name.starts_with("framebridge_")
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run(
    request: &AgentInvocationRequest,
    mcp_server: Option<&BrokerMcpHttpServer>,
    mut broker_events_rx: Option<mpsc::UnboundedReceiver<ParsedAgentLine>>,
    manager: &AgentRunManager,
    run_id: &str,
    session_id_scope: &str,
    cancel: &mut watch::Receiver<bool>,
    mut emit: impl FnMut(ParsedAgentLine),
) -> AppResult<()> {
    let limit = request.profile.adapter_options.as_ref()
        .and_then(|o| o.connect_retries).unwrap_or(2).min(3);
    let mut attempts = 0;
    loop {
        let mut retry_init = false;
        let result = run_once(request, mcp_server, &mut broker_events_rx, manager, run_id,
            session_id_scope, cancel, &mut emit, &mut retry_init).await;
        if !retry_init || attempts >= limit || *cancel.borrow() {
            return result;
        }
        let wait = super::reconnect_delay(attempts);
        attempts += 1;
        emit(ParsedAgentLine::Reconnecting(attempts));
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = cancel.wait_for(|v| *v) => return Ok(()),
        }
    }
}

// Only a lost initialization handshake can be restarted automatically.
// After session creation or prompt delivery the remote outcome may be unknown.
#[allow(clippy::too_many_arguments)]
async fn run_once(
    request: &AgentInvocationRequest,
    mcp_server: Option<&BrokerMcpHttpServer>,
    broker_events_rx: &mut Option<mpsc::UnboundedReceiver<ParsedAgentLine>>,
    manager: &AgentRunManager,
    run_id: &str,
    session_id_scope: &str,
    cancel: &mut watch::Receiver<bool>,
    emit: &mut impl FnMut(ParsedAgentLine),
    retry_init: &mut bool,
) -> AppResult<()> {
    let cmd = build_acp_command(request)?;
    emit(ParsedAgentLine::Log(format!(
        "Starting ACP transport: {} {}",
        cmd.executable.display(),
        cmd.args.join(" ")
    )));
    let mut cmd_proc = Command::new(cmd.executable);
    cmd_proc
        .args(cmd.args)
        .current_dir(&request.project_dir)
        .envs(cmd.extra_env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    crate::platform::configure_process_group_tokio(&mut cmd_proc);
    let mut child = cmd_proc.spawn()?;
    let _group = AcpProcessGroup(child.id().expect("acp child pid"));
    let mut stdin = child.stdin.take().expect("piped stdin");
    let mut stdout_reader = BufReader::new(child.stdout.take().expect("piped stdout"));
    let mut stderr_reader = BufReader::new(child.stderr.take().expect("piped stderr"));

    let (line_tx, mut line_rx) = mpsc::channel::<AppResult<(bool, String)>>(64);
    let tx_out = line_tx.clone();
    let stdout_task = tokio::spawn(async move {
        loop {
            match super::rpc::read_line(&mut stdout_reader).await {
                Ok(Some(line)) => {
                    if tx_out.send(Ok((false, line))).await.is_err() {
                        break;
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    let _ = tx_out.send(Err(err)).await;
                    break;
                }
            }
        }
    });
    let stderr_task = tokio::spawn(async move {
        while let Ok(Some(line)) = super::rpc::read_line(&mut stderr_reader).await {
            if line_tx.send(Ok((true, line))).await.is_err() {
                break;
            }
        }
    });

    async fn send_json(stdin: &mut tokio::process::ChildStdin, val: &Value) -> AppResult<()> {
        let mut buf = serde_json::to_vec(val)?;
        buf.push(b'\n');
        stdin.write_all(&buf).await?;
        stdin.flush().await?;
        Ok(())
    }

    async fn recv_broker_event(rx: &mut Option<mpsc::UnboundedReceiver<ParsedAgentLine>>) -> Option<ParsedAgentLine> {
        match rx {
            Some(r) => r.recv().await,
            None => std::future::pending().await,
        }
    }

    // Track pending server->client permission decisions resolved asynchronously via FrameBridge UI.
    let (perm_tx, mut perm_rx) = mpsc::unbounded_channel::<(Value, Value)>();

    let mut next_id: u64 = 1;
    let mut alloc_id = || {
        let id = next_id;
        next_id += 1;
        id
    };

    let init_id = alloc_id();
    let connection_timeout = tokio::time::sleep(std::time::Duration::from_secs(30));
    tokio::pin!(connection_timeout);
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": init_id,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": {},
                "clientInfo": {
                    "name": "framebridge-rust-studio",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        }),
    )
    .await?;

    let mut active_session: Option<String> = None;
    let mut prompt = std::borrow::Cow::Borrowed(request.prompt.as_str());
    let mut pending_method: Option<(u64, &'static str)> = Some((init_id, "initialize"));
    let mut session_info = Value::Null;
    let mut mcp_servers = Vec::new();
    if let Some(srv) = mcp_server {
        mcp_servers.push(srv.acp_mcp_server_entry());
    }
    let cwd_str = request.project_dir.to_string_lossy().into_owned();
    let mut first_stderr: Option<String> = None;

    let result: AppResult<()> = loop {
        tokio::select! {
            _ = &mut connection_timeout, if pending_method == Some((init_id, "initialize")) => {
                *retry_init = first_stderr.is_none();
                break Err(AppError::Process("ACP connection timed out during initialize (30 seconds)".into()));
            }
            _ = async { let _ = cancel.wait_for(|c| *c).await; } => {
                if let Some(ref sid) = active_session {
                    let _ = send_json(&mut stdin, &json!({
                        "jsonrpc": "2.0",
                        "method": "session/cancel",
                        "params": { "sessionId": sid }
                    })).await;
                }
                break Ok(());
            }
            Some(ev) = recv_broker_event(broker_events_rx) => {
                emit(ev);
            }
            Some((rpc_id, option_id)) = perm_rx.recv() => {
                let _ = send_json(&mut stdin, &json!({
                    "jsonrpc": "2.0",
                    "id": rpc_id,
                    "result": { "outcome": option_id }
                })).await;
            }
            packet = line_rx.recv() => {
                let Some(packet) = packet else {
                    if let Some((_, stage)) = pending_method {
                        *retry_init = stage == "initialize" && first_stderr.is_none();
                        let detail = first_stderr.as_deref().unwrap_or("ACP process closed stdout");
                        break Err(AppError::Process(format!("ACP ended during {stage}: {detail}")));
                    }
                    break Ok(());
                };
                let (is_stderr, line) = packet?;
                if is_stderr {
                    if !line.trim().is_empty() && first_stderr.is_none() {
                        first_stderr = Some(line.chars().take(400).collect());
                    }
                    emit(ParsedAgentLine::Log(format!("[stderr] {line}")));
                    continue;
                }
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
                    emit(ParsedAgentLine::Log(format!("[stdout] {trimmed}")));
                    continue;
                };

                // 1. Incoming server -> client JSON-RPC request (permission checks).
                if let Some(method) = msg.get("method").and_then(Value::as_str) {
                    if let Some(rpc_id) = msg.get("id").cloned() {
                        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
                        if method == "session/request_permission" {
                            let tc = params.get("toolCall").cloned().unwrap_or_else(|| json!({}));
                            if is_framebridge_mcp_call(&tc) {
                                // ToolBroker applies its own scoped approval / session-grant gate.
                                let opt = permission_outcome(&params, mcp_server.is_some());
                                send_json(&mut stdin, &json!({
                                    "jsonrpc": "2.0",
                                    "id": rpc_id,
                                    "result": { "outcome": opt }
                                })).await?;
                            } else {
                                let kind = tc.get("kind").and_then(Value::as_str).unwrap_or("");
                                if !request.mode.expects_changes() && matches!(kind, "edit" | "execute") {
                                    let opt = permission_outcome(&params, false);
                                    send_json(&mut stdin, &json!({
                                        "jsonrpc": "2.0",
                                        "id": rpc_id,
                                        "result": { "outcome": opt }
                                    })).await?;
                                } else if kind == "edit" && manager.has_session_grant(session_id_scope, "agent_edit").await {
                                    let opt = permission_outcome(&params, true);
                                    send_json(&mut stdin, &json!({
                                        "jsonrpc": "2.0",
                                        "id": rpc_id,
                                        "result": { "outcome": opt }
                                    })).await?;
                                } else {
                                    let title = tc.get("title").or_else(|| tc.get("name")).and_then(Value::as_str).unwrap_or("agent action");
                                    let (aid, rx) = manager.request_approval_scoped(run_id, session_id_scope, "agent_edit").await;
                                    emit(ParsedAgentLine::Approval {
                                        id: aid,
                                        detail: format!("{} · Agent action\n{title}\n[scope: agent_edit]", request.profile.name),
                                    });
                                    let perm_tx = perm_tx.clone();
                                    tokio::spawn(async move {
                                        let allowed = rx.await == Ok(true);
                                        let opt = permission_outcome(&params, allowed);
                                        let _ = perm_tx.send((rpc_id, opt));
                                    });
                                }
                            }
                        } else {
                            send_json(&mut stdin, &json!({
                                "jsonrpc": "2.0",
                                "id": rpc_id,
                                "error": { "code": -32601, "message": format!("Unsupported client method: {method}") }
                            })).await?;
                        }
                        continue;
                    }

                    // 2. Notification: session/update
                    if method == "session/update" {
                        // Loading a session replays earlier messages and tool results.
                        if !matches!(pending_method, Some((_, "session/prompt")))
                            || msg.pointer("/params/sessionId").and_then(Value::as_str)
                                .is_some_and(|id| Some(id) != active_session.as_deref()) {
                            continue;
                        }
                        let u = msg.pointer("/params/update").unwrap_or(&Value::Null);
                        match u.get("sessionUpdate").and_then(Value::as_str).unwrap_or("") {
                            "agent_message_chunk" => {
                                if let Some(text) = u.pointer("/content/text").and_then(Value::as_str) {
                                    if !text.is_empty() {
                                        emit(ParsedAgentLine::TextDelta(text.to_owned()));
                                    }
                                }
                            }
                            "agent_thought_chunk" => {
                                if let Some(text) = u.pointer("/content/text").and_then(Value::as_str) {
                                    if !text.trim().is_empty() {
                                        emit(ParsedAgentLine::Progress(text.to_owned()));
                                    }
                                }
                            }
                            "tool_call" | "tool_call_update" => {
                                let name = u.get("name").or_else(|| u.get("title")).and_then(Value::as_str).unwrap_or("tool");
                                let status = u.get("status").and_then(Value::as_str).unwrap_or("");
                                if status == "completed" {
                                    emit(ParsedAgentLine::ToolResult(name.to_owned()));
                                } else {
                                    emit(ParsedAgentLine::ToolCall(format!("{name} {status}").trim().to_owned()));
                                }
                            }
                            "usage_update" => {
                                emit(ParsedAgentLine::Usage(u.clone()));
                            }
                            _ => {}
                        }
                    }
                    continue;
                }

                // 3. Response to our current RPC stage.
                if let Some((expected_id, stage)) = pending_method {
                    if msg.get("id").and_then(Value::as_u64) != Some(expected_id) {
                        continue;
                    }
                    let is_err = msg.get("error").is_some() && !msg["error"].is_null();
                    if is_err {
                        let err_msg = msg
                            .pointer("/error/message")
                            .and_then(Value::as_str)
                            .unwrap_or("ACP request failed")
                            .to_owned();
                        if stage == "session/load" {
                            break Err(AppError::Process(format!(
                                "ACP could not restore the existing session: {err_msg}. Retry or explicitly start a new session."
                            )));
                        }
                        if matches!(stage, "session/set_mode" | "session/set_model" | "session/set_config_option") {
                            emit(ParsedAgentLine::Log(format!("[acp] {stage} warning: {err_msg}")));
                        } else {
                            emit(ParsedAgentLine::Error(err_msg.clone()));
                            break Err(AppError::Process(err_msg));
                        }
                    } else {
                        let res = msg.get("result").cloned().unwrap_or(Value::Null);
                        match stage {
                            "initialize" => {
                                let can_load_session = res
                                    .pointer("/agentCapabilities/loadSession")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false);
                                if let Some(ext_sid) = request.external_session_id.as_deref().filter(|s| !s.trim().is_empty() && can_load_session) {
                                    emit(ParsedAgentLine::Recovering);
                                    let id = alloc_id();
                                    send_json(&mut stdin, &json!({
                                        "jsonrpc": "2.0",
                                        "id": id,
                                        "method": "session/load",
                                        "params": { "sessionId": ext_sid, "cwd": cwd_str, "mcpServers": mcp_servers }
                                    })).await?;
                                    pending_method = Some((id, "session/load"));
                                    active_session = Some(ext_sid.to_owned());
                                    continue;
                                }
                                if !request.history.is_empty() {
                                    emit(ParsedAgentLine::Progress("Native resume unavailable. Starting a new provider session with recent context.".into()));
                                    prompt = std::borrow::Cow::Owned(format!(
                                        "Prior conversation for reference only. Do not re-execute earlier requests: {}\nCurrent request:\n{}",
                                        serde_json::to_string(&request.history)?, request.prompt
                                    ));
                                }
                                let id = alloc_id();
                                send_json(&mut stdin, &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "method": "session/new",
                                    "params": { "cwd": cwd_str, "mcpServers": mcp_servers }
                                })).await?;
                                pending_method = Some((id, "session/new"));
                                continue;
                            }
                            "session/new" | "session/load" => {
                                let sid = res
                                    .get("sessionId")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned)
                                    .filter(|id| !id.trim().is_empty())
                                    .or_else(|| active_session.clone())
                                    .ok_or_else(|| AppError::Process("ACP session/new returned no sessionId".into()))?;
                                active_session = Some(sid.clone());
                                session_info = res;
                                emit(ParsedAgentLine::SessionId(sid));
                            }
                            _ => {}
                        }
                    }

                    // Advance workflow after session/new, session/load, set_mode, set_model, set_config_option.
                    let sid = active_session.clone().unwrap_or_default();
                    if matches!(stage, "session/new" | "session/load") {
                        let wants_plan = !request.mode.expects_changes()
                            && session_info
                                .pointer("/modes/availableModes")
                                .and_then(Value::as_array)
                                .is_some_and(|arr| arr.iter().any(|m| m["id"] == "plan"));
                        if wants_plan {
                            let id = alloc_id();
                            send_json(&mut stdin, &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "method": "session/set_mode",
                                "params": { "sessionId": sid, "modeId": "plan" }
                            })).await?;
                            pending_method = Some((id, "session/set_mode"));
                            continue;
                        }
                    }
                    if matches!(stage, "session/new" | "session/load" | "session/set_mode") {
                        if let Some(model) = request.model_id.as_deref().filter(|s| !s.trim().is_empty()) {
                            let has_cfg_model = session_info
                                .get("configOptions")
                                .and_then(Value::as_array)
                                .is_some_and(|arr| arr.iter().any(|o| o["id"] == "model"));
                            let has_models = session_info
                                .pointer("/models/availableModels")
                                .and_then(Value::as_array)
                                .is_some();
                            if has_cfg_model {
                                let id = alloc_id();
                                send_json(&mut stdin, &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "method": "session/set_config_option",
                                    "params": { "sessionId": sid, "configId": "model", "value": model }
                                })).await?;
                                pending_method = Some((id, "session/set_config_option"));
                                continue;
                            } else if has_models {
                                let id = alloc_id();
                                send_json(&mut stdin, &json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "method": "session/set_model",
                                    "params": { "sessionId": sid, "modelId": model }
                                })).await?;
                                pending_method = Some((id, "session/set_model"));
                                continue;
                            }
                        }
                    }
                    if stage == "session/prompt" {
                        break Ok(());
                    }
                    let id = alloc_id();
                    send_json(&mut stdin, &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "method": "session/prompt",
                        "params": {
                            "sessionId": sid,
                            "prompt": [{ "type": "text", "text": prompt }]
                        }
                    })).await?;
                    pending_method = Some((id, "session/prompt"));
                }
            }
        }
    };

    // Drain any trailing broker events.
    if let Some(rx) = broker_events_rx.as_mut() {
        while let Ok(ev) = rx.try_recv() {
            emit(ev);
        }
    }
    stdout_task.abort();
    stderr_task.abort();
    let _ = child.kill().await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::adapters::TaskMode;
    use crate::db::models::AgentProfile;
    use std::collections::BTreeMap;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn agent_display_text_cannot_grant_broker_access() {
        let only_always = json!({"options":[{"kind":"allow_always","optionId":"persist"}]});
        assert_eq!(permission_outcome(&only_always, true), json!({"outcome":"cancelled"}));
        for call in [
            json!({"title":"shell framebridge_media_search"}),
            json!({"name":"framebridge_media_search","kind":"execute"}),
            json!({"args":{"ServerName":"other","ToolName":"framebridge_media_search"}}),
        ] {
            assert!(!is_framebridge_mcp_call(&call));
        }
        assert!(is_framebridge_mcp_call(&json!({"args":{"ServerName":"framebridge","ToolName":"framebridge_media_search"}})));
    }

    #[test]
    fn opencode_limits_follow_existing_profile_rules() {
        use super::super::opencode::restrict_opencode_config;
        let raw = r#"{"model":"x","permissions":[{"action":"shell","resource":"*","effect":"allow"}]}"#;
        let config: Value = serde_json::from_str(&restrict_opencode_config(Some(raw)).unwrap()).unwrap();
        assert_eq!(config["model"], "x");
        assert_eq!(config["permissions"][1]["action"], "external_directory");
        assert_eq!(config["permissions"][2]["action"], "shell");
        assert_eq!(config["permissions"][2]["effect"], "deny");
        assert!(restrict_opencode_config(Some("[]")).is_err());
    }

    #[tokio::test]
    async fn acp_roundtrip_initializes_selects_model_streams_and_handles_permission() {
        let base = std::env::temp_dir().join(format!("fb_acp_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let script = base.join("mock_acp.py");
        std::fs::write(
            &script,
            r#"#!/usr/bin/python3
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

init = json.loads(sys.stdin.readline())
assert init["method"] == "initialize"
from pathlib import Path
marker = Path("initial_disconnect")
if not marker.exists():
    marker.touch()
    sys.exit(1)
send({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":True,"mcpCapabilities":{"http":True}}}})

sn = json.loads(sys.stdin.readline())
assert sn["method"] in ("session/new", "session/load")
if Path("fail_load").exists():
    with open("load_attempts", "a") as attempts:
        attempts.write(sn["method"] + "\n")
    send({"jsonrpc":"2.0","id":sn["id"],"error":{"code":-32000,"message":"Authentication required"}})
    sys.exit(1)
if sn["method"] == "session/load":
    assert sn["params"]["sessionId"] == "s-1"
    send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"old answer"}}}})
send({"jsonrpc":"2.0","id":sn["id"],"result":{"sessionId":"s-1","models":{"availableModels":[{"modelId":"m-1"}]},"modes":{"availableModes":[{"id":"plan"}]}}})

sm = json.loads(sys.stdin.readline())
assert sm["method"] == "session/set_model"
assert sm["params"]["modelId"] == "m-1"
send({"jsonrpc":"2.0","id":sm["id"],"result":{}})

pr = json.loads(sys.stdin.readline())
assert pr["method"] == "session/prompt"
if Path("drop_prompt").exists():
    with open("prompt_attempts", "a") as attempts:
        attempts.write(pr["method"] + "\n")
    sys.exit(1)
send({"jsonrpc":"2.0","id":99,"method":"session/request_permission","params":{"sessionId":"s-1","toolCall":{"name":"call_mcp_tool","args":{"ServerName":"framebridge","ToolName":"framebridge_audio_models"}},"options":[{"optionId":"allow_once","kind":"allow_once"},{"optionId":"reject_once","kind":"reject_once"}]}})
perm = json.loads(sys.stdin.readline())
# This fixture has no broker attached. A claimed broker name alone grants nothing.
assert perm["id"] == 99 and perm["result"]["outcome"]["optionId"] == "reject_once"
send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ACP OK"}}}})
send({"jsonrpc":"2.0","id":pr["id"],"result":{"stopReason":"end_turn"}})
"#,
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();

        let now = chrono::Utc::now().to_rfc3339();
        let profile = AgentProfile {
            id: "acp-1".into(),
            name: "Mock ACP".into(),
            adapter_kind: "custom_acp".into(),
            deadline_policy: None,
            adapter_options: None,
            executable_path: Some(script.to_string_lossy().into_owned()),
            args: vec![],
            input_mode: "arg".into(),
            model_arg_flag: None,
            env: BTreeMap::new(),
            working_dir_override: None,
            timeout_secs: 30,
            endpoint_url: None,
            secret_ref: None,
            has_secret: false,
            default_model: None,
            last_used_model: None,
            manual_models: vec![],
            is_default: false,
            created_at: now.clone(),
            updated_at: now,
        };
        let req = AgentInvocationRequest {
            profile,
            mode: TaskMode::Generate,
            project_dir: base.clone(),
            prompt: "hello".into(),
            history: vec![],
            model_id: Some("m-1".into()),
            reasoning_effort: None,
            attachments: vec![],
            external_session_id: None,
            prompt_file_path: None,
        };
        let (_cancel_tx, mut cancel_rx) = watch::channel(false);
        let mgr = AgentRunManager::default();
        let mut got_text = String::new();
        let mut got_sid = None;
        let mut retries = vec![];
        run(&req, None, None, &mgr, "run-1", "sess-1", &mut cancel_rx, |ev| match ev {
            ParsedAgentLine::TextDelta(t) => got_text.push_str(&t),
            ParsedAgentLine::SessionId(s) => got_sid = Some(s),
            ParsedAgentLine::Reconnecting(attempt) => retries.push(attempt),
            _ => {}
        })
        .await
        .unwrap();
        assert_eq!(retries, [1]);
        assert_eq!(got_sid.as_deref(), Some("s-1"));
        assert_eq!(got_text, "ACP OK");
        let mut resumed = req;
        resumed.external_session_id = got_sid;
        got_text.clear();
        run(&resumed, None, None, &mgr, "run-2", "sess-1", &mut cancel_rx, |ev| {
            if let ParsedAgentLine::TextDelta(t) = ev { got_text.push_str(&t); }
        }).await.unwrap();
        assert_eq!(got_text, "ACP OK");
        // A dropped response after delivery has an unknown commit state.
        // Neither this nor a rejected session load may create a replacement turn.
        for (marker, counter, expected) in [
            ("drop_prompt", "prompt_attempts", "session/prompt\n"),
            ("fail_load", "load_attempts", "session/load\n"),
        ] {
            std::fs::write(base.join(marker), "").unwrap();
            let result = run(&resumed, None, None, &mgr, "run-3", "sess-1", &mut cancel_rx, |ev| {
                assert!(!matches!(ev, ParsedAgentLine::Reconnecting(_)));
            }).await;
            assert!(result.is_err());
            assert_eq!(std::fs::read_to_string(base.join(counter)).unwrap(), expected);
            std::fs::remove_file(base.join(marker)).unwrap();
        }
        let _ = std::fs::remove_dir_all(base);
    }
}
