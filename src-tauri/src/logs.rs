use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::config::{larp_home_dir, larp_home_for_runtime_home, victory_home_dir};

/// Minimum draw calls per window to count as an in-world gameplay window
/// (filters out loading screens and menus where draws < 500).
pub const MIN_IN_WORLD_DRAWS: u64 = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogFileSummary {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_epoch_secs: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doctor_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doctor_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doctor_severity: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogDiagnostic {
    pub id: String,
    pub severity: DiagnosticSeverity,
    pub title: String,
    pub explanation: String,
    pub suggestion: String,
    pub sample_line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogAnalysis {
    pub diagnostics: Vec<LogDiagnostic>,
    pub detected_fps_median: Option<f64>,
    pub detected_fps_avg: Option<f64>,
    pub detected_fps_min: Option<f64>,
    pub detected_fps_max: Option<f64>,
    pub fps_window_count: usize,
    pub skipped_low_draw_windows: usize,
    pub peak_vram_mb: Option<u64>,
    pub vram_budget_mb: Option<u64>,
    pub median_preparing_ms: Option<f64>,
    pub median_gpu_ms: Option<f64>,
    pub median_copyback_ms: Option<f64>,
    pub error_count: usize,
    pub warning_count: usize,
}

fn fps_window_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d{1,3}(?:\.\d{1,2})?)\s*fps,").expect("valid fps window regex")
    })
}

fn fps_legacy_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d{1,3}(?:\.\d{1,2})?)\s*fps\s*\(\d+(?:\.\d+)?\s*ms\)")
            .expect("valid legacy fps regex")
    })
}

fn draws_kv_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\bdraws\s*[:=]?\s*(\d+)\b").expect("valid draws kv regex"))
}

fn draws_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(\d+)\s+draws\b").expect("valid draws prefix regex"))
}

/// Real MiniVI structured memory telemetry (`host/telemetry.rs`):
/// `dedicated_mb=5315 budget_mb=15419 shared_mb=420 working_set_mb=8200`
fn vram_telemetry_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\bdedicated_mb\s*=\s*(\d+)\b[^\n]*\bbudget_mb\s*=\s*(\d+)\b")
            .expect("valid telemetry vram regex")
    })
}

/// Real MiniVI texture queue room telemetry (`host.rs`):
/// `the texture queue's room: 5315 MB in use - ... (90.0 % of a budget of 15419 MB): ...`
fn vram_texture_queue_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\btexture queue's room:\s*(\d+(?:\.\d+)?)\s*(mib|mb|gib|gb)\s+in\s+use\b[^\n]*?\bbudget\s+of\s+(\d+(?:\.\d+)?)\s*(mib|mb|gib|gb)\b",
        )
        .expect("valid texture queue vram regex")
    })
}

/// Real MiniVI periodic census (`copystat.rs`) & shadow buffer check (`shadow.rs`):
/// `the card: 9120 MB in use of a budget of 11400 MB`
/// `the card has 9120 MB in use of a budget of 11400 MB`
fn vram_card_census_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\bthe card(?::|\s+has)\s+(\d+(?:\.\d+)?)\s*(mib|mb|gib|gb)\s+in\s+use\s+of\s+a\s+budget\s+of\s+(\d+(?:\.\d+)?)\s*(mib|mb|gib|gb)\b",
        )
        .expect("valid card census vram regex")
    })
}

/// Real MiniVI video memory snapshot (`host.rs`):
/// `the card's own: budget 11400 MB, in use 9120 MB` (budget first, used second)
fn vram_card_own_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\bthe card's own:\s*budget\s+(\d+(?:\.\d+)?)\s*(mib|mb|gib|gb),\s*in\s+use\s+(\d+(?:\.\d+)?)\s*(mib|mb|gib|gb)\b",
        )
        .expect("valid card own vram regex")
    })
}

/// Real MiniVI budget change event (`host.rs`):
/// `changed the budget of the card's memory from 11242 MB to 10300 MB (frame 42); at the last look 8900 MB of the card's`
fn vram_budget_change_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\bchanged the budget of the card's memory from\s+\d+(?:\.\d+)?(?:\s*(?:mib|mb|gib|gb))?\s+to\s+(\d+(?:\.\d+)?)\s*(mib|mb|gib|gb)[^;\n]*;\s*at the last look\s+(\d+(?:\.\d+)?)\s*(mib|mb|gib|gb)\s+of the card's",
        )
        .expect("valid budget change vram regex")
    })
}

fn vram_slash_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\bvram\s*[:=]?\s*(\d+(?:\.\d+)?)\s*(mib|mb|gib|gb)?\s*/\s*(\d+(?:\.\d+)?)\s*(mib|mb|gib|gb)\b",
        )
        .expect("valid vram slash regex")
    })
}

fn vram_before_label_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(\d+(?:\.\d+)?)\s*(mib|mb|gib|gb)?\s*/\s*(\d+(?:\.\d+)?)\s*(mib|mb|gib|gb)\s+vram\b",
        )
        .expect("valid vram before label regex")
    })
}

fn timing_preparing_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(?:\bpreparing\s*[:=]?\s*(\d+(?:\.\d+)?)\s*ms\b|\b(\d+(?:\.\d+)?)\s*(?:ms\s+)?preparing\b)",
        )
        .expect("valid preparing regex")
    })
}

fn timing_gpu_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(?:\bgpu\s*[:=]?\s*(\d+(?:\.\d+)?)\s*ms\b|\b(\d+(?:\.\d+)?)\s*ms\s+(?:on\s+the\s+)?gpu\b|\b(\d+(?:\.\d+)?)\s+on\s+the\s+gpu\b)",
        )
        .expect("valid gpu timing regex")
    })
}

fn timing_copyback_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(?:\bcopy(?:ing)?[\-_ ]?back\s*[:=]?\s*(\d+(?:\.\d+)?)\s*ms\b|\b(\d+(?:\.\d+)?)\s*(?:ms\s+)?copy(?:ing)?[\-_ ]?back\b)",
        )
        .expect("valid copyback regex")
    })
}

fn no_room_nonzero_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\bno_room\s*[:=]\s*([1-9]\d*)\b").expect("valid no_room regex")
    })
}

fn lack_of_room_nonzero_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\bfor lack of room:\s*([1-9]\d*)\b").expect("valid lack of room regex")
    })
}

fn is_oom_or_device_removed_line(lower: &str) -> bool {
    lower.contains("dxgi_error_device_removed")
        || lower.contains("dxgi_error_device_hung")
        || lower.contains("device_removed")
        || lower.contains("device_hung")
        || lower.contains("e_outofmemory")
        || lower.contains("outofmemory")
        || lower.contains("out of video memory")
        || lower.contains("out of memory")
        || lower.contains("out-of-vram")
        || lower.contains("0x8007000e")
        || lower.contains("0x887a0005")
        || lower.contains("0x887a0006")
        || lower.contains("0x887a0007")
}

fn is_no_room_line(line: &str, lower: &str) -> bool {
    no_room_nonzero_re().is_match(line)
        || lack_of_room_nonzero_re().is_match(line)
        || lower.contains("no room in the card's budget")
        || (lower.contains("no_room")
            && !lower.contains("no_room=0")
            && !lower.contains("no_room = 0")
            && !lower.contains("no_room: 0"))
}

fn is_dll_not_found_exit_line(lower: &str) -> bool {
    lower.contains("-1073741515")
        || lower.contains("0xc0000135")
        || lower.contains("status_dll_not_found")
}

fn is_crash_line(lower: &str) -> bool {
    lower.contains("0xc0000005")
        || lower.contains("0xc0000094")
        || lower.contains("access violation")
        || lower.contains("exception_access_violation")
        || lower.contains("panicked at")
        || lower.contains("unhandled exception")
        || lower.contains("crashes.log")
}

fn extract_draws(line: &str) -> Option<u64> {
    if let Some(c) = draws_kv_re().captures(line) {
        return c[1].parse::<u64>().ok();
    }
    if let Some(c) = draws_prefix_re().captures(line) {
        return c[1].parse::<u64>().ok();
    }
    None
}

/// Plausibility bounds for GPU VRAM usage & DXGI budget (MiB).
/// Rejects corrupted/unitless counters or mis-scaled numbers (e.g. `205840 / 6688 MiB`).
const MIN_PLAUSIBLE_VRAM_USED_MB: u64 = 16;
const MIN_PLAUSIBLE_VRAM_BUDGET_MB: u64 = 512;
const MAX_PLAUSIBLE_VRAM_MB: u64 = 131_072; // 128 GiB

fn to_mb(val: f64, unit: Option<&str>, fallback_unit: Option<&str>) -> Option<u64> {
    if !val.is_finite() || val < 0.0 {
        return None;
    }
    let effective = unit.or(fallback_unit).unwrap_or("mb").to_ascii_lowercase();
    let mb = if effective == "gb" || effective == "gib" {
        // Never inherit GB onto a bare 3+ digit number (e.g. `201 / 6.5 GB` -> 205824 MiB).
        if unit.is_none() && val > 128.0 {
            return None;
        }
        (val * 1024.0).round()
    } else {
        val.round()
    };
    if !mb.is_finite() || mb < 0.0 || mb > MAX_PLAUSIBLE_VRAM_MB as f64 {
        return None;
    }
    Some(mb as u64)
}

fn is_plausible_vram_pair(used_mb: u64, bud_mb: u64) -> bool {
    (MIN_PLAUSIBLE_VRAM_BUDGET_MB..=MAX_PLAUSIBLE_VRAM_MB).contains(&bud_mb)
        && (MIN_PLAUSIBLE_VRAM_USED_MB..=MAX_PLAUSIBLE_VRAM_MB).contains(&used_mb)
        && used_mb <= bud_mb.saturating_mul(2)
}

pub(crate) fn extract_vram_pair(line: &str) -> Option<(u64, u64)> {
    // Structured MiniVI telemetry (`dedicated_mb=... budget_mb=...`)
    if let Some(c) = vram_telemetry_re().captures(line) {
        let used_mb = c.get(1)?.as_str().parse::<u64>().ok()?;
        let bud_mb = c.get(2)?.as_str().parse::<u64>().ok()?;
        if is_plausible_vram_pair(used_mb, bud_mb) {
            return Some((used_mb, bud_mb));
        }
    }

    // Patterns where (used, budget) appear in order
    for re in [
        vram_texture_queue_re(),
        vram_card_census_re(),
        vram_slash_re(),
        vram_before_label_re(),
    ] {
        if let Some(c) = re.captures(line) {
            let used_f = c.get(1)?.as_str().parse::<f64>().ok()?;
            let used_u = c.get(2).map(|m| m.as_str());
            let bud_f = c.get(3)?.as_str().parse::<f64>().ok()?;
            let bud_u = c.get(4).map(|m| m.as_str());
            let used_mb = to_mb(used_f, used_u, bud_u)?;
            let bud_mb = to_mb(bud_f, bud_u, used_u)?;
            if is_plausible_vram_pair(used_mb, bud_mb) {
                return Some((used_mb, bud_mb));
            }
        }
    }
    // Patterns where (budget, used) appear in reverse order
    for re in [vram_card_own_re(), vram_budget_change_re()] {
        if let Some(c) = re.captures(line) {
            let bud_f = c.get(1)?.as_str().parse::<f64>().ok()?;
            let bud_u = c.get(2).map(|m| m.as_str());
            let used_f = c.get(3)?.as_str().parse::<f64>().ok()?;
            let used_u = c.get(4).map(|m| m.as_str());
            let used_mb = to_mb(used_f, used_u, bud_u)?;
            let bud_mb = to_mb(bud_f, bud_u, used_u)?;
            if is_plausible_vram_pair(used_mb, bud_mb) {
                return Some((used_mb, bud_mb));
            }
        }
    }
    None
}

fn extract_timing_ms(re: &Regex, line: &str) -> Option<f64> {
    let c = re.captures(line)?;
    let raw = c.iter().skip(1).flatten().next()?.as_str();
    let val = raw.parse::<f64>().ok()?;
    (0.0..=10_000.0).contains(&val).then_some(val)
}

fn compute_median(samples: &mut [f64]) -> Option<f64> {
    if samples.is_empty() {
        return None;
    }
    samples.sort_by(|a, b| a.total_cmp(b));
    let mid = samples.len() / 2;
    let raw = if samples.len() % 2 == 1 {
        samples[mid]
    } else {
        (samples[mid - 1] + samples[mid]) / 2.0
    };
    Some((raw * 10.0).round() / 10.0)
}

/// Priority bucket for runtime log names:
/// 0 = `minixs-play-*.log` / `larp-play-*.log` / `minivi-play-*.log` (primary),
/// 1 = legacy `victory-play-*.log` / `victory-nvidia-play-*.log`, 2 = other `.log`.
fn log_name_priority(name: &str) -> u8 {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("minixs-play-")
        || lower.starts_with("larp-play-")
        || lower.starts_with("minivi-play-")
    {
        0
    } else if lower.starts_with("victory-play-")
        || lower.starts_with("victory-nvidia-play-")
        || lower.starts_with("victory-nvidia-")
        || lower.starts_with("play-")
    {
        1
    } else {
        2
    }
}

/// Lists log files inside BOTH `%LOCALAPPDATA%\larp` (MiniXS v2.0+) and `%LOCALAPPDATA%\victory`
/// (legacy v1), prioritizing `minixs-play-*.log` / `larp-play-*.log` / `minivi-play-*.log` first.
pub fn list_victory_logs() -> Vec<LogFileSummary> {
    let mut all = list_runtime_logs_under(&victory_home_dir());
    let larp_home = larp_home_dir();
    for dir in [larp_home.join("logs"), larp_home] {
        for item in list_victory_logs_in(&dir) {
            if !all.iter().any(|existing: &LogFileSummary| existing.path == item.path) {
                all.push(item);
            }
        }
    }
    all.sort_by(|a, b| {
        log_name_priority(&a.name)
            .cmp(&log_name_priority(&b.name))
            .then_with(|| b.modified_epoch_secs.cmp(&a.modified_epoch_secs))
            .then_with(|| b.name.cmp(&a.name))
    });
    all
}

pub fn list_runtime_logs_under(victory_home: &Path) -> Vec<LogFileSummary> {
    let mut scan_dirs = Vec::new();
    if let Some(sibling_larp) = larp_home_for_runtime_home(victory_home) {
        scan_dirs.push(sibling_larp.join("logs"));
        scan_dirs.push(sibling_larp);
    }
    scan_dirs.push(victory_home.join("logs"));
    scan_dirs.push(victory_home.to_path_buf());

    let mut all = Vec::new();
    for dir in scan_dirs {
        for item in list_victory_logs_in(&dir) {
            if !all.iter().any(|existing: &LogFileSummary| existing.path == item.path) {
                all.push(item);
            }
        }
    }
    all.sort_by(|a, b| {
        log_name_priority(&a.name)
            .cmp(&log_name_priority(&b.name))
            .then_with(|| b.modified_epoch_secs.cmp(&a.modified_epoch_secs))
            .then_with(|| b.name.cmp(&a.name))
    });
    all
}

pub fn list_victory_logs_in(logs_dir: &Path) -> Vec<LogFileSummary> {
    let Ok(entries) = std::fs::read_dir(logs_dir) else {
        return Vec::new();
    };
    let mut files: Vec<LogFileSummary> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if !path.is_file() {
                return None;
            }
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if ext != "log" {
                return None;
            }
            let meta = e.metadata().ok()?;
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let badge = crate::doctor::read_doctor_badge(&path);
            Some(LogFileSummary {
                name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                path: path.to_string_lossy().into_owned(),
                size_bytes: meta.len(),
                modified_epoch_secs: modified,
                doctor_code: badge.as_ref().map(|b| b.code.clone()),
                doctor_title: badge.as_ref().map(|b| b.title.clone()),
                doctor_severity: badge.as_ref().map(|b| b.severity.clone()),
            })
        })
        .collect();
    files.sort_by(|a, b| {
        log_name_priority(&a.name)
            .cmp(&log_name_priority(&b.name))
            .then_with(|| b.modified_epoch_secs.cmp(&a.modified_epoch_secs))
            .then_with(|| b.name.cmp(&a.name))
    });
    files
}

/// Reads the tail (up to `max_bytes`) of a log file safely as UTF-8.
pub fn read_log_tail(path: &Path, max_bytes: usize) -> anyhow::Result<String> {
    let bytes = std::fs::read(path)?;
    if bytes.len() <= max_bytes {
        return Ok(String::from_utf8_lossy(&bytes).into_owned());
    }
    let slice = &bytes[bytes.len() - max_bytes..];
    let text = String::from_utf8_lossy(slice);
    let aligned = text
        .find('\n')
        .map(|idx| &text[idx + 1..])
        .unwrap_or(&text);
    Ok(format!(
        "[... earlier log lines truncated for display; showing last {} KB ...]\n{}",
        max_bytes / 1024,
        aligned
    ))
}

/// Maximum bytes read from a single log file for full-session telemetry analysis (32 MiB).
pub const MAX_ANALYSIS_LOG_BYTES: usize = 32 * 1024 * 1024;

/// Reads a log file for full-session analysis (all `fps,` windows, VRAM peaks, timings),
/// falling back to the last 32 MiB only for extraordinarily huge files.
pub fn read_log_for_analysis(path: &Path) -> anyhow::Result<String> {
    read_log_tail(path, MAX_ANALYSIS_LOG_BYTES)
}

/// Returns the newest runtime log file path under `%LOCALAPPDATA%\victory`
/// (`minivi-play-*.log` preferred first, legacy `victory-play-*.log` as fallback).
pub fn newest_victory_log_path(victory_home: &Path) -> Option<PathBuf> {
    list_runtime_logs_under(victory_home)
        .into_iter()
        .next()
        .map(|f| PathBuf::from(f.path))
}

/// Finds the newest non-empty `crashes.log` written by `MiniVI` (checks `<data_dir>/*/crashes.log`,
/// `<data_dir>/crashes.log`, `<victory_home>/logs/crashes.log`, and `<victory_home>/crashes.log`).
pub fn find_latest_crashes_log(victory_home: &Path, data_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = vec![
        victory_home.join("logs").join("crashes.log"),
        victory_home.join("crashes.log"),
    ];
    if let Some(sibling_larp) = larp_home_for_runtime_home(victory_home) {
        candidates.push(sibling_larp.join("logs").join("crashes.log"));
        candidates.push(sibling_larp.join("crashes.log"));
    }

    let effective_data = data_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| victory_home.join("data"));
    candidates.push(effective_data.join("crashes.log"));
    if let Ok(entries) = std::fs::read_dir(&effective_data) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                candidates.push(path.join("crashes.log"));
            }
        }
    }

    candidates
        .into_iter()
        .filter_map(|p| {
            let meta = std::fs::metadata(&p).ok()?;
            if !meta.is_file() || meta.len() == 0 {
                return None;
            }
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            Some((modified, p))
        })
        .max_by_key(|(m, _)| *m)
        .map(|(_, p)| p)
}

fn parse_crash_record_unix_time(line: &str) -> Option<u64> {
    let trimmed = line.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower.strip_prefix("unix time ")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse::<u64>().ok()
}

/// Filters a MiniVI `crashes.log` (whose records start with `unix time <ts>, process <pid>`)
/// down to records occurring at or after `since_epoch_secs`.
/// If the file contains no `unix time <ts>` headers at all, returns the original text unchanged.
pub fn filter_crashes_log_since(crashes_text: &str, since_epoch_secs: u64) -> String {
    let mut saw_any_header = false;
    let mut current_included = false;
    let mut kept: Vec<&str> = Vec::new();

    for line in crashes_text.lines() {
        if let Some(ts) = parse_crash_record_unix_time(line) {
            saw_any_header = true;
            current_included = ts >= since_epoch_secs;
            if current_included {
                kept.push(line);
            }
        } else if saw_any_header && current_included {
            kept.push(line);
        }
    }

    if !saw_any_header {
        return crashes_text.to_owned();
    }
    kept.join("\n")
}

/// Extracts the local launch epoch seconds from a runtime log filename such as
/// `minivi-play-20261202-153000-1234.log` or `victory-play-20261202-153000.log`.
pub fn parse_log_filename_epoch_secs(path: &Path) -> Option<u64> {
    let name = path.file_name()?.to_str()?;
    static STAMP_RE: OnceLock<Regex> = OnceLock::new();
    let re = STAMP_RE
        .get_or_init(|| Regex::new(r"(\d{8})-(\d{6})").expect("valid log stamp regex"));
    let cap = re.captures(name)?;
    let combined = format!("{}-{}", &cap[1], &cap[2]);
    let naive = chrono::NaiveDateTime::parse_from_str(&combined, "%Y%m%d-%H%M%S").ok()?;
    use chrono::TimeZone;
    let local_dt = chrono::Local
        .from_local_datetime(&naive)
        .earliest()?;
    let secs = local_dt.timestamp();
    (secs >= 0).then_some(secs as u64)
}

/// Scans log text for plain-English error patterns, in-world FPS windows (skipping
/// loading/menu lines where `draws < 500`), peak VRAM vs budget, and median
/// `preparing` / `GPU` / `copyback` frame timings.
pub fn analyze_log(text: &str) -> LogAnalysis {
    let mut diagnostics: Vec<LogDiagnostic> = Vec::new();
    let mut seen_ids: Vec<&'static str> = Vec::new();
    let mut fps_samples: Vec<f64> = Vec::new();
    let mut legacy_fps_samples: Vec<f64> = Vec::new();
    let mut skipped_low_draw_windows = 0usize;
    let mut peak_vram: Option<(u64, u64)> = None;
    let mut preparing_samples: Vec<f64> = Vec::new();
    let mut gpu_samples: Vec<f64> = Vec::new();
    let mut copyback_samples: Vec<f64> = Vec::new();
    let mut error_count = 0usize;
    let mut warning_count = 0usize;

    let mut push_once = |id: &'static str,
                         severity: DiagnosticSeverity,
                         title: &str,
                         explanation: &str,
                         suggestion: &str,
                         sample: &str| {
        if !seen_ids.contains(&id) {
            seen_ids.push(id);
            diagnostics.push(LogDiagnostic {
                id: id.to_owned(),
                severity,
                title: title.to_owned(),
                explanation: explanation.to_owned(),
                suggestion: suggestion.to_owned(),
                sample_line: sample.trim().chars().take(240).collect(),
            });
        }
    };

    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        let is_oom_or_removed = is_oom_or_device_removed_line(&lower);
        let is_no_room = is_no_room_line(line, &lower);
        let is_dll_not_found_exit = is_dll_not_found_exit_line(&lower);
        let is_crash = is_crash_line(&lower);

        if lower.contains("error")
            || lower.contains("fatal")
            || lower.contains("panic")
            || is_oom_or_removed
            || is_no_room
            || is_dll_not_found_exit
            || is_crash
        {
            error_count += 1;
        } else if lower.contains("warn") {
            warning_count += 1;
        }

        // Peak VRAM vs budget (tracked across all lines)
        if let Some((used_mb, budget_mb)) = extract_vram_pair(line) {
            let replace = match peak_vram {
                Some((prev_used, _)) => used_mb > prev_used,
                None => true,
            };
            if replace {
                peak_vram = Some((used_mb, budget_mb));
            }
        }

        // In-world `fps,` windows & frame timings (skip loading/menu lines where draws < 500)
        let draws = extract_draws(line);
        let is_low_draw_window = draws.is_some_and(|d| d < MIN_IN_WORLD_DRAWS);
        let window_fps: Option<f64> = fps_window_re().captures(line).and_then(|cap| {
            let val = cap[1].parse::<f64>().ok()?;
            (0.1..=500.0).contains(&val).then_some(val)
        });

        if is_low_draw_window {
            if window_fps.is_some() {
                skipped_low_draw_windows += 1;
            }
        } else {
            if let Some(fps) = window_fps {
                fps_samples.push(fps);
            } else if let Some(cap) = fps_legacy_re().captures(line) {
                if let Ok(val) = cap[1].parse::<f64>() {
                    if (0.1..=500.0).contains(&val) {
                        legacy_fps_samples.push(val);
                    }
                }
            }
            if let Some(ms) = extract_timing_ms(timing_preparing_re(), line) {
                preparing_samples.push(ms);
            }
            if let Some(ms) = extract_timing_ms(timing_gpu_re(), line) {
                gpu_samples.push(ms);
            }
            if let Some(ms) = extract_timing_ms(timing_copyback_re(), line) {
                copyback_samples.push(ms);
            }
        }

        if is_oom_or_removed {
            push_once(
                "vram_or_device_removed",
                DiagnosticSeverity::Error,
                "GPU reset or ran out of video memory (VRAM / OOM)",
                "The graphics driver reset the GPU or ran out of memory (OUTOFMEMORY / DEVICE_REMOVED) during the session.",
                "Try lowering Resolution or switching to Series S in Settings, turning off Ray Tracing, ensuring DRED is Off, or updating your GPU driver.",
                line,
            );
        }

        if is_no_room {
            push_once(
                "vram_no_room",
                DiagnosticSeverity::Error,
                "VRAM headroom exhausted (no_room / lack of room)",
                "MiniVI reported GPU memory exhaustion (`no_room` / lack of card budget), which causes dropped pages or OOM crashes.",
                "Lower Resolution or switch to Series S, turn off Ray Tracing / Frame Generation, and close GPU-heavy background apps.",
                line,
            );
        }

        if lower.contains("0x887e0003") || lower.contains("d3d12 sdk version") {
            push_once(
                "d3d12_sdk_mismatch",
                DiagnosticSeverity::Error,
                "D3D12 Agility SDK version mismatch (0x887E0003)",
                "Windows rejected the D3D12Core.dll placed beside MiniVI.exe.",
                "Open Setup and run MiniVI.exe get-d3d12 to fetch the matching runtime.",
                line,
            );
        }

        if lower.contains("shader model") && (lower.contains("6.6") || lower.contains("refused")) {
            push_once(
                "shader_model_66",
                DiagnosticSeverity::Error,
                "Direct3D 12 Shader Model 6.6 required",
                "Your current Direct3D 12 runtime cannot load translated Shader Model 6.6 pipelines (common on Windows 10).",
                "Open Setup and install the D3D12 Agility SDK, and ensure your graphics driver is up to date.",
                line,
            );
        }

        let has_real_missing = lower.contains("missing") && !lower.contains("0 missing");
        if (lower.contains(".dll")
            && (lower.contains("not found")
                || has_real_missing
                || lower.contains("failed to load")
                || lower.contains("did not arrive")))
            || lower.contains("no nvidia files")
            || lower.contains("no amd fsr 3 files")
        {
            push_once(
                "missing_dll",
                DiagnosticSeverity::Warning,
                "Optional or required runtime DLL missing",
                "A supporting library (such as NVIDIA Streamline DLSS, AMD FSR 3, or D3D12Core.dll) could not be loaded.",
                "Open Setup to run the one-click dependency helpers.",
                line,
            );
        }

        if (lower.contains("title executable")
            || lower.contains("game executable")
            || lower.contains("microsoftgame.config")
            || (lower.contains(".exe") && lower.contains("title")))
            && (lower.contains("no ") || lower.contains("not found"))
        {
            push_once(
                "missing_title_exe",
                DiagnosticSeverity::Error,
                "Game executable not found",
                "MiniVI could not find the configured game executable in the selected folder.",
                "Open Setup and pick your Xbox/GDK game folder (with MicrosoftGame.config) or game .exe.",
                line,
            );
        }

        if is_dll_not_found_exit {
            push_once(
                "dll_not_found_exit",
                DiagnosticSeverity::Error,
                "Executable failed to start: missing DLL (0xC0000135 / -1073741515)",
                "Windows exited immediately with STATUS_DLL_NOT_FOUND (-1073741515). This commonly happens if the game executable was selected as the build instead of MiniVI.exe, or if required VC++ runtime DLLs are missing.",
                "Verify your active build on the Play tab is MiniVI.exe (not your game executable), or install the Microsoft Visual C++ Redistributable.",
                line,
            );
        }

        if is_crash {
            push_once(
                "crash_exception",
                DiagnosticSeverity::Error,
                "Unexpected crash or unhandled exception",
                "The runtime stopped due to an internal crash, exception, or crashes.log fault record.",
                "Use Export Report .zip below and submit a GitHub report so developers can inspect the sanitized log and crashes.log.",
                line,
            );
        }
    }

    if fps_samples.is_empty() && skipped_low_draw_windows == 0 {
        fps_samples = legacy_fps_samples;
    }

    let fps_window_count = fps_samples.len();
    let (detected_fps_median, detected_fps_avg, detected_fps_min, detected_fps_max) =
        if fps_samples.is_empty() {
            (None, None, None, None)
        } else {
            let sum: f64 = fps_samples.iter().sum();
            let avg = (sum / fps_samples.len() as f64 * 10.0).round() / 10.0;
            let min = (fps_samples.iter().copied().fold(f64::INFINITY, f64::min) * 10.0).round()
                / 10.0;
            let max = (fps_samples
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max)
                * 10.0)
                .round()
                / 10.0;
            let median = compute_median(&mut fps_samples);
            (median, Some(avg), Some(min), Some(max))
        };

    let (peak_vram_mb, vram_budget_mb) = match peak_vram {
        Some((u, b)) => (Some(u), Some(b)),
        None => (None, None),
    };

    LogAnalysis {
        diagnostics,
        detected_fps_median,
        detected_fps_avg,
        detected_fps_min,
        detected_fps_max,
        fps_window_count,
        skipped_low_draw_windows,
        peak_vram_mb,
        vram_budget_mb,
        median_preparing_ms: compute_median(&mut preparing_samples),
        median_gpu_ms: compute_median(&mut gpu_samples),
        median_copyback_ms: compute_median(&mut copyback_samples),
        error_count,
        warning_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prioritizes_minivi_play_logs_over_legacy_victory_play_logs() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("victory-play-20261201-120000.log"), "legacy").unwrap();
        std::fs::write(logs.join("minivi-play-20261201-110000.log"), "new minivi").unwrap();

        let found = list_runtime_logs_under(dir.path());
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "minivi-play-20261201-110000.log");
        assert_eq!(found[1].name, "victory-play-20261201-120000.log");

        let newest = newest_victory_log_path(dir.path()).unwrap();
        assert!(newest.ends_with("minivi-play-20261201-110000.log"));
    }

    #[test]
    fn falls_back_to_legacy_victory_play_log_when_no_minivi_log_exists() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("victory-play-20261201-120000.log"), "legacy").unwrap();

        let newest = newest_victory_log_path(dir.path()).unwrap();
        assert!(newest.ends_with("victory-play-20261201-120000.log"));
    }

    #[test]
    fn parses_exact_minivi_runtime_log_format_and_ignores_fps_prose() {
        let log = "\
INFO victory: loads into the game (press A at the title screen), once (a new version's first run otherwise stays at about 14 fps).
INFO victory: For more than 30 fps use the launcher's frame-rate setting on NVIDIA GeForce RTX 5070 GPU.
INFO victory_gpu::host: video memory as the system counts it, at start: the card's own: budget 11400 MB, in use 1420 MB, 5700 MB could still be reserved, 0 MB reserved; the PC's shared with the card: budget 16384 MB, in use 120 MB
INFO victory_gpu::host: 118.4 fps, 8.4 ms/frame (0.9 preparing: copies 0.1 ms 1.0 MB, textures 0.2 ms 0.5 MB; 2.1 on the GPU; 0.1 copying back 0.0 MB), 42 draws/frame, dropped 0 without a host pipeline
INFO victory_gpu::host: 88.0 fps, 11.4 ms/frame (1.3 preparing: copies 0.2 ms 2.0 MB, textures 0.4 ms 1.0 MB; 3.5 on the GPU; 0.2 copying back 0.0 MB), 210 draws/frame, dropped 0 without a host pipeline
INFO victory_gpu::host: 12.1 fps, 82.6 ms/frame (19.5 preparing: copies 3.5 ms 40.0 MB, textures 6.4 ms 15.0 MB; 58.0 on the GPU; 4.6 copying back 12.0 MB), 1420 draws/frame, dropped 0 without a host pipeline
INFO victory_gpu::copystat: 820 MB since the start; 1200 host copies made in all; passes that made none for lack of room: 0; the card: 9120 MB in use of a budget of 11400 MB, 410 MB of the PC's memory shared with it in use
INFO victory_gpu::host: 14.0 fps, 71.4 ms/frame (18.0 preparing: copies 3.2 ms 42.0 MB, textures 6.1 ms 12.5 MB; 50.0 on the GPU; 3.2 copying back 10.5 MB), 1680 draws/frame, dropped 0 without a host pipeline
INFO victory_gpu::copystat: 1020 MB since the start; 1800 host copies made in all; passes that made none for lack of room: 0; the card: 9840 MB in use of a budget of 11400 MB, 480 MB of the PC's memory shared with it in use
INFO victory_gpu::host: 16.4 fps, 61.0 ms/frame (15.2 preparing: copies 2.8 ms 36.0 MB, textures 5.0 ms 10.0 MB; 42.5 on the GPU; 2.4 copying back 9.0 MB), 1590 draws/frame, dropped 0 without a host pipeline
INFO victory_gpu::host: the system changed the budget of the card's memory from 11400 MB to 10800 MB (frame 420); at the last look 9300 MB of the card's and 510 MB of the PC's shared memory were in use
";
        let a = analyze_log(log);
        assert_eq!(a.skipped_low_draw_windows, 2);
        assert_eq!(a.fps_window_count, 3);
        assert_eq!(a.detected_fps_median, Some(14.0));
        assert_eq!(a.detected_fps_min, Some(12.1));
        assert_eq!(a.detected_fps_max, Some(16.4));
        assert_eq!(a.peak_vram_mb, Some(9840));
        assert_eq!(a.vram_budget_mb, Some(11400));
        assert_eq!(a.median_preparing_ms, Some(18.0));
        assert_eq!(a.median_gpu_ms, Some(50.0));
        assert_eq!(a.median_copyback_ms, Some(3.2));
    }

    #[test]
    fn skips_loading_windows_under_500_draws_and_computes_median_vram_and_timings() {
        let log = "\
[info] 118.5 fps, 42 draws, preparing 0.9 ms, GPU 2.1 ms, copyback 0.1 ms, VRAM 2400/11400 MB
[info] 95.0 fps, draws=180, preparing 1.2 ms, GPU 3.0 ms, copyback 0.2 ms, VRAM 3100/11400 MB
[info] 12.1 fps, 1420 draws, preparing 5.0 ms, GPU 68.4 ms, copyback 2.1 ms, VRAM 9120/11400 MB
[info] 14.0 fps, 1680 draws, preparing 4.2 ms, GPU 61.2 ms, copyback 1.4 ms, VRAM 9680/11400 MB
[info] 16.4 fps, draws=1590, preparing 3.8 ms, GPU 54.0 ms, copyback 1.2 ms, VRAM 9410/11400 MB
";
        let a = analyze_log(log);
        assert_eq!(a.skipped_low_draw_windows, 2);
        assert_eq!(a.fps_window_count, 3);
        assert_eq!(a.detected_fps_median, Some(14.0));
        assert_eq!(a.detected_fps_min, Some(12.1));
        assert_eq!(a.detected_fps_max, Some(16.4));
        assert_eq!(a.peak_vram_mb, Some(9680));
        assert_eq!(a.vram_budget_mb, Some(11400));
        assert_eq!(a.median_preparing_ms, Some(4.2));
        assert_eq!(a.median_gpu_ms, Some(61.2));
        assert_eq!(a.median_copyback_ms, Some(1.4));
    }

    #[test]
    fn parses_gb_vram_and_reverse_timing_word_order() {
        let log = "\
[info] 58.2 fps, 2100 draws, 3.5 ms preparing, 14.1 ms GPU, 0.7 ms copyback, VRAM 8.5 / 11.2 GB
[info] 61.8 fps, 2250 draws, 3.1 ms preparing, 13.5 ms GPU, 0.5 ms copyback, VRAM 9.0 / 11.2 GB
";
        let a = analyze_log(log);
        assert_eq!(a.fps_window_count, 2);
        assert_eq!(a.detected_fps_median, Some(60.0));
        assert_eq!(a.peak_vram_mb, Some(9216)); // 9.0 * 1024
        assert_eq!(a.vram_budget_mb, Some(11469)); // 11.2 * 1024
        assert_eq!(a.median_preparing_ms, Some(3.3));
        assert_eq!(a.median_gpu_ms, Some(13.8));
        assert_eq!(a.median_copyback_ms, Some(0.6));
    }

    #[test]
    fn analyzes_vram_crash_and_fps_metrics() {
        let log = "\
[info] Frame 1: 62.4 fps (16.0 ms)
[info] Frame 60: 71.8 fps (13.9 ms)
[error] DXGI_ERROR_DEVICE_REMOVED: simulated out-of-VRAM crash
";
        let analysis = analyze_log(log);
        assert_eq!(analysis.error_count, 1);
        assert!(analysis
            .diagnostics
            .iter()
            .any(|d| d.id == "vram_or_device_removed"));
        assert_eq!(analysis.detected_fps_min, Some(62.4));
        assert_eq!(analysis.detected_fps_max, Some(71.8));
        assert_eq!(analysis.detected_fps_median, Some(67.1));
        assert_eq!(analysis.fps_window_count, 2);
    }

    #[test]
    fn analyzes_d3d12_mismatch_and_missing_dll() {
        let log = "\
[warn] No NVIDIA files: running without DLSS (sl.interposer.dll missing)
[error] Direct3D 12 refused: 0x887E0003 D3D12 SDK version invalid
";
        let analysis = analyze_log(log);
        assert!(analysis
            .diagnostics
            .iter()
            .any(|d| d.id == "d3d12_sdk_mismatch"));
        assert!(analysis.diagnostics.iter().any(|d| d.id == "missing_dll"));
    }

    #[test]
    fn detects_oom_device_removed_no_room_and_crashes_log_as_errors() {
        // Zero no_room / lack of room must NOT false-positive
        let clean = "\
INFO victory_gpu::copystat: passes that made none for lack of room: 0; the card: 4000 MB in use of a budget of 11400 MB
WARN victory_gpu::memory: frame=10 no_room=0 held=200
";
        let clean_a = analyze_log(clean);
        assert_eq!(clean_a.error_count, 0);
        assert!(clean_a.diagnostics.is_empty());

        // Real OOM / no_room > 0 / crashes.log lines without the literal word "error"
        let oom_log = "\
WARN victory_gpu::memory: frame=210 no_room=18 held=1024 title memory by address
INFO victory_gpu::residency: CreateCommittedResource failed with OUTOFMEMORY (0x8007000E)
INFO victory_loader: wrote fault details to crashes.log
";
        let a = analyze_log(oom_log);
        assert!(a.error_count >= 3, "OOM/no_room/crashes.log must never report 0 errors");
        assert!(a.diagnostics.iter().any(|d| d.id == "vram_no_room"));
        assert!(a.diagnostics.iter().any(|d| d.id == "vram_or_device_removed"));
        assert!(a.diagnostics.iter().any(|d| d.id == "crash_exception"));

        let dll_exit = analyze_log(
            "[launcher] MiniVI.exe get-d3d12 exited with code -1073741515. Open Logs & Report for diagnosis.\n",
        );
        assert!(dll_exit.error_count >= 1);
        assert!(dll_exit
            .diagnostics
            .iter()
            .any(|d| d.id == "dll_not_found_exit"));
    }

    #[test]
    fn finds_crashes_log_inside_data_title_subdir() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("victory");
        let title_data = home.join("data").join("4D530842");
        std::fs::create_dir_all(&title_data).unwrap();
        let crash_path = title_data.join("crashes.log");
        std::fs::write(&crash_path, "EXCEPTION_ACCESS_VIOLATION at 0x00000000\n").unwrap();

        let found = find_latest_crashes_log(&home, None).expect("should find crashes.log");
        assert_eq!(found, crash_path);
    }

    #[test]
    fn rejects_implausible_vram_readings_like_205840_over_6688() {
        let log = "\
INFO victory_gpu::copystat: the card: 205840 MB in use of a budget of 6688 MB
INFO debug: VRAM 201 / 6.5 GB
INFO debug: VRAM 12000 / 6688
INFO victory_gpu::copystat: the card: 5120 MB in use of a budget of 6688 MB
";
        let a = analyze_log(log);
        assert_eq!(a.peak_vram_mb, Some(5120));
        assert_eq!(a.vram_budget_mb, Some(6688));
    }

    #[test]
    fn parses_telemetry_dedicated_mb_and_texture_queue_room_and_ignores_zero_missing_dll() {
        let log = "\
INFO victory_loader: bound xboxbvhbuilder.dll: 9 hle, 48 host, 0 title, 0 missing
INFO victory_gpu::host: video memory as the system counts it, at start: the card's own: budget 15419 MB, in use 88 MB
INFO victory_gpu::host::telemetry: memory snapshot dedicated_mb=4920 budget_mb=15419 shared_mb=210 working_set_mb=6100
INFO victory_gpu::host: the texture queue's room: 5315 MB in use - 120 MB free in texture blocks + 320 MB kept for card copies of title buffers + 96 MB kept for render targets = 5611 MB against a line of 13877 MB (90.0 % of a budget of 15419 MB): ok
";
        let a = analyze_log(log);
        assert!(
            !a.diagnostics.iter().any(|d| d.id == "missing_dll"),
            "0 missing DLL binding line must not trigger missing_dll warning"
        );
        assert_eq!(a.peak_vram_mb, Some(5315));
        assert_eq!(a.vram_budget_mb, Some(15419));
    }

    #[test]
    fn filters_crashes_log_records_by_session_unix_timestamp() {
        let crashes = "\
unix time 1700000000, process 1111
EXCEPTION_ACCESS_VIOLATION old crash from last week
unix time 1760000042, process 2222
OUTOFMEMORY current session crash
stack line 2
";
        // Session started after all crashes -> empty
        assert!(filter_crashes_log_since(crashes, 1760000100).trim().is_empty());

        // Session started between old and current -> keeps ONLY current crash
        let current = filter_crashes_log_since(crashes, 1760000000);
        assert!(!current.contains("old crash from last week"));
        assert!(current.contains("unix time 1760000042, process 2222"));
        assert!(current.contains("OUTOFMEMORY current session crash"));
        assert!(current.contains("stack line 2"));

        // Non-timestamped legacy crash log stays intact
        let legacy = "EXCEPTION_ACCESS_VIOLATION at 0x0\n";
        assert_eq!(filter_crashes_log_since(legacy, 1760000000), legacy);
    }

    #[test]
    fn discovers_logs_in_both_larp_and_victory_dirs() {
        let root = tempfile::tempdir().unwrap();
        let victory_logs = root.path().join("victory").join("logs");
        let larp_logs = root.path().join("larp").join("logs");
        std::fs::create_dir_all(&victory_logs).unwrap();
        std::fs::create_dir_all(&larp_logs).unwrap();

        std::fs::write(victory_logs.join("minivi-play-20261201-110000.log"), "v1").unwrap();
        std::fs::write(larp_logs.join("minixs-play-20261208-120000.log"), "v2 minixs").unwrap();
        std::fs::write(larp_logs.join("larp-play-20261208-115900.log"), "v2 larp").unwrap();

        let found = list_runtime_logs_under(&root.path().join("victory"));
        assert_eq!(found.len(), 3);
        assert!(found.iter().any(|l| l.name == "minixs-play-20261208-120000.log"));
        assert!(found.iter().any(|l| l.name == "larp-play-20261208-115900.log"));
        assert!(found.iter().any(|l| l.name == "minivi-play-20261201-110000.log"));
    }
}
