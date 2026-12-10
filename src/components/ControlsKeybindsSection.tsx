import { useEffect, useState } from "react";
import { ChevronDown, ChevronRight, FolderOpen, Keyboard, RotateCcw } from "lucide-react";

import { api } from "../api/tauri";
import type { ControlsIniState } from "../types/launcher";

interface ControlRowDef {
  key: string;
  label: string;
  hint: string;
}

const MOVEMENT_ROWS: ControlRowDef[] = [
  { key: "move_up", label: "Move Forward / Gas", hint: "Left Stick Up" },
  { key: "move_down", label: "Move Backward / Brake", hint: "Left Stick Down" },
  { key: "move_left", label: "Move Left / Steer Left", hint: "Left Stick Left" },
  { key: "move_right", label: "Move Right / Steer Right", hint: "Left Stick Right" },
  { key: "walk", label: "Walk (Hold)", hint: "Slow movement" },
];

const ACTION_ROWS: ControlRowDef[] = [
  { key: "sprint", label: "Sprint / A", hint: "Xbox A" },
  { key: "jump", label: "Jump / Melee / X", hint: "Xbox X" },
  { key: "crouch", label: "Crouch / Stealth / L3", hint: "Left Stick Click" },
  { key: "reload", label: "Reload / B", hint: "Xbox B" },
  { key: "enter_vehicle", label: "Enter / Exit Vehicle", hint: "Xbox Y" },
  { key: "interact", label: "Interact / Context", hint: "D-Pad Right" },
  { key: "weapon_wheel", label: "Weapon Wheel / Loadout", hint: "Xbox LB" },
  { key: "cover", label: "Take Cover", hint: "Xbox RB" },
  { key: "look_behind", label: "Look Behind", hint: "Right Stick Click" },
  { key: "focus", label: "Focus / Special", hint: "L3 + R3" },
  { key: "handbrake", label: "Handbrake", hint: "Vehicle RB / A" },
  { key: "aim_key", label: "Aim / Brake (Keyboard)", hint: "Xbox LT (RMB default)" },
  { key: "shoot_key", label: "Shoot / Gas (Keyboard)", hint: "Xbox RT (LMB default)" },
  { key: "right_stick_mouse", label: "Right Stick Mouse Mod", hint: "Hold for stick drag" },
];

const NAV_ROWS: ControlRowDef[] = [
  { key: "confirm", label: "Confirm / Accept", hint: "Menu A" },
  { key: "cancel", label: "Cancel / Back", hint: "Menu B" },
  { key: "view", label: "Camera Mode / View", hint: "Xbox View" },
  { key: "menu", label: "Pause Menu", hint: "Xbox Menu" },
  { key: "pause", label: "Pause (Alt)", hint: "Xbox Menu" },
  { key: "map", label: "Map Shortcut", hint: "Quick Map" },
  { key: "dpad_up", label: "D-Pad Up / Phone", hint: "D-Pad Up" },
  { key: "dpad_down", label: "D-Pad Down", hint: "D-Pad Down" },
  { key: "dpad_left", label: "D-Pad Left", hint: "D-Pad Left" },
  { key: "dpad_right", label: "D-Pad Right", hint: "D-Pad Right" },
];

const VEHICLE_FLIGHT_ROWS: ControlRowDef[] = [
  { key: "horn", label: "Vehicle Horn", hint: "Driver seat L3" },
  { key: "radio_wheel", label: "Radio / Vehicle Menu", hint: "Driver seat D-Pad Left" },
  { key: "headlights", label: "Headlights", hint: "Driver seat B" },
  { key: "left_stick_drag", label: "Puzzle Drag: Left Stick", hint: "Hold + move mouse" },
  { key: "right_stick_drag", label: "Puzzle Drag: Right Stick", hint: "Hold + move mouse" },
  { key: "flight_throttle_up", label: "Aircraft: Throttle Up", hint: "Pilot RT" },
  { key: "flight_throttle_down", label: "Aircraft: Throttle Down", hint: "Pilot LT" },
  { key: "flight_pitch_down", label: "Aircraft: Pitch Down", hint: "Nose down" },
  { key: "flight_pitch_up", label: "Aircraft: Pitch Up", hint: "Nose up" },
  { key: "flight_roll_left", label: "Aircraft: Roll Left", hint: "Bank left" },
  { key: "flight_roll_right", label: "Aircraft: Roll Right", hint: "Bank right" },
  { key: "flight_yaw_left", label: "Aircraft: Yaw Left", hint: "Rudder left (X)" },
  { key: "flight_yaw_right", label: "Aircraft: Yaw Right", hint: "Rudder right (B)" },
  { key: "flight_fire", label: "Aircraft: Fire Weapons", hint: "Pilot RB" },
  { key: "flight_gear", label: "Aircraft: Landing Gear", hint: "Pilot L3" },
];

function keyboardEventToMiniXsToken(e: KeyboardEvent): string | null {
  // Single ASCII letters: prefer `e.key` so AZERTY/QWERTZ physical keys bind the printed letter.
  if (e.key.length === 1 && /^[a-zA-Z]$/.test(e.key)) {
    return e.key.toUpperCase();
  }
  if (e.code.startsWith("Digit") && e.code.length === 6) {
    return e.code.slice(5);
  }
  if (e.code.startsWith("Numpad") && e.code.length === 7 && /[0-9]/.test(e.code[6])) {
    return `NUM${e.code[6]}`;
  }
  switch (e.code) {
    case "Space":
      return "SPACE";
    case "Enter":
    case "NumpadEnter":
      return "ENTER";
    case "Backspace":
      return "BACKSPACE";
    case "Tab":
      return "TAB";
    case "ShiftLeft":
    case "ShiftRight":
      return "SHIFT";
    case "ControlLeft":
    case "ControlRight":
      return "CTRL";
    case "AltLeft":
    case "AltRight":
      return "ALT";
    case "CapsLock":
      return "CAPSLOCK";
    case "ArrowUp":
      return "UP";
    case "ArrowDown":
      return "DOWN";
    case "ArrowLeft":
      return "LEFT";
    case "ArrowRight":
      return "RIGHT";
    case "Insert":
      return "INSERT";
    case "Home":
      return "HOME";
    case "End":
      return "END";
    case "PageUp":
      return "PAGEUP";
    case "PageDown":
      return "PAGEDOWN";
    case "NumpadAdd":
      return "NUMADD";
    case "NumpadSubtract":
      return "NUMSUBTRACT";
    case "NumpadMultiply":
      return "NUMMULTIPLY";
    case "NumpadDivide":
      return "NUMDIVIDE";
    default:
      if (/^F([1-9]|1[0-2])$/.test(e.code)) {
        return e.code;
      }
      return null;
  }
}

function mouseButtonToMiniXsToken(button: number): string | null {
  switch (button) {
    case 0:
      return "MOUSE1";
    case 2:
      return "MOUSE2";
    case 1:
      return "MOUSE3";
    case 3:
      return "MOUSE4";
    case 4:
      return "MOUSE5";
    default:
      return null;
  }
}

interface ControlsKeybindsSectionProps {
  dataDirKey: string;
  onLayoutSynced?: (layout: "auto" | "qwerty" | "azerty" | "qwertz") => void;
  onScrollZoomSynced?: (enabled: boolean) => void;
}

export function ControlsKeybindsSection({
  dataDirKey,
  onLayoutSynced,
  onScrollZoomSynced,
}: ControlsKeybindsSectionProps) {
  const [expanded, setExpanded] = useState(false);
  const [vehicleFlightOpen, setVehicleFlightOpen] = useState(false);
  const [controlsState, setControlsState] = useState<ControlsIniState | null>(null);
  const [listeningKey, setListeningKey] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [statusNote, setStatusNote] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    api
      .getControlsIni()
      .then((res) => {
        if (active) setControlsState(res);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [dataDirKey]);

  // Global key/mouse capture while actively rebinding a row
  useEffect(() => {
    if (!listeningKey) return;
    const targetKey = listeningKey;

    const commitBind = (token: string) => {
      setListeningKey(null);
      setBusy(true);
      api
        .setControlBinding(targetKey, token)
        .then((updated) => {
          setControlsState(updated);
          setStatusNote(
            token === "none" ? `Cleared ${targetKey}.` : `Bound ${targetKey} to ${token}.`
          );
        })
        .catch((err) => {
          setStatusNote(`Could not save controls.ini: ${err}`);
        })
        .finally(() => setBusy(false));
    };

    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape") {
        setListeningKey(null);
        setStatusNote("Rebind cancelled.");
        return;
      }
      if (e.code === "Delete") {
        commitBind("none");
        return;
      }
      const token = keyboardEventToMiniXsToken(e);
      if (token) {
        commitBind(token);
      }
    };

    const onMouseDown = (e: MouseEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const token = mouseButtonToMiniXsToken(e.button);
      if (token) {
        commitBind(token);
      }
    };

    const onContextMenu = (e: MouseEvent) => {
      e.preventDefault();
      e.stopPropagation();
    };

    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("mousedown", onMouseDown, true);
    window.addEventListener("contextmenu", onContextMenu, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("mousedown", onMouseDown, true);
      window.removeEventListener("contextmenu", onContextMenu, true);
    };
  }, [listeningKey]);

  const handleLayoutChange = async (layout: "auto" | "qwerty" | "azerty" | "qwertz") => {
    setListeningKey(null);
    setBusy(true);
    try {
      const updated = await api.applyControlsLayout(layout);
      setControlsState(updated);
      onLayoutSynced?.(layout);
      setStatusNote(
        layout === "auto"
          ? "Switched keyboard layout to Auto (physical scancodes — works natively on QWERTY/AZERTY/QWERTZ)."
          : `Applied ${layout.toUpperCase()} layout to controls.ini.`
      );
    } catch (err) {
      setStatusNote(`Could not apply layout: ${err}`);
    } finally {
      setBusy(false);
    }
  };

  const handleToggleScrollScopeZoom = async (enabled: boolean) => {
    setListeningKey(null);
    setBusy(true);
    try {
      const updated = await api.setControlsScrollScopeZoom(enabled);
      setControlsState(updated);
      onScrollZoomSynced?.(enabled);
      setStatusNote(
        enabled
          ? "Enabled sniper/marksman scroll-wheel zoom in controls.ini."
          : "Disabled sniper/marksman scroll-wheel zoom in controls.ini."
      );
    } catch (err) {
      setStatusNote(`Could not save scroll_scope_zoom: ${err}`);
    } finally {
      setBusy(false);
    }
  };

  const handleResetPreset = async (preset: "standard" | "standard_fps") => {
    setListeningKey(null);
    setBusy(true);
    const activeLayout = (controlsState?.layout ?? "auto") as "auto" | "qwerty" | "azerty" | "qwertz";
    try {
      const updated = await api.resetControlsPreset(preset, activeLayout);
      setControlsState(updated);
      setStatusNote(
        preset === "standard_fps"
          ? `Reset controls.ini to Standard FPS (${activeLayout.toUpperCase()}).`
          : `Reset controls.ini to Standard (${activeLayout.toUpperCase()}).`
      );
    } catch (err) {
      setStatusNote(`Could not reset preset: ${err}`);
    } finally {
      setBusy(false);
    }
  };

  const renderGroup = (title: string, rows: ControlRowDef[]) => (
    <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
      <div
        style={{
          fontSize: 11,
          fontWeight: 600,
          textTransform: "uppercase",
          letterSpacing: "0.05em",
          color: "var(--text-muted)",
          padding: "6px 2px 3px",
        }}
      >
        {title}
      </div>
      <div className="flat-list">
        {rows.map((row) => {
          const val = controlsState?.bindings[row.key] ?? "none";
          const isUnbound = !val || val.toLowerCase() === "none";
          const isListening = listeningKey === row.key;
          return (
            <div key={row.key} className="flat-row" style={{ padding: "7px 2px" }}>
              <div className="flat-row-main">
                <span className="flat-row-title" style={{ fontSize: 12.5 }}>
                  {row.label}
                </span>
                <span className="flat-row-sub" style={{ fontSize: 11.5 }}>
                  {row.hint} (<span className="mono">{row.key}</span>)
                </span>
              </div>
              <button
                type="button"
                className={isListening ? "btn btn-primary mono" : "btn mono"}
                disabled={busy}
                style={{
                  minWidth: isListening ? 190 : 108,
                  height: 28,
                  fontSize: 11.5,
                  justifyContent: "center",
                  opacity: isUnbound && !isListening ? 0.65 : 1,
                }}
                onClick={(e) => {
                  e.stopPropagation();
                  setStatusNote(null);
                  setListeningKey(isListening ? null : row.key);
                }}
                title="Click to rebind (press any key or mouse button; Esc cancels, Del clears)"
              >
                {isListening ? "Press key / mouse..." : isUnbound ? "Unbound" : val}
              </button>
            </div>
          );
        })}
      </div>
    </div>
  );

  const activeLayout = controlsState?.layout ?? "auto";
  const scrollScopeZoom = controlsState?.scroll_scope_zoom ?? true;
  const activeProfileLabel =
    controlsState?.profile === "classic"
      ? "Standard FPS"
      : controlsState?.profile === "custom"
      ? "Custom"
      : "Standard";

  return (
    <div
      style={{
        borderTop: "1px solid var(--border-subtle)",
        paddingTop: 8,
        marginTop: 4,
      }}
    >
      <button
        type="button"
        onClick={() => setExpanded((v) => !v)}
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          width: "100%",
          background: "transparent",
          border: "none",
          padding: "6px 2px",
          color: "var(--text-primary)",
          fontSize: 12.5,
          fontWeight: 600,
          cursor: "pointer",
        }}
      >
        <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
          {expanded ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
          <Keyboard size={14} strokeWidth={1.9} />
          <span>Controls &amp; Keybinds (controls.ini)</span>
        </span>
        <span
          className="mono"
          style={{ fontSize: 11.5, color: "var(--text-muted)", fontWeight: 400 }}
        >
          {activeProfileLabel} · {activeLayout.toUpperCase()}
        </span>
      </button>

      {expanded && (
        <div style={{ display: "flex", flexDirection: "column", gap: 10, padding: "8px 4px 4px" }}>
          {/* Layout preset + Reset bar */}
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 10,
              flexWrap: "wrap",
            }}
          >
            <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
              <span style={{ fontSize: 12, fontWeight: 600, color: "var(--text-secondary)" }}>
                Keyboard Layout:
              </span>
              <div className="seg">
                {(["auto", "qwerty", "azerty", "qwertz"] as const).map((lay) => (
                  <button
                    key={lay}
                    type="button"
                    disabled={busy}
                    className={activeLayout === lay ? "active" : ""}
                    onClick={() => handleLayoutChange(lay)}
                  >
                    {lay === "auto" ? "Auto" : lay.toUpperCase()}
                  </button>
                ))}
              </div>
            </div>

            <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
              <button
                type="button"
                className="btn"
                disabled={busy}
                style={{ height: 28, padding: "0 10px", fontSize: 11.5 }}
                onClick={() => handleResetPreset("standard")}
                title="Reset to MiniXS Standard (Modern PC) bindings"
              >
                <RotateCcw size={12} />
                <span>Reset to Standard</span>
              </button>
              <button
                type="button"
                className="btn"
                disabled={busy}
                style={{ height: 28, padding: "0 10px", fontSize: 11.5 }}
                onClick={() => handleResetPreset("standard_fps")}
                title="Reset to Standard FPS (Classic PC: Shift sprint, Space jump, Ctrl crouch)"
              >
                <RotateCcw size={12} />
                <span>Reset to Standard FPS</span>
              </button>
              <button
                type="button"
                className="btn"
                style={{ height: 28, padding: "0 9px", fontSize: 11.5 }}
                onClick={() => api.openControlsIniFolder().catch(() => {})}
                title={controlsState?.path ?? "Open controls.ini folder"}
              >
                <FolderOpen size={12} />
                <span>Open File</span>
              </button>
            </div>
          </div>

          <div
            className="notice-strip"
            style={{ fontSize: 11.5, color: "var(--text-secondary)", lineHeight: 1.45, padding: "7px 10px" }}
          >
            <span>
              <strong style={{ color: "var(--text-primary)" }}>AZERTY / QWERTZ users:</strong>{" "}
              <strong>Auto</strong> uses physical key positions (scancodes) on MiniXS{" "}
              <span className="mono">v2.1.2-rc.7+</span> so ZQSD works automatically without
              remapping — or select <strong>AZERTY</strong> / <strong>QWERTZ</strong> above to write
              explicit bindings.
            </span>
          </div>

          <div className="flat-list">
            <div className="flat-row" style={{ padding: "7px 2px" }}>
              <div className="flat-row-main">
                <span className="flat-row-title" style={{ fontSize: 12.5 }}>
                  Scroll-Wheel Scope Zoom
                </span>
                <span className="flat-row-sub" style={{ fontSize: 11.5 }}>
                  Zoom sniper/marksman scopes with the mouse scroll wheel (
                  <span className="mono">scroll_scope_zoom</span> in{" "}
                  <span className="mono">controls.ini</span>).
                </span>
              </div>
              <label className="switch">
                <input
                  type="checkbox"
                  disabled={busy}
                  checked={scrollScopeZoom}
                  onChange={(e) => void handleToggleScrollScopeZoom(e.target.checked)}
                />
                <span className="switch-track"><span className="switch-thumb" /></span>
              </label>
            </div>
          </div>

          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 8,
              flexWrap: "wrap",
              fontSize: 11.5,
              color: "var(--text-muted)",
            }}
          >
            <span>
              Click any key button to rebind (press any key or mouse button;{" "}
              <span className="mono">Esc</span> cancels, <span className="mono">Del</span> clears).
            </span>
            {controlsState?.path && (
              <span className="mono" style={{ fontSize: 11 }}>
                {controlsState.path}
              </span>
            )}
          </div>

          {statusNote && (
            <div
              className="mono"
              style={{
                fontSize: 11.5,
                color: "var(--accent)",
                padding: "4px 8px",
                borderRadius: 5,
                background: "rgba(59, 130, 246, 0.1)",
              }}
            >
              {statusNote}
            </div>
          )}

          {renderGroup("Movement", MOVEMENT_ROWS)}
          {renderGroup("Actions & Combat", ACTION_ROWS)}
          {renderGroup("Navigation & Menus", NAV_ROWS)}

          <div style={{ borderTop: "1px solid var(--border-subtle)", paddingTop: 6 }}>
            <button
              type="button"
              onClick={() => setVehicleFlightOpen((v) => !v)}
              style={{
                display: "flex",
                alignItems: "center",
                gap: 6,
                background: "transparent",
                border: "none",
                padding: "4px 2px",
                color: "var(--text-secondary)",
                fontSize: 12,
                fontWeight: 600,
                cursor: "pointer",
              }}
            >
              {vehicleFlightOpen ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
              <span>Vehicle, Puzzle Drag &amp; Aircraft Flight Keys</span>
            </button>
            {vehicleFlightOpen && renderGroup("Vehicle & Flight", VEHICLE_FLIGHT_ROWS)}
          </div>
        </div>
      )}
    </div>
  );
}
