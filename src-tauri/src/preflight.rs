use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::config::{
    is_disallowed_game_exe_name, launcher_data_dir, looks_like_title_executable,
    resolve_title_executable, validate_game_dir_path, validate_game_dir_structure, victory_home_dir,
};
use crate::hardware::{GpuVendor, HardwareInfo};

const FSR_FILES: [&str; 2] = [
    "amd_fidelityfx_loader_dx12.dll",
    "amd_fidelityfx_framegeneration_dx12.dll",
];
const XESS_FILES: [&str; 2] = ["libxess_fg.dll", "libxell.dll"];
pub const PC_FSR_UPSCALER_FILES: [&str; 2] = [
    "amd_fidelityfx_loader_dx12.dll",
    "amd_fidelityfx_upscaler_dx12.dll",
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
    pub helper_action: Option<String>, // "get-dlss" | "get-fsr" | "get-d3d12" | "get-mfg" | "preload" | "nv-profile"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightReport {
    pub ready_to_play: bool,
    pub title_dir_valid: bool,
    pub build_valid: bool,
    pub victory_home_exists: bool,
    #[serde(default)]
    pub is_v2_build: bool,
    #[serde(default)]
    pub xess_fg_installed: bool,
    #[serde(default)]
    pub xess_fg_expected_dir: Option<String>,
    #[serde(default)]
    pub pc_host_upscaler_installed: bool,
    #[serde(default)]
    pub dlss_sdk_installed: bool,
    #[serde(default)]
    pub mfg_unlocker_installed: bool,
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
pub fn read_agility_version(path: &Path) -> Option<u32> {
    let bytes = std::fs::read(path).ok()?;
    let signature = 0xFEEF_04BD_u32.to_le_bytes();
    let at = bytes.windows(4).position(|w| w == signature)?;
    let most = u32::from_le_bytes(bytes.get(at + 8..at + 12)?.try_into().ok()?);
    let (major, minor) = (most >> 16, most & 0xffff);
    (major == 1 && minor >= 600).then_some(minor)
}

/// Reads an exported `D3D12SDKVersion` `u32` symbol from a Windows PE executable (`MiniVI.exe`),
/// returning `Some(620)` etc. when present. Safely returns `None` for non-PE or non-exporting files.
pub fn read_exe_d3d12_sdk_version(exe_path: &Path) -> Option<u32> {
    let bytes = std::fs::read(exe_path).ok()?;
    if bytes.len() < 0x40 || &bytes[..2] != b"MZ" {
        return None;
    }
    let read_u16 = |off: usize| -> Option<u16> {
        Some(u16::from_le_bytes(bytes.get(off..off + 2)?.try_into().ok()?))
    };
    let read_u32 = |off: usize| -> Option<u32> {
        Some(u32::from_le_bytes(bytes.get(off..off + 4)?.try_into().ok()?))
    };

    let pe_off = read_u32(0x3c)? as usize;
    if bytes.get(pe_off..pe_off + 4)? != b"PE\0\0" {
        return None;
    }
    let coff_off = pe_off + 4;
    let num_sections = read_u16(coff_off + 2)? as usize;
    let opt_size = read_u16(coff_off + 16)? as usize;
    let opt_off = coff_off + 20;
    let magic = read_u16(opt_off)?;
    let (num_dirs_off, data_dirs_off) = match magic {
        0x20b => (opt_off + 108, opt_off + 112), // PE32+ (x64)
        0x10b => (opt_off + 92, opt_off + 96),   // PE32 (x86)
        _ => return None,
    };
    if read_u32(num_dirs_off)? == 0 {
        return None;
    }
    let export_rva = read_u32(data_dirs_off)?;
    if export_rva == 0 {
        return None;
    }

    let sec_table_off = opt_off.checked_add(opt_size)?;
    let mut sections: Vec<(u32, u32, u32)> = Vec::with_capacity(num_sections.min(128));
    for i in 0..num_sections.min(128) {
        let s = sec_table_off.checked_add(i * 40)?;
        let vsize = read_u32(s + 8)?;
        let vaddr = read_u32(s + 12)?;
        let rsize = read_u32(s + 16)?;
        let rptr = read_u32(s + 20)?;
        let span = rsize.max(vsize);
        if span > 0 {
            sections.push((vaddr, span, rptr));
        }
    }
    let rva_to_off = |rva: u32| -> Option<usize> {
        for &(vaddr, span, rptr) in &sections {
            if rva >= vaddr && rva < vaddr.saturating_add(span) {
                let off = (rptr as usize).checked_add((rva - vaddr) as usize)?;
                if off < bytes.len() {
                    return Some(off);
                }
            }
        }
        None
    };

    let exp_off = rva_to_off(export_rva)?;
    let num_names = read_u32(exp_off + 24)? as usize;
    let funcs_off = rva_to_off(read_u32(exp_off + 28)?)?;
    let names_off = rva_to_off(read_u32(exp_off + 32)?)?;
    let ords_off = rva_to_off(read_u32(exp_off + 36)?)?;

    for i in 0..num_names.min(4096) {
        let name_rva = read_u32(names_off + i * 4)?;
        let Some(name_off) = rva_to_off(name_rva) else {
            continue;
        };
        let rest = bytes.get(name_off..name_off.saturating_add(32).min(bytes.len()))?;
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        if &rest[..end] == b"D3D12SDKVersion" {
            let ord = read_u16(ords_off + i * 2)? as usize;
            let sym_rva = read_u32(funcs_off + ord * 4)?;
            let sym_off = rva_to_off(sym_rva)?;
            let sdk_ver = read_u32(sym_off)?;
            return (sdk_ver >= 600 && sdk_ver < 10_000).then_some(sdk_ver);
        }
    }
    None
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

/// Locates `MFGUnlocker.dll` (installed via `MiniXS.exe get-mfg` into
/// `%LOCALAPPDATA%\victory\mfg-unlocker\MFGUnlocker.dll`, or via `LARP_MFG_UNLOCKER_DLL`).
pub fn find_mfg_unlocker(victory_home: &Path, build_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(env_path) = std::env::var("LARP_MFG_UNLOCKER_DLL") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            candidates.push(p.clone());
            candidates.push(p.join("MFGUnlocker.dll"));
        }
    }
    candidates.push(victory_home.join("mfg-unlocker").join("MFGUnlocker.dll"));
    if let Some(bd) = build_dir {
        candidates.push(bd.join("mfg-unlocker").join("MFGUnlocker.dll"));
        candidates.push(bd.join("MFGUnlocker.dll"));
    }
    candidates.into_iter().find(|p| p.is_file())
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

/// Locates Intel XeSS SDK 3.0 Frame Generation DLLs (`libxess_fg.dll` and `libxell.dll`) in
/// `<LARP_XESS_PATH>` (if provided or set in the process environment) or `<build_dir>\xess\`.
pub fn find_xess_fg_dir(build_dir: Option<&Path>, custom_xess_path: Option<&str>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(custom) = custom_xess_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(custom);
        candidates.push(p.clone());
        candidates.push(p.join("xess"));
    }
    if let Ok(env_dir) = std::env::var("LARP_XESS_PATH") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            candidates.push(p.clone());
            candidates.push(p.join("xess"));
        }
    }
    if let Some(bd) = build_dir {
        candidates.push(bd.join("xess"));
        candidates.push(bd.to_path_buf());
    }
    candidates
        .into_iter()
        .find(|d| XESS_FILES.iter().all(|f| d.join(f).is_file()))
}

/// Locates a PC host upscaler required by Intel XeSS FG on non-NVIDIA (AMD/Intel) GPUs so
/// MiniXS can capture depth & motion vectors:
/// 1. `LARP_FSR_PATH` (from custom env vars or process env) containing PC
///    `amd_fidelityfx_loader_dx12.dll` + `amd_fidelityfx_upscaler_dx12.dll` (or `amd_fidelityfx_dx12.dll`).
/// 2. `<victory_home>\amd-fidelityfx` (default target of `MiniXS.exe get-fsr`, which MiniXS
///    auto-discovers for `LARP_FSR_PATH` without manual env vars).
/// 3. `<build_dir>\dittosr`, `<build_dir>\fsr`, or `<build_dir>\fidelityfx`.
pub fn find_pc_host_upscaler_for_xess(
    victory_home: Option<&Path>,
    build_dir: Option<&Path>,
    custom_fsr_path: Option<&str>,
) -> Option<PathBuf> {
    let dir_has_pc_upscaler = |dir: &Path| -> bool {
        PC_FSR_UPSCALER_FILES.iter().all(|f| dir.join(f).is_file())
            || dir.join("amd_fidelityfx_dx12.dll").is_file()
    };

    if let Some(custom) = custom_fsr_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(custom);
        if dir_has_pc_upscaler(&p) {
            return Some(p);
        }
    }
    if let Ok(env_dir) = std::env::var("LARP_FSR_PATH") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if dir_has_pc_upscaler(&p) {
                return Some(p);
            }
        }
    }
    if let Some(vh) = victory_home {
        let fidelityfx = vh.join("amd-fidelityfx");
        if dir_has_pc_upscaler(&fidelityfx) {
            return Some(fidelityfx);
        }
    }
    if let Some(bd) = build_dir {
        for subdir in ["dittosr", "fsr", "fidelityfx"] {
            let candidate = bd.join(subdir);
            if dir_has_pc_upscaler(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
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
                "Non-blocking warning: low live Windows commit headroom ({avail_gb:.1} GB commit left). Windows only counts your pagefile's Initial size toward live commit until it grows (so e.g. 16 GB min / 32 GB max can still show yellow unless Initial is raised to 32 GB or set to System Managed). Even with free physical RAM, keeping a System Managed pagefile (or 32 GB Initial) prevents in-world OOM / 0xC0000409 crashes."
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
    crate::config::is_minivi_v2_version(build_version)
}

/// Returns `true` when either the build's version tag (`v2.*` or CalVer `>= v2026.12.06`) OR
/// the PE `D3D12SDKVersion` export inside `MiniVI.exe` requires Agility SDK `1.620+`.
pub fn build_requires_agility_sdk_620(
    build_version: Option<&str>,
    build_exe: Option<&Path>,
) -> bool {
    if requires_agility_sdk_620(build_version) {
        return true;
    }
    build_exe
        .and_then(read_exe_d3d12_sdk_version)
        .is_some_and(|v| v >= MINIVI_V2_MIN_AGILITY_SDK_VERSION)
}

/// Shared launcher cache folder for D3D12 Agility SDK `1.620+` (`<launcher_data>/d3d12-agility-1.620`).
pub fn shared_agility_cache_dir() -> PathBuf {
    launcher_data_dir().join("d3d12-agility-1.620")
}

/// Returns the detected Agility SDK minor version (`>= 620`) if `d3d12_dir/D3D12Core.dll` is
/// present, passes PE header/size validation, and reports version `>= 1.620`.
pub fn valid_agility_sdk_620_version(d3d12_dir: &Path) -> Option<u32> {
    let core = d3d12_dir.join("D3D12Core.dll");
    if !core.is_file() || validate_dll(&core).is_err() {
        return None;
    }
    read_agility_version(&core).filter(|&v| v >= MINIVI_V2_MIN_AGILITY_SDK_VERSION)
}

fn copy_d3d12_dir_contents(src_dir: &Path, dst_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst_dir)
        .map_err(|e| format!("Could not create {}: {e}", dst_dir.display()))?;
    let entries = std::fs::read_dir(src_dir)
        .map_err(|e| format!("Could not read {}: {e}", src_dir.display()))?;
    for entry in entries.flatten() {
        let src_path = entry.path();
        if !src_path.is_file() {
            continue;
        }
        let Some(name) = src_path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.ends_with(".part") || name.ends_with(".tmp") {
            continue;
        }
        let dst_path = dst_dir.join(name);
        std::fs::copy(&src_path, &dst_path).map_err(|e| {
            format!(
                "Could not copy {} to {}: {e}",
                src_path.display(),
                dst_path.display()
            )
        })?;
    }
    if valid_agility_sdk_620_version(dst_dir).is_none() {
        return Err(format!(
            "Copied D3D12 files into {}, but D3D12Core.dll did not validate as Agility SDK 1.620+.",
            dst_dir.display()
        ));
    }
    Ok(())
}

/// Saves a validated `>= 1.620` `D3D12/` directory into the shared launcher cache if the cache is
/// empty or holds an older version.
pub fn save_agility_sdk_to_cache(src_d3d12_dir: &Path, cache_dir: &Path) -> bool {
    let Some(src_ver) = valid_agility_sdk_620_version(src_d3d12_dir) else {
        return false;
    };
    if let Some(cached_ver) = valid_agility_sdk_620_version(cache_dir) {
        if cached_ver >= src_ver {
            return true;
        }
    }
    copy_d3d12_dir_contents(src_d3d12_dir, cache_dir).is_ok()
}

/// Attempts to satisfy `<build_dir>/D3D12/D3D12Core.dll` (`>= 1.620`) strictly from local sources:
/// 1. Already valid in `<build_dir>/D3D12` -> opportunistically warms `cache_dir` and returns `Ok(true)`.
/// 2. Valid in `cache_dir` -> copies into `<build_dir>/D3D12` and returns `Ok(true)`.
/// 3. Valid in any sibling `<builds_root>/*/D3D12/` -> saves into `cache_dir` AND copies into `<build_dir>/D3D12`, returning `Ok(true)`.
/// 4. Otherwise returns `Ok(false)` so the caller can invoke `<build_dir>/MiniVI.exe get-d3d12`.
pub fn provision_agility_sdk_from_local_sources(
    build_dir: &Path,
    cache_dir: &Path,
    builds_root: &Path,
) -> Result<bool, String> {
    let target_d3d12 = build_dir.join("D3D12");
    if valid_agility_sdk_620_version(&target_d3d12).is_some() {
        save_agility_sdk_to_cache(&target_d3d12, cache_dir);
        return Ok(true);
    }

    if valid_agility_sdk_620_version(cache_dir).is_some() {
        copy_d3d12_dir_contents(cache_dir, &target_d3d12)?;
        return Ok(true);
    }

    // Search sibling build folders (`builds/*/D3D12`) for the newest valid >= 1.620 copy.
    if let Ok(entries) = std::fs::read_dir(builds_root) {
        let mut best: Option<(u32, PathBuf)> = None;
        for entry in entries.flatten() {
            let sibling_dir = entry.path();
            if !sibling_dir.is_dir() || sibling_dir == build_dir {
                continue;
            }
            let sibling_d3d12 = sibling_dir.join("D3D12");
            if let Some(ver) = valid_agility_sdk_620_version(&sibling_d3d12) {
                if best.as_ref().is_none_or(|(best_v, _)| ver > *best_v) {
                    best = Some((ver, sibling_d3d12));
                }
            }
        }
        if let Some((_, best_src)) = best {
            let _ = save_agility_sdk_to_cache(&best_src, cache_dir);
            copy_d3d12_dir_contents(&best_src, &target_d3d12)?;
            return Ok(true);
        }
    }

    Ok(false)
}

/// Ensures any MiniVI v2.0 build has D3D12 Agility SDK `1.620+` placed in `<build_dir>/D3D12/`
/// before launch (or immediately after download):
/// - First copies instantly from `cache_dir` or any sibling `builds/*/D3D12/` with `>= 620`.
/// - If no local copy exists yet, automatically runs `<build_dir>/MiniVI.exe get-d3d12` and caches
///   the installed `D3D12/` directory for future builds.
pub async fn ensure_v2_agility_sdk_provisioned<F>(
    build_exe: &Path,
    build_version: Option<&str>,
    cache_dir: &Path,
    builds_root: &Path,
    mut on_status: F,
) -> Result<bool, String>
where
    F: FnMut(&str),
{
    // The Agility SDK is Microsoft's D3D12 runtime for Windows. Under Wine and Proton, D3D12 comes
    // from vkd3d-proton, so there is nothing to install and nothing to block the launch on.
    if cfg!(not(windows)) || !build_requires_agility_sdk_620(build_version, Some(build_exe)) {
        return Ok(false);
    }
    let build_dir = build_exe
        .parent()
        .ok_or_else(|| "Could not determine build directory for MiniVI.exe.".to_owned())?;

    if provision_agility_sdk_from_local_sources(build_dir, cache_dir, builds_root)? {
        return Ok(true);
    }

    on_status("Installing D3D12 Agility SDK 1.620...");
    let mut cmd = crate::runner::build_command(
        build_exe,
        &["get-d3d12".to_owned()],
        Some(build_dir),
    );

    let output = tokio::time::timeout(Duration::from_secs(120), cmd.output())
        .await
        .map_err(|_| {
            "Timed out installing D3D12 Agility SDK 1.620+ (MiniVI.exe get-d3d12 exceeded 120s)."
                .to_owned()
        })?
        .map_err(|e| format!("Failed to run MiniVI.exe get-d3d12: {e}"))?;

    let target_d3d12 = build_dir.join("D3D12");
    if valid_agility_sdk_620_version(&target_d3d12).is_some() {
        save_agility_sdk_to_cache(&target_d3d12, cache_dir);
        return Ok(true);
    }

    let stderr_tail = String::from_utf8_lossy(&output.stderr);
    let stdout_tail = String::from_utf8_lossy(&output.stdout);
    let detail = stderr_tail
        .lines()
        .rev()
        .chain(stdout_tail.lines().rev())
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("D3D12Core.dll 1.620+ was not found after get-d3d12");
    Err(format!(
        "MiniVI v2.0 requires D3D12 Agility SDK 1.620+ (auto-install failed: {detail}). Click Install/Repair in Setup or retry when online."
    ))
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

#[allow(dead_code)]
pub fn run_preflight_for_build(
    title_dir: Option<&str>,
    title_exe: Option<&str>,
    build_exe: Option<&str>,
    build_version: Option<&str>,
    hw: &HardwareInfo,
    console_profile: &str,
) -> PreflightReport {
    run_preflight_for_build_with_nv_state(
        title_dir,
        title_exe,
        build_exe,
        build_version,
        hw,
        console_profile,
        None,
        None,
    )
}

pub fn build_linux_runner_preflight_item(
    runner: &crate::wine::LinuxRunnerConfig,
    find: &dyn Fn(&str) -> Option<PathBuf>,
) -> PreflightItem {
    let resolved = match crate::wine::resolve_runner(runner, find) {
        Ok(r) => r,
        Err(msg) => {
            return PreflightItem {
                id: "linux_runner".to_owned(),
                label: "Wine runner & prefix".to_owned(),
                status: CheckStatus::Missing,
                summary: msg,
                detail: "Configure Wine, umu-run, or Proton in Settings -> Linux runner."
                    .to_owned(),
                helper_action: None,
            };
        }
    };

    let Some(prefix_path) = crate::wine::effective_prefix(runner) else {
        return PreflightItem {
            id: "linux_runner".to_owned(),
            label: "Wine runner & prefix".to_owned(),
            status: CheckStatus::Missing,
            summary: "No Wine prefix configured".to_owned(),
            detail: "Wine prefix not found. Pick it in Settings -> Linux runner.".to_owned(),
            helper_action: None,
        };
    };

    let valid_prefix = crate::wine::wine_root(&prefix_path)
        .and_then(|root| crate::wine::prefix_local_appdata(&root))
        .is_some();
    if !valid_prefix && resolved.kind == crate::wine::RunnerKind::Proton {
        return PreflightItem {
            id: "linux_runner".to_owned(),
            label: "Wine runner & prefix".to_owned(),
            status: CheckStatus::Ok,
            summary: format!("{} · new prefix", resolved.program.display()),
            detail: format!(
                "Proton will create the prefix in {} when you first press Play.",
                prefix_path.display()
            ),
            helper_action: None,
        };
    }
    if !valid_prefix {
        return PreflightItem {
            id: "linux_runner".to_owned(),
            label: "Wine runner & prefix".to_owned(),
            status: CheckStatus::Missing,
            summary: format!("Wine prefix not found at {}", prefix_path.display()),
            detail: format!(
                "Wine prefix not found at {}. Pick it in Settings -> Linux runner.",
                prefix_path.display()
            ),
            helper_action: None,
        };
    }

    PreflightItem {
        id: "linux_runner".to_owned(),
        label: "Wine runner & prefix".to_owned(),
        status: CheckStatus::Ok,
        summary: format!("{} · {}", resolved.program.display(), prefix_path.display()),
        detail: "Wine runner and prefix are ready.".to_owned(),
        helper_action: None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run_preflight_for_build_with_nv_state(
    title_dir: Option<&str>,
    title_exe: Option<&str>,
    build_exe: Option<&str>,
    build_version: Option<&str>,
    hw: &HardwareInfo,
    console_profile: &str,
    nv_shader_heap_applied_exe: Option<&str>,
    nv_shader_heap_applied_mb: Option<u32>,
) -> PreflightReport {
    #[cfg(target_os = "linux")]
    let runner = crate::wine::active_runner();
    #[cfg(target_os = "linux")]
    let linux_runner: Option<(&crate::wine::LinuxRunnerConfig, &dyn Fn(&str) -> Option<PathBuf>)> =
        Some((&runner, &crate::wine::which_on_path));
    #[cfg(not(target_os = "linux"))]
    let linux_runner: Option<(&crate::wine::LinuxRunnerConfig, &dyn Fn(&str) -> Option<PathBuf>)> =
        None;

    run_preflight_full_inner(
        title_dir,
        title_exe,
        build_exe,
        build_version,
        hw,
        &victory_home_dir(),
        console_profile,
        query_windows_commit_headroom(),
        nv_shader_heap_applied_exe,
        nv_shader_heap_applied_mb,
        linux_runner,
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
    run_preflight_full(
        title_dir,
        title_exe,
        build_exe,
        build_version,
        hw,
        victory_home,
        console_profile,
        commit_info,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_preflight_full(
    title_dir: Option<&str>,
    title_exe: Option<&str>,
    build_exe: Option<&str>,
    build_version: Option<&str>,
    hw: &HardwareInfo,
    victory_home: &Path,
    console_profile: &str,
    commit_info: Option<CommitMemoryInfo>,
    nv_shader_heap_applied_exe: Option<&str>,
    nv_shader_heap_applied_mb: Option<u32>,
) -> PreflightReport {
    run_preflight_full_inner(
        title_dir,
        title_exe,
        build_exe,
        build_version,
        hw,
        victory_home,
        console_profile,
        commit_info,
        nv_shader_heap_applied_exe,
        nv_shader_heap_applied_mb,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_preflight_full_inner(
    title_dir: Option<&str>,
    title_exe: Option<&str>,
    build_exe: Option<&str>,
    build_version: Option<&str>,
    hw: &HardwareInfo,
    victory_home: &Path,
    console_profile: &str,
    commit_info: Option<CommitMemoryInfo>,
    nv_shader_heap_applied_exe: Option<&str>,
    nv_shader_heap_applied_mb: Option<u32>,
    linux_runner: Option<(&crate::wine::LinuxRunnerConfig, &dyn Fn(&str) -> Option<PathBuf>)>,
) -> PreflightReport {
    let mut items = Vec::new();
    let is_linux_runner = linux_runner.is_some();
    let linux_runner_ok = if let Some((runner_cfg, find)) = linux_runner {
        let item = build_linux_runner_preflight_item(runner_cfg, find);
        let ok = item.status == CheckStatus::Ok;
        items.push(item);
        ok
    } else {
        true
    };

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
                    summary: format!("{exe_name} is not game_scarlett_master.exe (unrelated launcher, installer, or unsupported build)"),
                    detail: "Select your Xbox/GDK game folder containing a clean, unmodified game_scarlett_master.exe and MicrosoftGame.config (not AmericasLauncher.exe, MiniXS.exe, or this launcher)."
                        .to_owned(),
                    helper_action: None,
                });
                false
            } else if let Err(struct_err) = validate_game_dir_structure(exe) {
                items.push(PreflightItem {
                    id: "title_dir".to_owned(),
                    label: "Game Folder".to_owned(),
                    status: CheckStatus::Corrupt,
                    summary: format!("Invalid game folder structure beside {exe_name} (missing data\\ subfolder)"),
                    detail: struct_err,
                    helper_action: None,
                });
                false
            } else {
                items.push(PreflightItem {
                    id: "title_dir".to_owned(),
                    label: "Game Folder".to_owned(),
                    status: CheckStatus::Ok,
                    summary: format!("Found {exe_name} + subfolder layout (read-only verified)"),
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
                    "Could not find game_scarlett_master.exe in the selected folder".to_owned(),
                    "Select the Xbox/GDK game folder containing game_scarlett_master.exe and MicrosoftGame.config (not AmericasLauncher.exe, MiniXS.exe, or this launcher), or click Pick Game .exe... in Setup."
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
                detail: "Select the folder containing your Xbox/GDK game files (with MicrosoftGame.config) — NOT MiniXS.exe or this launcher. MiniXS builds are downloaded and managed automatically on the Play screen."
                    .to_owned(),
                helper_action: None,
            });
            false
        }
    };

    // 2. Active MiniXS.exe / MiniVI.exe build check (keeps legacy victory.exe as fallback)
    let build_path = build_exe.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    let build_dir = build_path.as_deref().and_then(Path::parent);
    let active_bin_name = build_path
        .as_deref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("MiniXS.exe")
        .to_owned();
    let build_valid = match &build_path {
        Some(p) if p.is_file() => {
            let bin_name = active_bin_name.clone();
            if looks_like_title_executable(p, resolved_title_exe.as_deref()) {
                items.push(PreflightItem {
                    id: "victory_build".to_owned(),
                    label: "MiniXS Build".to_owned(),
                    status: CheckStatus::Corrupt,
                    summary: format!(
                        "Wrong executable selected ({bin_name} is a game executable, not MiniXS.exe)"
                    ),
                    detail: "Game executables belong in Setup -> Game Folder. Download MiniXS.exe from Play -> Releases or pick your local MiniXS.exe / MiniVI.exe build.".to_owned(),
                    helper_action: None,
                });
                false
            } else {
                let is_legacy = bin_name.eq_ignore_ascii_case("victory.exe");
                items.push(PreflightItem {
                    id: "victory_build".to_owned(),
                    label: "MiniXS Build".to_owned(),
                    status: CheckStatus::Ok,
                    summary: format!("Active build is ready ({bin_name})"),
                    detail: if is_legacy {
                        "Legacy victory.exe fallback detected; newer releases use MiniXS.exe."
                            .to_owned()
                    } else {
                        format!("Ready to run {bin_name} play, preload, and SDK helpers.")
                    },
                    helper_action: None,
                });
                true
            }
        }
        Some(_) => {
            items.push(PreflightItem {
                id: "victory_build".to_owned(),
                label: "MiniXS Build".to_owned(),
                status: CheckStatus::Missing,
                summary: "Selected build file no longer exists on disk".to_owned(),
                detail: "Download a MiniXS release on Play or select a local build.".to_owned(),
                helper_action: None,
            });
            false
        }
        None => {
            items.push(PreflightItem {
                id: "victory_build".to_owned(),
                label: "MiniXS Build".to_owned(),
                status: CheckStatus::Missing,
                summary: "No MiniXS build installed or selected".to_owned(),
                detail: "Download the latest v* release on Play, build from source, or pick a local MiniXS.exe / MiniVI.exe."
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
            detail: "MiniXS currently requires DirectX 12 Feature Level 12_2 with hardware Mesh Shaders (NVIDIA RTX 20+, AMD RX 6000+ / RDNA 2+, or Intel Arc). Older GPUs like GTX 9xx/10xx and RX 400/500/5000 are not currently supported.".to_owned(),
            helper_action: None,
        });
    }

    // 2c. Windows Virtual Memory (Commit) headroom check (non-blocking warning when pagefile is tiny/disabled)
    if !is_linux_runner {
        if let Some(info) = commit_info {
            items.push(build_virtual_memory_preflight_item(info, console_profile));
        }
    }

    // 3. D3D12 Agility SDK (Required on Windows 10 for v1.x; >= 1.620 REQUIRED and blocking on
    //    BOTH Windows 10 and Windows 11 for MiniXS v2.0 / `v2.*` / CalVer `>= v2026.12.06` / PE export >= 620;
    //    any installed Agility SDK < 1.620 on v1 builds is flagged with a yellow Update Recommended warning)
    let needs_agility_620 =
        build_requires_agility_sdk_620(build_version, build_exe.map(Path::new));
    let mut agility_ok_for_v2 = true;
    let agility_path = build_dir.map(|d| d.join("D3D12").join("D3D12Core.dll"));
    if !is_linux_runner {
    match agility_path {
        Some(ref p) if p.is_file() => match validate_dll(p) {
            Ok(_) => {
                let detected_ver = read_agility_version(p);
                if needs_agility_620
                    && detected_ver.is_none_or(|v| v < MINIVI_V2_MIN_AGILITY_SDK_VERSION)
                {
                    agility_ok_for_v2 = false;
                    let summary = match detected_ver {
                        Some(v) => format!(
                            "Agility SDK 1.{v} — Update required (1.620+ required by MiniXS v2.0)"
                        ),
                        None => "Installed D3D12Core.dll could not be verified as Agility SDK 1.620+".to_owned(),
                    };
                    items.push(PreflightItem {
                        id: "d3d12_sdk".to_owned(),
                        label: "D3D12 Agility SDK".to_owned(),
                        status: CheckStatus::Missing,
                        summary,
                        detail: format!(
                            "MiniXS v2.0 requires Agility SDK 1.620+ on Windows 10 and 11 (otherwise launching crashes with 0x887E0003). Click Update (1.620+) to run {active_bin_name} get-d3d12."
                        ),
                        helper_action: Some("get-d3d12".to_owned()),
                    });
                } else if let Some(v) = detected_ver.filter(|&v| v < MINIVI_V2_MIN_AGILITY_SDK_VERSION) {
                    items.push(PreflightItem {
                        id: "d3d12_sdk".to_owned(),
                        label: "D3D12 Agility SDK".to_owned(),
                        status: CheckStatus::Warning,
                        summary: format!("Agility SDK 1.{v} — Update recommended (1.620+)"),
                        detail: format!(
                            "Older Agility SDK 1.{v} is installed beside {active_bin_name}. Updating to 1.620+ is recommended (and required for MiniXS v2.0 to avoid 0x887E0003). Click Update (1.620+) to run {active_bin_name} get-d3d12."
                        ),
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
                        detail: format!(
                            "Microsoft's newer Direct3D 12 runtime is placed beside {active_bin_name}."
                        ),
                        helper_action: Some("get-d3d12".to_owned()),
                    });
                }
            }
            Err(err) => {
                if needs_agility_620 {
                    agility_ok_for_v2 = false;
                }
                items.push(PreflightItem {
                    id: "d3d12_sdk".to_owned(),
                    label: "D3D12 Agility SDK".to_owned(),
                    status: CheckStatus::Corrupt,
                    summary: "D3D12Core.dll appears damaged or incomplete".to_owned(),
                    detail: format!("{err} Click Repair to re-run {active_bin_name} get-d3d12."),
                    helper_action: Some("get-d3d12".to_owned()),
                });
            }
        },
        _ => {
            if needs_agility_620 {
                agility_ok_for_v2 = false;
                items.push(PreflightItem {
                    id: "d3d12_sdk".to_owned(),
                    label: "D3D12 Agility SDK".to_owned(),
                    status: CheckStatus::Missing,
                    summary: "Agility SDK 1.620+ required for MiniXS v2.0".to_owned(),
                    detail: format!(
                        "MiniXS v2.0 requires Agility SDK 1.620+ on Windows 10 and 11 (otherwise launching crashes with 0x887E0003). Click Install to run {active_bin_name} get-d3d12."
                    ),
                    helper_action: Some("get-d3d12".to_owned()),
                });
            } else if hw.is_windows_10 {
                items.push(PreflightItem {
                    id: "d3d12_sdk".to_owned(),
                    label: "D3D12 Agility SDK".to_owned(),
                    status: CheckStatus::Warning,
                    summary: "Needed on Windows 10 for Shader Model 6.6".to_owned(),
                    detail: format!(
                        "Windows 10's built-in Direct3D 12 stops at Shader Model 6.5. Runs {active_bin_name} get-d3d12 (~22 MB)."
                    ),
                    helper_action: Some("get-d3d12".to_owned()),
                });
            } else {
                items.push(PreflightItem {
                    id: "d3d12_sdk".to_owned(),
                    label: "D3D12 Agility SDK".to_owned(),
                    status: CheckStatus::Optional,
                    summary: "Using Windows 11 built-in Direct3D 12 runtime".to_owned(),
                    detail: format!(
                        "Optional on Windows 11 for legacy v1 builds; install via {active_bin_name} get-d3d12 if needed."
                    ),
                    helper_action: Some("get-d3d12".to_owned()),
                });
            }
        }
    }
    }

    let victory_home_label = if is_linux_runner {
        victory_home.display().to_string()
    } else {
        "%LOCALAPPDATA%\\victory".to_owned()
    };

    // 4. NVIDIA DLSS / Streamline SDK
    let mut dlss_sdk_installed = false;
    match find_streamline(victory_home, build_dir) {
        Some(dir) => match validate_dll(&dir.join("sl.interposer.dll")) {
            Ok(_) => {
                dlss_sdk_installed = true;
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
                detail: format!("Downloads NVIDIA Streamline (~70 MB) into {victory_home_label} via MiniVI.exe get-dlss."),
                helper_action: Some("get-dlss".to_owned()),
            });
        }
    }

    // 5. AMD FidelityFX SDK (FSR 3 Frame Generation + PC Host Upscaler)
    let is_amd_gpu = hw.gpu.vendor == GpuVendor::Amd;
    let active_bin_for_sdk = build_exe
        .and_then(|p| Path::new(p).file_name().and_then(|n| n.to_str()))
        .unwrap_or("MiniXS.exe");
    match find_fsr(victory_home, build_dir) {
        Some(dir) => {
            let broken = FSR_FILES
                .iter()
                .find_map(|f| validate_dll(&dir.join(f)).err().map(|e| format!("{f}: {e}")));
            if let Some(err) = broken {
                items.push(PreflightItem {
                    id: "fsr_sdk".to_owned(),
                    label: "AMD FidelityFX SDK (FSR / XeSS FG)".to_owned(),
                    status: CheckStatus::Corrupt,
                    summary: "One or more FidelityFX DLLs appear corrupt".to_owned(),
                    detail: err,
                    helper_action: Some("get-fsr".to_owned()),
                });
            } else {
                items.push(PreflightItem {
                    id: "fsr_sdk".to_owned(),
                    label: "AMD FidelityFX SDK (FSR / XeSS FG)".to_owned(),
                    status: CheckStatus::Ok,
                    summary: "Installed (FidelityFX DLLs verified)".to_owned(),
                    detail: "AMD FidelityFX PC upscaler & FSR 3 frame generation DLLs are ready and auto-discovered by MiniXS.".to_owned(),
                    helper_action: Some("get-fsr".to_owned()),
                });
            }
        }
        None => {
            items.push(PreflightItem {
                id: "fsr_sdk".to_owned(),
                label: "AMD FidelityFX SDK (FSR / XeSS FG)".to_owned(),
                status: if is_amd_gpu && !is_linux_runner {
                    CheckStatus::Warning
                } else {
                    CheckStatus::Optional
                },
                summary: if is_linux_runner {
                    "Not installed yet (required on Linux)".to_owned()
                } else if is_amd_gpu {
                    "Recommended on AMD GPUs (required for Series S & XeSS FG)".to_owned()
                } else {
                    "Not installed (optional)".to_owned()
                },
                detail: if is_linux_runner {
                    format!("Without it the 3D world is black. Downloaded into {victory_home_label} when you press Play.")
                } else if is_amd_gpu {
                    format!(
                        "Installs AMD FidelityFX PC upscaler & FSR 3 DLLs (~30 MB) into {victory_home_label}\\amd-fidelityfx via {active_bin_for_sdk} get-fsr. Prevents Series S black screens, Xbox FSR4 mismatch crashes, and enables zero-config XeSS Frame Generation."
                    )
                } else {
                    format!(
                        "Downloads AMD FidelityFX (~30 MB) into {victory_home_label}\\amd-fidelityfx via {active_bin_for_sdk} get-fsr."
                    )
                },
                helper_action: Some("get-fsr".to_owned()),
            });
        }
    }

    // 5b. Intel XeSS Frame Generation (XeFG — MiniXS v2.1.1-rc.4+)
    let xess_fg_expected_dir = build_dir.map(|bd| bd.join("xess").to_string_lossy().into_owned());
    let xess_fg_installed = match find_xess_fg_dir(build_dir, None) {
        Some(dir) => {
            let broken = XESS_FILES
                .iter()
                .find_map(|f| validate_dll(&dir.join(f)).err().map(|e| format!("{f}: {e}")));
            if let Some(err) = broken {
                items.push(PreflightItem {
                    id: "xess_sdk".to_owned(),
                    label: "Intel XeSS Frame Generation (XeFG)".to_owned(),
                    status: CheckStatus::Corrupt,
                    summary: "XeSS SDK DLLs appear incomplete or corrupt".to_owned(),
                    detail: err,
                    helper_action: None,
                });
                false
            } else {
                items.push(PreflightItem {
                    id: "xess_sdk".to_owned(),
                    label: "Intel XeSS Frame Generation (XeFG)".to_owned(),
                    status: CheckStatus::Ok,
                    summary: "Installed (libxess_fg.dll + libxell.dll verified)".to_owned(),
                    detail: "Intel XeSS Frame Generation (2x–4x, cross-vendor) is ready when Backend: XeSS (XeFG) is selected.".to_owned(),
                    helper_action: None,
                });
                true
            }
        }
        None => {
            let hint_dir = xess_fg_expected_dir
                .as_deref()
                .unwrap_or("<MiniXS.exe folder>\\xess");
            items.push(PreflightItem {
                id: "xess_sdk".to_owned(),
                label: "Intel XeSS Frame Generation (XeFG)".to_owned(),
                status: CheckStatus::Optional,
                summary: "Not installed (optional)".to_owned(),
                detail: format!(
                    "Drop Intel XeSS SDK 3.0 DLLs (libxess_fg.dll and libxell.dll) into {hint_dir} or set LARP_XESS_PATH."
                ),
                helper_action: None,
            });
            false
        }
    };

    // 6. Shader cache / preload status (checks BOTH v2.0+ `%LOCALAPPDATA%\larp\cache` including
    //    `pipelines\blobs-*\warm-manifest-*.bin` AND legacy `%LOCALAPPDATA%\victory\cache`).
    let larp_cache_dir = crate::config::larp_home_for_runtime_home(victory_home)
        .map(|h| h.join("cache"));
    let victory_cache_dir = victory_home.join("cache");
    let larp_warm = larp_cache_dir.as_deref().is_some_and(|dir| {
        crate::config::has_warm_manifest(dir)
            || crate::config::count_pipeline_blob_files(dir, 1) > 0
    });
    let victory_warm = crate::config::has_warm_manifest(&victory_cache_dir)
        || crate::config::count_pipeline_blob_files(&victory_cache_dir, 1) > 0
        || victory_cache_dir.is_dir()
        || victory_home.join("warmed").is_dir();
    let has_cache = larp_warm || victory_warm;
    items.push(PreflightItem {
        id: "shader_preload".to_owned(),
        label: "Shader & Pipeline Cache".to_owned(),
        status: if has_cache {
            CheckStatus::Ok
        } else {
            CheckStatus::Optional
        },
        summary: if larp_warm {
            if is_linux_runner {
                format!("Shader & Pipeline cache warm ({victory_home_label})")
            } else {
                "Shader & Pipeline cache warm (%LOCALAPPDATA%\\larp\\cache)".to_owned()
            }
        } else if victory_warm {
            if is_linux_runner {
                format!("Cache present in {victory_home_label}")
            } else {
                "Cache present in %LOCALAPPDATA%\\victory".to_owned()
            }
        } else if needs_agility_620 {
            "Compiles & caches automatically on first launch into %LOCALAPPDATA%\\larp\\cache"
                .to_owned()
        } else {
            "No preloaded cache yet (recommended before first launch)".to_owned()
        },
        detail: if needs_agility_620 {
            "MiniXS v2.1 compiles pipelines automatically on first Play (~5–15 min once) and caches them in %LOCALAPPDATA%\\larp\\cache.".to_owned()
        } else {
            "Runs fast MiniVI.exe shaders + warm --used (~4 min) to translate shaders and warm used pipelines upfront.".to_owned()
        },
        helper_action: if needs_agility_620 {
            None
        } else {
            Some("preload".to_owned())
        },
    });

    // 6b. NVIDIA Shader Heap driver profile helper (NVIDIA GPUs + MiniXS v2.0 builds)
    if !is_linux_runner && hw.gpu.vendor == crate::hardware::GpuVendor::Nvidia && needs_agility_620 {
        let prev_applied = nv_shader_heap_applied_exe
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let is_applied = prev_applied
            .is_some_and(|applied| applied.eq_ignore_ascii_case(&active_bin_name));
        let prev_other_exe = prev_applied.filter(|_| !is_applied);
        let applied_mb = nv_shader_heap_applied_mb.filter(|&mb| mb > 0).unwrap_or(2048);
        items.push(PreflightItem {
            id: "nv_shader_heap".to_owned(),
            label: if is_applied {
                format!("Shader Heap Fix ({applied_mb} MB)")
            } else {
                "Shader Heap Fix (2048 MB)".to_owned()
            },
            status: if is_applied {
                CheckStatus::Ok
            } else {
                CheckStatus::Warning
            },
            summary: if is_applied {
                format!("Applied ({applied_mb} MB NVIDIA profile for {active_bin_name})")
            } else if let Some(prev) = prev_other_exe {
                format!(
                    "Previously applied for {prev} — re-apply for {active_bin_name} to prevent 0x887A0005 crashes"
                )
            } else {
                format!(
                    "Recommended for {active_bin_name} — raises NVIDIA shader heap to 2048 MB (prevents 0x887A0005 crashes)"
                )
            },
            detail: if let Some(prev) = prev_other_exe {
                format!(
                    "Your saved NVIDIA shader heap profile only registered {prev}, leaving {active_bin_name} on NVIDIA's 512 MB default (which can cause 0x887A0005 Device Lost crashes). Click Shader Heap Fix (Admin) to run {active_bin_name} nv-profile --mb 2048 --exe {active_bin_name} elevated (UAC prompt). Safe to revert anytime with Revert (nv-profile --remove)."
                )
            } else {
                format!(
                    "Runs {active_bin_name} nv-profile --mb 2048 --exe {active_bin_name} elevated (UAC prompt) to raise NVIDIA's shader heap from 512 MB to 2048 MB, prevent 0x887A0005 Device Lost crashes, and cut pipeline stutter. Safe to revert anytime with Revert (nv-profile --remove)."
                )
            },
            helper_action: Some("nv-profile".to_owned()),
        });
    }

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

    let pc_host_upscaler_installed =
        find_pc_host_upscaler_for_xess(Some(victory_home), build_dir, None).is_some();
    let mfg_unlocker_installed = find_mfg_unlocker(victory_home, build_dir)
        .map(|p| validate_dll(&p).is_ok())
        .unwrap_or(false);

    PreflightReport {
        ready_to_play: title_dir_valid && build_valid && agility_ok_for_v2 && linux_runner_ok,
        title_dir_valid,
        build_valid,
        victory_home_exists: victory_home.is_dir(),
        is_v2_build: needs_agility_620,
        xess_fg_installed,
        xess_fg_expected_dir,
        pc_host_upscaler_installed,
        dlss_sdk_installed,
        mfg_unlocker_installed,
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
        std::fs::create_dir_all(temp.path().join("data")).unwrap();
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
        assert!(sx_warn.detail.contains("Non-blocking warning"));
        assert!(sx_warn.detail.contains("Initial size"));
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
        std::fs::create_dir_all(game_dir.path().join("data")).unwrap();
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
        //    missing D3D12Core.dll -> Blocking Missing error (not soft Warning / Optional)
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
                CheckStatus::Missing,
                "expected blocking Missing for {v2_tag}"
            );
            assert!(!r_v2_missing.ready_to_play);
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

        // 3. v2.0 CalVer (`v2026.12.06.01-test.1` & `v2026.12.08.01`) with Agility SDK 1.614 (< 620) -> Blocking Missing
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
            assert_eq!(
                sdk_v2_old.status,
                CheckStatus::Missing,
                "expected blocking Missing for {v2_tag}"
            );
            assert!(!r_v2_old.ready_to_play);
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

    #[test]
    fn provisions_agility_1620_from_sibling_build_and_shared_cache_and_reads_pe_export() {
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

        let root = tempfile::tempdir().unwrap();
        let builds_root = root.path().join("builds");
        let cache_dir = root.path().join("d3d12-agility-1.620");
        let test1_dir = builds_root.join("v2026.12.06.01-test.1");
        let test2_dir = builds_root.join("v2026.12.06.02-test.2");
        let test3_dir = builds_root.join("v2026.12.06.03-test.3");
        std::fs::create_dir_all(test1_dir.join("D3D12")).unwrap();
        std::fs::create_dir_all(&test2_dir).unwrap();
        std::fs::create_dir_all(&test3_dir).unwrap();

        // Populate test.1 with valid Agility SDK 1.620
        std::fs::write(test1_dir.join("D3D12").join("D3D12Core.dll"), make_agility_dll(620)).unwrap();
        std::fs::write(test1_dir.join("D3D12").join("d3d12SDKLayers.dll"), make_agility_dll(620)).unwrap();

        // 1. Updating to test.2 automatically copies D3D12/* from sibling test.1 AND warms shared cache
        assert!(provision_agility_sdk_from_local_sources(&test2_dir, &cache_dir, &builds_root).unwrap());
        assert_eq!(valid_agility_sdk_620_version(&test2_dir.join("D3D12")), Some(620));
        assert!(test2_dir.join("D3D12").join("d3d12SDKLayers.dll").is_file());
        assert_eq!(valid_agility_sdk_620_version(&cache_dir), Some(620));

        // 2. Even after deleting test.1 & test.2, test.3 provisions instantly from shared cache!
        std::fs::remove_dir_all(&test1_dir).unwrap();
        std::fs::remove_dir_all(&test2_dir).unwrap();
        assert!(provision_agility_sdk_from_local_sources(&test3_dir, &cache_dir, &builds_root).unwrap());
        assert_eq!(valid_agility_sdk_620_version(&test3_dir.join("D3D12")), Some(620));

        // 3. Synthetic PE32+ image exporting D3D12SDKVersion = 620 is detected even for local builds!
        let mut pe = vec![0u8; 0x1000];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes()); // e_lfanew = 0x80
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84 + 2..0x84 + 4].copy_from_slice(&1u16.to_le_bytes()); // NumberOfSections = 1
        pe[0x84 + 16..0x84 + 18].copy_from_slice(&240u16.to_le_bytes()); // SizeOfOptionalHeader = 240
        let opt = 0x84 + 20;
        pe[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes()); // PE32+
        pe[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes()); // NumberOfRvaAndSizes
        pe[opt + 112..opt + 116].copy_from_slice(&0x1000u32.to_le_bytes()); // Export Dir RVA = 0x1000
        let sec = opt + 240;
        pe[sec + 8..sec + 12].copy_from_slice(&0x800u32.to_le_bytes()); // VirtualSize
        pe[sec + 12..sec + 16].copy_from_slice(&0x1000u32.to_le_bytes()); // VirtualAddress
        pe[sec + 16..sec + 20].copy_from_slice(&0x800u32.to_le_bytes()); // SizeOfRawData
        pe[sec + 20..sec + 24].copy_from_slice(&0x400u32.to_le_bytes()); // PointerToRawData = 0x400
        // Export Directory at raw 0x400 (RVA 0x1000)
        let exp = 0x400;
        pe[exp + 24..exp + 28].copy_from_slice(&1u32.to_le_bytes()); // NumberOfNames = 1
        pe[exp + 28..exp + 32].copy_from_slice(&0x1040u32.to_le_bytes()); // AddressOfFunctions
        pe[exp + 32..exp + 36].copy_from_slice(&0x1050u32.to_le_bytes()); // AddressOfNames
        pe[exp + 36..exp + 40].copy_from_slice(&0x1060u32.to_le_bytes()); // AddressOfNameOrdinals
        pe[0x440..0x444].copy_from_slice(&0x1080u32.to_le_bytes()); // Function[0] RVA = 0x1080
        pe[0x450..0x454].copy_from_slice(&0x1090u32.to_le_bytes()); // Name[0] RVA = 0x1090
        pe[0x460..0x462].copy_from_slice(&0u16.to_le_bytes()); // Ordinal[0] = 0
        pe[0x480..0x484].copy_from_slice(&620u32.to_le_bytes()); // D3D12SDKVersion = 620
        let sym_name = b"D3D12SDKVersion\0";
        pe[0x490..0x490 + sym_name.len()].copy_from_slice(sym_name);

        let pe_path = test3_dir.join("MiniVI.exe");
        std::fs::write(&pe_path, &pe).unwrap();
        assert_eq!(read_exe_d3d12_sdk_version(&pe_path), Some(620));
        assert!(build_requires_agility_sdk_620(Some("local-abc123"), Some(&pe_path)));
    }

    #[test]
    fn nv_shader_heap_preflight_item_shows_only_for_nvidia_on_v2_builds() {
        let temp = tempfile::tempdir().unwrap();
        let build_dir = temp.path().join("build");
        std::fs::create_dir_all(build_dir.join("D3D12")).unwrap();
        let build_exe = build_dir.join("MiniVI.exe");
        std::fs::write(&build_exe, b"MZfake").unwrap();

        let title_dir = temp.path().join("game");
        std::fs::create_dir_all(title_dir.join("data")).unwrap();
        std::fs::write(title_dir.join("sample_game.exe"), b"MZgame").unwrap();

        let mut dll_620 = vec![0u8; 4096];
        dll_620[0..2].copy_from_slice(b"MZ");
        dll_620[128..132].copy_from_slice(&0xFEEF_04BD_u32.to_le_bytes());
        dll_620[136..140].copy_from_slice(&((1u32 << 16) | 620u32).to_le_bytes());
        std::fs::write(build_dir.join("D3D12").join("D3D12Core.dll"), &dll_620).unwrap();

        let home = temp.path().join("victory");
        let nv_hw = sample_hw(false);

        // 1. NVIDIA + MiniVI v2.0 -> shows non-blocking warning nv_shader_heap helper until applied
        let report_nv_v2 = run_preflight_with_home_console_and_version(
            Some(title_dir.to_str().unwrap()),
            None,
            Some(build_exe.to_str().unwrap()),
            Some("v2026.12.06.02-test.2"),
            &nv_hw,
            &home,
            "series-x",
            None,
        );
        assert!(report_nv_v2.is_v2_build);
        assert!(report_nv_v2.ready_to_play);
        let nv_item = report_nv_v2
            .items
            .iter()
            .find(|i| i.id == "nv_shader_heap")
            .expect("NVIDIA + v2.0 should include nv_shader_heap preflight item");
        assert_eq!(nv_item.status, CheckStatus::Warning);
        assert_eq!(nv_item.helper_action.as_deref(), Some("nv-profile"));
        assert!(nv_item.detail.contains("nv-profile --mb 2048 --exe MiniVI.exe"));
        assert!(nv_item.detail.contains("nv-profile --remove"));

        // 2. NVIDIA + MiniVI v1 -> does NOT show nv_shader_heap
        let report_nv_v1 = run_preflight_with_home_console_and_version(
            Some(title_dir.to_str().unwrap()),
            None,
            Some(build_exe.to_str().unwrap()),
            Some("v2026.12.04.10"),
            &nv_hw,
            &home,
            "series-x",
            None,
        );
        assert!(!report_nv_v1.is_v2_build);
        assert!(!report_nv_v1.items.iter().any(|i| i.id == "nv_shader_heap"));

        // 3. AMD + MiniVI v2.0 -> sets is_v2_build = true, does NOT show NVIDIA-only nv_shader_heap
        let mut amd_hw = nv_hw.clone();
        amd_hw.gpu = make_gpu_info("AMD Radeon RX 7800 XT".to_owned(), 0x1002, 0, 16384, 8192);
        let report_amd_v2 = run_preflight_with_home_console_and_version(
            Some(title_dir.to_str().unwrap()),
            None,
            Some(build_exe.to_str().unwrap()),
            Some("v2026.12.06.02-test.2"),
            &amd_hw,
            &home,
            "series-x",
            None,
        );
        assert!(report_amd_v2.is_v2_build);
        assert!(!report_amd_v2.items.iter().any(|i| i.id == "nv_shader_heap"));
    }

    #[test]
    fn flags_flattened_game_folder_old_agility_warning_and_applied_nv_heap() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("victory");
        let build_dir = temp.path().join("build");
        std::fs::create_dir_all(build_dir.join("D3D12")).unwrap();
        let build_exe = build_dir.join("MiniXS.exe");
        std::fs::write(&build_exe, b"MZxs").unwrap();

        let make_agility_dll = |minor: u32| -> Vec<u8> {
            let mut bytes = vec![0u8; 2048];
            bytes[0..2].copy_from_slice(b"MZ");
            bytes[256..260].copy_from_slice(&0xFEEF_04BD_u32.to_le_bytes());
            bytes[264..268].copy_from_slice(&((1u32 << 16) | minor).to_le_bytes());
            bytes
        };
        std::fs::write(build_dir.join("D3D12").join("D3D12Core.dll"), make_agility_dll(614)).unwrap();

        // 1. Flattened game folder (no `data\` subfolder) -> red Corrupt + blocks ready_to_play
        let flat_game = temp.path().join("flat_game");
        std::fs::create_dir_all(&flat_game).unwrap();
        std::fs::write(flat_game.join("sample_title.exe"), b"MZgame").unwrap();
        let flat_report = run_preflight_full(
            Some(flat_game.to_str().unwrap()),
            None,
            Some(build_exe.to_str().unwrap()),
            Some("v2026.12.04.10"),
            &sample_hw(false),
            &home,
            "series-x",
            None,
            None,
            None,
        );
        assert!(!flat_report.title_dir_valid);
        assert!(!flat_report.ready_to_play);
        let title_item = flat_report.items.iter().find(|i| i.id == "title_dir").unwrap();
        assert_eq!(title_item.status, CheckStatus::Corrupt);
        assert!(title_item.summary.contains("data\\"));

        // 2. Installed Agility SDK 1.614 (< 1.620) on v1 build -> yellow Warning "Update recommended (1.620+)"
        let sdk_item = flat_report.items.iter().find(|i| i.id == "d3d12_sdk").unwrap();
        assert_eq!(sdk_item.status, CheckStatus::Warning);
        assert!(sdk_item.summary.contains("Update recommended (1.620+)"));
        assert_eq!(sdk_item.helper_action.as_deref(), Some("get-d3d12"));

        // 3. Previously applied only for MiniVI.exe while MiniXS.exe is active -> Warning re-prompt!
        std::fs::create_dir_all(flat_game.join("data")).unwrap();
        std::fs::write(build_dir.join("D3D12").join("D3D12Core.dll"), make_agility_dll(620)).unwrap();
        let reprompt_report = run_preflight_full(
            Some(flat_game.to_str().unwrap()),
            None,
            Some(build_exe.to_str().unwrap()),
            Some("v2.0.2"),
            &sample_hw(false),
            &home,
            "series-x",
            None,
            Some("MiniVI.exe"),
            Some(2048),
        );
        assert!(reprompt_report.ready_to_play);
        let nv_reprompt = reprompt_report
            .items
            .iter()
            .find(|i| i.id == "nv_shader_heap")
            .unwrap();
        assert_eq!(nv_reprompt.status, CheckStatus::Warning);
        assert!(nv_reprompt.summary.contains("MiniVI.exe"));
        assert!(nv_reprompt.summary.contains("MiniXS.exe"));
        assert!(nv_reprompt
            .detail
            .contains("MiniXS.exe nv-profile --mb 2048 --exe MiniXS.exe"));

        // 4. Applied NVIDIA Shader Heap Fix for MiniXS.exe shows green Ok with exact applied MB
        let applied_report = run_preflight_full(
            Some(flat_game.to_str().unwrap()),
            None,
            Some(build_exe.to_str().unwrap()),
            Some("v2.0.2"),
            &sample_hw(false),
            &home,
            "series-x",
            None,
            Some("MiniXS.exe"),
            Some(2048),
        );
        assert!(applied_report.ready_to_play);
        let nv_item = applied_report.items.iter().find(|i| i.id == "nv_shader_heap").unwrap();
        assert_eq!(nv_item.status, CheckStatus::Ok);
        assert_eq!(nv_item.label, "Shader Heap Fix (2048 MB)");
        assert!(nv_item.summary.contains("Applied (2048 MB"));
        assert!(nv_item.detail.contains("MiniXS.exe nv-profile --mb 2048 --exe MiniXS.exe"));

        // 5. Applied 1024 MB safe profile shows 1024 MB accurately instead of hardcoding 2048 MB
        let applied_1024 = run_preflight_full(
            Some(flat_game.to_str().unwrap()),
            None,
            Some(build_exe.to_str().unwrap()),
            Some("v2.0.2"),
            &sample_hw(false),
            &home,
            "series-s",
            None,
            Some("MiniXS.exe"),
            Some(1024),
        );
        let nv_1024 = applied_1024.items.iter().find(|i| i.id == "nv_shader_heap").unwrap();
        assert_eq!(nv_1024.status, CheckStatus::Ok);
        assert_eq!(nv_1024.label, "Shader Heap Fix (1024 MB)");
        assert!(nv_1024.summary.contains("Applied (1024 MB NVIDIA profile for MiniXS.exe)"));
    }

    #[test]
    fn shader_preload_check_turns_ok_for_v2_larp_blobs_warm_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let build_exe = temp.path().join("MiniXS.exe");
        std::fs::write(&build_exe, b"MZfake").unwrap();

        let victory_home = temp.path().join("victory");
        std::fs::create_dir_all(&victory_home).unwrap();

        let before = run_preflight_full(
            None,
            None,
            Some(build_exe.to_str().unwrap()),
            Some("v2.1.0"),
            &sample_hw(false),
            &victory_home,
            "series-x",
            None,
            None,
            None,
        );
        let before_item = before.items.iter().find(|i| i.id == "shader_preload").unwrap();
        assert_eq!(before_item.status, CheckStatus::Optional);
        assert_eq!(before_item.helper_action, None);
        assert!(before_item
            .detail
            .contains("MiniXS v2.1 compiles pipelines automatically on first Play"));

        // Write MiniXS v2.1+ warm manifest under sibling `larp/cache/pipelines/blobs-*`
        let larp_blobs = temp
            .path()
            .join("larp")
            .join("cache")
            .join("pipelines")
            .join("blobs-windows-v1-test");
        std::fs::create_dir_all(&larp_blobs).unwrap();
        std::fs::write(larp_blobs.join("warm-manifest-v1.bin"), b"warm-manifest").unwrap();

        let after = run_preflight_full(
            None,
            None,
            Some(build_exe.to_str().unwrap()),
            Some("v2.1.0"),
            &sample_hw(false),
            &victory_home,
            "series-x",
            None,
            None,
            None,
        );
        let after_item = after.items.iter().find(|i| i.id == "shader_preload").unwrap();
        assert_eq!(after_item.status, CheckStatus::Ok);
        assert!(
            after_item.summary.contains("larp\\cache"),
            "unexpected summary: {}",
            after_item.summary
        );
    }

    #[test]
    fn runner_row_error_when_no_runner() {
        let cfg = crate::wine::LinuxRunnerConfig::default();
        let item = build_linux_runner_preflight_item(&cfg, &|_| None);
        assert_eq!(item.id, "linux_runner");
        assert_eq!(item.status, CheckStatus::Missing);
        assert!(
            item.summary.contains("No Wine runner found"),
            "got: {}",
            item.summary
        );
    }

    #[test]
    fn detects_xess_fg_sdk_dlls_beside_exe_and_via_custom_path() {
        let temp = tempfile::tempdir().unwrap();
        let build_dir = temp.path().join("build");
        std::fs::create_dir_all(&build_dir).unwrap();
        let build_exe = build_dir.join("MiniXS.exe");
        std::fs::write(&build_exe, b"MZfake").unwrap();

        let victory_home = temp.path().join("victory");
        std::fs::create_dir_all(&victory_home).unwrap();

        let missing = run_preflight_full(
            None,
            None,
            Some(build_exe.to_str().unwrap()),
            Some("v2.1.1-rc.4"),
            &sample_hw(false),
            &victory_home,
            "series-x",
            None,
            None,
            None,
        );
        assert!(!missing.xess_fg_installed);
        assert_eq!(
            missing.xess_fg_expected_dir.as_deref(),
            Some(build_dir.join("xess").to_string_lossy().as_ref())
        );

        // Drop valid PE headers (>1024 bytes) into <build_dir>\xess\
        let xess_dir = build_dir.join("xess");
        std::fs::create_dir_all(&xess_dir).unwrap();
        let mut fake_dll = vec![0u8; 2048];
        fake_dll[0] = b'M';
        fake_dll[1] = b'Z';
        std::fs::write(xess_dir.join("libxess_fg.dll"), &fake_dll).unwrap();
        std::fs::write(xess_dir.join("libxell.dll"), &fake_dll).unwrap();

        let found = run_preflight_full(
            None,
            None,
            Some(build_exe.to_str().unwrap()),
            Some("v2.1.1-rc.4"),
            &sample_hw(false),
            &victory_home,
            "series-x",
            None,
            None,
            None,
        );
        assert!(found.xess_fg_installed);
        let item = found.items.iter().find(|i| i.id == "xess_sdk").unwrap();
        assert_eq!(item.status, CheckStatus::Ok);

        // Also detects custom LARP_XESS_PATH directly
        let custom_dir = temp.path().join("custom_xess");
        std::fs::create_dir_all(&custom_dir).unwrap();
        std::fs::write(custom_dir.join("libxess_fg.dll"), &fake_dll).unwrap();
        std::fs::write(custom_dir.join("libxell.dll"), &fake_dll).unwrap();
        assert_eq!(
            find_xess_fg_dir(None, Some(custom_dir.to_str().unwrap())),
            Some(custom_dir)
        );
    }

    #[test]
    fn runner_row_error_when_prefix_uninitialised() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = crate::wine::LinuxRunnerConfig {
            kind: crate::wine::RunnerKind::Wine,
            command: None,
            prefix: Some(dir.path().to_string_lossy().into_owned()),
            env: Vec::new(),
        };
        let item = build_linux_runner_preflight_item(&cfg, &|bin| {
            (bin == "wine").then(|| PathBuf::from("/usr/bin/wine"))
        });
        assert_eq!(item.status, CheckStatus::Missing);
        assert!(
            item.detail.contains(&dir.path().to_string_lossy().to_string()),
            "got: {}",
            item.detail
        );
    }

    #[test]
    fn runner_row_ok_for_proton_without_a_prefix_yet() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = crate::wine::LinuxRunnerConfig {
            kind: crate::wine::RunnerKind::Proton,
            command: None,
            prefix: Some(dir.path().to_string_lossy().into_owned()),
            env: Vec::new(),
        };
        let item = build_linux_runner_preflight_item(&cfg, &|bin| {
            (bin == "proton").then(|| PathBuf::from("/opt/proton/proton"))
        });
        assert_eq!(item.status, CheckStatus::Ok);
        assert!(item.detail.contains("will create"), "got: {}", item.detail);
    }

    #[test]
    fn runner_row_ok() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("drive_c/users/u/AppData/Local")).unwrap();
        let cfg = crate::wine::LinuxRunnerConfig {
            kind: crate::wine::RunnerKind::Wine,
            command: None,
            prefix: Some(dir.path().to_string_lossy().into_owned()),
            env: Vec::new(),
        };
        let item = build_linux_runner_preflight_item(&cfg, &|bin| {
            (bin == "wine").then(|| PathBuf::from("/usr/bin/wine"))
        });
        assert_eq!(item.status, CheckStatus::Ok);
        assert!(item.summary.contains("/usr/bin/wine"));
        assert!(item.summary.contains(&dir.path().to_string_lossy().to_string()));
    }

    #[test]
    fn detects_pc_host_upscaler_for_amd_intel_xess_fg() {
        let temp = tempfile::tempdir().unwrap();
        let victory_home = temp.path().join("victory");
        let build_dir = temp.path().join("build");
        std::fs::create_dir_all(&victory_home).unwrap();
        std::fs::create_dir_all(&build_dir).unwrap();

        assert!(find_pc_host_upscaler_for_xess(Some(&victory_home), Some(&build_dir), None).is_none());

        // 1. Auto-discovers `<victory_home>\amd-fidelityfx` (populated by `MiniXS.exe get-fsr`)
        let vh_fsr = victory_home.join("amd-fidelityfx");
        std::fs::create_dir_all(&vh_fsr).unwrap();
        std::fs::write(vh_fsr.join("amd_fidelityfx_loader_dx12.dll"), b"MZ").unwrap();
        std::fs::write(vh_fsr.join("amd_fidelityfx_upscaler_dx12.dll"), b"MZ").unwrap();
        assert_eq!(
            find_pc_host_upscaler_for_xess(Some(&victory_home), Some(&build_dir), None),
            Some(vh_fsr.clone())
        );

        // 2. Also checks `<build_dir>\fsr`, `<build_dir>\fidelityfx`, and `<build_dir>\dittosr`
        let build_fsr = build_dir.join("fsr");
        std::fs::create_dir_all(&build_fsr).unwrap();
        std::fs::write(build_fsr.join("amd_fidelityfx_dx12.dll"), b"MZ").unwrap();
        assert_eq!(
            find_pc_host_upscaler_for_xess(None, Some(&build_dir), None),
            Some(build_fsr)
        );

        let dittosr = build_dir.join("dittosr");
        std::fs::create_dir_all(&dittosr).unwrap();
        std::fs::write(dittosr.join("amd_fidelityfx_dx12.dll"), b"MZ").unwrap();
        assert_eq!(
            find_pc_host_upscaler_for_xess(None, Some(&build_dir), None),
            Some(dittosr)
        );

        // 3. Explicit custom LARP_FSR_PATH takes priority when valid
        let fsr_dir = temp.path().join("pc_fsr");
        std::fs::create_dir_all(&fsr_dir).unwrap();
        std::fs::write(fsr_dir.join("amd_fidelityfx_loader_dx12.dll"), b"MZ").unwrap();
        assert!(find_pc_host_upscaler_for_xess(None, None, Some(fsr_dir.to_str().unwrap())).is_none());
        std::fs::write(fsr_dir.join("amd_fidelityfx_upscaler_dx12.dll"), b"MZ").unwrap();
        assert_eq!(
            find_pc_host_upscaler_for_xess(None, None, Some(fsr_dir.to_str().unwrap())),
            Some(fsr_dir)
        );
    }

    #[test]
    fn preflight_marks_fidelityfx_sdk_as_warning_on_amd_gpus_when_missing() {
        let temp = tempfile::tempdir().unwrap();
        let victory_home = temp.path().join("victory");
        std::fs::create_dir_all(&victory_home).unwrap();

        let amd_gpu = make_gpu_info("AMD Radeon RX 9060 XT".to_owned(), 0x1002, 0, 16303, 8192);
        let amd_hw = HardwareInfo {
            gpu: amd_gpu.clone(),
            all_gpus: vec![amd_gpu],
            system_ram_mb: 32768,
            system_ram_gb_label: "32 GB".to_owned(),
            os_name: "Windows 11".to_owned(),
            os_build: 26100,
            is_windows_10: false,
            cpu_logical_cores: 16,
            cpu_name: "Test CPU".to_owned(),
            gpu_driver: Some("25.3.1".to_owned()),
        };

        let report = run_preflight_full_inner(
            None,
            None,
            None,
            Some("v2.1.1"),
            &amd_hw,
            &victory_home,
            "series-s",
            None,
            None,
            None,
            None,
        );
        let fsr_item = report.items.iter().find(|i| i.id == "fsr_sdk").unwrap();
        assert_eq!(fsr_item.status, CheckStatus::Warning);
        assert!(fsr_item.summary.contains("Series S"));
        assert_eq!(fsr_item.helper_action.as_deref(), Some("get-fsr"));
    }

    #[test]
    fn detects_mfg_unlocker_and_dlss_sdk_status_in_preflight() {
        let temp = tempfile::tempdir().unwrap();
        let victory_home = temp.path().join("victory");
        std::fs::create_dir_all(&victory_home).unwrap();

        let hw = sample_hw(false);
        let before = run_preflight_full_inner(
            None,
            None,
            None,
            Some("v2.1.2"),
            &hw,
            &victory_home,
            "series-x",
            None,
            None,
            None,
            None,
        );
        assert!(!before.dlss_sdk_installed);
        assert!(!before.mfg_unlocker_installed);

        let mut fake_dll = vec![0u8; 2048];
        fake_dll[0] = b'M';
        fake_dll[1] = b'Z';

        let sl = victory_home
            .join("nvidia-sdk")
            .join("Streamline")
            .join("bin")
            .join("x64");
        std::fs::create_dir_all(&sl).unwrap();
        std::fs::write(sl.join("sl.interposer.dll"), &fake_dll).unwrap();

        let mfg = victory_home.join("mfg-unlocker");
        std::fs::create_dir_all(&mfg).unwrap();
        std::fs::write(mfg.join("MFGUnlocker.dll"), &fake_dll).unwrap();

        let after = run_preflight_full_inner(
            None,
            None,
            None,
            Some("v2.1.2"),
            &hw,
            &victory_home,
            "series-x",
            None,
            None,
            None,
            None,
        );
        assert!(after.dlss_sdk_installed);
        assert!(after.mfg_unlocker_installed);
    }
}
