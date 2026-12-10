import { AlertTriangle, X } from "lucide-react";

import {
  PreloadProgressBar,
  ShaderCompileWaitNotice,
  isShaderWorkActiveInLogs,
} from "./PreloadProgressBar";
import { resolveSelectedGpu } from "../utils/memoryEstimate";
import type {
  CheckStatus,
  HardwareInfo,
  LauncherConfig,
  PreflightReport,
  PreloadProgressPayload,
  ProcessLogLine,
  ProcessStatusPayload,
} from "../types/launcher";

interface SetupViewProps {
  isWindows: boolean;
  victoryHomePath: string;
  hardware: HardwareInfo;
  config: LauncherConfig;
  preflight: PreflightReport;
  processStatus: ProcessStatusPayload;
  preloadProgress: PreloadProgressPayload | null;
  sessionLogs: ProcessLogLine[];
  sdkRestartNotice?: string | null;
  onDismissSdkRestartNotice?: () => void;
  gameFolderError: string | null;
  onDismissGameFolderError: () => void;
  onPickTitleDir: () => void;
  onPickTitleExe: () => void;
  onRefreshPreflight: () => void;
  onRunHelper: (action: string) => void;
  onSkipWarmup: () => void;
  onStopProcess: () => void;
}

function statusDotClass(status: CheckStatus): string {
  switch (status) {
    case "ok":
      return "ok";
    case "warning":
      return "warn";
    case "missing":
    case "corrupt":
      return "err";
    default:
      return "";
  }
}

function helperLabel(action: string, status: CheckStatus, summary?: string): string {
  switch (action) {
    case "preload":
      return "Warm Shaders (~4 min)";
    case "get-dlss":
      return status === "ok" ? "Reinstall" : status === "corrupt" ? "Repair" : "Install DLSS";
    case "get-fsr":
      return status === "ok"
        ? "Reinstall"
        : status === "corrupt"
        ? "Repair"
        : "Install FidelityFX SDK";
    case "get-d3d12":
      if (status === "ok") return "Reinstall";
      if (status === "corrupt") return "Repair";
      if (status === "warning" || summary?.includes("1.620+")) return "Update (1.620+)";
      return "Install D3D12";
    case "get-mfg":
      return "Install MFG";
    case "nv-profile":
      return status === "ok" ? "Re-apply (Admin)" : "Shader Heap Fix (Admin)";
    case "nv-profile-remove":
      return "Revert";
    default:
      return action;
  }
}

export function SetupView({
  isWindows,
  victoryHomePath,
  hardware,
  config,
  preflight,
  processStatus,
  preloadProgress,
  sessionLogs,
  sdkRestartNotice = null,
  onDismissSdkRestartNotice,
  gameFolderError,
  onDismissGameFolderError,
  onPickTitleDir,
  onPickTitleExe,
  onRefreshPreflight,
  onRunHelper,
  onSkipWarmup,
  onStopProcess,
}: SetupViewProps) {
  const isBusy =
    processStatus.phase === "running" ||
    processStatus.phase === "preloading" ||
    processStatus.phase === "helper_running";

  const selectedGpu = resolveSelectedGpu(hardware, config.launch_settings.gpu_adapter);
  const recentLogs = sessionLogs.slice(-30);
  const titleDirItem = preflight.items.find((i) => i.id === "title_dir");
  const titleDirCorrupt = titleDirItem?.status === "corrupt";

  return (
    <div className="view-pad">
      <div className="view-head">
        <div>
          <h1 className="view-title">Setup &amp; Preflight</h1>
          <p className="view-sub">
            Verify your game folder read-only and install optional runtime components.
          </p>
        </div>
        <div style={{ display: "flex", gap: 8 }}>
          {isBusy && (
            <button type="button" className="btn" onClick={onStopProcess}>
              Stop Task
            </button>
          )}
          <button type="button" className="btn" onClick={onRefreshPreflight}>
            Recheck
          </button>
        </div>
      </div>

      {/* Game Folder / Executable */}
      <section className="section-block">
        <div className="section-heading">
          <span>Game Folder</span>
          <span
            style={{
              color: preflight.title_dir_valid
                ? "var(--ok)"
                : titleDirCorrupt
                ? "var(--err)"
                : "var(--warn)",
            }}
          >
            {preflight.title_dir_valid
              ? "Verified"
              : titleDirCorrupt
              ? "Invalid folder layout"
              : "Not selected"}
          </span>
        </div>
        <div style={{ display: "flex", gap: 8 }}>
          <input
            type="text"
            readOnly
            className="input mono"
            style={{ flex: 1 }}
            value={config.title_exe ?? config.title_dir ?? "No game folder or executable selected"}
          />
          <button type="button" className="btn btn-primary" onClick={onPickTitleDir}>
            Browse Game Folder...
          </button>
          <button
            type="button"
            className="btn"
            onClick={onPickTitleExe}
            title="Select your Xbox/GDK game .exe directly (NOT MiniXS.exe or MiniVI.exe)"
          >
            Pick Game .exe...
          </button>
        </div>
        <span className="flat-row-sub">
          Select the folder containing a clean, unmodified{" "}
          <span className="mono">game_scarlett_master.exe</span> (with{" "}
          <span className="mono">MicrosoftGame.config</span> and its intact{" "}
          <span className="mono">data\</span> subfolder) &mdash; picking a parent folder automatically
          scans up to 2 subfolders deep. Do NOT pick <span className="mono">AmericasLauncher.exe</span>,{" "}
          <span className="mono">MiniXS.exe</span>, or this launcher.
        </span>
        {titleDirCorrupt && titleDirItem && (
          <div className="game-folder-error" role="alert">
            <AlertTriangle size={15} strokeWidth={1.75} />
            <span style={{ flex: 1 }}>
              <strong>{titleDirItem.summary}:</strong> {titleDirItem.detail}
            </span>
          </div>
        )}
        {gameFolderError && (
          <div className="game-folder-error" role="alert">
            <AlertTriangle size={15} strokeWidth={1.75} />
            <span style={{ flex: 1 }}>{gameFolderError}</span>
            <button
              type="button"
              className="icon-btn"
              onClick={onDismissGameFolderError}
              title="Dismiss error"
              aria-label="Dismiss error"
            >
              <X size={13} strokeWidth={1.75} />
            </button>
          </div>
        )}
      </section>

      {/* Runtime Dependencies Table */}
      <section className="section-block">
        <div className="section-heading">
          <span>Runtime Dependencies &amp; Cache</span>
          <span className="mono" style={{ fontWeight: 400 }}>
            {isWindows ? "%LOCALAPPDATA%\\victory" : victoryHomePath}
          </span>
        </div>

        <div className="flat-list">
          {preflight.items.map((item) => (
            <div key={item.id} className="flat-row" style={{ padding: "11px 2px" }}>
              <div style={{ display: "flex", alignItems: "flex-start", gap: 10, minWidth: 0 }}>
                <span
                  className={`dot ${statusDotClass(item.status)}`}
                  style={{ marginTop: 6 }}
                />
                <div className="flat-row-main">
                  <span className="flat-row-title">{item.label}</span>
                  <span className="flat-row-sub" style={{ color: "var(--text-primary)" }}>
                    {item.summary}
                  </span>
                  <span className="flat-row-sub">{item.detail}</span>
                </div>
              </div>

              {item.helper_action && (
                <div style={{ display: "flex", gap: 6, alignItems: "center", flexShrink: 0 }}>
                  <button
                    type="button"
                    className={
                      item.status === "warning" ||
                      item.status === "corrupt" ||
                      item.status === "missing"
                        ? "btn btn-primary"
                        : "btn"
                    }
                    disabled={
                      isBusy ||
                      !preflight.build_valid ||
                      (item.helper_action === "preload" && !preflight.title_dir_valid)
                    }
                    onClick={() => onRunHelper(item.helper_action!)}
                  >
                    {helperLabel(item.helper_action, item.status, item.summary)}
                  </button>
                  {item.helper_action === "nv-profile" && (
                    <button
                      type="button"
                      className="btn"
                      disabled={isBusy || !preflight.build_valid}
                      title="Revert NVIDIA Shader Heap profile via Administrator UAC (nv-profile --remove)"
                      onClick={() => onRunHelper("nv-profile-remove")}
                    >
                      Revert
                    </button>
                  )}
                </div>
              )}
            </div>
          ))}

          {selectedGpu.vendor === "nvidia" && (
            <div className="flat-row" style={{ padding: "11px 2px" }}>
              <div style={{ display: "flex", alignItems: "flex-start", gap: 10 }}>
                <span
                  className={`dot ${preflight.mfg_unlocker_installed ? "ok" : ""}`}
                  style={{ marginTop: 6 }}
                />
                <div className="flat-row-main">
                  <span className="flat-row-title">MFG Unlocker (Optional, RTX 20 / 30 / 40)</span>
                  <span className="flat-row-sub" style={{ color: "var(--text-primary)" }}>
                    {preflight.mfg_unlocker_installed
                      ? "Installed (MFGUnlocker.dll verified)"
                      : "Not installed (optional)"}
                  </span>
                  <span className="flat-row-sub">
                    Unlocks NVIDIA Streamline Multi-Frame Generation (2x&ndash;4x) on RTX 20/30/40
                    cards. Enable in Settings &rarr; Frame Generation.
                  </span>
                </div>
              </div>
              <button
                type="button"
                className="btn"
                disabled={isBusy || !preflight.build_valid}
                onClick={() => onRunHelper("get-mfg")}
              >
                {preflight.mfg_unlocker_installed ? "Reinstall" : "Install MFG"}
              </button>
            </div>
          )}
        </div>

        {sdkRestartNotice && (
          <div
            className="notice-strip"
            role="status"
            style={{
              marginTop: 10,
              justifyContent: "space-between",
              gap: 10,
              borderColor: "rgba(34, 197, 94, 0.45)",
              background: "rgba(34, 197, 94, 0.08)",
            }}
          >
            <span style={{ color: "var(--text-primary)", fontSize: 12.5 }}>
              <strong>{sdkRestartNotice}</strong>
            </span>
            {onDismissSdkRestartNotice && (
              <button
                type="button"
                className="icon-btn"
                onClick={onDismissSdkRestartNotice}
                title="Dismiss"
                aria-label="Dismiss SDK install confirmation"
              >
                <X size={13} />
              </button>
            )}
          </div>
        )}

        <div className="notice-strip" style={{ marginTop: 10 }}>
          <span>
            <strong>First launch tip:</strong> The very first launch (or after clearing shader
            cache) compiles GPU pipelines once (<strong className="shader-wait-accent">5&ndash;30 minutes</strong>);
            every launch after that starts in ~25 seconds.
          </span>
        </div>

        {preflight.mod_proxy_dlls.length > 0 && (
          <div className="notice-strip" style={{ marginTop: 8 }}>
            <span>
              Proxy DLLs beside build:{" "}
              <span className="mono">{preflight.mod_proxy_dlls.join(", ")}</span>
            </span>
          </div>
        )}
      </section>

      {/* Live Shader Preload Progress Bar */}
      {preloadProgress?.active && (
        <section className="section-block">
          <PreloadProgressBar
            progress={preloadProgress}
            onStop={onStopProcess}
            onSkip={onSkipWarmup}
          />
        </section>
      )}

      {/* Inline Output Drawer when running helpers/preload */}
      {(isBusy || recentLogs.length > 0) && (
        <section className="section-block">
          <div className="section-heading">
            <span>Task Output</span>
            <span className="mono" style={{ fontWeight: 400 }}>
              {processStatus.message}
            </span>
          </div>
          {(preloadProgress?.active ||
            ((processStatus.phase === "running" || processStatus.phase === "preloading") &&
              isShaderWorkActiveInLogs(sessionLogs))) && (
            <div style={{ marginBottom: 8 }}>
              <ShaderCompileWaitNotice compact />
            </div>
          )}
          <div
            className="console-canvas"
            style={{ height: 170, borderRadius: 5, border: "1px solid var(--border)" }}
          >
            {recentLogs.map((l, i) => (
              <div key={i} className={`console-line ${l.stream}`}>
                <span className="console-num">{i + 1}</span>
                <span>
                  <span className="console-ts">{l.timestamp}</span>
                  {l.text}
                </span>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
