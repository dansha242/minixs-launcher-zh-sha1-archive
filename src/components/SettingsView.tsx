import { useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  Plus,
  RotateCcw,
  Sparkles,
  Trash2,
} from "lucide-react";

import type {
  EnvOverride,
  HardwareInfo,
  HardwareRecommendation,
  LaunchSettings,
} from "../types/launcher";

interface SettingsViewProps {
  hardware: HardwareInfo;
  recommendation: HardwareRecommendation;
  settings: LaunchSettings;
  onUpdateSettings: (next: LaunchSettings) => void;
  onResetRecommended: () => void;
}

const QUICK_OVERRIDES: { key: string; value: string; desc: string }[] = [
  { key: "VICTORY_SKIP_BINK", value: "1", desc: "Skip intro videos" },
  { key: "VICTORY_MNK", value: "1", desc: "Enable mouse & keyboard input" },
  { key: "VICTORY_D3D12_DRED", value: "light", desc: "Light GPU crash breadcrumb" },
  { key: "VICTORY_WARMUP_RESTART", value: "0", desc: "Disable first-run auto-restart" },
];

export function SettingsView({
  hardware,
  recommendation,
  settings,
  onUpdateSettings,
  onResetRecommended,
}: SettingsViewProps) {
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [newKey, setNewKey] = useState("VICTORY_");
  const [newVal, setNewVal] = useState("1");

  const patch = (partial: Partial<LaunchSettings>) => {
    onUpdateSettings({ ...settings, ...partial });
  };

  const addOverride = (key: string, value: string) => {
    const cleanKey = key.trim().toUpperCase();
    if (!cleanKey.startsWith("VICTORY_") || cleanKey === "VICTORY_") return;
    const existing = settings.extra_vars.filter((v) => v.key !== cleanKey);
    const next: EnvOverride[] = [
      ...existing,
      { key: cleanKey, value: value.trim(), enabled: true },
    ];
    patch({ extra_vars: next });
    setNewKey("VICTORY_");
    setNewVal("1");
  };

  const toggleOverride = (index: number) => {
    const next = settings.extra_vars.map((v, i) =>
      i === index ? { ...v, enabled: !v.enabled } : v
    );
    patch({ extra_vars: next });
  };

  const removeOverride = (index: number) => {
    patch({ extra_vars: settings.extra_vars.filter((_, i) => i !== index) });
  };

  // Build human-readable CLI preview
  const cliPreview = (() => {
    const parts = ["victory play <TITLE_EXE>"];
    if (settings.console_profile === "series-s") {
      parts.push("--series-s");
    } else {
      parts.push("--res", settings.resolution);
    }
    parts.push("--dlss", settings.upscaler === "dlss" ? settings.dlss_mode : "off");
    if (settings.frame_gen !== "off") {
      parts.push("--framegen", settings.frame_gen === "auto" ? "2" : settings.frame_gen.replace("x", ""));
    } else if (settings.frame_gen_ready) {
      parts.push("--framegen-ready");
    }
    parts.push("--fg-type", settings.frame_gen_type);
    parts.push("--fps", String(settings.fps_limit));
    if (settings.preload_before_launch) parts.push("--preload");
    if (settings.ray_tracing) parts.push("--set VICTORY_BVH_BUILDER=1 --set VICTORY_RAYS=1");
    if (settings.fullscreen) parts.push("--set VICTORY_FULLSCREEN=1");
    if (settings.stats_overlay) parts.push("--set VICTORY_OVERLAY=1");
    for (const v of settings.extra_vars) {
      if (v.enabled && v.key.trim()) {
        parts.push(`--set ${v.key.trim()}=${v.value.trim()}`);
      }
    }
    return parts.join(" ");
  })();

  return (
    <>
      <div className="page-header">
        <div>
          <h1 className="page-title">Settings</h1>
          <p className="page-subtitle">
            Auto-tuned for your GPU and VRAM tier — no terminal flags required. Changes save automatically.
          </p>
        </div>
        <button type="button" className="btn" onClick={onResetRecommended}>
          <RotateCcw size={14} />
          <span>Reset to Auto-Detected</span>
        </button>
      </div>

      {/* Smart Auto-Settings Recommendation Banner */}
      <div className="banner accent">
        <div style={{ display: "flex", gap: 10 }}>
          <Sparkles size={17} style={{ flexShrink: 0, marginTop: 2, color: "var(--accent)" }} />
          <div>
            <strong>{recommendation.headline}</strong>
            <ul
              style={{
                margin: "6px 0 0",
                paddingLeft: 18,
                fontSize: 12.5,
                color: "var(--text-secondary)",
                display: "flex",
                flexDirection: "column",
                gap: 3,
              }}
            >
              {recommendation.notes.map((note, idx) => (
                <li key={idx}>{note}</li>
              ))}
            </ul>
          </div>
        </div>
      </div>

      {/* Core Graphics & Profile */}
      <section className="card">
        <div className="card-header">
          <h2 className="card-title">Console Profile & Resolution</h2>
        </div>

        <div className="setting-list">
          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">Console Profile</span>
              <span className="setting-help">
                Series X renders sharper assets and higher internal resolution (best on 10 GB+ VRAM).
                Series S uses less VRAM and runs faster on 8 GB cards.
              </span>
            </div>
            <div className="segmented">
              <button
                type="button"
                className={`segmented-btn ${settings.console_profile === "series-s" ? "active" : ""}`}
                onClick={() => patch({ console_profile: "series-s" })}
              >
                Series S
              </button>
              <button
                type="button"
                className={`segmented-btn ${settings.console_profile === "series-x" ? "active" : ""}`}
                onClick={() => patch({ console_profile: "series-x" })}
              >
                Series X
              </button>
            </div>
          </div>

          {settings.console_profile === "series-x" ? (
            <div className="setting-row">
              <div className="setting-info">
                <span className="setting-label">Output Resolution Preset</span>
                <span className="setting-help">
                  1440p Native is the recommended sweet spot. 1080p -&gt; 1440p eases GPU load; 4K uses the
                  stock 3840x2160 output.
                </span>
              </div>
              <select
                className="select"
                value={settings.resolution}
                onChange={(e) => patch({ resolution: e.target.value })}
              >
                <option value="1080to1440">1080p upscaled to 1440p</option>
                <option value="1440">1440p Native (2560x1440)</option>
                <option value="4k">4K Native (3840x2160)</option>
              </select>
            </div>
          ) : (
            <div className="setting-row">
              <div className="setting-info">
                <span className="setting-label">Series S Scene Resolution</span>
                <span className="setting-help">
                  Internal rendering height for Series S (paired with DLSS mode when DLSS is enabled;
                  without DLSS the title stays at 720p).
                </span>
              </div>
              <select
                className="select"
                value={settings.series_s_res}
                onChange={(e) => patch({ series_s_res: e.target.value })}
              >
                <option value="1080">1080p (DLAA)</option>
                <option value="720">720p (Quality / Default)</option>
                <option value="626">626p (Balanced)</option>
                <option value="540">540p (Performance)</option>
              </select>
            </div>
          )}
        </div>
      </section>

      {/* Upscaling & Frame Generation */}
      <section className="card">
        <div className="card-header">
          <h2 className="card-title">Upscaling & Frame Generation</h2>
        </div>

        <div className="setting-list">
          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">Upscaler</span>
              <span className="setting-help">
                {hardware.gpu.supports_dlss
                  ? "NVIDIA DLSS provides the cleanest image quality on RTX cards (requires DLSS SDK in Setup)."
                  : "DLSS requires an NVIDIA RTX card. FSR / Built-in uses the title's cross-vendor upscaling."}
              </span>
            </div>
            <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
              <div className="segmented">
                <button
                  type="button"
                  className={`segmented-btn ${settings.upscaler === "dlss" ? "active" : ""}`}
                  onClick={() =>
                    patch({
                      upscaler: "dlss",
                      dlss_mode: settings.dlss_mode === "off" ? "quality" : settings.dlss_mode,
                    })
                  }
                >
                  DLSS
                </button>
                <button
                  type="button"
                  className={`segmented-btn ${settings.upscaler === "fsr" ? "active" : ""}`}
                  onClick={() => patch({ upscaler: "fsr" })}
                >
                  FSR
                </button>
                <button
                  type="button"
                  className={`segmented-btn ${settings.upscaler === "off" ? "active" : ""}`}
                  onClick={() => patch({ upscaler: "off" })}
                >
                  Off
                </button>
              </div>

              {settings.upscaler === "dlss" && (
                <select
                  className="select"
                  value={settings.dlss_mode === "off" ? "quality" : settings.dlss_mode}
                  onChange={(e) => patch({ dlss_mode: e.target.value })}
                >
                  <option value="dlaa">DLAA (Native)</option>
                  <option value="quality">Quality</option>
                  <option value="balanced">Balanced</option>
                  <option value="performance">Performance</option>
                </select>
              )}
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">Frame Generation</span>
              <span className="setting-help">
                Inserts AI/interpolated frames for smoother motion. Uses ~1.5-2 GB extra VRAM.
                Auto selects 2x using DLSS FG on RTX 40/50 or AMD FSR 3 on other cards.
              </span>
            </div>
            <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
              <select
                className="select"
                value={settings.frame_gen}
                onChange={(e) => patch({ frame_gen: e.target.value })}
              >
                <option value="off">Off</option>
                <option value="auto">Auto (2x)</option>
                <option value="2x">2x</option>
                <option value="3x">3x (RTX 50)</option>
                <option value="4x">4x (RTX 50)</option>
              </select>

              <select
                className="select"
                value={settings.frame_gen_type}
                onChange={(e) => patch({ frame_gen_type: e.target.value })}
                title="Frame Generation backend"
              >
                <option value="auto">Backend: Auto</option>
                <option value="dlss">Backend: DLSS</option>
                <option value="fsr">Backend: FSR 3</option>
              </select>
            </div>
          </div>

          {settings.frame_gen === "off" && (
            <div className="setting-row">
              <div className="setting-info">
                <span className="setting-label">Keep Frame Gen Ready for F1 Menu</span>
                <span className="setting-help">
                  Initializes the Frame Generation swap chain at startup so you can toggle it in-game via F1
                  (off by default to keep non-FG frame rate uncapped).
                </span>
              </div>
              <label className="toggle-wrap">
                <input
                  type="checkbox"
                  className="toggle-input"
                  checked={settings.frame_gen_ready}
                  onChange={(e) => patch({ frame_gen_ready: e.target.checked })}
                />
                <span className="toggle-track">
                  <span className="toggle-thumb" />
                </span>
              </label>
            </div>
          )}
        </div>
      </section>

      {/* Display, Visuals & Overlay */}
      <section className="card">
        <div className="card-header">
          <h2 className="card-title">Display, Visuals & Overlay</h2>
        </div>

        <div className="setting-list">
          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">Ray Tracing</span>
              <span className="setting-help">
                Enables hardware BVH ray-traced lighting. Heavier on both GPU and VRAM (recommended for 12 GB+ cards).
              </span>
            </div>
            <label className="toggle-wrap">
              <input
                type="checkbox"
                className="toggle-input"
                checked={settings.ray_tracing}
                onChange={(e) => patch({ ray_tracing: e.target.checked })}
              />
              <span className="toggle-track">
                <span className="toggle-thumb" />
              </span>
            </label>
          </div>

          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">Fullscreen</span>
              <span className="setting-help">
                Start the title in fullscreen mode instead of a desktop window.
              </span>
            </div>
            <label className="toggle-wrap">
              <input
                type="checkbox"
                className="toggle-input"
                checked={settings.fullscreen}
                onChange={(e) => patch({ fullscreen: e.target.checked })}
              />
              <span className="toggle-track">
                <span className="toggle-thumb" />
              </span>
            </label>
          </div>

          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">F3 Stats Overlay on Startup</span>
              <span className="setting-help">
                Shows live FPS, frame time, and VRAM usage immediately when the title opens (you can always press F3 in-game).
              </span>
            </div>
            <label className="toggle-wrap">
              <input
                type="checkbox"
                className="toggle-input"
                checked={settings.stats_overlay}
                onChange={(e) => patch({ stats_overlay: e.target.checked })}
              />
              <span className="toggle-track">
                <span className="toggle-thumb" />
              </span>
            </label>
          </div>

          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">Frame Rate Cap</span>
              <span className="setting-help">
                Cap maximum FPS to reduce heat and fan noise, or leave uncapped for benchmarking.
              </span>
            </div>
            <select
              className="select mono"
              value={settings.fps_limit}
              onChange={(e) => patch({ fps_limit: Number(e.target.value) })}
            >
              <option value={1000}>Uncapped</option>
              <option value={30}>30 FPS</option>
              <option value={60}>60 FPS</option>
              <option value={90}>90 FPS</option>
              <option value={120}>120 FPS</option>
              <option value={144}>144 FPS</option>
            </select>
          </div>

          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">Preload Shaders Before Every Launch</span>
              <span className="setting-help">
                Runs <span className="mono">victory preload</span> right before starting. Useful after updating builds or GPU drivers.
              </span>
            </div>
            <label className="toggle-wrap">
              <input
                type="checkbox"
                className="toggle-input"
                checked={settings.preload_before_launch}
                onChange={(e) => patch({ preload_before_launch: e.target.checked })}
              />
              <span className="toggle-track">
                <span className="toggle-thumb" />
              </span>
            </label>
          </div>
        </div>
      </section>

      {/* Collapsible Advanced VICTORY_* Overrides */}
      <section className="card">
        <button
          type="button"
          onClick={() => setAdvancedOpen((v) => !v)}
          style={{
            width: "100%",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            background: "transparent",
            border: "none",
            padding: 0,
            color: "var(--text-primary)",
            cursor: "pointer",
          }}
        >
          <span className="card-title">
            {advancedOpen ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
            <span>Advanced: Custom VICTORY_* Overrides</span>
          </span>
          <span className="mono" style={{ fontSize: 12, color: "var(--text-muted)" }}>
            {settings.extra_vars.filter((v) => v.enabled).length} active
          </span>
        </button>

        {advancedOpen && (
          <div style={{ marginTop: 14, display: "flex", flexDirection: "column", gap: 12 }}>
            <div className="pill-row">
              {QUICK_OVERRIDES.map((q) => (
                <button
                  key={q.key}
                  type="button"
                  className="btn btn-subtle btn-sm"
                  onClick={() => addOverride(q.key, q.value)}
                  title={`${q.key}=${q.value}`}
                >
                  <Plus size={12} />
                  <span>{q.desc}</span>
                </button>
              ))}
            </div>

            <div style={{ display: "flex", gap: 8 }}>
              <input
                type="text"
                className="input mono"
                style={{ flex: 2 }}
                value={newKey}
                onChange={(e) => setNewKey(e.target.value)}
                placeholder="VICTORY_SWITCH_NAME"
              />
              <input
                type="text"
                className="input mono"
                style={{ flex: 1 }}
                value={newVal}
                onChange={(e) => setNewVal(e.target.value)}
                placeholder="1"
              />
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => addOverride(newKey, newVal)}
              >
                <Plus size={14} />
                <span>Add</span>
              </button>
            </div>

            {settings.extra_vars.length > 0 && (
              <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                {settings.extra_vars.map((ov, i) => (
                  <div
                    key={`${ov.key}-${i}`}
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      padding: "7px 10px",
                      borderRadius: 6,
                      background: "var(--bg-surface-2)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    <label style={{ display: "flex", alignItems: "center", gap: 9, cursor: "pointer" }}>
                      <input
                        type="checkbox"
                        checked={ov.enabled}
                        onChange={() => toggleOverride(i)}
                      />
                      <span className="mono" style={{ fontSize: 12.5 }}>
                        {ov.key}={ov.value}
                      </span>
                    </label>
                    <button
                      type="button"
                      className="btn btn-subtle btn-sm"
                      onClick={() => removeOverride(i)}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                ))}
              </div>
            )}

            <div>
              <div style={{ fontSize: 11.5, color: "var(--text-muted)", marginBottom: 4, fontWeight: 600 }}>
                GENERATED LAUNCH COMMAND PREVIEW
              </div>
              <div
                className="mono"
                style={{
                  fontSize: 11.5,
                  padding: "9px 11px",
                  borderRadius: 6,
                  background: "var(--bg-input)",
                  border: "1px solid var(--border-subtle)",
                  color: "var(--text-secondary)",
                  wordBreak: "break-all",
                  userSelect: "text",
                }}
              >
                {cliPreview}
              </div>
            </div>
          </div>
        )}
      </section>
    </>
  );
}
