import { useEffect, useState } from "react";
import { Check, X } from "lucide-react";

import { api } from "../api/tauri";
import type { LauncherUpdateProgress } from "../types/launcher";

export type UpdaterVisualStage =
  | "checking"
  | "downloading"
  | "verifying"
  | "installing"
  | "ready"
  | "error";

export interface UpdaterSplashCardProps {
  stage: UpdaterVisualStage;
  headline: string;
  detail: string;
  percent: number | null;
  currentVersion?: string | null;
  targetVersion?: string | null;
  footerNote?: string;
  standalone?: boolean;
  inline?: boolean;
  canDismiss?: boolean;
  onDismiss?: () => void;
}

export function UpdaterSplashCard({
  stage,
  headline,
  detail,
  percent,
  currentVersion,
  targetVersion,
  footerNote,
  standalone = false,
  inline = false,
  canDismiss = false,
  onDismiss,
}: UpdaterSplashCardProps) {
  const isIndeterminate = percent === null || stage === "checking";
  const clampedPct = percent === null ? 0 : Math.max(0, Math.min(100, Math.round(percent)));
  const isComplete = stage === "ready" || stage === "installing";
  const isError = stage === "error";

  const card = (
    <div
      className={`updater-card ${standalone ? "updater-card-standalone" : ""}`}
      role="status"
      aria-live="polite"
    >
      <div
        className="updater-drag-bar"
        {...(standalone ? { "data-tauri-drag-region": true } : {})}
      >
        <span className="updater-drag-label mono">UPDATER</span>
        {canDismiss && onDismiss && (
          <button
            type="button"
            className="updater-close-btn"
            onClick={onDismiss}
            title="Close"
            aria-label="Close"
          >
            <X size={14} strokeWidth={1.75} />
          </button>
        )}
      </div>

      <div className="updater-body">
        <div
          className={`updater-emblem-wrap ${
            isComplete ? "ok" : isError ? "err" : "spinning"
          }`}
        >
          <div className="updater-ring" aria-hidden="true" />
          <div className="updater-emblem">
            {stage === "ready" ? (
              <Check size={24} strokeWidth={2.4} />
            ) : (
              <svg
                width="30"
                height="30"
                viewBox="0 0 32 32"
                fill="none"
                shapeRendering="geometricPrecision"
                aria-hidden="true"
              >
                <polygon points="4.8,7 8.4,7 15.8,25 12.2,25" fill="#ececf4" />
                <polygon points="12.2,7 15.8,7 8.4,25 4.8,25" fill="#ececf4" />
                <path d="M17.6 7 H27.6 V10.2 H20.8 V14.4 H25.2 L23.2 17.6 H17.6 Z" fill="#6cb1f6" />
                <path d="M25.9 14.4 H27.6 V25 H17.6 V21.8 H24.4 V17.6 H23.9 Z" fill="#2a7cfa" />
              </svg>
            )}
          </div>
        </div>

        <h1 className="updater-title">MiniXS Launcher</h1>

        {(currentVersion || targetVersion) && (
          <div className="updater-ver-pill mono">
            {currentVersion && <span>v{currentVersion}</span>}
            {currentVersion && targetVersion && targetVersion !== currentVersion && (
              <>
                <span className="updater-ver-arrow">&rarr;</span>
                <span className="updater-ver-target">v{targetVersion}</span>
              </>
            )}
            {!currentVersion && targetVersion && (
              <span className="updater-ver-target">v{targetVersion}</span>
            )}
          </div>
        )}

        <div className="updater-status-block">
          <div className="updater-headline">{headline}</div>
          <div className="updater-detail mono">{detail}</div>
        </div>

        <div className="updater-progress-area">
          <div className="updater-progress-track">
            {isIndeterminate ? (
              <div className="updater-progress-bar indeterminate" />
            ) : (
              <div
                className={`updater-progress-bar ${isComplete ? "ok" : isError ? "err" : ""}`}
                style={{ width: `${clampedPct}%` }}
              />
            )}
          </div>
          <div className="updater-progress-meta mono">
            <span>
              {stage === "checking"
                ? "Checking GitHub Releases"
                : stage === "downloading"
                ? "Downloading verified release"
                : stage === "verifying"
                ? "SHA-256 integrity check"
                : stage === "installing"
                ? "Applying update"
                : stage === "ready"
                ? "Up to date"
                : "Skipped"}
            </span>
            {!isIndeterminate && <span>{clampedPct}%</span>}
          </div>
        </div>
      </div>

      <div className="updater-footer">
        {footerNote ??
          (stage === "installing"
            ? "MiniXS Launcher will close briefly and reopen in the foreground."
            : stage === "downloading" || stage === "verifying"
            ? "Please keep this window open — restarting automatically once verified."
            : "Checking for the latest launcher build...")}
      </div>
    </div>
  );

  if (standalone) {
    return <div className="updater-window-shell">{card}</div>;
  }
  if (inline) {
    return card;
  }

  return (
    <div className="modal-backdrop updater-modal-backdrop" role="dialog" aria-modal="true">
      {card}
    </div>
  );
}

export function mapProgressToSplashProps(
  progress: LauncherUpdateProgress,
  currentVersion: string,
  targetVersion?: string | null
): Omit<UpdaterSplashCardProps, "standalone" | "canDismiss" | "onDismiss"> {
  const stage: UpdaterVisualStage =
    progress.stage === "verifying"
      ? "verifying"
      : progress.stage === "installing"
      ? "installing"
      : progress.stage === "error"
      ? "error"
      : "downloading";

  const headline =
    stage === "verifying"
      ? "Verifying checksum..."
      : stage === "installing"
      ? "Installing update & restarting..."
      : stage === "error"
      ? "Update failed"
      : targetVersion
      ? `Downloading v${targetVersion}...`
      : "Downloading update...";

  return {
    stage,
    headline,
    detail: progress.message,
    percent: progress.percent,
    currentVersion,
    targetVersion: targetVersion ?? null,
  };
}

export function StartupUpdaterWindow() {
  const [stage, setStage] = useState<UpdaterVisualStage>("checking");
  const [headline, setHeadline] = useState("Checking for updates...");
  const [detail, setDetail] = useState("Connecting to GitHub Releases");
  const [percent, setPercent] = useState<number | null>(null);
  const [currentVersion, setCurrentVersion] = useState<string | null>(null);
  const [targetVersion, setTargetVersion] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | null = null;
    let bootVer = "";
    let latestVer: string | null = null;

    const openMain = async () => {
      if (cancelled) return;
      try {
        await api.finishStartupUpdater();
      } catch {
        // Fallback safety timer in Rust will reveal main
      }
    };

    (async () => {
      try {
        const boot = await api.getBootstrapState();
        if (cancelled) return;
        bootVer = boot.launcher_version;
        setCurrentVersion(boot.launcher_version);
        document.documentElement.setAttribute(
          "data-theme",
          boot.config.theme === "light" ? "light" : "dark"
        );
      } catch {
        // Continue with defaults
      }

      unlisten = await api.onLauncherUpdateProgress((ev) => {
        if (cancelled) return;
        const mapped = mapProgressToSplashProps(ev, bootVer, latestVer);
        setStage(mapped.stage);
        setHeadline(mapped.headline);
        setDetail(mapped.detail);
        setPercent(ev.percent);
      });

      const checkTimeout = new Promise<null>((resolve) =>
        window.setTimeout(() => resolve(null), 4500)
      );

      let updateInfo = null;
      try {
        updateInfo = await Promise.race([api.checkSelfUpdate(true), checkTimeout]);
      } catch {
        updateInfo = null;
      }

      if (cancelled) return;

      if (updateInfo?.update_available && updateInfo.can_auto_update) {
        latestVer = updateInfo.latest_version;
        setTargetVersion(updateInfo.latest_version);
        setStage("downloading");
        setHeadline(`Downloading v${updateInfo.latest_version}...`);
        setDetail("Preparing verified Windows update...");
        setPercent(4);
        try {
          await api.installSelfUpdate(updateInfo);
          // Rust installs and exits cleanly once verified.
          return;
        } catch (e) {
          if (cancelled) return;
          setStage("error");
          setHeadline("Could not install update");
          setDetail(String(e).slice(0, 96));
          setPercent(100);
          window.setTimeout(() => {
            void openMain();
          }, 1600);
          return;
        }
      }

      setStage("ready");
      setHeadline("Starting MiniXS Launcher...");
      setDetail(
        updateInfo?.current_version
          ? `v${updateInfo.current_version} is up to date`
          : "Launching..."
      );
      setPercent(100);
      window.setTimeout(() => {
        void openMain();
      }, 260);
    })();

    return () => {
      cancelled = true;
      if (unlisten) unlisten();
    };
  }, []);

  return (
    <UpdaterSplashCard
      stage={stage}
      headline={headline}
      detail={detail}
      percent={percent}
      currentVersion={currentVersion}
      targetVersion={targetVersion}
      standalone
      canDismiss={stage === "checking" || stage === "error"}
      onDismiss={() => {
        api.dismissStartupUpdater().catch(() => {});
      }}
    />
  );
}
