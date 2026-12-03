import { PreloadProgressBar } from "./PreloadProgressBar";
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
  hardware: HardwareInfo;
  config: LauncherConfig;
  preflight: PreflightReport;
  processStatus: ProcessStatusPayload;
  preloadProgress: PreloadProgressPayload | null;
  sessionLogs: ProcessLogLine[];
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

function helperLabel(action: string, status: CheckStatus): string {
  switch (action) {
    case "preload":
      return "Warm Shaders (~4 min)";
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

export function SetupView({
  hardware,
  config,
  preflight,
  processStatus,
  preloadProgress,
  sessionLogs,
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

  const recentLogs = sessionLogs.slice(-30);

  return (
    <div className="view-pad">
      <div className="view-head">
        <div>
          <h1 className="view-title">Setup &amp; Preflight</h1>
          <p className="view-sub">
            Verify your title folder read-only and install optional runtime components.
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

      {/* Title Folder / Executable */}
      <section className="section-block">
        <div className="section-heading">
          <span>Title Folder</span>
          <span style={{ color: preflight.title_dir_valid ? "var(--ok)" : "var(--warn)" }}>
            {preflight.title_dir_valid ? "Verified" : "Not selected"}
          </span>
        </div>
        <div style={{ display: "flex", gap: 8 }}>
          <input
            type="text"
            readOnly
            className="input mono"
            style={{ flex: 1 }}
            value={config.title_exe ?? config.title_dir ?? "No folder or executable selected"}
          />
          <button type="button" className="btn btn-primary" onClick={onPickTitleDir}>
            Browse Folder...
          </button>
          <button
            type="button"
            className="btn"
            onClick={onPickTitleExe}
            title="Select any non-MiniVI.exe title executable directly"
          >
            Pick .exe...
          </button>
        </div>
        <span className="flat-row-sub">
          Read-only — auto-detects MicrosoftGame.config or pick a title .exe directly.
        </span>
      </section>

      {/* Runtime Dependencies Table */}
      <section className="section-block">
        <div className="section-heading">
          <span>Runtime Dependencies &amp; Cache</span>
          <span className="mono" style={{ fontWeight: 400 }}>
            %LOCALAPPDATA%\victory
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
                <button
                  type="button"
                  className={
                    item.status === "warning" || item.status === "corrupt"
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
                  {helperLabel(item.helper_action, item.status)}
                </button>
              )}
            </div>
          ))}

          {hardware.gpu.older_rtx && (
            <div className="flat-row" style={{ padding: "11px 2px" }}>
              <div style={{ display: "flex", alignItems: "flex-start", gap: 10 }}>
                <span className="dot" style={{ marginTop: 6 }} />
                <div className="flat-row-main">
                  <span className="flat-row-title">MFG Unlocker (Optional, RTX 20 / 30)</span>
                  <span className="flat-row-sub">
                    Third-party mod unlocking DLSS Frame Gen on RTX 20/30 cards. Toggle via F1 in-game.
                  </span>
                </div>
              </div>
              <button
                type="button"
                className="btn"
                disabled={isBusy || !preflight.build_valid}
                onClick={() => onRunHelper("get-mfg")}
              >
                Install MFG
              </button>
            </div>
          )}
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
