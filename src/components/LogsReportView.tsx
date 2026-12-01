import { useEffect, useMemo, useRef, useState } from "react";

import type {
  LogAnalysis,
  LogFileSummary,
  ProcessLogLine,
  ReportPreview,
} from "../types/launcher";

interface LogsReportViewProps {
  sessionLogs: ProcessLogLine[];
  victoryLogs: LogFileSummary[];
  selectedLogPath: string;
  selectedLogContent: string;
  analysis: LogAnalysis | null;
  reportPreview: ReportPreview | null;
  customRedactions: string[];
  sendingReport: boolean;
  onSelectLogSource: (path: string) => void;
  onRefreshLogs: () => void;
  onClearSessionLogs: () => void;
  onSendReport: () => void;
  onExportZip: () => void;
  onCopySummary: () => Promise<void>;
  onSubmitGithubIssue: () => void;
  onOpenLogsFolder: () => void;
  onUpdateCustomRedactions: (terms: string[]) => void;
}

type LogFilterKind = "all" | "errors" | "warnings" | "perf";
type PreviewMode = "none" | "markdown" | "json";

export function LogsReportView({
  sessionLogs,
  victoryLogs,
  selectedLogPath,
  selectedLogContent,
  analysis,
  reportPreview,
  customRedactions,
  sendingReport,
  onSelectLogSource,
  onRefreshLogs,
  onClearSessionLogs,
  onSendReport,
  onExportZip,
  onCopySummary,
  onSubmitGithubIssue,
  onOpenLogsFolder,
  onUpdateCustomRedactions,
}: LogsReportViewProps) {
  const [search, setSearch] = useState("");
  const [filterKind, setFilterKind] = useState<LogFilterKind>("all");
  const [autoScroll, setAutoScroll] = useState(true);
  const [copied, setCopied] = useState(false);
  const [copiedLog, setCopiedLog] = useState(false);
  const [previewMode, setPreviewMode] = useState<PreviewMode>("none");
  const [redactInput, setRedactInput] = useState(customRedactions.join(", "));
  const boxRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    setRedactInput(customRedactions.join(", "));
  }, [customRedactions]);

  const displayLines = useMemo(() => {
    const q = search.trim().toLowerCase();
    const rawItems =
      selectedLogPath === ""
        ? sessionLogs.map((l, idx) => ({
            num: idx + 1,
            timestamp: l.timestamp,
            stream:
              l.stream === "stderr" || l.text.toLowerCase().includes("error")
                ? "stderr"
                : l.stream === "launcher"
                ? "launcher"
                : l.text.toLowerCase().includes("warn")
                ? "warn-line"
                : /\d+(?:\.\d+)?\s*fps/i.test(l.text)
                ? "perf-line"
                : "stdout",
            text: l.text,
          }))
        : selectedLogContent.split(/\r?\n/).map((line, idx) => {
            const lower = line.toLowerCase();
            return {
              num: idx + 1,
              timestamp: "",
              stream:
                lower.includes("error") || lower.includes("fatal")
                  ? "stderr"
                  : lower.includes("warn")
                  ? "warn-line"
                  : /\d+(?:\.\d+)?\s*fps/i.test(line)
                  ? "perf-line"
                  : "stdout",
              text: line,
            };
          });

    return rawItems.filter((l) => {
      const lower = l.text.toLowerCase();
      if (
        filterKind === "errors" &&
        l.stream !== "stderr" &&
        !lower.includes("error") &&
        !lower.includes("fatal") &&
        !lower.includes("panic")
      ) {
        return false;
      }
      if (filterKind === "warnings" && l.stream !== "warn-line" && !lower.includes("warn")) {
        return false;
      }
      if (filterKind === "perf" && !/\d+(?:\.\d+)?\s*fps/i.test(l.text)) {
        return false;
      }
      return q === "" || lower.includes(q);
    });
  }, [selectedLogPath, sessionLogs, selectedLogContent, search, filterKind]);

  useEffect(() => {
    if (autoScroll && boxRef.current) {
      boxRef.current.scrollTop = boxRef.current.scrollHeight;
    }
  }, [displayLines.length, autoScroll]);

  const handleCopy = async () => {
    await onCopySummary();
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };

  const handleCopyVisibleLog = async () => {
    const text = displayLines
      .map((l) => (l.timestamp ? `[${l.timestamp}] ${l.text}` : l.text))
      .join("\n");
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      setCopiedLog(true);
      setTimeout(() => setCopiedLog(false), 2000);
    } catch {
      // Clipboard unavailable
    }
  };

  return (
    <div className="logs-shell">
      {/* Compact Top Console Toolbar */}
      <div className="logs-toolbar">
        <div className="logs-toolbar-group">
          <select
            aria-label="Log source"
            className="select mono"
            style={{ maxWidth: 270 }}
            value={selectedLogPath}
            onChange={(e) => onSelectLogSource(e.target.value)}
          >
            <option value="">Live Session ({sessionLogs.length} lines)</option>
            {victoryLogs.map((f) => (
              <option key={f.path} value={f.path}>
                {f.name} ({Math.max(1, Math.round(f.size_bytes / 1024))} KB)
              </option>
            ))}
          </select>

          <div className="seg">
            {(
              [
                ["all", "All"],
                ["errors", "Errors"],
                ["warnings", "Warn"],
                ["perf", "FPS"],
              ] as [LogFilterKind, string][]
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                className={filterKind === id ? "active" : ""}
                onClick={() => setFilterKind(id)}
              >
                {label}
              </button>
            ))}
          </div>

          <input
            type="text"
            className="input"
            style={{ width: 175 }}
            placeholder="Filter text..."
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
        </div>

        <div className="logs-toolbar-group">
          <label
            style={{
              display: "inline-flex",
              alignItems: "center",
              gap: 5,
              fontSize: 12,
              color: "var(--text-secondary)",
              cursor: "pointer",
            }}
          >
            <input
              type="checkbox"
              checked={autoScroll}
              onChange={(e) => setAutoScroll(e.target.checked)}
            />
            <span>Follow</span>
          </label>
          <button
            type="button"
            className="btn"
            disabled={displayLines.length === 0}
            onClick={handleCopyVisibleLog}
            title="Copy the visible lines from the current log view"
          >
            {copiedLog ? "Copied Log" : "Copy Log"}
          </button>
          <button type="button" className="btn" onClick={onRefreshLogs}>
            Refresh
          </button>
          {selectedLogPath === "" && sessionLogs.length > 0 && (
            <button type="button" className="btn btn-ghost" onClick={onClearSessionLogs}>
              Clear
            </button>
          )}
          <button type="button" className="btn" onClick={onOpenLogsFolder}>
            Logs Folder
          </button>
        </div>
      </div>

      {/* Inline Diagnostics & Telemetry Strip */}
      {analysis &&
        (analysis.diagnostics.length > 0 ||
          analysis.detected_fps_median != null ||
          analysis.peak_vram_mb != null) && (
          <div className="logs-diag-strip">
            <div
              className="mono"
              style={{
                display: "flex",
                alignItems: "center",
                gap: 14,
                fontSize: 12,
                color: "var(--text-secondary)",
                flexWrap: "wrap",
              }}
            >
              {analysis.detected_fps_median != null && analysis.fps_window_count > 0 && (
                <span style={{ color: "var(--ok)" }}>
                  FPS {analysis.detected_fps_median.toFixed(1)} median /{" "}
                  {analysis.detected_fps_min?.toFixed(1)} min /{" "}
                  {analysis.detected_fps_max?.toFixed(1)} max ({analysis.fps_window_count}{" "}
                  {analysis.fps_window_count === 1 ? "window" : "windows"})
                </span>
              )}
              {analysis.peak_vram_mb != null && analysis.vram_budget_mb != null && (
                <span>
                  VRAM peak {analysis.peak_vram_mb}/{analysis.vram_budget_mb} MiB
                </span>
              )}
              {(analysis.median_preparing_ms != null ||
                analysis.median_gpu_ms != null ||
                analysis.median_copyback_ms != null) && (
                <span>
                  {[
                    analysis.median_preparing_ms != null
                      ? `prep ${analysis.median_preparing_ms.toFixed(1)}ms`
                      : null,
                    analysis.median_gpu_ms != null
                      ? `GPU ${analysis.median_gpu_ms.toFixed(1)}ms`
                      : null,
                    analysis.median_copyback_ms != null
                      ? `copyback ${analysis.median_copyback_ms.toFixed(1)}ms`
                      : null,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              )}
              <span>{analysis.error_count} errors</span>
              <span>{analysis.warning_count} warnings</span>
            </div>
            {analysis.diagnostics.map((d) => (
              <div
                key={d.id}
                className={`notice-strip ${d.severity === "error" ? "err" : "warn"}`}
                style={{ flexDirection: "column", alignItems: "flex-start", gap: 2 }}
              >
                <strong>{d.title}</strong>
                <span style={{ color: "var(--text-secondary)" }}>
                  {d.explanation} — {d.suggestion}
                </span>
              </div>
            ))}
          </div>
        )}

      {/* Optional Sanitized Summary / JSON Payload Preview Drawer */}
      {previewMode !== "none" && reportPreview && (
        <div
          className="console-canvas"
          style={{
            flex: "0 0 205px",
            borderBottom: "1px solid var(--border)",
            color: "#cbd5e1",
          }}
        >
          <div
            className="mono"
            style={{
              display: "flex",
              justifyContent: "space-between",
              gap: 12,
              fontSize: 11,
              color: "#94a3b8",
              paddingBottom: 6,
              marginBottom: 6,
              borderBottom: "1px solid rgba(148,163,184,0.18)",
            }}
          >
            <span>
              {previewMode === "json"
                ? `Sanitized JSON Payload (${Math.max(
                    1,
                    Math.round(reportPreview.sanitized_json_preview.length / 1024)
                  )} KiB, log tail capped at 200 KiB)`
                : "Sanitized Markdown Summary"}
            </span>
            <span>
              Endpoint:{" "}
              {reportPreview.report_endpoint ?? "Not configured (set in Settings)"}
            </span>
          </div>
          <pre style={{ margin: 0, whiteSpace: "pre-wrap", fontFamily: "inherit" }}>
            {previewMode === "json"
              ? reportPreview.sanitized_json_preview
              : reportPreview.markdown_summary}
          </pre>
        </div>
      )}

      {/* Full-Height Monospace Log Console */}
      <div className="console-canvas" ref={boxRef}>
        {displayLines.length === 0 ? (
          <div style={{ color: "#667085", padding: "6px 4px" }}>
            {selectedLogPath === ""
              ? "No captured output yet. Launch Play or run a Setup helper to stream live logs."
              : "No log lines match the active filter."}
          </div>
        ) : (
          displayLines.map((line) => (
            <div key={line.num} className={`console-line ${line.stream}`}>
              <span className="console-num">{line.num}</span>
              <span>
                {line.timestamp && <span className="console-ts">{line.timestamp}</span>}
                {line.text}
              </span>
            </div>
          ))
        )}
      </div>

      {/* Bottom Report & Sanitizer Action Strip */}
      <div className="logs-footer">
        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          <button
            type="button"
            className="btn btn-primary"
            disabled={sendingReport}
            onClick={onSendReport}
            title={
              reportPreview?.report_endpoint
                ? `POST sanitized JSON report to ${reportPreview.report_endpoint}`
                : "Configure a Report Endpoint URL in Settings -> Diagnostics & Testing"
            }
          >
            {sendingReport ? "Sending..." : "Send Report"}
          </button>
          <button type="button" className="btn" onClick={onExportZip}>
            Export .zip
          </button>
          <button type="button" className="btn" onClick={handleCopy}>
            {copied ? "Copied Summary" : "Copy Summary"}
          </button>
          <button type="button" className="btn" onClick={onSubmitGithubIssue}>
            GitHub Issue
          </button>
          <button
            type="button"
            className="btn btn-ghost"
            onClick={() =>
              setPreviewMode((m) => (m === "markdown" ? "none" : "markdown"))
            }
          >
            {previewMode === "markdown" ? "Hide Summary" : "Preview Summary"}
          </button>
          <button
            type="button"
            className="btn btn-ghost"
            onClick={() => setPreviewMode((m) => (m === "json" ? "none" : "json"))}
          >
            {previewMode === "json" ? "Hide JSON" : "Preview JSON"}
          </button>
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
          <span style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
            Auto-strips &lt;USER&gt; &amp; &lt;TITLE_DIR&gt;
          </span>
          <input
            type="text"
            className="input"
            style={{ width: 210, height: 28, fontSize: 12 }}
            placeholder="Extra words to redact..."
            value={redactInput}
            onChange={(e) => setRedactInput(e.target.value)}
            onBlur={() =>
              onUpdateCustomRedactions(
                redactInput
                  .split(",")
                  .map((s) => s.trim())
                  .filter(Boolean)
              )
            }
          />
        </div>
      </div>
    </div>
  );
}
