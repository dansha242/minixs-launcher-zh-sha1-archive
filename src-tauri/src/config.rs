use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EnvOverride {
    pub key: String,
    pub value: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct LaunchSettings {
    /// `"series-s"` or `"series-x"`
    pub console_profile: String,
    /// Series X output preset: `"1440"`, `"1080to1440"`, or `"4k"`
    pub resolution: String,
    /// Series S scene height: `"1080"`, `"720"`, `"626"`, or `"540"`
    pub series_s_res: String,
    /// `"dlss"`, `"fsr"`, or `"off"`
    pub upscaler: String,
    /// `"dlaa"`, `"quality"`, `"balanced"`, `"performance"`, or `"off"`
    pub dlss_mode: String,
    /// `"off"`, `"auto"`, `"2x"`, `"3x"`, `"4x"`
    pub frame_gen: String,
    /// `"auto"`, `"dlss"`, or `"fsr"`
    pub frame_gen_type: String,
    /// Passes `--framegen-ready` so frame generation can be toggled in the F1 menu.
    pub frame_gen_ready: bool,
    /// Enables ray tracing switches (`BVH_BUILDER=1`, `RAYS=1`, etc.).
    pub ray_tracing: bool,
    /// Starts in fullscreen (`FULLSCREEN=1`).
    pub fullscreen: bool,
    /// Shows the F3 stats overlay on start (`OVERLAY=1`).
    pub stats_overlay: bool,
    /// Max FPS cap (`1000` = uncapped).
    pub fps_limit: u32,
    /// Runs `preload` before launching (`--preload`).
    pub preload_before_launch: bool,
    /// GPU crash breadcrumb diagnostics: `"off"`, `"light"`, or `"full"`.
    pub dred_mode: String,
    /// Runtime log verbosity: `"info"`, `"debug"`, or `"trace"`.
    pub log_level: String,
    /// Optional GPU adapter filter name/index (`None` = auto).
    pub gpu_adapter: Option<String>,
    /// Skip intro video playback (`SKIP_BINK=1`).
    pub skip_intro: bool,
    /// Enable mouse and keyboard input bindings (`MNK=1`).
    pub mouse_keyboard: bool,
    /// Environment switch prefix: `"auto"` (matches detected runtime), `"VICTORY_"`, or `"MINIVI_"`.
    pub env_prefix: String,
    /// Extra user-defined `VICTORY_*` or `MINIVI_*` overrides passed via `--set KEY=VALUE`.
    pub extra_vars: Vec<EnvOverride>,
}

impl Default for LaunchSettings {
    fn default() -> Self {
        Self {
            console_profile: "series-x".to_owned(),
            resolution: "1440".to_owned(),
            series_s_res: "720".to_owned(),
            upscaler: "dlss".to_owned(),
            dlss_mode: "quality".to_owned(),
            frame_gen: "off".to_owned(),
            frame_gen_type: "auto".to_owned(),
            frame_gen_ready: false,
            ray_tracing: false,
            fullscreen: false,
            stats_overlay: false,
            fps_limit: 1000,
            preload_before_launch: false,
            dred_mode: "off".to_owned(),
            log_level: "info".to_owned(),
            gpu_adapter: None,
            skip_intro: false,
            mouse_keyboard: false,
            env_prefix: "auto".to_owned(),
            extra_vars: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub settings: LaunchSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledBuild {
    pub id: String,
    pub name: String,
    pub version: String,
    pub exe_path: String,
    pub source: String, // "source" | "local"
    pub sha256: String,
    pub installed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    pub title_dir: Option<String>,
    pub active_build_id: Option<String>,
    pub builds: Vec<InstalledBuild>,
    pub launch_settings: LaunchSettings,
    pub active_profile_id: String,
    pub profiles: Vec<LaunchProfile>,
    pub auto_settings_applied: bool,
    pub theme: String,
    pub custom_redactions: Vec<String>,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            title_dir: None,
            active_build_id: None,
            builds: Vec::new(),
            launch_settings: LaunchSettings::default(),
            active_profile_id: "default".to_owned(),
            profiles: vec![LaunchProfile {
                id: "default".to_owned(),
                name: "Auto-Detected Default".to_owned(),
                description: "Tuned automatically for your GPU and VRAM tier.".to_owned(),
                settings: LaunchSettings::default(),
            }],
            auto_settings_applied: false,
            theme: "dark".to_owned(),
            custom_redactions: Vec::new(),
        }
    }
}

impl LauncherConfig {
    pub fn active_build(&self) -> Option<&InstalledBuild> {
        let id = self.active_build_id.as_deref()?;
        self.builds.iter().find(|b| b.id == id)
    }

    pub fn title_exe_path(&self) -> Option<PathBuf> {
        let dir = self.title_dir.as_deref()?;
        Some(PathBuf::from(dir).join("game_scarlett_master.exe"))
    }
}

/// Returns `%LOCALAPPDATA%\minivi-launcher` (or temp fallback).
pub fn launcher_data_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("MINIVI_LAUNCHER_HOME") {
        if !override_dir.trim().is_empty() {
            return PathBuf::from(override_dir);
        }
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("minivi-launcher")
}

/// Returns all candidate MiniVI/Victory runtime home directories in priority order
/// so the launcher seamlessly supports both the current `victory` naming and upcoming `minivi` rename.
pub fn runtime_home_candidates(active_exe: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for env_key in ["MINIVI_HOME", "VICTORY_HOME"] {
        if let Ok(val) = std::env::var(env_key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if !dirs.contains(&p) {
                    dirs.push(p);
                }
            }
        }
    }

    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);

    let exe_is_minivi = active_exe
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.to_ascii_lowercase().contains("minivi"));

    let minivi_dir = base.join("minivi");
    let victory_dir = base.join("victory");

    if exe_is_minivi || (minivi_dir.is_dir() && !victory_dir.is_dir()) {
        if !dirs.contains(&minivi_dir) {
            dirs.push(minivi_dir);
        }
        if !dirs.contains(&victory_dir) {
            dirs.push(victory_dir);
        }
    } else {
        if !dirs.contains(&victory_dir) {
            dirs.push(victory_dir);
        }
        if !dirs.contains(&minivi_dir) {
            dirs.push(minivi_dir);
        }
    }

    dirs
}

/// Returns the primary active runtime home directory (`%LOCALAPPDATA%\minivi` or `%LOCALAPPDATA%\victory`).
pub fn victory_home_dir() -> PathBuf {
    primary_runtime_home(None)
}

pub fn primary_runtime_home(active_exe: Option<&Path>) -> PathBuf {
    let candidates = runtime_home_candidates(active_exe);
    candidates
        .iter()
        .find(|d| d.is_dir())
        .cloned()
        .or_else(|| candidates.into_iter().next())
        .unwrap_or_else(|| std::env::temp_dir().join("victory"))
}

/// Resolves the effective env-var prefix (`"VICTORY_"` or `"MINIVI_"`).
pub fn effective_env_prefix(settings: &LaunchSettings, runtime_home: &Path) -> &'static str {
    match settings.env_prefix.as_str() {
        "MINIVI_" | "minivi" => "MINIVI_",
        "VICTORY_" | "victory" => "VICTORY_",
        _ => {
            // Auto-detect: if minivi-settings.txt exists and contains MINIVI_ keys, use MINIVI_,
            // otherwise default to VICTORY_ (current upstream MiniVI switch prefix).
            let minivi_settings = runtime_home.join("minivi-settings.txt");
            if let Ok(content) = std::fs::read_to_string(&minivi_settings) {
                if content.contains("MINIVI_") {
                    return "MINIVI_";
                }
            }
            "VICTORY_"
        }
    }
}

pub fn config_file_path() -> PathBuf {
    launcher_data_dir().join("config.json")
}

pub fn load_config_from(path: &Path) -> LauncherConfig {
    let mut cfg = std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<LauncherConfig>(&raw).ok())
        .unwrap_or_default();
    if cfg.profiles.is_empty() {
        cfg.profiles.push(LaunchProfile {
            id: "default".to_owned(),
            name: "Auto-Detected Default".to_owned(),
            description: "Tuned automatically for your GPU and VRAM tier.".to_owned(),
            settings: cfg.launch_settings.clone(),
        });
        cfg.active_profile_id = "default".to_owned();
    }
    cfg
}

pub fn save_config_to(path: &Path, cfg: &LauncherConfig) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(cfg)?;
    std::fs::write(path, json).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

/// Computes SHA-256 hex digest of a file on disk.
pub fn file_sha256(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Translates `LaunchSettings` into exact `play` CLI arguments (`victory play` / `minivi play`).
pub fn build_play_args(title_exe: &Path, settings: &LaunchSettings) -> Vec<String> {
    build_play_args_with_prefix(title_exe, settings, "VICTORY_")
}

pub fn build_play_args_with_prefix(
    title_exe: &Path,
    settings: &LaunchSettings,
    prefix: &str,
) -> Vec<String> {
    let mut args = vec![
        "play".to_owned(),
        title_exe.to_string_lossy().into_owned(),
    ];

    if settings.console_profile == "series-s" {
        args.push("--series-s".to_owned());
    } else {
        args.push("--res".to_owned());
        args.push(settings.resolution.clone());
    }

    let effective_dlss = match settings.upscaler.as_str() {
        "dlss" => {
            if matches!(
                settings.dlss_mode.as_str(),
                "dlaa" | "quality" | "balanced" | "performance"
            ) {
                settings.dlss_mode.as_str()
            } else {
                "quality"
            }
        }
        _ => "off",
    };
    args.push("--dlss".to_owned());
    args.push(effective_dlss.to_owned());

    let fg_multiplier: Option<u32> = match settings.frame_gen.as_str() {
        "auto" | "2x" => Some(2),
        "3x" => Some(3),
        "4x" => Some(4),
        "5x" => Some(5),
        "6x" => Some(6),
        _ => None,
    };
    if let Some(mult) = fg_multiplier {
        args.push("--framegen".to_owned());
        args.push(mult.to_string());
    } else if settings.frame_gen_ready {
        args.push("--framegen-ready".to_owned());
    }

    let fg_type = match settings.frame_gen_type.as_str() {
        "dlss" | "fsr" | "auto" => settings.frame_gen_type.as_str(),
        _ => "auto",
    };
    args.push("--fg-type".to_owned());
    args.push(fg_type.to_owned());

    let fps = settings.fps_limit.clamp(1, 1000);
    args.push("--fps".to_owned());
    args.push(fps.to_string());

    if settings.preload_before_launch {
        args.push("--preload".to_owned());
    }

    let mut push_set = |name: &str, val: &str| {
        args.push("--set".to_owned());
        args.push(format!("{prefix}{name}={val}"));
    };

    if settings.upscaler == "fsr" {
        push_set("UPSCALER", "6");
    }

    if settings.ray_tracing {
        push_set("BVH_BUILDER", "1");
        push_set("RAYS", "1");
        push_set("FIRSTLANE_OWN", "1");
        push_set("AMBIENT_RT", "0.5,2.0,0.8");
    }

    if settings.fullscreen {
        push_set("FULLSCREEN", "1");
    }

    if settings.stats_overlay {
        push_set("OVERLAY", "1");
    }

    if matches!(settings.dred_mode.as_str(), "light" | "full") {
        push_set("D3D12_DRED", &settings.dred_mode);
    }

    if matches!(settings.log_level.as_str(), "debug" | "trace") {
        push_set("LOG", &settings.log_level);
    }

    if let Some(adapter) = settings.gpu_adapter.as_deref().filter(|s| !s.trim().is_empty()) {
        push_set("ADAPTER", adapter.trim());
    }

    if settings.skip_intro {
        push_set("SKIP_BINK", "1");
    }

    if settings.mouse_keyboard {
        push_set("MNK", "1");
    }

    for ov in &settings.extra_vars {
        let key = ov.key.trim();
        if ov.enabled
            && !key.is_empty()
            && (key.starts_with("VICTORY_") || key.starts_with("MINIVI_"))
        {
            args.push("--set".to_owned());
            args.push(format!("{key}={}", ov.value.trim()));
        }
    }

    args
}

/// Syncs `*_MENU_*` keys in `minivi-settings.txt` / `victory-settings.txt` so previously saved
/// F1 menu preferences do not silently override launcher settings. Unrelated keys are preserved.
pub fn sync_victory_menu_file(runtime_home: &Path, settings: &LaunchSettings) -> Result<()> {
    for (filename, default_prefix) in [
        ("minivi-settings.txt", "MINIVI_"),
        ("victory-settings.txt", "VICTORY_"),
    ] {
        let menu_path = runtime_home.join(filename);
        if !menu_path.is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(&menu_path).unwrap_or_default();
        let file_prefix = if raw.contains("MINIVI_MENU_") {
            "MINIVI_"
        } else if raw.contains("VICTORY_MENU_") {
            "VICTORY_"
        } else {
            default_prefix
        };

        let mut entries: BTreeMap<String, String> = BTreeMap::new();
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                if k.starts_with("VICTORY_") || k.starts_with("MINIVI_") {
                    entries.insert(k.to_owned(), v.trim().to_owned());
                }
            }
        }

        let key = |suffix: &str| format!("{file_prefix}{suffix}");
        entries.insert(
            key("MENU_CONSOLE"),
            if settings.console_profile == "series-s" {
                "series-s".to_owned()
            } else {
                "series-x".to_owned()
            },
        );
        entries.insert(key("MENU_RES"), settings.resolution.clone());
        entries.insert(key("MENU_S_RES"), settings.series_s_res.clone());
        entries.insert(
            key("MENU_DLSS"),
            if settings.upscaler == "dlss" {
                settings.dlss_mode.clone()
            } else {
                "off".to_owned()
            },
        );
        let fg_num = match settings.frame_gen.as_str() {
            "auto" | "2x" => "2",
            "3x" => "3",
            "4x" => "4",
            "5x" => "5",
            "6x" => "6",
            _ => "0",
        };
        entries.insert(key("MENU_FRAMEGEN"), fg_num.to_owned());
        entries.insert(key("MENU_FG_TYPE"), settings.frame_gen_type.clone());
        entries.insert(
            key("MENU_FPS"),
            settings.fps_limit.clamp(1, 1000).to_string(),
        );

        let bvh_key = key("BVH_BUILDER");
        if settings.ray_tracing {
            entries.insert(bvh_key, "1".to_owned());
        } else if entries.contains_key(&bvh_key) {
            entries.insert(bvh_key, String::new());
        }

        let mut content = String::from("# Synced by MiniVI Launcher (F1 menu keys preserved)\r\n");
        for (k, v) in entries {
            content.push_str(&format!("{k}={v}\r\n"));
        }
        std::fs::write(&menu_path, content)
            .with_context(|| format!("updating {}", menu_path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_play_args_matches_cli_and_tester_debug_flags() {
        let mut s = LaunchSettings::default();
        s.console_profile = "series-s".to_owned();
        s.upscaler = "dlss".to_owned();
        s.dlss_mode = "balanced".to_owned();
        s.frame_gen = "2x".to_owned();
        s.frame_gen_type = "auto".to_owned();
        s.ray_tracing = true;
        s.fullscreen = true;
        s.stats_overlay = true;
        s.fps_limit = 60;
        s.dred_mode = "light".to_owned();
        s.log_level = "debug".to_owned();
        s.gpu_adapter = Some("NVIDIA GeForce RTX 4060 Ti".to_owned());
        s.skip_intro = true;
        s.mouse_keyboard = true;
        s.extra_vars.push(EnvOverride {
            key: "MINIVI_CUSTOM_FLAG".to_owned(),
            value: "42".to_owned(),
            enabled: true,
        });
        s.extra_vars.push(EnvOverride {
            key: "VICTORY_DISABLED".to_owned(),
            value: "1".to_owned(),
            enabled: false,
        });

        let args = build_play_args(Path::new(r"D:\Title\game_scarlett_master.exe"), &s);
        assert_eq!(args[0], "play");
        assert!(args.contains(&"--series-s".to_owned()));
        assert!(args.windows(2).any(|w| w == ["--dlss", "balanced"]));
        assert!(args.windows(2).any(|w| w == ["--framegen", "2"]));
        assert!(args.windows(2).any(|w| w == ["--fps", "60"]));
        assert!(args.contains(&"VICTORY_BVH_BUILDER=1".to_owned()));
        assert!(args.contains(&"VICTORY_D3D12_DRED=light".to_owned()));
        assert!(args.contains(&"VICTORY_LOG=debug".to_owned()));
        assert!(args.contains(&"VICTORY_ADAPTER=NVIDIA GeForce RTX 4060 Ti".to_owned()));
        assert!(args.contains(&"VICTORY_SKIP_BINK=1".to_owned()));
        assert!(args.contains(&"VICTORY_MNK=1".to_owned()));
        assert!(args.contains(&"MINIVI_CUSTOM_FLAG=42".to_owned()));
        assert!(!args.iter().any(|a| a.contains("VICTORY_DISABLED")));
    }

    #[test]
    fn sync_victory_menu_preserves_custom_keys_for_both_prefixes() {
        let dir = tempfile::tempdir().unwrap();
        let v_file = dir.path().join("victory-settings.txt");
        std::fs::write(
            &v_file,
            "VICTORY_MENU_CONSOLE=series-s\r\nVICTORY_MNK=1\r\nVICTORY_AMBIENT=0.9\r\n",
        )
        .unwrap();
        let m_file = dir.path().join("minivi-settings.txt");
        std::fs::write(&m_file, "MINIVI_MENU_CONSOLE=series-s\r\nMINIVI_CUSTOM=7\r\n").unwrap();

        let mut s = LaunchSettings::default();
        s.console_profile = "series-x".to_owned();
        s.frame_gen = "2x".to_owned();
        sync_victory_menu_file(dir.path(), &s).unwrap();

        let updated_v = std::fs::read_to_string(&v_file).unwrap();
        assert!(updated_v.contains("VICTORY_MENU_CONSOLE=series-x"));
        assert!(updated_v.contains("VICTORY_MENU_FRAMEGEN=2"));
        assert!(updated_v.contains("VICTORY_MNK=1"));

        let updated_m = std::fs::read_to_string(&m_file).unwrap();
        assert!(updated_m.contains("MINIVI_MENU_CONSOLE=series-x"));
        assert!(updated_m.contains("MINIVI_CUSTOM=7"));
    }
}
