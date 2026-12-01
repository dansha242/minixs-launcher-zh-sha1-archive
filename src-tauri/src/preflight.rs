use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::runtime_home_candidates;
use crate::hardware::HardwareInfo;

const TITLE_EXE_NAME: &str = "game_scarlett_master.exe";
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

fn find_streamline(runtime_homes: &[PathBuf], build_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for env_key in ["MINIVI_STREAMLINE_DIR", "VICTORY_STREAMLINE_DIR"] {
        if let Ok(env_dir) = std::env::var(env_key) {
            if !env_dir.trim().is_empty() {
                candidates.push(PathBuf::from(env_dir));
            }
        }
    }
    for home in runtime_homes {
        candidates.push(
            home.join("nvidia-sdk")
                .join("Streamline")
                .join("bin")
                .join("x64"),
        );
    }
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

fn find_fsr(runtime_homes: &[PathBuf], build_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for env_key in ["MINIVI_FIDELITYFX_DIR", "VICTORY_FIDELITYFX_DIR"] {
        if let Ok(env_dir) = std::env::var(env_key) {
            if !env_dir.trim().is_empty() {
                candidates.push(PathBuf::from(env_dir));
            }
        }
    }
    for home in runtime_homes {
        candidates.push(home.join("amd-fidelityfx"));
    }
    if let Some(bd) = build_dir {
        candidates.push(bd.join("fidelityfx"));
        candidates.push(bd.join("amd-sdk").join("FidelityFX").join("bin"));
        candidates.push(bd.to_path_buf());
    }
    candidates
        .into_iter()
        .find(|d| FSR_FILES.iter().all(|f| d.join(f).is_file()))
}

pub fn run_preflight(
    title_dir: Option<&str>,
    build_exe: Option<&str>,
    hw: &HardwareInfo,
) -> PreflightReport {
    let homes = runtime_home_candidates(build_exe.map(Path::new));
    run_preflight_with_homes(title_dir, build_exe, hw, &homes)
}

pub fn run_preflight_with_home(
    title_dir: Option<&str>,
    build_exe: Option<&str>,
    hw: &HardwareInfo,
    victory_home: &Path,
) -> PreflightReport {
    run_preflight_with_homes(title_dir, build_exe, hw, &[victory_home.to_path_buf()])
}

pub fn run_preflight_with_homes(
    title_dir: Option<&str>,
    build_exe: Option<&str>,
    hw: &HardwareInfo,
    runtime_homes: &[PathBuf],
) -> PreflightReport {
    let mut items = Vec::new();

    // 1. Title folder check (strictly read-only check for game_scarlett_master.exe)
    let title_dir_valid = match title_dir.filter(|s| !s.trim().is_empty()) {
        Some(dir) => {
            let exe = Path::new(dir).join(TITLE_EXE_NAME);
            if exe.is_file() {
                items.push(PreflightItem {
                    id: "title_dir".to_owned(),
                    label: "Title Folder".to_owned(),
                    status: CheckStatus::Ok,
                    summary: format!("Found {TITLE_EXE_NAME} (read-only verified)"),
                    detail: "Your title files are never copied or modified by the launcher."
                        .to_owned(),
                    helper_action: None,
                });
                true
            } else {
                items.push(PreflightItem {
                    id: "title_dir".to_owned(),
                    label: "Title Folder".to_owned(),
                    status: CheckStatus::Missing,
                    summary: format!("{TITLE_EXE_NAME} was not found in the selected folder"),
                    detail: "Pick the folder that directly contains game_scarlett_master.exe."
                        .to_owned(),
                    helper_action: None,
                });
                false
            }
        }
        None => {
            items.push(PreflightItem {
                id: "title_dir".to_owned(),
                label: "Title Folder".to_owned(),
                status: CheckStatus::Missing,
                summary: "No title folder selected yet".to_owned(),
                detail: "Choose the folder containing your game_scarlett_master.exe dump."
                    .to_owned(),
                helper_action: None,
            });
            false
        }
    };

    // 2. Active MiniVI build check (supports both minivi.exe and victory.exe)
    let build_path = build_exe.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    let build_dir = build_path.as_deref().and_then(Path::parent);
    let build_valid = match &build_path {
        Some(p) if p.is_file() => {
            let bin_name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            items.push(PreflightItem {
                id: "victory_build".to_owned(),
                label: "MiniVI Runtime Build".to_owned(),
                status: CheckStatus::Ok,
                summary: format!("Active build is ready ({bin_name})"),
                detail: "Supports both minivi.exe and victory.exe naming seamlessly.".to_owned(),
                helper_action: None,
            });
            true
        }
        Some(_) => {
            items.push(PreflightItem {
                id: "victory_build".to_owned(),
                label: "MiniVI Runtime Build".to_owned(),
                status: CheckStatus::Missing,
                summary: "Selected build file no longer exists on disk".to_owned(),
                detail: "Build from source on the Play screen or pick a local executable."
                    .to_owned(),
                helper_action: None,
            });
            false
        }
        None => {
            items.push(PreflightItem {
                id: "victory_build".to_owned(),
                label: "MiniVI Runtime Build".to_owned(),
                status: CheckStatus::Missing,
                summary: "No MiniVI build compiled or selected".to_owned(),
                detail: "Build MiniVI locally on the Play screen or pick an existing local executable."
                    .to_owned(),
                helper_action: None,
            });
            false
        }
    };

    // 3. D3D12 Agility SDK (Required on Windows 10, optional on Windows 11)
    let agility_path = build_dir.map(|d| d.join("D3D12").join("D3D12Core.dll"));
    match agility_path {
        Some(ref p) if p.is_file() => match validate_dll(p) {
            Ok(_) => {
                let ver = read_agility_version(p)
                    .map(|v| format!("Agility SDK 1.{v}"))
                    .unwrap_or_else(|| "D3D12Core.dll present".to_owned());
                items.push(PreflightItem {
                    id: "d3d12_sdk".to_owned(),
                    label: "D3D12 Agility SDK".to_owned(),
                    status: CheckStatus::Ok,
                    summary: format!("Installed ({ver})"),
                    detail: "Microsoft's newer Direct3D 12 runtime is placed beside the runtime executable."
                        .to_owned(),
                    helper_action: Some("get-d3d12".to_owned()),
                });
            }
            Err(err) => {
                items.push(PreflightItem {
                    id: "d3d12_sdk".to_owned(),
                    label: "D3D12 Agility SDK".to_owned(),
                    status: CheckStatus::Corrupt,
                    summary: "D3D12Core.dll appears damaged or incomplete".to_owned(),
                    detail: format!("{err} Click Repair D3D12 to replace it."),
                    helper_action: Some("get-d3d12".to_owned()),
                });
            }
        },
        _ => {
            if hw.is_windows_10 {
                items.push(PreflightItem {
                    id: "d3d12_sdk".to_owned(),
                    label: "D3D12 Agility SDK".to_owned(),
                    status: CheckStatus::Warning,
                    summary: "Needed on Windows 10 for Shader Model 6.6".to_owned(),
                    detail: "Windows 10's built-in Direct3D 12 stops at Shader Model 6.5. Click Install D3D12 SDK (~22 MB).".to_owned(),
                    helper_action: Some("get-d3d12".to_owned()),
                });
            } else {
                items.push(PreflightItem {
                    id: "d3d12_sdk".to_owned(),
                    label: "D3D12 Agility SDK".to_owned(),
                    status: CheckStatus::Optional,
                    summary: "Using Windows 11 built-in Direct3D 12 runtime".to_owned(),
                    detail: "Optional on Windows 11; install only if you see a shader model or D3D12 runtime error.".to_owned(),
                    helper_action: Some("get-d3d12".to_owned()),
                });
            }
        }
    }

    // 4. NVIDIA DLSS / Streamline SDK
    match find_streamline(runtime_homes, build_dir) {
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
                    detail: format!("{err} Click Repair DLSS to re-fetch from NVIDIA."),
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
                detail: "Downloads NVIDIA Streamline (~70 MB) via built-in get-dlss helper.".to_owned(),
                helper_action: Some("get-dlss".to_owned()),
            });
        }
    }

    // 5. AMD FSR 3 Frame Generation SDK
    match find_fsr(runtime_homes, build_dir) {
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
                detail: "Downloads AMD FidelityFX (~30 MB) for 2x frame generation on GPUs without native DLSS FG.".to_owned(),
                helper_action: Some("get-fsr".to_owned()),
            });
        }
    }

    // 6. Shader cache / preload status
    let has_cache = runtime_homes
        .iter()
        .any(|h| h.join("cache").is_dir() || h.join("warmed").is_dir());
    items.push(PreflightItem {
        id: "shader_preload".to_owned(),
        label: "Shader & Pipeline Cache".to_owned(),
        status: if has_cache {
            CheckStatus::Ok
        } else {
            CheckStatus::Optional
        },
        summary: if has_cache {
            "Shader / pipeline cache detected".to_owned()
        } else {
            "No preloaded cache yet (recommended before first launch)".to_owned()
        },
        detail: "Preloading translates shaders and warms pipelines upfront to eliminate in-game stutter. Safe to stop and resume.".to_owned(),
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
        victory_home_exists: runtime_homes.iter().any(|h| h.is_dir()),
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
        }
    }

    #[test]
    fn detects_missing_title_and_corrupt_dll() {
        let temp = tempfile::tempdir().unwrap();
        let build_exe = temp.path().join("minivi.exe");
        std::fs::write(&build_exe, b"MZfake").unwrap();

        let home = temp.path().join("minivi_home");
        let sl = home.join("nvidia-sdk").join("Streamline").join("bin").join("x64");
        std::fs::create_dir_all(&sl).unwrap();
        std::fs::write(sl.join("sl.interposer.dll"), b"<html>404</html>").unwrap();

        let report = run_preflight_with_home(
            Some(temp.path().to_str().unwrap()),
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
    fn valid_title_and_dlls_report_ready_across_dual_homes() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("game_scarlett_master.exe"), b"MZ").unwrap();
        let build_exe = temp.path().join("minivi.exe");
        std::fs::write(&build_exe, b"MZ").unwrap();

        let minivi_home = temp.path().join("minivi");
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

        let report = run_preflight_with_homes(
            Some(temp.path().to_str().unwrap()),
            Some(build_exe.to_str().unwrap()),
            &sample_hw(false),
            &[minivi_home, victory_home],
        );
        assert!(report.ready_to_play);
        let dlss = report.items.iter().find(|i| i.id == "dlss_sdk").unwrap();
        assert_eq!(dlss.status, CheckStatus::Ok);
    }
}
