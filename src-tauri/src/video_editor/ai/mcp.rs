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
            let mut tools: Vec<serde_json::Value> = list_tool_definitions(db)
                .into_iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": format!("{} [{} | available={}]", t.description, t.permission, t.available),
                        "inputSchema": t.input_schema
                    })
                })
                .collect();
            tools.extend(crate::tts::tools::tts_and_subtitle_tool_definitions());
            tools.extend(crate::audio_studio::agent_bridge::audio_tool_definitions());
            tools.extend(crate::agents::broker_media::media_tool_definitions());
            Ok(json!({ "tools": tools }))
        }
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(json!({}));
            let tool_name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let call_res = if tool_name.starts_with("audio.") {
                let app_paths = crate::paths::AppPaths::resolve().or_else(|_| {
                    let base = db.paths.root_data_dir.parent().unwrap_or(&db.paths.root_data_dir);
                    crate::paths::AppPaths::from_roots(base.to_path_buf(), base.join("config"))
                });
                match app_paths {
                    Ok(app_paths) => {
                        let paths = std::sync::Arc::new(app_paths);
                        match crate::db::Database::open_for_tools(&paths) {
                            Ok(app_db) => {
                                let ctx = crate::audio_studio::agent_bridge::AudioToolContext {
                                    db: std::sync::Arc::new(app_db),
                                    secrets: std::sync::Arc::new(crate::paths::SecretStore::new(paths.secrets_path.clone())),
                                    tts: std::sync::Arc::new(crate::tts::TtsManager::new(&paths.data_dir)),
                                    audio: std::sync::Arc::new(crate::audio_studio::AudioStudioManager::new()),
                                    paths,
                                };
                                crate::audio_studio::agent_bridge::invoke_audio_tool(&ctx, tool_name, &args)
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Err(e) => Err(e),
                }
            } else if tool_name.starts_with("tts.") || tool_name.starts_with("subtitle.") {
                let app_paths = crate::paths::AppPaths::resolve().or_else(|_| {
                    let base = db.paths.root_data_dir.parent().unwrap_or(&db.paths.root_data_dir);
                    crate::paths::AppPaths::from_roots(base.to_path_buf(), base.join("config"))
                });
                match app_paths {
                    Ok(app_paths) => {
                        let paths = std::sync::Arc::new(app_paths);
                        match crate::db::Database::open_for_tools(&paths) {
                            Ok(app_db) => {
                                let ctx = crate::tts::tools::TtsToolContext {
                                    db: std::sync::Arc::new(app_db),
                                    secrets: std::sync::Arc::new(crate::paths::SecretStore::new(paths.secrets_path.clone())),
                                    tts: std::sync::Arc::new(crate::tts::TtsManager::new(&paths.data_dir)),
                                    paths,
                                };
                                crate::tts::tools::invoke_tts_or_subtitle_tool(&ctx, tool_name, &args)
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Err(e) => Err(e),
                }
            } else if tool_name.starts_with("media.") || tool_name.starts_with("web.") {
                let app_paths = crate::paths::AppPaths::resolve().or_else(|_| {
                    let base = db.paths.root_data_dir.parent().unwrap_or(&db.paths.root_data_dir);
                    crate::paths::AppPaths::from_roots(base.to_path_buf(), base.join("config"))
                });
                match app_paths {
                    Ok(app_paths) => {
                        let paths = std::sync::Arc::new(app_paths);
                        match crate::db::Database::open_for_tools(&paths) {
                            Ok(app_db) => {
                                let ctx = crate::audio_studio::agent_bridge::AudioToolContext {
                                    db: std::sync::Arc::new(app_db),
                                    secrets: std::sync::Arc::new(crate::paths::SecretStore::new(paths.secrets_path.clone())),
                                    tts: std::sync::Arc::new(crate::tts::TtsManager::new(&paths.data_dir)),
                                    audio: std::sync::Arc::new(crate::audio_studio::AudioStudioManager::new()),
                                    paths,
                                };
                                crate::agents::broker_media::invoke_media_tool(&ctx, Some(db), tool_name, &args)
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Err(e) => Err(e),
                }
            } else {
                invoke_tool(db, tool_name, &args)
            };
            match call_res {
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

        assert!(tools.iter().any(|t| t["name"] == "tts.list_providers"));
        assert!(tools.iter().any(|t| t["name"] == "subtitle.extract_spoken_text"));
        assert!(tools.iter().any(|t| t["name"] == "media.search_images"));
        assert!(tools.iter().any(|t| t["name"] == "media.download"));
        assert!(tools.iter().any(|t| t["name"] == "media.insert_into_timeline"));
        let tts_call = handle_mcp_request(&db, r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"subtitle.extract_spoken_text","arguments":{"text":"{\\pos(10,20)\\kf40}Xin {\\c&H00FFFF&}chào"}}}"#).unwrap();
        assert_eq!(tts_call["result"]["isError"], false, "tts_call={tts_call}");
        assert!(tts_call["result"]["content"][0]["text"].as_str().unwrap().contains("Xin chào"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
