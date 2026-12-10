use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::config::{
    launcher_data_dir, normalize_env_override, resolve_data_dir, victory_home_dir, InstalledBuild,
    LaunchSettings,
};
use crate::hardware::HardwareInfo;
use crate::logs::{
    analyze_log, filter_crashes_log_since, find_latest_crashes_log, newest_victory_log_path,
    parse_log_filename_epoch_secs, read_log_for_analysis, read_log_tail, DiagnosticSeverity,
    LogAnalysis, LogDiagnostic,
};
use crate::preflight::PreflightReport;
use crate::runner::ProcessLogLine;
use crate::sanitizer::{sanitize_text, SanitizeContext};
use crate::screenshots::{
    screenshots_dir, select_session_screenshots_for_zip, MAX_ZIP_SCREENSHOTS,
    MAX_ZIP_SCREENSHOTS_BYTES,
};

pub const GITHUB_NEW_ISSUE_URL: &str = "https://github.com/Androtim/MiniXS/issues/new";

/// Configurable public HTTPS report intake endpoint (e.g. a Cloudflare Worker / relay).
/// Never embed webhook secrets or GitHub tokens in the launcher; overrideable in Settings.
pub const REPORT_ENDPOINT_URL: &str = "";

/// Maximum byte length of `sanitized_log_tail` included in submitted JSON reports (200 KiB).
pub const MAX_REPORT_LOG_TAIL_BYTES: usize = 200 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportBundleResult {
    pub zip_path: String,
    pub included_files: Vec<String>,
    pub markdown_summary: String,
    pub github_issue_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportHardwareSnapshot {
    pub gpu_name: String,
    pub gpu_vram_mb: u64,
    pub gpu_vram_label: String,
    pub vram_tier: String,
    pub system_ram_gb: String,
    pub cpu_logical_cores: usize,
    pub os_name: String,
    pub os_build: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportBuildSnapshot {
    pub version: String,
    pub source: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportSettingsSnapshot {
    pub console_profile: String,
    pub resolution: String,
    pub series_s_res: String,
    pub upscaler: String,
    pub dlss_mode: String,
    pub frame_gen: String,
    pub frame_gen_type: String,
    pub ray_tracing: bool,
    pub fullscreen: bool,
    pub stats_overlay: bool,
    pub fps_limit: u32,
    pub dred_mode: String,
    pub log_level: String,
    pub mouse_keyboard: bool,
    pub skip_intro: bool,
    pub custom_cache_dir: bool,
    pub custom_data_dir: bool,
    pub extra_overrides: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportTelemetrySummary {
    pub in_world_fps_median: Option<f64>,
    pub in_world_fps_min: Option<f64>,
    pub in_world_fps_max: Option<f64>,
    pub fps_window_count: usize,
    pub peak_vram_mb: Option<u64>,
    pub vram_budget_mb: Option<u64>,
    pub median_preparing_ms: Option<f64>,
    pub median_gpu_ms: Option<f64>,
    pub median_copyback_ms: Option<f64>,
    pub error_count: usize,
    pub warning_count: usize,
    pub crash_line: Option<String>,
    pub diagnostics: Vec<LogDiagnostic>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SanitizedReportPayload {
    pub schema_version: u32,
    pub launcher_version: String,
    pub submitted_at: String,
    pub trigger: String, // "manual" | "auto_crash" | "auto_exit"
    pub hardware: ReportHardwareSnapshot,
    pub build: Option<ReportBuildSnapshot>,
    pub settings: ReportSettingsSnapshot,
    pub summary: ReportTelemetrySummary,
    pub markdown_summary: String,
    pub sanitized_log_tail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendReportResult {
    pub endpoint: String,
    pub status_code: u16,
    pub message: String,
    pub report_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ReportInput<'a> {
    pub hardware: &'a HardwareInfo,
    pub settings: &'a LaunchSettings,
    pub active_build: Option<&'a InstalledBuild>,
    pub preflight: &'a PreflightReport,
    pub session_logs: &'a [ProcessLogLine],
    pub victory_home: PathBuf,
    pub sanitize_ctx: SanitizeContext,
    /// Unix epoch seconds when the current Play session launched (`None` if no run started yet).
    /// Used to filter `crashes.log` entries in Highlighted Findings so old crashes from previous days
    /// don't pollute clean runs (the full `crashes.log` is still attached in the exported `.zip`).
    pub session_start_epoch_secs: Option<u64>,
}

/// Formats session log lines as plain text.
pub fn format_session_logs(lines: &[ProcessLogLine]) -> String {
    lines
        .iter()
        .map(|l| format!("[{}] [{}] {}", l.timestamp, l.stream, l.text))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Generates a clean, title-neutral, privacy-sanitized Markdown summary ready for GitHub/community pasting.
pub fn generate_markdown_summary(input: &ReportInput<'_>, latest_victory_log: Option<&str>) -> String {
    let raw_session = format_session_logs(input.session_logs);
    // Avoid double-counting FPS/VRAM/timing windows when the same runtime lines appear in both
    // the stdout capture (`session_logs`) and `minivi-play-*.log` (`latest_victory_log`):
    // prefer the authoritative runtime log for telemetry when present, and merge any extra
    // diagnostics detected only in the launcher session output.
    let session_analysis = analyze_log(&raw_session);
    let mut analysis = match latest_victory_log {
        Some(v) if !v.trim().is_empty() => {
            let mut file_analysis = analyze_log(v);
            let file_has_telemetry = file_analysis.fps_window_count > 0
                || file_analysis.skipped_low_draw_windows > 0
                || file_analysis.peak_vram_mb.is_some();
            if file_has_telemetry {
                file_analysis.error_count = file_analysis.error_count.max(session_analysis.error_count);
                for diag in session_analysis.diagnostics {
                    if !file_analysis.diagnostics.iter().any(|d| d.id == diag.id) {
                        file_analysis.diagnostics.push(diag);
                    }
                }
                file_analysis
            } else {
                let mut merged = session_analysis;
                merged.error_count = merged.error_count.max(file_analysis.error_count);
                for diag in file_analysis.diagnostics {
                    if !merged.diagnostics.iter().any(|d| d.id == diag.id) {
                        merged.diagnostics.push(diag);
                    }
                }
                merged
            }
        }
        _ => session_analysis,
    };

    // Inspect `crashes.log` entries belonging to the current session only (unix time >= launch ts),
    // so crashes from earlier days don't cause false flags on clean runs (the full `crashes.log`
    // is still attached intact in the exported report `.zip`).
    let _ = merge_session_crashes_log(input, &mut analysis);

    let build_label = match input.active_build {
        Some(b) => {
            let short_sha = &b.sha256[..12.min(b.sha256.len())];
            format!("{} (`{}` / SHA-256 `{short_sha}`)", b.version, b.source)
        }
        None => "None selected".to_owned(),
    };

    let parsed_log_timing = latest_victory_log
        .filter(|s| !s.trim().is_empty())
        .map(crate::lab_runs::parse_run_log);

    let fps_line = match (
        analysis.detected_fps_median,
        analysis.detected_fps_min,
        analysis.detected_fps_max,
        analysis.fps_window_count,
    ) {
        (Some(med), Some(min), Some(max), n) if n > 0 => {
            let unit = if n == 1 { "window" } else { "windows" };
            let skip_note = if analysis.skipped_low_draw_windows > 0 {
                format!(
                    " (excluded {} menu/loading windows < 500 draws)",
                    analysis.skipped_low_draw_windows
                )
            } else {
                String::new()
            };
            format!("{med:.1} median / {min:.1} min / {max:.1} max across {n} {unit}{skip_note}")
        }
        _ => "Not detected in captured log".to_owned(),
    };

    let mut md = String::new();
    md.push_str("## MiniXS Run / Bug Report\n\n");
    md.push_str("### Hardware\n");
    md.push_str(&format!(
        "- **GPU:** {} ({}, {})\n",
        input.hardware.gpu.name,
        input.hardware.gpu.vram_gb_label,
        input.hardware.gpu.vram_tier.label()
    ));
    md.push_str(&format!(
        "- **System RAM:** {} ({} logical cores)\n",
        input.hardware.system_ram_gb_label, input.hardware.cpu_logical_cores
    ));
    md.push_str(&format!("- **OS:** {}\n", input.hardware.os_name));
    md.push_str(&format!("- **Build:** {build_label}\n\n"));

    md.push_str("### Launcher Settings\n");
    md.push_str(&format!(
        "- **Console Profile:** `{}`\n",
        input.settings.console_profile
    ));
    if input.settings.console_profile == "series-x" {
        md.push_str(&format!(
            "- **Resolution Preset:** `{}`\n",
            input.settings.resolution
        ));
    } else {
        md.push_str(&format!(
            "- **Series S Scene Height:** `{}p`\n",
            input.settings.series_s_res
        ));
    }
    md.push_str(&format!(
        "- **Upscaler:** `{}` (DLSS mode: `{}`)\n",
        input.settings.upscaler, input.settings.dlss_mode
    ));
    md.push_str(&format!(
        "- **Frame Generation:** `{}` (backend: `{}`)\n",
        input.settings.frame_gen, input.settings.frame_gen_type
    ));
    md.push_str(&format!(
        "- **Ray Tracing:** `{}` | **Fullscreen:** `{}` | **F3 Overlay:** `{}` | **FPS Cap:** `{}`\n",
        match crate::hardware::classify_rt_mode(input.settings) {
            "hw" => "Hardware RT (DXR 1.1)",
            "sw" => "Software RT",
            _ => "Off",
        },
        if input.settings.fullscreen { "On" } else { "Off" },
        if input.settings.stats_overlay { "On" } else { "Off" },
        if input.settings.fps_limit >= 1000 {
            "Uncapped".to_owned()
        } else {
            input.settings.fps_limit.to_string()
        }
    ));
    if input.settings.dred_mode != "off"
        || input.settings.log_level != "info"
        || input.settings.gpu_adapter.is_some()
    {
        md.push_str(&format!(
            "- **Debug Diagnostics:** DRED `{}` | Log Level `{}` | Adapter `{}`\n",
            input.settings.dred_mode,
            input.settings.log_level,
            input.settings.gpu_adapter.as_deref().unwrap_or("auto")
        ));
    }

    let enabled_overrides: Vec<String> = input
        .settings
        .extra_vars
        .iter()
        .filter(|v| v.enabled)
        .filter_map(|v| normalize_env_override(&v.key, &v.value))
        .map(|(k, val)| format!("`{k}={val}`"))
        .collect();
    if !enabled_overrides.is_empty() {
        md.push_str(&format!(
            "- **Extra Overrides:** {}\n",
            enabled_overrides.join(", ")
        ));
    }

    if !input.preflight.mod_proxy_dlls.is_empty() {
        md.push_str(&format!(
            "- **Proxy DLLs beside exe:** {}\n",
            input.preflight.mod_proxy_dlls.join(", ")
        ));
    }

    md.push_str("\n### Run Summary & Diagnostics\n");
    md.push_str(&format!("- **In-World FPS (draws >= 500):** {fps_line}\n"));
    if let Some(ref plt) = parsed_log_timing {
        match (plt.in_world_duration_secs, plt.raw_log_duration_secs) {
            (Some(iw), Some(raw)) if raw > 0.0 => {
                let excl = (raw - iw).max(0.0);
                md.push_str(&format!(
                    "- **In-World vs. Full Session Duration:** In-world {} (excluded {} menus/loading · raw full session {})\n",
                    crate::lab_runs::format_duration_mmss(iw),
                    crate::lab_runs::format_duration_mmss(excl),
                    crate::lab_runs::format_duration_mmss(raw),
                ));
            }
            (None, Some(raw)) if raw > 0.0 => {
                md.push_str(&format!(
                    "- **Full Session Duration:** {} (no in-world draws >= 500 windows recorded)\n",
                    crate::lab_runs::format_duration_mmss(raw),
                ));
            }
            _ => {}
        }
    }
    if let (Some(used), Some(budget)) = (analysis.peak_vram_mb, analysis.vram_budget_mb) {
        let pct = (used as f64 / budget.max(1) as f64) * 100.0;
        md.push_str(&format!(
            "- **Peak VRAM vs Budget:** {used} / {budget} MiB ({pct:.1}% of budget)\n"
        ));
    }
    let mut timings = Vec::new();
    if let Some(ms) = analysis.median_preparing_ms {
        timings.push(format!("preparing {ms:.1} ms"));
    }
    if let Some(ms) = analysis.median_gpu_ms {
        timings.push(format!("GPU {ms:.1} ms"));
    }
    if let Some(ms) = analysis.median_copyback_ms {
        timings.push(format!("copyback {ms:.1} ms"));
    }
    if !timings.is_empty() {
        md.push_str(&format!(
            "- **Median Frame Timings:** {}\n",
            timings.join(" · ")
        ));
    }
    md.push_str(&format!(
        "- **Log Counters:** {} error line(s), {} warning line(s)\n",
        analysis.error_count, analysis.warning_count
    ));

    if analysis.diagnostics.is_empty() {
        md.push_str("- **Automatic Findings:** No known fatal patterns detected.\n");
    } else {
        md.push_str("\n#### Highlighted Findings\n");
        for diag in &analysis.diagnostics {
            md.push_str(&format!(
                "- **{}**: {}\n  - Sample: `{}`\n",
                diag.title, diag.explanation, diag.sample_line
            ));
        }
    }

    let shots = select_session_screenshots_for_zip(
        &screenshots_dir(&input.victory_home),
        effective_session_start_secs(input),
        MAX_ZIP_SCREENSHOTS,
        MAX_ZIP_SCREENSHOTS_BYTES,
    );
    if !shots.is_empty() {
        md.push_str("\n### Session Screenshots\n");
        for shot in &shots {
            let size_label = if shot.size_bytes >= 1024 * 1024 {
                format!("{:.1} MB", shot.size_bytes as f64 / (1024.0 * 1024.0))
            } else {
                format!("{} KB", (shot.size_bytes / 1024).max(1))
            };
            md.push_str(&format!(
                "- `screenshots/{}` ({}x{}, {size_label})\n",
                shot.name, shot.width, shot.height
            ));
        }
    }

    sanitize_text(&md, &input.sanitize_ctx)
}

/// Builds a pre-filled, title-neutral GitHub New Issue URL on `Androtim/MiniXS`.
pub fn build_github_issue_url(
    input: &ReportInput<'_>,
    sanitized_markdown: &str,
) -> String {
    let gpu_short = input
        .hardware
        .gpu
        .name
        .replace("NVIDIA GeForce ", "")
        .replace("AMD Radeon ", "");
    let title = sanitize_text(
        &format!(
            "[Report] {} ({}) - {}",
            gpu_short,
            input.hardware.gpu.vram_gb_label,
            input
                .active_build
                .map(|b| b.version.as_str())
                .unwrap_or("MiniXS")
        ),
        &input.sanitize_ctx,
    );

    let mut body = String::from(
        "<!-- Please describe what happened and drag-and-drop the exported minixs-report-*.zip here if helpful. -->\n\n### What happened?\n(Describe steps to reproduce or observed behavior)\n\n",
    );
    body.push_str(sanitized_markdown);

    // Keep URL safely under common browser/GitHub query length ceilings
    if body.len() > 4500 {
        body.truncate(4500);
        body.push_str("\n\n*(Summary truncated for URL limit — attach the exported report `.zip` for full logs.)*");
    }

    format!(
        "{GITHUB_NEW_ISSUE_URL}?title={}&body={}",
        urlencoding::encode(&title),
        urlencoding::encode(&body)
    )
}

/// Exports a fully sanitized `.zip` report bundle containing summary, hardware JSON,
/// settings snapshot, preflight JSON, captured launcher logs, and newest `%LOCALAPPDATA%\victory\logs` log.
pub fn export_report_zip(
    input: &ReportInput<'_>,
    output_dir: Option<&Path>,
) -> Result<ReportBundleResult> {
    let dir = output_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| launcher_data_dir().join("reports"));
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;

    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let zip_path = dir.join(format!("minixs-report-{stamp}.zip"));

    let newest_log_path = newest_victory_log_path(&input.victory_home);
    let newest_log_full = newest_log_path
        .as_deref()
        .and_then(|p| read_log_for_analysis(p).ok());
    let newest_log_tail = newest_log_path
        .as_deref()
        .and_then(|p| read_log_tail(p, 1024 * 1024).ok());

    let markdown_summary = generate_markdown_summary(input, newest_log_full.as_deref());
    let github_issue_url = build_github_issue_url(input, &markdown_summary);

    let file = std::fs::File::create(&zip_path)
        .with_context(|| format!("creating {}", zip_path.display()))?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut included_files = Vec::new();

    let mut write_sanitized = |name: &str, raw: &str| -> Result<()> {
        let clean = sanitize_text(raw, &input.sanitize_ctx);
        zip.start_file(name, opts)?;
        zip.write_all(clean.as_bytes())?;
        included_files.push(name.to_owned());
        Ok(())
    };

    write_sanitized("summary.md", &markdown_summary)?;
    write_sanitized(
        "hardware.json",
        &serde_json::to_string_pretty(input.hardware)?,
    )?;

    let settings_snapshot = serde_json::json!({
        "build": input.active_build.map(|b| serde_json::json!({
            "version": b.version,
            "source": b.source,
            "sha256": b.sha256,
            "installed_at": b.installed_at,
        })),
        "launch_settings": input.settings,
    });
    write_sanitized(
        "settings.json",
        &serde_json::to_string_pretty(&settings_snapshot)?,
    )?;
    write_sanitized(
        "preflight.json",
        &serde_json::to_string_pretty(input.preflight)?,
    )?;

    let session_text = format_session_logs(input.session_logs);
    if !session_text.trim().is_empty() {
        write_sanitized("launcher-session.log", &session_text)?;
    }

    if let Some(v_log) = newest_log_tail {
        write_sanitized("latest-victory.log", &v_log)?;
    }

    let resolved_data = resolve_data_dir(&input.victory_home, input.settings);
    if let Some(crashes_path) = find_latest_crashes_log(&input.victory_home, Some(&resolved_data)) {
        if let Ok(crashes_tail) = read_log_tail(&crashes_path, 256 * 1024) {
            if !crashes_tail.trim().is_empty() {
                write_sanitized("crashes.log", &crashes_tail)?;
            }
        }
    }

    // Automatically include verified in-world-only PresentMon CSV if captured for this PortWatch Lab session.
    if let Some(session_ts) = effective_session_start_secs(input) {
        let runs = crate::lab_runs::load_lab_runs_from(&crate::lab_runs::lab_runs_file_path());
        if let Some(lab_run) = runs
            .iter()
            .find(|r| r.started_at.abs_diff(session_ts) <= 180)
        {
            if let Some(csv_path) = lab_run.presentmon_csv_path.as_deref() {
                let p = Path::new(csv_path);
                if let Ok(meta) = std::fs::metadata(p) {
                    if meta.len() > 64 && meta.len() <= 20 * 1024 * 1024 {
                        if let Ok(csv_text) = std::fs::read_to_string(p) {
                            let is_already_trimmed = p
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .is_some_and(|s| s.to_ascii_lowercase().ends_with("-inworld"));
                            let export_csv = if is_already_trimmed {
                                csv_text
                            } else {
                                let fg_on = lab_run.settings.frame_gen != "off";
                                let parsed_log = lab_run
                                    .log_path
                                    .as_deref()
                                    .and_then(|lp| std::fs::read_to_string(lp).ok())
                                    .map(|txt| crate::lab_runs::parse_run_log(&txt));
                                let filter = match parsed_log.as_ref() {
                                    Some(pl) => {
                                        crate::lab_runs::PresentMonFilter::from_parsed_log(pl, fg_on)
                                    }
                                    None => crate::lab_runs::PresentMonFilter {
                                        frame_gen_on: fg_on,
                                        ..Default::default()
                                    },
                                };
                                match crate::lab_runs::filter_presentmon_csv(&csv_text, &filter) {
                                    Ok((pm, trimmed)) if pm.valid_frames > 0 => trimmed,
                                    _ => csv_text,
                                }
                            };
                            write_sanitized("presentmon.csv", &export_csv)?;
                        }
                    }
                }
            }
        }
    }

    // Automatically attach up to 5 newest session screenshots (capped at 25 MiB total)
    let session_shots = select_session_screenshots_for_zip(
        &screenshots_dir(&input.victory_home),
        effective_session_start_secs(input),
        MAX_ZIP_SCREENSHOTS,
        MAX_ZIP_SCREENSHOTS_BYTES,
    );
    let stored_opts =
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for shot in &session_shots {
        if let Ok(png_bytes) = std::fs::read(&shot.path) {
            let entry_name = format!("screenshots/{}", shot.name);
            zip.start_file(&entry_name, stored_opts)?;
            zip.write_all(&png_bytes)?;
            included_files.push(entry_name);
        }
    }

    zip.finish()?;

    Ok(ReportBundleResult {
        zip_path: zip_path.to_string_lossy().into_owned(),
        included_files,
        markdown_summary,
        github_issue_url,
    })
}

pub fn default_victory_home() -> PathBuf {
    victory_home_dir()
}

/// Resolves the active report submission endpoint (Settings override takes precedence over `REPORT_ENDPOINT_URL`).
pub fn resolve_report_endpoint(override_url: Option<&str>) -> Option<String> {
    let candidate = override_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let d = REPORT_ENDPOINT_URL.trim();
            (!d.is_empty()).then_some(d)
        })?;
    Some(candidate.to_owned())
}

/// Validates that a report intake endpoint is HTTPS (or localhost for local development).
pub fn validate_report_endpoint(url: &str) -> Result<()> {
    let lower = url.trim().to_ascii_lowercase();
    let allowed = lower.starts_with("https://")
        || lower.starts_with("http://localhost")
        || lower.starts_with("http://127.0.0.1");
    anyhow::ensure!(
        allowed,
        "Report endpoint URL must use https:// (or http://localhost for local testing)."
    );
    Ok(())
}

/// Keeps the trailing `<= max_bytes` bytes of `text` aligned on a valid UTF-8 and line boundary.
pub fn cap_tail_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut start = text.len() - max_bytes;
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    let slice = &text[start..];
    match slice.find('\n') {
        Some(idx) if idx + 1 < slice.len() => slice[idx + 1..].to_owned(),
        _ => slice.to_owned(),
    }
}

fn effective_session_start_secs(input: &ReportInput<'_>) -> Option<u64> {
    if let Some(ts) = input.session_start_epoch_secs {
        return Some(ts);
    }
    newest_victory_log_path(&input.victory_home)
        .as_deref()
        .and_then(parse_log_filename_epoch_secs)
}

/// Inspects `crashes.log` entries from the current session (`unix time >= session_start_secs`)
/// and merges any matching crash diagnostics into `analysis`. Returns the current-session crash
/// text (if any) for JSON report log tails.
fn merge_session_crashes_log(
    input: &ReportInput<'_>,
    analysis: &mut LogAnalysis,
) -> Option<String> {
    let resolved_data = resolve_data_dir(&input.victory_home, input.settings);
    let crashes_path = find_latest_crashes_log(&input.victory_home, Some(&resolved_data))?;
    let crashes_text = read_log_tail(&crashes_path, 64 * 1024).ok()?;
    if crashes_text.trim().is_empty() {
        return None;
    }

    let relevant_text = match effective_session_start_secs(input) {
        Some(since_ts) => filter_crashes_log_since(&crashes_text, since_ts),
        None => crashes_text,
    };
    if relevant_text.trim().is_empty() {
        return None;
    }

    let crash_analysis = analyze_log(&relevant_text);
    analysis.error_count += crash_analysis.error_count.max(1);
    let mut added_any = false;
    for diag in crash_analysis.diagnostics {
        if !analysis.diagnostics.iter().any(|d| d.id == diag.id) {
            analysis.diagnostics.push(diag);
            added_any = true;
        }
    }
    if !added_any
        && !analysis
            .diagnostics
            .iter()
            .any(|d| d.id == "crashes_log_present" || d.id == "crash_exception")
    {
        let last_line = relevant_text
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("crashes.log contains crash entries")
            .trim()
            .chars()
            .take(240)
            .collect();
        analysis.diagnostics.push(LogDiagnostic {
            id: "crashes_log_present".to_owned(),
            severity: DiagnosticSeverity::Error,
            title: "Runtime crash recorded in crashes.log".to_owned(),
            explanation: "MiniXS wrote a fault entry to crashes.log in the active save/data folder.".to_owned(),
            suggestion: "Attach the exported report .zip (which includes sanitized crashes.log) to your bug report.".to_owned(),
            sample_line: last_line,
        });
    }

    Some(relevant_text)
}

fn analyze_report_sources(
    input: &ReportInput<'_>,
    latest_victory_log: Option<&str>,
) -> (LogAnalysis, Option<String>) {
    let raw_session = format_session_logs(input.session_logs);
    let session_analysis = analyze_log(&raw_session);
    let mut analysis = match latest_victory_log {
        Some(v) if !v.trim().is_empty() => {
            let mut file_analysis = analyze_log(v);
            let file_has_telemetry = file_analysis.fps_window_count > 0
                || file_analysis.skipped_low_draw_windows > 0
                || file_analysis.peak_vram_mb.is_some();
            if file_has_telemetry {
                file_analysis.error_count =
                    file_analysis.error_count.max(session_analysis.error_count);
                for diag in session_analysis.diagnostics {
                    if !file_analysis.diagnostics.iter().any(|d| d.id == diag.id) {
                        file_analysis.diagnostics.push(diag);
                    }
                }
                file_analysis
            } else {
                let mut merged = session_analysis;
                merged.error_count = merged.error_count.max(file_analysis.error_count);
                for diag in file_analysis.diagnostics {
                    if !merged.diagnostics.iter().any(|d| d.id == diag.id) {
                        merged.diagnostics.push(diag);
                    }
                }
                merged
            }
        }
        _ => session_analysis,
    };

    let crashes_tail_opt = merge_session_crashes_log(input, &mut analysis);
    (analysis, crashes_tail_opt)
}

/// Builds the privacy-sanitized, title-neutral JSON payload ready for one-click submission
/// (or JSON preview). Caps `sanitized_log_tail` strictly at 200 KiB.
pub fn build_sanitized_report_payload(
    input: &ReportInput<'_>,
    latest_victory_log: Option<&str>,
    trigger: &str,
) -> SanitizedReportPayload {
    let (analysis, crashes_tail_opt) = analyze_report_sources(input, latest_victory_log);
    let markdown_summary = generate_markdown_summary(input, latest_victory_log);

    let sanitized_diagnostics: Vec<LogDiagnostic> = analysis
        .diagnostics
        .iter()
        .map(|d| LogDiagnostic {
            id: d.id.clone(),
            severity: d.severity,
            title: d.title.clone(),
            explanation: d.explanation.clone(),
            suggestion: d.suggestion.clone(),
            sample_line: sanitize_text(&d.sample_line, &input.sanitize_ctx),
        })
        .collect();

    let crash_line = sanitized_diagnostics
        .iter()
        .find(|d| {
            matches!(
                d.id.as_str(),
                "crash_exception"
                    | "crashes_log_present"
                    | "vram_or_device_removed"
                    | "vram_no_room"
                    | "dll_not_found_exit"
            )
        })
        .map(|d| d.sample_line.clone());

    let mut raw_tail = String::new();
    let session_text = format_session_logs(input.session_logs);
    if let Some(v_log) = latest_victory_log.filter(|s| !s.trim().is_empty()) {
        raw_tail.push_str(v_log);
    } else if !session_text.trim().is_empty() {
        raw_tail.push_str(&session_text);
    }
    if let Some(crashes) = crashes_tail_opt {
        if !raw_tail.is_empty() {
            raw_tail.push_str("\n\n--- crashes.log ---\n");
        }
        raw_tail.push_str(&crashes);
    }
    // Pre-slice before sanitizing huge logs, then enforce strict 200 KiB cap after sanitization.
    let pre_capped = cap_tail_utf8(&raw_tail, MAX_REPORT_LOG_TAIL_BYTES * 2);
    let sanitized_full = sanitize_text(&pre_capped, &input.sanitize_ctx);
    let sanitized_log_tail = cap_tail_utf8(&sanitized_full, MAX_REPORT_LOG_TAIL_BYTES);

    let extra_overrides: Vec<String> = input
        .settings
        .extra_vars
        .iter()
        .filter(|v| v.enabled)
        .filter_map(|v| normalize_env_override(&v.key, &v.value))
        .map(|(k, val)| sanitize_text(&format!("{k}={val}"), &input.sanitize_ctx))
        .collect();

    SanitizedReportPayload {
        schema_version: 1,
        launcher_version: env!("CARGO_PKG_VERSION").to_owned(),
        submitted_at: chrono::Utc::now().to_rfc3339(),
        trigger: trigger.to_owned(),
        hardware: ReportHardwareSnapshot {
            gpu_name: sanitize_text(&input.hardware.gpu.name, &input.sanitize_ctx),
            gpu_vram_mb: input.hardware.gpu.vram_mb,
            gpu_vram_label: input.hardware.gpu.vram_gb_label.clone(),
            vram_tier: input.hardware.gpu.vram_tier.label().to_owned(),
            system_ram_gb: input.hardware.system_ram_gb_label.clone(),
            cpu_logical_cores: input.hardware.cpu_logical_cores,
            os_name: input.hardware.os_name.clone(),
            os_build: input.hardware.os_build,
        },
        build: input.active_build.map(|b| ReportBuildSnapshot {
            version: b.version.clone(),
            source: b.source.clone(),
            sha256: b.sha256.clone(),
        }),
        settings: ReportSettingsSnapshot {
            console_profile: input.settings.console_profile.clone(),
            resolution: input.settings.resolution.clone(),
            series_s_res: input.settings.series_s_res.clone(),
            upscaler: input.settings.upscaler.clone(),
            dlss_mode: input.settings.dlss_mode.clone(),
            frame_gen: input.settings.frame_gen.clone(),
            frame_gen_type: input.settings.frame_gen_type.clone(),
            ray_tracing: input.settings.ray_tracing,
            fullscreen: input.settings.fullscreen,
            stats_overlay: input.settings.stats_overlay,
            fps_limit: input.settings.fps_limit,
            dred_mode: input.settings.dred_mode.clone(),
            log_level: input.settings.log_level.clone(),
            mouse_keyboard: input.settings.mouse_keyboard,
            skip_intro: input.settings.skip_intro,
            custom_cache_dir: input
                .settings
                .cache_dir
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()),
            custom_data_dir: input
                .settings
                .data_dir
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()),
            extra_overrides,
        },
        summary: ReportTelemetrySummary {
            in_world_fps_median: analysis.detected_fps_median,
            in_world_fps_min: analysis.detected_fps_min,
            in_world_fps_max: analysis.detected_fps_max,
            fps_window_count: analysis.fps_window_count,
            peak_vram_mb: analysis.peak_vram_mb,
            vram_budget_mb: analysis.vram_budget_mb,
            median_preparing_ms: analysis.median_preparing_ms,
            median_gpu_ms: analysis.median_gpu_ms,
            median_copyback_ms: analysis.median_copyback_ms,
            error_count: analysis.error_count,
            warning_count: analysis.warning_count,
            crash_line,
            diagnostics: sanitized_diagnostics,
        },
        markdown_summary,
        sanitized_log_tail,
    }
}

/// POSTs the sanitized JSON report directly to the configured public intake endpoint
/// (zero embedded secrets or GitHub tokens).
pub async fn post_sanitized_report(
    endpoint: &str,
    payload: &SanitizedReportPayload,
) -> Result<SendReportResult> {
    let trimmed = endpoint.trim();
    validate_report_endpoint(trimmed)?;

    let client = reqwest::Client::builder()
        .user_agent(concat!("MiniVI-Launcher/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(20))
        .build()?;

    let resp = client
        .post(trimmed)
        .header("Accept", "application/json")
        .json(payload)
        .send()
        .await
        .with_context(|| format!("sending sanitized report to {trimmed}"))?;

    let status = resp.status();
    let body_text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let snippet: String = body_text.trim().chars().take(180).collect();
        anyhow::bail!(
            "Report endpoint returned HTTP {}{}",
            status.as_u16(),
            if snippet.is_empty() {
                String::new()
            } else {
                format!(": {snippet}")
            }
        );
    }

    let parsed = serde_json::from_str::<serde_json::Value>(&body_text).ok();
    let report_url = parsed.as_ref().and_then(|v| {
        v.get("issue_url")
            .or_else(|| v.get("url"))
            .and_then(|u| u.as_str())
            .filter(|u| u.starts_with("https://"))
            .map(str::to_owned)
    });
    let message = parsed
        .as_ref()
        .and_then(|v| v.get("message").and_then(|m| m.as_str()))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Sanitized report sent (HTTP {}).", status.as_u16()));

    Ok(SendReportResult {
        endpoint: trimmed.to_owned(),
        status_code: status.as_u16(),
        message,
        report_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::make_gpu_info;
    use crate::preflight::run_preflight_with_home;

    #[test]
    fn exports_sanitized_zip_and_builds_title_neutral_issue_url() {
        let temp = tempfile::tempdir().unwrap();
        let fake_home = temp.path().join("victory");
        let logs_dir = fake_home.join("logs");
        std::fs::create_dir_all(&logs_dir).unwrap();
        std::fs::write(
            logs_dir.join("minivi-play-20261201-120000-1234.log"),
            concat!(
                "Log: C:\\Users\\PrivateUser\\AppData\\Local\\victory\\logs\\test.log | D:\\Dumps\\CustomTitleName\\sample_title.exe\n",
                "[info] 112.0 fps, 80 draws, preparing 0.8 ms, GPU 2.0 ms, copyback 0.1 ms, VRAM 2200/11400 MB\n",
                "[info] 12.1 fps, 1400 draws, preparing 4.5 ms, GPU 64.0 ms, copyback 1.8 ms, VRAM 9100/11400 MB\n",
                "[info] 14.0 fps, 1650 draws, preparing 4.0 ms, GPU 60.0 ms, copyback 1.4 ms, VRAM 9800/11400 MB\n",
                "[info] 16.4 fps, 1520 draws, preparing 3.7 ms, GPU 55.2 ms, copyback 1.1 ms, VRAM 9500/11400 MB\n"
            ),
        )
        .unwrap();

        let gpu = make_gpu_info("NVIDIA GeForce RTX 4060 Ti".to_owned(), 0x10DE, 0, 16303, 8192);
        let hw = HardwareInfo {
            gpu: gpu.clone(),
            all_gpus: vec![gpu],
            system_ram_mb: 32768,
            system_ram_gb_label: "32 GB".to_owned(),
            os_name: "Windows 11 (Build 26100)".to_owned(),
            os_build: 26100,
            is_windows_10: false,
            cpu_logical_cores: 16,
            cpu_name: "Intel Core i7-13700F".to_owned(),
            gpu_driver: Some("621.24".to_owned()),
        };
        let settings = LaunchSettings::default();
        let build = InstalledBuild {
            id: "gh-v1".to_owned(),
            name: "v2026.12.01".to_owned(),
            version: "v2026.12.01".to_owned(),
            exe_path: r"C:\Users\PrivateUser\AppData\Local\minivi-launcher\builds\v1\victory.exe"
                .to_owned(),
            source: "github".to_owned(),
            sha256: "abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890".to_owned(),
            installed_at: "2026-12-01T12:00:00Z".to_owned(),
        };
        let preflight = run_preflight_with_home(None, None, None, &hw, &fake_home);
        let session = vec![ProcessLogLine {
            timestamp: "12:00:01".to_owned(),
            stream: "stderr".to_owned(),
            text: r"Failed loading D:\Dumps\CustomTitleName\sample_title.exe for PrivateUser"
                .to_owned(),
        }];

        let input = ReportInput {
            hardware: &hw,
            settings: &settings,
            active_build: Some(&build),
            preflight: &preflight,
            session_logs: &session,
            victory_home: fake_home,
            sanitize_ctx: SanitizeContext {
                title_dir: Some(r"D:\Dumps\CustomTitleName".to_owned()),
                build_exe: Some(build.exe_path.clone()),
                cache_dir: None,
                data_dir: None,
                custom_terms: Vec::new(),
                username: Some("PrivateUser".to_owned()),
                computer_name: Some("MY-SECRET-PC".to_owned()),
            },
            session_start_epoch_secs: None,
        };

        let result = export_report_zip(&input, Some(temp.path())).unwrap();
        assert!(Path::new(&result.zip_path).is_file());
        assert!(result.included_files.contains(&"summary.md".to_owned()));
        assert!(result.included_files.contains(&"hardware.json".to_owned()));
        assert!(result.included_files.contains(&"settings.json".to_owned()));
        assert!(result.included_files.contains(&"launcher-session.log".to_owned()));
        assert!(result.included_files.contains(&"latest-victory.log".to_owned()));
        assert!(result
            .github_issue_url
            .starts_with("https://github.com/Androtim/MiniXS/issues/new?title="));
        assert!(result
            .markdown_summary
            .contains("14.0 median / 12.1 min / 16.4 max across 3 windows"));
        assert!(result
            .markdown_summary
            .contains("9800 / 11400 MiB"));
        assert!(result
            .markdown_summary
            .contains("preparing 4.0 ms · GPU 60.0 ms · copyback 1.4 ms"));

        // Verify zero private strings leaked into zip files
        let file = std::fs::File::open(&result.zip_path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).unwrap();
            let mut content = String::new();
            std::io::Read::read_to_string(&mut f, &mut content).unwrap();
            assert!(!content.contains("PrivateUser"), "leaked username in {}", f.name());
            assert!(!content.contains("CustomTitleName"), "leaked title folder in {}", f.name());
        }
    }

    #[test]
    fn includes_crashes_log_and_flags_oom_in_summary_and_zip() {
        let temp = tempfile::tempdir().unwrap();
        let fake_home = temp.path().join("victory");
        let logs_dir = fake_home.join("logs");
        let crash_dir = fake_home.join("data").join("4D530842");
        std::fs::create_dir_all(&logs_dir).unwrap();
        std::fs::create_dir_all(&crash_dir).unwrap();
        std::fs::write(
            logs_dir.join("minivi-play-20261201-120000-9999.log"),
            "WARN victory_gpu::memory: frame=500 no_room=12 held=1024\n",
        )
        .unwrap();
        std::fs::write(
            crash_dir.join("crashes.log"),
            "FAULT: CreateCommittedResource OUTOFMEMORY (0x8007000E) in C:\\Users\\PrivateUser\\AppData\\Local\\victory\n",
        )
        .unwrap();

        let gpu = make_gpu_info("NVIDIA GeForce RTX 5070".to_owned(), 0x10DE, 0, 12 * 1024, 8192);
        let hw = HardwareInfo {
            gpu: gpu.clone(),
            all_gpus: vec![gpu],
            system_ram_mb: 32 * 1024,
            system_ram_gb_label: "32 GB".to_owned(),
            cpu_logical_cores: 16,
            os_name: "Windows 11".to_owned(),
            os_build: 26100,
            is_windows_10: false,
            cpu_name: "Intel Core i7-13700F".to_owned(),
            gpu_driver: Some("621.24".to_owned()),
        };
        let settings = LaunchSettings::default();
        let preflight = run_preflight_with_home(None, None, None, &hw, &fake_home);
        let input = ReportInput {
            hardware: &hw,
            settings: &settings,
            active_build: None,
            preflight: &preflight,
            session_logs: &[],
            victory_home: fake_home,
            sanitize_ctx: SanitizeContext {
                username: Some("PrivateUser".to_owned()),
                ..Default::default()
            },
            session_start_epoch_secs: None,
        };

        let result = export_report_zip(&input, Some(temp.path())).unwrap();
        assert!(
            std::path::Path::new(&result.zip_path)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("minixs-report-") && n.ends_with(".zip")),
            "expected minixs-report-*.zip filename, got {}",
            result.zip_path
        );
        assert!(result.github_issue_url.contains("minixs-report-"));
        assert!(result.github_issue_url.contains("MiniXS"));
        assert!(result.included_files.contains(&"crashes.log".to_owned()));
        assert!(!result.markdown_summary.contains("0 error line(s)"));
        assert!(!result.markdown_summary.contains("No known fatal patterns"));
        assert!(result.markdown_summary.contains("no_room"));
        assert!(result.markdown_summary.contains("OUTOFMEMORY"));
        assert!(!result.markdown_summary.contains("PrivateUser"));

        // Verify sanitized JSON payload caps log tail <= 200 KiB and redacts private strings
        let huge_log = format!(
            "{}INFO victory_gpu::host: 14.0 fps, 71.4 ms/frame (18.0 preparing: copies 3.2 ms 42.0 MB, textures 6.1 ms 12.5 MB; 50.0 on the GPU; 3.2 copying back 10.5 MB), 1680 draws/frame\n",
            "INFO pad line C:\\Users\\PrivateUser\\secret.txt\n".repeat(6000)
        );
        let payload = build_sanitized_report_payload(&input, Some(&huge_log), "manual");
        assert!(payload.sanitized_log_tail.len() <= MAX_REPORT_LOG_TAIL_BYTES);
        assert!(!payload.sanitized_log_tail.contains("PrivateUser"));
        assert!(payload.summary.crash_line.is_some());
        assert_eq!(payload.summary.in_world_fps_median, Some(14.0));
    }

    #[test]
    fn ignores_stale_crashes_log_entries_in_highlights_but_keeps_full_file_in_zip() {
        let temp = tempfile::tempdir().unwrap();
        let fake_home = temp.path().join("victory");
        let logs_dir = fake_home.join("logs");
        let data_dir = fake_home.join("data").join("4D530842");
        std::fs::create_dir_all(&logs_dir).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();

        // Clean current-session play log
        std::fs::write(
            logs_dir.join("minivi-play-20261202-150000-1234.log"),
            "INFO victory_gpu::host: 60.0 fps, 16.6 ms/frame (2.0 preparing; 10.0 on the GPU; 0.5 copying back), 1500 draws/frame\n",
        )
        .unwrap();

        // Old crash from days ago (`unix time 1700000000`)
        std::fs::write(
            data_dir.join("crashes.log"),
            "unix time 1700000000, process 999\nEXCEPTION_ACCESS_VIOLATION stale old crash\n",
        )
        .unwrap();

        let gpu = make_gpu_info("NVIDIA GeForce RTX 4070".to_owned(), 0x10DE, 0, 12 * 1024, 8192);
        let hw = HardwareInfo {
            gpu: gpu.clone(),
            all_gpus: vec![gpu],
            system_ram_mb: 32 * 1024,
            system_ram_gb_label: "32 GB".to_owned(),
            cpu_logical_cores: 16,
            os_name: "Windows 11".to_owned(),
            os_build: 26100,
            is_windows_10: false,
            cpu_name: "Intel Core i7-13700F".to_owned(),
            gpu_driver: Some("621.24".to_owned()),
        };
        let settings = LaunchSettings::default();
        let preflight = run_preflight_with_home(None, None, None, &hw, &fake_home);
        let input = ReportInput {
            hardware: &hw,
            settings: &settings,
            active_build: None,
            preflight: &preflight,
            session_logs: &[],
            victory_home: fake_home.clone(),
            sanitize_ctx: SanitizeContext::default(),
            session_start_epoch_secs: Some(1760000000),
        };

        let result = export_report_zip(&input, Some(temp.path())).unwrap();
        // Full crashes.log is still attached in the zip
        assert!(result.included_files.contains(&"crashes.log".to_owned()));
        // Highlighted Findings must NOT flag the stale old crash
        assert!(result.markdown_summary.contains("0 error line(s)"));
        assert!(result.markdown_summary.contains("No known fatal patterns"));
        assert!(!result.markdown_summary.contains("stale old crash"));

        // Now append a current-session crash (`unix time 1760000042 >= 1760000000`)
        std::fs::write(
            data_dir.join("crashes.log"),
            "unix time 1700000000, process 999\nEXCEPTION_ACCESS_VIOLATION stale old crash\nunix time 1760000042, process 2000\nEXCEPTION_ACCESS_VIOLATION fresh current crash\n",
        )
        .unwrap();
        let fresh_md = generate_markdown_summary(&input, None);
        assert!(fresh_md.contains("fresh current crash"));
        assert!(!fresh_md.contains("stale old crash"));
    }

    #[test]
    fn bundles_session_screenshots_in_zip_and_lists_resolution_in_summary() {
        let temp = tempfile::tempdir().unwrap();
        let fake_home = temp.path().join("victory");
        let shots_dir = screenshots_dir(&fake_home);
        std::fs::create_dir_all(&shots_dir).unwrap();

        let shot_path = shots_dir.join("minivi-shot-20261202-163000.png");
        let rgb = vec![120u8; 160 * 90 * 3];
        crate::screenshots::write_rgb_png(&shot_path, 160, 90, &rgb).unwrap();

        let gpu = make_gpu_info("NVIDIA GeForce RTX 4080".to_owned(), 0x10DE, 0, 16 * 1024, 8192);
        let hw = HardwareInfo {
            gpu: gpu.clone(),
            all_gpus: vec![gpu],
            system_ram_mb: 32 * 1024,
            system_ram_gb_label: "32 GB".to_owned(),
            cpu_logical_cores: 16,
            os_name: "Windows 11".to_owned(),
            os_build: 26100,
            is_windows_10: false,
            cpu_name: "Intel Core i7-13700F".to_owned(),
            gpu_driver: Some("621.24".to_owned()),
        };
        let settings = LaunchSettings::default();
        let preflight = run_preflight_with_home(None, None, None, &hw, &fake_home);
        let input = ReportInput {
            hardware: &hw,
            settings: &settings,
            active_build: None,
            preflight: &preflight,
            session_logs: &[],
            victory_home: fake_home,
            sanitize_ctx: SanitizeContext::default(),
            session_start_epoch_secs: Some(0),
        };

        let result = export_report_zip(&input, Some(temp.path())).unwrap();
        assert!(
            std::path::Path::new(&result.zip_path)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("minixs-report-") && n.ends_with(".zip")),
            "expected minixs-report-*.zip filename, got {}",
            result.zip_path
        );
        assert!(result.github_issue_url.contains("minixs-report-"));
        assert!(result.github_issue_url.contains("MiniXS"));
        assert!(result
            .included_files
            .contains(&"screenshots/minivi-shot-20261202-163000.png".to_owned()));
        assert!(result.markdown_summary.contains("### Session Screenshots"));
        assert!(result
            .markdown_summary
            .contains("screenshots/minivi-shot-20261202-163000.png"));
        assert!(result.markdown_summary.contains("160x90"));
    }
}
