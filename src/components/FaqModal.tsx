import { useState } from "react";
import { ExternalLink, HelpCircle, X } from "lucide-react";

type FaqTab = "basics" | "fixes";

interface FaqModalProps {
  onOpenExternalUrl: (url: string) => void;
  onClose: () => void;
}

const PLAYABILITY_URL = "https://playability.minixs.dev";

export function FaqModal({ onOpenExternalUrl, onClose }: FaqModalProps) {
  const [tab, setTab] = useState<FaqTab>("basics");

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="faq-modal-title"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-dialog whats-new-modal" style={{ maxWidth: 620 }}>
        <div className="modal-header-row">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <HelpCircle size={17} strokeWidth={1.75} style={{ color: "var(--accent)" }} />
            <h2 id="faq-modal-title" className="modal-title" style={{ margin: 0 }}>
              FAQ &amp; Common Fixes
            </h2>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={onClose}
            title="Close"
            aria-label="Close FAQ"
          >
            <X size={16} strokeWidth={1.75} />
          </button>
        </div>

        <div className="whats-new-tabs" role="tablist" aria-label="FAQ sections">
          <button
            type="button"
            role="tab"
            aria-selected={tab === "basics"}
            className={`whats-new-tab ${tab === "basics" ? "active" : ""}`}
            onClick={() => setTab("basics")}
          >
            <span>Performance &amp; Settings</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === "fixes"}
            className={`whats-new-tab ${tab === "fixes" ? "active" : ""}`}
            onClick={() => setTab("fixes")}
          >
            <span>Common Fixes &amp; Mods</span>
          </button>
        </div>

        {tab === "basics" ? (
          <div className="whats-new-body" style={{ maxHeight: "58vh", overflowY: "auto" }}>
            <div className="whats-new-meta-row">
              <span className="whats-new-ver mono">MiniXS v2.1+ Quick Guide</span>
              <button
                type="button"
                className="whats-new-ext-link"
                onClick={() => onOpenExternalUrl(PLAYABILITY_URL)}
              >
                <span>playability.minixs.dev</span>
                <ExternalLink size={12} strokeWidth={1.75} />
              </button>
            </div>

            <ul className="whats-new-list">
              <li>
                <strong>First-launch shaders &amp; cache location:</strong> MiniXS v2.0+ compiles
                and caches GPU pipelines automatically on demand into{" "}
                <span className="mono">%LOCALAPPDATA%\larp\cache</span> (with{" "}
                <span className="mono">warm-manifest-v1.bin</span> under{" "}
                <span className="mono">pipelines\blobs-*</span>). Brief hitches for the first 2–3
                minutes on a new build are normal; subsequent launches start in seconds.
              </li>
              <li>
                <strong>8 GB vs 12+ GB VRAM &amp; Stream Budget:</strong> Always keep{" "}
                <strong>Stream Budget</strong> on <strong>Auto</strong> on MiniXS v2.1+. MiniXS
                uses its built-in DXGI Smart Memory governor to scale texture streaming cleanly —
                hardcoding <span className="mono">2000 MB</span> can cause blurry textures while
                VRAM is still free. 6–8 GB GPUs run cleanest on <strong>Series S</strong> / 1080p
                with RT Off; 12+ GB GPUs handle <strong>Series X</strong> 1440p/Native + HW RT.
              </li>
              <li>
                <strong>RT On vs RT Off &amp; Frame Generation:</strong> Hardware RT (
                <span className="mono">LARP_HW_RT=1</span>) adds ~1–1.5 GB VRAM overhead. NVIDIA
                DLSS / DLSS Frame Generation requires installing the{" "}
                <strong>NVIDIA DLSS &amp; Frame Gen SDK</strong> on the Setup tab (RTX 40/50 for
                DLSS FG; RTX 20/30 automatically fall back to{" "}
                <span className="mono">--fg-type auto</span> / FSR 3). AMD{" "}
                <strong>RX 9000 (RDNA 4)</strong> and RDNA 2/3 GPUs can use{" "}
                <strong>FSR 3.1</strong> upscaling &amp; Frame Generation (avoid combining 720p
                with FSR).
              </li>
            </ul>
          </div>
        ) : (
          <div className="whats-new-body" style={{ maxHeight: "58vh", overflowY: "auto" }}>
            <div className="whats-new-meta-row">
              <span className="whats-new-ver mono">Troubleshooting &amp; Community</span>
              <button
                type="button"
                className="whats-new-ext-link"
                onClick={() => onOpenExternalUrl(PLAYABILITY_URL)}
              >
                <span>Check GPU Playability %</span>
                <ExternalLink size={12} strokeWidth={1.75} />
              </button>
            </div>

            <ul className="whats-new-list">
              <li>
                <strong>Stray <span className="mono">d3d12.dll</span> next to MiniXS.exe:</strong>{" "}
                If launching fails immediately or reports an Agility SDK error, remove any stray{" "}
                <span className="mono">d3d12.dll</span> / <span className="mono">D3D12Core.dll</span>{" "}
                left manually beside <span className="mono">MiniXS.exe</span> and click{" "}
                <strong>Install / Repair D3D12 Agility SDK</strong> on the Setup tab.
              </li>
              <li>
                <strong>&ldquo;cannot write logs&rdquo; error:</strong> Make sure Windows
                Controlled Folder Access / antivirus isn&apos;t blocking{" "}
                <span className="mono">%LOCALAPPDATA%\larp\logs</span> or{" "}
                <span className="mono">%LOCALAPPDATA%\victory\logs</span>, and avoid placing the
                launcher inside protected <span className="mono">Program Files</span> folders.
              </li>
              <li>
                <strong>NVIDIA 0x887A0005 / driver cache issues:</strong> Update to NVIDIA{" "}
                <strong>621.47+</strong> (or latest Game Ready driver), apply the{" "}
                <strong>Shader Heap Fix (Admin)</strong> on Setup, and if crashes persist after a
                driver update, clear <span className="mono">%LOCALAPPDATA%\NVIDIA\DXCache</span>.
              </li>
              <li>
                <strong>Mods (<span className="mono">.dll</span> / <span className="mono">.asi</span>) &amp; Tester Hub:</strong>{" "}
                MiniXS v2.1+ loads native <span className="mono">.dll</span> and{" "}
                <span className="mono">.asi</span> mods from the top-level <strong>Mods</strong>{" "}
                tab (automatically bypassed via <span className="mono">LARP_NO_MODS=1</span> during
                PortWatch Lab runs). Approved testers automatically claim their{" "}
                <span className="mono">mxs_t_...</span> key inside{" "}
                <strong>QA &amp; Feedback</strong>.
              </li>
            </ul>
          </div>
        )}

        <div className="modal-actions-row">
          <button
            type="button"
            className="btn"
            onClick={() => onOpenExternalUrl(PLAYABILITY_URL)}
          >
            <ExternalLink size={13} />
            <span>Open playability.minixs.dev</span>
          </button>
          <button type="button" className="btn btn-primary" onClick={onClose}>
            Got it
          </button>
        </div>
      </div>
    </div>
  );
}
