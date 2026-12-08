use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModEntry {
    pub id: String,
    pub file_name: String,
    pub display_name: String,
    pub ext: String, // "dll" | "asi"
    pub enabled: bool,
    pub path: String,
    pub size_bytes: u64,
    pub source: String, // "global" | "build" | "parent"
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModsState {
    pub active_mods_dir: String,
    pub build_mods_dir: Option<String>,
    pub mods: Vec<ModEntry>,
    pub winmm_proxy_path: Option<String>,
    pub winmm_proxy_disabled_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AddModResult {
    pub status: String, // "copied" | "exists"
    pub file_name: String,
    pub target_path: String,
    pub state: ModsState,
}

/// Returns the primary persistent MiniXS v2.1.0+ `mods\` directory (`%LOCALAPPDATA%\larp\mods`),
/// matching `apps/larp/src/mods.rs` so installed mods survive MiniXS build updates.
pub fn global_mods_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let trimmed = local.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("larp").join("mods");
        }
    }
    #[cfg(not(windows))]
    if let Some(local) = crate::wine::resolve_local_appdata(&crate::wine::active_runner()) {
        return local.join("larp").join("mods");
    }
    crate::config::victory_home_dir().join("mods")
}

/// Returns `<exe-dir>\mods` beside the active `MiniXS.exe` if available.
pub fn exe_mods_dir(build_exe: Option<&Path>) -> Option<PathBuf> {
    build_exe.and_then(|p| p.parent()).map(|d| d.join("mods"))
}

/// Returns `<exe-dir>\..\mods` (`<larp-root>\mods`) if it already exists on disk.
pub fn existing_parent_mods_dir(build_exe: Option<&Path>) -> Option<PathBuf> {
    let dir = build_exe
        .and_then(|p| p.parent())
        .and_then(|d| d.parent())
        .map(|p| p.join("mods"))?;
    dir.is_dir().then_some(dir)
}

/// Returns `Some(<exe-dir>\winmm.dll)` when a `winmm.dll` proxy sits beside the active `MiniXS.exe`.
/// Windows and MiniXS delay-load this proxy even when `LARP_NO_MODS=1` is set, so PortWatch Lab
/// runs must warn and prevent/bypass it.
pub fn detect_winmm_proxy(build_exe: Option<&Path>) -> Option<PathBuf> {
    let candidate = build_exe.and_then(|p| p.parent()).map(|d| d.join("winmm.dll"))?;
    candidate.is_file().then_some(candidate)
}

/// Returns `Some(<exe-dir>\winmm.dll.disabled)` when a previously disabled `winmm.dll` proxy
/// exists beside the active `MiniXS.exe`.
pub fn detect_disabled_winmm_proxy(build_exe: Option<&Path>) -> Option<PathBuf> {
    let candidate = build_exe
        .and_then(|p| p.parent())
        .map(|d| d.join("winmm.dll.disabled"))?;
    candidate.is_file().then_some(candidate)
}

/// Classifies a filename inside a `mods\` folder as `(display_name, ext, enabled)`.
/// Matches `.dll`, `.asi`, `.dll.disabled`, and `.asi.disabled` (case-insensitive).
pub fn classify_mod_filename(file_name: &str) -> Option<(String, &'static str, bool)> {
    let trimmed = file_name.trim();
    if trimmed.is_empty() || trimmed.contains('\\') || trimmed.contains('/') {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (stem_len, ext, enabled) = if lower.ends_with(".dll.disabled") {
        (trimmed.len() - ".dll.disabled".len(), "dll", false)
    } else if lower.ends_with(".asi.disabled") {
        (trimmed.len() - ".asi.disabled".len(), "asi", false)
    } else if lower.ends_with(".dll") {
        (trimmed.len() - ".dll".len(), "dll", true)
    } else if lower.ends_with(".asi") {
        (trimmed.len() - ".asi".len(), "asi", true)
    } else {
        return None;
    };
    let display = trimmed[..stem_len].trim();
    if display.is_empty() {
        return None;
    }
    Some((display.to_owned(), ext, enabled))
}

fn canonical_or_normalized(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Returns `true` if `path` is a symlink or (on Windows) an NTFS junction / reparse point.
pub fn is_symlink_or_reparse_point(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

/// Returns `true` if the raw path contains any `..` (`ParentDir`) traversal component.
pub fn has_parent_traversal(path: &Path) -> bool {
    path.components()
        .any(|c| matches!(c, Component::ParentDir))
}

fn normalized_cmp_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    stripped.trim_end_matches('\\').to_ascii_lowercase()
}

/// Validates that a canonical directory is genuinely a dedicated `mods` folder and NEVER a drive
/// root, game install root, OS/Program Files directory, user profile root, Desktop/Documents, or
/// browser profile directory (Chrome / Edge / Firefox / Brave / Opera).
pub fn is_safe_mods_dir(canon_dir: &Path) -> bool {
    if !canon_dir.is_dir() || is_symlink_or_reparse_point(canon_dir) {
        return false;
    }
    // Must have leaf directory name strictly equal to "mods" (case-insensitive).
    let Some(leaf) = canon_dir.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if !leaf.eq_ignore_ascii_case("mods") {
        return false;
    }
    // Require at least depth 2 below drive/filesystem root (rejects `C:\`, `C:\mods`, `/mods`).
    let Some(parent) = canon_dir.parent() else {
        return false;
    };
    if parent.parent().is_none() {
        return false;
    }
    // Never operate on a game install root directory.
    if canon_dir.join("MicrosoftGame.Config").is_file()
        || canon_dir.join("MicrosoftGame.config").is_file()
    {
        return false;
    }

    let norm = normalized_cmp_path(canon_dir);

    // Block OS / system / browser data trees unconditionally.
    const BLOCKED_SUBSTRINGS: [&str; 9] = [
        r"\google\chrome",
        r"\microsoft\edge",
        r"\mozilla\firefox",
        r"\bravesoftware\",
        r"\opera software\",
        r"\vivaldi\",
        r"\windows\",
        r"\program files",
        r"\programdata\",
    ];
    if BLOCKED_SUBSTRINGS.iter().any(|bad| norm.contains(bad)) {
        return false;
    }

    // Block exact equality with sensitive user folders (`%LOCALAPPDATA%`, `%APPDATA%`,
    // `%USERPROFILE%`, Desktop, Documents).
    for env_key in ["LOCALAPPDATA", "APPDATA", "USERPROFILE"] {
        if let Ok(val) = std::env::var(env_key) {
            let trimmed = val.trim();
            if trimmed.is_empty() {
                continue;
            }
            let base = PathBuf::from(trimmed);
            let candidates = if env_key == "USERPROFILE" {
                vec![
                    base.clone(),
                    base.join("Desktop"),
                    base.join("Documents"),
                    base.join("Downloads"),
                ]
            } else {
                vec![base]
            };
            for blocked in candidates {
                let b_norm = normalized_cmp_path(&canonical_or_normalized(&blocked));
                if !b_norm.is_empty() && norm == b_norm {
                    return false;
                }
            }
        }
    }

    true
}

/// Strictly resolves and verifies that `path` is a regular `.dll` / `.asi` (or `.disabled`) file
/// living directly inside one of `allowed_dirs` with:
/// - zero `..` traversal components,
/// - zero symlinks or Windows NTFS junctions (neither the file nor its parent/allowed `mods\` dir),
/// - strict `std::fs::canonicalize` equality (no uncanonicalized fallback),
/// - `is_safe_mods_dir` validation on the resolved `mods\` directory.
///
/// Returns `(canon_mods_dir, verified_canonical_file_path, file_name)`.
fn resolve_verified_mod_target(
    path: &Path,
    allowed_dirs: &[PathBuf],
) -> Result<(PathBuf, PathBuf, String)> {
    if has_parent_traversal(path) {
        bail!("Refusing path containing '..' parent directory traversal.");
    }
    let meta = std::fs::symlink_metadata(path)
        .with_context(|| format!("Mod file not found on disk: {}", path.display()))?;
    if is_symlink_or_reparse_point(path) {
        bail!("Refusing to modify or remove symlink/junction target.");
    }
    if !meta.file_type().is_file() {
        bail!("Refusing to modify or remove non-regular file or directory.");
    }

    let Some(parent) = path.parent() else {
        bail!("Invalid mod path.");
    };
    if is_symlink_or_reparse_point(parent) {
        bail!("Refusing to operate inside a symlinked or junctioned directory.");
    }

    let canon_file = std::fs::canonicalize(path)
        .with_context(|| format!("Failed to resolve canonical path for {}", path.display()))?;
    let canon_parent = std::fs::canonicalize(parent)
        .with_context(|| format!("Failed to resolve canonical parent for {}", path.display()))?;

    if canon_file.parent() != Some(canon_parent.as_path()) {
        bail!("Resolved file parent does not match expected mods directory.");
    }
    if !is_safe_mods_dir(&canon_parent) {
        bail!("Refusing to modify or remove file outside a verified MiniXS mods directory.");
    }

    let mut matched_allowed: Option<PathBuf> = None;
    for dir in allowed_dirs {
        if !dir.is_dir() || is_symlink_or_reparse_point(dir) {
            continue;
        }
        let Ok(canon_dir) = std::fs::canonicalize(dir) else {
            continue;
        };
        if is_safe_mods_dir(&canon_dir) && canon_dir == canon_parent {
            matched_allowed = Some(canon_dir);
            break;
        }
    }
    let Some(canon_mods_dir) = matched_allowed else {
        bail!("Refusing to modify or remove file outside the active MiniXS mods directory.");
    };

    let file_name = canon_file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| anyhow::anyhow!("Invalid mod filename."))?;
    if classify_mod_filename(&file_name).is_none() {
        bail!("Only .dll and .asi mod files can be modified or removed.");
    }

    let safe_target = canon_mods_dir.join(&file_name);
    if safe_target != canon_file || is_symlink_or_reparse_point(&safe_target) {
        bail!("Refusing mismatched or symlinked mod target.");
    }

    Ok((canon_mods_dir, safe_target, file_name))
}

/// Lists all `.dll` / `.asi` mods (both enabled and `.disabled`) across the active MiniXS `mods\`
/// directories, along with any `winmm.dll` proxy beside the active `MiniXS.exe`.
pub fn list_mods_in_dirs(global_dir: &Path, build_exe: Option<&Path>) -> ModsState {
    let build_mods = exe_mods_dir(build_exe);
    let parent_mods = existing_parent_mods_dir(build_exe);

    let mut scan_dirs: Vec<(PathBuf, &'static str)> = vec![(global_dir.to_path_buf(), "global")];
    if let Some(ref bd) = build_mods {
        scan_dirs.push((bd.clone(), "build"));
    }
    if let Some(ref pd) = parent_mods {
        scan_dirs.push((pd.clone(), "parent"));
    }

    let mut seen_dirs: HashSet<String> = HashSet::new();
    let mut mods: Vec<ModEntry> = Vec::new();

    for (dir, source) in scan_dirs {
        if is_symlink_or_reparse_point(&dir) {
            continue;
        }
        let Ok(canon_dir) = std::fs::canonicalize(&dir) else {
            continue;
        };
        if !is_safe_mods_dir(&canon_dir) {
            continue;
        }
        let dir_key = canon_dir.to_string_lossy().to_ascii_lowercase();
        if !seen_dirs.insert(dir_key) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if is_symlink_or_reparse_point(&path) || !path.is_file() {
                continue;
            }
            let Some(file_name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            let Some((display_name, ext, enabled)) = classify_mod_filename(&file_name) else {
                continue;
            };
            let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let path_str = path.to_string_lossy().into_owned();
            mods.push(ModEntry {
                id: path_str.to_ascii_lowercase(),
                file_name,
                display_name,
                ext: ext.to_owned(),
                enabled,
                path: path_str,
                size_bytes,
                source: source.to_owned(),
            });
        }
    }

    mods.sort_by(|a, b| {
        a.display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase())
            .then_with(|| {
                a.file_name
                    .to_ascii_lowercase()
                    .cmp(&b.file_name.to_ascii_lowercase())
            })
    });

    ModsState {
        active_mods_dir: global_dir.to_string_lossy().into_owned(),
        build_mods_dir: build_mods.map(|p| p.to_string_lossy().into_owned()),
        mods,
        winmm_proxy_path: detect_winmm_proxy(build_exe)
            .map(|p| p.to_string_lossy().into_owned()),
        winmm_proxy_disabled_path: detect_disabled_winmm_proxy(build_exe)
            .map(|p| p.to_string_lossy().into_owned()),
    }
}

/// Returns all allowed `mods\` directories for safe toggle validation.
pub fn allowed_mods_dirs(global_dir: &Path, build_exe: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = vec![global_dir.to_path_buf()];
    if let Some(bd) = exe_mods_dir(build_exe) {
        dirs.push(bd);
    }
    if let Some(pd) = existing_parent_mods_dir(build_exe) {
        dirs.push(pd);
    }
    dirs
}

/// Safely enables or disables a mod file by renaming `.dll` <-> `.dll.disabled` or
/// `.asi` <-> `.asi.disabled`. Never deletes files and strictly refuses symlinks, junctions,
/// `..` traversal, or any path outside verified `allowed_dirs`.
pub fn toggle_mod_file(path: &Path, enable: bool, allowed_dirs: &[PathBuf]) -> Result<PathBuf> {
    let (canon_mods_dir, safe_target, file_name) =
        resolve_verified_mod_target(path, allowed_dirs)?;

    let Some((_, _, currently_enabled)) = classify_mod_filename(&file_name) else {
        bail!("Only .dll and .asi mod files can be toggled.");
    };

    if currently_enabled == enable {
        return Ok(path.to_path_buf());
    }

    let target_name = if enable {
        // Strip trailing ".disabled" (preserving original filename case).
        let stripped_len = file_name.len().saturating_sub(".disabled".len());
        file_name[..stripped_len].to_owned()
    } else {
        format!("{file_name}.disabled")
    };

    let target_path = canon_mods_dir.join(&target_name);
    if target_path.exists() || is_symlink_or_reparse_point(&target_path) {
        bail!(
            "Cannot rename {} to {} because a file with that name already exists.",
            file_name,
            target_name
        );
    }

    std::fs::rename(&safe_target, &target_path).with_context(|| {
        format!(
            "renaming mod {} -> {}",
            safe_target.display(),
            target_path.display()
        )
    })?;
    Ok(path.parent().unwrap_or(&canon_mods_dir).join(&target_name))
}

/// Safely renames a `winmm.dll` proxy beside `MiniXS.exe` to/from `winmm.dll.disabled` without
/// deleting it.
pub fn toggle_winmm_proxy(build_exe: &Path, enable: bool) -> Result<Option<PathBuf>> {
    let Some(exe_dir) = build_exe.parent() else {
        bail!("Active build executable has no parent directory.");
    };
    let active = exe_dir.join("winmm.dll");
    let disabled = exe_dir.join("winmm.dll.disabled");

    if enable {
        if active.is_file() {
            return Ok(Some(active));
        }
        if !disabled.is_file() {
            return Ok(None);
        }
        std::fs::rename(&disabled, &active).with_context(|| {
            format!(
                "restoring {} -> {}",
                disabled.display(),
                active.display()
            )
        })?;
        Ok(Some(active))
    } else {
        if !active.is_file() {
            return Ok(disabled.is_file().then_some(disabled));
        }
        if disabled.exists() {
            bail!(
                "Cannot disable winmm.dll because {} already exists. Rename or move one of them manually.",
                disabled.display()
            );
        }
        std::fs::rename(&active, &disabled).with_context(|| {
            format!(
                "disabling {} -> {}",
                active.display(),
                disabled.display()
            )
        })?;
        Ok(Some(disabled))
    }
}

/// Safely copies a user-selected `.dll` or `.asi` file into `active_mods_dir`.
/// Refuses to overwrite an existing file with the same name unless `overwrite == true`,
/// returning `status: "exists"` so the UI can prompt for explicit confirmation first.
pub fn add_mod_file_into(
    source_path: &Path,
    active_mods_dir: &Path,
    build_exe: Option<&Path>,
    overwrite: bool,
) -> Result<AddModResult> {
    if !source_path.is_file() {
        bail!("Selected mod file not found: {}", source_path.display());
    }
    let file_name = source_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| anyhow::anyhow!("Invalid mod filename."))?;

    let Some((_, _, is_active_ext)) = classify_mod_filename(&file_name) else {
        bail!("Only .dll and .asi mod files can be added.");
    };
    if !is_active_ext {
        bail!("Please select an active .dll or .asi file (not a .disabled file).");
    }

    std::fs::create_dir_all(active_mods_dir)
        .with_context(|| format!("creating mods directory {}", active_mods_dir.display()))?;

    let target_path = active_mods_dir.join(&file_name);
    let disabled_sibling = active_mods_dir.join(format!("{file_name}.disabled"));

    if target_path.exists()
        && canonical_or_normalized(source_path) == canonical_or_normalized(&target_path)
    {
        return Ok(AddModResult {
            status: "copied".to_owned(),
            file_name,
            target_path: target_path.to_string_lossy().into_owned(),
            state: list_mods_in_dirs(active_mods_dir, build_exe),
        });
    }

    if !overwrite && (target_path.exists() || disabled_sibling.exists()) {
        let existing_display = if target_path.exists() {
            target_path.to_string_lossy().into_owned()
        } else {
            disabled_sibling.to_string_lossy().into_owned()
        };
        return Ok(AddModResult {
            status: "exists".to_owned(),
            file_name,
            target_path: existing_display,
            state: list_mods_in_dirs(active_mods_dir, build_exe),
        });
    }

    std::fs::copy(source_path, &target_path).with_context(|| {
        format!(
            "copying mod {} -> {}",
            source_path.display(),
            target_path.display()
        )
    })?;

    Ok(AddModResult {
        status: "copied".to_owned(),
        file_name,
        target_path: target_path.to_string_lossy().into_owned(),
        state: list_mods_in_dirs(active_mods_dir, build_exe),
    })
}

/// Safely removes a single `.dll` / `.asi` (or `.disabled`) mod file strictly inside verified
/// `allowed_dirs`. Refuses `..` traversal, symlinks/junctions, non-`mods` folders, system/browser
/// directories, and non-mod extensions. Never calls `remove_dir_all`.
pub fn remove_mod_file(path: &Path, allowed_dirs: &[PathBuf]) -> Result<()> {
    let (_canon_mods_dir, safe_target, _file_name) =
        resolve_verified_mod_target(path, allowed_dirs)?;
    std::fs::remove_file(&safe_target)
        .with_context(|| format!("removing mod {}", safe_target.display()))?;
    Ok(())
}

/// Bulk enables or disables all discovered mods across the active MiniXS `mods\` directories.
pub fn set_all_mods_enabled_in_dirs(
    global_dir: &Path,
    build_exe: Option<&Path>,
    enable: bool,
) -> Result<ModsState> {
    let current = list_mods_in_dirs(global_dir, build_exe);
    let allowed = allowed_mods_dirs(global_dir, build_exe);
    let mut first_err: Option<anyhow::Error> = None;
    for entry in current.mods {
        if entry.enabled == enable {
            continue;
        }
        if let Err(e) = toggle_mod_file(Path::new(&entry.path), enable, &allowed) {
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }
    if let Some(err) = first_err {
        return Err(err);
    }
    Ok(list_mods_in_dirs(global_dir, build_exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "minivi-mods-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn classify_mod_filenames_handles_dll_asi_and_disabled() {
        assert_eq!(
            classify_mod_filename("VISE.asi"),
            Some(("VISE".to_owned(), "asi", true))
        );
        assert_eq!(
            classify_mod_filename("SHVI.DLL.disabled"),
            Some(("SHVI".to_owned(), "dll", false))
        );
        assert_eq!(
            classify_mod_filename("MyMod.asi.DISABLED"),
            Some(("MyMod".to_owned(), "asi", false))
        );
        assert_eq!(classify_mod_filename("readme.txt"), None);
        assert_eq!(classify_mod_filename(".dll"), None);
        assert_eq!(classify_mod_filename("..\\evil.dll"), None);
    }

    #[test]
    fn list_and_toggle_mods_renames_safely_without_deleting() {
        let root = temp_test_dir("toggle");
        let global_mods = root.join("global").join("mods");
        let build_dir = root.join("build");
        std::fs::create_dir_all(&global_mods).unwrap();
        std::fs::create_dir_all(&build_dir).unwrap();
        let fake_exe = build_dir.join("MiniXS.exe");
        std::fs::write(&fake_exe, b"exe").unwrap();

        let dll_path = global_mods.join("SampleMod.dll");
        let asi_path = global_mods.join("HookLoader.asi");
        let ignored = global_mods.join("notes.txt");
        std::fs::write(&dll_path, b"dll-bytes").unwrap();
        std::fs::write(&asi_path, b"asi-bytes").unwrap();
        std::fs::write(&ignored, b"ignore-me").unwrap();

        let initial = list_mods_in_dirs(&global_mods, Some(&fake_exe));
        assert_eq!(initial.mods.len(), 2);
        assert!(initial.mods.iter().all(|m| m.enabled));
        assert!(initial.winmm_proxy_path.is_none());

        let allowed = allowed_mods_dirs(&global_mods, Some(&fake_exe));

        // Disable .dll -> .dll.disabled
        let disabled_dll = toggle_mod_file(&dll_path, false, &allowed).unwrap();
        assert_eq!(disabled_dll, global_mods.join("SampleMod.dll.disabled"));
        assert!(!dll_path.exists());
        assert_eq!(std::fs::read(&disabled_dll).unwrap(), b"dll-bytes");

        // Disable .asi -> .asi.disabled
        let disabled_asi = toggle_mod_file(&asi_path, false, &allowed).unwrap();
        assert_eq!(disabled_asi, global_mods.join("HookLoader.asi.disabled"));
        assert_eq!(std::fs::read(&disabled_asi).unwrap(), b"asi-bytes");

        let after_disable = list_mods_in_dirs(&global_mods, Some(&fake_exe));
        assert_eq!(after_disable.mods.len(), 2);
        assert!(after_disable.mods.iter().all(|m| !m.enabled));

        // Re-enable .dll.disabled -> .dll
        let reenabled = toggle_mod_file(&disabled_dll, true, &allowed).unwrap();
        assert_eq!(reenabled, dll_path);
        assert_eq!(std::fs::read(&reenabled).unwrap(), b"dll-bytes");

        // Reject path traversal / outside directory
        let outside = root.join("outside.dll");
        std::fs::write(&outside, b"nope").unwrap();
        assert!(toggle_mod_file(&outside, false, &allowed).is_err());

        // Refuse overwrite on collision
        std::fs::write(global_mods.join("SampleMod.dll.disabled"), b"existing").unwrap();
        assert!(toggle_mod_file(&dll_path, false, &allowed).is_err());
        assert_eq!(std::fs::read(&dll_path).unwrap(), b"dll-bytes");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detect_and_toggle_winmm_proxy_beside_exe() {
        let root = temp_test_dir("winmm");
        let build_dir = root.join("build");
        std::fs::create_dir_all(&build_dir).unwrap();
        let fake_exe = build_dir.join("MiniXS.exe");
        std::fs::write(&fake_exe, b"exe").unwrap();
        let proxy = build_dir.join("winmm.dll");
        std::fs::write(&proxy, b"proxy-dll").unwrap();

        assert_eq!(detect_winmm_proxy(Some(&fake_exe)), Some(proxy.clone()));
        assert!(detect_disabled_winmm_proxy(Some(&fake_exe)).is_none());

        let disabled = toggle_winmm_proxy(&fake_exe, false).unwrap().unwrap();
        assert_eq!(disabled, build_dir.join("winmm.dll.disabled"));
        assert!(detect_winmm_proxy(Some(&fake_exe)).is_none());
        assert_eq!(
            detect_disabled_winmm_proxy(Some(&fake_exe)),
            Some(disabled.clone())
        );

        let restored = toggle_winmm_proxy(&fake_exe, true).unwrap().unwrap();
        assert_eq!(restored, proxy);
        assert_eq!(std::fs::read(&restored).unwrap(), b"proxy-dll");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn add_remove_and_bulk_toggle_mods_safely() {
        let root = temp_test_dir("add_remove");
        let global_mods = root.join("global").join("mods");
        let downloads = root.join("downloads");
        std::fs::create_dir_all(&downloads).unwrap();

        let src_asi = downloads.join("VISE.asi");
        let src_dll = downloads.join("SHVI.dll");
        let src_txt = downloads.join("readme.txt");
        std::fs::write(&src_asi, b"asi-v1").unwrap();
        std::fs::write(&src_dll, b"dll-v1").unwrap();
        std::fs::write(&src_txt, b"nope").unwrap();

        // Reject non-dll/asi
        assert!(add_mod_file_into(&src_txt, &global_mods, None, false).is_err());

        // Copy first time succeeds
        let r1 = add_mod_file_into(&src_asi, &global_mods, None, false).unwrap();
        assert_eq!(r1.status, "copied");
        assert_eq!(r1.state.mods.len(), 1);
        assert_eq!(std::fs::read(global_mods.join("VISE.asi")).unwrap(), b"asi-v1");

        // Second copy without overwrite refuses to clobber and returns status = "exists"
        std::fs::write(&src_asi, b"asi-v2").unwrap();
        let r2 = add_mod_file_into(&src_asi, &global_mods, None, false).unwrap();
        assert_eq!(r2.status, "exists");
        assert_eq!(std::fs::read(global_mods.join("VISE.asi")).unwrap(), b"asi-v1");

        // Copy with overwrite = true replaces cleanly
        let r3 = add_mod_file_into(&src_asi, &global_mods, None, true).unwrap();
        assert_eq!(r3.status, "copied");
        assert_eq!(std::fs::read(global_mods.join("VISE.asi")).unwrap(), b"asi-v2");

        // Add second mod and bulk disable / enable all
        add_mod_file_into(&src_dll, &global_mods, None, false).unwrap();
        let all_off = set_all_mods_enabled_in_dirs(&global_mods, None, false).unwrap();
        assert_eq!(all_off.mods.len(), 2);
        assert!(all_off.mods.iter().all(|m| !m.enabled));
        let all_on = set_all_mods_enabled_in_dirs(&global_mods, None, true).unwrap();
        assert!(all_on.mods.iter().all(|m| m.enabled));

        // Safe remove: rejects outside file, removes mod inside allowed dir
        let allowed = allowed_mods_dirs(&global_mods, None);
        assert!(remove_mod_file(&src_asi, &allowed).is_err());
        remove_mod_file(&global_mods.join("SHVI.dll"), &allowed).unwrap();
        assert!(!global_mods.join("SHVI.dll").exists());
        assert_eq!(list_mods_in_dirs(&global_mods, None).mods.len(), 1);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn remove_mod_blocks_traversal_browser_appdata_and_non_mods_paths() {
        let root = temp_test_dir("hardened_delete");
        let larp_mods = root.join("larp").join("mods");
        std::fs::create_dir_all(&larp_mods).unwrap();
        let valid_mod = larp_mods.join("SafeMod.dll");
        std::fs::write(&valid_mod, b"dll").unwrap();

        let outside_dll = root.join("larp").join("outside.dll");
        std::fs::write(&outside_dll, b"keep-me").unwrap();

        let sub_dir = larp_mods.join("sub");
        std::fs::create_dir_all(&sub_dir).unwrap();

        let allowed = allowed_mods_dirs(&larp_mods, None);

        // 1. Rejects `..` parent traversal even if it resolves to an outside file OR back into mods
        let traversal_out = larp_mods.join("..").join("outside.dll");
        assert!(remove_mod_file(&traversal_out, &allowed).is_err());
        assert!(outside_dll.exists());
        let traversal_in = sub_dir.join("..").join("SafeMod.dll");
        assert!(remove_mod_file(&traversal_in, &allowed).is_err());
        assert!(valid_mod.exists());

        // 2. Rejects non-mod files & subdirectories inside the mods folder
        let bookmarks_like = larp_mods.join("Bookmarks");
        let ini_like = larp_mods.join("config.txt");
        std::fs::write(&bookmarks_like, b"{}").unwrap();
        std::fs::write(&ini_like, b"k=v").unwrap();
        assert!(remove_mod_file(&bookmarks_like, &allowed).is_err());
        assert!(remove_mod_file(&ini_like, &allowed).is_err());
        assert!(remove_mod_file(&sub_dir, &allowed).is_err());
        assert!(bookmarks_like.exists());
        assert!(ini_like.exists());
        assert!(sub_dir.is_dir());

        // 3. Rejects Chrome / browser profile trees even if explicitly passed in `allowed_dirs`
        let fake_chrome_mods = root
            .join("Google")
            .join("Chrome")
            .join("User Data")
            .join("Default")
            .join("mods");
        std::fs::create_dir_all(&fake_chrome_mods).unwrap();
        let chrome_dll = fake_chrome_mods.join("Sneaky.dll");
        let chrome_bookmarks = root
            .join("Google")
            .join("Chrome")
            .join("User Data")
            .join("Default")
            .join("Bookmarks");
        std::fs::write(&chrome_dll, b"x").unwrap();
        std::fs::write(&chrome_bookmarks, b"bookmarks-json").unwrap();
        assert!(!is_safe_mods_dir(&std::fs::canonicalize(&fake_chrome_mods).unwrap()));
        assert!(remove_mod_file(&chrome_dll, &[fake_chrome_mods.clone()]).is_err());
        assert!(remove_mod_file(&chrome_bookmarks, &[fake_chrome_mods]).is_err());
        assert!(chrome_dll.exists());
        assert!(chrome_bookmarks.exists());

        // 4. Rejects non-`mods` directory name and game install root (`MicrosoftGame.Config`)
        let wrong_dir = root.join("not_mods");
        std::fs::create_dir_all(&wrong_dir).unwrap();
        let wrong_dll = wrong_dir.join("Other.dll");
        std::fs::write(&wrong_dll, b"x").unwrap();
        assert!(remove_mod_file(&wrong_dll, &[wrong_dir]).is_err());
        assert!(wrong_dll.exists());

        let fake_game_mods = root.join("game_root").join("mods");
        std::fs::create_dir_all(&fake_game_mods).unwrap();
        std::fs::write(fake_game_mods.join("MicrosoftGame.Config"), b"<Game/>").unwrap();
        let game_dll = fake_game_mods.join("Game.dll");
        std::fs::write(&game_dll, b"x").unwrap();
        assert!(remove_mod_file(&game_dll, &[fake_game_mods]).is_err());
        assert!(game_dll.exists());

        // 5. Rejects `%LOCALAPPDATA%` / root directories in `is_safe_mods_dir`
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let p = PathBuf::from(local);
            if p.is_dir() {
                assert!(!is_safe_mods_dir(&canonical_or_normalized(&p)));
            }
        }
        #[cfg(windows)]
        {
            assert!(!is_safe_mods_dir(Path::new(r"C:\")));
        }

        // 6. Legitimate mod removal inside verified `larp\mods` succeeds and leaves siblings intact
        remove_mod_file(&valid_mod, &allowed).unwrap();
        assert!(!valid_mod.exists());
        assert!(bookmarks_like.exists());
        assert!(outside_dll.exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
