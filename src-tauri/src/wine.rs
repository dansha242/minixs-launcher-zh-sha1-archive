use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunnerKind {
    #[default]
    Auto,
    Wine,
    Umu,
    Proton,
    Custom,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinuxRunnerConfig {
    pub kind: RunnerKind,
    pub command: Option<String>,
    pub prefix: Option<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRunner {
    pub program: PathBuf,
    pub pre_args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub kind: RunnerKind,
}

static ACTIVE_RUNNER: OnceLock<RwLock<LinuxRunnerConfig>> = OnceLock::new();

fn active_runner_lock() -> &'static RwLock<LinuxRunnerConfig> {
    ACTIVE_RUNNER.get_or_init(|| RwLock::new(LinuxRunnerConfig::default()))
}

pub fn set_active_runner(cfg: LinuxRunnerConfig) {
    if let Ok(mut guard) = active_runner_lock().write() {
        *guard = cfg;
    }
}

/// The saved runner settings, with an untouched "Auto" turned into Proton where that applies.
pub fn active_runner() -> LinuxRunnerConfig {
    let saved = active_runner_lock()
        .read()
        .map(|g| g.clone())
        .unwrap_or_default();
    let (Some(home), None) = (std::env::var_os("HOME"), std::env::var_os("WINEPREFIX")) else {
        return saved;
    };
    prefer_proton(saved, Path::new(&home), &which_on_path)
}

/// Plain Wine rarely has what the game needs (DXVK, vkd3d-proton), while Proton brings both. So
/// "Auto" with nothing filled in and no umu-run uses an installed Proton, Experimental first.
fn prefer_proton(
    cfg: LinuxRunnerConfig,
    home: &Path,
    find: &dyn Fn(&str) -> Option<PathBuf>,
) -> LinuxRunnerConfig {
    let filled = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.trim().is_empty());
    if cfg.kind != RunnerKind::Auto
        || filled(&cfg.command)
        || filled(&cfg.prefix)
        || find("umu-run").is_some()
    {
        return cfg;
    }
    let protons: Vec<InstalledRunner> = installed_runners(home, find)
        .into_iter()
        .filter(|r| r.kind == RunnerKind::Proton)
        .collect();
    let Some(pick) = protons
        .iter()
        .find(|r| r.label.contains("Experimental"))
        .or_else(|| protons.last())
    else {
        return cfg;
    };
    LinuxRunnerConfig {
        kind: RunnerKind::Proton,
        command: Some(pick.command.clone()),
        ..cfg
    }
}

/// Looks up `bin` on `PATH` using `std::env::var_os("PATH")`.
pub fn which_on_path(bin: &str) -> Option<PathBuf> {
    let trimmed = bin.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = Path::new(trimmed);
    if candidate.components().count() > 1 {
        return candidate.is_file().then(|| candidate.to_path_buf());
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let full = dir.join(trimmed);
        if full.is_file() {
            return Some(full);
        }
    }
    None
}

/// A Wine, umu-run or Proton install the user can pick in Settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstalledRunner {
    pub label: String,
    pub kind: RunnerKind,
    pub command: String,
}

/// Wine and umu-run on `PATH`, then every Proton in the Steam and umu folders under `home`.
pub fn installed_runners(
    home: &Path,
    find: &dyn Fn(&str) -> Option<PathBuf>,
) -> Vec<InstalledRunner> {
    let mut out: Vec<InstalledRunner> = [
        ("wine", "Wine (system)", RunnerKind::Wine),
        ("umu-run", "umu-run", RunnerKind::Umu),
    ]
    .into_iter()
    .filter_map(|(bin, label, kind)| {
        Some(InstalledRunner {
            label: label.to_owned(),
            kind,
            command: find(bin)?.to_string_lossy().into_owned(),
        })
    })
    .collect();

    let roots = [
        home.join(".local/share/Steam/compatibilitytools.d"),
        home.join(".local/share/Steam/steamapps/common"),
        home.join(".local/share/umu/compatibilitytools"),
        PathBuf::from("/usr/share/steam/compatibilitytools.d"),
    ];
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        let mut found: Vec<InstalledRunner> = entries
            .flatten()
            .filter(|e| e.path().join("proton").is_file())
            .map(|e| InstalledRunner {
                label: e.file_name().to_string_lossy().into_owned(),
                kind: RunnerKind::Proton,
                command: e.path().join("proton").to_string_lossy().into_owned(),
            })
            .collect();
        found.sort_by(|a, b| a.label.cmp(&b.label));
        out.extend(found);
    }
    out
}

/// The AppImage points `PYTHONHOME`, `LD_LIBRARY_PATH` and friends into its own mount. Programs
/// we start must not inherit that (Proton is Python and dies on it). Returns the variables to
/// change: `None` removes one, `Some` keeps only its entries outside the mount.
pub fn appimage_env_fixes(
    appdir: &str,
    vars: impl IntoIterator<Item = (String, String)>,
) -> Vec<(String, Option<String>)> {
    let appdir = appdir.trim_end_matches('/');
    if appdir.is_empty() {
        return Vec::new();
    }
    let inside = format!("{appdir}/");
    vars.into_iter()
        .filter_map(|(key, value)| {
            let parts: Vec<&str> = value.split(':').collect();
            let kept: Vec<&str> = parts
                .iter()
                .copied()
                .filter(|p| *p != appdir && !p.starts_with(&inside))
                .collect();
            if kept.len() == parts.len() {
                return None;
            }
            let rest = kept.join(":");
            Some((key, (!rest.trim_matches(':').is_empty()).then_some(rest)))
        })
        .collect()
}

/// Undoes the AppImage environment on a command about to start a host program. Variables the
/// command already sets explicitly (the user's runner settings) are left alone.
pub fn strip_appimage_env(cmd: &mut std::process::Command) {
    let Ok(appdir) = std::env::var("APPDIR") else {
        return;
    };
    let vars = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)));
    let explicit: Vec<std::ffi::OsString> = cmd.get_envs().map(|(k, _)| k.to_owned()).collect();
    for (key, value) in appimage_env_fixes(&appdir, vars) {
        if explicit.iter().any(|k| k.to_str() == Some(key.as_str())) {
            continue;
        }
        match value {
            Some(v) => cmd.env(key, v),
            None => cmd.env_remove(key),
        };
    }
}

/// Proton installs DXVK and vkd3d-proton into the prefix, but only tells Wine to use them on the
/// verbs that also set the prefix up. We start programs with `runinprefix`, so say it ourselves;
/// without it Wine's own Direct3D loads and no D3D12 device can be made.
///
/// `d3dcompiler_47=n,b` prefers Microsoft's compiler when one sits beside the exe: Wine's own
/// cannot compile some of the runtime's passes, which leaves the scene unlit.
const PROTON_D3D_OVERRIDES: &str =
    "d3d8,d3d9,d3d10core,d3d11,d3d12,d3d12core,dxgi=n;d3dcompiler_47=n,b";

/// Whether the settings select Proton, by kind or by the name of the command.
pub fn is_proton(cfg: &LinuxRunnerConfig) -> bool {
    match cfg.kind {
        RunnerKind::Proton => true,
        RunnerKind::Auto => cfg.command.as_deref().is_some_and(|c| {
            infer_kind_from_binary(Path::new(c.trim()), RunnerKind::Auto) == RunnerKind::Proton
        }),
        _ => false,
    }
}

/// Has Proton create its prefix, so files can be put in it before the game's first start.
/// Does nothing for other runners or an existing prefix.
pub fn create_missing_proton_prefix(
    cfg: &LinuxRunnerConfig,
    find: &dyn Fn(&str) -> Option<PathBuf>,
) -> Result<(), String> {
    let resolved = resolve_runner(cfg, find)?;
    let Some(prefix) = effective_prefix(cfg) else {
        return Ok(());
    };
    if resolved.kind != RunnerKind::Proton || wine_root(&prefix).is_some() {
        return Ok(());
    }
    std::fs::create_dir_all(&prefix)
        .map_err(|e| format!("Could not create {}: {e}", prefix.display()))?;
    let mut cmd = std::process::Command::new(&resolved.program);
    cmd.args(["getcompatpath", "/"])
        .envs(resolved.env.iter().map(|(k, v)| (k, v)));
    strip_appimage_env(&mut cmd);
    let output = cmd
        .output()
        .map_err(|e| format!("Could not start Proton: {e}"))?;
    if wine_root(&prefix).is_some() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = stderr.lines().collect();
    Err(format!(
        "Proton could not create a prefix in {}: {}",
        prefix.display(),
        lines[lines.len().saturating_sub(5)..].join(" | ")
    ))
}

fn effective_prefix_with_env(
    cfg: &LinuxRunnerConfig,
    wineprefix_env: Option<&str>,
    home_env: Option<&str>,
) -> Option<PathBuf> {
    if let Some(p) = cfg
        .prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(PathBuf::from(p));
    }
    if is_proton(cfg) {
        // Proton keeps its prefix in a folder of its own; `~/.wine` is not one.
        return Some(crate::config::launcher_data_dir().join("proton-prefix"));
    }
    if let Some(p) = wineprefix_env.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(p));
    }
    if let Some(h) = home_env.map(str::trim).filter(|s| !s.is_empty()) {
        let default_wine = Path::new(h).join(".wine");
        if default_wine.is_dir() {
            return Some(default_wine);
        }
    }
    None
}

/// `cfg.prefix` -> `$WINEPREFIX` -> `~/.wine` (if it exists).
pub fn effective_prefix(cfg: &LinuxRunnerConfig) -> Option<PathBuf> {
    let wineprefix = std::env::var("WINEPREFIX").ok();
    let home = std::env::var("HOME").ok();
    effective_prefix_with_env(cfg, wineprefix.as_deref(), home.as_deref())
}

fn resolve_named_binary(
    name: &str,
    find: &dyn Fn(&str) -> Option<PathBuf>,
) -> Result<PathBuf, String> {
    if let Some(found) = find(name) {
        return Ok(found);
    }
    let path = Path::new(name);
    if path.is_absolute() && path.is_file() {
        return Ok(path.to_path_buf());
    }
    Err(format!(
        "Runner binary '{name}' was not found. Install it or set a valid runner in Settings."
    ))
}

fn infer_kind_from_binary(program: &Path, fallback: RunnerKind) -> RunnerKind {
    let base = program
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if base == "umu-run" || base.starts_with("umu-run.") {
        RunnerKind::Umu
    } else if base == "proton" {
        RunnerKind::Proton
    } else if base == "wine" || base == "wine64" {
        RunnerKind::Wine
    } else {
        fallback
    }
}

/// Resolves the Wine-family runner binary, pre-args, and environment variables.
/// `find` looks a binary up on PATH (injected for tests).
pub fn resolve_runner(
    cfg: &LinuxRunnerConfig,
    find: &dyn Fn(&str) -> Option<PathBuf>,
) -> Result<ResolvedRunner, String> {
    let cmd_override = cfg
        .command
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (program, kind) = match cfg.kind {
        RunnerKind::Auto => {
            if let Some(cmd) = cmd_override {
                let prog = resolve_named_binary(cmd, find)?;
                let inferred = infer_kind_from_binary(&prog, RunnerKind::Auto);
                (prog, inferred)
            } else if let Some(umu) = find("umu-run") {
                (umu, RunnerKind::Umu)
            } else if let Some(wine) = find("wine") {
                (wine, RunnerKind::Wine)
            } else {
                return Err(
                    "No Wine runner found. Install umu-launcher or wine, or set a runner in Settings."
                        .to_owned(),
                );
            }
        }
        RunnerKind::Wine => {
            let cmd = cmd_override.unwrap_or("wine");
            (resolve_named_binary(cmd, find)?, RunnerKind::Wine)
        }
        RunnerKind::Umu => {
            let cmd = cmd_override.unwrap_or("umu-run");
            (resolve_named_binary(cmd, find)?, RunnerKind::Umu)
        }
        RunnerKind::Proton => {
            let cmd = cmd_override.unwrap_or("proton");
            (resolve_named_binary(cmd, find)?, RunnerKind::Proton)
        }
        RunnerKind::Custom => {
            let cmd = cmd_override.ok_or_else(|| {
                "Custom runner selected, but no command is configured in Settings.".to_owned()
            })?;
            (resolve_named_binary(cmd, find)?, RunnerKind::Custom)
        }
    };

    let pre_args = if kind == RunnerKind::Proton {
        vec!["runinprefix".to_owned()]
    } else {
        Vec::new()
    };

    let mut env = Vec::new();
    if let Some(prefix_path) = effective_prefix(cfg) {
        let prefix_str = prefix_path.to_string_lossy().into_owned();
        if kind == RunnerKind::Proton {
            env.push(("STEAM_COMPAT_DATA_PATH".to_owned(), prefix_str));
            env.push(("WINEDLLOVERRIDES".to_owned(), PROTON_D3D_OVERRIDES.to_owned()));
            // Proton reads this unconditionally when it creates a prefix.
            if let Some(home) = std::env::var_os("HOME") {
                let home = PathBuf::from(home);
                let linked = home.join(".steam").join("steam");
                let steam_dir = if linked.is_dir() {
                    linked
                } else {
                    home.join(".local").join("share").join("Steam")
                };
                env.push((
                    "STEAM_COMPAT_CLIENT_INSTALL_PATH".to_owned(),
                    steam_dir.to_string_lossy().into_owned(),
                ));
            }
        } else {
            env.push(("WINEPREFIX".to_owned(), prefix_str));
        }
    }

    for (k, v) in &cfg.env {
        let key = k.trim();
        if !key.is_empty() {
            env.push((key.to_owned(), v.clone()));
        }
    }

    Ok(ResolvedRunner {
        program,
        pre_args,
        env,
        kind,
    })
}

/// `<prefix>` or `<prefix>/pfx`, whichever contains `drive_c`.
pub fn wine_root(prefix: &Path) -> Option<PathBuf> {
    if prefix.join("drive_c").is_dir() {
        return Some(prefix.to_path_buf());
    }
    let pfx = prefix.join("pfx");
    if pfx.join("drive_c").is_dir() {
        return Some(pfx);
    }
    None
}

/// `<root>/drive_c/users/<user>/AppData/Local`; `<user>` = the single dir that is not `Public`;
/// if several, prefer `steamuser`, then `$USER`.
pub fn prefix_local_appdata(root: &Path) -> Option<PathBuf> {
    let users_dir = root.join("drive_c").join("users");
    let entries = std::fs::read_dir(&users_dir).ok()?;
    let mut candidates: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| !name.eq_ignore_ascii_case("Public"))
        .collect();
    if candidates.is_empty() {
        return None;
    }
    candidates.sort();

    let chosen = if candidates.len() == 1 {
        candidates.into_iter().next()?
    } else if let Some(steamuser) = candidates
        .iter()
        .find(|n| n.eq_ignore_ascii_case("steamuser"))
        .cloned()
    {
        steamuser
    } else if let Some(cur_user) = std::env::var("USER")
        .ok()
        .map(|u| u.trim().to_owned())
        .filter(|u| !u.is_empty())
        .and_then(|u| candidates.iter().find(|n| *n == &u).cloned())
    {
        cur_user
    } else {
        candidates.into_iter().next()?
    };

    Some(
        users_dir
            .join(chosen)
            .join("AppData")
            .join("Local"),
    )
}

/// Convenience helper returning `<local appdata>` for `cfg` when a valid Wine prefix exists.
pub fn resolve_local_appdata(cfg: &LinuxRunnerConfig) -> Option<PathBuf> {
    let prefix = effective_prefix(cfg)?;
    let root = wine_root(&prefix)?;
    prefix_local_appdata(&root)
}

/// `"/home/a/b c"` -> `r"Z:\home\a\b c"`. Anything not starting with `'/'` is returned unchanged.
pub fn to_wine_path(host: &str) -> String {
    if !host.starts_with('/') {
        return host.to_owned();
    }
    format!("Z:{}", host.replace('/', "\\"))
}

/// Key starts with `VICTORY_`/`LARP_`/`MINIVI_`/`MINIXS_` and ends with `_DIR`/`_HOME`/`_PATH`
/// (ASCII case-insensitive).
pub fn is_path_env_key(key: &str) -> bool {
    let upper = key.trim().to_ascii_uppercase();
    let has_prefix = upper.starts_with("VICTORY_")
        || upper.starts_with("LARP_")
        || upper.starts_with("MINIVI_")
        || upper.starts_with("MINIXS_");
    let has_suffix =
        upper.ends_with("_DIR") || upper.ends_with("_HOME") || upper.ends_with("_PATH");
    has_prefix && has_suffix
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_runners_lists_path_binaries_and_proton_folders() {
        let home = tempfile::tempdir().unwrap();
        let tools = home.path().join(".local/share/Steam/compatibilitytools.d");
        std::fs::create_dir_all(tools.join("GE-Proton-test")).unwrap();
        std::fs::write(tools.join("GE-Proton-test/proton"), "").unwrap();
        std::fs::create_dir_all(tools.join("not-a-proton")).unwrap();

        let found = installed_runners(home.path(), &|bin| {
            (bin == "wine").then(|| PathBuf::from("/usr/bin/wine"))
        });
        // The system-wide Steam folder may add more entries, so only check ours.
        assert_eq!(found[0].kind, RunnerKind::Wine);
        assert_eq!(found[1].label, "GE-Proton-test");
        assert_eq!(found[1].kind, RunnerKind::Proton);
        assert!(found.iter().all(|r| r.label != "not-a-proton" && r.kind != RunnerKind::Umu));
    }

    #[test]
    fn appimage_paths_are_removed_from_child_env() {
        let var = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        let fixes = appimage_env_fixes(
            "/tmp/.mount_X",
            [
                var("PYTHONHOME", "/tmp/.mount_X/usr/"),
                var("LD_LIBRARY_PATH", "/tmp/.mount_X/usr/lib:/opt/lib:"),
                var("HOME", "/home/a"),
                var("OTHER", "/tmp/.mount_XY/lib"),
            ],
        );
        assert_eq!(
            fixes,
            vec![
                ("PYTHONHOME".to_owned(), None),
                ("LD_LIBRARY_PATH".to_owned(), Some("/opt/lib:".to_owned())),
            ]
        );
        assert!(appimage_env_fixes("", [var("A", "/x")]).is_empty());
    }

    #[test]
    fn auto_prefers_umu_then_wine() {
        let cfg = LinuxRunnerConfig::default();

        let both = resolve_runner(&cfg, &|bin| match bin {
            "umu-run" => Some(PathBuf::from("/usr/bin/umu-run")),
            "wine" => Some(PathBuf::from("/usr/bin/wine")),
            _ => None,
        })
        .unwrap();
        assert!(both.program.ends_with("umu-run"));
        assert_eq!(both.kind, RunnerKind::Umu);

        let only_wine = resolve_runner(&cfg, &|bin| match bin {
            "wine" => Some(PathBuf::from("/usr/bin/wine")),
            _ => None,
        })
        .unwrap();
        assert!(only_wine.program.ends_with("wine"));
        assert_eq!(only_wine.kind, RunnerKind::Wine);

        let err = resolve_runner(&cfg, &|_| None).unwrap_err();
        assert_eq!(
            err,
            "No Wine runner found. Install umu-launcher or wine, or set a runner in Settings."
        );
    }

    #[test]
    fn proton_uses_run_and_compat_env() {
        let cfg = LinuxRunnerConfig {
            kind: RunnerKind::Proton,
            command: Some("/opt/proton/proton".to_owned()),
            prefix: Some("/p".to_owned()),
            env: Vec::new(),
        };
        let resolved = resolve_runner(&cfg, &|bin| {
            (bin == "/opt/proton/proton").then(|| PathBuf::from(bin))
        })
        .unwrap();
        assert_eq!(resolved.pre_args, vec!["runinprefix".to_owned()]);
        assert!(resolved
            .env
            .contains(&("STEAM_COMPAT_DATA_PATH".to_owned(), "/p".to_owned())));
        assert!(!resolved.env.iter().any(|(k, _)| k == "WINEPREFIX"));
        assert!(resolved
            .env
            .iter()
            .any(|(k, v)| k == "WINEDLLOVERRIDES" && v.contains("d3d12,d3d12core,dxgi=n")));
    }

    #[test]
    fn wine_sets_wineprefix_and_user_env_wins() {
        let cfg = LinuxRunnerConfig {
            kind: RunnerKind::Wine,
            command: None,
            prefix: Some("/p".to_owned()),
            env: vec![("WINEPREFIX".to_owned(), "/q".to_owned())],
        };
        let resolved = resolve_runner(&cfg, &|bin| {
            (bin == "wine").then(|| PathBuf::from("/usr/bin/wine"))
        })
        .unwrap();
        let last_wp = resolved
            .env
            .iter()
            .rev()
            .find(|(k, _)| k == "WINEPREFIX")
            .map(|(_, v)| v.as_str());
        assert_eq!(last_wp, Some("/q"));
    }

    #[test]
    fn custom_without_command_errors() {
        let cfg = LinuxRunnerConfig {
            kind: RunnerKind::Custom,
            command: None,
            prefix: None,
            env: Vec::new(),
        };
        assert!(resolve_runner(&cfg, &|_| Some(PathBuf::from("/bin/true"))).is_err());

        let blank_cmd = LinuxRunnerConfig {
            kind: RunnerKind::Custom,
            command: Some("   ".to_owned()),
            ..Default::default()
        };
        assert!(resolve_runner(&blank_cmd, &|_| Some(PathBuf::from("/bin/true"))).is_err());
    }

    #[test]
    fn missing_named_binary_errors_with_name() {
        let cfg = LinuxRunnerConfig {
            kind: RunnerKind::Wine,
            command: Some("wine-ge-custom".to_owned()),
            prefix: None,
            env: Vec::new(),
        };
        let err = resolve_runner(&cfg, &|_| None).unwrap_err();
        assert!(err.contains("wine-ge-custom"), "got: {err}");
    }

    #[test]
    fn wine_root_finds_plain_and_pfx() {
        let plain = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(plain.path().join("drive_c")).unwrap();
        assert_eq!(wine_root(plain.path()), Some(plain.path().to_path_buf()));

        let proton_pfx = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(proton_pfx.path().join("pfx").join("drive_c")).unwrap();
        assert_eq!(
            wine_root(proton_pfx.path()),
            Some(proton_pfx.path().join("pfx"))
        );
    }

    #[test]
    fn wine_root_none_without_drive_c() {
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(wine_root(empty.path()), None);
    }

    #[test]
    fn local_appdata_single_user() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("drive_c/users/Public")).unwrap();
        std::fs::create_dir_all(root.path().join("drive_c/users/arthur")).unwrap();
        assert_eq!(
            prefix_local_appdata(root.path()),
            Some(root.path().join("drive_c/users/arthur/AppData/Local"))
        );
    }

    #[test]
    fn local_appdata_prefers_steamuser() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("drive_c/users/Public")).unwrap();
        std::fs::create_dir_all(root.path().join("drive_c/users/steamuser")).unwrap();
        std::fs::create_dir_all(root.path().join("drive_c/users/bob")).unwrap();
        assert_eq!(
            prefix_local_appdata(root.path()),
            Some(root.path().join("drive_c/users/steamuser/AppData/Local"))
        );
    }

    #[test]
    fn to_wine_path_cases() {
        assert_eq!(to_wine_path("/home/a/b c/ü"), r"Z:\home\a\b c\ü");
        assert_eq!(to_wine_path(r"C:\x"), r"C:\x");
        assert_eq!(to_wine_path("relative"), "relative");
    }

    #[test]
    fn path_env_keys() {
        assert!(is_path_env_key("VICTORY_CACHE_DIR"));
        assert!(is_path_env_key("larp_data_dir"));
        assert!(is_path_env_key("MINIXS_HOME"));
        assert!(!is_path_env_key("LARP_HDR"));
        assert!(!is_path_env_key("PATH"));
    }

    #[test]
    fn untouched_auto_uses_an_installed_proton_unless_umu_is_there() {
        let home = tempfile::tempdir().unwrap();
        let common = home.path().join(".local/share/Steam/steamapps/common");
        for name in ["Proton - Experimental", "Proton 9.0"] {
            std::fs::create_dir_all(common.join(name)).unwrap();
            std::fs::write(common.join(name).join("proton"), "").unwrap();
        }
        let auto = LinuxRunnerConfig::default();
        let picked = prefer_proton(auto.clone(), home.path(), &|_| None);
        assert_eq!(picked.kind, RunnerKind::Proton);
        assert!(Path::new(&picked.command.unwrap()).ends_with("Proton - Experimental/proton"));

        let umu = |bin: &str| (bin == "umu-run").then(|| PathBuf::from("/usr/bin/umu-run"));
        assert_eq!(prefer_proton(auto.clone(), home.path(), &umu), auto);

        let own_prefix = LinuxRunnerConfig {
            prefix: Some("/games/prefix".to_owned()),
            ..auto
        };
        assert_eq!(prefer_proton(own_prefix.clone(), home.path(), &|_| None), own_prefix);
    }
}
