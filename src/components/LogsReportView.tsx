import { useEffect, useMemo, useRef, useState } from "react";
import {
  Archive,
  Camera,
  Copy,
  ExternalLink,
  FolderOpen,
  RefreshCw,
  Send,
} from "lucide-react";

import type {
  LogAnalysis,
  LogFileSummary,
  ProcessLogLine,
  ReportPreview,
  ScreenshotInfo,
} from "../types/launcher";

interface LogsReportViewProps {
  sessionLogs: ProcessLogLine[];
  victoryLogs: LogFileSummary[];
  selectedLogPath: string;
  selectedLogContent: string;
  analysis: LogAnalysis | null;
  reportPreview: ReportPreview | null;
  screenshots: ScreenshotInfo[];
  isGameRunning: boolean;
  capturingScreenshot: boolean;
  customRedactions: string[];
  reportEndpointUrl: string | null;
  sendingReport: boolean;
  onSelectLogSource: (path: string) => void;
  onRefreshLogs: () => void;
  onClearSessionLogs: () => void;
  onCaptureScreenshot: () => void;
  onCopyScreenshot: (shot: ScreenshotInfo) => Promise<void>;
  onOpenScreenshotsFolder: () => void;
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
  screenshots,
  isGameRunning,
  capturingScreenshot,
  customRedactions,
  reportEndpointUrl,
  sendingReport,
  onSelectLogSource,
  onRefreshLogs,
  onClearSessionLogs,
  onCaptureScreenshot,
  onCopyScreenshot,
  onOpenScreenshotsFolder,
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
  const [copiedShotPath, setCopiedShotPath] = useState<string | null>(null);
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

  const activeEndpoint = (reportPreview?.report_endpoint ?? reportEndpointUrl ?? "").trim();
  const hasEndpoint = activeEndpoint.length > 0;

  const timingSummary =
    analysis &&
    (analysis.median_preparing_ms != null ||
      analysis.median_gpu_ms != null ||
      analysis.median_copyback_ms != null)
      ? [
          analysis.median_preparing_ms != null
            ? `prep ${analysis.median_preparing_ms.toFixed(1)}ms`
            : null,
          analysis.median_gpu_ms != null ? `GPU ${analysis.median_gpu_ms.toFixed(1)}ms` : null,
          analysis.median_copyback_ms != null
            ? `copy ${analysis.median_copyback_ms.toFixed(1)}ms`
            : null,
        ]
          .filter(Boolean)
          .join(" · ")
      : null;

  return (
    <div className="logs-shell">
      {/* Compact Run-Summary Strip & Primary Report Actions */}
      <div className="logs-summary-bar">
        <div className="logs-metrics">
          <div className="metric-pair">
            <span className="metric-label">FPS</span>
            <span
              className={`metric-value mono ${
                analysis?.detected_fps_median != null && analysis.fps_window_count > 0 ? "ok" : ""
              }`}
            >
              {analysis?.detected_fps_median != null && analysis.fps_window_count > 0
                ? `${analysis.detected_fps_median.toFixed(1)} med (${analysis.detected_fps_min?.toFixed(0)}-${analysis.detected_fps_max?.toFixed(0)})`
                : "--"}
            </span>
          </div>

          <div className="metric-pair">
            <span className="metric-label">Peak VRAM</span>
            <span className="metric-value mono">
              {analysis?.peak_vram_mb != null && analysis.vram_budget_mb != null
                ? `${analysis.peak_vram_mb} / ${analysis.vram_budget_mb} MiB`
                : "--"}
            </span>
          </div>

          {timingSummary && (
            <div className="metric-pair">
              <span className="metric-label">Frame Time</span>
              <span className="metric-value mono">{timingSummary}</span>
            </div>
          )}

          <div className="metric-pair">
            <span className="metric-label">Issues</span>
            <span
              className={`metric-value mono ${
                analysis && (analysis.error_count > 0 || analysis.diagnostics.length > 0)
                  ? "err"
                  : ""
              }`}
            >
              {analysis
                ? `${analysis.error_count} err · ${analysis.warning_count} warn`
                : "0 err · 0 warn"}
            </span>
          </div>
        </div>

        <div className="logs-report-actions">
          {hasEndpoint && (
            <button
              type="button"
              className="btn btn-primary"
              disabled={sendingReport}
              onClick={onSendReport}
              title={`POST sanitized JSON report to ${activeEndpoint}`}
            >
              <Send size={14} strokeWidth={1.5} />
              <span>{sendingReport ? "Sending..." : "Send Report"}</span>
            </button>
          )}
          <button
            type="button"
            className={hasEndpoint ? "btn" : "btn btn-primary"}
            onClick={onExportZip}
            title="Export a privacy-sanitized .zip with logs, hardware/settings snapshot, and F12 screenshots"
          >
            <Archive size={14} strokeWidth={1.5} />
            <span>Export Report (.zip)</span>
          </button>
          <button
            type="button"
            className="btn"
            onClick={onSubmitGithubIssue}
            title="Open a pre-filled GitHub issue on Androtim/MiniVI"
          >
            <ExternalLink size={14} strokeWidth={1.5} />
            <span>Open GitHub Issue</span>
          </button>
        </div>
      </div>

      {/* Detected Diagnostic Issues (only when issues are present) */}
      {analysis && analysis.diagnostics.length > 0 && (
        <div className="logs-diag-list">
          {analysis.diagnostics.map((d) => (
            <div
              key={d.id}
              className={`notice-strip ${d.severity === "error" ? "err" : "warn"}`}
            >
              <div className="notice-body">
                <span className="notice-title">{d.title}</span>
                <span className="notice-text">
                  {d.explanation} — {d.suggestion}
                </span>
              </div>
            </div>
          ))}
        </div>
      )}

      {/* Compact Session Screenshots (F12) Bar */}
      <div className="screenshots-strip">
        <div className="screenshots-strip-head">
          <div style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
            <Camera size={15} strokeWidth={1.5} style={{ color: "var(--text-secondary)" }} />
            <span style={{ fontSize: 12.5, fontWeight: 500, color: "var(--text-primary)" }}>
              Session Screenshots (F12)
            </span>
            <span className="mono" style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
              {screenshots.length > 0
                ? `${screenshots.length} captured · bundled in Export (.zip)`
                : "Press F12 in-game for lossless native-res PNGs"}
            </span>
          </div>
          <div style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            <button
              type="button"
              className="btn btn-sm"
              disabled={!isGameRunning || capturingScreenshot}
              onClick={onCaptureScreenshot}
              title={
                isGameRunning
                  ? "Capture full-resolution PNG of the running MiniVI.exe window"
                  : "Launch Play first, or press F12 while playing"
              }
            >
              <Camera size={13} strokeWidth={1.5} />
              <span>{capturingScreenshot ? "Capturing..." : "Capture Now"}</span>
            </button>
            <button type="button" className="btn btn-sm" onClick={onOpenScreenshotsFolder}>
              <FolderOpen size={13} strokeWidth={1.5} />
              <span>Folder</span>
            </button>
          </div>
        </div>

        {screenshots.length > 0 && (
          <div className="screenshots-row">
            {screenshots.map((shot) => {
              const sizeLabel =
                shot.size_bytes >= 1024 * 1024
                  ? `${(shot.size_bytes / (1024 * 1024)).toFixed(1)} MB`
                  : `${Math.max(1, Math.round(shot.size_bytes / 1024))} KB`;
              const isCopied = copiedShotPath === shot.path;
              return (
                <div key={shot.path} className="shot-item" title={`${shot.name} (${sizeLabel})`}>
                  <div className="shot-thumb-wrap">
                    {shot.thumbnail_data_url ? (
                      <img
                        src={shot.thumbnail_data_url}
                        alt={shot.name}
                        className="shot-thumb"
                      />
                    ) : (
                      <div className="shot-thumb shot-thumb-empty mono">PNG</div>
                    )}
                    <span className="shot-badge mono">
                      {shot.width}x{shot.height}
                    </span>
                  </div>
                  <div className="shot-meta">
                    <span className="mono shot-name">{shot.name}</span>
                    <button
                      type="button"
                      className="btn btn-sm"
                      style={{ height: 22, padding: "0 7px", fontSize: 11 }}
                      onClick={async () => {
                        await onCopyScreenshot(shot);
                        setCopiedShotPath(shot.path);
                        setTimeout(
                          () => setCopiedShotPath((cur) => (cur === shot.path ? null : cur)),
                          2000
                        );
                      }}
                      title={`Copy full-res ${shot.width}x${shot.height} image to clipboard`}
                    >
                      <Copy size={11} strokeWidth={1.5} />
                      <span>{isCopied ? "Copied" : "Copy"}</span>
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* Console Filter Toolbar */}
      <div className="logs-toolbar">
        <div className="logs-toolbar-group">
          <select
            aria-label="Log source"
            className="select mono"
            style={{ maxWidth: 260 }}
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
            placeholder="Filter logs..."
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
            className="btn btn-sm"
            disabled={displayLines.length === 0}
            onClick={handleCopyVisibleLog}
            title="Copy the visible lines from the current log view"
          >
            <Copy size={13} strokeWidth={1.5} />
            <span>{copiedLog ? "Copied" : "Copy Log"}</span>
          </button>
          <button type="button" className="btn btn-sm" onClick={onRefreshLogs}>
            <RefreshCw size={13} strokeWidth={1.5} />
            <span>Refresh</span>
          </button>
          {selectedLogPath === "" && sessionLogs.length > 0 && (
            <button type="button" className="btn btn-ghost btn-sm" onClick={onClearSessionLogs}>
              Clear
            </button>
          )}
          <button type="button" className="btn btn-sm" onClick={onOpenLogsFolder}>
            <FolderOpen size={13} strokeWidth={1.5} />
            <span>Logs Folder</span>
          </button>
        </div>
      </div>

      {/* Optional Sanitized Summary / JSON Payload Preview Drawer */}
      {previewMode !== "none" && reportPreview && (
        <div
          className="console-canvas"
          style={{
            flex: "0 0 190px",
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
              borderBottom: "1px solid rgba(148,163,184,0.16)",
            }}
          >
            <span>
              {previewMode === "json"
                ? `Sanitized JSON Payload (${Math.max(
                    1,
                    Math.round(reportPreview.sanitized_json_preview.length / 1024)
                  )} KiB)`
                : "Sanitized Markdown Summary"}
            </span>
            <span>
              {reportPreview.report_endpoint
                ? `Endpoint: ${reportPreview.report_endpoint}`
                : "Local export only"}
            </span>
          </div>
          <pre style={{ margin: 0, whiteSpace: "pre-wrap", fontFamily: "inherit" }}>
            {previewMode === "json"
              ? reportPreview.sanitized_json_preview
              : reportPreview.markdown_summary}
          </pre>
        </div>
      )}

      {/* Monospace Log Viewer */}
      <div className="console-canvas" ref={boxRef}>
        {displayLines.length === 0 ? (
          <div style={{ color: "#68707c", padding: "8px 4px" }}>
            {selectedLogPath === ""
              ? "No output captured yet. Launch Play or run a Setup task to stream live logs."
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

      {/* Quiet Utility Footer: Copy Summary, Previews & Redactions */}
      <div className="logs-footer">
        <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
          <button type="button" className="btn btn-sm" onClick={handleCopy}>
            <Copy size={13} strokeWidth={1.5} />
            <span>{copied ? "Copied Summary" : "Copy Summary"}</span>
          </button>
          <button
            type="button"
            className="btn btn-ghost btn-sm"
            onClick={() =>
              setPreviewMode((m) => (m === "markdown" ? "none" : "markdown"))
            }
          >
            {previewMode === "markdown" ? "Hide Summary" : "Preview Summary"}
          </button>
          <button
            type="button"
            className="btn btn-ghost btn-sm"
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
            style={{ width: 200, height: 26, fontSize: 12 }}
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
