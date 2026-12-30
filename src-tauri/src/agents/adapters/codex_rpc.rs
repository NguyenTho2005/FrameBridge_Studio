use super::{
    resolve_profile_bin, rpc::RpcProcess, sanitize_env_overrides, AgentInvocationRequest,
    BuiltCliCommand, ParsedAgentLine,
};
use crate::{
    agents::{runner::AgentRunManager, tool_broker::{self, ToolBroker}},
    db::models::AgentProfile,
    error::{AppError, AppResult},
};
use serde_json::{json, Value};
use std::{collections::HashSet, path::Path};
use tokio::{
    sync::{mpsc, watch},
    time::{timeout, Duration},
};

fn command(profile: &AgentProfile, cwd: &Path) -> AppResult<BuiltCliCommand> {
    Ok(BuiltCliCommand {
        executable: resolve_profile_bin(profile, "codex")?,
        args: vec!["app-server".into(), "--listen".into(), "stdio://".into()],
        stdin_payload: None,
        extra_env: sanitize_env_overrides(profile, cwd),
    })
}

async fn initialize(rpc: &mut RpcProcess, trace: &mut impl FnMut(String)) -> AppResult<()> {
    rpc.call(1, "initialize", json!({"clientInfo":{
        "name":"framebridge_studio", "title":"FrameBridge Studio", "version":env!("CARGO_PKG_VERSION")
    }, "capabilities":{"experimentalApi":true}}), trace).await?;
    rpc.write(json!({"method":"initialized"})).await
}

pub async fn list_models(profile: &AgentProfile) -> AppResult<Vec<Value>> {
    let cwd = std::env::temp_dir();
    let (err_tx, mut err_rx) = mpsc::channel(32);
    let output = tokio::spawn(async move { while err_rx.recv().await.is_some() {} });
    let result = timeout(Duration::from_secs(20), async {
        let mut rpc = RpcProcess::spawn(command(profile, &cwd)?, &cwd, err_tx)?;
        initialize(&mut rpc, &mut |_| {}).await?;
        let mut cursor = Value::Null;
        let mut models = Vec::new();
        let mut cursors = HashSet::new();
        for page in 0..64 {
            let result = rpc
                .call(
                    2 + page,
                    "model/list",
                    json!({"cursor":cursor,"limit":100}),
                    &mut |_| {},
                )
                .await?;
            if let Some(data) = result["data"].as_array() {
                models.extend(data.iter().cloned());
            }
            cursor = result["nextCursor"].clone();
            if cursor.is_null() {
                return Ok(models);
            }
            if !cursors.insert(cursor.clone()) {
                break;
            }
        }
        Err(AppError::Process(
            "Codex model catalog did not finish pagination".into(),
        ))
    })
    .await;
    output.abort();
    result.map_err(|_| AppError::Process("Codex model/list timed out".into()))?
}

/// Returns false only when initialization fails, before a turn could have run.
pub(crate) async fn run(
    request: &AgentInvocationRequest,
    broker: Option<&ToolBroker<'_>>,
    manager: &AgentRunManager,
    run_id: &str,
    cancel: &mut watch::Receiver<bool>,
    mut emit: impl FnMut(ParsedAgentLine),
) -> AppResult<bool> {
    let max_retries = request
        .profile
        .adapter_options
        .as_ref()
        .and_then(|o| o.connect_retries)
        .unwrap_or(2)
        .min(2);
    let mut rpc = None;
    let mut attempt = 0u8;
    loop {
        if *cancel.borrow() {
            return Ok(true);
        }
        let (err_tx, err_rx) = mpsc::channel(32);
        let spawned = command(&request.profile, &request.project_dir)
            .and_then(|cmd| RpcProcess::spawn(cmd, &request.project_dir, err_tx));
        match spawned {
            Ok(mut proc) => {
                let handshake =
                    timeout(Duration::from_secs(15), initialize(&mut proc, &mut |_| {})).await;
                if matches!(handshake, Ok(Ok(()))) {
                    rpc = Some((proc, err_rx));
                    break;
                }
                emit(ParsedAgentLine::Log(format!(
                    "Codex app-server initialization failed (attempt {}): {handshake:?}",
                    attempt + 1
                )));
            }
            Err(error) => {
                emit(ParsedAgentLine::Log(format!(
                    "Codex app-server unavailable (attempt {}): {error}",
                    attempt + 1
                )));
            }
        }
        if attempt >= max_retries {
            return Ok(false);
        }
        let wait = super::reconnect_delay(attempt);
        attempt += 1;
        emit(ParsedAgentLine::Reconnecting(attempt));
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = cancel.wait_for(|cancelled| *cancelled) => return Ok(true),
        }
    }
    let (mut rpc, mut errors) = rpc.expect("codex rpc initialized");

    let cwd = &request.project_dir;
    let allow_full = request.full_access
        && !matches!(
            request.mode,
            super::TaskMode::Plan | super::TaskMode::Review
        );
    let sandbox = if allow_full {
        "danger-full-access"
    } else if request.mode.expects_changes() {
        "workspace-write"
    } else {
        "read-only"
    };
    let approval_policy = if allow_full { "never" } else { "on-request" };
    let mut params =
        json!({"cwd":cwd,"model":request.model_id,"sandbox":sandbox,"approvalPolicy":approval_policy});
    let thread_method = if let Some(thread) = &request.external_session_id {
        params["threadId"] = json!(thread);
        params["excludeTurns"] = json!(true);
        "thread/resume"
    } else {
        if let Some(tools) = broker {
            params["dynamicTools"] = json!(tool_broker::definitions_for_scope(tools.allow_audio_output));
        }
        "thread/start"
    };
    let result = rpc
        .call(2, thread_method, params, &mut |line| {
            emit(ParsedAgentLine::Log(line))
        })
        .await?;
    let thread = result["thread"]["id"]
        .as_str()
        .ok_or_else(|| AppError::Process("Codex returned no thread ID".into()))?;
    emit(ParsedAgentLine::SessionId(thread.into()));
    let mut input = vec![json!({"type":"text","text":request.prompt,"textElements":[]})];
    for attachment in &request.attachments {
        let path = Path::new(attachment);
        if matches!(
            path.extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("png" | "jpg" | "jpeg" | "webp")
        ) {
            input.push(json!({"type":"localImage","path":path}));
        }
    }
    let turn = rpc
        .call_streaming(
            3,
            "turn/start",
            json!({"threadId":thread,"input":input,"effort":request.reasoning_effort}),
            &mut |line| emit(ParsedAgentLine::Log(line)),
        )
        .await?;
    let turn = turn["turn"]["id"]
        .as_str()
        .ok_or_else(|| AppError::Process("Codex returned no turn ID".into()))?;
    let mut streamed = HashSet::new();

    loop {
        let packet = tokio::select! {
            _ = async { let _ = cancel.wait_for(|cancelled| *cancelled).await; } => {
                let _ = timeout(Duration::from_secs(2), rpc.call(4, "turn/interrupt", json!({"threadId":thread,"turnId":turn}), &mut |_| {})).await;
                return Ok(true);
            }
            Some(error) = errors.recv() => {
                emit(ParsedAgentLine::Log(format!("[stderr] {error}")));
                continue;
            }
            packet = rpc.receive() => packet?,
        };
        let (line, event) = packet;
        let method = event["method"].as_str().unwrap_or_default();
        let params = &event["params"];
        // Approval requests can include unrelated environment and command metadata.
        if let Some(id) = event.get("id").filter(|_| !method.is_empty()) {
            if method == "item/tool/call" {
                let name = params["tool"].as_str().unwrap_or_default();
                let result = match broker {
                    Some(broker) if params["threadId"] == thread && params["turnId"] == turn
                        && params["namespace"].is_null() => {
                        let call = broker.call(name, &params["arguments"], manager, run_id, |id, detail| {
                            emit(ParsedAgentLine::Approval { id, detail });
                        });
                        tokio::select! {
                            biased;
                            _ = async { let _ = cancel.wait_for(|cancelled| *cancelled).await; } => {
                                let _ = timeout(Duration::from_secs(2), rpc.call(4, "turn/interrupt", json!({"threadId":thread,"turnId":turn}), &mut |_| {})).await;
                                return Ok(true);
                            }
                            result = call => result,
                        }
                    }
                    _ => Err(AppError::PermissionDenied("Tool call is outside the active FrameBridge turn".into())),
                };
                let success = result.is_ok();
                let content = result.unwrap_or_else(|error| json!({"code":error.code(),"message":error.to_string()}));
                rpc.write(json!({"id":id,"result":{
                    "success": success,
                    "contentItems":[{"type":"inputText","text":content.to_string()}]
                }})).await?;
                continue;
            }
            let decision = match method {
                "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                    let detail = params["command"]
                        .as_str()
                        .or_else(|| params["reason"].as_str())
                        .unwrap_or(method);
                    if allow_full {
                        emit(ParsedAgentLine::Log(format!(
                            "[permission] Full-access auto-approved: {detail}"
                        )));
                        "accept"
                    } else {
                        let (approval_id, decision_rx) = manager.request_approval(run_id).await;
                        emit(ParsedAgentLine::Approval {
                            id: approval_id,
                            detail: detail.into(),
                        });
                        tokio::select! {
                            _ = async { let _ = cancel.wait_for(|cancelled| *cancelled).await; } => "cancel",
                            answer = decision_rx => if answer.unwrap_or(false) { "accept" } else { "decline" },
                        }
                    }
                }
                "item/permissions/requestApproval" => {
                    if allow_full {
                        let perms = params
                            .get("permissions")
                            .cloned()
                            .unwrap_or_else(|| json!({}));
                        rpc.write(json!({"id":id,"result":{"permissions":perms,"scope":"session"}}))
                            .await?;
                        emit(ParsedAgentLine::Log(
                            "[permission] Full-access granted additional permissions".into(),
                        ));
                    } else {
                        rpc.write(json!({"id":id,"result":{"permissions":{},"scope":"turn"}}))
                            .await?;
                        emit(ParsedAgentLine::Log(
                            "Codex additional permission profile declined".into(),
                        ));
                    }
                    continue;
                }
                _ => {
                    rpc.write(json!({"id":id,"error":{"code":-32601,"message":"Unsupported server request"}})).await?;
                    continue;
                }
            };
            rpc.write(json!({"id":id,"result":{"decision":decision}}))
                .await?;
            continue;
        }
        match method {
            "item/agentMessage/delta" => {
                if let Some(delta) = params["delta"].as_str() {
                    streamed.insert(params["itemId"].clone());
                    emit(ParsedAgentLine::TextDelta(delta.into()));
                }
            }
            "item/commandExecution/outputDelta"
            | "item/fileChange/outputDelta"
            | "item/reasoning/summaryTextDelta" => {
                if let Some(delta) = params["delta"].as_str().filter(|s| !s.trim().is_empty()) {
                    let snippet: String = delta.trim().chars().take(240).collect();
                    emit(ParsedAgentLine::Progress(snippet));
                }
            }
            "item/started" | "item/completed" => {
                let item = &params["item"];
                let kind = item["type"].as_str().unwrap_or_default();
                if kind == "agentMessage"
                    && method == "item/completed"
                    && !streamed.contains(&item["id"])
                {
                    if let Some(text) = item["text"].as_str() {
                        emit(ParsedAgentLine::TextDelta(text.into()));
                    }
                } else if matches!(
                    kind,
                    "commandExecution" | "fileChange" | "mcpToolCall" | "dynamicToolCall"
                ) {
                    emit(if method == "item/started" {
                        ParsedAgentLine::ToolCall(kind.into())
                    } else {
                        ParsedAgentLine::ToolResult(kind.into())
                    });
                }
            }
            "thread/tokenUsage/updated" => {
                emit(ParsedAgentLine::Usage(params["tokenUsage"].clone()))
            }
            "turn/completed" if params["turn"]["id"] == turn => {
                if params["turn"]["status"] != "completed" {
                    let error = params["turn"]["error"]["message"]
                        .as_str()
                        .unwrap_or("Codex turn did not complete");
                    return Err(AppError::Process(error.into()));
                }
                return Ok(true);
            }
            _ => emit(ParsedAgentLine::Log(line)),
        }
    }
}
