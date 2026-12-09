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
    "release", "debug", "root", "data", "content", "victory", "minivi", "minixs", "larp",
    "launcher", "desktop", "documents", "downloads", "users", "program files",
    "program files (x86)", "my games",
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

fn tester_key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(?:mxs|mvi)_t_[A-Za-z0-9_\-]{6,}\b").expect("valid tester key regex")
    })
}

fn my_games_subfolder_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)Documents[\\/]My Games[\\/][^\\/\s\x22'<>|;,)\]]+")
            .expect("valid my games path regex")
    })
}

/// Last component of a Windows or Unix path, on any host.
pub(crate) fn path_leaf(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Redacts a configured directory in every spelling a log may use: as configured, with forward
/// slashes, and as Wine prints a host path (`Z:\home\...`).
fn redact_dir(haystack: &str, dir: &str, replacement: &str) -> String {
    let mut out = haystack.to_owned();
    if dir.starts_with('/') {
        let wine = crate::wine::to_wine_path(dir);
        out = replace_case_insensitive(&out, &wine, replacement);
        out = replace_case_insensitive(&out, &wine.replace('\\', "/"), replacement);
    }
    out = replace_case_insensitive(&out, dir, replacement);
    let fwd = dir.replace('\\', "/");
    if fwd != dir {
        out = replace_case_insensitive(&out, &fwd, replacement);
    }
    out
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
        out = redact_dir(&out, trimmed, "<TITLE_DIR>");
        // Also strip the leaf folder name if it looks like a user-named title folder
        let leaf = path_leaf(trimmed);
        {
            let lower = leaf.to_ascii_lowercase();
            if leaf.len() >= 4 && !GENERIC_FOLDER_NAMES.contains(&lower.as_str()) {
                out = replace_case_insensitive(&out, leaf, "<TITLE_DIR>");
            }
        }
    }

    // 2. Replace active build folder path (keep filename if present).
    if let Some(build_exe) = ctx.build_exe.as_deref().filter(|s| !s.trim().is_empty()) {
        if let Some((parent, _)) = build_exe.rsplit_once(['\\', '/']) {
            let trimmed = parent.trim_end_matches(['\\', '/']);
            if !trimmed.is_empty() {
                out = redact_dir(&out, trimmed, "<BUILD_DIR>");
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
            out = redact_dir(&out, trimmed, token);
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

    // 6b. Redact any MiniVI selected-tester invite keys (`mvi_t_...`).
    out = tester_key_re()
        .replace_all(&out, "<TESTER_KEY>")
        .into_owned();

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
/// Strict maximum UTF-8 character count allowed for an uploaded diagnostic log
/// (safely below the Cloudflare Worker's 200,000-character rejection threshold).
pub const PERF_LOG_MAX_CHARS: usize = 195_000;
const PERF_LOG_HEAD_LINES: usize = 60;
const PERF_LOG_TAIL_LINES: usize = 160;
const PERF_LOG_MIDDLE_MAX_BYTES: usize = 50 * 1024;
const PERF_LOG_WARN_DEDUP_LIMIT: usize = 3;
const PERF_LOG_LOOSE_PARTS_LINE_MAX_BYTES: usize = 240;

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
        let name = path_leaf(exe);
        {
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

fn leading_timestamp_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:\[?\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?Z?\]?\s*|\[?\d{2}:\d{2}:\d{2}(?:\.\d+)?\]?\s*)+",
        )
        .expect("valid timestamp regex")
    })
}

fn hex_blob_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(?:0x[0-9a-f]{4,}|[0-9a-f]{8,})\b").expect("valid hex blob regex")
    })
}

fn is_loose_parts_warning(lower: &str) -> bool {
    lower.contains("a pipeline made from loose parts")
        || (lower.contains("loose parts") && lower.contains("pipeline"))
}

/// Detects continuation lines belonging to a multi-line hex dump following a `loose parts` warning
/// (e.g., `0000: 44 58 42 43 ...`, `0x1a, 0x2b, ...`, or dense hex byte rows).
fn looks_like_hex_dump_continuation(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    // Never swallow a real structured log line starting with a timestamp or log level.
    if leading_timestamp_re().is_match(trimmed)
        || lower.starts_with("info")
        || lower.starts_with("warn")
        || lower.starts_with("error")
        || lower.starts_with("debug")
        || lower.starts_with("trace")
        || lower.starts_with("victory_")
    {
        return false;
    }
    // Check if the line is overwhelmingly hex characters, spaces, colons, commas, or `0x` prefixes.
    let mut hex_or_delim = 0usize;
    let mut hex_digits = 0usize;
    for b in trimmed.bytes() {
        if b.is_ascii_hexdigit() {
            hex_or_delim += 1;
            hex_digits += 1;
        } else if matches!(b, b' ' | b'\t' | b':' | b',' | b'-' | b'|' | b'x' | b'X' | b'[' | b']') {
            hex_or_delim += 1;
        }
    }
    hex_digits >= 12 && hex_or_delim * 100 >= trimmed.len() * 80
}

/// Strips massive hex dump payloads from `a pipeline made from loose parts` lines while keeping
/// the readable warning prefix intact.
fn compact_loose_parts_line(line: &str) -> String {
    let trimmed = line.trim_end();
    if trimmed.len() <= PERF_LOG_LOOSE_PARTS_LINE_MAX_BYTES {
        return trimmed.to_owned();
    }
    let cut = floor_utf8_boundary(trimmed, PERF_LOG_LOOSE_PARTS_LINE_MAX_BYTES);
    format!("{} ... [hex dump stripped]", trimmed[..cut].trim_end())
}

fn is_error_or_crash_line(lower: &str) -> bool {
    lower.contains("error")
        || lower.contains("fatal")
        || lower.contains("panic")
        || lower.contains("crash")
        || lower.contains("exception")
        || lower.contains("0xc000")
        || lower.contains("0x887a")
        || lower.contains("0x8007000e")
        || lower.contains("out of memory")
        || lower.contains("device removed")
        || lower.contains("device_removed")
        || lower.contains("device hung")
        || lower.contains("dred")
        || lower.contains("no room")
}

fn is_warn_line(lower: &str) -> bool {
    lower.contains("warn") || is_loose_parts_warning(lower)
}

fn is_periodic_summary_line(lower: &str) -> bool {
    lower.contains("the card's clock per frame")
        || lower.contains("preparing per frame")
        || lower.contains("ray queries: lifted")
        || lower.contains("rayquery")
        || lower.contains("ray query")
        || lower.contains("raytracing")
        || lower.contains("rtpso")
        || lower.contains("vram")
        || lower.contains("commit left")
        || lower.contains("residency")
        || lower.contains("sweep:")
        || lower.contains("pipeline library")
        || lower.contains("pipelinelibrary")
        || lower.contains("fps")
        || lower.contains("budget")
        || lower.contains("preparing")
        || lower.contains("copyback")
        || lower.contains("copy_back")
        || lower.contains("gpu_ms")
        || lower.contains("gpu=")
        || lower.contains("draws")
        || lower.contains("working set")
        || lower.contains("frametime")
        || lower.contains("frame time")
}

/// Normalizes a `WARN` line for deduplication so identical warnings with different timestamps or
/// hex hashes/addresses collapse under the same key (capped at `PERF_LOG_WARN_DEDUP_LIMIT`).
fn warning_dedup_key(line: &str, lower: &str) -> String {
    if is_loose_parts_warning(lower) {
        return "loose_parts_pipeline".to_owned();
    }
    let no_ts = leading_timestamp_re().replace(line.trim(), "");
    let compact = if no_ts.len() > 200 {
        let cut = floor_utf8_boundary(&no_ts, 200);
        &no_ts[..cut]
    } else {
        no_ts.as_ref()
    };
    hex_blob_re()
        .replace_all(&compact.to_ascii_lowercase(), "<hex>")
        .into_owned()
}

fn format_trim_marker(skipped_lines: usize) -> String {
    if skipped_lines == 1 {
        "--- [trimmed 1 line] ---".to_owned()
    } else {
        format!("--- [trimmed {skipped_lines} lines] ---")
    }
}

/// Builds a smart chronological diagnostic slice guaranteed to fit within `max_bytes` (default 190 KB):
/// - If `redacted.len() <= max_bytes`, returns the full log unchanged (`trimmed = false`).
/// - Otherwise emits chronological sections separated by `--- [trimmed X lines] ---`:
///   1. **Header (always keep):** First 60 lines (version, console profile, switches, GPU/driver/D3D12 init, RT preset, VRAM budget).
///   2. **Middle highlights (chronological, capped at ~50 KB):**
///      - Every `ERROR` and `WARN` line (deduplicating repeated identical warnings after 3 occurrences,
///        stripping huge hex dumps from `a pipeline made from loose parts` warnings).
///      - Evenly sampled periodic perf/memory/RT summaries (`the card's clock per frame`,
///        `preparing per frame`, `ray queries: lifted`, `VRAM`, `COMMIT LEFT`, `residency`, `DRED`,
///        `device removed`, `0x887A`, `0x8007000E`, `out of memory`, `sweep:`, FPS/budget).
///   3. **Tail (always keep):** Last 160 lines before exit/crash (preserving the full 96-event
///      `when the host device went` ring buffer and final crash/error lines intact).
pub fn build_high_signal_log_slice(redacted: &str, max_bytes: usize) -> (String, bool) {
    let effective_max_bytes = max_bytes.min(PERF_LOG_MAX_CHARS);
    if redacted.len() <= effective_max_bytes && redacted.chars().count() <= PERF_LOG_MAX_CHARS {
        return (redacted.to_owned(), false);
    }
    let max_bytes = effective_max_bytes;

    let lines: Vec<&str> = redacted.lines().collect();
    let total_lines = lines.len();
    if total_lines == 0 {
        return (String::new(), false);
    }

    let head_end = PERF_LOG_HEAD_LINES.min(total_lines);
    let tail_start = total_lines
        .saturating_sub(PERF_LOG_TAIL_LINES)
        .max(head_end);

    // Compact any pathological hex-spam `loose parts` lines in header/tail only if needed, while
    // preserving normal lines verbatim.
    let head_lines: Vec<String> = lines[..head_end]
        .iter()
        .map(|&l| {
            if l.len() > 1024 && is_loose_parts_warning(&l.to_ascii_lowercase()) {
                compact_loose_parts_line(l)
            } else {
                l.to_owned()
            }
        })
        .collect();
    let tail_lines: Vec<String> = lines[tail_start..]
        .iter()
        .map(|&l| {
            if l.len() > 1024 && is_loose_parts_warning(&l.to_ascii_lowercase()) {
                compact_loose_parts_line(l)
            } else {
                l.to_owned()
            }
        })
        .collect();

    let head_bytes: usize = head_lines.iter().map(|l| l.len() + 1).sum();
    let tail_bytes: usize = tail_lines.iter().map(|l| l.len() + 1).sum();

    // Reserve space for header, tail, and trim markers so the tail is ALWAYS preserved intact.
    const BASE_MARKER_RESERVE: usize = 128;
    let available_for_mid = max_bytes.saturating_sub(head_bytes + tail_bytes + BASE_MARKER_RESERVE);
    let mid_budget = available_for_mid.min(PERF_LOG_MIDDLE_MAX_BYTES);

    // Scan middle lines in chronological order, separating critical errors, deduplicated warnings,
    // and periodic perf/memory/RT summaries while skipping `loose parts` hex dumps.
    let mut error_entries: Vec<(usize, String)> = Vec::new();
    let mut warn_entries: Vec<(usize, String)> = Vec::new();
    let mut perf_entries: Vec<(usize, String)> = Vec::new();
    let mut warn_counts: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    let mut in_loose_parts_hex = false;

    for idx in head_end..tail_start {
        let raw_line = lines[idx];
        if raw_line.trim().is_empty() {
            in_loose_parts_hex = false;
            continue;
        }
        if in_loose_parts_hex && looks_like_hex_dump_continuation(raw_line) {
            continue;
        }
        in_loose_parts_hex = false;

        let lower = raw_line.to_ascii_lowercase();
        let loose_parts = is_loose_parts_warning(&lower);
        if loose_parts {
            in_loose_parts_hex = true;
            let count = warn_counts
                .entry("loose_parts_pipeline".to_owned())
                .or_insert(0);
            *count += 1;
            if *count <= PERF_LOG_WARN_DEDUP_LIMIT {
                warn_entries.push((idx, compact_loose_parts_line(raw_line)));
            }
            continue;
        }

        if is_error_or_crash_line(&lower) {
            error_entries.push((idx, raw_line.to_owned()));
        } else if is_warn_line(&lower) {
            let key = warning_dedup_key(raw_line, &lower);
            let count = warn_counts.entry(key).or_insert(0);
            *count += 1;
            if *count <= PERF_LOG_WARN_DEDUP_LIMIT {
                warn_entries.push((idx, raw_line.to_owned()));
            }
        } else if is_periodic_summary_line(&lower) {
            perf_entries.push((idx, raw_line.to_owned()));
        }
    }

    // Reserve realistic marker overhead per kept non-adjacent line (~32 bytes each).
    const MARKER_BYTES_EST: usize = 32;
    let mut kept_middle: Vec<(usize, String)> = Vec::new();
    let mut mid_used_bytes = 0usize;

    // Priority 1: Keep ERROR / crash / DRED / OOM / device-removed lines (evenly sampled only if
    // error spam alone exceeds 60% of the middle budget, preserving both start and end).
    let diag_budget = if perf_entries.is_empty() {
        mid_budget
    } else {
        // Guarantee periodic timeline summaries get at least 40% of middle budget when present.
        (mid_budget * 3) / 5
    };

    let push_evenly = |entries: &[(usize, String)],
                       budget: usize,
                       out: &mut Vec<(usize, String)>,
                       used: &mut usize| {
        if entries.is_empty() || budget == 0 {
            return;
        }
        let total_cost: usize = entries
            .iter()
            .map(|(_, l)| l.len() + 1 + MARKER_BYTES_EST)
            .sum();
        if total_cost <= budget {
            for item in entries {
                out.push(item.clone());
                *used += item.1.len() + 1 + MARKER_BYTES_EST;
            }
            return;
        }
        // Always pin both endpoints (earliest + latest before crash/exit) so the full timeline
        // span is guaranteed, then evenly sample interior entries into the remaining budget.
        let mut local_used = 0usize;
        let first_cost = entries[0].1.len() + 1 + MARKER_BYTES_EST;
        let last_i = entries.len() - 1;
        let last_cost = entries[last_i].1.len() + 1 + MARKER_BYTES_EST;

        if entries.len() >= 2 && first_cost + last_cost <= budget {
            out.push(entries[0].clone());
            out.push(entries[last_i].clone());
            local_used += first_cost + last_cost;
            *used += first_cost + last_cost;

            let interior = &entries[1..last_i];
            let rem_budget = budget.saturating_sub(local_used);
            if !interior.is_empty() && rem_budget > 0 {
                let interior_cost: usize = interior
                    .iter()
                    .map(|(_, l)| l.len() + 1 + MARKER_BYTES_EST)
                    .sum();
                let avg_cost = (interior_cost / interior.len()).max(1);
                let max_interior = (rem_budget / avg_cost).min(interior.len());
                if max_interior > 0 {
                    let mut last_picked: Option<usize> = None;
                    for s in 0..max_interior {
                        let pos = ((s * 2 + 1) * interior.len()) / (max_interior * 2);
                        let pos = pos.min(interior.len() - 1);
                        if last_picked == Some(pos) {
                            continue;
                        }
                        let item = &interior[pos];
                        let cost = item.1.len() + 1 + MARKER_BYTES_EST;
                        if local_used + cost > budget {
                            continue;
                        }
                        out.push(item.clone());
                        local_used += cost;
                        *used += cost;
                        last_picked = Some(pos);
                    }
                }
            }
        } else if first_cost <= budget {
            out.push(entries[0].clone());
            *used += first_cost;
        } else if last_cost <= budget {
            out.push(entries[last_i].clone());
            *used += last_cost;
        }
    };

    // Keep ERROR lines first, then deduplicated WARN lines, then evenly sampled periodic summaries.
    push_evenly(&error_entries, diag_budget, &mut kept_middle, &mut mid_used_bytes);
    let warn_budget = diag_budget.saturating_sub(mid_used_bytes);
    push_evenly(&warn_entries, warn_budget, &mut kept_middle, &mut mid_used_bytes);
    let perf_budget = mid_budget.saturating_sub(mid_used_bytes);
    push_evenly(&perf_entries, perf_budget, &mut kept_middle, &mut mid_used_bytes);

    kept_middle.sort_by_key(|(idx, _)| *idx);
    kept_middle.dedup_by_key(|(idx, _)| *idx);

    // Assemble final output in strict chronological order with `--- [trimmed X lines] ---` markers.
    let assemble = |middle_slice: &[(usize, String)]| -> String {
        let mut out = String::with_capacity(max_bytes.min(redacted.len()));
        for l in &head_lines {
            out.push_str(l);
            out.push('\n');
        }

        let mut prev_idx: Option<usize> = if head_end > 0 {
            Some(head_end - 1)
        } else {
            None
        };

        for (idx, text) in middle_slice {
            if let Some(prev) = prev_idx {
                let gap = idx.saturating_sub(prev + 1);
                if gap > 0 {
                    out.push_str(&format_trim_marker(gap));
                    out.push('\n');
                }
            }
            out.push_str(text);
            out.push('\n');
            prev_idx = Some(*idx);
        }

        if tail_start < total_lines {
            if let Some(prev) = prev_idx {
                let gap = tail_start.saturating_sub(prev + 1);
                if gap > 0 {
                    out.push_str(&format_trim_marker(gap));
                    out.push('\n');
                }
            }
            for (i, l) in tail_lines.iter().enumerate() {
                out.push_str(l);
                if i + 1 < tail_lines.len() || redacted.ends_with('\n') {
                    out.push('\n');
                }
            }
        }
        out
    };

    let mut out = assemble(&kept_middle);

    // Safety net: if actual assembled output still exceeds `max_bytes` (e.g. very small custom
    // `max_bytes` or unusually long lines), thin middle entries first while keeping header & tail.
    while out.len() > max_bytes && !kept_middle.is_empty() {
        let drop_pos = kept_middle.len() / 2;
        kept_middle.remove(drop_pos);
        out = assemble(&kept_middle);
    }

    // Extreme fallback: if header + tail alone exceeds `max_bytes`, keep the full tail intact and
    // trim the front of the output cleanly on a UTF-8 boundary.
    if out.len() > max_bytes {
        let start = ceil_utf8_boundary(&out, out.len() - max_bytes);
        out = out[start..].to_owned();
    }

    // Strict UTF-8 character cap guard (<= 195,000 chars) so the Cloudflare Worker never rejects
    // an upload for exceeding its 200,000-character limit.
    if out.chars().count() > PERF_LOG_MAX_CHARS {
        let keep_from = out
            .char_indices()
            .rev()
            .nth(PERF_LOG_MAX_CHARS.saturating_sub(1))
            .map(|(i, _)| i)
            .unwrap_or(0);
        out = out[keep_from..].to_owned();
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
    fn strips_host_dirs_printed_as_wine_paths() {
        let ctx = SanitizeContext {
            title_dir: Some("/mnt/ssd/dumps/SampleRetailTitleFolder".to_owned()),
            build_exe: Some("/mnt/ssd/PrivateTools/MiniXS.exe".to_owned()),
            username: Some("Tester".to_owned()),
            ..Default::default()
        };
        let raw = r"play Z:\mnt\ssd\dumps\SampleRetailTitleFolder from Z:\mnt\ssd\PrivateTools\MiniXS.exe";
        let clean = sanitize_text(raw, &ctx);
        assert_eq!(clean, r"play <TITLE_DIR> from <BUILD_DIR>\MiniXS.exe");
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
        assert!(sliced.contains("--- [trimmed "));
    }

    #[test]
    fn short_log_under_190kb_is_returned_unchanged() {
        let mut short = String::new();
        for i in 0..80 {
            short.push_str(&format!(
                "2026-12-04T12:00:{:02}Z INFO line {i:03}: normal gameplay frame\n",
                i % 60
            ));
        }
        assert!(short.len() < PERF_LOG_MAX_BYTES);
        let (out, trimmed) = build_high_signal_log_slice(&short, PERF_LOG_MAX_BYTES);
        assert!(!trimmed);
        assert_eq!(out, short);
        assert!(!out.contains("--- [trimmed "));
    }

    #[test]
    fn five_mb_crash_log_preserves_header_middle_timeline_errors_and_96_event_ring_tail_without_loose_parts_hex_spam()
    {
        let ctx = SanitizeContext {
            title_dir: Some(r"D:\Games\SecretTitleRoot".to_owned()),
            build_exe: Some(r"C:\Users\AliceDev\MiniVI\builds\MiniVI.exe".to_owned()),
            username: Some("AliceDev".to_owned()),
            computer_name: Some("ALICE-RIG".to_owned()),
            ..Default::default()
        };

        let mut raw = String::with_capacity(6 * 1024 * 1024);

        // 1. 60-line startup header (version, console profile, switches, GPU/driver/D3D12, RT, VRAM)
        raw.push_str("HEADER_LINE_01: MiniVI v2026.12.03.08 console=series-x rt=hw\n");
        raw.push_str(
            "HEADER_LINE_02: Launching D:\\Games\\SecretTitleRoot\\sample_retail.exe from C:\\Users\\AliceDev\\MiniVI\\builds\\MiniVI.exe on ALICE-RIG\n",
        );
        for i in 3..=59 {
            raw.push_str(&format!(
                "HEADER_LINE_{i:02}: D3D12 init GPU=RTX 4060 Ti driver=621.24 VRAM budget=7180 MiB\n"
            ));
        }
        raw.push_str("HEADER_LINE_60: startup complete entering title loop\n");

        // 2. Massive ~5 MB middle (90-minute session)
        let huge_hex_inline = "deadbeefcafe1234".repeat(260); // >4 KB single-line hex payload
        let hex_cont_row = "  0000: 44 58 42 43 1a 2b 3c 4d 5e 6f 70 81 92 a3 b4 c5 deadbeef";

        for i in 0..600usize {
            // Early, middle, and late timeline periodic perf/memory/RT summaries
            raw.push_str(&format!(
                "2026-12-04T12:{:02}:{:02}Z INFO minute_{i:03} the card's clock per frame: 41.2ms | preparing per frame: 7.4ms | VRAM 6420/7180 MiB | COMMIT LEFT 980 MiB\n",
                (i / 60) % 60,
                i % 60
            ));
            if i % 10 == 0 {
                raw.push_str(&format!(
                    "2026-12-04T12:{:02}:00Z INFO minute_{i:03} ray queries: lifted 142 | residency ok | sweep: freed 48 MiB\n",
                    (i / 60) % 60
                ));
            }

            // Huge `loose parts` hex spam (400 occurrences with 4 KB inline + 10-line hex dump!)
            if i < 400 {
                raw.push_str(&format!(
                    "2026-12-04T12:15:00Z WARN: a pipeline made from loose parts hash=0x{i:08x} blob={huge_hex_inline}\n"
                ));
                for r in 0..10 {
                    raw.push_str(&format!("{hex_cont_row} {r:04x}\n"));
                }
            }

            // Repeated identical generic warning (50 occurrences -> deduped after 3)
            if i < 50 {
                raw.push_str(&format!(
                    "2026-12-04T12:{:02}:11Z WARN: transient staging ring contention ptr=0x{i:08x}\n",
                    i % 60
                ));
            }

            // Distinct critical middle errors
            if i == 120 {
                raw.push_str("2026-12-04T12:20:00Z ERROR: D3D12 0x8007000E out of memory during texture commit\n");
            } else if i == 300 {
                raw.push_str("2026-12-04T12:45:00Z ERROR: DRED auto-breadcrumb warning 0x887A0006 device removed risk\n");
            } else if i == 480 {
                raw.push_str("2026-12-04T13:10:00Z ERROR: late-session residency pressure spike\n");
            }

            // Noisy low-signal filler lines to exceed 5 MB cleanly
            for j in 0..70 {
                raw.push_str(&format!(
                    "TRACE noisy stream chunk m={i:03} c={j:02} payload_abcdefghijklmnopqrstuvwxyz_0123456789\n"
                ));
            }
        }

        // 3. Full 160-line crash tail including 96-event `when the host device went` ring buffer
        for i in 0..56 {
            raw.push_str(&format!("TAIL_PRE_CRASH_{i:02}: frame submission active\n"));
        }
        raw.push_str("ERROR: when the host device went (DXGI_ERROR_DEVICE_HUNG 0x887A0006)\n");
        for ev in 0..96 {
            raw.push_str(&format!(
                "  ring_event_{ev:02}: cmdlist=main draw={ev:03} pso=0xabcd{ev:04x}\n"
            ));
        }
        for i in 0..6 {
            raw.push_str(&format!("TAIL_DRED_FINAL_{i}: breadcrumb op completed\n"));
        }
        raw.push_str("FATAL_EXIT_SENTINEL: exit_code=0x887A0006\n");

        assert!(
            raw.len() > 5 * 1024 * 1024,
            "simulated crash log must exceed 5 MB (got {} bytes)",
            raw.len()
        );

        let redacted = sanitize_performance_log(
            &raw,
            &ctx,
            Some(r"D:\Games\SecretTitleRoot\sample_retail.exe"),
        );
        let (sliced, trimmed) = build_high_signal_log_slice(&redacted, PERF_LOG_MAX_BYTES);

        assert!(trimmed);
        assert!(
            sliced.len() <= PERF_LOG_MAX_BYTES,
            "sliced log {} bytes exceeds 190 KB cap",
            sliced.len()
        );

        // PII/path sanitization remains 100% intact
        assert!(!sliced.contains("AliceDev"));
        assert!(!sliced.contains("ALICE-RIG"));
        assert!(!sliced.contains("SecretTitleRoot"));
        assert!(!sliced.contains("sample_retail.exe"));
        assert!(sliced.contains("<TITLE_DIR>\\<TITLE_EXE>"));
        assert!(sliced.contains("<BUILD_DIR>\\MiniVI.exe"));
        assert!(sliced.contains("<PC>"));

        // Clear trim markers present
        assert!(sliced.contains("--- [trimmed "));

        // All 60 header lines preserved
        assert!(sliced.contains("HEADER_LINE_01:"));
        assert!(sliced.contains("HEADER_LINE_60:"));

        // Middle critical errors preserved
        assert!(sliced.contains("0x8007000E out of memory"));
        assert!(sliced.contains("DRED auto-breadcrumb warning 0x887A0006"));
        assert!(sliced.contains("late-session residency pressure spike"));

        // Even timeline sampling across start, middle, and late session
        assert!(sliced.contains("minute_000"));
        assert!(sliced.contains("minute_599"));
        assert!(sliced.contains("the card's clock per frame"));
        assert!(sliced.contains("preparing per frame"));
        assert!(sliced.contains("COMMIT LEFT"));
        assert!(sliced.contains("ray queries: lifted"));
        assert!(sliced.contains("sweep:"));

        // Repeated warnings deduplicated at <= 3 occurrences AND huge hex spam stripped
        let loose_parts_count = sliced
            .matches("a pipeline made from loose parts")
            .count();
        assert!(
            (1..=3).contains(&loose_parts_count),
            "expected 1..=3 loose parts warnings, got {loose_parts_count}"
        );
        assert!(!sliced.contains(&huge_hex_inline[..512]));
        assert!(!sliced.contains("0000: 44 58 42 43"));

        let generic_warn_count = sliced
            .matches("transient staging ring contention")
            .count();
        assert_eq!(generic_warn_count, 3);

        // Full 96-event crash ring buffer + final exit sentinel preserved intact in the tail
        assert!(sliced.contains("when the host device went"));
        for ev in 0..96 {
            assert!(
                sliced.contains(&format!("ring_event_{ev:02}:")),
                "missing ring buffer event {ev:02} from preserved tail"
            );
        }
        assert!(sliced.contains("FATAL_EXIT_SENTINEL: exit_code=0x887A0006"));

        // Strict chronological ordering
        let p_head = sliced.find("HEADER_LINE_60:").unwrap();
        let p_early = sliced.find("0x8007000E out of memory").unwrap();
        let p_mid = sliced.find("DRED auto-breadcrumb warning").unwrap();
        let p_late = sliced.find("late-session residency pressure spike").unwrap();
        let p_tail = sliced.find("when the host device went").unwrap();
        assert!(p_head < p_early && p_early < p_mid && p_mid < p_late && p_late < p_tail);
        assert!(sliced.chars().count() <= PERF_LOG_MAX_CHARS);
    }

    #[test]
    fn high_signal_slice_strictly_caps_utf8_chars_at_195k_even_for_larger_max_bytes() {
        let mut raw = String::with_capacity(260_000);
        for i in 0..2_600 {
            raw.push_str(&format!(
                "2026-12-04T15:00:00Z INFO frame={i:05} — fps=60.0 vram=6100 MB payload=abcdefghijklmnopqrstuvwxyz0123456789\n"
            ));
        }
        assert!(raw.chars().count() > 200_000);

        // Even if a caller passes a larger byte limit (e.g. 250 KB), the hard 195,000-char
        // Worker safety cap must always hold.
        let (sliced, trimmed) = build_high_signal_log_slice(&raw, 250_000);
        assert!(trimmed);
        assert!(
            sliced.chars().count() <= PERF_LOG_MAX_CHARS,
            "sliced char count {} exceeded PERF_LOG_MAX_CHARS ({PERF_LOG_MAX_CHARS})",
            sliced.chars().count()
        );
    }

    #[test]
    fn scrubs_tester_invite_keys_in_text_and_logs() {
        let ctx = SanitizeContext {
            username: Some("TesterUser".to_owned()),
            ..Default::default()
        };
        let raw = "X-Tester-Key: mvi_t_AbCdEf123456_secret99 failed at C:\\Users\\TesterUser\\Desktop\\test.log with mvi_t_9988776655";
        let clean = sanitize_text(raw, &ctx);
        assert!(!clean.contains("mvi_t_AbCdEf123456_secret99"));
        assert!(!clean.contains("mvi_t_9988776655"));
        assert!(!clean.contains("TesterUser"));
        assert_eq!(clean.matches("<TESTER_KEY>").count(), 2);

        let clean_perf = sanitize_performance_log(raw, &ctx, None);
        assert!(!clean_perf.contains("mvi_t_AbCdEf123456_secret99"));
        assert!(!clean_perf.contains("mvi_t_9988776655"));
    }

    #[test]
    fn scrubs_mxs_t_and_legacy_mvi_t_tester_keys() {
        let ctx = SanitizeContext::default();
        let raw = "key1=mxs_t_NewKey987654 key2=mvi_t_OldKey123456";
        let clean = sanitize_text(raw, &ctx);
        assert!(!clean.contains("mxs_t_NewKey987654"));
        assert!(!clean.contains("mvi_t_OldKey123456"));
        assert_eq!(clean.matches("<TESTER_KEY>").count(), 2);

        let clean_perf = sanitize_performance_log(raw, &ctx, None);
        assert!(!clean_perf.contains("mxs_t_NewKey987654"));
        assert!(!clean_perf.contains("mvi_t_OldKey123456"));
    }
}
