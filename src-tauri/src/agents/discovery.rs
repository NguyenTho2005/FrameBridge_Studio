use crate::paths::{build_enriched_path, resolve_executable};
use serde::{Deserialize, Serialize};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilities {
    pub supports_model_discovery: bool,
    pub supports_sessions: bool,
    pub supports_streaming: bool,
    pub supports_permission_events: bool,
    pub supports_project_dir_flag: bool,
    pub supports_prompt_file: bool,
    pub supports_stdin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredAgent {
    pub adapter_kind: String,
    pub display_name: String,
    pub executable_name: String,
    pub executable_path: Option<String>,
    pub installed: bool,
    pub version: Option<String>,
    pub auth_status: String, // "authenticated" | "unauthenticated" | "unknown" | "not_applicable"
    pub auth_detail: Option<String>,
    pub integration_modes: Vec<String>,
    pub capabilities: AgentCapabilities,
    pub default_model_flag: Option<String>,
    pub notes: String,
}

struct BuiltinSpec {
    adapter_kind: &'static str,
    display_name: &'static str,
    binary_candidates: &'static [&'static str],
    integration_modes: &'static [&'static str],
    default_model_flag: Option<&'static str>,
    capabilities: AgentCapabilities,
    notes: &'static str,
}

const BUILTIN_SPECS: &[BuiltinSpec] = &[
    BuiltinSpec {
        adapter_kind: "opencode",
        display_name: "OpenCode",
        binary_candidates: &["opencode"],
        integration_modes: &["cli-json", "interactive-pty"],
        default_model_flag: Some("-m"),
        capabilities: AgentCapabilities {
            supports_model_discovery: true,
            supports_sessions: true,
            supports_streaming: true,
            supports_permission_events: true,
            supports_project_dir_flag: false,
            supports_prompt_file: true,
            supports_stdin: true,
        },
        notes: "Supports `opencode models`, `opencode run --format json`, and session continuation.",
    },
    BuiltinSpec {
        adapter_kind: "codex",
        display_name: "Codex CLI",
        binary_candidates: &["codex"],
        integration_modes: &["app-server", "cli-jsonl", "interactive-pty"],
        default_model_flag: Some("-m"),
        capabilities: AgentCapabilities {
            supports_model_discovery: true,
            supports_sessions: true,
            supports_streaming: true,
            supports_permission_events: true,
            supports_project_dir_flag: true,
            supports_prompt_file: false,
            supports_stdin: true,
        },
        notes: "Discovers models using app-server model/list. Codex exec provides a CLI fallback.",
    },
    BuiltinSpec {
        adapter_kind: "claude",
        display_name: "Claude Code",
        binary_candidates: &["claude"],
        integration_modes: &["cli-stream-json", "interactive-pty"],
        default_model_flag: Some("--model"),
        capabilities: AgentCapabilities {
            supports_model_discovery: false,
            supports_sessions: true,
            supports_streaming: true,
            supports_permission_events: true,
            supports_project_dir_flag: true,
            supports_prompt_file: false,
            supports_stdin: true,
        },
        notes: "Uses `claude -p <prompt> --output-format stream-json --add-dir <dir>`. Supports manual model IDs or agent default.",
    },
    BuiltinSpec {
        adapter_kind: "gemini",
        display_name: "Gemini CLI",
        binary_candidates: &["gemini"],
        integration_modes: &["cli-stream-json", "interactive-pty"],
        default_model_flag: Some("-m"),
        capabilities: AgentCapabilities {
            supports_model_discovery: true,
            supports_sessions: true,
            supports_streaming: true,
            supports_permission_events: true,
            supports_project_dir_flag: true,
            supports_prompt_file: false,
            supports_stdin: true,
        },
        notes: "Supports `gemini --list-models` and `gemini -p <prompt> -o stream-json`.",
    },
    BuiltinSpec {
        adapter_kind: "agy",
        display_name: "Antigravity CLI",
        binary_candidates: &["agy"],
        integration_modes: &["cli-stream-json", "interactive-pty"],
        default_model_flag: Some("--model"),
        capabilities: AgentCapabilities {
            supports_model_discovery: true,
            supports_sessions: true,
            supports_streaming: true,
            supports_permission_events: true,
            supports_project_dir_flag: true,
            supports_prompt_file: false,
            supports_stdin: true,
        },
        notes: "Uses `agy -p <prompt> --output-format stream-json --add-dir <dir>`. Discovers models with agy models and checks login status.",
    },
    BuiltinSpec {
        adapter_kind: "xkiro",
        display_name: "Xkiro Code",
        binary_candidates: &["xkcode"],
        integration_modes: &["cli-text", "interactive-pty"],
        default_model_flag: None,
        capabilities: AgentCapabilities {
            supports_model_discovery: false,
            supports_sessions: false,
            supports_streaming: true,
            supports_permission_events: false,
            supports_project_dir_flag: false,
            supports_prompt_file: false,
            supports_stdin: false,
        },
        notes: "One-shot xkcode -p runs with the agent default. Use /model in the terminal.",
    },
];

pub fn discover_installed_agents() -> Vec<DiscoveredAgent> {
    // Ensure enriched PATH is initialized once before spawning parallel probes
    let _ = crate::paths::build_enriched_path();

    let mut results: Vec<DiscoveredAgent> = std::thread::scope(|s| {
        let handles: Vec<_> = BUILTIN_SPECS
            .iter()
            .map(|spec| {
                s.spawn(move || {
                    let mut found_path: Option<PathBuf> = None;
                    let mut found_name = spec.binary_candidates[0].to_string();
                    for cand in spec.binary_candidates {
                        if let Some(p) = resolve_executable(cand) {
                            found_path = Some(p);
                            found_name = (*cand).to_string();
                            break;
                        }
                    }

                    let (version, auth_status, auth_detail) = match &found_path {
                        Some(bin) => {
                            let ver = probe_version(bin);
                            let (auth, detail) = probe_auth_status(spec.adapter_kind, bin);
                            (ver, auth, detail)
                        }
                        None => (
                            None,
                            "unknown".to_string(),
                            Some("Executable not found in enriched PATH".to_string()),
                        ),
                    };

                    DiscoveredAgent {
                        adapter_kind: spec.adapter_kind.to_string(),
                        display_name: spec.display_name.to_string(),
                        executable_name: found_name,
                        executable_path: found_path
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned()),
                        installed: found_path.is_some(),
                        version,
                        auth_status,
                        auth_detail,
                        integration_modes: spec
                            .integration_modes
                            .iter()
                            .map(|m| m.to_string())
                            .collect(),
                        capabilities: spec.capabilities.clone(),
                        default_model_flag: spec.default_model_flag.map(|f| f.to_string()),
                        notes: spec.notes.to_string(),
                    }
                })
            })
            .collect();

        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });

    // Custom templates
    results.push(DiscoveredAgent {
        adapter_kind: "custom_cli".into(),
        display_name: "Custom CLI Agent".into(),
        executable_name: "custom".into(),
        executable_path: None,
        installed: true,
        version: None,
        auth_status: "not_applicable".into(),
        auth_detail: Some("User-specified executable & arguments".into()),
        integration_modes: vec![
            "arg".into(),
            "stdin".into(),
            "prompt-file".into(),
            "interactive-pty".into(),
        ],
        capabilities: AgentCapabilities {
            supports_model_discovery: false,
            supports_sessions: false,
            supports_streaming: true,
            supports_permission_events: false,
            supports_project_dir_flag: false,
            supports_prompt_file: true,
            supports_stdin: true,
        },
        default_model_flag: Some("--model".into()),
        notes:
            "Any custom coding CLI executable with configurable args, env, stdin, or prompt file."
                .into(),
    });

    results.push(DiscoveredAgent {
        adapter_kind: "custom_http".into(),
        display_name: "Custom HTTP / OpenAI-Compatible API".into(),
        executable_name: "http".into(),
        executable_path: None,
        installed: true,
        version: None,
        auth_status: "unknown".into(),
        auth_detail: Some("Uses local encrypted/0600 API key when configured".into()),
        integration_modes: vec!["http-sse".into(), "http-json".into()],
        capabilities: AgentCapabilities {
            supports_model_discovery: true,
            supports_sessions: false,
            supports_streaming: true,
            supports_permission_events: false,
            supports_project_dir_flag: false,
            supports_prompt_file: false,
            supports_stdin: false,
        },
        default_model_flag: None,
        notes: "Connects to OpenAI-compatible endpoints (Ollama, vLLM, LiteLLM, OpenRouter, custom gateway).".into(),
    });

    results
}

pub fn inspect_single_executable(adapter_kind: &str, executable_path: &str) -> DiscoveredAgent {
    let resolved = resolve_executable(executable_path);
    let installed = resolved.is_some();
    let version = resolved.as_deref().and_then(|bin| {
        run_profile_probe(adapter_kind, None, bin, &["--version"], None, Duration::from_secs(4))
            .and_then(version_from_output)
    });
    let (auth_status, auth_detail) = match resolved.as_deref() {
        Some(bin) => probe_auth_status(adapter_kind, bin),
        None => (
            "unknown".into(),
            Some(format!(
                "Executable '{}' not found or not executable",
                executable_path
            )),
        ),
    };

    let spec = BUILTIN_SPECS
        .iter()
        .find(|s| s.adapter_kind == adapter_kind);

    DiscoveredAgent {
        adapter_kind: adapter_kind.to_string(),
        display_name: spec
            .map(|s| s.display_name)
            .unwrap_or("Custom Agent")
            .to_string(),
        executable_name: executable_path.to_string(),
        executable_path: resolved.map(|p| p.to_string_lossy().into_owned()),
        installed,
        version,
        auth_status,
        auth_detail,
        integration_modes: spec
            .map(|s| s.integration_modes.iter().map(|m| m.to_string()).collect())
            .unwrap_or_else(|| vec!["arg".into(), "stdin".into(), "prompt-file".into()]),
        capabilities: spec
            .map(|s| s.capabilities.clone())
            .unwrap_or(AgentCapabilities {
                supports_model_discovery: false,
                supports_sessions: false,
                supports_streaming: true,
                supports_permission_events: false,
                supports_project_dir_flag: false,
                supports_prompt_file: true,
                supports_stdin: true,
            }),
        default_model_flag: spec.and_then(|s| s.default_model_flag.map(|f| f.to_string())),
        notes: spec.map(|s| s.notes).unwrap_or("").to_string(),
    }
}

pub fn probe_version(bin: &Path) -> Option<String> {
    run_quick(bin, &["--version"], Duration::from_secs(4)).and_then(version_from_output)
}

fn version_from_output(output: QuickOutput) -> Option<String> {
    if !output.success {
        return None;
    }
    let combined = format!("{}\n{}", output.stdout, output.stderr);
    for line in combined.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("WARNING:")
            || trimmed.starts_with("EROFS:")
            || trimmed.starts_with("Failed to")
            || trimmed.starts_with("at ")
            || trimmed.starts_with("path:")
            || trimmed.starts_with("syscall:")
            || trimmed.starts_with("errno:")
            || trimmed.starts_with("code:")
        {
            continue;
        }
        // Return the first clean version-looking line
        if trimmed.chars().any(|c| c.is_ascii_digit()) {
            return Some(trimmed.chars().take(120).collect());
        }
    }
    None
}

fn probe_auth_status(adapter_kind: &str, bin: &Path) -> (String, Option<String>) {
    let home = dirs::home_dir();
    match adapter_kind {
        "opencode" => {
            let has_env = ["OPENAI_API_KEY", "ANTHROPIC_API_KEY", "GEMINI_API_KEY", "OPENROUTER_API_KEY"]
                .iter()
                .any(|k| std::env::var_os(k).is_some());
            let auth_file = home
                .as_ref()
                .map(|h| h.join(".local/share/opencode/auth.json"))
                .filter(|p| p.exists());
            if auth_file.is_some() || has_env {
                ("authenticated".into(), Some("OpenCode credentials/provider config present".into()))
            } else {
                ("unknown".into(), Some("No local auth.json detected; verify via `opencode providers` or terminal".into()))
            }
        }
        "codex" => auth_probe(bin, &["login", "status"], "Codex"),
        "claude" => auth_probe(bin, &["auth", "status"], "Claude"),
        "gemini" => {
            if std::env::var_os("GEMINI_API_KEY").is_some()
                || std::env::var_os("GOOGLE_API_KEY").is_some()
                || home
                    .as_ref()
                    .map(|h| h.join(".gemini/oauth_creds.json").exists() || h.join(".gemini/settings.json").exists())
                    .unwrap_or(false)
            {
                ("authenticated".into(), Some("Gemini credentials/settings detected".into()))
            } else {
                ("unknown".into(), Some("Sign in via `gemini` in integrated terminal or configure GEMINI_API_KEY".into()))
            }
        }
        "agy" => auth_probe(bin, &["login", "--status"], "Antigravity"),
        "xkiro" => {
            match run_quick(bin, &["auth", "list", "--no-color"], Duration::from_secs(8)) {
                Some(output) if output.success && !output.stdout.trim().is_empty() =>
                    ("unknown".into(), Some("xKCode provider configuration is readable. Use Test Agent or run a turn to verify model access.".into())),
                _ => ("unknown".into(), Some("Open xKCode in the terminal to inspect provider configuration.".into())),
            }
        }
        _ => ("unknown".into(), None),
    }
}

fn auth_probe(bin: &Path, args: &[&str], name: &str) -> (String, Option<String>) {
    match run_quick(bin, args, Duration::from_secs(8)) {
        Some(output) if output.success => (
            "authenticated".into(),
            Some(format!("{name} login status succeeded")),
        ),
        Some(output)
            if {
                let detail = format!("{} {}", output.stdout, output.stderr).to_lowercase();
                detail.contains("not logged in")
                    || detail.contains("not signed in")
                    || detail.contains("loggedin\": false")
            } =>
        {
            (
                "unauthenticated".into(),
                Some(format!("Sign in to {name} in the terminal")),
            )
        }
        _ => (
            "unknown".into(),
            Some(format!(
                "{name} could not verify login. Check agent authentication in the terminal."
            )),
        ),
    }
}

pub struct QuickOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

pub fn run_quick(bin: &Path, args: &[&str], timeout: Duration) -> Option<QuickOutput> {
    run_quick_in(bin, args, None, timeout)
}

pub fn run_quick_in(
    bin: &Path,
    args: &[&str],
    directory: Option<&Path>,
    timeout: Duration,
) -> Option<QuickOutput> {
    run_quick_in_env(bin, args, directory, &[], timeout)
}

pub fn run_quick_in_env(
    bin: &Path,
    args: &[&str],
    directory: Option<&Path>,
    extra_env: &[(String, String)],
    timeout: Duration,
) -> Option<QuickOutput> {
    run_quick_command(Command::new(bin), args, directory, extra_env.iter().cloned(), timeout)
}

pub(crate) fn run_profile_probe(
    kind: &str,
    profile: Option<&crate::db::models::AgentProfile>,
    bin: &Path,
    args: &[&str],
    directory: Option<&Path>,
    timeout: Duration,
) -> Option<QuickOutput> {
    let env = if kind == "custom_cli" {
        profile.map(|p| super::adapters::sanitize_env_overrides(
            p, directory.unwrap_or_else(|| Path::new(".")),
        )).unwrap_or_default()
    } else {
        Default::default()
    };
    run_quick_command(super::adapters::cli_probe_process(kind, bin).ok()?, args, directory, env, timeout)
}

fn run_quick_command(
    mut cmd: Command,
    args: &[&str],
    directory: Option<&Path>,
    extra_env: impl IntoIterator<Item = (String, String)>,
    timeout: Duration,
) -> Option<QuickOutput> {
    cmd.args(args)
        .env("PATH", build_enriched_path())
        .envs(extra_env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::platform::configure_process_group_std(&mut cmd);
    if let Some(directory) = directory {
        cmd.current_dir(directory).env("PWD", directory);
    }

    let mut child = cmd.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let stderr = child.stderr.take()?;
    let out_handle = std::thread::spawn(move || drain_bounded(stdout));
    let err_handle = std::thread::spawn(move || drain_bounded(stderr));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    break None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => break None,
        }
    };
    let Some(status) = status else {
        crate::platform::kill_process_tree(child.id());
        let _ = child.kill();
        let _ = child.wait();
        let _ = out_handle.join();
        let _ = err_handle.join();
        return None;
    };
    let out = out_handle.join().ok()??;
    let err = err_handle.join().ok()??;
    Some(QuickOutput {
        success: status.success(),
        stdout: String::from_utf8_lossy(&out).into_owned(),
        stderr: String::from_utf8_lossy(&err).into_owned(),
    })
}

fn drain_bounded(mut pipe: impl Read) -> Option<Vec<u8>> {
    const LIMIT: usize = 8 * 1024 * 1024;
    let mut output = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        match pipe.read(&mut buffer) {
            Ok(0) => break,
            Ok(length) => {
                let retain = length.min(LIMIT.saturating_sub(output.len()));
                output.extend_from_slice(&buffer[..retain]);
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    Some(output)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn collects_output_larger_than_a_pipe_buffer_from_both_streams() {
        let output = run_quick(
            Path::new("/bin/sh"),
            &[
                "-c",
                "head -c 500000 /dev/zero; head -c 500000 /dev/zero >&2",
            ],
            Duration::from_secs(5),
        )
        .expect("command should finish while both pipes are drained");
        assert!(output.success);
        assert_eq!(output.stdout.len(), 500_000);
        assert_eq!(output.stderr.len(), 500_000);
    }
}
