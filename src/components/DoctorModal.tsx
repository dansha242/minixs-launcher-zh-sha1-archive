import { useEffect, useState } from "react";
import {
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  FolderOpen,
  Send,
  ShieldAlert,
  Sparkles,
  Stethoscope,
  Trash2,
  Wrench,
  X,
} from "lucide-react";

import type {
  DoctorReport,
  HardwareInfo,
  StaleCacheCleanResult,
} from "../types/launcher";

interface DoctorModalProps {
  report: DoctorReport;
  hardware: HardwareInfo;
  launcherVersion: string;
  onCleanStaleCache: () => Promise<StaleCacheCleanResult | null>;
  onOpenCacheFolder: () => void;
  onSwitchSafePreset: () => Promise<void>;
  onOpenSetup: () => void;
  onSendReport: () => void;
  onClose: () => void;
}

function severityColors(severity: string): {
  bg: string;
  border: string;
  color: string;
} {
  if (severity === "error") {
    return {
      bg: "rgba(239, 68, 68, 0.14)",
      border: "rgba(239, 68, 68, 0.42)",
      color: "var(--err, #f87171)",
    };
  }
  if (severity === "warning") {
    return {
      bg: "rgba(245, 158, 11, 0.14)",
      border: "rgba(245, 158, 11, 0.42)",
      color: "var(--warn, #fbbf24)",
    };
  }
  return {
    bg: "rgba(59, 130, 246, 0.14)",
    border: "rgba(59, 130, 246, 0.42)",
    color: "var(--accent)",
  };
}

export function DoctorModal({
  report,
  hardware,
  launcherVersion,
  onCleanStaleCache,
  onOpenCacheFolder,
  onSwitchSafePreset,
  onOpenSetup,
  onSendReport,
  onClose,
}: DoctorModalProps) {
  const [evidenceOpen, setEvidenceOpen] = useState(
    () => report.evidence_lines.length >= 1 && report.evidence_lines.length <= 3
  );
  const [copied, setCopied] = useState(false);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [appliedNotes, setAppliedNotes] = useState<string[]>([]);

  useEffect(() => {
    setEvidenceOpen(report.evidence_lines.length >= 1 && report.evidence_lines.length <= 3);
  }, [report]);

  const sev = severityColors(report.severity);
  const actions = new Set(report.quick_actions);

  // Extract the primary error line(s) for prominent top-of-modal display so users never have to
  // expand a collapsed bottom section to see the actual `Error:` / `Caused by:` line.
  const prominentErrorLines: string[] = (() => {
    if (report.evidence_lines.length === 0) return [];
    const errorTagged = report.evidence_lines.filter((l) =>
      /(?:^|\b)(?:error:|caused by:|\[error\]|panicked at|fatal|0xc000|os error \d+|curl: \(23\)|larp-image-)/i.test(
        l
      )
    );
    const source = errorTagged.length > 0 ? errorTagged : report.evidence_lines;
    return source.slice(0, 3);
  })();

  const handleCleanCache = async () => {
    setBusyAction("clean_stale_cache");
    try {
      const res = await onCleanStaleCache();
      if (res) {
        const kept =
          res.preserved_files.length > 0
            ? ` (kept ${res.preserved_files.map((p) => p.split("\\").pop()).join(", ")})`
            : "";
        setAppliedNotes((prev) => [
          ...prev,
          `Cleaned stale shader/blob cache: freed ${res.freed_mb.toFixed(1)} MB${kept}`,
        ]);
      }
    } finally {
      setBusyAction(null);
    }
  };

  const handleSwitchSafe = async () => {
    setBusyAction("switch_safe_preset");
    try {
      await onSwitchSafePreset();
      setAppliedNotes((prev) => [...prev, "Switched to 8 GB VRAM / 16 GB RAM Safe Preset"]);
    } finally {
      setBusyAction(null);
    }
  };

  const handleCopySummary = async () => {
    const lines = [
      `### MiniXS Doctor — \`${report.primary_code}\` (${report.title})`,
      `- **Build:** ${report.build_version ?? "unknown"} · **Launcher:** v${launcherVersion}${
        report.exit_code !== null ? ` · **Exit Code:** \`${report.exit_code}\`` : ""
      }`,
      `- **Hardware:** ${hardware.gpu.name} (${hardware.gpu.vram_gb_label} VRAM) · ${hardware.system_ram_gb_label} RAM · ${hardware.os_name}`,
      `- **Log:** \`${report.log_file}\``,
      ...(report.secondary_codes.length > 0
        ? [`- **Secondary codes:** ${report.secondary_codes.map((c) => `\`${c}\``).join(", ")}`]
        : []),
      `- **Summary:** ${report.summary}`,
      ...(appliedNotes.length > 0
        ? [`- **Fixes applied:** ${appliedNotes.join("; ")}`]
        : []),
      ...(report.evidence_lines.length > 0
        ? [
            "",
            "```text",
            ...report.evidence_lines.slice(0, 5),
            "```",
          ]
        : []),
    ];
    try {
      await navigator.clipboard.writeText(lines.join("\n"));
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      // Clipboard unavailable
    }
  };

  const hasQuickFixes =
    actions.has("clean_stale_cache") ||
    actions.has("open_cache_folder") ||
    actions.has("switch_safe_preset") ||
    actions.has("open_setup");

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="doctor-modal-title"
      onClick={(e) => {
        if (e.target === e.currentTarget && !busyAction) onClose();
      }}
    >
      <div className="modal-dialog whats-new-modal" style={{ maxWidth: 640 }}>
        {/* Header */}
        <div className="modal-header-row" style={{ alignItems: "flex-start" }}>
          <div style={{ display: "flex", flexDirection: "column", gap: 6, minWidth: 0 }}>
            <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
              <span
                className="mono"
                style={{
                  display: "inline-flex",
                  alignItems: "center",
                  gap: 5,
                  fontSize: 12,
                  fontWeight: 700,
                  padding: "3px 9px",
                  borderRadius: 99,
                  background: sev.bg,
                  border: `1px solid ${sev.border}`,
                  color: sev.color,
                  letterSpacing: "0.02em",
                }}
              >
                <Stethoscope size={13} strokeWidth={2} />
                <span>{report.primary_code}</span>
              </span>
              {report.secondary_codes.map((sec) => (
                <span
                  key={sec}
                  className="mono"
                  style={{
                    fontSize: 11,
                    padding: "2px 7px",
                    borderRadius: 99,
                    border: "1px solid var(--border-subtle)",
                    color: "var(--text-muted)",
                  }}
                  title="Secondary / downstream error code"
                >
                  +{sec}
                </span>
              ))}
              {report.build_version && (
                <span className="mono" style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  {report.build_version}
                </span>
              )}
              {report.exit_code !== null && (
                <span className="mono" style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  exit {report.exit_code}
                </span>
              )}
            </div>
            <h2 id="doctor-modal-title" className="modal-title" style={{ margin: 0, fontSize: 17 }}>
              {report.title}
            </h2>
          </div>
          <button
            type="button"
            className="icon-btn"
            disabled={Boolean(busyAction)}
            onClick={onClose}
            title="Close"
            aria-label="Close MiniXS Doctor"
          >
            <X size={16} strokeWidth={1.75} />
          </button>
        </div>

        {/* Body */}
        <div
          style={{
            display: "flex",
            flexDirection: "column",
            gap: 14,
            maxHeight: "62vh",
            overflowY: "auto",
            paddingRight: 2,
          }}
        >
          <p
            style={{
              margin: 0,
              fontSize: 13,
              color: "var(--text-secondary)",
              lineHeight: 1.55,
            }}
          >
            {report.summary}
          </p>

          {/* Prominent Detected Error Line(s) — always visible at the top of the modal */}
          {prominentErrorLines.length > 0 && (
            <div
              style={{
                borderRadius: 7,
                border: `1px solid ${sev.border}`,
                borderLeft: `3px solid ${sev.color}`,
                background: "#0d1016",
                overflow: "hidden",
              }}
            >
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  padding: "5px 10px",
                  background: sev.bg,
                  fontSize: 11,
                  fontWeight: 600,
                  textTransform: "uppercase",
                  letterSpacing: "0.05em",
                  color: sev.color,
                }}
              >
                <span style={{ display: "inline-flex", alignItems: "center", gap: 5 }}>
                  <ShieldAlert size={12} />
                  <span>Detected Error</span>
                </span>
                <span className="mono" style={{ fontWeight: 400, opacity: 0.85, textTransform: "none" }}>
                  {report.log_file}
                </span>
              </div>
              <pre
                className="mono"
                style={{
                  margin: 0,
                  padding: "8px 10px",
                  fontSize: 11.5,
                  lineHeight: 1.5,
                  color: "#f1f5f9",
                  whiteSpace: "pre-wrap",
                  wordBreak: "break-word",
                }}
              >
                {prominentErrorLines.join("\n")}
              </pre>
            </div>
          )}

          {/* Applied fix feedback */}
          {appliedNotes.length > 0 && (
            <div
              style={{
                padding: "8px 11px",
                borderRadius: 7,
                background: "rgba(34, 197, 94, 0.1)",
                border: "1px solid rgba(34, 197, 94, 0.3)",
                fontSize: 12,
                color: "var(--ok, #4ade80)",
                display: "flex",
                flexDirection: "column",
                gap: 4,
              }}
            >
              {appliedNotes.map((note, i) => (
                <div key={i} style={{ display: "flex", alignItems: "center", gap: 6 }}>
                  <Check size={13} />
                  <span>{note}</span>
                </div>
              ))}
            </div>
          )}

          {/* Contextual 1-Click Fix Buttons */}
          {hasQuickFixes && (
            <div
              style={{
                display: "flex",
                gap: 8,
                flexWrap: "wrap",
                padding: "10px 12px",
                borderRadius: 8,
                background: "var(--surface-2, rgba(255,255,255,0.03))",
                border: "1px solid var(--border-subtle)",
              }}
            >
              {actions.has("clean_stale_cache") && (
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={Boolean(busyAction)}
                  onClick={handleCleanCache}
                  title="Deletes larp\cache\shaders and pipelines\blobs while keeping used-pipelines.txt & quad-pipelines.txt"
                >
                  <Trash2 size={13} />
                  <span>
                    {busyAction === "clean_stale_cache"
                      ? "Cleaning Cache..."
                      : "Clean Old Cache (Keep Pipeline List)"}
                  </span>
                </button>
              )}
              {actions.has("switch_safe_preset") && (
                <button
                  type="button"
                  className={actions.has("clean_stale_cache") ? "btn" : "btn btn-primary"}
                  disabled={Boolean(busyAction)}
                  onClick={handleSwitchSafe}
                >
                  <Sparkles size={13} />
                  <span>
                    {busyAction === "switch_safe_preset"
                      ? "Switching..."
                      : "Switch to Safe Preset"}
                  </span>
                </button>
              )}
              {actions.has("open_cache_folder") && (
                <button
                  type="button"
                  className="btn"
                  disabled={Boolean(busyAction)}
                  onClick={onOpenCacheFolder}
                >
                  <FolderOpen size={13} />
                  <span>Open Cache Folder</span>
                </button>
              )}
              {actions.has("open_setup") && (
                <button
                  type="button"
                  className="btn"
                  disabled={Boolean(busyAction)}
                  onClick={() => {
                    onClose();
                    onOpenSetup();
                  }}
                >
                  <Wrench size={13} />
                  <span>Open Setup &amp; Health</span>
                </button>
              )}
            </div>
          )}

          {/* Numbered Fix Steps */}
          {report.fix_steps.length > 0 && (
            <div>
              <div
                style={{
                  fontSize: 11.5,
                  fontWeight: 600,
                  textTransform: "uppercase",
                  letterSpacing: "0.05em",
                  color: "var(--text-muted)",
                  marginBottom: 6,
                }}
              >
                Recommended Fix Steps
              </div>
              <ol
                style={{
                  margin: 0,
                  paddingLeft: 18,
                  display: "flex",
                  flexDirection: "column",
                  gap: 6,
                  fontSize: 12.5,
                  color: "var(--text-primary)",
                  lineHeight: 1.5,
                }}
              >
                {report.fix_steps.map((step, idx) => (
                  <li key={idx}>{step}</li>
                ))}
              </ol>
            </div>
          )}

          {/* Likely Causes */}
          {report.likely_causes.length > 0 && (
            <div>
              <div
                style={{
                  fontSize: 11.5,
                  fontWeight: 600,
                  textTransform: "uppercase",
                  letterSpacing: "0.05em",
                  color: "var(--text-muted)",
                  marginBottom: 6,
                }}
              >
                Likely Causes
              </div>
              <ul
                style={{
                  margin: 0,
                  paddingLeft: 18,
                  display: "flex",
                  flexDirection: "column",
                  gap: 4,
                  fontSize: 12,
                  color: "var(--text-secondary)",
                  lineHeight: 1.45,
                }}
              >
                {report.likely_causes.map((cause, idx) => (
                  <li key={idx}>{cause}</li>
                ))}
              </ul>
            </div>
          )}

          {/* Collapsible Matched Log Lines Evidence */}
          {report.evidence_lines.length > 0 && (
            <div
              style={{
                border: "1px solid var(--border-subtle)",
                borderRadius: 7,
                overflow: "hidden",
              }}
            >
              <button
                type="button"
                onClick={() => setEvidenceOpen((v) => !v)}
                style={{
                  width: "100%",
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  padding: "7px 10px",
                  background: "var(--surface-2, rgba(255,255,255,0.03))",
                  border: "none",
                  color: "var(--text-secondary)",
                  fontSize: 12,
                  fontWeight: 500,
                  cursor: "pointer",
                }}
              >
                <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                  {evidenceOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                  <ShieldAlert size={13} />
                  <span>Matched log lines ({report.evidence_lines.length})</span>
                </span>
                <span className="mono" style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  {report.log_file}
                </span>
              </button>
              {evidenceOpen && (
                <pre
                  className="mono"
                  style={{
                    margin: 0,
                    padding: "9px 11px",
                    fontSize: 11,
                    lineHeight: 1.5,
                    color: "#cbd5e1",
                    background: "#0d1016",
                    whiteSpace: "pre-wrap",
                    wordBreak: "break-word",
                    maxHeight: 170,
                    overflowY: "auto",
                  }}
                >
                  {report.evidence_lines.join("\n")}
                </pre>
              )}
            </div>
          )}
        </div>

        {/* Footer */}
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 8,
            flexWrap: "wrap",
            marginTop: 14,
            paddingTop: 12,
            borderTop: "1px solid var(--border-subtle)",
          }}
        >
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <button
              type="button"
              className="btn"
              onClick={handleCopySummary}
              title="Copy formatted Markdown summary for #help-and-bugs"
            >
              {copied ? <Check size={13} style={{ color: "var(--ok)" }} /> : <Copy size={13} />}
              <span>{copied ? "Copied Doctor Summary" : "Copy Doctor Summary"}</span>
            </button>
            <button
              type="button"
              className="btn"
              onClick={() => {
                onSendReport();
              }}
              title="Send sanitized log report to help improve MiniXS"
            >
              <Send size={13} />
              <span>Send Log Report</span>
            </button>
          </div>
          <button
            type="button"
            className="btn"
            disabled={Boolean(busyAction)}
            onClick={onClose}
          >
            Close
          </button>
        </div>
      </div>
    </div>
  );
}
