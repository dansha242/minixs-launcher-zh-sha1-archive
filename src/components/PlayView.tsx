import { useState } from "react";
import {
  Camera,
  ChevronDown,
  ChevronRight,
  Download,
  ExternalLink,
  FolderOpen,
  GitCommitHorizontal,
  Play,
  RefreshCw,
  Square,
  Trash2,
} from "lucide-react";

import { PreloadProgressBar } from "./PreloadProgressBar";
import type {
  BuildToolchainStatus,
  HardwareInfo,
  LauncherAdvisories,
  LauncherConfig,
  LauncherUpdateInfo,
  LauncherUpdateProgress,
  MiniViReleaseInfo,
  NavTab,
  PreflightReport,
  PreloadProgressPayload,
  ProcessStatusPayload,
  SourceBuildProgress,
  SourceCommitInfo,
} from "../types/launcher";

interface PlayViewProps {
  hardware: HardwareInfo;
  config: LauncherConfig;
  preflight: PreflightReport;
  toolchain: BuildToolchainStatus;
  processStatus: ProcessStatusPayload;
  preloadProgress: PreloadProgressPayload | null;
  releases: MiniViReleaseInfo[];
  releasesLoading: boolean;
  releasesError: string | null;
  commits: SourceCommitInfo[];
  commitsLoading: boolean;
  commitsError: string | null;
  buildProgress: SourceBuildProgress | null;
  advisories: LauncherAdvisories | null;
  launcherVersion: string;
  launcherUpdate: LauncherUpdateInfo | null;
  launcherUpdateProgress: LauncherUpdateProgress | null;
  onInstallSelfUpdate: () => void;
  onLaunchPlay: () => void;
  onSkipWarmup: () => void;
  onStopProcess: () => void;
  onCaptureScreenshot: () => void;
  capturingScreenshot: boolean;
  onSelectBuild: (buildId: string) => void;
  onSelectProfile: (profileId: string) => void;
  onAddLocalBuild: () => void;
  onRemoveBuild: (buildId: string) => void;
  onFetchReleases: () => void;
  onInstallRelease: (release: MiniViReleaseInfo) => void;
  onFetchCommits: () => void;
  onBuildFromSource: (profile: "release" | "diag") => void;
  onRefreshToolchain: () => void;
  onOpenExternalUrl: (url: string) => void;
  onNavigate: (tab: NavTab) => void;
}

function statusMeta(
  status: ProcessStatusPayload,
  ready: boolean
): { label: string; dot: string } {
  switch (status.phase) {
    case "preloading":
      return { label: "Preloading shaders", dot: "busy" };
    case "running":
      return { label: "Running", dot: "busy" };
    case "helper_running":
      return { label: status.task_label, dot: "busy" };
    case "exited_with_error":
      return { label: `Exited with error (${status.exit_code ?? "?"})`, dot: "err" };
    default:
      return ready ? { label: "Ready", dot: "ok" } : { label: "Setup incomplete", dot: "warn" };
  }
}

export function PlayView({
  config,
  preflight,
  toolchain,
  processStatus,
  preloadProgress,
  releases,
  releasesLoading,
  releasesError,
  commits,
  commitsLoading,
  commitsError,
  buildProgress,
  advisories,
  launcherVersion,
  launcherUpdate,
  launcherUpdateProgress,
  onInstallSelfUpdate,
  onLaunchPlay,
  onSkipWarmup,
  onStopProcess,
  onCaptureScreenshot,
  capturingScreenshot,
  onSelectBuild,
  onSelectProfile,
  onAddLocalBuild,
  onRemoveBuild,
  onFetchReleases,
  onInstallRelease,
  onFetchCommits,
  onBuildFromSource,
  onRefreshToolchain,
  onOpenExternalUrl,
  onNavigate,
}: PlayViewProps) {
  const [paneMode, setPaneMode] = useState<"releases" | "source">("releases");
  const [selectedTag, setSelectedTag] = useState<string>("");
  const [buildProfile, setBuildProfile] = useState<"release" | "diag">("release");

  // Progressive disclosure: keep Play clean and calm by default; auto-open only when setup/build is missing.
  const [releasesOpen, setReleasesOpen] = useState(() => config.builds.length === 0);
  const [buildsOpen, setBuildsOpen] = useState(false);
  const [preflightOpen, setPreflightOpen] = useState(() => !preflight.ready_to_play);

  const isBusy =
    processStatus.phase === "running" ||
    processStatus.phase === "preloading" ||
    processStatus.phase === "helper_running";

  const activeBuild = config.builds.find((b) => b.id === config.active_build_id) ?? null;

  // Merge live remote advisories (`advisories.json`) with release metadata so broken/recalled
  // builds or SHA-256 hashes can be flagged instantly without shipping a launcher update.
  const effectiveReleases = releases.map((r) => {
    const remoteWarning = advisories?.recalled_builds?.[r.tag_name] ?? null;
    if (remoteWarning && !r.warning) {
      return { ...r, warning: remoteWarning };
    }
    return r;
  });

  const pinnedTag = advisories?.recommended_minivi_tag?.trim() || null;
  const recommendedRelease =
    (pinnedTag ? effectiveReleases.find((r) => r.tag_name === pinnedTag) : null) ??
    effectiveReleases.find((r) => !r.prerelease && !r.warning) ??
    effectiveReleases.find((r) => !r.prerelease) ??
    effectiveReleases[0] ??
    null;
  const activeRelease =
    effectiveReleases.find((r) => r.tag_name === selectedTag) ?? recommendedRelease;
  const installedActiveRelease =
    activeBuild != null
      ? effectiveReleases.find((r) => r.tag_name === activeBuild.version) ?? null
      : null;

  const activeShaWarning = (() => {
    if (!activeBuild || !advisories) return null;
    const tagMatch = advisories.recalled_builds?.[activeBuild.version];
    if (tagMatch) return tagMatch;
    const shaLower = activeBuild.sha256.toLowerCase();
    for (const [prefix, msg] of Object.entries(advisories.recalled_shas ?? {})) {
      if (prefix && shaLower.startsWith(prefix.toLowerCase())) {
        return msg;
      }
    }
    return null;
  })();

  const activeBuildWarningText = activeShaWarning ?? installedActiveRelease?.warning ?? null;
  const isActiveBuildPrerelease = Boolean(installedActiveRelease?.prerelease);
  const isActiveBuildWarnedOrPrerelease =
    activeBuild != null && (Boolean(activeBuildWarningText) || isActiveBuildPrerelease);

  const isOnLatestRecommended =
    activeBuild != null &&
    recommendedRelease != null &&
    !isActiveBuildWarnedOrPrerelease &&
    activeBuild.version === recommendedRelease.tag_name;

  const hasStableUpdate =
    !isActiveBuildWarnedOrPrerelease &&
    activeBuild?.source === "github" &&
    recommendedRelease != null &&
    !recommendedRelease.prerelease &&
    !recommendedRelease.warning &&
    recommendedRelease.tag_name > activeBuild.version;

  const launcherSelfWarning =
    advisories?.launcher_warnings?.[launcherVersion] ??
    advisories?.launcher_warnings?.[`v${launcherVersion}`] ??
    null;

  const installedRecommendedBuild =
    recommendedRelease != null
      ? config.builds.find((b) => b.version === recommendedRelease.tag_name) ?? null
      : null;
  const latestCommit = commits[0] ?? null;
  const st = statusMeta(processStatus, preflight.ready_to_play);

  const handleSwitchToRecommended = () => {
    if (!recommendedRelease) return;
    setSelectedTag(recommendedRelease.tag_name);
    if (installedRecommendedBuild) {
      onSelectBuild(installedRecommendedBuild.id);
    } else {
      onInstallRelease(recommendedRelease);
    }
  };

  const isReleaseInstalled =
    activeRelease != null &&
    config.builds.some((b) => b.version === activeRelease.tag_name && b.source === "github");

  // Preset switcher mapping: Recommended (`default`) | PortWatch Lab (`portwatch-lab`) | Custom
  const customProfiles = config.profiles.filter(
    (p) => p.id !== "default" && p.id !== "portwatch-lab"
  );
  const activePresetMode: "default" | "portwatch-lab" | "custom" =
    config.active_profile_id === "default"
      ? "default"
      : config.active_profile_id === "portwatch-lab"
      ? "portwatch-lab"
      : "custom";

  const handlePresetClick = (mode: "default" | "portwatch-lab" | "custom") => {
    if (mode === "default" || mode === "portwatch-lab") {
      onSelectProfile(mode);
      return;
    }
    if (customProfiles.length > 0) {
      if (activePresetMode !== "custom") {
        onSelectProfile(customProfiles[0].id);
      }
    } else {
      onNavigate("settings");
    }
  };

  const s = config.launch_settings;
  const summaryParts = [
    s.console_profile === "series-s"
      ? `Series S (${s.series_s_res}p)`
      : `Series X (${
          s.resolution === "1080to1440"
            ? "1080p->1440p"
            : s.resolution === "4k"
            ? "4K"
            : "1440p"
        })`,
    s.upscaler === "dlss"
      ? `DLSS ${s.dlss_mode}`
      : s.upscaler === "fsr"
      ? "FSR"
      : "No upscaler",
    s.frame_gen === "off" ? "FG Off" : `FG ${s.frame_gen}`,
    s.ray_tracing ? "RT On" : "RT Off",
    s.fps_limit >= 1000 ? "Uncapped" : `${s.fps_limit} FPS`,
    s.mouse_keyboard ? "Keyboard + Mouse" : "Controller",
  ];

  const preflightMissingCount = preflight.items.filter(
    (i) => i.status === "missing" || i.status === "corrupt"
  ).length;

  return (
    <div className="page-wrap">
      {/* Primary Play Hero */}
      <section className="play-hero">
        <div className="play-hero-top">
          <div className="play-title-row">
            <h1 className="play-title">MiniVI</h1>
            <span className="play-status-inline">
              <span className={`dot ${st.dot}`} />
              <span>{st.label}</span>
            </span>
          </div>

          <div className="play-version-bar">
            <select
              aria-label="Active MiniVI version"
              className="select mono"
              style={{ minWidth: 200 }}
              value={config.active_build_id ?? ""}
              onChange={(e) => onSelectBuild(e.target.value)}
              disabled={config.builds.length === 0 || isBusy}
            >
              {config.builds.length === 0 ? (
                <option value="">No build installed</option>
              ) : (
                config.builds.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.name}
                  </option>
                ))
              )}
            </select>

            {isOnLatestRecommended && <span className="tag">Latest</span>}
            {!isOnLatestRecommended && isActiveBuildPrerelease && (
              <span className="tag warn">Pre-release</span>
            )}

            <button
              type="button"
              className="btn btn-ghost"
              onClick={onAddLocalBuild}
              disabled={isBusy}
              title="Select a local MiniVI.exe binary"
            >
              <FolderOpen size={15} strokeWidth={1.5} />
              <span>Local Exe</span>
            </button>
          </div>
        </div>

        <div className="play-summary-line">
          <span className="num">{summaryParts.join(" · ")}</span>
          <button
            type="button"
            className="play-summary-link"
            onClick={() => onNavigate("settings")}
          >
            Edit in Settings
          </button>
        </div>

        <div className="play-action-row">
          <div className="play-cta-group">
            {isBusy ? (
              <>
                <button type="button" className="play-cta stop" onClick={onStopProcess}>
                  <Square size={15} strokeWidth={1.5} fill="currentColor" />
                  <span>Stop</span>
                </button>
                {processStatus.phase === "running" && (
                  <button
                    type="button"
                    className="btn"
                    disabled={capturingScreenshot}
                    onClick={onCaptureScreenshot}
                    title="Capture full-resolution PNG screenshot (or press F12 in-game)"
                  >
                    <Camera size={15} strokeWidth={1.5} />
                    <span>{capturingScreenshot ? "Saving..." : "F12 Shot"}</span>
                  </button>
                )}
              </>
            ) : (
              <button
                type="button"
                className="play-cta"
                disabled={!preflight.ready_to_play}
                onClick={onLaunchPlay}
              >
                <Play size={15} strokeWidth={1.5} fill="currentColor" />
                <span>Play</span>
              </button>
            )}

            {!preflight.ready_to_play && (
              <button type="button" className="btn" onClick={() => onNavigate("setup")}>
                Finish Setup
              </button>
            )}

            {processStatus.phase === "exited_with_error" && (
              <button type="button" className="btn" onClick={() => onNavigate("logs")}>
                Inspect Crash Log
              </button>
            )}
          </div>

          <div className="play-preset-group">
            <div className="seg" role="group" aria-label="Launch preset">
              <button
                type="button"
                className={activePresetMode === "default" ? "active" : ""}
                onClick={() => handlePresetClick("default")}
                disabled={isBusy}
              >
                Recommended
              </button>
              <button
                type="button"
                className={activePresetMode === "portwatch-lab" ? "active" : ""}
                onClick={() => handlePresetClick("portwatch-lab")}
                disabled={isBusy}
              >
                PortWatch Lab
              </button>
              <button
                type="button"
                className={activePresetMode === "custom" ? "active" : ""}
                onClick={() => handlePresetClick("custom")}
                disabled={isBusy}
                title={
                  customProfiles.length > 0
                    ? "Switch to your custom profile"
                    : "Configure a custom profile in Settings"
                }
              >
                Custom
              </button>
            </div>

            {activePresetMode === "custom" && customProfiles.length > 0 && (
              <select
                aria-label="Custom profile"
                className="select"
                value={config.active_profile_id}
                onChange={(e) => onSelectProfile(e.target.value)}
                disabled={isBusy}
              >
                {customProfiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
            )}
          </div>
        </div>
      </section>

      {/* Contextual Advisories & Warnings (only shown when relevant) */}
      {advisories?.global_banner?.message && (
        <div
          className={`notice-strip ${
            advisories.global_banner.severity === "error"
              ? "err"
              : advisories.global_banner.severity === "warn"
              ? "warn"
              : ""
          }`}
        >
          <div className="notice-body">
            {advisories.global_banner.title && (
              <span className="notice-title">{advisories.global_banner.title}</span>
            )}
            <span className="notice-text">{advisories.global_banner.message}</span>
          </div>
        </div>
      )}

      {launcherSelfWarning && (
        <div className="notice-strip err">
          <div className="notice-body">
            <span className="notice-title">Launcher Advisory (v{launcherVersion})</span>
            <span className="notice-text">{launcherSelfWarning}</span>
          </div>
          {launcherUpdate?.update_available && (
            <button
              type="button"
              className="btn btn-primary"
              disabled={launcherUpdateProgress != null}
              onClick={onInstallSelfUpdate}
            >
              Update to v{launcherUpdate.latest_version}
            </button>
          )}
        </div>
      )}

      {isActiveBuildWarnedOrPrerelease && activeBuild && (
        <div className={`notice-strip ${activeBuildWarningText ? "err" : "warn"}`}>
          <div className="notice-body">
            <span className="notice-title">
              {activeBuildWarningText
                ? `Hold-off notice on ${activeBuild.version}`
                : `Pre-release build active (${activeBuild.version})`}
            </span>
            <span className="notice-text">
              {activeBuildWarningText ??
                "This pre-release build is not recommended for regular play and may contain regressions."}
            </span>
          </div>
          {recommendedRelease && recommendedRelease.tag_name !== activeBuild.version && (
            <button
              type="button"
              className="btn"
              disabled={isBusy || buildProgress != null}
              onClick={handleSwitchToRecommended}
            >
              Switch to {recommendedRelease.tag_name}
            </button>
          )}
        </div>
      )}

      {hasStableUpdate && recommendedRelease && (
        <div className="notice-strip accent">
          <div className="notice-body">
            <span className="notice-title">
              MiniVI <span className="mono">{recommendedRelease.tag_name}</span> is available
            </span>
            <span className="notice-text">
              Newer stable release ready to download and verify via SHA-256.
            </span>
          </div>
          <button
            type="button"
            className="btn"
            disabled={isBusy || buildProgress != null}
            onClick={handleSwitchToRecommended}
          >
            <Download size={14} strokeWidth={1.5} />
            <span>Update to {recommendedRelease.tag_name}</span>
          </button>
        </div>
      )}

      {config.active_profile_id === "portwatch-lab" && (
        <div className="notice-strip">
          <div className="notice-body">
            <span className="notice-title">PortWatch Lab preset active</span>
            <span className="notice-text">
              1440p to 4K, Quality upscaler, Frame Gen Off, Fullscreen, F3 overlay On. Press{" "}
              <span className="mono">F12</span> in-world for a 3840x2160 capture (enable DSR/VSR on
              1080p/1440p displays).
            </span>
          </div>
        </div>
      )}

      {preloadProgress?.active && (
        <PreloadProgressBar
          progress={preloadProgress}
          onStop={onStopProcess}
          onSkip={onSkipWarmup}
        />
      )}

      {buildProgress && (
        <div className="preload-banner">
          <div className="preload-banner-top">
            <span className="preload-banner-title">{buildProgress.message}</span>
            <span className="preload-banner-stats mono">
              <strong>{Math.round(buildProgress.percent)}%</strong>
            </span>
          </div>
          <div className="progress-bar">
            <div
              className="progress-bar-fill"
              style={{ width: `${Math.min(100, Math.max(0, buildProgress.percent))}%` }}
            />
          </div>
        </div>
      )}

      {/* Expandable Technical Sections */}
      <div className="disclosure-list">
        {/* 1. Releases & Source */}
        <section className="disclosure-item">
          <button
            type="button"
            className="disclosure-trigger"
            aria-expanded={releasesOpen}
            onClick={() => setReleasesOpen((v) => !v)}
          >
            <span className="disclosure-trigger-left">
              {releasesOpen ? (
                <ChevronDown size={16} strokeWidth={1.5} />
              ) : (
                <ChevronRight size={16} strokeWidth={1.5} />
              )}
              <span>Releases &amp; Source Builds</span>
            </span>
            <span className="disclosure-trigger-meta mono">
              {recommendedRelease
                ? `Recommended ${recommendedRelease.tag_name}`
                : releasesLoading
                ? "Checking..."
                : "Androtim/MiniVI"}
            </span>
          </button>

          {releasesOpen && (
            <div className="disclosure-body">
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 10,
                  flexWrap: "wrap",
                }}
              >
                <div className="seg">
                  <button
                    type="button"
                    className={paneMode === "releases" ? "active" : ""}
                    onClick={() => setPaneMode("releases")}
                  >
                    Releases (v*)
                  </button>
                  <button
                    type="button"
                    className={paneMode === "source" ? "active" : ""}
                    onClick={() => setPaneMode("source")}
                  >
                    Build from Source
                  </button>
                </div>

                {paneMode === "releases" ? (
                  <button
                    type="button"
                    className="btn btn-ghost btn-sm"
                    onClick={onFetchReleases}
                    disabled={releasesLoading}
                  >
                    <RefreshCw size={13} strokeWidth={1.5} />
                    <span>{releasesLoading ? "Checking..." : "Refresh"}</span>
                  </button>
                ) : (
                  <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                    <select
                      aria-label="Build profile"
                      className="select"
                      value={buildProfile}
                      onChange={(e) => setBuildProfile(e.target.value as "release" | "diag")}
                      disabled={isBusy}
                    >
                      <option value="release">Release</option>
                      <option value="diag">Diagnostics</option>
                    </select>
                    <button
                      type="button"
                      className="btn btn-primary"
                      disabled={!toolchain.ready_to_build || isBusy || buildProgress != null}
                      onClick={() => onBuildFromSource(buildProfile)}
                    >
                      {toolchain.source_cloned ? "Pull & Build" : "Clone & Build"}
                    </button>
                    <button
                      type="button"
                      className="btn btn-ghost btn-sm"
                      onClick={onFetchCommits}
                      disabled={commitsLoading}
                    >
                      <RefreshCw size={13} strokeWidth={1.5} />
                    </button>
                  </div>
                )}
              </div>

              {paneMode === "releases" ? (
                <>
                  {releasesError && (
                    <div style={{ fontSize: 12, color: "var(--warn)" }}>
                      Could not check GitHub Releases ({releasesError}).
                    </div>
                  )}

                  {activeRelease ? (
                    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                      <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                        <select
                          aria-label="Release version"
                          className="select mono"
                          style={{ minWidth: 220 }}
                          value={activeRelease.tag_name}
                          onChange={(e) => setSelectedTag(e.target.value)}
                        >
                          {effectiveReleases.map((r) => {
                            const isRec = recommendedRelease?.tag_name === r.tag_name;
                            const suffix = isRec
                              ? " (recommended)"
                              : r.warning
                              ? " (warning)"
                              : r.prerelease
                              ? " (pre-release)"
                              : "";
                            return (
                              <option key={r.tag_name} value={r.tag_name}>
                                {r.tag_name}
                                {suffix}
                              </option>
                            );
                          })}
                        </select>

                        <button
                          type="button"
                          className={
                            activeRelease.prerelease || activeRelease.warning
                              ? "btn"
                              : "btn btn-primary"
                          }
                          disabled={!activeRelease.exe_asset || isBusy || buildProgress != null}
                          onClick={() => onInstallRelease(activeRelease)}
                        >
                          <Download size={14} strokeWidth={1.5} />
                          <span>
                            {isReleaseInstalled
                              ? `Reinstall ${activeRelease.tag_name}`
                              : `Download ${activeRelease.exe_asset?.name ?? "MiniVI.exe"}`}
                          </span>
                        </button>

                        <button
                          type="button"
                          className="btn btn-ghost"
                          onClick={() => onOpenExternalUrl(activeRelease.html_url)}
                        >
                          <ExternalLink size={14} strokeWidth={1.5} />
                          <span>Release Notes</span>
                        </button>
                      </div>

                      {(activeRelease.warning || activeRelease.prerelease) && (
                        <div className={`notice-strip ${activeRelease.warning ? "err" : "warn"}`}>
                          <div className="notice-body">
                            <span className="notice-title">
                              {activeRelease.warning
                                ? `Warning on ${activeRelease.tag_name}`
                                : `Pre-release (${activeRelease.tag_name})`}
                            </span>
                            <span className="notice-text">
                              {activeRelease.warning ??
                                "Marked as a pre-release and not auto-recommended."}
                            </span>
                          </div>
                          {recommendedRelease &&
                            recommendedRelease.tag_name !== activeRelease.tag_name && (
                              <button
                                type="button"
                                className="btn btn-sm"
                                disabled={isBusy || buildProgress != null}
                                onClick={handleSwitchToRecommended}
                              >
                                Switch to {recommendedRelease.tag_name}
                              </button>
                            )}
                        </div>
                      )}

                      <div
                        className="mono"
                        style={{
                          fontSize: 11.5,
                          color: "var(--text-muted)",
                          display: "flex",
                          gap: 14,
                          flexWrap: "wrap",
                        }}
                      >
                        <span>
                          {activeRelease.exe_asset
                            ? `${activeRelease.exe_asset.name} (${(
                                activeRelease.exe_asset.size_bytes /
                                (1024 * 1024)
                              ).toFixed(1)} MB)`
                            : "Missing MiniVI.exe"}
                        </span>
                        <span>
                          {activeRelease.sha256_asset
                            ? activeRelease.sha256_asset.name
                            : activeRelease.exe_asset?.sha256_hint
                            ? "SHA-256 verified"
                            : "Unverified"}
                        </span>
                        {activeRelease.published_at && (
                          <span>{activeRelease.published_at.slice(0, 10)}</span>
                        )}
                      </div>

                      {activeRelease.body && (
                        <div className="release-notes-box">{activeRelease.body.trim()}</div>
                      )}
                    </div>
                  ) : (
                    !releasesLoading &&
                    !releasesError && (
                      <div className="flat-list">
                        <div className="flat-row">
                          <div className="flat-row-main">
                            <span className="flat-row-title">
                              No published v* releases found on Androtim/MiniVI
                            </span>
                            <span className="flat-row-sub">
                              Switch to Build from Source or select a local executable.
                            </span>
                          </div>
                          <button
                            type="button"
                            className="btn"
                            onClick={() => setPaneMode("source")}
                          >
                            Build Source
                          </button>
                        </div>
                      </div>
                    )
                  )}
                </>
              ) : (
                <>
                  {!toolchain.ready_to_build && (
                    <div className="notice-strip warn">
                      <div className="notice-body">
                        <span className="notice-title">
                          Missing build prerequisite (
                          {toolchain.linker_kind === "missing" ? "C++ linker" : "Git / Rust"})
                        </span>
                        <span className="notice-text">
                          Install the required toolchain to compile MiniVI.exe locally.
                        </span>
                      </div>
                      <div style={{ display: "flex", gap: 6 }}>
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() =>
                            onOpenExternalUrl(
                              !toolchain.git_available
                                ? "https://git-scm.com/download/win"
                                : !toolchain.cargo_available
                                ? "https://rustup.rs/"
                                : "https://visualstudio.microsoft.com/visual-cpp-build-tools/"
                            )
                          }
                        >
                          Install
                        </button>
                        <button type="button" className="btn btn-sm" onClick={onRefreshToolchain}>
                          Recheck
                        </button>
                      </div>
                    </div>
                  )}

                  {commitsError && (
                    <div style={{ fontSize: 12, color: "var(--warn)" }}>
                      Could not reach GitHub commits ({commitsError}).
                    </div>
                  )}

                  <div className="flat-list">
                    {commits.length === 0 && !commitsLoading ? (
                      <div className="flat-row">
                        <span className="flat-row-sub">No recent commits loaded.</span>
                      </div>
                    ) : (
                      commits.slice(0, 6).map((c) => (
                        <div key={c.sha} className="flat-row">
                          <div
                            style={{
                              display: "flex",
                              alignItems: "center",
                              gap: 9,
                              minWidth: 0,
                              flex: 1,
                            }}
                          >
                            <GitCommitHorizontal
                              size={14}
                              strokeWidth={1.5}
                              style={{ color: "var(--text-muted)", flexShrink: 0 }}
                            />
                            <button
                              type="button"
                              className="mono play-summary-link"
                              style={{ fontSize: 12, flexShrink: 0 }}
                              onClick={() => onOpenExternalUrl(c.html_url)}
                              title="Open commit on GitHub"
                            >
                              {c.short_sha}
                            </button>
                            <span
                              className="flat-row-title"
                              style={{
                                overflow: "hidden",
                                textOverflow: "ellipsis",
                                whiteSpace: "nowrap",
                              }}
                            >
                              {c.message}
                            </span>
                          </div>
                          <span
                            className="mono"
                            style={{ fontSize: 11.5, color: "var(--text-muted)", flexShrink: 0 }}
                          >
                            {c.date.slice(0, 10)}
                          </span>
                        </div>
                      ))
                    )}
                  </div>

                  <div
                    className="mono"
                    style={{
                      fontSize: 11.5,
                      color: "var(--text-muted)",
                      display: "flex",
                      justifyContent: "space-between",
                    }}
                  >
                    <span>
                      Toolchain: {toolchain.git_available ? "git" : "no git"} ·{" "}
                      {toolchain.cargo_available ? "cargo" : "no cargo"} · {toolchain.linker_kind}
                    </span>
                    {latestCommit && <span>HEAD {latestCommit.short_sha}</span>}
                  </div>
                </>
              )}
            </div>
          )}
        </section>

        {/* 2. Installed Builds (SHA-256 & management tucked cleanly here) */}
        {config.builds.length > 0 && (
          <section className="disclosure-item">
            <button
              type="button"
              className="disclosure-trigger"
              aria-expanded={buildsOpen}
              onClick={() => setBuildsOpen((v) => !v)}
            >
              <span className="disclosure-trigger-left">
                {buildsOpen ? (
                  <ChevronDown size={16} strokeWidth={1.5} />
                ) : (
                  <ChevronRight size={16} strokeWidth={1.5} />
                )}
                <span>Installed Builds</span>
              </span>
              <span className="disclosure-trigger-meta mono">
                {config.builds.length} installed
              </span>
            </button>

            {buildsOpen && (
              <div className="disclosure-body">
                <div className="flat-list">
                  {config.builds.map((b) => {
                    const isActive = b.id === config.active_build_id;
                    return (
                      <div key={b.id} className="flat-row">
                        <div className="flat-row-main">
                          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                            <span className={`dot ${isActive ? "ok" : ""}`} />
                            <span className="flat-row-title">{b.name}</span>
                            {isActive && <span className="tag">Active</span>}
                          </div>
                          <span className="flat-row-sub mono">
                            {b.version} · SHA {b.sha256.slice(0, 12)}
                          </span>
                        </div>
                        <div className="flat-row-control">
                          {!isActive && (
                            <button
                              type="button"
                              className="btn btn-sm"
                              onClick={() => onSelectBuild(b.id)}
                              disabled={isBusy}
                            >
                              Use
                            </button>
                          )}
                          <button
                            type="button"
                            className="icon-btn"
                            onClick={() => onRemoveBuild(b.id)}
                            disabled={isBusy}
                            title="Remove from list"
                            aria-label={`Remove ${b.name}`}
                          >
                            <Trash2 size={14} strokeWidth={1.5} />
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            )}
          </section>
        )}

        {/* 3. Preflight Summary */}
        <section className="disclosure-item">
          <button
            type="button"
            className="disclosure-trigger"
            aria-expanded={preflightOpen}
            onClick={() => setPreflightOpen((v) => !v)}
          >
            <span className="disclosure-trigger-left">
              {preflightOpen ? (
                <ChevronDown size={16} strokeWidth={1.5} />
              ) : (
                <ChevronRight size={16} strokeWidth={1.5} />
              )}
              <span>Preflight Checks</span>
            </span>
            <span className="disclosure-trigger-meta">
              <span className={`dot ${preflight.ready_to_play ? "ok" : "warn"}`} />
              <span>
                {preflight.ready_to_play
                  ? "All required checks passed"
                  : `${preflightMissingCount} item${preflightMissingCount === 1 ? "" : "s"} need attention`}
              </span>
            </span>
          </button>

          {preflightOpen && (
            <div className="disclosure-body">
              <div className="flat-list">
                {preflight.items.map((item) => {
                  const dot =
                    item.status === "ok"
                      ? "ok"
                      : item.status === "missing" || item.status === "corrupt"
                      ? "err"
                      : item.status === "warning"
                      ? "warn"
                      : "";
                  return (
                    <div key={item.id} className="flat-row">
                      <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                        <span className={`dot ${dot}`} />
                        <span className="flat-row-title">{item.label}</span>
                      </div>
                      <span
                        style={{
                          fontSize: 12,
                          color:
                            item.status === "missing" || item.status === "corrupt"
                              ? "var(--err)"
                              : "var(--text-secondary)",
                          whiteSpace: "nowrap",
                        }}
                      >
                        {item.status === "ok"
                          ? "Ready"
                          : item.status === "optional"
                          ? "Optional"
                          : item.status === "warning"
                          ? "Recommended"
                          : item.status === "corrupt"
                          ? "Corrupt"
                          : "Missing"}
                      </span>
                    </div>
                  );
                })}
              </div>
              <div>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => onNavigate("setup")}
                >
                  Open Setup
                </button>
              </div>
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
