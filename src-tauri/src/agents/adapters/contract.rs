use crate::{agents::manifest::OutputFormat, db::models::AgentProfile};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Cli,
    Rpc,
    Http,
    Pty,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub installation_discovery: bool,
    pub version_detection: bool,
    pub authentication_check: bool,
    pub model_discovery: bool,
    pub model_selection: bool,
    pub sessions: bool,
    pub streaming: bool,
    pub structured_events: bool,
    pub tool_execution: bool,
    pub file_modification: bool,
    pub cancellation: bool,
    pub permission_handling: bool,
    pub token_usage: bool,
    pub reasoning_effort: bool,
    pub interactive_terminal: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterContract {
    pub transport: Transport,
    pub capabilities: Capabilities,
}

impl AdapterContract {
    pub fn for_profile(profile: &AgentProfile) -> Self {
        let kind = profile.adapter_kind.as_str();
        let opts = profile.adapter_options.as_ref();
        let builtin = matches!(
            kind,
            "opencode" | "codex" | "agy" | "xkiro" | "claude" | "gemini"
        );
        let codex_rpc = kind == "codex" && profile.args.is_empty();
        let transport = match kind {
            "codex" if codex_rpc => Transport::Rpc,
            "custom_rpc" => Transport::Rpc,
            "custom_http" => Transport::Http,
            "custom_pty" => Transport::Pty,
            _ => Transport::Cli,
        };
        let terminal = builtin
            || matches!(kind, "custom_cli" | "custom_pty")
            || opts.is_some_and(|o| !o.terminal_args.is_empty());
        let structured = (builtin && kind != "xkiro")
            || matches!(transport, Transport::Rpc | Transport::Http)
            || opts
                .and_then(|o| o.output)
                .is_some_and(|format| format != OutputFormat::Text);
        Self {
            transport,
            capabilities: Capabilities {
                installation_discovery: builtin,
                version_detection: !matches!(transport, Transport::Http),
                authentication_check: matches!(
                    kind,
                    "agy" | "codex" | "claude" | "xkiro" | "custom_http"
                ) || opts.is_some_and(|o| !o.auth_args.is_empty()),
                model_discovery: matches!(
                    kind,
                    "opencode" | "codex" | "agy" | "gemini" | "custom_http"
                ) || opts.is_some_and(|o| {
                    !o.models_args.is_empty()
                        || o.rpc
                            .as_ref()
                            .is_some_and(|rpc| rpc.models_method.is_some())
                }),
                model_selection: (builtin && kind != "xkiro")
                    || kind == "custom_http"
                    || profile.model_arg_flag.is_some()
                    || profile.args.iter().any(|arg| arg.contains("{model}"))
                    || opts
                        .and_then(|o| o.rpc.as_ref())
                        .is_some_and(|rpc| rpc.params.to_string().contains("\"{model}\"")),
                sessions: matches!(kind, "opencode" | "codex" | "agy" | "gemini" | "claude")
                    || opts.is_some_and(|o| {
                        o.session_arg.is_some()
                            || o.rpc
                                .as_ref()
                                .is_some_and(|rpc| rpc.params.to_string().contains("\"{session}\""))
                    }),
                streaming: match transport {
                    Transport::Pty => false,
                    Transport::Http => profile.input_mode == "sse",
                    Transport::Rpc => {
                        codex_rpc
                            || opts
                                .and_then(|o| o.rpc.as_ref())
                                .is_some_and(|rpc| rpc.event_method.is_some())
                    }
                    Transport::Cli => opts.and_then(|o| o.output) != Some(OutputFormat::Json),
                },
                structured_events: structured,
                tool_execution: builtin
                    || opts
                        .and_then(|o| o.response.as_ref())
                        .is_some_and(|r| r.tool_call.is_some()),
                file_modification: builtin
                    || opts.is_some_and(|o| o.modifies_files)
                    || (kind == "custom_cli" && opts.is_none()),
                cancellation: !matches!(transport, Transport::Pty),
                permission_handling: codex_rpc,
                token_usage: matches!(
                    kind,
                    "codex" | "agy" | "claude" | "gemini" | "opencode" | "custom_http"
                ) || opts
                    .and_then(|o| o.response.as_ref())
                    .is_some_and(|r| r.usage.is_some()),
                reasoning_effort: codex_rpc || kind == "agy",
                interactive_terminal: terminal,
            },
        }
    }
}
