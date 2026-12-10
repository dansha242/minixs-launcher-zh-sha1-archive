import { useState, type ReactNode } from "react";
import { ArrowRight, ChevronDown, ChevronRight, FolderOpen, Puzzle, RefreshCw, Save, Trash2, X } from "lucide-react";

import { ControlsKeybindsSection } from "./ControlsKeybindsSection";
import { MemoryBudgetBar } from "./MemoryBudgetBar";
import { resolveSelectedGpu } from "../utils/memoryEstimate";

import type {
  EnvOverride,
  HardwareInfo,
  HardwareRecommendation,
  LaunchProfile,
  LaunchSettings,
  PipelineSyncStatus,
  PresentMonStatus,
  TelemetryPreview,
} from "../types/launcher";

interface SettingsViewProps {
  hardware: HardwareInfo;
  recommendation: HardwareRecommendation;
  activeBuildVersion: string | null;
  activeBuildExeName?: string | null;
  nvShaderHeapAppliedExe?: string | null;
  nvShaderHeapAppliedMb?: number | null;
  activeBuildIsV2?: boolean;
  settings: LaunchSettings;
  profiles: LaunchProfile[];
  activeProfileId: string;
  saveBackupsCount?: number;
  onOpenSavesTab?: () => void;
  enabledModsCount?: number;
  totalModsCount?: number;
  onOpenModsTab?: () => void;
  defaultCacheDir: string;
  legacyCacheDir?: string | null;
  defaultDataDir: string;
  xessFgInstalled?: boolean;
  xessFgExpectedDir?: string | null;
  pcHostUpscalerInstalled?: boolean;
  dlssSdkInstalled?: boolean;
  mfgUnlockerInstalled?: boolean;
  onOpenCacheFolder?: (legacy?: boolean) => void;
  onClearCacheFolder?: (legacy?: boolean) => Promise<void>;
  autoUpdateLauncher: boolean;
  onToggleAutoUpdateLauncher: (enabled: boolean) => void;
  hidePrereleaseWarning: boolean;
  onToggleHidePrereleaseWarning: (hide: boolean) => void;
  autoSendReports: boolean;
  reportEndpointUrl: string | null;
  onUpdateReportPreferences: (autoSend: boolean, endpointUrl: string | null) => void;
  releaseFeedUrl: string | null;
  onUpdateReleaseFeedUrl: (url: string | null) => void;
  presenceOptIn: boolean;
  telemetryOptIn: boolean;
  sharePipelineHashes?: boolean;
  pipelineSyncStatus?: PipelineSyncStatus | null;
  syncingPipelines?: boolean;
  onToggleSharePipelineHashes?: (enabled: boolean) => void;
  onSyncPipelineCatalogNow?: () => void;
  telemetryInstallId: string;
  telemetryEndpointUrl: string | null;
  telemetryPreview: TelemetryPreview | null;
  onUpdateTelemetryPreferences: (
    presenceOptIn: boolean,
    telemetryOptIn: boolean,
    telemetryEndpointUrl: string | null
  ) => void;
  onResetTelemetryId: () => void;
  perfLogShareMode: "ask" | "always" | "never" | string;
  onUpdatePerfLogShareMode: (mode: "ask" | "always" | "never") => void;
  onUpdateSettings: (next: LaunchSettings) => void;
  onPickCacheDir: () => void;
  onSelectProfile: (profileId: string) => void;
  onCreateProfile: (name: string, description: string) => void;
  onUpdateProfile: (profileId: string, name?: string | null) => void;
  onDeleteProfile: (profileId: string) => void;
  onResetRecommended: () => void;
  onCopyCommand: (cmd: string) => void;
  presentMonStatus: PresentMonStatus | null;
  installingPresentMon: boolean;
  onInstallPresentMon: () => void;
  onGrantPresentMonEtw: () => void;
  onRunFullOfflinePreload: () => void;
  onRunPrewarmExit?: () => void;
  fullPreloadDisabled: boolean;
  onApplySafeNvProfile?: () => void;
  onInstallFsrSdk?: () => void;
  onInstallMfg?: () => void;
  onInstallDlssSdk?: () => void;
  onOpenSetupTab?: () => void;
  installingFsrSdk?: boolean;
  dismissedBannersCount?: number;
  onResetDismissedBanners?: () => void;
  isWindows: boolean;
  linuxRunnerSection: ReactNode;
}

const QUICK_OVERRIDES: {
  key: string;
  value: string;
  label: string;
  v2Only?: boolean;
  title?: string;
}[] = [
  { key: "VICTORY_WARMUP_RESTART", value: "0", label: "No warmup restart" },
  { key: "VICTORY_PIPELINE_BOOK", value: "1", label: "Record pipelines" },
  {
    key: "LARP_MOUSE_CAMERA",
    value: "direct",
    label: "Direct mouse camera",
    v2Only: true,
    title: "MiniXS v2.0: sets LARP_MOUSE_CAMERA=direct for direct mouse-look camera control",
  },
  { key: "VICTORY_SLOT_EVICT", value: "1", label: "Slot eviction" },
  { key: "VICTORY_NO_WATCHDOG", value: "1", label: "Disable watchdog" },
];

const V1_ONLY_OVERRIDE_SUFFIXES = new Set([
  "RAYS",
  "BVH_BUILDER",
  "AMBIENT_RT",
  "WAVE_WIDE",
  "FIRSTLANE_OWN",
  "MNK",
  "MENU_S_RES",
]);

function isMiniViV2VersionTag(version: string | null): boolean {
  const raw = (version ?? "").trim().toLowerCase();
  if (!raw) return false;
  const stripped = raw.replace(/^v/, "").split(/[-+]/)[0] ?? "";
  const parts = stripped.split(".").map((n) => Number.parseInt(n, 10));
  if (parts.length >= 2 && Number.isFinite(parts[0]) && parts[0] >= 2 && parts[0] < 2000) {
    return true;
  }
  if (parts.length >= 3 && parts.slice(0, 3).every((n) => Number.isFinite(n))) {
    const [y, m, d] = parts;
    if (y >= 2026 && m >= 1 && m <= 12 && d >= 1 && d <= 31) {
      return y > 2026 || (y === 2026 && (m > 12 || (m === 12 && d >= 6)));
    }
  }
  return false;
}

function versionSupportsXessFg(version: string | null): boolean {
  const raw = (version ?? "").trim().toLowerCase();
  if (!raw || raw === "local" || raw.startsWith("source") || raw === "dev") return true;
  const match = raw.match(/^v?(\d+)\.(\d+)\.(\d+)(?:-(.+))?$/);
  if (!match) return false;
  const major = Number.parseInt(match[1], 10);
  const minor = Number.parseInt(match[2], 10);
  const patch = Number.parseInt(match[3], 10);
  const pre = match[4] ?? "";
  if (major >= 2000) return false; // Legacy date-based v1/early builds
  if (major > 2) return true;
  if (major < 2) return false;
  if (minor > 1) return true;
  if (minor < 1) return false;
  if (patch > 1) return true;
  if (patch < 1) return false;
  // Exactly 2.1.1: stable release or rc.4+
  if (!pre) return true;
  const rcMatch = pre.match(/^rc\.(\d+)/);
  if (rcMatch) {
    return Number.parseInt(rcMatch[1], 10) >= 4;
  }
  return false;
}

function versionSupportsV212Features(version: string | null): boolean {
  const raw = (version ?? "").trim().toLowerCase();
  if (!raw || raw === "local" || raw.startsWith("source") || raw === "dev") return true;
  const numericHead = raw.replace(/^v/, "").split(/[-+]/)[0] ?? "";
  const parts = numericHead.split(".").map((n) => Number.parseInt(n, 10));
  if (parts.length < 2 || !Number.isFinite(parts[0]) || !Number.isFinite(parts[1])) {
    return false;
  }
  const major = parts[0];
  const minor = parts[1];
  const patch = Number.isFinite(parts[2]) ? parts[2] : 0;
  if (major >= 2000) return false; // Legacy CalVer v1 / early v2 builds
  if (major !== 2) return major > 2;
  if (minor !== 1) return minor > 1;
  return patch >= 2;
}

function versionSupportsF10TwoWaySync(version: string | null): boolean {
  const raw = (version ?? "").trim().toLowerCase();
  if (!raw || raw === "local" || raw.startsWith("source") || raw === "dev") return true;
  const match = raw.match(/^v?(\d+)\.(\d+)\.(\d+)(?:-(.+))?$/);
  if (!match) return false;
  const major = Number.parseInt(match[1], 10);
  const minor = Number.parseInt(match[2], 10);
  const patch = Number.parseInt(match[3], 10);
  const pre = match[4] ?? "";
  if (major >= 2000) return false;
  if (major !== 2) return major > 2;
  if (minor !== 1) return minor > 1;
  if (patch !== 2) return patch > 2;
  if (!pre) return true;
  const rcMatch = pre.match(/^rc\.(\d+)/);
  if (rcMatch) {
    return Number.parseInt(rcMatch[1], 10) >= 5;
  }
  return false;
}

const FOV_STEPS = [80, 85, 90, 95, 100, 105, 110, 115, 120] as const;

function isV1OnlyOverrideKey(key: string): boolean {
  const upper = key.trim().toUpperCase();
  const suffix = upper.startsWith("VICTORY_")
    ? upper.slice("VICTORY_".length)
    : upper.startsWith("MINIVI_")
    ? upper.slice("MINIVI_".length)
    : "";
  return suffix.length > 0 && V1_ONLY_OVERRIDE_SUFFIXES.has(suffix);
}

function seriesSResToV2Preset(seriesSRes: string): string {
  switch (seriesSRes.trim().toLowerCase()) {
    case "4k":
    case "2160":
    case "2160p":
      return "4k";
    case "1440":
    case "1440p":
      return "1440p";
    case "1080to1440":
      return "1080to1440";
    case "1080":
    case "1080p":
      return "1080p";
    case "900":
    case "900p":
      return "900p";
    default:
      return "720p";
  }
}

export function SettingsView({
  isWindows,
  linuxRunnerSection,
  hardware,
  recommendation,
  activeBuildVersion,
  activeBuildExeName,
  nvShaderHeapAppliedExe,
  nvShaderHeapAppliedMb,
  activeBuildIsV2,
  settings,
  profiles,
  activeProfileId,
  saveBackupsCount = 0,
  onOpenSavesTab,
  enabledModsCount = 0,
  totalModsCount = 0,
  onOpenModsTab,
  defaultCacheDir,
  legacyCacheDir,
  defaultDataDir,
  xessFgInstalled = false,
  xessFgExpectedDir = null,
  pcHostUpscalerInstalled = false,
  dlssSdkInstalled = false,
  mfgUnlockerInstalled = false,
  onOpenCacheFolder,
  onClearCacheFolder,
  autoUpdateLauncher,
  onToggleAutoUpdateLauncher,
  hidePrereleaseWarning,
  onToggleHidePrereleaseWarning,
  autoSendReports,
  reportEndpointUrl,
  onUpdateReportPreferences,
  releaseFeedUrl,
  onUpdateReleaseFeedUrl,
  presenceOptIn,
  telemetryOptIn,
  sharePipelineHashes = false,
  pipelineSyncStatus = null,
  syncingPipelines = false,
  onToggleSharePipelineHashes,
  onSyncPipelineCatalogNow,
  telemetryInstallId,
  telemetryEndpointUrl,
  telemetryPreview,
  onUpdateTelemetryPreferences,
  onResetTelemetryId,
  perfLogShareMode,
  onUpdatePerfLogShareMode,
  onUpdateSettings,
  onPickCacheDir,
  onSelectProfile,
  onCreateProfile,
  onUpdateProfile,
  onDeleteProfile,
  onResetRecommended,
  onCopyCommand,
  presentMonStatus,
  installingPresentMon,
  onInstallPresentMon,
  onGrantPresentMonEtw,
  onRunFullOfflinePreload,
  onRunPrewarmExit,
  fullPreloadDisabled,
  onApplySafeNvProfile,
  onInstallFsrSdk,
  onInstallMfg,
  onInstallDlssSdk,
  onOpenSetupTab,
  installingFsrSdk = false,
  dismissedBannersCount = 0,
  onResetDismissedBanners,
}: SettingsViewProps) {
  const [advancedGraphicsOpen, setAdvancedGraphicsOpen] = useState(false);
  const [telemetryOpen, setTelemetryOpen] = useState(false);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [copiedCli, setCopiedCli] = useState(false);
  const [telemetryPreviewOpen, setTelemetryPreviewOpen] = useState(false);
  const [newKey, setNewKey] = useState("VICTORY_");
  const [newVal, setNewVal] = useState("1");
  const [addingProfile, setAddingProfile] = useState(false);
  const [profileName, setProfileName] = useState("");
  const [editingProfile, setEditingProfile] = useState(false);
  const [editProfileName, setEditProfileName] = useState("");
  const [updateTargetId, setUpdateTargetId] = useState("");
  const [endpointDraft, setEndpointDraft] = useState(reportEndpointUrl ?? "");
  const [feedDraft, setFeedDraft] = useState(releaseFeedUrl ?? "");
  const [telemetryEndpointDraft, setTelemetryEndpointDraft] = useState(telemetryEndpointUrl ?? "");
  const [pendingClearCache, setPendingClearCache] = useState<{
    legacy: boolean;
    path: string;
  } | null>(null);
  const [clearingCache, setClearingCache] = useState(false);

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
      (!cleanKey.startsWith("VICTORY_") &&
        !cleanKey.startsWith("MINIVI_") &&
        !cleanKey.startsWith("LARP_")) ||
      cleanKey === "VICTORY_" ||
      cleanKey === "MINIVI_" ||
      cleanKey === "LARP_"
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

  const effectiveRtMode: "off" | "sw" | "hw" =
    settings.ray_tracing_mode === "hw"
      ? "hw"
      : settings.ray_tracing_mode === "sw"
      ? "sw"
      : settings.ray_tracing_mode === "off"
      ? "off"
      : settings.ray_tracing
      ? "sw"
      : "off";

  const isV2Build = Boolean(activeBuildIsV2) || isMiniViV2VersionTag(activeBuildVersion);
  const supportsV212 = isV2Build && versionSupportsV212Features(activeBuildVersion);
  const supportsF10Sync = isV2Build && versionSupportsF10TwoWaySync(activeBuildVersion);

  const effectiveDefaultCacheDir = (() => {
    if (isV2Build && /[\\/]victory[\\/]cache$/i.test(defaultCacheDir)) {
      return defaultCacheDir.replace(/([\\/])victory([\\/]cache)$/i, "$1larp$2");
    }
    if (!isV2Build && /[\\/]larp[\\/]cache$/i.test(defaultCacheDir)) {
      return defaultCacheDir.replace(/([\\/])larp([\\/]cache)$/i, "$1victory$2");
    }
    return defaultCacheDir;
  })();

  const versionSupportsHwRt = (() => {
    if (isV2Build) return true;
    const raw = (activeBuildVersion ?? "").trim().toLowerCase();
    if (!raw) return true;
    if (raw === "local" || raw.startsWith("source") || raw === "dev") return true;
    const nums = raw
      .replace(/^v/, "")
      .split(/[.\-_]/)
      .slice(0, 4)
      .map((n) => Number.parseInt(n, 10));
    if (nums.length >= 4 && nums.every((n) => Number.isFinite(n))) {
      const target = [2026, 12, 3, 8];
      for (let i = 0; i < 4; i++) {
        if (nums[i] !== target[i]) return nums[i] > target[i];
      }
      return true;
    }
    return false;
  })();

  const selectedGpu = resolveSelectedGpu(hardware, settings.gpu_adapter);
  const supportsDxr11 = Boolean(selectedGpu.supports_dxr11);

  const effectiveOverlayMode: "off" | "full" | "mini" = (() => {
    const raw = (settings.overlay_mode ?? "").trim().toLowerCase();
    if (raw === "off") return "off";
    if (raw === "full" || raw === "1" || raw === "on") return "full";
    if (raw === "mini") return "mini";
    return settings.stats_overlay ? "full" : "off";
  })();
  const effectiveOverlayCorner: "tl" | "tr" | "bl" | "br" = (() => {
    const raw = (settings.overlay_corner ?? "tl").trim().toLowerCase();
    if (raw === "tr" || raw === "bl" || raw === "br") return raw;
    return "tl";
  })();
  const gamepadHideCursor = settings.gamepad_hide_cursor !== false;
  const effectiveDlssFgBackend = (() => {
    const raw = (settings.dlss_fg_backend ?? "auto").trim().toLowerCase();
    if (raw === "ngx" || raw === "streamline") return raw;
    return "auto";
  })();
  const effectiveFsrVersion = (() => {
    const raw = (settings.fsr_version ?? "auto").trim();
    return raw === "3.1" || raw === "4.0" ? raw : "auto";
  })();
  const effectiveFsrFgVersion = (() => {
    const raw = (settings.fsr_fg_version ?? "auto").trim();
    return raw === "3.1" || raw === "4.0" ? raw : "auto";
  })();
  const reflexSleepEnabled = settings.reflex_sleep !== false;
  const hasActiveExtraVar = (targetKey: string) =>
    settings.extra_vars.some((ov) => {
      if (!ov.enabled) return false;
      const k = ov.key.trim().split("=")[0]?.trim() ?? "";
      const v = ov.key.includes("=")
        ? ov.key.slice(ov.key.indexOf("=") + 1).trim()
        : ov.value.trim();
      return v.length > 0 && k.toUpperCase() === targetKey.toUpperCase();
    });
  const advancedGraphicsCustomizedCount =
    (effectiveDlssFgBackend !== "auto" ? 1 : 0) +
    (effectiveFsrVersion !== "auto" ? 1 : 0) +
    (effectiveFsrFgVersion !== "auto" ? 1 : 0) +
    (!reflexSleepEnabled ? 1 : 0);

  const isPortWatchLab =
    activeProfileId === "portwatch-lab" || activeProfileId === "portwatch-lab-rt";

  const cliPreview = (() => {
    const exeLabel = isV2Build ? "MiniXS.exe" : "MiniVI.exe";
    const parts = [`${exeLabel} play <TITLE_EXE>`];
    if (isPortWatchLab) {
      parts.push("--res", "4k");
      parts.push("--dlss", selectedGpu.supports_dlss ? "quality" : "off");
      parts.push("--fg-type", "auto");
      parts.push("--fps", "1000");
      if (settings.preload_before_launch) parts.push("--preload");
      if (!selectedGpu.supports_dlss) {
        parts.push(
          isV2Build ? `--set ${prefix}UPSCALER=6 --set LARP_UPSCALER=fsr` : `--set ${prefix}UPSCALER=6`
        );
      }
      if (activeProfileId === "portwatch-lab-rt") {
        parts.push(
          isV2Build
            ? `--set ${prefix}HW_RT=1 --set LARP_HW_RT=1`
            : `--set ${prefix}HW_RT=1 --set ${prefix}RAYS=1`
        );
      } else {
        parts.push(isV2Build ? `--set ${prefix}HW_RT=0 --set LARP_HW_RT=0` : `--set ${prefix}HW_RT=0`);
      }
      if (settings.fullscreen) {
        parts.push(
          isV2Build
            ? `--set ${prefix}FULLSCREEN=1 --set LARP_DISPLAY_MODE=borderless`
            : `--set ${prefix}FULLSCREEN=1`
        );
      }
      parts.push(
        isV2Build
          ? `--set ${prefix}OVERLAY=1 --set LARP_PERF_OVERLAY=1`
          : `--set ${prefix}OVERLAY=1`
      );
      if (settings.gpu_adapter) {
        parts.push(
          isV2Build
            ? `--set ${prefix}ADAPTER="${settings.gpu_adapter}" --set LARP_ADAPTER="${settings.gpu_adapter}"`
            : `--set ${prefix}ADAPTER="${settings.gpu_adapter}"`
        );
      }
      if (isV2Build && settings.mouse_keyboard) {
        parts.push("--set LARP_CONTROLS=mnk --set LARP_PROMPTS=keys");
      }
      if (settings.cache_dir) {
        parts.push(
          `--set VICTORY_CACHE_DIR="${settings.cache_dir}" --set LARP_CACHE_DIR="${settings.cache_dir}"`
        );
      }
      if (settings.data_dir) {
        parts.push(
          `--set VICTORY_DATA_DIR="${settings.data_dir}" --set LARP_DATA_DIR="${settings.data_dir}"`
        );
      }
      parts.push("--set LARP_NO_MODS=1");
      return parts.join(" ");
    }
    if (settings.console_profile === "series-s") {
      parts.push("--series-s");
      if (isV2Build && settings.series_s_res !== "native") {
        parts.push("--res", seriesSResToV2Preset(settings.series_s_res));
      }
    } else if (settings.resolution === "native") {
      if (!isV2Build) {
        parts.push("--res", "1440");
      }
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
    if (isV2Build && settings.stream_budget_mb && settings.stream_budget_mb > 0) {
      parts.push("--stream-budget", String(settings.stream_budget_mb));
    }
    if (settings.upscaler === "fsr") {
      parts.push(
        isV2Build ? `--set ${prefix}UPSCALER=6 --set LARP_UPSCALER=fsr` : `--set ${prefix}UPSCALER=6`
      );
    }
    if (isV2Build && settings.mfg_unlocker && !hasActiveExtraVar("LARP_MFG_UNLOCKER")) {
      parts.push("--set LARP_MFG_UNLOCKER=1");
    }
    if (isV2Build && !hasActiveExtraVar("LARP_FG_BACKEND")) {
      if (settings.mfg_unlocker) {
        parts.push("--set LARP_FG_BACKEND=streamline");
      } else if (effectiveDlssFgBackend === "streamline") {
        parts.push("--set LARP_FG_BACKEND=streamline");
      } else if (effectiveDlssFgBackend === "ngx") {
        parts.push("--set LARP_FG_BACKEND=ngx");
      }
    }
    if (isV2Build && effectiveFsrVersion !== "auto" && !hasActiveExtraVar("LARP_FSR_VERSION")) {
      parts.push(`--set LARP_FSR_VERSION=${effectiveFsrVersion}`);
    }
    if (isV2Build && effectiveFsrFgVersion !== "auto" && !hasActiveExtraVar("LARP_FSR_FG_VERSION")) {
      parts.push(`--set LARP_FSR_FG_VERSION=${effectiveFsrFgVersion}`);
    }
    if (isV2Build && !reflexSleepEnabled && !hasActiveExtraVar("LARP_REFLEX_SLEEP")) {
      parts.push("--set LARP_REFLEX_SLEEP=0");
    }
    if (effectiveRtMode === "hw") {
      parts.push(
        isV2Build
          ? `--set ${prefix}HW_RT=1 --set LARP_HW_RT=1`
          : `--set ${prefix}HW_RT=1 --set ${prefix}RAYS=1`
      );
    } else if (effectiveRtMode === "sw") {
      parts.push(
        isV2Build
          ? `--set ${prefix}HW_RT=0 --set LARP_HW_RT=0`
          : `--set ${prefix}BVH_BUILDER=1 --set ${prefix}RAYS=1`
      );
    } else {
      parts.push(isV2Build ? `--set ${prefix}HW_RT=0 --set LARP_HW_RT=0` : `--set ${prefix}HW_RT=0`);
    }
    if (settings.fullscreen) {
      parts.push(
        isV2Build
          ? `--set ${prefix}FULLSCREEN=1 --set LARP_DISPLAY_MODE=borderless`
          : `--set ${prefix}FULLSCREEN=1`
      );
    }
    if (isV2Build && settings.hdr) parts.push("--set LARP_HDR=1");
    const preloadThreads = (settings.preload_threads ?? "auto").trim().toLowerCase();
    if (
      isV2Build &&
      (preloadThreads === "low" ||
        preloadThreads === "medium" ||
        preloadThreads === "high" ||
        preloadThreads === "max")
    ) {
      parts.push(`--set LARP_PRELOAD_THREADS=${preloadThreads}`);
    }
    if (effectiveOverlayMode !== "off") {
      if (isV2Build) {
        parts.push(
          `--set ${prefix}OVERLAY=1 --set LARP_PERF_OVERLAY=${
            effectiveOverlayMode === "mini" && supportsV212 ? "mini" : "1"
          }`
        );
        if (supportsV212 && effectiveOverlayCorner !== "tl") {
          parts.push(`--set LARP_PERF_OVERLAY_CORNER=${effectiveOverlayCorner}`);
        }
      } else {
        parts.push(`--set ${prefix}OVERLAY=1`);
      }
    }
    if (supportsV212 && !gamepadHideCursor) {
      parts.push("--set LARP_GAMEPAD_HIDE_CURSOR=0");
    }
    if (supportsV212 && settings.weather_fix && !hasActiveExtraVar("LARP_WEATHER_FIX")) {
      parts.push("--set LARP_WEATHER_FIX=1");
    }
    if (supportsV212) {
      const kbLayout = (settings.keyboard_layout ?? "auto").trim().toLowerCase();
      if (
        (kbLayout === "qwerty" || kbLayout === "azerty" || kbLayout === "qwertz") &&
        !hasActiveExtraVar("LARP_KEYBOARD_LAYOUT")
      ) {
        parts.push(`--set LARP_KEYBOARD_LAYOUT=${kbLayout}`);
      }
      if (settings.scroll_scope_zoom != null && !hasActiveExtraVar("LARP_SCROLL_SCOPE_ZOOM")) {
        parts.push(`--set LARP_SCROLL_SCOPE_ZOOM=${settings.scroll_scope_zoom ? "1" : "0"}`);
      }
      if (settings.fov_third_on_foot != null && !hasActiveExtraVar("LARP_SET_FOV_THIRD_ON_FOOT")) {
        parts.push(`--set LARP_SET_FOV_THIRD_ON_FOOT=${settings.fov_third_on_foot}`);
      }
      if (settings.fov_third_vehicle != null && !hasActiveExtraVar("LARP_SET_FOV_THIRD_VEHICLE")) {
        parts.push(`--set LARP_SET_FOV_THIRD_VEHICLE=${settings.fov_third_vehicle}`);
      }
      if (settings.fov_first_on_foot != null && !hasActiveExtraVar("LARP_SET_FOV_FIRST_ON_FOOT")) {
        parts.push(`--set LARP_SET_FOV_FIRST_ON_FOOT=${settings.fov_first_on_foot}`);
      }
      if (settings.fov_first_vehicle != null && !hasActiveExtraVar("LARP_SET_FOV_FIRST_VEHICLE")) {
        parts.push(`--set LARP_SET_FOV_FIRST_VEHICLE=${settings.fov_first_vehicle}`);
      }
    }
    if (settings.dred_mode !== "off") {
      parts.push(
        isV2Build
          ? `--set ${prefix}D3D12_DRED=${settings.dred_mode} --set LARP_D3D12_DRED=1`
          : `--set ${prefix}D3D12_DRED=${settings.dred_mode}`
      );
    }
    if (settings.log_level !== "info") {
      parts.push(
        isV2Build
          ? `--set ${prefix}LOG=${settings.log_level} --set LARP_LOG=${settings.log_level}`
          : `--set ${prefix}LOG=${settings.log_level}`
      );
    }
    if (settings.gpu_adapter) {
      parts.push(
        isV2Build
          ? `--set ${prefix}ADAPTER="${settings.gpu_adapter}" --set LARP_ADAPTER="${settings.gpu_adapter}"`
          : `--set ${prefix}ADAPTER="${settings.gpu_adapter}"`
      );
    }
    if (settings.skip_intro) {
      parts.push(
        isV2Build
          ? `--set LARP_SKIP_INTRO=1`
          : `--set ${prefix}SKIP_BINK=1`
      );
    }
    if (isV2Build && settings.mouse_keyboard) {
      parts.push("--set LARP_CONTROLS=mnk --set LARP_PROMPTS=keys");
      if (settings.keyboard_driving) {
        parts.push("--set LARP_KEYBOARD_DRIVING=1");
      }
    }
    if (settings.cache_dir) {
      parts.push(
        `--set VICTORY_CACHE_DIR="${settings.cache_dir}" --set LARP_CACHE_DIR="${settings.cache_dir}"`
      );
    }
    if (settings.data_dir) {
      parts.push(
        `--set VICTORY_DATA_DIR="${settings.data_dir}" --set LARP_DATA_DIR="${settings.data_dir}"`
      );
    }
    for (const v of settings.extra_vars) {
      if (v.enabled && v.key.trim() && v.value.trim()) {
        parts.push(`--set ${v.key.trim()}=${v.value.trim()}`);
      }
    }
    return parts.join(" ");
  })();

  const isBuiltinProfile = (id: string) =>
    id === "default" ||
    id === "safe-8gb-16gb" ||
    id === "portwatch-lab" ||
    id === "portwatch-lab-rt";
  const isSafe8GbProfile = activeProfileId === "safe-8gb-16gb";
  const isCustomProfile = !isBuiltinProfile(activeProfileId);
  const customProfiles = profiles.filter((p) => !isBuiltinProfile(p.id));
  const activeProfile = profiles.find((p) => p.id === activeProfileId) ?? null;
  const isPortWatchRt = activeProfileId === "portwatch-lab-rt";
  const settingsDifferFromActiveProfile = activeProfile
    ? isPortWatchLab
      ? JSON.stringify({ ...activeProfile.settings, fullscreen: settings.fullscreen }) !==
        JSON.stringify(settings)
      : JSON.stringify(activeProfile.settings) !== JSON.stringify(settings)
    : false;
  const effectiveUpdateTargetId = customProfiles.some((p) => p.id === updateTargetId)
    ? updateTargetId
    : customProfiles[0]?.id ?? "";

  const isPortWatchCompliant =
    settings.console_profile === "series-x" &&
    settings.resolution === "4k" &&
    ((settings.upscaler === "dlss" && settings.dlss_mode === "quality") ||
      settings.upscaler === "fsr") &&
    settings.frame_gen === "off" &&
    !settings.frame_gen_ready &&
    settings.fps_limit >= 1000 &&
    settings.stats_overlay &&
    settings.dred_mode === "off" &&
    (isPortWatchRt ? effectiveRtMode !== "off" : effectiveRtMode === "off");

  const profileQuickSummary = (() => {
    const consolePart = settings.console_profile === "series-s" ? "Series S" : "Series X";
    const resPart =
      settings.console_profile === "series-s"
        ? settings.series_s_res === "native"
          ? "Native"
          : `${settings.series_s_res}p`
        : settings.resolution === "native"
        ? "Native"
        : settings.resolution === "4k"
        ? "4K"
        : settings.resolution === "1080to1440"
        ? "1080p->1440p"
        : `${settings.resolution}p`;
    const upscalerPart =
      settings.upscaler === "dlss"
        ? `DLSS ${settings.dlss_mode.replace(/-/g, " ").replace(/\b\w/g, (c) => c.toUpperCase())}`
        : settings.upscaler === "fsr"
        ? "FSR"
        : "No Upscaler";
    const rtPart =
      effectiveRtMode === "hw"
        ? "Hardware RT"
        : effectiveRtMode === "sw"
        ? "Software RT"
        : "RT Off";
    return `${consolePart} · ${resPart} · ${upscalerPart} · ${rtPart}`;
  })();

  return (
    <div className="view-pad">
      <div className="view-head">
        <div>
          <h1 className="view-title">Settings</h1>
          <p className="view-sub">{recommendation.headline}</p>
        </div>
        <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-end", gap: 4 }}>
          <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
            <select
              aria-label="Active profile"
              className="select"
              value={activeProfileId}
              onChange={(e) => {
                setEditingProfile(false);
                onSelectProfile(e.target.value);
              }}
            >
              {profiles.map((p) => (
                <option key={p.id} value={p.id}>
                  Profile: {p.name}
                </option>
              ))}
            </select>
            {isCustomProfile && (
              <button
                type="button"
                className="btn"
                onClick={() => {
                  setAddingProfile(false);
                  setEditProfileName(activeProfile?.name ?? "");
                  setEditingProfile((v) => !v);
                }}
                title="Changes auto-save to this custom profile — click to rename or save explicitly"
              >
                <Save size={13} />
                <span>Update Profile</span>
              </button>
            )}
            <button
              type="button"
              className="btn"
              onClick={() => {
                setEditingProfile(false);
                setAddingProfile((v) => !v);
              }}
            >
              New Profile
            </button>
            {isCustomProfile && (
              <button
                type="button"
                className="icon-btn"
                onClick={() => {
                  setEditingProfile(false);
                  onDeleteProfile(activeProfileId);
                }}
                title="Delete active profile"
              >
                <Trash2 size={14} />
              </button>
            )}
            <button type="button" className="btn" onClick={onResetRecommended}>
              {isPortWatchLab ? "Restore Lab Specs" : "Reset Auto"}
            </button>
          </div>
          <span
            className="mono"
            style={{ fontSize: 11.5, color: "var(--text-muted)" }}
            title="Active profile summary"
          >
            {profileQuickSummary}
          </span>
        </div>
      </div>

      {/* Launcher <-> In-game F10 Settings Clarity (KittyCat Rev 2 §1.5) */}
      <div
        className="notice-strip"
        role="note"
        style={{ fontSize: 12, color: "var(--text-secondary)", padding: "7px 12px" }}
      >
        <span>
          {supportsF10Sync
            ? "These settings apply at launch, and changes you make in-game (F1 / F10) sync back here automatically on exit."
            : "These settings apply at launch and override the graphics options inside the game."}
        </span>
      </div>

      {!isCustomProfile && settingsDifferFromActiveProfile && (
        <div
          className="notice-strip warn"
          style={{ flexWrap: "wrap", justifyContent: "space-between", gap: 8 }}
        >
          <span style={{ fontSize: 12 }}>
            Built-in profile <strong>{activeProfile?.name}</strong> cannot be overwritten — your
            tweaks apply to this session only.
          </span>
          <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
            {customProfiles.length > 0 && (
              <>
                <select
                  aria-label="Custom profile to update"
                  className="select"
                  style={{ height: 26, fontSize: 11.5 }}
                  value={effectiveUpdateTargetId}
                  onChange={(e) => setUpdateTargetId(e.target.value)}
                >
                  {customProfiles.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ height: 26, padding: "0 9px", fontSize: 11.5 }}
                  onClick={() => {
                    if (effectiveUpdateTargetId) {
                      onUpdateProfile(effectiveUpdateTargetId, null);
                    }
                  }}
                >
                  <Save size={12} />
                  <span>Update Profile</span>
                </button>
              </>
            )}
            <button
              type="button"
              className="btn"
              style={{ height: 26, padding: "0 9px", fontSize: 11.5 }}
              onClick={() => setAddingProfile(true)}
            >
              Save as New
            </button>
            <button
              type="button"
              className="btn btn-ghost"
              style={{ height: 26, padding: "0 9px", fontSize: 11.5 }}
              onClick={() => onSelectProfile(activeProfileId)}
            >
              Revert
            </button>
          </div>
        </div>
      )}

      {editingProfile && isCustomProfile && (
        <div className="notice-strip">
          <input
            type="text"
            className="input"
            style={{ flex: 1 }}
            placeholder="Custom profile name..."
            value={editProfileName}
            onChange={(e) => setEditProfileName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && editProfileName.trim()) {
                onUpdateProfile(activeProfileId, editProfileName.trim());
                setEditingProfile(false);
              }
            }}
          />
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => {
              onUpdateProfile(activeProfileId, editProfileName.trim() || null);
              setEditingProfile(false);
            }}
          >
            Save Changes
          </button>
          <button type="button" className="btn btn-ghost" onClick={() => setEditingProfile(false)}>
            Cancel
          </button>
        </div>
      )}

      {isSafe8GbProfile && (() => {
        const expectedExe = activeBuildExeName?.trim() || "MiniXS.exe";
        const isSafeNv1024Applied = Boolean(
          nvShaderHeapAppliedExe &&
            nvShaderHeapAppliedExe.trim().toLowerCase() === expectedExe.toLowerCase() &&
            nvShaderHeapAppliedMb === 1024
        );
        return (
          <div
            className="notice-strip"
            style={{ justifyContent: "space-between", gap: 10, flexWrap: "wrap" }}
          >
            <div style={{ display: "flex", flexDirection: "column", gap: 3, flex: 1, minWidth: 260 }}>
              <strong>8 GB VRAM / 16 GB RAM Safe Profile Active</strong>
              <span style={{ color: "var(--text-secondary)", fontSize: 12 }}>
                Tuned for 8 GB VRAM + 16 GB RAM rigs: Series S (1080p) &middot;{" "}
                {selectedGpu.supports_dlss ? "DLSS Quality" : "FSR Quality"} &middot; RT Off &middot;{" "}
                Frame Gen Off &middot;{" "}
                {settings.stream_budget_mb ? (
                  <span className="mono">--stream-budget {settings.stream_budget_mb}</span>
                ) : (
                  <span>Auto Stream Budget (DXGI Smart Memory)</span>
                )}
                .
                {isWindows && selectedGpu.vendor === "nvidia" && !isSafeNv1024Applied && (
                  <>
                    {" "}
                    On NVIDIA GPUs, also apply <span className="mono">nv-profile --mb 1024</span> once
                    so shader heap stays safely within 16 GB system RAM.
                  </>
                )}
              </span>
            </div>
            {isWindows && selectedGpu.vendor === "nvidia" && onApplySafeNvProfile && (
              isSafeNv1024Applied ? (
                <span className="lab-badge ok" style={{ flexShrink: 0 }}>
                  &#x2713; 1024 MB heap applied
                </span>
              ) : (
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ height: 27, padding: "0 11px", fontSize: 11.5, flexShrink: 0 }}
                  onClick={onApplySafeNvProfile}
                >
                  Apply nv-profile --mb 1024 (Admin)
                </button>
              )
            )}
          </div>
        );
      })()}

      {isPortWatchLab && (
        <div
          className={`notice-strip ${isPortWatchCompliant ? "" : "warn"}`}
          style={{ flexDirection: "column", alignItems: "flex-start", gap: 4 }}
        >
          <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", width: "100%", gap: 10 }}>
            <strong>
              {isPortWatchCompliant
                ? "PortWatch Lab Report Specs Active — 1440p → 4K (Render 2560×1440, Output 3840×2160)"
                : "Modified from PortWatch Lab Specs"}
            </strong>
            {!isPortWatchCompliant && (
              <button
                type="button"
                className="btn btn-primary"
                style={{ height: 24, padding: "0 9px", fontSize: 11.5 }}
                onClick={onResetRecommended}
              >
                Restore Exact Specs
              </button>
            )}
          </div>
          <span style={{ color: "var(--text-secondary)", fontSize: 12 }}>
            Locked to vanilla 1440p &rarr; 4K · Quality Upscaler (DLSS/FSR Quality) · Frame Generation Off · F3 FPS Overlay On · Uncapped FPS · DRED Off · No custom flags or driver upscaling (RSR/NIS).{" "}
            Windowed or Borderless Fullscreen can be toggled freely below (ideal for 21:9 / 32:9 ultrawide monitors).
          </span>
          <span style={{ color: "var(--text-primary)", fontSize: 12 }}>
            Custom settings &amp; mods are temporarily bypassed for clean Lab reports (
            <span className="mono">LARP_NO_MODS=1</span>) and automatically restored when you switch
            profiles.
          </span>
          <span style={{ color: "var(--text-muted)", fontSize: 11.5 }}>
            On a 1440p or 1080p display, MiniXS v2.1.0-rc.2+ captures true 3840&times;2160 backbuffer screenshots natively on F12 into your Screenshots folder.
          </span>
        </div>
      )}

      {addingProfile && (
        <div className="notice-strip" style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}>
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <input
              type="text"
              className="input"
              style={{ flex: 1 }}
              placeholder="Name for new profile (copies current settings)..."
              value={profileName}
              onChange={(e) => setProfileName(e.target.value)}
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
              Save New
            </button>
            <button type="button" className="btn btn-ghost" onClick={() => setAddingProfile(false)}>
              Cancel
            </button>
          </div>
          {customProfiles.length > 0 && (
            <div style={{ display: "flex", gap: 8, alignItems: "center", fontSize: 12, color: "var(--text-secondary)" }}>
              <span>Or update an existing custom profile:</span>
              <select
                aria-label="Existing custom profile to overwrite"
                className="select"
                style={{ height: 26, fontSize: 12 }}
                value={effectiveUpdateTargetId}
                onChange={(e) => setUpdateTargetId(e.target.value)}
              >
                {customProfiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
              <button
                type="button"
                className="btn"
                style={{ height: 26, padding: "0 10px", fontSize: 12 }}
                onClick={() => {
                  if (!effectiveUpdateTargetId) return;
                  onUpdateProfile(effectiveUpdateTargetId, null);
                  setAddingProfile(false);
                }}
              >
                Update Existing
              </button>
            </div>
          )}
        </div>
      )}

      {linuxRunnerSection}

      {/* Core Graphics */}
      <section className="section-block">
        <h2 className="section-heading">Core Graphics</h2>

        <MemoryBudgetBar
          settings={settings}
          hardware={hardware}
          isWindows={isWindows}
          variant="settings"
          onApplySeriesS1080={
            !isPortWatchLab
              ? () => patch({ console_profile: "series-s", series_s_res: "1080" })
              : undefined
          }
        />

        <div className="flat-list">
          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Console Profile</span>
              <span className="flat-row-sub">
                Series S is recommended for 6&ndash;8 GB cards; Series X works best on 10&ndash;12+ GB cards.
              </span>
            </div>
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

          {settings.console_profile === "series-x" ? (
            <div className="flat-row">
              <div className="flat-row-main">
                <span className="flat-row-title">Output Resolution</span>
                <span className="flat-row-sub">
                  {isV2Build
                    ? "Native / Desktop omits --res (leaves LARP_RESOLUTION unset) so 21:9 and 32:9 ultrawide monitors keep native aspect ratio without 16:9 stretching."
                    : "Native 1440p, 1080p upscaled to 1440p, or stock 4K."}
                </span>
              </div>
              <select
                className="select"
                value={settings.resolution}
                onChange={(e) => patch({ resolution: e.target.value })}
              >
                <option value="native">
                  {isV2Build
                    ? "Native / Desktop (Ultrawide safe)"
                    : "Native / Desktop (1440p on v1)"}
                </option>
                <option value="1080to1440">1080p -&gt; 1440p (16:9)</option>
                <option value="1440">1440p (2560x1440, 16:9)</option>
                <option value="4k">4K (3840x2160, 16:9)</option>
              </select>
            </div>
          ) : (
            <div className="flat-row">
              <div className="flat-row-main">
                <span className="flat-row-title">
                  {isV2Build ? "Series S Resolution" : "Series S Scene Height"}
                </span>
                <span className="flat-row-sub">
                  {isV2Build
                    ? "Choose Native / Desktop for ultrawide (omits --res), or 1080p / 900p / 720p."
                    : "Paired with DLSS mode when DLSS is enabled."}
                </span>
              </div>
              <select
                className="select"
                value={settings.series_s_res}
                onChange={(e) => patch({ series_s_res: e.target.value })}
              >
                {isV2Build && (
                  <option value="native">Native / Desktop (Ultrawide safe)</option>
                )}
                <option value="1080">{isV2Build ? "1080p" : "1080p (DLAA)"}</option>
                <option value="900">900p</option>
                <option value="720">{isV2Build ? "720p" : "720p (Quality)"}</option>
                {(!isV2Build || settings.series_s_res === "626") && (
                  <option value="626">
                    {isV2Build ? "626p (v1 only -> 720p)" : "626p (Balanced)"}
                  </option>
                )}
                {(!isV2Build || settings.series_s_res === "540") && (
                  <option value="540">
                    {isV2Build ? "540p (v1 only -> 720p)" : "540p (Performance)"}
                  </option>
                )}
              </select>
            </div>
          )}

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Upscaler</span>
              <span className="flat-row-sub">
                {selectedGpu.supports_dlss
                  ? "NVIDIA DLSS supported on this GPU."
                  : "Built-in / FSR upscaling recommended on non-RTX GPUs."}
              </span>
            </div>
            <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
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
                  className="select"
                  value={settings.dlss_mode === "off" ? "quality" : settings.dlss_mode}
                  onChange={(e) => patch({ dlss_mode: e.target.value })}
                >
                  <option value="dlaa">DLAA</option>
                  <option value="ultra-quality">Ultra Quality</option>
                  <option value="quality">Quality</option>
                  <option value="balanced">Balanced</option>
                  <option value="performance">Performance</option>
                  <option value="ultra-performance">Ultra Performance</option>
                </select>
              )}
            </div>
          </div>

          <div className="flat-row" style={{ alignItems: "flex-start" }}>
            <div className="flat-row-main">
              <span className="flat-row-title">Frame Generation</span>
              <span className="flat-row-sub">
                Uses ~1.5-2 GB extra VRAM. Auto picks DLSS FG (RTX 40/50) or FSR 3; XeSS (XeFG) supports 2x–4x cross-vendor on MiniXS v2.1.1-rc.4+.
              </span>
              {settings.frame_gen_type === "xess" && !versionSupportsXessFg(activeBuildVersion) && (
                <span
                  className="flat-row-sub"
                  style={{ marginTop: 4, color: "var(--warn)" }}
                >
                  Intel XeSS Frame Generation requires MiniXS{" "}
                  <span className="mono">v2.1.1-rc.4</span> or newer (active build:{" "}
                  <span className="mono">{activeBuildVersion ?? "unknown"}</span>). Switch Backend
                  to Auto / DLSS / FSR 3, or update to the latest beta build.
                </span>
              )}
              {settings.frame_gen_type === "xess" &&
                versionSupportsXessFg(activeBuildVersion) &&
                (xessFgInstalled ? (
                  <span
                    className="flat-row-sub"
                    style={{ marginTop: 4, color: "var(--ok)" }}
                  >
                    Intel XeSS SDK 3.0 ready (<span className="mono">libxess_fg.dll</span> +{" "}
                    <span className="mono">libxell.dll</span> verified).
                  </span>
                ) : (
                  <span
                    className="flat-row-sub"
                    style={{ marginTop: 4, color: "var(--warn)" }}
                  >
                    XeSS SDK 3.0 DLLs not detected — drop{" "}
                    <span className="mono">libxess_fg.dll</span> and{" "}
                    <span className="mono">libxell.dll</span> into{" "}
                    <span className="mono">
                      {xessFgExpectedDir ?? "<MiniXS.exe folder>\\xess"}
                    </span>{" "}
                    (or set <span className="mono">LARP_XESS_PATH</span> in Custom Env Vars).
                  </span>
                ))}
              {settings.frame_gen_type === "xess" &&
                versionSupportsXessFg(activeBuildVersion) &&
                selectedGpu.vendor !== "nvidia" &&
                (!pcHostUpscalerInstalled ||
                  (settings.frame_gen !== "off" && settings.upscaler === "off")) && (
                  <div
                    style={{
                      marginTop: 6,
                      display: "flex",
                      flexDirection: "column",
                      alignItems: "flex-start",
                      gap: 6,
                    }}
                  >
                    <span className="flat-row-sub" style={{ color: "var(--warn)" }}>
                      {settings.frame_gen !== "off" && settings.upscaler === "off"
                        ? "AMD / Intel XeSS FG note: XeSS FG stays at 0 generated frames (without inputs) when Upscaler is Off — enable Upscaler: FSR so MiniXS can capture depth & motion vectors."
                        : "AMD / Intel XeSS FG needs the AMD FidelityFX PC upscaler DLLs so MiniXS can capture depth & motion vectors (auto-discovered from %LOCALAPPDATA%\\victory\\amd-fidelityfx with zero manual env vars)."}
                    </span>
                    {!pcHostUpscalerInstalled && onInstallFsrSdk && (
                      <button
                        type="button"
                        className="btn btn-primary"
                        style={{ height: 26, padding: "0 10px", fontSize: 11.5 }}
                        disabled={installingFsrSdk}
                        onClick={onInstallFsrSdk}
                      >
                        {installingFsrSdk ? "Installing..." : "Install AMD FidelityFX SDK"}
                      </button>
                    )}
                  </div>
                )}
            </div>
            <div style={{ display: "flex", gap: 8, flexShrink: 0 }}>
              <select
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
                className="select"
                value={settings.frame_gen_type}
                onChange={(e) => patch({ frame_gen_type: e.target.value })}
              >
                <option value="auto">Backend: Auto</option>
                <option value="dlss">Backend: DLSS</option>
                <option value="fsr">Backend: FSR 3</option>
                <option
                  value="xess"
                  disabled={
                    !versionSupportsXessFg(activeBuildVersion) &&
                    settings.frame_gen_type !== "xess"
                  }
                >
                  Backend: XeSS (XeFG)
                  {!versionSupportsXessFg(activeBuildVersion) ? " (v2.1.1-rc.4+)" : ""}
                </option>
              </select>
            </div>
          </div>

          {isV2Build && selectedGpu.vendor === "nvidia" && (
            <div className="flat-row" style={{ alignItems: "flex-start" }}>
              <div className="flat-row-main">
                <span className="flat-row-title">MFG Unlocker (RTX 20 / 30 / 40)</span>
                <span className="flat-row-sub">
                  Unlocks NVIDIA Streamline Multi-Frame Generation (2x&ndash;4x) on RTX 20/30/40
                  cards (<span className="mono">LARP_MFG_UNLOCKER=1</span>,{" "}
                  <span className="mono">LARP_FG_BACKEND=streamline</span>). Preserves{" "}
                  <span className="mono">--fg-type dlss</span> on RTX 20/30.
                </span>
                {mfgUnlockerInstalled && dlssSdkInstalled ? (
                  <span className="flat-row-sub" style={{ marginTop: 4, color: "var(--ok)" }}>
                    Ready: <span className="mono">MFGUnlocker.dll</span> +{" "}
                    <span className="mono">sl.interposer.dll</span> verified.
                  </span>
                ) : (
                  <div
                    style={{
                      marginTop: 6,
                      display: "flex",
                      flexDirection: "column",
                      alignItems: "flex-start",
                      gap: 6,
                    }}
                  >
                    <span className="flat-row-sub" style={{ color: "var(--warn)" }}>
                      {!mfgUnlockerInstalled && !dlssSdkInstalled
                        ? "Missing MFGUnlocker.dll (%LOCALAPPDATA%\\victory\\mfg-unlocker) and NVIDIA Streamline SDK (sl.interposer.dll)."
                        : !mfgUnlockerInstalled
                        ? "MFGUnlocker.dll not detected in %LOCALAPPDATA%\\victory\\mfg-unlocker."
                        : "NVIDIA Streamline SDK (sl.interposer.dll) not detected in %LOCALAPPDATA%\\victory\\nvidia-sdk."}
                    </span>
                    <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                      {!mfgUnlockerInstalled && onInstallMfg && (
                        <button
                          type="button"
                          className="btn btn-primary"
                          style={{ height: 26, padding: "0 10px", fontSize: 11.5 }}
                          disabled={installingFsrSdk}
                          onClick={onInstallMfg}
                        >
                          Install MFG (get-mfg)
                        </button>
                      )}
                      {!dlssSdkInstalled && onInstallDlssSdk && (
                        <button
                          type="button"
                          className="btn btn-primary"
                          style={{ height: 26, padding: "0 10px", fontSize: 11.5 }}
                          disabled={installingFsrSdk}
                          onClick={onInstallDlssSdk}
                        >
                          Install DLSS SDK (get-dlss)
                        </button>
                      )}
                      {onOpenSetupTab && (
                        <button
                          type="button"
                          className="btn btn-ghost"
                          style={{ height: 26, padding: "0 8px", fontSize: 11.5 }}
                          onClick={onOpenSetupTab}
                        >
                          Open Setup
                        </button>
                      )}
                    </div>
                  </div>
                )}
              </div>
              <label className="switch">
                <input
                  type="checkbox"
                  checked={Boolean(settings.mfg_unlocker)}
                  onChange={(e) => {
                    const enabled = e.target.checked;
                    patch({
                      mfg_unlocker: enabled,
                      ...(enabled ? { dlss_fg_backend: "streamline" } : {}),
                    });
                  }}
                />
                <span className="switch-track"><span className="switch-thumb" /></span>
              </label>
            </div>
          )}

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Ray Tracing</span>
              <span className="flat-row-sub">
                {isV2Build
                  ? effectiveRtMode === "hw"
                    ? "Hardware RT (DXR 1.1) — recommended default on MiniXS v2.0 (~270 MB VRAM, 30+ fps on 8 GB RTX). Required for RTGI indirect lighting in interiors and at night."
                    : effectiveRtMode === "sw"
                    ? "Software RT is v1-only — switch to Hardware RT (DXR 1.1) on MiniXS v2.0, otherwise night and interiors will be pitch black without RTGI."
                    : "Ray Tracing Off (LARP_HW_RT=0) — Warning: MiniXS v2.0 relies on Hardware RTGI for indirect lighting, so night and interiors will appear very dark / pitch black."
                  : effectiveRtMode === "hw"
                  ? "Hardware RT (DXR 1.1) — uses dedicated RT cores (RTX / RDNA 2+ / Arc; requires v2026.12.03.08+)."
                  : effectiveRtMode === "sw"
                  ? "Software RT — compute BVH ray-traced lighting (works on all GPUs; heavier GPU load)."
                  : supportsDxr11 && versionSupportsHwRt
                  ? "Ray-traced lighting. Hardware RT (DXR 1.1) is recommended on your GPU when turning RT on."
                  : supportsDxr11
                  ? "Ray-traced lighting. Update to v2026.12.03.08+ or v2.0 to use Hardware RT (DXR 1.1)."
                  : "Ray-traced lighting (Hardware RT requires NVIDIA RTX, AMD RDNA 2+, or Intel Arc)."}
              </span>
            </div>
            <div className="seg">
              <button
                type="button"
                className={
                  effectiveRtMode === "off" || (isV2Build && effectiveRtMode === "sw")
                    ? "active"
                    : ""
                }
                onClick={() => patch({ ray_tracing: false, ray_tracing_mode: "off" })}
                title={
                  isV2Build
                    ? "Warning: MiniXS v2.0 relies on Hardware RTGI for indirect lighting — disabling RT (LARP_HW_RT=0) makes night and interiors very dark / pitch black."
                    : "Disable Ray Tracing (VICTORY_HW_RT=0)"
                }
              >
                Off
              </button>
              {!isV2Build && (
                <button
                  type="button"
                  className={effectiveRtMode === "sw" ? "active" : ""}
                  onClick={() => patch({ ray_tracing: true, ray_tracing_mode: "sw" })}
                  title="Software RT (v1 only: VICTORY_BVH_BUILDER=1, VICTORY_RAYS=1)"
                >
                  Software RT
                </button>
              )}
              <button
                type="button"
                className={effectiveRtMode === "hw" ? "active" : ""}
                disabled={!supportsDxr11}
                onClick={() => patch({ ray_tracing: true, ray_tracing_mode: "hw" })}
                title={
                  supportsDxr11
                    ? isV2Build
                      ? "Hardware RT DXR 1.1 (VICTORY_HW_RT=1, LARP_HW_RT=1 — recommended default on MiniXS v2.0)"
                      : "Hardware RT DXR 1.1 (VICTORY_HW_RT=1, VICTORY_RAYS=1 — v2026.12.03.08+)"
                    : "Requires NVIDIA RTX, AMD RDNA 2+ (RX 6000+), or Intel Arc GPU"
                }
              >
                Hardware RT (DXR 1.1)
              </button>
            </div>
          </div>
        </div>
      </section>

      {/* Display & Input */}
      <section className="section-block">
        <h2 className="section-heading">Display &amp; Input</h2>
        <div className="flat-list">
          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Fullscreen</span>
              <span className="flat-row-sub">
                {isPortWatchLab
                  ? "Launch in borderless fullscreen instead of windowed mode. Unlocked on PortWatch Lab presets — use Windowed on 21:9 / 32:9 ultrawide monitors to avoid 16:9 stretching."
                  : "Launch in fullscreen instead of windowed mode."}
              </span>
            </div>
            <label className="switch">
              <input
                type="checkbox"
                checked={settings.fullscreen}
                onChange={(e) => patch({ fullscreen: e.target.checked })}
              />
              <span className="switch-track"><span className="switch-thumb" /></span>
            </label>
          </div>

          {isV2Build && (
            <div className="flat-row">
              <div className="flat-row-main">
                <span className="flat-row-title">HDR Output (LARP_HDR=1)</span>
                <span className="flat-row-sub">
                  Enables HDR10 output on HDR-capable displays with Windows HDR turned on (MiniXS v2.0+).
                </span>
              </div>
              <label className="switch">
                <input
                  type="checkbox"
                  checked={Boolean(settings.hdr)}
                  onChange={(e) => patch({ hdr: e.target.checked })}
                />
                <span className="switch-track"><span className="switch-thumb" /></span>
              </label>
            </div>
          )}

          {isV2Build ? (
            <div className="flat-row">
              <div className="flat-row-main">
                <span
                  className="flat-row-title"
                  style={{ display: "inline-flex", alignItems: "center", gap: 7 }}
                >
                  <span>Performance Overlay (F3)</span>
                  {!supportsV212 && <span className="muted-pill">Mini &amp; corner · v2.1.2+</span>}
                </span>
                <span className="flat-row-sub">
                  {supportsV212 ? (
                    "Show FPS, frame time, and VRAM on launch (Full or compact Mini mode + corner)."
                  ) : (
                    <>
                      Show FPS, frame time, and VRAM on launch. Compact Mini mode &amp; corner
                      placement require MiniXS <span className="mono">v2.1.2+</span> (active build:{" "}
                      <span className="mono">{activeBuildVersion ?? "unknown"}</span>).
                    </>
                  )}
                </span>
              </div>
              <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <div className="seg">
                  {(
                    [
                      { id: "off", label: "Off" },
                      { id: "full", label: "Full" },
                      { id: "mini", label: "Mini" },
                    ] as const
                  ).map((opt) => {
                    const miniLocked = opt.id === "mini" && !supportsV212;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        disabled={miniLocked}
                        title={miniLocked ? "Requires MiniXS v2.1.2+" : undefined}
                        className={
                          (
                            !supportsV212 && effectiveOverlayMode === "mini"
                              ? opt.id === "full"
                              : effectiveOverlayMode === opt.id
                          )
                            ? "active"
                            : ""
                        }
                        onClick={() =>
                          patch({
                            overlay_mode: opt.id,
                            stats_overlay: opt.id !== "off",
                          })
                        }
                      >
                        {opt.label}
                      </button>
                    );
                  })}
                </div>
                {effectiveOverlayMode !== "off" && (
                  <select
                    aria-label="Performance overlay corner"
                    className="select"
                    disabled={!supportsV212}
                    title={!supportsV212 ? "Requires MiniXS v2.1.2+" : undefined}
                    value={effectiveOverlayCorner}
                    onChange={(e) => patch({ overlay_corner: e.target.value })}
                  >
                    <option value="tl">Top-Left</option>
                    <option value="tr">Top-Right</option>
                    <option value="bl">Bottom-Left</option>
                    <option value="br">Bottom-Right</option>
                  </select>
                )}
              </div>
            </div>
          ) : (
            <div className="flat-row">
              <div className="flat-row-main">
                <span className="flat-row-title">F3 Stats Overlay on Startup</span>
                <span className="flat-row-sub">Show FPS, frame time, and VRAM immediately on launch.</span>
              </div>
              <label className="switch">
                <input
                  type="checkbox"
                  checked={settings.stats_overlay}
                  onChange={(e) =>
                    patch({
                      stats_overlay: e.target.checked,
                      overlay_mode: e.target.checked ? "full" : "off",
                    })
                  }
                />
                <span className="switch-track"><span className="switch-thumb" /></span>
              </label>
            </div>
          )}

          {isV2Build && (
            <div className="flat-row">
              <div className="flat-row-main">
                <span
                  className="flat-row-title"
                  style={{ display: "inline-flex", alignItems: "center", gap: 7 }}
                >
                  <span>Hide Mouse Cursor on Gamepad</span>
                  <span className="muted-pill">v2.1.2+</span>
                </span>
                <span className="flat-row-sub">
                  Auto-hides the OS mouse cursor on controller input (MiniXS v2.1.2+ default;
                  turning off sets <span className="mono">LARP_GAMEPAD_HIDE_CURSOR=0</span>).
                  {!supportsV212 && (
                    <>
                      {" "}
                      Requires MiniXS <span className="mono">v2.1.2+</span> (not emitted on{" "}
                      <span className="mono">{activeBuildVersion ?? "current build"}</span>).
                    </>
                  )}
                </span>
              </div>
              <label
                className="switch"
                title={!supportsV212 ? "Requires MiniXS v2.1.2+" : undefined}
              >
                <input
                  type="checkbox"
                  disabled={!supportsV212}
                  checked={gamepadHideCursor}
                  onChange={(e) => patch({ gamepad_hide_cursor: e.target.checked })}
                />
                <span className="switch-track"><span className="switch-thumb" /></span>
              </label>
            </div>
          )}

          {isV2Build && (
            <div
              className="flat-row"
              title="Fixes stuck weather progression and seasonal schedule desyncs."
            >
              <div className="flat-row-main">
                <span className="flat-row-title" style={{ display: "inline-flex", alignItems: "center", gap: 7 }}>
                  <span>Dynamic Weather Fix</span>
                  <span className="muted-pill">Experimental · v2.1.2+</span>
                </span>
                <span className="flat-row-sub">
                  Fixes stuck weather progression and seasonal schedule desyncs (no external
                  weatherfix.dll needed) (<span className="mono">LARP_WEATHER_FIX=1</span>).
                  {!supportsV212 && (
                    <>
                      {" "}
                      Requires MiniXS <span className="mono">v2.1.2+</span> (not emitted on{" "}
                      <span className="mono">{activeBuildVersion ?? "current build"}</span>).
                    </>
                  )}
                </span>
              </div>
              <label
                className="switch"
                title={
                  !supportsV212
                    ? "Requires MiniXS v2.1.2+"
                    : "Fixes stuck weather progression and seasonal schedule desyncs."
                }
              >
                <input
                  type="checkbox"
                  disabled={!supportsV212}
                  checked={Boolean(settings.weather_fix)}
                  onChange={(e) => patch({ weather_fix: e.target.checked })}
                />
                <span className="switch-track"><span className="switch-thumb" /></span>
              </label>
            </div>
          )}

          {isV2Build && (
            <div
              style={{
                borderTop: "1px solid var(--border-subtle)",
                paddingTop: 8,
                marginTop: 4,
              }}
            >
              <button
                type="button"
                onClick={() => setAdvancedGraphicsOpen((v) => !v)}
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  width: "100%",
                  background: "transparent",
                  border: "none",
                  padding: "6px 2px",
                  color: "var(--text-primary)",
                  fontSize: 12.5,
                  fontWeight: 600,
                  cursor: "pointer",
                }}
              >
                <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                  {advancedGraphicsOpen ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
                  <span>Advanced Graphics</span>
                </span>
                <span
                  className="mono"
                  style={{ fontSize: 11.5, color: "var(--text-muted)", fontWeight: 400 }}
                >
                  {advancedGraphicsCustomizedCount > 0
                    ? `${advancedGraphicsCustomizedCount} customized`
                    : "Defaults"}
                </span>
              </button>

              {advancedGraphicsOpen && (
                <div className="flat-list" style={{ paddingLeft: 6, marginTop: 4 }}>
                  <div className="flat-row">
                    <div className="flat-row-main">
                      <span className="flat-row-title">DLSS Frame Gen Backend</span>
                      <span className="flat-row-sub">
                        Auto uses Streamline when MFG Unlocker is enabled, NGX otherwise (
                        <span className="mono">LARP_FG_BACKEND</span>).
                      </span>
                    </div>
                    <select
                      aria-label="DLSS Frame Gen Backend"
                      className="select"
                      value={settings.mfg_unlocker ? "streamline" : effectiveDlssFgBackend}
                      disabled={Boolean(settings.mfg_unlocker)}
                      title={
                        settings.mfg_unlocker
                          ? "MFG Unlocker automatically uses Streamline"
                          : "Auto uses Streamline when MFG Unlocker is enabled, NGX otherwise."
                      }
                      onChange={(e) => patch({ dlss_fg_backend: e.target.value })}
                    >
                      <option value="auto">Auto</option>
                      <option value="ngx">NGX</option>
                      <option value="streamline">Streamline</option>
                    </select>
                  </div>

                  <div className="flat-row">
                    <div className="flat-row-main">
                      <span className="flat-row-title">FSR Upscaler Version</span>
                      <span className="flat-row-sub">
                        Pin a specific AMD FSR upscaler version or leave on Auto (
                        <span className="mono">LARP_FSR_VERSION</span>).
                      </span>
                    </div>
                    <select
                      aria-label="FSR Upscaler Version"
                      className="select"
                      value={effectiveFsrVersion}
                      onChange={(e) => patch({ fsr_version: e.target.value })}
                    >
                      <option value="auto">Auto (Newest)</option>
                      <option value="3.1">FSR 3.1</option>
                      <option value="4.0">FSR 4.0</option>
                    </select>
                  </div>

                  <div className="flat-row">
                    <div className="flat-row-main">
                      <span className="flat-row-title">FSR Frame Gen Version</span>
                      <span className="flat-row-sub">
                        Pin AMD FSR Frame Generation version or leave on Auto (
                        <span className="mono">LARP_FSR_FG_VERSION</span>).
                      </span>
                    </div>
                    <select
                      aria-label="FSR Frame Gen Version"
                      className="select"
                      value={effectiveFsrFgVersion}
                      onChange={(e) => patch({ fsr_fg_version: e.target.value })}
                    >
                      <option value="auto">Auto (3.1 on RX 9000)</option>
                      <option value="3.1">FSR 3.1</option>
                      <option value="4.0">FSR 4.0</option>
                    </select>
                  </div>

                  <div
                    className="flat-row"
                    title="Turn off on CPU-bound setups if pre-tick Reflex pacing causes combat spikes; keeps Reflex latency markers active."
                  >
                    <div className="flat-row-main">
                      <span className="flat-row-title">NVIDIA Reflex Sleep</span>
                      <span className="flat-row-sub">
                        Turn off on CPU-bound setups if pre-tick Reflex pacing causes combat spikes;
                        keeps Reflex latency markers active (off sets{" "}
                        <span className="mono">LARP_REFLEX_SLEEP=0</span>).
                      </span>
                    </div>
                    <label
                      className="switch"
                      title="Turn off on CPU-bound setups if pre-tick Reflex pacing causes combat spikes; keeps Reflex latency markers active."
                    >
                      <input
                        type="checkbox"
                        checked={reflexSleepEnabled}
                        onChange={(e) => patch({ reflex_sleep: e.target.checked })}
                      />
                      <span className="switch-track"><span className="switch-thumb" /></span>
                    </label>
                  </div>

                  {/* Camera Field of View Overrides (MiniXS v2.1.2-rc.7+, live-editable in F10) */}
                  {(
                    [
                      ["fov_third_on_foot", "FOV: 3rd-Person On Foot", "LARP_SET_FOV_THIRD_ON_FOOT"],
                      ["fov_third_vehicle", "FOV: 3rd-Person Vehicle", "LARP_SET_FOV_THIRD_VEHICLE"],
                      ["fov_first_on_foot", "FOV: 1st-Person On Foot", "LARP_SET_FOV_FIRST_ON_FOOT"],
                      ["fov_first_vehicle", "FOV: 1st-Person Vehicle", "LARP_SET_FOV_FIRST_VEHICLE"],
                    ] as const
                  ).map(([field, label, envName]) => {
                    const currentVal = settings[field] ?? null;
                    return (
                      <div key={field} className="flat-row">
                        <div className="flat-row-main">
                          <span className="flat-row-title" style={{ display: "inline-flex", alignItems: "center", gap: 7 }}>
                            <span>{label}</span>
                            <span className="muted-pill">v2.1.2-rc.7+</span>
                          </span>
                          <span className="flat-row-sub">
                            Camera field of view (80&ndash;120&deg; in steps of 5, synced with F10;{" "}
                            <span className="mono">{envName}</span>).
                          </span>
                        </div>
                        <select
                          aria-label={label}
                          className="select mono"
                          disabled={!supportsV212}
                          title={!supportsV212 ? "Requires MiniXS v2.1.2-rc.7+" : undefined}
                          value={currentVal == null ? "default" : String(currentVal)}
                          onChange={(e) =>
                            patch({
                              [field]: e.target.value === "default" ? null : Number(e.target.value),
                            })
                          }
                        >
                          <option value="default">Default</option>
                          {FOV_STEPS.map((deg) => (
                            <option key={deg} value={String(deg)}>
                              {deg}&deg;
                            </option>
                          ))}
                        </select>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Frame Rate Limit</span>
              <span className="flat-row-sub">Cap maximum FPS or leave uncapped for benchmarking.</span>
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

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Mouse &amp; Keyboard Input</span>
              <span className="flat-row-sub">
                {isV2Build ? (
                  <>
                    Enable for Mouse &amp; Keyboard controls with PC keyboard prompts (
                    <span className="mono">LARP_CONTROLS=mnk</span>,{" "}
                    <span className="mono">LARP_PROMPTS=keys</span>). Leave off for Auto mode so
                    controllers work out of the box.
                  </>
                ) : (
                  <>
                    Temporarily disables physical controllers until coexistence ships. Enable for
                    Keyboard + Mouse (<span className="mono">VICTORY_MNK=1</span>), or leave off for
                    controllers (synced to victory-settings.txt so in-game F1 toggles also work).
                  </>
                )}
              </span>
            </div>
            <label className="switch">
              <input
                type="checkbox"
                checked={settings.mouse_keyboard}
                onChange={(e) => patch({ mouse_keyboard: e.target.checked })}
              />
              <span className="switch-track"><span className="switch-thumb" /></span>
            </label>
          </div>

          {isV2Build && settings.mouse_keyboard && (
            <div className="flat-row">
              <div className="flat-row-main">
                <span className="flat-row-title">Keyboard Driving (W / S)</span>
                <span className="flat-row-sub">
                  Drive cars/boats with W / S (instead of mouse buttons) (
                  <span className="mono">LARP_KEYBOARD_DRIVING=1</span>).
                </span>
              </div>
              <label className="switch">
                <input
                  type="checkbox"
                  checked={Boolean(settings.keyboard_driving)}
                  onChange={(e) => patch({ keyboard_driving: e.target.checked })}
                />
                <span className="switch-track"><span className="switch-thumb" /></span>
              </label>
            </div>
          )}

          {isV2Build && (
            <ControlsKeybindsSection
              dataDirKey={settings.data_dir ?? defaultDataDir}
              onLayoutSynced={(layout) => patch({ keyboard_layout: layout })}
              onScrollZoomSynced={(enabled) => patch({ scroll_scope_zoom: enabled })}
            />
          )}

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Skip Intro Videos</span>
              <span className="flat-row-sub">Faster startup loop for repeated testing.</span>
            </div>
            <label className="switch">
              <input
                type="checkbox"
                checked={settings.skip_intro}
                onChange={(e) => patch({ skip_intro: e.target.checked })}
              />
              <span className="switch-track"><span className="switch-thumb" /></span>
            </label>
          </div>
        </div>
      </section>

      {/* Storage & Saves */}
      <section className="section-block">
        <h2 className="section-heading">Storage &amp; Saves</h2>
        <div className="flat-list">
          {onOpenSavesTab && (
            <div className="flat-row">
              <div className="flat-row-main">
                <span className="flat-row-title" style={{ display: "inline-flex", alignItems: "center", gap: 7 }}>
                  <Save size={14} strokeWidth={1.9} />
                  <span>Saves &amp; Local Backups</span>
                </span>
                <span className="flat-row-sub">
                  Open your saves folder, switch save profiles, or take 1-click backups in the dedicated
                  Saves tab.{" "}
                  {saveBackupsCount > 0
                    ? `(${saveBackupsCount} local backup${saveBackupsCount === 1 ? "" : "s"})`
                    : `(${settings.data_dir ?? defaultDataDir})`}
                </span>
              </div>
              <button
                type="button"
                className="btn"
                style={{ flexShrink: 0 }}
                onClick={onOpenSavesTab}
              >
                <span>Manage Saves</span>
                <ArrowRight size={13} />
              </button>
            </div>
          )}

          <div className="flat-row" style={{ alignItems: "flex-start" }}>
            <div className="flat-row-main">
              <span className="flat-row-title">
                Shader &amp; Pipeline Cache ({isV2Build ? "LARP_CACHE_DIR" : "VICTORY_CACHE_DIR"})
              </span>
              <span className="flat-row-sub">
                Clear this if textures look wrong or visuals glitch (causes a{" "}
                <strong className="shader-wait-accent">5&ndash;30 min</strong> recompile on next
                boot). Move to another drive if C: is low on space.
              </span>
              <span className="flat-row-sub mono" style={{ marginTop: 2 }}>
                {settings.cache_dir ?? `${effectiveDefaultCacheDir} (default)`}
              </span>
              {isV2Build && legacyCacheDir && (
                <div
                  style={{
                    marginTop: 6,
                    display: "flex",
                    alignItems: "center",
                    gap: 8,
                    flexWrap: "wrap",
                  }}
                >
                  <span className="flat-row-sub" style={{ margin: 0 }}>
                    <strong>Legacy cache:</strong> Older v1 / pre-migration files, safe to clear (
                    <span className="mono">{legacyCacheDir}</span>)
                  </span>
                  {onOpenCacheFolder && (
                    <button
                      type="button"
                      className="btn"
                      style={{ padding: "2px 8px", fontSize: 11 }}
                      onClick={() => onOpenCacheFolder(true)}
                    >
                      Open Legacy
                    </button>
                  )}
                  {onClearCacheFolder && (
                    <button
                      type="button"
                      className="btn"
                      style={{ padding: "2px 8px", fontSize: 11 }}
                      disabled={clearingCache}
                      onClick={() =>
                        setPendingClearCache({ legacy: true, path: legacyCacheDir })
                      }
                    >
                      Clear Legacy
                    </button>
                  )}
                </div>
              )}
            </div>
            <div style={{ display: "flex", gap: 6, alignItems: "center", flexShrink: 0, flexWrap: "wrap" }}>
              {onOpenCacheFolder && (
                <button
                  type="button"
                  className="btn"
                  onClick={() => onOpenCacheFolder(false)}
                  title={`Open ${settings.cache_dir ?? effectiveDefaultCacheDir}`}
                >
                  <FolderOpen size={13} />
                  <span>Open</span>
                </button>
              )}
              {onClearCacheFolder && (
                <button
                  type="button"
                  className="btn"
                  disabled={clearingCache}
                  onClick={() =>
                    setPendingClearCache({
                      legacy: false,
                      path: settings.cache_dir ?? effectiveDefaultCacheDir,
                    })
                  }
                  title="Clear shader and pipeline cache files"
                >
                  <Trash2 size={13} />
                  <span>Clear Cache</span>
                </button>
              )}
              <button type="button" className="btn" onClick={onPickCacheDir}>
                Browse...
              </button>
              {settings.cache_dir && (
                <button
                  type="button"
                  className="btn"
                  onClick={() => patch({ cache_dir: null })}
                  title={`Reset to ${effectiveDefaultCacheDir}`}
                >
                  Reset
                </button>
              )}
            </div>
          </div>
        </div>
      </section>

      {/* Compact shortcut to dedicated Mods tab */}
      {onOpenModsTab && (
        <section className="section-block">
          <h2 className="section-heading">Mods (MiniXS v2.1.0+)</h2>
          <div className="flat-list">
            <div className="flat-row">
              <div className="flat-row-main">
                <span className="flat-row-title" style={{ display: "inline-flex", alignItems: "center", gap: 7 }}>
                  <Puzzle size={14} strokeWidth={1.9} />
                  <span>Native Mod Manager</span>
                </span>
                <span className="flat-row-sub">
                  Add, toggle, or remove <span className="mono">.dll</span> /{" "}
                  <span className="mono">.asi</span> mods and manage <span className="mono">winmm.dll</span>{" "}
                  proxies in the dedicated Mods tab.{" "}
                  {totalModsCount > 0
                    ? `(${enabledModsCount} active of ${totalModsCount} installed)`
                    : "(No mods installed yet)"}
                </span>
              </div>
              <button
                type="button"
                className="btn"
                style={{ flexShrink: 0 }}
                onClick={onOpenModsTab}
              >
                <span>Manage Mods</span>
                <ArrowRight size={13} />
              </button>
            </div>
          </div>
        </section>
      )}

      {/* Diagnostics & Testing */}
      <section className="section-block">
        <h2 className="section-heading">Diagnostics &amp; Testing</h2>
        <div className="flat-list">
          {isWindows && (
          <div className="flat-row" style={{ alignItems: "flex-start" }}>
            <div className="flat-row-main">
              <span className="flat-row-title">Auto-Start PresentMon Once In-World (Silent ETW)</span>
              <span className="flat-row-sub">
                When silent ETW permission is enabled, automatically starts PresentMon after{" "}
                <span className="mono">draws/frame &ge; 500</span> is sustained for ~10s in-world so
                menu/loading frames are never recorded. Manual capture via{" "}
                <span className="mono">F9</span> or the <strong>Start Capture</strong> button on
                Play always works regardless of this toggle.
              </span>
              {presentMonStatus && !presentMonStatus.etw_ready && (
                <span className="flat-row-sub" style={{ marginTop: 4, color: "var(--warn)" }}>
                  Disabled until silent ETW (Performance Log Users) is enabled so PresentMon never
                  interrupts gameplay with a UAC prompt mid-game.
                </span>
              )}
              {presentMonStatus && (
                <span className="flat-row-sub" style={{ marginTop: 4 }}>
                  <span style={{ color: presentMonStatus.binary_path && presentMonStatus.etw_ready ? "var(--ok)" : "var(--text-muted)" }}>
                    {presentMonStatus.status_note}
                  </span>
                </span>
              )}
              {presentMonStatus && (!presentMonStatus.binary_path || !presentMonStatus.etw_ready) && (
                <div style={{ display: "flex", gap: 6, marginTop: 6, flexWrap: "wrap" }}>
                  {!presentMonStatus.binary_path && (
                    <button
                      type="button"
                      className="btn"
                      style={{ height: 26, padding: "0 10px", fontSize: 11.5 }}
                      disabled={installingPresentMon}
                      onClick={onInstallPresentMon}
                    >
                      {installingPresentMon ? "Downloading..." : "Install PresentMon (MIT)"}
                    </button>
                  )}
                  {!presentMonStatus.etw_ready && (
                    <button
                      type="button"
                      className="btn"
                      style={{ height: 26, padding: "0 10px", fontSize: 11.5 }}
                      onClick={onGrantPresentMonEtw}
                    >
                      Enable Silent ETW (Performance Log Users)
                    </button>
                  )}
                </div>
              )}
            </div>
            <label className="switch">
              <input
                type="checkbox"
                disabled={!presentMonStatus?.etw_ready}
                checked={Boolean(presentMonStatus?.etw_ready && settings.auto_capture_presentmon)}
                onChange={(e) => patch({ auto_capture_presentmon: e.target.checked })}
              />
              <span className="switch-track"><span className="switch-thumb" /></span>
            </label>
          </div>
          )}

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">D3D12 DRED Crash Breadcrumbs</span>
              <span className="flat-row-sub">
                Off by default. Light and Full are for GPU crash debugging only and hurt FPS.
              </span>
            </div>
            <div className="seg">
              {(["off", "light", "full"] as const).map((m) => (
                <button
                  key={m}
                  type="button"
                  className={settings.dred_mode === m ? "active" : ""}
                  title={
                    m === "off"
                      ? "Recommended for normal play and benchmarking (no driver overhead)"
                      : m === "light"
                      ? "GPU crash debugging only — reduces FPS"
                      : "GPU crash debugging only — noticeable NVIDIA driver overhead and lower FPS"
                  }
                  onClick={() => patch({ dred_mode: m })}
                >
                  {m === "off" ? "Off" : m === "light" ? "Light" : "Full"}
                </button>
              ))}
            </div>
          </div>

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Hide prerelease warning banner for test builds</span>
              <span className="flat-row-sub">
                Replaces the prerelease caution/recall banner on <span className="mono">-test.N</span>{" "}
                builds with a subtle <span className="mono">Tester Preview Build</span> pill (always
                enabled automatically for verified testers; recalled stable builds still warn).
              </span>
            </div>
            <label className="switch">
              <input
                type="checkbox"
                checked={hidePrereleaseWarning}
                onChange={(e) => onToggleHidePrereleaseWarning(e.target.checked)}
              />
              <span className="switch-track"><span className="switch-thumb" /></span>
            </label>
          </div>

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Log Verbosity</span>
              <span className="flat-row-sub">Use Debug or Trace when capturing detailed bug reports.</span>
            </div>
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

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">GPU Adapter</span>
              <span className="flat-row-sub">Pin a specific Direct3D 12 adapter on multi-GPU systems.</span>
            </div>
            <select
              className="select"
              style={{ maxWidth: 280 }}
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

          {isV2Build ? (
            <div className="flat-row">
              <div className="flat-row-main">
                <span className="flat-row-title">Shader &amp; Pipeline Cache</span>
                <span className="flat-row-sub">
                  MiniXS v2.1 compiles pipelines automatically on first Play (~5&ndash;15 min once)
                  and caches them in <span className="mono">%LOCALAPPDATA%\larp\cache</span>.
                </span>
              </div>
            </div>
          ) : (
            <>
              <div className="flat-row">
                <div className="flat-row-main">
                  <span className="flat-row-title">Auto-Warm Shaders on New Builds (Recommended)</span>
                  <span className="flat-row-sub">
                    On by default. Runs a one-time shader &amp; used-pipeline warmup whenever you install or update MiniXS so models, terrain, and cutscenes load cleanly (repeat launches on the same build start in ~25s).
                  </span>
                </div>
                <label className="switch">
                  <input
                    type="checkbox"
                    checked={settings.auto_preload_first_run}
                    onChange={(e) => patch({ auto_preload_first_run: e.target.checked })}
                  />
                  <span className="switch-track"><span className="switch-thumb" /></span>
                </label>
              </div>

              <div className="flat-row">
                <div className="flat-row-main">
                  <span className="flat-row-title">Preload Shaders Before Launch</span>
                  <span className="flat-row-sub">
                    Passes <span className="mono">--preload</span> directly to the runtime on every launch (not needed when Auto-Warm Shaders on New Builds above is enabled).
                  </span>
                </div>
                <label className="switch">
                  <input
                    type="checkbox"
                    checked={settings.preload_before_launch}
                    onChange={(e) => patch({ preload_before_launch: e.target.checked })}
                  />
                  <span className="switch-track"><span className="switch-thumb" /></span>
                </label>
              </div>
            </>
          )}

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Auto-Install Launcher Updates on Startup</span>
              <span className="flat-row-sub">
                Launcher always checks for updates automatically at startup and in the background; enable this to download and restart automatically without clicking Update.
              </span>
            </div>
            <label className="switch">
              <input
                type="checkbox"
                checked={autoUpdateLauncher}
                onChange={(e) => onToggleAutoUpdateLauncher(e.target.checked)}
              />
              <span className="switch-track"><span className="switch-thumb" /></span>
            </label>
          </div>

          {dismissedBannersCount > 0 && onResetDismissedBanners && (
            <div className="flat-row">
              <div className="flat-row-main">
                <span className="flat-row-title">Dismissed Play Notifications</span>
                <span className="flat-row-sub">
                  {dismissedBannersCount} notification{" "}
                  {dismissedBannersCount === 1 ? "banner is" : "banners are"} currently hidden on
                  the Play tab.
                </span>
              </div>
              <button type="button" className="btn" onClick={onResetDismissedBanners}>
                Restore Banners
              </button>
            </div>
          )}

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Auto-Send Sanitized Reports After Runs (Opt-In)</span>
              <span className="flat-row-sub">
                Off by default. Requires a custom Report Endpoint URL below — automatically POSTs the sanitized JSON report (hardware, build SHA, settings, FPS/VRAM/timings, crash line, and 200 KiB log tail) right after a run exits.
              </span>
            </div>
            <label className="switch">
              <input
                type="checkbox"
                checked={autoSendReports}
                disabled={!autoSendReports && !reportEndpointUrl?.trim()}
                onChange={(e) =>
                  onUpdateReportPreferences(e.target.checked, reportEndpointUrl)
                }
              />
              <span className="switch-track"><span className="switch-thumb" /></span>
            </label>
          </div>

          <div className="flat-row" style={{ alignItems: "flex-start" }}>
            <div className="flat-row-main">
              <span className="flat-row-title">Report Endpoint URL (Optional Override)</span>
              <span className="flat-row-sub">
                HTTPS intake URL for one-click Send Report and opt-in auto-send (no secrets or GitHub tokens are ever stored in the launcher).
              </span>
            </div>
            <div style={{ display: "flex", gap: 6, alignItems: "center", flexShrink: 0 }}>
              <input
                type="url"
                className="input mono"
                style={{ width: 260 }}
                placeholder="https://reports.example.workers.dev/submit"
                value={endpointDraft}
                onChange={(e) => setEndpointDraft(e.target.value)}
              />
              <button
                type="button"
                className="btn"
                onClick={() =>
                  onUpdateReportPreferences(
                    autoSendReports,
                    endpointDraft.trim() || null
                  )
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

          <div className="flat-row" style={{ alignItems: "flex-start" }}>
            <div className="flat-row-main">
              <span className="flat-row-title">Fallback Release Feed URL (Optional)</span>
              <span className="flat-row-sub">
                Forgejo/Codeberg REST Releases API or static <span className="mono">releases.json</span> mirror used automatically if GitHub returns 404/451.
              </span>
            </div>
            <div style={{ display: "flex", gap: 6, alignItems: "center", flexShrink: 0 }}>
              <input
                type="url"
                className="input mono"
                style={{ width: 260 }}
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
      </section>

      {/* Privacy: Separate Active-User Presence & Anonymous Telemetry Toggles (Collapsed by Default) */}
      <section className="section-block">
        <button
          type="button"
          onClick={() => setTelemetryOpen((v) => !v)}
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            width: "100%",
            background: "transparent",
            border: "none",
            borderTop: "1px solid var(--border)",
            padding: "12px 0 4px",
            color: "var(--text-primary)",
            cursor: "pointer",
            fontWeight: 600,
            fontSize: 13,
          }}
        >
          <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            {telemetryOpen ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
            <span>Active-User Presence &amp; Anonymous Telemetry (Opt-In)</span>
          </span>
          <span className="mono" style={{ fontSize: 11.5, color: "var(--text-muted)", fontWeight: 400 }}>
            {[
              presenceOptIn ? "Presence On" : null,
              telemetryOptIn ? "Telemetry On" : null,
              sharePipelineHashes ? "Pipeline Sync On" : null,
            ]
              .filter(Boolean)
              .join(" · ") || "Off · Zero IP · Zero PII"}
          </span>
        </button>

        {telemetryOpen && (
        <div className="flat-list" style={{ paddingTop: 6 }}>
          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Active User Presence (Online Count Only)</span>
              <span className="flat-row-sub">
                Counts this install as active without sending hardware specs, MiniXS version, or
                settings (sends only random install_id, event, and launcher_version).
              </span>
            </div>
            <label className="switch">
              <input
                type="checkbox"
                checked={presenceOptIn}
                onChange={(e) =>
                  onUpdateTelemetryPreferences(
                    e.target.checked,
                    telemetryOptIn,
                    telemetryEndpointUrl
                  )
                }
              />
              <span className="switch-track"><span className="switch-thumb" /></span>
            </label>
          </div>

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">
                Anonymous Build, Hardware &amp; Session Performance Telemetry
              </span>
              <span className="flat-row-sub">
                Shares zero-PII GPU, VRAM, CPU, RAM, OS, driver, MiniXS build, preset, and
                post-session summary metrics (duration, avg/min/max FPS, frametime, peak VRAM/RAM,
                exit/DRED/crash counts, and on crashes only a sanitized crash bucket + module/code
                signature). Never includes IPs, logs, usernames, paths, or screenshots.
              </span>
            </div>
            <label className="switch">
              <input
                type="checkbox"
                checked={telemetryOptIn}
                onChange={(e) =>
                  onUpdateTelemetryPreferences(
                    presenceOptIn,
                    e.target.checked,
                    telemetryEndpointUrl
                  )
                }
              />
              <span className="switch-track"><span className="switch-thumb" /></span>
            </label>
          </div>

          <div className="flat-row" style={{ alignItems: "flex-start" }}>
            <div className="flat-row-main">
              <span className="flat-row-title">
                Share anonymous pipeline hashes to reduce shader stutter (hashes only — never game files or shaders)
              </span>
              <span className="flat-row-sub">
                Downloads the community pipeline hash catalogue before Play so shaders pre-warm faster, and optionally shares unseen 32-character hashes after clean exits (max once per 24h; zero game files, bytecode, or PII).
              </span>
              <div
                style={{
                  marginTop: 6,
                  display: "flex",
                  alignItems: "center",
                  gap: 8,
                  flexWrap: "wrap",
                }}
              >
                <span className="flat-row-sub mono" style={{ margin: 0 }}>
                  {pipelineSyncStatus && pipelineSyncStatus.catalog_total_count > 0
                    ? `Pipeline catalogue: ${pipelineSyncStatus.catalog_total_count.toLocaleString()} hashes synced`
                    : "Pipeline catalogue: not synced yet (auto-syncs before Play)"}
                </span>
                {onSyncPipelineCatalogNow && (
                  <button
                    type="button"
                    className="btn"
                    style={{ height: 24, padding: "0 9px", fontSize: 11.5 }}
                    disabled={syncingPipelines}
                    onClick={onSyncPipelineCatalogNow}
                  >
                    <RefreshCw size={11} />
                    <span>{syncingPipelines ? "Syncing..." : "Sync Now"}</span>
                  </button>
                )}
              </div>
            </div>
            <label className="switch">
              <input
                type="checkbox"
                checked={sharePipelineHashes}
                onChange={(e) => onToggleSharePipelineHashes?.(e.target.checked)}
              />
              <span className="switch-track"><span className="switch-thumb" /></span>
            </label>
          </div>

          <div className="flat-row">
            <div className="flat-row-main">
              <span className="flat-row-title">Performance Log Sharing (5m+ Runs &amp; Crashes)</span>
              <span className="flat-row-sub">
                Optionally share a redacted diagnostic log slice (max 190 KB, no usernames or file
                paths) after runs of 5+ minutes or crashes to help improve MiniXS FPS and stability.
              </span>
            </div>
            <div className="seg">
              {(
                [
                  ["ask", "Ask"],
                  ["always", "Always (5m+)"],
                  ["never", "Don't Ask"],
                ] as const
              ).map(([mode, label]) => (
                <button
                  key={mode}
                  type="button"
                  className={
                    (perfLogShareMode === "always" || perfLogShareMode === "never"
                      ? perfLogShareMode
                      : "ask") === mode
                      ? "active"
                      : ""
                  }
                  onClick={() => onUpdatePerfLogShareMode(mode)}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          <div className="flat-row" style={{ alignItems: "flex-start" }}>
            <div className="flat-row-main">
              <span className="flat-row-title">Anonymous Install ID</span>
              <span className="flat-row-sub mono">{telemetryInstallId || "Not generated"}</span>
            </div>
            <div style={{ display: "flex", gap: 6, alignItems: "center", flexShrink: 0 }}>
              <button
                type="button"
                className="btn"
                onClick={() => setTelemetryPreviewOpen((v) => !v)}
              >
                {telemetryPreviewOpen ? "Hide JSON Preview" : "Preview Payload"}
              </button>
              <button type="button" className="btn" onClick={onResetTelemetryId}>
                Reset Anonymous ID
              </button>
            </div>
          </div>

          {telemetryPreviewOpen && telemetryPreview && (
            <div style={{ padding: "10px 0", borderBottom: "1px solid var(--border)" }}>
              <div style={{ fontSize: 11.5, color: "var(--text-muted)", marginBottom: 6 }}>
                {telemetryOptIn
                  ? "Exact JSON sent when Anonymous Build & Hardware Telemetry is enabled:"
                  : presenceOptIn
                  ? "Exact JSON sent when Active User Presence (only) is enabled:"
                  : "Both toggles are currently off — nothing is sent. Below is the exact JSON if enabled:"}
              </div>
              <pre
                className="mono"
                style={{
                  margin: 0,
                  padding: "10px 12px",
                  fontSize: 11.5,
                  borderRadius: 5,
                  background: "var(--bg-console)",
                  color: "#cbd5e1",
                  border: "1px solid var(--border)",
                  overflowX: "auto",
                  userSelect: "text",
                }}
              >
                {telemetryOptIn
                  ? telemetryPreview.telemetry_payload_json
                  : telemetryPreview.presence_payload_json}
              </pre>
            </div>
          )}

          <div className="flat-row" style={{ alignItems: "flex-start" }}>
            <div className="flat-row-main">
              <span className="flat-row-title">Telemetry Endpoint URL (Optional Override)</span>
              <span className="flat-row-sub">
                Telemetry &amp; QA API base URL (default:{" "}
                <span className="mono">https://api.minixs.dev</span>). Leave empty to use the
                built-in default.
              </span>
            </div>
            <div style={{ display: "flex", gap: 6, alignItems: "center", flexShrink: 0 }}>
              <input
                type="url"
                className="input mono"
                style={{ width: 260 }}
                placeholder="https://api.minixs.dev"
                value={telemetryEndpointDraft}
                onChange={(e) => setTelemetryEndpointDraft(e.target.value)}
              />
              <button
                type="button"
                className="btn"
                onClick={() =>
                  onUpdateTelemetryPreferences(
                    presenceOptIn,
                    telemetryOptIn,
                    telemetryEndpointDraft.trim() || null
                  )
                }
              >
                Save
              </button>
              {telemetryEndpointUrl && (
                <button
                  type="button"
                  className="btn"
                  onClick={() => {
                    setTelemetryEndpointDraft("");
                    onUpdateTelemetryPreferences(presenceOptIn, telemetryOptIn, null);
                  }}
                >
                  Clear
                </button>
              )}
            </div>
          </div>
        </div>
        )}
      </section>

      {/* Collapsible Advanced Switches */}
      <section className="section-block">
        <button
          type="button"
          onClick={() => setAdvancedOpen((v) => !v)}
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            width: "100%",
            background: "transparent",
            border: "none",
            borderTop: "1px solid var(--border)",
            padding: "12px 0 4px",
            color: "var(--text-primary)",
            cursor: "pointer",
            fontWeight: 600,
            fontSize: 13,
          }}
        >
          <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            {advancedOpen ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
            <span>Advanced Environment Overrides (VICTORY_* / LARP_* / MINIVI_*)</span>
          </span>
          <span className="mono" style={{ fontSize: 12, color: "var(--text-muted)", fontWeight: 400 }}>
            {settings.extra_vars.filter((v) => v.enabled).length} active
          </span>
        </button>

        {advancedOpen && (
          <div style={{ display: "flex", flexDirection: "column", gap: 10, paddingTop: 6 }}>
            <div className="flat-list">
              {isV2Build && (
                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">
                      Texture Stream Budget Override (<span className="mono">--stream-budget</span>)
                    </span>
                    <span className="flat-row-sub">
                      {settings.stream_budget_mb
                        ? `Manual override (--stream-budget ${settings.stream_budget_mb}). Click Auto (Recommended) to let MiniXS v2.1+ DXGI Smart Memory manage VRAM dynamically.`
                        : "Auto (Recommended) — omits --stream-budget so MiniXS v2.1+ built-in DXGI Auto Stream Budget manages VRAM dynamically without blurry textures."}
                    </span>
                  </div>
                  <div style={{ display: "flex", alignItems: "center", gap: 8, flexShrink: 0 }}>
                    <button
                      type="button"
                      className={!settings.stream_budget_mb ? "btn btn-primary" : "btn"}
                      style={{ height: 30, padding: "0 11px", fontSize: 12 }}
                      onClick={() => patch({ stream_budget_mb: null })}
                      title="Clear manual override and let MiniXS v2.1+ DXGI Smart Memory manage VRAM automatically"
                    >
                      Auto (Recommended)
                    </button>
                    <div style={{ display: "inline-flex", alignItems: "center", gap: 5 }}>
                      <input
                        type="number"
                        className="input mono"
                        style={{ width: 90, textAlign: "right" }}
                        min={512}
                        max={16384}
                        step={100}
                        placeholder="Auto"
                        aria-label="Manual texture stream budget in MB"
                        value={settings.stream_budget_mb ?? ""}
                        onChange={(e) => {
                          const raw = e.target.value.trim();
                          if (!raw) {
                            patch({ stream_budget_mb: null });
                            return;
                          }
                          const parsed = Number.parseInt(raw, 10);
                          if (Number.isFinite(parsed) && parsed > 0) {
                            patch({ stream_budget_mb: Math.min(16384, parsed) });
                          }
                        }}
                      />
                      <span className="mono" style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
                        MB
                      </span>
                    </div>
                  </div>
                </div>
              )}

              <div className="flat-row">
                <div className="flat-row-main">
                  <span className="flat-row-title">
                    Shader Compile Threads (<span className="mono">LARP_PRELOAD_THREADS</span>)
                  </span>
                  <span className="flat-row-sub">
                    Omitted on Auto (recommended). Helpful on 16-core/32-thread CPUs (e.g. 7950X)
                    with 32&ndash;64 GB RAM for faster shader warmup.
                  </span>
                </div>
                <select
                  aria-label="Shader compile threads"
                  className="select"
                  value={
                    settings.preload_threads === "low" ||
                    settings.preload_threads === "medium" ||
                    settings.preload_threads === "high" ||
                    settings.preload_threads === "max"
                      ? settings.preload_threads
                      : "auto"
                  }
                  onChange={(e) => patch({ preload_threads: e.target.value })}
                >
                  <option value="auto">Auto (Recommended)</option>
                  <option value="low">Low</option>
                  <option value="medium">Medium</option>
                  <option value="high">High</option>
                  <option value="max">Max (32+ GB RAM)</option>
                </select>
              </div>
            </div>

            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
              <span style={{ fontSize: 12.5, color: "var(--text-secondary)" }}>
                Switch prefix
              </span>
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

            <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
              {QUICK_OVERRIDES.filter((q) => !q.v2Only || isV2Build).map((q) => (
                <button
                  key={q.key}
                  type="button"
                  className="btn"
                  title={q.title ?? `Adds ${q.key}=${q.value}`}
                  onClick={() => addOverride(q.key, q.value)}
                >
                  + {q.label}
                </button>
              ))}
            </div>

            <div style={{ display: "flex", gap: 8, alignItems: "flex-end" }}>
              <label style={{ display: "flex", flexDirection: "column", gap: 3, flex: 2 }}>
                <span style={{ fontSize: 11, color: "var(--text-muted)", fontWeight: 500 }}>
                  Key (pasting KEY=VALUE auto-splits)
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
                  placeholder={isV2Build ? "LARP_STREAM_BUDGET" : "VICTORY_WAVE_WIDE"}
                />
              </label>
              <label style={{ display: "flex", flexDirection: "column", gap: 3, flex: 1 }}>
                <span style={{ fontSize: 11, color: "var(--text-muted)", fontWeight: 500 }}>
                  Value
                </span>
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
              <div className="flat-list">
                {settings.extra_vars.map((ov, i) => (
                  <div key={`${ov.key}-${i}`} className="flat-row">
                    <label style={{ display: "flex", alignItems: "center", gap: 8, cursor: "pointer" }}>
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
                      {isV2Build && isV1OnlyOverrideKey(ov.key) && (
                        <span
                          className="lab-badge warn"
                          title="This flag is ignored by MiniXS v2.0 (larp)"
                        >
                          v1 only
                        </span>
                      )}
                    </label>
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() =>
                        patch({ extra_vars: settings.extra_vars.filter((_, idx) => idx !== i) })
                      }
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                ))}
              </div>
            )}

            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10 }}>
              <code
                className="mono"
                style={{
                  flex: 1,
                  fontSize: 11.5,
                  padding: "7px 9px",
                  background: "var(--bg-console)",
                  color: "#cbd5e1",
                  borderRadius: 4,
                  border: "1px solid var(--border)",
                  overflowX: "auto",
                  whiteSpace: "nowrap",
                  userSelect: "text",
                }}
              >
                {cliPreview}
              </code>
              <button
                type="button"
                className="btn"
                onClick={() => {
                  onCopyCommand(cliPreview);
                  setCopiedCli(true);
                  window.setTimeout(() => setCopiedCli(false), 1800);
                }}
              >
                {copiedCli ? "Copied!" : "Copy CLI"}
              </button>
            </div>

            <div className="flat-list">
              {isV2Build ? (
                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">
                      Pre-warm Pipelines &amp; Exit (<span className="mono">play --preload</span>)
                    </span>
                    <span className="flat-row-sub">
                      Optional AFK pre-warm: compiles known pipelines using your current settings
                      and exits automatically without staying in-game.
                    </span>
                  </div>
                  <button
                    type="button"
                    className="btn"
                    disabled={fullPreloadDisabled || !onRunPrewarmExit}
                    onClick={onRunPrewarmExit}
                  >
                    Pre-warm Pipelines &amp; Exit (play --preload)
                  </button>
                </div>
              ) : (
                <div className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">Full Offline Preload (Slow, 1–2h)</span>
                    <span className="flat-row-sub">
                      Runs exhaustive <span className="mono">MiniXS.exe preload</span> across all
                      88,000+ pipelines. Only needed for legacy v1 full offline caching — normal
                      Play warmup uses fast <span className="mono">shaders</span> +{" "}
                      <span className="mono">warm --used</span> (~4 min).
                    </span>
                  </div>
                  <button
                    type="button"
                    className="btn"
                    disabled={fullPreloadDisabled}
                    onClick={onRunFullOfflinePreload}
                  >
                    Full Offline Preload (Slow, 1–2h)
                  </button>
                </div>
              )}
            </div>
          </div>
        )}
      </section>

      {/* Safe Cache Clear Confirmation Modal */}
      {pendingClearCache && onClearCacheFolder && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label="Confirm clear shader cache"
          onClick={() => {
            if (!clearingCache) setPendingClearCache(null);
          }}
        >
          <div
            className="modal-card"
            style={{ maxWidth: 440 }}
            onClick={(e) => e.stopPropagation()}
          >
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", marginBottom: 10 }}>
              <h2 style={{ margin: 0, fontSize: 16 }}>
                {pendingClearCache.legacy ? "Clear Legacy v1 Cache?" : "Clear Shader & Pipeline Cache?"}
              </h2>
              <button
                type="button"
                className="icon-btn"
                disabled={clearingCache}
                onClick={() => setPendingClearCache(null)}
                aria-label="Close"
              >
                <X size={15} />
              </button>
            </div>
            <p style={{ margin: "0 0 10px", fontSize: 13, color: "var(--text-secondary)", lineHeight: 1.5 }}>
              Only known shader and pipeline cache subfolders/files inside this folder will be
              removed. Your saves, mods, and game files are never touched.
            </p>
            <div
              className="mono"
              style={{
                fontSize: 11,
                color: "var(--text-muted)",
                background: "var(--surface-2, rgba(255,255,255,0.04))",
                padding: "8px 10px",
                borderRadius: 6,
                wordBreak: "break-all",
                marginBottom: 16,
              }}
            >
              {pendingClearCache.path}
            </div>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button
                type="button"
                className="btn"
                disabled={clearingCache}
                onClick={() => setPendingClearCache(null)}
              >
                Cancel
              </button>
              <button
                type="button"
                className="btn"
                style={{
                  background: "var(--err, #ef4444)",
                  color: "#fff",
                  borderColor: "var(--err, #ef4444)",
                }}
                disabled={clearingCache}
                onClick={async () => {
                  const target = pendingClearCache;
                  setClearingCache(true);
                  try {
                    await onClearCacheFolder(target.legacy);
                  } finally {
                    setClearingCache(false);
                    setPendingClearCache(null);
                  }
                }}
              >
                {clearingCache ? "Clearing..." : "Clear Cache"}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
