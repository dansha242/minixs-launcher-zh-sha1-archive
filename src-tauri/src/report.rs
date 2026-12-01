use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::config::{
    launcher_data_dir, resolve_data_dir, victory_home_dir, InstalledBuild, LaunchSettings,
};
use crate::hardware::HardwareInfo;
use crate::logs::{
    analyze_log, find_latest_crashes_log, newest_victory_log_path, read_log_for_analysis,
    read_log_tail, DiagnosticSeverity, LogDiagnostic,
};
use crate::preflight::PreflightReport;
use crate::runner::ProcessLogLine;
use crate::sanitizer::{sanitize_text, SanitizeContext};

pub const GITHUB_NEW_ISSUE_URL: &str = "https://github.com/Androtim/MiniVI/issues/new";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportBundleResult {
    pub zip_path: String,
    pub included_files: Vec<String>,
    pub markdown_summary: String,
    pub github_issue_url: String,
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

    // Also inspect any non-empty `crashes.log` written by MiniVI under the active data/saves folder
    // so GPU OOM or native faults recorded there are never reported as "0 errors / No known fatal patterns".
    let resolved_data = resolve_data_dir(&input.victory_home, input.settings);
    if let Some(crashes_path) = find_latest_crashes_log(&input.victory_home, Some(&resolved_data)) {
        if let Ok(crashes_text) = read_log_tail(&crashes_path, 64 * 1024) {
            if !crashes_text.trim().is_empty() {
                let crash_analysis = analyze_log(&crashes_text);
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
                    let last_line = crashes_text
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
                        explanation: "MiniVI wrote a fault entry to crashes.log in the active save/data folder.".to_owned(),
                        suggestion: "Attach the exported report .zip (which includes sanitized crashes.log) to your bug report.".to_owned(),
                        sample_line: last_line,
                    });
                }
            }
        }
    }

    let build_label = match input.active_build {
        Some(b) => {
            let short_sha = &b.sha256[..12.min(b.sha256.len())];
            format!("{} (`{}` / SHA-256 `{short_sha}`)", b.version, b.source)
        }
        None => "None selected".to_owned(),
    };

    let fps_line = match (
        analysis.detected_fps_median,
        analysis.detected_fps_min,
        analysis.detected_fps_max,
        analysis.fps_window_count,
    ) {
        (Some(med), Some(min), Some(max), n) if n > 0 => {
            let unit = if n == 1 { "window" } else { "windows" };
            format!("{med:.1} median / {min:.1} min / {max:.1} max across {n} {unit}")
        }
        _ => "Not detected in captured log".to_owned(),
    };

    let mut md = String::new();
    md.push_str("## MiniVI Run / Bug Report\n\n");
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
        if input.settings.ray_tracing { "On" } else { "Off" },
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
        .filter(|v| v.enabled && !v.key.trim().is_empty())
        .map(|v| format!("`{}={}`", v.key.trim(), v.value.trim()))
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
    md.push_str(&format!("- **In-World FPS:** {fps_line}\n"));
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

    sanitize_text(&md, &input.sanitize_ctx)
}

/// Builds a pre-filled, title-neutral GitHub New Issue URL on `Androtim/MiniVI`.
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
                .unwrap_or("MiniVI")
        ),
        &input.sanitize_ctx,
    );

    let mut body = String::from(
        "<!-- Please describe what happened and drag-and-drop the exported minivi-report-*.zip here if helpful. -->\n\n### What happened?\n(Describe steps to reproduce or observed behavior)\n\n",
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
    let zip_path = dir.join(format!("minivi-report-{stamp}.zip"));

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
                "Log: C:\\Users\\PrivateUser\\AppData\\Local\\victory\\logs\\test.log | D:\\Dumps\\CustomTitleName\\game_scarlett_master.exe\n",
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
        let preflight = run_preflight_with_home(None, None, &hw, &fake_home);
        let session = vec![ProcessLogLine {
            timestamp: "12:00:01".to_owned(),
            stream: "stderr".to_owned(),
            text: r"Failed loading D:\Dumps\CustomTitleName\game_scarlett_master.exe for PrivateUser"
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
            .starts_with("https://github.com/Androtim/MiniVI/issues/new?title="));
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
        };
        let settings = LaunchSettings::default();
        let preflight = run_preflight_with_home(None, None, &hw, &fake_home);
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
        };

        let result = export_report_zip(&input, Some(temp.path())).unwrap();
        assert!(result.included_files.contains(&"crashes.log".to_owned()));
        assert!(!result.markdown_summary.contains("0 error line(s)"));
        assert!(!result.markdown_summary.contains("No known fatal patterns"));
        assert!(result.markdown_summary.contains("no_room"));
        assert!(result.markdown_summary.contains("OUTOFMEMORY"));
        assert!(!result.markdown_summary.contains("PrivateUser"));
    }
}
