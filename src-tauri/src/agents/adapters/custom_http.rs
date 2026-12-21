use super::{AgentInvocationRequest, ParsedAgentLine};
use crate::error::{AppError, AppResult};
use crate::paths::SecretStore;
use base64::Engine;
use tokio::io::AsyncReadExt;
use serde_json::{json, Value};
use std::time::Duration;

pub fn endpoint(base: &str, suffix: &str) -> AppResult<reqwest::Url> {
    let mut url = reqwest::Url::parse(base)
        .map_err(|_| AppError::Validation("Enter a valid HTTP endpoint URL".into()))?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(AppError::Validation(
            "Use an HTTP(S) base URL without embedded credentials, query, or fragment".into(),
        ));
    }
    url.set_path(&format!(
        "{}/{}",
        url.path().trim_end_matches('/'),
        suffix.trim_start_matches('/')
    ));
    Ok(url)
}

pub async fn run_http_completion(
    request: &AgentInvocationRequest,
    secrets: &SecretStore,
    emit: &mut impl FnMut(ParsedAgentLine),
) -> AppResult<()> {
    let profile = &request.profile;
    let base = profile
        .endpoint_url
        .as_deref()
        .ok_or_else(|| AppError::Validation("HTTP agent requires an endpoint".into()))?;
    let path = profile
        .adapter_options
        .as_ref()
        .and_then(|options| options.completion_path.as_deref())
        .unwrap_or("chat/completions");
    let url = endpoint(base, path)?;
    let mapping = profile
        .adapter_options
        .as_ref()
        .and_then(|options| options.response.as_ref());
    let model = request
        .model_id
        .as_deref()
        .or(profile.default_model.as_deref())
        .ok_or_else(|| {
            AppError::Validation("Select or configure a model ID for HTTP agent".into())
        })?;
    let token = profile
        .secret_ref
        .as_deref()
        .map(|reference| secrets.get(reference))
        .transpose()?
        .flatten();
    let stream = profile.input_mode == "sse";
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(profile.timeout_secs.max(15)))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| AppError::Process(error.to_string()))?;
    let mut messages: Vec<_> = request
        .history
        .iter()
        .map(|(role, content)| json!({"role":role,"content":content}))
        .collect();
    let mut content = json!(request.prompt);
    if profile.adapter_options.as_ref().is_some_and(|opts| opts.http_image_input) && !request.attachments.is_empty() {
        const LIMIT: usize = 12 * 1024 * 1024;
        let mut remaining = LIMIT;
        let mut parts = vec![json!({"type":"text","text":request.prompt})];
        for attachment in &request.attachments {
            let mime = match std::path::Path::new(attachment).extension().and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase).as_deref() {
                Some("png") => "image/png",
                Some("jpg" | "jpeg") => "image/jpeg",
                Some("webp") => "image/webp",
                _ => continue,
            };
            let file = tokio::fs::File::open(attachment).await?;
            let mut bytes = Vec::new();
            file.take(remaining as u64 + 1).read_to_end(&mut bytes).await?;
            if bytes.len() > remaining {
                return Err(AppError::Validation("The HTTP agent's selected images exceed the 12 MiB limit".into()));
            }
            remaining -= bytes.len();
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            parts.push(json!({"type":"image_url","image_url":{"url":format!("data:{mime};base64,{encoded}")}}));
        }
        content = json!(parts);
    }
    messages.push(json!({"role":"user","content":content}));
    let mut req = client.post(url).json(&json!({
        "model": model, "messages": messages, "stream":stream
    }));
    if let Some(token) = token {
        req = req.bearer_auth(token);
    }
    let mut response = req
        .send()
        .await
        .map_err(|error| AppError::Process(error.without_url().to_string()))?;
    let status = response.status();
    if matches!(status.as_u16(), 401 | 403) {
        return Err(AppError::PermissionDenied(format!(
            "HTTP {status}. Check the API key and model access."
        )));
    }
    if !status.is_success() {
        return Err(AppError::Process(format!("HTTP agent returned {status}")));
    }
    let sse = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/event-stream"));
    let mut bytes = Vec::new();
    let mut event = String::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| AppError::Process(error.without_url().to_string()))?
    {
        bytes.extend_from_slice(&chunk);
        if bytes.len() + event.len() > 8 * 1024 * 1024 {
            return Err(AppError::Process(
                "HTTP response exceeded the message limit".into(),
            ));
        }
        if sse {
            let mut consumed = 0;
            for (offset, byte) in bytes.iter().enumerate() {
                if *byte != b'\n' {
                    continue;
                }
                let line = String::from_utf8_lossy(&bytes[consumed..offset]);
                consumed = offset + 1;
                let line = line.trim_end_matches('\r');
                if line.is_empty() {
                    if event == "[DONE]" {
                        return Ok(());
                    }
                    if !event.is_empty() {
                        parse_payload(&event, true, mapping, emit)?;
                        event.clear();
                    }
                } else if let Some(data) = line.strip_prefix("data:") {
                    if !event.is_empty() {
                        event.push('\n');
                    }
                    event.push_str(data.strip_prefix(' ').unwrap_or(data));
                }
            }
            bytes.drain(..consumed);
        }
    }
    if !sse {
        return parse_payload(&String::from_utf8_lossy(&bytes), false, mapping, emit);
    }
    if !event.is_empty() && event != "[DONE]" {
        parse_payload(&event, true, mapping, emit)?;
    }
    Ok(())
}

fn parse_payload(
    body: &str,
    delta: bool,
    mapping: Option<&crate::agents::manifest::ResponseMapping>,
    emit: &mut impl FnMut(ParsedAgentLine),
) -> AppResult<()> {
    let value: Value = serde_json::from_str(body)?;
    if let Some(mapping) = mapping {
        super::declarative::normalize(&value, mapping, emit);
        return Ok(());
    }
    if value.get("error").is_some() {
        return Err(AppError::Process(
            value["error"]["message"]
                .as_str()
                .unwrap_or("HTTP agent returned an error")
                .into(),
        ));
    }
    if let Some(usage) = value.get("usage").filter(|v| !v.is_null()) {
        emit(ParsedAgentLine::Usage(usage.clone()));
    }
    let message = &value["choices"][0][if delta { "delta" } else { "message" }]["content"];
    if let Some(content) = message.as_str() {
        emit(if delta {
            ParsedAgentLine::TextDelta(content.into())
        } else {
            ParsedAgentLine::AssistantMessage(content.into())
        });
    }
    Ok(())
}
