import { useMemo, useState } from "react";
import {
  AlertTriangle,
  ExternalLink,
  FlaskConical,
  FolderOpen,
  Plus,
  Puzzle,
  RefreshCw,
  Search,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";

import type { ModEntry, ModsState } from "../types/launcher";

const PORTWATCH_MODS_CATALOG_URL = "https://portwatch-vi.xyz/mods/";

interface ModsViewProps {
  modsState: ModsState | null;
  modsBusy: boolean;
  activeProfileId: string;
  activeBuildExeName: string | null;
  onRefreshMods: () => void;
  onOpenModsFolder: () => void;
  onAddModFile: () => Promise<{
    status: "copied" | "exists" | "cancelled" | "error";
    sourcePath?: string;
    fileName?: string;
  }>;
  onConfirmOverwriteMod: (sourcePath: string) => Promise<void>;
  onToggleMod: (path: string, enabled: boolean) => void;
  onSetAllModsEnabled: (enabled: boolean) => void;
  onRemoveMod: (path: string) => Promise<void>;
  onToggleWinmmProxy: (enabled: boolean) => void;
  onOpenExternalUrl: (url: string) => void;
}

type ModFilter = "all" | "active" | "disabled";

function formatFileSize(bytes: number): string {
  const kb = Math.max(1, Math.round(bytes / 1024));
  return kb >= 1024 ? `${(kb / 1024).toFixed(1)} MB` : `${kb} KB`;
}

function sourceFolderBadge(source: string): string {
  if (source === "build") return "<exe>\\mods";
  if (source === "parent") return "builds\\mods";
  return "%LOCALAPPDATA%\\larp\\mods";
}

export function ModsView({
  modsState,
  modsBusy,
  activeProfileId,
  activeBuildExeName,
  onRefreshMods,
  onOpenModsFolder,
  onAddModFile,
  onConfirmOverwriteMod,
  onToggleMod,
  onSetAllModsEnabled,
  onRemoveMod,
  onToggleWinmmProxy,
  onOpenExternalUrl,
}: ModsViewProps) {
  const [searchQuery, setSearchQuery] = useState("");
  const [filter, setFilter] = useState<ModFilter>("all");
  const [pendingOverwrite, setPendingOverwrite] = useState<{
    sourcePath: string;
    fileName: string;
  } | null>(null);
  const [pendingRemove, setPendingRemove] = useState<ModEntry | null>(null);

  const isPortWatchLab =
    activeProfileId === "portwatch-lab" || activeProfileId === "portwatch-lab-rt";

  const mods = modsState?.mods ?? [];
  const enabledCount = useMemo(() => mods.filter((m) => m.enabled).length, [mods]);
  const disabledCount = mods.length - enabledCount;

  const filteredMods = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return mods.filter((m) => {
      if (filter === "active" && !m.enabled) return false;
      if (filter === "disabled" && m.enabled) return false;
      if (!q) return true;
      return (
        m.display_name.toLowerCase().includes(q) ||
        m.file_name.toLowerCase().includes(q) ||
        m.ext.toLowerCase().includes(q) ||
        sourceFolderBadge(m.source).toLowerCase().includes(q)
      );
    });
  }, [mods, searchQuery, filter]);

  const handleAddClick = async () => {
    const res = await onAddModFile();
    if (res.status === "exists" && res.sourcePath && res.fileName) {
      setPendingOverwrite({ sourcePath: res.sourcePath, fileName: res.fileName });
    }
  };

  const exeLabel = activeBuildExeName || "MiniXS.exe";
  const hasActiveWinmm = Boolean(modsState?.winmm_proxy_path);
  const hasDisabledWinmm = Boolean(modsState?.winmm_proxy_disabled_path);

  return (
    <div className="view-pad">
      {/* Header + Toolbar */}
      <div className="view-head" style={{ flexWrap: "wrap", gap: 12 }}>
        <div>
          <h1 className="view-title" style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
            <Puzzle size={17} strokeWidth={1.9} />
            <span>Mods</span>
            <span
              className="mono"
              style={{
                fontSize: 10.5,
                fontWeight: 600,
                padding: "2px 7px",
                borderRadius: 99,
                border: "1px solid var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              MiniXS v2.1.0+
            </span>
          </h1>
          <p className="view-sub">
            Native <span className="mono">.dll</span> / <span className="mono">.asi</span> loader
            and <span className="mono">victory_on_title_mapped</span> hooks (e.g., VISE / SHVI).{" "}
            {mods.length > 0 ? (
              <span>
                <strong>{enabledCount}</strong> active · {disabledCount} disabled
              </span>
            ) : (
              <span>No mods installed yet.</span>
            )}
          </p>
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: 7, flexWrap: "wrap" }}>
          <button
            type="button"
            className="btn btn-primary"
            disabled={modsBusy}
            onClick={handleAddClick}
          >
            <Plus size={14} />
            <span>Add Mod (.dll / .asi)</span>
          </button>
          <button
            type="button"
            className="btn"
            disabled={modsBusy}
            onClick={onOpenModsFolder}
          >
            <FolderOpen size={14} />
            <span>Open Mods Folder</span>
          </button>
          <button
            type="button"
            className="btn"
            disabled={modsBusy}
            onClick={onRefreshMods}
            title="Rescan mods folders"
          >
            <RefreshCw size={14} />
            <span>Rescan</span>
          </button>
          <button
            type="button"
            className="btn"
            onClick={() => onOpenExternalUrl(PORTWATCH_MODS_CATALOG_URL)}
            title={PORTWATCH_MODS_CATALOG_URL}
          >
            <ExternalLink size={14} />
            <span>Browse Open-Source Mods</span>
          </button>
        </div>
      </div>

      {/* PortWatch Lab Mode Isolation Banner */}
      {isPortWatchLab && (
        <div
          className="notice-strip"
          role="status"
          aria-label="PortWatch Lab Mode mod isolation"
          style={{ marginBottom: 14, alignItems: "flex-start", gap: 10 }}
        >
          <FlaskConical
            size={16}
            strokeWidth={1.9}
            style={{ color: "var(--accent)", flexShrink: 0, marginTop: 1 }}
          />
          <div style={{ display: "flex", flexDirection: "column", gap: 3, fontSize: 12.5 }}>
            <strong style={{ color: "var(--text-primary)" }}>
              PortWatch Lab Mode active &mdash; all mods &amp; winmm.dll proxies are temporarily
              bypassed via <span className="mono">LARP_NO_MODS=1</span> and automatically restored
              when you switch profiles.
            </strong>
            <span style={{ color: "var(--text-secondary)", fontSize: 12 }}>
              Your files in <span className="mono">mods\</span> are never modified or deleted when
              running Lab presets.
              {hasActiveWinmm
                ? ` Because Windows delay-loads winmm.dll beside ${exeLabel} even with LARP_NO_MODS=1, disable the proxy card below before launching a clean Lab run.`
                : ""}
            </span>
          </div>
        </div>
      )}

      {/* Overwrite Confirmation Prompt (Add Mod) */}
      {pendingOverwrite && (
        <div
          className="notice-strip warn"
          role="alertdialog"
          aria-label="Confirm overwrite existing mod"
          style={{
            marginBottom: 14,
            justifyContent: "space-between",
            alignItems: "center",
            gap: 12,
            flexWrap: "wrap",
          }}
        >
          <div style={{ display: "flex", alignItems: "flex-start", gap: 8, flex: 1, minWidth: 260 }}>
            <AlertTriangle size={15} style={{ color: "var(--warn)", flexShrink: 0, marginTop: 1 }} />
            <span style={{ fontSize: 12.5, color: "var(--text-secondary)" }}>
              <strong style={{ color: "var(--text-primary)" }}>
                <span className="mono">{pendingOverwrite.fileName}</span> already exists in your
                mods folder.
              </strong>{" "}
              Overwrite it with the newly selected file?
            </span>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
            <button
              type="button"
              className="btn"
              disabled={modsBusy}
              onClick={() => setPendingOverwrite(null)}
            >
              Cancel
            </button>
            <button
              type="button"
              className="btn btn-primary"
              disabled={modsBusy}
              onClick={async () => {
                const src = pendingOverwrite.sourcePath;
                setPendingOverwrite(null);
                await onConfirmOverwriteMod(src);
              }}
            >
              Overwrite Mod
            </button>
          </div>
        </div>
      )}

      {/* Dedicated winmm.dll Proxy Card (when detected active or disabled beside active exe) */}
      {(hasActiveWinmm || hasDisabledWinmm) && (
        <section className="section-block" style={{ marginBottom: 18 }}>
          <h2 className="section-heading">winmm.dll Proxy ({exeLabel})</h2>
          <div className="flat-list">
            <div
              className="flat-row"
              style={{
                alignItems: "flex-start",
                padding: "12px 14px",
                borderRadius: 8,
                background: hasActiveWinmm ? "rgba(245, 158, 11, 0.08)" : undefined,
              }}
            >
              <div className="flat-row-main">
                <span
                  className="flat-row-title"
                  style={{
                    display: "inline-flex",
                    alignItems: "center",
                    gap: 7,
                    color: hasActiveWinmm ? "var(--warn)" : "var(--text-primary)",
                  }}
                >
                  {hasActiveWinmm ? (
                    <AlertTriangle size={14} />
                  ) : (
                    <ShieldCheck size={14} style={{ color: "var(--ok)" }} />
                  )}
                  <span>
                    {hasActiveWinmm
                      ? `winmm.dll Proxy Active Beside ${exeLabel}`
                      : `winmm.dll Proxy Disabled Beside ${exeLabel}`}
                  </span>
                  <span
                    className="mono"
                    style={{
                      fontSize: 10,
                      padding: "1px 6px",
                      borderRadius: 4,
                      border: "1px solid var(--border-subtle)",
                      color: hasActiveWinmm ? "var(--warn)" : "var(--ok)",
                    }}
                  >
                    {hasActiveWinmm ? "ACTIVE" : "DISABLED"}
                  </span>
                </span>
                <span className="flat-row-sub">
                  {hasActiveWinmm
                    ? `Windows loads winmm.dll beside ${exeLabel} even when LARP_NO_MODS=1 is set. Disable it safely (renames to winmm.dll.disabled) before clean PortWatch Lab runs.`
                    : `Safely renamed to winmm.dll.disabled beside ${exeLabel}. Clean for PortWatch Lab runs; toggle on to restore it anytime.`}
                </span>
                <span className="flat-row-sub mono" style={{ marginTop: 3 }}>
                  {modsState?.winmm_proxy_path ?? modsState?.winmm_proxy_disabled_path}
                </span>
              </div>
              <div style={{ display: "flex", alignItems: "center", gap: 10, flexShrink: 0 }}>
                <label
                  className="switch"
                  title={
                    hasActiveWinmm
                      ? "Disable winmm.dll (rename to winmm.dll.disabled)"
                      : "Re-enable winmm.dll"
                  }
                >
                  <input
                    type="checkbox"
                    checked={hasActiveWinmm}
                    disabled={modsBusy}
                    onChange={(e) => onToggleWinmmProxy(e.target.checked)}
                  />
                  <span className="switch-track">
                    <span className="switch-thumb" />
                  </span>
                </label>
              </div>
            </div>
          </div>
        </section>
      )}

      {/* Quick Controls: Search + Filter Pills + Bulk Enable/Disable */}
      <section className="section-block">
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 10,
            marginBottom: 12,
            flexWrap: "wrap",
          }}
        >
          <div style={{ position: "relative", flex: "1 1 240px", maxWidth: 360 }}>
            <Search
              size={14}
              style={{
                position: "absolute",
                left: 10,
                top: "50%",
                transform: "translateY(-50%)",
                color: "var(--text-muted)",
                pointerEvents: "none",
              }}
            />
            <input
              type="text"
              className="input"
              style={{ width: "100%", paddingLeft: 32, paddingRight: searchQuery ? 30 : 10 }}
              placeholder="Search mods by name or filename..."
              aria-label="Search installed mods"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
            />
            {searchQuery && (
              <button
                type="button"
                className="icon-btn"
                onClick={() => setSearchQuery("")}
                aria-label="Clear search"
                title="Clear search"
                style={{
                  position: "absolute",
                  right: 5,
                  top: "50%",
                  transform: "translateY(-50%)",
                }}
              >
                <X size={13} />
              </button>
            )}
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            <div className="seg" role="tablist" aria-label="Filter mods by status">
              <button
                type="button"
                className={filter === "all" ? "active" : ""}
                onClick={() => setFilter("all")}
              >
                All ({mods.length})
              </button>
              <button
                type="button"
                className={filter === "active" ? "active" : ""}
                onClick={() => setFilter("active")}
              >
                Active ({enabledCount})
              </button>
              <button
                type="button"
                className={filter === "disabled" ? "active" : ""}
                onClick={() => setFilter("disabled")}
              >
                Disabled ({disabledCount})
              </button>
            </div>

            <button
              type="button"
              className="btn"
              disabled={modsBusy || disabledCount === 0}
              onClick={() => onSetAllModsEnabled(true)}
            >
              Enable All
            </button>
            <button
              type="button"
              className="btn"
              disabled={modsBusy || enabledCount === 0}
              onClick={() => onSetAllModsEnabled(false)}
            >
              Disable All
            </button>
          </div>
        </div>

        {/* Mods List */}
        <div className="flat-list">
          {mods.length === 0 ? (
            <div className="flat-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 8, padding: "18px 16px" }}>
              <span className="flat-row-title">No .dll or .asi mods found</span>
              <span className="flat-row-sub">
                Click <strong>Add Mod (.dll / .asi)</strong> to install a mod into{" "}
                <span className="mono">%LOCALAPPDATA%\larp\mods</span>, drop files directly into{" "}
                <strong>Open Mods Folder</strong>, or browse open-source community mods.
              </span>
              <div style={{ display: "flex", gap: 8, marginTop: 4, flexWrap: "wrap" }}>
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={modsBusy}
                  onClick={handleAddClick}
                >
                  <Plus size={13} />
                  <span>Add Mod (.dll / .asi)</span>
                </button>
                <button
                  type="button"
                  className="btn"
                  onClick={() => onOpenExternalUrl(PORTWATCH_MODS_CATALOG_URL)}
                >
                  <ExternalLink size={13} />
                  <span>Browse Open-Source Mods</span>
                </button>
              </div>
            </div>
          ) : filteredMods.length === 0 ? (
            <div className="flat-row" style={{ justifyContent: "space-between", alignItems: "center" }}>
              <span className="flat-row-sub">No mods match your current search or filter.</span>
              <button
                type="button"
                className="btn"
                onClick={() => {
                  setSearchQuery("");
                  setFilter("all");
                }}
              >
                Clear Filter
              </button>
            </div>
          ) : (
            filteredMods.map((mod) => (
              <div key={mod.id} className="flat-row">
                <div className="flat-row-main">
                  <span
                    className="flat-row-title"
                    style={{
                      display: "inline-flex",
                      alignItems: "center",
                      gap: 7,
                      flexWrap: "wrap",
                      opacity: mod.enabled ? 1 : 0.65,
                    }}
                  >
                    <span>{mod.display_name}</span>
                    <span
                      className="mono"
                      style={{
                        fontSize: 10,
                        padding: "1px 6px",
                        borderRadius: 4,
                        border: "1px solid var(--border-subtle)",
                        color: mod.enabled ? "var(--text-secondary)" : "var(--text-muted)",
                        textTransform: "uppercase",
                      }}
                    >
                      .{mod.ext}
                    </span>
                    <span
                      className="mono"
                      style={{
                        fontSize: 10,
                        padding: "1px 6px",
                        borderRadius: 4,
                        background:
                          mod.source === "build"
                            ? "rgba(245, 158, 11, 0.12)"
                            : "rgba(59, 130, 246, 0.10)",
                        color: mod.source === "build" ? "var(--warn)" : "var(--text-secondary)",
                      }}
                    >
                      {sourceFolderBadge(mod.source)}
                    </span>
                    {!mod.enabled && (
                      <span style={{ fontSize: 10.5, color: "var(--text-muted)", fontWeight: 500 }}>
                        Disabled
                      </span>
                    )}
                  </span>
                  <span className="flat-row-sub mono">
                    {mod.file_name} · {formatFileSize(mod.size_bytes)}
                  </span>
                </div>

                <div style={{ display: "flex", alignItems: "center", gap: 10, flexShrink: 0 }}>
                  <label
                    className="switch"
                    title={
                      mod.enabled
                        ? `Disable ${mod.display_name} (rename to ${mod.file_name}.disabled)`
                        : `Enable ${mod.display_name}`
                    }
                  >
                    <input
                      type="checkbox"
                      checked={mod.enabled}
                      disabled={modsBusy}
                      onChange={(e) => onToggleMod(mod.path, e.target.checked)}
                    />
                    <span className="switch-track">
                      <span className="switch-thumb" />
                    </span>
                  </label>
                  <button
                    type="button"
                    className="icon-btn"
                    disabled={modsBusy}
                    onClick={() => setPendingRemove(mod)}
                    title={`Remove ${mod.file_name}`}
                    aria-label={`Remove ${mod.file_name}`}
                  >
                    <Trash2 size={14} />
                  </button>
                </div>
              </div>
            ))
          )}
        </div>

        {/* Active Folder Footer */}
        <div
          style={{
            marginTop: 12,
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 10,
            flexWrap: "wrap",
            fontSize: 11.5,
            color: "var(--text-muted)",
          }}
        >
          <span>
            Active mods folder:{" "}
            <span className="mono">{modsState?.active_mods_dir ?? "%LOCALAPPDATA%\\larp\\mods"}</span>
          </span>
          <span>
            Toggling renames <span className="mono">.dll &harr; .dll.disabled</span> /{" "}
            <span className="mono">.asi &harr; .asi.disabled</span> safely.
          </span>
        </div>
      </section>

      {/* Safe Remove Confirmation Modal */}
      {pendingRemove && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label="Confirm remove mod file"
          onClick={() => {
            if (!modsBusy) setPendingRemove(null);
          }}
        >
          <div
            className="modal-card"
            style={{ maxWidth: 440 }}
            onClick={(e) => e.stopPropagation()}
          >
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", marginBottom: 10 }}>
              <h2 style={{ margin: 0, fontSize: 16 }}>Remove Mod File?</h2>
              <button
                type="button"
                className="icon-btn"
                disabled={modsBusy}
                onClick={() => setPendingRemove(null)}
                aria-label="Close"
              >
                <X size={15} />
              </button>
            </div>
            <p style={{ margin: "0 0 10px", fontSize: 13, color: "var(--text-secondary)", lineHeight: 1.5 }}>
              Permanently delete <strong>1 file</strong> (<strong className="mono">{pendingRemove.file_name}</strong>,{" "}
              {formatFileSize(pendingRemove.size_bytes)}) from{" "}
              <span className="mono">{sourceFolderBadge(pendingRemove.source)}</span>? Only this single mod
              file inside the verified <span className="mono">mods\</span> folder will be removed. To keep
              it on disk without loading it, use the toggle switch instead.
            </p>
            <div
              className="mono"
              style={{
                fontSize: 11,
                color: "var(--text-muted)",
                background: "var(--surface-2, rgba(255,255,255,0.04))",
                padding: "8px 10px",
                borderRadius: 6,
                wordBreak: "break-all",
                marginBottom: 16,
                display: "flex",
                flexDirection: "column",
                gap: 4,
              }}
            >
              <div>
                <span style={{ color: "var(--text-secondary)" }}>Folder: </span>
                {pendingRemove.path.replace(/[\\/][^\\/]+$/, "")}
              </div>
              <div>
                <span style={{ color: "var(--text-secondary)" }}>File (1): </span>
                {pendingRemove.path}
              </div>
            </div>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button
                type="button"
                className="btn"
                disabled={modsBusy}
                onClick={() => setPendingRemove(null)}
              >
                Cancel
              </button>
              <button
                type="button"
                className="btn"
                style={{
                  background: "var(--err, #ef4444)",
                  color: "#fff",
                  borderColor: "var(--err, #ef4444)",
                }}
                disabled={modsBusy}
                onClick={async () => {
                  const target = pendingRemove;
                  setPendingRemove(null);
                  await onRemoveMod(target.path);
                }}
              >
                Remove File
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
