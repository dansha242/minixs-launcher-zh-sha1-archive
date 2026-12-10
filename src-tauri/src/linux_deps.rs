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

const MFG_URL: &str =
    "https://github.com/dashdogy/MFG-Unlocker/releases/download/v1.7.2/MFGUnlocker-v1.7.2.zip";
pub const MFG_ZIP_SHA256: &str =
    "e002d624e3e7ba5cedab7211043c096fe8f555c30ff43500235a0686c7893f22";
pub const MFG_DLL_SHA256: &str =
    "a9b1c01727fa72763bef8f604e44ec165ce1c98272de00719572b766a11cf28f";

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

fn is_mfg_doc_file(file_name: &str) -> bool {
    let upper = file_name.to_ascii_uppercase();
    upper == "LICENSE"
        || upper.starts_with("LICENSE.")
        || upper == "NOTICE"
        || upper.starts_with("NOTICE.")
        || upper == "README"
        || upper.starts_with("README.")
}

fn write_atomic(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<(), String> {
    let part = dir.join(format!("{file_name}.part"));
    std::fs::write(&part, bytes)
        .and_then(|()| std::fs::rename(&part, dir.join(file_name)))
        .map_err(|e| format!("Could not write {file_name} to {}: {e}", dir.display()))
}

/// Extracts `MFGUnlocker.dll` (verifying PE header and optional zip/DLL SHA-256 checksums) plus
/// any bundled `LICENSE`/`NOTICE`/`README` files into `dest_dir` atomically via `.part` + rename.
pub fn extract_mfg_from_zip_with_hashes(
    zip_bytes: &[u8],
    dest_dir: &Path,
    expected_zip_sha256: Option<&str>,
    expected_dll_sha256: Option<&str>,
) -> Result<Vec<String>, String> {
    use std::io::Read;

    if let Some(expected_zip) = expected_zip_sha256 {
        let actual_zip = format!("{:x}", Sha256::digest(zip_bytes));
        if !actual_zip.eq_ignore_ascii_case(expected_zip) {
            return Err(format!(
                "MFGUnlocker-v1.7.2.zip failed its SHA-256 checksum ({actual_zip}); not installed."
            ));
        }
    }

    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| format!("Downloaded MFG Unlocker archive is invalid: {e}"))?;

    let mut dll_bytes: Option<Vec<u8>> = None;
    let mut doc_entries: Vec<(String, Vec<u8>)> = Vec::new();

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Could not read MFG Unlocker archive entry: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let norm_name = entry.name().replace('\\', "/");
        if norm_name.split('/').any(|seg| seg == "..") {
            continue;
        }
        let Some(base_name) = norm_name.rsplit('/').next().filter(|s| !s.is_empty()) else {
            continue;
        };

        if base_name.eq_ignore_ascii_case("MFGUnlocker.dll") {
            let mut buf = Vec::with_capacity(entry.size().min(32 * 1024 * 1024) as usize);
            entry
                .read_to_end(&mut buf)
                .map_err(|e| format!("Could not extract MFGUnlocker.dll: {e}"))?;
            if buf.len() < 2 || &buf[..2] != b"MZ" {
                return Err("MFGUnlocker.dll in archive is not a valid PE DLL.".to_owned());
            }
            if let Some(expected_dll) = expected_dll_sha256 {
                let actual_dll = format!("{:x}", Sha256::digest(&buf));
                if !actual_dll.eq_ignore_ascii_case(expected_dll) {
                    return Err(format!(
                        "MFGUnlocker.dll failed its SHA-256 checksum ({actual_dll}); not installed."
                    ));
                }
            }
            dll_bytes = Some(buf);
        } else if is_mfg_doc_file(base_name) && entry.size() <= 2 * 1024 * 1024 {
            let mut buf = Vec::with_capacity(entry.size() as usize);
            if entry.read_to_end(&mut buf).is_ok() {
                if !doc_entries
                    .iter()
                    .any(|(existing, _)| existing.eq_ignore_ascii_case(base_name))
                {
                    doc_entries.push((base_name.to_owned(), buf));
                }
            }
        }
    }

    let Some(dll_buf) = dll_bytes else {
        return Err("MFGUnlocker.dll was not found inside the MFG Unlocker archive.".to_owned());
    };

    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Could not create {}: {e}", dest_dir.display()))?;

    let mut extracted = Vec::new();
    write_atomic(dest_dir, "MFGUnlocker.dll", &dll_buf)?;
    extracted.push("MFGUnlocker.dll".to_owned());
    for (doc_name, doc_buf) in doc_entries {
        write_atomic(dest_dir, &doc_name, &doc_buf)?;
        extracted.push(doc_name);
    }

    Ok(extracted)
}

/// Verifies pinned SHA-256 hashes for both `MFGUnlocker-v1.7.2.zip` and `MFGUnlocker.dll` and
/// extracts `MFGUnlocker.dll` + license/readme docs into `dest_dir`.
pub fn extract_mfg_from_zip(zip_bytes: &[u8], dest_dir: &Path) -> Result<Vec<String>, String> {
    extract_mfg_from_zip_with_hashes(
        zip_bytes,
        dest_dir,
        Some(MFG_ZIP_SHA256),
        Some(MFG_DLL_SHA256),
    )
}

/// Native Linux downloader for MFG Unlocker v1.7.2 (avoids `MiniXS.exe get-mfg` invoking Windows
/// `powershell.exe` under Wine/Proton). Verifies both archive and DLL SHA-256 checksums and writes
/// `<victory_home>/mfg-unlocker/MFGUnlocker.dll` atomically.
pub async fn install_mfg(
    victory_home: &Path,
    on_status: impl Fn(&str),
) -> Result<Vec<String>, String> {
    let dest_dir = victory_home.join("mfg-unlocker");
    on_status("Downloading MFG Unlocker v1.7.2...");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;
    let bytes = client
        .get(MFG_URL)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| format!("Could not download MFG Unlocker v1.7.2: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("Could not download MFG Unlocker v1.7.2: {e}"))?;
    on_status("Verifying SHA-256 and extracting MFGUnlocker.dll...");
    extract_mfg_from_zip(&bytes, &dest_dir)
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

    #[test]
    fn extracts_mfg_dll_and_docs_with_sha256_verification_and_rejects_mismatches() {
        use std::io::Write;

        // Verify pinned SHA-256 constants match expected v1.7.2 hashes
        assert_eq!(
            MFG_ZIP_SHA256,
            "e002d624e3e7ba5cedab7211043c096fe8f555c30ff43500235a0686c7893f22"
        );
        assert_eq!(
            MFG_DLL_SHA256,
            "a9b1c01727fa72763bef8f604e44ec165ce1c98272de00719572b766a11cf28f"
        );

        let fake_dll = b"MZ-synthetic-mfg-unlocker-pe-bytes";
        let expected_dll_sha = format!("{:x}", Sha256::digest(fake_dll));

        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("MFGUnlocker-v1.7.2/MFGUnlocker.dll", opts)
                .unwrap();
            zw.write_all(fake_dll).unwrap();
            zw.start_file("MFGUnlocker-v1.7.2/LICENSE", opts).unwrap();
            zw.write_all(b"MIT License").unwrap();
            zw.start_file("MFGUnlocker-v1.7.2/README.md", opts).unwrap();
            zw.write_all(b"# MFG Unlocker").unwrap();
            zw.start_file("MFGUnlocker-v1.7.2/NOTICE.txt", opts)
                .unwrap();
            zw.write_all(b"Third-party notices").unwrap();
            zw.start_file("MFGUnlocker-v1.7.2/extra.pdb", opts)
                .unwrap();
            zw.write_all(b"ignore me").unwrap();
            zw.finish().unwrap();
        }
        let zip_bytes = buf.into_inner();
        let expected_zip_sha = format!("{:x}", Sha256::digest(&zip_bytes));

        // 1. Valid zip + DLL SHA-256 extracts MFGUnlocker.dll + docs atomically
        let dest = tempfile::tempdir().unwrap();
        let extracted = extract_mfg_from_zip_with_hashes(
            &zip_bytes,
            dest.path(),
            Some(&expected_zip_sha),
            Some(&expected_dll_sha),
        )
        .unwrap();
        assert_eq!(extracted.len(), 4);
        assert!(dest.path().join("MFGUnlocker.dll").is_file());
        assert_eq!(std::fs::read(dest.path().join("MFGUnlocker.dll")).unwrap(), fake_dll);
        assert!(dest.path().join("LICENSE").is_file());
        assert!(dest.path().join("README.md").is_file());
        assert!(dest.path().join("NOTICE.txt").is_file());
        assert!(!dest.path().join("extra.pdb").exists());
        assert!(!dest.path().join("MFGUnlocker.dll.part").exists());

        // 2. Wrong zip SHA-256 rejects without writing any file
        let bad_zip_dest = tempfile::tempdir().unwrap();
        let err_zip = extract_mfg_from_zip_with_hashes(
            &zip_bytes,
            bad_zip_dest.path(),
            Some("0000000000000000000000000000000000000000000000000000000000000000"),
            Some(&expected_dll_sha),
        )
        .unwrap_err();
        assert!(err_zip.contains("SHA-256 checksum"), "unexpected err: {err_zip}");
        assert!(!bad_zip_dest.path().join("MFGUnlocker.dll").exists());

        // 3. Matching zip SHA-256 but wrong DLL SHA-256 rejects without writing MFGUnlocker.dll
        let bad_dll_dest = tempfile::tempdir().unwrap();
        let err_dll = extract_mfg_from_zip_with_hashes(
            &zip_bytes,
            bad_dll_dest.path(),
            Some(&expected_zip_sha),
            Some("ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"),
        )
        .unwrap_err();
        assert!(
            err_dll.contains("MFGUnlocker.dll") && err_dll.contains("SHA-256 checksum"),
            "unexpected err: {err_dll}"
        );
        assert!(!bad_dll_dest.path().join("MFGUnlocker.dll").exists());

        // 4. Archive missing MFGUnlocker.dll fails cleanly
        let mut empty_zip = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut empty_zip);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("README.md", opts).unwrap();
            zw.write_all(b"only docs").unwrap();
            zw.finish().unwrap();
        }
        let missing_dest = tempfile::tempdir().unwrap();
        let err_missing = extract_mfg_from_zip_with_hashes(
            empty_zip.get_ref(),
            missing_dest.path(),
            None,
            None,
        )
        .unwrap_err();
        assert!(err_missing.contains("MFGUnlocker.dll"), "unexpected err: {err_missing}");
    }
}
