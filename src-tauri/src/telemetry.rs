use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::LauncherConfig;
use crate::hardware::{classify_preset_slug, classify_rt_mode, HardwareInfo};
use crate::lab_runs::{find_session_play_log, parse_run_log, LabRunRecord};

/// Compiled-in default telemetry/presence endpoint (overridable at build time via
/// `MINIVI_TELEMETRY_ENDPOINT`, or at runtime in Settings -> Telemetry Endpoint URL).
pub const DEFAULT_TELEMETRY_ENDPOINT: &str = match option_env!("MINIVI_TELEMETRY_ENDPOINT") {
    Some(url) => url,
    None => "https://minivi-launcher-telemetry.androtim2006-cloudflare.workers.dev",
};

const TELEMETRY_TIMEOUT_SECS: u64 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelemetryEventKind {
    AppOpen,
    GameLaunch,
    GameExit,
    Heartbeat,
}

impl TelemetryEventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AppOpen => "app_open",
            Self::GameLaunch => "game_launch",
            Self::GameExit => "game_exit",
            Self::Heartbeat => "heartbeat",
        }
    }
}

/// Optional anonymous post-session summary metrics sent strictly on `event: "game_exit"` when
/// `telemetry_opt_in == Some(true)`. Never includes logs, paths, usernames, screenshots, or PII.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionExitMetrics {
    pub perf_source: Option<String>,
    pub duration_secs: Option<u64>,
    pub avg_fps: Option<f64>,
    pub min_fps: Option<f64>,
    pub max_fps: Option<f64>,
    pub avg_frametime_ms: Option<f64>,
    pub gpu_busy_ms: Option<f64>,
    pub cpu_submit_ms: Option<f64>,
    pub peak_vram_mb: Option<u64>,
    pub min_vram_budget_mb: Option<u64>,
    pub peak_shared_vram_mb: Option<u64>,
    pub peak_ram_mb: Option<u64>,
    pub peak_ws_mb: Option<u64>,
    pub exit_status: Option<String>,
    pub dred_count: Option<u64>,
    pub device_removed_count: Option<u64>,
    pub fatal_error_count: Option<u64>,
}

/// Strict zero-PII payload sent to `POST /ping`.
///
/// - When `mode == "presence"` (Active User Presence ON, Telemetry OFF), only `mode`, `install_id`,
///   `event`, and `launcher_version` are serialized — zero hardware specs, build info, settings,
///   or session performance metrics.
/// - When `mode == "telemetry"` (Anonymous Hardware & Build Telemetry ON), strictly non-identifying
///   hardware/build/settings fields are included, plus optional post-session summary metrics on
///   `event: "game_exit"`. Never includes IPs, usernames, paths, CLI args, logs, screenshots, or serials.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TelemetryPayload {
    pub mode: String,
    pub install_id: String,
    pub event: String,
    pub launcher_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minivi_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vram_gb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ram_gb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub driver: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub console: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub res: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upscaler: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rt_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fg_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub perf_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_fps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_fps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_fps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_frametime_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_busy_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_submit_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_vram_mb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_vram_budget_mb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_shared_vram_mb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_ram_mb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_ws_mb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dred_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_removed_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fatal_error_count: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryPreview {
    pub needs_consent: bool,
    pub endpoint_configured: bool,
    pub effective_endpoint: Option<String>,
    pub presence_payload_json: String,
    pub telemetry_payload_json: String,
}

/// Returns `true` when the user has at least one unselected opt-in option (`presence_opt_in` or
/// `telemetry_opt_in` is not `Some(true)`) and has not yet answered the prompt for `app_version`.
/// Already-selected options are remembered across launcher updates and are never re-prompted.
pub fn needs_telemetry_consent(cfg: &LauncherConfig, app_version: &str) -> bool {
    let presence_selected = cfg.presence_opt_in == Some(true);
    let telemetry_selected = cfg.telemetry_opt_in == Some(true);
    if presence_selected && telemetry_selected {
        return false;
    }
    cfg.telemetry_consent_version.as_deref() != Some(app_version)
}

/// Resolves the effective telemetry endpoint URL (Settings override takes precedence over compiled-in default).
pub fn resolve_telemetry_endpoint(cfg: &LauncherConfig) -> Option<String> {
    let candidate = cfg
        .telemetry_endpoint_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_TELEMETRY_ENDPOINT.trim());
    if candidate.starts_with("https://") || candidate.starts_with("http://") {
        Some(candidate.to_owned())
    } else {
        None
    }
}

/// Generates a random RFC 4122 UUID v4 string using OS cryptographic entropy.
pub fn generate_uuid_v4() -> String {
    let mut bytes = [0u8; 16];
    if !fill_os_random(&mut bytes) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id();
        let mut hasher = Sha256::new();
        hasher.update(nanos.to_le_bytes());
        hasher.update(pid.to_le_bytes());
        let addr = (&bytes as *const [u8; 16]) as usize;
        hasher.update(addr.to_le_bytes());
        let digest = hasher.finalize();
        bytes.copy_from_slice(&digest[..16]);
    }
    // Set version 4 (0100) and RFC 4122 variant (10xx)
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;

    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3],
        bytes[4], bytes[5],
        bytes[6], bytes[7],
        bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

pub fn is_valid_uuid_v4(raw: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$")
            .expect("valid uuid v4 regex")
    });
    re.is_match(raw.trim())
}

/// Ensures `cfg.telemetry_install_id` is populated with a valid random UUID v4.
/// Returns `true` if a new ID was generated.
pub fn ensure_telemetry_install_id(cfg: &mut LauncherConfig) -> bool {
    if is_valid_uuid_v4(&cfg.telemetry_install_id) {
        return false;
    }
    cfg.telemetry_install_id = generate_uuid_v4();
    true
}

#[cfg(windows)]
fn fill_os_random(out: &mut [u8]) -> bool {
    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(
            h_algorithm: *mut core::ffi::c_void,
            pb_buffer: *mut u8,
            cb_buffer: u32,
            dw_flags: u32,
        ) -> i32;
    }
    let status = unsafe {
        BCryptGenRandom(
            core::ptr::null_mut(),
            out.as_mut_ptr(),
            out.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    status == 0
}

#[cfg(not(windows))]
fn fill_os_random(out: &mut [u8]) -> bool {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(out))
        .is_ok()
}

/// Strips any file paths, emails, drive letters, UNC paths, or control characters from a telemetry
/// string field so zero PII or local machine details can ever leak into a payload.
pub fn sanitize_telemetry_field(raw: &str, max_len: usize) -> String {
    static PATH_RE: OnceLock<Regex> = OnceLock::new();
    static EMAIL_RE: OnceLock<Regex> = OnceLock::new();
    static ENV_RE: OnceLock<Regex> = OnceLock::new();

    let path_re = PATH_RE.get_or_init(|| {
        Regex::new(r#"(?i)(?:[a-z]:\\[^\s,;"]+|\\\\[^\s,;"]+|/(?:home|users)/[^\s,;"]+)"#)
            .expect("valid telemetry path regex")
    });
    let email_re = EMAIL_RE.get_or_init(|| {
        Regex::new(r"(?i)\b[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}\b")
            .expect("valid telemetry email regex")
    });
    let env_re = ENV_RE.get_or_init(|| {
        Regex::new(r"%[A-Za-z0-9_]+%").expect("valid telemetry env regex")
    });

    let step1 = path_re.replace_all(raw, "");
    let step2 = email_re.replace_all(&step1, "");
    let step3 = env_re.replace_all(&step2, "");
    let cleaned: String = step3
        .chars()
        .filter(|c| !c.is_control() && *c != '\\')
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    cleaned.chars().take(max_len).collect()
}

fn short_os_label(hw: &HardwareInfo) -> String {
    let raw = hw.os_name.trim();
    if raw.to_ascii_lowercase().starts_with("windows 11") {
        "Windows 11".to_owned()
    } else if raw.to_ascii_lowercase().starts_with("windows 10") {
        "Windows 10".to_owned()
    } else if raw.to_ascii_lowercase().starts_with("windows") {
        "Windows".to_owned()
    } else {
        sanitize_telemetry_field(raw, 32)
    }
}

fn format_upscaler_slug(cfg: &LauncherConfig) -> String {
    let s = &cfg.launch_settings;
    match s.upscaler.as_str() {
        "dlss" => {
            let mode = match s.dlss_mode.as_str() {
                "dlaa" | "quality" | "balanced" | "performance" => s.dlss_mode.as_str(),
                _ => "quality",
            };
            format!("dlss-{mode}")
        }
        "fsr" => "fsr-quality".to_owned(),
        _ => "off".to_owned(),
    }
}

fn format_res_slug(cfg: &LauncherConfig) -> String {
    let s = &cfg.launch_settings;
    if s.console_profile == "series-s" {
        format!("{}p", s.series_s_res.trim())
    } else {
        match s.resolution.as_str() {
            "4k" => "4k".to_owned(),
            "1080to1440" => "1080to1440".to_owned(),
            _ => "1440p".to_owned(),
        }
    }
}

fn sanitize_minivi_version(cfg: &LauncherConfig) -> String {
    let Some(build) = cfg.active_build() else {
        return "none".to_owned();
    };
    let ver = sanitize_telemetry_field(&build.version, 40);
    if ver.is_empty() {
        "local".to_owned()
    } else {
        ver
    }
}

/// Builds the minimal Active-User Presence payload (online count ONLY — zero hardware or settings).
pub fn build_presence_payload(
    cfg: &LauncherConfig,
    app_version: &str,
    event: TelemetryEventKind,
) -> TelemetryPayload {
    let install_id = if is_valid_uuid_v4(&cfg.telemetry_install_id) {
        cfg.telemetry_install_id.clone()
    } else {
        generate_uuid_v4()
    };
    TelemetryPayload {
        mode: "presence".to_owned(),
        install_id,
        event: event.as_str().to_owned(),
        launcher_version: sanitize_telemetry_field(app_version, 24),
        minivi_version: None,
        gpu: None,
        vram_gb: None,
        cpu: None,
        ram_gb: None,
        os: None,
        driver: None,
        console: None,
        res: None,
        upscaler: None,
        rt_mode: None,
        fg_mode: None,
        preset: None,
        perf_source: None,
        duration_secs: None,
        avg_fps: None,
        min_fps: None,
        max_fps: None,
        avg_frametime_ms: None,
        gpu_busy_ms: None,
        cpu_submit_ms: None,
        peak_vram_mb: None,
        min_vram_budget_mb: None,
        peak_shared_vram_mb: None,
        peak_ram_mb: None,
        peak_ws_mb: None,
        exit_status: None,
        dred_count: None,
        device_removed_count: None,
        fatal_error_count: None,
    }
}

/// Builds the full zero-PII Anonymous Hardware & Build Telemetry payload.
pub fn build_full_telemetry_payload(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    event: TelemetryEventKind,
) -> TelemetryPayload {
    let install_id = if is_valid_uuid_v4(&cfg.telemetry_install_id) {
        cfg.telemetry_install_id.clone()
    } else {
        generate_uuid_v4()
    };
    let vram_gb = ((hw.gpu.vram_mb as f64) / 1024.0).round() as u64;
    let ram_gb = ((hw.system_ram_mb as f64) / 1024.0).round() as u64;
    let gpu = sanitize_telemetry_field(&hw.gpu.name, 80);
    let cpu = sanitize_telemetry_field(&hw.cpu_name, 80);
    let driver = hw
        .gpu_driver
        .as_deref()
        .map(|d| sanitize_telemetry_field(d, 32))
        .filter(|d| !d.is_empty());

    let s = &cfg.launch_settings;
    let console = if s.console_profile == "series-s" {
        "series-s"
    } else {
        "series-x"
    };
    let fg_mode = match s.frame_gen.as_str() {
        "off" | "auto" | "2x" | "3x" | "4x" | "5x" | "6x" => s.frame_gen.as_str(),
        _ => "off",
    };

    TelemetryPayload {
        mode: "telemetry".to_owned(),
        install_id,
        event: event.as_str().to_owned(),
        launcher_version: sanitize_telemetry_field(app_version, 24),
        minivi_version: Some(sanitize_minivi_version(cfg)),
        gpu: Some(if gpu.is_empty() {
            "Unknown GPU".to_owned()
        } else {
            gpu
        }),
        vram_gb: Some(vram_gb),
        cpu: Some(if cpu.is_empty() {
            "Unknown CPU".to_owned()
        } else {
            cpu
        }),
        ram_gb: Some(ram_gb),
        os: Some(short_os_label(hw)),
        driver,
        console: Some(console.to_owned()),
        res: Some(format_res_slug(cfg)),
        upscaler: Some(format_upscaler_slug(cfg)),
        rt_mode: Some(classify_rt_mode(s).to_owned()),
        fg_mode: Some(fg_mode.to_owned()),
        preset: Some(classify_preset_slug(&cfg.active_profile_id, s).to_owned()),
        perf_source: None,
        duration_secs: None,
        avg_fps: None,
        min_fps: None,
        max_fps: None,
        avg_frametime_ms: None,
        gpu_busy_ms: None,
        cpu_submit_ms: None,
        peak_vram_mb: None,
        min_vram_budget_mb: None,
        peak_shared_vram_mb: None,
        peak_ram_mb: None,
        peak_ws_mb: None,
        exit_status: None,
        dred_count: None,
        device_removed_count: None,
        fatal_error_count: None,
    }
}

fn round_opt_f64(v: Option<f64>) -> Option<f64> {
    v.filter(|n| n.is_finite() && *n >= 0.0)
        .map(|n| (n * 100.0).round() / 100.0)
}

/// Normalizes process exit status into `"clean" | "crash" | "device_removed" | "killed"`.
pub fn classify_exit_status(
    exit_code: Option<i32>,
    killed_by_user: bool,
    device_removed_count: u64,
    dred_count: u64,
) -> String {
    if killed_by_user {
        "killed".to_owned()
    } else if device_removed_count > 0 || dred_count > 0 {
        "device_removed".to_owned()
    } else if exit_code == Some(0) {
        "clean".to_owned()
    } else {
        "crash".to_owned()
    }
}

/// Collects anonymous post-session performance, VRAM/RAM, and stability summary metrics from a
/// finalized `LabRunRecord` (if available, preserving PresentMon CSV overrides) or directly by
/// parsing the session's `minivi-play-*.log` via `lab_runs::parse_run_log()`.
pub fn collect_session_exit_metrics(
    victory_home: &Path,
    started_at: u64,
    ended_at: u64,
    exit_code: Option<i32>,
    killed_by_user: bool,
    lab_run: Option<&LabRunRecord>,
) -> SessionExitMetrics {
    let wall_secs = ended_at.saturating_sub(started_at);

    if let Some(rec) = lab_run {
        let perf_source = match rec.performance.source.as_str() {
            "presentmon" | "log" | "none" => rec.performance.source.clone(),
            _ => "none".to_owned(),
        };
        let duration_secs = rec
            .performance
            .session_duration_secs
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| v.round() as u64)
            .or(Some(wall_secs));
        let dred = rec.stability.dred_count as u64;
        let dev_rem = rec.stability.device_removed_count as u64;
        let fatal = rec.stability.fatal_error_count as u64;
        return SessionExitMetrics {
            perf_source: Some(perf_source),
            duration_secs,
            avg_fps: round_opt_f64(rec.performance.avg_fps),
            min_fps: round_opt_f64(rec.performance.min_fps),
            max_fps: round_opt_f64(rec.performance.max_fps),
            avg_frametime_ms: round_opt_f64(rec.performance.avg_frametime_ms),
            gpu_busy_ms: round_opt_f64(rec.performance.gpu_busy_ms),
            cpu_submit_ms: round_opt_f64(rec.performance.cpu_submit_ms),
            peak_vram_mb: rec.memory.peak_dedicated_vram_mb,
            min_vram_budget_mb: rec.memory.min_dxgi_budget_mb,
            peak_shared_vram_mb: rec.memory.peak_shared_vram_mb,
            peak_ram_mb: rec.memory.peak_private_commit_mb,
            peak_ws_mb: rec.memory.peak_working_set_mb,
            exit_status: Some(classify_exit_status(exit_code, killed_by_user, dev_rem, dred)),
            dred_count: Some(dred),
            device_removed_count: Some(dev_rem),
            fatal_error_count: Some(fatal),
        };
    }

    if let Some(log_path) = find_session_play_log(victory_home, started_at, Some(ended_at)) {
        if let Ok(content) = std::fs::read_to_string(&log_path) {
            let parsed = parse_run_log(&content);
            let perf_source = match parsed.performance.source.as_str() {
                "presentmon" | "log" | "none" => parsed.performance.source.clone(),
                _ => "none".to_owned(),
            };
            let dred = parsed.stability.dred_count as u64;
            let dev_rem = parsed.stability.device_removed_count as u64;
            let fatal = parsed.stability.fatal_error_count as u64;
            return SessionExitMetrics {
                perf_source: Some(perf_source),
                duration_secs: Some(wall_secs),
                avg_fps: round_opt_f64(parsed.performance.avg_fps),
                min_fps: round_opt_f64(parsed.performance.min_fps),
                max_fps: round_opt_f64(parsed.performance.max_fps),
                avg_frametime_ms: round_opt_f64(parsed.performance.avg_frametime_ms),
                gpu_busy_ms: round_opt_f64(parsed.performance.gpu_busy_ms),
                cpu_submit_ms: round_opt_f64(parsed.performance.cpu_submit_ms),
                peak_vram_mb: parsed.memory.peak_dedicated_vram_mb,
                min_vram_budget_mb: parsed.memory.min_dxgi_budget_mb,
                peak_shared_vram_mb: parsed.memory.peak_shared_vram_mb,
                peak_ram_mb: parsed.memory.peak_private_commit_mb,
                peak_ws_mb: parsed.memory.peak_working_set_mb,
                exit_status: Some(classify_exit_status(exit_code, killed_by_user, dev_rem, dred)),
                dred_count: Some(dred),
                device_removed_count: Some(dev_rem),
                fatal_error_count: Some(fatal),
            };
        }
    }

    SessionExitMetrics {
        perf_source: Some("none".to_owned()),
        duration_secs: Some(wall_secs),
        exit_status: Some(classify_exit_status(exit_code, killed_by_user, 0, 0)),
        dred_count: Some(0),
        device_removed_count: Some(0),
        fatal_error_count: Some(0),
        ..Default::default()
    }
}

/// Builds an authorized `event: "game_exit"` payload with anonymous post-session metrics.
/// STRICT OPT-IN: returns `Some` ONLY when `cfg.telemetry_opt_in == Some(true)`.
/// Never sends performance metrics in presence-only mode or when opted out.
pub fn build_authorized_game_exit_payload(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    metrics: &SessionExitMetrics,
) -> Option<TelemetryPayload> {
    if cfg.telemetry_opt_in != Some(true) {
        return None;
    }
    let mut payload =
        build_full_telemetry_payload(cfg, hw, app_version, TelemetryEventKind::GameExit);
    payload.perf_source = metrics
        .perf_source
        .as_deref()
        .map(|s| sanitize_telemetry_field(s, 16))
        .filter(|s| matches!(s.as_str(), "log" | "presentmon" | "none"));
    payload.duration_secs = metrics.duration_secs;
    payload.avg_fps = round_opt_f64(metrics.avg_fps);
    payload.min_fps = round_opt_f64(metrics.min_fps);
    payload.max_fps = round_opt_f64(metrics.max_fps);
    payload.avg_frametime_ms = round_opt_f64(metrics.avg_frametime_ms);
    payload.gpu_busy_ms = round_opt_f64(metrics.gpu_busy_ms);
    payload.cpu_submit_ms = round_opt_f64(metrics.cpu_submit_ms);
    payload.peak_vram_mb = metrics.peak_vram_mb;
    payload.min_vram_budget_mb = metrics.min_vram_budget_mb;
    payload.peak_shared_vram_mb = metrics.peak_shared_vram_mb;
    payload.peak_ram_mb = metrics.peak_ram_mb;
    payload.peak_ws_mb = metrics.peak_ws_mb;
    payload.exit_status = metrics
        .exit_status
        .as_deref()
        .map(|s| sanitize_telemetry_field(s, 32))
        .filter(|s| !s.is_empty());
    payload.dred_count = metrics.dred_count;
    payload.device_removed_count = metrics.device_removed_count;
    payload.fatal_error_count = metrics.fatal_error_count;
    Some(payload)
}

/// Fire-and-forget async `POST /ping` with `event: "game_exit"` (strictly when full telemetry is opted in).
pub fn dispatch_game_exit_telemetry(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    metrics: &SessionExitMetrics,
) {
    let Some(endpoint) = resolve_telemetry_endpoint(cfg) else {
        return;
    };
    let Some(payload) = build_authorized_game_exit_payload(cfg, hw, app_version, metrics) else {
        return;
    };

    let url = if endpoint.ends_with("/ping") {
        endpoint
    } else {
        format!("{}/ping", endpoint.trim_end_matches('/'))
    };

    tokio::spawn(async move {
        let Ok(client) = reqwest::Client::builder()
            .timeout(Duration::from_secs(TELEMETRY_TIMEOUT_SECS))
            .user_agent(format!("MiniVI-Launcher/{}", payload.launcher_version))
            .build()
        else {
            return;
        };
        let _ = client.post(url).json(&payload).send().await;
    });
}

/// Returns the exact payload that should be sent for `(cfg, hw, app_version, event)`, or `None`
/// if neither option is opted in. Already-selected options stay active across launcher updates.
/// Periodic `Heartbeat` events always use the minimal 4-field presence payload (no hardware data).
pub fn build_authorized_payload(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    event: TelemetryEventKind,
) -> Option<TelemetryPayload> {
    if event == TelemetryEventKind::GameExit {
        return None;
    }
    if event == TelemetryEventKind::Heartbeat {
        return if cfg.presence_opt_in == Some(true) || cfg.telemetry_opt_in == Some(true) {
            Some(build_presence_payload(cfg, app_version, event))
        } else {
            None
        };
    }
    if cfg.telemetry_opt_in == Some(true) {
        Some(build_full_telemetry_payload(cfg, hw, app_version, event))
    } else if cfg.presence_opt_in == Some(true) {
        Some(build_presence_payload(cfg, app_version, event))
    } else {
        None
    }
}

/// Builds a preview object for the Consent Dialog and Settings UI showing both the minimal
/// presence-only JSON and the full telemetry JSON so users see 100% of what would be sent.
pub fn build_telemetry_preview(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
) -> TelemetryPreview {
    let presence_payload = build_presence_payload(cfg, app_version, TelemetryEventKind::AppOpen);
    let mut telemetry_payload =
        build_full_telemetry_payload(cfg, hw, app_version, TelemetryEventKind::GameExit);
    // Transparently show the exact post-session summary fields included on `game_exit`
    // (omitted on `app_open` and `game_launch`).
    telemetry_payload.perf_source = Some("log".to_owned());
    telemetry_payload.duration_secs = Some(300);
    telemetry_payload.avg_fps = Some(60.0);
    telemetry_payload.min_fps = Some(48.5);
    telemetry_payload.max_fps = Some(74.2);
    telemetry_payload.avg_frametime_ms = Some(16.67);
    telemetry_payload.gpu_busy_ms = Some(13.4);
    telemetry_payload.cpu_submit_ms = Some(2.8);
    telemetry_payload.peak_vram_mb = Some(6420);
    telemetry_payload.min_vram_budget_mb = Some(7180);
    telemetry_payload.peak_shared_vram_mb = Some(412);
    telemetry_payload.peak_ram_mb = Some(9840);
    telemetry_payload.peak_ws_mb = Some(7650);
    telemetry_payload.exit_status = Some("clean".to_owned());
    telemetry_payload.dred_count = Some(0);
    telemetry_payload.device_removed_count = Some(0);
    telemetry_payload.fatal_error_count = Some(0);

    let endpoint = resolve_telemetry_endpoint(cfg);
    TelemetryPreview {
        needs_consent: needs_telemetry_consent(cfg, app_version),
        endpoint_configured: endpoint.is_some(),
        effective_endpoint: endpoint,
        presence_payload_json: serde_json::to_string_pretty(&presence_payload)
            .unwrap_or_else(|_| "{}".to_owned()),
        telemetry_payload_json: serde_json::to_string_pretty(&telemetry_payload)
            .unwrap_or_else(|_| "{}".to_owned()),
    }
}

/// Fire-and-forget async POST with 3-second timeout. Silent on offline/errors; never blocks UI
/// startup or game launch.
pub fn dispatch_telemetry_ping(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    event: TelemetryEventKind,
) {
    let Some(endpoint) = resolve_telemetry_endpoint(cfg) else {
        return;
    };
    let Some(payload) = build_authorized_payload(cfg, hw, app_version, event) else {
        return;
    };

    let url = if endpoint.ends_with("/ping") {
        endpoint
    } else {
        format!("{}/ping", endpoint.trim_end_matches('/'))
    };

    tokio::spawn(async move {
        let Ok(client) = reqwest::Client::builder()
            .timeout(Duration::from_secs(TELEMETRY_TIMEOUT_SECS))
            .user_agent(format!("MiniVI-Launcher/{}", payload.launcher_version))
            .build()
        else {
            return;
        };
        let _ = client.post(url).json(&payload).send().await;
    });
}

#[derive(Debug, Clone, Deserialize)]
struct OnlineCountResponse {
    online: u64,
}

/// Pure read-only GET `{endpoint}/online` returning the aggregate number of users currently online.
/// Sends zero user data and silently returns `None` when offline or unreachable.
pub async fn fetch_online_count(cfg: &LauncherConfig, app_version: &str) -> Option<u64> {
    let endpoint = resolve_telemetry_endpoint(cfg)?;
    let base = endpoint
        .trim_end_matches('/')
        .strip_suffix("/ping")
        .unwrap_or_else(|| endpoint.trim_end_matches('/'));
    let url = format!("{base}/online");

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(TELEMETRY_TIMEOUT_SECS))
        .user_agent(format!("MiniVI-Launcher/{app_version}"))
        .build()
        .ok()?;
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.json::<OnlineCountResponse>().await.ok()?;
    Some(body.online)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{InstalledBuild, LaunchSettings};
    use crate::hardware::{make_gpu_info, PORTWATCH_LAB_PROFILE_ID, PORTWATCH_LAB_RT_PROFILE_ID};

    fn sample_hw() -> HardwareInfo {
        let gpu = make_gpu_info("NVIDIA GeForce RTX 4060 Ti".to_owned(), 0x10DE, 0, 8192, 8192);
        HardwareInfo {
            gpu: gpu.clone(),
            all_gpus: vec![gpu],
            system_ram_mb: 32768,
            system_ram_gb_label: "32 GB".to_owned(),
            os_name: "Windows 11 (Build 26100)".to_owned(),
            os_build: 26100,
            is_windows_10: false,
            cpu_logical_cores: 24,
            cpu_name: "Intel Core i7-13700F".to_owned(),
            gpu_driver: Some("621.24".to_owned()),
        }
    }

    #[test]
    fn consent_reprompts_only_for_unselected_options_and_remembers_selected() {
        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);
        assert!(is_valid_uuid_v4(&cfg.telemetry_install_id));

        // 1. Fresh install: must prompt and must not send anything
        assert!(needs_telemetry_consent(&cfg, "0.1.26"));
        assert!(build_authorized_payload(
            &cfg,
            &sample_hw(),
            "0.1.26",
            TelemetryEventKind::AppOpen
        )
        .is_none());

        // 2. User declined both on 0.1.26 -> silent on 0.1.26, re-prompted on 0.1.27, sends nothing
        cfg.presence_opt_in = Some(false);
        cfg.telemetry_opt_in = Some(false);
        cfg.telemetry_consent_version = Some("0.1.26".to_owned());
        assert!(!needs_telemetry_consent(&cfg, "0.1.26"));
        assert!(needs_telemetry_consent(&cfg, "0.1.27"));
        assert!(build_authorized_payload(
            &cfg,
            &sample_hw(),
            "0.1.27",
            TelemetryEventKind::AppOpen
        )
        .is_none());

        // 3. User selected Presence only on 0.1.26 -> on 0.1.27 re-prompt only for unselected Telemetry,
        //    while remembering and continuing to send Presence immediately
        cfg.presence_opt_in = Some(true);
        cfg.telemetry_opt_in = Some(false);
        cfg.telemetry_consent_version = Some("0.1.26".to_owned());
        assert!(!needs_telemetry_consent(&cfg, "0.1.26"));
        assert!(needs_telemetry_consent(&cfg, "0.1.27"));
        let p_presence = build_authorized_payload(
            &cfg,
            &sample_hw(),
            "0.1.27",
            TelemetryEventKind::AppOpen,
        )
        .expect("already-selected presence remembered across update");
        assert_eq!(p_presence.mode, "presence");

        // 4. User opted in to BOTH on 0.1.26 -> NEVER re-prompted on 0.1.27, settings remembered
        cfg.presence_opt_in = Some(true);
        cfg.telemetry_opt_in = Some(true);
        cfg.telemetry_consent_version = Some("0.1.26".to_owned());
        assert!(!needs_telemetry_consent(&cfg, "0.1.26"));
        assert!(!needs_telemetry_consent(&cfg, "0.1.27"));
        let p_full = build_authorized_payload(
            &cfg,
            &sample_hw(),
            "0.1.27",
            TelemetryEventKind::AppOpen,
        )
        .expect("both options remembered across update");
        assert_eq!(p_full.mode, "telemetry");
    }

    #[test]
    fn presence_only_toggle_omits_all_hardware_and_settings() {
        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);
        cfg.presence_opt_in = Some(true);
        cfg.telemetry_opt_in = Some(false);
        cfg.telemetry_consent_version = Some("0.1.24".to_owned());

        let payload = build_authorized_payload(
            &cfg,
            &sample_hw(),
            "0.1.24",
            TelemetryEventKind::AppOpen,
        )
        .expect("presence ping authorized");
        let json = serde_json::to_string(&payload).unwrap();
        assert_eq!(payload.mode, "presence");
        assert!(payload.gpu.is_none());
        assert!(payload.cpu.is_none());
        assert!(payload.minivi_version.is_none());
        assert!(payload.preset.is_none());
        assert!(!json.contains("RTX"));
        assert!(!json.contains("13700F"));
        assert!(!json.contains("preset"));

        // Heartbeat stays minimal even when full telemetry is enabled, and returns None when opted out
        cfg.telemetry_opt_in = Some(true);
        let hb = build_authorized_payload(
            &cfg,
            &sample_hw(),
            "0.1.29",
            TelemetryEventKind::Heartbeat,
        )
        .expect("heartbeat authorized when opted in");
        assert_eq!(hb.event, "heartbeat");
        assert_eq!(hb.mode, "presence");
        assert!(hb.gpu.is_none());

        cfg.presence_opt_in = Some(false);
        cfg.telemetry_opt_in = Some(false);
        assert!(build_authorized_payload(
            &cfg,
            &sample_hw(),
            "0.1.29",
            TelemetryEventKind::Heartbeat,
        )
        .is_none());
    }

    #[test]
    fn telemetry_payload_sanitizes_paths_and_contains_zero_pii() {
        let mut hw = sample_hw();
        hw.gpu.name = r"NVIDIA RTX 4060 Ti C:\Users\PrivateUser\secret.exe".to_owned();
        hw.cpu_name = "Intel Core i7-13700F user@example.com %LOCALAPPDATA%".to_owned();

        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);
        cfg.title_dir = Some(r"D:\Private\SecretFolder".to_owned());
        cfg.active_profile_id = PORTWATCH_LAB_RT_PROFILE_ID.to_owned();
        cfg.launch_settings = LaunchSettings {
            console_profile: "series-x".to_owned(),
            resolution: "4k".to_owned(),
            upscaler: "dlss".to_owned(),
            dlss_mode: "quality".to_owned(),
            ray_tracing: true,
            frame_gen: "off".to_owned(),
            ..Default::default()
        };
        cfg.builds.push(InstalledBuild {
            id: "gh-1".to_owned(),
            name: "MiniVI".to_owned(),
            version: r"v2026.12.03.04 C:\Users\PrivateUser\bin".to_owned(),
            exe_path: r"C:\Users\PrivateUser\AppData\Local\MiniVI.exe".to_owned(),
            source: "github".to_owned(),
            sha256: "abcdef".to_owned(),
            installed_at: "2026-12-03".to_owned(),
        });
        cfg.active_build_id = Some("gh-1".to_owned());
        cfg.telemetry_opt_in = Some(true);
        cfg.telemetry_consent_version = Some("0.1.24".to_owned());

        let payload = build_authorized_payload(
            &cfg,
            &hw,
            "0.1.24",
            TelemetryEventKind::GameLaunch,
        )
        .unwrap();
        let json = serde_json::to_string(&payload).unwrap();
        assert!(!json.contains("PrivateUser"));
        assert!(!json.contains("SecretFolder"));
        assert!(!json.contains("user@example.com"));
        assert!(!json.contains("C:\\"));
        assert!(!json.contains("LOCALAPPDATA"));
        assert_eq!(payload.minivi_version.as_deref(), Some("v2026.12.03.04"));
        assert_eq!(payload.preset.as_deref(), Some("portwatch-rt"));
        assert_eq!(payload.rt_mode.as_deref(), Some("hw"));
        assert_eq!(payload.vram_gb, Some(8));
        assert_eq!(payload.ram_gb, Some(32));

        // Normal PortWatch preset classification
        cfg.active_profile_id = PORTWATCH_LAB_PROFILE_ID.to_owned();
        cfg.launch_settings.ray_tracing = false;
        let p_norm = build_full_telemetry_payload(
            &cfg,
            &hw,
            "0.1.24",
            TelemetryEventKind::GameLaunch,
        );
        assert_eq!(p_norm.preset.as_deref(), Some("portwatch-normal"));
        assert_eq!(p_norm.rt_mode.as_deref(), Some("off"));

        // Default endpoint resolution & Settings override
        assert_eq!(
            resolve_telemetry_endpoint(&cfg).as_deref(),
            Some("https://minivi-launcher-telemetry.androtim2006-cloudflare.workers.dev")
        );
        cfg.telemetry_endpoint_url = Some("https://custom.example.workers.dev".to_owned());
        assert_eq!(
            resolve_telemetry_endpoint(&cfg).as_deref(),
            Some("https://custom.example.workers.dev")
        );
    }

    #[test]
    fn game_exit_telemetry_requires_full_opt_in_and_serializes_exact_metrics() {
        let hw = sample_hw();
        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);

        let metrics = SessionExitMetrics {
            perf_source: Some("log".to_owned()),
            duration_secs: Some(245),
            avg_fps: Some(61.234),
            min_fps: Some(47.1),
            max_fps: Some(79.8),
            avg_frametime_ms: Some(16.333),
            gpu_busy_ms: Some(13.2),
            cpu_submit_ms: Some(2.9),
            peak_vram_mb: Some(6820),
            min_vram_budget_mb: Some(7180),
            peak_shared_vram_mb: Some(390),
            peak_ram_mb: Some(10240),
            peak_ws_mb: Some(7910),
            exit_status: Some("clean".to_owned()),
            dred_count: Some(0),
            device_removed_count: Some(0),
            fatal_error_count: Some(0),
        };

        // 1. Opted out -> NEVER sent
        assert!(build_authorized_game_exit_payload(&cfg, &hw, "0.1.29", &metrics).is_none());

        // 2. Presence-only mode -> NEVER sends game_exit performance metrics
        cfg.presence_opt_in = Some(true);
        cfg.telemetry_opt_in = Some(false);
        assert!(build_authorized_game_exit_payload(&cfg, &hw, "0.1.29", &metrics).is_none());

        // 3. Full telemetry opted in -> sends all 17 optional fields with exact JSON keys
        cfg.telemetry_opt_in = Some(true);
        let payload =
            build_authorized_game_exit_payload(&cfg, &hw, "0.1.29", &metrics).expect("authorized");
        assert_eq!(payload.event, "game_exit");
        assert_eq!(payload.mode, "telemetry");
        assert_eq!(payload.perf_source.as_deref(), Some("log"));
        assert_eq!(payload.duration_secs, Some(245));
        assert_eq!(payload.avg_fps, Some(61.23));
        assert_eq!(payload.peak_vram_mb, Some(6820));
        assert_eq!(payload.min_vram_budget_mb, Some(7180));
        assert_eq!(payload.peak_shared_vram_mb, Some(390));
        assert_eq!(payload.peak_ram_mb, Some(10240));
        assert_eq!(payload.peak_ws_mb, Some(7910));
        assert_eq!(payload.exit_status.as_deref(), Some("clean"));

        let json = serde_json::to_string(&payload).unwrap();
        for key in [
            "\"perf_source\"",
            "\"duration_secs\"",
            "\"avg_fps\"",
            "\"min_fps\"",
            "\"max_fps\"",
            "\"avg_frametime_ms\"",
            "\"gpu_busy_ms\"",
            "\"cpu_submit_ms\"",
            "\"peak_vram_mb\"",
            "\"min_vram_budget_mb\"",
            "\"peak_shared_vram_mb\"",
            "\"peak_ram_mb\"",
            "\"peak_ws_mb\"",
            "\"exit_status\"",
            "\"dred_count\"",
            "\"device_removed_count\"",
            "\"fatal_error_count\"",
        ] {
            assert!(json.contains(key), "missing key {key} in {json}");
        }

        // 4. Backwards compatibility: app_open & game_launch omit all game_exit metrics
        let open_payload =
            build_authorized_payload(&cfg, &hw, "0.1.29", TelemetryEventKind::AppOpen).unwrap();
        let open_json = serde_json::to_string(&open_payload).unwrap();
        assert!(!open_json.contains("avg_fps"));
        assert!(!open_json.contains("peak_vram_mb"));
        assert!(!open_json.contains("exit_status"));

        // 5. Exit status classification
        assert_eq!(classify_exit_status(Some(0), false, 0, 0), "clean");
        assert_eq!(classify_exit_status(Some(1), false, 0, 0), "crash");
        assert_eq!(classify_exit_status(Some(1), false, 1, 0), "device_removed");
        assert_eq!(classify_exit_status(Some(0), false, 0, 2), "device_removed");
        assert_eq!(classify_exit_status(Some(1), true, 0, 0), "killed");
    }
}
