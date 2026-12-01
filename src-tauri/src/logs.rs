use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::config::victory_home_dir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogFileSummary {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_epoch_secs: u64,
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
    pub detected_fps_avg: Option<f64>,
    pub detected_fps_min: Option<f64>,
    pub detected_fps_max: Option<f64>,
    pub error_count: usize,
    pub warning_count: usize,
}

fn fps_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(\d{1,3}(?:\.\d{1,2})?)\s*fps\b").expect("valid fps regex"))
}

/// Priority bucket for runtime log names per Androtim/MiniVI PR #286:
/// 0 = `minivi-play-*.log` (primary), 1 = legacy `victory-play-*.log` / `victory-nvidia-play-*.log`, 2 = other `.log`.
fn log_name_priority(name: &str) -> u8 {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("minivi-play-") {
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

/// Lists log files inside `%LOCALAPPDATA%\victory` (both `logs\` and top-level),
/// prioritizing `minivi-play-*.log` first and keeping legacy `victory-play-*.log` as fallback.
pub fn list_victory_logs() -> Vec<LogFileSummary> {
    list_runtime_logs_under(&victory_home_dir())
}

pub fn list_runtime_logs_under(victory_home: &Path) -> Vec<LogFileSummary> {
    let mut all = Vec::new();
    for dir in [victory_home.join("logs"), victory_home.to_path_buf()] {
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
            Some(LogFileSummary {
                name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                path: path.to_string_lossy().into_owned(),
                size_bytes: meta.len(),
                modified_epoch_secs: modified,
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

/// Returns the newest runtime log file path under `%LOCALAPPDATA%\victory`
/// (`minivi-play-*.log` preferred first, legacy `victory-play-*.log` as fallback).
pub fn newest_victory_log_path(victory_home: &Path) -> Option<PathBuf> {
    list_runtime_logs_under(victory_home)
        .into_iter()
        .next()
        .map(|f| PathBuf::from(f.path))
}

/// Scans log text for plain-English error patterns (out-of-VRAM, missing/corrupt DLL,
/// Windows 10 D3D12 shader model refusal, crashes) and FPS metrics.
pub fn analyze_log(text: &str) -> LogAnalysis {
    let mut diagnostics: Vec<LogDiagnostic> = Vec::new();
    let mut seen_ids: Vec<&'static str> = Vec::new();
    let mut fps_samples: Vec<f64> = Vec::new();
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

        if lower.contains("error") || lower.contains("fatal") || lower.contains("panic") {
            error_count += 1;
        } else if lower.contains("warn") {
            warning_count += 1;
        }

        for cap in fps_re().captures_iter(line) {
            if let Ok(val) = cap[1].parse::<f64>() {
                if (1.0..=500.0).contains(&val) {
                    fps_samples.push(val);
                }
            }
        }

        if lower.contains("dxgi_error_device_removed")
            || lower.contains("dxgi_error_device_hung")
            || lower.contains("e_outofmemory")
            || lower.contains("out of video memory")
            || lower.contains("out-of-vram")
            || lower.contains("0x887a0005")
            || lower.contains("0x887a0006")
        {
            push_once(
                "vram_or_device_removed",
                DiagnosticSeverity::Error,
                "GPU reset or ran out of video memory (VRAM)",
                "The graphics driver reset the GPU or ran out of VRAM during the session.",
                "Try lowering Resolution or switching to Series S in Settings, turning off Ray Tracing, or updating your GPU driver.",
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

        if (lower.contains(".dll")
            && (lower.contains("not found")
                || lower.contains("missing")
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

        if lower.contains("game_scarlett_master.exe")
            && (lower.contains("no ") || lower.contains("not found"))
        {
            push_once(
                "missing_title_exe",
                DiagnosticSeverity::Error,
                "Title executable not found",
                "MiniVI could not find game_scarlett_master.exe in the selected folder.",
                "Open Setup and pick the exact folder containing game_scarlett_master.exe.",
                line,
            );
        }

        if lower.contains("0xc0000005")
            || lower.contains("0xc0000094")
            || lower.contains("access violation")
            || lower.contains("panicked at")
            || lower.contains("unhandled exception")
        {
            push_once(
                "crash_exception",
                DiagnosticSeverity::Error,
                "Unexpected crash or unhandled exception",
                "The runtime stopped due to an internal crash or exception.",
                "Use Export Report .zip below and submit a GitHub report so developers can inspect the sanitized log.",
                line,
            );
        }
    }

    let (detected_fps_avg, detected_fps_min, detected_fps_max) = if fps_samples.is_empty() {
        (None, None, None)
    } else {
        let sum: f64 = fps_samples.iter().sum();
        let avg = (sum / fps_samples.len() as f64 * 10.0).round() / 10.0;
        let min = fps_samples
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        let max = fps_samples
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        (Some(avg), Some(min), Some(max))
    };

    LogAnalysis {
        diagnostics,
        detected_fps_avg,
        detected_fps_min,
        detected_fps_max,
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
        assert_eq!(analysis.detected_fps_avg, Some(67.1));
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
}
