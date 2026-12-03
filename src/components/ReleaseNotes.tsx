import type { ReactNode } from "react";

interface ReleaseNotesProps {
  body: string;
  onOpenExternalUrl: (url: string) => void;
  maxBlocks?: number;
}

function renderInline(
  text: string,
  onOpenExternalUrl: (url: string) => void,
  keyPrefix: string
): ReactNode[] {
  const nodes: ReactNode[] = [];
  const tokenRe = /(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\(https?:\/\/[^)]+\))/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  let idx = 0;

  while ((match = tokenRe.exec(text)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(text.slice(lastIndex, match.index));
    }
    const token = match[0];
    if (token.startsWith("**") && token.endsWith("**")) {
      const inner = token.slice(2, -2);
      nodes.push(
        <strong key={`${keyPrefix}-b-${idx++}`} style={{ color: "var(--text-primary)" }}>
          {renderInline(inner, onOpenExternalUrl, `${keyPrefix}-bi-${idx}`)}
        </strong>
      );
    } else if (token.startsWith("`") && token.endsWith("`")) {
      nodes.push(
        <code key={`${keyPrefix}-c-${idx++}`} className="notes-code-inline">
          {token.slice(1, -1)}
        </code>
      );
    } else if (token.startsWith("[")) {
      const linkMatch = /^\[([^\]]+)\]\((https?:\/\/[^)]+)\)$/.exec(token);
      if (linkMatch) {
        const label = linkMatch[1];
        const url = linkMatch[2];
        nodes.push(
          <button
            key={`${keyPrefix}-l-${idx++}`}
            type="button"
            className="notes-link"
            onClick={() => onOpenExternalUrl(url)}
            title={url}
          >
            {label}
          </button>
        );
      } else {
        nodes.push(token);
      }
    }
    lastIndex = match.index + token.length;
  }

  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex));
  }
  return nodes;
}

type Block =
  | { kind: "heading"; text: string }
  | { kind: "paragraph"; text: string }
  | { kind: "list"; items: string[] }
  | { kind: "code"; text: string };

function parseMarkdownBlocks(raw: string): Block[] {
  const lines = raw.replace(/\r\n/g, "\n").split("\n");
  const blocks: Block[] = [];
  let i = 0;

  while (i < lines.length) {
    const trimmed = lines[i].trim();
    if (!trimmed) {
      i++;
      continue;
    }

    // Fenced code blocks
    if (trimmed.startsWith("```")) {
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !lines[i].trim().startsWith("```")) {
        codeLines.push(lines[i]);
        i++;
      }
      if (i < lines.length) i++;
      if (codeLines.length > 0) {
        blocks.push({ kind: "code", text: codeLines.join("\n") });
      }
      continue;
    }

    // Skip blockquote GitHub alert markers (already shown cleanly in our warning banner)
    if (trimmed.startsWith(">")) {
      while (i < lines.length && lines[i].trim().startsWith(">")) {
        i++;
      }
      continue;
    }

    // Headings (# .. ####)
    const headingMatch = /^#{1,6}\s+(.+)$/.exec(trimmed);
    if (headingMatch) {
      blocks.push({ kind: "heading", text: headingMatch[1].trim() });
      i++;
      continue;
    }

    // Horizontal rules
    if (/^[-*_]{3,}$/.test(trimmed)) {
      i++;
      continue;
    }

    // Unordered list items
    if (/^[-*+]\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^[-*+]\s+/.test(lines[i].trim())) {
        items.push(lines[i].trim().replace(/^[-*+]\s+/, ""));
        i++;
      }
      blocks.push({ kind: "list", items });
      continue;
    }

    // Paragraph (coalesce contiguous plain lines)
    const paraLines: string[] = [];
    while (
      i < lines.length &&
      lines[i].trim() !== "" &&
      !lines[i].trim().startsWith("#") &&
      !lines[i].trim().startsWith("```") &&
      !lines[i].trim().startsWith(">") &&
      !/^[-*+]\s+/.test(lines[i].trim())
    ) {
      paraLines.push(lines[i].trim());
      i++;
    }
    if (paraLines.length > 0) {
      blocks.push({ kind: "paragraph", text: paraLines.join(" ") });
    }
  }

  return blocks;
}

export function ReleaseNotes({ body, onOpenExternalUrl, maxBlocks }: ReleaseNotesProps) {
  const allBlocks = parseMarkdownBlocks(body);
  const blocks = maxBlocks ? allBlocks.slice(0, maxBlocks) : allBlocks;

  if (blocks.length === 0) {
    return (
      <div className="notes-article">
        <p className="notes-p" style={{ color: "var(--text-muted)" }}>
          No release notes published for this build.
        </p>
      </div>
    );
  }

  return (
    <div className="notes-article">
      {blocks.map((b, idx) => {
        if (b.kind === "heading") {
          return (
            <h3 key={idx} className="notes-h">
              {renderInline(b.text, onOpenExternalUrl, `h-${idx}`)}
            </h3>
          );
        }
        if (b.kind === "list") {
          return (
            <ul key={idx} className="notes-ul">
              {b.items.map((item, j) => (
                <li key={j}>{renderInline(item, onOpenExternalUrl, `li-${idx}-${j}`)}</li>
              ))}
            </ul>
          );
        }
        if (b.kind === "code") {
          return (
            <pre key={idx} className="notes-code-block">
              {b.text}
            </pre>
          );
        }
        return (
          <p key={idx} className="notes-p">
            {renderInline(b.text, onOpenExternalUrl, `p-${idx}`)}
          </p>
        );
      })}
    </div>
  );
}
