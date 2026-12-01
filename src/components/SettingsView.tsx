import { useState } from "react";
import {
  Bug,
  ChevronDown,
  ChevronRight,
  Copy,
  Layers,
  Plus,
  RotateCcw,
  Sparkles,
  Trash2,
} from "lucide-react";

import type {
  EnvOverride,
  HardwareInfo,
  HardwareRecommendation,
  LaunchProfile,
  LaunchSettings,
} from "../types/launcher";

interface SettingsViewProps {
  hardware: HardwareInfo;
  recommendation: HardwareRecommendation;
  settings: LaunchSettings;
  profiles: LaunchProfile[];
  activeProfileId: string;
  onUpdateSettings: (next: LaunchSettings) => void;
  onSelectProfile: (profileId: string) => void;
  onCreateProfile: (name: string, description: string) => void;
  onDeleteProfile: (profileId: string) => void;
  onResetRecommended: () => void;
  onCopyCommand: (cmd: string) => void;
}

const QUICK_OVERRIDES: { key: string; value: string; desc: string }[] = [
  { key: "VICTORY_WARMUP_RESTART", value: "0", desc: "Disable first-run auto-restart" },
  { key: "VICTORY_PIPELINE_BOOK", value: "1", desc: "Record pipelines for preload" },
  { key: "VICTORY_SLOT_EVICT", value: "1", desc: "Dynamic VRAM slot eviction" },
  { key: "VICTORY_NO_WATCHDOG", value: "1", desc: "Disable timeout watchdog" },
];

export function SettingsView({
  hardware,
  recommendation,
  settings,
  profiles,
  activeProfileId,
  onUpdateSettings,
  onSelectProfile,
  onCreateProfile,
  onDeleteProfile,
  onResetRecommended,
  onCopyCommand,
}: SettingsViewProps) {
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [newKey, setNewKey] = useState("VICTORY_");
  const [newVal, setNewVal] = useState("1");
  const [creatingProfile, setCreatingProfile] = useState(false);
  const [newProfileName, setNewProfileName] = useState("");
  const [newProfileDesc, setNewProfileDesc] = useState("");

  const patch = (partial: Partial<LaunchSettings>) => {
    onUpdateSettings({ ...settings, ...partial });
  };

  const prefix = settings.env_prefix === "MINIVI_" ? "MINIVI_" : "VICTORY_";

  const addOverride = (key: string, value: string) => {
    const cleanKey = key.trim().toUpperCase();
    if (
      (!cleanKey.startsWith("VICTORY_") && !cleanKey.startsWith("MINIVI_")) ||
      cleanKey === "VICTORY_" ||
      cleanKey === "MINIVI_"
    ) {
      return;
    }
    const existing = settings.extra_vars.filter((v) => v.key !== cleanKey);
    const next: EnvOverride[] = [
      ...existing,
      { key: cleanKey, value: value.trim(), enabled: true },
    ];
    patch({ extra_vars: next });
    setNewKey(prefix);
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

  const cliPreview = (() => {
    const parts = ["minivi play <TITLE_EXE>"];
    if (settings.console_profile === "series-s") {
      parts.push("--series-s");
    } else {
      parts.push("--res", settings.resolution);
    }
    parts.push("--dlss", settings.upscaler === "dlss" ? settings.dlss_mode : "off");
    if (settings.frame_gen !== "off") {
      parts.push(
        "--framegen",
        settings.frame_gen === "auto" ? "2" : settings.frame_gen.replace("x", "")
      );
    } else if (settings.frame_gen_ready) {
      parts.push("--framegen-ready");
    }
    parts.push("--fg-type", settings.frame_gen_type);
    parts.push("--fps", String(settings.fps_limit));
    if (settings.preload_before_launch) parts.push("--preload");
    if (settings.ray_tracing) parts.push(`--set ${prefix}BVH_BUILDER=1 --set ${prefix}RAYS=1`);
    if (settings.fullscreen) parts.push(`--set ${prefix}FULLSCREEN=1`);
    if (settings.stats_overlay) parts.push(`--set ${prefix}OVERLAY=1`);
    if (settings.dred_mode !== "off") parts.push(`--set ${prefix}D3D12_DRED=${settings.dred_mode}`);
    if (settings.log_level !== "info") parts.push(`--set ${prefix}LOG=${settings.log_level}`);
    if (settings.gpu_adapter) parts.push(`--set ${prefix}ADAPTER="${settings.gpu_adapter}"`);
    if (settings.skip_intro) parts.push(`--set ${prefix}SKIP_BINK=1`);
    if (settings.mouse_keyboard) parts.push(`--set ${prefix}MNK=1`);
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
          <h1 className="page-title">Settings & Profiles</h1>
          <p className="page-subtitle">
            Auto-tuned for your GPU and VRAM tier, with saved tester profiles and debug switches.
          </p>
        </div>
        <button type="button" className="btn" onClick={onResetRecommended}>
          <RotateCcw size={14} />
          <span>Reset to Auto-Detected</span>
        </button>
      </div>

      {/* Saved Tester Profiles */}
      <section className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">
              <Layers size={15} />
              <span>Saved Launch Profiles</span>
            </h2>
            <p className="card-desc">
              Save separate setups for daily play, RT benchmarking, or low-VRAM debug comparisons.
            </p>
          </div>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => setCreatingProfile((v) => !v)}
          >
            <Plus size={13} />
            <span>Save Current as Profile</span>
          </button>
        </div>

        <div className="profile-grid">
          {profiles.map((p) => {
            const active = p.id === activeProfileId;
            return (
              <div
                key={p.id}
                className={`profile-chip ${active ? "active" : ""}`}
                onClick={() => onSelectProfile(p.id)}
                role="button"
                tabIndex={0}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") onSelectProfile(p.id);
                }}
              >
                <div>
                  <div style={{ fontSize: 13, fontWeight: 600 }}>{p.name}</div>
                  {p.description && (
                    <div style={{ fontSize: 11.5, color: "var(--text-secondary)" }}>
                      {p.description}
                    </div>
                  )}
                </div>
                {p.id !== "default" && (
                  <button
                    type="button"
                    className="btn btn-subtle btn-sm"
                    style={{ padding: "0 6px", height: 24 }}
                    onClick={(e) => {
                      e.stopPropagation();
                      onDeleteProfile(p.id);
                    }}
                    title="Delete profile"
                  >
                    <Trash2 size={12} />
                  </button>
                )}
              </div>
            );
          })}
        </div>

        {creatingProfile && (
          <div style={{ display: "flex", gap: 8, marginTop: 12, flexWrap: "wrap" }}>
            <input
              type="text"
              className="input"
              style={{ flex: 1, minWidth: 180 }}
              placeholder="Profile name (e.g. RT + DRED Debug)"
              value={newProfileName}
              onChange={(e) => setNewProfileName(e.target.value)}
            />
            <input
              type="text"
              className="input"
              style={{ flex: 1.4, minWidth: 200 }}
              placeholder="Short description (optional)"
              value={newProfileDesc}
              onChange={(e) => setNewProfileDesc(e.target.value)}
            />
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => {
                if (!newProfileName.trim()) return;
                onCreateProfile(newProfileName.trim(), newProfileDesc.trim());
                setNewProfileName("");
                setNewProfileDesc("");
                setCreatingProfile(false);
              }}
            >
              Save Profile
            </button>
          </div>
        )}
      </section>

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
                  1440p Native is the recommended sweet spot. 1080p -&gt; 1440p eases GPU load; 4K uses
                  the stock 3840x2160 output.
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
                  : "DLSS requires an NVIDIA RTX card. FSR / Built-in uses cross-vendor upscaling."}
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
                Inserts AI/interpolated frames for smoother motion (~1.5-2 GB extra VRAM). Auto selects
                2x via DLSS FG on RTX 40/50 or AMD FSR 3 on other cards.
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
                  Initializes the Frame Generation swap chain at startup so you can toggle it in-game via
                  F1 (off by default so non-FG frame rate stays uncapped).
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

      {/* Display, Visuals & Input */}
      <section className="card">
        <div className="card-header">
          <h2 className="card-title">Display, Visuals & Input</h2>
        </div>

        <div className="setting-list">
          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">Ray Tracing</span>
              <span className="setting-help">
                Enables hardware BVH ray-traced lighting. Heavier on GPU & VRAM (recommended for 12 GB+ cards).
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
                Start in fullscreen mode instead of a desktop window.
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
                Shows live FPS, frame time, and VRAM usage immediately on launch (press F3 anytime in-game).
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
              <span className="setting-label">Mouse & Keyboard Input</span>
              <span className="setting-help">
                Enables built-in mouse & keyboard bindings (<span className="mono">bindings.ini</span>).
              </span>
            </div>
            <label className="toggle-wrap">
              <input
                type="checkbox"
                className="toggle-input"
                checked={settings.mouse_keyboard}
                onChange={(e) => patch({ mouse_keyboard: e.target.checked })}
              />
              <span className="toggle-track">
                <span className="toggle-thumb" />
              </span>
            </label>
          </div>

          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">Skip Intro Videos</span>
              <span className="setting-help">
                Skips startup video playback for faster testing loops.
              </span>
            </div>
            <label className="toggle-wrap">
              <input
                type="checkbox"
                className="toggle-input"
                checked={settings.skip_intro}
                onChange={(e) => patch({ skip_intro: e.target.checked })}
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
                Cap maximum FPS for quieter fans, or leave uncapped for benchmarking.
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
        </div>
      </section>

      {/* Tester Diagnostics & Debug Controls */}
      <section className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">
              <Bug size={15} />
              <span>Tester Debug & Diagnostics</span>
            </h2>
            <p className="card-desc">
              First-class controls for GPU crash breadcrumbs, log verbosity, and multi-GPU selection.
            </p>
          </div>
        </div>

        <div className="setting-list">
          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">D3D12 DRED Crash Breadcrumbs</span>
              <span className="setting-help">
                Records GPU breadcrumbs if a device-removed crash occurs. Light adds near-zero overhead; Full is for deep crash hunting.
              </span>
            </div>
            <div className="segmented">
              {(["off", "light", "full"] as const).map((mode) => (
                <button
                  key={mode}
                  type="button"
                  className={`segmented-btn ${settings.dred_mode === mode ? "active" : ""}`}
                  onClick={() => patch({ dred_mode: mode })}
                >
                  {mode[0].toUpperCase() + mode.slice(1)}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">Log Verbosity</span>
              <span className="setting-help">
                Info is recommended for normal play. Debug and Trace write extra diagnostic lines for bug reports.
              </span>
            </div>
            <div className="segmented">
              {(["info", "debug", "trace"] as const).map((lvl) => (
                <button
                  key={lvl}
                  type="button"
                  className={`segmented-btn ${settings.log_level === lvl ? "active" : ""}`}
                  onClick={() => patch({ log_level: lvl })}
                >
                  {lvl[0].toUpperCase() + lvl.slice(1)}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">Preferred GPU Adapter</span>
              <span className="setting-help">
                Pin a specific Direct3D 12 GPU on laptops or multi-GPU test rigs.
              </span>
            </div>
            <select
              className="select"
              style={{ maxWidth: 280 }}
              value={settings.gpu_adapter ?? ""}
              onChange={(e) => patch({ gpu_adapter: e.target.value || null })}
            >
              <option value="">Auto-detect discrete GPU</option>
              {hardware.all_gpus.map((g, i) => (
                <option key={`${g.name}-${i}`} value={g.name}>
                  {g.name} ({g.vram_gb_label})
                </option>
              ))}
            </select>
          </div>

          <div className="setting-row">
            <div className="setting-info">
              <span className="setting-label">Preload Shaders Before Every Launch</span>
              <span className="setting-help">
                Runs shader translation and pipeline warming automatically right before starting.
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

      {/* Collapsible Advanced Custom Overrides */}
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
            <span>Advanced: Custom VICTORY_* / MINIVI_* Overrides</span>
          </span>
          <span className="mono" style={{ fontSize: 12, color: "var(--text-muted)" }}>
            {settings.extra_vars.filter((v) => v.enabled).length} custom active
          </span>
        </button>

        {advancedOpen && (
          <div style={{ marginTop: 14, display: "flex", flexDirection: "column", gap: 12 }}>
            <div className="setting-row" style={{ paddingTop: 0 }}>
              <div className="setting-info">
                <span className="setting-label">Environment Variable Prefix</span>
                <span className="setting-help">
                  Auto detects whether your build uses <span className="mono">VICTORY_*</span> or{" "}
                  <span className="mono">MINIVI_*</span> switches.
                </span>
              </div>
              <select
                className="select mono"
                value={settings.env_prefix}
                onChange={(e) => patch({ env_prefix: e.target.value })}
              >
                <option value="auto">Auto-detect</option>
                <option value="VICTORY_">VICTORY_*</option>
                <option value="MINIVI_">MINIVI_*</option>
              </select>
            </div>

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
                placeholder="VICTORY_SWITCH_NAME or MINIVI_SWITCH_NAME"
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
              <div
                style={{
                  display: "flex",
                  justifyContent: "space-between",
                  alignItems: "center",
                  marginBottom: 4,
                }}
              >
                <span className="field-caption">Generated Launch Command Preview</span>
                <button
                  type="button"
                  className="btn btn-subtle btn-sm"
                  onClick={() => onCopyCommand(cliPreview)}
                >
                  <Copy size={12} />
                  <span>Copy Command</span>
                </button>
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
