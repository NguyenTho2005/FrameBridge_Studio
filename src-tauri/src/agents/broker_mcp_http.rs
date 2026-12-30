//! Per-run ephemeral loopback Streamable-HTTP MCP server exposing FrameBridge's
//! in-process Universal Tool Broker to ACP agents (Antigravity, OpenCode, Gemini CLI,
//! xKCode, custom ACP) and MCP-capable CLI agents (Claude Code, custom CLI).
//!
//! Security properties:
//! - Binds strictly to `127.0.0.1:0` (never exposed on LAN/public interfaces).
//! - Requires a fresh random per-run Bearer token compared in constant time (`401` otherwise).
//! - Rejects unexpected `Host` headers (`403`) to block DNS rebinding attacks.
//! - Caps incoming JSON-RPC request bodies at 512 KiB (`413`).
//! - Shuts down immediately when dropped at the end of the agent run (zero idle RAM/ports).
use super::{
    adapters::ParsedAgentLine,
    runner::AgentRunManager,
    tool_broker::{self, ToolBroker},
};
use crate::audio_studio::agent_bridge::AudioToolContext;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    body::{Bytes, Incoming},
    header::{AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE, HOST},
    server::conn::http1,
    service::service_fn,
    Method, Request, Response, StatusCode,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{json, Value};
use std::{
    convert::Infallible,
    net::{Ipv4Addr, TcpListener},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::sync::{mpsc, watch, Semaphore};
use uuid::Uuid;

const MAX_MCP_BODY_BYTES: usize = 512 * 1024;

pub(crate) struct BrokerHttpContext {
    pub audio: AudioToolContext,
    pub project_id: String,
    pub project_root: PathBuf,
    pub engine_id: String,
    pub allow_write: bool,
    pub full_access: bool,
    pub session_id: String,
    pub run_id: String,
    pub manager: Arc<AgentRunManager>,
    pub events_tx: mpsc::UnboundedSender<ParsedAgentLine>,
}

pub(crate) struct BrokerMcpHttpServer {
    pub url: String,
    pub token: String,
    shutdown: Option<watch::Sender<bool>>,
}

impl Drop for BrokerMcpHttpServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(true);
        }
    }
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn json_response(status: StatusCode, value: &Value) -> Response<Full<Bytes>> {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json")
        .header(CONTENT_LENGTH, body.len().to_string())
        .body(Full::new(Bytes::from(body)))
        .expect("mcp json response")
}

fn empty_response(status: StatusCode) -> Response<Full<Bytes>> {
    Response::builder()
        .status(status)
        .header(CONTENT_LENGTH, "0")
        .body(Full::new(Bytes::new()))
        .expect("mcp empty response")
}

impl BrokerMcpHttpServer {
    pub fn start(ctx: BrokerHttpContext) -> std::io::Result<Self> {
        let std_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        std_listener.set_nonblocking(true)?;
        let port = std_listener.local_addr()?.port();
        let url = format!("http://127.0.0.1:{port}/mcp");
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let expected_auth = format!("Bearer {token}");
        let allowed_hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let ctx = Arc::new(ctx);

        tokio::spawn(async move {
            let Ok(listener) = tokio::net::TcpListener::from_std(std_listener) else {
                return;
            };
            let limit = Arc::new(Semaphore::new(16));
            loop {
                tokio::select! {
                    _ = async { let _ = shutdown_rx.wait_for(|v| *v).await; } => break,
                    accepted = listener.accept() => {
                        let Ok((socket, _)) = accepted else { break };
                        let Ok(permit) = limit.clone().try_acquire_owned() else { continue };
                        let ctx = Arc::clone(&ctx);
                        let expected_auth = expected_auth.clone();
                        let allowed_hosts = allowed_hosts.clone();
                        let mut conn_shutdown = shutdown_rx.clone();
                        tokio::spawn(async move {
                            let _permit = permit;
                            let service = service_fn(move |req: Request<Incoming>| {
                                let ctx = Arc::clone(&ctx);
                                let expected_auth = expected_auth.clone();
                                let allowed_hosts = allowed_hosts.clone();
                                async move {
                                    Ok::<_, Infallible>(
                                        handle_request(req, &ctx, &expected_auth, &allowed_hosts).await,
                                    )
                                }
                            });
                            let conn = http1::Builder::new()
                                .timer(TokioTimer::new())
                                .header_read_timeout(Duration::from_secs(10))
                                .keep_alive(true)
                                .serve_connection(TokioIo::new(socket), service);
                            tokio::select! {
                                _ = async { let _ = conn_shutdown.wait_for(|v| *v).await; } => {}
                                _ = conn => {}
                            }
                        });
                    }
                }
            }
        });

        Ok(Self {
            url,
            token,
            shutdown: Some(shutdown_tx),
        })
    }

    pub fn mcp_config_json(&self) -> Value {
        json!({
            "mcpServers": {
                "framebridge": {
                    "type": "http",
                    "url": self.url,
                    "headers": {
                        "Authorization": format!("Bearer {}", self.token)
                    }
                }
            }
        })
    }

    pub fn acp_mcp_server_entry(&self) -> Value {
        json!({
            "type": "http",
            "name": "framebridge",
            "url": self.url,
            "headers": [
                { "name": "Authorization", "value": format!("Bearer {}", self.token) }
            ]
        })
    }
}

async fn handle_request(
    req: Request<Incoming>,
    ctx: &BrokerHttpContext,
    expected_auth: &str,
    allowed_hosts: &[String; 2],
) -> Response<Full<Bytes>> {
    // 1. Validate Host header strictly against loopback authority (blocks DNS rebinding).
    let host_ok = req
        .headers()
        .get(HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| allowed_hosts.iter().any(|allowed| allowed == h));
    if !host_ok {
        return empty_response(StatusCode::FORBIDDEN);
    }

    // 2. Constant-time Bearer token authentication on every request.
    let auth_ok = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| ct_eq(h.as_bytes(), expected_auth.as_bytes()));
    if !auth_ok {
        return empty_response(StatusCode::UNAUTHORIZED);
    }

    if req.uri().path() != "/mcp" {
        return empty_response(StatusCode::NOT_FOUND);
    }

    match *req.method() {
        Method::GET => return empty_response(StatusCode::METHOD_NOT_ALLOWED),
        Method::DELETE => return empty_response(StatusCode::OK),
        Method::POST => {}
        _ => return empty_response(StatusCode::METHOD_NOT_ALLOWED),
    }

    // 3. Enforce bounded request body (512 KiB).
    let collected = match Limited::new(req.into_body(), MAX_MCP_BODY_BYTES).collect().await {
        Ok(c) => c.to_bytes(),
        Err(_) => return empty_response(StatusCode::PAYLOAD_TOO_LARGE),
    };
    let rpc: Value = match serde_json::from_slice(&collected) {
        Ok(v) => v,
        Err(_) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                &json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Invalid JSON"}}),
            );
        }
    };

    let method = rpc.get("method").and_then(Value::as_str).unwrap_or("");
    let id = rpc.get("id").cloned();
    if id.is_none() || method.starts_with("notifications/") {
        return empty_response(StatusCode::ACCEPTED);
    }
    let id = id.unwrap();

    let payload = match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2025-03-26",
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": {
                    "name": "framebridge-broker",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        }),
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
        "tools/list" => {
            let tools: Vec<Value> = tool_broker::definitions_for_scope(ctx.allow_write)
                .into_iter()
                .map(|t| {
                    json!({
                        "name": t["name"],
                        "description": t["description"],
                        "inputSchema": t["inputSchema"],
                    })
                })
                .collect();
            json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": tools } })
        }
        "tools/call" => {
            let params = rpc.get("params").cloned().unwrap_or_else(|| json!({}));
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let _ = ctx
                .events_tx
                .send(ParsedAgentLine::ToolCall(format!("framebridge:{tool_name}")));
            let broker = ToolBroker {
                audio: &ctx.audio,
                project_id: &ctx.project_id,
                project_root: &ctx.project_root,
                engine_id: &ctx.engine_id,
                allow_audio_output: ctx.allow_write,
                full_access: ctx.full_access,
                session_id: &ctx.session_id,
            };
            let events_tx = ctx.events_tx.clone();
            let res = broker
                .call(tool_name, &arguments, &ctx.manager, &ctx.run_id, |aid, detail| {
                    let _ = events_tx.send(ParsedAgentLine::Approval { id: aid, detail });
                })
                .await;
            let _ = ctx
                .events_tx
                .send(ParsedAgentLine::ToolResult(format!("framebridge:{tool_name}")));
            match res {
                Ok(val) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&val).unwrap_or_default()
                        }],
                        "isError": false
                    }
                }),
                Err(err) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": err.to_string() }],
                        "isError": true
                    }
                }),
            }
        }
        other => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("Method not found: {other}") }
        }),
    };
    json_response(StatusCode::OK, &payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db::Database, paths::AppPaths, paths::SecretStore, tts::TtsManager, audio_studio::AudioStudioManager};

    fn test_ctx(allow_write: bool) -> (std::path::PathBuf, BrokerHttpContext, mpsc::UnboundedReceiver<ParsedAgentLine>) {
        let base = std::env::temp_dir().join(format!("fb_mcp_http_{}", Uuid::new_v4()));
        let paths = Arc::new(AppPaths::from_roots(base.join("data"), base.join("config")).unwrap());
        let db = Arc::new(Database::open_for_tools(&paths).unwrap());
        let secrets = Arc::new(SecretStore::new(paths.secrets_path.clone()));
        let tts = Arc::new(TtsManager::new(&paths.data_dir));
        let audio = Arc::new(AudioStudioManager::new());
        let project_root = base.join("project");
        std::fs::create_dir_all(&project_root).unwrap();
        let (tx, rx) = mpsc::unbounded_channel();
        let ctx = BrokerHttpContext {
            audio: AudioToolContext { db, paths, secrets, tts, audio },
            project_id: "proj-1".into(),
            project_root,
            engine_id: "hyperframes".into(),
            allow_write,
            full_access: false,
            session_id: "sess-1".into(),
            run_id: "run-1".into(),
            manager: Arc::new(AgentRunManager::default()),
            events_tx: tx,
        };
        (base, ctx, rx)
    }

    #[tokio::test]
    async fn enforces_bearer_host_size_and_serves_scoped_tools() {
        let (base, ctx, _rx) = test_ctx(false);
        let server = BrokerMcpHttpServer::start(ctx).unwrap();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();

        // Missing Bearer -> 401
        let r = client
            .post(&server.url)
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);

        // Wrong Bearer -> 401
        let r = client
            .post(&server.url)
            .bearer_auth("wrong-token")
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);

        // Bad Host header -> 403
        let r = client
            .post(&server.url)
            .header(HOST, "evil.example.com")
            .bearer_auth(&server.token)
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN);

        // Oversized body (> 512 KiB) -> 413
        let big = "a".repeat(MAX_MCP_BODY_BYTES + 1024);
        let r = client
            .post(&server.url)
            .bearer_auth(&server.token)
            .body(big)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::PAYLOAD_TOO_LARGE);

        // Valid initialize + server/discover fallback + tools/list + read-only tool call
        let init: Value = client
            .post(&server.url)
            .bearer_auth(&server.token)
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "framebridge-broker");

        let disc: Value = client
            .post(&server.url)
            .bearer_auth(&server.token)
            .json(&json!({"jsonrpc":"2.0","id":2,"method":"server/discover"}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(disc["error"]["code"], -32601);

        let list: Value = client
            .post(&server.url)
            .bearer_auth(&server.token)
            .json(&json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 14);
        assert!(tools.iter().any(|t| t["name"] == "framebridge_media_search"));
        assert!(tools.iter().any(|t| t["name"] == "framebridge_discover_skills"));
        assert!(tools.iter().any(|t| t["name"] == "framebridge_load_skill"));
        assert!(!tools.iter().any(|t| t["name"] == "framebridge_media_download"));
        assert!(!tools.iter().any(|t| t["name"] == "framebridge_render_video"));

        let call: Value = client
            .post(&server.url)
            .bearer_auth(&server.token)
            .json(&json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"framebridge_audio_models","arguments":{}}}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(call["result"]["isError"], false);

        // GET -> 405
        let g = client
            .get(&server.url)
            .bearer_auth(&server.token)
            .send()
            .await
            .unwrap();
        assert_eq!(g.status(), StatusCode::METHOD_NOT_ALLOWED);

        let url = server.url.clone();
        drop(server);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(client.post(&url).send().await.is_err());

        let _ = std::fs::remove_dir_all(base);
    }
}
