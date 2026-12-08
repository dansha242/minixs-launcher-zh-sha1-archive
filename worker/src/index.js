import { DASHBOARD_HTML, LOGIN_HTML, ICON_SVG, MANIFEST_JSON } from "./dashboard.js";

const UUID_V4_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const ALLOWED_EVENTS = new Set(["app_open", "game_launch", "game_exit", "heartbeat"]);
const ONLINE_WINDOW_SECS = 300;
const ALLOWED_MODES = new Set(["presence", "telemetry"]);
const ALLOWED_RT = new Set(["off", "hw", "sw"]);
const ALLOWED_CONSOLES = new Set(["series-x", "series-s"]);
const ALLOWED_PRESETS = new Set(["portwatch-normal", "portwatch-rt", "custom"]);
const ALLOWED_PERF_SOURCES = new Set(["presentmon", "log", "none"]);
const PATH_LIKE_RE = /(?:[a-z]:\\|\\\\|\/(?:users|home)\/|@)/i;
const RETENTION_DAYS = 90;
const LOG_RETENTION_DAYS = 14;
const MAX_LOG_CHARS = 200000;
const MAX_LOGS_PER_INSTALL_DAY = 15;
const MAX_LOGS_PER_TESTER_DAY = 50;
// Excludes menu/loading-screen-only runs (typically <3 GB VRAM or >120 fps) from gameplay averages.
const RIG_TIER_SQL = "CASE WHEN vram_gb IS NULL THEN 'unknown' WHEN vram_gb <= 6 THEN 'vram6' WHEN vram_gb <= 9 AND COALESCE(ram_gb, 0) > 0 AND ram_gb <= 20 THEN 'vram8_ram16' WHEN vram_gb <= 9 THEN 'vram8_ram32' WHEN vram_gb <= 14 THEN 'vram12' WHEN vram_gb <= 20 THEN 'vram16' ELSE 'vram24' END";
const IN_WORLD_SQL = "duration_secs >= 60 AND peak_vram_mb >= 4000 AND avg_fps IS NOT NULL AND avg_fps >= 1.0 AND ((COALESCE(fg_mode, 'off') = 'off' AND avg_fps <= 42) OR (COALESCE(fg_mode, 'off') != 'off' AND avg_fps <= 85))";
const IS_CRASH_SQL = "(COALESCE(crash_sig,'') != 'exit_code:75' AND (crash_kind IS NOT NULL OR crash_sig IS NOT NULL OR COALESCE(dred_count,0)>0 OR COALESCE(device_removed_count,0)>0 OR COALESCE(fatal_error_count,0)>0 OR COALESCE(exit_status,'clean') NOT IN ('clean','killed','stopped')))";
const IS_CLEAN_SQL = "(NOT " + IS_CRASH_SQL + ")";

function cleanString(val, maxLen) {
  if (typeof val !== "string") return null;
  const trimmed = val.trim();
  if (!trimmed || trimmed.length > maxLen) return null;
  if (PATH_LIKE_RE.test(trimmed)) return null;
  return trimmed;
}

function cleanInt(val, min, max) {
  if (typeof val !== "number" || !Number.isFinite(val)) return null;
  const n = Math.round(val);
  if (n < min || n > max) return null;
  return n;
}

function cleanFloat(val, min, max) {
  if (typeof val !== "number" || !Number.isFinite(val)) return null;
  if (val < min || val > max) return null;
  return Math.round(val * 100) / 100;
}

async function timingSafeEqualAsync(a, b) {
  const enc = new TextEncoder();
  const [ah, bh] = await Promise.all([
    crypto.subtle.digest("SHA-256", enc.encode(String(a ?? ""))),
    crypto.subtle.digest("SHA-256", enc.encode(String(b ?? ""))),
  ]);
  const ab = new Uint8Array(ah);
  const bb = new Uint8Array(bh);
  let diff = 0;
  for (let i = 0; i < ab.length; i++) diff |= ab[i] ^ bb[i];
  return diff === 0;
}

function jsonResponse(data, status = 200, extraHeaders = {}) {
  return new Response(JSON.stringify(data, null, 2), {
    status,
    headers: {
      "content-type": "application/json; charset=utf-8",
      "cache-control": "no-store",
      "x-content-type-options": "nosniff",
      ...extraHeaders,
    },
  });
}

async function readJsonWithLimit(request, maxBytes) {
  const cl = Number(request.headers.get("content-length") || 0);
  if (cl > maxBytes) return { ok: false, status: 413, error: "payload_too_large" };
  let raw;
  try {
    raw = await request.text();
  } catch {
    return { ok: false, status: 400, error: "invalid_json" };
  }
  if (new TextEncoder().encode(raw).length > maxBytes) {
    return { ok: false, status: 413, error: "payload_too_large" };
  }
  try {
    const body = JSON.parse(raw);
    if (!body || typeof body !== "object") return { ok: false, status: 400, error: "invalid_json" };
    return { ok: true, body };
  } catch {
    return { ok: false, status: 400, error: "invalid_json" };
  }
}

const ADMIN_COOKIE_NAME = "__Host-mxs_admin";
const ADMIN_COOKIE_TTL_SECS = 604800;
const ADMIN_FAIL_WINDOW_SECS = 900;
const ADMIN_MAX_FAILS = 5;
const ALLOWED_ADMIN_ORIGIN = "https://api.minixs.dev";

function adminPageHeaders(isLogin = false) {
  const csp = isLogin
    ? "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'"
    : "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'";
  return {
    "content-type": "text/html; charset=utf-8",
    "cache-control": "no-store, private",
    "content-security-policy": csp,
    "x-frame-options": "DENY",
    "x-content-type-options": "nosniff",
    "referrer-policy": "no-referrer",
    "x-robots-tag": "noindex, nofollow",
  };
}

function parseCookies(request) {
  const out = {};
  const raw = request.headers.get("cookie") || "";
  for (const part of raw.split(";")) {
    const eq = part.indexOf("=");
    if (eq <= 0) continue;
    const k = part.slice(0, eq).trim();
    const v = part.slice(eq + 1).trim();
    if (k) out[k] = v;
  }
  return out;
}

async function hmacAdminHex(secret, message) {
  const enc = new TextEncoder();
  const keyMat = await crypto.subtle.digest("SHA-256", enc.encode("mxs-admin-cookie-v1:" + secret));
  const key = await crypto.subtle.importKey("raw", keyMat, { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  const sig = await crypto.subtle.sign("HMAC", key, enc.encode(message));
  return Array.from(new Uint8Array(sig), b => b.toString(16).padStart(2, "0")).join("");
}

async function mintAdminCookieValue(secret) {
  const exp = Math.floor(Date.now() / 1000) + ADMIN_COOKIE_TTL_SECS;
  const nonceBytes = new Uint8Array(12);
  crypto.getRandomValues(nonceBytes);
  const nonce = Array.from(nonceBytes, b => b.toString(16).padStart(2, "0")).join("");
  const payload = "v1." + exp + "." + nonce;
  const sig = await hmacAdminHex(secret, payload);
  return payload + "." + sig;
}

async function verifyAdminCookie(request, secret) {
  const cookies = parseCookies(request);
  const raw = cookies[ADMIN_COOKIE_NAME];
  if (!raw || raw.length > 200) return false;
  const parts = raw.split(".");
  if (parts.length !== 4 || parts[0] !== "v1") return false;
  const exp = Number(parts[1]);
  if (!Number.isInteger(exp) || exp <= Math.floor(Date.now() / 1000)) return false;
  if (!/^[0-9a-f]{24}$/.test(parts[2]) || !/^[0-9a-f]{64}$/.test(parts[3])) return false;
  const payload = parts[0] + "." + parts[1] + "." + parts[2];
  const expected = await hmacAdminHex(secret, payload);
  return timingSafeEqualAsync(parts[3], expected);
}

async function getAdminIpHash(request) {
  const ip = request.headers.get("cf-connecting-ip") || "";
  if (!ip) return null;
  return (await sha256Hex("admin-fail-v1:" + ip)).slice(0, 32);
}

async function isAdminIpLockedOut(request, env) {
  const ipHash = await getAdminIpHash(request);
  if (!ipHash) return false;
  try {
    const cutoff = Math.floor(Date.now() / 1000) - ADMIN_FAIL_WINDOW_SECS;
    const row = await env.DB.prepare(
      "SELECT COUNT(*) AS n FROM admin_auth_fails WHERE ip_hash = ? AND attempted_at >= ?"
    ).bind(ipHash, cutoff).first();
    return (row?.n ?? 0) >= ADMIN_MAX_FAILS;
  } catch {
    return false;
  }
}

async function recordAdminAuthFail(request, env) {
  const ipHash = await getAdminIpHash(request);
  if (!ipHash) return;
  try {
    const nowSecs = Math.floor(Date.now() / 1000);
    await env.DB.batch([
      env.DB.prepare("INSERT INTO admin_auth_fails (ip_hash, attempted_at) VALUES (?, ?)").bind(ipHash, nowSecs),
      env.DB.prepare("DELETE FROM admin_auth_fails WHERE attempted_at < ?").bind(nowSecs - 3600),
    ]);
  } catch {}
}

function checkAdminCsrf(request) {
  if (request.headers.get("x-requested-with") !== "MiniXS-Admin") return false;
  const origin = request.headers.get("origin");
  if (origin && origin !== ALLOWED_ADMIN_ORIGIN) return false;
  const sfs = (request.headers.get("sec-fetch-site") || "").toLowerCase();
  if (sfs === "cross-site") return false;
  return true;
}

async function fetchGithubDownloads(repo, perPage = 15) {
  try {
    const res = await fetch("https://api.github.com/repos/" + repo + "/releases?per_page=" + perPage, {
      headers: {
        "user-agent": "MiniXS-Telemetry-Dashboard/2.0",
        "accept": "application/vnd.github+json",
      },
      cf: { cacheTtl: 60, cacheEverything: true },
    });
    if (!res.ok) return [];
    const list = await res.json();
    if (!Array.isArray(list)) return [];
    return list.map(r => {
      const assets = Array.isArray(r.assets) ? r.assets : [];
      const exe = assets.filter(a => a.name && a.name.endsWith(".exe")).reduce((s, a) => s + (a.download_count || 0), 0);
      const sha = assets.filter(a => a.name && a.name.includes("sha256")).reduce((s, a) => s + (a.download_count || 0), 0);
      return {
        tag: r.tag_name || "",
        published_at: r.published_at || "",
        prerelease: Boolean(r.prerelease),
        downloads: exe,
        launcher_est: sha,
      };
    });
  } catch {
    return [];
  }
}

const pingIpBuckets = new Map();
function checkPingIpLimit(ip, installId) {
  if (!ip) return true;
  const now = Date.now();
  if (pingIpBuckets.size > 4000) pingIpBuckets.clear();
  let b = pingIpBuckets.get(ip);
  if (!b || now - b.start > 300000) {
    b = { start: now, count: 0, ids: new Set() };
    pingIpBuckets.set(ip, b);
  }
  b.count++;
  if (installId && b.ids.size < 16) b.ids.add(installId);
  if (b.count > 45) return false;
  if (b.ids.size > 6) return false;
  return true;
}

async function handlePing(request, env, forceEvent = null, ctx = null) {
  const parsedPing = await readJsonWithLimit(request, 16384);
  if (!parsedPing.ok) return jsonResponse({ error: parsedPing.error }, parsedPing.status);
  const body = parsedPing.body;

  const installId = cleanString(body.install_id, 64)?.toLowerCase() ?? null;
  const event = forceEvent ?? cleanString(body.event, 32);
  const launcherVersion = cleanString(body.launcher_version, 24);
  const rawMode = cleanString(body.mode, 16) ?? (body.gpu != null || body.avg_fps != null ? "telemetry" : "presence");

  if (!installId || !UUID_V4_RE.test(installId)) return jsonResponse({ error: "invalid_install_id" }, 400);
  if (!event || !ALLOWED_EVENTS.has(event)) return jsonResponse({ error: "invalid_event" }, 400);
  if (!launcherVersion) return jsonResponse({ error: "invalid_launcher_version" }, 400);
  if (!ALLOWED_MODES.has(rawMode)) return jsonResponse({ error: "invalid_mode" }, 400);
  if (!checkPingIpLimit(request.headers.get("cf-connecting-ip") || "", installId)) return jsonResponse({ error: "rate_limited" }, 429);

  const isTelemetry = rawMode === "telemetry";
  const miniviVersion = isTelemetry ? cleanString(body.minixs_version ?? body.minivi_version, 40) : null;
  const gpu = isTelemetry ? cleanString(body.gpu, 80) : null;
  const vramGb = isTelemetry ? cleanInt(body.vram_gb, 0, 256) : null;
  const cpu = isTelemetry ? cleanString(body.cpu, 80) : null;
  const ramGb = isTelemetry ? cleanInt(body.ram_gb, 0, 2048) : null;
  const os = isTelemetry ? cleanString(body.os, 32) : null;
  const driver = isTelemetry ? cleanString(body.driver, 32) : null;
  const consoleVal = isTelemetry ? cleanString(body.console, 16) : null;
  const res = isTelemetry ? cleanString(body.res, 24) : null;
  const upscaler = isTelemetry ? cleanString(body.upscaler, 32) : null;
  const rtMode = isTelemetry ? cleanString(body.rt_mode, 16) : null;
  const fgMode = isTelemetry ? cleanString(body.fg_mode, 16) : null;
  const preset = isTelemetry ? cleanString(body.preset, 32) : null;

  const safeConsole = consoleVal && ALLOWED_CONSOLES.has(consoleVal) ? consoleVal : null;
  const safeRt = rtMode && ALLOWED_RT.has(rtMode) ? rtMode : null;
  const safePreset = preset && ALLOWED_PRESETS.has(preset) ? preset : null;

  const nowSecs = Math.floor(Date.now() / 1000);
  const day = new Date(nowSecs * 1000).toISOString().slice(0, 10);

  if (event === "heartbeat") {
    await env.DB.prepare(
      "INSERT INTO daily_active (day, install_id, mode, launcher_version, last_seen) VALUES (?, ?, ?, ?, ?) ON CONFLICT(day, install_id) DO UPDATE SET mode = CASE WHEN excluded.mode = 'telemetry' THEN 'telemetry' ELSE daily_active.mode END, launcher_version = excluded.launcher_version, last_seen = excluded.last_seen"
    ).bind(day, installId, rawMode, launcherVersion, nowSecs).run();
    const online = await getOnlineCountCached(env, ctx).catch(() => null);
    return jsonResponse(online == null ? { ok: true } : { ok: true, online, window_secs: ONLINE_WINDOW_SECS });
  }

  const stmts = [
    env.DB.prepare(
      "INSERT INTO pings (received_at, day, install_id, mode, event, launcher_version, minivi_version, gpu, vram_gb, cpu, ram_gb, os, driver, console, res, upscaler, rt_mode, fg_mode, preset) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    ).bind(
      nowSecs, day, installId, rawMode, event, launcherVersion,
      miniviVersion, gpu, vramGb, cpu, ramGb, os, driver,
      safeConsole, res, upscaler, safeRt, fgMode, safePreset
    ),
    env.DB.prepare(
      "INSERT INTO daily_active (day, install_id, mode, launcher_version, last_seen) VALUES (?, ?, ?, ?, ?) ON CONFLICT(day, install_id) DO UPDATE SET mode = CASE WHEN excluded.mode = 'telemetry' THEN 'telemetry' ELSE daily_active.mode END, launcher_version = excluded.launcher_version, last_seen = excluded.last_seen"
    ).bind(day, installId, rawMode, launcherVersion, nowSecs),
  ];

  if (isTelemetry && event === "game_exit") {
    const MAX_SESSIONS_PER_IP_DAY = 20;
    const MAX_SESSIONS_PER_TESTER_IP_DAY = 60;
    const cfIp = request.headers.get("cf-connecting-ip") || "";
    const sessIpHash = cfIp ? (await sha256Hex("sess-ip-v1:" + cfIp)).slice(0, 32) : null;
    // Rapid-burst replay protection per install_id (90s cooldown)
    const burst = await env.DB.prepare(
      "SELECT COUNT(*) AS n FROM sessions WHERE install_id = ? AND received_at >= ?"
    ).bind(installId, nowSecs - 90).first();
    if ((burst?.n ?? 0) >= 1) {
      return jsonResponse({ ok: false, error: "rate_limited" }, 429);
    }
    if (sessIpHash) {
      const ipCntRow = await env.DB.prepare(
        "SELECT COUNT(*) AS n FROM session_rate_limits WHERE ip_hash = ? AND received_at >= ?"
      ).bind(sessIpHash, nowSecs - 86400).first();
      const ipCnt = ipCntRow?.n ?? 0;
      if (ipCnt >= MAX_SESSIONS_PER_IP_DAY) {
        const isTester = await env.DB.prepare(
          "SELECT 1 AS ok FROM tester_feedback WHERE install_id = ? UNION SELECT 1 AS ok FROM tester_applications WHERE install_id = ? AND status = 'approved' LIMIT 1"
        ).bind(installId, installId).first();
        const cap = isTester ? MAX_SESSIONS_PER_TESTER_IP_DAY : MAX_SESSIONS_PER_IP_DAY;
        if (ipCnt >= cap) {
          return jsonResponse({ ok: false, error: "rate_limited" }, 429);
        }
      }
      stmts.push(
        env.DB.prepare("INSERT INTO session_rate_limits (ip_hash, received_at) VALUES (?, ?)").bind(sessIpHash, nowSecs)
      );
    }
    const rawPerfSource = cleanString(body.perf_source, 16)?.toLowerCase() ?? null;
    const perfSource = rawPerfSource && ALLOWED_PERF_SOURCES.has(rawPerfSource) ? rawPerfSource : null;
    const durationSecs = cleanInt(body.duration_secs, 0, 86400);
    const avgFps = cleanFloat(body.avg_fps, 0, 1000);
    const minFps = cleanFloat(body.min_fps, 0, 1000);
    const maxFps = cleanFloat(body.max_fps, 0, 1000);
    const avgFrametimeMs = cleanFloat(body.avg_frametime_ms, 0, 10000);
    const gpuBusyMs = cleanFloat(body.gpu_busy_ms, 0, 10000);
    const cpuSubmitMs = cleanFloat(body.cpu_submit_ms, 0, 10000);
    const peakVramMb = cleanInt(body.peak_vram_mb, 0, 262144);
    const minVramBudgetMb = cleanInt(body.min_vram_budget_mb, 0, 262144);
    const peakSharedVramMb = cleanInt(body.peak_shared_vram_mb, 0, 262144);
    const peakRamMb = cleanInt(body.peak_ram_mb, 0, 2097152);
    const peakWsMb = cleanInt(body.peak_ws_mb, 0, 2097152);
    const exitStatus = cleanString(body.exit_status, 32)?.toLowerCase() ?? null;
    const dredCount = cleanInt(body.dred_count, 0, 10000);
    const deviceRemovedCount = cleanInt(body.device_removed_count, 0, 10000);
    const fatalErrorCount = cleanInt(body.fatal_error_count, 0, 10000);
    const crashKind = cleanString(body.crash_kind, 32)?.toLowerCase() ?? null;
    const rawCrashSig = cleanString(body.crash_sig, 96);
    const crashSig = rawCrashSig ? rawCrashSig.replace(/[A-Za-z]:\\[^\s]+/g, "<path>").replace(/\\\\[^\s]+/g, "<unc>").slice(0, 96) : null;

    stmts.push(
      env.DB.prepare(
        "INSERT INTO sessions (received_at, day, install_id, launcher_version, minivi_version, gpu, vram_gb, cpu, ram_gb, os, driver, console, res, upscaler, rt_mode, fg_mode, preset, perf_source, duration_secs, avg_fps, min_fps, max_fps, avg_frametime_ms, gpu_busy_ms, cpu_submit_ms, peak_vram_mb, min_vram_budget_mb, peak_shared_vram_mb, peak_ram_mb, peak_ws_mb, exit_status, dred_count, device_removed_count, fatal_error_count, crash_kind, crash_sig) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
      ).bind(
        nowSecs, day, installId, launcherVersion, miniviVersion, gpu, vramGb, cpu, ramGb, os, driver,
        safeConsole, res, upscaler, safeRt, fgMode, safePreset,
        perfSource, durationSecs, avgFps, minFps, maxFps, avgFrametimeMs, gpuBusyMs, cpuSubmitMs,
        peakVramMb, minVramBudgetMb, peakSharedVramMb, peakRamMb, peakWsMb,
        exitStatus, dredCount, deviceRemovedCount, fatalErrorCount, crashKind, crashSig
      )
    );
  }

  await env.DB.batch(stmts);
  const online = await getOnlineCountCached(env, ctx).catch(() => null);
  return jsonResponse(online == null ? { ok: true } : { ok: true, online, window_secs: ONLINE_WINDOW_SECS });
}


function scrubLogPii(rawText) {
  if (typeof rawText !== "string") return null;
  let text = rawText.replace(/\r\n/g, "\n").replace(/\0/g, "");
  if (text.length > MAX_LOG_CHARS) {
    const head = text.slice(0, 60000);
    const tail = text.slice(-(MAX_LOG_CHARS - 60080));
    text = head + "\n... [truncated middle for size] ...\n" + tail;
  }
  // Defense-in-depth PII scrubbing: Windows/Linux user paths, UNC shares, emails, drive paths
  text = text
    .replace(/[A-Za-z]:\\Users\\[^\\\s"']+/gi, "<USER_DIR>")
    .replace(/\/(?:Users|home)\/[^\/\s"']+/gi, "<USER_DIR>")
    .replace(/[A-Za-z]:\\[^\s"'<>|]+/g, "<PATH>")
    .replace(/\\\\[^\s"'<>|]+/g, "<UNC>")
    .replace(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/g, "<EMAIL>");
  return text.trim() || null;
}

async function handleReportLog(request, env) {
  const parsedLog = await readJsonWithLimit(request, 320000);
  if (!parsedLog.ok) return jsonResponse({ error: parsedLog.error }, parsedLog.status);
  const body = parsedLog.body;

  const installId = cleanString(body.install_id, 64)?.toLowerCase() ?? null;
  const launcherVersion = cleanString(body.launcher_version, 24);
  if (!installId || !UUID_V4_RE.test(installId)) return jsonResponse({ error: "invalid_install_id" }, 400);
  if (!launcherVersion) return jsonResponse({ error: "invalid_launcher_version" }, 400);

  const logText = scrubLogPii(body.log_text);
  if (!logText || logText.length < 32) return jsonResponse({ error: "empty_or_too_short_log" }, 400);

  const nowSecs = Math.floor(Date.now() / 1000);
  const logCfIp = request.headers.get("cf-connecting-ip") || "";
  const logIpHash = logCfIp ? ("log:" + (await sha256Hex("log-ip-v1:" + logCfIp)).slice(0, 28)) : null;
  if (logIpHash) {
    const ipLogRow = await env.DB.prepare(
      "SELECT COUNT(*) AS n FROM session_rate_limits WHERE ip_hash = ? AND received_at >= ?"
    ).bind(logIpHash, nowSecs - 86400).first();
    const ipLogCnt = ipLogRow?.n ?? 0;
    if (ipLogCnt >= 20) {
      const isKnown = await env.DB.prepare(
        "SELECT 1 AS ok FROM tester_feedback WHERE install_id = ? UNION SELECT 1 AS ok FROM tester_applications WHERE install_id = ? AND status = 'approved' LIMIT 1"
      ).bind(installId, installId).first();
      if (ipLogCnt >= (isKnown ? 60 : 20)) {
        return jsonResponse({ error: "rate_limited" }, 429);
      }
    }
    await env.DB.prepare("INSERT INTO session_rate_limits (ip_hash, received_at) VALUES (?, ?)").bind(logIpHash, nowSecs).run();
  }
  const recent = await env.DB.prepare(
    "SELECT COUNT(*) AS n FROM report_logs WHERE install_id = ? AND received_at >= ?"
  ).bind(installId, nowSecs - 86400).first();
  const recentCount = recent?.n ?? 0;
  if (recentCount >= MAX_LOGS_PER_INSTALL_DAY) {
    const isKnownTester = await env.DB.prepare(
      "SELECT 1 AS ok FROM tester_feedback WHERE install_id = ? UNION SELECT 1 AS ok FROM tester_applications WHERE install_id = ? AND status = 'approved' LIMIT 1"
    ).bind(installId, installId).first();
    const cap = isKnownTester ? MAX_LOGS_PER_TESTER_DAY : MAX_LOGS_PER_INSTALL_DAY;
    if (recentCount >= cap) {
      return jsonResponse({ error: "rate_limited" }, 429);
    }
  }

  const miniviVersion = cleanString(body.minixs_version ?? body.minivi_version, 40);
  const gpu = cleanString(body.gpu, 80);
  const vramGb = cleanInt(body.vram_gb, 0, 256);
  const cpu = cleanString(body.cpu, 80);
  const ramGb = cleanInt(body.ram_gb, 0, 2048);
  const res = cleanString(body.res, 24);
  const rtRaw = cleanString(body.rt_mode, 16);
  const rtMode = rtRaw && ALLOWED_RT.has(rtRaw) ? rtRaw : null;
  const presetRaw = cleanString(body.preset, 32);
  const preset = presetRaw && ALLOWED_PRESETS.has(presetRaw) ? presetRaw : null;
  const durationSecs = cleanInt(body.duration_secs, 0, 86400);
  const avgFps = cleanFloat(body.avg_fps, 0, 1000);
  const exitStatus = cleanString(body.exit_status, 32)?.toLowerCase() ?? null;
  const crashKind = cleanString(body.crash_kind, 32)?.toLowerCase() ?? null;
  const rawCrashSig = cleanString(body.crash_sig, 96);
  const crashSig = rawCrashSig ? rawCrashSig.replace(/[A-Za-z]:\\[^\s]+/g, "<path>").replace(/\\\\[^\s]+/g, "<unc>").slice(0, 96) : null;
  const note = cleanString(body.note, 240);
  const logSizeBytes = new TextEncoder().encode(logText).length;

  const ins = await env.DB.prepare(
    "INSERT INTO report_logs (received_at, install_id, launcher_version, minivi_version, gpu, vram_gb, cpu, ram_gb, res, rt_mode, preset, duration_secs, avg_fps, exit_status, crash_kind, crash_sig, note, log_size_bytes, log_text) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
  ).bind(
    nowSecs, installId, launcherVersion, miniviVersion, gpu, vramGb, cpu, ramGb,
    res, rtMode, preset, durationSecs, avgFps, exitStatus, crashKind, crashSig, note,
    logSizeBytes, logText
  ).run();

  return jsonResponse({ ok: true, id: ins?.meta?.last_row_id ?? null, bytes: logSizeBytes });
}

async function checkAdminAuth(request, env, opts = {}) {
  const { requireCsrf = false, countFail = true } = opts;
  const token = env.STATS_TOKEN?.trim();
  if (!token) return { ok: false, status: 503, error: "stats_token_not_configured" };

  const auth = request.headers.get("authorization") ?? "";
  const prefix = "Bearer ";
  if (auth.startsWith(prefix)) {
    if (await isAdminIpLockedOut(request, env)) {
      return { ok: false, status: 429, error: "too_many_attempts" };
    }
    const provided = auth.slice(prefix.length).trim();
    if (provided && await timingSafeEqualAsync(provided, token)) {
      return { ok: true, mode: "bearer" };
    }
    if (countFail) await recordAdminAuthFail(request, env);
    return { ok: false, status: 401, error: "unauthorized" };
  }

  if (await verifyAdminCookie(request, token)) {
    if (requireCsrf && !checkAdminCsrf(request)) {
      return { ok: false, status: 403, error: "csrf_rejected" };
    }
    return { ok: true, mode: "cookie" };
  }

  return { ok: false, status: 401, error: "unauthorized" };
}

async function handleAuthLogin(request, env) {
  if (!checkAdminCsrf(request)) return jsonResponse({ error: "csrf_rejected" }, 403);
  const token = env.STATS_TOKEN?.trim();
  if (!token) return jsonResponse({ error: "stats_token_not_configured" }, 503);
  if (await isAdminIpLockedOut(request, env)) {
    return jsonResponse({ error: "too_many_attempts" }, 429, { "retry-after": String(ADMIN_FAIL_WINDOW_SECS) });
  }
  const parsed = await readJsonWithLimit(request, 1024);
  if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
  const provided = typeof parsed.body.token === "string" ? parsed.body.token.trim() : "";
  if (!provided || !(await timingSafeEqualAsync(provided, token))) {
    await recordAdminAuthFail(request, env);
    return jsonResponse({ error: "unauthorized" }, 401);
  }
  const cookieVal = await mintAdminCookieValue(token);
  return jsonResponse({ ok: true }, 200, {
    "set-cookie": ADMIN_COOKIE_NAME + "=" + cookieVal + "; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=" + ADMIN_COOKIE_TTL_SECS,
  });
}

function handleAuthLogout(request) {
  if (!checkAdminCsrf(request)) return jsonResponse({ error: "csrf_rejected" }, 403);
  return jsonResponse({ ok: true }, 200, {
    "set-cookie": ADMIN_COOKIE_NAME + "=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0",
  });
}

async function handleGetLog(request, env, idStr) {
  const auth = await checkAdminAuth(request, env);
  if (!auth.ok) return jsonResponse({ error: auth.error }, auth.status);
  const id = Number(idStr);
  if (!Number.isInteger(id) || id <= 0) return jsonResponse({ error: "invalid_id" }, 400);
  const row = await env.DB.prepare(
    "SELECT id, received_at, minivi_version, gpu, vram_gb, ram_gb, res, rt_mode, duration_secs, avg_fps, exit_status, crash_kind, crash_sig, note, log_text FROM report_logs WHERE id = ?"
  ).bind(id).first();
  if (!row) return jsonResponse({ error: "not_found" }, 404);
  return new Response(row.log_text, {
    status: 200,
    headers: {
      "content-type": "text/plain; charset=utf-8",
      "content-disposition": `inline; filename="minixs-log-${row.id}.log"`,
      "cache-control": "no-store",
      "x-content-type-options": "nosniff",
      "content-security-policy": "default-src 'none'",
    },
  });
}


const ONLINE_CACHE_TTL_SECS = 15;
const STATS_CACHE_TTL_SECS = 45;
const ADMIN_TESTER_CACHE_TTL_SECS = 20;
const ONLINE_CACHE_KEY = "https://minivi-launcher-telemetry.cache/online-v1";
const STATS_CACHE_KEY_PREFIX = "https://minivi-launcher-telemetry.cache/stats-v5-";
const ADMIN_TESTER_CACHE_KEY = "https://minivi-launcher-telemetry.cache/admin-tester-v1";
let onlineMemCache = null;
const statsMemCache = new Map();
let adminTesterMemCache = null;

function invalidateAdminTesterCache(ctx) {
  adminTesterMemCache = null;
  if (ctx?.waitUntil) {
    ctx.waitUntil(caches.default.delete(new Request(ADMIN_TESTER_CACHE_KEY, { method: "GET" })).catch(() => {}));
  }
}

function isV2Version(v) {
  return /^v([2-9]|[1-9]\d)\.\d+/i.test(String(v || "").trim());
}
function normalizeEra(raw) {
  return raw === "v2" || raw === "v1" || raw === "all" ? raw : "all";
}
function matchesEra(ver, era) {
  if (era === "all") return true;
  const v2 = isV2Version(ver);
  return era === "v2" ? v2 : !v2;
}

function round1(n) { return Math.round(n * 10) / 10; }
function round0(n) { return Math.round(n); }
function avgRound(sum, count, decimals) {
  if (!count) return null;
  const v = sum / count;
  return decimals === 0 ? round0(v) : round1(v);
}
function classifyRigTier(vramGb, ramGb) {
  if (vramGb == null) return "unknown";
  if (vramGb <= 6) return "vram6";
  if (vramGb <= 9 && (ramGb ?? 0) > 0 && ramGb <= 20) return "vram8_ram16";
  if (vramGb <= 9) return "vram8_ram32";
  if (vramGb <= 14) return "vram12";
  if (vramGb <= 20) return "vram16";
  return "vram24";
}
function isInWorldSession(s) {
  if (s.duration_secs == null || s.duration_secs < 60 || s.peak_vram_mb == null || s.peak_vram_mb < 4000 || s.avg_fps == null || s.avg_fps < 1.0) return false;
  const fg = s.fg_mode || "off";
  return fg === "off" ? s.avg_fps <= 42 : s.avg_fps <= 85;
}
function isCrashSession(s) {
  if (s.crash_kind != null || s.crash_sig != null) return true;
  if ((s.dred_count || 0) > 0 || (s.device_removed_count || 0) > 0 || (s.fatal_error_count || 0) > 0) return true;
  const st = s.exit_status ?? "clean";
  return st !== "clean" && st !== "killed" && st !== "stopped";
}
function addDistinct(map, key, installId) {
  let set = map.get(key);
  if (!set) { set = new Set(); map.set(key, set); }
  set.add(installId);
}
function mapToValueCounts(map, limit = Infinity) {
  const arr = [];
  for (const [value, set] of map.entries()) arr.push({ value, installs: set.size });
  arr.sort((a, b) => b.installs - a.installs);
  return Number.isFinite(limit) ? arr.slice(0, limit) : arr;
}
function aggregateDailyActive(rows, cutoffs, day14Cutoff) {
  const windows = {
    "5m": { cutoff: cutoffs.cutoff5m, total: new Set(), telemetry: new Set() },
    "15m": { cutoff: cutoffs.cutoff15m, total: new Set(), telemetry: new Set() },
    "24h": { cutoff: cutoffs.cutoff24h, total: new Set(), telemetry: new Set() },
    "7d": { cutoff: cutoffs.cutoff7d, total: new Set(), telemetry: new Set() },
    "30d": { cutoff: cutoffs.cutoff30d, total: new Set(), telemetry: new Set() },
  };
  const firstDayByInstall = new Map();
  for (let i = 0; i < rows.length; i++) {
    const r = rows[i];
    const id = r.install_id;
    const ls = r.last_seen;
    const isTel = r.mode === "telemetry";
    const prevFirst = firstDayByInstall.get(id);
    if (prevFirst === undefined || r.day < prevFirst) firstDayByInstall.set(id, r.day);
    if (ls >= windows["30d"].cutoff) {
      windows["30d"].total.add(id); if (isTel) windows["30d"].telemetry.add(id);
      if (ls >= windows["7d"].cutoff) {
        windows["7d"].total.add(id); if (isTel) windows["7d"].telemetry.add(id);
        if (ls >= windows["24h"].cutoff) {
          windows["24h"].total.add(id); if (isTel) windows["24h"].telemetry.add(id);
          if (ls >= windows["15m"].cutoff) {
            windows["15m"].total.add(id); if (isTel) windows["15m"].telemetry.add(id);
            if (ls >= windows["5m"].cutoff) {
              windows["5m"].total.add(id); if (isTel) windows["5m"].telemetry.add(id);
            }
          }
        }
      }
    }
  }
  const activeInstalls = {};
  for (const [k, w] of Object.entries(windows)) {
    const total = w.total.size;
    const telemetry = w.telemetry.size;
    activeInstalls[k] = { total, presence_only: Math.max(0, total - telemetry), telemetry };
  }
  const newByDay = Object.create(null);
  for (const firstDay of firstDayByInstall.values()) {
    if (firstDay >= day14Cutoff) newByDay[firstDay] = (newByDay[firstDay] || 0) + 1;
  }
  return { activeInstalls, newByDay };
}
function makeLabAcc() {
  return { total_launches: 0, lab_normal: 0, lab_rt: 0, custom: 0, testers: new Set() };
}
function pushLabRow(acc, preset, installId) {
  acc.total_launches++;
  if (preset === "portwatch-normal") { acc.lab_normal++; acc.testers.add(installId); }
  else if (preset === "portwatch-rt") { acc.lab_rt++; acc.testers.add(installId); }
  if ((preset ?? "custom") === "custom") acc.custom++;
}
function finalizeLabAcc(acc) {
  return {
    total_launches: acc.total_launches,
    lab_total: acc.lab_normal + acc.lab_rt,
    lab_normal: acc.lab_normal,
    lab_rt: acc.lab_rt,
    custom: acc.custom,
    lab_testers: acc.testers.size,
  };
}
function aggregatePings(rows, cutoffs, day14Cutoff) {
  const lab24h = makeLabAcc();
  const lab30d = makeLabAcc();
  const labByBuildMap = new Map();
  const byLauncher = new Map();
  const byMiniVi = new Map();
  const byGpu = new Map();
  const byRt = new Map();
  const byPreset = new Map();
  const byRes = new Map();
  const byUpscaler = new Map();
  const byVramTier = new Map();
  const byRamTier = new Map();
  const hourly48hMap = new Map();
  const peakHoursMap = new Map();
  const daily14dMap = new Map();

  for (let i = 0; i < rows.length; i++) {
    const r = rows[i];
    const id = r.install_id;
    const ts = r.received_at;
    const isTel = r.mode === "telemetry";
    const isOpen = r.event === "app_open";
    const isLaunch = r.event === "game_launch";

    addDistinct(byLauncher, r.launcher_version, id);
    if (isTel) {
      if (isLaunch) {
        pushLabRow(lab30d, r.preset, id);
        if (ts >= cutoffs.cutoff24h) pushLabRow(lab24h, r.preset, id);
        const bKey = r.minivi_version ?? null;
        let bAcc = labByBuildMap.get(bKey);
        if (!bAcc) { bAcc = { ...makeLabAcc(), minivi_version: bKey, max_ts: ts }; labByBuildMap.set(bKey, bAcc); }
        if (ts > bAcc.max_ts) bAcc.max_ts = ts;
        pushLabRow(bAcc, r.preset, id);
      }
      if (r.minivi_version != null) addDistinct(byMiniVi, r.minivi_version, id);
      if (r.gpu != null) {
        const gKey = r.gpu + "\0" + (r.vram_gb ?? "null");
        let g = byGpu.get(gKey);
        if (!g) { g = { gpu: r.gpu, vram_gb: r.vram_gb, installs: new Set() }; byGpu.set(gKey, g); }
        g.installs.add(id);
      }
      if (r.rt_mode != null) addDistinct(byRt, r.rt_mode, id);
      if (r.preset != null) addDistinct(byPreset, r.preset, id);
      if (r.res != null) addDistinct(byRes, r.res, id);
      if (r.upscaler != null) addDistinct(byUpscaler, r.upscaler, id);
      if (r.vram_gb != null) {
        const tier = r.vram_gb <= 6 ? "<= 6 GB" : r.vram_gb <= 8 ? "8 GB" : r.vram_gb <= 12 ? "10-12 GB" : "16+ GB";
        addDistinct(byVramTier, tier, id);
      }
      if (r.ram_gb != null) {
        const tier = r.ram_gb <= 16 ? "<= 16 GB" : r.ram_gb <= 32 ? "24-32 GB" : "48+ GB";
        addDistinct(byRamTier, tier, id);
      }
    }
    if (ts >= cutoffs.cutoff48h) {
      const hourUnix = Math.floor(ts / 3600) * 3600;
      let h = hourly48hMap.get(hourUnix);
      if (!h) { h = { hour_unix: hourUnix, opens: 0, launches: 0, pcs: new Set() }; hourly48hMap.set(hourUnix, h); }
      if (isOpen) h.opens++;
      if (isLaunch) h.launches++;
      h.pcs.add(id);
    }
    const hourUtc = new Date(ts * 1000).getUTCHours();
    let ph = peakHoursMap.get(hourUtc);
    if (!ph) { ph = { hour_utc: hourUtc, opens: 0, launches: 0, pcs: new Set() }; peakHoursMap.set(hourUtc, ph); }
    if (isOpen) ph.opens++;
    if (isLaunch) ph.launches++;
    ph.pcs.add(id);

    if (r.day >= day14Cutoff) {
      let d = daily14dMap.get(r.day);
      if (!d) { d = { day: r.day, opens: 0, launches: 0, pcs: new Set() }; daily14dMap.set(r.day, d); }
      if (isOpen) d.opens++;
      if (isLaunch) d.launches++;
      d.pcs.add(id);
    }
  }

  return {
    lab24h: finalizeLabAcc(lab24h),
    lab30d: finalizeLabAcc(lab30d),
    labByBuild: Array.from(labByBuildMap.values()).sort((a, b) => b.max_ts - a.max_ts).slice(0, 15).map(b => ({
      minivi_version: b.minivi_version,
      total_launches: b.total_launches,
      lab_normal: b.lab_normal,
      lab_rt: b.lab_rt,
      custom: b.custom,
      lab_testers: b.testers.size,
    })),
    breakdowns_30d: {
      launcher_version: mapToValueCounts(byLauncher, 25),
      minivi_version: mapToValueCounts(byMiniVi, 25),
      gpu: Array.from(byGpu.values()).map(g => ({ gpu: g.gpu, vram_gb: g.vram_gb, installs: g.installs.size })).sort((a, b) => b.installs - a.installs).slice(0, 30),
      vram_tier: mapToValueCounts(byVramTier),
      ram_tier: mapToValueCounts(byRamTier),
      res: mapToValueCounts(byRes, 12),
      upscaler: mapToValueCounts(byUpscaler, 12),
      rt_mode: mapToValueCounts(byRt),
      preset: mapToValueCounts(byPreset),
    },
    hourly48h: Array.from(hourly48hMap.values()).sort((a, b) => a.hour_unix - b.hour_unix).map(h => ({
      hour_unix: h.hour_unix, opens: h.opens, launches: h.launches, unique_pcs: h.pcs.size,
    })),
    peakHoursUtc: Array.from(peakHoursMap.values()).sort((a, b) => a.hour_utc - b.hour_utc).map(h => ({
      hour_utc: h.hour_utc, opens: h.opens, launches: h.launches, unique_pcs: h.pcs.size,
    })),
    daily14d: Array.from(daily14dMap.values()).sort((a, b) => (a.day < b.day ? -1 : a.day > b.day ? 1 : 0)).map(d => ({
      day: d.day, active_pcs: d.pcs.size, opens: d.opens, launches: d.launches,
    })),
    recentPings: rows.slice(0, 25).map(r => ({
      received_at: r.received_at, mode: r.mode, event: r.event, launcher_version: r.launcher_version,
      minivi_version: r.minivi_version, gpu: r.gpu, vram_gb: r.vram_gb, ram_gb: r.ram_gb,
      res: r.res, rt_mode: r.rt_mode, fg_mode: r.fg_mode, preset: r.preset,
    })),
  };
}
function makePerfAcc() {
  return {
    runs: 0, fpsSum: 0, fpsCnt: 0, fpsMin: Infinity, fpsMax: -Infinity,
    cpuSum: 0, cpuCnt: 0, gpuSum: 0, gpuCnt: 0, vramSum: 0, vramCnt: 0,
    sharedSum: 0, sharedCnt: 0, ramSum: 0, ramCnt: 0, vramGbSum: 0, vramGbCnt: 0,
    ramGbSum: 0, ramGbCnt: 0, clean_runs: 0, crash_runs: 0, dred_runs: 0, max_ts: 0, pcs: new Set(),
  };
}
function pushPerfAcc(acc, s, crash) {
  acc.runs++;
  if (s.received_at > acc.max_ts) acc.max_ts = s.received_at;
  if (s.install_id) acc.pcs.add(s.install_id);
  if (s.avg_fps != null) {
    acc.fpsSum += s.avg_fps; acc.fpsCnt++;
    if (s.avg_fps < acc.fpsMin) acc.fpsMin = s.avg_fps;
    if (s.avg_fps > acc.fpsMax) acc.fpsMax = s.avg_fps;
  }
  if (s.cpu_submit_ms != null && s.cpu_submit_ms > 0) { acc.cpuSum += s.cpu_submit_ms; acc.cpuCnt++; }
  if (s.gpu_busy_ms != null && s.gpu_busy_ms > 0) { acc.gpuSum += s.gpu_busy_ms; acc.gpuCnt++; }
  if (s.peak_vram_mb != null) { acc.vramSum += s.peak_vram_mb; acc.vramCnt++; }
  if (s.peak_shared_vram_mb != null && s.peak_shared_vram_mb > 0) { acc.sharedSum += s.peak_shared_vram_mb; acc.sharedCnt++; }
  if (s.peak_ram_mb != null) { acc.ramSum += s.peak_ram_mb; acc.ramCnt++; }
  if (s.vram_gb != null) { acc.vramGbSum += s.vram_gb; acc.vramGbCnt++; }
  if (s.ram_gb != null) { acc.ramGbSum += s.ram_gb; acc.ramGbCnt++; }
  if (crash) acc.crash_runs++; else acc.clean_runs++;
  if ((s.dred_count || 0) > 0) acc.dred_runs++;
}
function aggregateSessions(rows, cutoff7d) {
  const totalSessions = rows.length;
  const summaryAcc = makePerfAcc();
  const byBuildMap = new Map();
  const byRigMap = new Map();
  const byBuildRigMap = new Map();
  const byGpuMap = new Map();
  const crashesMap = new Map();
  let ptCount = 0, ptSum = 0, ptMax = null, ptInWorldSum = 0, ptInWorldCnt = 0;
  let b_lt2m = 0, b_2_5m = 0, b_5_15m = 0, b_15_30m = 0, b_30_60m = 0, b_60m_plus = 0;
  const durations = [];

  for (let i = 0; i < rows.length; i++) {
    const s = rows[i];
    const rigTier = classifyRigTier(s.vram_gb, s.ram_gb);
    const inWorld = isInWorldSession(s);
    const crash = isCrashSession(s);

    if (s.duration_secs != null && s.duration_secs > 0) {
      ptCount++; ptSum += s.duration_secs;
      if (ptMax === null || s.duration_secs > ptMax) ptMax = s.duration_secs;
      if (inWorld) { ptInWorldSum += s.duration_secs; ptInWorldCnt++; }
      if (s.duration_secs < 120) b_lt2m++;
      else if (s.duration_secs < 300) b_2_5m++;
      else if (s.duration_secs < 900) b_5_15m++;
      else if (s.duration_secs < 1800) b_15_30m++;
      else if (s.duration_secs < 3600) b_30_60m++;
      else b_60m_plus++;
      if (durations.length < 2000) durations.push(s.duration_secs);
    }

    if (inWorld) {
      pushPerfAcc(summaryAcc, s, crash);
      const bKey = (s.minivi_version ?? "\0null") + "\0" + (s.rt_mode ?? "\0null");
      let b = byBuildMap.get(bKey);
      if (!b) { b = { ...makePerfAcc(), minivi_version: s.minivi_version, rt_mode: s.rt_mode }; byBuildMap.set(bKey, b); }
      pushPerfAcc(b, s, crash);

      let r = byRigMap.get(rigTier);
      if (!r) { r = { ...makePerfAcc(), rig_tier: rigTier }; byRigMap.set(rigTier, r); }
      pushPerfAcc(r, s, crash);

      const brKey = rigTier + "\0" + (s.minivi_version ?? "\0null") + "\0" + (s.rt_mode ?? "\0null");
      let br = byBuildRigMap.get(brKey);
      if (!br) { br = { ...makePerfAcc(), rig_tier: rigTier, minivi_version: s.minivi_version, rt_mode: s.rt_mode }; byBuildRigMap.set(brKey, br); }
      pushPerfAcc(br, s, crash);

      if (s.gpu != null) {
        const gKey = s.gpu + "\0" + (s.vram_gb ?? "null") + "\0" + rigTier + "\0" + (s.res ?? "null") + "\0" + (s.rt_mode ?? "null");
        let g = byGpuMap.get(gKey);
        if (!g) { g = { ...makePerfAcc(), gpu: s.gpu, vram_gb: s.vram_gb, ram_gb: s.ram_gb, rig_tier: rigTier, res: s.res, rt_mode: s.rt_mode }; byGpuMap.set(gKey, g); }
        pushPerfAcc(g, s, crash);
      }
    }

    if (crash && s.received_at >= cutoff7d) {
      const ck = s.crash_kind ?? ((s.dred_count || 0) > 0 ? "dred" : (s.device_removed_count || 0) > 0 ? "device_removed" : (s.fatal_error_count || 0) > 0 ? "fatal" : (s.exit_status ?? "crash"));
      const cs = s.crash_sig ?? s.exit_status ?? "unspecified";
      const phase = (s.peak_vram_mb == null || s.peak_vram_mb < 3000) ? "startup/load" : "in-world";
      const cKey = ck + "\0" + cs + "\0" + phase + "\0" + (s.minivi_version ?? "\0null");
      let c = crashesMap.get(cKey);
      if (!c) { c = { crash_kind: ck, crash_sig: cs, phase, minivi_version: s.minivi_version, hits: 0, pcs: new Set(), last_seen: s.received_at }; crashesMap.set(cKey, c); }
      c.hits++;
      if (s.install_id) c.pcs.add(s.install_id);
      if (s.received_at > c.last_seen) c.last_seen = s.received_at;
    }
  }

  durations.sort((a, b) => a - b);
  const medianSecs = durations.length ? durations[Math.floor(durations.length / 2)] : null;

  return {
    summary: {
      total_sessions: totalSessions,
      in_world_sessions: summaryAcc.runs,
      avg_fps: avgRound(summaryAcc.fpsSum, summaryAcc.fpsCnt, 1),
      avg_cpu_submit_ms: avgRound(summaryAcc.cpuSum, summaryAcc.cpuCnt, 1),
      avg_gpu_busy_ms: avgRound(summaryAcc.gpuSum, summaryAcc.gpuCnt, 1),
      avg_peak_vram_mb: avgRound(summaryAcc.vramSum, summaryAcc.vramCnt, 0),
      avg_peak_ram_mb: avgRound(summaryAcc.ramSum, summaryAcc.ramCnt, 0),
      clean_runs: summaryAcc.clean_runs,
      crash_runs: summaryAcc.crash_runs,
      dred_sessions: summaryAcc.dred_runs,
    },
    by_build: Array.from(byBuildMap.values()).sort((a, b) => b.max_ts - a.max_ts).slice(0, 20).map(b => ({
      minivi_version: b.minivi_version, rt_mode: b.rt_mode, runs: b.runs,
      avg_fps: avgRound(b.fpsSum, b.fpsCnt, 1), min_avg_fps: b.fpsCnt ? round1(b.fpsMin) : null, max_avg_fps: b.fpsCnt ? round1(b.fpsMax) : null,
      avg_cpu_submit_ms: avgRound(b.cpuSum, b.cpuCnt, 1), avg_gpu_busy_ms: avgRound(b.gpuSum, b.gpuCnt, 1),
      avg_peak_vram_mb: avgRound(b.vramSum, b.vramCnt, 0), avg_peak_ram_mb: avgRound(b.ramSum, b.ramCnt, 0),
      clean_runs: b.clean_runs, crash_runs: b.crash_runs,
    })),
    by_rig_tier: Array.from(byRigMap.values()).map(r => ({
      rig_tier: r.rig_tier, runs: r.runs, unique_pcs: r.pcs.size,
      avg_fps: avgRound(r.fpsSum, r.fpsCnt, 1), min_avg_fps: r.fpsCnt ? round1(r.fpsMin) : null, max_avg_fps: r.fpsCnt ? round1(r.fpsMax) : null,
      avg_cpu_submit_ms: avgRound(r.cpuSum, r.cpuCnt, 1), avg_gpu_busy_ms: avgRound(r.gpuSum, r.gpuCnt, 1),
      avg_peak_vram_mb: avgRound(r.vramSum, r.vramCnt, 0), avg_shared_vram_mb: avgRound(r.sharedSum, r.sharedCnt, 0),
      avg_peak_ram_mb: avgRound(r.ramSum, r.ramCnt, 0), avg_vram_gb: avgRound(r.vramGbSum, r.vramGbCnt, 0), avg_ram_gb: avgRound(r.ramGbSum, r.ramGbCnt, 0),
      clean_runs: r.clean_runs, crash_runs: r.crash_runs, dred_runs: r.dred_runs,
    })),
    by_build_rig: Array.from(byBuildRigMap.values()).sort((a, b) => b.max_ts - a.max_ts).slice(0, 80).map(br => ({
      rig_tier: br.rig_tier, minivi_version: br.minivi_version, rt_mode: br.rt_mode, runs: br.runs,
      avg_fps: avgRound(br.fpsSum, br.fpsCnt, 1), avg_cpu_submit_ms: avgRound(br.cpuSum, br.cpuCnt, 1), avg_gpu_busy_ms: avgRound(br.gpuSum, br.gpuCnt, 1),
      avg_peak_vram_mb: avgRound(br.vramSum, br.vramCnt, 0), avg_shared_vram_mb: avgRound(br.sharedSum, br.sharedCnt, 0),
      avg_peak_ram_mb: avgRound(br.ramSum, br.ramCnt, 0), clean_runs: br.clean_runs, crash_runs: br.crash_runs,
    })),
    by_gpu: Array.from(byGpuMap.values()).map(g => ({
      gpu: g.gpu, vram_gb: g.vram_gb, ram_gb: g.ram_gb, rig_tier: g.rig_tier, res: g.res, rt_mode: g.rt_mode, runs: g.runs,
      avg_fps: avgRound(g.fpsSum, g.fpsCnt, 1), avg_cpu_submit_ms: avgRound(g.cpuSum, g.cpuCnt, 1), avg_gpu_busy_ms: avgRound(g.gpuSum, g.gpuCnt, 1),
      avg_peak_vram_mb: avgRound(g.vramSum, g.vramCnt, 0), avg_peak_ram_mb: avgRound(g.ramSum, g.ramCnt, 0), crash_runs: g.crash_runs,
    })).sort((a, b) => (b.runs - a.runs) || ((b.avg_fps ?? -1) - (a.avg_fps ?? -1))).slice(0, 40),
    recent_sessions: rows.slice(0, 30).map(s => ({
      received_at: s.received_at, minivi_version: s.minivi_version, gpu: s.gpu, vram_gb: s.vram_gb, ram_gb: s.ram_gb,
      res: s.res, rt_mode: s.rt_mode, fg_mode: s.fg_mode, preset: s.preset, perf_source: s.perf_source,
      duration_secs: s.duration_secs, avg_fps: s.avg_fps, min_fps: s.min_fps, max_fps: s.max_fps,
      cpu_submit_ms: s.cpu_submit_ms, gpu_busy_ms: s.gpu_busy_ms, peak_vram_mb: s.peak_vram_mb,
      peak_shared_vram_mb: s.peak_shared_vram_mb, peak_ram_mb: s.peak_ram_mb, peak_ws_mb: s.peak_ws_mb,
      rig_tier: classifyRigTier(s.vram_gb, s.ram_gb), exit_status: s.exit_status,
      dred_count: s.dred_count, device_removed_count: s.device_removed_count, fatal_error_count: s.fatal_error_count,
      crash_kind: s.crash_kind, crash_sig: s.crash_sig,
    })),
    top_crashes_7d: Array.from(crashesMap.values()).sort((a, b) => (b.hits - a.hits) || (b.last_seen - a.last_seen)).slice(0, 20).map(c => ({
      crash_kind: c.crash_kind, crash_sig: c.crash_sig, phase: c.phase, minivi_version: c.minivi_version,
      hits: c.hits, installs: c.pcs.size, last_seen: c.last_seen,
    })),
    playtime_30d: {
      sessions: ptCount,
      total_hours: ptCount ? round1(ptSum / 3600.0) : 0,
      avg_secs: ptCount ? round0(ptSum / ptCount) : null,
      avg_in_world_secs: ptInWorldCnt ? round0(ptInWorldSum / ptInWorldCnt) : null,
      median_secs: medianSecs,
      max_secs: ptMax,
      buckets: [
        { label: "< 2m", count: b_lt2m },
        { label: "2-5m", count: b_2_5m },
        { label: "5-15m", count: b_5_15m },
        { label: "15-30m", count: b_15_30m },
        { label: "30-60m", count: b_30_60m },
        { label: "60m+", count: b_60m_plus },
      ],
    },
  };
}

async function handleStats(request, env, ctx) {
  const auth = await checkAdminAuth(request, env);
  if (!auth.ok) return jsonResponse({ error: auth.error }, auth.status);

  const url = new URL(request.url);
  const fresh = url.searchParams.get("fresh") === "1";
  const era = normalizeEra(url.searchParams.get("era"));
  const cacheKey = STATS_CACHE_KEY_PREFIX + era;
  const nowMs = Date.now();

  if (!fresh) {
    const memHit = statsMemCache.get(era);
    if (memHit && nowMs < memHit.expiresAt) {
      const remSecs = Math.max(1, Math.ceil((memHit.expiresAt - nowMs) / 1000));
      return new Response(memHit.body, {
        status: 200,
        headers: {
          "content-type": "application/json; charset=utf-8",
          "cache-control": "private, max-age=" + remSecs,
          "x-cache": "HIT-MEMORY",
        },
      });
    }
    try {
      const edgeHit = await caches.default.match(new Request(cacheKey));
      if (edgeHit) {
        const body = await edgeHit.text();
        const ageSecs = Number(edgeHit.headers.get("age") || 0) || 0;
        const remSecs = Math.max(5, STATS_CACHE_TTL_SECS - ageSecs);
        statsMemCache.set(era, { body, expiresAt: nowMs + remSecs * 1000 });
        return new Response(body, {
          status: 200,
          headers: {
            "content-type": "application/json; charset=utf-8",
            "cache-control": "private, max-age=" + remSecs,
            "x-cache": "HIT-EDGE",
          },
        });
      }
    } catch {}
  }

  const nowSecs = Math.floor(nowMs / 1000);
  const cutoffs = {
    cutoff5m: nowSecs - 300,
    cutoff15m: nowSecs - 900,
    cutoff24h: nowSecs - 86400,
    cutoff48h: nowSecs - 48 * 3600,
    cutoff7d: nowSecs - 7 * 86400,
    cutoff14d: nowSecs - 14 * 86400,
    cutoff30d: nowSecs - 30 * 86400,
  };
  const day14Cutoff = new Date(cutoffs.cutoff14d * 1000).toISOString().slice(0, 10);

  const [dailyActiveRes, pingsRes, sessionsRes, recentLogsRes, ghMiniXsAll, ghLauncherAll] = await Promise.all([
    env.DB.prepare("SELECT day, install_id, mode, last_seen FROM daily_active").all(),
    env.DB.prepare("SELECT received_at, day, install_id, mode, event, launcher_version, minivi_version, gpu, vram_gb, ram_gb, res, upscaler, rt_mode, fg_mode, preset FROM pings WHERE received_at >= ? ORDER BY received_at DESC").bind(cutoffs.cutoff30d).all(),
    env.DB.prepare("SELECT received_at, install_id, minivi_version, gpu, vram_gb, ram_gb, res, rt_mode, fg_mode, preset, perf_source, duration_secs, avg_fps, min_fps, max_fps, cpu_submit_ms, gpu_busy_ms, peak_vram_mb, peak_shared_vram_mb, peak_ram_mb, peak_ws_mb, exit_status, dred_count, device_removed_count, fatal_error_count, crash_kind, crash_sig FROM sessions WHERE received_at >= ? ORDER BY received_at DESC").bind(cutoffs.cutoff30d).all(),
    env.DB.prepare("SELECT id, received_at, minivi_version, gpu, vram_gb, ram_gb, res, rt_mode, preset, duration_secs, avg_fps, exit_status, crash_kind, crash_sig, note, log_size_bytes FROM report_logs ORDER BY received_at DESC LIMIT 120").all(),
    fetchGithubDownloads("Androtim/MiniXS", 20),
    fetchGithubDownloads("Androtim/MiniXS-Launcher", 8),
  ]);

  const allPings = pingsRes?.results ?? [];
  const allSessions = sessionsRes?.results ?? [];
  const allLogs = recentLogsRes?.results ?? [];

  const v2Installs30d = new Set();
  const v1Installs30d = new Set();
  for (let i = 0; i < allPings.length; i++) {
    const r = allPings[i];
    if (r.mode === "telemetry") {
      if (isV2Version(r.minivi_version)) v2Installs30d.add(r.install_id);
      else if (r.minivi_version && r.minivi_version !== "none") v1Installs30d.add(r.install_id);
    }
  }
  let v2Sessions30d = 0, v1Sessions30d = 0;
  for (let i = 0; i < allSessions.length; i++) {
    if (isV2Version(allSessions[i].minivi_version)) v2Sessions30d++;
    else v1Sessions30d++;
  }
  let v2LogsCount = 0, v1LogsCount = 0;
  for (let i = 0; i < allLogs.length; i++) {
    if (isV2Version(allLogs[i].minivi_version)) v2LogsCount++;
    else v1LogsCount++;
  }
  const v2GhDls = ghMiniXsAll.filter(r => isV2Version(r.tag)).reduce((s, r) => s + (r.downloads || 0), 0);
  const v1GhDls = ghMiniXsAll.filter(r => !isV2Version(r.tag)).reduce((s, r) => s + (r.downloads || 0), 0);
  const eraCounts = {
    v2_installs_30d: v2Installs30d.size,
    v1_installs_30d: v1Installs30d.size,
    v2_sessions_30d: v2Sessions30d,
    v1_sessions_30d: v1Sessions30d,
    v2_logs: v2LogsCount,
    v1_logs: v1LogsCount,
    v2_gh_downloads: v2GhDls,
    v1_gh_downloads: v1GhDls,
  };
  const { activeInstalls, newByDay } = aggregateDailyActive(dailyActiveRes?.results ?? [], cutoffs, day14Cutoff);
  const ghLauncher = ghLauncherAll.slice(0, 6);
  const generatedAtIso = new Date(nowSecs * 1000).toISOString();
  const expiresAtMs = Date.now() + STATS_CACHE_TTL_SECS * 1000;

  const bodiesByEra = Object.create(null);
  const cachePuts = [];
  for (const targetEra of ["all", "v2", "v1"]) {
    const eraInstalls24h = new Set();
    const eraInstalls7d = new Set();
    const eraInstalls30d = new Set();
    for (let i = 0; i < allPings.length; i++) {
      const r = allPings[i];
      if (matchesEra(r.minivi_version, targetEra)) {
        eraInstalls30d.add(r.install_id);
        if (r.received_at >= cutoffs.cutoff7d) eraInstalls7d.add(r.install_id);
        if (r.received_at >= cutoffs.cutoff24h) eraInstalls24h.add(r.install_id);
      }
    }
    const filteredPings = targetEra === "all" ? allPings : allPings.filter(r => matchesEra(r.minivi_version, targetEra));
    const filteredSessions = targetEra === "all" ? allSessions : allSessions.filter(s => matchesEra(s.minivi_version, targetEra));
    const filteredLogs = (targetEra === "all" ? allLogs : allLogs.filter(l => matchesEra(l.minivi_version, targetEra))).slice(0, 25);
    const ghMiniXs = (targetEra === "all" ? ghMiniXsAll : ghMiniXsAll.filter(r => matchesEra(r.tag, targetEra)))
      .slice()
      .sort((a, b) => (b.published_at || "").localeCompare(a.published_at || ""))
      .slice(0, 10);

    const pingsAgg = aggregatePings(filteredPings, cutoffs, day14Cutoff);
    const sessionsAgg = aggregateSessions(filteredSessions, cutoffs.cutoff7d);

    const dailyTrend = pingsAgg.daily14d.map(r => ({
      day: r.day,
      active_pcs: r.active_pcs,
      new_pcs: newByDay[r.day] || 0,
      returning_pcs: Math.max(0, (r.active_pcs || 0) - (newByDay[r.day] || 0)),
      opens: r.opens,
      launches: r.launches,
    }));

    const eraBody = JSON.stringify({
      generated_at: generatedAtIso,
      era: targetEra,
      era_counts: eraCounts,
      era_active: {
        "24h": eraInstalls24h.size,
        "7d": eraInstalls7d.size,
        "30d": eraInstalls30d.size,
      },
      retention_days: RETENTION_DAYS,
      active_installs: activeInstalls,
      lab_launches: { "24h": pingsAgg.lab24h, "30d": pingsAgg.lab30d, by_build_30d: pingsAgg.labByBuild },
      engagement: {
        playtime_30d: sessionsAgg.playtime_30d,
        hourly_48h: pingsAgg.hourly48h,
        peak_hours_utc: pingsAgg.peakHoursUtc,
        daily_14d: dailyTrend,
      },
      performance_30d: {
        summary: sessionsAgg.summary,
        by_build: sessionsAgg.by_build,
        by_rig_tier: sessionsAgg.by_rig_tier,
        by_build_rig: sessionsAgg.by_build_rig,
        by_gpu: sessionsAgg.by_gpu,
        recent_sessions: sessionsAgg.recent_sessions,
        top_crashes_7d: sessionsAgg.top_crashes_7d,
      },
      breakdowns_30d: pingsAgg.breakdowns_30d,
      recent_pings: pingsAgg.recentPings,
      github_releases: { minixs: ghMiniXs, minivi: ghMiniXs, all_engine: ghMiniXsAll.slice(0, 10), launcher: ghLauncher },
      recent_logs: filteredLogs,
    }, null, 2);

    bodiesByEra[targetEra] = eraBody;
    statsMemCache.set(targetEra, { body: eraBody, expiresAt: expiresAtMs });
    if (ctx?.waitUntil) {
      cachePuts.push(
        caches.default.put(
          new Request(STATS_CACHE_KEY_PREFIX + targetEra),
          new Response(eraBody, {
            status: 200,
            headers: {
              "content-type": "application/json; charset=utf-8",
              "cache-control": "public, max-age=" + STATS_CACHE_TTL_SECS,
            },
          })
        ).catch(() => {})
      );
    }
  }
  if (ctx?.waitUntil && cachePuts.length) {
    ctx.waitUntil(Promise.all(cachePuts));
  }

  const body = bodiesByEra[era];
  return new Response(body, {
    status: 200,
    headers: {
      "content-type": "application/json; charset=utf-8",
      "cache-control": "private, max-age=" + STATS_CACHE_TTL_SECS,
      "x-cache": fresh ? "BYPASS" : "MISS",
    },
  });
}

async function pruneOldRows(env) {
  const cutoff = Math.floor(Date.now() / 1000) - RETENTION_DAYS * 86400;
  const [pRes, sRes] = await env.DB.batch([
    env.DB.prepare("DELETE FROM pings WHERE received_at < ?").bind(cutoff),
    env.DB.prepare("DELETE FROM sessions WHERE received_at < ?").bind(cutoff),
    env.DB.prepare("DELETE FROM report_logs WHERE received_at < ?").bind(Math.floor(Date.now() / 1000) - LOG_RETENTION_DAYS * 86400),
    env.DB.prepare("UPDATE tester_applications SET pending_claim_key = NULL WHERE pending_claim_key IS NOT NULL AND received_at < ?").bind(Math.floor(Date.now() / 1000) - 14 * 86400),
    env.DB.prepare("DELETE FROM session_rate_limits WHERE received_at < ?").bind(Math.floor(Date.now() / 1000) - 2 * 86400),
  ]);
  console.log(JSON.stringify({
    event: "retention_prune",
    retention_days: RETENTION_DAYS,
    cutoff_unix: cutoff,
    pings_deleted: pRes?.meta?.changes ?? 0,
    sessions_deleted: sRes?.meta?.changes ?? 0,
  }));
}

async function getOnlineCountCached(env, ctx) {
  const nowMs = Date.now();
  if (onlineMemCache && nowMs < onlineMemCache.expiresAt) {
    try {
      const parsed = JSON.parse(onlineMemCache.body);
      if (typeof parsed.online === "number") return parsed.online;
    } catch {}
  }
  const cacheReq = new Request(ONLINE_CACHE_KEY);
  try {
    const edgeHit = await caches.default.match(cacheReq);
    if (edgeHit) {
      const body = await edgeHit.text();
      const ageSecs = Number(edgeHit.headers.get("age") || 0) || 0;
      const remSecs = Math.max(5, ONLINE_CACHE_TTL_SECS - ageSecs);
      onlineMemCache = { body, expiresAt: nowMs + remSecs * 1000 };
      const parsed = JSON.parse(body);
      if (typeof parsed.online === "number") return parsed.online;
    }
  } catch {}
  const nowSecs = Math.floor(nowMs / 1000);
  const cutoff = nowSecs - ONLINE_WINDOW_SECS;
  const row = await env.DB.prepare(
    "SELECT COUNT(DISTINCT install_id) AS online FROM daily_active WHERE last_seen >= ?"
  ).bind(cutoff).first();
  const count = row?.online ?? 0;
  const body = JSON.stringify({ online: count, window_secs: ONLINE_WINDOW_SECS });
  onlineMemCache = { body, expiresAt: Date.now() + ONLINE_CACHE_TTL_SECS * 1000 };
  const respHeaders = {
    "content-type": "application/json; charset=utf-8",
    "cache-control": "public, max-age=" + ONLINE_CACHE_TTL_SECS,
    "access-control-allow-origin": "*",
  };
  if (ctx?.waitUntil) {
    ctx.waitUntil(
      caches.default.put(cacheReq, new Response(body, { status: 200, headers: respHeaders })).catch(() => {})
    );
  }
  return count;
}

async function handleOnline(env, ctx) {
  const nowMs = Date.now();
  if (onlineMemCache && nowMs < onlineMemCache.expiresAt) {
    return new Response(onlineMemCache.body, {
      status: 200,
      headers: {
        "content-type": "application/json; charset=utf-8",
        "cache-control": "public, max-age=" + ONLINE_CACHE_TTL_SECS,
        "access-control-allow-origin": "*",
        "x-cache": "HIT-MEMORY",
      },
    });
  }

  const cacheReq = new Request(ONLINE_CACHE_KEY);
  try {
    const edgeHit = await caches.default.match(cacheReq);
    if (edgeHit) {
      const body = await edgeHit.text();
      const ageSecs = Number(edgeHit.headers.get("age") || 0) || 0;
      const remSecs = Math.max(5, ONLINE_CACHE_TTL_SECS - ageSecs);
      onlineMemCache = { body, expiresAt: nowMs + remSecs * 1000 };
      return new Response(body, {
        status: 200,
        headers: {
          "content-type": "application/json; charset=utf-8",
          "cache-control": "public, max-age=" + ONLINE_CACHE_TTL_SECS,
          "access-control-allow-origin": "*",
          "x-cache": "HIT-EDGE",
        },
      });
    }
  } catch {}

  const nowSecs = Math.floor(nowMs / 1000);
  const cutoff = nowSecs - ONLINE_WINDOW_SECS;
  const row = await env.DB.prepare(
    "SELECT COUNT(DISTINCT install_id) AS online FROM daily_active WHERE last_seen >= ?"
  ).bind(cutoff).first();
  const body = JSON.stringify({ online: row?.online ?? 0, window_secs: ONLINE_WINDOW_SECS });
  onlineMemCache = { body, expiresAt: Date.now() + ONLINE_CACHE_TTL_SECS * 1000 };

  const respHeaders = {
    "content-type": "application/json; charset=utf-8",
    "cache-control": "public, max-age=" + ONLINE_CACHE_TTL_SECS,
    "access-control-allow-origin": "*",
  };
  if (ctx?.waitUntil) {
    ctx.waitUntil(
      caches.default.put(cacheReq, new Response(body, { status: 200, headers: respHeaders })).catch(() => {})
    );
  }
  return new Response(body, {
    status: 200,
    headers: { ...respHeaders, "x-cache": "MISS" },
  });
}


const ALLOWED_FEEDBACK_CATEGORIES = new Set(["crash", "visual", "perf", "latency", "input", "launcher", "suggestion"]);
const ALLOWED_FEEDBACK_SEVERITIES = new Set(["blocker", "high", "medium", "low"]);
const ALLOWED_FEEDBACK_REPRO = new Set(["always", "sometimes", "once"]);
const ALLOWED_FEEDBACK_STATUS = new Set(["open", "triaged", "fixed", "wontfix"]);
const MAX_FEEDBACK_PER_KEY_HOUR = 30;

function scrubFreeText(val, maxLen) {
  if (typeof val !== "string") return null;
  let s = val.replace(/\r\n/g, "\n").trim();
  if (!s) return null;
  s = s
    .replace(/[A-Za-z]:\\Users\\[^\\\s"'<>|]+/gi, "<USER>")
    .replace(/\/(?:Users|home)\/[^/\s"'<>|]+/gi, "<USER>")
    .replace(/\\\\[A-Za-z0-9._-]+\\[^\s"'<>|]+/g, "<UNC>");
  if (s.length > maxLen) s = s.slice(0, maxLen);
  return s.trim() || null;
}

async function sha256Hex(input) {
  const bytes = new TextEncoder().encode(input);
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, "0")).join("");
}

function generateTesterKey() {
  const bytes = new Uint8Array(12);
  crypto.getRandomValues(bytes);
  return "mvi_t_" + Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");
}

function extractTesterKey(request, bodyKey = null) {
  const h = request.headers.get("x-tester-key")?.trim();
  if (h) return h;
  const auth = request.headers.get("authorization") ?? "";
  if (auth.startsWith("Bearer ")) {
    const t = auth.slice(7).trim();
    if (t.startsWith("mvi_t_")) return t;
  }
  if (typeof bodyKey === "string" && bodyKey.trim()) return bodyKey.trim();
  return null;
}

async function authenticateTesterKey(request, env, bodyKey = null) {
  const raw = extractTesterKey(request, bodyKey);
  if (!raw || !raw.startsWith("mvi_t_") || raw.length < 16 || raw.length > 96) {
    return { ok: false, status: 401, error: "invalid_tester_key" };
  }
  const hash = await sha256Hex(raw);
  const row = await env.DB.prepare(
    "SELECT id, key_prefix, tester_name, role, gpu_hint, active, report_count FROM tester_keys WHERE key_hash = ?"
  ).bind(hash).first();
  if (!row) return { ok: false, status: 401, error: "invalid_tester_key" };
  if (!row.active) return { ok: false, status: 403, error: "tester_key_revoked" };
  return { ok: true, key: row };
}

function buildAutoGpuHint(gpu, vramGb, ramGb) {
  if (!gpu) return null;
  let s = gpu;
  if (vramGb != null) s += " " + vramGb + "G";
  if (ramGb != null) s += " / " + ramGb + "G RAM";
  return s.slice(0, 80);
}

async function handleTesterVerify(request, env) {
  let body = null;
  if (request.method === "POST") {
    try { body = await request.json(); } catch {}
  }
  const auth = await authenticateTesterKey(request, env, body?.tester_key ?? null);
  if (!auth.ok) return jsonResponse({ ok: false, error: auth.error }, auth.status);
  const nowSecs = Math.floor(Date.now() / 1000);
  const detectedHint = buildAutoGpuHint(
    cleanString(body?.gpu, 60),
    cleanInt(body?.vram_gb, 0, 256),
    cleanInt(body?.ram_gb, 0, 2048)
  );
  const finalHint = detectedHint || auth.key.gpu_hint || null;
  if (detectedHint) {
    await env.DB.prepare("UPDATE tester_keys SET last_used_at = ?, gpu_hint = ? WHERE id = ?")
      .bind(nowSecs, detectedHint, auth.key.id).run();
  } else {
    await env.DB.prepare("UPDATE tester_keys SET last_used_at = ? WHERE id = ?")
      .bind(nowSecs, auth.key.id).run();
  }
  return jsonResponse({
    ok: true,
    tester_name: auth.key.tester_name,
    role: auth.key.role,
    gpu_hint: finalHint,
    report_count: auth.key.report_count ?? 0,
  });
}

const PUBLIC_FEED_TTL_SECS = 120;
const MAX_FEEDBACK_IMAGES = 3;
const MAX_FEEDBACK_IMAGE_BYTES = 350 * 1024;
const MAX_TOTAL_FEEDBACK_IMAGE_BYTES = 500 * 1024 * 1024;
const ALLOWED_IMAGE_TYPES = new Set(["image/jpeg", "image/webp", "image/png"]);

function decodeImageBase64(input) {
  if (typeof input !== "string") return null;
  let b64 = input.trim();
  let dataUrlType = null;
  const dataPrefix = b64.match(/^data:(image\/[a-z0-9.+-]+);base64,/i);
  if (dataPrefix) {
    dataUrlType = dataPrefix[1].toLowerCase();
    b64 = b64.slice(dataPrefix[0].length);
  }
  b64 = b64.replace(/\s+/g, "");
  if (!b64 || b64.length > Math.ceil(MAX_FEEDBACK_IMAGE_BYTES * 1.45)) return null;
  let binStr;
  try {
    binStr = atob(b64);
  } catch {
    return null;
  }
  const len = binStr.length;
  if (len < 16 || len > MAX_FEEDBACK_IMAGE_BYTES) return null;
  const bytes = new Uint8Array(len);
  for (let i = 0; i < len; i++) bytes[i] = binStr.charCodeAt(i);
  let detected = null;
  if (bytes[0] === 0xFF && bytes[1] === 0xD8 && bytes[2] === 0xFF) {
    detected = "image/jpeg";
  } else if (
    bytes[0] === 0x89 && bytes[1] === 0x50 && bytes[2] === 0x4E && bytes[3] === 0x47 &&
    bytes[4] === 0x0D && bytes[5] === 0x0A && bytes[6] === 0x1A && bytes[7] === 0x0A
  ) {
    detected = "image/png";
  } else if (
    bytes[0] === 0x52 && bytes[1] === 0x49 && bytes[2] === 0x46 && bytes[3] === 0x46 &&
    bytes[8] === 0x57 && bytes[9] === 0x45 && bytes[10] === 0x42 && bytes[11] === 0x50
  ) {
    detected = "image/webp";
  }
  if (!detected || !ALLOWED_IMAGE_TYPES.has(detected)) return null;
  return { contentType: detected, dataUrlType, bytesLength: len, cleanBase64: b64 };
}

function parseFeedbackImages(rawImages) {
  if (!Array.isArray(rawImages) || !rawImages.length) return { ok: true, images: [] };
  if (rawImages.length > MAX_FEEDBACK_IMAGES) {
    return { ok: false, error: "too_many_images" };
  }
  const parsed = [];
  for (const item of rawImages) {
    const rawStr = typeof item === "string" ? item : (item?.data_base64 ?? item?.data ?? item?.base64);
    const decoded = decodeImageBase64(rawStr);
    if (!decoded) return { ok: false, error: "invalid_or_oversized_image" };
    const width = cleanInt(item?.width, 1, 8192);
    const height = cleanInt(item?.height, 1, 8192);
    parsed.push({
      content_type: decoded.contentType,
      width,
      height,
      bytes: decoded.bytesLength,
      data_base64: decoded.cleanBase64,
    });
  }
  return { ok: true, images: parsed };
}

async function loadFeedbackImagesMap(env, feedbackIds) {
  const map = new Map();
  if (!Array.isArray(feedbackIds) || !feedbackIds.length) return map;
  const cleanIds = feedbackIds.filter(id => Number.isInteger(id) && id > 0);
  if (!cleanIds.length) return map;
  try {
    const placeholders = cleanIds.map(() => "?").join(",");
    const res = await env.DB.prepare(
      "SELECT id, feedback_id, content_type, width, height, bytes FROM tester_feedback_images WHERE feedback_id IN (" + placeholders + ") ORDER BY id ASC"
    ).bind(...cleanIds).all();
    for (const row of (res?.results ?? [])) {
      const list = map.get(row.feedback_id) || [];
      list.push({
        id: row.id,
        url: "/tester/feedback/image/" + row.id,
        content_type: row.content_type,
        width: row.width ?? null,
        height: row.height ?? null,
        bytes: row.bytes,
      });
      map.set(row.feedback_id, list);
    }
  } catch {
    // Table may not exist yet in older dev DBs; fail gracefully
  }
  return map;
}

async function pruneFeedbackImagesIfNeeded(env) {
  try {
    const tot = await env.DB.prepare("SELECT COALESCE(SUM(bytes), 0) AS total FROM tester_feedback_images").first();
    if ((tot?.total ?? 0) <= MAX_TOTAL_FEEDBACK_IMAGE_BYTES) return;
    await env.DB.prepare(
      "DELETE FROM tester_feedback_images WHERE id IN (SELECT id FROM tester_feedback_images ORDER BY received_at ASC, id ASC LIMIT 50)"
    ).run();
  } catch {}
}

async function handleGetFeedbackImage(env, idStr) {
  const id = Number(idStr);
  if (!Number.isInteger(id) || id <= 0) {
    return jsonResponse({ ok: false, error: "invalid_image_id" }, 400);
  }
  const row = await env.DB.prepare(
    "SELECT content_type, data_base64 FROM tester_feedback_images WHERE id = ?"
  ).bind(id).first();
  if (!row || !row.data_base64) {
    return new Response("Not Found", { status: 404, headers: { "access-control-allow-origin": "*" } });
  }
  const binStr = atob(row.data_base64);
  const bytes = new Uint8Array(binStr.length);
  for (let i = 0; i < binStr.length; i++) bytes[i] = binStr.charCodeAt(i);
  return new Response(bytes, {
    status: 200,
    headers: {
      "content-type": row.content_type || "image/jpeg",
      "cache-control": "public, max-age=604800, immutable",
      "x-content-type-options": "nosniff",
      "access-control-allow-origin": "*",
    },
  });
}

function deriveQuickTitle(details) {
  if (!details) return "Tester report";
  const firstLine = details.split(/\r?\n/).map(s => s.trim()).find(Boolean) || details.trim();
  if (firstLine.length <= 96) return firstLine;
  return firstLine.slice(0, 93).trimEnd() + "...";
}

const PUBLIC_FEED_CACHE_KEY = "https://minivi-launcher-telemetry.cache/tester-public-feed-v2";
let publicFeedMemCache = null;

async function handleTesterPublicFeed(env, ctx) {
  const nowMs = Date.now();
  if (publicFeedMemCache && nowMs < publicFeedMemCache.expiresAt) {
    return new Response(publicFeedMemCache.body, {
      status: 200,
      headers: {
        "content-type": "application/json; charset=utf-8",
        "cache-control": "public, max-age=" + PUBLIC_FEED_TTL_SECS,
        "access-control-allow-origin": "*",
        "x-cache": "MEM",
      },
    });
  }
  const cacheReq = new Request(PUBLIC_FEED_CACHE_KEY, { method: "GET" });
  const cached = await caches.default.match(cacheReq);
  if (cached) {
    const text = await cached.text();
    publicFeedMemCache = { body: text, expiresAt: nowMs + PUBLIC_FEED_TTL_SECS * 1000 };
    return new Response(text, {
      status: 200,
      headers: {
        "content-type": "application/json; charset=utf-8",
        "cache-control": "public, max-age=" + PUBLIC_FEED_TTL_SECS,
        "access-control-allow-origin": "*",
        "x-cache": "EDGE",
      },
    });
  }
  const rows = await env.DB.prepare(
    "SELECT id, received_at, tester_name, show_name, category, severity, repro, title, details, location, status, admin_note, minivi_version, gpu, vram_gb, ram_gb, res, rt_mode, fg_mode, avg_fps FROM tester_feedback WHERE status IN ('open', 'triaged', 'fixed') ORDER BY received_at DESC LIMIT 50"
  ).all();
  const fbList = rows?.results ?? [];
  const imgMap = await loadFeedbackImagesMap(env, fbList.map(r => r.id));
  const reports = fbList.map(r => ({
    id: r.id,
    received_at: r.received_at,
    author: r.show_name ? r.tester_name : "Verified Tester",
    is_anonymous: !r.show_name,
    category: r.category,
    severity: r.severity,
    repro: r.repro,
    title: r.title,
    details: r.details,
    location: r.location,
    status: r.status,
    admin_note: r.admin_note,
    minivi_version: r.minivi_version,
    gpu: r.gpu,
    vram_gb: r.vram_gb,
    ram_gb: r.ram_gb,
    res: r.res,
    rt_mode: r.rt_mode,
    fg_mode: r.fg_mode,
    avg_fps: r.avg_fps,
    images: imgMap.get(r.id) ?? [],
  }));
  const body = JSON.stringify({ ok: true, reports });
  publicFeedMemCache = { body, expiresAt: nowMs + PUBLIC_FEED_TTL_SECS * 1000 };
  const respHeaders = {
    "content-type": "application/json; charset=utf-8",
    "cache-control": "public, max-age=" + PUBLIC_FEED_TTL_SECS,
    "access-control-allow-origin": "*",
  };
  if (ctx?.waitUntil) {
    ctx.waitUntil(
      caches.default.put(cacheReq, new Response(body, { status: 200, headers: respHeaders })).catch(() => {})
    );
  }
  return new Response(body, { status: 200, headers: { ...respHeaders, "x-cache": "MISS" } });
}

async function handleTesterProfile(request, env, ctx) {
  let body;
  try { body = await request.json(); } catch { return jsonResponse({ ok: false, error: "invalid_json" }, 400); }
  if (!body || typeof body !== "object") return jsonResponse({ ok: false, error: "invalid_json" }, 400);
  const auth = await authenticateTesterKey(request, env, body.tester_key ?? null);
  if (!auth.ok) return jsonResponse({ ok: false, error: auth.error }, auth.status);

  const rawName = typeof body.tester_name === "string"
    ? body.tester_name.replace(/[\r\n\t]+/g, " ").replace(/\s+/g, " ").trim()
    : "";
  const cleaned = scrubFreeText(rawName, 40);
  if (!cleaned || cleaned.length < 2 || cleaned.length > 40) {
    return jsonResponse({ ok: false, error: "invalid_tester_name" }, 400);
  }
  const nowSecs = Math.floor(Date.now() / 1000);
  await env.DB.prepare("UPDATE tester_keys SET tester_name = ?, last_used_at = ? WHERE id = ?")
    .bind(cleaned, nowSecs, auth.key.id).run();
  await env.DB.prepare("UPDATE tester_feedback SET tester_name = ? WHERE tester_key_id = ?")
    .bind(cleaned, auth.key.id).run();
  publicFeedMemCache = null;
  if (ctx?.waitUntil) {
    ctx.waitUntil(caches.default.delete(new Request(PUBLIC_FEED_CACHE_KEY, { method: "GET" })).catch(() => {}));
  }
  invalidateAdminTesterCache(ctx);
  return jsonResponse({
    ok: true,
    tester_name: cleaned,
    role: auth.key.role,
    gpu_hint: auth.key.gpu_hint ?? null,
    report_count: auth.key.report_count ?? 0,
  });
}

async function handleTesterMyReports(request, env) {
  const auth = await authenticateTesterKey(request, env);
  if (!auth.ok) return jsonResponse({ ok: false, error: auth.error }, auth.status);
  const rows = await env.DB.prepare(
    "SELECT id, received_at, show_name, category, severity, repro, title, details, location, status, admin_note, minivi_version, gpu, vram_gb, res, rt_mode, report_log_id FROM tester_feedback WHERE tester_key_id = ? ORDER BY received_at DESC LIMIT 25"
  ).bind(auth.key.id).all();
  const myList = rows?.results ?? [];
  const imgMap = await loadFeedbackImagesMap(env, myList.map(r => r.id));
  return jsonResponse({
    ok: true,
    tester_name: auth.key.tester_name,
    reports: myList.map(r => ({ ...r, show_name: !!r.show_name, images: imgMap.get(r.id) ?? [] })),
  });
}

async function handleTesterFeedback(request, env, ctx) {
  let body;
  try { body = await request.json(); } catch { return jsonResponse({ ok: false, error: "invalid_json" }, 400); }
  if (!body || typeof body !== "object") return jsonResponse({ ok: false, error: "invalid_json" }, 400);

  const auth = await authenticateTesterKey(request, env, body.tester_key ?? null);
  if (!auth.ok) return jsonResponse({ ok: false, error: auth.error }, auth.status);

  const nowSecs = Math.floor(Date.now() / 1000);
  const recent = await env.DB.prepare(
    "SELECT COUNT(*) AS n FROM tester_feedback WHERE tester_key_id = ? AND received_at >= ?"
  ).bind(auth.key.id, nowSecs - 3600).first();
  if ((recent?.n ?? 0) >= MAX_FEEDBACK_PER_KEY_HOUR) {
    return jsonResponse({ ok: false, error: "rate_limited" }, 429);
  }

  const catRaw = typeof body.category === "string" ? body.category.trim().toLowerCase() : "visual";
  const category = ALLOWED_FEEDBACK_CATEGORIES.has(catRaw) ? catRaw : "visual";
  const sevRaw = typeof body.severity === "string" ? body.severity.trim().toLowerCase() : "medium";
  const severity = ALLOWED_FEEDBACK_SEVERITIES.has(sevRaw) ? sevRaw : "medium";
  const reproRaw = typeof body.repro === "string" ? body.repro.trim().toLowerCase() : "sometimes";
  const repro = ALLOWED_FEEDBACK_REPRO.has(reproRaw) ? reproRaw : "sometimes";

  const imgParsed = parseFeedbackImages(body.images);
  if (!imgParsed.ok) return jsonResponse({ ok: false, error: imgParsed.error }, 400);
  const uploadedImages = imgParsed.images;
  const reportMode = typeof body.report_mode === "string" && body.report_mode.trim().toLowerCase() === "quick" ? "quick" : "detailed";
  const details = scrubFreeText(body.details, 4000);
  const minDetailsLen = (reportMode === "quick" || uploadedImages.length > 0) ? 4 : 10;
  if (!details || details.length < minDetailsLen) return jsonResponse({ ok: false, error: "details_too_short" }, 400);
  const rawTitle = scrubFreeText(body.title, 140);
  const title = (rawTitle && rawTitle.length >= 3) ? rawTitle : deriveQuickTitle(details);

  const location = scrubFreeText(body.location, 140);
  const rawInstallId = cleanString(body.install_id, 64)?.toLowerCase() ?? null;
  const installId = rawInstallId && UUID_V4_RE.test(rawInstallId) ? rawInstallId : null;
  const launcherVersion = cleanString(body.launcher_version, 24);
  const miniviVersion = cleanString(body.minixs_version ?? body.minivi_version, 40);
  const gpu = cleanString(body.gpu, 80);
  const vramGb = cleanInt(body.vram_gb, 0, 256);
  const cpu = cleanString(body.cpu, 80);
  const ramGb = cleanInt(body.ram_gb, 0, 2048);
  const os = cleanString(body.os, 48);
  const driver = cleanString(body.driver, 48);
  const consoleRaw = cleanString(body.console, 16);
  const consoleMode = consoleRaw && ALLOWED_CONSOLES.has(consoleRaw) ? consoleRaw : null;
  const res = cleanString(body.res, 24);
  const upscaler = cleanString(body.upscaler, 32);
  const rtRaw = cleanString(body.rt_mode, 16);
  const rtMode = rtRaw && ALLOWED_RT.has(rtRaw) ? rtRaw : null;
  const fgMode = cleanString(body.fg_mode, 24);
  const presetRaw = cleanString(body.preset, 32);
  const preset = presetRaw && ALLOWED_PRESETS.has(presetRaw) ? presetRaw : null;
  const avgFps = cleanFloat(body.avg_fps, 0, 1000);
  const durationSecs = cleanInt(body.duration_secs, 0, 86400);
  const exitStatus = cleanString(body.exit_status, 32)?.toLowerCase() ?? null;
  const rawCrashSig = cleanString(body.crash_sig, 96);
  const crashSig = rawCrashSig ? rawCrashSig.replace(/[A-Za-z]:\\[^\s]+/g, "<path>").replace(/\\\\[^\s]+/g, "<unc>").slice(0, 96) : null;
  const switches = scrubFreeText(body.switches, 1000);

  let reportLogId = cleanInt(body.report_log_id, 1, 2147483647);
  if (!reportLogId && typeof body.log_text === "string" && body.log_text.trim().length >= 32) {
    const scrubbedLog = scrubLogPii(body.log_text);
    if (scrubbedLog && scrubbedLog.length >= 32) {
      const logSizeBytes = new TextEncoder().encode(scrubbedLog).length;
      const logNote = ("[Tester: " + auth.key.tester_name + "] " + title).slice(0, 240);
      const logIns = await env.DB.prepare(
        "INSERT INTO report_logs (received_at, install_id, launcher_version, minivi_version, gpu, vram_gb, cpu, ram_gb, res, rt_mode, preset, duration_secs, avg_fps, exit_status, crash_kind, crash_sig, note, log_size_bytes, log_text) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
      ).bind(
        nowSecs, installId ?? "00000000-0000-4000-8000-000000000000", launcherVersion, miniviVersion,
        gpu, vramGb, cpu, ramGb, res, rtMode, preset, durationSecs, avgFps, exitStatus,
        null, crashSig, logNote, logSizeBytes, scrubbedLog
      ).run();
      reportLogId = logIns?.meta?.last_row_id ?? null;
    }
  }

  const showName = body.show_name === true ? 1 : 0;
  const ins = await env.DB.prepare(
    "INSERT INTO tester_feedback (received_at, tester_key_id, tester_name, show_name, install_id, category, severity, repro, title, details, location, status, report_log_id, launcher_version, minivi_version, gpu, vram_gb, cpu, ram_gb, os, driver, console, res, upscaler, rt_mode, fg_mode, preset, avg_fps, duration_secs, exit_status, crash_sig, switches) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'open', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
  ).bind(
    nowSecs, auth.key.id, auth.key.tester_name, showName, installId, category, severity, repro,
    title, details, location, reportLogId,
    launcherVersion, miniviVersion, gpu, vramGb, cpu, ramGb, os, driver,
    consoleMode, res, upscaler, rtMode, fgMode, preset, avgFps, durationSecs,
    exitStatus, crashSig, switches
  ).run();
  const feedbackId = ins?.meta?.last_row_id ?? null;
  const savedImages = [];
  if (feedbackId && uploadedImages.length > 0) {
    for (const img of uploadedImages) {
      const imgIns = await env.DB.prepare(
        "INSERT INTO tester_feedback_images (feedback_id, received_at, content_type, width, height, bytes, data_base64) VALUES (?, ?, ?, ?, ?, ?, ?)"
      ).bind(feedbackId, nowSecs, img.content_type, img.width, img.height, img.bytes, img.data_base64).run();
      const imgId = imgIns?.meta?.last_row_id ?? null;
      if (imgId) {
        savedImages.push({
          id: imgId,
          url: "/tester/feedback/image/" + imgId,
          content_type: img.content_type,
          width: img.width,
          height: img.height,
          bytes: img.bytes,
        });
      }
    }
    if (ctx?.waitUntil) ctx.waitUntil(pruneFeedbackImagesIfNeeded(env));
  }
  publicFeedMemCache = null;
  if (ctx?.waitUntil) {
    ctx.waitUntil(caches.default.delete(new Request(PUBLIC_FEED_CACHE_KEY, { method: "GET" })).catch(() => {}));
  }
  invalidateAdminTesterCache(ctx);

  const autoHint = buildAutoGpuHint(gpu, vramGb, ramGb);
  if (autoHint) {
    await env.DB.prepare(
      "UPDATE tester_keys SET last_used_at = ?, gpu_hint = ?, report_count = COALESCE(report_count, 0) + 1 WHERE id = ?"
    ).bind(nowSecs, autoHint, auth.key.id).run();
  } else {
    await env.DB.prepare(
      "UPDATE tester_keys SET last_used_at = ?, report_count = COALESCE(report_count, 0) + 1 WHERE id = ?"
    ).bind(nowSecs, auth.key.id).run();
  }

  return jsonResponse({
    ok: true,
    id: feedbackId,
    report_log_id: reportLogId,
    tester_name: auth.key.tester_name,
    status: "open",
    images: savedImages,
  });
}

async function handleTesterApply(request, env, ctx) {
  const parsedApply = await readJsonWithLimit(request, 16384);
  if (!parsedApply.ok) return jsonResponse({ ok: false, error: parsedApply.error }, parsedApply.status);
  const body = parsedApply.body;

  const contactHandle = scrubFreeText(body.contact_handle ?? body.username, 64);
  const desiredName = scrubFreeText(body.desired_name ?? body.tester_name, 40);
  const reason = scrubFreeText(body.reason, 1500);
  if (!contactHandle || contactHandle.length < 2) return jsonResponse({ ok: false, error: "contact_handle_required" }, 400);
  if (!desiredName || desiredName.length < 2) return jsonResponse({ ok: false, error: "desired_name_required" }, 400);
  if (!reason || reason.length < 10) return jsonResponse({ ok: false, error: "reason_too_short" }, 400);

  const buildsTested = cleanInt(body.builds_tested, 0, 1000) ?? 0;
  const testsRun = cleanInt(body.tests_run, 0, 100000) ?? 0;
  const portwatchReports = cleanInt(body.portwatch_reports, 0, 10000) ?? 0;
  const hasRunMiniVi = body.has_run_minivi === true || body.has_run_minivi === 1 ? 1 : 0;

  const rawInstallId = cleanString(body.install_id, 64)?.toLowerCase() ?? null;
  const installId = rawInstallId && UUID_V4_RE.test(rawInstallId) ? rawInstallId : null;
  const cfIp = request.headers.get("cf-connecting-ip") || "";
  const ipHash = cfIp ? (await sha256Hex("app-ip-v1:" + cfIp)).slice(0, 32) : null;
  const nowSecs = Math.floor(Date.now() / 1000);
  const dayAgo = nowSecs - 86400;

  if (installId) {
    const r1 = await env.DB.prepare(
      "SELECT COUNT(*) AS n FROM tester_applications WHERE install_id = ? AND received_at >= ?"
    ).bind(installId, dayAgo).first();
    if ((r1?.n ?? 0) >= 2) return jsonResponse({ ok: false, error: "rate_limited" }, 429);
  }
  if (ipHash) {
    const r2 = await env.DB.prepare(
      "SELECT COUNT(*) AS n FROM tester_applications WHERE ip_hash = ? AND received_at >= ?"
    ).bind(ipHash, dayAgo).first();
    if ((r2?.n ?? 0) >= 3) return jsonResponse({ ok: false, error: "rate_limited" }, 429);
  }

  const gpu = cleanString(body.gpu, 80);
  const vramGb = cleanInt(body.vram_gb, 0, 256);
  const ramGb = cleanInt(body.ram_gb, 0, 2048);
  const cpu = cleanString(body.cpu, 80);
  const os = cleanString(body.os, 48);
  const launcherVersion = cleanString(body.launcher_version, 24);

  const ins = await env.DB.prepare(
    "INSERT INTO tester_applications (received_at, install_id, ip_hash, contact_handle, desired_name, builds_tested, tests_run, portwatch_reports, has_run_minivi, reason, gpu, vram_gb, ram_gb, cpu, os, launcher_version, status) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending')"
  ).bind(
    nowSecs, installId, ipHash, contactHandle, desiredName, buildsTested, testsRun,
    portwatchReports, hasRunMiniVi, reason, gpu, vramGb, ramGb, cpu, os, launcherVersion
  ).run();

  invalidateAdminTesterCache(ctx);
  return jsonResponse({
    ok: true,
    id: ins?.meta?.last_row_id ?? null,
    status: "pending",
  });
}

async function handleTesterClaim(request, env, ctx) {
  const parsedClaim = await readJsonWithLimit(request, 4096);
  if (!parsedClaim.ok) return jsonResponse({ ok: false, error: parsedClaim.error }, parsedClaim.status);
  const body = parsedClaim.body;
  const installId = cleanString(body.install_id, 64)?.toLowerCase() ?? null;
  if (!installId || !UUID_V4_RE.test(installId)) return jsonResponse({ ok: false, error: "invalid_install_id" }, 400);

  const app = await env.DB.prepare(
    "SELECT id, status, desired_name, gpu, vram_gb, ram_gb, issued_key_id, pending_claim_key, claimed_at, received_at FROM tester_applications WHERE install_id = ? ORDER BY received_at DESC LIMIT 1"
  ).bind(installId).first();
  if (!app) {
    return jsonResponse({ ok: true, status: "none", claimed: false });
  }
  const st = String(app.status || "pending");
  if (st !== "approved") {
    return jsonResponse({ ok: true, status: st, claimed: false });
  }
  if (!app.pending_claim_key) {
    return jsonResponse({ ok: true, status: "approved", claimed: false, already_claimed: true });
  }
  // Ensure the issued key is still active before handing it out
  if (app.issued_key_id) {
    const kRow = await env.DB.prepare("SELECT active, tester_name, gpu_hint FROM tester_keys WHERE id = ?").bind(app.issued_key_id).first();
    if (!kRow || !kRow.active) {
      await env.DB.prepare("UPDATE tester_applications SET pending_claim_key = NULL WHERE id = ?").bind(app.id).run();
      return jsonResponse({ ok: true, status: "approved", claimed: false, revoked: true });
    }
    const nowSecs = Math.floor(Date.now() / 1000);
    const upd = await env.DB.prepare(
      "UPDATE tester_applications SET pending_claim_key = NULL, claimed_at = ? WHERE id = ? AND pending_claim_key IS NOT NULL"
    ).bind(nowSecs, app.id).run();
    if ((upd?.meta?.changes ?? 0) !== 1) {
      return jsonResponse({ ok: true, status: "approved", claimed: false, already_claimed: true });
    }
    invalidateAdminTesterCache(ctx);
    return jsonResponse({
      ok: true,
      status: "approved",
      claimed: true,
      key: app.pending_claim_key,
      tester_name: kRow.tester_name || scrubFreeText(app.desired_name, 40) || "Tester",
      gpu_hint: kRow.gpu_hint || buildAutoGpuHint(app.gpu, app.vram_gb, app.ram_gb),
    });
  }
  return jsonResponse({ ok: true, status: "approved", claimed: false, already_claimed: true });
}

async function handleAdminApplicationAction(request, env, tail, ctx) {
  const auth = await checkAdminAuth(request, env, { requireCsrf: true });
  if (!auth.ok) return jsonResponse({ error: auth.error }, auth.status);
  const parts = tail.split("/").filter(Boolean);
  const id = Number(parts[0]);
  if (!Number.isInteger(id) || id <= 0) return jsonResponse({ error: "invalid_id" }, 400);
  const action = parts[1] || "";

  if (request.method === "DELETE") {
    await env.DB.prepare("DELETE FROM tester_applications WHERE id = ?").bind(id).run();
    invalidateAdminTesterCache(ctx);
    return jsonResponse({ ok: true, deleted: id });
  }

  if (request.method === "POST" && action === "approve") {
    const app = await env.DB.prepare("SELECT * FROM tester_applications WHERE id = ?").bind(id).first();
    if (!app) return jsonResponse({ error: "not_found" }, 404);
  if (app.status === "approved" && app.issued_key_id) return jsonResponse({ ok: false, error: "already_approved" }, 409);
    const testerName = scrubFreeText(app.desired_name, 40) || "Tester";
    const gpuHint = buildAutoGpuHint(app.gpu, app.vram_gb, app.ram_gb);
    const rawKey = generateTesterKey();
    const keyHash = await sha256Hex(rawKey);
    const keyPrefix = rawKey.slice(0, 12);
    const nowSecs = Math.floor(Date.now() / 1000);
    const keyIns = await env.DB.prepare(
      "INSERT INTO tester_keys (key_hash, key_prefix, tester_name, role, gpu_hint, active, created_at) VALUES (?, ?, ?, 'tester', ?, 1, ?)"
    ).bind(keyHash, keyPrefix, testerName, gpuHint, nowSecs).run();
    const keyId = keyIns?.meta?.last_row_id ?? null;
    await env.DB.prepare(
      "UPDATE tester_applications SET status = 'approved', issued_key_id = ?, pending_claim_key = ?, claimed_at = NULL WHERE id = ?"
    ).bind(keyId, rawKey, id).run();
    invalidateAdminTesterCache(ctx);
    return jsonResponse({
      ok: true,
      id,
      key_id: keyId,
      key: rawKey,
      key_prefix: keyPrefix,
      tester_name: testerName,
      contact_handle: app.contact_handle,
      gpu_hint: gpuHint,
    });
  }

  if (request.method === "PATCH") {
    let body;
    try { body = await request.json(); } catch { return jsonResponse({ error: "invalid_json" }, 400); }
    const st = typeof body?.status === "string" ? body.status.trim().toLowerCase() : null;
    if (st && ["pending", "approved", "rejected"].includes(st)) {
      if (st !== "approved") {
        await env.DB.prepare("UPDATE tester_applications SET status = ?, pending_claim_key = NULL WHERE id = ?").bind(st, id).run();
      } else {
        await env.DB.prepare("UPDATE tester_applications SET status = ? WHERE id = ?").bind(st, id).run();
      }
    }
    if (body?.admin_note !== undefined) {
      const note = scrubFreeText(body.admin_note, 300);
      await env.DB.prepare("UPDATE tester_applications SET admin_note = ? WHERE id = ?").bind(note, id).run();
    }
    invalidateAdminTesterCache(ctx);
    return jsonResponse({ ok: true, id });
  }
  return jsonResponse({ error: "method_not_allowed" }, 405);
}

async function handleAdminTesterData(request, env, ctx) {
  const auth = await checkAdminAuth(request, env);
  if (!auth.ok) return jsonResponse({ error: auth.error }, auth.status);
  const url = new URL(request.url);
  const fresh = url.searchParams.get("fresh") === "1";
  const nowMs = Date.now();
  if (!fresh) {
    if (adminTesterMemCache && nowMs < adminTesterMemCache.expiresAt) {
      const remSecs = Math.max(1, Math.ceil((adminTesterMemCache.expiresAt - nowMs) / 1000));
      return new Response(adminTesterMemCache.body, {
        status: 200,
        headers: {
          "content-type": "application/json; charset=utf-8",
          "cache-control": "private, max-age=" + remSecs,
          "x-cache": "HIT-MEMORY",
        },
      });
    }
    try {
      const edgeHit = await caches.default.match(new Request(ADMIN_TESTER_CACHE_KEY, { method: "GET" }));
      if (edgeHit) {
        const body = await edgeHit.text();
        const ageSecs = Number(edgeHit.headers.get("age") || 0) || 0;
        const remSecs = Math.max(5, ADMIN_TESTER_CACHE_TTL_SECS - ageSecs);
        adminTesterMemCache = { body, expiresAt: nowMs + remSecs * 1000 };
        return new Response(body, {
          status: 200,
          headers: {
            "content-type": "application/json; charset=utf-8",
            "cache-control": "private, max-age=" + remSecs,
            "x-cache": "HIT-EDGE",
          },
        });
      }
    } catch {}
  }
  const [keysRes, fbRes, openRes, appsRes, pendingAppsRes] = await Promise.all([
    env.DB.prepare(
      "SELECT id, key_prefix, tester_name, role, gpu_hint, active, created_at, last_used_at, report_count FROM tester_keys ORDER BY active DESC, created_at DESC LIMIT 100"
    ).all(),
    env.DB.prepare(
      "SELECT * FROM tester_feedback ORDER BY received_at DESC LIMIT 100"
    ).all(),
    env.DB.prepare(
      "SELECT COUNT(*) AS n FROM tester_feedback WHERE status = 'open'"
    ).first(),
    env.DB.prepare(
      "SELECT id, received_at, contact_handle, desired_name, builds_tested, tests_run, portwatch_reports, has_run_minivi, reason, gpu, vram_gb, ram_gb, cpu, os, launcher_version, status, admin_note, issued_key_id FROM tester_applications ORDER BY CASE status WHEN 'pending' THEN 0 WHEN 'approved' THEN 1 ELSE 2 END, received_at DESC LIMIT 100"
    ).all(),
    env.DB.prepare(
      "SELECT COUNT(*) AS n FROM tester_applications WHERE status = 'pending'"
    ).first(),
  ]);
  const adminFbList = fbRes?.results ?? [];
  const adminImgMap = await loadFeedbackImagesMap(env, adminFbList.map(r => r.id));
  const body = JSON.stringify({
    ok: true,
    open_count: openRes?.n ?? 0,
    pending_apps_count: pendingAppsRes?.n ?? 0,
    keys: keysRes?.results ?? [],
    feedback: adminFbList.map(r => ({ ...r, images: adminImgMap.get(r.id) ?? [] })),
    applications: appsRes?.results ?? [],
  }, null, 2);
  adminTesterMemCache = { body, expiresAt: Date.now() + ADMIN_TESTER_CACHE_TTL_SECS * 1000 };
  if (ctx?.waitUntil) {
    ctx.waitUntil(
      caches.default.put(
        new Request(ADMIN_TESTER_CACHE_KEY, { method: "GET" }),
        new Response(body, {
          status: 200,
          headers: {
            "content-type": "application/json; charset=utf-8",
            "cache-control": "public, max-age=" + ADMIN_TESTER_CACHE_TTL_SECS,
          },
        })
      ).catch(() => {})
    );
  }
  return new Response(body, {
    status: 200,
    headers: {
      "content-type": "application/json; charset=utf-8",
      "cache-control": "private, max-age=" + ADMIN_TESTER_CACHE_TTL_SECS,
      "x-cache": fresh ? "BYPASS" : "MISS",
    },
  });
}

async function handleAdminCreateTesterKey(request, env, ctx) {
  const auth = await checkAdminAuth(request, env, { requireCsrf: true });
  if (!auth.ok) return jsonResponse({ error: auth.error }, auth.status);
  let body;
  try { body = await request.json(); } catch { return jsonResponse({ error: "invalid_json" }, 400); }
  const testerName = scrubFreeText(body?.tester_name, 48);
  const finalName = (testerName && testerName.length >= 2) ? testerName : ("Tester-" + Math.random().toString(36).slice(2, 6).toUpperCase());
  const role = scrubFreeText(body?.role, 24) || "tester";
  const gpuHint = scrubFreeText(body?.gpu_hint, 80);
  const rawKey = generateTesterKey();
  const keyHash = await sha256Hex(rawKey);
  const keyPrefix = rawKey.slice(0, 12);
  const nowSecs = Math.floor(Date.now() / 1000);
  const ins = await env.DB.prepare(
    "INSERT INTO tester_keys (key_hash, key_prefix, tester_name, role, gpu_hint, active, created_at) VALUES (?, ?, ?, ?, ?, 1, ?)"
  ).bind(keyHash, keyPrefix, finalName, role, gpuHint, nowSecs).run();
  invalidateAdminTesterCache(ctx);
  return jsonResponse({
    ok: true,
    id: ins?.meta?.last_row_id ?? null,
    key: rawKey,
    key_prefix: keyPrefix,
    tester_name: testerName,
    role,
    gpu_hint: gpuHint,
  });
}

async function handleAdminUpdateTesterKey(request, env, idStr, ctx) {
  const auth = await checkAdminAuth(request, env, { requireCsrf: true });
  if (!auth.ok) return jsonResponse({ error: auth.error }, auth.status);
  const id = Number(idStr);
  if (!Number.isInteger(id) || id <= 0) return jsonResponse({ error: "invalid_id" }, 400);
  if (request.method === "DELETE") {
    await env.DB.prepare("DELETE FROM tester_keys WHERE id = ?").bind(id).run();
    invalidateAdminTesterCache(ctx);
    return jsonResponse({ ok: true, deleted: id });
  }
  let body;
  try { body = await request.json(); } catch { return jsonResponse({ error: "invalid_json" }, 400); }
  const active = body?.active === undefined ? null : (body.active ? 1 : 0);
  const gpuHint = body?.gpu_hint === undefined ? undefined : scrubFreeText(body.gpu_hint, 80);
  if (active !== null) {
    await env.DB.prepare("UPDATE tester_keys SET active = ? WHERE id = ?").bind(active, id).run();
  }
  if (gpuHint !== undefined) {
    await env.DB.prepare("UPDATE tester_keys SET gpu_hint = ? WHERE id = ?").bind(gpuHint, id).run();
  }
  invalidateAdminTesterCache(ctx);
  return jsonResponse({ ok: true, id });
}

async function handleAdminUpdateFeedback(request, env, idStr, ctx) {
  const auth = await checkAdminAuth(request, env, { requireCsrf: true });
  if (!auth.ok) return jsonResponse({ error: auth.error }, auth.status);
  const id = Number(idStr);
  if (!Number.isInteger(id) || id <= 0) return jsonResponse({ error: "invalid_id" }, 400);
  if (request.method === "DELETE") {
    await env.DB.prepare("DELETE FROM tester_feedback_images WHERE feedback_id = ?").bind(id).run().catch(() => {});
    await env.DB.prepare("DELETE FROM tester_feedback WHERE id = ?").bind(id).run();
    publicFeedMemCache = null;
    if (ctx?.waitUntil) {
      ctx.waitUntil(caches.default.delete(new Request(PUBLIC_FEED_CACHE_KEY, { method: "GET" })).catch(() => {}));
    }
    invalidateAdminTesterCache(ctx);
    return jsonResponse({ ok: true, deleted: id });
  }
  let body;
  try { body = await request.json(); } catch { return jsonResponse({ error: "invalid_json" }, 400); }
  const statusRaw = typeof body?.status === "string" ? body.status.trim().toLowerCase() : null;
  const status = statusRaw && ALLOWED_FEEDBACK_STATUS.has(statusRaw) ? statusRaw : null;
  const adminNote = body?.admin_note === undefined ? undefined : (scrubFreeText(body.admin_note, 600) ?? null);
  if (status && adminNote !== undefined) {
    await env.DB.prepare("UPDATE tester_feedback SET status = ?, admin_note = ? WHERE id = ?")
      .bind(status, adminNote, id).run();
  } else if (status) {
    await env.DB.prepare("UPDATE tester_feedback SET status = ? WHERE id = ?")
      .bind(status, id).run();
  } else if (adminNote !== undefined) {
    await env.DB.prepare("UPDATE tester_feedback SET admin_note = ? WHERE id = ?")
      .bind(adminNote, id).run();
  } else {
    return jsonResponse({ error: "nothing_to_update" }, 400);
  }
  publicFeedMemCache = null;
  if (ctx?.waitUntil) {
    ctx.waitUntil(caches.default.delete(new Request(PUBLIC_FEED_CACHE_KEY, { method: "GET" })).catch(() => {}));
  }
  invalidateAdminTesterCache(ctx);
  return jsonResponse({ ok: true, id, status, admin_note: adminNote });
}

// ============================================================================
// Public Playability API (zero-login, DMCA-safe, calibrated runs + scrubbed logs)
// ============================================================================
const PLAYABILITY_CACHE_TTL_SECS = 60;
const PLAYABILITY_LOG_CACHE_TTL_SECS = 300;
const PLAYABILITY_CACHE_KEY = "https://minivi-launcher-telemetry.cache/playability-v1";
const PLAYABILITY_LOG_CACHE_PREFIX = "https://minivi-launcher-telemetry.cache/playability-log-v1-";
const OFFICIAL_PLAYABILITY_VER_RE = /^v\d+\.\d+\.\d+(?:-(?:rc|test|alpha|beta)\.\d+)?$/i;
let playabilityMemCache = null;

function playabilityCorsHeaders(extra = {}) {
  return {
    "access-control-allow-origin": "*",
    "access-control-allow-methods": "GET, OPTIONS",
    "access-control-allow-headers": "content-type",
    ...extra,
  };
}

function isOfficialPlayabilityVersion(v) {
  return OFFICIAL_PLAYABILITY_VER_RE.test(String(v || "").trim());
}

function detectGpuVendor(gpu) {
  const s = String(gpu || "").toLowerCase();
  if (/nvidia|geforce|\brtx\b|\bgtx\b|quadro/.test(s)) return "nvidia";
  if (/amd|radeon|\brx\s*\d/.test(s)) return "amd";
  if (/intel|\barc\s/.test(s)) return "intel";
  return "other";
}

function computePlayabilityGrade(avgFps) {
  if (avgFps == null) return "Rough";
  if (avgFps >= 30) return "Great";
  if (avgFps >= 20) return "Playable";
  if (avgFps >= 14) return "Borderline";
  return "Rough";
}

function isPlayabilityCrash(s) {
  if (String(s.crash_sig || "") === "exit_code:75") return false;
  if (s.crash_kind || s.crash_sig) return true;
  if ((s.dred_count || 0) > 0 || (s.device_removed_count || 0) > 0 || (s.fatal_error_count || 0) > 0) return true;
  const st = String(s.exit_status || "clean").toLowerCase();
  return st !== "clean" && st !== "killed" && st !== "stopped";
}

function compareSemverDesc(a, b) {
  const parse = (v) => {
    const m = String(v || "").match(/^v(\d+)\.(\d+)\.(\d+)(?:-(rc|beta|alpha|test)\.(\d+))?/i);
    if (!m) return [0, 0, 0, 0, 0];
    const stageRank = !m[4] ? 4 : m[4].toLowerCase() === "rc" ? 3 : m[4].toLowerCase() === "beta" ? 2 : m[4].toLowerCase() === "alpha" ? 1 : 0;
    return [Number(m[1]), Number(m[2]), Number(m[3]), stageRank, Number(m[5] || 0)];
  };
  const pa = parse(a), pb = parse(b);
  for (let i = 0; i < 5; i++) {
    if (pa[i] !== pb[i]) return pb[i] - pa[i];
  }
  return String(b).localeCompare(String(a));
}

function scrubPublicPlayabilityLog(rawText) {
  const base = scrubLogPii(rawText);
  if (!base) return "";
  const DROP_LINE_RE = /searched=|controls\.ini|host DLL:\s*outside|input script:|larp::hooks:\s*hook:|mouse and keyboard:\s*map mouse|mouse camera:\s*direct 1:1|vehicle controls:\s*camera|prompts:\s*installed|adaptive triggers:|haptics:\s*mixer/i;
  const out = [];
  for (const rawLine of base.split("\n")) {
    if (DROP_LINE_RE.test(rawLine)) continue;
    let line = rawLine
      .replace(/\b(?:0x)?7952987a\b/gi, "<REDACTED_ID>")
      .replace(/\b(title[_-]?id|image[_-]?hash|content[_-]?id|package[_-]?id)\s*[=:]\s*[^\s,;]+/gi, "$1=<REDACTED>")
      .replace(/\b[0-9a-f]{32,64}\b/gi, "<REDACTED_HASH>")
      .replace(/\b(?:xbox[a-z0-9_]*|bink2?[a-z0-9_]*|xgame[a-z0-9_]*|xaudio[a-z0-9_]*)\.dll\b/gi, "<REDACTED_MODULE>")
      .replace(/\b[a-z0-9_.-]+\.(?:xex|xvc|xvd)\b/gi, "<REDACTED_IMAGE>")
      .replace(/\b(?:at|site)=0x[0-9a-f]{5,16}\b/gi, "<OFFSET>")
      .replace(/\b(grand\s+theft\s+auto|gta\s*vi|gta\s*6|rockstar\s*games|take[\s-]*two|vice\s*city|leonida)\b/gi, "<REDACTED>");
    out.push(line);
  }
  const header = "# MiniXS Playability — Sanitized Telemetry Log (paths, user data, and non-telemetry identifiers stripped)\n";
  let joined = out.join("\n").trim();
  if (joined.length > 40000) {
    joined = joined.slice(0, 18000) + "\n... [middle trimmed for public view] ...\n" + joined.slice(-21900);
  }
  return header + joined;
}

async function handlePlayability(request, env, ctx) {
  const url = new URL(request.url);
  const bypassCache = url.searchParams.get("fresh") === "1" && (await checkAdminAuth(request, env, { countFail: false })).ok;

  if (!bypassCache && playabilityMemCache && playabilityMemCache.expiresAtMs > Date.now()) {
    return new Response(playabilityMemCache.body, {
      status: 200,
      headers: playabilityCorsHeaders({
        "content-type": "application/json; charset=utf-8",
        "cache-control": "public, max-age=" + PLAYABILITY_CACHE_TTL_SECS,
        "x-cache": "HIT-MEM",
      }),
    });
  }

  const cache = caches.default;
  const cacheReq = new Request(PLAYABILITY_CACHE_KEY, { method: "GET" });
  if (!bypassCache) {
    const cached = await cache.match(cacheReq);
    if (cached) {
      const body = await cached.text();
      playabilityMemCache = { body, expiresAtMs: Date.now() + PLAYABILITY_CACHE_TTL_SECS * 1000 };
      return new Response(body, {
        status: 200,
        headers: playabilityCorsHeaders({
          "content-type": "application/json; charset=utf-8",
          "cache-control": "public, max-age=" + PLAYABILITY_CACHE_TTL_SECS,
          "x-cache": "HIT-EDGE",
        }),
      });
    }
  }

  const nowSecs = Math.floor(Date.now() / 1000);
  const cutoff30d = nowSecs - 30 * 86400;
  const cutoff14d = nowSecs - 14 * 86400;

  const [sessionsRes, logsRes, ghReleases] = await Promise.all([
    env.DB.prepare(
      "SELECT id, day, received_at, install_id, minivi_version, gpu, vram_gb, cpu, ram_gb, driver, console, res, upscaler, rt_mode, fg_mode, preset, duration_secs, avg_fps, min_fps, max_fps, avg_frametime_ms, cpu_submit_ms, peak_vram_mb, min_vram_budget_mb, peak_shared_vram_mb, exit_status, dred_count, device_removed_count, fatal_error_count, crash_kind, crash_sig FROM sessions WHERE received_at >= ? AND duration_secs >= 180 AND peak_vram_mb >= 4000 AND avg_fps IS NOT NULL AND avg_fps >= 1.0 AND avg_fps <= 65 AND COALESCE(fg_mode, 'off') = 'off' ORDER BY received_at DESC LIMIT 500"
    ).bind(cutoff30d).all(),
    env.DB.prepare(
      "SELECT id, received_at, install_id, minivi_version, gpu, res, rt_mode, duration_secs, avg_fps FROM report_logs WHERE received_at >= ? ORDER BY received_at DESC LIMIT 300"
    ).bind(cutoff14d).all(),
    fetchGithubDownloads("Androtim/MiniXS", 10),
  ]);

  const perInstallGpuVerCap = new Map();
  const rawSessions = (sessionsRes?.results ?? []).filter(s => {
    if (!isOfficialPlayabilityVersion(s.minivi_version) || !s.gpu) return false;
    const k = String(s.install_id || "") + "|" + String(s.gpu).trim() + "|" + String(s.minivi_version);
    const seen = perInstallGpuVerCap.get(k) || 0;
    if (seen >= 8) return false;
    perInstallGpuVerCap.set(k, seen + 1);
    return true;
  });
  const rawLogs = (logsRes?.results ?? []).filter(l => isOfficialPlayabilityVersion(l.minivi_version));

  const logsByInstall = new Map();
  for (const l of rawLogs) {
    if (!l.install_id) continue;
    let arr = logsByInstall.get(l.install_id);
    if (!arr) { arr = []; logsByInstall.set(l.install_id, arr); }
    arr.push(l);
  }

  function findMatchingLogId(s) {
    const cands = logsByInstall.get(s.install_id);
    if (!cands || !cands.length) return null;
    let bestId = null;
    let bestDelta = 601;
    for (const l of cands) {
      if (l.minivi_version !== s.minivi_version) continue;
      const delta = Math.abs((l.received_at || 0) - (s.received_at || 0));
      if (delta < bestDelta) {
        bestDelta = delta;
        bestId = l.id;
      }
    }
    return bestId;
  }

  const versionSet = new Set();
  const gpuMap = new Map();
  const runs = [];
  let cleanTotal = 0;
  let dredFreeTotal = 0;

  for (const s of rawSessions) {
    const crashed = isPlayabilityCrash(s);
    const hasDred = (s.dred_count || 0) > 0 || (s.device_removed_count || 0) > 0;
    if (!crashed) cleanTotal++;
    if (!hasDred) dredFreeTotal++;
    versionSet.add(s.minivi_version);

    const gpuKey = String(s.gpu).trim();
    let g = gpuMap.get(gpuKey);
    if (!g) {
      g = {
        gpu: gpuKey,
        vram_gb: s.vram_gb ?? null,
        vendor: detectGpuVendor(gpuKey),
        runs: 0,
        fpsSum: 0,
        minFpsSum: 0,
        minFpsN: 0,
        maxFpsSum: 0,
        maxFpsN: 0,
        cleanN: 0,
        dredFreeN: 0,
        peakVramSum: 0,
        peakVramN: 0,
        latest_version: s.minivi_version,
      };
      gpuMap.set(gpuKey, g);
    }
    g.runs++;
    if (s.vram_gb != null && (g.vram_gb == null || s.vram_gb > g.vram_gb)) g.vram_gb = s.vram_gb;
    g.fpsSum += s.avg_fps;
    if (s.min_fps != null) { g.minFpsSum += s.min_fps; g.minFpsN++; }
    if (s.max_fps != null) { g.maxFpsSum += s.max_fps; g.maxFpsN++; }
    if (!crashed) g.cleanN++;
    if (!hasDred) g.dredFreeN++;
    if (s.peak_vram_mb != null) { g.peakVramSum += s.peak_vram_mb; g.peakVramN++; }
    if (compareSemverDesc(s.minivi_version, g.latest_version) < 0) g.latest_version = s.minivi_version;

    if (runs.length < 250) {
      runs.push({
        id: s.id,
        day: s.day,
        received_at: s.received_at,
        minivi_version: s.minivi_version,
        gpu: gpuKey,
        vram_gb: s.vram_gb ?? null,
        cpu: s.cpu ?? null,
        ram_gb: s.ram_gb ?? null,
        driver: s.driver ?? null,
        console: s.console ?? "series-x",
        res: s.res ?? null,
        upscaler: s.upscaler ?? null,
        rt_mode: s.rt_mode ?? "off",
        fg_mode: "off",
        preset: s.preset ?? "custom",
        duration_secs: s.duration_secs,
        avg_fps: round1(s.avg_fps),
        min_fps: s.min_fps != null ? round1(s.min_fps) : null,
        max_fps: s.max_fps != null ? round1(s.max_fps) : null,
        avg_frametime_ms: s.avg_frametime_ms != null ? round1(s.avg_frametime_ms) : (s.avg_fps > 0 ? round1(1000 / s.avg_fps) : null),
        cpu_submit_ms: s.cpu_submit_ms != null ? round1(s.cpu_submit_ms) : null,
        peak_vram_mb: s.peak_vram_mb ?? null,
        min_vram_budget_mb: s.min_vram_budget_mb ?? null,
        peak_shared_vram_mb: s.peak_shared_vram_mb ?? null,
        exit_status: crashed ? (s.crash_kind || "crash") : "clean",
        dred_count: s.dred_count || 0,
        device_removed_count: s.device_removed_count || 0,
        log_id: findMatchingLogId(s),
      });
    }
  }

  const gpus = Array.from(gpuMap.values())
    .map(g => {
      const avgFps = round1(g.fpsSum / g.runs);
      return {
        gpu: g.gpu,
        vram_gb: g.vram_gb,
        vendor: g.vendor,
        runs: g.runs,
        avg_fps: avgFps,
        min_fps_avg: g.minFpsN ? round1(g.minFpsSum / g.minFpsN) : null,
        max_fps_avg: g.maxFpsN ? round1(g.maxFpsSum / g.maxFpsN) : null,
        crash_free_pct: round1((g.cleanN / g.runs) * 100),
        dred_free_pct: round1((g.dredFreeN / g.runs) * 100),
        peak_vram_mb_avg: g.peakVramN ? round0(g.peakVramSum / g.peakVramN) : null,
        latest_version: g.latest_version,
        grade: computePlayabilityGrade(avgFps),
      };
    })
    .sort((a, b) => (b.runs - a.runs) || (b.avg_fps - a.avg_fps));

  const versions = Array.from(versionSet).sort(compareSemverDesc);
  const stableRel = ghReleases.find(r => !r.prerelease && isOfficialPlayabilityVersion(r.tag));
  const rcRel = ghReleases.find(r => r.prerelease && isOfficialPlayabilityVersion(r.tag));

  const payload = {
    generated_at: new Date(nowSecs * 1000).toISOString(),
    calibration_rules: {
      min_duration_secs: 180,
      frame_gen_allowed: false,
      official_builds_only: true,
    },
    summary: {
      total_verified_runs: rawSessions.length,
      unique_gpus: gpus.length,
      latest_stable: stableRel?.tag || versions.find(v => !v.includes("-")) || "v2.0.2",
      latest_rc: rcRel?.tag || versions.find(v => v.includes("-")) || null,
      overall_crash_free_pct: rawSessions.length ? round1((cleanTotal / rawSessions.length) * 100) : 100.0,
      overall_dred_free_pct: rawSessions.length ? round1((dredFreeTotal / rawSessions.length) * 100) : 100.0,
    },
    versions,
    gpus,
    runs,
  };

  const body = JSON.stringify(payload);
  playabilityMemCache = { body, expiresAtMs: Date.now() + PLAYABILITY_CACHE_TTL_SECS * 1000 };
  const headers = playabilityCorsHeaders({
    "content-type": "application/json; charset=utf-8",
    "cache-control": "public, max-age=" + PLAYABILITY_CACHE_TTL_SECS,
    "x-cache": "MISS",
  });
  if (ctx?.waitUntil) {
    ctx.waitUntil(cache.put(cacheReq, new Response(body, { status: 200, headers })).catch(() => {}));
  }
  return new Response(body, { status: 200, headers });
}

async function handleAdminBackup(request, env) {
  const auth = await checkAdminAuth(request, env);
  if (!auth.ok) return jsonResponse({ error: auth.error }, auth.status);
  const [sessions, testerKeys, testerApps, testerFb, dailyActive, logMeta] = await Promise.all([
    env.DB.prepare("SELECT * FROM sessions ORDER BY id DESC LIMIT 5000").all(),
    env.DB.prepare("SELECT id, key_prefix, key_hash, tester_name, role, gpu_hint, active, created_at, last_used_at, report_count FROM tester_keys ORDER BY id ASC").all(),
    env.DB.prepare("SELECT * FROM tester_applications ORDER BY id DESC LIMIT 500").all(),
    env.DB.prepare("SELECT * FROM tester_feedback ORDER BY id DESC LIMIT 500").all(),
    env.DB.prepare("SELECT * FROM daily_active ORDER BY day DESC LIMIT 5000").all(),
    env.DB.prepare("SELECT id, received_at, install_id, launcher_version, minivi_version, gpu, vram_gb, cpu, ram_gb, res, rt_mode, preset, duration_secs, avg_fps, exit_status, crash_kind, crash_sig, note, log_size_bytes FROM report_logs ORDER BY id DESC LIMIT 1000").all(),
  ]);
  return jsonResponse({
    exported_at: new Date().toISOString(),
    counts: {
      sessions: sessions?.results?.length ?? 0,
      tester_keys: testerKeys?.results?.length ?? 0,
      tester_applications: testerApps?.results?.length ?? 0,
      tester_feedback: testerFb?.results?.length ?? 0,
      daily_active: dailyActive?.results?.length ?? 0,
      report_logs_meta: logMeta?.results?.length ?? 0,
    },
    tables: {
      sessions: sessions?.results ?? [],
      tester_keys: testerKeys?.results ?? [],
      tester_applications: testerApps?.results ?? [],
      tester_feedback: testerFb?.results ?? [],
      daily_active: dailyActive?.results ?? [],
      report_logs_meta: logMeta?.results ?? [],
    },
  });
}

async function handlePlayabilityLog(request, env, idStr, ctx) {
  const id = Number(idStr);
  if (!Number.isInteger(id) || id <= 0) {
    return new Response(JSON.stringify({ error: "invalid_id" }), {
      status: 400,
      headers: playabilityCorsHeaders({ "content-type": "application/json; charset=utf-8", "cache-control": "no-store" }),
    });
  }

  const cache = caches.default;
  const cacheReq = new Request(PLAYABILITY_LOG_CACHE_PREFIX + id, { method: "GET" });
  const cached = await cache.match(cacheReq);
  if (cached) {
    return new Response(await cached.text(), {
      status: 200,
      headers: playabilityCorsHeaders({
        "content-type": "application/json; charset=utf-8",
        "cache-control": "public, max-age=" + PLAYABILITY_LOG_CACHE_TTL_SECS,
        "x-cache": "HIT-EDGE",
      }),
    });
  }

  const row = await env.DB.prepare(
    "SELECT id, received_at, minivi_version, gpu, vram_gb, res, rt_mode, duration_secs, avg_fps, exit_status, log_text FROM report_logs WHERE id = ?"
  ).bind(id).first();

  if (!row || !isOfficialPlayabilityVersion(row.minivi_version)) {
    return new Response(JSON.stringify({ error: "not_found" }), {
      status: 404,
      headers: playabilityCorsHeaders({ "content-type": "application/json; charset=utf-8", "cache-control": "no-store" }),
    });
  }

  const body = JSON.stringify({
    id: row.id,
    minivi_version: row.minivi_version,
    gpu: row.gpu ?? null,
    res: row.res ?? null,
    rt_mode: row.rt_mode ?? "off",
    avg_fps: row.avg_fps != null ? round1(row.avg_fps) : null,
    log_text: scrubPublicPlayabilityLog(row.log_text),
  });
  const headers = playabilityCorsHeaders({
    "content-type": "application/json; charset=utf-8",
    "cache-control": "public, max-age=" + PLAYABILITY_LOG_CACHE_TTL_SECS,
    "x-cache": "MISS",
  });
  if (ctx?.waitUntil) {
    ctx.waitUntil(cache.put(cacheReq, new Response(body, { status: 200, headers })).catch(() => {}));
  }
  return new Response(body, { status: 200, headers });
}

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    if (request.method === "GET" && url.pathname === "/") {
      return jsonResponse(
        { service: "minixs-api", status: "ok", playability: "https://playability.minixs.dev" },
        200,
        { "x-robots-tag": "noindex, nofollow" }
      );
    }
    if (request.method === "POST" && url.pathname === "/auth/login") {
      return handleAuthLogin(request, env);
    }
    if (request.method === "POST" && url.pathname === "/auth/logout") {
      return handleAuthLogout(request);
    }
    if (request.method === "GET" && url.pathname === "/dashboard") {
      const auth = await checkAdminAuth(request, env, { countFail: false });
      if (!auth.ok) {
        return new Response(LOGIN_HTML, { status: 200, headers: adminPageHeaders(true) });
      }
      return new Response(DASHBOARD_HTML, { status: 200, headers: adminPageHeaders(false) });
    }
    if (request.method === "GET" && url.pathname === "/manifest.webmanifest") {
      const auth = await checkAdminAuth(request, env, { countFail: false });
      if (!auth.ok) return jsonResponse({ error: "not_found" }, 404);
      return new Response(MANIFEST_JSON, {
        headers: { "content-type": "application/manifest+json; charset=utf-8", "cache-control": "no-store" },
      });
    }
    if (request.method === "GET" && url.pathname === "/icon.svg") {
      return new Response(ICON_SVG, {
        headers: { "content-type": "image/svg+xml; charset=utf-8", "cache-control": "public, max-age=86400" },
      });
    }
    if (request.method === "GET" && url.pathname === "/online") {
      return handleOnline(env, ctx);
    }
    if (request.method === "GET" && url.pathname === "/health") {
      return jsonResponse({ ok: true });
    }
    if (request.method === "POST" && url.pathname === "/ping") {
      return handlePing(request, env, null, ctx);
    }
    if (request.method === "POST" && url.pathname === "/session") {
      return handlePing(request, env, "game_exit", ctx);
    }
    if (request.method === "GET" && url.pathname === "/stats") {
      return handleStats(request, env, ctx);
    }
    if (request.method === "POST" && url.pathname === "/report-log") {
      return handleReportLog(request, env);
    }
    if (request.method === "GET" && url.pathname.startsWith("/logs/")) {
      return handleGetLog(request, env, url.pathname.slice(6));
    }
    if (request.method === "OPTIONS" && (url.pathname === "/playability" || url.pathname.startsWith("/playability/"))) {
      return new Response(null, { status: 204, headers: playabilityCorsHeaders() });
    }
    if (request.method === "GET" && url.pathname === "/playability") {
      return handlePlayability(request, env, ctx);
    }
    if (request.method === "GET" && url.pathname.startsWith("/playability/log/")) {
      return handlePlayabilityLog(request, env, url.pathname.slice("/playability/log/".length), ctx);
    }
    if (request.method === "OPTIONS" && url.pathname.startsWith("/tester/")) {
      return new Response(null, {
        status: 204,
        headers: {
          "access-control-allow-origin": "*",
          "access-control-allow-methods": "GET, POST, PATCH, DELETE, OPTIONS",
          "access-control-allow-headers": "content-type, authorization, x-tester-key",
        },
      });
    }
    if ((request.method === "GET" || request.method === "POST") && url.pathname === "/tester/verify") {
      return handleTesterVerify(request, env);
    }
    if ((request.method === "PATCH" || request.method === "POST") && url.pathname === "/tester/profile") {
      return handleTesterProfile(request, env, ctx);
    }
    if (request.method === "GET" && url.pathname === "/tester/public-feed") {
      return handleTesterPublicFeed(env, ctx);
    }
    if (request.method === "GET" && url.pathname === "/tester/my-reports") {
      return handleTesterMyReports(request, env);
    }
    if (request.method === "GET" && url.pathname.startsWith("/tester/feedback/image/")) {
      return handleGetFeedbackImage(env, url.pathname.slice("/tester/feedback/image/".length));
    }
    if (request.method === "POST" && url.pathname === "/tester/feedback") {
      return handleTesterFeedback(request, env, ctx);
    }
    if (request.method === "POST" && url.pathname === "/tester/apply") {
      return handleTesterApply(request, env, ctx);
    }
    if (request.method === "POST" && url.pathname === "/tester/claim") {
      return handleTesterClaim(request, env, ctx);
    }
    if (url.pathname.startsWith("/admin/tester/applications/")) {
      return handleAdminApplicationAction(request, env, url.pathname.slice("/admin/tester/applications/".length), ctx);
    }
    if (request.method === "GET" && url.pathname === "/admin/backup") {
      return handleAdminBackup(request, env);
    }
    if (request.method === "GET" && url.pathname === "/admin/tester/data") {
      return handleAdminTesterData(request, env, ctx);
    }
    if (request.method === "POST" && url.pathname === "/admin/tester/keys") {
      return handleAdminCreateTesterKey(request, env, ctx);
    }
    if ((request.method === "PATCH" || request.method === "DELETE") && url.pathname.startsWith("/admin/tester/keys/")) {
      return handleAdminUpdateTesterKey(request, env, url.pathname.slice("/admin/tester/keys/".length), ctx);
    }
    if ((request.method === "PATCH" || request.method === "DELETE") && url.pathname.startsWith("/admin/tester/feedback/")) {
      return handleAdminUpdateFeedback(request, env, url.pathname.slice("/admin/tester/feedback/".length), ctx);
    }
    return jsonResponse({ error: "not_found" }, 404);
  },
  async scheduled(_controller, env, ctx) {
    ctx.waitUntil(pruneOldRows(env));
  },
};
