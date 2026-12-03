use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;

/// Context for privacy and title-neutrality sanitization before exporting or sharing logs/reports.
#[derive(Debug, Clone, Default)]
pub struct SanitizeContext {
    /// Configured title folder path (stripped to `<TITLE_DIR>` along with any non-generic leaf folder name).
    pub title_dir: Option<String>,
    /// Active victory executable path (stripped to `<BUILD_DIR>\victory.exe`).
    pub build_exe: Option<String>,
    /// Optional custom cache directory (stripped to `<CACHE_DIR>`).
    pub cache_dir: Option<String>,
    /// Optional custom saves/data directory (stripped to `<DATA_DIR>`).
    pub data_dir: Option<String>,
    /// Additional user-provided sensitive strings to redact.
    pub custom_terms: Vec<String>,
    /// Optional explicit username override (defaults to `USERNAME` env var).
    pub username: Option<String>,
    /// Optional explicit computer name override (defaults to `COMPUTERNAME` env var).
    pub computer_name: Option<String>,
}

const GENERIC_FOLDER_NAMES: &[&str] = &[
    "game", "games", "title", "titles", "dump", "dumps", "build", "builds", "bin", "x64",
    "release", "debug", "root", "data", "content", "victory", "minivi", "launcher", "desktop",
    "documents", "downloads", "users", "program files", "program files (x86)", "my games",
];

fn win_user_path_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)[A-Za-z]:\\Users\\[^\\\s\x22'<>|;,)\]]+")
            .expect("valid win user path regex")
    })
}

fn win_user_fwd_path_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)[A-Za-z]:/Users/[^/\s\x22'<>|;,)\]]+")
            .expect("valid win user fwd path regex")
    })
}

fn unix_user_path_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)/(?:Users|home)/[^/\s\x22'<>|;,)\]]+")
            .expect("valid unix user path regex")
    })
}

fn email_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b[a-z0-9._%+\-]+@[a-z0-9.\-]+\.[a-z]{2,}\b").expect("valid email regex")
    })
}

fn my_games_subfolder_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)Documents[\\/]My Games[\\/][^\\/\s\x22'<>|;,)\]]+")
            .expect("valid my games path regex")
    })
}

fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_owned();
    }
    let pattern = format!("(?i){}", regex::escape(needle));
    match Regex::new(&pattern) {
        Ok(re) => re.replace_all(haystack, replacement).into_owned(),
        Err(_) => haystack.to_owned(),
    }
}

/// Sanitizes arbitrary text (logs, summaries, error traces, paths) to remove:
/// - Windows/Unix user profile paths (`C:\Users\<name>` -> `<USER>`)
/// - Configured title directory paths and non-generic dump folder names (`<TITLE_DIR>`)
/// - Local build directory paths (`<BUILD_DIR>`)
/// - Active OS username & hostname
/// - Personal `Documents\My Games\<folder>` subpaths
/// - Email addresses and any custom redaction terms
pub fn sanitize_text(input: &str, ctx: &SanitizeContext) -> String {
    let mut out = input.to_owned();

    // 1. Replace configured title directory (both slash styles) first while paths are intact.
    if let Some(title_dir) = ctx.title_dir.as_deref().filter(|s| !s.trim().is_empty()) {
        let trimmed = title_dir.trim().trim_end_matches(['\\', '/']);
        out = replace_case_insensitive(&out, trimmed, "<TITLE_DIR>");
        let fwd = trimmed.replace('\\', "/");
        if fwd != trimmed {
            out = replace_case_insensitive(&out, &fwd, "<TITLE_DIR>");
        }
        // Also strip the leaf folder name if it looks like a user-named title folder
        if let Some(leaf) = Path::new(trimmed).file_name().and_then(|s| s.to_str()) {
            let lower = leaf.to_ascii_lowercase();
            if leaf.len() >= 4 && !GENERIC_FOLDER_NAMES.contains(&lower.as_str()) {
                out = replace_case_insensitive(&out, leaf, "<TITLE_DIR>");
            }
        }
    }

    // 2. Replace active build folder path (keep filename if present).
    if let Some(build_exe) = ctx.build_exe.as_deref().filter(|s| !s.trim().is_empty()) {
        if let Some(parent) = Path::new(build_exe).parent() {
            let parent_str = parent.to_string_lossy();
            let trimmed = parent_str.trim_end_matches(['\\', '/']);
            if !trimmed.is_empty() {
                out = replace_case_insensitive(&out, trimmed, "<BUILD_DIR>");
                let fwd = trimmed.replace('\\', "/");
                if fwd != trimmed {
                    out = replace_case_insensitive(&out, &fwd, "<BUILD_DIR>");
                }
            }
        }
    }

    // 2b. Replace configured custom cache/data paths.
    for (dir_opt, token) in [
        (ctx.cache_dir.as_deref(), "<CACHE_DIR>"),
        (ctx.data_dir.as_deref(), "<DATA_DIR>"),
    ] {
        if let Some(dir) = dir_opt.filter(|s| !s.trim().is_empty()) {
            let trimmed = dir.trim().trim_end_matches(['\\', '/']);
            out = replace_case_insensitive(&out, trimmed, token);
            let fwd = trimmed.replace('\\', "/");
            if fwd != trimmed {
                out = replace_case_insensitive(&out, &fwd, token);
            }
        }
    }

    // 3. Redact Windows and Unix user profile paths.
    out = win_user_path_re().replace_all(&out, "<USER>").into_owned();
    out = win_user_fwd_path_re()
        .replace_all(&out, "<USER>")
        .into_owned();
    out = unix_user_path_re()
        .replace_all(&out, "<USER>")
        .into_owned();

    // 4. Redact personal Documents\My Games\<folder> segments if any remain.
    out = my_games_subfolder_re()
        .replace_all(&out, "Documents\\My Games\\<FOLDER>")
        .into_owned();

    // 5. Redact explicit or environment OS username & computer name.
    let username = ctx
        .username
        .clone()
        .or_else(|| std::env::var("USERNAME").ok())
        .or_else(|| std::env::var("USER").ok());
    if let Some(u) = username.as_deref().filter(|s| s.len() >= 3) {
        let pat = format!(r"(?i)\b{}\b", regex::escape(u));
        if let Ok(re) = Regex::new(&pat) {
            out = re.replace_all(&out, "<USER>").into_owned();
        }
    }

    let computer = ctx
        .computer_name
        .clone()
        .or_else(|| std::env::var("COMPUTERNAME").ok());
    if let Some(pc) = computer.as_deref().filter(|s| s.len() >= 3) {
        let pat = format!(r"(?i)\b{}\b", regex::escape(pc));
        if let Ok(re) = Regex::new(&pat) {
            out = re.replace_all(&out, "<PC>").into_owned();
        }
    }

    // 6. Redact emails.
    out = email_re().replace_all(&out, "<EMAIL>").into_owned();

    // 7. Apply any custom user redactions.
    for term in &ctx.custom_terms {
        let t = term.trim();
        if t.len() >= 2 {
            out = replace_case_insensitive(&out, t, "<REDACTED>");
        }
    }

    out
}

/// Maximum byte size allowed for an uploaded anonymized performance diagnostic log (190 KB).
pub const PERF_LOG_MAX_BYTES: usize = 190 * 1024;
const PERF_LOG_HEAD_BYTES: usize = 35 * 1024;
const PERF_LOG_TAIL_BYTES: usize = 60 * 1024;

fn unc_path_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"\\\\[^\s\x22'<>|;,)\]]+\\[^\s\x22'<>|;,)\]]+"#)
            .expect("valid unc path regex")
    })
}

fn generic_drive_path_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)\b[A-Za-z]:[\\/][^\s\x22'<>|;,)\]]+"#)
            .expect("valid drive path regex")
    })
}

fn ansi_escape_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\x1b\[[0-9;]*[A-Za-z]").expect("valid ansi escape regex"))
}

/// Strips ANSI terminal color/cursor escape sequences (such as `\x1b[32m`, `\x1b[0m`) so logs
/// are clean plain text for both parsing and MiniVI Live display.
pub fn strip_ansi_codes(input: &str) -> String {
    if !input.contains('\x1b') {
        return input.to_owned();
    }
    ansi_escape_re().replace_all(input, "").into_owned()
}

/// Applies the full redaction pipeline for anonymized performance log uploads:
/// strips ANSI color escape sequences, Windows user profile names, computer name, configured
/// title/build/cache/data directories, configured game/title executable path & filename, UNC
/// paths, any remaining drive paths, emails, and user custom redaction terms.
pub fn sanitize_performance_log(
    input: &str,
    ctx: &SanitizeContext,
    title_exe: Option<&str>,
) -> String {
    let mut out = strip_ansi_codes(input);

    // Redact the configured title executable path and filename first before general path stripping.
    if let Some(exe) = title_exe.map(str::trim).filter(|s| !s.is_empty()) {
        out = replace_case_insensitive(&out, exe, "<TITLE_DIR>\\<TITLE_EXE>");
        let fwd = exe.replace('\\', "/");
        if fwd != exe {
            out = replace_case_insensitive(&out, &fwd, "<TITLE_DIR>/<TITLE_EXE>");
        }
        if let Some(name) = Path::new(exe).file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            if name.len() >= 5
                && lower != "minivi.exe"
                && lower != "victory.exe"
                && !lower.starts_with("minivi-launcher")
            {
                out = replace_case_insensitive(&out, name, "<TITLE_EXE>");
            }
        }
    }

    // Run standard launcher redaction pipeline (title_dir, build_dir, cache_dir, data_dir,
    // user profile paths, My Games subfolder, OS username, hostname, email, custom terms).
    out = sanitize_text(&out, ctx);

    // Strip any remaining UNC network paths (`\\server\share\...`).
    out = unc_path_re().replace_all(&out, "<UNC_PATH>").into_owned();

    // Strip any remaining Windows drive paths (`D:\SomeFolder\...`, `E:/foo/bar`).
    out = generic_drive_path_re()
        .replace_all(&out, "<PATH>")
        .into_owned();

    out
}

fn floor_utf8_boundary(s: &str, mut idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_utf8_boundary(s: &str, mut idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

fn is_high_priority_diag_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("warn")
        || lower.contains("error")
        || lower.contains("fatal")
        || lower.contains("panic")
        || lower.contains("crash")
        || lower.contains("exception")
        || lower.contains("0xc000")
        || lower.contains("0x887a")
        || lower.contains("device removed")
        || lower.contains("device_removed")
        || lower.contains("device hung")
        || lower.contains("dred")
        || lower.contains("no room")
        || lower.contains("rayquery")
        || lower.contains("ray query")
        || lower.contains("raytracing")
        || lower.contains("rtpso")
        || lower.contains("pipeline library")
        || lower.contains("pipelinelibrary")
}

fn is_periodic_perf_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("fps")
        || lower.contains("vram")
        || lower.contains("budget")
        || lower.contains("preparing")
        || lower.contains("copyback")
        || lower.contains("copy_back")
        || lower.contains("gpu_ms")
        || lower.contains("gpu=")
        || lower.contains("draws")
        || lower.contains("commit")
        || lower.contains("working set")
        || lower.contains("frametime")
        || lower.contains("frame time")
}

/// Builds a high-signal diagnostic slice guaranteed to fit within `max_bytes` (default 190 KB):
/// - If `redacted.len() <= max_bytes`, returns the full log unchanged (`trimmed = false`).
/// - Otherwise keeps:
///   1. First 35 KB (startup switches, GPU/driver/pipeline library load)
///   2. Middle high-signal section: ALL `WARN`/`ERROR`/crash/`DRED`/`no room`/`rayquery`/
///      `pipeline library` lines (capped symmetrically only if diagnostics alone exceed budget)
///      plus evenly sampled periodic FPS/VRAM/preparing breakdown lines across the run
///   3. Last 60 KB (steady-state tail & exit)
pub fn build_high_signal_log_slice(redacted: &str, max_bytes: usize) -> (String, bool) {
    if redacted.len() <= max_bytes {
        return (redacted.to_owned(), false);
    }

    let head_target = PERF_LOG_HEAD_BYTES.min(max_bytes / 3).min(redacted.len());
    let tail_target = PERF_LOG_TAIL_BYTES.min(max_bytes / 2).min(redacted.len());

    let mut head_end = floor_utf8_boundary(redacted, head_target);
    if let Some(nl) = redacted[..head_end].rfind('\n') {
        if nl >= head_end / 2 {
            head_end = nl + 1;
        }
    }

    let raw_tail_start = redacted.len().saturating_sub(tail_target);
    let mut tail_start = ceil_utf8_boundary(redacted, raw_tail_start);
    if tail_start < head_end {
        tail_start = head_end;
    } else if let Some(nl) = redacted[tail_start..].find('\n') {
        let next_line = tail_start + nl + 1;
        if next_line < redacted.len() && next_line > head_end {
            tail_start = next_line;
        }
    }

    let head = redacted[..head_end].trim_end_matches('\n');
    let middle = &redacted[head_end..tail_start];
    let tail = redacted[tail_start..].trim_start_matches('\n');

    let mid_lines: Vec<&str> = middle.lines().collect();
    let total_mid = mid_lines.len();

    let mut diag_indices: Vec<usize> = Vec::new();
    let mut perf_indices: Vec<usize> = Vec::new();
    for (idx, line) in mid_lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if is_high_priority_diag_line(line) {
            diag_indices.push(idx);
        } else if is_periodic_perf_line(line) {
            perf_indices.push(idx);
        }
    }

    // Reserve fixed overhead for trim markers so total output always stays strictly <= max_bytes.
    const MARKER_RESERVE: usize = 240;
    let mid_budget = max_bytes.saturating_sub(head.len() + tail.len() + MARKER_RESERVE);

    let mut selected: Vec<usize> = Vec::new();
    let used_bytes: usize;

    // 1. Keep ALL diagnostic lines (WARN/ERROR/crash/DRED/no room/rayquery/pipeline library).
    // If diagnostics alone exceed mid_budget, keep both early and late diagnostics symmetrically.
    let total_diag_bytes: usize = diag_indices
        .iter()
        .map(|&i| mid_lines[i].len() + 1)
        .sum();
    let kept_diag: usize;
    if total_diag_bytes <= mid_budget {
        for &i in &diag_indices {
            selected.push(i);
        }
        used_bytes = total_diag_bytes;
        kept_diag = diag_indices.len();
    } else {
        let half_budget = mid_budget / 2;
        let mut front: Vec<usize> = Vec::new();
        let mut front_bytes = 0usize;
        for &i in &diag_indices {
            let cost = mid_lines[i].len() + 1;
            if front_bytes + cost > half_budget {
                break;
            }
            front.push(i);
            front_bytes += cost;
        }
        let front_last = front.last().copied();
        let mut back: Vec<usize> = Vec::new();
        let mut back_bytes = 0usize;
        let back_budget = mid_budget.saturating_sub(front_bytes);
        for &i in diag_indices.iter().rev() {
            if front_last.is_some_and(|fl| i <= fl) {
                break;
            }
            let cost = mid_lines[i].len() + 1;
            if back_bytes + cost > back_budget {
                break;
            }
            back.push(i);
            back_bytes += cost;
        }
        back.reverse();
        kept_diag = front.len() + back.len();
        selected.extend(front);
        selected.extend(back);
        used_bytes = front_bytes + back_bytes;
    }

    // 2. Fill remaining middle budget with evenly sampled periodic FPS/VRAM/preparing lines.
    let remaining_budget = mid_budget.saturating_sub(used_bytes);
    let mut kept_perf = 0usize;
    if remaining_budget > 0 && !perf_indices.is_empty() {
        let avg_line_len = (perf_indices
            .iter()
            .map(|&i| mid_lines[i].len() + 1)
            .sum::<usize>()
            / perf_indices.len())
        .max(1);
        let target_samples = (remaining_budget / avg_line_len).max(1);
        let step = if perf_indices.len() <= target_samples {
            1
        } else {
            (perf_indices.len() + target_samples - 1) / target_samples
        };
        let mut perf_bytes = 0usize;
        let mut pos = 0usize;
        while pos < perf_indices.len() {
            let idx = perf_indices[pos];
            let cost = mid_lines[idx].len() + 1;
            if perf_bytes + cost <= remaining_budget {
                selected.push(idx);
                perf_bytes += cost;
                kept_perf += 1;
            }
            pos += step;
        }
    }

    selected.sort_unstable();
    selected.dedup();

    let mut out = String::with_capacity(max_bytes.min(redacted.len()));
    out.push_str(head);
    out.push_str(&format!(
        "\n\n[... middle log trimmed: kept {kept_diag} diagnostic + {kept_perf} periodic perf lines out of {total_mid} middle lines ...]\n"
    ));
    for idx in selected {
        out.push_str(mid_lines[idx]);
        out.push('\n');
    }
    out.push_str("[... steady-state tail ...]\n");
    out.push_str(tail);

    if out.len() > max_bytes {
        let cut = floor_utf8_boundary(&out, max_bytes);
        out.truncate(cut);
    }

    (out, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_windows_user_paths_and_usernames() {
        let ctx = SanitizeContext {
            username: Some("TestPlayer".to_owned()),
            computer_name: Some("WORKSTATION-99".to_owned()),
            ..Default::default()
        };
        let raw = r"Log: C:\Users\TestPlayer\AppData\Local\victory\logs\run.log on WORKSTATION-99 by TestPlayer";
        let clean = sanitize_text(raw, &ctx);
        assert!(!clean.contains("TestPlayer"));
        assert!(!clean.contains("WORKSTATION-99"));
        assert!(clean.contains(r"<USER>\AppData\Local\victory\logs\run.log"));
        assert!(clean.contains("<PC>"));
    }

    #[test]
    fn strips_title_dir_and_custom_folder_name() {
        let ctx = SanitizeContext {
            title_dir: Some(r"D:\XboxDumps\SampleRetailTitleFolder".to_owned()),
            username: Some("Tester".to_owned()),
            ..Default::default()
        };
        let raw = r"Launching D:\XboxDumps\SampleRetailTitleFolder\sample_title.exe (folder SampleRetailTitleFolder)";
        let clean = sanitize_text(raw, &ctx);
        assert!(!clean.contains("SampleRetailTitleFolder"));
        assert!(!clean.contains("XboxDumps"));
        assert!(clean.contains(r"<TITLE_DIR>\sample_title.exe"));
    }

    #[test]
    fn strips_build_dir_email_and_custom_terms() {
        let ctx = SanitizeContext {
            build_exe: Some(r"C:\Users\Alex\Tools\CustomBuild\victory.exe".to_owned()),
            custom_terms: vec!["SecretProjectTag".to_owned()],
            username: Some("Alex".to_owned()),
            ..Default::default()
        };
        let raw = r"Exe: C:\Users\Alex\Tools\CustomBuild\victory.exe contact dev@example.org tag SecretProjectTag";
        let clean = sanitize_text(raw, &ctx);
        assert!(!clean.contains("Alex"));
        assert!(!clean.contains("dev@example.org"));
        assert!(!clean.contains("SecretProjectTag"));
        assert!(clean.contains(r"<BUILD_DIR>\victory.exe"));
        assert!(clean.contains("<EMAIL>"));
        assert!(clean.contains("<REDACTED>"));
    }

    #[test]
    fn preserves_technical_metrics_and_error_codes() {
        let ctx = SanitizeContext {
            username: Some("PlayerOne".to_owned()),
            ..Default::default()
        };
        let raw = "Adapter: NVIDIA GeForce RTX 4060 Ti (16303 MiB) | Error 0x887E0003 | 64.2 fps";
        let clean = sanitize_text(raw, &ctx);
        assert_eq!(clean, raw);
    }

    #[test]
    fn sanitize_performance_log_strips_drive_unc_and_title_exe_paths() {
        let ctx = SanitizeContext {
            title_dir: Some(r"D:\XboxDumps\SampleTitle".to_owned()),
            username: Some("AlexTester".to_owned()),
            custom_terms: vec!["MyPrivateTag".to_owned()],
            ..Default::default()
        };
        let raw = concat!(
            "Launch D:\\XboxDumps\\SampleTitle\\sample_custom_title.exe\n",
            "Loaded shader cache from E:\\FastNVMe\\Shaders\\cache.bin\n",
            "Network share \\\\fileserver01\\builds\\test\\run.log\n",
            "User C:\\Users\\AlexTester\\AppData\\Local\\victory tag MyPrivateTag\n",
            "Stats: 18.4 fps | VRAM 5420/7180 MiB | preparing 4.2ms\n",
        );
        let clean = sanitize_performance_log(
            raw,
            &ctx,
            Some(r"D:\XboxDumps\SampleTitle\sample_custom_title.exe"),
        );
        assert!(!clean.contains("AlexTester"));
        assert!(!clean.contains("sample_custom_title.exe"));
        assert!(!clean.contains("FastNVMe"));
        assert!(!clean.contains("fileserver01"));
        assert!(!clean.contains("MyPrivateTag"));
        assert!(clean.contains("<TITLE_DIR>\\<TITLE_EXE>"));
        assert!(clean.contains("<PATH>"));
        assert!(clean.contains("<UNC_PATH>"));
        assert!(clean.contains("Stats: 18.4 fps | VRAM 5420/7180 MiB | preparing 4.2ms"));

        // Verify ANSI color escape codes are completely stripped before upload
        let colored = "\x1b[2m2026-12-03T18:00:00Z\x1b[0m \x1b[32mINFO\x1b[0m \x1b[1;33m13.3 fps\x1b[0m";
        let stripped = sanitize_performance_log(colored, &ctx, None);
        assert!(!stripped.contains('\x1b'));
        assert_eq!(stripped, "2026-12-03T18:00:00Z INFO 13.3 fps");
    }

    #[test]
    fn high_signal_log_slice_respects_190kb_cap_and_keeps_head_diag_perf_and_tail() {
        let mut raw = String::new();
        raw.push_str("STARTUP_SWITCHES: VICTORY_RAYS=0 GPU=RTX 4060 Ti\n");
        for i in 0..400 {
            raw.push_str(&format!("init line {i:04} loading pipeline library shard\n"));
        }
        // Large noisy middle (~300 KB) with embedded critical diagnostics + periodic perf blocks
        for i in 0..4000 {
            if i == 1200 {
                raw.push_str("WARN: DRED breadcrumb marker recorded\n");
            } else if i == 1800 {
                raw.push_str("ERROR: no room in rayquery descriptor heap\n");
            } else if i == 2500 {
                raw.push_str("INFO: pipeline library cache miss #42\n");
            } else if i % 200 == 0 {
                raw.push_str(&format!(
                    "PERF sample {i}: 14.5 fps | VRAM 6120/7180 MiB | preparing 8.1ms\n"
                ));
            } else {
                raw.push_str(&format!(
                    "TRACE verbose texture streaming chunk #{i:05} padding_0123456789abcdef0123456789\n"
                ));
            }
        }
        for i in 0..200 {
            raw.push_str(&format!("STEADY_TAIL line {i:04} clean shutdown sequence\n"));
        }
        raw.push_str("FINAL_EXIT_SENTINEL: exit_code=0\n");
        assert!(raw.len() > PERF_LOG_MAX_BYTES);

        let (sliced, trimmed) = build_high_signal_log_slice(&raw, PERF_LOG_MAX_BYTES);
        assert!(trimmed);
        assert!(sliced.len() <= PERF_LOG_MAX_BYTES);
        assert!(sliced.contains("STARTUP_SWITCHES: VICTORY_RAYS=0 GPU=RTX 4060 Ti"));
        assert!(sliced.contains("WARN: DRED breadcrumb marker recorded"));
        assert!(sliced.contains("ERROR: no room in rayquery descriptor heap"));
        assert!(sliced.contains("INFO: pipeline library cache miss #42"));
        assert!(sliced.contains("PERF sample"));
        assert!(sliced.contains("FINAL_EXIT_SENTINEL: exit_code=0"));
    }
}
