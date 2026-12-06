import { useState } from "react";
import { AlertTriangle, Send, ShieldCheck, X } from "lucide-react";

import type { PerfLogPromptCandidate } from "../types/launcher";

export interface PerfLogShareTarget {
  mode: "prompt" | "manual";
  sourceLabel?: string;
  candidate?: PerfLogPromptCandidate;
  logPath?: string | null;
  labRunId?: string | null;
}

interface PerfLogShareModalProps {
  target: PerfLogShareTarget;
  submitting: boolean;
  error?: string | null;
  onShare: (note: string, alwaysShare: boolean) => Promise<void>;
  onDismiss: () => void;
  onDontAskAgain: () => Promise<void>;
}

export function PerfLogShareModal({
  target,
  submitting,
  error,
  onShare,
  onDismiss,
  onDontAskAgain,
}: PerfLogShareModalProps) {
  const [note, setNote] = useState("");
  const c = target.candidate;
  const isPrompt = target.mode === "prompt" && Boolean(c);
  const mins = c ? Math.max(1, Math.round(c.duration_secs / 60)) : 0;
  const isDeviceRemoved = c?.exit_status === "device_removed";
  const isCrash = c?.exit_status === "crash" || isDeviceRemoved;

  const headline = isPrompt
    ? "Help improve MiniXS?"
    : "Share Anonymized Performance Log";

  const description = isPrompt && c
    ? isCrash
      ? `Your last session hit a ${isDeviceRemoved ? "GPU reset" : "crash"}${
          c.duration_secs >= 60 ? ` after ${mins}m` : ` after ${c.duration_secs}s`
        }. Share an anonymized performance log (no usernames or file paths) so we can fix it faster.`
      : `Share an anonymized performance log from your ${mins}m run (no usernames or file paths) to help improve MiniXS FPS, VRAM, and stability.`
    : "Upload a redacted diagnostic log slice (max 190 KB — usernames, drive paths, UNC paths, and custom redactions are stripped automatically) to help improve MiniXS performance and stability.";

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="perf-log-share-title"
      onClick={(e) => {
        if (e.target === e.currentTarget && !submitting) onDismiss();
      }}
    >
      <div className="modal-dialog perf-share-modal">
        <div className="modal-header-row">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <ShieldCheck size={17} strokeWidth={1.75} style={{ color: "var(--accent)" }} />
            <h2 id="perf-log-share-title" className="modal-title" style={{ margin: 0 }}>
              {headline}
            </h2>
          </div>
          <button
            type="button"
            className="icon-btn"
            disabled={submitting}
            onClick={onDismiss}
            title="Not now"
            aria-label="Close"
          >
            <X size={16} strokeWidth={1.75} />
          </button>
        </div>

        <p className="modal-desc">{description}</p>

        {c ? (
          <div className="perf-share-meta mono">
            <span>{c.minivi_version}</span>
            <span>{c.res}</span>
            <span>RT: {c.rt_mode}</span>
            <span>{c.preset}</span>
            {c.avg_fps != null && <span>{c.avg_fps.toFixed(1)} FPS avg</span>}
            {isCrash && c.crash_kind && (
              <span style={{ color: "var(--err)" }}>{c.crash_kind}</span>
            )}
          </div>
        ) : (
          target.sourceLabel && (
            <div className="perf-share-meta mono">
              <span>Source: {target.sourceLabel}</span>
            </div>
          )
        )}

        <div className="perf-share-note-wrap">
          <input
            type="text"
            className="input"
            maxLength={240}
            disabled={submitting}
            placeholder="Notice any missing textures, ghosting, or stutters? (optional)"
            value={note}
            onChange={(e) => setNote(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !submitting) {
                e.preventDefault();
                onShare(note, false);
              }
            }}
          />
          <span className="perf-share-char-count mono">{note.length}/240</span>
        </div>

        {error && (
          <div className="perf-share-error" role="alert">
            <AlertTriangle size={14} strokeWidth={1.75} />
            <span>{error}</span>
          </div>
        )}

        <div className="perf-share-actions">
          <button
            type="button"
            className="btn btn-primary"
            disabled={submitting}
            onClick={() => onShare(note, false)}
          >
            <Send size={13} />
            <span>{submitting ? "Sharing..." : error ? "Retry Share" : "Share Log"}</span>
          </button>

          {isPrompt ? (
            <>
              <button
                type="button"
                className="btn"
                disabled={submitting}
                onClick={() => onShare(note, true)}
                title="Share this log and automatically share future 5m+ or crash logs"
              >
                Always Share (5m+ runs)
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                disabled={submitting}
                onClick={onDismiss}
              >
                Not Now
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                disabled={submitting}
                onClick={onDontAskAgain}
              >
                Don&apos;t Ask Again
              </button>
            </>
          ) : (
            <button
              type="button"
              className="btn btn-ghost"
              disabled={submitting}
              onClick={onDismiss}
            >
              Cancel
            </button>
          )}
        </div>

        <p className="modal-footer-note">
          Auto-strips Windows usernames, drive/UNC paths, and custom redactions before upload.
          {isPrompt
            ? " You can change this anytime in Settings."
            : " Logs over 190 KB are smart-sliced to keep startup, errors/warnings, FPS/VRAM samples, and tail."}
        </p>
      </div>
    </div>
  );
}
