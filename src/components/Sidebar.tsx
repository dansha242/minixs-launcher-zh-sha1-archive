import {
  Download,
  FileText,
  FlaskConical,
  Moon,
  Play,
  RefreshCw,
  SlidersHorizontal,
  Sun,
  Wrench,
} from "lucide-react";
import type {
  LauncherUpdateInfo,
  LauncherUpdateProgress,
  NavTab,
  PreflightReport,
  ProcessStatusPayload,
} from "../types/launcher";

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  theme: "dark" | "light";
  onToggleTheme: () => void;
  preflight: PreflightReport;
  processStatus: ProcessStatusPayload;
  labRunsCount: number;
  miniViUpdateTag: string | null;
  onlineCount: number | null;
  refreshingOnline: boolean;
  onRefreshOnlineCount: () => void;
  launcherVersion: string;
  launcherUpdate: LauncherUpdateInfo | null;
  launcherUpdateProgress: LauncherUpdateProgress | null;
  checkingUpdate: boolean;
  onCheckSelfUpdate: () => void;
  onInstallSelfUpdate: () => void;
}

export function Sidebar({
  activeTab,
  onSelectTab,
  theme,
  onToggleTheme,
  preflight,
  processStatus,
  labRunsCount,
  miniViUpdateTag,
  onlineCount,
  refreshingOnline,
  onRefreshOnlineCount,
  launcherVersion,
  launcherUpdate,
  launcherUpdateProgress,
  checkingUpdate,
  onCheckSelfUpdate,
  onInstallSelfUpdate,
}: SidebarProps) {
  const missingCount = preflight.items.filter(
    (i) => i.status === "missing" || i.status === "corrupt"
  ).length;
  const hasRunError = processStatus.phase === "exited_with_error";

  const items: {
    id: NavTab;
    label: string;
    icon: typeof Play;
    count?: string;
    isErr?: boolean;
    hasUpdateDot?: boolean;
    title?: string;
  }[] = [
    {
      id: "play",
      label: "Play",
      icon: Play,
      hasUpdateDot: Boolean(miniViUpdateTag),
      title: miniViUpdateTag
        ? `New MiniVI build available: ${miniViUpdateTag}`
        : undefined,
    },
    {
      id: "setup",
      label: "Setup",
      icon: Wrench,
      count: missingCount > 0 ? String(missingCount) : undefined,
      isErr: !preflight.ready_to_play,
    },
    { id: "settings", label: "Settings", icon: SlidersHorizontal },
    {
      id: "lab",
      label: "Lab Runs",
      icon: FlaskConical,
      count: labRunsCount > 0 ? String(labRunsCount) : undefined,
      isErr: false,
    },
    {
      id: "logs",
      label: "Console & Logs",
      icon: FileText,
      count: hasRunError ? "!" : undefined,
      isErr: true,
    },
  ];

  return (
    <aside className="rail">
      <div className="rail-brand">
        <div className="rail-logo" aria-hidden="true">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none">
            <path
              d="M4.5 5.5L10.8 19H13.2L19.5 5.5H16.4L12 15.3L7.6 5.5H4.5Z"
              fill="var(--accent)"
            />
            <rect x="4.5" y="5.5" width="3.1" height="2.2" fill="var(--text-primary)" />
          </svg>
        </div>
        <div>
          <div className="rail-name">MiniVI</div>
          <div style={{ display: "flex", alignItems: "center", gap: 5 }}>
            <span className="rail-ver mono">v{launcherVersion}</span>
            {launcherUpdate?.update_available && (
              <span
                className="rail-dot-accent"
                title={`MiniVI Launcher v${launcherUpdate.latest_version} available`}
                aria-label="Launcher update available"
              />
            )}
            <button
              type="button"
              onClick={onCheckSelfUpdate}
              disabled={checkingUpdate || launcherUpdateProgress != null}
              title="Check for MiniVI Launcher updates"
              style={{
                border: "none",
                background: "transparent",
                color: "var(--text-muted)",
                cursor: "pointer",
                padding: 2,
                display: "inline-flex",
                alignItems: "center",
              }}
            >
              <RefreshCw size={11} />
            </button>
          </div>
        </div>
      </div>

      <nav className="rail-nav" aria-label="Main navigation">
        {items.map((item) => {
          const Icon = item.icon;
          return (
            <button
              key={item.id}
              type="button"
              className={`rail-btn ${activeTab === item.id ? "active" : ""}`}
              onClick={() => onSelectTab(item.id)}
              title={item.title}
            >
              <span className="rail-btn-left">
                <Icon size={15} strokeWidth={1.85} />
                <span>{item.label}</span>
              </span>
              {item.hasUpdateDot && (
                <span
                  className="rail-dot-accent"
                  aria-label="New MiniVI build available"
                />
              )}
              {item.count && (
                <span className={`rail-count mono ${item.isErr ? "err" : ""}`}>
                  {item.count}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      {launcherUpdate?.update_available && (
        <div style={{ padding: "0 10px 8px" }}>
          <button
            type="button"
            className="btn btn-primary"
            style={{
              width: "100%",
              justifyContent: "center",
              gap: 6,
              fontSize: 12,
              padding: "6px 8px",
            }}
            disabled={launcherUpdateProgress != null}
            onClick={onInstallSelfUpdate}
            title={`Download, verify SHA-256, and restart into v${launcherUpdate.latest_version}`}
          >
            <Download size={13} />
            <span>
              {launcherUpdateProgress
                ? `${Math.round(launcherUpdateProgress.percent)}% · ${
                    launcherUpdateProgress.stage === "verifying"
                      ? "Verifying"
                      : launcherUpdateProgress.stage === "installing"
                      ? "Restarting"
                      : "Updating"
                  }`
                : `Update v${launcherUpdate.latest_version}`}
            </span>
          </button>
        </div>
      )}

      <div className="rail-bottom">
        <button
          type="button"
          className="rail-online rail-online-btn mono"
          onClick={onRefreshOnlineCount}
          disabled={refreshingOnline}
          title={
            onlineCount !== null
              ? "Users currently online in MiniVI Launcher (active in last 5 min) — click to refresh"
              : "Online count unavailable — click to retry"
          }
        >
          <span
            className={`online-led ${
              onlineCount !== null && onlineCount > 0 ? "live" : "idle"
            }`}
          />
          <span>
            {refreshingOnline
              ? "Refreshing..."
              : onlineCount !== null
              ? `${onlineCount} online`
              : "Offline"}
          </span>
        </button>
        <button
          type="button"
          className="icon-btn"
          onClick={onToggleTheme}
          title={theme === "dark" ? "Switch to light mode" : "Switch to dark mode"}
        >
          {theme === "dark" ? <Sun size={14} /> : <Moon size={14} />}
        </button>
      </div>
    </aside>
  );
}
