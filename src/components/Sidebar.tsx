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
}

export function Sidebar({
  activeTab,
  onSelectTab,
  theme,
  onToggleTheme,
  preflight,
  processStatus,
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
    { id: "settings", label: "Settings", icon: SlidersHorizontal },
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
        <div className="brand-mark">MV</div>
        <div>
          <div className="brand-title">MiniVI Launcher</div>
          <div className="brand-sub mono">v0.1.0</div>
        </div>
      </div>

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
          <div className="hotkey-row">
            <span>In-game Settings</span>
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
          <span>{theme === "dark" ? "Switch to Light Mode" : "Switch to Dark Mode"}</span>
        </button>
      </div>
    </aside>
  );
}
