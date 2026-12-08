use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use tauri::{WebviewWindow, Window};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
struct Placement {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    state: WindowState,
    restore_to_maximized: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum WindowState {
    Normal,
    Minimized,
    Maximized,
}

impl Placement {
    fn validate(self) -> Result<Self> {
        if self.right <= self.left || self.bottom <= self.top {
            bail!("invalid window bounds");
        }
        Ok(self)
    }
}

fn settings_path() -> std::path::PathBuf {
    crate::config::launcher_data_dir().join("window-state.json")
}

fn load_from(path: &Path) -> Result<Option<Placement>> {
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).with_context(|| format!("reading {}", path.display())),
    };
    let placement: Placement =
        serde_json::from_slice(&data).with_context(|| format!("parsing {}", path.display()))?;
    Ok(Some(placement.validate()?))
}

fn save_to(path: &Path, placement: Placement) -> Result<()> {
    let placement = placement.validate()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&placement)?)
        .with_context(|| format!("writing {}", tmp.display()))?;
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path).with_context(|| format!("renaming to {}", path.display()))
}

pub struct StartupWindowState {
    placement: Option<Placement>,
    shown: AtomicBool,
    was_maximized: AtomicBool,
}

impl StartupWindowState {
    pub fn load() -> Self {
        let placement = match load_from(&settings_path()) {
            Ok(placement) => placement,
            Err(err) => {
                eprintln!("Failed to load window settings: {err:#}");
                None
            }
        };
        Self {
            was_maximized: AtomicBool::new(placement.is_some_and(|p| {
                p.state == WindowState::Maximized
                    || (p.state == WindowState::Minimized && p.restore_to_maximized)
            })),
            placement,
            shown: AtomicBool::new(false),
        }
    }

    pub fn begin_show(&self) -> bool {
        !self.shown.swap(true, Ordering::SeqCst)
    }

    pub fn restore(&self, window: &WebviewWindow) -> Result<Option<bool>> {
        match self.placement {
            Some(placement) => platform::restore(window, placement).map(Some),
            None => Ok(None),
        }
    }

    pub fn track_state(&self, window: &Window) -> Result<()> {
        if !self.shown.load(Ordering::SeqCst) || !window.is_visible()? {
            return Ok(());
        }
        let state = platform::current_state(window)?;
        self.note_state(state);
        save_to(
            &settings_path(),
            platform::capture(window, self.was_maximized.load(Ordering::SeqCst))?,
        )?;
        Ok(())
    }

    fn note_state(&self, state: WindowState) {
        // GetWindowPlacement does not report whether a minimized window was maximized.
        match state {
            WindowState::Normal => self.was_maximized.store(false, Ordering::SeqCst),
            WindowState::Maximized => self.was_maximized.store(true, Ordering::SeqCst),
            WindowState::Minimized => {}
        }
    }

    pub fn save_visible_window(&self, window: &Window) -> Result<()> {
        if self.shown.load(Ordering::SeqCst) && window.is_visible()? {
            save_to(
                &settings_path(),
                platform::capture(window, self.was_maximized.load(Ordering::SeqCst))?,
            )?;
        }
        Ok(())
    }

    pub fn save_visible_webview_window(&self, window: &WebviewWindow) -> Result<()> {
        if self.shown.load(Ordering::SeqCst) && window.is_visible()? {
            let state = platform::current_state_webview(window)?;
            self.note_state(state);
            save_to(
                &settings_path(),
                platform::capture_webview(window, self.was_maximized.load(Ordering::SeqCst))?,
            )?;
        }
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use super::{Placement, Result, WebviewWindow, Window, WindowState};
    use anyhow::bail;
    use std::mem::size_of;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, SetWindowPlacement, SW_HIDE, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED,
        SW_SHOWNORMAL, WINDOWPLACEMENT, WINDOWPLACEMENT_FLAGS, WPF_RESTORETOMAXIMIZED,
    };

    fn get_placement(hwnd: HWND) -> Result<WINDOWPLACEMENT> {
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        unsafe { GetWindowPlacement(hwnd, &mut placement)? };
        Ok(placement)
    }

    fn state_from_command(show_cmd: u32) -> Result<WindowState> {
        Ok(match show_cmd as i32 {
            cmd if cmd == SW_SHOWNORMAL.0 => WindowState::Normal,
            cmd if cmd == SW_SHOWMINIMIZED.0 => WindowState::Minimized,
            cmd if cmd == SW_SHOWMAXIMIZED.0 => WindowState::Maximized,
            other => bail!("unexpected Windows window state {other}"),
        })
    }

    pub fn current_state(window: &Window) -> Result<WindowState> {
        state_from_command(get_placement(HWND(window.hwnd()?.0))?.showCmd)
    }

    pub fn current_state_webview(window: &WebviewWindow) -> Result<WindowState> {
        state_from_command(get_placement(HWND(window.hwnd()?.0))?.showCmd)
    }

    fn capture_hwnd(hwnd: HWND, was_maximized: bool) -> Result<Placement> {
        let native = get_placement(hwnd)?;
        let state = state_from_command(native.showCmd)?;
        Placement {
            left: native.rcNormalPosition.left,
            top: native.rcNormalPosition.top,
            right: native.rcNormalPosition.right,
            bottom: native.rcNormalPosition.bottom,
            state,
            restore_to_maximized: state == WindowState::Minimized && was_maximized,
        }
        .validate()
    }

    pub fn capture(window: &Window, was_maximized: bool) -> Result<Placement> {
        capture_hwnd(HWND(window.hwnd()?.0), was_maximized)
    }

    pub fn capture_webview(window: &WebviewWindow, was_maximized: bool) -> Result<Placement> {
        capture_hwnd(HWND(window.hwnd()?.0), was_maximized)
    }

    pub fn restore(window: &WebviewWindow, saved: Placement) -> Result<bool> {
        let hwnd = HWND(window.hwnd()?.0);
        let mut native = get_placement(hwnd)?;
        native.rcNormalPosition = RECT {
            left: saved.left,
            top: saved.top,
            right: saved.right,
            bottom: saved.bottom,
        };
        native.flags = WINDOWPLACEMENT_FLAGS(0);
        native.showCmd = SW_HIDE.0 as u32;
        // Windows moves fully off-screen placements back onto an available display.
        unsafe { SetWindowPlacement(hwnd, &native)? };
        window.show()?;
        native.flags = if saved.state == WindowState::Minimized && saved.restore_to_maximized {
            WPF_RESTORETOMAXIMIZED
        } else {
            WINDOWPLACEMENT_FLAGS(0)
        };
        native.showCmd = match saved.state {
            WindowState::Normal => SW_SHOWNORMAL,
            WindowState::Minimized => SW_SHOWMINIMIZED,
            WindowState::Maximized => SW_SHOWMAXIMIZED,
        }
        .0 as u32;
        unsafe { SetWindowPlacement(hwnd, &native)? };
        Ok(saved.state == WindowState::Minimized)
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{Placement, Result, WebviewWindow, Window};
    use anyhow::bail;

    pub fn current_state(_window: &Window) -> Result<super::WindowState> {
        bail!("window placement is only supported on Windows")
    }

    pub fn current_state_webview(_window: &WebviewWindow) -> Result<super::WindowState> {
        bail!("window placement is only supported on Windows")
    }

    pub fn capture(_window: &Window, _was_maximized: bool) -> Result<Placement> {
        bail!("window placement is only supported on Windows")
    }

    pub fn capture_webview(_window: &WebviewWindow, _was_maximized: bool) -> Result<Placement> {
        bail!("window placement is only supported on Windows")
    }

    pub fn restore(_window: &WebviewWindow, _saved: Placement) -> Result<bool> {
        bail!("window placement is only supported on Windows")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_all_window_states() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings").join("window-state.json");
        assert_eq!(load_from(&path).unwrap(), None);
        for state in [
            WindowState::Normal,
            WindowState::Minimized,
            WindowState::Maximized,
        ] {
            let placement = Placement {
                left: -1400,
                top: 50,
                right: 400,
                bottom: 1074,
                state,
                restore_to_maximized: state == WindowState::Minimized,
            };
            save_to(&path, placement).unwrap();
            assert_eq!(load_from(&path).unwrap(), Some(placement));
        }
    }

    #[test]
    fn rejects_corrupt_or_invalid_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window-state.json");
        std::fs::write(&path, b"not json").unwrap();
        assert!(load_from(&path).is_err());
        let invalid = Placement {
            left: 10,
            top: 10,
            right: 10,
            bottom: 50,
            state: WindowState::Normal,
            restore_to_maximized: false,
        };
        assert!(save_to(&path, invalid).is_err());
        std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert!(load_from(&path).is_err());
    }

    #[test]
    fn minimizing_preserves_previous_maximized_state() {
        let startup = StartupWindowState {
            placement: None,
            shown: AtomicBool::new(false),
            was_maximized: AtomicBool::new(false),
        };
        assert!(startup.begin_show());
        assert!(!startup.begin_show());
        startup.note_state(WindowState::Maximized);
        startup.note_state(WindowState::Minimized);
        assert!(startup.was_maximized.load(Ordering::SeqCst));
        startup.note_state(WindowState::Normal);
        startup.note_state(WindowState::Minimized);
        assert!(!startup.was_maximized.load(Ordering::SeqCst));
    }
}
