# MiniVI Launcher

A lightweight, beginner-friendly Windows desktop launcher for `Androtim/MiniVI` built with **Tauri v2**, **Rust**, and **React/TypeScript**.

Aligned with the `MiniVI.exe` contract (`Androtim/MiniVI` PR #286): everyday testers can install verified `v*` GitHub Releases (or compile locally from source), launch with smart hardware-detected defaults, run built-in SDK/preload helpers, and export clean privacy-sanitized bug reports in one click.

## Features

- **Play & Built-In `MiniVI.exe` Updater**
  - Defaults to `MiniVI.exe` (keeping `victory.exe` only as a fallback for older local builds).
  - **GitHub Releases (`Androtim/MiniVI`, tags `v*`):** Downloads `MiniVI.exe` and strictly verifies its SHA-256 digest against the accompanying `MiniVI.exe.sha256` asset before activating.
  - **Source Builder & Local Exe Support:** Optionally clone/pull and compile `MiniVI.exe` locally from source, or pick any existing local executable.
  - **Persistent Hardware Status Bar:** Real-time DXGI GPU adapter, dedicated VRAM tier (`<= 8 GB`, `10–12 GB`, `16 GB+`), system RAM, logical cores, and Windows build readout.
- **Guided Setup & Preflight Check**
  - Read-only title folder/executable picker (auto-detecting from `MicrosoftGame.config` or any non-`MiniVI.exe` `.exe`) without ever copying or modifying title files.
  - Uses `%LOCALAPPDATA%\victory` as the shared cache, saves, settings, and SDK directory.
  - One-click wrappers around `MiniVI.exe preload`, `MiniVI.exe get-dlss`, `MiniVI.exe get-fsr`, `MiniVI.exe get-d3d12`, and optional `MiniVI.exe get-mfg`.
- **Smart Auto-Settings & Tester Profiles**
  - Automatically recommends defaults for NVIDIA / AMD / Intel GPUs and VRAM tiers without forcing 8 GB compromises onto 16 GB cards.
  - Save, switch, and delete named profiles; supports `MiniVI.exe play` flags including `--series-s`, `--res 1440|1080to1440|4k`, `--dlss`, `--framegen`, `--fg-type`, `--fps`, plus D3D12 DRED breadcrumbs, log verbosity, GPU adapter selection, and custom `VICTORY_*` / `MINIVI_*` overrides.
- **Console, Logs & One-Click Sanitized Bug Reports**
  - Captures live session output and discovers `minivi-play-*.log` first inside `%LOCALAPPDATA%\victory` (with legacy `victory-play-*.log` as fallback).
  - Full-viewport line-numbered console with severity/FPS filters, plain-English error diagnosis, automatic privacy & title-neutrality sanitization (`<USER>`, `<PC>`, `<TITLE_DIR>`), `.zip` report bundling, Markdown summary copy, and pre-filled GitHub issue links.

## Building From Source

```powershell
npm install
cd src-tauri
cargo test
cd ..
npm run build
npx tauri build
```

## Safe Testing

Select `scripts\mock-victory.bat` via **Local Exe** to test launching, live log streaming, shader preload, simulated crashes (`MOCK_VICTORY_FAIL=1`), and `.zip` report bundling safely.

## Non-Commercial & Rights-Holder Notice

MiniVI-Launcher is a strictly non-commercial, open-source companion launcher (no donations, ads, or paid access) containing zero proprietary game files, binaries, assets, or decryption keys. If any rights holder has concerns or requests removal of any material, please contact minivi.landmine288@passmail.com and we will comply promptly and without dispute.
