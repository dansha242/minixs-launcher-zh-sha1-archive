import { useCallback, useEffect, useRef, useState } from "react";
import { Gamepad2, Keyboard } from "lucide-react";

import { api } from "./api/tauri";
import { LogsReportView } from "./components/LogsReportView";
import { PlayView } from "./components/PlayView";
import { SettingsView } from "./components/SettingsView";
import { SetupView } from "./components/SetupView";
import { Sidebar } from "./components/Sidebar";
import { VersionsView } from "./components/VersionsView";
import type {
  BootstrapState,
  LauncherAdvisories,
  LauncherUpdateInfo,
  LauncherUpdateProgress,
  LaunchSettings,
  LogAnalysis,
  MiniViReleaseInfo,
  NavTab,
  ReportPreview,
  ScreenshotInfo,
  SourceBuildProgress,
  SourceCommitInfo,
} from "./types/launcher";

export default function App() {
  const [state, setState] = useState<BootstrapState | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [activeTab, setActiveTab] = useState<NavTab>("play");

  const [releases, setReleases] = useState<MiniViReleaseInfo[]>([]);
  const [releasesLoading, setReleasesLoading] = useState(false);
  const [releasesError, setReleasesError] = useState<string | null>(null);

  const [commits, setCommits] = useState<SourceCommitInfo[]>([]);
  const [commitsLoading, setCommitsLoading] = useState(false);
  const [commitsError, setCommitsError] = useState<string | null>(null);
  const [buildProgress, setBuildProgress] = useState<SourceBuildProgress | null>(null);
  const [launcherUpdate, setLauncherUpdate] = useState<LauncherUpdateInfo | null>(null);
  const [advisories, setAdvisories] = useState<LauncherAdvisories | null>(null);
  const [launcherUpdateProgress, setLauncherUpdateProgress] =
    useState<LauncherUpdateProgress | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const selfUpdateLockRef = useRef(false);
  const lastUpdateCheckRef = useRef(0);
  const notifiedVersionRef = useRef<string | null>(null);

  useEffect(() => {
    autoSendReportsRef.current = Boolean(
      state?.config.auto_send_reports && state?.config.report_endpoint_url?.trim()
    );
  }, [state?.config.auto_send_reports, state?.config.report_endpoint_url]);

  const [selectedLogPath, setSelectedLogPath] = useState<string>("");
  const [selectedLogContent, setSelectedLogContent] = useState<string>("");
  const [logAnalysis, setLogAnalysis] = useState<LogAnalysis | null>(null);
  const [reportPreview, setReportPreview] = useState<ReportPreview | null>(null);
  const [screenshots, setScreenshots] = useState<ScreenshotInfo[]>([]);
  const [capturingScreenshot, setCapturingScreenshot] = useState(false);
  const [sendingReport, setSendingReport] = useState(false);
  const autoSendReportsRef = useRef(false);

  const [toast, setToast] = useState<string | null>(null);
  const [savingInputMode, setSavingInputMode] = useState(false);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    setTimeout(() => {
      setToast((prev) => (prev === msg ? null : prev));
    }, 4200);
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
            showToast(`MiniVI Launcher v${u.latest_version} is available.`);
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
      let isIdle = true;
      try {
        const boot = await api.getBootstrapState();
        if (!active) return;
        setState(boot);
        autoUpdateEnabled = boot.config.auto_update_launcher;
        isIdle =
          boot.process_status.phase !== "running" &&
          boot.process_status.phase !== "preloading" &&
          boot.process_status.phase !== "helper_running";
        if (boot.initial_tab) {
          const rawTab = String(boot.initial_tab).toLowerCase();
          if (rawTab === "setup" || rawTab === "files") setActiveTab("files");
          else if (rawTab === "versions") setActiveTab("versions");
          else if (rawTab === "settings") setActiveTab("settings");
          else if (rawTab === "logs") setActiveTab("logs");
          else setActiveTab("play");
        }
        document.documentElement.setAttribute(
          "data-theme",
          boot.config.theme === "light" ? "light" : "dark"
        );
      } catch (e) {
        if (active) setLoadError(String(e));
      }

      silentCheckForUpdate(isIdle, autoUpdateEnabled, true);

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

            // Opt-in automatic sanitized report submission after gameplay runs exit
            const isHelper =
              status.task_label.includes("get-") ||
              status.task_label.includes("preload") ||
              status.task_label.toLowerCase().includes("warmup");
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
          setState((prev) => (prev ? { ...prev, preload_progress: ev } : prev));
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
    })();

    refreshReleases();
    refreshCommits();
    api
      .listSessionScreenshots()
      .then(setScreenshots)
      .catch(() => {});

    const onKeyDown = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey || e.metaKey) return;
      if (e.key === "1") setActiveTab("play");
      else if (e.key === "2") setActiveTab("versions");
      else if (e.key === "3") setActiveTab("settings");
      else if (e.key === "4") setActiveTab("files");
      else if (e.key === "5") setActiveTab("logs");
    };
    window.addEventListener("keydown", onKeyDown);

    // Automatically re-check for launcher updates when refocusing the window (2 min cooldown)
    // and every 10 minutes in the background while open.
    const onWindowFocus = () => {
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
  }, [refreshReleases, refreshCommits, showToast]);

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

  if (loadError) {
    return (
      <div style={{ padding: 28 }}>
        <h2>MiniVI Launcher failed to initialize</h2>
        <p className="mono">{loadError}</p>
      </div>
    );
  }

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
      "Select title folder (containing MicrosoftGame.config or title .exe)"
    );
    if (!dir) return;
    try {
      const res = await api.setTitleDir(dir);
      setState((prev) =>
        prev ? { ...prev, config: res.config, preflight: res.preflight } : prev
      );
      showToast(
        res.preflight.title_dir_valid
          ? "Title folder verified."
          : "No title executable was detected in that folder — try Pick .exe... instead."
      );
    } catch (e) {
      showToast(`Could not save folder: ${e}`);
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
      showToast(
        res.preflight.title_dir_valid
          ? "Title executable verified."
          : "Selected executable could not be verified."
      );
    } catch (e) {
      showToast(`Could not save title executable: ${e}`);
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
    try {
      const res = await api.installRelease(release);
      setState((prev) =>
        prev ? { ...prev, config: res.config, preflight: res.preflight } : prev
      );
      showToast(`Installed MiniVI ${release.tag_name} (SHA-256 verified).`);
    } catch (e) {
      setBuildProgress(null);
      showToast(`Install failed: ${e}`);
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
    try {
      const res = await api.removeBuild(buildId);
      setState((prev) =>
        prev ? { ...prev, config: res.config, preflight: res.preflight } : prev
      );
    } catch (e) {
      showToast(`Could not remove build: ${e}`);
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
      showToast("Built MiniVI.exe from source.");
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

  const handleLaunchPlay = async () => {
    try {
      await api.launchPlay();
    } catch (e) {
      showToast(`Launch failed: ${e}`);
    }
  };

  const handleRunHelper = async (action: string) => {
    try {
      await api.runHelper(action);
      showToast(`Running MiniVI.exe ${action}...`);
    } catch (e) {
      showToast(`Could not start ${action}: ${e}`);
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

  const handleSelectLogSource = async (path: string) => {
    setSelectedLogPath(path);
    if (path === "") {
      setSelectedLogContent("");
      return;
    }
    try {
      const res = await api.readVictoryLog(path);
      setSelectedLogContent(res.content);
      setLogAnalysis(res.analysis);
    } catch (e) {
      showToast(`Could not read log file: ${e}`);
    }
  };

  const handleRefreshLogs = async () => {
    try {
      const victory_logs = await api.listLogs();
      setState((prev) => (prev ? { ...prev, victory_logs } : prev));
      if (selectedLogPath) {
        const res = await api.readVictoryLog(selectedLogPath);
        setSelectedLogContent(res.content);
        setLogAnalysis(res.analysis);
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
      if (info?.update_available) {
        setLauncherUpdate(info);
        showToast(`MiniVI Launcher v${info.latest_version} is available.`);
      } else {
        setLauncherUpdate(null);
        showToast(
          `MiniVI Launcher v${state?.launcher_version ?? ""} is up to date.`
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
      showToast(`Launcher update failed: ${e}`);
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
  const isSourceBuild = activeBuild?.source === "source";

  const pinnedTag = advisories?.recommended_minivi_tag?.trim() || null;
  const recommendedRelease =
    (pinnedTag ? releases.find((r) => r.tag_name === pinnedTag) : null) ??
    releases.find((r) => !r.prerelease && !r.warning && !advisories?.recalled_builds?.[r.tag_name]) ??
    releases.find((r) => !r.prerelease) ??
    releases[0] ??
    null;
  const hasMiniViUpdate =
    activeBuild?.source === "github" &&
    recommendedRelease != null &&
    !recommendedRelease.prerelease &&
    !recommendedRelease.warning &&
    !advisories?.recalled_builds?.[recommendedRelease.tag_name] &&
    recommendedRelease.tag_name > activeBuild.version;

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
          hasMiniViUpdate={hasMiniViUpdate}
          launcherVersion={state.launcher_version}
          launcherUpdate={launcherUpdate}
          launcherUpdateProgress={launcherUpdateProgress}
          checkingUpdate={checkingUpdate}
          onCheckSelfUpdate={handleCheckSelfUpdate}
          onInstallSelfUpdate={handleInstallSelfUpdate}
        />

        <main className="viewport">
          {activeTab === "play" && (
            <PlayView
              hardware={state.hardware}
              config={state.config}
              preflight={state.preflight}
              processStatus={state.process_status}
              preloadProgress={state.preload_progress}
              releases={releases}
              releasesLoading={releasesLoading}
              buildProgress={buildProgress}
              advisories={advisories}
              launcherVersion={state.launcher_version}
              launcherUpdate={launcherUpdate}
              launcherUpdateProgress={launcherUpdateProgress}
              onInstallSelfUpdate={handleInstallSelfUpdate}
              onLaunchPlay={handleLaunchPlay}
              onSkipWarmup={handleSkipWarmup}
              onStopProcess={handleStopProcess}
              onCaptureScreenshot={handleCaptureScreenshot}
              capturingScreenshot={capturingScreenshot}
              onSelectBuild={handleSelectBuild}
              onSelectProfile={handleSelectProfile}
              onPickTitleDir={handlePickTitleDir}
              onInstallRelease={handleInstallRelease}
              onOpenExternalUrl={(url) => api.openExternalUrl(url).catch(() => {})}
              onNavigate={setActiveTab}
            />
          )}

          {activeTab === "versions" && (
            <VersionsView
              config={state.config}
              toolchain={state.toolchain}
              processStatus={state.process_status}
              releases={releases}
              releasesLoading={releasesLoading}
              releasesError={releasesError}
              commits={commits}
              commitsLoading={commitsLoading}
              commitsError={commitsError}
              buildProgress={buildProgress}
              advisories={advisories}
              onSelectBuild={handleSelectBuild}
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
            />
          )}

          {activeTab === "files" && (
            <SetupView
              hardware={state.hardware}
              config={state.config}
              preflight={state.preflight}
              saveFolders={state.save_folders}
              defaultCacheDir={state.default_cache_dir}
              defaultDataDir={state.default_data_dir}
              processStatus={state.process_status}
              preloadProgress={state.preload_progress}
              sessionLogs={state.session_logs}
              onPickTitleDir={handlePickTitleDir}
              onPickTitleExe={handlePickTitleExe}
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
              onPickDataDir={async () => {
                const picked = await api.pickFolder(
                  "Select Saves / Data Folder (VICTORY_DATA_DIR)"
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
              onUpdateSettings={async (next) => {
                await handleUpdateSettings(next);
                const save_folders = await api.listSaveFolders().catch(() => null);
                if (save_folders) {
                  setState((prev) => (prev ? { ...prev, save_folders } : prev));
                }
              }}
              onRefreshAll={async () => {
                const [preflight, save_folders] = await Promise.all([
                  api.refreshPreflight(),
                  api.listSaveFolders().catch(() => null),
                ]);
                setState((prev) =>
                  prev
                    ? {
                        ...prev,
                        preflight,
                        save_folders: save_folders ?? prev.save_folders,
                      }
                    : prev
                );
                showToast("Files and runtime checks updated.");
              }}
              onRunHelper={handleRunHelper}
              onSkipWarmup={handleSkipWarmup}
              onStopProcess={handleStopProcess}
            />
          )}

          {activeTab === "settings" && (
            <SettingsView
              hardware={state.hardware}
              settings={state.config.launch_settings}
              profiles={state.config.profiles}
              activeProfileId={state.config.active_profile_id}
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
              onUpdateSettings={handleUpdateSettings}
              onSelectProfile={handleSelectProfile}
              onCreateProfile={handleCreateProfile}
              onDeleteProfile={handleDeleteProfile}
              onResetRecommended={handleResetRecommended}
              onCopyCommand={(cmd) => {
                navigator.clipboard.writeText(cmd).catch(() => {});
                showToast("CLI command copied.");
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
              reportPreview={reportPreview}
              screenshots={screenshots}
              isGameRunning={state.process_status.phase === "running"}
              capturingScreenshot={capturingScreenshot}
              customRedactions={state.config.custom_redactions}
              reportEndpointUrl={state.config.report_endpoint_url}
              sendingReport={sendingReport}
              onSelectLogSource={handleSelectLogSource}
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
              onExportZip={handleExportZip}
              onCopySummary={handleCopySummary}
              onSubmitGithubIssue={handleSubmitGithubIssue}
              onOpenLogsFolder={() => api.openVictoryLogsFolder().catch(() => {})}
              onUpdateCustomRedactions={async (terms) => {
                const config = await api.setCustomRedactions(terms);
                setState((prev) => (prev ? { ...prev, config } : prev));
                refreshReportPreview();
              }}
            />
          )}
        </main>
      </div>

      {/* Native Bottom Hardware & Status Bar */}
      <footer className="statusbar mono">
        <div className="statusbar-group">
          <span className="statusbar-item">
            <span className={`dot ${state.preflight.ready_to_play ? "ok" : "warn"}`} />
            <span>{state.hardware.gpu.name}</span>
          </span>
          <span>{state.hardware.gpu.vram_gb_label} VRAM</span>
          <span>
            {state.hardware.system_ram_gb_label} RAM · {state.hardware.cpu_logical_cores}T
          </span>
          <span>{state.hardware.os_name}</span>
        </div>
        <div className="statusbar-group">
          {isSourceBuild ? (
            <span className="statusbar-item">
              <span className={`dot ${state.toolchain.ready_to_build ? "ok" : "warn"}`} />
              <span>
                {state.toolchain.ready_to_build
                  ? `Toolchain: ${state.toolchain.linker_kind.toUpperCase()}`
                  : "Toolchain incomplete"}
              </span>
            </span>
          ) : activeBuild ? (
            <span className="statusbar-item">
              <span className="dot ok" />
              <span>
                {activeBuild.source === "github" ? "Release" : "Local"}: {activeBuild.version}
              </span>
            </span>
          ) : state.toolchain.ready_to_build ? (
            <span className="statusbar-item">
              <span className="dot ok" />
              <span>Toolchain: {state.toolchain.linker_kind.toUpperCase()}</span>
            </span>
          ) : null}
        </div>
      </footer>

      {toast && <div className="toast">{toast}</div>}

      {!state.config.input_mode_chosen && (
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
              MiniVI uses either <strong>Controller</strong> or <strong>Keyboard + Mouse</strong>{" "}
              mode — when Keyboard + Mouse is enabled, controllers will not respond until you switch
              back.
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
                  <Gamepad2 size={16} strokeWidth={1.5} />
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
                  <Keyboard size={16} strokeWidth={1.5} />
                  <span>Keyboard + Mouse</span>
                </span>
                <span className="modal-choice-sub">
                  Play without a controller (enables <span className="mono">VICTORY_MNK=1</span>).
                  Turn off in Settings if you plug in a controller later.
                </span>
              </button>
            </div>
            <p className="modal-footer-note">
              You can change this anytime in <strong>Settings -&gt; General -&gt; Controls</strong>{" "}
              (or toggle it in-game via the <strong>F1</strong> menu).
            </p>
          </div>
        </div>
      )}
    </div>
  );
}
