import { AlertTriangle, Info } from "lucide-react";

import type { HardwareInfo, LaunchSettings } from "../types/launcher";
import { estimateMemoryBudget } from "../utils/memoryEstimate";

interface MemoryBudgetBarProps {
  settings: LaunchSettings;
  hardware: HardwareInfo;
  isWindows: boolean;
  variant: "settings" | "compact";
  /** Optional 1-click helper shown inside the <10 GB guidance callout in Settings. */
  onApplySeriesS1080?: () => void;
}

function formatGb(val: number): string {
  return val.toFixed(1);
}

function getDesktopHeight(): number | undefined {
  if (typeof window === "undefined" || !window.screen?.height) return undefined;
  const dpr = window.devicePixelRatio || 1;
  return Math.round(window.screen.height * dpr);
}

export function MemoryBudgetBar({
  settings,
  hardware,
  isWindows,
  variant,
  onApplySeriesS1080,
}: MemoryBudgetBarProps) {
  const est = estimateMemoryBudget({
    settings,
    hardware,
    isWindows,
    desktopHeight: getDesktopHeight(),
  });

  const breakdownParts: string[] = [`Base ${formatGb(est.vramBreakdown.baseGb)}`];
  if (est.vramBreakdown.hwRtGb > 0) {
    breakdownParts.push(`HW-RT +${est.vramBreakdown.hwRtGb.toFixed(2)}`);
  }
  if (est.vramBreakdown.frameGenGb > 0) {
    breakdownParts.push(`FG +${formatGb(est.vramBreakdown.frameGenGb)}`);
  }
  if (est.vramBreakdown.nativeUpscalerOffGb > 0) {
    breakdownParts.push(`Native +${est.vramBreakdown.nativeUpscalerOffGb.toFixed(2)}`);
  }
  if (est.vramBreakdown.streamBudgetDeltaGb !== 0) {
    const sign = est.vramBreakdown.streamBudgetDeltaGb > 0 ? "+" : "";
    breakdownParts.push(`Stream ${sign}${est.vramBreakdown.streamBudgetDeltaGb.toFixed(2)}`);
  }

  const estimateDisclaimer =
    "Estimated VRAM usage based on your console profile, resolution, Ray Tracing, and Frame Gen settings — actual usage varies by scene and background apps.";
  const usableCapTitle = isWindows
    ? `${estimateDisclaimer} Usable Windows DXGI VRAM budget: ${formatGb(est.usableVramGb)} GB (~${Math.round(
        est.usableRatio * 100
      )}% of ${formatGb(est.physicalVramGb)} GB after Windows DWM).`
    : `${estimateDisclaimer} Usable Linux/Proton VRAM budget: ${formatGb(est.usableVramGb)} GB (~${Math.round(
        est.usableRatio * 100
      )}% of ${formatGb(est.physicalVramGb)} GB).`;

  if (variant === "compact") {
    return (
      <div className="mem-compact-wrap" aria-label="Estimated VRAM and RAM budget">
        <div className="mem-compact-bar">
          <div
            className="mem-compact-meter"
            title={`${est.vramStatusLabel} · ${breakdownParts.join(" · ")} GB · ${usableCapTitle}`}
          >
            <span
              className="mem-compact-label"
              style={{ display: "inline-flex", alignItems: "center", gap: 4 }}
              title={estimateDisclaimer}
            >
              <span>Est. VRAM</span>
              <Info size={11} strokeWidth={2} style={{ opacity: 0.7 }} aria-hidden="true" />
            </span>
            <div className="mem-track mem-track-compact" role="progressbar" aria-label="Estimated VRAM usage" aria-valuenow={est.vramPercentOfUsable} aria-valuemin={0} aria-valuemax={100}>
              <div
                className={`mem-fill is-${est.vramSeverity}`}
                style={{ width: `${est.vramPercentOfPhysical}%` }}
              />
              <span
                className="mem-cap-tick"
                style={{ left: `${est.usableCapPercentOfPhysical}%` }}
                title={usableCapTitle}
              />
            </div>
            <span className={`mem-compact-val mono is-${est.vramSeverity}`}>
              {formatGb(est.estimatedVramGb)} / {formatGb(est.usableVramGb)} GB
            </span>
            <span className={`mem-compact-pill is-${est.vramSeverity}`}>
              {est.vramSeverity === "warn" ? "Tight — close background apps" : est.vramShortLabel}
            </span>
          </div>

          <span className="mem-compact-sep" aria-hidden="true" />

          <div
            className="mem-compact-meter"
            title={`${est.ramStatusLabel} · Est. Windows commit ~${formatGb(est.estimatedCommitGb)} GB`}
          >
            <span className="mem-compact-label">Est. RAM</span>
            <div className="mem-track mem-track-compact mem-track-ram" role="progressbar" aria-label="Estimated RAM usage" aria-valuenow={Math.round(est.ramPercentOfPhysical)} aria-valuemin={0} aria-valuemax={100}>
              <div
                className={`mem-fill is-${est.ramSeverity}`}
                style={{ width: `${est.ramPercentOfPhysical}%` }}
              />
            </div>
            <span className={`mem-compact-val mono is-${est.ramSeverity}`}>
              {formatGb(est.estimatedRamGb)} / {est.physicalRamGb} GB
            </span>
            <span className="mem-compact-commit mono">
              (~{Math.round(est.estimatedCommitGb)} GB commit)
            </span>
            {est.ramSeverity !== "ok" && (
              <span className={`mem-compact-pill is-${est.ramSeverity}`}>
                {est.ramShortLabel}
              </span>
            )}
          </div>
        </div>

        {est.showSub10GbGuidance && (
          <div className="mem-guidance-inline" role="status">
            <AlertTriangle size={13} strokeWidth={2} className="mem-guidance-icon" />
            <span>
              GPUs under 10 GB VRAM have ~6.5&ndash;6.8 GB usable on Windows. Stick to{" "}
              <strong>Xbox Series S (1080p)</strong> for smooth gameplay &mdash; Series X / 1440p /
              4K works best on 10&ndash;12+ GB cards.
            </span>
          </div>
        )}
      </div>
    );
  }

  return (
    <div className="mem-card" aria-label="Estimated VRAM and RAM budget">
      <div className="mem-card-head">
        <div className="mem-card-title-group">
          <span className="mem-card-title">Estimated Memory Budget</span>
          <span className="mem-card-hw mono">
            {est.gpuName} &middot; {formatGb(est.physicalVramGb)} GB VRAM &middot;{" "}
            {est.physicalRamGb} GB RAM
          </span>
        </div>
        <span className="mem-card-profile mono">
          {est.consoleProfile === "series-x" ? "Series X" : "Series S"} &middot;{" "}
          {est.resolutionBucket.toUpperCase()}
        </span>
      </div>

      <div className="mem-budget-grid">
        {/* VRAM Bar */}
        <div className="mem-meter-block">
          <div className="mem-meter-top">
            <span
              className="mem-meter-label"
              style={{ display: "inline-flex", alignItems: "center", gap: 5 }}
              title={estimateDisclaimer}
            >
              <span>Est. VRAM</span>
              <Info size={12} strokeWidth={2} style={{ opacity: 0.7 }} aria-hidden="true" />
            </span>
            <span className="mem-meter-readout mono">
              <strong className={`is-${est.vramSeverity}`}>
                {formatGb(est.estimatedVramGb)} / {formatGb(est.usableVramGb)} GB
              </strong>{" "}
              <span className="mem-meter-dim">
                usable ({formatGb(est.physicalVramGb)} GB card)
              </span>
            </span>
          </div>

          <div
            className="mem-track"
            role="progressbar"
            aria-label="Estimated VRAM usage"
            aria-valuenow={est.vramPercentOfUsable}
            aria-valuemin={0}
            aria-valuemax={100}
            title={usableCapTitle}
          >
            <div
              className={`mem-fill is-${est.vramSeverity}`}
              style={{ width: `${est.vramPercentOfPhysical}%` }}
            />
            <span
              className="mem-cap-tick"
              style={{ left: `${est.usableCapPercentOfPhysical}%` }}
              title={usableCapTitle}
            />
          </div>

          <div className="mem-meter-foot">
            <span className={`mem-meter-status is-${est.vramSeverity}`}>
              {est.vramStatusLabel}
            </span>
            <span className="mem-meter-breakdown mono" title={usableCapTitle}>
              {breakdownParts.join(" · ")} GB
            </span>
          </div>
        </div>

        {/* RAM & Commit Bar */}
        <div className="mem-meter-block">
          <div className="mem-meter-top">
            <span className="mem-meter-label">Est. RAM</span>
            <span className="mem-meter-readout mono">
              <strong className={`is-${est.ramSeverity}`}>
                {formatGb(est.estimatedRamGb)} / {est.physicalRamGb} GB
              </strong>{" "}
              <span className="mem-meter-dim">
                (~{formatGb(est.estimatedCommitGb)} GB commit)
              </span>
            </span>
          </div>

          <div
            className="mem-track"
            role="progressbar"
            aria-label="Estimated RAM usage"
            aria-valuenow={Math.round(est.ramPercentOfPhysical)}
            aria-valuemin={0}
            aria-valuemax={100}
          >
            <div
              className={`mem-fill is-${est.ramSeverity}`}
              style={{ width: `${est.ramPercentOfPhysical}%` }}
            />
          </div>

          <div className="mem-meter-foot">
            <span className={`mem-meter-status is-${est.ramSeverity}`}>
              {est.ramStatusLabel}
            </span>
          </div>
        </div>
      </div>

      {est.showSub10GbGuidance && (
        <div className="mem-guidance-callout" role="status">
          <AlertTriangle size={14} strokeWidth={2} className="mem-guidance-icon" />
          <span className="mem-guidance-text">
            GPUs under 10 GB VRAM have ~6.5&ndash;6.8 GB usable on Windows. Stick to{" "}
            <strong>Xbox Series S (1080p)</strong> for smooth gameplay &mdash; Series X / 1440p /
            4K works best on 10&ndash;12+ GB cards.
          </span>
          {onApplySeriesS1080 && (
            <button
              type="button"
              className="btn mem-guidance-btn"
              onClick={onApplySeriesS1080}
            >
              Use Series S (1080p)
            </button>
          )}
        </div>
      )}
    </div>
  );
}
