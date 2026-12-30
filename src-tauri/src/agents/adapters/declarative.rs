use super::{custom_cli, rpc::RpcProcess, AgentInvocationRequest, ParsedAgentLine};
use crate::{
    agents::{manifest::{OutputFormat, ResponseMapping}, runner::AgentRunManager, tool_broker::{self, ToolBroker}},
    error::{AppError, AppResult},
};
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};

pub fn normalize(
    value: &Value,
    mapping: &ResponseMapping,
    emit: &mut impl FnMut(ParsedAgentLine),
) -> bool {
    let field =
        |pointer: &Option<String>| pointer.as_ref().and_then(|pointer| value.pointer(pointer));
    if let Some(error) = field(&mapping.error).filter(|field| !field.is_null()) {
        emit(ParsedAgentLine::Error(display(error)));
    }
    if let Some(id) = field(&mapping.session).and_then(Value::as_str) {
        emit(ParsedAgentLine::SessionId(id.into()));
    }
    if let Some(delta) = field(&mapping.delta).and_then(Value::as_str) {
        emit(ParsedAgentLine::TextDelta(delta.into()));
    }
    if let Some(text) = field(&mapping.text).and_then(Value::as_str) {
        emit(ParsedAgentLine::AssistantMessage(text.into()));
    }
    if let Some(usage) = field(&mapping.usage) {
        emit(ParsedAgentLine::Usage(usage.clone()));
    }
    if let Some(progress) = field(&mapping.progress) {
        emit(ParsedAgentLine::Progress(display(progress)));
    }
    if let Some(permission) = field(&mapping.permission) {
        emit(ParsedAgentLine::AwaitingPermission(display(permission)));
    }
    if let Some(tool) = field(&mapping.tool_call) {
        emit(ParsedAgentLine::ToolCall(display(tool)));
    }
    if let Some(tool) = field(&mapping.tool_result) {
        emit(ParsedAgentLine::ToolResult(display(tool)));
    }
    field(&mapping.completion).is_some_and(|done| done == true)
}

fn display(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string())
}

pub fn output_format(request: &AgentInvocationRequest) -> OutputFormat {
    request
        .profile
        .adapter_options
        .as_ref()
        .and_then(|options| options.output)
        .unwrap_or(OutputFormat::Text)
}

pub fn parse_output(
    request: &AgentInvocationRequest,
    input: &str,
    emit: &mut impl FnMut(ParsedAgentLine),
) -> AppResult<()> {
    let payload = if output_format(request) == OutputFormat::Sse {
        if input == "[DONE]" {
            return Ok(());
        }
        input
    } else {
        input
    };
    let value: Value = serde_json::from_str(payload)?;
    let mapping = request
        .profile
        .adapter_options
        .as_ref()
        .and_then(|options| options.response.as_ref())
        .ok_or_else(|| {
            AppError::Validation("Structured output requires response mappings".into())
        })?;
    normalize(&value, mapping, emit);
    Ok(())
}

fn expand(value: &mut Value, request: &AgentInvocationRequest) {
    match value {
        Value::String(string) => {
            *value = match string.as_str() {
                "{model}" => json!(request.model_id),
                "{session}" => json!(request.external_session_id),
                "{prompt}" => json!(request.prompt),
                "{project_dir}" => json!(request.project_dir),
                "{attachments}" => json!(request.attachments),
                _ => return,
            }
        }
        Value::Object(fields) => fields.values_mut().for_each(|value| expand(value, request)),
        Value::Array(values) => values.iter_mut().for_each(|value| expand(value, request)),
        _ => {}
    }
}

pub async fn run(
    request: &AgentInvocationRequest,
    cancel: &mut watch::Receiver<bool>,
    emit: &mut impl FnMut(ParsedAgentLine),
) -> AppResult<()> {
    run_with_broker(request, cancel, emit, None).await
}

pub(crate) async fn run_with_broker(
    request: &AgentInvocationRequest,
    cancel: &mut watch::Receiver<bool>,
    emit: &mut impl FnMut(ParsedAgentLine),
    broker: Option<(&ToolBroker<'_>, &AgentRunManager, &str)>,
) -> AppResult<()> {
    let options = request
        .profile
        .adapter_options
        .as_ref()
        .ok_or_else(|| AppError::Validation("Import a reviewed RPC adapter".into()))?;
    let rpc = options
        .rpc
        .as_ref()
        .ok_or_else(|| AppError::Validation("RPC method is required".into()))?;
    let response = options
        .response
        .as_ref()
        .ok_or_else(|| AppError::Validation("RPC response mapping is required".into()))?;
    let (errors, mut error_stream) = mpsc::channel(32);
    let mut client = RpcProcess::spawn(
        custom_cli::launch_command(request)?,
        &request.project_dir,
        errors,
    )?;
    client.use_json_rpc_version();
    let diagnostics = tokio::spawn(async move {
        let mut first = None;
        while let Some(line) = error_stream.recv().await {
            if first.is_none() {
                first = Some(line);
            }
        }
        first
    });
    let result = tokio::select! {
        _ = cancel.wait_for(|cancelled| *cancelled) => Ok(()),
        result = async {
            if let Some(method) = &rpc.initialize_method {
                client.call(1, method, rpc.initialize_params.clone(), &mut |line| emit(ParsedAgentLine::Log(line))).await?;
            }
            if let Some(method) = &rpc.initialized_notification {
                client.write(json!({"method":method})).await?;
            }
            let mut params = rpc.params.clone();
            expand(&mut params, request);
            let mut trace = |line| emit(ParsedAgentLine::Log(line));
            let result = if rpc.event_method.is_some() {
                client.call_streaming(2, &rpc.method, params, &mut trace).await?
            } else {
                client.call(2, &rpc.method, params, &mut trace).await?
            };
            let done = normalize(&result, response, emit);
            if let Some(method) = rpc.event_method.as_ref().filter(|_| !done) {
                loop {
                    let (line, event) = client.receive().await?;
                    if let Some(id) = event.get("id") {
                        match (event["method"].as_str(), broker.filter(|_| rpc.tool_broker)) {
                            (Some("framebridge/tools/list"), Some((tools, _, _))) => {
                                client.write(json!({"id":id,"result":{"tools":tool_broker::definitions_for_scope(tools.allow_audio_output)}})).await?;
                            }
                            (Some("framebridge/tools/call"), Some((tools, manager, run_id))) => {
                                let params = &event["params"];
                                let name = params["name"].as_str().unwrap_or_default();
                                let result = tools.call(name, &params["arguments"], manager, run_id, |id, detail| {
                                    emit(ParsedAgentLine::Approval { id, detail });
                                }).await;
                                let reply = match result {
                                    Ok(value) => json!({"id":id,"result":value}),
                                    Err(error) => json!({"id":id,"error":{"code":-32000,"message":error.to_string(),"data":error}}),
                                };
                                client.write(reply).await?;
                            }
                            _ => client.write(json!({"id":id,"error":{"code":-32601,"message":"Unsupported server request"}})).await?,
                        }
                    } else {
                        emit(ParsedAgentLine::Log(line));
                        if event["method"] == method.as_str() && normalize(&event["params"], response, emit) {
                            break;
                        }
                    }
                }
            }
            Ok(())
        } => result,
    };
    diagnostics.abort();
    result
}

pub async fn list_models(profile: &crate::db::models::AgentProfile) -> AppResult<Value> {
    let rpc = profile
        .adapter_options
        .as_ref()
        .and_then(|options| options.rpc.as_ref())
        .ok_or_else(|| AppError::Validation("Missing RPC configuration".into()))?;
    let method = rpc
        .models_method
        .as_ref()
        .ok_or_else(|| AppError::Validation("Missing RPC catalog method".into()))?;
    let cwd = profile
        .working_dir_override
        .as_ref()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let request = AgentInvocationRequest {
        profile: profile.clone(),
        mode: super::TaskMode::Chat,
        full_access: false,
        project_dir: cwd,
        prompt: String::new(),
        history: vec![],
        model_id: None,
        reasoning_effort: None,
        attachments: vec![],
        external_session_id: None,
        prompt_file_path: None,
    };
    let (errors, mut stream) = mpsc::channel(32);
    let collector = tokio::spawn(async move { while stream.recv().await.is_some() {} });
    let result = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        let mut client = RpcProcess::spawn(
            custom_cli::launch_command(&request)?,
            &request.project_dir,
            errors,
        )?;
        client.use_json_rpc_version();
        if let Some(method) = &rpc.initialize_method {
            client
                .call(1, method, rpc.initialize_params.clone(), &mut |_| {})
                .await?;
        }
        if let Some(method) = &rpc.initialized_notification {
            client.write(json!({"method":method})).await?;
        }
        client.call(2, method, json!({}), &mut |_| {}).await
    })
    .await;
    collector.abort();
    result.map_err(|_| AppError::Process("RPC model discovery timed out".into()))?
}
