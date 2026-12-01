use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::Mutex;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProcessPhase {
    Idle,
    Preloading,
    Running,
    HelperRunning,
    ExitedOk,
    ExitedWithError,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessStatusPayload {
    pub phase: ProcessPhase,
    pub task_label: String,
    pub exit_code: Option<i32>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessLogLine {
    pub timestamp: String,
    pub stream: String, // "stdout" | "stderr" | "launcher"
    pub text: String,
}

pub struct RunnerState {
    pub status: ProcessStatusPayload,
    pub active_pid: Option<u32>,
    pub session_logs: Vec<ProcessLogLine>,
}

impl Default for RunnerState {
    fn default() -> Self {
        Self {
            status: ProcessStatusPayload {
                phase: ProcessPhase::Idle,
                task_label: "Ready".to_owned(),
                exit_code: None,
                message: "Ready to launch".to_owned(),
            },
            active_pid: None,
            session_logs: Vec::new(),
        }
    }
}

pub type SharedRunner = Arc<Mutex<RunnerState>>;

/// Builds a Tokio command that executes either a native `.exe` directly or a `.bat`/`.cmd`
/// mock stub cleanly via `cmd.exe /C`, with `CREATE_NO_WINDOW` on Windows.
pub fn build_command(exe_path: &Path, args: &[String], working_dir: Option<&Path>) -> Command {
    let is_batch = exe_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("bat") || e.eq_ignore_ascii_case("cmd"));

    let mut cmd = if is_batch && cfg!(windows) {
        let mut c = Command::new("cmd.exe");
        c.arg("/C").arg(exe_path);
        c.args(args);
        c
    } else {
        let mut c = Command::new(exe_path);
        c.args(args);
        c
    };

    if let Some(wd) = working_dir {
        cmd.current_dir(wd);
    }

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    cmd
}

/// Runs a command synchronously (awaited) and captures stdout, stderr, and exit code.
/// Used both by tests with mock stubs and quick helper probes.
pub async fn run_captured(
    exe_path: &Path,
    args: &[String],
    working_dir: Option<&Path>,
    extra_env: &[(&str, &str)],
) -> Result<(i32, Vec<ProcessLogLine>)> {
    let mut cmd = build_command(exe_path, args, working_dir);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let mut child = cmd
        .spawn()
        .with_context(|| format!("spawning {}", exe_path.display()))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let lines = Arc::new(Mutex::new(Vec::<ProcessLogLine>::new()));

    let out_lines = lines.clone();
    let out_task = tokio::spawn(async move {
        if let Some(s) = stdout {
            let mut reader = BufReader::new(s).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                out_lines.lock().await.push(ProcessLogLine {
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    stream: "stdout".to_owned(),
                    text: line,
                });
            }
        }
    });

    let err_lines = lines.clone();
    let err_task = tokio::spawn(async move {
        if let Some(s) = stderr {
            let mut reader = BufReader::new(s).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                err_lines.lock().await.push(ProcessLogLine {
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    stream: "stderr".to_owned(),
                    text: line,
                });
            }
        }
    });

    let status = child.wait().await?;
    let _ = out_task.await;
    let _ = err_task.await;

    let code = status.code().unwrap_or(-1);
    let collected = lines.lock().await.clone();
    Ok((code, collected))
}

/// Spawns a managed background process (`play`, `preload`, `get-dlss`, `get-fsr`, `get-d3d12`, `get-mfg`),
/// streaming stdout/stderr lines live to the frontend via Tauri events.
pub async fn spawn_managed_process(
    app: AppHandle,
    runner: SharedRunner,
    exe_path: std::path::PathBuf,
    args: Vec<String>,
    extra_env: Vec<(String, String)>,
    phase: ProcessPhase,
    task_label: String,
    clear_logs: bool,
) -> Result<()> {
    {
        let mut guard = runner.lock().await;
        if guard.active_pid.is_some() {
            anyhow::bail!("Another MiniVI task is already running. Wait for it to finish or stop it first.");
        }
        if clear_logs {
            guard.session_logs.clear();
        }
        let start_line = ProcessLogLine {
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            stream: "launcher".to_owned(),
            text: format!("[launcher] Starting {}: {}", task_label, args.join(" ")),
        };
        guard.session_logs.push(start_line.clone());
        let _ = app.emit("process-log", &start_line);

        guard.status = ProcessStatusPayload {
            phase: phase.clone(),
            task_label: task_label.clone(),
            exit_code: None,
            message: format!("{task_label} in progress..."),
        };
        let _ = app.emit("process-status", &guard.status);
    }

    let working_dir = exe_path.parent().map(Path::to_path_buf);
    let mut cmd = build_command(&exe_path, &args, working_dir.as_deref());
    for (k, v) in &extra_env {
        cmd.env(k, v);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let mut guard = runner.lock().await;
            guard.status = ProcessStatusPayload {
                phase: ProcessPhase::ExitedWithError,
                task_label,
                exit_code: Some(-1),
                message: format!("Failed to start executable: {e}"),
            };
            let _ = app.emit("process-status", &guard.status);
            return Err(e.into());
        }
    };

    let pid = child.id();
    {
        let mut guard = runner.lock().await;
        guard.active_pid = pid;
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let runner_out = runner.clone();
    let app_out = app.clone();
    let out_task = tokio::spawn(async move {
        if let Some(s) = stdout {
            let mut reader = BufReader::new(s).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let entry = ProcessLogLine {
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    stream: "stdout".to_owned(),
                    text: line,
                };
                {
                    let mut g = runner_out.lock().await;
                    g.session_logs.push(entry.clone());
                    if g.session_logs.len() > 8000 {
                        let excess = g.session_logs.len() - 8000;
                        g.session_logs.drain(0..excess);
                    }
                }
                let _ = app_out.emit("process-log", &entry);
            }
        }
    });

    let runner_err = runner.clone();
    let app_err = app.clone();
    let err_task = tokio::spawn(async move {
        if let Some(s) = stderr {
            let mut reader = BufReader::new(s).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let entry = ProcessLogLine {
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    stream: "stderr".to_owned(),
                    text: line,
                };
                {
                    let mut g = runner_err.lock().await;
                    g.session_logs.push(entry.clone());
                    if g.session_logs.len() > 8000 {
                        let excess = g.session_logs.len() - 8000;
                        g.session_logs.drain(0..excess);
                    }
                }
                let _ = app_err.emit("process-log", &entry);
            }
        }
    });

    tokio::spawn(async move {
        let wait_result = child.wait().await;
        let _ = out_task.await;
        let _ = err_task.await;

        let mut guard = runner.lock().await;
        guard.active_pid = None;

        let (final_phase, exit_code, message) = match wait_result {
            Ok(st) if st.success() => (
                ProcessPhase::ExitedOk,
                st.code(),
                format!("{task_label} finished cleanly."),
            ),
            Ok(st) => {
                let code = st.code().unwrap_or(-1);
                (
                    ProcessPhase::ExitedWithError,
                    Some(code),
                    format!(
                        "{task_label} exited with code {code}. Open Logs & Report for diagnosis."
                    ),
                )
            }
            Err(e) => (
                ProcessPhase::ExitedWithError,
                Some(-1),
                format!("Process error: {e}"),
            ),
        };

        let end_line = ProcessLogLine {
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            stream: "launcher".to_owned(),
            text: format!("[launcher] {message}"),
        };
        guard.session_logs.push(end_line.clone());
        let _ = app.emit("process-log", &end_line);

        guard.status = ProcessStatusPayload {
            phase: final_phase,
            task_label,
            exit_code,
            message,
        };
        let _ = app.emit("process-status", &guard.status);
    });

    Ok(())
}

/// Stops the currently running managed process tree (Windows `taskkill /PID <pid> /T /F`).
pub async fn stop_active_process(app: &AppHandle, runner: &SharedRunner) -> Result<()> {
    let pid = {
        let guard = runner.lock().await;
        guard.active_pid
    };
    let Some(pid) = pid else {
        return Ok(());
    };

    #[cfg(windows)]
    {
        let mut kill = Command::new("taskkill");
        kill.args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW);
        let _ = kill.status().await;
    }

    let line = ProcessLogLine {
        timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
        stream: "launcher".to_owned(),
        text: format!("[launcher] Stop requested for process {pid}."),
    };
    {
        let mut guard = runner.lock().await;
        guard.session_logs.push(line.clone());
    }
    let _ = app.emit("process-log", &line);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mock_stub_captures_stdout_and_detects_simulated_crash() {
        let stub = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("scripts")
            .join("mock-victory.bat");
        assert!(stub.is_file(), "mock-victory.bat must exist at {}", stub.display());

        // 1. Clean --version call
        let (code, lines) = run_captured(&stub, &["--version".to_owned()], None, &[])
            .await
            .unwrap();
        assert_eq!(code, 0);
        assert!(lines.iter().any(|l| l.text.contains("0.0.0-mock")));

        // 2. Simulated crash via MOCK_VICTORY_FAIL=1
        let (code, lines) = run_captured(
            &stub,
            &["play".to_owned(), "fake_title.exe".to_owned()],
            None,
            &[("MOCK_VICTORY_FAIL", "1")],
        )
        .await
        .unwrap();
        assert_eq!(code, 1);
        assert!(lines
            .iter()
            .any(|l| l.stream == "stderr" && l.text.contains("DXGI_ERROR_DEVICE_REMOVED")));
    }
}
