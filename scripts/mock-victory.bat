@echo off
setlocal

REM Mock victory.exe stub for safe launcher testing (never touches real victory.exe).
REM Supports subcommands: play, preload, get-dlss, get-fsr, get-d3d12, get-mfg, shader-model, --version

set "SUBCMD=%~1"
if "%SUBCMD%"=="" set "SUBCMD=play"

if /I "%SUBCMD%"=="--version" goto :cmd_version
if /I "%SUBCMD%"=="shader-model" goto :cmd_shader_model
if /I "%SUBCMD%"=="preload" goto :cmd_preload
if /I "%SUBCMD%"=="get-dlss" goto :cmd_dlss
if /I "%SUBCMD%"=="get-fsr" goto :cmd_fsr
if /I "%SUBCMD%"=="get-d3d12" goto :cmd_d3d12
if /I "%SUBCMD%"=="get-mfg" goto :cmd_mfg
if /I "%SUBCMD%"=="play" goto :cmd_play

echo [mock] Unknown subcommand: %SUBCMD% 1>&2
exit /b 2

:cmd_version
echo victory 0.0.0-mock
exit /b 0

:cmd_shader_model
echo 6.6
exit /b 0

:cmd_preload
echo Preloading shaders for %~2 ...
echo [preload] Translating shaders: 120/480 (25%%)
echo [preload] Translating shaders: 360/480 (75%%)
echo [preload] Warming pipeline library: 480/480 (100%%)
echo Shaders preloaded in 0.1 min.
exit /b 0

:cmd_dlss
echo [mock] Fetching NVIDIA Streamline SDK...
echo [mock] Installed sl.interposer.dll
exit /b 0

:cmd_fsr
echo [mock] Fetching AMD FidelityFX FSR 3 SDK...
echo [mock] Installed amd_fidelityfx_loader_dx12.dll
exit /b 0

:cmd_d3d12
echo [mock] Fetching Microsoft D3D12 Agility SDK...
echo [mock] Installed D3D12\D3D12Core.dll
exit /b 0

:cmd_mfg
echo [mock] Fetching MFG Unlocker...
echo [mock] Installed MFGUnlocker.dll
exit /b 0

:cmd_play
echo [mock] MiniVI stub starting with args: %*
echo [mock] Adapter: Mock GPU (16384 MiB)
echo [mock] Frame 1: 62.4 fps (16.0 ms)
if "%MOCK_VICTORY_FAIL%"=="1" goto :cmd_play_fail
echo [mock] Frame 60: 71.8 fps (13.9 ms)
echo [mock] Clean shutdown.
exit /b 0

:cmd_play_fail
echo [error] DXGI_ERROR_DEVICE_REMOVED: simulated out-of-VRAM crash 1>&2
exit /b 1
