# MiniVI Launcher

A lightweight, beginner-friendly Windows desktop launcher for `Androtim/MiniVI` built with **Tauri v2**, **Rust**, and **React/TypeScript**.

Designed so everyday testers can build updates locally from source, launch with hardware-detected defaults, run preflight/SDK helpers, and export clean, privacy-sanitized bug reports in one click — without opening a terminal or hunting for log files.

## Features

- **Play & Local PC Source Builder**
  - Prominent **Play** button with active build switcher and live status indicator (*Ready / Preloading / Running / Exited with error*).
  - **Source-Only Updates:** Checks latest commits on `Androtim/MiniVI`, clones/pulls source into `%LOCALAPPDATA%\minivi-launcher\source\MiniVI`, and compiles `victory.exe` directly on the user's PC (never relies on hosted GitHub binary releases).
  - **Local Build Support:** Pick any already-compiled local `victory.exe` (or test stub) and track its SHA-256 fingerprint.
  - **Detected Rig Strip:** Reads actual GPU name, vendor, dedicated VRAM tier, system RAM, CPU threads, and exact Windows version via Windows DXGI and system APIs.
- **Guided First-Time Setup & Preflight Check**
  - Read-only title folder picker verifying `game_scarlett_master.exe` without ever copying or modifying title files.
  - Checks `%LOCALAPPDATA%\victory` and nearby runtime DLLs with plain-English missing/corrupt diagnosis.
  - One-click buttons wrapping built-in `victory.exe` helpers: `preload`, `get-dlss`, `get-fsr`, `get-d3d12`, and optional `get-mfg` (RTX 20/30).
- **Smart Auto-Settings**
  - Automatically recommends defaults based on GPU vendor (NVIDIA / AMD / Intel) and VRAM tier (`<= 8 GB`, `10–12 GB`, `16 GB+`) without forcing 8 GB compromises onto 16 GB cards.
  - Plain-English controls for Console Profile (`Series S` / `Series X`), Resolution/Preset, Upscaler (`DLSS` / `FSR` / `Off`), Frame Generation (`Off` / `Auto` / `2x–4x`), Ray Tracing, Fullscreen, `F3` Stats Overlay, FPS cap, and collapsible advanced `VICTORY_*` overrides.
- **Logs & One-Click Sanitized Bug Reports**
  - Captures live session stdout/stderr and reads newest logs under `%LOCALAPPDATA%\victory\logs`.
  - Searchable log viewer with plain-English error diagnosis (GPU reset/out-of-VRAM, missing/corrupt DLL, D3D12 Agility SDK mismatch, crashes) and FPS summary extraction.
  - **Automatic Privacy & Neutrality Sanitizer:** Strips Windows usernames (`C:\Users\<name>` -> `<USER>`), computer names, email addresses, personal folders, and your title dump folder name (`<TITLE_DIR>`) before export.
  - **3 One-Click Share Actions:** Export sanitized `.zip` bundle (revealed in Explorer), Copy Markdown summary, or open a pre-filled title-neutral GitHub issue on `Androtim/MiniVI`.

## Development & Building Locally

### Prerequisites
- [Node.js](https://nodejs.org/) (v20+)
- [Rust](https://rustup.rs/) + C/C++ build tools (Visual Studio Build Tools with C++ workload, or MSYS2 MinGW64 + `x86_64-pc-windows-gnu`)
- [Git for Windows](https://git-scm.com/download/win)

### Commands

```powershell
# Install frontend dependencies
npm install

# Run Rust backend unit tests (uses safe mock stub, never real victory.exe)
cd src-tauri
cargo test

# Build frontend + standalone Windows Tauri executable
npm run build
npx tauri build
```

### Safe Testing Without Launching Real `victory.exe`

Use `scripts\mock-victory.bat` as a local build inside the launcher to test launching, live log streaming, shader preload progress, simulated crash detection (`MOCK_VICTORY_FAIL=1`), and `.zip` report bundling safely.
