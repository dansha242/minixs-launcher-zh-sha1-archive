import { useEffect, useState } from "react";

import type { PreloadProgressPayload, ProcessLogLine } from "../types/launcher";

const SHADER_WORK_LOG_RE =
  /\b(?:compil(?:ing|ed)|preload(?:ing|er)?|warm(?:ing|up)|shaders?|pipelines?|pso\b|dxil|warm-manifest|translating\s+shaders)\b/i;

/**
 * Returns true when recent live session log lines indicate shader or pipeline
 * compilation / warmup activity (so Play tab & Task Output can display the
 * high-visibility wait notice).
 */
export function isShaderWorkActiveInLogs(logs: ProcessLogLine[] | undefined): boolean {
  if (!logs || logs.length === 0) return false;
  const start = Math.max(0, logs.length - 80);
  for (let i = logs.length - 1; i >= start; i -= 1) {
    const text = logs[i]?.text;
    if (text && SHADER_WORK_LOG_RE.test(text)) {
      return true;
    }
  }
  return false;
}

export function ShaderCompileWaitNotice({ compact = false }: { compact?: boolean }) {
  return (
    <div
      className={`shader-wait-notice${compact ? " compact" : ""}`}
      role="status"
      aria-live="polite"
    >
      <p className="shader-wait-text">
        <strong className="shader-wait-accent">WAIT</strong> until shaders finish preloading. This
        can take <strong className="shader-wait-accent">5&ndash;30 minutes</strong> on first launch
        (or after clearing cache). Continue playing{" "}
        <strong className="shader-wait-accent">only after</strong> this completes.
      </p>
      <span className="shader-wait-working mono">Still working&hellip;</span>
    </div>
  );
}

interface PreloadProgressBarProps {
  progress: PreloadProgressPayload;
  onStop?: () => void;
  onSkip?: () => void;
}

function formatDuration(totalSecs: number): string {
  const s = Math.max(0, Math.round(totalSecs));
  const hrs = Math.floor(s / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const secs = s % 60;
  if (hrs > 0) return `${hrs}h ${mins}m`;
  if (mins > 0) return `${mins}m ${secs.toString().padStart(2, "0")}s`;
  return `${secs}s`;
}

export function PreloadProgressBar({ progress, onStop, onSkip }: PreloadProgressBarProps) {
  const [mountFallback] = useState(() => Date.now());
  const startedAt =
    progress.started_at_ms && progress.started_at_ms > 0
      ? progress.started_at_ms
      : mountFallback;
  const computeElapsed = () => {
    const wall = Math.max(0, Math.floor((Date.now() - startedAt) / 1000));
    return Math.max(progress.elapsed_secs, wall);
  };
  const [liveElapsed, setLiveElapsed] = useState(computeElapsed);

  useEffect(() => {
    const tick = () => {
      const wall = Math.max(0, Math.floor((Date.now() - startedAt) / 1000));
      setLiveElapsed(Math.max(progress.elapsed_secs, wall));
    };
    tick();
    const id = setInterval(tick, 1000);
    return () => clearInterval(id);
  }, [startedAt, progress.elapsed_secs]);

  const pct = progress.overall_percent ?? progress.stage_percent;
  const isDeterminate = pct != null;
  const pctClamped = isDeterminate ? Math.max(0, Math.min(100, pct)) : 0;

  return (
    <div className="preload-banner">
      {progress.is_first_run_warmup && (
        <div
          style={{
            fontSize: 12.5,
            fontWeight: 600,
            color: "var(--accent)",
          }}
        >
          Warming shaders for this MiniXS update — one-time per build so models &amp; terrain load
          cleanly
        </div>
      )}
      <div className="preload-banner-top">
        <div className="preload-banner-title">
          <span className="dot busy" />
          <span>
            Step {progress.stage_index}/{progress.stage_total} · {progress.stage_label}
          </span>
        </div>
        <div className="preload-banner-stats mono">
          {isDeterminate && <strong>{Math.round(pctClamped)}%</strong>}
          <span>Elapsed {formatDuration(liveElapsed)}</span>
          {progress.eta_secs != null && (
            <span>~{formatDuration(progress.eta_secs)} left</span>
          )}
          {progress.is_first_run_warmup && onSkip && (
            <button
              type="button"
              className="btn"
              style={{ height: 24, padding: "0 10px", fontSize: 11.5 }}
              onClick={onSkip}
              title="Skip remaining shader warmup and launch immediately (not recommended — models or cutscenes may stutter/glitch until shaders compile)"
            >
              Skip (not recommended)
            </button>
          )}
          {onStop && (
            <button
              type="button"
              className="btn"
              style={{ height: 24, padding: "0 8px", fontSize: 11.5 }}
              onClick={onStop}
            >
              Stop
            </button>
          )}
        </div>
      </div>

      <div className="preload-track" role="progressbar" aria-valuenow={isDeterminate ? Math.round(pctClamped) : undefined} aria-valuemin={0} aria-valuemax={100}>
        <div
          className={`preload-fill${isDeterminate ? "" : " indeterminate"}`}
          style={isDeterminate ? { width: `${pctClamped}%` } : undefined}
        />
      </div>

      <ShaderCompileWaitNotice />

      <div className="preload-banner-sub">
        <span className="mono">{progress.detail}</span>
        <span>
          {progress.is_first_run_warmup
            ? "Game launches automatically when finished — repeat launches on this build start instantly."
            : "Safe to stop anytime — completed shaders stay cached."}
        </span>
      </div>
    </div>
  );
}
