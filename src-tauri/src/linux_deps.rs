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
}
