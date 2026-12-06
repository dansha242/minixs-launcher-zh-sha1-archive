import type {
  InstalledBuild,
  LauncherAdvisories,
  MiniViReleaseInfo,
} from "../types/launcher";

/**
 * Compares two version/release tags numerically across dot/dash-separated segments
 * (e.g. `v2026.12.03.04` > `v2026.12.03.03`, `v2026.12.03.10` > `v2026.12.03.09`).
 * Returns `true` strictly when `candidate` is newer than `current`.
 */
export function isReleaseTagNewer(candidate: string, current: string): boolean {
  const cNorm = candidate.trim().replace(/^v/i, "");
  const curNorm = current.trim().replace(/^v/i, "");
  if (!cNorm || !curNorm || cNorm === curNorm) return false;

  const parseParts = (s: string): number[] | null => {
    const clean = s.split(/[-+\s]/)[0];
    const parts = clean.split(".");
    if (parts.length < 2) return null;
    const nums = parts.map((p) => (/^\d+$/.test(p) ? Number(p) : NaN));
    return nums.every((n) => Number.isFinite(n)) ? nums : null;
  };

  const a = parseParts(cNorm);
  const b = parseParts(curNorm);
  if (a && b) {
    const len = Math.max(a.length, b.length);
    for (let i = 0; i < len; i++) {
      const av = a[i] ?? 0;
      const bv = b[i] ?? 0;
      if (av !== bv) return av > bv;
    }
    return false;
  }

  return cNorm > curNorm;
}

/**
 * Filters GitHub releases based on verified tester status:
 * - General public (`isVerifiedTester === false`) ONLY sees stable (`!r.prerelease`) releases.
 * - Verified testers (`isVerifiedTester === true`) see both stable and pre-release builds.
 */
export function filterVisibleMiniViReleases(
  releases: MiniViReleaseInfo[],
  isVerifiedTester: boolean
): MiniViReleaseInfo[] {
  if (isVerifiedTester) return releases;
  return releases.filter((r) => !r.prerelease);
}

/**
 * Picks the recommended stable (`!prerelease`) MiniVI release, honoring any pinned
 * `advisories.recommended_minivi_tag` (when stable) and preferring non-warned stable builds.
 * Never returns a pre-release build.
 */
export function pickRecommendedStableRelease(
  releases: MiniViReleaseInfo[],
  advisories: LauncherAdvisories | null
): MiniViReleaseInfo | null {
  const stable = releases
    .filter((r) => !r.prerelease)
    .map((r) => {
      const remoteWarning = advisories?.recalled_builds?.[r.tag_name] ?? null;
      return remoteWarning && !r.warning ? { ...r, warning: remoteWarning } : r;
    });
  if (stable.length === 0) return null;

  const pinnedTag = advisories?.recommended_minivi_tag?.trim() || null;
  return (
    (pinnedTag ? stable.find((r) => r.tag_name === pinnedTag) : null) ??
    stable.find((r) => !r.warning) ??
    stable[0] ??
    null
  );
}

/**
 * Returns the recommended non-prerelease MiniVI GitHub release if it is newer than
 * the user's currently selected build (so returning users see a clear update banner).
 */
export function findNewerStableMiniViRelease(
  releases: MiniViReleaseInfo[],
  activeBuild: InstalledBuild | null,
  advisories: LauncherAdvisories | null
): MiniViReleaseInfo | null {
  if (!activeBuild || releases.length === 0) return null;

  const candidate = pickRecommendedStableRelease(releases, advisories);
  if (!candidate) return null;
  if (candidate.tag_name === activeBuild.version) return null;
  if (!isReleaseTagNewer(candidate.tag_name, activeBuild.version)) return null;

  return candidate;
}

/**
 * Extracts a concise single-line summary from Markdown release notes.
 */
export function extractReleaseSummaryLine(body: string | null | undefined): string | null {
  if (!body) return null;
  const lines = body
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l.length > 0);

  for (const raw of lines) {
    if (raw.startsWith("```") || raw.startsWith("---") || raw.startsWith("|")) continue;
    // Strip markdown heading, bullet, and emphasis formatting
    const cleaned = raw
      .replace(/^#+\s*/, "")
      .replace(/^[-*•]\s+/, "")
      .replace(/\*\*(.+?)\*\*/g, "$1")
      .replace(/__(.+?)__/g, "$1")
      .replace(/`([^`]+)`/g, "$1")
      .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
      .trim();

    if (!cleaned || cleaned.length < 6) continue;
    // Skip redundant title-only headers like "MiniXS v2.0.0" / "MiniVI v2026.12.03.04" or generic launcher blurb
    if (/^(?:minixs|minivi)\s+v?\d/i.test(cleaned)) continue;
    if (/^recommended gui launcher:/i.test(cleaned)) continue;
    if (/^what'?s changed$/i.test(cleaned)) continue;
    if (/^cli usage/i.test(cleaned)) continue;

    return cleaned.length > 150 ? `${cleaned.slice(0, 147).trimEnd()}...` : cleaned;
  }

  return null;
}
