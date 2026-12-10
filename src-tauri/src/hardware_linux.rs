use std::collections::HashSet;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::hardware::{
    clean_cpu_brand_string, format_gb_label, make_gpu_info, GpuAdapterInfo, HardwareInfo,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrmCard {
    pub vendor_id: u32,
    pub device_id: u32,
    pub vram_mb: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VkDevice {
    pub name: String,
    pub vendor_id: u32,
    pub device_id: u32,
    pub driver_info: Option<String>,
}

/// Parses a hex identifier such as `"0x1002\n"` into `0x1002`.
pub fn parse_hex_id(s: &str) -> Option<u32> {
    let trimmed = s.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if hex.is_empty() {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

/// Parses `MemTotal` from `/proc/meminfo` in MiB.
pub fn parse_meminfo_total_mb(s: &str) -> Option<u64> {
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb = rest.split_whitespace().next()?.parse::<u64>().ok()?;
            return Some(kb / 1024);
        }
    }
    None
}

/// Parses `(first_model_name, processor_count)` from `/proc/cpuinfo`.
pub fn parse_cpuinfo(s: &str) -> (String, u32) {
    let mut model_name: Option<String> = None;
    let mut count: u32 = 0;

    for line in s.lines() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let key_trimmed = key.trim();
        if key_trimmed == "processor" {
            count = count.saturating_add(1);
        } else if key_trimmed == "model name" && model_name.is_none() {
            let cleaned = clean_cpu_brand_string(val.trim());
            if !cleaned.is_empty() {
                model_name = Some(cleaned);
            }
        }
    }

    (
        model_name.unwrap_or_else(|| "Unknown CPU".to_owned()),
        count,
    )
}

/// Extracts `PRETTY_NAME` from `/etc/os-release`.
pub fn parse_os_release_pretty_name(s: &str) -> Option<String> {
    for line in s.lines() {
        let trimmed = line.trim();
        if let Some(raw) = trimmed.strip_prefix("PRETTY_NAME=") {
            let val = raw.trim().trim_matches('"').trim_matches('\'').trim();
            if !val.is_empty() {
                return Some(val.to_owned());
            }
        }
    }
    None
}

fn is_gpu_header(line: &str) -> bool {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix("GPU") {
        if let Some(digits) = rest.strip_suffix(':') {
            return !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
        }
    }
    false
}

/// Parses the `Devices:` section of `vulkaninfo --summary`.
pub fn parse_vulkaninfo_summary(s: &str) -> Vec<VkDevice> {
    let mut devices = Vec::new();
    let mut in_devices = false;
    let mut in_gpu = false;
    let mut name: Option<String> = None;
    let mut vendor_id: Option<u32> = None;
    let mut device_id: Option<u32> = None;
    let mut driver_info: Option<String> = None;

    let flush = |devices: &mut Vec<VkDevice>,
                 name: &mut Option<String>,
                 vendor_id: &mut Option<u32>,
                 device_id: &mut Option<u32>,
                 driver_info: &mut Option<String>| {
        if let (Some(n), Some(v), Some(d)) = (name.take(), vendor_id.take(), device_id.take()) {
            devices.push(VkDevice {
                name: n,
                vendor_id: v,
                device_id: d,
                driver_info: driver_info.take(),
            });
        } else {
            *name = None;
            *vendor_id = None;
            *device_id = None;
            *driver_info = None;
        }
    };

    for line in s.lines() {
        let trimmed = line.trim();
        if trimmed == "Devices:" {
            in_devices = true;
            continue;
        }
        if is_gpu_header(trimmed) {
            in_devices = true;
            if in_gpu {
                flush(
                    &mut devices,
                    &mut name,
                    &mut vendor_id,
                    &mut device_id,
                    &mut driver_info,
                );
            }
            in_gpu = true;
            continue;
        }
        if !in_devices || !in_gpu {
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "vendorID" => vendor_id = parse_hex_id(val),
                "deviceID" => device_id = parse_hex_id(val),
                "deviceName" if !val.is_empty() => name = Some(val.to_owned()),
                "driverInfo" if !val.is_empty() => driver_info = Some(val.to_owned()),
                _ => {}
            }
        }
    }

    if in_gpu {
        flush(
            &mut devices,
            &mut name,
            &mut vendor_id,
            &mut device_id,
            &mut driver_info,
        );
    }

    devices
}

/// Looks up a PCI device name in a `pci.ids` database, returning the bracketed marketing name
/// if present (e.g. `"Navi 23 [Radeon RX 6600/6600 XT/6600M]"` -> `"Radeon RX 6600/6600 XT/6600M"`).
pub fn lookup_pci_ids(ids: &str, vendor: u32, device: u32) -> Option<String> {
    let mut in_vendor = false;

    for line in ids.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with('\t') && !line.starts_with(' ') {
            if let Some(id_tok) = line.split_whitespace().next() {
                if let Some(v) = parse_hex_id(id_tok) {
                    in_vendor = v == vendor;
                    continue;
                }
            }
            in_vendor = false;
            continue;
        }
        if !in_vendor {
            continue;
        }
        // Device lines start with exactly one tab (`\tXXXX  Name`), subsystem lines start with `\t\t`.
        if let Some(after_tab) = line.strip_prefix('\t') {
            if after_tab.starts_with('\t') {
                continue;
            }
            let trimmed = after_tab.trim_start();
            let mut parts = trimmed.splitn(2, char::is_whitespace);
            let Some(dev_tok) = parts.next() else {
                continue;
            };
            if parse_hex_id(dev_tok) == Some(device) {
                let raw_name = parts.next().unwrap_or("").trim();
                if raw_name.is_empty() {
                    return None;
                }
                if let Some(open) = raw_name.find('[') {
                    if let Some(close_rel) = raw_name[open + 1..].find(']') {
                        let inner = raw_name[open + 1..open + 1 + close_rel].trim();
                        if !inner.is_empty() {
                            return Some(inner.to_owned());
                        }
                    }
                }
                return Some(raw_name.to_owned());
            }
        }
    }

    None
}

/// Resolves the display name for `card`: matching `VkDevice`, then `pci.ids`, then `vendor:device`.
pub fn gpu_name(card: &DrmCard, vk: &[VkDevice], pci_ids: Option<&str>) -> String {
    if let Some(dev) = vk
        .iter()
        .find(|d| d.vendor_id == card.vendor_id && d.device_id == card.device_id)
    {
        return dev.name.clone();
    }
    if let Some(ids) = pci_ids {
        if let Some(name) = lookup_pci_ids(ids, card.vendor_id, card.device_id) {
            return name;
        }
    }
    format!("{:04x}:{:04x}", card.vendor_id, card.device_id)
}

/// Normalizes PCI bus IDs across `nvidia-smi` (`"00000000:01:00.0"`) and Linux sysfs
/// (`"0000:01:00.0"`) so matching works regardless of domain zero-padding or letter case.
pub fn normalize_pci_bus_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let mut parts = trimmed.split(':');
    let domain = parts.next()?;
    let bus = parts.next()?;
    let dev_fn = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let domain_num = u32::from_str_radix(domain, 16).ok()?;
    let bus_num = u32::from_str_radix(bus, 16).ok()?;
    Some(format!("{domain_num:x}:{bus_num:02x}:{dev_fn}"))
}

/// Parses `nvidia-smi --query-gpu=pci.bus_id,memory.total --format=csv,noheader,nounits` lines
/// into `(normalized_pci_bus_id, vram_mb)` pairs.
pub fn parse_nvidia_smi_vram_csv(output: &str) -> Vec<(Option<String>, u64)> {
    output
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let (bus_raw, mem_raw) = trimmed.split_once(',')?;
            let mem_str = mem_raw.trim().split_whitespace().next()?;
            let vram_mb = mem_str.parse::<u64>().ok().filter(|&m| m > 0)?;
            Some((normalize_pci_bus_id(bus_raw), vram_mb))
        })
        .collect()
}

/// Populates missing `vram_mb` on NVIDIA (`0x10DE`) DRM cards using parsed `nvidia-smi` rows,
/// matching normalized PCI bus ID first and falling back by order for any unmatched NVIDIA card.
pub fn apply_nvidia_smi_vram(
    cards: &mut [DrmCard],
    pci_slots: &[Option<String>],
    smi_rows: &[(Option<String>, u64)],
) {
    if smi_rows.is_empty() {
        return;
    }
    let mut used = vec![false; smi_rows.len()];

    // Pass 1: exact normalized PCI bus ID match
    for (idx, card) in cards.iter_mut().enumerate() {
        if card.vendor_id != 0x10DE || card.vram_mb.is_some() {
            continue;
        }
        let Some(slot_norm) = pci_slots
            .get(idx)
            .and_then(|s| s.as_deref())
            .and_then(normalize_pci_bus_id)
        else {
            continue;
        };
        if let Some((row_idx, &(_, vram_mb))) = smi_rows
            .iter()
            .enumerate()
            .find(|(ri, (bus, _))| !used[*ri] && bus.as_deref() == Some(slot_norm.as_str()))
        {
            card.vram_mb = Some(vram_mb);
            used[row_idx] = true;
        }
    }

    // Pass 2: positional fallback for any remaining NVIDIA card with unknown VRAM
    for card in cards.iter_mut() {
        if card.vendor_id != 0x10DE || card.vram_mb.is_some() {
            continue;
        }
        if let Some((row_idx, &(_, vram_mb))) =
            smi_rows.iter().enumerate().find(|(ri, _)| !used[*ri])
        {
            card.vram_mb = Some(vram_mb);
            used[row_idx] = true;
        }
    }
}

fn gpu_vendor_rank(vendor_id: u32) -> u64 {
    match vendor_id {
        0x10DE | 0x1002 => 2, // Discrete NVIDIA / AMD
        0x8086 => 1,          // Intel
        _ => 0,               // Software / llvmpipe (0x10005) / unknown
    }
}

fn is_hardware_gpu(card: &DrmCard) -> bool {
    card.vendor_id != 0 && card.vendor_id != 0x10005
}

/// Picks the index of the primary GPU, mirroring Windows (`hardware.rs`):
/// hardware GPUs always beat software/llvmpipe devices (`0x10005`), then highest `vram_mb`,
/// then discrete NVIDIA (`0x10DE`) / AMD (`0x1002`) over Intel (`0x8086`) on VRAM ties.
pub fn pick_primary(cards: &[DrmCard]) -> usize {
    let mut best_idx = 0usize;
    let mut best_key: Option<(bool, u64, u64)> = None;
    for (i, card) in cards.iter().enumerate() {
        let key = (
            is_hardware_gpu(card),
            card.vram_mb.unwrap_or(0),
            gpu_vendor_rank(card.vendor_id),
        );
        if best_key.is_none_or(|best| key > best) {
            best_key = Some(key);
            best_idx = i;
        }
    }
    best_idx
}

#[cfg(target_os = "linux")]
fn run_vulkaninfo_summary_with_timeout(timeout: Duration) -> Vec<VkDevice> {
    let mut cmd = Command::new("vulkaninfo");
    crate::wine::strip_appimage_env(&mut cmd);
    let Ok(mut child) = cmd
        .arg("--summary")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };

    let stdout = child.stdout.take();
    let reader_handle = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = String::new();
        if let Some(mut out) = stdout {
            let _ = out.read_to_string(&mut buf);
        }
        buf
    });

    let deadline = Instant::now() + timeout;
    let mut exited = false;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) => {
                exited = true;
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => break,
        }
    }

    if !exited {
        let _ = child.kill();
        let _ = child.wait();
        return Vec::new();
    }

    let output = reader_handle.join().unwrap_or_default();
    parse_vulkaninfo_summary(&output)
}

#[cfg(target_os = "linux")]
fn run_nvidia_smi_vram_with_timeout(timeout: Duration) -> Vec<(Option<String>, u64)> {
    let mut cmd = Command::new("nvidia-smi");
    crate::wine::strip_appimage_env(&mut cmd);
    let Ok(mut child) = cmd
        .args([
            "--query-gpu=pci.bus_id,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };

    let stdout = child.stdout.take();
    let reader_handle = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = String::new();
        if let Some(mut out) = stdout {
            let _ = out.read_to_string(&mut buf);
        }
        buf
    });

    let deadline = Instant::now() + timeout;
    let mut exited = false;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) => {
                exited = true;
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => break,
        }
    }

    if !exited {
        let _ = child.kill();
        let _ = child.wait();
        return Vec::new();
    }

    let output = reader_handle.join().unwrap_or_default();
    parse_nvidia_smi_vram_csv(&output)
}

#[cfg(target_os = "linux")]
fn enumerate_drm_cards() -> Vec<DrmCard> {
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut card_dirs: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let rest = name.strip_prefix("card")?;
            if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            Some((name, e.path()))
        })
        .collect();
    card_dirs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut seen_pci = HashSet::new();
    let mut cards = Vec::new();
    let mut pci_slots: Vec<Option<String>> = Vec::new();
    for (_, card_path) in card_dirs {
        let device_dir = card_path.join("device");
        let canonical = std::fs::canonicalize(&device_dir).unwrap_or_else(|_| device_dir.clone());
        if !seen_pci.insert(canonical.clone()) {
            continue;
        }
        let Ok(vendor_raw) = std::fs::read_to_string(device_dir.join("vendor")) else {
            continue;
        };
        let Ok(device_raw) = std::fs::read_to_string(device_dir.join("device")) else {
            continue;
        };
        let (Some(vendor_id), Some(device_id)) =
            (parse_hex_id(&vendor_raw), parse_hex_id(&device_raw))
        else {
            continue;
        };
        let vram_mb = std::fs::read_to_string(device_dir.join("mem_info_vram_total"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|bytes| bytes / (1024 * 1024));
        let pci_slot = canonical
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_owned);
        cards.push(DrmCard {
            vendor_id,
            device_id,
            vram_mb,
        });
        pci_slots.push(pci_slot);
    }

    if cards
        .iter()
        .any(|c| c.vendor_id == 0x10DE && c.vram_mb.is_none())
    {
        let smi_rows = run_nvidia_smi_vram_with_timeout(Duration::from_secs(2));
        apply_nvidia_smi_vram(&mut cards, &pci_slots, &smi_rows);
    }

    cards
}

#[cfg(target_os = "linux")]
pub fn detect() -> HardwareInfo {
    let cards = enumerate_drm_cards();
    let vk_devices = run_vulkaninfo_summary_with_timeout(Duration::from_secs(3));
    let pci_ids = std::fs::read_to_string("/usr/share/hwdata/pci.ids")
        .or_else(|_| std::fs::read_to_string("/usr/share/misc/pci.ids"))
        .ok();

    let all_gpus: Vec<GpuAdapterInfo> = cards
        .iter()
        .map(|card| {
            let name = gpu_name(card, &vk_devices, pci_ids.as_deref());
            make_gpu_info(
                name,
                card.vendor_id,
                card.device_id,
                card.vram_mb.unwrap_or(0),
                0,
            )
        })
        .collect();

    let (gpu, gpu_driver) = if cards.is_empty() {
        (
            make_gpu_info("Unknown Linux GPU".to_owned(), 0, 0, 0, 0),
            None,
        )
    } else {
        let idx = pick_primary(&cards);
        let primary_card = &cards[idx];
        let driver = vk_devices
            .iter()
            .find(|d| {
                d.vendor_id == primary_card.vendor_id && d.device_id == primary_card.device_id
            })
            .and_then(|d| d.driver_info.clone());
        (all_gpus[idx].clone(), driver)
    };

    let system_ram_mb = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| parse_meminfo_total_mb(&s))
        .unwrap_or(0);

    let (cpu_name, parsed_cores) = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .map(|s| parse_cpuinfo(&s))
        .unwrap_or_else(|| ("Unknown CPU".to_owned(), 0));

    let cpu_logical_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or_else(|_| parsed_cores.max(1) as usize);

    let os_name = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|s| parse_os_release_pretty_name(&s))
        .unwrap_or_else(|| "Linux".to_owned());

    HardwareInfo {
        gpu,
        all_gpus,
        system_ram_mb,
        system_ram_gb_label: format_gb_label(system_ram_mb),
        os_name,
        os_build: 0,
        is_windows_10: false,
        cpu_logical_cores,
        cpu_name,
        gpu_driver,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{
        gpu_is_modern_8gb_class, gpu_supports_v2_hw_rt_default, GpuVendor, VramTier,
    };

    #[test]
    fn meminfo_total() {
        assert_eq!(
            parse_meminfo_total_mb("MemTotal:       32780564 kB\n"),
            Some(32012)
        );
    }

    #[test]
    fn cpuinfo_model_and_count() {
        let sample = "\
processor\t: 0
vendor_id\t: AuthenticAMD
model name\t: AMD Ryzen 9 3900X 12-Core Processor

processor\t: 1
vendor_id\t: AuthenticAMD
model name\t: AMD Ryzen 9 3900X 12-Core Processor
";
        assert_eq!(
            parse_cpuinfo(sample),
            ("AMD Ryzen 9 3900X 12-Core Processor".to_owned(), 2)
        );
    }

    #[test]
    fn os_release_pretty() {
        let sample = "NAME=\"CachyOS Linux\"\nPRETTY_NAME=\"CachyOS\"\nID=cachyos\n";
        assert_eq!(
            parse_os_release_pretty_name(sample),
            Some("CachyOS".to_owned())
        );
    }

    #[test]
    fn vulkaninfo_devices() {
        let sample = "\
Devices:
========
GPU0:
\tapiVersion         = 1.4.363
\tvendorID           = 0x1002
\tdeviceID           = 0x73ff
\tdeviceType         = PHYSICAL_DEVICE_TYPE_DISCRETE_GPU
\tdeviceName         = AMD Radeon RX 6600 (RADV NAVI23)
\tdriverInfo         = Mesa 25.3.1
GPU1:
\tapiVersion         = 1.4.363
\tvendorID           = 0x10005
\tdeviceID           = 0x0000
\tdeviceType         = PHYSICAL_DEVICE_TYPE_CPU
\tdeviceName         = llvmpipe (LLVM 19.1.7, 256 bits)
\tdriverInfo         = Mesa 25.3.1 (LLVM 19.1.7)
";
        let devs = parse_vulkaninfo_summary(sample);
        assert_eq!(devs.len(), 2);
        assert_eq!(devs[0].vendor_id, 0x1002);
        assert_eq!(devs[0].device_id, 0x73ff);
        assert_eq!(devs[0].name, "AMD Radeon RX 6600 (RADV NAVI23)");
        assert_eq!(devs[0].driver_info.as_deref(), Some("Mesa 25.3.1"));
    }

    #[test]
    fn pci_ids_bracket_name() {
        let ids = "\
1002  Advanced Micro Devices, Inc. [AMD/ATI]
\t73ff  Navi 23 [Radeon RX 6600/6600 XT/6600M]
\t\t1002 0e36  Navi 23
";
        assert_eq!(
            lookup_pci_ids(ids, 0x1002, 0x73ff),
            Some("Radeon RX 6600/6600 XT/6600M".to_owned())
        );
        assert_eq!(lookup_pci_ids(ids, 0x1002, 0x9999), None);
    }

    #[test]
    fn gpu_name_fallback_chain() {
        let card = DrmCard {
            vendor_id: 0x1002,
            device_id: 0x73ff,
            vram_mb: Some(8176),
        };
        let vk = vec![VkDevice {
            name: "AMD Radeon RX 6600 (RADV NAVI23)".to_owned(),
            vendor_id: 0x1002,
            device_id: 0x73ff,
            driver_info: Some("Mesa 25.3.1".to_owned()),
        }];
        let ids = "1002  AMD\n\t73ff  Navi 23 [Radeon RX 6600/6600 XT/6600M]\n";
        assert_eq!(
            gpu_name(&card, &vk, Some(ids)),
            "AMD Radeon RX 6600 (RADV NAVI23)"
        );
        assert_eq!(
            gpu_name(&card, &[], Some(ids)),
            "Radeon RX 6600/6600 XT/6600M"
        );
        assert_eq!(gpu_name(&card, &[], None), "1002:73ff");
    }

    #[test]
    fn primary_is_discrete_with_most_vram() {
        let cards = vec![
            DrmCard {
                vendor_id: 0x8086,
                device_id: 0x4680,
                vram_mb: None,
            },
            DrmCard {
                vendor_id: 0x1002,
                device_id: 0x73ff,
                vram_mb: Some(8176),
            },
        ];
        assert_eq!(pick_primary(&cards), 1);
    }

    #[test]
    fn rx6600_classified_rdna2_8gb() {
        let info = make_gpu_info(
            "AMD Radeon RX 6600 (RADV NAVI23)".to_owned(),
            0x1002,
            0x73ff,
            8176,
            0,
        );
        assert_eq!(info.vendor, GpuVendor::Amd);
        assert_eq!(info.vram_tier, VramTier::Low8Gb);
        assert!(info.supports_dxr11);
        assert!(info.supports_mesh_shaders);
        assert!(gpu_supports_v2_hw_rt_default(&info));
        assert!(!gpu_is_modern_8gb_class(&info));
    }

    #[test]
    fn hybrid_intel_xe_plus_rtx_3060_picks_nvidia_with_and_without_vram() {
        // Case 1: Both card0 (Intel Xe) and card1 (RTX 3060) report vram_mb = None
        // (NVIDIA driver doesn't expose sysfs mem_info_vram_total and nvidia-smi absent).
        let cards_no_vram = vec![
            DrmCard {
                vendor_id: 0x8086,
                device_id: 0x9a49,
                vram_mb: None,
            },
            DrmCard {
                vendor_id: 0x10DE,
                device_id: 0x2520,
                vram_mb: None,
            },
        ];
        assert_eq!(pick_primary(&cards_no_vram), 1);

        // Case 2: nvidia-smi supplies 6144 MB for PCI 00000000:01:00.0 -> matches sysfs 0000:01:00.0
        let mut cards = cards_no_vram.clone();
        let slots = vec![
            Some("0000:00:02.0".to_owned()),
            Some("0000:01:00.0".to_owned()),
        ];
        let smi = parse_nvidia_smi_vram_csv("00000000:01:00.0, 6144\n");
        apply_nvidia_smi_vram(&mut cards, &slots, &smi);
        assert_eq!(cards[0].vram_mb, None);
        assert_eq!(cards[1].vram_mb, Some(6144));
        assert_eq!(pick_primary(&cards), 1);

        // Case 3: software/llvmpipe (0x10005) never beats a real GPU even if it reports VRAM
        let cards_with_sw = vec![
            DrmCard {
                vendor_id: 0x10005,
                device_id: 0x0000,
                vram_mb: Some(8192),
            },
            DrmCard {
                vendor_id: 0x8086,
                device_id: 0x9a49,
                vram_mb: None,
            },
        ];
        assert_eq!(pick_primary(&cards_with_sw), 1);
    }
}
