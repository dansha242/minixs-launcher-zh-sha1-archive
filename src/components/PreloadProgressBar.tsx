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
        请<strong className="shader-wait-accent">等待</strong>着色器完成预加载。首次启动或清理
        缓存后可能需要 <strong className="shader-wait-accent">5&ndash;30 分钟</strong>。
        <strong className="shader-wait-accent">仅在</strong>此过程完成后继续游玩。
      </p>
      <span className="shader-wait-working mono">仍在处理&hellip;</span>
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
  if (hrs > 0) return `${hrs} 小时 ${mins} 分`;
  if (mins > 0) return `${mins} 分 ${secs.toString().padStart(2, "0")} 秒`;
  return `${secs} 秒`;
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
          正在为此 MiniXS 更新预热着色器 — 每个构建仅需一次，可确保模型与地形正常加载
        </div>
      )}
      <div className="preload-banner-top">
        <div className="preload-banner-title">
          <span className="dot busy" />
          <span>
            步骤 {progress.stage_index}/{progress.stage_total} · {progress.stage_label}
          </span>
        </div>
        <div className="preload-banner-stats mono">
          {isDeterminate && <strong>{Math.round(pctClamped)}%</strong>}
          <span>已用时间 {formatDuration(liveElapsed)}</span>
          {progress.eta_secs != null && (
            <span>剩余约 {formatDuration(progress.eta_secs)}</span>
          )}
          {progress.is_first_run_warmup && onSkip && (
            <button
              type="button"
              className="btn"
              style={{ height: 24, padding: "0 10px", fontSize: 11.5 }}
              onClick={onSkip}
              title="跳过剩余着色器预热并立即启动（不推荐：着色器编译完成前，模型或过场动画可能卡顿/异常）"
            >
              跳过（不推荐）
            </button>
          )}
          {onStop && (
            <button
              type="button"
              className="btn"
              style={{ height: 24, padding: "0 8px", fontSize: 11.5 }}
              onClick={onStop}
            >
              停止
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
            ? "完成后会自动启动游戏；同一构建后续启动会立即开始。"
            : "可随时安全停止，已完成的着色器会保留在缓存中。"}
        </span>
      </div>
    </div>
  );
}
