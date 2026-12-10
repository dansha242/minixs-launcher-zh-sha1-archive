import {
  Download,
  ExternalLink,
  FileText,
  FlaskConical,
  HelpCircle,
  MessageSquarePlus,
  Moon,
  Play,
  Puzzle,
  RefreshCw,
  Save,
  SlidersHorizontal,
  Sun,
  Users,
  Wrench,
} from "lucide-react";

const FLUXER_COMMUNITY_URL = "https://fluxer.gg/uEV5HznW";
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
  enabledModsCount: number;
  saveBackupsCount: number;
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
  onOpenExternalUrl: (url: string) => void;
  onOpenFaq: () => void;
}

export function Sidebar({
  activeTab,
  onSelectTab,
  theme,
  onToggleTheme,
  preflight,
  processStatus,
  enabledModsCount,
  saveBackupsCount,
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
  onOpenExternalUrl,
  onOpenFaq,
}: SidebarProps) {
  const missingCount = preflight.items.filter(
    (i) => i.status === "missing" || i.status === "corrupt"
  ).length;
  const hasRunError = processStatus.phase === "exited_with_error";
  const isSessionActive =
    processStatus.phase === "running" ||
    processStatus.phase === "preloading" ||
    processStatus.phase === "helper_running";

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
        ? `New MiniXS build available: ${miniViUpdateTag}`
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
      id: "mods",
      label: "Mods",
      icon: Puzzle,
      count: enabledModsCount > 0 ? String(enabledModsCount) : undefined,
      isErr: false,
      title: "Manage MiniXS v2.1.0+ native .dll / .asi mods",
    },
    {
      id: "saves",
      label: "Saves",
      icon: Save,
      count: saveBackupsCount > 0 ? String(saveBackupsCount) : undefined,
      isErr: false,
      title: "Open saves folder, switch save profiles, and manage local backups",
    },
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
    {
      id: "tester",
      label: "QA & Feedback",
      icon: MessageSquarePlus,
      title: "Live QA issue tracker & selected-tester feedback",
    },
  ];

  return (
    <aside className="rail">
      <div className="rail-brand">
        <div className="rail-logo" aria-hidden="true">
          <svg
            width="18"
            height="18"
            viewBox="0 0 32 32"
            fill="none"
            shapeRendering="geometricPrecision"
          >
            {/* MiniXS geometric monogram: crisp white X + diagonal-split two-tone blue S */}
            <polygon points="4.8,7 8.4,7 15.8,25 12.2,25" fill="#ececf4" />
            <polygon points="12.2,7 15.8,7 8.4,25 4.8,25" fill="#ececf4" />
            <path d="M17.6 7 H27.6 V10.2 H20.8 V14.4 H25.2 L23.2 17.6 H17.6 Z" fill="#6cb1f6" />
            <path d="M25.9 14.4 H27.6 V25 H17.6 V21.8 H24.4 V17.6 H23.9 Z" fill="#2a7cfa" />
          </svg>
        </div>
        <div>
          <div className="rail-name">MiniXS</div>
          <div style={{ display: "flex", alignItems: "center", gap: 5 }}>
            <span className="rail-ver mono">v{launcherVersion}</span>
            {launcherUpdate?.update_available && (
              <span
                className="rail-dot-accent"
                title={`MiniXS Launcher v${launcherUpdate.latest_version} available`}
                aria-label="Launcher update available"
              />
            )}
            <button
              type="button"
              onClick={onCheckSelfUpdate}
              disabled={checkingUpdate || launcherUpdateProgress != null}
              title="Check for MiniXS Launcher updates"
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
                  aria-label="New MiniXS build available"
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
            disabled={
              launcherUpdateProgress != null ||
              (launcherUpdate.can_auto_update && isSessionActive)
            }
            onClick={onInstallSelfUpdate}
            title={
              launcherUpdate.can_auto_update && isSessionActive
                ? "Close the running game before updating the launcher (otherwise active session logs/telemetry won't be captured)."
                : `Download, verify SHA-256, and restart into v${launcherUpdate.latest_version}`
            }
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
          {launcherUpdate.can_auto_update && isSessionActive && (
            <div className="rail-update-running-note">
              Close the running game before updating the launcher.
            </div>
          )}
        </div>
      )}

      <div className="rail-footer">
        <button
          type="button"
          className="rail-community-btn"
          onClick={() => onOpenExternalUrl(FLUXER_COMMUNITY_URL)}
          title="Join the official MiniXS Fluxer community (https://fluxer.gg/uEV5HznW)"
        >
          <span className="rail-community-left">
            <Users size={13} strokeWidth={1.85} />
            <span>Community (Fluxer)</span>
          </span>
          <ExternalLink size={11} strokeWidth={1.85} className="rail-community-ext" />
        </button>

        <div className="rail-bottom">
        <button
          type="button"
          className="rail-online rail-online-btn mono"
          onClick={onRefreshOnlineCount}
          disabled={refreshingOnline}
          title={
            onlineCount !== null
              ? "Users currently online in MiniXS Launcher (active in last 5 min) — click to refresh"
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
        <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
          <button
            type="button"
            className="icon-btn"
            onClick={onOpenFaq}
            title="FAQ & Common Fixes"
            aria-label="Open FAQ and Common Fixes"
            style={{
              display: "inline-flex",
              alignItems: "center",
              gap: 4,
              padding: "4px 6px",
              fontSize: 11,
              fontWeight: 600,
              color: "var(--text-secondary)",
            }}
          >
            <HelpCircle size={13} />
            <span>FAQ</span>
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
        </div>
      </div>
    </aside>
  );
}
