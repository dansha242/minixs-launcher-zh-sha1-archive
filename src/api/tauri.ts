import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";

import type {
  BootstrapState,
  BuildToolchainStatus,
  ConfigAndPreflight,
  LauncherConfig,
  LauncherUpdateInfo,
  LaunchSettings,
  LogAnalysis,
  LogFileSummary,
  LogReadResult,
  PreflightReport,
  ProcessLogLine,
  ProcessStatusPayload,
  ReportBundleResult,
  ReportPreview,
  SourceBuildProgress,
  SourceCommitInfo,
} from "../types/launcher";

const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

// Clean, title-neutral browser preview state (used ONLY when previewing UI outside Tauri)
const previewDefaultSettings: LaunchSettings = {
  console_profile: "series-x",
  resolution: "1440",
  series_s_res: "720",
  upscaler: "dlss",
  dlss_mode: "quality",
  frame_gen: "off",
  frame_gen_type: "auto",
  frame_gen_ready: false,
  ray_tracing: false,
  fullscreen: false,
  stats_overlay: true,
  fps_limit: 1000,
  preload_before_launch: false,
  dred_mode: "light",
  log_level: "info",
  gpu_adapter: null,
  skip_intro: true,
  mouse_keyboard: false,
  env_prefix: "auto",
  extra_vars: [
    { key: "VICTORY_SLOT_EVICT", value: "1", enabled: true },
    { key: "VICTORY_PIPELINE_BOOK", value: "1", enabled: true },
  ],
};

let previewState: BootstrapState = {
  launcher_version: "0.1.0",
  victory_home_path: "%LOCALAPPDATA%\\minivi",
  hardware: {
    gpu: {
      name: "NVIDIA GeForce RTX 4060 Ti",
      vendor: "nvidia",
      vendor_id: 0x10de,
      device_id: 0x2805,
      vram_mb: 16303,
      vram_gb_label: "16 GB",
      shared_memory_mb: 16345,
      vram_tier: "high16_gb_plus",
      supports_dlss: true,
      supports_dlss_fg: true,
      older_rtx: false,
    },
    all_gpus: [
      {
        name: "NVIDIA GeForce RTX 4060 Ti",
        vendor: "nvidia",
        vendor_id: 0x10de,
        device_id: 0x2805,
        vram_mb: 16303,
        vram_gb_label: "16 GB",
        shared_memory_mb: 16345,
        vram_tier: "high16_gb_plus",
        supports_dlss: true,
        supports_dlss_fg: true,
        older_rtx: false,
      },
    ],
    system_ram_mb: 32690,
    system_ram_gb_label: "32 GB",
    os_name: "Windows 11 (Build 26100)",
    os_build: 26100,
    is_windows_10: false,
    cpu_logical_cores: 16,
  },
  recommendation: {
    settings: previewDefaultSettings,
    headline: "Recommended for NVIDIA GeForce RTX 4060 Ti (16 GB, 16 GB+ tier)",
    notes: [
      "16 GB+ VRAM tier detected: Series X at native 1440p with unrestricted texture pools (no 8 GB compromises).",
      "RTX 40/50 card detected: native NVIDIA DLSS Frame Generation is available when enabled.",
      "Plenty of VRAM headroom available if you want to try 4K output, Frame Generation, or Ray Tracing.",
    ],
  },
  config: {
    title_dir: "D:\\TitleDump",
    active_build_id: "src-a4c91e2-release",
    builds: [
      {
        id: "src-a4c91e2-release",
        name: "Built from source (a4c91e2 · release)",
        version: "git-a4c91e2",
        exe_path: "%LOCALAPPDATA%\\minivi-launcher\\builds\\src-a4c91e2-release\\minivi.exe",
        source: "source",
        sha256: "8f3c91a4b2e07718a902d11f4c76e83a91c0412be37490d11c48ab72f9e0134c",
        installed_at: "2026-12-01T12:00:00Z",
      },
      {
        id: "src-a4c91e2-diag",
        name: "Built from source (a4c91e2 · diag)",
        version: "git-a4c91e2-diag",
        exe_path: "%LOCALAPPDATA%\\minivi-launcher\\builds\\src-a4c91e2-diag\\minivi.exe",
        source: "source",
        sha256: "2b9104d7e81f2a4c6013b98e12d45a79c3f18e02a4b67c8910de2345f6789abc",
        installed_at: "2026-12-01T11:30:00Z",
      },
    ],
    launch_settings: previewDefaultSettings,
    active_profile_id: "default",
    profiles: [
      {
        id: "default",
        name: "Auto-Detected Default",
        description: "Series X · 1440p Native · DLSS Quality",
        settings: previewDefaultSettings,
      },
      {
        id: "rt-bench",
        name: "RT + Frame Gen Test",
        description: "Series X · 1440p · Ray Tracing On · FG 2x",
        settings: {
          ...previewDefaultSettings,
          ray_tracing: true,
          frame_gen: "2x",
          dred_mode: "full",
        },
      },
      {
        id: "low-vram-debug",
        name: "8 GB Compat Stress",
        description: "Series S · 720p · Debug Logging",
        settings: {
          ...previewDefaultSettings,
          console_profile: "series-s",
          dlss_mode: "balanced",
          log_level: "debug",
        },
      },
    ],
    auto_settings_applied: true,
    theme: "dark",
    custom_redactions: [],
  },
  preflight: {
    ready_to_play: true,
    title_dir_valid: true,
    build_valid: true,
    victory_home_exists: true,
    mod_proxy_dlls: [],
    items: [
      {
        id: "title_dir",
        label: "Title Folder",
        status: "ok",
        summary: "Found game_scarlett_master.exe (read-only verified)",
        detail: "Your title files are never copied or modified by the launcher.",
        helper_action: null,
      },
      {
        id: "victory_build",
        label: "MiniVI Runtime Build",
        status: "ok",
        summary: "Active build is ready (minivi.exe)",
        detail: "Supports both minivi.exe and victory.exe naming seamlessly.",
        helper_action: null,
      },
      {
        id: "d3d12_sdk",
        label: "D3D12 Agility SDK",
        status: "optional",
        summary: "Using Windows 11 built-in Direct3D 12 runtime",
        detail: "Optional on Windows 11; install only if you see a shader model or D3D12 runtime error.",
        helper_action: "get-d3d12",
      },
      {
        id: "dlss_sdk",
        label: "NVIDIA DLSS & Frame Gen SDK",
        status: "ok",
        summary: "Installed (sl.interposer.dll verified)",
        detail: "DLSS upscaling and NVIDIA Frame Generation (RTX 40/50) are ready.",
        helper_action: "get-dlss",
      },
      {
        id: "fsr_sdk",
        label: "AMD FSR 3 Frame Generation",
        status: "optional",
        summary: "Not installed (optional)",
        detail: "Downloads AMD FidelityFX (~30 MB) for 2x frame generation on GPUs without native DLSS FG.",
        helper_action: "get-fsr",
      },
      {
        id: "shader_preload",
        label: "Shader & Pipeline Cache",
        status: "ok",
        summary: "Shader / pipeline cache detected",
        detail: "Preloading translates shaders and warms pipelines upfront to eliminate in-game stutter.",
        helper_action: "preload",
      },
    ],
  },
  toolchain: {
    git_available: true,
    git_version: "git version 2.45.2.windows.1",
    cargo_available: true,
    cargo_version: "cargo 1.98.1",
    linker_kind: "msvc",
    linker_detail: "Visual Studio MSVC Build Tools ready",
    ready_to_build: true,
    source_cloned: true,
    local_head_sha: "a4c91e2",
    detected_binary_target: "minivi",
  },
  process_status: {
    phase: "idle",
    task_label: "Ready",
    exit_code: null,
    message: "Ready to launch",
  },
  session_logs: [
    {
      timestamp: "14:20:01",
      stream: "launcher",
      text: "[launcher] Starting MiniVI (git-a4c91e2): play <TITLE_DIR>\\game_scarlett_master.exe --res 1440 --dlss quality --fg-type auto --fps 1000",
    },
    {
      timestamp: "14:20:02",
      stream: "stdout",
      text: "[info] Adapter: NVIDIA GeForce RTX 4060 Ti (16303 MiB dedicated VRAM)",
    },
    {
      timestamp: "14:20:02",
      stream: "stdout",
      text: "[info] Streamline DLSS initialized (mode=quality, preset=auto)",
    },
    {
      timestamp: "14:20:05",
      stream: "stdout",
      text: "[info] Pipeline cache warm hit: 1482/1482 pipelines ready",
    },
    {
      timestamp: "14:20:14",
      stream: "stdout",
      text: "[perf] Scene steady: 68.4 fps (14.6 ms) | VRAM 9120 / 15488 MiB",
    },
    {
      timestamp: "14:20:28",
      stream: "stdout",
      text: "[perf] Scene steady: 72.1 fps (13.9 ms) | VRAM 9340 / 15488 MiB",
    },
    {
      timestamp: "14:20:41",
      stream: "launcher",
      text: "[launcher] MiniVI (git-a4c91e2) finished cleanly.",
    },
  ],
  victory_logs: [
    {
      name: "minivi-play-20261201-142001-4812.log",
      path: "mock://latest.log",
      size_bytes: 48120,
      modified_epoch_secs: 1796134801,
    },
    {
      name: "victory-nvidia-play-20261130-210412-9012.log",
      path: "mock://older.log",
      size_bytes: 31200,
      modified_epoch_secs: 1796072652,
    },
  ],
};

const previewCommits: SourceCommitInfo[] = [
  {
    sha: "a4c91e2f801348c9d0238a4b211e4091b220c11a",
    short_sha: "a4c91e2",
    message: "Align runtime binary and cache discovery with MiniVI naming",
    author: "Androtim",
    date: "2026-12-01T13:40:00Z",
    html_url: "https://github.com/Androtim/MiniVI",
  },
  {
    sha: "91d04f1a2230c849f8102a74be913c22e0109ab2",
    short_sha: "91d04f1",
    message: "Improve 8 GB VRAM headroom guards and slot eviction stability",
    author: "Androtim",
    date: "2026-11-30T22:15:00Z",
    html_url: "https://github.com/Androtim/MiniVI",
  },
  {
    sha: "7c318e0911f2a4b009c823e1749d20a1b884cd10",
    short_sha: "7c318e0",
    message: "Add D3D12 Agility SDK auto-version matching and SM 6.6 preflight",
    author: "Androtim",
    date: "2026-11-29T19:05:00Z",
    html_url: "https://github.com/Androtim/MiniVI",
  },
];

const previewSummary = `## MiniVI Run / Bug Report

### Hardware
- **GPU:** NVIDIA GeForce RTX 4060 Ti (16 GB, 16 GB+ tier)
- **System RAM:** 32 GB (16 logical cores)
- **OS:** Windows 11 (Build 26100)
- **Build:** git-a4c91e2 (\`source\` / SHA-256 \`8f3c91a4b2e0\`)

### Launcher Settings
- **Console Profile:** \`series-x\`
- **Resolution Preset:** \`1440\`
- **Upscaler:** \`dlss\` (DLSS mode: \`quality\`)
- **Frame Generation:** \`off\` (backend: \`auto\`)
- **Ray Tracing:** \`Off\` | **Fullscreen:** \`Off\` | **F3 Overlay:** \`On\` | **FPS Cap:** \`Uncapped\`
- **Debug Diagnostics:** DRED \`light\` | Log Level \`info\` | Adapter \`auto\`

### Run Summary & Diagnostics
- **Detected Performance:** 70.3 FPS avg (min 68.4 / max 72.1)
- **Log Counters:** 0 error line(s), 0 warning line(s)
- **Automatic Findings:** No known fatal patterns detected.`;

export const api = {
  getBootstrapState: async (): Promise<BootstrapState> =>
    isTauri() ? invoke<BootstrapState>("get_bootstrap_state") : structuredClone(previewState),

  checkSelfUpdate: async (): Promise<LauncherUpdateInfo | null> =>
    isTauri() ? invoke<LauncherUpdateInfo | null>("check_self_update") : null,

  refreshPreflight: async (): Promise<PreflightReport> =>
    isTauri() ? invoke<PreflightReport>("refresh_preflight") : previewState.preflight,

  getToolchainStatus: async (): Promise<BuildToolchainStatus> =>
    isTauri() ? invoke<BuildToolchainStatus>("get_toolchain_status") : previewState.toolchain,

  setTitleDir: async (dir: string): Promise<ConfigAndPreflight> =>
    isTauri()
      ? invoke<ConfigAndPreflight>("set_title_dir", { dir })
      : {
          config: { ...previewState.config, title_dir: dir },
          preflight: previewState.preflight,
        },

  saveLaunchSettings: async (settings: LaunchSettings): Promise<LauncherConfig> => {
    if (isTauri()) return invoke<LauncherConfig>("save_launch_settings", { settings });
    previewState.config.launch_settings = settings;
    previewState.config.profiles = previewState.config.profiles.map((p) =>
      p.id === previewState.config.active_profile_id ? { ...p, settings } : p
    );
    return structuredClone(previewState.config);
  },

  selectProfile: async (profileId: string): Promise<LauncherConfig> => {
    if (isTauri()) return invoke<LauncherConfig>("select_profile", { profileId });
    const found = previewState.config.profiles.find((p) => p.id === profileId);
    if (found) {
      previewState.config.active_profile_id = found.id;
      previewState.config.launch_settings = structuredClone(found.settings);
    }
    return structuredClone(previewState.config);
  },

  createProfile: async (name: string, description: string): Promise<LauncherConfig> => {
    if (isTauri()) return invoke<LauncherConfig>("create_profile", { name, description });
    const id = `profile-${Date.now()}`;
    previewState.config.profiles.push({
      id,
      name,
      description,
      settings: structuredClone(previewState.config.launch_settings),
    });
    previewState.config.active_profile_id = id;
    return structuredClone(previewState.config);
  },

  deleteProfile: async (profileId: string): Promise<LauncherConfig> => {
    if (isTauri()) return invoke<LauncherConfig>("delete_profile", { profileId });
    previewState.config.profiles = previewState.config.profiles.filter((p) => p.id !== profileId);
    previewState.config.active_profile_id = previewState.config.profiles[0]?.id ?? "default";
    return structuredClone(previewState.config);
  },

  resetToRecommended: async (): Promise<LauncherConfig> => {
    if (isTauri()) return invoke<LauncherConfig>("reset_to_recommended");
    previewState.config.launch_settings = structuredClone(previewState.recommendation.settings);
    return structuredClone(previewState.config);
  },

  setTheme: async (theme: "dark" | "light"): Promise<LauncherConfig> => {
    if (isTauri()) return invoke<LauncherConfig>("set_theme", { theme });
    previewState.config.theme = theme;
    return structuredClone(previewState.config);
  },

  setCustomRedactions: async (terms: string[]): Promise<LauncherConfig> => {
    if (isTauri()) return invoke<LauncherConfig>("set_custom_redactions", { terms });
    previewState.config.custom_redactions = terms;
    return structuredClone(previewState.config);
  },

  fetchSourceCommits: async (): Promise<SourceCommitInfo[]> =>
    isTauri() ? invoke<SourceCommitInfo[]>("fetch_source_commits") : previewCommits,

  buildFromSource: async (profile: "release" | "diag"): Promise<ConfigAndPreflight> =>
    isTauri()
      ? invoke<ConfigAndPreflight>("build_from_source", { profile })
      : { config: previewState.config, preflight: previewState.preflight },

  addLocalBuild: async (exePath: string, label?: string): Promise<ConfigAndPreflight> =>
    isTauri()
      ? invoke<ConfigAndPreflight>("add_local_build", { exePath, label: label ?? null })
      : { config: previewState.config, preflight: previewState.preflight },

  selectActiveBuild: async (buildId: string): Promise<ConfigAndPreflight> => {
    if (isTauri()) return invoke<ConfigAndPreflight>("select_active_build", { buildId });
    previewState.config.active_build_id = buildId;
    return { config: structuredClone(previewState.config), preflight: previewState.preflight };
  },

  removeBuild: async (buildId: string): Promise<ConfigAndPreflight> =>
    isTauri()
      ? invoke<ConfigAndPreflight>("remove_build", { buildId })
      : { config: previewState.config, preflight: previewState.preflight },

  launchPlay: async (): Promise<void> =>
    isTauri() ? invoke<void>("launch_play") : Promise.resolve(),

  runHelper: async (action: string): Promise<void> =>
    isTauri() ? invoke<void>("run_helper", { action }) : Promise.resolve(),

  stopProcess: async (): Promise<void> =>
    isTauri() ? invoke<void>("stop_process") : Promise.resolve(),

  clearSessionLogs: async (): Promise<void> =>
    isTauri() ? invoke<void>("clear_session_logs") : Promise.resolve(),

  listLogs: async (): Promise<LogFileSummary[]> =>
    isTauri() ? invoke<LogFileSummary[]>("list_logs") : previewState.victory_logs,

  readVictoryLog: async (path: string): Promise<LogReadResult> =>
    isTauri()
      ? invoke<LogReadResult>("read_victory_log", { path })
      : {
          content: previewState.session_logs.map((l) => `${l.timestamp} ${l.text}`).join("\n"),
          analysis: {
            diagnostics: [],
            detected_fps_avg: 70.3,
            detected_fps_min: 68.4,
            detected_fps_max: 72.1,
            error_count: 0,
            warning_count: 0,
          },
        },

  analyzeCurrentLogs: async (logText: string): Promise<LogAnalysis> =>
    isTauri()
      ? invoke<LogAnalysis>("analyze_current_logs", { logText })
      : {
          diagnostics: [],
          detected_fps_avg: 70.3,
          detected_fps_min: 68.4,
          detected_fps_max: 72.1,
          error_count: 0,
          warning_count: 0,
        },

  getReportPreview: async (): Promise<ReportPreview> =>
    isTauri()
      ? invoke<ReportPreview>("get_report_preview")
      : {
          markdown_summary: previewSummary,
          github_issue_url: "https://github.com/Androtim/MiniVI/issues/new",
        },

  exportReportBundle: async (): Promise<ReportBundleResult> =>
    isTauri()
      ? invoke<ReportBundleResult>("export_report_bundle")
      : {
          zip_path: "%LOCALAPPDATA%\\minivi-launcher\\reports\\minivi-report-preview.zip",
          included_files: ["summary.md", "hardware.json", "settings.json", "launcher-session.log"],
          markdown_summary: previewSummary,
          github_issue_url: "https://github.com/Androtim/MiniVI/issues/new",
        },

  openVictoryLogsFolder: async (): Promise<void> =>
    isTauri() ? invoke<void>("open_victory_logs_folder") : Promise.resolve(),

  pickFolder: async (title: string): Promise<string | null> => {
    if (!isTauri()) return null;
    const selected = await openDialog({ directory: true, multiple: false, title });
    return typeof selected === "string" ? selected : null;
  },

  pickBuildExe: async (): Promise<string | null> => {
    if (!isTauri()) return null;
    const selected = await openDialog({
      directory: false,
      multiple: false,
      title: "Select local minivi.exe / victory.exe (or test stub)",
      filters: [{ name: "Executable or Script", extensions: ["exe", "bat", "cmd"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  openExternalUrl: async (url: string): Promise<void> => {
    if (isTauri()) {
      await openUrl(url);
    } else {
      window.open(url, "_blank", "noopener,noreferrer");
    }
  },

  onProcessLog: async (cb: (line: ProcessLogLine) => void): Promise<UnlistenFn> =>
    isTauri() ? listen<ProcessLogLine>("process-log", (e) => cb(e.payload)) : () => {},

  onProcessStatus: async (cb: (status: ProcessStatusPayload) => void): Promise<UnlistenFn> =>
    isTauri() ? listen<ProcessStatusPayload>("process-status", (e) => cb(e.payload)) : () => {},

  onSourceBuildProgress: async (cb: (ev: SourceBuildProgress) => void): Promise<UnlistenFn> =>
    isTauri()
      ? listen<SourceBuildProgress>("source-build-progress", (e) => cb(e.payload))
      : () => {},
};
