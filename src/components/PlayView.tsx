import { useState } from "react";
import {
  ArrowUpCircle,
  CheckCircle2,
  Cpu,
  ExternalLink,
  FolderOpen,
  GitBranch,
  Hammer,
  HardDrive,
  Monitor,
  Play,
  RefreshCw,
  Square,
  Trash2,
  Wrench,
  XCircle,
} from "lucide-react";

import type {
  BuildToolchainStatus,
  HardwareInfo,
  LauncherConfig,
  LauncherUpdateInfo,
  NavTab,
  PreflightReport,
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
  commits: SourceCommitInfo[];
  commitsLoading: boolean;
  commitsError: string | null;
  buildProgress: SourceBuildProgress | null;
  launcherUpdate: LauncherUpdateInfo | null;
  onLaunchPlay: () => void;
  onStopProcess: () => void;
  onSelectBuild: (buildId: string) => void;
  onSelectProfile: (profileId: string) => void;
  onAddLocalBuild: () => void;
  onRemoveBuild: (buildId: string) => void;
  onFetchCommits: () => void;
  onBuildFromSource: (profile: "release" | "diag") => void;
  onRefreshToolchain: () => void;
  onOpenExternalUrl: (url: string) => void;
  onNavigate: (tab: NavTab) => void;
}

function statusPillMeta(
  status: ProcessStatusPayload,
  readyToPlay: boolean
): { label: string; cls: string } {
  switch (status.phase) {
    case "preloading":
      return { label: "Preloading", cls: "busy" };
    case "running":
      return { label: "Running", cls: "busy" };
    case "helper_running":
      return { label: status.task_label, cls: "busy" };
    case "exited_with_error":
      return { label: "Exited with error", cls: "err" };
    case "exited_ok":
      return { label: "Ready", cls: "ok" };
    default:
      return readyToPlay
        ? { label: "Ready", cls: "ok" }
        : { label: "Setup required", cls: "warn" };
  }
}

function tierMeta(tier: string): { label: string; filled: number; tone: string } {
  switch (tier) {
    case "low8_gb":
      return { label: "8 GB Headroom Tier", filled: 1, tone: "filled" };
    case "mid10_to12_gb":
      return { label: "10-12 GB Tier", filled: 2, tone: "filled" };
    case "high16_gb_plus":
      return { label: "16 GB+ Unrestricted", filled: 3, tone: "filled-ok" };
    default:
      return { label: tier, filled: 1, tone: "filled" };
  }
}

export function PlayView({
  hardware,
  config,
  preflight,
  toolchain,
  processStatus,
  commits,
  commitsLoading,
  commitsError,
  buildProgress,
  launcherUpdate,
  onLaunchPlay,
  onStopProcess,
  onSelectBuild,
  onSelectProfile,
  onAddLocalBuild,
  onRemoveBuild,
  onFetchCommits,
  onBuildFromSource,
  onRefreshToolchain,
  onOpenExternalUrl,
  onNavigate,
}: PlayViewProps) {
  const [buildProfile, setBuildProfile] = useState<"release" | "diag">("release");

  const isBusy =
    processStatus.phase === "running" ||
    processStatus.phase === "preloading" ||
    processStatus.phase === "helper_running";

  const pill = statusPillMeta(processStatus, preflight.ready_to_play);
  const activeBuild = config.builds.find((b) => b.id === config.active_build_id) ?? null;
  const latestCommit = commits[0] ?? null;
  const tier = tierMeta(hardware.gpu.vram_tier);

  const isUpToDate =
    latestCommit != null &&
    toolchain.local_head_sha != null &&
    latestCommit.short_sha.startsWith(toolchain.local_head_sha);

  const s = config.launch_settings;
  const profileChip =
    s.console_profile === "series-s"
      ? `Series S · ${s.series_s_res}p`
      : `Series X · ${
          s.resolution === "1080to1440"
            ? "1080p -> 1440p"
            : s.resolution === "4k"
            ? "4K 2160p"
            : "1440p Native"
        }`;

  const upscalerChip =
    s.upscaler === "dlss"
      ? `DLSS ${s.dlss_mode.toUpperCase()}`
      : s.upscaler === "fsr"
      ? "FSR / Built-in"
      : "Upscaler Off";

  const fgChip = s.frame_gen === "off" ? "Frame Gen Off" : `Frame Gen ${s.frame_gen.toUpperCase()}`;

  return (
    <>
      <div className="page-header">
        <div>
          <h1 className="page-title">Play</h1>
          <p className="page-subtitle">
            Build MiniVI locally from source, switch saved tester profiles, and launch in one click.
          </p>
        </div>
        <div className={`status-pill ${pill.cls}`}>
          <span className="status-dot" />
          <span>{pill.label}</span>
        </div>
      </div>

      {launcherUpdate?.update_available && (
        <div className="banner accent">
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <ArrowUpCircle size={17} color="var(--accent)" />
            <div>
              <strong>MiniVI Launcher v{launcherUpdate.latest_version} is available</strong>
              <span style={{ color: "var(--text-secondary)", marginLeft: 8, fontSize: 12.5 }}>
                You are running v{launcherUpdate.current_version}.
              </span>
            </div>
          </div>
          <button
            type="button"
            className="btn btn-primary btn-sm"
            onClick={() => onOpenExternalUrl(launcherUpdate.release_url)}
          >
            <ExternalLink size={12} />
            <span>Get Launcher Update</span>
          </button>
        </div>
      )}

      {/* Hero Launch Deck */}
      <section className="card hero-card">
        <div className="hero-top">
          <div className="hero-actions">
            {isBusy ? (
              <button type="button" className="play-btn danger" onClick={onStopProcess}>
                <Square size={16} fill="currentColor" />
                <span>Stop</span>
              </button>
            ) : (
              <button
                type="button"
                className="play-btn"
                disabled={!preflight.ready_to_play}
                onClick={onLaunchPlay}
              >
                <Play size={17} fill="currentColor" />
                <span>Play</span>
              </button>
            )}

            <div className="field-group">
              <label htmlFor="build-select" className="field-caption">
                Active Build
              </label>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <select
                  id="build-select"
                  className="select mono"
                  style={{ minWidth: 230 }}
                  value={config.active_build_id ?? ""}
                  onChange={(e) => onSelectBuild(e.target.value)}
                  disabled={config.builds.length === 0 || isBusy}
                >
                  {config.builds.length === 0 ? (
                    <option value="">No local build registered</option>
                  ) : (
                    config.builds.map((b) => (
                      <option key={b.id} value={b.id}>
                        {b.name}
                      </option>
                    ))
                  )}
                </select>
                <button
                  type="button"
                  className="btn"
                  onClick={onAddLocalBuild}
                  disabled={isBusy}
                  title="Pick an existing local minivi.exe, victory.exe, or test stub"
                >
                  <FolderOpen size={14} />
                  <span>Local Exe</span>
                </button>
              </div>
            </div>

            <div className="field-group">
              <label htmlFor="profile-select" className="field-caption">
                Launch Profile
              </label>
              <select
                id="profile-select"
                className="select"
                style={{ minWidth: 180 }}
                value={config.active_profile_id}
                onChange={(e) => onSelectProfile(e.target.value)}
                disabled={isBusy}
              >
                {config.profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
            </div>
          </div>

          {(activeBuild || processStatus.phase !== "idle") && (
            <div style={{ textAlign: "right", marginLeft: "auto" }}>
              {activeBuild && (
                <div className="mono" style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
                  SHA-256 {activeBuild.sha256.slice(0, 12)}
                </div>
              )}
              {processStatus.phase !== "idle" && (
                <div style={{ fontSize: 12.5, color: "var(--text-secondary)", marginTop: 2 }}>
                  {processStatus.message}
                </div>
              )}
            </div>
          )}
        </div>

        <div className="pill-row">
          <span className="info-chip accent-chip">{profileChip}</span>
          <span className="info-chip">{upscalerChip}</span>
          <span className="info-chip">{fgChip}</span>
          <span className="info-chip">Ray Tracing {s.ray_tracing ? "On" : "Off"}</span>
          {s.dred_mode !== "off" && (
            <span className="info-chip mono">DRED {s.dred_mode}</span>
          )}
          {s.log_level !== "info" && (
            <span className="info-chip mono">LOG={s.log_level}</span>
          )}
          <span className="info-chip">
            {s.fps_limit >= 1000 ? "FPS Uncapped" : `Max ${s.fps_limit} FPS`}
          </span>
          <button
            type="button"
            className="btn btn-subtle btn-sm"
            style={{ marginLeft: "auto" }}
            onClick={() => onNavigate("settings")}
          >
            Customize Profile
          </button>
        </div>

        {!preflight.ready_to_play && (
          <div className="banner warn">
            <div>
              <strong>Finish quick setup before launching.</strong>
              <div style={{ marginTop: 2, color: "var(--text-secondary)", fontSize: 12.5 }}>
                {!preflight.title_dir_valid &&
                  "Select your title folder containing game_scarlett_master.exe. "}
                {!preflight.build_valid &&
                  "Click Build on This PC below, or pick an existing local executable."}
              </div>
            </div>
            <button type="button" className="btn btn-sm" onClick={() => onNavigate("setup")}>
              <Wrench size={13} />
              <span>Open Setup</span>
            </button>
          </div>
        )}

        {processStatus.phase === "exited_with_error" && (
          <div className="banner err">
            <div>
              <strong>The last task exited with an error (code {processStatus.exit_code ?? "?"}).</strong>
              <div style={{ marginTop: 2, color: "var(--text-secondary)", fontSize: 12.5 }}>
                Review the plain-English diagnosis or export a sanitized bug report in one click.
              </div>
            </div>
            <button type="button" className="btn btn-sm" onClick={() => onNavigate("logs")}>
              <span>Open Logs & Report</span>
            </button>
          </div>
        )}
      </section>

      {/* Detected Rig Strip */}
      <section className="card">
        <div className="card-header" style={{ marginBottom: 10 }}>
          <h2 className="card-title">
            <Monitor size={15} />
            <span>Detected Rig</span>
          </h2>
          <span className="mono" style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
            DXGI Adapter Probe · {hardware.all_gpus.length} GPU
            {hardware.all_gpus.length === 1 ? "" : "s"}
          </span>
        </div>

        <div className="rig-grid">
          <div className="rig-tile">
            <span className="rig-label">Graphics Card</span>
            <span className="rig-value" title={hardware.gpu.name}>
              {hardware.gpu.name}
            </span>
            <span className="rig-sub">
              {hardware.gpu.supports_dlss_fg
                ? "DLSS + Native Frame Gen"
                : hardware.gpu.supports_dlss
                ? "DLSS Supported"
                : `${hardware.gpu.vendor.toUpperCase()} Graphics`}
            </span>
          </div>

          <div className="rig-tile">
            <span className="rig-label">Dedicated VRAM</span>
            <span className="rig-value mono">{hardware.gpu.vram_gb_label}</span>
            <span className="rig-sub">{tier.label}</span>
            <div className="tier-bar" aria-label={tier.label}>
              {[1, 2, 3].map((step) => (
                <span
                  key={step}
                  className={`tier-seg ${step <= tier.filled ? tier.tone : ""}`}
                />
              ))}
            </div>
          </div>

          <div className="rig-tile">
            <span className="rig-label">System Memory</span>
            <span className="rig-value mono">{hardware.system_ram_gb_label}</span>
            <span className="rig-sub mono">
              <Cpu size={11} style={{ verticalAlign: "-1px", marginRight: 4 }} />
              {hardware.cpu_logical_cores} logical threads
            </span>
          </div>

          <div className="rig-tile">
            <span className="rig-label">Operating System</span>
            <span className="rig-value">{hardware.os_name}</span>
            <span className="rig-sub">
              {hardware.is_windows_10
                ? "Agility SDK required for SM 6.6"
                : "Native D3D12 Shader Model 6.6+"}
            </span>
          </div>
        </div>
      </section>

      {/* Source Updater & Local PC Builder */}
      <section className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">
              <GitBranch size={15} />
              <span>Source Updates & Local PC Builder — Androtim/MiniVI</span>
            </h2>
            <p className="card-desc">
              Pulls latest source from GitHub and compiles locally on your PC — auto-detecting{" "}
              <span className="mono">minivi.exe</span> or <span className="mono">victory.exe</span>{" "}
              targets automatically.
            </p>
          </div>
          <div style={{ display: "flex", gap: 6 }}>
            <button
              type="button"
              className="btn btn-subtle btn-sm"
              onClick={onRefreshToolchain}
            >
              <span>Check Toolchain</span>
            </button>
            <button
              type="button"
              className="btn btn-sm"
              onClick={onFetchCommits}
              disabled={commitsLoading}
            >
              <RefreshCw size={13} />
              <span>{commitsLoading ? "Checking..." : "Check Source"}</span>
            </button>
          </div>
        </div>

        {/* Toolchain readiness pills */}
        <div className="pill-row" style={{ marginBottom: 12 }}>
          <span className="info-chip" style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            {toolchain.git_available ? (
              <CheckCircle2 size={13} color="var(--status-ok)" />
            ) : (
              <XCircle size={13} color="var(--status-err)" />
            )}
            <span>{toolchain.git_version ?? "Git missing"}</span>
          </span>
          <span className="info-chip" style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            {toolchain.cargo_available ? (
              <CheckCircle2 size={13} color="var(--status-ok)" />
            ) : (
              <XCircle size={13} color="var(--status-err)" />
            )}
            <span>{toolchain.cargo_version ?? "Rust / Cargo missing"}</span>
          </span>
          <span className="info-chip" style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            {toolchain.linker_kind !== "missing" ? (
              <CheckCircle2 size={13} color="var(--status-ok)" />
            ) : (
              <XCircle size={13} color="var(--status-err)" />
            )}
            <span>
              {toolchain.linker_kind === "msvc"
                ? "MSVC Linker Ready"
                : toolchain.linker_kind === "mingw"
                ? "MinGW GNU Linker Ready"
                : "C++ Linker Missing"}
            </span>
          </span>
          {toolchain.local_head_sha && (
            <span className="info-chip mono">
              Source: {toolchain.local_head_sha} ({toolchain.detected_binary_target})
            </span>
          )}
        </div>

        {!toolchain.ready_to_build && (
          <div className="banner warn" style={{ marginBottom: 12 }}>
            <div>
              <strong>One-time build tools needed to compile on this PC</strong>
              <div style={{ fontSize: 12.5, color: "var(--text-secondary)", marginTop: 3 }}>
                {toolchain.linker_detail}
              </div>
              <div style={{ display: "flex", gap: 8, marginTop: 8, flexWrap: "wrap" }}>
                {!toolchain.git_available && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => onOpenExternalUrl("https://git-scm.com/download/win")}
                  >
                    <ExternalLink size={12} />
                    <span>Install Git for Windows</span>
                  </button>
                )}
                {!toolchain.cargo_available && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => onOpenExternalUrl("https://rustup.rs/")}
                  >
                    <ExternalLink size={12} />
                    <span>Install Rust (rustup)</span>
                  </button>
                )}
                {toolchain.linker_kind === "missing" && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() =>
                      onOpenExternalUrl(
                        "https://visualstudio.microsoft.com/visual-cpp-build-tools/"
                      )
                    }
                  >
                    <ExternalLink size={12} />
                    <span>Install VS C++ Build Tools</span>
                  </button>
                )}
              </div>
            </div>
          </div>
        )}

        {buildProgress && (
          <div style={{ marginBottom: 14, display: "flex", flexDirection: "column", gap: 6 }}>
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                fontSize: 12.5,
                color: "var(--text-secondary)",
              }}
            >
              <span>{buildProgress.message}</span>
              <span className="mono">{Math.round(buildProgress.percent)}%</span>
            </div>
            <div className="progress-track">
              <div
                className="progress-fill"
                style={{ width: `${Math.min(100, Math.max(0, buildProgress.percent))}%` }}
              />
            </div>
          </div>
        )}

        <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
          <select
            className="select"
            value={buildProfile}
            onChange={(e) => setBuildProfile(e.target.value as "release" | "diag")}
            disabled={isBusy}
          >
            <option value="release">Release Build (Recommended)</option>
            <option value="diag">Diagnostics Build (Extra Logging)</option>
          </select>

          <button
            type="button"
            className="btn btn-primary"
            disabled={!toolchain.ready_to_build || isBusy || buildProgress != null}
            onClick={() => onBuildFromSource(buildProfile)}
          >
            <Hammer size={14} />
            <span>
              {toolchain.source_cloned
                ? isUpToDate
                  ? "Rebuild Latest Source"
                  : "Pull & Build Latest on This PC"
                : "Clone & Build on This PC"}
            </span>
          </button>

          {latestCommit && (
            <button
              type="button"
              className="btn btn-subtle btn-sm"
              onClick={() => onOpenExternalUrl(latestCommit.html_url)}
            >
              <ExternalLink size={13} />
              <span className="mono">Latest: {latestCommit.short_sha}</span>
            </button>
          )}
        </div>

        {commitsError && (
          <div style={{ marginTop: 10, fontSize: 12.5, color: "var(--status-warn)" }}>
            Could not fetch recent commits ({commitsError}). You can still build locally if Git is connected, or pick an existing local executable.
          </div>
        )}

        {commits.length > 0 && (
          <div className="commit-list" style={{ marginTop: 12 }}>
            {commits.slice(0, 4).map((c) => (
              <div key={c.sha} className="commit-row">
                <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
                  <span
                    className="mono"
                    style={{
                      fontSize: 11.5,
                      padding: "1px 6px",
                      borderRadius: 4,
                      background: "var(--accent-soft)",
                      color: "var(--accent)",
                      flexShrink: 0,
                    }}
                  >
                    {c.short_sha}
                  </span>
                  <span
                    style={{
                      color: "var(--text-primary)",
                      whiteSpace: "nowrap",
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                    }}
                  >
                    {c.message}
                  </span>
                </div>
                <span className="mono" style={{ fontSize: 11.5, color: "var(--text-muted)", flexShrink: 0 }}>
                  {c.date.slice(0, 10)}
                </span>
              </div>
            ))}
          </div>
        )}

        {config.builds.length > 0 && (
          <div style={{ marginTop: 14, paddingTop: 12, borderTop: "1px solid var(--border-subtle)" }}>
            <div
              style={{
                fontSize: 11,
                fontWeight: 600,
                color: "var(--text-muted)",
                marginBottom: 8,
                display: "flex",
                alignItems: "center",
                gap: 6,
                letterSpacing: "0.04em",
              }}
            >
              <HardDrive size={12} />
              <span>LOCAL BUILDS ({config.builds.length})</span>
            </div>
            <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
              {config.builds.map((b) => {
                const isActive = b.id === config.active_build_id;
                return (
                  <div
                    key={b.id}
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: 10,
                      padding: "8px 11px",
                      borderRadius: 6,
                      border: `1px solid ${isActive ? "var(--accent-border)" : "var(--border-subtle)"}`,
                      background: isActive ? "var(--accent-soft)" : "var(--bg-surface-2)",
                    }}
                  >
                    <div style={{ minWidth: 0 }}>
                      <div style={{ fontSize: 13, fontWeight: 600 }}>
                        {b.name}{" "}
                        <span className="mono" style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
                          [{b.source}]
                        </span>
                      </div>
                      <div
                        className="mono"
                        style={{
                          fontSize: 11.5,
                          color: "var(--text-secondary)",
                          overflow: "hidden",
                          textOverflow: "ellipsis",
                          whiteSpace: "nowrap",
                        }}
                      >
                        SHA {b.sha256.slice(0, 16)} · {b.exe_path}
                      </div>
                    </div>
                    <div style={{ display: "flex", gap: 6 }}>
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
                        className="btn btn-subtle btn-sm"
                        onClick={() => onRemoveBuild(b.id)}
                        disabled={isBusy}
                        title="Remove build from launcher list"
                      >
                        <Trash2 size={13} />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </section>
    </>
  );
}
