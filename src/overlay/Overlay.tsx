import { CSSProperties, Fragment, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Box, Divider, IconButton, Tooltip, Typography, useTheme } from "@mui/material";
import PushPinIcon from "@mui/icons-material/PushPin";
import PushPinOutlinedIcon from "@mui/icons-material/PushPinOutlined";
import LockIcon from "@mui/icons-material/Lock";
import LockOpenIcon from "@mui/icons-material/LockOpen";
import DoNotTouchIcon from "@mui/icons-material/DoNotTouch";
import PowerSettingsNewIcon from "@mui/icons-material/PowerSettingsNew";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, currentMonitor, PhysicalPosition } from "@tauri-apps/api/window";
import type { Metrics } from "../types";
import { Config, LEVEL_BLOCKS, MetricId } from "../config";
import { History, updateConfig, useConfig, useHistory, useMetrics } from "../store";
import { alpha } from "../theme";
import { fmt, gb } from "../format";
import { BLOCKS, BlockCtx, useTempColor } from "./blocks";
import { FrametimeGraph } from "../components/charts";
import { L } from "../i18n";

// ---------------------------------------------------------------- styling

export function useCardStyle(cfg: Config): CSSProperties {
  const t = useTheme();
  const th = cfg.theme;
  const s = th.textShadow;
  return {
    background: alpha(t.md.surfaceContainer, th.bgOpacity),
    backdropFilter: th.blur > 0 && th.bgOpacity > 0 ? `blur(${th.blur}px) saturate(1.2)` : undefined,
    border: th.bgOpacity > 0.02 ? `1px solid ${alpha(t.md.outlineVariant, Math.min(th.bgOpacity, 0.6))}` : "1px solid transparent",
    borderRadius: cfg.layout.radius,
    padding: cfg.layout.padding,
    color: t.md.onSurface,
    fontFamily: t.typography.fontFamily,
    fontSize: cfg.layout.fontSize,
    fontVariantNumeric: "tabular-nums",
    // Readability over games / wallpapers when the card is see-through.
    textShadow: s > 0 ? `0 0 ${1 + s * 5}px rgba(0,0,0,${0.35 + s * 0.6}), 0 1px 1px rgba(0,0,0,${s})` : undefined,
    filter: s > 0 && th.bgOpacity < 0.3 ? `drop-shadow(0 1px 2px rgba(0,0,0,${s * 0.8}))` : undefined,
    boxSizing: "border-box",
  };
}

// ---------------------------------------------------------------- levels

function Level1({ m, cfg }: { m: Metrics; cfg: Config }) {
  const t = useTheme();
  const tc = useTempColor(cfg);
  const pick = cfg.profile.level1Metric;
  const fps = m.fps.fps;
  let label = "FPS";
  let value = fmt(fps);
  let color: string = t.md.primary;
  if (pick !== "fps" || fps == null) {
    if (pick === "gpu" && m.gpu) {
      label = "GPU";
      value = `${m.gpu.usage.toFixed(0)}%`;
      color = tc(m.gpu.tempC);
    } else {
      label = "CPU";
      value = `${m.cpu.usage.toFixed(0)}%`;
      color = tc(m.cpu.tempC);
    }
  }
  return (
    <Box sx={{ display: "flex", alignItems: "baseline", gap: 0.75 }}>
      <Typography component="span" sx={{ fontSize: "0.75em", fontWeight: 700, color: t.md.primary, letterSpacing: 0.6 }}>
        {label}
      </Typography>
      <Typography component="span" sx={{ fontSize: "1.9em", fontWeight: 600, lineHeight: 1, color: label === "FPS" ? t.md.onSurface : color, fontVariantNumeric: "tabular-nums", minWidth: "3ch", textAlign: "right" }}>
        {value}
      </Typography>
    </Box>
  );
}

/** SteamOS performance-overlay top bar (level 2). */
function Level2({ m, h, v, cfg, onOpen }: { m: Metrics; h: History; v: number; cfg: Config; onOpen?: (by: "cpu" | "memory") => void }) {
  const t = useTheme();
  const tc = useTempColor(cfg);
  const visible = (id: MetricId) => !cfg.profile.custom || cfg.metrics.find((x) => x.id === id)?.visible;
  const Item = ({ k, children, onClick }: { k: string; children: React.ReactNode; onClick?: () => void }) => (
    <Box data-click={onClick ? "1" : undefined} onClick={onClick} sx={{ display: "flex", alignItems: "baseline", gap: 0.6, whiteSpace: "nowrap", cursor: onClick ? "pointer" : undefined }}>
      <Typography component="span" sx={{ fontSize: "0.78em", fontWeight: 700, color: t.md.primary, letterSpacing: 0.5 }}>
        {k}
      </Typography>
      {children}
    </Box>
  );
  const V = ({ children, c, w = 4 }: { children: React.ReactNode; c?: string; w?: number }) => (
    <Typography component="span" sx={{ fontSize: "1em", fontWeight: 500, color: c, fontVariantNumeric: "tabular-nums", minWidth: `${w}ch`, textAlign: "right", display: "inline-block" }}>
      {children}
    </Typography>
  );
  const items: React.ReactNode[] = [];
  const p = m.power;
  if (visible("power") && (p.hasBattery || p.systemW != null))
    items.push(
      <Item k={p.hasBattery ? "BAT" : "CPU+GPU"} key="pwr">
        {p.hasBattery && <V>{fmt(p.batteryPct)}%</V>}
        <V w={5}>{fmt(p.hasBattery ? p.batteryW : p.systemW, p.hasBattery ? 1 : 0)}W</V>
      </Item>,
    );
  if (m.gpu && visible("gpu"))
    items.push(
      <Item k="GPU" key="gpu">
        <V>{m.gpu.usage.toFixed(0)}%</V>
        <V w={5} c={tc(m.gpu.tempC)}>{fmt(m.gpu.tempC)}°C</V>
        <V w={5}>{fmt(m.gpu.powerW, 0)}W</V>
      </Item>,
    );
  if (m.gpu && visible("vram") && m.gpu.vramTotal)
    items.push(
      <Item k="VRAM" key="vram">
        <V w={6}>{gb(m.gpu.vramUsed)}{L("ГБ", "GB")}</V>
      </Item>,
    );
  if (visible("cpu"))
    items.push(
      <Item k="CPU" key="cpu" onClick={onOpen && (() => onOpen("cpu"))}>
        <V>{m.cpu.usage.toFixed(0)}%</V>
        <V w={5} c={tc(m.cpu.tempC)}>{fmt(m.cpu.tempC)}°C</V>
        <V w={5}>{fmt(m.cpu.powerW, 0)}W</V>
      </Item>,
    );
  if (visible("ram"))
    items.push(
      <Item k="RAM" key="ram" onClick={onOpen && (() => onOpen("memory"))}>
        <V w={6} c={m.memory.pressureLevel === "critical" ? t.md.bad : m.memory.pressureLevel === "warn" ? t.md.warn : undefined}>{gb(m.memory.inUse)}{L("ГБ", "GB")}</V>
      </Item>,
    );
  if (visible("fps"))
    items.push(
      <Item k="FPS" key="fps">
        <V w={3}>{fmt(m.fps.fps)}</V>
        {visible("frametime") && (
          <Box sx={{ width: 90, alignSelf: "center" }}>
            <FrametimeGraph frames={h.frametimes} version={v} height={18} stroke={1.2} stutterFactor={cfg.thresholds.stutterFactor} />
          </Box>
        )}
      </Item>,
    );
  return (
    <Box sx={{ display: "flex", alignItems: "center", justifyContent: "center", gap: 1.5 }}>
      {items.map((it, i) => (
        <Fragment key={i}>
          {i > 0 && <Divider orientation="vertical" flexItem sx={{ borderColor: alpha(t.md.outline, 0.5) }} />}
          {it}
        </Fragment>
      ))}
    </Box>
  );
}

function Blocks({ ctx, level }: { ctx: BlockCtx; level: 3 | 4 }) {
  const { cfg } = ctx;
  const allowed = new Set(LEVEL_BLOCKS[level]);
  const ids = cfg.metrics
    .filter((x) => (cfg.profile.custom ? x.visible : allowed.has(x.id)))
    .map((x) => x.id)
    .filter((id) => level === 4 || id !== "cores" || cfg.profile.custom);
  const nodes = ids.map((id) => ({ id, node: BLOCKS[id](ctx) })).filter((x) => x.node);
  if (level === 3)
    return (
      <Box sx={{ display: "flex", flexDirection: "column", gap: `${cfg.layout.gap}px`, width: 268 }}>
        {nodes.map((x) => (
          <Box key={x.id}>{x.node}</Box>
        ))}
      </Box>
    );
  // Level 4: two fixed columns (blocks never hop between them when heights
  // change) and the per-thread grid full-width at the bottom.
  const cores = nodes.find((x) => x.id === "cores");
  const rest = nodes.filter((x) => x.id !== "cores");
  const half = Math.ceil(rest.length / 2);
  const col = (list: typeof rest) => (
    <Box sx={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column", gap: `${cfg.layout.gap + 4}px` }}>
      {list.map((x) => (
        <Box key={x.id}>{x.node}</Box>
      ))}
    </Box>
  );
  return (
    <Box sx={{ width: 680, display: "flex", flexDirection: "column", gap: `${cfg.layout.gap + 4}px` }}>
      <Box sx={{ display: "flex", gap: `${cfg.layout.gap * 2}px`, alignItems: "flex-start" }}>
        {col(rest.slice(0, half))}
        {col(rest.slice(half))}
      </Box>
      {cores && <Box>{cores.node}</Box>}
    </Box>
  );
}

export function OverlayContent({ cfg, m, h, v, onOpen, levelOverride }: { cfg: Config; m: Metrics; h: History; v: number; onOpen?: (by: "cpu" | "memory") => void; levelOverride?: number }) {
  const level = levelOverride ?? cfg.profile.level;
  const ctx: BlockCtx = { m, h, v, cfg, dense: level === 3, onOpen };
  const style = useCardStyle(cfg);
  const fullBar = level === 2 && cfg.layout.barFullWidth;
  const pad = level <= 2 ? { paddingTop: cfg.layout.padding * 0.5, paddingBottom: cfg.layout.padding * 0.5 } : {};
  return (
    <div style={{ ...style, ...pad, opacity: 1, width: fullBar ? "100%" : undefined, borderRadius: fullBar ? 0 : style.borderRadius, display: fullBar ? "block" : "inline-block" }}>
      <div style={{ opacity: cfg.theme.contentOpacity }}>
        {level === 1 && <Level1 m={m} cfg={cfg} />}
        {level === 2 && <Level2 m={m} h={h} v={v} cfg={cfg} onOpen={onOpen} />}
        {(level === 3 || level === 4) && <Blocks ctx={ctx} level={level} />}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------- toolbar

/**
 * Quick toggles shown on hover. Floats over the card's corner, so it never
 * changes the window size. Click-through can't be undone here (the overlay no
 * longer gets the mouse): use the hotkey or the tray.
 */
function OverlayToolbar({ cfg }: { cfg: Config }) {
  const t = useTheme();
  const w = cfg.window;
  const top = w.layer === "top";
  const btn = (title: string, active: boolean, icon: React.ReactNode, onClick: () => void) => (
    <Tooltip title={title} placement="bottom" disableInteractive>
      <IconButton
        size="small"
        onClick={onClick}
        sx={{
          width: 24,
          height: 24,
          color: active ? t.md.onPrimary : t.md.onSurfaceVariant,
          bgcolor: active ? t.md.primary : "transparent",
          "&:hover": { bgcolor: active ? t.md.primary : alpha(t.md.onSurface, 0.12) },
          "& svg": { fontSize: 15 },
        }}
      >
        {icon}
      </IconButton>
    </Tooltip>
  );
  return (
    <Box
      onMouseDown={(e) => e.stopPropagation()}
      sx={{
        position: "absolute",
        top: 4,
        right: 4,
        zIndex: 10,
        display: "flex",
        gap: 0.25,
        p: 0.25,
        borderRadius: 99,
        bgcolor: alpha(t.md.surfaceContainerHighest, 0.95),
        border: `1px solid ${t.md.outlineVariant}`,
        boxShadow: "0 2px 8px rgba(0,0,0,.35)",
        textShadow: "none",
      }}
    >
      {btn(top ? L("Поверх всех окон: вкл", "Always on top: on") : L("Поверх всех окон: выкл (на рабочем столе)", "Always on top: off (on the desktop)"), top, top ? <PushPinIcon /> : <PushPinOutlinedIcon />, () =>
        updateConfig((c) => {
          c.window.layer = top ? "desktop" : "top";
        }),
      )}
      {btn(w.locked ? L("Позиция закреплена", "Position locked") : L("Закрепить позицию", "Lock position"), w.locked, w.locked ? <LockIcon /> : <LockOpenIcon />, () =>
        updateConfig((c) => {
          c.window.locked = !c.window.locked;
        }),
      )}
      {btn(L(`Пропускать клики сквозь оверлей (выключить: ${cfg.system.hotkeys.toggleClickThrough} или трей)`, `Click-through (turn off: ${cfg.system.hotkeys.toggleClickThrough} or tray)`), false, <DoNotTouchIcon />, () =>
        updateConfig((c) => {
          c.window.clickThrough = true;
        }),
      )}
      {btn(L("Выключить оверлей (включить: трей или " + cfg.system.hotkeys.cycleLevel + ")", "Turn overlay off (turn on: tray or " + cfg.system.hotkeys.cycleLevel + ")"), false, <PowerSettingsNewIcon />, () =>
        updateConfig((c) => {
          c.profile.level = 0;
        }),
      )}
    </Box>
  );
}

// ---------------------------------------------------------------- window

/**
 * The overlay window: transparent + frameless (tauri.conf.json), auto-sized
 * to its content, snapped to a screen corner / top-center, draggable when
 * unlocked. Click-through is applied natively by the backend.
 */
export default function Overlay() {
  const [cfg, loaded] = useConfig();
  const m = useMetrics();
  const { h, version } = useHistory();
  const ref = useRef<HTMLDivElement>(null);
  const programmaticMove = useRef(0);
  const win = getCurrentWindow();

  // Fit window to content and place it at the configured anchor.
  // - grows immediately, shrinks only after the content stayed smaller for a
  //   while (numbers changing width never make the window twitch);
  // - size + position go out in one native SetWindowPos (no two-step jump);
  // - the content is pinned to the anchor side inside the window.
  const bounds = useRef<{ x: number; y: number; w: number; h: number } | null>(null);
  const shrinkTimer = useRef<number | undefined>(undefined);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || !loaded) return;
    bounds.current = null;
    let raf = 0;
    const place = async (allowShrink = false) => {
      const mon = await currentMonitor();
      if (!mon) return;
      const sf = mon.scaleFactor;
      const L = cfg.layout;
      const full = cfg.profile.level === 2 && L.barFullWidth;
      const rect = el.getBoundingClientRect();
      if (!rect.width || !rect.height) return;
      let pw = full ? mon.size.width : Math.ceil((rect.width + 2) * sf);
      let ph = Math.ceil((rect.height + 2) * sf);
      const prev = bounds.current;
      if (prev && !allowShrink) {
        const smaller = pw < prev.w - 2 || ph < prev.h - 2;
        pw = Math.max(pw, prev.w);
        ph = Math.max(ph, prev.h);
        window.clearTimeout(shrinkTimer.current);
        if (smaller) shrinkTimer.current = window.setTimeout(() => void place(true), 2500);
      }
      const free = L.anchor === "free" && L.freeX != null && L.freeY != null;
      let x: number;
      let y: number;
      if (free) {
        const pos = prev ?? { x: L.freeX!, y: L.freeY! };
        x = pos.x;
        y = pos.y;
      } else {
        const mx = mon.position.x;
        const my = mon.position.y;
        const mw = mon.size.width;
        const mh = mon.size.height;
        const ox = full ? 0 : L.offsetX * sf;
        const oy = (cfg.profile.level === 2 ? Math.min(L.offsetY, 4) : L.offsetY) * sf;
        const anchor = cfg.profile.level === 2 ? "top-center" : L.anchor;
        x = mx + mw - pw - ox;
        y = my + oy;
        if (anchor === "top-left" || anchor === "bottom-left") x = mx + ox;
        if (anchor === "top-center") x = mx + (mw - pw) / 2;
        if (anchor.startsWith("bottom")) y = my + mh - ph - oy - 48 * sf; // keep above the taskbar
      }
      const next = { x: Math.round(x), y: Math.round(y), w: pw, h: ph };
      if (prev && prev.x === next.x && prev.y === next.y && prev.w === next.w && prev.h === next.h) return;
      bounds.current = next;
      programmaticMove.current = Date.now();
      await invoke("set_overlay_bounds", next);
    };
    const ro = new ResizeObserver(() => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => void place());
    });
    ro.observe(el);
    place(true);
    return () => {
      ro.disconnect();
      cancelAnimationFrame(raf);
      window.clearTimeout(shrinkTimer.current);
    };
  }, [cfg.layout, cfg.profile.level, loaded]); // eslint-disable-line react-hooks/exhaustive-deps

  // Keep a dragged window's position as the base for later resizes.
  useEffect(() => {
    const un = win.onMoved(({ payload }) => {
      if (bounds.current && Date.now() - programmaticMove.current >= 600) bounds.current = { ...bounds.current, x: payload.x, y: payload.y };
    });
    return () => {
      un.then((f) => f());
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // Restore a free position once.
  useEffect(() => {
    if (!loaded) return;
    const L = cfg.layout;
    if (L.anchor === "free" && L.freeX != null && L.freeY != null) {
      programmaticMove.current = Date.now();
      win.setPosition(new PhysicalPosition(L.freeX, L.freeY));
    }
  }, [loaded]); // eslint-disable-line react-hooks/exhaustive-deps

  // Persist position after a manual drag (switches anchor to "free").
  useEffect(() => {
    let timer: number | undefined;
    const un = win.onMoved(({ payload }) => {
      if (Date.now() - programmaticMove.current < 600) return;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        updateConfig((c) => {
          c.layout.anchor = "free";
          c.layout.freeX = payload.x;
          c.layout.freeY = payload.y;
        });
      }, 400);
    });
    return () => {
      un.then((f) => f());
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // Drag anywhere when unlocked; a click without movement opens the htop view.
  const down = useRef<{ x: number; y: number; target: EventTarget | null } | null>(null);
  const onMouseDown = (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    down.current = { x: e.screenX, y: e.screenY, target: e.target };
  };
  const onMouseMove = (e: React.MouseEvent) => {
    const d = down.current;
    if (!d || cfg.window.locked) return;
    if (Math.abs(e.screenX - d.x) + Math.abs(e.screenY - d.y) > 4) {
      down.current = null;
      win.startDragging();
    }
  };
  const onOpen = (by: "cpu" | "memory") => {
    if (cfg.window.clickAction === "htop") invoke("open_window", { name: "htop" });
    else invoke("open_window", { name: "processes", by });
  };

  const anchor = cfg.profile.level === 2 ? "top-center" : cfg.layout.anchor;
  const pinStyle: CSSProperties = {
    position: "fixed",
    ...(anchor.endsWith("right") ? { right: 1 } : anchor === "top-center" ? { left: "50%", transform: "translateX(-50%)" } : { left: 1 }),
    ...(anchor.startsWith("bottom") ? { bottom: 1 } : { top: 1 }),
  };

  const [hover, setHover] = useState(false);
  // Hover fade from the backend pointer thread (it sees the cursor even when clicks pass through).
  const [pointer, setPointer] = useState({ faded: false, interactive: false });
  useEffect(() => {
    const un = listen<{ faded: boolean; interactive: boolean }>("overlay-hover", (e) => setPointer(e.payload));
    return () => {
      un.then((f) => f());
    };
  }, []);
  const hoverFx = cfg.window.hoverMode !== "off";
  const faded = hoverFx && pointer.faded;
  // With hover fade the toolbar appears only while Ctrl is held over the overlay.
  const showToolbar = !cfg.window.clickThrough && !faded && (hoverFx ? pointer.interactive : hover);
  if (!m || !loaded || cfg.profile.level === 0) return <div ref={ref} />;
  return (
    <div
      ref={ref}
      onMouseDown={onMouseDown}
      onMouseMove={onMouseMove}
      onMouseUp={() => (down.current = null)}
      onMouseEnter={() => setHover(true)}
      onMouseLeave={() => setHover(false)}
      onContextMenu={(e) => {
        e.preventDefault();
        invoke("open_window", { name: "settings" });
      }}
      style={{
        ...pinStyle,
        minWidth: showToolbar && cfg.profile.level === 1 ? 118 : undefined,
        display: "inline-block",
        width: cfg.profile.level === 2 && cfg.layout.barFullWidth ? "100vw" : undefined,
        cursor: cfg.window.locked ? "default" : "grab",
        opacity: faded ? cfg.window.hoverOpacity / 100 : 1,
        transition: "opacity .2s ease",
      }}
    >
      <OverlayContent cfg={cfg} m={m} h={h} v={version} onOpen={onOpen} />
      {showToolbar && <OverlayToolbar cfg={cfg} />}
    </div>
  );
}
