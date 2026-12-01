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
        let raw = r"Launching D:\XboxDumps\SampleRetailTitleFolder\game_scarlett_master.exe (folder SampleRetailTitleFolder)";
        let clean = sanitize_text(raw, &ctx);
        assert!(!clean.contains("SampleRetailTitleFolder"));
        assert!(!clean.contains("XboxDumps"));
        assert!(clean.contains(r"<TITLE_DIR>\game_scarlett_master.exe"));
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
}
