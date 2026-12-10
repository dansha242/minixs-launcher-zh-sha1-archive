//! Interactive `controls.ini` parser, lossless writer, keyboard layout presets (QWERTY / AZERTY /
//! QWERTZ), and Standard / Standard FPS (`modern` / `classic`) presets for MiniXS Mouse & Keyboard
//! input. Reads and writes `<data_dir>/<title_id>/controls.ini` directly (default title ID
//! `7952987A`) while preserving comments and unrelated keys (`sensitivity`, `invert_y`, etc.).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{resolve_data_dir, LaunchSettings};

pub const DEFAULT_TITLE_ID: &str = "7952987A";
pub const CONTROLS_INI_FILENAME: &str = "controls.ini";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ControlsIniState {
    pub path: String,
    pub exists: bool,
    /// `"modern"` (Standard), `"classic"` (Standard FPS), or `"custom"`.
    pub profile: String,
    /// `"auto"` (physical scancodes), `"qwerty"`, `"azerty"`, or `"qwertz"`.
    pub layout: String,
    /// Sniper/marksman scroll-wheel zoom (`scroll_scope_zoom = 1` or `0` in `controls.ini`).
    #[serde(default = "default_scroll_scope_zoom")]
    pub scroll_scope_zoom: bool,
    pub bindings: BTreeMap<String, String>,
}

fn default_scroll_scope_zoom() -> bool {
    true
}

/// Ordered Standard (`profile = modern`) MiniXS keybind defaults.
pub const STANDARD_BINDINGS: &[(&str, &str)] = &[
    ("move_up", "W"),
    ("move_down", "S"),
    ("move_left", "A"),
    ("move_right", "D"),
    ("walk", "none"),
    ("sprint", "SHIFT"),
    ("jump", "SPACE"),
    ("crouch", "CTRL"),
    ("reload", "R"),
    ("enter_vehicle", "F"),
    ("interact", "E"),
    ("weapon_wheel", "TAB"),
    ("cover", "Q"),
    ("look_behind", "C"),
    ("focus", "none"),
    ("handbrake", "SPACE"),
    ("aim_key", "Z"),
    ("shoot_key", "X"),
    ("right_stick_mouse", "ALT"),
    ("confirm", "ENTER"),
    ("cancel", "BACKSPACE"),
    ("view", "V"),
    ("menu", "ESC"),
    ("pause", "P"),
    ("map", "M"),
    ("dpad_up", "UP"),
    ("dpad_down", "DOWN"),
    ("dpad_left", "LEFT"),
    ("dpad_right", "RIGHT"),
    ("horn", "none"),
    ("radio_wheel", "none"),
    ("headlights", "none"),
    ("left_stick_drag", "none"),
    ("right_stick_drag", "none"),
    ("flight_throttle_up", "none"),
    ("flight_throttle_down", "none"),
    ("flight_yaw_left", "none"),
    ("flight_yaw_right", "none"),
    ("flight_pitch_down", "none"),
    ("flight_pitch_up", "none"),
    ("flight_roll_left", "none"),
    ("flight_roll_right", "none"),
    ("flight_fire", "none"),
    ("flight_gear", "none"),
];

/// Ordered Standard FPS (`profile = classic`) MiniXS keybind defaults (matches MiniXS `CLASSIC_PRESET`).
pub const STANDARD_FPS_BINDINGS: &[(&str, &str)] = &[
    ("move_up", "W"),
    ("move_down", "S"),
    ("move_left", "A"),
    ("move_right", "D"),
    ("walk", "G"),
    ("sprint", "SPACE"),
    ("jump", "MOUSE3, B"),
    ("crouch", "SHIFT"),
    ("reload", "CTRL"),
    ("enter_vehicle", "F, E"),
    ("interact", "none"),
    ("weapon_wheel", "TAB"),
    ("cover", "Q"),
    ("look_behind", "C"),
    ("focus", "CAPSLOCK"),
    ("handbrake", "SPACE"),
    ("aim_key", "Z"),
    ("shoot_key", "X"),
    ("right_stick_mouse", "ALT"),
    ("confirm", "ENTER"),
    ("cancel", "BACKSPACE"),
    ("view", "V, M"),
    ("menu", "ESC"),
    ("pause", "P"),
    ("map", "none"),
    ("dpad_up", "UP, T"),
    ("dpad_down", "DOWN"),
    ("dpad_left", "LEFT"),
    ("dpad_right", "RIGHT"),
    ("horn", "G"),
    ("radio_wheel", "Q"),
    ("headlights", "H"),
    ("left_stick_drag", "MOUSE4"),
    ("right_stick_drag", "MOUSE5"),
    ("flight_throttle_up", "NUMADD"),
    ("flight_throttle_down", "NUMSUBTRACT"),
    ("flight_yaw_left", "Q, NUM7"),
    ("flight_yaw_right", "E, NUM9"),
    ("flight_pitch_down", "W, NUM8"),
    ("flight_pitch_up", "S, NUM5"),
    ("flight_roll_left", "A, NUM4"),
    ("flight_roll_right", "D, NUM6"),
    ("flight_fire", "SPACE, NUM0"),
    ("flight_gear", "G"),
];

const OPTIONAL_FPS_ONLY_KEYS: &[&str] = &[
    "walk",
    "focus",
    "horn",
    "radio_wheel",
    "headlights",
    "left_stick_drag",
    "right_stick_drag",
    "flight_throttle_up",
    "flight_throttle_down",
    "flight_yaw_left",
    "flight_yaw_right",
    "flight_pitch_down",
    "flight_pitch_up",
    "flight_roll_left",
    "flight_roll_right",
    "flight_fire",
    "flight_gear",
];

pub fn is_known_control_key(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    STANDARD_BINDINGS.iter().any(|&(k, _)| k == lower)
}

/// Resolves `<data_dir>/<title_id>/controls.ini` (defaulting `<title_id>` to `7952987A`, or
/// detecting an existing 8-hex-digit title directory containing `controls.ini`).
pub fn resolve_controls_ini_path(runtime_home: &Path, settings: &LaunchSettings) -> PathBuf {
    let data_dir = resolve_data_dir(runtime_home, settings);
    resolve_controls_ini_path_in_data_dir(&data_dir)
}

pub fn resolve_controls_ini_path_in_data_dir(data_dir: &Path) -> PathBuf {
    let primary = data_dir.join(DEFAULT_TITLE_ID).join(CONTROLS_INI_FILENAME);
    if primary.is_file() || data_dir.join(DEFAULT_TITLE_ID).is_dir() {
        return primary;
    }
    if let Ok(entries) = std::fs::read_dir(data_dir) {
        let mut candidates: Vec<PathBuf> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_owned();
                if name.len() == 8 && name.chars().all(|c| c.is_ascii_hexdigit()) {
                    let p = e.path().join(CONTROLS_INI_FILENAME);
                    if p.is_file() {
                        return Some(p);
                    }
                }
                None
            })
            .collect();
        candidates.sort();
        if let Some(found) = candidates.into_iter().next() {
            return found;
        }
    }
    primary
}

fn parse_ini_entries(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for raw_line in text.trim_start_matches('\u{FEFF}').lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') || line.starts_with('[')
        {
            continue;
        }
        let Some((raw_k, raw_v)) = line.split_once('=') else {
            continue;
        };
        let key = raw_k.trim().to_ascii_lowercase();
        if key.is_empty() {
            continue;
        }
        // Strip trailing inline `; comment`
        let val_no_comment = raw_v.split(';').next().unwrap_or(raw_v).trim();
        map.insert(key, val_no_comment.to_owned());
    }
    map
}

fn upsert_ini_key(lines: &mut Vec<String>, key: &str, value: &str) {
    let target = key.trim().to_ascii_lowercase();
    let rendered = format!("{target} = {value}");
    for line in lines.iter_mut() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with(';')
            || trimmed.starts_with('#')
            || trimmed.starts_with('[')
        {
            continue;
        }
        if let Some((raw_k, _)) = trimmed.split_once('=') {
            if raw_k.trim().eq_ignore_ascii_case(&target) {
                *line = rendered;
                return;
            }
        }
    }
    lines.push(rendered);
}

fn remove_ini_key(lines: &mut Vec<String>, key: &str) {
    let target = key.trim().to_ascii_lowercase();
    lines.retain(|line| {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with(';')
            || trimmed.starts_with('#')
            || trimmed.starts_with('[')
        {
            return true;
        }
        if let Some((raw_k, _)) = trimmed.split_once('=') {
            return !raw_k.trim().eq_ignore_ascii_case(&target);
        }
        true
    });
}

fn read_ini_lines(path: &Path) -> Vec<String> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return vec![
            "; MiniXS Mouse & Keyboard controls configuration".to_owned(),
            "; Edited via MiniXS Launcher (Settings -> Controls & Keybinds)".to_owned(),
            String::new(),
        ];
    };
    raw.trim_start_matches('\u{FEFF}')
        .lines()
        .map(str::to_owned)
        .collect()
}

fn write_ini_lines_atomic(path: &Path, lines: &[String]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    }
    let mut content = lines.join("\n");
    if !content.ends_with('\n') {
        content.push('\n');
    }
    let tmp = path.with_extension("ini.tmp");
    std::fs::write(&tmp, content.as_bytes())
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|e| format!("Could not save {}: {e}", path.display()))
}

pub fn normalize_layout(layout: &str) -> &'static str {
    match layout.trim().to_ascii_lowercase().as_str() {
        "auto" => "auto",
        "azerty" => "azerty",
        "qwertz" => "qwertz",
        _ => "qwerty",
    }
}

pub fn infer_layout(bindings: &BTreeMap<String, String>) -> &'static str {
    let up = bindings
        .get("move_up")
        .map(|s| s.trim().to_ascii_uppercase())
        .unwrap_or_default();
    let left = bindings
        .get("move_left")
        .map(|s| s.trim().to_ascii_uppercase())
        .unwrap_or_default();
    let aim = bindings
        .get("aim_key")
        .map(|s| s.trim().to_ascii_uppercase())
        .unwrap_or_default();
    if up == "Z" && left == "Q" {
        "azerty"
    } else if up == "W" && left == "A" && aim == "Y" {
        "qwertz"
    } else {
        "qwerty"
    }
}

fn layout_overrides(layout: &str, include_flight: bool) -> Vec<(&'static str, &'static str)> {
    let mut out = match normalize_layout(layout) {
        "azerty" => vec![
            ("move_up", "Z"),
            ("move_down", "S"),
            ("move_left", "Q"),
            ("move_right", "D"),
            ("cover", "A"),
            ("aim_key", "W"),
        ],
        "qwertz" => vec![
            ("move_up", "W"),
            ("move_down", "S"),
            ("move_left", "A"),
            ("move_right", "D"),
            ("cover", "Q"),
            ("aim_key", "Y"),
        ],
        _ => vec![
            ("move_up", "W"),
            ("move_down", "S"),
            ("move_left", "A"),
            ("move_right", "D"),
            ("cover", "Q"),
            ("aim_key", "Z"),
        ],
    };
    if include_flight {
        match normalize_layout(layout) {
            "azerty" => {
                out.push(("flight_pitch_down", "Z, NUM8"));
                out.push(("flight_roll_left", "Q, NUM4"));
                out.push(("flight_yaw_left", "A, NUM7"));
            }
            _ => {
                out.push(("flight_pitch_down", "W, NUM8"));
                out.push(("flight_roll_left", "A, NUM4"));
                out.push(("flight_yaw_left", "Q, NUM7"));
            }
        }
    }
    out
}

fn has_active_flight_binds(bindings: &BTreeMap<String, String>) -> bool {
    bindings
        .get("flight_pitch_down")
        .is_some_and(|v| !v.trim().is_empty() && !v.trim().eq_ignore_ascii_case("none"))
}

/// Reads `controls.ini` from `path` (or returns Standard QWERTY defaults if the file does not exist).
pub fn read_controls_ini_at(path: &Path) -> ControlsIniState {
    let exists = path.is_file();
    let entries = if exists {
        std::fs::read_to_string(path)
            .map(|s| parse_ini_entries(&s))
            .unwrap_or_default()
    } else {
        BTreeMap::new()
    };

    let raw_profile = entries
        .get("profile")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let profile = match raw_profile.as_str() {
        "classic" => "classic".to_owned(),
        "custom" => "custom".to_owned(),
        "modern" => "modern".to_owned(),
        _ => {
            if entries.keys().any(|k| is_known_control_key(k)) {
                "custom".to_owned()
            } else {
                "modern".to_owned()
            }
        }
    };

    let base = if profile == "classic" {
        STANDARD_FPS_BINDINGS
    } else {
        STANDARD_BINDINGS
    };
    let mut bindings = BTreeMap::new();
    for &(k, default_val) in base {
        let val = entries
            .get(k)
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_val.to_owned());
        bindings.insert(k.to_owned(), val);
    }

    let layout = match entries
        .get("keyboard_layout")
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("auto") => "auto".to_owned(),
        Some("qwerty") => "qwerty".to_owned(),
        Some("azerty") => "azerty".to_owned(),
        Some("qwertz") => "qwertz".to_owned(),
        _ => {
            if !exists {
                "auto".to_owned()
            } else {
                infer_layout(&bindings).to_owned()
            }
        }
    };
    let scroll_scope_zoom = match entries
        .get("scroll_scope_zoom")
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("0" | "false" | "off") => false,
        Some("1" | "true" | "on") => true,
        _ => true,
    };
    ControlsIniState {
        path: path.to_string_lossy().into_owned(),
        exists,
        profile,
        layout,
        scroll_scope_zoom,
        bindings,
    }
}

/// Sets a single keybind (or clears it with `"none"` / `""`) in `controls.ini`, preserving comments
/// and all unrelated INI keys.
pub fn set_control_binding_at(
    path: &Path,
    key: &str,
    value: &str,
) -> Result<ControlsIniState, String> {
    let norm_key = key.trim().to_ascii_lowercase();
    if !is_known_control_key(&norm_key) {
        return Err(format!("Unsupported control key: {key}"));
    }
    let cleaned_val = value.trim();
    let final_val = if cleaned_val.is_empty() || cleaned_val.eq_ignore_ascii_case("none") {
        "none".to_owned()
    } else {
        cleaned_val.to_ascii_uppercase()
    };

    let mut lines = read_ini_lines(path);
    upsert_ini_key(&mut lines, "profile", "custom");
    upsert_ini_key(&mut lines, &norm_key, &final_val);
    write_ini_lines_atomic(path, &lines)?;
    Ok(read_controls_ini_at(path))
}

/// Applies a keyboard layout (`auto` / `qwerty` / `azerty` / `qwertz`) to `controls.ini`
/// while preserving all other bindings and options.
pub fn apply_controls_layout_at(path: &Path, layout: &str) -> Result<ControlsIniState, String> {
    let norm_layout = normalize_layout(layout);
    let current = read_controls_ini_at(path);
    let include_flight = has_active_flight_binds(&current.bindings);

    let mut lines = read_ini_lines(path);
    upsert_ini_key(&mut lines, "keyboard_layout", norm_layout);
    if norm_layout == "auto" {
        // Physical-scancode Auto mode uses standard physical positions (W/A/S/D, Q, Z) so
        // AZERTY/QWERTZ keyboards work natively without remapping letters.
        for (k, v) in layout_overrides("qwerty", include_flight) {
            upsert_ini_key(&mut lines, k, v);
        }
    } else {
        if norm_layout != "qwerty" || current.profile == "custom" {
            upsert_ini_key(&mut lines, "profile", "custom");
        }
        for (k, v) in layout_overrides(norm_layout, include_flight) {
            upsert_ini_key(&mut lines, k, v);
        }
    }
    write_ini_lines_atomic(path, &lines)?;
    Ok(read_controls_ini_at(path))
}

/// Sets `scroll_scope_zoom = 1` or `0` in `controls.ini`, preserving comments and all other keys.
pub fn set_scroll_scope_zoom_at(path: &Path, enabled: bool) -> Result<ControlsIniState, String> {
    let mut lines = read_ini_lines(path);
    upsert_ini_key(&mut lines, "scroll_scope_zoom", if enabled { "1" } else { "0" });
    write_ini_lines_atomic(path, &lines)?;
    Ok(read_controls_ini_at(path))
}

/// Resets bindings in `controls.ini` to `"standard"` (`modern`) or `"standard_fps"` (`classic`)
/// adapted to `layout` (`auto` / `qwerty` / `azerty` / `qwertz`), preserving non-binding options such as
/// `sensitivity`, `invert_y`, `keyboard_driving`, etc.
pub fn reset_controls_preset_at(
    path: &Path,
    preset: &str,
    layout: &str,
) -> Result<ControlsIniState, String> {
    let norm_layout = normalize_layout(layout);
    let is_fps = matches!(
        preset.trim().to_ascii_lowercase().as_str(),
        "standard_fps" | "classic" | "fps"
    );

    let mut lines = read_ini_lines(path);
    let profile_val = if matches!(norm_layout, "azerty" | "qwertz") {
        "custom"
    } else if is_fps {
        "classic"
    } else {
        "modern"
    };
    upsert_ini_key(&mut lines, "profile", profile_val);
    upsert_ini_key(&mut lines, "keyboard_layout", norm_layout);

    let base = if is_fps {
        STANDARD_FPS_BINDINGS
    } else {
        STANDARD_BINDINGS
    };
    for &(k, v) in base {
        if !is_fps && OPTIONAL_FPS_ONLY_KEYS.contains(&k) {
            remove_ini_key(&mut lines, k);
        } else {
            upsert_ini_key(&mut lines, k, v);
        }
    }
    let effective_override_layout = if norm_layout == "auto" {
        "qwerty"
    } else {
        norm_layout
    };
    for (k, v) in layout_overrides(effective_override_layout, is_fps) {
        upsert_ini_key(&mut lines, k, v);
    }

    write_ini_lines_atomic(path, &lines)?;
    Ok(read_controls_ini_at(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_returns_standard_qwerty_defaults_without_creating_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = resolve_controls_ini_path_in_data_dir(dir.path());
        assert!(path.ends_with(Path::new("7952987A").join("controls.ini")));
        let state = read_controls_ini_at(&path);
        assert!(!state.exists);
        assert_eq!(state.profile, "modern");
        assert_eq!(state.layout, "auto");
        assert!(state.scroll_scope_zoom);
        assert_eq!(state.bindings.get("move_up").map(String::as_str), Some("W"));
        assert_eq!(state.bindings.get("jump").map(String::as_str), Some("SPACE"));
        assert!(!path.exists());
    }

    #[test]
    fn rebind_and_clear_preserve_existing_comments_and_options_and_strip_bom() {
        let dir = tempfile::tempdir().unwrap();
        let path = resolve_controls_ini_path_in_data_dir(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "\u{FEFF}; User custom file\nsensitivity = 1.45\ninvert_y = 1\nmove_up = W\n",
        )
        .unwrap();

        let after_bind = set_control_binding_at(&path, "jump", "mouse4").unwrap();
        assert!(after_bind.exists);
        assert_eq!(after_bind.profile, "custom");
        assert_eq!(
            after_bind.bindings.get("jump").map(String::as_str),
            Some("MOUSE4")
        );

        let after_clear = set_control_binding_at(&path, "interact", "").unwrap();
        assert_eq!(
            after_clear.bindings.get("interact").map(String::as_str),
            Some("none")
        );

        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("; User custom file"));
        assert!(raw.contains("sensitivity = 1.45"));
        assert!(raw.contains("invert_y = 1"));
        assert!(raw.contains("jump = MOUSE4"));
        assert!(raw.contains("interact = none"));
    }

    #[test]
    fn keyboard_layouts_and_standard_vs_standard_fps_presets_work_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let path = resolve_controls_ini_path_in_data_dir(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "sensitivity = 1.25\n").unwrap();

        // Standard FPS + AZERTY
        let fps_azerty = reset_controls_preset_at(&path, "standard_fps", "azerty").unwrap();
        assert_eq!(fps_azerty.layout, "azerty");
        assert_eq!(
            fps_azerty.bindings.get("move_up").map(String::as_str),
            Some("Z")
        );
        assert_eq!(
            fps_azerty.bindings.get("move_left").map(String::as_str),
            Some("Q")
        );
        assert_eq!(
            fps_azerty.bindings.get("cover").map(String::as_str),
            Some("A")
        );
        assert_eq!(
            fps_azerty.bindings.get("aim_key").map(String::as_str),
            Some("W")
        );
        assert_eq!(
            fps_azerty.bindings.get("sprint").map(String::as_str),
            Some("SPACE")
        );
        assert_eq!(
            fps_azerty.bindings.get("crouch").map(String::as_str),
            Some("SHIFT")
        );
        assert_eq!(
            fps_azerty
                .bindings
                .get("flight_pitch_down")
                .map(String::as_str),
            Some("Z, NUM8")
        );

        // Switch to QWERTZ layout
        let qwertz = apply_controls_layout_at(&path, "qwertz").unwrap();
        assert_eq!(qwertz.layout, "qwertz");
        assert_eq!(qwertz.bindings.get("move_up").map(String::as_str), Some("W"));
        assert_eq!(qwertz.bindings.get("aim_key").map(String::as_str), Some("Y"));

        // Reset to Standard + QWERTY removes FPS-only flight keys and keeps sensitivity
        let std_qwerty = reset_controls_preset_at(&path, "standard", "qwerty").unwrap();
        assert_eq!(std_qwerty.profile, "modern");
        assert_eq!(std_qwerty.layout, "qwerty");
        assert_eq!(
            std_qwerty.bindings.get("sprint").map(String::as_str),
            Some("SHIFT")
        );
        assert_eq!(
            std_qwerty.bindings.get("jump").map(String::as_str),
            Some("SPACE")
        );
        assert_eq!(
            std_qwerty
                .bindings
                .get("flight_pitch_down")
                .map(String::as_str),
            Some("none")
        );
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("sensitivity = 1.25"));
        assert!(!raw.contains("flight_pitch_down ="));

        // Auto layout & scroll_scope_zoom toggle
        let auto_state = apply_controls_layout_at(&path, "auto").unwrap();
        assert_eq!(auto_state.layout, "auto");
        let zoom_off = set_scroll_scope_zoom_at(&path, false).unwrap();
        assert!(!zoom_off.scroll_scope_zoom);
        let raw2 = std::fs::read_to_string(&path).unwrap();
        assert!(raw2.contains("keyboard_layout = auto"));
        assert!(raw2.contains("scroll_scope_zoom = 0"));
    }
}
