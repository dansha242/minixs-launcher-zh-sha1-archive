use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::config::{is_minivi_v2_version, launcher_data_dir, LaunchSettings};
use crate::hardware::{classify_preset_slug, classify_rt_mode, HardwareInfo};
use crate::logs::{extract_vram_pair, MIN_IN_WORLD_DRAWS};
use crate::screenshots::{read_png_dimensions, screenshots_dir};

const MAX_STORED_LAB_RUNS: usize = 100;
const PRESENTMON_MIN_DURATION_SECS: f64 = 60.0;
const PRESENTMON_MIN_VALID_FRAMES: usize = 300;
/// Skip the first 10 seconds of initial world-entry warmup when the first in-world segment is
/// long enough (`>= 30s`), avoiding shader/asset-streaming transition spikes.
const WORLD_ENTRY_WARMUP_SKIP_SECS: f64 = 10.0;
const WORLD_ENTRY_WARMUP_MIN_SPAN_SECS: f64 = 30.0;
/// Discard physically implausible single-frame spikes (`< 1.0 ms`, i.e., `> 1000 FPS`).
#[allow(dead_code)]
const MIN_PLAUSIBLE_FRAMETIME_MS: f64 = 1.0;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LabHardwareMetrics {
    pub gpu: String,
    pub vram_gb: u64,
    pub cpu: String,
    pub ram_gb: u64,
    pub os: String,
    pub driver: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LabSettingsSummary {
    pub minivi_version: String,
    pub console: String,
    pub resolution: String,
    pub upscaler: String,
    pub frame_gen: String,
    pub ray_tracing: String, // "Off" | "HW-RT" | "SW-RT"
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LabPerformanceMetrics {
    pub source: String, // "presentmon" | "log" | "none"
    pub session_duration_secs: Option<f64>,
    #[serde(default)]
    pub full_session_duration_secs: Option<f64>,
    pub avg_fps: Option<f64>,
    #[serde(default)]
    pub p1_low_fps: Option<f64>,
    pub min_fps: Option<f64>,
    pub max_fps: Option<f64>,
    pub avg_frametime_ms: Option<f64>,
    pub gpu_busy_ms: Option<f64>,
    pub cpu_submit_ms: Option<f64>,
    pub copy_back_ms: Option<f64>,
    pub avg_draws_per_frame: Option<f64>,
    pub sample_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LabMemoryMetrics {
    pub peak_dedicated_vram_mb: Option<u64>,
    pub min_dxgi_budget_mb: Option<u64>,
    pub peak_shared_vram_mb: Option<u64>,
    pub first_private_commit_mb: Option<u64>,
    pub last_private_commit_mb: Option<u64>,
    pub peak_private_commit_mb: Option<u64>,
    pub peak_working_set_mb: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LabStabilityMetrics {
    pub exit_status: String,
    pub exit_code: Option<i32>,
    pub dred_count: usize,
    pub device_removed_count: usize,
    pub fatal_error_count: usize,
    pub total_error_lines: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LabScreenshotItem {
    pub name: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub is_4k_evidence: bool,
    pub modified_epoch_secs: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LabAttachments {
    pub screenshots: Vec<LabScreenshotItem>,
    pub has_4k_evidence: bool,
    pub presentmon_duration_secs: Option<f64>,
    #[serde(default)]
    pub presentmon_raw_duration_secs: Option<f64>,
    #[serde(default)]
    pub presentmon_excluded_duration_secs: Option<f64>,
    pub presentmon_valid_frames: Option<usize>,
    #[serde(default)]
    pub presentmon_excluded_frames: Option<usize>,
    #[serde(default)]
    pub presentmon_in_world_filtered: bool,
    pub presentmon_ready: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LabRunRecord {
    pub id: String,
    pub started_at: u64,
    pub ended_at: Option<u64>,
    pub preset: String, // "portwatch-normal" | "portwatch-rt"
    pub launcher_version: String,
    pub minivi_version: String,
    pub settings: LaunchSettings,
    pub log_path: Option<String>,
    pub screenshot_dir: String,
    pub presentmon_csv_path: Option<String>,
    #[serde(default)]
    pub raw_presentmon_csv_path: Option<String>,
    #[serde(default)]
    pub presentmon_note: Option<String>,
    pub hardware: LabHardwareMetrics,
    pub settings_summary: LabSettingsSummary,
    pub performance: LabPerformanceMetrics,
    pub memory: LabMemoryMetrics,
    pub stability: LabStabilityMetrics,
    pub attachments: LabAttachments,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedLogHeader {
    pub version: Option<String>,
    pub console: Option<String>,
    pub build_kind: Option<String>,
    pub switches: String,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedPresentMon {
    pub duration_secs: f64,
    pub raw_duration_secs: f64,
    pub excluded_duration_secs: f64,
    pub valid_frames: usize,
    pub total_frames: usize,
    pub excluded_frames: usize,
    pub ready: bool,
    pub avg_fps: Option<f64>,
    pub p1_low_fps: Option<f64>,
    pub min_fps: Option<f64>,
    pub max_fps: Option<f64>,
    pub avg_frametime_ms: Option<f64>,
    pub gpu_busy_ms: Option<f64>,
    pub cpu_submit_ms: Option<f64>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct PresentMonFilter {
    /// Confirmed disjoint in-world time intervals `[(start_secs, end_secs), ...]` derived from
    /// `minivi-play-*.log` windows where `draws/frame >= 500` (excluding loading/title/pause menus
    /// and skipping initial 10s of world-entry warmup when long enough).
    pub in_world_intervals: Vec<(f64, f64)>,
    /// Optional single relative in-world time window `(start_secs, end_secs)` (legacy fallback
    /// used when `in_world_intervals` is empty).
    pub in_world_window_secs: Option<(f64, f64)>,
    /// Optional highest in-world FPS reported by `draws >= 500` log windows, used to discard
    /// unlogged transient pause/menu spikes inside an in-world interval when Frame Gen is off.
    pub log_max_in_world_fps: Option<f64>,
    /// Whether Frame Generation was enabled (`true` -> fallback drops `< 4 ms`; `false` -> `< 10 ms`).
    pub frame_gen_on: bool,
}

#[allow(dead_code)]
impl PresentMonFilter {
    pub fn from_parsed_log(parsed: &ParsedRunLog, frame_gen_on: bool) -> Self {
        Self {
            in_world_intervals: parsed.in_world_intervals.clone(),
            in_world_window_secs: parsed.in_world_window_secs,
            log_max_in_world_fps: parsed.performance.max_fps,
            frame_gen_on,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ParsedRunLog {
    pub header: ParsedLogHeader,
    pub driver_from_log: Option<String>,
    pub in_world_window_secs: Option<(f64, f64)>,
    pub in_world_intervals: Vec<(f64, f64)>,
    pub raw_log_duration_secs: Option<f64>,
    pub in_world_duration_secs: Option<f64>,
    pub skipped_menu_windows: usize,
    pub performance: LabPerformanceMetrics,
    pub memory: LabMemoryMetrics,
    pub stability: LabStabilityMetrics,
}

pub fn lab_runs_file_path() -> PathBuf {
    launcher_data_dir().join("lab_runs.json")
}

pub fn load_lab_runs_from(path: &Path) -> Vec<LabRunRecord> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<LabRunRecord>>(&raw).ok())
        .unwrap_or_default()
}

pub fn save_lab_runs_to(path: &Path, runs: &[LabRunRecord]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let trimmed = if runs.len() > MAX_STORED_LAB_RUNS {
        &runs[..MAX_STORED_LAB_RUNS]
    } else {
        runs
    };
    let json = serde_json::to_string_pretty(trimmed)?;
    std::fs::write(path, json).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

/// Checks whether `(width, height)` is 3840x2160 within +/-3% tolerance (`3725..=3955` x `2095..=2225`).
pub fn is_4k_evidence_resolution(width: u32, height: u32) -> bool {
    const TARGET_W: f64 = 3840.0;
    const TARGET_H: f64 = 2160.0;
    const TOL: f64 = 0.03;
    let w_ok = ((width as f64) - TARGET_W).abs() <= TARGET_W * TOL;
    let h_ok = ((height as f64) - TARGET_H).abs() <= TARGET_H * TOL;
    w_ok && h_ok
}

/// Parses line 1 of `minivi-play-*.log`, supporting BOTH:
/// - `# version=<VER> console=<C> build=release switches: ...`
/// - legacy `# console=<C> build=release switches: ...`
pub fn parse_run_log_header(first_line: &str) -> ParsedLogHeader {
    static VER_RE: OnceLock<Regex> = OnceLock::new();
    static CONSOLE_RE: OnceLock<Regex> = OnceLock::new();
    static BUILD_RE: OnceLock<Regex> = OnceLock::new();

    let trimmed = first_line.trim();
    if !trimmed.starts_with('#') {
        return ParsedLogHeader::default();
    }

    let (meta_part, switches_part) = match trimmed.split_once("switches:") {
        Some((m, s)) => (m, s.trim().to_owned()),
        None => (trimmed, String::new()),
    };

    let ver_re =
        VER_RE.get_or_init(|| Regex::new(r"(?i)\bversion=([^\s]+)").expect("valid version regex"));
    let console_re = CONSOLE_RE
        .get_or_init(|| Regex::new(r"(?i)\bconsole=([^\s]+)").expect("valid console regex"));
    let build_re =
        BUILD_RE.get_or_init(|| Regex::new(r"(?i)\bbuild=([^\s]+)").expect("valid build regex"));

    ParsedLogHeader {
        version: ver_re.captures(meta_part).map(|c| c[1].trim().to_owned()),
        console: console_re
            .captures(meta_part)
            .map(|c| c[1].trim().to_owned()),
        build_kind: build_re.captures(meta_part).map(|c| c[1].trim().to_owned()),
        switches: switches_part,
    }
}

fn extract_driver_from_log_line(line: &str) -> Option<String> {
    static SL_DRIVER_RE: OnceLock<Regex> = OnceLock::new();
    static GEN_DRIVER_RE: OnceLock<Regex> = OnceLock::new();

    let lower = line.to_ascii_lowercase();
    if !lower.contains("driver") && !lower.contains("streamline") {
        return None;
    }

    let sl_re = SL_DRIVER_RE.get_or_init(|| {
        Regex::new(r"(?i)\bstreamline\b[^\n]*?\bdriver(?:_version|\s+version)?\s*[:=]?\s*v?(\d{2,3}\.\d{2}(?:\.\d+)?)")
            .expect("valid streamline driver regex")
    });
    if let Some(c) = sl_re.captures(line) {
        return Some(c[1].to_owned());
    }

    let gen_re = GEN_DRIVER_RE.get_or_init(|| {
        Regex::new(r"(?i)\bdriver(?:_version|\s+version)?\s*[:= ]\s*v?(\d{3}\.\d{2}(?:\.\d+)?)\b")
            .expect("valid generic driver regex")
    });
    gen_re.captures(line).map(|c| c[1].to_owned())
}

fn extract_u64_kv(line: &str, re: &Regex) -> Option<u64> {
    re.captures(line).and_then(|c| c[1].parse::<u64>().ok())
}

/// `dedicated_mb=` as memory in use: only on a line that also gives `budget_mb=` (v1 telemetry).
/// v2 writes `dedicated_mb=` for the card's size where it lists adapters and makes the device,
/// and taking that as use made every run's peak the whole card.
fn extract_dedicated_in_use_mb(line: &str, dedicated_re: &Regex, budget_re: &Regex) -> Option<u64> {
    budget_re.is_match(line).then(|| extract_u64_kv(line, dedicated_re)).flatten()
}

/// Extracts a monotonic timestamp (in seconds) from a log line for aligning PresentMon CSV rows
/// with the in-world (`draws/frame >= 500`) portion of a session.
/// Supports ISO-8601 (`2026-12-03T18:10:05.123Z`), wall-clock (`18:10:05.123` / `[18:10:05]`),
/// and relative elapsed seconds (`[123.45s]` / `123.45s`).
fn extract_line_timestamp_secs(line: &str) -> Option<f64> {
    static ISO_RE: OnceLock<Regex> = OnceLock::new();
    static HMS_RE: OnceLock<Regex> = OnceLock::new();
    static REL_RE: OnceLock<Regex> = OnceLock::new();

    let iso_re = ISO_RE.get_or_init(|| {
        Regex::new(r"\b(\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?)\b")
            .expect("valid iso ts regex")
    });
    if let Some(cap) = iso_re.captures(line) {
        let raw = &cap[1];
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) {
            return Some(dt.timestamp() as f64 + (dt.timestamp_subsec_nanos() as f64 / 1e9));
        }
        let normalized = raw.replace('T', " ");
        let trimmed = normalized.trim_end_matches('Z');
        if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S%.f") {
            return Some(
                ndt.and_utc().timestamp() as f64
                    + (ndt.and_utc().timestamp_subsec_nanos() as f64 / 1e9),
            );
        }
    }

    let hms_re = HMS_RE.get_or_init(|| {
        Regex::new(r"^\s*\[?(\d{2}):(\d{2}):(\d{2})(?:\.(\d{1,6}))?\]?(?:\s|$)")
            .expect("valid hms ts regex")
    });
    if let Some(cap) = hms_re.captures(line) {
        let h: f64 = cap[1].parse().ok()?;
        let m: f64 = cap[2].parse().ok()?;
        let s: f64 = cap[3].parse().ok()?;
        let frac: f64 = cap
            .get(4)
            .map(|f| format!("0.{}", f.as_str()).parse::<f64>().unwrap_or(0.0))
            .unwrap_or(0.0);
        if h < 24.0 && m < 60.0 && s < 60.0 {
            return Some(h * 3600.0 + m * 60.0 + s + frac);
        }
    }

    let rel_re = REL_RE.get_or_init(|| {
        Regex::new(r"^\s*\[?\+?(\d+(?:\.\d+)?)s\]?(?:\s|$)").expect("valid rel ts regex")
    });
    if let Some(cap) = rel_re.captures(line) {
        return cap[1].parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
    }

    None
}

/// Parses an entire `minivi-play-*.log` into objective performance, memory, stability, header,
/// in-world timestamp window, and GPU driver metrics.
pub fn parse_run_log(log_text: &str) -> ParsedRunLog {
    static FPS_RE: OnceLock<Regex> = OnceLock::new();
    static FT_RE: OnceLock<Regex> = OnceLock::new();
    static PREP_RE: OnceLock<Regex> = OnceLock::new();
    static GPU_RE: OnceLock<Regex> = OnceLock::new();
    static COPY_RE: OnceLock<Regex> = OnceLock::new();
    static DRAWS_RE: OnceLock<Regex> = OnceLock::new();
    static DEDICATED_RE: OnceLock<Regex> = OnceLock::new();
    static BUDGET_RE: OnceLock<Regex> = OnceLock::new();
    static SHARED_RE: OnceLock<Regex> = OnceLock::new();
    static SHARED_PROSE_OWN_RE: OnceLock<Regex> = OnceLock::new();
    static SHARED_PROSE_USED_RE: OnceLock<Regex> = OnceLock::new();
    static PRIVATE_COMMIT_RE: OnceLock<Regex> = OnceLock::new();
    static WORKING_SET_RE: OnceLock<Regex> = OnceLock::new();
    static LARP_RAM_RE: OnceLock<Regex> = OnceLock::new();
    static LARP_COMMIT_RE: OnceLock<Regex> = OnceLock::new();

    let fps_re = FPS_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d{1,4}(?:\.\d{1,2})?)\s*fps,").expect("valid fps regex")
    });
    let ft_re = FT_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d+(?:\.\d+)?)\s*ms/frame\b").expect("valid frametime regex")
    });
    let prep_re = PREP_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:\bpreparing\s*[:=]?\s*(\d+(?:\.\d+)?)\s*ms\b|\b(\d+(?:\.\d+)?)\s*(?:ms\s+)?preparing\b)")
            .expect("valid preparing regex")
    });
    let gpu_re = GPU_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:\bgpu\s*[:=]?\s*(\d+(?:\.\d+)?)\s*ms\b|\b(\d+(?:\.\d+)?)\s*(?:ms\s+)?on\s+the\s+gpu\b)")
            .expect("valid gpu ms regex")
    });
    let copy_re = COPY_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:\bcopy(?:ing)?[\-_ ]?back\s*[:=]?\s*(\d+(?:\.\d+)?)\s*ms\b|\b(\d+(?:\.\d+)?)\s*(?:ms\s+)?copy(?:ing)?[\-_ ]?back\b)")
            .expect("valid copyback regex")
    });
    let draws_re = DRAWS_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:\b(\d+)\s+draws(?:/frame)?\b|\bdraws\s*[:=]\s*(\d+)\b)")
            .expect("valid draws regex")
    });
    let dedicated_re = DEDICATED_RE.get_or_init(|| {
        Regex::new(r"(?i)\bdedicated_mb\s*=\s*(\d+)\b").expect("valid dedicated_mb regex")
    });
    let budget_re = BUDGET_RE
        .get_or_init(|| Regex::new(r"(?i)\bbudget_mb\s*=\s*(\d+)\b").expect("valid budget_mb regex"));
    let shared_re = SHARED_RE
        .get_or_init(|| Regex::new(r"(?i)\bshared_mb\s*=\s*(\d+)\b").expect("valid shared_mb regex"));
    let shared_prose_own_re = SHARED_PROSE_OWN_RE.get_or_init(|| {
        Regex::new(
            r"(?i)\bthe PC's shared with the card:\s*budget\s+\d+\s*m(?:i)?b,\s*in\s+use\s+(\d+)\s*m(?:i)?b\b",
        )
        .expect("valid shared prose own regex")
    });
    let shared_prose_used_re = SHARED_PROSE_USED_RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(\d+)\s*m(?:i)?b\s+of\s+the\s+PC's\s+(?:memory\s+shared\s+with\s+it|shared\s+memory)\b",
        )
        .expect("valid shared prose used regex")
    });
    let private_commit_re = PRIVATE_COMMIT_RE.get_or_init(|| {
        Regex::new(r"(?i)\bprivate_commit_mb\s*=\s*(\d+)\b").expect("valid private_commit_mb regex")
    });
    let working_set_re = WORKING_SET_RE.get_or_init(|| {
        Regex::new(r"(?i)\bworking_set_mb\s*=\s*(\d+)\b").expect("valid working_set_mb regex")
    });
    // MiniVI v2.0 (`larp-gpu`) 5s frame-stats line:
    // `...; RAM 11903 MB (11.62 GiB), commit 26064 MB (25.45 GiB)`
    let larp_ram_re = LARP_RAM_RE.get_or_init(|| {
        Regex::new(r"(?i)\bRAM\s+(\d+)\s*M(?:i)?B\b").expect("valid larp RAM regex")
    });
    let larp_commit_re = LARP_COMMIT_RE.get_or_init(|| {
        Regex::new(r"(?i)\bcommit\s+(\d+)\s*M(?:i)?B\b").expect("valid larp commit regex")
    });

    let mut parsed = ParsedRunLog::default();
    let mut lines_iter = log_text.lines();
    if let Some(first_line) = lines_iter.next() {
        parsed.header = parse_run_log_header(first_line);
    }

    struct HostSample {
        fps: f64,
        frametime_ms: f64,
        prep_ms: Option<f64>,
        gpu_ms: Option<f64>,
        copy_ms: Option<f64>,
        draws: Option<u64>,
    }

    let mut in_world_samples: Vec<HostSample> = Vec::new();
    let mut first_log_ts: Option<f64> = None;
    let mut last_log_ts: Option<f64> = None;
    let mut timed_host_events: Vec<(f64, bool)> = Vec::new();
    let mut skipped_menu_windows: usize = 0;

    for raw_line in log_text.lines() {
        let cleaned_owned;
        let line: &str = if raw_line.contains('\x1b') {
            cleaned_owned = crate::sanitizer::strip_ansi_codes(raw_line);
            &cleaned_owned
        } else {
            raw_line
        };
        let line_ts = extract_line_timestamp_secs(line).map(|mut t| {
            if let Some(first) = first_log_ts {
                // Handle midnight rollover for HH:MM:SS timestamps
                if t < first && first < 86_400.0 && t < 86_400.0 {
                    t += 86_400.0;
                }
            } else {
                first_log_ts = Some(t);
            }
            last_log_ts = Some(last_log_ts.map_or(t, |prev| prev.max(t)));
            t
        });

        if parsed.driver_from_log.is_none() {
            parsed.driver_from_log = extract_driver_from_log_line(line);
        }

        // Performance lines (`victory_gpu::host: X.X fps, ... N draws/frame`) — strictly require
        // `draws/frame >= 500` so startup/title/loading/pause menu frames (< 500 draws) are never
        // averaged into in-world FPS.
        if let Some(fps_cap) = fps_re.captures(line) {
            if let Ok(fps) = fps_cap[1].parse::<f64>() {
                if fps > 0.0 && fps <= 2000.0 {
                    let draws = draws_re.captures(line).and_then(|c| {
                        c.get(1)
                            .or_else(|| c.get(2))
                            .and_then(|m| m.as_str().parse::<u64>().ok())
                    });

                    if let Some(d) = draws {
                        let is_in_world = d >= MIN_IN_WORLD_DRAWS;
                        if let (Some(base), Some(ts)) = (first_log_ts, line_ts) {
                            timed_host_events.push(((ts - base).max(0.0), is_in_world));
                        }
                        if is_in_world {
                            let ft = ft_re
                                .captures(line)
                                .and_then(|c| c[1].parse::<f64>().ok())
                                .filter(|v| *v > 0.0)
                                .unwrap_or_else(|| 1000.0 / fps);
                            let prep = prep_re.captures(line).and_then(|c| {
                                c.get(1)
                                    .or_else(|| c.get(2))
                                    .and_then(|m| m.as_str().parse::<f64>().ok())
                            });
                            let gpu = gpu_re.captures(line).and_then(|c| {
                                c.get(1)
                                    .or_else(|| c.get(2))
                                    .and_then(|m| m.as_str().parse::<f64>().ok())
                            });
                            let copy = copy_re.captures(line).and_then(|c| {
                                c.get(1)
                                    .or_else(|| c.get(2))
                                    .and_then(|m| m.as_str().parse::<f64>().ok())
                            });

                            in_world_samples.push(HostSample {
                                fps,
                                frametime_ms: ft,
                                prep_ms: prep,
                                gpu_ms: gpu,
                                copy_ms: copy,
                                draws: Some(d),
                            });
                        } else {
                            skipped_menu_windows += 1;
                        }
                    }
                }
            }
        }

        // Memory telemetry lines (supports both MiniVI v1 structured key=val lines and
        // MiniVI v2.0 `larp-gpu` frame-stats RAM/commit + prose video-memory lines).
        if let Some(ded) = extract_dedicated_in_use_mb(line, dedicated_re, budget_re) {
            if (16..=262_144).contains(&ded) {
                parsed.memory.peak_dedicated_vram_mb = Some(
                    parsed
                        .memory
                        .peak_dedicated_vram_mb
                        .map_or(ded, |cur| cur.max(ded)),
                );
            }
        }
        if let Some(bud) = extract_u64_kv(line, budget_re) {
            if (512..=262_144).contains(&bud) {
                parsed.memory.min_dxgi_budget_mb = Some(
                    parsed
                        .memory
                        .min_dxgi_budget_mb
                        .map_or(bud, |cur| cur.min(bud)),
                );
            }
        }
        if let Some((used, bud)) = extract_vram_pair(line) {
            parsed.memory.peak_dedicated_vram_mb = Some(
                parsed
                    .memory
                    .peak_dedicated_vram_mb
                    .map_or(used, |cur| cur.max(used)),
            );
            parsed.memory.min_dxgi_budget_mb = Some(
                parsed
                    .memory
                    .min_dxgi_budget_mb
                    .map_or(bud, |cur| cur.min(bud)),
            );
        }
        if let Some(sh) = extract_u64_kv(line, shared_re)
            .or_else(|| extract_u64_kv(line, shared_prose_own_re))
            .or_else(|| extract_u64_kv(line, shared_prose_used_re))
        {
            if sh <= 524_288 {
                parsed.memory.peak_shared_vram_mb = Some(
                    parsed
                        .memory
                        .peak_shared_vram_mb
                        .map_or(sh, |cur| cur.max(sh)),
                );
            }
        }
        if let Some(pc) = extract_u64_kv(line, private_commit_re)
            .or_else(|| extract_u64_kv(line, larp_commit_re))
        {
            if (1..=1_048_576).contains(&pc) {
                if parsed.memory.first_private_commit_mb.is_none() {
                    parsed.memory.first_private_commit_mb = Some(pc);
                }
                parsed.memory.last_private_commit_mb = Some(pc);
                parsed.memory.peak_private_commit_mb = Some(
                    parsed
                        .memory
                        .peak_private_commit_mb
                        .map_or(pc, |cur| cur.max(pc)),
                );
            }
        }
        if let Some(ws) = extract_u64_kv(line, working_set_re)
            .or_else(|| extract_u64_kv(line, larp_ram_re))
        {
            if (1..=1_048_576).contains(&ws) {
                parsed.memory.peak_working_set_mb = Some(
                    parsed
                        .memory
                        .peak_working_set_mb
                        .map_or(ws, |cur| cur.max(ws)),
                );
            }
        }

        // Stability counters
        let lower = line.to_ascii_lowercase();
        if lower.contains("dred") && (lower.contains("breadcrumb") || lower.contains("page fault") || lower.contains("error") || lower.contains("auto-breadcrumb")) {
            parsed.stability.dred_count += 1;
        }
        if lower.contains("dxgi_error_device_removed")
            || lower.contains("dxgi_error_device_hung")
            || lower.contains("device_removed")
            || lower.contains("device_hung")
            || lower.contains("0x887a0005")
            || lower.contains("0x887a0006")
            || lower.contains("0x887a0007")
        {
            parsed.stability.device_removed_count += 1;
        }
        let has_real_fatal = lower.contains("fatal")
            && !lower.contains("non-fatal")
            && !lower.contains("nonfatal")
            && !lower.contains("fatal=0")
            && !lower.contains("fatal: 0")
            && !lower.contains("0 fatal");
        if has_real_fatal
            || lower.contains("panicked at")
            || lower.contains("exception_access_violation")
            || lower.contains("0xc0000005")
            || lower.contains("e_outofmemory")
            || lower.contains("out of video memory")
        {
            parsed.stability.fatal_error_count += 1;
        }
        if lower.contains(" error ") || lower.starts_with("error") {
            parsed.stability.total_error_lines += 1;
        }
    }

    parsed.skipped_menu_windows = skipped_menu_windows;
    if let (Some(base), Some(last)) = (first_log_ts, last_log_ts) {
        if last >= base {
            parsed.raw_log_duration_secs = Some(round2(last - base));
        }
    }

    // Build exact disjoint in-world intervals from `draws >= 500` log windows so startup loading,
    // title screen, mid-session pause menus, and exit menus are all strictly excluded.
    let mut raw_intervals: Vec<(f64, f64, Option<f64>, Option<f64>)> = Vec::new();
    let mut cur_start: Option<f64> = None;
    let mut cur_end: f64 = 0.0;
    let mut cur_prev_menu: Option<f64> = None;
    let mut last_menu_ts: Option<f64> = None;
    for &(rel_ts, is_in_world) in &timed_host_events {
        if is_in_world {
            if cur_start.is_none() {
                cur_start = Some(rel_ts);
                cur_end = rel_ts;
                cur_prev_menu = last_menu_ts;
            } else {
                cur_end = cur_end.max(rel_ts);
            }
        } else {
            if let Some(s) = cur_start.take() {
                raw_intervals.push((s, cur_end, cur_prev_menu, Some(rel_ts)));
            }
            last_menu_ts = Some(rel_ts);
        }
    }
    if let Some(s) = cur_start.take() {
        raw_intervals.push((s, cur_end, cur_prev_menu, None));
    }

    let mut intervals: Vec<(f64, f64)> = Vec::new();
    for (idx, (mut s, mut e, prev_menu, next_menu)) in raw_intervals.into_iter().enumerate() {
        // Single-sample segment: expand conservatively while never crossing a menu timestamp.
        if (e - s).abs() < 0.001 {
            let lo = prev_menu
                .map(|m| (m + 1.0).min(s))
                .unwrap_or_else(|| (s - 5.0).max(0.0));
            let hi = next_menu
                .map(|m| (m - 1.0).max(e))
                .unwrap_or(e);
            s = lo;
            e = hi;
        }
        // Skip the first 10s of initial world-entry warmup when the initial segment is long enough.
        if idx == 0 && (e - s) >= WORLD_ENTRY_WARMUP_MIN_SPAN_SECS {
            s += WORLD_ENTRY_WARMUP_SKIP_SECS;
        }
        if e >= s {
            intervals.push((round2(s), round2(e)));
        }
    }

    if let (Some(first_seg), Some(last_seg)) = (intervals.first(), intervals.last()) {
        parsed.in_world_window_secs = Some((first_seg.0, last_seg.1));
        let total_iw: f64 = intervals.iter().map(|(a, b)| (b - a).max(0.0)).sum();
        parsed.in_world_duration_secs = Some(round2(total_iw));
        parsed.in_world_intervals = intervals;
    }

    let samples = &in_world_samples;

    if !samples.is_empty() {
        let count = samples.len();
        let avg_fps = samples.iter().map(|s| s.fps).sum::<f64>() / count as f64;
        let min_fps = samples
            .iter()
            .map(|s| s.fps)
            .fold(f64::INFINITY, f64::min);
        let max_fps = samples
            .iter()
            .map(|s| s.fps)
            .fold(f64::NEG_INFINITY, f64::max);
        let avg_ft = samples.iter().map(|s| s.frametime_ms).sum::<f64>() / count as f64;

        let mean_opt = |vals: Vec<f64>| -> Option<f64> {
            if vals.is_empty() {
                None
            } else {
                Some(vals.iter().sum::<f64>() / vals.len() as f64)
            }
        };

        parsed.performance = LabPerformanceMetrics {
            source: "log".to_owned(),
            session_duration_secs: parsed.in_world_duration_secs,
            full_session_duration_secs: parsed.raw_log_duration_secs,
            avg_fps: Some(round2(avg_fps)),
            p1_low_fps: None,
            min_fps: Some(round2(min_fps)),
            max_fps: Some(round2(max_fps)),
            avg_frametime_ms: Some(round2(avg_ft)),
            gpu_busy_ms: mean_opt(samples.iter().filter_map(|s| s.gpu_ms).collect()).map(round2),
            cpu_submit_ms: mean_opt(samples.iter().filter_map(|s| s.prep_ms).collect()).map(round2),
            copy_back_ms: mean_opt(samples.iter().filter_map(|s| s.copy_ms).collect()).map(round2),
            avg_draws_per_frame: mean_opt(
                samples
                    .iter()
                    .filter_map(|s| s.draws.map(|d| d as f64))
                    .collect(),
            )
            .map(|v| v.round()),
            sample_count: count,
        };
    } else {
        parsed.performance.source = "none".to_owned();
        parsed.performance.full_session_duration_secs = parsed.raw_log_duration_secs;
    }

    parsed
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

const MAX_TIMESERIES_POINTS: usize = 150;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayLogMetadata {
    pub file_name: String,
    pub minivi_version: Option<String>,
    pub console: Option<String>,
    pub build_kind: Option<String>,
    pub resolution: Option<String>,
    pub upscaler: Option<String>,
    pub rt_mode: Option<String>,
    pub fg_mode: Option<String>,
    pub stream_budget_mb: Option<u64>,
    pub exit_status: String, // "clean" | "crash" | "killed" | "unknown"
    pub duration_secs: Option<f64>,
    pub in_world_duration_secs: Option<f64>,
    pub shader_compile_secs: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayLogKpis {
    pub in_world_windows: usize,
    pub total_windows: usize,
    pub avg_fps: Option<f64>,
    pub median_fps: Option<f64>,
    pub p1_low_fps: Option<f64>,
    pub p5_low_fps: Option<f64>,
    pub min_fps: Option<f64>,
    pub max_fps: Option<f64>,
    pub median_prep_ms: Option<f64>,
    pub median_gpu_ms: Option<f64>,
    pub median_copyback_ms: Option<f64>,
    pub avg_copies_mb_per_frame: Option<f64>,
    pub peak_dedicated_vram_mb: Option<u64>,
    pub min_dxgi_budget_mb: Option<u64>,
    pub peak_shared_vram_mb: Option<u64>,
    pub peak_ram_mb: Option<u64>,
    pub peak_commit_mb: Option<u64>,
    pub error_count: usize,
    pub warning_count: usize,
    pub dropped_draws_total: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FpsTimePoint {
    pub t_secs: f64,
    pub fps: f64,
    pub frametime_ms: f64,
    pub prep_ms: Option<f64>,
    pub gpu_ms: Option<f64>,
    pub copyback_ms: Option<f64>,
    pub draws: u64,
    pub in_world: bool,
    pub compiling: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MemTimePoint {
    pub t_secs: f64,
    pub vram_used_mb: Option<u64>,
    pub vram_budget_mb: Option<u64>,
    pub shared_vram_mb: Option<u64>,
    pub ram_mb: Option<u64>,
    pub commit_mb: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayLogTimeSeries {
    pub metadata: PlayLogMetadata,
    pub kpis: PlayLogKpis,
    pub fps_points: Vec<FpsTimePoint>,
    pub mem_points: Vec<MemTimePoint>,
}

fn median_f64_opt(vals: &mut [f64]) -> Option<f64> {
    if vals.is_empty() {
        return None;
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    let mid = vals.len() / 2;
    let raw = if vals.len() % 2 == 1 {
        vals[mid]
    } else {
        (vals[mid - 1] + vals[mid]) / 2.0
    };
    Some(round2(raw))
}

fn percentile_sorted_asc(sorted: &[f64], p: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let idx = (((sorted.len() - 1) as f64) * p.clamp(0.0, 1.0)).floor() as usize;
    sorted.get(idx).copied().map(round2)
}

fn format_dlss_mode_label(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "dlaa" => "DLSS DLAA".to_owned(),
        "quality" => "DLSS Quality".to_owned(),
        "balanced" => "DLSS Balanced".to_owned(),
        "performance" | "perf" => "DLSS Performance".to_owned(),
        "ultra" | "ultra_performance" | "ultraperformance" => "DLSS Ultra Perf".to_owned(),
        "off" | "0" | "none" | "false" => "Off".to_owned(),
        other => format!("DLSS {}", other),
    }
}

fn format_switch_resolution_label(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "4k" | "2160" | "2160p" => "4K".to_owned(),
        "1440" | "1440p" => "1440p".to_owned(),
        "1080to1440" => "1080p->1440p".to_owned(),
        "1080" | "1080p" => "1080p".to_owned(),
        "900" | "900p" => "900p".to_owned(),
        "720" | "720p" => "720p".to_owned(),
        "626" | "626p" => "626p".to_owned(),
        "540" | "540p" => "540p".to_owned(),
        other => other.to_owned(),
    }
}

fn parse_metadata_from_header(file_name: &str, header: &ParsedLogHeader) -> PlayLogMetadata {
    let mut meta = PlayLogMetadata {
        file_name: file_name.to_owned(),
        minivi_version: header.version.clone(),
        console: header.console.clone(),
        build_kind: header.build_kind.clone(),
        exit_status: "unknown".to_owned(),
        ..Default::default()
    };

    let tokens: Vec<&str> = header.switches.split_whitespace().collect();
    let mut hw_rt: Option<bool> = None;
    let mut sw_rt = false;
    let mut dlss_val: Option<String> = None;
    let mut upscaler_code: Option<String> = None;
    let mut fg_mult: Option<String> = None;
    let mut fg_type: Option<String> = None;

    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if tok == "--series-s" {
            meta.console = Some("series-s".to_owned());
            i += 1;
            continue;
        }
        if let Some(next) = tokens.get(i + 1) {
            match tok {
                "--res" => {
                    meta.resolution = Some(format_switch_resolution_label(next));
                    i += 2;
                    continue;
                }
                "--dlss" => {
                    dlss_val = Some((*next).to_owned());
                    i += 2;
                    continue;
                }
                "--framegen" => {
                    fg_mult = Some((*next).to_owned());
                    i += 2;
                    continue;
                }
                "--fg-type" => {
                    fg_type = Some((*next).to_owned());
                    i += 2;
                    continue;
                }
                "--stream-budget" => {
                    if let Ok(mb) = next.parse::<u64>() {
                        if (256..=65_536).contains(&mb) {
                            meta.stream_budget_mb = Some(mb);
                        }
                    }
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }

        if let Some((raw_k, raw_v)) = tok.split_once('=') {
            let key_upper = raw_k.trim().to_ascii_uppercase();
            let val = raw_v.trim();
            let suffix = key_upper
                .strip_prefix("VICTORY_")
                .or_else(|| key_upper.strip_prefix("LARP_"))
                .or_else(|| key_upper.strip_prefix("MINIVI_"))
                .unwrap_or(key_upper.as_str());

            match suffix {
                "SERIES_S" => {
                    if val == "1" || val.eq_ignore_ascii_case("true") {
                        meta.console = Some("series-s".to_owned());
                    }
                }
                "RES" | "RESOLUTION" | "MENU_S_RES" => {
                    if !val.is_empty() && meta.resolution.is_none() {
                        meta.resolution = Some(format_switch_resolution_label(val));
                    }
                }
                "DLSS" => {
                    if !val.is_empty() {
                        dlss_val = Some(val.to_owned());
                    }
                }
                "UPSCALER" => {
                    if !val.is_empty() {
                        upscaler_code = Some(val.to_owned());
                    }
                }
                "HW_RT" => {
                    if val == "1" || val.eq_ignore_ascii_case("true") {
                        hw_rt = Some(true);
                    } else if val == "0" || val.eq_ignore_ascii_case("false") {
                        hw_rt = Some(false);
                    }
                }
                "RT_MODE" => match val.to_ascii_lowercase().as_str() {
                    "hw" => hw_rt = Some(true),
                    "sw" => sw_rt = true,
                    "off" => hw_rt = Some(false),
                    _ => {}
                },
                "BVH_BUILDER" | "SW_RT" | "RAYS" => {
                    if val == "1" || val.eq_ignore_ascii_case("true") {
                        sw_rt = true;
                    }
                }
                "FRAMEGEN" | "FRAME_GEN" => {
                    if !val.is_empty() {
                        fg_mult = Some(val.to_owned());
                    }
                }
                "FG_TYPE" | "FRAMEGEN_TYPE" => {
                    if !val.is_empty() {
                        fg_type = Some(val.to_owned());
                    }
                }
                "STREAM_BUDGET" => {
                    if let Ok(mb) = val.parse::<u64>() {
                        if (256..=65_536).contains(&mb) {
                            meta.stream_budget_mb = Some(mb);
                        }
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }

    // Resolve upscaler label
    if let Some(ref d) = dlss_val {
        let lower = d.to_ascii_lowercase();
        if lower != "off" && lower != "0" && lower != "none" {
            meta.upscaler = Some(format_dlss_mode_label(d));
        } else if upscaler_code.as_deref() == Some("6")
            || upscaler_code
                .as_deref()
                .is_some_and(|u| u.eq_ignore_ascii_case("fsr"))
        {
            meta.upscaler = Some("FSR".to_owned());
        } else {
            meta.upscaler = Some("Off".to_owned());
        }
    } else if let Some(ref u) = upscaler_code {
        if u == "6" || u.eq_ignore_ascii_case("fsr") {
            meta.upscaler = Some("FSR".to_owned());
        } else {
            meta.upscaler = Some(u.clone());
        }
    }

    // Resolve RT mode (remember: MiniVI v2.0 enables HW-RT by default unless HW_RT=0 is set)
    let is_v2 = is_minivi_v2_version(meta.minivi_version.as_deref());
    meta.rt_mode = match hw_rt {
        Some(true) => Some("HW-RT".to_owned()),
        Some(false) => Some("Off".to_owned()),
        None if sw_rt => Some("SW-RT".to_owned()),
        None if is_v2 => Some("HW-RT".to_owned()),
        None => Some("Off".to_owned()),
    };

    // Resolve Frame Generation label
    if let Some(ref mult_raw) = fg_mult {
        let clean = mult_raw.trim().trim_end_matches('x').trim_end_matches('X');
        if let Ok(n) = clean.parse::<u32>() {
            if n >= 2 {
                let backend = match fg_type.as_deref().map(str::to_ascii_lowercase).as_deref() {
                    Some("dlss") => " (DLSS)",
                    Some("fsr") => " (FSR)",
                    _ => "",
                };
                meta.fg_mode = Some(format!("{n}x{backend}"));
            } else {
                meta.fg_mode = Some("Off".to_owned());
            }
        } else if mult_raw.eq_ignore_ascii_case("off") || mult_raw == "0" {
            meta.fg_mode = Some("Off".to_owned());
        } else {
            meta.fg_mode = Some(mult_raw.clone());
        }
    } else {
        meta.fg_mode = Some("Off".to_owned());
    }

    meta
}

fn downsample_fps_points(raw: Vec<FpsTimePoint>, max_points: usize) -> Vec<FpsTimePoint> {
    let n = raw.len();
    if n <= max_points || max_points < 2 {
        return raw;
    }
    let mut out = Vec::with_capacity(max_points);
    for b in 0..max_points {
        let start = b * n / max_points;
        let end = ((b + 1) * n / max_points).max(start + 1).min(n);
        let slice = &raw[start..end];
        let len = slice.len() as f64;
        let t_secs = round2(slice.iter().map(|p| p.t_secs).sum::<f64>() / len);
        let fps = round2(slice.iter().map(|p| p.fps).sum::<f64>() / len);
        let frametime_ms = round2(slice.iter().map(|p| p.frametime_ms).sum::<f64>() / len);
        let avg_opt = |iter: Vec<f64>| -> Option<f64> {
            if iter.is_empty() {
                None
            } else {
                Some(round2(iter.iter().sum::<f64>() / iter.len() as f64))
            }
        };
        let prep_ms = avg_opt(slice.iter().filter_map(|p| p.prep_ms).collect());
        let gpu_ms = avg_opt(slice.iter().filter_map(|p| p.gpu_ms).collect());
        let copyback_ms = avg_opt(slice.iter().filter_map(|p| p.copyback_ms).collect());
        let draws = (slice.iter().map(|p| p.draws as f64).sum::<f64>() / len).round() as u64;
        let in_world_count = slice.iter().filter(|p| p.in_world).count();
        let in_world = in_world_count * 2 >= slice.len();
        let compiling = slice.iter().any(|p| p.compiling);
        out.push(FpsTimePoint {
            t_secs,
            fps,
            frametime_ms,
            prep_ms,
            gpu_ms,
            copyback_ms,
            draws,
            in_world,
            compiling,
        });
    }
    out
}

fn downsample_mem_points(raw: Vec<MemTimePoint>, max_points: usize) -> Vec<MemTimePoint> {
    let n = raw.len();
    if n <= max_points || max_points < 2 {
        return raw;
    }
    let mut out = Vec::with_capacity(max_points);
    for b in 0..max_points {
        let start = b * n / max_points;
        let end = ((b + 1) * n / max_points).max(start + 1).min(n);
        let slice = &raw[start..end];
        let t_secs = round2(
            slice.iter().map(|p| p.t_secs).sum::<f64>() / slice.len() as f64,
        );
        // Preserve peak usage (max) and tightest DXGI budget (min) inside each bucket so
        // VRAM spikes and budget drops are never smoothed away.
        let vram_used_mb = slice.iter().filter_map(|p| p.vram_used_mb).max();
        let vram_budget_mb = slice.iter().filter_map(|p| p.vram_budget_mb).min();
        let shared_vram_mb = slice.iter().filter_map(|p| p.shared_vram_mb).max();
        let ram_mb = slice.iter().filter_map(|p| p.ram_mb).max();
        let commit_mb = slice.iter().filter_map(|p| p.commit_mb).max();
        out.push(MemTimePoint {
            t_secs,
            vram_used_mb,
            vram_budget_mb,
            shared_vram_mb,
            ram_mb,
            commit_mb,
        });
    }
    out
}

/// Parses a `minivi-play-*.log` (both MiniVI v1 `victory` and MiniVI v2.0 `larp` formats)
/// into structured header metadata, in-world summary KPIs, and downsampled time-series arrays
/// for interactive per-run analytics charts and side-by-side run comparisons.
pub fn parse_play_log_timeseries(file_name: &str, log_text: &str) -> PlayLogTimeSeries {
    static FPS_RE: OnceLock<Regex> = OnceLock::new();
    static FT_RE: OnceLock<Regex> = OnceLock::new();
    static PREP_RE: OnceLock<Regex> = OnceLock::new();
    static GPU_RE: OnceLock<Regex> = OnceLock::new();
    static COPY_RE: OnceLock<Regex> = OnceLock::new();
    static COPIES_MB_RE: OnceLock<Regex> = OnceLock::new();
    static DRAWS_RE: OnceLock<Regex> = OnceLock::new();
    static BEING_MADE_RE: OnceLock<Regex> = OnceLock::new();
    static DROPPED_PIPE_RE: OnceLock<Regex> = OnceLock::new();
    static DROPPED_INDIRECT_RE: OnceLock<Regex> = OnceLock::new();
    static STREAM_BUDGET_RE: OnceLock<Regex> = OnceLock::new();
    static NONZERO_EXIT_RE: OnceLock<Regex> = OnceLock::new();
    static DEDICATED_RE: OnceLock<Regex> = OnceLock::new();
    static BUDGET_RE: OnceLock<Regex> = OnceLock::new();
    static SHARED_RE: OnceLock<Regex> = OnceLock::new();
    static SHARED_PROSE_OWN_RE: OnceLock<Regex> = OnceLock::new();
    static SHARED_PROSE_USED_RE: OnceLock<Regex> = OnceLock::new();
    static PRIVATE_COMMIT_RE: OnceLock<Regex> = OnceLock::new();
    static WORKING_SET_RE: OnceLock<Regex> = OnceLock::new();
    static LARP_RAM_RE: OnceLock<Regex> = OnceLock::new();
    static LARP_COMMIT_RE: OnceLock<Regex> = OnceLock::new();

    let fps_re = FPS_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d{1,4}(?:\.\d{1,2})?)\s*fps,").expect("valid fps regex")
    });
    let ft_re = FT_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d+(?:\.\d+)?)\s*ms/frame\b").expect("valid frametime regex")
    });
    let prep_re = PREP_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:\bpreparing\s*[:=]?\s*(\d+(?:\.\d+)?)\s*ms\b|\b(\d+(?:\.\d+)?)\s*(?:ms\s+)?preparing\b)")
            .expect("valid preparing regex")
    });
    let gpu_re = GPU_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:\bgpu\s*[:=]?\s*(\d+(?:\.\d+)?)\s*ms\b|\b(\d+(?:\.\d+)?)\s*(?:ms\s+)?on\s+the\s+gpu\b)")
            .expect("valid gpu ms regex")
    });
    let copy_re = COPY_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:\bcopy(?:ing)?[\-_ ]?back\s*[:=]?\s*(\d+(?:\.\d+)?)\s*ms\b|\b(\d+(?:\.\d+)?)\s*(?:ms\s+)?copy(?:ing)?[\-_ ]?back\b)")
            .expect("valid copyback regex")
    });
    let copies_mb_re = COPIES_MB_RE.get_or_init(|| {
        Regex::new(r"(?i)\bcopies\s+\d+(?:\.\d+)?\s*ms\s+(\d+(?:\.\d+)?)\s*m(?:i)?b\b")
            .expect("valid copies mb regex")
    });
    let draws_re = DRAWS_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:\b(\d+)\s+draws(?:/frame)?\b|\bdraws\s*[:=]\s*(\d+)\b)")
            .expect("valid draws regex")
    });
    let being_made_re = BEING_MADE_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d+)\s+being\s+made\b").expect("valid being made regex")
    });
    let dropped_pipe_re = DROPPED_PIPE_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d+)\s+without\s+a\s+host\s+pipeline\b")
            .expect("valid dropped pipeline regex")
    });
    let dropped_indirect_re = DROPPED_INDIRECT_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d+)\s+indirect\s+executions?\b")
            .expect("valid dropped indirect regex")
    });
    let stream_budget_re = STREAM_BUDGET_RE.get_or_init(|| {
        Regex::new(
            r"(?i)(?:\b(?:LARP_|VICTORY_|MINIVI_)?STREAM_BUDGET\s*=\s*(\d+)\b|--stream-budget\s+(\d+)\b|\bstream\s+budget(?:\s+of|\s*[:=])?\s*(\d+)\s*m(?:i)?b\b)",
        )
        .expect("valid stream budget regex")
    });
    let nonzero_exit_re = NONZERO_EXIT_RE.get_or_init(|| {
        Regex::new(r"(?i)\bexited\s+with\s+code\s+(-?[1-9]\d*)\b")
            .expect("valid nonzero exit regex")
    });
    let dedicated_re = DEDICATED_RE.get_or_init(|| {
        Regex::new(r"(?i)\bdedicated_mb\s*=\s*(\d+)\b").expect("valid dedicated_mb regex")
    });
    let budget_re = BUDGET_RE
        .get_or_init(|| Regex::new(r"(?i)\bbudget_mb\s*=\s*(\d+)\b").expect("valid budget_mb regex"));
    let shared_re = SHARED_RE
        .get_or_init(|| Regex::new(r"(?i)\bshared_mb\s*=\s*(\d+)\b").expect("valid shared_mb regex"));
    let shared_prose_own_re = SHARED_PROSE_OWN_RE.get_or_init(|| {
        Regex::new(
            r"(?i)\bthe PC's shared with the card:\s*budget\s+\d+\s*m(?:i)?b,\s*in\s+use\s+(\d+)\s*m(?:i)?b\b",
        )
        .expect("valid shared prose own regex")
    });
    let shared_prose_used_re = SHARED_PROSE_USED_RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(\d+)\s*m(?:i)?b\s+of\s+the\s+PC's\s+(?:memory\s+shared\s+with\s+it|shared\s+memory)\b",
        )
        .expect("valid shared prose used regex")
    });
    let private_commit_re = PRIVATE_COMMIT_RE.get_or_init(|| {
        Regex::new(r"(?i)\bprivate_commit_mb\s*=\s*(\d+)\b").expect("valid private_commit_mb regex")
    });
    let working_set_re = WORKING_SET_RE.get_or_init(|| {
        Regex::new(r"(?i)\bworking_set_mb\s*=\s*(\d+)\b").expect("valid working_set_mb regex")
    });
    let larp_ram_re = LARP_RAM_RE.get_or_init(|| {
        Regex::new(r"(?i)\bRAM\s+(\d+)\s*M(?:i)?B\b").expect("valid larp RAM regex")
    });
    let larp_commit_re = LARP_COMMIT_RE.get_or_init(|| {
        Regex::new(r"(?i)\bcommit\s+(\d+)\s*M(?:i)?B\b").expect("valid larp commit regex")
    });

    let header = log_text
        .lines()
        .next()
        .map(parse_run_log_header)
        .unwrap_or_default();
    let mut metadata = parse_metadata_from_header(file_name, &header);

    let mut raw_fps: Vec<FpsTimePoint> = Vec::new();
    let mut raw_mem: Vec<MemTimePoint> = Vec::new();
    let mut in_world_copies_mb: Vec<f64> = Vec::new();

    let mut first_log_ts: Option<f64> = None;
    let mut last_log_ts: Option<f64> = None;
    let mut synthetic_t: f64 = 0.0;
    let mut saw_any_fps = false;

    let mut kpis = PlayLogKpis::default();
    let mut saw_crash = false;
    let mut saw_killed = false;
    let mut saw_clean_exit = false;

    for raw_line in log_text.lines() {
        let cleaned_owned;
        let line: &str = if raw_line.contains('\x1b') {
            cleaned_owned = crate::sanitizer::strip_ansi_codes(raw_line);
            &cleaned_owned
        } else {
            raw_line
        };

        let parsed_ts = extract_line_timestamp_secs(line).map(|mut t| {
            if let Some(first) = first_log_ts {
                if t < first && first < 86_400.0 && t < 86_400.0 {
                    t += 86_400.0;
                }
            } else {
                first_log_ts = Some(t);
            }
            last_log_ts = Some(last_log_ts.map_or(t, |prev| prev.max(t)));
            t
        });

        let has_fps_window = fps_re.is_match(line);
        let cur_t: f64 = if let (Some(base), Some(ts)) = (first_log_ts, parsed_ts) {
            let rel = (ts - base).max(0.0);
            synthetic_t = synthetic_t.max(rel);
            rel
        } else {
            if has_fps_window {
                if saw_any_fps {
                    synthetic_t += 5.0;
                }
                saw_any_fps = true;
            }
            synthetic_t
        };

        if metadata.stream_budget_mb.is_none() {
            if let Some(cap) = stream_budget_re.captures(line) {
                if let Some(mb) = cap
                    .get(1)
                    .or_else(|| cap.get(2))
                    .or_else(|| cap.get(3))
                    .and_then(|m| m.as_str().parse::<u64>().ok())
                {
                    if (256..=65_536).contains(&mb) {
                        metadata.stream_budget_mb = Some(mb);
                    }
                }
            }
        }

        // 1. Frame-stats time point (`fps, ... draws/frame`)
        if let Some(fps_cap) = fps_re.captures(line) {
            if let Ok(fps) = fps_cap[1].parse::<f64>() {
                if fps > 0.0 && fps <= 2000.0 {
                    let draws = draws_re.captures(line).and_then(|c| {
                        c.get(1)
                            .or_else(|| c.get(2))
                            .and_then(|m| m.as_str().parse::<u64>().ok())
                    });
                    if let Some(d) = draws {
                        let in_world = d >= MIN_IN_WORLD_DRAWS;
                        let ft = ft_re
                            .captures(line)
                            .and_then(|c| c[1].parse::<f64>().ok())
                            .filter(|v| *v > 0.0)
                            .unwrap_or_else(|| 1000.0 / fps);
                        let prep = prep_re.captures(line).and_then(|c| {
                            c.get(1)
                                .or_else(|| c.get(2))
                                .and_then(|m| m.as_str().parse::<f64>().ok())
                        });
                        let gpu = gpu_re.captures(line).and_then(|c| {
                            c.get(1)
                                .or_else(|| c.get(2))
                                .and_then(|m| m.as_str().parse::<f64>().ok())
                        });
                        let copy = copy_re.captures(line).and_then(|c| {
                            c.get(1)
                                .or_else(|| c.get(2))
                                .and_then(|m| m.as_str().parse::<f64>().ok())
                        });
                        let being_made = extract_u64_kv(line, being_made_re).unwrap_or(0);
                        let dropped_pipe = extract_u64_kv(line, dropped_pipe_re).unwrap_or(0);
                        let dropped_indirect =
                            extract_u64_kv(line, dropped_indirect_re).unwrap_or(0);
                        let compiling = being_made > 0
                            || (being_made_re.find(line).is_none() && dropped_pipe > 0);

                        kpis.dropped_draws_total = kpis
                            .dropped_draws_total
                            .saturating_add(dropped_pipe)
                            .saturating_add(dropped_indirect);

                        if in_world {
                            if let Some(cm) = copies_mb_re
                                .captures(line)
                                .and_then(|c| c[1].parse::<f64>().ok())
                                .filter(|v| v.is_finite() && *v >= 0.0 && *v <= 100_000.0)
                            {
                                in_world_copies_mb.push(cm);
                            }
                        }

                        raw_fps.push(FpsTimePoint {
                            t_secs: round2(cur_t),
                            fps: round2(fps),
                            frametime_ms: round2(ft),
                            prep_ms: prep.map(round2),
                            gpu_ms: gpu.map(round2),
                            copyback_ms: copy.map(round2),
                            draws: d,
                            in_world,
                            compiling,
                        });
                    }
                }
            }
        }

        // 2. Memory time point (VRAM used/budget, shared VRAM, RAM/working set, commit)
        let mut vram_used: Option<u64> = extract_dedicated_in_use_mb(line, dedicated_re, budget_re)
            .filter(|v| (16..=262_144).contains(v));
        let mut vram_budget: Option<u64> = extract_u64_kv(line, budget_re)
            .filter(|v| (512..=262_144).contains(v));
        if let Some((u, b)) = extract_vram_pair(line) {
            vram_used = Some(vram_used.map_or(u, |cur| cur.max(u)));
            vram_budget = Some(vram_budget.map_or(b, |cur| cur.min(b)));
        }
        let shared_vram: Option<u64> = extract_u64_kv(line, shared_re)
            .or_else(|| extract_u64_kv(line, shared_prose_own_re))
            .or_else(|| extract_u64_kv(line, shared_prose_used_re))
            .filter(|v| *v <= 524_288);
        let ram_mb: Option<u64> = extract_u64_kv(line, working_set_re)
            .or_else(|| extract_u64_kv(line, larp_ram_re))
            .filter(|v| (1..=1_048_576).contains(v));
        let commit_mb: Option<u64> = extract_u64_kv(line, private_commit_re)
            .or_else(|| extract_u64_kv(line, larp_commit_re))
            .filter(|v| (1..=1_048_576).contains(v));

        if let Some(u) = vram_used {
            kpis.peak_dedicated_vram_mb =
                Some(kpis.peak_dedicated_vram_mb.map_or(u, |cur| cur.max(u)));
        }
        if let Some(b) = vram_budget {
            kpis.min_dxgi_budget_mb = Some(kpis.min_dxgi_budget_mb.map_or(b, |cur| cur.min(b)));
        }
        if let Some(s) = shared_vram {
            kpis.peak_shared_vram_mb = Some(kpis.peak_shared_vram_mb.map_or(s, |cur| cur.max(s)));
        }
        if let Some(r) = ram_mb {
            kpis.peak_ram_mb = Some(kpis.peak_ram_mb.map_or(r, |cur| cur.max(r)));
        }
        if let Some(c) = commit_mb {
            kpis.peak_commit_mb = Some(kpis.peak_commit_mb.map_or(c, |cur| cur.max(c)));
        }

        if vram_used.is_some()
            || vram_budget.is_some()
            || shared_vram.is_some()
            || ram_mb.is_some()
            || commit_mb.is_some()
        {
            let t_rounded = round2(cur_t);
            let merged = if let Some(last) = raw_mem.last_mut() {
                if (last.t_secs - t_rounded).abs() < 0.5 {
                    if let Some(u) = vram_used {
                        last.vram_used_mb = Some(last.vram_used_mb.map_or(u, |cur| cur.max(u)));
                    }
                    if let Some(b) = vram_budget {
                        last.vram_budget_mb =
                            Some(last.vram_budget_mb.map_or(b, |cur| cur.min(b)));
                    }
                    if let Some(s) = shared_vram {
                        last.shared_vram_mb =
                            Some(last.shared_vram_mb.map_or(s, |cur| cur.max(s)));
                    }
                    if let Some(r) = ram_mb {
                        last.ram_mb = Some(last.ram_mb.map_or(r, |cur| cur.max(r)));
                    }
                    if let Some(c) = commit_mb {
                        last.commit_mb = Some(last.commit_mb.map_or(c, |cur| cur.max(c)));
                    }
                    true
                } else {
                    false
                }
            } else {
                false
            };

            if !merged {
                raw_mem.push(MemTimePoint {
                    t_secs: t_rounded,
                    vram_used_mb: vram_used,
                    vram_budget_mb: vram_budget,
                    shared_vram_mb: shared_vram,
                    ram_mb,
                    commit_mb,
                });
            }
        }

        // 3. Error / warning / exit classification
        let lower = line.to_ascii_lowercase();
        let is_dred = lower.contains("dred")
            && (lower.contains("breadcrumb")
                || lower.contains("page fault")
                || lower.contains("error")
                || lower.contains("auto-breadcrumb"));
        let is_dev_rem = lower.contains("dxgi_error_device_removed")
            || lower.contains("dxgi_error_device_hung")
            || lower.contains("device_removed")
            || lower.contains("device_hung")
            || lower.contains("0x887a0005")
            || lower.contains("0x887a0006")
            || lower.contains("0x887a0007");
        let has_real_fatal = lower.contains("fatal")
            && !lower.contains("non-fatal")
            && !lower.contains("nonfatal")
            && !lower.contains("fatal=0")
            && !lower.contains("fatal: 0")
            && !lower.contains("0 fatal");
        let is_fatal = has_real_fatal
            || lower.contains("panicked at")
            || lower.contains("exception_access_violation")
            || lower.contains("0xc0000005")
            || lower.contains("e_outofmemory")
            || lower.contains("out of video memory");

        if is_dred || is_dev_rem || is_fatal || nonzero_exit_re.is_match(line) {
            saw_crash = true;
        }
        if lower.contains("stopped by user")
            || lower.contains("terminated by user")
            || lower.contains("killed by user")
        {
            saw_killed = true;
        }
        if lower.contains("exited with code 0")
            || lower.contains("exit code 0")
            || lower.contains("clean exit")
        {
            saw_clean_exit = true;
        }

        if lower.contains(" error ")
            || lower.starts_with("error")
            || lower.contains("[error]")
            || is_fatal
            || is_dev_rem
        {
            kpis.error_count += 1;
        } else if lower.contains(" warn ")
            || lower.starts_with("warn")
            || lower.contains("[warn]")
        {
            kpis.warning_count += 1;
        }
    }

    // Compute exact durations (total, in-world, shader-compile) from un-downsampled points
    let duration_secs = match (first_log_ts, last_log_ts) {
        (Some(base), Some(last)) if last >= base => Some(round2(last - base)),
        _ if !raw_fps.is_empty() => {
            let max_t = raw_fps
                .last()
                .map(|p| p.t_secs)
                .unwrap_or(0.0)
                .max(raw_mem.last().map(|p| p.t_secs).unwrap_or(0.0));
            Some(round2(max_t + 5.0))
        }
        _ => None,
    };

    let mut in_world_secs = 0.0_f64;
    let mut compile_secs = 0.0_f64;
    for (idx, pt) in raw_fps.iter().enumerate() {
        let dt = if idx > 0 {
            let gap = (pt.t_secs - raw_fps[idx - 1].t_secs).max(0.0);
            if gap > 0.0 && gap <= 60.0 {
                gap
            } else {
                5.0
            }
        } else {
            5.0
        };
        if pt.in_world {
            in_world_secs += dt;
        }
        if pt.compiling {
            compile_secs += dt;
        }
    }
    metadata.duration_secs = duration_secs;
    metadata.in_world_duration_secs = (in_world_secs > 0.0).then_some(round2(in_world_secs));
    metadata.shader_compile_secs = (compile_secs > 0.0).then_some(round2(compile_secs));

    metadata.exit_status = if saw_crash {
        "crash".to_owned()
    } else if saw_killed {
        "killed".to_owned()
    } else if saw_clean_exit || !raw_fps.is_empty() {
        "clean".to_owned()
    } else {
        "unknown".to_owned()
    };

    // Compute in-world KPIs from full un-downsampled samples
    kpis.total_windows = raw_fps.len();
    let iw: Vec<&FpsTimePoint> = raw_fps.iter().filter(|p| p.in_world).collect();
    kpis.in_world_windows = iw.len();
    if !iw.is_empty() {
        let mut fps_vals: Vec<f64> = iw.iter().map(|p| p.fps).collect();
        let sum: f64 = fps_vals.iter().sum();
        kpis.avg_fps = Some(round2(sum / fps_vals.len() as f64));
        fps_vals.sort_by(|a, b| a.total_cmp(b));
        kpis.min_fps = fps_vals.first().copied().map(round2);
        kpis.max_fps = fps_vals.last().copied().map(round2);
        kpis.median_fps = median_f64_opt(&mut fps_vals);
        kpis.p1_low_fps = percentile_sorted_asc(&fps_vals, 0.01);
        kpis.p5_low_fps = percentile_sorted_asc(&fps_vals, 0.05);

        let mut preps: Vec<f64> = iw.iter().filter_map(|p| p.prep_ms).collect();
        let mut gpus: Vec<f64> = iw.iter().filter_map(|p| p.gpu_ms).collect();
        let mut copies: Vec<f64> = iw.iter().filter_map(|p| p.copyback_ms).collect();
        kpis.median_prep_ms = median_f64_opt(&mut preps);
        kpis.median_gpu_ms = median_f64_opt(&mut gpus);
        kpis.median_copyback_ms = median_f64_opt(&mut copies);
        if !in_world_copies_mb.is_empty() {
            kpis.avg_copies_mb_per_frame = Some(round2(
                in_world_copies_mb.iter().sum::<f64>() / in_world_copies_mb.len() as f64,
            ));
        }
    }

    PlayLogTimeSeries {
        metadata,
        kpis,
        fps_points: downsample_fps_points(raw_fps, MAX_TIMESERIES_POINTS),
        mem_points: downsample_mem_points(raw_mem, MAX_TIMESERIES_POINTS),
    }
}

/// Formats a duration in seconds as `Xm Ys` (or `Ys` when under 60s), e.g., `4m 12s`.
pub fn format_duration_mmss(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let mins = total / 60;
    let rem = total % 60;
    if mins > 0 {
        format!("{mins}m {rem:02}s")
    } else {
        format!("{rem}s")
    }
}

/// Returns the sibling `-inworld.csv` output path for a raw PresentMon capture CSV.
#[allow(dead_code)]
pub fn trimmed_inworld_csv_path(raw_csv: &Path) -> PathBuf {
    let stem = raw_csv
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("presentmon");
    if stem.to_ascii_lowercase().ends_with("-inworld") {
        return raw_csv.to_path_buf();
    }
    raw_csv.with_file_name(format!("{stem}-inworld.csv"))
}

/// Computes realistic sustained peak FPS (`max_fps`) from a PresentMon frame sequence:
/// - For clips >= 2.0 seconds: takes the maximum sustained 1-second rolling window FPS
///   (`frames / exact_dt` over every >= 1.0s span in the CSV), preventing single-frame glitch or
///   double-present spikes from producing fake 60+/100+ FPS readings.
/// - For clips < 2.0 seconds: falls back to the 1% High (99th-percentile fastest) frametime
///   rather than the single fastest raw frame `sorted[0]`.
pub fn compute_sustained_1s_max_fps(
    timestamps: &[Option<f64>],
    frametimes: &[f64],
    sorted_frametimes: &[f64],
) -> Option<f64> {
    let n = frametimes.len();
    if n == 0 {
        return None;
    }

    // Build a monotonic time axis in seconds (prefer exact PresentMon timestamps when monotonic,
    // otherwise cumulative frametimes in seconds).
    let use_raw_ts = timestamps.len() == n
        && timestamps.iter().all(|t| t.is_some_and(f64::is_finite))
        && timestamps
            .windows(2)
            .all(|w| w[1].unwrap_or(0.0) >= w[0].unwrap_or(0.0));

    let times: Vec<f64> = if use_raw_ts {
        timestamps.iter().map(|t| t.unwrap_or(0.0)).collect()
    } else {
        let mut acc = 0.0_f64;
        let mut out = Vec::with_capacity(n);
        for &ft in frametimes {
            out.push(acc);
            acc += ft / 1000.0;
        }
        out
    };

    let total_span = if n >= 2 {
        (times[n - 1] - times[0]).max(0.0)
    } else {
        0.0
    };

    if total_span >= 2.0 {
        let mut left = 0usize;
        let mut best_fps = 0.0_f64;
        for right in 1..n {
            while left + 1 < right && (times[right] - times[left + 1]) >= 1.0 {
                left += 1;
            }
            let dt = times[right] - times[left];
            if dt >= 1.0 {
                let fps = ((right - left) as f64) / dt;
                if fps.is_finite() && fps > best_fps {
                    best_fps = fps;
                }
            }
        }
        if best_fps > 0.0 {
            return Some(round2(best_fps));
        }
    }

    // Short-clip (< 2s) fallback: 99th-percentile fastest (1% High) frametime, skipping single
    // glitch frame at index 0 whenever at least 2 frames are present.
    let p01_idx = if n >= 2 {
        ((((n - 1) as f64) * 0.01).ceil() as usize).clamp(1, n - 1)
    } else {
        0
    };
    let p01_ft = sorted_frametimes[p01_idx];
    if p01_ft > 0.0 && p01_ft.is_finite() {
        Some(round2(1000.0 / p01_ft))
    } else {
        None
    }
}

const FRAMETIME_HEADER_CANDIDATES: &[&str] = &[
    "msbetweenpresents",
    "frametime",
    "msbetweenappstart",
    "msbetweendisplaychange",
];

fn detect_csv_delimiter_and_headers(raw_header_line: &str) -> (char, Vec<String>) {
    let header_line = raw_header_line.strip_prefix('\u{feff}').unwrap_or(raw_header_line);
    let comma_headers: Vec<String> = header_line
        .split(',')
        .map(|h| h.trim().trim_matches('"').to_ascii_lowercase())
        .collect();
    if comma_headers
        .iter()
        .any(|h| FRAMETIME_HEADER_CANDIDATES.contains(&h.as_str()))
    {
        return (',', comma_headers);
    }
    if header_line.contains(';') {
        let semi_headers: Vec<String> = header_line
            .split(';')
            .map(|h| h.trim().trim_matches('"').to_ascii_lowercase())
            .collect();
        if semi_headers
            .iter()
            .any(|h| FRAMETIME_HEADER_CANDIDATES.contains(&h.as_str()))
        {
            return (';', semi_headers);
        }
    }
    (',', comma_headers)
}

fn parse_csv_f64(raw: &str, delim: char) -> Option<f64> {
    let clean = raw.trim().trim_matches('"');
    if clean.is_empty() {
        return None;
    }
    if let Ok(v) = clean.parse::<f64>() {
        return Some(v);
    }
    if delim == ';' && clean.contains(',') {
        return clean.replace(',', ".").parse::<f64>().ok();
    }
    None
}

fn summarize_frametime_samples(
    timestamps: &[Option<f64>],
    frametimes: &[f64],
    gpu_busys: &[f64],
    cpu_busys: &[f64],
) -> ParsedPresentMon {
    let valid_frames = frametimes.len();
    let first_ts = timestamps.iter().flatten().copied().next();
    let last_ts = timestamps.iter().rev().flatten().copied().next();
    let duration_secs = match (first_ts, last_ts) {
        (Some(a), Some(b)) if b > a => b - a,
        _ => frametimes.iter().sum::<f64>() / 1000.0,
    };

    let (avg_fps, p1_low_fps, min_fps, max_fps, avg_ft) = if valid_frames > 0 {
        let sum_ft: f64 = frametimes.iter().sum();
        let mean_ft = sum_ft / valid_frames as f64;
        let mut sorted = frametimes.to_vec();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let max_ft = sorted[valid_frames - 1];
        let p99_idx = (((valid_frames - 1) as f64) * 0.99).ceil() as usize;
        let p99_ft = sorted[p99_idx.min(valid_frames - 1)];
        let sustained_max_fps = compute_sustained_1s_max_fps(timestamps, frametimes, &sorted);
        (
            Some(round2(1000.0 / mean_ft)),
            Some(round2(1000.0 / p99_ft)),
            Some(round2(1000.0 / max_ft)),
            sustained_max_fps,
            Some(round2(mean_ft)),
        )
    } else {
        (None, None, None, None, None)
    };

    let gpu_busy_ms = if !gpu_busys.is_empty() {
        Some(round2(gpu_busys.iter().sum::<f64>() / gpu_busys.len() as f64))
    } else {
        None
    };
    let cpu_submit_ms = if !cpu_busys.is_empty() {
        Some(round2(cpu_busys.iter().sum::<f64>() / cpu_busys.len() as f64))
    } else {
        None
    };

    let ready =
        duration_secs >= PRESENTMON_MIN_DURATION_SECS && valid_frames >= PRESENTMON_MIN_VALID_FRAMES;

    ParsedPresentMon {
        duration_secs: round2(duration_secs),
        raw_duration_secs: round2(duration_secs),
        excluded_duration_secs: 0.0,
        valid_frames,
        total_frames: valid_frames,
        excluded_frames: 0,
        ready,
        avg_fps,
        p1_low_fps,
        min_fps,
        max_fps,
        avg_frametime_ms: avg_ft,
        gpu_busy_ms,
        cpu_submit_ms,
    }
}

/// Parses an untouched PresentMon CSV directly (supports PresentMon v1 & v2 header schemas,
/// optional UTF-8 BOM, and semicolon-delimited CapFrameX CSV exports) with exact 1-to-1 parity
/// across all valid rows in the file:
/// - Never edits or deletes rows from the CSV.
/// - Computes `avg_fps`, `p1_low_fps`, `min_fps`, and sustained 1-second `max_fps` directly from
///   the exact CSV rows so copyable Lab Runs stats match the CSV 1-to-1.
pub fn parse_presentmon_csv(csv_text: &str) -> Result<ParsedPresentMon> {
    let clean_text = csv_text.strip_prefix('\u{feff}').unwrap_or(csv_text);
    let mut lines = clean_text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| anyhow::anyhow!("PresentMon CSV is empty"))?;
    let (delim, headers) = detect_csv_delimiter_and_headers(header_line);

    let find_col = |names: &[&str]| -> Option<usize> {
        headers
            .iter()
            .position(|h| names.iter().any(|n| h == n))
    };

    let time_col = find_col(&["timeinseconds", "cpustarttime", "cpustarttimeinseconds"]);
    let ft_col = find_col(FRAMETIME_HEADER_CANDIDATES).ok_or_else(|| {
        anyhow::anyhow!(
            "PresentMon CSV missing frametime column (expected MsBetweenPresents or FrameTime)"
        )
    })?;
    let gpu_busy_col = find_col(&["msgpubusy", "gpubusy", "msgputime", "gputime"]);
    let cpu_busy_col = find_col(&[
        "mscpubusy",
        "cpubusy",
        "msuntilrendercomplete",
        "msinpresentapi",
    ]);

    let mut timestamps: Vec<Option<f64>> = Vec::new();
    let mut frametimes: Vec<f64> = Vec::new();
    let mut gpu_busys: Vec<f64> = Vec::new();
    let mut cpu_busys: Vec<f64> = Vec::new();

    for line in lines {
        let cols: Vec<&str> = line.split(delim).collect();
        let Some(ft_raw) = cols.get(ft_col) else {
            continue;
        };
        let Some(ft) = parse_csv_f64(ft_raw, delim) else {
            continue;
        };
        if !ft.is_finite() || ft <= 0.0 || ft >= 10_000.0 {
            continue;
        }
        let ts = time_col.and_then(|ti| {
            cols.get(ti)
                .and_then(|s| parse_csv_f64(s, delim))
                .filter(|v| v.is_finite())
        });
        let gpu_busy = gpu_busy_col.and_then(|gi| {
            cols.get(gi)
                .and_then(|s| parse_csv_f64(s, delim))
                .filter(|v| v.is_finite() && *v >= 0.0 && *v < 10_000.0)
        });
        let cpu_busy = cpu_busy_col.and_then(|ci| {
            cols.get(ci)
                .and_then(|s| parse_csv_f64(s, delim))
                .filter(|v| v.is_finite() && *v >= 0.0 && *v < 10_000.0)
        });
        timestamps.push(ts);
        frametimes.push(ft);
        if let Some(g) = gpu_busy {
            gpu_busys.push(g);
        }
        if let Some(c) = cpu_busy {
            cpu_busys.push(c);
        }
    }

    Ok(summarize_frametime_samples(
        &timestamps,
        &frametimes,
        &gpu_busys,
        &cpu_busys,
    ))
}

fn json_get_ci<'a>(
    obj: &'a serde_json::Map<String, serde_json::Value>,
    names: &[&str],
) -> Option<&'a serde_json::Value> {
    for &name in names {
        if let Some(v) = obj.get(name) {
            return Some(v);
        }
    }
    for &name in names {
        if let Some((_, v)) = obj.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)) {
            return Some(v);
        }
    }
    None
}

fn json_f64_at(arr: Option<&Vec<serde_json::Value>>, idx: usize) -> Option<f64> {
    arr?.get(idx)?.as_f64().filter(|v| v.is_finite())
}

fn extract_capframex_samples(
    json_text: &str,
) -> Result<(Vec<Option<f64>>, Vec<f64>, Vec<f64>, Vec<f64>)> {
    let clean = json_text.strip_prefix('\u{feff}').unwrap_or(json_text).trim();
    if clean.is_empty() {
        anyhow::bail!("CapFrameX JSON capture is empty");
    }
    let root: serde_json::Value =
        serde_json::from_str(clean).context("parsing CapFrameX JSON capture")?;
    let root_obj = root
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("CapFrameX JSON root must be an object"))?;

    let mut capture_datas: Vec<&serde_json::Map<String, serde_json::Value>> = Vec::new();
    if let Some(runs) = json_get_ci(root_obj, &["Runs"]).and_then(|v| v.as_array()) {
        for run in runs {
            if let Some(run_obj) = run.as_object() {
                if let Some(cd) =
                    json_get_ci(run_obj, &["CaptureData"]).and_then(|v| v.as_object())
                {
                    capture_datas.push(cd);
                }
            }
        }
    }
    if capture_datas.is_empty() {
        if let Some(cd) = json_get_ci(root_obj, &["CaptureData"]).and_then(|v| v.as_object()) {
            capture_datas.push(cd);
        }
    }
    if capture_datas.is_empty() {
        anyhow::bail!(
            "CapFrameX JSON missing CaptureData (expected Runs[].CaptureData or top-level CaptureData)"
        );
    }

    let mut timestamps: Vec<Option<f64>> = Vec::new();
    let mut frametimes: Vec<f64> = Vec::new();
    let mut gpu_busys: Vec<f64> = Vec::new();
    let mut cpu_busys: Vec<f64> = Vec::new();
    let mut prev_last_ts: Option<f64> = None;

    for cd in capture_datas {
        let Some(ft_arr) = json_get_ci(
            cd,
            &[
                "MsBetweenPresents",
                "MsBetweenDisplayChange",
                "FrameTime",
                "MsBetweenAppStart",
            ],
        )
        .and_then(|v| v.as_array()) else {
            continue;
        };
        let ts_arr = json_get_ci(
            cd,
            &["TimeInSeconds", "CpuStartTime", "CpuStartTimeInSeconds"],
        )
        .and_then(|v| v.as_array());
        let gpu_arr = json_get_ci(cd, &["GpuBusy", "MsGpuBusy", "GpuTime", "MsGpuTime"])
            .and_then(|v| v.as_array());
        let cpu_arr = json_get_ci(
            cd,
            &[
                "CpuBusy",
                "MsCpuBusy",
                "MsUntilRenderComplete",
                "MsInPresentAPI",
            ],
        )
        .and_then(|v| v.as_array());

        // Keep timestamps monotonic across multi-run CapFrameX files where each run restarts at 0s.
        let first_run_ts = ts_arr.and_then(|arr| {
            arr.iter()
                .find_map(|v| v.as_f64().filter(|x| x.is_finite()))
        });
        let ts_offset = match (prev_last_ts, first_run_ts) {
            (Some(prev), Some(first)) if first <= prev => {
                let step = ft_arr
                    .first()
                    .and_then(|v| v.as_f64())
                    .filter(|v| v.is_finite() && *v > 0.0 && *v < 10_000.0)
                    .map(|ms| ms / 1000.0)
                    .unwrap_or(0.016);
                (prev - first) + step
            }
            _ => 0.0,
        };

        let mut run_last_ts: Option<f64> = None;
        for (i, val) in ft_arr.iter().enumerate() {
            let Some(ft) = val.as_f64() else {
                continue;
            };
            if !ft.is_finite() || ft <= 0.0 || ft >= 10_000.0 {
                continue;
            }
            let ts = json_f64_at(ts_arr, i).map(|t| t + ts_offset);
            if let Some(t) = ts {
                run_last_ts = Some(t);
            }
            timestamps.push(ts);
            frametimes.push(ft);
            if let Some(g) = json_f64_at(gpu_arr, i).filter(|v| *v >= 0.0 && *v < 10_000.0) {
                gpu_busys.push(g);
            }
            if let Some(c) = json_f64_at(cpu_arr, i).filter(|v| *v >= 0.0 && *v < 10_000.0) {
                cpu_busys.push(c);
            }
        }
        if let Some(last) = run_last_ts {
            prev_last_ts = Some(last);
        }
    }

    if frametimes.is_empty() {
        anyhow::bail!(
            "CapFrameX JSON contained no valid frametimes (expected MsBetweenPresents)"
        );
    }

    Ok((timestamps, frametimes, gpu_busys, cpu_busys))
}

/// Parses a native CapFrameX `.json` capture (`Runs[].CaptureData` or top-level `CaptureData`)
/// using the exact same percentile / 1% low / avg FPS / sustained max FPS math as PresentMon CSV.
pub fn parse_capframex_json(json_text: &str) -> Result<ParsedPresentMon> {
    let (timestamps, frametimes, gpu_busys, cpu_busys) = extract_capframex_samples(json_text)?;
    Ok(summarize_frametime_samples(
        &timestamps,
        &frametimes,
        &gpu_busys,
        &cpu_busys,
    ))
}

fn is_json_capture(path: &Path, text: &str) -> bool {
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    {
        return true;
    }
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(text).trim_start();
    trimmed.starts_with('{') || trimmed.starts_with('[')
}

/// Unified frametime capture dispatcher supporting both PresentMon `.csv` (comma or semicolon,
/// optional UTF-8 BOM) and native CapFrameX `.json` captures.
pub fn parse_frametime_capture(path: &Path, text: &str) -> Result<ParsedPresentMon> {
    if is_json_capture(path, text) {
        parse_capframex_json(text)
    } else {
        parse_presentmon_csv(text)
    }
}

fn detect_menu_frames_warning_from_frametimes(
    fts: &[f64],
    frame_gen_on: bool,
    capture_label: &str,
) -> Option<String> {
    if frame_gen_on || fts.len() < 30 {
        return None;
    }
    let fast_menu_count = fts.iter().filter(|&&ft| ft < 10.0).count();
    let mut sorted = fts.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median_ft = sorted[sorted.len() / 2];
    let fast_ratio = (fast_menu_count as f64) / (fts.len() as f64);
    if median_ft >= 30.0 && fast_ratio >= 0.05 {
        Some(format!(
            "Heads up: {:.0}% of frames in this {capture_label} are >100 FPS (<10 ms), which usually means capture started in menus/loading. Stats match the exact {capture_label} 1:1 — press F9 once in-world for a clean capture.",
            fast_ratio * 100.0
        ))
    } else {
        None
    }
}

/// Checks whether a manually imported / raw PresentMon CSV appears to contain menu or loading
/// screen frames (e.g. >100 FPS spikes alongside a <33 FPS gameplay median when Frame Gen is off).
/// Returns an actionable warning without ever modifying the CSV or desyncing copyable stats.
pub fn detect_menu_frames_warning(
    csv_text: &str,
    frame_gen_on: bool,
) -> Option<String> {
    if frame_gen_on {
        return None;
    }
    let clean_text = csv_text.strip_prefix('\u{feff}').unwrap_or(csv_text);
    let mut lines = clean_text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines.next()?;
    let (delim, headers) = detect_csv_delimiter_and_headers(header_line);
    let ft_col = headers
        .iter()
        .position(|h| FRAMETIME_HEADER_CANDIDATES.contains(&h.as_str()))?;
    let mut fts: Vec<f64> = Vec::new();
    for line in lines {
        if let Some(raw) = line.split(delim).nth(ft_col) {
            if let Some(ft) = parse_csv_f64(raw, delim) {
                if ft.is_finite() && ft > 0.0 && ft < 10_000.0 {
                    fts.push(ft);
                }
            }
        }
    }
    detect_menu_frames_warning_from_frametimes(&fts, frame_gen_on, "CSV")
}

pub fn detect_capture_menu_frames_warning(
    path: &Path,
    text: &str,
    frame_gen_on: bool,
) -> Option<String> {
    if frame_gen_on {
        return None;
    }
    if is_json_capture(path, text) {
        let (_, fts, _, _) = extract_capframex_samples(text).ok()?;
        detect_menu_frames_warning_from_frametimes(&fts, frame_gen_on, "capture")
    } else {
        detect_menu_frames_warning(text, frame_gen_on)
    }
}

/// Parses a PresentMon CSV and restricts frame stats to confirmed in-world intervals.
#[allow(dead_code)]
pub fn parse_presentmon_csv_filtered(
    csv_text: &str,
    filter: &PresentMonFilter,
) -> Result<ParsedPresentMon> {
    let (parsed, _trimmed) = filter_presentmon_csv(csv_text, filter)?;
    Ok(parsed)
}

/// Parses a PresentMon CSV, filters rows strictly to confirmed in-world intervals (`draws >= 500`,
/// skipping initial 10s world-entry warmup, mid-session pause menus, and implausible `< 1.0 ms`
/// / pause-transition spikes), computes all FPS & timing stats strictly from kept in-world frames,
/// AND returns a trimmed in-world-only CSV preserving the exact original header and columns.
#[allow(dead_code)]
pub fn filter_presentmon_csv(
    csv_text: &str,
    filter: &PresentMonFilter,
) -> Result<(ParsedPresentMon, String)> {
    let mut lines = csv_text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| anyhow::anyhow!("PresentMon CSV is empty"))?;
    let headers: Vec<String> = header_line
        .split(',')
        .map(|h| h.trim().trim_matches('"').to_ascii_lowercase())
        .collect();

    let find_col = |names: &[&str]| -> Option<usize> {
        headers
            .iter()
            .position(|h| names.iter().any(|n| h == n))
    };

    let time_col = find_col(&["timeinseconds", "cpustarttime", "cpustarttimeinseconds"]);
    let ft_col = find_col(&[
        "msbetweenpresents",
        "frametime",
        "msbetweenappstart",
        "msbetweendisplaychange",
    ])
    .ok_or_else(|| {
        anyhow::anyhow!(
            "PresentMon CSV missing frametime column (expected MsBetweenPresents or FrameTime)"
        )
    })?;
    let gpu_busy_col = find_col(&["msgpubusy", "gpubusy", "msgputime", "gputime"]);
    let cpu_busy_col = find_col(&[
        "mscpubusy",
        "cpubusy",
        "msuntilrendercomplete",
        "msinpresentapi",
    ]);

    struct CsvRow<'a> {
        raw_line: &'a str,
        ts: Option<f64>,
        ft: f64,
        gpu_busy: Option<f64>,
        cpu_busy: Option<f64>,
    }

    let mut rows: Vec<CsvRow<'_>> = Vec::new();
    for line in lines {
        let cols: Vec<&str> = line.split(',').collect();
        let Some(ft_raw) = cols.get(ft_col) else {
            continue;
        };
        let Ok(ft) = ft_raw.trim().trim_matches('"').parse::<f64>() else {
            continue;
        };
        if !ft.is_finite() || ft <= 0.0 || ft >= 10_000.0 {
            continue;
        }
        let ts = time_col.and_then(|ti| {
            cols.get(ti)
                .and_then(|s| s.trim().trim_matches('"').parse::<f64>().ok())
                .filter(|v| v.is_finite())
        });
        let gpu_busy = gpu_busy_col.and_then(|gi| {
            cols.get(gi)
                .and_then(|s| s.trim().trim_matches('"').parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v >= 0.0 && *v < 10_000.0)
        });
        let cpu_busy = cpu_busy_col.and_then(|ci| {
            cols.get(ci)
                .and_then(|s| s.trim().trim_matches('"').parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v >= 0.0 && *v < 10_000.0)
        });
        rows.push(CsvRow {
            raw_line: line,
            ts,
            ft,
            gpu_busy,
            cpu_busy,
        });
    }

    let total_frames = rows.len();
    let first_csv_ts = rows.iter().find_map(|r| r.ts);
    let last_csv_ts = rows.iter().rev().find_map(|r| r.ts);
    let raw_duration_secs = match (first_csv_ts, last_csv_ts) {
        (Some(a), Some(b)) if b > a => b - a,
        _ => rows.iter().map(|r| r.ft).sum::<f64>() / 1000.0,
    };
    let ts_offset = first_csv_ts
        .filter(|&t| t > 10_000.0)
        .unwrap_or(0.0);

    // Minimum plausible frametime for in-world frames:
    // - Always discard < 1.0 ms (> 1000 FPS duplicate/glitch presents).
    // - When Frame Gen is off and the log tells us the max in-world FPS (from draws >= 500),
    //   also discard obvious unlogged brief pause/transition spikes (e.g. 99-500 FPS menu frames
    //   during a 3-15 FPS gameplay session).
    let in_world_min_ft_ms = if !filter.frame_gen_on {
        if let Some(log_max) = filter.log_max_in_world_fps.filter(|v| v.is_finite() && *v > 0.0) {
            let max_plausible_fps = (log_max * 3.0).max(15.0);
            (1000.0 / max_plausible_fps).max(MIN_PLAUSIBLE_FRAMETIME_MS)
        } else {
            MIN_PLAUSIBLE_FRAMETIME_MS
        }
    } else {
        MIN_PLAUSIBLE_FRAMETIME_MS
    };

    let intervals: Vec<(f64, f64)> = if !filter.in_world_intervals.is_empty() {
        filter
            .in_world_intervals
            .iter()
            .copied()
            .filter(|(a, b)| a.is_finite() && b.is_finite() && *b >= *a)
            .collect()
    } else if let Some((s, e)) = filter.in_world_window_secs {
        if s.is_finite() && e.is_finite() && e >= s {
            vec![(s, e)]
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    // 1. Try aligning strictly to confirmed in-world log intervals (`draws >= 500`).
    let mut selected: Vec<&CsvRow<'_>> = Vec::new();
    let mut used_window = false;
    if !intervals.is_empty() && first_csv_ts.is_some() {
        let windowed: Vec<&CsvRow<'_>> = rows
            .iter()
            .filter(|r| {
                r.ft >= in_world_min_ft_ms
                    && r.ts.is_some_and(|t| {
                        let rel = t - ts_offset;
                        intervals.iter().any(|&(lo, hi)| rel >= lo && rel <= hi)
                    })
            })
            .collect();
        let min_needed = if rows.len() < 20 { 1 } else { 10 };
        let csv_min_rel = first_csv_ts.unwrap_or(0.0) - ts_offset;
        let csv_max_rel = last_csv_ts.unwrap_or(0.0) - ts_offset;
        let intervals_overlap_csv = intervals
            .iter()
            .any(|&(lo, hi)| hi >= csv_min_rel && lo <= csv_max_rel);
        if windowed.len() >= min_needed || intervals_overlap_csv {
            selected = windowed;
            used_window = true;
        }
    }

    // 2. Fallback when log intervals aren't available or CSV timestamps don't overlap:
    //    drop menu/loading frametime spikes (< 10 ms / > 100 FPS when FG is off, tightened by
    //    `in_world_min_ft_ms` if log max FPS is known; < 4 ms / > 250 FPS when FG is on).
    if !used_window {
        let min_ft_ms = if filter.frame_gen_on {
            4.0
        } else {
            10.0_f64.max(in_world_min_ft_ms)
        };
        selected = rows.iter().filter(|r| r.ft >= min_ft_ms).collect();
    }

    let mut first_ts: Option<f64> = None;
    let mut last_ts: Option<f64> = None;
    let mut frametimes: Vec<f64> = Vec::with_capacity(selected.len());
    let mut gpu_busys: Vec<f64> = Vec::new();
    let mut cpu_busys: Vec<f64> = Vec::new();
    let mut trimmed_csv = String::with_capacity(
        header_line.len() + 1 + selected.iter().map(|r| r.raw_line.len() + 1).sum::<usize>(),
    );
    trimmed_csv.push_str(header_line);
    trimmed_csv.push('\n');

    for r in &selected {
        trimmed_csv.push_str(r.raw_line);
        trimmed_csv.push('\n');
        frametimes.push(r.ft);
        if let Some(ts) = r.ts {
            if first_ts.is_none() {
                first_ts = Some(ts);
            }
            last_ts = Some(ts);
        }
        if let Some(g) = r.gpu_busy {
            gpu_busys.push(g);
        }
        if let Some(c) = r.cpu_busy {
            cpu_busys.push(c);
        }
    }

    let valid_frames = frametimes.len();
    let excluded_frames = total_frames.saturating_sub(valid_frames);

    // Compute in-world duration accurately: sum per-segment durations across disjoint intervals
    // so mid-session excluded pause menu gaps are never counted as in-world playtime.
    let duration_secs = if used_window && intervals.len() > 1 && valid_frames > 0 {
        let mut seg_total = 0.0_f64;
        for &(lo, hi) in &intervals {
            let mut seg_first: Option<f64> = None;
            let mut seg_last: Option<f64> = None;
            let mut seg_ft_sum = 0.0_f64;
            for r in &selected {
                if let Some(t) = r.ts {
                    let rel = t - ts_offset;
                    if rel >= lo && rel <= hi {
                        if seg_first.is_none() {
                            seg_first = Some(t);
                        }
                        seg_last = Some(t);
                        seg_ft_sum += r.ft;
                    }
                }
            }
            seg_total += match (seg_first, seg_last) {
                (Some(a), Some(b)) if b > a => b - a,
                _ => seg_ft_sum / 1000.0,
            };
        }
        seg_total
    } else {
        match (first_ts, last_ts) {
            (Some(a), Some(b)) if b > a => b - a,
            _ => frametimes.iter().sum::<f64>() / 1000.0,
        }
    };
    let excluded_duration_secs = (raw_duration_secs - duration_secs).max(0.0);

    let (avg_fps, p1_low_fps, min_fps, max_fps, avg_ft) = if valid_frames > 0 {
        let sum_ft: f64 = frametimes.iter().sum();
        let mean_ft = sum_ft / valid_frames as f64;
        let mut sorted = frametimes.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let max_ft = sorted[valid_frames - 1];
        let p99_idx = (((valid_frames - 1) as f64) * 0.99).ceil() as usize;
        let p99_ft = sorted[p99_idx.min(valid_frames - 1)];
        let sel_ts: Vec<Option<f64>> = selected.iter().map(|r| r.ts).collect();
        let sustained_max_fps = compute_sustained_1s_max_fps(&sel_ts, &frametimes, &sorted);
        (
            Some(round2(1000.0 / mean_ft)),
            Some(round2(1000.0 / p99_ft)),
            Some(round2(1000.0 / max_ft)),
            sustained_max_fps,
            Some(round2(mean_ft)),
        )
    } else {
        (None, None, None, None, None)
    };

    let gpu_busy_ms = if !gpu_busys.is_empty() {
        Some(round2(gpu_busys.iter().sum::<f64>() / gpu_busys.len() as f64))
    } else {
        None
    };
    let cpu_submit_ms = if !cpu_busys.is_empty() {
        Some(round2(cpu_busys.iter().sum::<f64>() / cpu_busys.len() as f64))
    } else {
        None
    };

    let ready =
        duration_secs >= PRESENTMON_MIN_DURATION_SECS && valid_frames >= PRESENTMON_MIN_VALID_FRAMES;

    Ok((
        ParsedPresentMon {
            duration_secs: round2(duration_secs),
            raw_duration_secs: round2(raw_duration_secs),
            excluded_duration_secs: round2(excluded_duration_secs),
            valid_frames,
            total_frames,
            excluded_frames,
            ready,
            avg_fps,
            p1_low_fps,
            min_fps,
            max_fps,
            avg_frametime_ms: avg_ft,
            gpu_busy_ms,
            cpu_submit_ms,
        },
        trimmed_csv,
    ))
}

/// Scans `shot_dir` for PNG screenshots saved during `[started_at, ended_at]` (with small flush buffer)
/// and checks whether at least one matches 3840x2160 (±3%).
pub fn scan_run_screenshots(
    shot_dir: &Path,
    started_at: u64,
    ended_at: Option<u64>,
) -> Vec<LabScreenshotItem> {
    let Ok(entries) = std::fs::read_dir(shot_dir) else {
        return Vec::new();
    };
    let min_ts = started_at.saturating_sub(2);
    let max_ts = ended_at.map(|e| e.saturating_add(15));
    let mut shots = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_png = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("png"));
        if !is_png {
            continue;
        }
        let modified = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if modified < min_ts {
            continue;
        }
        if let Some(upper) = max_ts {
            if modified > upper {
                continue;
            }
        }
        let Some((w, h)) = read_png_dimensions(&path) else {
            continue;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        shots.push(LabScreenshotItem {
            name,
            path: path.to_string_lossy().into_owned(),
            width: w,
            height: h,
            is_4k_evidence: is_4k_evidence_resolution(w, h),
            modified_epoch_secs: modified,
        });
    }

    shots.sort_by(|a, b| b.modified_epoch_secs.cmp(&a.modified_epoch_secs));
    shots
}

pub fn find_session_play_log(
    victory_home: &Path,
    started_at: u64,
    ended_at: Option<u64>,
) -> Option<PathBuf> {
    let min_ts = started_at.saturating_sub(5);
    let max_ts = ended_at.map(|e| e.saturating_add(30));
    let mut candidates: Vec<(u64, PathBuf)> = Vec::new();

    for dir in [victory_home.join("logs"), victory_home.to_path_buf()] {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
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
            if !(lower.starts_with("minixs-play-")
                || lower.starts_with("minivi-play-")
                || lower.starts_with("victory-play-"))
                || !lower.ends_with(".log")
            {
                continue;
            }
            let modified = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            if modified < min_ts {
                continue;
            }
            if let Some(upper) = max_ts {
                if modified > upper {
                    continue;
                }
            }
            candidates.push((modified, path));
        }
    }

    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().next().map(|(_, p)| p)
}

fn format_resolution_label(settings: &LaunchSettings) -> String {
    if settings.console_profile == "series-s" {
        format!("{}p (Series S)", settings.series_s_res)
    } else {
        match settings.resolution.as_str() {
            "4k" => "4K (3840x2160)".to_owned(),
            "1080to1440" => "1080to1440".to_owned(),
            _ => "1440p (2560x1440)".to_owned(),
        }
    }
}

fn format_upscaler_label(settings: &LaunchSettings) -> String {
    match settings.upscaler.as_str() {
        "dlss" => {
            let mode = match settings.dlss_mode.as_str() {
                "dlaa" => "DLAA",
                "balanced" => "Balanced",
                "performance" => "Performance",
                _ => "Quality",
            };
            format!("DLSS {mode}")
        }
        "fsr" => "FSR Quality".to_owned(),
        _ => "Off".to_owned(),
    }
}

fn format_rt_label(settings: &LaunchSettings) -> String {
    match classify_rt_mode(settings) {
        "hw" => "HW-RT".to_owned(),
        "sw" => "SW-RT".to_owned(),
        _ => "Off".to_owned(),
    }
}

fn format_fg_label(settings: &LaunchSettings) -> String {
    if settings.frame_gen == "off" {
        "Off".to_owned()
    } else {
        format!(
            "{} ({})",
            settings.frame_gen.to_ascii_uppercase(),
            settings.frame_gen_type.to_ascii_uppercase()
        )
    }
}

/// Starts a new PortWatch Lab run record and persists it to `lab_runs.json`.
pub fn start_lab_run(
    runs_path: &Path,
    victory_home: &Path,
    hw: &HardwareInfo,
    active_profile_id: &str,
    settings: &LaunchSettings,
    launcher_version: &str,
    minivi_version: &str,
) -> Result<LabRunRecord> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let id = format!("lab-{now}-{:06x}", nanos & 0xFF_FFFF);
    let preset = classify_preset_slug(active_profile_id, settings).to_owned();
    let vram_gb = ((hw.gpu.vram_mb as f64) / 1024.0).round() as u64;
    let ram_gb = ((hw.system_ram_mb as f64) / 1024.0).round() as u64;

    let record = LabRunRecord {
        id,
        started_at: now,
        ended_at: None,
        preset,
        launcher_version: launcher_version.to_owned(),
        minivi_version: minivi_version.to_owned(),
        settings: settings.clone(),
        log_path: None,
        screenshot_dir: screenshots_dir(victory_home).to_string_lossy().into_owned(),
        presentmon_csv_path: None,
        raw_presentmon_csv_path: None,
        presentmon_note: None,
        hardware: LabHardwareMetrics {
            gpu: hw.gpu.name.clone(),
            vram_gb,
            cpu: if hw.cpu_name.trim().is_empty() {
                "Unknown CPU".to_owned()
            } else {
                hw.cpu_name.clone()
            },
            ram_gb,
            os: hw.os_name.clone(),
            driver: hw.gpu_driver.clone(),
        },
        settings_summary: LabSettingsSummary {
            minivi_version: minivi_version.to_owned(),
            console: settings.console_profile.clone(),
            resolution: format_resolution_label(settings),
            upscaler: format_upscaler_label(settings),
            frame_gen: format_fg_label(settings),
            ray_tracing: format_rt_label(settings),
        },
        performance: LabPerformanceMetrics {
            source: "none".to_owned(),
            ..Default::default()
        },
        memory: LabMemoryMetrics::default(),
        stability: LabStabilityMetrics {
            exit_status: "Running".to_owned(),
            ..Default::default()
        },
        attachments: LabAttachments::default(),
    };

    let mut runs = load_lab_runs_from(runs_path);
    runs.insert(0, record.clone());
    save_lab_runs_to(runs_path, &runs)?;
    Ok(record)
}

/// Re-parses a run's log, PresentMon CSV (if attached), and session screenshots, updating
/// all objective metrics and badges in place.
pub fn refresh_lab_run_metrics(record: &mut LabRunRecord, victory_home: &Path) {
    // 1. Locate session log if missing
    if record.log_path.is_none() {
        if let Some(found) = find_session_play_log(victory_home, record.started_at, record.ended_at)
        {
            record.log_path = Some(found.to_string_lossy().into_owned());
        }
    }

    let wall_duration = record
        .ended_at
        .filter(|&e| e >= record.started_at)
        .map(|e| (e - record.started_at) as f64);

    // 2. Parse run log if available
    let mut parsed_log_opt: Option<ParsedRunLog> = None;
    if let Some(log_path) = record.log_path.as_deref() {
        if let Ok(content) = std::fs::read_to_string(log_path) {
            let parsed = parse_run_log(&content);
            if let Some(ref ver) = parsed.header.version {
                if !ver.is_empty() {
                    record.minivi_version = ver.clone();
                    record.settings_summary.minivi_version = ver.clone();
                }
            }
            if let Some(ref con) = parsed.header.console {
                if !con.is_empty() {
                    record.settings_summary.console = con.clone();
                }
            }
            if let Some(ref drv) = parsed.driver_from_log {
                record.hardware.driver = Some(drv.clone());
            }
            record.performance = parsed.performance.clone();
            record.performance.session_duration_secs =
                parsed.in_world_duration_secs.or(wall_duration);
            record.performance.full_session_duration_secs =
                wall_duration.or(parsed.raw_log_duration_secs);
            record.memory = parsed.memory.clone();
            record.stability.dred_count = parsed.stability.dred_count;
            record.stability.device_removed_count = parsed.stability.device_removed_count;
            record.stability.fatal_error_count = parsed.stability.fatal_error_count;
            record.stability.total_error_lines = parsed.stability.total_error_lines;
            parsed_log_opt = Some(parsed);
        }
    } else {
        record.performance.session_duration_secs = wall_duration;
        record.performance.full_session_duration_secs = wall_duration;
    }

    // 3. Apply PresentMon CSV metrics directly from the exact attached CSV file (never edits or
    //    deletes rows from the CSV so PortWatch sees a 100% genuine, contiguous CSV whose numbers
    //    match copyable Lab Runs stats 1-to-1).
    let _ = parsed_log_opt;
    let source_csv_owned: Option<String> = record
        .presentmon_csv_path
        .as_deref()
        .filter(|p| Path::new(p).is_file())
        .map(str::to_owned);

    if let Some(ref source_csv_path) = source_csv_owned {
        let parsed_pm = std::fs::read_to_string(source_csv_path)
            .ok()
            .and_then(|capture_text| {
                let capture_path = Path::new(source_csv_path);
                parse_frametime_capture(capture_path, &capture_text)
                    .ok()
                    .map(|pm| (pm, capture_text))
            });

        if let Some((pm, capture_text)) = parsed_pm {
            let fg_on = record.settings.frame_gen != "off";
            let capture_path = Path::new(source_csv_path);
            record.attachments.presentmon_duration_secs = Some(pm.duration_secs);
            record.attachments.presentmon_raw_duration_secs = Some(pm.raw_duration_secs);
            record.attachments.presentmon_excluded_duration_secs = Some(0.0);
            record.attachments.presentmon_valid_frames = Some(pm.valid_frames);
            record.attachments.presentmon_excluded_frames = Some(0);
            record.attachments.presentmon_in_world_filtered = false;
            record.attachments.presentmon_ready = pm.ready;

            if let Some(menu_warn) =
                detect_capture_menu_frames_warning(capture_path, &capture_text, fg_on)
            {
                record.presentmon_note = Some(menu_warn);
            }

            if pm.valid_frames > 0 {
                record.performance.source = "presentmon".to_owned();
                record.performance.session_duration_secs = Some(pm.duration_secs);
                record.performance.full_session_duration_secs =
                    wall_duration.or(Some(pm.raw_duration_secs));
                record.performance.avg_fps = pm.avg_fps;
                record.performance.p1_low_fps = pm.p1_low_fps;
                record.performance.min_fps = pm.min_fps;
                record.performance.max_fps = pm.max_fps;
                record.performance.avg_frametime_ms = pm.avg_frametime_ms;
                if pm.gpu_busy_ms.is_some() {
                    record.performance.gpu_busy_ms = pm.gpu_busy_ms;
                }
                if pm.cpu_submit_ms.is_some() {
                    record.performance.cpu_submit_ms = pm.cpu_submit_ms;
                }
                record.performance.sample_count = pm.valid_frames;
            }
        } else {
            // Empty, header-only, or unreadable CSV: never report as ready or silently hand out
            // stale frame counts.
            record.attachments.presentmon_duration_secs = Some(0.0);
            record.attachments.presentmon_raw_duration_secs = Some(0.0);
            record.attachments.presentmon_excluded_duration_secs = Some(0.0);
            record.attachments.presentmon_valid_frames = Some(0);
            record.attachments.presentmon_excluded_frames = Some(0);
            record.attachments.presentmon_in_world_filtered = false;
            record.attachments.presentmon_ready = false;
        }
    } else {
        record.attachments.presentmon_duration_secs = None;
        record.attachments.presentmon_raw_duration_secs = None;
        record.attachments.presentmon_excluded_duration_secs = None;
        record.attachments.presentmon_valid_frames = None;
        record.attachments.presentmon_excluded_frames = None;
        record.attachments.presentmon_in_world_filtered = false;
        record.attachments.presentmon_ready = false;
    }

    // 4. Scan session screenshots for 4K evidence
    let shots = scan_run_screenshots(
        Path::new(&record.screenshot_dir),
        record.started_at,
        record.ended_at,
    );
    record.attachments.has_4k_evidence = shots.iter().any(|s| s.is_4k_evidence);
    record.attachments.screenshots = shots;
}

/// Finalizes a PortWatch Lab run when `MiniVI.exe` exits.
pub fn finalize_lab_run(
    runs_path: &Path,
    victory_home: &Path,
    run_id: &str,
    exit_code: Option<i32>,
) -> Result<Option<LabRunRecord>> {
    let mut runs = load_lab_runs_from(runs_path);
    let Some(record) = runs.iter_mut().find(|r| r.id == run_id) else {
        return Ok(None);
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(record.started_at);
    record.ended_at = Some(now.max(record.started_at));
    record.stability.exit_code = exit_code;
    record.stability.exit_status = match exit_code {
        Some(0) => "Clean Exit (0)".to_owned(),
        Some(c) if c == crate::config::SILENT_RESTART_EXIT_CODE => {
            "Clean Restart (75)".to_owned()
        }
        Some(c) => format!("Exited with Error ({c})"),
        None => "Stopped / Unknown".to_owned(),
    };

    refresh_lab_run_metrics(record, victory_home);
    let updated = record.clone();
    save_lab_runs_to(runs_path, &runs)?;
    Ok(Some(updated))
}

/// Attaches a PresentMon (.csv) or CapFrameX (.json) capture file to a recorded Lab run and
/// recomputes its objective metrics.
pub fn attach_presentmon_to_run(
    runs_path: &Path,
    victory_home: &Path,
    run_id: &str,
    csv_path: &Path,
) -> Result<LabRunRecord> {
    let capture_text = std::fs::read_to_string(csv_path)
        .with_context(|| format!("reading {}", csv_path.display()))?;
    // Validate PresentMon CSV or CapFrameX JSON format before saving
    let _ = parse_frametime_capture(csv_path, &capture_text)?;

    let mut runs = load_lab_runs_from(runs_path);
    let record = runs
        .iter_mut()
        .find(|r| r.id == run_id)
        .ok_or_else(|| anyhow::anyhow!("Lab run '{run_id}' not found"))?;
    let csv_str = csv_path.to_string_lossy().into_owned();
    record.raw_presentmon_csv_path = None;
    record.presentmon_csv_path = Some(csv_str);
    record.presentmon_note = None;
    refresh_lab_run_metrics(record, victory_home);
    let updated = record.clone();
    save_lab_runs_to(runs_path, &runs)?;
    Ok(updated)
}

/// Records a non-blocking status note on a Lab run when automatic PresentMon capture was skipped.
pub fn set_lab_run_presentmon_note(
    runs_path: &Path,
    run_id: &str,
    note: Option<String>,
) -> Result<()> {
    let mut runs = load_lab_runs_from(runs_path);
    if let Some(record) = runs.iter_mut().find(|r| r.id == run_id) {
        record.presentmon_note = note;
        save_lab_runs_to(runs_path, &runs)?;
    }
    Ok(())
}

fn mb_to_gb_1dp(mb: Option<u64>) -> Option<f64> {
    mb.map(|v| ((v as f64 / 1024.0) * 10.0).round() / 10.0)
}

fn portwatch_crashes_count(run: &LabRunRecord) -> u64 {
    let explicit = run
        .stability
        .device_removed_count
        .max(run.stability.fatal_error_count);
    if explicit > 0 {
        return explicit as u64;
    }
    if run.stability.dred_count > 0
        || run
            .stability
            .exit_code
            .is_some_and(|code| code != 0)
    {
        1
    } else {
        0
    }
}

fn portwatch_vram_out(run: &LabRunRecord) -> bool {
    let spilled = run.memory.peak_shared_vram_mb.unwrap_or(0) >= 1024;
    let over_budget = match (
        run.memory.peak_dedicated_vram_mb,
        run.memory.min_dxgi_budget_mb,
    ) {
        (Some(used), Some(budget)) if budget > 0 => used >= budget,
        _ => false,
    };
    let near_physical = match (run.memory.peak_dedicated_vram_mb, run.hardware.vram_gb) {
        (Some(used), gb) if gb > 0 => used >= gb.saturating_mul(960),
        _ => false,
    };
    spilled || over_budget || near_physical
}

fn portwatch_ram_out(run: &LabRunRecord) -> bool {
    if run.hardware.ram_gb == 0 {
        return false;
    }
    let commit_high = run
        .memory
        .peak_private_commit_mb
        .is_some_and(|pc| pc >= run.hardware.ram_gb.saturating_mul(950));
    let ws_high = run
        .memory
        .peak_working_set_mb
        .is_some_and(|ws| ws >= run.hardware.ram_gb.saturating_mul(900));
    commit_high || ws_high
}

/// Formats a clean, title-neutral, zero-PII PortWatch Lab report aligned 1:1 with the exact
/// sections, field names, and units on `https://portwatch-vi.xyz/lab/#report`.
pub fn build_objective_report_markdown(run: &LabRunRecord) -> String {
    let fmt_opt_f1 = |v: Option<f64>| {
        v.map(|x| format!("{x:.1}"))
            .unwrap_or_else(|| "N/A".to_owned())
    };
    let version: String = run
        .settings_summary
        .minivi_version
        .trim()
        .chars()
        .take(60)
        .collect();
    let native_1440 =
        run.settings.console_profile == "series-x" && run.settings.resolution == "4k";
    let upscaler_slug = match run.settings.upscaler.as_str() {
        "dlss" if run.settings.dlss_mode == "quality" => "dlss",
        "fsr" => "fsr",
        "dlss" => "dlss (non-Quality!)",
        _ => "none (fails rule!)",
    };
    let frame_gen_slug = if run.settings.frame_gen == "off" && !run.settings.frame_gen_ready {
        "none"
    } else {
        "enabled (fails rule!)"
    };
    let rt_slug = if classify_rt_mode(&run.settings) != "off" || run.preset == "portwatch-rt" {
        "on"
    } else {
        "off"
    };
    let minutes = run
        .performance
        .session_duration_secs
        .map(|s| (s / 60.0).round().max(0.0) as u64);
    let crashes = portwatch_crashes_count(run);
    let fps_low = run.performance.p1_low_fps.or(run.performance.min_fps);
    let vram_gb = mb_to_gb_1dp(run.memory.peak_dedicated_vram_mb);
    let ram_gb = mb_to_gb_1dp(
        run.memory
            .peak_working_set_mb
            .or(run.memory.peak_private_commit_mb),
    );
    let vram_out = portwatch_vram_out(run);
    let ram_out = portwatch_ram_out(run);

    let shots_4k = run
        .attachments
        .screenshots
        .iter()
        .filter(|s| s.is_4k_evidence)
        .count();

    format!(
        "## PortWatch Lab Report (portwatch-vi.xyz/lab/#report)\n\
        \n\
        ### 1. What you tested\n\
        - **Build (`build`):** MiniVI\n\
        - **Version (`version`):** `{version}`\n\
        - **PC:** {gpu} ({hw_vram} GB) · {cpu} · {hw_ram} GB RAM · {os} · Driver {driver}\n\
        \n\
        ### 2. Your settings (Rule Verification)\n\
        - **1440p -> 4K (`native1440`):** `{native_1440}`\n\
        - **Upscaler (`upscaler`):** `{upscaler_slug}` ({upscaler_label})\n\
        - **Frame generation (`frameGen`):** `{frame_gen_slug}`\n\
        - **Ray tracing (`rt`):** `{rt_slug}`\n\
        \n\
        ### 3. Playtime & stability\n\
        - **Time played (`minutes`):** {minutes_str}\n\
        - **Crashes (`crashes`):** {crashes}\n\
        - **How far it got (`reached`):** *(select manually: none / loads / boots / menu / world / playable)*\n\
        \n\
        ### 4. Frame rate ({perf_src} — in-world draws >= 500)\n\
        - **Average (`fps.avg`):** {fps_avg} fps\n\
        - **Lowest / 1% Low (`fps.low`):** {fps_low} fps\n\
        - **Highest (`fps.max`):** {fps_max} fps\n\
        - **In-world capture breakdown:** {in_world_summary}\n\
        - **Frame-time log (PresentMon CSV, 4x weight):** {pm_status}\n\
        \n\
        ### 5. Memory (GB)\n\
        - **Video memory used (`vramUsed`):** {vram_used} GB\n\
        - **Ran out of video memory (`vramOut`):** `{vram_out}`\n\
        - **RAM used by the game (`ramUsed`):** {ram_used} GB\n\
        - **RAM was full (`ramOut`):** `{ram_out}`\n\
        \n\
        ### 6. Evidence & manual fields\n\
        - **4K Evidence (`3840x2160` +/-3% for `#evidence`):** {ev_4k}\n\
        - **Manual-only on PortWatch:** `reached`, `picture` (0-100% fidelity), `features`, and `note` (max 500 chars).\n",
        gpu = run.hardware.gpu,
        hw_vram = run.hardware.vram_gb,
        cpu = run.hardware.cpu,
        hw_ram = run.hardware.ram_gb,
        os = run.hardware.os,
        driver = run.hardware.driver.as_deref().unwrap_or("Unknown"),
        upscaler_label = run.settings_summary.upscaler,
        minutes_str = minutes
            .map(|m| format!("{m} min"))
            .unwrap_or_else(|| "N/A".to_owned()),
        perf_src = if run.performance.source == "presentmon" {
            "PresentMon CSV"
        } else if run.performance.source == "log" {
            "Run Log"
        } else {
            "Unavailable"
        },
        fps_avg = fmt_opt_f1(run.performance.avg_fps),
        fps_low = fmt_opt_f1(fps_low),
        fps_max = fmt_opt_f1(run.performance.max_fps),
        in_world_summary = match (
            run.attachments.presentmon_duration_secs,
            run.attachments.presentmon_excluded_duration_secs,
            run.attachments.presentmon_excluded_frames,
        ) {
            (Some(iw), Some(excl), Some(excl_frames)) if excl > 0.5 || excl_frames > 0 => format!(
                "In-world: {} (excluded {} menus/loading · {} menu/loading frames removed)",
                format_duration_mmss(iw),
                format_duration_mmss(excl),
                excl_frames
            ),
            (Some(iw), _, _) => format!(
                "In-world: {} ({} frames)",
                format_duration_mmss(iw),
                run.attachments.presentmon_valid_frames.unwrap_or(0)
            ),
            _ => match (
                run.performance.session_duration_secs,
                run.performance.full_session_duration_secs,
            ) {
                (Some(iw), Some(full)) if full > iw + 1.0 => format!(
                    "In-world: {} (full session: {} · menus/loading excluded via draws >= 500)",
                    format_duration_mmss(iw),
                    format_duration_mmss(full)
                ),
                (Some(iw), _) => format!("In-world: {} (draws >= 500)", format_duration_mmss(iw)),
                _ => "N/A".to_owned(),
            },
        },
        pm_status = if run.attachments.presentmon_ready {
            let trim_note = if run.attachments.presentmon_in_world_filtered {
                "trimmed to in-world only — "
            } else {
                ""
            };
            format!(
                "Ready ({:.1}s, {} in-world frames — {trim_note}upload CSV file directly on PortWatch)",
                run.attachments.presentmon_duration_secs.unwrap_or(0.0),
                run.attachments.presentmon_valid_frames.unwrap_or(0)
            )
        } else {
            let frames = run.attachments.presentmon_valid_frames.unwrap_or(0);
            if frames < PRESENTMON_MIN_VALID_FRAMES {
                format!(
                    "Incomplete (Only {frames} frames captured — PortWatch requires >= {PRESENTMON_MIN_VALID_FRAMES} frames / 1+ min)"
                )
            } else {
                format!(
                    "Incomplete ({:.1}s / {frames} frames — PortWatch requires >= {PRESENTMON_MIN_VALID_FRAMES} frames / 1+ min)",
                    run.attachments.presentmon_duration_secs.unwrap_or(0.0)
                )
            }
        },
        vram_used = fmt_opt_f1(vram_gb),
        ram_used = fmt_opt_f1(ram_gb),
        ev_4k = if run.attachments.has_4k_evidence {
            format!("3840x2160 OK ({shots_4k} shot(s))")
        } else {
            "Not 4K / not captured".to_owned()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versioned_and_legacy_log_headers_plus_objective_metrics() {
        let versioned_log = "\
# version=v2026.12.03.04 console=series-x build=release switches: VICTORY_RES=4k VICTORY_DLSS=quality
INFO victory_gpu::streamline: Streamline initialized; driver 621.24 detected
INFO victory_gpu::host: 120.0 fps, 8.3 ms/frame (1.0 preparing; 4.0 on the GPU; 0.2 copying back), 80 draws/frame
INFO victory_gpu::host: 44.0 fps, 22.7 ms/frame (3.2 preparing; 17.5 on the GPU; 0.8 copying back), 1720 draws/frame
INFO victory_gpu::host: 48.0 fps, 20.8 ms/frame (2.8 preparing; 15.9 on the GPU; 0.6 copying back), 1840 draws/frame
INFO victory_gpu::host::telemetry: dedicated_mb=6120 budget_mb=7420 shared_mb=310 working_set_mb=7900 private_commit_mb=9800 commit_left_mb=19200
INFO victory_gpu::host::telemetry: dedicated_mb=6540 budget_mb=7180 shared_mb=490 working_set_mb=8450 private_commit_mb=10420 commit_left_mb=18500
INFO victory_gpu::host::telemetry: dedicated_mb=6300 budget_mb=7260 shared_mb=420 working_set_mb=8200 private_commit_mb=10150 commit_left_mb=18900
ERROR victory_gpu::host::dred: DRED auto-breadcrumb report captured after DXGI_ERROR_DEVICE_REMOVED
";
        let p = parse_run_log(versioned_log);
        assert_eq!(p.header.version.as_deref(), Some("v2026.12.03.04"));
        assert_eq!(p.header.console.as_deref(), Some("series-x"));
        assert_eq!(p.header.build_kind.as_deref(), Some("release"));
        assert_eq!(p.driver_from_log.as_deref(), Some("621.24"));

        // Loading screen (80 draws) skipped; only 44.0 & 48.0 in-world windows averaged
        assert_eq!(p.performance.source, "log");
        assert_eq!(p.performance.sample_count, 2);
        assert_eq!(p.performance.avg_fps, Some(46.0));
        assert_eq!(p.performance.min_fps, Some(44.0));
        assert_eq!(p.performance.max_fps, Some(48.0));
        assert_eq!(p.performance.cpu_submit_ms, Some(3.0));
        assert_eq!(p.performance.gpu_busy_ms, Some(16.7));
        assert_eq!(p.performance.copy_back_ms, Some(0.7));
        assert_eq!(p.performance.avg_draws_per_frame, Some(1780.0));

        assert_eq!(p.memory.peak_dedicated_vram_mb, Some(6540));
        assert_eq!(p.memory.min_dxgi_budget_mb, Some(7180));
        assert_eq!(p.memory.peak_shared_vram_mb, Some(490));
        assert_eq!(p.memory.first_private_commit_mb, Some(9800));
        assert_eq!(p.memory.last_private_commit_mb, Some(10150));
        assert_eq!(p.memory.peak_private_commit_mb, Some(10420));
        assert_eq!(p.memory.peak_working_set_mb, Some(8450));

        assert_eq!(p.stability.dred_count, 1);
        assert_eq!(p.stability.device_removed_count, 1);

        // Legacy header without version=
        let legacy = "# console=series-s build=release switches: VICTORY_SERIES_S=1\n";
        let leg = parse_run_log_header(legacy);
        assert_eq!(leg.version, None);
        assert_eq!(leg.console.as_deref(), Some("series-s"));
        assert_eq!(leg.build_kind.as_deref(), Some("release"));
        assert!(leg.switches.contains("VICTORY_SERIES_S=1"));
    }

    #[test]
    fn validates_presentmon_csv_duration_and_frame_thresholds() {
        // 320 valid frames spanning 64 seconds (~5 Hz synthetic or 200ms/frame -> wait use 20ms & 3200 frames, or explicit timestamps spanning 65s)
        let mut valid_csv = String::from("TimeInSeconds,MsBetweenPresents,MsGPUBusy,MsCPUBusy\n");
        for i in 0..320 {
            let t = i as f64 * 0.21; // 67.0s total
            let ft = if i % 2 == 0 { 20.0 } else { 25.0 };
            valid_csv.push_str(&format!("{t:.3},{ft:.2},15.0,4.5\n"));
        }
        let parsed = parse_presentmon_csv(&valid_csv).unwrap();
        assert!(parsed.ready);
        assert_eq!(parsed.valid_frames, 320);
        assert!(parsed.duration_secs >= 60.0);
        assert_eq!(parsed.avg_frametime_ms, Some(22.5));
        assert_eq!(parsed.avg_fps, Some(44.44));
        assert_eq!(parsed.p1_low_fps, Some(40.0));
        assert_eq!(parsed.gpu_busy_ms, Some(15.0));
        assert_eq!(parsed.cpu_submit_ms, Some(4.5));

        // Short capture (< 60s and < 300 frames) must fail readiness gate
        let short_csv = "CPUStartTime,FrameTime,GPUBusy,CPUBusy\n0.0,16.6,12.0,3.0\n0.5,16.7,12.1,3.1\n";
        let short = parse_presentmon_csv(short_csv).unwrap();
        assert!(!short.ready);
        assert_eq!(short.valid_frames, 2);
    }

    #[test]
    fn validates_4k_evidence_screenshot_dimensions_within_three_percent() {
        assert!(is_4k_evidence_resolution(3840, 2160));
        assert!(is_4k_evidence_resolution(3840, 2100)); // ~2.78% off -> allowed
        assert!(is_4k_evidence_resolution(3730, 2160)); // ~2.86% off -> allowed
        assert!(!is_4k_evidence_resolution(3600, 2160)); // >3% off -> rejected
        assert!(!is_4k_evidence_resolution(2560, 1440));
        assert!(!is_4k_evidence_resolution(1920, 1080));
    }

    #[test]
    fn formats_portwatch_report_with_gb_minutes_crashes_and_rule_checks() {
        let mut settings = LaunchSettings::default();
        settings.console_profile = "series-x".to_owned();
        settings.resolution = "4k".to_owned();
        settings.upscaler = "dlss".to_owned();
        settings.dlss_mode = "quality".to_owned();
        settings.frame_gen = "off".to_owned();
        settings.ray_tracing = true;

        let run = LabRunRecord {
            id: "lab-test".to_owned(),
            started_at: 1000,
            ended_at: Some(1498),
            preset: "portwatch-rt".to_owned(),
            launcher_version: "0.1.35".to_owned(),
            minivi_version: "v2026.12.03.07".to_owned(),
            settings,
            log_path: None,
            screenshot_dir: String::new(),
            presentmon_csv_path: Some("presentmon.csv".to_owned()),
            raw_presentmon_csv_path: None,
            presentmon_note: None,
            hardware: LabHardwareMetrics {
                gpu: "NVIDIA GeForce RTX 4060 Ti".to_owned(),
                vram_gb: 8,
                cpu: "13th Gen Intel Core i7-13700F".to_owned(),
                ram_gb: 32,
                os: "Windows 11".to_owned(),
                driver: Some("621.24.0".to_owned()),
            },
            settings_summary: LabSettingsSummary {
                minivi_version: "v2026.12.03.07".to_owned(),
                console: "series-x".to_owned(),
                resolution: "4K (3840x2160)".to_owned(),
                upscaler: "DLSS Quality".to_owned(),
                frame_gen: "Off".to_owned(),
                ray_tracing: "HW-RT".to_owned(),
            },
            performance: LabPerformanceMetrics {
                source: "presentmon".to_owned(),
                session_duration_secs: Some(497.7),
                full_session_duration_secs: Some(580.0),
                avg_fps: Some(7.43),
                p1_low_fps: Some(1.2),
                min_fps: Some(0.2),
                max_fps: Some(60.0),
                avg_frametime_ms: Some(134.6),
                gpu_busy_ms: Some(131.1),
                cpu_submit_ms: Some(0.4),
                copy_back_ms: Some(18.7),
                avg_draws_per_frame: Some(8444.0),
                sample_count: 3697,
            },
            memory: LabMemoryMetrics {
                peak_dedicated_vram_mb: Some(7571),
                min_dxgi_budget_mb: Some(5607),
                peak_shared_vram_mb: Some(6739),
                first_private_commit_mb: Some(8634),
                last_private_commit_mb: Some(26455),
                peak_private_commit_mb: Some(27169),
                peak_working_set_mb: Some(21144),
            },
            stability: LabStabilityMetrics {
                exit_status: "Clean Exit (0)".to_owned(),
                exit_code: Some(0),
                dred_count: 0,
                device_removed_count: 0,
                fatal_error_count: 0,
                total_error_lines: 0,
            },
            attachments: LabAttachments {
                screenshots: vec![LabScreenshotItem {
                    name: "shot.png".to_owned(),
                    path: "shot.png".to_owned(),
                    width: 3840,
                    height: 2160,
                    is_4k_evidence: true,
                    modified_epoch_secs: 1200,
                }],
                has_4k_evidence: true,
                presentmon_duration_secs: Some(497.7),
                presentmon_raw_duration_secs: Some(580.0),
                presentmon_excluded_duration_secs: Some(82.3),
                presentmon_valid_frames: Some(3697),
                presentmon_excluded_frames: Some(420),
                presentmon_in_world_filtered: true,
                presentmon_ready: true,
            },
        };

        let md = build_objective_report_markdown(&run);
        assert!(md.contains("`v2026.12.03.07`"));
        assert!(md.contains("`native1440`):** `true`"));
        assert!(md.contains("`upscaler`):** `dlss`"));
        assert!(md.contains("`frameGen`):** `none`"));
        assert!(md.contains("`rt`):** `on`"));
        assert!(md.contains("8 min"));
        assert!(md.contains("`crashes`):** 0"));
        assert!(md.contains("`fps.avg`):** 7.4 fps"));
        assert!(md.contains("`fps.low`):** 1.2 fps"));
        assert!(md.contains("`vramUsed`):** 7.4 GB"));
        assert!(md.contains("`vramOut`):** `true`"));
        assert!(md.contains("`ramUsed`):** 20.6 GB"));
        assert!(md.contains("`ramOut`):** `false`"));
        assert!(md.contains("3840x2160 OK"));
    }

    #[test]
    fn filters_out_menu_and_loading_frames_for_log_and_presentmon_fps() {
        // Reproduces live player scenario: startup/title-screen frames (200-1000 FPS, <100 draws)
        // followed by a 13.3 FPS in-world 4K gameplay window (>= 500 draws).
        let log = "\
2026-12-03T18:00:00.000Z INFO victory_gpu::host: boot started
2026-12-03T18:00:10.000Z INFO victory_gpu::host: 450.0 fps, 2.2 ms/frame (0.5 preparing; 1.1 on the GPU), 42 draws/frame
2026-12-03T18:00:25.000Z INFO victory_gpu::host: 920.0 fps, 1.1 ms/frame (0.2 preparing; 0.6 on the GPU), 18 draws/frame
2026-12-03T18:00:40.000Z INFO victory_gpu::host: 13.2 fps, 75.8 ms/frame (3.1 preparing; 70.1 on the GPU), 2400 draws/frame
2026-12-03T18:01:40.000Z INFO victory_gpu::host: 13.4 fps, 74.6 ms/frame (3.3 preparing; 68.9 on the GPU), 2650 draws/frame
2026-12-03T18:02:00.000Z INFO victory_gpu::host: 310.0 fps, 3.2 ms/frame (0.4 preparing; 1.9 on the GPU), 60 draws/frame
";
        let parsed = parse_run_log(log);
        // Log FPS must average ONLY the 13.2 & 13.4 in-world windows (never 450/920/310 menu lines)
        assert_eq!(parsed.performance.source, "log");
        assert_eq!(parsed.performance.sample_count, 2);
        assert_eq!(parsed.performance.avg_fps, Some(13.3));
        assert_eq!(parsed.performance.max_fps, Some(13.4));
        // First 10s of initial 60s world-entry window skipped as warmup (40..100 -> 50..100)
        assert_eq!(parsed.in_world_window_secs, Some((50.0, 100.0)));
        assert_eq!(parsed.in_world_intervals, vec![(50.0, 100.0)]);

        // Menu-only log (no draws >= 500) must NOT report menu FPS as in-world FPS
        let menu_only = "2026-12-03T18:00:10.000Z INFO victory_gpu::host: 600.0 fps, 1.7 ms/frame, 35 draws/frame\n";
        let menu_parsed = parse_run_log(menu_only);
        assert_eq!(menu_parsed.performance.source, "none");
        assert_eq!(menu_parsed.performance.avg_fps, None);

        // PresentMon CSV with 200 startup menu frames (2ms / 500 FPS at t=5..35s),
        // 100 in-world frames (75ms / 13.33 FPS at t=40..100s),
        // and 100 exit/pause menu frames (3ms / 333 FPS at t=105..120s).
        let mut csv = String::from("TimeInSeconds,MsBetweenPresents,MsGPUBusy,MsCPUBusy\n");
        for i in 0..200 {
            let t = 5.0 + i as f64 * 0.15;
            csv.push_str(&format!("{t:.3},2.0,1.0,0.4\n"));
        }
        for i in 0..100 {
            let t = 40.0 + i as f64 * 0.6;
            csv.push_str(&format!("{t:.3},75.0,70.0,3.0\n"));
        }
        for i in 0..100 {
            let t = 105.0 + i as f64 * 0.15;
            csv.push_str(&format!("{t:.3},3.0,1.5,0.5\n"));
        }

        // 1. Timestamp-aligned window filter strips all startup, warmup, & pause menu rows
        let pm_win = parse_presentmon_csv_filtered(
            &csv,
            &PresentMonFilter::from_parsed_log(&parsed, false),
        )
        .unwrap();
        assert_eq!(pm_win.valid_frames, 83);
        assert_eq!(pm_win.excluded_frames, 317);
        assert_eq!(pm_win.avg_fps, Some(13.33));

        // 2. Fallback without aligned timestamps (FG off -> drops <10ms / >100 FPS)
        let pm_fb_off = parse_presentmon_csv_filtered(
            &csv,
            &PresentMonFilter {
                frame_gen_on: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(pm_fb_off.valid_frames, 100);
        assert_eq!(pm_fb_off.avg_fps, Some(13.33));

        // 3. Fallback with FG on -> drops <4ms (>250 FPS) while keeping 6ms (~166 FPS FG) frames
        let fg_csv = "TimeInSeconds,MsBetweenPresents\n1.0,2.0\n2.0,3.5\n3.0,6.0\n4.0,6.0\n";
        let pm_fg_on = parse_presentmon_csv_filtered(
            fg_csv,
            &PresentMonFilter {
                frame_gen_on: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(pm_fg_on.valid_frames, 2);
        assert_eq!(pm_fg_on.avg_frametime_ms, Some(6.0));
        let pm_fg_off = parse_presentmon_csv_filtered(
            fg_csv,
            &PresentMonFilter {
                frame_gen_on: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(pm_fg_off.valid_frames, 0);
        assert_eq!(pm_fg_off.avg_fps, None);
    }

    #[test]
    fn sustained_1s_max_fps_rejects_single_glitch_spike_and_keeps_exact_csv_parity() {
        // Reproduces a 5.5 FPS (~181.82 ms) 4K RT in-world run with a single 16.6 ms double-present
        // glitch frame. Old `1000.0 / sorted[0]` falsely reported `60.0 fps`; 1-second sustained
        // window FPS must report ~6.3 FPS (realistic sustained peak, NEVER 60.0 or 100+!).
        let header = "Application,ProcessID,SwapChainAddress,PresentRuntime,TimeInSeconds,MsBetweenPresents,MsGPUBusy,MsCPUBusy";
        let mut csv = format!("{header}\n");
        let mut t = 0.0_f64;
        for i in 0..400 {
            let ft = if i == 150 { 16.6 } else { 181.82 };
            csv.push_str(&format!("MiniVI.exe,4242,0x1,DXGI,{t:.4},{ft:.2},175.00,4.00\n"));
            t += ft / 1000.0;
        }

        let pm = parse_presentmon_csv(&csv).unwrap();
        assert_eq!(pm.valid_frames, 400);
        assert_eq!(pm.excluded_frames, 0);
        assert!(pm.ready, "400 frames over ~72s must satisfy PortWatch readiness");
        let avg = pm.avg_fps.unwrap();
        let max = pm.max_fps.unwrap();
        assert!(
            (avg - 5.5).abs() < 0.15,
            "expected ~5.5 avg FPS, got {avg}"
        );
        assert!(
            max > 5.5 && max < 8.5,
            "1s sustained max_fps must ignore single 16.6ms glitch (expected ~6.3, got {max})"
        );
        assert!(max < 10.0, "fake 60.0 FPS spike must be impossible, got {max}");

        // Short clip (< 2s) fallback: 1% High frametime skips single fastest glitch at index 0
        let short_glitch_csv = "\
TimeInSeconds,MsBetweenPresents
0.000,16.6
0.017,181.8
0.199,181.8
0.381,181.8
0.563,181.8
0.745,181.8
";
        let pm_short = parse_presentmon_csv(short_glitch_csv).unwrap();
        assert_eq!(pm_short.valid_frames, 6);
        assert!(
            pm_short.max_fps.unwrap() < 10.0,
            "short clip 1% high fallback must not report 60 FPS, got {:?}",
            pm_short.max_fps
        );

        // Verify attach_presentmon_to_run NEVER modifies or replaces the attached CSV file
        // and reports exact 1-to-1 stats matching the CSV.
        let tmp = tempfile::tempdir().unwrap();
        let runs_path = tmp.path().join("lab_runs.json");
        let victory_home = tmp.path().join("victory");
        std::fs::create_dir_all(victory_home.join("logs")).unwrap();
        let csv_file = tmp.path().join("presentmon.csv");
        std::fs::write(&csv_file, &csv).unwrap();

        let hw = crate::hardware::HardwareInfo {
            gpu: crate::hardware::make_gpu_info(
                "NVIDIA GeForce RTX 4060 Ti".to_owned(),
                0x10DE,
                0,
                8192,
                8192,
            ),
            all_gpus: vec![],
            system_ram_mb: 32768,
            system_ram_gb_label: "32 GB".to_owned(),
            os_name: "Windows 11".to_owned(),
            os_build: 26100,
            is_windows_10: false,
            cpu_logical_cores: 16,
            cpu_name: "Test CPU".to_owned(),
            gpu_driver: Some("621.24".to_owned()),
        };
        let rec = start_lab_run(
            &runs_path,
            &victory_home,
            &hw,
            "portwatch-lab-rt",
            &LaunchSettings::default(),
            "0.1.47",
            "v2026.12.05.01",
        )
        .unwrap();
        let updated = attach_presentmon_to_run(&runs_path, &victory_home, &rec.id, &csv_file).unwrap();
        assert_eq!(
            updated.presentmon_csv_path.as_deref(),
            Some(csv_file.to_string_lossy().as_ref()),
            "attached CSV path must stay untouched (no rewritten -inworld.csv)"
        );
        assert!(
            !trimmed_inworld_csv_path(&csv_file).exists(),
            "must never create edited/trimmed CSV copy on disk"
        );
        assert_eq!(updated.performance.avg_fps, pm.avg_fps);
        assert_eq!(updated.performance.p1_low_fps, pm.p1_low_fps);
        assert_eq!(updated.performance.max_fps, pm.max_fps);
        assert_eq!(updated.performance.sample_count, 400);
        assert!(updated.presentmon_note.is_none());

        // Manually imported old CSV that started in 300 FPS menus triggers a clean warning
        // WITHOUT editing rows or desyncing stats from the CSV.
        let mut menu_csv = format!("{header}\n");
        let mut mt = 0.0_f64;
        for _ in 0..50 {
            menu_csv.push_str(&format!("MiniVI.exe,4242,0x1,DXGI,{mt:.4},3.33,1.0,0.4\n"));
            mt += 0.00333;
        }
        for _ in 0..350 {
            menu_csv.push_str(&format!("MiniVI.exe,4242,0x1,DXGI,{mt:.4},100.00,92.0,3.0\n"));
            mt += 0.100;
        }
        let warn = detect_menu_frames_warning(&menu_csv, false);
        assert!(
            warn.as_deref().unwrap_or("").contains("F9"),
            "expected F9 menu warning for imported boot-time CSV, got {warn:?}"
        );
        assert!(detect_menu_frames_warning(&menu_csv, true).is_none());
    }

    #[test]
    fn parses_capframex_json_and_bom_semicolon_csv_with_exact_parity() {
        // Build 400 frames (~64s at ~6.25 FPS / 160 ms/frame, matching PresentMon parity rules)
        let mut fts = Vec::with_capacity(400);
        let mut ts = Vec::with_capacity(400);
        let mut gpu = Vec::with_capacity(400);
        let mut cpu = Vec::with_capacity(400);
        let mut t = 0.0_f64;
        for i in 0..400 {
            let ft = if i % 40 == 0 { 220.0 } else { 155.0 };
            fts.push(ft);
            ts.push(t);
            gpu.push(ft - 12.0);
            cpu.push(4.5);
            t += ft / 1000.0;
        }

        // 1. Standard CapFrameX JSON (`Runs[].CaptureData` with MsBetweenPresents + TimeInSeconds + GpuBusy + CpuBusy)
        let cfx_json = serde_json::json!({
            "Hash": "abc123",
            "Info": { "GameName": "MiniVI" },
            "Runs": [
                {
                    "Hash": "run1",
                    "CaptureData": {
                        "TimeInSeconds": ts[..200],
                        "MsBetweenPresents": fts[..200],
                        "GpuBusy": gpu[..200],
                        "CpuBusy": cpu[..200]
                    }
                },
                {
                    "Hash": "run2",
                    "CaptureData": {
                        // Second run continues timestamps monotonically
                        "TimeInSeconds": ts[200..],
                        "MsBetweenPresents": fts[200..],
                        "GpuBusy": gpu[200..],
                        "CpuBusy": cpu[200..]
                    }
                }
            ]
        })
        .to_string();

        let pm_cfx = parse_capframex_json(&cfx_json).expect("parse CapFrameX JSON");
        assert!(pm_cfx.ready);
        assert_eq!(pm_cfx.valid_frames, 400);
        assert!(pm_cfx.duration_secs >= 60.0);
        assert!(pm_cfx.avg_fps.unwrap() > 6.0 && pm_cfx.avg_fps.unwrap() < 6.6);
        assert_eq!(pm_cfx.p1_low_fps, Some(round2(1000.0 / 220.0)));
        assert!(pm_cfx.gpu_busy_ms.unwrap() > 140.0);
        assert_eq!(pm_cfx.cpu_submit_ms, Some(4.5));

        // 2. Top-level CaptureData fallback (no Runs array) + MsBetweenDisplayChange fallback
        let top_level_json = serde_json::json!({
            "CaptureData": {
                "TimeInSeconds": ts,
                "MsBetweenDisplayChange": fts,
                "GpuBusy": gpu,
                "CpuBusy": cpu
            }
        })
        .to_string();
        let pm_top = parse_capframex_json(&top_level_json).expect("parse top-level CaptureData");
        assert_eq!(pm_top.avg_fps, pm_cfx.avg_fps);
        assert_eq!(pm_top.p1_low_fps, pm_cfx.p1_low_fps);
        assert_eq!(pm_top.max_fps, pm_cfx.max_fps);
        assert_eq!(pm_top.gpu_busy_ms, pm_cfx.gpu_busy_ms);

        // 3. UTF-8 BOM + semicolon-delimited CapFrameX CSV (including EU decimal comma!)
        let mut semi_csv =
            String::from("\u{feff}Application;ProcessID;TimeInSeconds;MsBetweenPresents;GpuBusy;CpuBusy\n");
        for i in 0..400 {
            let t_eu = format!("{:.4}", ts[i]).replace('.', ",");
            let ft_eu = format!("{:.2}", fts[i]).replace('.', ",");
            let g_eu = format!("{:.2}", gpu[i]).replace('.', ",");
            let c_eu = format!("{:.2}", cpu[i]).replace('.', ",");
            semi_csv.push_str(&format!("MiniVI.exe;4242;{t_eu};{ft_eu};{g_eu};{c_eu}\n"));
        }
        let pm_semi = parse_presentmon_csv(&semi_csv).expect("parse BOM semicolon CSV");
        assert!(pm_semi.ready);
        assert_eq!(pm_semi.valid_frames, 400);
        assert_eq!(pm_semi.avg_fps, pm_cfx.avg_fps);
        assert_eq!(pm_semi.p1_low_fps, pm_cfx.p1_low_fps);
        assert_eq!(pm_semi.max_fps, pm_cfx.max_fps);
        assert_eq!(pm_semi.gpu_busy_ms, pm_cfx.gpu_busy_ms);
        assert_eq!(pm_semi.cpu_submit_ms, pm_cfx.cpu_submit_ms);

        // 4. Unified dispatcher + attach_presentmon_to_run works seamlessly with .json capture
        let tmp = tempfile::tempdir().unwrap();
        let runs_path = tmp.path().join("lab_runs.json");
        let victory_home = tmp.path().join("victory");
        std::fs::create_dir_all(victory_home.join("logs")).unwrap();
        let cfx_path = tmp.path().join("CapFrameX-MiniVI.json");
        std::fs::write(&cfx_path, &cfx_json).unwrap();

        let dispatched = parse_frametime_capture(&cfx_path, &cfx_json).unwrap();
        assert_eq!(dispatched.avg_fps, pm_cfx.avg_fps);

        let hw = crate::hardware::HardwareInfo {
            gpu: crate::hardware::make_gpu_info(
                "NVIDIA GeForce RTX 4060 Ti".to_owned(),
                0x10DE,
                0,
                8192,
                8192,
            ),
            all_gpus: vec![],
            system_ram_mb: 32768,
            system_ram_gb_label: "32 GB".to_owned(),
            os_name: "Windows 11".to_owned(),
            os_build: 26100,
            is_windows_10: false,
            cpu_logical_cores: 16,
            cpu_name: "Test CPU".to_owned(),
            gpu_driver: Some("621.24".to_owned()),
        };
        let rec = start_lab_run(
            &runs_path,
            &victory_home,
            &hw,
            "portwatch-lab",
            &LaunchSettings::default(),
            "0.1.50",
            "v2026.12.06.01-test.1",
        )
        .unwrap();
        let updated = attach_presentmon_to_run(&runs_path, &victory_home, &rec.id, &cfx_path).unwrap();
        assert!(updated.attachments.presentmon_ready);
        assert_eq!(updated.performance.source, "presentmon");
        assert_eq!(updated.performance.avg_fps, pm_cfx.avg_fps);
        assert_eq!(updated.performance.p1_low_fps, pm_cfx.p1_low_fps);
        assert_eq!(updated.performance.sample_count, 400);
    }

    #[test]
    fn parses_minivi_v2_larp_ram_commit_and_vram_lines_accurately() {
        let v2_log = "\
# version=v2026.12.06.04-test.4 console=series-x build=release switches: LARP_HW_RT=0
INFO larp: starting commit 0a1b2c3d on 32 GB RAM host
INFO larp_gpu::host: video memory as the system counts it, at start: the card's own: budget 11400 MB, in use 1420 MB, 5700 MB could still be reserved, 0 MB reserved; the PC's shared with the card: budget 16384 MB, in use 120 MB
INFO larp_gpu::host: 18.4 fps, 54.3 ms/frame (10.1 ms preparing: copies 0.1 ms 0.4 MB; 4.2 ms on the GPU; 0.1 ms copying back 0.0 MB), 6940 draws/frame; dropped per frame: 0 without a host pipeline (0 being made), 0 indirect executions; RAM 10420 MB (10.18 GiB), commit 23100 MB (22.56 GiB)
INFO larp_gpu::host: the texture queue's room: 5315 MB in use - 120 MB free in texture blocks + 320 MB kept for card copies of title buffers + 96 MB kept for render targets = 5611 MB against a line of 13877 MB (90.0 % of a budget of 15419 MB): ok
INFO larp_gpu::host: 17.1 fps, 58.3 ms/frame (11.3 ms preparing: copies 0.0 ms 0.3 MB; 4.9 ms on the GPU; 0.0 ms copying back 0.0 MB), 7620 draws/frame; dropped per frame: 0 without a host pipeline (0 being made), 0 indirect executions; RAM 11903 MB (11.62 GiB), commit 26064 MB (25.45 GiB)
INFO larp_gpu::host: the system changed the budget of the card's memory from 11400 MB to 10300 MB (frame 420); at the last look 8900 MB of the card's and 510 MB of the PC's shared memory were in use
INFO larp_gpu::host: 19.2 fps, 52.1 ms/frame (9.8 ms preparing: copies 0.0 ms 0.2 MB; 4.1 ms on the GPU; 0.0 ms copying back 0.0 MB), 7100 draws/frame; dropped per frame: 0 without a host pipeline (0 being made), 0 indirect executions; RAM 11500 MB (11.23 GiB), commit 25200 MB (24.61 GiB)
";
        let p = parse_run_log(v2_log);
        assert_eq!(p.header.version.as_deref(), Some("v2026.12.06.04-test.4"));
        assert_eq!(p.performance.source, "log");
        assert_eq!(p.performance.sample_count, 3);
        assert_eq!(p.performance.min_fps, Some(17.1));
        assert_eq!(p.performance.max_fps, Some(19.2));

        // RAM & commit from v2.0 5s frame-stats lines (ignoring git commit hash / prose)
        assert_eq!(p.memory.peak_working_set_mb, Some(11903));
        assert_eq!(p.memory.first_private_commit_mb, Some(23100));
        assert_eq!(p.memory.last_private_commit_mb, Some(25200));
        assert_eq!(p.memory.peak_private_commit_mb, Some(26064));

        // VRAM & DXGI budget across all 3 v2.0 video memory line formats:
        // - the card's own: budget 11400 MB, in use 1420 MB (shared 120 MB)
        // - the texture queue's room: 5315 MB in use ... budget of 15419 MB
        // - changed the budget ... to 10300 MB ...; at the last look 8900 MB ... (shared 510 MB)
        assert_eq!(p.memory.peak_dedicated_vram_mb, Some(8900));
        assert_eq!(p.memory.min_dxgi_budget_mb, Some(10300));
        assert_eq!(p.memory.peak_shared_vram_mb, Some(510));

        // Individual VRAM line checks in isolation to verify each format parses on its own
        let own_only = parse_run_log(
            "INFO larp_gpu::host: the card's own: budget 7400 MB, in use 1850 MB\n",
        );
        assert_eq!(own_only.memory.peak_dedicated_vram_mb, Some(1850));
        assert_eq!(own_only.memory.min_dxgi_budget_mb, Some(7400));

        let tex_only = parse_run_log(
            "INFO larp_gpu::host: the texture queue's room: 5315 MB in use - 120 MB free (90.0 % of a budget of 7120 MB): ok\n",
        );
        assert_eq!(tex_only.memory.peak_dedicated_vram_mb, Some(5315));
        assert_eq!(tex_only.memory.min_dxgi_budget_mb, Some(7120));

        let budget_change_only = parse_run_log(
            "INFO larp_gpu::host: changed the budget of the card's memory from 8100 MB to 6950 MB (frame 88); at the last look 6120 MB of the card's\n",
        );
        assert_eq!(budget_change_only.memory.peak_dedicated_vram_mb, Some(6120));
        assert_eq!(budget_change_only.memory.min_dxgi_budget_mb, Some(6950));
    }

    #[test]
    fn adapter_listing_dedicated_mb_is_the_card_size_not_memory_in_use() {
        // v2 names the card's size `dedicated_mb=` where it lists adapters and makes the device;
        // only a line that also carries `budget_mb=` (v1 telemetry) reports memory in use.
        let log = "2026-12-08T09:03:26.195380Z  INFO larp_gpu::adapter: host adapters: listed at=0 name=NVIDIA GeForce RTX 3080 Ti vendor=0x10de dedicated_mb=12084 software=false integrated=Some(false)
2026-12-08T09:03:26.195439Z  INFO larp_gpu::adapter: host adapter: the device is made on this card (set LARP_ADAPTER to override) at=0 name=NVIDIA GeForce RTX 3080 Ti vendor=0x10de dedicated_mb=12084 why=OnlyOne
2026-12-08T09:03:26.534459Z  INFO larp_gpu::host: host device: D3D12 device made adapter=NVIDIA GeForce RTX 3080 Ti vendor=0x10de dedicated_mb=12084 luid=00000000:000167f5
2026-12-08T09:10:00.000000Z  INFO larp_gpu::host: video memory as the system counts it, periodic: the card's own: budget 10543 MB, in use 8978 MB, 5786 MB could still be reserved, 0 MB reserved; the PC's shared with the card: budget 15212 MB, in use 1071 MB, 7734 MB could still be reserved, 0 MB reserved
";
        let p = parse_run_log(log);
        assert_eq!(p.memory.peak_dedicated_vram_mb, Some(8978));
        assert_eq!(p.memory.min_dxgi_budget_mb, Some(10543));

        let ts = parse_play_log_timeseries("minivi-play-20261208-090326.log", log);
        assert_eq!(ts.kpis.peak_dedicated_vram_mb, Some(8978));

        // The adapter lines alone give no memory in use at all.
        let adapters_only: String = log.lines().take(3).map(|l| format!("{l}\n")).collect();
        assert_eq!(parse_run_log(&adapters_only).memory.peak_dedicated_vram_mb, None);
    }

    #[test]
    fn parses_play_log_timeseries_for_v1_and_v2_larp_plus_downsampling() {
        // 1. MiniVI v1 (`victory`) log with structured telemetry + crash exit
        let v1_log = "\
# version=v2026.12.04.10 console=series-x build=release switches: VICTORY_RES=4k VICTORY_DLSS=quality VICTORY_HW_RT=1
2026-12-06T08:00:00.000Z INFO victory_gpu::host: 140.0 fps, 7.1 ms/frame (1.0 preparing: copies 0.1 ms 1.0 MB; 2.5 on the GPU; 0.1 copying back 0.0 MB), 45 draws/frame, dropped 0 without a host pipeline
2026-12-06T08:00:10.000Z INFO victory_gpu::host: 24.0 fps, 41.7 ms/frame (14.0 preparing: copies 3.0 ms 32.0 MB; 22.0 on the GPU; 2.0 copying back 8.0 MB), 2200 draws/frame, dropped 2 without a host pipeline
2026-12-06T08:00:10.100Z INFO victory_gpu::host::telemetry: dedicated_mb=6120 budget_mb=7420 shared_mb=310 working_set_mb=8200 private_commit_mb=10400
2026-12-06T08:00:20.000Z INFO victory_gpu::host: 28.0 fps, 35.7 ms/frame (12.0 preparing: copies 2.5 ms 28.0 MB; 18.0 on the GPU; 1.6 copying back 6.0 MB), 2400 draws/frame, dropped 0 without a host pipeline
2026-12-06T08:00:20.100Z INFO victory_gpu::host::telemetry: dedicated_mb=6540 budget_mb=7180 shared_mb=490 working_set_mb=8650 private_commit_mb=10920
2026-12-06T08:00:25.000Z ERROR victory_gpu::host::dred: DRED auto-breadcrumb report captured after DXGI_ERROR_DEVICE_REMOVED
";
        let ts_v1 = parse_play_log_timeseries("minivi-play-v1.log", v1_log);
        assert_eq!(ts_v1.metadata.minivi_version.as_deref(), Some("v2026.12.04.10"));
        assert_eq!(ts_v1.metadata.console.as_deref(), Some("series-x"));
        assert_eq!(ts_v1.metadata.resolution.as_deref(), Some("4K"));
        assert_eq!(ts_v1.metadata.upscaler.as_deref(), Some("DLSS Quality"));
        assert_eq!(ts_v1.metadata.rt_mode.as_deref(), Some("HW-RT"));
        assert_eq!(ts_v1.metadata.fg_mode.as_deref(), Some("Off"));
        assert_eq!(ts_v1.metadata.exit_status, "crash");
        assert_eq!(ts_v1.metadata.duration_secs, Some(25.0));

        assert_eq!(ts_v1.kpis.total_windows, 3);
        assert_eq!(ts_v1.kpis.in_world_windows, 2);
        assert_eq!(ts_v1.kpis.avg_fps, Some(26.0));
        assert_eq!(ts_v1.kpis.median_fps, Some(26.0));
        assert_eq!(ts_v1.kpis.min_fps, Some(24.0));
        assert_eq!(ts_v1.kpis.max_fps, Some(28.0));
        assert_eq!(ts_v1.kpis.median_prep_ms, Some(13.0));
        assert_eq!(ts_v1.kpis.median_gpu_ms, Some(20.0));
        assert_eq!(ts_v1.kpis.median_copyback_ms, Some(1.8));
        assert_eq!(ts_v1.kpis.avg_copies_mb_per_frame, Some(30.0));
        assert_eq!(ts_v1.kpis.peak_dedicated_vram_mb, Some(6540));
        assert_eq!(ts_v1.kpis.min_dxgi_budget_mb, Some(7180));
        assert_eq!(ts_v1.kpis.peak_shared_vram_mb, Some(490));
        assert_eq!(ts_v1.kpis.peak_ram_mb, Some(8650));
        assert_eq!(ts_v1.kpis.peak_commit_mb, Some(10920));
        assert_eq!(ts_v1.kpis.dropped_draws_total, 2);
        assert!(ts_v1.kpis.error_count >= 1);
        assert_eq!(ts_v1.fps_points.len(), 3);
        assert!(!ts_v1.fps_points[0].in_world);
        assert!(ts_v1.fps_points[1].in_world);
        assert!(ts_v1.fps_points[1].compiling); // v1 dropped_pipe=2 with no being_made clause
        assert_eq!(ts_v1.mem_points.len(), 2);

        // 2. Real MiniVI v2.0 (`larp`) multi-window log (menu/compile warmup + in-world gameplay + prose VRAM + RAM/commit)
        let v2_log = "\
# version=v2026.12.06.04-test.4 console=series-s build=release switches: --res 1080p --dlss quality --stream-budget 2500 LARP_HW_RT=0 --framegen 2 --fg-type dlss
INFO larp_gpu::host: video memory as the system counts it, at start: the card's own: budget 7400 MB, in use 1420 MB, 3700 MB could still be reserved, 0 MB reserved; the PC's shared with the card: budget 16384 MB, in use 120 MB
INFO larp_gpu::host: 195.0 fps, 5.1 ms/frame (0.8 ms preparing: copies 0.0 ms 0.1 MB; 1.9 ms on the GPU; 0.0 ms copying back 0.0 MB), 48 draws/frame; dropped per frame: 0 without a host pipeline (0 being made), 0 indirect executions; RAM 4200 MB (4.10 GiB), commit 8100 MB (7.91 GiB)
INFO larp_gpu::host: 14.0 fps, 71.4 ms/frame (15.2 ms preparing: copies 0.1 ms 0.6 MB; 9.4 ms on the GPU; 0.2 ms copying back 0.0 MB), 6100 draws/frame; dropped per frame: 3 without a host pipeline (6 being made), 1 indirect executions; RAM 9800 MB (9.57 GiB), commit 22400 MB (21.88 GiB)
INFO larp_gpu::host: the texture queue's room: 5315 MB in use - 120 MB free (90.0 % of a budget of 7400 MB): ok
INFO larp_gpu::host: 31.0 fps, 32.3 ms/frame (7.0 ms preparing: copies 0.0 ms 0.4 MB; 5.1 ms on the GPU; 0.0 ms copying back 0.0 MB), 7500 draws/frame; dropped per frame: 0 without a host pipeline (0 being made), 0 indirect executions; RAM 11200 MB (10.94 GiB), commit 25100 MB (24.51 GiB)
INFO larp_gpu::host: 33.0 fps, 30.3 ms/frame (6.6 ms preparing: copies 0.0 ms 0.2 MB; 4.9 ms on the GPU; 0.0 ms copying back 0.0 MB), 7620 draws/frame; dropped per frame: 0 without a host pipeline (0 being made), 0 indirect executions; RAM 11903 MB (11.62 GiB), commit 26064 MB (25.45 GiB)
INFO larp_gpu::host: the system changed the budget of the card's memory from 7400 MB to 7120 MB (frame 420); at the last look 5840 MB of the card's and 240 MB of the PC's shared memory were in use
WARN larp_gpu::residency: mild pressure observed
";
        let ts_v2 = parse_play_log_timeseries("minivi-play-v2.log", v2_log);
        assert_eq!(ts_v2.metadata.minivi_version.as_deref(), Some("v2026.12.06.04-test.4"));
        assert_eq!(ts_v2.metadata.console.as_deref(), Some("series-s"));
        assert_eq!(ts_v2.metadata.resolution.as_deref(), Some("1080p"));
        assert_eq!(ts_v2.metadata.upscaler.as_deref(), Some("DLSS Quality"));
        assert_eq!(ts_v2.metadata.rt_mode.as_deref(), Some("Off"));
        assert_eq!(ts_v2.metadata.fg_mode.as_deref(), Some("2x (DLSS)"));
        assert_eq!(ts_v2.metadata.stream_budget_mb, Some(2500));
        assert_eq!(ts_v2.metadata.exit_status, "clean");
        assert_eq!(ts_v2.metadata.shader_compile_secs, Some(5.0));

        assert_eq!(ts_v2.kpis.total_windows, 4);
        assert_eq!(ts_v2.kpis.in_world_windows, 3);
        assert_eq!(ts_v2.kpis.avg_fps, Some(26.0));
        assert_eq!(ts_v2.kpis.median_fps, Some(31.0));
        assert_eq!(ts_v2.kpis.min_fps, Some(14.0));
        assert_eq!(ts_v2.kpis.max_fps, Some(33.0));
        assert_eq!(ts_v2.kpis.median_prep_ms, Some(7.0));
        assert_eq!(ts_v2.kpis.median_gpu_ms, Some(5.1));
        assert_eq!(ts_v2.kpis.avg_copies_mb_per_frame, Some(0.4));
        assert_eq!(ts_v2.kpis.peak_dedicated_vram_mb, Some(5840));
        assert_eq!(ts_v2.kpis.min_dxgi_budget_mb, Some(7120));
        assert_eq!(ts_v2.kpis.peak_shared_vram_mb, Some(240));
        assert_eq!(ts_v2.kpis.peak_ram_mb, Some(11903));
        assert_eq!(ts_v2.kpis.peak_commit_mb, Some(26064));
        assert_eq!(ts_v2.kpis.dropped_draws_total, 4); // 3 without pipeline + 1 indirect
        assert_eq!(ts_v2.kpis.warning_count, 1);
        assert_eq!(ts_v2.kpis.error_count, 0);
        assert!(!ts_v2.fps_points[0].in_world);
        assert!(!ts_v2.fps_points[0].compiling);
        assert!(ts_v2.fps_points[1].in_world);
        assert!(ts_v2.fps_points[1].compiling);
        assert!(ts_v2.fps_points[2].in_world);
        assert!(!ts_v2.fps_points[2].compiling);

        // 3. Large log downsampling caps points at <= 150 while preserving exact KPIs & peak spikes
        let mut huge = String::from("# version=v2026.12.06.04-test.4 console=series-x build=release switches: LARP_HW_RT=0\n");
        for i in 0..320 {
            let fps = if i == 160 { 45.0 } else { 30.0 };
            let ram = if i == 200 { 14200 } else { 10000 };
            huge.push_str(&format!(
                "INFO larp_gpu::host: {fps:.1} fps, 33.3 ms/frame (7.0 ms preparing; 5.0 ms on the GPU; 0.0 ms copying back 0.0 MB), 7000 draws/frame; dropped per frame: 0 without a host pipeline (0 being made), 0 indirect executions; RAM {ram} MB, commit 24000 MB\n"
            ));
        }
        let ts_huge = parse_play_log_timeseries("huge.log", &huge);
        assert_eq!(ts_huge.kpis.in_world_windows, 320);
        assert_eq!(ts_huge.kpis.max_fps, Some(45.0));
        assert_eq!(ts_huge.kpis.peak_ram_mb, Some(14200));
        assert!(ts_huge.fps_points.len() <= MAX_TIMESERIES_POINTS);
        assert!(ts_huge.mem_points.len() <= MAX_TIMESERIES_POINTS);
        assert!(
            ts_huge.mem_points.iter().any(|p| p.ram_mb == Some(14200)),
            "downsampling must preserve peak RAM spike inside its bucket"
        );
    }

    #[test]
    fn empty_and_short_presentmon_csv_are_flagged_incomplete() {
        let dir = tempfile::tempdir().unwrap();
        let hw = crate::hardware::HardwareInfo {
            gpu: crate::hardware::make_gpu_info(
                "NVIDIA GeForce RTX 4060 Ti".to_owned(),
                0x10DE,
                0,
                8192,
                8192,
            ),
            all_gpus: vec![],
            system_ram_mb: 32768,
            system_ram_gb_label: "32 GB".to_owned(),
            os_name: "Windows 11".to_owned(),
            os_build: 26100,
            is_windows_10: false,
            cpu_logical_cores: 16,
            cpu_name: "Test CPU".to_owned(),
            gpu_driver: Some("621.24".to_owned()),
        };
        let runs_path = dir.path().join("lab_runs.json");
        let mut rec = start_lab_run(
            &runs_path,
            dir.path(),
            &hw,
            "portwatch-lab",
            &LaunchSettings::default(),
            "0.1.61",
            "v2.0.0",
        )
        .unwrap();

        // 1. Empty / header-only presentmon.csv -> 0 frames, NOT ready
        let empty_csv = dir.path().join("empty_presentmon.csv");
        std::fs::write(&empty_csv, "Application,TimeInSeconds,MsBetweenPresents\r\n").unwrap();
        rec.presentmon_csv_path = Some(empty_csv.to_string_lossy().into_owned());
        refresh_lab_run_metrics(&mut rec, dir.path());
        assert!(!rec.attachments.presentmon_ready);
        assert_eq!(rec.attachments.presentmon_valid_frames, Some(0));
        let md_empty = build_objective_report_markdown(&rec);
        assert!(
            md_empty.contains("Only 0 frames captured"),
            "expected explicit 0-frame warning in report, got: {md_empty}"
        );

        // 2. Short 120-frame CSV (< 300 frames) -> 120 frames, NOT ready
        let short_csv = dir.path().join("short_presentmon.csv");
        let mut csv = String::from("Application,TimeInSeconds,MsBetweenPresents\r\n");
        for i in 0..120 {
            let t = i as f64 * 0.033;
            csv.push_str(&format!("MiniXS.exe,{t:.4},33.3\r\n"));
        }
        std::fs::write(&short_csv, csv).unwrap();
        rec.presentmon_csv_path = Some(short_csv.to_string_lossy().into_owned());
        refresh_lab_run_metrics(&mut rec, dir.path());
        assert!(!rec.attachments.presentmon_ready);
        assert_eq!(rec.attachments.presentmon_valid_frames, Some(120));
        let md_short = build_objective_report_markdown(&rec);
        assert!(
            md_short.contains("Only 120 frames captured"),
            "expected explicit 120-frame warning in report, got: {md_short}"
        );
    }
}
