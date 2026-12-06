use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Official MIT-licensed Intel PresentMon standalone console binary (980 KB).
pub const OFFICIAL_PRESENTMON_DOWNLOAD_URL: &str =
    "https://github.com/GameTechDev/PresentMon/releases/download/v2.6.0/PresentMon-2.6.0-x64.exe";

const PRESENTMON_CONSOLE_BIN: &str = "PresentMonConsoleApplication.exe";

const PRESENTMON_BIN_NAMES: &[&str] = &[
    PRESENTMON_CONSOLE_BIN,
    "PresentMon.exe",
];

/// Reads the Windows PE Optional Header `Subsystem` field (`2` = GUI, `3` = CUI/Console)
/// from the first 4 KiB of an executable. Returns `None` if the file isn't a full PE image.
pub fn read_pe_subsystem(path: &Path) -> Option<u16> {
    use std::io::Read;

    let mut file = std::fs::File::open(path).ok()?;
    let mut buf = [0u8; 4096];
    let n = file.read(&mut buf).ok()?;
    if n < 0x40 || &buf[0..2] != b"MZ" {
        return None;
    }
    let pe_off = u32::from_le_bytes(buf[0x3C..0x40].try_into().ok()?) as usize;
    if pe_off.checked_add(24 + 70)? > n {
        return None;
    }
    if &buf[pe_off..pe_off + 4] != b"PE\0\0" {
        return None;
    }
    let opt_off = pe_off + 24;
    let magic = u16::from_le_bytes(buf[opt_off..opt_off + 2].try_into().ok()?);
    if magic != 0x10B && magic != 0x20B {
        return None;
    }
    // `Subsystem` is at offset 68 (0x44) inside both PE32 and PE32+ Optional Headers.
    let sub_off = opt_off + 68;
    Some(u16::from_le_bytes(buf[sub_off..sub_off + 2].try_into().ok()?))
}

/// Validates that `path` is a real PresentMon console CLI executable — NEVER the Intel
/// PresentMon 2.x Desktop GUI app (`PresentMonApplication\PresentMon.exe`), which rejects
/// console flags (`--no_console_stats`, `--stop_existing_session`, `--terminate_on_proc_exit`,
/// `--terminate_existing`) with a Windows Command Line Parse Error MessageBox.
pub fn is_valid_presentmon_console_binary(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if file_name == "presentmon.exe" {
        if let Some(parent) = path.parent() {
            let parent_name = parent
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            // Intel PresentMon 2.x GUI app lives at `...\PresentMonApplication\PresentMon.exe`.
            if parent_name == "presentmonapplication" {
                return false;
            }
            // Reject any `PresentMon.exe` sitting beside CEF/Electron/GUI runtime DLLs.
            for gui_marker in [
                "libcef.dll",
                "chrome_elf.dll",
                "PresentMonUI.dll",
                "WebView2Loader.dll",
                "CEF",
            ] {
                if parent.join(gui_marker).exists() {
                    return false;
                }
            }
        }
    }

    // Reject Windows GUI subsystem (`IMAGE_SUBSYSTEM_WINDOWS_GUI = 2`) binaries outright.
    if let Some(subsystem) = read_pe_subsystem(path) {
        if subsystem == 2 {
            return false;
        }
    }

    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresentMonStatus {
    pub binary_path: Option<String>,
    pub binary_source: String, // "system" | "bundled" | "cached" | "missing"
    pub etw_ready: bool,
    pub is_elevated: bool,
    pub in_perf_log_users: bool,
    pub service_running: bool,
    pub status_note: String,
}

#[derive(Debug, Clone)]
pub struct ActivePresentMonSession {
    pub run_id: String,
    pub csv_path: PathBuf,
    pub binary_path: PathBuf,
    pub pid: Option<u32>,
    pub elevated_uac: bool,
    pub started_at_unix: u64,
}

#[derive(Debug, Clone)]
pub enum PresentMonStartOutcome {
    Started(ActivePresentMonSession),
    Skipped(String),
}

pub fn cached_presentmon_path(victory_home: &Path) -> PathBuf {
    victory_home
        .join("tools")
        .join("PresentMonConsoleApplication.exe")
}

pub fn lab_run_presentmon_csv_path(victory_home: &Path, run_id: &str) -> PathBuf {
    victory_home
        .join("lab_runs")
        .join(run_id)
        .join("presentmon.csv")
}

/// Builds the exact PresentMon CLI arguments targeting `target_exe_name` (e.g. `MiniVI.exe`).
pub fn build_presentmon_args(target_exe_name: &str, output_csv: &Path) -> Vec<String> {
    vec![
        "--process_name".to_owned(),
        target_exe_name.to_owned(),
        "--output_file".to_owned(),
        output_csv.to_string_lossy().into_owned(),
        "--stop_existing_session".to_owned(),
        "--terminate_on_proc_exit".to_owned(),
        "--no_console_stats".to_owned(),
    ]
}

/// Quotes a single Windows command-line argument safely for `ShellExecuteExW`.
pub fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c.is_whitespace() || c == '"') {
        return arg.to_owned();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            out.push_str(&"\\".repeat(backslashes * 2 + 1));
            out.push('"');
            backslashes = 0;
        } else {
            if backslashes > 0 {
                out.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
            }
            out.push(ch);
        }
    }
    if backslashes > 0 {
        out.push_str(&"\\".repeat(backslashes * 2));
    }
    out.push('"');
    out
}

/// Finds a standalone versioned PresentMon CLI binary (`PresentMon-*.exe`, e.g.
/// `PresentMon-2.6.0-x64.exe`) inside `dir` and verifies it is a real console CLI binary.
fn find_versioned_presentmon_in_dir(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            name.starts_with("presentmon-")
                && name.ends_with(".exe")
                && is_valid_presentmon_console_binary(p)
        })
        .collect();
    matches.sort();
    matches.pop()
}

/// Locates a valid PresentMon **console** CLI binary, preferring:
/// 1. Bundled launcher resources directory / beside launcher executable
/// 2. Cached official MIT standalone console binary (`%LOCALAPPDATA%\victory\tools\PresentMonConsoleApplication.exe` or `PresentMon-*.exe`)
/// 3. System Intel PresentMon folders — matching **only** `PresentMonConsoleApplication.exe`
///    (never `PresentMonApplication\PresentMon.exe`, which is the Intel PresentMon 2.x GUI app)
/// 4. Validated console PresentMon binary on system `PATH` (preferring `PresentMonConsoleApplication.exe`,
///    then `PresentMon-*.exe`, and rejecting any GUI-subsystem `PresentMon.exe`)
pub fn find_presentmon_exe(
    victory_home: &Path,
    resource_dir: Option<&Path>,
) -> Option<(PathBuf, &'static str)> {
    // 1. Bundled resource directory or beside launcher executable
    let mut bundled_dirs: Vec<PathBuf> = Vec::new();
    if let Some(res) = resource_dir {
        bundled_dirs.push(res.to_path_buf());
        bundled_dirs.push(res.join("resources"));
        bundled_dirs.push(res.join("presentmon"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            bundled_dirs.push(dir.to_path_buf());
            bundled_dirs.push(dir.join("resources"));
            bundled_dirs.push(dir.join("presentmon"));
        }
    }
    for dir in bundled_dirs {
        for bin in PRESENTMON_BIN_NAMES {
            let p = dir.join(bin);
            if is_valid_presentmon_console_binary(&p) {
                return Some((p, "bundled"));
            }
        }
        if let Some(p) = find_versioned_presentmon_in_dir(&dir) {
            return Some((p, "bundled"));
        }
    }

    // 2. Cached official MIT PresentMon standalone console binary (`PresentMon-2.6.0-x64.exe`)
    let cached = cached_presentmon_path(victory_home);
    if is_valid_presentmon_console_binary(&cached) {
        return Some((cached, "cached"));
    }
    if let Some(tools_dir) = cached.parent() {
        if let Some(p) = find_versioned_presentmon_in_dir(tools_dir) {
            return Some((p, "cached"));
        }
    }

    // 3. Installed system Intel PresentMon folders — ONLY `PresentMonConsoleApplication.exe`
    // (never `PresentMonApplication\PresentMon.exe`, which is the 2.x GUI app).
    let mut system_candidates: Vec<PathBuf> = Vec::new();
    for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(pf) = std::env::var(env_key) {
            let base = PathBuf::from(pf).join("Intel").join("PresentMon");
            system_candidates.push(base.join(PRESENTMON_CONSOLE_BIN));
            system_candidates.push(base.join("PresentMonApplication").join(PRESENTMON_CONSOLE_BIN));
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(local).join("Programs").join("Intel").join("PresentMon");
        system_candidates.push(base.join(PRESENTMON_CONSOLE_BIN));
        system_candidates.push(base.join("PresentMonApplication").join(PRESENTMON_CONSOLE_BIN));
    }
    for cand in system_candidates {
        if is_valid_presentmon_console_binary(&cand) {
            return Some((cand, "system"));
        }
    }

    // 4. PATH lookup — prefer `PresentMonConsoleApplication.exe`, then `PresentMon-*.exe`,
    // then accept a generic `PresentMon.exe` only if validated as a console CLI binary.
    if let Ok(path_var) = std::env::var("PATH") {
        let dirs: Vec<PathBuf> = std::env::split_paths(&path_var).collect();
        for dir in &dirs {
            let p = dir.join(PRESENTMON_CONSOLE_BIN);
            if is_valid_presentmon_console_binary(&p) {
                return Some((p, "system"));
            }
        }
        for dir in &dirs {
            if let Some(p) = find_versioned_presentmon_in_dir(dir) {
                return Some((p, "system"));
            }
        }
        for dir in &dirs {
            let p = dir.join("PresentMon.exe");
            if is_valid_presentmon_console_binary(&p) {
                return Some((p, "system"));
            }
        }
    }

    None
}

/// Downloads the official MIT-licensed Intel PresentMon console binary (`PresentMon-2.6.0-x64.exe`)
/// into `%LOCALAPPDATA%\victory\tools\PresentMonConsoleApplication.exe` if not already present.
pub async fn download_presentmon_binary(victory_home: &Path) -> Result<PathBuf> {
    let dest = cached_presentmon_path(victory_home);
    if dest.is_file() {
        return Ok(dest);
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("MiniVI-Launcher/PresentMon")
        .build()?;
    let resp = client
        .get(OFFICIAL_PRESENTMON_DOWNLOAD_URL)
        .send()
        .await
        .context("downloading official MIT PresentMon console binary")?;
    if !resp.status().is_success() {
        anyhow::bail!("PresentMon download returned HTTP {}", resp.status());
    }
    let bytes = resp.bytes().await?;
    if bytes.len() < 100_000 || &bytes[0..2] != b"MZ" {
        anyhow::bail!("Downloaded PresentMon binary failed PE header validation");
    }

    let tmp = dest.with_extension("exe.tmp");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &dest)?;
    Ok(dest)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct EtwPermissionInfo {
    pub is_elevated: bool,
    pub in_perf_log_users: bool,
    pub service_running: bool,
}

impl EtwPermissionInfo {
    pub fn etw_ready(self) -> bool {
        self.is_elevated || self.in_perf_log_users || self.service_running
    }
}

#[cfg(windows)]
pub fn check_etw_permission() -> EtwPermissionInfo {
    use std::ffi::c_void;

    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_ELEVATION_CLASS: u32 = 20;
    const SECURITY_BUILTIN_DOMAIN_RID: u32 = 0x0000_0020;
    const DOMAIN_ALIAS_RID_PERF_LOG_USERS: u32 = 0x0000_022F; // S-1-5-32-559
    const SC_MANAGER_CONNECT: u32 = 0x0001;
    const SERVICE_QUERY_STATUS: u32 = 0x0004;
    const SERVICE_RUNNING: u32 = 4;

    #[repr(C)]
    struct SidIdentifierAuthority {
        value: [u8; 6],
    }

    #[repr(C)]
    struct TokenElevation {
        token_is_elevated: u32,
    }

    #[repr(C)]
    struct ServiceStatus {
        dw_service_type: u32,
        dw_current_state: u32,
        dw_controls_accepted: u32,
        dw_win32_exit_code: u32,
        dw_service_specific_exit_code: u32,
        dw_check_point: u32,
        dw_wait_hint: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn CloseHandle(h: *mut c_void) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(
            process: *mut c_void,
            desired_access: u32,
            token_handle: *mut *mut c_void,
        ) -> i32;
        fn GetTokenInformation(
            token_handle: *mut c_void,
            token_info_class: u32,
            token_info: *mut c_void,
            token_info_len: u32,
            return_len: *mut u32,
        ) -> i32;
        fn AllocateAndInitializeSid(
            auth: *const SidIdentifierAuthority,
            sub_auth_count: u8,
            sub0: u32,
            sub1: u32,
            sub2: u32,
            sub3: u32,
            sub4: u32,
            sub5: u32,
            sub6: u32,
            sub7: u32,
            sid: *mut *mut c_void,
        ) -> i32;
        fn CheckTokenMembership(
            token_handle: *mut c_void,
            sid_to_check: *mut c_void,
            is_member: *mut i32,
        ) -> i32;
        fn FreeSid(sid: *mut c_void) -> *mut c_void;
        fn OpenSCManagerW(
            machine: *const u16,
            database: *const u16,
            access: u32,
        ) -> *mut c_void;
        fn OpenServiceW(
            scm: *mut c_void,
            service_name: *const u16,
            access: u32,
        ) -> *mut c_void;
        fn QueryServiceStatus(service: *mut c_void, status: *mut ServiceStatus) -> i32;
        fn CloseServiceHandle(handle: *mut c_void) -> i32;
    }

    let mut info = EtwPermissionInfo::default();

    unsafe {
        // 1. Elevation check
        let mut token: *mut c_void = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) != 0 && !token.is_null() {
            let mut elev = TokenElevation {
                token_is_elevated: 0,
            };
            let mut out_len = 0u32;
            if GetTokenInformation(
                token,
                TOKEN_ELEVATION_CLASS,
                (&mut elev as *mut TokenElevation).cast::<c_void>(),
                std::mem::size_of::<TokenElevation>() as u32,
                &mut out_len,
            ) != 0
            {
                info.is_elevated = elev.token_is_elevated != 0;
            }
            CloseHandle(token);
        }

        // 2. Performance Log Users (S-1-5-32-559) check
        let nt_auth = SidIdentifierAuthority {
            value: [0, 0, 0, 0, 0, 5],
        };
        let mut sid: *mut c_void = std::ptr::null_mut();
        if AllocateAndInitializeSid(
            &nt_auth,
            2,
            SECURITY_BUILTIN_DOMAIN_RID,
            DOMAIN_ALIAS_RID_PERF_LOG_USERS,
            0,
            0,
            0,
            0,
            0,
            0,
            &mut sid,
        ) != 0
            && !sid.is_null()
        {
            let mut is_member = 0i32;
            if CheckTokenMembership(std::ptr::null_mut(), sid, &mut is_member) != 0 {
                info.in_perf_log_users = is_member != 0;
            }
            FreeSid(sid);
        }

        // 3. Intel PresentMon Service check (if user installed Intel PresentMon app)
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if !scm.is_null() {
            for svc_name in ["PresentMonService", "IntelPresentMonService"] {
                let wide: Vec<u16> = svc_name.encode_utf16().chain(std::iter::once(0)).collect();
                let svc = OpenServiceW(scm, wide.as_ptr(), SERVICE_QUERY_STATUS);
                if !svc.is_null() {
                    let mut st = ServiceStatus {
                        dw_service_type: 0,
                        dw_current_state: 0,
                        dw_controls_accepted: 0,
                        dw_win32_exit_code: 0,
                        dw_service_specific_exit_code: 0,
                        dw_check_point: 0,
                        dw_wait_hint: 0,
                    };
                    if QueryServiceStatus(svc, &mut st) != 0 && st.dw_current_state == SERVICE_RUNNING {
                        info.service_running = true;
                    }
                    CloseServiceHandle(svc);
                    if info.service_running {
                        break;
                    }
                }
            }
            CloseServiceHandle(scm);
        }
    }

    info
}

#[cfg(not(windows))]
pub fn check_etw_permission() -> EtwPermissionInfo {
    EtwPermissionInfo::default()
}

pub fn get_presentmon_status(
    victory_home: &Path,
    resource_dir: Option<&Path>,
) -> PresentMonStatus {
    let found = find_presentmon_exe(victory_home, resource_dir);
    let etw = check_etw_permission();

    let (binary_path, binary_source) = match found {
        Some((p, src)) => (Some(p.to_string_lossy().into_owned()), src.to_owned()),
        None => (None, "missing".to_owned()),
    };

    let status_note = match (binary_path.is_some(), etw.etw_ready()) {
        (true, true) if etw.in_perf_log_users => {
            "Ready — silent ETW capture enabled (Performance Log Users).".to_owned()
        }
        (true, true) if etw.service_running => {
            "Ready — Intel PresentMon Service is active.".to_owned()
        }
        (true, true) => "Ready — running elevated for ETW capture.".to_owned(),
        (true, false) => {
            "Binary ready — press F9 (or Start Capture) once in-world (prompts UAC once), or enable Performance Log Users for silent auto-start.".to_owned()
        }
        (false, true) => {
            "ETW permission ready — click Install PresentMon (980 KB MIT) or auto-download when starting capture.".to_owned()
        }
        (false, false) => {
            "Not installed yet — click Install PresentMon (980 KB MIT), or press F9 once in-world to auto-download.".to_owned()
        }
    };

    PresentMonStatus {
        binary_path,
        binary_source,
        etw_ready: etw.etw_ready(),
        is_elevated: etw.is_elevated,
        in_perf_log_users: etw.in_perf_log_users,
        service_running: etw.service_running,
        status_note,
    }
}

#[cfg(windows)]
fn spawn_elevated_hidden(exe: &Path, params: &str) -> Result<Option<u32>> {
    use std::ffi::c_void;

    const SEE_MASK_NOCLOSEPROCESS: u32 = 0x0000_0040;
    const SEE_MASK_FLAG_NO_UI: u32 = 0x0000_0400;
    const SW_HIDE: i32 = 0;

    #[repr(C)]
    struct ShellExecuteInfoW {
        cb_size: u32,
        f_mask: u32,
        hwnd: *mut c_void,
        lp_verb: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show: i32,
        h_inst_app: *mut c_void,
        lp_id_list: *mut c_void,
        lp_class: *const u16,
        hkey_class: *mut c_void,
        dw_hot_key: u32,
        h_icon_or_monitor: *mut c_void,
        h_process: *mut c_void,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteExW(info: *mut ShellExecuteInfoW) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLastError() -> u32;
        fn GetProcessId(process: *mut c_void) -> u32;
        fn CloseHandle(h: *mut c_void) -> i32;
    }

    let verb: Vec<u16> = "runas\0".encode_utf16().collect();
    let file: Vec<u16> = exe
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let args: Vec<u16> = params
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let dir: Vec<u16> = exe
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut sei = ShellExecuteInfoW {
        cb_size: std::mem::size_of::<ShellExecuteInfoW>() as u32,
        f_mask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        hwnd: std::ptr::null_mut(),
        lp_verb: verb.as_ptr(),
        lp_file: file.as_ptr(),
        lp_parameters: args.as_ptr(),
        lp_directory: if dir.len() > 1 { dir.as_ptr() } else { std::ptr::null() },
        n_show: SW_HIDE,
        h_inst_app: std::ptr::null_mut(),
        lp_id_list: std::ptr::null_mut(),
        lp_class: std::ptr::null(),
        hkey_class: std::ptr::null_mut(),
        dw_hot_key: 0,
        h_icon_or_monitor: std::ptr::null_mut(),
        h_process: std::ptr::null_mut(),
    };

    unsafe {
        if ShellExecuteExW(&mut sei) == 0 {
            let err = GetLastError();
            if err == 1223 {
                anyhow::bail!("UAC prompt declined");
            }
            anyhow::bail!("Elevated launch failed (Win32 error {err})");
        }
        let pid = if !sei.h_process.is_null() {
            let p = GetProcessId(sei.h_process);
            CloseHandle(sei.h_process);
            if p != 0 { Some(p) } else { None }
        } else {
            None
        };
        Ok(pid)
    }
}

/// Spawns `exe` elevated via Windows UAC (`ShellExecuteExW` `"runas"`), waits up to
/// `timeout_ms` for it to finish, and returns its process exit code (`0` on success).
/// Returns an error containing `"UAC prompt declined"` when the user cancels UAC.
#[cfg(windows)]
pub fn run_elevated_and_wait(exe: &Path, args: &[String], timeout_ms: u32) -> Result<u32> {
    use std::ffi::c_void;

    const SEE_MASK_NOCLOSEPROCESS: u32 = 0x0000_0040;
    const SEE_MASK_FLAG_NO_UI: u32 = 0x0000_0400;
    const SW_HIDE: i32 = 0;
    const WAIT_OBJECT_0: u32 = 0;

    #[repr(C)]
    struct ShellExecuteInfoW {
        cb_size: u32,
        f_mask: u32,
        hwnd: *mut c_void,
        lp_verb: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show: i32,
        h_inst_app: *mut c_void,
        lp_id_list: *mut c_void,
        lp_class: *const u16,
        hkey_class: *mut c_void,
        dw_hot_key: u32,
        h_icon_or_monitor: *mut c_void,
        h_process: *mut c_void,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteExW(info: *mut ShellExecuteInfoW) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLastError() -> u32;
        fn WaitForSingleObject(handle: *mut c_void, millis: u32) -> u32;
        fn GetExitCodeProcess(handle: *mut c_void, exit_code: *mut u32) -> i32;
        fn CloseHandle(h: *mut c_void) -> i32;
    }

    let joined_params = args
        .iter()
        .map(|a| quote_windows_arg(a))
        .collect::<Vec<_>>()
        .join(" ");

    let verb: Vec<u16> = "runas\0".encode_utf16().collect();
    let file: Vec<u16> = exe
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let params_w: Vec<u16> = joined_params
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let dir: Vec<u16> = exe
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut sei = ShellExecuteInfoW {
        cb_size: std::mem::size_of::<ShellExecuteInfoW>() as u32,
        f_mask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        hwnd: std::ptr::null_mut(),
        lp_verb: verb.as_ptr(),
        lp_file: file.as_ptr(),
        lp_parameters: params_w.as_ptr(),
        lp_directory: if dir.len() > 1 {
            dir.as_ptr()
        } else {
            std::ptr::null()
        },
        n_show: SW_HIDE,
        h_inst_app: std::ptr::null_mut(),
        lp_id_list: std::ptr::null_mut(),
        lp_class: std::ptr::null(),
        hkey_class: std::ptr::null_mut(),
        dw_hot_key: 0,
        h_icon_or_monitor: std::ptr::null_mut(),
        h_process: std::ptr::null_mut(),
    };

    unsafe {
        if ShellExecuteExW(&mut sei) == 0 {
            let err = GetLastError();
            if err == 1223 {
                anyhow::bail!("UAC prompt declined");
            }
            anyhow::bail!("Elevated launch failed (Win32 error {err})");
        }
        if sei.h_process.is_null() {
            return Ok(0);
        }
        let wait_res = WaitForSingleObject(sei.h_process, timeout_ms);
        let mut exit_code: u32 = 0;
        let got_code = GetExitCodeProcess(sei.h_process, &mut exit_code) != 0;
        CloseHandle(sei.h_process);
        if wait_res != WAIT_OBJECT_0 {
            anyhow::bail!("Elevated helper timed out waiting for completion");
        }
        if !got_code {
            anyhow::bail!("Could not read exit code from elevated helper");
        }
        Ok(exit_code)
    }
}

#[cfg(not(windows))]
pub fn run_elevated_and_wait(_exe: &Path, _args: &[String], _timeout_ms: u32) -> Result<u32> {
    anyhow::bail!("Elevated UAC execution is only available on Windows")
}

/// 1-click elevated helper that adds the current Windows user to `Performance Log Users` so future
/// PresentMon captures run silently without UAC prompts (requires signing out & back into Windows).
#[cfg(windows)]
pub fn grant_perf_log_users_via_uac() -> Result<String> {
    let username = std::env::var("USERNAME")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("Could not determine current Windows account name"))?;

    let net_exe = PathBuf::from(
        std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned()),
    )
    .join("System32")
    .join("net.exe");

    let params = format!(
        "localgroup {} {} /add",
        quote_windows_arg("Performance Log Users"),
        quote_windows_arg(&username)
    );
    let _ = spawn_elevated_hidden(&net_exe, &params)?;
    Ok(
        "Added your Windows account to Performance Log Users. Sign out and back into Windows once for silent (no-UAC) PresentMon capture."
            .to_owned(),
    )
}

#[cfg(not(windows))]
pub fn grant_perf_log_users_via_uac() -> Result<String> {
    anyhow::bail!("Performance Log Users permission helper is only available on Windows")
}

/// Starts automatic PresentMon capture targeting `target_exe_name` (typically `MiniVI.exe`) for a
/// PortWatch Lab run. Never fails game launch — returns `PresentMonStartOutcome::Skipped(reason)`
/// if the binary is unavailable or the user declines UAC.
pub async fn start_presentmon_capture(
    victory_home: &Path,
    resource_dir: Option<&Path>,
    run_id: &str,
    target_exe_name: &str,
) -> PresentMonStartOutcome {
    let binary_path = match find_presentmon_exe(victory_home, resource_dir) {
        Some((p, _)) => p,
        None => match download_presentmon_binary(victory_home).await {
            Ok(p) => p,
            Err(_) => {
                return PresentMonStartOutcome::Skipped(
                    "PresentMon skipped: binary unavailable (install in Settings or attach CSV manually)."
                        .to_owned(),
                );
            }
        },
    };

    let csv_path = lab_run_presentmon_csv_path(victory_home, run_id);
    if let Some(parent) = csv_path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return PresentMonStartOutcome::Skipped(
                "PresentMon skipped: could not create run output folder.".to_owned(),
            );
        }
    }
    let _ = std::fs::remove_file(&csv_path);

    let args = build_presentmon_args(target_exe_name, &csv_path);
    let etw = check_etw_permission();

    let started_at_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if etw.etw_ready() {
        let mut cmd = std::process::Command::new(&binary_path);
        cmd.args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        match cmd.spawn() {
            Ok(mut child) => {
                let pid = child.id();
                // Verify PresentMon did not exit immediately (e.g. CLI parse error or ETW failure).
                tokio::time::sleep(Duration::from_millis(350)).await;
                if let Ok(Some(status)) = child.try_wait() {
                    let has_rows = std::fs::metadata(&csv_path)
                        .map(|m| m.len() > 64)
                        .unwrap_or(false);
                    if !status.success() || !has_rows {
                        let code_str = status
                            .code()
                            .map(|c| format!("code {c}"))
                            .unwrap_or_else(|| "unknown code".to_owned());
                        return PresentMonStartOutcome::Skipped(format!(
                            "PresentMon exited immediately ({code_str}) without recording frames. Install the standalone MIT PresentMon console binary in Settings."
                        ));
                    }
                }
                PresentMonStartOutcome::Started(ActivePresentMonSession {
                    run_id: run_id.to_owned(),
                    csv_path,
                    binary_path,
                    pid: Some(pid),
                    elevated_uac: false,
                    started_at_unix,
                })
            }
            Err(_) => PresentMonStartOutcome::Skipped(
                "PresentMon skipped: failed to start background capture.".to_owned(),
            ),
        }
    } else {
        #[cfg(windows)]
        {
            let joined = args
                .iter()
                .map(|a| quote_windows_arg(a))
                .collect::<Vec<_>>()
                .join(" ");
            match spawn_elevated_hidden(&binary_path, &joined) {
                Ok(pid) => {
                    if let Some(p) = pid {
                        tokio::time::sleep(Duration::from_millis(450)).await;
                        if let Some(exit_code) = check_presentmon_process_exited(p) {
                            let has_rows = std::fs::metadata(&csv_path)
                                .map(|m| m.len() > 64)
                                .unwrap_or(false);
                            if exit_code != 0 || !has_rows {
                                return PresentMonStartOutcome::Skipped(format!(
                                    "PresentMon exited immediately (code {exit_code}) without recording frames."
                                ));
                            }
                        }
                    }
                    PresentMonStartOutcome::Started(ActivePresentMonSession {
                        run_id: run_id.to_owned(),
                        csv_path,
                        binary_path,
                        pid,
                        elevated_uac: true,
                        started_at_unix,
                    })
                }
                Err(e) => {
                    let msg = e.to_string();
                    if msg.contains("UAC") {
                        PresentMonStartOutcome::Skipped(
                            "PresentMon skipped: UAC declined (add Performance Log Users in Settings for silent capture)."
                                .to_owned(),
                        )
                    } else {
                        PresentMonStartOutcome::Skipped(
                            "PresentMon skipped: ETW elevation unavailable.".to_owned(),
                        )
                    }
                }
            }
        }
        #[cfg(not(windows))]
        {
            PresentMonStartOutcome::Skipped(
                "PresentMon skipped: ETW capture is Windows-only.".to_owned(),
            )
        }
    }
}

/// Checks whether a spawned PresentMon PID has exited.
/// Returns `None` while the process is still running (or running elevated with `ERROR_ACCESS_DENIED`),
/// and `Some(exit_code)` once the process has terminated.
#[cfg(windows)]
pub fn check_presentmon_process_exited(pid: u32) -> Option<u32> {
    use std::ffi::c_void;

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    const ERROR_ACCESS_DENIED: u32 = 5;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn GetExitCodeProcess(handle: *mut c_void, exit_code: *mut u32) -> i32;
        fn GetLastError() -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            // If access is denied, the PID is still alive in an elevated security context.
            if GetLastError() == ERROR_ACCESS_DENIED {
                return None;
            }
            return Some(1);
        }
        let mut exit_code: u32 = 0;
        let ok = GetExitCodeProcess(h, &mut exit_code);
        CloseHandle(h);
        if ok != 0 && exit_code == STILL_ACTIVE {
            None
        } else {
            Some(exit_code)
        }
    }
}

#[cfg(not(windows))]
pub fn check_presentmon_process_exited(_pid: u32) -> Option<u32> {
    Some(0)
}

#[cfg(windows)]
fn is_process_running(pid: u32) -> bool {
    check_presentmon_process_exited(pid).is_none()
}

#[cfg(not(windows))]
fn is_process_running(_pid: u32) -> bool {
    false
}

/// Immediately stops an active PresentMon capture mid-session (e.g. when the user presses `F9`
/// or clicks **Stop Capture** while `MiniVI.exe` is still running), flushes the untouched CSV to
/// disk, and returns its path if valid data was recorded.
pub async fn stop_presentmon_capture(
    session: ActivePresentMonSession,
    max_wait_ms: u64,
) -> Option<PathBuf> {
    let already_exited = session
        .pid
        .is_some_and(|pid| !is_process_running(pid));

    if !already_exited {
        if session.elevated_uac {
            #[cfg(windows)]
            {
                let _ = spawn_elevated_hidden(&session.binary_path, "--terminate_existing");
            }
        } else {
            let mut stop_cmd = tokio::process::Command::new(&session.binary_path);
            stop_cmd
                .arg("--terminate_existing")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            #[cfg(windows)]
            {
                stop_cmd.creation_flags(0x0800_0000);
            }
            let _ = tokio::time::timeout(Duration::from_secs(2), stop_cmd.status()).await;
        }
    }

    let deadline = Instant::now() + Duration::from_millis(max_wait_ms);
    if let Some(pid) = session.pid {
        while Instant::now() < deadline && is_process_running(pid) {
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
        #[cfg(windows)]
        if !session.elevated_uac && is_process_running(pid) {
            let mut kill = tokio::process::Command::new("taskkill");
            kill.args(["/PID", &pid.to_string(), "/F"])
                .creation_flags(0x0800_0000);
            let _ = tokio::time::timeout(Duration::from_secs(1), kill.status()).await;
        }
    } else {
        tokio::time::sleep(Duration::from_millis(600)).await;
    }

    for _ in 0..8 {
        if let Ok(meta) = std::fs::metadata(&session.csv_path) {
            if meta.len() > 64 {
                return Some(session.csv_path);
            }
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    None
}

/// Waits up to `max_wait_ms` (e.g. 3000ms) for PresentMon to flush & exit cleanly after `MiniVI.exe`
/// closes, stopping it gracefully if still open, and returns the CSV path if it contains data.
pub async fn wait_and_finalize_presentmon(
    session: ActivePresentMonSession,
    max_wait_ms: u64,
) -> Option<PathBuf> {
    let deadline = Instant::now() + Duration::from_millis(max_wait_ms);

    if let Some(pid) = session.pid {
        while Instant::now() < deadline && is_process_running(pid) {
            tokio::time::sleep(Duration::from_millis(150)).await;
        }

        // If still open after deadline, stop gracefully without hanging exit.
        if is_process_running(pid) {
            if !session.elevated_uac {
                let mut stop_cmd = tokio::process::Command::new(&session.binary_path);
                stop_cmd
                    .arg("--terminate_existing")
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                #[cfg(windows)]
                {
                    stop_cmd.creation_flags(0x0800_0000);
                }
                let _ = tokio::time::timeout(Duration::from_secs(1), stop_cmd.status()).await;

                #[cfg(windows)]
                if is_process_running(pid) {
                    let mut kill = tokio::process::Command::new("taskkill");
                    kill.args(["/PID", &pid.to_string(), "/F"])
                        .creation_flags(0x0800_0000);
                    let _ = tokio::time::timeout(Duration::from_secs(1), kill.status()).await;
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    } else {
        // Elevated process without PID handle — wait briefly for `--terminate_on_proc_exit` flush.
        tokio::time::sleep(Duration::from_millis(1200)).await;
    }

    // Small extra flush settle so the final CSV rows are visible on disk.
    for _ in 0..5 {
        if let Ok(meta) = std::fs::metadata(&session.csv_path) {
            if meta.len() > 64 {
                return Some(session.csv_path);
            }
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_exact_presentmon_cli_arguments() {
        let csv = PathBuf::from(r"C:\Temp\lab_runs\lab-123\presentmon.csv");
        let args = build_presentmon_args("MiniVI.exe", &csv);
        assert_eq!(
            args,
            vec![
                "--process_name",
                "MiniVI.exe",
                "--output_file",
                r"C:\Temp\lab_runs\lab-123\presentmon.csv",
                "--stop_existing_session",
                "--terminate_on_proc_exit",
                "--no_console_stats",
            ]
        );
    }

    #[test]
    fn quotes_windows_arguments_with_spaces_safely() {
        assert_eq!(quote_windows_arg("--no_console_stats"), "--no_console_stats");
        assert_eq!(
            quote_windows_arg(r"C:\Users\Test User\presentmon.csv"),
            r#""C:\Users\Test User\presentmon.csv""#
        );
    }

    #[test]
    fn discovers_presentmon_binary_from_bundled_and_cached_locations() {
        let tmp = std::env::temp_dir().join(format!(
            "minivi_pm_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let res_dir = tmp.join("resources");
        std::fs::create_dir_all(&res_dir).unwrap();
        let bundled = res_dir.join("PresentMonConsoleApplication.exe");
        std::fs::write(&bundled, b"MZdummy").unwrap();

        let home = tmp.join("home");
        let cached = cached_presentmon_path(&home);
        std::fs::create_dir_all(cached.parent().unwrap()).unwrap();
        std::fs::write(&cached, b"MZdummy").unwrap();

        // When resource_dir contains PresentMon, bundled takes priority over cached
        let found = find_presentmon_exe(&home, Some(&res_dir));
        assert!(found.is_some());
        let (path, src) = found.unwrap();
        if src != "system" {
            assert_eq!(src, "bundled");
            assert_eq!(path, bundled);
        }

        // Removing bundled falls back to cached
        std::fs::remove_file(&bundled).unwrap();
        let found2 = find_presentmon_exe(&home, Some(&res_dir));
        assert!(found2.is_some());
        let (path2, src2) = found2.unwrap();
        if src2 != "system" {
            assert_eq!(src2, "cached");
            assert_eq!(path2, cached);
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    fn write_minimal_pe_with_subsystem(path: &Path, subsystem: u16) {
        let mut pe = vec![0u8; 512];
        pe[0..2].copy_from_slice(b"MZ");
        let pe_off: u32 = 0x80;
        pe[0x3C..0x40].copy_from_slice(&pe_off.to_le_bytes());
        let off = pe_off as usize;
        pe[off..off + 4].copy_from_slice(b"PE\0\0");
        let opt = off + 24;
        // PE32+ Optional Header magic 0x20B
        pe[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
        // Subsystem field at Optional Header + 68 (0x44)
        pe[opt + 68..opt + 70].copy_from_slice(&subsystem.to_le_bytes());
        std::fs::write(path, &pe).unwrap();
    }

    #[test]
    fn rejects_intel_presentmon_gui_app_and_gui_subsystem_binaries() {
        let tmp = tempfile::tempdir().unwrap();

        // 1. PresentMonApplication\PresentMon.exe (Intel PresentMon 2.x GUI app) must ALWAYS be rejected
        let gui_dir = tmp.path().join("Intel").join("PresentMon").join("PresentMonApplication");
        std::fs::create_dir_all(&gui_dir).unwrap();
        let gui_exe = gui_dir.join("PresentMon.exe");
        write_minimal_pe_with_subsystem(&gui_exe, 3); // even if subsystem weren't 2, path rejects it
        assert!(
            !is_valid_presentmon_console_binary(&gui_exe),
            "PresentMonApplication\\PresentMon.exe must never be matched as console CLI"
        );

        // 2. PresentMonConsoleApplication.exe in the same folder with CUI subsystem (3) IS valid
        let console_in_gui_dir = gui_dir.join("PresentMonConsoleApplication.exe");
        write_minimal_pe_with_subsystem(&console_in_gui_dir, 3);
        assert_eq!(read_pe_subsystem(&console_in_gui_dir), Some(3));
        assert!(is_valid_presentmon_console_binary(&console_in_gui_dir));

        // 3. Any generic PresentMon.exe compiled with Windows GUI subsystem (2) is rejected
        let generic_dir = tmp.path().join("custom");
        std::fs::create_dir_all(&generic_dir).unwrap();
        let gui_sub_exe = generic_dir.join("PresentMon.exe");
        write_minimal_pe_with_subsystem(&gui_sub_exe, 2);
        assert_eq!(read_pe_subsystem(&gui_sub_exe), Some(2));
        assert!(!is_valid_presentmon_console_binary(&gui_sub_exe));

        // 4. Generic PresentMon.exe sitting next to CEF/GUI DLLs is rejected even if CUI
        let cef_dir = tmp.path().join("cef_app");
        std::fs::create_dir_all(&cef_dir).unwrap();
        std::fs::write(cef_dir.join("libcef.dll"), b"cef").unwrap();
        let cef_exe = cef_dir.join("PresentMon.exe");
        write_minimal_pe_with_subsystem(&cef_exe, 3);
        assert!(!is_valid_presentmon_console_binary(&cef_exe));

        // 5. Standalone PresentMon.exe with CUI subsystem (3) and no GUI markers IS accepted
        let cli_dir = tmp.path().join("standalone_cli");
        std::fs::create_dir_all(&cli_dir).unwrap();
        let cli_exe = cli_dir.join("PresentMon.exe");
        write_minimal_pe_with_subsystem(&cli_exe, 3);
        assert!(is_valid_presentmon_console_binary(&cli_exe));

        // 6. Versioned standalone PresentMon-2.6.0-x64.exe (CUI) IS discovered, GUI rejected
        let ver_dir = tmp.path().join("versioned_cli");
        std::fs::create_dir_all(&ver_dir).unwrap();
        let ver_exe = ver_dir.join("PresentMon-2.6.0-x64.exe");
        write_minimal_pe_with_subsystem(&ver_exe, 3);
        assert_eq!(find_versioned_presentmon_in_dir(&ver_dir), Some(ver_exe.clone()));

        write_minimal_pe_with_subsystem(&ver_exe, 2);
        assert_eq!(find_versioned_presentmon_in_dir(&ver_dir), None);
    }
}
