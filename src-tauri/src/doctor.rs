use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{bail, Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::config::{
    default_cache_dir_for_version, is_minivi_v2_version, victory_home_dir, LauncherConfig,
    SILENT_RESTART_EXIT_CODE,
};
use crate::hardware::{GpuVendor, HardwareInfo};
use crate::logs::read_log_for_analysis;
use crate::mods::{has_parent_traversal, is_symlink_or_reparse_point};
use crate::preflight::query_windows_commit_headroom;
use crate::sanitizer::{sanitize_text, SanitizeContext};

pub const DOCTOR_SCHEMA_VERSION: u32 = 1;

/// Minimum free space (GB) on the cache drive before warning about `MXS-102`.
pub const LOW_DISK_WARNING_GB: f64 = 15.0;

/// Commit headroom (MiB) reported in a log below which `MXS-101` is triggered.
pub const LOW_COMMIT_HEADROOM_MIB: u64 = 2048;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DoctorReport {
    pub schema_version: u32,
    pub generated_at: String,
    pub log_file: String,
    pub exit_code: Option<i32>,
    pub build_version: Option<String>,
    pub primary_code: String,
    pub severity: String, // "error" | "warning" | "info"
    pub title: String,
    pub summary: String,
    pub likely_causes: Vec<String>,
    pub fix_steps: Vec<String>,
    pub quick_actions: Vec<String>,
    pub evidence_lines: Vec<String>,
    pub secondary_codes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DoctorBadge {
    pub code: String,
    pub title: String,
    pub severity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HostContext {
    pub cache_drive_free_gb: Option<f64>,
    pub total_ram_mb: u64,
    pub gpu_name: String,
    pub gpu_vram_mb: u64,
    pub gpu_vendor: String,
    pub commit_available_gb: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StaleCacheCleanResult {
    pub cache_dir: String,
    pub freed_bytes: u64,
    pub freed_mb: f64,
    pub removed_paths: Vec<String>,
    pub preserved_files: Vec<String>,
}

fn explicit_mxs_tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\[(MXS-\d{3})\]").expect("valid mxs tag regex"))
}

fn commit_headroom_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)commit_headroom_mib\s*[:=]\s*(\d+)").expect("valid commit headroom regex")
    })
}

fn build_version_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\bversion\s*=\s*(v[0-9A-Za-z._-]+)").expect("valid version regex")
    })
}

/// Queries free disk space (in GiB) on the volume containing `path` via Windows `GetDiskFreeSpaceExW`.
#[cfg(windows)]
pub fn query_free_disk_space_gb(path: &Path) -> Option<f64> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            lp_directory_name: *const u16,
            lp_free_bytes_available_to_caller: *mut u64,
            lp_total_number_of_bytes: *mut u64,
            lp_total_number_of_free_bytes: *mut u64,
        ) -> i32;
    }

    // Walk up to an existing ancestor directory if the cache directory hasn't been created yet.
    let mut probe = path.to_path_buf();
    while !probe.exists() {
        if !probe.pop() {
            break;
        }
    }
    let query_path = if probe.as_os_str().is_empty() {
        PathBuf::from(r"C:\")
    } else {
        probe
    };

    let wide: Vec<u16> = query_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut avail: u64 = 0;
    let mut total: u64 = 0;
    let mut total_free: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut total_free)
    };
    if ok == 0 {
        return None;
    }
    Some((avail as f64) / (1024.0 * 1024.0 * 1024.0))
}

#[cfg(not(windows))]
pub fn query_free_disk_space_gb(_path: &Path) -> Option<f64> {
    None
}

/// Resolves the active cache directory for the current config (honoring custom `cache_dir` override
/// or `%LOCALAPPDATA%\larp\cache` on MiniXS v2.0+).
pub fn resolve_active_cache_dir(cfg: &LauncherConfig) -> PathBuf {
    if let Some(custom) = cfg
        .launch_settings
        .cache_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return PathBuf::from(custom);
    }
    let is_v2 = cfg
        .active_build()
        .map(|b| is_minivi_v2_version(Some(&b.version)))
        .unwrap_or(true);
    default_cache_dir_for_version(&victory_home_dir(), is_v2)
}

pub fn build_live_host_context(hw: &HardwareInfo, cache_dir: &Path) -> HostContext {
    let vendor = match hw.gpu.vendor {
        GpuVendor::Nvidia => "nvidia",
        GpuVendor::Amd => "amd",
        GpuVendor::Intel => "intel",
        GpuVendor::Unknown => "unknown",
    };
    HostContext {
        cache_drive_free_gb: query_free_disk_space_gb(cache_dir),
        total_ram_mb: hw.system_ram_mb,
        gpu_name: hw.gpu.name.clone(),
        gpu_vram_mb: hw.gpu.vram_mb,
        gpu_vendor: vendor.to_owned(),
        commit_available_gb: query_windows_commit_headroom().map(|c| c.available_gb()),
    }
}

/// Returns the canonical sidecar path (`<log_path>.doctor.json`) right beside a log file.
pub fn sidecar_path_for_log(log_path: &Path) -> PathBuf {
    let mut os = log_path.as_os_str().to_os_string();
    os.push(".doctor.json");
    PathBuf::from(os)
}

/// Reads a cached `<log_path>.doctor.json` sidecar if it exists and parses cleanly.
pub fn read_cached_doctor_report(log_path: &Path) -> Option<DoctorReport> {
    let sidecar = sidecar_path_for_log(log_path);
    if !sidecar.is_file() || is_symlink_or_reparse_point(&sidecar) {
        return None;
    }
    let raw = std::fs::read_to_string(&sidecar).ok()?;
    serde_json::from_str::<DoctorReport>(&raw).ok()
}

/// Reads a compact `DoctorBadge` from `<log_path>.doctor.json` if present.
pub fn read_doctor_badge(log_path: &Path) -> Option<DoctorBadge> {
    let report = read_cached_doctor_report(log_path)?;
    Some(DoctorBadge {
        code: report.primary_code,
        title: report.title,
        severity: report.severity,
    })
}

/// Persists a sanitized `DoctorReport` to `<log_path>.doctor.json`.
pub fn write_doctor_sidecar(
    log_path: &Path,
    report: &DoctorReport,
    sanitize_ctx: &SanitizeContext,
) -> Result<PathBuf> {
    if has_parent_traversal(log_path) || is_symlink_or_reparse_point(log_path) {
        bail!("Refusing to write doctor sidecar for unsafe log path.");
    }
    let sanitized = sanitize_doctor_report(report, sanitize_ctx);
    let sidecar = sidecar_path_for_log(log_path);
    let json = serde_json::to_string_pretty(&sanitized)
        .context("serializing DoctorReport to JSON")?;
    std::fs::write(&sidecar, json)
        .with_context(|| format!("writing doctor sidecar {}", sidecar.display()))?;
    Ok(sidecar)
}

pub fn sanitize_doctor_report(report: &DoctorReport, ctx: &SanitizeContext) -> DoctorReport {
    let clean = |s: &str| sanitize_text(s, ctx);
    let file_only = Path::new(&report.log_file)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| report.log_file.clone());
    DoctorReport {
        schema_version: report.schema_version,
        generated_at: report.generated_at.clone(),
        log_file: clean(&file_only),
        exit_code: report.exit_code,
        build_version: report.build_version.clone(),
        primary_code: report.primary_code.clone(),
        severity: report.severity.clone(),
        title: clean(&report.title),
        summary: clean(&report.summary),
        likely_causes: report.likely_causes.iter().map(|s| clean(s)).collect(),
        fix_steps: report.fix_steps.iter().map(|s| clean(s)).collect(),
        quick_actions: report.quick_actions.clone(),
        evidence_lines: report.evidence_lines.iter().map(|s| clean(s)).collect(),
        secondary_codes: report.secondary_codes.clone(),
    }
}

/// Windows `STATUS_CONTROL_C_EXIT` (`0xC000013A`, user closed console / Ctrl+C / window close).
pub const EXIT_STATUS_CONTROL_C: i32 = -1073741510;

/// Windows `DBG_TERMINATE_PROCESS` (`0x40010004`, debugger/host user termination).
pub const EXIT_DBG_TERMINATE_PROCESS: i32 = 1073807364;

/// Returns `true` for Windows exit codes that indicate normal user termination rather than a crash.
pub fn is_user_termination_exit_code(exit_code: Option<i32>) -> bool {
    matches!(
        exit_code,
        Some(EXIT_STATUS_CONTROL_C) | Some(EXIT_DBG_TERMINATE_PROCESS)
    )
}

pub fn is_abnormal_exit(exit_code: Option<i32>) -> bool {
    match exit_code {
        None | Some(0) | Some(SILENT_RESTART_EXIT_CODE) => false,
        code if is_user_termination_exit_code(code) => false,
        Some(_) => true,
    }
}

fn is_rdna4_gpu(gpu_name: &str) -> bool {
    let lower = gpu_name.to_ascii_lowercase();
    lower.contains("rx 90") || lower.contains("rx 9") || lower.contains("rdna 4") || lower.contains("rdna4")
}

struct RuleMatch {
    code: String,
    priority: u16,
    severity: &'static str,
    evidence: Vec<String>,
}

fn push_evidence(target: &mut Vec<String>, line: &str) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }
    let clipped = if trimmed.len() > 260 {
        format!("{}...", &trimmed[..260])
    } else {
        trimmed.to_owned()
    };
    if target.len() < 8 && !target.iter().any(|e| e == &clipped) {
        target.push(clipped);
    }
}

fn rule_priority(code: &str) -> u16 {
    match code {
        "MXS-101" => 10,
        "MXS-103" => 15,
        "MXS-104" => 18,
        "MXS-102" => 20,
        "MXS-201" => 30,
        "MXS-202" => 40,
        "MXS-203" => 50,
        "MXS-303" => 55,
        "MXS-301" => 60,
        "MXS-302" => 70,
        "MXS-401" => 80,
        "MXS-402" => 90,
        "MXS-502" => 92,
        "MXS-501" => 100,
        _ => 95, // Unknown future [MXS-XXX] tag beats generic MXS-501 fallback
    }
}

/// Returns `true` for launcher wrapper / banner lines that should never be reported as the
/// game's actual failure reason in fallback diagnostics.
fn is_launcher_wrapper_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("[launcher]")
        || lower.starts_with("=== ")
        || lower.starts_with("--- ")
        || (lower.contains("exited with code") && lower.contains("[launcher]"))
}

/// Extracts real error / cause / panic lines from `log_text`, skipping `[launcher]` wrapper lines.
/// Falls back to the last non-`[launcher]` log line only if no explicit error markers exist.
fn extract_fallback_error_lines(log_text: &str, exit_code: i32) -> Vec<String> {
    let lines: Vec<&str> = log_text.lines().collect();
    let mut selected: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();
        if is_launcher_wrapper_line(trimmed) {
            i += 1;
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let is_error_line = lower.starts_with("error:")
            || lower.contains(" error:")
            || lower.contains("[error]")
            || lower.starts_with("error ")
            || lower.starts_with("caused by:")
            || lower.contains("caused by:")
            || lower.contains("panicked at")
            || lower.contains("panic:")
            || lower.contains("fatal error")
            || lower.contains("[fatal]");
        if is_error_line {
            push_evidence(&mut selected, trimmed);
            // If this is an anyhow `Caused by:` header, also include the immediately following
            // indented detail line(s) so the real cause is never lost.
            if lower.starts_with("caused by:") || lower.ends_with("caused by:") {
                let mut j = i + 1;
                while j < lines.len() && j <= i + 3 {
                    let next = lines[j];
                    let next_trim = next.trim();
                    if is_launcher_wrapper_line(next_trim) {
                        break;
                    }
                    if next.starts_with(' ') || next.starts_with('\t') {
                        push_evidence(&mut selected, next_trim);
                        j += 1;
                    } else {
                        break;
                    }
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }

    if !selected.is_empty() {
        // Keep the most recent up to 5 error/cause lines in chronological order.
        if selected.len() > 5 {
            selected = selected.split_off(selected.len() - 5);
        }
        return selected;
    }

    if let Some(last_real) = lines
        .iter()
        .rev()
        .map(|l| l.trim())
        .find(|l| !is_launcher_wrapper_line(l))
    {
        return vec![format!("Last log line before exit ({exit_code}): {last_real}")];
    }

    vec![format!("MiniXS exited unexpectedly with code {exit_code}.")]
}

/// Core priority-ordered diagnostic analyzer.
///
/// Root causes strictly outrank downstream cascades — in particular `MXS-101` (Windows pagefile /
/// virtual commit exhaustion) ALWAYS takes priority over downstream `MXS-401` (`dstorage`) or
/// `MXS-203` (`nvwgf2umx.dll`) crashes so players fix the real cause first.
pub fn diagnose_log_content(
    log_text: &str,
    log_file_name: &str,
    exit_code: Option<i32>,
    build_version: Option<&str>,
    host: &HostContext,
    sanitize_ctx: &SanitizeContext,
) -> DoctorReport {
    let detected_version = build_version
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            log_text
                .lines()
                .take(40)
                .find_map(|l| build_version_re().captures(l).map(|c| c[1].to_owned()))
        });

    let mut matches: Vec<RuleMatch> = Vec::new();
    let add_match = |matches: &mut Vec<RuleMatch>, code: &str, severity: &'static str, line: Option<&str>| {
        let upper = code.to_ascii_uppercase();
        if let Some(existing) = matches.iter_mut().find(|m| m.code == upper) {
            if severity == "error" {
                existing.severity = "error";
            }
            if let Some(l) = line {
                push_evidence(&mut existing.evidence, l);
            }
            return;
        }
        let mut evidence = Vec::new();
        if let Some(l) = line {
            push_evidence(&mut evidence, l);
        }
        matches.push(RuleMatch {
            priority: rule_priority(&upper),
            code: upper,
            severity,
            evidence,
        });
    };

    let abnormal_exit = is_abnormal_exit(exit_code);

    // Exit-code-level checks (catches instant crashes before MiniXS writes any log line)
    if exit_code == Some(-1073741515) {
        add_match(
            &mut matches,
            "MXS-104",
            "error",
            Some("Process exited with Windows code -1073741515 (0xC0000135 STATUS_DLL_NOT_FOUND)."),
        );
    }

    let mut saw_opening_session_log_in: Option<String> = None;
    let mut saw_os_error_183: Option<String> = None;

    for line in log_text.lines() {
        let lower = line.to_ascii_lowercase();

        // 0. Explicit `[MXS-XXX]` tags emitted directly by MiniXS builds
        for cap in explicit_mxs_tag_re().captures_iter(line) {
            let tag = cap[1].to_ascii_uppercase();
            add_match(&mut matches, &tag, "error", Some(line));
        }

        // MXS-103: %LOCALAPPDATA%\victory path collision (os error 183) or curl (23) write error
        let is_open_log_line = lower.contains("opening session log in");
        let is_err_183_line = lower.contains("os error 183")
            || lower.contains("cannot create a file when that file already exists");
        if is_open_log_line && saw_opening_session_log_in.is_none() {
            saw_opening_session_log_in = Some(line.to_owned());
        }
        if is_err_183_line && saw_os_error_183.is_none() {
            saw_os_error_183 = Some(line.to_owned());
        }
        if (is_open_log_line && is_err_183_line)
            || (lower.contains("curl: (23)") && lower.contains("error on write"))
            || lower.contains("curl: (23) client returned error on write")
        {
            add_match(&mut matches, "MXS-103", "error", Some(line));
        }

        // MXS-101: Windows pagefile / virtual commit exhaustion
        let low_commit_tag = commit_headroom_re()
            .captures(line)
            .and_then(|c| c[1].parse::<u64>().ok())
            .is_some_and(|mib| mib <= LOW_COMMIT_HEADROOM_MIB);
        if lower.contains("os error 1455")
            || lower.contains("paging file is too small")
            || lower.contains("commit charge")
            || lower.contains("virtual memory exhausted")
            || low_commit_tag
        {
            add_match(&mut matches, "MXS-101", "error", Some(line));
        }

        // MXS-102: Disk full / cache drive out of space
        if lower.contains("os error 112")
            || lower.contains("not enough space on the disk")
            || lower.contains("no space left on device")
            || lower.contains("disk full")
        {
            add_match(&mut matches, "MXS-102", "error", Some(line));
        }

        // MXS-201: Out of VRAM
        if lower.contains("0x8007000e")
            || lower.contains("e_outofmemory")
            || lower.contains("no room in the card's budget")
            || lower.contains("lack of room")
            || lower.contains("no_room")
            || lower.contains("out of video memory")
            || lower.contains("vram budget exceeded")
        {
            add_match(&mut matches, "MXS-201", "error", Some(line));
        }

        // MXS-202: GPU Driver Reset / TDR
        if lower.contains("0x887a0005")
            || lower.contains("0x887a0006")
            || lower.contains("0x887a0007")
            || lower.contains("device_removed")
            || lower.contains("device_hung")
            || lower.contains("device_reset")
            || lower.contains("dxgi_error_device_removed")
            || lower.contains("dxgi_error_device_hung")
            || lower.contains("dxgi_error_device_reset")
        {
            add_match(&mut matches, "MXS-202", "error", Some(line));
        }

        // MXS-203: GPU Driver Crash (access violation / faulting module inside vendor driver DLL)
        let has_driver_dll = lower.contains("nvwgf2umx.dll")
            || lower.contains("amdxc64.dll")
            || lower.contains("igd12um")
            || lower.contains("igd12umd64.dll");
        let has_crash_marker = lower.contains("access violation")
            || lower.contains("0xc0000005")
            || lower.contains("exception")
            || lower.contains("faulting module")
            || lower.contains("crash")
            || lower.contains("fault");
        if has_driver_dll && (has_crash_marker || abnormal_exit) {
            add_match(&mut matches, "MXS-203", "error", Some(line));
        }

        // MXS-104: Antivirus / Windows Permissions / Missing System DLL
        if lower.contains("os error 5")
            || lower.contains("access is denied")
            || lower.contains("os error 225")
            || lower.contains("contains a virus or potentially unwanted software")
            || lower.contains("0xc0000135")
            || lower.contains("-1073741515")
            || lower.contains("status_dll_not_found")
        {
            add_match(&mut matches, "MXS-104", "error", Some(line));
        }

        // MXS-303: Wrong, Modified, or Corrupted Game Executable
        let mentions_title_exe_target = lower.contains(".exe")
            || lower.contains("game_scarlett")
            || lower.contains("title")
            || lower.contains("executable")
            || lower.contains("pe image")
            || lower.contains("americaslauncher");
        if lower.contains("no table of the pieces' functions for this build")
            || (lower.contains("no table of the pieces") && lower.contains("for this build"))
            || lower.contains("not a valid pe")
            || lower.contains("invalid pe")
            || (mentions_title_exe_target
                && !lower.contains("os error 1455")
                && !lower.contains("failed to map buffer")
                && (lower.contains("cannot open")
                    || lower.contains("failed to open")
                    || lower.contains("failed to map")))
        {
            add_match(&mut matches, "MXS-303", "error", Some(line));
        }

        // MXS-301: Missing D3D12 / Runtime DLL
        if lower.contains("the code execution cannot proceed because")
            || (lower.contains("d3d12core.dll")
                && (lower.contains("not found") || lower.contains("missing") || lower.contains("0x887e0003")))
        {
            add_match(&mut matches, "MXS-301", "error", Some(line));
        }

        // MXS-302: Upscaler / Frame Gen Runtime Issue (DLSS / FSR / XeSS)
        let fg_or_upscaler = lower.contains("dlss")
            || lower.contains("streamline")
            || lower.contains("sl.interposer")
            || lower.contains("fidelityfx")
            || lower.contains("amd_fidelityfx")
            || lower.contains("fsr")
            || lower.contains("xess")
            || lower.contains("libxess_fg")
            || lower.contains("libxell")
            || lower.contains("framegen")
            || lower.contains("frame gen")
            || lower.contains("--fg-type");
        let runtime_failure = lower.contains("failed to init")
            || lower.contains("init failed")
            || lower.contains("failed to load")
            || lower.contains("initialization failed")
            || lower.contains("could not load")
            || lower.contains("missing dll")
            || lower.contains("no nvidia files")
            || lower.contains("no amd fsr 3 files")
            || lower.contains("unsupported --fg-type");
        if fg_or_upscaler && runtime_failure {
            add_match(
                &mut matches,
                "MXS-302",
                if abnormal_exit || lower.contains("unsupported --fg-type") {
                    "error"
                } else {
                    "warning"
                },
                Some(line),
            );
        }

        // MXS-401: DirectStorage / Corrupted Game Files
        if lower.contains("dstorage: request failed")
            || (lower.contains("dstorage") && (lower.contains("failed") || lower.contains("corrupt")))
            || (lower.contains("directstorage") && lower.contains("failed"))
            || lower.contains("checksum mismatch")
        {
            add_match(&mut matches, "MXS-401", "error", Some(line));
        }

        // MXS-402: Unsupported GPU / Outdated Driver
        if lower.contains("sm66=false")
            || lower.contains("no hardware d3d12 adapter")
            || lower.contains("no suitable d3d12")
            || (lower.contains("shader model") && (lower.contains("6.6") || lower.contains("refused")))
            || (lower.contains("mesh shader") && lower.contains("unsupported"))
        {
            add_match(&mut matches, "MXS-402", "error", Some(line));
        }

        // MXS-502: In-Game Title Access Violation (`larp-image-*.dll+0x` or 0xC0000005 inside title image)
        let is_larp_image_fault = lower.contains("larp-image-")
            && (lower.contains(".dll+0x")
                || lower.contains("0xc0000005")
                || lower.contains("access violation")
                || lower.contains("exception"));
        let is_title_image_av = !has_driver_dll
            && (lower.contains("0xc0000005") || lower.contains("access violation"))
            && (lower.contains("larp-image")
                || lower.contains("title image")
                || lower.contains("game_scarlett")
                || lower.contains("guest image")
                || lower.contains("in-game"));
        if is_larp_image_fault || is_title_image_av {
            add_match(&mut matches, "MXS-502", "error", Some(line));
        }

        // MXS-501: Rust panic / generic internal crash
        if lower.contains("panicked at")
            || lower.contains("fatal error:")
            || lower.contains("0xc0000409")
            || lower.contains("0x80000003")
        {
            add_match(&mut matches, "MXS-501", "error", Some(line));
        }
    }

    // Multi-line MXS-103 match: `opening session log in` + `os error 183` across separate lines
    // (common in Rust/anyhow error chains).
    if let (Some(open_line), Some(err183_line)) = (
        saw_opening_session_log_in.as_deref(),
        saw_os_error_183.as_deref(),
    ) {
        add_match(&mut matches, "MXS-103", "error", Some(open_line));
        add_match(&mut matches, "MXS-103", "error", Some(err183_line));
    }

    // Live host checks:
    // - Low disk space on cache drive (< 15 GB)
    if let Some(free_gb) = host.cache_drive_free_gb {
        if free_gb < LOW_DISK_WARNING_GB {
            let sev = if abnormal_exit { "error" } else { "warning" };
            let note = format!(
                "Cache drive currently has only {free_gb:.1} GB free (recommended >= 15 GB)."
            );
            add_match(&mut matches, "MXS-102", sev, Some(&note));
        }
    }
    // - Critically low Windows commit headroom during a crash
    if abnormal_exit {
        if let Some(avail_gb) = host.commit_available_gb {
            if avail_gb < 2.0 {
                let note = format!(
                    "Live Windows commit headroom is critically low ({avail_gb:.1} GB available)."
                );
                add_match(&mut matches, "MXS-101", "error", Some(&note));
            }
        }
    }

    // Fallback MXS-501 if process exited abnormally with no specific match
    if matches.is_empty() && abnormal_exit {
        let code_val = exit_code.unwrap_or(-1);
        for line in extract_fallback_error_lines(log_text, code_val) {
            add_match(&mut matches, "MXS-501", "error", Some(&line));
        }
    }

    matches.sort_by_key(|m| m.priority);

    let generated_at = chrono::Utc::now().to_rfc3339();
    let base_report = if let Some(primary) = matches.first() {
        let secondary_codes: Vec<String> = matches
            .iter()
            .skip(1)
            .map(|m| m.code.clone())
            .collect();
        let mut evidence_lines = primary.evidence.clone();
        // Include up to 2 lines from secondary cascade matches for context
        for sec in matches.iter().skip(1) {
            if let Some(line) = sec.evidence.first() {
                if evidence_lines.len() < 10 && !evidence_lines.contains(line) {
                    evidence_lines.push(line.clone());
                }
            }
        }
        build_report_for_code(
            &primary.code,
            primary.severity,
            generated_at,
            log_file_name,
            exit_code,
            detected_version,
            host,
            evidence_lines,
            secondary_codes,
        )
    } else {
        DoctorReport {
            schema_version: DOCTOR_SCHEMA_VERSION,
            generated_at,
            log_file: log_file_name.to_owned(),
            exit_code,
            build_version: detected_version,
            primary_code: "MXS-000".to_owned(),
            severity: "info".to_owned(),
            title: "No Crash Detected".to_owned(),
            summary: "No crash signatures, OOM errors, or critical warnings were found in this log."
                .to_owned(),
            likely_causes: vec![],
            fix_steps: vec![
                "If you experienced an issue not captured in this log, click Send Log Report to share a sanitized copy for review."
                    .to_owned(),
            ],
            quick_actions: vec!["send_report".to_owned()],
            evidence_lines: vec![],
            secondary_codes: vec![],
        }
    };

    sanitize_doctor_report(&base_report, sanitize_ctx)
}

#[allow(clippy::too_many_arguments)]
fn build_report_for_code(
    code: &str,
    severity: &str,
    generated_at: String,
    log_file: &str,
    exit_code: Option<i32>,
    build_version: Option<String>,
    host: &HostContext,
    evidence_lines: Vec<String>,
    secondary_codes: Vec<String>,
) -> DoctorReport {
    let ram_gb = (host.total_ram_mb as f64 / 1024.0).round() as u64;
    let vram_gb = (host.gpu_vram_mb as f64 / 1024.0).round() as u64;
    let disk_note = host
        .cache_drive_free_gb
        .map(|gb| format!("{gb:.1} GB free on cache drive"))
        .unwrap_or_else(|| "cache drive free space unknown".to_owned());

    let (title, summary, likely_causes, fix_steps, quick_actions) = match code {
        "MXS-101" => (
            "Windows Pagefile / Commit Memory Exhausted",
            format!(
                "Windows ran out of virtual commit memory (os error 1455 / low commit headroom; {ram_gb} GB RAM, {disk_note}). When commit fills up during cold shader/pipeline builds, downstream DirectStorage or GPU driver crashes often follow — fixing commit memory resolves the root cause."
            ),
            vec![
                "Windows pagefile is too small or fixed-size, or C:\\ does not have enough free space to expand it.".to_owned(),
                "First-run shader/pipeline compilation temporarily spikes virtual commit usage.".to_owned(),
                "Browser tabs or background apps are holding large commit allocations alongside MiniXS.".to_owned(),
            ],
            vec![
                "Free up disk space on your C:\\ / cache drive (aim for at least 25–30 GB free).".to_owned(),
                "Click Clean Old Cache (Keep Pipeline List) below to delete stale shaders & pipelines\\blobs while keeping used-pipelines.txt.".to_owned(),
                "Set Windows Virtual Memory (Pagefile) to System Managed or a 24–32 GB manual size on an SSD, then reboot.".to_owned(),
                "After a cold pipeline build finishes, restart MiniXS once so gameplay starts with a clean commit footprint.".to_owned(),
            ],
            vec![
                "clean_stale_cache".to_owned(),
                "open_cache_folder".to_owned(),
                "send_report".to_owned(),
            ],
        ),
        "MXS-102" => (
            "Low Disk Space on Cache Drive",
            format!(
                "Your shader/pipeline cache drive is running critically low on free space ({disk_note}). MiniXS needs room to write compiled pipeline blobs and Windows needs room for the pagefile."
            ),
            vec![
                "Less than 15 GB of free disk space remains on the drive storing %LOCALAPPDATA%\\larp\\cache.".to_owned(),
                "Old shader/pipeline caches from previous MiniXS builds are consuming gigabytes of space.".to_owned(),
            ],
            vec![
                "Click Clean Old Cache (Keep Pipeline List) below to reclaim space safely while keeping used-pipelines.txt.".to_owned(),
                "Free at least 15–25 GB on C:\\, or move the Cache Folder in Settings -> Storage & Saves to another SSD.".to_owned(),
            ],
            vec!["clean_stale_cache".to_owned(), "open_cache_folder".to_owned()],
        ),
        "MXS-103" => (
            "AppData Folder Collision or Blocked Write (%LOCALAPPDATA%\\victory)",
            format!(
                "MiniXS could not create or write files under %LOCALAPPDATA%\\victory (file/folder collision os error 183 or curl (23) write error; {disk_note})."
            ),
            vec![
                "%LOCALAPPDATA%\\victory or %LOCALAPPDATA%\\victory\\logs is a stray file or broken symlink instead of a folder.".to_owned(),
                "C:\\ ran out of free disk space while writing session logs or downloading runtime files.".to_owned(),
                "Windows Security Controlled Folder Access or third-party antivirus blocked MiniXS / curl from writing to %LOCALAPPDATA%.".to_owned(),
            ],
            vec![
                "Open %LOCALAPPDATA% in File Explorer and check whether `victory` or `victory\\logs` is a stray file or broken symlink instead of a folder — rename or remove the stray file so MiniXS can create the folder cleanly.".to_owned(),
                "Verify your C:\\ drive has free disk space (at least 15–25 GB recommended).".to_owned(),
                "Check Windows Security -> Ransomware protection -> Controlled Folder Access and your antivirus Protection History to make sure MiniXS.exe and curl.exe are allowed to write.".to_owned(),
            ],
            vec![
                "open_cache_folder".to_owned(),
                "open_setup".to_owned(),
                "send_report".to_owned(),
            ],
        ),
        "MXS-104" => (
            "Antivirus / Windows Permissions / Missing System DLL",
            "Windows blocked access to a file, antivirus/Defender intervened, or a required system DLL could not be loaded (os error 5 / os error 225 / 0xC0000135)."
                .to_owned(),
            vec![
                "Windows Security (Defender) or third-party antivirus blocked or quarantined MiniXS.exe or a runtime DLL (os error 225 / 0xC0000135).".to_owned(),
                "Windows file permissions or Controlled Folder Access denied read/write access (os error 5: Access is denied).".to_owned(),
                "Visual C++ 2015–2022 Redistributable (x64) or D3D12 Agility SDK 1.620+ is missing.".to_owned(),
            ],
            vec![
                "Open Windows Security -> Protection History and restore any blocked or quarantined MiniXS / DLL files.".to_owned(),
                "Add a folder exclusion in Windows Security (Virus & threat protection -> Exclusions) for your MiniXS builds folder and game folder.".to_owned(),
                "If you hit Access is denied (os error 5), make sure your game folder is not inside a restricted system directory and check Controlled Folder Access.".to_owned(),
                "Open Setup & Health to install/repair D3D12 Agility SDK and verify Visual C++ 2015–2022 Redistributable (x64) is installed.".to_owned(),
            ],
            vec!["open_setup".to_owned(), "send_report".to_owned()],
        ),
        "MXS-201" => (
            "Out of Video Memory (VRAM)",
            format!(
                "Your GPU ({}, ~{vram_gb} GB VRAM) ran out of graphics memory budget (0x8007000E / E_OUTOFMEMORY / no room in budget).",
                host.gpu_name
            ),
            vec![
                "Resolution, Hardware Ray Tracing, or Frame Generation (+1.5–2 GB VRAM) exceeded available VRAM.".to_owned(),
                "Background apps (Chrome, Discord, OBS, wallpaper apps) reserved 1+ GB of VRAM.".to_owned(),
                "A manual --stream-budget override was set too high (keep Stream Budget on Auto on MiniXS v2.1+).".to_owned(),
            ],
            vec![
                "Click Switch to Safe Preset below (Series S mode, safe resolution, Auto Stream Budget).".to_owned(),
                "Disable Frame Generation (saves ~1.5–2 GB VRAM) and lower resolution or disable Hardware RT if on a 6–8 GB GPU.".to_owned(),
                "Close browsers/overlays using hardware acceleration and keep Stream Budget on Auto.".to_owned(),
            ],
            vec!["switch_safe_preset".to_owned(), "send_report".to_owned()],
        ),
        "MXS-202" => {
            let mut steps = vec![
                "Disable any GPU overclock/undervolt and close overlays (MSI Afterburner, RTSS, Discord, GeForce overlay).".to_owned(),
                "Update your GPU driver cleanly (NVIDIA users: 621.47+ recommended, clear %LOCALAPPDATA%\\NVIDIA\\DXCache, and apply Shader Heap Fix in Setup).".to_owned(),
            ];
            if host.gpu_vendor == "amd" || is_rdna4_gpu(&host.gpu_name) {
                steps.push(
                    "AMD RX 9000 (RDNA 4) / Radeon tip: use FSR 3.1 Frame Generation (avoid 720p + FSR) and update to the latest Adrenalin driver.".to_owned(),
                );
            }
            steps.push(
                "If crashes persist on 8 GB cards, try Switch to Safe Preset to reduce peak GPU/VRAM pressure.".to_owned(),
            );
            (
                "GPU Driver Reset / TDR (Device Removed)",
                format!(
                    "Windows reset the graphics driver on {} (DXGI_ERROR_DEVICE_REMOVED / HUNG / RESET).",
                    host.gpu_name
                ),
                vec![
                    "Unstable GPU overclock/undervolt or overlay hook caused a GPU timeout (TDR).".to_owned(),
                    "Outdated or corrupted GPU shader cache / driver (or default 512 MB NVIDIA shader heap).".to_owned(),
                    "Heavy transient VRAM/shader spike triggered a driver reset.".to_owned(),
                ],
                steps,
                vec![
                    "open_setup".to_owned(),
                    "switch_safe_preset".to_owned(),
                    "send_report".to_owned(),
                ],
            )
        }
        "MXS-203" => (
            "GPU Driver Crash",
            format!(
                "An access violation occurred inside your graphics driver DLL ({}) rather than MiniXS itself.",
                host.gpu_name
            ),
            vec![
                "Stale or corrupted shader/pipeline cache incompatible with your current driver version.".to_owned(),
                "Outdated graphics driver or third-party overlay/hook injecting into Direct3D 12.".to_owned(),
            ],
            vec![
                "Click Clean Old Cache (Keep Pipeline List) so pipelines rebuild cleanly against your current driver.".to_owned(),
                "Update (or clean-reinstall) your GPU driver and disable overlays (RTSS, Afterburner, ReShade, stray d3d12.dll).".to_owned(),
                "Verify D3D12 Agility SDK status in Setup & Health.".to_owned(),
            ],
            vec![
                "clean_stale_cache".to_owned(),
                "open_setup".to_owned(),
                "send_report".to_owned(),
            ],
        ),
        "MXS-301" => (
            "Missing DLL or Antivirus Quarantine",
            "Windows could not start MiniXS because a required DLL was missing or blocked (0xC0000135 / STATUS_DLL_NOT_FOUND)."
                .to_owned(),
            vec![
                "Windows Security or third-party antivirus quarantined MiniXS.exe or D3D12Core.dll.".to_owned(),
                "D3D12 Agility SDK 1.620+ or Visual C++ 2015–2022 Redistributable (x64) is missing.".to_owned(),
                "A stray d3d12.dll (e.g. ReShade/SpecialK) next to MiniXS.exe is conflicting with D3D12.".to_owned(),
            ],
            vec![
                "Open Windows Security -> Protection History and restore any quarantined MiniXS / D3D12 files.".to_owned(),
                "Open Setup & Health and click Install/Repair on D3D12 Agility SDK.".to_owned(),
                "Check the build folder for any stray d3d12.dll / dxgi.dll proxy and remove it.".to_owned(),
            ],
            vec!["open_setup".to_owned(), "send_report".to_owned()],
        ),
        "MXS-303" => (
            "Wrong, Modified, or Corrupted Game Executable",
            "MiniXS rejected or could not load the selected game executable. Make sure you selected a clean, unmodified game_scarlett_master.exe rather than AmericasLauncher.exe, a beta/bankrelease build, or a parent folder."
                .to_owned(),
            vec![
                "Selected an unrelated executable (such as AmericasLauncher.exe), a beta/bankrelease executable, or a parent folder instead of game_scarlett_master.exe.".to_owned(),
                "The game executable is modified, incomplete, or not a valid clean Xbox/GDK PE image.".to_owned(),
            ],
            vec![
                "Open Setup & Health -> Browse Game Folder... (or Pick Game .exe...) and select a clean, unmodified game_scarlett_master.exe.".to_owned(),
                "Do not pick AmericasLauncher.exe, beta, bankrelease, or a parent folder without game_scarlett_master.exe.".to_owned(),
                "If you already selected game_scarlett_master.exe, re-verify your game files for corruption or incomplete extraction.".to_owned(),
            ],
            vec!["open_setup".to_owned(), "send_report".to_owned()],
        ),
        "MXS-302" => {
            let is_unsupported_xess = evidence_lines.iter().any(|l| {
                let low = l.to_ascii_lowercase();
                low.contains("unsupported --fg-type") && low.contains("xess")
            });
            if is_unsupported_xess {
                (
                    "Intel XeSS Frame Gen Not Supported in This Build",
                    "Intel XeSS Frame Generation requires MiniXS v2.1.1-rc.4 or newer. Switch Frame Generation backend to Auto / DLSS / FSR, or update to the latest beta build."
                        .to_owned(),
                    vec![
                        "The active MiniXS build is older than v2.1.1-rc.4 and does not recognize --fg-type xess.".to_owned(),
                    ],
                    vec![
                        "Intel XeSS Frame Generation requires MiniXS v2.1.1-rc.4 or newer. Switch Frame Generation backend to Auto / DLSS / FSR, or update to the latest beta build.".to_owned(),
                        "In Settings -> Graphics, set Frame Generation Backend to Auto (or DLSS / FSR 3), or update MiniXS on the Play screen.".to_owned(),
                    ],
                    vec!["switch_safe_preset".to_owned(), "open_setup".to_owned()],
                )
            } else {
                (
                    "Upscaler / Frame Gen Runtime Issue",
                    "A DLSS, FSR 3, or Intel XeSS Frame Generation runtime library failed to initialize."
                        .to_owned(),
                    vec![
                        "Required SDK DLLs (NVIDIA Streamline, AMD FidelityFX, or Intel XeSS 3.0 libxess_fg.dll + libxell.dll) are missing or corrupt.".to_owned(),
                        "The selected Frame Gen backend is unsupported on your GPU (e.g. DLSS FG requires RTX 40/50; use Backend: Auto or FSR 3 / XeSS).".to_owned(),
                    ],
                    vec![
                        "Open Setup & Health to install or repair NVIDIA DLSS / AMD FSR 3 SDK DLLs (or drop XeSS SDK 3.0 DLLs into <exe>\\xess\\).".to_owned(),
                        "In Settings -> Graphics, set Frame Gen Backend to Auto (or turn Frame Generation Off to isolate).".to_owned(),
                    ],
                    vec!["open_setup".to_owned(), "switch_safe_preset".to_owned()],
                )
            }
        }
        "MXS-401" => (
            "DirectStorage / Corrupted Game Files",
            "DirectStorage reported a failed asset read (`dstorage: request failed`), which usually points to incomplete/corrupted game files or storage I/O errors."
                .to_owned(),
            vec![
                "Incomplete, corrupted, or modified files inside your game folder.".to_owned(),
                "Game folder is on a slow/failing external drive, network share, or antivirus blocked a read.".to_owned(),
            ],
            vec![
                "Verify your game folder is on a healthy local SSD and re-verify the integrity of your game files.".to_owned(),
                "Ensure antivirus / Controlled Folder Access is not blocking MiniXS from reading the game folder.".to_owned(),
                "Check Setup & Health to confirm your Game Folder path points to the root containing MicrosoftGame.config.".to_owned(),
            ],
            vec!["open_setup".to_owned(), "send_report".to_owned()],
        ),
        "MXS-402" => (
            "Unsupported GPU or Outdated D3D12 Driver",
            format!(
                "MiniXS could not find a Direct3D 12 hardware adapter supporting Shader Model 6.6 / required features on {}.",
                host.gpu_name
            ),
            vec![
                "Graphics driver is too old for D3D12 Shader Model 6.6 / Mesh Shaders (Feature Level 12_2).".to_owned(),
                "Windows selected an integrated GPU instead of your dedicated GPU, or D3D12 Agility SDK is missing.".to_owned(),
            ],
            vec![
                "Install the latest graphics driver from NVIDIA, AMD, or Intel.".to_owned(),
                "Open Setup & Health and install/repair D3D12 Agility SDK, and pick your dedicated GPU in Settings -> GPU Adapter.".to_owned(),
            ],
            vec!["open_setup".to_owned()],
        ),
        "MXS-502" => (
            "In-Game Title Access Violation",
            "The game title hit an access violation (0xC0000005) while running inside the translated title image (larp-image-*.dll) — this is an in-game runtime crash rather than a startup or launcher failure."
                .to_owned(),
            vec![
                "An in-game translation edge case or corrupted game asset triggered a memory fault inside the title image.".to_owned(),
                "An incompatible or outdated mod (.dll / .asi) in mods\\ destabilized game memory.".to_owned(),
                "System instability (RAM overclock/XMP, CPU undervolt, or GPU OC) caused a memory fault during gameplay.".to_owned(),
            ],
            vec![
                "If you have mods enabled, disable them in the Mods tab to check if the crash happens vanilla.".to_owned(),
                "Click Send Log Report (or Copy Doctor Summary) so the faulting address (larp-image-*.dll+0x...) can be investigated in #help-and-bugs.".to_owned(),
                "Check Play -> Updates & Builds for a newer MiniXS release, and verify your game files if it crashes in the same spot.".to_owned(),
            ],
            vec!["send_report".to_owned(), "open_setup".to_owned()],
        ),
        "MXS-501" => {
            let is_rust_panic = evidence_lines
                .iter()
                .any(|l| l.to_ascii_lowercase().contains("panicked at"));
            let code_suffix = exit_code
                .map(|c| format!(" (exit code {c})"))
                .unwrap_or_default();
            if is_rust_panic {
                (
                    "MiniXS Internal Crash",
                    format!("MiniXS hit an internal panic{code_suffix}."),
                    vec![
                        "Unhandled internal panic or bug in this MiniXS build.".to_owned(),
                        "Incompatible mod (.dll / .asi) in mods\\ or custom environment variable override.".to_owned(),
                    ],
                    vec![
                        "If you have mods installed, try disabling them in the Mods tab to test vanilla behavior.".to_owned(),
                        "Click Send Log Report (or Copy Doctor Summary) to share the sanitized crash details in #help-and-bugs.".to_owned(),
                        "Check Play -> Updates & Builds for a newer MiniXS build.".to_owned(),
                    ],
                    vec!["send_report".to_owned(), "open_cache_folder".to_owned()],
                )
            } else {
                (
                    "Unrecognized Exit (Needs Review)",
                    format!(
                        "MiniXS exited unexpectedly{code_suffix} without matching a known diagnostic rule. Check the extracted error line above or send a sanitized report for review."
                    ),
                    vec![
                        "An unrecognized startup/runtime error occurred before a known signature was logged.".to_owned(),
                        "Incompatible mod (.dll / .asi) in mods\\ or custom environment variable override.".to_owned(),
                    ],
                    vec![
                        "Review the Detected Error line at the top of this window for the exact reason MiniXS stopped.".to_owned(),
                        "If you have mods installed, try disabling them in the Mods tab to test vanilla behavior.".to_owned(),
                        "Click Send Log Report (or Copy Doctor Summary) to share the sanitized details in #help-and-bugs.".to_owned(),
                    ],
                    vec!["send_report".to_owned(), "open_cache_folder".to_owned()],
                )
            }
        }
        other => (
            "Diagnostic Code Reported by MiniXS",
            format!(
                "MiniXS emitted diagnostic tag [{other}] in the session log. Review the matched log lines below or share a sanitized report."
            ),
            vec![format!("Reported directly by MiniXS runtime ({other}).")],
            vec![
                "Inspect the matched log lines below for specific guidance from MiniXS.".to_owned(),
                "Click Copy Doctor Summary or Send Log Report to share with #help-and-bugs.".to_owned(),
            ],
            vec!["send_report".to_owned()],
        ),
    };

    DoctorReport {
        schema_version: DOCTOR_SCHEMA_VERSION,
        generated_at,
        log_file: log_file.to_owned(),
        exit_code,
        build_version,
        primary_code: code.to_owned(),
        severity: severity.to_owned(),
        title: title.to_owned(),
        summary,
        likely_causes,
        fix_steps,
        quick_actions,
        evidence_lines,
        secondary_codes,
    }
}

/// Diagnoses an existing log file on disk, returning its cached `<log>.doctor.json` sidecar if
/// `force_recheck == false` and a sidecar already exists, or running the analyzer and persisting
/// the sanitized sidecar otherwise.
pub fn diagnose_log_file(
    log_path: &Path,
    exit_code: Option<i32>,
    build_version: Option<&str>,
    host: &HostContext,
    sanitize_ctx: &SanitizeContext,
    force_recheck: bool,
) -> Result<DoctorReport> {
    if !force_recheck {
        if let Some(cached) = read_cached_doctor_report(log_path) {
            return Ok(cached);
        }
    }
    let content = read_log_for_analysis(log_path)
        .with_context(|| format!("reading log file {}", log_path.display()))?;
    let file_name = log_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "session.log".to_owned());
    let report = diagnose_log_content(
        &content,
        &file_name,
        exit_code,
        build_version,
        host,
        sanitize_ctx,
    );
    let _ = write_doctor_sidecar(log_path, &report, sanitize_ctx);
    Ok(report)
}

fn dir_size_bytes(path: &Path) -> u64 {
    if is_symlink_or_reparse_point(path) {
        return 0;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_file() {
        return meta.len();
    }
    if !meta.file_type().is_dir() {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        total = total.saturating_add(dir_size_bytes(&entry.path()));
    }
    total
}

/// Safely removes stale compiled shader/pipeline caches (`<cache_dir>\shaders` and
/// `<cache_dir>\pipelines\blobs` / `pipelines\blobs-*`) while strictly PRESERVING pipeline lists
/// (`used-pipelines.txt`, `quad-pipelines.txt`, `early-pipelines.txt`).
///
/// Refuses symlinks/NTFS junctions, `..` traversal, game roots, and OS/browser directories.
pub fn clear_stale_shader_cache_in(
    cache_dir: &Path,
    is_custom_override: bool,
) -> Result<StaleCacheCleanResult> {
    if has_parent_traversal(cache_dir) {
        bail!("Refusing cache path containing '..' traversal.");
    }
    if !cache_dir.exists() {
        return Ok(StaleCacheCleanResult {
            cache_dir: cache_dir.to_string_lossy().into_owned(),
            freed_bytes: 0,
            freed_mb: 0.0,
            removed_paths: Vec::new(),
            preserved_files: Vec::new(),
        });
    }
    if is_symlink_or_reparse_point(cache_dir) || !cache_dir.is_dir() {
        bail!("Refusing to clean non-directory or symlinked cache path.");
    }

    let canon = std::fs::canonicalize(cache_dir)
        .with_context(|| format!("resolving cache dir {}", cache_dir.display()))?;
    let Some(parent) = canon.parent() else {
        bail!("Refusing to clean filesystem root.");
    };
    if parent.parent().is_none() {
        bail!("Refusing to clean top-level directory.");
    }
    if canon.join("MicrosoftGame.Config").is_file() || canon.join("MicrosoftGame.config").is_file() {
        bail!("Refusing to clean a game install directory.");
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
            bail!("Refusing to clean protected system or browser directory.");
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
            bail!("Refusing to clean unexpected default cache directory.");
        }
    }

    let mut freed_bytes = 0u64;
    let mut removed_paths = Vec::new();
    let mut preserved_files = Vec::new();

    // 1. Delete `<cache_dir>\shaders` if present and not a symlink
    let shaders_dir = canon.join("shaders");
    if shaders_dir.is_dir() && !is_symlink_or_reparse_point(&shaders_dir) {
        let bytes = dir_size_bytes(&shaders_dir);
        std::fs::remove_dir_all(&shaders_dir)
            .with_context(|| format!("removing {}", shaders_dir.display()))?;
        freed_bytes = freed_bytes.saturating_add(bytes);
        removed_paths.push("shaders".to_owned());
    }

    // 2. Inside `<cache_dir>\pipelines`: delete `blobs` / `blobs-*` subdirs (and stale warm-manifest),
    //    while strictly preserving `used-pipelines.txt`, `quad-pipelines.txt`, and `early-pipelines.txt`.
    let pipelines_dir = canon.join("pipelines");
    if pipelines_dir.is_dir() && !is_symlink_or_reparse_point(&pipelines_dir) {
        if let Ok(entries) = std::fs::read_dir(&pipelines_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if is_symlink_or_reparse_point(&p) {
                    continue;
                }
                let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let lower = name.to_ascii_lowercase();
                if lower == "used-pipelines.txt"
                    || lower == "quad-pipelines.txt"
                    || lower == "early-pipelines.txt"
                {
                    preserved_files.push(format!("pipelines\\{name}"));
                    continue;
                }
                let is_blob_dir = p.is_dir() && (lower == "blobs" || lower.starts_with("blobs-"));
                let is_warm_manifest = p.is_file() && lower.starts_with("warm-manifest-");
                if is_blob_dir {
                    let bytes = dir_size_bytes(&p);
                    std::fs::remove_dir_all(&p)
                        .with_context(|| format!("removing {}", p.display()))?;
                    freed_bytes = freed_bytes.saturating_add(bytes);
                    removed_paths.push(format!("pipelines\\{name}"));
                } else if is_warm_manifest {
                    let bytes = dir_size_bytes(&p);
                    std::fs::remove_file(&p)
                        .with_context(|| format!("removing {}", p.display()))?;
                    freed_bytes = freed_bytes.saturating_add(bytes);
                    removed_paths.push(format!("pipelines\\{name}"));
                }
            }
        }
    }

    let freed_mb = ((freed_bytes as f64) / (1024.0 * 1024.0) * 10.0).round() / 10.0;
    Ok(StaleCacheCleanResult {
        cache_dir: cache_dir.to_string_lossy().into_owned(),
        freed_bytes,
        freed_mb,
        removed_paths,
        preserved_files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_host(free_gb: f64) -> HostContext {
        HostContext {
            cache_drive_free_gb: Some(free_gb),
            total_ram_mb: 16384,
            gpu_name: "NVIDIA GeForce RTX 4060 Ti".to_owned(),
            gpu_vram_mb: 8192,
            gpu_vendor: "nvidia".to_owned(),
            commit_available_gb: Some(12.0),
        }
    }

    fn sample_sanitize() -> SanitizeContext {
        SanitizeContext {
            title_dir: Some(r"D:\SecretGameDir".to_owned()),
            build_exe: None,
            cache_dir: None,
            data_dir: None,
            custom_terms: vec![],
            username: Some("SecretAlice".to_owned()),
            computer_name: None,
        }
    }

    #[test]
    fn mxs_101_takes_priority_over_downstream_dstorage_and_nvwgf2umx() {
        let log = "\
# version=v2.1.1-rc.4 console=series-x build=release
[INFO] commit_headroom_mib=512
[ERROR] failed to map buffer: The paging file is too small for this operation to complete. (os error 1455)
[ERROR] dstorage: request failed (hr=0x8007000e)
[FATAL] Access violation (0xC0000005) in nvwgf2umx.dll at C:\\Users\\SecretAlice\\AppData\\Local\\larp
";
        let report = diagnose_log_content(
            log,
            "minixs-play-2026-12-09.log",
            Some(-1073741819),
            Some("v2.1.1-rc.4"),
            &sample_host(40.0),
            &sample_sanitize(),
        );
        assert_eq!(report.primary_code, "MXS-101");
        assert_eq!(report.severity, "error");
        assert!(report.secondary_codes.contains(&"MXS-203".to_owned()));
        assert!(report.secondary_codes.contains(&"MXS-401".to_owned()));
        assert!(report.quick_actions.contains(&"clean_stale_cache".to_owned()));
        // Verify username sanitization on evidence lines
        assert!(
            report
                .evidence_lines
                .iter()
                .all(|l| !l.contains("SecretAlice")),
            "username leaked into doctor evidence: {:?}",
            report.evidence_lines
        );
    }

    #[test]
    fn diagnoses_mxs_201_out_of_vram() {
        let log = "[ERROR] CreateCommittedResource failed: 0x8007000E (E_OUTOFMEMORY) — no room in the card's budget";
        let report = diagnose_log_content(
            log,
            "minixs-play-vram.log",
            Some(1),
            Some("v2.1.0"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(report.primary_code, "MXS-201");
        assert_eq!(report.severity, "error");
        assert!(report.quick_actions.contains(&"switch_safe_preset".to_owned()));
    }

    #[test]
    fn diagnoses_mxs_202_device_removed_and_mentions_rdna4_fsr31() {
        let mut host = sample_host(50.0);
        host.gpu_name = "AMD Radeon RX 9070 XT".to_owned();
        host.gpu_vendor = "amd".to_owned();
        let log = "[ERROR] Present failed: DXGI_ERROR_DEVICE_REMOVED (0x887A0005)";
        let report = diagnose_log_content(
            log,
            "minixs-play-tdr.log",
            Some(1),
            Some("v2.1.0"),
            &host,
            &sample_sanitize(),
        );
        assert_eq!(report.primary_code, "MXS-202");
        assert!(report
            .fix_steps
            .iter()
            .any(|s| s.contains("FSR 3.1") && s.contains("RDNA 4")));
    }

    #[test]
    fn diagnoses_mxs_104_antivirus_permissions_and_missing_system_dll() {
        // 1. Exit code -1073741515 (0xC0000135) with empty log -> MXS-104
        let r_dll = diagnose_log_content(
            "",
            "minixs-play-dll.log",
            Some(-1073741515),
            Some("v2.1.1"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(r_dll.primary_code, "MXS-104");
        assert_eq!(r_dll.severity, "error");
        assert!(r_dll
            .fix_steps
            .iter()
            .any(|s| s.contains("Protection History")));

        // 2. os error 5 (Access is denied) -> MXS-104
        let r_perm = diagnose_log_content(
            "Error: opening game image\nCaused by:\n    Access is denied. (os error 5)\n",
            "minixs-play-perm.log",
            Some(1),
            Some("v2.1.1"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(r_perm.primary_code, "MXS-104");
        assert!(r_perm.fix_steps.iter().any(|s| s.contains("exclusion")));

        // 3. os error 225 (Defender/antivirus blocked) -> MXS-104
        let r_av = diagnose_log_content(
            "Error: failed to spawn helper: Operation did not complete successfully because the file contains a virus or potentially unwanted software. (os error 225)\n",
            "minixs-play-av.log",
            Some(1),
            Some("v2.1.1"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(r_av.primary_code, "MXS-104");

        // 4. D3D12Core.dll missing (without 0xC0000135) still classifies as MXS-301
        let r_d3d12 = diagnose_log_content(
            "Error: D3D12Core.dll missing (0x887E0003)\n",
            "minixs-play-d3d12.log",
            Some(1),
            Some("v2.1.1"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(r_d3d12.primary_code, "MXS-301");
    }

    #[test]
    fn diagnoses_mxs_501_panic_vs_unrecognized_exit_and_skips_launcher_wrapper_lines() {
        let panic_log = "thread 'main' panicked at 'index out of bounds: len is 0'";
        let r1 = diagnose_log_content(
            panic_log,
            "minixs-play-panic.log",
            Some(101),
            Some("v2.1.1"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(r1.primary_code, "MXS-501");
        assert_eq!(r1.title, "MiniXS Internal Crash");
        assert!(r1.quick_actions.contains(&"send_report".to_owned()));

        // Fallback log with `[launcher]` wrapper lines at bottom MUST skip them and extract the real Error/Caused by lines
        let wrapped_log = "\
[launcher] Starting MiniXS (v2.1.1)...
INFO initializing subsystem
Error: unexpected custom boot condition
Caused by:
    subsystem handshake returned invalid magic
[launcher] MiniXS (v2.1.1) exited with code 1
";
        let r2 = diagnose_log_content(
            wrapped_log,
            "minixs-play-unknown.log",
            Some(1),
            Some("v2.1.1"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(r2.primary_code, "MXS-501");
        assert_eq!(r2.title, "Unrecognized Exit (Needs Review)");
        assert!(
            r2.evidence_lines
                .iter()
                .all(|l| !l.contains("[launcher]")),
            "launcher wrapper line leaked into evidence: {:?}",
            r2.evidence_lines
        );
        assert!(
            r2.evidence_lines
                .iter()
                .any(|l| l.contains("unexpected custom boot condition")),
            "expected extracted Error: line, got: {:?}",
            r2.evidence_lines
        );
        assert!(
            r2.evidence_lines
                .iter()
                .any(|l| l.contains("subsystem handshake returned invalid magic")),
            "expected extracted Caused by detail line, got: {:?}",
            r2.evidence_lines
        );
    }

    #[test]
    fn diagnoses_mxs_303_wrong_or_corrupted_game_executable() {
        let log1 = "\
Error: no table of the pieces' functions for this build
[launcher] MiniXS (v2.1.1) exited with code 1
";
        let r1 = diagnose_log_content(
            log1,
            "minixs-play-badexe.log",
            Some(1),
            Some("v2.1.1"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(r1.primary_code, "MXS-303");
        assert!(r1
            .fix_steps
            .iter()
            .any(|s| s.contains("game_scarlett_master.exe")));
        assert!(r1
            .summary
            .contains("AmericasLauncher.exe"));

        let log2 = "Error: AmericasLauncher.exe is not a valid PE image\n";
        let r2 = diagnose_log_content(
            log2,
            "minixs-play-notpe.log",
            Some(1),
            Some("v2.1.1"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(r2.primary_code, "MXS-303");

        let log3 = "Error: failed to map game_scarlett_master.exe into memory\n";
        let r3 = diagnose_log_content(
            log3,
            "minixs-play-mapfail.log",
            Some(1),
            Some("v2.1.1"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(r3.primary_code, "MXS-303");
    }

    #[test]
    fn diagnoses_mxs_502_in_game_title_access_violation() {
        let log = "\
[ERROR] Unhandled exception 0xC0000005 (ACCESS_VIOLATION) at larp-image-7952987a.dll+0x1a4f208
[launcher] MiniXS (v2.1.1) exited with code -1073741819
";
        let report = diagnose_log_content(
            log,
            "minixs-play-ingame-av.log",
            Some(-1073741819),
            Some("v2.1.1"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(report.primary_code, "MXS-502");
        assert_eq!(report.title, "In-Game Title Access Violation");
        assert!(report.summary.contains("in-game runtime crash"));
    }

    #[test]
    fn recognizes_explicit_mxs_tag_and_persists_sanitized_sidecar() {
        let root = std::env::temp_dir().join(format!(
            "minixs-doctor-sidecar-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let log_path = root.join("minixs-play-2026-12-09.log");
        std::fs::write(
            &log_path,
            "[ERROR] [MXS-402] Adapter does not support SM 6.6 at C:\\Users\\SecretAlice\\bin\n",
        )
        .unwrap();

        let report = diagnose_log_file(
            &log_path,
            Some(1),
            Some("v2.1.1"),
            &sample_host(60.0),
            &sample_sanitize(),
            true,
        )
        .unwrap();
        assert_eq!(report.primary_code, "MXS-402");

        let sidecar = sidecar_path_for_log(&log_path);
        assert!(sidecar.is_file());
        let raw_sidecar = std::fs::read_to_string(&sidecar).unwrap();
        assert!(!raw_sidecar.contains("SecretAlice"));

        // Cached read + badge helper both load cleanly from sidecar
        let cached = read_cached_doctor_report(&log_path).unwrap();
        assert_eq!(cached.primary_code, "MXS-402");
        let badge = read_doctor_badge(&log_path).unwrap();
        assert_eq!(badge.code, "MXS-402");
        assert_eq!(badge.severity, "error");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clear_stale_shader_cache_deletes_shaders_and_blobs_but_keeps_pipeline_lists() {
        let root = std::env::temp_dir().join(format!(
            "minixs-doctor-cache-clean-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let larp_cache = root.join("larp").join("cache");
        let shaders_dir = larp_cache.join("shaders");
        let blobs_plain = larp_cache.join("pipelines").join("blobs");
        let blobs_ver = larp_cache.join("pipelines").join("blobs-windows-v1-test");
        std::fs::create_dir_all(&shaders_dir).unwrap();
        std::fs::create_dir_all(&blobs_plain).unwrap();
        std::fs::create_dir_all(&blobs_ver).unwrap();

        std::fs::write(shaders_dir.join("a.dxil"), vec![1u8; 4096]).unwrap();
        std::fs::write(blobs_plain.join("p1.bin"), vec![2u8; 8192]).unwrap();
        std::fs::write(blobs_ver.join("p2.bin"), vec![3u8; 16384]).unwrap();
        let used_list = larp_cache.join("pipelines").join("used-pipelines.txt");
        let quad_list = larp_cache.join("pipelines").join("quad-pipelines.txt");
        std::fs::write(&used_list, b"hash1\nhash2\n").unwrap();
        std::fs::write(&quad_list, b"quad1\n").unwrap();

        let res = clear_stale_shader_cache_in(&larp_cache, false).unwrap();
        assert_eq!(res.freed_bytes, 4096 + 8192 + 16384);
        assert!(!shaders_dir.exists());
        assert!(!blobs_plain.exists());
        assert!(!blobs_ver.exists());
        assert!(used_list.is_file());
        assert!(quad_list.is_file());
        assert_eq!(std::fs::read(&used_list).unwrap(), b"hash1\nhash2\n");
        assert_eq!(std::fs::read(&quad_list).unwrap(), b"quad1\n");
        assert_eq!(res.preserved_files.len(), 2);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn user_termination_exit_codes_never_trigger_mxs_501() {
        for code in [EXIT_STATUS_CONTROL_C, EXIT_DBG_TERMINATE_PROCESS] {
            let report = diagnose_log_content(
                "INFO starting session...\nINFO frame 1200\n",
                "minixs-play-user-close.log",
                Some(code),
                Some("v2.1.0"),
                &sample_host(50.0),
                &sample_sanitize(),
            );
            assert_eq!(
                report.primary_code, "MXS-000",
                "exit code {code} should not trigger MXS-501"
            );
            assert_eq!(report.severity, "info");
        }
    }

    #[test]
    fn unsupported_xess_fg_type_classifies_as_mxs_302_with_upgrade_guidance() {
        let log = "error: unsupported --fg-type 'xess' (expected auto, dlss, or fsr)\n";
        let report = diagnose_log_content(
            log,
            "minixs-play-xess-old.log",
            Some(2),
            Some("v2.1.0"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(report.primary_code, "MXS-302");
        assert_eq!(report.severity, "error");
        assert!(
            report.summary.contains("v2.1.1-rc.4"),
            "expected v2.1.1-rc.4 guidance in summary: {}",
            report.summary
        );
        assert!(report
            .fix_steps
            .iter()
            .any(|s| s.contains("v2.1.1-rc.4") && s.contains("Auto / DLSS / FSR")));
    }

    #[test]
    fn diagnoses_mxs_103_victory_file_collision_and_curl_write_error() {
        // 1. Multi-line anyhow chain: `opening session log in` + `os error 183`
        let collision_log = "\
Error: opening session log in C:\\Users\\SecretAlice\\AppData\\Local\\victory\\logs\\minixs-play.log
Caused by:
    Cannot create a file when that file already exists. (os error 183)
";
        let r1 = diagnose_log_content(
            collision_log,
            "minixs-play-collision.log",
            Some(1),
            Some("v2.1.1"),
            // Even with < 15 GB free on C:, the direct os error 183 collision stays primary
            &sample_host(10.0),
            &sample_sanitize(),
        );
        assert_eq!(r1.primary_code, "MXS-103");
        assert_eq!(r1.severity, "error");
        assert!(r1
            .fix_steps
            .iter()
            .any(|s| s.contains("victory") && s.contains("broken symlink")));
        assert!(r1
            .fix_steps
            .iter()
            .any(|s| s.contains("Controlled Folder Access")));
        assert!(r1.evidence_lines.iter().all(|l| !l.contains("SecretAlice")));

        // 2. curl (23) client returned ERROR on write
        let curl_log = "curl: (23) client returned ERROR on write of 16384 bytes\n";
        let r2 = diagnose_log_content(
            curl_log,
            "minixs-helper-curl.log",
            Some(23),
            Some("v2.1.1"),
            &sample_host(50.0),
            &sample_sanitize(),
        );
        assert_eq!(r2.primary_code, "MXS-103");
        assert_eq!(r2.severity, "error");
        assert!(r2
            .fix_steps
            .iter()
            .any(|s| s.contains("free disk space")));
    }
}
