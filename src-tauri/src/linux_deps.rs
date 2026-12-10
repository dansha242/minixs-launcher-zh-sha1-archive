//! Two things the game needs under Wine and Proton that it cannot get there by itself:
//!
//! - AMD FSR, to put the 3D picture on screen; without it only the HUD shows. `MiniXS.exe get-fsr`
//!   fetches it with PowerShell, which Wine does not have.
//! - Microsoft's shader compiler beside the exe; Wine's own cannot compile some of the runtime's
//!   passes.
//!
//! The launcher downloads pinned copies of both and verifies them.

use std::path::Path;

use sha2::{Digest, Sha256};

const BASE_URL: &str = "https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/v2.4.0/Kits/FidelityFX/signedbin";

const FILES: [(&str, &str); 3] = [
    (
        "amd_fidelityfx_loader_dx12.dll",
        "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb",
    ),
    (
        "amd_fidelityfx_upscaler_dx12.dll",
        "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace",
    ),
    (
        "amd_fidelityfx_framegeneration_dx12.dll",
        "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6",
    ),
];

const COMPILER_NAME: &str = "d3dcompiler_47.dll";
/// Mozilla's redistributed copy, pinned to a commit.
const COMPILER_URL: &str = "https://raw.githubusercontent.com/mozilla/fxc2/807d26f4e4e9e9d0d0d6c1e05493b28eafb20e91/dll/d3dcompiler_47.dll";
const COMPILER_SHA256: &str = "4432bbd1a390874f3f0a503d45cc48d346abc3a8c0213c289f4b615bf0ee84f3";

const STREAMLINE_URL: &str = "https://github.com/NVIDIAGameWorks/Streamline/releases/download/v2.14.16/streamline-sdk-v2.14.16.zip";

const STREAMLINE_DLLS: [&str; 8] = [
    "sl.interposer.dll",
    "sl.common.dll",
    "sl.dlss.dll",
    "sl.dlss_g.dll",
    "sl.reflex.dll",
    "sl.pcl.dll",
    "nvngx_dlss.dll",
    "nvngx_dlssg.dll",
];

/// The folder that still needs the compiler: beside `build_exe`, if that is a Windows program
/// without one. A compiler already there is never replaced.
pub fn missing_compiler_dir(build_exe: &Path) -> Option<&Path> {
    let is_exe = build_exe
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    build_exe
        .parent()
        .filter(|dir| is_exe && !dir.join(COMPILER_NAME).is_file())
}

/// Whether MiniXS will find FSR by itself, looking where it looks.
pub fn is_installed(victory_home: &Path, build_dir: Option<&Path>) -> bool {
    let beside = build_dir.into_iter().flat_map(|d| {
        [
            d.join("fsr"),
            d.join("fidelityfx"),
            d.join("amd-sdk").join("FidelityFX").join("bin"),
        ]
    });
    beside
        .chain([victory_home.join("amd-fidelityfx")])
        .any(|d| FILES.iter().all(|(name, _)| d.join(name).is_file()))
}

/// Writes `bytes` to `dir/name` only if they match the pinned checksum.
fn write_verified(dir: &Path, name: &str, sha256: &str, bytes: &[u8]) -> Result<(), String> {
    let actual = format!("{:x}", Sha256::digest(bytes));
    if actual != sha256 {
        return Err(format!("{name} failed its checksum ({actual}); not installed."));
    }
    let part = dir.join(format!("{name}.part"));
    std::fs::write(&part, bytes)
        .and_then(|()| std::fs::rename(&part, dir.join(name)))
        .map_err(|e| format!("Could not write {name} to {}: {e}", dir.display()))
}

async fn download(url: &str, dir: &Path, name: &str, sha256: &str) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;
    let bytes = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| format!("Could not download {name}: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("Could not download {name}: {e}"))?;
    write_verified(dir, name, sha256, &bytes)
}

/// Downloads FSR into `<victory_home>/amd-fidelityfx`.
pub async fn install_fsr(victory_home: &Path, on_status: impl Fn(&str)) -> Result<(), String> {
    let dir = victory_home.join("amd-fidelityfx");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    for (name, sha256) in FILES {
        on_status(&format!("Downloading AMD FSR: {name}"));
        download(&format!("{BASE_URL}/{name}"), &dir, name, sha256).await?;
    }
    Ok(())
}

pub async fn install_compiler(dir: &Path, on_status: impl Fn(&str)) -> Result<(), String> {
    on_status("Downloading Microsoft's shader compiler");
    download(COMPILER_URL, dir, COMPILER_NAME, COMPILER_SHA256).await
}

/// Extracts NVIDIA Streamline `bin/x64/*.dll` runtime files from a Streamline SDK zip buffer
/// into `dest_dir` atomically, verifying PE (`MZ`) headers and requiring `sl.interposer.dll`.
pub fn extract_streamline_dlls_from_zip(
    zip_bytes: &[u8],
    dest_dir: &Path,
) -> Result<Vec<String>, String> {
    use std::io::Read;

    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Could not create {}: {e}", dest_dir.display()))?;

    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| format!("Downloaded Streamline SDK archive is invalid: {e}"))?;

    let mut extracted: Vec<String> = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Could not read Streamline archive entry: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let norm_name = entry.name().replace('\\', "/").to_ascii_lowercase();
        let matched_dll = STREAMLINE_DLLS.iter().copied().find(|dll| {
            norm_name == format!("bin/x64/{dll}") || norm_name.ends_with(&format!("/bin/x64/{dll}"))
        });
        let Some(dll_name) = matched_dll else {
            continue;
        };
        let mut buf = Vec::with_capacity(entry.size().min(64 * 1024 * 1024) as usize);
        entry
            .read_to_end(&mut buf)
            .map_err(|e| format!("Could not extract {dll_name}: {e}"))?;
        if buf.len() < 2 || &buf[..2] != b"MZ" {
            return Err(format!("{dll_name} in Streamline archive is not a valid PE DLL."));
        }
        let part = dest_dir.join(format!("{dll_name}.part"));
        std::fs::write(&part, &buf)
            .and_then(|()| std::fs::rename(&part, dest_dir.join(dll_name)))
            .map_err(|e| format!("Could not write {dll_name} to {}: {e}", dest_dir.display()))?;
        if !extracted.iter().any(|n| n == dll_name) {
            extracted.push(dll_name.to_owned());
        }
    }

    if !extracted.iter().any(|n| n == "sl.interposer.dll") {
        return Err(
            "sl.interposer.dll was not found inside bin/x64/ of the Streamline SDK archive."
                .to_owned(),
        );
    }

    Ok(extracted)
}

/// Native Linux downloader for NVIDIA Streamline v2.14.16 (avoids `MiniXS.exe get-dlss` invoking
/// Windows `powershell.exe` under Wine/Proton). Extracts DLLs into
/// `<victory_home>/nvidia-sdk/Streamline/bin/x64/`.
pub async fn install_dlss(
    victory_home: &Path,
    on_status: impl Fn(&str),
) -> Result<Vec<String>, String> {
    let dest_dir = victory_home
        .join("nvidia-sdk")
        .join("Streamline")
        .join("bin")
        .join("x64");
    on_status("Downloading NVIDIA Streamline v2.14.16 (~70 MB)...");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;
    let bytes = client
        .get(STREAMLINE_URL)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| format!("Could not download NVIDIA Streamline SDK: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("Could not download NVIDIA Streamline SDK: {e}"))?;
    on_status("Extracting NVIDIA Streamline DLLs into nvidia-sdk/Streamline/bin/x64...");
    extract_streamline_dlls_from_zip(&bytes, &dest_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_checksum_is_not_installed() {
        let dir = tempfile::tempdir().unwrap();
        assert!(write_verified(dir.path(), "a.dll", FILES[0].1, b"tampered").is_err());
        assert!(!dir.path().join("a.dll").exists());
    }

    #[test]
    fn installed_only_when_all_files_are_present() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("amd-fidelityfx");
        std::fs::create_dir_all(&dir).unwrap();
        for (name, _) in &FILES[..2] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        assert!(!is_installed(home.path(), None));
        std::fs::write(dir.join(FILES[2].0), "").unwrap();
        assert!(is_installed(home.path(), None));
    }

    #[test]
    fn compiler_is_only_wanted_beside_a_windows_program_without_one() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("MiniXS.exe");
        assert_eq!(missing_compiler_dir(&exe), Some(dir.path()));
        assert_eq!(missing_compiler_dir(&dir.path().join("mock.sh")), None);
        std::fs::write(dir.path().join(COMPILER_NAME), "").unwrap();
        assert_eq!(missing_compiler_dir(&exe), None);
    }

    /// Downloads from AMD's and Mozilla's repositories, so it only runs on request.
    #[tokio::test]
    #[ignore]
    async fn live_download_matches_pinned_checksums() {
        let home = tempfile::tempdir().unwrap();
        install_fsr(home.path(), |_| {}).await.unwrap();
        assert!(is_installed(home.path(), None));
        install_compiler(home.path(), |_| {}).await.unwrap();
        assert_eq!(missing_compiler_dir(&home.path().join("MiniXS.exe")), None);
    }

    #[test]
    fn extracts_streamline_x64_dlls_from_zip_and_rejects_missing_interposer() {
        use std::io::Write;

        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            for dll in ["sl.interposer.dll", "sl.common.dll", "sl.dlss.dll", "nvngx_dlss.dll"] {
                zw.start_file(format!("streamline-sdk-v2.14.16/bin/x64/{dll}"), opts)
                    .unwrap();
                zw.write_all(b"MZ-fake-pe-dll-payload").unwrap();
            }
            zw.start_file("streamline-sdk-v2.14.16/bin/x64/unrelated.txt", opts)
                .unwrap();
            zw.write_all(b"ignore me").unwrap();
            zw.finish().unwrap();
        }

        let dest = tempfile::tempdir().unwrap();
        let extracted = extract_streamline_dlls_from_zip(buf.get_ref(), dest.path()).unwrap();
        assert_eq!(extracted.len(), 4);
        assert!(dest.path().join("sl.interposer.dll").is_file());
        assert!(dest.path().join("nvngx_dlss.dll").is_file());
        assert!(!dest.path().join("unrelated.txt").exists());

        // Zip missing sl.interposer.dll must error cleanly
        let mut bad_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut bad_buf);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("bin/x64/sl.dlss.dll", opts).unwrap();
            zw.write_all(b"MZ-only-dlss").unwrap();
            zw.finish().unwrap();
        }
        let bad_dest = tempfile::tempdir().unwrap();
        let err = extract_streamline_dlls_from_zip(bad_buf.get_ref(), bad_dest.path()).unwrap_err();
        assert!(err.contains("sl.interposer.dll"), "unexpected err: {err}");
    }
}
