import { FolderOpen, RefreshCw, Square } from "lucide-react";

import { PreloadProgressBar } from "./PreloadProgressBar";
import type {
  CheckStatus,
  HardwareInfo,
  LauncherConfig,
  LaunchSettings,
  PreflightReport,
  PreloadProgressPayload,
  ProcessLogLine,
  ProcessStatusPayload,
  SaveFolderInfo,
} from "../types/launcher";

interface SetupViewProps {
  hardware: HardwareInfo;
  config: LauncherConfig;
  preflight: PreflightReport;
  saveFolders: SaveFolderInfo[];
  defaultCacheDir: string;
  defaultDataDir: string;
  processStatus: ProcessStatusPayload;
  preloadProgress: PreloadProgressPayload | null;
  sessionLogs: ProcessLogLine[];
  onPickTitleDir: () => void;
  onPickTitleExe: () => void;
  onPickCacheDir: () => void;
  onPickDataDir: () => void;
  onUpdateSettings: (next: LaunchSettings) => void;
  onRefreshAll: () => void;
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

function helperLabel(action: string, status: CheckStatus): string {
  switch (action) {
    case "preload":
      return "Preload Shaders";
    case "get-dlss":
      return status === "ok" ? "Reinstall" : status === "corrupt" ? "Repair" : "Install DLSS";
    case "get-fsr":
      return status === "ok" ? "Reinstall" : status === "corrupt" ? "Repair" : "Install FSR 3";
    case "get-d3d12":
      return status === "ok" ? "Reinstall" : status === "corrupt" ? "Repair" : "Install D3D12";
    case "get-mfg":
      return "Install MFG";
    default:
      return action;
  }
}

function formatSaveModified(folder: SaveFolderInfo): string {
  if (!folder.exists || folder.modified_epoch_secs === 0) {
    return "Not created yet";
  }
  const dateStr = new Date(folder.modified_epoch_secs * 1000).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
  return `Modified ${dateStr} · ${folder.file_count} file${folder.file_count === 1 ? "" : "s"}`;
}

export function SetupView({
  hardware,
  config,
  preflight,
  saveFolders,
  defaultCacheDir,
  defaultDataDir,
  processStatus,
  preloadProgress,
  sessionLogs,
  onPickTitleDir,
  onPickTitleExe,
  onPickCacheDir,
  onPickDataDir,
  onUpdateSettings,
  onRefreshAll,
  onRunHelper,
  onSkipWarmup,
  onStopProcess,
}: SetupViewProps) {
  const isBusy =
    processStatus.phase === "running" ||
    processStatus.phase === "preloading" ||
    processStatus.phase === "helper_running";

  const recentLogs = sessionLogs.slice(-30);
  const settings = config.launch_settings;
  const activeSavePath = settings.data_dir ?? defaultDataDir;
  const activeSaveFolder = saveFolders.find(
    (f) => f.path.toLowerCase() === activeSavePath.toLowerCase()
  );

  const patch = (partial: Partial<LaunchSettings>) => {
    onUpdateSettings({ ...settings, ...partial });
  };

  return (
    <div className="view-shell">
      <div className="view-topbar">
        <div className="view-topbar-left">
          <h1 className="view-title">Files &amp; Runtime</h1>
        </div>
        <div className="view-topbar-actions">
          {isBusy && (
            <button type="button" className="btn" onClick={onStopProcess}>
              <Square size={14} strokeWidth={1.5} />
              <span>Stop Task</span>
            </button>
          )}
          <button type="button" className="btn" onClick={onRefreshAll}>
            <RefreshCw size={14} strokeWidth={1.5} />
            <span>Rescan All</span>
          </button>
        </div>
      </div>

      {preloadProgress?.active && (
        <div className="banner-stack">
          <PreloadProgressBar
            progress={preloadProgress}
            onStop={onStopProcess}
            onSkip={onSkipWarmup}
          />
        </div>
      )}

      <div className="split-grid">
        {/* Left Column: Game Directory, Save Profiles & Cache Folder */}
        <section className="split-pane">
          <div className="section-block">
            <div className="section-heading">
              <span>Title Directory (Read-Only)</span>
              <span className={`tag ${preflight.title_dir_valid ? "ok" : "warn"}`}>
                {preflight.title_dir_valid ? "Verified" : "Not selected"}
              </span>
            </div>
            <div style={{ display: "flex", gap: 8 }}>
              <input
                type="text"
                readOnly
                className="input mono"
                style={{ flex: 1, minWidth: 0 }}
                value={config.title_exe ?? config.title_dir ?? "No folder or executable selected"}
              />
              <button type="button" className="btn btn-primary" onClick={onPickTitleDir}>
                <FolderOpen size={14} strokeWidth={1.5} />
                <span>Browse</span>
              </button>
              <button
                type="button"
                className="btn"
                onClick={onPickTitleExe}
                title="Select any non-MiniVI.exe title executable directly"
              >
                Pick .exe
              </button>
            </div>
          </div>

          <div className="section-block">
            <div className="section-heading">
              <span>Save Data &amp; Shader Cache</span>
            </div>
            <div className="flat-list">
              <div className="flat-row top">
                <div className="flat-row-main">
                  <span className="flat-row-title">Saves Folder (VICTORY_DATA_DIR)</span>
                  <span className="flat-row-sub mono" style={{ wordBreak: "break-all" }}>
                    {activeSavePath}
                  </span>
                  {activeSaveFolder && (
                    <span className="flat-row-sub">{formatSaveModified(activeSaveFolder)}</span>
                  )}
                </div>
                <div className="flat-row-control" style={{ flexWrap: "wrap", justifyContent: "flex-end" }}>
                  <select
                    aria-label="Save profile folder"
                    className="select"
                    style={{ maxWidth: 210 }}
                    value={settings.data_dir ?? ""}
                    onChange={(e) => {
                      const val = e.target.value;
                      patch({ data_dir: val === "" ? null : val });
                    }}
                  >
                    {saveFolders.map((folder) => (
                      <option
                        key={folder.path}
                        value={folder.is_default ? "" : folder.path}
                      >
                        {folder.label}
                      </option>
                    ))}
                  </select>
                  <button type="button" className="btn" onClick={onPickDataDir}>
                    Browse...
                  </button>
                  {settings.data_dir && (
                    <button
                      type="button"
                      className="btn"
                      onClick={() => patch({ data_dir: null })}
                      title={`Reset to ${defaultDataDir}`}
                    >
                      Reset
                    </button>
                  )}
                </div>
              </div>

              <div className="flat-row top">
                <div className="flat-row-main">
                  <span className="flat-row-title">Shader Cache Folder (VICTORY_CACHE_DIR)</span>
                  <span className="flat-row-sub mono" style={{ wordBreak: "break-all" }}>
                    {settings.cache_dir ?? `${defaultCacheDir} (default)`}
                  </span>
                  <span className="flat-row-sub">
                    Move to another drive if C: is low on space.
                  </span>
                </div>
                <div className="flat-row-control">
                  <button type="button" className="btn" onClick={onPickCacheDir}>
                    Browse...
                  </button>
                  {settings.cache_dir && (
                    <button
                      type="button"
                      className="btn"
                      onClick={() => patch({ cache_dir: null })}
                      title={`Reset to ${defaultCacheDir}`}
                    >
                      Reset
                    </button>
                  )}
                </div>
              </div>
            </div>
          </div>

          {(isBusy || recentLogs.length > 0) && (
            <div className="section-block">
              <div className="section-heading">
                <span>Task Output</span>
                <span className="mono" style={{ textTransform: "none", fontWeight: 400 }}>
                  {processStatus.message}
                </span>
              </div>
              <div
                className="console-canvas"
                style={{ height: 175, borderRadius: 6, border: "1px solid var(--border)" }}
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
            </div>
          )}
        </section>

        {/* Right Column: Runtime Components (DLSS, FSR 3, D3D12, Shader Preload) */}
        <section className="split-pane muted-bg">
          <div className="section-block">
            <div className="section-heading">
              <span>Runtime Components</span>
              <span className="mono" style={{ textTransform: "none", fontWeight: 400 }}>
                %LOCALAPPDATA%\victory
              </span>
            </div>

            <div className="flat-list">
              {preflight.items.map((item) => (
                <div key={item.id} className="flat-row top">
                  <div
                    style={{
                      display: "flex",
                      alignItems: "flex-start",
                      gap: 10,
                      minWidth: 0,
                      flex: 1,
                    }}
                  >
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
                    <div className="flat-row-control">
                      <button
                        type="button"
                        className={
                          item.status === "warning" || item.status === "corrupt"
                            ? "btn btn-primary btn-sm"
                            : "btn btn-sm"
                        }
                        disabled={
                          isBusy ||
                          !preflight.build_valid ||
                          (item.helper_action === "preload" && !preflight.title_dir_valid)
                        }
                        onClick={() => onRunHelper(item.helper_action!)}
                      >
                        {helperLabel(item.helper_action, item.status)}
                      </button>
                    </div>
                  )}
                </div>
              ))}

              {hardware.gpu.older_rtx && (
                <div className="flat-row top">
                  <div
                    style={{
                      display: "flex",
                      alignItems: "flex-start",
                      gap: 10,
                      minWidth: 0,
                      flex: 1,
                    }}
                  >
                    <span className="dot" style={{ marginTop: 6 }} />
                    <div className="flat-row-main">
                      <span className="flat-row-title">MFG Unlocker (Optional, RTX 20 / 30)</span>
                      <span className="flat-row-sub">
                        Third-party mod unlocking DLSS Frame Gen on RTX 20/30 cards. Toggle via F1
                        in-game.
                      </span>
                    </div>
                  </div>
                  <div className="flat-row-control">
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={isBusy || !preflight.build_valid}
                      onClick={() => onRunHelper("get-mfg")}
                    >
                      Install MFG
                    </button>
                  </div>
                </div>
              )}
            </div>

            {preflight.mod_proxy_dlls.length > 0 && (
              <div className="notice-strip" style={{ marginTop: 6 }}>
                <span className="notice-text">
                  Proxy DLLs beside build:{" "}
                  <span className="mono">{preflight.mod_proxy_dlls.join(", ")}</span>
                </span>
              </div>
            )}
          </div>
        </section>
      </div>
    </div>
  );
}
