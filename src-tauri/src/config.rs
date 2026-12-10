use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EnvOverride {
    pub key: String,
    pub value: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct LaunchSettings {
    /// `"series-s"` or `"series-x"`
    pub console_profile: String,
    /// Series X output preset: `"native"` (leaves `LARP_RESOLUTION` unset on v2.0+ so 21:9/32:9
    /// ultrawide monitors keep native aspect ratio), `"1440"`, `"1080to1440"`, or `"4k"`
    pub resolution: String,
    /// Series S scene height: `"native"`, `"1080"`, `"900"`, `"720"`, `"626"`, or `"540"`
    pub series_s_res: String,
    /// `"dlss"`, `"fsr"`, or `"off"`
    pub upscaler: String,
    /// `"dlaa"`, `"ultra-quality"`, `"quality"`, `"balanced"`, `"performance"`, `"ultra-performance"`, or `"off"`
    pub dlss_mode: String,
    /// `"off"`, `"auto"`, `"2x"`, `"3x"`, `"4x"`
    pub frame_gen: String,
    /// `"auto"`, `"dlss"`, `"fsr"`, or `"xess"`
    pub frame_gen_type: String,
    /// NVIDIA DLSS Frame Generation backend on MiniXS v2.0+: `"auto"` (default), `"ngx"`, or
    /// `"streamline"` (`--set LARP_FG_BACKEND=<ngx|streamline>`; omitted when `"auto"` unless
    /// MFG Unlocker is enabled, which auto-selects Streamline).
    #[serde(default = "default_dlss_fg_backend")]
    pub dlss_fg_backend: String,
    /// AMD FSR upscaler version override on MiniXS v2.0+: `"auto"` (default), `"3.1"`, or `"4.0"`
    /// (`--set LARP_FSR_VERSION=<3.1|4.0>`, omitted when `"auto"`).
    #[serde(default = "default_auto")]
    pub fsr_version: String,
    /// AMD FSR Frame Generation version override on MiniXS v2.0+: `"auto"` (default), `"3.1"`, or
    /// `"4.0"` (`--set LARP_FSR_FG_VERSION=<3.1|4.0>`, omitted when `"auto"`).
    #[serde(default = "default_auto")]
    pub fsr_fg_version: String,
    /// NVIDIA Reflex pre-tick sleep pacing on MiniXS v2.0+ (default `true`; when `false`, emits
    /// `--set LARP_REFLEX_SLEEP=0` while keeping Reflex latency markers active).
    #[serde(default = "default_true")]
    pub reflex_sleep: bool,
    /// Enable MFG Unlocker (`--set LARP_MFG_UNLOCKER=1` + `--set LARP_FG_BACKEND=streamline`)
    /// so NVIDIA RTX 20/30/40 cards can use Streamline Multi-Frame Generation (2x–4x).
    #[serde(default)]
    pub mfg_unlocker: bool,
    /// Passes `--framegen-ready` so frame generation can be toggled in the F1 menu.
    pub frame_gen_ready: bool,
    /// Legacy boolean ray tracing flag kept in sync with `ray_tracing_mode` for backwards
    /// compatibility with saved `config.json` profiles (`true` when `ray_tracing_mode != "off"`).
    pub ray_tracing: bool,
    /// 3-way Ray Tracing selector: `"off"`, `"sw"` (`VICTORY_BVH_BUILDER=1`, `VICTORY_RAYS=1`),
    /// or `"hw"` (`VICTORY_HW_RT=1`, `VICTORY_RAYS=1`, DXR 1.1). Missing in legacy JSON configs
    /// deserializes as `""` via `#[serde(default)]` so `ray_tracing: true` migrates cleanly.
    #[serde(default)]
    pub ray_tracing_mode: String,
    /// Starts in fullscreen (`VICTORY_FULLSCREEN=1`).
    pub fullscreen: bool,
    /// Enables HDR10 swapchain output on HDR displays (`LARP_HDR=1`, MiniXS v2.0+).
    #[serde(default)]
    pub hdr: bool,
    /// Shows the F3 stats overlay on start (`VICTORY_OVERLAY=1`). Kept in sync with `overlay_mode`
    /// for backwards compatibility with saved configs and legacy v1 builds.
    pub stats_overlay: bool,
    /// Performance overlay mode (`""` = infer from `stats_overlay`, `"off"`, `"full"`, or `"mini"`
    /// -> `LARP_PERF_OVERLAY=1` vs `LARP_PERF_OVERLAY=mini` on MiniXS v2.1.2+).
    #[serde(default)]
    pub overlay_mode: String,
    /// Performance overlay corner (`"tl"`, `"tr"`, `"bl"`, `"br"` ->
    /// `LARP_PERF_OVERLAY_CORNER=<tr|bl|br>`, omitted when `"tl"` default).
    #[serde(default = "default_overlay_corner")]
    pub overlay_corner: String,
    /// Automatically hide the OS mouse cursor on gamepad/controller input (MiniXS v2.1.2+ default
    /// `true`; only emits `--set LARP_GAMEPAD_HIDE_CURSOR=0` when explicitly disabled).
    #[serde(default = "default_true")]
    pub gamepad_hide_cursor: bool,
    /// Opt-in experimental dynamic weather & seasonal schedule fix (`--set LARP_WEATHER_FIX=1` on
    /// MiniXS v2.1.2-rc.2+, replacing external `weatherfix.dll`).
    #[serde(default)]
    pub weather_fix: bool,
    /// Max FPS cap (`1000` = uncapped).
    pub fps_limit: u32,
    /// Runs `MiniVI.exe preload` before launching (`--preload`).
    pub preload_before_launch: bool,
    /// Automatically runs one-time shader warmup on Play when the shader cache is empty/missing (default `true`).
    pub auto_preload_first_run: bool,
    /// Optional shader/pipeline compile thread preset (`"auto"`, `"low"`, `"medium"`, `"high"`, `"max"`),
    /// mapped to `LARP_PRELOAD_THREADS` on MiniXS v2.0 (omitted when `"auto"`).
    #[serde(default = "default_preload_threads")]
    pub preload_threads: String,
    /// Optional explicit texture streaming budget in MiB (`--stream-budget <MB>` on MiniXS v2.0+,
    /// e.g. `2000` for the built-in 8 GB VRAM / 16 GB RAM Safe profile or `1600` for 8 GB GPUs
    /// running 4K + HW RT On in `portwatch-lab-rt`). `None` = engine auto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_budget_mb: Option<u32>,
    /// Automatically captures a PresentMon CSV during PortWatch Lab preset launches (default `true` on Lab presets, `false` on normal play).
    pub auto_capture_presentmon: bool,
    /// GPU crash breadcrumb diagnostics: `"off"`, `"light"`, or `"full"`.
    pub dred_mode: String,
    /// Runtime log verbosity: `"info"`, `"debug"`, or `"trace"`.
    pub log_level: String,
    /// Optional GPU adapter filter name/index (`None` = auto).
    pub gpu_adapter: Option<String>,
    /// Skip intro video playback (`LARP_SKIP_INTRO=1` on v2 builds, `VICTORY_SKIP_BINK=1` before).
    pub skip_intro: bool,
    /// Enable mouse and keyboard input bindings (`LARP_CONTROLS=mnk` + `LARP_PROMPTS=keys` on
    /// MiniXS v2.0+, `VICTORY_MNK=1` via `victory-settings.txt` on v1).
    pub mouse_keyboard: bool,
    /// Drive cars/boats with W / S instead of mouse buttons when Mouse & Keyboard is enabled
    /// (`LARP_KEYBOARD_DRIVING=1` on MiniXS v2.0+).
    #[serde(default)]
    pub keyboard_driving: bool,
    /// Keyboard layout mode on MiniXS v2.1.2-rc.7+: `"auto"` (physical scancodes — works
    /// automatically on QWERTY/AZERTY/QWERTZ), `"qwerty"`, `"azerty"`, or `"qwertz"`
    /// (`LARP_KEYBOARD_LAYOUT`, omitted when `"auto"`).
    #[serde(default = "default_auto")]
    pub keyboard_layout: String,
    /// Sniper/marksman scroll-wheel zoom (`controls.ini` `scroll_scope_zoom` / `LARP_SCROLL_SCOPE_ZOOM`).
    /// `None` defers to engine default; `Some(true)` = `1`, `Some(false)` = `0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll_scope_zoom: Option<bool>,
    /// Third-person on-foot FOV override (`None` = engine default, or `80..=120` step 5 ->
    /// `LARP_SET_FOV_THIRD_ON_FOOT` on MiniXS v2.1.2-rc.7+).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov_third_on_foot: Option<u32>,
    /// Third-person vehicle FOV override (`None` = engine default, or `80..=120` step 5 ->
    /// `LARP_SET_FOV_THIRD_VEHICLE` on MiniXS v2.1.2-rc.7+).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov_third_vehicle: Option<u32>,
    /// First-person on-foot FOV override (`None` = engine default, or `80..=120` step 5 ->
    /// `LARP_SET_FOV_FIRST_ON_FOOT` on MiniXS v2.1.2-rc.7+).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov_first_on_foot: Option<u32>,
    /// First-person vehicle FOV override (`None` = engine default, or `80..=120` step 5 ->
    /// `LARP_SET_FOV_FIRST_VEHICLE` on MiniXS v2.1.2-rc.7+).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov_first_vehicle: Option<u32>,
    /// Optional custom shader/image cache directory (`VICTORY_CACHE_DIR`). `None` = `%LOCALAPPDATA%\victory\cache`.
    pub cache_dir: Option<String>,
    /// Optional custom saves/data directory (`VICTORY_DATA_DIR`). `None` = `%LOCALAPPDATA%\victory\data`.
    pub data_dir: Option<String>,
    /// Environment switch prefix: `"auto"` (defaults to `VICTORY_`), `"VICTORY_"`, or `"MINIVI_"`.
    pub env_prefix: String,
    /// Extra user-defined `VICTORY_*` or `MINIVI_*` overrides passed via `--set KEY=VALUE`.
    pub extra_vars: Vec<EnvOverride>,
}

fn default_preload_threads() -> String {
    "auto".to_owned()
}

fn default_dlss_fg_backend() -> String {
    "auto".to_owned()
}

fn default_auto() -> String {
    "auto".to_owned()
}

fn default_overlay_corner() -> String {
    "tl".to_owned()
}

fn default_true() -> bool {
    true
}

pub fn effective_overlay_mode(settings: &LaunchSettings) -> &'static str {
    match settings.overlay_mode.trim().to_ascii_lowercase().as_str() {
        "off" => "off",
        "full" | "1" | "on" => "full",
        "mini" => "mini",
        _ => {
            if settings.stats_overlay {
                "full"
            } else {
                "off"
            }
        }
    }
}

pub fn normalize_overlay_corner(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "tr" => "tr",
        "bl" => "bl",
        "br" => "br",
        _ => "tl",
    }
}

pub fn normalize_preload_threads(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "low" => "low",
        "medium" => "medium",
        "high" => "high",
        "max" => "max",
        _ => "auto",
    }
}

pub fn normalize_keyboard_layout(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "qwerty" => "qwerty",
        "azerty" => "azerty",
        "qwertz" => "qwertz",
        _ => "auto",
    }
}

/// Normalizes an optional FOV override into `80..=120` in steps of 5 (or `None` for default).
pub fn normalize_fov_override(raw: Option<u32>) -> Option<u32> {
    raw.map(|v| {
        let clamped = v.clamp(80, 120);
        ((clamped + 2) / 5) * 5
    })
}

fn parse_f10_fov_value(v: &str) -> Option<Option<u32>> {
    if v.is_empty() || v == "default" || v == "auto" {
        return Some(None);
    }
    v.parse::<u32>()
        .ok()
        .filter(|&n| (60..=140).contains(&n))
        .map(|n| normalize_fov_override(Some(n)))
}

impl Default for LaunchSettings {
    fn default() -> Self {
        Self {
            console_profile: "series-x".to_owned(),
            resolution: "1440".to_owned(),
            series_s_res: "720".to_owned(),
            upscaler: "dlss".to_owned(),
            dlss_mode: "quality".to_owned(),
            frame_gen: "off".to_owned(),
            frame_gen_type: "auto".to_owned(),
            dlss_fg_backend: "auto".to_owned(),
            fsr_version: "auto".to_owned(),
            fsr_fg_version: "auto".to_owned(),
            reflex_sleep: true,
            mfg_unlocker: false,
            frame_gen_ready: false,
            ray_tracing: false,
            ray_tracing_mode: String::new(),
            fullscreen: false,
            hdr: false,
            stats_overlay: false,
            overlay_mode: String::new(),
            overlay_corner: "tl".to_owned(),
            gamepad_hide_cursor: true,
            weather_fix: false,
            fps_limit: 1000,
            preload_before_launch: false,
            auto_preload_first_run: true,
            preload_threads: "auto".to_owned(),
            stream_budget_mb: None,
            auto_capture_presentmon: false,
            dred_mode: "off".to_owned(),
            log_level: "info".to_owned(),
            gpu_adapter: None,
            skip_intro: false,
            mouse_keyboard: false,
            keyboard_driving: false,
            keyboard_layout: "auto".to_owned(),
            scroll_scope_zoom: None,
            fov_third_on_foot: None,
            fov_third_vehicle: None,
            fov_first_on_foot: None,
            fov_first_vehicle: None,
            cache_dir: None,
            data_dir: None,
            env_prefix: "auto".to_owned(),
            extra_vars: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveFolderInfo {
    pub label: String,
    pub name: String,
    pub path: String,
    pub exists: bool,
    pub modified_epoch_secs: u64,
    pub file_count: usize,
    pub is_default: bool,
}

/// Canonical MiniXS v2.0/v2.1 per-title local save storage directory inside `LARP_DATA_DIR` / `VICTORY_DATA_DIR`.
pub const DEFAULT_SAVE_STORAGE_SUBDIR: &str = "7952987A/saves";

/// Legacy MiniVI v1 local save storage directory name (still detected for migration & old backup restore).
pub const LEGACY_V1_SAVE_STORAGE_SUBDIR: &str = "00000000-0000-0000-0000-00007952987a";

/// Maximum directory nesting depth when scanning/copying local XGameSave trees
/// (`7952987A/saves/<xuid>/<scid>/<container>/<blob>` can easily be 5–6+ levels deep).
pub const SAVE_COPY_MAX_DEPTH: u8 = 12;

/// Returns `<active_data_dir>/7952987A/saves` using native path separators.
pub fn v2_saves_slot_dir(active_data_dir: &Path) -> PathBuf {
    active_data_dir.join("7952987A").join("saves")
}

/// Returns legacy `<active_data_dir>/00000000-0000-0000-0000-00007952987a`.
pub fn legacy_v1_saves_slot_dir(active_data_dir: &Path) -> PathBuf {
    active_data_dir.join(LEGACY_V1_SAVE_STORAGE_SUBDIR)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SaveMigrationSource {
    pub kind: String, // "larpcity" | "legacy_v1"
    pub label: String,
    pub path: String,
    pub file_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveBackupInfo {
    pub id: String,
    pub label: String,
    pub path: String,
    pub created_epoch_secs: u64,
    pub file_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub settings: LaunchSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledBuild {
    pub id: String,
    pub name: String,
    pub version: String,
    pub exe_path: String,
    pub source: String, // "github" | "source" | "local"
    pub sha256: String,
    pub installed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    pub title_dir: Option<String>,
    pub title_exe: Option<String>,
    pub active_build_id: Option<String>,
    pub builds: Vec<InstalledBuild>,
    pub launch_settings: LaunchSettings,
    pub active_profile_id: String,
    pub profiles: Vec<LaunchProfile>,
    pub auto_settings_applied: bool,
    pub input_mode_chosen: bool,
    pub theme: String,
    pub auto_update_launcher: bool,
    pub auto_send_reports: bool,
    pub report_endpoint_url: Option<String>,
    pub release_feed_url: Option<String>,
    pub warmed_build_shas: Vec<String>,
    pub custom_redactions: Vec<String>,
    /// Opt-in active-user presence ping (online/active count ONLY: install_id, event, launcher_version).
    pub presence_opt_in: Option<bool>,
    /// Opt-in anonymous hardware/build/settings telemetry (zero PII).
    pub telemetry_opt_in: Option<bool>,
    /// Launcher version string for which the user last confirmed or declined telemetry consent.
    pub telemetry_consent_version: Option<String>,
    /// Randomly generated UUID v4 anonymous installation identifier (resettable in Settings).
    pub telemetry_install_id: String,
    /// Optional Settings override for the anonymous telemetry/presence Worker endpoint URL.
    pub telemetry_endpoint_url: Option<String>,
    /// One-time migration flag ensuring built-in PortWatch Lab profiles default to auto-capturing PresentMon.
    pub presentmon_auto_default_applied: bool,
    /// Last Launcher version the user viewed in "What's New" (drives the unread accent dot).
    pub last_seen_launcher_version: Option<String>,
    /// Last MiniVI build tag the user viewed in "What's New" (drives the unread accent dot).
    pub last_seen_minivi_tag: Option<String>,
    /// Post-run opt-in anonymized performance log sharing preference: `"ask"` (default), `"always"`, or `"never"`.
    pub perf_log_share_mode: String,
    /// Last MiniVI version for which the cold-launch shader warmup notice was dismissed or
    /// automatically retired after 2 launches.
    pub last_warmed_minivi_version: Option<String>,
    /// MiniVI version currently tracked by `cold_launch_count`.
    pub cold_launch_tracked_version: Option<String>,
    /// Number of Play launches completed on `cold_launch_tracked_version` (auto-dismisses at >= 2).
    pub cold_launch_count: u32,
    /// Verified selected-tester invite key (`mvi_t_...`). Stored only in local `config.json`;
    /// never printed, logged, or exported in reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tester_key: Option<String>,
    /// Display name returned by `POST /tester/verify` for the verified tester key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tester_name: Option<String>,
    /// Remembered preference for showing the tester's name publicly on QA & Feedback reports
    /// (`false` by default = shown publicly as `"Verified Tester"`).
    #[serde(default)]
    pub tester_show_name_default: bool,
    /// Remembered pending tester application ID returned by `POST /tester/apply`, used to show a
    /// clean confirmation state and prevent accidental double-submission across restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tester_application_id: Option<u64>,
    /// User opt-in preference to hide the prerelease recall/caution banner on `-test.N` builds
    /// and show a subtle info pill instead.
    #[serde(default)]
    pub hide_prerelease_warning: bool,
    /// Executable filename (e.g. `MiniXS.exe` or `MiniVI.exe`) for which the NVIDIA
    /// Shader Heap profile (`nv-profile --mb 1024|2048`) was successfully applied via UAC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nv_shader_heap_applied_exe: Option<String>,
    /// Shader heap size in MiB applied via `nv-profile` (`1024` or `2048`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nv_shader_heap_applied_mb: Option<u32>,
    /// Non-destructive snapshot of the user's active profile ID and custom launch settings saved
    /// when switching into a PortWatch Lab profile so switching back restores them verbatim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_lab_profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_lab_settings: Option<LaunchSettings>,
    /// Opt-in crowdsourced pipeline hash sharing (32-char hashes only — never game files/shaders).
    /// `None` defaults to `true` when `telemetry_opt_in == Some(true)`, and `false` otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_pipeline_hashes: Option<bool>,
    /// Linux Wine/umu/Proton runner configuration (ignored on Windows).
    #[serde(default)]
    pub linux_runner: crate::wine::LinuxRunnerConfig,
    /// Notification/advisory banner IDs explicitly dismissed by the user (persisted across restarts).
    #[serde(default)]
    pub dismissed_banner_ids: Vec<String>,
}

/// Persists `banner_id` in `cfg.dismissed_banner_ids` (deduplicated, capped to 128 most recent).
pub fn record_dismissed_banner(cfg: &mut LauncherConfig, banner_id: &str) -> bool {
    let trimmed = banner_id.trim();
    if trimmed.is_empty() {
        return false;
    }
    if cfg.dismissed_banner_ids.iter().any(|id| id == trimmed) {
        return false;
    }
    cfg.dismissed_banner_ids.push(trimmed.to_owned());
    if cfg.dismissed_banner_ids.len() > 128 {
        let excess = cfg.dismissed_banner_ids.len() - 128;
        cfg.dismissed_banner_ids.drain(0..excess);
    }
    true
}

/// Records a Play launch on `minivi_version` and automatically marks `last_warmed_minivi_version`
/// once the user has launched that version at least 2 times.
pub fn record_minivi_version_launch(cfg: &mut LauncherConfig, minivi_version: &str) {
    let ver = minivi_version.trim();
    if ver.is_empty() {
        return;
    }
    if cfg.cold_launch_tracked_version.as_deref() == Some(ver) {
        cfg.cold_launch_count = cfg.cold_launch_count.saturating_add(1);
    } else {
        cfg.cold_launch_tracked_version = Some(ver.to_owned());
        cfg.cold_launch_count = 1;
    }
    if cfg.cold_launch_count >= 2 {
        cfg.last_warmed_minivi_version = Some(ver.to_owned());
    }
}

pub fn normalize_perf_log_share_mode(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "always" => "always",
        "never" => "never",
        _ => "ask",
    }
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            title_dir: None,
            title_exe: None,
            active_build_id: None,
            builds: Vec::new(),
            launch_settings: LaunchSettings::default(),
            active_profile_id: "default".to_owned(),
            profiles: vec![LaunchProfile {
                id: "default".to_owned(),
                name: "Auto-Detected Default".to_owned(),
                description: "Tuned automatically for your GPU and VRAM tier.".to_owned(),
                settings: LaunchSettings::default(),
            }],
            auto_settings_applied: false,
            input_mode_chosen: false,
            theme: "dark".to_owned(),
            auto_update_launcher: false,
            auto_send_reports: false,
            report_endpoint_url: None,
            release_feed_url: None,
            warmed_build_shas: Vec::new(),
            custom_redactions: Vec::new(),
            presence_opt_in: None,
            telemetry_opt_in: None,
            telemetry_consent_version: None,
            telemetry_install_id: String::new(),
            telemetry_endpoint_url: None,
            presentmon_auto_default_applied: false,
            last_seen_launcher_version: None,
            last_seen_minivi_tag: None,
            perf_log_share_mode: "ask".to_owned(),
            last_warmed_minivi_version: None,
            cold_launch_tracked_version: None,
            cold_launch_count: 0,
            tester_key: None,
            tester_name: None,
            tester_show_name_default: false,
            tester_application_id: None,
            hide_prerelease_warning: false,
            nv_shader_heap_applied_exe: None,
            nv_shader_heap_applied_mb: None,
            pre_lab_profile_id: None,
            pre_lab_settings: None,
            share_pipeline_hashes: None,
            linux_runner: crate::wine::LinuxRunnerConfig::default(),
            dismissed_banner_ids: Vec::new(),
        }
    }
}

/// Parses `<Executable Name="..."/>` from a `MicrosoftGame.config` XML manifest in `dir`,
/// returning the declared `.exe` filename if present.
pub fn parse_microsoft_game_config_exe(dir: &Path) -> Option<String> {
    let manifest_path = dir.join("MicrosoftGame.config");
    let xml = std::fs::read_to_string(&manifest_path).ok()?;
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r#"(?i)<Executable\b[^>]*\bName\s*=\s*["']([^"']+\.exe)["']"#)
            .expect("valid MicrosoftGame.config Executable regex")
    });
    let cap = re.captures(&xml)?;
    let raw = cap.get(1)?.as_str().trim();
    let clean = raw
        .trim_start_matches("./")
        .trim_start_matches(".\\")
        .trim();
    if clean.is_empty() {
        None
    } else {
        Some(clean.to_owned())
    }
}

/// Expected primary Xbox/GDK title executable filename.
pub const EXPECTED_TITLE_EXE_NAME: &str = "game_scarlett_master.exe";

/// Returns `true` if `file_name` is a MiniXS / MiniVI runtime or launcher executable that must
/// not be selected as a game executable.
pub fn is_minivi_or_launcher_exe_name(file_name: &str) -> bool {
    let lower = file_name.trim().to_ascii_lowercase();
    lower == "minixs.exe"
        || lower == "minivi.exe"
        || lower == "victory.exe"
        || lower.starts_with("minixs-launcher")
        || lower.starts_with("minivi-launcher")
}

/// Returns `true` if `file_name` is an unrelated launcher (e.g. `AmericasLauncher.exe`),
/// installer, updater, redistributable, crash handler, or unsupported beta/bankrelease build
/// that must never be silently accepted as the Xbox/GDK game executable.
pub fn is_unrelated_game_exe_name(file_name: &str) -> bool {
    let lower = file_name.trim().to_ascii_lowercase();
    if !lower.ends_with(".exe") {
        return false;
    }
    lower.contains("launcher")
        || lower.contains("setup")
        || lower.contains("installer")
        || lower.contains("updater")
        || lower.contains("bootstrapper")
        || lower.contains("bankrelease")
        || lower.ends_with("_beta.exe")
        || lower.ends_with("-beta.exe")
        || lower == "beta.exe"
        || lower.contains("game_scarlett_beta")
        || lower.starts_with("unins")
        || lower == "uninstall.exe"
        || lower.starts_with("vc_redist")
        || lower.starts_with("vcredist")
        || lower.starts_with("dxsetup")
        || lower.starts_with("crashhandler")
        || lower.starts_with("crashreporter")
}

/// Returns `true` if `file_name` is MiniXS/MiniVI, a launcher (including `AmericasLauncher.exe`),
/// a setup/installer, or an unsupported beta/bankrelease executable that must never be selected
/// as the Xbox/GDK game executable.
pub fn is_disallowed_game_exe_name(file_name: &str) -> bool {
    is_minivi_or_launcher_exe_name(file_name) || is_unrelated_game_exe_name(file_name)
}

fn is_ignored_title_candidate_name(file_name: &str) -> bool {
    is_disallowed_game_exe_name(file_name)
}

/// Returns `true` if `dir` contains a `MicrosoftGame.config` manifest (case-insensitive).
pub fn has_microsoft_game_config(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    if dir.join("MicrosoftGame.config").is_file() {
        return true;
    }
    std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            entry.path().is_file()
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case("microsoftgame.config"))
        })
}

/// Validates a user-selected game executable before saving it as `title_exe`.
/// Rejects MiniXS/MiniVI, unrelated launchers (e.g. `AmericasLauncher.exe`), beta/bankrelease
/// variants, and `*setup*.exe` / `*installer*.exe` executables.
pub fn validate_game_exe_path(exe_path: &Path) -> Result<(), String> {
    if !exe_path.is_file() {
        return Err("Selected executable file does not exist.".to_owned());
    }
    let file_name = exe_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let lower = file_name.trim().to_ascii_lowercase();
    if is_minivi_or_launcher_exe_name(file_name)
        || (lower.ends_with(".exe") && (lower.contains("setup") || lower.contains("installer")))
    {
        return Err(
            "That's MiniXS or the launcher, not a game executable. Please select your Xbox/GDK game folder (containing game_scarlett_master.exe and MicrosoftGame.config) or game_scarlett_master.exe directly — MiniXS itself is managed automatically on the Play screen."
                .to_owned(),
        );
    }
    if is_unrelated_game_exe_name(file_name) {
        return Err(format!(
            "{file_name} is an unrelated launcher or unsupported build — not game_scarlett_master.exe. Please select a clean, unmodified game_scarlett_master.exe (and MicrosoftGame.config), not AmericasLauncher.exe, beta, or bankrelease."
        ));
    }
    Ok(())
}

/// Validates a user-selected game folder before saving it as `title_dir`.
/// Accepts folders containing `MicrosoftGame.config` or a valid Xbox/GDK game executable
/// (including `game_scarlett_master.exe` up to 2 subfolder levels deep), and returns a clear
/// error naming `game_scarlett_master.exe` otherwise.
pub fn validate_game_dir_path(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err("Selected folder does not exist.".to_owned());
    }
    if has_microsoft_game_config(dir) || detect_title_executable(dir).is_some() {
        return Ok(());
    }

    let mut has_minivi_exe = false;
    let mut has_launcher_exe = false;
    let mut has_source_marker = false;
    let mut first_unrelated_exe: Option<String> = None;

    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if !entry.path().is_file() {
                continue;
            }
            let Some(orig_name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let name = orig_name.to_ascii_lowercase();
            if name == "minixs.exe" || name == "minivi.exe" || name == "victory.exe" {
                has_minivi_exe = true;
            } else if (name.starts_with("minixs-launcher") || name.starts_with("minivi-launcher"))
                && name.ends_with(".exe")
            {
                has_launcher_exe = true;
            } else if name == "cargo.toml" || name == "package.json" {
                has_source_marker = true;
            } else if is_unrelated_game_exe_name(&orig_name) && first_unrelated_exe.is_none() {
                first_unrelated_exe = Some(orig_name);
            }
        }
    }

    if has_source_marker || has_minivi_exe || has_launcher_exe {
        let folder_kind = if has_source_marker {
            "a MiniXS / launcher source folder (contains Cargo.toml or package.json)"
        } else if has_minivi_exe && has_launcher_exe {
            "the MiniXS / launcher folder (contains MiniXS.exe/MiniVI.exe and the launcher)"
        } else if has_launcher_exe {
            "the MiniXS Launcher folder"
        } else {
            "a MiniXS build folder (contains MiniXS.exe/MiniVI.exe)"
        };
        return Err(format!(
            "That looks like {folder_kind}, not your Xbox/GDK game folder. Please select the folder containing game_scarlett_master.exe and MicrosoftGame.config — MiniXS builds are downloaded and managed automatically on the Play screen."
        ));
    }

    if let Some(unrelated) = first_unrelated_exe {
        return Err(format!(
            "Found unrelated executable ({unrelated}), not game_scarlett_master.exe. Please select the folder containing a clean, unmodified game_scarlett_master.exe and MicrosoftGame.config (or click Pick Game .exe... in Setup)."
        ));
    }

    Err(
        "Could not find game_scarlett_master.exe in this folder (or up to 2 subfolders deep). Please select the Xbox/GDK game folder containing game_scarlett_master.exe and MicrosoftGame.config, or click Pick Game .exe... in Setup."
            .to_owned(),
    )
}

/// Read-only sanity check that the game folder beside `exe_path` preserves its required subfolder
/// hierarchy (specifically `data\` alongside the game executable) rather than having all game
/// files flattened into a single directory.
pub fn validate_game_dir_structure(exe_path: &Path) -> Result<(), String> {
    let Some(parent) = exe_path.parent() else {
        return Ok(());
    };
    if !parent.is_dir() {
        return Err("Game folder does not exist on disk.".to_owned());
    }

    let mut has_data_dir = false;
    let mut non_runtime_subdir_count = 0usize;
    if let Ok(entries) = std::fs::read_dir(parent) {
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if !ft.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name == "data" {
                has_data_dir = true;
                break;
            }
            if !matches!(
                name.as_str(),
                "d3d12" | "victory" | "larp" | "logs" | "screenshots" | "tools" | "cache"
            ) {
                non_runtime_subdir_count += 1;
            }
        }
    }

    if has_data_dir {
        return Ok(());
    }

    if non_runtime_subdir_count == 0 {
        return Err(
            "Game files appear flattened into a single folder (no `data\\` or game subfolders found beside the executable). Keep the original Xbox/GDK folder hierarchy (including `data\\`) completely intact — do not extract or copy all files flat into one directory."
                .to_owned(),
        );
    }

    Err(
        "Required `data\\` subfolder is missing beside the game executable. Make sure you selected the root Xbox/GDK game folder and preserved its original subfolder hierarchy intact."
            .to_owned(),
    )
}

fn find_exact_file_ci(dir: &Path, target_name_lower: &str) -> Option<PathBuf> {
    let direct = dir.join(target_name_lower);
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find_map(|entry| {
            let p = entry.path();
            if p.is_file()
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case(target_name_lower))
            {
                Some(p)
            } else {
                None
            }
        })
}

fn should_skip_title_scan_subdir(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower.starts_with('.')
        || lower.starts_with('$')
        || matches!(
            lower.as_str(),
            "node_modules"
                | "target"
                | "cache"
                | "logs"
                | "mods"
                | "saves"
                | "screenshots"
                | "d3d12"
                | "victory"
                | "larp"
                | "windows"
                | "programdata"
                | "system volume information"
        )
}

/// Scans `dir`'s subdirectories up to `max_depth` levels deep (breadth-first) for
/// `game_scarlett_master.exe` (first priority) or a `MicrosoftGame.config`-declared executable.
fn scan_subfolders_for_title_exe(dir: &Path, max_depth: usize) -> Option<PathBuf> {
    let mut frontier: Vec<PathBuf> = vec![dir.to_path_buf()];
    let mut manifest_fallback: Option<PathBuf> = None;

    for _depth in 1..=max_depth {
        let mut next_frontier: Vec<PathBuf> = Vec::new();
        let mut exact_matches: Vec<PathBuf> = Vec::new();

        for parent in &frontier {
            let Ok(entries) = std::fs::read_dir(parent) else {
                continue;
            };
            let mut subdirs: Vec<PathBuf> = Vec::new();
            for entry in entries.flatten() {
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if !ft.is_dir() || ft.is_symlink() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                if should_skip_title_scan_subdir(&name) {
                    continue;
                }
                subdirs.push(entry.path());
            }
            subdirs.sort();

            for sub in subdirs {
                if let Some(exact) = find_exact_file_ci(&sub, EXPECTED_TITLE_EXE_NAME) {
                    exact_matches.push(exact);
                } else if manifest_fallback.is_none() {
                    if let Some(rel_name) = parse_microsoft_game_config_exe(&sub) {
                        let candidate = sub.join(&rel_name);
                        let valid_name = candidate
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| !is_disallowed_game_exe_name(n));
                        if candidate.is_file() && valid_name {
                            manifest_fallback = Some(candidate);
                        }
                    }
                }
                next_frontier.push(sub);
            }
        }

        if !exact_matches.is_empty() {
            // Prefer a match that has `data\` or `MicrosoftGame.config` right beside it.
            if let Some(best) = exact_matches.iter().find(|p| {
                p.parent()
                    .is_some_and(|par| par.join("data").is_dir() || has_microsoft_game_config(par))
            }) {
                return Some(best.clone());
            }
            return exact_matches.into_iter().next();
        }
        frontier = next_frontier;
        if frontier.is_empty() {
            break;
        }
    }

    manifest_fallback
}

/// Detects the title executable inside `dir`:
/// 1) Exact `game_scarlett_master.exe` at depth 0.
/// 2) `MicrosoftGame.config` (`<Executable Name="..."/>`) at depth 0 (when not a disallowed launcher/setup).
/// 3) Automatic subfolder scan up to 2 levels deep for `game_scarlett_master.exe` (or `MicrosoftGame.config`).
/// 4) Depth-0 fallback to the largest non-disallowed `.exe` (never accepting unrelated launchers like `AmericasLauncher.exe`).
pub fn detect_title_executable(dir: &Path) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    if let Some(exact) = find_exact_file_ci(dir, EXPECTED_TITLE_EXE_NAME) {
        return Some(exact);
    }
    if let Some(rel_name) = parse_microsoft_game_config_exe(dir) {
        let candidate = dir.join(&rel_name);
        let valid_name = candidate
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| !is_disallowed_game_exe_name(n));
        if candidate.is_file() && valid_name {
            return Some(candidate);
        }
    }

    if let Some(nested) = scan_subfolders_for_title_exe(dir, 2) {
        return Some(nested);
    }

    let entries = std::fs::read_dir(dir).ok()?;
    let mut best: Option<(u64, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_exe = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
        if !is_exe {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if is_ignored_title_candidate_name(name) {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if best.as_ref().is_none_or(|(best_sz, _)| size > *best_sz) {
            best = Some((size, path));
        }
    }
    best.map(|(_, p)| p)
}

/// Returns `true` if `exe_path` appears to be a title executable (either matching the configured
/// title executable or declared in a sibling `MicrosoftGame.config`) rather than `MiniVI.exe`.
pub fn looks_like_title_executable(exe_path: &Path, configured_title_exe: Option<&Path>) -> bool {
    let Some(file_name) = exe_path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if is_minivi_or_launcher_exe_name(file_name) {
        return false;
    }
    if let Some(cfg_exe) = configured_title_exe {
        if exe_path
            .to_string_lossy()
            .eq_ignore_ascii_case(&cfg_exe.to_string_lossy())
        {
            return true;
        }
    }
    if let Some(parent) = exe_path.parent() {
        if let Some(manifest_exe) = parse_microsoft_game_config_exe(parent) {
            let manifest_file = Path::new(&manifest_exe)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&manifest_exe);
            if file_name.eq_ignore_ascii_case(manifest_file) {
                return true;
            }
        }
    }
    false
}

/// Resolves the configured title executable from an explicit `title_exe` override or by scanning `title_dir`.
pub fn resolve_title_executable(
    title_dir: Option<&str>,
    title_exe: Option<&str>,
) -> Option<PathBuf> {
    if let Some(explicit) = title_exe.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(explicit);
        if p.is_absolute() {
            return Some(p);
        }
        if let Some(dir) = title_dir.map(str::trim).filter(|s| !s.is_empty()) {
            return Some(Path::new(dir).join(p));
        }
        return Some(p);
    }
    let dir = title_dir.map(str::trim).filter(|s| !s.is_empty())?;
    detect_title_executable(Path::new(dir))
}

impl LauncherConfig {
    pub fn active_build(&self) -> Option<&InstalledBuild> {
        let id = self.active_build_id.as_deref()?;
        self.builds.iter().find(|b| b.id == id)
    }

    pub fn title_exe_path(&self) -> Option<PathBuf> {
        resolve_title_executable(self.title_dir.as_deref(), self.title_exe.as_deref())
    }
}

/// Returns the normalized 3-way ray tracing mode (`"off"`, `"sw"`, or `"hw"`) for `settings`,
/// transparently supporting legacy configs that only have `ray_tracing: bool`.
pub fn effective_ray_tracing_mode(settings: &LaunchSettings) -> &'static str {
    match settings.ray_tracing_mode.trim().to_ascii_lowercase().as_str() {
        "hw" | "hardware" | "dxr" => "hw",
        "sw" | "software" => "sw",
        "off" | "none" => "off",
        _ => {
            if settings.ray_tracing {
                "sw"
            } else {
                "off"
            }
        }
    }
}

/// Returns `true` if `version` is a MiniVI v2.0 (`larp` base) release tag:
/// - `v2.*` / `2.*` SemVer tags, OR
/// - CalVer tags `>= v2026.12.06` (e.g. `v2026.12.06.01-test.1`, `v2026.12.08.01`).
pub fn is_minivi_v2_version(version: Option<&str>) -> bool {
    let Some(raw) = version.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let lower = raw.to_ascii_lowercase();
    let stripped = lower.strip_prefix('v').unwrap_or(&lower);
    let numeric_head = stripped.split(['-', '+']).next().unwrap_or(stripped);
    let mut parts = numeric_head.split('.');
    if let (Some(first_str), Some(second_str)) = (parts.next(), parts.next()) {
        if let (Ok(first), Ok(second)) = (first_str.parse::<u32>(), second_str.parse::<u32>()) {
            // SemVer v2.0.0+ (`2 <= major < 2000`)
            if (2..2000).contains(&first) {
                return true;
            }
            // CalVer `>= v2026.12.06`
            if let Some(day) = parts.next().and_then(|d| d.parse::<u32>().ok()) {
                if first >= 2026 && (1..=12).contains(&second) && (1..=31).contains(&day) {
                    return (first, second, day) >= (2026, 12, 6);
                }
            }
        }
    }
    false
}

/// Returns `true` when `version` is MiniXS `v2.1.0` or newer (including `v2.1.0-rc.*`,
/// `v2.1.0-test.*`, `v2.2+`, local/source builds, or `None` when no pre-2.1 build is pinned).
/// MiniXS v2.1.0+ ships with built-in DXGI Auto Stream Budget and a live 4-stage VRAM governor,
/// so presets should leave `stream_budget_mb = None` instead of passing a hardcoded `--stream-budget`.
pub fn is_minivi_v2_1_or_newer(version: Option<&str>) -> bool {
    let Some(raw) = version.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let lower = raw.to_ascii_lowercase();
    if lower == "local" || lower == "dev" || lower.starts_with("source") {
        return true;
    }
    let stripped = lower.strip_prefix('v').unwrap_or(&lower);
    let numeric_head = stripped.split(['-', '+']).next().unwrap_or(stripped);
    let mut parts = numeric_head.split('.');
    if let (Some(major_str), Some(minor_str)) = (parts.next(), parts.next()) {
        if let (Ok(major), Ok(minor)) = (major_str.parse::<u32>(), minor_str.parse::<u32>()) {
            if (2..2000).contains(&major) {
                return (major, minor) >= (2, 1);
            }
        }
    }
    false
}

/// Returns `true` when `version` is MiniXS `v2.1.2` or newer (including `v2.1.2-rc.*`,
/// `v2.1.2-test.*`, `v2.1.3+`, `v2.2+`, local/source builds, or `None` when no tag is pinned).
/// MiniXS v2.1.2+ adds `LARP_PERF_OVERLAY=mini`, `LARP_PERF_OVERLAY_CORNER`,
/// `LARP_GAMEPAD_HIDE_CURSOR`, and `LARP_WEATHER_FIX`.
pub fn is_minixs_v2_1_2_or_newer(version: Option<&str>) -> bool {
    let Some(raw) = version.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let lower = raw.to_ascii_lowercase();
    if lower == "local" || lower == "dev" || lower.starts_with("source") {
        return true;
    }
    let stripped = lower.strip_prefix('v').unwrap_or(&lower);
    let numeric_head = stripped.split(['-', '+']).next().unwrap_or(stripped);
    let mut parts = numeric_head.split('.');
    if let (Some(major_str), Some(minor_str)) = (parts.next(), parts.next()) {
        if let (Ok(major), Ok(minor)) = (major_str.parse::<u32>(), minor_str.parse::<u32>()) {
            let patch = parts
                .next()
                .and_then(|p| p.parse::<u32>().ok())
                .unwrap_or(0);
            if (2..2000).contains(&major) {
                return (major, minor, patch) >= (2, 1, 2);
            }
        }
    }
    false
}

/// Returns `true` if `version` is `v2026.12.03.08` or newer (including `v2.*` or local/source
/// builds where Hardware RT DXR 1.1 is supported).
pub fn version_supports_hw_rt(version: &str) -> bool {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return false;
    }
    if is_minivi_v2_version(Some(trimmed)) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "local" || lower.starts_with("source") || lower == "dev" {
        return true;
    }
    let cleaned = lower.trim_start_matches('v');
    let parts: Vec<u32> = cleaned
        .split(['.', '-', '_'])
        .take(4)
        .filter_map(|p| p.parse::<u32>().ok())
        .collect();
    if parts.len() >= 4 {
        let tup = (parts[0], parts[1], parts[2], parts[3]);
        return tup >= (2026, 12, 3, 8);
    }
    false
}

/// Migrates a single `LaunchSettings` from legacy boolean `ray_tracing` to `ray_tracing_mode`
/// (`"off"` | `"sw"` | `"hw"`), keeping both fields in sync without clobbering explicit choices.
/// Returns `true` if any field was modified.
pub fn migrate_launch_settings_rt(
    settings: &mut LaunchSettings,
    prefer_hw_when_legacy_on: bool,
) -> bool {
    let before_mode = settings.ray_tracing_mode.clone();
    let before_bool = settings.ray_tracing;

    let resolved = match settings.ray_tracing_mode.trim().to_ascii_lowercase().as_str() {
        "hw" | "hardware" | "dxr" => "hw",
        "sw" | "software" => "sw",
        "off" | "none" => "off",
        _ => {
            if settings.ray_tracing {
                if prefer_hw_when_legacy_on {
                    "hw"
                } else {
                    "sw"
                }
            } else {
                "off"
            }
        }
    };
    settings.ray_tracing_mode = resolved.to_owned();
    settings.ray_tracing = resolved != "off";

    settings.ray_tracing_mode != before_mode || settings.ray_tracing != before_bool
}

/// Migrates `cfg.launch_settings` and every saved profile in `cfg.profiles` from legacy boolean
/// `ray_tracing` to 3-way `ray_tracing_mode` without breaking saved profiles.
pub fn migrate_config_rt_modes(cfg: &mut LauncherConfig, prefer_hw_when_legacy_on: bool) -> bool {
    let mut changed =
        migrate_launch_settings_rt(&mut cfg.launch_settings, prefer_hw_when_legacy_on);
    for p in &mut cfg.profiles {
        if migrate_launch_settings_rt(&mut p.settings, prefer_hw_when_legacy_on) {
            changed = true;
        }
    }
    changed
}

/// Returns `true` if `profile_id` is a protected built-in profile (`default`, `safe-8gb-16gb`,
/// `portwatch-lab`, `portwatch-lab-rt`) whose saved preset must never be overwritten by user edits.
pub fn is_builtin_profile_id(profile_id: &str) -> bool {
    profile_id == "default"
        || profile_id == "safe-8gb-16gb"
        || profile_id == "portwatch-lab"
        || profile_id == "portwatch-lab-rt"
}

/// Applies new launch settings to `cfg`:
/// - Always updates `cfg.launch_settings` so the active session uses the new settings.
/// - If the active profile is a custom profile, automatically saves the settings into it.
/// - Never overwrites locked specs on protected built-in profiles (`default`, `portwatch-lab`,
///   `portwatch-lab-rt`), except persisting the unlocked `fullscreen` preference on PortWatch Lab
///   presets so ultrawide users can stay in Windowed mode cleanly across Lab preset switches.
pub fn apply_launch_settings_to_config(cfg: &mut LauncherConfig, mut settings: LaunchSettings) {
    let mode = effective_ray_tracing_mode(&settings);
    settings.ray_tracing_mode = mode.to_owned();
    settings.ray_tracing = mode != "off";
    let ov_mode = effective_overlay_mode(&settings);
    settings.overlay_mode = ov_mode.to_owned();
    settings.stats_overlay = ov_mode != "off";
    settings.overlay_corner = normalize_overlay_corner(&settings.overlay_corner).to_owned();
    if settings.mfg_unlocker {
        settings.dlss_fg_backend = "streamline".to_owned();
    }
    cfg.launch_settings = settings.clone();
    cfg.auto_settings_applied = true;
    let active_pid = cfg.active_profile_id.clone();
    if !is_builtin_profile_id(&active_pid) {
        if let Some(p) = cfg.profiles.iter_mut().find(|p| p.id == active_pid) {
            p.settings = settings;
        }
    } else if active_pid == "portwatch-lab" || active_pid == "portwatch-lab-rt" {
        for p in &mut cfg.profiles {
            if p.id == "portwatch-lab" || p.id == "portwatch-lab-rt" {
                p.settings.fullscreen = settings.fullscreen;
            }
        }
    }
}

/// Overwrites an existing custom profile's saved settings with `cfg.launch_settings` (and
/// optionally renames it). Rejects protected built-in profiles (`default`, `portwatch-lab`,
/// `portwatch-lab-rt`).
pub fn update_custom_profile_in_config(
    cfg: &mut LauncherConfig,
    profile_id: &str,
    new_name: Option<&str>,
) -> std::result::Result<String, String> {
    if is_builtin_profile_id(profile_id) {
        return Err(
            "Built-in profiles (Default and PortWatch Lab) cannot be overwritten — update a custom profile or create a new one."
                .to_owned(),
        );
    }
    let cleaned_name = new_name.map(|n| n.trim()).filter(|n| !n.is_empty());
    let next_settings = cfg.launch_settings.clone();
    let Some(profile) = cfg.profiles.iter_mut().find(|p| p.id == profile_id) else {
        return Err("Custom profile not found.".to_owned());
    };
    if let Some(n) = cleaned_name {
        profile.name = n.to_owned();
    }
    profile.settings = next_settings;
    let final_name = profile.name.clone();
    cfg.active_profile_id = profile.id.clone();
    Ok(final_name)
}

/// Switches the active profile in `cfg` with non-destructive PortWatch Lab isolation:
/// - Entering a PortWatch Lab profile (`portwatch-lab` / `portwatch-lab-rt`) from a non-Lab
///   profile snapshots the user's current `active_profile_id` and `launch_settings` (never
///   mutating or deleting saved custom profiles or `mods\`).
/// - Switching between PortWatch Lab profiles preserves the unlocked `fullscreen` preference and
///   retains the original pre-Lab snapshot.
/// - Switching back from a PortWatch Lab profile to the previous profile immediately restores the
///   snapshotted settings verbatim (and switching to any other custom profile restores that
///   profile's untouched saved settings).
pub fn select_profile_in_config(
    cfg: &mut LauncherConfig,
    profile_id: &str,
) -> std::result::Result<(), String> {
    let prev_id = cfg.active_profile_id.clone();
    let prev_fullscreen = cfg.launch_settings.fullscreen;
    let was_lab = crate::hardware::is_portwatch_lab_profile(&prev_id);

    let mut found = cfg
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or_else(|| "Profile not found".to_owned())?;
    let target_is_lab = crate::hardware::is_portwatch_lab_profile(&found.id);

    if !was_lab && target_is_lab {
        cfg.pre_lab_profile_id = Some(prev_id);
        cfg.pre_lab_settings = Some(cfg.launch_settings.clone());
    } else if was_lab && target_is_lab {
        found.settings.fullscreen = prev_fullscreen;
    }

    if !target_is_lab {
        let restored = if cfg.pre_lab_profile_id.as_deref() == Some(found.id.as_str()) {
            cfg.pre_lab_settings.take()
        } else {
            cfg.pre_lab_settings = None;
            None
        };
        cfg.pre_lab_profile_id = None;
        cfg.active_profile_id = found.id;
        cfg.launch_settings = restored.unwrap_or(found.settings);
    } else {
        cfg.active_profile_id = found.id;
        cfg.launch_settings = found.settings;
    }
    Ok(())
}

/// Ensures built-in profiles (such as `portwatch-lab`) exist in `cfg.profiles` for both fresh
/// installs and existing users upgrading from older launcher versions, inheriting the user's
/// current input/storage preferences (`mouse_keyboard`, `cache_dir`, `data_dir`).
pub fn ensure_builtin_profiles(cfg: &mut LauncherConfig, mut builtin: LaunchProfile) -> bool {
    if cfg.profiles.iter().any(|p| p.id == builtin.id) {
        return false;
    }
    builtin.settings.mouse_keyboard = cfg.launch_settings.mouse_keyboard;
    builtin.settings.cache_dir = cfg.launch_settings.cache_dir.clone();
    builtin.settings.data_dir = cfg.launch_settings.data_dir.clone();
    let insert_at = cfg
        .profiles
        .iter()
        .position(|p| p.id == "default")
        .map(|i| i + 1)
        .unwrap_or(cfg.profiles.len());
    cfg.profiles.insert(insert_at, builtin);
    true
}

/// Repairs already-persisted built-in profiles in `config.json` on startup or build switch so
/// upgraded users never keep stale/broken defaults:
/// - `portwatch-lab` ("PortWatch Lab Report") must always use `ray_tracing: false` and
///   `ray_tracing_mode: "off"`.
/// - On MiniXS `v2.1+` (`is_minivi_v2_1_or_newer`), `safe-8gb-16gb` and `portwatch-lab-rt`
///   clear legacy hardcoded `stream_budget_mb` caps (`2500` / `2000` / `1600`) back to `None`
///   so MiniXS v2.1.0's built-in DXGI Auto Stream Budget manages VRAM dynamically.
/// - On older pre-2.1 builds (`v2.0.0`, `v2.0.1`), `safe-8gb-16gb` keeps `2000` and 8 GB
///   `portwatch-lab-rt` keeps `1600` as fallbacks.
pub fn reconcile_builtin_profiles_for_version(
    cfg: &mut LauncherConfig,
    is_low_8gb: bool,
    minivi_version: Option<&str>,
) -> bool {
    let mut changed = false;
    let use_auto_budget = is_minivi_v2_1_or_newer(minivi_version);

    for p in &mut cfg.profiles {
        if p.id == "portwatch-lab" {
            if p.settings.ray_tracing || p.settings.ray_tracing_mode != "off" {
                p.settings.ray_tracing = false;
                p.settings.ray_tracing_mode = "off".to_owned();
                changed = true;
            }
        } else if p.id == "portwatch-lab-rt" {
            if use_auto_budget {
                if matches!(p.settings.stream_budget_mb, Some(1600) | Some(2000) | Some(2500)) {
                    p.settings.stream_budget_mb = None;
                    changed = true;
                }
            } else if is_low_8gb
                && effective_ray_tracing_mode(&p.settings) == "hw"
                && p.settings.stream_budget_mb.is_none()
            {
                p.settings.stream_budget_mb = Some(1600);
                changed = true;
            }
        } else if p.id == "safe-8gb-16gb" {
            if p.settings.ray_tracing || p.settings.ray_tracing_mode != "off" {
                p.settings.ray_tracing = false;
                p.settings.ray_tracing_mode = "off".to_owned();
                changed = true;
            }
            if use_auto_budget {
                if matches!(p.settings.stream_budget_mb, Some(2000) | Some(2500)) {
                    p.settings.stream_budget_mb = None;
                    changed = true;
                }
                for legacy in ["--stream-budget 2500", "--stream-budget 2000"] {
                    if p.description.contains(legacy) {
                        p.description = p
                            .description
                            .replace(legacy, "Auto Stream Budget (DXGI Smart Memory)");
                        changed = true;
                    }
                }
            } else {
                if p.settings.stream_budget_mb.is_none() || p.settings.stream_budget_mb == Some(2500)
                {
                    p.settings.stream_budget_mb = Some(2000);
                    changed = true;
                }
                if p.description.contains("--stream-budget 2500") {
                    p.description = p
                        .description
                        .replace("--stream-budget 2500", "--stream-budget 2000");
                    changed = true;
                }
            }
        }
    }

    if cfg.active_profile_id == "portwatch-lab"
        && (cfg.launch_settings.ray_tracing || cfg.launch_settings.ray_tracing_mode != "off")
    {
        cfg.launch_settings.ray_tracing = false;
        cfg.launch_settings.ray_tracing_mode = "off".to_owned();
        changed = true;
    } else if cfg.active_profile_id == "portwatch-lab-rt" {
        if use_auto_budget {
            if matches!(
                cfg.launch_settings.stream_budget_mb,
                Some(1600) | Some(2000) | Some(2500)
            ) {
                cfg.launch_settings.stream_budget_mb = None;
                changed = true;
            }
        } else if is_low_8gb
            && effective_ray_tracing_mode(&cfg.launch_settings) == "hw"
            && cfg.launch_settings.stream_budget_mb.is_none()
        {
            cfg.launch_settings.stream_budget_mb = Some(1600);
            changed = true;
        }
    } else if cfg.active_profile_id == "safe-8gb-16gb" {
        if cfg.launch_settings.ray_tracing || cfg.launch_settings.ray_tracing_mode != "off" {
            cfg.launch_settings.ray_tracing = false;
            cfg.launch_settings.ray_tracing_mode = "off".to_owned();
            changed = true;
        }
        if use_auto_budget {
            if matches!(cfg.launch_settings.stream_budget_mb, Some(2000) | Some(2500)) {
                cfg.launch_settings.stream_budget_mb = None;
                changed = true;
            }
        } else if cfg.launch_settings.stream_budget_mb == Some(2500) {
            cfg.launch_settings.stream_budget_mb = Some(2000);
            changed = true;
        }
    }

    changed
}

pub fn reconcile_builtin_profiles(cfg: &mut LauncherConfig, is_low_8gb: bool) -> bool {
    reconcile_builtin_profiles_for_version(cfg, is_low_8gb, None)
}

/// Records `build_sha` as having completed shader warmup (capped to the 32 most recent builds).
pub fn record_warmed_build_sha(cfg: &mut LauncherConfig, build_sha: &str) -> bool {
    let sha = build_sha.trim();
    if sha.is_empty() {
        return false;
    }
    if cfg
        .warmed_build_shas
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(sha))
    {
        return false;
    }
    cfg.warmed_build_shas.insert(0, sha.to_owned());
    cfg.warmed_build_shas.truncate(32);
    true
}

pub fn linux_launcher_data_dir(xdg_data_home: Option<&str>, home: Option<&str>) -> PathBuf {
    if let Some(xdg) = xdg_data_home.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(xdg).join("minixs-launcher");
    }
    if let Some(h) = home.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(h)
            .join(".local")
            .join("share")
            .join("minixs-launcher");
    }
    std::env::temp_dir().join("minixs-launcher")
}

pub fn linux_victory_home(runner: &crate::wine::LinuxRunnerConfig) -> Option<PathBuf> {
    crate::wine::resolve_local_appdata(runner).map(|p| p.join("victory"))
}

/// Returns `%LOCALAPPDATA%\minivi-launcher` (Windows) or `$XDG_DATA_HOME/minixs-launcher` (Linux).
pub fn launcher_data_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("MINIVI_LAUNCHER_HOME") {
        if !override_dir.trim().is_empty() {
            return PathBuf::from(override_dir);
        }
    }
    #[cfg(not(windows))]
    {
        let xdg = std::env::var("XDG_DATA_HOME").ok();
        let home = std::env::var("HOME").ok();
        linux_launcher_data_dir(xdg.as_deref(), home.as_deref())
    }
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("minivi-launcher")
    }
}

/// Returns the canonical shared MiniVI cache/saves/SDK/logs directory:
/// `%LOCALAPPDATA%\victory` on Windows, or `<prefix>/drive_c/users/<user>/AppData/Local/victory`
/// on Linux (respecting `VICTORY_HOME`), per Androtim/MiniXS PR #286.
pub fn victory_home_dir() -> PathBuf {
    if let Ok(home) = std::env::var("VICTORY_HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home);
        }
    }
    #[cfg(not(windows))]
    {
        linux_victory_home(&crate::wine::active_runner())
            .unwrap_or_else(|| launcher_data_dir().join("no-prefix").join("victory"))
    }
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("victory")
    }
}

/// Returns the MiniXS v2.0+ runtime home directory:
/// `%LOCALAPPDATA%\larp` (respecting `LARP_HOME`), where MiniXS v2.0+ writes its
/// `cache\pipelines\blobs-*\warm-manifest-v1.bin` shader/pipeline cache and `logs\`.
pub fn larp_home_dir() -> PathBuf {
    if let Ok(home) = std::env::var("LARP_HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home);
        }
    }
    #[cfg(not(windows))]
    if let Some(local) = crate::wine::resolve_local_appdata(&crate::wine::active_runner()) {
        return local.join("larp");
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("larp")
}

/// Derives the sibling `larp` home directory for a given `runtime_home` (e.g.
/// `<root>\victory` -> `<root>\larp`), allowing both real `%LOCALAPPDATA%` layouts and
/// tempdir-based unit tests to locate MiniXS v2.0+ `larp\` paths cleanly.
pub fn larp_home_for_runtime_home(runtime_home: &Path) -> Option<PathBuf> {
    if runtime_home
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("larp"))
    {
        return Some(runtime_home.to_path_buf());
    }
    runtime_home.parent().map(|p| p.join("larp"))
}

/// Returns the canonical default legacy cache directory (`%LOCALAPPDATA%\victory\cache`).
pub fn default_cache_dir(runtime_home: &Path) -> PathBuf {
    runtime_home.join("cache")
}

/// Returns the canonical default cache directory for the active MiniXS generation:
/// - MiniXS v2.0+ (`is_v2_build == true`): `%LOCALAPPDATA%\larp\cache`
/// - Legacy v1 (`is_v2_build == false`): `%LOCALAPPDATA%\victory\cache`
pub fn default_cache_dir_for_version(runtime_home: &Path, is_v2_build: bool) -> PathBuf {
    if is_v2_build {
        if let Some(larp) = larp_home_for_runtime_home(runtime_home) {
            return larp.join("cache");
        }
    }
    default_cache_dir(runtime_home)
}

/// Returns `Some(%LOCALAPPDATA%\victory\cache)` only when running a v2.0+ build and a non-empty
/// legacy v1 `victory\cache` directory still exists on disk for optional cleanup.
pub fn existing_legacy_victory_cache_dir(
    runtime_home: &Path,
    is_v2_build: bool,
) -> Option<PathBuf> {
    if !is_v2_build {
        return None;
    }
    let legacy = default_cache_dir(runtime_home);
    let v2 = default_cache_dir_for_version(runtime_home, true);
    if legacy == v2 || !legacy.is_dir() || crate::mods::is_symlink_or_reparse_point(&legacy) {
        return None;
    }
    let has_any = std::fs::read_dir(&legacy)
        .ok()
        .and_then(|mut it| it.next())
        .is_some();
    has_any.then_some(legacy)
}

fn is_known_cache_entry_name(name: &str, is_dir: bool) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if is_dir {
        matches!(
            lower.as_str(),
            "shaders" | "pipelines" | "textures" | "blobs" | "dxil" | "pso"
        ) || lower.starts_with("blobs-")
            || lower.starts_with("shaders-")
            || lower.starts_with("pipelines-")
    } else {
        lower.starts_with("warm-manifest-")
            || lower.ends_with(".bin")
            || lower.ends_with(".cache")
            || lower.ends_with(".dxbc")
            || lower.ends_with(".dxil")
            || lower.ends_with(".pso")
            || lower == "early-pipelines.txt"
    }
}

/// Safely clears shader/pipeline cache entries inside `cache_dir` without ever removing arbitrary
/// user folders, symlinks/junctions, system directories, or browser profiles.
pub fn clear_cache_contents_safely(cache_dir: &Path, is_custom_override: bool) -> Result<usize> {
    if crate::mods::has_parent_traversal(cache_dir) {
        anyhow::bail!("Refusing cache path containing '..' traversal.");
    }
    if !cache_dir.exists() {
        return Ok(0);
    }
    if crate::mods::is_symlink_or_reparse_point(cache_dir) || !cache_dir.is_dir() {
        anyhow::bail!("Refusing to clear non-directory or symlinked cache path.");
    }
    let canon = std::fs::canonicalize(cache_dir)
        .with_context(|| format!("resolving cache path {}", cache_dir.display()))?;
    let Some(parent) = canon.parent() else {
        anyhow::bail!("Refusing to clear filesystem root.");
    };
    if parent.parent().is_none() {
        anyhow::bail!("Refusing to clear top-level directory.");
    }
    if canon.join("MicrosoftGame.Config").is_file() || canon.join("MicrosoftGame.config").is_file() {
        anyhow::bail!("Refusing to clear a game install directory.");
    }
    let norm = canon
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    for bad in [
        r"\google\chrome",
        r"\microsoft\edge",
        r"\mozilla\firefox",
        r"\windows\",
        r"\program files",
    ] {
        if norm.contains(bad) {
            anyhow::bail!("Refusing to clear protected system or browser directory.");
        }
    }

    if !is_custom_override {
        let leaf_ok = canon
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("cache"));
        let parent_ok = parent
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("larp") || n.eq_ignore_ascii_case("victory"));
        if !leaf_ok || !parent_ok {
            anyhow::bail!("Refusing to clear unexpected default cache directory.");
        }
    }

    let mut removed = 0usize;
    let entries = std::fs::read_dir(&canon)
        .with_context(|| format!("reading cache directory {}", canon.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if crate::mods::is_symlink_or_reparse_point(&path) {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let is_dir = meta.file_type().is_dir();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_known_cache_entry_name(name, is_dir) {
            continue;
        }
        if is_dir {
            std::fs::remove_dir_all(&path)
                .with_context(|| format!("clearing cache folder {}", path.display()))?;
            removed += 1;
        } else if meta.file_type().is_file() {
            std::fs::remove_file(&path)
                .with_context(|| format!("removing cache file {}", path.display()))?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// Returns the canonical default saves/data directory (`%LOCALAPPDATA%\victory\data`).
pub fn default_data_dir(runtime_home: &Path) -> PathBuf {
    runtime_home.join("data")
}

/// Resolves the active cache directory (`settings.cache_dir` or `%LOCALAPPDATA%\victory\cache`).
pub fn resolve_cache_dir(runtime_home: &Path, settings: &LaunchSettings) -> PathBuf {
    settings
        .cache_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| default_cache_dir(runtime_home))
}

/// Resolves all candidate shader/pipeline cache directories to inspect when determining cache warmth:
/// - If `settings.cache_dir` is set, returns `[custom_cache_dir]`.
/// - Otherwise returns MiniXS v2.0+ `%LOCALAPPDATA%\larp\cache` (primary) followed by legacy v1
///   `%LOCALAPPDATA%\victory\cache` (fallback).
pub fn resolve_cache_dirs(runtime_home: &Path, settings: &LaunchSettings) -> Vec<PathBuf> {
    if let Some(custom) = settings
        .cache_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return vec![PathBuf::from(custom)];
    }
    let mut dirs = Vec::new();
    if let Some(sibling_larp) = larp_home_for_runtime_home(runtime_home) {
        let larp_cache = sibling_larp.join("cache");
        dirs.push(larp_cache);
    }
    let legacy_cache = default_cache_dir(runtime_home);
    if !dirs.iter().any(|d| d == &legacy_cache) {
        dirs.push(legacy_cache);
    }
    dirs
}

/// Minimum translated shader files required (alongside at least one compiled pipeline file) to
/// consider an unrecorded build's cache already warm (prevents partial caches from other forks or
/// short crashed runs from falsely skipping first-run shader warmup).
pub const MIN_WARM_SHADER_FILES: usize = 1000;

fn count_files_up_to(root: &Path, depth: u8, limit: usize) -> usize {
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    let mut count = 0usize;
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_file() {
            count += 1;
            if count >= limit {
                return count;
            }
        } else if ft.is_dir() && depth > 0 {
            count += count_files_up_to(&entry.path(), depth - 1, limit.saturating_sub(count));
            if count >= limit {
                return count;
            }
        }
    }
    count
}

fn dir_has_warm_manifest_file(dir: &Path) -> bool {
    let exact = dir.join("warm-manifest-v1.bin");
    if exact.is_file() && std::fs::metadata(&exact).is_ok_and(|m| m.len() > 0) {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("warm-manifest-")
            && lower.ends_with(".bin")
            && entry.metadata().is_ok_and(|m| m.len() > 0)
        {
            return true;
        }
    }
    false
}

/// Checks whether `<cache_dir>` already contains a MiniXS warm manifest file
/// (`warm-manifest-v1.bin` or any `warm-manifest-*.bin` in the cache root, `pipelines/`,
/// `pipelines/blobs-*/` [MiniXS v2.0+ layout], or `shaders/`), indicating MiniXS already
/// warmed this cache directory.
pub fn has_warm_manifest(cache_dir: &Path) -> bool {
    let pipelines_dir = cache_dir.join("pipelines");
    for dir in [
        cache_dir.to_path_buf(),
        pipelines_dir.clone(),
        cache_dir.join("shaders"),
    ] {
        if dir_has_warm_manifest_file(&dir) {
            return true;
        }
    }

    // MiniXS v2.0+ stores compiled pipeline blobs and `warm-manifest-v1.bin` one level deeper
    // under `cache/pipelines/blobs-<target>/warm-manifest-v1.bin`.
    if let Ok(entries) = std::fs::read_dir(&pipelines_dir) {
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() || !ft.is_dir() {
                continue;
            }
            let path = entry.path();
            if dir_has_warm_manifest_file(&path) {
                return true;
            }
        }
    }
    false
}

/// Counts cached pipeline blob files inside `<cache_dir>/pipelines/blobs-*` (MiniXS v2.0+ layout).
pub fn count_pipeline_blob_files(cache_dir: &Path, limit: usize) -> usize {
    let pipelines_dir = cache_dir.join("pipelines");
    let Ok(entries) = std::fs::read_dir(&pipelines_dir) else {
        return 0;
    };
    let mut total = 0usize;
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() || !ft.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let lower = name.to_string_lossy().to_ascii_lowercase();
        if !lower.starts_with("blobs-") {
            continue;
        }
        total += count_files_up_to(&entry.path(), 2, limit.saturating_sub(total));
        if total >= limit {
            return total;
        }
    }
    total
}

/// Returns `true` when the shader/pipeline cache for the active build needs one-time warmup.
///
/// Checks BOTH `%LOCALAPPDATA%\larp\cache` (MiniXS v2.0+ primary) and
/// `%LOCALAPPDATA%\victory\cache` (legacy v1 fallback), or `settings.cache_dir` if customized.
///
/// Treats the cache as already warm when ANY of the following hold:
/// 1. MiniXS wrote a non-empty `warm-manifest-v1.bin` (`warm-manifest-*.bin`) in the cache root,
///    `pipelines/`, `pipelines/blobs-*/`, or `shaders/`.
/// 2. The cache already holds `>= 1,000` translated shaders AND `> 0` compiled pipelines (including
///    files inside `pipelines/blobs-*`).
/// 3. The active build's SHA-256 is recorded in `warmed_build_shas` and the cache is non-empty.
pub fn is_shader_cache_cold_for_build(
    runtime_home: &Path,
    settings: &LaunchSettings,
    build_sha: Option<&str>,
    warmed_build_shas: &[String],
) -> bool {
    let cache_dirs = resolve_cache_dirs(runtime_home, settings);

    // 1. Existing MiniXS warm manifest (`warm-manifest-v1.bin` including `pipelines/blobs-*`) always counts as warm.
    for cache_dir in &cache_dirs {
        if has_warm_manifest(cache_dir) {
            return false;
        }
    }

    let mut shader_files = 0usize;
    let mut pipeline_files = 0usize;
    for cache_dir in &cache_dirs {
        let shaders_dir = cache_dir.join("shaders");
        let pipelines_dir = cache_dir.join("pipelines");
        if shaders_dir.is_dir() && shader_files < MIN_WARM_SHADER_FILES {
            shader_files += count_files_up_to(
                &shaders_dir,
                2,
                MIN_WARM_SHADER_FILES.saturating_sub(shader_files),
            );
        }
        if pipelines_dir.is_dir() && pipeline_files < 10 {
            // Depth 3 covers `pipelines/blobs-<target>/<sub...>/<blob>` cleanly.
            pipeline_files += count_files_up_to(&pipelines_dir, 3, 10usize.saturating_sub(pipeline_files));
        }
    }

    // Completely empty shader + pipeline cache (with no warm manifest) is always cold.
    if shader_files == 0 && pipeline_files == 0 {
        return true;
    }

    // 2. Populated cache (>= 1,000 translated shaders + > 0 compiled pipelines) is already warm
    //    so users never re-enter a 5-minute warmup loop on every relaunch.
    if shader_files >= MIN_WARM_SHADER_FILES && pipeline_files > 0 {
        return false;
    }

    // 3. Previously warmed / cleanly played build SHA with non-empty cache is warm.
    if let Some(sha) = build_sha.map(str::trim).filter(|s| !s.is_empty()) {
        if warmed_build_shas
            .iter()
            .any(|recorded| recorded.eq_ignore_ascii_case(sha))
        {
            return false;
        }
    }

    true
}

/// Decides whether Play should auto-run the legacy v1 2-step `shaders <title_dir>` -> `warm --used`
/// warmup before launching the game.
///
/// MiniXS v2.0+ (`is_minivi_v2_version`) compiles and caches GPU pipelines automatically on demand
/// into `%LOCALAPPDATA%\larp\cache\pipelines\blobs-*` (and its `shaders` subcommand is an offline
/// diagnostic tool that does not populate the disk pipeline cache), so v2.0+ builds MUST NEVER
/// auto-run the legacy v1 2-step warmup.
pub fn should_auto_run_v1_shader_warmup(
    runtime_home: &Path,
    settings: &LaunchSettings,
    build_version: &str,
    build_sha: Option<&str>,
    warmed_build_shas: &[String],
) -> bool {
    if is_minivi_v2_version(Some(build_version)) {
        return false;
    }
    settings.auto_preload_first_run
        && !settings.preload_before_launch
        && is_shader_cache_cold_for_build(runtime_home, settings, build_sha, warmed_build_shas)
}

/// Returns `true` when the shader cache directory (`<cache_dir>\shaders`) is missing, empty,
/// or sparsely populated without a completed warmup record.
pub fn is_shader_cache_cold(runtime_home: &Path, settings: &LaunchSettings) -> bool {
    is_shader_cache_cold_for_build(runtime_home, settings, None, &[])
}

/// Resolves the active saves/data directory (`settings.data_dir` or `%LOCALAPPDATA%\victory\data`).
pub fn resolve_data_dir(runtime_home: &Path, settings: &LaunchSettings) -> PathBuf {
    settings
        .data_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| default_data_dir(runtime_home))
}

/// Builds environment variables for cache/save folder routing (`VICTORY_CACHE_DIR` / `LARP_CACHE_DIR`,
/// `VICTORY_DATA_DIR` / `LARP_DATA_DIR`).
/// Always sets both `VICTORY_DATA_DIR` and `LARP_DATA_DIR` to the resolved saves folder (defaulting
/// to `%LOCALAPPDATA%\victory\data`) so saves work seamlessly across MiniVI v1 and v2.0.
pub fn build_storage_env(runtime_home: &Path, settings: &LaunchSettings) -> Vec<(String, String)> {
    let mut env = Vec::new();
    let data_dir = resolve_data_dir(runtime_home, settings);
    let data_str = data_dir.to_string_lossy().into_owned();
    env.push(("VICTORY_DATA_DIR".to_owned(), data_str.clone()));
    env.push(("LARP_DATA_DIR".to_owned(), data_str));
    if let Some(cache) = settings
        .cache_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        env.push(("VICTORY_CACHE_DIR".to_owned(), cache.to_owned()));
        env.push(("LARP_CACHE_DIR".to_owned(), cache.to_owned()));
    }
    env
}

/// Exit code `MiniVI.exe` returns when it needs a silent launcher-managed restart after
/// finishing first-launch setup (avoiding spawning a visible black CMD console window).
pub const SILENT_RESTART_EXIT_CODE: i32 = 75;

/// Filename used by MiniXS v2.1.2-rc.5+ (`LARP_LAUNCHER_SYNC=1` / `LARP_F10_SYNC_PATH`) to
/// report settings actively edited in the in-game F10 overlay back to the launcher.
pub const F10_SYNC_FILENAME: &str = "f10-sync.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F10SyncFile {
    pub version: u32,
    #[serde(default)]
    pub updated_unix_ms: u64,
    #[serde(default)]
    pub changes: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F10SettingsSyncedPayload {
    pub settings: LaunchSettings,
    pub changed_keys: Vec<String>,
    pub active_profile_id: String,
}

/// Resolves the host path of `f10-sync.json` inside the active data directory.
pub fn f10_sync_file_path(runtime_home: &Path, settings: &LaunchSettings) -> PathBuf {
    resolve_data_dir(runtime_home, settings).join(F10_SYNC_FILENAME)
}

/// Returns `true` if the user explicitly set `LARP_LAUNCHER_SYNC=0` in enabled `extra_vars`.
pub fn has_explicit_launcher_sync_disabled(settings: &LaunchSettings) -> bool {
    settings.extra_vars.iter().any(|ov| {
        if !ov.enabled {
            return false;
        }
        normalize_env_override(&ov.key, &ov.value).is_some_and(|(k, v)| {
            k.eq_ignore_ascii_case("LARP_LAUNCHER_SYNC") && v.trim() == "0"
        })
    })
}

/// Returns `true` if `settings.extra_vars` contains an enabled, non-empty override for `target_key`
/// so explicit user overrides in Extra Env Vars always take precedence over typed toggles.
pub fn has_extra_var_key(settings: &LaunchSettings, target_key: &str) -> bool {
    settings.extra_vars.iter().any(|ov| {
        if !ov.enabled {
            return false;
        }
        normalize_env_override(&ov.key, &ov.value)
            .is_some_and(|(k, v)| !v.trim().is_empty() && k.eq_ignore_ascii_case(target_key))
    })
}

/// Applies F10 in-game `changes` onto `settings`, returning the list of keys that actually updated
/// `settings`. Unknown keys and unsupported values are safely ignored.
pub fn apply_f10_sync_changes(
    settings: &mut LaunchSettings,
    changes: &std::collections::BTreeMap<String, String>,
) -> Vec<String> {
    let mut changed_keys: Vec<String> = Vec::new();

    // 1. Apply `console` first so `resolution` maps against the newly selected console profile.
    if let Some(raw_console) = changes.get("console") {
        let v = raw_console.trim().to_ascii_lowercase();
        if matches!(v.as_str(), "series-s" | "series-x") && settings.console_profile != v {
            settings.console_profile = v;
            changed_keys.push("console".to_owned());
        }
    }

    for (key, raw_val) in changes {
        let k = key.trim().to_ascii_lowercase();
        let v = raw_val.trim().to_ascii_lowercase();
        match k.as_str() {
            "console" => {} // Already handled first
            "resolution" => {
                if settings.console_profile == "series-x" {
                    let mapped = match v.as_str() {
                        "3840x2160" | "4k" => Some("4k"),
                        "2560x1440" | "1440" | "1440p" => Some("1440"),
                        "1920x1080" | "1080" | "1080p" => Some("1080"),
                        "default" | "native" => Some("native"),
                        _ => None, // Leave unknown custom ultrawide WxH untouched
                    };
                    if let Some(res) = mapped {
                        if settings.resolution != res {
                            settings.resolution = res.to_owned();
                            changed_keys.push("resolution".to_owned());
                        }
                    }
                } else {
                    let mapped = match v.as_str() {
                        "1920x1080" | "1080" | "1080p" => Some("1080"),
                        "1664x936" | "1600x900" | "900" | "900p" => Some("900"),
                        "1280x720" | "720" | "720p" => Some("720"),
                        "2560x1440" | "1440" | "1440p" => Some("1440"),
                        "default" | "native" => Some("native"),
                        _ => None,
                    };
                    if let Some(res) = mapped {
                        if settings.series_s_res != res {
                            settings.series_s_res = res.to_owned();
                            changed_keys.push("resolution".to_owned());
                        }
                    }
                }
            }
            "upscaler" => {
                if matches!(v.as_str(), "dlss" | "fsr" | "off") && settings.upscaler != v {
                    settings.upscaler = v;
                    changed_keys.push("upscaler".to_owned());
                }
            }
            "upscaler_mode" => {
                let mapped = match v.as_str() {
                    "native" | "dlaa" => Some("dlaa"),
                    "ultra quality" | "ultra-quality" => Some("ultra-quality"),
                    "quality" => Some("quality"),
                    "balanced" => Some("balanced"),
                    "performance" => Some("performance"),
                    "ultra performance" | "ultra-performance" => Some("ultra-performance"),
                    _ => None,
                };
                if let Some(mode) = mapped {
                    if settings.dlss_mode != mode {
                        settings.dlss_mode = mode.to_owned();
                        changed_keys.push("upscaler_mode".to_owned());
                    }
                }
            }
            "frame_generation" => {
                let mapped = match v.as_str() {
                    "off" | "default" => Some("off"),
                    "2x" => Some("2x"),
                    "3x" => Some("3x"),
                    "4x" => Some("4x"),
                    _ => None,
                };
                if let Some(fg) = mapped {
                    if settings.frame_gen != fg {
                        settings.frame_gen = fg.to_owned();
                        changed_keys.push("frame_generation".to_owned());
                    }
                }
            }
            "frame_generator" => {
                let mapped = match v.as_str() {
                    "dlss" => Some("dlss"),
                    "fsr" => Some("fsr"),
                    "xess" => Some("xess"),
                    "default" | "auto" => Some("auto"),
                    _ => None,
                };
                if let Some(fg_type) = mapped {
                    if settings.frame_gen_type != fg_type {
                        settings.frame_gen_type = fg_type.to_owned();
                        changed_keys.push("frame_generator".to_owned());
                    }
                }
            }
            "frame_rate" => {
                let parsed = if v == "default" {
                    Some(1000u32)
                } else {
                    v.parse::<u32>().ok().map(|n| n.clamp(1, 1000))
                };
                if let Some(fps) = parsed {
                    if settings.fps_limit != fps {
                        settings.fps_limit = fps;
                        changed_keys.push("frame_rate".to_owned());
                    }
                }
            }
            "display_mode" => {
                let mapped = match v.as_str() {
                    "borderless" | "fullscreen" => Some(true),
                    "windowed" => Some(false),
                    _ => None,
                };
                if let Some(fs) = mapped {
                    if settings.fullscreen != fs {
                        settings.fullscreen = fs;
                        changed_keys.push("display_mode".to_owned());
                    }
                }
            }
            "hdr" => {
                let mapped = match v.as_str() {
                    "1" | "true" | "on" => Some(true),
                    "0" | "false" | "off" => Some(false),
                    _ => None,
                };
                if let Some(hdr) = mapped {
                    if settings.hdr != hdr {
                        settings.hdr = hdr;
                        changed_keys.push("hdr".to_owned());
                    }
                }
            }
            "perf_overlay" => {
                let mapped = match v.as_str() {
                    "0" | "off" => Some(("off", false)),
                    "1" | "full" | "on" => Some(("full", true)),
                    "mini" => Some(("mini", true)),
                    _ => None,
                };
                if let Some((mode, enabled)) = mapped {
                    if effective_overlay_mode(settings) != mode || settings.stats_overlay != enabled
                    {
                        settings.overlay_mode = mode.to_owned();
                        settings.stats_overlay = enabled;
                        changed_keys.push("perf_overlay".to_owned());
                    }
                }
            }
            "perf_overlay_corner" => {
                let mapped = match v.as_str() {
                    "top-left" | "tl" => Some("tl"),
                    "top-right" | "tr" => Some("tr"),
                    "bottom-left" | "bl" => Some("bl"),
                    "bottom-right" | "br" => Some("br"),
                    _ => None,
                };
                if let Some(corner) = mapped {
                    if normalize_overlay_corner(&settings.overlay_corner) != corner {
                        settings.overlay_corner = corner.to_owned();
                        changed_keys.push("perf_overlay_corner".to_owned());
                    }
                }
            }
            "mfg_unlocker" => {
                let mapped = match v.as_str() {
                    "1" | "true" | "on" => Some(true),
                    "0" | "false" | "off" => Some(false),
                    _ => None,
                };
                if let Some(on) = mapped {
                    if settings.mfg_unlocker != on {
                        settings.mfg_unlocker = on;
                        if on {
                            settings.dlss_fg_backend = "streamline".to_owned();
                        }
                        changed_keys.push("mfg_unlocker".to_owned());
                    }
                }
            }
            "stream_budget" => {
                let parsed: Option<Option<u32>> = if v.is_empty() || v == "auto" || v == "default" {
                    Some(None)
                } else {
                    v.parse::<u32>()
                        .ok()
                        .filter(|&n| n > 0)
                        .map(Some)
                };
                if let Some(budget) = parsed {
                    if settings.stream_budget_mb != budget {
                        settings.stream_budget_mb = budget;
                        changed_keys.push("stream_budget".to_owned());
                    }
                }
            }
            "controls" => {
                let mapped = match v.as_str() {
                    "mnk" => Some(true),
                    "pad" | "controller" => Some(false),
                    _ => None,
                };
                if let Some(mnk) = mapped {
                    if settings.mouse_keyboard != mnk {
                        settings.mouse_keyboard = mnk;
                        changed_keys.push("controls".to_owned());
                    }
                }
            }
            "weather_fix" => {
                let mapped = match v.as_str() {
                    "1" | "true" | "on" => Some(true),
                    "0" | "false" | "off" => Some(false),
                    _ => None,
                };
                if let Some(on) = mapped {
                    if settings.weather_fix != on {
                        settings.weather_fix = on;
                        changed_keys.push("weather_fix".to_owned());
                    }
                }
            }
            "fg_backend" => {
                let mapped = match v.as_str() {
                    "auto" | "default" | "" => Some("auto"),
                    "ngx" => Some("ngx"),
                    "streamline" => Some("streamline"),
                    _ => None,
                };
                if let Some(backend) = mapped {
                    if !settings.dlss_fg_backend.eq_ignore_ascii_case(backend) {
                        settings.dlss_fg_backend = backend.to_owned();
                        changed_keys.push("fg_backend".to_owned());
                    }
                }
            }
            "fsr_version" => {
                let mapped = match v.as_str() {
                    "" | "default" | "auto" => Some("auto"),
                    "3.1" => Some("3.1"),
                    "4.0" => Some("4.0"),
                    _ => None,
                };
                if let Some(ver) = mapped {
                    if !settings.fsr_version.eq_ignore_ascii_case(ver) {
                        settings.fsr_version = ver.to_owned();
                        changed_keys.push("fsr_version".to_owned());
                    }
                }
            }
            "fsr_fg_version" => {
                let mapped = match v.as_str() {
                    "" | "default" | "auto" => Some("auto"),
                    "3.1" => Some("3.1"),
                    "4.0" => Some("4.0"),
                    _ => None,
                };
                if let Some(ver) = mapped {
                    if !settings.fsr_fg_version.eq_ignore_ascii_case(ver) {
                        settings.fsr_fg_version = ver.to_owned();
                        changed_keys.push("fsr_fg_version".to_owned());
                    }
                }
            }
            "reflex_sleep" => {
                let mapped = match v.as_str() {
                    "1" | "true" | "on" => Some(true),
                    "0" | "false" | "off" => Some(false),
                    _ => None,
                };
                if let Some(on) = mapped {
                    if settings.reflex_sleep != on {
                        settings.reflex_sleep = on;
                        changed_keys.push("reflex_sleep".to_owned());
                    }
                }
            }
            "keyboard_layout" => {
                let mapped = match v.as_str() {
                    "" | "default" | "auto" => Some("auto"),
                    "qwerty" => Some("qwerty"),
                    "azerty" => Some("azerty"),
                    "qwertz" => Some("qwertz"),
                    _ => None,
                };
                if let Some(layout) = mapped {
                    if normalize_keyboard_layout(&settings.keyboard_layout) != layout {
                        settings.keyboard_layout = layout.to_owned();
                        changed_keys.push("keyboard_layout".to_owned());
                    }
                }
            }
            "scroll_scope_zoom" => {
                let mapped = match v.as_str() {
                    "1" | "true" | "on" => Some(true),
                    "0" | "false" | "off" => Some(false),
                    _ => None,
                };
                if let Some(on) = mapped {
                    if settings.scroll_scope_zoom != Some(on) {
                        settings.scroll_scope_zoom = Some(on);
                        changed_keys.push("scroll_scope_zoom".to_owned());
                    }
                }
            }
            "fov_third_on_foot" => {
                if let Some(fov) = parse_f10_fov_value(&v) {
                    if normalize_fov_override(settings.fov_third_on_foot) != fov {
                        settings.fov_third_on_foot = fov;
                        changed_keys.push("fov_third_on_foot".to_owned());
                    }
                }
            }
            "fov_third_vehicle" => {
                if let Some(fov) = parse_f10_fov_value(&v) {
                    if normalize_fov_override(settings.fov_third_vehicle) != fov {
                        settings.fov_third_vehicle = fov;
                        changed_keys.push("fov_third_vehicle".to_owned());
                    }
                }
            }
            "fov_first_on_foot" => {
                if let Some(fov) = parse_f10_fov_value(&v) {
                    if normalize_fov_override(settings.fov_first_on_foot) != fov {
                        settings.fov_first_on_foot = fov;
                        changed_keys.push("fov_first_on_foot".to_owned());
                    }
                }
            }
            "fov_first_vehicle" => {
                if let Some(fov) = parse_f10_fov_value(&v) {
                    if normalize_fov_override(settings.fov_first_vehicle) != fov {
                        settings.fov_first_vehicle = fov;
                        changed_keys.push("fov_first_vehicle".to_owned());
                    }
                }
            }
            _ => {}
        }
    }

    changed_keys
}

/// Consumes `sync_path` (`f10-sync.json`), applies valid changes into `cfg` (skipping locked
/// PortWatch Lab presets), and deletes the consumed file.
pub fn consume_f10_sync_file(
    sync_path: &Path,
    cfg: &mut LauncherConfig,
) -> Result<Option<F10SettingsSyncedPayload>> {
    if !sync_path.is_file() {
        return Ok(None);
    }
    let raw = match std::fs::read_to_string(sync_path) {
        Ok(s) => s,
        Err(_) => return Ok(None),
    };
    let parsed: F10SyncFile = match serde_json::from_str(&raw) {
        Ok(p) => p,
        Err(_) => {
            let _ = std::fs::remove_file(sync_path);
            return Ok(None);
        }
    };
    let _ = std::fs::remove_file(sync_path);
    if parsed.version != 1 || parsed.changes.is_empty() {
        return Ok(None);
    }
    // Preserve strict PortWatch Lab compliance: never mutate locked Lab presets from F10 edits.
    if crate::hardware::is_portwatch_lab_profile(&cfg.active_profile_id) {
        return Ok(None);
    }

    let mut next_settings = cfg.launch_settings.clone();
    let changed_keys = apply_f10_sync_changes(&mut next_settings, &parsed.changes);
    if changed_keys.is_empty() {
        return Ok(None);
    }
    apply_launch_settings_to_config(cfg, next_settings);
    Ok(Some(F10SettingsSyncedPayload {
        settings: cfg.launch_settings.clone(),
        changed_keys,
        active_profile_id: cfg.active_profile_id.clone(),
    }))
}

/// Builds environment variables for launching `MiniVI.exe` during Play:
/// includes storage routing (`VICTORY_DATA_DIR`, optional `VICTORY_CACHE_DIR`), F10 two-way sync
/// (`LARP_LAUNCHER_SYNC=1`, `LARP_F10_SYNC_PATH`), plus `VICTORY_NO_CONSOLE=1` and
/// `VICTORY_RESTART_EXIT_CODE=75` for silent first-launch restarts.
pub fn build_play_env(runtime_home: &Path, settings: &LaunchSettings) -> Vec<(String, String)> {
    let mut env = build_storage_env(runtime_home, settings);
    let shots_dir = crate::screenshots::screenshots_dir(runtime_home);
    env.push((
        "LARP_SCREENSHOT_DIR".to_owned(),
        shots_dir.to_string_lossy().into_owned(),
    ));
    if !has_explicit_launcher_sync_disabled(settings) {
        let sync_path = f10_sync_file_path(runtime_home, settings);
        env.push(("LARP_LAUNCHER_SYNC".to_owned(), "1".to_owned()));
        env.push((
            "LARP_F10_SYNC_PATH".to_owned(),
            sync_path.to_string_lossy().into_owned(),
        ));
    }
    let restart_code = SILENT_RESTART_EXIT_CODE.to_string();
    env.push(("VICTORY_NO_CONSOLE".to_owned(), "1".to_owned()));
    env.push(("LARP_NO_CONSOLE".to_owned(), "1".to_owned()));
    env.push(("VICTORY_RESTART_EXIT_CODE".to_owned(), restart_code.clone()));
    env.push(("LARP_RESTART_EXIT_CODE".to_owned(), restart_code));
    let preload_threads = normalize_preload_threads(&settings.preload_threads);
    if preload_threads != "auto" {
        env.push(("LARP_PRELOAD_THREADS".to_owned(), preload_threads.to_owned()));
    }
    env
}

fn inspect_folder_activity(root: &Path, depth: u8) -> (u64, usize) {
    let mut newest = std::fs::metadata(root)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut files = 0usize;

    if depth == 0 {
        return (newest, files);
    }

    let Ok(entries) = std::fs::read_dir(root) else {
        return (newest, files);
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_dir() {
            let (sub_newest, sub_files) = inspect_folder_activity(&path, depth - 1);
            newest = newest.max(sub_newest);
            files += sub_files;
        } else if ft.is_file() {
            files += 1;
            if let Ok(meta) = entry.metadata() {
                if let Ok(mtime) = meta.modified() {
                    if let Ok(secs) = mtime.duration_since(std::time::UNIX_EPOCH) {
                        newest = newest.max(secs.as_secs());
                    }
                }
            }
        }
    }
    (newest, files)
}

fn format_save_folder_label(name: &str, is_default: bool, is_custom: bool) -> String {
    if is_default {
        return format!("Default Saves ({name})");
    }
    if is_custom {
        return format!("Custom ({name})");
    }
    let lower = name.to_ascii_lowercase();
    if let Some(suffix) = lower
        .strip_prefix("data-")
        .or_else(|| lower.strip_prefix("data_"))
    {
        let pretty = if let Some(num) = suffix.strip_prefix("profile") {
            let num = num.trim_start_matches(['-', '_']);
            if !num.is_empty() {
                format!("Profile {num}")
            } else {
                "Profile".to_owned()
            }
        } else {
            let mut chars = suffix.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => name.to_owned(),
            }
        };
        format!("{pretty} ({name})")
    } else {
        name.to_owned()
    }
}

fn normalized_path_key(path: &Path) -> String {
    path.to_string_lossy()
        .trim()
        .trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_ascii_lowercase()
}

/// Scans `%LOCALAPPDATA%\victory\data*` (e.g. `data`, `data-profile2..4`) plus any configured
/// custom saves folder, reporting each folder's latest modified timestamp and file count.
pub fn discover_save_folders(
    runtime_home: &Path,
    custom_data_dir: Option<&str>,
) -> Vec<SaveFolderInfo> {
    let mut results: Vec<SaveFolderInfo> = Vec::new();
    let mut seen_keys: Vec<String> = Vec::new();

    let push_folder = |list: &mut Vec<SaveFolderInfo>,
                       seen: &mut Vec<String>,
                       path: PathBuf,
                       is_default: bool,
                       is_custom: bool| {
        let key = normalized_path_key(&path);
        if key.is_empty() || seen.contains(&key) {
            return;
        }
        seen.push(key);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let exists = path.is_dir();
        let (modified_epoch_secs, file_count) = if exists {
            inspect_folder_activity(&path, SAVE_COPY_MAX_DEPTH)
        } else {
            (0, 0)
        };
        list.push(SaveFolderInfo {
            label: format_save_folder_label(&name, is_default, is_custom),
            name,
            path: path.to_string_lossy().into_owned(),
            exists,
            modified_epoch_secs,
            file_count,
            is_default,
        });
    };

    // Always include default `%LOCALAPPDATA%\victory\data` first.
    push_folder(
        &mut results,
        &mut seen_keys,
        default_data_dir(runtime_home),
        true,
        false,
    );

    // Scan `%LOCALAPPDATA%\victory\data*` subdirectories.
    if let Ok(entries) = std::fs::read_dir(runtime_home) {
        let mut extra_dirs: Vec<PathBuf> = entries
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                if !path.is_dir() {
                    return None;
                }
                let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
                if name.starts_with("data") && name != "data" {
                    Some(path)
                } else {
                    None
                }
            })
            .collect();
        extra_dirs.sort_by(|a, b| {
            a.file_name()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                .cmp(&b.file_name().map(|s| s.to_string_lossy().to_ascii_lowercase()))
        });
        for dir in extra_dirs {
            push_folder(&mut results, &mut seen_keys, dir, false, false);
        }
    }

    // Include any configured custom saves folder not already listed.
    if let Some(custom) = custom_data_dir.map(str::trim).filter(|s| !s.is_empty()) {
        push_folder(
            &mut results,
            &mut seen_keys,
            PathBuf::from(custom),
            false,
            true,
        );
    }

    results
}

/// Returns `%LOCALAPPDATA%\victory\save-backups` (clean-room local user backup folder, kept
/// outside `data*` so it never clutters active save profile scanning).
pub fn save_backups_dir(runtime_home: &Path) -> PathBuf {
    runtime_home.join("save-backups")
}

fn sanitize_backup_slug(raw: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 36 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "manual".to_owned()
    } else {
        trimmed
    }
}

fn is_safe_backup_id(id: &str) -> bool {
    let trimmed = id.trim();
    !trimmed.is_empty()
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.contains("..")
        && !trimmed.starts_with('.')
}

fn dir_stats_recursive(root: &Path, depth: u8) -> (usize, u64, u64) {
    let mut newest = std::fs::metadata(root)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut files = 0usize;
    let mut bytes = 0u64;
    if depth == 0 {
        return (files, bytes, newest);
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return (files, bytes, newest);
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_dir() {
            let (f, b, m) = dir_stats_recursive(&path, depth - 1);
            files += f;
            bytes = bytes.saturating_add(b);
            newest = newest.max(m);
        } else if ft.is_file() {
            files += 1;
            if let Ok(meta) = entry.metadata() {
                bytes = bytes.saturating_add(meta.len());
                if let Ok(mtime) = meta.modified() {
                    if let Ok(secs) = mtime.duration_since(std::time::UNIX_EPOCH) {
                        newest = newest.max(secs.as_secs());
                    }
                }
            }
        }
    }
    (files, bytes, newest)
}

fn copy_dir_recursive_no_symlinks(src: &Path, dst: &Path, depth: u8) -> Result<usize> {
    if depth == 0 {
        anyhow::bail!("Save folder nesting depth exceeded safety limit.");
    }
    std::fs::create_dir_all(dst).with_context(|| format!("creating {}", dst.display()))?;
    let mut copied = 0usize;
    for entry in std::fs::read_dir(src).with_context(|| format!("reading {}", src.display()))? {
        let entry = entry?;
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            continue;
        }
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if ft.is_dir() {
            copied += copy_dir_recursive_no_symlinks(&from, &to, depth - 1)?;
        } else if ft.is_file() {
            std::fs::copy(&from, &to)
                .with_context(|| format!("copying {} to {}", from.display(), to.display()))?;
            copied += 1;
        }
    }
    Ok(copied)
}

fn format_backup_label(id: &str) -> String {
    // Strip leading `YYYYMMDD-HHMMSS-` prefix when present for cleaner display
    let parts: Vec<&str> = id.splitn(3, '-').collect();
    if parts.len() == 3
        && parts[0].len() == 8
        && parts[0].chars().all(|c| c.is_ascii_digit())
        && parts[1].len() == 6
        && parts[1].chars().all(|c| c.is_ascii_digit())
    {
        let slug = parts[2].replace('-', " ");
        let mut chars = slug.chars();
        match chars.next() {
            Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
            None => id.to_owned(),
        }
    } else {
        id.to_owned()
    }
}

/// Lists all local user save backups inside `%LOCALAPPDATA%\victory\save-backups`, newest first.
pub fn list_save_backups(runtime_home: &Path) -> Vec<SaveBackupInfo> {
    let dir = save_backups_dir(runtime_home);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(id) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        if !is_safe_backup_id(&id) {
            continue;
        }
        let (file_count, total_bytes, created_epoch_secs) =
            dir_stats_recursive(&path, SAVE_COPY_MAX_DEPTH);
        out.push(SaveBackupInfo {
            label: format_backup_label(&id),
            id,
            path: path.to_string_lossy().into_owned(),
            created_epoch_secs,
            file_count,
            total_bytes,
        });
    }
    out.sort_by(|a, b| {
        b.created_epoch_secs
            .cmp(&a.created_epoch_secs)
            .then_with(|| b.id.cmp(&a.id))
    });
    out
}

fn find_child_dir_ci(parent: &Path, target_name: &str) -> Option<PathBuf> {
    let direct = parent.join(target_name);
    if direct.is_dir() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(parent).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir()
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(target_name))
        {
            return Some(p);
        }
    }
    None
}

/// Default MiniXS v2 offline Xbox User ID (XUID) folder under `7952987A/saves/`.
pub const DEFAULT_V2_SAVE_XUID: &str = "0009000000000001";

fn looks_like_xuid_dir_name(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed.len() == 16 && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
}

fn v2_default_scid_slot_dir(target_saves_slot: &Path) -> PathBuf {
    target_saves_slot
        .join(DEFAULT_V2_SAVE_XUID)
        .join(LEGACY_V1_SAVE_STORAGE_SUBDIR)
}

fn contains_raw_xgamesave_containers(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let p = entry.path();
        if !p.is_dir() {
            return false;
        }
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| {
                let lower = n.to_ascii_lowercase();
                lower.starts_with("sarc") || lower.starts_with("player")
            })
    })
}

/// Normalizes whichever level of a save tree the user picked (`data`, `7952987A`,
/// `7952987A/saves`, an XUID folder like `0009000000000001`, legacy `00000000-...`, or a folder
/// directly containing raw `SARC*` / `Player*` XGameSave containers) into
/// `(effective_src_dir, effective_dst_dir)` so imported saves ALWAYS land cleanly under
/// `<active_data_dir>/7952987A/saves/` without double-nesting (`saves/saves/...`) and with the
/// required `<xuid>/<scid>` hierarchy for MiniXS v2.
pub fn normalize_import_save_source(
    source_dir: &Path,
    target_saves_slot: &Path,
) -> (PathBuf, PathBuf) {
    // 1. User picked `data` (or a folder containing `7952987A/saves`) -> preserve XUID/SCID tree
    if let Some(title_dir) = find_child_dir_ci(source_dir, "7952987A") {
        if let Some(saves_dir) = find_child_dir_ci(&title_dir, "saves") {
            return (saves_dir, target_saves_slot.to_path_buf());
        }
        return (title_dir, target_saves_slot.to_path_buf());
    }

    // 2. User picked `7952987A` (folder containing `saves` directly) -> preserve XUID/SCID tree
    let leaf = source_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if let Some(saves_dir) = find_child_dir_ci(source_dir, "saves") {
        if leaf.eq_ignore_ascii_case("7952987A") || !leaf.eq_ignore_ascii_case("saves") {
            return (saves_dir, target_saves_slot.to_path_buf());
        }
    }

    // 3. User picked `7952987A/saves` directly (with XUID subdirs) -> copy straight into `target_saves_slot`
    if leaf.eq_ignore_ascii_case("saves") && !contains_raw_xgamesave_containers(source_dir) {
        return (source_dir.to_path_buf(), target_saves_slot.to_path_buf());
    }

    // 4. User picked an XUID directory directly (e.g. `0009000000000001`) -> preserve XUID/SCID
    if looks_like_xuid_dir_name(leaf) {
        return (
            source_dir.to_path_buf(),
            target_saves_slot.join(leaf),
        );
    }

    // 5. User picked a legacy v1 folder directly (`00000000-0000-0000-0000-00007952987a`) ->
    //    place under `7952987A/saves/0009000000000001/00000000-0000-0000-0000-00007952987a/`
    if leaf.eq_ignore_ascii_case(LEGACY_V1_SAVE_STORAGE_SUBDIR) {
        return (
            source_dir.to_path_buf(),
            v2_default_scid_slot_dir(target_saves_slot),
        );
    }

    // 6. User picked a parent containing legacy MiniVI v1 `00000000-0000-0000-0000-00007952987a`
    if let Some(legacy) = find_child_dir_ci(source_dir, LEGACY_V1_SAVE_STORAGE_SUBDIR) {
        return (legacy, v2_default_scid_slot_dir(target_saves_slot));
    }

    // 7. User picked a folder directly containing raw `SARC*` / `Player*` XGameSave containers
    if contains_raw_xgamesave_containers(source_dir) {
        return (
            source_dir.to_path_buf(),
            v2_default_scid_slot_dir(target_saves_slot),
        );
    }

    // 8. Fallback: copy directory contents directly into `7952987A/saves`
    (source_dir.to_path_buf(), target_saves_slot.to_path_buf())
}

/// Detects optional 1-click save migration sources:
/// - LarpCity saves at `%LOCALAPPDATA%\larp\data\7952987A\saves` (if present, non-empty, and
///   different from the active save directory).
/// - Legacy MiniVI v1 saves at `<active_data_dir>\00000000-0000-0000-0000-00007952987a` (if
///   present and non-empty while `<active_data_dir>\7952987A\saves` is still empty).
pub fn detect_migratable_save_sources(
    runtime_home: &Path,
    active_data_dir: &Path,
) -> Vec<SaveMigrationSource> {
    let mut out = Vec::new();
    let active_v2_saves = v2_saves_slot_dir(active_data_dir);
    let active_v2_key = normalized_path_key(&active_v2_saves);

    // 1. LarpCity `%LOCALAPPDATA%\larp\data\7952987A\saves`
    if let Some(larp_home) = larp_home_for_runtime_home(runtime_home) {
        let larp_data = larp_home.join("data");
        if let Some(larp_title) = find_child_dir_ci(&larp_data, "7952987A") {
            if let Some(larp_saves) = find_child_dir_ci(&larp_title, "saves") {
                if normalized_path_key(&larp_saves) != active_v2_key {
                    let (files, _, _) = dir_stats_recursive(&larp_saves, SAVE_COPY_MAX_DEPTH);
                    if files > 0 {
                        out.push(SaveMigrationSource {
                            kind: "larpcity".to_owned(),
                            label: "LarpCity Saves (larp\\data\\7952987A\\saves)".to_owned(),
                            path: larp_saves.to_string_lossy().into_owned(),
                            file_count: files,
                        });
                    }
                }
            }
        }
    }

    // 2. Legacy MiniVI v1 `<active_data_dir>\00000000-0000-0000-0000-00007952987a`
    let v2_files = if active_v2_saves.is_dir() {
        dir_stats_recursive(&active_v2_saves, SAVE_COPY_MAX_DEPTH).0
    } else {
        0
    };
    if v2_files == 0 {
        let legacy_slot = legacy_v1_saves_slot_dir(active_data_dir);
        if legacy_slot.is_dir() {
            let (files, _, _) = dir_stats_recursive(&legacy_slot, SAVE_COPY_MAX_DEPTH);
            if files > 0 {
                out.push(SaveMigrationSource {
                    kind: "legacy_v1".to_owned(),
                    label: "Legacy MiniVI v1 Saves (00000000-0000-0000-0000-00007952987a)".to_owned(),
                    path: legacy_slot.to_string_lossy().into_owned(),
                    file_count: files,
                });
            }
        }
    }

    out
}

/// Resolves the user's active local save storage folder (`<active_data_dir>/7952987A/saves` first,
/// falling back to legacy `<active_data_dir>/00000000-...`, then `<active_data_dir>` if non-empty).
fn resolve_existing_save_source(active_data_dir: &Path) -> Option<PathBuf> {
    let v2_sub = v2_saves_slot_dir(active_data_dir);
    if v2_sub.is_dir() && dir_stats_recursive(&v2_sub, SAVE_COPY_MAX_DEPTH).0 > 0 {
        return Some(v2_sub);
    }
    let legacy_sub = legacy_v1_saves_slot_dir(active_data_dir);
    if legacy_sub.is_dir() && dir_stats_recursive(&legacy_sub, SAVE_COPY_MAX_DEPTH).0 > 0 {
        return Some(legacy_sub);
    }
    if active_data_dir.is_dir()
        && dir_stats_recursive(active_data_dir, SAVE_COPY_MAX_DEPTH).0 > 0
    {
        return Some(active_data_dir.to_path_buf());
    }
    None
}

/// Copies the user's own local save files from `active_data_dir` into a timestamped folder under
/// `<runtime_home>/save-backups/<timestamp>-<slug>/7952987A/saves/`.
pub fn create_save_backup(
    runtime_home: &Path,
    active_data_dir: &Path,
    label: Option<&str>,
) -> Result<SaveBackupInfo> {
    let Some(src) = resolve_existing_save_source(active_data_dir) else {
        anyhow::bail!(
            "No local save files found in {} yet — play and save once before creating a backup.",
            active_data_dir.display()
        );
    };
    let slug = sanitize_backup_slug(label.unwrap_or("manual"));
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backups_root = save_backups_dir(runtime_home);
    std::fs::create_dir_all(&backups_root)
        .with_context(|| format!("creating {}", backups_root.display()))?;

    let mut id = format!("{stamp}-{slug}");
    let mut backup_root = backups_root.join(&id);
    let mut suffix = 2u32;
    while backup_root.exists() {
        id = format!("{stamp}-{slug}-{suffix}");
        backup_root = backups_root.join(&id);
        suffix += 1;
    }

    let dst_slot = v2_saves_slot_dir(&backup_root);
    let copied = copy_dir_recursive_no_symlinks(&src, &dst_slot, SAVE_COPY_MAX_DEPTH)?;
    if copied == 0 {
        let _ = std::fs::remove_dir_all(&backup_root);
        anyhow::bail!("No local save files were copied from {}.", src.display());
    }

    let (file_count, total_bytes, created_epoch_secs) =
        dir_stats_recursive(&backup_root, SAVE_COPY_MAX_DEPTH);
    Ok(SaveBackupInfo {
        label: format_backup_label(&id),
        id,
        path: backup_root.to_string_lossy().into_owned(),
        created_epoch_secs,
        file_count,
        total_bytes,
    })
}

/// Restores a previously created local save backup (supporting both v2 `7952987A/saves` and
/// legacy v1 `00000000-...` backups) into `<active_data_dir>/7952987A/saves`, automatically
/// creating a `pre-restore` safety backup of current saves first if non-empty.
pub fn restore_save_backup(
    runtime_home: &Path,
    active_data_dir: &Path,
    backup_id: &str,
) -> Result<Option<SaveBackupInfo>> {
    if !is_safe_backup_id(backup_id) {
        anyhow::bail!("Invalid save backup identifier.");
    }
    let backup_root = save_backups_dir(runtime_home).join(backup_id);
    if !backup_root.is_dir() {
        anyhow::bail!("Save backup '{backup_id}' was not found.");
    }
    let backup_src = {
        let v2_sub = v2_saves_slot_dir(&backup_root);
        let legacy_sub = legacy_v1_saves_slot_dir(&backup_root);
        if v2_sub.is_dir() {
            v2_sub
        } else if legacy_sub.is_dir() {
            legacy_sub
        } else {
            backup_root.clone()
        }
    };
    if dir_stats_recursive(&backup_src, SAVE_COPY_MAX_DEPTH).0 == 0 {
        anyhow::bail!("Save backup '{backup_id}' contains no files.");
    }

    let safety_backup = if resolve_existing_save_source(active_data_dir).is_some() {
        Some(create_save_backup(runtime_home, active_data_dir, Some("pre-restore"))?)
    } else {
        None
    };

    let target_slot = v2_saves_slot_dir(active_data_dir);
    if target_slot.is_dir() {
        std::fs::remove_dir_all(&target_slot)
            .with_context(|| format!("clearing {}", target_slot.display()))?;
    }
    copy_dir_recursive_no_symlinks(&backup_src, &target_slot, SAVE_COPY_MAX_DEPTH)?;
    Ok(safety_backup)
}

/// Imports a user-selected local save folder into `<active_data_dir>/7952987A/saves`.
/// Smartly normalizes whichever level the user picks (`data`, `7952987A`, `7952987A/saves`,
/// an XUID folder like `0009000000000001`, or legacy `00000000-...`) without double-nesting.
/// Automatically creates a `pre-import` safety backup of current saves first if non-empty.
pub fn import_save_folder(
    runtime_home: &Path,
    active_data_dir: &Path,
    source_dir: &Path,
    title_dir: Option<&Path>,
) -> Result<(usize, Option<SaveBackupInfo>)> {
    if !source_dir.is_dir() {
        anyhow::bail!("Selected save folder does not exist.");
    }
    if has_microsoft_game_config(source_dir) {
        anyhow::bail!(
            "That looks like your Xbox/GDK game install folder, not a save folder. Select a local save folder (such as 7952987A\\saves) instead."
        );
    }
    if let Some(tdir) = title_dir {
        if normalized_path_key(source_dir) == normalized_path_key(tdir) {
            anyhow::bail!("Cannot import the game install folder as a save folder.");
        }
    }

    let target_saves_slot = v2_saves_slot_dir(active_data_dir);
    let (effective_src, target_slot) = normalize_import_save_source(source_dir, &target_saves_slot);

    let src_key = normalized_path_key(&effective_src);
    let dst_key = normalized_path_key(&target_slot);
    let slot_root_key = normalized_path_key(&target_saves_slot);
    if src_key == dst_key
        || src_key.starts_with(&format!("{dst_key}\\"))
        || dst_key.starts_with(&format!("{src_key}\\"))
        || src_key == slot_root_key
        || src_key.starts_with(&format!("{slot_root_key}\\"))
    {
        anyhow::bail!(
            "Selected folder is already inside your active save storage directory — pick a different local folder to import."
        );
    }

    if dir_stats_recursive(&effective_src, SAVE_COPY_MAX_DEPTH).0 == 0 {
        anyhow::bail!(
            "Selected folder ({}) contains no save files to import.",
            effective_src.display()
        );
    }

    let safety_backup = if resolve_existing_save_source(active_data_dir).is_some() {
        Some(create_save_backup(runtime_home, active_data_dir, Some("pre-import"))?)
    } else {
        None
    };

    if target_slot.is_dir() {
        std::fs::remove_dir_all(&target_slot)
            .with_context(|| format!("clearing {}", target_slot.display()))?;
    }
    let copied = copy_dir_recursive_no_symlinks(&effective_src, &target_slot, SAVE_COPY_MAX_DEPTH)?;
    Ok((copied, safety_backup))
}

/// Deletes a local save backup folder inside `<runtime_home>/save-backups/`.
pub fn delete_save_backup(runtime_home: &Path, backup_id: &str) -> Result<()> {
    if !is_safe_backup_id(backup_id) {
        anyhow::bail!("Invalid save backup identifier.");
    }
    let target = save_backups_dir(runtime_home).join(backup_id);
    if target.is_dir() {
        std::fs::remove_dir_all(&target)
            .with_context(|| format!("deleting {}", target.display()))?;
    }
    Ok(())
}

/// Resolves the effective env-var prefix (`"VICTORY_"` or `"MINIVI_"`).
pub fn effective_env_prefix(settings: &LaunchSettings, runtime_home: &Path) -> &'static str {
    match settings.env_prefix.as_str() {
        "MINIVI_" | "minivi" => "MINIVI_",
        "VICTORY_" | "victory" => "VICTORY_",
        _ => {
            let minivi_settings = runtime_home.join("minivi-settings.txt");
            if let Ok(content) = std::fs::read_to_string(&minivi_settings) {
                if content.contains("MINIVI_") {
                    return "MINIVI_";
                }
            }
            "VICTORY_"
        }
    }
}

pub fn config_file_path() -> PathBuf {
    launcher_data_dir().join("config.json")
}

pub fn load_config_from(path: &Path) -> LauncherConfig {
    let mut cfg = std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<LauncherConfig>(&raw).ok())
        .unwrap_or_default();
    if cfg
        .telemetry_endpoint_url
        .as_deref()
        .is_some_and(crate::telemetry::is_legacy_default_telemetry_endpoint)
    {
        cfg.telemetry_endpoint_url = None;
    }
    if cfg.profiles.is_empty() {
        cfg.profiles.push(LaunchProfile {
            id: "default".to_owned(),
            name: "Auto-Detected Default".to_owned(),
            description: "Tuned automatically for your GPU and VRAM tier.".to_owned(),
            settings: cfg.launch_settings.clone(),
        });
        cfg.active_profile_id = "default".to_owned();
    }
    crate::wine::set_active_runner(cfg.linux_runner.clone());
    cfg
}

pub fn save_config_to(path: &Path, cfg: &LauncherConfig) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(cfg)?;
    std::fs::write(path, json).with_context(|| format!("writing {}", path.display()))?;
    crate::wine::set_active_runner(cfg.linux_runner.clone());
    Ok(())
}

/// Computes SHA-256 hex digest of a file on disk.
pub fn file_sha256(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Normalizes a user-entered environment override, automatically splitting `KEY=VALUE` pasted
/// into the key box (e.g. `key="VICTORY_WAVE_WIDE=0"`, `value="1"` -> `("VICTORY_WAVE_WIDE", "0")`),
/// uppercasing the key, and rejecting any `=` or whitespace inside the final key name.
pub fn normalize_env_override(raw_key: &str, raw_value: &str) -> Option<(String, String)> {
    let trimmed_key = raw_key.trim();
    let (key_part, val_part) = match trimmed_key.split_once('=') {
        Some((k, v)) => (k.trim(), v.trim()),
        None => (trimmed_key, raw_value.trim()),
    };
    let clean_key = key_part.to_ascii_uppercase();
    if clean_key.is_empty()
        || clean_key == "VICTORY_"
        || clean_key == "MINIVI_"
        || clean_key == "LARP_"
        || clean_key.contains('=')
        || clean_key.chars().any(char::is_whitespace)
        || !(clean_key.starts_with("VICTORY_")
            || clean_key.starts_with("MINIVI_")
            || clean_key.starts_with("LARP_"))
    {
        return None;
    }
    Some((clean_key, val_part.to_owned()))
}

/// Sanitizes and deduplicates a list of `EnvOverride` entries (auto-splitting `KEY=VALUE` keys).
pub fn sanitize_extra_vars(vars: &[EnvOverride]) -> Vec<EnvOverride> {
    let mut out: Vec<EnvOverride> = Vec::new();
    for ov in vars {
        if let Some((clean_key, clean_val)) = normalize_env_override(&ov.key, &ov.value) {
            out.retain(|existing| existing.key != clean_key);
            out.push(EnvOverride {
                key: clean_key,
                value: clean_val,
                enabled: ov.enabled,
            });
        }
    }
    out
}

/// Maps a Series S scene height setting (`"1080"`, `"900"`, `"720"`, `"626"`, `"540"`) into a
/// clean MiniVI v2.0 `--res <preset>` argument (`"1080p"`, `"900p"`, `"720p"`, etc.).
pub fn series_s_res_to_v2_preset(series_s_res: &str) -> &'static str {
    match series_s_res.trim().to_ascii_lowercase().as_str() {
        "4k" | "2160" | "2160p" => "4k",
        "1440" | "1440p" => "1440p",
        "1080to1440" => "1080to1440",
        "1080" | "1080p" => "1080p",
        "900" | "900p" => "900p",
        _ => "720p",
    }
}

/// Process environment variables explicitly removed when launching a clean-room PortWatch Lab
/// run so neither custom launcher switches nor host OS environment variables can pollute results.
pub const PORTWATCH_LAB_STRIPPED_ENV_KEYS: &[&str] = &[
    "LARP_STREAM_BUDGET",
    "VICTORY_STREAM_BUDGET",
    "MINIVI_STREAM_BUDGET",
    "LARP_MFG_UNLOCKER",
    "VICTORY_MFG_UNLOCKER",
    "MINIVI_MFG_UNLOCKER",
    "LARP_MFG_UNLOCKER_DLL",
    "VICTORY_MFG_UNLOCKER_DLL",
    "MINIVI_MFG_UNLOCKER_DLL",
    "LARP_LOAD_DLLS",
    "VICTORY_LOAD_DLLS",
    "MINIVI_LOAD_DLLS",
    "LARP_HOST_NAME",
    "VICTORY_HOST_NAME",
    "MINIVI_HOST_NAME",
];

/// Builds strictly locked vanilla PortWatch Lab launch settings without mutating the user's saved
/// configuration. Strips all custom env overrides (`extra_vars`), `--stream-budget` overrides, and
/// non-Lab switches while preserving safe non-benchmark UX preferences (`fullscreen`,
/// `mouse_keyboard`, `gpu_adapter`, `cache_dir`, `data_dir`, `auto_preload_first_run`,
/// `auto_capture_presentmon`, `preload_before_launch`).
pub fn build_portwatch_lab_isolated_settings(
    hw: &crate::hardware::HardwareInfo,
    active_profile_id: &str,
    current: &LaunchSettings,
    minivi_version: Option<&str>,
) -> LaunchSettings {
    let mut locked = if active_profile_id == crate::hardware::PORTWATCH_LAB_RT_PROFILE_ID {
        crate::hardware::portwatch_lab_rt_settings_for_version(hw, minivi_version)
    } else {
        crate::hardware::portwatch_lab_settings(hw)
    };
    // Strictly vanilla PortWatch Lab flags: never pass custom stream budgets or custom switches.
    locked.stream_budget_mb = None;
    locked.extra_vars = Vec::new();
    locked.hdr = false;
    locked.skip_intro = false;
    locked.dred_mode = "off".to_owned();
    locked.log_level = "info".to_owned();
    locked.preload_threads = "auto".to_owned();
    locked.frame_gen = "off".to_owned();
    locked.frame_gen_type = "auto".to_owned();
    locked.dlss_fg_backend = "auto".to_owned();
    locked.fsr_version = "auto".to_owned();
    locked.fsr_fg_version = "auto".to_owned();
    locked.reflex_sleep = true;
    locked.mfg_unlocker = false;
    locked.frame_gen_ready = false;
    locked.fps_limit = 1000;
    locked.stats_overlay = true;
    locked.overlay_mode = "full".to_owned();
    locked.overlay_corner = "tl".to_owned();
    locked.weather_fix = false;

    // Preserve safe non-benchmark UX preferences.
    locked.fullscreen = current.fullscreen;
    locked.mouse_keyboard = current.mouse_keyboard;
    locked.gamepad_hide_cursor = current.gamepad_hide_cursor;
    locked.gpu_adapter = current.gpu_adapter.clone();
    locked.cache_dir = current.cache_dir.clone();
    locked.data_dir = current.data_dir.clone();
    locked.auto_preload_first_run = current.auto_preload_first_run;
    locked.auto_capture_presentmon = current.auto_capture_presentmon;
    locked.preload_before_launch = current.preload_before_launch;
    locked
}

/// Applies clean-room PortWatch Lab isolation to CLI args and child process environment:
/// - Strips `--stream-budget <val>` and any `--set <KEY>=<VAL>` / env entry for mod or custom
///   override keys (`PORTWATCH_LAB_STRIPPED_ENV_KEYS`).
/// - Injects `LARP_NO_MODS=1` in both `--set` args and child process env so `mods\` and
///   `victory_on_title_mapped` hooks are bypassed cleanly without touching files on disk.
pub fn apply_portwatch_lab_isolation(args: &mut Vec<String>, env: &mut Vec<(String, String)>) {
    let is_stripped_key = |key: &str| {
        let trimmed = key.trim();
        trimmed.eq_ignore_ascii_case("LARP_NO_MODS")
            || PORTWATCH_LAB_STRIPPED_ENV_KEYS
                .iter()
                .any(|k| k.eq_ignore_ascii_case(trimmed))
    };

    let mut clean_args: Vec<String> = Vec::with_capacity(args.len() + 2);
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--stream-budget" {
            i += if i + 1 < args.len() { 2 } else { 1 };
            continue;
        }
        if args[i] == "--set" && i + 1 < args.len() {
            if let Some((k, _)) = args[i + 1].split_once('=') {
                if is_stripped_key(k) {
                    i += 2;
                    continue;
                }
            }
            clean_args.push(args[i].clone());
            clean_args.push(args[i + 1].clone());
            i += 2;
            continue;
        }
        clean_args.push(args[i].clone());
        i += 1;
    }
    clean_args.push("--set".to_owned());
    clean_args.push("LARP_NO_MODS=1".to_owned());
    *args = clean_args;

    env.retain(|(k, _)| !is_stripped_key(k));
    env.push(("LARP_NO_MODS".to_owned(), "1".to_owned()));
}

/// Translates `LaunchSettings` into exact `MiniVI.exe play` CLI arguments.
/// The frame-generation backend to launch with. MiniXS never substitutes a generator that
/// was named: `--fg-type dlss` on a card without native DLSS Frame Generation (RTX 20/30)
/// leaves frame generation off unless `mfg_unlocker` is enabled. `auto` takes DLSS where it can
/// generate, else FSR 3.
pub fn effective_frame_gen_type(
    requested: &str,
    gpu_supports_dlss_fg: bool,
    mfg_unlocker: bool,
) -> &str {
    if requested == "dlss" && !gpu_supports_dlss_fg && !mfg_unlocker {
        "auto"
    } else {
        requested
    }
}

pub fn build_play_args(title_exe: &Path, settings: &LaunchSettings) -> Vec<String> {
    build_play_args_for_build(title_exe, settings, "VICTORY_", false)
}

pub fn build_play_args_with_prefix(
    title_exe: &Path,
    settings: &LaunchSettings,
    prefix: &str,
) -> Vec<String> {
    build_play_args_for_build(title_exe, settings, prefix, false)
}

/// Translates `LaunchSettings` into exact `MiniVI.exe play` CLI arguments for either a MiniVI v1
/// or MiniVI v2.0 (`larp` base) build.
pub fn build_play_args_for_build(
    title_exe: &Path,
    settings: &LaunchSettings,
    prefix: &str,
    is_v2_build: bool,
) -> Vec<String> {
    build_play_args_for_build_version(title_exe, settings, prefix, is_v2_build, None)
}

/// Version-aware variant of [`build_play_args_for_build`] that gates MiniXS `v2.1.2+`-only
/// environment variables (`LARP_PERF_OVERLAY=mini`, `LARP_PERF_OVERLAY_CORNER`,
/// `LARP_GAMEPAD_HIDE_CURSOR=0`, `LARP_WEATHER_FIX=1`) so they are omitted when running
/// `< v2.1.2` builds such as `v2.1.1` or `v2.1.0`.
pub fn build_play_args_for_build_version(
    title_exe: &Path,
    settings: &LaunchSettings,
    prefix: &str,
    is_v2_build: bool,
    build_version: Option<&str>,
) -> Vec<String> {
    let supports_v212 = is_v2_build && is_minixs_v2_1_2_or_newer(build_version);
    let mut args = vec![
        "play".to_owned(),
        title_exe.to_string_lossy().into_owned(),
    ];

    if settings.console_profile == "series-s" {
        args.push("--series-s".to_owned());
        if is_v2_build {
            let s_res = settings.series_s_res.trim();
            if !s_res.is_empty() && !s_res.eq_ignore_ascii_case("native") {
                args.push("--res".to_owned());
                args.push(series_s_res_to_v2_preset(s_res).to_owned());
            }
        }
    } else {
        let res = settings.resolution.trim();
        if res.is_empty() || res.eq_ignore_ascii_case("native") {
            // On MiniXS v2.0+, omit `--res` so `LARP_RESOLUTION` stays unset and 21:9/32:9
            // ultrawide displays render at full native desktop resolution without 16:9 clamping.
            if !is_v2_build {
                args.push("--res".to_owned());
                args.push("1440".to_owned());
            }
        } else {
            args.push("--res".to_owned());
            args.push(res.to_owned());
        }
    }

    let effective_dlss = match settings.upscaler.as_str() {
        "dlss" => {
            if matches!(
                settings.dlss_mode.as_str(),
                "dlaa"
                    | "ultra-quality"
                    | "quality"
                    | "balanced"
                    | "performance"
                    | "ultra-performance"
            ) {
                settings.dlss_mode.as_str()
            } else {
                "quality"
            }
        }
        _ => "off",
    };
    args.push("--dlss".to_owned());
    args.push(effective_dlss.to_owned());

    let fg_type = match settings.frame_gen_type.as_str() {
        "dlss" | "fsr" | "xess" | "auto" => settings.frame_gen_type.as_str(),
        _ => "auto",
    };

    let fg_multiplier: Option<u32> = match settings.frame_gen.as_str() {
        "auto" | "2x" => Some(2),
        "3x" => Some(3),
        "4x" => Some(4),
        "5x" => Some(5),
        "6x" => Some(6),
        _ => None,
    };
    if let Some(mult) = fg_multiplier {
        let clamped_mult = if fg_type == "xess" {
            mult.clamp(2, 4)
        } else {
            mult
        };
        args.push("--framegen".to_owned());
        args.push(clamped_mult.to_string());
    } else if settings.frame_gen_ready {
        args.push("--framegen-ready".to_owned());
    }

    args.push("--fg-type".to_owned());
    args.push(fg_type.to_owned());

    let fps = settings.fps_limit.clamp(1, 1000);
    args.push("--fps".to_owned());
    args.push(fps.to_string());

    if settings.preload_before_launch {
        args.push("--preload".to_owned());
    }

    if is_v2_build {
        if let Some(mb) = settings.stream_budget_mb.filter(|&v| v > 0) {
            args.push("--stream-budget".to_owned());
            args.push(mb.to_string());
        }
    }

    let push_set = |args: &mut Vec<String>, name: &str, val: &str| {
        args.push("--set".to_owned());
        args.push(format!("{prefix}{name}={val}"));
    };
    let push_larp = |args: &mut Vec<String>, name: &str, val: &str| {
        args.push("--set".to_owned());
        args.push(format!("LARP_{name}={val}"));
    };

    if settings.upscaler == "fsr" {
        push_set(&mut args, "UPSCALER", "6");
        if is_v2_build {
            push_larp(&mut args, "UPSCALER", "fsr");
        }
    }

    if is_v2_build && settings.mfg_unlocker && !has_extra_var_key(settings, "LARP_MFG_UNLOCKER") {
        push_larp(&mut args, "MFG_UNLOCKER", "1");
    }

    if is_v2_build && !has_extra_var_key(settings, "LARP_FG_BACKEND") {
        let fg_backend = settings.dlss_fg_backend.trim().to_ascii_lowercase();
        if settings.mfg_unlocker {
            push_larp(&mut args, "FG_BACKEND", "streamline");
        } else if fg_backend == "streamline" {
            push_larp(&mut args, "FG_BACKEND", "streamline");
        } else if fg_backend == "ngx" {
            push_larp(&mut args, "FG_BACKEND", "ngx");
        }
    }

    if is_v2_build && !has_extra_var_key(settings, "LARP_FSR_VERSION") {
        let fsr_ver = settings.fsr_version.trim();
        if matches!(fsr_ver, "3.1" | "4.0") {
            push_larp(&mut args, "FSR_VERSION", fsr_ver);
        }
    }

    if is_v2_build && !has_extra_var_key(settings, "LARP_FSR_FG_VERSION") {
        let fsr_fg_ver = settings.fsr_fg_version.trim();
        if matches!(fsr_fg_ver, "3.1" | "4.0") {
            push_larp(&mut args, "FSR_FG_VERSION", fsr_fg_ver);
        }
    }

    if is_v2_build && !settings.reflex_sleep && !has_extra_var_key(settings, "LARP_REFLEX_SLEEP") {
        push_larp(&mut args, "REFLEX_SLEEP", "0");
    }

    match effective_ray_tracing_mode(settings) {
        "hw" => {
            push_set(&mut args, "HW_RT", "1");
            if is_v2_build {
                push_larp(&mut args, "HW_RT", "1");
            } else {
                push_set(&mut args, "RAYS", "1");
            }
        }
        "sw" => {
            if is_v2_build {
                // Software RT flags (VICTORY_BVH_BUILDER / VICTORY_RAYS / VICTORY_AMBIENT_RT /
                // VICTORY_FIRSTLANE_OWN) are v1-only; disable v2.0 default HW RT explicitly.
                push_set(&mut args, "HW_RT", "0");
                push_larp(&mut args, "HW_RT", "0");
            } else {
                push_set(&mut args, "BVH_BUILDER", "1");
                push_set(&mut args, "RAYS", "1");
                push_set(&mut args, "FIRSTLANE_OWN", "1");
                push_set(&mut args, "AMBIENT_RT", "0.5,2.0,0.8");
            }
        }
        _ => {
            // CRITICAL: MiniVI v2.0 (larp) enables Hardware Ray Tracing BY DEFAULT unless
            // VICTORY_HW_RT=0 / LARP_HW_RT=0 is explicitly passed. v1 safely treats HW_RT=0 as off.
            push_set(&mut args, "HW_RT", "0");
            if is_v2_build {
                push_larp(&mut args, "HW_RT", "0");
            }
        }
    }

    if settings.fullscreen {
        push_set(&mut args, "FULLSCREEN", "1");
        if is_v2_build {
            push_larp(&mut args, "DISPLAY_MODE", "borderless");
        }
    }

    if is_v2_build && settings.hdr {
        push_larp(&mut args, "HDR", "1");
    }

    if is_v2_build {
        let preload_threads = normalize_preload_threads(&settings.preload_threads);
        if preload_threads != "auto" {
            push_larp(&mut args, "PRELOAD_THREADS", preload_threads);
        }
    }

    match effective_overlay_mode(settings) {
        "full" => {
            push_set(&mut args, "OVERLAY", "1");
            if is_v2_build {
                push_larp(&mut args, "PERF_OVERLAY", "1");
                if supports_v212 {
                    let corner = normalize_overlay_corner(&settings.overlay_corner);
                    if corner != "tl" {
                        push_larp(&mut args, "PERF_OVERLAY_CORNER", corner);
                    }
                }
            }
        }
        "mini" => {
            push_set(&mut args, "OVERLAY", "1");
            if is_v2_build {
                push_larp(
                    &mut args,
                    "PERF_OVERLAY",
                    if supports_v212 { "mini" } else { "1" },
                );
                if supports_v212 {
                    let corner = normalize_overlay_corner(&settings.overlay_corner);
                    if corner != "tl" {
                        push_larp(&mut args, "PERF_OVERLAY_CORNER", corner);
                    }
                }
            }
        }
        _ => {}
    }

    if supports_v212 && !settings.gamepad_hide_cursor {
        push_larp(&mut args, "GAMEPAD_HIDE_CURSOR", "0");
    }

    if supports_v212 && settings.weather_fix && !has_extra_var_key(settings, "LARP_WEATHER_FIX") {
        push_larp(&mut args, "WEATHER_FIX", "1");
    }

    if matches!(settings.dred_mode.as_str(), "light" | "full") {
        push_set(&mut args, "D3D12_DRED", &settings.dred_mode);
        if is_v2_build {
            push_larp(&mut args, "D3D12_DRED", "1");
        }
    }

    if matches!(settings.log_level.as_str(), "debug" | "trace") {
        push_set(&mut args, "LOG", &settings.log_level);
        if is_v2_build {
            push_larp(&mut args, "LOG", &settings.log_level);
        }
    }

    if let Some(adapter) = settings.gpu_adapter.as_deref().filter(|s| !s.trim().is_empty()) {
        let trimmed = adapter.trim();
        push_set(&mut args, "ADAPTER", trimmed);
        if is_v2_build {
            push_larp(&mut args, "ADAPTER", trimmed);
        }
    }

    if settings.skip_intro {
        if is_v2_build {
            // `LARP_SKIP_BINK=1` skips every Bink movie that does not loop, which leaves the
            // in-world TV a solid green. `LARP_SKIP_INTRO=1` (v2.0.0+) skips the intro alone.
            // The legacy name is left out too: v2 translates it to `LARP_SKIP_BINK=1`.
            push_larp(&mut args, "SKIP_INTRO", "1");
        } else {
            push_set(&mut args, "SKIP_BINK", "1");
        }
    }

    // MiniXS v2.0+ reads `LARP_CONTROLS=mnk` & `LARP_PROMPTS=keys` for Mouse & Keyboard mode
    // (legacy `VICTORY_MNK=1` is ignored on v2.0). When `mouse_keyboard` is OFF, do NOT force
    // `LARP_CONTROLS=mnk` so v2.0 stays on `auto` and controllers work out of the box.
    // On v1 builds, `VICTORY_MNK` stays out of CLI `--set` (synced via `victory-settings.txt`)
    // so in-game F1 input toggles keep working across restarts.
    if is_v2_build && settings.mouse_keyboard {
        push_larp(&mut args, "CONTROLS", "mnk");
        push_larp(&mut args, "PROMPTS", "keys");
        if settings.keyboard_driving {
            push_larp(&mut args, "KEYBOARD_DRIVING", "1");
        }
    }

    if supports_v212 {
        let kb_layout = normalize_keyboard_layout(&settings.keyboard_layout);
        if kb_layout != "auto" && !has_extra_var_key(settings, "LARP_KEYBOARD_LAYOUT") {
            push_larp(&mut args, "KEYBOARD_LAYOUT", kb_layout);
        }
        if let Some(zoom) = settings.scroll_scope_zoom {
            if !has_extra_var_key(settings, "LARP_SCROLL_SCOPE_ZOOM") {
                push_larp(&mut args, "SCROLL_SCOPE_ZOOM", if zoom { "1" } else { "0" });
            }
        }
        if let Some(fov) = normalize_fov_override(settings.fov_third_on_foot) {
            if !has_extra_var_key(settings, "LARP_SET_FOV_THIRD_ON_FOOT") {
                push_larp(&mut args, "SET_FOV_THIRD_ON_FOOT", &fov.to_string());
            }
        }
        if let Some(fov) = normalize_fov_override(settings.fov_third_vehicle) {
            if !has_extra_var_key(settings, "LARP_SET_FOV_THIRD_VEHICLE") {
                push_larp(&mut args, "SET_FOV_THIRD_VEHICLE", &fov.to_string());
            }
        }
        if let Some(fov) = normalize_fov_override(settings.fov_first_on_foot) {
            if !has_extra_var_key(settings, "LARP_SET_FOV_FIRST_ON_FOOT") {
                push_larp(&mut args, "SET_FOV_FIRST_ON_FOOT", &fov.to_string());
            }
        }
        if let Some(fov) = normalize_fov_override(settings.fov_first_vehicle) {
            if !has_extra_var_key(settings, "LARP_SET_FOV_FIRST_VEHICLE") {
                push_larp(&mut args, "SET_FOV_FIRST_VEHICLE", &fov.to_string());
            }
        }
    }

    if let Some(cache) = settings
        .cache_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        args.push("--set".to_owned());
        args.push(format!("VICTORY_CACHE_DIR={cache}"));
        args.push("--set".to_owned());
        args.push(format!("LARP_CACHE_DIR={cache}"));
    }

    if let Some(data) = settings
        .data_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        args.push("--set".to_owned());
        args.push(format!("VICTORY_DATA_DIR={data}"));
        args.push("--set".to_owned());
        args.push(format!("LARP_DATA_DIR={data}"));
    }

    for ov in &settings.extra_vars {
        if !ov.enabled {
            continue;
        }
        if let Some((key, val)) = normalize_env_override(&ov.key, &ov.value) {
            if val.trim().is_empty() {
                continue;
            }
            args.push("--set".to_owned());
            args.push(format!("{key}={val}"));
        }
    }

    args
}

/// Syncs `*_MENU_*`, `*_BVH_BUILDER`, and `*_MNK` keys in `victory-settings.txt` (and
/// `minivi-settings.txt` if present) inside `%LOCALAPPDATA%\victory` so previously saved F1 menu
/// choices stay aligned with launcher settings while still allowing in-game F1 restarts to toggle
/// Mouse & Keyboard cleanly. Unrelated keys are preserved intact.
pub fn sync_victory_menu_file(runtime_home: &Path, settings: &LaunchSettings) -> Result<()> {
    let mut targets: Vec<(PathBuf, &str)> = Vec::new();
    for (filename, default_prefix) in [
        ("victory-settings.txt", "VICTORY_"),
        ("minivi-settings.txt", "MINIVI_"),
    ] {
        let menu_path = runtime_home.join(filename);
        if menu_path.is_file() {
            targets.push((menu_path, default_prefix));
        }
    }

    // If no settings file exists yet and Mouse & Keyboard is enabled, create `victory-settings.txt`
    // so the setting takes effect on the first launch without pinning `--set VICTORY_MNK=1` on CLI.
    if targets.is_empty() && settings.mouse_keyboard {
        std::fs::create_dir_all(runtime_home)
            .with_context(|| format!("creating {}", runtime_home.display()))?;
        targets.push((runtime_home.join("victory-settings.txt"), "VICTORY_"));
    }

    for (menu_path, default_prefix) in targets {
        let raw = std::fs::read_to_string(&menu_path).unwrap_or_default();
        let file_prefix = if raw.contains("MINIVI_MENU_") {
            "MINIVI_"
        } else if raw.contains("VICTORY_MENU_") {
            "VICTORY_"
        } else {
            default_prefix
        };

        let mut entries: BTreeMap<String, String> = BTreeMap::new();
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                if k.starts_with("VICTORY_") || k.starts_with("MINIVI_") || k.starts_with("LARP_") {
                    entries.insert(k.to_owned(), v.trim().to_owned());
                }
            }
        }

        let key = |suffix: &str| format!("{file_prefix}{suffix}");
        entries.insert(
            key("MENU_CONSOLE"),
            if settings.console_profile == "series-s" {
                "series-s".to_owned()
            } else {
                "series-x".to_owned()
            },
        );
        entries.insert(
            key("MENU_RES"),
            if settings.resolution.eq_ignore_ascii_case("native") {
                "1440".to_owned()
            } else {
                settings.resolution.clone()
            },
        );
        entries.insert(
            key("MENU_S_RES"),
            if settings.series_s_res.eq_ignore_ascii_case("native") {
                "1080".to_owned()
            } else {
                settings.series_s_res.clone()
            },
        );
        entries.insert(
            key("MENU_DLSS"),
            if settings.upscaler == "dlss" {
                settings.dlss_mode.clone()
            } else {
                "off".to_owned()
            },
        );
        let fg_num = match settings.frame_gen.as_str() {
            "auto" | "2x" => "2",
            "3x" => "3",
            "4x" => "4",
            "5x" => "5",
            "6x" => "6",
            _ => "0",
        };
        entries.insert(key("MENU_FRAMEGEN"), fg_num.to_owned());
        entries.insert(key("MENU_FG_TYPE"), settings.frame_gen_type.clone());
        entries.insert(
            key("MENU_FPS"),
            settings.fps_limit.clamp(1, 1000).to_string(),
        );

        let bvh_key = key("BVH_BUILDER");
        let hw_rt_key = key("HW_RT");
        match effective_ray_tracing_mode(settings) {
            "hw" => {
                entries.insert(hw_rt_key, "1".to_owned());
                entries.insert("LARP_HW_RT".to_owned(), "1".to_owned());
                if entries.contains_key(&bvh_key) {
                    entries.insert(bvh_key, String::new());
                }
            }
            "sw" => {
                entries.insert(bvh_key, "1".to_owned());
                if entries.contains_key(&hw_rt_key) {
                    entries.insert(hw_rt_key, String::new());
                }
                if entries.contains_key("LARP_HW_RT") {
                    entries.insert("LARP_HW_RT".to_owned(), "0".to_owned());
                }
            }
            _ => {
                if entries.contains_key(&bvh_key) {
                    entries.insert(bvh_key, String::new());
                }
                if entries.contains_key(&hw_rt_key) {
                    entries.insert(hw_rt_key, String::new());
                }
                if entries.contains_key("LARP_HW_RT") {
                    entries.insert("LARP_HW_RT".to_owned(), "0".to_owned());
                }
            }
        }

        let mnk_key = key("MNK");
        if settings.mouse_keyboard {
            entries.insert(mnk_key, "1".to_owned());
            entries.insert("LARP_CONTROLS".to_owned(), "mnk".to_owned());
            entries.insert("LARP_PROMPTS".to_owned(), "keys".to_owned());
        } else {
            if entries.contains_key(&mnk_key) {
                entries.insert(mnk_key, String::new());
            }
            if entries.contains_key("LARP_CONTROLS") {
                entries.insert("LARP_CONTROLS".to_owned(), "auto".to_owned());
            }
            if entries.contains_key("LARP_PROMPTS") {
                entries.insert("LARP_PROMPTS".to_owned(), "auto".to_owned());
            }
        }

        let mut content = String::from("# Synced by MiniVI Launcher (F1 menu keys preserved)\r\n");
        for (k, v) in entries {
            content.push_str(&format!("{k}={v}\r\n"));
        }
        std::fs::write(&menu_path, content)
            .with_context(|| format!("updating {}", menu_path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dlss_backend_falls_back_to_auto_without_native_dlss_fg() {
        // RTX 20/30: a named `dlss` generator is never substituted by MiniXS, so frame
        // generation would stay off. `auto` lets it take DLSS where present, else FSR.
        assert_eq!(effective_frame_gen_type("dlss", false, false), "auto");
        assert_eq!(effective_frame_gen_type("dlss", false, true), "dlss");
        assert_eq!(effective_frame_gen_type("dlss", true, false), "dlss");
        assert_eq!(effective_frame_gen_type("fsr", false, false), "fsr");
        assert_eq!(effective_frame_gen_type("xess", false, false), "xess");
        assert_eq!(effective_frame_gen_type("xess", true, false), "xess");
        assert_eq!(effective_frame_gen_type("auto", false, false), "auto");
    }

    #[test]
    fn build_play_args_supports_xess_frame_generation_2x_to_4x() {
        for (setting, expected_mult) in [("auto", "2"), ("2x", "2"), ("3x", "3"), ("4x", "4")] {
            let mut s = LaunchSettings::default();
            s.frame_gen = setting.to_owned();
            s.frame_gen_type = "xess".to_owned();
            let args = build_play_args_for_build(
                Path::new(r"D:\Title\sample_title.exe"),
                &s,
                "VICTORY_",
                true,
            );
            assert!(
                args.windows(2).any(|w| w == ["--fg-type", "xess"]),
                "expected --fg-type xess in {args:?}"
            );
            assert!(
                args.windows(2).any(|w| w == ["--framegen", expected_mult]),
                "expected --framegen {expected_mult} for {setting} in {args:?}"
            );
        }
    }

    #[test]
    fn default_cache_dir_for_version_uses_larp_for_v2_and_clears_cache_safely() {
        let root = std::env::temp_dir().join(format!(
            "minixs-cache-v0211-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let victory_home = root.join("victory");
        let larp_cache = root.join("larp").join("cache");
        let victory_cache = victory_home.join("cache");
        std::fs::create_dir_all(larp_cache.join("pipelines").join("blobs-v1")).unwrap();
        std::fs::create_dir_all(victory_cache.join("shaders")).unwrap();
        std::fs::write(
            larp_cache.join("pipelines").join("blobs-v1").join("warm-manifest-v1.bin"),
            b"warm",
        )
        .unwrap();
        std::fs::write(larp_cache.join("keep-notes.txt"), b"unrelated").unwrap();
        std::fs::write(victory_cache.join("shaders").join("s1.dxil"), b"dxil").unwrap();

        assert_eq!(default_cache_dir_for_version(&victory_home, true), larp_cache);
        assert_eq!(default_cache_dir_for_version(&victory_home, false), victory_cache);
        assert_eq!(
            existing_legacy_victory_cache_dir(&victory_home, true),
            Some(victory_cache.clone())
        );
        assert_eq!(existing_legacy_victory_cache_dir(&victory_home, false), None);

        // Safe clear removes known cache directories/files and preserves unrelated files
        let removed = clear_cache_contents_safely(&larp_cache, false).unwrap();
        assert_eq!(removed, 1);
        assert!(!larp_cache.join("pipelines").exists());
        assert!(larp_cache.join("keep-notes.txt").exists());

        // Refuses traversal and protected paths
        assert!(clear_cache_contents_safely(&larp_cache.join(".."), false).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn build_play_args_supports_4k_dlss_quality_and_debug_flags() {
        let mut s = LaunchSettings::default();
        s.console_profile = "series-x".to_owned();
        s.resolution = "4k".to_owned();
        s.upscaler = "dlss".to_owned();
        s.dlss_mode = "quality".to_owned();
        s.dred_mode = "light".to_owned();
        s.log_level = "debug".to_owned();
        s.gpu_adapter = Some("NVIDIA GeForce RTX 4060 Ti".to_owned());
        s.skip_intro = true;
        s.mouse_keyboard = true;
        s.cache_dir = Some(r"E:\MiniVI-Cache".to_owned());
        s.data_dir = Some(r"E:\MiniVI-Saves\profile2".to_owned());
        s.extra_vars.push(EnvOverride {
            key: "VICTORY_CUSTOM_FLAG".to_owned(),
            value: "42".to_owned(),
            enabled: true,
        });
        s.extra_vars.push(EnvOverride {
            key: "VICTORY_DISABLED".to_owned(),
            value: "1".to_owned(),
            enabled: false,
        });

        let args = build_play_args(Path::new(r"D:\Title\sample_title.exe"), &s);
        assert_eq!(args[0], "play");
        assert!(args.windows(2).any(|w| w == ["--res", "4k"]));
        assert!(args.windows(2).any(|w| w == ["--dlss", "quality"]));
        assert!(args.contains(&"VICTORY_D3D12_DRED=light".to_owned()));
        assert!(args.contains(&"VICTORY_LOG=debug".to_owned()));
        assert!(args.contains(&"VICTORY_ADAPTER=NVIDIA GeForce RTX 4060 Ti".to_owned()));
        assert!(args.contains(&"VICTORY_SKIP_BINK=1".to_owned()));
        assert!(
            !args.iter().any(|a| a.contains("VICTORY_MNK")),
            "VICTORY_MNK must not be pinned on CLI so F1 in-game input toggle works across restarts"
        );
        assert!(args.contains(&r"VICTORY_CACHE_DIR=E:\MiniVI-Cache".to_owned()));
        assert!(args.contains(&r"LARP_CACHE_DIR=E:\MiniVI-Cache".to_owned()));
        assert!(args.contains(&r"VICTORY_DATA_DIR=E:\MiniVI-Saves\profile2".to_owned()));
        assert!(args.contains(&r"LARP_DATA_DIR=E:\MiniVI-Saves\profile2".to_owned()));
        assert!(args.contains(&"VICTORY_CUSTOM_FLAG=42".to_owned()));
        assert!(!args.iter().any(|a| a.contains("VICTORY_DISABLED")));
    }

    #[test]
    fn sync_victory_menu_writes_mnk_and_preserves_custom_keys() {
        let dir = tempfile::tempdir().unwrap();
        let v_file = dir.path().join("victory-settings.txt");

        // Creates victory-settings.txt on first launch when mouse_keyboard is enabled
        let mut s = LaunchSettings::default();
        s.console_profile = "series-x".to_owned();
        s.frame_gen = "2x".to_owned();
        s.mouse_keyboard = true;
        sync_victory_menu_file(dir.path(), &s).unwrap();
        let created = std::fs::read_to_string(&v_file).unwrap();
        assert!(created.contains("VICTORY_MNK=1"));
        assert!(created.contains("LARP_CONTROLS=mnk"));
        assert!(created.contains("LARP_PROMPTS=keys"));
        assert!(created.contains("VICTORY_MENU_FRAMEGEN=2"));

        // Preserves custom keys and resets M&K keys when disabled in Launcher
        std::fs::write(
            &v_file,
            "VICTORY_MENU_CONSOLE=series-s\r\nVICTORY_MNK=1\r\nLARP_CONTROLS=mnk\r\nLARP_PROMPTS=keys\r\nVICTORY_AMBIENT=0.9\r\n",
        )
        .unwrap();
        s.mouse_keyboard = false;
        sync_victory_menu_file(dir.path(), &s).unwrap();
        let updated_v = std::fs::read_to_string(&v_file).unwrap();
        assert!(updated_v.contains("VICTORY_MENU_CONSOLE=series-x"));
        assert!(updated_v.contains("VICTORY_AMBIENT=0.9"));
        assert!(updated_v.contains("VICTORY_MNK=\r\n"));
        assert!(!updated_v.contains("VICTORY_MNK=1"));
        assert!(updated_v.contains("LARP_CONTROLS=auto\r\n"));
        assert!(updated_v.contains("LARP_PROMPTS=auto\r\n"));
        assert!(!updated_v.contains("LARP_CONTROLS=mnk"));
        assert!(!updated_v.contains("LARP_PROMPTS=keys"));
    }

    #[test]
    fn discovers_data_profiles_and_custom_save_folder() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("victory");
        let default_save = home.join("data");
        let profile2 = home.join("data-profile2");
        let custom = dir.path().join("external-saves");
        std::fs::create_dir_all(default_save.join("00000001")).unwrap();
        std::fs::create_dir_all(&profile2).unwrap();
        std::fs::create_dir_all(&custom).unwrap();
        std::fs::write(default_save.join("00000001").join("slot0.sav"), b"save1").unwrap();
        std::fs::write(profile2.join("slot1.sav"), b"save2").unwrap();
        std::fs::write(custom.join("slot2.sav"), b"save3").unwrap();

        let found = discover_save_folders(&home, Some(&custom.to_string_lossy()));
        assert_eq!(found.len(), 3);
        assert!(found[0].is_default);
        assert_eq!(found[0].name, "data");
        assert_eq!(found[0].file_count, 1);
        assert!(found[0].modified_epoch_secs > 0);
        assert_eq!(found[1].name, "data-profile2");
        assert!(found[1].label.contains("Profile 2"));
        assert_eq!(found[2].name, "external-saves");
        assert!(found[2].label.contains("Custom"));
    }

    #[test]
    fn auto_preload_first_run_and_mnk_defaults_and_detect_cold_vs_warm_cache() {
        // Legacy JSON without `auto_preload_first_run` must default it to true, while
        // `mouse_keyboard` defaults to false so physical controllers work out of the box.
        let legacy: LaunchSettings = serde_json::from_str("{}").unwrap();
        assert!(legacy.auto_preload_first_run);
        assert!(!legacy.mouse_keyboard);
        // Legacy LauncherConfig without `input_mode_chosen` must default to false so first-open prompt shows
        let legacy_cfg: LauncherConfig = serde_json::from_str("{}").unwrap();
        assert!(!legacy_cfg.input_mode_chosen);

        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("victory");
        let s = LaunchSettings::default();
        assert!(!s.mouse_keyboard);
        assert!(is_shader_cache_cold_for_build(&home, &s, Some("sha-aaa"), &[]));

        // Stray non-shader file inside `cache/` (e.g. image cache or quick crash) must STILL be cold!
        let cache_dir = home.join("cache");
        std::fs::create_dir_all(cache_dir.join("images")).unwrap();
        std::fs::write(cache_dir.join("images").join("thumb.bin"), b"img").unwrap();
        assert!(is_shader_cache_cold_for_build(&home, &s, Some("sha-aaa"), &[]));

        // Empty shaders folder or only a few stray shader files (< 100) without a recorded warmup is still cold
        let shaders = cache_dir.join("shaders");
        std::fs::create_dir_all(&shaders).unwrap();
        for i in 0..5 {
            std::fs::write(shaders.join(format!("s{i}.dxil")), b"DXBC").unwrap();
        }
        assert!(is_shader_cache_cold_for_build(&home, &s, Some("sha-aaa"), &[]));

        // Recording the build SHA after warmup completes marks it warm for that build
        let mut cfg = LauncherConfig::default();
        assert!(record_warmed_build_sha(&mut cfg, "sha-aaa"));
        assert!(!is_shader_cache_cold_for_build(
            &home,
            &s,
            Some("sha-aaa"),
            &cfg.warmed_build_shas
        ));

        // A sparse shader cache (e.g. 105 files from an aborted run, no pipelines/manifest) is still cold
        for i in 5..105 {
            std::fs::write(shaders.join(format!("s{i}.dxil")), b"DXBC").unwrap();
        }
        assert!(is_shader_cache_cold_for_build(&home, &s, Some("sha-bbb"), &[]));

        // Once >= 1,000 shader files + compiled pipelines exist, treat as warm even if `sha-bbb`
        // was never recorded in `warmed_build_shas` (prevents 5-min auto-warmup loops).
        for i in 105..1005 {
            std::fs::write(shaders.join(format!("s{i}.dxil")), b"DXBC").unwrap();
        }
        let pipelines = cache_dir.join("pipelines");
        std::fs::create_dir_all(&pipelines).unwrap();
        std::fs::write(pipelines.join("pso_0001.bin"), b"PSO").unwrap();
        assert!(!is_shader_cache_cold_for_build(&home, &s, Some("sha-bbb"), &cfg.warmed_build_shas));

        // Legacy callers without a build SHA also see >= 1,000 shaders + pipelines as warm
        assert!(!is_shader_cache_cold(&home, &s));

        // An existing `warm-manifest-v1.bin` written by MiniXS v2.1+ immediately marks the cache
        // warm even with zero individual shader/pipeline files on disk.
        let manifest_dir = tempfile::tempdir().unwrap();
        let manifest_home = manifest_dir.path().join("victory");
        let manifest_cache = manifest_home.join("cache");
        std::fs::create_dir_all(&manifest_cache).unwrap();
        assert!(is_shader_cache_cold_for_build(&manifest_home, &s, Some("sha-ccc"), &[]));
        std::fs::write(manifest_cache.join("warm-manifest-v1.bin"), b"MANIFEST").unwrap();
        assert!(!is_shader_cache_cold_for_build(&manifest_home, &s, Some("sha-ccc"), &[]));
    }

    #[test]
    fn native_resolution_omits_res_flag_on_v2_for_ultrawide_monitors() {
        let mut s = LaunchSettings::default();
        s.console_profile = "series-x".to_owned();
        s.resolution = "native".to_owned();

        // v2.0+ omits `--res` so `LARP_RESOLUTION` stays unset (no 16:9 clamping on 21:9/32:9)
        let v2_args = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            true,
        );
        assert!(!v2_args.iter().any(|a| a == "--res"));

        // v1 falls back safely to `--res 1440`
        let v1_args = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            false,
        );
        assert!(v1_args.windows(2).any(|w| w == ["--res", "1440"]));

        // Series S with `native` also omits `--res` on v2.0+ while keeping `--series-s`
        let mut ss = s.clone();
        ss.console_profile = "series-s".to_owned();
        ss.series_s_res = "native".to_owned();
        let v2_ss = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &ss,
            "VICTORY_",
            true,
        );
        assert!(v2_ss.contains(&"--series-s".to_owned()));
        assert!(!v2_ss.iter().any(|a| a == "--res"));
    }

    #[test]
    fn detects_title_executable_from_microsoft_game_config_and_generic_fallback() {
        let dir = tempfile::tempdir().unwrap();
        // Empty folder -> None
        assert!(detect_title_executable(dir.path()).is_none());

        // Only MiniVI.exe -> ignored as title candidate
        std::fs::write(dir.path().join("MiniVI.exe"), b"MZ-runtime").unwrap();
        assert!(detect_title_executable(dir.path()).is_none());

        // Generic fallback picks largest non-MiniVI .exe
        let small = dir.path().join("helper_tool.exe");
        let big = dir.path().join("sample_title.exe");
        std::fs::write(&small, vec![0u8; 64]).unwrap();
        std::fs::write(&big, vec![0u8; 512]).unwrap();
        assert_eq!(detect_title_executable(dir.path()), Some(big.clone()));

        // MicrosoftGame.config takes priority over largest file
        let manifest_target = dir.path().join("declared_title.exe");
        std::fs::write(&manifest_target, vec![0u8; 32]).unwrap();
        std::fs::write(
            dir.path().join("MicrosoftGame.config"),
            r#"<Game configVersion="1"><ExecutableList><Executable Name="declared_title.exe" Id="Title" /></ExecutableList></Game>"#,
        )
        .unwrap();
        assert_eq!(
            detect_title_executable(dir.path()),
            Some(manifest_target.clone())
        );
        assert!(looks_like_title_executable(&manifest_target, None));
        assert!(!looks_like_title_executable(&dir.path().join("MiniVI.exe"), Some(&manifest_target)));
    }

    #[test]
    fn auto_splits_key_equals_value_env_overrides_and_prevents_double_equals() {
        // User pastes `VICTORY_WAVE_WIDE=0` into the key box while value still defaults to `1`
        assert_eq!(
            normalize_env_override("VICTORY_WAVE_WIDE=0", "1"),
            Some(("VICTORY_WAVE_WIDE".to_owned(), "0".to_owned()))
        );
        // Preserves `=` in value if value itself contains one (splits on FIRST `=`)
        assert_eq!(
            normalize_env_override("victory_custom=a=b", "1"),
            Some(("VICTORY_CUSTOM".to_owned(), "a=b".to_owned()))
        );
        // Rejects invalid / bare prefix / non-prefixed keys
        assert_eq!(normalize_env_override("VICTORY_", "1"), None);
        assert_eq!(normalize_env_override("FOO_BAR=1", "1"), None);
        assert_eq!(normalize_env_override("VICTORY_BAD KEY", "1"), None);

        let mut s = LaunchSettings::default();
        s.extra_vars.push(EnvOverride {
            key: "VICTORY_WAVE_WIDE=0".to_owned(),
            value: "1".to_owned(),
            enabled: true,
        });
        let args = build_play_args(Path::new(r"D:\Title\sample_title.exe"), &s);
        assert!(args.contains(&"VICTORY_WAVE_WIDE=0".to_owned()));
        assert!(!args.iter().any(|a| a.contains("VICTORY_WAVE_WIDE=0=1")));
    }

    #[test]
    fn protects_builtin_profiles_and_allows_updating_custom_profiles() {
        let mut cfg = LauncherConfig::default();
        cfg.profiles.push(LaunchProfile {
            id: "portwatch-lab".to_owned(),
            name: "PortWatch Lab".to_owned(),
            description: "Lab".to_owned(),
            settings: LaunchSettings {
                resolution: "4k".to_owned(),
                ..LaunchSettings::default()
            },
        });
        cfg.profiles.push(LaunchProfile {
            id: "portwatch-lab-rt".to_owned(),
            name: "PortWatch Lab (RT On)".to_owned(),
            description: "Lab RT".to_owned(),
            settings: LaunchSettings {
                resolution: "4k".to_owned(),
                ray_tracing: true,
                ..LaunchSettings::default()
            },
        });
        cfg.profiles.push(LaunchProfile {
            id: "profile-custom-1".to_owned(),
            name: "My 1440p".to_owned(),
            description: String::new(),
            settings: LaunchSettings::default(),
        });

        // 1. Editing settings while on built-in `default` or `portwatch-lab` must NOT overwrite them
        cfg.active_profile_id = "default".to_owned();
        let mut tweaked = LaunchSettings::default();
        tweaked.fps_limit = 60;
        tweaked.ray_tracing = true;
        apply_launch_settings_to_config(&mut cfg, tweaked.clone());
        assert_eq!(cfg.launch_settings.fps_limit, 60);
        assert_eq!(
            cfg.profiles.iter().find(|p| p.id == "default").unwrap().settings.fps_limit,
            1000
        );

        cfg.active_profile_id = "portwatch-lab".to_owned();
        tweaked.fullscreen = false;
        apply_launch_settings_to_config(&mut cfg, tweaked.clone());
        let pw_lab = cfg.profiles.iter().find(|p| p.id == "portwatch-lab").unwrap();
        // Locked specs (ray_tracing, resolution, fps_limit) must remain untouched
        assert!(!pw_lab.settings.ray_tracing);
        assert_eq!(pw_lab.settings.resolution, "4k");
        assert_eq!(pw_lab.settings.fps_limit, 1000);
        // Unlocked fullscreen toggle persists cleanly across PortWatch Lab presets
        assert!(!pw_lab.settings.fullscreen);
        assert!(!cfg
            .profiles
            .iter()
            .find(|p| p.id == "portwatch-lab-rt")
            .unwrap()
            .settings
            .fullscreen);
        assert_eq!(cfg.active_profile_id, "portwatch-lab");

        // 2. Explicit update_custom_profile_in_config must reject all built-in profiles
        assert!(update_custom_profile_in_config(&mut cfg, "default", None).is_err());
        assert!(update_custom_profile_in_config(&mut cfg, "portwatch-lab", None).is_err());
        assert!(update_custom_profile_in_config(&mut cfg, "portwatch-lab-rt", None).is_err());

        // 3. Explicit update saves current tweaked settings into existing custom profile & renames
        let updated_name =
            update_custom_profile_in_config(&mut cfg, "profile-custom-1", Some("My 60fps RT"))
                .unwrap();
        assert_eq!(updated_name, "My 60fps RT");
        assert_eq!(cfg.active_profile_id, "profile-custom-1");
        let custom = cfg
            .profiles
            .iter()
            .find(|p| p.id == "profile-custom-1")
            .unwrap();
        assert_eq!(custom.name, "My 60fps RT");
        assert_eq!(custom.settings.fps_limit, 60);
        assert!(custom.settings.ray_tracing);

        // 4. Further edits while custom profile is active automatically persist into it
        let mut tweaked2 = custom.settings.clone();
        tweaked2.fps_limit = 120;
        apply_launch_settings_to_config(&mut cfg, tweaked2);
        assert_eq!(
            cfg.profiles
                .iter()
                .find(|p| p.id == "profile-custom-1")
                .unwrap()
                .settings
                .fps_limit,
            120
        );
    }

    #[test]
    fn three_way_ray_tracing_flags_and_legacy_config_migration() {
        // 1. Legacy JSON with `ray_tracing: true` and NO `ray_tracing_mode` migrates cleanly
        let legacy_json = r#"{"ray_tracing": true, "resolution": "4k"}"#;
        let mut legacy_hw: LaunchSettings = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy_hw.ray_tracing_mode, "");
        assert!(migrate_launch_settings_rt(&mut legacy_hw, true));
        assert_eq!(legacy_hw.ray_tracing_mode, "hw");
        assert!(legacy_hw.ray_tracing);

        let mut legacy_sw: LaunchSettings = serde_json::from_str(legacy_json).unwrap();
        assert!(migrate_launch_settings_rt(&mut legacy_sw, false));
        assert_eq!(legacy_sw.ray_tracing_mode, "sw");
        assert!(legacy_sw.ray_tracing);

        // 2. Explicit `"sw"` emits VICTORY_BVH_BUILDER=1 + VICTORY_RAYS=1 (not VICTORY_HW_RT)
        let sw_args = build_play_args(Path::new(r"D:\Title\sample.exe"), &legacy_sw);
        assert!(sw_args.contains(&"VICTORY_BVH_BUILDER=1".to_owned()));
        assert!(sw_args.contains(&"VICTORY_RAYS=1".to_owned()));
        assert!(!sw_args.iter().any(|a| a.contains("VICTORY_HW_RT")));

        // 3. Explicit `"hw"` emits VICTORY_HW_RT=1 + VICTORY_RAYS=1 (not VICTORY_BVH_BUILDER)
        let hw_args = build_play_args(Path::new(r"D:\Title\sample.exe"), &legacy_hw);
        assert!(hw_args.contains(&"VICTORY_HW_RT=1".to_owned()));
        assert!(hw_args.contains(&"VICTORY_RAYS=1".to_owned()));
        assert!(!hw_args.iter().any(|a| a.contains("VICTORY_BVH_BUILDER")));

        // 4. `"off"` explicitly emits VICTORY_HW_RT=0 (so v2.0 never leaves HW RT on) and no SW RT flags
        let off_args = build_play_args(Path::new(r"D:\Title\sample.exe"), &LaunchSettings::default());
        assert!(off_args.contains(&"VICTORY_HW_RT=0".to_owned()));
        assert!(!off_args.contains(&"VICTORY_HW_RT=1".to_owned()));
        assert!(!off_args.iter().any(|a| a.contains("VICTORY_BVH_BUILDER")));
        assert!(!off_args.iter().any(|a| a.contains("VICTORY_RAYS")));

        // 5. Version gate for v2026.12.03.08+ and v2.0+
        assert!(!version_supports_hw_rt("v2026.12.03.07"));
        assert!(!version_supports_hw_rt("v2026.12.03.04"));
        assert!(version_supports_hw_rt("v2026.12.03.08"));
        assert!(version_supports_hw_rt("v2026.12.03.12"));
        assert!(version_supports_hw_rt("v2.0.0"));
        assert!(version_supports_hw_rt("v2026.12.06.01-test.1"));
        assert!(version_supports_hw_rt("local"));
    }

    #[test]
    fn build_play_args_for_v2_fixes_rt_off_series_s_res_cache_and_v1_flags() {
        // 1. RT Off on v2.0 + Series S 1080p explicitly disables HW RT and passes --res 1080p
        let mut s = LaunchSettings::default();
        s.console_profile = "series-s".to_owned();
        s.series_s_res = "1080".to_owned();
        s.ray_tracing = false;
        s.ray_tracing_mode = "off".to_owned();
        s.cache_dir = Some(r"D:\MiniVICache".to_owned());
        s.data_dir = Some(r"D:\MiniVISaves".to_owned());

        let v2_off = build_play_args_for_build(
            Path::new(r"D:\Title\sample.exe"),
            &s,
            "VICTORY_",
            true,
        );
        assert!(v2_off.contains(&"--series-s".to_owned()));
        assert!(v2_off.windows(2).any(|w| w == ["--res", "1080p"]));
        assert!(v2_off.contains(&"VICTORY_HW_RT=0".to_owned()));
        assert!(v2_off.contains(&"LARP_HW_RT=0".to_owned()));
        assert!(v2_off.contains(&r"VICTORY_CACHE_DIR=D:\MiniVICache".to_owned()));
        assert!(v2_off.contains(&r"LARP_CACHE_DIR=D:\MiniVICache".to_owned()));
        assert!(v2_off.contains(&r"VICTORY_DATA_DIR=D:\MiniVISaves".to_owned()));
        assert!(v2_off.contains(&r"LARP_DATA_DIR=D:\MiniVISaves".to_owned()));
        assert!(!v2_off.iter().any(|a| a.contains("VICTORY_RAYS")));
        assert!(!v2_off.iter().any(|a| a.contains("VICTORY_BVH_BUILDER")));

        // 2. Series S 900p and 720p presets map cleanly; legacy 626/540 map safely to 720p
        assert_eq!(series_s_res_to_v2_preset("1080"), "1080p");
        assert_eq!(series_s_res_to_v2_preset("900"), "900p");
        assert_eq!(series_s_res_to_v2_preset("720"), "720p");
        assert_eq!(series_s_res_to_v2_preset("626"), "720p");
        assert_eq!(series_s_res_to_v2_preset("540"), "720p");

        // 3. HW RT on v2.0 emits VICTORY_HW_RT=1 without dead v1-only VICTORY_RAYS=1
        let mut s_hw = s.clone();
        s_hw.ray_tracing = true;
        s_hw.ray_tracing_mode = "hw".to_owned();
        let v2_hw = build_play_args_for_build(
            Path::new(r"D:\Title\sample.exe"),
            &s_hw,
            "VICTORY_",
            true,
        );
        assert!(v2_hw.contains(&"VICTORY_HW_RT=1".to_owned()));
        assert!(v2_hw.contains(&"LARP_HW_RT=1".to_owned()));
        assert!(!v2_hw.iter().any(|a| a.contains("VICTORY_RAYS")));
        assert!(!v2_hw.iter().any(|a| a.contains("LARP_HW_RT=0")));

        // 4. Legacy SW RT saved from v1 does not leak dead v1 flags onto v2.0 and disables HW RT
        let mut s_sw = s.clone();
        s_sw.ray_tracing = true;
        s_sw.ray_tracing_mode = "sw".to_owned();
        let v2_sw = build_play_args_for_build(
            Path::new(r"D:\Title\sample.exe"),
            &s_sw,
            "VICTORY_",
            true,
        );
        assert!(v2_sw.contains(&"VICTORY_HW_RT=0".to_owned()));
        assert!(v2_sw.contains(&"LARP_HW_RT=0".to_owned()));
        assert!(!v2_sw.iter().any(|a| a.contains("BVH_BUILDER")));
        assert!(!v2_sw.iter().any(|a| a.contains("AMBIENT_RT")));
        assert!(!v2_sw.iter().any(|a| a.contains("FIRSTLANE_OWN")));

        // 5. build_storage_env routes both VICTORY_* and LARP_* cache/data env vars
        let env = build_storage_env(Path::new(r"C:\Users\Test\AppData\Local\victory"), &s);
        assert!(env.contains(&("VICTORY_DATA_DIR".to_owned(), r"D:\MiniVISaves".to_owned())));
        assert!(env.contains(&("LARP_DATA_DIR".to_owned(), r"D:\MiniVISaves".to_owned())));
        assert!(env.contains(&("VICTORY_CACHE_DIR".to_owned(), r"D:\MiniVICache".to_owned())));
        assert!(env.contains(&("LARP_CACHE_DIR".to_owned(), r"D:\MiniVICache".to_owned())));

        // 6. normalize_env_override accepts LARP_* overrides cleanly
        assert_eq!(
            normalize_env_override("LARP_STREAM_BUDGET=2500", "1"),
            Some(("LARP_STREAM_BUDGET".to_owned(), "2500".to_owned()))
        );
    }

    #[test]
    fn cold_launch_notice_auto_dismisses_after_two_launches_per_version() {
        let mut cfg = LauncherConfig::default();
        assert_eq!(cfg.last_warmed_minivi_version, None);

        record_minivi_version_launch(&mut cfg, "v2026.12.03.08");
        assert_eq!(cfg.cold_launch_count, 1);
        assert_eq!(cfg.last_warmed_minivi_version, None);

        record_minivi_version_launch(&mut cfg, "v2026.12.03.08");
        assert_eq!(cfg.cold_launch_count, 2);
        assert_eq!(
            cfg.last_warmed_minivi_version.as_deref(),
            Some("v2026.12.03.08")
        );

        // Updating to a newer MiniVI build triggers the notice again until 2 launches on the new version
        record_minivi_version_launch(&mut cfg, "v2026.12.03.09");
        assert_eq!(cfg.cold_launch_count, 1);
        assert_eq!(
            cfg.last_warmed_minivi_version.as_deref(),
            Some("v2026.12.03.08")
        );

        record_minivi_version_launch(&mut cfg, "v2026.12.03.09");
        assert_eq!(cfg.cold_launch_count, 2);
        assert_eq!(
            cfg.last_warmed_minivi_version.as_deref(),
            Some("v2026.12.03.09")
        );
    }

    #[test]
    fn rejects_minivi_launcher_and_installer_exes_as_game_executable() {
        let dir = tempfile::tempdir().unwrap();
        let bad_names = [
            "MiniXS.exe",
            "minixs.exe",
            "MiniXS-Launcher-setup.exe",
            "MiniVI.exe",
            "minivi.exe",
            "victory.exe",
            "MiniVI-Launcher.exe",
            "MiniVI-Launcher-portable.exe",
            "MiniVI-Launcher-setup.exe",
            "AppSetup.exe",
            "My_Installer.EXE",
        ];
        for name in bad_names {
            assert!(
                is_disallowed_game_exe_name(name),
                "expected {name} to be disallowed as game executable"
            );
            let p = dir.path().join(name);
            std::fs::write(&p, b"MZ").unwrap();
            let err = validate_game_exe_path(&p).unwrap_err();
            assert!(
                err.contains("That's MiniXS or the launcher, not a game executable."),
                "unexpected error for {name}: {err}"
            );
            assert!(err.contains("MicrosoftGame.config"));
        }

        // Valid Xbox/GDK game executable passes cleanly
        let good_exe = dir.path().join("sample_game.exe");
        std::fs::write(&good_exe, b"MZ").unwrap();
        assert!(!is_disallowed_game_exe_name("sample_game.exe"));
        assert!(validate_game_exe_path(&good_exe).is_ok());
    }

    #[test]
    fn rejects_minivi_launcher_and_source_folders_as_game_folder() {
        // 1. Folder containing MiniVI.exe / MiniXS.exe only
        let minivi_dir = tempfile::tempdir().unwrap();
        std::fs::write(minivi_dir.path().join("MiniVI.exe"), b"MZ").unwrap();
        let err = validate_game_dir_path(minivi_dir.path()).unwrap_err();
        assert!(err.contains("MiniXS build folder"), "got: {err}");
        assert!(err.contains("MicrosoftGame.config"), "got: {err}");

        let minixs_dir = tempfile::tempdir().unwrap();
        std::fs::write(minixs_dir.path().join("MiniXS.exe"), b"MZ").unwrap();
        let err_xs = validate_game_dir_path(minixs_dir.path()).unwrap_err();
        assert!(err_xs.contains("MiniXS build folder"), "got: {err_xs}");

        // 2. Folder containing MiniVI-Launcher.exe only
        let launcher_dir = tempfile::tempdir().unwrap();
        std::fs::write(launcher_dir.path().join("MiniVI-Launcher.exe"), b"MZ").unwrap();
        let err = validate_game_dir_path(launcher_dir.path()).unwrap_err();
        assert!(err.contains("MiniXS Launcher folder"), "got: {err}");

        // 3. Source folder containing Cargo.toml or package.json
        let cargo_dir = tempfile::tempdir().unwrap();
        std::fs::write(cargo_dir.path().join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        let err = validate_game_dir_path(cargo_dir.path()).unwrap_err();
        assert!(err.contains("source folder"), "got: {err}");

        let pkg_dir = tempfile::tempdir().unwrap();
        std::fs::write(pkg_dir.path().join("package.json"), "{}").unwrap();
        let err = validate_game_dir_path(pkg_dir.path()).unwrap_err();
        assert!(err.contains("source folder"), "got: {err}");

        // 4. Valid Xbox/GDK game folder with MicrosoftGame.config passes
        let game_dir = tempfile::tempdir().unwrap();
        std::fs::write(
            game_dir.path().join("MicrosoftGame.config"),
            r#"<Game configVersion="1"><ExecutableList><Executable Name="sample_game.exe" /></ExecutableList></Game>"#,
        )
        .unwrap();
        std::fs::write(game_dir.path().join("sample_game.exe"), b"MZ").unwrap();
        assert!(validate_game_dir_path(game_dir.path()).is_ok());

        // 5. Folder with a valid game .exe (no manifest) also passes
        let exe_only_dir = tempfile::tempdir().unwrap();
        std::fs::write(exe_only_dir.path().join("sample_game.exe"), b"MZ").unwrap();
        assert!(validate_game_dir_path(exe_only_dir.path()).is_ok());
    }

    #[test]
    fn load_config_auto_migrates_legacy_workers_dev_telemetry_endpoint() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.json");

        // Saved legacy workers.dev endpoint migrates to None (so compiled-in https://api.minixs.dev is used)
        let mut legacy = LauncherConfig::default();
        legacy.telemetry_endpoint_url = Some(
            "https://minivi-launcher-telemetry.androtim2006-cloudflare.workers.dev/".to_owned(),
        );
        save_config_to(&cfg_path, &legacy).unwrap();
        let loaded = load_config_from(&cfg_path);
        assert_eq!(loaded.telemetry_endpoint_url, None);

        // Explicit custom third-party/staging endpoint override is preserved
        let mut custom = LauncherConfig::default();
        custom.telemetry_endpoint_url = Some("https://staging.minixs.dev".to_owned());
        save_config_to(&cfg_path, &custom).unwrap();
        let loaded_custom = load_config_from(&cfg_path);
        assert_eq!(
            loaded_custom.telemetry_endpoint_url.as_deref(),
            Some("https://staging.minixs.dev")
        );
    }

    #[test]
    fn config_without_linux_runner_loads_default_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("config.json");

        let mut val = serde_json::to_value(LauncherConfig::default()).unwrap();
        val.as_object_mut().unwrap().remove("linux_runner");
        std::fs::write(&cfg_path, serde_json::to_string_pretty(&val).unwrap()).unwrap();

        let loaded = load_config_from(&cfg_path);
        assert_eq!(loaded.linux_runner, crate::wine::LinuxRunnerConfig::default());

        let mut custom = loaded;
        custom.linux_runner = crate::wine::LinuxRunnerConfig {
            kind: crate::wine::RunnerKind::Proton,
            command: Some("/opt/proton/proton".to_owned()),
            prefix: Some("/home/user/pfx".to_owned()),
            env: vec![("DXVK_HUD".to_owned(), "fps".to_owned())],
        };
        save_config_to(&cfg_path, &custom).unwrap();
        let roundtripped = load_config_from(&cfg_path);
        assert_eq!(roundtripped.linux_runner, custom.linux_runner);
    }

    #[test]
    fn linux_data_dir_prefers_xdg() {
        assert_eq!(
            linux_launcher_data_dir(Some("/x"), Some("/h")),
            PathBuf::from("/x/minixs-launcher")
        );
        assert_eq!(
            linux_launcher_data_dir(None, Some("/h")),
            PathBuf::from("/h/.local/share/minixs-launcher")
        );
        assert_eq!(
            linux_launcher_data_dir(Some("  "), Some("/h")),
            PathBuf::from("/h/.local/share/minixs-launcher")
        );
    }

    #[test]
    fn linux_victory_home_inside_prefix() {
        let pfx = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(pfx.path().join("pfx/drive_c/users/steamuser/AppData/Local"))
            .unwrap();
        let runner = crate::wine::LinuxRunnerConfig {
            prefix: Some(pfx.path().to_string_lossy().into_owned()),
            ..Default::default()
        };
        let home = linux_victory_home(&runner).unwrap();
        assert!(home.ends_with("AppData/Local/victory"), "got: {home:?}");

        let empty = tempfile::tempdir().unwrap();
        let empty_runner = crate::wine::LinuxRunnerConfig {
            prefix: Some(empty.path().to_string_lossy().into_owned()),
            ..Default::default()
        };
        assert_eq!(linux_victory_home(&empty_runner), None);
    }

    #[test]
    fn hdr_emits_larp_hdr_only_on_v2_builds_and_validates_game_dir_structure() {
        let mut s = LaunchSettings::default();
        s.hdr = true;
        let v2_args = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            true,
        );
        assert!(v2_args.contains(&"LARP_HDR=1".to_owned()));

        let v1_args = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            false,
        );
        assert!(!v1_args.contains(&"LARP_HDR=1".to_owned()));

        // Flattened folder without `data\` fails structure sanity check
        let flat = tempfile::tempdir().unwrap();
        let flat_exe = flat.path().join("sample_game.exe");
        std::fs::write(&flat_exe, b"MZ").unwrap();
        let err = validate_game_dir_structure(&flat_exe).unwrap_err();
        assert!(err.contains("data\\"), "got: {err}");

        // Intact folder with `data\` passes cleanly
        std::fs::create_dir_all(flat.path().join("data")).unwrap();
        assert!(validate_game_dir_structure(&flat_exe).is_ok());
    }

    #[test]
    fn preload_threads_omits_on_auto_and_emits_larp_preload_threads_when_set() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = LaunchSettings::default();
        assert_eq!(s.preload_threads, "auto");

        // Auto omits LARP_PRELOAD_THREADS from both CLI args and play/warmup env
        let auto_args = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            true,
        );
        assert!(
            !auto_args.iter().any(|a| a.starts_with("LARP_PRELOAD_THREADS=")),
            "Auto must omit LARP_PRELOAD_THREADS from CLI args"
        );
        let auto_env = build_play_env(dir.path(), &s);
        assert!(
            !auto_env.iter().any(|(k, _)| k == "LARP_PRELOAD_THREADS"),
            "Auto must omit LARP_PRELOAD_THREADS from env"
        );

        // Explicit presets emit exact lowercase values on v2.0 builds and warmup env
        for level in ["low", "medium", "high", "max"] {
            s.preload_threads = level.to_owned();
            let v2_args = build_play_args_for_build(
                Path::new(r"D:\Title\sample_title.exe"),
                &s,
                "VICTORY_",
                true,
            );
            assert!(
                v2_args.contains(&format!("LARP_PRELOAD_THREADS={level}")),
                "expected LARP_PRELOAD_THREADS={level} in v2 args"
            );
            let v1_args = build_play_args_for_build(
                Path::new(r"D:\Title\sample_title.exe"),
                &s,
                "VICTORY_",
                false,
            );
            assert!(
                !v1_args.iter().any(|a| a.starts_with("LARP_PRELOAD_THREADS=")),
                "v1 args must not emit LARP_PRELOAD_THREADS"
            );
            let env = build_play_env(dir.path(), &s);
            assert!(
                env.iter()
                    .any(|(k, v)| k == "LARP_PRELOAD_THREADS" && v == level),
                "expected LARP_PRELOAD_THREADS={level} in env"
            );
        }
    }

    #[test]
    fn stream_budget_emits_cli_flag_on_v2_and_safe_profile_is_builtin() {
        assert!(is_builtin_profile_id("safe-8gb-16gb"));
        let mut s = LaunchSettings::default();
        s.console_profile = "series-s".to_owned();
        s.stream_budget_mb = Some(2000);

        let v2_args = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            true,
        );
        let idx = v2_args
            .iter()
            .position(|a| a == "--stream-budget")
            .expect("expected --stream-budget on v2");
        assert_eq!(v2_args.get(idx + 1).map(String::as_str), Some("2000"));

        let v1_args = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            false,
        );
        assert!(!v1_args.iter().any(|a| a == "--stream-budget"));
    }

    #[test]
    fn reconcile_builtin_profiles_repairs_portwatch_lab_rt_off_and_8gb_budgets() {
        // Version parser check for v2.1+ DXGI Auto Stream Budget
        assert!(is_minivi_v2_1_or_newer(Some("v2.1.0")));
        assert!(is_minivi_v2_1_or_newer(Some("v2.1.0-rc.5")));
        assert!(is_minivi_v2_1_or_newer(Some("v2.2.0")));
        assert!(is_minivi_v2_1_or_newer(Some("local")));
        assert!(is_minivi_v2_1_or_newer(None));
        assert!(!is_minivi_v2_1_or_newer(Some("v2.0.0")));
        assert!(!is_minivi_v2_1_or_newer(Some("v2.0.1")));
        assert!(!is_minivi_v2_1_or_newer(Some("v2026.12.06.04")));

        // 1. On MiniXS v2.1+, stale hardcoded 2000/2500/1600 caps are cleared back to None (Auto)
        let mut cfg = LauncherConfig::default();
        cfg.active_profile_id = "portwatch-lab".to_owned();
        cfg.launch_settings.ray_tracing = true;
        cfg.launch_settings.ray_tracing_mode = "hw".to_owned();

        cfg.profiles.push(LaunchProfile {
            id: "portwatch-lab".to_owned(),
            name: "PortWatch Lab Report".to_owned(),
            description: "Lab".to_owned(),
            settings: LaunchSettings {
                resolution: "4k".to_owned(),
                ray_tracing: true,
                ray_tracing_mode: "hw".to_owned(),
                ..LaunchSettings::default()
            },
        });
        cfg.profiles.push(LaunchProfile {
            id: "portwatch-lab-rt".to_owned(),
            name: "PortWatch Lab Report (RT On)".to_owned(),
            description: "Lab RT".to_owned(),
            settings: LaunchSettings {
                resolution: "4k".to_owned(),
                ray_tracing: true,
                ray_tracing_mode: "hw".to_owned(),
                stream_budget_mb: Some(1600),
                ..LaunchSettings::default()
            },
        });
        cfg.profiles.push(LaunchProfile {
            id: "safe-8gb-16gb".to_owned(),
            name: "8 GB VRAM / 16 GB RAM Safe".to_owned(),
            description: "Safe --stream-budget 2000".to_owned(),
            settings: LaunchSettings {
                console_profile: "series-s".to_owned(),
                ray_tracing: false,
                ray_tracing_mode: "off".to_owned(),
                stream_budget_mb: Some(2000),
                ..LaunchSettings::default()
            },
        });

        assert!(reconcile_builtin_profiles_for_version(
            &mut cfg,
            true,
            Some("v2.1.0")
        ));

        let pw = cfg.profiles.iter().find(|p| p.id == "portwatch-lab").unwrap();
        assert!(!pw.settings.ray_tracing);
        assert_eq!(pw.settings.ray_tracing_mode, "off");
        assert!(!cfg.launch_settings.ray_tracing);
        assert_eq!(cfg.launch_settings.ray_tracing_mode, "off");

        let pw_rt = cfg
            .profiles
            .iter()
            .find(|p| p.id == "portwatch-lab-rt")
            .unwrap();
        assert_eq!(pw_rt.settings.stream_budget_mb, None);

        let safe = cfg.profiles.iter().find(|p| p.id == "safe-8gb-16gb").unwrap();
        assert_eq!(safe.settings.stream_budget_mb, None);
        assert!(safe
            .description
            .contains("Auto Stream Budget (DXGI Smart Memory)"));

        // Second pass is idempotent
        assert!(!reconcile_builtin_profiles_for_version(
            &mut cfg,
            true,
            Some("v2.1.0")
        ));

        // 2. On pre-2.1 builds (`v2.0.0`), 8 GB fallback budgets (2000 / 1600) are preserved
        let mut cfg_v20 = LauncherConfig::default();
        cfg_v20.profiles.push(LaunchProfile {
            id: "portwatch-lab-rt".to_owned(),
            name: "PortWatch Lab Report (RT On)".to_owned(),
            description: "Lab RT".to_owned(),
            settings: LaunchSettings {
                resolution: "4k".to_owned(),
                ray_tracing: true,
                ray_tracing_mode: "hw".to_owned(),
                stream_budget_mb: None,
                ..LaunchSettings::default()
            },
        });
        cfg_v20.profiles.push(LaunchProfile {
            id: "safe-8gb-16gb".to_owned(),
            name: "8 GB VRAM / 16 GB RAM Safe".to_owned(),
            description: "Safe --stream-budget 2500".to_owned(),
            settings: LaunchSettings {
                console_profile: "series-s".to_owned(),
                ray_tracing: false,
                ray_tracing_mode: "off".to_owned(),
                stream_budget_mb: Some(2500),
                ..LaunchSettings::default()
            },
        });
        assert!(reconcile_builtin_profiles_for_version(
            &mut cfg_v20,
            true,
            Some("v2.0.0")
        ));
        assert_eq!(
            cfg_v20
                .profiles
                .iter()
                .find(|p| p.id == "portwatch-lab-rt")
                .unwrap()
                .settings
                .stream_budget_mb,
            Some(1600)
        );
        assert_eq!(
            cfg_v20
                .profiles
                .iter()
                .find(|p| p.id == "safe-8gb-16gb")
                .unwrap()
                .settings
                .stream_budget_mb,
            Some(2000)
        );
    }

    #[test]
    fn v2_mouse_keyboard_and_larp_env_var_parity() {
        let dir = tempfile::tempdir().unwrap();

        // 1. mouse_keyboard = true on v2.0+ emits --set LARP_CONTROLS=mnk & --set LARP_PROMPTS=keys
        //    plus every other toggle emits its corresponding LARP_* env var on v2.0+
        let mut s = LaunchSettings::default();
        s.upscaler = "fsr".to_owned();
        s.ray_tracing = true;
        s.ray_tracing_mode = "hw".to_owned();
        s.fullscreen = true;
        s.hdr = true;
        s.stats_overlay = true;
        s.dred_mode = "light".to_owned();
        s.log_level = "debug".to_owned();
        s.gpu_adapter = Some("NVIDIA GeForce RTX 4060 Ti".to_owned());
        s.skip_intro = true;
        s.mouse_keyboard = true;
        s.cache_dir = Some(r"E:\MiniXS-Cache".to_owned());
        s.data_dir = Some(r"E:\MiniXS-Saves".to_owned());

        let v2_mnk = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            true,
        );
        assert!(v2_mnk.windows(2).any(|w| w == ["--set", "LARP_CONTROLS=mnk"]));
        assert!(v2_mnk.windows(2).any(|w| w == ["--set", "LARP_PROMPTS=keys"]));
        assert!(v2_mnk.windows(2).any(|w| w == ["--set", "LARP_UPSCALER=fsr"]));
        assert!(v2_mnk.windows(2).any(|w| w == ["--set", "LARP_HW_RT=1"]));
        assert!(v2_mnk
            .windows(2)
            .any(|w| w == ["--set", "LARP_DISPLAY_MODE=borderless"]));
        assert!(v2_mnk.windows(2).any(|w| w == ["--set", "LARP_HDR=1"]));
        assert!(v2_mnk.windows(2).any(|w| w == ["--set", "LARP_PERF_OVERLAY=1"]));
        assert!(v2_mnk.windows(2).any(|w| w == ["--set", "LARP_D3D12_DRED=1"]));
        assert!(v2_mnk.windows(2).any(|w| w == ["--set", "LARP_LOG=debug"]));
        assert!(v2_mnk
            .windows(2)
            .any(|w| w == ["--set", "LARP_ADAPTER=NVIDIA GeForce RTX 4060 Ti"]));
        // Skip Intro Videos asks v2 for the intro alone: `SKIP_BINK`, under either name, would
        // also skip the in-world TV's movies.
        assert!(v2_mnk.windows(2).any(|w| w == ["--set", "LARP_SKIP_INTRO=1"]));
        assert!(!v2_mnk.iter().any(|a| a.contains("SKIP_BINK")));
        assert!(v2_mnk
            .windows(2)
            .any(|w| w == ["--set", r"LARP_CACHE_DIR=E:\MiniXS-Cache"]));
        assert!(v2_mnk
            .windows(2)
            .any(|w| w == ["--set", r"LARP_DATA_DIR=E:\MiniXS-Saves"]));

        // Legacy v1 build does NOT emit LARP_CONTROLS / LARP_PROMPTS or CLI VICTORY_MNK
        let v1_mnk = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            false,
        );
        assert!(!v1_mnk.iter().any(|a| a.starts_with("LARP_CONTROLS=")));
        assert!(!v1_mnk.iter().any(|a| a.starts_with("LARP_PROMPTS=")));
        assert!(!v1_mnk.iter().any(|a| a.contains("VICTORY_MNK")));

        // 2. mouse_keyboard = false on v2.0+ does NOT force LARP_CONTROLS=mnk or LARP_PROMPTS=keys
        //    so controllers work out of the box (LARP_CONTROLS=auto / LARP_PROMPTS=auto)
        let mut s_pad = s.clone();
        s_pad.mouse_keyboard = false;
        let v2_pad = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s_pad,
            "VICTORY_",
            true,
        );
        assert!(!v2_pad.iter().any(|a| a.starts_with("LARP_CONTROLS=")));
        assert!(!v2_pad.iter().any(|a| a.starts_with("LARP_PROMPTS=")));

        // 3. build_play_env emits both VICTORY_* and LARP_* console/restart/screenshot env vars
        let env = build_play_env(dir.path(), &s);
        assert!(env.contains(&("VICTORY_NO_CONSOLE".to_owned(), "1".to_owned())));
        assert!(env.contains(&("LARP_NO_CONSOLE".to_owned(), "1".to_owned())));
        assert!(env.contains(&("VICTORY_RESTART_EXIT_CODE".to_owned(), "75".to_owned())));
        assert!(env.contains(&("LARP_RESTART_EXIT_CODE".to_owned(), "75".to_owned())));
        assert!(env.contains(&(
            "LARP_SCREENSHOT_DIR".to_owned(),
            crate::screenshots::screenshots_dir(dir.path())
                .to_string_lossy()
                .into_owned(),
        )));
    }

    #[test]
    fn save_backup_restore_and_import_roundtrip_is_clean_and_safe() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("victory");
        let active_data = home.join("data");
        let slot_dir = active_data.join(DEFAULT_SAVE_STORAGE_SUBDIR);
        std::fs::create_dir_all(&slot_dir).unwrap();
        std::fs::write(slot_dir.join("slot_a.bin"), b"save-v1").unwrap();

        // 1. Create a manual local backup
        let b1 = create_save_backup(&home, &active_data, Some("Before QA Test")).unwrap();
        assert_eq!(b1.file_count, 1);
        assert!(b1.id.ends_with("-before-qa-test"));
        assert!(Path::new(&b1.path)
            .join(DEFAULT_SAVE_STORAGE_SUBDIR)
            .join("slot_a.bin")
            .is_file());
        assert_eq!(list_save_backups(&home).len(), 1);

        // 2. Import an external user folder (containing nested 00000000-...) auto-creates pre-import backup
        let ext = dir.path().join("my-other-saves");
        let ext_slot = ext.join(DEFAULT_SAVE_STORAGE_SUBDIR);
        std::fs::create_dir_all(&ext_slot).unwrap();
        std::fs::write(ext_slot.join("slot_b.bin"), b"imported-v2").unwrap();
        let (copied, pre_import) = import_save_folder(&home, &active_data, &ext, None).unwrap();
        assert_eq!(copied, 1);
        assert!(pre_import.is_some());
        assert!(slot_dir.join("slot_b.bin").is_file());
        assert!(!slot_dir.join("slot_a.bin").is_file());

        // 3. Restore original backup -> auto-creates pre-restore safety backup and restores slot_a.bin
        let pre_restore = restore_save_backup(&home, &active_data, &b1.id).unwrap();
        assert!(pre_restore.is_some());
        assert_eq!(std::fs::read(slot_dir.join("slot_a.bin")).unwrap(), b"save-v1");
        assert!(!slot_dir.join("slot_b.bin").is_file());

        // 4. Rejects path traversal & self-import & game folder import
        assert!(delete_save_backup(&home, "../data").is_err());
        assert!(restore_save_backup(&home, &active_data, "..\\data").is_err());
        assert!(import_save_folder(&home, &active_data, &slot_dir, None).is_err());

        // 5. Deleting backup removes only that folder
        delete_save_backup(&home, &b1.id).unwrap();
        assert!(!Path::new(&b1.path).exists());
    }

    #[test]
    fn v2_deep_xgamesave_tree_backup_restore_and_normalized_import_have_zero_double_nesting() {
        let dir = tempfile::tempdir().unwrap();
        let victory_home = dir.path().join("victory");
        let active_data = victory_home.join("data");
        let larp_data = dir.path().join("larp").join("data");

        // Build realistic 6-level LarpCity / MiniXS v2.1 XGameSave tree:
        // larp/data/7952987A/saves/0009000000000001/<scid>/<container>/sub/save.blob
        let larp_saves = v2_saves_slot_dir(&larp_data);
        let deep_blob_dir = larp_saves
            .join("0009000000000001")
            .join("00000000-0000-0000-0000-00007952987a")
            .join("container_slot_0")
            .join("nested_meta");
        std::fs::create_dir_all(&deep_blob_dir).unwrap();
        std::fs::write(deep_blob_dir.join("blob.bin"), b"deep-xgamesave-v2").unwrap();

        // 1. LarpCity migration source is detected automatically
        let sources = detect_migratable_save_sources(&victory_home, &active_data);
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].kind, "larpcity");
        assert_eq!(sources[0].file_count, 1);

        // 2. Test importing from ALL 4 picker levels (data, 7952987A, 7952987A/saves, 0009000000000001)
        let expected_blob = v2_saves_slot_dir(&active_data)
            .join("0009000000000001")
            .join("00000000-0000-0000-0000-00007952987a")
            .join("container_slot_0")
            .join("nested_meta")
            .join("blob.bin");
        let picker_levels = [
            larp_data.clone(),
            larp_data.join("7952987A"),
            larp_saves.clone(),
            larp_saves.join("0009000000000001"),
        ];
        for src in picker_levels {
            if active_data.exists() {
                std::fs::remove_dir_all(&active_data).unwrap();
            }
            let (copied, _) = import_save_folder(&victory_home, &active_data, &src, None).unwrap();
            assert_eq!(copied, 1);
            assert_eq!(
                std::fs::read(&expected_blob).unwrap(),
                b"deep-xgamesave-v2",
                "imported from {} should land cleanly without double-nesting",
                src.display()
            );
            assert!(
                !v2_saves_slot_dir(&active_data).join("saves").exists(),
                "must never double-nest saves/saves when importing from {}",
                src.display()
            );
        }

        // 3. Backup & Restore roundtrip on the 6-level deep v2 tree
        let b = create_save_backup(&victory_home, &active_data, Some("v2-deep")).unwrap();
        assert_eq!(b.file_count, 1);
        std::fs::write(&expected_blob, b"modified-after-backup").unwrap();
        restore_save_backup(&victory_home, &active_data, &b.id).unwrap();
        assert_eq!(std::fs::read(&expected_blob).unwrap(), b"deep-xgamesave-v2");
    }

    #[test]
    fn legacy_v1_and_raw_container_import_lands_under_v2_xuid_scid_path() {
        let dir = tempfile::tempdir().unwrap();
        let victory_home = dir.path().join("victory");
        let active_data = victory_home.join("data");

        let expected_scid_root = v2_saves_slot_dir(&active_data)
            .join(DEFAULT_V2_SAVE_XUID)
            .join(LEGACY_V1_SAVE_STORAGE_SUBDIR);

        // Case A: parent containing legacy v1 `00000000-0000-0000-0000-00007952987a`
        let legacy_parent = dir.path().join("legacy-parent");
        let legacy_scid = legacy_parent.join(LEGACY_V1_SAVE_STORAGE_SUBDIR);
        let sarc_v1 = legacy_scid.join("SARC_AutoSave_001").join("v1");
        std::fs::create_dir_all(&sarc_v1).unwrap();
        std::fs::write(sarc_v1.join("0"), b"legacy-sarc-save").unwrap();

        let (copied_a, _) =
            import_save_folder(&victory_home, &active_data, &legacy_parent, None).unwrap();
        assert_eq!(copied_a, 1);
        assert_eq!(
            std::fs::read(expected_scid_root.join("SARC_AutoSave_001").join("v1").join("0"))
                .unwrap(),
            b"legacy-sarc-save"
        );

        // Case B: selecting the `00000000-0000-0000-0000-00007952987a` leaf folder directly
        std::fs::remove_dir_all(&active_data).unwrap();
        let (copied_b, _) =
            import_save_folder(&victory_home, &active_data, &legacy_scid, None).unwrap();
        assert_eq!(copied_b, 1);
        assert_eq!(
            std::fs::read(expected_scid_root.join("SARC_AutoSave_001").join("v1").join("0"))
                .unwrap(),
            b"legacy-sarc-save"
        );

        // Case C: raw folder directly containing `Player*` / `SARC*` containers
        std::fs::remove_dir_all(&active_data).unwrap();
        let raw_dir = dir.path().join("my-exported-containers");
        let player_v1 = raw_dir.join("PlayerProfile").join("v2");
        std::fs::create_dir_all(&player_v1).unwrap();
        std::fs::write(player_v1.join("0"), b"raw-player-save").unwrap();

        let (copied_c, _) =
            import_save_folder(&victory_home, &active_data, &raw_dir, None).unwrap();
        assert_eq!(copied_c, 1);
        assert_eq!(
            std::fs::read(expected_scid_root.join("PlayerProfile").join("v2").join("0")).unwrap(),
            b"raw-player-save"
        );
    }

    #[test]
    fn portwatch_lab_profile_switch_preserves_and_restores_custom_settings() {
        let mut cfg = LauncherConfig::default();
        cfg.launch_settings.resolution = "native".to_owned();
        cfg.launch_settings.stream_budget_mb = Some(2000);
        cfg.launch_settings.extra_vars = vec![
            EnvOverride {
                key: "LARP_MFG_UNLOCKER".to_owned(),
                value: "1".to_owned(),
                enabled: true,
            },
            EnvOverride {
                key: "LARP_HOST_NAME".to_owned(),
                value: "host.exe".to_owned(),
                enabled: true,
            },
        ];
        cfg.profiles.push(LaunchProfile {
            id: "portwatch-lab".to_owned(),
            name: "PortWatch Lab Report".to_owned(),
            description: "Lab".to_owned(),
            settings: LaunchSettings {
                resolution: "4k".to_owned(),
                ray_tracing: false,
                ray_tracing_mode: "off".to_owned(),
                fullscreen: true,
                ..LaunchSettings::default()
            },
        });
        cfg.profiles.push(LaunchProfile {
            id: "portwatch-lab-rt".to_owned(),
            name: "PortWatch Lab Report (RT On)".to_owned(),
            description: "Lab RT".to_owned(),
            settings: LaunchSettings {
                resolution: "4k".to_owned(),
                ray_tracing: true,
                ray_tracing_mode: "hw".to_owned(),
                fullscreen: true,
                ..LaunchSettings::default()
            },
        });

        // Switch from customized `default` -> `portwatch-lab` -> `portwatch-lab-rt` -> back to `default`
        select_profile_in_config(&mut cfg, "portwatch-lab").unwrap();
        assert_eq!(cfg.active_profile_id, "portwatch-lab");
        assert!(cfg.launch_settings.extra_vars.is_empty());
        assert_eq!(cfg.pre_lab_profile_id.as_deref(), Some("default"));

        // Toggle fullscreen in Lab, then switch to RT Lab
        cfg.launch_settings.fullscreen = false;
        select_profile_in_config(&mut cfg, "portwatch-lab-rt").unwrap();
        assert_eq!(cfg.active_profile_id, "portwatch-lab-rt");
        assert!(!cfg.launch_settings.fullscreen);
        assert_eq!(cfg.pre_lab_profile_id.as_deref(), Some("default"));

        // Switch back to `default`: custom settings & extra_vars must be restored verbatim!
        select_profile_in_config(&mut cfg, "default").unwrap();
        assert_eq!(cfg.active_profile_id, "default");
        assert!(cfg.pre_lab_profile_id.is_none());
        assert!(cfg.pre_lab_settings.is_none());
        assert_eq!(cfg.launch_settings.resolution, "native");
        assert_eq!(cfg.launch_settings.stream_budget_mb, Some(2000));
        assert_eq!(cfg.launch_settings.extra_vars.len(), 2);
        assert_eq!(cfg.launch_settings.extra_vars[0].key, "LARP_MFG_UNLOCKER");
    }

    #[test]
    fn portwatch_lab_isolation_locks_vanilla_flags_strips_overrides_and_sets_no_mods() {
        let dir = tempfile::tempdir().unwrap();
        let gpu = crate::hardware::GpuAdapterInfo {
            name: "NVIDIA GeForce RTX 4070".to_owned(),
            vendor: crate::hardware::GpuVendor::Nvidia,
            vendor_id: 0x10DE,
            device_id: 0x2786,
            vram_mb: 12288,
            vram_gb_label: "12 GB".to_owned(),
            shared_memory_mb: 16384,
            vram_tier: crate::hardware::VramTier::Mid10To12Gb,
            supports_dlss: true,
            supports_dlss_fg: true,
            older_rtx: false,
            supports_dxr11: true,
            supports_mesh_shaders: true,
        };
        let hw = crate::hardware::HardwareInfo {
            gpu: gpu.clone(),
            all_gpus: vec![gpu],
            system_ram_mb: 32768,
            system_ram_gb_label: "32 GB".to_owned(),
            os_name: "Windows 11".to_owned(),
            os_build: 22631,
            is_windows_10: false,
            cpu_logical_cores: 16,
            cpu_name: "Test CPU".to_owned(),
            gpu_driver: Some("572.16".to_owned()),
        };

        let mut custom = LaunchSettings::default();
        custom.console_profile = "series-s".to_owned();
        custom.resolution = "1080".to_owned();
        custom.frame_gen = "4x".to_owned();
        custom.fps_limit = 60;
        custom.dred_mode = "full".to_owned();
        custom.hdr = true;
        custom.fullscreen = false;
        custom.mouse_keyboard = true;
        custom.stream_budget_mb = Some(1600);
        custom.extra_vars = vec![
            EnvOverride {
                key: "LARP_STREAM_BUDGET".to_owned(),
                value: "1800".to_owned(),
                enabled: true,
            },
            EnvOverride {
                key: "LARP_MFG_UNLOCKER".to_owned(),
                value: "1".to_owned(),
                enabled: true,
            },
            EnvOverride {
                key: "LARP_MFG_UNLOCKER_DLL".to_owned(),
                value: "C:\\mods\\winmm.dll".to_owned(),
                enabled: true,
            },
            EnvOverride {
                key: "LARP_LOAD_DLLS".to_owned(),
                value: "a.dll".to_owned(),
                enabled: true,
            },
            EnvOverride {
                key: "VICTORY_LOAD_DLLS".to_owned(),
                value: "b.dll".to_owned(),
                enabled: true,
            },
            EnvOverride {
                key: "LARP_HOST_NAME".to_owned(),
                value: "host.exe".to_owned(),
                enabled: true,
            },
            EnvOverride {
                key: "LARP_CUSTOM_SWITCH".to_owned(),
                value: "99".to_owned(),
                enabled: true,
            },
        ];

        let isolated = build_portwatch_lab_isolated_settings(
            &hw,
            crate::hardware::PORTWATCH_LAB_PROFILE_ID,
            &custom,
            Some("v2.1.0"),
        );
        assert_eq!(isolated.console_profile, "series-x");
        assert_eq!(isolated.resolution, "4k");
        assert_eq!(isolated.frame_gen, "off");
        assert_eq!(isolated.fps_limit, 1000);
        assert_eq!(isolated.dred_mode, "off");
        assert!(!isolated.hdr);
        assert!(!isolated.fullscreen); // safe UX pref preserved
        assert!(isolated.mouse_keyboard); // safe UX pref preserved
        assert_eq!(isolated.stream_budget_mb, None);
        assert!(isolated.extra_vars.is_empty());

        let mut args = build_play_args_for_build(
            Path::new(r"C:\Game\Title.exe"),
            &isolated,
            "VICTORY_",
            true,
        );
        let mut env = build_play_env(dir.path(), &isolated);
        env.push(("LARP_MFG_UNLOCKER".to_owned(), "1".to_owned()));
        env.push(("LARP_STREAM_BUDGET".to_owned(), "1600".to_owned()));

        apply_portwatch_lab_isolation(&mut args, &mut env);

        assert!(args.iter().any(|a| a == "LARP_NO_MODS=1"));
        assert!(env.iter().any(|(k, v)| k == "LARP_NO_MODS" && v == "1"));
        assert!(!args.iter().any(|a| a == "--stream-budget"));
        for forbidden in PORTWATCH_LAB_STRIPPED_ENV_KEYS {
            assert!(
                !args.iter().any(|a| a.to_ascii_uppercase().starts_with(&format!("{forbidden}="))),
                "args should not contain {forbidden}"
            );
            assert!(
                !env.iter().any(|(k, _)| k.eq_ignore_ascii_case(forbidden)),
                "env should not contain {forbidden}"
            );
        }
        assert!(!args.iter().any(|a| a.contains("LARP_CUSTOM_SWITCH")));
    }

    #[test]
    fn detects_v2_larp_blobs_warm_manifest_and_skips_v1_warmup_on_v2_builds() {
        let root = tempfile::tempdir().unwrap();
        let victory_home = root.path().join("victory");
        let larp_blobs = root
            .path()
            .join("larp")
            .join("cache")
            .join("pipelines")
            .join("blobs-windows-v1-test");
        std::fs::create_dir_all(&victory_home).unwrap();
        std::fs::create_dir_all(&larp_blobs).unwrap();

        let settings = LaunchSettings::default();
        // Before manifest exists, empty cache is cold
        assert!(is_shader_cache_cold_for_build(
            &victory_home,
            &settings,
            Some("sha-v210"),
            &[]
        ));
        // Even on an empty cache, MiniXS v2.1.x MUST NEVER auto-run the legacy v1 `shaders` warmup
        assert!(!should_auto_run_v1_shader_warmup(
            &victory_home,
            &settings,
            "v2.1.0",
            Some("sha-v210"),
            &[]
        ));
        assert!(!should_auto_run_v1_shader_warmup(
            &victory_home,
            &settings,
            "v2.1.1-rc.1",
            Some("sha-v211"),
            &[]
        ));
        // Legacy v1 build with cold cache still triggers auto-warmup when auto_preload_first_run is true
        assert!(should_auto_run_v1_shader_warmup(
            &victory_home,
            &settings,
            "v2026.12.04.10",
            Some("sha-v1"),
            &[]
        ));

        // Writing `larp/cache/pipelines/blobs-windows-v1-test/warm-manifest-v1.bin` marks cache warm
        std::fs::write(larp_blobs.join("warm-manifest-v1.bin"), b"warm-manifest-data").unwrap();
        assert!(has_warm_manifest(&root.path().join("larp").join("cache")));
        assert!(!is_shader_cache_cold_for_build(
            &victory_home,
            &settings,
            Some("sha-v210"),
            &[]
        ));
    }

    #[test]
    fn v211_streamline_dlss_modes_keyboard_driving_and_empty_extra_vars() {
        let mut s = LaunchSettings::default();
        s.upscaler = "dlss".to_owned();
        s.dlss_mode = "ultra-quality".to_owned();
        s.frame_gen = "2x".to_owned();
        s.frame_gen_type = "dlss".to_owned();
        s.dlss_fg_backend = "streamline".to_owned();
        s.mouse_keyboard = true;
        s.keyboard_driving = true;
        s.extra_vars = vec![
            EnvOverride {
                key: "LARP_FSR_PATH".to_owned(),
                value: "   ".to_owned(),
                enabled: true,
            },
            EnvOverride {
                key: "LARP_CUSTOM_FLAG".to_owned(),
                value: "1".to_owned(),
                enabled: true,
            },
        ];

        let args = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            true,
        );
        assert!(args.windows(2).any(|w| w == ["--dlss", "ultra-quality"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--set", "LARP_FG_BACKEND=streamline"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--set", "LARP_KEYBOARD_DRIVING=1"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--set", "LARP_CUSTOM_FLAG=1"]));
        // Empty LARP_FSR_PATH override must be skipped so auto-discovery stays intact
        assert!(!args.iter().any(|a| a.starts_with("LARP_FSR_PATH=")));

        // ultra-performance also preserved; auto default omits LARP_FG_BACKEND; keyboard_driving requires mouse_keyboard
        s.dlss_mode = "ultra-performance".to_owned();
        s.dlss_fg_backend = "auto".to_owned();
        s.mouse_keyboard = false;
        s.keyboard_driving = true;
        let args2 = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            true,
        );
        assert!(args2
            .windows(2)
            .any(|w| w == ["--dlss", "ultra-performance"]));
        assert!(!args2.iter().any(|a| a.starts_with("LARP_FG_BACKEND=")));
        assert!(!args2
            .iter()
            .any(|a| a.starts_with("LARP_KEYBOARD_DRIVING=")));
    }

    #[test]
    fn v212_mfg_unlocker_overlay_mode_corner_gamepad_cursor_and_weather_fix() {
        // 1. MFG Unlocker on RTX 30-series (supports_dlss_fg = false) preserves --fg-type dlss
        //    and emits --set LARP_MFG_UNLOCKER=1 --set LARP_FG_BACKEND=streamline.
        let mut s = LaunchSettings::default();
        s.frame_gen = "2x".to_owned();
        s.frame_gen_type = effective_frame_gen_type("dlss", false, true).to_owned();
        s.mfg_unlocker = true;
        s.dlss_fg_backend = "ngx".to_owned(); // even if stale, mfg_unlocker forces streamline
        s.overlay_mode = "mini".to_owned();
        s.overlay_corner = "br".to_owned();
        s.gamepad_hide_cursor = true; // default: must NOT emit LARP_GAMEPAD_HIDE_CURSOR
        s.weather_fix = true;

        let args = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            true,
        );
        assert!(args.windows(2).any(|w| w == ["--fg-type", "dlss"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--set", "LARP_MFG_UNLOCKER=1"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--set", "LARP_FG_BACKEND=streamline"]));
        assert_eq!(
            args.iter()
                .filter(|a| a.as_str() == "LARP_FG_BACKEND=streamline")
                .count(),
            1,
            "must not duplicate LARP_FG_BACKEND=streamline"
        );
        assert!(args
            .windows(2)
            .any(|w| w == ["--set", "LARP_PERF_OVERLAY=mini"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--set", "LARP_PERF_OVERLAY_CORNER=br"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--set", "LARP_WEATHER_FIX=1"]));
        assert!(!args
            .iter()
            .any(|a| a.starts_with("LARP_GAMEPAD_HIDE_CURSOR=")));

        // 2. Top-left default corner omits LARP_PERF_OVERLAY_CORNER; gamepad_hide_cursor=false emits =0;
        //    legacy stats_overlay=true with empty overlay_mode maps cleanly to LARP_PERF_OVERLAY=1.
        let mut legacy = LaunchSettings::default();
        legacy.stats_overlay = true;
        legacy.overlay_mode = String::new();
        legacy.overlay_corner = "tl".to_owned();
        legacy.gamepad_hide_cursor = false;
        legacy.weather_fix = false;

        let legacy_args = build_play_args_for_build(
            Path::new(r"D:\Title\sample_title.exe"),
            &legacy,
            "VICTORY_",
            true,
        );
        assert!(legacy_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_PERF_OVERLAY=1"]));
        assert!(!legacy_args
            .iter()
            .any(|a| a.starts_with("LARP_PERF_OVERLAY_CORNER=")));
        assert!(legacy_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_GAMEPAD_HIDE_CURSOR=0"]));
        assert!(!legacy_args
            .iter()
            .any(|a| a.starts_with("LARP_WEATHER_FIX=")));
    }

    #[test]
    fn v212_only_env_vars_are_omitted_on_v211_while_mfg_unlocker_remains_enabled() {
        assert!(!is_minixs_v2_1_2_or_newer(Some("v2.1.0")));
        assert!(!is_minixs_v2_1_2_or_newer(Some("v2.1.1")));
        assert!(!is_minixs_v2_1_2_or_newer(Some("v2.1.1-rc.8")));
        assert!(!is_minixs_v2_1_2_or_newer(Some("v2026.12.06.01")));
        assert!(is_minixs_v2_1_2_or_newer(Some("v2.1.2-rc.1")));
        assert!(is_minixs_v2_1_2_or_newer(Some("v2.1.2")));
        assert!(is_minixs_v2_1_2_or_newer(Some("v2.2.0")));
        assert!(is_minixs_v2_1_2_or_newer(Some("local")));

        let mut s = LaunchSettings::default();
        s.mfg_unlocker = true;
        s.frame_gen = "2x".to_owned();
        s.frame_gen_type = "dlss".to_owned();
        s.overlay_mode = "mini".to_owned();
        s.overlay_corner = "br".to_owned();
        s.gamepad_hide_cursor = false;
        s.weather_fix = true;

        // Running MiniXS v2.1.1: MFG Unlocker still works, but all 4 v2.1.2+-only env vars are omitted.
        let v211_args = build_play_args_for_build_version(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            true,
            Some("v2.1.1"),
        );
        assert!(v211_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_MFG_UNLOCKER=1"]));
        assert!(v211_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_FG_BACKEND=streamline"]));
        // Overlay falls back to standard full overlay on < v2.1.2 (never emits =mini)
        assert!(v211_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_PERF_OVERLAY=1"]));
        assert!(!v211_args.iter().any(|a| a == "LARP_PERF_OVERLAY=mini"));
        assert!(!v211_args
            .iter()
            .any(|a| a.starts_with("LARP_PERF_OVERLAY_CORNER=")));
        assert!(!v211_args
            .iter()
            .any(|a| a.starts_with("LARP_GAMEPAD_HIDE_CURSOR=")));
        assert!(!v211_args.iter().any(|a| a.starts_with("LARP_WEATHER_FIX=")));

        // Running MiniXS v2.1.2-rc.2: all 4 v2.1.2+ env vars are emitted cleanly.
        let v212_args = build_play_args_for_build_version(
            Path::new(r"D:\Title\sample_title.exe"),
            &s,
            "VICTORY_",
            true,
            Some("v2.1.2-rc.2"),
        );
        assert!(v212_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_PERF_OVERLAY=mini"]));
        assert!(v212_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_PERF_OVERLAY_CORNER=br"]));
        assert!(v212_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_GAMEPAD_HIDE_CURSOR=0"]));
        assert!(v212_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_WEATHER_FIX=1"]));
    }

    #[test]
    fn rejects_unrelated_launcher_exe_and_scans_two_subfolder_levels_for_game_scarlett_master() {
        // 1. Folder containing only AmericasLauncher.exe MUST be rejected and name game_scarlett_master.exe
        let wrong_dir = tempfile::tempdir().unwrap();
        let wrong_exe = wrong_dir.path().join("AmericasLauncher.exe");
        std::fs::write(&wrong_exe, vec![0u8; 4096]).unwrap();
        assert!(detect_title_executable(wrong_dir.path()).is_none());
        let dir_err = validate_game_dir_path(wrong_dir.path()).unwrap_err();
        assert!(
            dir_err.contains("AmericasLauncher.exe") && dir_err.contains("game_scarlett_master.exe"),
            "unexpected dir_err: {dir_err}"
        );
        let exe_err = validate_game_exe_path(&wrong_exe).unwrap_err();
        assert!(
            exe_err.contains("AmericasLauncher.exe") && exe_err.contains("game_scarlett_master.exe"),
            "unexpected exe_err: {exe_err}"
        );

        // 2. Empty folder also rejects with clear message naming game_scarlett_master.exe
        let empty_dir = tempfile::tempdir().unwrap();
        let empty_err = validate_game_dir_path(empty_dir.path()).unwrap_err();
        assert!(
            empty_err.contains("game_scarlett_master.exe"),
            "unexpected empty_err: {empty_err}"
        );

        // 3. Parent folder with AmericasLauncher.exe at root and game_scarlett_master.exe 2 levels deep
        let parent = tempfile::tempdir().unwrap();
        std::fs::write(parent.path().join("AmericasLauncher.exe"), vec![0u8; 8192]).unwrap();
        let nested_game_root = parent.path().join("Package").join("Content");
        std::fs::create_dir_all(nested_game_root.join("data")).unwrap();
        let nested_exe = nested_game_root.join("game_scarlett_master.exe");
        std::fs::write(&nested_exe, b"MZ-real-title").unwrap();

        assert_eq!(detect_title_executable(parent.path()), Some(nested_exe.clone()));
        assert!(validate_game_dir_path(parent.path()).is_ok());
        assert!(validate_game_dir_structure(&nested_exe).is_ok());

        // 4. Depth 3 is beyond the 2-level scan limit and must not blindly scan deep trees
        let too_deep = tempfile::tempdir().unwrap();
        let d3 = too_deep.path().join("L1").join("L2").join("L3");
        std::fs::create_dir_all(&d3).unwrap();
        std::fs::write(d3.join("game_scarlett_master.exe"), b"MZ-deep").unwrap();
        assert!(detect_title_executable(too_deep.path()).is_none());
    }

    #[test]
    fn f10_sync_parses_maps_all_keys_tolerates_unknowns_and_deletes_after_consume() {
        let dir = tempfile::tempdir().unwrap();
        let sync_path = dir.path().join(F10_SYNC_FILENAME);

        // 1. build_play_env emits LARP_LAUNCHER_SYNC=1 and LARP_F10_SYNC_PATH by default,
        //    and respects explicit LARP_LAUNCHER_SYNC=0 in extra_vars.
        let mut s_env = LaunchSettings::default();
        s_env.data_dir = Some(dir.path().to_string_lossy().into_owned());
        let env_default = build_play_env(dir.path(), &s_env);
        assert!(env_default
            .iter()
            .any(|(k, v)| k == "LARP_LAUNCHER_SYNC" && v == "1"));
        assert!(env_default
            .iter()
            .any(|(k, v)| k == "LARP_F10_SYNC_PATH" && Path::new(v) == sync_path));

        s_env.extra_vars.push(EnvOverride {
            key: "LARP_LAUNCHER_SYNC".to_owned(),
            value: "0".to_owned(),
            enabled: true,
        });
        let env_disabled = build_play_env(dir.path(), &s_env);
        assert!(!env_disabled.iter().any(|(k, _)| k == "LARP_LAUNCHER_SYNC"));
        assert!(!env_disabled.iter().any(|(k, _)| k == "LARP_F10_SYNC_PATH"));

        // 2. Full F10 sync JSON with Series S console + resolution, upscaler, FG, overlay, controls,
        //    stream_budget, mfg_unlocker, plus unknown keys that must be safely ignored.
        std::fs::write(
            &sync_path,
            r#"{
                "version": 1,
                "updated_unix_ms": 1796923456789,
                "changes": {
                    "console": "series-s",
                    "resolution": "1664x936",
                    "upscaler": "fsr",
                    "upscaler_mode": "ultra quality",
                    "frame_generation": "4x",
                    "frame_generator": "fsr",
                    "frame_rate": "120",
                    "display_mode": "windowed",
                    "hdr": "1",
                    "perf_overlay": "mini",
                    "perf_overlay_corner": "bottom-right",
                    "mfg_unlocker": "1",
                    "stream_budget": "3200",
                    "controls": "mnk",
                    "future_unknown_key": "whatever"
                }
            }"#,
        )
        .unwrap();

        let mut cfg = LauncherConfig::default();
        cfg.launch_settings.console_profile = "series-x".to_owned();
        cfg.launch_settings.fullscreen = true;
        let synced = consume_f10_sync_file(&sync_path, &mut cfg)
            .unwrap()
            .expect("expected synced payload");

        assert!(!sync_path.exists(), "f10-sync.json must be deleted after consume");
        assert_eq!(cfg.launch_settings.console_profile, "series-s");
        assert_eq!(cfg.launch_settings.series_s_res, "900");
        assert_eq!(cfg.launch_settings.upscaler, "fsr");
        assert_eq!(cfg.launch_settings.dlss_mode, "ultra-quality");
        assert_eq!(cfg.launch_settings.frame_gen, "4x");
        assert_eq!(cfg.launch_settings.frame_gen_type, "fsr");
        assert_eq!(cfg.launch_settings.fps_limit, 120);
        assert!(!cfg.launch_settings.fullscreen);
        assert!(cfg.launch_settings.hdr);
        assert_eq!(cfg.launch_settings.overlay_mode, "mini");
        assert!(cfg.launch_settings.stats_overlay);
        assert_eq!(cfg.launch_settings.overlay_corner, "br");
        assert!(cfg.launch_settings.mfg_unlocker);
        assert_eq!(cfg.launch_settings.dlss_fg_backend, "streamline");
        assert_eq!(cfg.launch_settings.stream_budget_mb, Some(3200));
        assert!(cfg.launch_settings.mouse_keyboard);
        assert!(synced.changed_keys.contains(&"frame_generation".to_owned()));
        assert!(!synced.changed_keys.contains(&"future_unknown_key".to_owned()));

        // 3. Resetting defaults (stream_budget="" -> None, frame_generation="default" -> "off",
        //    Series X 3840x2160 -> "4k", unknown ultrawide ignored)
        std::fs::write(
            &sync_path,
            r#"{
                "version": 1,
                "updated_unix_ms": 1796923456999,
                "changes": {
                    "console": "series-x",
                    "resolution": "3840x2160",
                    "upscaler_mode": "native",
                    "frame_generation": "default",
                    "frame_generator": "default",
                    "frame_rate": "default",
                    "perf_overlay": "0",
                    "stream_budget": "",
                    "controls": "pad"
                }
            }"#,
        )
        .unwrap();
        let synced2 = consume_f10_sync_file(&sync_path, &mut cfg)
            .unwrap()
            .expect("expected second sync payload");
        assert!(!sync_path.exists());
        assert_eq!(cfg.launch_settings.console_profile, "series-x");
        assert_eq!(cfg.launch_settings.resolution, "4k");
        assert_eq!(cfg.launch_settings.dlss_mode, "dlaa");
        assert_eq!(cfg.launch_settings.frame_gen, "off");
        assert_eq!(cfg.launch_settings.frame_gen_type, "auto");
        assert_eq!(cfg.launch_settings.fps_limit, 1000);
        assert_eq!(cfg.launch_settings.overlay_mode, "off");
        assert!(!cfg.launch_settings.stats_overlay);
        assert_eq!(cfg.launch_settings.stream_budget_mb, None);
        assert!(!cfg.launch_settings.mouse_keyboard);
        assert!(!synced2.changed_keys.is_empty());

        // 4. Locked PortWatch Lab profile is never mutated, though f10-sync.json is cleaned up
        std::fs::write(
            &sync_path,
            r#"{"version":1,"updated_unix_ms":1,"changes":{"frame_generation":"4x"}}"#,
        )
        .unwrap();
        cfg.active_profile_id = "portwatch-lab".to_owned();
        let lab_res = consume_f10_sync_file(&sync_path, &mut cfg).unwrap();
        assert!(lab_res.is_none());
        assert!(!sync_path.exists());
        assert_eq!(cfg.launch_settings.frame_gen, "off");
    }

    #[test]
    fn five_engine_features_serde_defaults_launch_args_extra_vars_precedence_and_f10_sync() {
        // 1. Backwards-compatible deserialization from legacy config JSON without the 5 new fields
        let legacy_settings: LaunchSettings = serde_json::from_str(r#"{"fps_limit": 60}"#).unwrap();
        assert!(!legacy_settings.weather_fix);
        assert_eq!(legacy_settings.dlss_fg_backend, "auto");
        assert_eq!(legacy_settings.fsr_version, "auto");
        assert_eq!(legacy_settings.fsr_fg_version, "auto");
        assert!(legacy_settings.reflex_sleep);

        // 2. Defaults emit none of the 5 optional LARP_* env vars
        let default_args = build_play_args_for_build_version(
            Path::new(r"D:\Title\sample_title.exe"),
            &legacy_settings,
            "VICTORY_",
            true,
            Some("v2.1.2-rc.5"),
        );
        for key in [
            "LARP_WEATHER_FIX=",
            "LARP_FG_BACKEND=",
            "LARP_FSR_VERSION=",
            "LARP_FSR_FG_VERSION=",
            "LARP_REFLEX_SLEEP=",
        ] {
            assert!(
                !default_args.iter().any(|a| a.starts_with(key)),
                "default launch should omit {key}, got: {default_args:?}"
            );
        }

        // 3. Explicit non-default values emit all 5 LARP_* env vars cleanly
        let mut custom = LaunchSettings::default();
        custom.weather_fix = true;
        custom.dlss_fg_backend = "ngx".to_owned();
        custom.fsr_version = "4.0".to_owned();
        custom.fsr_fg_version = "3.1".to_owned();
        custom.reflex_sleep = false;
        let custom_args = build_play_args_for_build_version(
            Path::new(r"D:\Title\sample_title.exe"),
            &custom,
            "VICTORY_",
            true,
            Some("v2.1.2-rc.5"),
        );
        assert!(custom_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_WEATHER_FIX=1"]));
        assert!(custom_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_FG_BACKEND=ngx"]));
        assert!(custom_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_FSR_VERSION=4.0"]));
        assert!(custom_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_FSR_FG_VERSION=3.1"]));
        assert!(custom_args
            .windows(2)
            .any(|w| w == ["--set", "LARP_REFLEX_SLEEP=0"]));

        // 4. Precedence rule: explicit enabled `extra_vars` overrides win and are never overwritten
        let mut overridden = custom.clone();
        overridden.extra_vars = vec![
            EnvOverride {
                key: "LARP_FG_BACKEND".to_owned(),
                value: "streamline".to_owned(),
                enabled: true,
            },
            EnvOverride {
                key: "LARP_FSR_VERSION".to_owned(),
                value: "3.1".to_owned(),
                enabled: true,
            },
            EnvOverride {
                key: "LARP_FSR_FG_VERSION".to_owned(),
                value: "4.0".to_owned(),
                enabled: true,
            },
            EnvOverride {
                key: "LARP_REFLEX_SLEEP".to_owned(),
                value: "1".to_owned(),
                enabled: true,
            },
            EnvOverride {
                key: "LARP_WEATHER_FIX".to_owned(),
                value: "0".to_owned(),
                enabled: true,
            },
        ];
        let ov_args = build_play_args_for_build_version(
            Path::new(r"D:\Title\sample_title.exe"),
            &overridden,
            "VICTORY_",
            true,
            Some("v2.1.2-rc.5"),
        );
        assert_eq!(
            ov_args
                .iter()
                .filter(|a| a.starts_with("LARP_FG_BACKEND="))
                .collect::<Vec<_>>(),
            vec!["LARP_FG_BACKEND=streamline"]
        );
        assert_eq!(
            ov_args
                .iter()
                .filter(|a| a.starts_with("LARP_FSR_VERSION="))
                .collect::<Vec<_>>(),
            vec!["LARP_FSR_VERSION=3.1"]
        );
        assert_eq!(
            ov_args
                .iter()
                .filter(|a| a.starts_with("LARP_FSR_FG_VERSION="))
                .collect::<Vec<_>>(),
            vec!["LARP_FSR_FG_VERSION=4.0"]
        );
        assert_eq!(
            ov_args
                .iter()
                .filter(|a| a.starts_with("LARP_REFLEX_SLEEP="))
                .collect::<Vec<_>>(),
            vec!["LARP_REFLEX_SLEEP=1"]
        );
        assert_eq!(
            ov_args
                .iter()
                .filter(|a| a.starts_with("LARP_WEATHER_FIX="))
                .collect::<Vec<_>>(),
            vec!["LARP_WEATHER_FIX=0"]
        );

        // 5. Two-way f10-sync.json mapping for all 5 fields
        let dir = tempfile::tempdir().unwrap();
        let sync_path = dir.path().join(F10_SYNC_FILENAME);
        std::fs::write(
            &sync_path,
            r#"{
                "version": 1,
                "updated_unix_ms": 1796923456888,
                "changes": {
                    "weather_fix": "1",
                    "fg_backend": "ngx",
                    "fsr_version": "4.0",
                    "fsr_fg_version": "3.1",
                    "reflex_sleep": "0"
                }
            }"#,
        )
        .unwrap();
        let mut cfg = LauncherConfig::default();
        let payload = consume_f10_sync_file(&sync_path, &mut cfg)
            .unwrap()
            .expect("expected 5-field F10 sync");
        assert!(cfg.launch_settings.weather_fix);
        assert_eq!(cfg.launch_settings.dlss_fg_backend, "ngx");
        assert_eq!(cfg.launch_settings.fsr_version, "4.0");
        assert_eq!(cfg.launch_settings.fsr_fg_version, "3.1");
        assert!(!cfg.launch_settings.reflex_sleep);
        assert_eq!(payload.changed_keys.len(), 5);

        // Reset back via F10 defaults
        std::fs::write(
            &sync_path,
            r#"{
                "version": 1,
                "updated_unix_ms": 1796923456999,
                "changes": {
                    "weather_fix": "0",
                    "fg_backend": "default",
                    "fsr_version": "",
                    "fsr_fg_version": "default",
                    "reflex_sleep": "1"
                }
            }"#,
        )
        .unwrap();
        let payload2 = consume_f10_sync_file(&sync_path, &mut cfg)
            .unwrap()
            .expect("expected reset F10 sync");
        assert!(!cfg.launch_settings.weather_fix);
        assert_eq!(cfg.launch_settings.dlss_fg_backend, "auto");
        assert_eq!(cfg.launch_settings.fsr_version, "auto");
        assert_eq!(cfg.launch_settings.fsr_fg_version, "auto");
        assert!(cfg.launch_settings.reflex_sleep);
        assert_eq!(payload2.changed_keys.len(), 5);
    }

    #[test]
    fn dismissed_banner_ids_defaults_empty_deduplicates_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let legacy: LauncherConfig = serde_json::from_str("{}").unwrap();
        assert!(legacy.dismissed_banner_ids.is_empty());

        let mut cfg = LauncherConfig::default();
        assert!(record_dismissed_banner(&mut cfg, "builtin:portwatch-lab-v2"));
        assert!(!record_dismissed_banner(&mut cfg, "builtin:portwatch-lab-v2"));
        assert!(record_dismissed_banner(&mut cfg, "inline:playability-live"));
        save_config_to(&path, &cfg).unwrap();

        let loaded = load_config_from(&path);
        assert_eq!(
            loaded.dismissed_banner_ids,
            vec![
                "builtin:portwatch-lab-v2".to_owned(),
                "inline:playability-live".to_owned()
            ]
        );
    }

    #[test]
    fn v212_rc7_keyboard_layout_scroll_zoom_and_fov_emit_and_f10_sync() {
        let dir = tempfile::tempdir().unwrap();
        let sync_path = dir.path().join("f10-sync.json");

        let mut cfg = LauncherConfig::default();
        assert_eq!(cfg.launch_settings.keyboard_layout, "auto");
        assert_eq!(cfg.launch_settings.scroll_scope_zoom, None);
        assert_eq!(cfg.launch_settings.fov_third_on_foot, None);

        // Default emits none of the rc7 env vars
        let default_args = build_play_args_for_build_version(
            Path::new(r"C:\Game"),
            &cfg.launch_settings,
            "VICTORY_",
            true,
            Some("v2.1.2-rc.7"),
        );
        for key in [
            "LARP_KEYBOARD_LAYOUT=",
            "LARP_SCROLL_SCOPE_ZOOM=",
            "LARP_SET_FOV_THIRD_ON_FOOT=",
            "LARP_SET_FOV_THIRD_VEHICLE=",
            "LARP_SET_FOV_FIRST_ON_FOOT=",
            "LARP_SET_FOV_FIRST_VEHICLE=",
        ] {
            assert!(!default_args.iter().any(|a| a.starts_with(key)), "unexpected {key}");
        }

        // Sync all 6 rc7 keys from f10-sync.json
        std::fs::write(
            &sync_path,
            r#"{
              "version": 1,
              "updated_unix_ms": 1796999999999,
              "changes": {
                "keyboard_layout": "azerty",
                "scroll_scope_zoom": "0",
                "fov_third_on_foot": "95",
                "fov_third_vehicle": "105",
                "fov_first_on_foot": "110",
                "fov_first_vehicle": "100"
              }
            }"#,
        )
        .unwrap();
        let payload = consume_f10_sync_file(&sync_path, &mut cfg)
            .unwrap()
            .expect("should apply rc7 f10 sync");
        assert_eq!(payload.changed_keys.len(), 6);
        assert_eq!(cfg.launch_settings.keyboard_layout, "azerty");
        assert_eq!(cfg.launch_settings.scroll_scope_zoom, Some(false));
        assert_eq!(cfg.launch_settings.fov_third_on_foot, Some(95));
        assert_eq!(cfg.launch_settings.fov_third_vehicle, Some(105));
        assert_eq!(cfg.launch_settings.fov_first_on_foot, Some(110));
        assert_eq!(cfg.launch_settings.fov_first_vehicle, Some(100));

        // Emit on v2.1.2-rc.7
        let rc7_args = build_play_args_for_build_version(
            Path::new(r"C:\Game"),
            &cfg.launch_settings,
            "VICTORY_",
            true,
            Some("v2.1.2-rc.7"),
        );
        assert!(rc7_args.windows(2).any(|w| w == ["--set", "LARP_KEYBOARD_LAYOUT=azerty"]));
        assert!(rc7_args.windows(2).any(|w| w == ["--set", "LARP_SCROLL_SCOPE_ZOOM=0"]));
        assert!(rc7_args.windows(2).any(|w| w == ["--set", "LARP_SET_FOV_THIRD_ON_FOOT=95"]));
        assert!(rc7_args.windows(2).any(|w| w == ["--set", "LARP_SET_FOV_THIRD_VEHICLE=105"]));
        assert!(rc7_args.windows(2).any(|w| w == ["--set", "LARP_SET_FOV_FIRST_ON_FOOT=110"]));
        assert!(rc7_args.windows(2).any(|w| w == ["--set", "LARP_SET_FOV_FIRST_VEHICLE=100"]));

        // Omitted on pre-v2.1.2 builds
        let v211_args = build_play_args_for_build_version(
            Path::new(r"C:\Game"),
            &cfg.launch_settings,
            "VICTORY_",
            true,
            Some("v2.1.1"),
        );
        assert!(!v211_args.iter().any(|a| a.starts_with("LARP_SET_FOV_")));
        assert!(!v211_args.iter().any(|a| a.starts_with("LARP_KEYBOARD_LAYOUT=")));

        // Reset FOV back to default via f10-sync.json
        std::fs::write(
            &sync_path,
            r#"{
              "version": 1,
              "changes": {
                "keyboard_layout": "auto",
                "scroll_scope_zoom": "1",
                "fov_third_on_foot": "default"
              }
            }"#,
        )
        .unwrap();
        let payload2 = consume_f10_sync_file(&sync_path, &mut cfg)
            .unwrap()
            .expect("should reset via f10 sync");
        assert_eq!(payload2.changed_keys.len(), 3);
        assert_eq!(cfg.launch_settings.keyboard_layout, "auto");
        assert_eq!(cfg.launch_settings.scroll_scope_zoom, Some(true));
        assert_eq!(cfg.launch_settings.fov_third_on_foot, None);
    }
}
