# MiniXS Launcher

## MiniXS 启动器中文版

本仓库是 [`Androtim/MiniXS-Launcher`](https://github.com/Androtim/MiniXS-Launcher)
的自动同步中文发行版。

- 下载最新中文安装器或便携版：<https://github.com/dansha242/minixs-launcher-zh/releases/latest>
- 启动器内“检查更新”已指向本仓库，点击更新会下载中文安装包。
- GitHub Actions 每 6 小时检查一次官方稳定版，也可在 Actions 页面手动运行。
- 中文版本格式为 `X.Y.Z-zh.N`，例如 `0.2.17-zh.1`。
- 新增静态 UI 文案使用翻译记忆和 GitHub Models 补齐；QA 用户内容、历史日志、技术标识和文件路径保持原文。
- 如果上游改动产生合并冲突或翻译校验失败，发布流程会停止，不会发布半中文版本。

首次使用请手动安装一次中文版；后续版本可在启动器内更新。

## Upstream Overview

A lightweight, beginner-friendly Windows & Linux (Beta) desktop launcher for [`Androtim/MiniXS`](https://github.com/Androtim/MiniXS) built with **Tauri v2**, **Rust**, and **React/TypeScript**.

Everyday players and testers can install verified `v*` GitHub Releases (`MiniXS.exe` on v2.0.0+ with full backward compatibility for legacy `MiniVI.exe` builds), launch with smart hardware-detected defaults, run one-click SDK & shader warmup helpers, benchmark on **PortWatch Lab**, and export clean privacy-sanitized bug reports in one click.

## Features

- **Play & Built-In `MiniXS.exe` Updater**
  - **GitHub Releases (`Androtim/MiniXS`, tags `v*`):** Downloads `MiniXS.exe` (v2.0.0+) or `MiniVI.exe` (legacy v1 builds) and strictly verifies its SHA-256 digest against the accompanying `.sha256` checksum asset before activating.
  - **Source Builder & Local Exe Support:** Optionally clone/pull and compile locally from source, or pick any existing local executable without modifying your files.
  - **Seamless Self-Updater & Live Advisories:** One-click SHA-256-verified Windows installer (`%LOCALAPPDATA%\MiniXS Launcher\`) and portable updates, automatic migration from legacy `MiniVI Launcher` installs, plus zero-update remote build advisories (`advisories.json`).
  - **Persistent Hardware Status Bar:** Real-time DXGI GPU adapter, dedicated VRAM tier (`<= 8 GB`, `10–12 GB`, `16 GB+`), system RAM, logical cores, Windows build, and DirectX 12 Feature Level 12_2 / Mesh Shaders compatibility check.
- **Guided Setup & Preflight Check**
  - Strictly read-only game folder/executable picker (auto-detecting from `MicrosoftGame.config` and validating that required subfolders such as `data\` remain intact) without ever copying or modifying title files.
  - Preserves existing shared saves, shader caches, settings, and SDK directories (`%LOCALAPPDATA%\victory` and `%LOCALAPPDATA%\larp`).
  - Auto-provisions DirectX 12 Agility SDK `1.620+` for MiniXS v2.0.0+ builds, flags outdated Agility SDKs (`< 1.620`), provides a 1-click Administrator **NVIDIA Shader Heap Fix (2048 MB)** (`nv-profile --mb 2048`), and wraps `get-dlss`, `get-fsr`, `get-d3d12`, `get-mfg`, and shader warmup helpers.
- **Smart Auto-Settings & Profiles**
  - Automatically recommends tuned defaults for NVIDIA, AMD RDNA 2/3/4, and Intel Arc GPUs across VRAM tiers (including DXR 1.1 Hardware Ray Tracing on v2.0.0+ for 8 GB+ RT GPUs).
  - Manage built-in (`Auto-Detected Default`, `PortWatch Lab Report`, `PortWatch Lab Report (RT On)`) and custom profiles with clean per-launch flags: Console Profile (Series X / Series S), Resolution, DLSS/FSR, Frame Generation, 3-way Ray Tracing (`Off` / `Software RT` / `Hardware RT`), HDR10 (`LARP_HDR=1`), FPS cap, GPU Adapter selection, custom cache/save paths, and collapsible Advanced Controls (`LARP_PRELOAD_THREADS`, DRED, log verbosity, and `VICTORY_*` / `LARP_*` / `MINIVI_*` overrides).
- **PortWatch Lab Runs & PresentMon Integration**
  - One-click **Enable Silent PresentMon Capture (one-time)** adds your Windows account to `Performance Log Users` so Lab Runs capture clean frame-time CSVs without running the launcher as Administrator (with `F9` in-world toggle and CapFrameX `.json` support).
  - Built-in `< 300 frames` / `< 60s` capture guard prevents accidentally submitting empty or incomplete CSVs, paired with a 1:1 PortWatch Lab report sheet, 1-click field copy, and DPI-aware `F12` 4K screenshot evidence capture.
- **Run Analytics, Logs & Privacy-First Diagnostics**
  - Interactive FPS, frame-time, VRAM, and RAM charts with side-by-side Run Compare across `minixs-play-*.log`, `minivi-play-*.log`, and `victory-play-*.log`.
  - Full-viewport line-numbered console with plain-English crash/error diagnostics, automatic privacy & title-neutrality sanitization (`<USER>`, `<PC>`, `<TITLE_DIR>`), `.zip` report bundling, pre-filled GitHub issue links, optional QA & Feedback hub (`https://api.minixs.dev`), and strictly opt-in zero-PII presence/telemetry.

## Building From Source

```powershell
npm install
cd src-tauri
cargo test
cd ..
npm run build
npx tauri build
```

## Linux

Linux support is a **beta**, tested on one machine (CachyOS, AMD RX 6600).

The launcher runs natively on x86_64 Linux and starts `MiniXS.exe` through Wine, umu-run or Proton. It does not install any of them.

**With Proton** (easiest): install Proton Experimental through Steam. Without `umu-run`, the launcher uses it by itself; to choose a version, open **Settings → Linux runner**, pick it under *Installed Wine & Proton*, leave the prefix blank and save. The launcher creates the prefix when you first press Play.

**With Wine or umu-run:** set up a prefix that already works first (for plain Wine that includes DXVK and vkd3d-proton), then pick it in the same place.

Build dependencies (Debian/Ubuntu names; use your distribution's equivalents), plus Rust stable and Node 22:

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev patchelf build-essential pkg-config libssl-dev
npm ci
npx tauri build   # AppImage and deb in src-tauri/target/release/bundle/
```

Restart the launcher after changing the runner or prefix, so saves, logs and mods are read from the right place.

The first time you press Play the launcher downloads two things the game needs and cannot fetch under Wine: AMD FSR (from AMD's repository; without it the 3D world is black) and Microsoft's `d3dcompiler_47.dll` (from Mozilla's repository; placed next to `MiniXS.exe`). Both are checked against pinned checksums.

If the picture looks soft with FSR, add `LARP_UPSCALER_SCALE=0.6667` under the runner's environment to render at a higher resolution.

Known issue: on an AMD RX 6600 with stock Proton Experimental, the player character's face can be badly distorted (mouth stuck open, teeth through the skin). Other characters looked normal. A custom Wine runner with a patched Mesa driver and vkd3d-proton did not show it; which of those parts makes the difference has not been tested.

Not available on Linux: PresentMon capture, the F9/F12 launcher hotkeys, the NVIDIA shader heap fix, launcher self-update (download new releases manually) and building MiniXS from source.

To test without the game, pick `scripts/mock-victory.sh` as the local executable.

## Safe Testing

Select `scripts\mock-victory.bat` via **Local Exe** to test launching, live log streaming, shader warmup, simulated crashes (`MOCK_VICTORY_FAIL=1`), and `.zip` report bundling safely.

## Credits & Upstream Projects

MiniXS Launcher is an open-source companion desktop app for [`Androtim/MiniXS`](https://github.com/Androtim/MiniXS) (GPL-3.0-or-later), which builds on the broader open-source compatibility community — including [`larpcity/larp`](https://github.com/larpcity/larp) (formerly `gamingwithhomie/larp`), `CNF` / `Darner`, [`CaullenOmdahl/Boxon`](https://github.com/CaullenOmdahl/Boxon), [`iceboerg00/larp-amd`](https://github.com/iceboerg00/larp-amd), [`RicerBoy/DropItLikeItsHot`](https://github.com/RicerBoy/DropItLikeItsHot), [`wizard369op/wizardslop`](https://github.com/wizard369op/wizardslop), [`hawttawtyprincess/CNF-KittyGasm`](https://github.com/hawttawtyprincess/CNF-KittyGasm), [`JustNowaa/JustCity`](https://github.com/JustNowaa/JustCity), [`Tim-van-Oudheusden/VIctory-xmem-RDNA3`](https://github.com/Tim-van-Oudheusden/VIctory-xmem-RDNA3), [`ReTerryDavis/ReVIctory`](https://github.com/ReTerryDavis/ReVIctory), [`lobomfz/VIctory-xmem`](https://github.com/lobomfz/VIctory-xmem), [`Zelbrad/VIda-LARP`](https://github.com/Zelbrad/VIda-LARP), and community contributors (see [`Androtim/MiniXS/NOTICE`](https://github.com/Androtim/MiniXS/blob/v2.1/NOTICE) for full commit-by-commit attributions).

Built with [Tauri v2](https://tauri.app/), [React](https://react.dev/), [Rust](https://www.rust-lang.org/), and optional [Intel PresentMon](https://github.com/GameTechDev/PresentMon) integration for [PortWatch Lab](https://portwatch-vi.xyz/) benchmarking.

Special thanks to **[Kelvaroq](https://kelvaroq.eu)** for inspiring the crowdsourced shader/pipeline hash catalogue feature introduced in `v0.2.12`, to **Arthur (`@arthurvanl`)** for building native Linux (Beta) Wine & Proton support, and to **KittyCat** for professional UX review & Play-tab/notification usability feedback.

## Non-Commercial & Rights-Holder Notice

MiniXS Launcher (`Androtim/MiniXS-Launcher`) is a strictly non-commercial, open-source companion launcher (no donations, ads, or paid access) containing zero proprietary game files, binaries, assets, or decryption keys. If any rights holder has concerns or requests removal of any material, please contact minivi.landmine288@passmail.com and we will comply promptly and without dispute.
