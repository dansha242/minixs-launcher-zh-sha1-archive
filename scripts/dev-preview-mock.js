// Dev-only browser preview shim (activated strictly via ?preview=1 during `vite` dev server).
// Never bundled into production Tauri builds.
(function () {
  if (typeof window === "undefined") return;
  if ("__TAURI_INTERNALS__" in window) return;
  if (!window.location.search.includes("preview=1")) return;

  const baseSettings = {
    console_profile: "series-x",
    resolution: "1440",
    series_s_res: "720",
    upscaler: "dlss",
    dlss_mode: "quality",
    frame_gen: "off",
    frame_gen_type: "auto",
    frame_gen_ready: false,
    ray_tracing: false,
    fullscreen: true,
    stats_overlay: false,
    fps_limit: 144,
    preload_before_launch: false,
    auto_preload_first_run: true,
    dred_mode: "off",
    log_level: "info",
    gpu_adapter: null,
    skip_intro: false,
    mouse_keyboard: false,
    cache_dir: null,
    data_dir: null,
    env_prefix: "auto",
    extra_vars: [],
  };

  const portWatchSettings = {
    ...baseSettings,
    console_profile: "series-x",
    resolution: "4k",
    upscaler: "dlss",
    dlss_mode: "quality",
    frame_gen: "off",
    fullscreen: true,
    stats_overlay: true,
    fps_limit: 1000,
    dred_mode: "off",
  };

  let config = {
    title_dir: "D:\\Titles\\SampleTitle",
    title_exe: "D:\\Titles\\SampleTitle\\Title.exe",
    active_build_id: "b1",
    builds: [
      {
        id: "b1",
        name: "MiniVI v2026.12.02.09",
        version: "v2026.12.02.09",
        exe_path: "C:\\Users\\Tester\\AppData\\Local\\MiniVI-Launcher\\builds\\v2026.12.02.09\\MiniVI.exe",
        source: "github",
        sha256: "a1b2c3d4e5f67890abcdef1234567890abcdef1234567890abcdef1234567890",
        installed_at: "2026-12-02",
      },
      {
        id: "b2",
        name: "MiniVI v2026.12.02.12",
        version: "v2026.12.02.12",
        exe_path: "C:\\Users\\Tester\\AppData\\Local\\MiniVI-Launcher\\builds\\v2026.12.02.12\\MiniVI.exe",
        source: "github",
        sha256: "cccb2a951b667890abcdef1234567890abcdef1234567890abcdef1234567890",
        installed_at: "2026-12-02",
      },
    ],
    launch_settings: { ...baseSettings },
    active_profile_id: "default",
    profiles: [
      {
        id: "default",
        name: "Auto-Detected Default",
        description: "Tuned automatically for your GPU and VRAM tier.",
        settings: { ...baseSettings },
      },
      {
        id: "portwatch-lab",
        name: "PortWatch Lab Report",
        description: "Exact PortWatch Lab test specs.",
        settings: { ...portWatchSettings },
      },
    ],
    auto_settings_applied: true,
    input_mode_chosen: true,
    theme: "dark",
    auto_update_launcher: false,
    auto_send_reports: false,
    report_endpoint_url: null,
    release_feed_url: null,
    warmed_build_shas: [],
    custom_redactions: [],
  };

  const preflight = {
    ready_to_play: true,
    title_dir_valid: true,
    build_valid: true,
    mod_proxy_dlls: [],
    items: [
      {
        id: "title",
        label: "Title Executable",
        status: "ok",
        summary: "Title.exe verified (read-only)",
        detail: "Detected via MicrosoftGame.config",
        helper_action: null,
      },
      {
        id: "build",
        label: "MiniVI.exe Build",
        status: "ok",
        summary: "MiniVI v2026.12.02.09",
        detail: "SHA-256 verified",
        helper_action: null,
      },
      {
        id: "d3d12",
        label: "D3D12 Agility SDK",
        status: "optional",
        summary: "Windows 11 inbox runtime active",
        detail: "Optional on Windows 11",
        helper_action: "get-d3d12",
      },
      {
        id: "dlss",
        label: "NVIDIA DLSS & Frame Gen SDK",
        status: "ok",
        summary: "Installed",
        detail: "nvngx_dlss.dll verified",
        helper_action: "get-dlss",
      },
      {
        id: "cache",
        label: "Shader & Pipeline Cache",
        status: "ok",
        summary: "Warm cache ready",
        detail: "2,418 translated shaders",
        helper_action: "preload",
      },
    ],
  };

  const hardware = {
    gpu: {
      name: "NVIDIA GeForce RTX 4070 SUPER",
      vendor: "nvidia",
      vendor_id: 0x10de,
      device_id: 0x2783,
      vram_mb: 12288,
      vram_gb_label: "12 GB",
      shared_memory_mb: 16384,
      vram_tier: "mid10_to12_gb",
      supports_dlss: true,
      supports_dlss_fg: true,
      older_rtx: false,
    },
    all_gpus: [
      {
        name: "NVIDIA GeForce RTX 4070 SUPER",
        vendor: "nvidia",
        vendor_id: 0x10de,
        device_id: 0x2783,
        vram_mb: 12288,
        vram_gb_label: "12 GB",
        shared_memory_mb: 16384,
        vram_tier: "mid10_to12_gb",
        supports_dlss: true,
        supports_dlss_fg: true,
        older_rtx: false,
      },
    ],
    system_ram_mb: 32768,
    system_ram_gb_label: "32 GB",
    cpu_logical_cores: 16,
    os_name: "Windows 11 (Build 26100)",
    os_build: 26100,
    is_windows_10: false,
  };

  const bootstrap = {
    launcher_version: "0.1.22",
    hardware,
    recommendation: {
      settings: { ...baseSettings },
      headline: "Recommended for NVIDIA GeForce RTX 4070 SUPER (12 GB, 10-12 GB tier)",
      notes: [],
    },
    config,
    preflight,
    toolchain: {
      git_available: true,
      cargo_available: true,
      linker_kind: "msvc",
      ready_to_build: true,
      source_cloned: false,
      source_dir: "",
    },
    process_status: {
      phase: "idle",
      task_label: "Ready",
      exit_code: null,
      message: "Ready",
    },
    preload_progress: null,
    session_logs: [
      {
        timestamp: "03:20:01",
        stream: "launcher",
        text: "[launcher] Starting Play: play <TITLE_EXE> --res 1440 --dlss quality --fps 144",
      },
      {
        timestamp: "03:20:04",
        stream: "stdout",
        text: "adapter: NVIDIA GeForce RTX 4070 SUPER (dedicated_mb=12012 budget_mb=11240)",
      },
      {
        timestamp: "03:20:19",
        stream: "stdout",
        text: "frame window: 94.6 fps (preparing 4.1ms, gpu 8.4ms, copyback 0.3ms, 1420 draws)",
      },
      {
        timestamp: "03:20:34",
        stream: "stdout",
        text: "frame window: 98.2 fps (preparing 3.9ms, gpu 8.1ms, copyback 0.3ms, 1510 draws)",
      },
    ],
    victory_logs: [
      {
        name: "minivi-play-20261203.log",
        path: "C:\\logs\\minivi-play-20261203.log",
        size_bytes: 48120,
        modified_epoch_secs: 1796256000,
      },
    ],
    save_folders: [
      {
        label: "Default Saves (data)",
        name: "data",
        path: "C:\\Users\\Tester\\AppData\\Local\\victory\\data",
        exists: true,
        modified_epoch_secs: 1796255000,
        file_count: 14,
        is_default: true,
      },
    ],
    default_cache_dir: "%LOCALAPPDATA%\\victory\\cache",
    default_data_dir: "%LOCALAPPDATA%\\victory\\data",
    initial_tab: "play",
  };

  let cbSeq = 1;
  window.__TAURI_INTERNALS__ = {
    metadata: {
      currentWindow: { label: "main" },
      currentWebview: { label: "main" },
    },
    transformCallback: function () {
      return cbSeq++;
    },
    unregisterCallback: function () {},
    invoke: async function (cmd, args) {
      if (cmd.startsWith("plugin:event|")) return 1;
      switch (cmd) {
        case "get_bootstrap_state":
          return structuredClone(bootstrap);
        case "fetch_releases":
          return [
            {
              tag_name: "v2026.12.02.12",
              name: "MiniVI v2026.12.02.12",
              published_at: "2026-12-02T20:00:00Z",
              html_url: "https://github.com/Androtim/MiniVI/releases/tag/v2026.12.02.12",
              body: "Pre-release build with experimental memory sweep.",
              prerelease: true,
              warning:
                "HOLD OFF: P0 memory-leak regression after ~3 min on 8 GB / 32 GB rigs. Stay on v2026.12.02.09.",
              exe_asset: {
                name: "MiniVI.exe",
                download_url: "https://example.invalid/MiniVI.exe",
                size_bytes: 12480000,
                sha256_hint: "cccb2a951b66",
              },
              sha256_asset: {
                name: "MiniVI.exe.sha256",
                download_url: "https://example.invalid/MiniVI.exe.sha256",
                size_bytes: 76,
                sha256_hint: null,
              },
            },
            {
              tag_name: "v2026.12.02.09",
              name: "MiniVI v2026.12.02.09",
              published_at: "2026-12-02T14:00:00Z",
              html_url: "https://github.com/Androtim/MiniVI/releases/tag/v2026.12.02.09",
              body: "### Highlights\n- Coalesced wave shader ops across clustered draw passes for steadier 1% lows.\n- Improved D3D12 shader pipeline library packing and cold-cache warmup speed.\n- Added native full-resolution `F12` backbuffer screenshot support into `%LOCALAPPDATA%\\victory\\screenshots`.\n\n### Recommended Usage\nUse **[MiniVI Launcher](https://github.com/Androtim/MiniVI-Launcher)** for GPU-aware defaults and one-click updates, or run from CLI:\n```powershell\nMiniVI.exe play <TITLE_EXE> --res 1440 --dlss quality\n```",
              prerelease: false,
              warning: null,
              exe_asset: {
                name: "MiniVI.exe",
                download_url: "https://example.invalid/MiniVI.exe",
                size_bytes: 12450000,
                sha256_hint: "a1b2c3d4e5f6",
              },
              sha256_asset: {
                name: "MiniVI.exe.sha256",
                download_url: "https://example.invalid/MiniVI.exe.sha256",
                size_bytes: 76,
                sha256_hint: null,
              },
            },
          ];
        case "fetch_source_commits":
          return [
            {
              sha: "762b1e2a",
              short_sha: "762b1e2",
              message: "perf(shader): coalesce wave ops across draw clusters",
              author: "Androtim",
              date: "2026-12-02T18:00:00Z",
              html_url: "https://github.com/Androtim/MiniVI",
            },
          ];
        case "fetch_advisories":
          return {
            global_banner: null,
            recommended_minivi_tag: null,
            recalled_builds: {},
            recalled_shas: {},
            launcher_warnings: {},
          };
        case "check_self_update":
          return null;
        case "list_session_screenshots":
          return [];
        case "analyze_current_logs":
          return {
            error_count: 0,
            warning_count: 0,
            detected_fps_median: 96.4,
            detected_fps_min: 94.6,
            detected_fps_max: 98.2,
            fps_window_count: 2,
            peak_vram_mb: 7420,
            vram_budget_mb: 11240,
            median_preparing_ms: 4.0,
            median_gpu_ms: 8.3,
            median_copyback_ms: 0.3,
            diagnostics: [],
          };
        case "get_report_preview":
          return {
            markdown_summary: "# MiniVI Session Report\n- GPU: RTX 4070 SUPER (12 GB)\n- Median FPS: 96.4",
            sanitized_json_preview: JSON.stringify({ fps_median: 96.4, peak_vram_mb: 7420 }, null, 2),
            github_issue_url: "https://github.com/Androtim/MiniVI/issues/new",
            report_endpoint: null,
          };
        case "select_active_build":
          config = { ...config, active_build_id: args.buildId };
          return { config: structuredClone(config), preflight };
        case "select_profile": {
          const found = config.profiles.find((p) => p.id === args.profileId);
          if (found) {
            config = {
              ...config,
              active_profile_id: found.id,
              launch_settings: { ...found.settings },
            };
          }
          return structuredClone(config);
        }
        case "save_launch_settings":
          config = { ...config, launch_settings: { ...args.settings } };
          return structuredClone(config);
        case "set_theme":
          config = { ...config, theme: args.theme };
          return structuredClone(config);
        case "list_save_folders":
          return bootstrap.save_folders;
        default:
          return null;
      }
    },
  };
})();
