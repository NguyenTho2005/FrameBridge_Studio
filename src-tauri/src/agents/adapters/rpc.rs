//! Line-delimited JSON-RPC transport shared by app-server adapters.
use super::BuiltCliCommand;
use crate::error::{AppError, AppResult};
use serde_json::{json, Value};
use std::{path::Path, process::Stdio};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::mpsc,
    task::JoinHandle,
};

pub(crate) async fn read_line(
    reader: &mut (impl AsyncBufRead + Unpin),
) -> AppResult<Option<String>> {
    const MAX_LINE: usize = 8 * 1024 * 1024;
    let mut line = Vec::new();
    loop {
        let bytes = reader.fill_buf().await?;
        if bytes.is_empty() {
            return Ok((!line.is_empty()).then(|| String::from_utf8_lossy(&line).into_owned()));
        }
        let newline = bytes.iter().position(|&byte| byte == b'\n');
        let used = newline.map_or(bytes.len(), |index| index + 1);
        if line.len() + used > MAX_LINE {
            return Err(AppError::Process("Agent output line exceeded 8 MiB".into()));
        }
        line.extend(&bytes[..used]);
        reader.consume(used);
        if newline.is_some() {
            return Ok(Some(
                String::from_utf8_lossy(&line)
                    .trim_end_matches(['\r', '\n'])
                    .into(),
            ));
        }
    }
}

pub struct RpcProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: mpsc::Receiver<AppResult<String>>,
    stdout_task: JoinHandle<()>,
    pending: std::collections::VecDeque<(String, Value)>,
    versioned: bool,
    stderr_task: JoinHandle<()>,
}

impl RpcProcess {
    pub fn spawn(
        command: BuiltCliCommand,
        cwd: &Path,
        stderr: mpsc::Sender<String>,
    ) -> AppResult<Self> {
        let mut cmd = Command::new(command.executable);
        cmd.args(command.args)
            .current_dir(cwd)
            .envs(command.extra_env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        crate::platform::configure_process_group_tokio(&mut cmd);
        let mut child = cmd.spawn()?;
        let stdin = child.stdin.take().expect("piped stdin");
        let mut output = BufReader::new(child.stdout.take().expect("piped stdout"));
        let (stdout_tx, stdout) = mpsc::channel(32);
        let stdout_task = tokio::spawn(async move {
            loop {
                let line = match read_line(&mut output).await {
                    Ok(Some(line)) => Ok(line),
                    Ok(None) => break,
                    Err(error) => {
                        let _ = stdout_tx.send(Err(error)).await;
                        break;
                    }
                };
                if stdout_tx.send(line).await.is_err() {
                    break;
                }
            }
        });
        let mut errors = BufReader::new(child.stderr.take().expect("piped stderr"));
        let stderr_task = tokio::spawn(async move {
            while let Ok(Some(line)) = read_line(&mut errors).await {
                if stderr.send(line).await.is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            stdin,
            stdout,
            stdout_task,
            stderr_task,
            pending: Default::default(),
            versioned: false,
        })
    }

    pub fn use_json_rpc_version(&mut self) {
        self.versioned = true;
    }

    pub async fn write(&mut self, mut value: Value) -> AppResult<()> {
        if self.versioned {
            value["jsonrpc"] = json!("2.0");
        }
        let mut encoded = serde_json::to_vec(&value)?;
        encoded.push(b'\n');
        self.stdin.write_all(&encoded).await?;
        Ok(())
    }

    pub async fn receive(&mut self) -> AppResult<(String, Value)> {
        match self.pending.pop_front() {
            Some(message) => Ok(message),
            None => self.receive_packet().await,
        }
    }

    async fn receive_packet(&mut self) -> AppResult<(String, Value)> {
        let line = self
            .stdout
            .recv()
            .await
            .ok_or_else(|| AppError::Process("Agent app-server closed stdout".into()))??;
        let message = serde_json::from_str(&line)
            .map_err(|error| AppError::Process(format!("Invalid app-server packet: {error}")))?;
        Ok((line, message))
    }

    pub async fn call(
        &mut self,
        id: u32,
        method: &str,
        params: Value,
        trace: &mut impl FnMut(String),
    ) -> AppResult<Value> {
        self.call_protocol(id, method, params, false, trace).await
    }

    pub async fn call_streaming(
        &mut self,
        id: u32,
        method: &str,
        params: Value,
        trace: &mut impl FnMut(String),
    ) -> AppResult<Value> {
        self.call_protocol(id, method, params, true, trace).await
    }

    async fn call_protocol(
        &mut self,
        id: u32,
        method: &str,
        params: Value,
        buffer_events: bool,
        trace: &mut impl FnMut(String),
    ) -> AppResult<Value> {
        self.write(json!({"id": id, "method": method, "params": params}))
            .await?;
        loop {
            let (line, message) = self.receive_packet().await?;
            if message["method"].is_null() && message["id"] == id {
                trace(line);
                if let Some(error) = message["error"]["message"].as_str() {
                    return Err(AppError::Process(error.into()));
                }
                return Ok(message["result"].clone());
            }
            if buffer_events && message["method"].is_string() {
                if self.pending.len() == 32 {
                    return Err(AppError::Process(
                        "Too many app-server events before the response".into(),
                    ));
                }
                self.pending.push_back((line, message));
                continue;
            }
            trace(line);
            if let Some(request_id) = message.get("id").filter(|_| message["method"].is_string()) {
                self.write(json!({"id": request_id, "error": {"code": -32601, "message": "Unsupported server request"}})).await?;
            }
        }
    }
}

impl Drop for RpcProcess {
    fn drop(&mut self) {
        self.stdout_task.abort();
        self.stderr_task.abort();
        if let Some(pid) = self.child.id() {
            // The app-server owns a separate process group/tree.
            crate::platform::kill_process_group_now(pid);
        }
    }
}
