//! Portable adapter configuration. Secrets stay in the local SecretStore.
use crate::{
    db::models::AgentProfile,
    error::{AppError, AppResult},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterManifest {
    pub version: u32,
    pub name: String,
    pub transport: Transport,
    pub executable: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    pub endpoint: Option<String>,
    pub default_model: Option<String>,
    #[serde(default, flatten)]
    pub options: AdapterOptions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Cli,
    Rpc,
    Acp,
    Http,
    Pty,
}

impl Transport {
    pub fn kind(self) -> &'static str {
        match self {
            Self::Cli => "custom_cli",
            Self::Rpc => "custom_rpc",
            Self::Acp => "custom_acp",
            Self::Http => "custom_http",
            Self::Pty => "custom_pty",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentDeadlinePolicy {
    Standard,
    Extended,
    Adaptive,
    Custom,
    Unlimited,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterOptions {
    #[serde(default)]
    pub version_args: Vec<String>,
    #[serde(default)]
    pub auth_args: Vec<String>,
    #[serde(default)]
    pub models_args: Vec<String>,
    pub models_path: Option<String>,
    pub completion_path: Option<String>,
    /// Opt in to OpenAI-compatible image_url parts for selected raster images.
    #[serde(default)]
    pub http_image_input: bool,
    pub session_arg: Option<String>,
    pub model_arg: Option<String>,
    pub working_directory: Option<String>,
    pub input_mode: Option<String>,
    pub output: Option<OutputFormat>,
    pub timeout_seconds: Option<u64>,
    /// Additional attempts before HTTP delivery or during ACP initialization (0 disables, maximum 3).
    pub connect_retries: Option<u8>,
    pub deadline_policy: Option<AgentDeadlinePolicy>,
    /// Map child environment variable names to variables in the app's environment.
    #[serde(default)]
    pub environment: BTreeMap<String, String>,
    /// Optional CLI arguments used to forward each attachment path. Use the `{attachment}`
    /// placeholder (for example `["--image", "{attachment}"]`). When present, a custom CLI
    /// adapter declares real image attachment transport.
    #[serde(default)]
    pub attachment_args: Vec<String>,
    /// Optional CLI flag (e.g. `"--mcp-config"`) that receives a temporary 0600 JSON MCP config
    /// pointing to FrameBridge's ephemeral loopback HTTP MCP broker.
    #[serde(default)]
    pub mcp_config_flag: Option<String>,
    #[serde(default)]
    pub compatible_skills: Vec<String>,
    #[serde(default)]
    pub terminal_args: Vec<String>,
    #[serde(default)]
    pub modifies_files: bool,
    pub response: Option<ResponseMapping>,
    pub rpc: Option<RpcMapping>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    Text,
    Json,
    Ndjson,
    Sse,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResponseMapping {
    pub text: Option<String>,
    pub delta: Option<String>,
    pub session: Option<String>,
    pub error: Option<String>,
    pub usage: Option<String>,
    pub tool_call: Option<String>,
    pub tool_result: Option<String>,
    pub progress: Option<String>,
    pub permission: Option<String>,
    pub completion: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RpcMapping {
    pub method: String,
    #[serde(default)]
    pub params: Value,
    /// Optional JSON-RPC notification carrying events after the response.
    pub event_method: Option<String>,
    /// The adapter accepts FrameBridge tool discovery and call requests during a streaming run.
    #[serde(default)]
    pub tool_broker: bool,
    pub initialize_method: Option<String>,
    #[serde(default)]
    pub initialize_params: Value,
    pub initialized_notification: Option<String>,
    pub models_method: Option<String>,
}

impl AdapterManifest {
    pub fn parse(input: &str) -> AppResult<Self> {
        if input.len() > 64 * 1024 {
            return Err(AppError::Validation(
                "Adapter manifest exceeds 64 KiB".into(),
            ));
        }
        let manifest: Self = serde_json::from_str(input)?;
        if manifest.version != 1 || manifest.name.trim().is_empty() {
            return Err(AppError::Validation(
                "Provide a named version 1 manifest".into(),
            ));
        }
        let options = &manifest.options;
        if manifest.transport == Transport::Http {
            crate::agents::adapters::custom_http::endpoint(
                manifest.endpoint.as_deref().unwrap_or_default(),
                options.models_path.as_deref().unwrap_or("models"),
            )?;
        } else if manifest
            .executable
            .as_deref()
            .is_none_or(|name| name.trim().is_empty())
        {
            return Err(AppError::Validation(
                "Choose an executable for this adapter".into(),
            ));
        }
        if manifest.transport == Transport::Rpc
            && options.rpc.as_ref().is_none_or(|rpc| {
                rpc.method.trim().is_empty()
                    || options.response.is_none()
                    || (rpc.tool_broker && rpc.event_method.is_none())
                    || (rpc.event_method.is_some()
                        && options
                            .response
                            .as_ref()
                            .is_none_or(|response| response.completion.is_none()))
            })
        {
            return Err(AppError::Validation("RPC adapters require a method and response mapping. Streaming RPC also requires a completion pointer.".into()));
        }
        if let Some(mode) = &options.input_mode {
            if !matches!(mode.as_str(), "arg" | "stdin" | "prompt_file" | "sse") {
                return Err(AppError::Validation("Unknown prompt input mode".into()));
            }
        }
        if let Some(flag) = &options.mcp_config_flag {
            if flag.trim().is_empty() || !flag.starts_with('-') || flag.chars().any(char::is_whitespace) {
                return Err(AppError::Validation(
                    "mcpConfigFlag must be a single CLI flag starting with '-'".into(),
                ));
            }
        }
        Ok(manifest)
    }

    pub fn apply_to(&self, profile: &mut AgentProfile) {
        profile.name = self.name.clone();
        profile.adapter_kind = self.transport.kind().into();
        profile.executable_path = self.executable.clone();
        profile.args = self.args.clone();
        profile.endpoint_url = self.endpoint.clone();
        profile.default_model = self.default_model.clone();
        profile.model_arg_flag = self.options.model_arg.clone();
        profile.working_dir_override = self.options.working_directory.clone();
        profile.timeout_secs = self.options.timeout_seconds.unwrap_or(300).clamp(15, 86_400);
        profile.input_mode = self
            .options
            .input_mode
            .clone()
            .unwrap_or_else(|| "arg".into());
        profile.deadline_policy = self.options.deadline_policy;
        profile.adapter_options = Some(self.options.clone());
    }

    pub fn from_profile(profile: &AgentProfile) -> AppResult<Self> {
        let transport = match profile.adapter_kind.as_str() {
            "custom_cli" => Transport::Cli,
            "custom_rpc" => Transport::Rpc,
            "custom_acp" => Transport::Acp,
            "custom_http" => Transport::Http,
            "custom_pty" => Transport::Pty,
            _ => {
                return Err(AppError::Validation(
                    "Built-in adapters are distributed with FrameBridge".into(),
                ))
            }
        };
        let mut options = profile.adapter_options.clone().unwrap_or_default();
        options.input_mode = Some(profile.input_mode.clone());
        options.model_arg = profile.model_arg_flag.clone();
        options.working_directory = profile.working_dir_override.clone();
        options.timeout_seconds = Some(profile.timeout_secs);
        options.deadline_policy = profile.deadline_policy;
        Ok(Self {
            version: 1,
            name: profile.name.clone(),
            transport,
            executable: profile.executable_path.clone(),
            args: profile.args.clone(),
            endpoint: profile.endpoint_url.clone(),
            default_model: profile.default_model.clone(),
            options,
        })
    }
}
