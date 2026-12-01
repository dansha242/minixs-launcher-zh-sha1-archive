import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  AlertTriangle,
  Archive,
  Check,
  Copy,
  ExternalLink,
  FolderOpen,
  RefreshCw,
  Search,
  ShieldCheck,
  Trash2,
} from "lucide-react";

import type {
  LogAnalysis,
  LogFileSummary,
  ProcessLogLine,
  ReportPreview,
} from "../types/launcher";

interface LogsReportViewProps {
  sessionLogs: ProcessLogLine[];
  victoryLogs: LogFileSummary[];
  selectedLogPath: string; // "" means live session
  selectedLogContent: string;
  analysis: LogAnalysis | null;
  reportPreview: ReportPreview | null;
  customRedactions: string[];
  onSelectLogSource: (path: string) => void;
  onRefreshLogs: () => void;
  onClearSessionLogs: () => void;
  onExportZip: () => void;
  onCopySummary: () => Promise<void>;
  onSubmitGithubIssue: () => void;
  onOpenLogsFolder: () => void;
  onUpdateCustomRedactions: (terms: string[]) => void;
}

type LogFilterKind = "all" | "errors" | "warnings" | "perf";

export function LogsReportView({
  sessionLogs,
  victoryLogs,
  selectedLogPath,
  selectedLogContent,
  analysis,
  reportPreview,
  customRedactions,
  onSelectLogSource,
  onRefreshLogs,
  onClearSessionLogs,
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
  const [showPreview, setShowPreview] = useState(false);
  const [redactInput, setRedactInput] = useState(customRedactions.join(", "));
  const logBoxRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    setRedactInput(customRedactions.join(", "));
  }, [customRedactions]);

  const handleCopy = async () => {
    await onCopySummary();
    setCopied(true);
    setTimeout(() => setCopied(false), 2200);
  };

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
              stream: lower.includes("error") || lower.includes("fatal")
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
    if (autoScroll && logBoxRef.current) {
      logBoxRef.current.scrollTop = logBoxRef.current.scrollHeight;
    }
  }, [displayLines.length, autoScroll]);

  return (
    <>
      <div className="page-header">
        <div>
          <h1 className="page-title">Logs & One-Click Report</h1>
          <p className="page-subtitle">
            Inspect live output or runtime logs and share privacy-sanitized bug reports in one click.
          </p>
        </div>
        <button type="button" className="btn btn-sm" onClick={onOpenLogsFolder}>
          <FolderOpen size={13} />
          <span>Open Logs Folder</span>
        </button>
      </div>

      {/* 3 One-Click Sharing Actions */}
      <section className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">
              <ShieldCheck size={15} color="var(--status-ok)" />
              <span>One-Click Bug & Run Sharing (Automatically Sanitized)</span>
            </h2>
            <p className="card-desc">
              Strips Windows usernames (<span className="mono">&lt;USER&gt;</span>), personal paths,
              and your title folder name (<span className="mono">&lt;TITLE_DIR&gt;</span>) before exporting.
            </p>
          </div>
          <button
            type="button"
            className="btn btn-subtle btn-sm"
            onClick={() => setShowPreview((v) => !v)}
          >
            {showPreview ? "Hide Summary Preview" : "Preview Sanitized Summary"}
          </button>
        </div>

        <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
          <button type="button" className="btn btn-primary" onClick={onExportZip}>
            <Archive size={14} />
            <span>Export Report .zip</span>
          </button>

          <button type="button" className="btn" onClick={handleCopy}>
            {copied ? <Check size={14} color="var(--status-ok)" /> : <Copy size={14} />}
            <span>{copied ? "Copied Markdown Summary" : "Copy Summary"}</span>
          </button>

          <button type="button" className="btn" onClick={onSubmitGithubIssue}>
            <ExternalLink size={14} />
            <span>Submit GitHub Report</span>
          </button>
        </div>

        <div style={{ marginTop: 12, display: "flex", alignItems: "center", gap: 8 }}>
          <label
            htmlFor="custom-redact"
            style={{ fontSize: 12, color: "var(--text-secondary)", whiteSpace: "nowrap" }}
          >
            Extra words to redact:
          </label>
          <input
            id="custom-redact"
            type="text"
            className="input input-full"
            style={{ height: 30, fontSize: 12.5 }}
            placeholder="Optional comma-separated terms to replace with <REDACTED>"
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

        {showPreview && reportPreview && (
          <div className="release-notes mono" style={{ marginTop: 12, maxHeight: 220 }}>
            {reportPreview.markdown_summary}
          </div>
        )}
      </section>

      {/* Automatic Plain-English Diagnostics */}
      {analysis && (analysis.diagnostics.length > 0 || analysis.detected_fps_avg != null) && (
        <section className="card">
          <div className="card-header" style={{ marginBottom: 10 }}>
            <h2 className="card-title">Plain-English Diagnosis & Telemetry</h2>
            <div className="pill-row">
              {analysis.detected_fps_avg != null && (
                <span className="info-chip accent-chip mono">
                  Avg {analysis.detected_fps_avg.toFixed(1)} FPS (min{" "}
                  {analysis.detected_fps_min?.toFixed(1)} / max{" "}
                  {analysis.detected_fps_max?.toFixed(1)})
                </span>
              )}
              <span className="info-chip mono">{analysis.error_count} errors</span>
              <span className="info-chip mono">{analysis.warning_count} warnings</span>
            </div>
          </div>

          {analysis.diagnostics.length > 0 ? (
            <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
              {analysis.diagnostics.map((d) => (
                <div
                  key={d.id}
                  className={`banner ${d.severity === "error" ? "err" : "warn"}`}
                  style={{ flexDirection: "column", gap: 4 }}
                >
                  <div style={{ display: "flex", alignItems: "center", gap: 8, fontWeight: 600 }}>
                    {d.severity === "error" ? (
                      <AlertCircle size={15} color="var(--status-err)" />
                    ) : (
                      <AlertTriangle size={15} color="var(--status-warn)" />
                    )}
                    <span>{d.title}</span>
                  </div>
                  <div style={{ fontSize: 12.5, color: "var(--text-primary)" }}>{d.explanation}</div>
                  <div style={{ fontSize: 12.5, color: "var(--text-secondary)" }}>
                    <strong>Suggested fix:</strong> {d.suggestion}
                  </div>
                  <div className="mono" style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
                    {d.sample_line}
                  </div>
                </div>
              ))}
            </div>
          ) : (
            <div style={{ fontSize: 13, color: "var(--text-secondary)" }}>
              No known fatal error signatures detected in this log.
            </div>
          )}
        </section>
      )}

      {/* Searchable Log Viewer */}
      <section className="card">
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 10,
            marginBottom: 10,
            flexWrap: "wrap",
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            <select
              className="select mono"
              style={{ maxWidth: 310 }}
              value={selectedLogPath}
              onChange={(e) => onSelectLogSource(e.target.value)}
            >
              <option value="">Live Launcher Session ({sessionLogs.length} lines)</option>
              {victoryLogs.map((f) => (
                <option key={f.path} value={f.path}>
                  {f.name} ({Math.max(1, Math.round(f.size_bytes / 1024))} KB)
                </option>
              ))}
            </select>

            <button type="button" className="btn btn-sm" onClick={onRefreshLogs}>
              <RefreshCw size={13} />
              <span>Refresh</span>
            </button>

            {selectedLogPath === "" && sessionLogs.length > 0 && (
              <button
                type="button"
                className="btn btn-subtle btn-sm"
                onClick={onClearSessionLogs}
              >
                <Trash2 size={13} />
                <span>Clear</span>
              </button>
            )}
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            <div className="segmented">
              {(
                [
                  ["all", "All"],
                  ["errors", "Errors"],
                  ["warnings", "Warnings"],
                  ["perf", "FPS"],
                ] as [LogFilterKind, string][]
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  className={`segmented-btn ${filterKind === id ? "active" : ""}`}
                  style={{ padding: "3px 9px", fontSize: 12 }}
                  onClick={() => setFilterKind(id)}
                >
                  {label}
                </button>
              ))}
            </div>

            <div style={{ position: "relative" }}>
              <Search
                size={13}
                style={{
                  position: "absolute",
                  left: 9,
                  top: "50%",
                  transform: "translateY(-50%)",
                  color: "var(--text-muted)",
                }}
              />
              <input
                type="text"
                className="input"
                style={{ paddingLeft: 28, width: 190, height: 30, fontSize: 12.5 }}
                placeholder="Search log lines..."
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            </div>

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
              <span>Auto-scroll</span>
            </label>
          </div>
        </div>

        <div className="log-viewer" ref={logBoxRef}>
          {displayLines.length === 0 ? (
            <div style={{ color: "#8a94a6", padding: "4px 6px" }}>
              {selectedLogPath === ""
                ? "No captured launcher output yet. Run Play or a Setup helper to stream live logs here."
                : "No lines match the current filter."}
            </div>
          ) : (
            displayLines.map((line) => (
              <div key={line.num} className={`log-line ${line.stream}`}>
                <span className="log-num">{line.num}</span>
                <span>
                  {line.timestamp && <span className="log-ts">{line.timestamp}</span>}
                  {line.text}
                </span>
              </div>
            ))
          )}
        </div>
      </section>
    </>
  );
}
