import { useState } from "react";
import { ExternalLink, Sparkles, X } from "lucide-react";

import type {
  InstalledBuild,
  LauncherUpdateInfo,
  MiniViReleaseInfo,
} from "../types/launcher";
import {
  FALLBACK_LAUNCHER_HIGHLIGHTS,
  parseWhatsNewBullets,
} from "../utils/whatsNew";

export type WhatsNewTab = "launcher" | "minivi";

interface WhatsNewModalProps {
  initialTab: WhatsNewTab;
  launcherVersion: string;
  latestLauncherRelease: LauncherUpdateInfo | null;
  activeBuild: InstalledBuild | null;
  latestMiniViRelease: MiniViReleaseInfo | null;
  hasUnreadLauncher: boolean;
  hasUnreadMiniVi: boolean;
  onOpenExternalUrl: (url: string) => void;
  onClose: () => void;
}

function formatShortDate(iso: string | undefined | null): string | null {
  if (!iso?.trim()) return null;
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return null;
  return d.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
  });
}

export function WhatsNewModal({
  initialTab,
  launcherVersion,
  latestLauncherRelease,
  activeBuild,
  latestMiniViRelease,
  hasUnreadLauncher,
  hasUnreadMiniVi,
  onOpenExternalUrl,
  onClose,
}: WhatsNewModalProps) {
  const [tab, setTab] = useState<WhatsNewTab>(initialTab);

  const launcherParsed = parseWhatsNewBullets(latestLauncherRelease?.notes, 6);
  const launcherBullets =
    launcherParsed.usedCuratedSection && launcherParsed.bullets.length > 0
      ? launcherParsed.bullets
      : FALLBACK_LAUNCHER_HIGHLIGHTS;

  const launcherTagLabel = latestLauncherRelease?.update_available
    ? `v${latestLauncherRelease.latest_version} available (you're on v${launcherVersion})`
    : `v${launcherVersion}`;
  const launcherReleaseUrl =
    latestLauncherRelease?.release_url ||
    `https://github.com/Androtim/MiniVI-Launcher/releases/tag/v${launcherVersion}`;

  const miniViParsed = parseWhatsNewBullets(latestMiniViRelease?.body, 6);
  const miniViTag = latestMiniViRelease?.tag_name ?? activeBuild?.version ?? null;
  const miniViDate = formatShortDate(latestMiniViRelease?.published_at);
  const miniViUrl =
    latestMiniViRelease?.html_url || "https://github.com/Androtim/MiniVI/releases";

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="whats-new-title"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-dialog whats-new-modal">
        <div className="modal-header-row">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <Sparkles size={17} strokeWidth={1.75} style={{ color: "var(--accent)" }} />
            <h2 id="whats-new-title" className="modal-title" style={{ margin: 0 }}>
              What&apos;s New
            </h2>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={onClose}
            title="Close"
            aria-label="Close What's New"
          >
            <X size={16} strokeWidth={1.75} />
          </button>
        </div>

        <div className="whats-new-tabs" role="tablist" aria-label="Release notes category">
          <button
            type="button"
            role="tab"
            aria-selected={tab === "launcher"}
            className={`whats-new-tab ${tab === "launcher" ? "active" : ""}`}
            onClick={() => setTab("launcher")}
          >
            <span>Launcher</span>
            {hasUnreadLauncher && <span className="whats-new-tab-dot" aria-hidden="true" />}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === "minivi"}
            className={`whats-new-tab ${tab === "minivi" ? "active" : ""}`}
            onClick={() => setTab("minivi")}
          >
            <span>Latest MiniVI Build</span>
            {hasUnreadMiniVi && <span className="whats-new-tab-dot" aria-hidden="true" />}
          </button>
        </div>

        {tab === "launcher" ? (
          <div className="whats-new-body">
            <div className="whats-new-meta-row">
              <span className="whats-new-ver mono">MiniVI Launcher · {launcherTagLabel}</span>
              <button
                type="button"
                className="whats-new-ext-link"
                onClick={() => onOpenExternalUrl(launcherReleaseUrl)}
              >
                <span>Full release on GitHub</span>
                <ExternalLink size={12} strokeWidth={1.75} />
              </button>
            </div>

            <ul className="whats-new-list">
              {launcherBullets.map((item, idx) => (
                <li key={idx}>{item}</li>
              ))}
            </ul>
          </div>
        ) : (
          <div className="whats-new-body">
            <div className="whats-new-meta-row">
              <span className="whats-new-ver mono">
                {miniViTag ? `MiniVI ${miniViTag}` : "Latest MiniVI Build"}
                {miniViDate ? ` · ${miniViDate}` : ""}
              </span>
              <button
                type="button"
                className="whats-new-ext-link"
                onClick={() => onOpenExternalUrl(miniViUrl)}
              >
                <span>Full release on GitHub</span>
                <ExternalLink size={12} strokeWidth={1.75} />
              </button>
            </div>

            {miniViParsed.bullets.length > 0 ? (
              <ul className="whats-new-list">
                {miniViParsed.bullets.map((item, idx) => (
                  <li key={idx}>{item}</li>
                ))}
              </ul>
            ) : (
              <p className="whats-new-empty">
                No plain-language highlights were included for this MiniVI build yet. You can view
                the full changelog on GitHub.
              </p>
            )}
          </div>
        )}

        <div className="modal-actions-row">
          <button type="button" className="btn btn-primary" onClick={onClose}>
            Got it
          </button>
        </div>
      </div>
    </div>
  );
}
