import { useEffect, useRef, useState } from "react";
import {
  Activity,
  AlertTriangle,
  ArrowUpCircle,
  Camera,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  Download,
  ExternalLink,
  FileArchive,
  FlaskConical,
  FolderOpen,
  Info,
  Play,
  Sparkles,
  Square,
  Stethoscope,
  Trash2,
  X,
} from "lucide-react";

import { MemoryBudgetBar } from "./MemoryBudgetBar";
import {
  PreloadProgressBar,
  ShaderCompileWaitNotice,
  isShaderWorkActiveInLogs,
} from "./PreloadProgressBar";
import { resolveSelectedGpu } from "../utils/memoryEstimate";
import {
  fetchPlayabilityGpusSession,
  getCachedPlayabilityGpus,
  resolvePlayabilityAction,
  type PlayabilityGpuEntry,
} from "../utils/playability";
import {
  extractReleaseSummaryLine,
  filterVisibleMiniViReleases,
  findNewerStableMiniViRelease,
  pickRecommendedStableRelease,
} from "../utils/updates";
import type {
  AdvisoryBanner,
  BuildToolchainStatus,
  DoctorReport,
  HardwareInfo,
  LabRunReadyEvent,
  LauncherAdvisories,
  LauncherConfig,
  LauncherUpdateInfo,
  LauncherUpdateProgress,
  MiniViReleaseInfo,
  ModsState,
  NavTab,
  PreflightReport,
  PreloadProgressPayload,
  PresentMonRecordingState,
  PresentMonStatus,
  ProcessLogLine,
  ProcessStatusPayload,
  SourceBuildProgress,
  SourceCommitInfo,
} from "../types/launcher";

interface PlayViewProps {
  hardware: HardwareInfo;
  config: LauncherConfig;
  preflight: PreflightReport;
  toolchain: BuildToolchainStatus;
  processStatus: ProcessStatusPayload;
  preloadProgress: PreloadProgressPayload | null;
  releases: MiniViReleaseInfo[];
  releasesLoading: boolean;
  releasesError: string | null;
  commits: SourceCommitInfo[];
  commitsLoading: boolean;
  commitsError: string | null;
  buildProgress: SourceBuildProgress | null;
  advisories: LauncherAdvisories | null;
  launcherVersion: string;
  launcherUpdate: LauncherUpdateInfo | null;
  launcherUpdateProgress: LauncherUpdateProgress | null;
  installingReleaseTag: string | null;
  onInstallSelfUpdate: () => void;
  onLaunchPlay: () => void;
  onSkipWarmup: () => void;
  onStopProcess: () => void;
  onCaptureScreenshot: () => void;
  capturingScreenshot: boolean;
  onSelectBuild: (buildId: string) => void;
  onSelectProfile: (profileId: string) => void;
  onAddLocalBuild: () => void;
  onRemoveBuild: (buildId: string) => void;
  onFetchReleases: () => void;
  onInstallRelease: (release: MiniViReleaseInfo) => void;
  onFetchCommits: () => void;
  onBuildFromSource: (profile: "release" | "diag") => void;
  onRefreshToolchain: () => void;
  onOpenExternalUrl: (url: string) => void;
  onNavigate: (tab: NavTab) => void;
  presentMonStatus: PresentMonStatus | null;
  presentMonRecording: PresentMonRecordingState;
  togglingPresentMon: boolean;
  onStartPresentMon: () => void;
  onStopPresentMon: () => void;
  onGrantPresentMonEtw: () => void;
  onApplyNvShaderHeap: () => void;
  onApplySafeNvProfile: () => void;
  isWindows: boolean;
  labRunReady: LabRunReadyEvent | null;
  onOpenLabRunReady: (runId: string) => void;
  onDismissLabRunReady: () => void;
  hasUnreadWhatsNew: boolean;
  onOpenWhatsNew: (tab?: "launcher" | "minivi") => void;
  onDismissColdLaunchNotice: (version: string) => void;
  isVerifiedTester: boolean;
  onApplyForTester: () => void;
  onSetHidePrereleaseWarning?: (hide: boolean) => void;
  onAutoTuneForPc?: () => void;
  autoTuning?: boolean;
  onCheckSelfUpdate?: () => void;
  checkingSelfUpdate?: boolean;
  modsState?: ModsState | null;
  modsBusy?: boolean;
  onDisableWinmmProxy?: () => void;
  onDismissBanner: (bannerId: string) => void;
  sessionLogs?: ProcessLogLine[];
  lastCrashDoctor?: DoctorReport | null;
  onOpenDoctorReport?: (report: DoctorReport) => void;
  onDismissLastCrashDoctor?: () => void;
  onCopyDoctorReport?: (report: DoctorReport) => Promise<void>;
  onExportReportZip?: () => void;
}

const PORTWATCH_LAB_URL = "https://portwatch-vi.xyz/lab/";

const VALID_NAV_TABS: readonly NavTab[] = [
  "play",
  "setup",
  "settings",
  "mods",
  "saves",
  "lab",
  "logs",
  "tester",
];

function resolveNavTab(raw?: string | null): NavTab | null {
  const clean = (raw ?? "").trim().toLowerCase();
  return (VALID_NAV_TABS as readonly string[]).includes(clean)
    ? (clean as NavTab)
    : null;
}

function defaultSecondaryTabLabel(tab: NavTab): string {
  switch (tab) {
    case "lab":
      return "Open Lab Runs";
    case "settings":
      return "Open Settings";
    case "mods":
      return "Open Mods";
    case "saves":
      return "Open Saves";
    case "setup":
      return "Open Setup";
    case "logs":
      return "Open Logs";
    case "tester":
      return "Open QA & Feedback";
    default:
      return "Open Play";
  }
}

type BannerSize = "compact" | "normal" | "hero";
type BannerColor = "red" | "amber" | "blue" | "purple" | "emerald";

function resolveBannerColor(
  color?: string | null,
  severity?: string | null,
  fallbackInfo: BannerColor = "purple"
): BannerColor {
  const c = (color ?? "").trim().toLowerCase();
  if (c === "red" || c === "amber" || c === "blue" || c === "purple" || c === "emerald") {
    return c;
  }
  const s = (severity ?? "").trim().toLowerCase();
  if (s === "error") return "red";
  if (s === "warn" || s === "warning") return "amber";
  return fallbackInfo;
}

function resolveBannerSize(
  size?: string | null,
  severity?: string | null,
  fallback: BannerSize = "normal"
): BannerSize {
  const z = (size ?? "").trim().toLowerCase();
  if (z === "compact" || z === "normal" || z === "hero") {
    return z;
  }
  if ((severity ?? "").trim().toLowerCase() === "error") {
    return "hero";
  }
  return fallback;
}

function advisoryBannerId(prefix: "top" | "inline", b: AdvisoryBanner): string {
  const explicit = b.id?.trim();
  if (explicit) return explicit;
  return `${prefix}:${(b.title ?? "").trim()}|${(b.message ?? "").trim()}|${(b.cta_url ?? "").trim()}`;
}

function statusMeta(
  status: ProcessStatusPayload,
  ready: boolean
): { label: string; dot: string } {
  switch (status.phase) {
    case "preloading":
      return { label: "Preloading shaders", dot: "busy" };
    case "running":
      return { label: "Running", dot: "busy" };
    case "helper_running":
      return { label: status.task_label, dot: "busy" };
    case "exited_with_error":
      return { label: `Exited with error (${status.exit_code ?? "?"})`, dot: "err" };
    default:
      return ready
        ? { label: "Ready to play", dot: "ok" }
        : { label: "Setup incomplete", dot: "warn" };
  }
}

export function PlayView({
  hardware,
  config,
  preflight,
  toolchain,
  processStatus,
  preloadProgress,
  releases,
  releasesLoading,
  releasesError,
  commits,
  commitsLoading,
  commitsError,
  buildProgress,
  advisories,
  launcherVersion,
  launcherUpdate,
  launcherUpdateProgress,
  installingReleaseTag,
  onInstallSelfUpdate,
  onLaunchPlay,
  onSkipWarmup,
  onStopProcess,
  onCaptureScreenshot,
  capturingScreenshot,
  onSelectBuild,
  onSelectProfile,
  onAddLocalBuild,
  onRemoveBuild,
  onFetchReleases,
  onInstallRelease,
  onFetchCommits,
  onBuildFromSource,
  onRefreshToolchain,
  onOpenExternalUrl,
  onNavigate,
  presentMonStatus,
  presentMonRecording,
  togglingPresentMon,
  onStartPresentMon,
  onStopPresentMon,
  onGrantPresentMonEtw,
  onApplyNvShaderHeap,
  onApplySafeNvProfile,
  labRunReady,
  onOpenLabRunReady,
  onDismissLabRunReady,
  hasUnreadWhatsNew,
  onOpenWhatsNew,
  onDismissColdLaunchNotice,
  isVerifiedTester,
  onApplyForTester: _onApplyForTester,
  onSetHidePrereleaseWarning,
  onAutoTuneForPc,
  autoTuning = false,
  onCheckSelfUpdate,
  checkingSelfUpdate = false,
  modsState = null,
  modsBusy = false,
  onDisableWinmmProxy,
  onDismissBanner,
  sessionLogs = [],
  lastCrashDoctor = null,
  onOpenDoctorReport,
  onDismissLastCrashDoctor,
  onCopyDoctorReport,
  onExportReportZip,
  isWindows,
}: PlayViewProps) {
  const [paneMode, setPaneMode] = useState<"releases" | "source">("releases");
  const releasesPaneRef = useRef<HTMLElement | null>(null);
  const [selectedTag, setSelectedTag] = useState<string>("");
  const [buildProfile, setBuildProfile] = useState<"release" | "diag">("release");
  const [showMiniViNotes, setShowMiniViNotes] = useState(false);
  const [showLauncherNotes, setShowLauncherNotes] = useState(false);
  const [preflightExpanded, setPreflightExpanded] = useState(false);
  const [buildsExpanded, setBuildsExpanded] = useState(false);
  const [versionPickerOpen, setVersionPickerOpen] = useState(false);
  const [dismissedStatusKey, setDismissedStatusKey] = useState<string | null>(null);
  const [dismissedColdNoticeFor, setDismissedColdNoticeFor] = useState<string | null>(null);
  const [dontShowColdForVersion, setDontShowColdForVersion] = useState(false);
  const [copiedDoctorCrash, setCopiedDoctorCrash] = useState(false);
  const [nowSec, setNowSec] = useState(() => Math.floor(Date.now() / 1000));
  const [playabilityGpus, setPlayabilityGpus] = useState<PlayabilityGpuEntry[] | null>(() => {
    const cached = getCachedPlayabilityGpus();
    return cached ?? null;
  });

  useEffect(() => {
    let active = true;
    fetchPlayabilityGpusSession().then((gpus) => {
      if (active) {
        setPlayabilityGpus(gpus);
      }
    });
    return () => {
      active = false;
    };
  }, []);

  const dismissedBannerIds = new Set(config.dismissed_banner_ids ?? []);
  const isBannerDismissed = (id: string) => dismissedBannerIds.has(id);

  useEffect(() => {
    if (!presentMonRecording.active) return;
    setNowSec(Math.floor(Date.now() / 1000));
    const id = window.setInterval(() => {
      setNowSec(Math.floor(Date.now() / 1000));
    }, 1000);
    return () => window.clearInterval(id);
  }, [presentMonRecording.active]);

  const recordingElapsedLabel = (() => {
    if (!presentMonRecording.active || !presentMonRecording.started_at_unix) return "00:00";
    const secs = Math.max(0, nowSec - presentMonRecording.started_at_unix);
    const mins = Math.floor(secs / 60);
    const rem = secs % 60;
    return `${String(mins).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
  })();

  const lowCommitWarning =
    preflight.items.find((i) => i.id === "windows_commit" && i.status === "warning") ?? null;
  const nvShaderHeapWarning =
    preflight.items.find((i) => i.id === "nv_shader_heap" && i.status === "warning") ?? null;

  const isBusy =
    processStatus.phase === "running" ||
    processStatus.phase === "preloading" ||
    processStatus.phase === "helper_running";
  const isGameRunning = processStatus.phase === "running";
  const showLiveShaderWait =
    !preloadProgress?.active &&
    (processStatus.phase === "running" || processStatus.phase === "preloading") &&
    isShaderWorkActiveInLogs(sessionLogs);

  const activeBuild = config.builds.find((b) => b.id === config.active_build_id) ?? null;
  const activeBuildVersion = activeBuild?.version?.trim() || null;
  const showColdLaunchNotice =
    Boolean(activeBuildVersion) &&
    config.last_warmed_minivi_version !== activeBuildVersion &&
    dismissedColdNoticeFor !== activeBuildVersion;

  // Merge live remote advisories (`advisories.json`) with release metadata so broken/recalled
  // builds or SHA-256 hashes can be flagged instantly without shipping a launcher update.
  const allReleasesWithAdvisories = releases.map((r) => {
    const remoteWarning = advisories?.recalled_builds?.[r.tag_name] ?? null;
    if (remoteWarning && !r.warning) {
      return { ...r, warning: remoteWarning };
    }
    return r;
  });

  // General public ONLY sees stable (!prerelease) releases; verified testers see both stable
  // and tester pre-releases while `recommendedRelease` always stays anchored to stable.
  const effectiveReleases = filterVisibleMiniViReleases(
    allReleasesWithAdvisories,
    isVerifiedTester
  );

  useEffect(() => {
    if (selectedTag && !effectiveReleases.some((r) => r.tag_name === selectedTag)) {
      setSelectedTag("");
    }
  }, [selectedTag, effectiveReleases]);

  const recommendedRelease = pickRecommendedStableRelease(effectiveReleases, advisories);
  const activeRelease =
    effectiveReleases.find((r) => r.tag_name === selectedTag) ??
    recommendedRelease ??
    effectiveReleases[0] ??
    null;
  const installedActiveRelease =
    activeBuild != null
      ? allReleasesWithAdvisories.find((r) => r.tag_name === activeBuild.version) ?? null
      : null;

  const activeShaWarning = (() => {
    if (!activeBuild || !advisories) return null;
    const tagMatch = advisories.recalled_builds?.[activeBuild.version];
    if (tagMatch) return tagMatch;
    const shaLower = activeBuild.sha256.toLowerCase();
    for (const [prefix, msg] of Object.entries(advisories.recalled_shas ?? {})) {
      if (prefix && shaLower.startsWith(prefix.toLowerCase())) {
        return msg;
      }
    }
    return null;
  })();

  const isTestPrereleaseTag = (tag?: string | null): boolean =>
    Boolean(tag && /-test\.\d+/i.test(tag));

  const isActiveTestPrerelease =
    activeBuild != null &&
    (isTestPrereleaseTag(activeBuild.version) || Boolean(installedActiveRelease?.prerelease));

  const suppressPrereleaseWarning = isVerifiedTester || Boolean(config.hide_prerelease_warning);
  const activeBuildWarningText = activeShaWarning ?? installedActiveRelease?.warning ?? null;
  const isActiveBuildWarnedOrPrerelease =
    activeBuild != null &&
    !(suppressPrereleaseWarning && isActiveTestPrerelease) &&
    (Boolean(activeBuildWarningText) || Boolean(installedActiveRelease?.prerelease));

  const launcherSelfWarning =
    advisories?.launcher_warnings?.[launcherVersion] ??
    advisories?.launcher_warnings?.[`v${launcherVersion}`] ??
    null;

  const installedRecommendedBuild =
    recommendedRelease != null
      ? config.builds.find((b) => b.version === recommendedRelease.tag_name) ?? null
      : null;

  const miniViUpdateRelease = findNewerStableMiniViRelease(
    effectiveReleases,
    activeBuild,
    advisories
  );
  const installedMiniViUpdateBuild =
    miniViUpdateRelease != null
      ? config.builds.find((b) => b.version === miniViUpdateRelease.tag_name) ?? null
      : null;
  const miniViUpdateSummary = extractReleaseSummaryLine(miniViUpdateRelease?.body);
  const launcherUpdateSummary = extractReleaseSummaryLine(launcherUpdate?.notes);
  const isInstallingMiniViUpdate =
    miniViUpdateRelease != null &&
    (installingReleaseTag === miniViUpdateRelease.tag_name || buildProgress != null);

  const handleDownloadAndSwitchMiniVi = () => {
    if (!miniViUpdateRelease) return;
    setSelectedTag(miniViUpdateRelease.tag_name);
    if (installedMiniViUpdateBuild) {
      onSelectBuild(installedMiniViUpdateBuild.id);
    } else {
      onInstallRelease(miniViUpdateRelease);
    }
  };

  const latestCommit = commits[0] ?? null;
  const st = statusMeta(processStatus, preflight.ready_to_play);
  const statusKey = `${processStatus.phase}:${processStatus.exit_code ?? ""}:${st.label}`;
  const isErrorStatus = processStatus.phase === "exited_with_error";
  const showStatusPill = dismissedStatusKey !== statusKey;

  const handleSwitchToRecommended = () => {
    if (!recommendedRelease) return;
    setSelectedTag(recommendedRelease.tag_name);
    if (installedRecommendedBuild) {
      onSelectBuild(installedRecommendedBuild.id);
    } else {
      onInstallRelease(recommendedRelease);
    }
  };

  const isReleaseInstalled =
    activeRelease != null &&
    config.builds.some((b) => b.version === activeRelease.tag_name && b.source === "github");

  const s = config.launch_settings;
  const isV2Build = Boolean(preflight.is_v2_build);
  const summaryParts = [
    s.console_profile === "series-s"
      ? s.series_s_res === "native"
        ? "Series S (Native)"
        : `Series S (${s.series_s_res}p)`
      : `Series X (${
          s.resolution === "native"
            ? "Native"
            : s.resolution === "1080to1440"
            ? "1080p->1440p"
            : s.resolution === "4k"
            ? "4K"
            : "1440p"
        })`,
    s.upscaler === "dlss"
      ? `DLSS ${s.dlss_mode}`
      : s.upscaler === "fsr"
      ? "FSR"
      : "No upscaler",
    s.frame_gen === "off"
      ? "FG Off"
      : s.frame_gen_type === "xess"
      ? `XeFG ${s.frame_gen}`
      : `FG ${s.frame_gen}`,
    s.ray_tracing_mode === "hw"
      ? "HW-RT (DXR 1.1)"
      : !isV2Build && (s.ray_tracing_mode === "sw" || (s.ray_tracing && s.ray_tracing_mode !== "off"))
      ? "SW-RT"
      : "RT Off",
    ...(isV2Build && s.hdr ? ["HDR"] : []),
    ...(isV2Build
      ? [s.stream_budget_mb ? `${s.stream_budget_mb} MB budget` : "Auto budget"]
      : []),
    s.fps_limit >= 1000 ? "Uncapped" : `${s.fps_limit} FPS`,
    s.mouse_keyboard
      ? "Keyboard + Mouse"
      : isV2Build
      ? "Controller (Auto)"
      : "Controller",
  ];

  const cleanReleaseNotes = (raw: string): string[] => {
    const out: string[] = [];
    let inFence = false;
    for (const line of raw.split(/\r?\n/)) {
      const trimmed = line.trim();
      if (trimmed.startsWith("```")) {
        inFence = !inFence;
        continue;
      }
      if (inFence || !trimmed) continue;
      if (/^#{1,6}\s*(?:minixs|minivi)\s+v?\d/i.test(trimmed)) continue;
      if (/^recommended gui launcher:/i.test(trimmed.replace(/\*/g, ""))) continue;
      const cleaned = trimmed
        .replace(/^#+\s*/, "")
        .replace(/\*\*(.+?)\*\*/g, "$1")
        .replace(/__(.+?)__/g, "$1")
        .replace(/`([^`]+)`/g, "$1")
        .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
        .trim();
      if (cleaned) out.push(cleaned);
    }
    return out;
  };

  const preflightIssues = preflight.items.filter(
    (item) =>
      item.status === "missing" ||
      item.status === "corrupt" ||
      item.status === "warning"
  );

  const selectedGpu = resolveSelectedGpu(hardware, config.launch_settings.gpu_adapter);
  const playabilityAction = resolvePlayabilityAction(selectedGpu.name, playabilityGpus);
  const gpuLacksMeshShaders = selectedGpu.supports_mesh_shaders === false;
  const compatibleAltGpu = gpuLacksMeshShaders
    ? hardware.all_gpus.find(
        (g) => g.supports_mesh_shaders !== false && g.name !== selectedGpu.name
      ) ?? null
    : null;

  const remoteTopAdvisory =
    advisories?.global_banner?.placement === "top" &&
    (advisories.global_banner.title?.trim() || advisories.global_banner.message?.trim())
      ? advisories.global_banner
      : null;
  const remoteTopColor: BannerColor = remoteTopAdvisory
    ? resolveBannerColor(remoteTopAdvisory.color, remoteTopAdvisory.severity, "purple")
    : "purple";
  const isEmergencyTopAdvisory =
    remoteTopAdvisory != null && (remoteTopColor === "red" || remoteTopColor === "amber");

  const topBannerId = remoteTopAdvisory
    ? advisoryBannerId("top", remoteTopAdvisory)
    : "builtin:portwatch-lab-v2";
  const showTopAnnouncement = !isBannerDismissed(topBannerId);

  const inlineGlobalAdvisory =
    advisories?.global_banner?.message && advisories.global_banner.placement !== "top"
      ? advisories.global_banner
      : null;
  const inlineBannerId = inlineGlobalAdvisory
    ? advisoryBannerId("inline", inlineGlobalAdvisory)
    : null;
  const showInlineAnnouncement =
    inlineGlobalAdvisory != null && inlineBannerId != null && !isBannerDismissed(inlineBannerId);

  const gpuCompatBannerId = `gpu-compat:${selectedGpu.name}`;
  const launcherWarnBannerId = launcherSelfWarning
    ? `launcher-warn:${launcherVersion}:${launcherSelfWarning}`
    : null;
  const activeBuildWarnBannerId =
    activeBuild && isActiveBuildWarnedOrPrerelease
      ? `build-warn:${activeBuild.id}:${activeBuildWarningText ?? "prerelease"}`
      : null;

  const renderPortWatchOrTopCard = () => {
    if (!showTopAnnouncement) return null;
    const remoteTop = remoteTopAdvisory;
    const bannerColor: BannerColor = remoteTop
      ? resolveBannerColor(remoteTop.color, remoteTop.severity, "purple")
      : "purple";
    const bannerSize: BannerSize = remoteTop
      ? resolveBannerSize(remoteTop.size, remoteTop.severity, "normal")
      : "normal";
    const isAlertVisual = bannerColor === "red" || bannerColor === "amber";

    const heroBadge =
      remoteTop?.badge?.trim() ||
      (remoteTop
        ? bannerColor === "red"
          ? "MINIXS · CRITICAL ADVISORY"
          : "MINIXS · ANNOUNCEMENT"
        : "PORTWATCH LAB · HELP BENCHMARK MINIXS");
    const heroHeadline = remoteTop
      ? remoteTop.title?.trim() || remoteTop.message.trim()
      : "MiniXS v2.0.0 is live! Help us climb the PortWatch leaderboard.";
    const heroSubtitle = remoteTop
      ? remoteTop.title?.trim()
        ? remoteTop.message?.trim() || null
        : null
      : "Run a 1+ minute Lab Run and submit your results for MiniXS on PortWatch Lab so players can see real FPS, RAM & VRAM numbers on your GPU.";

    const rawCtaUrl = remoteTop ? remoteTop.cta_url?.trim() || "" : PORTWATCH_LAB_URL;
    const heroCtaUrl =
      rawCtaUrl.startsWith("https://") || rawCtaUrl.startsWith("http://") ? rawCtaUrl : null;
    const heroCtaLabel = remoteTop
      ? remoteTop.cta_label?.trim() || (heroCtaUrl ? "Learn More" : null)
      : "Open PortWatch Lab";

    const heroSecondaryTab: NavTab | null = remoteTop
      ? resolveNavTab(remoteTop.secondary_tab)
      : "lab";
    const heroSecondaryLabel = heroSecondaryTab
      ? remoteTop?.secondary_label?.trim() || defaultSecondaryTabLabel(heroSecondaryTab)
      : null;

    const badgeIcon = isAlertVisual ? (
      <AlertTriangle size={bannerSize === "hero" ? 14 : 13} strokeWidth={2.2} />
    ) : remoteTop ? (
      <Sparkles size={13} strokeWidth={2.1} />
    ) : (
      <FlaskConical size={13} strokeWidth={2.1} />
    );

    const actionsEl = (heroCtaUrl || heroSecondaryTab) && (
      <div className="v2-hero-actions">
        {heroCtaUrl && heroCtaLabel && (
          <button
            type="button"
            className="btn btn-primary v2-hero-cta-primary"
            onClick={() => onOpenExternalUrl(heroCtaUrl)}
          >
            <ExternalLink size={bannerSize === "compact" ? 12 : 14} strokeWidth={2} />
            <span>{heroCtaLabel}</span>
          </button>
        )}
        {heroSecondaryTab && heroSecondaryLabel && (
          <button
            type="button"
            className="btn v2-hero-cta-secondary"
            onClick={() => onNavigate(heroSecondaryTab)}
          >
            <FlaskConical size={bannerSize === "compact" ? 12 : 13} strokeWidth={1.9} />
            <span>{heroSecondaryLabel}</span>
          </button>
        )}
      </div>
    );

    return (
      <section
        className={`v2-hero-card banner-color-${bannerColor} banner-size-${bannerSize}`}
        role={bannerColor === "red" ? "alert" : "region"}
        aria-label={heroHeadline}
      >
        <button
          type="button"
          className="icon-btn v2-hero-dismiss"
          onClick={() => onDismissBanner(topBannerId)}
          title="Dismiss banner"
          aria-label="Dismiss announcement banner"
        >
          <X size={bannerSize === "compact" ? 13 : 15} />
        </button>
        <div className="v2-hero-body">
          {bannerSize === "compact" ? (
            <>
              <div className="v2-hero-compact-copy">
                <span className="v2-hero-badge mono">
                  {badgeIcon}
                  <span>{heroBadge}</span>
                </span>
                <strong className="v2-hero-headline">{heroHeadline}</strong>
                {heroSubtitle && <span className="v2-hero-subtitle">{heroSubtitle}</span>}
              </div>
              {actionsEl}
            </>
          ) : (
            <>
              <span className="v2-hero-badge mono">
                {badgeIcon}
                <span>{heroBadge}</span>
              </span>
              <h2
                className="v2-hero-headline"
                style={
                  bannerSize === "hero" && isAlertVisual
                    ? { display: "inline-flex", alignItems: "center", gap: 9 }
                    : undefined
                }
              >
                {bannerSize === "hero" && isAlertVisual && (
                  <AlertTriangle
                    size={22}
                    strokeWidth={2.3}
                    style={{
                      color: bannerColor === "red" ? "#f87171" : "#fbbf24",
                      flexShrink: 0,
                    }}
                  />
                )}
                <span>{heroHeadline}</span>
              </h2>
              {heroSubtitle && <p className="v2-hero-subtitle">{heroSubtitle}</p>}
              {actionsEl}
            </>
          )}
        </div>
      </section>
    );
  };

  const renderInlineGlobalAdvisoryCard = () => {
    if (!showInlineAnnouncement || !inlineGlobalAdvisory || !inlineBannerId) {
      return null;
    }
    const gb = inlineGlobalAdvisory;
    const inlineColor = resolveBannerColor(gb.color, gb.severity, "blue");
    const inlineSize = resolveBannerSize(gb.size, gb.severity, "normal");
    const rawUrl = gb.cta_url?.trim() || "";
    const ctaUrl = rawUrl.startsWith("https://") || rawUrl.startsWith("http://") ? rawUrl : null;
    const ctaLabel = gb.cta_label?.trim() || (ctaUrl ? "Learn More" : null);
    const secTab = resolveNavTab(gb.secondary_tab);
    const secLabel = secTab ? gb.secondary_label?.trim() || defaultSecondaryTabLabel(secTab) : null;

    return (
      <section
        className={`v2-hero-card banner-color-${inlineColor} banner-size-${inlineSize}`}
        role={inlineColor === "red" ? "alert" : "status"}
      >
        <button
          type="button"
          className="icon-btn v2-hero-dismiss"
          onClick={() => onDismissBanner(inlineBannerId)}
          title="Dismiss banner"
          aria-label="Dismiss notification banner"
        >
          <X size={inlineSize === "compact" ? 13 : 15} />
        </button>
        <div className="v2-hero-body">
          {inlineSize === "compact" ? (
            <>
              <div className="v2-hero-compact-copy">
                {gb.badge?.trim() && <span className="v2-hero-badge mono">{gb.badge.trim()}</span>}
                {gb.title?.trim() && <strong className="v2-hero-headline">{gb.title.trim()}</strong>}
                <span className="v2-hero-subtitle">{gb.message}</span>
              </div>
              {(ctaUrl || secTab) && (
                <div className="v2-hero-actions">
                  {ctaUrl && ctaLabel && (
                    <button
                      type="button"
                      className="btn btn-primary v2-hero-cta-primary"
                      onClick={() => onOpenExternalUrl(ctaUrl)}
                    >
                      <ExternalLink size={12} strokeWidth={2} />
                      <span>{ctaLabel}</span>
                    </button>
                  )}
                  {secTab && secLabel && (
                    <button
                      type="button"
                      className="btn v2-hero-cta-secondary"
                      onClick={() => onNavigate(secTab)}
                    >
                      <span>{secLabel}</span>
                    </button>
                  )}
                </div>
              )}
            </>
          ) : (
            <>
              {gb.badge?.trim() && (
                <span className="v2-hero-badge mono">
                  {(inlineColor === "red" || inlineColor === "amber") && (
                    <AlertTriangle size={13} strokeWidth={2.2} />
                  )}
                  <span>{gb.badge.trim()}</span>
                </span>
              )}
              {gb.title?.trim() && (
                <h3
                  className="v2-hero-headline"
                  style={
                    inlineSize === "hero" && (inlineColor === "red" || inlineColor === "amber")
                      ? { display: "inline-flex", alignItems: "center", gap: 8 }
                      : undefined
                  }
                >
                  {inlineSize === "hero" && (inlineColor === "red" || inlineColor === "amber") && (
                    <AlertTriangle
                      size={20}
                      strokeWidth={2.3}
                      style={{
                        color: inlineColor === "red" ? "#f87171" : "#fbbf24",
                        flexShrink: 0,
                      }}
                    />
                  )}
                  <span>{gb.title.trim()}</span>
                </h3>
              )}
              <p className="v2-hero-subtitle">{gb.message}</p>
              {(ctaUrl || secTab) && (
                <div className="v2-hero-actions">
                  {ctaUrl && ctaLabel && (
                    <button
                      type="button"
                      className="btn btn-primary v2-hero-cta-primary"
                      onClick={() => onOpenExternalUrl(ctaUrl)}
                    >
                      <ExternalLink size={14} strokeWidth={2} />
                      <span>{ctaLabel}</span>
                    </button>
                  )}
                  {secTab && secLabel && (
                    <button
                      type="button"
                      className="btn v2-hero-cta-secondary"
                      onClick={() => onNavigate(secTab)}
                    >
                      <span>{secLabel}</span>
                    </button>
                  )}
                </div>
              )}
            </>
          )}
        </div>
      </section>
    );
  };

  const hasStackedAnnouncements =
    (!isEmergencyTopAdvisory && showTopAnnouncement) || showInlineAnnouncement;

  return (
    <>
      {gpuLacksMeshShaders && !isBannerDismissed(gpuCompatBannerId) && (
        <div className="gpu-compat-wrap">
          <section
            className="gpu-compat-banner"
            role="alert"
            aria-label="GPU DirectX 12 Mesh Shaders compatibility warning"
          >
            <div className="gpu-compat-head">
              <AlertTriangle size={20} strokeWidth={2} className="gpu-compat-icon" />
              <div className="gpu-compat-body">
                <div className="gpu-compat-title-row">
                  <span className="gpu-compat-tag mono">
                    GPU WARNING · FEATURE LEVEL 12_2 REQUIRED
                  </span>
                  <strong className="gpu-compat-title">
                    {selectedGpu.name} does not support DirectX 12 Mesh Shaders
                  </strong>
                </div>
                <p className="gpu-compat-desc">
                  MiniXS currently requires a GPU with <strong>DirectX 12 Feature Level 12_2</strong>{" "}
                  and hardware <strong>Mesh Shaders</strong> (NVIDIA RTX 20-series+, AMD Radeon RX
                  6000+ / RDNA 2+, or Intel Arc). Older GPUs such as GTX 9xx/10xx and Radeon RX
                  400/500/5000 are not currently supported and will fail to render or exit on launch.
                  {compatibleAltGpu && (
                    <>
                      {" "}
                      A compatible GPU (<strong className="mono">{compatibleAltGpu.name}</strong>)
                      was also detected — select it in <strong>Settings &rarr; GPU Adapter</strong>.
                    </>
                  )}
                </p>
              </div>
              <div style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
                {compatibleAltGpu && (
                  <button
                    type="button"
                    className="btn"
                    onClick={() => onNavigate("settings")}
                  >
                    Switch GPU
                  </button>
                )}
                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => onDismissBanner(gpuCompatBannerId)}
                  title="Dismiss warning"
                  aria-label="Dismiss GPU compatibility warning"
                >
                  <X size={14} />
                </button>
              </div>
            </div>
          </section>
        </div>
      )}

      {(miniViUpdateRelease != null || launcherUpdate?.update_available) && (
        <div className="update-banner-stack">
          <section
            className="update-banner"
            aria-label="Updates available"
            style={{ display: "flex", flexDirection: "column", gap: 12 }}
          >
            <div className="update-banner-eyebrow-row">
              <span className="update-banner-eyebrow mono">Updates Available</span>
            </div>

            {miniViUpdateRelease && activeBuild && (
              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <div className="update-banner-row">
                  <div className="update-banner-main">
                    <div className="update-banner-head">
                      <ArrowUpCircle size={16} strokeWidth={1.75} className="update-banner-icon" />
                      <strong className="update-banner-title">
                        MiniXS Engine:{" "}
                        <span className="mono">{miniViUpdateRelease.tag_name}</span>{" "}
                        <span className="update-banner-current">
                          (installed: <span className="mono">{activeBuild.version}</span>)
                        </span>
                      </strong>
                    </div>
                    <div className="update-banner-sub">
                      <span>
                        {miniViUpdateSummary ??
                          "Latest stable MiniXS release verified via SHA-256."}
                      </span>
                      {miniViUpdateRelease.body?.trim() && (
                        <button
                          type="button"
                          className="update-banner-link"
                          onClick={() => setShowMiniViNotes((v) => !v)}
                        >
                          {showMiniViNotes ? (
                            <ChevronDown size={13} strokeWidth={1.75} />
                          ) : (
                            <ChevronRight size={13} strokeWidth={1.75} />
                          )}
                          <span>{showMiniViNotes ? "Hide notes" : "Release notes"}</span>
                        </button>
                      )}
                      <button
                        type="button"
                        className="update-banner-link"
                        onClick={() => onOpenWhatsNew("minivi")}
                      >
                        <Sparkles size={12} strokeWidth={1.75} />
                        <span>What&apos;s New</span>
                      </button>
                      {miniViUpdateRelease.html_url && (
                        <button
                          type="button"
                          className="update-banner-link"
                          onClick={() => onOpenExternalUrl(miniViUpdateRelease.html_url)}
                        >
                          <ExternalLink size={12} strokeWidth={1.75} />
                          <span>GitHub</span>
                        </button>
                      )}
                    </div>
                  </div>

                  <div className="update-banner-actions">
                    <button
                      type="button"
                      className="btn btn-primary"
                      disabled={isBusy || isInstallingMiniViUpdate}
                      onClick={handleDownloadAndSwitchMiniVi}
                      title={
                        installedMiniViUpdateBuild
                          ? `Switch active build to ${miniViUpdateRelease.tag_name}`
                          : `Download ${miniViUpdateRelease.tag_name}, verify SHA-256, and select it`
                      }
                    >
                      <Download size={14} strokeWidth={1.75} />
                      <span>
                        {isInstallingMiniViUpdate
                          ? buildProgress?.message || "Downloading & verifying..."
                          : installedMiniViUpdateBuild
                          ? `Switch to ${miniViUpdateRelease.tag_name}`
                          : "Download & Switch"}
                      </span>
                    </button>
                  </div>
                </div>

                {showMiniViNotes && miniViUpdateRelease.body?.trim() && (
                  <pre className="update-banner-notes mono">{miniViUpdateRelease.body.trim()}</pre>
                )}
              </div>
            )}

            {miniViUpdateRelease && activeBuild && launcherUpdate?.update_available && (
              <div className="update-banner-divider" />
            )}

            {launcherUpdate?.update_available && (
              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <div className="update-banner-row">
                  <div className="update-banner-main">
                    <div className="update-banner-head">
                      <Download size={16} strokeWidth={1.75} className="update-banner-icon" />
                      <strong className="update-banner-title">
                        MiniXS Launcher:{" "}
                        <span className="mono">v{launcherUpdate.latest_version}</span>{" "}
                        <span className="update-banner-current">
                          (installed: <span className="mono">v{launcherVersion}</span>)
                        </span>
                      </strong>
                    </div>
                    <div className="update-banner-sub">
                      <span>
                        {launcherUpdateSummary ??
                          "Includes the latest launcher fixes, telemetry, and compatibility updates."}
                      </span>
                      {launcherUpdate.notes?.trim() && (
                        <button
                          type="button"
                          className="update-banner-link"
                          onClick={() => setShowLauncherNotes((v) => !v)}
                        >
                          {showLauncherNotes ? (
                            <ChevronDown size={13} strokeWidth={1.75} />
                          ) : (
                            <ChevronRight size={13} strokeWidth={1.75} />
                          )}
                          <span>{showLauncherNotes ? "Hide notes" : "Release notes"}</span>
                        </button>
                      )}
                      <button
                        type="button"
                        className="update-banner-link"
                        onClick={() => onOpenWhatsNew("launcher")}
                      >
                        <Sparkles size={12} strokeWidth={1.75} />
                        <span>What&apos;s New</span>
                      </button>
                      {launcherUpdate.release_url && (
                        <button
                          type="button"
                          className="update-banner-link"
                          onClick={() => onOpenExternalUrl(launcherUpdate.release_url)}
                        >
                          <ExternalLink size={12} strokeWidth={1.75} />
                          <span>GitHub</span>
                        </button>
                      )}
                    </div>
                  </div>

                  <div className="update-banner-actions">
                    <button
                      type="button"
                      className="btn btn-primary"
                      disabled={
                        launcherUpdateProgress != null ||
                        (launcherUpdate.can_auto_update && isBusy)
                      }
                      onClick={onInstallSelfUpdate}
                      title={
                        launcherUpdate.can_auto_update && isBusy
                          ? "Close the running game before updating the launcher (otherwise active session logs/telemetry won't be captured)."
                          : launcherUpdate.can_auto_update
                          ? `Download, verify SHA-256, and restart into v${launcherUpdate.latest_version}`
                          : `Open release page for v${launcherUpdate.latest_version}`
                      }
                    >
                      <Download size={14} strokeWidth={1.75} />
                      <span>
                        {launcherUpdateProgress
                          ? launcherUpdateProgress.message
                          : launcherUpdate.can_auto_update
                          ? "Update & Restart"
                          : `Open v${launcherUpdate.latest_version}`}
                      </span>
                    </button>
                  </div>
                </div>

                {launcherUpdate.can_auto_update && isBusy && (
                  <div className="update-banner-running-note" role="status">
                    <AlertTriangle size={13} strokeWidth={1.75} />
                    <span>
                      Close the running game before updating the launcher (otherwise active session
                      logs/telemetry won&apos;t be captured).
                    </span>
                  </div>
                )}

                {showLauncherNotes && launcherUpdate.notes?.trim() && (
                  <pre className="update-banner-notes mono">{launcherUpdate.notes.trim()}</pre>
                )}
              </div>
            )}
          </section>
        </div>
      )}

      {labRunReady && (
        <div className="lab-ready-wrap">
          <section className="lab-ready-banner" role="status" aria-label="PortWatch Lab run ready">
            <div className="lab-ready-main">
              <FlaskConical size={16} strokeWidth={1.9} className="lab-ready-icon" />
              <div>
                <strong className="lab-ready-title">
                  PortWatch Lab run recorded &mdash; ready to submit!
                </strong>
                <div className="lab-ready-sub mono">
                  {labRunReady.minivi_version}
                  {" · "}
                  {labRunReady.preset === "portwatch-rt" ? "RT On" : "RT Off"}
                  {labRunReady.avg_fps != null ? ` · ${labRunReady.avg_fps.toFixed(1)} FPS avg` : ""}
                  {` · ${Math.max(1, Math.round(labRunReady.duration_secs / 60))}m recorded`}
                  {labRunReady.presentmon_ready ? " · PresentMon CSV Ready" : ""}
                </div>
              </div>
            </div>
            <div className="lab-ready-actions">
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => onOpenLabRunReady(labRunReady.run_id)}
              >
                Open Lab Runs
              </button>
              <button
                type="button"
                className="icon-btn"
                onClick={onDismissLabRunReady}
                title="Dismiss"
                aria-label="Dismiss Lab run ready banner"
              >
                <X size={14} />
              </button>
            </div>
          </section>
        </div>
      )}

      {lowCommitWarning && !isBannerDismissed("builtin:windows-commit-warn") && (
        <div className="commit-warn-wrap">
          <section className="commit-warn-banner" role="status" aria-label="Windows virtual memory warning">
            <AlertTriangle size={15} strokeWidth={1.85} className="commit-warn-icon" />
            <div className="commit-warn-body">
              <strong>{lowCommitWarning.label}:</strong> {lowCommitWarning.detail}
            </div>
            <button
              type="button"
              className="btn"
              onClick={() => onNavigate("setup")}
              style={{ flexShrink: 0 }}
            >
              View Setup
            </button>
            <button
              type="button"
              className="icon-btn"
              onClick={() => onDismissBanner("builtin:windows-commit-warn")}
              title="Dismiss warning"
              aria-label="Dismiss virtual memory warning"
            >
              <X size={13} />
            </button>
          </section>
        </div>
      )}

      {/* Only emergency red/amber remote top advisories appear above the Play hero */}
      {isEmergencyTopAdvisory && showTopAnnouncement && (
        <div className="v2-dev-notice-wrap">{renderPortWatchOrTopCard()}</div>
      )}

      {/* Editorial Full-Bleed Launcher Cover */}
      <section className="play-cover">
        <svg
          className="cover-art"
          viewBox="0 0 1200 320"
          preserveAspectRatio="xMidYMid slice"
          aria-hidden="true"
        >
          <rect width="1200" height="320" fill="var(--cover-base)" />
          <polygon points="0,320 0,210 380,150 760,225 1200,130 1200,320" fill="var(--cover-layer-1)" />
          <polygon points="0,320 0,260 440,215 880,268 1200,195 1200,320" fill="var(--cover-layer-2)" />
          <line x1="0" y1="210" x2="380" y2="150" stroke="var(--cover-stroke)" strokeWidth="1" />
          <line x1="380" y1="150" x2="760" y2="225" stroke="var(--cover-stroke)" strokeWidth="1" />
          <line x1="760" y1="225" x2="1200" y2="130" stroke="var(--cover-stroke)" strokeWidth="1" />
          <path
            d="M930 48 L1012 228 L1042 228 L1124 48 L1085 48 L1027 178 L969 48 Z"
            fill="rgba(255,255,255,0.035)"
          />
        </svg>

        {suppressPrereleaseWarning &&
          isActiveTestPrerelease &&
          !isBannerDismissed("builtin:tester-pill") && (
          <div className="cover-top">
            <span className="lab-badge accent" style={{ gap: 5 }}>
              <span>Tester Preview Build</span>
              <button
                type="button"
                onClick={() => onDismissBanner("builtin:tester-pill")}
                title="Dismiss pill"
                aria-label="Dismiss Tester Preview Build pill"
                style={{
                  background: "none",
                  border: "none",
                  color: "inherit",
                  padding: 0,
                  cursor: "pointer",
                  display: "inline-flex",
                  alignItems: "center",
                  opacity: 0.8,
                }}
              >
                <X size={10} />
              </button>
            </span>
          </div>
        )}

        <div className="cover-hero">
          <div>
            <h1 className="cover-title">MiniXS</h1>
            <div className="cover-meta">
              <span>{summaryParts.join("  ·  ")}</span>
              <span className="cover-meta-sep">|</span>
              <button
                type="button"
                className="btn-ghost"
                style={{
                  border: "none",
                  background: "none",
                  color: "#93c5fd",
                  cursor: "pointer",
                  padding: 0,
                  fontSize: 12.5,
                }}
                onClick={() => onNavigate("settings")}
              >
                Configure
              </button>
            </div>
          </div>
        </div>
      </section>

      {/* Docked Launch Bar */}
      <section className="launch-dock">
        {showStatusPill && (
          <div className="launch-status-row" role="status">
            <span className="launch-status-prefix">Status:</span>
            <div
              className={`launch-status-pill ${
                isErrorStatus ? "is-err" : st.dot ? `is-${st.dot}` : "is-ok"
              }`}
            >
              {isErrorStatus ? (
                <button
                  type="button"
                  className="launch-status-main clickable"
                  onClick={() => onNavigate("logs")}
                  title="Click to inspect Console & Logs and MiniXS Doctor summary"
                >
                  <span className={`dot ${st.dot}`} />
                  <span>{st.label}</span>
                  <span className="launch-status-link-hint">Open Logs &rarr;</span>
                </button>
              ) : (
                <span className="launch-status-main">
                  <span className={`dot ${st.dot}`} />
                  <span>{st.label}</span>
                </span>
              )}
              <button
                type="button"
                className="launch-status-dismiss"
                onClick={() => setDismissedStatusKey(statusKey)}
                title="Dismiss status"
                aria-label="Dismiss status notification"
              >
                <X size={11} />
              </button>
            </div>
          </div>
        )}

        <div className="launch-dock-controls">
          {isBusy ? (
            <>
              <button type="button" className="play-cta stop" onClick={onStopProcess}>
                <Square size={14} fill="currentColor" />
                <span>Stop</span>
              </button>
              {processStatus.phase === "running" && (
                <>
                  {isWindows && (
                  <>
                  <button
                    type="button"
                    className="btn"
                    disabled={capturingScreenshot}
                    onClick={onCaptureScreenshot}
                    title="Capture full-resolution PNG screenshot of MiniXS (or press F12 in-game)"
                  >
                    <Camera size={13} />
                    <span>{capturingScreenshot ? "Saving..." : "F12 Shot"}</span>
                  </button>
                  {presentMonRecording.active ? (
                    <button
                      type="button"
                      className="btn pm-rec-btn active"
                      disabled={togglingPresentMon}
                      onClick={onStopPresentMon}
                      title="Stop PresentMon capture and save the untouched CSV (or press F9 in-game)"
                    >
                      <span className="pm-rec-dot" aria-hidden="true" />
                      <span className="mono">
                        {togglingPresentMon
                          ? "Stopping..."
                          : `Recording · ${recordingElapsedLabel} (Stop F9)`}
                      </span>
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="btn pm-rec-btn"
                      disabled={togglingPresentMon}
                      onClick={onStartPresentMon}
                      title="Start clean in-world PresentMon CSV capture (or press F9 once in-world)"
                    >
                      <Activity size={13} />
                      <span>
                        {togglingPresentMon ? "Starting..." : "Start PresentMon (F9)"}
                      </span>
                    </button>
                  )}
                  </>
                  )}
                </>
              )}
            </>
          ) : !activeBuild ? (
            <button
              type="button"
              className="play-cta"
              disabled={Boolean(installingReleaseTag) || buildProgress != null}
              onClick={() => {
                const target = recommendedRelease ?? effectiveReleases[0] ?? null;
                if (target?.exe_asset) {
                  onInstallRelease(target);
                } else {
                  onFetchReleases();
                }
              }}
              title="Download and install the latest official MiniXS build from GitHub"
            >
              <Download size={15} strokeWidth={2.1} />
              <span>
                {installingReleaseTag
                  ? `Downloading ${installingReleaseTag}...`
                  : recommendedRelease
                  ? `Download MiniXS ${recommendedRelease.tag_name}`
                  : releasesLoading
                  ? "Checking MiniXS Releases..."
                  : "Download MiniXS v2.1.0"}
              </span>
            </button>
          ) : (
            <button
              type="button"
              className="play-cta"
              disabled={!preflight.ready_to_play}
              onClick={onLaunchPlay}
            >
              <Play size={15} fill="currentColor" />
              <span>Play</span>
            </button>
          )}

          <div className="build-version-group">
            <select
              aria-label="Active build"
              className="select mono build-version-select"
              value={config.active_build_id ?? ""}
              onChange={(e) => {
                if (e.target.value === "__download_another__") {
                  setPaneMode("releases");
                  setVersionPickerOpen(true);
                  window.requestAnimationFrame(() => {
                    releasesPaneRef.current?.scrollIntoView({ behavior: "smooth", block: "start" });
                  });
                  return;
                }
                if (e.target.value) {
                  onSelectBuild(e.target.value);
                }
              }}
              disabled={isBusy}
              title={
                isBusy
                  ? "Stop the running game or task before switching MiniXS builds"
                  : "Switch installed MiniXS build or choose '+ Download another build...'"
              }
            >
              {config.builds.length === 0 ? (
                <option value="">No build selected</option>
              ) : (
                config.builds.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.source === "github" ? b.version : b.name}
                  </option>
                ))
              )}
              <option value="__download_another__">+ Download another build...</option>
            </select>
            <span className="build-version-divider" aria-hidden="true" />
            <button
              type="button"
              className="build-whats-new-btn"
              onClick={() => onOpenWhatsNew()}
              title="Plain-English highlights for the Launcher and latest MiniXS build"
            >
              <Sparkles size={12} strokeWidth={1.75} />
              <span>What&apos;s New</span>
              {hasUnreadWhatsNew && <span className="whats-new-dot" aria-label="Unread updates" />}
            </button>
          </div>

          <select
            aria-label="Launch profile"
            className="select"
            style={{ minWidth: 175 }}
            value={config.active_profile_id}
            onChange={(e) => onSelectProfile(e.target.value)}
            disabled={isBusy}
          >
            {config.profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>

          {onAutoTuneForPc && (
            <button
              type="button"
              className={!config.auto_settings_applied ? "btn" : "btn btn-ghost"}
              style={
                !config.auto_settings_applied
                  ? { borderColor: "var(--accent)", color: "var(--text)" }
                  : undefined
              }
              onClick={onAutoTuneForPc}
              disabled={isBusy || autoTuning}
              title={`Automatically tune resolution, RT, DXGI Auto Stream Budget, and Frame Generation backend for ${selectedGpu.name} (${selectedGpu.vram_gb_label} / ${hardware.system_ram_gb_label} RAM)`}
            >
              <Sparkles size={13} />
              <span>{autoTuning ? "Tuning..." : "Auto-Tune for My PC"}</span>
            </button>
          )}

          <button
            type="button"
            className="btn btn-ghost"
            onClick={onAddLocalBuild}
            disabled={isBusy}
            title="Select a local MiniXS.exe or MiniVI.exe (or legacy victory.exe)"
          >
            <FolderOpen size={13} />
            <span>Local Exe</span>
          </button>
        </div>

        <MemoryBudgetBar
          settings={config.launch_settings}
          hardware={hardware}
          isWindows={isWindows}
          variant="compact"
        />

        <div className="playability-action-bar" role="region" aria-label="GPU Playability Results">
          <div className="playability-action-meta">
            <Activity size={13} strokeWidth={1.85} className="playability-action-icon" />
            <span className="playability-action-label">Playability</span>
            {playabilityAction.mode === "matched" ? (
              <span className="playability-action-summary mono">
                {playabilityAction.matched.avg_fps > 0
                  ? `${playabilityAction.matched.avg_fps.toFixed(1)} FPS avg`
                  : null}
                {playabilityAction.matched.avg_fps > 0 && playabilityAction.matched.grade
                  ? " · "
                  : null}
                {playabilityAction.matched.grade || null}
              </span>
            ) : (
              <span className="playability-action-summary">
                Real community FPS &amp; stability reports by GPU
              </span>
            )}
          </div>
          <div className="playability-action-buttons">
            <button
              type="button"
              className="btn btn-primary playability-action-btn"
              onClick={() => onOpenExternalUrl(playabilityAction.primaryUrl)}
              title={
                playabilityAction.mode === "matched"
                  ? `View community MiniXS benchmarks for ${playabilityAction.matched.gpu}`
                  : "Browse community MiniXS benchmarks for all GPUs"
              }
            >
              <ExternalLink size={12} strokeWidth={2} />
              <span>{playabilityAction.primaryLabel}</span>
            </button>
            {playabilityAction.mode === "matched" && (
              <button
                type="button"
                className="btn playability-action-btn"
                onClick={() => onOpenExternalUrl(playabilityAction.secondaryUrl)}
                title="Browse community MiniXS benchmarks across all GPUs"
              >
                <ExternalLink size={12} strokeWidth={1.85} />
                <span>{playabilityAction.secondaryLabel}</span>
              </button>
            )}
          </div>
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
          {!isBusy && !activeBuild && (
            <span style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
              No MiniXS build installed yet &mdash; click{" "}
              <strong>
                {recommendedRelease ? `Download MiniXS ${recommendedRelease.tag_name}` : "Download MiniXS v2.1.0"}
              </strong>{" "}
              to install automatically, or pick a <strong>Local Exe</strong>.
            </span>
          )}
          {!isBusy && activeBuild && preflight.ready_to_play && (
            <span
              style={{ fontSize: 11.5, color: "var(--text-muted)" }}
              title="Shaders compile automatically in the background and stay cached across launches."
            >
              Shaders compile in the background on new builds (2&ndash;3 min); repeat launches start fast.
            </span>
          )}
          {!preflight.ready_to_play && activeBuild && (
            <button type="button" className="btn" onClick={() => onNavigate("setup")}>
              Finish Setup
            </button>
          )}
          {isErrorStatus && !showStatusPill && (
            <button type="button" className="btn" onClick={() => onNavigate("logs")}>
              Inspect Crash Log
            </button>
          )}
          {!remoteTopAdvisory && !showTopAnnouncement && (
            <button
              type="button"
              className="btn btn-ghost"
              style={{ marginLeft: "auto", height: 24, padding: "0 8px", fontSize: 11.5 }}
              onClick={() => onNavigate("lab")}
              title="Open PortWatch Lab benchmarking runs"
            >
              <FlaskConical size={12} strokeWidth={1.85} />
              <span>PortWatch Lab</span>
            </button>
          )}
        </div>
      </section>

      {preloadProgress?.active && (
        <div style={{ padding: "12px 24px 0" }}>
          <PreloadProgressBar
            progress={preloadProgress}
            onStop={onStopProcess}
            onSkip={onSkipWarmup}
          />
        </div>
      )}

      {showLiveShaderWait && (
        <div style={{ padding: "12px 24px 0" }}>
          <div className="preload-banner">
            <div className="preload-banner-top">
              <div className="preload-banner-title">
                <span className="dot busy" />
                <span>Compiling Shaders &amp; Pipelines</span>
              </div>
              <span className="mono" style={{ fontSize: 11.5, color: "var(--text-secondary)" }}>
                Active session
              </span>
            </div>
            <div className="preload-track" role="progressbar" aria-label="Shader compilation in progress">
              <div className="preload-fill indeterminate" />
            </div>
            <ShaderCompileWaitNotice />
          </div>
        </div>
      )}

      {!isBusy && lastCrashDoctor && (
        <div style={{ padding: "12px 24px 0" }}>
          <section className="play-doctor-banner" role="alert" aria-label="MiniXS Doctor crash summary">
            <div className="play-doctor-main">
              <div className="play-doctor-head">
                <Stethoscope size={16} strokeWidth={2} className="play-doctor-icon" />
                <span className="play-doctor-code mono">{lastCrashDoctor.primary_code}</span>
                <strong className="play-doctor-title">{lastCrashDoctor.title}</strong>
              </div>
              <p className="play-doctor-summary">{lastCrashDoctor.summary}</p>
            </div>
            <div className="play-doctor-actions">
              {onOpenDoctorReport && (
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ height: 28, padding: "0 11px", fontSize: 12 }}
                  onClick={() => onOpenDoctorReport(lastCrashDoctor)}
                >
                  <Stethoscope size={13} />
                  <span>View Fix Steps</span>
                </button>
              )}
              {onCopyDoctorReport && (
                <button
                  type="button"
                  className="btn"
                  style={{ height: 28, padding: "0 10px", fontSize: 12 }}
                  onClick={async () => {
                    await onCopyDoctorReport(lastCrashDoctor);
                    setCopiedDoctorCrash(true);
                    window.setTimeout(() => setCopiedDoctorCrash(false), 1800);
                  }}
                >
                  {copiedDoctorCrash ? <Check size={13} /> : <Copy size={13} />}
                  <span>{copiedDoctorCrash ? "Copied!" : "Copy Report"}</span>
                </button>
              )}
              {onExportReportZip && (
                <button
                  type="button"
                  className="btn"
                  style={{ height: 28, padding: "0 10px", fontSize: 12 }}
                  onClick={onExportReportZip}
                >
                  <FileArchive size={13} />
                  <span>Export Sanitized Zip</span>
                </button>
              )}
              {onDismissLastCrashDoctor && (
                <button
                  type="button"
                  className="icon-btn"
                  onClick={onDismissLastCrashDoctor}
                  title="Dismiss crash summary"
                  aria-label="Dismiss crash summary"
                >
                  <X size={14} />
                </button>
              )}
            </div>
          </section>
        </div>
      )}

      {/* 1-Click NVIDIA Shader Heap Fix (MiniXS.exe) Prompt — prevents 0x887A0005 crashes */}
      {!isBusy && activeBuild && nvShaderHeapWarning && !isBannerDismissed("builtin:nv-heap-banner") && (
        <div style={{ padding: "10px 24px 0" }}>
          <div
            className="notice-strip warn"
            role="status"
            aria-label="NVIDIA Shader Heap Fix recommended"
            style={{ justifyContent: "space-between", gap: 10, flexWrap: "wrap" }}
          >
            <div style={{ display: "flex", alignItems: "flex-start", gap: 8, flex: 1, minWidth: 260 }}>
              <AlertTriangle
                size={15}
                strokeWidth={1.9}
                style={{ color: "var(--warn)", flexShrink: 0, marginTop: 1 }}
              />
              <span style={{ fontSize: 12, color: "var(--text-secondary)", lineHeight: 1.45 }}>
                <strong style={{ color: "var(--text-primary)" }}>
                  NVIDIA Shader Heap Fix: {nvShaderHeapWarning.summary}
                </strong>{" "}
                Click once to apply <span className="mono">nv-profile --mb 2048</span> via Admin
                UAC so NVIDIA raises its shader heap from 512 MB to 2048 MB.
              </span>
            </div>
            <div style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
              <button
                type="button"
                className="btn btn-primary"
                style={{ height: 27, padding: "0 11px", fontSize: 11.5 }}
                onClick={onApplyNvShaderHeap}
                title={nvShaderHeapWarning.detail}
              >
                Apply Shader Heap Fix (Admin)
              </button>
              <button
                type="button"
                className="icon-btn"
                onClick={() => onDismissBanner("builtin:nv-heap-banner")}
                title="Dismiss"
                aria-label="Dismiss NVIDIA Shader Heap Fix prompt"
              >
                <X size={13} />
              </button>
            </div>
          </div>
        </div>
      )}

      {/* 1-Click 8 GB VRAM / 16 GB RAM Safe Profile Prompt & Active Reminder */}
      {!isBusy &&
        config.active_profile_id === "safe-8gb-16gb" && (() => {
          const activeExeName =
            activeBuild?.exe_path.split(/[\\/]/).pop() ?? "MiniXS.exe";
          const isSafeNv1024Applied = Boolean(
            config.nv_shader_heap_applied_exe &&
              config.nv_shader_heap_applied_exe.trim().toLowerCase() ===
                activeExeName.toLowerCase() &&
              config.nv_shader_heap_applied_mb === 1024
          );
          return (
            <div style={{ padding: "10px 24px 0" }}>
              <div
                className="notice-strip"
                role="status"
                style={{ justifyContent: "space-between", gap: 10, flexWrap: "wrap" }}
              >
                <div style={{ display: "flex", alignItems: "flex-start", gap: 8, flex: 1, minWidth: 260 }}>
                  <Info size={15} strokeWidth={1.9} style={{ color: "var(--accent)", flexShrink: 0, marginTop: 1 }} />
                  <span style={{ fontSize: 12, color: "var(--text-secondary)", lineHeight: 1.45 }}>
                    <strong style={{ color: "var(--text-primary)" }}>
                      8 GB VRAM / 16 GB RAM Safe Profile active
                    </strong>{" "}
                    (Series S &middot; {selectedGpu.supports_dlss ? "DLSS Quality" : "FSR Quality"} &middot; RT Off &middot;{" "}
                    {config.launch_settings.stream_budget_mb ? (
                      <span className="mono">
                        --stream-budget {config.launch_settings.stream_budget_mb}
                      </span>
                    ) : (
                      <span>Auto Stream Budget (DXGI Smart Memory)</span>
                    )}
                    ).
                    {isWindows && selectedGpu.vendor === "nvidia" && !isSafeNv1024Applied && (
                      <>
                        {" "}
                        Recommended on 16 GB RAM NVIDIA rigs: apply{" "}
                        <span className="mono">nv-profile --mb 1024</span> once to cap shader heap RAM.
                      </>
                    )}
                  </span>
                </div>
                {isWindows && selectedGpu.vendor === "nvidia" && activeBuild && (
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
                      title="Runs nv-profile --mb 1024 via UAC Administrator prompt (recommended for 8 GB VRAM + 16 GB RAM NVIDIA PCs)"
                    >
                      Apply nv-profile --mb 1024 (Admin)
                    </button>
                  )
                )}
              </div>
            </div>
          );
        })()}

      {!isBusy &&
        selectedGpu.vram_tier === "low8_gb" &&
        hardware.system_ram_mb > 0 &&
        hardware.system_ram_mb <= 18432 &&
        config.active_profile_id !== "safe-8gb-16gb" &&
        config.profiles.some((p) => p.id === "safe-8gb-16gb") &&
        !isBannerDismissed("builtin:safe-profile-tip") && (
          <div style={{ padding: "10px 24px 0" }}>
            <div
              className="notice-strip"
              role="status"
              style={{ justifyContent: "space-between", gap: 10, flexWrap: "wrap" }}
            >
              <div style={{ display: "flex", alignItems: "flex-start", gap: 8, flex: 1, minWidth: 260 }}>
                <Sparkles size={15} strokeWidth={1.9} style={{ color: "var(--accent)", flexShrink: 0, marginTop: 1 }} />
                <span style={{ fontSize: 12, color: "var(--text-secondary)", lineHeight: 1.45 }}>
                  <strong style={{ color: "var(--text-primary)" }}>
                    8 GB VRAM + 16 GB RAM rig detected ({selectedGpu.vram_gb_label} / {hardware.system_ram_gb_label}):
                  </strong>{" "}
                  Switch in 1 click to the <strong>8 GB VRAM / 16 GB RAM Safe</strong> profile
                  (Series S, {selectedGpu.supports_dlss ? "DLSS" : "FSR"} Quality,{" "}
                  Auto Stream Budget (DXGI Smart Memory)) for rock-solid memory headroom.
                </span>
              </div>
              <div style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ height: 27, padding: "0 11px", fontSize: 11.5 }}
                  onClick={() => onSelectProfile("safe-8gb-16gb")}
                >
                  Apply 8 GB / 16 GB Safe Profile
                </button>
                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => onDismissBanner("builtin:safe-profile-tip")}
                  title="Dismiss"
                  aria-label="Dismiss 8 GB VRAM / 16 GB RAM safe profile suggestion"
                >
                  <X size={13} />
                </button>
              </div>
            </div>
          </div>
        )}

      {!isBusy &&
        (config.active_profile_id === "portwatch-lab" ||
          config.active_profile_id === "portwatch-lab-rt") && (
          <div style={{ padding: "10px 24px 0", display: "flex", flexDirection: "column", gap: 8 }}>
            <div
              className="notice-strip"
              role="status"
              aria-label="PortWatch Lab clean-room isolation"
              style={{ justifyContent: "space-between", gap: 10, flexWrap: "wrap" }}
            >
              <div style={{ display: "flex", alignItems: "flex-start", gap: 8, flex: 1, minWidth: 260 }}>
                <FlaskConical
                  size={15}
                  strokeWidth={1.9}
                  style={{ color: "var(--accent)", flexShrink: 0, marginTop: 1 }}
                />
                <span style={{ fontSize: 12, color: "var(--text-secondary)", lineHeight: 1.45 }}>
                  <strong style={{ color: "var(--text-primary)" }}>
                    PortWatch Lab Isolation Active:
                  </strong>{" "}
                  Custom settings &amp; mods are temporarily bypassed for clean Lab reports (
                  <span className="mono">LARP_NO_MODS=1</span>) and automatically restored when you
                  switch profiles.
                </span>
              </div>
            </div>

            {modsState?.winmm_proxy_path && (
              <div
                className="notice-strip warn"
                role="alert"
                aria-label="winmm.dll proxy blocks PortWatch Lab run"
                style={{ justifyContent: "space-between", gap: 10, flexWrap: "wrap" }}
              >
                <div style={{ display: "flex", alignItems: "flex-start", gap: 8, flex: 1, minWidth: 260 }}>
                  <AlertTriangle
                    size={15}
                    strokeWidth={1.9}
                    style={{ color: "var(--warn)", flexShrink: 0, marginTop: 1 }}
                  />
                  <span style={{ fontSize: 12, color: "var(--text-secondary)", lineHeight: 1.45 }}>
                    <strong style={{ color: "var(--text-primary)" }}>
                      winmm.dll proxy detected beside MiniXS.exe:
                    </strong>{" "}
                    Windows loads <span className="mono">winmm.dll</span> even with{" "}
                    <span className="mono">LARP_NO_MODS=1</span>, so clean PortWatch Lab launches
                    are blocked until it is disabled or moved.
                  </span>
                </div>
                {onDisableWinmmProxy && (
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ height: 27, padding: "0 11px", fontSize: 11.5, flexShrink: 0 }}
                    disabled={modsBusy}
                    onClick={onDisableWinmmProxy}
                  >
                    {modsBusy ? "Disabling..." : "Disable winmm.dll (Safe Rename)"}
                  </button>
                )}
              </div>
            )}
          </div>
        )}

      {!isBusy &&
        (config.active_profile_id === "portwatch-lab" ||
          config.active_profile_id === "portwatch-lab-rt") &&
        presentMonStatus &&
        !presentMonStatus.etw_ready &&
        !isBannerDismissed("builtin:etw-presentmon-tip") && (
          <div style={{ padding: "10px 24px 0" }}>
            <div
              className="notice-strip warn"
              role="status"
              aria-label="Enable Silent PresentMon Capture"
              style={{ justifyContent: "space-between", gap: 10, flexWrap: "wrap" }}
            >
              <div
                style={{
                  display: "flex",
                  alignItems: "flex-start",
                  gap: 8,
                  flex: 1,
                  minWidth: 260,
                }}
              >
                <AlertTriangle
                  size={15}
                  strokeWidth={1.9}
                  style={{ color: "var(--warn)", flexShrink: 0, marginTop: 1 }}
                />
                <span style={{ fontSize: 12, color: "var(--text-secondary)", lineHeight: 1.45 }}>
                  <strong style={{ color: "var(--text-primary)" }}>
                    Lab Run selected — Silent PresentMon capture isn&apos;t enabled yet.
                  </strong>{" "}
                  One-time setup: adds your Windows user to{" "}
                  <span className="mono">Performance Log Users</span> so Lab Runs record frametimes
                  silently without future Admin prompts.
                </span>
              </div>
              <div style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ height: 27, padding: "0 11px", fontSize: 11.5 }}
                  onClick={onGrantPresentMonEtw}
                >
                  Enable Silent PresentMon Capture (one-time)
                </button>
                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => onDismissBanner("builtin:etw-presentmon-tip")}
                  title="Dismiss"
                  aria-label="Dismiss silent PresentMon capture prompt"
                >
                  <X size={13} />
                </button>
              </div>
            </div>
          </div>
        )}

      {isWindows && processStatus.phase === "running" && (
        <div className="pm-live-strip" role="status">
          {presentMonRecording.active ? (
            <>
              <span className="pm-rec-dot" aria-hidden="true" />
              <span>
                <strong className="mono">Recording PresentMon &middot; {recordingElapsedLabel}</strong>{" "}
                &mdash; Play 60s+ in-world for a verified CSV. Press{" "}
                <strong className="mono">F9</strong> again or close the game to finish.
              </span>
            </>
          ) : (
            <>
              <Activity size={14} strokeWidth={1.75} style={{ color: "var(--accent)", flexShrink: 0 }} />
              <span>
                <strong>Load into the world, then press{" "}
                <span className="mono">F9</span> to start recording</strong>{" "}
                (or click <strong>Start PresentMon</strong> above). Play 60s+ for a clean PresentMon
                CSV, then press <strong className="mono">F9</strong> again or close the game to finish.
              </span>
            </>
          )}
        </div>
      )}

      {showColdLaunchNotice && activeBuildVersion && (
        <div className="cold-warmup-wrap">
          <section
            className="cold-warmup-banner"
            aria-label="New build shader compile notice"
          >
            <div className="cold-warmup-head">
              <div className="cold-warmup-title-row">
                <Info size={16} strokeWidth={2} className="cold-warmup-icon" />
                <strong className="cold-warmup-title" style={{ fontSize: 13.5 }}>
                  New build or cleared cache &mdash; first-launch shader compilation can take{" "}
                  <span className="shader-wait-accent">5&ndash;30 minutes</span> (brief hitches are
                  normal until it finishes).
                </strong>
                <span className="cold-warmup-ver mono">{activeBuildVersion}</span>
              </div>
              <button
                type="button"
                className="icon-btn"
                title="Dismiss notice"
                aria-label="Dismiss shader compile notice"
                onClick={() => {
                  if (dontShowColdForVersion) {
                    onDismissColdLaunchNotice(activeBuildVersion);
                  } else {
                    setDismissedColdNoticeFor(activeBuildVersion);
                  }
                }}
              >
                <X size={14} />
              </button>
            </div>
            <div className="cold-warmup-footer" style={{ marginTop: 8 }}>
              <label className="cold-warmup-check">
                <input
                  type="checkbox"
                  checked={dontShowColdForVersion}
                  onChange={(e) => setDontShowColdForVersion(e.target.checked)}
                />
                <span>Don&apos;t show again for {activeBuildVersion}</span>
              </label>
              <div className="cold-warmup-actions">
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ height: 26, padding: "0 11px", fontSize: 11.5 }}
                  onClick={() => {
                    if (dontShowColdForVersion) {
                      onDismissColdLaunchNotice(activeBuildVersion);
                    } else {
                      setDismissedColdNoticeFor(activeBuildVersion);
                    }
                  }}
                >
                  Got it
                </button>
              </div>
            </div>
          </section>
        </div>
      )}

      {/* Unified Community & Announcement Cards Stack (below Play hero & launch controls) */}
      {hasStackedAnnouncements && (
        <div className={`play-announcements-stack${isGameRunning ? " is-running-dimmed" : ""}`}>
          {!isEmergencyTopAdvisory && renderPortWatchOrTopCard()}
          {renderInlineGlobalAdvisoryCard()}
        </div>
      )}

      {launcherSelfWarning &&
        launcherWarnBannerId &&
        !isBannerDismissed(launcherWarnBannerId) && (
        <div style={{ padding: "10px 24px 0" }}>
          <div
            className="notice-strip err"
            style={{ justifyContent: "space-between", gap: 12, flexWrap: "wrap" }}
          >
            <div style={{ display: "flex", flexDirection: "column", gap: 2, flex: 1 }}>
              <strong>Launcher Advisory (v{launcherVersion})</strong>
              <span style={{ color: "var(--text-secondary)", fontSize: 12 }}>
                {launcherSelfWarning}
              </span>
            </div>
            <div style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
              {launcherUpdate?.update_available && (
                <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-end", gap: 4 }}>
                  <button
                    type="button"
                    className="btn btn-primary"
                    disabled={
                      launcherUpdateProgress != null ||
                      (launcherUpdate.can_auto_update && isBusy)
                    }
                    onClick={onInstallSelfUpdate}
                    title={
                      launcherUpdate.can_auto_update && isBusy
                        ? "Close the running game before updating the launcher (otherwise active session logs/telemetry won't be captured)."
                        : undefined
                    }
                  >
                    Update to v{launcherUpdate.latest_version}
                  </button>
                  {launcherUpdate.can_auto_update && isBusy && (
                    <span style={{ fontSize: 11, color: "var(--warn)" }}>
                      Close the running game before updating the launcher.
                    </span>
                  )}
                </div>
              )}
              <button
                type="button"
                className="icon-btn"
                onClick={() => onDismissBanner(launcherWarnBannerId)}
                title="Dismiss advisory"
                aria-label="Dismiss launcher advisory"
              >
                <X size={13} />
              </button>
            </div>
          </div>
        </div>
      )}

      {isActiveBuildWarnedOrPrerelease &&
        activeBuild &&
        activeBuildWarnBannerId &&
        !isBannerDismissed(activeBuildWarnBannerId) && (
        <div style={{ padding: "10px 24px 0" }}>
          <div
            className={`notice-strip ${activeBuildWarningText ? "err" : "warn"}`}
            style={{ justifyContent: "space-between", gap: 12, flexWrap: "wrap" }}
          >
            <div style={{ display: "flex", flexDirection: "column", gap: 2, flex: 1, minWidth: 260 }}>
              <strong>
                {activeBuildWarningText
                  ? `Warning: Installed build ${activeBuild.version} has a recall / hold-off notice`
                  : `Caution: Installed build ${activeBuild.version} is marked as a pre-release`}
              </strong>
              <span style={{ color: "var(--text-secondary)", fontSize: 12 }}>
                {activeBuildWarningText ??
                  "Pre-release builds are not recommended for regular play and may contain regressions."}
              </span>
            </div>
            <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
              {isActiveTestPrerelease && onSetHidePrereleaseWarning && (
                <button
                  type="button"
                  className="btn"
                  onClick={() => onSetHidePrereleaseWarning(true)}
                  title="Hide prerelease caution banners for -test.N builds (can be re-enabled in Settings)"
                >
                  Hide for test builds
                </button>
              )}
              {recommendedRelease && recommendedRelease.tag_name !== activeBuild.version && (
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={isBusy || buildProgress != null}
                  onClick={handleSwitchToRecommended}
                >
                  Switch to Recommended ({recommendedRelease.tag_name})
                </button>
              )}
              <button
                type="button"
                className="icon-btn"
                onClick={() => onDismissBanner(activeBuildWarnBannerId)}
                title="Dismiss warning"
                aria-label="Dismiss build warning"
              >
                <X size={13} />
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Lower Workspace: Compact Setup | Saved Builds Strip Above Full-Width Updates & Builds */}
      <div className={`play-lower${isGameRunning ? " is-running-dimmed" : ""}`}>
        {/* Compact 2-Column Environment Strip: Setup (Left) | Saved Builds (Right) */}
        <div className={`play-env-strip${config.builds.length === 0 ? " single" : ""}`}>
          <section className="play-env-cell">
            <div className="pane-head">
              <h2 className="pane-title">Setup</h2>
              <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                {preflight.ready_to_play && (
                  <button
                    type="button"
                    className="btn btn-ghost"
                    onClick={() => setPreflightExpanded((v) => !v)}
                  >
                    {preflightExpanded ? "Hide" : "Details"}
                  </button>
                )}
                <button type="button" className="btn btn-ghost" onClick={() => onNavigate("setup")}>
                  Manage
                </button>
              </div>
            </div>

            {preflight.ready_to_play && !preflightExpanded ? (
              <div className="preflight-compact-ok">
                <span className="dot ok" />
                <span>All required components ready</span>
              </div>
            ) : (
              <div className="flat-list">
                {(preflight.ready_to_play ? preflight.items : preflightIssues).map((item) => {
                  const dot =
                    item.status === "ok"
                      ? "ok"
                      : item.status === "missing" || item.status === "corrupt"
                      ? "err"
                      : item.status === "warning"
                      ? "warn"
                      : "";
                  return (
                    <div key={item.id} className="flat-row">
                      <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                        <span className={`dot ${dot}`} />
                        <span className="flat-row-title">{item.label}</span>
                      </div>
                      <span
                        style={{
                          fontSize: 12,
                          color:
                            item.status === "missing" || item.status === "corrupt"
                              ? "var(--err)"
                              : "var(--text-secondary)",
                          whiteSpace: "nowrap",
                        }}
                      >
                        {item.status === "ok"
                          ? "Ready"
                          : item.status === "optional"
                          ? "Optional"
                          : item.status === "warning"
                          ? "Recommended"
                          : item.status === "corrupt"
                          ? "Corrupt"
                          : "Missing"}
                      </span>
                    </div>
                  );
                })}
              </div>
            )}

            {!preflight.title_dir_valid && (
              <div className="play-missing-game-note">
                <p>
                  Select the root folder containing your Xbox/GDK game files (with{" "}
                  <span className="mono">MicrosoftGame.config</span> and intact{" "}
                  <span className="mono">data\</span> subfolder) &mdash; NOT{" "}
                  <span className="mono">MiniXS.exe</span> or this launcher. MiniXS builds are
                  downloaded and managed automatically on the Play screen.
                </p>
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ height: 26, padding: "0 10px", fontSize: 11.5 }}
                  onClick={() => onNavigate("setup")}
                >
                  Select Game Folder
                </button>
              </div>
            )}
          </section>

          {config.builds.length > 0 && (
            <section className="play-env-cell">
              <div className="pane-head">
                <h2 className="pane-title">Saved Builds</h2>
                <button
                  type="button"
                  className="btn btn-ghost"
                  onClick={() => setBuildsExpanded((v) => !v)}
                >
                  {buildsExpanded ? "Hide" : "Manage"}
                </button>
              </div>

              {!buildsExpanded ? (
                <div className="preflight-compact-ok">
                  <span>
                    {config.builds.length}{" "}
                    {config.builds.length === 1 ? "build" : "builds"} on disk
                  </span>
                </div>
              ) : (
                <div className="flat-list">
                  {config.builds.map((b) => {
                    const isActive = b.id === config.active_build_id;
                    const cleanTitle =
                      b.source === "github" ? b.version : b.name || b.version;
                    return (
                      <div key={b.id} className="flat-row build-row">
                        <div className="flat-row-main">
                          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                            <span className="flat-row-title mono">{cleanTitle}</span>
                            {isActive && <span className="muted-pill">Active</span>}
                          </div>
                          <span className="flat-row-sub mono">
                            {b.sha256.slice(0, 8)}
                            {b.source !== "github" ? ` · ${b.source}` : ""}
                          </span>
                        </div>
                        <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                          {!isActive && (
                            <button
                              type="button"
                              className="btn"
                              onClick={() => onSelectBuild(b.id)}
                              disabled={isBusy}
                            >
                              Use
                            </button>
                          )}
                          <button
                            type="button"
                            className="icon-btn"
                            onClick={() => onRemoveBuild(b.id)}
                            disabled={isBusy}
                            title={
                              b.source === "github"
                                ? "Delete downloaded build from disk"
                                : "Remove from list (keeps local file)"
                            }
                          >
                            <Trash2 size={13} />
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>
          )}
        </div>

        {/* Full-Width Updates & Builds Pane */}
        <section className="play-pane play-updates-pane" ref={releasesPaneRef}>
          <div className="pane-head">
            <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
              <h2 className="pane-title">Updates &amp; Builds</h2>
              <div className="seg">
                <button
                  type="button"
                  className={paneMode === "releases" ? "active" : ""}
                  onClick={() => setPaneMode("releases")}
                  style={{ display: "inline-flex", alignItems: "center", gap: 6 }}
                >
                  <span>Builds</span>
                  {miniViUpdateRelease && paneMode !== "releases" && (
                    <span
                      className="rail-dot-accent"
                      title={`New release ${miniViUpdateRelease.tag_name}`}
                    />
                  )}
                </button>
                {isWindows && (
                <button
                  type="button"
                  className={paneMode === "source" ? "active" : ""}
                  onClick={() => setPaneMode("source")}
                >
                  Source
                </button>
                )}
              </div>
            </div>

            {paneMode === "releases" ? (
              <button
                type="button"
                className="btn btn-ghost"
                onClick={onFetchReleases}
                disabled={releasesLoading}
              >
                {releasesLoading ? "Checking..." : "Refresh"}
              </button>
            ) : (
              <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                <select
                  aria-label="Build profile"
                  className="select"
                  value={buildProfile}
                  onChange={(e) => setBuildProfile(e.target.value as "release" | "diag")}
                  disabled={isBusy}
                >
                  <option value="release">Release</option>
                  <option value="diag">Diagnostics</option>
                </select>
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={!toolchain.ready_to_build || isBusy || buildProgress != null}
                  onClick={() => onBuildFromSource(buildProfile)}
                >
                  {toolchain.source_cloned ? "Pull & Build" : "Clone & Build"}
                </button>
                <button
                  type="button"
                  className="btn btn-ghost"
                  onClick={onFetchCommits}
                  disabled={commitsLoading}
                >
                  {commitsLoading ? "..." : "Refresh"}
                </button>
              </div>
            )}
          </div>

          {buildProgress && (
            <div style={{ display: "flex", flexDirection: "column", gap: 5 }}>
              <div
                style={{
                  display: "flex",
                  justifyContent: "space-between",
                  fontSize: 12,
                  color: "var(--text-secondary)",
                }}
              >
                <span>{buildProgress.message}</span>
                <span className="mono">{Math.round(buildProgress.percent)}%</span>
              </div>
              <div className="progress-bar">
                <div
                  className="progress-bar-fill"
                  style={{ width: `${Math.min(100, Math.max(0, buildProgress.percent))}%` }}
                />
              </div>
            </div>
          )}

          {paneMode === "releases" ? (
            <>
              {/* Unified Launcher Self-Updater Status Row inside Updates & Builds */}
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 10,
                  padding: "8px 10px",
                  borderRadius: 6,
                  border: "1px solid var(--border)",
                  background: "var(--bg-control)",
                  fontSize: 12,
                  flexWrap: "wrap",
                }}
              >
                <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                  <strong style={{ color: "var(--text-primary)" }}>Launcher</strong>
                  <span className="mono" style={{ color: "var(--text-secondary)" }}>
                    v{launcherVersion}
                  </span>
                  {launcherUpdate?.update_available ? (
                    <span className="lab-badge accent">
                      v{launcherUpdate.latest_version} available
                    </span>
                  ) : (
                    <span style={{ color: "var(--text-muted)", fontSize: 11.5 }}>Up to date</span>
                  )}
                </div>
                <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                  {launcherUpdate?.update_available ? (
                    <button
                      type="button"
                      className="btn btn-primary"
                      style={{ height: 24, padding: "0 9px", fontSize: 11 }}
                      disabled={
                        launcherUpdateProgress != null ||
                        (launcherUpdate.can_auto_update && isBusy)
                      }
                      onClick={onInstallSelfUpdate}
                    >
                      {launcherUpdateProgress
                        ? launcherUpdateProgress.message
                        : launcherUpdate.can_auto_update
                        ? "Update & Restart"
                        : `Open v${launcherUpdate.latest_version}`}
                    </button>
                  ) : onCheckSelfUpdate ? (
                    <button
                      type="button"
                      className="btn btn-ghost"
                      style={{ height: 24, padding: "0 8px", fontSize: 11 }}
                      disabled={checkingSelfUpdate}
                      onClick={onCheckSelfUpdate}
                    >
                      {checkingSelfUpdate ? "Checking..." : "Check Launcher Update"}
                    </button>
                  ) : null}
                </div>
              </div>

              {releasesError && (
                <div style={{ fontSize: 12, color: "var(--warn)" }}>
                  Could not check GitHub Releases ({releasesError}).
                </div>
              )}

              {activeRelease ? (
                <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
                  {(versionPickerOpen || !isReleaseInstalled || activeRelease.tag_name !== activeBuild?.version) ? (
                    <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                      <select
                        aria-label="Release version"
                        className="select mono"
                        style={{ minWidth: 220 }}
                        value={activeRelease.tag_name}
                        onChange={(e) => setSelectedTag(e.target.value)}
                      >
                        {effectiveReleases.map((r) => {
                          const isRec = recommendedRelease?.tag_name === r.tag_name;
                          const isTesterPre = r.prerelease || isTestPrereleaseTag(r.tag_name);
                          const suffix = isRec
                            ? " (recommended)"
                            : isTesterPre
                            ? " (tester pre-release)"
                            : r.warning
                            ? " (warning)"
                            : "";
                          return (
                            <option key={r.tag_name} value={r.tag_name}>
                              {r.tag_name}
                              {suffix}
                            </option>
                          );
                        })}
                      </select>

                      <button
                        type="button"
                        className={
                          isReleaseInstalled ||
                          activeRelease.prerelease ||
                          activeRelease.warning ||
                          miniViUpdateRelease?.tag_name === activeRelease.tag_name
                            ? "btn"
                            : "btn btn-primary"
                        }
                        disabled={!activeRelease.exe_asset || isBusy || buildProgress != null}
                        onClick={() => onInstallRelease(activeRelease)}
                      >
                        {isReleaseInstalled
                          ? "Reinstall"
                          : `Download ${activeRelease.tag_name}`}
                      </button>

                      <button
                        type="button"
                        className="btn btn-ghost"
                        onClick={() => onOpenExternalUrl(activeRelease.html_url)}
                      >
                        <ExternalLink size={12} strokeWidth={1.75} />
                        <span>GitHub</span>
                      </button>

                      {versionPickerOpen && isReleaseInstalled && (
                        <button
                          type="button"
                          className="btn btn-ghost"
                          onClick={() => setVersionPickerOpen(false)}
                        >
                          Done
                        </button>
                      )}
                    </div>
                  ) : (
                    <div className="release-status-row">
                      <div className="release-meta-line mono">
                        <span style={{ color: "var(--ok)" }}>Up to date</span>
                        <span>·</span>
                        <span>
                          {activeRelease.exe_asset
                            ? `${(activeRelease.exe_asset.size_bytes / (1024 * 1024)).toFixed(1)} MB`
                            : "Missing binary"}
                        </span>
                        <span>·</span>
                        <span>
                          {activeRelease.sha256_asset || activeRelease.exe_asset?.sha256_hint
                            ? "SHA-256 verified"
                            : "Unverified"}
                        </span>
                        {activeRelease.published_at && (
                          <>
                            <span>·</span>
                            <span>{activeRelease.published_at.slice(0, 10)}</span>
                          </>
                        )}
                      </div>

                      <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                        <button
                          type="button"
                          className="btn btn-ghost"
                          onClick={() => setVersionPickerOpen(true)}
                        >
                          Other versions
                        </button>
                        <button
                          type="button"
                          className="btn btn-ghost"
                          onClick={() => onOpenExternalUrl(activeRelease.html_url)}
                        >
                          <ExternalLink size={12} strokeWidth={1.75} />
                          <span>GitHub</span>
                        </button>
                      </div>
                    </div>
                  )}

                  {suppressPrereleaseWarning &&
                  (activeRelease.prerelease || isTestPrereleaseTag(activeRelease.tag_name)) ? (
                    <div
                      style={{
                        display: "flex",
                        alignItems: "center",
                        gap: 8,
                        flexWrap: "wrap",
                      }}
                    >
                      <span className="lab-badge accent">Tester Preview Build</span>
                      <span style={{ color: "var(--text-muted)", fontSize: 11.5 }}>
                        Early-access test build for verified testers.
                      </span>
                    </div>
                  ) : (
                    (activeRelease.warning || activeRelease.prerelease) && (
                      <div
                        className={`notice-strip ${activeRelease.warning ? "err" : "warn"}`}
                        style={{
                          flexDirection: "column",
                          alignItems: "flex-start",
                          gap: 6,
                        }}
                      >
                        <strong>
                          {activeRelease.warning
                            ? `Hold Off / Warning on ${activeRelease.tag_name}`
                            : `Pre-release build (${activeRelease.tag_name})`}
                        </strong>
                        <span style={{ color: "var(--text-secondary)", fontSize: 12 }}>
                          {activeRelease.warning ??
                            "This release is marked as a pre-release and is not auto-recommended."}
                        </span>
                        {recommendedRelease &&
                          recommendedRelease.tag_name !== activeRelease.tag_name && (
                            <button
                              type="button"
                              className="btn btn-primary"
                              style={{ height: 26, padding: "0 10px", fontSize: 11.5 }}
                              disabled={isBusy || buildProgress != null}
                              onClick={handleSwitchToRecommended}
                            >
                              Switch to Recommended ({recommendedRelease.tag_name})
                            </button>
                          )}
                      </div>
                    )
                  )}

                  {(versionPickerOpen || !isReleaseInstalled || activeRelease.tag_name !== activeBuild?.version) && (
                    <div className="release-meta-line mono">
                      <span>
                        {activeRelease.exe_asset
                          ? `${(activeRelease.exe_asset.size_bytes / (1024 * 1024)).toFixed(1)} MB`
                          : "Missing binary"}
                      </span>
                      <span>·</span>
                      <span>
                        {activeRelease.sha256_asset || activeRelease.exe_asset?.sha256_hint
                          ? "SHA-256 verified"
                          : "Unverified"}
                      </span>
                      {activeRelease.published_at && (
                        <>
                          <span>·</span>
                          <span>{activeRelease.published_at.slice(0, 10)}</span>
                        </>
                      )}
                    </div>
                  )}

                  {activeRelease.body && (
                    <div className="release-notes-clean">
                      {cleanReleaseNotes(activeRelease.body).slice(0, 10).map((line, idx) => (
                        <p key={idx} className="release-note-line">
                          {line}
                        </p>
                      ))}
                    </div>
                  )}
                </div>
              ) : (
                !releasesLoading &&
                !releasesError && (
                  <div className="flat-list">
                    <div className="flat-row">
                      <div className="flat-row-main">
                        <span className="flat-row-title">
                          No published v* releases yet on Androtim/MiniXS
                        </span>
                        <span className="flat-row-sub">
                          {isWindows
                            ? "Switch to Source to compile MiniXS.exe locally, or pick a local executable above."
                            : "Pick a local executable above."}
                        </span>
                      </div>
                      {isWindows && (
                      <button
                        type="button"
                        className="btn"
                        onClick={() => setPaneMode("source")}
                      >
                        Build Source
                      </button>
                      )}
                    </div>
                  </div>
                )
              )}
            </>
          ) : (
            <>
              {!toolchain.ready_to_build && (
                <div className="notice-strip warn">
                  <span>
                    Build tools missing ({toolchain.linker_kind === "missing" ? "C++ linker" : "Git/Rust"}).{" "}
                    <button
                      type="button"
                      className="btn-ghost"
                      style={{
                        border: "none",
                        background: "none",
                        color: "var(--accent)",
                        cursor: "pointer",
                        padding: 0,
                        textDecoration: "underline",
                      }}
                      onClick={() =>
                        onOpenExternalUrl(
                          !toolchain.git_available
                            ? "https://git-scm.com/download/win"
                            : !toolchain.cargo_available
                            ? "https://rustup.rs/"
                            : "https://visualstudio.microsoft.com/visual-cpp-build-tools/"
                        )
                      }
                    >
                      Install prerequisite
                    </button>
                  </span>
                  <button type="button" className="btn" onClick={onRefreshToolchain}>
                    Recheck
                  </button>
                </div>
              )}

              {commitsError && (
                <div style={{ fontSize: 12, color: "var(--warn)" }}>
                  Could not reach GitHub commits API ({commitsError}).
                </div>
              )}

              <div className="flat-list">
                {commits.length === 0 && !commitsLoading ? (
                  <div className="flat-row">
                    <span className="flat-row-sub">No recent commits loaded.</span>
                  </div>
                ) : (
                  commits.slice(0, 6).map((c) => (
                    <div key={c.sha} className="flat-row">
                      <div
                        className="flat-row-main"
                        style={{ flexDirection: "row", alignItems: "center", gap: 9 }}
                      >
                        <button
                          type="button"
                          className="mono"
                          style={{
                            border: "none",
                            background: "none",
                            color: "var(--accent)",
                            cursor: "pointer",
                            padding: 0,
                            fontSize: 12,
                            flexShrink: 0,
                          }}
                          onClick={() => onOpenExternalUrl(c.html_url)}
                          title="Open commit on GitHub"
                        >
                          {c.short_sha}
                        </button>
                        <span className="flat-row-title">{c.message}</span>
                      </div>
                      <span
                        className="mono"
                        style={{ fontSize: 11.5, color: "var(--text-muted)", flexShrink: 0 }}
                      >
                        {c.date.slice(0, 10)}
                      </span>
                    </div>
                  ))
                )}
              </div>

              <div
                className="mono"
                style={{
                  fontSize: 11.5,
                  color: "var(--text-muted)",
                  display: "flex",
                  justifyContent: "space-between",
                }}
              >
                <span>
                  Local toolchain: {toolchain.git_available ? "git" : "no git"} ·{" "}
                  {toolchain.cargo_available ? "cargo" : "no cargo"} · {toolchain.linker_kind}
                </span>
                {latestCommit && <span>HEAD {latestCommit.short_sha}</span>}
              </div>
            </>
          )}
        </section>
      </div>
    </>
  );
}
