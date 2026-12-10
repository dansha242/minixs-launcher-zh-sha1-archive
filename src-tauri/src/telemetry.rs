use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::{build_play_args, LauncherConfig};
use crate::hardware::{classify_preset_slug, classify_rt_mode, HardwareInfo};
use crate::lab_runs::{find_session_play_log, parse_run_log, LabRunRecord};
use crate::logs::{filter_crashes_log_since, find_latest_crashes_log};
use crate::sanitizer::{
    build_high_signal_log_slice, sanitize_performance_log, sanitize_text, SanitizeContext,
    PERF_LOG_MAX_BYTES, PERF_LOG_MAX_CHARS,
};

/// Minimum non-whitespace character count accepted by the Cloudflare `/report-log` Worker.
pub const PERF_LOG_MIN_CHARS: usize = 32;

/// Compiled-in default telemetry/presence endpoint (overridable at build time via
/// `MINIVI_TELEMETRY_ENDPOINT`, or at runtime in Settings -> Telemetry Endpoint URL).
pub const DEFAULT_TELEMETRY_ENDPOINT: &str = match option_env!("MINIVI_TELEMETRY_ENDPOINT") {
    Some(url) => url,
    None => "https://api.minixs.dev",
};

/// Superseded default `*.workers.dev` host (auto-migrated to the built-in default so regions
/// where `workers.dev` is blocked switch transparently to `https://api.minixs.dev`).
pub const LEGACY_TELEMETRY_ENDPOINT_HOST: &str =
    "minivi-launcher-telemetry.androtim2006-cloudflare.workers.dev";

/// Returns `true` if `url` points at the superseded default `*.workers.dev` host.
pub fn is_legacy_default_telemetry_endpoint(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.split(':').next().unwrap_or("");
    host == LEGACY_TELEMETRY_ENDPOINT_HOST
}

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
    pub p1_low_fps: Option<f64>,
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
    pub crash_kind: Option<String>,
    pub crash_sig: Option<String>,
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
    pub p1_low_fps: Option<f64>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crash_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crash_sig: Option<String>,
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
/// Any legacy saved override pointing at the superseded default `*.workers.dev` host transparently
/// falls back to `DEFAULT_TELEMETRY_ENDPOINT`.
pub fn resolve_telemetry_endpoint(cfg: &LauncherConfig) -> Option<String> {
    let candidate = cfg
        .telemetry_endpoint_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !is_legacy_default_telemetry_endpoint(s))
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
    static TESTER_KEY_RE: OnceLock<Regex> = OnceLock::new();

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
    let tester_key_re = TESTER_KEY_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(?:mxs|mvi)_t_[A-Za-z0-9_\-]{6,}\b")
            .expect("valid telemetry tester key regex")
    });

    let step1 = path_re.replace_all(raw, "");
    let step2 = email_re.replace_all(&step1, "");
    let step3 = env_re.replace_all(&step2, "");
    let step4 = tester_key_re.replace_all(&step3, "");
    let cleaned: String = step4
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
        p1_low_fps: None,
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
        crash_kind: None,
        crash_sig: None,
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
        p1_low_fps: None,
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
        crash_kind: None,
        crash_sig: None,
    }
}

fn round_opt_f64(v: Option<f64>) -> Option<f64> {
    v.filter(|n| n.is_finite() && *n >= 0.0)
        .map(|n| (n * 100.0).round() / 100.0)
}

/// Returns `true` for intentional clean process exit codes: `0` (normal exit) and `75`
/// (`SILENT_RESTART_EXIT_CODE`, used by MiniVI when restarting cleanly after saving F1 settings
/// or finishing first-launch warmup).
pub fn is_clean_exit_code(exit_code: Option<i32>) -> bool {
    matches!(
        exit_code,
        Some(0) | Some(crate::config::SILENT_RESTART_EXIT_CODE)
    )
}

/// Returns `true` ONLY for genuine crashes/GPU resets — NEVER when stopped by the user,
/// NEVER on clean restart exit code `75`, and NEVER when the process exited cleanly
/// (`exit_code == Some(0)`) with 0 DRED, 0 Device Removed, and 0 fatal errors.
pub fn is_session_crash(
    exit_code: Option<i32>,
    killed_by_user: bool,
    dred_count: u64,
    device_removed_count: u64,
    fatal_error_count: u64,
) -> bool {
    if killed_by_user || exit_code == Some(crate::config::SILENT_RESTART_EXIT_CODE) {
        return false;
    }
    if exit_code == Some(0)
        && dred_count == 0
        && device_removed_count == 0
        && fatal_error_count == 0
    {
        return false;
    }
    true
}

fn log_indicates_clean_code_zero_exit(play_log: Option<&str>) -> bool {
    play_log.is_some_and(|txt| {
        let lower = txt.to_ascii_lowercase();
        lower.contains("ending process with bounded driver teardown code=0")
            || lower.contains("bounded driver teardown code=0")
    })
}

fn log_indicates_clean_restart_exit(play_log: Option<&str>) -> bool {
    play_log.is_some_and(|txt| {
        let lower = txt.to_ascii_lowercase();
        lower.contains("exiting for parent launcher restart code=75")
            || lower.contains("parent launcher restart code=75")
    })
}

/// Normalizes process exit status into `"clean" | "crash" | "device_removed" | "killed"`.
/// Clean restart exit code `75` is always classified as `"clean"`.
pub fn classify_exit_status(
    exit_code: Option<i32>,
    killed_by_user: bool,
    device_removed_count: u64,
    dred_count: u64,
) -> String {
    if killed_by_user {
        "killed".to_owned()
    } else if exit_code == Some(crate::config::SILENT_RESTART_EXIT_CODE) {
        "clean".to_owned()
    } else if device_removed_count > 0 || dred_count > 0 {
        "device_removed".to_owned()
    } else if exit_code == Some(0) {
        "clean".to_owned()
    } else {
        "crash".to_owned()
    }
}

/// Allowed lowercase `crash_kind` buckets accepted by the Cloudflare telemetry backend.
const VALID_CRASH_KINDS: &[&str] = &[
    "device_hung",
    "device_removed",
    "dred",
    "oom",
    "access_violation",
    "dstorage_corrupt",
    "pso_fail",
    "panic",
    "unknown",
];

fn sanitize_crash_sig(raw: &str) -> Option<String> {
    // Strip any path segments before passing through general zero-PII sanitization.
    let no_paths = raw.replace(['\\', '/'], " ");
    let cleaned = sanitize_telemetry_field(&no_paths, 96);
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn normalize_module_basename(raw_mod: &str) -> String {
    let base = raw_mod
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(raw_mod)
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | '[' | ']' | ',' | ':'));
    let lower = base.to_ascii_lowercase();
    if lower.starts_with("victory-image-")
        || lower.starts_with("minivi")
        || lower.starts_with("victory.")
        || lower == "victory.exe"
    {
        "title".to_owned()
    } else if lower.ends_with(".dll") || lower.ends_with(".exe") || lower.ends_with(".sys") {
        lower
    } else {
        "title".to_owned()
    }
}

/// Extracts a zero-PII `(crash_kind, crash_sig)` pair from session diagnostic sources
/// (`crashes.log`, `minivi-play-*.log`, and `stderr`). Never emits local paths, usernames,
/// drive letters, or raw log dumps.
pub fn extract_crash_diagnostics(
    crashes_log: Option<&str>,
    play_log: Option<&str>,
    stderr_tail: Option<&str>,
    exit_code: Option<i32>,
    dred_count: u64,
    device_removed_count: u64,
) -> (String, String) {
    static DRED_OP_RE: OnceLock<Regex> = OnceLock::new();
    static DSTORAGE_HEX_RE: OnceLock<Regex> = OnceLock::new();
    static EXC_CODE_RE: OnceLock<Regex> = OnceLock::new();
    static MOD_OFFSET_RE: OnceLock<Regex> = OnceLock::new();
    static AT_OFFSET_RE: OnceLock<Regex> = OnceLock::new();
    static PANIC_LOC_RE: OnceLock<Regex> = OnceLock::new();

    let dred_op_re = DRED_OP_RE.get_or_init(|| {
        Regex::new(r"(?i)dred[^\r\n]*?(?:\bop\s*[=:]\s*|breadcrumb\s*[=:]\s*|last\s+completed(?:\s+op)?\s*[=:]\s*)([a-z0-9_]+)")
            .expect("valid dred op regex")
    });
    let dstorage_hex_re = DSTORAGE_HEX_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:dstorage|directstorage)[^\r\n]{0,120}?(0x[0-9a-f]{8})")
            .expect("valid dstorage hex regex")
    });
    let exc_code_re = EXC_CODE_RE.get_or_init(|| {
        Regex::new(r"(?i)(0xc[0-9a-f]{7})").expect("valid exception code regex")
    });
    let mod_offset_re = MOD_OFFSET_RE.get_or_init(|| {
        Regex::new(r"(?i)([a-z0-9_./\\:-]+\.(?:dll|exe|sys))\s*\+\s*(0x[0-9a-f]+)")
            .expect("valid module+offset regex")
    });
    let at_offset_re = AT_OFFSET_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:@|\bat\b|\+)\s*(0x[0-9a-f]{4,16})").expect("valid offset regex")
    });
    let panic_loc_re = PANIC_LOC_RE.get_or_init(|| {
        Regex::new(r"(?i)panicked\s+at[^\r\n]*?([a-z0-9_.-]+\.rs):(\d+)")
            .expect("valid panic location regex")
    });

    // Combine sources prioritizing crashes.log -> play log -> stderr
    let mut combined = String::new();
    for src in [crashes_log, play_log, stderr_tail].into_iter().flatten() {
        if !src.trim().is_empty() {
            if !combined.is_empty() {
                combined.push('\n');
            }
            combined.push_str(src);
        }
    }
    let lower = combined.to_ascii_lowercase();

    // 1. DRED specific breadcrumb/op
    if let Some(c) = dred_op_re.captures(&combined) {
        let op = c[1].to_ascii_lowercase();
        let sig = sanitize_crash_sig(&format!("dred:{op}")).unwrap_or_else(|| "dred:fault".to_owned());
        return ("dred".to_owned(), sig);
    }

    // 2. DXGI Device Hung (0x887A0006)
    if lower.contains("0x887a0006")
        || lower.contains("dxgi_error_device_hung")
        || lower.contains("device hung")
    {
        return ("device_hung".to_owned(), "0x887a0006".to_owned());
    }

    // 3. DXGI Device Removed / Reset (0x887A0005 / 0x887A0007)
    if lower.contains("0x887a0007") || lower.contains("dxgi_error_device_reset") {
        return ("device_removed".to_owned(), "0x887a0007".to_owned());
    }
    if lower.contains("0x887a0005")
        || lower.contains("dxgi_error_device_removed")
        || lower.contains("device removed")
        || device_removed_count > 0
    {
        return ("device_removed".to_owned(), "0x887a0005".to_owned());
    }

    // 4. DRED counter without explicit op name
    if dred_count > 0 || lower.contains("dred page fault") || lower.contains("dred breadcrumb") {
        return ("dred".to_owned(), "dred:page_fault".to_owned());
    }

    // 5. Out of Memory / Commit Exhaustion (prioritized over generic DirectStorage warnings)
    if lower.contains("0x8007000e")
        || lower.contains("e_outofmemory")
        || lower.contains("outofmemory")
        || lower.contains("out of memory")
        || lower.contains("out-of-vram")
        || lower.contains("commit_left_mb=0")
        || lower.contains("oom_commit")
        || lower.contains("commit exhausted")
    {
        let sig = if lower.contains("commit_left_mb=0")
            || lower.contains("oom_commit")
            || lower.contains("commit exhausted")
        {
            "oom_commit".to_owned()
        } else {
            "e_outofmemory".to_owned()
        };
        return ("oom".to_owned(), sig);
    }

    // 6. Access Violation / Unhandled Exception (crashes.log or stderr — prioritized over DirectStorage)
    if lower.contains("0xc0000005")
        || lower.contains("access_violation")
        || lower.contains("access violation")
        || lower.contains("unhandled exception")
        || crashes_log.is_some_and(|c| !c.trim().is_empty())
    {
        let exc = exc_code_re
            .captures(&combined)
            .map(|c| c[1].to_ascii_lowercase())
            .unwrap_or_else(|| "0xc0000005".to_owned());

        let sig = if let Some(m) = mod_offset_re.captures(&combined) {
            let norm_mod = normalize_module_basename(&m[1]);
            let off = m[2].to_ascii_lowercase();
            if norm_mod == "title" {
                format!("{exc}@+{off}")
            } else {
                format!("{norm_mod}+{off}")
            }
        } else if let Some(a) = at_offset_re.captures(&combined) {
            format!("{exc}@+{}", a[1].to_ascii_lowercase())
        } else {
            exc
        };
        return (
            "access_violation".to_owned(),
            sanitize_crash_sig(&sig).unwrap_or_else(|| "0xc0000005".to_owned()),
        );
    }

    // 7. DirectStorage decompression / IO corruption (must match on the SAME non-warning line so
    //    harmless DirectStorage info/warning lines never falsely trigger `dstorage_corrupt`)
    if let Some(ds_line) = combined.lines().find(|line| {
        let l = line.to_ascii_lowercase();
        let mentions_ds = l.contains("dstorage") || l.contains("directstorage");
        if !mentions_ds {
            return false;
        }
        let is_warn_only = (l.contains(" warn ") || l.starts_with("warn"))
            && !l.contains("0x8007000d")
            && !l.contains("0x8924")
            && !l.contains("corrupt");
        if is_warn_only {
            return false;
        }
        l.contains("0x8007000d")
            || l.contains("0x8924")
            || l.contains("corrupt")
            || l.contains("decompress")
            || l.contains("failed")
            || l.contains("error")
    }) {
        let ds_lower = ds_line.to_ascii_lowercase();
        let sig = if let Some(c) = dstorage_hex_re.captures(ds_line) {
            format!("dstorage:{}", c[1].to_ascii_lowercase())
        } else if ds_lower.contains("0x8007000d") {
            "dstorage:0x8007000d".to_owned()
        } else {
            "dstorage:io_error".to_owned()
        };
        return (
            "dstorage_corrupt".to_owned(),
            sanitize_crash_sig(&sig).unwrap_or_else(|| "dstorage:io_error".to_owned()),
        );
    }

    // 8. PSO / Pipeline State Creation Failure (line-by-line so benign `LARP_HW_RT=0` RT-shader
    //    warnings or INFO/WARN lines never falsely tag a run as `pso_fail:compute`)
    let hw_rt_disabled = lower.contains("larp_hw_rt=0")
        || lower.contains("victory_hw_rt=0")
        || lower.contains("hw_rt=0");
    if let Some(pso_line) = combined.lines().find(|line| {
        let l = line.trim().to_ascii_lowercase();
        if l.is_empty() {
            return false;
        }
        let is_fatal_marker = l.contains("fatal") || l.contains("panicked at");
        let is_non_error_level = l.contains(" warn ")
            || l.starts_with("warn")
            || l.contains("[warn]")
            || l.contains(" info ")
            || l.starts_with("info")
            || l.contains("[info]")
            || l.contains(" debug ")
            || l.starts_with("debug")
            || l.contains(" trace ")
            || l.starts_with("trace");
        if is_non_error_level && !is_fatal_marker {
            return false;
        }
        // Skip benign non-fatal / fallback / skipped shader lines (e.g. RT shaders skipped on LARP_HW_RT=0)
        if !is_fatal_marker
            && (l.contains("non-fatal")
                || l.contains("nonfatal")
                || l.contains("continuing without")
                || l.contains("skipping ")
                || l.contains("skipped")
                || l.contains("falling back")
                || l.contains("dropped per frame"))
        {
            return false;
        }
        if hw_rt_disabled
            && !is_fatal_marker
            && (l.contains("ray")
                || l.contains("rtpso")
                || l.contains("tlas")
                || l.contains("blas")
                || l.contains("dxr")
                || l.contains("rtgi")
                || l.contains("acceleration")
                || l.contains("rt_")
                || l.contains(" rt "))
        {
            return false;
        }
        let mentions_pso_api = l.contains("creategraphicspipelinestate")
            || l.contains("createcomputepipelinestate")
            || l.contains("createstateobject")
            || l.contains("pso");
        let has_failure = l.contains("fail")
            || l.contains("error")
            || l.contains("fatal")
            || l.contains("panic")
            || l.contains("0x8")
            || l.contains("e_invalidarg")
            || l.contains("e_fail");
        mentions_pso_api && has_failure
    }) {
        let pl = pso_line.to_ascii_lowercase();
        let stage = if pl.contains("createcomputepipelinestate") || pl.contains("compute") {
            "compute"
        } else if pl.contains("createstateobject")
            || pl.contains("raytracing")
            || pl.contains("rtpso")
        {
            "raytracing"
        } else if pl.contains("creategraphicspipelinestate") || pl.contains("graphics") {
            "graphics"
        } else {
            "pipeline"
        };
        return ("pso_fail".to_owned(), format!("pso_fail:{stage}"));
    }

    // 9. Rust Panic (basename + line only)
    if lower.contains("panicked at") {
        let sig = if let Some(c) = panic_loc_re.captures(&combined) {
            let file_base = c[1].to_ascii_lowercase();
            let line = &c[2];
            format!("panic:{file_base}:{line}")
        } else {
            "panic:runtime".to_owned()
        };
        return (
            "panic".to_owned(),
            sanitize_crash_sig(&sig).unwrap_or_else(|| "panic:runtime".to_owned()),
        );
    }

    // 10. Fallback unknown crash
    let fallback_sig = match exit_code {
        Some(code) if code != 0 => format!("exit_code:{code}"),
        _ => "fatal_error".to_owned(),
    };
    ("unknown".to_owned(), fallback_sig)
}

/// Collects anonymous post-session performance, VRAM/RAM, stability, and (on crash only)
/// zero-PII `crash_kind` / `crash_sig` summary metrics from a finalized `LabRunRecord` or by
/// parsing the session's `minivi-play-*.log`, `crashes.log`, and stderr tail.
pub fn collect_session_exit_metrics(
    victory_home: &Path,
    data_dir: Option<&Path>,
    started_at: u64,
    ended_at: u64,
    exit_code: Option<i32>,
    killed_by_user: bool,
    stderr_tail: Option<&str>,
    lab_run: Option<&LabRunRecord>,
) -> SessionExitMetrics {
    let wall_secs = ended_at.saturating_sub(started_at);

    let play_log_content: Option<String> = lab_run
        .and_then(|r| r.log_path.as_deref())
        .and_then(|p| std::fs::read_to_string(p).ok())
        .or_else(|| {
            find_session_play_log(victory_home, started_at, Some(ended_at))
                .and_then(|p| std::fs::read_to_string(p).ok())
        });

    let effective_exit_code = if exit_code.is_none() && !killed_by_user {
        if log_indicates_clean_restart_exit(play_log_content.as_deref()) {
            Some(crate::config::SILENT_RESTART_EXIT_CODE)
        } else if log_indicates_clean_code_zero_exit(play_log_content.as_deref()) {
            Some(0)
        } else {
            None
        }
    } else {
        exit_code
    };

    let mut metrics = if let Some(rec) = lab_run {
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
        SessionExitMetrics {
            perf_source: Some(perf_source),
            duration_secs,
            avg_fps: round_opt_f64(rec.performance.avg_fps),
            p1_low_fps: round_opt_f64(rec.performance.p1_low_fps),
            min_fps: round_opt_f64(rec.performance.min_fps),
            max_fps: round_opt_f64(rec.performance.max_fps),
            avg_frametime_ms: round_opt_f64(rec.performance.avg_frametime_ms),
            gpu_busy_ms: round_opt_f64(rec.performance.gpu_busy_ms),
            cpu_submit_ms: round_opt_f64(rec.performance.cpu_submit_ms),
            peak_vram_mb: rec.memory.peak_dedicated_vram_mb,
            min_vram_budget_mb: rec.memory.min_dxgi_budget_mb,
            peak_shared_vram_mb: rec.memory.peak_shared_vram_mb,
            peak_ram_mb: rec
                .memory
                .peak_private_commit_mb
                .or(rec.memory.peak_working_set_mb),
            peak_ws_mb: rec.memory.peak_working_set_mb,
            exit_status: Some(classify_exit_status(
                effective_exit_code,
                killed_by_user,
                dev_rem,
                dred,
            )),
            dred_count: Some(dred),
            device_removed_count: Some(dev_rem),
            fatal_error_count: Some(fatal),
            crash_kind: None,
            crash_sig: None,
        }
    } else if let Some(ref content) = play_log_content {
        let parsed = parse_run_log(content);
        let perf_source = match parsed.performance.source.as_str() {
            "presentmon" | "log" | "none" => parsed.performance.source.clone(),
            _ => "none".to_owned(),
        };
        let dred = parsed.stability.dred_count as u64;
        let dev_rem = parsed.stability.device_removed_count as u64;
        let fatal = parsed.stability.fatal_error_count as u64;
        SessionExitMetrics {
            perf_source: Some(perf_source),
            duration_secs: Some(wall_secs),
            avg_fps: round_opt_f64(parsed.performance.avg_fps),
            p1_low_fps: round_opt_f64(parsed.performance.p1_low_fps),
            min_fps: round_opt_f64(parsed.performance.min_fps),
            max_fps: round_opt_f64(parsed.performance.max_fps),
            avg_frametime_ms: round_opt_f64(parsed.performance.avg_frametime_ms),
            gpu_busy_ms: round_opt_f64(parsed.performance.gpu_busy_ms),
            cpu_submit_ms: round_opt_f64(parsed.performance.cpu_submit_ms),
            peak_vram_mb: parsed.memory.peak_dedicated_vram_mb,
            min_vram_budget_mb: parsed.memory.min_dxgi_budget_mb,
            peak_shared_vram_mb: parsed.memory.peak_shared_vram_mb,
            peak_ram_mb: parsed
                .memory
                .peak_private_commit_mb
                .or(parsed.memory.peak_working_set_mb),
            peak_ws_mb: parsed.memory.peak_working_set_mb,
            exit_status: Some(classify_exit_status(
                effective_exit_code,
                killed_by_user,
                dev_rem,
                dred,
            )),
            dred_count: Some(dred),
            device_removed_count: Some(dev_rem),
            fatal_error_count: Some(fatal),
            crash_kind: None,
            crash_sig: None,
        }
    } else {
        SessionExitMetrics {
            perf_source: Some("none".to_owned()),
            duration_secs: Some(wall_secs),
            exit_status: Some(classify_exit_status(
                effective_exit_code,
                killed_by_user,
                0,
                0,
            )),
            dred_count: Some(0),
            device_removed_count: Some(0),
            fatal_error_count: Some(0),
            ..Default::default()
        }
    };

    let dred = metrics.dred_count.unwrap_or(0);
    let dev_rem = metrics.device_removed_count.unwrap_or(0);
    let fatal = metrics.fatal_error_count.unwrap_or(0);
    let is_crash = is_session_crash(effective_exit_code, killed_by_user, dred, dev_rem, fatal);

    // Never scan logs for OOM/DirectStorage/crash signatures on clean exit codes (`0` or `75`).
    if is_crash && !is_clean_exit_code(effective_exit_code) {
        let session_crashes = find_latest_crashes_log(victory_home, data_dir)
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|raw| filter_crashes_log_since(&raw, started_at.saturating_sub(5)))
            .filter(|s| !s.trim().is_empty());

        let (kind, sig) = extract_crash_diagnostics(
            session_crashes.as_deref(),
            play_log_content.as_deref(),
            stderr_tail,
            effective_exit_code,
            dred,
            dev_rem,
        );
        metrics.crash_kind = Some(kind);
        metrics.crash_sig = Some(sig);
    }

    metrics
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
    payload.p1_low_fps = round_opt_f64(metrics.p1_low_fps);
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

    // Only emit crash_kind & crash_sig when the session actually crashed (omitted on clean exits
    // with 0 DRED / 0 Device Removed / 0 fatal errors, and omitted whenever stopped by the user).
    let is_killed = payload.exit_status.as_deref() == Some("killed");
    let is_clean_zero = payload.exit_status.as_deref() == Some("clean")
        && payload.dred_count.unwrap_or(0) == 0
        && payload.device_removed_count.unwrap_or(0) == 0
        && payload.fatal_error_count.unwrap_or(0) == 0;
    let is_crash = !is_killed && !is_clean_zero;
    if is_crash {
        payload.crash_kind = metrics
            .crash_kind
            .as_deref()
            .map(|s| sanitize_telemetry_field(s, 32).to_ascii_lowercase())
            .filter(|s| VALID_CRASH_KINDS.contains(&s.as_str()));
        payload.crash_sig = metrics
            .crash_sig
            .as_deref()
            .and_then(sanitize_crash_sig);
    }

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

/// Heartbeat interval (270 seconds / 4.5 min) — keeps live online presence fresh inside the
/// Worker's 6-minute (360s) `ONLINE_WINDOW_SECS` window while reducing Cloudflare Worker load.
pub const TELEMETRY_HEARTBEAT_INTERVAL_SECS: u64 = 270;
/// Lower/upper bounds for server-provided `next_heartbeat_secs` pacing overrides.
pub const TELEMETRY_HEARTBEAT_MIN_SECS: u64 = 60;
pub const TELEMETRY_HEARTBEAT_MAX_SECS: u64 = 600;
/// Standalone `GET /online` fallback interval (300 seconds / 5 min) — used only when opted out & window visible.
pub const ONLINE_POLL_INTERVAL_SECS: u64 = 300;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct PingResponse {
    #[serde(default)]
    pub online: Option<u64>,
    #[serde(default)]
    pub next_heartbeat_secs: Option<u64>,
}

/// Parses an optional `POST /ping` JSON response body (e.g. `{"ok": true, "online": 25,
/// "next_heartbeat_secs": 300}`). Gracefully returns `None` on invalid JSON so older Worker
/// deployments remain 100% backwards-compatible.
pub fn parse_ping_response(body: &str) -> Option<PingResponse> {
    serde_json::from_str::<PingResponse>(body).ok()
}

/// Extracts an optional piggybacked `online` integer from a `POST /ping` JSON response body
/// (e.g. `{"ok": true, "online": 25}`). Gracefully returns `None` when absent, null, or invalid
/// JSON so older Worker deployments remain 100% backwards-compatible.
pub fn parse_ping_response_online(body: &str) -> Option<u64> {
    parse_ping_response(body)?.online
}

/// Clamps an optional server-provided `next_heartbeat_secs` to `60..=600` seconds, falling back
/// to `TELEMETRY_HEARTBEAT_INTERVAL_SECS` (270s) when absent.
pub fn resolve_next_heartbeat_secs(server_hint: Option<u64>) -> u64 {
    server_hint
        .map(|s| s.clamp(TELEMETRY_HEARTBEAT_MIN_SECS, TELEMETRY_HEARTBEAT_MAX_SECS))
        .unwrap_or(TELEMETRY_HEARTBEAT_INTERVAL_SECS)
}

/// Returns `true` only when a standalone `GET /online` poll tick should run:
/// - Skips if the user is opted into presence or telemetry (their 240s `POST /ping` heartbeat
///   already receives the piggybacked `online` count with zero extra requests).
/// - Skips if the main window is hidden or minimized.
pub fn should_poll_standalone_online(
    cfg: &LauncherConfig,
    window_visible: bool,
    window_minimized: bool,
) -> bool {
    let opted_in = cfg.presence_opt_in == Some(true) || cfg.telemetry_opt_in == Some(true);
    !opted_in && window_visible && !window_minimized
}

/// Sends a single authorized telemetry/presence `POST /ping` (3-second timeout) and returns
/// the parsed `PingResponse` (`online` + optional `next_heartbeat_secs`) if available.
pub async fn send_telemetry_ping_full(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    event: TelemetryEventKind,
) -> Option<PingResponse> {
    let endpoint = resolve_telemetry_endpoint(cfg)?;
    let payload = build_authorized_payload(cfg, hw, app_version, event)?;

    let url = if endpoint.ends_with("/ping") {
        endpoint
    } else {
        format!("{}/ping", endpoint.trim_end_matches('/'))
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(TELEMETRY_TIMEOUT_SECS))
        .user_agent(format!("MiniVI-Launcher/{}", payload.launcher_version))
        .build()
        .ok()?;
    let resp = client.post(url).json(&payload).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    parse_ping_response(&body)
}

/// Sends a single authorized telemetry/presence `POST /ping` (3-second timeout) and returns
/// the piggybacked `online` count if the Worker included one in its JSON response.
pub async fn send_telemetry_ping(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    event: TelemetryEventKind,
) -> Option<u64> {
    send_telemetry_ping_full(cfg, hw, app_version, event)
        .await
        .and_then(|r| r.online)
}

/// Fire-and-forget async `POST /ping` with 3-second timeout. Silent on offline/errors; never blocks
/// UI startup or game launch. If the Worker's JSON response includes an integer `online` field and
/// `app` is provided, immediately emits `"online-count-updated"` with that count.
pub fn dispatch_telemetry_ping(
    app: Option<tauri::AppHandle>,
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    event: TelemetryEventKind,
) {
    if resolve_telemetry_endpoint(cfg).is_none()
        || build_authorized_payload(cfg, hw, app_version, event).is_none()
    {
        return;
    }
    let cfg_owned = cfg.clone();
    let hw_owned = hw.clone();
    let ver_owned = app_version.to_owned();

    tauri::async_runtime::spawn(async move {
        if let Some(online) = send_telemetry_ping(&cfg_owned, &hw_owned, &ver_owned, event).await {
            if let Some(handle) = app {
                use tauri::Emitter;
                let _ = handle.emit("online-count-updated", online);
            }
        }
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

/// Minimum gameplay duration (in seconds) for the polite post-run performance log prompt (5 min).
pub const PERF_LOG_PROMPT_MIN_SECS: u64 = 300;
const PERF_LOG_UPLOAD_TIMEOUT_SECS: u64 = 30;

/// Candidate metadata emitted to the frontend after a gameplay session finishes so the user can
/// optionally share a redacted diagnostic log with 1 click.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerfLogPromptCandidate {
    pub duration_secs: u64,
    pub avg_fps: Option<f64>,
    pub exit_status: String,
    pub crash_kind: Option<String>,
    pub crash_sig: Option<String>,
    pub minivi_version: String,
    pub res: String,
    pub rt_mode: String,
    pub preset: String,
    pub log_path: Option<String>,
    pub lab_run_id: Option<String>,
}

/// Exact JSON body accepted by `POST {telemetry_base}/report-log` (zero auth header needed).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerformanceLogReportPayload {
    pub install_id: String,
    pub launcher_version: String,
    pub minivi_version: String,
    pub gpu: String,
    pub vram_gb: u64,
    pub cpu: String,
    pub ram_gb: u64,
    pub res: String,
    pub rt_mode: String,
    pub preset: String,
    pub duration_secs: u64,
    pub avg_fps: Option<f64>,
    pub exit_status: String,
    pub crash_kind: Option<String>,
    pub crash_sig: Option<String>,
    pub note: Option<String>,
    pub log_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharePerfLogResult {
    pub ok: bool,
    pub endpoint: String,
    pub status_code: u16,
    pub bytes_sent: usize,
    pub trimmed: bool,
    pub log_key: String,
    pub already_uploaded: bool,
    pub message: String,
}

/// Computes a stable, case-insensitive deduplication key for a performance log upload
/// (preferring the log filename such as `minivi-play-20261203-190000.log` so sharing from
/// the post-run prompt, Lab Runs, or Logs tab all map to the exact same key).
pub fn canonical_perf_log_key(log_path: Option<&str>, fallback_key: Option<&str>) -> String {
    if let Some(p) = log_path.map(str::trim).filter(|s| !s.is_empty()) {
        let trimmed = crate::sanitizer::path_leaf(p).trim();
        if !trimmed.is_empty() {
            return trimmed.to_ascii_lowercase();
        }
        return p.to_ascii_lowercase();
    }
    if let Some(fb) = fallback_key.map(str::trim).filter(|s| !s.is_empty()) {
        return fb.to_ascii_lowercase();
    }
    "live-session".to_owned()
}

/// In-memory deduplication & concurrency guard preventing accidental duplicate `/report-log`
/// uploads (both double-clicks while uploading and repeated clicks on the same log file).
#[derive(Debug, Default)]
pub struct PerfLogUploadTracker {
    uploaded: HashSet<String>,
    in_flight: HashSet<String>,
}

impl PerfLogUploadTracker {
    /// Reserves `key` for an upload attempt. Returns `Err("already_uploaded")` if this log was
    /// already uploaded cleanly, or `Err("in_flight")` if an upload for it is already running.
    pub fn begin_upload(&mut self, key: &str) -> Result<(), &'static str> {
        let norm = key.trim().to_ascii_lowercase();
        if norm.is_empty() {
            return Ok(());
        }
        if self.uploaded.contains(&norm) {
            return Err("already_uploaded");
        }
        if !self.in_flight.insert(norm) {
            return Err("in_flight");
        }
        Ok(())
    }

    pub fn mark_uploaded(&mut self, key: &str) {
        let norm = key.trim().to_ascii_lowercase();
        if !norm.is_empty() {
            self.in_flight.remove(&norm);
            self.uploaded.insert(norm);
        }
    }

    pub fn abort_upload(&mut self, key: &str) {
        let norm = key.trim().to_ascii_lowercase();
        if !norm.is_empty() {
            self.in_flight.remove(&norm);
        }
    }

    pub fn is_uploaded(&self, key: &str) -> bool {
        let norm = key.trim().to_ascii_lowercase();
        !norm.is_empty() && self.uploaded.contains(&norm)
    }

    pub fn list_uploaded(&self) -> Vec<String> {
        let mut items: Vec<String> = self.uploaded.iter().cloned().collect();
        items.sort();
        items
    }
}

/// Returns `true` when a finished gameplay session qualifies for the polite post-run performance
/// log share prompt (`duration_secs >= 300` or `exit_status` is `"crash"` / `"device_removed"`).
pub fn is_perf_log_prompt_eligible(duration_secs: u64, exit_status: &str) -> bool {
    duration_secs >= PERF_LOG_PROMPT_MIN_SECS
        || matches!(exit_status, "crash" | "device_removed")
}

/// Normalizes a telemetry endpoint URL into its canonical Cloudflare Worker base URL,
/// stripping any trailing slash or known endpoint path suffix.
pub fn normalize_telemetry_base_url(endpoint: &str) -> Option<String> {
    let trimmed = endpoint.trim().trim_end_matches('/');
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return None;
    }
    let base = trimmed
        .strip_suffix("/ping")
        .or_else(|| trimmed.strip_suffix("/report-log"))
        .or_else(|| trimmed.strip_suffix("/tester/verify"))
        .or_else(|| trimmed.strip_suffix("/tester/feedback"))
        .or_else(|| trimmed.strip_suffix("/tester/my-reports"))
        .or_else(|| trimmed.strip_suffix("/tester/profile"))
        .or_else(|| trimmed.strip_suffix("/tester/apply"))
        .or_else(|| trimmed.strip_suffix("/tester/claim"))
        .or_else(|| trimmed.strip_suffix("/tester/public-feed"))
        .unwrap_or(trimmed);
    Some(base.trim_end_matches('/').to_owned())
}

/// Resolves the canonical Cloudflare Worker base URL from the configured or compiled-in
/// telemetry endpoint, stripping any trailing path suffix such as `/ping` or `/report-log`.
pub fn resolve_telemetry_base_url(cfg: &LauncherConfig) -> Option<String> {
    let endpoint = resolve_telemetry_endpoint(cfg)?;
    normalize_telemetry_base_url(&endpoint)
}

/// Resolves `{telemetry_base}/report-log` from the configured or compiled-in telemetry endpoint.
pub fn resolve_report_log_url(cfg: &LauncherConfig) -> Option<String> {
    resolve_telemetry_base_url(cfg).map(|base| format!("{base}/report-log"))
}

pub fn build_perf_log_prompt_candidate(
    cfg: &LauncherConfig,
    metrics: &SessionExitMetrics,
    log_path: Option<String>,
    lab_run_id: Option<String>,
) -> PerfLogPromptCandidate {
    let s = &cfg.launch_settings;
    PerfLogPromptCandidate {
        duration_secs: metrics.duration_secs.unwrap_or(0),
        avg_fps: round_opt_f64(metrics.avg_fps),
        exit_status: metrics
            .exit_status
            .clone()
            .unwrap_or_else(|| "clean".to_owned()),
        crash_kind: metrics.crash_kind.clone(),
        crash_sig: metrics.crash_sig.clone(),
        minivi_version: sanitize_minivi_version(cfg),
        res: format_res_slug(cfg),
        rt_mode: classify_rt_mode(s).to_owned(),
        preset: classify_preset_slug(&cfg.active_profile_id, s).to_owned(),
        log_path,
        lab_run_id,
    }
}

/// Builds a strictly redacted, smart-trimmed (`<= 190 KB`) JSON payload for
/// `POST {telemetry_base}/report-log`.
#[allow(clippy::too_many_arguments)]
pub fn build_perf_log_report_payload(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    candidate: &PerfLogPromptCandidate,
    raw_log: &str,
    note: Option<&str>,
    sanitize_ctx: &SanitizeContext,
) -> (PerformanceLogReportPayload, bool) {
    let install_id = if is_valid_uuid_v4(&cfg.telemetry_install_id) {
        cfg.telemetry_install_id.clone()
    } else {
        generate_uuid_v4()
    };
    let vram_gb = ((hw.gpu.vram_mb as f64) / 1024.0).round() as u64;
    let ram_gb = ((hw.system_ram_mb as f64) / 1024.0).round() as u64;
    let gpu = sanitize_telemetry_field(&hw.gpu.name, 80);
    let cpu = sanitize_telemetry_field(&hw.cpu_name, 80);
    let minivi_version = sanitize_telemetry_field(&candidate.minivi_version, 60);
    let res = sanitize_telemetry_field(&candidate.res, 24);
    let rt_mode = sanitize_telemetry_field(&candidate.rt_mode, 16);
    let preset = sanitize_telemetry_field(&candidate.preset, 32);
    let exit_status = sanitize_telemetry_field(&candidate.exit_status, 32);
    let is_crash = exit_status != "clean" && exit_status != "killed";
    let crash_kind = if is_crash {
        candidate
            .crash_kind
            .as_deref()
            .map(|s| sanitize_telemetry_field(s, 32).to_ascii_lowercase())
            .filter(|s| VALID_CRASH_KINDS.contains(&s.as_str()))
    } else {
        None
    };
    let crash_sig = if is_crash {
        candidate.crash_sig.as_deref().and_then(sanitize_crash_sig)
    } else {
        None
    };

    let clean_note = note
        .map(|n| sanitize_text(n, sanitize_ctx))
        .map(|n| sanitize_telemetry_field(&n, 240))
        .filter(|n| !n.is_empty());

    let title_exe_owned = cfg
        .title_exe_path()
        .map(|p| p.to_string_lossy().into_owned());
    let redacted_log = sanitize_performance_log(raw_log, sanitize_ctx, title_exe_owned.as_deref());
    let (sliced_log, trimmed) = build_high_signal_log_slice(&redacted_log, PERF_LOG_MAX_BYTES);

    let payload = PerformanceLogReportPayload {
        install_id,
        launcher_version: sanitize_telemetry_field(app_version, 24),
        minivi_version: if minivi_version.is_empty() {
            "none".to_owned()
        } else {
            minivi_version
        },
        gpu: if gpu.is_empty() {
            "Unknown GPU".to_owned()
        } else {
            gpu
        },
        vram_gb,
        cpu: if cpu.is_empty() {
            "Unknown CPU".to_owned()
        } else {
            cpu
        },
        ram_gb,
        res: if res.is_empty() {
            "1440p".to_owned()
        } else {
            res
        },
        rt_mode: if rt_mode.is_empty() {
            "off".to_owned()
        } else {
            rt_mode
        },
        preset: if preset.is_empty() {
            "custom".to_owned()
        } else {
            preset
        },
        duration_secs: candidate.duration_secs,
        avg_fps: round_opt_f64(candidate.avg_fps),
        exit_status: if exit_status.is_empty() {
            "clean".to_owned()
        } else {
            exit_status
        },
        crash_kind,
        crash_sig,
        note: clean_note,
        log_text: sliced_log,
    };

    (payload, trimmed)
}

/// Assembles the richest available diagnostic log text for `/report-log` uploads, ensuring
/// quick early crashes (where `minivi-play-*.log` may be missing, empty, or tiny) still carry
/// launcher stdout/stderr lines, `crashes.log` entries, and crash metadata.
pub fn assemble_perf_log_source(
    file_log: Option<&str>,
    session_lines: &[&str],
    crashes_log: Option<&str>,
    candidate: Option<&PerfLogPromptCandidate>,
) -> Option<String> {
    let file_text = file_log.map(str::trim).filter(|s| !s.is_empty());
    let session_joined: String = session_lines
        .iter()
        .map(|s| s.trim_end())
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let session_text = (!session_joined.trim().is_empty()).then_some(session_joined.as_str());
    let crash_text = crashes_log.map(str::trim).filter(|s| !s.is_empty());

    // Cap appended `crashes.log` tail to 8 KB so it never crowds out the play log.
    let crash_tail = crash_text.map(|ct| {
        const MAX_CRASH_BYTES: usize = 8 * 1024;
        if ct.len() <= MAX_CRASH_BYTES {
            ct
        } else {
            let mut start = ct.len() - MAX_CRASH_BYTES;
            while start < ct.len() && !ct.is_char_boundary(start) {
                start += 1;
            }
            &ct[start..]
        }
    });

    // Normal case: we have a substantial play log file (>= 64 chars).
    if let Some(ft) = file_text {
        if ft.chars().count() >= 64 {
            if let Some(ct) = crash_tail {
                let is_crash_candidate = candidate
                    .map(|c| matches!(c.exit_status.as_str(), "crash" | "device_removed"))
                    .unwrap_or(false);
                if is_crash_candidate && !ft.contains(ct) {
                    return Some(format!("{ft}\n--- [crashes.log] ---\n{ct}"));
                }
            }
            return Some(ft.to_owned());
        }
    }

    // Quick early crash / short-log fallback: combine whatever sources exist so we never lose
    // early stderr, launcher exit diagnostics, or `crashes.log` entries.
    let mut sections: Vec<String> = Vec::new();
    if let Some(c) = candidate {
        let mut summary = format!(
            "[launcher] session summary: version={} res={} rt={} preset={} duration={}s exit={}",
            c.minivi_version, c.res, c.rt_mode, c.preset, c.duration_secs, c.exit_status
        );
        if let Some(ref k) = c.crash_kind {
            summary.push_str(&format!(" crash_kind={k}"));
        }
        if let Some(ref s) = c.crash_sig {
            summary.push_str(&format!(" crash_sig={s}"));
        }
        sections.push(summary);
    }
    if let Some(ft) = file_text {
        sections.push(ft.to_owned());
    }
    if let Some(st) = session_text {
        if sections.is_empty() {
            sections.push(st.to_owned());
        } else {
            sections.push(format!("--- [launcher session output] ---\n{st}"));
        }
    }
    if let Some(ct) = crash_tail {
        sections.push(format!("--- [crashes.log] ---\n{ct}"));
    }

    if sections.is_empty() {
        None
    } else {
        Some(sections.join("\n"))
    }
}

/// Formats a non-2xx HTTP response from `/report-log` into a clear user-facing error message.
pub fn format_perf_log_http_error(status_code: u16, err_body: &str) -> String {
    let parsed_code = serde_json::from_str::<serde_json::Value>(err_body)
        .ok()
        .and_then(|v| {
            v.get("error")
                .or_else(|| v.get("message"))
                .and_then(|e| e.as_str())
                .map(str::to_owned)
        });
    let detail = parsed_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| err_body.trim());

    match (status_code, detail) {
        (429, _) | (_, "rate_limited") => {
            format!("Daily log share limit reached (HTTP {status_code}). Please try again tomorrow.")
        }
        (_, "empty_or_too_short_log") => format!(
            "Diagnostic log is too short to share (HTTP {status_code} — needs at least {PERF_LOG_MIN_CHARS} characters)."
        ),
        (413, _) | (_, "log_too_large") | (_, "payload_too_large") => {
            format!("Log exceeded server size limit (HTTP {status_code}).")
        }
        _ if detail.is_empty() => {
            format!("Log upload failed (HTTP {status_code}): server returned an error.")
        }
        _ => {
            let brief: String = detail.chars().take(180).collect();
            format!("Log upload failed (HTTP {status_code}): {brief}")
        }
    }
}

/// Uploads the redacted performance diagnostic log to `POST {telemetry_base}/report-log`
/// with zero auth header needed.
pub async fn upload_performance_log_report(
    cfg: &LauncherConfig,
    payload: &PerformanceLogReportPayload,
    trimmed: bool,
    log_key: String,
) -> anyhow::Result<SharePerfLogResult> {
    let url = resolve_report_log_url(cfg).ok_or_else(|| {
        anyhow::anyhow!("Telemetry endpoint URL is not configured (must start with https://).")
    })?;
    let trimmed_chars = payload.log_text.trim().chars().count();
    if trimmed_chars < PERF_LOG_MIN_CHARS {
        anyhow::bail!(
            "Not enough diagnostic log data yet (got {trimmed_chars} chars, need at least {PERF_LOG_MIN_CHARS}). Run MiniVI or pick a saved log file first."
        );
    }
    let total_chars = payload.log_text.chars().count();
    if total_chars > PERF_LOG_MAX_CHARS {
        anyhow::bail!(
            "Diagnostic log exceeded the {PERF_LOG_MAX_CHARS}-character safety cap ({total_chars} chars)."
        );
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(PERF_LOG_UPLOAD_TIMEOUT_SECS))
        .user_agent(format!("MiniVI-Launcher/{}", payload.launcher_version))
        .build()?;

    let resp = client
        .post(&url)
        .json(payload)
        .send()
        .await
        .map_err(|e| {
            let detail = if e.is_timeout() {
                format!("timed out after {PERF_LOG_UPLOAD_TIMEOUT_SECS}s")
            } else if e.is_connect() {
                "connection failed (DNS/TLS/firewall or offline)".to_owned()
            } else {
                "network error".to_owned()
            };
            anyhow::anyhow!("Could not reach log server ({detail}): {e}")
        })?;
    let status = resp.status();
    let status_code = status.as_u16();
    let bytes_sent = payload.log_text.len();

    if !status.is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        anyhow::bail!("{}", format_perf_log_http_error(status_code, &err_body));
    }

    let kb = ((bytes_sent as f64) / 1024.0).max(1.0).round() as usize;
    let slice_note = if trimmed { " (smart-sliced)" } else { "" };
    Ok(SharePerfLogResult {
        ok: true,
        endpoint: url,
        status_code,
        bytes_sent,
        trimmed,
        log_key,
        already_uploaded: false,
        message: format!("Shared anonymized performance log ({kb} KB{slice_note}) — thank you!"),
    })
}

// ---------------------------------------------------------------------------
// Selected Tester Feedback API (strictly on-demand, zero background polling)
// ---------------------------------------------------------------------------

const TESTER_API_TIMEOUT_SECS: u64 = 10;

pub const VALID_TESTER_CATEGORIES: &[&str] = &[
    "crash",
    "visual",
    "perf",
    "latency",
    "input",
    "launcher",
    "suggestion",
];
pub const VALID_TESTER_SEVERITIES: &[&str] = &["blocker", "high", "medium", "low"];
pub const VALID_TESTER_REPROS: &[&str] = &["always", "sometimes", "once"];
pub const TESTER_TITLE_MIN_CHARS: usize = 3;
pub const TESTER_TITLE_MAX_CHARS: usize = 140;
pub const TESTER_DETAILS_MIN_CHARS: usize = 10;
pub const TESTER_QUICK_DETAILS_MIN_CHARS: usize = 4;
pub const TESTER_DETAILS_MAX_CHARS: usize = 4000;
pub const TESTER_LOCATION_MAX_CHARS: usize = 140;
pub const TESTER_MAX_IMAGES: usize = 3;
pub const TESTER_MAX_IMAGE_DECODED_BYTES: usize = 250 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TesterFeedbackImageInput {
    pub data_base64: String,
    pub content_type: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TesterFeedbackImageRef {
    pub id: u64,
    pub url: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TesterVerifyResult {
    pub ok: bool,
    pub tester_name: Option<String>,
    pub role: Option<String>,
    pub gpu_hint: Option<String>,
    pub report_count: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TesterFeedbackInput {
    pub category: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub repro: String,
    #[serde(default)]
    pub title: String,
    pub details: String,
    #[serde(default)]
    pub report_mode: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub attach_log: bool,
    /// Public author visibility: `false` (default) displays `"Verified Tester"` in the public feed;
    /// `true` shows the tester's name publicly. Dev always sees the tester name privately.
    #[serde(default)]
    pub show_name: bool,
    /// When `true`, persists `show_name` into `cfg.tester_show_name_default` for future reports.
    #[serde(default)]
    pub remember_show_name: bool,
    /// Optional explicit log attachment source: `"none" | "latest" | "lab_run" | "log_file"`.
    #[serde(default)]
    pub log_source_mode: Option<String>,
    /// Selected Lab Run ID when `log_source_mode == "lab_run"`.
    #[serde(default)]
    pub selected_lab_run_id: Option<String>,
    /// Selected `.log` file path when `log_source_mode == "log_file"`.
    #[serde(default)]
    pub selected_log_path: Option<String>,
    /// Optional compressed screenshot attachments (up to 3, each <= 250 KB decoded).
    #[serde(default)]
    pub images: Vec<TesterFeedbackImageInput>,
}

/// Metadata parsed from a specifically selected saved Lab Run or `.log` file so reporting an
/// earlier run attaches that run's exact version/res/RT/FPS/switches rather than current defaults.
#[derive(Debug, Clone, Default)]
pub struct SelectedRunMetadata {
    pub minivi_version: Option<String>,
    pub console: Option<String>,
    pub res: Option<String>,
    pub upscaler: Option<String>,
    pub rt_mode: Option<String>,
    pub fg_mode: Option<String>,
    pub preset: Option<String>,
    pub avg_fps: Option<f64>,
    pub duration_secs: Option<u64>,
    pub exit_status: Option<String>,
    pub crash_sig: Option<String>,
    pub switches: Option<String>,
}

/// Option displayed in the QA & Feedback composer's "Attached Run / Log" dropdown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackLogChoice {
    pub id: String,
    pub kind: String, // "latest" | "lab_run" | "log_file"
    pub lab_run_id: Option<String>,
    pub log_path: Option<String>,
    pub label: String,
    pub timestamp_epoch: u64,
    pub minivi_version: Option<String>,
    pub res: Option<String>,
    pub rt_mode: Option<String>,
    pub preset: Option<String>,
    pub avg_fps: Option<f64>,
    pub exit_status: String, // "clean" | "crash" | "device_removed"
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TesterFeedbackPayload {
    pub category: String,
    pub severity: String,
    pub repro: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub details: String,
    pub show_name: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launcher_version: Option<String>,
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
    pub avg_fps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crash_sig: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switches: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<TesterFeedbackImageInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TesterFeedbackSubmitResult {
    pub ok: bool,
    pub id: Option<u64>,
    pub report_log_id: Option<u64>,
    pub tester_name: Option<String>,
    pub status: Option<String>,
    pub error: Option<String>,
    pub log_attached: bool,
    pub log_trimmed: bool,
}

fn deserialize_string_or_number<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = serde_json::Value::deserialize(deserializer)?;
    match val {
        serde_json::Value::String(s) => Ok(s),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        serde_json::Value::Null => Ok(String::new()),
        other => Ok(other.to_string()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TesterReportSummary {
    pub id: u64,
    #[serde(default, deserialize_with = "deserialize_string_or_number")]
    pub received_at: String,
    #[serde(default)]
    pub show_name: bool,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub repro: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub details: String,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub admin_note: Option<String>,
    #[serde(default)]
    pub minivi_version: Option<String>,
    #[serde(default)]
    pub gpu: Option<String>,
    #[serde(default)]
    pub vram_gb: Option<u64>,
    #[serde(default)]
    pub res: Option<String>,
    #[serde(default)]
    pub rt_mode: Option<String>,
    #[serde(default)]
    pub report_log_id: Option<u64>,
    #[serde(default)]
    pub images: Vec<TesterFeedbackImageRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TesterMyReportsResult {
    pub ok: bool,
    pub tester_name: Option<String>,
    pub reports: Vec<TesterReportSummary>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicQaReportItem {
    pub id: u64,
    #[serde(default, deserialize_with = "deserialize_string_or_number")]
    pub received_at: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub is_anonymous: bool,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub repro: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub details: String,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub admin_note: Option<String>,
    #[serde(default)]
    pub minivi_version: Option<String>,
    #[serde(default)]
    pub gpu: Option<String>,
    #[serde(default)]
    pub vram_gb: Option<u64>,
    #[serde(default)]
    pub ram_gb: Option<u64>,
    #[serde(default)]
    pub res: Option<String>,
    #[serde(default)]
    pub rt_mode: Option<String>,
    #[serde(default)]
    pub fg_mode: Option<String>,
    #[serde(default)]
    pub avg_fps: Option<f64>,
    #[serde(default)]
    pub images: Vec<TesterFeedbackImageRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicQaFeedResult {
    pub ok: bool,
    pub reports: Vec<PublicQaReportItem>,
    pub error: Option<String>,
}

pub fn resolve_tester_endpoint_url(cfg: &LauncherConfig, path: &str) -> Option<String> {
    let base = resolve_telemetry_base_url(cfg)?;
    let suffix = path.trim_start_matches('/');
    Some(format!("{base}/{suffix}"))
}

/// Formats a user-facing error message from a Tester Worker HTTP status & JSON error code,
/// ensuring any tester key is never echoed back.
pub fn format_tester_api_error(status_code: u16, body: &str) -> String {
    let parsed_code = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.get("error")
                .or_else(|| v.get("message"))
                .and_then(|e| e.as_str())
                .map(str::to_owned)
        });
    let detail = parsed_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| body.trim());

    match (status_code, detail) {
        (_, "invalid_tester_key") | (401, _) => {
            "Invalid tester invite key. Check that you pasted the full mxs_t_... (or legacy mvi_t_...) key.".to_owned()
        }
        (_, "tester_key_revoked") | (403, _) => {
            "This tester invite key has been revoked. Contact the maintainer if you need a new key."
                .to_owned()
        }
        (_, "rate_limited") | (429, _) => {
            "Rate limit reached (HTTP 429). Please wait a few minutes before submitting again."
                .to_owned()
        }
        (_, "invalid_tester_name") => {
            "Display name must be 2–40 characters and cannot contain unsupported characters."
                .to_owned()
        }
        _ if detail.is_empty() => {
            format!("Tester API request failed (HTTP {status_code}).")
        }
        _ => {
            let safe = sanitize_telemetry_field(detail, 180);
            format!("Tester API error (HTTP {status_code}): {safe}")
        }
    }
}

pub const TESTER_NAME_MIN_CHARS: usize = 2;
pub const TESTER_NAME_MAX_CHARS: usize = 40;
pub const TESTER_APPLY_HANDLE_MIN_CHARS: usize = 2;
pub const TESTER_APPLY_HANDLE_MAX_CHARS: usize = 64;
pub const TESTER_APPLY_REASON_MIN_CHARS: usize = 10;
pub const TESTER_APPLY_REASON_MAX_CHARS: usize = 1500;

#[derive(Debug, Clone, Deserialize)]
pub struct TesterApplicationInput {
    pub contact_handle: String,
    pub desired_name: String,
    pub builds_tested: u32,
    pub tests_run: u32,
    pub portwatch_reports: u32,
    pub has_run_minivi: bool,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TesterApplicationPayload {
    pub contact_handle: String,
    pub desired_name: String,
    pub builds_tested: u32,
    pub tests_run: u32,
    pub portwatch_reports: u32,
    pub has_run_minivi: bool,
    pub reason: String,
    pub gpu: String,
    pub vram_gb: u64,
    pub ram_gb: u64,
    pub cpu: String,
    pub os: String,
    pub launcher_version: String,
    pub install_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TesterApplicationResult {
    pub ok: bool,
    pub id: Option<u64>,
    pub status: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TesterClaimResult {
    pub ok: bool,
    pub status: String,
    pub claimed: bool,
    pub key: Option<String>,
    pub tester_name: Option<String>,
    pub role: Option<String>,
    pub error: Option<String>,
}

pub fn parse_tester_claim_response(status_code: u16, body: &str) -> TesterClaimResult {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        let ok = (200..300).contains(&status_code)
            && v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false);
        let status = v
            .get("status")
            .and_then(|s| s.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(if ok { "pending" } else { "none" })
            .to_owned();
        let raw_claimed = v.get("claimed").and_then(|b| b.as_bool()).unwrap_or(false);
        let raw_key = v
            .get("key")
            .and_then(|s| s.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let tester_name = v
            .get("tester_name")
            .and_then(|s| s.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let role = v
            .get("role")
            .and_then(|s| s.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let is_approved_claim = ok && raw_claimed && status.eq_ignore_ascii_case("approved") && raw_key.is_some();
        if is_approved_claim {
            return TesterClaimResult {
                ok: true,
                status,
                claimed: true,
                key: raw_key,
                tester_name,
                role,
                error: None,
            };
        }

        if ok {
            return TesterClaimResult {
                ok: true,
                status,
                claimed: false,
                key: None,
                tester_name,
                role,
                error: None,
            };
        }
    }

    if status_code == 404 {
        return TesterClaimResult {
            ok: false,
            status: "none".to_owned(),
            claimed: false,
            key: None,
            tester_name: None,
            role: None,
            error: None,
        };
    }

    TesterClaimResult {
        ok: false,
        status: "error".to_owned(),
        claimed: false,
        key: None,
        tester_name: None,
        role: None,
        error: Some(format_tester_api_error(status_code, body)),
    }
}

/// Validates and builds the `POST /tester/apply` payload, automatically attaching non-sensitive
/// hardware specs (`gpu`, `vram_gb`, `ram_gb`, `cpu`, `os`), `launcher_version`, and `install_id`.
pub fn build_tester_application_payload(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    input: &TesterApplicationInput,
    sanitize_ctx: &SanitizeContext,
) -> Result<TesterApplicationPayload, String> {
    let contact_handle = sanitize_telemetry_field(input.contact_handle.trim(), 128);
    let handle_len = contact_handle.chars().count();
    if handle_len < TESTER_APPLY_HANDLE_MIN_CHARS {
        return Err(format!(
            "Contact username must be at least {TESTER_APPLY_HANDLE_MIN_CHARS} characters."
        ));
    }
    if handle_len > TESTER_APPLY_HANDLE_MAX_CHARS {
        return Err(format!(
            "Contact username must be {TESTER_APPLY_HANDLE_MAX_CHARS} characters or fewer."
        ));
    }

    let desired_name = sanitize_telemetry_field(input.desired_name.trim(), 128);
    let name_len = desired_name.chars().count();
    if name_len < TESTER_NAME_MIN_CHARS {
        return Err(format!(
            "Desired display name must be at least {TESTER_NAME_MIN_CHARS} characters."
        ));
    }
    if name_len > TESTER_NAME_MAX_CHARS {
        return Err(format!(
            "Desired display name must be {TESTER_NAME_MAX_CHARS} characters or fewer."
        ));
    }

    let reason = sanitize_text(input.reason.trim(), sanitize_ctx)
        .trim()
        .to_owned();
    let reason_len = reason.chars().count();
    if reason_len < TESTER_APPLY_REASON_MIN_CHARS {
        return Err(format!(
            "Please explain why you want to become a tester (at least {TESTER_APPLY_REASON_MIN_CHARS} characters)."
        ));
    }
    if reason_len > TESTER_APPLY_REASON_MAX_CHARS {
        return Err(format!(
            "Application reason must be {TESTER_APPLY_REASON_MAX_CHARS} characters or fewer."
        ));
    }

    let gpu = sanitize_telemetry_field(&hw.gpu.name, 96);
    let cpu = sanitize_telemetry_field(&hw.cpu_name, 96);
    let vram_gb = ((hw.gpu.vram_mb as f64) / 1024.0).round() as u64;
    let ram_gb = ((hw.system_ram_mb as f64) / 1024.0).round() as u64;
    let install_id = sanitize_telemetry_field(&cfg.telemetry_install_id, 64);

    Ok(TesterApplicationPayload {
        contact_handle,
        desired_name,
        builds_tested: input.builds_tested,
        tests_run: input.tests_run,
        portwatch_reports: input.portwatch_reports,
        has_run_minivi: input.has_run_minivi,
        reason,
        gpu: if gpu.is_empty() {
            "Unknown GPU".to_owned()
        } else {
            gpu
        },
        vram_gb,
        ram_gb,
        cpu: if cpu.is_empty() {
            "Unknown CPU".to_owned()
        } else {
            cpu
        },
        os: short_os_label(hw),
        launcher_version: sanitize_telemetry_field(app_version, 24),
        install_id,
    })
}

pub fn parse_tester_application_response(status_code: u16, body: &str) -> TesterApplicationResult {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        let ok = (200..300).contains(&status_code)
            && v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false);
        if ok {
            let id = v.get("id").and_then(|n| n.as_u64());
            let status = v
                .get("status")
                .and_then(|s| s.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| Some("pending".to_owned()));
            return TesterApplicationResult {
                ok: true,
                id,
                status,
                error: None,
            };
        }
    }

    let parsed_code = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.get("error")
                .or_else(|| v.get("message"))
                .and_then(|e| e.as_str())
                .map(str::to_owned)
        });
    let detail = parsed_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    let error = match (status_code, detail) {
        (_, "rate_limited") | (429, _) => {
            "Too many applications submitted recently (HTTP 429). Please wait before trying again."
                .to_owned()
        }
        (_, "already_applied") | (_, "duplicate_application") => {
            "An application from this launcher install or username is already pending review."
                .to_owned()
        }
        _ => format_tester_api_error(status_code, body),
    };

    TesterApplicationResult {
        ok: false,
        id: None,
        status: None,
        error: Some(error),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TesterProfileUpdateResult {
    pub ok: bool,
    pub tester_name: Option<String>,
    pub error: Option<String>,
}

/// Validates and trims a tester display name before calling `PATCH /tester/profile`.
pub fn validate_tester_display_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if len < TESTER_NAME_MIN_CHARS {
        return Err(format!(
            "Display name must be at least {TESTER_NAME_MIN_CHARS} characters."
        ));
    }
    if len > TESTER_NAME_MAX_CHARS {
        return Err(format!(
            "Display name must be {TESTER_NAME_MAX_CHARS} characters or fewer."
        ));
    }
    Ok(trimmed.to_owned())
}

pub fn parse_tester_profile_response(status_code: u16, body: &str) -> TesterProfileUpdateResult {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        let ok = (200..300).contains(&status_code)
            && v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false);
        if ok {
            let tester_name = v
                .get("tester_name")
                .and_then(|s| s.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            if tester_name.is_some() {
                return TesterProfileUpdateResult {
                    ok: true,
                    tester_name,
                    error: None,
                };
            }
            return TesterProfileUpdateResult {
                ok: false,
                tester_name: None,
                error: Some("Server returned an empty display name.".to_owned()),
            };
        }
    }
    TesterProfileUpdateResult {
        ok: false,
        tester_name: None,
        error: Some(format_tester_api_error(status_code, body)),
    }
}

pub fn parse_tester_verify_response(status_code: u16, body: &str) -> TesterVerifyResult {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        let ok = (200..300).contains(&status_code)
            && v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false);
        if ok {
            let tester_name = v
                .get("tester_name")
                .and_then(|s| s.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let role = v
                .get("role")
                .and_then(|s| s.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let gpu_hint = v
                .get("gpu_hint")
                .and_then(|s| s.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let report_count = v.get("report_count").and_then(|n| n.as_u64());
            return TesterVerifyResult {
                ok: true,
                tester_name,
                role,
                gpu_hint,
                report_count,
                error: None,
            };
        }
    }
    TesterVerifyResult {
        ok: false,
        tester_name: None,
        role: None,
        gpu_hint: None,
        report_count: None,
        error: Some(format_tester_api_error(status_code, body)),
    }
}

pub fn parse_tester_feedback_response(
    status_code: u16,
    body: &str,
    log_attached: bool,
    log_trimmed: bool,
) -> TesterFeedbackSubmitResult {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        let ok = (200..300).contains(&status_code)
            && v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false);
        if ok {
            return TesterFeedbackSubmitResult {
                ok: true,
                id: v.get("id").and_then(|n| n.as_u64()),
                report_log_id: v.get("report_log_id").and_then(|n| n.as_u64()),
                tester_name: v
                    .get("tester_name")
                    .and_then(|s| s.as_str())
                    .map(str::to_owned),
                status: v.get("status").and_then(|s| s.as_str()).map(str::to_owned),
                error: None,
                log_attached,
                log_trimmed,
            };
        }
    }
    TesterFeedbackSubmitResult {
        ok: false,
        id: None,
        report_log_id: None,
        tester_name: None,
        status: None,
        error: Some(format_tester_api_error(status_code, body)),
        log_attached,
        log_trimmed,
    }
}

pub fn parse_tester_my_reports_response(status_code: u16, body: &str) -> TesterMyReportsResult {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        let ok = (200..300).contains(&status_code)
            && v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false);
        if ok {
            let tester_name = v
                .get("tester_name")
                .and_then(|s| s.as_str())
                .map(str::to_owned);
            let reports: Vec<TesterReportSummary> = v
                .get("reports")
                .and_then(|arr| serde_json::from_value(arr.clone()).ok())
                .unwrap_or_default();
            return TesterMyReportsResult {
                ok: true,
                tester_name,
                reports,
                error: None,
            };
        }
    }
    TesterMyReportsResult {
        ok: false,
        tester_name: None,
        reports: Vec::new(),
        error: Some(format_tester_api_error(status_code, body)),
    }
}

pub fn parse_public_qa_feed_response(status_code: u16, body: &str) -> PublicQaFeedResult {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        let ok = (200..300).contains(&status_code)
            && v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false);
        if ok {
            let reports: Vec<PublicQaReportItem> = v
                .get("reports")
                .and_then(|arr| serde_json::from_value(arr.clone()).ok())
                .unwrap_or_default();
            return PublicQaFeedResult {
                ok: true,
                reports,
                error: None,
            };
        }
    }
    PublicQaFeedResult {
        ok: false,
        reports: Vec::new(),
        error: Some(format_tester_api_error(status_code, body)),
    }
}

/// Extracts sanitized run metadata from a saved `LabRunRecord` when selected in the QA composer.
pub fn extract_lab_run_metadata(
    run: &LabRunRecord,
    sanitize_ctx: &SanitizeContext,
) -> SelectedRunMetadata {
    let s = &run.settings;
    let res = if s.console_profile == "series-s" {
        format!("{}p", s.series_s_res.trim())
    } else {
        match s.resolution.as_str() {
            "4k" => "4k".to_owned(),
            "1080to1440" => "1080to1440".to_owned(),
            _ => "1440p".to_owned(),
        }
    };
    let upscaler = match s.upscaler.as_str() {
        "dlss" => format!("dlss-{}", s.dlss_mode),
        "fsr" => "fsr-quality".to_owned(),
        _ => "off".to_owned(),
    };
    let fg_mode = match s.frame_gen.as_str() {
        "off" | "auto" | "2x" | "3x" | "4x" | "5x" | "6x" => s.frame_gen.clone(),
        _ => "off".to_owned(),
    };
    let duration_secs = run
        .attachments
        .presentmon_duration_secs
        .or(run.performance.session_duration_secs)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v.round() as u64)
        .or_else(|| run.ended_at.map(|e| e.saturating_sub(run.started_at)));
    let dred = run.stability.dred_count as u64;
    let dev_rem = run.stability.device_removed_count as u64;
    let fatal = run.stability.fatal_error_count as u64;
    let exit_status = classify_exit_status(run.stability.exit_code, false, dev_rem, dred);
    let crash_sig = if exit_status == "crash" || exit_status == "device_removed" || fatal > 0 {
        let log_txt = run
            .log_path
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok());
        let (_k, sig) = extract_crash_diagnostics(
            None,
            log_txt.as_deref(),
            None,
            run.stability.exit_code,
            dred,
            dev_rem,
        );
        sanitize_crash_sig(&sig)
    } else {
        None
    };

    let mut tmp_cfg = LauncherConfig::default();
    tmp_cfg.launch_settings = s.clone();
    let switches = format_tester_switches_summary(&tmp_cfg, sanitize_ctx);

    SelectedRunMetadata {
        minivi_version: Some(sanitize_telemetry_field(&run.minivi_version, 60))
            .filter(|v| !v.is_empty()),
        console: Some(if s.console_profile == "series-s" {
            "series-s".to_owned()
        } else {
            "series-x".to_owned()
        }),
        res: Some(res),
        upscaler: Some(upscaler),
        rt_mode: Some(classify_rt_mode(s).to_owned()),
        fg_mode: Some(fg_mode),
        preset: Some(sanitize_telemetry_field(&run.preset, 32)).filter(|v| !v.is_empty()),
        avg_fps: round_opt_f64(run.performance.avg_fps),
        duration_secs,
        exit_status: Some(exit_status),
        crash_sig,
        switches,
    }
}

/// Parses sanitized run metadata directly from an arbitrary `minivi-play-*.log` (or custom `.log`)
/// file so selecting an older log attaches that log's real MiniVI version, resolution, RT mode,
/// switches, FPS, duration, and crash signature rather than the current settings.
pub fn extract_selected_log_metadata(
    raw_log: &str,
    sanitize_ctx: &SanitizeContext,
) -> SelectedRunMetadata {
    let parsed = parse_run_log(raw_log);
    let switches_raw = parsed.header.switches.trim();
    let sw_upper = switches_raw.to_ascii_uppercase();

    let minivi_version = parsed
        .header
        .version
        .as_deref()
        .map(|v| sanitize_telemetry_field(v, 60))
        .filter(|v| !v.is_empty());
    let console = parsed.header.console.as_deref().and_then(|c| {
        let low = c.trim().to_ascii_lowercase();
        if low.contains("series-s") || low == "s" {
            Some("series-s".to_owned())
        } else if low.contains("series-x") || low == "x" {
            Some("series-x".to_owned())
        } else {
            None
        }
    });

    // Infer res / rt_mode / upscaler / fg_mode from log header switches when present
    let res = if sw_upper.contains("--RES 4K") || sw_upper.contains("RES=4K") {
        Some("4k".to_owned())
    } else if sw_upper.contains("1080TO1440") {
        Some("1080to1440".to_owned())
    } else if sw_upper.contains("--RES 1440") || sw_upper.contains("RES=1440") {
        Some("1440p".to_owned())
    } else if sw_upper.contains("1080P") || sw_upper.contains("--RES 1080") {
        Some("1080p".to_owned())
    } else {
        None
    };

    let rt_mode = if sw_upper.contains("HW_RT=1") {
        Some("hw".to_owned())
    } else if sw_upper.contains("BVH_BUILDER=1") || sw_upper.contains("RAYS=1") {
        Some("sw".to_owned())
    } else if !switches_raw.is_empty() {
        Some("off".to_owned())
    } else {
        None
    };

    let upscaler = if sw_upper.contains("--DLSS QUALITY") {
        Some("dlss-quality".to_owned())
    } else if sw_upper.contains("--DLSS BALANCED") {
        Some("dlss-balanced".to_owned())
    } else if sw_upper.contains("--DLSS PERFORMANCE") {
        Some("dlss-performance".to_owned())
    } else if sw_upper.contains("--DLSS DLAA") {
        Some("dlss-dlaa".to_owned())
    } else if sw_upper.contains("UPSCALER=6") {
        Some("fsr-quality".to_owned())
    } else if sw_upper.contains("--DLSS OFF") {
        Some("off".to_owned())
    } else {
        None
    };

    let dred = parsed.stability.dred_count as u64;
    let dev_rem = parsed.stability.device_removed_count as u64;
    let fatal = parsed.stability.fatal_error_count as u64;
    let exit_status = if dev_rem > 0 || dred > 0 {
        "device_removed".to_owned()
    } else if fatal > 0 {
        "crash".to_owned()
    } else {
        "clean".to_owned()
    };
    let crash_sig = if exit_status != "clean" {
        let (_k, sig) = extract_crash_diagnostics(None, Some(raw_log), None, None, dred, dev_rem);
        sanitize_crash_sig(&sig)
    } else {
        None
    };

    let duration_secs = parsed
        .performance
        .session_duration_secs
        .or(parsed.raw_log_duration_secs)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v.round() as u64);

    // Sanitize switches from the log header so zero local paths or keys leak
    let switches = if !switches_raw.is_empty() {
        let filtered: Vec<&str> = switches_raw
            .split_whitespace()
            .filter(|tok| {
                let up = tok.to_ascii_uppercase();
                !up.contains("CACHE_DIR=") && !up.contains("DATA_DIR=")
            })
            .collect();
        let joined = filtered.join(" ");
        let clean = sanitize_text(&joined, sanitize_ctx);
        let safe = sanitize_telemetry_field(&clean, 500);
        (!safe.is_empty()).then_some(safe)
    } else {
        None
    };

    SelectedRunMetadata {
        minivi_version,
        console,
        res,
        upscaler,
        rt_mode,
        fg_mode: None,
        preset: None,
        avg_fps: round_opt_f64(parsed.performance.avg_fps),
        duration_secs,
        exit_status: Some(exit_status),
        crash_sig,
        switches,
    }
}

/// Builds a compact, strictly path-free summary of active MiniVI launch flags and overrides
/// (excluding local game/cache/data paths and any secrets).
pub fn format_tester_switches_summary(
    cfg: &LauncherConfig,
    sanitize_ctx: &SanitizeContext,
) -> Option<String> {
    let raw_args = build_play_args(Path::new("<GAME>"), &cfg.launch_settings);
    let mut parts: Vec<String> = Vec::new();
    for arg in raw_args.into_iter().skip(2) {
        if arg == "--set" {
            parts.push(arg);
            continue;
        }
        // Skip any `--set` key/value pair that carries a local filesystem path
        let upper = arg.to_ascii_uppercase();
        if upper.contains("CACHE_DIR=") || upper.contains("DATA_DIR=") {
            if parts.last().map(String::as_str) == Some("--set") {
                parts.pop();
            }
            continue;
        }
        parts.push(arg);
    }
    if parts.is_empty() {
        return None;
    }
    let joined = parts.join(" ");
    let clean = sanitize_text(&joined, sanitize_ctx);
    let safe = sanitize_telemetry_field(&clean, 500);
    if safe.is_empty() {
        None
    } else {
        Some(safe)
    }
}

/// Validates and builds the privacy-sanitized JSON payload for `POST {base}/tester/feedback`.
/// When `selected_meta` is provided (from a chosen saved Lab Run or custom `.log` file), its
/// metadata overrides current settings/latest-run defaults so earlier runs are reported accurately.
/// Returns `(payload, log_attached, log_trimmed)`.
/// Resolves a relative image path such as `/tester/feedback/image/12` against the active
/// telemetry base URL (e.g. `https://api.minixs.dev`), leaving already-absolute `https://` URLs
/// untouched.
pub fn resolve_feedback_image_url(base_url: Option<&str>, raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("https://")
        || trimmed.starts_with("http://")
    {
        return trimmed.to_owned();
    }
    if let Some(base) = base_url.map(|b| b.trim().trim_end_matches('/')).filter(|b| !b.is_empty()) {
        if trimmed.starts_with('/') {
            format!("{base}{trimmed}")
        } else {
            format!("{base}/{trimmed}")
        }
    } else {
        trimmed.to_owned()
    }
}

fn validate_feedback_images(
    raw_images: &[TesterFeedbackImageInput],
) -> Result<Vec<TesterFeedbackImageInput>, String> {
    if raw_images.len() > TESTER_MAX_IMAGES {
        return Err(format!(
            "At most {TESTER_MAX_IMAGES} screenshots can be attached per report."
        ));
    }
    let mut out = Vec::with_capacity(raw_images.len());
    for (idx, img) in raw_images.iter().enumerate() {
        let num = idx + 1;
        let ct = img.content_type.trim().to_ascii_lowercase();
        if !matches!(ct.as_str(), "image/webp" | "image/jpeg" | "image/png") {
            return Err(format!(
                "Screenshot #{num} has unsupported format '{ct}' (expected WebP, JPEG, or PNG)."
            ));
        }
        if img.width == 0 || img.height == 0 || img.width > 4096 || img.height > 4096 {
            return Err(format!(
                "Screenshot #{num} has invalid dimensions ({}x{}).",
                img.width, img.height
            ));
        }
        let b64 = img
            .data_base64
            .trim()
            .split_once("base64,")
            .map(|(_, rest)| rest.trim())
            .unwrap_or_else(|| img.data_base64.trim());
        if b64.is_empty() {
            return Err(format!("Screenshot #{num} is empty."));
        }
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|_| format!("Screenshot #{num} contains invalid base64 image data."))?;
        if decoded.is_empty() {
            return Err(format!("Screenshot #{num} is empty."));
        }
        if decoded.len() > TESTER_MAX_IMAGE_DECODED_BYTES {
            let kb = (decoded.len() + 1023) / 1024;
            return Err(format!(
                "Screenshot #{num} is too large ({kb} KB; maximum is 250 KB)."
            ));
        }
        out.push(TesterFeedbackImageInput {
            data_base64: b64.to_owned(),
            content_type: ct,
            width: img.width,
            height: img.height,
        });
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub fn build_tester_feedback_payload_with_selected(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    input: &TesterFeedbackInput,
    candidate: Option<&PerfLogPromptCandidate>,
    selected_meta: Option<&SelectedRunMetadata>,
    raw_log: Option<&str>,
    sanitize_ctx: &SanitizeContext,
) -> Result<(TesterFeedbackPayload, bool, bool), String> {
    let report_mode = match input
        .report_mode
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("quick") => Some("quick".to_owned()),
        Some("detailed") => Some("detailed".to_owned()),
        _ => None,
    };
    let is_quick = report_mode.as_deref() == Some("quick");

    let category = input.category.trim().to_ascii_lowercase();
    if !VALID_TESTER_CATEGORIES.contains(&category.as_str()) {
        return Err(format!("Invalid feedback category '{category}'."));
    }
    let raw_severity = input.severity.trim().to_ascii_lowercase();
    let severity = if raw_severity.is_empty() && is_quick {
        "medium".to_owned()
    } else {
        raw_severity
    };
    if !VALID_TESTER_SEVERITIES.contains(&severity.as_str()) {
        return Err(format!("Invalid feedback severity '{severity}'."));
    }
    let raw_repro = input.repro.trim().to_ascii_lowercase();
    let repro = if raw_repro.is_empty() && is_quick {
        "sometimes".to_owned()
    } else {
        raw_repro
    };
    if !VALID_TESTER_REPROS.contains(&repro.as_str()) {
        return Err(format!("Invalid repro frequency '{repro}'."));
    }

    let title_clean_raw = sanitize_text(input.title.trim(), sanitize_ctx)
        .trim()
        .to_owned();
    let title_len = title_clean_raw.chars().count();
    let title = if is_quick && title_clean_raw.is_empty() {
        None
    } else {
        if !is_quick && title_len < TESTER_TITLE_MIN_CHARS {
            return Err(format!(
                "Title must be at least {TESTER_TITLE_MIN_CHARS} characters."
            ));
        }
        if title_len > TESTER_TITLE_MAX_CHARS {
            return Err(format!(
                "Title must be {TESTER_TITLE_MAX_CHARS} characters or fewer."
            ));
        }
        Some(title_clean_raw)
    };

    let details_clean = sanitize_text(input.details.trim(), sanitize_ctx)
        .trim()
        .to_owned();
    let details_len = details_clean.chars().count();
    let min_details = if is_quick {
        TESTER_QUICK_DETAILS_MIN_CHARS
    } else {
        TESTER_DETAILS_MIN_CHARS
    };
    if details_len < min_details {
        return Err(format!(
            "Details must be at least {min_details} characters."
        ));
    }
    if details_len > TESTER_DETAILS_MAX_CHARS {
        return Err(format!(
            "Details must be {TESTER_DETAILS_MAX_CHARS} characters or fewer."
        ));
    }

    let images = validate_feedback_images(&input.images)?;

    let location_clean = input
        .location
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            sanitize_text(s, sanitize_ctx)
                .trim()
                .chars()
                .take(TESTER_LOCATION_MAX_CHARS)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty());

    let install_id = is_valid_uuid_v4(&cfg.telemetry_install_id)
        .then(|| cfg.telemetry_install_id.clone());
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
    let default_console = if s.console_profile == "series-s" {
        "series-s"
    } else {
        "series-x"
    };
    let default_fg_mode = match s.frame_gen.as_str() {
        "off" | "auto" | "2x" | "3x" | "4x" | "5x" | "6x" => s.frame_gen.as_str(),
        _ => "off",
    };

    let minivi_version = selected_meta
        .and_then(|m| m.minivi_version.clone())
        .or_else(|| {
            candidate
                .map(|c| sanitize_telemetry_field(&c.minivi_version, 60))
                .filter(|v| !v.is_empty() && v != "none")
        })
        .unwrap_or_else(|| sanitize_minivi_version(cfg));
    let console = selected_meta
        .and_then(|m| m.console.clone())
        .unwrap_or_else(|| default_console.to_owned());
    let res = selected_meta
        .and_then(|m| m.res.clone())
        .or_else(|| {
            candidate
                .map(|c| sanitize_telemetry_field(&c.res, 24))
                .filter(|v| !v.is_empty())
        })
        .unwrap_or_else(|| format_res_slug(cfg));
    let upscaler = selected_meta
        .and_then(|m| m.upscaler.clone())
        .unwrap_or_else(|| format_upscaler_slug(cfg));
    let rt_mode = selected_meta
        .and_then(|m| m.rt_mode.clone())
        .or_else(|| {
            candidate
                .map(|c| sanitize_telemetry_field(&c.rt_mode, 16))
                .filter(|v| !v.is_empty())
        })
        .unwrap_or_else(|| classify_rt_mode(s).to_owned());
    let fg_mode = selected_meta
        .and_then(|m| m.fg_mode.clone())
        .unwrap_or_else(|| default_fg_mode.to_owned());
    let preset = selected_meta
        .and_then(|m| m.preset.clone())
        .or_else(|| {
            candidate
                .map(|c| sanitize_telemetry_field(&c.preset, 32))
                .filter(|v| !v.is_empty())
        })
        .unwrap_or_else(|| classify_preset_slug(&cfg.active_profile_id, s).to_owned());

    let avg_fps = selected_meta
        .and_then(|m| round_opt_f64(m.avg_fps))
        .or_else(|| candidate.and_then(|c| round_opt_f64(c.avg_fps)));
    let duration_secs = selected_meta
        .and_then(|m| m.duration_secs)
        .or_else(|| candidate.map(|c| c.duration_secs));
    let exit_status = selected_meta
        .and_then(|m| m.exit_status.clone())
        .or_else(|| {
            candidate
                .map(|c| sanitize_telemetry_field(&c.exit_status, 32))
                .filter(|v| !v.is_empty())
        });
    let crash_sig = selected_meta
        .and_then(|m| m.crash_sig.clone())
        .or_else(|| {
            candidate
                .and_then(|c| c.crash_sig.as_deref())
                .and_then(sanitize_crash_sig)
        });
    let switches = selected_meta
        .and_then(|m| m.switches.clone())
        .or_else(|| format_tester_switches_summary(cfg, sanitize_ctx));

    let want_log = match input.log_source_mode.as_deref() {
        Some("none") => false,
        Some("latest") | Some("lab_run") | Some("log_file") => true,
        _ => input.attach_log,
    };

    let mut log_attached = false;
    let mut log_trimmed = false;
    let log_text = if want_log {
        if let Some(raw) = raw_log.map(str::trim).filter(|r| !r.is_empty()) {
            let title_exe_owned = cfg
                .title_exe_path()
                .map(|p| p.to_string_lossy().into_owned());
            let redacted = sanitize_performance_log(raw, sanitize_ctx, title_exe_owned.as_deref());
            let (sliced, trimmed) = build_high_signal_log_slice(&redacted, PERF_LOG_MAX_BYTES);
            if sliced.trim().chars().count() >= PERF_LOG_MIN_CHARS
                && sliced.chars().count() <= PERF_LOG_MAX_CHARS
            {
                log_attached = true;
                log_trimmed = trimmed;
                Some(sliced)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    let payload = TesterFeedbackPayload {
        category,
        severity,
        repro,
        report_mode,
        title,
        details: details_clean,
        show_name: input.show_name,
        location: location_clean,
        install_id,
        launcher_version: Some(sanitize_telemetry_field(app_version, 24)),
        minivi_version: Some(minivi_version),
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
        console: Some(console),
        res: Some(res),
        upscaler: Some(upscaler),
        rt_mode: Some(rt_mode),
        fg_mode: Some(fg_mode),
        preset: Some(preset),
        avg_fps,
        duration_secs,
        exit_status,
        crash_sig,
        switches,
        log_text,
        images,
    };

    Ok((payload, log_attached, log_trimmed))
}

#[allow(dead_code, clippy::too_many_arguments)]
pub fn build_tester_feedback_payload(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    input: &TesterFeedbackInput,
    candidate: Option<&PerfLogPromptCandidate>,
    raw_log: Option<&str>,
    sanitize_ctx: &SanitizeContext,
) -> Result<(TesterFeedbackPayload, bool, bool), String> {
    build_tester_feedback_payload_with_selected(
        cfg,
        hw,
        app_version,
        input,
        candidate,
        None,
        raw_log,
        sanitize_ctx,
    )
}

/// Calls `POST {base}/tester/verify` with header `X-Tester-Key` and detected hardware hint JSON
/// (`{ gpu, vram_gb, ram_gb }`, 10s timeout, strictly on-demand).
pub async fn verify_tester_key_remote(
    cfg: &LauncherConfig,
    hw: &HardwareInfo,
    app_version: &str,
    tester_key: &str,
) -> anyhow::Result<TesterVerifyResult> {
    let key = tester_key.trim();
    if key.is_empty() {
        return Ok(TesterVerifyResult {
            ok: false,
            tester_name: None,
            role: None,
            gpu_hint: None,
            report_count: None,
            error: Some("Enter a tester invite key (mxs_t_... or mvi_t_...).".to_owned()),
        });
    }
    let url = resolve_tester_endpoint_url(cfg, "tester/verify").ok_or_else(|| {
        anyhow::anyhow!("Telemetry endpoint URL is not configured (must start with https://).")
    })?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(TESTER_API_TIMEOUT_SECS))
        .user_agent(format!("MiniVI-Launcher/{app_version}"))
        .build()?;

    let gpu = sanitize_telemetry_field(&hw.gpu.name, 80);
    let vram_gb = ((hw.gpu.vram_mb as f64) / 1024.0).round() as u64;
    let ram_gb = ((hw.system_ram_mb as f64) / 1024.0).round() as u64;
    let hw_body = serde_json::json!({
        "gpu": if gpu.is_empty() { "Unknown GPU".to_owned() } else { gpu },
        "vram_gb": vram_gb,
        "ram_gb": ram_gb,
    });

    let resp = client
        .post(&url)
        .header("X-Tester-Key", key)
        .json(&hw_body)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Could not reach tester verification server: {e}"))?;
    let status_code = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    Ok(parse_tester_verify_response(status_code, &body))
}

/// Calls `GET {base}/tester/public-feed` with NO auth header (edge-cached 120s on Cloudflare,
/// strictly on-demand when opening the QA & Feedback tab or clicking Refresh).
pub async fn fetch_public_qa_feed_remote(
    cfg: &LauncherConfig,
    app_version: &str,
) -> anyhow::Result<PublicQaFeedResult> {
    let url = resolve_tester_endpoint_url(cfg, "tester/public-feed").ok_or_else(|| {
        anyhow::anyhow!("Telemetry endpoint URL is not configured (must start with https://).")
    })?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(TESTER_API_TIMEOUT_SECS))
        .user_agent(format!("MiniVI-Launcher/{app_version}"))
        .build()?;

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Could not reach QA public feed server: {e}"))?;
    let status_code = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    let base_url = resolve_telemetry_base_url(cfg);
    let mut parsed = parse_public_qa_feed_response(status_code, &body);
    for r in &mut parsed.reports {
        for img in &mut r.images {
            img.url = resolve_feedback_image_url(base_url.as_deref(), &img.url);
        }
    }
    Ok(parsed)
}

/// Calls `POST {base}/tester/feedback` with header `X-Tester-Key` (10s timeout, or 25s when
/// uploading compressed screenshot attachments; strictly on-demand).
pub async fn submit_tester_feedback_remote(
    cfg: &LauncherConfig,
    app_version: &str,
    tester_key: &str,
    payload: &TesterFeedbackPayload,
    log_attached: bool,
    log_trimmed: bool,
) -> anyhow::Result<TesterFeedbackSubmitResult> {
    let key = tester_key.trim();
    if key.is_empty() {
        anyhow::bail!("No verified tester invite key is saved.");
    }
    let url = resolve_tester_endpoint_url(cfg, "tester/feedback").ok_or_else(|| {
        anyhow::anyhow!("Telemetry endpoint URL is not configured (must start with https://).")
    })?;
    let timeout_secs = if payload.images.is_empty() {
        TESTER_API_TIMEOUT_SECS
    } else {
        25
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(format!("MiniVI-Launcher/{app_version}"))
        .build()?;

    let resp = client
        .post(&url)
        .header("X-Tester-Key", key)
        .json(payload)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Could not reach tester feedback server: {e}"))?;
    let status_code = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    Ok(parse_tester_feedback_response(
        status_code,
        &body,
        log_attached,
        log_trimmed,
    ))
}

/// Calls `POST {base}/tester/apply` with the validated tester application payload (10s timeout,
/// strictly on-demand, no auth header required).
pub async fn submit_tester_application_remote(
    cfg: &LauncherConfig,
    app_version: &str,
    payload: &TesterApplicationPayload,
) -> anyhow::Result<TesterApplicationResult> {
    let url = resolve_tester_endpoint_url(cfg, "tester/apply").ok_or_else(|| {
        anyhow::anyhow!("Telemetry endpoint URL is not configured (must start with https://).")
    })?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(TESTER_API_TIMEOUT_SECS))
        .user_agent(format!("MiniVI-Launcher/{app_version}"))
        .build()?;

    let resp = client
        .post(&url)
        .json(payload)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Could not reach tester application server: {e}"))?;
    let status_code = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    Ok(parse_tester_application_response(status_code, &body))
}

/// Calls `POST {base}/tester/claim` with `{ "install_id": "<uuid>" }` to check whether a
/// previously submitted tester application has been approved and claim the issued invite key
/// automatically without requiring a manual DM (10s timeout, strictly on-demand).
pub async fn claim_tester_key_remote(
    cfg: &LauncherConfig,
    app_version: &str,
) -> anyhow::Result<TesterClaimResult> {
    let install_id = sanitize_telemetry_field(&cfg.telemetry_install_id, 64);
    if install_id.is_empty() {
        return Ok(TesterClaimResult {
            ok: false,
            status: "none".to_owned(),
            claimed: false,
            key: None,
            tester_name: None,
            role: None,
            error: None,
        });
    }
    let url = resolve_tester_endpoint_url(cfg, "tester/claim").ok_or_else(|| {
        anyhow::anyhow!("Telemetry endpoint URL is not configured (must start with https://).")
    })?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(TESTER_API_TIMEOUT_SECS))
        .user_agent(format!("MiniVI-Launcher/{app_version}"))
        .build()?;

    let resp = client
        .post(&url)
        .json(&serde_json::json!({ "install_id": install_id }))
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Could not reach tester claim server: {e}"))?;
    let status_code = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    Ok(parse_tester_claim_response(status_code, &body))
}

/// Calls `PATCH {base}/tester/profile` with header `X-Tester-Key` and `{ "tester_name": ... }`
/// (10s timeout, strictly on-demand).
pub async fn update_tester_name_remote(
    cfg: &LauncherConfig,
    app_version: &str,
    tester_key: &str,
    new_name: &str,
) -> anyhow::Result<TesterProfileUpdateResult> {
    let key = tester_key.trim();
    if key.is_empty() {
        anyhow::bail!("No verified tester invite key is saved.");
    }
    let clean_name = validate_tester_display_name(new_name).map_err(|msg| anyhow::anyhow!(msg))?;
    let url = resolve_tester_endpoint_url(cfg, "tester/profile").ok_or_else(|| {
        anyhow::anyhow!("Telemetry endpoint URL is not configured (must start with https://).")
    })?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(TESTER_API_TIMEOUT_SECS))
        .user_agent(format!("MiniVI-Launcher/{app_version}"))
        .build()?;

    let resp = client
        .patch(&url)
        .header("X-Tester-Key", key)
        .json(&serde_json::json!({ "tester_name": clean_name }))
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Could not reach tester profile server: {e}"))?;
    let status_code = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    Ok(parse_tester_profile_response(status_code, &body))
}

/// Calls `GET {base}/tester/my-reports` with header `X-Tester-Key` (10s timeout, strictly on-demand).
pub async fn fetch_my_tester_reports_remote(
    cfg: &LauncherConfig,
    app_version: &str,
    tester_key: &str,
) -> anyhow::Result<TesterMyReportsResult> {
    let key = tester_key.trim();
    if key.is_empty() {
        anyhow::bail!("No verified tester invite key is saved.");
    }
    let url = resolve_tester_endpoint_url(cfg, "tester/my-reports").ok_or_else(|| {
        anyhow::anyhow!("Telemetry endpoint URL is not configured (must start with https://).")
    })?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(TESTER_API_TIMEOUT_SECS))
        .user_agent(format!("MiniVI-Launcher/{app_version}"))
        .build()?;

    let resp = client
        .get(&url)
        .header("X-Tester-Key", key)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Could not reach tester reports server: {e}"))?;
    let status_code = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    let base_url = resolve_telemetry_base_url(cfg);
    let mut parsed = parse_tester_my_reports_response(status_code, &body);
    for r in &mut parsed.reports {
        for img in &mut r.images {
            img.url = resolve_feedback_image_url(base_url.as_deref(), &img.url);
        }
    }
    Ok(parsed)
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
            ray_tracing_mode: "hw".to_owned(),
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
        cfg.launch_settings.ray_tracing_mode = "off".to_owned();
        let p_norm = build_full_telemetry_payload(
            &cfg,
            &hw,
            "0.1.24",
            TelemetryEventKind::GameLaunch,
        );
        assert_eq!(p_norm.preset.as_deref(), Some("portwatch-normal"));
        assert_eq!(p_norm.rt_mode.as_deref(), Some("off"));

        // Default endpoint resolution, legacy workers.dev auto-fallback, & Settings override
        assert_eq!(
            resolve_telemetry_endpoint(&cfg).as_deref(),
            Some("https://api.minixs.dev")
        );
        cfg.telemetry_endpoint_url = Some(
            "https://minivi-launcher-telemetry.androtim2006-cloudflare.workers.dev/ping".to_owned(),
        );
        assert_eq!(
            resolve_telemetry_endpoint(&cfg).as_deref(),
            Some("https://api.minixs.dev")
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
            p1_low_fps: Some(50.42),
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
            crash_kind: Some("device_hung".to_owned()),
            crash_sig: Some("0x887a0006".to_owned()),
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

        assert!(!json.contains("\"crash_kind\""));
        assert!(!json.contains("\"crash_sig\""));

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

    #[test]
    fn extracts_all_crash_buckets_and_strips_all_local_paths() {
        // 1. device_hung
        let (k, s) = extract_crash_diagnostics(
            None,
            Some("ERROR Present failed: DXGI_ERROR_DEVICE_HUNG (0x887A0006)"),
            None,
            Some(1),
            0,
            0,
        );
        assert_eq!((k.as_str(), s.as_str()), ("device_hung", "0x887a0006"));

        // 2. device_removed
        let (k, s) = extract_crash_diagnostics(
            None,
            Some("ERROR DXGI_ERROR_DEVICE_REMOVED 0x887A0005"),
            None,
            Some(1),
            0,
            1,
        );
        assert_eq!((k.as_str(), s.as_str()), ("device_removed", "0x887a0005"));

        // 3. dred
        let (k, s) = extract_crash_diagnostics(
            None,
            Some("ERROR DRED auto-breadcrumb last completed op=DRAW_INSTANCED"),
            None,
            Some(1),
            1,
            0,
        );
        assert_eq!((k.as_str(), s.as_str()), ("dred", "dred:draw_instanced"));

        // 4. oom (E_OUTOFMEMORY & commit exhaustion)
        let (k, s) = extract_crash_diagnostics(
            None,
            Some("ERROR CreateCommittedResource failed: E_OUTOFMEMORY (0x8007000E)"),
            None,
            Some(1),
            0,
            0,
        );
        assert_eq!((k.as_str(), s.as_str()), ("oom", "e_outofmemory"));

        let (k, s) = extract_crash_diagnostics(
            None,
            Some("WARN memory commit_left_mb=0 out of memory"),
            None,
            Some(1),
            0,
            0,
        );
        assert_eq!((k.as_str(), s.as_str()), ("oom", "oom_commit"));

        // 5. access_violation: strips random victory-image-<hash>.dll + user path to title offset
        let (k, s) = extract_crash_diagnostics(
            Some(r"EXCEPTION_ACCESS_VIOLATION 0xC0000005 in C:\Users\SecretName\AppData\Local\Temp\victory-image-9a8b7c6d.dll+0x4e9b4b2"),
            None,
            None,
            Some(-1073741819),
            0,
            0,
        );
        assert_eq!(k, "access_violation");
        assert_eq!(s, "0xc0000005@+0x4e9b4b2");
        assert!(!s.contains("SecretName") && !s.contains('\\') && !s.contains("C:"));

        // 5b. access_violation: keeps driver DLL basename only (strips DriverStore path)
        let (k, s) = extract_crash_diagnostics(
            Some(r"Unhandled exception 0xC0000005 at C:\Windows\System32\DriverStore\FileRepository\u040\amdxc64.dll+0x861b9f"),
            None,
            None,
            Some(-1073741819),
            0,
            0,
        );
        assert_eq!((k.as_str(), s.as_str()), ("access_violation", "amdxc64.dll+0x861b9f"));

        // 6. dstorage_corrupt
        let (k, s) = extract_crash_diagnostics(
            None,
            Some("ERROR DirectStorage decompression failed with 0x8007000D"),
            None,
            Some(1),
            0,
            0,
        );
        assert_eq!((k.as_str(), s.as_str()), ("dstorage_corrupt", "dstorage:0x8007000d"));

        // 7. pso_fail
        let (k, s) = extract_crash_diagnostics(
            None,
            Some("ERROR CreateGraphicsPipelineState failed for PSO 42"),
            None,
            Some(1),
            0,
            0,
        );
        assert_eq!((k.as_str(), s.as_str()), ("pso_fail", "pso_fail:graphics"));

        // 8. panic (strips Windows/Unix path down to file.rs:line)
        let (k, s) = extract_crash_diagnostics(
            None,
            None,
            Some(r"thread 'main' panicked at C:\Users\PrivateDev\MiniVI\crates\victory-gpu\src\host\swap.rs:412:9: index out of bounds"),
            Some(101),
            0,
            0,
        );
        assert_eq!((k.as_str(), s.as_str()), ("panic", "panic:swap.rs:412"));
        assert!(!s.contains("PrivateDev") && !s.contains('\\'));

        // 9. unknown
        let (k, s) = extract_crash_diagnostics(None, Some("normal log line"), None, Some(42), 0, 0);
        assert_eq!((k.as_str(), s.as_str()), ("unknown", "exit_code:42"));

        // Verify crash_kind & crash_sig serialize on crash exit
        let hw = sample_hw();
        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);
        cfg.telemetry_opt_in = Some(true);
        let crash_metrics = SessionExitMetrics {
            exit_status: Some("crash".to_owned()),
            crash_kind: Some("access_violation".to_owned()),
            crash_sig: Some("amdxc64.dll+0x861b9f".to_owned()),
            ..Default::default()
        };
        let p = build_authorized_game_exit_payload(&cfg, &hw, "0.1.30", &crash_metrics).unwrap();
        assert_eq!(p.crash_kind.as_deref(), Some("access_violation"));
        assert_eq!(p.crash_sig.as_deref(), Some("amdxc64.dll+0x861b9f"));
    }

    #[test]
    fn perf_log_report_payload_matches_schema_and_eligibility_rules() {
        assert!(!is_perf_log_prompt_eligible(299, "clean"));
        assert!(is_perf_log_prompt_eligible(300, "clean"));
        assert!(is_perf_log_prompt_eligible(15, "crash"));
        assert!(is_perf_log_prompt_eligible(42, "device_removed"));
        assert!(!is_perf_log_prompt_eligible(120, "killed"));

        let hw = sample_hw();
        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);
        cfg.telemetry_endpoint_url = Some("https://example.workers.dev/ping".to_owned());
        assert_eq!(
            resolve_report_log_url(&cfg).as_deref(),
            Some("https://example.workers.dev/report-log")
        );

        let candidate = PerfLogPromptCandidate {
            duration_secs: 611,
            avg_fps: Some(8.994),
            exit_status: "clean".to_owned(),
            crash_kind: Some("panic".to_owned()),
            crash_sig: Some("panic:foo.rs:1".to_owned()),
            minivi_version: "v2026.12.03.07".to_owned(),
            res: "4k".to_owned(),
            rt_mode: "off".to_owned(),
            preset: "portwatch-normal".to_owned(),
            log_path: None,
            lab_run_id: None,
        };
        let ctx = SanitizeContext {
            username: Some("PrivateUser".to_owned()),
            ..Default::default()
        };
        let long_note = format!("Notice ghosting for PrivateUser {}", "x".repeat(300));
        let raw_log = "Boot C:\\Users\\PrivateUser\\run.log \\\\nas01\\share\\x.bin\nStats: 8.99 fps\n";
        let (payload, trimmed) = build_perf_log_report_payload(
            &cfg,
            &hw,
            "0.1.35",
            &candidate,
            raw_log,
            Some(&long_note),
            &ctx,
        );
        assert!(!trimmed);
        assert_eq!(payload.avg_fps, Some(8.99));
        assert_eq!(payload.crash_kind, None);
        assert_eq!(payload.crash_sig, None);
        assert!(payload.note.as_deref().unwrap().chars().count() <= 240);
        assert!(!payload.note.as_deref().unwrap().contains("PrivateUser"));
        assert!(!payload.log_text.contains("PrivateUser"));
        assert!(!payload.log_text.contains("nas01"));

        let v = serde_json::to_value(&payload).unwrap();
        for key in [
            "install_id",
            "launcher_version",
            "minivi_version",
            "gpu",
            "vram_gb",
            "cpu",
            "ram_gb",
            "res",
            "rt_mode",
            "preset",
            "duration_secs",
            "avg_fps",
            "exit_status",
            "crash_kind",
            "crash_sig",
            "note",
            "log_text",
        ] {
            assert!(v.get(key).is_some(), "missing expected key {key}");
        }
    }

    #[test]
    fn clean_exit_with_dstorage_warning_is_never_tagged_as_crash() {
        let dir = tempfile::tempdir().unwrap();
        let logs_dir = dir.path().join("logs");
        std::fs::create_dir_all(&logs_dir).unwrap();
        let log_path = logs_dir.join("minivi-play-20261203.log");
        let log_text = concat!(
            "2026-12-03T18:00:00Z INFO victory_dstorage: DirectStorage initialized\n",
            "2026-12-03T18:00:12Z WARN victory_dstorage: DirectStorage staging queue warning (non-fatal, retrying)\n",
            "2026-12-03T18:01:00Z INFO victory_gpu::host: 13.3 fps, 75.2 ms/frame (3.0 preparing; 69.0 on the GPU), 2450 draws/frame\n",
            "2026-12-03T18:08:00Z INFO victory: ending process with bounded driver teardown code=0\n",
        );
        std::fs::write(&log_path, log_text).unwrap();

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        // 1. Clean exit (code=0, 0 DRED, 0 Device Removed, 0 fatal) -> clean, NO crash_kind/crash_sig
        let metrics = collect_session_exit_metrics(
            dir.path(),
            None,
            now.saturating_sub(480),
            now,
            Some(0),
            false,
            None,
            None,
        );
        assert_eq!(metrics.exit_status.as_deref(), Some("clean"));
        assert_eq!(metrics.dred_count, Some(0));
        assert_eq!(metrics.device_removed_count, Some(0));
        assert_eq!(metrics.fatal_error_count, Some(0));
        assert_eq!(metrics.crash_kind, None);
        assert_eq!(metrics.crash_sig, None);

        // 2. Bounded driver teardown code=0 even when exit_code is None -> still clean, NO crash_kind
        let metrics_none = collect_session_exit_metrics(
            dir.path(),
            None,
            now.saturating_sub(480),
            now,
            None,
            false,
            None,
            None,
        );
        assert_eq!(metrics_none.exit_status.as_deref(), Some("clean"));
        assert_eq!(metrics_none.crash_kind, None);
        assert_eq!(metrics_none.crash_sig, None);

        // 3. User-stopped run (`killed_by_user = true`) -> killed, NEVER crash_kind/crash_sig
        let metrics_killed = collect_session_exit_metrics(
            dir.path(),
            None,
            now.saturating_sub(480),
            now,
            Some(1),
            true,
            None,
            None,
        );
        assert_eq!(metrics_killed.exit_status.as_deref(), Some("killed"));
        assert_eq!(metrics_killed.crash_kind, None);
        assert_eq!(metrics_killed.crash_sig, None);

        let hw = sample_hw();
        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);
        cfg.telemetry_opt_in = Some(true);
        let payload =
            build_authorized_game_exit_payload(&cfg, &hw, "0.1.35", &metrics_killed).unwrap();
        assert_eq!(payload.exit_status.as_deref(), Some("killed"));
        assert_eq!(payload.crash_kind, None);
        assert_eq!(payload.crash_sig, None);

        // 4. Real crash with both 0x8007000E (OOM) and DirectStorage lines -> prioritized as `oom`
        let oom_and_ds = concat!(
            "INFO victory_dstorage: DirectStorage error fallback warning\n",
            "ERROR victory_gpu: CreateCommittedResource failed with 0x8007000E (E_OUTOFMEMORY)\n",
        );
        let (kind, sig) = extract_crash_diagnostics(None, Some(oom_and_ds), None, Some(1), 0, 0);
        assert_eq!(kind, "oom");
        assert_eq!(sig, "e_outofmemory");

        // 5. Real crash with both 0xC0000005 (access violation) and DirectStorage -> prioritized as `access_violation`
        let av_and_ds = concat!(
            "ERROR victory_dstorage: DirectStorage failed to queue optional prefetch\n",
            "FATAL Unhandled exception 0xC0000005 at nvwgf2umx.dll+0x12ab0\n",
        );
        let (kind, sig) = extract_crash_diagnostics(None, Some(av_and_ds), None, Some(-1073741819), 0, 0);
        assert_eq!(kind, "access_violation");
        assert_eq!(sig, "nvwgf2umx.dll+0x12ab0");
    }

    #[test]
    fn duplicate_upload_guard_and_ansi_stripping_work() {
        let mut tracker = PerfLogUploadTracker::default();
        let key1 = canonical_perf_log_key(
            Some(r"C:\Users\Alex\AppData\Local\victory\logs\minivi-play-20261203-190000.log"),
            None,
        );
        let key2 = canonical_perf_log_key(
            Some(r"D:\Other\minivi-play-20261203-190000.log"),
            None,
        );
        assert_eq!(key1, "minivi-play-20261203-190000.log");
        assert_eq!(key1, key2);

        // 1. First upload acquires in-flight lock; concurrent double-click is rejected
        assert_eq!(tracker.begin_upload(&key1), Ok(()));
        assert_eq!(tracker.begin_upload(&key1), Err("in_flight"));

        // 2. Network failure aborts lock so user can retry
        tracker.abort_upload(&key1);
        assert!(!tracker.is_uploaded(&key1));
        assert_eq!(tracker.begin_upload(&key1), Ok(()));

        // 3. Once uploaded cleanly, repeated attempts are rejected as already_uploaded
        tracker.mark_uploaded(&key1);
        assert!(tracker.is_uploaded(&key1));
        assert_eq!(tracker.begin_upload(&key2), Err("already_uploaded"));
        assert_eq!(tracker.list_uploaded(), vec![key1.clone()]);

        // 4. ANSI color codes are stripped from `log_text` in `build_perf_log_report_payload`
        let hw = sample_hw();
        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);
        let candidate = PerfLogPromptCandidate {
            duration_secs: 360,
            avg_fps: Some(13.3),
            exit_status: "clean".to_owned(),
            crash_kind: None,
            crash_sig: None,
            minivi_version: "v2026.12.03.08".to_owned(),
            res: "4k".to_owned(),
            rt_mode: "off".to_owned(),
            preset: "portwatch-normal".to_owned(),
            log_path: None,
            lab_run_id: None,
        };
        let raw_ansi = "\x1b[2m2026-12-03T19:00:00Z\x1b[0m \x1b[32mINFO\x1b[0m victory_gpu::host: 13.3 fps, 2400 draws/frame\n";
        let (payload, _) = build_perf_log_report_payload(
            &cfg,
            &hw,
            "0.1.36",
            &candidate,
            raw_ansi,
            None,
            &SanitizeContext::default(),
        );
        assert!(!payload.log_text.contains('\x1b'));
        assert!(payload
            .log_text
            .contains("2026-12-03T19:00:00Z INFO victory_gpu::host: 13.3 fps, 2400 draws/frame"));
    }

    #[test]
    fn clean_restart_exit_code_75_is_never_classified_as_crash_or_oom() {
        // Direct helper checks: code 75 is always clean and never a crash
        assert_eq!(classify_exit_status(Some(75), false, 0, 0), "clean");
        assert_eq!(classify_exit_status(Some(75), false, 1, 1), "clean");
        assert!(!is_session_crash(Some(75), false, 0, 0, 0));
        assert!(!is_session_crash(Some(75), false, 1, 1, 2));
        assert!(is_clean_exit_code(Some(0)));
        assert!(is_clean_exit_code(Some(75)));
        assert!(!is_clean_exit_code(Some(1)));

        // Realistic log containing a non-fatal E_OUTOFMEMORY warning earlier in the session,
        // followed by MiniVI's intentional F1 settings / warmup restart exit (code=75).
        let dir = tempfile::tempdir().unwrap();
        let logs_dir = dir.path().join("logs");
        std::fs::create_dir_all(&logs_dir).unwrap();
        let log_path = logs_dir.join("minivi-play-20261204-120000.log");
        std::fs::write(
            &log_path,
            concat!(
                "2026-12-04T12:00:05Z INFO victory_gpu::host: 14.2 fps, 70.4 ms/frame, 1800 draws/frame\n",
                "2026-12-04T12:00:20Z WARN victory_gpu: transient allocation returned 0x8007000E (E_OUTOFMEMORY), falling back to shared pool\n",
                "2026-12-04T12:00:30Z INFO settings menu: exiting for parent launcher restart code=75\n",
            ),
        )
        .unwrap();

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        // 1. Explicit exit_code = Some(75) -> clean, NO crash_kind, NO crash_sig (never "oom" or "exit_code:75")
        let metrics = collect_session_exit_metrics(
            dir.path(),
            None,
            now.saturating_sub(35),
            now,
            Some(75),
            false,
            None,
            None,
        );
        assert_eq!(metrics.exit_status.as_deref(), Some("clean"));
        assert_eq!(metrics.crash_kind, None);
        assert_eq!(metrics.crash_sig, None);

        // 2. Even if OS exit_code was None, the log line `exiting for parent launcher restart code=75`
        //    resolves to clean restart code 75 with NO crash tagging
        let metrics_from_log = collect_session_exit_metrics(
            dir.path(),
            None,
            now.saturating_sub(35),
            now,
            None,
            false,
            None,
            None,
        );
        assert_eq!(metrics_from_log.exit_status.as_deref(), Some("clean"));
        assert_eq!(metrics_from_log.crash_kind, None);
        assert_eq!(metrics_from_log.crash_sig, None);

        // 3. Serialized game_exit telemetry payload stays clean with null/omitted crash fields
        let hw = sample_hw();
        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);
        cfg.telemetry_opt_in = Some(true);
        let payload =
            build_authorized_game_exit_payload(&cfg, &hw, "0.1.40", &metrics).unwrap();
        assert_eq!(payload.exit_status.as_deref(), Some("clean"));
        assert_eq!(payload.crash_kind, None);
        assert_eq!(payload.crash_sig, None);
    }

    #[test]
    fn quick_early_crash_assembles_valid_shareable_log_and_formats_http_errors() {
        let candidate = PerfLogPromptCandidate {
            duration_secs: 2,
            avg_fps: None,
            exit_status: "crash".to_owned(),
            crash_kind: Some("access_violation".to_owned()),
            crash_sig: Some("0xc0000005@+0x12ab".to_owned()),
            minivi_version: "v2026.12.04.01".to_owned(),
            res: "1440p".to_owned(),
            rt_mode: "off".to_owned(),
            preset: "recommended".to_owned(),
            log_path: None,
            lab_run_id: None,
        };
        assert!(is_perf_log_prompt_eligible(
            candidate.duration_secs,
            &candidate.exit_status
        ));

        // Simulate a 2-second early crash where play log is tiny (< 32 chars) and real crash
        // context lives in launcher stderr + crashes.log.
        let assembled = assemble_perf_log_source(
            Some("init"),
            &[
                "[launcher] Launching MiniVI.exe --fullscreen",
                "stderr: fatal unhandled exception 0xC0000005 during early D3D12 init",
            ],
            Some("2026-12-04T15:00:02Z EXCEPTION 0xC0000005 at MiniVI.exe+0x12ab"),
            Some(&candidate),
        )
        .expect("early crash should assemble non-empty diagnostic log");

        assert!(assembled.trim().chars().count() >= PERF_LOG_MIN_CHARS);
        assert!(assembled.contains("session summary:"));
        assert!(assembled.contains("0xC0000005"));
        assert!(assembled.contains("--- [crashes.log] ---"));

        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);
        let hw = sample_hw();
        let sanitize_ctx = SanitizeContext::default();
        let (payload, _trimmed) = build_perf_log_report_payload(
            &cfg,
            &hw,
            "0.1.42",
            &candidate,
            &assembled,
            Some("crashed 2s after splash"),
            &sanitize_ctx,
        );
        assert_eq!(payload.exit_status, "crash");
        assert_eq!(payload.crash_kind.as_deref(), Some("access_violation"));
        assert!(payload.log_text.trim().chars().count() >= PERF_LOG_MIN_CHARS);
        assert!(payload.log_text.chars().count() <= PERF_LOG_MAX_CHARS);

        // Verify non-2xx HTTP error formatter produces clear user-visible error messages
        let rate_err = format_perf_log_http_error(429, r#"{"error":"rate_limited"}"#);
        assert!(rate_err.contains("429") && rate_err.to_lowercase().contains("limit"));
        let short_err = format_perf_log_http_error(400, r#"{"error":"empty_or_too_short_log"}"#);
        assert!(short_err.contains("400") && short_err.contains("32"));
        let size_err = format_perf_log_http_error(413, r#"{"error":"log_too_large"}"#);
        assert!(size_err.contains("413") && size_err.to_lowercase().contains("size"));
        let raw_err = format_perf_log_http_error(502, "Bad Gateway");
        assert!(raw_err.contains("502") && raw_err.contains("Bad Gateway"));
    }

    #[test]
    fn parses_optional_online_count_from_ping_response_and_gates_standalone_polling() {
        // 1. Piggybacked `online` integer present in POST /ping response
        assert_eq!(
            parse_ping_response_online(r#"{"ok": true, "online": 25}"#),
            Some(25)
        );
        assert_eq!(parse_ping_response_online(r#"{"ok": true, "online": 0}"#), Some(0));

        // 2. Backwards compatibility when `online` is absent, null, or malformed
        assert_eq!(parse_ping_response_online(r#"{"ok": true}"#), None);
        assert_eq!(parse_ping_response_online(r#"{"ok": true, "online": null}"#), None);
        assert_eq!(parse_ping_response_online(""), None);
        assert_eq!(parse_ping_response_online("not-json"), None);

        // 3. Interval constants stay inside Worker 360s ONLINE_WINDOW_SECS while lowering Worker quota usage
        assert_eq!(TELEMETRY_HEARTBEAT_INTERVAL_SECS, 270);
        assert_eq!(ONLINE_POLL_INTERVAL_SECS, 300);
        assert_eq!(PERF_LOG_UPLOAD_TIMEOUT_SECS, 30);

        // 3b. Optional server-side `next_heartbeat_secs` parsing & clamping to 60..=600s
        let parsed =
            parse_ping_response(r#"{"ok": true, "online": 42, "next_heartbeat_secs": 330}"#)
                .unwrap();
        assert_eq!(parsed.online, Some(42));
        assert_eq!(parsed.next_heartbeat_secs, Some(330));
        assert_eq!(resolve_next_heartbeat_secs(None), 270);
        assert_eq!(resolve_next_heartbeat_secs(Some(0)), 60);
        assert_eq!(resolve_next_heartbeat_secs(Some(30)), 60);
        assert_eq!(resolve_next_heartbeat_secs(Some(60)), 60);
        assert_eq!(resolve_next_heartbeat_secs(Some(330)), 330);
        assert_eq!(resolve_next_heartbeat_secs(Some(600)), 600);
        assert_eq!(resolve_next_heartbeat_secs(Some(3600)), 600);

        // 4. Standalone GET /online tick skips opted-in users and hidden/minimized windows
        let mut cfg = LauncherConfig::default();
        assert!(should_poll_standalone_online(&cfg, true, false));
        assert!(!should_poll_standalone_online(&cfg, false, false));
        assert!(!should_poll_standalone_online(&cfg, true, true));

        cfg.presence_opt_in = Some(true);
        assert!(!should_poll_standalone_online(&cfg, true, false));

        cfg.presence_opt_in = Some(false);
        cfg.telemetry_opt_in = Some(true);
        assert!(!should_poll_standalone_online(&cfg, true, false));
    }

    #[test]
    fn tester_feedback_payload_sanitizes_paths_and_keys_and_parses_worker_responses() {
        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);
        cfg.tester_key = Some("mvi_t_SecretInviteKey98765".to_owned());
        cfg.tester_name = Some("vox".to_owned());
        cfg.title_dir = Some(r"D:\PrivateGames\SecretTitleFolder".to_owned());
        cfg.launch_settings.cache_dir = Some(r"C:\Users\Alice\MiniVICache".to_owned());
        cfg.launch_settings.ray_tracing_mode = "hw".to_owned();
        cfg.launch_settings.ray_tracing = true;
        cfg.telemetry_endpoint_url = Some("https://api.minixs.dev/ping".to_owned());

        assert_eq!(
            resolve_tester_endpoint_url(&cfg, "tester/verify").as_deref(),
            Some("https://api.minixs.dev/tester/verify")
        );
        assert_eq!(
            resolve_tester_endpoint_url(&cfg, "tester/feedback").as_deref(),
            Some("https://api.minixs.dev/tester/feedback")
        );
        assert_eq!(
            resolve_tester_endpoint_url(&cfg, "tester/my-reports").as_deref(),
            Some("https://api.minixs.dev/tester/my-reports")
        );

        let hw = sample_hw();
        let sanitize_ctx = SanitizeContext {
            title_dir: cfg.title_dir.clone(),
            cache_dir: cfg.launch_settings.cache_dir.clone(),
            custom_terms: vec!["mvi_t_SecretInviteKey98765".to_owned()],
            username: Some("Alice".to_owned()),
            ..Default::default()
        };
        let input = TesterFeedbackInput {
            category: "crash".to_owned(),
            severity: "high".to_owned(),
            repro: "sometimes".to_owned(),
            title: "DX12 device removed near highway".to_owned(),
            details: "Crashed with key mvi_t_SecretInviteKey98765 at C:\\Users\\Alice\\Desktop\\log.txt".to_owned(),
            location: Some("Intro interior / highway".to_owned()),
            attach_log: true,
            show_name: false,
            remember_show_name: false,
            log_source_mode: None,
            selected_lab_run_id: None,
            selected_log_path: None,
            ..Default::default()
        };
        let candidate = PerfLogPromptCandidate {
            duration_secs: 420,
            avg_fps: Some(41.2),
            exit_status: "device_removed".to_owned(),
            crash_kind: Some("device_removed".to_owned()),
            crash_sig: Some("0x887A0006".to_owned()),
            minivi_version: "v0.1.320".to_owned(),
            res: "1440p".to_owned(),
            rt_mode: "hw".to_owned(),
            preset: "custom".to_owned(),
            log_path: None,
            lab_run_id: None,
        };
        let raw_log = "2026-12-05T05:00:00Z INFO startup key=mvi_t_SecretInviteKey98765 path=D:\\PrivateGames\\SecretTitleFolder\\game.exe\n2026-12-05T05:05:00Z ERROR DXGI_ERROR_DEVICE_HUNG 0x887A0006\n";

        let (payload, log_attached, _log_trimmed) = build_tester_feedback_payload(
            &cfg,
            &hw,
            "0.1.46",
            &input,
            Some(&candidate),
            Some(raw_log),
            &sanitize_ctx,
        )
        .expect("valid tester feedback payload");

        assert!(log_attached);
        let json = serde_json::to_string(&payload).expect("serialize payload");
        assert!(!json.contains("mvi_t_SecretInviteKey98765"));
        assert!(!json.contains("SecretTitleFolder"));
        assert!(!json.contains("Alice"));
        assert!(!json.contains("MiniVICache"));
        assert_eq!(payload.rt_mode.as_deref(), Some("hw"));
        assert_eq!(payload.avg_fps, Some(41.2));
        assert_eq!(payload.duration_secs, Some(420));
        assert_eq!(payload.exit_status.as_deref(), Some("device_removed"));
        assert!(payload.switches.as_deref().unwrap_or("").contains("HW_RT=1"));

        // Validation guards
        let mut short_title = input.clone();
        short_title.title = "hi".to_owned();
        assert!(build_tester_feedback_payload(
            &cfg,
            &hw,
            "0.1.46",
            &short_title,
            None,
            None,
            &sanitize_ctx
        )
        .is_err());

        // Response parsing: verify 200, 401, 403
        let verify_ok = parse_tester_verify_response(
            200,
            r#"{"ok":true,"tester_name":"vox","role":"tester","gpu_hint":"RTX 4050 6GB","report_count":3}"#,
        );
        assert!(verify_ok.ok);
        assert_eq!(verify_ok.tester_name.as_deref(), Some("vox"));
        assert_eq!(verify_ok.report_count, Some(3));

        let verify_bad = parse_tester_verify_response(401, r#"{"ok":false,"error":"invalid_tester_key"}"#);
        assert!(!verify_bad.ok);
        assert!(verify_bad.error.as_deref().unwrap_or("").to_lowercase().contains("invalid"));

        let verify_revoked = parse_tester_verify_response(403, r#"{"ok":false,"error":"tester_key_revoked"}"#);
        assert!(!verify_revoked.ok);
        assert!(verify_revoked.error.as_deref().unwrap_or("").to_lowercase().contains("revoked"));

        // Feedback submit 200 & 429
        let submit_ok = parse_tester_feedback_response(
            200,
            r#"{"ok":true,"id":12,"report_log_id":325,"tester_name":"vox","status":"open"}"#,
            true,
            false,
        );
        assert!(submit_ok.ok);
        assert_eq!(submit_ok.id, Some(12));
        assert_eq!(submit_ok.report_log_id, Some(325));
        assert!(submit_ok.log_attached);

        let submit_rl = parse_tester_feedback_response(429, r#"{"ok":false,"error":"rate_limited"}"#, false, false);
        assert!(!submit_rl.ok);
        assert!(submit_rl.error.as_deref().unwrap_or("").contains("429"));

        // My reports parsing (string or numeric received_at)
        let reports_ok = parse_tester_my_reports_response(
            200,
            r#"{"ok":true,"tester_name":"vox","reports":[{"id":12,"received_at":"2026-12-05T05:00:00Z","category":"crash","severity":"high","repro":"sometimes","title":"DX12 hang","status":"triaged","admin_note":"Fixed in v0.1.321","minivi_version":"v0.1.320","report_log_id":325}]}"#,
        );
        assert!(reports_ok.ok);
        assert_eq!(reports_ok.reports.len(), 1);
        assert_eq!(reports_ok.reports[0].status, "triaged");
        assert_eq!(reports_ok.reports[0].admin_note.as_deref(), Some("Fixed in v0.1.321"));

        // Anonymous-by-default `show_name` serialization (false vs true)
        assert!(!payload.show_name);
        assert!(json.contains(r#""show_name":false"#));
        let mut named_input = input.clone();
        named_input.show_name = true;
        let (named_payload, _, _) = build_tester_feedback_payload(
            &cfg,
            &hw,
            "0.1.47",
            &named_input,
            Some(&candidate),
            Some(raw_log),
            &sanitize_ctx,
        )
        .expect("named payload");
        assert!(named_payload.show_name);
        let named_json = serde_json::to_string(&named_payload).unwrap();
        assert!(named_json.contains(r#""show_name":true"#));

        // Public QA feed parsing (anonymous + named + admin_note)
        let pub_feed = parse_public_qa_feed_response(
            200,
            r#"{"ok":true,"reports":[{"id":7,"received_at":"2026-12-05T06:00:00Z","author":"Verified Tester","is_anonymous":true,"category":"perf","severity":"high","repro":"always","title":"Stutter on highway","details":"Frame drop after 2m","location":"Highway","status":"triaged","admin_note":"Investigating","minivi_version":"v0.1.325","gpu":"RTX 4060 Ti","vram_gb":8,"ram_gb":32,"res":"4k","rt_mode":"hw","fg_mode":"off","avg_fps":24.5}]}"#,
        );
        assert!(pub_feed.ok);
        assert_eq!(pub_feed.reports.len(), 1);
        assert_eq!(pub_feed.reports[0].author, "Verified Tester");
        assert!(pub_feed.reports[0].is_anonymous);
        assert_eq!(pub_feed.reports[0].avg_fps, Some(24.5));

        // Selected custom older .log file overrides current settings metadata and scrubs paths/keys
        let old_log = "\
# version=v0.1.299 console=series-s build=release switches: --res 1080p --dlss quality --set VICTORY_HW_RT=1 --set VICTORY_CACHE_DIR=C:\\Users\\Alice\\Cache
2026-12-01T10:00:00.000Z INFO victory_gpu::host: 28.5 fps, 35.1 ms/frame (3.0 preparing; 30.0 on the GPU), 2400 draws/frame
2026-12-01T10:02:00.000Z ERROR DXGI_ERROR_DEVICE_HUNG 0x887A0006 key=mvi_t_SecretInviteKey98765
";
        let old_meta = extract_selected_log_metadata(old_log, &sanitize_ctx);
        assert_eq!(old_meta.minivi_version.as_deref(), Some("v0.1.299"));
        assert_eq!(old_meta.console.as_deref(), Some("series-s"));
        assert_eq!(old_meta.res.as_deref(), Some("1080p"));
        assert_eq!(old_meta.rt_mode.as_deref(), Some("hw"));
        assert_eq!(old_meta.avg_fps, Some(28.5));
        assert_eq!(old_meta.exit_status.as_deref(), Some("device_removed"));
        assert!(!old_meta.switches.as_deref().unwrap_or("").contains("Alice"));
        assert!(!old_meta.switches.as_deref().unwrap_or("").contains("CACHE_DIR"));

        let mut custom_file_input = input.clone();
        custom_file_input.log_source_mode = Some("log_file".to_owned());
        let (sel_payload, sel_attached, _) = build_tester_feedback_payload_with_selected(
            &cfg,
            &hw,
            "0.1.47",
            &custom_file_input,
            Some(&candidate),
            Some(&old_meta),
            Some(old_log),
            &sanitize_ctx,
        )
        .expect("selected log payload");
        assert!(sel_attached);
        assert_eq!(sel_payload.minivi_version.as_deref(), Some("v0.1.299"));
        assert_eq!(sel_payload.console.as_deref(), Some("series-s"));
        assert_eq!(sel_payload.avg_fps, Some(28.5));
        let sel_json = serde_json::to_string(&sel_payload).unwrap();
        assert!(!sel_json.contains("mvi_t_SecretInviteKey98765"));
        assert!(!sel_json.contains("Alice"));
    }

    #[test]
    fn update_tester_name_validates_normalizes_urls_and_parses_responses() {
        // 1. Base URL normalization strips /tester/profile and all known tester/telemetry suffixes
        let cases = [
            "https://minivi-launcher-telemetry.example.workers.dev",
            "https://minivi-launcher-telemetry.example.workers.dev/",
            "https://minivi-launcher-telemetry.example.workers.dev/ping",
            "https://minivi-launcher-telemetry.example.workers.dev/report-log/",
            "https://minivi-launcher-telemetry.example.workers.dev/tester/verify",
            "https://minivi-launcher-telemetry.example.workers.dev/tester/feedback",
            "https://minivi-launcher-telemetry.example.workers.dev/tester/my-reports",
            "https://minivi-launcher-telemetry.example.workers.dev/tester/profile",
            "https://minivi-launcher-telemetry.example.workers.dev/tester/profile/",
            "https://minivi-launcher-telemetry.example.workers.dev/tester/public-feed",
        ];
        for endpoint in cases {
            assert_eq!(
                normalize_telemetry_base_url(endpoint).as_deref(),
                Some("https://minivi-launcher-telemetry.example.workers.dev"),
                "failed normalizing {endpoint}"
            );
            let mut cfg = LauncherConfig::default();
            cfg.telemetry_endpoint_url = Some(endpoint.to_owned());
            assert_eq!(
                resolve_tester_endpoint_url(&cfg, "tester/profile").as_deref(),
                Some("https://minivi-launcher-telemetry.example.workers.dev/tester/profile"),
                "failed resolving tester/profile from {endpoint}"
            );
        }
        assert!(normalize_telemetry_base_url("not-a-url").is_none());

        // 2. Display name validation (2..=40 chars after trim)
        assert!(validate_tester_display_name("").is_err());
        assert!(validate_tester_display_name("   ").is_err());
        assert!(validate_tester_display_name("a").is_err());
        assert!(validate_tester_display_name(" a ").is_err());
        let too_long = "a".repeat(41);
        assert!(validate_tester_display_name(&too_long).is_err());

        assert_eq!(validate_tester_display_name("vx").unwrap(), "vx");
        assert_eq!(
            validate_tester_display_name("  Vox_Tester  ").unwrap(),
            "Vox_Tester"
        );
        let max_valid = "x".repeat(40);
        assert_eq!(
            validate_tester_display_name(&max_valid).unwrap(),
            max_valid
        );

        // 3. PATCH /tester/profile response parsing (200 ok + error codes)
        let ok_res = parse_tester_profile_response(
            200,
            r#"{"ok":true,"tester_name":"VoxLab"}"#,
        );
        assert!(ok_res.ok);
        assert_eq!(ok_res.tester_name.as_deref(), Some("VoxLab"));
        assert!(ok_res.error.is_none());

        let empty_name_res = parse_tester_profile_response(
            200,
            r#"{"ok":true,"tester_name":"   "}"#,
        );
        assert!(!empty_name_res.ok);
        assert!(empty_name_res.error.is_some());

        let bad_name_res = parse_tester_profile_response(
            400,
            r#"{"ok":false,"error":"invalid_tester_name"}"#,
        );
        assert!(!bad_name_res.ok);
        assert!(bad_name_res
            .error
            .as_deref()
            .unwrap_or("")
            .contains("2–40 characters"));

        let unauth_res = parse_tester_profile_response(
            401,
            r#"{"ok":false,"error":"invalid_tester_key"}"#,
        );
        assert!(!unauth_res.ok);
        assert!(unauth_res
            .error
            .as_deref()
            .unwrap_or("")
            .contains("Invalid tester invite key"));

        let revoked_res = parse_tester_profile_response(
            403,
            r#"{"ok":false,"error":"tester_key_revoked"}"#,
        );
        assert!(!revoked_res.ok);
        assert!(revoked_res
            .error
            .as_deref()
            .unwrap_or("")
            .contains("revoked"));
    }

    #[test]
    fn submit_tester_application_validates_builds_payload_and_parses_responses() {
        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);
        cfg.telemetry_endpoint_url =
            Some("https://minivi-launcher-telemetry.example.workers.dev/tester/apply/".to_owned());
        assert_eq!(
            resolve_tester_endpoint_url(&cfg, "tester/apply").as_deref(),
            Some("https://minivi-launcher-telemetry.example.workers.dev/tester/apply")
        );

        let hw = sample_hw();
        let sanitize_ctx = SanitizeContext {
            username: Some("BobUser".to_owned()),
            title_dir: Some(r"D:\SecretGames\Title".to_owned()),
            ..SanitizeContext::default()
        };

        let valid_input = TesterApplicationInput {
            contact_handle: "  @alice_dev  ".to_owned(),
            desired_name: "  AliceLab  ".to_owned(),
            builds_tested: 7,
            tests_run: 24,
            portwatch_reports: 5,
            has_run_minivi: true,
            reason: "  I test daily on RTX 4060 Ti and log frame pacing from C:\\Users\\BobUser\\logs  "
                .to_owned(),
        };

        // 1. Validation failures
        let mut bad = valid_input.clone();
        bad.contact_handle = "a".to_owned();
        assert!(build_tester_application_payload(&cfg, &hw, "0.1.48", &bad, &sanitize_ctx).is_err());

        let mut bad = valid_input.clone();
        bad.contact_handle = "u".repeat(65);
        assert!(build_tester_application_payload(&cfg, &hw, "0.1.48", &bad, &sanitize_ctx).is_err());

        let mut bad = valid_input.clone();
        bad.desired_name = "x".to_owned();
        assert!(build_tester_application_payload(&cfg, &hw, "0.1.48", &bad, &sanitize_ctx).is_err());

        let mut bad = valid_input.clone();
        bad.desired_name = "n".repeat(41);
        assert!(build_tester_application_payload(&cfg, &hw, "0.1.48", &bad, &sanitize_ctx).is_err());

        let mut bad = valid_input.clone();
        bad.reason = "too short".to_owned();
        assert!(build_tester_application_payload(&cfg, &hw, "0.1.48", &bad, &sanitize_ctx).is_err());

        let mut bad = valid_input.clone();
        bad.reason = "r".repeat(1501);
        assert!(build_tester_application_payload(&cfg, &hw, "0.1.48", &bad, &sanitize_ctx).is_err());

        // 2. Valid payload building & auto-populated hardware/install metadata
        let payload =
            build_tester_application_payload(&cfg, &hw, "0.1.48", &valid_input, &sanitize_ctx)
                .expect("valid tester application payload");
        assert_eq!(payload.contact_handle, "@alice_dev");
        assert_eq!(payload.desired_name, "AliceLab");
        assert_eq!(payload.builds_tested, 7);
        assert_eq!(payload.tests_run, 24);
        assert_eq!(payload.portwatch_reports, 5);
        assert!(payload.has_run_minivi);
        assert!(!payload.reason.contains("C:\\Users\\BobUser"));
        assert_eq!(payload.gpu, "NVIDIA GeForce RTX 4060 Ti");
        assert_eq!(payload.vram_gb, 8);
        assert_eq!(payload.ram_gb, 32);
        assert_eq!(payload.cpu, "Intel Core i7-13700F");
        assert_eq!(payload.os, "Windows 11");
        assert_eq!(payload.launcher_version, "0.1.48");
        assert_eq!(payload.install_id, cfg.telemetry_install_id);

        let serialized = serde_json::to_value(&payload).expect("json serialize");
        for key in [
            "contact_handle",
            "desired_name",
            "builds_tested",
            "tests_run",
            "portwatch_reports",
            "has_run_minivi",
            "reason",
            "gpu",
            "vram_gb",
            "ram_gb",
            "cpu",
            "os",
            "launcher_version",
            "install_id",
        ] {
            assert!(serialized.get(key).is_some(), "missing JSON key {key}");
        }

        // 3. Response parsing: 200 ok, 429 rate_limited, 400 validation error
        let ok = parse_tester_application_response(
            200,
            r#"{"ok":true,"id":42,"status":"pending"}"#,
        );
        assert!(ok.ok);
        assert_eq!(ok.id, Some(42));
        assert_eq!(ok.status.as_deref(), Some("pending"));
        assert!(ok.error.is_none());

        let rate_limited = parse_tester_application_response(
            429,
            r#"{"ok":false,"error":"rate_limited"}"#,
        );
        assert!(!rate_limited.ok);
        assert!(rate_limited
            .error
            .as_deref()
            .unwrap_or("")
            .contains("429"));

        let bad_req = parse_tester_application_response(
            400,
            r#"{"ok":false,"error":"reason must be at least 10 characters"}"#,
        );
        assert!(!bad_req.ok);
        assert!(bad_req
            .error
            .as_deref()
            .unwrap_or("")
            .contains("reason must be at least 10 characters"));
    }

    #[test]
    fn tester_claim_normalizes_endpoint_and_parses_approved_pending_and_edge_responses() {
        // 1. Endpoint normalization strips /tester/claim cleanly
        assert_eq!(
            normalize_telemetry_base_url("https://api.minixs.dev/tester/claim/").as_deref(),
            Some("https://api.minixs.dev")
        );
        let cfg = LauncherConfig::default();
        assert_eq!(
            resolve_tester_endpoint_url(&cfg, "tester/claim").as_deref(),
            Some("https://api.minixs.dev/tester/claim")
        );

        // 2. Approved & claimed response returns key + tester metadata
        let approved = parse_tester_claim_response(
            200,
            r#"{"ok":true,"status":"approved","claimed":true,"key":"mvi_t_ClaimedKey42","tester_name":"Ada","role":"tester"}"#,
        );
        assert!(approved.ok);
        assert_eq!(approved.status, "approved");
        assert!(approved.claimed);
        assert_eq!(approved.key.as_deref(), Some("mvi_t_ClaimedKey42"));
        assert_eq!(approved.tester_name.as_deref(), Some("Ada"));
        assert_eq!(approved.role.as_deref(), Some("tester"));
        assert!(approved.error.is_none());

        // 3. Pending response does not claim or leak a key
        let pending = parse_tester_claim_response(
            200,
            r#"{"ok":true,"status":"pending","claimed":false}"#,
        );
        assert!(pending.ok);
        assert_eq!(pending.status, "pending");
        assert!(!pending.claimed);
        assert!(pending.key.is_none());

        // 4. 404 / no application returns quiet non-error "none"
        let missing = parse_tester_claim_response(404, r#"{"ok":false,"status":"none"}"#);
        assert!(!missing.ok);
        assert_eq!(missing.status, "none");
        assert!(!missing.claimed);
        assert!(missing.key.is_none());
        assert!(missing.error.is_none());

        // 5. Missing key or non-approved status cannot claim even if `claimed: true`
        let missing_key = parse_tester_claim_response(
            200,
            r#"{"ok":true,"status":"approved","claimed":true,"key":"   "}"#,
        );
        assert!(!missing_key.claimed);
        assert!(missing_key.key.is_none());

        let unapproved = parse_tester_claim_response(
            200,
            r#"{"ok":true,"status":"pending","claimed":true,"key":"mvi_t_ShouldNotClaim"}"#,
        );
        assert!(!unapproved.claimed);
        assert!(unapproved.key.is_none());
    }

    #[test]
    fn quick_report_mode_image_attachments_and_feed_image_url_resolution() {
        let mut cfg = LauncherConfig::default();
        ensure_telemetry_install_id(&mut cfg);
        let hw = sample_hw();
        let sanitize_ctx = SanitizeContext::default();

        // 1. Quick Report omits title, accepts 4-char details, defaults severity/repro, and validates images
        let tiny_png_b64 = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nfakepng");
        let quick_input = TesterFeedbackInput {
            category: "visual".to_owned(),
            details: "Flicker!".to_owned(),
            report_mode: Some("quick".to_owned()),
            attach_log: false,
            images: vec![TesterFeedbackImageInput {
                data_base64: format!("data:image/webp;base64,{tiny_png_b64}"),
                content_type: "image/webp".to_owned(),
                width: 1280,
                height: 720,
            }],
            ..Default::default()
        };
        let (payload, _, _) = build_tester_feedback_payload(
            &cfg,
            &hw,
            "0.1.54",
            &quick_input,
            None,
            None,
            &sanitize_ctx,
        )
        .expect("quick report with valid image should succeed");
        assert_eq!(payload.report_mode.as_deref(), Some("quick"));
        assert!(payload.title.is_none(), "quick report omits title so backend auto-derives it");
        assert_eq!(payload.severity, "medium");
        assert_eq!(payload.repro, "sometimes");
        assert_eq!(payload.images.len(), 1);
        assert_eq!(payload.images[0].data_base64, tiny_png_b64);

        let serialized = serde_json::to_value(&payload).unwrap();
        assert!(serialized.get("title").is_none());
        assert_eq!(serialized.get("report_mode").and_then(|v| v.as_str()), Some("quick"));
        assert_eq!(serialized.get("images").and_then(|v| v.as_array()).map(|a| a.len()), Some(1));

        // 2. Quick report rejects < 4 char details
        let mut too_short = quick_input.clone();
        too_short.details = "hey".to_owned();
        assert!(build_tester_feedback_payload(&cfg, &hw, "0.1.54", &too_short, None, None, &sanitize_ctx).is_err());

        // 3. Rejects > 3 images and > 250 KB decoded images
        let mut too_many = quick_input.clone();
        too_many.images = vec![quick_input.images[0].clone(); 4];
        assert!(build_tester_feedback_payload(&cfg, &hw, "0.1.54", &too_many, None, None, &sanitize_ctx).is_err());

        let mut too_big = quick_input.clone();
        too_big.images = vec![TesterFeedbackImageInput {
            data_base64: base64::engine::general_purpose::STANDARD.encode(vec![0xABu8; 251 * 1024]),
            content_type: "image/jpeg".to_owned(),
            width: 1280,
            height: 720,
        }];
        assert!(build_tester_feedback_payload(&cfg, &hw, "0.1.54", &too_big, None, None, &sanitize_ctx).is_err());

        // 4. Relative image URL resolution against https://api.minixs.dev
        assert_eq!(
            resolve_feedback_image_url(Some("https://api.minixs.dev"), "/tester/feedback/image/12"),
            "https://api.minixs.dev/tester/feedback/image/12"
        );
        assert_eq!(
            resolve_feedback_image_url(Some("https://api.minixs.dev/"), "https://cdn.example.com/a.webp"),
            "https://cdn.example.com/a.webp"
        );

        // 5. Public feed and My Reports parse images[] cleanly
        let pub_feed = parse_public_qa_feed_response(
            200,
            r#"{"ok":true,"reports":[{"id":9,"received_at":"2026-12-06T05:00:00Z","author":"Verified Tester","is_anonymous":true,"category":"visual","severity":"medium","repro":"sometimes","title":"Flicker","details":"Flicker!","status":"open","images":[{"id":12,"url":"/tester/feedback/image/12","width":1280,"height":720,"bytes":98123}]}]}"#,
        );
        assert!(pub_feed.ok);
        assert_eq!(pub_feed.reports[0].images.len(), 1);
        assert_eq!(pub_feed.reports[0].images[0].id, 12);
        assert_eq!(pub_feed.reports[0].images[0].url, "/tester/feedback/image/12");
    }

    #[test]
    fn session_exit_metrics_populates_v2_larp_ram_ws_and_vram() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        let log_path = logs.join("minivi-play-20261206-080000-1234.log");
        std::fs::write(
            &log_path,
            "\
# version=v2026.12.06.04-test.4 console=series-x build=release switches: LARP_HW_RT=0
INFO larp_gpu::host: the card's own: budget 11400 MB, in use 1420 MB
INFO larp_gpu::host: 17.1 fps, 58.3 ms/frame (11.3 ms preparing: copies 0.0 ms 0.3 MB; 4.9 ms on the GPU; 0.0 ms copying back 0.0 MB), 7620 draws/frame; dropped per frame: 0 without a host pipeline (0 being made), 0 indirect executions; RAM 11903 MB (11.62 GiB), commit 26064 MB (25.45 GiB)
INFO larp_gpu::host: the texture queue's room: 5315 MB in use - 120 MB free (90.0 % of a budget of 11400 MB): ok
",
        )
        .unwrap();

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let metrics = collect_session_exit_metrics(
            dir.path(),
            None,
            now.saturating_sub(120),
            now,
            Some(0),
            false,
            None,
            None,
        );
        assert_eq!(metrics.peak_ws_mb, Some(11903));
        assert_eq!(metrics.peak_ram_mb, Some(26064));
        assert_eq!(metrics.peak_vram_mb, Some(5315));
        assert_eq!(metrics.min_vram_budget_mb, Some(11400));

        // Fallback: if only working-set RAM is logged (no commit line), peak_ram_mb falls back to peak_ws_mb
        std::fs::write(
            &log_path,
            "INFO larp_gpu::host: 22.0 fps, 45.4 ms/frame, 6000 draws/frame; RAM 9800 MB (9.57 GiB)\n",
        )
        .unwrap();
        let fallback_metrics = collect_session_exit_metrics(
            dir.path(),
            None,
            now.saturating_sub(60),
            now,
            Some(0),
            false,
            None,
            None,
        );
        assert_eq!(fallback_metrics.peak_ws_mb, Some(9800));
        assert_eq!(fallback_metrics.peak_ram_mb, Some(9800));
    }

    #[test]
    fn benign_larp_hw_rt_off_warnings_never_classify_as_pso_fail_compute() {
        let benign_rt_off_log = "\
# version=v2.0.0 console=series-x build=release switches: LARP_HW_RT=0
WARN larp_gpu::rt: CreateComputePipelineState skipped for raytracing RTGI shader when LARP_HW_RT=0
INFO larp_gpu::host: compute queue ready
INFO larp_gpu::host: 31.2 fps, 32.0 ms/frame, 6400 draws/frame
";
        let (kind, sig) = extract_crash_diagnostics(
            None,
            Some(benign_rt_off_log),
            None,
            Some(1),
            0,
            0,
        );
        assert_ne!(kind, "pso_fail", "benign LARP_HW_RT=0 warning must not classify as pso_fail");
        assert_ne!(sig, "pso_fail:compute");

        // Even an unprefixed RT-shader warning line with LARP_HW_RT=0 must not trigger pso_fail:compute
        let unprefixed_rt_log = "\
# switches: LARP_HW_RT=0
larp_gpu: CreateComputePipelineState failed for RTGI rayquery shader (continuing without RT)
";
        let (kind2, sig2) = extract_crash_diagnostics(
            None,
            Some(unprefixed_rt_log),
            None,
            Some(1),
            0,
            0,
        );
        assert_ne!(kind2, "pso_fail");
        assert_ne!(sig2, "pso_fail:compute");

        // Real fatal compute PSO failure MUST still classify accurately
        let real_compute_pso_crash = "\
INFO larp_gpu::host: starting
ERROR larp_gpu::pipeline: CreateComputePipelineState failed with 0x80070057 for skinning PSO
";
        let (kind3, sig3) = extract_crash_diagnostics(
            None,
            Some(real_compute_pso_crash),
            None,
            Some(1),
            0,
            0,
        );
        assert_eq!((kind3.as_str(), sig3.as_str()), ("pso_fail", "pso_fail:compute"));
    }
}
