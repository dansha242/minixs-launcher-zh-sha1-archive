export interface PlayabilityGpuEntry {
  gpu: string;
  vram_gb: number;
  runs: number;
  avg_fps: number;
  grade: string;
}

export interface PlayabilityResponse {
  gpus?: PlayabilityGpuEntry[];
}

export type PlayabilityActionModel =
  | {
      mode: "matched";
      matched: PlayabilityGpuEntry;
      shortGpuName: string;
      primaryLabel: string;
      primaryUrl: string;
      secondaryLabel: string;
      secondaryUrl: string;
    }
  | {
      mode: "fallback";
      primaryLabel: string;
      primaryUrl: string;
    };

export const PLAYABILITY_API_URL = "https://api.minixs.dev/playability";
export const PLAYABILITY_SITE_URL = "https://playability.minixs.dev/";
export const PLAYABILITY_FETCH_TIMEOUT_MS = 4000;

const TRADEMARK_RE = /\((?:r|tm|c)\)|[®™©]/gi;
const VENDOR_PREFIX_RE =
  /^(?:nvidia\s+geforce|nvidia|amd\s+radeon|amd|ati\s+radeon|ati|intel|microsoft)\s+/i;
const BENIGN_SUFFIX_RE = /\s+(?:graphics|series|pci-?e)\b/gi;

/**
 * Normalizes a GPU name for reliable cross-driver matching (strips trademark tokens,
 * common vendor prefixes like "NVIDIA GeForce" / "AMD Radeon", and collapses whitespace).
 */
export function normalizeGpuName(raw: string | null | undefined): string {
  if (!raw) return "";
  let s = raw.replace(TRADEMARK_RE, " ").replace(/\s+/g, " ").trim();
  // Strip stacked prefixes such as "AMD Radeon(TM) ..." or "NVIDIA GeForce ..."
  for (let i = 0; i < 3; i += 1) {
    const next = s.replace(VENDOR_PREFIX_RE, "").trim();
    if (next === s) break;
    s = next;
  }
  return s.toLowerCase();
}

function normalizeGpuLoose(raw: string | null | undefined): string {
  return normalizeGpuName(raw)
    .replace(BENIGN_SUFFIX_RE, "")
    .replace(/\s+/g, " ")
    .trim();
}

/**
 * Formats a concise, readable GPU label for button copy
 * (e.g. "NVIDIA GeForce RTX 4060 Ti" -> "RTX 4060 Ti").
 */
export function formatShortGpuName(raw: string | null | undefined): string {
  if (!raw) return "";
  let s = raw.replace(TRADEMARK_RE, " ").replace(/\s+/g, " ").trim();
  for (let i = 0; i < 3; i += 1) {
    const next = s.replace(VENDOR_PREFIX_RE, "").trim();
    if (next === s) break;
    s = next;
  }
  return s || raw.trim();
}

/**
 * Matches the user's selected GPU name against playability GPU summary entries.
 * Only entries with `runs >= 1` are eligible so users are never routed to an empty filter.
 */
export function matchPlayabilityGpu(
  selectedGpuName: string | null | undefined,
  gpus: PlayabilityGpuEntry[] | null | undefined
): PlayabilityGpuEntry | null {
  const targetExact = normalizeGpuName(selectedGpuName);
  if (!targetExact || !Array.isArray(gpus) || gpus.length === 0) {
    return null;
  }

  const eligible = gpus.filter(
    (entry) =>
      entry &&
      typeof entry.gpu === "string" &&
      entry.gpu.trim().length > 0 &&
      typeof entry.runs === "number" &&
      Number.isFinite(entry.runs) &&
      entry.runs >= 1
  );
  if (eligible.length === 0) return null;

  const exactMatches = eligible.filter(
    (entry) => normalizeGpuName(entry.gpu) === targetExact
  );
  if (exactMatches.length > 0) {
    return exactMatches.reduce((best, cur) => (cur.runs > best.runs ? cur : best));
  }

  const targetLoose = normalizeGpuLoose(selectedGpuName);
  if (!targetLoose) return null;
  const looseMatches = eligible.filter(
    (entry) => normalizeGpuLoose(entry.gpu) === targetLoose
  );
  if (looseMatches.length > 0) {
    return looseMatches.reduce((best, cur) => (cur.runs > best.runs ? cur : best));
  }

  return null;
}

export function buildPlayabilityGpuUrl(matchedGpu: string): string {
  return `${PLAYABILITY_SITE_URL}?gpu=${encodeURIComponent(matchedGpu.trim())}`;
}

/**
 * Computes the two-condition Playability button model:
 * - Online & matched GPU has >= 1 run:
 *   Primary "<Short GPU Name> Results (<N> runs)" + Secondary "All GPUs (playability.minixs.dev)"
 * - Offline / error / 0 matching runs:
 *   Hide GPU-filtered button and promote "Open playability.minixs.dev" to primary.
 */
export function resolvePlayabilityAction(
  selectedGpuName: string | null | undefined,
  gpus: PlayabilityGpuEntry[] | null | undefined
): PlayabilityActionModel {
  const matched = matchPlayabilityGpu(selectedGpuName, gpus);
  if (!matched) {
    return {
      mode: "fallback",
      primaryLabel: "Open playability.minixs.dev",
      primaryUrl: PLAYABILITY_SITE_URL,
    };
  }

  const shortGpuName = formatShortGpuName(matched.gpu) || formatShortGpuName(selectedGpuName);
  const runCount = Math.floor(matched.runs);
  const runsLabel = `${runCount} ${runCount === 1 ? "run" : "runs"}`;

  return {
    mode: "matched",
    matched,
    shortGpuName,
    primaryLabel: `${shortGpuName} Results (${runsLabel})`,
    primaryUrl: buildPlayabilityGpuUrl(matched.gpu),
    secondaryLabel: "All GPUs (playability.minixs.dev)",
    secondaryUrl: PLAYABILITY_SITE_URL,
  };
}

let sessionCache: PlayabilityGpuEntry[] | null | undefined = undefined;
let inFlightFetch: Promise<PlayabilityGpuEntry[] | null> | null = null;

export function getCachedPlayabilityGpus(): PlayabilityGpuEntry[] | null | undefined {
  return sessionCache;
}

export function resetPlayabilitySessionCacheForTests(): void {
  sessionCache = undefined;
  inFlightFetch = null;
}

/**
 * Fetches `GET https://api.minixs.dev/playability` non-blocking with a strict 4s timeout,
 * caching the result in memory for the current launcher session. Never throws.
 */
export async function fetchPlayabilityGpusSession(
  fetchImpl: typeof fetch = fetch,
  timeoutMs: number = PLAYABILITY_FETCH_TIMEOUT_MS
): Promise<PlayabilityGpuEntry[] | null> {
  if (sessionCache !== undefined) {
    return sessionCache;
  }
  if (inFlightFetch) {
    return inFlightFetch;
  }

  inFlightFetch = (async () => {
    const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
    const timer =
      controller != null
        ? globalThis.setTimeout(() => {
            controller.abort();
          }, timeoutMs)
        : null;
    try {
      const response = await fetchImpl(PLAYABILITY_API_URL, {
        method: "GET",
        headers: { Accept: "application/json" },
        signal: controller?.signal,
      });
      if (!response.ok) {
        sessionCache = null;
        return null;
      }
      const data = (await response.json()) as PlayabilityResponse | null;
      if (!data || !Array.isArray(data.gpus)) {
        sessionCache = null;
        return null;
      }
      const cleaned = data.gpus.filter(
        (g): g is PlayabilityGpuEntry =>
          Boolean(g) &&
          typeof g.gpu === "string" &&
          typeof g.runs === "number" &&
          Number.isFinite(g.runs)
      );
      sessionCache = cleaned;
      return cleaned;
    } catch {
      sessionCache = null;
      return null;
    } finally {
      if (timer != null) {
        globalThis.clearTimeout(timer);
      }
      inFlightFetch = null;
    }
  })();

  return inFlightFetch;
}
