import { useState } from "react";
import { Copy, Gamepad2, Keyboard, Plus, Trash2 } from "lucide-react";

import type {
  EnvOverride,
  HardwareInfo,
  LaunchProfile,
  LaunchSettings,
} from "../types/launcher";

interface SettingsViewProps {
  hardware: HardwareInfo;
  settings: LaunchSettings;
  profiles: LaunchProfile[];
  activeProfileId: string;
  autoUpdateLauncher: boolean;
  onToggleAutoUpdateLauncher: (enabled: boolean) => void;
  autoSendReports: boolean;
  reportEndpointUrl: string | null;
  onUpdateReportPreferences: (autoSend: boolean, endpointUrl: string | null) => void;
  releaseFeedUrl: string | null;
  onUpdateReleaseFeedUrl: (url: string | null) => void;
  onUpdateSettings: (next: LaunchSettings) => void;
  onSelectProfile: (profileId: string) => void;
  onCreateProfile: (name: string, description: string) => void;
  onDeleteProfile: (profileId: string) => void;
  onResetRecommended: () => void;
  onCopyCommand: (cmd: string) => void;
}

const QUICK_OVERRIDES: { key: string; value: string; label: string }[] = [
  { key: "VICTORY_WARMUP_RESTART", value: "0", label: "No warmup restart" },
  { key: "VICTORY_PIPELINE_BOOK", value: "1", label: "Record pipelines" },
  { key: "VICTORY_SLOT_EVICT", value: "1", label: "Slot eviction" },
  { key: "VICTORY_NO_WATCHDOG", value: "1", label: "Disable watchdog" },
];

export function SettingsView({
  hardware,
  settings,
  profiles,
  activeProfileId,
  autoUpdateLauncher,
  onToggleAutoUpdateLauncher,
  autoSendReports,
  reportEndpointUrl,
  onUpdateReportPreferences,
  releaseFeedUrl,
  onUpdateReleaseFeedUrl,
  onUpdateSettings,
  onSelectProfile,
  onCreateProfile,
  onDeleteProfile,
  onResetRecommended,
  onCopyCommand,
}: SettingsViewProps) {
  const [tier, setTier] = useState<"general" | "advanced">("general");
  const [newKey, setNewKey] = useState("VICTORY_");
  const [newVal, setNewVal] = useState("1");
  const [addingProfile, setAddingProfile] = useState(false);
  const [profileName, setProfileName] = useState("");
  const [endpointDraft, setEndpointDraft] = useState(reportEndpointUrl ?? "");
  const [feedDraft, setFeedDraft] = useState(releaseFeedUrl ?? "");

  const patch = (partial: Partial<LaunchSettings>) => {
    onUpdateSettings({ ...settings, ...partial });
  };

  const prefix = settings.env_prefix === "MINIVI_" ? "MINIVI_" : "VICTORY_";

  const handleKeyInputChange = (raw: string) => {
    const eqIdx = raw.indexOf("=");
    if (eqIdx !== -1) {
      const left = raw.slice(0, eqIdx).trim().toUpperCase();
      const right = raw.slice(eqIdx + 1).trim();
      setNewKey(left);
      setNewVal(right);
    } else {
      setNewKey(raw);
    }
  };

  const addOverride = (key: string, value: string) => {
    let rawKey = key.trim();
    let rawVal = value.trim();
    const eqIdx = rawKey.indexOf("=");
    if (eqIdx !== -1) {
      rawVal = rawKey.slice(eqIdx + 1).trim();
      rawKey = rawKey.slice(0, eqIdx).trim();
    }
    const cleanKey = rawKey.toUpperCase();
    if (
      cleanKey.includes("=") ||
      /\s/.test(cleanKey) ||
      (!cleanKey.startsWith("VICTORY_") && !cleanKey.startsWith("MINIVI_")) ||
      cleanKey === "VICTORY_" ||
      cleanKey === "MINIVI_"
    ) {
      return;
    }
    const existing = settings.extra_vars.filter((v) => v.key !== cleanKey);
    const next: EnvOverride[] = [
      ...existing,
      { key: cleanKey, value: rawVal, enabled: true },
    ];
    patch({ extra_vars: next });
    setNewKey(prefix);
    setNewVal("1");
  };

  const cliPreview = (() => {
    const parts = ["MiniVI.exe play <TITLE_EXE>"];
    if (settings.console_profile === "series-s") parts.push("--series-s");
    else parts.push("--res", settings.resolution);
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
    if (settings.cache_dir) parts.push(`--set VICTORY_CACHE_DIR="${settings.cache_dir}"`);
    if (settings.data_dir) parts.push(`--set VICTORY_DATA_DIR="${settings.data_dir}"`);
    for (const v of settings.extra_vars) {
      if (v.enabled && v.key.trim()) parts.push(`--set ${v.key.trim()}=${v.value.trim()}`);
    }
    return parts.join(" ");
  })();

  const customProfiles = profiles.filter((p) => p.id !== "default" && p.id !== "portwatch-lab");
  const activePresetMode: "default" | "portwatch-lab" | "custom" =
    activeProfileId === "default"
      ? "default"
      : activeProfileId === "portwatch-lab"
      ? "portwatch-lab"
      : "custom";

  const isPortWatchLab = activeProfileId === "portwatch-lab";
  const isPortWatchCompliant =
    settings.console_profile === "series-x" &&
    settings.resolution === "4k" &&
    ((settings.upscaler === "dlss" && settings.dlss_mode === "quality") ||
      settings.upscaler === "fsr") &&
    settings.frame_gen === "off" &&
    !settings.frame_gen_ready &&
    settings.fullscreen &&
    settings.stats_overlay &&
    settings.dred_mode === "off";

  const activeOverridesCount = settings.extra_vars.filter((v) => v.enabled).length;

  return (
    <div className="view-shell">
      {/* Full-Width Top Bar: Title + General/Advanced Tiers + Unified Preset Switcher */}
      <div className="view-topbar">
        <div className="view-topbar-left">
          <h1 className="view-title">Settings</h1>
          <div className="inline-tabs" role="tablist" aria-label="Settings tier">
            <button
              type="button"
              role="tab"
              aria-selected={tier === "general"}
              className={`inline-tab-btn ${tier === "general" ? "active" : ""}`}
              onClick={() => setTier("general")}
            >
              General
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={tier === "advanced"}
              className={`inline-tab-btn ${tier === "advanced" ? "active" : ""}`}
              onClick={() => setTier("advanced")}
            >
              <span>Advanced</span>
              {activeOverridesCount > 0 && (
                <span className="mono" style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  {activeOverridesCount}
                </span>
              )}
            </button>
          </div>
        </div>

        <div className="view-topbar-actions">
          <div className="seg" role="group" aria-label="Launch preset">
            <button
              type="button"
              className={activePresetMode === "default" ? "active" : ""}
              onClick={() => onSelectProfile("default")}
            >
              Recommended
            </button>
            <button
              type="button"
              className={activePresetMode === "portwatch-lab" ? "active" : ""}
              onClick={() => onSelectProfile("portwatch-lab")}
            >
              PortWatch Lab
            </button>
            {customProfiles.length > 0 && (
              <button
                type="button"
                className={activePresetMode === "custom" ? "active" : ""}
                onClick={() => onSelectProfile(customProfiles[0].id)}
              >
                Custom
              </button>
            )}
          </div>

          {activePresetMode === "custom" && customProfiles.length > 0 && (
            <>
              <select
                aria-label="Custom profile"
                className="select"
                value={activeProfileId}
                onChange={(e) => onSelectProfile(e.target.value)}
              >
                {customProfiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
              <button
                type="button"
                className="icon-btn"
                onClick={() => onDeleteProfile(activeProfileId)}
                title="Delete active custom profile"
                aria-label="Delete active custom profile"
              >
                <Trash2 size={15} strokeWidth={1.5} />
              </button>
            </>
          )}

          <button type="button" className="btn" onClick={() => setAddingProfile((v) => !v)}>
            <Plus size={14} strokeWidth={1.5} />
            <span>Save Preset</span>
          </button>

          <button type="button" className="btn" onClick={onResetRecommended}>
            {isPortWatchLab ? "Restore Lab Specs" : "Reset"}
          </button>
        </div>
      </div>

      {(addingProfile || isPortWatchLab) && (
        <div className="banner-stack">
          {addingProfile && (
            <div className="notice-strip">
              <input
                type="text"
                className="input"
                style={{ flex: 1 }}
                placeholder="Name for new custom preset (copies current settings)..."
                value={profileName}
                onChange={(e) => setProfileName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && profileName.trim()) {
                    onCreateProfile(profileName.trim(), "");
                    setProfileName("");
                    setAddingProfile(false);
                  }
                }}
              />
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => {
                  if (!profileName.trim()) return;
                  onCreateProfile(profileName.trim(), "");
                  setProfileName("");
                  setAddingProfile(false);
                }}
              >
                Save
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                onClick={() => setAddingProfile(false)}
              >
                Cancel
              </button>
            </div>
          )}

          {isPortWatchLab && (
            <div className={`notice-strip ${isPortWatchCompliant ? "" : "warn"}`}>
              <div className="notice-body">
                <span className="notice-title">
                  {isPortWatchCompliant
                    ? "PortWatch Lab Report specs active (2560x1440 to 3840x2160)"
                    : "Modified from PortWatch Lab specs"}
                </span>
                <span className="notice-text">
                  Quality upscaler, Frame Gen Off, Fullscreen, F3 overlay On, Uncapped FPS, DRED
                  Off. Enable DSR/VSR at 3840x2160 on 1080p/1440p displays before taking F12
                  evidence.
                </span>
              </div>
              {!isPortWatchCompliant && (
                <button type="button" className="btn btn-sm" onClick={onResetRecommended}>
                  Restore Exact Specs
                </button>
              )}
            </div>
          )}
        </div>
      )}

      {tier === "general" ? (
        <div className="split-grid">
          {/* Left Column: Graphics */}
          <section className="split-pane">
            <div className="section-block">
              <h2 className="section-heading">Graphics</h2>
              <div className="flat-list">
                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Console Profile</span>
                    <span className="flat-row-sub">
                      Series X for 10 GB+ VRAM; Series S for 8 GB headroom.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <div className="seg">
                      <button
                        type="button"
                        className={settings.console_profile === "series-s" ? "active" : ""}
                        onClick={() => patch({ console_profile: "series-s" })}
                      >
                        Series S
                      </button>
                      <button
                        type="button"
                        className={settings.console_profile === "series-x" ? "active" : ""}
                        onClick={() => patch({ console_profile: "series-x" })}
                      >
                        Series X
                      </button>
                    </div>
                  </div>
                </div>

                {settings.console_profile === "series-x" ? (
                  <div className="flat-row">
                    <div className="flat-row-main">
                      <span className="flat-row-title">Resolution</span>
                      <span className="flat-row-sub">
                        Native 1440p, 1080p upscaled to 1440p, or 4K output.
                      </span>
                    </div>
                    <div className="flat-row-control">
                      <select
                        aria-label="Output resolution"
                        className="select mono"
                        value={settings.resolution}
                        onChange={(e) => patch({ resolution: e.target.value })}
                      >
                        <option value="1080to1440">1080p -&gt; 1440p</option>
                        <option value="1440">1440p Native</option>
                        <option value="4k">4K (2160p)</option>
                      </select>
                    </div>
                  </div>
                ) : (
                  <div className="flat-row">
                    <div className="flat-row-main">
                      <span className="flat-row-title">Resolution (Series S)</span>
                      <span className="flat-row-sub">
                        Internal scene height for Series S profile.
                      </span>
                    </div>
                    <div className="flat-row-control">
                      <select
                        aria-label="Series S scene height"
                        className="select mono"
                        value={settings.series_s_res}
                        onChange={(e) => patch({ series_s_res: e.target.value })}
                      >
                        <option value="1080">1080p (DLAA)</option>
                        <option value="720">720p (Quality)</option>
                        <option value="626">626p (Balanced)</option>
                        <option value="540">540p (Performance)</option>
                      </select>
                    </div>
                  </div>
                )}

                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Upscaler</span>
                    <span className="flat-row-sub">
                      {hardware.gpu.supports_dlss
                        ? "NVIDIA DLSS is supported on this GPU."
                        : "FSR upscaling recommended on non-RTX GPUs."}
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <div className="seg">
                      {(["dlss", "fsr", "off"] as const).map((u) => (
                        <button
                          key={u}
                          type="button"
                          className={settings.upscaler === u ? "active" : ""}
                          onClick={() =>
                            patch({
                              upscaler: u,
                              dlss_mode:
                                u === "dlss" && settings.dlss_mode === "off"
                                  ? "quality"
                                  : settings.dlss_mode,
                            })
                          }
                        >
                          {u === "dlss" ? "DLSS" : u === "fsr" ? "FSR" : "Off"}
                        </button>
                      ))}
                    </div>
                    {settings.upscaler === "dlss" && (
                      <select
                        aria-label="DLSS quality mode"
                        className="select"
                        value={settings.dlss_mode === "off" ? "quality" : settings.dlss_mode}
                        onChange={(e) => patch({ dlss_mode: e.target.value })}
                      >
                        <option value="dlaa">DLAA</option>
                        <option value="quality">Quality</option>
                        <option value="balanced">Balanced</option>
                        <option value="performance">Performance</option>
                      </select>
                    )}
                  </div>
                </div>

                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Frame Generation</span>
                    <span className="flat-row-sub">
                      Uses ~1.5-2 GB extra VRAM. Auto selects DLSS FG or FSR 3.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <select
                      aria-label="Frame generation multiplier"
                      className="select"
                      value={settings.frame_gen}
                      onChange={(e) => patch({ frame_gen: e.target.value })}
                    >
                      <option value="off">Off</option>
                      <option value="auto">Auto (2x)</option>
                      <option value="2x">2x</option>
                      <option value="3x">3x</option>
                      <option value="4x">4x</option>
                    </select>
                    <select
                      aria-label="Frame generation backend"
                      className="select"
                      value={settings.frame_gen_type}
                      onChange={(e) => patch({ frame_gen_type: e.target.value })}
                    >
                      <option value="auto">Auto</option>
                      <option value="dlss">DLSS</option>
                      <option value="fsr">FSR 3</option>
                    </select>
                  </div>
                </div>

                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Ray Tracing</span>
                    <span className="flat-row-sub">
                      Hardware BVH ray-traced lighting (higher GPU and VRAM load).
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <label className="switch">
                      <input
                        type="checkbox"
                        checked={settings.ray_tracing}
                        onChange={(e) => patch({ ray_tracing: e.target.checked })}
                      />
                      <span className="switch-track">
                        <span className="switch-thumb" />
                      </span>
                    </label>
                  </div>
                </div>
              </div>
            </div>
          </section>

          {/* Right Column: Controls & Display */}
          <section className="split-pane muted-bg">
            <div className="section-block">
              <h2 className="section-heading">Controls &amp; Display</h2>
              <div className="flat-list">
                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Controls</span>
                    <span className="flat-row-sub">
                      Keyboard + Mouse temporarily disables physical controllers until coexistence
                      ships. Also toggleable via F1 in-game.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <div className="seg">
                      <button
                        type="button"
                        className={!settings.mouse_keyboard ? "active" : ""}
                        onClick={() => patch({ mouse_keyboard: false })}
                      >
                        <Gamepad2 size={14} strokeWidth={1.5} />
                        <span>Controller</span>
                      </button>
                      <button
                        type="button"
                        className={settings.mouse_keyboard ? "active" : ""}
                        onClick={() => patch({ mouse_keyboard: true })}
                      >
                        <Keyboard size={14} strokeWidth={1.5} />
                        <span>Keyboard + Mouse</span>
                      </button>
                    </div>
                  </div>
                </div>

                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">FPS Cap</span>
                    <span className="flat-row-sub">
                      Limit maximum frame rate or leave uncapped.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <select
                      aria-label="FPS cap"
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

                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Fullscreen</span>
                    <span className="flat-row-sub">Launch game in borderless fullscreen.</span>
                  </div>
                  <div className="flat-row-control">
                    <label className="switch">
                      <input
                        type="checkbox"
                        checked={settings.fullscreen}
                        onChange={(e) => patch({ fullscreen: e.target.checked })}
                      />
                      <span className="switch-track">
                        <span className="switch-thumb" />
                      </span>
                    </label>
                  </div>
                </div>

                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">F3 Stats Overlay</span>
                    <span className="flat-row-sub">
                      Show FPS, frame time, and VRAM immediately on launch.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <label className="switch">
                      <input
                        type="checkbox"
                        checked={settings.stats_overlay}
                        onChange={(e) => patch({ stats_overlay: e.target.checked })}
                      />
                      <span className="switch-track">
                        <span className="switch-thumb" />
                      </span>
                    </label>
                  </div>
                </div>

                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Skip Intro Videos</span>
                    <span className="flat-row-sub">
                      Skip startup videos for faster launch loops.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <label className="switch">
                      <input
                        type="checkbox"
                        checked={settings.skip_intro}
                        onChange={(e) => patch({ skip_intro: e.target.checked })}
                      />
                      <span className="switch-track">
                        <span className="switch-thumb" />
                      </span>
                    </label>
                  </div>
                </div>
              </div>
            </div>
          </section>
        </div>
      ) : (
        <div className="split-grid">
          {/* Left Column: Diagnostics, Hardware & Endpoints */}
          <section className="split-pane">
            <div className="section-block">
              <h2 className="section-heading">Diagnostics &amp; Hardware</h2>
              <div className="flat-list">
                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">D3D12 DRED Breadcrumbs</span>
                    <span className="flat-row-sub">
                      Off by default. Light and Full are for GPU crash debugging and reduce FPS.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <div className="seg">
                      {(["off", "light", "full"] as const).map((m) => (
                        <button
                          key={m}
                          type="button"
                          className={settings.dred_mode === m ? "active" : ""}
                          onClick={() => patch({ dred_mode: m })}
                        >
                          {m === "off" ? "Off" : m === "light" ? "Light" : "Full"}
                        </button>
                      ))}
                    </div>
                  </div>
                </div>

                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Log Verbosity</span>
                    <span className="flat-row-sub">
                      Use Debug or Trace when capturing detailed bug reports.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <div className="seg">
                      {(["info", "debug", "trace"] as const).map((lvl) => (
                        <button
                          key={lvl}
                          type="button"
                          className={settings.log_level === lvl ? "active" : ""}
                          onClick={() => patch({ log_level: lvl })}
                        >
                          {lvl[0].toUpperCase() + lvl.slice(1)}
                        </button>
                      ))}
                    </div>
                  </div>
                </div>

                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">GPU Adapter</span>
                    <span className="flat-row-sub">
                      Pin a specific Direct3D 12 adapter on multi-GPU systems.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <select
                      aria-label="GPU adapter"
                      className="select"
                      style={{ maxWidth: 250 }}
                      value={settings.gpu_adapter ?? ""}
                      onChange={(e) => patch({ gpu_adapter: e.target.value || null })}
                    >
                      <option value="">Auto (primary discrete GPU)</option>
                      {hardware.all_gpus.map((g, i) => (
                        <option key={`${g.name}-${i}`} value={g.name}>
                          {g.name} ({g.vram_gb_label})
                        </option>
                      ))}
                    </select>
                  </div>
                </div>

                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Auto-Warm Shaders on First Play</span>
                    <span className="flat-row-sub">
                      One-time shader warmup when cache is cold (skippable anytime).
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <label className="switch">
                      <input
                        type="checkbox"
                        checked={settings.auto_preload_first_run}
                        onChange={(e) => patch({ auto_preload_first_run: e.target.checked })}
                      />
                      <span className="switch-track">
                        <span className="switch-thumb" />
                      </span>
                    </label>
                  </div>
                </div>

                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Preload Shaders Before Every Launch</span>
                    <span className="flat-row-sub">Passes --preload on every launch.</span>
                  </div>
                  <div className="flat-row-control">
                    <label className="switch">
                      <input
                        type="checkbox"
                        checked={settings.preload_before_launch}
                        onChange={(e) => patch({ preload_before_launch: e.target.checked })}
                      />
                      <span className="switch-track">
                        <span className="switch-thumb" />
                      </span>
                    </label>
                  </div>
                </div>
              </div>
            </div>

            <div className="section-block">
              <h2 className="section-heading">Launcher &amp; Endpoints</h2>
              <div className="flat-list">
                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Auto-Install Launcher Updates</span>
                    <span className="flat-row-sub">
                      Download, verify, and restart automatically on startup.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <label className="switch">
                      <input
                        type="checkbox"
                        checked={autoUpdateLauncher}
                        onChange={(e) => onToggleAutoUpdateLauncher(e.target.checked)}
                      />
                      <span className="switch-track">
                        <span className="switch-thumb" />
                      </span>
                    </label>
                  </div>
                </div>

                <div className="flat-row top">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Custom Report Endpoint</span>
                    <span className="flat-row-sub">
                      Optional HTTPS URL for one-click report submission.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <input
                      type="url"
                      className="input mono"
                      style={{ width: 240 }}
                      placeholder="https://reports.example/submit"
                      value={endpointDraft}
                      onChange={(e) => setEndpointDraft(e.target.value)}
                    />
                    <button
                      type="button"
                      className="btn"
                      onClick={() =>
                        onUpdateReportPreferences(autoSendReports, endpointDraft.trim() || null)
                      }
                    >
                      Save
                    </button>
                    {reportEndpointUrl && (
                      <button
                        type="button"
                        className="btn"
                        onClick={() => {
                          setEndpointDraft("");
                          onUpdateReportPreferences(autoSendReports, null);
                        }}
                      >
                        Clear
                      </button>
                    )}
                  </div>
                </div>

                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Auto-Send Reports After Runs</span>
                    <span className="flat-row-sub">
                      Opt-in. Requires a Custom Report Endpoint above.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <label className="switch">
                      <input
                        type="checkbox"
                        checked={autoSendReports}
                        disabled={!autoSendReports && !reportEndpointUrl?.trim()}
                        onChange={(e) =>
                          onUpdateReportPreferences(e.target.checked, reportEndpointUrl)
                        }
                      />
                      <span className="switch-track">
                        <span className="switch-thumb" />
                      </span>
                    </label>
                  </div>
                </div>

                <div className="flat-row top">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Fallback Release Feed URL</span>
                    <span className="flat-row-sub">
                      Optional Forgejo/Codeberg API or static releases.json mirror.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <input
                      type="url"
                      className="input mono"
                      style={{ width: 240 }}
                      placeholder="https://codeberg.org/api/v1/repos/.../releases"
                      value={feedDraft}
                      onChange={(e) => setFeedDraft(e.target.value)}
                    />
                    <button
                      type="button"
                      className="btn"
                      onClick={() => onUpdateReleaseFeedUrl(feedDraft.trim() || null)}
                    >
                      Save
                    </button>
                    {releaseFeedUrl && (
                      <button
                        type="button"
                        className="btn"
                        onClick={() => {
                          setFeedDraft("");
                          onUpdateReleaseFeedUrl(null);
                        }}
                      >
                        Clear
                      </button>
                    )}
                  </div>
                </div>
              </div>
            </div>
          </section>

          {/* Right Column: Environment Overrides & CLI Preview */}
          <section className="split-pane muted-bg">
            <div className="section-block">
              <div className="section-heading">
                <span>Environment Overrides (VICTORY_* / MINIVI_*)</span>
                <span className="mono" style={{ textTransform: "none", fontWeight: 400 }}>
                  {activeOverridesCount} active
                </span>
              </div>

              <div className="flat-list">
                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Switch Prefix</span>
                    <span className="flat-row-sub">
                      Prefix used for generated --set arguments.
                    </span>
                  </div>
                  <div className="flat-row-control">
                    <select
                      aria-label="Switch prefix"
                      className="select mono"
                      value={settings.env_prefix}
                      onChange={(e) => patch({ env_prefix: e.target.value })}
                    >
                      <option value="auto">Auto-detect</option>
                      <option value="VICTORY_">VICTORY_*</option>
                      <option value="MINIVI_">MINIVI_*</option>
                    </select>
                  </div>
                </div>
              </div>

              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", paddingTop: 4 }}>
                {QUICK_OVERRIDES.map((q) => (
                  <button
                    key={q.key}
                    type="button"
                    className="btn btn-sm"
                    onClick={() => addOverride(q.key, q.value)}
                  >
                    <Plus size={12} strokeWidth={1.5} />
                    <span>{q.label}</span>
                  </button>
                ))}
              </div>

              <div style={{ display: "flex", gap: 8, alignItems: "flex-end", paddingTop: 4 }}>
                <label style={{ display: "flex", flexDirection: "column", gap: 4, flex: 2 }}>
                  <span style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
                    Key (pasting KEY=VALUE splits automatically)
                  </span>
                  <input
                    type="text"
                    className="input mono"
                    value={newKey}
                    onChange={(e) => handleKeyInputChange(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        addOverride(newKey, newVal);
                      }
                    }}
                    placeholder="VICTORY_WAVE_WIDE"
                  />
                </label>
                <label style={{ display: "flex", flexDirection: "column", gap: 4, flex: 1 }}>
                  <span style={{ fontSize: 11.5, color: "var(--text-muted)" }}>Value</span>
                  <input
                    type="text"
                    className="input mono"
                    value={newVal}
                    onChange={(e) => setNewVal(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        addOverride(newKey, newVal);
                      }
                    }}
                    placeholder="0 or 1"
                  />
                </label>
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => addOverride(newKey, newVal)}
                >
                  Add
                </button>
              </div>

              {settings.extra_vars.length > 0 && (
                <div className="flat-list" style={{ marginTop: 4 }}>
                  {settings.extra_vars.map((ov, i) => (
                    <div key={`${ov.key}-${i}`} className="flat-row">
                      <label
                        style={{
                          display: "flex",
                          alignItems: "center",
                          gap: 8,
                          cursor: "pointer",
                        }}
                      >
                        <input
                          type="checkbox"
                          checked={ov.enabled}
                          onChange={() =>
                            patch({
                              extra_vars: settings.extra_vars.map((v, idx) =>
                                idx === i ? { ...v, enabled: !v.enabled } : v
                              ),
                            })
                          }
                        />
                        <span className="mono" style={{ fontSize: 12.5 }}>
                          {ov.key}={ov.value}
                        </span>
                      </label>
                      <button
                        type="button"
                        className="icon-btn"
                        onClick={() =>
                          patch({ extra_vars: settings.extra_vars.filter((_, idx) => idx !== i) })
                        }
                        aria-label={`Remove ${ov.key}`}
                      >
                        <Trash2 size={14} strokeWidth={1.5} />
                      </button>
                    </div>
                  ))}
                </div>
              )}

              <div className="section-block" style={{ marginTop: 10 }}>
                <div className="section-heading">
                  <span>Generated Launch Command</span>
                  <button
                    type="button"
                    className="link-btn"
                    onClick={() => onCopyCommand(cliPreview)}
                  >
                    <Copy size={12} strokeWidth={1.5} />
                    <span>Copy CLI</span>
                  </button>
                </div>
                <code className="cli-preview mono">{cliPreview}</code>
              </div>
            </div>
          </section>
        </div>
      )}
    </div>
  );
}
