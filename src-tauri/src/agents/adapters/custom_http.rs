use super::{AgentInvocationRequest, ParsedAgentLine};
use crate::error::{AppError, AppResult};
use crate::paths::SecretStore;
use base64::Engine;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::io::AsyncReadExt;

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
    let mut filter = token
        .as_deref()
        .filter(|secret| !secret.is_empty())
        .map(CredentialFilter::new);
    let clean = |text: &str| match &filter {
        Some(filter) => filter.redact(text),
        None => text.to_owned(),
    };
    let stream = profile.input_mode == "sse";
    let client = pooled_client()?;
    let mut messages: Vec<_> = request
        .history
        .iter()
        .map(|(role, content)| json!({"role":role,"content":clean(content)}))
        .collect();
    let prompt = clean(&request.prompt);
    let mut content = json!(prompt);
    if profile
        .adapter_options
        .as_ref()
        .is_some_and(|opts| opts.http_image_input)
        && !request.attachments.is_empty()
    {
        const LIMIT: usize = 12 * 1024 * 1024;
        let mut remaining = LIMIT;
        let mut parts = vec![json!({"type":"text","text":prompt})];
        for attachment in &request.attachments {
            let mime = match std::path::Path::new(attachment)
                .extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("png") => "image/png",
                Some("jpg" | "jpeg") => "image/jpeg",
                Some("webp") => "image/webp",
                _ => continue,
            };
            let file = tokio::fs::File::open(attachment).await?;
            let mut bytes = Vec::new();
            file.take(remaining as u64 + 1)
                .read_to_end(&mut bytes)
                .await?;
            if bytes.len() > remaining {
                return Err(AppError::Validation(
                    "The HTTP agent's selected images exceed the 12 MiB limit".into(),
                ));
            }
            remaining -= bytes.len();
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            parts.push(json!({"type":"image_url","image_url":{"url":format!("data:{mime};base64,{encoded}")}}));
        }
        content = json!(parts);
    }
    messages.push(json!({"role":"user","content":content}));
    let body = json!({"model": model, "messages": messages, "stream": stream});
    let retries = profile
        .adapter_options
        .as_ref()
        .and_then(|o| o.connect_retries)
        .unwrap_or(2);
    let response = send_with_retry(
        || {
            let req = client.post(url.clone()).json(&body);
            match &token {
                Some(key) => req.bearer_auth(key),
                None => req,
            }
        },
        retries,
        emit,
    )
    .await?;
    let status = response.status();
    if matches!(status.as_u16(), 401 | 403) {
        return Err(AppError::PermissionDenied(format!(
            "HTTP {status}. Check the API key and model access."
        )));
    }
    if status.as_u16() == 429 {
        let delay = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok());
        return Err(AppError::Unavailable(format!(
            "HTTP 429 rate or quota limit. Retry-After seconds: {}",
            delay.map_or_else(|| "unspecified".to_owned(), |seconds| seconds.to_string())
        )));
    }
    if !status.is_success() {
        return Err(AppError::Process(format!("HTTP agent returned {status}")));
    }
    let Some(filter) = filter.as_mut() else {
        return read_response(response, mapping, emit).await;
    };
    let result = read_response(response, mapping, &mut |event| filter.emit(event, emit)).await;
    filter.finish(emit);
    result.map_err(|error| match error {
        AppError::Process(message) => AppError::Process(filter.redact(&message)),
        other => other,
    })
}

// Redact the credential belonging to this request before publishing provider output.
struct CredentialFilter {
    forms: Vec<String>,
    pending: String,
}

impl CredentialFilter {
    fn new(token: &str) -> Self {
        let encoded =
            percent_encoding::utf8_percent_encode(token, percent_encoding::NON_ALPHANUMERIC)
                .to_string();
        let mut forms = vec![token.to_owned()];
        if encoded != token {
            forms.push(encoded);
        }
        Self {
            forms,
            pending: String::new(),
        }
    }

    fn redact(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for form in &self.forms {
            text = text.replace(form, "[redacted]");
        }
        text
    }

    fn redact_json(&self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.redact(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.redact_json(item)),
            Value::Object(entries) => {
                for (key, mut item) in std::mem::take(entries) {
                    self.redact_json(&mut item);
                    entries.insert(self.redact(&key), item);
                }
            }
            _ => {}
        }
    }

    fn emit(&mut self, mut event: ParsedAgentLine, emit: &mut impl FnMut(ParsedAgentLine)) {
        use ParsedAgentLine::*;
        match &mut event {
            TextDelta(text) => {
                self.pending.push_str(text);
                let clean = self.redact(&self.pending);
                self.pending.clear();
                // Hold only a trailing prefix that could become a complete credential.
                let boundary = clean
                    .char_indices()
                    .find(|(at, _)| {
                        self.forms
                            .iter()
                            .any(|form| form.starts_with(&clean[*at..]))
                    })
                    .map_or(clean.len(), |(at, _)| at);
                self.pending.push_str(&clean[boundary..]);
                text.clear();
                text.push_str(&clean[..boundary]);
                if text.is_empty() {
                    return;
                }
            }
            AssistantMessage(text)
            | ToolCall(text)
            | ToolResult(text)
            | Progress(text)
            | Log(text)
            | SessionId(text)
            | AwaitingPermission(text)
            | PermissionDenied(text)
            | Error(text) => *text = self.redact(text),
            Approval { id, detail } => {
                *id = self.redact(id);
                *detail = self.redact(detail);
            }
            Usage(value) => self.redact_json(value),
            Reconnecting(_) | Recovering => {}
        }
        emit(event);
    }

    fn finish(&mut self, emit: &mut impl FnMut(ParsedAgentLine)) {
        if !self.pending.is_empty() {
            emit(ParsedAgentLine::TextDelta(std::mem::take(
                &mut self.pending,
            )));
        }
    }
}

fn pooled_client() -> AppResult<&'static reqwest::Client> {
    static CLIENT: std::sync::OnceLock<Result<reqwest::Client, String>> =
        std::sync::OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(30))
                .pool_idle_timeout(Duration::from_secs(60))
                .pool_max_idle_per_host(2)
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| AppError::Process(e.clone()))
}

// Never replay a POST after delivery is possible, even on HTTP 503 or a lost response.
fn transient_connect(error: &reqwest::Error) -> bool {
    use std::error::Error;
    use std::io::ErrorKind::*;
    if !error.is_connect() {
        return false;
    }
    if error.is_timeout() {
        return true;
    }
    let mut source = error.source();
    while let Some(e) = source {
        if let Some(io) = e.downcast_ref::<std::io::Error>() {
            return matches!(
                io.kind(),
                ConnectionRefused
                    | ConnectionReset
                    | TimedOut
                    | NetworkUnreachable
                    | HostUnreachable
            );
        }
        source = e.source();
    }
    false
}

async fn send_with_retry(
    build: impl Fn() -> reqwest::RequestBuilder,
    retries: u8,
    emit: &mut impl FnMut(ParsedAgentLine),
) -> AppResult<reqwest::Response> {
    let mut attempt = 0;
    loop {
        match build().send().await {
            Ok(response) => return Ok(response),
            Err(e) if attempt < retries.min(3) && transient_connect(&e) => {
                let delay = super::reconnect_delay(attempt);
                attempt += 1;
                emit(ParsedAgentLine::Reconnecting(attempt));
                tokio::time::sleep(delay).await;
            }
            Err(e) => return Err(AppError::Process(e.without_url().to_string())),
        }
    }
}

async fn read_response(
    mut response: reqwest::Response,
    mapping: Option<&crate::agents::manifest::ResponseMapping>,
    emit: &mut impl FnMut(ParsedAgentLine),
) -> AppResult<()> {
    let sse = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/event-stream"));
    let mut received = 0usize;
    let mut completed = false;
    let mut bytes = Vec::new();
    let mut event = String::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| AppError::Process(error.without_url().to_string()))?
    {
        bytes.extend_from_slice(&chunk);
        received = received.saturating_add(chunk.len());
        if received > 8 * 1024 * 1024 {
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
                        completed |= parse_payload(&event, true, mapping, emit)?;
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
        return parse_payload(&String::from_utf8_lossy(&bytes), false, mapping, emit).map(|_| ());
    }
    if !event.is_empty() && event != "[DONE]" {
        completed |= parse_payload(&event, true, mapping, emit)?;
    }
    if !bytes.is_empty()
        || (!completed && event != "[DONE]" && !mapping.is_some_and(|m| m.completion.is_none()))
    {
        return Err(AppError::Process(
            "HTTP stream disconnected before completion. Partial output retained.".into(),
        ));
    }
    Ok(())
}

fn parse_payload(
    body: &str,
    delta: bool,
    mapping: Option<&crate::agents::manifest::ResponseMapping>,
    emit: &mut impl FnMut(ParsedAgentLine),
) -> AppResult<bool> {
    let value: Value = serde_json::from_str(body)?;
    if let Some(mapping) = mapping {
        return Ok(super::declarative::normalize(&value, mapping, emit));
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
    Ok(value["choices"][0]["finish_reason"].is_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_credentials_split_across_provider_events() {
        let mut filter = CredentialFilter::new("canary/token");
        let mut output = String::new();
        let mut emit = |event| {
            if let ParsedAgentLine::TextDelta(text) | ParsedAgentLine::ToolResult(text) = event {
                output.push_str(&text);
            }
        };
        for chunk in ["Xin chào can", "ary/", "token, canary%2", "Ftoken."] {
            filter.emit(ParsedAgentLine::TextDelta(chunk.into()), &mut emit);
        }
        filter.emit(
            ParsedAgentLine::ToolResult(r#"{"key":"canary/token"}"#.into()),
            &mut emit,
        );
        filter.finish(&mut emit);
        assert_eq!(
            output,
            r#"Xin chào [redacted], [redacted].{"key":"[redacted]"}"#
        );
    }

    #[tokio::test]
    async fn refused_connection_is_bounded_and_lost_response_is_not_replayed() {
        let addr = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let url = format!("http://{addr}");
        let mut attempts = vec![];
        let client = pooled_client().unwrap();
        assert!(send_with_retry(|| client.post(&url), 1, &mut |ev| {
            if let ParsedAgentLine::Reconnecting(i) = ev {
                attempts.push(i);
            }
        })
        .await
        .is_err());
        assert_eq!(attempts, [1]);

        let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 256];
            assert!(socket.read(&mut buf).await.unwrap() > 0);
        });
        assert!(
            send_with_retry(|| client.post(&url), 3, &mut |_| panic!("replayed POST"))
                .await
                .is_err()
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn response_timeout_after_delivery_never_retries_the_post() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 256];
            assert!(socket.read(&mut buf).await.unwrap() > 0);
            // Keep the connection open past the request deadline.
            tokio::time::sleep(Duration::from_millis(500)).await;
        });
        let client = pooled_client().unwrap();
        let result = send_with_retry(
            || client.post(&url).timeout(Duration::from_millis(200)),
            3,
            &mut |_| panic!("replayed POST after response timeout"),
        )
        .await;
        assert!(result.is_err());
        server.await.unwrap();
    }

    #[tokio::test]
    async fn truncated_sse_keeps_partial_output_and_reports_failure() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 1024];
            socket.read(&mut buf).await.unwrap();
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\n").await.unwrap();
        });
        let response = pooled_client().unwrap().post(url).send().await.unwrap();
        let mut text = String::new();
        let result = read_response(response, None, &mut |ev| {
            if let ParsedAgentLine::TextDelta(delta) = ev {
                text.push_str(&delta);
            }
        })
        .await;
        assert!(result.is_err());
        assert_eq!(text, "hello");
        server.await.unwrap();
    }
}
