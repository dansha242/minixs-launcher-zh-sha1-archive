import { useState } from "react";
import { ChevronDown, ChevronRight, FolderOpen, Info, RefreshCw, RotateCcw, Save, Trash2, Upload } from "lucide-react";

import type {
  LaunchSettings,
  SaveBackupInfo,
  SaveFolderInfo,
  SaveMigrationSource,
} from "../types/launcher";

interface SavesViewProps {
  settings: LaunchSettings;
  defaultDataDir: string;
  saveFolders: SaveFolderInfo[];
  migratableSaveSources?: SaveMigrationSource[];
  saveBackups: SaveBackupInfo[];
  saveBackupBusy: boolean;
  isBusyRunning: boolean;
  onSelectSaveDir: (dataDir: string | null) => void;
  onPickDataDir: () => void;
  onRefreshSaveFolders: () => void;
  onCreateSaveBackup: () => void;
  onRestoreSaveBackup: (backupId: string) => void;
  onImportSaveFolder: (explicitSourcePath?: string) => void;
  onDeleteSaveBackup: (backupId: string) => void;
  onOpenSavesFolder: () => void;
}

function formatSaveModified(folder: SaveFolderInfo): string {
  if (!folder.exists || folder.modified_epoch_secs === 0) {
    return "Not created yet";
  }
  const dateStr = new Date(folder.modified_epoch_secs * 1000).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
  return `Modified ${dateStr} · ${folder.file_count} file${folder.file_count === 1 ? "" : "s"}`;
}

export function SavesView({
  settings,
  defaultDataDir,
  saveFolders,
  migratableSaveSources = [],
  saveBackups,
  saveBackupBusy,
  isBusyRunning,
  onSelectSaveDir,
  onPickDataDir,
  onRefreshSaveFolders,
  onCreateSaveBackup,
  onRestoreSaveBackup,
  onImportSaveFolder,
  onDeleteSaveBackup,
  onOpenSavesFolder,
}: SavesViewProps) {
  const [comingFromPortOpen, setComingFromPortOpen] = useState(false);
  const activePath = settings.data_dir ?? defaultDataDir;
  const activeFolder = saveFolders.find(
    (f) => f.path.toLowerCase() === activePath.toLowerCase()
  );
  const isEmptyCustom =
    Boolean(settings.data_dir) &&
    (!activeFolder || !activeFolder.exists || activeFolder.file_count === 0);

  return (
    <div className="view-pad">
      {/* Header + Quick Actions Toolbar */}
      <div className="view-head" style={{ flexWrap: "wrap", gap: 12 }}>
        <div>
          <h1 className="view-title" style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
            <Save size={17} strokeWidth={1.9} />
            <span>Saves</span>
          </h1>
          <p className="view-sub">
            Open your active MiniXS v2.0/v2.1 save folder (<span className="mono">7952987A\saves</span>),
            switch local save profiles, migrate LarpCity / v1 saves, or take 1-click timestamped backups.
          </p>
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: 7, flexWrap: "wrap" }}>
          <button
            type="button"
            className="btn btn-primary"
            disabled={saveBackupBusy}
            onClick={onCreateSaveBackup}
            title="Copy your current local save files into a timestamped backup folder"
          >
            <Save size={14} />
            <span>{saveBackupBusy ? "Working..." : "Quick Backup"}</span>
          </button>
          <button
            type="button"
            className="btn"
            onClick={onOpenSavesFolder}
            title="Open active saves folder in Windows Explorer"
          >
            <FolderOpen size={14} />
            <span>Open Saves Folder</span>
          </button>
          <button
            type="button"
            className="btn"
            disabled={saveBackupBusy || isBusyRunning}
            onClick={() => onImportSaveFolder()}
            title="Import one of your own local save folders (data, 7952987A, 7952987A\saves, or XUID folder) into the active save directory (auto-backs up current saves first)"
          >
            <Upload size={14} />
            <span>Import Folder...</span>
          </button>
          <button
            type="button"
            className="btn"
            onClick={onRefreshSaveFolders}
            title="Rescan local save folders"
          >
            <RefreshCw size={14} />
            <span>Rescan</span>
          </button>
        </div>
      </div>

      {/* Coming from another build or port? (KittyCat Rev 2 §1.3 & §3) */}
      <div
        className="notice-strip"
        role="note"
        style={{
          flexDirection: "column",
          alignItems: "stretch",
          gap: 6,
          marginBottom: 14,
        }}
      >
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10, flexWrap: "wrap" }}>
          <div style={{ display: "flex", alignItems: "center", gap: 8, flex: 1, minWidth: 260 }}>
            <Info size={15} strokeWidth={1.9} style={{ color: "var(--accent)", flexShrink: 0 }} />
            <span style={{ fontSize: 12.5, color: "var(--text-primary)", lineHeight: 1.45 }}>
              <strong>Coming from another build or port?</strong> Use{" "}
              <strong>Import Folder</strong> to bring over saves &mdash; your current saves are
              backed up automatically.
            </span>
          </div>
          <button
            type="button"
            className="btn btn-ghost"
            style={{ height: 24, padding: "0 8px", fontSize: 11.5, flexShrink: 0 }}
            onClick={() => setComingFromPortOpen((v) => !v)}
          >
            {comingFromPortOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
            <span>{comingFromPortOpen ? "Hide steps" : "Import steps"}</span>
          </button>
        </div>
        {comingFromPortOpen && (
          <div style={{ paddingLeft: 23, fontSize: 12, color: "var(--text-secondary)", lineHeight: 1.5 }}>
            <div>
              1. Click <strong>Import Folder...</strong> above and select your existing{" "}
              <span className="mono">data</span>, <span className="mono">7952987A</span>,{" "}
              <span className="mono">7952987A\saves</span>, or legacy v1{" "}
              <span className="mono">00000000-...</span> folder.
            </div>
            <div>
              2. MiniXS Launcher automatically creates a safety backup of your current saves first
              and places the imported containers cleanly into{" "}
              <span className="mono">{activePath}\7952987A\saves</span>.
            </div>
          </div>
        )}
      </div>

      {/* Active Save Directory */}
      <section className="section-block">
        <h2 className="section-heading">Active Save Directory</h2>
        <div className="flat-list">
          <div className="flat-row" style={{ alignItems: "flex-start" }}>
            <div className="flat-row-main">
              <span className="flat-row-title">
                Save Profile Folder (<span className="mono">LARP_DATA_DIR</span>)
              </span>
              <span className="flat-row-sub">
                Defaults to <span className="mono">{defaultDataDir}</span> so saves carry over
                automatically across MiniXS updates.
              </span>
              <span className="flat-row-sub mono" style={{ marginTop: 3 }}>
                {activePath}
                {activeFolder ? ` · ${formatSaveModified(activeFolder)}` : ""}
              </span>
              {isEmptyCustom && (
                <span className="flat-row-sub" style={{ marginTop: 4, color: "var(--warn)" }}>
                  This custom save folder currently has no save files &mdash; click{" "}
                  <strong>Reset</strong> for default saves, or use{" "}
                  <strong>Import Folder...</strong> to copy your existing saves in.
                </span>
              )}
            </div>

            <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap", flexShrink: 0 }}>
              <select
                aria-label="Save Profile Folder"
                className="select"
                style={{ maxWidth: 260 }}
                value={settings.data_dir ?? ""}
                onChange={(e) => {
                  const val = e.target.value;
                  onSelectSaveDir(val === "" ? null : val);
                }}
              >
                {saveFolders.map((folder) => (
                  <option
                    key={folder.path}
                    value={folder.is_default ? "" : folder.path}
                  >
                    {folder.label} — {formatSaveModified(folder)}
                  </option>
                ))}
              </select>
              <button type="button" className="btn" onClick={onPickDataDir}>
                Browse...
              </button>
              {settings.data_dir && (
                <button
                  type="button"
                  className="btn"
                  onClick={() => onSelectSaveDir(null)}
                  title={`Reset to ${defaultDataDir}`}
                >
                  Reset
                </button>
              )}
            </div>
          </div>
        </div>
      </section>

      {/* Optional 1-Click Migration Banner (LarpCity or Legacy MiniVI v1 Saves) */}
      {migratableSaveSources.length > 0 && (
        <section className="section-block">
          <h2 className="section-heading">Migrate Existing Saves</h2>
          <div className="flat-list">
            {migratableSaveSources.map((src) => (
              <div key={src.path} className="flat-row" style={{ alignItems: "center" }}>
                <div className="flat-row-main">
                  <span className="flat-row-title">{src.label}</span>
                  <span className="flat-row-sub mono">
                    {src.path} · {src.file_count} file{src.file_count === 1 ? "" : "s"}
                  </span>
                </div>
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ flexShrink: 0 }}
                  disabled={saveBackupBusy || isBusyRunning}
                  onClick={() => onImportSaveFolder(src.path)}
                  title={`Import into ${activePath}\\7952987A\\saves (auto-backs up current saves first)`}
                >
                  <Upload size={13} />
                  <span>{src.kind === "larpcity" ? "Import LarpCity Saves" : "Migrate v1 Saves"}</span>
                </button>
              </div>
            ))}
          </div>
        </section>
      )}

      {/* Local Save Backups */}
      <section className="section-block">
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", marginBottom: 8 }}>
          <h2 className="section-heading" style={{ margin: 0 }}>
            Local Save Backups ({saveBackups.length})
          </h2>
          <span style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
            Restoring or importing automatically backs up your current saves first.
          </span>
        </div>

        <div className="flat-list">
          {saveBackups.length === 0 ? (
            <div className="flat-row" style={{ flexDirection: "column", alignItems: "flex-start", gap: 6, padding: "16px 14px" }}>
              <span className="flat-row-title">No local save backups yet</span>
              <span className="flat-row-sub">
                Click <strong>Quick Backup</strong> above before trying mods, switching builds, or
                testing new settings to snapshot your save files safely on disk.
              </span>
            </div>
          ) : (
            saveBackups.map((b) => {
              const dateLabel =
                b.created_epoch_secs > 0
                  ? new Date(b.created_epoch_secs * 1000).toLocaleString(undefined, {
                      month: "short",
                      day: "numeric",
                      year: "numeric",
                      hour: "2-digit",
                      minute: "2-digit",
                    })
                  : "";
              const kb = Math.max(1, Math.round(b.total_bytes / 1024));
              return (
                <div key={b.id} className="flat-row">
                  <div className="flat-row-main">
                    <span className="flat-row-title">{b.label}</span>
                    <span className="flat-row-sub mono">
                      {dateLabel ? `${dateLabel} · ` : ""}
                      {b.file_count} file{b.file_count === 1 ? "" : "s"} · {kb} KB
                    </span>
                  </div>
                  <div style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
                    <button
                      type="button"
                      className="btn"
                      style={{ height: 27, padding: "0 10px", fontSize: 11.5 }}
                      disabled={saveBackupBusy || isBusyRunning}
                      onClick={() => onRestoreSaveBackup(b.id)}
                      title="Restore this backup into your active save directory (creates a pre-restore safety backup first)"
                    >
                      <RotateCcw size={12} />
                      <span>Restore</span>
                    </button>
                    <button
                      type="button"
                      className="icon-btn"
                      disabled={saveBackupBusy}
                      onClick={() => onDeleteSaveBackup(b.id)}
                      title="Delete this local backup"
                      aria-label={`Delete save backup ${b.label}`}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
      </section>
    </div>
  );
}
