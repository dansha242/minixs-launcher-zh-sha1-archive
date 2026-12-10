import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Copy,
  Gamepad2,
  Keyboard,
  X,
} from "lucide-react";

import { api } from "./api/tauri";
import {
  filterVisibleMiniViReleases,
  findNewerStableMiniViRelease,
  pickRecommendedStableRelease,
} from "./utils/updates";
import { DoctorModal } from "./components/DoctorModal";
import { FaqModal } from "./components/FaqModal";
import { LabRunsView } from "./components/LabRunsView";
import { LogsReportView } from "./components/LogsReportView";
import { ModsView } from "./components/ModsView";
import { PlayView } from "./components/PlayView";
import { SavesView } from "./components/SavesView";
import { LinuxRunnerSection } from "./components/LinuxRunnerSection";
import { SettingsView } from "./components/SettingsView";
import { SetupView } from "./components/SetupView";
import { Sidebar } from "./components/Sidebar";
import { TesterFeedbackView } from "./components/TesterFeedbackView";
import { UpdaterSplashCard, mapProgressToSplashProps } from "./components/UpdaterSplash";
import { WhatsNewModal, type WhatsNewTab } from "./components/WhatsNewModal";
import {
  PerfLogShareModal,
  type PerfLogShareTarget,
} from "./components/PerfLogShareModal";
import type {
  BootstrapState,
  DoctorReport,
  LabRunReadyEvent,
  LabRunRecord,
  LauncherAdvisories,
  LauncherUpdateInfo,
  LauncherUpdateProgress,
  LaunchSettings,
  LogAnalysis,
  MiniViReleaseInfo,
  ModsState,
  NavTab,
  PerfLogPromptCandidate,
  PlayLogTimeSeries,
  PresentMonRecordingState,
  PresentMonStatus,
  ReportPreview,
  SaveBackupInfo,
  ScreenshotInfo,
  SourceBuildProgress,
  SourceCommitInfo,
  TelemetryPreview,
} from "./types/launcher";

export default function App() {
  const [state, setState] = useState<BootstrapState | null>(null);
  // Hardware with `gpu` swapped for the adapter pinned in Settings, so every capability
  // check (RT, mesh shaders, DLSS) follows the GPU the game will actually run on.
  const hw = useMemo(() => {
    const hardware = state?.hardware;
    if (!hardware) return null;
    const pinned = state?.config.launch_settings.gpu_adapter;
    const selected = pinned
      ? hardware.all_gpus.find((g) => g.name === pinned)
      : undefined;
    return selected ? { ...hardware, gpu: selected } : hardware;
  }, [state?.hardware, state?.config.launch_settings.gpu_adapter]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [activeTab, setActiveTab] = useState<NavTab>("play");

  const [releases, setReleases] = useState<MiniViReleaseInfo[]>([]);
  const [saveBackups, setSaveBackups] = useState<SaveBackupInfo[]>([]);
  const [saveBackupBusy, setSaveBackupBusy] = useState(false);
  const [releasesLoading, setReleasesLoading] = useState(false);
  const [releasesError, setReleasesError] = useState<string | null>(null);

  const [commits, setCommits] = useState<SourceCommitInfo[]>([]);
  const [commitsLoading, setCommitsLoading] = useState(false);
  const [commitsError, setCommitsError] = useState<string | null>(null);
  const [buildProgress, setBuildProgress] = useState<SourceBuildProgress | null>(null);
  const [installingReleaseTag, setInstallingReleaseTag] = useState<string | null>(null);
  const [launcherUpdate, setLauncherUpdate] = useState<LauncherUpdateInfo | null>(null);
  const [latestLauncherRelease, setLatestLauncherRelease] = useState<LauncherUpdateInfo | null>(null);
  const [whatsNewTab, setWhatsNewTab] = useState<WhatsNewTab | null>(null);
  const [faqOpen, setFaqOpen] = useState(false);
  const [doctorReport, setDoctorReport] = useState<DoctorReport | null>(null);
  const [lastCrashDoctor, setLastCrashDoctor] = useState<DoctorReport | null>(null);
  const [sdkRestartNotice, setSdkRestartNotice] = useState<string | null>(null);
  const [doctorBusyPath, setDoctorBusyPath] = useState<string | null>(null);
  const [syncingPipelines, setSyncingPipelines] = useState(false);
  const [advisories, setAdvisories] = useState<LauncherAdvisories | null>(null);
  const [launcherUpdateProgress, setLauncherUpdateProgress] =
    useState<LauncherUpdateProgress | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const selfUpdateLockRef = useRef(false);
  const lastUpdateCheckRef = useRef(0);
  const notifiedVersionRef = useRef<string | null>(null);
  const [splashState, setSplashState] = useState<"visible" | "fading" | "gone">("visible");

  useEffect(() => {
    autoSendReportsRef.current = Boolean(
      state?.config.auto_send_reports && state?.config.report_endpoint_url?.trim()
    );
  }, [state?.config.auto_send_reports, state?.config.report_endpoint_url]);

  useEffect(() => {
    const fadeTimer = setTimeout(() => setSplashState("fading"), 650);
    const doneTimer = setTimeout(() => setSplashState("gone"), 1150);
    return () => {
      clearTimeout(fadeTimer);
      clearTimeout(doneTimer);
    };
  }, []);

  const [selectedLogPath, setSelectedLogPath] = useState<string>("");
  const [selectedLogContent, setSelectedLogContent] = useState<string>("");
  const [logAnalysis, setLogAnalysis] = useState<LogAnalysis | null>(null);
  const [logViewMode, setLogViewMode] = useState<"analytics" | "raw">("raw");
  const [playLogTimeseries, setPlayLogTimeseries] = useState<PlayLogTimeSeries | null>(null);
  const [loadingTimeseries, setLoadingTimeseries] = useState(false);
  const [timeseriesError, setTimeseriesError] = useState<string | null>(null);
  const [compareLogPath, setCompareLogPath] = useState<string>("");
  const [compareSeries, setCompareSeries] = useState<PlayLogTimeSeries | null>(null);
  const [loadingCompare, setLoadingCompare] = useState(false);
  const [reportPreview, setReportPreview] = useState<ReportPreview | null>(null);
  const [screenshots, setScreenshots] = useState<ScreenshotInfo[]>([]);
  const [capturingScreenshot, setCapturingScreenshot] = useState(false);
  const [sendingReport, setSendingReport] = useState(false);
  const autoSendReportsRef = useRef(false);

  const [toast, setToast] = useState<{ message: string; tone: "info" | "error" } | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  const [claimedApproval, setClaimedApproval] = useState<{
    key: string;
    testerName: string;
  } | null>(null);
  const [copiedClaimKind, setCopiedClaimKind] = useState<"verify" | "key" | null>(null);
  const claimInFlightRef = useRef(false);
  const startupClaimCheckedRef = useRef(false);
  const [gameFolderError, setGameFolderError] = useState<string | null>(null);
  const [seriesXrtOffModalOpen, setSeriesXrtOffModalOpen] = useState(false);
  const [seriesXrtModalBusy, setSeriesXrtModalBusy] = useState(false);
  const [guardrailModal, setGuardrailModal] = useState<null | "vram6gb" | "fsr720p">(null);
  const [guardrailBusy, setGuardrailBusy] = useState(false);
  const [autoTuning, setAutoTuning] = useState(false);
  const [savingInputMode, setSavingInputMode] = useState(false);

  const [labRuns, setLabRuns] = useState<LabRunRecord[]>([]);
  const [focusedLabRunId, setFocusedLabRunId] = useState<string | null>(null);
  const [modsState, setModsState] = useState<ModsState | null>(null);
  const [modsBusy, setModsBusy] = useState(false);
  const [autoOpenTesterApp, setAutoOpenTesterApp] = useState(false);
  const [labRunReady, setLabRunReady] = useState<LabRunReadyEvent | null>(null);
  const [presentMonStatus, setPresentMonStatus] = useState<PresentMonStatus | null>(null);
  const [presentMonRecording, setPresentMonRecording] = useState<PresentMonRecordingState>({
    active: false,
    run_id: null,
    started_at_unix: null,
    note: null,
  });
  const [togglingPresentMon, setTogglingPresentMon] = useState(false);
  const [installingPresentMon, setInstallingPresentMon] = useState(false);
  const [telemetryPreview, setTelemetryPreview] = useState<TelemetryPreview | null>(null);
  const [onlineCount, setOnlineCount] = useState<number | null>(null);
  const [refreshingOnline, setRefreshingOnline] = useState(false);
  const lastOnlineFetchRef = useRef(0);
  const [consentPresence, setConsentPresence] = useState(false);
  const [consentTelemetry, setConsentTelemetry] = useState(false);
  const [consentPreviewOpen, setConsentPreviewOpen] = useState(false);
  const [savingConsent, setSavingConsent] = useState(false);
  const consentInitializedRef = useRef(false);
  const [perfLogShareTarget, setPerfLogShareTarget] = useState<PerfLogShareTarget | null>(null);
  const [perfLogShareError, setPerfLogShareError] = useState<string | null>(null);
  const [lastPerfCandidate, setLastPerfCandidate] = useState<PerfLogPromptCandidate | null>(null);
  const [liveSessionUploaded, setLiveSessionUploaded] = useState(false);
  const [sharingPerfLog, setSharingPerfLog] = useState(false);
  const perfLogShareLockRef = useRef(false);
  const [uploadedLogKeys, setUploadedLogKeys] = useState<Set<string>>(() => new Set());
  const uploadedLogKeysRef = useRef<Set<string>>(new Set());

  const markLogKeyUploaded = useCallback((...keys: (string | null | undefined)[]) => {
    const clean = keys
      .map((k) => {
        if (!k?.trim()) return "";
        const base = k.trim().split(/[\\/]/).pop() ?? k.trim();
        return base.toLowerCase();
      })
      .filter(Boolean);
    if (clean.length === 0) return;
    setUploadedLogKeys((prev) => {
      const next = new Set(prev);
      for (const k of clean) next.add(k);
      uploadedLogKeysRef.current = next;
      return next;
    });
  }, []);

  const showToast = useCallback((msg: string, tone: "info" | "error" = "info") => {
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    setToast({ message: msg, tone });
    toastTimerRef.current = window.setTimeout(
      () => {
        setToast((prev) => (prev?.message === msg ? null : prev));
        toastTimerRef.current = null;
      },
      tone === "error" ? 7500 : 4200
    );
  }, []);

  const refreshLabRuns = useCallback(async () => {
    try {
      const list = await api.listLabRuns();
      setLabRuns(list);
    } catch {
      // Non-fatal
    }
  }, []);

  const refreshPresentMonStatus = useCallback(async () => {
    try {
      const status = await api.getPresentmonStatus();
      setPresentMonStatus(status);
    } catch {
      // Non-fatal
    }
  }, []);

  const refreshTelemetryPreview = useCallback(async () => {
    try {
      const preview = await api.getTelemetryPreview();
      setTelemetryPreview(preview);
    } catch {
      // Non-fatal
    }
  }, []);

  const refreshOnlineCount = useCallback(async (manual = false) => {
    const now = Date.now();
    if (!manual && now - lastOnlineFetchRef.current < 60 * 1000) {
      return;
    }
    lastOnlineFetchRef.current = now;
    if (manual) setRefreshingOnline(true);
    try {
      const count = await api.getOnlineCount();
      if (typeof count === "number") {
        setOnlineCount(count);
      }
    } catch {
      // Non-fatal / offline
    } finally {
      if (manual) setRefreshingOnline(false);
    }
  }, []);

  const refreshReleases = useCallback(async (force = false) => {
    setReleasesLoading(true);
    setReleasesError(null);
    try {
      const list = await api.fetchReleases(force);
      setReleases(list);
    } catch (e) {
      setReleasesError(String(e));
    } finally {
      setReleasesLoading(false);
    }
  }, []);

  const refreshCommits = useCallback(async (force = false) => {
    setCommitsLoading(true);
    setCommitsError(null);
    try {
      const list = await api.fetchSourceCommits(force);
      setCommits(list);
    } catch (e) {
      setCommitsError(String(e));
    } finally {
      setCommitsLoading(false);
    }
  }, []);

  const refreshReportPreview = useCallback(async () => {
    try {
      const preview = await api.getReportPreview();
      setReportPreview(preview);
    } catch {
      // Non-fatal
    }
  }, []);

  useEffect(() => {
    let active = true;
    const unlisteners: (() => void)[] = [];

    const refreshAdvisories = (force = false) => {
      api
        .fetchAdvisories(force)
        .then((adv) => {
          if (active) setAdvisories(adv);
        })
        .catch(() => {});
    };

    const silentCheckForUpdate = async (
      allowAutoInstall: boolean,
      autoInstallEnabled: boolean,
      forceRevalidate = false
    ) => {
      refreshAdvisories(forceRevalidate);
      if (selfUpdateLockRef.current) return;
      lastUpdateCheckRef.current = Date.now();
      try {
        const u = await api.checkSelfUpdate(forceRevalidate);
        if (!active) return;
        if (u) setLatestLauncherRelease(u);
        if (u?.update_available) {
          setLauncherUpdate(u);
          if (allowAutoInstall && autoInstallEnabled && u.can_auto_update && !selfUpdateLockRef.current) {
            selfUpdateLockRef.current = true;
            setLauncherUpdateProgress({
              stage: "downloading",
              percent: 2,
              message: `Auto-updating to v${u.latest_version}...`,
            });
            try {
              await api.installSelfUpdate(u);
            } catch (e) {
              selfUpdateLockRef.current = false;
              setLauncherUpdateProgress(null);
              showToast(`Auto-update failed: ${e}`);
            }
          } else if (notifiedVersionRef.current !== u.latest_version) {
            notifiedVersionRef.current = u.latest_version;
            showToast(`MiniXS Launcher v${u.latest_version} is available.`);
          }
        } else {
          setLauncherUpdate(null);
        }
      } catch {
        // Non-fatal background check
      }
    };

    (async () => {
      let autoUpdateEnabled = false;
      let relaunchedAfterUpdate = false;
      let isIdle = true;
      try {
        const boot = await api.getBootstrapState();
        if (!active) return;
        const bootPreload = boot.preload_progress
          ? {
              ...boot.preload_progress,
              started_at_ms:
                boot.preload_progress.started_at_ms && boot.preload_progress.started_at_ms > 0
                  ? boot.preload_progress.started_at_ms
                  : Date.now() - Math.max(0, boot.preload_progress.elapsed_secs) * 1000,
            }
          : null;
        setState({ ...boot, preload_progress: bootPreload });
        if (boot.presentmon_recording) {
          setPresentMonRecording(boot.presentmon_recording);
        }
        autoUpdateEnabled = boot.config.auto_update_launcher;
        relaunchedAfterUpdate = boot.relaunched_after_update;
        isIdle =
          boot.process_status.phase !== "running" &&
          boot.process_status.phase !== "preloading" &&
          boot.process_status.phase !== "helper_running";
        if (boot.initial_tab) {
          setActiveTab(boot.initial_tab);
        }
        document.documentElement.setAttribute(
          "data-theme",
          boot.config.theme === "light" ? "light" : "dark"
        );
        if (boot.relaunched_after_update) {
          showToast(`Updated to MiniXS Launcher v${boot.launcher_version}.`);
        }
      } catch (e) {
        if (active) setLoadError(String(e));
      }

      // When auto-update is enabled, the compact startup updater window already checked & installed
      // before revealing main; still fetch cached release notes for What's New without installing.
      if (autoUpdateEnabled || relaunchedAfterUpdate) {
        refreshAdvisories(true);
        api
          .checkSelfUpdate(false)
          .then((u) => {
            if (active && u) setLatestLauncherRelease(u);
          })
          .catch(() => {});
      } else {
        silentCheckForUpdate(isIdle, false, true);
      }

      unlisteners.push(
        await api.onProcessLog((line) => {
          setState((prev) => {
            if (!prev) return prev;
            const nextLogs = [...prev.session_logs, line];
            if (nextLogs.length > 5000) nextLogs.splice(0, nextLogs.length - 5000);
            return { ...prev, session_logs: nextLogs };
          });
        })
      );

      unlisteners.push(
        await api.onProcessStatus((status) => {
          setState((prev) => (prev ? { ...prev, process_status: status } : prev));
          if (
            status.phase === "exited_ok" ||
            status.phase === "exited_with_error" ||
            status.phase === "idle"
          ) {
            setPresentMonRecording({
              active: false,
              run_id: null,
              started_at_unix: null,
              note: null,
            });
          }
          if (status.phase === "exited_ok" || status.phase === "exited_with_error") {
            api
              .refreshPreflight()
              .then((preflight) =>
                setState((prev) => (prev ? { ...prev, preflight } : prev))
              )
              .catch(() => {});
            api
              .listLogs()
              .then((victory_logs) =>
                setState((prev) => (prev ? { ...prev, victory_logs } : prev))
              )
              .catch(() => {});

            // Post-SDK install restart confirmation (KittyCat Rev 2 §1.4)
            const labelLower = status.task_label.toLowerCase();
            if (
              status.phase === "exited_ok" &&
              (labelLower.includes("get-mfg") ||
                labelLower.includes("get-dlss") ||
                labelLower.includes("get-fsr") ||
                labelLower.includes("get-xess") ||
                labelLower.includes("get-d3d12") ||
                labelLower.includes("agility") ||
                labelLower.includes("mfg") ||
                labelLower.includes("dlss") ||
                labelLower.includes("fsr") ||
                labelLower.includes("xess"))
            ) {
              const msg = "Installed. Restart the game (or launcher) for it to take effect.";
              setSdkRestartNotice(`${status.task_label}: ${msg}`);
              showToast(msg);
            }

            // Opt-in automatic sanitized report submission after gameplay runs exit
            const isHelper =
              status.task_label.includes("get-") ||
              status.task_label.includes("preload") ||
              status.task_label.toLowerCase().includes("warm");
            if (autoSendReportsRef.current && !isHelper) {
              const trigger =
                status.phase === "exited_with_error" ? "auto_crash" : "auto_exit";
              api
                .sendReport(trigger)
                .then((res) => {
                  showToast(res.message || "Sanitized report sent automatically.");
                })
                .catch((e) => {
                  showToast(`Auto-send report skipped: ${e}`);
                });
            }
          }
        })
      );

      unlisteners.push(
        await api.onSourceBuildProgress((ev) => {
          setBuildProgress(ev);
          if (ev.stage === "complete" || ev.stage === "error") {
            setTimeout(() => setBuildProgress(null), 3000);
          }
        })
      );

      unlisteners.push(
        await api.onLauncherUpdateProgress((ev) => {
          setLauncherUpdateProgress(ev);
          if (ev.stage === "error") {
            setTimeout(() => setLauncherUpdateProgress(null), 4000);
          }
        })
      );

      unlisteners.push(
        await api.onPreloadProgress((ev) => {
          setState((prev) => {
            if (!prev) return prev;
            if (!ev) return { ...prev, preload_progress: null };
            const started_at_ms =
              ev.started_at_ms && ev.started_at_ms > 0
                ? ev.started_at_ms
                : prev.preload_progress?.started_at_ms && prev.preload_progress.started_at_ms > 0
                ? prev.preload_progress.started_at_ms
                : Date.now() - Math.max(0, ev.elapsed_secs) * 1000;
            return { ...prev, preload_progress: { ...ev, started_at_ms } };
          });
        })
      );

      unlisteners.push(
        await api.onScreenshotCaptured((shot) => {
          showToast(`Saved screenshot: ${shot.name} (${shot.width}x${shot.height})`);
          api
            .listSessionScreenshots()
            .then(setScreenshots)
            .catch(() => {});
        })
      );

      unlisteners.push(
        await api.onLabRunsUpdated(() => {
          refreshLabRuns();
        })
      );

      unlisteners.push(
        await api.onPresentmonStatus((ev) => {
          refreshPresentMonStatus();
          if (ev.state === "recording" || ev.state === "started") {
            setPresentMonRecording({
              active: true,
              run_id: ev.run_id || null,
              started_at_unix:
                ev.started_at_unix ?? Math.floor(Date.now() / 1000),
              note: ev.note || null,
            });
            if (ev.note) showToast(ev.note);
          } else {
            setPresentMonRecording({
              active: false,
              run_id: null,
              started_at_unix: null,
              note: ev.note || null,
            });
            if (
              (ev.state === "skipped" || ev.state === "attached" || ev.state === "stopped") &&
              ev.note
            ) {
              showToast(ev.note, ev.state === "skipped" ? "error" : "info");
            }
          }
        })
      );

      unlisteners.push(
        await api.onLabRunReady((ev) => {
          setLabRunReady(ev);
          refreshLabRuns();
        })
      );

      unlisteners.push(
        await api.onOnlineCountUpdated((count) => {
          if (typeof count === "number") {
            setOnlineCount(count);
          }
        })
      );

      unlisteners.push(
        await api.onPerfLogPrompt((candidate) => {
          setLastPerfCandidate(candidate);
          setLiveSessionUploaded(false);
          const candKey = candidate.log_path?.trim()
            ? candidate.log_path.trim().split(/[\\/]/).pop()?.toLowerCase() ?? ""
            : candidate.lab_run_id?.toLowerCase() ?? "";
          if (candKey && uploadedLogKeysRef.current.has(candKey)) {
            return;
          }
          setPerfLogShareError(null);
          setPerfLogShareTarget({
            mode: "prompt",
            candidate,
            logPath: candidate.log_path,
            labRunId: candidate.lab_run_id,
          });
        })
      );

      unlisteners.push(
        await api.onPerfLogShared((res) => {
          if (res.log_key) {
            markLogKeyUploaded(res.log_key);
            if (res.log_key.toLowerCase().startsWith("live-session")) {
              setLiveSessionUploaded(true);
            }
          }
          if (res.message) {
            showToast(res.message);
          }
        })
      );

      unlisteners.push(
        await api.onPerfLogShareError((errMsg) => {
          if (errMsg) {
            showToast(`Could not auto-share performance log: ${errMsg}`, "error");
          }
        })
      );

      unlisteners.push(
        await api.onDoctorReportReady((report) => {
          setDoctorReport(report);
          setLastCrashDoctor(report);
          api
            .listLogs()
            .then((victory_logs) =>
              setState((prev) => (prev ? { ...prev, victory_logs } : prev))
            )
            .catch(() => {});
        })
      );

      unlisteners.push(
        await api.onF10SettingsSynced((payload) => {
          setState((prev) => {
            if (!prev) return prev;
            const profiles = prev.config.profiles.map((p) =>
              p.id === payload.active_profile_id &&
              p.id !== "default" &&
              p.id !== "safe-8gb-16gb" &&
              p.id !== "portwatch-lab" &&
              p.id !== "portwatch-lab-rt"
                ? { ...p, settings: payload.settings }
                : p
            );
            return {
              ...prev,
              config: {
                ...prev.config,
                launch_settings: payload.settings,
                profiles,
              },
            };
          });
          api
            .refreshPreflight()
            .then((preflight) =>
              setState((prev) => (prev ? { ...prev, preflight } : prev))
            )
            .catch(() => {});
          if (payload.changed_keys.length > 0) {
            const count = payload.changed_keys.length;
            showToast(`Synced ${count} setting${count === 1 ? "" : "s"} changed in-game`);
          }
        })
      );
    })();

    refreshReleases();
    refreshCommits();
    refreshLabRuns();
    refreshPresentMonStatus();
    refreshTelemetryPreview();
    refreshOnlineCount();
    api
      .listUploadedPerfLogs()
      .then((keys) => markLogKeyUploaded(...keys))
      .catch(() => {});
    api
      .listSessionScreenshots()
      .then(setScreenshots)
      .catch(() => {});

    const onKeyDown = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey || e.metaKey) return;
      if (e.key === "1") setActiveTab("play");
      else if (e.key === "2") setActiveTab("setup");
      else if (e.key === "3") setActiveTab("settings");
      else if (e.key === "4") setActiveTab("mods");
      else if (e.key === "5") setActiveTab("saves");
      else if (e.key === "6") setActiveTab("lab");
      else if (e.key === "7") setActiveTab("logs");
      else if (e.key === "8") setActiveTab("tester");
    };
    window.addEventListener("keydown", onKeyDown);

    // Re-check launcher updates when refocusing (online count is updated automatically by Rust:
    // piggybacked on the 240s POST /ping heartbeat for opted-in users, or 300s visible fallback).
    const onWindowFocus = () => {
      // Check for any mid-session or alt-tabbed in-game F10 setting edits.
      api.syncF10Settings().catch(() => {});
      if (Date.now() - lastUpdateCheckRef.current >= 2 * 60 * 1000) {
        silentCheckForUpdate(false, false);
      }
    };
    window.addEventListener("focus", onWindowFocus);
    const updatePollId = window.setInterval(() => {
      silentCheckForUpdate(false, false);
    }, 10 * 60 * 1000);

    return () => {
      active = false;
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("focus", onWindowFocus);
      window.clearInterval(updatePollId);
      unlisteners.forEach((u) => u());
    };
  }, [
    refreshReleases,
    refreshCommits,
    refreshLabRuns,
    refreshPresentMonStatus,
    refreshTelemetryPreview,
    refreshOnlineCount,
    showToast,
  ]);

  useEffect(() => {
    if (!state || consentInitializedRef.current) return;
    consentInitializedRef.current = true;
    setConsentPresence(false);
    setConsentTelemetry(false);
  }, [state]);

  const checkAndAutoClaimTesterKey = useCallback(
    async (opts?: { manual?: boolean }) => {
      if (claimInFlightRef.current) return;
      claimInFlightRef.current = true;
      try {
        const res = await api.claimTesterKey();
        if (res.claim.ok && res.claim.claimed && res.claim.key && res.config) {
          const testerName =
            res.config.tester_name?.trim() || res.claim.tester_name?.trim() || "Tester";
          setState((prev) => (prev ? { ...prev, config: res.config! } : prev));
          setClaimedApproval({ key: res.claim.key, testerName });
          setCopiedClaimKind(null);
          refreshReleases();
          showToast("Your tester access was approved and activated automatically!");
        } else if (opts?.manual) {
          const st = (res.claim.status || "").toLowerCase();
          if (st === "pending") {
            showToast("Application is still pending review — check back soon!");
          } else if (st === "already_verified") {
            showToast("Your tester key is already active.");
          } else {
            showToast("No approved tester key is ready to claim yet.");
          }
        }
      } catch {
        if (opts?.manual) {
          showToast("Could not reach the tester approval server right now.", "error");
        }
      } finally {
        claimInFlightRef.current = false;
      }
    },
    [refreshReleases, showToast]
  );

  // Zero-DM tester auto-claim: check once on launcher startup if no tester key is saved yet.
  useEffect(() => {
    if (!state || startupClaimCheckedRef.current) return;
    startupClaimCheckedRef.current = true;
    if (!state.config.tester_key?.trim()) {
      void checkAndAutoClaimTesterKey();
    }
  }, [state, checkAndAutoClaimTesterKey]);

  // Also check on-demand when opening the QA & Feedback tab while no tester key is saved yet.
  useEffect(() => {
    if (activeTab !== "tester" || !state) return;
    if (!state.config.tester_key?.trim()) {
      void checkAndAutoClaimTesterKey();
    }
  }, [activeTab, state?.config.tester_key, checkAndAutoClaimTesterKey]);

  useEffect(() => {
    if (!state) return;
    refreshTelemetryPreview();
  }, [
    state?.config.active_build_id,
    state?.config.active_profile_id,
    state?.config.launch_settings,
    state?.config.telemetry_install_id,
    state?.config.telemetry_endpoint_url,
    refreshTelemetryPreview,
  ]);

  useEffect(() => {
    if (!state) return;
    if (activeTab === "play" || activeTab === "saves" || activeTab === "settings") {
      api
        .listSaveBackups()
        .then(setSaveBackups)
        .catch(() => {});
    }
  }, [activeTab, Boolean(state)]);

  const refreshMods = useCallback(() => {
    api
      .listMods()
      .then(setModsState)
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (!state) return;
    if (activeTab === "play" || activeTab === "settings" || activeTab === "mods") {
      refreshMods();
    }
  }, [activeTab, Boolean(state), state?.config.active_build_id, refreshMods]);

  useEffect(() => {
    if (!state || activeTab !== "logs") return;
    refreshReportPreview();
    api
      .listSessionScreenshots()
      .then(setScreenshots)
      .catch(() => {});
    if (selectedLogPath === "") {
      const text = state.session_logs.map((l) => l.text).join("\n");
      api
        .analyzeCurrentLogs(text)
        .then(setLogAnalysis)
        .catch(() => {});
    }
  }, [activeTab, selectedLogPath, state?.session_logs.length, refreshReportPreview]);

  const handleFetchPublicQaFeed = useCallback(() => {
    return api.fetchPublicQaFeed();
  }, []);

  const handleFetchMyTesterReports = useCallback(() => {
    return api.fetchMyTesterReports();
  }, []);

  const handleListFeedbackLogChoices = useCallback(() => {
    return api.listFeedbackLogChoices();
  }, []);

  const handlePickLogFile = useCallback(() => {
    return api.pickLogFile();
  }, []);

  if (loadError) {
    return (
      <div style={{ padding: 28 }}>
        <h2>MiniXS Launcher failed to initialize</h2>
        <p className="mono">{loadError}</p>
      </div>
    );
  }

  useEffect(() => {
    if (state?.platform) document.documentElement.dataset.platform = state.platform;
  }, [state?.platform]);

  if (!state) {
    return (
      <div
        style={{
          height: "100vh",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          color: "var(--text-secondary)",
        }}
      >
        Initializing hardware probe...
      </div>
    );
  }

  const theme: "dark" | "light" = state.config.theme === "light" ? "light" : "dark";

  const handleToggleTheme = async () => {
    const next = theme === "dark" ? "light" : "dark";
    document.documentElement.setAttribute("data-theme", next);
    const config = await api.setTheme(next);
    setState((prev) => (prev ? { ...prev, config } : prev));
  };

  const handlePickTitleDir = async () => {
    const dir = await api.pickFolder(
      "Select your Xbox/GDK game folder (the folder containing MicrosoftGame.config)"
    );
    if (!dir) return;
    try {
      const res = await api.setTitleDir(dir);
      setState((prev) =>
        prev ? { ...prev, config: res.config, preflight: res.preflight } : prev
      );
      if (res.preflight.title_dir_valid) {
        setGameFolderError(null);
        const resolved = res.config.title_dir ?? dir;
        if (resolved.toLowerCase() !== dir.toLowerCase()) {
          showToast("Found game_scarlett_master.exe in subfolder — game folder verified.");
        } else {
          showToast("Game folder verified.");
        }
      } else {
        const titleItem = res.preflight.items.find((i) => i.id === "title_dir");
        const msg =
          titleItem?.detail ||
          "Could not find game_scarlett_master.exe in that folder (or up to 2 subfolders deep) — make sure it contains game_scarlett_master.exe and MicrosoftGame.config, or click Pick Game .exe...";
        setGameFolderError(msg);
        showToast(msg, "error");
      }
    } catch (e) {
      const errMsg = e instanceof Error ? e.message : String(e);
      setGameFolderError(errMsg);
      showToast(errMsg, "error");
    }
  };

  const handlePickTitleExe = async () => {
    const exe = await api.pickTitleExe();
    if (!exe) return;
    try {
      const res = await api.setTitleExe(exe);
      setState((prev) =>
        prev ? { ...prev, config: res.config, preflight: res.preflight } : prev
      );
      if (res.preflight.title_dir_valid) {
        setGameFolderError(null);
        showToast("Game executable verified.");
      } else {
        const titleItem = res.preflight.items.find((i) => i.id === "title_dir");
        const msg =
          titleItem?.detail ||
          "Selected executable could not be verified — please select a clean, unmodified game_scarlett_master.exe inside its intact game folder (with data\\).";
        setGameFolderError(msg);
        showToast(msg, "error");
      }
    } catch (e) {
      const errMsg = e instanceof Error ? e.message : String(e);
      setGameFolderError(errMsg);
      showToast(errMsg, "error");
    }
  };

  const handleAddLocalBuild = async () => {
    const file = await api.pickBuildExe();
    if (!file) return;
    try {
      const res = await api.addLocalBuild(file);
      setState((prev) =>
        prev ? { ...prev, config: res.config, preflight: res.preflight } : prev
      );
      showToast("Added local build.");
    } catch (e) {
      showToast(`Could not register build: ${e}`);
    }
  };

  const handleInstallRelease = async (release: MiniViReleaseInfo) => {
    setInstallingReleaseTag(release.tag_name);
    try {
      const res = await api.installRelease(release);
      setState((prev) =>
        prev ? { ...prev, config: res.config, preflight: res.preflight } : prev
      );
      showToast(`Installed & switched to MiniXS ${release.tag_name} (SHA-256 verified).`);
    } catch (e) {
      setBuildProgress(null);
      showToast(`Install failed: ${e}`);
    } finally {
      setInstallingReleaseTag(null);
    }
  };

  const handleSelectBuild = async (buildId: string) => {
    try {
      const res = await api.selectActiveBuild(buildId);
      setState((prev) =>
        prev ? { ...prev, config: res.config, preflight: res.preflight } : prev
      );
    } catch (e) {
      showToast(`Could not switch build: ${e}`);
    }
  };

  const handleRemoveBuild = async (buildId: string) => {
    const target = state?.config.builds.find((b) => b.id === buildId) ?? null;
    try {
      const res = await api.removeBuild(buildId);
      setState((prev) =>
        prev ? { ...prev, config: res.config, preflight: res.preflight } : prev
      );
      showToast(
        target?.source === "github"
          ? `Deleted ${target.version} from disk.`
          : "Removed build from list."
      );
    } catch (e) {
      showToast(`Could not remove build: ${e}`, "error");
    }
  };

  const handleSelectProfile = async (profileId: string) => {
    try {
      const config = await api.selectProfile(profileId);
      setState((prev) => (prev ? { ...prev, config } : prev));
    } catch (e) {
      showToast(`Could not switch profile: ${e}`);
    }
  };

  const handleCreateProfile = async (name: string, description: string) => {
    try {
      const config = await api.createProfile(name, description);
      setState((prev) => (prev ? { ...prev, config } : prev));
      showToast(`Saved profile "${name}".`);
    } catch (e) {
      showToast(`Could not save profile: ${e}`);
    }
  };

  const handleUpdateProfile = async (profileId: string, name?: string | null) => {
    try {
      const config = await api.updateProfile(profileId, name ?? null);
      setState((prev) => (prev ? { ...prev, config } : prev));
      const updated = config.profiles.find((p) => p.id === profileId);
      showToast(`Updated profile "${updated?.name ?? "Custom"}".`);
    } catch (e) {
      showToast(`Could not update profile: ${e}`);
    }
  };

  const handleDeleteProfile = async (profileId: string) => {
    try {
      const config = await api.deleteProfile(profileId);
      setState((prev) => (prev ? { ...prev, config } : prev));
      showToast("Deleted profile.");
    } catch (e) {
      showToast(`Could not delete profile: ${e}`);
    }
  };

  const handleBuildFromSource = async (profile: "release" | "diag") => {
    try {
      const res = await api.buildFromSource(profile);
      const toolchain = await api.getToolchainStatus();
      setState((prev) =>
        prev ? { ...prev, config: res.config, preflight: res.preflight, toolchain } : prev
      );
      showToast("Built MiniXS from source.");
    } catch (e) {
      setBuildProgress(null);
      showToast(`Build failed: ${e}`);
    }
  };

  const handleRefreshToolchain = async () => {
    try {
      const toolchain = await api.getToolchainStatus();
      setState((prev) => (prev ? { ...prev, toolchain } : prev));
      showToast(toolchain.ready_to_build ? "Toolchain ready." : "Missing build tools.");
    } catch (e) {
      showToast(`Toolchain check failed: ${e}`);
    }
  };

  const executeLaunchPlay = async () => {
    try {
      setLastPerfCandidate(null);
      setLiveSessionUploaded(false);
      setLastCrashDoctor(null);
      await api.launchPlay();
      setState((prev) => {
        if (!prev) return prev;
        const activeBuild = prev.config.builds.find(
          (b) => b.id === prev.config.active_build_id
        );
        const ver = activeBuild?.version?.trim();
        if (!ver) return prev;
        const prevCount =
          prev.config.cold_launch_tracked_version === ver
            ? prev.config.cold_launch_count ?? 0
            : 0;
        const nextCount = prevCount + 1;
        return {
          ...prev,
          config: {
            ...prev.config,
            cold_launch_tracked_version: ver,
            cold_launch_count: nextCount,
            last_warmed_minivi_version:
              nextCount >= 2 ? ver : prev.config.last_warmed_minivi_version ?? null,
          },
        };
      });
    } catch (e) {
      showToast(`Launch failed: ${e}`);
    }
  };

  const isBuildAtLeastV201 = (version?: string | null): boolean => {
    const clean = (version ?? "").trim().replace(/^v/i, "").split(/[-+]/)[0] ?? "";
    const parts = clean.split(".").map((p) => Number.parseInt(p, 10));
    if (parts.length < 2 || !parts.every((n) => Number.isFinite(n))) return false;
    const major = parts[0] ?? 0;
    const minor = parts[1] ?? 0;
    const patch = parts[2] ?? 0;
    if (major >= 2000) return false; // legacy CalVer
    return major > 2 || (major === 2 && (minor > 0 || patch >= 1));
  };

  const handleLaunchPlay = async () => {
    if (state) {
      const s = state.config.launch_settings;
      const curBuild = state.config.builds.find(
        (b) => b.id === state.config.active_build_id
      );
      const effectiveRt =
        s.ray_tracing_mode === "hw"
          ? "hw"
          : s.ray_tracing_mode === "sw"
          ? "sw"
          : s.ray_tracing_mode === "off"
          ? "off"
          : s.ray_tracing
          ? "sw"
          : "off";
      const isRtOff =
        effectiveRt === "off" || (Boolean(state.preflight.is_v2_build) && effectiveRt === "sw");

      if (
        s.console_profile === "series-x" &&
        isRtOff &&
        !isBuildAtLeastV201(curBuild?.version)
      ) {
        setSeriesXrtOffModalOpen(true);
        return;
      }

      // Guardrail 1: incompatible 720p + FSR / FSR4 combo (+0x28f03e8 crash)
      const isPortWatchLab =
        state.config.active_profile_id === "portwatch-lab" ||
        state.config.active_profile_id === "portwatch-lab-rt";
      if (!isPortWatchLab) {
        const is720p =
          (s.console_profile === "series-s" && s.series_s_res === "720") ||
          (s.console_profile !== "series-s" && s.resolution === "720");
        const hasFsrOverride = s.extra_vars.some(
          (ov) =>
            ov.enabled &&
            /^(?:LARP|VICTORY|MINIVI)_UPSCALER$/i.test(ov.key.trim()) &&
            /^(?:fsr|6)/i.test(ov.value.trim())
        );
        if (is720p && (s.upscaler === "fsr" || hasFsrOverride)) {
          setGuardrailModal("fsr720p");
          return;
        }

        // Guardrail 2: 6 GB VRAM GPU with RT On or >1080p enabled
        const is6GbCard =
          (hw ?? state.hardware).gpu.vram_mb > 0 && (hw ?? state.hardware).gpu.vram_mb <= 6656;
        const isAbove1080p =
          (s.console_profile !== "series-s" &&
            ["1440", "4k", "1080to1440", "native"].includes(s.resolution)) ||
          (s.console_profile === "series-s" && ["1440", "4k"].includes(s.series_s_res));
        if (is6GbCard && (!isRtOff || isAbove1080p)) {
          setGuardrailModal("vram6gb");
          return;
        }
      }
    }
    await executeLaunchPlay();
  };

  const handleAutoTuneForPc = async () => {
    if (!state || autoTuning) return;
    setAutoTuning(true);
    try {
      const config = await api.autoTuneForPc();
      setState((prev) => (prev ? { ...prev, config } : prev));
      const s = config.launch_settings;
      const resLabel =
        s.console_profile === "series-s"
          ? `Series S ${s.series_s_res}p`
          : `Series X ${s.resolution === "native" ? "Native" : s.resolution}`;
      const rtLabel = s.ray_tracing_mode === "hw" ? "HW RT On" : "RT Off";
      showToast(
        `Auto-Tuned for ${(hw ?? state.hardware).gpu.name}: ${resLabel}, ${rtLabel}, Auto Stream Budget.`
      );
    } catch (e) {
      showToast(`Auto-Tune failed: ${e}`, "error");
    } finally {
      setAutoTuning(false);
    }
  };

  const handleSeriesXModalSwitchSeriesS = async () => {
    if (!state || seriesXrtModalBusy) return;
    setSeriesXrtModalBusy(true);
    try {
      const nextSettings: LaunchSettings = {
        ...state.config.launch_settings,
        console_profile: "series-s",
        ray_tracing: false,
        ray_tracing_mode: "off",
      };
      const config = await api.saveLaunchSettings(nextSettings);
      setState((prev) => (prev ? { ...prev, config } : prev));
      setSeriesXrtOffModalOpen(false);
      showToast("Switched to Series S (RT Off) — launching MiniXS.");
      await executeLaunchPlay();
    } catch (e) {
      showToast(`Could not switch profile: ${e}`, "error");
    } finally {
      setSeriesXrtModalBusy(false);
    }
  };

  const handleSeriesXModalEnableHwRt = async () => {
    if (!state || seriesXrtModalBusy) return;
    setSeriesXrtModalBusy(true);
    try {
      const config =
        state.config.active_profile_id === "portwatch-lab"
          ? await api.selectProfile("portwatch-lab-rt")
          : await api.saveLaunchSettings({
              ...state.config.launch_settings,
              console_profile: "series-x",
              ray_tracing: true,
              ray_tracing_mode: "hw",
            });
      setState((prev) => (prev ? { ...prev, config } : prev));
      setSeriesXrtOffModalOpen(false);
      showToast("Enabled Hardware RT On (Series X) — launching MiniXS.");
      await executeLaunchPlay();
    } catch (e) {
      showToast(`Could not enable Hardware RT: ${e}`, "error");
    } finally {
      setSeriesXrtModalBusy(false);
    }
  };

  const handleSeriesXModalLaunchAnyway = async () => {
    setSeriesXrtOffModalOpen(false);
    await executeLaunchPlay();
  };

  const handleDismissColdLaunchNotice = async (version: string) => {
    setState((prev) =>
      prev
        ? {
            ...prev,
            config: {
              ...prev.config,
              last_warmed_minivi_version: version,
            },
          }
        : prev
    );
    try {
      const config = await api.dismissColdLaunchNotice(version);
      setState((prev) => (prev ? { ...prev, config } : prev));
    } catch {
      // Non-fatal
    }
  };

  const handleRunHelper = async (action: string) => {
    try {
      await api.runHelper(action);
      if (action === "nv-profile" || action === "nv-profile-1024" || action === "nv-profile-remove") {
        const preflight = await api.refreshPreflight();
        const activeExeName = activeBuild?.exe_path
          ? activeBuild.exe_path.split(/[\\/]/).pop() ?? "MiniXS.exe"
          : "MiniXS.exe";
        setState((prev) =>
          prev
            ? {
                ...prev,
                preflight,
                config: {
                  ...prev.config,
                  nv_shader_heap_applied_exe:
                    action === "nv-profile-remove" ? null : activeExeName,
                  nv_shader_heap_applied_mb:
                    action === "nv-profile-remove"
                      ? null
                      : action === "nv-profile-1024"
                      ? 1024
                      : 2048,
                },
              }
            : prev
        );
        showToast(
          action === "nv-profile"
            ? `Applied 2048 MB NVIDIA Shader Heap profile for ${activeExeName}.`
            : action === "nv-profile-1024"
            ? `Applied 1024 MB NVIDIA Shader Heap profile for ${activeExeName}.`
            : "Reverted NVIDIA Shader Heap profile."
        );
      } else {
        showToast(`Running ${action}...`);
      }
    } catch (e) {
      showToast(`Could not run ${action}: ${e}`);
    }
  };

  const handleStopProcess = async () => {
    try {
      await api.stopProcess();
    } catch (e) {
      showToast(`Could not stop process: ${e}`);
    }
  };

  const handleSkipWarmup = async () => {
    try {
      await api.skipFirstRunWarmup();
      showToast("Skipping shader warmup — launching game now.");
    } catch (e) {
      showToast(`Could not skip warmup: ${e}`);
    }
  };

  const handleUpdateSettings = async (next: LaunchSettings) => {
    setState((prev) =>
      prev ? { ...prev, config: { ...prev.config, launch_settings: next } } : prev
    );
    try {
      const config = await api.saveLaunchSettings(next);
      setState((prev) => (prev ? { ...prev, config } : prev));
    } catch (e) {
      showToast(`Could not save settings: ${e}`);
    }
  };

  const handleResetRecommended = async () => {
    try {
      const config = await api.resetToRecommended();
      setState((prev) => (prev ? { ...prev, config } : prev));
      showToast("Reset to auto-detected settings.");
    } catch (e) {
      showToast(`Reset failed: ${e}`);
    }
  };

  const handleSelectLogSource = async (path: string, openCharts = true) => {
    setSelectedLogPath(path);
    if (path === "") {
      setSelectedLogContent("");
      setPlayLogTimeseries(null);
      setTimeseriesError(null);
      setCompareLogPath("");
      setCompareSeries(null);
      setLogViewMode("raw");
      return;
    }
    if (openCharts) {
      setLogViewMode("analytics");
    }
    if (compareLogPath === path) {
      setCompareLogPath("");
      setCompareSeries(null);
    }
    setLoadingTimeseries(true);
    setTimeseriesError(null);
    try {
      const [readRes, tsRes] = await Promise.allSettled([
        api.readVictoryLog(path),
        api.analyzePlayLogTimeseries(path),
      ]);
      if (readRes.status === "fulfilled") {
        setSelectedLogContent(readRes.value.content);
        setLogAnalysis(readRes.value.analysis);
      } else {
        showToast(`Could not read log file: ${readRes.reason}`);
      }
      if (tsRes.status === "fulfilled") {
        setPlayLogTimeseries(tsRes.value);
      } else {
        setPlayLogTimeseries(null);
        setTimeseriesError(String(tsRes.reason));
      }
    } finally {
      setLoadingTimeseries(false);
    }
  };

  const handleSelectCompareLog = async (path: string) => {
    setCompareLogPath(path);
    if (!path) {
      setCompareSeries(null);
      return;
    }
    setLoadingCompare(true);
    try {
      const ts = await api.analyzePlayLogTimeseries(path);
      setCompareSeries(ts);
    } catch (e) {
      setCompareSeries(null);
      showToast(`Could not parse comparison log: ${e}`);
    } finally {
      setLoadingCompare(false);
    }
  };

  const handleOpenRunCharts = (logPath: string) => {
    setActiveTab("logs");
    void handleSelectLogSource(logPath, true);
  };

  const handleRefreshLogs = async () => {
    try {
      const victory_logs = await api.listLogs();
      setState((prev) => (prev ? { ...prev, victory_logs } : prev));
      if (selectedLogPath) {
        const [res, ts] = await Promise.all([
          api.readVictoryLog(selectedLogPath),
          api.analyzePlayLogTimeseries(selectedLogPath).catch(() => null),
        ]);
        setSelectedLogContent(res.content);
        setLogAnalysis(res.analysis);
        if (ts) setPlayLogTimeseries(ts);
      }
      await refreshReportPreview();
    } catch (e) {
      showToast(`Could not refresh logs: ${e}`);
    }
  };

  const handleExportZip = async () => {
    try {
      const res = await api.exportReportBundle();
      refreshReportPreview();
      showToast(`Exported report (${res.included_files.length} files) and revealed in Explorer.`);
    } catch (e) {
      showToast(`Export failed: ${e}`);
    }
  };

  const handleSendReport = async () => {
    if (sendingReport) return;
    setSendingReport(true);
    try {
      const res = await api.sendReport("manual");
      showToast(res.message || "Sanitized report sent.");
      if (res.report_url) {
        await api.openExternalUrl(res.report_url).catch(() => {});
      }
    } catch (e) {
      showToast(`Could not send report: ${e}`);
    } finally {
      setSendingReport(false);
    }
  };

  const handleCopySummary = async () => {
    const preview = await api.getReportPreview();
    setReportPreview(preview);
    await navigator.clipboard.writeText(preview.markdown_summary);
    showToast("Sanitized summary copied to clipboard.");
  };

  const handleSubmitGithubIssue = async () => {
    try {
      const preview = await api.getReportPreview();
      setReportPreview(preview);
      await api.openExternalUrl(preview.github_issue_url);
    } catch (e) {
      showToast(`Could not open GitHub: ${e}`);
    }
  };

  const handleCheckSelfUpdate = async () => {
    setCheckingUpdate(true);
    api.fetchAdvisories(true).then(setAdvisories).catch(() => {});
    try {
      const info = await api.checkSelfUpdate(true);
      if (info) setLatestLauncherRelease(info);
      if (info?.update_available) {
        setLauncherUpdate(info);
        showToast(`MiniXS Launcher v${info.latest_version} is available.`);
      } else {
        setLauncherUpdate(null);
        showToast(
          `MiniXS Launcher v${state?.launcher_version ?? ""} is up to date.`
        );
      }
    } catch (e) {
      showToast(`Update check failed: ${e}`);
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleInstallSelfUpdate = async () => {
    if (!launcherUpdate) return;
    if (!launcherUpdate.can_auto_update) {
      await api.openExternalUrl(launcherUpdate.release_url).catch(() => {});
      return;
    }
    const phase = state?.process_status.phase;
    if (phase === "running" || phase === "preloading" || phase === "helper_running") {
      showToast(
        "A game session is currently running. Close the game first so your logs and session stats are saved, then update the launcher.",
        "error"
      );
      return;
    }
    if (selfUpdateLockRef.current || launcherUpdateProgress) return;
    selfUpdateLockRef.current = true;
    setLauncherUpdateProgress({
      stage: "downloading",
      percent: 2,
      message: `Starting update to v${launcherUpdate.latest_version}...`,
    });
    try {
      await api.installSelfUpdate(launcherUpdate);
    } catch (e) {
      selfUpdateLockRef.current = false;
      setLauncherUpdateProgress(null);
      const errMsg = e instanceof Error ? e.message : String(e);
      showToast(`Launcher update blocked: ${errMsg}`, "error");
    }
  };

  const handleCaptureScreenshot = async () => {
    if (capturingScreenshot) return;
    setCapturingScreenshot(true);
    try {
      const shot = await api.captureScreenshot();
      showToast(`Saved screenshot: ${shot.name} (${shot.width}x${shot.height})`);
      const list = await api.listSessionScreenshots().catch(() => null);
      if (list) setScreenshots(list);
      refreshReportPreview();
    } catch (e) {
      showToast(`Screenshot failed: ${e}`);
    } finally {
      setCapturingScreenshot(false);
    }
  };

  const handleCopyScreenshot = async (shot: ScreenshotInfo) => {
    try {
      await api.copyScreenshotToClipboard(shot.path);
      showToast(`Copied ${shot.width}x${shot.height} image to clipboard.`);
    } catch (e) {
      showToast(`Copy image failed: ${e}`);
    }
  };

  const activeBuild = state.config.builds.find(
    (b) => b.id === state.config.active_build_id
  );
  const isVerifiedTester = Boolean(state.config.tester_key?.trim());
  const testerName = isVerifiedTester
    ? state.config.tester_name?.trim() || "Tester"
    : null;
  const isSourceBuild = activeBuild?.source === "source";
  const visibleReleases = filterVisibleMiniViReleases(releases, isVerifiedTester);
  const miniViUpdateRelease = findNewerStableMiniViRelease(
    visibleReleases,
    activeBuild ?? null,
    advisories
  );

  const presenceAlreadyEnabled = state.config.presence_opt_in === true;
  const telemetryAlreadyEnabled = state.config.telemetry_opt_in === true;
  const showPresencePrompt = !presenceAlreadyEnabled;
  const showTelemetryPrompt = !telemetryAlreadyEnabled;

  const showConsentModal =
    splashState === "gone" &&
    state.config.input_mode_chosen &&
    (showPresencePrompt || showTelemetryPrompt) &&
    state.config.telemetry_consent_version !== state.launcher_version;

  const effectiveConsentPresence = presenceAlreadyEnabled || (showPresencePrompt && consentPresence);
  const effectiveConsentTelemetry = telemetryAlreadyEnabled || (showTelemetryPrompt && consentTelemetry);
  const hasNewConsentChecked =
    (showPresencePrompt && consentPresence) || (showTelemetryPrompt && consentTelemetry);

  const handleSaveConsent = async (presence: boolean, telemetry: boolean) => {
    setSavingConsent(true);
    try {
      const config = await api.saveTelemetryConsent(presence, telemetry);
      setState((prev) => (prev ? { ...prev, config } : prev));
      setConsentPresence(false);
      setConsentTelemetry(false);
      refreshTelemetryPreview();
      if (presence || telemetry) {
        window.setTimeout(() => {
          refreshOnlineCount();
        }, 1200);
      }
      if (presence && telemetry) {
        showToast("Saved: presence & anonymous telemetry enabled and remembered.");
      } else if (telemetry) {
        showToast("Saved: anonymous telemetry enabled and remembered.");
      } else if (presence) {
        showToast("Saved: active-user presence enabled and remembered (no hardware/settings sent).");
      } else {
        showToast("Closed: presence and telemetry remain disabled for this version.");
      }
    } catch (e) {
      showToast(`Could not save privacy choice: ${e}`);
    } finally {
      setSavingConsent(false);
    }
  };

  const consentPreviewJson = (() => {
    if (!telemetryPreview) return "// Loading payload preview...";
    if (effectiveConsentTelemetry) {
      return telemetryPreview.telemetry_payload_json;
    }
    if (effectiveConsentPresence) {
      return telemetryPreview.presence_payload_json;
    }
    return showTelemetryPrompt
      ? telemetryPreview.telemetry_payload_json
      : telemetryPreview.presence_payload_json;
  })();

  const consentBannerTitle =
    showPresencePrompt && showTelemetryPrompt
      ? `Active-User Count & Anonymous Telemetry (v${state.launcher_version})`
      : showTelemetryPrompt
      ? `Enable Anonymous Build & Hardware Telemetry? (v${state.launcher_version})`
      : `Enable Active-User Presence? (v${state.launcher_version})`;

  const consentBannerSub =
    showPresencePrompt && showTelemetryPrompt
      ? "Check the option(s) you want to enable and click Confirm, or click Close to continue without enabling them. Selected options are remembered across future updates. Zero IP storage, zero usernames, zero file paths."
      : showTelemetryPrompt
      ? "Active-User Presence is already enabled and remembered. Check the box below and click Confirm to also share anonymous build & hardware telemetry, or click Close to keep it off."
      : "Anonymous Build & Hardware Telemetry is already enabled and remembered. Check the box below and click Confirm to also enable Active-User Presence, or click Close to keep it off.";

  const consentPrimaryLabel = (() => {
    if (showPresencePrompt && showTelemetryPrompt) {
      if (consentPresence && consentTelemetry) return "Confirm Selected";
      if (consentTelemetry) return "Confirm Telemetry";
      if (consentPresence) return "Confirm Presence Only";
      return "Confirm";
    }
    if (showTelemetryPrompt) return "Confirm & Enable Telemetry";
    return "Confirm & Enable Presence";
  })();

  const latestMiniViRelease =
    miniViUpdateRelease ??
    visibleReleases.find((r) => activeBuild && r.tag_name === activeBuild.version) ??
    pickRecommendedStableRelease(visibleReleases, advisories) ??
    visibleReleases[0] ??
    null;
  const currentLauncherVerForSeen = latestLauncherRelease?.update_available
    ? latestLauncherRelease.latest_version
    : state.launcher_version;
  const currentMiniViTagForSeen = latestMiniViRelease?.tag_name ?? null;
  const hasUnreadLauncher =
    state.config.last_seen_launcher_version !== currentLauncherVerForSeen;
  const hasUnreadMiniVi = Boolean(
    currentMiniViTagForSeen &&
      state.config.last_seen_minivi_tag !== currentMiniViTagForSeen
  );
  const hasUnreadWhatsNew = hasUnreadLauncher || hasUnreadMiniVi;

  const handleOpenWhatsNew = (tab?: WhatsNewTab) => {
    const initial: WhatsNewTab =
      tab ?? (hasUnreadMiniVi && !hasUnreadLauncher ? "minivi" : "launcher");
    setWhatsNewTab(initial);
    if (hasUnreadLauncher || hasUnreadMiniVi) {
      api
        .markWhatsNewSeen(currentLauncherVerForSeen, currentMiniViTagForSeen)
        .then((config) => {
          setState((prev) => (prev ? { ...prev, config } : prev));
        })
        .catch(() => {});
    }
  };

  return (
    <div className="desktop-shell">
      <div className="desktop-body">
        <Sidebar
          activeTab={activeTab}
          onSelectTab={setActiveTab}
          theme={theme}
          onToggleTheme={handleToggleTheme}
          preflight={state.preflight}
          processStatus={state.process_status}
          enabledModsCount={(modsState?.mods ?? []).filter((m) => m.enabled).length}
          saveBackupsCount={saveBackups.length}
          labRunsCount={labRuns.length}
          miniViUpdateTag={miniViUpdateRelease?.tag_name ?? null}
          onlineCount={onlineCount}
          refreshingOnline={refreshingOnline}
          onRefreshOnlineCount={() => refreshOnlineCount(true)}
          launcherVersion={state.launcher_version}
          launcherUpdate={launcherUpdate}
          launcherUpdateProgress={launcherUpdateProgress}
          checkingUpdate={checkingUpdate}
          onCheckSelfUpdate={handleCheckSelfUpdate}
          onInstallSelfUpdate={handleInstallSelfUpdate}
          onOpenExternalUrl={(url) => api.openExternalUrl(url).catch(() => {})}
          onOpenFaq={() => setFaqOpen(true)}
        />

        <main className="viewport">
          {claimedApproval && (
            <div className="tester-claim-banner-wrap">
              <div className="tester-claim-banner" role="status" aria-live="polite">
                <div className="tester-claim-banner-main">
                  <CheckCircle2 size={18} className="tester-claim-icon" />
                  <div className="tester-claim-copy">
                    <div className="tester-claim-title">
                      <strong>
                        You&apos;re approved! Welcome to MiniXS v2.0 Early Access,{" "}
                        <span className="mono">{claimedApproval.testerName}</span>
                      </strong>
                      <span className="lab-badge ok">Key Activated</span>
                    </div>
                    <p className="tester-claim-sub">
                      Your tester invite key was automatically saved and v2.0 pre-releases are now
                      unlocked. DM <strong className="mono">MiniXS_Bot</strong> with{" "}
                      <span className="mono">!verify &lt;key&gt;</span> to get your Fluxer
                      tester role.
                    </p>
                  </div>
                </div>
                <div className="tester-claim-actions">
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={() => {
                      navigator.clipboard
                        .writeText(`!verify ${claimedApproval.key}`)
                        .then(() => {
                          setCopiedClaimKind("verify");
                          showToast("Copied !verify command — paste it in a DM to MiniXS_Bot.");
                        })
                        .catch(() => {
                          showToast("Could not copy to clipboard.", "error");
                        });
                    }}
                  >
                    {copiedClaimKind === "verify" ? <Check size={13} /> : <Copy size={13} />}
                    <span>
                      {copiedClaimKind === "verify" ? "Copied !verify" : "Copy !verify Command"}
                    </span>
                  </button>
                  <button
                    type="button"
                    className="btn"
                    onClick={() => {
                      navigator.clipboard
                        .writeText(claimedApproval.key)
                        .then(() => {
                          setCopiedClaimKind("key");
                          showToast("Tester invite key copied to clipboard.");
                        })
                        .catch(() => {
                          showToast("Could not copy key to clipboard.", "error");
                        });
                    }}
                  >
                    {copiedClaimKind === "key" ? <Check size={13} /> : <Copy size={13} />}
                    <span>{copiedClaimKind === "key" ? "Copied Key" : "Copy Key"}</span>
                  </button>
                  <button
                    type="button"
                    className="icon-btn"
                    title="Dismiss approval banner"
                    aria-label="Dismiss approval banner"
                    onClick={() => setClaimedApproval(null)}
                  >
                    <X size={14} />
                  </button>
                </div>
              </div>
            </div>
          )}

          {activeTab === "play" && (
            <PlayView
              isWindows={state.platform === "windows"}
              hardware={hw ?? state.hardware}
              config={state.config}
              preflight={state.preflight}
              toolchain={state.toolchain}
              processStatus={state.process_status}
              preloadProgress={state.preload_progress}
              releases={releases}
              releasesLoading={releasesLoading}
              releasesError={releasesError}
              commits={commits}
              commitsLoading={commitsLoading}
              commitsError={commitsError}
              buildProgress={buildProgress}
              advisories={advisories}
              launcherVersion={state.launcher_version}
              launcherUpdate={launcherUpdate}
              launcherUpdateProgress={launcherUpdateProgress}
              installingReleaseTag={installingReleaseTag}
              onInstallSelfUpdate={handleInstallSelfUpdate}
              onLaunchPlay={handleLaunchPlay}
              onSkipWarmup={handleSkipWarmup}
              onStopProcess={handleStopProcess}
              onCaptureScreenshot={handleCaptureScreenshot}
              capturingScreenshot={capturingScreenshot}
              onSelectBuild={handleSelectBuild}
              onSelectProfile={handleSelectProfile}
              onAddLocalBuild={handleAddLocalBuild}
              onRemoveBuild={handleRemoveBuild}
              onFetchReleases={() => {
                refreshReleases(true);
                api.fetchAdvisories(true).then(setAdvisories).catch(() => {});
              }}
              onInstallRelease={handleInstallRelease}
              onFetchCommits={() => refreshCommits(true)}
              onBuildFromSource={handleBuildFromSource}
              onRefreshToolchain={handleRefreshToolchain}
              onOpenExternalUrl={(url) => api.openExternalUrl(url).catch(() => {})}
              onNavigate={setActiveTab}
              presentMonStatus={state.platform === "windows" ? presentMonStatus : null}
              presentMonRecording={presentMonRecording}
              togglingPresentMon={togglingPresentMon}
              onStartPresentMon={async () => {
                if (togglingPresentMon) return;
                setTogglingPresentMon(true);
                try {
                  const rec = await api.startPresentmonCapture();
                  setPresentMonRecording(rec);
                } catch (e) {
                  showToast(e instanceof Error ? e.message : String(e), "error");
                } finally {
                  setTogglingPresentMon(false);
                }
              }}
              onStopPresentMon={async () => {
                if (togglingPresentMon) return;
                setTogglingPresentMon(true);
                try {
                  const rec = await api.stopPresentmonCapture();
                  setPresentMonRecording(rec);
                } catch (e) {
                  showToast(e instanceof Error ? e.message : String(e), "error");
                } finally {
                  setTogglingPresentMon(false);
                }
              }}
              onGrantPresentMonEtw={async () => {
                try {
                  const msg = await api.grantPresentmonEtwPermission();
                  await refreshPresentMonStatus();
                  showToast(msg);
                } catch (e) {
                  showToast(`ETW permission setup skipped: ${e}`);
                }
              }}
              onApplyNvShaderHeap={() => handleRunHelper("nv-profile")}
              onApplySafeNvProfile={() => handleRunHelper("nv-profile-1024")}
              labRunReady={labRunReady}
              onOpenLabRunReady={(runId) => {
                setFocusedLabRunId(runId);
                setLabRunReady(null);
                refreshLabRuns();
                setActiveTab("lab");
              }}
              onDismissLabRunReady={() => setLabRunReady(null)}
              hasUnreadWhatsNew={hasUnreadWhatsNew}
              onOpenWhatsNew={handleOpenWhatsNew}
              onDismissColdLaunchNotice={handleDismissColdLaunchNotice}
              isVerifiedTester={isVerifiedTester}
              onApplyForTester={() => {
                setAutoOpenTesterApp(true);
                setActiveTab("tester");
              }}
              onSetHidePrereleaseWarning={async (hide) => {
                const config = await api.setHidePrereleaseWarning(hide);
                setState((prev) => (prev ? { ...prev, config } : prev));
                showToast(
                  hide
                    ? "Prerelease warning banner hidden for test builds."
                    : "Prerelease warning banner re-enabled."
                );
              }}
              onAutoTuneForPc={handleAutoTuneForPc}
              autoTuning={autoTuning}
              onCheckSelfUpdate={handleCheckSelfUpdate}
              checkingSelfUpdate={checkingUpdate}
              modsState={modsState}
              modsBusy={modsBusy}
              onDisableWinmmProxy={async () => {
                setModsBusy(true);
                try {
                  const next = await api.toggleWinmmProxy(false);
                  setModsState(next);
                  showToast("Safely disabled winmm.dll (renamed to winmm.dll.disabled).");
                } catch (e) {
                  showToast(`Could not disable winmm.dll: ${e}`, "error");
                } finally {
                  setModsBusy(false);
                }
              }}
              onDismissBanner={async (bannerId) => {
                setState((prev) => {
                  if (!prev) return prev;
                  const existing = prev.config.dismissed_banner_ids ?? [];
                  if (existing.includes(bannerId)) return prev;
                  return {
                    ...prev,
                    config: {
                      ...prev.config,
                      dismissed_banner_ids: [...existing, bannerId],
                    },
                  };
                });
                try {
                  const config = await api.dismissBanner(bannerId);
                  setState((prev) => (prev ? { ...prev, config } : prev));
                } catch {
                  // Optimistic state already applied; ignore transient disk error.
                }
              }}
              sessionLogs={state.session_logs}
              lastCrashDoctor={lastCrashDoctor}
              onOpenDoctorReport={(report) => setDoctorReport(report)}
              onDismissLastCrashDoctor={() => setLastCrashDoctor(null)}
              onCopyDoctorReport={async (report) => {
                const lines = [
                  `**MiniXS Doctor: ${report.primary_code} — ${report.title}**`,
                  `- **Summary:** ${report.summary}`,
                  `- **Build:** ${report.build_version ?? "Unknown"}`,
                  `- **GPU:** ${state.hardware.gpu.name} (${state.hardware.gpu.vram_gb_label})`,
                  `- **RAM:** ${state.hardware.system_ram_gb_label}`,
                ];
                if (report.evidence_lines.length > 0) {
                  lines.push("```", ...report.evidence_lines.slice(0, 5), "```");
                }
                await navigator.clipboard.writeText(lines.join("\n"));
                showToast("Copied!");
              }}
              onExportReportZip={handleExportZip}
            />
          )}

          {activeTab === "setup" && (
            <SetupView
              isWindows={state.platform === "windows"}
              victoryHomePath={state.victory_home_path}
              hardware={hw ?? state.hardware}
              config={state.config}
              preflight={state.preflight}
              processStatus={state.process_status}
              preloadProgress={state.preload_progress}
              sessionLogs={state.session_logs}
              sdkRestartNotice={sdkRestartNotice}
              onDismissSdkRestartNotice={() => setSdkRestartNotice(null)}
              onPickTitleDir={handlePickTitleDir}
              onPickTitleExe={handlePickTitleExe}
              gameFolderError={gameFolderError}
              onDismissGameFolderError={() => setGameFolderError(null)}
              onRefreshPreflight={async () => {
                const preflight = await api.refreshPreflight();
                setState((prev) => (prev ? { ...prev, preflight } : prev));
                showToast("Preflight updated.");
              }}
              onRunHelper={handleRunHelper}
              onSkipWarmup={handleSkipWarmup}
              onStopProcess={handleStopProcess}
            />
          )}

          {activeTab === "settings" && (
            <SettingsView
              isWindows={state.platform === "windows"}
              linuxRunnerSection={
                state.platform === "windows" ? null : (
                  <LinuxRunnerSection
                    runner={state.config.linux_runner}
                    onPickPrefix={() => api.pickFolder("Select Wine prefix")}
                    onSave={async (runner) => {
                      try {
                        const res = await api.setLinuxRunner(runner);
                        setState((prev) =>
                          prev ? { ...prev, config: res.config, preflight: res.preflight } : prev
                        );
                        showToast("Linux runner saved. Restart the launcher to reload saves and logs.");
                      } catch (e) {
                        showToast(`Could not save Linux runner: ${e}`, "error");
                      }
                    }}
                  />
                )
              }
              hardware={hw ?? state.hardware}
              recommendation={state.recommendation}
              activeBuildVersion={activeBuild?.version ?? null}
              activeBuildExeName={
                activeBuild?.exe_path
                  ? activeBuild.exe_path.split(/[\\/]/).pop() ?? "MiniXS.exe"
                  : null
              }
              nvShaderHeapAppliedExe={state.config.nv_shader_heap_applied_exe ?? null}
              nvShaderHeapAppliedMb={state.config.nv_shader_heap_applied_mb ?? null}
              activeBuildIsV2={Boolean(state.preflight.is_v2_build)}
              settings={state.config.launch_settings}
              profiles={state.config.profiles}
              activeProfileId={state.config.active_profile_id}
              saveBackupsCount={saveBackups.length}
              onOpenSavesTab={() => setActiveTab("saves")}
              enabledModsCount={(modsState?.mods ?? []).filter((m) => m.enabled).length}
              totalModsCount={(modsState?.mods ?? []).length}
              onOpenModsTab={() => setActiveTab("mods")}
              defaultCacheDir={state.default_cache_dir}
              legacyCacheDir={state.legacy_cache_dir ?? null}
              defaultDataDir={state.default_data_dir}
              xessFgInstalled={Boolean(state.preflight.xess_fg_installed)}
              xessFgExpectedDir={state.preflight.xess_fg_expected_dir ?? null}
              pcHostUpscalerInstalled={Boolean(state.preflight.pc_host_upscaler_installed)}
              dlssSdkInstalled={Boolean(state.preflight.dlss_sdk_installed)}
              mfgUnlockerInstalled={Boolean(state.preflight.mfg_unlocker_installed)}
              onOpenCacheFolder={(legacy = false) => {
                api
                  .openCacheFolder(legacy)
                  .catch((e) => showToast(`Could not open cache folder: ${e}`));
              }}
              onClearCacheFolder={async (legacy = false) => {
                try {
                  const res = await api.clearCacheFolder(legacy);
                  setState((prev) =>
                    prev
                      ? {
                          ...prev,
                          preflight: res.preflight,
                          legacy_cache_dir: res.legacy_cache_dir ?? null,
                        }
                      : prev
                  );
                  showToast(
                    res.removed_entries > 0
                      ? `Cleared ${res.removed_entries} cache ${res.removed_entries === 1 ? "entry" : "entries"} in ${res.cleared_path}.`
                      : `No shader/pipeline cache files found in ${res.cleared_path}.`
                  );
                } catch (e) {
                  showToast(`Could not clear cache: ${e}`);
                }
              }}
              autoUpdateLauncher={state.config.auto_update_launcher}
              onToggleAutoUpdateLauncher={async (enabled) => {
                const config = await api.setAutoUpdateLauncher(enabled);
                setState((prev) => (prev ? { ...prev, config } : prev));
                showToast(
                  enabled
                    ? "Launcher will auto-update on startup when new versions release."
                    : "Launcher will notify you when updates are available."
                );
              }}
              hidePrereleaseWarning={Boolean(state.config.hide_prerelease_warning)}
              onToggleHidePrereleaseWarning={async (hide) => {
                const config = await api.setHidePrereleaseWarning(hide);
                setState((prev) => (prev ? { ...prev, config } : prev));
                showToast(
                  hide
                    ? "Prerelease warning banner hidden for test builds."
                    : "Prerelease warning banner re-enabled."
                );
              }}
              autoSendReports={state.config.auto_send_reports}
              reportEndpointUrl={state.config.report_endpoint_url}
              onUpdateReportPreferences={async (autoSend, endpointUrl) => {
                const config = await api.setReportPreferences(autoSend, endpointUrl);
                setState((prev) => (prev ? { ...prev, config } : prev));
                refreshReportPreview();
                showToast("Report submission settings saved.");
              }}
              releaseFeedUrl={state.config.release_feed_url}
              onUpdateReleaseFeedUrl={async (url) => {
                const config = await api.setReleaseFeedUrl(url);
                setState((prev) => (prev ? { ...prev, config } : prev));
                showToast(url ? "Fallback release feed saved." : "Fallback release feed cleared.");
                refreshReleases();
              }}
              presenceOptIn={Boolean(state.config.presence_opt_in)}
              telemetryOptIn={Boolean(state.config.telemetry_opt_in)}
              sharePipelineHashes={
                state.config.share_pipeline_hashes ?? Boolean(state.config.telemetry_opt_in)
              }
              pipelineSyncStatus={state.pipeline_sync_status ?? null}
              syncingPipelines={syncingPipelines}
              onToggleSharePipelineHashes={async (enabled) => {
                try {
                  const config = await api.setSharePipelineHashes(enabled);
                  setState((prev) => (prev ? { ...prev, config } : prev));
                  showToast(
                    enabled
                      ? "Anonymous pipeline hash sharing enabled."
                      : "Anonymous pipeline hash sharing disabled (catalogue downloads still work)."
                  );
                } catch (e) {
                  showToast(`Could not update pipeline hash setting: ${e}`, "error");
                }
              }}
              onSyncPipelineCatalogNow={async () => {
                setSyncingPipelines(true);
                try {
                  const res = await api.syncPipelineCatalogNow();
                  setState((prev) =>
                    prev ? { ...prev, pipeline_sync_status: res.status } : prev
                  );
                  showToast(
                    res.message,
                    res.outcome === "error" ? "error" : "info"
                  );
                } catch (e) {
                  showToast(`Pipeline sync failed: ${e}`, "error");
                } finally {
                  setSyncingPipelines(false);
                }
              }}
              telemetryInstallId={state.config.telemetry_install_id}
              telemetryEndpointUrl={state.config.telemetry_endpoint_url}
              telemetryPreview={telemetryPreview}
              onUpdateTelemetryPreferences={async (presence, telemetry, endpointUrl) => {
                try {
                  const config = await api.setTelemetryPreferences(
                    presence,
                    telemetry,
                    endpointUrl
                  );
                  setState((prev) => (prev ? { ...prev, config } : prev));
                  setConsentPresence(Boolean(config.presence_opt_in));
                  setConsentTelemetry(Boolean(config.telemetry_opt_in));
                  refreshTelemetryPreview();
                  window.setTimeout(() => {
                    refreshOnlineCount();
                  }, 1200);
                  showToast("Presence & telemetry settings saved.");
                } catch (e) {
                  showToast(`Could not save telemetry preferences: ${e}`);
                }
              }}
              onResetTelemetryId={async () => {
                try {
                  const config = await api.resetTelemetryInstallId();
                  setState((prev) => (prev ? { ...prev, config } : prev));
                  refreshTelemetryPreview();
                  showToast("Generated a new random anonymous install ID.");
                } catch (e) {
                  showToast(`Could not reset install ID: ${e}`);
                }
              }}
              perfLogShareMode={state.config.perf_log_share_mode ?? "ask"}
              onUpdatePerfLogShareMode={async (mode) => {
                try {
                  const config = await api.setPerfLogShareMode(mode);
                  setState((prev) => (prev ? { ...prev, config } : prev));
                  showToast(
                    mode === "always"
                      ? "Performance logs will share automatically after 5m+ runs or crashes."
                      : mode === "never"
                      ? "Post-run performance log prompts disabled (manual sharing stays available)."
                      : "Launcher will ask before sharing performance logs after 5m+ runs or crashes."
                  );
                } catch (e) {
                  showToast(`Could not save preference: ${e}`);
                }
              }}
              onUpdateSettings={async (next) => {
                await handleUpdateSettings(next);
                const save_folders = await api.listSaveFolders().catch(() => null);
                if (save_folders) {
                  setState((prev) => (prev ? { ...prev, save_folders } : prev));
                }
              }}
              onPickCacheDir={async () => {
                const picked = await api.pickFolder(
                  "Select Cache Folder (VICTORY_CACHE_DIR)"
                );
                if (!picked) return;
                await handleUpdateSettings({
                  ...state.config.launch_settings,
                  cache_dir: picked,
                });
                showToast("Cache folder updated.");
              }}
              onSelectProfile={handleSelectProfile}
              onCreateProfile={handleCreateProfile}
              onUpdateProfile={handleUpdateProfile}
              onDeleteProfile={handleDeleteProfile}
              onResetRecommended={handleResetRecommended}
              onCopyCommand={(cmd) => {
                navigator.clipboard.writeText(cmd).catch(() => {});
                showToast("CLI command copied.");
              }}
              presentMonStatus={state.platform === "windows" ? presentMonStatus : null}
              installingPresentMon={installingPresentMon}
              onInstallPresentMon={async () => {
                setInstallingPresentMon(true);
                try {
                  const status = await api.installPresentmonBinary();
                  setPresentMonStatus(status);
                  showToast("Installed official MIT PresentMon console binary.");
                } catch (e) {
                  showToast(`PresentMon install failed: ${e}`);
                } finally {
                  setInstallingPresentMon(false);
                }
              }}
              onGrantPresentMonEtw={async () => {
                try {
                  const msg = await api.grantPresentmonEtwPermission();
                  await refreshPresentMonStatus();
                  showToast(msg);
                } catch (e) {
                  showToast(`ETW permission setup skipped: ${e}`);
                }
              }}
              fullPreloadDisabled={
                !state.preflight.title_dir_valid ||
                !state.preflight.build_valid ||
                state.process_status.phase === "running" ||
                state.process_status.phase === "preloading" ||
                state.process_status.phase === "helper_running"
              }
              onRunFullOfflinePreload={async () => {
                await handleRunHelper("full-preload");
                setActiveTab("setup");
              }}
              onRunPrewarmExit={async () => {
                await handleRunHelper("prewarm-exit");
                setActiveTab("setup");
              }}
              onApplySafeNvProfile={() => handleRunHelper("nv-profile-1024")}
              onInstallFsrSdk={async () => {
                await handleRunHelper("get-fsr");
                setActiveTab("setup");
              }}
              onInstallMfg={async () => {
                await handleRunHelper("get-mfg");
                setActiveTab("setup");
              }}
              onInstallDlssSdk={async () => {
                await handleRunHelper("get-dlss");
                setActiveTab("setup");
              }}
              onOpenSetupTab={() => setActiveTab("setup")}
              installingFsrSdk={
                !state.preflight.build_valid ||
                state.process_status.phase === "running" ||
                state.process_status.phase === "preloading" ||
                state.process_status.phase === "helper_running"
              }
              dismissedBannersCount={state.config.dismissed_banner_ids?.length ?? 0}
              onResetDismissedBanners={async () => {
                try {
                  const config = await api.resetDismissedBanners();
                  setState((prev) => (prev ? { ...prev, config } : prev));
                  showToast("Restored dismissed Play tab banners.");
                } catch (e) {
                  showToast(`Could not restore banners: ${e}`, "error");
                }
              }}
            />
          )}

          {activeTab === "mods" && (
            <ModsView
              modsState={modsState}
              modsBusy={modsBusy}
              activeProfileId={state.config.active_profile_id}
              activeBuildExeName={
                activeBuild?.exe_path
                  ? activeBuild.exe_path.split(/[\\/]/).pop() ?? "MiniXS.exe"
                  : null
              }
              onRefreshMods={() => {
                refreshMods();
                showToast("Mods folder rescanned.");
              }}
              onOpenModsFolder={async () => {
                try {
                  await api.openModsFolder();
                  refreshMods();
                } catch (e) {
                  showToast(`Could not open mods folder: ${e}`, "error");
                }
              }}
              onAddModFile={async () => {
                const picked = await api.pickModFile();
                if (!picked) return { status: "cancelled" as const };
                setModsBusy(true);
                try {
                  const res = await api.addModFile(picked, false);
                  setModsState(res.state);
                  if (res.status === "exists") {
                    return {
                      status: "exists" as const,
                      sourcePath: picked,
                      fileName: res.file_name,
                    };
                  }
                  showToast(`Added ${res.file_name} to mods folder.`);
                  return { status: "copied" as const, fileName: res.file_name };
                } catch (e) {
                  showToast(`Could not add mod: ${e}`, "error");
                  return { status: "error" as const };
                } finally {
                  setModsBusy(false);
                }
              }}
              onConfirmOverwriteMod={async (sourcePath) => {
                setModsBusy(true);
                try {
                  const res = await api.addModFile(sourcePath, true);
                  setModsState(res.state);
                  showToast(`Updated ${res.file_name} in mods folder.`);
                } catch (e) {
                  showToast(`Could not overwrite mod: ${e}`, "error");
                } finally {
                  setModsBusy(false);
                }
              }}
              onToggleMod={async (modPath, enabled) => {
                setModsBusy(true);
                try {
                  const next = await api.toggleMod(modPath, enabled);
                  setModsState(next);
                  showToast(enabled ? "Mod enabled." : "Mod disabled (renamed to .disabled).");
                } catch (e) {
                  showToast(`Could not toggle mod: ${e}`, "error");
                } finally {
                  setModsBusy(false);
                }
              }}
              onSetAllModsEnabled={async (enabled) => {
                setModsBusy(true);
                try {
                  const next = await api.setAllModsEnabled(enabled);
                  setModsState(next);
                  showToast(enabled ? "Enabled all mods." : "Disabled all mods.");
                } catch (e) {
                  showToast(`Bulk toggle error: ${e}`, "error");
                  refreshMods();
                } finally {
                  setModsBusy(false);
                }
              }}
              onRemoveMod={async (modPath) => {
                setModsBusy(true);
                try {
                  const next = await api.removeModFile(modPath);
                  setModsState(next);
                  showToast("Removed mod file.");
                } catch (e) {
                  showToast(`Could not remove mod: ${e}`, "error");
                } finally {
                  setModsBusy(false);
                }
              }}
              onToggleWinmmProxy={async (enabled) => {
                setModsBusy(true);
                try {
                  const next = await api.toggleWinmmProxy(enabled);
                  setModsState(next);
                  showToast(
                    enabled
                      ? "Restored winmm.dll beside MiniXS.exe."
                      : "Safely disabled winmm.dll (renamed to winmm.dll.disabled)."
                  );
                } catch (e) {
                  showToast(`Could not toggle winmm.dll: ${e}`, "error");
                } finally {
                  setModsBusy(false);
                }
              }}
              onOpenExternalUrl={(url) => api.openExternalUrl(url).catch(() => {})}
            />
          )}

          {activeTab === "saves" && (
            <SavesView
              settings={state.config.launch_settings}
              defaultDataDir={state.default_data_dir}
              saveFolders={state.save_folders}
              migratableSaveSources={state.migratable_save_sources ?? []}
              saveBackups={saveBackups}
              saveBackupBusy={saveBackupBusy}
              isBusyRunning={
                state.process_status.phase === "running" ||
                state.process_status.phase === "preloading" ||
                state.process_status.phase === "helper_running"
              }
              onSelectSaveDir={async (dataDir) => {
                await handleUpdateSettings({
                  ...state.config.launch_settings,
                  data_dir: dataDir,
                });
                const save_folders = await api.listSaveFolders().catch(() => null);
                if (save_folders) {
                  setState((prev) => (prev ? { ...prev, save_folders } : prev));
                }
                showToast(dataDir ? "Switched active save folder." : "Reset to default save folder.");
              }}
              onPickDataDir={async () => {
                const picked = await api.pickFolder(
                  "Select Saves / Data Folder (VICTORY_DATA_DIR / LARP_DATA_DIR)"
                );
                if (!picked) return;
                await handleUpdateSettings({
                  ...state.config.launch_settings,
                  data_dir: picked,
                });
                const save_folders = await api.listSaveFolders().catch(() => null);
                if (save_folders) {
                  setState((prev) => (prev ? { ...prev, save_folders } : prev));
                }
                showToast("Saves folder updated.");
              }}
              onRefreshSaveFolders={async () => {
                const [save_folders, migratable_save_sources, list] = await Promise.all([
                  api.listSaveFolders().catch(() => null),
                  api.listMigratableSaveSources().catch(() => null),
                  api.listSaveBackups().catch(() => null),
                ]);
                if (save_folders || migratable_save_sources) {
                  setState((prev) =>
                    prev
                      ? {
                          ...prev,
                          ...(save_folders ? { save_folders } : {}),
                          ...(migratable_save_sources ? { migratable_save_sources } : {}),
                        }
                      : prev
                  );
                }
                if (list) setSaveBackups(list);
                showToast("Save folders and backups refreshed.");
              }}
              onCreateSaveBackup={async () => {
                setSaveBackupBusy(true);
                try {
                  const created = await api.createSaveBackup();
                  const list = await api.listSaveBackups().catch(() => [created]);
                  setSaveBackups(list);
                  showToast(
                    `Backed up ${created.file_count} save file(s) (${created.label}).`
                  );
                } catch (e) {
                  showToast(`Save backup failed: ${e}`, "error");
                } finally {
                  setSaveBackupBusy(false);
                }
              }}
              onRestoreSaveBackup={async (backupId) => {
                setSaveBackupBusy(true);
                try {
                  const list = await api.restoreSaveBackup(backupId);
                  setSaveBackups(list);
                  const save_folders = await api.listSaveFolders().catch(() => null);
                  if (save_folders) {
                    setState((prev) => (prev ? { ...prev, save_folders } : prev));
                  }
                  showToast("Restored save backup (previous saves backed up automatically).");
                } catch (e) {
                  showToast(`Restore failed: ${e}`, "error");
                } finally {
                  setSaveBackupBusy(false);
                }
              }}
              onImportSaveFolder={async (explicitSourcePath) => {
                const picked =
                  explicitSourcePath ??
                  (await api.pickFolder(
                    "Select Local Save Folder to Import (data, 7952987A, 7952987A\\saves, or XUID)"
                  ));
                if (!picked) return;
                setSaveBackupBusy(true);
                try {
                  const copied = await api.importSaveFolder(picked);
                  const [list, save_folders, migratable_save_sources] = await Promise.all([
                    api.listSaveBackups().catch(() => null),
                    api.listSaveFolders().catch(() => null),
                    api.listMigratableSaveSources().catch(() => null),
                  ]);
                  if (list) setSaveBackups(list);
                  if (save_folders || migratable_save_sources) {
                    setState((prev) =>
                      prev
                        ? {
                            ...prev,
                            ...(save_folders ? { save_folders } : {}),
                            ...(migratable_save_sources ? { migratable_save_sources } : {}),
                          }
                        : prev
                    );
                  }
                  showToast(
                    `Imported ${copied} save file(s) into 7952987A\\saves (previous saves backed up automatically).`
                  );
                } catch (e) {
                  showToast(`Save import failed: ${e}`, "error");
                } finally {
                  setSaveBackupBusy(false);
                }
              }}
              onDeleteSaveBackup={async (backupId) => {
                setSaveBackupBusy(true);
                try {
                  const list = await api.deleteSaveBackup(backupId);
                  setSaveBackups(list);
                  showToast("Deleted local save backup.");
                } catch (e) {
                  showToast(`Delete failed: ${e}`, "error");
                } finally {
                  setSaveBackupBusy(false);
                }
              }}
              onOpenSavesFolder={() => {
                api.openSavesFolder().catch((e) => showToast(`Could not open folder: ${e}`));
              }}
            />
          )}

          {activeTab === "lab" && (
            <LabRunsView
              isWindows={state.platform === "windows"}
              runs={labRuns}
              focusRunId={focusedLabRunId}
              presentMonStatus={state.platform === "windows" ? presentMonStatus : null}
              onGrantPresentMonEtw={async () => {
                try {
                  const msg = await api.grantPresentmonEtwPermission();
                  await refreshPresentMonStatus();
                  showToast(msg);
                } catch (e) {
                  showToast(`ETW permission setup skipped: ${e}`);
                }
              }}
              onRefreshRuns={() => {
                refreshLabRuns();
                showToast("Lab runs refreshed.");
              }}
              onRefreshRun={async (runId) => {
                try {
                  const updated = await api.refreshLabRun(runId);
                  setLabRuns((prev) =>
                    prev.map((r) => (r.id === updated.id ? updated : r))
                  );
                  showToast("Re-parsed run log and screenshots.");
                } catch (e) {
                  showToast(`Refresh failed: ${e}`);
                }
              }}
              onAttachPresentmon={async (runId) => {
                try {
                  const capturePath = await api.pickPresentmonCsv();
                  if (!capturePath) return;
                  const updated = await api.attachPresentmonCsv(runId, capturePath);
                  setLabRuns((prev) =>
                    prev.map((r) => (r.id === updated.id ? updated : r))
                  );
                  const kind = capturePath.toLowerCase().endsWith(".json")
                    ? "CapFrameX JSON"
                    : "PresentMon CSV";
                  showToast(
                    updated.attachments.presentmon_ready
                      ? `${kind} attached (Ready).`
                      : `${kind} attached.`
                  );
                } catch (e) {
                  showToast(`Attach capture failed: ${e}`);
                }
              }}
              onRevealPresentmon={(csvPath) =>
                api.revealPresentmonCsv(csvPath).catch(() => {})
              }
              onCopyObjectiveReport={async (runId) => {
                try {
                  const md = await api.getLabRunMarkdown(runId);
                  await navigator.clipboard.writeText(md);
                  const matched = labRuns.find((r) => r.id === runId);
                  const frames = matched?.attachments.presentmon_valid_frames ?? 0;
                  if (matched && (!matched.attachments.presentmon_ready || frames < 300)) {
                    showToast(
                      `Report copied (note: only ${frames} PresentMon frames captured — PortWatch requires ≥ 300 frames / 1+ min).`
                    );
                  } else {
                    showToast("Objective PortWatch Lab report copied.");
                  }
                } catch (e) {
                  showToast(`Copy report failed: ${e}`);
                }
              }}
              onOpenScreenshotsFolder={() => api.openScreenshotsFolder().catch(() => {})}
              onOpenExternalUrl={(url) => api.openExternalUrl(url).catch(() => {})}
              uploadedLogKeys={uploadedLogKeys}
              sharingPerfLog={sharingPerfLog}
              onSharePerfLog={(run) => {
                setPerfLogShareError(null);
                setPerfLogShareTarget({
                  mode: "manual",
                  labRunId: run.id,
                  logPath: run.log_path,
                  sourceLabel: `${run.settings_summary.minivi_version} · ${
                    run.preset === "portwatch-rt" ? "RT On" : "RT Off"
                  } Lab run`,
                });
              }}
              onViewRunCharts={handleOpenRunCharts}
              onOpenDoctorReport={(report) => setDoctorReport(report)}
              onExportReportZip={handleExportZip}
              onDeleteRun={async (runId) => {
                try {
                  const next = await api.deleteLabRun(runId);
                  setLabRuns(next);
                  showToast("Lab run removed.");
                } catch (e) {
                  showToast(`Delete failed: ${e}`);
                }
              }}
            />
          )}

          {activeTab === "logs" && (
            <LogsReportView
              sessionLogs={state.session_logs}
              victoryLogs={state.victory_logs}
              selectedLogPath={selectedLogPath}
              selectedLogContent={selectedLogContent}
              analysis={logAnalysis}
              timeseries={playLogTimeseries}
              loadingTimeseries={loadingTimeseries}
              timeseriesError={timeseriesError}
              compareLogPath={compareLogPath}
              compareSeries={compareSeries}
              loadingCompare={loadingCompare}
              viewMode={logViewMode}
              reportPreview={reportPreview}
              screenshots={screenshots}
              isGameRunning={state.process_status.phase === "running"}
              capturingScreenshot={capturingScreenshot}
              customRedactions={state.config.custom_redactions}
              reportEndpointUrl={state.config.report_endpoint_url}
              sendingReport={sendingReport}
              sharingPerfLog={sharingPerfLog}
              perfLogSent={(() => {
                if (selectedLogPath) {
                  const key = selectedLogPath.split(/[\\/]/).pop()?.toLowerCase() ?? "";
                  return Boolean(key && uploadedLogKeys.has(key));
                }
                if (lastPerfCandidate?.log_path?.trim()) {
                  const candKey =
                    lastPerfCandidate.log_path.trim().split(/[\\/]/).pop()?.toLowerCase() ?? "";
                  return Boolean(candKey && uploadedLogKeys.has(candKey));
                }
                if (state.session_logs.length > 0 || lastPerfCandidate) {
                  return liveSessionUploaded;
                }
                const newest = state.victory_logs[0]?.name?.toLowerCase() ?? "";
                return Boolean(newest) && uploadedLogKeys.has(newest);
              })()}
              onSelectLogSource={handleSelectLogSource}
              onSelectCompareLog={handleSelectCompareLog}
              onChangeViewMode={setLogViewMode}
              onRefreshLogs={async () => {
                await handleRefreshLogs();
                const list = await api.listSessionScreenshots().catch(() => null);
                if (list) setScreenshots(list);
              }}
              onClearSessionLogs={async () => {
                await api.clearSessionLogs();
                setState((prev) => (prev ? { ...prev, session_logs: [] } : prev));
              }}
              onCaptureScreenshot={handleCaptureScreenshot}
              onCopyScreenshot={handleCopyScreenshot}
              onOpenScreenshotsFolder={() => api.openScreenshotsFolder().catch(() => {})}
              onSendReport={handleSendReport}
              onSharePerfLog={() => {
                setPerfLogShareError(null);
                const selectedFile = state.victory_logs.find((f) => f.path === selectedLogPath);
                const attachCandidate = !selectedLogPath ? lastPerfCandidate ?? undefined : undefined;
                setPerfLogShareTarget({
                  mode: "manual",
                  candidate: attachCandidate,
                  logPath: selectedLogPath || attachCandidate?.log_path || null,
                  sourceLabel: selectedFile
                    ? selectedFile.name
                    : `Live Session (${state.session_logs.length} lines)`,
                });
              }}
              onExportZip={handleExportZip}
              onCopySummary={handleCopySummary}
              onSubmitGithubIssue={handleSubmitGithubIssue}
              onOpenLogsFolder={() => api.openVictoryLogsFolder().catch(() => {})}
              onUpdateCustomRedactions={async (terms) => {
                const config = await api.setCustomRedactions(terms);
                setState((prev) => (prev ? { ...prev, config } : prev));
                refreshReportPreview();
              }}
              doctorBusyPath={doctorBusyPath}
              onRunDoctor={async (logPath, force = false) => {
                setDoctorBusyPath(logPath);
                try {
                  const report = await api.diagnoseLog(logPath, force);
                  setDoctorReport(report);
                  api
                    .listLogs()
                    .then((victory_logs) =>
                      setState((prev) => (prev ? { ...prev, victory_logs } : prev))
                    )
                    .catch(() => {});
                } catch (e) {
                  showToast(`MiniXS Doctor could not analyze log: ${e}`, "error");
                } finally {
                  setDoctorBusyPath(null);
                }
              }}
            />
          )}

          {activeTab === "tester" && (
            <TesterFeedbackView
              testerName={testerName}
              testerShowNameDefault={Boolean(state.config.tester_show_name_default)}
              telemetryEndpointUrl={state.config.telemetry_endpoint_url}
              appliedApplicationId={state.config.tester_application_id ?? null}
              autoOpenApplication={autoOpenTesterApp}
              onConsumeAutoOpenApplication={() => setAutoOpenTesterApp(false)}
              hardware={hw ?? state.hardware}
              activeBuildVersion={activeBuild?.version ?? null}
              activeProfileId={state.config.active_profile_id}
              settings={state.config.launch_settings}
              lastPerfCandidate={lastPerfCandidate}
              hasRecentLog={
                state.session_logs.length > 0 || state.victory_logs.length > 0
              }
              onVerifyTesterKey={async (key) => {
                const res = await api.verifyTesterKey(key);
                if (res.verify.ok && res.config) {
                  setState((prev) => (prev ? { ...prev, config: res.config! } : prev));
                  showToast(
                    `Tester key verified — welcome, ${res.verify.tester_name ?? "Tester"}!`
                  );
                }
                return res;
              }}
              onClearTesterKey={async () => {
                const config = await api.clearTesterKey();
                setState((prev) => (prev ? { ...prev, config } : prev));
                showToast("Signed out of Selected Tester mode.");
              }}
              onUpdateTesterName={async (name) => {
                const config = await api.updateTesterName(name);
                setState((prev) => (prev ? { ...prev, config } : prev));
                showToast("Display name updated.");
              }}
              onCopyVerifyCommand={async () => {
                const savedKey = state.config.tester_key?.trim();
                if (!savedKey) {
                  showToast("No saved tester token found.", "error");
                  return false;
                }
                try {
                  await navigator.clipboard.writeText(`!verify ${savedKey}`);
                  showToast("Copied !verify command — DM MiniXS_Bot on Fluxer to unlock #testers.");
                  return true;
                } catch {
                  showToast("Could not copy !verify command to clipboard.", "error");
                  return false;
                }
              }}
              onCopyTesterToken={async () => {
                const savedKey = state.config.tester_key?.trim();
                if (!savedKey) {
                  showToast("No saved tester token found.", "error");
                  return false;
                }
                try {
                  await navigator.clipboard.writeText(savedKey);
                  showToast("Tester token copied to clipboard.");
                  return true;
                } catch {
                  showToast("Could not copy tester token to clipboard.", "error");
                  return false;
                }
              }}
              onSubmitTesterApplication={async (input) => {
                const res = await api.submitTesterApplication(input);
                if (res.ok) {
                  setState((prev) =>
                    prev
                      ? {
                          ...prev,
                          config: {
                            ...prev.config,
                            tester_application_id: res.id ?? 0,
                          },
                        }
                      : prev
                  );
                  showToast("Tester application submitted — pending review.");
                  void checkAndAutoClaimTesterKey();
                }
                return res;
              }}
              onCheckTesterClaim={() => checkAndAutoClaimTesterKey({ manual: true })}
              onSaveShowNameDefault={async (showName) => {
                const config = await api.setTesterShowNameDefault(showName);
                setState((prev) => (prev ? { ...prev, config } : prev));
              }}
              onFetchPublicFeed={handleFetchPublicQaFeed}
              onFetchMyReports={handleFetchMyTesterReports}
              onListLogChoices={handleListFeedbackLogChoices}
              onPickLogFile={handlePickLogFile}
              onSubmitFeedback={async (input) => {
                const res = await api.submitTesterFeedback(input);
                if (res.ok) {
                  showToast(
                    res.id != null
                      ? `Feedback report #${res.id} submitted.`
                      : "Feedback report submitted."
                  );
                }
                return res;
              }}
            />
          )}
        </main>
      </div>

      {/* Native Bottom Hardware & Status Bar */}
      <footer className="statusbar mono">
        <div className="statusbar-group">
          <span>{(hw ?? state.hardware).gpu.name}</span>
          <span>{(hw ?? state.hardware).gpu.vram_gb_label}</span>
          <span>{(hw ?? state.hardware).system_ram_gb_label} RAM</span>
          <span>{(hw ?? state.hardware).os_name.replace(/\s*\(Build\s+\d+\)/i, "")}</span>
        </div>
        <div className="statusbar-group">
          {isSourceBuild && (
            <span className="statusbar-item">
              <span className={`dot ${state.toolchain.ready_to_build ? "ok" : "warn"}`} />
              <span>
                {state.toolchain.ready_to_build
                  ? `Toolchain: ${state.toolchain.linker_kind.toUpperCase()}`
                  : "Toolchain incomplete"}
              </span>
            </span>
          )}
          <span style={{ color: "var(--text-muted)" }}>F1 Menu · F3 Stats</span>
        </div>
      </footer>

      {toast && (
        <div
          className={`toast${toast.tone === "error" ? " toast-error" : ""}`}
          role={toast.tone === "error" ? "alert" : "status"}
        >
          {toast.message}
        </div>
      )}

      {splashState === "gone" && !state.config.input_mode_chosen && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-labelledby="input-mode-modal-title"
        >
          <div className="modal-dialog">
            <h2 id="input-mode-modal-title" className="modal-title">
              Choose Your Input Method
            </h2>
            <p className="modal-desc">
              MiniXS uses either <strong>Controller</strong> or <strong>Keyboard + Mouse</strong>{" "}
              mode — when Keyboard + Mouse is enabled, controllers will not respond until you switch
              back. Pick how you plan to play:
            </p>
            <div className="modal-choices">
              <button
                type="button"
                className="modal-choice-btn"
                disabled={savingInputMode}
                onClick={async () => {
                  setSavingInputMode(true);
                  try {
                    const config = await api.setInputModePreference(false);
                    setState((prev) => (prev ? { ...prev, config } : prev));
                    showToast(
                      "Input set to Controller. You can change this anytime in Settings."
                    );
                  } catch (e) {
                    showToast(`Could not save input mode: ${e}`);
                  } finally {
                    setSavingInputMode(false);
                  }
                }}
              >
                <span className="modal-choice-head">
                  <Gamepad2 size={16} />
                  <span>Controller</span>
                </span>
                <span className="modal-choice-sub">
                  Xbox / PlayStation / XInput gamepad. Disables the Keyboard + Mouse override so
                  your controller works right away.
                </span>
              </button>

              <button
                type="button"
                className="modal-choice-btn"
                disabled={savingInputMode}
                onClick={async () => {
                  setSavingInputMode(true);
                  try {
                    const config = await api.setInputModePreference(true);
                    setState((prev) => (prev ? { ...prev, config } : prev));
                    showToast(
                      "Input set to Keyboard + Mouse. You can change this anytime in Settings."
                    );
                  } catch (e) {
                    showToast(`Could not save input mode: ${e}`);
                  } finally {
                    setSavingInputMode(false);
                  }
                }}
              >
                <span className="modal-choice-head">
                  <Keyboard size={16} />
                  <span>Keyboard + Mouse</span>
                </span>
                <span className="modal-choice-sub">
                  Play without a controller (enables{" "}
                  <span className="mono">LARP_CONTROLS=mnk</span> &amp;{" "}
                  <span className="mono">LARP_PROMPTS=keys</span> on v2.0+,{" "}
                  <span className="mono">VICTORY_MNK=1</span> on v1). Turn off in Settings if you
                  plug in a controller later.
                </span>
              </button>
            </div>
            <p className="modal-footer-note">
              You can change this anytime in <strong>Settings &rarr; Mouse &amp; Keyboard Input</strong>{" "}
              (or toggle it in-game via the <strong>F1</strong> menu).
            </p>
          </div>
        </div>
      )}

      {showConsentModal && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-labelledby="consent-modal-title"
        >
          <div className="modal-dialog consent-modal">
            <div className="modal-header-row">
              <h2 id="consent-modal-title" className="modal-title">
                {consentBannerTitle}
              </h2>
              <button
                type="button"
                className="icon-btn"
                disabled={savingConsent}
                onClick={() =>
                  handleSaveConsent(presenceAlreadyEnabled, telemetryAlreadyEnabled)
                }
                title="Close without enabling"
                aria-label="Close without enabling"
              >
                <X size={16} strokeWidth={1.75} />
              </button>
            </div>

            <p className="modal-desc">{consentBannerSub}</p>

            <div className="consent-modal-options">
              {showPresencePrompt && (
                <label className={`consent-option-card ${consentPresence ? "checked" : ""}`}>
                  <input
                    type="checkbox"
                    checked={consentPresence}
                    onChange={(e) => setConsentPresence(e.target.checked)}
                  />
                  <span className="consent-option-body">
                    <span className="consent-option-title">
                      Active-User Presence (Online Count Only)
                    </span>
                    <span className="consent-option-sub">
                      Counts this install as active without sending hardware specs, MiniXS version,
                      or settings — sends only a random resettable install ID and launcher version.
                    </span>
                  </span>
                </label>
              )}

              {showTelemetryPrompt && (
                <label className={`consent-option-card ${consentTelemetry ? "checked" : ""}`}>
                  <input
                    type="checkbox"
                    checked={consentTelemetry}
                    onChange={(e) => setConsentTelemetry(e.target.checked)}
                  />
                  <span className="consent-option-body">
                    <span className="consent-option-title">
                      Anonymous Build, Hardware &amp; Session Performance Telemetry
                    </span>
                    <span className="consent-option-sub">
                      Shares zero-PII MiniXS build tag, GPU/VRAM, CPU, RAM, OS/driver, preset, and
                      post-session summary metrics (duration, avg/min/max FPS, frametime, peak
                      VRAM/RAM, exit/DRED/crash counts, and on crashes only a sanitized crash bucket
                      + module/code signature). Never includes IPs, logs, file paths, usernames, or
                      screenshots.
                    </span>
                  </span>
                </label>
              )}
            </div>

            <div className="consent-preview-row">
              <button
                type="button"
                className="btn btn-ghost"
                onClick={() => setConsentPreviewOpen((v) => !v)}
              >
                {consentPreviewOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                <span>Preview exact JSON</span>
              </button>
              {!hasNewConsentChecked && (
                <span className="consent-endpoint-note">
                  {consentPreviewOpen
                    ? "Preview of payload if enabled above:"
                    : "Check one or both boxes to enable, or click Close."}
                </span>
              )}
            </div>

            {consentPreviewOpen && (
              <pre className="consent-preview-json mono">{consentPreviewJson}</pre>
            )}

            <div className="modal-actions-row">
              <button
                type="button"
                className="btn"
                disabled={savingConsent}
                onClick={() =>
                  handleSaveConsent(presenceAlreadyEnabled, telemetryAlreadyEnabled)
                }
              >
                Close
              </button>
              <button
                type="button"
                className="btn btn-primary"
                disabled={savingConsent || !hasNewConsentChecked}
                onClick={() =>
                  handleSaveConsent(effectiveConsentPresence, effectiveConsentTelemetry)
                }
              >
                {consentPrimaryLabel}
              </button>
            </div>

            <p className="modal-footer-note">
              You can change these preferences or reset your anonymous install ID anytime in{" "}
              <strong>Settings &rarr; Active-User Presence &amp; Anonymous Telemetry</strong>.
            </p>
          </div>
        </div>
      )}

      {guardrailModal === "fsr720p" && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-labelledby="fsr-720p-guard-title"
          onClick={() => {
            if (!guardrailBusy) setGuardrailModal(null);
          }}
        >
          <div
            className="modal-dialog prelaunch-warn-dialog"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="prelaunch-warn-head">
              <div className="prelaunch-warn-title-wrap">
                <AlertTriangle size={22} strokeWidth={2.1} className="prelaunch-warn-icon" />
                <div>
                  <h2 id="fsr-720p-guard-title" className="modal-title">
                    720p + FSR / FSR 4 can crash on launch (+0x28f03e8)
                  </h2>
                  <p className="modal-desc" style={{ marginTop: 4 }}>
                    Running MiniXS at <strong>720p</strong> with <strong>FSR</strong> enabled is
                    known to trigger a <span className="mono">+0x28f03e8</span> crash on FSR 4
                    setups. Switch to <strong>1080p</strong> or disable FSR to launch cleanly.
                  </p>
                </div>
              </div>
              <button
                type="button"
                className="icon-btn"
                disabled={guardrailBusy}
                onClick={() => setGuardrailModal(null)}
                title="Cancel launch"
                aria-label="Cancel launch"
              >
                <X size={15} />
              </button>
            </div>

            <div className="prelaunch-warn-actions">
              <button
                type="button"
                className="prelaunch-warn-action-btn recommended"
                disabled={guardrailBusy}
                onClick={async () => {
                  if (!state) return;
                  setGuardrailBusy(true);
                  try {
                    const nextSettings: LaunchSettings = {
                      ...state.config.launch_settings,
                      series_s_res: "1080",
                      resolution:
                        state.config.launch_settings.resolution === "720"
                          ? "1080"
                          : state.config.launch_settings.resolution,
                    };
                    const config = await api.saveLaunchSettings(nextSettings);
                    setState((prev) => (prev ? { ...prev, config } : prev));
                    setGuardrailModal(null);
                    showToast("Switched resolution to 1080p — launching MiniXS.");
                    await executeLaunchPlay();
                  } catch (e) {
                    showToast(`Could not update resolution: ${e}`, "error");
                  } finally {
                    setGuardrailBusy(false);
                  }
                }}
              >
                <span className="prelaunch-warn-action-title">
                  <span>Switch to 1080p &amp; Play</span>
                  <span className="lab-badge ok">Recommended</span>
                </span>
                <span className="prelaunch-warn-action-sub">
                  Keeps FSR upscaling active while avoiding the 720p + FSR 4 crash.
                </span>
              </button>

              <button
                type="button"
                className="prelaunch-warn-action-btn"
                disabled={guardrailBusy}
                onClick={async () => {
                  if (!state) return;
                  setGuardrailBusy(true);
                  try {
                    const nextSettings: LaunchSettings = {
                      ...state.config.launch_settings,
                      upscaler: "off",
                      dlss_mode: "off",
                    };
                    const config = await api.saveLaunchSettings(nextSettings);
                    setState((prev) => (prev ? { ...prev, config } : prev));
                    setGuardrailModal(null);
                    showToast("Disabled FSR upscaler — launching MiniXS at 720p.");
                    await executeLaunchPlay();
                  } catch (e) {
                    showToast(`Could not update upscaler: ${e}`, "error");
                  } finally {
                    setGuardrailBusy(false);
                  }
                }}
              >
                <span className="prelaunch-warn-action-title">
                  <span>Turn Upscaler Off &amp; Play at 720p</span>
                </span>
                <span className="prelaunch-warn-action-sub">
                  Keeps 720p output without FSR upscaling.
                </span>
              </button>

              <button
                type="button"
                className="prelaunch-warn-action-btn subtle"
                disabled={guardrailBusy}
                onClick={async () => {
                  setGuardrailModal(null);
                  await executeLaunchPlay();
                }}
              >
                <span className="prelaunch-warn-action-title">
                  <span>Launch Anyway</span>
                </span>
                <span className="prelaunch-warn-action-sub">
                  Continue with 720p + FSR as currently configured.
                </span>
              </button>
            </div>
          </div>
        </div>
      )}

      {guardrailModal === "vram6gb" && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-labelledby="vram-6gb-guard-title"
          onClick={() => {
            if (!guardrailBusy) setGuardrailModal(null);
          }}
        >
          <div
            className="modal-dialog prelaunch-warn-dialog"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="prelaunch-warn-head">
              <div className="prelaunch-warn-title-wrap">
                <AlertTriangle size={22} strokeWidth={2.1} className="prelaunch-warn-icon" />
                <div>
                  <h2 id="vram-6gb-guard-title" className="modal-title">
                    6 GB VRAM GPU detected ({(hw ?? state.hardware).gpu.vram_gb_label})
                  </h2>
                  <p className="modal-desc" style={{ marginTop: 4 }}>
                    Windows and open browsers reserve roughly <strong>~1 GB of VRAM</strong>,
                    leaving ~5 GB usable for MiniXS. Launching with{" "}
                    <strong>Ray Tracing On</strong> or above <strong>1080p</strong> can run out of
                    VRAM and crash or stutter heavily.
                  </p>
                </div>
              </div>
              <button
                type="button"
                className="icon-btn"
                disabled={guardrailBusy}
                onClick={() => setGuardrailModal(null)}
                title="Cancel launch"
                aria-label="Cancel launch"
              >
                <X size={15} />
              </button>
            </div>

            <div className="prelaunch-warn-actions">
              <button
                type="button"
                className="prelaunch-warn-action-btn recommended"
                disabled={guardrailBusy}
                onClick={async () => {
                  if (!state) return;
                  setGuardrailBusy(true);
                  try {
                    const nextSettings: LaunchSettings = {
                      ...state.config.launch_settings,
                      console_profile: "series-s",
                      series_s_res: "1080",
                      ray_tracing: false,
                      ray_tracing_mode: "off",
                      stream_budget_mb: null,
                    };
                    const config = await api.saveLaunchSettings(nextSettings);
                    setState((prev) => (prev ? { ...prev, config } : prev));
                    setGuardrailModal(null);
                    showToast("Switched to Safe 1080p + RT Off — launching MiniXS.");
                    await executeLaunchPlay();
                  } catch (e) {
                    showToast(`Could not update settings: ${e}`, "error");
                  } finally {
                    setGuardrailBusy(false);
                  }
                }}
              >
                <span className="prelaunch-warn-action-title">
                  <span>Switch to Safe 1080p + RT Off &amp; Play</span>
                  <span className="lab-badge ok">Recommended</span>
                </span>
                <span className="prelaunch-warn-action-sub">
                  Series S 1080p, Ray Tracing Off, and Auto Stream Budget (DXGI Smart Memory).
                </span>
              </button>

              <button
                type="button"
                className="prelaunch-warn-action-btn subtle"
                disabled={guardrailBusy}
                onClick={async () => {
                  setGuardrailModal(null);
                  await executeLaunchPlay();
                }}
              >
                <span className="prelaunch-warn-action-title">
                  <span>Launch Anyway</span>
                </span>
                <span className="prelaunch-warn-action-sub">
                  Keep your current Ray Tracing / resolution settings (close background browsers to
                  free VRAM).
                </span>
              </button>
            </div>
          </div>
        </div>
      )}

      {seriesXrtOffModalOpen && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-labelledby="series-x-rt-off-title"
          onClick={() => {
            if (!seriesXrtModalBusy) setSeriesXrtOffModalOpen(false);
          }}
        >
          <div
            className="modal-dialog prelaunch-warn-dialog"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="prelaunch-warn-head">
              <div className="prelaunch-warn-title-wrap">
                <AlertTriangle size={22} strokeWidth={2.1} className="prelaunch-warn-icon" />
                <div>
                  <h2 id="series-x-rt-off-title" className="modal-title">
                    Series X + RT Off causes white/blue overexposure
                  </h2>
                  <p className="modal-desc" style={{ marginTop: 4 }}>
                    On <strong>MiniXS v2.0.0</strong>, launching with{" "}
                    <strong>Console = Series X</strong> and <strong>Ray Tracing = Off</strong>{" "}
                    (including the PortWatch Normal preset) currently causes severe white/blue
                    overexposure until <strong>MiniXS v2.0.1</strong> ships. Choose how you want to
                    launch:
                  </p>
                </div>
              </div>
              <button
                type="button"
                className="icon-btn"
                disabled={seriesXrtModalBusy}
                onClick={() => setSeriesXrtOffModalOpen(false)}
                title="Cancel launch"
                aria-label="Cancel launch"
              >
                <X size={15} />
              </button>
            </div>

            <div className="prelaunch-warn-actions">
              <button
                type="button"
                className="prelaunch-warn-action-btn recommended"
                disabled={seriesXrtModalBusy}
                onClick={handleSeriesXModalSwitchSeriesS}
              >
                <span className="prelaunch-warn-action-title">
                  <span>Switch to Series S (RT Off)</span>
                  <span className="lab-badge ok">Recommended</span>
                </span>
                <span className="prelaunch-warn-action-sub">
                  Avoids overexposure completely with clean lighting and lower VRAM usage.
                </span>
              </button>

              <button
                type="button"
                className="prelaunch-warn-action-btn"
                disabled={seriesXrtModalBusy || !(hw ?? state.hardware).gpu.supports_dxr11}
                onClick={handleSeriesXModalEnableHwRt}
                title={
                  (hw ?? state.hardware).gpu.supports_dxr11
                    ? "Enable Hardware RT (DXR 1.1) on Series X and launch"
                    : "Requires a DXR 1.1 GPU (NVIDIA RTX, AMD RDNA 2+, or Intel Arc)"
                }
              >
                <span className="prelaunch-warn-action-title">
                  <span>Enable HW RT On (Series X)</span>
                  {state.config.active_profile_id === "portwatch-lab" && (
                    <span className="lab-badge warn">Switches to Lab RT On</span>
                  )}
                </span>
                <span className="prelaunch-warn-action-sub">
                  {(hw ?? state.hardware).gpu.supports_dxr11
                    ? "Full Series X RTGI indirect lighting (~270 MB VRAM, no overexposure)."
                    : "Unavailable — detected GPU does not report DXR 1.1 Hardware RT support."}
                </span>
              </button>

              <button
                type="button"
                className="prelaunch-warn-action-btn danger-ghost"
                disabled={seriesXrtModalBusy}
                onClick={handleSeriesXModalLaunchAnyway}
              >
                <span className="prelaunch-warn-action-title">Launch Anyway</span>
                <span className="prelaunch-warn-action-sub">
                  Proceed with Series X + RT Off (expect white/blue overexposure on v2.0.0).
                </span>
              </button>
            </div>
          </div>
        </div>
      )}

      {whatsNewTab && (
        <WhatsNewModal
          initialTab={whatsNewTab}
          launcherVersion={state.launcher_version}
          latestLauncherRelease={latestLauncherRelease}
          activeBuild={activeBuild ?? null}
          latestMiniViRelease={latestMiniViRelease}
          hasUnreadLauncher={hasUnreadLauncher}
          hasUnreadMiniVi={hasUnreadMiniVi}
          onOpenExternalUrl={(url) => api.openExternalUrl(url).catch(() => {})}
          onClose={() => setWhatsNewTab(null)}
        />
      )}

      {perfLogShareTarget && (
        <PerfLogShareModal
          target={perfLogShareTarget}
          submitting={sharingPerfLog}
          error={perfLogShareError}
          onDismiss={() => {
            setPerfLogShareError(null);
            setPerfLogShareTarget(null);
          }}
          onDontAskAgain={async () => {
            try {
              const config = await api.setPerfLogShareMode("never");
              setState((prev) => (prev ? { ...prev, config } : prev));
              showToast("Won't ask again. You can still share manually from Logs or Lab Runs.");
            } catch (e) {
              const errMsg = e instanceof Error ? e.message : String(e);
              showToast(`Could not save preference: ${errMsg}`, "error");
            } finally {
              setPerfLogShareError(null);
              setPerfLogShareTarget(null);
            }
          }}
          onShare={async (note, alwaysShare) => {
            if (perfLogShareLockRef.current) return;
            perfLogShareLockRef.current = true;
            setSharingPerfLog(true);
            setPerfLogShareError(null);
            try {
              const c = perfLogShareTarget.candidate;
              const targetLogPath = perfLogShareTarget.logPath ?? c?.log_path ?? null;
              const targetLabRunId = perfLogShareTarget.labRunId ?? c?.lab_run_id ?? null;
              const res = await api.sharePerformanceLog({
                log_path: targetLogPath,
                lab_run_id: targetLabRunId,
                note: note.trim() || null,
                always_share: alwaysShare,
                duration_secs: c?.duration_secs ?? null,
                avg_fps: c?.avg_fps ?? null,
                exit_status: c?.exit_status ?? null,
                crash_kind: c?.crash_kind ?? null,
                crash_sig: c?.crash_sig ?? null,
                minivi_version: c?.minivi_version ?? null,
                res: c?.res ?? null,
                rt_mode: c?.rt_mode ?? null,
                preset: c?.preset ?? null,
              });
              markLogKeyUploaded(res.log_key, targetLogPath, targetLabRunId);
              if (
                (!targetLogPath && !targetLabRunId) ||
                res.log_key?.toLowerCase().startsWith("live-session")
              ) {
                setLiveSessionUploaded(true);
              }
              if (alwaysShare) {
                setState((prev) =>
                  prev
                    ? {
                        ...prev,
                        config: { ...prev.config, perf_log_share_mode: "always" },
                      }
                    : prev
                );
              }
              showToast(res.message);
              setPerfLogShareError(null);
              setPerfLogShareTarget(null);
            } catch (e) {
              const errMsg = e instanceof Error ? e.message : String(e);
              setPerfLogShareError(errMsg);
              showToast(`Could not share log: ${errMsg}`, "error");
            } finally {
              perfLogShareLockRef.current = false;
              setSharingPerfLog(false);
            }
          }}
        />
      )}

      {doctorReport && (
        <DoctorModal
          report={doctorReport}
          hardware={hw ?? state.hardware}
          launcherVersion={state.launcher_version}
          onCleanStaleCache={async () => {
            try {
              const res = await api.clearStaleShaderCache();
              showToast(
                `Cleaned old shader/blob cache: freed ${res.freed_mb.toFixed(1)} MB (pipeline lists preserved).`
              );
              api
                .refreshPreflight()
                .then((preflight) =>
                  setState((prev) => (prev ? { ...prev, preflight } : prev))
                )
                .catch(() => {});
              return res;
            } catch (e) {
              showToast(`Could not clean cache: ${e}`, "error");
              return null;
            }
          }}
          onOpenCacheFolder={() => {
            api
              .openCacheFolder(false)
              .catch((e) => showToast(`Could not open cache folder: ${e}`, "error"));
          }}
          onSwitchSafePreset={async () => {
            try {
              const hasSafe = state.config.profiles.some((p) => p.id === "safe-8gb-16gb");
              const config = hasSafe
                ? await api.selectProfile("safe-8gb-16gb")
                : await api.autoTuneForPc();
              setState((prev) => (prev ? { ...prev, config } : prev));
              showToast("Switched to Safe Preset (Series S / Auto Stream Budget).");
            } catch (e) {
              showToast(`Could not switch preset: ${e}`, "error");
            }
          }}
          onOpenSetup={() => setActiveTab("setup")}
          onSendReport={() => {
            const matchedLog = state.victory_logs.find(
              (f) => f.name.toLowerCase() === doctorReport.log_file.toLowerCase()
            );
            setDoctorReport(null);
            setPerfLogShareError(null);
            setPerfLogShareTarget({
              mode: "manual",
              candidate: lastPerfCandidate ?? undefined,
              logPath: matchedLog?.path ?? lastPerfCandidate?.log_path ?? null,
              sourceLabel: matchedLog?.name ?? doctorReport.log_file,
            });
          }}
          onClose={() => setDoctorReport(null)}
        />
      )}

      {faqOpen && (
        <FaqModal
          onOpenExternalUrl={(url) => api.openExternalUrl(url).catch(() => {})}
          onClose={() => setFaqOpen(false)}
        />
      )}

      {launcherUpdateProgress && (
        <UpdaterSplashCard
          {...mapProgressToSplashProps(
            launcherUpdateProgress,
            state.launcher_version,
            launcherUpdate?.latest_version
          )}
        />
      )}

      {splashState !== "gone" && (
        <div
          className={`welcome-splash${splashState === "fading" ? " fading" : ""}`}
          aria-hidden={splashState === "fading"}
        >
          <h1 className="welcome-splash-text">Welcome</h1>
        </div>
      )}
    </div>
  );
}
