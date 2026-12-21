//! On-demand stdio JSON-RPC 2.0 MCP server and CLI bridge for the Universal Editor Tool API.
//! Enables any MCP-compatible, PTY, or custom CLI agent to inspect and edit real NLE projects.
use crate::video_editor::storage::NleDatabase;
use crate::video_editor::tools::{invoke_tool, list_tool_definitions};
use serde_json::json;
use std::io::{self, BufRead, Write};

pub fn handle_mcp_request(db: &NleDatabase, raw_line: &str) -> Option<serde_json::Value> {
    let req: serde_json::Value = serde_json::from_str(raw_line).ok()?;
    let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let id = req.get("id").cloned();

    // Notifications have no id and expect no response
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "framebridge-nle-editor",
                "version": env!("CARGO_PKG_VERSION")
            }
        })),
        "tools/list" => {
            let tools: Vec<serde_json::Value> = list_tool_definitions(db)
                .into_iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": format!("{} [{} | available={}]", t.description, t.permission, t.available),
                        "inputSchema": t.input_schema
                    })
                })
                .collect();
            Ok(json!({ "tools": tools }))
        }
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(json!({}));
            let tool_name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match invoke_tool(db, tool_name, &args) {
                Ok(val) => Ok(json!({
                    "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }],
                    "isError": false
                })),
                Err(e) => Ok(json!({
                    "content": [{ "type": "text", "text": e.to_string() }],
                    "isError": true
                })),
            }
        }
        other => Err((-32601, format!("Method not found: {other}"))),
    };

    Some(match result {
        Ok(res) => json!({ "jsonrpc": "2.0", "id": id, "result": res }),
        Err((code, msg)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg } }),
    })
}

pub fn run_stdio_mcp_server(db: &NleDatabase) {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines().map_while(Result::ok) {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(resp) = handle_mcp_request(db, &line) {
            let _ = writeln!(out, "{resp}");
            let _ = out.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_editor::security::NlePaths;

    #[test]
    fn mcp_handles_initialize_tools_list_and_tools_call() {
        let tmp = std::env::temp_dir().join(format!("fb_mcp_{}", uuid::Uuid::new_v4()));
        let paths = NlePaths::from_roots(tmp.join("data"), tmp.join("cache")).unwrap();
        let db = NleDatabase::open(paths).unwrap();

        let init = handle_mcp_request(&db, r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "framebridge-nle-editor");

        let list = handle_mcp_request(&db, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert!(tools.len() >= 80, "expected >= 80 editor tools, got {}", tools.len());

        let call = handle_mcp_request(&db, r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"editor.list_effects","arguments":{}}}"#).unwrap();
        assert_eq!(call["result"]["isError"], false);
        assert!(call["result"]["content"][0]["text"].as_str().unwrap().contains("gaussianBlur"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
