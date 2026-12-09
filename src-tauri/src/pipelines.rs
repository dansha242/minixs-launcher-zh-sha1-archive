use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::{launcher_data_dir, LauncherConfig};
use crate::mods::{has_parent_traversal, is_symlink_or_reparse_point};

/// Static CDN URL for the crowdsourced pipeline hash catalog (0 Cloudflare Worker invocations).
pub const PIPELINE_CATALOG_URL: &str = "https://playability.minixs.dev/pipelines/catalog.json";

/// Delta contribution endpoint (rate-limited to 1 POST / 18h per install_id).
pub const PIPELINE_CONTRIBUTE_URL: &str = "https://api.minixs.dev/pipelines/contribute";

/// Minimum interval between automatic pre-launch CDN catalog checks (6 hours).
pub const DOWNLOAD_SYNC_INTERVAL_SECS: u64 = 6 * 3600;

/// Minimum interval between automatic post-exit delta uploads (24 hours).
pub const CONTRIBUTE_COOLDOWN_SECS: u64 = 24 * 3600;

/// Minimum unseen hashes required before making a delta contribution request.
pub const CONTRIBUTE_MIN_NEW_HASHES: usize = 5;

/// Maximum combined `used.len() + quad.len()` allowed per contribution POST.
pub const CONTRIBUTE_MAX_HASHES_PER_POST: usize = 3500;

/// Fallback `retry_after` duration when a 429 response omits the retry seconds (18 hours).
pub const DEFAULT_RATE_LIMIT_RETRY_SECS: u64 = 18 * 3600;

/// Strict HTTP timeout for non-blocking sync and contribution requests.
pub const PIPELINE_HTTP_TIMEOUT_SECS: u64 = 5;

const SNAPSHOT_FILE_NAME: &str = "pipeline-sync-state.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PipelineSyncState {
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sync_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_upload_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_until: Option<u64>,
    #[serde(default)]
    pub catalog_used: Vec<String>,
    #[serde(default)]
    pub catalog_quad: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PipelineSyncStatus {
    pub catalog_used_count: usize,
    pub catalog_quad_count: usize,
    pub catalog_total_count: usize,
    pub last_sync_at: Option<u64>,
    pub last_upload_at: Option<u64>,
    pub etag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PipelineSyncResult {
    pub outcome: String, // "updated" | "not_modified" | "throttled" | "error"
    pub added_used: usize,
    pub added_quad: usize,
    pub status: PipelineSyncStatus,
    pub message: String,
}

#[derive(Debug, Deserialize)]
struct CatalogPayload {
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    titles: BTreeMap<String, TitleCatalogHashes>,
}

#[derive(Debug, Default, Deserialize)]
struct TitleCatalogHashes {
    #[serde(default)]
    used: Vec<String>,
    #[serde(default)]
    quad: Vec<String>,
}

#[derive(Debug, Serialize)]
struct ContributePayload<'a> {
    install_id: &'a str,
    title_id: &'a str,
    used: &'a [String],
    quad: &'a [String],
}

#[derive(Debug, Deserialize)]
struct RateLimitBody {
    #[serde(default)]
    retry_after: Option<u64>,
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn pipeline_sync_state_path() -> PathBuf {
    launcher_data_dir().join(SNAPSHOT_FILE_NAME)
}

/// Returns `true` iff `s` is strictly a 32-character lowercase hexadecimal hash (`^[0-9a-f]{32}$`).
pub fn is_valid_pipeline_hash(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Filters an iterator of strings strictly to unique, sorted 32-char lowercase hex hashes.
pub fn filter_valid_hashes<I, S>(iter: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut set = BTreeSet::new();
    for item in iter {
        let s = item.as_ref();
        if is_valid_pipeline_hash(s) {
            set.insert(s.to_owned());
        }
    }
    set.into_iter().collect()
}

/// Reads a local pipeline list file (`used-pipelines.txt` or `quad-pipelines.txt`), keeping only
/// valid 32-char lowercase hex hashes (trimmed per line).
pub fn read_local_hash_file(path: &Path) -> BTreeSet<String> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return BTreeSet::new();
    };
    let mut set = BTreeSet::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if is_valid_pipeline_hash(trimmed) {
            set.insert(trimmed.to_owned());
        }
    }
    set
}

/// Atomically writes `content` to `target` via a sibling temporary file + rename.
pub fn write_file_atomic(target: &Path, content: &str) -> Result<()> {
    if has_parent_traversal(target) || is_symlink_or_reparse_point(target) {
        bail!("Refusing atomic write to unsafe or symlinked path: {}", target.display());
    }
    let Some(parent) = target.parent() else {
        bail!("Target file has no parent directory: {}", target.display());
    };
    if is_symlink_or_reparse_point(parent) {
        bail!("Refusing atomic write inside symlinked directory: {}", parent.display());
    }
    std::fs::create_dir_all(parent)
        .with_context(|| format!("creating parent directory {}", parent.display()))?;

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("pipelines.txt");
    let tmp_path = parent.join(format!(".{file_name}.tmp.{}.{stamp}", std::process::id()));

    if let Err(e) = std::fs::write(&tmp_path, content.as_bytes()) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e).with_context(|| format!("writing temporary file {}", tmp_path.display()));
    }

    if let Err(rename_err) = std::fs::rename(&tmp_path, target) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(rename_err).with_context(|| {
            format!(
                "atomically replacing {} from {}",
                target.display(),
                tmp_path.display()
            )
        });
    }
    Ok(())
}

/// Performs a **set-union merge** of `incoming_hashes` into `target_file` (never dropping existing
/// valid local hashes), writing one 32-char lowercase hex hash per line (newline-terminated) via
/// atomic temp-file + rename.
///
/// Returns `(total_hashes_after_merge, newly_added_count)`.
pub fn merge_hash_file_atomic(target_file: &Path, incoming_hashes: &[String]) -> Result<(usize, usize)> {
    let existing = read_local_hash_file(target_file);
    let before_count = existing.len();
    let mut merged = existing;
    for h in incoming_hashes {
        if is_valid_pipeline_hash(h) {
            merged.insert(h.clone());
        }
    }
    let added = merged.len().saturating_sub(before_count);

    // Avoid unnecessary disk writes when file already exists and nothing new was added.
    if added == 0 && target_file.is_file() {
        return Ok((merged.len(), 0));
    }
    if merged.is_empty() {
        return Ok((0, 0));
    }

    let mut out = String::with_capacity(merged.len() * 33);
    for h in &merged {
        out.push_str(h);
        out.push('\n');
    }
    write_file_atomic(target_file, &out)?;
    Ok((merged.len(), added))
}

pub fn load_sync_state_from(path: &Path) -> PipelineSyncState {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return PipelineSyncState {
            schema_version: 1,
            ..Default::default()
        };
    };
    serde_json::from_str::<PipelineSyncState>(&raw).unwrap_or_else(|_| PipelineSyncState {
        schema_version: 1,
        ..Default::default()
    })
}

pub fn save_sync_state_to(path: &Path, state: &PipelineSyncState) -> Result<()> {
    let json = serde_json::to_string(state).context("serializing pipeline sync state")?;
    write_file_atomic(path, &json)
}

pub fn status_from_state(state: &PipelineSyncState) -> PipelineSyncStatus {
    let catalog_used_count = state.catalog_used.len();
    let catalog_quad_count = state.catalog_quad.len();
    PipelineSyncStatus {
        catalog_used_count,
        catalog_quad_count,
        catalog_total_count: catalog_used_count + catalog_quad_count,
        last_sync_at: state.last_sync_at,
        last_upload_at: state.last_upload_at,
        etag: state.etag.clone(),
    }
}

pub fn read_current_sync_status() -> PipelineSyncStatus {
    let state = load_sync_state_from(&pipeline_sync_state_path());
    status_from_state(&state)
}

/// Returns `true` if a catalog download check should run now.
pub fn should_download_catalog(state: &PipelineSyncState, now_secs: u64, force: bool) -> bool {
    if force {
        return true;
    }
    if state.etag.as_deref().map(str::trim).unwrap_or("").is_empty() {
        return true;
    }
    match state.last_sync_at {
        None => true,
        Some(last) => now_secs.saturating_sub(last) >= DOWNLOAD_SYNC_INTERVAL_SECS,
    }
}

/// Returns whether crowdsourced pipeline hash sharing is enabled for `cfg`:
/// defaults to `true` when telemetry is opted in, `false` otherwise, and independently toggleable.
pub fn effective_share_pipeline_hashes(cfg: &LauncherConfig) -> bool {
    cfg.share_pipeline_hashes
        .unwrap_or(cfg.telemetry_opt_in == Some(true))
}

/// Computes the capped `(new_used, new_quad)` delta not already present in `state`'s catalog
/// snapshot, enforcing the 24h cooldown, saved `retry_after_until`, `>= 5` minimum threshold, and
/// `<= 3500` combined POST cap.
pub fn compute_contribution_delta(
    local_used: &BTreeSet<String>,
    local_quad: &BTreeSet<String>,
    state: &PipelineSyncState,
    now_secs: u64,
) -> Option<(Vec<String>, Vec<String>)> {
    if let Some(until) = state.retry_after_until {
        if now_secs < until {
            return None;
        }
    }
    if let Some(last_upload) = state.last_upload_at {
        if now_secs.saturating_sub(last_upload) < CONTRIBUTE_COOLDOWN_SECS {
            return None;
        }
    }

    let known_used: HashSet<&str> = state.catalog_used.iter().map(String::as_str).collect();
    let known_quad: HashSet<&str> = state.catalog_quad.iter().map(String::as_str).collect();

    let mut new_used: Vec<String> = local_used
        .iter()
        .filter(|h| is_valid_pipeline_hash(h) && !known_used.contains(h.as_str()))
        .cloned()
        .collect();
    let mut new_quad: Vec<String> = local_quad
        .iter()
        .filter(|h| is_valid_pipeline_hash(h) && !known_quad.contains(h.as_str()))
        .cloned()
        .collect();

    if new_used.len() + new_quad.len() < CONTRIBUTE_MIN_NEW_HASHES {
        return None;
    }

    // Cap combined count to CONTRIBUTE_MAX_HASHES_PER_POST (3500) while preserving quad hashes.
    if new_used.len() + new_quad.len() > CONTRIBUTE_MAX_HASHES_PER_POST {
        let max_quad = new_quad.len().min(CONTRIBUTE_MAX_HASHES_PER_POST / 4);
        new_quad.truncate(max_quad);
        let remaining_used = CONTRIBUTE_MAX_HASHES_PER_POST.saturating_sub(new_quad.len());
        new_used.truncate(remaining_used);
    }

    Some((new_used, new_quad))
}

fn build_http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(PIPELINE_HTTP_TIMEOUT_SECS))
        .user_agent(format!("MiniXS-Launcher/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .context("creating pipeline sync HTTP client")
}

/// Downloads `catalog.json` (with `If-None-Match` ETag revalidation) and merges hashes into
/// `<cache_dir>/pipelines/used-pipelines.txt` and `quad-pipelines.txt`.
///
/// Respects the 6-hour throttle unless `force == true`.
pub async fn sync_pipeline_catalog(
    cache_dir: &Path,
    state_path: &Path,
    force: bool,
) -> PipelineSyncResult {
    let mut state = load_sync_state_from(state_path);
    let now = now_unix_secs();

    if !should_download_catalog(&state, now, force) {
        let status = status_from_state(&state);
        return PipelineSyncResult {
            outcome: "throttled".to_owned(),
            added_used: 0,
            added_quad: 0,
            message: format!(
                "Pipeline catalogue already synced recently ({} hashes).",
                status.catalog_total_count
            ),
            status,
        };
    }

    let client = match build_http_client() {
        Ok(c) => c,
        Err(e) => {
            let status = status_from_state(&state);
            return PipelineSyncResult {
                outcome: "error".to_owned(),
                added_used: 0,
                added_quad: 0,
                message: format!("Could not initialize sync client: {e}"),
                status,
            };
        }
    };

    let mut req = client.get(PIPELINE_CATALOG_URL);
    if let Some(ref etag) = state.etag {
        let trimmed = etag.trim();
        if !trimmed.is_empty() {
            req = req.header(reqwest::header::IF_NONE_MATCH, trimmed);
        }
    }

    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            let status = status_from_state(&state);
            return PipelineSyncResult {
                outcome: "error".to_owned(),
                added_used: 0,
                added_quad: 0,
                message: format!("Pipeline catalogue unreachable: {e}"),
                status,
            };
        }
    };

    if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
        state.last_sync_at = Some(now);
        let _ = save_sync_state_to(state_path, &state);
        // Ensure local files also contain our cached catalog hashes if cache was cleared.
        let pipelines_dir = cache_dir.join("pipelines");
        let added_used = merge_hash_file_atomic(
            &pipelines_dir.join("used-pipelines.txt"),
            &state.catalog_used,
        )
        .map(|(_, a)| a)
        .unwrap_or(0);
        let added_quad = merge_hash_file_atomic(
            &pipelines_dir.join("quad-pipelines.txt"),
            &state.catalog_quad,
        )
        .map(|(_, a)| a)
        .unwrap_or(0);
        let status = status_from_state(&state);
        let msg = if added_used + added_quad > 0 {
            format!(
                "Catalogue up to date — restored {} hashes to local pipeline lists.",
                added_used + added_quad
            )
        } else {
            format!(
                "Pipeline catalogue is already up to date ({} hashes).",
                status.catalog_total_count
            )
        };
        return PipelineSyncResult {
            outcome: "not_modified".to_owned(),
            added_used,
            added_quad,
            message: msg,
            status,
        };
    }

    if !resp.status().is_success() {
        let code = resp.status();
        let status = status_from_state(&state);
        return PipelineSyncResult {
            outcome: "error".to_owned(),
            added_used: 0,
            added_quad: 0,
            message: format!("Pipeline catalogue returned HTTP {code}."),
            status,
        };
    }

    let next_etag = resp
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let catalog: CatalogPayload = match resp.json().await {
        Ok(c) => c,
        Err(e) => {
            let status = status_from_state(&state);
            return PipelineSyncResult {
                outcome: "error".to_owned(),
                added_used: 0,
                added_quad: 0,
                message: format!("Invalid pipeline catalogue JSON: {e}"),
                status,
            };
        }
    };

    let default_entry = catalog.titles.get("default");
    let valid_used = default_entry
        .map(|t| filter_valid_hashes(&t.used))
        .unwrap_or_default();
    let valid_quad = default_entry
        .map(|t| filter_valid_hashes(&t.quad))
        .unwrap_or_default();

    let pipelines_dir = cache_dir.join("pipelines");
    let added_used = match merge_hash_file_atomic(&pipelines_dir.join("used-pipelines.txt"), &valid_used) {
        Ok((_, added)) => added,
        Err(e) => {
            let status = status_from_state(&state);
            return PipelineSyncResult {
                outcome: "error".to_owned(),
                added_used: 0,
                added_quad: 0,
                message: format!("Failed merging used-pipelines.txt: {e:#}"),
                status,
            };
        }
    };
    let added_quad = match merge_hash_file_atomic(&pipelines_dir.join("quad-pipelines.txt"), &valid_quad) {
        Ok((_, added)) => added,
        Err(e) => {
            let status = status_from_state(&state);
            return PipelineSyncResult {
                outcome: "error".to_owned(),
                added_used,
                added_quad: 0,
                message: format!("Failed merging quad-pipelines.txt: {e:#}"),
                status,
            };
        }
    };

    state.schema_version = catalog.schema.max(1);
    if let Some(etag) = next_etag {
        state.etag = Some(etag);
    }
    state.last_sync_at = Some(now);
    state.catalog_used = valid_used;
    state.catalog_quad = valid_quad;
    let _ = save_sync_state_to(state_path, &state);

    let status = status_from_state(&state);
    let total_added = added_used + added_quad;
    let message = if total_added > 0 {
        format!(
            "Synced {} catalogue hashes (+{} new added to local cache).",
            status.catalog_total_count, total_added
        )
    } else {
        format!(
            "Pipeline catalogue synced ({} hashes; local lists already up to date).",
            status.catalog_total_count
        )
    };
    PipelineSyncResult {
        outcome: "updated".to_owned(),
        added_used,
        added_quad,
        status,
        message,
    }
}

/// Non-blocking pre-launch sync wrapper: enforces a hard 5-second ceiling and never fails launch.
pub async fn sync_before_launch_non_blocking(cfg: &LauncherConfig) {
    let cache_dir = crate::doctor::resolve_active_cache_dir(cfg);
    let state_path = pipeline_sync_state_path();
    let _ = tokio::time::timeout(
        Duration::from_secs(PIPELINE_HTTP_TIMEOUT_SECS),
        sync_pipeline_catalog(&cache_dir, &state_path, false),
    )
    .await;
}

/// Asynchronously contributes unseen local pipeline hashes after a clean MiniXS exit.
/// Strictly opt-in (`effective_share_pipeline_hashes`), 5s timeout, silently ignores errors / 429.
pub async fn contribute_delta_after_clean_exit(cfg: &LauncherConfig) {
    if !effective_share_pipeline_hashes(cfg) {
        return;
    }
    let install_id = cfg.telemetry_install_id.trim();
    if install_id.is_empty() {
        return;
    }

    let cache_dir = crate::doctor::resolve_active_cache_dir(cfg);
    let state_path = pipeline_sync_state_path();
    let mut state = load_sync_state_from(&state_path);
    let now = now_unix_secs();

    let pipelines_dir = cache_dir.join("pipelines");
    let local_used = read_local_hash_file(&pipelines_dir.join("used-pipelines.txt"));
    let local_quad = read_local_hash_file(&pipelines_dir.join("quad-pipelines.txt"));

    let Some((delta_used, delta_quad)) =
        compute_contribution_delta(&local_used, &local_quad, &state, now)
    else {
        return;
    };

    let Ok(client) = build_http_client() else {
        return;
    };

    let body = ContributePayload {
        install_id,
        title_id: "default",
        used: &delta_used,
        quad: &delta_quad,
    };

    let Ok(resp) = client.post(PIPELINE_CONTRIBUTE_URL).json(&body).send().await else {
        return;
    };

    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let header_retry = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok());
        let body_retry = resp
            .json::<RateLimitBody>()
            .await
            .ok()
            .and_then(|b| b.retry_after);
        let wait_secs = body_retry
            .or(header_retry)
            .unwrap_or(DEFAULT_RATE_LIMIT_RETRY_SECS);
        state.retry_after_until = Some(now.saturating_add(wait_secs));
        let _ = save_sync_state_to(&state_path, &state);
        return;
    }

    if resp.status().is_success() {
        state.last_upload_at = Some(now);
        state.retry_after_until = None;
        // Record uploaded hashes into our catalog snapshot so they aren't re-uploaded.
        let mut merged_used: BTreeSet<String> = state.catalog_used.iter().cloned().collect();
        merged_used.extend(delta_used);
        state.catalog_used = merged_used.into_iter().collect();

        let mut merged_quad: BTreeSet<String> = state.catalog_quad.iter().cloned().collect();
        merged_quad.extend(delta_quad);
        state.catalog_quad = merged_quad.into_iter().collect();

        let _ = save_sync_state_to(&state_path, &state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_hash(seed: u32) -> String {
        format!("{seed:032x}")
    }

    #[test]
    fn strict_32_char_lowercase_hex_filter_rejects_invalid_entries() {
        let valid_a = "0123456789abcdef0123456789abcdef";
        let valid_b = "fedcba9876543210fedcba9876543210";
        let inputs = vec![
            valid_a,
            valid_b,
            valid_a,                              // duplicate
            "0123456789ABCDEF0123456789ABCDEF",   // uppercase rejected
            "0123456789abcdef",                   // too short
            "0123456789abcdef0123456789abcdef00", // too long
            "0123456789abcdef0123456789abcdeg",   // non-hex char 'g'
            " 0123456789abcdef0123456789abcdef ", // leading/trailing whitespace
            "C:\\Users\\Alice\\secret.bin",       // arbitrary path
            "",
        ];
        let filtered = filter_valid_hashes(inputs);
        assert_eq!(filtered, vec![valid_a.to_owned(), valid_b.to_owned()]);
    }

    #[test]
    fn set_union_merge_preserves_local_hashes_deduplicates_and_writes_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("pipelines").join("used-pipelines.txt");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();

        let local_only = mk_hash(1);
        let shared = mk_hash(2);
        let remote_only = mk_hash(3);
        std::fs::write(&target, format!("{local_only}\n{shared}\nnot-a-hash\n")).unwrap();

        let incoming = vec![shared.clone(), remote_only.clone(), "INVALID".to_owned()];
        let (total, added) = merge_hash_file_atomic(&target, &incoming).unwrap();
        assert_eq!(total, 3);
        assert_eq!(added, 1);

        let contents = std::fs::read_to_string(&target).unwrap();
        assert!(contents.ends_with('\n'));
        let lines: Vec<&str> = contents.lines().collect();
        assert_eq!(lines, vec![local_only.as_str(), shared.as_str(), remote_only.as_str()]);

        // Verify no leftover temp files remain in pipelines/
        let leftovers: Vec<_> = std::fs::read_dir(target.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty());

        // Second identical merge adds 0
        let (total2, added2) = merge_hash_file_atomic(&target, &incoming).unwrap();
        assert_eq!(total2, 3);
        assert_eq!(added2, 0);
    }

    #[test]
    fn delta_computation_excludes_catalog_respects_threshold_cooldown_and_cap() {
        let now = 2_000_000_u64;
        let state = PipelineSyncState {
            schema_version: 1,
            etag: Some("\"abc\"".to_owned()),
            last_sync_at: Some(now - 60),
            last_upload_at: None,
            retry_after_until: None,
            catalog_used: vec![mk_hash(1), mk_hash(2)],
            catalog_quad: vec![mk_hash(100)],
        };

        // 1. Below minimum threshold (< 5 unseen hashes) -> None
        let mut local_used: BTreeSet<String> = [mk_hash(1), mk_hash(2), mk_hash(3), mk_hash(4)]
            .into_iter()
            .collect();
        let mut local_quad: BTreeSet<String> = [mk_hash(100), mk_hash(101)].into_iter().collect();
        assert!(compute_contribution_delta(&local_used, &local_quad, &state, now).is_none());

        // 2. Reaching >= 5 unseen hashes -> returns strictly unseen delta
        local_used.insert(mk_hash(5));
        local_used.insert(mk_hash(6));
        let (du, dq) = compute_contribution_delta(&local_used, &local_quad, &state, now).unwrap();
        assert_eq!(du, vec![mk_hash(3), mk_hash(4), mk_hash(5), mk_hash(6)]);
        assert_eq!(dq, vec![mk_hash(101)]);

        // 3. Respects 24h cooldown
        let mut recent_upload = state.clone();
        recent_upload.last_upload_at = Some(now - (CONTRIBUTE_COOLDOWN_SECS - 60));
        assert!(compute_contribution_delta(&local_used, &local_quad, &recent_upload, now).is_none());

        // Past 24h cooldown -> allowed again
        recent_upload.last_upload_at = Some(now - CONTRIBUTE_COOLDOWN_SECS);
        assert!(compute_contribution_delta(&local_used, &local_quad, &recent_upload, now).is_some());

        // 4. Respects saved 429 retry_after_until
        let mut rate_limited = state.clone();
        rate_limited.retry_after_until = Some(now + 3600);
        assert!(compute_contribution_delta(&local_used, &local_quad, &rate_limited, now).is_none());

        // 5. Caps combined POST to CONTRIBUTE_MAX_HASHES_PER_POST (3500)
        let huge_used: BTreeSet<String> = (10..4500).map(mk_hash).collect();
        local_quad.extend((5000..6200).map(mk_hash));
        let (cu, cq) = compute_contribution_delta(&huge_used, &local_quad, &state, now).unwrap();
        assert_eq!(cu.len() + cq.len(), CONTRIBUTE_MAX_HASHES_PER_POST);
    }

    #[test]
    fn download_throttle_and_opt_in_default_rules() {
        let now = 5_000_000_u64;
        let empty = PipelineSyncState::default();
        assert!(should_download_catalog(&empty, now, false));

        let fresh = PipelineSyncState {
            etag: Some("\"v1\"".to_owned()),
            last_sync_at: Some(now - 3600),
            ..Default::default()
        };
        assert!(!should_download_catalog(&fresh, now, false));
        assert!(should_download_catalog(&fresh, now, true));
        assert!(should_download_catalog(&fresh, now + DOWNLOAD_SYNC_INTERVAL_SECS, false));

        // Opt-in default follows telemetry_opt_in unless explicitly overridden
        let mut cfg = LauncherConfig::default();
        cfg.telemetry_opt_in = Some(true);
        assert!(effective_share_pipeline_hashes(&cfg));
        cfg.telemetry_opt_in = Some(false);
        assert!(!effective_share_pipeline_hashes(&cfg));
        cfg.share_pipeline_hashes = Some(true);
        assert!(effective_share_pipeline_hashes(&cfg));
        cfg.telemetry_opt_in = Some(true);
        cfg.share_pipeline_hashes = Some(false);
        assert!(!effective_share_pipeline_hashes(&cfg));
    }

    #[test]
    fn atomic_write_refuses_parent_traversal() {
        // Built from components so the `..` is a real parent step on Windows and Linux alike.
        let bad = std::env::temp_dir().join("sub").join("..").join("outside.txt");
        assert!(write_file_atomic(&bad, "0123456789abcdef0123456789abcdef\n").is_err());
    }
}
