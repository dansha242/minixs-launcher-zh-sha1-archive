# MiniVI Launcher

A lightweight, beginner-friendly Windows desktop launcher for `Androtim/MiniVI` built with **Tauri v2**, **Rust**, and **React/TypeScript**.

Designed so everyday users can download a ready-to-run launcher from GitHub Releases, compile `Androtim/MiniVI` locally on their PC from source, launch with hardware-detected defaults, and export clean privacy-sanitized bug reports in one click — while giving testers full profile, debug, and logging controls.

## Features

- **Play & Local PC Source Builder**
  - Prominent **Play** button with active build switcher, saved launch profile selector, and live status indicator (*Ready / Preloading / Running / Exited with error*).
  - **Source-Only MiniVI Builds:** Checks recent commits on `Androtim/MiniVI`, clones/pulls source into `%LOCALAPPDATA%\minivi-launcher\source\MiniVI`, auto-detects whether the runtime package/binary is named `minivi` or `victory`, and compiles locally on your PC (`release` or `diag` profile).
  - **Seamless Rename Alignment:** Supports both `minivi.exe` / `MiniVI.exe` and `victory.exe`, scans both `%LOCALAPPDATA%\minivi` and `%LOCALAPPDATA%\victory` for settings/SDKs/logs, and supports both `MINIVI_*` and `VICTORY_*` overrides.
  - **Detected Rig Strip:** Reads actual GPU adapter(s), vendor, dedicated VRAM tier (`<= 8 GB`, `10–12 GB`, `16 GB+`), system RAM, CPU threads, and exact Windows build via Windows DXGI and system APIs.
  - **Launcher Self-Update Check:** Notifies users when a newer release of `MiniVI Launcher` is published on `Androtim/MiniVI-Launcher`.
- **Guided First-Time Setup & Preflight Check**
  - Read-only title folder picker verifying `game_scarlett_master.exe` without ever copying or modifying title files.
  - Checks runtime home directories and DLLs with plain-English missing/corrupt PE header diagnosis.
  - One-click buttons wrapping built-in helpers: `preload`, `get-dlss`, `get-fsr`, `get-d3d12`, and optional `get-mfg` (RTX 20/30).
- **Smart Auto-Settings & Saved Tester Profiles**
  - Automatically recommends defaults based on GPU vendor and VRAM tier without forcing 8 GB compromises onto 16 GB cards.
  - Save, switch, and delete named profiles (e.g. *Auto-Detected Default*, *RT + Frame Gen Test*, *8 GB Compat Stress*).
  - Plain-English controls for Console Profile (`Series S` / `Series X`), Resolution/Preset, Upscaler (`DLSS` / `FSR` / `Off`), Frame Generation (`Off` / `Auto` / `2x–4x`), Ray Tracing, Fullscreen, `F3` Stats Overlay, Mouse & Keyboard, Skip Intro, and FPS cap.
  - **Tester Diagnostics:** D3D12 DRED crash breadcrumbs (`Off` / `Light` / `Full`), Log Verbosity (`Info` / `Debug` / `Trace`), DXGI GPU Adapter selector, custom `VICTORY_*` / `MINIVI_*` overrides, and copyable CLI command preview.
- **Logs & One-Click Sanitized Bug Reports**
  - Captures live session stdout/stderr and discovers newest logs across `%LOCALAPPDATA%\minivi\logs` and `%LOCALAPPDATA%\victory\logs`.
  - Line-numbered searchable log console with severity filter pills (`All`, `Errors`, `Warnings`, `FPS`), auto-scroll, plain-English error diagnosis, and FPS telemetry summary.
  - **Automatic Privacy & Neutrality Sanitizer:** Strips Windows usernames (`<USER>`), hostnames (`<PC>`), emails, personal paths, and your title dump folder name (`<TITLE_DIR>`) before export.
  - **3 One-Click Share Actions:** Export sanitized `.zip` bundle (revealed in Explorer), Copy Markdown summary, or open a pre-filled title-neutral GitHub issue on `Androtim/MiniVI`.

## Releases (For Users)

Prebuilt Windows releases of **MiniVI Launcher** itself (portable `.exe` and NSIS installer) are built automatically via `.github/workflows/release.yml` when tagging a release (`git tag v0.1.0 && git push origin v0.1.0`).

> **Important:** GitHub Releases only distribute **MiniVI Launcher**. The `Androtim/MiniVI` runtime itself is always compiled locally from source on the user's PC.

## Building From Source (Developers)

### Prerequisites
- [Node.js](https://nodejs.org/) (v20+)
- [Rust](https://rustup.rs/) + C/C++ build tools (Visual Studio Build Tools with C++ workload, or MSYS2 MinGW64 + `x86_64-pc-windows-gnu`)
- [Git for Windows](https://git-scm.com/download/win)

```powershell
npm install
cd src-tauri
cargo test
cd ..
npm run build
npx tauri build
```

### Safe Testing Without Launching Real Runtime

Select `scripts\mock-victory.bat` as a local build to test launching, live log streaming, shader preload progress, simulated crash detection (`MOCK_VICTORY_FAIL=1`), and `.zip` report bundling safely.
