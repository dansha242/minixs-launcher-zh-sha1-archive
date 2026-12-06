import { useMemo, useState } from "react";
import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  Cpu,
  GitCompare,
  HardDrive,
  Info,
  X,
  XCircle,
} from "lucide-react";

import type {
  FpsTimePoint,
  LogAnalysis,
  LogFileSummary,
  MemTimePoint,
  PlayLogTimeSeries,
} from "../types/launcher";

interface RunAnalyticsPanelProps {
  selectedLogPath: string;
  victoryLogs: LogFileSummary[];
  timeseries: PlayLogTimeSeries | null;
  loading: boolean;
  error: string | null;
  analysis: LogAnalysis | null;
  compareLogPath: string;
  compareSeries: PlayLogTimeSeries | null;
  loadingCompare: boolean;
  onSelectCompareLog: (path: string) => void;
  onSwitchToRawLog: () => void;
}

function fmtDuration(secs: number | null): string {
  if (secs == null || !Number.isFinite(secs) || secs < 0) return "N/A";
  const total = Math.round(secs);
  const mins = Math.floor(total / 60);
  const rem = total % 60;
  if (mins >= 60) {
    const hrs = Math.floor(mins / 60);
    const m = mins % 60;
    return `${hrs}h ${m}m`;
  }
  return mins > 0 ? `${mins}m ${String(rem).padStart(2, "0")}s` : `${rem}s`;
}

function fmtAxisTime(secs: number): string {
  const total = Math.max(0, Math.round(secs));
  const mins = Math.floor(total / 60);
  const rem = total % 60;
  return mins > 0 ? `${mins}:${String(rem).padStart(2, "0")}` : `${rem}s`;
}

function mbToGb(mb: number | null): number | null {
  if (mb == null || !Number.isFinite(mb)) return null;
  return mb / 1024;
}

function fmtGb(mb: number | null): string {
  const gb = mbToGb(mb);
  return gb == null ? "N/A" : `${gb.toFixed(1)} GB`;
}

function fmtNum(v: number | null, digits = 1, suffix = ""): string {
  if (v == null || !Number.isFinite(v)) return "N/A";
  return `${v.toFixed(digits)}${suffix}`;
}

interface DeltaPill {
  text: string;
  tone: "better" | "worse" | "neutral";
}

function makeDelta(
  current: number | null,
  baseline: number | null,
  opts: {
    higherIsBetter: boolean;
    digits?: number;
    suffix: string;
    scale?: number;
    epsilon?: number;
  }
): DeltaPill | null {
  if (
    current == null ||
    baseline == null ||
    !Number.isFinite(current) ||
    !Number.isFinite(baseline)
  ) {
    return null;
  }
  const scale = opts.scale ?? 1;
  const diff = (current - baseline) * scale;
  const eps = opts.epsilon ?? 0.05;
  const digits = opts.digits ?? 1;
  if (Math.abs(diff) < eps) {
    return { text: `0${opts.suffix}`, tone: "neutral" };
  }
  const sign = diff > 0 ? "+" : "";
  const isBetter = opts.higherIsBetter ? diff > 0 : diff < 0;
  return {
    text: `${sign}${diff.toFixed(digits)}${opts.suffix}`,
    tone: isBetter ? "better" : "worse",
  };
}

interface ShadeBand {
  startT: number;
  endT: number;
  kind: "menu" | "compiling";
}

function buildPhaseBands(points: FpsTimePoint[]): ShadeBand[] {
  if (points.length === 0) return [];
  const bands: ShadeBand[] = [];
  let current: ShadeBand | null = null;

  for (let i = 0; i < points.length; i++) {
    const p = points[i];
    const kind: "menu" | "compiling" | null = p.compiling
      ? "compiling"
      : !p.in_world
      ? "menu"
      : null;
    const prevT = i > 0 ? (points[i - 1].t_secs + p.t_secs) / 2 : p.t_secs;
    const nextT = i + 1 < points.length ? (p.t_secs + points[i + 1].t_secs) / 2 : p.t_secs;

    if (kind) {
      if (current && current.kind === kind) {
        current.endT = nextT;
      } else {
        if (current) bands.push(current);
        current = { startT: prevT, endT: nextT, kind };
      }
    } else if (current) {
      bands.push(current);
      current = null;
    }
  }
  if (current) bands.push(current);
  return bands;
}

function buildPolyline(
  pts: { x: number; y: number }[]
): string {
  if (pts.length === 0) return "";
  return pts.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" ");
}

function buildAreaPath(pts: { x: number; y: number }[], baselineY: number): string {
  if (pts.length < 2) return "";
  const first = pts[0];
  const last = pts[pts.length - 1];
  const line = pts.map((p) => `L ${p.x.toFixed(1)} ${p.y.toFixed(1)}`).join(" ");
  return `M ${first.x.toFixed(1)} ${baselineY.toFixed(1)} ${line} L ${last.x.toFixed(
    1
  )} ${baselineY.toFixed(1)} Z`;
}

function nearestIndexByT<T extends { t_secs: number }>(items: T[], targetT: number): number {
  if (items.length <= 1) return 0;
  let lo = 0;
  let hi = items.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (items[mid].t_secs < targetT) lo = mid + 1;
    else hi = mid;
  }
  if (lo > 0 && Math.abs(items[lo - 1].t_secs - targetT) <= Math.abs(items[lo].t_secs - targetT)) {
    return lo - 1;
  }
  return lo;
}

const SVG_W = 760;
const SVG_H = 190;
const PAD_L = 48;
const PAD_R = 46;
const PAD_T = 14;
const PAD_B = 26;
const PLOT_W = SVG_W - PAD_L - PAD_R;
const PLOT_H = SVG_H - PAD_T - PAD_B;

function FpsFrametimeChart({
  points,
  bands,
}: {
  points: FpsTimePoint[];
  bands: ShadeBand[];
}) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const [showFrametime, setShowFrametime] = useState(true);

  const bounds = useMemo(() => {
    if (points.length === 0) {
      return { minT: 0, maxT: 1, maxFps: 60, maxFt: 100 };
    }
    const minT = points[0].t_secs;
    const maxT = Math.max(minT + 1, points[points.length - 1].t_secs);
    // Use in-world max when available so 500 FPS title screen spikes don't crush gameplay curve
    const iwFps = points.filter((p) => p.in_world).map((p) => p.fps);
    const fpsPool = iwFps.length > 0 ? iwFps : points.map((p) => p.fps);
    const rawMaxFps = Math.max(...fpsPool, 10);
    const maxFps = Math.ceil((rawMaxFps * 1.15) / 5) * 5;
    const rawMaxFt = Math.max(...points.map((p) => Math.min(p.frametime_ms, 500)), 16.7);
    const maxFt = Math.ceil((rawMaxFt * 1.12) / 10) * 10;
    return { minT, maxT, maxFps, maxFt };
  }, [points]);

  if (points.length === 0) {
    return (
      <div className="analytics-chart-card">
        <div className="analytics-chart-head">
          <div className="analytics-chart-title">
            <Activity size={13} />
            <span>FPS &amp; Frame Time</span>
          </div>
        </div>
        <div className="analytics-chart-empty">No frame-rate windows recorded in this log.</div>
      </div>
    );
  }

  const xOf = (t: number) =>
    PAD_L + ((t - bounds.minT) / Math.max(0.001, bounds.maxT - bounds.minT)) * PLOT_W;
  const yFps = (fps: number) =>
    PAD_T + PLOT_H - (Math.min(fps, bounds.maxFps) / Math.max(1, bounds.maxFps)) * PLOT_H;
  const yFt = (ft: number) =>
    PAD_T + PLOT_H - (Math.min(ft, bounds.maxFt) / Math.max(1, bounds.maxFt)) * PLOT_H;

  const fpsCoords = points.map((p) => ({ x: xOf(p.t_secs), y: yFps(p.fps) }));
  const ftCoords = points.map((p) => ({ x: xOf(p.t_secs), y: yFt(p.frametime_ms) }));
  const hovered = hoverIdx != null ? points[hoverIdx] : null;
  const yTicks = [0, 0.25, 0.5, 0.75, 1];
  const xTicks = [0, 0.25, 0.5, 0.75, 1];

  const handleMouseMove = (e: React.MouseEvent<SVGSVGElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    if (rect.width <= 0) return;
    const svgX = ((e.clientX - rect.left) / rect.width) * SVG_W;
    const clamped = Math.max(PAD_L, Math.min(PAD_L + PLOT_W, svgX));
    const ratio = (clamped - PAD_L) / PLOT_W;
    const targetT = bounds.minT + ratio * (bounds.maxT - bounds.minT);
    setHoverIdx(nearestIndexByT(points, targetT));
  };

  return (
    <div className="analytics-chart-card">
      <div className="analytics-chart-head">
        <div className="analytics-chart-title">
          <Activity size={13} style={{ color: "var(--ok)" }} />
          <span>FPS &amp; Frame Time over Time</span>
        </div>
        <div className="analytics-chart-legend">
          <span className="legend-item">
            <span className="legend-swatch" style={{ background: "#22c55e" }} />
            FPS
          </span>
          <button
            type="button"
            className={`legend-toggle ${showFrametime ? "active" : ""}`}
            onClick={() => setShowFrametime((v) => !v)}
          >
            <span className="legend-swatch dashed" style={{ borderColor: "#f59e0b" }} />
            Frame Time (ms)
          </button>
          <span className="legend-item muted">
            <span className="legend-box menu" />
            Menu / Load
          </span>
          <span className="legend-item muted">
            <span className="legend-box compile" />
            Compiling
          </span>
        </div>
      </div>

      <div className="analytics-svg-wrap">
        <svg
          viewBox={`0 0 ${SVG_W} ${SVG_H}`}
          className="analytics-svg"
          onMouseMove={handleMouseMove}
          onMouseLeave={() => setHoverIdx(null)}
          role="img"
          aria-label="FPS and frame time over session duration"
        >
          <defs>
            <linearGradient id="fpsAreaGrad" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="#22c55e" stopOpacity="0.24" />
              <stop offset="100%" stopColor="#22c55e" stopOpacity="0.01" />
            </linearGradient>
          </defs>

          {/* Horizontal grid & Y labels */}
          {yTicks.map((frac) => {
            const y = PAD_T + PLOT_H * (1 - frac);
            const fpsVal = Math.round(bounds.maxFps * frac);
            const ftVal = Math.round(bounds.maxFt * frac);
            return (
              <g key={frac}>
                <line
                  x1={PAD_L}
                  y1={y}
                  x2={PAD_L + PLOT_W}
                  y2={y}
                  className="chart-grid-line"
                />
                <text x={PAD_L - 7} y={y + 3.5} textAnchor="end" className="chart-axis-text">
                  {fpsVal}
                </text>
                {showFrametime && (
                  <text
                    x={PAD_L + PLOT_W + 7}
                    y={y + 3.5}
                    textAnchor="start"
                    className="chart-axis-text amber"
                  >
                    {ftVal}ms
                  </text>
                )}
              </g>
            );
          })}

          {/* Shaded menu/loading and pipeline compile bands */}
          {bands.map((b, idx) => {
            const x1 = Math.max(PAD_L, xOf(b.startT));
            const x2 = Math.min(PAD_L + PLOT_W, xOf(b.endT));
            const w = Math.max(2, x2 - x1);
            return (
              <rect
                key={`${b.kind}-${idx}`}
                x={x1}
                y={PAD_T}
                width={w}
                height={PLOT_H}
                className={b.kind === "compiling" ? "chart-band-compile" : "chart-band-menu"}
              />
            );
          })}

          {/* X axis labels */}
          {xTicks.map((frac) => {
            const t = bounds.minT + frac * (bounds.maxT - bounds.minT);
            const x = PAD_L + frac * PLOT_W;
            return (
              <text
                key={frac}
                x={x}
                y={SVG_H - 7}
                textAnchor={frac === 0 ? "start" : frac === 1 ? "end" : "middle"}
                className="chart-axis-text"
              >
                {fmtAxisTime(t)}
              </text>
            );
          })}

          {/* Area + polylines */}
          {fpsCoords.length >= 2 && (
            <path d={buildAreaPath(fpsCoords, PAD_T + PLOT_H)} fill="url(#fpsAreaGrad)" />
          )}
          {showFrametime && ftCoords.length >= 2 && (
            <polyline
              points={buildPolyline(ftCoords)}
              fill="none"
              stroke="#f59e0b"
              strokeWidth="1.4"
              strokeDasharray="4 3"
              opacity="0.82"
            />
          )}
          {fpsCoords.length >= 2 ? (
            <polyline
              points={buildPolyline(fpsCoords)}
              fill="none"
              stroke="#22c55e"
              strokeWidth="2"
              strokeLinejoin="round"
            />
          ) : (
            <circle cx={fpsCoords[0].x} cy={fpsCoords[0].y} r="3.5" fill="#22c55e" />
          )}

          {/* Hover crosshair */}
          {hovered && hoverIdx != null && (
            <g>
              <line
                x1={fpsCoords[hoverIdx].x}
                y1={PAD_T}
                x2={fpsCoords[hoverIdx].x}
                y2={PAD_T + PLOT_H}
                className="chart-crosshair"
              />
              <circle
                cx={fpsCoords[hoverIdx].x}
                cy={fpsCoords[hoverIdx].y}
                r="4"
                fill="#22c55e"
                stroke="var(--bg-elevated)"
                strokeWidth="1.5"
              />
              {showFrametime && (
                <circle
                  cx={ftCoords[hoverIdx].x}
                  cy={ftCoords[hoverIdx].y}
                  r="3.2"
                  fill="#f59e0b"
                  stroke="var(--bg-elevated)"
                  strokeWidth="1.5"
                />
              )}
            </g>
          )}
        </svg>

        {hovered && (
          <div className="analytics-hover-bar mono">
            <span>t = {fmtAxisTime(hovered.t_secs)}</span>
            <span style={{ color: "#22c55e" }}>{hovered.fps.toFixed(1)} fps</span>
            <span style={{ color: "#f59e0b" }}>{hovered.frametime_ms.toFixed(1)} ms</span>
            <span>{hovered.draws.toLocaleString()} draws</span>
            <span
              className={`analytics-phase-tag ${
                hovered.compiling ? "compile" : hovered.in_world ? "world" : "menu"
              }`}
            >
              {hovered.compiling
                ? "Compiling Pipelines"
                : hovered.in_world
                ? "In-World"
                : "Menu / Loading"}
            </span>
          </div>
        )}
      </div>
    </div>
  );
}

function MemoryChart({ points }: { points: MemTimePoint[] }) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const [showCommit, setShowCommit] = useState(false);

  const hasAnyCommit = useMemo(
    () => points.some((p) => p.commit_mb != null),
    [points]
  );

  const bounds = useMemo(() => {
    if (points.length === 0) {
      return { minT: 0, maxT: 1, maxGb: 16 };
    }
    const minT = points[0].t_secs;
    const maxT = Math.max(minT + 1, points[points.length - 1].t_secs);
    const vals: number[] = [];
    for (const p of points) {
      if (p.vram_used_mb != null) vals.push(p.vram_used_mb / 1024);
      if (p.vram_budget_mb != null) vals.push(p.vram_budget_mb / 1024);
      if (p.ram_mb != null) vals.push(p.ram_mb / 1024);
      if (showCommit && p.commit_mb != null) vals.push(p.commit_mb / 1024);
    }
    const rawMax = Math.max(...vals, 4);
    const maxGb = Math.ceil((rawMax * 1.12) / 2) * 2;
    return { minT, maxT, maxGb };
  }, [points, showCommit]);

  if (points.length === 0) {
    return (
      <div className="analytics-chart-card">
        <div className="analytics-chart-head">
          <div className="analytics-chart-title">
            <HardDrive size={13} />
            <span>VRAM &amp; System RAM over Time</span>
          </div>
        </div>
        <div className="analytics-chart-empty">
          No VRAM or RAM memory telemetry lines were recorded in this log.
        </div>
      </div>
    );
  }

  const xOf = (t: number) =>
    PAD_L + ((t - bounds.minT) / Math.max(0.001, bounds.maxT - bounds.minT)) * PLOT_W;
  const yGb = (mb: number) =>
    PAD_T + PLOT_H - (Math.min(mb / 1024, bounds.maxGb) / Math.max(1, bounds.maxGb)) * PLOT_H;

  const vramCoords = points
    .filter((p): p is MemTimePoint & { vram_used_mb: number } => p.vram_used_mb != null)
    .map((p) => ({ x: xOf(p.t_secs), y: yGb(p.vram_used_mb) }));
  const budgetCoords = points
    .filter((p): p is MemTimePoint & { vram_budget_mb: number } => p.vram_budget_mb != null)
    .map((p) => ({ x: xOf(p.t_secs), y: yGb(p.vram_budget_mb) }));
  const ramCoords = points
    .filter((p): p is MemTimePoint & { ram_mb: number } => p.ram_mb != null)
    .map((p) => ({ x: xOf(p.t_secs), y: yGb(p.ram_mb) }));
  const commitCoords = showCommit
    ? points
        .filter((p): p is MemTimePoint & { commit_mb: number } => p.commit_mb != null)
        .map((p) => ({ x: xOf(p.t_secs), y: yGb(p.commit_mb) }))
    : [];

  const yTicks = [0, 0.25, 0.5, 0.75, 1];
  const xTicks = [0, 0.25, 0.5, 0.75, 1];

  // For hover readout, show the latest observed value at or before hoverIdx for sparse series
  const hoverSnapshot = useMemo(() => {
    if (hoverIdx == null || !points[hoverIdx]) return null;
    let vram: number | null = null;
    let budget: number | null = null;
    let shared: number | null = null;
    let ram: number | null = null;
    let commit: number | null = null;
    for (let i = 0; i <= hoverIdx; i++) {
      const p = points[i];
      if (p.vram_used_mb != null) vram = p.vram_used_mb;
      if (p.vram_budget_mb != null) budget = p.vram_budget_mb;
      if (p.shared_vram_mb != null) shared = p.shared_vram_mb;
      if (p.ram_mb != null) ram = p.ram_mb;
      if (p.commit_mb != null) commit = p.commit_mb;
    }
    return { t_secs: points[hoverIdx].t_secs, vram, budget, shared, ram, commit };
  }, [hoverIdx, points]);

  const handleMouseMove = (e: React.MouseEvent<SVGSVGElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    if (rect.width <= 0) return;
    const svgX = ((e.clientX - rect.left) / rect.width) * SVG_W;
    const clamped = Math.max(PAD_L, Math.min(PAD_L + PLOT_W, svgX));
    const ratio = (clamped - PAD_L) / PLOT_W;
    const targetT = bounds.minT + ratio * (bounds.maxT - bounds.minT);
    setHoverIdx(nearestIndexByT(points, targetT));
  };

  return (
    <div className="analytics-chart-card">
      <div className="analytics-chart-head">
        <div className="analytics-chart-title">
          <HardDrive size={13} style={{ color: "#38bdf8" }} />
          <span>VRAM &amp; System RAM over Time (GB)</span>
        </div>
        <div className="analytics-chart-legend">
          <span className="legend-item">
            <span className="legend-swatch" style={{ background: "#38bdf8" }} />
            Dedicated VRAM
          </span>
          <span className="legend-item">
            <span className="legend-swatch dashed" style={{ borderColor: "#ef4444" }} />
            DXGI Budget
          </span>
          <span className="legend-item">
            <span className="legend-swatch" style={{ background: "#a78bfa" }} />
            System RAM
          </span>
          {hasAnyCommit && (
            <button
              type="button"
              className={`legend-toggle ${showCommit ? "active" : ""}`}
              onClick={() => setShowCommit((v) => !v)}
            >
              <span className="legend-swatch dashed" style={{ borderColor: "#94a3b8" }} />
              Commit
            </button>
          )}
        </div>
      </div>

      <div className="analytics-svg-wrap">
        <svg
          viewBox={`0 0 ${SVG_W} ${SVG_H}`}
          className="analytics-svg"
          onMouseMove={handleMouseMove}
          onMouseLeave={() => setHoverIdx(null)}
          role="img"
          aria-label="Dedicated VRAM, DXGI budget, and system RAM over time"
        >
          {yTicks.map((frac) => {
            const y = PAD_T + PLOT_H * (1 - frac);
            const gbVal = (bounds.maxGb * frac).toFixed(frac === 0 ? 0 : 1);
            return (
              <g key={frac}>
                <line
                  x1={PAD_L}
                  y1={y}
                  x2={PAD_L + PLOT_W}
                  y2={y}
                  className="chart-grid-line"
                />
                <text x={PAD_L - 7} y={y + 3.5} textAnchor="end" className="chart-axis-text">
                  {gbVal}G
                </text>
              </g>
            );
          })}

          {xTicks.map((frac) => {
            const t = bounds.minT + frac * (bounds.maxT - bounds.minT);
            const x = PAD_L + frac * PLOT_W;
            return (
              <text
                key={frac}
                x={x}
                y={SVG_H - 7}
                textAnchor={frac === 0 ? "start" : frac === 1 ? "end" : "middle"}
                className="chart-axis-text"
              >
                {fmtAxisTime(t)}
              </text>
            );
          })}

          {/* DXGI Budget dashed reference line */}
          {budgetCoords.length === 1 ? (
            <line
              x1={PAD_L}
              y1={budgetCoords[0].y}
              x2={PAD_L + PLOT_W}
              y2={budgetCoords[0].y}
              stroke="#ef4444"
              strokeWidth="1.4"
              strokeDasharray="5 4"
              opacity="0.85"
            />
          ) : (
            budgetCoords.length >= 2 && (
              <polyline
                points={buildPolyline(budgetCoords)}
                fill="none"
                stroke="#ef4444"
                strokeWidth="1.5"
                strokeDasharray="5 4"
                opacity="0.85"
              />
            )
          )}

          {/* Optional Commit line */}
          {commitCoords.length >= 2 && (
            <polyline
              points={buildPolyline(commitCoords)}
              fill="none"
              stroke="#94a3b8"
              strokeWidth="1.4"
              strokeDasharray="3 3"
              opacity="0.85"
            />
          )}

          {/* System RAM (Working Set) */}
          {ramCoords.length >= 2 ? (
            <polyline
              points={buildPolyline(ramCoords)}
              fill="none"
              stroke="#a78bfa"
              strokeWidth="2"
              strokeLinejoin="round"
            />
          ) : (
            ramCoords.length === 1 && (
              <circle cx={ramCoords[0].x} cy={ramCoords[0].y} r="3.5" fill="#a78bfa" />
            )
          )}

          {/* Dedicated VRAM */}
          {vramCoords.length >= 2 ? (
            <polyline
              points={buildPolyline(vramCoords)}
              fill="none"
              stroke="#38bdf8"
              strokeWidth="2.1"
              strokeLinejoin="round"
            />
          ) : (
            vramCoords.length === 1 && (
              <circle cx={vramCoords[0].x} cy={vramCoords[0].y} r="4" fill="#38bdf8" />
            )
          )}

          {/* Hover crosshair */}
          {hoverSnapshot && (
            <g>
              <line
                x1={xOf(hoverSnapshot.t_secs)}
                y1={PAD_T}
                x2={xOf(hoverSnapshot.t_secs)}
                y2={PAD_T + PLOT_H}
                className="chart-crosshair"
              />
              {hoverSnapshot.vram != null && (
                <circle
                  cx={xOf(hoverSnapshot.t_secs)}
                  cy={yGb(hoverSnapshot.vram)}
                  r="4"
                  fill="#38bdf8"
                  stroke="var(--bg-elevated)"
                  strokeWidth="1.5"
                />
              )}
              {hoverSnapshot.ram != null && (
                <circle
                  cx={xOf(hoverSnapshot.t_secs)}
                  cy={yGb(hoverSnapshot.ram)}
                  r="3.8"
                  fill="#a78bfa"
                  stroke="var(--bg-elevated)"
                  strokeWidth="1.5"
                />
              )}
            </g>
          )}
        </svg>

        {hoverSnapshot && (
          <div className="analytics-hover-bar mono">
            <span>t = {fmtAxisTime(hoverSnapshot.t_secs)}</span>
            {hoverSnapshot.vram != null && (
              <span style={{ color: "#38bdf8" }}>
                VRAM {fmtGb(hoverSnapshot.vram)}
                {hoverSnapshot.budget != null ? ` / ${fmtGb(hoverSnapshot.budget)} budget` : ""}
              </span>
            )}
            {hoverSnapshot.shared != null && hoverSnapshot.shared > 0 && (
              <span>Shared {fmtGb(hoverSnapshot.shared)}</span>
            )}
            {hoverSnapshot.ram != null && (
              <span style={{ color: "#a78bfa" }}>RAM {fmtGb(hoverSnapshot.ram)}</span>
            )}
            {hoverSnapshot.commit != null && (
              <span style={{ color: "var(--text-muted)" }}>
                Commit {fmtGb(hoverSnapshot.commit)}
              </span>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

function TimingBreakdownChart({
  points,
  bands,
}: {
  points: FpsTimePoint[];
  bands: ShadeBand[];
}) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);

  const hasTiming = useMemo(
    () =>
      points.some(
        (p) => p.prep_ms != null || p.gpu_ms != null || p.copyback_ms != null
      ),
    [points]
  );

  const bounds = useMemo(() => {
    if (points.length === 0) return { minT: 0, maxT: 1, maxMs: 50 };
    const minT = points[0].t_secs;
    const maxT = Math.max(minT + 1, points[points.length - 1].t_secs);
    const vals: number[] = [];
    for (const p of points) {
      if (p.prep_ms != null) vals.push(Math.min(p.prep_ms, 500));
      if (p.gpu_ms != null) vals.push(Math.min(p.gpu_ms, 500));
      if (p.copyback_ms != null) vals.push(Math.min(p.copyback_ms, 500));
    }
    const rawMax = Math.max(...vals, 10);
    const maxMs = Math.ceil((rawMax * 1.15) / 5) * 5;
    return { minT, maxT, maxMs };
  }, [points]);

  if (!hasTiming) {
    return (
      <div className="analytics-chart-card">
        <div className="analytics-chart-head">
          <div className="analytics-chart-title">
            <Cpu size={13} />
            <span>CPU Prep / GPU / Copyback (ms)</span>
          </div>
        </div>
        <div className="analytics-chart-empty">
          No CPU prep / GPU / copyback timing samples were recorded in this log.
        </div>
      </div>
    );
  }

  const xOf = (t: number) =>
    PAD_L + ((t - bounds.minT) / Math.max(0.001, bounds.maxT - bounds.minT)) * PLOT_W;
  const yMs = (ms: number) =>
    PAD_T + PLOT_H - (Math.min(ms, bounds.maxMs) / Math.max(1, bounds.maxMs)) * PLOT_H;

  const prepCoords = points
    .filter((p): p is FpsTimePoint & { prep_ms: number } => p.prep_ms != null)
    .map((p) => ({ x: xOf(p.t_secs), y: yMs(p.prep_ms) }));
  const gpuCoords = points
    .filter((p): p is FpsTimePoint & { gpu_ms: number } => p.gpu_ms != null)
    .map((p) => ({ x: xOf(p.t_secs), y: yMs(p.gpu_ms) }));
  const copyCoords = points
    .filter((p): p is FpsTimePoint & { copyback_ms: number } => p.copyback_ms != null)
    .map((p) => ({ x: xOf(p.t_secs), y: yMs(p.copyback_ms) }));

  const hovered = hoverIdx != null ? points[hoverIdx] : null;
  const yTicks = [0, 0.25, 0.5, 0.75, 1];
  const xTicks = [0, 0.25, 0.5, 0.75, 1];

  const handleMouseMove = (e: React.MouseEvent<SVGSVGElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    if (rect.width <= 0) return;
    const svgX = ((e.clientX - rect.left) / rect.width) * SVG_W;
    const clamped = Math.max(PAD_L, Math.min(PAD_L + PLOT_W, svgX));
    const ratio = (clamped - PAD_L) / PLOT_W;
    const targetT = bounds.minT + ratio * (bounds.maxT - bounds.minT);
    setHoverIdx(nearestIndexByT(points, targetT));
  };

  return (
    <div className="analytics-chart-card">
      <div className="analytics-chart-head">
        <div className="analytics-chart-title">
          <Cpu size={13} style={{ color: "#38bdf8" }} />
          <span>CPU Prep / GPU / Copyback over Time (ms)</span>
        </div>
        <div className="analytics-chart-legend">
          <span className="legend-item">
            <span className="legend-swatch" style={{ background: "#38bdf8" }} />
            CPU Prep
          </span>
          <span className="legend-item">
            <span className="legend-swatch" style={{ background: "#f59e0b" }} />
            GPU
          </span>
          <span className="legend-item">
            <span className="legend-swatch" style={{ background: "#f472b6" }} />
            Copyback
          </span>
        </div>
      </div>

      <div className="analytics-svg-wrap">
        <svg
          viewBox={`0 0 ${SVG_W} ${SVG_H}`}
          className="analytics-svg"
          onMouseMove={handleMouseMove}
          onMouseLeave={() => setHoverIdx(null)}
          role="img"
          aria-label="CPU prep, GPU, and copyback timings in milliseconds over time"
        >
          {yTicks.map((frac) => {
            const y = PAD_T + PLOT_H * (1 - frac);
            const msVal = Math.round(bounds.maxMs * frac);
            return (
              <g key={frac}>
                <line
                  x1={PAD_L}
                  y1={y}
                  x2={PAD_L + PLOT_W}
                  y2={y}
                  className="chart-grid-line"
                />
                <text x={PAD_L - 7} y={y + 3.5} textAnchor="end" className="chart-axis-text">
                  {msVal}ms
                </text>
              </g>
            );
          })}

          {bands.map((b, idx) => {
            const x1 = Math.max(PAD_L, xOf(b.startT));
            const x2 = Math.min(PAD_L + PLOT_W, xOf(b.endT));
            const w = Math.max(2, x2 - x1);
            return (
              <rect
                key={`${b.kind}-${idx}`}
                x={x1}
                y={PAD_T}
                width={w}
                height={PLOT_H}
                className={b.kind === "compiling" ? "chart-band-compile" : "chart-band-menu"}
              />
            );
          })}

          {xTicks.map((frac) => {
            const t = bounds.minT + frac * (bounds.maxT - bounds.minT);
            const x = PAD_L + frac * PLOT_W;
            return (
              <text
                key={frac}
                x={x}
                y={SVG_H - 7}
                textAnchor={frac === 0 ? "start" : frac === 1 ? "end" : "middle"}
                className="chart-axis-text"
              >
                {fmtAxisTime(t)}
              </text>
            );
          })}

          {copyCoords.length >= 2 && (
            <polyline
              points={buildPolyline(copyCoords)}
              fill="none"
              stroke="#f472b6"
              strokeWidth="1.6"
              strokeLinejoin="round"
            />
          )}
          {gpuCoords.length >= 2 && (
            <polyline
              points={buildPolyline(gpuCoords)}
              fill="none"
              stroke="#f59e0b"
              strokeWidth="1.9"
              strokeLinejoin="round"
            />
          )}
          {prepCoords.length >= 2 && (
            <polyline
              points={buildPolyline(prepCoords)}
              fill="none"
              stroke="#38bdf8"
              strokeWidth="1.9"
              strokeLinejoin="round"
            />
          )}

          {hovered && (
            <g>
              <line
                x1={xOf(hovered.t_secs)}
                y1={PAD_T}
                x2={xOf(hovered.t_secs)}
                y2={PAD_T + PLOT_H}
                className="chart-crosshair"
              />
              {hovered.prep_ms != null && (
                <circle
                  cx={xOf(hovered.t_secs)}
                  cy={yMs(hovered.prep_ms)}
                  r="3.8"
                  fill="#38bdf8"
                  stroke="var(--bg-elevated)"
                  strokeWidth="1.5"
                />
              )}
              {hovered.gpu_ms != null && (
                <circle
                  cx={xOf(hovered.t_secs)}
                  cy={yMs(hovered.gpu_ms)}
                  r="3.8"
                  fill="#f59e0b"
                  stroke="var(--bg-elevated)"
                  strokeWidth="1.5"
                />
              )}
              {hovered.copyback_ms != null && (
                <circle
                  cx={xOf(hovered.t_secs)}
                  cy={yMs(hovered.copyback_ms)}
                  r="3.2"
                  fill="#f472b6"
                  stroke="var(--bg-elevated)"
                  strokeWidth="1.5"
                />
              )}
            </g>
          )}
        </svg>

        {hovered && (
          <div className="analytics-hover-bar mono">
            <span>t = {fmtAxisTime(hovered.t_secs)}</span>
            {hovered.prep_ms != null && (
              <span style={{ color: "#38bdf8" }}>Prep {hovered.prep_ms.toFixed(1)} ms</span>
            )}
            {hovered.gpu_ms != null && (
              <span style={{ color: "#f59e0b" }}>GPU {hovered.gpu_ms.toFixed(1)} ms</span>
            )}
            {hovered.copyback_ms != null && (
              <span style={{ color: "#f472b6" }}>Copyback {hovered.copyback_ms.toFixed(1)} ms</span>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

export function RunAnalyticsPanel({
  selectedLogPath,
  victoryLogs,
  timeseries,
  loading,
  error,
  analysis,
  compareLogPath,
  compareSeries,
  loadingCompare,
  onSelectCompareLog,
  onSwitchToRawLog,
}: RunAnalyticsPanelProps) {
  const phaseBands = useMemo(
    () => (timeseries ? buildPhaseBands(timeseries.fps_points) : []),
    [timeseries]
  );

  const otherLogs = useMemo(
    () => victoryLogs.filter((f) => f.path !== selectedLogPath),
    [victoryLogs, selectedLogPath]
  );

  if (loading && !timeseries) {
    return (
      <div className="analytics-shell">
        <div className="analytics-loading">Analyzing play log time series...</div>
      </div>
    );
  }

  if (error) {
    return (
      <div className="analytics-shell">
        <div className="notice-strip err">
          <AlertTriangle size={14} />
          <span>Could not parse run analytics: {error}</span>
          <button type="button" className="btn" onClick={onSwitchToRawLog}>
            Open Raw Log
          </button>
        </div>
      </div>
    );
  }

  if (!timeseries) {
    return (
      <div className="analytics-shell">
        <div className="analytics-loading">
          Select any <span className="mono">minixs-play-*.log</span> or{" "}
          <span className="mono">minivi-play-*.log</span> above to view charts and session KPIs.
        </div>
      </div>
    );
  }

  const { metadata, kpis } = timeseries;
  const cmp = compareSeries?.kpis ?? null;

  const deltaFps = makeDelta(kpis.avg_fps, cmp?.avg_fps ?? null, {
    higherIsBetter: true,
    digits: 1,
    suffix: " fps",
  });
  const deltaVram = makeDelta(kpis.peak_dedicated_vram_mb, cmp?.peak_dedicated_vram_mb ?? null, {
    higherIsBetter: false,
    digits: 1,
    scale: 1 / 1024,
    suffix: " GB VRAM",
  });
  const deltaRam = makeDelta(
    kpis.peak_ram_mb ?? kpis.peak_commit_mb,
    cmp ? cmp.peak_ram_mb ?? cmp.peak_commit_mb : null,
    {
      higherIsBetter: false,
      digits: 1,
      scale: 1 / 1024,
      suffix: " GB RAM",
    }
  );
  const deltaPrep = makeDelta(kpis.median_prep_ms, cmp?.median_prep_ms ?? null, {
    higherIsBetter: false,
    digits: 1,
    suffix: " ms prep",
  });
  const deltaGpu = makeDelta(kpis.median_gpu_ms, cmp?.median_gpu_ms ?? null, {
    higherIsBetter: false,
    digits: 1,
    suffix: " ms GPU",
  });

  const vramOverBudget =
    kpis.peak_dedicated_vram_mb != null &&
    kpis.min_dxgi_budget_mb != null &&
    kpis.min_dxgi_budget_mb > 0 &&
    kpis.peak_dedicated_vram_mb >= kpis.min_dxgi_budget_mb;

  const exitBadge =
    metadata.exit_status === "crash"
      ? { label: "Crash / Fault", tone: "err", icon: <XCircle size={12} /> }
      : metadata.exit_status === "killed"
      ? { label: "Stopped", tone: "warn", icon: <AlertTriangle size={12} /> }
      : metadata.exit_status === "clean"
      ? { label: "Clean Exit", tone: "ok", icon: <CheckCircle2 size={12} /> }
      : { label: "Unknown Exit", tone: "", icon: <Info size={12} /> };

  return (
    <div className="analytics-shell">
      {/* Header: Run Metadata Tags + Compare Against Selector */}
      <div className="analytics-head">
        <div className="analytics-meta-row">
          <span className={`lab-badge ${exitBadge.tone}`}>
            {exitBadge.icon}
            <span>{exitBadge.label}</span>
          </span>
          {metadata.minivi_version && (
            <span className="lab-badge mono">{metadata.minivi_version}</span>
          )}
          {metadata.console && (
            <span className="lab-badge mono">
              {metadata.console === "series-s" ? "Series S" : "Series X"}
            </span>
          )}
          {metadata.resolution && <span className="lab-badge mono">{metadata.resolution}</span>}
          {metadata.upscaler && <span className="lab-badge mono">{metadata.upscaler}</span>}
          {metadata.rt_mode && (
            <span className={`lab-badge mono ${metadata.rt_mode !== "Off" ? "warn" : ""}`}>
              RT: {metadata.rt_mode}
            </span>
          )}
          {metadata.fg_mode && metadata.fg_mode !== "Off" && (
            <span className="lab-badge mono">FG: {metadata.fg_mode}</span>
          )}
          {metadata.stream_budget_mb != null && (
            <span className="lab-badge mono">Budget {metadata.stream_budget_mb} MB</span>
          )}
          {metadata.duration_secs != null && (
            <span className="analytics-meta-note mono">
              Duration {fmtDuration(metadata.duration_secs)}
              {metadata.shader_compile_secs != null && metadata.shader_compile_secs > 0
                ? ` · Compiling ${fmtDuration(metadata.shader_compile_secs)}`
                : ""}
            </span>
          )}
        </div>

        <div className="analytics-compare-box">
          <GitCompare size={13} style={{ color: "var(--text-muted)", flexShrink: 0 }} />
          <select
            aria-label="Compare against another play log"
            className="select mono"
            style={{ maxWidth: 250, height: 28, fontSize: 11.5 }}
            value={compareLogPath}
            onChange={(e) => onSelectCompareLog(e.target.value)}
            disabled={otherLogs.length === 0}
          >
            <option value="">
              {otherLogs.length === 0 ? "No other logs to compare" : "Compare against..."}
            </option>
            {otherLogs.map((f) => (
              <option key={f.path} value={f.path}>
                {f.name} ({Math.max(1, Math.round(f.size_bytes / 1024))} KB)
              </option>
            ))}
          </select>
          {compareLogPath && (
            <button
              type="button"
              className="icon-btn"
              title="Clear comparison"
              aria-label="Clear comparison"
              onClick={() => onSelectCompareLog("")}
            >
              <X size={13} />
            </button>
          )}
        </div>
      </div>

      {/* Side-by-Side Comparison Delta Strip */}
      {compareLogPath && (
        <div className="analytics-compare-strip">
          <span className="analytics-compare-label mono">
            {loadingCompare
              ? "Loading baseline run..."
              : `vs ${
                  compareSeries?.metadata.minivi_version ??
                  compareSeries?.metadata.file_name ??
                  "baseline"
                }:`}
          </span>
          {!loadingCompare && (
            <div className="analytics-delta-row mono">
              {deltaFps && (
                <span className={`analytics-delta-pill ${deltaFps.tone}`}>{deltaFps.text}</span>
              )}
              {deltaVram && (
                <span className={`analytics-delta-pill ${deltaVram.tone}`}>{deltaVram.text}</span>
              )}
              {deltaRam && (
                <span className={`analytics-delta-pill ${deltaRam.tone}`}>{deltaRam.text}</span>
              )}
              {deltaPrep && (
                <span className={`analytics-delta-pill ${deltaPrep.tone}`}>{deltaPrep.text}</span>
              )}
              {deltaGpu && (
                <span className={`analytics-delta-pill ${deltaGpu.tone}`}>{deltaGpu.text}</span>
              )}
              {!deltaFps && !deltaVram && !deltaRam && !deltaPrep && !deltaGpu && (
                <span style={{ color: "var(--text-muted)", fontSize: 11.5 }}>
                  No overlapping in-world metrics between these two logs.
                </span>
              )}
            </div>
          )}
        </div>
      )}

      {/* Summary KPI Strip */}
      <div className="analytics-kpi-grid">
        <div className="analytics-kpi-card">
          <div className="analytics-kpi-top">
            <span className="analytics-kpi-label">In-World FPS</span>
            {deltaFps && (
              <span className={`analytics-delta-pill compact mono ${deltaFps.tone}`}>
                {deltaFps.text}
              </span>
            )}
          </div>
          <div className="analytics-kpi-val mono" style={{ color: "var(--ok)" }}>
            {fmtNum(kpis.avg_fps, 1, " avg")}
          </div>
          <div className="analytics-kpi-sub mono">
            Med {fmtNum(kpis.median_fps, 1)} · P1 {fmtNum(kpis.p1_low_fps ?? kpis.p5_low_fps, 1)} ·
            Max {fmtNum(kpis.max_fps, 1)}
          </div>
        </div>

        <div className="analytics-kpi-card">
          <div className="analytics-kpi-top">
            <span className="analytics-kpi-label">Peak VRAM vs Budget</span>
            {deltaVram && (
              <span className={`analytics-delta-pill compact mono ${deltaVram.tone}`}>
                {deltaVram.text}
              </span>
            )}
          </div>
          <div
            className="analytics-kpi-val mono"
            style={{ color: vramOverBudget ? "var(--warn)" : undefined }}
          >
            {fmtGb(kpis.peak_dedicated_vram_mb)}
            {kpis.min_dxgi_budget_mb != null ? ` / ${fmtGb(kpis.min_dxgi_budget_mb)}` : ""}
          </div>
          <div className="analytics-kpi-sub mono">
            {kpis.peak_shared_vram_mb != null && kpis.peak_shared_vram_mb > 0
              ? `Shared peak ${fmtGb(kpis.peak_shared_vram_mb)}`
              : vramOverBudget
              ? "Hit DXGI budget ceiling"
              : "Within DXGI budget"}
          </div>
        </div>

        <div className="analytics-kpi-card">
          <div className="analytics-kpi-top">
            <span className="analytics-kpi-label">Peak System RAM</span>
            {deltaRam && (
              <span className={`analytics-delta-pill compact mono ${deltaRam.tone}`}>
                {deltaRam.text}
              </span>
            )}
          </div>
          <div className="analytics-kpi-val mono">
            {fmtGb(kpis.peak_ram_mb ?? kpis.peak_commit_mb)}
          </div>
          <div className="analytics-kpi-sub mono">
            {kpis.peak_commit_mb != null
              ? `Commit peak ${fmtGb(kpis.peak_commit_mb)}`
              : "Working set peak"}
          </div>
        </div>

        <div className="analytics-kpi-card">
          <div className="analytics-kpi-top">
            <span className="analytics-kpi-label">CPU Prep / GPU</span>
            {deltaPrep && (
              <span className={`analytics-delta-pill compact mono ${deltaPrep.tone}`}>
                {deltaPrep.text}
              </span>
            )}
          </div>
          <div className="analytics-kpi-val mono">
            {fmtNum(kpis.median_prep_ms, 1, " ms")}
          </div>
          <div className="analytics-kpi-sub mono">
            GPU {fmtNum(kpis.median_gpu_ms, 1, "ms")} · Copy{" "}
            {fmtNum(kpis.median_copyback_ms, 1, "ms")}
          </div>
        </div>

        <div className="analytics-kpi-card">
          <div className="analytics-kpi-top">
            <span className="analytics-kpi-label">Windows &amp; Copies</span>
          </div>
          <div className="analytics-kpi-val mono">
            {kpis.in_world_windows}
            <span style={{ fontSize: 12, color: "var(--text-muted)", fontWeight: 400 }}>
              /{kpis.total_windows} in-world
            </span>
          </div>
          <div className="analytics-kpi-sub mono">
            {kpis.avg_copies_mb_per_frame != null
              ? `Copies ${kpis.avg_copies_mb_per_frame.toFixed(1)} MB/frame`
              : `In-world ${fmtDuration(metadata.in_world_duration_secs)}`}
          </div>
        </div>

        <div className="analytics-kpi-card">
          <div className="analytics-kpi-top">
            <span className="analytics-kpi-label">Stability</span>
          </div>
          <div
            className="analytics-kpi-val mono"
            style={{ color: kpis.error_count > 0 ? "var(--err)" : "var(--text-primary)" }}
          >
            {kpis.error_count} err · {kpis.warning_count} warn
          </div>
          <div className="analytics-kpi-sub mono">
            Dropped draws: {kpis.dropped_draws_total.toLocaleString()}
          </div>
        </div>
      </div>

      {/* Diagnostics Alert Callouts (if any) */}
      {analysis && analysis.diagnostics.length > 0 && (
        <div className="analytics-diag-list">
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

      {/* Interactive Time-Series SVG Charts */}
      <div className="analytics-charts-stack">
        <FpsFrametimeChart points={timeseries.fps_points} bands={phaseBands} />
        <MemoryChart points={timeseries.mem_points} />
        <TimingBreakdownChart points={timeseries.fps_points} bands={phaseBands} />
      </div>
    </div>
  );
}
