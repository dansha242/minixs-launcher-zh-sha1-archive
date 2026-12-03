export interface Env {
  DB: D1Database;
  STATS_TOKEN: string;
}

interface PingBody {
  mode?: unknown;
  install_id?: unknown;
  event?: unknown;
  launcher_version?: unknown;
  minivi_version?: unknown;
  gpu?: unknown;
  vram_gb?: unknown;
  cpu?: unknown;
  ram_gb?: unknown;
  os?: unknown;
  driver?: unknown;
  console?: unknown;
  res?: unknown;
  upscaler?: unknown;
  rt_mode?: unknown;
  fg_mode?: unknown;
  preset?: unknown;
}

const UUID_V4_RE =
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const ALLOWED_EVENTS = new Set(["app_open", "game_launch", "heartbeat"]);
const ALLOWED_MODES = new Set(["presence", "telemetry"]);
const ONLINE_WINDOW_SECS = 300;
const ALLOWED_RT = new Set(["off", "hw", "sw"]);
const ALLOWED_CONSOLES = new Set(["series-x", "series-s"]);
const ALLOWED_PRESETS = new Set(["portwatch-normal", "portwatch-rt", "custom"]);
const PATH_LIKE_RE = /(?:[a-z]:\\|\\\\|\/(?:users|home)\/|@)/i;

function cleanString(val: unknown, maxLen: number): string | null {
  if (typeof val !== "string") return null;
  const trimmed = val.trim();
  if (!trimmed || trimmed.length > maxLen) return null;
  if (PATH_LIKE_RE.test(trimmed)) return null;
  return trimmed;
}

function cleanInt(val: unknown, min: number, max: number): number | null {
  if (typeof val !== "number" || !Number.isFinite(val)) return null;
  const n = Math.round(val);
  if (n < min || n > max) return null;
  return n;
}

function timingSafeEqual(a: string, b: string): boolean {
  const enc = new TextEncoder();
  const ab = enc.encode(a);
  const bb = enc.encode(b);
  if (ab.length !== bb.length) return false;
  let diff = 0;
  for (let i = 0; i < ab.length; i++) {
    diff |= ab[i] ^ bb[i];
  }
  return diff === 0;
}

function jsonResponse(data: unknown, status = 200): Response {
  return new Response(JSON.stringify(data, null, 2), {
    status,
    headers: {
      "content-type": "application/json; charset=utf-8",
      "cache-control": "no-store",
    },
  });
}

async function handlePing(request: Request, env: Env): Promise<Response> {
  // Explicitly ignore all client IP headers (CF-Connecting-IP, X-Forwarded-For). Zero IPs stored.
  let body: PingBody;
  try {
    body = (await request.json()) as PingBody;
  } catch {
    return jsonResponse({ error: "invalid_json" }, 400);
  }

  const installId = cleanString(body.install_id, 64)?.toLowerCase() ?? null;
  const event = cleanString(body.event, 32);
  const launcherVersion = cleanString(body.launcher_version, 24);
  const rawMode = cleanString(body.mode, 16) ?? (body.gpu != null ? "telemetry" : "presence");

  if (!installId || !UUID_V4_RE.test(installId)) {
    return jsonResponse({ error: "invalid_install_id" }, 400);
  }
  if (!event || !ALLOWED_EVENTS.has(event)) {
    return jsonResponse({ error: "invalid_event" }, 400);
  }
  if (!launcherVersion) {
    return jsonResponse({ error: "invalid_launcher_version" }, 400);
  }
  if (!ALLOWED_MODES.has(rawMode)) {
    return jsonResponse({ error: "invalid_mode" }, 400);
  }

  const isTelemetry = rawMode === "telemetry";
  const miniviVersion = isTelemetry ? cleanString(body.minivi_version, 40) : null;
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

  const upsertActive = env.DB.prepare(
    `INSERT INTO daily_active (day, install_id, mode, launcher_version, last_seen)
     VALUES (?, ?, ?, ?, ?)
     ON CONFLICT(day, install_id) DO UPDATE SET
       mode = CASE WHEN excluded.mode = 'telemetry' THEN 'telemetry' ELSE daily_active.mode END,
       launcher_version = excluded.launcher_version,
       last_seen = excluded.last_seen`
  ).bind(day, installId, rawMode, launcherVersion, nowSecs);

  if (event === "heartbeat") {
    await upsertActive.run();
    return jsonResponse({ ok: true });
  }

  await env.DB.batch([
    env.DB.prepare(
      `INSERT INTO pings (
        received_at, day, install_id, mode, event, launcher_version,
        minivi_version, gpu, vram_gb, cpu, ram_gb, os, driver,
        console, res, upscaler, rt_mode, fg_mode, preset
      ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`
    ).bind(
      nowSecs,
      day,
      installId,
      rawMode,
      event,
      launcherVersion,
      miniviVersion,
      gpu,
      vramGb,
      cpu,
      ramGb,
      os,
      driver,
      safeConsole,
      res,
      upscaler,
      safeRt,
      fgMode,
      safePreset
    ),
    upsertActive,
  ]);

  return jsonResponse({ ok: true });
}

async function handleOnline(env: Env): Promise<Response> {
  const nowSecs = Math.floor(Date.now() / 1000);
  const cutoff = nowSecs - ONLINE_WINDOW_SECS;
  const row = await env.DB.prepare(
    `SELECT COUNT(DISTINCT install_id) AS online
     FROM daily_active
     WHERE last_seen >= ?`
  )
    .bind(cutoff)
    .first<{ online: number }>();

  return new Response(
    JSON.stringify({
      online: row?.online ?? 0,
      window_secs: ONLINE_WINDOW_SECS,
    }),
    {
      status: 200,
      headers: {
        "content-type": "application/json; charset=utf-8",
        "cache-control": "public, max-age=15",
        "access-control-allow-origin": "*",
      },
    }
  );
}

async function handleStats(request: Request, env: Env): Promise<Response> {
  const token = env.STATS_TOKEN?.trim();
  if (!token) {
    return jsonResponse({ error: "stats_token_not_configured" }, 503);
  }
  const auth = request.headers.get("authorization") ?? "";
  const prefix = "Bearer ";
  if (!auth.startsWith(prefix) || !timingSafeEqual(auth.slice(prefix.length).trim(), token)) {
    return jsonResponse({ error: "unauthorized" }, 401);
  }

  const nowSecs = Math.floor(Date.now() / 1000);
  const cutoff24h = nowSecs - 86400;
  const cutoff7d = nowSecs - 7 * 86400;
  const cutoff30d = nowSecs - 30 * 86400;

  const activeWindow = async (since: number) => {
    const row = await env.DB.prepare(
      `SELECT
         COUNT(DISTINCT install_id) AS total,
         COUNT(DISTINCT CASE WHEN mode = 'presence' THEN install_id END) AS presence_only,
         COUNT(DISTINCT CASE WHEN mode = 'telemetry' THEN install_id END) AS telemetry
       FROM pings
       WHERE received_at >= ?`
    )
      .bind(since)
      .first<{ total: number; presence_only: number; telemetry: number }>();
    return {
      total: row?.total ?? 0,
      presence_only: row?.presence_only ?? 0,
      telemetry: row?.telemetry ?? 0,
    };
  };

  const [
    active24h,
    active7d,
    active30d,
    byLauncher,
    byMiniVi,
    byGpu,
    byRt,
    byPreset,
  ] = await Promise.all([
    activeWindow(cutoff24h),
    activeWindow(cutoff7d),
    activeWindow(cutoff30d),
    env.DB.prepare(
      `SELECT launcher_version AS value, COUNT(DISTINCT install_id) AS installs
       FROM pings WHERE received_at >= ?
       GROUP BY launcher_version ORDER BY installs DESC LIMIT 25`
    )
      .bind(cutoff30d)
      .all(),
    env.DB.prepare(
      `SELECT minivi_version AS value, COUNT(DISTINCT install_id) AS installs
       FROM pings WHERE received_at >= ? AND mode = 'telemetry' AND minivi_version IS NOT NULL
       GROUP BY minivi_version ORDER BY installs DESC LIMIT 25`
    )
      .bind(cutoff30d)
      .all(),
    env.DB.prepare(
      `SELECT gpu, vram_gb, COUNT(DISTINCT install_id) AS installs
       FROM pings WHERE received_at >= ? AND mode = 'telemetry' AND gpu IS NOT NULL
       GROUP BY gpu, vram_gb ORDER BY installs DESC LIMIT 30`
    )
      .bind(cutoff30d)
      .all(),
    env.DB.prepare(
      `SELECT rt_mode AS value, COUNT(DISTINCT install_id) AS installs
       FROM pings WHERE received_at >= ? AND mode = 'telemetry' AND rt_mode IS NOT NULL
       GROUP BY rt_mode ORDER BY installs DESC`
    )
      .bind(cutoff30d)
      .all(),
    env.DB.prepare(
      `SELECT preset AS value, COUNT(DISTINCT install_id) AS installs
       FROM pings WHERE received_at >= ? AND mode = 'telemetry' AND preset IS NOT NULL
       GROUP BY preset ORDER BY installs DESC`
    )
      .bind(cutoff30d)
      .all(),
  ]);

  return jsonResponse({
    generated_at: new Date(nowSecs * 1000).toISOString(),
    active_installs: {
      "24h": active24h,
      "7d": active7d,
      "30d": active30d,
    },
    breakdowns_30d: {
      launcher_version: byLauncher.results,
      minivi_version: byMiniVi.results,
      gpu: byGpu.results,
      rt_mode: byRt.results,
      preset: byPreset.results,
    },
  });
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (request.method === "POST" && url.pathname === "/ping") {
      return handlePing(request, env);
    }
    if (request.method === "GET" && url.pathname === "/online") {
      return handleOnline(env);
    }
    if (request.method === "GET" && url.pathname === "/stats") {
      return handleStats(request, env);
    }
    if (request.method === "GET" && url.pathname === "/health") {
      return jsonResponse({ ok: true });
    }
    return jsonResponse({ error: "not_found" }, 404);
  },
};
