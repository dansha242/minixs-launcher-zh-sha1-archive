use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::config::{launcher_data_dir, LaunchSettings};
use crate::hardware::{classify_preset_slug, classify_rt_mode, HardwareInfo};
use crate::logs::MIN_IN_WORLD_DRAWS;
use crate::screenshots::{read_png_dimensions, screenshots_dir};

const MAX_STORED_LAB_RUNS: usize = 100;
const PRESENTMON_MIN_DURATION_SECS: f64 = 60.0;
const PRESENTMON_MIN_VALID_FRAMES: usize = 300;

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
    pub presentmon_valid_frames: Option<usize>,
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
    pub valid_frames: usize,
    pub ready: bool,
    pub avg_fps: Option<f64>,
    pub p1_low_fps: Option<f64>,
    pub min_fps: Option<f64>,
    pub max_fps: Option<f64>,
    pub avg_frametime_ms: Option<f64>,
    pub gpu_busy_ms: Option<f64>,
    pub cpu_submit_ms: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct PresentMonFilter {
    /// Optional relative in-world time window `(start_secs, end_secs)` derived from log timestamps
    /// where `draws/frame >= 500`.
    pub in_world_window_secs: Option<(f64, f64)>,
    /// Whether Frame Generation was enabled (`true` -> fallback drops `< 4 ms`; `false` -> `< 10 ms`).
    pub frame_gen_on: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedRunLog {
    pub header: ParsedLogHeader,
    pub driver_from_log: Option<String>,
    pub in_world_window_secs: Option<(f64, f64)>,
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
    static PRIVATE_COMMIT_RE: OnceLock<Regex> = OnceLock::new();
    static WORKING_SET_RE: OnceLock<Regex> = OnceLock::new();
    static CARD_CENSUS_RE: OnceLock<Regex> = OnceLock::new();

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
    let private_commit_re = PRIVATE_COMMIT_RE.get_or_init(|| {
        Regex::new(r"(?i)\bprivate_commit_mb\s*=\s*(\d+)\b").expect("valid private_commit_mb regex")
    });
    let working_set_re = WORKING_SET_RE.get_or_init(|| {
        Regex::new(r"(?i)\bworking_set_mb\s*=\s*(\d+)\b").expect("valid working_set_mb regex")
    });
    let card_census_re = CARD_CENSUS_RE.get_or_init(|| {
        Regex::new(r"(?i)\bthe card(?::|\s+has)\s+(\d+)\s*m(?:i)?b\s+in\s+use\s+of\s+a\s+budget\s+of\s+(\d+)\s*m(?:i)?b\b")
            .expect("valid card census regex")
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
    let mut in_world_first_ts: Option<f64> = None;
    let mut in_world_last_ts: Option<f64> = None;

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
            t
        });

        if parsed.driver_from_log.is_none() {
            parsed.driver_from_log = extract_driver_from_log_line(line);
        }

        // Performance lines (`victory_gpu::host: X.X fps, ... N draws/frame`) — strictly require
        // `draws/frame >= 500` so startup/title/loading/pause menu frames (<100 draws) are never
        // averaged into in-world FPS.
        if let Some(fps_cap) = fps_re.captures(line) {
            if let Ok(fps) = fps_cap[1].parse::<f64>() {
                if fps > 0.0 && fps <= 2000.0 {
                    let draws = draws_re.captures(line).and_then(|c| {
                        c.get(1)
                            .or_else(|| c.get(2))
                            .and_then(|m| m.as_str().parse::<u64>().ok())
                    });

                    if draws.is_some_and(|d| d >= MIN_IN_WORLD_DRAWS) {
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

                        if let Some(ts) = line_ts {
                            if in_world_first_ts.is_none() {
                                in_world_first_ts = Some(ts);
                            }
                            in_world_last_ts = Some(ts);
                        }

                        in_world_samples.push(HostSample {
                            fps,
                            frametime_ms: ft,
                            prep_ms: prep,
                            gpu_ms: gpu,
                            copy_ms: copy,
                            draws,
                        });
                    }
                }
            }
        }

        // Memory telemetry lines
        if let Some(ded) = extract_u64_kv(line, dedicated_re) {
            if (64..=262_144).contains(&ded) {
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
        if let Some(cap) = card_census_re.captures(line) {
            if let (Ok(used), Ok(bud)) = (cap[1].parse::<u64>(), cap[2].parse::<u64>()) {
                if (64..=262_144).contains(&used) && (512..=262_144).contains(&bud) {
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
            }
        }
        if let Some(sh) = extract_u64_kv(line, shared_re) {
            parsed.memory.peak_shared_vram_mb = Some(
                parsed
                    .memory
                    .peak_shared_vram_mb
                    .map_or(sh, |cur| cur.max(sh)),
            );
        }
        if let Some(pc) = extract_u64_kv(line, private_commit_re) {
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
        if let Some(ws) = extract_u64_kv(line, working_set_re) {
            parsed.memory.peak_working_set_mb = Some(
                parsed
                    .memory
                    .peak_working_set_mb
                    .map_or(ws, |cur| cur.max(ws)),
            );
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

    if let (Some(base), Some(first_iw), Some(last_iw)) =
        (first_log_ts, in_world_first_ts, in_world_last_ts)
    {
        let start_rel = (first_iw - base).max(0.0);
        let end_rel = (last_iw - base).max(start_rel);
        parsed.in_world_window_secs = Some((start_rel, end_rel));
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
            session_duration_secs: None,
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
    }

    parsed
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Parses a PresentMon CSV (supports both PresentMon v1 & v2 header schemas) using default
/// in-world menu-frame filtering (`frame_gen_on = false`, dropping `< 10 ms` / `> 100 FPS` menu
/// spikes when no log timestamp window is supplied).
pub fn parse_presentmon_csv(csv_text: &str) -> Result<ParsedPresentMon> {
    parse_presentmon_csv_filtered(csv_text, &PresentMonFilter::default())
}

/// Parses a PresentMon CSV and restricts frame stats to the in-world portion of the run:
/// 1. When `filter.in_world_window_secs` `(start, end)` is provided and aligns with CSV
///    timestamps, keeps ONLY rows within `[start - 2s, end + 2s]`.
/// 2. Otherwise falls back to dropping menu/loading spikes (`ft < 10 ms` when FG is off,
///    `ft < 4 ms` when FG is on).
pub fn parse_presentmon_csv_filtered(
    csv_text: &str,
    filter: &PresentMonFilter,
) -> Result<ParsedPresentMon> {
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

    struct CsvRow {
        ts: Option<f64>,
        ft: f64,
        gpu_busy: Option<f64>,
        cpu_busy: Option<f64>,
    }

    let mut rows: Vec<CsvRow> = Vec::new();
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
            ts,
            ft,
            gpu_busy,
            cpu_busy,
        });
    }

    let first_csv_ts = rows.iter().find_map(|r| r.ts);
    let ts_offset = first_csv_ts
        .filter(|&t| t > 10_000.0)
        .unwrap_or(0.0);

    // 1. Try aligning to the log's in-world `(start_secs, end_secs)` window where draws >= 500
    let mut selected: Vec<&CsvRow> = Vec::new();
    let mut used_window = false;
    if let Some((win_start, win_end)) = filter.in_world_window_secs {
        if first_csv_ts.is_some() && win_end >= win_start {
            const ALIGN_MARGIN_SECS: f64 = 2.0;
            let lo = (win_start - ALIGN_MARGIN_SECS).max(0.0);
            let hi = win_end + ALIGN_MARGIN_SECS;
            let windowed: Vec<&CsvRow> = rows
                .iter()
                .filter(|r| {
                    r.ts.is_some_and(|t| {
                        let rel = t - ts_offset;
                        rel >= lo && rel <= hi
                    })
                })
                .collect();
            let min_needed = if rows.len() < 20 { 1 } else { 10 };
            if windowed.len() >= min_needed {
                selected = windowed;
                used_window = true;
            }
        }
    }

    // 2. Fallback when timestamps aren't aligned/available: drop menu/loading frametime spikes
    //    (< 10 ms / > 100 FPS when FG is off; < 4 ms / > 250 FPS when FG is on).
    if !used_window {
        let min_ft_ms = if filter.frame_gen_on { 4.0 } else { 10.0 };
        selected = rows.iter().filter(|r| r.ft >= min_ft_ms).collect();
    }

    let mut first_ts: Option<f64> = None;
    let mut last_ts: Option<f64> = None;
    let mut frametimes: Vec<f64> = Vec::with_capacity(selected.len());
    let mut gpu_busys: Vec<f64> = Vec::new();
    let mut cpu_busys: Vec<f64> = Vec::new();

    for r in selected {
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
    let duration_secs = match (first_ts, last_ts) {
        (Some(a), Some(b)) if b > a => b - a,
        _ => frametimes.iter().sum::<f64>() / 1000.0,
    };

    let (avg_fps, p1_low_fps, min_fps, max_fps, avg_ft) = if valid_frames > 0 {
        let sum_ft: f64 = frametimes.iter().sum();
        let mean_ft = sum_ft / valid_frames as f64;
        let mut sorted = frametimes.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let min_ft = sorted[0];
        let max_ft = sorted[valid_frames - 1];
        let p99_idx = (((valid_frames - 1) as f64) * 0.99).ceil() as usize;
        let p99_ft = sorted[p99_idx.min(valid_frames - 1)];
        (
            Some(round2(1000.0 / mean_ft)),
            Some(round2(1000.0 / p99_ft)),
            Some(round2(1000.0 / max_ft)),
            Some(round2(1000.0 / min_ft)),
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

    Ok(ParsedPresentMon {
        duration_secs: round2(duration_secs),
        valid_frames,
        ready,
        avg_fps,
        p1_low_fps,
        min_fps,
        max_fps,
        avg_frametime_ms: avg_ft,
        gpu_busy_ms,
        cpu_submit_ms,
    })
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
            if !(lower.starts_with("minivi-play-") || lower.starts_with("victory-play-"))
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
    let mut in_world_window_secs: Option<(f64, f64)> = None;
    if let Some(log_path) = record.log_path.as_deref() {
        if let Ok(content) = std::fs::read_to_string(log_path) {
            let parsed = parse_run_log(&content);
            in_world_window_secs = parsed.in_world_window_secs;
            if let Some(ver) = parsed.header.version {
                if !ver.is_empty() {
                    record.minivi_version = ver.clone();
                    record.settings_summary.minivi_version = ver;
                }
            }
            if let Some(con) = parsed.header.console {
                if !con.is_empty() {
                    record.settings_summary.console = con;
                }
            }
            if let Some(drv) = parsed.driver_from_log {
                record.hardware.driver = Some(drv);
            }
            record.performance = parsed.performance;
            record.performance.session_duration_secs = wall_duration;
            record.memory = parsed.memory;
            record.stability.dred_count = parsed.stability.dred_count;
            record.stability.device_removed_count = parsed.stability.device_removed_count;
            record.stability.fatal_error_count = parsed.stability.fatal_error_count;
            record.stability.total_error_lines = parsed.stability.total_error_lines;
        }
    } else {
        record.performance.session_duration_secs = wall_duration;
    }

    // 3. Apply PresentMon CSV metrics if attached (supersedes log FPS/frametime/GPU/CPU metrics),
    //    strictly filtered to the in-world window (or frametime threshold fallback).
    if let Some(csv_path) = record.presentmon_csv_path.as_deref() {
        if let Ok(csv_text) = std::fs::read_to_string(csv_path) {
            let pm_filter = PresentMonFilter {
                in_world_window_secs,
                frame_gen_on: record.settings.frame_gen != "off",
            };
            if let Ok(pm) = parse_presentmon_csv_filtered(&csv_text, &pm_filter) {
                record.attachments.presentmon_duration_secs = Some(pm.duration_secs);
                record.attachments.presentmon_valid_frames = Some(pm.valid_frames);
                record.attachments.presentmon_ready = pm.ready;
                if pm.valid_frames > 0 {
                    record.performance.source = "presentmon".to_owned();
                    record.performance.session_duration_secs = Some(pm.duration_secs);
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
            }
        }
    } else {
        record.attachments.presentmon_duration_secs = None;
        record.attachments.presentmon_valid_frames = None;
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

/// Attaches a PresentMon CSV file to a recorded Lab run and recomputes its objective metrics.
pub fn attach_presentmon_to_run(
    runs_path: &Path,
    victory_home: &Path,
    run_id: &str,
    csv_path: &Path,
) -> Result<LabRunRecord> {
    let csv_text = std::fs::read_to_string(csv_path)
        .with_context(|| format!("reading {}", csv_path.display()))?;
    // Validate CSV format before saving
    let _ = parse_presentmon_csv(&csv_text)?;

    let mut runs = load_lab_runs_from(runs_path);
    let record = runs
        .iter_mut()
        .find(|r| r.id == run_id)
        .ok_or_else(|| anyhow::anyhow!("Lab run '{run_id}' not found"))?;
    record.presentmon_csv_path = Some(csv_path.to_string_lossy().into_owned());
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
        ### 4. Frame rate ({perf_src})\n\
        - **Average (`fps.avg`):** {fps_avg} fps\n\
        - **Lowest / 1% Low (`fps.low`):** {fps_low} fps\n\
        - **Highest (`fps.max`):** {fps_max} fps\n\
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
        pm_status = if run.attachments.presentmon_ready {
            format!(
                "Ready ({:.1}s, {} frames — upload CSV file directly on PortWatch)",
                run.attachments.presentmon_duration_secs.unwrap_or(0.0),
                run.attachments.presentmon_valid_frames.unwrap_or(0)
            )
        } else {
            "Not ready (<60s or not attached)".to_owned()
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
                presentmon_valid_frames: Some(3697),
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
        assert_eq!(parsed.in_world_window_secs, Some((40.0, 100.0)));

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

        // 1. Timestamp-aligned window filter strips all startup & pause menu rows
        let pm_win = parse_presentmon_csv_filtered(
            &csv,
            &PresentMonFilter {
                in_world_window_secs: parsed.in_world_window_secs,
                frame_gen_on: false,
            },
        )
        .unwrap();
        assert_eq!(pm_win.valid_frames, 100);
        assert_eq!(pm_win.avg_fps, Some(13.33));

        // 2. Fallback without aligned timestamps (FG off -> drops <10ms / >100 FPS)
        let pm_fb_off = parse_presentmon_csv_filtered(
            &csv,
            &PresentMonFilter {
                in_world_window_secs: None,
                frame_gen_on: false,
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
                in_world_window_secs: None,
                frame_gen_on: true,
            },
        )
        .unwrap();
        assert_eq!(pm_fg_on.valid_frames, 2);
        assert_eq!(pm_fg_on.avg_frametime_ms, Some(6.0));
        let pm_fg_off = parse_presentmon_csv_filtered(
            fg_csv,
            &PresentMonFilter {
                in_world_window_secs: None,
                frame_gen_on: false,
            },
        )
        .unwrap();
        assert_eq!(pm_fg_off.valid_frames, 0);
        assert_eq!(pm_fg_off.avg_fps, None);
    }
}
