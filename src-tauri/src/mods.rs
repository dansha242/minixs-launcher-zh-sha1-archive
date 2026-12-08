use std::collections::HashSet;
use std::path::{Path, PathBuf};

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

/// Returns the primary persistent MiniXS v2.1.0+ `mods\` directory (`%LOCALAPPDATA%\larp\mods`),
/// matching `apps/larp/src/mods.rs` so installed mods survive MiniXS build updates.
pub fn global_mods_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let trimmed = local.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("larp").join("mods");
        }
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
        let dir_key = canonical_or_normalized(&dir)
            .to_string_lossy()
            .to_ascii_lowercase();
        if !seen_dirs.insert(dir_key) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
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
/// `.asi` <-> `.asi.disabled`. Never deletes files and rejects paths outside `allowed_dirs`.
pub fn toggle_mod_file(path: &Path, enable: bool, allowed_dirs: &[PathBuf]) -> Result<PathBuf> {
    if !path.is_file() {
        bail!("Mod file not found on disk: {}", path.display());
    }
    let Some(parent) = path.parent() else {
        bail!("Invalid mod path.");
    };
    let canon_parent = canonical_or_normalized(parent);
    let in_allowed_dir = allowed_dirs
        .iter()
        .any(|d| canonical_or_normalized(d) == canon_parent);
    if !in_allowed_dir {
        bail!("Refusing to modify file outside the active MiniXS mods directory.");
    }

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| anyhow::anyhow!("Invalid mod filename."))?;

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

    let target_path = parent.join(&target_name);
    if target_path.exists() {
        bail!(
            "Cannot rename {} to {} because a file with that name already exists.",
            file_name,
            target_name
        );
    }

    std::fs::rename(path, &target_path).with_context(|| {
        format!(
            "renaming mod {} -> {}",
            path.display(),
            target_path.display()
        )
    })?;
    Ok(target_path)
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
        let global_mods = root.join("global_mods");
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
}
