use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{
    is_disallowed_game_exe_name, looks_like_title_executable, resolve_title_executable,
    validate_game_dir_path, victory_home_dir,
};
use crate::hardware::HardwareInfo;

const FSR_FILES: [&str; 2] = [
    "amd_fidelityfx_loader_dx12.dll",
    "amd_fidelityfx_framegeneration_dx12.dll",
];
const PROXY_MOD_DLLS: [&str; 7] = [
    "winmm.dll",
    "version.dll",
    "dxgi.dll",
    "d3d12.dll",
    "xinput1_4.dll",
    "dinput8.dll",
    "winhttp.dll",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Ok,
    Warning,
    Missing,
    Corrupt,
    Optional,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightItem {
    pub id: String,
    pub label: String,
    pub status: CheckStatus,
    pub summary: String,
    pub detail: String,
    pub helper_action: Option<String>, // "get-dlss" | "get-fsr" | "get-d3d12" | "get-mfg" | "preload"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightReport {
    pub ready_to_play: bool,
    pub title_dir_valid: bool,
    pub build_valid: bool,
    pub victory_home_exists: bool,
    pub items: Vec<PreflightItem>,
    pub mod_proxy_dlls: Vec<String>,
}

/// Checks if a DLL exists and starts with a valid PE DOS header (`MZ`) and non-trivial size.
pub fn validate_dll(path: &Path) -> Result<u64, String> {
    let meta = std::fs::metadata(path).map_err(|_| "File not found".to_owned())?;
    let len = meta.len();
    if len < 1024 {
        return Err(format!(
            "File is unexpectedly tiny ({len} bytes) and may be an incomplete download."
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read DLL: {e}"))?;
    if bytes.len() < 2 || &bytes[..2] != b"MZ" {
        return Err("File does not have a valid Windows DLL header (possibly corrupt or HTML error page).".to_owned());
    }
    Ok(len)
}

/// Reads the Agility SDK version (`1.<sdk>.x.x`) from a `D3D12Core.dll` binary if present.
fn read_agility_version(path: &Path) -> Option<u32> {
    let bytes = std::fs::read(path).ok()?;
    let signature = 0xFEEF_04BD_u32.to_le_bytes();
    let at = bytes.windows(4).position(|w| w == signature)?;
    let most = u32::from_le_bytes(bytes.get(at + 8..at + 12)?.try_into().ok()?);
    let (major, minor) = (most >> 16, most & 0xffff);
    (major == 1 && minor >= 600).then_some(minor)
}

fn find_streamline(victory_home: &Path, build_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(env_dir) = std::env::var("VICTORY_STREAMLINE_DIR") {
        if !env_dir.trim().is_empty() {
            candidates.push(PathBuf::from(env_dir));
        }
    }
    candidates.push(
        victory_home
            .join("nvidia-sdk")
            .join("Streamline")
            .join("bin")
            .join("x64"),
    );
    if let Some(bd) = build_dir {
        candidates.push(
            bd.join("nvidia-sdk")
                .join("Streamline")
                .join("bin")
                .join("x64"),
        );
        candidates.push(bd.to_path_buf());
    }
    candidates
        .into_iter()
        .find(|d| d.join("sl.interposer.dll").is_file())
}

fn find_fsr(victory_home: &Path, build_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(env_dir) = std::env::var("VICTORY_FIDELITYFX_DIR") {
        if !env_dir.trim().is_empty() {
            candidates.push(PathBuf::from(env_dir));
        }
    }
    candidates.push(victory_home.join("amd-fidelityfx"));
    if let Some(bd) = build_dir {
        candidates.push(bd.join("fidelityfx"));
        candidates.push(bd.join("amd-sdk").join("FidelityFX").join("bin"));
        candidates.push(bd.to_path_buf());
    }
    candidates
        .into_iter()
        .find(|d| FSR_FILES.iter().all(|f| d.join(f).is_file()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommitMemoryInfo {
    pub available_bytes: u64,
    pub limit_bytes: u64,
    pub used_bytes: u64,
}

impl CommitMemoryInfo {
    pub fn available_gb(self) -> f64 {
        (self.available_bytes as f64) / (1024.0 * 1024.0 * 1024.0)
    }

    pub fn limit_gb(self) -> f64 {
        (self.limit_bytes as f64) / (1024.0 * 1024.0 * 1024.0)
    }
}

/// Minimum recommended Windows commit headroom (GB) before warning about pagefile OOM crashes.
pub fn recommended_commit_headroom_gb(console_profile: &str) -> f64 {
    if console_profile == "series-s" {
        18.0
    } else {
        26.0
    }
}

/// Queries live Windows virtual memory commit headroom via `K32GetPerformanceInfo` in `kernel32.dll`.
#[cfg(windows)]
pub fn query_windows_commit_headroom() -> Option<CommitMemoryInfo> {
    #[repr(C)]
    struct PerformanceInformation {
        cb: u32,
        commit_total: usize,
        commit_limit: usize,
        commit_peak: usize,
        physical_total: usize,
        physical_available: usize,
        system_cache: usize,
        kernel_total: usize,
        kernel_paged: usize,
        kernel_nonpaged: usize,
        page_size: usize,
        handle_count: u32,
        process_count: u32,
        thread_count: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn K32GetPerformanceInfo(
            p_performance_information: *mut PerformanceInformation,
            cb: u32,
        ) -> i32;
    }

    let mut info = PerformanceInformation {
        cb: std::mem::size_of::<PerformanceInformation>() as u32,
        commit_total: 0,
        commit_limit: 0,
        commit_peak: 0,
        physical_total: 0,
        physical_available: 0,
        system_cache: 0,
        kernel_total: 0,
        kernel_paged: 0,
        kernel_nonpaged: 0,
        page_size: 0,
        handle_count: 0,
        process_count: 0,
        thread_count: 0,
    };

    let ok = unsafe { K32GetPerformanceInfo(&mut info, info.cb) };
    if ok == 0 || info.page_size == 0 || info.commit_limit == 0 {
        return None;
    }

    let page_size = info.page_size as u64;
    let limit_bytes = (info.commit_limit as u64).saturating_mul(page_size);
    let used_bytes = (info.commit_total as u64).saturating_mul(page_size);
    let available_bytes = limit_bytes.saturating_sub(used_bytes);
    Some(CommitMemoryInfo {
        available_bytes,
        limit_bytes,
        used_bytes,
    })
}

#[cfg(not(windows))]
pub fn query_windows_commit_headroom() -> Option<CommitMemoryInfo> {
    None
}

/// Builds the non-blocking Windows Virtual Memory (Commit) preflight row from commit headroom data.
pub fn build_virtual_memory_preflight_item(
    info: CommitMemoryInfo,
    console_profile: &str,
) -> PreflightItem {
    let avail_gb = info.available_gb();
    let limit_gb = info.limit_gb();
    let threshold = recommended_commit_headroom_gb(console_profile);
    if avail_gb >= threshold {
        PreflightItem {
            id: "windows_commit".to_owned(),
            label: "Windows Virtual Memory (Commit)".to_owned(),
            status: CheckStatus::Ok,
            summary: format!("{avail_gb:.1} GB available (commit limit {limit_gb:.1} GB)"),
            detail: "Sufficient Windows virtual memory / pagefile headroom for in-world streaming."
                .to_owned(),
            helper_action: None,
        }
    } else {
        PreflightItem {
            id: "windows_commit".to_owned(),
            label: "Windows Virtual Memory (Commit)".to_owned(),
            status: CheckStatus::Warning,
            summary: format!(
                "{avail_gb:.1} GB available (below {threshold:.0} GB recommended)"
            ),
            detail: format!(
                "Low Windows virtual memory / pagefile headroom ({avail_gb:.1} GB commit left). Even with free physical RAM, enabling a System Managed pagefile prevents in-world OOM / 0xC0000409 crashes."
            ),
            helper_action: None,
        }
    }
}

/// Minimum D3D12 Agility SDK minor version (`1.620.x`, `D3D12SDKVersion = 620`, `ID3D12Device15`)
/// required by MiniVI v2.0 (`v2.*` and CalVer `>= v2026.12.06`) on both Windows 10 and Windows 11.
pub const MINIVI_V2_MIN_AGILITY_SDK_VERSION: u32 = 620;

/// Returns `true` when `build_version` is a MiniVI v2.0+ build — either `v2.*`/`2.*` OR CalVer
/// `>= v2026.12.06` (e.g. `v2026.12.06.01-test.1`, `v2026.12.08.01`) — that requires DirectX 12
/// Agility SDK `1.620+` on both Windows 10 and Windows 11.
/// Returns `false` for older `v2026.12.04.*` / `v2026.12.05.*` v1.x builds.
pub fn requires_agility_sdk_620(build_version: Option<&str>) -> bool {
    let Some(raw) = build_version.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("v2.") || lower.starts_with("2.") {
        return true;
    }
    let stripped = lower.strip_prefix('v').unwrap_or(&lower);
    let numeric_head = stripped.split(['-', '+']).next().unwrap_or(stripped);
    let mut parts = numeric_head.split('.');
    if let (Some(y_str), Some(m_str), Some(d_str)) = (parts.next(), parts.next(), parts.next()) {
        if let (Ok(year), Ok(month), Ok(day)) = (
            y_str.parse::<u32>(),
            m_str.parse::<u32>(),
            d_str.parse::<u32>(),
        ) {
            if year >= 2026 && (1..=12).contains(&month) && (1..=31).contains(&day) {
                return (year, month, day) >= (2026, 12, 6);
            }
        }
    }
    false
}

#[allow(dead_code)]
pub fn run_preflight(
    title_dir: Option<&str>,
    title_exe: Option<&str>,
    build_exe: Option<&str>,
    hw: &HardwareInfo,
) -> PreflightReport {
    run_preflight_with_home_console_and_version(
        title_dir,
        title_exe,
        build_exe,
        None,
        hw,
        &victory_home_dir(),
        "series-x",
        query_windows_commit_headroom(),
    )
}

#[allow(dead_code)]
pub fn run_preflight_for_console(
    title_dir: Option<&str>,
    title_exe: Option<&str>,
    build_exe: Option<&str>,
    hw: &HardwareInfo,
    console_profile: &str,
) -> PreflightReport {
    run_preflight_for_build(title_dir, title_exe, build_exe, None, hw, console_profile)
}

pub fn run_preflight_for_build(
    title_dir: Option<&str>,
    title_exe: Option<&str>,
    build_exe: Option<&str>,
    build_version: Option<&str>,
    hw: &HardwareInfo,
    console_profile: &str,
) -> PreflightReport {
    run_preflight_with_home_console_and_version(
        title_dir,
        title_exe,
        build_exe,
        build_version,
        hw,
        &victory_home_dir(),
        console_profile,
        query_windows_commit_headroom(),
    )
}

#[allow(dead_code)]
pub fn run_preflight_with_home(
    title_dir: Option<&str>,
    title_exe: Option<&str>,
    build_exe: Option<&str>,
    hw: &HardwareInfo,
    victory_home: &Path,
) -> PreflightReport {
    run_preflight_with_home_console_and_version(
        title_dir,
        title_exe,
        build_exe,
        None,
        hw,
        victory_home,
        "series-x",
        query_windows_commit_headroom(),
    )
}

#[allow(dead_code)]
pub fn run_preflight_with_home_and_console(
    title_dir: Option<&str>,
    title_exe: Option<&str>,
    build_exe: Option<&str>,
    hw: &HardwareInfo,
    victory_home: &Path,
    console_profile: &str,
    commit_info: Option<CommitMemoryInfo>,
) -> PreflightReport {
    run_preflight_with_home_console_and_version(
        title_dir,
        title_exe,
        build_exe,
        None,
        hw,
        victory_home,
        console_profile,
        commit_info,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_preflight_with_home_console_and_version(
    title_dir: Option<&str>,
    title_exe: Option<&str>,
    build_exe: Option<&str>,
    build_version: Option<&str>,
    hw: &HardwareInfo,
    victory_home: &Path,
    console_profile: &str,
    commit_info: Option<CommitMemoryInfo>,
) -> PreflightReport {
    let mut items = Vec::new();

    // 1. Game folder / executable check (strictly read-only; detects via MicrosoftGame.config or generic .exe)
    let has_title_input = title_dir.is_some_and(|s| !s.trim().is_empty())
        || title_exe.is_some_and(|s| !s.trim().is_empty());
    let resolved_title_exe = resolve_title_executable(title_dir, title_exe);
    let title_dir_valid = match &resolved_title_exe {
        Some(exe) if exe.is_file() => {
            let exe_name = exe
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "game executable".to_owned());
            if is_disallowed_game_exe_name(&exe_name) {
                items.push(PreflightItem {
                    id: "title_dir".to_owned(),
                    label: "Game Folder".to_owned(),
                    status: CheckStatus::Corrupt,
                    summary: format!("{exe_name} is MiniVI, the launcher, or an installer — not a game executable"),
                    detail: "Select your Xbox/GDK game folder (containing MicrosoftGame.config) or game .exe in Setup — MiniVI itself is managed automatically in the Builds tab."
                        .to_owned(),
                    helper_action: None,
                });
                false
            } else {
                items.push(PreflightItem {
                    id: "title_dir".to_owned(),
                    label: "Game Folder".to_owned(),
                    status: CheckStatus::Ok,
                    summary: format!("Found {exe_name} (read-only verified)"),
                    detail: "Your game files are never copied or modified by the launcher."
                        .to_owned(),
                    helper_action: None,
                });
                true
            }
        }
        _ if has_title_input => {
            let wrong_dir_reason = title_dir
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|dir| validate_game_dir_path(Path::new(dir)).err());
            let (summary, detail) = if let Some(msg) = wrong_dir_reason {
                (
                    "Wrong folder selected (not an Xbox/GDK game folder)".to_owned(),
                    msg,
                )
            } else {
                (
                    "No valid game .exe was found in the selected folder".to_owned(),
                    "Select the folder containing your Xbox/GDK game files (with MicrosoftGame.config) — NOT MiniVI.exe or this launcher — or click Pick Game .exe... in Setup."
                        .to_owned(),
                )
            };
            items.push(PreflightItem {
                id: "title_dir".to_owned(),
                label: "Game Folder".to_owned(),
                status: CheckStatus::Missing,
                summary,
                detail,
                helper_action: None,
            });
            false
        }
        _ => {
            items.push(PreflightItem {
                id: "title_dir".to_owned(),
                label: "Game Folder".to_owned(),
                status: CheckStatus::Missing,
                summary: "No game folder or executable selected yet".to_owned(),
                detail: "Select the folder containing your Xbox/GDK game files (with MicrosoftGame.config) — NOT MiniVI.exe or this launcher. MiniVI builds are downloaded and managed automatically in the Builds tab."
                    .to_owned(),
                helper_action: None,
            });
            false
        }
    };

    // 2. Active MiniVI.exe build check (keeps legacy victory.exe as fallback)
    let build_path = build_exe.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    let build_dir = build_path.as_deref().and_then(Path::parent);
    let build_valid = match &build_path {
        Some(p) if p.is_file() => {
            let bin_name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            if looks_like_title_executable(p, resolved_title_exe.as_deref()) {
                items.push(PreflightItem {
                    id: "victory_build".to_owned(),
                    label: "MiniVI.exe Build".to_owned(),
                    status: CheckStatus::Corrupt,
                    summary: format!(
                        "Wrong executable selected ({bin_name} is a game executable, not MiniVI.exe)"
                    ),
                    detail: "Game executables belong in Setup -> Game Folder. Download MiniVI.exe from Play -> Releases or pick your local MiniVI.exe build.".to_owned(),
                    helper_action: None,
                });
                false
            } else {
                let is_legacy = bin_name.eq_ignore_ascii_case("victory.exe");
                items.push(PreflightItem {
                    id: "victory_build".to_owned(),
                    label: "MiniVI.exe Build".to_owned(),
                    status: CheckStatus::Ok,
                    summary: format!("Active build is ready ({bin_name})"),
                    detail: if is_legacy {
                        "Legacy victory.exe fallback detected; newer releases use MiniVI.exe."
                            .to_owned()
                    } else {
                        "Ready to run MiniVI.exe play, preload, and SDK helpers.".to_owned()
                    },
                    helper_action: None,
                });
                true
            }
        }
        Some(_) => {
            items.push(PreflightItem {
                id: "victory_build".to_owned(),
                label: "MiniVI.exe Build".to_owned(),
                status: CheckStatus::Missing,
                summary: "Selected build file no longer exists on disk".to_owned(),
                detail: "Download a MiniVI.exe release on Play or select a local build.".to_owned(),
                helper_action: None,
            });
            false
        }
        None => {
            items.push(PreflightItem {
                id: "victory_build".to_owned(),
                label: "MiniVI.exe Build".to_owned(),
                status: CheckStatus::Missing,
                summary: "No MiniVI.exe build installed or selected".to_owned(),
                detail: "Download the latest v* release on Play, build from source, or pick a local MiniVI.exe."
                    .to_owned(),
                helper_action: None,
            });
            false
        }
    };

    // 2b. GPU DX12 Mesh Shaders / Feature Level 12_2 compatibility warning
    if !hw.gpu.supports_mesh_shaders {
        items.push(PreflightItem {
            id: "gpu_mesh_shaders".to_owned(),
            label: "DX12 Mesh Shaders (FL 12_2)".to_owned(),
            status: CheckStatus::Warning,
            summary: format!(
                "{} does not support DX12 Mesh Shaders (Feature Level 12_2 required)",
                hw.gpu.name
            ),
            detail: "MiniVI currently requires DirectX 12 Feature Level 12_2 with hardware Mesh Shaders (NVIDIA RTX 20+, AMD RX 6000+ / RDNA 2+, or Intel Arc). Older GPUs like GTX 9xx/10xx and RX 400/500/5000 are not currently supported.".to_owned(),
            helper_action: None,
        });
    }

    // 2c. Windows Virtual Memory (Commit) headroom check (non-blocking warning when pagefile is tiny/disabled)
    if let Some(info) = commit_info {
        items.push(build_virtual_memory_preflight_item(info, console_profile));
    }

    // 3. D3D12 Agility SDK (Required on Windows 10 for v1.x; >= 1.620 required on BOTH Windows 10
    //    and Windows 11 for MiniVI v2.0 / `v2.*` builds)
    let needs_agility_620 = requires_agility_sdk_620(build_version);
    let agility_path = build_dir.map(|d| d.join("D3D12").join("D3D12Core.dll"));
    match agility_path {
        Some(ref p) if p.is_file() => match validate_dll(p) {
            Ok(_) => {
                let detected_ver = read_agility_version(p);
                if needs_agility_620
                    && detected_ver.is_none_or(|v| v < MINIVI_V2_MIN_AGILITY_SDK_VERSION)
                {
                    let summary = match detected_ver {
                        Some(v) => format!(
                            "Agility SDK 1.{v} is older than 1.620 required by MiniVI v2.0"
                        ),
                        None => "Installed D3D12Core.dll could not be verified as Agility SDK 1.620+".to_owned(),
                    };
                    items.push(PreflightItem {
                        id: "d3d12_sdk".to_owned(),
                        label: "D3D12 Agility SDK".to_owned(),
                        status: CheckStatus::Warning,
                        summary,
                        detail: "MiniVI v2.0 requires Agility SDK 1.620+ on Windows 10 and 11. Click Install/Repair to run MiniVI.exe get-d3d12.".to_owned(),
                        helper_action: Some("get-d3d12".to_owned()),
                    });
                } else {
                    let ver = detected_ver
                        .map(|v| format!("Agility SDK 1.{v}"))
                        .unwrap_or_else(|| "D3D12Core.dll present".to_owned());
                    items.push(PreflightItem {
                        id: "d3d12_sdk".to_owned(),
                        label: "D3D12 Agility SDK".to_owned(),
                        status: CheckStatus::Ok,
                        summary: format!("Installed ({ver})"),
                        detail: "Microsoft's newer Direct3D 12 runtime is placed beside MiniVI.exe."
                            .to_owned(),
                        helper_action: Some("get-d3d12".to_owned()),
                    });
                }
            }
            Err(err) => {
                items.push(PreflightItem {
                    id: "d3d12_sdk".to_owned(),
                    label: "D3D12 Agility SDK".to_owned(),
                    status: CheckStatus::Corrupt,
                    summary: "D3D12Core.dll appears damaged or incomplete".to_owned(),
                    detail: format!("{err} Click Repair to re-run MiniVI.exe get-d3d12."),
                    helper_action: Some("get-d3d12".to_owned()),
                });
            }
        },
        _ => {
            if needs_agility_620 {
                items.push(PreflightItem {
                    id: "d3d12_sdk".to_owned(),
                    label: "D3D12 Agility SDK".to_owned(),
                    status: CheckStatus::Warning,
                    summary: "Agility SDK 1.620+ required for MiniVI v2.0".to_owned(),
                    detail: "MiniVI v2.0 requires Agility SDK 1.620+ on Windows 10 and 11. Click Install/Repair to run MiniVI.exe get-d3d12.".to_owned(),
                    helper_action: Some("get-d3d12".to_owned()),
                });
            } else if hw.is_windows_10 {
                items.push(PreflightItem {
                    id: "d3d12_sdk".to_owned(),
                    label: "D3D12 Agility SDK".to_owned(),
                    status: CheckStatus::Warning,
                    summary: "Needed on Windows 10 for Shader Model 6.6".to_owned(),
                    detail: "Windows 10's built-in Direct3D 12 stops at Shader Model 6.5. Runs MiniVI.exe get-d3d12 (~22 MB).".to_owned(),
                    helper_action: Some("get-d3d12".to_owned()),
                });
            } else {
                items.push(PreflightItem {
                    id: "d3d12_sdk".to_owned(),
                    label: "D3D12 Agility SDK".to_owned(),
                    status: CheckStatus::Optional,
                    summary: "Using Windows 11 built-in Direct3D 12 runtime".to_owned(),
                    detail: "Optional on Windows 11; install via MiniVI.exe get-d3d12 only if needed.".to_owned(),
                    helper_action: Some("get-d3d12".to_owned()),
                });
            }
        }
    }

    // 4. NVIDIA DLSS / Streamline SDK
    match find_streamline(victory_home, build_dir) {
        Some(dir) => match validate_dll(&dir.join("sl.interposer.dll")) {
            Ok(_) => {
                items.push(PreflightItem {
                    id: "dlss_sdk".to_owned(),
                    label: "NVIDIA DLSS & Frame Gen SDK".to_owned(),
                    status: CheckStatus::Ok,
                    summary: "Installed (sl.interposer.dll verified)".to_owned(),
                    detail: "DLSS upscaling and NVIDIA Frame Generation (RTX 40/50) are ready."
                        .to_owned(),
                    helper_action: Some("get-dlss".to_owned()),
                });
            }
            Err(err) => {
                items.push(PreflightItem {
                    id: "dlss_sdk".to_owned(),
                    label: "NVIDIA DLSS & Frame Gen SDK".to_owned(),
                    status: CheckStatus::Corrupt,
                    summary: "sl.interposer.dll appears corrupt".to_owned(),
                    detail: format!("{err} Click Repair to re-run MiniVI.exe get-dlss."),
                    helper_action: Some("get-dlss".to_owned()),
                });
            }
        },
        None => {
            let status = if hw.gpu.supports_dlss {
                CheckStatus::Warning
            } else {
                CheckStatus::Optional
            };
            let summary = if hw.gpu.supports_dlss {
                "Not installed yet (recommended for your RTX GPU)".to_owned()
            } else {
                "Not needed for non-RTX GPUs".to_owned()
            };
            items.push(PreflightItem {
                id: "dlss_sdk".to_owned(),
                label: "NVIDIA DLSS & Frame Gen SDK".to_owned(),
                status,
                summary,
                detail: "Downloads NVIDIA Streamline (~70 MB) into %LOCALAPPDATA%\\victory via MiniVI.exe get-dlss.".to_owned(),
                helper_action: Some("get-dlss".to_owned()),
            });
        }
    }

    // 5. AMD FSR 3 Frame Generation SDK
    match find_fsr(victory_home, build_dir) {
        Some(dir) => {
            let broken = FSR_FILES
                .iter()
                .find_map(|f| validate_dll(&dir.join(f)).err().map(|e| format!("{f}: {e}")));
            if let Some(err) = broken {
                items.push(PreflightItem {
                    id: "fsr_sdk".to_owned(),
                    label: "AMD FSR 3 Frame Generation".to_owned(),
                    status: CheckStatus::Corrupt,
                    summary: "One or more FidelityFX DLLs appear corrupt".to_owned(),
                    detail: err,
                    helper_action: Some("get-fsr".to_owned()),
                });
            } else {
                items.push(PreflightItem {
                    id: "fsr_sdk".to_owned(),
                    label: "AMD FSR 3 Frame Generation".to_owned(),
                    status: CheckStatus::Ok,
                    summary: "Installed (FidelityFX DLLs verified)".to_owned(),
                    detail: "AMD FSR 3 2x frame generation is ready when enabled.".to_owned(),
                    helper_action: Some("get-fsr".to_owned()),
                });
            }
        }
        None => {
            items.push(PreflightItem {
                id: "fsr_sdk".to_owned(),
                label: "AMD FSR 3 Frame Generation".to_owned(),
                status: CheckStatus::Optional,
                summary: "Not installed (optional)".to_owned(),
                detail: "Downloads AMD FidelityFX (~30 MB) into %LOCALAPPDATA%\\victory via MiniVI.exe get-fsr.".to_owned(),
                helper_action: Some("get-fsr".to_owned()),
            });
        }
    }

    // 6. Shader cache / preload status
    let has_cache = victory_home.join("cache").is_dir() || victory_home.join("warmed").is_dir();
    items.push(PreflightItem {
        id: "shader_preload".to_owned(),
        label: "Shader & Pipeline Cache".to_owned(),
        status: if has_cache {
            CheckStatus::Ok
        } else {
            CheckStatus::Optional
        },
        summary: if has_cache {
            "Cache present in %LOCALAPPDATA%\\victory".to_owned()
        } else {
            "No preloaded cache yet (recommended before first launch)".to_owned()
        },
        detail: "Runs fast MiniVI.exe shaders + warm --used (~4 min) to translate shaders and warm used pipelines upfront.".to_owned(),
        helper_action: Some("preload".to_owned()),
    });

    // 7. Mod proxy DLLs beside executable (informational)
    let mod_proxy_dlls = build_dir
        .map(|bd| {
            PROXY_MOD_DLLS
                .iter()
                .filter(|name| bd.join(name).is_file())
                .map(|s| (*s).to_owned())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    PreflightReport {
        ready_to_play: title_dir_valid && build_valid,
        title_dir_valid,
        build_valid,
        victory_home_exists: victory_home.is_dir(),
        items,
        mod_proxy_dlls,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::make_gpu_info;

    fn sample_hw(win10: bool) -> HardwareInfo {
        let gpu = make_gpu_info("NVIDIA GeForce RTX 4060 Ti".to_owned(), 0x10DE, 0, 16303, 8192);
        HardwareInfo {
            gpu: gpu.clone(),
            all_gpus: vec![gpu],
            system_ram_mb: 32768,
            system_ram_gb_label: "32 GB".to_owned(),
            os_name: if win10 { "Windows 10" } else { "Windows 11" }.to_owned(),
            os_build: if win10 { 19045 } else { 26100 },
            is_windows_10: win10,
            cpu_logical_cores: 16,
            cpu_name: "Intel Core i7-13700F".to_owned(),
            gpu_driver: Some("621.24".to_owned()),
        }
    }

    #[test]
    fn detects_missing_title_and_corrupt_dll() {
        let temp = tempfile::tempdir().unwrap();
        let build_exe = temp.path().join("MiniVI.exe");
        std::fs::write(&build_exe, b"MZfake").unwrap();

        let home = temp.path().join("victory");
        let sl = home.join("nvidia-sdk").join("Streamline").join("bin").join("x64");
        std::fs::create_dir_all(&sl).unwrap();
        std::fs::write(sl.join("sl.interposer.dll"), b"<html>404</html>").unwrap();

        let report = run_preflight_with_home(
            Some(temp.path().to_str().unwrap()),
            None,
            Some(build_exe.to_str().unwrap()),
            &sample_hw(true),
            &home,
        );
        assert!(!report.title_dir_valid);
        assert!(report.build_valid);
        assert!(!report.ready_to_play);
        let dlss = report.items.iter().find(|i| i.id == "dlss_sdk").unwrap();
        assert_eq!(dlss.status, CheckStatus::Corrupt);
        let d3d12 = report.items.iter().find(|i| i.id == "d3d12_sdk").unwrap();
        assert_eq!(d3d12.status, CheckStatus::Warning);
    }

    #[test]
    fn valid_title_and_dlls_report_ready_in_shared_victory_home() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("MicrosoftGame.config"),
            r#"<Game configVersion="1"><ExecutableList><Executable Name="sample_title.exe" /></ExecutableList></Game>"#,
        )
        .unwrap();
        std::fs::write(temp.path().join("sample_title.exe"), b"MZ").unwrap();
        let build_exe = temp.path().join("MiniVI.exe");
        std::fs::write(&build_exe, b"MZ").unwrap();

        let victory_home = temp.path().join("victory");
        let sl = victory_home
            .join("nvidia-sdk")
            .join("Streamline")
            .join("bin")
            .join("x64");
        std::fs::create_dir_all(&sl).unwrap();
        let mut fake_dll = vec![0u8; 2048];
        fake_dll[0] = b'M';
        fake_dll[1] = b'Z';
        std::fs::write(sl.join("sl.interposer.dll"), &fake_dll).unwrap();

        let report = run_preflight_with_home(
            Some(temp.path().to_str().unwrap()),
            None,
            Some(build_exe.to_str().unwrap()),
            &sample_hw(false),
            &victory_home,
        );
        assert!(report.ready_to_play);
        let dlss = report.items.iter().find(|i| i.id == "dlss_sdk").unwrap();
        assert_eq!(dlss.status, CheckStatus::Ok);
    }

    #[test]
    fn rejects_title_exe_selected_as_active_build() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("MicrosoftGame.config"),
            r#"<Game configVersion="1"><ExecutableList><Executable Name="sample_title.exe" /></ExecutableList></Game>"#,
        )
        .unwrap();
        let title_exe = temp.path().join("sample_title.exe");
        std::fs::write(&title_exe, b"MZ").unwrap();
        let victory_home = temp.path().join("victory");

        let report = run_preflight_with_home(
            Some(temp.path().to_str().unwrap()),
            None,
            Some(title_exe.to_str().unwrap()),
            &sample_hw(false),
            &victory_home,
        );
        assert!(!report.build_valid);
        assert!(!report.ready_to_play);
        let build_item = report
            .items
            .iter()
            .find(|i| i.id == "victory_build")
            .unwrap();
        assert_eq!(build_item.status, CheckStatus::Corrupt);
    }

    #[test]
    fn warns_on_gpus_without_dx12_mesh_shaders_only() {
        let temp = tempfile::tempdir().unwrap();
        let victory_home = temp.path().join("victory");

        let rtx_report = run_preflight_with_home(None, None, None, &sample_hw(false), &victory_home);
        assert!(rtx_report.items.iter().all(|i| i.id != "gpu_mesh_shaders"));

        let mut gtx_hw = sample_hw(false);
        gtx_hw.gpu = crate::hardware::make_gpu_info(
            "NVIDIA GeForce GTX 1080 Ti".to_owned(),
            0x10DE,
            0,
            11264,
            8192,
        );
        let gtx_report = run_preflight_with_home(None, None, None, &gtx_hw, &victory_home);
        let warn_item = gtx_report
            .items
            .iter()
            .find(|i| i.id == "gpu_mesh_shaders")
            .expect("GTX 1080 Ti should emit gpu_mesh_shaders warning");
        assert_eq!(warn_item.status, CheckStatus::Warning);
        assert!(warn_item.summary.contains("Feature Level 12_2"));
    }

    #[test]
    fn preflight_flags_wrong_game_folder_and_installer_exe_with_clear_guidance() {
        let victory_home = tempfile::tempdir().unwrap();

        // Wrong folder: launcher source folder
        let src_dir = tempfile::tempdir().unwrap();
        std::fs::write(src_dir.path().join("package.json"), "{}").unwrap();
        let report_dir = run_preflight_with_home(
            Some(src_dir.path().to_str().unwrap()),
            None,
            None,
            &sample_hw(false),
            victory_home.path(),
        );
        assert!(!report_dir.title_dir_valid);
        let item_dir = report_dir
            .items
            .iter()
            .find(|i| i.id == "title_dir")
            .unwrap();
        assert_eq!(item_dir.label, "Game Folder");
        assert_eq!(item_dir.status, CheckStatus::Missing);
        assert!(item_dir.summary.contains("Wrong folder selected"));
        assert!(item_dir.detail.contains("source folder"));

        // Wrong exe: setup/installer exe
        let exe_dir = tempfile::tempdir().unwrap();
        let setup_exe = exe_dir.path().join("MiniVI-Launcher-setup.exe");
        std::fs::write(&setup_exe, b"MZ").unwrap();
        let report_exe = run_preflight_with_home(
            Some(exe_dir.path().to_str().unwrap()),
            Some(setup_exe.to_str().unwrap()),
            None,
            &sample_hw(false),
            victory_home.path(),
        );
        assert!(!report_exe.title_dir_valid);
        let item_exe = report_exe
            .items
            .iter()
            .find(|i| i.id == "title_dir")
            .unwrap();
        assert_eq!(item_exe.label, "Game Folder");
        assert_eq!(item_exe.status, CheckStatus::Corrupt);
        assert!(item_exe.detail.contains("MicrosoftGame.config"));
    }

    #[test]
    fn formats_windows_commit_headroom_and_warns_below_console_thresholds() {
        let gib = 1024_u64 * 1024 * 1024;
        // 42.5 GB available -> Ok on Series X
        let plenty = CommitMemoryInfo {
            available_bytes: (42.5 * gib as f64) as u64,
            limit_bytes: 64 * gib,
            used_bytes: (21.5 * gib as f64) as u64,
        };
        let ok_item = build_virtual_memory_preflight_item(plenty, "series-x");
        assert_eq!(ok_item.id, "windows_commit");
        assert_eq!(ok_item.label, "Windows Virtual Memory (Commit)");
        assert_eq!(ok_item.status, CheckStatus::Ok);
        assert!(ok_item.summary.contains("42.5 GB available"));

        // 22.0 GB available -> Warning on Series X (< 26 GB), Ok on Series S (>= 18 GB)
        let mid = CommitMemoryInfo {
            available_bytes: 22 * gib,
            limit_bytes: 32 * gib,
            used_bytes: 10 * gib,
        };
        let sx_warn = build_virtual_memory_preflight_item(mid, "series-x");
        assert_eq!(sx_warn.status, CheckStatus::Warning);
        assert!(sx_warn.detail.contains("22.0 GB commit left"));
        assert!(sx_warn.detail.contains("0xC0000409"));
        assert!(sx_warn.detail.contains("System Managed pagefile"));

        let ss_ok = build_virtual_memory_preflight_item(mid, "series-s");
        assert_eq!(ss_ok.status, CheckStatus::Ok);

        // 12.5 GB available -> Warning on Series S (< 18 GB), never blocks ready_to_play
        let tiny = CommitMemoryInfo {
            available_bytes: (12.5 * gib as f64) as u64,
            limit_bytes: 24 * gib,
            used_bytes: (11.5 * gib as f64) as u64,
        };
        let ss_warn = build_virtual_memory_preflight_item(tiny, "series-s");
        assert_eq!(ss_warn.status, CheckStatus::Warning);
        assert!(ss_warn.detail.contains("12.5 GB commit left"));

        // Verify low commit never blocks ready_to_play
        let game_dir = tempfile::tempdir().unwrap();
        let game_exe = game_dir.path().join("GameTitle.exe");
        std::fs::write(&game_exe, b"MZfakegame").unwrap();
        let build_dir = tempfile::tempdir().unwrap();
        let build_exe = build_dir.path().join("MiniVI.exe");
        std::fs::write(&build_exe, b"MZfakebuild").unwrap();
        let home = tempfile::tempdir().unwrap();

        let report = run_preflight_with_home_and_console(
            Some(game_dir.path().to_str().unwrap()),
            Some(game_exe.to_str().unwrap()),
            Some(build_exe.to_str().unwrap()),
            &sample_hw(false),
            home.path(),
            "series-x",
            Some(tiny),
        );
        assert!(report.ready_to_play);
        let vm = report
            .items
            .iter()
            .find(|i| i.id == "windows_commit")
            .expect("windows_commit item present");
        assert_eq!(vm.status, CheckStatus::Warning);
    }

    #[test]
    fn agility_sdk_620_required_for_v2_and_calver_2026_12_06_on_win11_but_optional_for_v1() {
        assert!(requires_agility_sdk_620(Some("v2.0.0-alpha.1")));
        assert!(requires_agility_sdk_620(Some("v2.0.0")));
        assert!(requires_agility_sdk_620(Some("2.1.0")));
        assert!(requires_agility_sdk_620(Some("v2026.12.06.01-test.1")));
        assert!(requires_agility_sdk_620(Some("v2026.12.07.01")));
        assert!(requires_agility_sdk_620(Some("v2026.12.08.01")));
        assert!(requires_agility_sdk_620(Some("v2027.01.01.01")));
        assert!(!requires_agility_sdk_620(Some("v2026.12.04.10")));
        assert!(!requires_agility_sdk_620(Some("v2026.12.05.01")));
        assert!(!requires_agility_sdk_620(Some("v1.9.0")));
        assert!(!requires_agility_sdk_620(None));

        let build_dir = tempfile::tempdir().unwrap();
        let build_exe = build_dir.path().join("MiniVI.exe");
        std::fs::write(&build_exe, b"MZfakebuild").unwrap();
        let home = tempfile::tempdir().unwrap();
        let win11_hw = sample_hw(false);

        // 1. Older CalVer v1.x (`v2026.12.04.10`, `v2026.12.05.01`) on Windows 11 with missing
        //    D3D12Core.dll remains Optional
        for v1_tag in ["v2026.12.04.10", "v2026.12.05.01"] {
            let r_v1 = run_preflight_with_home_console_and_version(
                None,
                None,
                Some(build_exe.to_str().unwrap()),
                Some(v1_tag),
                &win11_hw,
                home.path(),
                "series-x",
                None,
            );
            let sdk_v1 = r_v1.items.iter().find(|i| i.id == "d3d12_sdk").unwrap();
            assert_eq!(sdk_v1.status, CheckStatus::Optional, "expected Optional for {v1_tag}");
        }

        // 2. v2.0 (`v2.0.0-alpha.1`, `v2026.12.06.01-test.1`, `v2026.12.08.01`) on Windows 11 with
        //    missing D3D12Core.dll -> Warning (not Optional)
        for v2_tag in ["v2.0.0-alpha.1", "v2026.12.06.01-test.1", "v2026.12.08.01"] {
            let r_v2_missing = run_preflight_with_home_console_and_version(
                None,
                None,
                Some(build_exe.to_str().unwrap()),
                Some(v2_tag),
                &win11_hw,
                home.path(),
                "series-x",
                None,
            );
            let sdk_v2_missing = r_v2_missing
                .items
                .iter()
                .find(|i| i.id == "d3d12_sdk")
                .unwrap();
            assert_eq!(
                sdk_v2_missing.status,
                CheckStatus::Warning,
                "expected Warning for {v2_tag}"
            );
            assert!(sdk_v2_missing.detail.contains("1.620+"));
            assert!(sdk_v2_missing.detail.contains("get-d3d12"));
        }

        // Helper to craft a valid synthetic D3D12Core.dll with VS_FIXEDFILEINFO version 1.<minor>
        let make_agility_dll = |minor: u32| -> Vec<u8> {
            let mut bytes = vec![0u8; 2048];
            bytes[0] = b'M';
            bytes[1] = b'Z';
            let sig = 0xFEEF_04BD_u32.to_le_bytes();
            let ms = ((1u32 << 16) | (minor & 0xffff)).to_le_bytes();
            bytes[256..260].copy_from_slice(&sig);
            bytes[264..268].copy_from_slice(&ms);
            bytes
        };

        let d3d12_dir = build_dir.path().join("D3D12");
        std::fs::create_dir_all(&d3d12_dir).unwrap();
        let dll_path = d3d12_dir.join("D3D12Core.dll");

        // 3. v2.0 CalVer (`v2026.12.06.01-test.1` & `v2026.12.08.01`) with Agility SDK 1.614 (< 620) -> Warning
        std::fs::write(&dll_path, make_agility_dll(614)).unwrap();
        for v2_tag in ["v2.0.0", "v2026.12.06.01-test.1", "v2026.12.08.01"] {
            let r_v2_old = run_preflight_with_home_console_and_version(
                None,
                None,
                Some(build_exe.to_str().unwrap()),
                Some(v2_tag),
                &win11_hw,
                home.path(),
                "series-x",
                None,
            );
            let sdk_v2_old = r_v2_old.items.iter().find(|i| i.id == "d3d12_sdk").unwrap();
            assert_eq!(sdk_v2_old.status, CheckStatus::Warning, "expected Warning for {v2_tag}");
            assert!(sdk_v2_old.summary.contains("1.614"));
            assert!(sdk_v2_old.detail.contains("1.620+"));
        }

        // 4. v2.0 CalVer with Agility SDK 1.620 (>= 620) -> Ok
        std::fs::write(&dll_path, make_agility_dll(620)).unwrap();
        for v2_tag in ["v2.0.0-alpha.1", "v2026.12.06.01-test.1", "v2026.12.08.01"] {
            let r_v2_ok = run_preflight_with_home_console_and_version(
                None,
                None,
                Some(build_exe.to_str().unwrap()),
                Some(v2_tag),
                &win11_hw,
                home.path(),
                "series-x",
                None,
            );
            let sdk_v2_ok = r_v2_ok.items.iter().find(|i| i.id == "d3d12_sdk").unwrap();
            assert_eq!(sdk_v2_ok.status, CheckStatus::Ok, "expected Ok for {v2_tag}");
            assert!(sdk_v2_ok.summary.contains("1.620"));
        }
    }
}
