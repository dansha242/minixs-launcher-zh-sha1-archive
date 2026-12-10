pub mod config;
pub mod controls;
pub mod doctor;
pub mod linux_deps;
pub mod hardware;
pub mod hardware_linux;
pub mod lab_runs;
pub mod logs;
pub mod mods;
pub mod pipelines;
pub mod preflight;
pub mod presentmon;
pub mod report;
pub mod runner;
pub mod sanitizer;
pub mod screenshots;
pub mod telemetry;
pub mod updater;
pub mod wine;
mod window_state;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::Mutex;

use crate::config::{
    apply_launch_settings_to_config, apply_portwatch_lab_isolation,
    build_play_args_for_build_version,
    build_play_env, build_portwatch_lab_isolated_settings, clear_cache_contents_safely,
    config_file_path, create_save_backup as create_save_backup_files, default_cache_dir,
    default_cache_dir_for_version, default_data_dir,
    delete_save_backup as delete_save_backup_files, detect_migratable_save_sources,
    discover_save_folders, effective_env_prefix,
    effective_frame_gen_type, ensure_builtin_profiles, existing_legacy_victory_cache_dir,
    f10_sync_file_path, has_explicit_launcher_sync_disabled,
    import_save_folder as import_save_folder_files, is_builtin_profile_id, is_minivi_v2_version,
    list_save_backups as list_save_backup_entries, load_config_from, migrate_config_rt_modes,
    normalize_perf_log_share_mode, reconcile_builtin_profiles_for_version,
    record_minivi_version_launch, resolve_data_dir,
    restore_save_backup as restore_save_backup_files, sanitize_extra_vars, save_config_to,
    select_profile_in_config, should_auto_run_v1_shader_warmup, sync_victory_menu_file,
    update_custom_profile_in_config, validate_game_dir_path, validate_game_dir_structure,
    validate_game_exe_path, version_supports_hw_rt, victory_home_dir, v2_saves_slot_dir,
    F10SettingsSyncedPayload, InstalledBuild, LaunchProfile, LaunchSettings, LauncherConfig,
    SaveBackupInfo,
    SaveFolderInfo, SaveMigrationSource,
};
use crate::hardware::{
    apply_v2_default_rt_on_build_switch, classify_preset_slug, classify_rt_mode, detect_hardware,
    is_portwatch_lab_profile, portwatch_lab_profile, portwatch_lab_rt_profile,
    portwatch_lab_rt_settings_for_version, portwatch_lab_settings, recommend_settings_for_version,
    safe_8gb_16gb_profile, safe_8gb_16gb_settings_for_version, HardwareInfo,
    HardwareRecommendation, VramTier,
    PORTWATCH_LAB_PROFILE_ID, PORTWATCH_LAB_RT_PROFILE_ID, SAFE_8GB_16GB_PROFILE_ID,
};
use crate::lab_runs::{
    attach_presentmon_to_run, build_objective_report_markdown, lab_runs_file_path,
    load_lab_runs_from, parse_play_log_timeseries, parse_run_log, refresh_lab_run_metrics,
    save_lab_runs_to, start_lab_run, LabRunRecord, PlayLogTimeSeries,
};
use crate::logs::{
    analyze_log, filter_crashes_log_since, find_latest_crashes_log, list_victory_logs,
    read_log_for_analysis, read_log_tail, LogAnalysis, LogFileSummary,
};
use crate::preflight::{
    build_requires_agility_sdk_620, ensure_v2_agility_sdk_provisioned,
    provision_agility_sdk_from_local_sources, run_preflight_for_build_with_nv_state,
    shared_agility_cache_dir, PreflightReport,
};
use crate::presentmon::{
    download_presentmon_binary, get_presentmon_status as probe_presentmon_status,
    grant_perf_log_users_via_uac, run_elevated_and_wait, PresentMonStatus,
};
use crate::report::{
    build_github_issue_url, build_sanitized_report_payload, export_report_zip,
    post_sanitized_report, resolve_report_endpoint, ReportBundleResult, ReportInput,
    SendReportResult, REPORT_ENDPOINT_URL,
};
use crate::runner::{
    reconcile_and_reattach_on_startup, skip_warmup_and_launch, spawn_managed_process,
    spawn_managed_process_with_followup, spawn_reattached_session_watcher,
    start_manual_presentmon_capture, stop_active_process, stop_manual_presentmon_capture,
    ActivePlaySession, PendingPlayLaunch, PendingPresentMonCapture, PreloadProgressPayload,
    PresentMonRecordingState, ProcessLogLine, ProcessPhase, ProcessStatusPayload, RunnerState,
    SharedRunner,
};
use crate::sanitizer::SanitizeContext;
use crate::screenshots::{
    capture_or_detect_screenshot, copy_png_to_clipboard, list_screenshots_in, screenshots_dir,
    ScreenshotInfo,
};
use crate::telemetry::{
    assemble_perf_log_source, build_perf_log_report_payload, build_telemetry_preview,
    build_tester_application_payload, build_tester_feedback_payload_with_selected,
    canonical_perf_log_key, claim_tester_key_remote, classify_exit_status, dispatch_telemetry_ping,
    ensure_telemetry_install_id, extract_crash_diagnostics, extract_lab_run_metadata,
    extract_selected_log_metadata, fetch_my_tester_reports_remote, fetch_online_count,
    fetch_public_qa_feed_remote, generate_uuid_v4, resolve_next_heartbeat_secs,
    send_telemetry_ping_full,
    should_poll_standalone_online, submit_tester_application_remote, submit_tester_feedback_remote,
    update_tester_name_remote, upload_performance_log_report, verify_tester_key_remote,
    FeedbackLogChoice, PerfLogPromptCandidate, PublicQaFeedResult, SelectedRunMetadata,
    SharePerfLogResult, TelemetryEventKind, TelemetryPreview, TesterApplicationInput,
    TesterApplicationResult, TesterClaimResult, TesterFeedbackInput, TesterFeedbackSubmitResult,
    TesterMyReportsResult, TesterVerifyResult, ONLINE_POLL_INTERVAL_SECS,
};
use crate::updater::{
    check_build_toolchain, check_launcher_update, check_release_install_allowed,
    cleanup_stale_update_dirs, delete_managed_build_from_disk, fetch_minivi_releases,
    fetch_recent_commits, fetch_remote_advisories, install_launcher_update, install_minivi_release,
    is_self_update_in_progress, managed_builds_dir, reconcile_installed_builds,
    register_local_build, spawn_legacy_install_cleanup_if_present, sync_and_build_from_source,
    try_trampoline_from_legacy_install, BuildToolchainStatus, LauncherAdvisories,
    LauncherUpdateInfo, MiniViReleaseInfo, SourceBuildProgress, SourceCommitInfo,
};

pub struct AppState {
    pub hardware: HardwareInfo,
    pub recommendation: HardwareRecommendation,
    pub config: Mutex<LauncherConfig>,
    pub runner: SharedRunner,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapState {
    pub hardware: HardwareInfo,
    pub recommendation: HardwareRecommendation,
    pub config: LauncherConfig,
    pub preflight: PreflightReport,
    pub toolchain: BuildToolchainStatus,
    pub process_status: ProcessStatusPayload,
    pub preload_progress: Option<PreloadProgressPayload>,
    pub presentmon_recording: PresentMonRecordingState,
    pub session_logs: Vec<ProcessLogLine>,
    pub victory_logs: Vec<LogFileSummary>,
    pub victory_home_path: String,
    pub default_cache_dir: String,
    pub legacy_cache_dir: Option<String>,
    pub default_data_dir: String,
    pub save_folders: Vec<SaveFolderInfo>,
    pub migratable_save_sources: Vec<SaveMigrationSource>,
    pub pipeline_sync_status: crate::pipelines::PipelineSyncStatus,
    pub launcher_version: String,
    pub platform: String,
    pub initial_tab: Option<String>,
    pub relaunched_after_update: bool,
}

/// Before the game starts under Wine or Proton: a prefix, AMD FSR and the shader compiler.
#[cfg(not(windows))]
async fn ensure_linux_deps(app: &AppHandle, build_exe: &Path) -> Result<(), String> {
    let report = |phase: ProcessPhase, message: &str| {
        let _ = app.emit(
            "process-status",
            ProcessStatusPayload {
                phase,
                task_label: message.to_owned(),
                exit_code: None,
                message: message.to_owned(),
            },
        );
    };
    let reported = std::sync::atomic::AtomicBool::new(false);
    let status = |message: &str| {
        reported.store(true, std::sync::atomic::Ordering::Relaxed);
        report(ProcessPhase::HelperRunning, message);
    };

    let result = async {
        let runner = crate::wine::active_runner();
        if crate::wine::is_proton(&runner) && crate::wine::resolve_local_appdata(&runner).is_none() {
            status("Creating the Proton prefix (first start only)");
            tokio::task::spawn_blocking(move || {
                crate::wine::create_missing_proton_prefix(&runner, &crate::wine::which_on_path)
            })
            .await
            .map_err(|e| e.to_string())??;
        }
        // Resolved only now: it lives inside the prefix.
        let home = victory_home_dir();
        if !linux_deps::is_installed(&home, build_exe.parent()) {
            linux_deps::install_fsr(&home, &status).await.map_err(|e| {
                format!("AMD FSR is required on Linux (the 3D world is black without it). {e}")
            })?;
        }
        if let Some(dir) = linux_deps::missing_compiler_dir(build_exe) {
            linux_deps::install_compiler(dir, &status).await?;
        }
        Ok(())
    }
    .await;
    if reported.load(std::sync::atomic::Ordering::Relaxed) {
        report(ProcessPhase::Idle, "");
    }
    result
}

fn open_in_file_manager(path: &Path, select: bool) {
    #[cfg(windows)]
    {
        if select {
            let _ = std::process::Command::new("explorer.exe")
                .arg(format!("/select,{}", path.display()))
                .spawn();
        } else {
            let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
        }
    }
    #[cfg(not(windows))]
    {
        let dir = if select {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(dir);
        crate::wine::strip_appimage_env(&mut cmd);
        let _ = cmd.spawn();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClearCacheResult {
    pub cleared_path: String,
    pub removed_entries: usize,
    pub preflight: PreflightReport,
    pub legacy_cache_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigAndPreflight {
    pub config: LauncherConfig,
    pub preflight: PreflightReport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogReadResult {
    pub content: String,
    pub analysis: LogAnalysis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportPreview {
    pub markdown_summary: String,
    pub github_issue_url: String,
    pub sanitized_json_preview: String,
    pub report_endpoint: Option<String>,
    pub default_report_endpoint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TesterVerifyCommandResult {
    pub verify: TesterVerifyResult,
    pub config: Option<LauncherConfig>,
}

fn build_sanitize_context(cfg: &LauncherConfig) -> SanitizeContext {
    let mut custom_terms = cfg.custom_redactions.clone();
    if let Some(key) = cfg
        .tester_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        custom_terms.push(key.to_owned());
    }
    SanitizeContext {
        title_dir: cfg.title_dir.clone(),
        build_exe: cfg.active_build().map(|b| b.exe_path.clone()),
        cache_dir: cfg.launch_settings.cache_dir.clone(),
        data_dir: cfg.launch_settings.data_dir.clone(),
        custom_terms,
        username: None,
        computer_name: None,
    }
}

fn installed_build_is_v2(build: &InstalledBuild) -> bool {
    is_minivi_v2_version(Some(&build.version))
        || build_requires_agility_sdk_620(Some(&build.version), Some(Path::new(&build.exe_path)))
}

fn active_build_is_v2(cfg: &LauncherConfig) -> bool {
    cfg.active_build().is_some_and(installed_build_is_v2)
}

fn preflight_for_cfg(cfg: &LauncherConfig, hw: &HardwareInfo) -> PreflightReport {
    let active = cfg.active_build();
    #[cfg(windows)]
    if let Some(build) = active {
        let exe_path = Path::new(&build.exe_path);
        if build_requires_agility_sdk_620(Some(&build.version), Some(exe_path)) {
            if let Some(build_dir) = exe_path.parent() {
                let _ = provision_agility_sdk_from_local_sources(
                    build_dir,
                    &shared_agility_cache_dir(),
                    &managed_builds_dir(),
                );
            }
        }
    }
    let mut report = run_preflight_for_build_with_nv_state(
        cfg.title_dir.as_deref(),
        cfg.title_exe.as_deref(),
        active.map(|b| b.exe_path.as_str()),
        active.map(|b| b.version.as_str()),
        hw,
        &cfg.launch_settings.console_profile,
        cfg.nv_shader_heap_applied_exe.as_deref(),
        cfg.nv_shader_heap_applied_mb,
    );
    // Also respect a user-configured `LARP_XESS_PATH` override in Custom Env Vars.
    if !report.xess_fg_installed {
        let custom_xess = cfg.launch_settings.extra_vars.iter().find_map(|ev| {
            (ev.enabled && ev.key.trim().eq_ignore_ascii_case("LARP_XESS_PATH"))
                .then(|| ev.value.trim())
                .filter(|v| !v.is_empty())
        });
        if let Some(custom_dir) = custom_xess {
            let build_dir = active
                .map(|b| PathBuf::from(&b.exe_path))
                .and_then(|p| p.parent().map(Path::to_path_buf));
            if let Some(found_dir) =
                crate::preflight::find_xess_fg_dir(build_dir.as_deref(), Some(custom_dir))
            {
                let valid = ["libxess_fg.dll", "libxell.dll"]
                    .iter()
                    .all(|f| crate::preflight::validate_dll(&found_dir.join(f)).is_ok());
                if valid {
                    report.xess_fg_installed = true;
                    if let Some(item) = report.items.iter_mut().find(|i| i.id == "xess_sdk") {
                        item.status = crate::preflight::CheckStatus::Ok;
                        item.summary =
                            "Installed via LARP_XESS_PATH (libxess_fg.dll + libxell.dll verified)"
                                .to_owned();
                    }
                }
            }
        }
    }
    // Also respect a user-configured `LARP_FSR_PATH` override in Custom Env Vars for XeSS FG.
    if !report.pc_host_upscaler_installed {
        let custom_fsr = cfg.launch_settings.extra_vars.iter().find_map(|ev| {
            (ev.enabled && ev.key.trim().eq_ignore_ascii_case("LARP_FSR_PATH"))
                .then(|| ev.value.trim())
                .filter(|v| !v.is_empty())
        });
        if let Some(custom_dir) = custom_fsr {
            let build_dir = active
                .map(|b| PathBuf::from(&b.exe_path))
                .and_then(|p| p.parent().map(Path::to_path_buf));
            if crate::preflight::find_pc_host_upscaler_for_xess(
                Some(&victory_home_dir()),
                build_dir.as_deref(),
                Some(custom_dir),
            )
            .is_some()
            {
                report.pc_host_upscaler_installed = true;
            }
        }
    }
    report
}

#[tauri::command]
async fn get_bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapState, String> {
    let cfg = {
        let mut guard = state.config.lock().await;
        if reconcile_installed_builds(&mut guard, &managed_builds_dir()) {
            let _ = save_config_to(&config_file_path(), &guard);
        }
        guard.clone()
    };
    let preflight = preflight_for_cfg(&cfg, &state.hardware);
    let toolchain = check_build_toolchain();
    let (status, preload_progress, presentmon_recording, session_logs) = {
        let r = state.runner.lock().await;
        let pm_rec = match r.active_presentmon_session.as_ref() {
            Some(sess) => PresentMonRecordingState {
                active: true,
                run_id: Some(sess.run_id.clone()),
                started_at_unix: Some(sess.started_at_unix),
                note: None,
            },
            None => PresentMonRecordingState::default(),
        };
        (
            r.status.clone(),
            r.preload_progress.clone(),
            pm_rec,
            r.session_logs.clone(),
        )
    };
    let victory_logs = list_victory_logs();
    let runtime_home = victory_home_dir();
    let initial_tab = std::env::args()
        .skip_while(|a| a != "--tab")
        .nth(1)
        .filter(|t| {
            matches!(
                t.as_str(),
                "play" | "setup" | "settings" | "lab" | "logs" | "tester"
            )
        });
    let theme_override = std::env::args()
        .skip_while(|a| a != "--theme")
        .nth(1)
        .filter(|t| matches!(t.as_str(), "dark" | "light"));
    let mut cfg_out = cfg;
    if let Some(t) = theme_override {
        cfg_out.theme = t;
    }
    let save_folders =
        discover_save_folders(&runtime_home, cfg_out.launch_settings.data_dir.as_deref());
    let active_data_dir = resolve_data_dir(&runtime_home, &cfg_out.launch_settings);
    let migratable_save_sources = detect_migratable_save_sources(&runtime_home, &active_data_dir);
    let relaunched_after_update = std::env::args().any(|a| a == "--updated");
    let is_v2_build = preflight.is_v2_build;
    let recommendation = recommend_settings_for_version(&state.hardware, is_v2_build);
    Ok(BootstrapState {
        hardware: state.hardware.clone(),
        recommendation,
        config: cfg_out,
        preflight,
        toolchain,
        process_status: status,
        preload_progress,
        presentmon_recording,
        session_logs,
        victory_logs,
        victory_home_path: runtime_home.to_string_lossy().into_owned(),
        default_cache_dir: default_cache_dir_for_version(&runtime_home, is_v2_build)
            .to_string_lossy()
            .into_owned(),
        legacy_cache_dir: existing_legacy_victory_cache_dir(&runtime_home, is_v2_build)
            .map(|p| p.to_string_lossy().into_owned()),
        default_data_dir: default_data_dir(&runtime_home)
            .to_string_lossy()
            .into_owned(),
        save_folders,
        migratable_save_sources,
        pipeline_sync_status: crate::pipelines::read_current_sync_status(),
        launcher_version: env!("CARGO_PKG_VERSION").to_owned(),
        platform: std::env::consts::OS.to_owned(),
        initial_tab,
        relaunched_after_update,
    })
}

#[tauri::command]
async fn list_save_folders(state: State<'_, AppState>) -> Result<Vec<SaveFolderInfo>, String> {
    let cfg = state.config.lock().await.clone();
    let runtime_home = victory_home_dir();
    Ok(discover_save_folders(
        &runtime_home,
        cfg.launch_settings.data_dir.as_deref(),
    ))
}

#[tauri::command]
async fn list_migratable_save_sources(
    state: State<'_, AppState>,
) -> Result<Vec<SaveMigrationSource>, String> {
    let cfg = state.config.lock().await.clone();
    let runtime_home = victory_home_dir();
    let active_data = resolve_data_dir(&runtime_home, &cfg.launch_settings);
    Ok(detect_migratable_save_sources(&runtime_home, &active_data))
}

#[tauri::command]
async fn list_save_backups() -> Result<Vec<SaveBackupInfo>, String> {
    let runtime_home = victory_home_dir();
    Ok(list_save_backup_entries(&runtime_home))
}

#[tauri::command]
async fn create_save_backup(
    label: Option<String>,
    state: State<'_, AppState>,
) -> Result<SaveBackupInfo, String> {
    let cfg = state.config.lock().await.clone();
    let runtime_home = victory_home_dir();
    let active_data = resolve_data_dir(&runtime_home, &cfg.launch_settings);
    tokio::task::spawn_blocking(move || {
        create_save_backup_files(&runtime_home, &active_data, label.as_deref())
    })
    .await
    .map_err(|e| format!("Save backup task failed: {e}"))?
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn restore_save_backup(
    backup_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<SaveBackupInfo>, String> {
    if state.runner.lock().await.active_pid.is_some() {
        return Err("Stop MiniXS before restoring a save backup.".to_owned());
    }
    let cfg = state.config.lock().await.clone();
    let runtime_home = victory_home_dir();
    let active_data = resolve_data_dir(&runtime_home, &cfg.launch_settings);
    tokio::task::spawn_blocking(move || {
        restore_save_backup_files(&runtime_home, &active_data, &backup_id)?;
        Ok::<Vec<SaveBackupInfo>, anyhow::Error>(list_save_backup_entries(&runtime_home))
    })
    .await
    .map_err(|e| format!("Save restore task failed: {e}"))?
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn import_save_folder(
    source_dir: String,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    if state.runner.lock().await.active_pid.is_some() {
        return Err("Stop MiniXS before importing a save folder.".to_owned());
    }
    let cfg = state.config.lock().await.clone();
    let runtime_home = victory_home_dir();
    let active_data = resolve_data_dir(&runtime_home, &cfg.launch_settings);
    let title_dir = cfg.title_dir.map(PathBuf::from);
    let src = PathBuf::from(source_dir.trim());
    tokio::task::spawn_blocking(move || {
        let (copied, _) =
            import_save_folder_files(&runtime_home, &active_data, &src, title_dir.as_deref())?;
        Ok::<usize, anyhow::Error>(copied)
    })
    .await
    .map_err(|e| format!("Save import task failed: {e}"))?
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn delete_save_backup(backup_id: String) -> Result<Vec<SaveBackupInfo>, String> {
    let runtime_home = victory_home_dir();
    tokio::task::spawn_blocking(move || {
        delete_save_backup_files(&runtime_home, &backup_id)?;
        Ok::<Vec<SaveBackupInfo>, anyhow::Error>(list_save_backup_entries(&runtime_home))
    })
    .await
    .map_err(|e| format!("Delete backup task failed: {e}"))?
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn open_saves_folder(state: State<'_, AppState>) -> Result<(), String> {
    let cfg = state.config.lock().await.clone();
    let runtime_home = victory_home_dir();
    let dir = v2_saves_slot_dir(&resolve_data_dir(&runtime_home, &cfg.launch_settings));
    let _ = std::fs::create_dir_all(&dir);
    open_in_file_manager(&dir, false);
    Ok(())
}

#[tauri::command]
async fn list_mods(state: State<'_, AppState>) -> Result<crate::mods::ModsState, String> {
    let cfg = state.config.lock().await.clone();
    let build_exe = cfg.active_build().map(|b| PathBuf::from(&b.exe_path));
    let global_dir = crate::mods::global_mods_dir();
    Ok(crate::mods::list_mods_in_dirs(
        &global_dir,
        build_exe.as_deref(),
    ))
}

#[tauri::command]
async fn open_cache_folder(
    legacy: Option<bool>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let cfg = state.config.lock().await.clone();
    let runtime_home = victory_home_dir();
    let is_v2 = preflight_for_cfg(&cfg, &state.hardware).is_v2_build;
    let target = if legacy.unwrap_or(false) {
        default_cache_dir(&runtime_home)
    } else if let Some(custom) = cfg
        .launch_settings
        .cache_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        PathBuf::from(custom)
    } else {
        default_cache_dir_for_version(&runtime_home, is_v2)
    };
    if !legacy.unwrap_or(false) {
        std::fs::create_dir_all(&target)
            .map_err(|e| format!("Could not create cache folder {}: {e}", target.display()))?;
    } else if !target.is_dir() {
        return Err(format!(
            "Legacy cache folder does not exist: {}",
            target.display()
        ));
    }
    open_in_file_manager(&target, false);
    Ok(target.to_string_lossy().into_owned())
}

#[tauri::command]
async fn clear_cache_folder(
    legacy: Option<bool>,
    state: State<'_, AppState>,
) -> Result<ClearCacheResult, String> {
    {
        let r = state.runner.lock().await;
        if matches!(
            r.status.phase,
            crate::runner::ProcessPhase::Running
                | crate::runner::ProcessPhase::Preloading
                | crate::runner::ProcessPhase::HelperRunning
        ) {
            return Err("Stop MiniXS before clearing the shader & pipeline cache.".to_owned());
        }
    }
    let runtime_home = victory_home_dir();
    let (target, is_custom, is_v2) = {
        let cfg = state.config.lock().await.clone();
        let is_v2 = preflight_for_cfg(&cfg, &state.hardware).is_v2_build;
        if legacy.unwrap_or(false) {
            (default_cache_dir(&runtime_home), false, is_v2)
        } else if let Some(custom) = cfg
            .launch_settings
            .cache_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            (PathBuf::from(custom), true, is_v2)
        } else {
            (default_cache_dir_for_version(&runtime_home, is_v2), false, is_v2)
        }
    };

    let removed_entries =
        clear_cache_contents_safely(&target, is_custom).map_err(|e| format!("{e:#}"))?;

    let preflight = {
        let mut guard = state.config.lock().await;
        if !legacy.unwrap_or(false) && !guard.warmed_build_shas.is_empty() {
            guard.warmed_build_shas.clear();
            let _ = save_config_to(&config_file_path(), &guard);
        }
        preflight_for_cfg(&guard, &state.hardware)
    };

    Ok(ClearCacheResult {
        cleared_path: target.to_string_lossy().into_owned(),
        removed_entries,
        preflight,
        legacy_cache_dir: existing_legacy_victory_cache_dir(&runtime_home, is_v2)
            .map(|p| p.to_string_lossy().into_owned()),
    })
}

#[tauri::command]
async fn set_share_pipeline_hashes(
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.share_pipeline_hashes = Some(enabled);
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn get_pipeline_sync_status() -> Result<crate::pipelines::PipelineSyncStatus, String> {
    Ok(crate::pipelines::read_current_sync_status())
}

#[tauri::command]
async fn sync_pipeline_catalog_now(
    state: State<'_, AppState>,
) -> Result<crate::pipelines::PipelineSyncResult, String> {
    let cfg = state.config.lock().await.clone();
    let cache_dir = crate::doctor::resolve_active_cache_dir(&cfg);
    let state_path = crate::pipelines::pipeline_sync_state_path();
    Ok(crate::pipelines::sync_pipeline_catalog(&cache_dir, &state_path, true).await)
}

#[tauri::command]
async fn open_mods_folder() -> Result<String, String> {
    let dir = crate::mods::global_mods_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create mods folder {}: {e}", dir.display()))?;
    open_in_file_manager(&dir, false);
    Ok(dir.to_string_lossy().into_owned())
}

#[tauri::command]
async fn toggle_mod(
    path: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<crate::mods::ModsState, String> {
    let cfg = state.config.lock().await.clone();
    let build_exe = cfg.active_build().map(|b| PathBuf::from(&b.exe_path));
    let global_dir = crate::mods::global_mods_dir();
    let allowed = crate::mods::allowed_mods_dirs(&global_dir, build_exe.as_deref());
    crate::mods::toggle_mod_file(Path::new(&path), enabled, &allowed)
        .map_err(|e| format!("{e:#}"))?;
    Ok(crate::mods::list_mods_in_dirs(
        &global_dir,
        build_exe.as_deref(),
    ))
}

#[tauri::command]
async fn toggle_winmm_proxy(
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<crate::mods::ModsState, String> {
    let cfg = state.config.lock().await.clone();
    let build = cfg
        .active_build()
        .ok_or_else(|| "No active MiniXS build selected.".to_owned())?;
    let build_exe = PathBuf::from(&build.exe_path);
    crate::mods::toggle_winmm_proxy(&build_exe, enabled).map_err(|e| format!("{e:#}"))?;
    let global_dir = crate::mods::global_mods_dir();
    Ok(crate::mods::list_mods_in_dirs(
        &global_dir,
        Some(build_exe.as_path()),
    ))
}

#[tauri::command]
async fn add_mod_file(
    source_path: String,
    overwrite: Option<bool>,
    state: State<'_, AppState>,
) -> Result<crate::mods::AddModResult, String> {
    let cfg = state.config.lock().await.clone();
    let build_exe = cfg.active_build().map(|b| PathBuf::from(&b.exe_path));
    let global_dir = crate::mods::global_mods_dir();
    crate::mods::add_mod_file_into(
        Path::new(&source_path),
        &global_dir,
        build_exe.as_deref(),
        overwrite.unwrap_or(false),
    )
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn remove_mod_file(
    path: String,
    state: State<'_, AppState>,
) -> Result<crate::mods::ModsState, String> {
    let cfg = state.config.lock().await.clone();
    let build_exe = cfg.active_build().map(|b| PathBuf::from(&b.exe_path));
    let global_dir = crate::mods::global_mods_dir();
    let allowed = crate::mods::allowed_mods_dirs(&global_dir, build_exe.as_deref());
    crate::mods::remove_mod_file(Path::new(&path), &allowed).map_err(|e| format!("{e:#}"))?;
    Ok(crate::mods::list_mods_in_dirs(
        &global_dir,
        build_exe.as_deref(),
    ))
}

#[tauri::command]
async fn set_all_mods_enabled(
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<crate::mods::ModsState, String> {
    let cfg = state.config.lock().await.clone();
    let build_exe = cfg.active_build().map(|b| PathBuf::from(&b.exe_path));
    let global_dir = crate::mods::global_mods_dir();
    crate::mods::set_all_mods_enabled_in_dirs(&global_dir, build_exe.as_deref(), enabled)
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn fetch_advisories(force: Option<bool>) -> Result<LauncherAdvisories, String> {
    Ok(fetch_remote_advisories(force.unwrap_or(false)).await)
}

#[tauri::command]
async fn check_self_update(force: Option<bool>) -> Result<Option<LauncherUpdateInfo>, String> {
    check_launcher_update(force.unwrap_or(false))
        .await
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn install_self_update(
    update: LauncherUpdateInfo,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if let Some(main_win) = app.get_webview_window("main") {
        let startup = app.state::<window_state::StartupWindowState>();
        let _ = startup.save_visible_webview_window(&main_win);
    }
    install_launcher_update(&app, &state.runner, &update)
        .await
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn refresh_preflight(state: State<'_, AppState>) -> Result<PreflightReport, String> {
    let cfg = state.config.lock().await.clone();
    Ok(preflight_for_cfg(&cfg, &state.hardware))
}

#[tauri::command]
async fn get_toolchain_status() -> Result<BuildToolchainStatus, String> {
    Ok(check_build_toolchain())
}

#[tauri::command]
async fn set_title_dir(
    dir: String,
    state: State<'_, AppState>,
) -> Result<ConfigAndPreflight, String> {
    let trimmed = dir.trim().to_owned();
    let resolved_dir = if trimmed.is_empty() {
        None
    } else {
        let selected = Path::new(&trimmed);
        validate_game_dir_path(selected)?;
        // If the user selected a parent folder and `game_scarlett_master.exe` (or
        // `MicrosoftGame.config`) was auto-detected 1–2 subfolders deep, normalize `title_dir`
        // directly to that resolved game root so preflight and launch work out of the box.
        let effective = crate::config::detect_title_executable(selected)
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| selected.to_path_buf());
        Some(effective.to_string_lossy().into_owned())
    };
    let mut cfg = state.config.lock().await;
    cfg.title_dir = resolved_dir;
    cfg.title_exe = None;
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    let preflight = preflight_for_cfg(&cfg, &state.hardware);
    Ok(ConfigAndPreflight {
        config: cfg.clone(),
        preflight,
    })
}

#[tauri::command]
async fn set_title_exe(
    exe_path: String,
    state: State<'_, AppState>,
) -> Result<ConfigAndPreflight, String> {
    let trimmed = exe_path.trim().to_owned();
    if trimmed.is_empty() {
        let mut cfg = state.config.lock().await;
        cfg.title_exe = None;
        save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
        let preflight = preflight_for_cfg(&cfg, &state.hardware);
        return Ok(ConfigAndPreflight {
            config: cfg.clone(),
            preflight,
        });
    }

    let path = PathBuf::from(&trimmed);
    validate_game_exe_path(&path)?;

    let mut cfg = state.config.lock().await;
    cfg.title_exe = Some(trimmed);
    if let Some(parent) = path.parent() {
        cfg.title_dir = Some(parent.to_string_lossy().into_owned());
    }
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    let preflight = preflight_for_cfg(&cfg, &state.hardware);
    Ok(ConfigAndPreflight {
        config: cfg.clone(),
        preflight,
    })
}

#[tauri::command]
async fn list_linux_runners() -> Vec<crate::wine::InstalledRunner> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    crate::wine::installed_runners(&home, &crate::wine::which_on_path)
}

#[tauri::command]
async fn set_linux_runner(
    linux_runner: crate::wine::LinuxRunnerConfig,
    state: State<'_, AppState>,
) -> Result<ConfigAndPreflight, String> {
    let mut cfg = state.config.lock().await;
    cfg.linux_runner = linux_runner;
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    let preflight = preflight_for_cfg(&cfg, &state.hardware);
    Ok(ConfigAndPreflight {
        config: cfg.clone(),
        preflight,
    })
}

#[tauri::command]
async fn save_launch_settings(
    mut settings: LaunchSettings,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    settings.extra_vars = sanitize_extra_vars(&settings.extra_vars);
    let mut cfg = state.config.lock().await;
    apply_launch_settings_to_config(&mut cfg, settings);
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn select_profile(
    profile_id: String,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    select_profile_in_config(&mut cfg, &profile_id)?;
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn create_profile(
    name: String,
    description: String,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let clean_name = name.trim().to_owned();
    if clean_name.is_empty() {
        return Err("Profile name cannot be empty.".to_owned());
    }
    let mut cfg = state.config.lock().await;
    let id = format!("profile-{}", chrono::Utc::now().timestamp_millis());
    let profile = LaunchProfile {
        id: id.clone(),
        name: clean_name,
        description: description.trim().to_owned(),
        settings: cfg.launch_settings.clone(),
    };
    cfg.profiles.push(profile);
    cfg.active_profile_id = id;
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn update_profile(
    profile_id: String,
    name: Option<String>,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    update_custom_profile_in_config(&mut cfg, &profile_id, name.as_deref())?;
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn delete_profile(
    profile_id: String,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    if cfg.profiles.len() <= 1 || is_builtin_profile_id(&profile_id) {
        return Err("Cannot delete a built-in profile.".to_owned());
    }
    cfg.profiles.retain(|p| p.id != profile_id);
    if cfg.active_profile_id == profile_id {
        if let Some(first) = cfg.profiles.first().cloned() {
            cfg.active_profile_id = first.id;
            cfg.launch_settings = first.settings;
        }
    }
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn reset_to_recommended(state: State<'_, AppState>) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    let prev_mnk = cfg.launch_settings.mouse_keyboard;
    let prev_fullscreen = cfg.launch_settings.fullscreen;
    let prev_cache = cfg.launch_settings.cache_dir.clone();
    let prev_data = cfg.launch_settings.data_dir.clone();

    let active_ver = cfg.active_build().map(|b| b.version.clone());
    let is_v2 = active_build_is_v2(&cfg);
    let is_lab = is_portwatch_lab_profile(&cfg.active_profile_id);
    let mut rec = if cfg.active_profile_id == PORTWATCH_LAB_RT_PROFILE_ID {
        portwatch_lab_rt_settings_for_version(&state.hardware, active_ver.as_deref())
    } else if cfg.active_profile_id == PORTWATCH_LAB_PROFILE_ID {
        portwatch_lab_settings(&state.hardware)
    } else if cfg.active_profile_id == SAFE_8GB_16GB_PROFILE_ID {
        let active_ver = cfg.active_build().map(|b| b.version.clone());
        safe_8gb_16gb_settings_for_version(&state.hardware, active_ver.as_deref())
    } else {
        recommend_settings_for_version(&state.hardware, is_v2).settings
    };
    rec.mouse_keyboard = prev_mnk;
    if is_lab {
        rec.fullscreen = prev_fullscreen;
    }
    rec.cache_dir = prev_cache;
    rec.data_dir = prev_data;

    cfg.launch_settings = rec.clone();
    cfg.auto_settings_applied = true;
    let active_pid = cfg.active_profile_id.clone();
    if let Some(p) = cfg.profiles.iter_mut().find(|p| p.id == active_pid) {
        p.settings = rec;
    }
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

/// 1-click "Auto-Tune for My PC": reads GPU model/VRAM/RAM + active MiniXS version and picks
/// safe resolution, RT on/off, Auto Stream Budget (DXGI Smart Memory on v2.1+), and a compatible
/// Frame Generation backend without touching saves/cache/input preferences.
#[tauri::command]
async fn auto_tune_for_pc(state: State<'_, AppState>) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    let prev_mnk = cfg.launch_settings.mouse_keyboard;
    let prev_fullscreen = cfg.launch_settings.fullscreen;
    let prev_cache = cfg.launch_settings.cache_dir.clone();
    let prev_data = cfg.launch_settings.data_dir.clone();

    let active_ver = cfg.active_build().map(|b| b.version.clone());
    let is_v2 = active_build_is_v2(&cfg);
    let is_8gb_16gb_rig = state.hardware.gpu.vram_tier == VramTier::Low8Gb
        && state.hardware.system_ram_mb > 0
        && state.hardware.system_ram_mb <= 18_432;

    let (target_profile_id, mut tuned) = if is_8gb_16gb_rig
        && cfg.profiles.iter().any(|p| p.id == SAFE_8GB_16GB_PROFILE_ID)
    {
        (
            SAFE_8GB_16GB_PROFILE_ID.to_owned(),
            safe_8gb_16gb_settings_for_version(&state.hardware, active_ver.as_deref()),
        )
    } else {
        (
            "default".to_owned(),
            recommend_settings_for_version(&state.hardware, is_v2).settings,
        )
    };

    tuned.mouse_keyboard = prev_mnk;
    tuned.fullscreen = prev_fullscreen;
    tuned.cache_dir = prev_cache;
    tuned.data_dir = prev_data;
    tuned.frame_gen_type = effective_frame_gen_type(
        &tuned.frame_gen_type,
        state.hardware.gpu.supports_dlss_fg,
        tuned.mfg_unlocker && state.hardware.gpu.vendor == crate::hardware::GpuVendor::Nvidia,
    )
    .to_owned();
    if crate::config::is_minivi_v2_1_or_newer(active_ver.as_deref()) {
        tuned.stream_budget_mb = None;
    }

    cfg.pre_lab_profile_id = None;
    cfg.pre_lab_settings = None;
    cfg.active_profile_id = target_profile_id.clone();
    cfg.launch_settings = tuned.clone();
    cfg.auto_settings_applied = true;
    if let Some(p) = cfg.profiles.iter_mut().find(|p| p.id == target_profile_id) {
        p.settings = tuned;
    }
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn set_input_mode_preference(
    mouse_keyboard: bool,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.launch_settings.mouse_keyboard = mouse_keyboard;
    cfg.input_mode_chosen = true;
    for p in &mut cfg.profiles {
        p.settings.mouse_keyboard = mouse_keyboard;
    }
    let _ = sync_victory_menu_file(&victory_home_dir(), &cfg.launch_settings);
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn set_theme(theme: String, state: State<'_, AppState>) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.theme = if theme == "light" {
        "light".to_owned()
    } else {
        "dark".to_owned()
    };
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn set_auto_update_launcher(
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.auto_update_launcher = enabled;
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn set_report_preferences(
    auto_send_reports: bool,
    report_endpoint_url: Option<String>,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.auto_send_reports = auto_send_reports;
    cfg.report_endpoint_url = report_endpoint_url
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn open_external_url(url: String, app: AppHandle) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return Err("Only https:// URLs can be opened externally.".to_owned());
    }
    app.opener()
        .open_url(trimmed, None::<&str>)
        .map_err(|e| format!("Failed to open browser URL: {e}"))
}

#[tauri::command]
async fn set_release_feed_url(
    url: Option<String>,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.release_feed_url = url.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn set_custom_redactions(
    terms: Vec<String>,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.custom_redactions = terms
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn fetch_releases(
    force: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Vec<MiniViReleaseInfo>, String> {
    let custom_feed = state.config.lock().await.release_feed_url.clone();
    fetch_minivi_releases(custom_feed.as_deref(), force.unwrap_or(false))
        .await
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn install_release(
    release: MiniViReleaseInfo,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ConfigAndPreflight, String> {
    let tester_key = state.config.lock().await.tester_key.clone();
    check_release_install_allowed(&release, tester_key.as_deref())?;

    let installed = install_minivi_release(&app, &release)
        .await
        .map_err(|e| format!("{e:#}"))?;

    // Auto-provision D3D12 Agility SDK 1.620+ for v2.0 builds immediately on download (copies
    // from shared cache / sibling build folder, or runs `MiniVI.exe get-d3d12` + caches it).
    let installed_exe = PathBuf::from(&installed.exe_path);
    let _ = ensure_v2_agility_sdk_provisioned(
        &installed_exe,
        Some(&installed.version),
        &shared_agility_cache_dir(),
        &managed_builds_dir(),
        |msg| {
            let _ = app.emit(
                "source-build-progress",
                SourceBuildProgress {
                    stage: "installing".to_owned(),
                    percent: 94.0,
                    message: msg.to_owned(),
                },
            );
        },
    )
    .await;

    let mut cfg = state.config.lock().await;
    let prev_was_v2 = active_build_is_v2(&cfg);
    let next_is_v2 = installed_build_is_v2(&installed);
    cfg.builds.retain(|b| b.id != installed.id);
    cfg.active_build_id = Some(installed.id.clone());
    let next_ver = installed.version.clone();
    cfg.builds.insert(0, installed);
    apply_v2_default_rt_on_build_switch(&mut cfg, &state.hardware, prev_was_v2, next_is_v2);
    reconcile_builtin_profiles_for_version(
        &mut cfg,
        state.hardware.gpu.vram_tier == VramTier::Low8Gb,
        Some(next_ver.as_str()),
    );
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;

    let preflight = preflight_for_cfg(&cfg, &state.hardware);
    Ok(ConfigAndPreflight {
        config: cfg.clone(),
        preflight,
    })
}

#[tauri::command]
async fn fetch_source_commits(force: Option<bool>) -> Result<Vec<SourceCommitInfo>, String> {
    fetch_recent_commits(force.unwrap_or(false))
        .await
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn build_from_source(
    profile: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ConfigAndPreflight, String> {
    let installed = sync_and_build_from_source(&app, &state.runner, &profile)
        .await
        .map_err(|e| format!("{e:#}"))?;

    let mut cfg = state.config.lock().await;
    let prev_was_v2 = active_build_is_v2(&cfg);
    let next_is_v2 = installed_build_is_v2(&installed);
    cfg.builds.retain(|b| b.id != installed.id);
    cfg.active_build_id = Some(installed.id.clone());
    let next_ver = installed.version.clone();
    cfg.builds.insert(0, installed);
    apply_v2_default_rt_on_build_switch(&mut cfg, &state.hardware, prev_was_v2, next_is_v2);
    reconcile_builtin_profiles_for_version(
        &mut cfg,
        state.hardware.gpu.vram_tier == VramTier::Low8Gb,
        Some(next_ver.as_str()),
    );
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;

    let preflight = preflight_for_cfg(&cfg, &state.hardware);
    Ok(ConfigAndPreflight {
        config: cfg.clone(),
        preflight,
    })
}

#[tauri::command]
async fn add_local_build(
    exe_path: String,
    label: Option<String>,
    state: State<'_, AppState>,
) -> Result<ConfigAndPreflight, String> {
    let configured_title_exe = state.config.lock().await.title_exe_path();
    let installed = register_local_build(
        Path::new(&exe_path),
        label,
        configured_title_exe.as_deref(),
    )
    .map_err(|e| format!("{e:#}"))?;

    let mut cfg = state.config.lock().await;
    let prev_was_v2 = active_build_is_v2(&cfg);
    let next_is_v2 = installed_build_is_v2(&installed);
    cfg.builds
        .retain(|b| b.id != installed.id && b.exe_path != installed.exe_path);
    cfg.active_build_id = Some(installed.id.clone());
    let next_ver = installed.version.clone();
    cfg.builds.insert(0, installed);
    apply_v2_default_rt_on_build_switch(&mut cfg, &state.hardware, prev_was_v2, next_is_v2);
    reconcile_builtin_profiles_for_version(
        &mut cfg,
        state.hardware.gpu.vram_tier == VramTier::Low8Gb,
        Some(next_ver.as_str()),
    );
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;

    let preflight = preflight_for_cfg(&cfg, &state.hardware);
    Ok(ConfigAndPreflight {
        config: cfg.clone(),
        preflight,
    })
}

#[tauri::command]
async fn select_active_build(
    build_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ConfigAndPreflight, String> {
    let selected = {
        let mut cfg = state.config.lock().await;
        let prev_was_v2 = active_build_is_v2(&cfg);
        let Some(found) = cfg.builds.iter().find(|b| b.id == build_id).cloned() else {
            return Err("Selected build was not found in launcher registry.".to_owned());
        };
        let next_is_v2 = installed_build_is_v2(&found);
        cfg.active_build_id = Some(build_id);
        apply_v2_default_rt_on_build_switch(&mut cfg, &state.hardware, prev_was_v2, next_is_v2);
        reconcile_builtin_profiles_for_version(
            &mut cfg,
            state.hardware.gpu.vram_tier == VramTier::Low8Gb,
            Some(found.version.as_str()),
        );
        save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
        found
    };

    let selected_exe = PathBuf::from(&selected.exe_path);
    if selected_exe.is_file() {
        let mut emitted_status = false;
        let _ = ensure_v2_agility_sdk_provisioned(
            &selected_exe,
            Some(&selected.version),
            &shared_agility_cache_dir(),
            &managed_builds_dir(),
            |msg| {
                emitted_status = true;
                let _ = app.emit(
                    "process-status",
                    ProcessStatusPayload {
                        phase: ProcessPhase::HelperRunning,
                        task_label: msg.to_owned(),
                        exit_code: None,
                        message: msg.to_owned(),
                    },
                );
            },
        )
        .await;
        if emitted_status {
            let _ = app.emit(
                "process-status",
                ProcessStatusPayload {
                    phase: ProcessPhase::Idle,
                    task_label: String::new(),
                    exit_code: None,
                    message: String::new(),
                },
            );
        }
    }

    let cfg = state.config.lock().await.clone();
    let preflight = preflight_for_cfg(&cfg, &state.hardware);
    Ok(ConfigAndPreflight {
        config: cfg,
        preflight,
    })
}

#[tauri::command]
async fn remove_build(
    build_id: String,
    state: State<'_, AppState>,
) -> Result<ConfigAndPreflight, String> {
    {
        let runner_guard = state.runner.lock().await;
        if matches!(
            runner_guard.status.phase,
            ProcessPhase::Running | ProcessPhase::Preloading | ProcessPhase::HelperRunning
        ) {
            return Err("Stop the active MiniVI session before deleting a build.".to_owned());
        }
    }
    let mut cfg = state.config.lock().await;
    if let Some(target) = cfg.builds.iter().find(|b| b.id == build_id).cloned() {
        delete_managed_build_from_disk(&target, &managed_builds_dir())
            .map_err(|e| format!("{e:#}"))?;
    }
    cfg.builds.retain(|b| b.id != build_id);
    if cfg.active_build_id.as_deref() == Some(build_id.as_str()) {
        cfg.active_build_id = cfg.builds.first().map(|b| b.id.clone());
    }
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    let preflight = preflight_for_cfg(&cfg, &state.hardware);
    Ok(ConfigAndPreflight {
        config: cfg.clone(),
        preflight,
    })
}

#[tauri::command]
async fn launch_play(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let mut cfg = state.config.lock().await.clone();
    cfg.launch_settings.frame_gen_type = effective_frame_gen_type(
        &cfg.launch_settings.frame_gen_type,
        state.hardware.gpu.supports_dlss_fg,
        cfg.launch_settings.mfg_unlocker
            && state.hardware.gpu.vendor == crate::hardware::GpuVendor::Nvidia,
    )
    .to_owned();
    let build = cfg
        .active_build()
        .ok_or_else(|| "Download a MiniXS release, build from source, or pick a local executable first.".to_owned())?;
    let build_exe = PathBuf::from(&build.exe_path);
    if !build_exe.is_file() {
        return Err("The selected MiniXS build is missing on disk.".to_owned());
    }

    #[cfg(not(windows))]
    ensure_linux_deps(&app, &build_exe).await?;

    // Ensure v2.0 builds always have D3D12 Agility SDK 1.620+ right before launching (instant copy
    // from shared cache / sibling build folder, or auto-run `MiniVI.exe get-d3d12` + cache it).
    let agility_prov = ensure_v2_agility_sdk_provisioned(
        &build_exe,
        Some(&build.version),
        &shared_agility_cache_dir(),
        &managed_builds_dir(),
        |msg| {
            let _ = app.emit(
                "process-status",
                ProcessStatusPayload {
                    phase: ProcessPhase::HelperRunning,
                    task_label: msg.to_owned(),
                    exit_code: None,
                    message: msg.to_owned(),
                },
            );
        },
    )
    .await;
    if let Err(err) = agility_prov {
        let _ = app.emit(
            "process-status",
            ProcessStatusPayload {
                phase: ProcessPhase::Idle,
                task_label: String::new(),
                exit_code: None,
                message: err.clone(),
            },
        );
        return Err(err);
    }

    let title_exe = cfg
        .title_exe_path()
        .ok_or_else(|| "Pick your game folder or executable in Setup first.".to_owned())?;
    if !title_exe.is_file() {
        return Err(
            "The configured game executable was not found. Pick your Xbox/GDK game folder or game .exe in Setup."
                .to_owned(),
        );
    }
    validate_game_dir_structure(&title_exe)?;

    let is_lab_run = is_portwatch_lab_profile(&cfg.active_profile_id);
    if is_lab_run {
        if let Some(proxy_path) = crate::mods::detect_winmm_proxy(Some(&build_exe)) {
            return Err(format!(
                "PortWatch Lab isolation blocked launch: a winmm.dll proxy was detected beside MiniXS.exe ({}). Windows loads winmm.dll even when LARP_NO_MODS=1 is set. Disable it safely (renames to winmm.dll.disabled) or move it out before running a clean PortWatch Lab report.",
                proxy_path.display()
            ));
        }
    }

    let effective_settings = if is_lab_run {
        build_portwatch_lab_isolated_settings(
            &state.hardware,
            &cfg.active_profile_id,
            &cfg.launch_settings,
            Some(&build.version),
        )
    } else {
        cfg.launch_settings.clone()
    };

    let runtime_home = victory_home_dir();
    if !is_lab_run {
        let _ = sync_victory_menu_file(&runtime_home, &effective_settings);
    }
    {
        let mut cfg_guard = state.config.lock().await;
        record_minivi_version_launch(&mut cfg_guard, &build.version);
        let _ = save_config_to(&config_file_path(), &cfg_guard);
    }
    let prefix = effective_env_prefix(&effective_settings, &runtime_home);

    let is_v2_build = build_requires_agility_sdk_620(Some(&build.version), Some(&build_exe));
    let mut play_args = build_play_args_for_build_version(
        &title_exe,
        &effective_settings,
        prefix,
        is_v2_build,
        Some(&build.version),
    );
    let mut extra_env = build_play_env(&runtime_home, &effective_settings);
    if is_lab_run {
        apply_portwatch_lab_isolation(&mut play_args, &mut extra_env);
        extra_env.retain(|(k, _)| {
            !k.eq_ignore_ascii_case("LARP_LAUNCHER_SYNC")
                && !k.eq_ignore_ascii_case("LARP_F10_SYNC_PATH")
        });
    }
    let f10_sync_path = if !is_lab_run && !has_explicit_launcher_sync_disabled(&effective_settings) {
        let p = f10_sync_file_path(&runtime_home, &effective_settings);
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::remove_file(&p);
        Some(p)
    } else {
        None
    };
    let play_label = format!("MiniXS ({})", build.version);

    // Fire-and-forget opt-in anonymous presence/telemetry ping (never blocks launch).
    dispatch_telemetry_ping(
        Some(app.clone()),
        &cfg,
        &state.hardware,
        env!("CARGO_PKG_VERSION"),
        TelemetryEventKind::GameLaunch,
    );

    // Record a PortWatch Lab run entry whenever launching with a PortWatch Lab preset (Normal or RT-On).
    let lab_run_id = if is_lab_run {
        match start_lab_run(
            &lab_runs_file_path(),
            &runtime_home,
            &state.hardware,
            &cfg.active_profile_id,
            &effective_settings,
            env!("CARGO_PKG_VERSION"),
            &build.version,
        ) {
            Ok(run) => {
                let _ = app.emit("lab-runs-updated", ());
                Some(run.id)
            }
            Err(_) => None,
        }
    } else {
        None
    };

    // Auto-warm shaders on first Play when the shader/pipeline cache for the active build is
    // missing, empty, or sparsely populated (unless opted out in Settings or `--preload` is enabled).
    let disk_warmed = load_config_from(&config_file_path()).warmed_build_shas;
    let mut warmed_shas = cfg.warmed_build_shas.clone();
    for sha in disk_warmed {
        if !warmed_shas.iter().any(|s| s.eq_ignore_ascii_case(&sha)) {
            warmed_shas.push(sha);
        }
    }
    // Auto-warm shaders ONLY for legacy v1 builds when the cache is cold.
    // MiniXS v2.0+ compiles & caches GPU pipelines automatically on demand into
    // `%LOCALAPPDATA%\larp\cache\pipelines\blobs-*` (its `shaders` command is offline-only).
    let should_auto_warm = should_auto_run_v1_shader_warmup(
        &runtime_home,
        &cfg.launch_settings,
        &build.version,
        Some(&build.sha256),
        &warmed_shas,
    );

    let presentmon_capture = lab_run_id.as_ref().map(|run_id| {
        let target_exe_name = build_exe
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| n.to_ascii_lowercase().ends_with(".exe"))
            .unwrap_or("MiniXS.exe")
            .to_owned();
        let resource_dir = app.path().resource_dir().ok();
        let etw_ready = probe_presentmon_status(&runtime_home, resource_dir.as_deref()).etw_ready;
        PendingPresentMonCapture {
            run_id: run_id.clone(),
            target_exe_name,
            resource_dir,
            auto_start_in_world: cfg.launch_settings.auto_capture_presentmon && etw_ready,
        }
    });

    let play_session = ActivePlaySession {
        started_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        hardware: state.hardware.clone(),
        killed_by_user: false,
        launch_exe: build_exe.clone(),
        launch_args: play_args.clone(),
        launch_env: extra_env.clone(),
        task_label: play_label.clone(),
        presentmon_capture: presentmon_capture.clone(),
        auto_restarts_done: 0,
        minivi_version: build.version.clone(),
        active_profile_id: cfg.active_profile_id.clone(),
        build_sha: Some(build.sha256.clone()),
        f10_sync_path,
    };

    if should_auto_warm {
        let title_dir = title_exe
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        // Fast 2-step warmup: `shaders <title_dir>` (~1 min) followed by `warm --used` (~3 min).
        // Never run bare `preload` / bare `warm` (88k+ pipelines, 2+ hours) automatically on Play.
        let shaders_args = vec!["shaders".to_owned(), title_dir];
        let followup = PendingPlayLaunch {
            exe_path: build_exe.clone(),
            args: play_args,
            extra_env: extra_env.clone(),
            task_label: play_label,
            build_sha: Some(build.sha256.clone()),
            lab_run_id,
            play_session: Some(play_session),
            presentmon_capture,
            launch_game_after: true,
            warm_used_after_preload: true,
            warm_used_in_progress: false,
        };
        return spawn_managed_process_with_followup(
            app,
            state.runner.clone(),
            build_exe,
            shaders_args,
            extra_env,
            ProcessPhase::Preloading,
            "Warming shaders for this MiniXS build".to_owned(),
            true,
            Some(followup),
        )
        .await
        .map_err(|e| format!("{e:#}"));
    }

    {
        let mut guard = state.runner.lock().await;
        guard.active_lab_run_id = lab_run_id;
        guard.active_play_session = Some(play_session);
    }

    // Crowdsourced pipeline hash sync: non-blocking, throttled to 6h, 5s timeout, never fails launch.
    crate::pipelines::sync_before_launch_non_blocking(&cfg).await;

    let phase = if cfg.launch_settings.preload_before_launch {
        ProcessPhase::Preloading
    } else {
        ProcessPhase::Running
    };

    spawn_managed_process(
        app,
        state.runner.clone(),
        build_exe,
        play_args,
        extra_env,
        phase,
        play_label,
        true,
    )
    .await
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn skip_first_run_warmup(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    skip_warmup_and_launch(app, state.runner.clone())
        .await
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn run_helper(
    action: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let cfg = state.config.lock().await.clone();
    let build = cfg
        .active_build()
        .ok_or_else(|| "Install or select a MiniXS build first.".to_owned())?;
    let build_exe = PathBuf::from(&build.exe_path);
    if !build_exe.is_file() {
        return Err("The selected build executable is missing on disk.".to_owned());
    }
    let active_exe_name = build_exe
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| n.to_ascii_lowercase().ends_with(".exe"))
        .unwrap_or("MiniXS.exe")
        .to_owned();

    #[cfg(not(windows))]
    if matches!(
        action.as_str(),
        "preload" | "full-preload" | "prewarm-exit" | "get-fsr"
    ) {
        ensure_linux_deps(&app, &build_exe).await?;
        if action == "get-fsr" {
            return Ok(());
        }
    }

    #[cfg(not(windows))]
    if action == "get-dlss" {
        let task_label = "Install NVIDIA DLSS / Streamline SDK".to_owned();
        let emit_status = |phase: ProcessPhase, exit_code: Option<i32>, message: &str| {
            let _ = app.emit(
                "process-status",
                ProcessStatusPayload {
                    phase,
                    task_label: task_label.clone(),
                    exit_code,
                    message: message.to_owned(),
                },
            );
        };
        let emit_log = |text: String| {
            let entry = ProcessLogLine {
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                stream: "launcher".to_owned(),
                text,
            };
            let _ = app.emit("process-log", &entry);
        };

        let runner_cfg = crate::wine::active_runner();
        if crate::wine::is_proton(&runner_cfg)
            && crate::wine::resolve_local_appdata(&runner_cfg).is_none()
        {
            emit_status(
                ProcessPhase::HelperRunning,
                None,
                "Creating the Proton prefix (first start only)...",
            );
            tokio::task::spawn_blocking(move || {
                crate::wine::create_missing_proton_prefix(&runner_cfg, &crate::wine::which_on_path)
            })
            .await
            .map_err(|e| format!("Proton prefix creation failed: {e}"))??;
        }

        let home = victory_home_dir();
        emit_log(format!(
            "[launcher] Downloading NVIDIA Streamline v2.14.16 into {}/nvidia-sdk/Streamline/bin/x64...",
            home.display()
        ));
        let res = linux_deps::install_dlss(&home, |msg| {
            emit_status(ProcessPhase::HelperRunning, None, msg);
        })
        .await;

        return match res {
            Ok(extracted) => {
                let msg = format!(
                    "Installed NVIDIA Streamline SDK ({} DLLs: {}).",
                    extracted.len(),
                    extracted.join(", ")
                );
                emit_log(format!("[launcher] {msg}"));
                emit_status(ProcessPhase::ExitedOk, Some(0), &msg);
                Ok(())
            }
            Err(err) => {
                emit_log(format!("[launcher] NVIDIA DLSS install failed: {err}"));
                emit_status(ProcessPhase::ExitedWithError, Some(1), &err);
                Err(err)
            }
        };
    }

    #[cfg(not(windows))]
    if action == "get-mfg" {
        let task_label = "Install MFG Unlocker v1.7.2".to_owned();
        let emit_status = |phase: ProcessPhase, exit_code: Option<i32>, message: &str| {
            let _ = app.emit(
                "process-status",
                ProcessStatusPayload {
                    phase,
                    task_label: task_label.clone(),
                    exit_code,
                    message: message.to_owned(),
                },
            );
        };
        let emit_log = |text: String| {
            let entry = ProcessLogLine {
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                stream: "launcher".to_owned(),
                text,
            };
            let _ = app.emit("process-log", &entry);
        };

        let runner_cfg = crate::wine::active_runner();
        if crate::wine::is_proton(&runner_cfg)
            && crate::wine::resolve_local_appdata(&runner_cfg).is_none()
        {
            emit_status(
                ProcessPhase::HelperRunning,
                None,
                "Creating the Proton prefix (first start only)...",
            );
            tokio::task::spawn_blocking(move || {
                crate::wine::create_missing_proton_prefix(&runner_cfg, &crate::wine::which_on_path)
            })
            .await
            .map_err(|e| format!("Proton prefix creation failed: {e}"))??;
        }

        let home = victory_home_dir();
        emit_log(format!(
            "[launcher] Downloading MFG Unlocker v1.7.2 into {}/mfg-unlocker...",
            home.display()
        ));
        let res = linux_deps::install_mfg(&home, |msg| {
            emit_status(ProcessPhase::HelperRunning, None, msg);
        })
        .await;

        return match res {
            Ok(extracted) => {
                let msg = format!(
                    "Installed MFG Unlocker v1.7.2 ({}).",
                    extracted.join(", ")
                );
                emit_log(format!("[launcher] {msg}"));
                emit_status(ProcessPhase::ExitedOk, Some(0), &msg);
                Ok(())
            }
            Err(err) => {
                emit_log(format!("[launcher] MFG Unlocker install failed: {err}"));
                emit_status(ProcessPhase::ExitedWithError, Some(1), &err);
                Err(err)
            }
        };
    }

    #[cfg(not(windows))]
    if action == "get-d3d12" {
        // Under Wine/Proton, Direct3D 12 is provided natively by vkd3d-proton; Windows Agility SDK
        // is not used and invoking `MiniXS.exe get-d3d12` under Proton would fail on powershell.exe.
        let msg = "Skipped on Linux: Direct3D 12 is provided natively by vkd3d-proton (Windows Agility SDK is not needed).";
        let entry = ProcessLogLine {
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            stream: "launcher".to_owned(),
            text: format!("[launcher] {msg}"),
        };
        let _ = app.emit("process-log", &entry);
        let _ = app.emit(
            "process-status",
            ProcessStatusPayload {
                phase: ProcessPhase::ExitedOk,
                task_label: "D3D12 Runtime (vkd3d-proton)".to_owned(),
                exit_code: Some(0),
                message: msg.to_owned(),
            },
        );
        return Ok(());
    }

    let runtime_home = victory_home_dir();
    let extra_env = build_play_env(&runtime_home, &cfg.launch_settings);

    if action == "nv-profile" || action == "nv-profile-1024" || action == "nv-profile-remove" {
        let is_remove = action == "nv-profile-remove";
        let mb_str = if action == "nv-profile-1024" { "1024" } else { "2048" };
        let args = if is_remove {
            vec!["nv-profile".to_owned(), "--remove".to_owned()]
        } else {
            vec![
                "nv-profile".to_owned(),
                "--mb".to_owned(),
                mb_str.to_owned(),
                "--exe".to_owned(),
                active_exe_name.clone(),
            ]
        };
        let label = if is_remove {
            "Revert NVIDIA Shader Heap Profile".to_owned()
        } else {
            format!("Shader Heap Fix ({mb_str} MB · {active_exe_name})")
        };

        {
            let mut guard = state.runner.lock().await;
            if guard.active_pid.is_some() {
                return Err(
                    "Stop the running MiniXS task before changing the NVIDIA driver profile."
                        .to_owned(),
                );
            }
            let start_line = ProcessLogLine {
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                stream: "launcher".to_owned(),
                text: format!(
                    "[launcher] Requesting Administrator (UAC) elevation: {} {}",
                    active_exe_name,
                    args.join(" ")
                ),
            };
            guard.session_logs.push(start_line.clone());
            let _ = app.emit("process-log", &start_line);
            guard.status = ProcessStatusPayload {
                phase: ProcessPhase::HelperRunning,
                task_label: label.clone(),
                exit_code: None,
                message: "Waiting for Administrator (UAC) approval...".to_owned(),
            };
            let _ = app.emit("process-status", &guard.status);
        }

        let exe_clone = build_exe.clone();
        let args_clone = args.clone();
        let elev_res = tokio::task::spawn_blocking(move || {
            run_elevated_and_wait(&exe_clone, &args_clone, 60_000)
        })
        .await
        .map_err(|e| format!("Elevated helper task failed: {e}"))?;

        let (ok_result, final_status, log_msg) = match elev_res {
            Ok(0) => {
                {
                    let mut cfg_guard = state.config.lock().await;
                    cfg_guard.nv_shader_heap_applied_exe = if is_remove {
                        None
                    } else {
                        Some(active_exe_name.clone())
                    };
                    cfg_guard.nv_shader_heap_applied_mb = if is_remove {
                        None
                    } else if action == "nv-profile-1024" {
                        Some(1024)
                    } else {
                        Some(2048)
                    };
                    let _ = save_config_to(&config_file_path(), &cfg_guard);
                }
                let msg = if is_remove {
                    "Reverted NVIDIA Shader Heap driver profile to default.".to_owned()
                } else {
                    format!(
                        "Applied {mb_str} MB NVIDIA Shader Heap profile for {active_exe_name}."
                    )
                };
                (
                    Ok(()),
                    ProcessStatusPayload {
                        phase: ProcessPhase::ExitedOk,
                        task_label: label,
                        exit_code: Some(0),
                        message: msg.clone(),
                    },
                    msg,
                )
            }
            Ok(code) => {
                let msg = format!(
                    "{active_exe_name} nv-profile exited with code {code}. Make sure an NVIDIA driver is installed."
                );
                (
                    Err(msg.clone()),
                    ProcessStatusPayload {
                        phase: ProcessPhase::ExitedWithError,
                        task_label: label,
                        exit_code: Some(code as i32),
                        message: msg.clone(),
                    },
                    msg,
                )
            }
            Err(err) => {
                let msg = format!("{err:#}");
                let phase = if msg.contains("UAC prompt declined") {
                    ProcessPhase::Idle
                } else {
                    ProcessPhase::ExitedWithError
                };
                (
                    Err(msg.clone()),
                    ProcessStatusPayload {
                        phase,
                        task_label: label,
                        exit_code: None,
                        message: msg.clone(),
                    },
                    msg,
                )
            }
        };

        {
            let mut guard = state.runner.lock().await;
            let end_line = ProcessLogLine {
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                stream: "launcher".to_owned(),
                text: format!("[launcher] {log_msg}"),
            };
            guard.session_logs.push(end_line.clone());
            let _ = app.emit("process-log", &end_line);
            guard.status = final_status;
            let _ = app.emit("process-status", &guard.status);
        }

        return ok_result;
    }

    if action == "preload" {
        let title_dir = cfg
            .title_dir
            .clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "Pick your game folder in Setup before warming shaders.".to_owned())?;
        let followup = PendingPlayLaunch {
            exe_path: build_exe.clone(),
            args: Vec::new(),
            extra_env: extra_env.clone(),
            task_label: "Fast Shader & Used-Pipeline Warmup".to_owned(),
            build_sha: Some(build.sha256.clone()),
            lab_run_id: None,
            play_session: None,
            presentmon_capture: None,
            launch_game_after: false,
            warm_used_after_preload: true,
            warm_used_in_progress: false,
        };
        return spawn_managed_process_with_followup(
            app,
            state.runner.clone(),
            build_exe,
            vec!["shaders".to_owned(), title_dir],
            extra_env,
            ProcessPhase::Preloading,
            "Fast Shader & Used-Pipeline Warmup".to_owned(),
            false,
            Some(followup),
        )
        .await
        .map_err(|e| format!("{e:#}"));
    }

    let (args, phase, label) = match action.as_str() {
        "prewarm-exit" => {
            let title_exe = crate::config::resolve_title_executable(
                cfg.title_dir.as_deref(),
                cfg.title_exe.as_deref(),
            )
            .ok_or_else(|| {
                "Pick your game folder or game .exe in Setup before pre-warming pipelines."
                    .to_owned()
            })?;
            let is_v2 = is_minivi_v2_version(Some(&build.version));
            let prefix = effective_env_prefix(&cfg.launch_settings, &runtime_home);
            let mut prewarm_settings = cfg.launch_settings.clone();
            prewarm_settings.preload_before_launch = true;
            prewarm_settings.frame_gen_type = effective_frame_gen_type(
                &prewarm_settings.frame_gen_type,
                state.hardware.gpu.supports_dlss_fg,
                prewarm_settings.mfg_unlocker
                    && state.hardware.gpu.vendor == crate::hardware::GpuVendor::Nvidia,
            )
            .to_owned();
            let play_args = build_play_args_for_build_version(
                &title_exe,
                &prewarm_settings,
                prefix,
                is_v2,
                Some(&build.version),
            );
            (
                play_args,
                ProcessPhase::Preloading,
                "Pre-warm Pipelines & Exit (play --preload)".to_owned(),
            )
        }
        "full-preload" => {
            let title_dir = cfg
                .title_dir
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Pick your game folder in Setup before preloading shaders.".to_owned())?;
            (
                vec!["preload".to_owned(), title_dir],
                ProcessPhase::Preloading,
                "Full Offline Preload (Slow, 1-2h)".to_owned(),
            )
        }
        "get-dlss" => (
            vec!["get-dlss".to_owned()],
            ProcessPhase::HelperRunning,
            format!("{active_exe_name} get-dlss"),
        ),
        "get-fsr" => (
            vec!["get-fsr".to_owned()],
            ProcessPhase::HelperRunning,
            format!("{active_exe_name} get-fsr"),
        ),
        "get-d3d12" => (
            vec!["get-d3d12".to_owned()],
            ProcessPhase::HelperRunning,
            format!("{active_exe_name} get-d3d12"),
        ),
        "get-mfg" => (
            vec!["get-mfg".to_owned()],
            ProcessPhase::HelperRunning,
            format!("{active_exe_name} get-mfg"),
        ),
        other => return Err(format!("Unsupported helper action: {other}")),
    };

    spawn_managed_process(
        app,
        state.runner.clone(),
        build_exe,
        args,
        extra_env,
        phase,
        label,
        false,
    )
    .await
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn dismiss_banner(
    banner_id: String,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    if crate::config::record_dismissed_banner(&mut cfg, &banner_id) {
        save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    }
    Ok(cfg.clone())
}

#[tauri::command]
async fn reset_dismissed_banners(state: State<'_, AppState>) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    if !cfg.dismissed_banner_ids.is_empty() {
        cfg.dismissed_banner_ids.clear();
        save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    }
    Ok(cfg.clone())
}

#[tauri::command]
async fn get_controls_ini(
    state: State<'_, AppState>,
) -> Result<crate::controls::ControlsIniState, String> {
    let cfg = state.config.lock().await.clone();
    let path = crate::controls::resolve_controls_ini_path(&victory_home_dir(), &cfg.launch_settings);
    Ok(crate::controls::read_controls_ini_at(&path))
}

#[tauri::command]
async fn set_control_binding(
    key: String,
    value: String,
    state: State<'_, AppState>,
) -> Result<crate::controls::ControlsIniState, String> {
    let cfg = state.config.lock().await.clone();
    let path = crate::controls::resolve_controls_ini_path(&victory_home_dir(), &cfg.launch_settings);
    crate::controls::set_control_binding_at(&path, &key, &value)
}

#[tauri::command]
async fn apply_controls_layout(
    layout: String,
    state: State<'_, AppState>,
) -> Result<crate::controls::ControlsIniState, String> {
    let mut cfg = state.config.lock().await;
    let norm = crate::config::normalize_keyboard_layout(&layout);
    if cfg.launch_settings.keyboard_layout != norm {
        let mut next = cfg.launch_settings.clone();
        next.keyboard_layout = norm.to_owned();
        crate::config::apply_launch_settings_to_config(&mut cfg, next);
        let _ = save_config_to(&config_file_path(), &cfg);
    }
    let path = crate::controls::resolve_controls_ini_path(&victory_home_dir(), &cfg.launch_settings);
    crate::controls::apply_controls_layout_at(&path, norm)
}

#[tauri::command]
async fn set_controls_scroll_scope_zoom(
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<crate::controls::ControlsIniState, String> {
    let mut cfg = state.config.lock().await;
    if cfg.launch_settings.scroll_scope_zoom != Some(enabled) {
        let mut next = cfg.launch_settings.clone();
        next.scroll_scope_zoom = Some(enabled);
        crate::config::apply_launch_settings_to_config(&mut cfg, next);
        let _ = save_config_to(&config_file_path(), &cfg);
    }
    let path = crate::controls::resolve_controls_ini_path(&victory_home_dir(), &cfg.launch_settings);
    crate::controls::set_scroll_scope_zoom_at(&path, enabled)
}

#[tauri::command]
async fn reset_controls_preset(
    preset: String,
    layout: String,
    state: State<'_, AppState>,
) -> Result<crate::controls::ControlsIniState, String> {
    let mut cfg = state.config.lock().await;
    let norm = crate::config::normalize_keyboard_layout(&layout);
    if cfg.launch_settings.keyboard_layout != norm {
        let mut next = cfg.launch_settings.clone();
        next.keyboard_layout = norm.to_owned();
        crate::config::apply_launch_settings_to_config(&mut cfg, next);
        let _ = save_config_to(&config_file_path(), &cfg);
    }
    let path = crate::controls::resolve_controls_ini_path(&victory_home_dir(), &cfg.launch_settings);
    crate::controls::reset_controls_preset_at(&path, &preset, norm)
}

#[tauri::command]
async fn open_controls_ini_folder(state: State<'_, AppState>) -> Result<(), String> {
    let cfg = state.config.lock().await.clone();
    let path = crate::controls::resolve_controls_ini_path(&victory_home_dir(), &cfg.launch_settings);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
        if path.is_file() {
            open_in_file_manager(&path, true);
        } else {
            open_in_file_manager(parent, false);
        }
    }
    Ok(())
}

#[tauri::command]
async fn sync_f10_settings(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<F10SettingsSyncedPayload>, String> {
    let sync_path = {
        let cfg = state.config.lock().await;
        f10_sync_file_path(&victory_home_dir(), &cfg.launch_settings)
    };
    crate::runner::sync_f10_settings_from_disk(&app, &sync_path)
        .await
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn stop_process(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    stop_active_process(&app, &state.runner)
        .await
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn clear_session_logs(state: State<'_, AppState>) -> Result<(), String> {
    state.runner.lock().await.session_logs.clear();
    Ok(())
}

#[tauri::command]
async fn list_logs() -> Result<Vec<LogFileSummary>, String> {
    Ok(list_victory_logs())
}

#[tauri::command]
async fn diagnose_log(
    log_path: String,
    force: Option<bool>,
    state: State<'_, AppState>,
) -> Result<crate::doctor::DoctorReport, String> {
    let pb = PathBuf::from(&log_path);
    if crate::mods::has_parent_traversal(&pb)
        || crate::mods::is_symlink_or_reparse_point(&pb)
        || !pb.is_file()
    {
        return Err(format!("Log file not found or invalid: {}", pb.display()));
    }
    let ext_ok = pb
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("log"));
    if !ext_ok {
        return Err("Only .log files can be diagnosed by MiniXS Doctor.".to_owned());
    }
    let cfg = state.config.lock().await.clone();
    let hw = state.hardware.clone();
    let force_recheck = force.unwrap_or(false);
    tokio::task::spawn_blocking(move || {
        let cache_dir = crate::doctor::resolve_active_cache_dir(&cfg);
        let host = crate::doctor::build_live_host_context(&hw, &cache_dir);
        let sanitize_ctx = crate::sanitizer::SanitizeContext {
            title_dir: cfg.title_dir.clone(),
            build_exe: cfg.active_build().map(|b| b.exe_path.clone()),
            cache_dir: cfg.launch_settings.cache_dir.clone(),
            data_dir: cfg.launch_settings.data_dir.clone(),
            custom_terms: cfg.custom_redactions.clone(),
            username: None,
            computer_name: None,
        };
        let active_ver = cfg.active_build().map(|b| b.version.as_str());
        crate::doctor::diagnose_log_file(&pb, None, active_ver, &host, &sanitize_ctx, force_recheck)
    })
    .await
    .map_err(|e| format!("Doctor task error: {e}"))?
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn get_log_doctor_badge(
    log_path: String,
) -> Result<Option<crate::doctor::DoctorBadge>, String> {
    let pb = PathBuf::from(&log_path);
    if crate::mods::has_parent_traversal(&pb) {
        return Ok(None);
    }
    Ok(crate::doctor::read_doctor_badge(&pb))
}

#[tauri::command]
async fn clear_stale_shader_cache(
    state: State<'_, AppState>,
) -> Result<crate::doctor::StaleCacheCleanResult, String> {
    {
        let r = state.runner.lock().await;
        if matches!(
            r.status.phase,
            crate::runner::ProcessPhase::Running
                | crate::runner::ProcessPhase::Preloading
                | crate::runner::ProcessPhase::HelperRunning
        ) {
            return Err("Stop MiniXS before cleaning the shader & pipeline cache.".to_owned());
        }
    }
    let (target, is_custom) = {
        let cfg = state.config.lock().await.clone();
        let is_custom = cfg
            .launch_settings
            .cache_dir
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());
        (crate::doctor::resolve_active_cache_dir(&cfg), is_custom)
    };
    let result = tokio::task::spawn_blocking(move || {
        crate::doctor::clear_stale_shader_cache_in(&target, is_custom)
    })
    .await
    .map_err(|e| format!("Cache cleaner task error: {e}"))?
    .map_err(|e| format!("{e:#}"))?;

    {
        let mut guard = state.config.lock().await;
        if !guard.warmed_build_shas.is_empty() {
            guard.warmed_build_shas.clear();
            let _ = save_config_to(&config_file_path(), &guard);
        }
    }
    Ok(result)
}

#[tauri::command]
async fn read_victory_log(path: String) -> Result<LogReadResult, String> {
    let p = Path::new(&path);
    let content = read_log_tail(p, 256 * 1024).map_err(|e| format!("{e:#}"))?;
    let full = read_log_for_analysis(p).unwrap_or_else(|_| content.clone());
    let analysis = analyze_log(&full);
    Ok(LogReadResult { content, analysis })
}

#[tauri::command]
async fn analyze_current_logs(log_text: String) -> Result<LogAnalysis, String> {
    Ok(analyze_log(&log_text))
}

#[tauri::command]
async fn analyze_play_log_timeseries(path: String) -> Result<PlayLogTimeSeries, String> {
    let pb = PathBuf::from(path);
    tokio::task::spawn_blocking(move || {
        if !pb.is_file() {
            anyhow::bail!("Log file not found: {}", pb.display());
        }
        let file_name = pb
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("minivi-play.log")
            .to_owned();
        let full = read_log_for_analysis(&pb)?;
        Ok(parse_play_log_timeseries(&file_name, &full))
    })
    .await
    .map_err(|e| format!("Log analytics task error: {e}"))?
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn get_report_preview(state: State<'_, AppState>) -> Result<ReportPreview, String> {
    let cfg = state.config.lock().await.clone();
    let preflight = preflight_for_cfg(&cfg, &state.hardware);
    let (session_logs, session_start_epoch_secs) = {
        let r = state.runner.lock().await;
        (r.session_logs.clone(), r.last_launch_epoch_secs)
    };
    let runtime_home = victory_home_dir();
    let newest_log = list_victory_logs()
        .first()
        .and_then(|f| read_log_for_analysis(Path::new(&f.path)).ok());

    let input = ReportInput {
        hardware: &state.hardware,
        settings: &cfg.launch_settings,
        active_build: cfg.active_build(),
        preflight: &preflight,
        session_logs: &session_logs,
        victory_home: runtime_home,
        sanitize_ctx: build_sanitize_context(&cfg),
        session_start_epoch_secs,
    };
    let payload = build_sanitized_report_payload(&input, newest_log.as_deref(), "manual");
    let markdown_summary = payload.markdown_summary.clone();
    let github_issue_url = build_github_issue_url(&input, &markdown_summary);
    let sanitized_json_preview =
        serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned());
    let report_endpoint = resolve_report_endpoint(cfg.report_endpoint_url.as_deref());
    Ok(ReportPreview {
        markdown_summary,
        github_issue_url,
        sanitized_json_preview,
        report_endpoint,
        default_report_endpoint: REPORT_ENDPOINT_URL.to_owned(),
    })
}

#[tauri::command]
async fn send_report(
    trigger: Option<String>,
    state: State<'_, AppState>,
) -> Result<SendReportResult, String> {
    let cfg = state.config.lock().await.clone();
    let endpoint = resolve_report_endpoint(cfg.report_endpoint_url.as_deref()).ok_or_else(|| {
        "No report endpoint configured yet. Set a Report Endpoint URL in Settings -> Diagnostics & Testing, or use Open GitHub Issue."
            .to_owned()
    })?;
    let preflight = preflight_for_cfg(&cfg, &state.hardware);
    let (session_logs, session_start_epoch_secs) = {
        let r = state.runner.lock().await;
        (r.session_logs.clone(), r.last_launch_epoch_secs)
    };
    let runtime_home = victory_home_dir();
    let newest_log = list_victory_logs()
        .first()
        .and_then(|f| read_log_for_analysis(Path::new(&f.path)).ok());

    let input = ReportInput {
        hardware: &state.hardware,
        settings: &cfg.launch_settings,
        active_build: cfg.active_build(),
        preflight: &preflight,
        session_logs: &session_logs,
        victory_home: runtime_home,
        sanitize_ctx: build_sanitize_context(&cfg),
        session_start_epoch_secs,
    };
    let trig = trigger.unwrap_or_else(|| "manual".to_owned());
    let payload = build_sanitized_report_payload(&input, newest_log.as_deref(), &trig);
    post_sanitized_report(&endpoint, &payload)
        .await
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn export_report_bundle(state: State<'_, AppState>) -> Result<ReportBundleResult, String> {
    let cfg = state.config.lock().await.clone();
    let preflight = preflight_for_cfg(&cfg, &state.hardware);
    let (session_logs, session_start_epoch_secs) = {
        let r = state.runner.lock().await;
        (r.session_logs.clone(), r.last_launch_epoch_secs)
    };
    let runtime_home = victory_home_dir();
    let input = ReportInput {
        hardware: &state.hardware,
        settings: &cfg.launch_settings,
        active_build: cfg.active_build(),
        preflight: &preflight,
        session_logs: &session_logs,
        victory_home: runtime_home,
        sanitize_ctx: build_sanitize_context(&cfg),
        session_start_epoch_secs,
    };
    let result = export_report_zip(&input, None).map_err(|e| format!("{e:#}"))?;

    open_in_file_manager(Path::new(&result.zip_path), true);

    Ok(result)
}

#[tauri::command]
async fn open_victory_logs_folder() -> Result<(), String> {
    let larp_logs = crate::config::larp_home_dir().join("logs");
    let victory_logs = victory_home_dir().join("logs");
    let dir = if larp_logs.is_dir() && !crate::logs::list_victory_logs_in(&larp_logs).is_empty() {
        larp_logs
    } else {
        let _ = std::fs::create_dir_all(&victory_logs);
        victory_logs
    };
    open_in_file_manager(&dir, false);
    Ok(())
}

#[tauri::command]
async fn list_session_screenshots(
    state: State<'_, AppState>,
) -> Result<Vec<ScreenshotInfo>, String> {
    let since = state.runner.lock().await.last_launch_epoch_secs;
    let victory_dir = screenshots_dir(&victory_home_dir());
    let larp_dir = screenshots_dir(&crate::config::larp_home_dir());
    tokio::task::spawn_blocking(move || {
        let collect = |filter_since: Option<u64>| {
            let mut merged = list_screenshots_in(&victory_dir, filter_since, 8, true);
            if larp_dir != victory_dir && larp_dir.is_dir() {
                for shot in list_screenshots_in(&larp_dir, filter_since, 8, true) {
                    if !merged.iter().any(|s| s.path == shot.path) {
                        merged.push(shot);
                    }
                }
                merged.sort_by(|a, b| {
                    b.modified_epoch_secs
                        .cmp(&a.modified_epoch_secs)
                        .then_with(|| b.name.cmp(&a.name))
                });
                merged.truncate(8);
            }
            merged
        };
        let mut shots = collect(since);
        if shots.is_empty() && since.is_some() {
            // Also show recent screenshots if the user hasn't taken one in the current run yet
            shots = collect(None);
        }
        shots
    })
    .await
    .map_err(|e| format!("Failed to list screenshots: {e}"))
}

#[tauri::command]
async fn capture_screenshot(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ScreenshotInfo, String> {
    capture_or_detect_screenshot(app, state.runner.clone(), victory_home_dir(), false)
        .await
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn copy_screenshot_to_clipboard(path: String) -> Result<(), String> {
    let pb = PathBuf::from(path);
    tokio::task::spawn_blocking(move || copy_png_to_clipboard(&pb))
        .await
        .map_err(|e| format!("Clipboard task error: {e}"))?
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn open_screenshots_folder() -> Result<(), String> {
    let dir = screenshots_dir(&victory_home_dir());
    let _ = std::fs::create_dir_all(&dir);
    open_in_file_manager(&dir, false);
    Ok(())
}

#[tauri::command]
async fn get_telemetry_preview(state: State<'_, AppState>) -> Result<TelemetryPreview, String> {
    let cfg = state.config.lock().await.clone();
    Ok(build_telemetry_preview(
        &cfg,
        &state.hardware,
        env!("CARGO_PKG_VERSION"),
    ))
}

#[tauri::command]
async fn save_telemetry_consent(
    presence_opt_in: bool,
    telemetry_opt_in: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    ensure_telemetry_install_id(&mut cfg);
    cfg.presence_opt_in = Some(presence_opt_in);
    cfg.telemetry_opt_in = Some(telemetry_opt_in);
    cfg.telemetry_consent_version = Some(env!("CARGO_PKG_VERSION").to_owned());
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    let snapshot = cfg.clone();
    drop(cfg);

    dispatch_telemetry_ping(
        Some(app),
        &snapshot,
        &state.hardware,
        env!("CARGO_PKG_VERSION"),
        TelemetryEventKind::AppOpen,
    );
    Ok(snapshot)
}

#[tauri::command]
async fn set_telemetry_preferences(
    presence_opt_in: bool,
    telemetry_opt_in: bool,
    telemetry_endpoint_url: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    ensure_telemetry_install_id(&mut cfg);
    cfg.presence_opt_in = Some(presence_opt_in);
    cfg.telemetry_opt_in = Some(telemetry_opt_in);
    cfg.telemetry_consent_version = Some(env!("CARGO_PKG_VERSION").to_owned());
    cfg.telemetry_endpoint_url = telemetry_endpoint_url
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    let snapshot = cfg.clone();
    drop(cfg);

    if snapshot.presence_opt_in == Some(true) || snapshot.telemetry_opt_in == Some(true) {
        dispatch_telemetry_ping(
            Some(app),
            &snapshot,
            &state.hardware,
            env!("CARGO_PKG_VERSION"),
            TelemetryEventKind::Heartbeat,
        );
    }
    Ok(snapshot)
}

#[tauri::command]
async fn get_online_count(state: State<'_, AppState>) -> Result<Option<u64>, String> {
    let snapshot = state.config.lock().await.clone();
    Ok(fetch_online_count(&snapshot, env!("CARGO_PKG_VERSION")).await)
}

#[tauri::command]
async fn mark_whats_new_seen(
    launcher_version: Option<String>,
    minivi_tag: Option<String>,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    let mut changed = false;
    if let Some(v) = launcher_version
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        if cfg.last_seen_launcher_version.as_deref() != Some(v.as_str()) {
            cfg.last_seen_launcher_version = Some(v);
            changed = true;
        }
    }
    if let Some(t) = minivi_tag
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        if cfg.last_seen_minivi_tag.as_deref() != Some(t.as_str()) {
            cfg.last_seen_minivi_tag = Some(t);
            changed = true;
        }
    }
    if changed {
        save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    }
    Ok(cfg.clone())
}

#[tauri::command]
async fn reset_telemetry_install_id(state: State<'_, AppState>) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.telemetry_install_id = generate_uuid_v4();
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SharePerfLogRequest {
    pub log_path: Option<String>,
    pub lab_run_id: Option<String>,
    pub note: Option<String>,
    pub always_share: Option<bool>,
    pub duration_secs: Option<u64>,
    pub avg_fps: Option<f64>,
    pub exit_status: Option<String>,
    pub crash_kind: Option<String>,
    pub crash_sig: Option<String>,
    pub minivi_version: Option<String>,
    pub res: Option<String>,
    pub rt_mode: Option<String>,
    pub preset: Option<String>,
}

#[tauri::command]
async fn set_perf_log_share_mode(
    mode: String,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.perf_log_share_mode = normalize_perf_log_share_mode(&mode).to_owned();
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn share_performance_log(
    req: SharePerfLogRequest,
    state: State<'_, AppState>,
) -> Result<SharePerfLogResult, String> {
    let cfg = {
        let mut guard = state.config.lock().await;
        let mut dirty = ensure_telemetry_install_id(&mut guard);
        if req.always_share == Some(true) && guard.perf_log_share_mode != "always" {
            guard.perf_log_share_mode = "always".to_owned();
            dirty = true;
        }
        if dirty {
            save_config_to(&config_file_path(), &guard).map_err(|e| format!("{e:#}"))?;
        }
        guard.clone()
    };

    let (session_logs, last_candidate, last_launch_epoch) = {
        let r = state.runner.lock().await;
        (
            r.session_logs.clone(),
            r.last_perf_log_candidate.clone(),
            r.last_launch_epoch_secs,
        )
    };

    let lab_run: Option<LabRunRecord> = req
        .lab_run_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|id| {
            load_lab_runs_from(&lab_runs_file_path())
                .into_iter()
                .find(|r| r.id == id)
        });

    let effective_log_path = req
        .log_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| lab_run.as_ref().and_then(|r| r.log_path.clone()))
        .or_else(|| {
            if req.lab_run_id.is_none() {
                last_candidate.as_ref().and_then(|c| c.log_path.clone())
            } else {
                None
            }
        });

    let matching_candidate = last_candidate.as_ref().filter(|c| {
        if let Some(ref lp) = effective_log_path {
            c.log_path.as_deref() == Some(lp.as_str())
        } else {
            req.lab_run_id.is_none()
        }
    });

    let file_log_text: Option<String> = if let Some(ref lp) = effective_log_path {
        std::fs::read_to_string(lp).ok()
    } else if session_logs.is_empty() && matching_candidate.is_none() {
        list_victory_logs()
            .first()
            .and_then(|newest| std::fs::read_to_string(&newest.path).ok())
    } else {
        None
    };

    let include_live_context = req.log_path.as_deref().map(str::trim).unwrap_or("").is_empty()
        || matching_candidate.is_some();
    let session_line_refs: Vec<&str> = if include_live_context {
        session_logs.iter().map(|l| l.text.as_str()).collect()
    } else {
        Vec::new()
    };
    let recent_crashes_log: Option<String> = if include_live_context {
        let victory_home = victory_home_dir();
        let data_dir_path = cfg
            .launch_settings
            .data_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let since_epoch = last_launch_epoch.unwrap_or(0).saturating_sub(5);
        find_latest_crashes_log(&victory_home, data_dir_path.as_deref())
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|raw| {
                if since_epoch > 0 {
                    filter_crashes_log_since(&raw, since_epoch)
                } else {
                    raw
                }
            })
            .filter(|s| !s.trim().is_empty())
    } else {
        None
    };

    let raw_log = assemble_perf_log_source(
        file_log_text.as_deref(),
        &session_line_refs,
        recent_crashes_log.as_deref(),
        matching_candidate,
    )
    .ok_or_else(|| {
        if let Some(ref lp) = effective_log_path {
            format!("Could not read log file at {lp}, and no live session output is available.")
        } else {
            "No session or saved log file is available to share yet.".to_owned()
        }
    })?;

    let default_res = if cfg.launch_settings.console_profile == "series-s" {
        format!("{}p", cfg.launch_settings.series_s_res.trim())
    } else {
        match cfg.launch_settings.resolution.as_str() {
            "4k" => "4k".to_owned(),
            "1080to1440" => "1080to1440".to_owned(),
            _ => "1440p".to_owned(),
        }
    };
    let default_minivi = cfg
        .active_build()
        .map(|b| b.version.clone())
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "none".to_owned());

    let candidate = if let Some(ref run) = lab_run {
        let res = if run.settings.console_profile == "series-s" {
            format!("{}p", run.settings.series_s_res.trim())
        } else {
            match run.settings.resolution.as_str() {
                "4k" => "4k".to_owned(),
                "1080to1440" => "1080to1440".to_owned(),
                _ => "1440p".to_owned(),
            }
        };
        let duration_secs = run
            .performance
            .session_duration_secs
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| v.round() as u64)
            .or_else(|| run.ended_at.map(|e| e.saturating_sub(run.started_at)))
            .unwrap_or(0);
        let dred = run.stability.dred_count as u64;
        let dev_rem = run.stability.device_removed_count as u64;
        let fatal = run.stability.fatal_error_count as u64;
        let exit_status = classify_exit_status(run.stability.exit_code, false, dev_rem, dred);
        let is_crash = crate::telemetry::is_session_crash(
            run.stability.exit_code,
            false,
            dred,
            dev_rem,
            fatal,
        );
        let (crash_kind, crash_sig) =
            if is_crash && !crate::telemetry::is_clean_exit_code(run.stability.exit_code) {
                let (k, s) = extract_crash_diagnostics(
                None,
                Some(&raw_log),
                None,
                run.stability.exit_code,
                dred,
                dev_rem,
            );
            (Some(k), Some(s))
        } else {
            (None, None)
        };
        PerfLogPromptCandidate {
            duration_secs,
            avg_fps: run.performance.avg_fps,
            exit_status,
            crash_kind,
            crash_sig,
            minivi_version: run.minivi_version.clone(),
            res,
            rt_mode: classify_rt_mode(&run.settings).to_owned(),
            preset: run.preset.clone(),
            log_path: effective_log_path,
            lab_run_id: Some(run.id.clone()),
        }
    } else if req.duration_secs.is_some() || req.exit_status.is_some() {
        PerfLogPromptCandidate {
            duration_secs: req
                .duration_secs
                .or_else(|| last_candidate.as_ref().map(|c| c.duration_secs))
                .unwrap_or(0),
            avg_fps: req
                .avg_fps
                .or_else(|| last_candidate.as_ref().and_then(|c| c.avg_fps)),
            exit_status: req
                .exit_status
                .or_else(|| last_candidate.as_ref().map(|c| c.exit_status.clone()))
                .unwrap_or_else(|| "clean".to_owned()),
            crash_kind: req
                .crash_kind
                .or_else(|| last_candidate.as_ref().and_then(|c| c.crash_kind.clone())),
            crash_sig: req
                .crash_sig
                .or_else(|| last_candidate.as_ref().and_then(|c| c.crash_sig.clone())),
            minivi_version: req
                .minivi_version
                .or_else(|| last_candidate.as_ref().map(|c| c.minivi_version.clone()))
                .unwrap_or(default_minivi),
            res: req
                .res
                .or_else(|| last_candidate.as_ref().map(|c| c.res.clone()))
                .unwrap_or(default_res),
            rt_mode: req
                .rt_mode
                .or_else(|| last_candidate.as_ref().map(|c| c.rt_mode.clone()))
                .unwrap_or_else(|| classify_rt_mode(&cfg.launch_settings).to_owned()),
            preset: req
                .preset
                .or_else(|| last_candidate.as_ref().map(|c| c.preset.clone()))
                .unwrap_or_else(|| {
                    classify_preset_slug(&cfg.active_profile_id, &cfg.launch_settings).to_owned()
                }),
            log_path: effective_log_path,
            lab_run_id: None,
        }
    } else {
        // Manual share from Logs tab for an arbitrary selected or newest log file
        let parsed = parse_run_log(&raw_log);
        let dred = parsed.stability.dred_count as u64;
        let dev_rem = parsed.stability.device_removed_count as u64;
        let fatal = parsed.stability.fatal_error_count as u64;
        let exit_status = if dev_rem > 0 || dred > 0 {
            "device_removed".to_owned()
        } else if fatal > 0 {
            "crash".to_owned()
        } else {
            last_candidate
                .as_ref()
                .filter(|c| c.log_path == effective_log_path)
                .map(|c| c.exit_status.clone())
                .unwrap_or_else(|| "clean".to_owned())
        };
        let is_crash = exit_status == "crash" || exit_status == "device_removed";
        let (crash_kind, crash_sig) = if is_crash {
            if let Some(mc) = matching_candidate.filter(|c| c.crash_kind.is_some()) {
                (mc.crash_kind.clone(), mc.crash_sig.clone())
            } else {
                let (k, s) = extract_crash_diagnostics(
                    recent_crashes_log.as_deref(),
                    Some(&raw_log),
                    None,
                    None,
                    dred,
                    dev_rem,
                );
                (Some(k), Some(s))
            }
        } else {
            (None, None)
        };
        let duration_secs = last_candidate
            .as_ref()
            .filter(|c| c.log_path == effective_log_path)
            .map(|c| c.duration_secs)
            .or_else(|| {
                parsed
                    .performance
                    .session_duration_secs
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .map(|v| v.round() as u64)
            })
            .unwrap_or(0);
        PerfLogPromptCandidate {
            duration_secs,
            avg_fps: parsed.performance.avg_fps.or_else(|| {
                last_candidate
                    .as_ref()
                    .filter(|c| c.log_path == effective_log_path)
                    .and_then(|c| c.avg_fps)
            }),
            exit_status,
            crash_kind,
            crash_sig,
            minivi_version: default_minivi,
            res: default_res,
            rt_mode: classify_rt_mode(&cfg.launch_settings).to_owned(),
            preset: classify_preset_slug(&cfg.active_profile_id, &cfg.launch_settings).to_owned(),
            log_path: effective_log_path,
            lab_run_id: None,
        }
    };

    let fallback_key = candidate
        .lab_run_id
        .clone()
        .or_else(|| last_launch_epoch.map(|ts| format!("live-session-{ts}")))
        .unwrap_or_else(|| "live-session".to_owned());
    let upload_key = canonical_perf_log_key(
        candidate.log_path.as_deref(),
        Some(&fallback_key),
    );

    {
        let mut runner_guard = state.runner.lock().await;
        match runner_guard.perf_log_uploads.begin_upload(&upload_key) {
            Ok(()) => {}
            Err("already_uploaded") => {
                return Ok(SharePerfLogResult {
                    ok: true,
                    endpoint: String::new(),
                    status_code: 200,
                    bytes_sent: 0,
                    trimmed: false,
                    log_key: upload_key,
                    already_uploaded: true,
                    message: "This performance log was already shared.".to_owned(),
                });
            }
            Err(_) => {
                return Err("This performance log is already uploading — please wait.".to_owned());
            }
        }
    }

    let sanitize_ctx = build_sanitize_context(&cfg);
    let (payload, trimmed) = build_perf_log_report_payload(
        &cfg,
        &state.hardware,
        env!("CARGO_PKG_VERSION"),
        &candidate,
        &raw_log,
        req.note.as_deref(),
        &sanitize_ctx,
    );

    match upload_performance_log_report(&cfg, &payload, trimmed, upload_key.clone()).await {
        Ok(res) => {
            state
                .runner
                .lock()
                .await
                .perf_log_uploads
                .mark_uploaded(&upload_key);
            Ok(res)
        }
        Err(e) => {
            state
                .runner
                .lock()
                .await
                .perf_log_uploads
                .abort_upload(&upload_key);
            Err(format!("{e:#}"))
        }
    }
}

#[tauri::command]
async fn list_uploaded_perf_logs(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    Ok(state.runner.lock().await.perf_log_uploads.list_uploaded())
}

#[tauri::command]
async fn dismiss_cold_launch_notice(
    version: String,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let clean = version.trim().to_owned();
    let mut cfg = state.config.lock().await;
    if !clean.is_empty() && cfg.last_warmed_minivi_version.as_deref() != Some(clean.as_str()) {
        cfg.last_warmed_minivi_version = Some(clean);
        save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    }
    Ok(cfg.clone())
}

#[tauri::command]
async fn verify_tester_key(
    key: String,
    state: State<'_, AppState>,
) -> Result<TesterVerifyCommandResult, String> {
    let trimmed = key.trim().to_owned();
    let cfg_snapshot = state.config.lock().await.clone();
    let verify = verify_tester_key_remote(
        &cfg_snapshot,
        &state.hardware,
        env!("CARGO_PKG_VERSION"),
        &trimmed,
    )
    .await
    .map_err(|e| format!("{e:#}"))?;
    if !verify.ok {
        return Ok(TesterVerifyCommandResult {
            verify,
            config: None,
        });
    }
    let mut cfg = state.config.lock().await;
    cfg.tester_key = Some(trimmed);
    cfg.tester_name = verify
        .tester_name
        .clone()
        .or_else(|| Some("Tester".to_owned()));
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(TesterVerifyCommandResult {
        verify,
        config: Some(cfg.clone()),
    })
}

#[tauri::command]
async fn clear_tester_key(state: State<'_, AppState>) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.tester_key = None;
    cfg.tester_name = None;
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn set_tester_show_name_default(
    show_name: bool,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.tester_show_name_default = show_name;
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn set_hide_prerelease_warning(
    hide: bool,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let mut cfg = state.config.lock().await;
    cfg.hide_prerelease_warning = hide;
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn update_tester_name(
    name: String,
    state: State<'_, AppState>,
) -> Result<LauncherConfig, String> {
    let cfg_snapshot = state.config.lock().await.clone();
    let tester_key = cfg_snapshot
        .tester_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or_else(|| "No verified tester invite key is saved.".to_owned())?
        .to_owned();

    let res = update_tester_name_remote(
        &cfg_snapshot,
        env!("CARGO_PKG_VERSION"),
        &tester_key,
        &name,
    )
    .await
    .map_err(|e| format!("{e:#}"))?;

    if !res.ok {
        return Err(res
            .error
            .unwrap_or_else(|| "Could not update display name.".to_owned()));
    }

    let canonical_name = res
        .tester_name
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| name.trim().to_owned());

    let mut cfg = state.config.lock().await;
    if cfg
        .tester_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .is_none()
    {
        return Err("Signed out of Selected Tester mode.".to_owned());
    }
    cfg.tester_name = Some(canonical_name);
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;
    Ok(cfg.clone())
}

#[tauri::command]
async fn submit_tester_application(
    input: TesterApplicationInput,
    state: State<'_, AppState>,
) -> Result<TesterApplicationResult, String> {
    let cfg_snapshot = {
        let mut cfg = state.config.lock().await;
        if cfg.telemetry_install_id.trim().is_empty() {
            ensure_telemetry_install_id(&mut cfg);
            let _ = save_config_to(&config_file_path(), &cfg);
        }
        cfg.clone()
    };

    let sanitize_ctx = build_sanitize_context(&cfg_snapshot);
    let payload = build_tester_application_payload(
        &cfg_snapshot,
        &state.hardware,
        env!("CARGO_PKG_VERSION"),
        &input,
        &sanitize_ctx,
    )?;

    let res = submit_tester_application_remote(&cfg_snapshot, env!("CARGO_PKG_VERSION"), &payload)
        .await
        .map_err(|e| format!("{e:#}"))?;

    if res.ok {
        let mut cfg = state.config.lock().await;
        cfg.tester_application_id = Some(res.id.unwrap_or(0));
        let _ = save_config_to(&config_file_path(), &cfg);
    }

    Ok(res)
}

#[derive(Debug, Clone, Serialize)]
struct TesterClaimCommandResult {
    claim: TesterClaimResult,
    config: Option<LauncherConfig>,
}

#[tauri::command]
async fn claim_tester_key(state: State<'_, AppState>) -> Result<TesterClaimCommandResult, String> {
    let cfg_snapshot = {
        let mut cfg = state.config.lock().await;
        if cfg
            .tester_key
            .as_deref()
            .map(str::trim)
            .is_some_and(|k| !k.is_empty())
        {
            return Ok(TesterClaimCommandResult {
                claim: TesterClaimResult {
                    ok: true,
                    status: "already_verified".to_owned(),
                    claimed: false,
                    key: None,
                    tester_name: cfg.tester_name.clone(),
                    role: None,
                    error: None,
                },
                config: None,
            });
        }
        if cfg.telemetry_install_id.trim().is_empty() {
            ensure_telemetry_install_id(&mut cfg);
            let _ = save_config_to(&config_file_path(), &cfg);
        }
        cfg.clone()
    };

    let mut claim = claim_tester_key_remote(&cfg_snapshot, env!("CARGO_PKG_VERSION"))
        .await
        .map_err(|e| format!("{e:#}"))?;

    if !(claim.ok && claim.claimed && claim.status.eq_ignore_ascii_case("approved")) {
        return Ok(TesterClaimCommandResult {
            claim,
            config: None,
        });
    }
    let Some(claimed_key) = claim.key.clone().filter(|k| !k.trim().is_empty()) else {
        claim.claimed = false;
        return Ok(TesterClaimCommandResult {
            claim,
            config: None,
        });
    };

    // Best-effort verify so hardware metadata registers with the Worker and canonical tester_name/role
    // populate even if /tester/claim only returned the key.
    let verified = verify_tester_key_remote(
        &cfg_snapshot,
        &state.hardware,
        env!("CARGO_PKG_VERSION"),
        &claimed_key,
    )
    .await
    .ok()
    .filter(|v| v.ok);

    let resolved_name = verified
        .as_ref()
        .and_then(|v| v.tester_name.clone())
        .or_else(|| claim.tester_name.clone())
        .unwrap_or_else(|| "Tester".to_owned());
    if claim.role.is_none() {
        claim.role = verified.as_ref().and_then(|v| v.role.clone());
    }
    claim.tester_name = Some(resolved_name.clone());

    let mut cfg = state.config.lock().await;
    cfg.tester_key = Some(claimed_key);
    cfg.tester_name = Some(resolved_name);
    save_config_to(&config_file_path(), &cfg).map_err(|e| format!("{e:#}"))?;

    Ok(TesterClaimCommandResult {
        claim,
        config: Some(cfg.clone()),
    })
}

#[tauri::command]
async fn fetch_public_qa_feed(state: State<'_, AppState>) -> Result<PublicQaFeedResult, String> {
    let cfg_snapshot = state.config.lock().await.clone();
    fetch_public_qa_feed_remote(&cfg_snapshot, env!("CARGO_PKG_VERSION"))
        .await
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn list_feedback_log_choices(
    state: State<'_, AppState>,
) -> Result<Vec<FeedbackLogChoice>, String> {
    let cfg = state.config.lock().await.clone();
    let sanitize_ctx = build_sanitize_context(&cfg);
    let lab_runs = load_lab_runs_from(&lab_runs_file_path());
    let victory_logs = list_victory_logs();

    let mut choices: Vec<FeedbackLogChoice> = Vec::new();
    let mut seen_log_keys: std::collections::HashSet<String> = std::collections::HashSet::new();

    // 1. Saved Lab Runs (rich metadata already stored)
    for run in lab_runs.iter().take(15) {
        let log_key = run
            .log_path
            .as_deref()
            .and_then(|p| Path::new(p).file_name().and_then(|n| n.to_str()))
            .map(|s| s.to_ascii_lowercase());
        if let Some(ref k) = log_key {
            seen_log_keys.insert(k.clone());
        }
        let dred = run.stability.dred_count as u64;
        let dev_rem = run.stability.device_removed_count as u64;
        let exit_status = classify_exit_status(run.stability.exit_code, false, dev_rem, dred);
        let rt_label = match run.settings_summary.ray_tracing.as_str() {
            "HW-RT" => "HW-RT",
            "SW-RT" => "SW-RT",
            _ => "RT Off",
        };
        let res_slug = if run.settings.console_profile == "series-s" {
            format!("{}p", run.settings.series_s_res.trim())
        } else {
            run.settings.resolution.clone()
        };
        let dt = chrono::DateTime::from_timestamp(run.started_at as i64, 0)
            .map(|d| d.with_timezone(&chrono::Local).format("%b %d %H:%M").to_string())
            .unwrap_or_else(|| "Recent".to_owned());
        let fps_part = run
            .performance
            .avg_fps
            .map(|f| format!(" · {f:.1} fps"))
            .unwrap_or_default();
        let status_badge = if exit_status == "clean" {
            "Clean"
        } else if exit_status == "device_removed" {
            "GPU Hang"
        } else {
            "Crash"
        };
        let preset_short = if run.preset == "portwatch-rt" {
            "Lab RT"
        } else if run.preset == "portwatch-normal" {
            "Lab"
        } else {
            run.preset.as_str()
        };
        let label = format!(
            "{dt} · {} · {res_slug} · {rt_label} ({preset_short}){fps_part} · {status_badge}",
            run.settings_summary.minivi_version
        );
        choices.push(FeedbackLogChoice {
            id: format!("lab:{}", run.id),
            kind: "lab_run".to_owned(),
            lab_run_id: Some(run.id.clone()),
            log_path: run.log_path.clone(),
            label,
            timestamp_epoch: run.started_at,
            minivi_version: Some(run.settings_summary.minivi_version.clone()),
            res: Some(res_slug),
            rt_mode: Some(classify_rt_mode(&run.settings).to_owned()),
            preset: Some(run.preset.clone()),
            avg_fps: run.performance.avg_fps,
            exit_status,
        });
    }

    // 2. Recent `minixs-play-*.log` / `minivi-play-*.log` files not already represented by a Lab Run
    for log_file in victory_logs.iter().take(20) {
        let lower_name = log_file.name.to_ascii_lowercase();
        if !(lower_name.starts_with("minixs-play-")
            || lower_name.starts_with("minivi-play-")
            || lower_name.starts_with("victory-play-"))
        {
            continue;
        }
        if seen_log_keys.contains(&lower_name) {
            continue;
        }
        seen_log_keys.insert(lower_name);

        let raw = std::fs::read_to_string(&log_file.path).unwrap_or_default();
        let meta = extract_selected_log_metadata(&raw, &sanitize_ctx);
        let dt = chrono::DateTime::from_timestamp(log_file.modified_epoch_secs as i64, 0)
            .map(|d| d.with_timezone(&chrono::Local).format("%b %d %H:%M").to_string())
            .unwrap_or_else(|| "Saved".to_owned());
        let ver = meta
            .minivi_version
            .clone()
            .unwrap_or_else(|| "MiniXS".to_owned());
        let res_part = meta
            .res
            .as_deref()
            .map(|r| format!(" · {r}"))
            .unwrap_or_default();
        let rt_part = match meta.rt_mode.as_deref() {
            Some("hw") => " · HW-RT",
            Some("sw") => " · SW-RT",
            Some("off") => " · RT Off",
            _ => "",
        };
        let fps_part = meta
            .avg_fps
            .map(|f| format!(" · {f:.1} fps"))
            .unwrap_or_default();
        let exit_status = meta
            .exit_status
            .clone()
            .unwrap_or_else(|| "clean".to_owned());
        let status_badge = if exit_status == "clean" {
            "Clean"
        } else if exit_status == "device_removed" {
            "GPU Hang"
        } else {
            "Crash"
        };
        let label = format!("{dt} · {ver}{res_part}{rt_part}{fps_part} · {status_badge}");
        choices.push(FeedbackLogChoice {
            id: format!("log:{}", log_file.path),
            kind: "log_file".to_owned(),
            lab_run_id: None,
            log_path: Some(log_file.path.clone()),
            label,
            timestamp_epoch: log_file.modified_epoch_secs,
            minivi_version: meta.minivi_version,
            res: meta.res,
            rt_mode: meta.rt_mode,
            preset: meta.preset,
            avg_fps: meta.avg_fps,
            exit_status,
        });
    }

    choices.sort_by(|a, b| b.timestamp_epoch.cmp(&a.timestamp_epoch));
    choices.truncate(15);
    Ok(choices)
}

#[tauri::command]
async fn submit_tester_feedback(
    input: TesterFeedbackInput,
    state: State<'_, AppState>,
) -> Result<TesterFeedbackSubmitResult, String> {
    if input.remember_show_name {
        let mut cfg_guard = state.config.lock().await;
        if cfg_guard.tester_show_name_default != input.show_name {
            cfg_guard.tester_show_name_default = input.show_name;
            let _ = save_config_to(&config_file_path(), &cfg_guard);
        }
    }

    let cfg = state.config.lock().await.clone();
    let tester_key = cfg
        .tester_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "No verified tester invite key is configured.".to_owned())?
        .to_owned();

    let (last_candidate, session_logs, last_launch_epoch) = {
        let runner_guard = state.runner.lock().await;
        (
            runner_guard.last_perf_log_candidate.clone(),
            runner_guard.session_logs.clone(),
            runner_guard.last_launch_epoch_secs,
        )
    };

    let sanitize_ctx = build_sanitize_context(&cfg);
    let source_mode = input
        .log_source_mode
        .as_deref()
        .unwrap_or(if input.attach_log { "latest" } else { "none" });

    let (raw_log, selected_meta): (Option<String>, Option<SelectedRunMetadata>) = match source_mode {
        "none" => (None, None),
        "lab_run" => {
            let run_id = input
                .selected_lab_run_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "No saved Lab Run selected.".to_owned())?;
            let runs = load_lab_runs_from(&lab_runs_file_path());
            let run = runs
                .into_iter()
                .find(|r| r.id == run_id)
                .ok_or_else(|| format!("Selected run '{run_id}' could not be found."))?;
            let meta = extract_lab_run_metadata(&run, &sanitize_ctx);
            let file_txt = run
                .log_path
                .as_deref()
                .and_then(|p| std::fs::read_to_string(p).ok());
            (file_txt, Some(meta))
        }
        "log_file" => {
            let log_path = input
                .selected_log_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "No .log file selected.".to_owned())?;
            let file_txt = std::fs::read_to_string(log_path)
                .map_err(|_| "Could not read the selected .log file from disk.".to_owned())?;
            let meta = extract_selected_log_metadata(&file_txt, &sanitize_ctx);
            (Some(file_txt), Some(meta))
        }
        _ => {
            // "latest": assemble latest session/play log + recent crashes.log
            let file_log_text = last_candidate
                .as_ref()
                .and_then(|c| c.log_path.as_deref())
                .and_then(|p| std::fs::read_to_string(p).ok())
                .or_else(|| {
                    list_victory_logs()
                        .first()
                        .and_then(|newest| std::fs::read_to_string(&newest.path).ok())
                });
            let session_line_refs: Vec<&str> =
                session_logs.iter().map(|l| l.text.as_str()).collect();
            let victory_home = victory_home_dir();
            let data_dir_path = cfg
                .launch_settings
                .data_dir
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            let since_epoch = last_launch_epoch.unwrap_or(0).saturating_sub(5);
            let recent_crashes_log = find_latest_crashes_log(&victory_home, data_dir_path.as_deref())
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|raw| {
                    if since_epoch > 0 {
                        filter_crashes_log_since(&raw, since_epoch)
                    } else {
                        raw
                    }
                })
                .filter(|s| !s.trim().is_empty());

            let assembled = assemble_perf_log_source(
                file_log_text.as_deref(),
                &session_line_refs,
                recent_crashes_log.as_deref(),
                last_candidate.as_ref(),
            );
            (assembled, None)
        }
    };

    let (payload, log_attached, log_trimmed) = build_tester_feedback_payload_with_selected(
        &cfg,
        &state.hardware,
        env!("CARGO_PKG_VERSION"),
        &input,
        last_candidate.as_ref(),
        selected_meta.as_ref(),
        raw_log.as_deref(),
        &sanitize_ctx,
    )?;

    submit_tester_feedback_remote(
        &cfg,
        env!("CARGO_PKG_VERSION"),
        &tester_key,
        &payload,
        log_attached,
        log_trimmed,
    )
    .await
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn start_presentmon_capture_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PresentMonRecordingState, String> {
    start_manual_presentmon_capture(
        &app,
        &state.runner,
        &victory_home_dir(),
        "manual start",
    )
    .await
}

#[tauri::command]
async fn stop_presentmon_capture_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PresentMonRecordingState, String> {
    stop_manual_presentmon_capture(&app, &state.runner, &victory_home_dir()).await
}

#[tauri::command]
async fn fetch_my_tester_reports(
    state: State<'_, AppState>,
) -> Result<TesterMyReportsResult, String> {
    let cfg_snapshot = state.config.lock().await.clone();
    let tester_key = cfg_snapshot
        .tester_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "No verified tester invite key is configured.".to_owned())?
        .to_owned();

    let res = fetch_my_tester_reports_remote(&cfg_snapshot, env!("CARGO_PKG_VERSION"), &tester_key)
        .await
        .map_err(|e| format!("{e:#}"))?;

    if res.ok {
        if let Some(ref name) = res.tester_name {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                let mut cfg = state.config.lock().await;
                if cfg.tester_name.as_deref() != Some(trimmed) {
                    cfg.tester_name = Some(trimmed.to_owned());
                    let _ = save_config_to(&config_file_path(), &cfg);
                }
            }
        }
    }
    Ok(res)
}

#[tauri::command]
async fn list_lab_runs() -> Result<Vec<LabRunRecord>, String> {
    let runs_path = lab_runs_file_path();
    let victory_home = victory_home_dir();
    let mut runs = load_lab_runs_from(&runs_path);
    // Re-check screenshots & attachments for the most recent runs so new F12 shots show up cleanly.
    for r in runs.iter_mut().take(15) {
        refresh_lab_run_metrics(r, &victory_home);
    }
    let _ = save_lab_runs_to(&runs_path, &runs);
    Ok(runs)
}

#[tauri::command]
async fn refresh_lab_run(run_id: String) -> Result<LabRunRecord, String> {
    let runs_path = lab_runs_file_path();
    let victory_home = victory_home_dir();
    let mut runs = load_lab_runs_from(&runs_path);
    let record = runs
        .iter_mut()
        .find(|r| r.id == run_id)
        .ok_or_else(|| format!("Lab run '{run_id}' not found"))?;
    refresh_lab_run_metrics(record, &victory_home);
    let out = record.clone();
    save_lab_runs_to(&runs_path, &runs).map_err(|e| format!("{e:#}"))?;
    Ok(out)
}

#[tauri::command]
async fn attach_presentmon_csv(run_id: String, csv_path: String) -> Result<LabRunRecord, String> {
    attach_presentmon_to_run(
        &lab_runs_file_path(),
        &victory_home_dir(),
        &run_id,
        Path::new(&csv_path),
    )
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn reveal_presentmon_csv(csv_path: Option<String>) -> Result<(), String> {
    let target = csv_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_file());

    if let Some(file_path) = target {
        open_in_file_manager(&file_path, true);
    } else {
        let dir = victory_home_dir().join("lab_runs");
        let _ = std::fs::create_dir_all(&dir);
        open_in_file_manager(&dir, false);
    }
    Ok(())
}

#[tauri::command]
async fn delete_lab_run(run_id: String) -> Result<Vec<LabRunRecord>, String> {
    let runs_path = lab_runs_file_path();
    let mut runs = load_lab_runs_from(&runs_path);
    runs.retain(|r| r.id != run_id);
    save_lab_runs_to(&runs_path, &runs).map_err(|e| format!("{e:#}"))?;
    Ok(runs)
}

#[tauri::command]
async fn get_lab_run_markdown(run_id: String) -> Result<String, String> {
    let runs = load_lab_runs_from(&lab_runs_file_path());
    let record = runs
        .iter()
        .find(|r| r.id == run_id)
        .ok_or_else(|| format!("Lab run '{run_id}' not found"))?;
    Ok(build_objective_report_markdown(record))
}

#[tauri::command]
async fn get_presentmon_status(app: AppHandle) -> Result<PresentMonStatus, String> {
    let runtime_home = victory_home_dir();
    let res_dir = app.path().resource_dir().ok();
    Ok(probe_presentmon_status(&runtime_home, res_dir.as_deref()))
}

#[tauri::command]
async fn install_presentmon_binary(app: AppHandle) -> Result<PresentMonStatus, String> {
    let runtime_home = victory_home_dir();
    download_presentmon_binary(&runtime_home)
        .await
        .map_err(|e| format!("{e:#}"))?;
    let res_dir = app.path().resource_dir().ok();
    Ok(probe_presentmon_status(&runtime_home, res_dir.as_deref()))
}

#[tauri::command]
async fn grant_presentmon_etw_permission() -> Result<String, String> {
    tokio::task::spawn_blocking(grant_perf_log_users_via_uac)
        .await
        .map_err(|e| format!("Permission helper task error: {e}"))?
        .map_err(|e| format!("{e:#}"))
}

#[cfg(windows)]
fn force_windows_foreground(hwnd: isize) {
    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> isize;
        fn GetWindowThreadProcessId(hwnd: isize, lpdw_process_id: *mut u32) -> u32;
        fn AttachThreadInput(id_attach: u32, id_attach_to: u32, f_attach: i32) -> i32;
        fn BringWindowToTop(hwnd: isize) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    if hwnd == 0 {
        return;
    }
    unsafe {
        let fg = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if fg != 0 {
            GetWindowThreadProcessId(fg, std::ptr::null_mut())
        } else {
            0
        };
        let attached =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, 0);
        }
    }
}

fn bring_window_to_foreground(win: &WebviewWindow) {
    let _ = win.unminimize();
    let _ = win.show();
    raise_window(win);
}

fn raise_window(win: &WebviewWindow) {
    let _ = win.set_always_on_top(true);
    let _ = win.set_focus();

    #[cfg(windows)]
    if let Ok(hwnd) = win.hwnd() {
        force_windows_foreground(hwnd.0 as isize);
    }

    let win_reset = win.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(140));
        let _ = win_reset.set_always_on_top(false);
    });
}

fn show_main_window(win: &WebviewWindow) {
    let startup = win.state::<window_state::StartupWindowState>();
    if !startup.begin_show() {
        return;
    }

    let main_window = win.clone();
    if let Err(err) = win.run_on_main_thread(move || {
        let startup = main_window.state::<window_state::StartupWindowState>();
        match startup.restore(&main_window) {
            Ok(Some(true)) => {}
            Ok(Some(false)) => raise_window(&main_window),
            Ok(None) => {
                // First run (no saved window-state.json yet): show then maximize cleanly on every
                // monitor while preserving the 1280x820 un-maximized restore bounds. If the user
                // later un-maximizes/resizes/moves, window-state.json restores that exact layout.
                let _ = main_window.show();
                let _ = main_window.maximize();
                raise_window(&main_window);
                let _ = startup.save_visible_webview_window(&main_window);
            }
            Err(err) => {
                eprintln!("Failed to restore window settings: {err:#}");
                let _ = main_window.show();
                let _ = main_window.maximize();
                raise_window(&main_window);
            }
        }
    }) {
        eprintln!("Failed to show main window: {err}");
    }
}

#[tauri::command]
async fn finish_startup_updater(app: AppHandle) -> Result<(), String> {
    if let Some(main_win) = app.get_webview_window("main") {
        show_main_window(&main_win);
    }
    if let Some(updater_win) = app.get_webview_window("updater") {
        let _ = updater_win.close();
    }
    Ok(())
}

#[tauri::command]
async fn dismiss_startup_updater(app: AppHandle) -> Result<(), String> {
    app.exit(0);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Seamless v0.1.x -> v0.2.0 migration:
    // 1. If launched from legacy `%LOCALAPPDATA%\MiniVI Launcher\minivi-launcher.exe` after v0.2.0
    //    NSIS installed `%LOCALAPPDATA%\MiniXS Launcher\minivi-launcher.exe`, trampoline immediately
    //    into the new install and exit so the legacy folder can be uninstalled cleanly.
    if try_trampoline_from_legacy_install() {
        return;
    }
    // 2. If running from `%LOCALAPPDATA%\MiniXS Launcher` and a legacy `MiniVI Launcher\uninstall.exe`
    //    is still present, silently uninstall the old folder/shortcut in the background.
    spawn_legacy_install_cleanup_if_present();

    let hardware = detect_hardware();
    let mut cfg = load_config_from(&config_file_path());
    let mut dirty = false;
    cleanup_stale_update_dirs(&crate::config::launcher_data_dir().join("updates"));
    if reconcile_installed_builds(&mut cfg, &managed_builds_dir()) {
        dirty = true;
    }
    let recommendation = recommend_settings_for_version(&hardware, active_build_is_v2(&cfg));
    if !cfg.auto_settings_applied {
        cfg.launch_settings = recommendation.settings.clone();
        cfg.auto_settings_applied = true;
        if let Some(default_p) = cfg.profiles.iter_mut().find(|p| p.id == "default") {
            default_p.settings = recommendation.settings.clone();
        }
        dirty = true;
    }
    if ensure_builtin_profiles(&mut cfg, safe_8gb_16gb_profile(&hardware)) {
        dirty = true;
    }
    if ensure_builtin_profiles(&mut cfg, portwatch_lab_profile(&hardware)) {
        dirty = true;
    }
    if ensure_builtin_profiles(&mut cfg, portwatch_lab_rt_profile(&hardware)) {
        dirty = true;
    }
    let prefer_hw_rt = hardware.gpu.supports_dxr11
        && cfg
            .active_build()
            .is_some_and(|b| version_supports_hw_rt(&b.version));
    if migrate_config_rt_modes(&mut cfg, prefer_hw_rt) {
        dirty = true;
    }
    let startup_active_ver = cfg.active_build().map(|b| b.version.clone());
    if reconcile_builtin_profiles_for_version(
        &mut cfg,
        hardware.gpu.vram_tier == VramTier::Low8Gb,
        startup_active_ver.as_deref(),
    ) {
        dirty = true;
    }
    if !cfg.presentmon_auto_default_applied {
        for p in &mut cfg.profiles {
            if is_portwatch_lab_profile(&p.id) {
                p.settings.auto_capture_presentmon = true;
            }
        }
        if is_portwatch_lab_profile(&cfg.active_profile_id) {
            cfg.launch_settings.auto_capture_presentmon = true;
        }
        cfg.presentmon_auto_default_applied = true;
        dirty = true;
    }
    if ensure_telemetry_install_id(&mut cfg) {
        dirty = true;
    }
    if dirty {
        let _ = save_config_to(&config_file_path(), &cfg);
    }

    let startup_cfg = cfg.clone();
    let startup_hw = hardware.clone();

    let mut initial_runner = RunnerState::default();
    let reattached_session = reconcile_and_reattach_on_startup(&mut initial_runner, &hardware);

    let state = AppState {
        hardware,
        recommendation,
        config: Mutex::new(cfg),
        runner: Arc::new(Mutex::new(initial_runner)),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .manage(window_state::StartupWindowState::load())
        .on_window_event(|window, event| {
            if window.label() == "main" {
                let startup = window.state::<window_state::StartupWindowState>();
                match event {
                    tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Moved(_) => {
                        if let Err(err) = startup.track_state(window) {
                            eprintln!("Failed to track window state: {err:#}");
                        }
                    }
                    tauri::WindowEvent::CloseRequested { .. } => {
                        if let Err(err) = startup.save_visible_window(window) {
                            eprintln!("Failed to save window settings: {err:#}");
                        }
                    }
                    _ => {}
                }
            }
        })
        .setup(move |app| {
            let has_reattached = reattached_session.is_some();
            if let Some(rec) = reattached_session {
                let app_handle = app.handle().clone();
                let runner = app.state::<AppState>().runner.clone();
                spawn_reattached_session_watcher(app_handle, runner, rec);
            }

            let relaunched_after_update = std::env::args().any(|a| a == "--updated");
            let show_startup_updater =
                startup_cfg.auto_update_launcher && !relaunched_after_update && !has_reattached;

            if show_startup_updater {
                let updater_res = WebviewWindowBuilder::new(
                    app,
                    "updater",
                    WebviewUrl::App("index.html?window=updater".into()),
                )
                .title("MiniVI Launcher Updater")
                .inner_size(340.0, 380.0)
                .resizable(false)
                .decorations(false)
                .center()
                .visible(true)
                .build();

                match updater_res {
                    Ok(updater_win) => {
                        bring_window_to_foreground(&updater_win);
                        // Safety fallback: if the updater webview ever stalls without starting
                        // an update, reveal the main window so startup can never hang hidden.
                        let fallback_handle = app.handle().clone();
                        tauri::async_runtime::spawn(async move {
                            tokio::time::sleep(std::time::Duration::from_secs(12)).await;
                            if !is_self_update_in_progress() {
                                if let Some(main_win) = fallback_handle.get_webview_window("main") {
                                    if !main_win.is_visible().unwrap_or(false) {
                                        show_main_window(&main_win);
                                    }
                                }
                                if let Some(u) = fallback_handle.get_webview_window("updater") {
                                    let _ = u.close();
                                }
                            }
                        });
                    }
                    Err(_) => {
                        if let Some(main_win) = app.get_webview_window("main") {
                            show_main_window(&main_win);
                        }
                    }
                }
            } else if let Some(main_win) = app.get_webview_window("main") {
                show_main_window(&main_win);
                if relaunched_after_update {
                    // Second gentle foreground pulse once WebView2 completes initial paint so
                    // Windows reliably raises the relaunched launcher above other windows.
                    let main_retry = main_win.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(380));
                        match main_retry.is_minimized() {
                            Ok(false) => raise_window(&main_retry),
                            Ok(true) => {}
                            Err(err) => eprintln!("Failed to check window state: {err}"),
                        }
                    });
                }
            }

            // Fire-and-forget app_open presence/telemetry ping followed by the heartbeat loop
            // (only sends when opted in). Respects optional server-side `next_heartbeat_secs`
            // (clamped 60..=600s, defaulting to 270s inside the Worker's 360s ONLINE_WINDOW_SECS)
            // and piggybacks the live `online` count from POST /ping with zero extra GET /online calls.
            let startup_hw_hb = startup_hw.clone();
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let initial_resp = send_telemetry_ping_full(
                    &startup_cfg,
                    &startup_hw,
                    env!("CARGO_PKG_VERSION"),
                    TelemetryEventKind::AppOpen,
                )
                .await;
                if let Some(count) = initial_resp.as_ref().and_then(|r| r.online) {
                    let _ = handle.emit("online-count-updated", count);
                }
                let mut next_sleep_secs =
                    resolve_next_heartbeat_secs(initial_resp.and_then(|r| r.next_heartbeat_secs));
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(next_sleep_secs)).await;
                    let cfg_snapshot = handle.state::<AppState>().config.lock().await.clone();
                    let resp = send_telemetry_ping_full(
                        &cfg_snapshot,
                        &startup_hw_hb,
                        env!("CARGO_PKG_VERSION"),
                        TelemetryEventKind::Heartbeat,
                    )
                    .await;
                    if let Some(count) = resp.as_ref().and_then(|r| r.online) {
                        let _ = handle.emit("online-count-updated", count);
                    }
                    next_sleep_secs =
                        resolve_next_heartbeat_secs(resp.and_then(|r| r.next_heartbeat_secs));
                }
            });

            // Low-frequency 5-minute (300s) GET /online fallback strictly for opted-out users
            // while the main window is visible and not minimized (opted-in users receive `online`
            // directly from their 240s POST /ping heartbeat).
            let online_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(std::time::Duration::from_secs(
                    ONLINE_POLL_INTERVAL_SECS,
                ));
                ticker.tick().await; // initial fetch is triggered immediately by the frontend
                loop {
                    ticker.tick().await;
                    let cfg_snapshot =
                        online_handle.state::<AppState>().config.lock().await.clone();
                    let (is_visible, is_minimized) = online_handle
                        .get_webview_window("main")
                        .map(|w| {
                            (
                                w.is_visible().unwrap_or(false),
                                w.is_minimized().unwrap_or(false),
                            )
                        })
                        .unwrap_or((false, true));
                    if !should_poll_standalone_online(&cfg_snapshot, is_visible, is_minimized) {
                        continue;
                    }
                    if let Some(count) =
                        fetch_online_count(&cfg_snapshot, env!("CARGO_PKG_VERSION")).await
                    {
                        let _ = online_handle.emit("online-count-updated", count);
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            dismiss_banner,
            reset_dismissed_banners,
            get_controls_ini,
            set_control_binding,
            apply_controls_layout,
            set_controls_scroll_scope_zoom,
            reset_controls_preset,
            open_controls_ini_folder,
            sync_f10_settings,
            list_save_folders,
            list_migratable_save_sources,
            list_save_backups,
            create_save_backup,
            restore_save_backup,
            import_save_folder,
            delete_save_backup,
            open_saves_folder,
            open_cache_folder,
            clear_cache_folder,
            clear_stale_shader_cache,
            diagnose_log,
            get_log_doctor_badge,
            set_share_pipeline_hashes,
            get_pipeline_sync_status,
            sync_pipeline_catalog_now,
            list_mods,
            open_mods_folder,
            toggle_mod,
            toggle_winmm_proxy,
            add_mod_file,
            remove_mod_file,
            set_all_mods_enabled,
            fetch_advisories,
            check_self_update,
            install_self_update,
            refresh_preflight,
            get_toolchain_status,
            set_title_dir,
            set_title_exe,
            set_linux_runner,
            list_linux_runners,
            save_launch_settings,
            select_profile,
            create_profile,
            update_profile,
            delete_profile,
            reset_to_recommended,
            auto_tune_for_pc,
            set_input_mode_preference,
            set_theme,
            set_auto_update_launcher,
            set_report_preferences,
            set_release_feed_url,
            open_external_url,
            set_custom_redactions,
            fetch_releases,
            install_release,
            fetch_source_commits,
            build_from_source,
            add_local_build,
            select_active_build,
            remove_build,
            launch_play,
            skip_first_run_warmup,
            run_helper,
            stop_process,
            clear_session_logs,
            list_logs,
            read_victory_log,
            analyze_current_logs,
            analyze_play_log_timeseries,
            get_report_preview,
            send_report,
            export_report_bundle,
            open_victory_logs_folder,
            list_session_screenshots,
            capture_screenshot,
            copy_screenshot_to_clipboard,
            open_screenshots_folder,
            get_telemetry_preview,
            save_telemetry_consent,
            set_telemetry_preferences,
            reset_telemetry_install_id,
            set_perf_log_share_mode,
            share_performance_log,
            list_uploaded_perf_logs,
            dismiss_cold_launch_notice,
            verify_tester_key,
            clear_tester_key,
            set_tester_show_name_default,
            set_hide_prerelease_warning,
            update_tester_name,
            submit_tester_application,
            claim_tester_key,
            fetch_public_qa_feed,
            list_feedback_log_choices,
            submit_tester_feedback,
            fetch_my_tester_reports,
            start_presentmon_capture_cmd,
            stop_presentmon_capture_cmd,
            get_online_count,
            mark_whats_new_seen,
            list_lab_runs,
            refresh_lab_run,
            attach_presentmon_csv,
            reveal_presentmon_csv,
            delete_lab_run,
            get_lab_run_markdown,
            get_presentmon_status,
            install_presentmon_binary,
            grant_presentmon_etw_permission,
            finish_startup_updater,
            dismiss_startup_updater,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MiniVI Launcher");
}
