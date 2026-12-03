import { ExternalLink, FlaskConical, X } from "lucide-react";

const PORTWATCH_REPORT_URL = "https://portwatch-vi.xyz/lab/#report";

interface LabTesterModalProps {
  versionLabel: string;
  isBusy: boolean;
  onUseLabPreset: (profileId: "portwatch-lab" | "portwatch-lab-rt") => void;
  onOpenPortWatch: (url: string) => void;
  onDismiss: () => void;
}

export function LabTesterModal({
  versionLabel,
  isBusy,
  onUseLabPreset,
  onOpenPortWatch,
  onDismiss,
}: LabTesterModalProps) {
  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="lab-tester-modal-title"
      onClick={(e) => {
        if (e.target === e.currentTarget) onDismiss();
      }}
    >
      <div className="modal-dialog lab-tester-modal">
        <div className="modal-header-row">
          <div style={{ display: "flex", alignItems: "center", gap: 9, flexWrap: "wrap" }}>
            <FlaskConical size={19} strokeWidth={1.85} style={{ color: "var(--ok)" }} />
            <h2 id="lab-tester-modal-title" className="modal-title" style={{ margin: 0 }}>
              We Need PortWatch Lab Testers!
            </h2>
            <span className="lab-notice-tag mono">{versionLabel}</span>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={onDismiss}
            title="Dismiss until next update"
            aria-label="Close"
          >
            <X size={16} strokeWidth={1.75} />
          </button>
        </div>

        <p className="modal-desc">
          A new update is here — every <strong>PortWatch Lab</strong> benchmark run helps track
          real FPS, VRAM, stability, and Ray Tracing progress across different GPUs.
        </p>

        <div className="lab-tester-steps">
          <div className="lab-tester-step">
            <span className="lab-step-num mono">1</span>
            <span>
              Switch to <strong>PortWatch Lab</strong> (or <strong>RT On</strong>) — 1440p &rarr; 4K
              Quality, Frame Gen Off, and automatic PresentMon CSV capture are configured for you.
            </span>
          </div>
          <div className="lab-tester-step">
            <span className="lab-step-num mono">2</span>
            <span>
              Play in-world for <strong>5+ minutes</strong> and press{" "}
              <strong className="mono">F12</strong> for a 4K evidence screenshot.
            </span>
          </div>
          <div className="lab-tester-step">
            <span className="lab-step-num mono">3</span>
            <span>
              Open <strong>Lab Runs</strong> to copy every field 1:1 and upload your PresentMon CSV
              directly to <strong>portwatch-vi.xyz/lab</strong>.
            </span>
          </div>
        </div>

        <div className="lab-tester-actions">
          <button
            type="button"
            className="btn btn-ok"
            disabled={isBusy}
            onClick={() => onUseLabPreset("portwatch-lab")}
          >
            Use Lab Preset
          </button>
          <button
            type="button"
            className="btn"
            disabled={isBusy}
            onClick={() => onUseLabPreset("portwatch-lab-rt")}
          >
            Use Lab (RT On)
          </button>
          <button
            type="button"
            className="btn btn-ghost"
            onClick={() => onOpenPortWatch(PORTWATCH_REPORT_URL)}
          >
            <ExternalLink size={13} />
            <span>PortWatch Lab</span>
          </button>
          <button
            type="button"
            className="btn btn-ghost"
            style={{ marginLeft: "auto" }}
            onClick={onDismiss}
          >
            Later
          </button>
        </div>

        <p className="modal-footer-note">
          This reminder appears once per new update so fresh builds get tested on PortWatch Lab.
        </p>
      </div>
    </div>
  );
}
