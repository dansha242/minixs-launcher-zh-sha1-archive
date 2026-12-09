use std::collections::HashSet;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::runner::{ProcessLogLine, SharedRunner};

/// Maximum number of session screenshots automatically bundled into `minivi-report-*.zip`.
pub const MAX_ZIP_SCREENSHOTS: usize = 5;
/// Maximum cumulative byte size of bundled screenshots inside `minivi-report-*.zip` (25 MiB).
pub const MAX_ZIP_SCREENSHOTS_BYTES: u64 = 25 * 1024 * 1024;
/// Maximum time to poll for `MiniXS.exe` / `MiniVI.exe`'s native `F12` backbuffer PNG (`minivi-*.png`)
/// before falling back to launcher GDI window capture (`minivi-shot-*.png`).
/// Lossless 4K background PNG encoding can take 1–3.5 s on busy CPUs, so allow 4000 ms.
pub const NATIVE_CAPTURE_MAX_WAIT_MS: u64 = 4000;
/// Polling interval while waiting for `MiniVI.exe` to flush a native `F12` PNG.
pub const NATIVE_CAPTURE_POLL_INTERVAL_MS: u64 = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenshotInfo {
    pub name: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
    pub modified_epoch_secs: u64,
    pub thumbnail_data_url: Option<String>,
}

/// Canonical screenshots folder shared with `MiniVI.exe`'s native F12 capture:
/// `%LOCALAPPDATA%\victory\screenshots`.
pub fn screenshots_dir(victory_home: &Path) -> PathBuf {
    victory_home.join("screenshots")
}

/// Reads `(width, height)` directly from a PNG's 24-byte IHDR header without decoding pixels.
pub fn read_png_dimensions(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut header = [0u8; 24];
    f.read_exact(&mut header).ok()?;
    if &header[0..8] != b"\x89PNG\r\n\x1a\n" || &header[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([header[16], header[17], header[18], header[19]]);
    let h = u32::from_be_bytes([header[20], header[21], header[22], header[23]]);
    (w > 0 && h > 0).then_some((w, h))
}

/// Encodes raw 24-bit RGB pixels as a lossless PNG file on disk (atomically via `.part` + rename).
pub fn write_rgb_png(path: &Path, width: u32, height: u32, rgb: &[u8]) -> Result<()> {
    anyhow::ensure!(
        rgb.len() == (width as usize) * (height as usize) * 3,
        "RGB buffer length mismatch for {width}x{height}"
    );
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let part = path.with_extension("png.part");
    {
        let file =
            std::fs::File::create(&part).with_context(|| format!("creating {}", part.display()))?;
        let writer = BufWriter::new(file);
        let mut encoder = png::Encoder::new(writer, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut png_writer = encoder.write_header().context("writing PNG header")?;
        png_writer
            .write_image_data(rgb)
            .context("writing PNG image data")?;
    }
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&part, path).with_context(|| format!("finalizing {}", path.display()))?;
    Ok(())
}

/// Decodes a PNG file into `(width, height, rgb24)` for thumbnailing or clipboard copy.
fn decode_png_to_rgb(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let file =
        std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().context("reading PNG metadata")?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| anyhow::anyhow!("PNG output buffer size overflow"))?;
    let mut buf = vec![0u8; buf_size];
    let info = reader.next_frame(&mut buf).context("decoding PNG frame")?;
    let bytes = &buf[..info.buffer_size()];
    let w = info.width;
    let h = info.height;
    let pixels = (w as usize) * (h as usize);
    let mut rgb = Vec::with_capacity(pixels * 3);

    match info.color_type {
        png::ColorType::Rgb => rgb.extend_from_slice(&bytes[..pixels * 3]),
        png::ColorType::Rgba => {
            for px in bytes.chunks_exact(4).take(pixels) {
                rgb.push(px[0]);
                rgb.push(px[1]);
                rgb.push(px[2]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in bytes.iter().take(pixels) {
                rgb.push(g);
                rgb.push(g);
                rgb.push(g);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in bytes.chunks_exact(2).take(pixels) {
                rgb.push(px[0]);
                rgb.push(px[0]);
                rgb.push(px[0]);
            }
        }
        other => anyhow::bail!("Unsupported PNG color type: {other:?}"),
    }

    Ok((w, h, rgb))
}

/// Builds a compact `data:image/png;base64,...` thumbnail (<= `max_width` px wide) for UI preview.
pub fn build_png_thumbnail_data_url(path: &Path, max_width: u32) -> Option<String> {
    let (w, h, rgb) = decode_png_to_rgb(path).ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    let (tw, th) = if w > max_width {
        let scale = max_width as f64 / w as f64;
        (max_width.max(1), ((h as f64 * scale).round() as u32).max(1))
    } else {
        (w, h)
    };

    let mut thumb = vec![0u8; (tw as usize) * (th as usize) * 3];
    for ty in 0..th {
        let sy = ((ty as u64 * h as u64) / th as u64).min((h - 1) as u64) as usize;
        for tx in 0..tw {
            let sx = ((tx as u64 * w as u64) / tw as u64).min((w - 1) as u64) as usize;
            let src_idx = (sy * w as usize + sx) * 3;
            let dst_idx = (ty as usize * tw as usize + tx as usize) * 3;
            thumb[dst_idx..dst_idx + 3].copy_from_slice(&rgb[src_idx..src_idx + 3]);
        }
    }

    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, tw, th);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&thumb).ok()?;
    }

    let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
    Some(format!("data:image/png;base64,{b64}"))
}

fn file_modified_epoch_secs(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Lists PNG screenshots inside `dir`, sorted newest-first, optionally filtered to
/// `modified_epoch_secs >= since_epoch_secs`.
pub fn list_screenshots_in(
    dir: &Path,
    since_epoch_secs: Option<u64>,
    limit: usize,
    include_thumbnails: bool,
) -> Vec<ScreenshotInfo> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items: Vec<ScreenshotInfo> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if !path.is_file() {
                return None;
            }
            let is_png = path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"));
            if !is_png {
                return None;
            }
            let meta = e.metadata().ok()?;
            let size_bytes = meta.len();
            if size_bytes < 24 {
                return None;
            }
            let modified_epoch_secs = file_modified_epoch_secs(&meta);
            if let Some(since) = since_epoch_secs {
                if modified_epoch_secs < since {
                    return None;
                }
            }
            let (width, height) = read_png_dimensions(&path)?;
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            Some(ScreenshotInfo {
                name,
                path: path.to_string_lossy().into_owned(),
                width,
                height,
                size_bytes,
                modified_epoch_secs,
                thumbnail_data_url: None,
            })
        })
        .collect();

    items.sort_by(|a, b| {
        b.modified_epoch_secs
            .cmp(&a.modified_epoch_secs)
            .then_with(|| b.name.cmp(&a.name))
    });
    items.truncate(limit);

    if include_thumbnails {
        for item in &mut items {
            item.thumbnail_data_url = build_png_thumbnail_data_url(Path::new(&item.path), 240);
        }
    }

    items
}

/// Selects up to `max_count` newest screenshots from the current session (`modified >= since`)
/// while keeping cumulative file sizes strictly `<= max_total_bytes` (newest first).
pub fn select_session_screenshots_for_zip(
    dir: &Path,
    since_epoch_secs: Option<u64>,
    max_count: usize,
    max_total_bytes: u64,
) -> Vec<ScreenshotInfo> {
    let candidates = list_screenshots_in(dir, since_epoch_secs, max_count.saturating_mul(4).max(16), false);
    let mut selected = Vec::new();
    let mut total_bytes: u64 = 0;

    for shot in candidates {
        if selected.len() >= max_count {
            break;
        }
        if total_bytes.saturating_add(shot.size_bytes) > max_total_bytes {
            continue;
        }
        total_bytes = total_bytes.saturating_add(shot.size_bytes);
        selected.push(shot);
    }

    selected
}

fn next_screenshot_path(dir: &Path) -> PathBuf {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let base = dir.join(format!("minivi-shot-{stamp}.png"));
    if !base.exists() {
        return base;
    }
    for idx in 1..100 {
        let candidate = dir.join(format!("minivi-shot-{stamp}-{idx}.png"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!(
        "minivi-shot-{stamp}-{}.png",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    ))
}

/// Copies a full-resolution PNG file to the Windows clipboard as `CF_DIB` so users can paste
/// full 4K/1440p screenshots directly into Discord / PortWatch Lab / GitHub Issues (`Ctrl+V`).
#[cfg(windows)]
pub fn copy_png_to_clipboard(path: &Path) -> Result<()> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
    use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    const CF_DIB: u32 = 8;

    let (w, h, rgb) = decode_png_to_rgb(path)?;
    anyhow::ensure!(w > 0 && h > 0, "Invalid PNG dimensions");

    // CF_DIB expects 32-bit BGRA rows, bottom-up when biHeight > 0 (universal compatibility across
    // Discord, Chromium, Electron, Paint, and GitHub web paste).
    let header_size = std::mem::size_of::<BITMAPINFOHEADER>();
    let row_bytes = (w as usize) * 4;
    let pixel_bytes = row_bytes * (h as usize);
    let total_bytes = header_size + pixel_bytes;

    let bmi = BITMAPINFOHEADER {
        biSize: header_size as u32,
        biWidth: w as i32,
        biHeight: h as i32, // positive = bottom-up DIB
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: pixel_bytes as u32,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };

    unsafe {
        let hglobal = GlobalAlloc(GMEM_MOVEABLE, total_bytes).context("GlobalAlloc for CF_DIB")?;
        let ptr = GlobalLock(hglobal) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(hglobal);
            anyhow::bail!("GlobalLock failed for clipboard DIB");
        }

        std::ptr::copy_nonoverlapping(
            (&bmi as *const BITMAPINFOHEADER) as *const u8,
            ptr,
            header_size,
        );

        let dst_pixels = std::slice::from_raw_parts_mut(ptr.add(header_size), pixel_bytes);
        for y in 0..(h as usize) {
            let src_y = (h as usize) - 1 - y;
            let src_row = &rgb[src_y * (w as usize) * 3..(src_y + 1) * (w as usize) * 3];
            let dst_row = &mut dst_pixels[y * row_bytes..(y + 1) * row_bytes];
            for x in 0..(w as usize) {
                dst_row[x * 4] = src_row[x * 3 + 2]; // B
                dst_row[x * 4 + 1] = src_row[x * 3 + 1]; // G
                dst_row[x * 4 + 2] = src_row[x * 3]; // R
                dst_row[x * 4 + 3] = 255; // A
            }
        }
        let _ = GlobalUnlock(hglobal);

        if OpenClipboard(HWND(std::ptr::null_mut())).is_err() {
            let _ = GlobalFree(hglobal);
            anyhow::bail!("Could not open Windows clipboard (in use by another application).");
        }
        let _ = EmptyClipboard();
        let set_res = SetClipboardData(CF_DIB, HANDLE(hglobal.0));
        let _ = CloseClipboard();
        if set_res.is_err() {
            let _ = GlobalFree(hglobal);
            anyhow::bail!("Failed to write image to Windows clipboard.");
        }
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn copy_png_to_clipboard(_path: &Path) -> Result<()> {
    anyhow::bail!("Clipboard image copy is only supported on Windows.")
}

#[cfg(windows)]
fn find_target_game_hwnd(target_pid: Option<u32>) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClientRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    };

    struct SearchCtx {
        target_pid: Option<u32>,
        exact_match: Option<(u64, HWND)>,
        runtime_match: Option<(u64, HWND)>,
    }

    fn process_is_minivi_runtime(pid: u32) -> bool {
        unsafe {
            let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return false;
            };
            let mut buf = [0u16; 520];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = windows::Win32::Foundation::CloseHandle(handle);
            if !ok || len == 0 {
                return false;
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            let file_name = Path::new(&path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            file_name == "minixs.exe" || file_name == "minivi.exe" || file_name == "victory.exe"
        }
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut SearchCtx);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return BOOL(1);
        }
        let mut rect = RECT::default();
        if GetClientRect(hwnd, &mut rect).is_err() {
            return BOOL(1);
        }
        let w = (rect.right - rect.left).max(0) as u64;
        let h = (rect.bottom - rect.top).max(0) as u64;
        if w < 160 || h < 120 {
            return BOOL(1);
        }
        let area = w * h;

        if ctx.target_pid == Some(pid) {
            if ctx.exact_match.is_none_or(|(best, _)| area > best) {
                ctx.exact_match = Some((area, hwnd));
            }
        } else if process_is_minivi_runtime(pid) {
            if ctx.runtime_match.is_none_or(|(best, _)| area > best) {
                ctx.runtime_match = Some((area, hwnd));
            }
        }
        BOOL(1)
    }

    let mut ctx = SearchCtx {
        target_pid,
        exact_match: None,
        runtime_match: None,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM((&mut ctx as *mut SearchCtx) as isize));
    }
    ctx.exact_match
        .or(ctx.runtime_match)
        .map(|(_, hwnd)| hwnd)
}

/// Checks whether a captured 32-bit BGRA bitmap contains at least one non-black pixel.
#[allow(dead_code)]
fn bgra_has_nonzero_pixel(bgra: &[u8], width: u32, height: u32) -> bool {
    let step = ((width as usize) * (height as usize) / 512).max(1);
    bgra.chunks_exact(4)
        .step_by(step)
        .any(|p| p[0] != 0 || p[1] != 0 || p[2] != 0)
}

/// Detects the classic Windows DPI-scaling black L-border produced by `PrintWindow` when the
/// target window is DPI-unaware (e.g. 96 DPI) on a scaled monitor (e.g. 125% / 150% DPI):
/// the game fills the top-left `(content_w x content_h)` (such as `2048x1152` inside `2560x1440`,
/// exact `1 / 1.25` ratio) while the right and bottom margins remain solid `#000000`.
///
/// Returns `Some((content_w, content_h))` only when BOTH right and bottom margins are pure black
/// (`>= 16px`) and their horizontal/vertical scale ratios match within `2.5%`.
pub fn detect_dpi_black_border_content_size(
    bgra: &[u8],
    width: u32,
    height: u32,
) -> Option<(u32, u32)> {
    let w = width as usize;
    let h = height as usize;
    if w < 64 || h < 64 || bgra.len() < w * h * 4 {
        return None;
    }

    // Scan from the right edge inward; exits immediately on column `w - 1` for full-frame images.
    let mut max_x: Option<usize> = None;
    'outer_x: for x in (0..w).rev() {
        for y in 0..h {
            let idx = (y * w + x) * 4;
            if bgra[idx] != 0 || bgra[idx + 1] != 0 || bgra[idx + 2] != 0 {
                max_x = Some(x);
                break 'outer_x;
            }
        }
    }
    let content_w = max_x? + 1;
    if w.saturating_sub(content_w) < 16 || content_w < w / 3 {
        return None;
    }

    // Scan from the bottom edge upward.
    let mut max_y: Option<usize> = None;
    'outer_y: for y in (0..h).rev() {
        let row_start = y * w * 4;
        for x in 0..content_w {
            let idx = row_start + x * 4;
            if bgra[idx] != 0 || bgra[idx + 1] != 0 || bgra[idx + 2] != 0 {
                max_y = Some(y);
                break 'outer_y;
            }
        }
    }
    let content_h = max_y? + 1;
    if h.saturating_sub(content_h) < 16 || content_h < h / 3 {
        return None;
    }

    let scale_x = content_w as f64 / w as f64;
    let scale_y = content_h as f64 / h as f64;
    if (scale_x - scale_y).abs() <= 0.025 {
        Some((content_w as u32, content_h as u32))
    } else {
        None
    }
}

/// Converts the top-left `out_width x out_height` sub-rectangle of a 32-bit BGRA bitmap
/// (with source row stride `src_width * 4`) into tightly packed 24-bit RGB bytes.
pub fn bgra_to_rgb_cropped(
    bgra: &[u8],
    src_width: u32,
    out_width: u32,
    out_height: u32,
) -> Vec<u8> {
    let sw = src_width as usize;
    let ow = out_width as usize;
    let oh = out_height as usize;
    let mut rgb = vec![0u8; ow * oh * 3];
    for y in 0..oh {
        let src_row = &bgra[y * sw * 4..y * sw * 4 + ow * 4];
        let dst_row = &mut rgb[y * ow * 3..(y + 1) * ow * 3];
        for (dst, src) in dst_row.chunks_exact_mut(3).zip(src_row.chunks_exact(4)) {
            dst[0] = src[2]; // R
            dst[1] = src[1]; // G
            dst[2] = src[0]; // B
        }
    }
    rgb
}

/// Captures the exact Per-Monitor-V2 DPI-aware physical-pixel client area of the running
/// `MiniVI.exe` window (full 3840x2160 in 4K / 2560x1440 in 1440p — no titlebar, no taskbar,
/// and zero DPI-scaling black L-border at 125%/150%/etc. Windows scaling) and saves it as a
/// lossless PNG in `out_dir`.
#[cfg(windows)]
pub fn capture_runtime_window_png(
    target_pid: Option<u32>,
    out_dir: &Path,
) -> Result<ScreenshotInfo> {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        BitBlt, ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
        GetDC, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
    };
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows::Win32::UI::HiDpi::{
        GetDpiForMonitor, GetDpiForWindow, SetThreadDpiAwarenessContext,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetForegroundWindow};

    // PW_CLIENTONLY (0x1) | PW_RENDERFULLCONTENT (0x2)
    const PW_CLIENT_FULL: u32 = 0x0000_0003;

    let prev_dpi =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let capture_res = (|| -> Result<ScreenshotInfo> {
        let hwnd = find_target_game_hwnd(target_pid).ok_or_else(|| {
            anyhow::anyhow!(
                "Could not find a visible MiniVI.exe game window to capture (make sure the game is running and not minimized)."
            )
        })?;

        let mut rect = RECT::default();
        unsafe { GetClientRect(hwnd, &mut rect) }.context("reading game client rect")?;
        let raw_w = (rect.right - rect.left).max(0);
        let raw_h = (rect.bottom - rect.top).max(0);

        // Resolve exact physical client origin & size under PER_MONITOR_AWARE_V2.
        let mut origin = POINT { x: 0, y: 0 };
        let mut bottom_right = POINT {
            x: rect.right,
            y: rect.bottom,
        };
        let (mut width, mut height, is_foreground, same_monitor_as_fg) = unsafe {
            let _ = ClientToScreen(hwnd, &mut origin);
            let _ = ClientToScreen(hwnd, &mut bottom_right);
            let mut w = (bottom_right.x - origin.x).max(raw_w).max(0) as u32;
            let mut h = (bottom_right.y - origin.y).max(raw_h).max(0) as u32;

            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let mut mon_dpi_x = 0u32;
            let mut mon_dpi_y = 0u32;
            let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut mon_dpi_x, &mut mon_dpi_y);
            let win_dpi = GetDpiForWindow(hwnd);

            // If a DPI-unaware borderless fullscreen window reports logical monitor dimensions
            // (e.g. 2048x1152 on a 2560x1440 125% monitor), snap to the monitor's physical rect.
            if GetMonitorInfoW(hmon, &mut mi).as_bool() && win_dpi > 0 && mon_dpi_x > win_dpi {
                let mon_w = (mi.rcMonitor.right - mi.rcMonitor.left).max(0) as u32;
                let mon_h = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(0) as u32;
                let expected_logical_w = (mon_w as f64 * win_dpi as f64 / mon_dpi_x as f64).round() as u32;
                let expected_logical_h = (mon_h as f64 * win_dpi as f64 / mon_dpi_x as f64).round() as u32;
                let at_mon_origin = (origin.x - mi.rcMonitor.left).abs() <= 4
                    && (origin.y - mi.rcMonitor.top).abs() <= 4;
                if at_mon_origin
                    && w.abs_diff(expected_logical_w) <= 4
                    && h.abs_diff(expected_logical_h) <= 4
                    && mon_w >= 64
                    && mon_h >= 64
                {
                    origin.x = mi.rcMonitor.left;
                    origin.y = mi.rcMonitor.top;
                    w = mon_w;
                    h = mon_h;
                }
            }

            let fg = GetForegroundWindow();
            let is_fg = fg == hwnd;
            let fg_same_mon = !fg.0.is_null()
                && MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) == hmon;
            (w, h, is_fg, fg_same_mon)
        };

        anyhow::ensure!(
            width >= 64 && height >= 64,
            "Game window client area is too small to capture ({width}x{height})."
        );

        let rgb = unsafe {
            let screen_dc = GetDC(windows::Win32::Foundation::HWND(std::ptr::null_mut()));
            anyhow::ensure!(!screen_dc.is_invalid(), "GetDC(NULL) failed");
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_invalid() {
                ReleaseDC(
                    windows::Win32::Foundation::HWND(std::ptr::null_mut()),
                    screen_dc,
                );
                anyhow::bail!("CreateCompatibleDC failed");
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32), // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let hbitmap = CreateDIBSection(
                mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                None,
                0,
            )
            .context("CreateDIBSection failed")?;

            let old_obj = SelectObject(mem_dc, hbitmap);
            let pixel_len = (width as usize) * (height as usize) * 4;

            let do_bitblt = || -> bool {
                BitBlt(
                    mem_dc,
                    0,
                    0,
                    width as i32,
                    height as i32,
                    screen_dc,
                    origin.x,
                    origin.y,
                    SRCCOPY,
                )
                .is_ok()
            };

            let do_print_window = || -> bool {
                std::ptr::write_bytes(bits_ptr as *mut u8, 0, pixel_len);
                PrintWindow(hwnd, mem_dc, PRINT_WINDOW_FLAGS(PW_CLIENT_FULL)).as_bool()
            };

            // When the game is foreground (F12 in-game) or unoccluded on its own monitor,
            // capture physical DWM desktop pixels via BitBlt FIRST. This eliminates the
            // PrintWindow DPI-unaware black L-border at 125%/150% scaling and captures DXGI
            // flip-model / borderless fullscreen swapchains at full physical resolution.
            let mut used_print_window = false;
            if is_foreground || !same_monitor_as_fg {
                let blt_ok = do_bitblt();
                let bgra = std::slice::from_raw_parts(bits_ptr as *const u8, pixel_len);
                if !blt_ok || !bgra_has_nonzero_pixel(bgra, width, height) {
                    used_print_window = do_print_window();
                }
            } else {
                // Occluded on the same monitor (e.g. "Capture Now" clicked in Launcher):
                // try PrintWindow first so we don't capture the Launcher on top of the game.
                let pw_ok = do_print_window();
                let bgra = std::slice::from_raw_parts(bits_ptr as *const u8, pixel_len);
                if pw_ok && bgra_has_nonzero_pixel(bgra, width, height) {
                    used_print_window = true;
                } else {
                    let _ = do_bitblt();
                }
            }

            let bgra_final = std::slice::from_raw_parts(bits_ptr as *const u8, pixel_len);
            let src_width = width;
            // Safety net for occluded PrintWindow captures on DPI-scaled monitors: if PrintWindow
            // drew into a DPI-divided top-left subrect (e.g. 2048x1152 inside 2560x1440 at 125%
            // scaling), crop tightly to the rendered content so no black L-border is ever saved.
            if used_print_window {
                if let Some((cw, ch)) =
                    detect_dpi_black_border_content_size(bgra_final, width, height)
                {
                    width = cw;
                    height = ch;
                }
            }

            let out_rgb = bgra_to_rgb_cropped(bgra_final, src_width, width, height);

            SelectObject(mem_dc, old_obj);
            let _ = DeleteObject(hbitmap);
            let _ = DeleteDC(mem_dc);
            ReleaseDC(
                windows::Win32::Foundation::HWND(std::ptr::null_mut()),
                screen_dc,
            );
            out_rgb
        };

        let out_path = next_screenshot_path(out_dir);
        write_rgb_png(&out_path, width, height, &rgb)?;
        let meta = std::fs::metadata(&out_path)?;
        let name = out_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        Ok(ScreenshotInfo {
            name,
            path: out_path.to_string_lossy().into_owned(),
            width,
            height,
            size_bytes: meta.len(),
            modified_epoch_secs: file_modified_epoch_secs(&meta),
            thumbnail_data_url: None,
        })
    })();

    if !prev_dpi.0.is_null() {
        unsafe {
            let _ = SetThreadDpiAwarenessContext(prev_dpi);
        }
    }
    capture_res
}

#[cfg(not(windows))]
pub fn capture_runtime_window_png(
    _target_pid: Option<u32>,
    _out_dir: &Path,
) -> Result<ScreenshotInfo> {
    anyhow::bail!("Screenshot window capture is only supported on Windows.")
}

fn is_native_runtime_screenshot_name(lower: &str) -> bool {
    (lower.starts_with("minixs-")
        || lower.starts_with("minivi-")
        || lower.starts_with("larp-"))
        && !lower.starts_with("minixs-shot-")
        && !lower.starts_with("minivi-shot-")
        && !lower.starts_with("larp-shot-")
}

fn snapshot_native_png_names(dir: &Path) -> HashSet<String> {
    std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            (is_native_runtime_screenshot_name(&lower) && lower.ends_with(".png")).then_some(name)
        })
        .collect()
}

fn capture_gate() -> &'static tokio::sync::Mutex<()> {
    static GATE: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    GATE.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn has_png_iend_trailer(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    const PNG_IEND_CHUNK: [u8; 12] = [
        0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82,
    ];
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(len) = f.metadata().map(|m| m.len()) else {
        return false;
    };
    if len < 36 {
        return false;
    }
    if f.seek(SeekFrom::End(-12)).is_err() {
        return false;
    }
    let mut tail = [0u8; 12];
    f.read_exact(&mut tail).is_ok() && tail == PNG_IEND_CHUNK
}

fn find_new_native_png(
    dir: &Path,
    before_names: &HashSet<String>,
    require_complete_iend: bool,
) -> Option<ScreenshotInfo> {
    list_screenshots_in(dir, None, 10, false)
        .into_iter()
        .find(|s| {
            let lower = s.name.to_ascii_lowercase();
            is_native_runtime_screenshot_name(&lower)
                && !before_names.contains(&s.name)
                && (!require_complete_iend || has_png_iend_trailer(Path::new(&s.path)))
        })
}

/// Polls `dir` up to `max_wait` (every `poll_interval`) for a newly written native `minivi-*.png`
/// screenshot (excluding `minivi-shot-*.png`), waiting for the PNG `IEND` trailer when still
/// flushing to disk so 4K backbuffer dumps are never duplicated by the GDI fallback.
pub async fn wait_for_native_screenshot(
    dir: &Path,
    before_names: &HashSet<String>,
    max_wait: Duration,
    poll_interval: Duration,
) -> Option<ScreenshotInfo> {
    let start = tokio::time::Instant::now();
    let deadline = start + max_wait;
    let step = poll_interval.max(Duration::from_millis(20));

    loop {
        if let Some(shot) = find_new_native_png(dir, before_names, true) {
            return Some(shot);
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            // Final check without strict trailer requirement in case a file has trailing metadata
            // but valid IHDR dimensions — still prevents creating a duplicate `minivi-shot-*.png`.
            return find_new_native_png(dir, before_names, false);
        }
        let sleep_for = step.min(deadline.saturating_duration_since(now));
        tokio::time::sleep(sleep_for).await;
    }
}

/// Captures a full-resolution screenshot on `F12` (or manual button click):
/// 1) When `wait_for_native_first` is true (F12 hotkey), polls up to ~2000 ms for a newly flushed
///    native `MiniVI.exe` backbuffer PNG (`minivi-*.png`) in `%LOCALAPPDATA%\victory\screenshots\`.
/// 2) Otherwise falls back to capturing the DPI-aware native-resolution client area of the `MiniVI.exe`
///    window and writes `minivi-shot-YYYYMMDD-HHMMSS.png`.
/// 3) Appends `[launcher] Saved screenshot: <filename> (<W>x<H>)` to session logs and emits `screenshot-captured`.
pub async fn capture_or_detect_screenshot(
    app: AppHandle,
    runner: SharedRunner,
    victory_home: PathBuf,
    wait_for_native_first: bool,
) -> Result<ScreenshotInfo> {
    let _guard = capture_gate().lock().await;
    let dir = screenshots_dir(&victory_home);
    let _ = std::fs::create_dir_all(&dir);

    let before_names = snapshot_native_png_names(&dir);
    let active_pid = runner.lock().await.active_pid;

    let native_shot = if wait_for_native_first {
        wait_for_native_screenshot(
            &dir,
            &before_names,
            Duration::from_millis(NATIVE_CAPTURE_MAX_WAIT_MS),
            Duration::from_millis(NATIVE_CAPTURE_POLL_INTERVAL_MS),
        )
        .await
    } else {
        None
    };

    let (shot, was_native) = if let Some(native) = native_shot {
        (native, true)
    } else {
        let dir_clone = dir.clone();
        let captured = tokio::task::spawn_blocking(move || {
            capture_runtime_window_png(active_pid, &dir_clone)
        })
        .await
        .context("screenshot capture task panicked")??;
        (captured, false)
    };

    let log_text = if was_native {
        format!(
            "[launcher] Saved screenshot (native): {} ({}x{})",
            shot.name, shot.width, shot.height
        )
    } else {
        format!(
            "[launcher] Saved screenshot: {} ({}x{})",
            shot.name, shot.width, shot.height
        )
    };
    let line = ProcessLogLine {
        timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
        stream: "launcher".to_owned(),
        text: log_text,
    };
    {
        let mut g = runner.lock().await;
        g.session_logs.push(line.clone());
    }
    let _ = app.emit("process-log", &line);
    let _ = app.emit("screenshot-captured", &shot);

    Ok(shot)
}

/// Spawns a lightweight pass-through `F12` hotkey watcher active ONLY while `MiniVI.exe` is running.
/// Uses edge-triggered `GetAsyncKeyState(VK_F12)` so `F12` is NEVER consumed/blocked from reaching
/// `MiniVI.exe`'s own native backbuffer capture. Returns a stop flag that cleanly terminates the thread.
#[cfg(windows)]
pub fn start_f12_watcher(
    app: AppHandle,
    runner: SharedRunner,
    victory_home: PathBuf,
) -> Arc<AtomicBool> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F12};

    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();
    let rt = tokio::runtime::Handle::current();

    std::thread::spawn(move || {
        let mut was_down = false;
        let mut last_trigger = std::time::Instant::now()
            .checked_sub(Duration::from_secs(5))
            .unwrap_or_else(std::time::Instant::now);

        while !stop_flag.load(Ordering::Relaxed) {
            let state = unsafe { GetAsyncKeyState(VK_F12.0 as i32) };
            let is_down = (state as u16 & 0x8000) != 0;

            if is_down && !was_down && last_trigger.elapsed() >= Duration::from_millis(650) {
                last_trigger = std::time::Instant::now();
                let app_c = app.clone();
                let runner_c = runner.clone();
                let home_c = victory_home.clone();
                rt.spawn(async move {
                    if let Err(err) =
                        capture_or_detect_screenshot(app_c.clone(), runner_c.clone(), home_c, true)
                            .await
                    {
                        let line = ProcessLogLine {
                            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                            stream: "launcher".to_owned(),
                            text: format!("[launcher] F12 screenshot skipped: {err:#}"),
                        };
                        runner_c.lock().await.session_logs.push(line.clone());
                        let _ = app_c.emit("process-log", &line);
                    }
                });
            }
            was_down = is_down;
            std::thread::sleep(Duration::from_millis(25));
        }
    });

    stop
}

#[cfg(not(windows))]
pub fn start_f12_watcher(
    _app: AppHandle,
    _runner: SharedRunner,
    _victory_home: PathBuf,
) -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_dummy_png(path: &Path, width: u32, height: u32) {
        let rgb = vec![64u8; (width as usize) * (height as usize) * 3];
        write_rgb_png(path, width, height, &rgb).unwrap();
    }

    #[test]
    fn reads_png_dimensions_and_builds_thumbnail_data_url() {
        let dir = tempfile::tempdir().unwrap();
        let shot = dir.path().join("minivi-shot-20261202-160000.png");
        write_dummy_png(&shot, 320, 180);

        assert_eq!(read_png_dimensions(&shot), Some((320, 180)));
        let thumb = build_png_thumbnail_data_url(&shot, 160).expect("thumbnail");
        assert!(thumb.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn filters_session_screenshots_and_enforces_count_and_size_caps() {
        let dir = tempfile::tempdir().unwrap();

        // Write 7 valid PNGs with distinct names (reverse-alphabetical tiebreak when same second)
        for i in 1..=7 {
            let p = dir.path().join(format!("minivi-shot-20261202-16000{i}.png"));
            write_dummy_png(&p, 64, 36);
        }
        // Non-PNG file must be ignored
        std::fs::write(dir.path().join("notes.txt"), b"ignore me").unwrap();

        // Future timestamp filters out older files
        let future = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 3600;
        let none = select_session_screenshots_for_zip(dir.path(), Some(future), 5, 25 * 1024 * 1024);
        assert!(none.is_empty());

        // Current session keeps at most MAX_ZIP_SCREENSHOTS (5), newest first
        let selected = select_session_screenshots_for_zip(
            dir.path(),
            Some(0),
            MAX_ZIP_SCREENSHOTS,
            MAX_ZIP_SCREENSHOTS_BYTES,
        );
        assert_eq!(selected.len(), 5);
        assert_eq!(selected[0].name, "minivi-shot-20261202-160007.png");
        assert_eq!(selected[4].name, "minivi-shot-20261202-160003.png");
        assert_eq!(selected[0].width, 64);
        assert_eq!(selected[0].height, 36);

        // Size cap strictly limits cumulative bundled bytes
        let single_size = selected[0].size_bytes;
        let capped = select_session_screenshots_for_zip(
            dir.path(),
            Some(0),
            MAX_ZIP_SCREENSHOTS,
            single_size * 2 + 10,
        );
        assert_eq!(capped.len(), 2);
        assert!(capped.iter().map(|s| s.size_bytes).sum::<u64>() <= single_size * 2 + 10);
    }

    #[tokio::test]
    async fn wait_for_native_screenshot_detects_delayed_native_png_and_waits_for_iend() {
        let dir = tempfile::tempdir().unwrap();
        let before = snapshot_native_png_names(dir.path());
        let native_path = dir.path().join("minivi-20261203-032000.png");
        let native_path_writer = native_path.clone();

        tokio::spawn(async move {
            // Simulate MiniVI.exe creating the file with valid IHDR before flushing full IDAT+IEND
            tokio::time::sleep(Duration::from_millis(250)).await;
            let mut partial = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
            partial.extend_from_slice(&13u32.to_be_bytes());
            partial.extend_from_slice(b"IHDR");
            partial.extend_from_slice(&3840u32.to_be_bytes());
            partial.extend_from_slice(&2160u32.to_be_bytes());
            partial.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
            std::fs::write(&native_path_writer, &partial).unwrap();

            // Simulate 4K PNG flush finishing at ~650 ms (beyond old 250 ms single sleep)
            tokio::time::sleep(Duration::from_millis(400)).await;
            write_dummy_png(&native_path_writer, 64, 36);
        });

        let found = wait_for_native_screenshot(
            dir.path(),
            &before,
            Duration::from_millis(NATIVE_CAPTURE_MAX_WAIT_MS),
            Duration::from_millis(50),
        )
        .await
        .expect("should detect delayed native PNG within 2000 ms window");

        assert_eq!(found.name, "minivi-20261203-032000.png");
        assert_eq!(found.width, 64);
        assert_eq!(found.height, 36);
        assert!(has_png_iend_trailer(&native_path));
    }

    #[tokio::test]
    async fn wait_for_native_screenshot_ignores_minivi_shot_and_times_out_when_absent() {
        let dir = tempfile::tempdir().unwrap();
        let before = snapshot_native_png_names(dir.path());
        // Launcher fallback filenames must never be treated as native backbuffer shots
        write_dummy_png(&dir.path().join("minivi-shot-20261203-032001.png"), 64, 36);

        let found = wait_for_native_screenshot(
            dir.path(),
            &before,
            Duration::from_millis(180),
            Duration::from_millis(40),
        )
        .await;
        assert!(found.is_none());
    }

    #[test]
    fn detects_and_crops_125_percent_dpi_black_l_border_without_affecting_full_frames() {
        // Simulates a 125% DPI PrintWindow bug scaled down 10x: 256x144 canvas where only top-left
        // 205x115 (~1/1.25 = 0.80) contains rendered pixels and right/bottom margins are #000000.
        let w = 256u32;
        let h = 144u32;
        let cw = 205u32;
        let ch = 115u32;
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for y in 0..ch {
            for x in 0..cw {
                let idx = ((y * w + x) * 4) as usize;
                bgra[idx] = 40; // B
                bgra[idx + 1] = 120; // G
                bgra[idx + 2] = 200; // R
                bgra[idx + 3] = 255;
            }
        }
        assert_eq!(detect_dpi_black_border_content_size(&bgra, w, h), Some((cw, ch)));

        let cropped = bgra_to_rgb_cropped(&bgra, w, cw, ch);
        assert_eq!(cropped.len(), (cw * ch * 3) as usize);
        assert_eq!(&cropped[0..3], &[200, 120, 40]); // BGR -> RGB

        // A full-frame screenshot (pixels reaching the edges) must NOT be cropped.
        let full_bgra = vec![90u8; (w * h * 4) as usize];
        assert_eq!(detect_dpi_black_border_content_size(&full_bgra, w, h), None);

        // Ultrawide letterbox (only bottom black bar, no matching right black bar) must NOT be cropped.
        let mut letterbox = vec![0u8; (w * h * 4) as usize];
        for y in 0..100 {
            for x in 0..w {
                let idx = ((y * w + x) * 4) as usize;
                letterbox[idx] = 80;
            }
        }
        assert_eq!(detect_dpi_black_border_content_size(&letterbox, w, h), None);
    }
}
