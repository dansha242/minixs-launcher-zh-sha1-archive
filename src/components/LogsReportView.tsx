import { useEffect, useMemo, useRef, useState } from "react";
import { BarChart3, Camera, Check, ChevronDown, ChevronRight, Copy, FileText, FolderOpen, Send, Stethoscope } from "lucide-react";

import { RunAnalyticsPanel } from "./RunAnalyticsPanel";
import type {
  LogAnalysis,
  LogFileSummary,
  PlayLogTimeSeries,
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
  timeseries: PlayLogTimeSeries | null;
  loadingTimeseries: boolean;
  timeseriesError: string | null;
  compareLogPath: string;
  compareSeries: PlayLogTimeSeries | null;
  loadingCompare: boolean;
  viewMode: "analytics" | "raw";
  reportPreview: ReportPreview | null;
  screenshots: ScreenshotInfo[];
  isGameRunning: boolean;
  capturingScreenshot: boolean;
  customRedactions: string[];
  reportEndpointUrl: string | null;
  sendingReport: boolean;
  perfLogSent: boolean;
  sharingPerfLog: boolean;
  onSelectLogSource: (path: string, openCharts?: boolean) => void;
  onSelectCompareLog: (path: string) => void;
  onChangeViewMode: (mode: "analytics" | "raw") => void;
  onRefreshLogs: () => void;
  onClearSessionLogs: () => void;
  onCaptureScreenshot: () => void;
  onCopyScreenshot: (shot: ScreenshotInfo) => Promise<void>;
  onOpenScreenshotsFolder: () => void;
  onSendReport: () => void;
  onSharePerfLog: () => void;
  onExportZip: () => void;
  onCopySummary: () => Promise<void>;
  onSubmitGithubIssue: () => void;
  onOpenLogsFolder: () => void;
  onUpdateCustomRedactions: (terms: string[]) => void;
  onRunDoctor?: (logPath: string, force?: boolean) => Promise<void>;
  doctorBusyPath?: string | null;
}

function doctorBadgeStyle(severity?: string | null): {
  background: string;
  border: string;
  color: string;
} {
  if (severity === "error") {
    return {
      background: "rgba(239, 68, 68, 0.16)",
      border: "1px solid rgba(239, 68, 68, 0.45)",
      color: "var(--err, #f87171)",
    };
  }
  if (severity === "warning") {
    return {
      background: "rgba(245, 158, 11, 0.16)",
      border: "1px solid rgba(245, 158, 11, 0.45)",
      color: "var(--warn, #fbbf24)",
    };
  }
  return {
    background: "rgba(59, 130, 246, 0.14)",
    border: "1px solid rgba(59, 130, 246, 0.35)",
    color: "var(--accent)",
  };
}

type LogFilterKind = "all" | "errors" | "warnings" | "perf";
type PreviewMode = "none" | "markdown" | "json";

export function LogsReportView({
  sessionLogs,
  victoryLogs,
  selectedLogPath,
  selectedLogContent,
  analysis,
  timeseries,
  loadingTimeseries,
  timeseriesError,
  compareLogPath,
  compareSeries,
  loadingCompare,
  viewMode,
  reportPreview,
  screenshots,
  isGameRunning,
  capturingScreenshot,
  customRedactions,
  reportEndpointUrl,
  sendingReport,
  perfLogSent,
  sharingPerfLog,
  onSelectLogSource,
  onSelectCompareLog,
  onChangeViewMode,
  onRefreshLogs,
  onClearSessionLogs,
  onCaptureScreenshot,
  onCopyScreenshot,
  onOpenScreenshotsFolder,
  onSendReport,
  onSharePerfLog,
  onExportZip,
  onCopySummary,
  onSubmitGithubIssue,
  onOpenLogsFolder,
  onUpdateCustomRedactions,
  onRunDoctor,
  doctorBusyPath = null,
}: LogsReportViewProps) {
  const [search, setSearch] = useState("");
  const [filterKind, setFilterKind] = useState<LogFilterKind>("all");
  const [autoScroll, setAutoScroll] = useState(true);
  const [copied, setCopied] = useState(false);
  const [copiedLog, setCopiedLog] = useState(false);
  const [copiedShotPath, setCopiedShotPath] = useState<string | null>(null);
  const [previewMode, setPreviewMode] = useState<PreviewMode>("none");
  const [redactInput, setRedactInput] = useState(customRedactions.join(", "));
  const [doctorHistoryOpen, setDoctorHistoryOpen] = useState(false);
  const boxRef = useRef<HTMLDivElement | null>(null);

  const selectedLogSummary = useMemo(
    () => victoryLogs.find((f) => f.path === selectedLogPath) ?? null,
    [victoryLogs, selectedLogPath]
  );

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
            onChange={(e) => onSelectLogSource(e.target.value, true)}
          >
            <option value="">Live Session ({sessionLogs.length} lines)</option>
            {victoryLogs.map((f) => (
              <option key={f.path} value={f.path}>
                {f.doctor_code ? `[${f.doctor_code}] ` : ""}
                {f.name} ({Math.max(1, Math.round(f.size_bytes / 1024))} KB)
              </option>
            ))}
          </select>

          {selectedLogPath !== "" && onRunDoctor && (
            <button
              type="button"
              className="btn"
              disabled={doctorBusyPath === selectedLogPath}
              onClick={() => onRunDoctor(selectedLogPath, false)}
              title={
                selectedLogSummary?.doctor_code
                  ? `View MiniXS Doctor diagnosis (${selectedLogSummary.doctor_code}: ${selectedLogSummary.doctor_title ?? ""})`
                  : "Run MiniXS Doctor on this log file"
              }
              style={{ display: "inline-flex", alignItems: "center", gap: 5 }}
            >
              <Stethoscope size={13} />
              <span>
                {doctorBusyPath === selectedLogPath
                  ? "Diagnosing..."
                  : selectedLogSummary?.doctor_code
                  ? `View Doctor (${selectedLogSummary.doctor_code})`
                  : "Run Doctor"}
              </span>
            </button>
          )}

          {selectedLogPath !== "" && (
            <div className="seg" role="tablist" aria-label="Log inspection mode">
              <button
                type="button"
                role="tab"
                aria-selected={viewMode === "analytics"}
                className={viewMode === "analytics" ? "active" : ""}
                onClick={() => onChangeViewMode("analytics")}
              >
                <BarChart3 size={12} style={{ marginRight: 4, verticalAlign: -2 }} />
                Analytics &amp; Charts
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={viewMode === "raw"}
                className={viewMode === "raw" ? "active" : ""}
                onClick={() => onChangeViewMode("raw")}
              >
                <FileText size={12} style={{ marginRight: 4, verticalAlign: -2 }} />
                Raw Log
              </button>
            </div>
          )}

          {(selectedLogPath === "" || viewMode === "raw") && (
            <>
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
            </>
          )}
        </div>

        <div className="logs-toolbar-group">
          {(selectedLogPath === "" || viewMode === "raw") && (
            <>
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
            </>
          )}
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

      {/* Quick Clickable Recent Play Logs Strip */}
      {victoryLogs.length > 0 && (
        <div className="logs-recent-strip">
          <span className="logs-recent-label">Recent Runs:</span>
          <button
            type="button"
            className={`logs-recent-chip ${selectedLogPath === "" ? "active" : ""}`}
            onClick={() => onSelectLogSource("", false)}
          >
            <span>Live Session</span>
          </button>
          {onRunDoctor && victoryLogs.length > 0 && (
            <button
              type="button"
              className={`logs-recent-chip ${doctorHistoryOpen ? "active" : ""}`}
              onClick={() => setDoctorHistoryOpen((v) => !v)}
              title="Expand all session logs with saved Doctor diagnoses"
            >
              {doctorHistoryOpen ? <ChevronDown size={11} /> : <ChevronRight size={11} />}
              <Stethoscope size={11} />
              <span>All Logs &amp; Doctor ({victoryLogs.length})</span>
            </button>
          )}
          {victoryLogs.slice(0, 6).map((f) => {
            const isActive = selectedLogPath === f.path;
            const shortName = f.name
              .replace(/^minixs-play-/i, "")
              .replace(/^minivi-play-/i, "")
              .replace(/^victory-play-/i, "")
              .replace(/\.log$/i, "");
            const hasBadge = Boolean(f.doctor_code && f.doctor_code !== "MXS-000");
            return (
              <div
                key={f.path}
                style={{ display: "inline-flex", alignItems: "center", gap: 3 }}
              >
                <button
                  type="button"
                  className={`logs-recent-chip mono ${isActive ? "active" : ""}`}
                  title={`View Run Analytics & Charts for ${f.name}`}
                  onClick={() => onSelectLogSource(f.path, true)}
                >
                  <BarChart3 size={11} />
                  <span>{shortName}</span>
                  {hasBadge && (
                    <span
                      className="mono"
                      style={{
                        ...doctorBadgeStyle(f.doctor_severity),
                        fontSize: 10,
                        fontWeight: 700,
                        padding: "0 5px",
                        borderRadius: 99,
                        lineHeight: "15px",
                      }}
                      title={f.doctor_title ?? f.doctor_code ?? undefined}
                    >
                      {f.doctor_code}
                    </span>
                  )}
                  <span className="logs-recent-kb">
                    {Math.max(1, Math.round(f.size_bytes / 1024))}K
                  </span>
                </button>
                {onRunDoctor && (
                  <button
                    type="button"
                    className="logs-recent-chip"
                    disabled={doctorBusyPath === f.path}
                    onClick={() => onRunDoctor(f.path, false)}
                    title={
                      f.doctor_code
                        ? `View Doctor (${f.doctor_code})`
                        : `Run MiniXS Doctor on ${f.name}`
                    }
                    style={{ padding: "3px 6px" }}
                  >
                    <Stethoscope size={11} />
                    <span style={{ fontSize: 11 }}>
                      {doctorBusyPath === f.path
                        ? "..."
                        : f.doctor_code
                        ? "View"
                        : "Doctor"}
                    </span>
                  </button>
                )}
              </div>
            );
          })}
        </div>
      )}

      {/* Expandable Full Log History with Saved Doctor Badges & Per-Row Actions */}
      {doctorHistoryOpen && victoryLogs.length > 0 && onRunDoctor && (
        <div
          style={{
            borderBottom: "1px solid var(--border)",
            background: "var(--surface-2, rgba(255,255,255,0.02))",
            maxHeight: 210,
            overflowY: "auto",
            padding: "6px 12px",
            display: "flex",
            flexDirection: "column",
            gap: 4,
          }}
        >
          {victoryLogs.map((f) => {
            const isSelected = selectedLogPath === f.path;
            const hasCode = Boolean(f.doctor_code);
            return (
              <div
                key={f.path}
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 10,
                  padding: "5px 8px",
                  borderRadius: 6,
                  background: isSelected ? "rgba(59,130,246,0.1)" : "transparent",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                <button
                  type="button"
                  onClick={() => onSelectLogSource(f.path, true)}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: 8,
                    background: "none",
                    border: "none",
                    color: "var(--text-primary)",
                    cursor: "pointer",
                    minWidth: 0,
                    textAlign: "left",
                    padding: 0,
                  }}
                >
                  <span className="mono" style={{ fontSize: 12, fontWeight: 500 }}>
                    {f.name}
                  </span>
                  <span className="mono" style={{ fontSize: 11, color: "var(--text-muted)" }}>
                    {Math.max(1, Math.round(f.size_bytes / 1024))} KB
                  </span>
                  {hasCode && (
                    <span
                      className="mono"
                      style={{
                        ...doctorBadgeStyle(f.doctor_severity),
                        fontSize: 10.5,
                        fontWeight: 700,
                        padding: "1px 6px",
                        borderRadius: 99,
                      }}
                    >
                      {f.doctor_code}
                    </span>
                  )}
                  {f.doctor_title && (
                    <span
                      style={{
                        fontSize: 11.5,
                        color: "var(--text-secondary)",
                        overflow: "hidden",
                        textOverflow: "ellipsis",
                        whiteSpace: "nowrap",
                      }}
                    >
                      {f.doctor_title}
                    </span>
                  )}
                </button>
                <div style={{ display: "flex", gap: 6, flexShrink: 0 }}>
                  <button
                    type="button"
                    className="btn"
                    style={{ padding: "3px 8px", fontSize: 11.5 }}
                    disabled={doctorBusyPath === f.path}
                    onClick={() => onRunDoctor(f.path, false)}
                  >
                    <Stethoscope size={12} />
                    <span>
                      {doctorBusyPath === f.path
                        ? "Diagnosing..."
                        : hasCode
                        ? "View Doctor"
                        : "Run Doctor"}
                    </span>
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* Main Content Area: Either Run Analytics & Charts OR Inline Diagnostics + Screenshots + Raw Console */}
      {selectedLogPath !== "" && viewMode === "analytics" ? (
        <>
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
                  {reportPreview.report_endpoint ?? "Custom webhook not set (optional in Settings)"}
                </span>
              </div>
              <pre style={{ margin: 0, whiteSpace: "pre-wrap", fontFamily: "inherit" }}>
                {previewMode === "json"
                  ? reportPreview.sanitized_json_preview
                  : reportPreview.markdown_summary}
              </pre>
            </div>
          )}
          <RunAnalyticsPanel
            selectedLogPath={selectedLogPath}
            victoryLogs={victoryLogs}
            timeseries={timeseries}
            loading={loadingTimeseries}
            error={timeseriesError}
            analysis={analysis}
            compareLogPath={compareLogPath}
            compareSeries={compareSeries}
            loadingCompare={loadingCompare}
            onSelectCompareLog={onSelectCompareLog}
            onSwitchToRawLog={() => onChangeViewMode("raw")}
          />
        </>
      ) : (
        <>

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

      {/* Compact Session Screenshots (F12) Strip */}
      <div className="screenshots-strip">
        <div className="screenshots-strip-head">
          <div style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
            <Camera size={13} style={{ color: "var(--accent)" }} />
            <span style={{ fontSize: 12, fontWeight: 600, color: "var(--text-primary)" }}>
              Session Screenshots (F12)
            </span>
            <span className="mono" style={{ fontSize: 11, color: "var(--text-muted)" }}>
              {screenshots.length > 0
                ? `${screenshots.length} captured · auto-bundled in Export .zip (up to 5)`
                : "Press F12 in-game for lossless native-res PNGs (auto-bundled in Export .zip)"}
            </span>
          </div>
          <div style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            <button
              type="button"
              className="btn"
              style={{ height: 25, padding: "0 9px", fontSize: 11.5 }}
              disabled={!isGameRunning || capturingScreenshot}
              onClick={onCaptureScreenshot}
              title={
                isGameRunning
                  ? "Capture full-resolution client-area PNG of the running MiniXS window"
                  : "Launch Play first, or press F12 while playing"
              }
            >
              <Camera size={12} />
              <span>{capturingScreenshot ? "Capturing..." : "Capture Now"}</span>
            </button>
            <button
              type="button"
              className="btn"
              style={{ height: 25, padding: "0 9px", fontSize: 11.5 }}
              onClick={onOpenScreenshotsFolder}
            >
              <FolderOpen size={12} />
              <span>Open Screenshots Folder</span>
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
                <div key={shot.path} className="shot-card" title={`${shot.name} (${sizeLabel})`}>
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
                      className="btn"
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
                      <Copy size={11} />
                      <span>{isCopied ? "Copied" : "Copy Image"}</span>
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>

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
              {reportPreview.report_endpoint ?? "Custom webhook not set (optional in Settings)"}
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
        </>
      )}

      {/* Bottom Report & Sanitizer Action Strip */}
      <div className="logs-footer">
        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          {(() => {
            const activeEndpoint = (
              reportPreview?.report_endpoint ??
              reportEndpointUrl ??
              ""
            ).trim();
            const hasEndpoint = activeEndpoint.length > 0;
            return (
              <>
                {hasEndpoint && (
                  <button
                    type="button"
                    className="btn btn-primary"
                    disabled={sendingReport}
                    onClick={onSendReport}
                    title={`POST sanitized JSON report to ${activeEndpoint}`}
                  >
                    {sendingReport ? "Sending..." : "Send Report"}
                  </button>
                )}
                <button
                  type="button"
                  className={perfLogSent ? "btn" : "btn btn-primary"}
                  disabled={perfLogSent || sharingPerfLog}
                  onClick={onSharePerfLog}
                  title={
                    perfLogSent
                      ? "This log has already been shared"
                      : "Send a redacted diagnostic log slice (max 190 KB, no usernames or file paths) to help improve MiniXS FPS, VRAM, and stability"
                  }
                >
                  {perfLogSent ? (
                    <>
                      <Check size={13} style={{ color: "var(--ok)" }} />
                      <span>Sent ✓</span>
                    </>
                  ) : (
                    <>
                      <Send size={13} />
                      <span>{sharingPerfLog ? "Sharing..." : "Share Anonymized Log"}</span>
                    </>
                  )}
                </button>
                <button
                  type="button"
                  className="btn"
                  onClick={onExportZip}
                  title="Export a privacy-sanitized .zip with logs, hardware/settings snapshot, and F12 screenshots"
                >
                  Export .zip
                </button>
                <button
                  type="button"
                  className={hasEndpoint ? "btn" : "btn btn-primary"}
                  onClick={onSubmitGithubIssue}
                  title="Open a pre-filled GitHub issue on Androtim/MiniXS (attach your exported .zip)"
                >
                  Open GitHub Issue
                </button>
              </>
            );
          })()}
          <button type="button" className="btn" onClick={handleCopy}>
            {copied ? "Copied Summary" : "Copy Summary"}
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
