#!/bin/sh
# Mock victory.exe stub for safe launcher testing on Linux (never touches real victory.exe).
# Supports subcommands: play, preload, get-dlss, get-fsr, get-d3d12, get-mfg, shader-model, --version

case "${1:-play}" in
  --version) echo "victory 0.0.0-mock" ;;
  shader-model) echo "6.6" ;;
  preload)
    echo "Preloading shaders for $2 ..."
    echo "[preload] Translating shaders: 120/480 (25%)"
    echo "[preload] Translating shaders: 360/480 (75%)"
    echo "[preload] Warming pipeline library: 480/480 (100%)"
    echo "Shaders preloaded in 0.1 min."
    ;;
  get-dlss)
    echo "[mock] Fetching NVIDIA Streamline SDK..."
    echo "[mock] Installed sl.interposer.dll"
    ;;
  get-fsr)
    echo "[mock] Fetching AMD FidelityFX FSR 3 SDK..."
    echo "[mock] Installed amd_fidelityfx_loader_dx12.dll"
    ;;
  get-d3d12)
    echo "[mock] Fetching Microsoft D3D12 Agility SDK..."
    printf '%s\n' '[mock] Installed D3D12\D3D12Core.dll'
    ;;
  get-mfg)
    echo "[mock] Fetching MFG Unlocker..."
    echo "[mock] Installed MFGUnlocker.dll"
    ;;
  play)
    echo "[mock] MiniVI stub starting with args: $*"
    echo "[mock] Adapter: Mock GPU (16384 MiB)"
    echo "[mock] Frame 1: 62.4 fps (16.0 ms)"
    if [ "$MOCK_VICTORY_FAIL" = "1" ]; then
      echo "[error] DXGI_ERROR_DEVICE_REMOVED: simulated out-of-VRAM crash" >&2
      exit 1
    fi
    echo "[mock] Frame 60: 71.8 fps (13.9 ms)"
    echo "[mock] Clean shutdown."
    ;;
  *)
    echo "[mock] Unknown subcommand: $1" >&2
    exit 2
    ;;
esac
