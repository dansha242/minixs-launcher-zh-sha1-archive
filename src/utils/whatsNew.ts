/**
 * Plain-English "What's New" parser for GitHub Releases (both MiniVI-Launcher and MiniVI).
 *
 * Rules:
 * 1. If the release body includes a `## What's New` or `## Highlights` section, display ONLY
 *    those clean bullets.
 * 2. Otherwise, strip technical noise (code blocks, checksum/asset tables, commit SHAs,
 *    PR numbers, file paths, env-var / CLI / compiler jargon, boilerplate) and present
 *    3–6 short, plain-English, strictly title-neutral bullets.
 */

export interface ParsedWhatsNew {
  bullets: string[];
  usedCuratedSection: boolean;
}

const SKIP_SECTION_RE =
  /^#{1,4}\s*(?:what['’]s\s+changed|changes|commits?|changelog|cli\s+usage|usage|checksums?|sha-?256|assets?|downloads?|build\s+info|new\s+contributors|(?:minixs|minivi)\s+launcher\s+for\s+windows|technical\s+details|install(?:ation)?)\b/i;

const CURATED_HEADING_RE = /^#{1,4}\s*(?:what['’]s\s+new|highlights)\b/i;

const BOILERPLATE_LINE_RE =
  /(?:^|\b)(?:full\s+changelog|recommended\s+gui\s+launcher|portable\s*\(no\s+install\)|download\s+(?:minixs|minivi)-launcher|start\s+menu\s+shortcuts|sha-?256\s+checksum|(?:minixs|minivi)\.exe\.sha256|sha256sums\.txt|made\s+their\s+first\s+contribution)/i;

const RAW_GIT_COMMIT_LINE_RE =
  /(?:\bby\s+@[a-z0-9_-]+\s+in\s+(?:https?:\/\/|#\d+)|^merge\s+(?:pull\s+request|branch)\b|^(?:chore|ci|build|deps|bump|refactor|style|test|feat|fix|perf|docs)\s*(?:\([^)]*\))?:)/i;

function cleanLineToPlainEnglish(raw: string): string {
  let line = raw.trim();
  if (!line) return "";

  // Strip leading bullet/numbering/blockquote markers
  line = line.replace(/^[>*•\-+]\s+/, "").replace(/^\d+\.\s+/, "").trim();

  // Strip markdown links [text](url) -> text, and bare URLs
  line = line.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1");
  line = line.replace(/https?:\/\/\S+/gi, "");

  // Strip GitHub auto-release suffixes ("by @user in ...", "in #123", "(#123)")
  line = line.replace(/\bby\s+@[a-z0-9_-]+(?:\s+in\b.*)?$/i, "");
  line = line.replace(/\(\s*#\d+\s*\)/g, "");
  line = line.replace(/\bin\s+#\d+\b/gi, "");
  line = line.replace(/(?:^|\s)#\d+\b/g, " ");
  line = line.replace(/@[a-z0-9_-]+/gi, "");

  // Strip markdown emphasis / inline code
  line = line.replace(/\*\*([^*]+)\*\*/g, "$1");
  line = line.replace(/__([^_]+)__/g, "$1");
  line = line.replace(/`([^`]+)`/g, "$1");

  // Strip leading version tags like "v0.1.32: " or "v2026.12.03.04 - "
  line = line.replace(/^v?\d+\.\d+(?:\.\d+){1,2}\s*[:\-–—]\s*/i, "");

  // Strip conventional commit prefixes ("feat(ui): ", "fix: ")
  line = line.replace(/^(?:feat|fix|perf|ui|ux|docs)\s*(?:\([^)]*\))?:\s*/i, "");

  // Strip commit SHAs (7-40 hex chars)
  line = line.replace(/\(\s*[0-9a-f]{7,40}\s*\)/gi, "");
  line = line.replace(/\b[0-9a-f]{7,40}\b/g, (m) => (/[a-f]/i.test(m) && /\d/.test(m) ? "" : m));

  // Strip file paths & source filenames
  line = line.replace(/(?:[A-Za-z]:\\|\/(?:src|src-tauri|worker|scripts))[^\s,;)]+/g, "");
  line = line.replace(/\b(?:src-tauri|src|worker|scripts)\/[\w./-]+/gi, "");
  line = line.replace(
    /\b[\w-]+\.(?:rs|tsx|ts|css|json|jsonc|toml|lock|cmd|bat|yml|yaml|sha256)\b/gi,
    ""
  );

  // Strip env vars & CLI flags & low-level Win32/compiler identifiers
  line = line.replace(/\b(?:VICTORY|MINIVI)_[A-Z0-9_]+(?:=\S+)?/g, "");
  line = line.replace(/(?:^|\s)--[a-z0-9_-]+(?:=\S+)?/gi, " ");
  line = line.replace(/\b(?:cargo\s+test|cargo\s+build|rustc|clippy|serde|tauri\.conf)\b/gi, "");

  // Clean up leftover empty brackets, double punctuation, and whitespace
  line = line.replace(/\(\s*[,;/\s-]*\s*\)/g, "");
  line = line.replace(/\[\s*\]/g, "");
  line = line.replace(/\s+([,.;:!?])/g, "$1");
  line = line.replace(/\s{2,}/g, " ").trim();
  line = line.replace(/^[,;:\-–—/|]+\s*/, "").replace(/\s*[,;:\-–—/|]+$/, "").trim();

  if (line.length < 12) return "";

  // Capitalize first character
  line = line.charAt(0).toUpperCase() + line.slice(1);

  // Keep bullets crisp & scannable without chopping curated sentences
  if (line.length > 240) {
    const cut = line.slice(0, 237);
    const lastSpace = cut.lastIndexOf(" ");
    line = `${lastSpace > 140 ? cut.slice(0, lastSpace) : cut}...`;
  }

  return line;
}

export function parseWhatsNewBullets(
  rawBody: string | null | undefined,
  maxBullets = 6
): ParsedWhatsNew {
  if (!rawBody || !rawBody.trim()) {
    return { bullets: [], usedCuratedSection: false };
  }

  const lines = rawBody.split(/\r?\n/);

  // Pass 1: Look for an explicit `## What's New` or `## Highlights` section
  let inCurated = false;
  let inCodeFence = false;
  const curated: string[] = [];

  for (const raw of lines) {
    const trimmed = raw.trim();
    if (trimmed.startsWith("```")) {
      inCodeFence = !inCodeFence;
      continue;
    }
    if (inCodeFence) continue;

    if (/^#{1,4}\s+/.test(trimmed)) {
      if (CURATED_HEADING_RE.test(trimmed)) {
        inCurated = true;
        continue;
      }
      if (inCurated) {
        break;
      }
      continue;
    }

    if (!inCurated || !trimmed || trimmed.startsWith("|") || /^[-*_]{3,}$/.test(trimmed)) {
      continue;
    }
    if (BOILERPLATE_LINE_RE.test(trimmed)) continue;

    const cleaned = cleanLineToPlainEnglish(trimmed);
    if (cleaned && !curated.some((b) => b.toLowerCase() === cleaned.toLowerCase())) {
      curated.push(cleaned);
      if (curated.length >= maxBullets) break;
    }
  }

  if (curated.length > 0) {
    return { bullets: curated, usedCuratedSection: true };
  }

  // Pass 2: Automatically extract clean plain-English highlights from general release notes
  inCodeFence = false;
  let skipSection = false;
  const extracted: string[] = [];

  for (const raw of lines) {
    const trimmed = raw.trim();
    if (!trimmed) continue;

    if (trimmed.startsWith("```")) {
      inCodeFence = !inCodeFence;
      continue;
    }
    if (inCodeFence) continue;
    if (trimmed.startsWith("<!--") || trimmed.startsWith("|") || /^[-*_]{3,}$/.test(trimmed)) {
      continue;
    }

    if (/^#{1,6}\s+/.test(trimmed)) {
      skipSection = SKIP_SECTION_RE.test(trimmed);
      continue;
    }
    if (skipSection) continue;
    if (BOILERPLATE_LINE_RE.test(trimmed)) continue;

    // Prefer explicit bullet items, or short top-level summary sentences
    const isBullet = /^[>*•\-+]\s+/.test(trimmed) || /^\d+\.\s+/.test(trimmed);
    if (!isBullet && extracted.length >= 3) continue;

    const withoutMarker = trimmed.replace(/^[>*•\-+]\s+/, "").trim();
    if (RAW_GIT_COMMIT_LINE_RE.test(withoutMarker)) continue;

    const cleaned = cleanLineToPlainEnglish(trimmed);
    if (!cleaned) continue;
    if (extracted.some((b) => b.toLowerCase() === cleaned.toLowerCase())) continue;

    extracted.push(cleaned);
    if (extracted.length >= maxBullets) break;
  }

  return { bullets: extracted, usedCuratedSection: false };
}

export const FALLBACK_LAUNCHER_HIGHLIGHTS: string[] = [
  "Zero-friction newcomer launch: when no MiniXS build is installed yet, the main Play button turns directly into Download MiniXS v2.1.0, and the new 1-click Auto-Tune for My PC button sets safe resolution, RT, DXGI Auto Stream Budget, and a compatible Frame Generation backend for your hardware.",
  "Fixed silent Frame Generation off on RTX 20/30-series & AMD GPUs (thanks @arthurvanl, PR #6): selecting DLSS Frame Gen on a GPU without DLSS FG support now falls back automatically to a compatible backend instead of disabling Frame Generation.",
  "Pre-launch safety guardrails & friendly shader notice: warns before launching 6 GB VRAM GPUs with RT or >1080p, prevents the incompatible 720p + FSR4 crash combo with 1-click safe fixes, and displays a concise background shader-compile banner on new builds.",
  "Top-level Saves tab, unified Updates area & cleaner Graphics settings: Saves now has its own sidebar tab (Quick Backup, Open Folder, Import, Restore), MiniXS and Launcher updates live together, and manual Stream Budget overrides are tucked into Advanced Settings so MiniXS v2.1+'s DXGI Auto Stream Budget stays active by default.",
];
