import {
  FileText,
  Moon,
  Play,
  SlidersHorizontal,
  Sun,
  Wrench,
} from "lucide-react";
import type { NavTab, PreflightReport, ProcessStatusPayload } from "../types/launcher";

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  theme: "dark" | "light";
  onToggleTheme: () => void;
  preflight: PreflightReport;
  processStatus: ProcessStatusPayload;
  launcherVersion: string;
}

export function Sidebar({
  activeTab,
  onSelectTab,
  theme,
  onToggleTheme,
  preflight,
  processStatus,
  launcherVersion,
}: SidebarProps) {
  const setupIssues = preflight.items.filter(
    (i) => i.status === "missing" || i.status === "corrupt" || i.status === "warning"
  ).length;

  const hasRunError = processStatus.phase === "exited_with_error";

  const navItems: {
    id: NavTab;
    label: string;
    icon: typeof Play;
    badge?: { text: string; tone: "warn" | "err" };
  }[] = [
    { id: "play", label: "Play", icon: Play },
    {
      id: "setup",
      label: "Setup & Preflight",
      icon: Wrench,
      badge:
        setupIssues > 0
          ? {
              text: String(setupIssues),
              tone: preflight.ready_to_play ? "warn" : "err",
            }
          : undefined,
    },
    { id: "settings", label: "Settings & Profiles", icon: SlidersHorizontal },
    {
      id: "logs",
      label: "Logs & Report",
      icon: FileText,
      badge: hasRunError ? { text: "!", tone: "err" } : undefined,
    },
  ];

  return (
    <aside className="sidebar">
      <div className="brand-header">
        <div className="brand-mark" aria-hidden="true">
          <svg width="20" height="20" viewBox="0 0 24 24" fill="none">
            <path
              d="M4.5 5.5L10.8 19H13.2L19.5 5.5H16.4L12 15.3L7.6 5.5H4.5Z"
              fill="var(--accent)"
            />
            <rect x="4.5" y="5.5" width="3.1" height="2.2" fill="var(--text-primary)" />
          </svg>
        </div>
        <div>
          <div className="brand-title">MiniVI Launcher</div>
          <div className="brand-sub mono">v{launcherVersion} · Windows</div>
        </div>
      </div>

      <div className="nav-section-label">Launcher</div>
      <nav className="nav-list" aria-label="Main navigation">
        {navItems.map((item) => {
          const Icon = item.icon;
          return (
            <button
              key={item.id}
              type="button"
              className={`nav-item ${activeTab === item.id ? "active" : ""}`}
              onClick={() => onSelectTab(item.id)}
            >
              <span className="nav-item-left">
                <Icon size={16} strokeWidth={1.9} />
                <span>{item.label}</span>
              </span>
              {item.badge && (
                <span className={`nav-badge ${item.badge.tone}`}>{item.badge.text}</span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="sidebar-footer">
        <div className="hotkey-card">
          <div style={{ fontSize: 10.5, fontWeight: 600, letterSpacing: "0.04em", color: "var(--text-muted)", textTransform: "uppercase" }}>
            In-Game Hotkeys
          </div>
          <div className="hotkey-row">
            <span>Settings Menu</span>
            <kbd>F1</kbd>
          </div>
          <div className="hotkey-row">
            <span>Stats Overlay</span>
            <kbd>F3</kbd>
          </div>
        </div>

        <button
          type="button"
          className="btn btn-subtle"
          style={{ width: "100%", justifyContent: "flex-start" }}
          onClick={onToggleTheme}
        >
          {theme === "dark" ? <Sun size={15} /> : <Moon size={15} />}
          <span>{theme === "dark" ? "Light Appearance" : "Dark Appearance"}</span>
        </button>
      </div>
    </aside>
  );
}
