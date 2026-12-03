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
}

export interface EnvOverride {
  key: string;
  value: string;
  enabled: boolean;
}

export interface LaunchSettings {
  console_profile: "series-s" | "series-x" | string;
  resolution: "1440" | "1080to1440" | "4k" | string;
  series_s_res: "1080" | "720" | "626" | "540" | string;
  upscaler: "dlss" | "fsr" | "off" | string;
  dlss_mode: "dlaa" | "quality" | "balanced" | "performance" | "off" | string;
  frame_gen: "off" | "auto" | "2x" | "3x" | "4x" | string;
  frame_gen_type: "auto" | "dlss" | "fsr" | string;
  frame_gen_ready: boolean;
  ray_tracing: boolean;
  fullscreen: boolean;
  stats_overlay: boolean;
  fps_limit: number;
  preload_before_launch: boolean;
  auto_preload_first_run: boolean;
  dred_mode: "off" | "light" | "full" | string;
  log_level: "info" | "debug" | "trace" | string;
  gpu_adapter: string | null;
  skip_intro: boolean;
  mouse_keyboard: boolean;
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

export interface LauncherConfig {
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
}

export interface LogFileSummary {
  name: string;
  path: string;
  size_bytes: number;
  modified_epoch_secs: number;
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
  severity: "info" | "warn" | "error" | string;
  title: string;
  message: string;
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

export interface BootstrapState {
  hardware: HardwareInfo;
  recommendation: HardwareRecommendation;
  config: LauncherConfig;
  preflight: PreflightReport;
  toolchain: BuildToolchainStatus;
  process_status: ProcessStatusPayload;
  preload_progress: PreloadProgressPayload | null;
  session_logs: ProcessLogLine[];
  victory_logs: LogFileSummary[];
  victory_home_path: string;
  default_cache_dir: string;
  default_data_dir: string;
  save_folders: SaveFolderInfo[];
  launcher_version: string;
  initial_tab: NavTab | null;
}

export interface ConfigAndPreflight {
  config: LauncherConfig;
  preflight: PreflightReport;
}

export interface LogReadResult {
  content: string;
  analysis: LogAnalysis;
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

export type NavTab = "play" | "versions" | "settings" | "files" | "logs";
