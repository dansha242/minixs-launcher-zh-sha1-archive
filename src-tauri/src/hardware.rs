use serde::{Deserialize, Serialize};

use crate::config::{LaunchProfile, LaunchSettings};

/// Reserved profile ID for the built-in PortWatch Lab benchmark & evidence report preset.
pub const PORTWATCH_LAB_PROFILE_ID: &str = "portwatch-lab";

/// Matches `victory play`'s low-VRAM threshold (9216 MiB = 9 GiB, catching 8 GB cards).
pub const LOW_VRAM_THRESHOLD_MB: u64 = 9216;
/// Upper bound for the 10-12 GB VRAM tier (14 GiB).
pub const MID_VRAM_THRESHOLD_MB: u64 = 14336;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Unknown,
}

impl GpuVendor {
    pub fn from_pci_id(vendor_id: u32) -> Self {
        match vendor_id {
            0x10DE => Self::Nvidia,
            0x1002 | 0x1022 => Self::Amd,
            0x8086 => Self::Intel,
            _ => Self::Unknown,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Amd => "AMD",
            Self::Intel => "Intel",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VramTier {
    Low8Gb,
    Mid10To12Gb,
    High16GbPlus,
}

impl VramTier {
    pub fn from_vram_mb(vram_mb: u64) -> Self {
        if vram_mb <= LOW_VRAM_THRESHOLD_MB {
            Self::Low8Gb
        } else if vram_mb <= MID_VRAM_THRESHOLD_MB {
            Self::Mid10To12Gb
        } else {
            Self::High16GbPlus
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Low8Gb => "8 GB tier (<= 8 GB VRAM)",
            Self::Mid10To12Gb => "10-12 GB tier",
            Self::High16GbPlus => "16 GB+ tier",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuAdapterInfo {
    pub name: String,
    pub vendor: GpuVendor,
    pub vendor_id: u32,
    pub device_id: u32,
    pub vram_mb: u64,
    pub vram_gb_label: String,
    pub shared_memory_mb: u64,
    pub vram_tier: VramTier,
    pub supports_dlss: bool,
    pub supports_dlss_fg: bool,
    pub older_rtx: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareInfo {
    pub gpu: GpuAdapterInfo,
    pub all_gpus: Vec<GpuAdapterInfo>,
    pub system_ram_mb: u64,
    pub system_ram_gb_label: String,
    pub os_name: String,
    pub os_build: u32,
    pub is_windows_10: bool,
    pub cpu_logical_cores: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareRecommendation {
    pub settings: LaunchSettings,
    pub headline: String,
    pub notes: Vec<String>,
}

/// Formats VRAM in MiB cleanly as a rounded GB string (e.g. 7949 MiB -> "8 GB", 16303 MiB -> "16 GB").
pub fn format_gb_label(mb: u64) -> String {
    if mb == 0 {
        return "Unknown".to_owned();
    }
    let gb = mb as f64 / 1024.0;
    let rounded = gb.round() as u64;
    if (gb - rounded as f64).abs() <= 0.35 && rounded > 0 {
        format!("{rounded} GB")
    } else {
        format!("{gb:.1} GB")
    }
}

/// Detects whether a GPU name represents an NVIDIA RTX 20/30/40/50 card capable of DLSS.
pub fn gpu_supports_dlss(vendor: GpuVendor, name: &str) -> bool {
    if vendor != GpuVendor::Nvidia {
        return false;
    }
    name.to_ascii_uppercase().contains("RTX")
}

/// Detects RTX 40-series or newer cards with native DLSS Frame Generation.
pub fn gpu_supports_dlss_fg(vendor: GpuVendor, name: &str) -> bool {
    if vendor != GpuVendor::Nvidia {
        return false;
    }
    let upper = name.to_ascii_uppercase();
    let Some(at) = upper.find("RTX") else {
        return false;
    };
    let digits: String = upper[at + 3..]
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    if digits.len() == 4 {
        if let Ok(series) = digits[..2].parse::<u32>() {
            return series >= 40;
        }
    }
    false
}

/// Detects RTX 20/30 cards where DLSS runs natively and MFG Unlocker is optional for FG.
pub fn gpu_is_older_rtx(vendor: GpuVendor, name: &str) -> bool {
    if vendor != GpuVendor::Nvidia {
        return false;
    }
    let upper = name.to_ascii_uppercase();
    let Some(at) = upper.find("RTX") else {
        return false;
    };
    let digits: String = upper[at + 3..]
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.len() == 4 && (digits.starts_with("20") || digits.starts_with("30"))
}

pub fn make_gpu_info(
    name: String,
    vendor_id: u32,
    device_id: u32,
    vram_mb: u64,
    shared_memory_mb: u64,
) -> GpuAdapterInfo {
    let vendor = GpuVendor::from_pci_id(vendor_id);
    let vram_tier = VramTier::from_vram_mb(vram_mb);
    let supports_dlss = gpu_supports_dlss(vendor, &name);
    let supports_dlss_fg = gpu_supports_dlss_fg(vendor, &name);
    let older_rtx = gpu_is_older_rtx(vendor, &name);
    GpuAdapterInfo {
        vram_gb_label: format_gb_label(vram_mb),
        name,
        vendor,
        vendor_id,
        device_id,
        vram_mb,
        shared_memory_mb,
        vram_tier,
        supports_dlss,
        supports_dlss_fg,
        older_rtx,
    }
}

/// Computes smart, safe default settings tailored to the detected GPU vendor and VRAM tier.
/// Guarantees one general build: never forces 8 GB compromises onto 10-12 GB or 16 GB+ cards.
pub fn recommend_settings(hw: &HardwareInfo) -> HardwareRecommendation {
    let gpu = &hw.gpu;
    let mut settings = LaunchSettings::default();
    let mut notes = Vec::new();

    // Upscaler selection by vendor/generation
    if gpu.supports_dlss {
        settings.upscaler = "dlss".to_owned();
        settings.dlss_mode = match gpu.vram_tier {
            VramTier::Low8Gb => "balanced".to_owned(),
            VramTier::Mid10To12Gb | VramTier::High16GbPlus => "quality".to_owned(),
        };
    } else {
        settings.upscaler = "fsr".to_owned();
        settings.dlss_mode = "off".to_owned();
    }

    // Console profile & resolution by VRAM tier
    match gpu.vram_tier {
        VramTier::Low8Gb => {
            settings.console_profile = "series-s".to_owned();
            settings.resolution = "1080to1440".to_owned();
            settings.series_s_res = "720".to_owned();
            settings.frame_gen = "off".to_owned();
            settings.ray_tracing = false;
            notes.push(
                "8 GB VRAM tier detected: Series S profile recommended for steady frame pacing and safe VRAM headroom."
                    .to_owned(),
            );
            notes.push(
                "You can switch to Series X (1080p -> 1440p) anytime; MiniVI automatically applies 8 GB headroom guards."
                    .to_owned(),
            );
        }
        VramTier::Mid10To12Gb => {
            settings.console_profile = "series-x".to_owned();
            settings.resolution = "1440".to_owned();
            settings.frame_gen = "off".to_owned();
            settings.ray_tracing = false;
            notes.push(
                "10-12 GB VRAM tier detected: Series X at native 1440p with full stock texture settings."
                    .to_owned(),
            );
        }
        VramTier::High16GbPlus => {
            settings.console_profile = "series-x".to_owned();
            settings.resolution = "1440".to_owned();
            settings.frame_gen = "off".to_owned();
            settings.ray_tracing = false;
            notes.push(
                "16 GB+ VRAM tier detected: Series X at native 1440p with unrestricted texture pools (no 8 GB compromises)."
                    .to_owned(),
            );
            notes.push(
                "Plenty of VRAM headroom available if you want to try 4K output, Frame Generation, or Ray Tracing."
                    .to_owned(),
            );
        }
    }

    // Frame Generation backend hint
    if gpu.supports_dlss_fg {
        settings.frame_gen_type = "auto".to_owned();
        notes.push(
            "RTX 40/50 card detected: native NVIDIA DLSS Frame Generation is available when enabled."
                .to_owned(),
        );
    } else if gpu.older_rtx {
        settings.frame_gen_type = "auto".to_owned();
        notes.push(
            "RTX 20/30 card detected: DLSS upscaling runs natively; AMD FSR 3 is used if you enable Frame Generation."
                .to_owned(),
        );
    } else {
        settings.frame_gen_type = "fsr".to_owned();
        notes.push(format!(
            "{} GPU detected: using built-in upscaling (DLSS disabled automatically).",
            gpu.vendor.display_name()
        ));
    }

    if hw.is_windows_10 {
        notes.push(
            "Windows 10 detected: install the D3D12 Agility SDK in Setup so Shader Model 6.6 pipelines load cleanly."
                .to_owned(),
        );
    }

    let headline = format!(
        "Recommended for {} ({}, {})",
        gpu.name,
        gpu.vram_gb_label,
        gpu.vram_tier.label()
    );

    HardwareRecommendation {
        settings,
        headline,
        notes,
    }
}

/// Builds the exact settings required by PortWatch Lab's "Report a test" specification:
/// - Render 2560x1440 -> Output 3840x2160 (`series-x` + `--res 4k`)
/// - Upscaler on Quality (`DLSS Quality` on NVIDIA RTX, `FSR` 67% on AMD/Intel)
/// - Frame Generation strictly Off (no DLSS FG / FSR FG / framegen-ready)
/// - Fullscreen On (`3840x2160` output) + F3 FPS Overlay On (`VICTORY_OVERLAY=1`)
/// - Uncapped FPS (`1000`) + DRED Off (accurate performance telemetry)
pub fn portwatch_lab_settings(hw: &HardwareInfo) -> LaunchSettings {
    let mut settings = LaunchSettings::default();
    settings.console_profile = "series-x".to_owned();
    settings.resolution = "4k".to_owned();
    if hw.gpu.supports_dlss {
        settings.upscaler = "dlss".to_owned();
        settings.dlss_mode = "quality".to_owned();
    } else {
        settings.upscaler = "fsr".to_owned();
        settings.dlss_mode = "off".to_owned();
    }
    settings.frame_gen = "off".to_owned();
    settings.frame_gen_type = "auto".to_owned();
    settings.frame_gen_ready = false;
    settings.ray_tracing = false;
    settings.fullscreen = true;
    settings.stats_overlay = true;
    settings.fps_limit = 1000;
    settings.dred_mode = "off".to_owned();
    settings.log_level = "info".to_owned();
    settings.skip_intro = false;
    settings.extra_vars = Vec::new();
    settings
}

/// Returns the built-in **PortWatch Lab Report** launch profile tailored to the detected GPU.
pub fn portwatch_lab_profile(hw: &HardwareInfo) -> LaunchProfile {
    let upscaler_label = if hw.gpu.supports_dlss {
        "DLSS Quality"
    } else {
        "FSR Quality (67%)"
    };
    LaunchProfile {
        id: PORTWATCH_LAB_PROFILE_ID.to_owned(),
        name: "PortWatch Lab Report".to_owned(),
        description: format!(
            "Exact PortWatch Lab test specs: 1440p -> 4K (3840x2160), {upscaler_label}, Frame Gen Off, Fullscreen, F3 FPS Overlay On, DRED Off, Uncapped FPS."
        ),
        settings: portwatch_lab_settings(hw),
    }
}

#[cfg(windows)]
pub fn detect_hardware() -> HardwareInfo {
    let all_gpus = enumerate_dxgi_gpus();
    let gpu = all_gpus
        .iter()
        .max_by_key(|g| {
            // Prefer discrete NVIDIA/AMD/Intel over unknown, and highest dedicated VRAM.
            let vendor_rank = match g.vendor {
                GpuVendor::Nvidia | GpuVendor::Amd => 2u64,
                GpuVendor::Intel => 1,
                GpuVendor::Unknown => 0,
            };
            (g.vram_mb, vendor_rank)
        })
        .cloned()
        .unwrap_or_else(|| make_gpu_info("Unknown Direct3D 12 GPU".to_owned(), 0, 0, 0, 0));

    let system_ram_mb = detect_system_ram_mb();
    let (os_name, os_build) = detect_windows_version();
    let is_windows_10 = os_build > 0 && os_build < 22000;
    let cpu_logical_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    HardwareInfo {
        gpu,
        all_gpus,
        system_ram_mb,
        system_ram_gb_label: format_gb_label(system_ram_mb),
        os_name,
        os_build,
        is_windows_10,
        cpu_logical_cores,
    }
}

#[cfg(not(windows))]
pub fn detect_hardware() -> HardwareInfo {
    let gpu = make_gpu_info("Generic GPU".to_owned(), 0, 0, 8192, 0);
    HardwareInfo {
        gpu: gpu.clone(),
        all_gpus: vec![gpu],
        system_ram_mb: 16384,
        system_ram_gb_label: "16 GB".to_owned(),
        os_name: std::env::consts::OS.to_owned(),
        os_build: 0,
        is_windows_10: false,
        cpu_logical_cores: 4,
    }
}

#[cfg(windows)]
fn enumerate_dxgi_gpus() -> Vec<GpuAdapterInfo> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    };

    let mut adapters = Vec::new();
    let factory: IDXGIFactory1 = match unsafe { CreateDXGIFactory1() } {
        Ok(f) => f,
        Err(_) => return adapters,
    };

    let mut index = 0u32;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(index) } {
        index += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        let end = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        let name = String::from_utf16_lossy(&desc.Description[..end])
            .trim()
            .to_owned();
        let vram_mb = (desc.DedicatedVideoMemory as u64) / (1024 * 1024);
        let shared_mb = (desc.SharedSystemMemory as u64) / (1024 * 1024);
        adapters.push(make_gpu_info(
            name,
            desc.VendorId,
            desc.DeviceId,
            vram_mb,
            shared_mb,
        ));
    }
    adapters
}

#[cfg(windows)]
fn detect_system_ram_mb() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_ok() {
        status.ullTotalPhys / (1024 * 1024)
    } else {
        0
    }
}

#[cfg(windows)]
fn detect_windows_version() -> (String, u32) {
    #[repr(C)]
    struct OsVersionInfo {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        service_pack: [u16; 128],
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfo) -> i32;
    }

    let mut info = OsVersionInfo {
        size: std::mem::size_of::<OsVersionInfo>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform: 0,
        service_pack: [0; 128],
    };

    if unsafe { RtlGetVersion(&mut info) } == 0 {
        let edition = if info.major == 10 && info.build >= 22000 {
            "Windows 11"
        } else if info.major == 10 {
            "Windows 10"
        } else {
            "Windows"
        };
        (format!("{edition} (Build {})", info.build), info.build)
    } else {
        ("Windows".to_owned(), 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_hw(name: &str, vendor_id: u32, vram_mb: u64, os_build: u32) -> HardwareInfo {
        let gpu = make_gpu_info(name.to_owned(), vendor_id, 0, vram_mb, 8192);
        HardwareInfo {
            gpu: gpu.clone(),
            all_gpus: vec![gpu],
            system_ram_mb: 32768,
            system_ram_gb_label: "32 GB".to_owned(),
            os_name: format!("Windows (Build {os_build})"),
            os_build,
            is_windows_10: os_build < 22000,
            cpu_logical_cores: 16,
        }
    }

    #[test]
    fn vram_tiers_classify_8_12_16_gb_accurately() {
        assert_eq!(VramTier::from_vram_mb(7949), VramTier::Low8Gb);
        assert_eq!(VramTier::from_vram_mb(8192), VramTier::Low8Gb);
        assert_eq!(VramTier::from_vram_mb(10240), VramTier::Mid10To12Gb);
        assert_eq!(VramTier::from_vram_mb(12288), VramTier::Mid10To12Gb);
        assert_eq!(VramTier::from_vram_mb(16303), VramTier::High16GbPlus);
        assert_eq!(VramTier::from_vram_mb(24576), VramTier::High16GbPlus);
    }

    #[test]
    fn recommend_never_forces_8gb_compromises_on_16gb_card() {
        let hw = fake_hw("NVIDIA GeForce RTX 4060 Ti", 0x10DE, 16303, 26100);
        let rec = recommend_settings(&hw);
        assert_eq!(hw.gpu.vram_tier, VramTier::High16GbPlus);
        assert_eq!(rec.settings.console_profile, "series-x");
        assert_eq!(rec.settings.resolution, "1440");
        assert_eq!(rec.settings.upscaler, "dlss");
        assert_eq!(rec.settings.dlss_mode, "quality");
        assert_eq!(rec.settings.dred_mode, "off");
        assert!(!rec.settings.mouse_keyboard);
        assert!(rec.settings.auto_preload_first_run);
        assert!(hw.gpu.supports_dlss_fg);
    }

    #[test]
    fn recommend_8gb_nvidia_uses_safe_series_s_defaults() {
        let hw = fake_hw("NVIDIA GeForce RTX 3070", 0x10DE, 7949, 26100);
        let rec = recommend_settings(&hw);
        assert_eq!(hw.gpu.vram_tier, VramTier::Low8Gb);
        assert_eq!(rec.settings.console_profile, "series-s");
        assert_eq!(rec.settings.upscaler, "dlss");
        assert_eq!(rec.settings.dlss_mode, "balanced");
        assert!(hw.gpu.older_rtx);
        assert!(!hw.gpu.supports_dlss_fg);
    }

    #[test]
    fn recommend_amd_card_disables_dlss_and_selects_fsr() {
        let hw = fake_hw("AMD Radeon RX 7900 XTX", 0x1002, 24576, 26100);
        let rec = recommend_settings(&hw);
        assert_eq!(rec.settings.console_profile, "series-x");
        assert_eq!(rec.settings.resolution, "1440");
        assert_eq!(rec.settings.upscaler, "fsr");
        assert_eq!(rec.settings.dlss_mode, "off");
        assert_eq!(rec.settings.frame_gen_type, "fsr");
    }

    #[test]
    fn recommend_warns_windows_10_users_about_agility_sdk() {
        let hw = fake_hw("NVIDIA GeForce RTX 4070", 0x10DE, 12288, 19045);
        let rec = recommend_settings(&hw);
        assert!(hw.is_windows_10);
        assert!(rec.notes.iter().any(|n| n.contains("Agility SDK")));
    }

    #[test]
    fn format_gb_label_rounds_cleanly() {
        assert_eq!(format_gb_label(7949), "8 GB");
        assert_eq!(format_gb_label(16303), "16 GB");
        assert_eq!(format_gb_label(12288), "12 GB");
        assert_eq!(format_gb_label(32690), "32 GB");
    }

    #[test]
    fn portwatch_lab_profile_matches_exact_1440p_to_4k_quality_no_fg_specs() {
        let nv = fake_hw("NVIDIA GeForce RTX 4060 Ti", 0x10DE, 8192, 26100);
        let nv_prof = portwatch_lab_profile(&nv);
        assert_eq!(nv_prof.id, PORTWATCH_LAB_PROFILE_ID);
        assert_eq!(nv_prof.settings.console_profile, "series-x");
        assert_eq!(nv_prof.settings.resolution, "4k");
        assert_eq!(nv_prof.settings.upscaler, "dlss");
        assert_eq!(nv_prof.settings.dlss_mode, "quality");
        assert_eq!(nv_prof.settings.frame_gen, "off");
        assert!(!nv_prof.settings.frame_gen_ready);
        assert!(!nv_prof.settings.ray_tracing);
        assert!(nv_prof.settings.fullscreen);
        assert!(nv_prof.settings.stats_overlay);
        assert_eq!(nv_prof.settings.fps_limit, 1000);
        assert_eq!(nv_prof.settings.dred_mode, "off");

        let amd = fake_hw("AMD Radeon RX 7900 XTX", 0x1002, 24576, 26100);
        let amd_prof = portwatch_lab_profile(&amd);
        assert_eq!(amd_prof.settings.console_profile, "series-x");
        assert_eq!(amd_prof.settings.resolution, "4k");
        assert_eq!(amd_prof.settings.upscaler, "fsr");
        assert_eq!(amd_prof.settings.dlss_mode, "off");
        assert_eq!(amd_prof.settings.frame_gen, "off");
        assert!(amd_prof.settings.fullscreen);
        assert!(amd_prof.settings.stats_overlay);
    }
}
