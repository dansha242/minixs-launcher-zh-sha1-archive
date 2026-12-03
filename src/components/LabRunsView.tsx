import { useEffect, useState } from "react";
import {
  Check,
  Copy,
  FileSpreadsheet,
  FolderOpen,
  RefreshCw,
  Trash2,
} from "lucide-react";

import type { LabRunRecord } from "../types/launcher";

interface LabRunsViewProps {
  runs: LabRunRecord[];
  onRefreshRuns: () => void;
  onRefreshRun: (runId: string) => void;
  onAttachPresentmon: (runId: string) => void;
  onRevealPresentmon: (csvPath: string | null) => void;
  onCopyObjectiveReport: (runId: string) => Promise<void>;
  onOpenScreenshotsFolder: () => void;
  onDeleteRun: (runId: string) => void;
}

function formatEpoch(secs: number): string {
  if (!secs) return "Unknown";
  return new Date(secs * 1000).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function formatDuration(secs: number | null): string {
  if (secs == null || !Number.isFinite(secs)) return "N/A";
  const s = Math.max(0, Math.round(secs));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return m > 0 ? `${m}m ${rem}s` : `${rem}s`;
}

function fmtNum(v: number | null, suffix = "", digits = 1): string {
  if (v == null || !Number.isFinite(v)) return "N/A";
  return `${v.toFixed(digits)}${suffix}`;
}

function fmtInt(v: number | null, suffix = ""): string {
  if (v == null || !Number.isFinite(v)) return "N/A";
  return `${Math.round(v)}${suffix}`;
}

export function LabRunsView({
  runs,
  onRefreshRuns,
  onRefreshRun,
  onAttachPresentmon,
  onRevealPresentmon,
  onCopyObjectiveReport,
  onOpenScreenshotsFolder,
  onDeleteRun,
}: LabRunsViewProps) {
  const [selectedId, setSelectedId] = useState<string>(() => runs[0]?.id ?? "");
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [copiedReport, setCopiedReport] = useState(false);

  useEffect(() => {
    if (runs.length === 0) {
      setSelectedId("");
    } else if (!runs.some((r) => r.id === selectedId)) {
      setSelectedId(runs[0].id);
    }
  }, [runs, selectedId]);

  const selected = runs.find((r) => r.id === selectedId) ?? runs[0] ?? null;

  const copyField = async (key: string, value: string) => {
    if (!value || value === "N/A") return;
    try {
      await navigator.clipboard.writeText(value);
      setCopiedKey(key);
      setTimeout(() => setCopiedKey((cur) => (cur === key ? null : cur)), 1600);
    } catch {
      // Clipboard unavailable
    }
  };

  const renderField = (key: string, label: string, value: string, mono = false) => {
    const isCopied = copiedKey === key;
    const canCopy = value !== "N/A" && value.trim().length > 0;
    return (
      <div key={key} className="lab-field-row">
        <span className="lab-field-label">{label}</span>
        <div className="lab-field-right">
          <span className={`lab-field-value ${mono ? "mono" : ""}`}>{value}</span>
          <button
            type="button"
            className="icon-btn lab-copy-btn"
            disabled={!canCopy}
            onClick={() => copyField(key, value)}
            title={canCopy ? `Copy ${label}` : "No value to copy"}
            aria-label={`Copy ${label}`}
          >
            {isCopied ? (
              <Check size={13} strokeWidth={1.75} style={{ color: "var(--ok)" }} />
            ) : (
              <Copy size={13} strokeWidth={1.5} />
            )}
          </button>
        </div>
      </div>
    );
  };

  return (
    <div className="lab-shell">
      {/* Left Master Column: Recorded PortWatch Lab Runs */}
      <aside className="lab-list-pane">
        <div className="lab-list-head">
          <div>
            <h1 className="pane-title">Lab Runs</h1>
            <span className="mono" style={{ fontSize: 11, color: "var(--text-muted)" }}>
              {runs.length} recorded
            </span>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={onRefreshRuns}
            title="Refresh Lab Runs"
            aria-label="Refresh Lab Runs"
          >
            <RefreshCw size={14} strokeWidth={1.5} />
          </button>
        </div>

        <div className="lab-list-scroll">
          {runs.length === 0 ? (
            <div style={{ padding: "18px 14px", fontSize: 12.5, color: "var(--text-secondary)" }}>
              No PortWatch Lab runs recorded yet. Select the{" "}
              <strong>PortWatch Lab Report</strong> (or <strong>RT On</strong>) profile on Play and
              launch to automatically log objective telemetry here.
            </div>
          ) : (
            runs.map((run) => {
              const isSelected = selected?.id === run.id;
              const isRt = run.preset === "portwatch-rt";
              const crashTotal =
                run.stability.dred_count +
                run.stability.device_removed_count +
                run.stability.fatal_error_count;
              return (
                <button
                  key={run.id}
                  type="button"
                  className={`lab-run-item ${isSelected ? "active" : ""}`}
                  onClick={() => setSelectedId(run.id)}
                >
                  <div className="lab-run-top">
                    <span className="mono lab-run-ver">{run.settings_summary.minivi_version}</span>
                    <span className={`lab-badge ${isRt ? "warn" : ""}`}>
                      {isRt ? "RT On" : "Normal"}
                    </span>
                  </div>
                  <div className="lab-run-meta mono">
                    <span>{formatEpoch(run.started_at)}</span>
                    <span>
                      {run.performance.avg_fps != null
                        ? `${run.performance.avg_fps.toFixed(1)} FPS`
                        : run.ended_at == null
                        ? "Running"
                        : "No FPS"}
                    </span>
                  </div>
                  <div className="lab-run-badges">
                    {crashTotal > 0 && (
                      <span className="lab-badge err mono">{crashTotal} crash/err</span>
                    )}
                    {run.attachments.has_4k_evidence && (
                      <span className="lab-badge ok">
                        <Check size={11} strokeWidth={1.75} />
                        <span>4K Evidence Ready</span>
                      </span>
                    )}
                    {run.attachments.presentmon_ready && (
                      <span className="lab-badge ok">
                        <Check size={11} strokeWidth={1.75} />
                        <span>PresentMon Ready</span>
                      </span>
                    )}
                  </div>
                </button>
              );
            })
          )}
        </div>
      </aside>

      {/* Right Detail Column: Full Objective Report Sheet */}
      <section className="lab-detail-pane">
        {!selected ? (
          <div className="lab-empty-detail">
            <h2 style={{ margin: 0, fontSize: 16 }}>PortWatch Lab Objective Reports</h2>
            <p style={{ margin: "6px 0 0", maxWidth: 480, color: "var(--text-secondary)", fontSize: 13 }}>
              Every launch using a PortWatch Lab preset (Normal or RT-On) automatically records
              hardware specs, settings, performance timings, VRAM &amp; commit telemetry, stability
              counters, and 4K evidence screenshots here for one-click submission.
            </p>
          </div>
        ) : (
          <div className="lab-detail-inner">
            <div className="view-head">
              <div>
                <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                  <h2 className="view-title mono">{selected.settings_summary.minivi_version}</h2>
                  <span className={`lab-badge ${selected.preset === "portwatch-rt" ? "warn" : ""}`}>
                    {selected.preset === "portwatch-rt" ? "PortWatch RT On" : "PortWatch Normal"}
                  </span>
                  {selected.attachments.has_4k_evidence && (
                    <span className="lab-badge ok">
                      <Check size={12} strokeWidth={1.75} />
                      <span>4K Evidence Ready</span>
                    </span>
                  )}
                  {selected.attachments.presentmon_ready && (
                    <span className="lab-badge ok">
                      <Check size={12} strokeWidth={1.75} />
                      <span>PresentMon Ready</span>
                    </span>
                  )}
                </div>
                <p className="view-sub mono">
                  Started {formatEpoch(selected.started_at)} · Duration{" "}
                  {formatDuration(selected.performance.session_duration_secs)} · Launcher v
                  {selected.launcher_version}
                </p>
              </div>

              <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={async () => {
                    await onCopyObjectiveReport(selected.id);
                    setCopiedReport(true);
                    setTimeout(() => setCopiedReport(false), 2000);
                  }}
                >
                  {copiedReport ? (
                    <Check size={14} strokeWidth={1.75} />
                  ) : (
                    <Copy size={14} strokeWidth={1.5} />
                  )}
                  <span>{copiedReport ? "Copied Report" : "Copy Objective Report"}</span>
                </button>
                {selected.presentmon_csv_path && (
                  <button
                    type="button"
                    className="btn"
                    onClick={() => onRevealPresentmon(selected.presentmon_csv_path)}
                    title={`Reveal ${selected.presentmon_csv_path} in Windows Explorer`}
                  >
                    <FolderOpen size={14} strokeWidth={1.5} />
                    <span>Show CSV in Folder</span>
                  </button>
                )}
                <button
                  type="button"
                  className="btn"
                  onClick={() => onAttachPresentmon(selected.id)}
                >
                  <FileSpreadsheet size={14} strokeWidth={1.5} />
                  <span>
                    {selected.presentmon_csv_path ? "Change PresentMon CSV" : "Attach PresentMon CSV"}
                  </span>
                </button>
                <button type="button" className="btn" onClick={onOpenScreenshotsFolder}>
                  <FolderOpen size={14} strokeWidth={1.5} />
                  <span>Screenshots Folder</span>
                </button>
                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => onRefreshRun(selected.id)}
                  title="Rescan log, PresentMon CSV, and session screenshots"
                  aria-label="Rescan run"
                >
                  <RefreshCw size={14} strokeWidth={1.5} />
                </button>
                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => onDeleteRun(selected.id)}
                  title="Delete Lab run entry"
                  aria-label="Delete Lab run"
                >
                  <Trash2 size={14} strokeWidth={1.5} />
                </button>
              </div>
            </div>

            <div className="notice-strip">
              <span style={{ fontSize: 12, color: "var(--text-secondary)" }}>
                <strong>Objective metrics only:</strong> Subjective scores (visual fidelity, audio
                quality, playability feel) are intentionally left blank for you to fill in manually
                on PortWatch Lab.
              </span>
            </div>

            {selected.presentmon_note && !selected.presentmon_csv_path && (
              <div className="notice-strip" style={{ justifyContent: "space-between", gap: 10 }}>
                <span style={{ fontSize: 12, color: "var(--text-secondary)" }}>
                  {selected.presentmon_note}
                </span>
                <button
                  type="button"
                  className="btn"
                  style={{ height: 24, padding: "0 9px", fontSize: 11.5, flexShrink: 0 }}
                  onClick={() => onAttachPresentmon(selected.id)}
                >
                  Attach CSV
                </button>
              </div>
            )}

            <div className="lab-grid">
              {/* Hardware */}
              <section className="section-block">
                <h3 className="section-heading">Hardware</h3>
                <div className="flat-list">
                  {renderField(
                    "gpu",
                    "GPU",
                    `${selected.hardware.gpu} (${selected.hardware.vram_gb} GB VRAM)`
                  )}
                  {renderField(
                    "driver",
                    "GPU Driver",
                    selected.hardware.driver ?? "N/A",
                    true
                  )}
                  {renderField("cpu", "CPU", selected.hardware.cpu)}
                  {renderField("ram", "RAM", `${selected.hardware.ram_gb} GB`, true)}
                  {renderField("os", "OS", selected.hardware.os)}
                </div>
              </section>

              {/* Settings */}
              <section className="section-block">
                <h3 className="section-heading">Settings</h3>
                <div className="flat-list">
                  {renderField(
                    "minivi_ver",
                    "MiniVI Build",
                    selected.settings_summary.minivi_version,
                    true
                  )}
                  {renderField("console", "Console", selected.settings_summary.console, true)}
                  {renderField("res", "Resolution", selected.settings_summary.resolution, true)}
                  {renderField("upscaler", "Upscaler", selected.settings_summary.upscaler)}
                  {renderField("fg", "Frame Generation", selected.settings_summary.frame_gen)}
                  {renderField("rt", "Ray Tracing", selected.settings_summary.ray_tracing)}
                </div>
              </section>

              {/* Performance */}
              <section className="section-block">
                <div className="section-heading">
                  <span>Performance</span>
                  <span className="mono" style={{ fontWeight: 400 }}>
                    Source:{" "}
                    {selected.performance.source === "presentmon"
                      ? `PresentMon (${selected.performance.sample_count} frames)`
                      : selected.performance.source === "log"
                      ? `Run Log (${selected.performance.sample_count} windows)`
                      : "None"}
                  </span>
                </div>
                <div className="flat-list">
                  {renderField(
                    "duration",
                    "Session Duration",
                    formatDuration(selected.performance.session_duration_secs),
                    true
                  )}
                  {renderField("avg_fps", "Avg FPS", fmtNum(selected.performance.avg_fps), true)}
                  {renderField(
                    "p1_low_fps",
                    "1% Low FPS",
                    fmtNum(selected.performance.p1_low_fps),
                    true
                  )}
                  {renderField("min_fps", "Min FPS", fmtNum(selected.performance.min_fps), true)}
                  {renderField("max_fps", "Max FPS", fmtNum(selected.performance.max_fps), true)}
                  {renderField(
                    "avg_ft",
                    "Avg Frametime",
                    fmtNum(selected.performance.avg_frametime_ms, " ms", 2),
                    true
                  )}
                  {renderField(
                    "gpu_busy",
                    "GPU Busy",
                    fmtNum(selected.performance.gpu_busy_ms, " ms", 2),
                    true
                  )}
                  {renderField(
                    "cpu_submit",
                    "CPU Submit",
                    fmtNum(selected.performance.cpu_submit_ms, " ms", 2),
                    true
                  )}
                  {renderField(
                    "copy_back",
                    "Copy Back",
                    fmtNum(selected.performance.copy_back_ms, " ms", 2),
                    true
                  )}
                  {renderField(
                    "avg_draws",
                    "Avg Draws / Frame",
                    fmtInt(selected.performance.avg_draws_per_frame),
                    true
                  )}
                </div>
              </section>

              {/* Memory */}
              <section className="section-block">
                <h3 className="section-heading">Memory</h3>
                <div className="flat-list">
                  {renderField(
                    "peak_vram",
                    "Peak Dedicated VRAM",
                    fmtInt(selected.memory.peak_dedicated_vram_mb, " MB"),
                    true
                  )}
                  {renderField(
                    "min_budget",
                    "Min DXGI Budget",
                    fmtInt(selected.memory.min_dxgi_budget_mb, " MB"),
                    true
                  )}
                  {renderField(
                    "peak_shared",
                    "Peak Shared VRAM",
                    fmtInt(selected.memory.peak_shared_vram_mb, " MB"),
                    true
                  )}
                  {renderField(
                    "first_commit",
                    "First Private Commit",
                    fmtInt(selected.memory.first_private_commit_mb, " MB"),
                    true
                  )}
                  {renderField(
                    "last_commit",
                    "Last Private Commit",
                    fmtInt(selected.memory.last_private_commit_mb, " MB"),
                    true
                  )}
                  {renderField(
                    "peak_commit",
                    "Peak Private Commit",
                    fmtInt(selected.memory.peak_private_commit_mb, " MB"),
                    true
                  )}
                  {renderField(
                    "peak_ws",
                    "Peak Working Set",
                    fmtInt(selected.memory.peak_working_set_mb, " MB"),
                    true
                  )}
                </div>
              </section>

              {/* Stability */}
              <section className="section-block">
                <h3 className="section-heading">Stability</h3>
                <div className="flat-list">
                  {renderField("exit", "Exit Status", selected.stability.exit_status, true)}
                  {renderField("dred", "DRED Events", String(selected.stability.dred_count), true)}
                  {renderField(
                    "dev_rem",
                    "Device Removed / Hung",
                    String(selected.stability.device_removed_count),
                    true
                  )}
                  {renderField(
                    "fatal",
                    "Fatal / Crash Lines",
                    String(selected.stability.fatal_error_count),
                    true
                  )}
                </div>
              </section>

              {/* Attachments & Evidence Readiness */}
              <section className="section-block">
                <h3 className="section-heading">Attachments &amp; Lab Readiness</h3>
                <div className="flat-list">
                  {renderField(
                    "ev_4k",
                    "4K Evidence (3840x2160 +/-3%)",
                    selected.attachments.has_4k_evidence
                      ? `Ready (${
                          selected.attachments.screenshots.filter((s) => s.is_4k_evidence).length
                        } 4K shot(s))`
                      : `Not detected (${selected.attachments.screenshots.length} shot(s) in window)`
                  )}
                  {renderField(
                    "pm_status",
                    "PresentMon CSV (>=60s & >=300 frames)",
                    selected.attachments.presentmon_ready
                      ? `Ready (${selected.attachments.presentmon_duration_secs?.toFixed(1)}s, ${
                          selected.attachments.presentmon_valid_frames
                        } frames)`
                      : selected.presentmon_csv_path
                      ? `Incomplete (${selected.attachments.presentmon_duration_secs?.toFixed(1) ?? 0}s, ${
                          selected.attachments.presentmon_valid_frames ?? 0
                        } frames)`
                      : "Not attached"
                  )}
                  {selected.presentmon_csv_path && (
                    <div className="lab-field-row">
                      <span className="lab-field-label">PresentMon CSV File</span>
                      <div className="lab-field-right">
                        <span
                          className="lab-field-value mono"
                          title={selected.presentmon_csv_path}
                          style={{ maxWidth: 320 }}
                        >
                          {selected.presentmon_csv_path}
                        </span>
                        <button
                          type="button"
                          className="icon-btn lab-copy-btn"
                          onClick={() => onRevealPresentmon(selected.presentmon_csv_path)}
                          title="Show PresentMon CSV in Windows Explorer"
                          aria-label="Show PresentMon CSV in Windows Explorer"
                        >
                          <FolderOpen size={13} strokeWidth={1.5} />
                        </button>
                      </div>
                    </div>
                  )}
                </div>
                {selected.attachments.screenshots.length > 0 && (
                  <div className="flat-list" style={{ marginTop: 6 }}>
                    {selected.attachments.screenshots.map((shot) => (
                      <div key={shot.path} className="flat-row">
                        <span className="mono" style={{ fontSize: 12 }}>
                          {shot.name}
                        </span>
                        <div style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                          <span className="mono" style={{ fontSize: 11.5, color: "var(--text-secondary)" }}>
                            {shot.width}x{shot.height}
                          </span>
                          {shot.is_4k_evidence && (
                            <span className="lab-badge ok">
                              <Check size={11} strokeWidth={1.75} />
                              <span>4K</span>
                            </span>
                          )}
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </section>
            </div>
          </div>
        )}
      </section>
    </div>
  );
}
