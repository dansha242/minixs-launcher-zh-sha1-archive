//! AMD FSR for Wine and Proton. The game needs it to put its 3D picture on screen; without it only
//! the HUD shows. `MiniXS.exe get-fsr` fetches it with PowerShell, which Wine does not have, so the
//! launcher downloads the same pinned files itself.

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

/// Downloads FSR into `<victory_home>/amd-fidelityfx`.
pub async fn install(victory_home: &Path, on_status: impl Fn(&str)) -> Result<(), String> {
    let dir = victory_home.join("amd-fidelityfx");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;
    for (name, sha256) in FILES {
        on_status(&format!("Downloading AMD FSR: {name}"));
        let bytes = client
            .get(format!("{BASE_URL}/{name}"))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| format!("Could not download {name}: {e}"))?
            .bytes()
            .await
            .map_err(|e| format!("Could not download {name}: {e}"))?;
        write_verified(&dir, name, sha256, &bytes)?;
    }
    Ok(())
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

    /// Downloads from AMD's repository, so it only runs on request.
    #[tokio::test]
    #[ignore]
    async fn live_download_matches_pinned_checksums() {
        let home = tempfile::tempdir().unwrap();
        install(home.path(), |_| {}).await.unwrap();
        assert!(is_installed(home.path(), None));
    }
}
