import { useState } from "react";
import {
  Download,
  ExternalLink,
  FolderOpen,
  GitCommitHorizontal,
  RefreshCw,
  Trash2,
} from "lucide-react";

import { ReleaseNotes } from "./ReleaseNotes";
import type {
  BuildToolchainStatus,
  LauncherAdvisories,
  LauncherConfig,
  MiniViReleaseInfo,
  ProcessStatusPayload,
  SourceBuildProgress,
  SourceCommitInfo,
} from "../types/launcher";

interface VersionsViewProps {
  config: LauncherConfig;
  toolchain: BuildToolchainStatus;
  processStatus: ProcessStatusPayload;
  releases: MiniViReleaseInfo[];
  releasesLoading: boolean;
  releasesError: string | null;
  commits: SourceCommitInfo[];
  commitsLoading: boolean;
  commitsError: string | null;
  buildProgress: SourceBuildProgress | null;
  advisories: LauncherAdvisories | null;
  onSelectBuild: (buildId: string) => void;
  onAddLocalBuild: () => void;
  onRemoveBuild: (buildId: string) => void;
  onFetchReleases: () => void;
  onInstallRelease: (release: MiniViReleaseInfo) => void;
  onFetchCommits: () => void;
  onBuildFromSource: (profile: "release" | "diag") => void;
  onRefreshToolchain: () => void;
  onOpenExternalUrl: (url: string) => void;
}

export function VersionsView({
  config,
  toolchain,
  processStatus,
  releases,
  releasesLoading,
  releasesError,
  commits,
  commitsLoading,
  commitsError,
  buildProgress,
  advisories,
  onSelectBuild,
  onAddLocalBuild,
  onRemoveBuild,
  onFetchReleases,
  onInstallRelease,
  onFetchCommits,
  onBuildFromSource,
  onRefreshToolchain,
  onOpenExternalUrl,
}: VersionsViewProps) {
  const [selectedTag, setSelectedTag] = useState<string>("");
  const [buildProfile, setBuildProfile] = useState<"release" | "diag">("release");

  const isBusy =
    processStatus.phase === "running" ||
    processStatus.phase === "preloading" ||
    processStatus.phase === "helper_running";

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

  const inspectedRelease =
    effectiveReleases.find((r) => r.tag_name === selectedTag) ?? recommendedRelease;

  const activeBuild = config.builds.find((b) => b.id === config.active_build_id) ?? null;

  return (
    <div className="view-shell">
      <div className="view-topbar">
        <div className="view-topbar-left">
          <h1 className="view-title">Versions</h1>
        </div>
        <div className="view-topbar-actions">
          <button
            type="button"
            className="btn"
            onClick={onAddLocalBuild}
            disabled={isBusy}
            title="Register a local MiniVI.exe binary"
          >
            <FolderOpen size={15} strokeWidth={1.5} />
            <span>Add Local .exe</span>
          </button>
          <button
            type="button"
            className="btn"
            onClick={onFetchReleases}
            disabled={releasesLoading}
          >
            <RefreshCw size={14} strokeWidth={1.5} />
            <span>{releasesLoading ? "Checking..." : "Refresh"}</span>
          </button>
        </div>
      </div>

      {buildProgress && (
        <div className="banner-stack">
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
        </div>
      )}

      <div className="split-grid wide-left">
        {/* Left Column: All Official Releases + Selected Release Notes */}
        <section className="split-pane">
          <div className="section-block">
            <div className="section-heading">
              <span>Official Releases (Androtim/MiniVI)</span>
              <span className="mono" style={{ textTransform: "none", fontWeight: 400 }}>
                {effectiveReleases.length} available
              </span>
            </div>

            {releasesError && (
              <div className="notice-strip warn">
                <div className="notice-body">
                  <span className="notice-title">Could not check GitHub Releases</span>
                  <span className="notice-text">{releasesError}</span>
                </div>
              </div>
            )}

            {effectiveReleases.length === 0 && !releasesLoading && !releasesError ? (
              <div className="flat-list">
                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">No published releases loaded</span>
                    <span className="flat-row-sub">
                      Click Refresh, build from source on the right, or add a local executable.
                    </span>
                  </div>
                </div>
              </div>
            ) : (
              <div className="flat-list">
                {effectiveReleases.slice(0, 12).map((r) => {
                  const isRec = recommendedRelease?.tag_name === r.tag_name;
                  const installed = config.builds.find(
                    (b) => b.version === r.tag_name && b.source === "github"
                  );
                  const isActive = installed != null && installed.id === config.active_build_id;
                  const isSelected = inspectedRelease?.tag_name === r.tag_name;
                  const sizeLabel = r.exe_asset
                    ? `${(r.exe_asset.size_bytes / (1024 * 1024)).toFixed(1)} MB`
                    : "No binary";

                  return (
                    <div
                      key={r.tag_name}
                      className={`flat-row top interactive ${isSelected ? "selected" : ""}`}
                      onClick={() => setSelectedTag(r.tag_name)}
                    >
                      <div className="flat-row-main">
                        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                          <span className="flat-row-title mono">{r.tag_name}</span>
                          {isRec && <span className="tag ok">Recommended</span>}
                          {!isRec && r.warning && <span className="tag err">Hold Off</span>}
                          {!isRec && !r.warning && r.prerelease && (
                            <span className="tag warn">Pre-release</span>
                          )}
                        </div>
                        <span className="flat-row-sub mono">
                          {r.published_at ? r.published_at.slice(0, 10) : "Unknown date"} · {sizeLabel}
                          {r.sha256_asset || r.exe_asset?.sha256_hint ? " · SHA-256" : ""}
                        </span>
                        {r.warning && (
                          <span
                            className="flat-row-sub"
                            style={{ color: "var(--err)", marginTop: 2 }}
                          >
                            {r.warning}
                          </span>
                        )}
                      </div>

                      <div
                        className="flat-row-control"
                        onClick={(e) => e.stopPropagation()}
                      >
                        {isActive ? (
                          <span className="tag">Active</span>
                        ) : installed ? (
                          <button
                            type="button"
                            className="btn btn-sm"
                            disabled={isBusy}
                            onClick={() => onSelectBuild(installed.id)}
                          >
                            Use
                          </button>
                        ) : (
                          <button
                            type="button"
                            className={isRec ? "btn btn-primary btn-sm" : "btn btn-sm"}
                            disabled={!r.exe_asset || isBusy || buildProgress != null}
                            onClick={() => onInstallRelease(r)}
                          >
                            <Download size={13} strokeWidth={1.5} />
                            <span>Download</span>
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {inspectedRelease && (
            <div className="section-block">
              <div className="section-heading">
                <span>Release Notes · {inspectedRelease.tag_name}</span>
                <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                  {config.builds.some(
                    (b) => b.version === inspectedRelease.tag_name && b.source === "github"
                  ) && (
                    <button
                      type="button"
                      className="link-btn"
                      disabled={!inspectedRelease.exe_asset || isBusy || buildProgress != null}
                      onClick={() => onInstallRelease(inspectedRelease)}
                    >
                      Reinstall
                    </button>
                  )}
                  <button
                    type="button"
                    className="link-btn"
                    onClick={() => onOpenExternalUrl(inspectedRelease.html_url)}
                  >
                    <span>GitHub</span>
                    <ExternalLink size={12} strokeWidth={1.5} />
                  </button>
                </div>
              </div>
              <ReleaseNotes
                body={inspectedRelease.body}
                onOpenExternalUrl={onOpenExternalUrl}
              />
            </div>
          )}
        </section>

        {/* Right Column: Installed Builds + Build from Source */}
        <section className="split-pane muted-bg">
          <div className="section-block">
            <div className="section-heading">
              <span>Installed on This PC</span>
              <span className="mono" style={{ textTransform: "none", fontWeight: 400 }}>
                {config.builds.length} installed
              </span>
            </div>

            {config.builds.length === 0 ? (
              <div className="flat-list">
                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">No MiniVI.exe installed yet</span>
                    <span className="flat-row-sub">
                      Download the recommended release on the left or add a local executable.
                    </span>
                  </div>
                </div>
              </div>
            ) : (
              <div className="flat-list">
                {config.builds.map((b) => {
                  const isActive = b.id === activeBuild?.id;
                  const sourceLabel =
                    b.source === "github"
                      ? "Release"
                      : b.source === "source"
                      ? "Source"
                      : "Local";
                  return (
                    <div key={b.id} className="flat-row">
                      <div className="flat-row-main">
                        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                          <span className={`dot ${isActive ? "ok" : ""}`} />
                          <span className="flat-row-title">{b.name}</span>
                          {isActive && <span className="tag">Active</span>}
                        </div>
                        <span className="flat-row-sub mono">
                          {sourceLabel} · {b.version} · SHA {b.sha256.slice(0, 12)}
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
            )}
          </div>

          {/* Build from Source */}
          <div className="section-block">
            <div className="section-heading">
              <span>Build from Source (main)</span>
              <button
                type="button"
                className="link-btn"
                onClick={onFetchCommits}
                disabled={commitsLoading}
              >
                <RefreshCw size={12} strokeWidth={1.5} />
                <span>{commitsLoading ? "Checking..." : "Refresh"}</span>
              </button>
            </div>

            {!toolchain.ready_to_build && (
              <div className="notice-strip warn">
                <div className="notice-body">
                  <span className="notice-title">
                    Missing {toolchain.linker_kind === "missing" ? "C++ build tools" : "Git / Rust"}
                  </span>
                  <span className="notice-text">
                    Required only if compiling MiniVI.exe locally from source.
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

            <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
              <select
                aria-label="Source build profile"
                className="select"
                value={buildProfile}
                onChange={(e) => setBuildProfile(e.target.value as "release" | "diag")}
                disabled={isBusy}
              >
                <option value="release">Release Profile</option>
                <option value="diag">Diagnostics Profile</option>
              </select>
              <button
                type="button"
                className="btn"
                disabled={!toolchain.ready_to_build || isBusy || buildProgress != null}
                onClick={() => onBuildFromSource(buildProfile)}
              >
                {toolchain.source_cloned ? "Pull & Build" : "Clone & Build"}
              </button>
              <span className="mono" style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
                {toolchain.git_available ? "git" : "no git"} ·{" "}
                {toolchain.cargo_available ? "cargo" : "no cargo"} · {toolchain.linker_kind}
              </span>
            </div>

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
                        gap: 8,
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
                        className="notes-link mono"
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
          </div>
        </section>
      </div>
    </div>
  );
}
