import {
  ArrowRight,
  Camera,
  Download,
  ExternalLink,
  FolderOpen,
  Play,
  SlidersHorizontal,
  Square,
} from "lucide-react";

import { PreloadProgressBar } from "./PreloadProgressBar";
import { ReleaseNotes } from "./ReleaseNotes";
import type {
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
} from "../types/launcher";

interface PlayViewProps {
  hardware: HardwareInfo;
  config: LauncherConfig;
  preflight: PreflightReport;
  processStatus: ProcessStatusPayload;
  preloadProgress: PreloadProgressPayload | null;
  releases: MiniViReleaseInfo[];
  releasesLoading: boolean;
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
  onPickTitleDir: () => void;
  onInstallRelease: (release: MiniViReleaseInfo) => void;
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
      return ready ? { label: "Ready", dot: "ok" } : { label: "Setup required", dot: "warn" };
  }
}

export function PlayView({
  hardware,
  config,
  preflight,
  processStatus,
  preloadProgress,
  releases,
  releasesLoading,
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
  onPickTitleDir,
  onInstallRelease,
  onOpenExternalUrl,
  onNavigate,
}: PlayViewProps) {
  const isBusy =
    processStatus.phase === "running" ||
    processStatus.phase === "preloading" ||
    processStatus.phase === "helper_running";

  const activeBuild = config.builds.find((b) => b.id === config.active_build_id) ?? null;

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

  const installedActiveRelease =
    activeBuild != null
      ? effectiveReleases.find((r) => r.tag_name === activeBuild.version) ?? null
      : null;

  const featuredRelease = installedActiveRelease ?? recommendedRelease;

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

  const handleSwitchToRecommended = () => {
    if (!recommendedRelease) return;
    if (installedRecommendedBuild) {
      onSelectBuild(installedRecommendedBuild.id);
    } else {
      onInstallRelease(recommendedRelease);
    }
  };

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

  const st = statusMeta(processStatus, preflight.ready_to_play);
  const s = config.launch_settings;

  const profileSummary =
    s.console_profile === "series-s"
      ? `Series S (${s.series_s_res}p)`
      : `Series X (${
          s.resolution === "1080to1440"
            ? "1080p -> 1440p"
            : s.resolution === "4k"
            ? "4K (2160p)"
            : "1440p Native"
        })`;
  const upscalerSummary =
    s.upscaler === "dlss"
      ? `DLSS ${s.dlss_mode[0]?.toUpperCase() ?? ""}${s.dlss_mode.slice(1)}`
      : s.upscaler === "fsr"
      ? "FSR"
      : "Off";
  const fgSummary =
    s.frame_gen === "off"
      ? "Off"
      : `${s.frame_gen.toUpperCase()} (${s.frame_gen_type.toUpperCase()})`;

  const hasBanners =
    !preflight.ready_to_play ||
    Boolean(advisories?.global_banner?.message) ||
    Boolean(launcherSelfWarning) ||
    isActiveBuildWarnedOrPrerelease ||
    config.active_profile_id === "portwatch-lab" ||
    Boolean(preloadProgress?.active) ||
    Boolean(buildProgress);

  return (
    <div className="view-shell">
      {/* Full-Width Architectural Header Band */}
      <header className="play-header-band">
        <div className="play-header-left">
          <div className="play-title-row">
            <h1 className="play-title">MiniVI</h1>
            <span className="play-status-inline">
              <span className={`dot ${st.dot}`} />
              <span>{st.label}</span>
            </span>
          </div>
          <span className="play-hw-line mono">
            {hardware.gpu.name} · {hardware.gpu.vram_gb_label} VRAM
          </span>
        </div>

        <div className="play-header-right">
          {activeBuild && (
            <span className="mono" style={{ fontSize: 12.5, color: "var(--text-secondary)" }}>
              {activeBuild.version}
            </span>
          )}
          {isOnLatestRecommended && <span className="tag">Latest</span>}
          {!isOnLatestRecommended && isActiveBuildPrerelease && (
            <span className="tag warn">Pre-release</span>
          )}
        </div>
      </header>

      {/* Full-Width Docked Launch Bar (Steam / Minecraft Launcher Ergonomics) */}
      <section className="launch-bar">
        <div className="launch-bar-left">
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
              <Play size={16} strokeWidth={1.5} fill="currentColor" />
              <span>Play</span>
            </button>
          )}

          <select
            aria-label="Installed MiniVI version"
            className="select mono"
            style={{ minWidth: 205 }}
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

          <span className="launch-divider" aria-hidden="true" />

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
                  : "Create a custom profile in Settings"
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

        <div className="launch-bar-right">
          {hasStableUpdate && recommendedRelease && (
            <button
              type="button"
              className="btn"
              disabled={isBusy || buildProgress != null}
              onClick={handleSwitchToRecommended}
              title={`Download and switch to ${recommendedRelease.tag_name}`}
            >
              <Download size={14} strokeWidth={1.5} />
              <span>Update to {recommendedRelease.tag_name}</span>
            </button>
          )}
          {processStatus.phase === "exited_with_error" && (
            <button type="button" className="btn" onClick={() => onNavigate("logs")}>
              Inspect Crash Log
            </button>
          )}
          <button
            type="button"
            className="btn btn-ghost"
            onClick={() => onNavigate("settings")}
            title="Configure graphics and controls"
          >
            <SlidersHorizontal size={15} strokeWidth={1.5} />
            <span>Settings</span>
          </button>
        </div>
      </section>

      {/* Contextual Action Strips (rendered ONLY when needed) */}
      {hasBanners && (
        <div className="banner-stack">
          {!preflight.ready_to_play && (
            <div className="notice-strip warn">
              <div className="notice-body">
                <span className="notice-title">Finish quick setup to start playing</span>
                <span className="notice-text">
                  {!preflight.title_dir_valid && !preflight.build_valid
                    ? "Select your title folder and download the recommended MiniVI build."
                    : !preflight.title_dir_valid
                    ? "Select your title folder (read-only, never modified)."
                    : "Download the recommended MiniVI.exe build or select a local executable."}
                </span>
              </div>
              <div style={{ display: "flex", gap: 8, flexShrink: 0 }}>
                {!preflight.title_dir_valid && (
                  <button type="button" className="btn btn-primary" onClick={onPickTitleDir}>
                    <FolderOpen size={14} strokeWidth={1.5} />
                    <span>Select Title Folder</span>
                  </button>
                )}
                {!preflight.build_valid && recommendedRelease && (
                  <button
                    type="button"
                    className="btn btn-primary"
                    disabled={isBusy || buildProgress != null}
                    onClick={() => onInstallRelease(recommendedRelease)}
                  >
                    <Download size={14} strokeWidth={1.5} />
                    <span>Download {recommendedRelease.tag_name}</span>
                  </button>
                )}
                <button type="button" className="btn" onClick={() => onNavigate("files")}>
                  Files &amp; Runtime
                </button>
              </div>
            </div>
          )}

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
                    "Pre-release builds are not recommended for regular play and may contain regressions."}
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

          {config.active_profile_id === "portwatch-lab" && (
            <div className="notice-strip">
              <div className="notice-body">
                <span className="notice-title">PortWatch Lab preset active</span>
                <span className="notice-text">
                  1440p to 4K, Quality upscaler, Frame Gen Off, Fullscreen, F3 overlay On. Press{" "}
                  <span className="mono">F12</span> in-world for a 3840x2160 capture (enable DSR/VSR
                  on 1080p/1440p screens).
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
        </div>
      )}

      {/* Full-Width 2-Column Content Area: Patch Notes (Left) + At-a-Glance Setup (Right) */}
      <div className="split-grid wide-left">
        {/* Left Main Column: Formatted Release Notes */}
        <section className="split-pane">
          <div className="section-block">
            <div className="section-heading">
              <span>
                {featuredRelease
                  ? `What's New · ${featuredRelease.tag_name}`
                  : "Release Notes"}
              </span>
              <div style={{ display: "flex", alignItems: "center", gap: 14 }}>
                {featuredRelease && (
                  <button
                    type="button"
                    className="link-btn"
                    onClick={() => onOpenExternalUrl(featuredRelease.html_url)}
                  >
                    <span>GitHub</span>
                    <ExternalLink size={12} strokeWidth={1.5} />
                  </button>
                )}
                <button
                  type="button"
                  className="link-btn"
                  onClick={() => onNavigate("versions")}
                >
                  <span>All Versions</span>
                  <ArrowRight size={13} strokeWidth={1.5} />
                </button>
              </div>
            </div>

            {featuredRelease ? (
              <>
                <div
                  className="mono"
                  style={{
                    fontSize: 11.5,
                    color: "var(--text-muted)",
                    display: "flex",
                    gap: 14,
                    flexWrap: "wrap",
                    paddingBottom: 6,
                    borderBottom: "1px solid var(--border)",
                  }}
                >
                  {featuredRelease.published_at && (
                    <span>Published {featuredRelease.published_at.slice(0, 10)}</span>
                  )}
                  {featuredRelease.exe_asset && (
                    <span>
                      {featuredRelease.exe_asset.name} (
                      {(featuredRelease.exe_asset.size_bytes / (1024 * 1024)).toFixed(1)} MB)
                    </span>
                  )}
                  <span>
                    {featuredRelease.sha256_asset || featuredRelease.exe_asset?.sha256_hint
                      ? "SHA-256 verified"
                      : "Unverified"}
                  </span>
                </div>
                <ReleaseNotes
                  body={featuredRelease.body}
                  onOpenExternalUrl={onOpenExternalUrl}
                />
              </>
            ) : (
              <p className="notes-p" style={{ color: "var(--text-muted)" }}>
                {releasesLoading
                  ? "Checking Androtim/MiniVI for published releases..."
                  : "No release notes loaded yet. Open Versions to download a release or build from source."}
              </p>
            )}
          </div>
        </section>

        {/* Right Side Column: Launch Setup & Readiness At a Glance */}
        <section className="split-pane muted-bg">
          <div className="section-block">
            <div className="section-heading">
              <span>Launch Setup</span>
              <button
                type="button"
                className="link-btn"
                onClick={() => onNavigate("settings")}
              >
                <span>Configure</span>
                <ArrowRight size={13} strokeWidth={1.5} />
              </button>
            </div>
            <div className="kv-list">
              <div className="kv-row">
                <span className="kv-label">Profile</span>
                <span className="kv-value mono">{profileSummary}</span>
              </div>
              <div className="kv-row">
                <span className="kv-label">Upscaler</span>
                <span className="kv-value">{upscalerSummary}</span>
              </div>
              <div className="kv-row">
                <span className="kv-label">Frame Generation</span>
                <span className="kv-value">{fgSummary}</span>
              </div>
              <div className="kv-row">
                <span className="kv-label">Ray Tracing</span>
                <span className="kv-value">{s.ray_tracing ? "On" : "Off"}</span>
              </div>
              <div className="kv-row">
                <span className="kv-label">Controls</span>
                <span className="kv-value">
                  {s.mouse_keyboard ? "Keyboard + Mouse" : "Controller"}
                </span>
              </div>
              <div className="kv-row">
                <span className="kv-label">FPS Cap</span>
                <span className="kv-value mono">
                  {s.fps_limit >= 1000 ? "Uncapped" : `${s.fps_limit} FPS`}
                </span>
              </div>
              <div className="kv-row">
                <span className="kv-label">Display</span>
                <span className="kv-value">{s.fullscreen ? "Fullscreen" : "Windowed"}</span>
              </div>
            </div>
          </div>

          <div className="section-block">
            <div className="section-heading">
              <span>System Readiness</span>
              <button
                type="button"
                className="link-btn"
                onClick={() => onNavigate("files")}
              >
                <span>Files &amp; Runtime</span>
                <ArrowRight size={13} strokeWidth={1.5} />
              </button>
            </div>
            <div className="kv-list">
              {preflight.items.map((item) => {
                const dot =
                  item.status === "ok"
                    ? "ok"
                    : item.status === "missing" || item.status === "corrupt"
                    ? "err"
                    : item.status === "warning"
                    ? "warn"
                    : "";
                const label =
                  item.status === "ok"
                    ? "Ready"
                    : item.status === "optional"
                    ? "Optional"
                    : item.status === "warning"
                    ? "Recommended"
                    : item.status === "corrupt"
                    ? "Corrupt"
                    : "Missing";
                return (
                  <div key={item.id} className="kv-row">
                    <span
                      className="kv-label"
                      style={{ display: "inline-flex", alignItems: "center", gap: 8 }}
                    >
                      <span className={`dot ${dot}`} />
                      <span>{item.label}</span>
                    </span>
                    <span
                      className="kv-value"
                      style={{
                        color:
                          item.status === "missing" || item.status === "corrupt"
                            ? "var(--err)"
                            : item.status === "ok"
                            ? "var(--text-primary)"
                            : "var(--text-secondary)",
                      }}
                    >
                      {label}
                    </span>
                  </div>
                );
              })}
            </div>
          </div>
        </section>
      </div>
    </div>
  );
}
