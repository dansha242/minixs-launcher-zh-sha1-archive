import { useCallback, useEffect, useState } from "react";
import {
  AlertCircle,
  CheckCircle2,
  FileText,
  MessageSquare,
  RefreshCw,
  Send,
  ShieldCheck,
} from "lucide-react";

import type {
  HardwareInfo,
  LaunchSettings,
  PerfLogPromptCandidate,
  TesterFeedbackCategory,
  TesterFeedbackInput,
  TesterFeedbackRepro,
  TesterFeedbackSeverity,
  TesterFeedbackSubmitResult,
  TesterMyReportsResult,
  TesterReportSummary,
} from "../types/launcher";

interface TesterFeedbackViewProps {
  testerName: string;
  hardware: HardwareInfo;
  activeBuildVersion: string | null;
  activeProfileId: string;
  settings: LaunchSettings;
  lastPerfCandidate: PerfLogPromptCandidate | null;
  hasRecentLog: boolean;
  onSubmitFeedback: (input: TesterFeedbackInput) => Promise<TesterFeedbackSubmitResult>;
  onFetchMyReports: () => Promise<TesterMyReportsResult>;
}

const CATEGORIES: { value: TesterFeedbackCategory; label: string }[] = [
  { value: "crash", label: "Crash / Hang" },
  { value: "visual", label: "Visual / Graphics" },
  { value: "perf", label: "Performance / Stutter" },
  { value: "latency", label: "Frame Pacing / Latency" },
  { value: "input", label: "Input / Controls" },
  { value: "launcher", label: "Launcher" },
  { value: "suggestion", label: "Suggestion" },
];

const SEVERITIES: { value: TesterFeedbackSeverity; label: string }[] = [
  { value: "blocker", label: "Blocker" },
  { value: "high", label: "High" },
  { value: "medium", label: "Medium" },
  { value: "low", label: "Low" },
];

const REPROS: { value: TesterFeedbackRepro; label: string }[] = [
  { value: "always", label: "Always" },
  { value: "sometimes", label: "Sometimes" },
  { value: "once", label: "Once" },
];

function formatReceivedAt(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "Just now";
  const numeric = Number(trimmed);
  const date = Number.isFinite(numeric) && /^\d+$/.test(trimmed)
    ? new Date(numeric > 1e12 ? numeric : numeric * 1000)
    : new Date(trimmed);
  if (Number.isNaN(date.getTime())) return trimmed;
  return date.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function effectiveRtLabel(settings: LaunchSettings): string {
  const mode = settings.ray_tracing_mode ?? (settings.ray_tracing ? "sw" : "off");
  if (mode === "hw") return "HW RT";
  if (mode === "sw") return "SW RT";
  return "RT Off";
}

function effectiveResLabel(settings: LaunchSettings): string {
  if (settings.console_profile === "series-s") {
    return `Series S (${settings.series_s_res}p)`;
  }
  return settings.resolution === "4k"
    ? "4K"
    : settings.resolution === "1080to1440"
    ? "1080→1440p"
    : "1440p";
}

function statusClassName(status: string): string {
  const s = status.trim().toLowerCase();
  if (s === "fixed") return "tester-status-pill fixed";
  if (s === "triaged") return "tester-status-pill triaged";
  if (s === "wontfix") return "tester-status-pill wontfix";
  return "tester-status-pill open";
}

function severityClassName(severity: string): string {
  const s = severity.trim().toLowerCase();
  if (s === "blocker") return "tester-sev-pill blocker";
  if (s === "high") return "tester-sev-pill high";
  if (s === "medium") return "tester-sev-pill medium";
  return "tester-sev-pill low";
}

export function TesterFeedbackView({
  testerName,
  hardware,
  activeBuildVersion,
  activeProfileId,
  settings,
  lastPerfCandidate,
  hasRecentLog,
  onSubmitFeedback,
  onFetchMyReports,
}: TesterFeedbackViewProps) {
  const [category, setCategory] = useState<TesterFeedbackCategory>("crash");
  const [severity, setSeverity] = useState<TesterFeedbackSeverity>("medium");
  const [repro, setRepro] = useState<TesterFeedbackRepro>("sometimes");
  const [title, setTitle] = useState("");
  const [location, setLocation] = useState("");
  const [details, setDetails] = useState("");
  const [attachLog, setAttachLog] = useState<boolean>(hasRecentLog);

  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [submitSuccess, setSubmitSuccess] = useState<TesterFeedbackSubmitResult | null>(null);

  const [reports, setReports] = useState<TesterReportSummary[]>([]);
  const [loadingReports, setLoadingReports] = useState(false);
  const [reportsError, setReportsError] = useState<string | null>(null);

  const loadReports = useCallback(async () => {
    setLoadingReports(true);
    setReportsError(null);
    try {
      const res = await onFetchMyReports();
      if (res.ok) {
        setReports(res.reports);
      } else {
        setReportsError(res.error ?? "Could not load your submitted reports.");
      }
    } catch (e) {
      setReportsError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoadingReports(false);
    }
  }, [onFetchMyReports]);

  // Strictly on-demand: load once when opening the Tester Feedback view, no background polling.
  useEffect(() => {
    loadReports();
  }, [loadReports]);

  const titleTrimmed = title.trim();
  const detailsTrimmed = details.trim();
  const canSubmit =
    !submitting &&
    titleTrimmed.length >= 3 &&
    titleTrimmed.length <= 140 &&
    detailsTrimmed.length >= 10 &&
    detailsTrimmed.length <= 4000;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!canSubmit) return;
    setSubmitting(true);
    setSubmitError(null);
    setSubmitSuccess(null);
    try {
      const res = await onSubmitFeedback({
        category,
        severity,
        repro,
        title: titleTrimmed,
        details: detailsTrimmed,
        location: location.trim() ? location.trim().slice(0, 140) : null,
        attach_log: attachLog,
      });
      if (res.ok) {
        setSubmitSuccess(res);
        setTitle("");
        setLocation("");
        setDetails("");
        loadReports();
      } else {
        setSubmitError(res.error ?? "Feedback submission failed.");
      }
    } catch (err) {
      setSubmitError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const vramGb = Math.round(hardware.gpu.vram_mb / 1024);

  return (
    <div className="page">
      <div className="page-head">
        <div>
          <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
            <h1 className="page-title">Tester Feedback</h1>
            <span className="tester-badge mono">[Tester: {testerName}]</span>
          </div>
          <p className="page-sub">
            Submit structured bug reports and feedback directly to the MiniVI triage queue.
            Hardware, settings, and latest run metrics are attached automatically (sanitized).
          </p>
        </div>
      </div>

      {/* Submit Feedback Form */}
      <section className="section">
        <div className="section-head">
          <h2>New Feedback Report</h2>
          <span className="tester-context-hint mono">
            {activeBuildVersion ?? "no build"} · {hardware.gpu.name} ({vramGb} GB) ·{" "}
            {effectiveResLabel(settings)} · {effectiveRtLabel(settings)}
          </span>
        </div>

        <form className="tester-form" onSubmit={handleSubmit}>
          <div className="tester-form-row-3">
            <label className="field">
              <span className="field-label">Category</span>
              <select
                className="select"
                value={category}
                onChange={(e) => setCategory(e.target.value as TesterFeedbackCategory)}
              >
                {CATEGORIES.map((c) => (
                  <option key={c.value} value={c.value}>
                    {c.label}
                  </option>
                ))}
              </select>
            </label>

            <label className="field">
              <span className="field-label">Severity</span>
              <select
                className="select"
                value={severity}
                onChange={(e) => setSeverity(e.target.value as TesterFeedbackSeverity)}
              >
                {SEVERITIES.map((s) => (
                  <option key={s.value} value={s.value}>
                    {s.label}
                  </option>
                ))}
              </select>
            </label>

            <label className="field">
              <span className="field-label">Reproducibility</span>
              <select
                className="select"
                value={repro}
                onChange={(e) => setRepro(e.target.value as TesterFeedbackRepro)}
              >
                {REPROS.map((r) => (
                  <option key={r.value} value={r.value}>
                    {r.label}
                  </option>
                ))}
              </select>
            </label>
          </div>

          <div className="tester-form-row-2">
            <label className="field">
              <span className="field-label-row">
                <span className="field-label">Title</span>
                <span className="tester-char-count mono">
                  {titleTrimmed.length}/140
                </span>
              </span>
              <input
                type="text"
                className="input"
                maxLength={140}
                value={title}
                onChange={(e) => setTitle(e.target.value)}
                placeholder="Short summary of the issue or suggestion (3–140 chars)"
                required
              />
            </label>

            <label className="field">
              <span className="field-label-row">
                <span className="field-label">Scene / Area (optional)</span>
                <span className="tester-char-count mono">
                  {location.trim().length}/140
                </span>
              </span>
              <input
                type="text"
                className="input"
                maxLength={140}
                value={location}
                onChange={(e) => setLocation(e.target.value)}
                placeholder="e.g. Intro interior / highway / menu"
              />
            </label>
          </div>

          <label className="field">
            <span className="field-label-row">
              <span className="field-label">Details &amp; Steps to Reproduce</span>
              <span className="tester-char-count mono">
                {detailsTrimmed.length}/4000
              </span>
            </span>
            <textarea
              className="textarea tester-textarea"
              rows={5}
              maxLength={4000}
              value={details}
              onChange={(e) => setDetails(e.target.value)}
              placeholder="What happened, what you expected, and steps to reproduce (10–4000 chars)..."
              required
            />
          </label>

          <div className="tester-auto-context">
            <div className="tester-auto-context-pills mono">
              <span>Profile: {activeProfileId}</span>
              <span>Upscaler: {settings.upscaler === "dlss" ? `DLSS ${settings.dlss_mode}` : settings.upscaler.toUpperCase()}</span>
              <span>FG: {settings.frame_gen}</span>
              {lastPerfCandidate && (
                <span>
                  Last run: {lastPerfCandidate.exit_status}
                  {lastPerfCandidate.avg_fps != null ? ` · ${lastPerfCandidate.avg_fps.toFixed(1)} FPS` : ""}
                  {lastPerfCandidate.duration_secs > 0 ? ` · ${lastPerfCandidate.duration_secs}s` : ""}
                </span>
              )}
            </div>
            <label className="tester-attach-row">
              <input
                type="checkbox"
                checked={attachLog}
                onChange={(e) => setAttachLog(e.target.checked)}
              />
              <FileText size={13} />
              <span>
                Attach latest sanitized run log
                {!hasRecentLog && (
                  <span style={{ color: "var(--text-muted)" }}> (no recent log detected yet)</span>
                )}
              </span>
            </label>
            <div className="tester-privacy-note">
              <ShieldCheck size={12} />
              <span>
                Local Windows paths, usernames, hostnames, emails, and invite keys are scrubbed automatically before sending.
              </span>
            </div>
          </div>

          {submitError && (
            <div className="tester-alert error" role="alert">
              <AlertCircle size={14} />
              <span>{submitError}</span>
            </div>
          )}

          {submitSuccess && (
            <div className="tester-alert success" role="status">
              <CheckCircle2 size={14} />
              <span>
                Submitted report{" "}
                <strong className="mono">#{submitSuccess.id ?? "—"}</strong>
                {submitSuccess.report_log_id != null && (
                  <>
                    {" "}
                    (linked log <strong className="mono">#{submitSuccess.report_log_id}</strong>
                    {submitSuccess.log_trimmed ? ", smart-sliced" : ""})
                  </>
                )}
                {!submitSuccess.log_attached && attachLog && " (submitted without log attachment)"}
                {" — "}thank you!
              </span>
            </div>
          )}

          <div className="tester-form-actions">
            <span className="tester-validation-hint">
              {titleTrimmed.length > 0 && titleTrimmed.length < 3
                ? "Title needs at least 3 characters."
                : detailsTrimmed.length > 0 && detailsTrimmed.length < 10
                ? "Details need at least 10 characters."
                : "On-demand submission only — zero background polling."}
            </span>
            <button
              type="submit"
              className="btn btn-primary"
              disabled={!canSubmit}
            >
              <Send size={13} />
              <span>{submitting ? "Submitting..." : "Submit Feedback"}</span>
            </button>
          </div>
        </form>
      </section>

      {/* My Submitted Reports */}
      <section className="section">
        <div className="section-head">
          <h2>My Submitted Reports ({reports.length})</h2>
          <button
            type="button"
            className="btn"
            onClick={loadReports}
            disabled={loadingReports}
          >
            <RefreshCw size={13} className={loadingReports ? "spin" : undefined} />
            <span>{loadingReports ? "Refreshing..." : "Refresh"}</span>
          </button>
        </div>

        {reportsError && (
          <div className="tester-alert error" role="alert">
            <AlertCircle size={14} />
            <span>{reportsError}</span>
          </div>
        )}

        {!loadingReports && !reportsError && reports.length === 0 ? (
          <div className="tester-empty">
            No reports submitted yet under <span className="mono">{testerName}</span>.
          </div>
        ) : (
          <div className="tester-reports-list">
            {reports.map((rep) => (
              <div key={rep.id} className="tester-report-card">
                <div className="tester-report-top">
                  <div className="tester-report-title-row">
                    <span className="mono tester-report-id">#{rep.id}</span>
                    <span className="tester-report-title">{rep.title}</span>
                  </div>
                  <span className={statusClassName(rep.status)}>
                    {rep.status || "open"}
                  </span>
                </div>

                <div className="tester-report-meta mono">
                  <span className="tester-cat-pill">{rep.category}</span>
                  <span className={severityClassName(rep.severity)}>{rep.severity}</span>
                  <span>repro: {rep.repro}</span>
                  {rep.minivi_version && <span>{rep.minivi_version}</span>}
                  {rep.report_log_id != null && (
                    <span>log #{rep.report_log_id}</span>
                  )}
                  <span style={{ marginLeft: "auto" }}>
                    {formatReceivedAt(rep.received_at)}
                  </span>
                </div>

                {rep.admin_note && rep.admin_note.trim() !== "" && (
                  <div className="tester-admin-note">
                    <div className="tester-admin-note-head">
                      <MessageSquare size={12} />
                      <span>Developer Note</span>
                    </div>
                    <p>{rep.admin_note}</p>
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
