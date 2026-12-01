use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::config::{file_sha256, launcher_data_dir, InstalledBuild};
use crate::runner::{ProcessLogLine, ProcessPhase, ProcessStatusPayload, SharedRunner};

pub const GITHUB_REPO_URL: &str = "https://github.com/Androtim/MiniVI.git";
pub const GITHUB_COMMITS_API: &str =
    "https://api.github.com/repos/Androtim/MiniVI/commits?per_page=10";
const USER_AGENT: &str = "MiniVI-Launcher/0.1.0";

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceCommitInfo {
    pub sha: String,
    pub short_sha: String,
    pub message: String,
    pub author: String,
    pub date: String,
    pub html_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildToolchainStatus {
    pub git_available: bool,
    pub git_version: Option<String>,
    pub cargo_available: bool,
    pub cargo_version: Option<String>,
    pub linker_kind: String, // "msvc" | "mingw" | "missing"
    pub linker_detail: String,
    pub ready_to_build: bool,
    pub source_cloned: bool,
    pub local_head_sha: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceBuildProgress {
    pub stage: String, // "checking" | "syncing" | "compiling" | "packaging" | "complete" | "error"
    pub percent: f64,
    pub message: String,
}

#[derive(Debug, Deserialize)]
struct GhCommit {
    sha: String,
    html_url: String,
    commit: GhCommitDetail,
}

#[derive(Debug, Deserialize)]
struct GhCommitDetail {
    message: String,
    author: GhCommitAuthor,
}

#[derive(Debug, Deserialize)]
struct GhCommitAuthor {
    name: String,
    date: String,
}

pub fn managed_source_dir() -> PathBuf {
    launcher_data_dir().join("source").join("MiniVI")
}

/// Queries the latest source commits on `Androtim/MiniVI` (source-only; no binary downloads).
pub async fn fetch_recent_commits() -> Result<Vec<SourceCommitInfo>> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(20))
        .build()?;

    let resp = client
        .get(GITHUB_COMMITS_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context("contacting GitHub Commits API")?;

    if !resp.status().is_success() {
        anyhow::bail!("GitHub Commits API returned HTTP {}", resp.status());
    }

    let commits: Vec<GhCommit> = resp.json().await.context("parsing GitHub commits JSON")?;
    Ok(commits
        .into_iter()
        .map(|c| {
            let short_sha = c.sha.chars().take(7).collect::<String>();
            let first_line = c.commit.message.lines().next().unwrap_or("").trim().to_owned();
            SourceCommitInfo {
                sha: c.sha,
                short_sha,
                message: first_line,
                author: c.commit.author.name,
                date: c.commit.author.date,
                html_url: c.html_url,
            }
        })
        .collect())
}

fn quick_version_probe(program: &str, args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().next().map(|l| l.trim().to_owned())
}

/// Locates Visual Studio `vcvars64.bat` if MSVC Build Tools are installed.
pub fn find_vcvars64() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let vswhere = PathBuf::from(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe");
    if vswhere.is_file() {
        let mut cmd = std::process::Command::new(&vswhere);
        cmd.args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                let root = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                if !root.is_empty() {
                    let bat = PathBuf::from(root)
                        .join("VC")
                        .join("Auxiliary")
                        .join("Build")
                        .join("vcvars64.bat");
                    if bat.is_file() {
                        return Some(bat);
                    }
                }
            }
        }
    }

    for year in ["2022", "2019"] {
        for edition in ["BuildTools", "Community", "Professional", "Enterprise"] {
            for base in [
                r"C:\Program Files\Microsoft Visual Studio",
                r"C:\Program Files (x86)\Microsoft Visual Studio",
            ] {
                let bat = PathBuf::from(base)
                    .join(year)
                    .join(edition)
                    .join("VC")
                    .join("Auxiliary")
                    .join("Build")
                    .join("vcvars64.bat");
                if bat.is_file() {
                    return Some(bat);
                }
            }
        }
    }
    None
}

/// Checks if MSYS2 MinGW64 (`gcc.exe`) + a GNU Rust toolchain is available as an alternate linker.
pub fn find_mingw_bin() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from(r"C:\msys64\mingw64\bin"),
        PathBuf::from(r"C:\msys64\ucrt64\bin"),
        PathBuf::from(r"C:\mingw64\bin"),
    ];
    candidates.into_iter().find(|d| d.join("gcc.exe").is_file())
}

fn find_gnu_rust_toolchain() -> Option<String> {
    let mut cmd = std::process::Command::new("rustup");
    cmd.args(["toolchain", "list"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .map(|l| l.split_whitespace().next().unwrap_or_default())
        .find(|tc| tc.contains("windows-gnu"))
        .map(str::to_owned)
}

pub fn check_build_toolchain() -> BuildToolchainStatus {
    let git_version = quick_version_probe("git", &["--version"]);
    let cargo_version = quick_version_probe("cargo", &["--version"]);

    let (linker_kind, linker_detail) = if let Some(vcvars) = find_vcvars64() {
        (
            "msvc".to_owned(),
            format!("Visual Studio MSVC Build Tools ({})", vcvars.display()),
        )
    } else if quick_version_probe("link.exe", &["/?"]).is_some() {
        ("msvc".to_owned(), "MSVC link.exe found on PATH".to_owned())
    } else if let (Some(mingw), Some(tc)) = (find_mingw_bin(), find_gnu_rust_toolchain()) {
        (
            "mingw".to_owned(),
            format!("MSYS2 MinGW ({}) with Rust toolchain {}", mingw.display(), tc),
        )
    } else {
        (
            "missing".to_owned(),
            "No C/C++ linker found. Install Visual Studio Build Tools (Desktop development with C++).".to_owned(),
        )
    };

    let src_dir = managed_source_dir();
    let source_cloned = src_dir.join(".git").exists();
    let local_head_sha = if source_cloned {
        let mut cmd = std::process::Command::new("git");
        cmd.args(["-C"])
            .arg(&src_dir)
            .args(["rev-parse", "--short", "HEAD"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd.output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let ready_to_build =
        git_version.is_some() && cargo_version.is_some() && linker_kind != "missing";

    BuildToolchainStatus {
        git_available: git_version.is_some(),
        git_version,
        cargo_available: cargo_version.is_some(),
        cargo_version,
        linker_kind,
        linker_detail,
        ready_to_build,
        source_cloned,
        local_head_sha,
    }
}

async fn run_logged_step(
    app: &AppHandle,
    runner: &SharedRunner,
    mut cmd: Command,
    step_name: &str,
) -> Result<()> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .with_context(|| format!("starting {step_name}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let r1 = runner.clone();
    let a1 = app.clone();
    let t1 = tokio::spawn(async move {
        if let Some(s) = stdout {
            let mut reader = BufReader::new(s).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let entry = ProcessLogLine {
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    stream: "stdout".to_owned(),
                    text: line,
                };
                r1.lock().await.session_logs.push(entry.clone());
                let _ = a1.emit("process-log", &entry);
            }
        }
    });

    let r2 = runner.clone();
    let a2 = app.clone();
    let t2 = tokio::spawn(async move {
        if let Some(s) = stderr {
            let mut reader = BufReader::new(s).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let entry = ProcessLogLine {
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    stream: "stderr".to_owned(),
                    text: line,
                };
                r2.lock().await.session_logs.push(entry.clone());
                let _ = a2.emit("process-log", &entry);
            }
        }
    });

    let status = child.wait().await?;
    let _ = t1.await;
    let _ = t2.await;

    anyhow::ensure!(
        status.success(),
        "{step_name} failed with exit code {:?}",
        status.code()
    );
    Ok(())
}

/// Clones or pulls `Androtim/MiniVI` into the launcher's isolated `%LOCALAPPDATA%\minivi-launcher\source\MiniVI`
/// folder and compiles `victory.exe` locally on the user's PC (no prebuilt binaries are ever downloaded).
pub async fn sync_and_build_from_source(
    app: &AppHandle,
    runner: &SharedRunner,
    profile: &str,
) -> Result<InstalledBuild> {
    let emit_progress = |stage: &str, percent: f64, message: String| {
        let _ = app.emit(
            "source-build-progress",
            SourceBuildProgress {
                stage: stage.to_owned(),
                percent,
                message,
            },
        );
    };

    emit_progress(
        "checking",
        5.0,
        "Checking local Git, Rust, and C++ linker toolchain...".to_owned(),
    );
    let tc = check_build_toolchain();
    if !tc.ready_to_build {
        anyhow::bail!(
            "Local build prerequisites missing: git={}, cargo={}, linker={}. {}",
            tc.git_available,
            tc.cargo_available,
            tc.linker_kind,
            tc.linker_detail
        );
    }

    {
        let mut guard = runner.lock().await;
        if guard.active_pid.is_some() {
            anyhow::bail!("Stop the running MiniVI task before building from source.");
        }
        guard.status = ProcessStatusPayload {
            phase: ProcessPhase::HelperRunning,
            task_label: "Building MiniVI from source".to_owned(),
            exit_code: None,
            message: "Syncing source and compiling victory.exe locally...".to_owned(),
        };
        let _ = app.emit("process-status", &guard.status);
    }

    let result = async {
        let src_dir = managed_source_dir();
        if let Some(parent) = src_dir.parent() {
            std::fs::create_dir_all(parent)?;
        }

        if src_dir.join(".git").exists() {
            emit_progress(
                "syncing",
                20.0,
                "Pulling latest commits from Androtim/MiniVI...".to_owned(),
            );
            let mut pull = Command::new("git");
            pull.args(["-C"]).arg(&src_dir).args(["pull", "--ff-only"]);
            run_logged_step(app, runner, pull, "git pull").await?;
        } else {
            emit_progress(
                "syncing",
                15.0,
                "Cloning Androtim/MiniVI source repository...".to_owned(),
            );
            let mut clone = Command::new("git");
            clone
                .args(["clone", "--depth", "1", GITHUB_REPO_URL])
                .arg(&src_dir);
            run_logged_step(app, runner, clone, "git clone").await?;
        }

        // Read short commit SHA
        let mut rev = std::process::Command::new("git");
        rev.args(["-C"])
            .arg(&src_dir)
            .args(["rev-parse", "--short", "HEAD"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            rev.creation_flags(CREATE_NO_WINDOW);
        }
        let commit_sha = rev
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "source".to_owned());

        let cargo_profile = if profile == "diag" { "diag" } else { "release" };
        emit_progress(
            "compiling",
            45.0,
            format!("Compiling MiniVI ({cargo_profile}) for commit {commit_sha} on this PC..."),
        );

        let build_cmd = if let Some(vcvars) = find_vcvars64() {
            let mut c = Command::new("cmd.exe");
            let script = format!(
                "call \"{}\" >nul && cargo build --locked --profile {} -p victory",
                vcvars.display(),
                cargo_profile
            );
            c.args(["/C", &script]).current_dir(&src_dir);
            c
        } else if tc.linker_kind == "mingw" {
            let mut c = Command::new("cargo");
            if let Some(gnu_tc) = find_gnu_rust_toolchain() {
                c.arg(format!("+{gnu_tc}"));
            }
            c.args(["build", "--locked", "--profile", cargo_profile, "-p", "victory"])
                .current_dir(&src_dir);
            if let Some(mingw) = find_mingw_bin() {
                let current_path = std::env::var("PATH").unwrap_or_default();
                c.env("PATH", format!("{};{current_path}", mingw.display()));
            }
            c
        } else {
            let mut c = Command::new("cargo");
            c.args(["build", "--locked", "--profile", cargo_profile, "-p", "victory"])
                .current_dir(&src_dir);
            c
        };

        run_logged_step(app, runner, build_cmd, "cargo build").await?;

        emit_progress(
            "packaging",
            90.0,
            "Registering newly built victory.exe...".to_owned(),
        );

        let built_exe = src_dir
            .join("target")
            .join(cargo_profile)
            .join("victory.exe");
        anyhow::ensure!(
            built_exe.is_file(),
            "Build finished, but {} was not found",
            built_exe.display()
        );

        let dest_dir = launcher_data_dir()
            .join("builds")
            .join(format!("src-{commit_sha}-{cargo_profile}"));
        std::fs::create_dir_all(&dest_dir)?;
        let dest_exe = dest_dir.join("victory.exe");
        std::fs::copy(&built_exe, &dest_exe)
            .with_context(|| format!("copying built executable to {}", dest_exe.display()))?;

        let sha256 = file_sha256(&dest_exe)?;
        emit_progress(
            "complete",
            100.0,
            format!("Built commit {commit_sha} ({cargo_profile}) cleanly on this PC."),
        );

        Ok(InstalledBuild {
            id: format!("src-{commit_sha}-{cargo_profile}"),
            name: format!("Built from source ({commit_sha} · {cargo_profile})"),
            version: format!("git-{commit_sha}"),
            exe_path: dest_exe.to_string_lossy().into_owned(),
            source: "source".to_owned(),
            sha256,
            installed_at: chrono::Utc::now().to_rfc3339(),
        })
    }
    .await;

    {
        let mut guard = runner.lock().await;
        guard.status = match &result {
            Ok(b) => ProcessStatusPayload {
                phase: ProcessPhase::ExitedOk,
                task_label: "Build complete".to_owned(),
                exit_code: Some(0),
                message: format!("Ready: {}", b.name),
            },
            Err(e) => {
                emit_progress("error", 0.0, format!("Build failed: {e:#}"));
                ProcessStatusPayload {
                    phase: ProcessPhase::ExitedWithError,
                    task_label: "Source build failed".to_owned(),
                    exit_code: Some(1),
                    message: format!("{e:#}"),
                }
            }
        };
        let _ = app.emit("process-status", &guard.status);
    }

    result
}

pub fn register_local_build(exe_path: &Path, label: Option<String>) -> Result<InstalledBuild> {
    anyhow::ensure!(
        exe_path.is_file(),
        "Selected file does not exist: {}",
        exe_path.display()
    );
    let sha = file_sha256(exe_path)?;
    let short_sha = &sha[..12.min(sha.len())];
    let file_name = exe_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "victory.exe".to_owned());
    let name = label
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("Local ({file_name})"));

    Ok(InstalledBuild {
        id: format!("local-{short_sha}"),
        name,
        version: format!("local-{short_sha}"),
        exe_path: exe_path.to_string_lossy().into_owned(),
        source: "local".to_owned(),
        sha256: sha,
        installed_at: chrono::Utc::now().to_rfc3339(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_local_build_with_sha256() {
        let dir = tempfile::tempdir().unwrap();
        let fake_exe = dir.path().join("victory.exe");
        std::fs::write(&fake_exe, b"MZ-test-binary").unwrap();
        let build = register_local_build(&fake_exe, Some("My Local Build".to_owned())).unwrap();
        assert_eq!(build.source, "local");
        assert_eq!(build.name, "My Local Build");
        assert_eq!(build.sha256.len(), 64);
    }

    #[test]
    fn toolchain_probe_completes_without_panicking() {
        let status = check_build_toolchain();
        assert!(matches!(
            status.linker_kind.as_str(),
            "msvc" | "mingw" | "missing"
        ));
    }
}
