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
  { key: "move_up", label: "前进 / 油门", hint: "左摇杆向上" },
  { key: "move_down", label: "后退 / 刹车", hint: "左摇杆向下" },
  { key: "move_left", label: "左移 / 左转", hint: "左摇杆向左" },
  { key: "move_right", label: "右移 / 右转", hint: "左摇杆向右" },
  { key: "walk", label: "步行（按住）", hint: "慢速移动" },
];

const ACTION_ROWS: ControlRowDef[] = [
  { key: "sprint", label: "冲刺 / A", hint: "Xbox A" },
  { key: "jump", label: "跳跃 / 近战 / X", hint: "Xbox X" },
  { key: "crouch", label: "蹲下 / 潜行 / L3", hint: "按下左摇杆" },
  { key: "reload", label: "装弹 / B", hint: "Xbox B" },
  { key: "enter_vehicle", label: "进入 / 离开载具", hint: "Xbox Y" },
  { key: "interact", label: "互动 / 情境操作", hint: "方向键右" },
  { key: "weapon_wheel", label: "武器轮盘 / 装备", hint: "Xbox LB" },
  { key: "cover", label: "进入掩体", hint: "Xbox RB" },
  { key: "look_behind", label: "向后观察", hint: "按下右摇杆" },
  { key: "focus", label: "专注 / 特殊能力", hint: "L3 + R3" },
  { key: "handbrake", label: "手刹", hint: "载具 RB / A" },
  { key: "aim_key", label: "瞄准 / 刹车（键盘）", hint: "Xbox LT（默认鼠标右键）" },
  { key: "shoot_key", label: "射击 / 油门（键盘）", hint: "Xbox RT（默认鼠标左键）" },
  { key: "right_stick_mouse", label: "右摇杆鼠标模组", hint: "按住并拖动鼠标" },
];

const NAV_ROWS: ControlRowDef[] = [
  { key: "confirm", label: "确认 / 接受", hint: "菜单 A" },
  { key: "cancel", label: "取消 / 返回", hint: "菜单 B" },
  { key: "view", label: "镜头模式 / 视角", hint: "Xbox View" },
  { key: "menu", label: "暂停菜单", hint: "Xbox Menu" },
  { key: "pause", label: "暂停（备用）", hint: "Xbox Menu" },
  { key: "map", label: "地图快捷键", hint: "快速地图" },
  { key: "dpad_up", label: "方向键上 / 手机", hint: "方向键上" },
  { key: "dpad_down", label: "方向键下", hint: "方向键下" },
  { key: "dpad_left", label: "方向键左", hint: "方向键左" },
  { key: "dpad_right", label: "方向键右", hint: "方向键右" },
];

const VEHICLE_FLIGHT_ROWS: ControlRowDef[] = [
  { key: "horn", label: "车辆喇叭", hint: "驾驶位 L3" },
  { key: "radio_wheel", label: "电台 / 载具菜单", hint: "驾驶位方向键左" },
  { key: "headlights", label: "车灯", hint: "驾驶位 B" },
  { key: "left_stick_drag", label: "谜题拖动：左摇杆", hint: "按住并移动鼠标" },
  { key: "right_stick_drag", label: "谜题拖动：右摇杆", hint: "按住并移动鼠标" },
  { key: "flight_throttle_up", label: "飞机：增加油门", hint: "飞行员 RT" },
  { key: "flight_throttle_down", label: "飞机：减小油门", hint: "飞行员 LT" },
  { key: "flight_pitch_down", label: "飞机：俯冲", hint: "机头向下" },
  { key: "flight_pitch_up", label: "飞机：拉升", hint: "机头向上" },
  { key: "flight_roll_left", label: "飞机：左滚转", hint: "向左倾斜" },
  { key: "flight_roll_right", label: "飞机：右滚转", hint: "向右倾斜" },
  { key: "flight_yaw_left", label: "飞机：左偏航", hint: "左方向舵（X）" },
  { key: "flight_yaw_right", label: "飞机：右偏航", hint: "右方向舵（B）" },
  { key: "flight_fire", label: "飞机：发射武器", hint: "飞行员 RB" },
  { key: "flight_gear", label: "飞机：起落架", hint: "飞行员 L3" },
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
            token === "none" ? `已清除 ${targetKey}。` : `已将 ${targetKey} 绑定到 ${token}。`
          );
        })
        .catch((err) => {
          setStatusNote(`无法保存 controls.ini：${err}`);
        })
        .finally(() => setBusy(false));
    };

    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape") {
        setListeningKey(null);
        setStatusNote("已取消重新绑定。");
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
          ? "已将键盘布局切换为自动（物理扫描码，原生兼容 QWERTY/AZERTY/QWERTZ）。"
          : `已将 ${layout.toUpperCase()} 布局应用到 controls.ini。`
      );
    } catch (err) {
      setStatusNote(`无法应用布局：${err}`);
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
          ? "已在 controls.ini 中启用狙击枪/精确步枪滚轮缩放。"
          : "已在 controls.ini 中禁用狙击枪/精确步枪滚轮缩放。"
      );
    } catch (err) {
      setStatusNote(`无法保存 scroll_scope_zoom：${err}`);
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
          ? `已将 controls.ini 重置为标准 FPS 方案（${activeLayout.toUpperCase()}）。`
          : `已将 controls.ini 重置为标准方案（${activeLayout.toUpperCase()}）。`
      );
    } catch (err) {
      setStatusNote(`无法重置预设：${err}`);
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
                title="点击重新绑定（按任意键或鼠标按键；Esc 取消，Del 清除）"
              >
                {isListening ? "请按键 / 点击鼠标..." : isUnbound ? "未绑定" : val}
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
      ? "标准 FPS"
      : controlsState?.profile === "custom"
      ? "自定义"
      : "标准";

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
          <span>控制与按键绑定（controls.ini）</span>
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
                键盘布局：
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
                    {lay === "auto" ? "自动" : lay.toUpperCase()}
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
                title="重置为 MiniXS 标准（现代 PC）按键绑定"
              >
                <RotateCcw size={12} />
                <span>重置为标准方案</span>
              </button>
              <button
                type="button"
                className="btn"
                disabled={busy}
                style={{ height: 28, padding: "0 10px", fontSize: 11.5 }}
                onClick={() => handleResetPreset("standard_fps")}
                title="重置为标准 FPS 方案（经典 PC：Shift 冲刺、空格跳跃、Ctrl 蹲下）"
              >
                <RotateCcw size={12} />
                <span>重置为标准 FPS 方案</span>
              </button>
              <button
                type="button"
                className="btn"
                style={{ height: 28, padding: "0 9px", fontSize: 11.5 }}
                onClick={() => api.openControlsIniFolder().catch(() => {})}
                title={controlsState?.path ?? "打开 controls.ini 文件夹"}
              >
                <FolderOpen size={12} />
                <span>打开文件</span>
              </button>
            </div>
          </div>

          <div
            className="notice-strip"
            style={{ fontSize: 11.5, color: "var(--text-secondary)", lineHeight: 1.45, padding: "7px 10px" }}
          >
            <span>
              <strong style={{ color: "var(--text-primary)" }}>AZERTY / QWERTZ 用户：</strong>{" "}
              MiniXS <span className="mono">v2.1.2-rc.7+</span> 的 <strong>自动</strong>
              模式使用物理按键位置（扫描码），因此 ZQSD 无需重新映射即可使用；也可以在上方选择{" "}
              <strong>AZERTY</strong> / <strong>QWERTZ</strong> 写入明确绑定。
            </span>
          </div>

          <div className="flat-list">
            <div className="flat-row" style={{ padding: "7px 2px" }}>
              <div className="flat-row-main">
                <span className="flat-row-title" style={{ fontSize: 12.5 }}>
                  滚轮瞄准镜缩放
                </span>
                <span className="flat-row-sub" style={{ fontSize: 11.5 }}>
                  使用鼠标滚轮缩放狙击枪/精确步枪瞄准镜（
                  <span className="mono">scroll_scope_zoom</span> 位于{" "}
                  <span className="mono">controls.ini</span>）。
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
              点击任意按键按钮即可重新绑定（按任意键或鼠标按键；{" "}
              <span className="mono">Esc</span> 取消，<span className="mono">Del</span> 清除）。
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

          {renderGroup("移动", MOVEMENT_ROWS)}
          {renderGroup("动作与战斗", ACTION_ROWS)}
          {renderGroup("导航与菜单", NAV_ROWS)}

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
              <span>载具、谜题拖动与飞机飞行按键</span>
            </button>
            {vehicleFlightOpen && renderGroup("载具与飞行", VEHICLE_FLIGHT_ROWS)}
          </div>
        </div>
      )}
    </div>
  );
}
