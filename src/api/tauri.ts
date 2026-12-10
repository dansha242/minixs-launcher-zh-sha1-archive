import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";

import type {
  AddModResult,
  BootstrapState,
  BuildToolchainStatus,
  ClearCacheResult,
  ConfigAndPreflight,
  ControlsIniState,
  DoctorBadge,
  DoctorReport,
  F10SettingsSyncedPayload,
  FeedbackLogChoice,
  LabRunReadyEvent,
  LabRunRecord,
  LauncherAdvisories,
  LauncherConfig,
  InstalledRunner,
  LinuxRunnerConfig,
  LauncherUpdateInfo,
  LauncherUpdateProgress,
  LaunchSettings,
  LogAnalysis,
  LogFileSummary,
  LogReadResult,
  MiniViReleaseInfo,
  ModsState,
  PerfLogPromptCandidate,
  PipelineSyncResult,
  PipelineSyncStatus,
  PlayLogTimeSeries,
  PreflightReport,
  PreloadProgressPayload,
  PresentMonRecordingState,
  PresentMonStatus,
  PresentMonStatusEvent,
  ProcessLogLine,
  ProcessStatusPayload,
  PublicQaFeedResult,
  ReportBundleResult,
  ReportPreview,
  SaveBackupInfo,
  SaveFolderInfo,
  SaveMigrationSource,
  ScreenshotInfo,
  SendReportResult,
  SharePerfLogRequest,
  SharePerfLogResult,
  SourceBuildProgress,
  SourceCommitInfo,
  StaleCacheCleanResult,
  TelemetryPreview,
  TesterApplicationInput,
  TesterApplicationResult,
  TesterClaimCommandResult,
  TesterFeedbackInput,
  TesterFeedbackSubmitResult,
  TesterMyReportsResult,
  TesterVerifyCommandResult,
} from "../types/launcher";

export const api = {
  getBootstrapState: () => invoke<BootstrapState>("get_bootstrap_state"),
  listSaveFolders: () => invoke<SaveFolderInfo[]>("list_save_folders"),
  listMigratableSaveSources: () =>
    invoke<SaveMigrationSource[]>("list_migratable_save_sources"),
  listSaveBackups: () => invoke<SaveBackupInfo[]>("list_save_backups"),
  createSaveBackup: (label?: string | null) =>
    invoke<SaveBackupInfo>("create_save_backup", { label: label ?? null }),
  restoreSaveBackup: (backupId: string) =>
    invoke<SaveBackupInfo[]>("restore_save_backup", { backupId }),
  importSaveFolder: (sourceDir: string) =>
    invoke<number>("import_save_folder", { sourceDir }),
  deleteSaveBackup: (backupId: string) =>
    invoke<SaveBackupInfo[]>("delete_save_backup", { backupId }),
  openSavesFolder: () => invoke<void>("open_saves_folder"),
  openCacheFolder: (legacy = false) => invoke<string>("open_cache_folder", { legacy }),
  clearCacheFolder: (legacy = false) =>
    invoke<ClearCacheResult>("clear_cache_folder", { legacy }),
  clearStaleShaderCache: () =>
    invoke<StaleCacheCleanResult>("clear_stale_shader_cache"),
  diagnoseLog: (logPath: string, force = false) =>
    invoke<DoctorReport>("diagnose_log", { logPath, force }),
  getLogDoctorBadge: (logPath: string) =>
    invoke<DoctorBadge | null>("get_log_doctor_badge", { logPath }),
  setSharePipelineHashes: (enabled: boolean) =>
    invoke<LauncherConfig>("set_share_pipeline_hashes", { enabled }),
  getPipelineSyncStatus: () =>
    invoke<PipelineSyncStatus>("get_pipeline_sync_status"),
  syncPipelineCatalogNow: () =>
    invoke<PipelineSyncResult>("sync_pipeline_catalog_now"),
  listMods: () => invoke<ModsState>("list_mods"),
  openModsFolder: () => invoke<string>("open_mods_folder"),
  toggleMod: (path: string, enabled: boolean) =>
    invoke<ModsState>("toggle_mod", { path, enabled }),
  toggleWinmmProxy: (enabled: boolean) =>
    invoke<ModsState>("toggle_winmm_proxy", { enabled }),
  addModFile: (sourcePath: string, overwrite = false) =>
    invoke<AddModResult>("add_mod_file", { sourcePath, overwrite }),
  removeModFile: (path: string) =>
    invoke<ModsState>("remove_mod_file", { path }),
  setAllModsEnabled: (enabled: boolean) =>
    invoke<ModsState>("set_all_mods_enabled", { enabled }),
  fetchAdvisories: (force = false) =>
    invoke<LauncherAdvisories>("fetch_advisories", { force }),
  checkSelfUpdate: (force = false) =>
    invoke<LauncherUpdateInfo | null>("check_self_update", { force }),
  installSelfUpdate: (update: LauncherUpdateInfo) =>
    invoke<void>("install_self_update", { update }),
  finishStartupUpdater: () => invoke<void>("finish_startup_updater"),
  dismissStartupUpdater: () => invoke<void>("dismiss_startup_updater"),
  refreshPreflight: () => invoke<PreflightReport>("refresh_preflight"),
  getToolchainStatus: () => invoke<BuildToolchainStatus>("get_toolchain_status"),
  setTitleDir: (dir: string) => invoke<ConfigAndPreflight>("set_title_dir", { dir }),
  listLinuxRunners: () => invoke<InstalledRunner[]>("list_linux_runners"),
  setLinuxRunner: (linuxRunner: LinuxRunnerConfig) =>
    invoke<ConfigAndPreflight>("set_linux_runner", { linuxRunner }),
  setTitleExe: (exePath: string) => invoke<ConfigAndPreflight>("set_title_exe", { exePath }),
  saveLaunchSettings: (settings: LaunchSettings) =>
    invoke<LauncherConfig>("save_launch_settings", { settings }),
  selectProfile: (profileId: string) =>
    invoke<LauncherConfig>("select_profile", { profileId }),
  createProfile: (name: string, description: string) =>
    invoke<LauncherConfig>("create_profile", { name, description }),
  updateProfile: (profileId: string, name?: string | null) =>
    invoke<LauncherConfig>("update_profile", { profileId, name: name ?? null }),
  deleteProfile: (profileId: string) =>
    invoke<LauncherConfig>("delete_profile", { profileId }),
  resetToRecommended: () => invoke<LauncherConfig>("reset_to_recommended"),
  autoTuneForPc: () => invoke<LauncherConfig>("auto_tune_for_pc"),
  setInputModePreference: (mouseKeyboard: boolean) =>
    invoke<LauncherConfig>("set_input_mode_preference", { mouseKeyboard }),
  setTheme: (theme: "dark" | "light") => invoke<LauncherConfig>("set_theme", { theme }),
  setAutoUpdateLauncher: (enabled: boolean) =>
    invoke<LauncherConfig>("set_auto_update_launcher", { enabled }),
  setReportPreferences: (autoSendReports: boolean, reportEndpointUrl: string | null) =>
    invoke<LauncherConfig>("set_report_preferences", {
      autoSendReports,
      reportEndpointUrl,
    }),
  setReleaseFeedUrl: (url: string | null) =>
    invoke<LauncherConfig>("set_release_feed_url", { url }),
  setCustomRedactions: (terms: string[]) =>
    invoke<LauncherConfig>("set_custom_redactions", { terms }),

  fetchReleases: (force = false) => invoke<MiniViReleaseInfo[]>("fetch_releases", { force }),
  installRelease: (release: MiniViReleaseInfo) =>
    invoke<ConfigAndPreflight>("install_release", { release }),
  fetchSourceCommits: (force = false) =>
    invoke<SourceCommitInfo[]>("fetch_source_commits", { force }),
  buildFromSource: (profile: "release" | "diag") =>
    invoke<ConfigAndPreflight>("build_from_source", { profile }),
  addLocalBuild: (exePath: string, label?: string) =>
    invoke<ConfigAndPreflight>("add_local_build", { exePath, label: label ?? null }),
  selectActiveBuild: (buildId: string) =>
    invoke<ConfigAndPreflight>("select_active_build", { buildId }),
  removeBuild: (buildId: string) =>
    invoke<ConfigAndPreflight>("remove_build", { buildId }),

  launchPlay: () => invoke<void>("launch_play"),
  skipFirstRunWarmup: () => invoke<void>("skip_first_run_warmup"),
  runHelper: (action: string) => invoke<void>("run_helper", { action }),
  stopProcess: () => invoke<void>("stop_process"),
  clearSessionLogs: () => invoke<void>("clear_session_logs"),

  listLogs: () => invoke<LogFileSummary[]>("list_logs"),
  readVictoryLog: (path: string) => invoke<LogReadResult>("read_victory_log", { path }),
  analyzeCurrentLogs: (logText: string) =>
    invoke<LogAnalysis>("analyze_current_logs", { logText }),
  analyzePlayLogTimeseries: (path: string) =>
    invoke<PlayLogTimeSeries>("analyze_play_log_timeseries", { path }),

  getReportPreview: () => invoke<ReportPreview>("get_report_preview"),
  sendReport: (trigger?: string) =>
    invoke<SendReportResult>("send_report", { trigger: trigger ?? "manual" }),
  exportReportBundle: () => invoke<ReportBundleResult>("export_report_bundle"),
  openVictoryLogsFolder: () => invoke<void>("open_victory_logs_folder"),
  listSessionScreenshots: () => invoke<ScreenshotInfo[]>("list_session_screenshots"),
  captureScreenshot: () => invoke<ScreenshotInfo>("capture_screenshot"),
  copyScreenshotToClipboard: (path: string) =>
    invoke<void>("copy_screenshot_to_clipboard", { path }),
  openScreenshotsFolder: () => invoke<void>("open_screenshots_folder"),

  getTelemetryPreview: () => invoke<TelemetryPreview>("get_telemetry_preview"),
  saveTelemetryConsent: (presenceOptIn: boolean, telemetryOptIn: boolean) =>
    invoke<LauncherConfig>("save_telemetry_consent", {
      presenceOptIn,
      telemetryOptIn,
    }),
  setTelemetryPreferences: (
    presenceOptIn: boolean,
    telemetryOptIn: boolean,
    telemetryEndpointUrl: string | null
  ) =>
    invoke<LauncherConfig>("set_telemetry_preferences", {
      presenceOptIn,
      telemetryOptIn,
      telemetryEndpointUrl,
    }),
  resetTelemetryInstallId: () => invoke<LauncherConfig>("reset_telemetry_install_id"),
  setPerfLogShareMode: (mode: "ask" | "always" | "never") =>
    invoke<LauncherConfig>("set_perf_log_share_mode", { mode }),
  sharePerformanceLog: (req: SharePerfLogRequest) =>
    invoke<SharePerfLogResult>("share_performance_log", { req }),
  listUploadedPerfLogs: () => invoke<string[]>("list_uploaded_perf_logs"),
  dismissColdLaunchNotice: (version: string) =>
    invoke<LauncherConfig>("dismiss_cold_launch_notice", { version }),

  listLabRuns: () => invoke<LabRunRecord[]>("list_lab_runs"),
  refreshLabRun: (runId: string) => invoke<LabRunRecord>("refresh_lab_run", { runId }),
  attachPresentmonCsv: (runId: string, csvPath: string) =>
    invoke<LabRunRecord>("attach_presentmon_csv", { runId, csvPath }),
  revealPresentmonCsv: (csvPath: string | null) =>
    invoke<void>("reveal_presentmon_csv", { csvPath }),
  deleteLabRun: (runId: string) => invoke<LabRunRecord[]>("delete_lab_run", { runId }),
  getLabRunMarkdown: (runId: string) => invoke<string>("get_lab_run_markdown", { runId }),

  getPresentmonStatus: () => invoke<PresentMonStatus>("get_presentmon_status"),
  installPresentmonBinary: () => invoke<PresentMonStatus>("install_presentmon_binary"),
  grantPresentmonEtwPermission: () => invoke<string>("grant_presentmon_etw_permission"),

  pickPresentmonCsv: async (): Promise<string | null> => {
    const selected = await openDialog({
      directory: false,
      multiple: false,
      title: "Select PresentMon (.csv) or CapFrameX (.json) capture",
      filters: [
        { name: "PresentMon CSV / CapFrameX JSON", extensions: ["csv", "json"] },
        { name: "PresentMon CSV", extensions: ["csv"] },
        { name: "CapFrameX JSON", extensions: ["json"] },
      ],
    });
    return typeof selected === "string" ? selected : null;
  },

  pickFolder: async (title: string): Promise<string | null> => {
    const selected = await openDialog({ directory: true, multiple: false, title });
    return typeof selected === "string" ? selected : null;
  },

  pickBuildExe: async (): Promise<string | null> => {
    const selected = await openDialog({
      directory: false,
      multiple: false,
      title: "Select local MiniXS.exe or MiniVI.exe (or legacy victory.exe)",
      filters: [{ name: "Executable or Script", extensions: ["exe", "bat", "cmd"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  pickTitleExe: async (): Promise<string | null> => {
    const selected = await openDialog({
      directory: false,
      multiple: false,
      title: "Select your Xbox/GDK game .exe (NOT MiniXS.exe or MiniVI.exe)",
      filters: [{ name: "Windows Executable", extensions: ["exe"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  pickLogFile: async (): Promise<string | null> => {
    const selected = await openDialog({
      directory: false,
      multiple: false,
      title: "Select a MiniXS diagnostic log file (.log or .txt)",
      filters: [{ name: "Log Files", extensions: ["log", "txt"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  pickModFile: async (): Promise<string | null> => {
    const selected = await openDialog({
      directory: false,
      multiple: false,
      title: "Select a MiniXS mod file (.dll or .asi)",
      filters: [{ name: "MiniXS Mods (.dll, .asi)", extensions: ["dll", "asi"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  openExternalUrl: (url: string) => invoke<void>("open_external_url", { url }),

  getOnlineCount: () => invoke<number | null>("get_online_count"),
  markWhatsNewSeen: (launcherVersion: string | null, miniviTag: string | null) =>
    invoke<LauncherConfig>("mark_whats_new_seen", { launcherVersion, miniviTag }),

  verifyTesterKey: (key: string) =>
    invoke<TesterVerifyCommandResult>("verify_tester_key", { key }),
  clearTesterKey: () => invoke<LauncherConfig>("clear_tester_key"),
  setTesterShowNameDefault: (showName: boolean) =>
    invoke<LauncherConfig>("set_tester_show_name_default", { showName }),
  setHidePrereleaseWarning: (hide: boolean) =>
    invoke<LauncherConfig>("set_hide_prerelease_warning", { hide }),
  updateTesterName: (name: string) =>
    invoke<LauncherConfig>("update_tester_name", { name }),
  submitTesterApplication: (input: TesterApplicationInput) =>
    invoke<TesterApplicationResult>("submit_tester_application", { input }),
  claimTesterKey: () => invoke<TesterClaimCommandResult>("claim_tester_key"),
  fetchPublicQaFeed: () => invoke<PublicQaFeedResult>("fetch_public_qa_feed"),
  listFeedbackLogChoices: () => invoke<FeedbackLogChoice[]>("list_feedback_log_choices"),
  submitTesterFeedback: (input: TesterFeedbackInput) =>
    invoke<TesterFeedbackSubmitResult>("submit_tester_feedback", { input }),
  fetchMyTesterReports: () => invoke<TesterMyReportsResult>("fetch_my_tester_reports"),

  startPresentmonCapture: () =>
    invoke<PresentMonRecordingState>("start_presentmon_capture_cmd"),
  stopPresentmonCapture: () =>
    invoke<PresentMonRecordingState>("stop_presentmon_capture_cmd"),

  dismissBanner: (bannerId: string) =>
    invoke<LauncherConfig>("dismiss_banner", { bannerId }),
  resetDismissedBanners: () => invoke<LauncherConfig>("reset_dismissed_banners"),
  getControlsIni: () => invoke<ControlsIniState>("get_controls_ini"),
  setControlBinding: (key: string, value: string) =>
    invoke<ControlsIniState>("set_control_binding", { key, value }),
  applyControlsLayout: (layout: string) =>
    invoke<ControlsIniState>("apply_controls_layout", { layout }),
  setControlsScrollScopeZoom: (enabled: boolean) =>
    invoke<ControlsIniState>("set_controls_scroll_scope_zoom", { enabled }),
  resetControlsPreset: (preset: string, layout: string) =>
    invoke<ControlsIniState>("reset_controls_preset", { preset, layout }),
  openControlsIniFolder: () => invoke<void>("open_controls_ini_folder"),

  syncF10Settings: () => invoke<F10SettingsSyncedPayload | null>("sync_f10_settings"),

  onProcessLog: (cb: (line: ProcessLogLine) => void): Promise<UnlistenFn> =>
    listen<ProcessLogLine>("process-log", (e) => cb(e.payload)),

  onProcessStatus: (cb: (status: ProcessStatusPayload) => void): Promise<UnlistenFn> =>
    listen<ProcessStatusPayload>("process-status", (e) => cb(e.payload)),

  onSourceBuildProgress: (cb: (ev: SourceBuildProgress) => void): Promise<UnlistenFn> =>
    listen<SourceBuildProgress>("source-build-progress", (e) => cb(e.payload)),

  onLauncherUpdateProgress: (cb: (ev: LauncherUpdateProgress) => void): Promise<UnlistenFn> =>
    listen<LauncherUpdateProgress>("launcher-update-progress", (e) => cb(e.payload)),

  onPreloadProgress: (cb: (ev: PreloadProgressPayload | null) => void): Promise<UnlistenFn> =>
    listen<PreloadProgressPayload | null>("preload-progress", (e) => cb(e.payload)),

  onScreenshotCaptured: (cb: (shot: ScreenshotInfo) => void): Promise<UnlistenFn> =>
    listen<ScreenshotInfo>("screenshot-captured", (e) => cb(e.payload)),

  onLabRunsUpdated: (cb: () => void): Promise<UnlistenFn> =>
    listen<void>("lab-runs-updated", () => cb()),

  onPresentmonStatus: (cb: (ev: PresentMonStatusEvent) => void): Promise<UnlistenFn> =>
    listen<PresentMonStatusEvent>("presentmon-status", (e) => cb(e.payload)),

  onLabRunReady: (cb: (ev: LabRunReadyEvent) => void): Promise<UnlistenFn> =>
    listen<LabRunReadyEvent>("lab-run-ready", (e) => cb(e.payload)),

  onOnlineCountUpdated: (cb: (count: number) => void): Promise<UnlistenFn> =>
    listen<number>("online-count-updated", (e) => cb(e.payload)),

  onPerfLogPrompt: (cb: (candidate: PerfLogPromptCandidate) => void): Promise<UnlistenFn> =>
    listen<PerfLogPromptCandidate>("perf-log-prompt", (e) => cb(e.payload)),

  onPerfLogShared: (cb: (res: SharePerfLogResult) => void): Promise<UnlistenFn> =>
    listen<SharePerfLogResult>("perf-log-shared", (e) => cb(e.payload)),

  onPerfLogShareError: (cb: (message: string) => void): Promise<UnlistenFn> =>
    listen<string>("perf-log-share-error", (e) => cb(e.payload)),

  onDoctorReportReady: (cb: (report: DoctorReport) => void): Promise<UnlistenFn> =>
    listen<DoctorReport>("doctor-report-ready", (e) => cb(e.payload)),

  onF10SettingsSynced: (cb: (payload: F10SettingsSyncedPayload) => void): Promise<UnlistenFn> =>
    listen<F10SettingsSyncedPayload>("f10-settings-synced", (e) => cb(e.payload)),
};
