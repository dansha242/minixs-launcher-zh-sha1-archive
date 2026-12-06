import type {
  InstalledBuild,
  LauncherAdvisories,
  MiniViReleaseInfo,
} from "../types/launcher";

interface ParsedReleaseVersion {
  core: number[];
  prerelease: string | null;
  isCalVer: boolean;
  isSemVerV2Plus: boolean;
}

function parseReleaseVersion(tag: string): ParsedReleaseVersion | null {
  const norm = tag.trim().replace(/^v/i, "");
  if (!norm) return null;
  const withoutBuild = norm.split("+")[0] ?? "";
  const dashIdx = withoutBuild.indexOf("-");
  const coreStr = (dashIdx >= 0 ? withoutBuild.slice(0, dashIdx) : withoutBuild).trim();
  const prerelease = dashIdx >= 0 ? withoutBuild.slice(dashIdx + 1).trim() || null : null;

  const parts = coreStr.split(".");
  if (parts.length < 2) return null;
  const core = parts.map((p) => (/^\d+$/.test(p) ? Number(p) : NaN));
  if (!core.every((n) => Number.isFinite(n))) return null;

  const first = core[0] ?? 0;
  return {
    core,
    prerelease,
    isCalVer: first >= 2000,
    isSemVerV2Plus: first >= 2 && first < 2000,
  };
}

function comparePrerelease(a: string, b: string): number {
  const ap = a.split(/[.-]/);
  const bp = b.split(/[.-]/);
  const len = Math.max(ap.length, bp.length);
  for (let i = 0; i < len; i++) {
    const as = ap[i];
    const bs = bp[i];
    if (as === undefined && bs === undefined) return 0;
    if (as === undefined) return -1;
    if (bs === undefined) return 1;
    if (/^\d+$/.test(as) && /^\d+$/.test(bs)) {
      const diff = Number(as) - Number(bs);
      if (diff !== 0) return diff;
    } else {
      const cmp = as.toLowerCase().localeCompare(bs.toLowerCase());
      if (cmp !== 0) return cmp;
    }
  }
  return 0;
}

/**
 * Compares two version/release tags with explicit legacy CalVer (`v2026.*`) -> MiniXS SemVer
 * (`v2.0.0+`) transition awareness so `v2.0.0` ALWAYS evaluates newer than `v2026.12.04.10` or
 * `v2026.12.06.08-test.8` (never treating `2026 > 2` as newer).
 * Returns `true` strictly when `candidate` is newer than `current`.
 */
export function isReleaseTagNewer(candidate: string, current: string): boolean {
  const cNorm = candidate.trim().replace(/^v/i, "");
  const curNorm = current.trim().replace(/^v/i, "");
  if (!cNorm || !curNorm || cNorm.toLowerCase() === curNorm.toLowerCase()) return false;

  const a = parseReleaseVersion(candidate);
  const b = parseReleaseVersion(current);
  if (a && b) {
    // MiniXS SemVer v2.0.0+ ALWAYS supersedes legacy MiniVI CalVer v2026.*
    if (a.isSemVerV2Plus && b.isCalVer) return true;
    if (a.isCalVer && b.isSemVerV2Plus) return false;

    const len = Math.max(a.core.length, b.core.length);
    for (let i = 0; i < len; i++) {
      const av = a.core[i] ?? 0;
      const bv = b.core[i] ?? 0;
      if (av !== bv) return av > bv;
    }
    if (a.prerelease === null && b.prerelease !== null) return true;
    if (a.prerelease !== null && b.prerelease === null) return false;
    if (a.prerelease !== null && b.prerelease !== null) {
      return comparePrerelease(a.prerelease, b.prerelease) > 0;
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
