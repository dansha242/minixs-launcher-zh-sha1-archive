use serde::{Deserialize, Serialize};

use crate::config::{
    effective_ray_tracing_mode, version_supports_hw_rt, LaunchProfile, LaunchSettings,
    LauncherConfig,
};

/// Reserved profile ID for the built-in PortWatch Lab benchmark & evidence report preset (Normal / RT Off).
pub const PORTWATCH_LAB_PROFILE_ID: &str = "portwatch-lab";
/// Reserved profile ID for the built-in PortWatch Lab preset with Hardware Ray Tracing enabled.
pub const PORTWATCH_LAB_RT_PROFILE_ID: &str = "portwatch-lab-rt";
/// Reserved profile ID for the built-in 8 GB VRAM / 16 GB RAM Safe preset (Series S, Quality, `--stream-budget 2500`).
pub const SAFE_8GB_16GB_PROFILE_ID: &str = "safe-8gb-16gb";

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

fn default_true() -> bool {
    true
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
    #[serde(default)]
    pub supports_dxr11: bool,
    #[serde(default = "default_true")]
    pub supports_mesh_shaders: bool,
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
    #[serde(default)]
    pub cpu_name: String,
    #[serde(default)]
    pub gpu_driver: Option<String>,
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

/// Detects whether a GPU supports Hardware Ray Tracing (DXR 1.1):
/// - NVIDIA: RTX 20/30/40/50 & RTX workstation cards
/// - AMD: RDNA 2+ (RX 6000/7000/8000/9000, Radeon PRO W6/W7/W8/W9, RDNA 2/3/3.5 iGPUs like 680M/780M/880M/890M)
/// - Intel: Arc discrete & integrated GPUs (Alchemist / Battlemage / Core Ultra Arc)
pub fn gpu_supports_dxr11(vendor: GpuVendor, name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    match vendor {
        GpuVendor::Nvidia => upper.contains("RTX"),
        GpuVendor::Intel => upper.contains("ARC"),
        GpuVendor::Amd => {
            if upper.contains("RDNA 2") || upper.contains("RDNA 3") || upper.contains("RDNA 4") {
                return true;
            }
            if let Some(at) = upper.find("RX") {
                let digits: String = upper[at + 2..]
                    .trim_start()
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if digits.len() == 4 {
                    if let Ok(model) = digits.parse::<u32>() {
                        return model >= 6000;
                    }
                }
            }
            for token in [
                "PRO W6", "PRO W7", "PRO W8", "PRO W9",
                "660M", "680M", "740M", "760M", "780M", "840M", "860M", "880M", "890M",
                "8050S", "8060S",
            ] {
                if upper.contains(token) {
                    return true;
                }
            }
            false
        }
        GpuVendor::Unknown => upper.contains("RTX") || upper.contains("ARC"),
    }
}

/// Heuristic classification of whether a GPU supports DX12 Mesh Shaders (`D3D12_MESH_SHADER_TIER_1`),
/// returning `None` when the adapter name is too generic to tell (live D3D12 probing takes priority on Windows).
///
/// - Supported (`Some(true)`): NVIDIA RTX 20/30/40/50 & GTX 16xx (Turing+), AMD RDNA 2+ (RX 6000/7000/8000/9000 & 660M–890M), Intel Arc.
/// - Unsupported (`Some(false)`): NVIDIA GTX 9xx/10xx & older (Maxwell/Pascal/Kepler/GT/MX/Titan X/V),
///   AMD RX 400/500/5000 (Polaris/Vega/RDNA 1), Intel HD/UHD/Iris.
pub fn gpu_supports_mesh_shaders_by_name(vendor: GpuVendor, name: &str) -> Option<bool> {
    let upper = name.to_ascii_uppercase();
    match vendor {
        GpuVendor::Nvidia => {
            if upper.contains("RTX") || upper.contains("QUADRO T") || upper.contains("MX570") {
                return Some(true);
            }
            if let Some(at) = upper.find("GTX") {
                let digits: String = upper[at + 3..]
                    .trim_start()
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if digits.starts_with("16") && digits.len() == 4 {
                    return Some(true);
                }
                // GTX 4xx/5xx/6xx/7xx/8xx/9xx/10xx and GTX TITAN lack hardware Mesh Shaders.
                return Some(false);
            }
            for legacy in [
                "GT ", "GT-", "MX1", "MX2", "MX3", "MX4", "MX550",
                "TITAN X", "TITAN V", "TITAN BLACK", "TITAN Z",
                "QUADRO K", "QUADRO M", "QUADRO P", "QUADRO GV",
            ] {
                if upper.contains(legacy) {
                    return Some(false);
                }
            }
            None
        }
        GpuVendor::Amd => {
            if gpu_supports_dxr11(GpuVendor::Amd, name) {
                return Some(true);
            }
            if let Some(at) = upper.find("RX") {
                let digits: String = upper[at + 2..]
                    .trim_start()
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if let Ok(model) = digits.parse::<u32>() {
                    if digits.len() == 4 && (5000..6000).contains(&model) {
                        return Some(false);
                    }
                    if digits.len() == 3 && (400..700).contains(&model) {
                        return Some(false);
                    }
                }
            }
            for legacy in [
                "VEGA", "RADEON VII", "PRO W5", "PRO WX",
                "R9 ", "R7 ", "R5 ", "HD 7", "HD 8", "HD 6", "HD 5",
            ] {
                if upper.contains(legacy) {
                    return Some(false);
                }
            }
            None
        }
        GpuVendor::Intel => {
            if upper.contains("ARC") {
                Some(true)
            } else if upper.contains("UHD")
                || upper.contains("HD GRAPHICS")
                || upper.contains("IRIS")
            {
                Some(false)
            } else {
                None
            }
        }
        GpuVendor::Unknown => None,
    }
}

/// Returns whether a GPU supports DX12 Mesh Shaders based on adapter name heuristics,
/// defaulting to `true` for unrecognized names so we never emit false incompatibility warnings.
pub fn gpu_supports_mesh_shaders(vendor: GpuVendor, name: &str) -> bool {
    gpu_supports_mesh_shaders_by_name(vendor, name).unwrap_or(true)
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
    let supports_dxr11 = gpu_supports_dxr11(vendor, &name);
    let supports_mesh_shaders = gpu_supports_mesh_shaders(vendor, &name);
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
        supports_dxr11,
        supports_mesh_shaders,
    }
}

/// Extracts a 4-digit numeric GPU model following `token` (e.g. `"RTX"` -> `4060`, `"RX"` -> `7600`).
fn extract_4digit_gpu_model(upper_name: &str, token: &str) -> Option<u32> {
    let at = upper_name.find(token)?;
    let digits: String = upper_name[at + token.len()..]
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    if digits.len() == 4 {
        digits.parse::<u32>().ok()
    } else {
        None
    }
}

/// Returns `true` when a `<= 8 GB` card is a modern mainstream/upper-midrange 8 GB GPU
/// (e.g. RTX 3060 Ti / 3070 / 4060 / 4060 Ti / 5060, RX 6600 XT / 6650 XT / 7600 / 9060,
/// Intel Arc A750 / B570+) that comfortably runs 1080p + Quality upscaling with RT Off
/// (v2.0 automatically applies `--stream-budget 2500` to hold VRAM around ~5.6–5.9 GB).
/// Cards with `<= 6.5 GB` VRAM (6 GB / 4 GB) or older/entry 8 GB cards (RTX 2060/2070/3050,
/// RX 6500 XT / 6600 non-XT) stay on the conservative 720p/900p + Balanced tier.
pub fn gpu_is_modern_8gb_class(gpu: &GpuAdapterInfo) -> bool {
    if gpu.vram_mb <= 6656 {
        return false;
    }
    let upper = gpu.name.to_ascii_uppercase();
    match gpu.vendor {
        GpuVendor::Nvidia => {
            if let Some(model) = extract_4digit_gpu_model(&upper, "RTX") {
                if (4060..5000).contains(&model) || model >= 5060 {
                    return true;
                }
                if (3070..4000).contains(&model) {
                    return true;
                }
                if model == 3060 && upper.contains("TI") {
                    return true;
                }
            }
            false
        }
        GpuVendor::Amd => {
            if let Some(model) = extract_4digit_gpu_model(&upper, "RX") {
                if model >= 7600 {
                    return true;
                }
                if (6650..7000).contains(&model) {
                    return true;
                }
                if model == 6600 && upper.contains("XT") {
                    return true;
                }
            }
            false
        }
        GpuVendor::Intel => {
            upper.contains("ARC")
                && (upper.contains("A750")
                    || upper.contains("A770")
                    || upper.contains("B570")
                    || upper.contains("B580")
                    || upper.contains("B7"))
        }
        GpuVendor::Unknown => false,
    }
}

/// Returns `true` when the GPU has >= 8 GB VRAM (`> 6656 MiB`, catching 7949+ MiB 8 GB cards)
/// and supports DXR 1.1 Hardware Ray Tracing (NVIDIA RTX, AMD RDNA 2+, Intel Arc).
/// MiniVI v2.0 (`larp`) relies on mandatory RTGI for indirect lighting (~270 MB VRAM, 30+ fps on
/// 8 GB RTX GPUs), so v2.0 defaults to Hardware RT ON (`LARP_HW_RT=1`) on these GPUs.
pub fn gpu_supports_v2_hw_rt_default(gpu: &GpuAdapterInfo) -> bool {
    gpu.supports_dxr11 && gpu.vram_mb > 6656
}

/// Automatically enables Hardware RT (`LARP_HW_RT=1`) when switching from a non-v2 build (or no
/// build) onto a MiniVI v2.0 build on an 8 GB+ DXR 1.1 GPU, unless the user is on the locked
/// PortWatch Lab Normal (RT Off) benchmark preset.
/// Does NOT override a user's explicit RT Off choice when staying within v2.0 builds.
pub fn apply_v2_default_rt_on_build_switch(
    cfg: &mut LauncherConfig,
    hw: &HardwareInfo,
    prev_was_v2: bool,
    next_is_v2: bool,
) -> bool {
    if prev_was_v2
        || !next_is_v2
        || cfg.active_profile_id == PORTWATCH_LAB_PROFILE_ID
        || cfg.active_profile_id == SAFE_8GB_16GB_PROFILE_ID
        || !gpu_supports_v2_hw_rt_default(&hw.gpu)
    {
        return false;
    }
    if effective_ray_tracing_mode(&cfg.launch_settings) == "hw" {
        return false;
    }
    cfg.launch_settings.ray_tracing = true;
    cfg.launch_settings.ray_tracing_mode = "hw".to_owned();
    if let Some(p) = cfg
        .profiles
        .iter_mut()
        .find(|p| p.id == cfg.active_profile_id)
    {
        p.settings.ray_tracing = true;
        p.settings.ray_tracing_mode = "hw".to_owned();
    }
    true
}

/// Computes smart, safe default settings tailored to the detected GPU vendor and VRAM tier
/// (for MiniVI v1 builds; see `recommend_settings_for_version` for v2.0 builds where Hardware RTGI
/// is enabled by default on 8 GB+ DXR 1.1 GPUs).
pub fn recommend_settings(hw: &HardwareInfo) -> HardwareRecommendation {
    recommend_settings_for_version(hw, false)
}

/// Computes smart, safe default settings tailored to the detected GPU vendor, VRAM tier, and
/// whether a MiniVI v2.0 (`larp`) build is active.
/// - On MiniVI v2.0 builds with an 8 GB+ DXR 1.1 GPU: defaults to **Hardware RT ON** (`LARP_HW_RT=1`)
///   because v2.0 relies on lightweight RTGI (~270 MB VRAM, 30+ fps on 8 GB RTX) for indirect
///   lighting (disabling RT makes night and interiors pitch black).
/// - Guarantees one general build: never forces 8 GB compromises onto 10-12 GB or 16 GB+ cards,
///   and never lumps modern 8 GB GPUs (RTX 3060 Ti / 3070 / 4060 / 4060 Ti / 5060 / RX 7600+)
///   into the same conservative 720p/Balanced bucket as 6 GB or older/entry 8 GB cards.
pub fn recommend_settings_for_version(
    hw: &HardwareInfo,
    is_v2_build: bool,
) -> HardwareRecommendation {
    let gpu = &hw.gpu;
    let mut settings = LaunchSettings::default();
    let mut notes = Vec::new();
    let modern_8gb = gpu.vram_tier == VramTier::Low8Gb && gpu_is_modern_8gb_class(gpu);
    let default_v2_hw_rt = is_v2_build && gpu_supports_v2_hw_rt_default(gpu);

    // Upscaler selection by vendor/generation
    if gpu.supports_dlss {
        settings.upscaler = "dlss".to_owned();
        settings.dlss_mode = match gpu.vram_tier {
            VramTier::Low8Gb if modern_8gb => "quality".to_owned(),
            VramTier::Low8Gb => "balanced".to_owned(),
            VramTier::Mid10To12Gb | VramTier::High16GbPlus => "quality".to_owned(),
        };
    } else {
        settings.upscaler = "fsr".to_owned();
        settings.dlss_mode = "off".to_owned();
    }

    // Console profile & resolution by VRAM tier
    match gpu.vram_tier {
        VramTier::Low8Gb if modern_8gb => {
            settings.console_profile = "series-s".to_owned();
            settings.resolution = "1080to1440".to_owned();
            settings.series_s_res = "1080".to_owned();
            settings.frame_gen = "off".to_owned();
            settings.ray_tracing = default_v2_hw_rt;
            settings.ray_tracing_mode = if default_v2_hw_rt { "hw" } else { "off" }.to_owned();
            if default_v2_hw_rt {
                notes.push(
                    "Modern 8 GB RT GPU on MiniXS v2.0: Series S at 1080p with Quality upscaling and Hardware RT On (RTGI indirect lighting uses ~270 MB VRAM and runs 30+ fps on 8 GB RTX cards; v2.0 also applies a 2500 MB stream budget)."
                        .to_owned(),
                );
            } else {
                notes.push(
                    "Modern 8 GB GPU detected: Series S at 1080p with Quality upscaling and RT Off (MiniXS v2.0 automatically applies a 2500 MB stream budget to keep VRAM around ~5.6-5.9 GB)."
                        .to_owned(),
                );
            }
            notes.push(
                "GPUs under 10 GB VRAM only have ~6.5-6.8 GB usable DXGI VRAM on Windows — sticking to Xbox Series S (1080p / 900p) is strongly recommended for smooth gameplay (Series X / 1440p / 4K works best on 10-12+ GB cards)."
                    .to_owned(),
            );
        }
        VramTier::Low8Gb => {
            let is_6gb_or_less = gpu.vram_mb <= 6656;
            settings.console_profile = "series-s".to_owned();
            settings.resolution = "1080to1440".to_owned();
            // Never pair 720p with FSR (triggers console FSR4 1080p mismatch / +0x28f03e8 crash on RDNA 4 & AMD):
            // use 900p whenever FSR is selected.
            settings.series_s_res = if is_6gb_or_less && settings.upscaler != "fsr" {
                "720"
            } else {
                "900"
            }
            .to_owned();
            settings.frame_gen = "off".to_owned();
            settings.stream_budget_mb = None;
            settings.ray_tracing = default_v2_hw_rt;
            settings.ray_tracing_mode = if default_v2_hw_rt { "hw" } else { "off" }.to_owned();
            if is_6gb_or_less {
                notes.push(format!(
                    "6 GB or lower VRAM detected: Series S at {}p with Balanced upscaling and RT Off recommended for safe VRAM headroom.",
                    settings.series_s_res
                ));
            } else if default_v2_hw_rt {
                notes.push(
                    "8 GB RT GPU on MiniXS v2.0: Series S at 900p with Balanced upscaling and Hardware RT On recommended (RTGI indirect lighting uses ~270 MB VRAM and avoids pitch-black interiors/nights)."
                        .to_owned(),
                );
            } else {
                notes.push(
                    "Older/entry 8 GB GPU detected: Series S at 900p with Balanced upscaling and RT Off recommended for steady frame pacing and safe VRAM headroom."
                        .to_owned(),
                );
            }
            notes.push(
                "GPUs under 10 GB VRAM only have ~6.5-6.8 GB usable DXGI VRAM on Windows — sticking to Xbox Series S (1080p / 900p) is strongly recommended for smooth gameplay (Series X / 1440p / 4K works best on 10-12+ GB cards)."
                    .to_owned(),
            );
        }
        VramTier::Mid10To12Gb => {
            settings.console_profile = "series-x".to_owned();
            settings.resolution = if is_v2_build { "native" } else { "1440" }.to_owned();
            settings.frame_gen = "off".to_owned();
            settings.ray_tracing = default_v2_hw_rt;
            settings.ray_tracing_mode = if default_v2_hw_rt { "hw" } else { "off" }.to_owned();
            if default_v2_hw_rt {
                notes.push(
                    "10-12 GB RT GPU on MiniXS v2.0: Series X at Native/Desktop resolution (ultrawide-safe) with Hardware RT On recommended (RTGI indirect lighting + automatic 3500 MB DXGI stream budget & texture aliasing)."
                        .to_owned(),
                );
            } else {
                notes.push(
                    "10-12 GB VRAM tier detected: Series X at native resolution recommended. MiniXS v2.0 automatically manages 10-12 GB VRAM headroom (safe 3500 MB DXGI stream budget + texture aliasing)."
                        .to_owned(),
                );
            }
        }
        VramTier::High16GbPlus => {
            settings.console_profile = "series-x".to_owned();
            settings.resolution = if is_v2_build { "native" } else { "1440" }.to_owned();
            settings.frame_gen = "off".to_owned();
            settings.ray_tracing = default_v2_hw_rt;
            settings.ray_tracing_mode = if default_v2_hw_rt { "hw" } else { "off" }.to_owned();
            if default_v2_hw_rt {
                notes.push(
                    "16 GB+ RT GPU on MiniXS v2.0: Series X at Native/Desktop resolution (ultrawide-safe) with Hardware RT On and unrestricted texture pools (RTGI indirect lighting enabled by default)."
                        .to_owned(),
                );
            } else {
                notes.push(
                    "16 GB+ VRAM tier detected: Series X at native resolution with unrestricted texture pools (no 8 GB compromises)."
                        .to_owned(),
                );
            }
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

    if !gpu.supports_mesh_shaders {
        notes.push(format!(
            "{} lacks hardware DX12 Mesh Shaders — DirectX 12 Feature Level 12_2 is currently required by MiniXS.",
            gpu.name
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
/// - Windowed or Borderless Fullscreen (unlocked — defaults to fullscreen, toggle freely for 21:9/32:9 ultrawide)
/// - F3 FPS Overlay On (`VICTORY_OVERLAY=1`) + Uncapped FPS (`1000`) + DRED Off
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
    settings.ray_tracing_mode = "off".to_owned();
    settings.fullscreen = true;
    settings.stats_overlay = true;
    settings.fps_limit = 1000;
    settings.auto_capture_presentmon = true;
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
            "Exact PortWatch Lab test specs: 1440p -> 4K (3840x2160), {upscaler_label}, Frame Gen Off, Windowed or Fullscreen, F3 FPS Overlay On, DRED Off, Uncapped FPS."
        ),
        settings: portwatch_lab_settings(hw),
    }
}

/// Builds the PortWatch Lab **RT-On** specification tailored to GPU DXR 1.1 capability and
/// active MiniXS build version (defaults to Hardware RT DXR 1.1 on DXR 1.1 GPUs with `v2026.12.03.08+`).
/// On MiniXS `v2.1+`, leaves `stream_budget_mb = None` so built-in DXGI Auto Stream Budget manages
/// VRAM dynamically; falls back to `1600` MiB only on older pre-2.1 builds on 8 GB GPUs.
pub fn portwatch_lab_rt_settings_for_version(
    hw: &HardwareInfo,
    minivi_version: Option<&str>,
) -> LaunchSettings {
    let mut settings = portwatch_lab_settings(hw);
    let use_hw_rt = hw.gpu.supports_dxr11
        && minivi_version.is_none_or(version_supports_hw_rt);
    settings.ray_tracing = true;
    settings.ray_tracing_mode = if use_hw_rt { "hw" } else { "sw" }.to_owned();
    if hw.gpu.vram_tier == VramTier::Low8Gb
        && use_hw_rt
        && !crate::config::is_minivi_v2_1_or_newer(minivi_version)
    {
        settings.stream_budget_mb = Some(1600);
    }
    settings
}

/// Builds the PortWatch Lab **RT-On** specification (same 1440p -> 4K Quality / FG Off / F3 Overlay specs,
/// with Hardware RT on DXR 1.1 GPUs or Software RT otherwise).
pub fn portwatch_lab_rt_settings(hw: &HardwareInfo) -> LaunchSettings {
    portwatch_lab_rt_settings_for_version(hw, None)
}

/// Returns the built-in **PortWatch Lab Report (RT On)** launch profile.
pub fn portwatch_lab_rt_profile(hw: &HardwareInfo) -> LaunchProfile {
    let upscaler_label = if hw.gpu.supports_dlss {
        "DLSS Quality"
    } else {
        "FSR Quality (67%)"
    };
    LaunchProfile {
        id: PORTWATCH_LAB_RT_PROFILE_ID.to_owned(),
        name: "PortWatch Lab Report (RT On)".to_owned(),
        description: format!(
            "Exact PortWatch Lab RT test specs: 1440p -> 4K (3840x2160), {upscaler_label}, Ray Tracing On, Frame Gen Off, Windowed or Fullscreen, F3 FPS Overlay On, DRED Off."
        ),
        settings: portwatch_lab_rt_settings(hw),
    }
}

/// Builds the built-in **8 GB VRAM / 16 GB RAM Safe** settings preset:
/// Series S (1080p), DLSS/FSR Quality, RT Off, Frame Gen Off, and Auto Stream Budget (DXGI Smart
/// Memory) on MiniXS v2.1+ (falling back to `--stream-budget 2000` only on older pre-2.1 builds).
pub fn safe_8gb_16gb_settings_for_version(
    hw: &HardwareInfo,
    minivi_version: Option<&str>,
) -> LaunchSettings {
    let mut settings = LaunchSettings::default();
    settings.console_profile = "series-s".to_owned();
    settings.series_s_res = "1080".to_owned();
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
    settings.ray_tracing_mode = "off".to_owned();
    settings.stream_budget_mb = if crate::config::is_minivi_v2_1_or_newer(minivi_version) {
        None
    } else {
        Some(2000)
    };
    settings.dred_mode = "off".to_owned();
    settings.log_level = "info".to_owned();
    settings.fps_limit = 1000;
    settings
}

/// Builds the built-in **8 GB VRAM / 16 GB RAM Safe** settings preset (defaulting to v2.1+ Auto
/// Stream Budget).
pub fn safe_8gb_16gb_settings(hw: &HardwareInfo) -> LaunchSettings {
    safe_8gb_16gb_settings_for_version(hw, None)
}

/// Returns the built-in **8 GB VRAM / 16 GB RAM Safe** launch profile.
pub fn safe_8gb_16gb_profile(hw: &HardwareInfo) -> LaunchProfile {
    let upscaler_label = if hw.gpu.supports_dlss {
        "DLSS Quality"
    } else {
        "FSR Quality"
    };
    LaunchProfile {
        id: SAFE_8GB_16GB_PROFILE_ID.to_owned(),
        name: "8 GB VRAM / 16 GB RAM Safe".to_owned(),
        description: format!(
            "Low-VRAM & 16 GB RAM safe preset: Series S (1080p), {upscaler_label}, RT Off, Frame Gen Off, Auto Stream Budget (DXGI Smart Memory). On NVIDIA GPUs, also apply nv-profile --mb 1024 for extra RAM headroom."
        ),
        settings: safe_8gb_16gb_settings(hw),
    }
}

/// Returns `true` when `profile_id` is one of the built-in PortWatch Lab presets.
pub fn is_portwatch_lab_profile(profile_id: &str) -> bool {
    matches!(
        profile_id,
        PORTWATCH_LAB_PROFILE_ID | PORTWATCH_LAB_RT_PROFILE_ID
    )
}

/// Returns `true` when `settings` satisfies all locked PortWatch Lab benchmark rules for
/// `active_profile_id` (`portwatch-lab` / `portwatch-lab-rt`).
/// Notably, `fullscreen` is intentionally unlocked (both Windowed and Borderless Fullscreen are
/// compliant so 21:9 / 32:9 ultrawide monitors avoid 16:9 stretching).
pub fn is_portwatch_lab_compliant(active_profile_id: &str, settings: &LaunchSettings) -> bool {
    let is_rt_preset = active_profile_id == PORTWATCH_LAB_RT_PROFILE_ID;
    let upscaler_ok = (settings.upscaler == "dlss" && settings.dlss_mode == "quality")
        || settings.upscaler == "fsr";
    let rt_ok = if is_rt_preset {
        classify_rt_mode(settings) != "off"
    } else {
        classify_rt_mode(settings) == "off"
    };
    settings.console_profile == "series-x"
        && settings.resolution == "4k"
        && upscaler_ok
        && settings.frame_gen == "off"
        && !settings.frame_gen_ready
        && settings.fps_limit >= 1000
        && settings.stats_overlay
        && settings.dred_mode == "off"
        && rt_ok
}

/// Classifies the active ray-tracing mode (`"off"`, `"hw"`, or `"sw"`) from launch settings.
pub fn classify_rt_mode(settings: &LaunchSettings) -> &'static str {
    let hw_override = settings.extra_vars.iter().any(|ov| {
        if !ov.enabled {
            return false;
        }
        let k = ov.key.trim().to_ascii_uppercase();
        let v = ov.value.trim().to_ascii_lowercase();
        ((k == "VICTORY_HW_RT" || k == "MINIVI_HW_RT" || k == "LARP_HW_RT") && v == "1")
            || ((k == "VICTORY_RT_MODE" || k == "MINIVI_RT_MODE") && v == "hw")
    });
    if hw_override {
        return "hw";
    }
    let sw_override = settings.extra_vars.iter().any(|ov| {
        if !ov.enabled {
            return false;
        }
        let k = ov.key.trim().to_ascii_uppercase();
        let v = ov.value.trim().to_ascii_lowercase();
        ((k == "VICTORY_SW_RT"
            || k == "MINIVI_SW_RT"
            || k == "VICTORY_BVH_BUILDER"
            || k == "MINIVI_BVH_BUILDER"
            || k == "VICTORY_RAYS"
            || k == "MINIVI_RAYS")
            && v == "1")
            || ((k == "VICTORY_RT_MODE" || k == "MINIVI_RT_MODE") && v == "sw")
    });
    let base = effective_ray_tracing_mode(settings);
    if base != "off" {
        base
    } else if sw_override {
        "sw"
    } else {
        "off"
    }
}

/// Maps active profile + RT setting to canonical preset slug (`"portwatch-normal"`, `"portwatch-rt"`, or `"custom"`).
pub fn classify_preset_slug(active_profile_id: &str, settings: &LaunchSettings) -> &'static str {
    if active_profile_id == PORTWATCH_LAB_RT_PROFILE_ID {
        "portwatch-rt"
    } else if active_profile_id == PORTWATCH_LAB_PROFILE_ID {
        if classify_rt_mode(settings) != "off" {
            "portwatch-rt"
        } else {
            "portwatch-normal"
        }
    } else {
        "custom"
    }
}

/// Formats an NVIDIA UMD driver `LARGE_INTEGER` (packed 4×u16 `a.b.c.d`, e.g. `32.0.16.2124`)
/// into the standard display version (`"621.24"`), or `a.b.c.d` for non-NVIDIA adapters.
pub fn format_umd_driver_version(vendor: GpuVendor, raw: i64) -> Option<String> {
    if raw <= 0 {
        return None;
    }
    let u = raw as u64;
    let a = (u >> 48) & 0xFFFF;
    let b = (u >> 32) & 0xFFFF;
    let c = (u >> 16) & 0xFFFF;
    let d = u & 0xFFFF;
    if vendor == GpuVendor::Nvidia && c >= 10 {
        let major = (c % 10) * 100 + (d / 100);
        let minor = d % 100;
        if major >= 300 {
            return Some(format!("{major}.{minor:02}"));
        }
    }
    Some(format!("{a}.{b}.{c}.{d}"))
}

/// Cleans a raw Windows CPU brand string (removes trademark glyphs and extra spaces).
pub fn clean_cpu_brand_string(raw: &str) -> String {
    let cleaned = raw
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace("(r)", "")
        .replace("(tm)", "");
    let trimmed = cleaned.split('@').next().unwrap_or(&cleaned);
    trimmed
        .split_whitespace()
        .filter(|tok| !tok.eq_ignore_ascii_case("CPU"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(windows)]
pub fn detect_hardware() -> HardwareInfo {
    let all_with_drivers = enumerate_dxgi_gpus_with_drivers();
    let best = all_with_drivers
        .iter()
        .max_by_key(|(g, _)| {
            // Prefer discrete NVIDIA/AMD/Intel over unknown, and highest dedicated VRAM.
            let vendor_rank = match g.vendor {
                GpuVendor::Nvidia | GpuVendor::Amd => 2u64,
                GpuVendor::Intel => 1,
                GpuVendor::Unknown => 0,
            };
            (g.vram_mb, vendor_rank)
        })
        .cloned();
    let (gpu, gpu_driver) = best.unwrap_or_else(|| {
        (
            make_gpu_info("Unknown Direct3D 12 GPU".to_owned(), 0, 0, 0, 0),
            None,
        )
    });
    let all_gpus = all_with_drivers.into_iter().map(|(g, _)| g).collect();

    let system_ram_mb = detect_system_ram_mb();
    let (os_name, os_build) = detect_windows_version();
    let is_windows_10 = os_build > 0 && os_build < 22000;
    let cpu_logical_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let cpu_name = detect_cpu_name();

    HardwareInfo {
        gpu,
        all_gpus,
        system_ram_mb,
        system_ram_gb_label: format_gb_label(system_ram_mb),
        os_name,
        os_build,
        is_windows_10,
        cpu_logical_cores,
        cpu_name,
        gpu_driver,
    }
}

#[cfg(target_os = "linux")]
pub fn detect_hardware() -> HardwareInfo {
    crate::hardware_linux::detect()
}

#[cfg(not(any(windows, target_os = "linux")))]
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
        cpu_name: "Unknown CPU".to_owned(),
        gpu_driver: None,
    }
}

#[cfg(windows)]
fn probe_d3d12_mesh_shaders(
    adapter: &windows::Win32::Graphics::Dxgi::IDXGIAdapter1,
) -> Option<bool> {
    use windows::core::{IUnknown, Interface};
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Direct3D12::{
        D3D12CreateDevice, ID3D12Device, D3D12_FEATURE_D3D12_OPTIONS7,
        D3D12_FEATURE_DATA_D3D12_OPTIONS7, D3D12_MESH_SHADER_TIER_NOT_SUPPORTED,
    };

    let unk: IUnknown = adapter.cast().ok()?;
    let mut device: Option<ID3D12Device> = None;
    unsafe {
        D3D12CreateDevice(&unk, D3D_FEATURE_LEVEL_11_0, &mut device).ok()?;
    }
    let device = device?;
    let mut opts7 = D3D12_FEATURE_DATA_D3D12_OPTIONS7::default();
    let hr = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS7,
            (&mut opts7 as *mut D3D12_FEATURE_DATA_D3D12_OPTIONS7).cast(),
            std::mem::size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS7>() as u32,
        )
    };
    if hr.is_ok() {
        Some(opts7.MeshShaderTier != D3D12_MESH_SHADER_TIER_NOT_SUPPORTED)
    } else {
        // Older inbox D3D12 runtime may not recognize OPTIONS7; let the name heuristic decide.
        None
    }
}

#[cfg(windows)]
fn enumerate_dxgi_gpus_with_drivers() -> Vec<(GpuAdapterInfo, Option<String>)> {
    use windows::core::Interface;
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIDevice, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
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
        let mut info = make_gpu_info(
            name,
            desc.VendorId,
            desc.DeviceId,
            vram_mb,
            shared_mb,
        );
        if let Some(hw_mesh) = probe_d3d12_mesh_shaders(&adapter) {
            info.supports_mesh_shaders = hw_mesh;
        }
        let driver = unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }
            .ok()
            .and_then(|raw| format_umd_driver_version(info.vendor, raw));
        adapters.push((info, driver));
    }
    adapters
}

#[cfg(windows)]
fn detect_cpu_name() -> String {
    const HKEY_LOCAL_MACHINE: isize = -2147483646; // 0x80000002
    const RRF_RT_REG_SZ: u32 = 0x0000_0002;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            hkey: isize,
            sub_key: *const u16,
            value: *const u16,
            flags: u32,
            pdw_type: *mut u32,
            pv_data: *mut core::ffi::c_void,
            pcb_data: *mut u32,
        ) -> i32;
    }

    let sub_key: Vec<u16> = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0\0"
        .encode_utf16()
        .collect();
    let val_name: Vec<u16> = "ProcessorNameString\0".encode_utf16().collect();
    let mut buf = [0u16; 256];
    let mut byte_len = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            sub_key.as_ptr(),
            val_name.as_ptr(),
            RRF_RT_REG_SZ,
            core::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut byte_len,
        )
    };
    if status == 0 && byte_len >= 2 {
        let len_u16 = ((byte_len as usize) / 2).min(buf.len());
        let nul = buf[..len_u16]
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(len_u16);
        let raw = String::from_utf16_lossy(&buf[..nul]);
        let cleaned = clean_cpu_brand_string(&raw);
        if !cleaned.is_empty() {
            return cleaned;
        }
    }
    "Unknown CPU".to_owned()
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
            cpu_name: "Intel Core i7-13700F".to_owned(),
            gpu_driver: Some("621.24".to_owned()),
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
    fn recommend_8gb_splits_modern_8gb_from_6gb_and_entry_8gb() {
        // Modern 8 GB NVIDIA GPUs -> Series S 1080p + DLSS Quality + RT Off
        for (name, vram_mb, expected_dlss_fg, expected_older_rtx) in [
            ("NVIDIA GeForce RTX 3060 Ti", 8192, false, true),
            ("NVIDIA GeForce RTX 3070", 7949, false, true),
            ("NVIDIA GeForce RTX 4060", 8188, true, false),
            ("NVIDIA GeForce RTX 4060 Ti", 8188, true, false),
            ("NVIDIA GeForce RTX 5060", 8192, true, false),
        ] {
            let hw = fake_hw(name, 0x10DE, vram_mb, 26100);
            let rec = recommend_settings(&hw);
            assert_eq!(hw.gpu.vram_tier, VramTier::Low8Gb, "{name}");
            assert!(gpu_is_modern_8gb_class(&hw.gpu), "{name}");
            assert_eq!(rec.settings.console_profile, "series-s", "{name}");
            assert_eq!(rec.settings.series_s_res, "1080", "{name}");
            assert_eq!(rec.settings.resolution, "1080to1440", "{name}");
            assert_eq!(rec.settings.upscaler, "dlss", "{name}");
            assert_eq!(rec.settings.dlss_mode, "quality", "{name}");
            assert!(!rec.settings.ray_tracing, "{name}");
            assert_eq!(rec.settings.ray_tracing_mode, "off", "{name}");
            assert_eq!(hw.gpu.supports_dlss_fg, expected_dlss_fg, "{name}");
            assert_eq!(hw.gpu.older_rtx, expected_older_rtx, "{name}");
        }

        // Modern 8 GB AMD GPU (RX 7600) -> Series S 1080p + FSR + RT Off
        let rx7600 = fake_hw("AMD Radeon RX 7600", 0x1002, 8176, 26100);
        let rx7600_rec = recommend_settings(&rx7600);
        assert!(gpu_is_modern_8gb_class(&rx7600.gpu));
        assert_eq!(rx7600_rec.settings.console_profile, "series-s");
        assert_eq!(rx7600_rec.settings.series_s_res, "1080");
        assert_eq!(rx7600_rec.settings.upscaler, "fsr");
        assert_eq!(rx7600_rec.settings.dlss_mode, "off");
        assert!(!rx7600_rec.settings.ray_tracing);

        // <= 6 GB VRAM (RTX 2060 6 GB) -> Series S 720p + DLSS Balanced + RT Off
        let rtx2060 = fake_hw("NVIDIA GeForce RTX 2060", 0x10DE, 6144, 26100);
        let rtx2060_rec = recommend_settings(&rtx2060);
        assert!(!gpu_is_modern_8gb_class(&rtx2060.gpu));
        assert_eq!(rtx2060_rec.settings.console_profile, "series-s");
        assert_eq!(rtx2060_rec.settings.series_s_res, "720");
        assert_eq!(rtx2060_rec.settings.upscaler, "dlss");
        assert_eq!(rtx2060_rec.settings.dlss_mode, "balanced");
        assert!(!rtx2060_rec.settings.ray_tracing);

        // Older / entry 8 GB (RTX 3050 8 GB) -> Series S 900p + DLSS Balanced + RT Off
        let rtx3050 = fake_hw("NVIDIA GeForce RTX 3050", 0x10DE, 8192, 26100);
        let rtx3050_rec = recommend_settings(&rtx3050);
        assert!(!gpu_is_modern_8gb_class(&rtx3050.gpu));
        assert_eq!(rtx3050_rec.settings.console_profile, "series-s");
        assert_eq!(rtx3050_rec.settings.series_s_res, "900");
        assert_eq!(rtx3050_rec.settings.upscaler, "dlss");
        assert_eq!(rtx3050_rec.settings.dlss_mode, "balanced");
        assert!(!rtx3050_rec.settings.ray_tracing);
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
        assert!(
            rec.notes.iter().any(|n| n.contains("3500 MB") && n.contains("10-12 GB VRAM headroom")),
            "10-12 GB tier tip should mention automatic MiniVI v2.0 headroom management"
        );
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
        assert_eq!(nv_prof.settings.ray_tracing_mode, "off");
        assert_eq!(nv_prof.settings.stream_budget_mb, None);
        assert!(nv_prof.settings.fullscreen);
        assert!(nv_prof.settings.stats_overlay);
        assert_eq!(nv_prof.settings.fps_limit, 1000);
        assert_eq!(nv_prof.settings.dred_mode, "off");
        assert!(nv_prof.settings.auto_capture_presentmon);

        let rt_prof = portwatch_lab_rt_profile(&nv);
        assert!(rt_prof.settings.ray_tracing);
        assert_eq!(rt_prof.settings.ray_tracing_mode, "hw");
        assert_eq!(rt_prof.settings.stream_budget_mb, None);
        assert!(rt_prof.settings.auto_capture_presentmon);
        assert_eq!(
            portwatch_lab_rt_settings_for_version(&nv, Some("v2.0.0")).stream_budget_mb,
            Some(1600)
        );

        let safe_prof = safe_8gb_16gb_profile(&nv);
        assert_eq!(safe_prof.id, SAFE_8GB_16GB_PROFILE_ID);
        assert_eq!(safe_prof.settings.console_profile, "series-s");
        assert_eq!(safe_prof.settings.series_s_res, "1080");
        assert_eq!(safe_prof.settings.upscaler, "dlss");
        assert_eq!(safe_prof.settings.dlss_mode, "quality");
        assert!(!safe_prof.settings.ray_tracing);
        assert_eq!(safe_prof.settings.ray_tracing_mode, "off");
        assert_eq!(safe_prof.settings.stream_budget_mb, None);
        assert_eq!(
            safe_8gb_16gb_settings_for_version(&nv, Some("v2.0.0")).stream_budget_mb,
            Some(2000)
        );

        let normal_rec = recommend_settings(&nv);
        assert!(!normal_rec.settings.auto_capture_presentmon);

        let amd = fake_hw("AMD Radeon RX 7900 XTX", 0x1002, 24576, 26100);
        let amd_prof = portwatch_lab_profile(&amd);
        let amd_rt_prof = portwatch_lab_rt_profile(&amd);
        assert_eq!(amd_rt_prof.settings.stream_budget_mb, None);
        assert_eq!(amd_prof.settings.console_profile, "series-x");
        assert_eq!(amd_prof.settings.resolution, "4k");
        assert_eq!(amd_prof.settings.upscaler, "fsr");
        assert_eq!(amd_prof.settings.dlss_mode, "off");
        assert_eq!(amd_prof.settings.frame_gen, "off");
        assert!(amd_prof.settings.fullscreen);
        assert!(amd_prof.settings.stats_overlay);
        assert!(amd_prof.settings.auto_capture_presentmon);

        // Fullscreen is unlocked on PortWatch Lab presets (windowed or fullscreen both compliant)
        let mut nv_windowed = nv_prof.settings.clone();
        nv_windowed.fullscreen = false;
        assert!(is_portwatch_lab_compliant(PORTWATCH_LAB_PROFILE_ID, &nv_prof.settings));
        assert!(is_portwatch_lab_compliant(PORTWATCH_LAB_PROFILE_ID, &nv_windowed));
        assert_eq!(
            classify_preset_slug(PORTWATCH_LAB_PROFILE_ID, &nv_windowed),
            "portwatch-normal"
        );

        let mut rt_windowed = rt_prof.settings.clone();
        rt_windowed.fullscreen = false;
        assert!(is_portwatch_lab_compliant(PORTWATCH_LAB_RT_PROFILE_ID, &rt_prof.settings));
        assert!(is_portwatch_lab_compliant(PORTWATCH_LAB_RT_PROFILE_ID, &rt_windowed));
        assert_eq!(
            classify_preset_slug(PORTWATCH_LAB_RT_PROFILE_ID, &rt_windowed),
            "portwatch-rt"
        );

        // Locked benchmark specs remain strictly enforced
        let mut bad_res = nv_windowed.clone();
        bad_res.resolution = "1440".to_owned();
        assert!(!is_portwatch_lab_compliant(PORTWATCH_LAB_PROFILE_ID, &bad_res));

        let mut bad_console = nv_windowed.clone();
        bad_console.console_profile = "series-s".to_owned();
        assert!(!is_portwatch_lab_compliant(PORTWATCH_LAB_PROFILE_ID, &bad_console));

        let mut bad_upscaler = nv_windowed.clone();
        bad_upscaler.dlss_mode = "performance".to_owned();
        assert!(!is_portwatch_lab_compliant(PORTWATCH_LAB_PROFILE_ID, &bad_upscaler));

        let mut bad_fg = nv_windowed.clone();
        bad_fg.frame_gen = "2x".to_owned();
        assert!(!is_portwatch_lab_compliant(PORTWATCH_LAB_PROFILE_ID, &bad_fg));

        let mut bad_fps = nv_windowed.clone();
        bad_fps.fps_limit = 60;
        assert!(!is_portwatch_lab_compliant(PORTWATCH_LAB_PROFILE_ID, &bad_fps));

        let mut bad_rt = rt_windowed.clone();
        bad_rt.ray_tracing = false;
        bad_rt.ray_tracing_mode = "off".to_owned();
        assert!(!is_portwatch_lab_compliant(PORTWATCH_LAB_RT_PROFILE_ID, &bad_rt));
    }

    #[test]
    fn detects_dxr11_support_across_nvidia_amd_and_intel_gpus() {
        // Supported DXR 1.1 GPUs: RTX, RDNA 2+, Intel Arc
        assert!(gpu_supports_dxr11(GpuVendor::Nvidia, "NVIDIA GeForce RTX 2060"));
        assert!(gpu_supports_dxr11(GpuVendor::Nvidia, "NVIDIA GeForce RTX 4060 Ti"));
        assert!(gpu_supports_dxr11(GpuVendor::Nvidia, "NVIDIA GeForce RTX 5090"));
        assert!(gpu_supports_dxr11(GpuVendor::Amd, "AMD Radeon RX 6600 XT"));
        assert!(gpu_supports_dxr11(GpuVendor::Amd, "AMD Radeon RX 7900 XTX"));
        assert!(gpu_supports_dxr11(GpuVendor::Amd, "AMD Radeon RX 9070 XT"));
        assert!(gpu_supports_dxr11(GpuVendor::Amd, "AMD Radeon 780M Graphics"));
        assert!(gpu_supports_dxr11(GpuVendor::Amd, "AMD Radeon PRO W7900"));
        assert!(gpu_supports_dxr11(GpuVendor::Intel, "Intel(R) Arc(TM) A770 Graphics"));
        assert!(gpu_supports_dxr11(GpuVendor::Intel, "Intel(R) Arc(TM) B580 Graphics"));

        // Non-DXR 1.1 GPUs
        assert!(!gpu_supports_dxr11(GpuVendor::Nvidia, "NVIDIA GeForce GTX 1080 Ti"));
        assert!(!gpu_supports_dxr11(GpuVendor::Nvidia, "NVIDIA GeForce GTX 1660 SUPER"));
        assert!(!gpu_supports_dxr11(GpuVendor::Amd, "AMD Radeon RX 5700 XT"));
        assert!(!gpu_supports_dxr11(GpuVendor::Amd, "AMD Radeon RX 580 Series"));
        assert!(!gpu_supports_dxr11(GpuVendor::Intel, "Intel(R) UHD Graphics 770"));

        // Version-aware PortWatch Lab RT preset: HW-RT on DXR 1.1 + v2026.12.03.08+, SW-RT on .07 or GTX
        let rtx = fake_hw("NVIDIA GeForce RTX 4060 Ti", 0x10DE, 8192, 26100);
        let s08 = portwatch_lab_rt_settings_for_version(&rtx, Some("v2026.12.03.08"));
        assert_eq!(s08.ray_tracing_mode, "hw");
        assert_eq!(classify_rt_mode(&s08), "hw");

        let s07 = portwatch_lab_rt_settings_for_version(&rtx, Some("v2026.12.03.07"));
        assert_eq!(s07.ray_tracing_mode, "sw");
        assert_eq!(classify_rt_mode(&s07), "sw");

        let gtx = fake_hw("NVIDIA GeForce GTX 1080 Ti", 0x10DE, 11264, 26100);
        let gtx08 = portwatch_lab_rt_settings_for_version(&gtx, Some("v2026.12.03.08"));
        assert_eq!(gtx08.ray_tracing_mode, "sw");
        assert_eq!(classify_rt_mode(&gtx08), "sw");
    }

    #[test]
    fn detects_dx12_mesh_shader_support_and_flags_older_gpus() {
        // GPUs WITH DX12 Mesh Shaders
        assert!(gpu_supports_mesh_shaders(GpuVendor::Nvidia, "NVIDIA GeForce RTX 2060"));
        assert!(gpu_supports_mesh_shaders(GpuVendor::Nvidia, "NVIDIA GeForce RTX 4060 Ti"));
        assert!(gpu_supports_mesh_shaders(GpuVendor::Nvidia, "NVIDIA GeForce RTX 5090"));
        assert!(gpu_supports_mesh_shaders(GpuVendor::Nvidia, "NVIDIA GeForce GTX 1660 SUPER"));
        assert!(gpu_supports_mesh_shaders(GpuVendor::Amd, "AMD Radeon RX 6600 XT"));
        assert!(gpu_supports_mesh_shaders(GpuVendor::Amd, "AMD Radeon RX 7900 XTX"));
        assert!(gpu_supports_mesh_shaders(GpuVendor::Amd, "AMD Radeon RX 9070 XT"));
        assert!(gpu_supports_mesh_shaders(GpuVendor::Amd, "AMD Radeon 780M Graphics"));
        assert!(gpu_supports_mesh_shaders(GpuVendor::Intel, "Intel(R) Arc(TM) A770 Graphics"));
        assert!(gpu_supports_mesh_shaders(GpuVendor::Intel, "Intel(R) Arc(TM) B580 Graphics"));

        // GPUs WITHOUT DX12 Mesh Shaders (FL 12_2 required warning)
        assert!(!gpu_supports_mesh_shaders(GpuVendor::Nvidia, "NVIDIA GeForce GTX 970"));
        assert!(!gpu_supports_mesh_shaders(GpuVendor::Nvidia, "NVIDIA GeForce GTX 980 Ti"));
        assert!(!gpu_supports_mesh_shaders(GpuVendor::Nvidia, "NVIDIA GeForce GTX 1060 6GB"));
        assert!(!gpu_supports_mesh_shaders(GpuVendor::Nvidia, "NVIDIA GeForce GTX 1080 Ti"));
        assert!(!gpu_supports_mesh_shaders(GpuVendor::Amd, "AMD Radeon RX 480 Graphics"));
        assert!(!gpu_supports_mesh_shaders(GpuVendor::Amd, "AMD Radeon RX 580 Series"));
        assert!(!gpu_supports_mesh_shaders(GpuVendor::Amd, "AMD Radeon RX 5700 XT"));
        assert!(!gpu_supports_mesh_shaders(GpuVendor::Amd, "AMD Radeon RX Vega 64"));
        assert!(!gpu_supports_mesh_shaders(GpuVendor::Intel, "Intel(R) UHD Graphics 770"));
        assert!(!gpu_supports_mesh_shaders(GpuVendor::Intel, "Intel(R) Iris(R) Xe Graphics"));

        // Unknown / generic GPU names must NOT trigger false incompatibility warnings
        assert!(gpu_supports_mesh_shaders(GpuVendor::Unknown, "Unknown Direct3D 12 GPU"));
        assert!(gpu_supports_mesh_shaders(GpuVendor::Amd, "AMD Radeon(TM) Graphics"));

        // Hardware recommendation also notes when Mesh Shaders are missing
        let gtx1080 = fake_hw("NVIDIA GeForce GTX 1080 Ti", 0x10DE, 11264, 26100);
        assert!(!gtx1080.gpu.supports_mesh_shaders);
        let rec = recommend_settings(&gtx1080);
        assert!(rec.notes.iter().any(|n| n.contains("Feature Level 12_2")));
    }

    #[test]
    fn v2_recommendations_and_build_switch_default_to_hardware_rt_on_8gb_plus_rt_gpus() {
        // 1. Modern 8 GB RTX (RTX 4060 Ti 8 GB) on v2.0 -> Hardware RT ON
        let rtx4060ti = fake_hw("NVIDIA GeForce RTX 4060 Ti", 0x10DE, 8188, 26100);
        let rec_v2 = recommend_settings_for_version(&rtx4060ti, true);
        assert!(rec_v2.settings.ray_tracing);
        assert_eq!(rec_v2.settings.ray_tracing_mode, "hw");
        assert_eq!(rec_v2.settings.console_profile, "series-s");
        assert_eq!(rec_v2.settings.series_s_res, "1080");

        // Same GPU on v1 still defaults to RT Off
        let rec_v1 = recommend_settings_for_version(&rtx4060ti, false);
        assert!(!rec_v1.settings.ray_tracing);
        assert_eq!(rec_v1.settings.ray_tracing_mode, "off");

        // 2. 6 GB RTX 2060 and non-DXR GTX 1660 stay RT Off even on v2.0
        let rtx2060_6gb = fake_hw("NVIDIA GeForce RTX 2060", 0x10DE, 6144, 26100);
        let rec_6gb = recommend_settings_for_version(&rtx2060_6gb, true);
        assert!(!rec_6gb.settings.ray_tracing);
        assert_eq!(rec_6gb.settings.ray_tracing_mode, "off");

        let gtx1660 = fake_hw("NVIDIA GeForce GTX 1660 SUPER", 0x10DE, 8192, 26100);
        let rec_gtx = recommend_settings_for_version(&gtx1660, true);
        assert!(!rec_gtx.settings.ray_tracing);
        assert_eq!(rec_gtx.settings.ray_tracing_mode, "off");

        // 3. Switching from v1 -> v2.0 auto-enables HW RT on default profile,
        //    but respects manual RT Off when switching between v2.0 builds or on PortWatch Normal
        let mut cfg = LauncherConfig::default();
        cfg.active_profile_id = "default".to_owned();
        cfg.launch_settings.ray_tracing = false;
        cfg.launch_settings.ray_tracing_mode = "off".to_owned();
        assert!(apply_v2_default_rt_on_build_switch(&mut cfg, &rtx4060ti, false, true));
        assert!(cfg.launch_settings.ray_tracing);
        assert_eq!(cfg.launch_settings.ray_tracing_mode, "hw");

        // Manual RT Off while staying on v2.0 is NOT overridden
        cfg.launch_settings.ray_tracing = false;
        cfg.launch_settings.ray_tracing_mode = "off".to_owned();
        assert!(!apply_v2_default_rt_on_build_switch(&mut cfg, &rtx4060ti, true, true));
        assert_eq!(cfg.launch_settings.ray_tracing_mode, "off");

        // PortWatch Lab Normal (RT Off) is NOT overridden even on v1 -> v2 switch
        cfg.active_profile_id = PORTWATCH_LAB_PROFILE_ID.to_owned();
        assert!(!apply_v2_default_rt_on_build_switch(&mut cfg, &rtx4060ti, false, true));
        assert_eq!(cfg.launch_settings.ray_tracing_mode, "off");
    }

    #[test]
    fn sub_10gb_auto_tune_gives_honest_dxgi_guidance_and_never_pairs_720p_with_fsr() {
        let rtx4060 = fake_hw("NVIDIA GeForce RTX 4060", 0x10DE, 8192, 26100);
        let rec_nv = recommend_settings_for_version(&rtx4060, true);
        let joined_nv = rec_nv.notes.join(" ");
        assert!(
            !joined_nv.contains("You can switch to Series X (1080p -> 1440p) anytime"),
            "old misleading Series X note should be removed: {joined_nv}"
        );
        assert!(joined_nv.contains("6.5-6.8 GB usable"));
        assert_eq!(rec_nv.settings.console_profile, "series-s");

        // RDNA 4 8 GB / 6 GB AMD GPU with FSR must NEVER choose 720p + FSR
        let rx9060_8gb = fake_hw("AMD Radeon RX 9060 XT", 0x1002, 8192, 26100);
        let rec_rdna4 = recommend_settings_for_version(&rx9060_8gb, true);
        assert_eq!(rec_rdna4.settings.upscaler, "fsr");
        assert_ne!(rec_rdna4.settings.series_s_res, "720");
        assert!(rec_rdna4.notes.join(" ").contains("6.5-6.8 GB usable"));

        let rx_6gb = fake_hw("AMD Radeon RX 6500 XT", 0x1002, 6144, 26100);
        let rec_amd6 = recommend_settings_for_version(&rx_6gb, true);
        assert_eq!(rec_amd6.settings.upscaler, "fsr");
        assert_eq!(rec_amd6.settings.series_s_res, "900");
        assert!(!rec_amd6.notes.join(" ").contains("Series S at 720p"));
    }
}
