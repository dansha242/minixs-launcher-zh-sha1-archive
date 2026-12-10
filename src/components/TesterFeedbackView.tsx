import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Copy,
  FileText,
  FolderOpen,
  Image as ImageIcon,
  KeyRound,
  LogOut,
  MessageSquare,
  Pencil,
  Plus,
  RefreshCw,
  Send,
  ShieldCheck,
  Upload,
  UserPlus,
  X,
} from "lucide-react";

import {
  compressFeedbackScreenshot,
  MAX_FEEDBACK_IMAGES,
  resolveFeedbackImageUrl,
  type CompressedFeedbackImage,
} from "../utils/imageCompress";
import type {
  FeedbackLogChoice,
  FeedbackLogSourceMode,
  HardwareInfo,
  LaunchSettings,
  PerfLogPromptCandidate,
  PublicQaFeedResult,
  PublicQaReportItem,
  TesterApplicationInput,
  TesterApplicationResult,
  TesterFeedbackCategory,
  TesterFeedbackImageRef,
  TesterFeedbackInput,
  TesterFeedbackReportMode,
  TesterFeedbackRepro,
  TesterFeedbackSeverity,
  TesterFeedbackSubmitResult,
  TesterMyReportsResult,
  TesterReportSummary,
  TesterVerifyCommandResult,
} from "../types/launcher";

interface TesterFeedbackViewProps {
  testerName: string | null;
  testerShowNameDefault: boolean;
  telemetryEndpointUrl?: string | null;
  appliedApplicationId: number | null;
  autoOpenApplication: boolean;
  onConsumeAutoOpenApplication: () => void;
  hardware: HardwareInfo;
  activeBuildVersion: string | null;
  activeProfileId: string;
  settings: LaunchSettings;
  lastPerfCandidate: PerfLogPromptCandidate | null;
  hasRecentLog: boolean;
  onVerifyTesterKey: (key: string) => Promise<TesterVerifyCommandResult>;
  onClearTesterKey: () => Promise<void>;
  onUpdateTesterName: (name: string) => Promise<void>;
  onCopyVerifyCommand?: () => Promise<boolean>;
  onCopyTesterToken?: () => Promise<boolean>;
  onSubmitTesterApplication: (input: TesterApplicationInput) => Promise<TesterApplicationResult>;
  onCheckTesterClaim?: () => Promise<void>;
  onSaveShowNameDefault: (showName: boolean) => Promise<void>;
  onFetchPublicFeed: () => Promise<PublicQaFeedResult>;
  onFetchMyReports: () => Promise<TesterMyReportsResult>;
  onListLogChoices: () => Promise<FeedbackLogChoice[]>;
  onPickLogFile: () => Promise<string | null>;
  onSubmitFeedback: (input: TesterFeedbackInput) => Promise<TesterFeedbackSubmitResult>;
}

type FeedFilter = "all" | "open" | "triaged" | "fixed" | "mine";

const QUICK_CATEGORIES: { value: TesterFeedbackCategory; label: string }[] = [
  { value: "crash", label: "Bug / Crash" },
  { value: "perf", label: "Stutter / FPS" },
  { value: "visual", label: "Visual / Graphics" },
  { value: "suggestion", label: "Idea / Feedback" },
];

const CATEGORIES: { value: TesterFeedbackCategory; label: string }[] = [
  { value: "crash", label: "Crash / Hang" },
  { value: "visual", label: "Visual / Graphics" },
  { value: "perf", label: "Performance / Stutter" },
  { value: "latency", label: "Frame Pacing / Latency" },
  { value: "input", label: "Input / Controls" },
  { value: "launcher", label: "Launcher" },
  { value: "suggestion", label: "Suggestion" },
];

const SEVERITIES: { value: TesterFeedbackSeverity; label: string }[] = [
  { value: "blocker", label: "Blocker" },
  { value: "high", label: "High" },
  { value: "medium", label: "Medium" },
  { value: "low", label: "Low" },
];

const REPROS: { value: TesterFeedbackRepro; label: string }[] = [
  { value: "always", label: "Always" },
  { value: "sometimes", label: "Sometimes" },
  { value: "once", label: "Once" },
];

function formatRelativeTime(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "just now";
  const numeric = Number(trimmed);
  const date =
    Number.isFinite(numeric) && /^\d+$/.test(trimmed)
      ? new Date(numeric > 1e12 ? numeric : numeric * 1000)
      : new Date(trimmed);
  if (Number.isNaN(date.getTime())) return trimmed;
  const diffSec = Math.max(0, Math.floor((Date.now() - date.getTime()) / 1000));
  if (diffSec < 60) return "just now";
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m ago`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h ago`;
  if (diffSec < 86400 * 14) return `${Math.floor(diffSec / 86400)}d ago`;
  return date.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

function formatRtShort(mode?: string | null): string | null {
  if (!mode) return null;
  const m = mode.toLowerCase();
  if (m === "hw" || m === "hw-rt") return "HW-RT";
  if (m === "sw" || m === "sw-rt") return "SW-RT";
  if (m === "off") return "RT Off";
  return mode;
}

function effectiveRtLabel(settings: LaunchSettings): string {
  const mode = settings.ray_tracing_mode ?? (settings.ray_tracing ? "sw" : "off");
  if (mode === "hw") return "HW-RT";
  if (mode === "sw") return "SW-RT";
  return "RT Off";
}

function effectiveResLabel(settings: LaunchSettings): string {
  if (settings.console_profile === "series-s") {
    return `${settings.series_s_res}p`;
  }
  return settings.resolution === "4k"
    ? "4K"
    : settings.resolution === "1080to1440"
    ? "1080→1440p"
    : "1440p";
}

function statusClassName(status: string): string {
  const s = status.trim().toLowerCase();
  if (s === "fixed") return "qa-status-pill fixed";
  if (s === "triaged") return "qa-status-pill triaged";
  if (s === "wontfix") return "qa-status-pill wontfix";
  return "qa-status-pill open";
}

function statusDisplayLabel(status: string): string {
  const s = status.trim().toLowerCase();
  if (s === "fixed") return "Fixed";
  if (s === "triaged") return "Triaged";
  if (s === "wontfix") return "Won't Fix";
  return "Open";
}

function baseFileName(p: string): string {
  return p.split(/[\\/]/).pop() || p;
}

interface UnifiedFeedCard {
  id: number;
  received_at: string;
  author: string;
  is_anonymous: boolean;
  category: string;
  severity: string;
  repro: string;
  title: string;
  details: string;
  location: string | null;
  status: string;
  admin_note: string | null;
  minivi_version: string | null;
  gpu: string | null;
  vram_gb: number | null;
  res: string | null;
  rt_mode: string | null;
  avg_fps: number | null;
  report_log_id: number | null;
  images: TesterFeedbackImageRef[];
}

function normalizePublicItem(
  r: PublicQaReportItem,
  telemetryEndpointUrl?: string | null
): UnifiedFeedCard {
  return {
    id: r.id,
    received_at: r.received_at,
    author: r.author || (r.is_anonymous ? "Verified Tester" : "Tester"),
    is_anonymous: r.is_anonymous,
    category: r.category,
    severity: r.severity,
    repro: r.repro,
    title: r.title,
    details: r.details,
    location: r.location,
    status: r.status || "open",
    admin_note: r.admin_note,
    minivi_version: r.minivi_version,
    gpu: r.gpu,
    vram_gb: r.vram_gb,
    res: r.res,
    rt_mode: r.rt_mode,
    avg_fps: r.avg_fps,
    report_log_id: null,
    images: (r.images ?? []).map((img) => ({
      ...img,
      url: resolveFeedbackImageUrl(img.url, telemetryEndpointUrl),
    })),
  };
}

function normalizeMyReportItem(
  r: TesterReportSummary,
  testerName: string,
  telemetryEndpointUrl?: string | null
): UnifiedFeedCard {
  return {
    id: r.id,
    received_at: r.received_at,
    author: r.show_name ? testerName : `${testerName} (publicly Anonymous)`,
    is_anonymous: !r.show_name,
    category: r.category,
    severity: r.severity,
    repro: r.repro,
    title: r.title,
    details: r.details ?? "",
    location: r.location ?? null,
    status: r.status || "open",
    admin_note: r.admin_note,
    minivi_version: r.minivi_version,
    gpu: r.gpu ?? null,
    vram_gb: r.vram_gb ?? null,
    res: r.res ?? null,
    rt_mode: r.rt_mode ?? null,
    avg_fps: null,
    report_log_id: r.report_log_id,
    images: (r.images ?? []).map((img) => ({
      ...img,
      url: resolveFeedbackImageUrl(img.url, telemetryEndpointUrl),
    })),
  };
}

export function TesterFeedbackView({
  testerName,
  testerShowNameDefault,
  telemetryEndpointUrl,
  appliedApplicationId,
  autoOpenApplication,
  onConsumeAutoOpenApplication,
  hardware,
  activeBuildVersion,
  activeProfileId,
  settings,
  lastPerfCandidate,
  hasRecentLog,
  onVerifyTesterKey,
  onClearTesterKey,
  onUpdateTesterName,
  onCopyVerifyCommand,
  onCopyTesterToken,
  onSubmitTesterApplication,
  onCheckTesterClaim,
  onSaveShowNameDefault,
  onFetchPublicFeed,
  onFetchMyReports,
  onListLogChoices,
  onPickLogFile,
  onSubmitFeedback,
}: TesterFeedbackViewProps) {
  // Inline tester key unlock bar & guest application tab state
  const [guestMode, setGuestMode] = useState<"key" | "apply">("apply");
  const applySectionRef = useRef<HTMLDivElement | null>(null);
  const [keyDraft, setKeyDraft] = useState("");
  const [verifyingKey, setVerifyingKey] = useState(false);
  const [keyError, setKeyError] = useState<string | null>(null);
  const [signingOut, setSigningOut] = useState(false);

  // Tester application form state
  const [applyContact, setApplyContact] = useState("");
  const [applyDesiredName, setApplyDesiredName] = useState("");
  const [applyBuildsTested, setApplyBuildsTested] = useState("0");
  const [applyTestsRun, setApplyTestsRun] = useState("0");
  const [applyPortwatchReports, setApplyPortwatchReports] = useState("0");
  const [applyHasRunMiniVi, setApplyHasRunMiniVi] = useState<boolean>(true);
  const [applyReason, setApplyReason] = useState("");
  const [submittingApplication, setSubmittingApplication] = useState(false);
  const [applyError, setApplyError] = useState<string | null>(null);
  const [submittedAppId, setSubmittedAppId] = useState<number | null>(appliedApplicationId);

  // Inline display name rename state
  const [editingName, setEditingName] = useState(false);
  const [nameDraft, setNameDraft] = useState("");
  const [savingName, setSavingName] = useState(false);
  const [nameError, setNameError] = useState<string | null>(null);
  const [copiedTokenKind, setCopiedTokenKind] = useState<"verify" | "token" | null>(null);
  const copiedTokenTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copiedTokenTimerRef.current != null) {
        window.clearTimeout(copiedTokenTimerRef.current);
      }
    };
  }, []);

  const handleCopyTokenAction = async (kind: "verify" | "token") => {
    const fn = kind === "verify" ? onCopyVerifyCommand : onCopyTesterToken;
    if (!fn) return;
    const ok = await fn();
    if (!ok) return;
    setCopiedTokenKind(kind);
    if (copiedTokenTimerRef.current != null) {
      window.clearTimeout(copiedTokenTimerRef.current);
    }
    copiedTokenTimerRef.current = window.setTimeout(() => {
      setCopiedTokenKind(null);
      copiedTokenTimerRef.current = null;
    }, 2500);
  };

  // Composer state (collapsible; shown when verified tester clicks "+ New Report")
  const [composerOpen, setComposerOpen] = useState(false);
  const [reportMode, setReportMode] = useState<TesterFeedbackReportMode>("quick");
  const [category, setCategory] = useState<TesterFeedbackCategory>("crash");
  const [severity, setSeverity] = useState<TesterFeedbackSeverity>("medium");
  const [repro, setRepro] = useState<TesterFeedbackRepro>("sometimes");
  const [title, setTitle] = useState("");
  const [location, setLocation] = useState("");
  const [details, setDetails] = useState("");
  const [quickAttachLatestLog, setQuickAttachLatestLog] = useState<boolean>(true);
  const [showName, setShowName] = useState<boolean>(testerShowNameDefault);
  const [rememberShowName, setRememberShowName] = useState<boolean>(false);

  // Screenshot attachment state (up to 3 compressed WebP/JPEG images <= 250 KB)
  const [attachedImages, setAttachedImages] = useState<CompressedFeedbackImage[]>([]);
  const [compressingImages, setCompressingImages] = useState(false);
  const [imageError, setImageError] = useState<string | null>(null);
  const [dropActive, setDropActive] = useState(false);
  const imageInputRef = useRef<HTMLInputElement | null>(null);

  // Lightbox modal state for full-size report screenshot viewing
  const [lightbox, setLightbox] = useState<{
    images: TesterFeedbackImageRef[];
    index: number;
    title: string;
  } | null>(null);

  useEffect(() => {
    if (!lightbox) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setLightbox(null);
      } else if (e.key === "ArrowLeft") {
        setLightbox((prev) =>
          prev && prev.images.length > 1
            ? { ...prev, index: (prev.index - 1 + prev.images.length) % prev.images.length }
            : prev
        );
      } else if (e.key === "ArrowRight") {
        setLightbox((prev) =>
          prev && prev.images.length > 1
            ? { ...prev, index: (prev.index + 1) % prev.images.length }
            : prev
        );
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [lightbox]);

  // Selectable Run / Log attachment state
  const [logChoices, setLogChoices] = useState<FeedbackLogChoice[]>([]);
  const [loadingLogChoices, setLoadingLogChoices] = useState(false);
  const [selectedLogOption, setSelectedLogOption] = useState<string>(
    hasRecentLog ? "latest" : "none"
  );
  const [customLogPath, setCustomLogPath] = useState<string | null>(null);

  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [submitSuccess, setSubmitSuccess] = useState<TesterFeedbackSubmitResult | null>(null);

  // Live public QA feed & My Reports state (strictly on-demand, ZERO background polling)
  const [filter, setFilter] = useState<FeedFilter>("all");
  const [publicReports, setPublicReports] = useState<PublicQaReportItem[]>([]);
  const [myReports, setMyReports] = useState<TesterReportSummary[]>([]);
  const [loadingFeed, setLoadingFeed] = useState(false);
  const [feedError, setFeedError] = useState<string | null>(null);
  const [expandedIds, setExpandedIds] = useState<Set<number>>(new Set());

  useEffect(() => {
    setShowName(testerShowNameDefault);
  }, [testerShowNameDefault]);

  useEffect(() => {
    if (appliedApplicationId != null) {
      setSubmittedAppId(appliedApplicationId);
    }
  }, [appliedApplicationId]);

  useEffect(() => {
    if (!autoOpenApplication || testerName) return;
    setGuestMode("apply");
    onConsumeAutoOpenApplication();
    window.requestAnimationFrame(() => {
      applySectionRef.current?.scrollIntoView({ behavior: "smooth", block: "start" });
    });
  }, [autoOpenApplication, testerName, onConsumeAutoOpenApplication]);

  const loadPublicFeed = useCallback(async () => {
    setLoadingFeed(true);
    setFeedError(null);
    try {
      const res = await onFetchPublicFeed();
      if (res.ok) {
        setPublicReports(res.reports);
      } else {
        setFeedError(res.error ?? "Could not load the QA feed.");
      }
    } catch (e) {
      setFeedError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoadingFeed(false);
    }
  }, [onFetchPublicFeed]);

  const loadMyReports = useCallback(async () => {
    if (!testerName) return;
    setLoadingFeed(true);
    setFeedError(null);
    try {
      const res = await onFetchMyReports();
      if (res.ok) {
        setMyReports(res.reports);
      } else {
        setFeedError(res.error ?? "Could not load your submitted reports.");
      }
    } catch (e) {
      setFeedError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoadingFeed(false);
    }
  }, [onFetchMyReports, testerName]);

  const refreshLogChoices = useCallback(async () => {
    setLoadingLogChoices(true);
    try {
      const list = await onListLogChoices();
      setLogChoices(list);
    } catch {
      // Non-fatal
    } finally {
      setLoadingLogChoices(false);
    }
  }, [onListLogChoices]);

  // On-demand fetch ONLY when opening the QA & Feedback tab
  useEffect(() => {
    loadPublicFeed();
  }, [loadPublicFeed]);

  // Load saved run/log options on demand when opening the composer
  useEffect(() => {
    if (composerOpen && testerName) {
      refreshLogChoices();
    }
  }, [composerOpen, testerName, refreshLogChoices]);

  // If user switches to My Reports tab, load on demand
  useEffect(() => {
    if (filter === "mine" && testerName) {
      loadMyReports();
    } else if (filter === "mine" && !testerName) {
      setFilter("all");
    }
  }, [filter, testerName, loadMyReports]);

  const handleUnlockKey = async (e?: React.FormEvent) => {
    if (e) e.preventDefault();
    const trimmed = keyDraft.trim();
    if (!trimmed || verifyingKey) return;
    setVerifyingKey(true);
    setKeyError(null);
    try {
      const res = await onVerifyTesterKey(trimmed);
      if (res.verify.ok) {
        setKeyDraft("");
      } else {
        setKeyError(res.verify.error ?? "Could not verify tester invite key.");
      }
    } catch (err) {
      setKeyError(err instanceof Error ? err.message : String(err));
    } finally {
      setVerifyingKey(false);
    }
  };

  const parseNonNegInt = (raw: string): number => {
    const n = Number.parseInt(raw.trim(), 10);
    return Number.isFinite(n) && n >= 0 ? Math.min(n, 999999) : 0;
  };

  const applyContactTrimmed = applyContact.trim();
  const applyDesiredNameTrimmed = applyDesiredName.trim();
  const applyReasonTrimmed = applyReason.trim();
  const canSubmitApplication =
    !submittingApplication &&
    applyContactTrimmed.length >= 2 &&
    applyContactTrimmed.length <= 64 &&
    applyDesiredNameTrimmed.length >= 2 &&
    applyDesiredNameTrimmed.length <= 40 &&
    applyReasonTrimmed.length >= 10 &&
    applyReasonTrimmed.length <= 1500;

  const handleSubmitApplication = async (e: React.FormEvent) => {
    e.preventDefault();
    if (submittingApplication) return;
    if (applyContactTrimmed.length < 2 || applyContactTrimmed.length > 64) {
      setApplyError("Contact username must be between 2 and 64 characters.");
      return;
    }
    if (applyDesiredNameTrimmed.length < 2 || applyDesiredNameTrimmed.length > 40) {
      setApplyError("Desired display name must be between 2 and 40 characters.");
      return;
    }
    if (applyReasonTrimmed.length < 10 || applyReasonTrimmed.length > 1500) {
      setApplyError("Please tell us why you want to become a tester (10–1500 characters).");
      return;
    }
    setSubmittingApplication(true);
    setApplyError(null);
    try {
      const res = await onSubmitTesterApplication({
        contact_handle: applyContactTrimmed,
        desired_name: applyDesiredNameTrimmed,
        builds_tested: parseNonNegInt(applyBuildsTested),
        tests_run: parseNonNegInt(applyTestsRun),
        portwatch_reports: parseNonNegInt(applyPortwatchReports),
        has_run_minivi: applyHasRunMiniVi,
        reason: applyReasonTrimmed,
      });
      if (res.ok) {
        setSubmittedAppId(res.id ?? 0);
        setApplyError(null);
      } else {
        setApplyError(res.error ?? "Could not submit your tester application.");
      }
    } catch (err) {
      setApplyError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmittingApplication(false);
    }
  };

  const handleStartRename = () => {
    if (!testerName || savingName) return;
    setNameDraft(testerName);
    setNameError(null);
    setEditingName(true);
  };

  const handleCancelRename = () => {
    if (savingName) return;
    setEditingName(false);
    setNameError(null);
  };

  const handleSaveRename = async () => {
    if (!testerName || savingName) return;
    const trimmed = nameDraft.trim();
    if (trimmed.length < 2) {
      setNameError("Display name must be at least 2 characters.");
      return;
    }
    if (trimmed.length > 40) {
      setNameError("Display name must be 40 characters or fewer.");
      return;
    }
    if (trimmed === testerName) {
      setEditingName(false);
      setNameError(null);
      return;
    }
    setSavingName(true);
    setNameError(null);
    try {
      await onUpdateTesterName(trimmed);
      setEditingName(false);
      // Refresh both the public QA feed and My Reports so non-anonymous reports show the new name right away
      void loadPublicFeed();
      if (filter !== "mine") {
        void loadMyReports();
      }
    } catch (err) {
      setNameError(err instanceof Error ? err.message : String(err));
    } finally {
      setSavingName(false);
    }
  };

  const handleAddScreenshotFiles = async (rawFiles: FileList | File[]) => {
    const files = Array.from(rawFiles).filter((f) => f.type.startsWith("image/"));
    if (files.length === 0) {
      setImageError("Please choose or paste PNG, JPEG, or WebP screenshot images.");
      return;
    }
    const remaining = MAX_FEEDBACK_IMAGES - attachedImages.length;
    if (remaining <= 0) {
      setImageError(`You can attach up to ${MAX_FEEDBACK_IMAGES} screenshots per report.`);
      return;
    }
    const slice = files.slice(0, remaining);
    setCompressingImages(true);
    setImageError(null);
    const added: CompressedFeedbackImage[] = [];
    const errs: string[] = [];
    for (const file of slice) {
      try {
        const compressed = await compressFeedbackScreenshot(file, file.name || "pasted-screenshot.png");
        added.push(compressed);
      } catch (err) {
        errs.push(err instanceof Error ? err.message : String(err));
      }
    }
    if (added.length > 0) {
      setAttachedImages((prev) => [...prev, ...added].slice(0, MAX_FEEDBACK_IMAGES));
    }
    if (files.length > remaining) {
      errs.push(`Only the first ${remaining} image${remaining === 1 ? "" : "s"} were added (max ${MAX_FEEDBACK_IMAGES}).`);
    }
    if (errs.length > 0) {
      setImageError(errs.join(" "));
    }
    setCompressingImages(false);
  };

  const handleComposerPaste = (e: React.ClipboardEvent) => {
    const items = Array.from(e.clipboardData?.items ?? []);
    const imageFiles: File[] = [];
    for (const item of items) {
      if (item.kind === "file" && item.type.startsWith("image/")) {
        const f = item.getAsFile();
        if (f) imageFiles.push(f);
      }
    }
    if (imageFiles.length > 0) {
      e.preventDefault();
      void handleAddScreenshotFiles(imageFiles);
    }
  };

  const handleBrowseLogFile = async () => {
    const picked = await onPickLogFile();
    if (!picked) return;
    setCustomLogPath(picked);
    setSelectedLogOption("custom");
  };

  const selectedChoiceObj = useMemo(() => {
    return logChoices.find((c) => c.id === selectedLogOption) ?? null;
  }, [logChoices, selectedLogOption]);

  const titleTrimmed = title.trim();
  const detailsTrimmed = details.trim();
  const isQuickMode = reportMode === "quick";
  const canSubmit =
    Boolean(testerName) &&
    !submitting &&
    !compressingImages &&
    (isQuickMode
      ? detailsTrimmed.length >= 4 && detailsTrimmed.length <= 4000
      : titleTrimmed.length >= 3 &&
        titleTrimmed.length <= 140 &&
        detailsTrimmed.length >= 10 &&
        detailsTrimmed.length <= 4000);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!canSubmit) return;
    setSubmitting(true);
    setSubmitError(null);
    setSubmitSuccess(null);

    let log_source_mode: FeedbackLogSourceMode = "none";
    let selected_lab_run_id: string | null = null;
    let selected_log_path: string | null = null;

    if (isQuickMode) {
      log_source_mode = quickAttachLatestLog ? "latest" : "none";
    } else if (selectedLogOption === "latest") {
      log_source_mode = "latest";
    } else if (selectedLogOption === "custom" && customLogPath) {
      log_source_mode = "log_file";
      selected_log_path = customLogPath;
    } else if (selectedChoiceObj) {
      if (selectedChoiceObj.kind === "lab_run" && selectedChoiceObj.lab_run_id) {
        log_source_mode = "lab_run";
        selected_lab_run_id = selectedChoiceObj.lab_run_id;
      } else if (selectedChoiceObj.log_path) {
        log_source_mode = "log_file";
        selected_log_path = selectedChoiceObj.log_path;
      }
    }

    const imagePayload = attachedImages.map((img) => ({
      data_base64: img.data_base64,
      content_type: img.content_type,
      width: img.width,
      height: img.height,
    }));

    try {
      const res = await onSubmitFeedback({
        report_mode: reportMode,
        category,
        severity: isQuickMode ? "medium" : severity,
        repro: isQuickMode ? "sometimes" : repro,
        title: isQuickMode ? "" : titleTrimmed,
        details: detailsTrimmed,
        location: isQuickMode ? null : location.trim() ? location.trim().slice(0, 140) : null,
        attach_log: log_source_mode !== "none",
        show_name: showName,
        remember_show_name: rememberShowName,
        log_source_mode,
        selected_lab_run_id,
        selected_log_path,
        images: imagePayload,
      });
      if (res.ok) {
        if (rememberShowName) {
          await onSaveShowNameDefault(showName).catch(() => {});
        }
        setSubmitSuccess(res);
        setTitle("");
        setLocation("");
        setDetails("");
        setAttachedImages([]);
        setImageError(null);
        setRememberShowName(false);
        loadPublicFeed();
        if (filter === "mine") {
          loadMyReports();
        }
      } else {
        setSubmitError(res.error ?? "Feedback submission failed.");
      }
    } catch (err) {
      setSubmitError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const toggleExpand = (id: number) => {
    setExpandedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const statusCounts = useMemo(() => {
    let open = 0;
    let triaged = 0;
    let fixed = 0;
    for (const r of publicReports) {
      const s = (r.status || "open").toLowerCase();
      if (s === "fixed") fixed++;
      else if (s === "triaged") triaged++;
      else if (s === "open") open++;
    }
    return { all: publicReports.length, open, triaged, fixed };
  }, [publicReports]);

  const visibleCards: UnifiedFeedCard[] = useMemo(() => {
    if (filter === "mine" && testerName) {
      return myReports.map((r) => normalizeMyReportItem(r, testerName, telemetryEndpointUrl));
    }
    const base = publicReports.map((r) => normalizePublicItem(r, telemetryEndpointUrl));
    if (filter === "all") return base;
    return base.filter((r) => r.status.toLowerCase() === filter);
  }, [filter, myReports, publicReports, testerName, telemetryEndpointUrl]);

  const vramGb = Math.round(hardware.gpu.vram_mb / 1024);

  return (
    <div className="view-page qa-hub">
      <div className="view-head">
        <div>
          <h1 className="view-title">QA &amp; Feedback</h1>
          <p className="view-sub">
            Live issues, fixes, and suggestions tracked with MiniXS&apos;s selected testers.
          </p>
        </div>
      </div>

      {/* Top Tester Access / Status Card */}
      <section className="qa-access-card">
        {testerName ? (
          <div className="qa-access-verified">
            <div className="qa-access-verified-left">
              <span className="qa-verified-dot" aria-hidden="true" />
              <div className="qa-access-identity">
                {editingName ? (
                  <div className="qa-rename-wrap">
                    <div className="qa-rename-form">
                      <span className="qa-access-name">Verified Tester:</span>
                      <input
                        type="text"
                        className="text-input qa-rename-input mono"
                        value={nameDraft}
                        maxLength={40}
                        autoFocus
                        disabled={savingName}
                        aria-label="Tester display name"
                        onChange={(e) => {
                          setNameDraft(e.target.value);
                          if (nameError) setNameError(null);
                        }}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            void handleSaveRename();
                          } else if (e.key === "Escape") {
                            e.preventDefault();
                            handleCancelRename();
                          }
                        }}
                      />
                      <button
                        type="button"
                        className="btn btn-primary"
                        disabled={savingName || nameDraft.trim().length < 2}
                        onClick={() => void handleSaveRename()}
                      >
                        <Check size={12} />
                        <span>{savingName ? "Saving..." : "Save"}</span>
                      </button>
                      <button
                        type="button"
                        className="btn btn-ghost"
                        disabled={savingName}
                        onClick={handleCancelRename}
                      >
                        Cancel
                      </button>
                    </div>
                    {nameError && <div className="qa-rename-error">{nameError}</div>}
                  </div>
                ) : (
                  <span className="qa-access-name-row">
                    <span className="qa-access-name">
                      Verified Tester: <strong className="mono">{testerName}</strong>
                    </span>
                    <button
                      type="button"
                      className="qa-rename-btn"
                      title="Edit display name"
                      aria-label="Edit display name"
                      onClick={handleStartRename}
                    >
                      <Pencil size={11} />
                      <span>Rename</span>
                    </button>
                  </span>
                )}
                <span className="qa-gpu-pill mono">
                  {hardware.gpu.name} · {vramGb} GB
                </span>
                {(onCopyVerifyCommand || onCopyTesterToken) && (
                  <div className="qa-token-actions">
                    <span
                      className="qa-token-mask mono"
                      title="Your tester token stays hidden on screen so screenshots never leak it"
                    >
                      <KeyRound size={11} />
                      <span>mxs_t_••••••</span>
                    </span>
                    {onCopyVerifyCommand && (
                      <button
                        type="button"
                        className="qa-token-btn"
                        title="Copy !verify command to DM MiniXS_Bot on Fluxer and unlock #testers"
                        onClick={() => void handleCopyTokenAction("verify")}
                      >
                        {copiedTokenKind === "verify" ? <Check size={11} /> : <Copy size={11} />}
                        <span>
                          {copiedTokenKind === "verify" ? "Copied !verify" : "Copy !verify Command"}
                        </span>
                      </button>
                    )}
                    {onCopyTesterToken && (
                      <button
                        type="button"
                        className="qa-token-btn"
                        title="Copy your saved tester invite token to clipboard"
                        onClick={() => void handleCopyTokenAction("token")}
                      >
                        {copiedTokenKind === "token" ? <Check size={11} /> : <Copy size={11} />}
                        <span>{copiedTokenKind === "token" ? "Copied Token" : "Copy Token"}</span>
                      </button>
                    )}
                  </div>
                )}
              </div>
            </div>
            <div className="qa-access-actions">
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => {
                  setComposerOpen((o) => !o);
                  setSubmitSuccess(null);
                  setSubmitError(null);
                }}
              >
                {composerOpen ? <X size={13} /> : <Plus size={13} />}
                <span>{composerOpen ? "Close Composer" : "New Report"}</span>
              </button>
              <button
                type="button"
                className="btn btn-ghost"
                disabled={signingOut}
                onClick={async () => {
                  setSigningOut(true);
                  try {
                    await onClearTesterKey();
                    setComposerOpen(false);
                    setEditingName(false);
                    setNameError(null);
                    if (filter === "mine") setFilter("all");
                  } finally {
                    setSigningOut(false);
                  }
                }}
              >
                <LogOut size={13} />
                <span>{signingOut ? "Signing out..." : "Sign out"}</span>
              </button>
            </div>
          </div>
        ) : (
          <div className="qa-access-guest" ref={applySectionRef}>
            <div className="qa-access-guest-head">
              <div className="qa-access-guest-copy">
                <div className="qa-access-guest-title">
                  {guestMode === "apply" ? <UserPlus size={14} /> : <KeyRound size={14} />}
                  <span>Selected Tester Program</span>
                </div>
                <p className="qa-access-guest-sub">
                  Everyone can follow live issues and developer updates below. Enter your invite key
                  or apply to help test MiniXS v2.0 builds across different GPUs.
                </p>
              </div>
              <div className="qa-guest-tabs" role="tablist" aria-label="Tester access options">
                <button
                  type="button"
                  role="tab"
                  aria-selected={guestMode === "apply"}
                  className={`qa-guest-tab ${guestMode === "apply" ? "active" : ""}`}
                  onClick={() => setGuestMode("apply")}
                >
                  <UserPlus size={12} />
                  <span>Apply to Become a Tester</span>
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={guestMode === "key"}
                  className={`qa-guest-tab ${guestMode === "key" ? "active" : ""}`}
                  onClick={() => setGuestMode("key")}
                >
                  <KeyRound size={12} />
                  <span>Enter Invite Key</span>
                </button>
              </div>
            </div>

            {guestMode === "key" ? (
              <>
                <form className="qa-unlock-bar" onSubmit={handleUnlockKey}>
                  <input
                    type="password"
                    className="input mono qa-unlock-input"
                    autoComplete="off"
                    spellCheck={false}
                    placeholder="Paste invite key (mxs_t_... or mvi_t_...)"
                    value={keyDraft}
                    onChange={(e) => {
                      setKeyDraft(e.target.value);
                      if (keyError) setKeyError(null);
                    }}
                  />
                  <button
                    type="submit"
                    className="btn btn-primary"
                    disabled={!keyDraft.trim() || verifyingKey}
                  >
                    {verifyingKey ? "Verifying..." : "Unlock"}
                  </button>
                </form>
                {keyError && (
                  <div className="tester-alert error" role="alert" style={{ marginTop: 8 }}>
                    <AlertCircle size={14} />
                    <span>{keyError}</span>
                  </div>
                )}
              </>
            ) : submittedAppId != null ? (
              <div className="qa-apply-confirmed" role="status">
                <CheckCircle2 size={18} className="qa-apply-confirmed-icon" />
                <div className="qa-apply-confirmed-body">
                  <div className="qa-apply-confirmed-title">
                    <strong>Application submitted</strong>
                    <span className="qa-status-pill triaged mono">
                      {submittedAppId > 0 ? `#${submittedAppId} · PENDING` : "PENDING"}
                    </span>
                  </div>
                  <p className="qa-apply-confirmed-sub">
                    Thanks for applying! Your application is in review. Once approved, MiniXS
                    Launcher will automatically claim and activate your invite key the next time you
                    open the launcher or this tab — no DM needed. You can also paste a key manually
                    under <strong>Enter Invite Key</strong> above.
                  </p>
                  {onCheckTesterClaim && (
                    <div style={{ marginTop: 8 }}>
                      <button
                        type="button"
                        className="btn"
                        style={{ height: 26, padding: "0 10px", fontSize: 11.5 }}
                        onClick={() => void onCheckTesterClaim()}
                      >
                        <RefreshCw size={11} />
                        <span>Check Approval Now</span>
                      </button>
                    </div>
                  )}
                </div>
              </div>
            ) : (
              <form className="qa-apply-form" onSubmit={handleSubmitApplication}>
                <div className="qa-apply-grid-2">
                  <label className="qa-field">
                    <span className="qa-field-label">
                      Contact Username <span className="qa-req">*</span>{" "}
                      <span className="qa-field-hint">(Discord / Fluxer / GitHub handle)</span>
                    </span>
                    <input
                      type="text"
                      className="input qa-control"
                      maxLength={64}
                      required
                      disabled={submittingApplication}
                      placeholder="e.g. @yourhandle on Discord, Fluxer, or GitHub"
                      value={applyContact}
                      onChange={(e) => {
                        setApplyContact(e.target.value);
                        if (applyError) setApplyError(null);
                      }}
                    />
                  </label>

                  <label className="qa-field">
                    <span className="qa-field-label">
                      Desired Display Name <span className="qa-req">*</span>
                    </span>
                    <input
                      type="text"
                      className="input qa-control"
                      maxLength={40}
                      required
                      disabled={submittingApplication}
                      placeholder="Name shown on QA reports (2–40 chars)"
                      value={applyDesiredName}
                      onChange={(e) => {
                        setApplyDesiredName(e.target.value);
                        if (applyError) setApplyError(null);
                      }}
                    />
                  </label>
                </div>

                <div className="qa-grid-3">
                  <label className="qa-field">
                    <span className="qa-field-label">Builds tested</span>
                    <input
                      type="number"
                      min={0}
                      max={999999}
                      step={1}
                      className="input qa-control mono"
                      disabled={submittingApplication}
                      value={applyBuildsTested}
                      onChange={(e) => setApplyBuildsTested(e.target.value)}
                    />
                  </label>

                  <label className="qa-field">
                    <span className="qa-field-label">Test runs completed</span>
                    <input
                      type="number"
                      min={0}
                      max={999999}
                      step={1}
                      className="input qa-control mono"
                      disabled={submittingApplication}
                      value={applyTestsRun}
                      onChange={(e) => setApplyTestsRun(e.target.value)}
                    />
                  </label>

                  <label className="qa-field">
                    <span className="qa-field-label">PortWatch reports uploaded</span>
                    <input
                      type="number"
                      min={0}
                      max={999999}
                      step={1}
                      className="input qa-control mono"
                      disabled={submittingApplication}
                      value={applyPortwatchReports}
                      onChange={(e) => setApplyPortwatchReports(e.target.value)}
                    />
                  </label>
                </div>

                <div className="qa-apply-bool-row">
                  <span className="qa-field-label">Have you ever run MiniXS / MiniVI before?</span>
                  <div className="qa-yesno-group" role="radiogroup" aria-label="Have you ever run MiniXS / MiniVI before?">
                    <button
                      type="button"
                      role="radio"
                      aria-checked={applyHasRunMiniVi}
                      disabled={submittingApplication}
                      className={`qa-yesno-btn ${applyHasRunMiniVi ? "active" : ""}`}
                      onClick={() => setApplyHasRunMiniVi(true)}
                    >
                      Yes
                    </button>
                    <button
                      type="button"
                      role="radio"
                      aria-checked={!applyHasRunMiniVi}
                      disabled={submittingApplication}
                      className={`qa-yesno-btn ${!applyHasRunMiniVi ? "active" : ""}`}
                      onClick={() => setApplyHasRunMiniVi(false)}
                    >
                      No
                    </button>
                  </div>
                </div>

                <label className="qa-field">
                  <span className="qa-field-label">
                    Why do you want to become a tester? <span className="qa-req">*</span>{" "}
                    <span className="qa-field-hint mono">
                      ({applyReasonTrimmed.length}/1500, min 10)
                    </span>
                  </span>
                  <textarea
                    className="qa-textarea"
                    rows={4}
                    maxLength={1500}
                    required
                    disabled={submittingApplication}
                    placeholder="Share your testing experience, what hardware/scenarios you can test, and how you can help evaluate MiniXS v2.0..."
                    value={applyReason}
                    onChange={(e) => {
                      setApplyReason(e.target.value);
                      if (applyError) setApplyError(null);
                    }}
                  />
                </label>

                <div className="qa-apply-hw-note">
                  <ShieldCheck size={13} />
                  <span>
                    Your GPU/RAM/OS specs (
                    <span className="mono">
                      {hardware.gpu.name} · {vramGb} GB · {hardware.system_ram_gb_label} ·{" "}
                      {hardware.os_name.replace(/\s*\(Build\s+\d+\)/i, "")}
                    </span>
                    ) are attached automatically so we can balance hardware coverage.
                  </span>
                </div>

                {applyError && (
                  <div className="tester-alert error" role="alert">
                    <AlertCircle size={14} />
                    <span>{applyError}</span>
                  </div>
                )}

                <div className="qa-apply-actions">
                  <button
                    type="submit"
                    className="btn btn-primary"
                    disabled={!canSubmitApplication}
                  >
                    <Send size={13} />
                    <span>{submittingApplication ? "Submitting..." : "Submit Application"}</span>
                  </button>
                </div>
              </form>
            )}
          </div>
        )}
      </section>

      {/* Collapsible New Report Composer (Verified Testers Only) */}
      {testerName && composerOpen && (
        <section className="qa-composer-card" onPaste={handleComposerPaste}>
          <div className="qa-composer-head">
            <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
              <h2>New Feedback Report</h2>
              <div className="seg" role="tablist" aria-label="Feedback composer mode">
                <button
                  type="button"
                  role="tab"
                  aria-selected={isQuickMode}
                  className={isQuickMode ? "active" : ""}
                  onClick={() => {
                    setReportMode("quick");
                    if (!QUICK_CATEGORIES.some((c) => c.value === category)) {
                      setCategory("crash");
                    }
                  }}
                >
                  Quick Report
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={!isQuickMode}
                  className={!isQuickMode ? "active" : ""}
                  onClick={() => setReportMode("detailed")}
                >
                  Detailed Report
                </button>
              </div>
            </div>
            <span className="qa-composer-meta mono">
              {!isQuickMode && selectedChoiceObj
                ? `${selectedChoiceObj.minivi_version ?? activeBuildVersion ?? "MiniXS"} · ${
                    selectedChoiceObj.res ?? effectiveResLabel(settings)
                  } · ${formatRtShort(selectedChoiceObj.rt_mode) ?? effectiveRtLabel(settings)}`
                : `${activeBuildVersion ?? "no build"} · ${effectiveResLabel(settings)} · ${effectiveRtLabel(
                    settings
                  )} · ${activeProfileId}`}
            </span>
          </div>

          <form className="qa-composer-form" onSubmit={handleSubmit}>
            {isQuickMode ? (
              <>
                <div className="qa-field">
                  <span className="qa-field-label">Category</span>
                  <div className="qa-quick-cats" role="radiogroup" aria-label="Quick report category">
                    {QUICK_CATEGORIES.map((c) => (
                      <button
                        key={c.value}
                        type="button"
                        role="radio"
                        aria-checked={category === c.value}
                        className={`qa-quick-cat-pill ${category === c.value ? "active" : ""}`}
                        onClick={() => setCategory(c.value)}
                      >
                        {c.label}
                      </button>
                    ))}
                  </div>
                </div>

                <label className="qa-field">
                  <span className="field-label-row">
                    <span className="qa-field-label">What happened?</span>
                    <span className="tester-char-count mono">
                      {detailsTrimmed.length}/4000 · Ctrl+V pastes screenshots
                    </span>
                  </span>
                  <textarea
                    className="qa-textarea"
                    rows={3}
                    maxLength={4000}
                    value={details}
                    onChange={(e) => setDetails(e.target.value)}
                    placeholder="Quick note on the bug, stutter, visual issue, or idea (min 4 chars) — title is generated automatically..."
                    required
                  />
                </label>
              </>
            ) : (
              <>
                <div className="qa-grid-3">
                  <label className="qa-field">
                    <span className="qa-field-label">Category</span>
                    <select
                      className="select qa-control"
                      value={category}
                      onChange={(e) => setCategory(e.target.value as TesterFeedbackCategory)}
                    >
                      {CATEGORIES.map((c) => (
                        <option key={c.value} value={c.value}>
                          {c.label}
                        </option>
                      ))}
                    </select>
                  </label>

                  <label className="qa-field">
                    <span className="qa-field-label">Severity</span>
                    <select
                      className="select qa-control"
                      value={severity}
                      onChange={(e) => setSeverity(e.target.value as TesterFeedbackSeverity)}
                    >
                      {SEVERITIES.map((s) => (
                        <option key={s.value} value={s.value}>
                          {s.label}
                        </option>
                      ))}
                    </select>
                  </label>

                  <label className="qa-field">
                    <span className="qa-field-label">Reproducibility</span>
                    <select
                      className="select qa-control"
                      value={repro}
                      onChange={(e) => setRepro(e.target.value as TesterFeedbackRepro)}
                    >
                      {REPROS.map((r) => (
                        <option key={r.value} value={r.value}>
                          {r.label}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>

                <div className="qa-grid-2">
                  <label className="qa-field">
                    <span className="field-label-row">
                      <span className="qa-field-label">Title</span>
                      <span className="tester-char-count mono">{titleTrimmed.length}/140</span>
                    </span>
                    <input
                      type="text"
                      className="input qa-control"
                      maxLength={140}
                      value={title}
                      onChange={(e) => setTitle(e.target.value)}
                      placeholder="Short summary of the issue or suggestion (3–140 chars)"
                      required
                    />
                  </label>

                  <label className="qa-field">
                    <span className="field-label-row">
                      <span className="qa-field-label">Scene / Area (optional)</span>
                      <span className="tester-char-count mono">{location.trim().length}/140</span>
                    </span>
                    <input
                      type="text"
                      className="input qa-control"
                      maxLength={140}
                      value={location}
                      onChange={(e) => setLocation(e.target.value)}
                      placeholder="e.g. Intro interior / highway / menu"
                    />
                  </label>
                </div>

                <label className="qa-field">
                  <span className="field-label-row">
                    <span className="qa-field-label">Details &amp; Steps to Reproduce</span>
                    <span className="tester-char-count mono">{detailsTrimmed.length}/4000</span>
                  </span>
                  <textarea
                    className="qa-textarea"
                    rows={4}
                    maxLength={4000}
                    value={details}
                    onChange={(e) => setDetails(e.target.value)}
                    placeholder="What happened, what you expected, and steps to reproduce (10–4000 chars)..."
                    required
                  />
                </label>
              </>
            )}

            {/* Screenshot Dropzone / File Picker / Ctrl+V Paste (Quick & Detailed) */}
            <div className="qa-attach-box">
              <div className="qa-attach-head">
                <span className="qa-field-label" style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                  <ImageIcon size={13} />
                  <span>
                    Screenshots ({attachedImages.length}/{MAX_FEEDBACK_IMAGES})
                  </span>
                </span>
                <span className="qa-attach-hint">
                  Drop, pick, or paste (<span className="mono">Ctrl+V</span>) &mdash; auto-resized
                  &le; 1280px WebP/JPEG (&le; 250 KB)
                </span>
              </div>

              <input
                ref={imageInputRef}
                type="file"
                accept="image/png,image/jpeg,image/webp"
                multiple
                style={{ display: "none" }}
                onChange={(e) => {
                  if (e.target.files && e.target.files.length > 0) {
                    void handleAddScreenshotFiles(e.target.files);
                  }
                  e.target.value = "";
                }}
              />

              <div
                className={`qa-shot-dropzone ${dropActive ? "active" : ""} ${
                  attachedImages.length >= MAX_FEEDBACK_IMAGES ? "full" : ""
                }`}
                onDragOver={(e) => {
                  e.preventDefault();
                  if (attachedImages.length < MAX_FEEDBACK_IMAGES) setDropActive(true);
                }}
                onDragLeave={() => setDropActive(false)}
                onDrop={(e) => {
                  e.preventDefault();
                  setDropActive(false);
                  if (e.dataTransfer?.files && e.dataTransfer.files.length > 0) {
                    void handleAddScreenshotFiles(e.dataTransfer.files);
                  }
                }}
              >
                <div className="qa-shot-dropzone-row">
                  <span className="qa-shot-dropzone-copy">
                    <Upload size={13} />
                    <span>
                      {compressingImages
                        ? "Compressing screenshot..."
                        : attachedImages.length >= MAX_FEEDBACK_IMAGES
                        ? `Maximum ${MAX_FEEDBACK_IMAGES} screenshots attached`
                        : "Drag screenshots here, press Ctrl+V anywhere in this form, or browse"}
                    </span>
                  </span>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: 26, padding: "0 10px", fontSize: 11.5 }}
                    disabled={compressingImages || attachedImages.length >= MAX_FEEDBACK_IMAGES}
                    onClick={() => imageInputRef.current?.click()}
                  >
                    Add Screenshot...
                  </button>
                </div>

                {attachedImages.length > 0 && (
                  <div className="qa-shot-preview-grid">
                    {attachedImages.map((img) => (
                      <div key={img.id} className="qa-shot-preview-item">
                        <img
                          src={img.previewUrl}
                          alt={img.fileName}
                          className="qa-shot-preview-img"
                        />
                        <div className="qa-shot-preview-meta mono">
                          <span>
                            {img.width}×{img.height}
                          </span>
                          <span>{Math.max(1, Math.round(img.decodedBytes / 1024))} KB</span>
                        </div>
                        <button
                          type="button"
                          className="qa-shot-remove-btn"
                          title="Remove screenshot"
                          aria-label={`Remove ${img.fileName}`}
                          onClick={() =>
                            setAttachedImages((prev) => prev.filter((x) => x.id !== img.id))
                          }
                        >
                          <X size={11} />
                        </button>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {imageError && (
                <div className="tester-alert error" role="alert" style={{ marginTop: 4 }}>
                  <AlertCircle size={13} />
                  <span>{imageError}</span>
                </div>
              )}
            </div>

            {/* Log Attachment: Compact checkbox in Quick mode, full picker in Detailed mode */}
            {isQuickMode ? (
              <div className="qa-visibility-box">
                <label className="qa-check-row">
                  <input
                    type="checkbox"
                    checked={quickAttachLatestLog}
                    onChange={(e) => setQuickAttachLatestLog(e.target.checked)}
                  />
                  <span>
                    <strong>Attach latest run log</strong>
                    <span className="qa-check-sub">
                      Automatically attaches your sanitized latest session log &amp; GPU specs (paths,
                      usernames, and keys are scrubbed).
                    </span>
                  </span>
                </label>
              </div>
            ) : (
              <div className="qa-attach-box">
                <div className="qa-attach-head">
                  <span className="qa-field-label" style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                    <FileText size={13} />
                    <span>Attached Run / Log</span>
                  </span>
                  <span className="qa-attach-hint">
                    Attaches that run&apos;s metadata + sanitized log slice
                  </span>
                </div>
                <div className="qa-attach-controls">
                  <select
                    aria-label="Attached run or log file"
                    className="select qa-control mono"
                    style={{ flex: 1, minWidth: 0 }}
                    value={selectedLogOption}
                    onChange={(e) => setSelectedLogOption(e.target.value)}
                  >
                    <option value="none">No log attached</option>
                    <option value="latest">
                      Latest run
                      {lastPerfCandidate
                        ? ` (${lastPerfCandidate.minivi_version} · ${lastPerfCandidate.res}${
                            lastPerfCandidate.avg_fps != null
                              ? ` · ${lastPerfCandidate.avg_fps.toFixed(1)} fps`
                              : ""
                          } · ${lastPerfCandidate.exit_status})`
                        : hasRecentLog
                        ? " (most recent session / saved log)"
                        : " (no recent log yet)"}
                    </option>
                    {customLogPath && (
                      <option value="custom">Custom file: {baseFileName(customLogPath)}</option>
                    )}
                    {logChoices.length > 0 && (
                      <optgroup label="Saved Runs & Play Logs (last 15)">
                        {logChoices.map((c) => (
                          <option key={c.id} value={c.id}>
                            {c.label}
                          </option>
                        ))}
                      </optgroup>
                    )}
                  </select>
                  <button
                    type="button"
                    className="btn"
                    onClick={handleBrowseLogFile}
                    title="Pick any .log or .txt file from disk"
                  >
                    <FolderOpen size={13} />
                    <span>Browse .log file...</span>
                  </button>
                  <button
                    type="button"
                    className="icon-btn"
                    disabled={loadingLogChoices}
                    onClick={refreshLogChoices}
                    title="Refresh saved runs & logs list"
                    aria-label="Refresh saved runs and logs"
                  >
                    <RefreshCw size={13} className={loadingLogChoices ? "spin" : undefined} />
                  </button>
                </div>
                <div className="tester-privacy-note">
                  <ShieldCheck size={12} />
                  <span>
                    Hardware ({hardware.gpu.name} {vramGb} GB) is attached automatically. Local Windows
                    paths, usernames, hostnames, emails, and invite keys are always scrubbed.
                  </span>
                </div>
              </div>
            )}

            {/* Anonymous-by-default Name Visibility Controls */}
            <div className="qa-visibility-box">
              <label className="qa-check-row">
                <input
                  type="checkbox"
                  checked={showName}
                  onChange={(e) => {
                    const next = e.target.checked;
                    setShowName(next);
                    if (rememberShowName) {
                      onSaveShowNameDefault(next).catch(() => {});
                    }
                  }}
                />
                <span>
                  <strong>Show my name publicly on this report</strong>
                  <span className="qa-check-sub">
                    Off = shown publicly as &ldquo;Verified Tester&rdquo;; dev always sees your
                    tester name ({testerName}).
                  </span>
                </span>
              </label>

              <label className="qa-check-row subtle">
                <input
                  type="checkbox"
                  checked={rememberShowName}
                  onChange={(e) => {
                    const checked = e.target.checked;
                    setRememberShowName(checked);
                    if (checked) {
                      onSaveShowNameDefault(showName).catch(() => {});
                    }
                  }}
                />
                <span>Remember my choice for future reports</span>
              </label>
            </div>

            {submitError && (
              <div className="tester-alert error" role="alert">
                <AlertCircle size={14} />
                <span>{submitError}</span>
              </div>
            )}

            {submitSuccess && (
              <div className="tester-alert success" role="status">
                <CheckCircle2 size={14} />
                <span>
                  Submitted report <strong className="mono">#{submitSuccess.id ?? "—"}</strong>
                  {submitSuccess.report_log_id != null && (
                    <>
                      {" "}
                      (linked log <strong className="mono">#{submitSuccess.report_log_id}</strong>
                      {submitSuccess.log_trimmed ? ", smart-sliced" : ""})
                    </>
                  )}
                  {" — "}thank you!
                </span>
              </div>
            )}

            <div className="tester-form-actions">
              <span className="tester-validation-hint">
                {!isQuickMode && titleTrimmed.length > 0 && titleTrimmed.length < 3
                  ? "Title needs at least 3 characters."
                  : isQuickMode && detailsTrimmed.length > 0 && detailsTrimmed.length < 4
                  ? "Message needs at least 4 characters."
                  : !isQuickMode && detailsTrimmed.length > 0 && detailsTrimmed.length < 10
                  ? "Details need at least 10 characters."
                  : `Public author: ${showName ? testerName : "Verified Tester (anonymous)"}`}
              </span>
              <button type="submit" className="btn btn-primary" disabled={!canSubmit}>
                <Send size={13} />
                <span>
                  {submitting
                    ? "Submitting..."
                    : isQuickMode
                    ? "Send Quick Report"
                    : "Submit Report"}
                </span>
              </button>
            </div>
          </form>
        </section>
      )}

      {/* Main Live QA Feed */}
      <section className="qa-feed-section">
        <div className="qa-feed-toolbar">
          <div className="seg" role="tablist" aria-label="Filter QA reports">
            <button
              type="button"
              className={filter === "all" ? "active" : ""}
              onClick={() => setFilter("all")}
            >
              All ({statusCounts.all})
            </button>
            <button
              type="button"
              className={filter === "open" ? "active" : ""}
              onClick={() => setFilter("open")}
            >
              Open ({statusCounts.open})
            </button>
            <button
              type="button"
              className={filter === "triaged" ? "active" : ""}
              onClick={() => setFilter("triaged")}
            >
              Triaged ({statusCounts.triaged})
            </button>
            <button
              type="button"
              className={filter === "fixed" ? "active" : ""}
              onClick={() => setFilter("fixed")}
            >
              Fixed ({statusCounts.fixed})
            </button>
            {testerName && (
              <button
                type="button"
                className={filter === "mine" ? "active" : ""}
                onClick={() => setFilter("mine")}
              >
                My Reports
              </button>
            )}
          </div>

          <button
            type="button"
            className="btn"
            disabled={loadingFeed}
            onClick={() => {
              if (!testerName && onCheckTesterClaim) {
                void onCheckTesterClaim();
              }
              if (filter === "mine") loadMyReports();
              else loadPublicFeed();
            }}
          >
            <RefreshCw size={13} className={loadingFeed ? "spin" : undefined} />
            <span>{loadingFeed ? "Refreshing..." : "Refresh"}</span>
          </button>
        </div>

        {feedError && (
          <div className="tester-alert error" role="alert">
            <AlertCircle size={14} />
            <span>{feedError}</span>
          </div>
        )}

        {!loadingFeed && !feedError && visibleCards.length === 0 ? (
          <div className="qa-empty">
            {filter === "mine"
              ? `You haven't submitted any reports yet under ${testerName}.`
              : "No reports match this filter yet."}
          </div>
        ) : (
          <div className="qa-feed-list">
            {visibleCards.map((card) => {
              const isExpanded = expandedIds.has(card.id);
              const rtTag = formatRtShort(card.rt_mode);
              const resRt = [card.res, rtTag].filter(Boolean).join(" / ");
              const gpuLabel = card.gpu
                ? card.vram_gb
                  ? `${card.gpu} ${card.vram_gb}GB`
                  : card.gpu
                : null;
              return (
                <article
                  key={`${filter}-${card.id}`}
                  className={`qa-card ${isExpanded ? "expanded" : ""}`}
                >
                  <button
                    type="button"
                    className="qa-card-trigger"
                    onClick={() => toggleExpand(card.id)}
                    aria-expanded={isExpanded}
                  >
                    <div className="qa-card-top">
                      <div className="qa-card-badges">
                        <span className={statusClassName(card.status)}>
                          {statusDisplayLabel(card.status)}
                        </span>
                        <span className="qa-cat-pill mono">{card.category}</span>
                        <span className="qa-card-id mono">#{card.id}</span>
                        <span className="qa-card-title">{card.title}</span>
                      </div>
                      <span className="qa-card-chevron" aria-hidden="true">
                        {isExpanded ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                      </span>
                    </div>

                    <div className="qa-card-meta mono">
                      <span>{card.author}</span>
                      {gpuLabel && <span>· {gpuLabel}</span>}
                      {card.minivi_version && <span>· {card.minivi_version}</span>}
                      {resRt && <span>· {resRt}</span>}
                      {card.avg_fps != null && <span>· {card.avg_fps.toFixed(1)} fps</span>}
                      {card.report_log_id != null && <span>· log #{card.report_log_id}</span>}
                      {card.images.length > 0 && (
                        <span>
                          · {card.images.length} image{card.images.length === 1 ? "" : "s"}
                        </span>
                      )}
                      <span className="qa-card-time">{formatRelativeTime(card.received_at)}</span>
                    </div>
                  </button>

                  {card.images.length > 0 && (
                    <div className="qa-card-thumbs" aria-label="Attached screenshots">
                      {card.images.map((img, idx) => (
                        <button
                          key={img.id ?? idx}
                          type="button"
                          className="qa-card-thumb-btn"
                          title={`View screenshot (${img.width}×${img.height})`}
                          onClick={(e) => {
                            e.stopPropagation();
                            setLightbox({
                              images: card.images,
                              index: idx,
                              title: `#${card.id} — ${card.title}`,
                            });
                          }}
                        >
                          <img
                            src={img.url}
                            alt={`Report #${card.id} screenshot ${idx + 1}`}
                            loading="lazy"
                          />
                        </button>
                      ))}
                    </div>
                  )}

                  {card.admin_note && card.admin_note.trim() !== "" && (
                    <div className="qa-dev-note">
                      <div className="qa-dev-note-head">
                        <MessageSquare size={12} />
                        <span>Dev Note</span>
                      </div>
                      <p>{card.admin_note}</p>
                    </div>
                  )}

                  {isExpanded && (
                    <div className="qa-card-body">
                      {card.location && card.location.trim() !== "" && (
                        <div className="qa-card-location">
                          <span className="qa-card-location-label">Scene / Area:</span>{" "}
                          <span>{card.location}</span>
                        </div>
                      )}
                      {card.details && card.details.trim() !== "" ? (
                        <p className="qa-card-details">{card.details}</p>
                      ) : (
                        <p className="qa-card-details muted">No additional details recorded.</p>
                      )}
                    </div>
                  )}
                </article>
              );
            })}
          </div>
        )}
      </section>

      {/* Full-size Screenshot Lightbox Modal */}
      {lightbox && lightbox.images[lightbox.index] && (
        <div
          className="qa-lightbox-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label={lightbox.title}
          onClick={() => setLightbox(null)}
        >
          <div className="qa-lightbox-dialog" onClick={(e) => e.stopPropagation()}>
            <div className="qa-lightbox-head">
              <div className="qa-lightbox-title">
                <strong>{lightbox.title}</strong>
                <span className="mono" style={{ color: "var(--text-muted)", fontSize: 11.5 }}>
                  {lightbox.index + 1}/{lightbox.images.length} ·{" "}
                  {lightbox.images[lightbox.index].width}×{lightbox.images[lightbox.index].height}
                  {lightbox.images[lightbox.index].bytes > 0
                    ? ` · ${Math.max(1, Math.round(lightbox.images[lightbox.index].bytes / 1024))} KB`
                    : ""}
                </span>
              </div>
              <button
                type="button"
                className="icon-btn"
                title="Close (Esc)"
                aria-label="Close screenshot preview"
                onClick={() => setLightbox(null)}
              >
                <X size={15} />
              </button>
            </div>
            <div className="qa-lightbox-stage">
              {lightbox.images.length > 1 && (
                <button
                  type="button"
                  className="qa-lightbox-nav prev"
                  aria-label="Previous screenshot"
                  onClick={() =>
                    setLightbox((prev) =>
                      prev
                        ? {
                            ...prev,
                            index: (prev.index - 1 + prev.images.length) % prev.images.length,
                          }
                        : prev
                    )
                  }
                >
                  <ChevronLeft size={18} />
                </button>
              )}
              <img
                src={lightbox.images[lightbox.index].url}
                alt={lightbox.title}
                className="qa-lightbox-img"
              />
              {lightbox.images.length > 1 && (
                <button
                  type="button"
                  className="qa-lightbox-nav next"
                  aria-label="Next screenshot"
                  onClick={() =>
                    setLightbox((prev) =>
                      prev ? { ...prev, index: (prev.index + 1) % prev.images.length } : prev
                    )
                  }
                >
                  <ChevronRight size={18} />
                </button>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
