export type GpuVendor = "nvidia" | "amd" | "intel" | "unknown";
export type VramTier = "low8_gb" | "mid10_to12_gb" | "high16_gb_plus";

export interface GpuAdapterInfo {
  name: string;
  vendor: GpuVendor;
  vendor_id: number;
  device_id: number;
  vram_mb: number;
  vram_gb_label: string;
  shared_memory_mb: number;
  vram_tier: VramTier;
  supports_dlss: boolean;
  supports_dlss_fg: boolean;
  older_rtx: boolean;
  supports_dxr11: boolean;
  supports_mesh_shaders?: boolean;
}

export interface HardwareInfo {
  gpu: GpuAdapterInfo;
  all_gpus: GpuAdapterInfo[];
  system_ram_mb: number;
  system_ram_gb_label: string;
  os_name: string;
  os_build: number;
  is_windows_10: boolean;
  cpu_logical_cores: number;
  cpu_name: string;
  gpu_driver: string | null;
}

export interface EnvOverride {
  key: string;
  value: string;
  enabled: boolean;
}

export interface LaunchSettings {
  console_profile: "series-s" | "series-x" | string;
  resolution: "1440" | "1080to1440" | "4k" | string;
  series_s_res: "1080" | "900" | "720" | "626" | "540" | string;
  upscaler: "dlss" | "fsr" | "off" | string;
  dlss_mode:
    | "dlaa"
    | "ultra-quality"
    | "quality"
    | "balanced"
    | "performance"
    | "ultra-performance"
    | "off"
    | string;
  frame_gen: "off" | "auto" | "2x" | "3x" | "4x" | string;
  frame_gen_type: "auto" | "dlss" | "fsr" | "xess" | string;
  dlss_fg_backend?: "auto" | "ngx" | "streamline" | string;
  fsr_version?: "auto" | "3.1" | "4.0" | string;
  fsr_fg_version?: "auto" | "3.1" | "4.0" | string;
  reflex_sleep?: boolean;
  mfg_unlocker?: boolean;
  frame_gen_ready: boolean;
  ray_tracing: boolean;
  ray_tracing_mode?: "off" | "sw" | "hw" | string;
  fullscreen: boolean;
  hdr?: boolean;
  stats_overlay: boolean;
  overlay_mode?: "off" | "full" | "mini" | string;
  overlay_corner?: "tl" | "tr" | "bl" | "br" | string;
  gamepad_hide_cursor?: boolean;
  weather_fix?: boolean;
  fps_limit: number;
  preload_before_launch: boolean;
  auto_preload_first_run: boolean;
  preload_threads?: "auto" | "low" | "medium" | "high" | "max" | string;
  stream_budget_mb?: number | null;
  auto_capture_presentmon: boolean;
  dred_mode: "off" | "light" | "full" | string;
  log_level: "info" | "debug" | "trace" | string;
  gpu_adapter: string | null;
  skip_intro: boolean;
  mouse_keyboard: boolean;
  keyboard_driving?: boolean;
  keyboard_layout?: "auto" | "qwerty" | "azerty" | "qwertz" | string;
  scroll_scope_zoom?: boolean | null;
  fov_third_on_foot?: number | null;
  fov_third_vehicle?: number | null;
  fov_first_on_foot?: number | null;
  fov_first_vehicle?: number | null;
  cache_dir: string | null;
  data_dir: string | null;
  env_prefix: "auto" | "VICTORY_" | "MINIVI_" | string;
  extra_vars: EnvOverride[];
}

export interface SaveFolderInfo {
  label: string;
  name: string;
  path: string;
  exists: boolean;
  modified_epoch_secs: number;
  file_count: number;
  is_default: boolean;
}

export interface SaveBackupInfo {
  id: string;
  label: string;
  path: string;
  created_epoch_secs: number;
  file_count: number;
  total_bytes: number;
}

export interface SaveMigrationSource {
  kind: "larpcity" | "legacy_v1" | string;
  label: string;
  path: string;
  file_count: number;
}

export interface ModEntry {
  id: string;
  file_name: string;
  display_name: string;
  ext: "dll" | "asi" | string;
  enabled: boolean;
  path: string;
  size_bytes: number;
  source: "global" | "build" | "parent" | string;
}

export interface ModsState {
  active_mods_dir: string;
  build_mods_dir: string | null;
  mods: ModEntry[];
  winmm_proxy_path: string | null;
  winmm_proxy_disabled_path: string | null;
}

export interface AddModResult {
  status: "copied" | "exists" | string;
  file_name: string;
  target_path: string;
  state: ModsState;
}

export interface LaunchProfile {
  id: string;
  name: string;
  description: string;
  settings: LaunchSettings;
}

export interface HardwareRecommendation {
  settings: LaunchSettings;
  headline: string;
  notes: string[];
}

export interface InstalledBuild {
  id: string;
  name: string;
  version: string;
  exe_path: string;
  source: "source" | "local" | string;
  sha256: string;
  installed_at: string;
}

export type RunnerKind = "auto" | "wine" | "umu" | "proton" | "custom";

export interface InstalledRunner {
  label: string;
  kind: RunnerKind;
  command: string;
}

export interface LinuxRunnerConfig {
  kind: RunnerKind;
  command: string | null;
  prefix: string | null;
  env: [string, string][];
}

export interface LauncherConfig {
  linux_runner: LinuxRunnerConfig;
  title_dir: string | null;
  title_exe: string | null;
  active_build_id: string | null;
  builds: InstalledBuild[];
  launch_settings: LaunchSettings;
  active_profile_id: string;
  profiles: LaunchProfile[];
  auto_settings_applied: boolean;
  input_mode_chosen: boolean;
  theme: "dark" | "light" | string;
  auto_update_launcher: boolean;
  auto_send_reports: boolean;
  report_endpoint_url: string | null;
  release_feed_url: string | null;
  warmed_build_shas: string[];
  custom_redactions: string[];
  presence_opt_in: boolean | null;
  telemetry_opt_in: boolean | null;
  telemetry_consent_version: string | null;
  telemetry_install_id: string;
  telemetry_endpoint_url: string | null;
  last_seen_launcher_version: string | null;
  last_seen_minivi_tag: string | null;
  perf_log_share_mode: "ask" | "always" | "never" | string;
  last_warmed_minivi_version?: string | null;
  cold_launch_tracked_version?: string | null;
  cold_launch_count?: number;
  tester_key?: string | null;
  tester_name?: string | null;
  tester_show_name_default?: boolean;
  tester_application_id?: number | null;
  hide_prerelease_warning?: boolean;
  nv_shader_heap_applied_exe?: string | null;
  nv_shader_heap_applied_mb?: number | null;
  share_pipeline_hashes?: boolean | null;
  dismissed_banner_ids?: string[];
}

export type CheckStatus = "ok" | "warning" | "missing" | "corrupt" | "optional";

export interface PreflightItem {
  id: string;
  label: string;
  status: CheckStatus;
  summary: string;
  detail: string;
  helper_action: string | null;
}

export interface PreflightReport {
  ready_to_play: boolean;
  title_dir_valid: boolean;
  build_valid: boolean;
  victory_home_exists: boolean;
  is_v2_build?: boolean;
  xess_fg_installed?: boolean;
  xess_fg_expected_dir?: string | null;
  pc_host_upscaler_installed?: boolean;
  dlss_sdk_installed?: boolean;
  mfg_unlocker_installed?: boolean;
  items: PreflightItem[];
  mod_proxy_dlls: string[];
}

export type ProcessPhase =
  | "idle"
  | "preloading"
  | "running"
  | "helper_running"
  | "exited_ok"
  | "exited_with_error";

export interface ProcessStatusPayload {
  phase: ProcessPhase;
  task_label: string;
  exit_code: number | null;
  message: string;
}

export interface ProcessLogLine {
  timestamp: string;
  stream: "stdout" | "stderr" | "launcher" | string;
  text: string;
}

export interface PreloadProgressPayload {
  active: boolean;
  is_first_run_warmup: boolean;
  stage_index: number;
  stage_total: number;
  stage_label: string;
  stage_percent: number | null;
  overall_percent: number | null;
  completed: number | null;
  total: number | null;
  detail: string;
  elapsed_secs: number;
  eta_secs: number | null;
  started_at_ms?: number;
}

export interface DoctorReport {
  schema_version: number;
  generated_at: string;
  log_file: string;
  exit_code: number | null;
  build_version: string | null;
  primary_code: string;
  severity: "error" | "warning" | "info" | string;
  title: string;
  summary: string;
  likely_causes: string[];
  fix_steps: string[];
  quick_actions: string[];
  evidence_lines: string[];
  secondary_codes: string[];
}

export interface DoctorBadge {
  code: string;
  title: string;
  severity: "error" | "warning" | "info" | string;
}

export interface StaleCacheCleanResult {
  cache_dir: string;
  freed_bytes: number;
  freed_mb: number;
  removed_paths: string[];
  preserved_files: string[];
}

export interface LogFileSummary {
  name: string;
  path: string;
  size_bytes: number;
  modified_epoch_secs: number;
  doctor_code?: string | null;
  doctor_title?: string | null;
  doctor_severity?: "error" | "warning" | "info" | string | null;
}

export interface ScreenshotInfo {
  name: string;
  path: string;
  width: number;
  height: number;
  size_bytes: number;
  modified_epoch_secs: number;
  thumbnail_data_url: string | null;
}

export interface LogDiagnostic {
  id: string;
  severity: "error" | "warning" | "info";
  title: string;
  explanation: string;
  suggestion: string;
  sample_line: string;
}

export interface LogAnalysis {
  diagnostics: LogDiagnostic[];
  detected_fps_median: number | null;
  detected_fps_avg: number | null;
  detected_fps_min: number | null;
  detected_fps_max: number | null;
  fps_window_count: number;
  skipped_low_draw_windows: number;
  peak_vram_mb: number | null;
  vram_budget_mb: number | null;
  median_preparing_ms: number | null;
  median_gpu_ms: number | null;
  median_copyback_ms: number | null;
  error_count: number;
  warning_count: number;
}

export interface ReleaseAssetInfo {
  name: string;
  download_url: string;
  size_bytes: number;
  sha256_hint: string | null;
}

export interface MiniViReleaseInfo {
  tag_name: string;
  name: string;
  body: string;
  published_at: string;
  html_url: string;
  prerelease: boolean;
  warning: string | null;
  exe_asset: ReleaseAssetInfo | null;
  sha256_asset: ReleaseAssetInfo | null;
}

export interface SourceCommitInfo {
  sha: string;
  short_sha: string;
  message: string;
  author: string;
  date: string;
  html_url: string;
}

export interface LauncherUpdateInfo {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_url: string;
  notes: string;
  install_mode: "installed" | "portable" | string;
  setup_download_url: string | null;
  portable_download_url: string | null;
  checksums_url: string | null;
  asset_size_bytes: number | null;
  can_auto_update: boolean;
}

export interface LauncherUpdateProgress {
  stage: "downloading" | "verifying" | "installing" | "error" | string;
  percent: number;
  message: string;
}

export interface AdvisoryBanner {
  id?: string;
  severity: "info" | "warn" | "error" | string;
  title: string;
  message: string;
  placement?: "top" | "inline" | string;
  size?: "compact" | "normal" | "hero" | string;
  color?: "red" | "amber" | "blue" | "purple" | "emerald" | string;
  badge?: string;
  cta_label?: string;
  cta_url?: string;
  secondary_label?: string;
  secondary_tab?: NavTab | string;
}

export interface LauncherAdvisories {
  global_banner: AdvisoryBanner | null;
  recommended_minivi_tag: string | null;
  recalled_builds: Record<string, string>;
  recalled_shas: Record<string, string>;
  launcher_warnings: Record<string, string>;
}

export interface BuildToolchainStatus {
  git_available: boolean;
  git_version: string | null;
  cargo_available: boolean;
  cargo_version: string | null;
  linker_kind: "msvc" | "mingw" | "missing" | string;
  linker_detail: string;
  ready_to_build: boolean;
  source_cloned: boolean;
  local_head_sha: string | null;
  detected_binary_target: string;
}

export interface SourceBuildProgress {
  stage: string;
  percent: number;
  message: string;
}

export interface PipelineSyncStatus {
  catalog_used_count: number;
  catalog_quad_count: number;
  catalog_total_count: number;
  last_sync_at: number | null;
  last_upload_at: number | null;
  etag: string | null;
}

export interface PipelineSyncResult {
  outcome: "updated" | "not_modified" | "throttled" | "error" | string;
  added_used: number;
  added_quad: number;
  status: PipelineSyncStatus;
  message: string;
}

export interface ControlsIniState {
  path: string;
  exists: boolean;
  profile: "modern" | "classic" | "custom" | string;
  layout: "auto" | "qwerty" | "azerty" | "qwertz" | string;
  scroll_scope_zoom: boolean;
  bindings: Record<string, string>;
}

export interface F10SettingsSyncedPayload {
  settings: LaunchSettings;
  changed_keys: string[];
  active_profile_id: string;
}

export interface BootstrapState {
  hardware: HardwareInfo;
  recommendation: HardwareRecommendation;
  config: LauncherConfig;
  preflight: PreflightReport;
  toolchain: BuildToolchainStatus;
  process_status: ProcessStatusPayload;
  preload_progress: PreloadProgressPayload | null;
  presentmon_recording: PresentMonRecordingState;
  session_logs: ProcessLogLine[];
  victory_logs: LogFileSummary[];
  victory_home_path: string;
  default_cache_dir: string;
  legacy_cache_dir?: string | null;
  default_data_dir: string;
  save_folders: SaveFolderInfo[];
  migratable_save_sources?: SaveMigrationSource[];
  pipeline_sync_status?: PipelineSyncStatus;
  launcher_version: string;
  platform: "windows" | "linux" | string;
  initial_tab: NavTab | null;
  relaunched_after_update: boolean;
}

export interface ClearCacheResult {
  cleared_path: string;
  removed_entries: number;
  preflight: PreflightReport;
  legacy_cache_dir?: string | null;
}

export interface ConfigAndPreflight {
  config: LauncherConfig;
  preflight: PreflightReport;
}

export interface LogReadResult {
  content: string;
  analysis: LogAnalysis;
}

export interface PlayLogMetadata {
  file_name: string;
  minivi_version: string | null;
  console: string | null;
  build_kind: string | null;
  resolution: string | null;
  upscaler: string | null;
  rt_mode: string | null;
  fg_mode: string | null;
  stream_budget_mb: number | null;
  exit_status: "clean" | "crash" | "killed" | "unknown" | string;
  duration_secs: number | null;
  in_world_duration_secs: number | null;
  shader_compile_secs: number | null;
}

export interface PlayLogKpis {
  in_world_windows: number;
  total_windows: number;
  avg_fps: number | null;
  median_fps: number | null;
  p1_low_fps: number | null;
  p5_low_fps: number | null;
  min_fps: number | null;
  max_fps: number | null;
  median_prep_ms: number | null;
  median_gpu_ms: number | null;
  median_copyback_ms: number | null;
  avg_copies_mb_per_frame: number | null;
  peak_dedicated_vram_mb: number | null;
  min_dxgi_budget_mb: number | null;
  peak_shared_vram_mb: number | null;
  peak_ram_mb: number | null;
  peak_commit_mb: number | null;
  error_count: number;
  warning_count: number;
  dropped_draws_total: number;
}

export interface FpsTimePoint {
  t_secs: number;
  fps: number;
  frametime_ms: number;
  prep_ms: number | null;
  gpu_ms: number | null;
  copyback_ms: number | null;
  draws: number;
  in_world: boolean;
  compiling: boolean;
}

export interface MemTimePoint {
  t_secs: number;
  vram_used_mb: number | null;
  vram_budget_mb: number | null;
  shared_vram_mb: number | null;
  ram_mb: number | null;
  commit_mb: number | null;
}

export interface PlayLogTimeSeries {
  metadata: PlayLogMetadata;
  kpis: PlayLogKpis;
  fps_points: FpsTimePoint[];
  mem_points: MemTimePoint[];
}

export interface ReportPreview {
  markdown_summary: string;
  github_issue_url: string;
  sanitized_json_preview: string;
  report_endpoint: string | null;
  default_report_endpoint: string;
}

export interface SendReportResult {
  endpoint: string;
  status_code: number;
  message: string;
  report_url: string | null;
}

export interface ReportBundleResult {
  zip_path: string;
  included_files: string[];
  markdown_summary: string;
  github_issue_url: string;
}

export interface TelemetryPreview {
  needs_consent: boolean;
  endpoint_configured: boolean;
  effective_endpoint: string | null;
  presence_payload_json: string;
  telemetry_payload_json: string;
}

export interface LabHardwareMetrics {
  gpu: string;
  vram_gb: number;
  cpu: string;
  ram_gb: number;
  os: string;
  driver: string | null;
}

export interface LabSettingsSummary {
  minivi_version: string;
  console: string;
  resolution: string;
  upscaler: string;
  frame_gen: string;
  ray_tracing: string;
}

export interface LabPerformanceMetrics {
  source: "presentmon" | "log" | "none" | string;
  session_duration_secs: number | null;
  full_session_duration_secs?: number | null;
  avg_fps: number | null;
  p1_low_fps: number | null;
  min_fps: number | null;
  max_fps: number | null;
  avg_frametime_ms: number | null;
  gpu_busy_ms: number | null;
  cpu_submit_ms: number | null;
  copy_back_ms: number | null;
  avg_draws_per_frame: number | null;
  sample_count: number;
}

export interface LabMemoryMetrics {
  peak_dedicated_vram_mb: number | null;
  min_dxgi_budget_mb: number | null;
  peak_shared_vram_mb: number | null;
  first_private_commit_mb: number | null;
  last_private_commit_mb: number | null;
  peak_private_commit_mb: number | null;
  peak_working_set_mb: number | null;
}

export interface LabStabilityMetrics {
  exit_status: string;
  exit_code: number | null;
  dred_count: number;
  device_removed_count: number;
  fatal_error_count: number;
  total_error_lines: number;
}

export interface LabScreenshotItem {
  name: string;
  path: string;
  width: number;
  height: number;
  is_4k_evidence: boolean;
  modified_epoch_secs: number;
}

export interface LabAttachments {
  screenshots: LabScreenshotItem[];
  has_4k_evidence: boolean;
  presentmon_duration_secs: number | null;
  presentmon_raw_duration_secs?: number | null;
  presentmon_excluded_duration_secs?: number | null;
  presentmon_valid_frames: number | null;
  presentmon_excluded_frames?: number | null;
  presentmon_in_world_filtered?: boolean;
  presentmon_ready: boolean;
}

export interface LabRunRecord {
  id: string;
  started_at: number;
  ended_at: number | null;
  preset: "portwatch-normal" | "portwatch-rt" | string;
  launcher_version: string;
  minivi_version: string;
  settings: LaunchSettings;
  log_path: string | null;
  screenshot_dir: string;
  presentmon_csv_path: string | null;
  raw_presentmon_csv_path?: string | null;
  presentmon_note: string | null;
  hardware: LabHardwareMetrics;
  settings_summary: LabSettingsSummary;
  performance: LabPerformanceMetrics;
  memory: LabMemoryMetrics;
  stability: LabStabilityMetrics;
  attachments: LabAttachments;
}

export interface PresentMonStatus {
  binary_path: string | null;
  binary_source: "system" | "bundled" | "cached" | "missing" | string;
  etw_ready: boolean;
  is_elevated: boolean;
  in_perf_log_users: boolean;
  service_running: boolean;
  status_note: string;
}

export interface PresentMonStatusEvent {
  state: "started" | "recording" | "stopped" | "skipped" | "attached" | "idle" | string;
  run_id: string;
  started_at_unix?: number | null;
  note: string;
}

export interface PresentMonRecordingState {
  active: boolean;
  run_id: string | null;
  started_at_unix: number | null;
  note: string | null;
}

export interface LabRunReadyEvent {
  run_id: string;
  preset: string;
  minivi_version: string;
  avg_fps: number | null;
  duration_secs: number;
  presentmon_ready: boolean;
}

export interface PerfLogPromptCandidate {
  duration_secs: number;
  avg_fps: number | null;
  exit_status: "clean" | "crash" | "device_removed" | "killed" | string;
  crash_kind: string | null;
  crash_sig: string | null;
  minivi_version: string;
  res: string;
  rt_mode: string;
  preset: string;
  log_path: string | null;
  lab_run_id: string | null;
}

export interface SharePerfLogRequest {
  log_path?: string | null;
  lab_run_id?: string | null;
  note?: string | null;
  always_share?: boolean;
  duration_secs?: number | null;
  avg_fps?: number | null;
  exit_status?: string | null;
  crash_kind?: string | null;
  crash_sig?: string | null;
  minivi_version?: string | null;
  res?: string | null;
  rt_mode?: string | null;
  preset?: string | null;
}

export interface SharePerfLogResult {
  ok: boolean;
  endpoint: string;
  status_code: number;
  bytes_sent: number;
  trimmed: boolean;
  log_key: string;
  already_uploaded: boolean;
  message: string;
}

export type TesterFeedbackCategory =
  | "crash"
  | "visual"
  | "perf"
  | "latency"
  | "input"
  | "launcher"
  | "suggestion";

export type TesterFeedbackSeverity = "blocker" | "high" | "medium" | "low";
export type TesterFeedbackRepro = "always" | "sometimes" | "once";

export interface TesterVerifyResult {
  ok: boolean;
  tester_name: string | null;
  role: string | null;
  gpu_hint: string | null;
  report_count: number | null;
  error: string | null;
}

export interface TesterVerifyCommandResult {
  verify: TesterVerifyResult;
  config: LauncherConfig | null;
}

export interface TesterApplicationInput {
  contact_handle: string;
  desired_name: string;
  builds_tested: number;
  tests_run: number;
  portwatch_reports: number;
  has_run_minivi: boolean;
  reason: string;
}

export interface TesterApplicationResult {
  ok: boolean;
  id: number | null;
  status: string | null;
  error: string | null;
}

export type FeedbackLogSourceMode = "none" | "latest" | "lab_run" | "log_file";

export interface FeedbackLogChoice {
  id: string;
  kind: "latest" | "lab_run" | "log_file" | string;
  lab_run_id: string | null;
  log_path: string | null;
  label: string;
  timestamp_epoch: number;
  minivi_version: string | null;
  res: string | null;
  rt_mode: string | null;
  preset: string | null;
  avg_fps: number | null;
  exit_status: string;
}

export type TesterFeedbackReportMode = "quick" | "detailed";

export interface TesterFeedbackImageInput {
  data_base64: string;
  content_type: string;
  width: number;
  height: number;
}

export interface TesterFeedbackImageRef {
  id: number;
  url: string;
  width: number;
  height: number;
  bytes: number;
}

export interface TesterFeedbackInput {
  category: TesterFeedbackCategory;
  severity?: TesterFeedbackSeverity;
  repro?: TesterFeedbackRepro;
  title?: string;
  details: string;
  report_mode?: TesterFeedbackReportMode;
  location?: string | null;
  attach_log: boolean;
  show_name: boolean;
  remember_show_name: boolean;
  log_source_mode?: FeedbackLogSourceMode;
  selected_lab_run_id?: string | null;
  selected_log_path?: string | null;
  images?: TesterFeedbackImageInput[];
}

export interface TesterFeedbackSubmitResult {
  ok: boolean;
  id: number | null;
  report_log_id: number | null;
  tester_name: string | null;
  status: string | null;
  error: string | null;
  log_attached: boolean;
  log_trimmed: boolean;
}

export interface TesterReportSummary {
  id: number;
  received_at: string;
  show_name?: boolean;
  category: string;
  severity: string;
  repro: string;
  title: string;
  details?: string;
  location?: string | null;
  status: "open" | "triaged" | "fixed" | "wontfix" | string;
  admin_note: string | null;
  minivi_version: string | null;
  gpu?: string | null;
  vram_gb?: number | null;
  res?: string | null;
  rt_mode?: string | null;
  report_log_id: number | null;
  images?: TesterFeedbackImageRef[];
}

export interface TesterMyReportsResult {
  ok: boolean;
  tester_name: string | null;
  reports: TesterReportSummary[];
  error: string | null;
}

export interface PublicQaReportItem {
  id: number;
  received_at: string;
  author: string;
  is_anonymous: boolean;
  category: string;
  severity: string;
  repro: string;
  title: string;
  details: string;
  location: string | null;
  status: "open" | "triaged" | "fixed" | "wontfix" | string;
  admin_note: string | null;
  minivi_version: string | null;
  gpu: string | null;
  vram_gb: number | null;
  ram_gb: number | null;
  res: string | null;
  rt_mode: string | null;
  fg_mode: string | null;
  avg_fps: number | null;
  images?: TesterFeedbackImageRef[];
}

export interface PublicQaFeedResult {
  ok: boolean;
  reports: PublicQaReportItem[];
  error: string | null;
}

export interface TesterClaimResult {
  ok: boolean;
  status: string;
  claimed: boolean;
  key: string | null;
  tester_name: string | null;
  role: string | null;
  error: string | null;
}

export interface TesterClaimCommandResult {
  claim: TesterClaimResult;
  config: LauncherConfig | null;
}

export type NavTab = "play" | "setup" | "settings" | "mods" | "saves" | "lab" | "logs" | "tester";
