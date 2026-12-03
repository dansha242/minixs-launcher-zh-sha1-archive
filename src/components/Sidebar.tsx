import {
  Download,
  FileText,
  FolderOpen,
  Layers,
  Moon,
  Play,
  RefreshCw,
  SlidersHorizontal,
  Sun,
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
  hasMiniViUpdate: boolean;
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
  hasMiniViUpdate,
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
    countClass?: string;
  }[] = [
    { id: "play", label: "Play", icon: Play },
    {
      id: "versions",
      label: "Versions",
      icon: Layers,
      count: hasMiniViUpdate ? "New" : undefined,
      countClass: "accent",
    },
    { id: "settings", label: "Settings", icon: SlidersHorizontal },
    {
      id: "files",
      label: "Files & Runtime",
      icon: FolderOpen,
      count: missingCount > 0 ? String(missingCount) : undefined,
      countClass: !preflight.ready_to_play ? "err" : "",
    },
    {
      id: "logs",
      label: "Logs & Reports",
      icon: FileText,
      count: hasRunError ? "!" : undefined,
      countClass: "err",
    },
  ];

  return (
    <aside className="rail">
      <div className="rail-brand">
        <div className="rail-logo" aria-hidden="true">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none">
            <path
              d="M5 5.5L10.8 18.5H13.2L19 5.5H16.2L12 15L7.8 5.5H5Z"
              fill="var(--text-primary)"
            />
          </svg>
        </div>
        <div className="rail-brand-text">
          <div className="rail-name">MiniVI</div>
          <div className="rail-ver-row">
            <span className="rail-ver mono">v{launcherVersion}</span>
            <button
              type="button"
              className="rail-ver-btn"
              onClick={onCheckSelfUpdate}
              disabled={checkingUpdate || launcherUpdateProgress != null}
              title="Check for MiniVI Launcher updates"
              aria-label="Check for updates"
            >
              <RefreshCw size={12} strokeWidth={1.5} />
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
            >
              <span className="rail-btn-left">
                <Icon size={16} strokeWidth={1.5} />
                <span>{item.label}</span>
              </span>
              {item.count && (
                <span className={`rail-count mono ${item.countClass ?? ""}`}>
                  {item.count}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      {launcherUpdate?.update_available && (
        <div className="rail-update-wrap">
          <button
            type="button"
            className="btn btn-primary"
            style={{ width: "100%" }}
            disabled={launcherUpdateProgress != null}
            onClick={onInstallSelfUpdate}
            title={`Download, verify SHA-256, and restart into v${launcherUpdate.latest_version}`}
          >
            <Download size={14} strokeWidth={1.5} />
            <span className="num">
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
        <span className="rail-hint mono">F1 Menu · F3 Stats</span>
        <button
          type="button"
          className="icon-btn"
          onClick={onToggleTheme}
          title={theme === "dark" ? "Switch to light theme" : "Switch to dark theme"}
          aria-label={theme === "dark" ? "Switch to light theme" : "Switch to dark theme"}
        >
          {theme === "dark" ? (
            <Sun size={16} strokeWidth={1.5} />
          ) : (
            <Moon size={16} strokeWidth={1.5} />
          )}
        </button>
      </div>
    </aside>
  );
}
