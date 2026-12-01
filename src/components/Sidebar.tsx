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
  }[] = [
    { id: "play", label: "Play", icon: Play },
    {
      id: "setup",
      label: "Setup",
      icon: Wrench,
      count: missingCount > 0 ? String(missingCount) : undefined,
      isErr: !preflight.ready_to_play,
    },
    { id: "settings", label: "Settings", icon: SlidersHorizontal },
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
          <div className="rail-ver mono">v{launcherVersion}</div>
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
                <Icon size={15} strokeWidth={1.85} />
                <span>{item.label}</span>
              </span>
              {item.count && (
                <span className={`rail-count mono ${item.isErr ? "err" : ""}`}>
                  {item.count}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="rail-bottom">
        <span className="rail-hint mono">F1 Menu · F3 Stats</span>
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
