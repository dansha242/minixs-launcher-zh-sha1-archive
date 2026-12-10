use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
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

fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreloadProgressPayload {
    pub active: bool,
    pub is_first_run_warmup: bool,
    pub stage_index: u8,
    pub stage_total: u8,
    pub stage_label: String,
    pub stage_percent: Option<f64>,
    pub overall_percent: Option<f64>,
    pub completed: Option<u64>,
    pub total: Option<u64>,
    pub detail: String,
    pub elapsed_secs: u64,
    pub eta_secs: Option<u64>,
    /// Unix timestamp in milliseconds when this preload session started, preserved across
    /// stage updates and tab switches so the UI Elapsed timer never resets on remount.
    #[serde(default)]
    pub started_at_ms: u64,
}

impl PreloadProgressPayload {
    pub fn initial(is_first_run_warmup: bool) -> Self {
        Self::initial_with_stages(is_first_run_warmup, 2)
    }

    pub fn initial_with_stages(is_first_run_warmup: bool, stage_total: u8) -> Self {
        Self {
            active: true,
            is_first_run_warmup,
            stage_index: 1,
            stage_total,
            stage_label: "Translating shaders".to_owned(),
            stage_percent: None,
            overall_percent: None,
            completed: None,
            total: None,
            detail: "Indexing title archives — first update appears after 1,000 shaders.".to_owned(),
            elapsed_secs: 0,
            eta_secs: None,
            started_at_ms: now_unix_ms(),
        }
    }

    pub fn initial_warm_used(is_first_run_warmup: bool) -> Self {
        Self {
            active: true,
            is_first_run_warmup,
            stage_index: 2,
            stage_total: 2,
            stage_label: "Warming used GPU pipelines".to_owned(),
            stage_percent: Some(0.0),
            overall_percent: Some(30.0),
            completed: None,
            total: None,
            detail: "Compiling used pipelines for this MiniXS build (warm --used)...".to_owned(),
            elapsed_secs: 0,
            eta_secs: None,
            started_at_ms: now_unix_ms(),
        }
    }
}

pub const MAX_AUTO_RESTARTS_PER_PLAY: u8 = 1;

/// Returns `true` when `MiniVI.exe` exited with `VICTORY_RESTART_EXIT_CODE` (`75`) during an
/// active Play session and has not yet used its single automatic silent restart for this Play click.
pub fn should_auto_restart_play(
    exit_code: Option<i32>,
    killed_by_user: bool,
    auto_restarts_done: u8,
) -> bool {
    !killed_by_user
        && exit_code == Some(crate::config::SILENT_RESTART_EXIT_CODE)
        && auto_restarts_done < MAX_AUTO_RESTARTS_PER_PLAY
}

#[derive(Debug, Clone)]
pub struct ActivePlaySession {
    pub started_at: u64,
    pub hardware: crate::hardware::HardwareInfo,
    pub killed_by_user: bool,
    pub launch_exe: std::path::PathBuf,
    pub launch_args: Vec<String>,
    pub launch_env: Vec<(String, String)>,
    pub task_label: String,
    pub presentmon_capture: Option<PendingPresentMonCapture>,
    pub auto_restarts_done: u8,
    pub minivi_version: String,
    pub active_profile_id: String,
    pub build_sha: Option<String>,
    pub f10_sync_path: Option<std::path::PathBuf>,
}

/// Clear user-facing error returned when a launcher self-update is attempted while a game or
/// shader-warmup session is active.
pub const SELF_UPDATE_BLOCKED_WHILE_RUNNING_MSG: &str =
    "A game session is currently running. Close the game first so your logs and session stats are saved, then update the launcher.";

/// Returns `true` if any managed MiniVI / preload / helper process is currently active.
pub fn is_session_active_for_update(state: &RunnerState) -> bool {
    state.active_pid.is_some()
        || state.active_play_session.is_some()
        || state.pending_play.is_some()
        || matches!(
            state.status.phase,
            ProcessPhase::Running | ProcessPhase::Preloading | ProcessPhase::HelperRunning
        )
}

/// Guardrail called by `install_launcher_update` to refuse updating/restarting while a game
/// session or shader preload is running.
pub fn check_self_update_allowed(state: &RunnerState) -> Result<()> {
    if is_session_active_for_update(state) {
        anyhow::bail!("{SELF_UPDATE_BLOCKED_WHILE_RUNNING_MSG}");
    }
    Ok(())
}

/// Persisted metadata for an active `MiniVI.exe` gameplay session (`active-session.json` in the
/// launcher state directory) so a restarted launcher can re-attach to an orphaned game process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveSessionRecord {
    pub pid: u32,
    pub started_at_unix: u64,
    pub minivi_version: String,
    pub active_profile_id: String,
    pub log_dir: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lab_run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_label: Option<String>,
}

pub fn active_session_file_path() -> PathBuf {
    crate::config::launcher_data_dir().join("active-session.json")
}

pub fn save_active_session_to(path: &Path, rec: &ActiveSessionRecord) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(rec)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json.as_bytes())
        .with_context(|| format!("writing {}", tmp.display()))?;
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path).with_context(|| format!("renaming to {}", path.display()))?;
    Ok(())
}

pub fn load_active_session_from(path: &Path) -> Option<ActiveSessionRecord> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<ActiveSessionRecord>(&raw).ok()
}

pub fn remove_active_session_at(path: &Path) {
    let _ = std::fs::remove_file(path);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconcileSessionOutcome {
    None,
    StaleRemoved(ActiveSessionRecord),
    LiveAttached(ActiveSessionRecord),
}

/// Inspects `active-session.json` at `path` using `is_live_minivi`:
/// - Missing or corrupt file: removes any corrupt remnant and returns `None`.
/// - Stale/dead/recycled PID: deletes `active-session.json` cleanly and returns `StaleRemoved`.
/// - Live verified `MiniVI.exe`: keeps the file and returns `LiveAttached`.
pub fn reconcile_active_session_file_with<F>(
    path: &Path,
    is_live_minivi: F,
) -> ReconcileSessionOutcome
where
    F: FnOnce(&ActiveSessionRecord) -> bool,
{
    let Some(rec) = load_active_session_from(path) else {
        if path.exists() {
            remove_active_session_at(path);
        }
        return ReconcileSessionOutcome::None;
    };
    if is_live_minivi(&rec) {
        ReconcileSessionOutcome::LiveAttached(rec)
    } else {
        remove_active_session_at(path);
        ReconcileSessionOutcome::StaleRemoved(rec)
    }
}

/// Returns `true` iff a full process image path belongs to `MiniXS.exe`, `MiniVI.exe`, or legacy
/// `victory.exe`, strictly excluding launcher executables and all unrelated Windows executables.
pub fn is_minivi_image_path(image_path: &str) -> bool {
    let base = image_path
        .trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    base == "minixs.exe" || base == "minivi.exe" || base == "victory.exe"
}

/// Guards against PID reuse by ensuring the OS process was not created significantly before our
/// recorded session start (allowing 15s clock/scheduling skew).
pub fn process_creation_matches_session(
    process_created_unix: u64,
    session_started_unix: u64,
) -> bool {
    if session_started_unix == 0 {
        return true;
    }
    process_created_unix.saturating_add(15) >= session_started_unix
}

#[cfg(windows)]
fn filetime_to_unix_secs(ft: windows::Win32::Foundation::FILETIME) -> u64 {
    const WINDOWS_TO_UNIX_EPOCH_SECS: u64 = 11_644_473_600;
    let ticks = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    (ticks / 10_000_000).saturating_sub(WINDOWS_TO_UNIX_EPOCH_SECS)
}

pub fn parse_proc_stat_pgrp(stat: &str) -> Option<u32> {
    let after_comm = stat.rsplit_once(')')?.1;
    let mut parts = after_comm.split_whitespace();
    let _state = parts.next()?;
    let _ppid = parts.next()?;
    parts.next()?.parse::<u32>().ok()
}

pub fn cmdline_names_minivi(cmdline: &[u8]) -> bool {
    cmdline
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .any(|arg| {
            let text = String::from_utf8_lossy(arg);
            is_minivi_image_path(&text)
        })
}

/// Verifies on Windows that `pid` is STILL alive AND its image name is `MiniVI.exe` (or legacy
/// `victory.exe`) AND its creation time is consistent with `started_at_unix` (preventing recycled
/// PID false positives). On Linux, checks `/proc` for a process in `pgrp == pid` whose cmdline
/// names `MiniXS.exe` / `MiniVI.exe` / `victory.exe`.
pub fn is_pid_live_minivi_process(pid: u32, started_at_unix: Option<u64>) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{CloseHandle, FILETIME};
        use windows::Win32::System::Threading::{
            GetExitCodeProcess, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW,
            PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        const STILL_ACTIVE_CODE: u32 = 259;

        unsafe {
            let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return false;
            };
            let mut exit_code: u32 = 0;
            let still_running = GetExitCodeProcess(handle, &mut exit_code).is_ok()
                && exit_code == STILL_ACTIVE_CODE;
            if !still_running {
                let _ = CloseHandle(handle);
                return false;
            }

            let mut buf = [0u16; 520];
            let mut len = buf.len() as u32;
            let name_ok = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();

            let mut created_unix: Option<u64> = None;
            if started_at_unix.is_some() {
                let mut creation = FILETIME::default();
                let mut exit_ft = FILETIME::default();
                let mut kernel = FILETIME::default();
                let mut user = FILETIME::default();
                if GetProcessTimes(handle, &mut creation, &mut exit_ft, &mut kernel, &mut user)
                    .is_ok()
                {
                    created_unix = Some(filetime_to_unix_secs(creation));
                }
            }

            let _ = CloseHandle(handle);

            if !name_ok || len == 0 {
                return false;
            }
            let image_path = String::from_utf16_lossy(&buf[..len as usize]);
            if !is_minivi_image_path(&image_path) {
                return false;
            }
            if let (Some(created), Some(started)) = (created_unix, started_at_unix) {
                if !process_creation_matches_session(created, started) {
                    return false;
                }
            }
            true
        }
    }
    #[cfg(target_os = "linux")]
    {
        let _ = started_at_unix;
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return false;
        };
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().into_string().ok() else {
                continue;
            };
            if name.parse::<u32>().is_err() {
                continue;
            }
            let proc_dir = entry.path();
            let Ok(stat) = std::fs::read_to_string(proc_dir.join("stat")) else {
                continue;
            };
            if parse_proc_stat_pgrp(&stat) != Some(pid) {
                continue;
            }
            let Ok(cmdline) = std::fs::read(proc_dir.join("cmdline")) else {
                continue;
            };
            if cmdline_names_minivi(&cmdline) {
                return true;
            }
        }
        false
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = started_at_unix;
        false
    }
}

/// Blocks (intended for `tokio::task::spawn_blocking`) until the given Windows PID exits,
/// returning its exit code if readable. Uses `OpenProcess(SYNCHRONIZE)` + `WaitForSingleObject`,
/// falling back to 1s polling if `SYNCHRONIZE` access is restricted.
fn wait_for_pid_exit_blocking(pid: u32, started_at_unix: Option<u64>) -> Option<i32> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, WaitForSingleObject,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        };
        const WAIT_INFINITE: u32 = 0xFFFF_FFFF;
        const STILL_ACTIVE_CODE: u32 = 259;

        unsafe {
            if let Ok(handle) = OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            ) {
                let _ = WaitForSingleObject(handle, WAIT_INFINITE);
                let mut code: u32 = STILL_ACTIVE_CODE;
                let got_code = GetExitCodeProcess(handle, &mut code).is_ok()
                    && code != STILL_ACTIVE_CODE;
                let _ = CloseHandle(handle);
                return got_code.then_some(code as i32);
            }
        }

        // Fallback polling if SYNCHRONIZE handle could not be opened.
        while is_pid_live_minivi_process(pid, started_at_unix) {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        None
    }
    #[cfg(target_os = "linux")]
    {
        while is_pid_live_minivi_process(pid, started_at_unix) {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        None
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (pid, started_at_unix);
        None
    }
}

/// Checks `active-session.json` on launcher startup. If a live `MiniVI.exe` is still running,
/// pre-populates `runner_state` as `Running` (attached to that PID) so the UI immediately shows
/// Running / Stop and prevents duplicate launches. Stale files are removed cleanly.
pub fn reconcile_and_reattach_on_startup(
    runner_state: &mut RunnerState,
    hardware: &crate::hardware::HardwareInfo,
) -> Option<ActiveSessionRecord> {
    let path = active_session_file_path();
    match reconcile_active_session_file_with(&path, |rec| {
        is_pid_live_minivi_process(rec.pid, Some(rec.started_at_unix))
    }) {
        ReconcileSessionOutcome::LiveAttached(rec) => {
            let reattached_exe_name = if crate::updater::tag_prefers_minixs_exe(&rec.minivi_version)
            {
                "MiniXS.exe"
            } else {
                "MiniVI.exe"
            };
            let label = rec
                .task_label
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("MiniXS {} (re-attached)", rec.minivi_version));
            runner_state.active_pid = Some(rec.pid);
            runner_state.last_launch_epoch_secs = Some(rec.started_at_unix);
            runner_state.active_lab_run_id = rec.lab_run_id.clone();
            runner_state.active_play_session = Some(ActivePlaySession {
                started_at: rec.started_at_unix,
                hardware: hardware.clone(),
                killed_by_user: false,
                launch_exe: PathBuf::from(reattached_exe_name),
                launch_args: Vec::new(),
                launch_env: Vec::new(),
                task_label: label.clone(),
                presentmon_capture: None,
                auto_restarts_done: MAX_AUTO_RESTARTS_PER_PLAY,
                minivi_version: rec.minivi_version.clone(),
                active_profile_id: rec.active_profile_id.clone(),
                build_sha: None,
                f10_sync_path: None,
            });
            runner_state.status = ProcessStatusPayload {
                phase: ProcessPhase::Running,
                task_label: label,
                exit_code: None,
                message: format!("Re-attached to running {reattached_exe_name} (PID {}).", rec.pid),
            };
            runner_state.session_logs.push(ProcessLogLine {
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                stream: "launcher".to_owned(),
                text: format!(
                    "[launcher] Re-attached to running {reattached_exe_name} (PID {}) from previous launcher session.",
                    rec.pid
                ),
            });
            Some(rec)
        }
        ReconcileSessionOutcome::StaleRemoved(_) | ReconcileSessionOutcome::None => None,
    }
}

/// Spawns a background watcher for a re-attached `MiniVI.exe` PID so when the game exits, the
/// launcher cleans up `active-session.json`, transitions UI state to idle/exited, parses the
/// session's `minivi-play-*.log`, sends `game_exit` telemetry (if opted in), and opens the normal
/// post-run Share Logs prompt.
pub fn spawn_reattached_session_watcher(
    app: AppHandle,
    runner: SharedRunner,
    rec: ActiveSessionRecord,
) {
    tauri::async_runtime::spawn(async move {
        let f12_stop = crate::screenshots::start_f12_watcher(
            app.clone(),
            runner.clone(),
            crate::config::victory_home_dir(),
        );
        let f9_stop = start_f9_presentmon_watcher(
            app.clone(),
            runner.clone(),
            crate::config::victory_home_dir(),
        );
        let pid = rec.pid;
        let started_at = rec.started_at_unix;
        let exit_code = tokio::task::spawn_blocking(move || {
            wait_for_pid_exit_blocking(pid, Some(started_at))
        })
        .await
        .ok()
        .flatten();

        f12_stop.store(true, std::sync::atomic::Ordering::Relaxed);
        f9_stop.store(true, std::sync::atomic::Ordering::Relaxed);
        remove_active_session_at(&active_session_file_path());

        let (finished_lab_run, finished_play_session) = {
            let mut guard = runner.lock().await;
            if guard.active_pid == Some(pid) {
                guard.active_pid = None;
            }
            let finished_lab_run = guard
                .active_lab_run_id
                .take()
                .map(|run_id| (run_id, exit_code));
            let finished_play_session = guard
                .active_play_session
                .take()
                .map(|session| (session, exit_code, String::new()));
            let killed = finished_play_session
                .as_ref()
                .is_some_and(|(s, _, _)| s.killed_by_user);

            let task_label = rec
                .task_label
                .clone()
                .unwrap_or_else(|| format!("MiniVI {}", rec.minivi_version));
            let (final_phase, message) = match exit_code {
                Some(0) => (
                    ProcessPhase::ExitedOk,
                    format!("{task_label} finished cleanly."),
                ),
                Some(code) if code == crate::config::SILENT_RESTART_EXIT_CODE => (
                    ProcessPhase::ExitedOk,
                    format!("{task_label} exited cleanly for restart (code 75)."),
                ),
                Some(code) if killed => (
                    ProcessPhase::ExitedOk,
                    format!("{task_label} was stopped by user (code {code})."),
                ),
                Some(code) => (
                    ProcessPhase::ExitedWithError,
                    format!(
                        "{task_label} exited with code {code}. Open Logs & Report for diagnosis."
                    ),
                ),
                None => (
                    ProcessPhase::ExitedOk,
                    format!("{task_label} exited."),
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
            (finished_lab_run, finished_play_session)
        };

        finalize_finished_play_session(
            &app,
            &runner,
            finished_lab_run,
            finished_play_session,
            None,
        )
        .await;
    });
}

#[derive(Debug, Clone)]
pub struct PendingPresentMonCapture {
    pub run_id: String,
    pub target_exe_name: String,
    pub resource_dir: Option<std::path::PathBuf>,
    /// When `true` AND Windows silent ETW (`etw_ready()`) is available, automatically starts
    /// PresentMon once `draws/frame >= 500` has been observed continuously for 10 seconds in-world.
    pub auto_start_in_world: bool,
}

/// Live PresentMon recording state exposed to the frontend (`BootstrapState` & `presentmon-status`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PresentMonRecordingState {
    pub active: bool,
    pub run_id: Option<String>,
    pub started_at_unix: Option<u64>,
    pub note: Option<String>,
}

/// Extracts `draws/frame` from a `victory_gpu::host:` live log line (e.g. `18.5 fps, ..., 2450 draws/frame`).
pub fn parse_draws_per_frame_from_line(line: &str) -> Option<u64> {
    static RE: OnceLock<Regex> = OnceLock::new();
    if !line.contains("draws/frame") {
        return None;
    }
    let re = RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d+)\s+draws/frame\b").expect("valid draws/frame regex")
    });
    re.captures(line)?.get(1)?.as_str().parse::<u64>().ok()
}

/// Tracks continuous in-world rendering (`draws/frame >= 500` for at least `required_secs`,
/// default 10s) so silent ETW PresentMon auto-start never captures boot/title/loading menus.
#[derive(Debug, Clone)]
pub struct InWorldAutoStartTracker {
    streak_started_at: Option<std::time::Instant>,
    required_duration: std::time::Duration,
    triggered: bool,
}

impl InWorldAutoStartTracker {
    pub fn new(required_secs: u64) -> Self {
        Self {
            streak_started_at: None,
            required_duration: std::time::Duration::from_secs(required_secs),
            triggered: false,
        }
    }

    /// Feeds a live log line at `now`. Returns `true` exactly once when `draws/frame >= 500` has
    /// been sustained continuously for `required_duration`.
    pub fn observe_line(&mut self, line: &str, now: std::time::Instant) -> bool {
        if self.triggered {
            return false;
        }
        let Some(draws) = parse_draws_per_frame_from_line(line) else {
            return false;
        };
        if draws >= crate::logs::MIN_IN_WORLD_DRAWS {
            let start = *self.streak_started_at.get_or_insert(now);
            if now.saturating_duration_since(start) >= self.required_duration {
                self.triggered = true;
                return true;
            }
        } else {
            self.streak_started_at = None;
        }
        false
    }
}

#[derive(Debug, Clone)]
pub struct PendingPlayLaunch {
    pub exe_path: std::path::PathBuf,
    pub args: Vec<String>,
    pub extra_env: Vec<(String, String)>,
    pub task_label: String,
    pub build_sha: Option<String>,
    pub lab_run_id: Option<String>,
    pub play_session: Option<ActivePlaySession>,
    pub presentmon_capture: Option<PendingPresentMonCapture>,
    /// When `true`, launches `MiniVI.exe play` automatically once warmup completes.
    /// When `false` (manual Setup warmup helper), finishes cleanly without launching the game.
    pub launch_game_after: bool,
    /// When `true`, runs `MiniVI.exe warm --used` right after `shaders` finishes cleanly (if a
    /// used-pipeline list exists), skipping gracefully if unavailable.
    pub warm_used_after_preload: bool,
    /// `true` while the chained `MiniVI.exe warm --used` step itself is executing.
    pub warm_used_in_progress: bool,
}

/// Checks whether `<cache_dir>\pipelines\early-pipelines.txt` exists and contains at least one
/// previously used pipeline key so `MiniVI.exe warm --used` has work to do.
pub fn has_used_pipeline_list(victory_home: &Path, extra_env: &[(String, String)]) -> bool {
    let cache_dir = extra_env
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("VICTORY_CACHE_DIR"))
        .map(|(_, v)| std::path::PathBuf::from(v))
        .unwrap_or_else(|| victory_home.join("cache"));
    let early = cache_dir.join("pipelines").join("early-pipelines.txt");
    std::fs::read_to_string(&early)
        .ok()
        .is_some_and(|s| s.lines().any(|l| !l.trim().is_empty()))
}

pub struct RunnerState {
    pub status: ProcessStatusPayload,
    pub active_pid: Option<u32>,
    pub session_logs: Vec<ProcessLogLine>,
    pub preload_progress: Option<PreloadProgressPayload>,
    pub pending_play: Option<PendingPlayLaunch>,
    pub skipping_warmup: bool,
    pub last_launch_epoch_secs: Option<u64>,
    pub active_lab_run_id: Option<String>,
    pub active_play_session: Option<ActivePlaySession>,
    pub active_presentmon_session: Option<crate::presentmon::ActivePresentMonSession>,
    pub last_perf_log_candidate: Option<crate::telemetry::PerfLogPromptCandidate>,
    pub perf_log_uploads: crate::telemetry::PerfLogUploadTracker,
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
            preload_progress: None,
            pending_play: None,
            skipping_warmup: false,
            last_launch_epoch_secs: None,
            active_lab_run_id: None,
            active_play_session: None,
            active_presentmon_session: None,
            last_perf_log_candidate: None,
            perf_log_uploads: crate::telemetry::PerfLogUploadTracker::default(),
        }
    }
}

/// Starts PresentMon capture targeting `target_exe_name` (typically `MiniVI.exe`) for a
/// Lab run without ever blocking or failing game launch. Stores the active session on `RunnerState`
/// and emits `presentmon-status` (`state: "recording"` or `"skipped"`).
pub async fn start_presentmon_for_run(
    app: &AppHandle,
    runner: &SharedRunner,
    victory_home: &Path,
    capture: &PendingPresentMonCapture,
    trigger_label: &str,
) -> Result<PresentMonRecordingState, String> {
    {
        let guard = runner.lock().await;
        if let Some(ref existing) = guard.active_presentmon_session {
            return Ok(PresentMonRecordingState {
                active: true,
                run_id: Some(existing.run_id.clone()),
                started_at_unix: Some(existing.started_at_unix),
                note: Some("PresentMon capture is already recording.".to_owned()),
            });
        }
    }
    match crate::presentmon::start_presentmon_capture(
        victory_home,
        capture.resource_dir.as_deref(),
        &capture.run_id,
        &capture.target_exe_name,
    )
    .await
    {
        crate::presentmon::PresentMonStartOutcome::Started(sess) => {
            let started_at_unix = sess.started_at_unix;
            let watch_pid = sess.pid;
            let watch_csv = sess.csv_path.clone();
            let watch_run_id = sess.run_id.clone();
            let note = format!(
                "Recording PresentMon in-world ({trigger_label}) — press F9 or close the game to finish."
            );
            let line = ProcessLogLine {
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                stream: "launcher".to_owned(),
                text: format!("[launcher] {note}"),
            };
            {
                let mut guard = runner.lock().await;
                guard.active_presentmon_session = Some(sess);
                guard.session_logs.push(line.clone());
            }
            let _ = app.emit("process-log", &line);
            let _ = app.emit(
                "presentmon-status",
                serde_json::json!({
                    "state": "recording",
                    "run_id": capture.run_id,
                    "started_at_unix": started_at_unix,
                    "note": note,
                }),
            );

            // Background watchdog: if PresentMon exits early with a non-zero exit code or without
            // writing CSV rows while the game is still running, cleanly reset the UI "Recording"
            // indicator instead of leaving it stuck active.
            if let Some(pid) = watch_pid {
                let watch_app = app.clone();
                let watch_runner = runner.clone();
                let watch_home = victory_home.to_path_buf();
                tokio::spawn(async move {
                    loop {
                        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                        let still_active = {
                            let guard = watch_runner.lock().await;
                            guard.active_presentmon_session.as_ref().is_some_and(|s| {
                                s.run_id == watch_run_id && s.started_at_unix == started_at_unix
                            })
                        };
                        if !still_active {
                            break;
                        }
                        let Some(exit_code) =
                            crate::presentmon::check_presentmon_process_exited(pid)
                        else {
                            continue;
                        };

                        // Re-verify ownership under lock before clearing so we never race with
                        // stop_manual_presentmon_capture or game exit finalization.
                        let taken = {
                            let mut guard = watch_runner.lock().await;
                            let matches =
                                guard.active_presentmon_session.as_ref().is_some_and(|s| {
                                    s.run_id == watch_run_id
                                        && s.started_at_unix == started_at_unix
                                });
                            if matches {
                                guard.active_presentmon_session.take()
                            } else {
                                None
                            }
                        };
                        if taken.is_none() {
                            break;
                        }

                        let has_rows = std::fs::metadata(&watch_csv)
                            .map(|m| m.len() > 64)
                            .unwrap_or(false);
                        let lab_runs_path = crate::lab_runs::lab_runs_file_path();

                        if exit_code == 0 && has_rows {
                            if let Ok(updated) = crate::lab_runs::attach_presentmon_to_run(
                                &lab_runs_path,
                                &watch_home,
                                &watch_run_id,
                                &watch_csv,
                            ) {
                                let frames = updated
                                    .attachments
                                    .presentmon_valid_frames
                                    .unwrap_or(updated.performance.sample_count);
                                let msg = format!(
                                    "PresentMon capture finished ({frames} frames saved)."
                                );
                                let _ = watch_app.emit("lab-runs-updated", ());
                                let _ = watch_app.emit(
                                    "presentmon-status",
                                    serde_json::json!({
                                        "state": "attached",
                                        "run_id": watch_run_id,
                                        "note": msg,
                                    }),
                                );
                                break;
                            }
                        }

                        let err_note = if exit_code != 0 {
                            format!(
                                "PresentMon exited unexpectedly (code {exit_code}) without recording frames. Install the standalone MIT PresentMon console binary in Settings."
                            )
                        } else {
                            "PresentMon stopped without writing frame rows (check ETW permissions or restart capture with F9).".to_owned()
                        };
                        let _ = crate::lab_runs::set_lab_run_presentmon_note(
                            &lab_runs_path,
                            &watch_run_id,
                            Some(err_note.clone()),
                        );
                        let err_line = ProcessLogLine {
                            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                            stream: "launcher".to_owned(),
                            text: format!("[launcher] {err_note}"),
                        };
                        {
                            let mut guard = watch_runner.lock().await;
                            guard.session_logs.push(err_line.clone());
                        }
                        let _ = watch_app.emit("process-log", &err_line);
                        let _ = watch_app.emit("lab-runs-updated", ());
                        let _ = watch_app.emit(
                            "presentmon-status",
                            serde_json::json!({
                                "state": "skipped",
                                "run_id": watch_run_id,
                                "note": err_note,
                            }),
                        );
                        break;
                    }
                });
            }

            Ok(PresentMonRecordingState {
                active: true,
                run_id: Some(capture.run_id.clone()),
                started_at_unix: Some(started_at_unix),
                note: Some(note),
            })
        }
        crate::presentmon::PresentMonStartOutcome::Skipped(note) => {
            let _ = crate::lab_runs::set_lab_run_presentmon_note(
                &crate::lab_runs::lab_runs_file_path(),
                &capture.run_id,
                Some(note.clone()),
            );
            let line = ProcessLogLine {
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                stream: "launcher".to_owned(),
                text: format!("[launcher] {note}"),
            };
            {
                let mut guard = runner.lock().await;
                guard.session_logs.push(line.clone());
            }
            let _ = app.emit("process-log", &line);
            let _ = app.emit("lab-runs-updated", ());
            let _ = app.emit(
                "presentmon-status",
                serde_json::json!({
                    "state": "skipped",
                    "run_id": capture.run_id,
                    "note": note,
                }),
            );
            Err(note)
        }
    }
}

/// Starts manual PresentMon capture for the currently running `MiniVI.exe` session (creating a Lab
/// run record on demand if the user launched outside a PortWatch Lab preset).
pub async fn start_manual_presentmon_capture(
    app: &AppHandle,
    runner: &SharedRunner,
    victory_home: &Path,
    trigger_label: &str,
) -> Result<PresentMonRecordingState, String> {
    let capture = {
        let mut guard = runner.lock().await;
        if let Some(ref existing) = guard.active_presentmon_session {
            return Ok(PresentMonRecordingState {
                active: true,
                run_id: Some(existing.run_id.clone()),
                started_at_unix: Some(existing.started_at_unix),
                note: Some("PresentMon capture is already recording.".to_owned()),
            });
        }
        if guard.status.phase != ProcessPhase::Running {
            return Err("Start MiniXS and load into the game world before starting PresentMon capture.".to_owned());
        }
        let target_exe_name = guard
            .active_play_session
            .as_ref()
            .and_then(|s| s.launch_exe.file_name())
            .and_then(|n| n.to_str())
            .filter(|n| n.to_ascii_lowercase().ends_with(".exe"))
            .unwrap_or("MiniXS.exe")
            .to_owned();
        let resource_dir = guard
            .active_play_session
            .as_ref()
            .and_then(|s| s.presentmon_capture.as_ref())
            .and_then(|c| c.resource_dir.clone());
        let run_id = if let Some(id) = guard.active_lab_run_id.clone() {
            id
        } else {
            let cfg = crate::config::load_config_from(&crate::config::config_file_path());
            let hw = guard
                .active_play_session
                .as_ref()
                .map(|s| s.hardware.clone())
                .unwrap_or_else(crate::hardware::detect_hardware);
            let minivi_ver = guard
                .active_play_session
                .as_ref()
                .map(|s| s.minivi_version.clone())
                .unwrap_or_else(|| "unknown".to_owned());
            let rec = crate::lab_runs::start_lab_run(
                &crate::lab_runs::lab_runs_file_path(),
                victory_home,
                &hw,
                &cfg.active_profile_id,
                &cfg.launch_settings,
                env!("CARGO_PKG_VERSION"),
                &minivi_ver,
            )
            .map_err(|e| format!("Could not create Lab Run for PresentMon capture: {e:#}"))?;
            guard.active_lab_run_id = Some(rec.id.clone());
            let _ = app.emit("lab-runs-updated", ());
            rec.id
        };
        PendingPresentMonCapture {
            run_id,
            target_exe_name,
            resource_dir,
            auto_start_in_world: false,
        }
    };

    start_presentmon_for_run(app, runner, victory_home, &capture, trigger_label).await
}

/// Stops an active in-world PresentMon capture mid-session (e.g. via `F9` or Stop Capture button)
/// and immediately attaches the untouched contiguous CSV to the Lab Run.
pub async fn stop_manual_presentmon_capture(
    app: &AppHandle,
    runner: &SharedRunner,
    victory_home: &Path,
) -> Result<PresentMonRecordingState, String> {
    let session = {
        let mut guard = runner.lock().await;
        guard.active_presentmon_session.take()
    };
    let Some(sess) = session else {
        let note = "PresentMon is not currently recording.".to_owned();
        let _ = app.emit(
            "presentmon-status",
            serde_json::json!({
                "state": "stopped",
                "run_id": null,
                "note": note,
            }),
        );
        return Ok(PresentMonRecordingState {
            active: false,
            run_id: None,
            started_at_unix: None,
            note: Some(note),
        });
    };

    let run_id = sess.run_id.clone();
    let csv_opt = crate::presentmon::stop_presentmon_capture(sess, 3000).await;
    let lab_runs_path = crate::lab_runs::lab_runs_file_path();

    let note = if let Some(csv_path) = csv_opt {
        match crate::lab_runs::attach_presentmon_to_run(
            &lab_runs_path,
            victory_home,
            &run_id,
            &csv_path,
        ) {
            Ok(updated) => {
                let frames = updated.attachments.presentmon_valid_frames.unwrap_or(0);
                let dur = updated
                    .attachments
                    .presentmon_duration_secs
                    .map(crate::lab_runs::format_duration_mmss)
                    .unwrap_or_else(|| "0s".to_owned());
                let fps = updated
                    .performance
                    .avg_fps
                    .map(|v| format!("{v:.1} FPS avg"))
                    .unwrap_or_else(|| "CSV saved".to_owned());
                let p1 = updated
                    .performance
                    .p1_low_fps
                    .map(|v| format!(", {v:.1} FPS 1% low"))
                    .unwrap_or_default();
                format!("PresentMon capture finished ({dur}, {frames} frames: {fps}{p1}).")
            }
            Err(e) => format!("PresentMon stopped, but CSV could not be parsed: {e:#}"),
        }
    } else {
        "PresentMon stopped without writing frame rows (make sure the game is rendering frames)."
            .to_owned()
    };

    let line = ProcessLogLine {
        timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
        stream: "launcher".to_owned(),
        text: format!("[launcher] {note}"),
    };
    {
        let mut guard = runner.lock().await;
        guard.session_logs.push(line.clone());
    }
    let _ = app.emit("process-log", &line);
    let _ = app.emit("lab-runs-updated", ());
    let _ = app.emit(
        "presentmon-status",
        serde_json::json!({
            "state": "stopped",
            "run_id": run_id,
            "note": note,
        }),
    );

    Ok(PresentMonRecordingState {
        active: false,
        run_id: Some(run_id),
        started_at_unix: None,
        note: Some(note),
    })
}

/// Toggles in-world PresentMon capture (used by the global `F9` hotkey while `MiniVI.exe` runs).
pub async fn toggle_presentmon_capture(
    app: &AppHandle,
    runner: &SharedRunner,
    victory_home: &Path,
) {
    let is_recording = runner.lock().await.active_presentmon_session.is_some();
    if is_recording {
        let _ = stop_manual_presentmon_capture(app, runner, victory_home).await;
    } else {
        let _ = start_manual_presentmon_capture(app, runner, victory_home, "F9 hotkey").await;
    }
}

/// Lightweight pass-through `F9` global hotkey watcher active ONLY while `MiniVI.exe` is running.
/// Uses edge-triggered `GetAsyncKeyState(VK_F9)` (same pattern as `start_f12_watcher`).
#[cfg(windows)]
pub fn start_f9_presentmon_watcher(
    app: AppHandle,
    runner: SharedRunner,
    victory_home: std::path::PathBuf,
) -> Arc<std::sync::atomic::AtomicBool> {
    use std::sync::atomic::Ordering;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F9};

    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_flag = stop.clone();
    let rt = tokio::runtime::Handle::current();

    std::thread::spawn(move || {
        let mut was_down = false;
        let mut last_trigger = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(5))
            .unwrap_or_else(std::time::Instant::now);

        while !stop_flag.load(Ordering::Relaxed) {
            let state = unsafe { GetAsyncKeyState(VK_F9.0 as i32) };
            let is_down = (state as u16 & 0x8000) != 0;

            if is_down && !was_down && last_trigger.elapsed() >= std::time::Duration::from_millis(850) {
                last_trigger = std::time::Instant::now();
                let app_c = app.clone();
                let runner_c = runner.clone();
                let home_c = victory_home.clone();
                rt.spawn(async move {
                    toggle_presentmon_capture(&app_c, &runner_c, &home_c).await;
                });
            }
            was_down = is_down;
            std::thread::sleep(std::time::Duration::from_millis(35));
        }
    });

    stop
}

#[cfg(not(windows))]
pub fn start_f9_presentmon_watcher(
    _app: AppHandle,
    _runner: SharedRunner,
    _victory_home: std::path::PathBuf,
) -> Arc<std::sync::atomic::AtomicBool> {
    Arc::new(std::sync::atomic::AtomicBool::new(false))
}

pub type SharedRunner = Arc<Mutex<RunnerState>>;

fn preload_shader_progress_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(\d+)\s+shaders in the cache,\s+file\s+(\d+)\s+of\s+(\d+)\s+\((\d+)\s*%,\s*(\d+)\s*%\s+of bytes\),\s+(\d+)\s*s\b",
        )
        .expect("valid shader preload progress regex")
    })
}

fn preload_shader_done_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(\d+)\s+shaders in the cache,\s+(\d+)\s+do not translate,\s+(\d+)\s*s\b",
        )
        .expect("valid shader preload done regex")
    })
}

fn preload_warm_header_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(\d+)\s+pipelines known,.*?;?\s*(\d+)\s+to make,\s+(\d+)\s+process")
            .expect("valid warm header regex")
    })
}

fn preload_warm_progress_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(\d+)\s+of\s+(\d+),\s+(\d+)\s*s\b").expect("valid warm progress regex")
    })
}

fn preload_warm_done_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(\d+)\s+made in\s+(\d+)\s*s\b").expect("valid warm done regex")
    })
}

fn preload_lib_header_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^into the pipeline library:\s+(\d+)\s+pipelines")
            .expect("valid lib header regex")
    })
}

fn preload_lib_progress_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(\d+)\s+of\s+(\d+)\s+in the library,\s+(\d+)\s*s\b")
            .expect("valid lib progress regex")
    })
}

fn preload_lib_done_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(\d+)\s+of\s+(\d+)\s+in the pipeline library in\s+(\d+)\s*s\b")
            .expect("valid lib done regex")
    })
}

fn preload_generic_ratio_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d+)\s*/\s*(\d+)\s*\((\d+(?:\.\d+)?)\s*%\)")
            .expect("valid generic preload ratio regex")
    })
}

fn estimate_eta(elapsed_secs: u64, pct: f64) -> Option<u64> {
    if elapsed_secs == 0 || pct <= 0.5 || pct >= 100.0 {
        return None;
    }
    let remaining = (elapsed_secs as f64) * (100.0 - pct) / pct;
    if remaining.is_finite() && remaining >= 1.0 {
        Some(remaining.round() as u64)
    } else {
        None
    }
}

/// Computes pipeline-warming ETA from actual pipeline completion rate only after at least
/// 10 seconds elapsed AND >= 100 pipelines compiled so early bursts never produce fake ETAs.
fn estimate_pipeline_eta(elapsed_secs: u64, done: u64, total: u64) -> Option<u64> {
    if elapsed_secs < 10 || done < 100 || total == 0 || done >= total {
        return None;
    }
    let rate = (done as f64) / (elapsed_secs as f64);
    if !rate.is_finite() || rate <= 0.0 {
        return None;
    }
    let remaining = ((total - done) as f64) / rate;
    if remaining.is_finite() && remaining >= 1.0 {
        Some(remaining.round() as u64)
    } else {
        None
    }
}

/// Parses real `MiniVI.exe shaders` / `warm --used` / `preload` stdout lines across stages:
/// 1) Translating shaders (`translate::precompile`) — never reports a misleading file-count ETA
/// 2) Building GPU pipelines (`warm::run`) — reports rate-based ETA only after >= 10s & >= 100 pipelines
/// 3) Packing pipeline library (`warm::into_library`, full offline preload only)
/// plus generic `done/total (pct%)` fallback.
pub fn parse_preload_progress(
    raw_line: &str,
    prev: Option<&PreloadProgressPayload>,
) -> Option<PreloadProgressPayload> {
    let line = raw_line.trim();
    if line.is_empty() {
        return None;
    }
    let is_first_run_warmup = prev.is_some_and(|p| p.is_first_run_warmup);
    let stage_total = prev.map(|p| p.stage_total).unwrap_or(2);
    let is_two_stage = stage_total <= 2;
    let started_at_ms = prev
        .map(|p| p.started_at_ms)
        .filter(|&ts| ts > 0)
        .unwrap_or_else(now_unix_ms);

    // Stage 1: Translating shaders progress (intentionally NO ETA — files 1..29 are tiny while
    // files 30..34 contain ~95% of shaders, so file-count ETA climbs misleadingly).
    if let Some(c) = preload_shader_progress_re().captures(line) {
        let shaders: u64 = c[1].parse().ok()?;
        let file: u64 = c[2].parse().ok()?;
        let files: u64 = c[3].parse().ok()?;
        let file_pct: f64 = c[4].parse().ok()?;
        let bytes_pct: f64 = c[5].parse().ok()?;
        let secs: u64 = c[6].parse().ok()?;
        let pct = (if bytes_pct > 0.0 { bytes_pct } else { file_pct }).clamp(0.0, 100.0);
        let overall = if is_two_stage {
            (pct * 0.30).clamp(0.0, 30.0)
        } else {
            (pct * 0.55).clamp(0.0, 55.0)
        };
        return Some(PreloadProgressPayload {
            active: true,
            is_first_run_warmup,
            stage_index: 1,
            stage_total,
            stage_label: "Translating shaders".to_owned(),
            stage_percent: Some(pct),
            overall_percent: Some(overall),
            completed: Some(shaders),
            total: None,
            detail: format!("{shaders} shaders cached · file {file} / {files}"),
            elapsed_secs: secs,
            eta_secs: None,
            started_at_ms,
        });
    }

    // Stage 1 complete
    if let Some(c) = preload_shader_done_re().captures(line) {
        let shaders: u64 = c[1].parse().ok()?;
        let failed: u64 = c[2].parse().ok()?;
        let secs: u64 = c[3].parse().ok()?;
        return Some(PreloadProgressPayload {
            active: true,
            is_first_run_warmup,
            stage_index: 1,
            stage_total,
            stage_label: "Shaders translated".to_owned(),
            stage_percent: Some(100.0),
            overall_percent: Some(if is_two_stage { 30.0 } else { 55.0 }),
            completed: Some(shaders),
            total: Some(shaders),
            detail: format!("{shaders} shaders cached ({failed} skipped) in {secs}s"),
            elapsed_secs: secs,
            eta_secs: None,
            started_at_ms,
        });
    }

    // Stage 2 start header
    if let Some(c) = preload_warm_header_re().captures(line) {
        let known: u64 = c[1].parse().ok()?;
        let to_make: u64 = c[2].parse().ok()?;
        let procs: u64 = c[3].parse().ok()?;
        let pct = if to_make == 0 { 100.0 } else { 0.0 };
        let overall = if is_two_stage {
            30.0 + pct * 0.70
        } else {
            55.0 + pct * 0.35
        };
        return Some(PreloadProgressPayload {
            active: true,
            is_first_run_warmup,
            stage_index: 2,
            stage_total,
            stage_label: if is_two_stage {
                "Warming used GPU pipelines".to_owned()
            } else {
                "Building GPU pipelines".to_owned()
            },
            stage_percent: Some(pct),
            overall_percent: Some(overall),
            completed: Some(0),
            total: Some(to_make),
            detail: if to_make == 0 {
                format!("All {known} known pipelines already cached")
            } else {
                format!("0 / {to_make} pipelines ({procs} workers)")
            },
            elapsed_secs: 0,
            eta_secs: None,
            started_at_ms,
        });
    }

    // Stage 2 progress (rate-based ETA only after >= 10s elapsed AND >= 100 pipelines compiled)
    if let Some(c) = preload_warm_progress_re().captures(line) {
        let done: u64 = c[1].parse().ok()?;
        let total: u64 = c[2].parse().ok()?;
        let secs: u64 = c[3].parse().ok()?;
        let pct = if total > 0 {
            ((done as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let overall = if is_two_stage {
            (30.0 + pct * 0.70).clamp(30.0, 100.0)
        } else {
            (55.0 + pct * 0.35).clamp(55.0, 90.0)
        };
        return Some(PreloadProgressPayload {
            active: true,
            is_first_run_warmup,
            stage_index: 2,
            stage_total,
            stage_label: if is_two_stage {
                "Warming used GPU pipelines".to_owned()
            } else {
                "Building GPU pipelines".to_owned()
            },
            stage_percent: Some(pct),
            overall_percent: Some(overall),
            completed: Some(done),
            total: Some(total),
            detail: format!("{done} / {total} pipelines compiled"),
            elapsed_secs: secs,
            eta_secs: estimate_pipeline_eta(secs, done, total),
            started_at_ms,
        });
    }

    // Stage 2 done
    if let Some(c) = preload_warm_done_re().captures(line) {
        let made: u64 = c[1].parse().ok()?;
        let secs: u64 = c[2].parse().ok()?;
        return Some(PreloadProgressPayload {
            active: true,
            is_first_run_warmup,
            stage_index: 2,
            stage_total,
            stage_label: "GPU pipelines built".to_owned(),
            stage_percent: Some(100.0),
            overall_percent: Some(if is_two_stage { 100.0 } else { 90.0 }),
            completed: Some(made),
            total: Some(made),
            detail: format!("{made} pipelines compiled in {secs}s"),
            elapsed_secs: secs,
            eta_secs: None,
            started_at_ms,
        });
    }

    // Stage 3 start header
    if let Some(c) = preload_lib_header_re().captures(line) {
        let total: u64 = c[1].parse().ok()?;
        let pct = if total == 0 { 100.0 } else { 0.0 };
        return Some(PreloadProgressPayload {
            active: true,
            is_first_run_warmup,
            stage_index: 3,
            stage_total: 3,
            stage_label: "Packing pipeline library".to_owned(),
            stage_percent: Some(pct),
            overall_percent: Some(90.0 + pct * 0.10),
            completed: Some(0),
            total: Some(total),
            detail: if total == 0 {
                "No loading/slow pipelines to pack".to_owned()
            } else {
                format!("0 / {total} loading & slow pipelines")
            },
            elapsed_secs: 0,
            eta_secs: None,
            started_at_ms,
        });
    }

    // Stage 3 progress
    if let Some(c) = preload_lib_progress_re().captures(line) {
        let done: u64 = c[1].parse().ok()?;
        let total: u64 = c[2].parse().ok()?;
        let secs: u64 = c[3].parse().ok()?;
        let pct = if total > 0 {
            ((done as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        return Some(PreloadProgressPayload {
            active: true,
            is_first_run_warmup,
            stage_index: 3,
            stage_total: 3,
            stage_label: "Packing pipeline library".to_owned(),
            stage_percent: Some(pct),
            overall_percent: Some((90.0 + pct * 0.10).clamp(90.0, 100.0)),
            completed: Some(done),
            total: Some(total),
            detail: format!("{done} / {total} packed in library"),
            elapsed_secs: secs,
            eta_secs: estimate_eta(secs, pct),
            started_at_ms,
        });
    }

    // Stage 3 done
    if let Some(c) = preload_lib_done_re().captures(line) {
        let done: u64 = c[1].parse().ok()?;
        let total: u64 = c[2].parse().ok()?;
        let secs: u64 = c[3].parse().ok()?;
        return Some(PreloadProgressPayload {
            active: true,
            is_first_run_warmup,
            stage_index: 3,
            stage_total: 3,
            stage_label: "Pipeline library ready".to_owned(),
            stage_percent: Some(100.0),
            overall_percent: Some(100.0),
            completed: Some(done),
            total: Some(total),
            detail: format!("{done} / {total} packed in {secs}s"),
            elapsed_secs: secs,
            eta_secs: None,
            started_at_ms,
        });
    }

    // Generic fallback (`120/480 (25%)`)
    if let Some(c) = preload_generic_ratio_re().captures(line) {
        let done: u64 = c[1].parse().ok()?;
        let total: u64 = c[2].parse().ok()?;
        let pct: f64 = c[3].parse::<f64>().ok()?.clamp(0.0, 100.0);
        return Some(PreloadProgressPayload {
            active: true,
            is_first_run_warmup,
            stage_index: 1,
            stage_total: 1,
            stage_label: "Preloading shaders".to_owned(),
            stage_percent: Some(pct),
            overall_percent: Some(pct),
            completed: Some(done),
            total: Some(total),
            detail: line.chars().take(120).collect(),
            elapsed_secs: 0,
            eta_secs: None,
            started_at_ms,
        });
    }

    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrappedSpawn {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

pub fn wrap_for_wine(
    runner: &crate::wine::ResolvedRunner,
    exe: &Path,
    args: &[String],
    is_host_path: &dyn Fn(&str) -> bool,
) -> WrappedSpawn {
    let mut final_args = runner.pre_args.clone();
    final_args.push(exe.to_string_lossy().into_owned());
    let mut after_set = false;
    for arg in args {
        if after_set {
            after_set = false;
            if let Some((k, v)) = arg.split_once('=') {
                if crate::wine::is_path_env_key(k) && v.starts_with('/') {
                    final_args.push(format!("{k}={}", crate::wine::to_wine_path(v)));
                    continue;
                }
            }
        }
        if arg == "--set" {
            after_set = true;
        }
        if is_host_path(arg) {
            final_args.push(crate::wine::to_wine_path(arg));
        } else {
            final_args.push(arg.clone());
        }
    }
    let mut program = runner.program.clone();
    if runner.kind == crate::wine::RunnerKind::Proton {
        let mut shell_args = vec![
            "-c".to_owned(),
            PROTON_SCRIPT.to_owned(),
            program.to_string_lossy().into_owned(),
        ];
        shell_args.append(&mut final_args);
        final_args = shell_args;
        program = PathBuf::from("/bin/sh");
    }
    WrappedSpawn {
        program,
        args: final_args,
        env: runner.env.clone(),
    }
}

/// `proton run` starts programs through its `steam.exe`, which gives them a console window of
/// their own, so their output never reaches the launcher. `runinprefix` keeps the pipes but does
/// not create or update the prefix; any other verb does, and `getcompatpath` opens nothing.
/// `$0` is the proton script.
const PROTON_SCRIPT: &str = r#""$0" getcompatpath / >/dev/null 2>&1; exec "$0" "$@""#;

pub fn convert_path_env(env: &mut Vec<(String, String)>) {
    for (k, v) in env.iter_mut() {
        if crate::wine::is_path_env_key(k) && v.starts_with('/') {
            *v = crate::wine::to_wine_path(v);
        }
    }
}

/// Builds a Tokio command that executes either a native `.exe` directly (wrapped through the
/// configured Wine-family runner on Linux) or a `.bat`/`.cmd` mock stub cleanly via `cmd.exe /C`,
/// with `CREATE_NO_WINDOW` on Windows.
pub fn build_command(exe_path: &Path, args: &[String], working_dir: Option<&Path>) -> Command {
    let is_batch = exe_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("bat") || e.eq_ignore_ascii_case("cmd"));

    let is_exe = exe_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));

    #[cfg(windows)]
    let mut cmd = if is_batch {
        let mut c = Command::new("cmd.exe");
        c.arg("/C").arg(exe_path);
        c.args(args);
        c
    } else {
        let _ = is_exe;
        let mut c = Command::new(exe_path);
        c.args(args);
        c
    };

    #[cfg(not(windows))]
    let mut cmd = if is_exe {
        let _ = is_batch;
        match crate::wine::resolve_runner(
            &crate::wine::active_runner(),
            &crate::wine::which_on_path,
        ) {
            Ok(resolved) => {
                let wrapped = wrap_for_wine(&resolved, exe_path, args, &|s| {
                    s.starts_with('/') && Path::new(s).exists()
                });
                let mut c = Command::new(&wrapped.program);
                c.args(&wrapped.args);
                for (k, v) in &wrapped.env {
                    c.env(k, v);
                }
                c
            }
            Err(msg) => {
                let mut c = Command::new("sh");
                c.args(["-c", "printf '%s\\n' \"$1\" >&2; exit 127", "_", &msg]);
                c
            }
        }
    } else {
        let _ = is_batch;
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

    #[cfg(not(windows))]
    crate::wine::strip_appimage_env(cmd.as_std_mut());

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
    #[cfg(not(windows))]
    {
        let mut owned_env: Vec<(String, String)> = extra_env
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        if exe_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            convert_path_env(&mut owned_env);
        }
        for (k, v) in &owned_env {
            cmd.env(k, v);
        }
    }
    #[cfg(windows)]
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
#[allow(clippy::too_many_arguments)]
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
    spawn_managed_process_inner(
        app,
        runner,
        exe_path,
        args,
        extra_env,
        phase,
        task_label,
        clear_logs,
        None,
    )
    .await
}

/// Spawns a managed process with an optional follow-up `PendingPlayLaunch` that auto-launches
/// as soon as first-time shader warmup completes cleanly (or immediately when the user clicks Skip).
#[allow(clippy::too_many_arguments)]
pub async fn spawn_managed_process_with_followup(
    app: AppHandle,
    runner: SharedRunner,
    exe_path: std::path::PathBuf,
    args: Vec<String>,
    extra_env: Vec<(String, String)>,
    phase: ProcessPhase,
    task_label: String,
    clear_logs: bool,
    followup_play: Option<PendingPlayLaunch>,
) -> Result<()> {
    spawn_managed_process_inner(
        app,
        runner,
        exe_path,
        args,
        extra_env,
        phase,
        task_label,
        clear_logs,
        followup_play,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
fn spawn_managed_process_inner(
    app: AppHandle,
    runner: SharedRunner,
    exe_path: std::path::PathBuf,
    args: Vec<String>,
    extra_env: Vec<(String, String)>,
    phase: ProcessPhase,
    task_label: String,
    clear_logs: bool,
    followup_play: Option<PendingPlayLaunch>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send>> {
    Box::pin(async move {
    let is_first_run_warmup = followup_play
        .as_ref()
        .is_some_and(|p| p.launch_game_after);
    let is_full_offline_preload = args.first().is_some_and(|a| a.eq_ignore_ascii_case("preload"));
    {
        let mut guard = runner.lock().await;
        if guard.active_pid.is_some() {
            anyhow::bail!("Another MiniVI task is already running. Wait for it to finish or stop it first.");
        }
        if clear_logs {
            guard.session_logs.clear();
            if matches!(phase, ProcessPhase::Running | ProcessPhase::Preloading) {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                guard.last_launch_epoch_secs = Some(now);
            }
        }
        let is_warm_used_step = followup_play
            .as_ref()
            .is_some_and(|p| p.warm_used_in_progress);
        guard.pending_play = followup_play;
        guard.skipping_warmup = false;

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
            message: if is_first_run_warmup {
                "Warming shaders for this MiniVI update — one-time per build so models & terrain load cleanly.".to_owned()
            } else {
                format!("{task_label} in progress...")
            },
        };
        let _ = app.emit("process-status", &guard.status);

        if phase == ProcessPhase::Preloading {
            let mut init = if is_warm_used_step {
                PreloadProgressPayload::initial_warm_used(is_first_run_warmup)
            } else {
                PreloadProgressPayload::initial_with_stages(
                    is_first_run_warmup,
                    if is_full_offline_preload { 3 } else { 2 },
                )
            };
            if is_warm_used_step {
                if let Some(prev_start_secs) = guard.last_launch_epoch_secs.filter(|&s| s > 0) {
                    init.started_at_ms = prev_start_secs.saturating_mul(1000);
                }
            }
            guard.preload_progress = Some(init.clone());
            let _ = app.emit("preload-progress", Some(&init));
        } else {
            guard.preload_progress = None;
            let _ = app.emit("preload-progress", Option::<&PreloadProgressPayload>::None);
        }
    }

    let working_dir = exe_path.parent().map(Path::to_path_buf);
    let mut cmd = build_command(&exe_path, &args, working_dir.as_deref());
    let is_lab_isolated = extra_env
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("LARP_NO_MODS") && v.trim() == "1");
    if is_lab_isolated {
        for key in crate::config::PORTWATCH_LAB_STRIPPED_ENV_KEYS {
            cmd.env_remove(key);
        }
    }
    let shots_dir = crate::screenshots::screenshots_dir(&crate::config::victory_home_dir());
    let _ = std::fs::create_dir_all(&shots_dir);
    let mut launch_env = extra_env.clone();
    // Delete any stale `f10-sync.json` right before spawning `MiniXS.exe play` so previous
    // sessions never bleed into a fresh launch.
    if phase == ProcessPhase::Running {
        if let Some((_, raw_sync_path)) = launch_env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("LARP_F10_SYNC_PATH"))
        {
            let host_sync_path = PathBuf::from(raw_sync_path);
            if let Some(parent) = host_sync_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::remove_file(&host_sync_path);
        }
    }
    if !launch_env
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("LARP_SCREENSHOT_DIR"))
    {
        launch_env.push((
            "LARP_SCREENSHOT_DIR".to_owned(),
            shots_dir.to_string_lossy().into_owned(),
        ));
    }
    #[cfg(not(windows))]
    if exe_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        convert_path_env(&mut launch_env);
    }
    for (k, v) in &launch_env {
        cmd.env(k, v);
    }
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            remove_active_session_at(&active_session_file_path());
            let orphan_pm = {
                let mut guard = runner.lock().await;
                guard.preload_progress = None;
                guard.active_play_session = None;
                guard.active_lab_run_id = None;
                let _ = app.emit("preload-progress", Option::<&PreloadProgressPayload>::None);
                guard.status = ProcessStatusPayload {
                    phase: ProcessPhase::ExitedWithError,
                    task_label,
                    exit_code: Some(-1),
                    message: format!("Failed to start executable: {e}"),
                };
                let _ = app.emit("process-status", &guard.status);
                guard.active_presentmon_session.take()
            };
            if let Some(pm_sess) = orphan_pm {
                tokio::spawn(async move {
                    let _ = crate::presentmon::wait_and_finalize_presentmon(pm_sess, 500).await;
                });
            }
            return Err(e.into());
        }
    };

    let pid = child.id();
    let active_session_to_persist: Option<ActiveSessionRecord> = {
        let mut guard = runner.lock().await;
        guard.active_pid = pid;
        if let (Some(pid_val), Some(sess)) = (pid, guard.active_play_session.as_ref()) {
            Some(ActiveSessionRecord {
                pid: pid_val,
                started_at_unix: sess.started_at,
                minivi_version: sess.minivi_version.clone(),
                active_profile_id: sess.active_profile_id.clone(),
                log_dir: crate::config::victory_home_dir()
                    .join("logs")
                    .to_string_lossy()
                    .into_owned(),
                lab_run_id: guard.active_lab_run_id.clone(),
                task_label: Some(sess.task_label.clone()),
            })
        } else {
            None
        }
    };
    if let Some(rec) = active_session_to_persist {
        let _ = save_active_session_to(&active_session_file_path(), &rec);
    }

    // Start lightweight pass-through F12 screenshot & F9 PresentMon watchers while MiniVI.exe runs
    // (never swallows keys so MiniVI.exe's native capture and in-game controls continue working).
    let (f12_stop, f9_stop) = if matches!(phase, ProcessPhase::Running | ProcessPhase::Preloading)
        && !is_first_run_warmup
    {
        (
            Some(crate::screenshots::start_f12_watcher(
                app.clone(),
                runner.clone(),
                crate::config::victory_home_dir(),
            )),
            Some(start_f9_presentmon_watcher(
                app.clone(),
                runner.clone(),
                crate::config::victory_home_dir(),
            )),
        )
    } else {
        (None, None)
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let runner_out = runner.clone();
    let app_out = app.clone();
    let out_task = tokio::spawn(async move {
        let mut in_world_tracker = InWorldAutoStartTracker::new(10);
        if let Some(s) = stdout {
            let mut reader = BufReader::new(s).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let entry = ProcessLogLine {
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    stream: "stdout".to_owned(),
                    text: line,
                };
                let mut emit_preload: Option<Option<PreloadProgressPayload>> = None;
                let mut emit_status: Option<ProcessStatusPayload> = None;
                let mut auto_start_pm: Option<PendingPresentMonCapture> = None;
                {
                    let mut g = runner_out.lock().await;
                    g.session_logs.push(entry.clone());
                    if g.session_logs.len() > 8000 {
                        let excess = g.session_logs.len() - 8000;
                        g.session_logs.drain(0..excess);
                    }
                    if g.status.phase == ProcessPhase::Preloading {
                        if entry.text.contains("Starting the game.") {
                            g.preload_progress = None;
                            emit_preload = Some(None);
                            g.status.phase = ProcessPhase::Running;
                            g.status.message = format!("{} running...", g.status.task_label);
                            emit_status = Some(g.status.clone());
                        } else if let Some(prog) =
                            parse_preload_progress(&entry.text, g.preload_progress.as_ref())
                        {
                            g.preload_progress = Some(prog.clone());
                            emit_preload = Some(Some(prog));
                        }
                    }
                    // Optional silent ETW auto-start once in-world (`draws/frame >= 500` for ~10s).
                    if g.status.phase == ProcessPhase::Running
                        && g.active_presentmon_session.is_none()
                        && in_world_tracker.observe_line(&entry.text, std::time::Instant::now())
                    {
                        if let Some(cap) = g
                            .active_play_session
                            .as_ref()
                            .and_then(|s| s.presentmon_capture.as_ref())
                            .filter(|c| c.auto_start_in_world)
                        {
                            if crate::presentmon::check_etw_permission().etw_ready() {
                                auto_start_pm = Some(cap.clone());
                            }
                        }
                    }
                }
                let _ = app_out.emit("process-log", &entry);
                if let Some(p) = emit_preload {
                    let _ = app_out.emit("preload-progress", p);
                }
                if let Some(st) = emit_status {
                    let _ = app_out.emit("process-status", st);
                }
                if let Some(pm_cap) = auto_start_pm {
                    let app_pm = app_out.clone();
                    let runner_pm = runner_out.clone();
                    tokio::spawn(async move {
                        let _ = start_presentmon_for_run(
                            &app_pm,
                            &runner_pm,
                            &crate::config::victory_home_dir(),
                            &pm_cap,
                            "silent in-world auto-start",
                        )
                        .await;
                    });
                }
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
        if let Some(stop) = f12_stop {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(stop) = f9_stop {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let _ = out_task.await;
        let _ = err_task.await;

        let auto_launch_next: Option<PendingPlayLaunch>;
        let mut silent_restart_next: Option<(
            std::path::PathBuf,
            Vec<String>,
            Vec<(String, String)>,
            String,
            Option<PendingPresentMonCapture>,
            Option<crate::presentmon::ActivePresentMonSession>,
        )> = None;
        let mut finished_lab_run: Option<(String, Option<i32>)> = None;
        let mut finished_play_session: Option<(ActivePlaySession, Option<i32>, String)> = None;
        let mut finished_presentmon: Option<crate::presentmon::ActivePresentMonSession> = None;
        {
            let mut guard = runner.lock().await;
            guard.active_pid = None;
            guard.preload_progress = None;
            let _ = app.emit("preload-progress", Option::<&PreloadProgressPayload>::None);

            // If `skip_warmup_and_launch` terminated this preload intentionally, stay quiet
            // so the caller immediately transitions into launching the game without an error flash.
            if guard.skipping_warmup {
                return;
            }

            let succeeded = matches!(&wait_result, Ok(st) if st.success());
            let raw_exit_code = wait_result.as_ref().ok().and_then(|st| st.code());
            let was_warm_used = guard
                .pending_play
                .as_ref()
                .is_some_and(|p| p.warm_used_in_progress);
            if succeeded {
                auto_launch_next = guard.pending_play.take();
            } else if was_warm_used {
                // Gracefully skip `warm --used` if the active exe doesn't support `--used`
                // or has no used-pipeline list yet — `preload` already completed cleanly.
                auto_launch_next = guard.pending_play.take();
                let skip_warm_line = ProcessLogLine {
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    stream: "launcher".to_owned(),
                    text: "[launcher] warm --used unavailable on this build — continuing to game launch."
                        .to_owned(),
                };
                guard.session_logs.push(skip_warm_line.clone());
                let _ = app.emit("process-log", &skip_warm_line);
            } else {
                guard.pending_play = None;
                auto_launch_next = None;
            }

            // Silent first-launch restart support (exit code 75): keep the Play session, Stop
            // button, logs, Lab run, and PresentMon seamless (capped at 1 auto-restart per Play).
            let will_silent_restart = auto_launch_next.is_none()
                && guard.active_play_session.as_ref().is_some_and(|s| {
                    should_auto_restart_play(raw_exit_code, s.killed_by_user, s.auto_restarts_done)
                });

            if will_silent_restart {
                let old_pm = guard.active_presentmon_session.take();
                let restart_info = guard.active_play_session.as_mut().map(|sess| {
                    sess.auto_restarts_done = sess.auto_restarts_done.saturating_add(1);
                    (
                        sess.launch_exe.clone(),
                        sess.launch_args.clone(),
                        sess.launch_env.clone(),
                        sess.task_label.clone(),
                        sess.presentmon_capture.clone(),
                    )
                });
                if let Some((
                    launch_exe,
                    launch_args,
                    launch_env,
                    restart_task_label,
                    pm_cap,
                )) = restart_info
                {
                    let restart_msg =
                        "Finishing first-launch optimization — restarting automatically..."
                            .to_owned();
                    let restart_line = ProcessLogLine {
                        timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                        stream: "launcher".to_owned(),
                        text: format!("[launcher] {restart_msg}"),
                    };
                    guard.session_logs.push(restart_line.clone());
                    let _ = app.emit("process-log", &restart_line);

                    guard.status = ProcessStatusPayload {
                        phase: ProcessPhase::Running,
                        task_label: restart_task_label.clone(),
                        exit_code: None,
                        message: restart_msg,
                    };
                    let _ = app.emit("process-status", &guard.status);

                    silent_restart_next = Some((
                        launch_exe,
                        launch_args,
                        launch_env,
                        restart_task_label,
                        pm_cap,
                        old_pm,
                    ));
                }
            } else if let Some(ref next_play) = auto_launch_next {
                if !next_play.warm_used_after_preload && next_play.launch_game_after {
                    let done_line = ProcessLogLine {
                        timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                        stream: "launcher".to_owned(),
                        text: "[launcher] Per-build shader warmup finished — launching game now."
                            .to_owned(),
                    };
                    guard.session_logs.push(done_line.clone());
                    let _ = app.emit("process-log", &done_line);
                }
            } else {
                let killed_by_user = guard
                    .active_play_session
                    .as_ref()
                    .is_some_and(|s| s.killed_by_user);
                let (raw_code, wait_err_str) = match &wait_result {
                    Ok(st) => (st.code(), None),
                    Err(e) => (None, Some(e.to_string())),
                };
                let (final_phase, exit_code, message) = classify_process_exit(
                    &task_label,
                    raw_code,
                    wait_err_str.as_deref(),
                    killed_by_user,
                );

                if let Some(run_id) = guard.active_lab_run_id.take() {
                    finished_lab_run = Some((run_id, exit_code));
                }
                finished_presentmon = guard.active_presentmon_session.take();
                if let Some(session) = guard.active_play_session.take() {
                    let stderr_tail = guard
                        .session_logs
                        .iter()
                        .rev()
                        .filter(|l| l.stream == "stderr")
                        .take(40)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .map(|l| l.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    finished_play_session = Some((session, exit_code, stderr_tail));
                }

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
            }
        }

        if let Some((
            restart_exe,
            restart_args,
            restart_env,
            restart_label,
            _restart_pm_cap,
            old_pm,
        )) = silent_restart_next
        {
            if let Some(pm_sess) = old_pm {
                let _ = crate::presentmon::wait_and_finalize_presentmon(pm_sess, 1000).await;
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            let _ = spawn_managed_process_inner(
                app,
                runner,
                restart_exe,
                restart_args,
                restart_env,
                ProcessPhase::Running,
                restart_label,
                false,
                None,
            )
            .await;
            return;
        }

        if auto_launch_next.is_none() {
            remove_active_session_at(&active_session_file_path());
        }

        let victory_home = crate::config::victory_home_dir();
        finalize_finished_play_session(
            &app,
            &runner,
            finished_lab_run,
            finished_play_session,
            finished_presentmon,
        )
        .await;

        if let Some(mut play) = auto_launch_next {
            if play.warm_used_after_preload {
                play.warm_used_after_preload = false;
                if has_used_pipeline_list(&victory_home, &play.extra_env) {
                    play.warm_used_in_progress = true;
                    let warm_line = ProcessLogLine {
                        timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                        stream: "launcher".to_owned(),
                        text: "[launcher] Shader preload finished — running warm --used for previously used pipelines."
                            .to_owned(),
                    };
                    {
                        let mut guard = runner.lock().await;
                        guard.session_logs.push(warm_line.clone());
                    }
                    let _ = app.emit("process-log", &warm_line);
                    let warm_exe = play.exe_path.clone();
                    let warm_env = play.extra_env.clone();
                    let _ = spawn_managed_process_inner(
                        app,
                        runner,
                        warm_exe,
                        vec!["warm".to_owned(), "--used".to_owned()],
                        warm_env,
                        ProcessPhase::Preloading,
                        "Warming used GPU pipelines".to_owned(),
                        false,
                        Some(play),
                    )
                    .await;
                    return;
                } else {
                    let skip_line = ProcessLogLine {
                        timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                        stream: "launcher".to_owned(),
                        text: "[launcher] No used-pipeline list recorded yet — skipping warm --used and launching game."
                            .to_owned(),
                    };
                    {
                        let mut guard = runner.lock().await;
                        guard.session_logs.push(skip_line.clone());
                    }
                    let _ = app.emit("process-log", &skip_line);
                }
            }

            // Only record the build SHA after warmup completes cleanly so repeat launches
            // on the same MiniVI build start instantly.
            if let Some(ref sha) = play.build_sha {
                let cfg_path = crate::config::config_file_path();
                let mut disk_cfg = crate::config::load_config_from(&cfg_path);
                if crate::config::record_warmed_build_sha(&mut disk_cfg, sha) {
                    let _ = crate::config::save_config_to(&cfg_path, &disk_cfg);
                }
            }

            if !play.launch_game_after {
                let done_line = ProcessLogLine {
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    stream: "launcher".to_owned(),
                    text: "[launcher] Fast shader & used-pipeline warmup finished cleanly."
                        .to_owned(),
                };
                {
                    let mut guard = runner.lock().await;
                    guard.session_logs.push(done_line.clone());
                    guard.status = ProcessStatusPayload {
                        phase: ProcessPhase::ExitedOk,
                        task_label: play.task_label,
                        exit_code: Some(0),
                        message: "Fast shader & used-pipeline warmup finished cleanly.".to_owned(),
                    };
                    let _ = app.emit("process-status", &guard.status);
                }
                let _ = app.emit("process-log", &done_line);
                return;
            }
            {
                let mut guard = runner.lock().await;
                if play.lab_run_id.is_some() {
                    guard.active_lab_run_id = play.lab_run_id;
                }
                if let Some(mut sess) = play.play_session {
                    sess.started_at = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(sess.started_at);
                    guard.active_play_session = Some(sess);
                }
            }
            let _ = spawn_managed_process_inner(
                app,
                runner,
                play.exe_path,
                play.args,
                play.extra_env,
                ProcessPhase::Running,
                play.task_label,
                false,
                None,
            )
            .await;
        }
    });

    Ok(())
    })
}

/// Stops an in-progress first-time shader warmup and immediately launches the queued game run.
/// Shaders already translated during the partial warmup remain saved in cache.
pub async fn skip_warmup_and_launch(app: AppHandle, runner: SharedRunner) -> Result<()> {
    let (pid, pending) = {
        let mut guard = runner.lock().await;
        let pending = guard
            .pending_play
            .take()
            .ok_or_else(|| anyhow::anyhow!("No first-time shader warmup is currently running."))?;
        guard.skipping_warmup = true;
        guard.preload_progress = None;
        let _ = app.emit("preload-progress", Option::<&PreloadProgressPayload>::None);
        (guard.active_pid, pending)
    };

    if let Some(pid) = pid {
        stop_process_tree(pid).await;
        // Wait briefly for the preload exit task to release `active_pid`.
        for _ in 0..20 {
            if runner.lock().await.active_pid.is_none() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }

    {
        let mut guard = runner.lock().await;
        guard.active_pid = None;
        guard.skipping_warmup = false;
        if pending.lab_run_id.is_some() {
            guard.active_lab_run_id = pending.lab_run_id;
        }
        if let Some(mut sess) = pending.play_session {
            sess.started_at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(sess.started_at);
            guard.active_play_session = Some(sess);
        }
        let skip_line = ProcessLogLine {
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            stream: "launcher".to_owned(),
            text: "[launcher] First-time shader warmup skipped — launching game now (translated shaders stay cached).".to_owned(),
        };
        guard.session_logs.push(skip_line.clone());
        let _ = app.emit("process-log", &skip_line);
    }

    spawn_managed_process(
        app,
        runner,
        pending.exe_path,
        pending.args,
        pending.extra_env,
        ProcessPhase::Running,
        pending.task_label,
        false,
    )
    .await
}

/// Classifies a completed child process exit, honoring `killed_by_user` and Windows user-close
/// exit codes (`0xC000013A`, `0x40010004`) so pressing Stop never shows a crash error.
pub fn classify_process_exit(
    task_label: &str,
    exit_code: Option<i32>,
    wait_err: Option<&str>,
    killed_by_user: bool,
) -> (ProcessPhase, Option<i32>, String) {
    if killed_by_user {
        return (
            ProcessPhase::ExitedOk,
            exit_code,
            format!("{task_label} stopped by user."),
        );
    }
    if let Some(err) = wait_err {
        return (
            ProcessPhase::ExitedWithError,
            Some(-1),
            format!("Process error: {err}"),
        );
    }
    match exit_code {
        Some(0) => (
            ProcessPhase::ExitedOk,
            Some(0),
            format!("{task_label} finished cleanly."),
        ),
        Some(code) if code == crate::config::SILENT_RESTART_EXIT_CODE => (
            ProcessPhase::ExitedOk,
            Some(code),
            format!("{task_label} exited cleanly for restart (code 75)."),
        ),
        code if crate::doctor::is_user_termination_exit_code(code) => (
            ProcessPhase::ExitedOk,
            code,
            format!("{task_label} stopped by user."),
        ),
        Some(code) => (
            ProcessPhase::ExitedWithError,
            Some(code),
            format!("{task_label} exited with code {code}. Open Logs & Report for diagnosis."),
        ),
        None => (
            ProcessPhase::ExitedWithError,
            Some(-1),
            format!("{task_label} exited with code -1. Open Logs & Report for diagnosis."),
        ),
    }
}

/// Decides `(should_save_sidecar, should_auto_popup)` after running MiniXS Doctor on an ended
/// session. When `killed_by_user` is `true`, NEVER auto-popup, and only quietly save a sidecar
/// if an explicit (non-fallback `MXS-501`) log signature was matched.
pub fn decide_post_session_doctor_action(
    killed_by_user: bool,
    exit_code: Option<i32>,
    report: &crate::doctor::DoctorReport,
) -> (bool, bool) {
    if killed_by_user {
        let has_explicit_log_issue =
            report.primary_code != "MXS-000" && report.primary_code != "MXS-501";
        return (has_explicit_log_issue, false);
    }
    let abnormal_exit = crate::doctor::is_abnormal_exit(exit_code);
    let has_issue = report.primary_code != "MXS-000";
    let should_save = abnormal_exit || has_issue;
    let should_popup = abnormal_exit || (has_issue && report.severity == "error");
    (should_save, should_popup)
}

/// Consumes `f10-sync.json` at `sync_path` into both the live in-memory `AppState.config` and
/// on-disk `config.json`, emitting `"f10-settings-synced"` when any settings changed.
pub async fn sync_f10_settings_from_disk(
    app: &AppHandle,
    sync_path: &Path,
) -> Result<Option<crate::config::F10SettingsSyncedPayload>> {
    if !sync_path.is_file() {
        return Ok(None);
    }
    let cfg_path = crate::config::config_file_path();
    let synced = if let Some(state) = app.try_state::<crate::AppState>() {
        let mut cfg = state.config.lock().await;
        let res = crate::config::consume_f10_sync_file(sync_path, &mut cfg)?;
        if res.is_some() {
            crate::config::save_config_to(&cfg_path, &cfg)?;
        }
        res
    } else {
        let mut cfg = crate::config::load_config_from(&cfg_path);
        let res = crate::config::consume_f10_sync_file(sync_path, &mut cfg)?;
        if res.is_some() {
            crate::config::save_config_to(&cfg_path, &cfg)?;
        }
        res
    };
    if let Some(ref payload) = synced {
        let _ = app.emit("f10-settings-synced", payload);
    }
    Ok(synced)
}

/// Finalizes a finished gameplay session (called by both normal managed exits and re-attached
/// orphaned-process exits): attaches PresentMon CSVs, finalizes Lab Runs, parses `minivi-play-*.log`,
/// sends anonymous `game_exit` telemetry (if opted in), and surfaces the post-run Share Logs flow.
async fn finalize_finished_play_session(
    app: &AppHandle,
    runner: &SharedRunner,
    finished_lab_run: Option<(String, Option<i32>)>,
    finished_play_session: Option<(ActivePlaySession, Option<i32>, String)>,
    finished_presentmon: Option<crate::presentmon::ActivePresentMonSession>,
) {
    // Brief pause so MiniVI.exe finishes flushing minivi-play-*.log & f10-sync.json before parsing.
    if finished_lab_run.is_some() || finished_play_session.is_some() {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }

    // Consume any in-game F10 setting edits immediately on game exit.
    if let Some((ref session, _, _)) = finished_play_session {
        let sync_path = session.f10_sync_path.clone().unwrap_or_else(|| {
            let cfg = crate::config::load_config_from(&crate::config::config_file_path());
            crate::config::f10_sync_file_path(
                &crate::config::victory_home_dir(),
                &cfg.launch_settings,
            )
        });
        let _ = sync_f10_settings_from_disk(app, &sync_path).await;
    }

    // Wait up to 3s for automatic PresentMon capture to flush & exit cleanly (or terminate gracefully).
    let had_presentmon_session = finished_presentmon.is_some();
    let captured_presentmon_csv = if let Some(pm_sess) = finished_presentmon {
        crate::presentmon::wait_and_finalize_presentmon(pm_sess, 3000).await
    } else {
        None
    };

    let victory_home = crate::config::victory_home_dir();
    let lab_runs_path = crate::lab_runs::lab_runs_file_path();
    let mut finalized_lab_record: Option<crate::lab_runs::LabRunRecord> = None;
    if let Some((run_id, exit_code)) = finished_lab_run {
        if let Ok(rec) =
            crate::lab_runs::finalize_lab_run(&lab_runs_path, &victory_home, &run_id, exit_code)
        {
            finalized_lab_record = rec;
        }
        if let Some(csv_path) = captured_presentmon_csv {
            let valid_frames = std::fs::read_to_string(&csv_path)
                .ok()
                .and_then(|txt| crate::lab_runs::parse_presentmon_csv(&txt).ok())
                .map(|p| p.valid_frames)
                .unwrap_or(0);
            if valid_frames > 0 {
                if let Ok(updated) = crate::lab_runs::attach_presentmon_to_run(
                    &lab_runs_path,
                    &victory_home,
                    &run_id,
                    &csv_path,
                ) {
                    let shown_frames = updated
                        .attachments
                        .presentmon_valid_frames
                        .unwrap_or(valid_frames);
                    let fps_str = updated
                        .performance
                        .avg_fps
                        .map(|v| format!("{v:.1} FPS avg"))
                        .unwrap_or_else(|| "FPS recorded".to_owned());
                    let p1_str = updated
                        .performance
                        .p1_low_fps
                        .map(|v| format!(", {v:.1} FPS 1% low"))
                        .unwrap_or_default();
                    let dur_note = updated
                        .attachments
                        .presentmon_duration_secs
                        .map(|d| format!(" · {}", crate::lab_runs::format_duration_mmss(d)))
                        .unwrap_or_default();
                    let pm_line = ProcessLogLine {
                        timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                        stream: "launcher".to_owned(),
                        text: format!(
                            "[launcher] PresentMon CSV attached ({shown_frames} frames: {fps_str}{p1_str}{dur_note})."
                        ),
                    };
                    {
                        let mut guard = runner.lock().await;
                        guard.session_logs.push(pm_line.clone());
                    }
                    let _ = app.emit("process-log", &pm_line);
                    let _ = app.emit(
                        "presentmon-status",
                        serde_json::json!({
                            "state": "attached",
                            "run_id": run_id,
                            "note": format!("PresentMon captured {shown_frames} frames ({fps_str}{p1_str})."),
                        }),
                    );
                    finalized_lab_record = Some(updated);
                }
            } else {
                let note = "PresentMon captured 0 frames (session ended before presenting or ETW blocked).".to_owned();
                let _ = crate::lab_runs::set_lab_run_presentmon_note(
                    &lab_runs_path,
                    &run_id,
                    Some(note),
                );
            }
        } else if had_presentmon_session {
            let note = "PresentMon finished without writing frame rows (session may have closed before presenting).".to_owned();
            let _ = crate::lab_runs::set_lab_run_presentmon_note(
                &lab_runs_path,
                &run_id,
                Some(note),
            );
            let _ = app.emit(
                "presentmon-status",
                serde_json::json!({
                    "state": "idle",
                    "run_id": run_id,
                    "note": "",
                }),
            );
        }
        let _ = app.emit("lab-runs-updated", ());

        // Part 3: Emit a clean post-run banner trigger on Play when a PortWatch Lab run
        // finished cleanly with >= 60s of recorded in-world / PresentMon data.
        if let Some(ref rec) = finalized_lab_record {
            let is_portwatch = rec.preset == "portwatch-normal" || rec.preset == "portwatch-rt";
            let is_clean = rec.stability.exit_code.is_none_or(|c| c == 0)
                && rec.stability.device_removed_count == 0
                && rec.stability.fatal_error_count == 0;
            let recorded_secs = rec
                .attachments
                .presentmon_duration_secs
                .or(rec.performance.session_duration_secs)
                .unwrap_or(0.0);
            if is_portwatch && is_clean && recorded_secs >= 60.0 {
                let _ = app.emit(
                    "lab-run-ready",
                    serde_json::json!({
                        "run_id": rec.id,
                        "preset": rec.preset,
                        "minivi_version": rec.settings_summary.minivi_version,
                        "avg_fps": rec.performance.avg_fps,
                        "duration_secs": recorded_secs,
                        "presentmon_ready": rec.attachments.presentmon_ready,
                    }),
                );
            }
        }
    }

    if let Some((session, exit_code, stderr_tail)) = finished_play_session {
        let ended_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(session.started_at);
        let cfg_path = crate::config::config_file_path();
        let mut latest_cfg = crate::config::load_config_from(&cfg_path);
        let mut cfg_dirty = crate::telemetry::ensure_telemetry_install_id(&mut latest_cfg);
        let play_duration_secs = ended_at.saturating_sub(session.started_at);
        let completed_or_played = matches!(
            exit_code,
            Some(0) | Some(crate::config::SILENT_RESTART_EXIT_CODE)
        ) || (session.killed_by_user && play_duration_secs >= 15);
        if completed_or_played {
            if let Some(ref sha) = session.build_sha {
                if crate::config::record_warmed_build_sha(&mut latest_cfg, sha) {
                    cfg_dirty = true;
                }
            }
        }
        if cfg_dirty {
            let _ = crate::config::save_config_to(&cfg_path, &latest_cfg);
        }
        let data_dir_path = latest_cfg
            .launch_settings
            .data_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from);
        let metrics = crate::telemetry::collect_session_exit_metrics(
            &victory_home,
            data_dir_path.as_deref(),
            session.started_at,
            ended_at.max(session.started_at),
            exit_code,
            session.killed_by_user,
            if stderr_tail.trim().is_empty() {
                None
            } else {
                Some(stderr_tail.as_str())
            },
            finalized_lab_record.as_ref(),
        );
        if latest_cfg.telemetry_opt_in == Some(true) {
            crate::telemetry::dispatch_game_exit_telemetry(
                &latest_cfg,
                &session.hardware,
                env!("CARGO_PKG_VERSION"),
                &metrics,
            );
        }

        // Crowdsourced pipeline hash delta contribution: strictly opt-in, runs asynchronously with
        // 5s timeout and 24h cooldown on clean exits OR user-stopped sessions >= 60s.
        if (!session.killed_by_user && exit_code == Some(0))
            || (session.killed_by_user && play_duration_secs >= 60)
        {
            let cfg_for_pipelines = latest_cfg.clone();
            tokio::spawn(async move {
                crate::pipelines::contribute_delta_after_clean_exit(&cfg_for_pipelines).await;
            });
        }

        let session_log_path = finalized_lab_record
            .as_ref()
            .and_then(|r| r.log_path.clone())
            .or_else(|| {
                crate::lab_runs::find_session_play_log(
                    &victory_home,
                    session.started_at,
                    Some(ended_at.max(session.started_at)),
                )
                .map(|p| p.to_string_lossy().into_owned())
            });

        // MiniXS Doctor: auto-diagnose abnormal exits or sessions with crash/error signatures,
        // persist sanitized `<log>.doctor.json`, and emit `"doctor-report-ready"` for crash popup.
        // When `session.killed_by_user` is true, pass `None` as exit_code (so taskkill's code 1
        // never triggers MXS-501) and NEVER auto-popup.
        {
            let file_log_text = session_log_path
                .as_deref()
                .and_then(|p| crate::logs::read_log_for_analysis(std::path::Path::new(p)).ok());
            let recent_crashes =
                crate::logs::find_latest_crashes_log(&victory_home, data_dir_path.as_deref())
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .map(|raw| {
                        crate::logs::filter_crashes_log_since(
                            &raw,
                            session.started_at.saturating_sub(5),
                        )
                    })
                    .filter(|s| !s.trim().is_empty());
            let session_tail: String = {
                let guard_logs = runner.lock().await;
                guard_logs
                    .session_logs
                    .iter()
                    .rev()
                    .take(120)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .map(|l| l.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let mut combined_log = String::new();
            if let Some(ref txt) = file_log_text {
                combined_log.push_str(txt);
                combined_log.push('\n');
            }
            if !stderr_tail.trim().is_empty() {
                combined_log.push_str(&stderr_tail);
                combined_log.push('\n');
            }
            if !session_tail.trim().is_empty() && file_log_text.is_none() {
                combined_log.push_str(&session_tail);
                combined_log.push('\n');
            }
            if let Some(ref cr) = recent_crashes {
                combined_log.push_str(cr);
            }

            let cache_dir = crate::doctor::resolve_active_cache_dir(&latest_cfg);
            let host_ctx = crate::doctor::build_live_host_context(&session.hardware, &cache_dir);
            let sanitize_ctx = crate::sanitizer::SanitizeContext {
                title_dir: latest_cfg.title_dir.clone(),
                build_exe: latest_cfg.active_build().map(|b| b.exe_path.clone()),
                cache_dir: latest_cfg.launch_settings.cache_dir.clone(),
                data_dir: latest_cfg.launch_settings.data_dir.clone(),
                custom_terms: latest_cfg.custom_redactions.clone(),
                username: None,
                computer_name: None,
            };
            let log_name = session_log_path
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "live-session.log".to_owned());
            let active_ver = latest_cfg.active_build().map(|b| b.version.as_str());
            let doctor_exit_code = if session.killed_by_user {
                None
            } else {
                exit_code
            };
            let report = crate::doctor::diagnose_log_content(
                &combined_log,
                &log_name,
                doctor_exit_code,
                active_ver,
                &host_ctx,
                &sanitize_ctx,
            );
            let (should_save_sidecar, should_auto_popup) =
                decide_post_session_doctor_action(session.killed_by_user, exit_code, &report);
            if should_save_sidecar {
                if let Some(ref lp) = session_log_path {
                    let _ = crate::doctor::write_doctor_sidecar(
                        std::path::Path::new(lp),
                        &report,
                        &sanitize_ctx,
                    );
                }
            }
            if should_auto_popup {
                let _ = app.emit("doctor-report-ready", &report);
            }
        }

        let candidate = crate::telemetry::build_perf_log_prompt_candidate(
            &latest_cfg,
            &metrics,
            session_log_path.clone(),
            finalized_lab_record.as_ref().map(|r| r.id.clone()),
        );
        {
            let mut guard = runner.lock().await;
            guard.last_perf_log_candidate = Some(candidate.clone());
        }

        if crate::telemetry::is_perf_log_prompt_eligible(
            candidate.duration_secs,
            &candidate.exit_status,
        ) {
            let share_mode = crate::config::normalize_perf_log_share_mode(
                &latest_cfg.perf_log_share_mode,
            );
            if share_mode == "always" {
                let live_fallback = format!("live-session-{}", session.started_at);
                let upload_key = crate::telemetry::canonical_perf_log_key(
                    session_log_path.as_deref(),
                    finalized_lab_record
                        .as_ref()
                        .map(|r| r.id.as_str())
                        .or(Some(live_fallback.as_str())),
                );
                let acquired = {
                    let mut guard = runner.lock().await;
                    guard.perf_log_uploads.begin_upload(&upload_key).is_ok()
                };
                if acquired {
                    let file_log_text = session_log_path
                        .as_deref()
                        .and_then(|p| std::fs::read_to_string(p).ok());
                    let session_lines_owned: Vec<String> = {
                        let guard_logs = runner.lock().await;
                        guard_logs
                            .session_logs
                            .iter()
                            .map(|l| l.text.clone())
                            .collect()
                    };
                    let session_line_refs: Vec<&str> =
                        session_lines_owned.iter().map(String::as_str).collect();
                    let recent_crashes = crate::logs::find_latest_crashes_log(
                        &victory_home,
                        data_dir_path.as_deref(),
                    )
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .map(|raw| {
                        crate::logs::filter_crashes_log_since(
                            &raw,
                            session.started_at.saturating_sub(5),
                        )
                    })
                    .filter(|s| !s.trim().is_empty());

                    let raw_log_opt = crate::telemetry::assemble_perf_log_source(
                        file_log_text.as_deref(),
                        &session_line_refs,
                        recent_crashes.as_deref(),
                        Some(&candidate),
                    );

                    if let Some(raw_log) = raw_log_opt.filter(|s| !s.trim().is_empty()) {
                        let sanitize_ctx = crate::sanitizer::SanitizeContext {
                            title_dir: latest_cfg.title_dir.clone(),
                            build_exe: latest_cfg.active_build().map(|b| b.exe_path.clone()),
                            cache_dir: latest_cfg.launch_settings.cache_dir.clone(),
                            data_dir: latest_cfg.launch_settings.data_dir.clone(),
                            custom_terms: latest_cfg.custom_redactions.clone(),
                            username: None,
                            computer_name: None,
                        };
                        let (payload, trimmed) = crate::telemetry::build_perf_log_report_payload(
                            &latest_cfg,
                            &session.hardware,
                            env!("CARGO_PKG_VERSION"),
                            &candidate,
                            &raw_log,
                            None,
                            &sanitize_ctx,
                        );
                        let app_upload = app.clone();
                        let cfg_upload = latest_cfg.clone();
                        let runner_upload = runner.clone();
                        let key_upload = upload_key.clone();
                        tokio::spawn(async move {
                            match crate::telemetry::upload_performance_log_report(
                                &cfg_upload,
                                &payload,
                                trimmed,
                                key_upload.clone(),
                            )
                            .await
                            {
                                Ok(res) => {
                                    runner_upload
                                        .lock()
                                        .await
                                        .perf_log_uploads
                                        .mark_uploaded(&key_upload);
                                    let _ = app_upload.emit("perf-log-shared", &res);
                                }
                                Err(e) => {
                                    runner_upload
                                        .lock()
                                        .await
                                        .perf_log_uploads
                                        .abort_upload(&key_upload);
                                    let _ = app_upload
                                        .emit("perf-log-share-error", format!("{e:#}"));
                                }
                            }
                        });
                    } else {
                        runner.lock().await.perf_log_uploads.abort_upload(&upload_key);
                    }
                }
            } else if share_mode == "ask" {
                let _ = app.emit("perf-log-prompt", &candidate);
            }
        }
    }
}

async fn stop_process_tree(pid: u32) {
    #[cfg(windows)]
    {
        let mut kill = Command::new("taskkill");
        kill.args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW);
        let _ = kill.status().await;
    }
    #[cfg(target_os = "linux")]
    {
        if pid > 0 {
            if let Ok(pgid) = libc::pid_t::try_from(pid) {
                unsafe {
                    libc::kill(-pgid, libc::SIGTERM);
                }
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while std::time::Instant::now() < deadline {
                    if !is_pid_live_minivi_process(pid, None) {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                unsafe {
                    libc::kill(-pgid, libc::SIGKILL);
                }
            }
            if let Ok(resolved) = crate::wine::resolve_runner(
                &crate::wine::active_runner(),
                &crate::wine::which_on_path,
            ) {
                if resolved.kind == crate::wine::RunnerKind::Wine {
                    let wineserver = resolved
                        .program
                        .parent()
                        .map(|d| d.join("wineserver"))
                        .filter(|p| p.is_file())
                        .or_else(|| crate::wine::which_on_path("wineserver"));
                    if let Some(ws) = wineserver {
                        let mut cmd = Command::new(ws);
                        cmd.arg("-k");
                        crate::wine::strip_appimage_env(cmd.as_std_mut());
                        for (k, v) in &resolved.env {
                            if k == "WINEPREFIX" {
                                cmd.env(k, v);
                            }
                        }
                        let _ = cmd.status().await;
                    }
                }
            }
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = pid;
    }
}

/// Stops the currently running managed process tree (Windows `taskkill /PID <pid> /T /F`,
/// Linux process-group SIGTERM -> SIGKILL + `wineserver -k`).
pub async fn stop_active_process(app: &AppHandle, runner: &SharedRunner) -> Result<()> {
    let pid = {
        let mut guard = runner.lock().await;
        guard.pending_play = None;
        guard.skipping_warmup = false;
        if let Some(ref mut sess) = guard.active_play_session {
            sess.killed_by_user = true;
        }
        guard.active_pid
    };
    let Some(pid) = pid else {
        return Ok(());
    };

    stop_process_tree(pid).await;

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
            .join(if cfg!(windows) { "mock-victory.bat" } else { "mock-victory.sh" });
        assert!(stub.is_file(), "mock stub must exist at {}", stub.display());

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

    #[test]
    fn parses_all_three_real_minivi_preload_stages_and_eta() {
        // Stage 1: translate::precompile — MUST NOT emit misleading file-count ETA
        let mut init_two = PreloadProgressPayload::initial_with_stages(true, 2);
        assert!(init_two.started_at_ms > 0);
        init_two.started_at_ms = 1_700_000_000_000;
        let s1 = parse_preload_progress(
            "25000 shaders in the cache, file 812 of 2410 (33 %, 41 % of bytes), 173 s",
            Some(&init_two),
        )
        .unwrap();
        assert_eq!(s1.started_at_ms, 1_700_000_000_000);
        assert_eq!(s1.stage_index, 1);
        assert_eq!(s1.stage_total, 2);
        assert_eq!(s1.stage_percent, Some(41.0));
        assert_eq!(s1.completed, Some(25000));
        assert_eq!(s1.elapsed_secs, 173);
        assert_eq!(s1.eta_secs, None);

        let s1_done = parse_preload_progress(
            "84210 shaders in the cache, 12 do not translate, 420 s",
            Some(&s1),
        )
        .unwrap();
        assert_eq!(s1_done.started_at_ms, 1_700_000_000_000);
        assert_eq!(s1_done.stage_percent, Some(100.0));
        assert_eq!(s1_done.overall_percent, Some(30.0));

        // Stage 2: warm::run — ETA suppressed until >= 10s elapsed AND >= 100 pipelines compiled
        let s2_hdr = parse_preload_progress(
            "18500 pipelines known, 12000 made before (abcd1234abcd1234), 4 bad; 6496 to make, 8 processes",
            Some(&s1_done),
        )
        .unwrap();
        assert_eq!(s2_hdr.started_at_ms, 1_700_000_000_000);
        assert_eq!(s2_hdr.stage_index, 2);
        assert_eq!(s2_hdr.total, Some(6496));
        assert_eq!(s2_hdr.eta_secs, None);

        let s2_early_time = parse_preload_progress("150 of 6496, 8 s", Some(&s2_hdr)).unwrap();
        assert_eq!(s2_early_time.eta_secs, None);

        let s2_early_count = parse_preload_progress("80 of 6496, 15 s", Some(&s2_hdr)).unwrap();
        assert_eq!(s2_early_count.eta_secs, None);

        let s2 = parse_preload_progress("3000 of 6496, 92 s", Some(&s2_hdr)).unwrap();
        assert_eq!(s2.stage_index, 2);
        assert_eq!(s2.completed, Some(3000));
        assert_eq!(s2.total, Some(6496));
        assert!(s2.stage_percent.unwrap() > 46.0 && s2.stage_percent.unwrap() < 46.5);
        assert!(s2.eta_secs.unwrap() >= 100);

        // Stage 3: warm::into_library (full 3-stage offline preload)
        let init_three = PreloadProgressPayload::initial_with_stages(false, 3);
        let s3_hdr = parse_preload_progress(
            "into the pipeline library: 2400 pipelines (loading and slow ones), 8 threads",
            Some(&init_three),
        )
        .unwrap();
        assert_eq!(s3_hdr.stage_index, 3);
        assert_eq!(s3_hdr.stage_total, 3);
        assert_eq!(s3_hdr.total, Some(2400));

        let s3 = parse_preload_progress("1500 of 2400 in the library, 18 s", Some(&s3_hdr))
            .unwrap();
        assert_eq!(s3.stage_index, 3);
        assert_eq!(s3.stage_percent, Some(62.5));
        assert_eq!(s3.eta_secs, Some(11));

        let s3_done =
            parse_preload_progress("2400 of 2400 in the pipeline library in 29 s", Some(&s3))
                .unwrap();
        assert_eq!(s3_done.overall_percent, Some(100.0));
    }

    #[test]
    fn detects_used_pipeline_list_in_default_and_custom_cache_dirs() {
        let dir = std::env::temp_dir().join(format!(
            "minivi_used_pipe_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let home = dir.join("victory");
        assert!(!has_used_pipeline_list(&home, &[]));

        let default_early = home.join("cache").join("pipelines").join("early-pipelines.txt");
        std::fs::create_dir_all(default_early.parent().unwrap()).unwrap();
        std::fs::write(&default_early, "   \n").unwrap();
        assert!(!has_used_pipeline_list(&home, &[]));

        std::fs::write(&default_early, "aabbccdd00112233\n").unwrap();
        assert!(has_used_pipeline_list(&home, &[]));

        let custom_cache = dir.join("custom_cache");
        let env = vec![(
            "VICTORY_CACHE_DIR".to_owned(),
            custom_cache.to_string_lossy().into_owned(),
        )];
        assert!(!has_used_pipeline_list(&home, &env));

        let custom_early = custom_cache.join("pipelines").join("early-pipelines.txt");
        std::fs::create_dir_all(custom_early.parent().unwrap()).unwrap();
        std::fs::write(&custom_early, "ffeeddcc99887766\n").unwrap();
        assert!(has_used_pipeline_list(&home, &env));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exit_code_75_triggers_single_silent_auto_restart_and_prevents_loops() {
        // First exit with code 75 (not killed by user) -> triggers silent restart
        assert!(should_auto_restart_play(Some(75), false, 0));

        // Second exit with code 75 in same Play click -> capped at 1 restart to prevent loops
        assert!(!should_auto_restart_play(Some(75), false, 1));

        // User-stopped process -> never auto-restarts even if exit code was 75
        assert!(!should_auto_restart_play(Some(75), true, 0));

        // Clean exit (0), crash (1), or unknown (None) -> never auto-restarts
        assert!(!should_auto_restart_play(Some(0), false, 0));
        assert!(!should_auto_restart_play(Some(1), false, 0));
        assert!(!should_auto_restart_play(None, false, 0));

        // Verify Play launch env includes VICTORY_NO_CONSOLE=1 and VICTORY_RESTART_EXIT_CODE=75
        let env = crate::config::build_play_env(
            Path::new(r"C:\Temp\victory"),
            &crate::config::LaunchSettings::default(),
        );
        assert!(env
            .iter()
            .any(|(k, v)| k == "VICTORY_NO_CONSOLE" && v == "1"));
        assert!(env
            .iter()
            .any(|(k, v)| k == "VICTORY_RESTART_EXIT_CODE" && v == "75"));
    }

    #[test]
    fn blocks_launcher_self_update_while_game_or_preload_is_running() {
        let mut state = RunnerState::default();
        assert!(check_self_update_allowed(&state).is_ok());

        // Finished sessions still allow updating
        state.status.phase = ProcessPhase::ExitedOk;
        assert!(check_self_update_allowed(&state).is_ok());
        state.status.phase = ProcessPhase::ExitedWithError;
        assert!(check_self_update_allowed(&state).is_ok());

        // Active PID blocks update with clear guidance message
        state.status.phase = ProcessPhase::Idle;
        state.active_pid = Some(12345);
        let err = check_self_update_allowed(&state).unwrap_err().to_string();
        assert_eq!(err, SELF_UPDATE_BLOCKED_WHILE_RUNNING_MSG);

        // Running / Preloading / HelperRunning phases also block update even before PID is recorded
        for phase in [
            ProcessPhase::Running,
            ProcessPhase::Preloading,
            ProcessPhase::HelperRunning,
        ] {
            let mut s = RunnerState::default();
            s.status.phase = phase;
            let err = check_self_update_allowed(&s).unwrap_err().to_string();
            assert_eq!(err, SELF_UPDATE_BLOCKED_WHILE_RUNNING_MSG);
        }
    }

    #[test]
    fn active_session_file_reconciles_live_stale_and_corrupt_records() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("active-session.json");

        // 1. Missing file -> None
        assert_eq!(
            reconcile_active_session_file_with(&path, |_| true),
            ReconcileSessionOutcome::None
        );

        // 2. Round-trip persistence and live re-attach keeps active-session.json
        let rec = ActiveSessionRecord {
            pid: 4242,
            started_at_unix: 1_796_300_000,
            minivi_version: "v2026.12.04.01".to_owned(),
            active_profile_id: "default".to_owned(),
            log_dir: r"C:\Users\Test\AppData\Local\victory\logs".to_owned(),
            lab_run_id: Some("lab-1".to_owned()),
            task_label: Some("MiniVI v2026.12.04.01".to_owned()),
        };
        save_active_session_to(&path, &rec).unwrap();
        assert_eq!(load_active_session_from(&path), Some(rec.clone()));
        assert_eq!(
            reconcile_active_session_file_with(&path, |r| r.pid == 4242),
            ReconcileSessionOutcome::LiveAttached(rec.clone())
        );
        assert!(path.is_file(), "live session file should remain on disk");

        // 3. Stale PID (process exited or recycled) -> cleans up file gracefully
        assert_eq!(
            reconcile_active_session_file_with(&path, |_| false),
            ReconcileSessionOutcome::StaleRemoved(rec)
        );
        assert!(!path.exists(), "stale active-session.json must be removed");

        // 4. Corrupt JSON file -> cleaned up gracefully
        std::fs::write(&path, "{ not valid json").unwrap();
        assert_eq!(
            reconcile_active_session_file_with(&path, |_| true),
            ReconcileSessionOutcome::None
        );
        assert!(!path.exists(), "corrupt active-session.json must be removed");
    }

    #[test]
    fn verifies_minivi_image_paths_creation_time_and_rejects_non_minivi_pids() {
        // Image name matching: strictly MiniVI.exe / legacy victory.exe
        assert!(is_minivi_image_path(r"C:\Users\Player\AppData\Roaming\MiniVI-Launcher\builds\MiniVI.exe"));
        assert!(is_minivi_image_path(r"D:/builds/minivi.exe"));
        assert!(is_minivi_image_path(r"C:\legacy\victory.exe"));
        assert!(!is_minivi_image_path(r"C:\Apps\MiniVI-Launcher.exe"));
        assert!(!is_minivi_image_path(r"C:\Apps\MiniVI-Launcher-portable.exe"));
        assert!(!is_minivi_image_path(r"C:\Windows\System32\notepad.exe"));
        assert!(!is_minivi_image_path(""));

        // Creation-time anti-PID-reuse check
        assert!(process_creation_matches_session(1_796_300_000, 1_796_300_000));
        assert!(process_creation_matches_session(1_796_300_045, 1_796_300_000));
        assert!(process_creation_matches_session(1_796_299_990, 1_796_300_000));
        assert!(!process_creation_matches_session(1_796_299_000, 1_796_300_000));

        // Live OS PID check: PID 0 and the current Rust test runner process are NEVER MiniVI.exe
        assert!(!is_pid_live_minivi_process(0, None));
        assert!(!is_pid_live_minivi_process(std::process::id(), None));
    }

    #[test]
    fn in_world_auto_start_tracker_triggers_only_after_10s_of_500_plus_draws() {
        assert_eq!(
            parse_draws_per_frame_from_line("INFO victory_gpu::host: 18.2 fps, 55.0 ms/frame, 2450 draws/frame"),
            Some(2450)
        );
        assert_eq!(
            parse_draws_per_frame_from_line("INFO victory_gpu::host: 300.0 fps, 3.3 ms/frame, 42 draws/frame"),
            Some(42)
        );
        assert_eq!(parse_draws_per_frame_from_line("unrelated log line"), None);

        let mut tracker = InWorldAutoStartTracker::new(10);
        let t0 = std::time::Instant::now();
        // Menus (< 500 draws) never trigger
        assert!(!tracker.observe_line("victory_gpu::host: 400 fps, 120 draws/frame", t0));
        // Entering world starts streak at t+5s
        assert!(!tracker.observe_line(
            "victory_gpu::host: 15 fps, 1800 draws/frame",
            t0 + std::time::Duration::from_secs(5)
        ));
        // Pause menu at t+12s resets streak before 10s reached
        assert!(!tracker.observe_line(
            "victory_gpu::host: 300 fps, 80 draws/frame",
            t0 + std::time::Duration::from_secs(12)
        ));
        // Back in world at t+15s -> still under 10s at t+22s -> triggers once at t+25s
        assert!(!tracker.observe_line(
            "victory_gpu::host: 16 fps, 2100 draws/frame",
            t0 + std::time::Duration::from_secs(15)
        ));
        assert!(!tracker.observe_line(
            "victory_gpu::host: 16 fps, 2200 draws/frame",
            t0 + std::time::Duration::from_secs(22)
        ));
        assert!(tracker.observe_line(
            "victory_gpu::host: 16 fps, 2300 draws/frame",
            t0 + std::time::Duration::from_secs(25)
        ));
        // Never triggers a second time
        assert!(!tracker.observe_line(
            "victory_gpu::host: 16 fps, 2300 draws/frame",
            t0 + std::time::Duration::from_secs(40)
        ));
    }

    #[test]
    fn stop_button_and_user_close_produce_exited_ok_without_mxs_501_or_popup() {
        // 1. User pressed Stop (killed_by_user = true, taskkill exit code = 1)
        let (phase, code, msg) = classify_process_exit("MiniXS v2.1.0", Some(1), None, true);
        assert_eq!(phase, ProcessPhase::ExitedOk);
        assert_eq!(code, Some(1));
        assert_eq!(msg, "MiniXS v2.1.0 stopped by user.");

        // 2. Doctor receives `None` exit code when killed_by_user = true -> MXS-000, no save, no popup
        let host = crate::doctor::HostContext {
            cache_drive_free_gb: Some(80.0),
            total_ram_mb: 32768,
            gpu_name: "NVIDIA GeForce RTX 4070".to_owned(),
            gpu_vram_mb: 12288,
            gpu_vendor: "nvidia".to_owned(),
            commit_available_gb: Some(20.0),
        };
        let sanitize = crate::sanitizer::SanitizeContext::default();
        let clean_report = crate::doctor::diagnose_log_content(
            "INFO playing normally\n",
            "minixs-play-stop.log",
            None,
            Some("v2.1.0"),
            &host,
            &sanitize,
        );
        assert_eq!(clean_report.primary_code, "MXS-000");
        assert_eq!(
            decide_post_session_doctor_action(true, Some(1), &clean_report),
            (false, false)
        );

        // 3. Even if an explicit MXS-202 happened before Stop, quietly save sidecar but NEVER auto-popup
        let tdr_report = crate::doctor::diagnose_log_content(
            "[ERROR] DXGI_ERROR_DEVICE_REMOVED (0x887A0005)\n",
            "minixs-play-tdr-stop.log",
            None,
            Some("v2.1.0"),
            &host,
            &sanitize,
        );
        assert_eq!(tdr_report.primary_code, "MXS-202");
        assert_eq!(
            decide_post_session_doctor_action(true, Some(1), &tdr_report),
            (true, false)
        );

        // 4. Windows STATUS_CONTROL_C_EXIT (-1073741510) without Stop button -> ExitedOk, no popup
        let (ctrl_c_phase, _, _) =
            classify_process_exit("MiniXS v2.1.0", Some(-1073741510), None, false);
        assert_eq!(ctrl_c_phase, ProcessPhase::ExitedOk);
        assert_eq!(
            decide_post_session_doctor_action(false, Some(-1073741510), &clean_report),
            (false, false)
        );
    }

    #[test]
    fn wrap_puts_runner_first_and_converts_host_paths() {
        let umu = crate::wine::ResolvedRunner {
            program: PathBuf::from("/usr/bin/umu-run"),
            pre_args: Vec::new(),
            env: vec![("WINEPREFIX".to_owned(), "/p".to_owned())],
            kind: crate::wine::RunnerKind::Umu,
        };
        let args = vec![
            "play".to_owned(),
            "/games/t i tle".to_owned(),
            "--fps".to_owned(),
            "60".to_owned(),
        ];
        let wrapped = wrap_for_wine(&umu, Path::new("/b/MiniXS.exe"), &args, &|s| {
            s == "/games/t i tle"
        });
        assert_eq!(wrapped.program, PathBuf::from("/usr/bin/umu-run"));
        assert_eq!(
            wrapped.args,
            vec![
                "/b/MiniXS.exe".to_owned(),
                "play".to_owned(),
                r"Z:\games\t i tle".to_owned(),
                "--fps".to_owned(),
                "60".to_owned(),
            ]
        );

        let proton = crate::wine::ResolvedRunner {
            program: PathBuf::from("/opt/proton/proton"),
            pre_args: vec!["runinprefix".to_owned()],
            env: Vec::new(),
            kind: crate::wine::RunnerKind::Proton,
        };
        let wrapped_proton = wrap_for_wine(&proton, Path::new("/b/MiniXS.exe"), &args, &|s| {
            s == "/games/t i tle"
        });
        assert_eq!(wrapped_proton.program, PathBuf::from("/bin/sh"));
        assert_eq!(
            wrapped_proton.args[2..5],
            ["/opt/proton/proton", "runinprefix", "/b/MiniXS.exe"]
        );
    }

    #[test]
    fn convert_path_env_only_touches_path_keys() {
        let mut env = vec![
            ("VICTORY_CACHE_DIR".to_owned(), "/c a".to_owned()),
            ("LARP_HDR".to_owned(), "1".to_owned()),
            ("VICTORY_DATA_DIR".to_owned(), r"D:\x".to_owned()),
        ];
        convert_path_env(&mut env);
        assert_eq!(
            env,
            vec![
                ("VICTORY_CACHE_DIR".to_owned(), r"Z:\c a".to_owned()),
                ("LARP_HDR".to_owned(), "1".to_owned()),
                ("VICTORY_DATA_DIR".to_owned(), r"D:\x".to_owned()),
            ]
        );
    }

    #[test]
    fn pgrp_parsed_with_parens_in_comm() {
        assert_eq!(
            parse_proc_stat_pgrp("123 (Mini XS) (x).exe) S 1 4242 4242 0"),
            Some(4242)
        );
        assert_eq!(parse_proc_stat_pgrp("not valid stat"), None);
    }

    #[test]
    fn cmdline_matches_wine_argv() {
        assert!(cmdline_names_minivi(b"/usr/bin/wine\0Z:\\b\\MiniXS.exe\0play\0"));
        assert!(!cmdline_names_minivi(b"/usr/bin/wine\0notepad.exe\0"));
        assert!(!cmdline_names_minivi(b""));
    }
}
