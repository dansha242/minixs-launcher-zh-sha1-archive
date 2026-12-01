import {
  AlertTriangle,
  CheckCircle2,
  Download,
  FolderSearch,
  Info,
  Layers,
  RefreshCw,
  ShieldAlert,
  Square,
  XCircle,
} from "lucide-react";

import type {
  CheckStatus,
  HardwareInfo,
  LauncherConfig,
  PreflightReport,
  ProcessLogLine,
  ProcessStatusPayload,
} from "../types/launcher";

interface SetupViewProps {
  hardware: HardwareInfo;
  config: LauncherConfig;
  preflight: PreflightReport;
  processStatus: ProcessStatusPayload;
  sessionLogs: ProcessLogLine[];
  victoryHomePath: string;
  onPickTitleDir: () => void;
  onRefreshPreflight: () => void;
  onRunHelper: (action: string) => void;
  onStopProcess: () => void;
}

function StatusIcon({ status }: { status: CheckStatus }) {
  switch (status) {
    case "ok":
      return <CheckCircle2 size={17} color="var(--status-ok)" />;
    case "warning":
      return <AlertTriangle size={17} color="var(--status-warn)" />;
    case "corrupt":
      return <ShieldAlert size={17} color="var(--status-err)" />;
    case "missing":
      return <XCircle size={17} color="var(--status-err)" />;
    default:
      return <Info size={17} color="var(--text-muted)" />;
  }
}

function helperButtonLabel(action: string, status: CheckStatus): string {
  switch (action) {
    case "preload":
      return "Preload Shaders";
    case "get-dlss":
      return status === "ok"
        ? "Reinstall DLSS"
        : status === "corrupt"
        ? "Repair DLSS"
        : "Install DLSS";
    case "get-fsr":
      return status === "ok"
        ? "Reinstall FSR 3"
        : status === "corrupt"
        ? "Repair FSR 3"
        : "Install FSR 3";
    case "get-d3d12":
      return status === "ok"
        ? "Reinstall D3D12"
        : status === "corrupt"
        ? "Repair D3D12"
        : "Install D3D12 SDK";
    case "get-mfg":
      return "Install MFG Unlocker";
    default:
      return action;
  }
}

export function SetupView({
  hardware,
  config,
  preflight,
  processStatus,
  sessionLogs,
  onPickTitleDir,
  onRefreshPreflight,
  onRunHelper,
  onStopProcess,
}: SetupViewProps) {
  const isBusy =
    processStatus.phase === "running" ||
    processStatus.phase === "preloading" ||
    processStatus.phase === "helper_running";

  const recentHelperLogs = sessionLogs.slice(-40);

  return (
    <>
      <div className="page-header">
        <div>
          <h1 className="page-title">Setup & Preflight Check</h1>
          <p className="page-subtitle">
            Point to your title folder once and let MiniVI verify or fetch optional graphics runtimes.
          </p>
        </div>
        <button type="button" className="btn btn-sm" onClick={onRefreshPreflight}>
          <RefreshCw size={13} />
          <span>Re-check Everything</span>
        </button>
      </div>

      {/* Step 1: Title Folder Picker */}
      <section className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">
              <FolderSearch size={15} />
              <span>1. Title Folder</span>
            </h2>
            <p className="card-desc">
              Select the folder containing <span className="mono">game_scarlett_master.exe</span>.
              The launcher verifies it read-only and never copies or modifies your title files.
            </p>
          </div>
          <button type="button" className="btn btn-primary" onClick={onPickTitleDir}>
            <FolderSearch size={14} />
            <span>Browse Folder</span>
          </button>
        </div>

        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 12,
            padding: "10px 12px",
            borderRadius: 6,
            background: "var(--bg-input)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          <span className="mono" style={{ fontSize: 12.5, color: "var(--text-primary)", overflow: "hidden", textOverflow: "ellipsis" }}>
            {config.title_dir ?? "No folder selected"}
          </span>
          <span
            className={`status-pill ${preflight.title_dir_valid ? "ok" : "warn"}`}
            style={{ flexShrink: 0 }}
          >
            <span className="status-dot" />
            <span>{preflight.title_dir_valid ? "Verified" : "Not verified"}</span>
          </span>
        </div>
      </section>

      {/* Step 2: Preflight Checks & One-Click Dependency Helpers */}
      <section className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">
              <Layers size={15} />
              <span>2. Runtime Dependencies & Shader Preload</span>
            </h2>
            <p className="card-desc">
              Checks <span className="mono">%LOCALAPPDATA%\minivi</span> /{" "}
              <span className="mono">%LOCALAPPDATA%\victory</span> and runtime DLLs beside the
              active build, with one-click helpers wrapping built-in commands.
            </p>
          </div>
          {isBusy && (
            <button type="button" className="btn btn-sm" onClick={onStopProcess}>
              <Square size={12} fill="currentColor" />
              <span>Stop Task</span>
            </button>
          )}
        </div>

        <div className="setting-list">
          {preflight.items.map((item) => (
            <div key={item.id} className="setting-row">
              <div style={{ display: "flex", alignItems: "flex-start", gap: 11, minWidth: 0 }}>
                <div style={{ marginTop: 2, flexShrink: 0 }}>
                  <StatusIcon status={item.status} />
                </div>
                <div className="setting-info">
                  <div className="setting-label">{item.label}</div>
                  <div style={{ fontSize: 12.5, color: "var(--text-primary)" }}>{item.summary}</div>
                  <div className="setting-help">{item.detail}</div>
                </div>
              </div>

              {item.helper_action && (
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
                  <Download size={13} />
                  <span>{helperButtonLabel(item.helper_action, item.status)}</span>
                </button>
              )}
            </div>
          ))}

          {hardware.gpu.older_rtx && (
            <div className="setting-row">
              <div style={{ display: "flex", alignItems: "flex-start", gap: 11 }}>
                <div style={{ marginTop: 2 }}>
                  <Info size={17} color="var(--text-muted)" />
                </div>
                <div className="setting-info">
                  <div className="setting-label">Optional: MFG Unlocker (RTX 20 / 30)</div>
                  <div className="setting-help">
                    Third-party mod that unlocks NVIDIA DLSS Frame Generation on RTX 20/30 cards
                    (off by default; toggle in-game via F1 after installing).
                  </div>
                </div>
              </div>
              <button
                type="button"
                className="btn btn-sm"
                disabled={isBusy || !preflight.build_valid}
                onClick={() => onRunHelper("get-mfg")}
              >
                <Download size={13} />
                <span>Install MFG Unlocker</span>
              </button>
            </div>
          )}
        </div>

        {preflight.mod_proxy_dlls.length > 0 && (
          <div className="banner" style={{ marginTop: 14 }}>
            <div>
              <strong>Proxy DLLs detected beside victory.exe:</strong>{" "}
              <span className="mono">{preflight.mod_proxy_dlls.join(", ")}</span>
              <div style={{ fontSize: 12, color: "var(--text-secondary)", marginTop: 2 }}>
                These are noted automatically in bug reports so testers know when external DLL mods are loaded.
              </div>
            </div>
          </div>
        )}
      </section>

      {/* Live Output Panel for Preload / SDK Helpers */}
      {(isBusy || recentHelperLogs.length > 0) && (
        <section className="card">
          <div className="card-header" style={{ marginBottom: 8 }}>
            <h2 className="card-title">Live Helper Output</h2>
            <span className="mono" style={{ fontSize: 12, color: "var(--text-secondary)" }}>
              {processStatus.message}
            </span>
          </div>
          <div className="log-viewer" style={{ height: 190 }}>
            {recentHelperLogs.map((line, i) => (
              <div key={i} className={`log-line ${line.stream}`}>
                <span className="log-ts">{line.timestamp}</span>
                {line.text}
              </div>
            ))}
          </div>
        </section>
      )}
    </>
  );
}
