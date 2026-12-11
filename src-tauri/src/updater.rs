use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex as StdMutex, OnceLock};

use anyhow::{Context, Result};
use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::config::{
    file_sha256, launcher_data_dir, looks_like_title_executable, InstalledBuild, LauncherConfig,
};
use crate::runner::{
    check_self_update_allowed, ProcessLogLine, ProcessPhase, ProcessStatusPayload, SharedRunner,
};

pub const GITHUB_REPO_URL: &str = "https://github.com/Androtim/MiniXS.git";
pub const GITHUB_RELEASES_API: &str = "https://api.github.com/repos/Androtim/MiniXS/releases";
pub const GITHUB_RELEASES_ATOM: &str = "https://github.com/Androtim/MiniXS/releases.atom";
pub const GITHUB_RELEASES_LATEST_WEB: &str = "https://github.com/Androtim/MiniXS/releases/latest";
pub const GITHUB_RELEASES_DOWNLOAD_BASE: &str = "https://github.com/Androtim/MiniXS/releases/download";
/// Optional multi-host fallback release feeds (Forgejo/Codeberg REST Releases API or static `releases.json`)
/// queried automatically if GitHub Releases returns HTTP 403/404/429/451 or is unreachable.
pub const FALLBACK_RELEASE_FEEDS: &[&str] = &[];
pub const GITHUB_COMMITS_API: &str =
    "https://api.github.com/repos/Androtim/MiniXS/commits?per_page=10";
pub const GITHUB_COMMITS_ATOM: &str = "https://github.com/Androtim/MiniXS/commits/main.atom";
pub const LAUNCHER_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/dansha242/minixs-launcher-zh/releases/latest";
pub const LAUNCHER_RELEASES_ATOM: &str =
    "https://github.com/dansha242/minixs-launcher-zh/releases.atom";
pub const LAUNCHER_RELEASES_LATEST_WEB: &str =
    "https://github.com/dansha242/minixs-launcher-zh/releases/latest";
pub const LAUNCHER_RELEASES_DOWNLOAD_BASE: &str =
    "https://github.com/dansha242/minixs-launcher-zh/releases/download";
/// Remote live advisories JSON hosted on `raw.githubusercontent.com` (zero GitHub API rate limit).
/// Editing `advisories.json` on `main` broadcasts build recalls / warnings / top hero overrides
/// to all users without shipping a launcher update.
pub const ADVISORIES_RAW_URL: &str =
    "https://raw.githubusercontent.com/Androtim/MiniXS-Launcher/main/advisories.json";
pub const LAUNCHER_VERSION: &str = env!("CARGO_PKG_VERSION");
const USER_AGENT: &str = concat!("MiniVI-Launcher/", env!("CARGO_PKG_VERSION"));
/// Default cache TTL for GitHub API & Atom feeds (5 minutes) so tab switches don't burn quota.
pub const GITHUB_CACHE_TTL_SECS: u64 = 300;

pub const MINIXS_EXE_NAME: &str = "MiniXS.exe";
pub const MINIXS_SHA256_ASSET: &str = "MiniXS.exe.sha256";
pub const PRIMARY_EXE_NAME: &str = "MiniVI.exe";
pub const LEGACY_EXE_NAME: &str = "victory.exe";
pub const PRIMARY_SHA256_ASSET: &str = "MiniVI.exe.sha256";

/// Returns `true` for SemVer `v2.0.0+` releases (`2 <= major < 2000`) that ship `MiniXS.exe`
/// (vs older `v2026.*` CalVer builds that shipped `MiniVI.exe`).
pub fn tag_prefers_minixs_exe(tag: &str) -> bool {
    parse_release_version(tag).is_some_and(|v| v.is_semver_v2_plus())
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static SELF_UPDATE_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

pub const LAUNCHER_SETUP_ASSET: &str = "MiniVI-Launcher-setup.exe";
pub const LAUNCHER_PORTABLE_ASSET: &str = "MiniVI-Launcher-portable.exe";
pub const LAUNCHER_SHA256SUMS_ASSET: &str = "SHA256SUMS.txt";
pub const LAUNCHER_LINUX_APPIMAGE_ASSET: &str = "MiniXS-Launcher-linux-x86_64.AppImage";
pub const LAUNCHER_LINUX_SHA256SUMS_ASSET: &str = "SHA256SUMS-linux.txt";

/// Release asset names for the running platform: `(setup, portable, checksums)`.
/// On Linux the AppImage takes the "portable" slot; there is no installer asset.
fn platform_launcher_assets() -> (Option<&'static str>, &'static str, &'static str) {
    if cfg!(windows) {
        (
            Some(LAUNCHER_SETUP_ASSET),
            LAUNCHER_PORTABLE_ASSET,
            LAUNCHER_SHA256SUMS_ASSET,
        )
    } else {
        (
            None,
            LAUNCHER_LINUX_APPIMAGE_ASSET,
            LAUNCHER_LINUX_SHA256SUMS_ASSET,
        )
    }
}

/// Path of the running AppImage (`$APPIMAGE`), if the launcher was started from one.
#[cfg(not(windows))]
fn running_appimage_path() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
}

/// Whether this launcher instance can replace itself with a downloaded release.
fn platform_can_self_update() -> bool {
    #[cfg(windows)]
    {
        true
    }
    #[cfg(not(windows))]
    {
        running_appimage_path().is_some()
    }
}
pub const LEGACY_INSTALL_DIR_NAME: &str = "MiniVI Launcher";
pub const CURRENT_INSTALL_DIR_NAME: &str = "MiniXS Launcher";
pub const LEGACY_CLEANUP_ARG: &str = "--cleanup-legacy-install";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseAssetInfo {
    pub name: String,
    pub download_url: String,
    pub size_bytes: u64,
    pub sha256_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MiniViReleaseInfo {
    pub tag_name: String,
    pub name: String,
    pub body: String,
    pub published_at: String,
    pub html_url: String,
    pub prerelease: bool,
    pub warning: Option<String>,
    pub exe_asset: Option<ReleaseAssetInfo>,
    pub sha256_asset: Option<ReleaseAssetInfo>,
}

/// Filters MiniVI releases based on verified tester status:
/// general public users only see stable (`!prerelease`) releases; verified testers see both
/// stable and pre-release builds.
#[allow(dead_code)]
pub fn filter_releases_for_user(
    releases: Vec<MiniViReleaseInfo>,
    is_verified_tester: bool,
) -> Vec<MiniViReleaseInfo> {
    if is_verified_tester {
        releases
    } else {
        releases.into_iter().filter(|r| !r.prerelease).collect()
    }
}

/// Guards `install_release` so pre-release builds cannot be downloaded without a verified tester key.
pub fn check_release_install_allowed(
    release: &MiniViReleaseInfo,
    tester_key: Option<&str>,
) -> std::result::Result<(), String> {
    if release.prerelease {
        let has_key = tester_key.map(str::trim).is_some_and(|s| !s.is_empty());
        if !has_key {
            return Err("Pre-release builds require a verified tester key.".to_owned());
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceCommitInfo {
    pub sha: String,
    pub short_sha: String,
    pub message: String,
    pub author: String,
    pub date: String,
    pub html_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherUpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub notes: String,
    pub install_mode: String, // "installed" | "portable"
    pub setup_download_url: Option<String>,
    pub portable_download_url: Option<String>,
    pub checksums_url: Option<String>,
    pub asset_size_bytes: Option<u64>,
    pub can_auto_update: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherUpdateProgress {
    pub stage: String, // "downloading" | "verifying" | "installing" | "error"
    pub percent: f64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildToolchainStatus {
    pub git_available: bool,
    pub git_version: Option<String>,
    pub cargo_available: bool,
    pub cargo_version: Option<String>,
    pub linker_kind: String, // "msvc" | "mingw" | "missing"
    pub linker_detail: String,
    pub ready_to_build: bool,
    pub source_cloned: bool,
    pub local_head_sha: Option<String>,
    pub detected_binary_target: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceBuildProgress {
    pub stage: String, // "checking" | "downloading" | "verifying" | "syncing" | "compiling" | "packaging" | "complete" | "error"
    pub percent: f64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdvisoryBanner {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default = "default_advisory_severity")]
    pub severity: String, // "info" | "warn" | "error"
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<String>, // "top" | "inline"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>, // "compact" | "normal" | "hero"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>, // "red" | "amber" | "blue" | "purple" | "emerald"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cta_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cta_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_tab: Option<String>,
}

fn default_advisory_severity() -> String {
    "warn".to_owned()
}

/// Remote live build/launcher advisories fetched from `advisories.json` (zero launcher update needed).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherAdvisories {
    pub global_banner: Option<AdvisoryBanner>,
    pub recommended_minivi_tag: Option<String>,
    pub recalled_builds: HashMap<String, String>,
    pub recalled_shas: HashMap<String, String>,
    pub launcher_warnings: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    #[serde(default)]
    browser_download_url: Option<String>,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default, alias = "size_bytes")]
    size: u64,
    #[serde(default, alias = "sha256")]
    digest: Option<String>,
}

impl GhAsset {
    /// Resolves the actual file download URL, strictly preferring `browser_download_url`
    /// (GitHub/Forgejo direct asset download) over custom-manifest `download_url` and only
    /// falling back to `url` when both are absent (never selecting GitHub's API metadata `url`
    /// over `browser_download_url`).
    fn resolved_download_url(&self) -> Option<String> {
        self.browser_download_url
            .as_deref()
            .or(self.download_url.as_deref())
            .or(self.url.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }
}

#[derive(Debug, Deserialize)]
struct CustomReleasesManifest {
    releases: Vec<GhRelease>,
}

#[derive(Debug, Deserialize)]
struct GhCommit {
    sha: String,
    html_url: String,
    commit: GhCommitDetail,
}

#[derive(Debug, Deserialize)]
struct GhCommitDetail {
    message: String,
    author: GhCommitAuthor,
}

#[derive(Debug, Deserialize)]
struct GhCommitAuthor {
    name: String,
    date: String,
}

#[derive(Debug, Deserialize)]
struct GhLatestRelease {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

pub fn managed_source_dir() -> PathBuf {
    launcher_data_dir().join("source").join("MiniVI")
}

fn to_asset_info(a: &GhAsset) -> Option<ReleaseAssetInfo> {
    let download_url = a.resolved_download_url()?;
    let sha256_hint = a.digest.as_deref().and_then(|d| {
        let trimmed = d.trim();
        let hex = trimmed.strip_prefix("sha256:").unwrap_or(trimmed);
        (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hex.to_ascii_lowercase())
    });
    Some(ReleaseAssetInfo {
        name: a.name.clone(),
        download_url,
        size_bytes: a.size,
        sha256_hint,
    })
}

/// Selects `MiniXS.exe` (v2.0.0+) or `MiniVI.exe` (older builds) and its matching `.sha256`
/// checksum asset from a GitHub Release's asset list (`victory.exe` only as a legacy fallback).
fn select_release_assets(
    assets: &[GhAsset],
) -> (Option<ReleaseAssetInfo>, Option<ReleaseAssetInfo>) {
    let exe = assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(MINIXS_EXE_NAME))
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(PRIMARY_EXE_NAME))
        })
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(LEGACY_EXE_NAME))
        })
        .and_then(to_asset_info);

    let preferred_sha = exe
        .as_ref()
        .map(|e| format!("{}.sha256", e.name));

    let sha256 = preferred_sha
        .as_deref()
        .and_then(|want| assets.iter().find(|a| a.name.eq_ignore_ascii_case(want)))
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(MINIXS_SHA256_ASSET))
        })
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(PRIMARY_SHA256_ASSET))
        })
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".sha256"))
        })
        .and_then(to_asset_info);

    (exe, sha256)
}

/// Parses a `.sha256` file (`<64-hex>  MiniVI.exe` or `<64-hex>`) and extracts the expected hex digest.
pub fn parse_sha256_checksum(checksum_text: &str, expected_filename: &str) -> Option<String> {
    let mut fallback: Option<String> = None;
    for raw in checksum_text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        if first.len() == 64 && first.chars().all(|c| c.is_ascii_hexdigit()) {
            let hash = first.to_ascii_lowercase();
            let rest = parts.next().unwrap_or_default().trim_start_matches('*');
            if rest.is_empty() || rest.eq_ignore_ascii_case(expected_filename) {
                return Some(hash);
            }
            if fallback.is_none() {
                fallback = Some(hash);
            }
        }
    }
    fallback
}

/// Parses a multi-entry `SHA256SUMS.txt` and extracts the checksum strictly matching `expected_filename`.
pub fn parse_sha256_for_exact_file(checksum_text: &str, expected_filename: &str) -> Option<String> {
    for raw in checksum_text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        if first.len() == 64 && first.chars().all(|c| c.is_ascii_hexdigit()) {
            let rest = parts.next().unwrap_or_default().trim_start_matches('*');
            if rest.eq_ignore_ascii_case(expected_filename) {
                return Some(first.to_ascii_lowercase());
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedReleaseVersion {
    core: Vec<u64>,
    prerelease: Option<String>,
}

impl ParsedReleaseVersion {
    /// Legacy MiniVI CalVer tags use a 4-digit year as the first segment (`v2026.12.04.10`,
    /// `v2026.12.06.08-test.8`).
    fn is_calver(&self) -> bool {
        self.core.first().copied().unwrap_or(0) >= 2000
    }

    /// Post-rebrand MiniXS SemVer `v2.0.0+` tags (`2 <= major < 2000`).
    fn is_semver_v2_plus(&self) -> bool {
        matches!(self.core.first().copied(), Some(2..=1999))
    }
}

fn parse_release_version(version: &str) -> Option<ParsedReleaseVersion> {
    let trimmed = version.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return None;
    }
    let without_build = trimmed.split('+').next()?;
    let (core_str, prerelease) = match without_build.split_once('-') {
        Some((c, pre)) => {
            let pre = pre.trim();
            (c.trim(), (!pre.is_empty()).then(|| pre.to_owned()))
        }
        None => (without_build.trim(), None),
    };
    let mut core = Vec::new();
    for seg in core_str.split('.') {
        if seg.is_empty() || !seg.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        core.push(seg.parse::<u64>().ok()?);
    }
    if core.len() < 2 {
        return None;
    }
    Some(ParsedReleaseVersion { core, prerelease })
}

fn compare_prerelease_labels(a: &str, b: &str) -> std::cmp::Ordering {
    let a_parts: Vec<&str> = a.split(['.', '-']).collect();
    let b_parts: Vec<&str> = b.split(['.', '-']).collect();
    let len = a_parts.len().max(b_parts.len());
    for i in 0..len {
        match (a_parts.get(i), b_parts.get(i)) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ap), Some(bp)) => {
                let ord = match (ap.parse::<u64>(), bp.parse::<u64>()) {
                    (Ok(an), Ok(bn)) => an.cmp(&bn),
                    _ => ap.to_ascii_lowercase().cmp(&bp.to_ascii_lowercase()),
                };
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
        }
    }
    std::cmp::Ordering::Equal
}

/// Compares two release version tags with explicit MiniVI CalVer -> MiniXS SemVer v2.0.0+
/// transition awareness: any SemVer `v2.0.0+` tag (`2 <= major < 2000`) ALWAYS compares newer
/// than legacy CalVer `v2026.*` tags (`major >= 2000`) so `2026 > 2` never masks `v2.0.0`.
pub fn compare_release_tags(a: &str, b: &str) -> std::cmp::Ordering {
    let a_norm = a.trim().trim_start_matches(['v', 'V']);
    let b_norm = b.trim().trim_start_matches(['v', 'V']);
    if a_norm.eq_ignore_ascii_case(b_norm) {
        return std::cmp::Ordering::Equal;
    }
    if let (Some(pa), Some(pb)) = (parse_release_version(a), parse_release_version(b)) {
        if pa.is_calver() && pb.is_semver_v2_plus() {
            return std::cmp::Ordering::Less;
        }
        if pa.is_semver_v2_plus() && pb.is_calver() {
            return std::cmp::Ordering::Greater;
        }
        let max_len = pa.core.len().max(pb.core.len());
        for i in 0..max_len {
            let av = pa.core.get(i).copied().unwrap_or(0);
            let bv = pb.core.get(i).copied().unwrap_or(0);
            if av != bv {
                return av.cmp(&bv);
            }
        }
        return match (&pa.prerelease, &pb.prerelease) {
            (None, None) => std::cmp::Ordering::Equal,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (Some(ap), Some(bp)) => compare_prerelease_labels(ap, bp),
        };
    }
    a_norm.cmp(b_norm)
}

/// Parses a `major.minor.patch` semver string (ignoring optional leading `v` or `-prerelease`).
pub fn parse_semver(version: &str) -> Option<(u64, u64, u64)> {
    let clean = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns true iff `latest` is strictly newer than `current` (handles Launcher SemVer,
/// legacy MiniVI CalVer `v2026.*`, and the CalVer -> MiniXS SemVer `v2.0.0+` transition).
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_release_version(current), parse_release_version(latest)) {
        (Some(_), Some(_)) => compare_release_tags(latest, current) == std::cmp::Ordering::Greater,
        _ => {
            let c = current.trim().trim_start_matches(['v', 'V']);
            let l = latest.trim().trim_start_matches(['v', 'V']);
            !l.is_empty() && l != c
        }
    }
}

/// Detects whether the launcher is running from a Windows NSIS installation (`uninstall.exe`
/// beside the executable) or as a standalone portable executable.
pub fn detect_launcher_install_mode(current_exe: &Path) -> &'static str {
    if current_exe
        .parent()
        .is_some_and(|dir| dir.join("uninstall.exe").is_file())
    {
        "installed"
    } else {
        "portable"
    }
}

/// Verifies `actual_sha256` against `expected_sha256` (case-insensitive).
pub fn verify_sha256(actual_sha256: &str, expected_sha256: &str) -> Result<()> {
    if !actual_sha256.eq_ignore_ascii_case(expected_sha256) {
        anyhow::bail!(
            "SHA-256 verification failed! Expected {expected_sha256}, got {actual_sha256}. Download was discarded."
        );
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedHttpEntry {
    body: String,
    etag: Option<String>,
    fetched_at_epoch_secs: u64,
}

enum CachedFetchError {
    Status(u16, String),
    Network(String),
}

impl std::fmt::Display for CachedFetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Status(code, msg) => write!(f, "HTTP {code} ({msg})"),
            Self::Network(msg) => write!(f, "{msg}"),
        }
    }
}

fn now_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn http_cache_file_path() -> PathBuf {
    launcher_data_dir().join("http-cache.json")
}

fn http_cache_store() -> &'static StdMutex<HashMap<String, CachedHttpEntry>> {
    static CACHE: OnceLock<StdMutex<HashMap<String, CachedHttpEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let initial = std::fs::read_to_string(http_cache_file_path())
            .ok()
            .and_then(|s| serde_json::from_str::<HashMap<String, CachedHttpEntry>>(&s).ok())
            .unwrap_or_default();
        StdMutex::new(initial)
    })
}

fn persist_http_cache(map: &HashMap<String, CachedHttpEntry>) {
    let path = http_cache_file_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(map) {
        let _ = std::fs::write(&path, json);
    }
}

fn get_cached_entry(url: &str) -> Option<CachedHttpEntry> {
    http_cache_store()
        .lock()
        .ok()
        .and_then(|m| m.get(url).cloned())
}

fn put_cached_entry(url: &str, body: String, etag: Option<String>) {
    if let Ok(mut map) = http_cache_store().lock() {
        map.insert(
            url.to_owned(),
            CachedHttpEntry {
                body,
                etag,
                fetched_at_epoch_secs: now_epoch_secs(),
            },
        );
        // Keep cache file bounded
        if map.len() > 24 {
            let mut oldest: Option<(String, u64)> = None;
            for (k, v) in map.iter() {
                if oldest
                    .as_ref()
                    .is_none_or(|(_, ts)| v.fetched_at_epoch_secs < *ts)
                {
                    oldest = Some((k.clone(), v.fetched_at_epoch_secs));
                }
            }
            if let Some((k, _)) = oldest {
                map.remove(&k);
            }
        }
        persist_http_cache(&map);
    }
}

fn touch_cached_entry(url: &str) {
    if let Ok(mut map) = http_cache_store().lock() {
        if let Some(entry) = map.get_mut(url) {
            entry.fetched_at_epoch_secs = now_epoch_secs();
            persist_http_cache(&map);
        }
    }
}

/// Fetches a URL using an in-memory + disk ETag & 5-minute TTL cache so repeated UI refreshes
/// and `304 Not Modified` responses do not burn GitHub's unauthenticated 60 req/hr quota.
/// When `force_revalidate` is `true` (e.g. user clicked Refresh / Check for Updates or app startup),
/// skips the 5-minute TTL and revalidates live via `If-None-Match` (still 0 quota on `304`).
async fn fetch_url_with_cache(
    client: &reqwest::Client,
    url: &str,
    accept: &str,
    force_revalidate: bool,
) -> std::result::Result<String, CachedFetchError> {
    let now = now_epoch_secs();
    let cached = get_cached_entry(url);
    if !force_revalidate {
        if let Some(ref entry) = cached {
            if now.saturating_sub(entry.fetched_at_epoch_secs) < GITHUB_CACHE_TTL_SECS {
                return Ok(entry.body.clone());
            }
        }
    }

    let mut req = client.get(url).header("Accept", accept);
    if let Some(ref etag) = cached.as_ref().and_then(|e| e.etag.clone()) {
        req = req.header("If-None-Match", etag);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| CachedFetchError::Network(e.to_string()))?;

    let status = resp.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        if let Some(entry) = cached {
            touch_cached_entry(url);
            return Ok(entry.body);
        }
    }

    if !status.is_success() {
        return Err(CachedFetchError::Status(
            status.as_u16(),
            status.to_string(),
        ));
    }

    let new_etag = resp
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .or_else(|| cached.and_then(|e| e.etag));

    let body = resp
        .text()
        .await
        .map_err(|e| CachedFetchError::Network(e.to_string()))?;

    put_cached_entry(url, body.clone(), new_etag);
    Ok(body)
}

fn unescape_xml_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&#x2F;", "/")
        .replace("&#x27;", "'")
}

fn strip_html_tags(input: &str) -> String {
    let with_newlines = input
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("</p>", "\n")
        .replace("</li>", "\n");
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let re = TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").expect("valid html tag regex"));
    let stripped = re.replace_all(&with_newlines, "");
    stripped
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn extract_xml_tag_content(block: &str, tag: &str) -> Option<String> {
    let open_prefix = format!("<{tag}");
    let start_idx = block.find(&open_prefix)?;
    let after_open = &block[start_idx + open_prefix.len()..];
    // Ensure we matched the exact tag name (followed by `>`, whitespace, or `/`)
    let next_ch = after_open.chars().next()?;
    if !matches!(next_ch, '>' | ' ' | '\t' | '\r' | '\n' | '/') {
        return None;
    }
    let gt_pos = after_open.find('>')?;
    if after_open[..gt_pos].trim_end().ends_with('/') {
        return Some(String::new());
    }
    let content_start = &after_open[gt_pos + 1..];
    let close_tag = format!("</{tag}>");
    let end_idx = content_start.find(&close_tag)?;
    Some(content_start[..end_idx].to_owned())
}

fn extract_xml_link_href(block: &str) -> Option<String> {
    static LINK_RE: OnceLock<Regex> = OnceLock::new();
    let re = LINK_RE.get_or_init(|| {
        Regex::new(r#"<link\b[^>]*\bhref\s*=\s*["']([^"']+)["']"#).expect("valid atom link regex")
    });
    re.captures(block)
        .and_then(|c| c.get(1))
        .map(|m| unescape_xml_entities(m.as_str().trim()))
}

/// Extracts a release tag from a GitHub release web URL such as
/// `https://github.com/Androtim/MiniVI/releases/tag/v2026.12.02`.
pub fn extract_tag_from_release_url(url: &str) -> Option<String> {
    let marker = "/releases/tag/";
    let idx = url.find(marker)?;
    let tail = &url[idx + marker.len()..];
    let tag = tail
        .split(['?', '#', '/'])
        .next()
        .map(str::trim)
        .unwrap_or_default();
    if tag.is_empty() {
        None
    } else {
        Some(tag.to_owned())
    }
}

/// Extracts any GitHub alert warning (`> [!WARNING]` / `> [!CAUTION]`) or `HOLD OFF`
/// recall notice from a release body into clean plain text for the launcher warning banner.
pub fn extract_release_warning(body: &str) -> Option<String> {
    let lines: Vec<&str> = body.trim_start_matches('\u{feff}').lines().collect();

    // 1) GitHub Markdown alert blockquote: `> [!WARNING]` or `> [!CAUTION]`
    for (idx, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim_start_matches('\u{feff}').trim();
        if let Some(after_gt) = trimmed.strip_prefix('>') {
            let marker = after_gt.trim().to_ascii_uppercase();
            if marker.starts_with("[!WARNING]") || marker.starts_with("[!CAUTION]") {
                let mut collected = Vec::new();
                // Capture any text placed on the same line after `[!WARNING]`
                let rest_same = after_gt
                    .trim()
                    .get("[!WARNING]".len()..)
                    .unwrap_or("")
                    .trim();
                if !rest_same.is_empty() {
                    collected.push(rest_same.to_owned());
                }
                for next in &lines[idx + 1..] {
                    let nt = next.trim();
                    let Some(quoted) = nt.strip_prefix('>') else {
                        break;
                    };
                    let cleaned = quoted.trim();
                    if !cleaned.is_empty() {
                        collected.push(cleaned.to_owned());
                    }
                }
                if !collected.is_empty() {
                    let text = collected.join(" ").replace("**", "");
                    let clipped: String = text.chars().take(500).collect();
                    return Some(clipped);
                }
            }
        }
    }

    // 2) Plain-text / Atom-stripped `HOLD OFF` notice paragraph
    for (idx, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.to_ascii_uppercase().contains("HOLD OFF") {
            let mut collected = vec![trimmed.trim_start_matches('>').trim().to_owned()];
            for next in &lines[idx + 1..] {
                let nt = next.trim().trim_start_matches('>').trim();
                if nt.is_empty() || nt.starts_with('#') || nt.starts_with("```") {
                    break;
                }
                collected.push(nt.to_owned());
                if collected.len() >= 4 {
                    break;
                }
            }
            let text = collected.join(" ").replace("**", "");
            let clipped: String = text.chars().take(500).collect();
            return Some(clipped);
        }
    }

    None
}

/// Selects the recommended default release: prefers the newest non-prerelease `v*` release
/// without a recall/warning banner, falling back to the newest non-prerelease, then first entry.
pub fn select_recommended_release(releases: &[MiniViReleaseInfo]) -> Option<&MiniViReleaseInfo> {
    releases
        .iter()
        .find(|r| !r.prerelease && r.warning.is_none())
        .or_else(|| releases.iter().find(|r| !r.prerelease))
        .or_else(|| releases.first())
}

/// Builds a deterministic `MiniViReleaseInfo` for a `v*` tag on `Androtim/MiniVI`
/// without calling `api.github.com` (zero rate limit).
pub fn build_minivi_release_from_tag(
    tag: &str,
    name: Option<String>,
    body: Option<String>,
    published_at: Option<String>,
    html_url: Option<String>,
) -> MiniViReleaseInfo {
    let clean_tag = tag.trim().to_owned();
    let download_dir = format!("{GITHUB_RELEASES_DOWNLOAD_BASE}/{clean_tag}");
    let body_text = body.unwrap_or_default();
    let warning = extract_release_warning(&body_text);
    let looks_prerelease = clean_tag.contains('-')
        || name
            .as_deref()
            .is_some_and(|n| {
                let l = n.to_ascii_lowercase();
                l.contains("pre-release") || l.contains("prerelease") || l.contains("hold off")
            })
        || warning
            .as_deref()
            .is_some_and(|w| w.to_ascii_uppercase().contains("HOLD OFF"));
    let (default_exe_name, default_sha_name) = if tag_prefers_minixs_exe(&clean_tag) {
        (MINIXS_EXE_NAME, MINIXS_SHA256_ASSET)
    } else {
        (PRIMARY_EXE_NAME, PRIMARY_SHA256_ASSET)
    };
    MiniViReleaseInfo {
        name: name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| clean_tag.clone()),
        tag_name: clean_tag.clone(),
        body: body_text,
        published_at: published_at.unwrap_or_default(),
        html_url: html_url
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("https://github.com/Androtim/MiniXS/releases/tag/{clean_tag}")),
        prerelease: looks_prerelease,
        warning,
        exe_asset: Some(ReleaseAssetInfo {
            name: default_exe_name.to_owned(),
            download_url: format!("{download_dir}/{default_exe_name}"),
            size_bytes: 0,
            sha256_hint: None,
        }),
        sha256_asset: Some(ReleaseAssetInfo {
            name: default_sha_name.to_owned(),
            download_url: format!("{download_dir}/{default_sha_name}"),
            size_bytes: 0,
            sha256_hint: None,
        }),
    }
}

/// Parses GitHub's zero-rate-limit `releases.atom` feed into `MiniViReleaseInfo` entries
/// with deterministic `MiniVI.exe` and `MiniVI.exe.sha256` download URLs.
pub fn parse_github_releases_atom(xml: &str) -> Vec<MiniViReleaseInfo> {
    let mut out = Vec::new();
    for part in xml.split("<entry>").skip(1) {
        let Some(end) = part.find("</entry>") else {
            continue;
        };
        let entry = &part[..end];
        let href = extract_xml_link_href(entry);
        let id_text = extract_xml_tag_content(entry, "id").map(|s| unescape_xml_entities(s.trim()));
        let title = extract_xml_tag_content(entry, "title")
            .map(|s| unescape_xml_entities(s.trim()))
            .filter(|s| !s.is_empty());

        let tag = href
            .as_deref()
            .and_then(extract_tag_from_release_url)
            .or_else(|| {
                id_text.as_deref().and_then(|id| {
                    id.rsplit('/')
                        .next()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
            })
            .or_else(|| title.clone());

        let Some(tag) = tag else {
            continue;
        };
        if !tag.starts_with('v') {
            continue;
        }

        let updated = extract_xml_tag_content(entry, "updated")
            .map(|s| unescape_xml_entities(s.trim()));
        let content_raw = extract_xml_tag_content(entry, "content")
            .map(|s| strip_html_tags(&unescape_xml_entities(&s)));

        out.push(build_minivi_release_from_tag(
            &tag,
            title,
            content_raw,
            updated,
            href,
        ));
        if out.len() >= 12 {
            break;
        }
    }
    out
}

/// Parses GitHub's zero-rate-limit `commits/main.atom` feed into `SourceCommitInfo` entries.
pub fn parse_github_commits_atom(xml: &str) -> Vec<SourceCommitInfo> {
    static COMMIT_SHA_RE: OnceLock<Regex> = OnceLock::new();
    let sha_re = COMMIT_SHA_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:/commit/|Commit/)([0-9a-f]{7,64})\b").expect("valid commit sha regex")
    });

    let mut out = Vec::new();
    for part in xml.split("<entry>").skip(1) {
        let Some(end) = part.find("</entry>") else {
            continue;
        };
        let entry = &part[..end];
        let href = extract_xml_link_href(entry).unwrap_or_default();
        let id_text = extract_xml_tag_content(entry, "id").unwrap_or_default();
        let sha = sha_re
            .captures(&href)
            .or_else(|| sha_re.captures(&id_text))
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_owned());
        let Some(sha) = sha else {
            continue;
        };
        let short_sha: String = sha.chars().take(7).collect();
        let title = extract_xml_tag_content(entry, "title")
            .map(|s| unescape_xml_entities(s.trim()))
            .unwrap_or_default();
        let first_line = title.lines().next().unwrap_or("").trim().to_owned();
        let author = extract_xml_tag_content(entry, "author")
            .and_then(|a| extract_xml_tag_content(&a, "name"))
            .map(|s| unescape_xml_entities(s.trim()))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Contributor".to_owned());
        let date = extract_xml_tag_content(entry, "updated")
            .map(|s| unescape_xml_entities(s.trim()))
            .unwrap_or_default();
        let html_url = if href.is_empty() {
            format!("https://github.com/Androtim/MiniXS/commit/{sha}")
        } else {
            href
        };

        out.push(SourceCommitInfo {
            sha,
            short_sha,
            message: first_line,
            author,
            date,
            html_url,
        });
        if out.len() >= 10 {
            break;
        }
    }
    out
}

/// Parses the newest `<entry>` from a GitHub `releases.atom` feed into `(tag, html_url, notes)`.
pub fn parse_latest_atom_release_entry(xml: &str) -> Option<(String, String, String)> {
    let entry_part = xml.split("<entry>").nth(1)?;
    let end = entry_part.find("</entry>")?;
    let entry = &entry_part[..end];
    let href = extract_xml_link_href(entry)?;
    let tag = extract_tag_from_release_url(&href)?;
    let notes = extract_xml_tag_content(entry, "content")
        .map(|s| strip_html_tags(&unescape_xml_entities(&s)))
        .unwrap_or_default();
    Some((tag, href, notes))
}

/// Builds a `LauncherUpdateInfo` from a release tag resolved via `/releases/latest` redirect
/// (zero GitHub API calls), keeping full SHA-256 verification via `SHA256SUMS.txt`.
pub fn build_launcher_update_from_tag(
    tag: &str,
    release_url: &str,
    install_mode: &str,
) -> LauncherUpdateInfo {
    let clean_tag = tag.trim();
    let latest_clean = clean_tag.trim_start_matches(['v', 'V']).to_owned();
    let update_available = is_newer_version(LAUNCHER_VERSION, &latest_clean);
    let dl_base = format!("{LAUNCHER_RELEASES_DOWNLOAD_BASE}/{clean_tag}");
    let (setup_asset, portable_asset, sums_asset) = platform_launcher_assets();
    LauncherUpdateInfo {
        current_version: LAUNCHER_VERSION.to_owned(),
        latest_version: latest_clean,
        update_available,
        release_url: release_url.to_owned(),
        notes: String::new(),
        install_mode: install_mode.to_owned(),
        setup_download_url: setup_asset.map(|a| format!("{dl_base}/{a}")),
        portable_download_url: Some(format!("{dl_base}/{portable_asset}")),
        checksums_url: Some(format!("{dl_base}/{sums_asset}")),
        asset_size_bytes: None,
        can_auto_update: platform_can_self_update(),
    }
}

/// Follows a GitHub `/releases/latest` web redirect (zero API quota) to discover the latest tag.
async fn resolve_latest_release_tag_via_web(
    latest_web_url: &str,
    force_revalidate: bool,
) -> Result<(String, String)> {
    let cache_key = format!("web-latest:{latest_web_url}");
    if !force_revalidate {
        if let Some(entry) = get_cached_entry(&cache_key) {
            if now_epoch_secs().saturating_sub(entry.fetched_at_epoch_secs) < GITHUB_CACHE_TTL_SECS
            {
                if let Some((tag, url)) = entry.body.split_once('\n') {
                    return Ok((tag.to_owned(), url.to_owned()));
                }
            }
        }
    }

    // Fast path: HEAD request with no redirects -> inspect `Location` header
    let no_redirect_client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(15))
        .build()?;

    if let Ok(resp) = no_redirect_client.head(latest_web_url).send().await {
        if let Some(loc) = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
        {
            let full_url = if loc.starts_with('/') {
                format!("https://github.com{loc}")
            } else {
                loc.to_owned()
            };
            if let Some(tag) = extract_tag_from_release_url(&full_url) {
                put_cached_entry(&cache_key, format!("{tag}\n{full_url}"), None);
                return Ok((tag, full_url));
            }
        }
    }

    // Fallback: standard GET following redirects -> read final URL
    let follow_client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(15))
        .build()?;
    let resp = follow_client
        .get(latest_web_url)
        .send()
        .await
        .with_context(|| format!("following {latest_web_url}"))?;
    let final_url = resp.url().to_string();
    let tag = extract_tag_from_release_url(&final_url)
        .with_context(|| format!("could not extract release tag from {final_url}"))?;
    put_cached_entry(&cache_key, format!("{tag}\n{final_url}"), None);
    Ok((tag, final_url))
}

/// Parses a release feed response from GitHub Releases API, Forgejo/Codeberg REST Releases API
/// (JSON array), or a custom `{ "releases": [...] }` `releases.json` manifest.
pub fn parse_releases_feed(body: &str) -> Result<Vec<MiniViReleaseInfo>> {
    if let Ok(list) = serde_json::from_str::<Vec<GhRelease>>(body) {
        return Ok(filter_v_releases(list));
    }
    if let Ok(manifest) = serde_json::from_str::<CustomReleasesManifest>(body) {
        return Ok(filter_v_releases(manifest.releases));
    }
    anyhow::bail!("Release feed JSON did not match GitHub/Forgejo array or custom releases.json schema")
}

/// Returns `true` for HTTP statuses (e.g. 403 rate-limit, 404 Not Found, 429 Too Many Requests,
/// 451 Unavailable For Legal Reasons, 5xx) that should trigger fallback to the next release source.
pub fn should_fallback_on_status(status_code: u16) -> bool {
    matches!(status_code, 403 | 404 | 410 | 429 | 451) || status_code >= 500
}

/// Fetches `v*` releases from `Androtim/MiniVI` using ETag+TTL caching, automatic multi-host
/// fallback (`custom_feed_url` / `FALLBACK_RELEASE_FEEDS`), and zero-rate-limit GitHub web
/// fallbacks (`releases.atom` and `/releases/latest` redirect) when `api.github.com` returns 403/429.
pub async fn fetch_minivi_releases(
    custom_feed_url: Option<&str>,
    force_revalidate: bool,
) -> Result<Vec<MiniViReleaseInfo>> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(20))
        .build()?;

    let mut feed_urls: Vec<String> = Vec::new();
    if let Some(custom) = custom_feed_url
        .map(str::trim)
        .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
    {
        feed_urls.push(custom.to_owned());
    }
    if !feed_urls.iter().any(|u| u == GITHUB_RELEASES_API) {
        feed_urls.push(GITHUB_RELEASES_API.to_owned());
    }
    for &fallback in FALLBACK_RELEASE_FEEDS {
        let f = fallback.trim();
        if !f.is_empty() && !feed_urls.iter().any(|u| u == f) {
            feed_urls.push(f.to_owned());
        }
    }

    let mut errors: Vec<String> = Vec::new();
    for url in &feed_urls {
        let accept = if url.contains("api.github.com") {
            "application/vnd.github+json"
        } else {
            "application/json"
        };

        match fetch_url_with_cache(&client, url, accept, force_revalidate).await {
            Ok(body) => match parse_releases_feed(&body) {
                Ok(releases) => return Ok(releases),
                Err(e) => errors.push(format!("{url}: {e}")),
            },
            Err(CachedFetchError::Status(code, msg)) => {
                errors.push(format!("{url}: HTTP {msg}"));
                if !should_fallback_on_status(code) {
                    break;
                }
            }
            Err(CachedFetchError::Network(msg)) => {
                errors.push(format!("{url}: {msg}"));
            }
        }
    }

    // Zero-rate-limit GitHub web fallback #1: Atom XML feed (`releases.atom`)
    match fetch_url_with_cache(
        &client,
        GITHUB_RELEASES_ATOM,
        "application/atom+xml, application/xml",
        force_revalidate,
    )
    .await
    {
        Ok(xml) => {
            let releases = parse_github_releases_atom(&xml);
            if !releases.is_empty() {
                return Ok(releases);
            }
            errors.push("releases.atom contained no v* tags".to_owned());
        }
        Err(e) => errors.push(format!("{GITHUB_RELEASES_ATOM}: {e}")),
    }

    // Zero-rate-limit GitHub web fallback #2: `/releases/latest` HTTP redirect
    match resolve_latest_release_tag_via_web(GITHUB_RELEASES_LATEST_WEB, force_revalidate).await {
        Ok((tag, html_url)) if tag.starts_with('v') => {
            return Ok(vec![build_minivi_release_from_tag(
                &tag,
                None,
                None,
                None,
                Some(html_url),
            )]);
        }
        Ok((tag, _)) => errors.push(format!("latest web tag '{tag}' does not start with v")),
        Err(e) => errors.push(format!("{GITHUB_RELEASES_LATEST_WEB}: {e}")),
    }

    // Last-resort stale cache if completely offline
    if let Some(stale) = get_cached_entry(GITHUB_RELEASES_API) {
        if let Ok(releases) = parse_releases_feed(&stale.body) {
            return Ok(releases);
        }
    }

    anyhow::bail!(
        "Could not fetch releases from any feed ({})",
        errors.join("; ")
    )
}

fn filter_v_releases(gh_releases: Vec<GhRelease>) -> Vec<MiniViReleaseInfo> {
    let mut items: Vec<MiniViReleaseInfo> = gh_releases
        .into_iter()
        .filter(|r| !r.draft && r.tag_name.starts_with('v'))
        .map(|r| {
            let (exe_asset, sha256_asset) = select_release_assets(&r.assets);
            let body = r.body.unwrap_or_default();
            let warning = extract_release_warning(&body);
            MiniViReleaseInfo {
                name: r
                    .name
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| r.tag_name.clone()),
                tag_name: r.tag_name,
                body,
                published_at: r.published_at.unwrap_or_default(),
                html_url: r.html_url,
                prerelease: r.prerelease,
                warning,
                exe_asset,
                sha256_asset,
            }
        })
        .collect();
    // Sort newest-first by published_at (then version order via `compare_release_tags` so
    // SemVer `v2.0.0+` always sorts above legacy CalVer `v2026.*` even on tied/empty dates).
    items.sort_by(|a, b| {
        b.published_at
            .cmp(&a.published_at)
            .then_with(|| compare_release_tags(&b.tag_name, &a.tag_name))
    });
    items.truncate(15);
    items
}

fn sanitize_tag_for_folder(tag: &str) -> String {
    tag.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Downloads `MiniXS.exe` (or legacy `MiniVI.exe`) from a `v*` GitHub Release and verifies it
/// against its matching `.sha256` checksum asset before activating it.
pub async fn install_minivi_release(
    app: &AppHandle,
    release: &MiniViReleaseInfo,
) -> Result<InstalledBuild> {
    let builds_root = launcher_data_dir().join("builds");
    install_minivi_release_into(release, &builds_root, |stage, percent, message| {
        let _ = app.emit(
            "source-build-progress",
            SourceBuildProgress {
                stage: stage.to_owned(),
                percent,
                message,
            },
        );
    })
    .await
}

async fn install_minivi_release_into<F>(
    release: &MiniViReleaseInfo,
    builds_root: &Path,
    mut emit: F,
) -> Result<InstalledBuild>
where
    F: FnMut(&str, f64, String),
{
    let exe_asset = release
        .exe_asset
        .as_ref()
        .context("This release does not contain a MiniXS.exe or MiniVI.exe asset")?;

    let tag_folder = sanitize_tag_for_folder(&release.tag_name);
    let dest_dir = builds_root.join(&tag_folder);
    std::fs::create_dir_all(&dest_dir)?;

    let final_exe_name = if exe_asset.name.eq_ignore_ascii_case(MINIXS_EXE_NAME) {
        MINIXS_EXE_NAME
    } else if exe_asset.name.eq_ignore_ascii_case(PRIMARY_EXE_NAME) {
        PRIMARY_EXE_NAME
    } else {
        exe_asset.name.as_str()
    };
    let final_path = dest_dir.join(final_exe_name);
    let part_path = dest_dir.join(format!("{final_exe_name}.part"));

    emit(
        "downloading",
        5.0,
        format!("Downloading {} ({})...", exe_asset.name, release.tag_name),
    );

    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(300))
        .build()?;

    let resp = client
        .get(&exe_asset.download_url)
        .send()
        .await
        .with_context(|| format!("starting {} download", exe_asset.name))?;
    if !resp.status().is_success() {
        anyhow::bail!("Download failed with HTTP {}", resp.status());
    }

    let total = resp.content_length().unwrap_or(exe_asset.size_bytes).max(1);
    let mut file = std::fs::File::create(&part_path)?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.with_context(|| format!("reading {} download stream", exe_asset.name))?;
        file.write_all(&bytes)?;
        hasher.update(&bytes);
        downloaded += bytes.len() as u64;
        let pct = (downloaded as f64 / total as f64 * 80.0).min(80.0);
        emit(
            "downloading",
            pct,
            format!(
                "Downloading {} ({:.1} / {:.1} MB)",
                exe_asset.name,
                downloaded as f64 / (1024.0 * 1024.0),
                total as f64 / (1024.0 * 1024.0)
            ),
        );
    }
    drop(file);

    let actual_sha: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();

    let sha_display_name = release
        .sha256_asset
        .as_ref()
        .map(|a| a.name.as_str())
        .unwrap_or("SHA-256 checksum");
    emit(
        "verifying",
        88.0,
        format!("Verifying checksum against {sha_display_name}..."),
    );

    let mut expected_sha = None;
    if let Some(sha_asset) = &release.sha256_asset {
        let sha_resp = client
            .get(&sha_asset.download_url)
            .send()
            .await
            .with_context(|| format!("downloading {}", sha_asset.name))?;
        if !sha_resp.status().is_success() {
            let _ = std::fs::remove_file(&part_path);
            anyhow::bail!(
                "Failed to download {} (HTTP {})",
                sha_asset.name,
                sha_resp.status()
            );
        }
        let sha_text = sha_resp
            .text()
            .await
            .with_context(|| format!("reading {}", sha_asset.name))?;
        expected_sha = parse_sha256_checksum(&sha_text, &exe_asset.name);
        if expected_sha.is_none() {
            let _ = std::fs::remove_file(&part_path);
            anyhow::bail!("Could not parse a valid SHA-256 digest from {}", sha_asset.name);
        }
    } else if let Some(hint) = &exe_asset.sha256_hint {
        expected_sha = Some(hint.clone());
    }

    if let Some(expected) = expected_sha {
        if let Err(err) = verify_sha256(&actual_sha, &expected) {
            let _ = std::fs::remove_file(&part_path);
            emit("error", 0.0, format!("{err:#}"));
            return Err(err);
        }
    }

    if final_path.exists() {
        let _ = std::fs::remove_file(&final_path);
    }
    std::fs::rename(&part_path, &final_path)
        .with_context(|| format!("finalizing {}", final_path.display()))?;

    emit(
        "complete",
        100.0,
        format!(
            "Installed {} ({}) — SHA-256 verified.",
            final_exe_name, release.tag_name
        ),
    );

    let brand_label = if final_exe_name.eq_ignore_ascii_case(MINIXS_EXE_NAME) {
        "MiniXS"
    } else {
        "MiniVI"
    };

    Ok(InstalledBuild {
        id: format!("gh-{tag_folder}"),
        name: format!("{brand_label} {}", release.tag_name),
        version: release.tag_name.clone(),
        exe_path: final_path.to_string_lossy().into_owned(),
        source: "github".to_owned(),
        sha256: actual_sha,
        installed_at: chrono::Utc::now().to_rfc3339(),
    })
}

/// Inspects `apps/*/Cargo.toml` in a MiniVI source tree to detect the CLI package & binary target,
/// defaulting to `MiniVI` (`MiniVI.exe`) with `victory` fallback for older source trees.
pub fn detect_workspace_binary_target(src_dir: &Path) -> (String, String) {
    let apps_dir = src_dir.join("apps");
    let preferred_dirs = [
        apps_dir.join("minixs"),
        apps_dir.join("MiniXS"),
        apps_dir.join("minivi"),
        apps_dir.join("MiniVI"),
        apps_dir.join("victory"),
    ];

    let mut manifest_paths: Vec<PathBuf> = preferred_dirs
        .into_iter()
        .map(|d| d.join("Cargo.toml"))
        .filter(|p| p.is_file())
        .collect();

    if manifest_paths.is_empty() {
        if let Ok(entries) = std::fs::read_dir(&apps_dir) {
            for e in entries.flatten() {
                let p = e.path().join("Cargo.toml");
                if p.is_file() {
                    manifest_paths.push(p);
                }
            }
        }
    }

    for manifest in manifest_paths {
        if let Ok(text) = std::fs::read_to_string(&manifest) {
            let (pkg, bin) = parse_cargo_pkg_and_bin(&text);
            if let Some(pkg_name) = pkg {
                let bin_name = bin.unwrap_or_else(|| pkg_name.clone());
                return (pkg_name, bin_name);
            }
        }
    }

    ("victory".to_owned(), "MiniVI".to_owned())
}

fn parse_cargo_pkg_and_bin(cargo_toml: &str) -> (Option<String>, Option<String>) {
    let mut section = "";
    let mut pkg_name = None;
    let mut bin_name = None;

    for raw_line in cargo_toml.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line;
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == "name" {
                let val = v.trim().trim_matches('"').trim_matches('\'').to_owned();
                if section == "[package]" && pkg_name.is_none() {
                    pkg_name = Some(val);
                } else if section == "[[bin]]" && bin_name.is_none() {
                    bin_name = Some(val);
                }
            }
        }
    }
    (pkg_name, bin_name)
}

/// Locates the freshly built runtime executable inside `target/<profile>/`, preferring
/// `MiniXS.exe`, then `MiniVI.exe`, then `<expected_bin>.exe`, and `victory.exe` as a legacy fallback.
pub fn find_built_runtime_exe(target_profile_dir: &Path, expected_bin: &str) -> Option<PathBuf> {
    let preferred = [
        MINIXS_EXE_NAME.to_owned(),
        PRIMARY_EXE_NAME.to_owned(),
        format!("{expected_bin}.exe"),
        LEGACY_EXE_NAME.to_owned(),
    ];
    let entries: Vec<PathBuf> = std::fs::read_dir(target_profile_dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    for want in preferred {
        if let Some(found) = entries.iter().find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(&want))
        }) {
            return Some(found.clone());
        }
    }
    None
}

/// Queries the latest source commits on `Androtim/MiniVI`.
pub async fn fetch_recent_commits(force_revalidate: bool) -> Result<Vec<SourceCommitInfo>> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(20))
        .build()?;

    let mut errors: Vec<String> = Vec::new();
    match fetch_url_with_cache(
        &client,
        GITHUB_COMMITS_API,
        "application/vnd.github+json",
        force_revalidate,
    )
    .await
    {
        Ok(body) => match serde_json::from_str::<Vec<GhCommit>>(&body) {
            Ok(commits) => {
                return Ok(commits
                    .into_iter()
                    .map(|c| {
                        let short_sha = c.sha.chars().take(7).collect::<String>();
                        let first_line = c
                            .commit
                            .message
                            .lines()
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_owned();
                        SourceCommitInfo {
                            sha: c.sha,
                            short_sha,
                            message: first_line,
                            author: c.commit.author.name,
                            date: c.commit.author.date,
                            html_url: c.html_url,
                        }
                    })
                    .collect());
            }
            Err(e) => errors.push(format!("parsing GitHub commits JSON: {e}")),
        },
        Err(e) => errors.push(format!("GitHub Commits API: {e}")),
    }

    // Zero-rate-limit fallback: `commits/main.atom`
    match fetch_url_with_cache(
        &client,
        GITHUB_COMMITS_ATOM,
        "application/atom+xml, application/xml",
        force_revalidate,
    )
    .await
    {
        Ok(xml) => {
            let commits = parse_github_commits_atom(&xml);
            if !commits.is_empty() {
                return Ok(commits);
            }
            errors.push("commits/main.atom contained no commits".to_owned());
        }
        Err(e) => errors.push(format!("{GITHUB_COMMITS_ATOM}: {e}")),
    }

    if let Some(stale) = get_cached_entry(GITHUB_COMMITS_API) {
        if let Ok(commits) = serde_json::from_str::<Vec<GhCommit>>(&stale.body) {
            return Ok(commits
                .into_iter()
                .map(|c| {
                    let short_sha = c.sha.chars().take(7).collect::<String>();
                    let first_line = c
                        .commit
                        .message
                        .lines()
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_owned();
                    SourceCommitInfo {
                        sha: c.sha,
                        short_sha,
                        message: first_line,
                        author: c.commit.author.name,
                        date: c.commit.author.date,
                        html_url: c.html_url,
                    }
                })
                .collect());
        }
    }

    anyhow::bail!("Could not fetch recent commits ({})", errors.join("; "))
}

/// Checks `Androtim/MiniVI-Launcher` GitHub Releases for a newer version of the Launcher app itself,
/// using ETag+TTL caching and falling back to `/releases/latest` redirect when `api.github.com` is rate-limited.
pub async fn check_launcher_update(
    force_revalidate: bool,
) -> Result<Option<LauncherUpdateInfo>> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(12))
        .build()?;

    let current_exe = std::env::current_exe().unwrap_or_default();
    let install_mode = detect_launcher_install_mode(&current_exe).to_owned();

    if let Ok(body) = fetch_url_with_cache(
        &client,
        LAUNCHER_LATEST_RELEASE_API,
        "application/vnd.github+json",
        force_revalidate,
    )
    .await
    {
        if let Ok(rel) = serde_json::from_str::<GhLatestRelease>(&body) {
            let latest_clean = rel.tag_name.trim_start_matches(['v', 'V']).to_owned();
            let update_available = is_newer_version(LAUNCHER_VERSION, &latest_clean);

            let (setup_name, portable_name, sums_name) = platform_launcher_assets();
            let setup_asset = setup_name.and_then(|n| {
                rel.assets.iter().find(|a| a.name.eq_ignore_ascii_case(n))
            });
            let portable_asset = rel
                .assets
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(portable_name));
            let checksums_asset = rel
                .assets
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(sums_name));

            let chosen_asset = if install_mode == "installed" {
                setup_asset.or(portable_asset)
            } else {
                portable_asset.or(setup_asset)
            };

            return Ok(Some(LauncherUpdateInfo {
                current_version: LAUNCHER_VERSION.to_owned(),
                latest_version: latest_clean,
                update_available,
                release_url: rel.html_url,
                notes: rel.body.unwrap_or_default(),
                install_mode,
                setup_download_url: setup_asset.and_then(GhAsset::resolved_download_url),
                portable_download_url: portable_asset.and_then(GhAsset::resolved_download_url),
                checksums_url: checksums_asset.and_then(GhAsset::resolved_download_url),
                asset_size_bytes: chosen_asset.map(|a| a.size),
                can_auto_update: platform_can_self_update()
                    && chosen_asset
                        .and_then(GhAsset::resolved_download_url)
                        .is_some(),
            }));
        }
    }

    // Zero-rate-limit fallback 1: parse `Androtim/MiniVI-Launcher/releases.atom` (includes release notes!)
    if let Ok(atom_xml) = fetch_url_with_cache(
        &client,
        LAUNCHER_RELEASES_ATOM,
        "application/atom+xml, application/xml, text/xml",
        force_revalidate,
    )
    .await
    {
        if let Some((tag, release_url, notes)) = parse_latest_atom_release_entry(&atom_xml) {
            let mut info = build_launcher_update_from_tag(&tag, &release_url, &install_mode);
            info.notes = notes;
            return Ok(Some(info));
        }
    }

    // Zero-rate-limit fallback 2: follow `https://github.com/Androtim/MiniVI-Launcher/releases/latest`
    if let Ok((tag, release_url)) =
        resolve_latest_release_tag_via_web(LAUNCHER_RELEASES_LATEST_WEB, force_revalidate).await
    {
        return Ok(Some(build_launcher_update_from_tag(
            &tag,
            &release_url,
            &install_mode,
        )));
    }

    Ok(None)
}

/// Parses a remote `advisories.json` payload safely (all fields optional).
pub fn parse_advisories_json(body: &str) -> Result<LauncherAdvisories> {
    serde_json::from_str::<LauncherAdvisories>(body).context("parsing advisories.json")
}

/// Fetches remote live advisories from `raw.githubusercontent.com` (zero GitHub API rate limit,
/// ETag-cached) so broken/recalled builds can be flagged immediately without a launcher update.
/// Never fails hard if offline — returns empty advisories on network error.
pub async fn fetch_remote_advisories(force_revalidate: bool) -> LauncherAdvisories {
    let Ok(client) = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(10))
        .build()
    else {
        return LauncherAdvisories::default();
    };

    if let Ok(body) = fetch_url_with_cache(
        &client,
        ADVISORIES_RAW_URL,
        "application/json",
        force_revalidate,
    )
    .await
    {
        if let Ok(parsed) = parse_advisories_json(&body) {
            return parsed;
        }
    }

    if let Some(stale) = get_cached_entry(ADVISORIES_RAW_URL) {
        if let Ok(parsed) = parse_advisories_json(&stale.body) {
            return parsed;
        }
    }

    LauncherAdvisories::default()
}

fn normalize_win_path_key(path: &Path) -> String {
    path.to_string_lossy()
        .trim()
        .trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_ascii_lowercase()
}

/// If `current_exe` is running from the legacy `%LOCALAPPDATA%\MiniVI Launcher` directory while
/// the migrated `%LOCALAPPDATA%\MiniXS Launcher\<exe>` installation exists, returns the new
/// executable path so the legacy binary can trampoline seamlessly into the migrated install.
pub fn resolve_legacy_migration_target(
    current_exe: &Path,
    local_app_data: &Path,
) -> Option<PathBuf> {
    let parent = current_exe.parent()?;
    let legacy_dir = local_app_data.join(LEGACY_INSTALL_DIR_NAME);
    if normalize_win_path_key(parent) != normalize_win_path_key(&legacy_dir) {
        return None;
    }
    let exe_name = current_exe.file_name()?;
    let target = local_app_data.join(CURRENT_INSTALL_DIR_NAME).join(exe_name);
    if target.is_file() && normalize_win_path_key(&target) != normalize_win_path_key(current_exe) {
        Some(target)
    } else {
        None
    }
}

/// When running from `%LOCALAPPDATA%\MiniXS Launcher`, returns `%LOCALAPPDATA%\MiniVI Launcher\uninstall.exe`
/// if a legacy installation is still present so it can be silently removed in the background.
pub fn resolve_legacy_uninstaller_for_cleanup(
    current_exe: &Path,
    local_app_data: &Path,
) -> Option<PathBuf> {
    let parent = current_exe.parent()?;
    let current_dir = local_app_data.join(CURRENT_INSTALL_DIR_NAME);
    if normalize_win_path_key(parent) != normalize_win_path_key(&current_dir) {
        return None;
    }
    let legacy_uninst = local_app_data
        .join(LEGACY_INSTALL_DIR_NAME)
        .join("uninstall.exe");
    legacy_uninst.is_file().then_some(legacy_uninst)
}

/// One-shot startup trampoline for legacy `%LOCALAPPDATA%\MiniVI Launcher` self-updaters:
/// when the v0.2.0+ NSIS post-install hook copies the new binary over the old folder's `.exe`,
/// the old updater's relaunch starts here, immediately hands off to `%LOCALAPPDATA%\MiniXS Launcher`,
/// and returns `true` so this legacy process exits immediately (releasing its file lock for cleanup).
#[cfg(windows)]
pub fn try_trampoline_from_legacy_install() -> bool {
    let Ok(current_exe) = std::env::current_exe() else {
        return false;
    };
    let Some(local_app_data) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return false;
    };
    let Some(target) = resolve_legacy_migration_target(&current_exe, &local_app_data) else {
        return false;
    };
    let mut args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let has_cleanup_flag = args
        .iter()
        .any(|a| a.to_string_lossy().eq_ignore_ascii_case(LEGACY_CLEANUP_ARG));
    if !has_cleanup_flag {
        args.push(std::ffi::OsString::from(LEGACY_CLEANUP_ARG));
    }
    std::process::Command::new(&target)
        .args(&args)
        .spawn()
        .is_ok()
}

#[cfg(not(windows))]
pub fn try_trampoline_from_legacy_install() -> bool {
    false
}

/// Silently removes a leftover `%LOCALAPPDATA%\MiniVI Launcher` installation (folder, Start Menu
/// shortcut, and duplicate Installed Apps entry) once the migrated `%LOCALAPPDATA%\MiniXS Launcher`
/// binary is running. Never touches `%LOCALAPPDATA%\minivi-launcher`, `victory`, or `larp` data.
#[cfg(windows)]
pub fn spawn_legacy_install_cleanup_if_present() {
    use std::os::windows::process::CommandExt;

    let Ok(current_exe) = std::env::current_exe() else {
        return;
    };
    let Some(local_app_data) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return;
    };
    let Some(legacy_uninst) =
        resolve_legacy_uninstaller_for_cleanup(&current_exe, &local_app_data)
    else {
        return;
    };
    std::thread::spawn(move || {
        // Wait briefly so any trampoline process in the legacy folder has fully exited and released
        // its executable handle before NSIS uninstall.exe deletes the folder.
        std::thread::sleep(std::time::Duration::from_millis(2000));
        if legacy_uninst.is_file() {
            let _ = std::process::Command::new(&legacy_uninst)
                .arg("/S")
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
    });
}

#[cfg(not(windows))]
pub fn spawn_legacy_install_cleanup_if_present() {}

/// Generates a self-cleaning Windows `.cmd` helper that waits until no `minivi-launcher.exe`
/// process remains, runs the verified NSIS installer (`start "" /WAIT "<setup>" /S`) or portable
/// swap, logs every step to `updates/update.log`, and relaunches the updated app.
pub fn build_apply_update_script(
    pid: u32,
    install_mode: &str,
    downloaded_file: &Path,
    current_exe: &Path,
    log_file: &Path,
) -> String {
    let dl = downloaded_file.to_string_lossy().replace('%', "%%");
    let exe = current_exe.to_string_lossy().replace('%', "%%");
    let log = log_file.to_string_lossy().replace('%', "%%");
    let exe_name = current_exe
        .file_name()
        .map(|s| s.to_string_lossy().replace('%', "%%"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "minivi-launcher.exe".to_owned());

    let mut s = String::new();
    s.push_str("@echo off\r\n");
    s.push_str("setlocal\r\n");
    s.push_str(&format!("set \"LOG={log}\"\r\n"));
    s.push_str(&format!(
        "echo [%DATE% %TIME%] Starting update (mode={install_mode}, pid={pid}, exe={exe_name}) >> \"%LOG%\"\r\n"
    ));
    s.push_str("set \"RETRIES=0\"\r\n");
    s.push_str(":wait_exit\r\n");
    // Use fully-qualified System32 tools (`tasklist.exe`, `findstr.exe`, `ping.exe`, `taskkill.exe`)
    // so MSYS2/Git Bash `find.exe` on PATH can never shadow Windows `find` or hang on stdin.
    s.push_str(&format!(
        "\"%SystemRoot%\\System32\\tasklist.exe\" /FI \"IMAGENAME eq {exe_name}\" 2>nul | \"%SystemRoot%\\System32\\findstr.exe\" /I /C:\"{exe_name}\" >nul\r\n"
    ));
    s.push_str("if errorlevel 1 goto :exited\r\n");
    s.push_str("set /a RETRIES+=1\r\n");
    s.push_str("if %RETRIES% GEQ 15 goto :force_close\r\n");
    s.push_str("\"%SystemRoot%\\System32\\ping.exe\" -n 2 127.0.0.1 >nul\r\n");
    s.push_str("goto :wait_exit\r\n");
    s.push_str(":force_close\r\n");
    s.push_str(&format!(
        "echo [%DATE% %TIME%] {exe_name} still alive after wait; terminating lingering process >> \"%LOG%\"\r\n"
    ));
    s.push_str(&format!(
        "\"%SystemRoot%\\System32\\taskkill.exe\" /F /IM \"{exe_name}\" >> \"%LOG%\" 2>&1\r\n"
    ));
    s.push_str("\"%SystemRoot%\\System32\\ping.exe\" -n 2 127.0.0.1 >nul\r\n");
    s.push_str(":exited\r\n");
    s.push_str("echo [%DATE% %TIME%] Launcher exited cleanly; applying update >> \"%LOG%\"\r\n");

    if install_mode == "installed" {
        let is_legacy_install_dir = current_exe
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(LEGACY_INSTALL_DIR_NAME));

        s.push_str(&format!(
            "echo [%DATE% %TIME%] Running NSIS silent installer: {dl} /S >> \"%LOG%\"\r\n"
        ));
        s.push_str(&format!("start \"\" /WAIT \"{dl}\" /S\r\n"));
        s.push_str("echo [%DATE% %TIME%] NSIS installer exited with code %ERRORLEVEL% >> \"%LOG%\"\r\n");
        s.push_str("\"%SystemRoot%\\System32\\ping.exe\" -n 2 127.0.0.1 >nul\r\n");
        if is_legacy_install_dir {
            s.push_str(&format!(
                "if exist \"%LOCALAPPDATA%\\{CURRENT_INSTALL_DIR_NAME}\\{exe_name}\" (\r\n"
            ));
            s.push_str(&format!(
                "  echo [%DATE% %TIME%] Migrated install detected; relaunching \"%LOCALAPPDATA%\\{CURRENT_INSTALL_DIR_NAME}\\{exe_name}\" --updated {LEGACY_CLEANUP_ARG} >> \"%LOG%\"\r\n"
            ));
            s.push_str(&format!(
                "  start \"\" \"%LOCALAPPDATA%\\{CURRENT_INSTALL_DIR_NAME}\\{exe_name}\" --updated {LEGACY_CLEANUP_ARG}\r\n"
            ));
            s.push_str(") else (\r\n");
            s.push_str(&format!(
                "  echo [%DATE% %TIME%] Relaunching {exe} --updated >> \"%LOG%\"\r\n"
            ));
            s.push_str(&format!("  start \"\" \"{exe}\" --updated\r\n"));
            s.push_str(")\r\n");
        } else {
            s.push_str(&format!(
                "echo [%DATE% %TIME%] Relaunching {exe} --updated >> \"%LOG%\"\r\n"
            ));
            s.push_str(&format!("start \"\" \"{exe}\" --updated\r\n"));
        }
    } else {
        s.push_str("set \"CP_TRIES=0\"\r\n");
        s.push_str(":copy_loop\r\n");
        s.push_str(&format!("copy /Y \"{dl}\" \"{exe}\" >> \"%LOG%\" 2>&1\r\n"));
        s.push_str("if not errorlevel 1 goto :launch\r\n");
        s.push_str("set /a CP_TRIES+=1\r\n");
        s.push_str("if %CP_TRIES% GEQ 12 goto :copy_failed\r\n");
        s.push_str("\"%SystemRoot%\\System32\\ping.exe\" -n 2 127.0.0.1 >nul\r\n");
        s.push_str("goto :copy_loop\r\n");
        s.push_str(":copy_failed\r\n");
        s.push_str("echo [%DATE% %TIME%] ERROR: Failed to replace portable executable after retries >> \"%LOG%\"\r\n");
        s.push_str(":launch\r\n");
        s.push_str(&format!(
            "echo [%DATE% %TIME%] Relaunching {exe} --updated >> \"%LOG%\"\r\n"
        ));
        s.push_str(&format!("start \"\" \"{exe}\" --updated\r\n"));
    }

    s.push_str(&format!("del /F /Q \"{dl}\" >nul 2>&1\r\n"));
    s.push_str("echo [%DATE% %TIME%] Update helper complete >> \"%LOG%\"\r\n");
    s.push_str("del /F /Q \"%~f0\" >nul 2>&1\r\n");
    s
}

#[cfg(windows)]
fn allow_any_foreground_window() {
    const ASFW_ANY: u32 = 0xFFFF_FFFF;
    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(dw_process_id: u32) -> i32;
    }
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

#[cfg(not(windows))]
fn allow_any_foreground_window() {}

pub fn is_self_update_in_progress() -> bool {
    SELF_UPDATE_IN_PROGRESS.load(Ordering::SeqCst)
}

struct UpdateInProgressGuard;
impl Drop for UpdateInProgressGuard {
    fn drop(&mut self) {
        SELF_UPDATE_IN_PROGRESS.store(false, Ordering::SeqCst);
    }
}

/// Downloads the latest MiniVI Launcher release asset, verifies its SHA-256 against `SHA256SUMS.txt`,
/// spawns the hidden updater helper (`CREATE_NO_WINDOW` only), and exits so the updated version relaunches.
/// Refuses to update/restart while a managed MiniVI or preload session is active.
pub async fn install_launcher_update(
    app: &AppHandle,
    runner: &SharedRunner,
    update: &LauncherUpdateInfo,
) -> Result<()> {
    #[cfg(not(windows))]
    {
        install_launcher_update_appimage(app, runner, update).await
    }

    #[cfg(windows)]
    {
    {
        let runner_guard = runner.lock().await;
        check_self_update_allowed(&runner_guard)?;
    }

    if SELF_UPDATE_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        anyhow::bail!("An update is already in progress.");
    }
    let guard = UpdateInProgressGuard;

    let emit = |stage: &str, percent: f64, message: String| {
        let _ = app.emit(
            "launcher-update-progress",
            LauncherUpdateProgress {
                stage: stage.to_owned(),
                percent,
                message,
            },
        );
    };

    let current_exe = std::env::current_exe().context("locating current launcher executable")?;
    let detected_mode = detect_launcher_install_mode(&current_exe);

    let (asset_name, download_url, effective_mode) =
        if detected_mode == "installed" && update.setup_download_url.is_some() {
            (
                LAUNCHER_SETUP_ASSET,
                update.setup_download_url.as_deref().unwrap(),
                "installed",
            )
        } else if let Some(url) = update.portable_download_url.as_deref() {
            (LAUNCHER_PORTABLE_ASSET, url, "portable")
        } else if let Some(url) = update.setup_download_url.as_deref() {
            (LAUNCHER_SETUP_ASSET, url, "installed")
        } else {
            anyhow::bail!("No downloadable Windows asset was found on this release.");
        };

    let updates_root = launcher_data_dir().join("updates");
    let updates_dir = updates_root.join(sanitize_tag_for_folder(&format!("v{}", update.latest_version)));
    std::fs::create_dir_all(&updates_dir)
        .with_context(|| format!("creating {}", updates_dir.display()))?;

    let final_path = updates_dir.join(asset_name);
    let part_path = updates_dir.join(format!("{asset_name}.part"));
    let update_log_path = updates_root.join("update.log");

    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(300))
        .build()?;

    emit(
        "downloading",
        4.0,
        format!("Downloading MiniVI Launcher v{}...", update.latest_version),
    );

    let resp = client
        .get(download_url)
        .send()
        .await
        .with_context(|| format!("downloading {asset_name}"))?;
    if !resp.status().is_success() {
        anyhow::bail!("Download failed with HTTP {}", resp.status());
    }

    let total_bytes = resp
        .content_length()
        .or(update.asset_size_bytes)
        .unwrap_or(0);
    let mut downloaded: u64 = 0;
    let mut hasher = Sha256::new();
    let mut file = std::fs::File::create(&part_path)
        .with_context(|| format!("creating {}", part_path.display()))?;

    let mut stream = resp.bytes_stream();
    let mut last_pct_emit = 0.0_f64;
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.context("reading launcher update download stream")?;
        file.write_all(&bytes)?;
        hasher.update(&bytes);
        downloaded += bytes.len() as u64;
        if total_bytes > 0 {
            let pct = 5.0 + (downloaded as f64 / total_bytes as f64) * 75.0;
            if pct - last_pct_emit >= 2.0 {
                last_pct_emit = pct;
                emit(
                    "downloading",
                    pct,
                    format!(
                        "Downloading v{} ({:.1} / {:.1} MB)...",
                        update.latest_version,
                        downloaded as f64 / (1024.0 * 1024.0),
                        total_bytes as f64 / (1024.0 * 1024.0),
                    ),
                );
            }
        }
    }
    file.flush()?;
    drop(file);

    let actual_sha: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();

    emit(
        "verifying",
        85.0,
        format!("Verifying SHA-256 checksum for {asset_name}..."),
    );

    if let Some(sums_url) = update.checksums_url.as_deref() {
        let sums_resp = client
            .get(sums_url)
            .send()
            .await
            .context("downloading SHA256SUMS.txt")?;
        if !sums_resp.status().is_success() {
            let _ = std::fs::remove_file(&part_path);
            anyhow::bail!("Could not fetch SHA256SUMS.txt (HTTP {})", sums_resp.status());
        }
        let sums_text = sums_resp.text().await.context("reading SHA256SUMS.txt")?;
        let expected_sha = parse_sha256_for_exact_file(&sums_text, asset_name).ok_or_else(|| {
            let _ = std::fs::remove_file(&part_path);
            anyhow::anyhow!("SHA256SUMS.txt did not contain an entry for {asset_name}")
        })?;
        if let Err(e) = verify_sha256(&actual_sha, &expected_sha) {
            let _ = std::fs::remove_file(&part_path);
            return Err(e);
        }
    }

    if final_path.exists() {
        let _ = std::fs::remove_file(&final_path);
    }
    std::fs::rename(&part_path, &final_path)
        .with_context(|| format!("moving verified update to {}", final_path.display()))?;

    // Re-check right before spawning the restart script so a game launched mid-download is never orphaned.
    {
        let runner_guard = runner.lock().await;
        check_self_update_allowed(&runner_guard)?;
    }

    emit(
        "installing",
        96.0,
        format!("Installing v{} — restarting launcher...", update.latest_version),
    );
    // Hold briefly so the user clearly sees why the updater is closing & restarting.
    tokio::time::sleep(std::time::Duration::from_millis(650)).await;

    let script_path = updates_dir.join("apply-update.cmd");
    let script = build_apply_update_script(
        std::process::id(),
        effective_mode,
        &final_path,
        &current_exe,
        &update_log_path,
    );
    std::fs::write(&script_path, script)
        .with_context(|| format!("writing {}", script_path.display()))?;

    // Grant Windows foreground activation permission to the relaunched launcher before exiting.
    allow_any_foreground_window();

    let mut cmd = std::process::Command::new("cmd.exe");
    cmd.args(["/C", &script_path.to_string_lossy()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Use ONLY CREATE_NO_WINDOW (combining with DETACHED_PROCESS conflicts on Windows
        // and causes cmd.exe to spawn a visible blank console window).
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().context("launching hidden updater script")?;

    // Keep SELF_UPDATE_IN_PROGRESS locked while the app shuts down.
    std::mem::forget(guard);
    allow_any_foreground_window();

    // Exit cleanly so the updater helper can finish NSIS/portable upgrade and relaunch.
    // Spawn a short safety-net timer in case WebView2 teardown stalls on Windows.
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(2));
        std::process::exit(0);
    });
    app.exit(0);
    Ok(())
    }
}

/// Linux self-update: downloads the release AppImage, verifies it against `SHA256SUMS-linux.txt`,
/// atomically replaces the running `$APPIMAGE` and relaunches it.
#[cfg(not(windows))]
async fn install_launcher_update_appimage(
    app: &AppHandle,
    runner: &SharedRunner,
    update: &LauncherUpdateInfo,
) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::CommandExt;

    let target = running_appimage_path().context(
        "Self-update on Linux only works from the AppImage. Download the new release manually.",
    )?;
    let download_url = update
        .portable_download_url
        .as_deref()
        .context("No AppImage asset was found on this release.")?;

    {
        let runner_guard = runner.lock().await;
        check_self_update_allowed(&runner_guard)?;
    }
    if SELF_UPDATE_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        anyhow::bail!("An update is already in progress.");
    }
    let guard = UpdateInProgressGuard;

    let emit = |stage: &str, percent: f64, message: String| {
        let _ = app.emit(
            "launcher-update-progress",
            LauncherUpdateProgress {
                stage: stage.to_owned(),
                percent,
                message,
            },
        );
    };

    // Download next to the target so the final rename is atomic (same filesystem).
    let part_path = {
        let mut name = target.file_name().unwrap_or_default().to_os_string();
        name.push(".update.part");
        target.with_file_name(name)
    };
    let cleanup = |p: &Path| {
        let _ = std::fs::remove_file(p);
    };

    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(300))
        .build()?;

    emit(
        "downloading",
        4.0,
        format!("Downloading MiniXS Launcher v{}...", update.latest_version),
    );
    let resp = client
        .get(download_url)
        .send()
        .await
        .context("downloading AppImage")?;
    if !resp.status().is_success() {
        anyhow::bail!("Download failed with HTTP {}", resp.status());
    }
    let total_bytes = resp
        .content_length()
        .or(update.asset_size_bytes)
        .unwrap_or(0);
    let mut downloaded: u64 = 0;
    let mut hasher = Sha256::new();
    let mut file = std::fs::File::create(&part_path).with_context(|| {
        format!(
            "creating {} (is the AppImage folder writable?)",
            part_path.display()
        )
    })?;
    let mut stream = resp.bytes_stream();
    let mut last_pct_emit = 0.0_f64;
    while let Some(chunk) = stream.next().await {
        let bytes = match chunk {
            Ok(b) => b,
            Err(e) => {
                cleanup(&part_path);
                return Err(e).context("reading launcher update download stream");
            }
        };
        file.write_all(&bytes)?;
        hasher.update(&bytes);
        downloaded += bytes.len() as u64;
        if total_bytes > 0 {
            let pct = 5.0 + (downloaded as f64 / total_bytes as f64) * 75.0;
            if pct - last_pct_emit >= 2.0 {
                last_pct_emit = pct;
                emit(
                    "downloading",
                    pct,
                    format!(
                        "Downloading v{} ({:.1} / {:.1} MB)...",
                        update.latest_version,
                        downloaded as f64 / (1024.0 * 1024.0),
                        total_bytes as f64 / (1024.0 * 1024.0),
                    ),
                );
            }
        }
    }
    file.flush()?;
    drop(file);

    let actual_sha: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    emit("verifying", 85.0, "Verifying SHA-256 checksum...".to_owned());

    // Checksums are mandatory on Linux: we are about to overwrite our own executable.
    let verify = async {
        let sums_url = update
            .checksums_url
            .as_deref()
            .context("This release has no SHA256SUMS-linux.txt")?;
        let sums_resp = client
            .get(sums_url)
            .send()
            .await
            .context("downloading SHA256SUMS-linux.txt")?;
        if !sums_resp.status().is_success() {
            anyhow::bail!(
                "Could not fetch SHA256SUMS-linux.txt (HTTP {})",
                sums_resp.status()
            );
        }
        let sums_text = sums_resp.text().await?;
        let expected = parse_sha256_for_exact_file(&sums_text, LAUNCHER_LINUX_APPIMAGE_ASSET)
            .with_context(|| {
                format!("SHA256SUMS-linux.txt has no entry for {LAUNCHER_LINUX_APPIMAGE_ASSET}")
            })?;
        verify_sha256(&actual_sha, &expected)
    };
    if let Err(e) = verify.await {
        cleanup(&part_path);
        return Err(e);
    }

    {
        let runner_guard = runner.lock().await;
        if let Err(e) = check_self_update_allowed(&runner_guard) {
            cleanup(&part_path);
            return Err(e);
        }
    }

    emit(
        "installing",
        96.0,
        format!("Installing v{} — restarting launcher...", update.latest_version),
    );
    if let Err(e) = std::fs::set_permissions(&part_path, std::fs::Permissions::from_mode(0o755))
        .and_then(|_| std::fs::rename(&part_path, &target))
    {
        cleanup(&part_path);
        return Err(e).with_context(|| format!("replacing {}", target.display()));
    }
    tokio::time::sleep(std::time::Duration::from_millis(650)).await;

    // Relaunch the new AppImage once this process has exited.
    let mut cmd = std::process::Command::new("sh");
    cmd.args(["-c", "sleep 1; exec \"$0\"", &target.to_string_lossy()])
        .env_remove("APPDIR")
        .env_remove("ARGV0")
        .env_remove("OWD")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    cmd.spawn().context("relaunching updated AppImage")?;

    std::mem::forget(guard);
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(2));
        std::process::exit(0);
    });
    app.exit(0);
    Ok(())
}

fn quick_version_probe(program: &str, args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().next().map(|l| l.trim().to_owned())
}

pub fn find_vcvars64() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let vswhere =
        PathBuf::from(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe");
    if vswhere.is_file() {
        let mut cmd = std::process::Command::new(&vswhere);
        cmd.args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                let root = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                if !root.is_empty() {
                    let bat = PathBuf::from(root)
                        .join("VC")
                        .join("Auxiliary")
                        .join("Build")
                        .join("vcvars64.bat");
                    if bat.is_file() {
                        return Some(bat);
                    }
                }
            }
        }
    }

    for year in ["2022", "2019"] {
        for edition in ["BuildTools", "Community", "Professional", "Enterprise"] {
            for base in [
                r"C:\Program Files\Microsoft Visual Studio",
                r"C:\Program Files (x86)\Microsoft Visual Studio",
            ] {
                let bat = PathBuf::from(base)
                    .join(year)
                    .join(edition)
                    .join("VC")
                    .join("Auxiliary")
                    .join("Build")
                    .join("vcvars64.bat");
                if bat.is_file() {
                    return Some(bat);
                }
            }
        }
    }
    None
}

pub fn find_mingw_bin() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from(r"C:\msys64\mingw64\bin"),
        PathBuf::from(r"C:\msys64\ucrt64\bin"),
        PathBuf::from(r"C:\mingw64\bin"),
    ];
    candidates.into_iter().find(|d| d.join("gcc.exe").is_file())
}

fn find_gnu_rust_toolchain() -> Option<String> {
    let mut cmd = std::process::Command::new("rustup");
    cmd.args(["toolchain", "list"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .map(|l| l.split_whitespace().next().unwrap_or_default())
        .find(|tc| tc.contains("windows-gnu"))
        .map(str::to_owned)
}

pub fn check_build_toolchain() -> BuildToolchainStatus {
    let git_version = quick_version_probe("git", &["--version"]);
    let cargo_version = quick_version_probe("cargo", &["--version"]);

    let (linker_kind, linker_detail) = if let Some(vcvars) = find_vcvars64() {
        (
            "msvc".to_owned(),
            format!("Visual Studio MSVC Build Tools ({})", vcvars.display()),
        )
    } else if quick_version_probe("link.exe", &["/?"]).is_some() {
        ("msvc".to_owned(), "MSVC link.exe found on PATH".to_owned())
    } else if let (Some(mingw), Some(tc)) = (find_mingw_bin(), find_gnu_rust_toolchain()) {
        (
            "mingw".to_owned(),
            format!(
                "MSYS2 MinGW ({}) with Rust toolchain {}",
                mingw.display(),
                tc
            ),
        )
    } else {
        (
            "missing".to_owned(),
            "No C/C++ linker found. Install Visual Studio Build Tools (Desktop development with C++)."
                .to_owned(),
        )
    };

    let src_dir = managed_source_dir();
    let source_cloned = src_dir.join(".git").exists();
    let (_, bin_name) = if source_cloned {
        detect_workspace_binary_target(&src_dir)
    } else {
        ("MiniVI".to_owned(), "MiniVI".to_owned())
    };
    let local_head_sha = if source_cloned {
        let mut cmd = std::process::Command::new("git");
        cmd.args(["-C"])
            .arg(&src_dir)
            .args(["rev-parse", "--short", "HEAD"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd.output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let ready_to_build =
        git_version.is_some() && cargo_version.is_some() && linker_kind != "missing";

    BuildToolchainStatus {
        git_available: git_version.is_some(),
        git_version,
        cargo_available: cargo_version.is_some(),
        cargo_version,
        linker_kind,
        linker_detail,
        ready_to_build,
        source_cloned,
        local_head_sha,
        detected_binary_target: bin_name,
    }
}

async fn run_logged_step(
    app: &AppHandle,
    runner: &SharedRunner,
    mut cmd: Command,
    step_name: &str,
) -> Result<()> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .with_context(|| format!("starting {step_name}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let r1 = runner.clone();
    let a1 = app.clone();
    let t1 = tokio::spawn(async move {
        if let Some(s) = stdout {
            let mut reader = BufReader::new(s).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let entry = ProcessLogLine {
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    stream: "stdout".to_owned(),
                    text: line,
                };
                r1.lock().await.session_logs.push(entry.clone());
                let _ = a1.emit("process-log", &entry);
            }
        }
    });

    let r2 = runner.clone();
    let a2 = app.clone();
    let t2 = tokio::spawn(async move {
        if let Some(s) = stderr {
            let mut reader = BufReader::new(s).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let entry = ProcessLogLine {
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    stream: "stderr".to_owned(),
                    text: line,
                };
                r2.lock().await.session_logs.push(entry.clone());
                let _ = a2.emit("process-log", &entry);
            }
        }
    });

    let status = child.wait().await?;
    let _ = t1.await;
    let _ = t2.await;

    anyhow::ensure!(
        status.success(),
        "{step_name} failed with exit code {:?}",
        status.code()
    );
    Ok(())
}

/// Builds a Windows `.cmd` helper script that loads Visual Studio's `vcvars64.bat` cleanly
/// without `cmd.exe /C` inner-quote escaping issues (`\"C:\Program Files\...\vcvars64.bat\"`).
pub fn build_msvc_cmd_script_for_command(vcvars: &Path, command_line: &str) -> String {
    let vcvars_escaped = vcvars.to_string_lossy().replace('%', "%%");
    format!("@echo off\r\ncall \"{vcvars_escaped}\" >nul || exit /b 1\r\n{command_line}\r\n")
}

pub fn build_msvc_cargo_cmd_script(vcvars: &Path, cargo_profile: &str, pkg_name: &str) -> String {
    build_msvc_cmd_script_for_command(
        vcvars,
        &format!("cargo build --locked --profile {cargo_profile} -p {pkg_name}"),
    )
}

/// Writes the MSVC wrapper `.cmd` script to `script_path` and constructs the `cmd.exe /C <script>`
/// command configured with `working_dir` (used by `sync_and_build_from_source` and tested directly
/// against paths with spaces on Windows).
pub fn write_and_build_msvc_cmd(
    script_path: &Path,
    vcvars: &Path,
    command_line: &str,
    working_dir: &Path,
) -> Result<Command> {
    if let Some(parent) = script_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let script_body = build_msvc_cmd_script_for_command(vcvars, command_line);
    std::fs::write(script_path, script_body)
        .with_context(|| format!("writing {}", script_path.display()))?;
    let mut c = Command::new("cmd.exe");
    c.arg("/C").arg(script_path).current_dir(working_dir);
    Ok(c)
}

/// Clones or pulls `Androtim/MiniVI` into `%LOCALAPPDATA%\minivi-launcher\source\MiniVI`
/// and compiles `MiniVI.exe` locally on the user's PC (fallback `victory.exe` for older trees).
pub async fn sync_and_build_from_source(
    app: &AppHandle,
    runner: &SharedRunner,
    profile: &str,
) -> Result<InstalledBuild> {
    let emit_progress = |stage: &str, percent: f64, message: String| {
        let _ = app.emit(
            "source-build-progress",
            SourceBuildProgress {
                stage: stage.to_owned(),
                percent,
                message,
            },
        );
    };

    emit_progress(
        "checking",
        5.0,
        "Checking local Git, Rust, and C++ linker toolchain...".to_owned(),
    );
    let tc = check_build_toolchain();
    if !tc.ready_to_build {
        anyhow::bail!(
            "Local build prerequisites missing: git={}, cargo={}, linker={}. {}",
            tc.git_available,
            tc.cargo_available,
            tc.linker_kind,
            tc.linker_detail
        );
    }

    {
        let mut guard = runner.lock().await;
        if guard.active_pid.is_some() {
            anyhow::bail!("Stop the running MiniVI task before building from source.");
        }
        guard.status = ProcessStatusPayload {
            phase: ProcessPhase::HelperRunning,
            task_label: "Building MiniVI.exe from source".to_owned(),
            exit_code: None,
            message: "Syncing source and compiling MiniVI.exe locally...".to_owned(),
        };
        let _ = app.emit("process-status", &guard.status);
    }

    let result = async {
        let src_dir = managed_source_dir();
        if let Some(parent) = src_dir.parent() {
            std::fs::create_dir_all(parent)?;
        }

        if src_dir.join(".git").exists() {
            emit_progress(
                "syncing",
                20.0,
                "Pulling latest commits from Androtim/MiniXS...".to_owned(),
            );
            let mut pull = Command::new("git");
            pull.args(["-C"]).arg(&src_dir).args(["pull", "--ff-only"]);
            run_logged_step(app, runner, pull, "git pull").await?;
        } else {
            emit_progress(
                "syncing",
                15.0,
                "Cloning Androtim/MiniXS source repository...".to_owned(),
            );
            let mut clone = Command::new("git");
            clone
                .args(["clone", "--depth", "1", GITHUB_REPO_URL])
                .arg(&src_dir);
            run_logged_step(app, runner, clone, "git clone").await?;
        }

        let (pkg_name, bin_name) = detect_workspace_binary_target(&src_dir);

        let mut rev = std::process::Command::new("git");
        rev.args(["-C"])
            .arg(&src_dir)
            .args(["rev-parse", "--short", "HEAD"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            rev.creation_flags(CREATE_NO_WINDOW);
        }
        let commit_sha = rev
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "source".to_owned());

        let cargo_profile = if profile == "diag" { "diag" } else { "release" };
        emit_progress(
            "compiling",
            45.0,
            format!("Compiling `{pkg_name}` ({cargo_profile}) for commit {commit_sha}..."),
        );

        let mut temp_build_cmd_path: Option<PathBuf> = None;
        let build_cmd = if let Some(vcvars) = find_vcvars64() {
            let script_path = launcher_data_dir()
                .join("source")
                .join(format!("msvc-build-{commit_sha}-{}.cmd", std::process::id()));
            let cargo_line = format!("cargo build --locked --profile {cargo_profile} -p {pkg_name}");
            let c = write_and_build_msvc_cmd(&script_path, &vcvars, &cargo_line, &src_dir)?;
            temp_build_cmd_path = Some(script_path);
            c
        } else if tc.linker_kind == "mingw" {
            let mut c = Command::new("cargo");
            if let Some(gnu_tc) = find_gnu_rust_toolchain() {
                c.arg(format!("+{gnu_tc}"));
            }
            c.args([
                "build",
                "--locked",
                "--profile",
                cargo_profile,
                "-p",
                &pkg_name,
            ])
            .current_dir(&src_dir);
            if let Some(mingw) = find_mingw_bin() {
                let current_path = std::env::var("PATH").unwrap_or_default();
                c.env("PATH", format!("{};{current_path}", mingw.display()));
            }
            c
        } else {
            let mut c = Command::new("cargo");
            c.args([
                "build",
                "--locked",
                "--profile",
                cargo_profile,
                "-p",
                &pkg_name,
            ])
            .current_dir(&src_dir);
            c
        };

        let build_step_res = run_logged_step(app, runner, build_cmd, "cargo build").await;
        if let Some(ref script_path) = temp_build_cmd_path {
            let _ = std::fs::remove_file(script_path);
        }
        build_step_res?;

        emit_progress(
            "packaging",
            90.0,
            "Registering newly built MiniVI.exe...".to_owned(),
        );

        let target_dir = src_dir.join("target").join(cargo_profile);
        let built_exe = find_built_runtime_exe(&target_dir, &bin_name).with_context(|| {
            format!(
                "Build finished, but MiniVI.exe (or fallback victory.exe) was not found in {}",
                target_dir.display()
            )
        })?;
        let built_file_name = built_exe
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(PRIMARY_EXE_NAME);

        let dest_dir = launcher_data_dir()
            .join("builds")
            .join(format!("src-{commit_sha}-{cargo_profile}"));
        std::fs::create_dir_all(&dest_dir)?;
        let dest_exe = dest_dir.join(built_file_name);
        std::fs::copy(&built_exe, &dest_exe)
            .with_context(|| format!("copying built executable to {}", dest_exe.display()))?;

        let sha256 = file_sha256(&dest_exe)?;
        emit_progress(
            "complete",
            100.0,
            format!("Built {built_file_name} ({commit_sha} · {cargo_profile}) cleanly on this PC."),
        );

        Ok(InstalledBuild {
            id: format!("src-{commit_sha}-{cargo_profile}"),
            name: format!("Source ({commit_sha} · {cargo_profile})"),
            version: format!("git-{commit_sha}"),
            exe_path: dest_exe.to_string_lossy().into_owned(),
            source: "source".to_owned(),
            sha256,
            installed_at: chrono::Utc::now().to_rfc3339(),
        })
    }
    .await;

    {
        let mut guard = runner.lock().await;
        guard.status = match &result {
            Ok(b) => ProcessStatusPayload {
                phase: ProcessPhase::ExitedOk,
                task_label: "Build complete".to_owned(),
                exit_code: Some(0),
                message: format!("Ready: {}", b.name),
            },
            Err(e) => {
                emit_progress("error", 0.0, format!("Build failed: {e:#}"));
                ProcessStatusPayload {
                    phase: ProcessPhase::ExitedWithError,
                    task_label: "Source build failed".to_owned(),
                    exit_code: Some(1),
                    message: format!("{e:#}"),
                }
            }
        };
        let _ = app.emit("process-status", &guard.status);
    }

    result
}

pub fn register_local_build(
    exe_path: &Path,
    label: Option<String>,
    configured_title_exe: Option<&Path>,
) -> Result<InstalledBuild> {
    anyhow::ensure!(
        exe_path.is_file(),
        "Selected file does not exist: {}",
        exe_path.display()
    );
    let file_name = exe_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| PRIMARY_EXE_NAME.to_owned());
    anyhow::ensure!(
        !looks_like_title_executable(exe_path, configured_title_exe),
        "Pick MiniXS.exe (or MiniVI.exe) here — {file_name} appears to be a game executable (configure it in Setup -> Game Folder)."
    );
    let sha = file_sha256(exe_path)?;
    let short_sha = &sha[..12.min(sha.len())];
    let name = label
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("Local ({file_name})"));

    Ok(InstalledBuild {
        id: format!("local-{short_sha}"),
        name,
        version: format!("local-{short_sha}"),
        exe_path: exe_path.to_string_lossy().into_owned(),
        source: "local".to_owned(),
        sha256: sha,
        installed_at: chrono::Utc::now().to_rfc3339(),
    })
}

/// Canonical managed folder where downloaded GitHub MiniVI releases live (`%LOCALAPPDATA%\MiniVI-Launcher\builds`).
pub fn managed_builds_dir() -> PathBuf {
    launcher_data_dir().join("builds")
}

fn find_build_exe_in_dir(dir: &Path) -> Option<PathBuf> {
    let minixs = dir.join(MINIXS_EXE_NAME);
    if minixs.is_file() {
        return Some(minixs);
    }
    let primary = dir.join(PRIMARY_EXE_NAME);
    if primary.is_file() {
        return Some(primary);
    }
    let legacy = dir.join(LEGACY_EXE_NAME);
    if legacy.is_file() {
        return Some(legacy);
    }
    None
}

fn normalize_path_key(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = resolved.to_string_lossy().replace('/', "\\");
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    stripped.to_ascii_lowercase()
}

/// Reconciles `cfg.builds` against the actual managed `builds/` directory on disk so the filesystem
/// is the source of truth for downloaded GitHub releases:
/// 1. Prunes any `source == "github"` entry whose `.exe` no longer exists on disk.
/// 2. Discovers any `<builds_root>/<tag>/MiniVI.exe` (or `victory.exe`) on disk that isn't listed
///    in `cfg.builds` yet (leaving already-registered entries untouched so startup stays fast).
/// 3. Repairs `cfg.active_build_id` if it points to a removed/missing build.
///
/// Returns `true` when `cfg` was modified.
pub fn reconcile_installed_builds(cfg: &mut LauncherConfig, builds_root: &Path) -> bool {
    let mut changed = false;

    // 1. Prune managed GitHub builds that are no longer on disk.
    let before_len = cfg.builds.len();
    cfg.builds
        .retain(|b| b.source != "github" || Path::new(&b.exe_path).is_file());
    if cfg.builds.len() != before_len {
        changed = true;
    }

    // 2. Scan managed `builds/` folder for any on-disk builds missing from `config.json`.
    if let Ok(entries) = std::fs::read_dir(builds_root) {
        let mut known_paths: std::collections::HashSet<String> = cfg
            .builds
            .iter()
            .map(|b| normalize_path_key(Path::new(&b.exe_path)))
            .collect();
        let mut known_ids: std::collections::HashSet<String> =
            cfg.builds.iter().map(|b| b.id.clone()).collect();

        let mut discovered: Vec<(u64, InstalledBuild)> = Vec::new();
        for entry in entries.flatten() {
            let dir_path = entry.path();
            if !dir_path.is_dir() {
                continue;
            }
            let Some(folder_name) = dir_path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let folder_name = folder_name.trim();
            if folder_name.is_empty() {
                continue;
            }
            let Some(exe_path) = find_build_exe_in_dir(&dir_path) else {
                continue;
            };
            let path_key = normalize_path_key(&exe_path);
            let expected_id = format!("gh-{folder_name}");
            if known_paths.contains(&path_key) || known_ids.contains(&expected_id) {
                continue;
            }
            let Ok(sha) = file_sha256(&exe_path) else {
                continue;
            };
            let mtime_secs = std::fs::metadata(&exe_path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let installed_at = chrono::DateTime::from_timestamp(mtime_secs as i64, 0)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());

            known_paths.insert(path_key);
            known_ids.insert(expected_id.clone());
            let brand_label = if exe_path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(MINIXS_EXE_NAME))
            {
                "MiniXS"
            } else {
                "MiniVI"
            };
            discovered.push((
                mtime_secs,
                InstalledBuild {
                    id: expected_id,
                    name: format!("{brand_label} {folder_name}"),
                    version: folder_name.to_owned(),
                    exe_path: exe_path.to_string_lossy().into_owned(),
                    source: "github".to_owned(),
                    sha256: sha,
                    installed_at,
                },
            ));
        }

        if !discovered.is_empty() {
            // Newest on-disk builds first
            discovered.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.version.cmp(&b.1.version)));
            for (_, build) in discovered {
                cfg.builds.push(build);
            }
            changed = true;
        }
    }

    // 3. Ensure `active_build_id` points to a real remaining build.
    let active_valid = cfg
        .active_build_id
        .as_deref()
        .is_some_and(|id| cfg.builds.iter().any(|b| b.id == id));
    if !active_valid {
        let next_active = cfg.builds.first().map(|b| b.id.clone());
        if cfg.active_build_id != next_active {
            cfg.active_build_id = next_active;
            changed = true;
        }
    }

    changed
}

/// Deletes a launcher-managed GitHub release folder (`<builds_root>/<tag>/`) from disk.
///
/// Strictly refuses to touch `local` or `source` builds, or any path outside `builds_root`.
/// Returns `Ok(true)` if files were deleted from disk, `Ok(false)` if not a managed build or already absent.
pub fn delete_managed_build_from_disk(build: &InstalledBuild, builds_root: &Path) -> Result<bool> {
    if build.source != "github" {
        return Ok(false);
    }
    let exe_path = Path::new(&build.exe_path);
    let Some(build_dir) = exe_path.parent() else {
        return Ok(false);
    };
    if !build_dir.exists() || !builds_root.exists() {
        return Ok(false);
    }

    let canon_root = std::fs::canonicalize(builds_root)
        .with_context(|| format!("resolving builds directory {}", builds_root.display()))?;
    let canon_dir = std::fs::canonicalize(build_dir)
        .with_context(|| format!("resolving build folder {}", build_dir.display()))?;

    // Safety rail: ONLY delete a direct child subdirectory of `builds_root`.
    if canon_dir == canon_root || canon_dir.parent() != Some(canon_root.as_path()) {
        return Ok(false);
    }

    std::fs::remove_dir_all(&canon_dir).with_context(|| {
        format!(
            "Could not delete build files in {} (make sure MiniVI is closed)",
            canon_dir.display()
        )
    })?;
    Ok(true)
}

/// Removes stale version staging subdirectories (`updates/v*`) left over after past launcher
/// self-updates while keeping `update.log` and any folder touched within the last 120 seconds.
pub fn cleanup_stale_update_dirs(updates_root: &Path) {
    let Ok(entries) = std::fs::read_dir(updates_root) else {
        return;
    };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let is_version_dir = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('v') || n.starts_with('V'));
        if !is_version_dir {
            continue;
        }
        let recent = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age.as_secs() < 120);
        if recent {
            continue;
        }
        let _ = std::fs::remove_dir_all(&path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_v_tags_and_selects_minivi_exe_and_sha256_assets() {
        let releases = vec![
            GhRelease {
                tag_name: "v2026.12.01".to_owned(),
                name: Some("MiniVI v2026.12.01".to_owned()),
                body: Some("PR #286 release".to_owned()),
                published_at: Some("2026-12-01T15:00:00Z".to_owned()),
                html_url: "https://github.com/Androtim/MiniVI/releases/tag/v2026.12.01".to_owned(),
                prerelease: false,
                draft: false,
                assets: vec![
                    GhAsset {
                        name: "MiniVI.exe".to_owned(),
                        browser_download_url: Some("https://example.invalid/MiniVI.exe".to_owned()),
                        download_url: None,
                        url: Some("https://api.github.com/repos/Androtim/MiniVI/releases/assets/1".to_owned()),
                        size: 12_345_678,
                        digest: None,
                    },
                    GhAsset {
                        name: "MiniVI.exe.sha256".to_owned(),
                        browser_download_url: Some("https://example.invalid/MiniVI.exe.sha256".to_owned()),
                        download_url: None,
                        url: Some("https://api.github.com/repos/Androtim/MiniVI/releases/assets/2".to_owned()),
                        size: 78,
                        digest: None,
                    },
                ],
            },
            GhRelease {
                tag_name: "nightly-dev".to_owned(),
                name: Some("Nightly".to_owned()),
                body: None,
                published_at: None,
                html_url: "https://example.invalid/nightly".to_owned(),
                prerelease: true,
                draft: false,
                assets: vec![],
            },
        ];

        let filtered = filter_v_releases(releases);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].tag_name, "v2026.12.01");
        assert_eq!(
            filtered[0].exe_asset.as_ref().unwrap().name,
            "MiniVI.exe"
        );
        assert_eq!(
            filtered[0].sha256_asset.as_ref().unwrap().name,
            "MiniVI.exe.sha256"
        );
    }

    #[test]
    fn parses_and_verifies_minivi_exe_sha256_file() {
        let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let sha_file = format!("{hash}  MiniVI.exe\r\n");
        let parsed = parse_sha256_checksum(&sha_file, "MiniVI.exe").unwrap();
        assert_eq!(parsed, hash);
        assert!(verify_sha256(hash, &parsed).is_ok());
        assert!(verify_sha256("ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff", &parsed).is_err());
    }

    #[test]
    fn detects_minivi_exe_first_with_victory_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("victory.exe");
        std::fs::write(&legacy, b"MZ").unwrap();
        assert_eq!(find_built_runtime_exe(dir.path(), "victory"), Some(legacy));

        let primary = dir.path().join("MiniVI.exe");
        std::fs::write(&primary, b"MZ").unwrap();
        assert_eq!(find_built_runtime_exe(dir.path(), "victory"), Some(primary));
    }

    #[test]
    fn registers_local_build_with_sha256() {
        let dir = tempfile::tempdir().unwrap();
        let fake_exe = dir.path().join("MiniVI.exe");
        std::fs::write(&fake_exe, b"MZ-test-binary").unwrap();
        let build =
            register_local_build(&fake_exe, Some("My Local Build".to_owned()), None).unwrap();
        assert_eq!(build.source, "local");
        assert_eq!(build.name, "My Local Build");
        assert_eq!(build.sha256.len(), 64);

        // Rejects a title executable declared by MicrosoftGame.config
        std::fs::write(
            dir.path().join("MicrosoftGame.config"),
            r#"<Game configVersion="1"><ExecutableList><Executable Name="sample_title.exe" /></ExecutableList></Game>"#,
        )
        .unwrap();
        let wrong_exe = dir.path().join("sample_title.exe");
        std::fs::write(&wrong_exe, b"MZ-title-binary").unwrap();
        let err = register_local_build(&wrong_exe, None, None).unwrap_err();
        assert!(err.to_string().contains("Game Folder"));
    }

    #[test]
    fn parses_forgejo_codeberg_and_custom_releases_json_feeds() {
        // Forgejo/Codeberg REST Releases API array format
        let forgejo_json = r#"[
          {
            "tag_name": "v2026.12.02",
            "name": "MiniVI v2026.12.02",
            "body": "Mirror release",
            "published_at": "2026-12-02T10:00:00Z",
            "html_url": "https://codeberg.org/example/MiniVI/releases/tag/v2026.12.02",
            "prerelease": false,
            "draft": false,
            "assets": [
              {
                "name": "MiniVI.exe",
                "browser_download_url": "https://codeberg.org/example/MiniVI/releases/download/v2026.12.02/MiniVI.exe",
                "size": 10485760
              },
              {
                "name": "MiniVI.exe.sha256",
                "browser_download_url": "https://codeberg.org/example/MiniVI/releases/download/v2026.12.02/MiniVI.exe.sha256",
                "size": 78
              }
            ]
          }
        ]"#;
        let from_forgejo = parse_releases_feed(forgejo_json).unwrap();
        assert_eq!(from_forgejo.len(), 1);
        assert_eq!(from_forgejo[0].tag_name, "v2026.12.02");
        assert_eq!(
            from_forgejo[0].exe_asset.as_ref().unwrap().name,
            "MiniVI.exe"
        );

        // Custom static `releases.json` manifest format
        let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let custom_json = format!(
            r#"{{
              "releases": [
                {{
                  "tag_name": "v2026.12.03",
                  "assets": [
                    {{
                      "name": "MiniVI.exe",
                      "download_url": "https://mirror.example/MiniVI.exe",
                      "sha256": "{hash}"
                    }}
                  ]
                }}
              ]
            }}"#
        );
        let from_custom = parse_releases_feed(&custom_json).unwrap();
        assert_eq!(from_custom.len(), 1);
        assert_eq!(from_custom[0].tag_name, "v2026.12.03");
        assert_eq!(
            from_custom[0].exe_asset.as_ref().unwrap().sha256_hint.as_deref(),
            Some(hash)
        );
        assert!(should_fallback_on_status(404));
        assert!(should_fallback_on_status(451));
        assert!(should_fallback_on_status(503));
        assert!(!should_fallback_on_status(200));
    }

    #[test]
    fn toolchain_probe_completes_without_panicking() {
        let status = check_build_toolchain();
        assert!(matches!(
            status.linker_kind.as_str(),
            "msvc" | "mingw" | "missing"
        ));
    }

    #[test]
    fn semver_comparison_and_sha256sums_exact_match() {
        assert!(is_newer_version("0.1.2", "0.1.3"));
        assert!(is_newer_version("0.1.9", "0.1.10"));
        assert!(is_newer_version("0.1.2", "v0.2.0"));
        assert!(!is_newer_version("0.1.3", "0.1.2"));
        assert!(!is_newer_version("0.1.3", "0.1.3"));

        let h_portable = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let h_setup = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let sums = format!(
            "{h_portable}  MiniVI-Launcher-portable.exe\r\n{h_setup}  MiniVI-Launcher-setup.exe\r\n"
        );
        assert_eq!(
            parse_sha256_for_exact_file(&sums, LAUNCHER_SETUP_ASSET).as_deref(),
            Some(h_setup)
        );
        assert_eq!(
            parse_sha256_for_exact_file(&sums, LAUNCHER_PORTABLE_ASSET).as_deref(),
            Some(h_portable)
        );
        assert_eq!(parse_sha256_for_exact_file(&sums, "other.exe"), None);
    }

    #[test]
    fn chinese_localized_versions_sort_and_advance() {
        assert!(is_newer_version("0.2.17-zh.1", "0.2.17-zh.2"));
        assert!(is_newer_version("0.2.17-zh.9", "0.2.18-zh.1"));
        assert!(!is_newer_version("0.2.17-zh.2", "0.2.17-zh.1"));
        assert!(LAUNCHER_LATEST_RELEASE_API.contains("dansha242/minixs-launcher-zh"));
        assert!(LAUNCHER_RELEASES_ATOM.contains("dansha242/minixs-launcher-zh"));
        assert!(LAUNCHER_RELEASES_LATEST_WEB.contains("dansha242/minixs-launcher-zh"));
        assert!(LAUNCHER_RELEASES_DOWNLOAD_BASE.contains("dansha242/minixs-launcher-zh"));
    }

    #[test]
    fn detects_installed_vs_portable_and_builds_updater_script() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("minivi-launcher.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        assert_eq!(detect_launcher_install_mode(&exe), "portable");

        let log_path = dir.path().join("update.log");
        let portable_script = build_apply_update_script(
            4242,
            "portable",
            Path::new(r"C:\tmp\MiniVI-Launcher-portable.exe"),
            &exe,
            &log_path,
        );
        assert!(portable_script.contains("copy /Y"));
        assert!(portable_script.contains("IMAGENAME eq minivi-launcher.exe"));
        assert!(portable_script.contains("findstr.exe"));
        assert!(!portable_script.contains("| find "));
        assert!(portable_script.contains("update.log"));
        assert!(portable_script.contains("--updated"));

        std::fs::write(dir.path().join("uninstall.exe"), b"MZ").unwrap();
        assert_eq!(detect_launcher_install_mode(&exe), "installed");

        let setup_script = build_apply_update_script(
            4242,
            "installed",
            Path::new(r"C:\tmp\MiniVI-Launcher-setup.exe"),
            &exe,
            &log_path,
        );
        assert!(setup_script.contains("start \"\" /WAIT"));
        assert!(setup_script.contains("/S"));
        assert!(setup_script.contains("start \"\""));
        assert!(setup_script.contains("--updated"));
        assert!(setup_script.contains("update.log"));
    }

    #[test]
    fn parses_real_github_release_json_with_both_url_and_browser_download_url() {
        // Real GitHub Releases API JSON ALWAYS contains BOTH `url` (API metadata URL) and
        // `browser_download_url` (actual binary URL). Regression test for duplicate-field bug.
        let real_gh_releases_json = r#"[
          {
            "url": "https://api.github.com/repos/Androtim/MiniVI/releases/12345",
            "html_url": "https://github.com/Androtim/MiniVI/releases/tag/v2026.12.02",
            "tag_name": "v2026.12.02",
            "name": "MiniVI v2026.12.02",
            "draft": false,
            "prerelease": false,
            "published_at": "2026-12-02T12:00:00Z",
            "body": "Performance & stability fixes",
            "assets": [
              {
                "url": "https://api.github.com/repos/Androtim/MiniVI/releases/assets/999001",
                "id": 999001,
                "name": "MiniVI.exe",
                "size": 14500000,
                "browser_download_url": "https://github.com/Androtim/MiniVI/releases/download/v2026.12.02/MiniVI.exe"
              },
              {
                "url": "https://api.github.com/repos/Androtim/MiniVI/releases/assets/999002",
                "id": 999002,
                "name": "MiniVI.exe.sha256",
                "size": 78,
                "browser_download_url": "https://github.com/Androtim/MiniVI/releases/download/v2026.12.02/MiniVI.exe.sha256"
              }
            ]
          }
        ]"#;

        let parsed = parse_releases_feed(real_gh_releases_json).expect("real GitHub JSON must parse");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].tag_name, "v2026.12.02");
        assert_eq!(
            parsed[0].exe_asset.as_ref().unwrap().download_url,
            "https://github.com/Androtim/MiniVI/releases/download/v2026.12.02/MiniVI.exe"
        );
        assert_eq!(
            parsed[0].sha256_asset.as_ref().unwrap().download_url,
            "https://github.com/Androtim/MiniVI/releases/download/v2026.12.02/MiniVI.exe.sha256"
        );

        // Also verify GhLatestRelease (used by check_launcher_update) with both `url` and `browser_download_url`
        let real_launcher_latest = r#"{
          "url": "https://api.github.com/repos/Androtim/MiniVI-Launcher/releases/555",
          "html_url": "https://github.com/Androtim/MiniVI-Launcher/releases/tag/v0.1.12",
          "tag_name": "v0.1.12",
          "body": "Hotfix release",
          "assets": [
            {
              "url": "https://api.github.com/repos/Androtim/MiniVI-Launcher/releases/assets/101",
              "name": "MiniVI-Launcher-setup.exe",
              "size": 4074938,
              "browser_download_url": "https://github.com/Androtim/MiniVI-Launcher/releases/download/v0.1.12/MiniVI-Launcher-setup.exe"
            },
            {
              "url": "https://api.github.com/repos/Androtim/MiniVI-Launcher/releases/assets/102",
              "name": "SHA256SUMS.txt",
              "size": 189,
              "browser_download_url": "https://github.com/Androtim/MiniVI-Launcher/releases/download/v0.1.12/SHA256SUMS.txt"
            }
          ]
        }"#;
        let rel: GhLatestRelease =
            serde_json::from_str(real_launcher_latest).expect("real launcher latest JSON must parse");
        assert_eq!(
            rel.assets[0].resolved_download_url().as_deref(),
            Some("https://github.com/Androtim/MiniVI-Launcher/releases/download/v0.1.12/MiniVI-Launcher-setup.exe")
        );
    }

    #[test]
    fn parses_github_atom_feeds_redirect_urls_and_rate_limit_fallback() {
        assert!(should_fallback_on_status(403));
        assert!(should_fallback_on_status(429));

        let releases_atom = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <id>tag:github.com,2008:Repository/123/v2026.12.02</id>
    <updated>2026-12-02T14:00:00Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/Androtim/MiniVI/releases/tag/v2026.12.02"/>
    <title>MiniVI v2026.12.02 &amp; Hotfix</title>
    <content type="html">&lt;p&gt;Faster shaders &amp;amp; better VRAM&lt;/p&gt;</content>
  </entry>
  <entry>
    <id>tag:github.com,2008:Repository/123/nightly</id>
    <updated>2026-12-01T14:00:00Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/Androtim/MiniVI/releases/tag/nightly"/>
    <title>Nightly</title>
  </entry>
</feed>"#;
        let releases = parse_github_releases_atom(releases_atom);
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].tag_name, "v2026.12.02");
        assert_eq!(releases[0].name, "MiniVI v2026.12.02 & Hotfix");
        assert_eq!(
            releases[0].exe_asset.as_ref().unwrap().download_url,
            "https://github.com/Androtim/MiniXS/releases/download/v2026.12.02/MiniVI.exe"
        );
        assert_eq!(
            releases[0].sha256_asset.as_ref().unwrap().download_url,
            "https://github.com/Androtim/MiniXS/releases/download/v2026.12.02/MiniVI.exe.sha256"
        );

        let commits_atom = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <id>tag:github.com,2008:Grit::Commit/abcdef1234567890abcdef1234567890abcdef12</id>
    <link type="text/html" rel="alternate" href="https://github.com/Androtim/MiniVI/commit/abcdef1234567890abcdef1234567890abcdef12"/>
    <title>Optimize pipeline cache</title>
    <updated>2026-12-02T13:30:00Z</updated>
    <author><name>Androtim</name></author>
  </entry>
</feed>"#;
        let commits = parse_github_commits_atom(commits_atom);
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].short_sha, "abcdef1");
        assert_eq!(commits[0].message, "Optimize pipeline cache");
        assert_eq!(commits[0].author, "Androtim");

        let tag = extract_tag_from_release_url(
            "https://github.com/Androtim/MiniVI-Launcher/releases/tag/v9.9.9?utm=1",
        )
        .unwrap();
        assert_eq!(tag, "v9.9.9");
        let upd = build_launcher_update_from_tag(
            &tag,
            "https://github.com/Androtim/MiniVI-Launcher/releases/tag/v9.9.9",
            "installed",
        );
        assert!(upd.update_available);
        let base = "https://github.com/dansha242/minixs-launcher-zh/releases/download/v9.9.9";
        if cfg!(windows) {
            assert_eq!(upd.can_auto_update, true);
            assert_eq!(
                upd.setup_download_url.as_deref(),
                Some(format!("{base}/MiniVI-Launcher-setup.exe").as_str())
            );
            assert_eq!(
                upd.checksums_url.as_deref(),
                Some(format!("{base}/SHA256SUMS.txt").as_str())
            );
        } else {
            assert_eq!(upd.setup_download_url, None);
            assert_eq!(
                upd.portable_download_url.as_deref(),
                Some(format!("{base}/MiniXS-Launcher-linux-x86_64.AppImage").as_str())
            );
            assert_eq!(
                upd.checksums_url.as_deref(),
                Some(format!("{base}/SHA256SUMS-linux.txt").as_str())
            );
        }
    }

    #[test]
    fn builds_msvc_vcvars_batch_script_without_escaped_quotes() {
        let vcvars = Path::new(
            r"C:\Program Files\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat",
        );
        let script = build_msvc_cargo_cmd_script(vcvars, "release", "victory");
        assert!(script.starts_with("@echo off\r\n"));
        assert!(script.contains(
            "call \"C:\\Program Files\\Microsoft Visual Studio\\2022\\BuildTools\\VC\\Auxiliary\\Build\\vcvars64.bat\" >nul || exit /b 1\r\n"
        ));
        assert!(script.contains("cargo build --locked --profile release -p victory\r\n"));
        assert!(!script.contains("\\\""));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn real_windows_cmd_executes_vcvars_wrapper_in_spaced_directory() {
        let temp = tempfile::tempdir().unwrap();
        let spaced_dir = temp
            .path()
            .join("Program Files Test")
            .join("VC")
            .join("Auxiliary")
            .join("Build");
        std::fs::create_dir_all(&spaced_dir).unwrap();
        let vcvars = spaced_dir.join("vcvars64.bat");
        std::fs::write(&vcvars, "@echo off\r\nset \"VCVARS_SMOKE=READY\"\r\n").unwrap();

        let script_path = temp.path().join("spaced build wrapper.cmd");
        let mut cmd = write_and_build_msvc_cmd(
            &script_path,
            &vcvars,
            "echo SMOKE_RESULT_%VCVARS_SMOKE%",
            temp.path(),
        )
        .expect("write wrapper script");
        cmd.creation_flags(CREATE_NO_WINDOW);

        let output = cmd.output().await.expect("execute cmd.exe wrapper");
        let _ = std::fs::remove_file(&script_path);

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "wrapper failed (code {:?}): stdout={stdout} stderr={stderr}",
            output.status.code()
        );
        assert!(
            stdout.contains("SMOKE_RESULT_READY"),
            "expected vcvars env var in stdout, got: {stdout}"
        );
    }

    #[test]
    fn parses_prerelease_flag_extracts_warning_and_recommends_newest_stable_release() {
        let json = r####"[
          {
            "tag_name": "v2026.12.02.12",
            "name": "MiniVI v2026.12.02.12",
            "prerelease": true,
            "draft": false,
            "html_url": "https://github.com/Androtim/MiniVI/releases/tag/v2026.12.02.12",
            "body": "> [!WARNING]\n> **HOLD OFF** — known regression on some GPUs.\n> Please use v2026.12.02.09 instead.\n\n## Changes\n- Experimental change",
            "assets": [
              {
                "name": "MiniVI.exe",
                "browser_download_url": "https://github.com/Androtim/MiniVI/releases/download/v2026.12.02.12/MiniVI.exe",
                "size": 12000000
              }
            ]
          },
          {
            "tag_name": "v2026.12.02.11",
            "name": "MiniVI v2026.12.02.11",
            "prerelease": true,
            "draft": false,
            "html_url": "https://github.com/Androtim/MiniVI/releases/tag/v2026.12.02.11",
            "body": "HOLD OFF: Superseded prerelease build.\nStay on v2026.12.02.09.",
            "assets": []
          },
          {
            "tag_name": "v2026.12.02.09",
            "name": "MiniVI v2026.12.02.09",
            "prerelease": false,
            "draft": false,
            "html_url": "https://github.com/Androtim/MiniVI/releases/tag/v2026.12.02.09",
            "body": "### MiniVI v2026.12.02.09\nStable release.",
            "assets": [
              {
                "name": "MiniVI.exe",
                "browser_download_url": "https://github.com/Androtim/MiniVI/releases/download/v2026.12.02.09/MiniVI.exe",
                "size": 12000000
              }
            ]
          }
        ]"####;

        let releases = parse_releases_feed(json).unwrap();
        assert_eq!(releases.len(), 3);
        assert!(releases[0].prerelease);
        let w0 = releases[0].warning.as_deref().expect("warning from [!WARNING] block");
        assert!(w0.contains("HOLD OFF"));
        assert!(w0.contains("v2026.12.02.09"));
        assert!(!w0.contains("[!WARNING]"));

        assert!(releases[1].prerelease);
        let w1 = releases[1].warning.as_deref().expect("warning from HOLD OFF paragraph");
        assert!(w1.contains("Superseded prerelease"));

        assert!(!releases[2].prerelease);
        assert!(releases[2].warning.is_none());

        let rec = select_recommended_release(&releases).expect("recommended release");
        assert_eq!(rec.tag_name, "v2026.12.02.09");
    }

    #[test]
    fn sorts_out_of_order_github_prereleases_by_published_at_and_keeps_stable_recommended() {
        // Mirrors real GitHub /releases ordering where prereleases (.12/.11/.10) appear after .01
        let json = r####"[
          {
            "tag_name": "v2026.12.03.01",
            "prerelease": true,
            "published_at": "2026-12-03T01:12:59Z",
            "body": "> [!WARNING]\n> **HOLD OFF ON THIS BUILD (Testing Only):** White screen regression."
          },
          {
            "tag_name": "v2026.12.02.09",
            "prerelease": false,
            "published_at": "2026-12-02T18:08:03Z",
            "body": "### MiniVI v2026.12.02.09"
          },
          {
            "tag_name": "v2026.12.02.01",
            "prerelease": false,
            "published_at": "2026-12-02T01:24:40Z",
            "body": "### MiniVI v2026.12.02.01"
          },
          {
            "tag_name": "v2026.12.02.12",
            "prerelease": true,
            "published_at": "2026-12-02T23:03:17Z",
            "body": "> [!WARNING]\n> **HOLD OFF ON THIS BUILD**"
          },
          {
            "tag_name": "v2026.12.02.10",
            "prerelease": true,
            "published_at": "2026-12-02T19:19:14Z",
            "body": "> [!WARNING]\n> **HOLD OFF ON THIS BUILD**"
          }
        ]"####;

        let releases = parse_releases_feed(json).unwrap();
        let tags: Vec<&str> = releases.iter().map(|r| r.tag_name.as_str()).collect();
        assert_eq!(
            tags,
            vec![
                "v2026.12.03.01",
                "v2026.12.02.12",
                "v2026.12.02.10",
                "v2026.12.02.09",
                "v2026.12.02.01"
            ]
        );
        assert!(releases[0].warning.is_some());
        assert!(releases[1].warning.is_some());
        assert!(releases[2].warning.is_some());
        let rec = select_recommended_release(&releases).unwrap();
        assert_eq!(rec.tag_name, "v2026.12.02.09");
    }

    #[test]
    fn parses_remote_advisories_json_with_global_recalled_builds_and_shas() {
        let empty = parse_advisories_json("{}").unwrap();
        assert!(empty.global_banner.is_none());
        assert!(empty.recalled_builds.is_empty());

        let sample = r#"{
          "global_banner": {
            "severity": "error",
            "title": "Build recall notice",
            "message": "Hold off on v2026.12.02.12 — use v2026.12.02.09."
          },
          "recommended_minivi_tag": "v2026.12.02.09",
          "recalled_builds": {
            "v2026.12.02.12": "HOLD OFF: startup regression."
          },
          "recalled_shas": {
            "abcdef123456": "Recalled local build."
          },
          "launcher_warnings": {
            "0.1.11": "Please update launcher manually to restore auto-updates."
          }
        }"#;
        let adv = parse_advisories_json(sample).unwrap();
        assert_eq!(adv.global_banner.as_ref().unwrap().severity, "error");
        assert_eq!(
            adv.recommended_minivi_tag.as_deref(),
            Some("v2026.12.02.09")
        );
        assert_eq!(
            adv.recalled_builds.get("v2026.12.02.12").map(String::as_str),
            Some("HOLD OFF: startup regression.")
        );
        assert_eq!(
            adv.recalled_shas.get("abcdef123456").map(String::as_str),
            Some("Recalled local build.")
        );
        assert!(adv.launcher_warnings.contains_key("0.1.11"));
    }

    #[tokio::test]
    #[ignore = "Live GitHub network contract test — run in CI with MINIVI_LIVE_API_TEST=1"]
    async fn live_github_api_and_atom_contracts() {
        if std::env::var("MINIVI_LIVE_API_TEST").as_deref() != Ok("1") {
            return;
        }

        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .expect("build reqwest client");

        let token = std::env::var("GITHUB_TOKEN")
            .or_else(|_| std::env::var("GH_TOKEN"))
            .ok()
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty());

        let get_with_optional_auth = |url: &str, accept: &str| {
            let mut req = client.get(url).header("Accept", accept);
            if let Some(ref tok) = token {
                if url.contains("api.github.com") {
                    req = req.bearer_auth(tok);
                }
            }
            req
        };

        // 1. Live `api.github.com/repos/Androtim/MiniXS/releases`
        let minivi_api_resp = get_with_optional_auth(
            GITHUB_RELEASES_API,
            "application/vnd.github+json",
        )
        .send()
        .await
        .expect("GET MiniXS releases API");
        assert!(
            minivi_api_resp.status().is_success(),
            "MiniXS releases API returned {}",
            minivi_api_resp.status()
        );
        let minivi_api_body = minivi_api_resp.text().await.expect("read MiniXS releases body");
        let minivi_releases =
            parse_releases_feed(&minivi_api_body).expect("parse live MiniXS releases JSON");
        assert!(
            !minivi_releases.is_empty(),
            "expected at least one v* release on Androtim/MiniXS"
        );
        if let Some(stable) = minivi_releases.iter().find(|r| !r.prerelease && r.warning.is_none()) {
            let rec = select_recommended_release(&minivi_releases)
                .expect("expected recommended release");
            assert_eq!(rec.tag_name, stable.tag_name);
        }
        for rel in &minivi_releases {
            if rel.body.contains("[!WARNING]") {
                assert!(
                    rel.warning.is_some(),
                    "expected warning banner extracted for {}",
                    rel.tag_name
                );
            }
        }
        let first_exe = minivi_releases
            .iter()
            .find_map(|r| r.exe_asset.as_ref())
            .expect("expected MiniXS.exe or MiniVI.exe asset on live release");
        assert!(
            first_exe
                .download_url
                .starts_with("https://github.com/Androtim/MiniXS/releases/download/"),
            "unexpected runtime exe download URL: {}",
            first_exe.download_url
        );

        // 2. Live `api.github.com/repos/dansha242/minixs-launcher-zh/releases/latest`
        let launcher_api_resp = get_with_optional_auth(
            LAUNCHER_LATEST_RELEASE_API,
            "application/vnd.github+json",
        )
        .send()
        .await
        .expect("GET MiniXS-Launcher latest release API");
        assert!(
            launcher_api_resp.status().is_success(),
            "MiniXS-Launcher latest API returned {}",
            launcher_api_resp.status()
        );
        let launcher_api_body = launcher_api_resp
            .text()
            .await
            .expect("read launcher latest body");
        let launcher_rel: GhLatestRelease = serde_json::from_str(&launcher_api_body)
            .expect("parse live MiniXS-Launcher latest JSON");
        let setup_url = launcher_rel
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(LAUNCHER_SETUP_ASSET))
            .and_then(GhAsset::resolved_download_url)
            .expect("expected MiniVI-Launcher-setup.exe download URL");
        assert!(
            setup_url.starts_with("https://github.com/dansha242/minixs-launcher-zh/releases/download/"),
            "unexpected setup URL: {setup_url}"
        );

        let update_info = check_launcher_update(true)
            .await
            .expect("check_launcher_update live call")
            .expect("expected Some(LauncherUpdateInfo)");
        assert!(
            update_info
                .setup_download_url
                .as_deref()
                .is_some_and(|u| u.starts_with("https://")),
            "check_launcher_update missing valid HTTPS setup URL: {update_info:?}"
        );

        // 3. Live `https://github.com/Androtim/MiniXS/releases.atom`
        let releases_atom_resp = client
            .get(GITHUB_RELEASES_ATOM)
            .header("Accept", "application/atom+xml, application/xml")
            .send()
            .await
            .expect("GET MiniXS releases.atom");
        assert!(
            releases_atom_resp.status().is_success(),
            "releases.atom returned {}",
            releases_atom_resp.status()
        );
        let releases_atom_xml = releases_atom_resp.text().await.expect("read releases.atom");
        let atom_releases = parse_github_releases_atom(&releases_atom_xml);
        assert!(
            !atom_releases.is_empty(),
            "expected v* releases from live releases.atom"
        );
        assert!(
            atom_releases[0]
                .exe_asset
                .as_ref()
                .unwrap()
                .download_url
                .starts_with("https://github.com/Androtim/MiniXS/releases/download/"),
            "unexpected Atom exe download URL"
        );

        // 4. Live `https://github.com/Androtim/MiniXS/commits/main.atom`
        let commits_atom_resp = client
            .get(GITHUB_COMMITS_ATOM)
            .header("Accept", "application/atom+xml, application/xml")
            .send()
            .await
            .expect("GET MiniXS commits/main.atom");
        assert!(
            commits_atom_resp.status().is_success(),
            "commits/main.atom returned {}",
            commits_atom_resp.status()
        );
        let commits_atom_xml = commits_atom_resp.text().await.expect("read commits/main.atom");
        let atom_commits = parse_github_commits_atom(&commits_atom_xml);
        assert!(
            !atom_commits.is_empty(),
            "expected commits from live commits/main.atom"
        );
        assert!(atom_commits[0].short_sha.len() == 7);

        // 5. Live `/releases/latest` redirect fallback
        let (web_tag, web_url) =
            resolve_latest_release_tag_via_web(LAUNCHER_RELEASES_LATEST_WEB, true)
                .await
                .expect("resolve latest launcher tag via web redirect");
        assert!(web_tag.starts_with('v'), "expected v* tag, got {web_tag}");
        let web_upd = build_launcher_update_from_tag(&web_tag, &web_url, "installed");
        assert!(
            web_upd
                .setup_download_url
                .as_deref()
                .is_some_and(|u| u.starts_with("https://github.com/dansha242/minixs-launcher-zh/releases/download/"))
        );
    }

    #[test]
    fn prerelease_gate_hides_prereleases_for_public_and_blocks_install_without_tester_key() {
        let mk = |tag: &str, prerelease: bool| MiniViReleaseInfo {
            tag_name: tag.to_owned(),
            name: tag.to_owned(),
            body: String::new(),
            published_at: "2026-12-06T00:00:00Z".to_owned(),
            html_url: format!("https://github.com/Androtim/MiniVI/releases/tag/{tag}"),
            prerelease,
            warning: None,
            exe_asset: None,
            sha256_asset: None,
        };
        let alpha = mk("v2.0.0-alpha.1", true);
        let stable = mk("v2026.12.05.01", false);
        let all = vec![alpha.clone(), stable.clone()];

        // General public (`is_verified_tester = false`) sees ONLY stable releases
        let public_visible = filter_releases_for_user(all.clone(), false);
        assert_eq!(public_visible.len(), 1);
        assert_eq!(public_visible[0].tag_name, "v2026.12.05.01");
        assert!(!public_visible[0].prerelease);

        // Verified tester sees both stable and pre-release builds
        let tester_visible = filter_releases_for_user(all, true);
        assert_eq!(tester_visible.len(), 2);
        assert!(tester_visible.iter().any(|r| r.tag_name == "v2.0.0-alpha.1" && r.prerelease));
        assert!(tester_visible.iter().any(|r| r.tag_name == "v2026.12.05.01" && !r.prerelease));

        // Backend install_release guard blocks prereleases without a non-empty tester_key
        let err_none = check_release_install_allowed(&alpha, None).unwrap_err();
        assert!(err_none.contains("verified tester key"));
        assert!(check_release_install_allowed(&alpha, Some("   ")).is_err());

        // Stable releases are allowed for everyone
        assert!(check_release_install_allowed(&stable, None).is_ok());

        // Verified tester with non-empty key can install prereleases
        assert!(check_release_install_allowed(&alpha, Some("mvi_t_validtester123")).is_ok());
    }

    #[test]
    fn reconciles_builds_folder_deletes_managed_builds_and_cleans_update_dirs() {
        let root = tempfile::tempdir().unwrap();
        let builds_root = root.path().join("builds");
        let existing_dir = builds_root.join("v2026.12.05.01");
        let orphan_dir = builds_root.join("v2026.12.04.10");
        let external_dir = root.path().join("external");
        std::fs::create_dir_all(&existing_dir).unwrap();
        std::fs::create_dir_all(&orphan_dir).unwrap();
        std::fs::create_dir_all(&external_dir).unwrap();

        let existing_exe = existing_dir.join(PRIMARY_EXE_NAME);
        let orphan_exe = orphan_dir.join(PRIMARY_EXE_NAME);
        let local_exe = external_dir.join("MiniVI.exe");
        std::fs::write(&existing_exe, b"existing-build-bytes").unwrap();
        std::fs::write(&orphan_exe, b"orphan-build-bytes").unwrap();
        std::fs::write(&local_exe, b"local-user-build-bytes").unwrap();

        let mut cfg = LauncherConfig::default();
        cfg.builds = vec![
            InstalledBuild {
                id: "gh-v2026.12.05.01".to_owned(),
                name: "MiniVI v2026.12.05.01".to_owned(),
                version: "v2026.12.05.01".to_owned(),
                exe_path: existing_exe.to_string_lossy().into_owned(),
                source: "github".to_owned(),
                sha256: "keep-existing-sha".to_owned(),
                installed_at: "2026-12-05T10:00:00Z".to_owned(),
            },
            // Dead GitHub build (missing from disk) -> must be pruned!
            InstalledBuild {
                id: "gh-v2026.12.01.01".to_owned(),
                name: "MiniVI v2026.12.01.01".to_owned(),
                version: "v2026.12.01.01".to_owned(),
                exe_path: builds_root
                    .join("v2026.12.01.01")
                    .join(PRIMARY_EXE_NAME)
                    .to_string_lossy()
                    .into_owned(),
                source: "github".to_owned(),
                sha256: "dead-sha".to_owned(),
                installed_at: "2026-12-01T10:00:00Z".to_owned(),
            },
            // External local build -> must be preserved and NEVER deleted from disk!
            InstalledBuild {
                id: "local-123".to_owned(),
                name: "Local (MiniVI.exe)".to_owned(),
                version: "local-123".to_owned(),
                exe_path: local_exe.to_string_lossy().into_owned(),
                source: "local".to_owned(),
                sha256: "local-sha".to_owned(),
                installed_at: "2026-12-05T11:00:00Z".to_owned(),
            },
        ];
        cfg.active_build_id = Some("gh-v2026.12.01.01".to_owned());

        // 1. Reconcile syncs config with real `builds/` contents on disk
        assert!(reconcile_installed_builds(&mut cfg, &builds_root));
        assert!(
            !cfg.builds.iter().any(|b| b.id == "gh-v2026.12.01.01"),
            "missing github build must be pruned"
        );
        assert!(
            cfg.builds.iter().any(|b| b.id == "gh-v2026.12.04.10" && b.source == "github"),
            "on-disk orphan build must be discovered"
        );
        assert_eq!(
            cfg.builds
                .iter()
                .find(|b| b.id == "gh-v2026.12.05.01")
                .unwrap()
                .sha256,
            "keep-existing-sha",
            "existing build metadata must not be needlessly rehashed"
        );
        assert_eq!(
            cfg.active_build_id.as_deref(),
            Some("gh-v2026.12.05.01"),
            "dead active_build_id must fall back to a valid build"
        );
        // Second reconcile is a no-op
        assert!(!reconcile_installed_builds(&mut cfg, &builds_root));

        // 2. Deleting a managed GitHub build ACTUALLY deletes its folder from disk
        let orphan_build = cfg
            .builds
            .iter()
            .find(|b| b.id == "gh-v2026.12.04.10")
            .unwrap()
            .clone();
        assert!(delete_managed_build_from_disk(&orphan_build, &builds_root).unwrap());
        assert!(!orphan_dir.exists(), "managed build folder must be deleted from disk");

        // 3. Deleting a `local` build NEVER deletes the user's file on disk
        let local_build = cfg.builds.iter().find(|b| b.id == "local-123").unwrap().clone();
        assert!(!delete_managed_build_from_disk(&local_build, &builds_root).unwrap());
        assert!(local_exe.is_file(), "local user file must NEVER be deleted");

        // 4. Forged `github` entry pointing outside `builds_root` is also refused safely
        let forged = InstalledBuild {
            source: "github".to_owned(),
            ..local_build
        };
        assert!(!delete_managed_build_from_disk(&forged, &builds_root).unwrap());
        assert!(local_exe.is_file(), "file outside builds_root must NEVER be deleted");

        // 5. cleanup_stale_update_dirs preserves update.log (recent dirs skipped cleanly)
        let updates_root = root.path().join("updates");
        std::fs::create_dir_all(updates_root.join("v0.1.40")).unwrap();
        let log_file = updates_root.join("update.log");
        std::fs::write(&log_file, b"ok").unwrap();
        cleanup_stale_update_dirs(&updates_root);
        assert!(log_file.is_file(), "update.log must be preserved");
    }

    #[test]
    fn extract_release_warning_strips_utf8_bom_before_github_alert() {
        let bom_body = "\u{feff}> [!WARNING]\n> **Experimental Pre-Release / Test Build (`v2.0` branch) — NOT for general use.**\n\n### Highlights\n- Stuff\n";
        let warn = extract_release_warning(bom_body)
            .expect("UTF-8 BOM before > [!WARNING] must still extract warning banner");
        assert!(warn.contains("Experimental Pre-Release"));
    }

    #[test]
    fn dual_binary_release_selection_prefers_minixs_and_falls_back_to_minivi() {
        let v2_assets = vec![
            GhAsset {
                name: "MiniVI.exe".to_owned(),
                browser_download_url: Some("https://example/MiniVI.exe".to_owned()),
                download_url: None,
                url: None,
                size: 100,
                digest: None,
            },
            GhAsset {
                name: "MiniXS.exe".to_owned(),
                browser_download_url: Some("https://example/MiniXS.exe".to_owned()),
                download_url: None,
                url: None,
                size: 200,
                digest: None,
            },
            GhAsset {
                name: "MiniXS.exe.sha256".to_owned(),
                browser_download_url: Some("https://example/MiniXS.exe.sha256".to_owned()),
                download_url: None,
                url: None,
                size: 64,
                digest: None,
            },
        ];
        let (exe, sha) = select_release_assets(&v2_assets);
        assert_eq!(exe.unwrap().name, "MiniXS.exe");
        assert_eq!(sha.unwrap().name, "MiniXS.exe.sha256");

        let legacy_assets = vec![
            GhAsset {
                name: "MiniVI.exe".to_owned(),
                browser_download_url: Some("https://example/MiniVI.exe".to_owned()),
                download_url: None,
                url: None,
                size: 100,
                digest: None,
            },
            GhAsset {
                name: "MiniVI.exe.sha256".to_owned(),
                browser_download_url: Some("https://example/MiniVI.exe.sha256".to_owned()),
                download_url: None,
                url: None,
                size: 64,
                digest: None,
            },
        ];
        let (exe_old, sha_old) = select_release_assets(&legacy_assets);
        assert_eq!(exe_old.unwrap().name, "MiniVI.exe");
        assert_eq!(sha_old.unwrap().name, "MiniVI.exe.sha256");

        // Atom / tag fallback synthesizes MiniXS.exe for v2.0.0+ and MiniVI.exe for older v2026.* tags
        let v2_rel = build_minivi_release_from_tag("v2.0.0", None, None, None, None);
        assert_eq!(v2_rel.exe_asset.as_ref().unwrap().name, "MiniXS.exe");
        assert_eq!(v2_rel.sha256_asset.as_ref().unwrap().name, "MiniXS.exe.sha256");

        let v1_rel = build_minivi_release_from_tag("v2026.12.06.04-test.4", None, None, None, None);
        assert_eq!(v1_rel.exe_asset.as_ref().unwrap().name, "MiniVI.exe");
        assert_eq!(v1_rel.sha256_asset.as_ref().unwrap().name, "MiniVI.exe.sha256");

        // Reconcile discovers MiniXS.exe and MiniVI.exe folders side-by-side
        let root = tempfile::tempdir().unwrap();
        let builds_root = root.path().join("builds");
        std::fs::create_dir_all(builds_root.join("v2.0.0")).unwrap();
        std::fs::create_dir_all(builds_root.join("v2026.12.04.10")).unwrap();
        std::fs::write(builds_root.join("v2.0.0").join("MiniXS.exe"), b"MZxs").unwrap();
        std::fs::write(builds_root.join("v2026.12.04.10").join("MiniVI.exe"), b"MZvi").unwrap();
        let mut cfg = LauncherConfig::default();
        assert!(reconcile_installed_builds(&mut cfg, &builds_root));
        assert!(cfg.builds.iter().any(|b| b.id == "gh-v2.0.0" && b.exe_path.ends_with("MiniXS.exe")));
        assert!(cfg.builds.iter().any(|b| b.id == "gh-v2026.12.04.10" && b.exe_path.ends_with("MiniVI.exe")));
    }

    #[tokio::test]
    async fn semver_v2_is_newer_than_calver_and_installs_minixs_with_sha256() {
        use std::io::Read;

        // 1. SemVer v2.0.0+ MUST always evaluate newer than legacy CalVer v2026.* (never 2026 > 2)
        assert!(is_newer_version("v2026.12.04.10", "v2.0.0"));
        assert!(is_newer_version("v2026.12.06.08-test.8", "v2.0.0"));
        assert!(is_newer_version("v2026.12.06.08-test.8", "v2.0.0-rc.1"));
        assert!(!is_newer_version("v2.0.0", "v2026.12.04.10"));
        assert!(!is_newer_version("v2.0.0", "v2026.12.06.08-test.8"));
        assert!(!is_newer_version("v2.0.0", "v2.0.0"));
        assert!(is_newer_version("v2.0.0-rc.1", "v2.0.0"));
        assert!(is_newer_version("v2.0.0", "v2.0.1"));
        assert!(is_newer_version("v2.0.0", "v3.0.0"));
        assert!(is_newer_version("v2026.12.04.09", "v2026.12.04.10"));
        assert!(is_newer_version("v2026.12.06.08-test.7", "v2026.12.06.08-test.8"));
        assert!(is_newer_version("v2026.12.06.08-test.8", "v2026.12.06.08"));
        assert!(tag_prefers_minixs_exe("v2.0.0"));
        assert!(tag_prefers_minixs_exe("v3.1.0"));
        assert!(!tag_prefers_minixs_exe("v2026.12.04.10"));
        assert!(!tag_prefers_minixs_exe("v2026.12.06.08-test.8"));

        // 2. Spin up a local loopback HTTP server serving MiniXS.exe + MiniXS.exe.sha256
        let payload: &'static [u8] = b"MZ-MINIXS-V2.0.0-FAKE-PE-PAYLOAD";
        let expected_sha: String = {
            let mut h = Sha256::new();
            h.update(payload);
            h.finalize().iter().map(|b| format!("{b:02x}")).collect()
        };
        let sha_body = format!("{expected_sha}  MiniXS.exe\r\n");

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let sha_body_clone = sha_body.clone();
        let requested_paths = std::sync::Arc::new(StdMutex::new(Vec::<String>::new()));
        let paths_for_server = requested_paths.clone();

        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("")
                    .to_owned();
                paths_for_server.lock().unwrap().push(path.clone());

                let (status, body): (&str, &[u8]) = if path.ends_with("/MiniXS.exe") {
                    ("200 OK", payload)
                } else if path.ends_with("/MiniXS.exe.sha256") {
                    ("200 OK", sha_body_clone.as_bytes())
                } else {
                    ("404 Not Found", b"not found")
                };
                let resp_head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp_head.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        });

        // 3. Parse a feed with tied timestamps containing v2026.12.04.10, v2026.12.06.08-test.8,
        //    and v2.0.0; verify v2.0.0 wins as recommended and installs MiniXS.exe + MiniXS.exe.sha256.
        let feed_json = serde_json::json!([
            {
                "tag_name": "v2026.12.04.10",
                "name": "MiniVI v2026.12.04.10",
                "published_at": "2026-12-06T20:00:00Z",
                "html_url": "https://github.com/Androtim/MiniVI/releases/tag/v2026.12.04.10",
                "prerelease": false,
                "draft": false,
                "assets": [
                    { "name": "MiniVI.exe", "browser_download_url": format!("http://{addr}/v2026.12.04.10/MiniVI.exe"), "size": 100 }
                ]
            },
            {
                "tag_name": "v2026.12.06.08-test.8",
                "name": "MiniVI v2026.12.06.08-test.8",
                "published_at": "2026-12-06T20:00:00Z",
                "html_url": "https://github.com/Androtim/MiniVI/releases/tag/v2026.12.06.08-test.8",
                "prerelease": true,
                "draft": false,
                "assets": [
                    { "name": "MiniVI.exe", "browser_download_url": format!("http://{addr}/v2026.12.06.08-test.8/MiniVI.exe"), "size": 100 }
                ]
            },
            {
                "tag_name": "v2.0.0",
                "name": "MiniXS v2.0.0",
                "published_at": "2026-12-06T20:00:00Z",
                "html_url": "https://github.com/Androtim/MiniVI/releases/tag/v2.0.0",
                "prerelease": false,
                "draft": false,
                "assets": [
                    { "name": "MiniXS.exe", "browser_download_url": format!("http://{addr}/v2.0.0/MiniXS.exe"), "size": payload.len() },
                    { "name": "MiniXS.exe.sha256", "browser_download_url": format!("http://{addr}/v2.0.0/MiniXS.exe.sha256"), "size": sha_body.len() }
                ]
            }
        ])
        .to_string();

        let releases = parse_releases_feed(&feed_json).unwrap();
        let recommended = select_recommended_release(&releases).unwrap();
        assert_eq!(recommended.tag_name, "v2.0.0");
        assert!(is_newer_version("v2026.12.04.10", &recommended.tag_name));
        assert!(is_newer_version("v2026.12.06.08-test.8", &recommended.tag_name));
        assert_eq!(recommended.exe_asset.as_ref().unwrap().name, "MiniXS.exe");
        assert_eq!(
            recommended.sha256_asset.as_ref().unwrap().name,
            "MiniXS.exe.sha256"
        );

        let root = tempfile::tempdir().unwrap();
        let builds_root = root.path().join("builds");
        let installed = install_minivi_release_into(recommended, &builds_root, |_, _, _| {})
            .await
            .unwrap();
        server.join().unwrap();

        assert_eq!(installed.id, "gh-v2.0.0");
        assert_eq!(installed.name, "MiniXS v2.0.0");
        assert_eq!(installed.version, "v2.0.0");
        assert_eq!(installed.sha256, expected_sha);
        assert!(installed.exe_path.ends_with("MiniXS.exe"));
        assert_eq!(std::fs::read(&installed.exe_path).unwrap(), payload);

        let seen = requested_paths.lock().unwrap().clone();
        assert!(seen.iter().any(|p| p == "/v2.0.0/MiniXS.exe"));
        assert!(seen.iter().any(|p| p == "/v2.0.0/MiniXS.exe.sha256"));
    }

    #[test]
    fn legacy_install_migration_trampoline_and_cleanup_resolution() {
        let local_app_data = tempfile::tempdir().unwrap();
        let legacy_dir = local_app_data.path().join(LEGACY_INSTALL_DIR_NAME);
        let new_dir = local_app_data.path().join(CURRENT_INSTALL_DIR_NAME);
        let portable_dir = local_app_data.path().join("PortableCopy");
        std::fs::create_dir_all(&legacy_dir).unwrap();
        std::fs::create_dir_all(&new_dir).unwrap();
        std::fs::create_dir_all(&portable_dir).unwrap();

        let legacy_exe = legacy_dir.join("minivi-launcher.exe");
        let legacy_uninst = legacy_dir.join("uninstall.exe");
        let new_exe = new_dir.join("minivi-launcher.exe");
        let portable_exe = portable_dir.join("minivi-launcher.exe");
        std::fs::write(&legacy_exe, b"MZ-legacy").unwrap();
        std::fs::write(&legacy_uninst, b"MZ-uninst").unwrap();
        std::fs::write(&new_exe, b"MZ-new").unwrap();
        std::fs::write(&portable_exe, b"MZ-portable").unwrap();

        // Running from legacy MiniVI Launcher redirects to MiniXS Launcher
        assert_eq!(
            resolve_legacy_migration_target(&legacy_exe, local_app_data.path()),
            Some(new_exe.clone())
        );
        // Running from MiniXS Launcher or portable never trampolines
        assert_eq!(
            resolve_legacy_migration_target(&new_exe, local_app_data.path()),
            None
        );
        assert_eq!(
            resolve_legacy_migration_target(&portable_exe, local_app_data.path()),
            None
        );

        // Cleanup ONLY triggers when running from MiniXS Launcher and legacy uninstall.exe exists
        assert_eq!(
            resolve_legacy_uninstaller_for_cleanup(&new_exe, local_app_data.path()),
            Some(legacy_uninst.clone())
        );
        assert_eq!(
            resolve_legacy_uninstaller_for_cleanup(&legacy_exe, local_app_data.path()),
            None
        );
        assert_eq!(
            resolve_legacy_uninstaller_for_cleanup(&portable_exe, local_app_data.path()),
            None
        );

        // Updater script from a legacy MiniVI Launcher path prefers relaunching MiniXS Launcher
        let script = build_apply_update_script(
            1234,
            "installed",
            Path::new(r"C:\tmp\MiniVI-Launcher-setup.exe"),
            &legacy_exe,
            Path::new(r"C:\tmp\update.log"),
        );
        assert!(script.contains(r"%LOCALAPPDATA%\MiniXS Launcher\minivi-launcher.exe"));
        assert!(script.contains(LEGACY_CLEANUP_ARG));
    }

    #[test]
    fn advisories_json_supports_top_hero_banner_override_and_legacy_format() {
        let rich = r#"{
            "global_banner": {
                "severity": "error",
                "placement": "top",
                "size": "hero",
                "color": "red",
                "badge": "CRITICAL WARNING · SERIES X RT OFF",
                "title": "Series X + RT Off causes white/blue overexposure on v2.0.0",
                "message": "Switch to Series S (RT Off) or enable Hardware RT On until v2.0.1 ships.",
                "cta_label": "Read Advisory",
                "cta_url": "https://portwatch-vi.xyz/lab/",
                "secondary_tab": "settings"
            }
        }"#;
        let parsed = parse_advisories_json(rich).unwrap();
        let banner = parsed.global_banner.expect("global_banner present");
        assert_eq!(banner.placement.as_deref(), Some("top"));
        assert_eq!(banner.size.as_deref(), Some("hero"));
        assert_eq!(banner.color.as_deref(), Some("red"));
        assert_eq!(banner.badge.as_deref(), Some("CRITICAL WARNING · SERIES X RT OFF"));
        assert_eq!(banner.cta_label.as_deref(), Some("Read Advisory"));
        assert_eq!(banner.cta_url.as_deref(), Some("https://portwatch-vi.xyz/lab/"));
        assert_eq!(banner.secondary_tab.as_deref(), Some("settings"));

        // Legacy advisories.json without optional hero fields still parses cleanly
        let legacy = r#"{
            "global_banner": {
                "severity": "warn",
                "title": "Heads up",
                "message": "Legacy inline notice"
            }
        }"#;
        let parsed_legacy = parse_advisories_json(legacy).unwrap();
        let legacy_banner = parsed_legacy.global_banner.expect("legacy banner");
        assert_eq!(legacy_banner.placement, None);
        assert_eq!(legacy_banner.size, None);
        assert_eq!(legacy_banner.color, None);
        assert_eq!(legacy_banner.cta_url, None);
        assert_eq!(legacy_banner.secondary_tab, None);
    }
}
