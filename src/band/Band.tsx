// Capsule in the Windows taskbar: system monitor + time.
// The Rust `taskbar` thread places this window over the free part of the taskbar
// and tells us its thickness/theme (`taskbar-state`); we only report our content size.
//
// "Nothing jumps" rule (see CLAUDE.md): every number has a reserved width in `ch`,
// rows never wrap, cells are rendered even when the sensor has no data (dash).

import { Fragment, useEffect, useLayoutEffect, useRef, type ReactNode } from "react";
import type { Theme } from "@mui/material/styles";
import { Box, useTheme } from "@mui/material";
import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { updateConfig, useConfig, useHistory, useMetrics, useNow, useTaskbarState } from "../store";
import type { Config, SensorId } from "../config";
import type { Metrics } from "../types";
import { alpha } from "../theme";
import { gb } from "../format";
import { L, isEn } from "../i18n";
import { capsuleZones, dateText, nextZoneId, timeText, zoneCode, zoneName } from "./zones";
import { activeProfile, pomodoroCmd, usePomodoro } from "../planner/pomodoro";
import { displayMs, formatClock, isBreakPhase, progressOf } from "../wc/pomodoro";

export type PreviewKind = "time" | "monitor" | "pomodoro" | "cpu" | "gpu" | "ram" | "net" | "disk" | "power";

/**
 * Card for a zone of the capsule. Click mode (default): a click toggles the card; it hides when the
 * cursor leaves the zone and the card, or on a click elsewhere (Rust watchdog). Hover mode: shows after the delay.
 */
function useHoverZone(kind: PreviewKind, cfg: Config) {
  const timer = useRef<number>();
  const ref = useRef<HTMLDivElement>(null);
  const embedded = document.location.search.includes("view=settings");
  const sensorKey = kind as keyof Config["tooltip"]["sensors"];
  const has = cfg.tooltip.enabled && !embedded && (!(sensorKey in cfg.tooltip.sensors) || cfg.tooltip.sensors[sensorKey]);
  const click = cfg.tooltip.trigger === "click";
  /** Returns true when the click was used to toggle the card. */
  const toggle = () => {
    if (!has || !click) return false;
    const r = ref.current?.getBoundingClientRect();
    if (r) emit("preview-toggle", { kind, x: r.left, w: r.width });
    return true;
  };
  const enter = () => {
    if (!has || click) return;
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      const r = ref.current?.getBoundingClientRect();
      if (r) emit("preview-show", { kind, x: r.left, w: r.width });
    }, cfg.tooltip.delayMs);
  };
  const leave = () => {
    window.clearTimeout(timer.current);
    emit("preview-leave", kind);
  };
  return { ref, onMouseEnter: enter, onMouseLeave: leave, toggle };
}

function speed(bps: number): string {
  // Full units («25 КБ/с»): single letters («25К», «13Г») were unreadable.
  if (bps >= 1024 ** 2) return `${(bps / 1024 ** 2).toFixed(1)} ${L("МБ/с", "MB/s")}`;
  if (bps >= 1024) return `${Math.round(bps / 1024)} ${L("КБ/с", "KB/s")}`;
  return `${Math.round(bps)} ${L("Б/с", "B/s")}`;
}

/** Two-line (or one-line) cell; `w` reserves the width of the value lines in ch. */
/** `spread` — two columns: the first item of each line on the left, the last one pinned to the right edge. */
function Cell({ top, bottom, w, oneLine, spread = false }: { top: ReactNode; bottom?: ReactNode; w: number; oneLine: boolean; spread?: boolean }) {
  const cols = spread && !oneLine ? { "& > :last-child": { ml: "auto", textAlign: "right" } } : {};
  return (
    <Box sx={{ display: "flex", flexDirection: oneLine ? "row" : "column", justifyContent: "center", gap: oneLine ? 0.75 : 0, minWidth: `${w}ch`, lineHeight: 1.15, whiteSpace: "nowrap" }}>
      <Box sx={{ display: "flex", alignItems: "center", gap: 0.5, fontSize: "1.08em", fontWeight: 600, ...cols }}>{top}</Box>
      {bottom != null && <Box sx={{ display: "flex", alignItems: "center", gap: 0.5, fontSize: "0.9em", opacity: 0.8, ...cols }}>{bottom}</Box>}
    </Box>
  );
}

/**
 * Vertical taskbar (left / right, ~48–62 px wide): one centred column per sensor — label, value,
 * a short secondary value. No micro-graphs or `ch` reservations: the row layout overflowed the strip.
 */
function VCell({ label, value, sub, color, subColor }: { label: ReactNode; value: ReactNode; sub?: ReactNode; color?: string; subColor?: string }) {
  return (
    <Box sx={{ display: "flex", flexDirection: "column", alignItems: "center", lineHeight: 1.1, whiteSpace: "nowrap", width: "100%", overflow: "hidden" }}>
      <Box component="span" sx={{ fontSize: "0.66em", fontWeight: 700, opacity: 0.65, letterSpacing: 0.3 }}>{label}</Box>
      <Box component="span" sx={{ fontSize: "1em", fontWeight: 600, color }}>{value}</Box>
      {sub != null && <Box component="span" sx={{ fontSize: "0.8em", opacity: 0.8, color: subColor }}>{sub}</Box>}
    </Box>
  );
}

/** Speed in at most 4–5 characters for the vertical strip: «850K», «1.2M». */
function shortSpeed(bps: number): string {
  if (bps >= 1024 ** 3) return `${(bps / 1024 ** 3).toFixed(1)}G`;
  if (bps >= 1024 ** 2) return `${(bps / 1024 ** 2).toFixed(bps >= 10 * 1024 ** 2 ? 0 : 1)}M`;
  if (bps >= 1024) return `${Math.round(bps / 1024)}K`;
  return `${Math.round(bps)}`;
}

function Label({ children }: { children: ReactNode }) {
  return <Box component="span" sx={{ fontSize: "0.78em", fontWeight: 700, opacity: 0.7, letterSpacing: 0.2 }}>{children}</Box>;
}

/** CPU micro-bar: user / kernel / io / low (htop colours). */
function CpuBar({ m }: { m: Metrics | null }) {
  const t = useTheme();
  const b = m?.cpu.totalBreakdown;
  const seg = (v: number, c: string) => <Box sx={{ width: `${Math.min(100, Math.max(0, v))}%`, bgcolor: c }} />;
  return (
    <Box sx={{ width: 34, height: 5, borderRadius: 3, overflow: "hidden", display: "flex", bgcolor: alpha(t.md.onSurface, 0.15) }}>
      {b && (
        <>
          {seg(b.user, t.md.user)}
          {seg(b.kernel, t.md.kernel)}
          {seg(b.io, t.md.io)}
          {seg(b.low, t.md.low)}
        </>
      )}
    </Box>
  );
}

function Spark({ m }: { m: Metrics | null }) {
  const t = useTheme();
  const hist = useRef<number[]>([]);
  if (m && hist.current[hist.current.length - 1] !== m.ts) {
    hist.current.push(m.cpu.usage);
    if (hist.current.length > 24) hist.current.shift();
  }
  const pts = hist.current.map((v, i) => `${(i / 23) * 34},${10 - (v / 100) * 10}`).join(" ");
  return (
    <svg width={34} height={10} style={{ display: "block" }}>
      <polyline points={pts} fill="none" stroke={t.md.primary} strokeWidth={1.4} strokeLinejoin="round" />
    </svg>
  );
}

/** Power over the last minute as a tiny sparkline: shows the trend the single number can't. */
function PowerSpark() {
  const t = useTheme();
  const { h } = useHistory();
  const vals = h.power.slice(-60).map((v) => v ?? 0);
  const max = Math.max(1, ...vals) * 1.1;
  const W = 52;
  const H = 10;
  const pts = vals.map((v, i) => `${((i / Math.max(1, vals.length - 1)) * W).toFixed(1)},${(H - (v / max) * H).toFixed(1)}`).join(" ");
  return (
    <svg width={W} height={H} style={{ display: "block" }}>
      {vals.length > 1 && <polyline points={pts} fill="none" stroke={t.md.warn} strokeWidth={1.4} strokeLinejoin="round" />}
    </svg>
  );
}

function tempColor(cfg: Config, t: Theme, c: number | null | undefined) {
  if (c == null) return "inherit";
  return c >= cfg.thresholds.tempCrit ? t.md.bad : c >= cfg.thresholds.tempWarn ? t.md.warn : "inherit";
}

const temp = (c: number | null | undefined) => (c != null && c > 1 ? `${Math.round(c)}°` : "—°");

function Sensor({ id, m, cfg, oneLine, vertical = false }: { id: SensorId; m: Metrics | null; cfg: Config; oneLine: boolean; vertical?: boolean }) {
  const t = useTheme();
  const pomo = usePomodoro();
  const now = useNow();
  // CPU temperature / power come only from AIDA64 or LibreHardwareMonitor: without a source the
  // labels are hidden instead of showing dashes. (Before the first sample: assume present, no jump.)
  const cpuSensors = m ? m.sensors.lhm || m.cpu.tempC != null : true;
  if (vertical) {
    switch (id) {
      case "cpu":
        return <VCell label="CPU" value={m ? `${Math.round(m.cpu.usage)}%` : "—"} sub={cfg.taskbar.showTemps && cpuSensors ? temp(m?.cpu.tempC) : undefined} subColor={tempColor(cfg, t, m?.cpu.tempC)} />;
      case "gpu":
        if (m && !m.gpu) return null;
        return <VCell label="GPU" value={m?.gpu ? `${Math.round(m.gpu.usage)}%` : "—"} sub={cfg.taskbar.showTemps ? temp(m?.gpu?.tempC) : undefined} subColor={tempColor(cfg, t, m?.gpu?.tempC)} />;
      case "ram": {
        const lvl = m?.memory.pressureLevel ?? "normal";
        const pct = m ? (m.memory.inUse / Math.max(1, m.memory.total)) * 100 : 0;
        return <VCell label="RAM" value={m ? `${Math.round(pct)}%` : "—"} color={lvl === "critical" ? t.md.bad : lvl === "warn" ? t.md.warn : undefined} sub={m ? `${gb(m.memory.inUse)}${L("Г", "G")}` : undefined} />;
      }
      case "power": {
        const total = m?.power.systemW ?? m?.power.batteryW ?? null;
        return <VCell label="PWR" value={total != null ? `${Math.round(total)}` : "—"} sub={L("Вт", "W")} />;
      }
      case "net":
        return <VCell label={L("СЕТЬ", "NET")} value={`↓${m ? shortSpeed(m.net.rxBps) : "—"}`} sub={`↑${m ? shortSpeed(m.net.txBps) : "—"}`} />;
      case "disk":
        return <VCell label={L("ДИСК", "DISK")} value={`R ${m ? shortSpeed(m.disk.readBps) : "—"}`} sub={`W ${m ? shortSpeed(m.disk.writeBps) : "—"}`} />;
      case "pomodoro":
        if (!pomo || pomo.phase === "idle") return null;
        return <VCell label="POMO" value={formatClock(displayMs(pomo, now.getTime()))} color={isBreakPhase(pomo.phase) ? t.md.tertiary : t.md.primary} />;
    }
  }
  switch (id) {
    case "cpu":
      return (
        <Cell
          oneLine={oneLine}
          w={9}
          spread
          top={
            <>
              <Label>CPU</Label>
              <span style={{ minWidth: "4ch", textAlign: "right", display: "inline-block" }}>{m ? `${Math.round(m.cpu.usage)}%` : "—"}</span>
            </>
          }
          bottom={
            <>
              {cfg.taskbar.showTemps && cpuSensors && <span style={{ color: tempColor(cfg, t, m?.cpu.tempC), minWidth: "3.5ch", display: "inline-block" }}>{temp(m?.cpu.tempC)}</span>}
              {cfg.taskbar.cpuGraph === "breakdown" && <CpuBar m={m} />}
              {cfg.taskbar.cpuGraph === "spark" && <Spark m={m} />}
            </>
          }
        />
      );
    case "gpu":
      if (m && !m.gpu) return null;
      return (
        <Cell
          oneLine={oneLine}
          w={9}
          spread
          top={
            <>
              <Label>GPU</Label>
              <span style={{ minWidth: "4ch", textAlign: "right", display: "inline-block" }}>{m?.gpu ? `${Math.round(m.gpu.usage)}%` : "—"}</span>
            </>
          }
          bottom={
            <>
              {cfg.taskbar.showTemps && <span style={{ color: tempColor(cfg, t, m?.gpu?.tempC), minWidth: "3.5ch", display: "inline-block" }}>{temp(m?.gpu?.tempC)}</span>}
              <span style={{ minWidth: "6.5ch", textAlign: "right", display: "inline-block" }}>{m?.gpu && m.gpu.vramTotal > 0 ? `${gb(m.gpu.vramUsed)} ${L("ГБ", "GB")}` : ""}</span>
            </>
          }
        />
      );
    case "ram": {
      // Two balanced lines like CPU: «RAM … 41%» over «13.1/32 ГБ». Memory pressure colours the
      // percentage (green stays plain), so no separate dot or bar is needed.
      const lvl = m?.memory.pressureLevel ?? "normal";
      const pressure = lvl === "critical" ? t.md.bad : lvl === "warn" ? t.md.warn : "inherit";
      const pct = m ? (m.memory.inUse / Math.max(1, m.memory.total)) * 100 : 0;
      return (
        <Box title={L("Цвет процента — давление памяти: жёлтый — растёт, красный — не хватает", "The percentage colour is memory pressure: yellow — rising, red — short of memory")} sx={{ display: "contents" }}>
          <Cell
            oneLine={oneLine}
            w={10}
            spread
            top={
              <>
                <Label>RAM</Label>
                <span style={{ minWidth: "4ch", textAlign: "right", display: "inline-block", color: pressure }}>{m ? `${Math.round(pct)}%` : "—"}</span>
              </>
            }
            bottom={<span style={{ whiteSpace: "nowrap" }}>{m ? `${gb(m.memory.inUse)}/${gb(m.memory.total, 0)} ${L("ГБ", "GB")}` : "—"}</span>}
          />
        </Box>
      );
    }
    case "power": {
      // Total draw: CPU + GPU when both are known (a GPU-only number would mislead), battery W on laptops.
      const cpuW = m?.cpu.powerW ?? null;
      const gpuW = m?.gpu?.powerW ?? null;
      const total = m?.power.systemW ?? m?.power.batteryW ?? null;
      const hint =
        cpuW != null || gpuW != null
          ? L(`Потребление системы: CPU ${cpuW != null ? Math.round(cpuW) : "—"} Вт + GPU ${gpuW != null ? Math.round(gpuW) : "—"} Вт`, `System power: CPU ${cpuW != null ? Math.round(cpuW) : "—"} W + GPU ${gpuW != null ? Math.round(gpuW) : "—"} W`)
          : L("Потребление системы", "System power");
      return (
        <Box title={hint} sx={{ display: "contents" }}>
          <Cell
            oneLine={oneLine}
            w={6}
            top={
              <>
                <Label>PWR</Label>
                <span style={{ minWidth: "6ch", textAlign: "right", display: "inline-block" }}>{total != null ? `${Math.round(total)} ${L("Вт", "W")}` : `— ${L("Вт", "W")}`}</span>
              </>
            }
            spread
            bottom={<PowerSpark />}
          />
        </Box>
      );
    }
    case "net":
      return <Cell oneLine={oneLine} w={7} top={<><span style={{ opacity: 0.7 }}>↓</span><span style={{ minWidth: "9ch", display: "inline-block" }}>{m ? speed(m.net.rxBps) : "—"}</span></>} bottom={<><span style={{ opacity: 0.7 }}>↑</span><span style={{ minWidth: "9ch", display: "inline-block" }}>{m ? speed(m.net.txBps) : "—"}</span></>} />;
    case "disk":
      return <Cell oneLine={oneLine} w={7} top={<><Label>R</Label><span style={{ minWidth: "9ch", display: "inline-block" }}>{m ? speed(m.disk.readBps) : "—"}</span></>} bottom={<><Label>W</Label><span style={{ minWidth: "9ch", display: "inline-block" }}>{m ? speed(m.disk.writeBps) : "—"}</span></>} />;
    case "pomodoro": {
      if (!pomo || pomo.phase === "idle") return null;
      const p = progressOf(pomo, now.getTime());
      const c = isBreakPhase(pomo.phase) ? t.md.tertiary : t.md.primary;
      const r = 7;
      const len = 2 * Math.PI * r;
      return (
        <Box sx={{ display: "flex", alignItems: "center", gap: 0.5, opacity: pomo.running ? 1 : 0.6 }}>
          <svg width={18} height={18} viewBox="0 0 18 18">
            <circle cx={9} cy={9} r={r} fill="none" stroke={alpha(c, 0.25)} strokeWidth={2.5} />
            <circle cx={9} cy={9} r={r} fill="none" stroke={c} strokeWidth={2.5} strokeLinecap="round" strokeDasharray={`${len * p} ${len}`} transform="rotate(-90 9 9)" />
          </svg>
          <span style={{ minWidth: "5ch", display: "inline-block" }}>{formatClock(displayMs(pomo, now.getTime()))}</span>
        </Box>
      );
    }
  }
}

/** Each sensor is its own hover zone: its card shows details and the processes that load exactly this resource. */
function SensorZone({ id, cfg, zoneSx, children }: { id: SensorId; cfg: Config; zoneSx: object; children: ReactNode }) {
  const hz = useHoverZone(id as PreviewKind, cfg);
  return (
    <Box
      ref={hz.ref}
      onMouseEnter={hz.onMouseEnter}
      onMouseLeave={hz.onMouseLeave}
      onClick={() => {
        if (hz.toggle()) return;
        emit("preview-hide");
        invoke("open_window", { name: "htop", by: id });
      }}
      onDoubleClick={() => {
        // The matching section of the System monitor, not a generic process list.
        emit("preview-hide");
        invoke("open_window", { name: "htop", by: id });
      }}
      sx={{ ...zoneSx, px: 0.75 }}
    >
      {children}
    </Box>
  );
}

/**
 * Pomodoro right in the taskbar: click — start / pause, mouse wheel — ±5 min (±1 for short phases),
 * hover — a card with full controls and today's tasks. The ring shows the state at a glance:
 * idle — outline with ▶, focus — primary, break — tertiary, paused — dimmed with ‖.
 */
function PomoButton({ cfg, fg, hover, zoneSx }: { cfg: Config; fg: string; hover: ReturnType<typeof useHoverZone>; zoneSx: object }) {
  const t = useTheme();
  const pomo = usePomodoro();
  const now = useNow();
  const idle = !pomo || pomo.phase === "idle";
  const running = !!pomo?.running;
  const c = pomo && isBreakPhase(pomo.phase) ? t.md.tertiary : t.md.primary;
  const p = pomo && !idle ? progressOf(pomo, now.getTime()) : 0;
  const ms = pomo && !idle ? displayMs(pomo, now.getTime()) : activeProfile(cfg).work * 60_000;
  const R = 9;
  const len = 2 * Math.PI * R;
  const glyph = running ? (
    <g fill={fg}>
      <rect x={8.2} y={7.5} width={2} height={7} rx={0.6} />
      <rect x={11.8} y={7.5} width={2} height={7} rx={0.6} />
    </g>
  ) : (
    <path d="M9.2 7.3 L15 11 L9.2 14.7 Z" fill={idle ? fg : c} />
  );
  const label = idle
    ? L("Pomodoro: клик — начать фокус, колесо — длительность", "Pomodoro: click — start focus, wheel — duration")
    : running
      ? L("Клик — пауза, колесо — ±минуты", "Click — pause, wheel — ± minutes")
      : L("Клик — продолжить, колесо — ±минуты", "Click — resume, wheel — ± minutes");
  return (
    <Box
      ref={hover.ref}
      title={label}
      onMouseEnter={hover.onMouseEnter}
      onMouseLeave={hover.onMouseLeave}
      onClick={(e) => {
        e.stopPropagation();
        if (!hover.toggle()) pomodoroCmd("toggle");
      }}
      onWheel={(e) => {
        e.stopPropagation();
        pomodoroCmd(e.deltaY < 0 ? "plus" : "minus");
      }}
      sx={{ ...zoneSx, gap: 0.75, cursor: "pointer", "& .pomo-glyph": { opacity: running ? 0 : 1, transition: "opacity .15s" }, "&:hover .pomo-glyph": { opacity: 1 } }}
    >
      <svg
        width={22}
        height={22}
        viewBox="0 0 22 22"
        style={{ display: "block", flexShrink: 0 }}
        onClick={(e) => {
          // The ring itself is always start / pause, in both modes.
          e.stopPropagation();
          pomodoroCmd("toggle");
        }}
      >
        <circle cx={11} cy={11} r={R} fill="none" stroke={idle ? alpha(fg, 0.35) : alpha(c, 0.25)} strokeWidth={2.2} />
        {!idle && <circle cx={11} cy={11} r={R} fill="none" stroke={c} strokeWidth={2.2} strokeLinecap="round" strokeDasharray={`${len * p} ${len}`} transform="rotate(-90 11 11)" style={{ opacity: running ? 1 : 0.55 }} />}
        <g className="pomo-glyph">{glyph}</g>
      </svg>
      {/* No caption: the ring glyph (▶ / ‖) shows the state, the colour shows focus or break */}
      <Box component="span" sx={{ minWidth: "5ch", fontSize: "1.08em", fontWeight: 600, color: !idle && running ? c : "inherit", opacity: idle || !running ? 0.7 : 1 }}>
        {formatClock(ms)}
      </Box>
    </Box>
  );
}

/** `embedded` — preview inside Settings: no size reporting, no hover cards, fixed height. */
export default function Band({ embedded = false, height = 48 }: { embedded?: boolean; height?: number }) {
  const [cfg] = useConfig();
  const tb = useTaskbarState();
  const m = useMetrics();
  const now = useNow();
  const t = useTheme();
  const rootRef = useRef<HTMLDivElement>(null);
  const time = useHoverZone("time", cfg);
  const pomoHover = useHoverZone("pomodoro", cfg);

  const vertical = !embedded && (tb?.edge === "left" || tb?.edge === "right");
  const thickness = embedded ? height : tb?.thickness ?? 48;
  const oneLine = !vertical && thickness < 36;
  // Text follows the real taskbar (also in the Settings preview, which draws a taskbar-coloured strip).
  const fg = tb ? (tb.light ? "#1B1B1F" : "#F3F3F5") : t.md.onSurface;
  // Auto-hidden taskbar slid away while the cursor is on the band or its card: the band stays and
  // paints a taskbar-coloured backdrop over the whole window, otherwise it would float over the desktop.
  const held = !embedded && !!tb?.held;
  useLayoutEffect(() => {
    if (embedded) return;
    document.body.style.background = held ? tb?.accent ?? (tb?.light ? "#F3F3F3" : "#1C1C1E") : "";
  }, [embedded, held, tb?.accent, tb?.light]);

  // Report the content size; the Rust side sizes and places the window.
  useLayoutEffect(() => {
    const el = rootRef.current;
    if (!el || embedded) return;
    const send = () => {
      const r = el.getBoundingClientRect();
      invoke("set_band_size", { w: Math.ceil(r.width), h: Math.ceil(r.height) }).catch(() => {});
    };
    const ro = new ResizeObserver(send);
    ro.observe(el);
    send();
    return () => ro.disconnect();
  }, [vertical]);

  // Hide the card when the cursor leaves the whole window quickly.
  useEffect(() => {
    if (embedded) return;
    const out = () => emit("preview-leave", "any");
    document.addEventListener("mouseleave", out);
    return () => document.removeEventListener("mouseleave", out);
  }, []);

  // Right-click anywhere on the capsule: the tray menu (settings, levels, quit …) right here.
  useEffect(() => {
    if (embedded) return;
    const menu = (e: MouseEvent) => {
      e.preventDefault();
      emit("preview-hide");
      invoke("band_menu").catch(() => {});
    };
    document.addEventListener("contextmenu", menu);
    return () => document.removeEventListener("contextmenu", menu);
  }, []);

  const zones = capsuleZones(cfg);
  const locale = isEn() ? "en-US" : "ru-RU";
  // Only blocks that actually render (Pomodoro hides when disabled / in a vertical taskbar) — so dividers never double up.
  // The power block needs CPU power (AIDA64 / LibreHardwareMonitor) or a battery: without them it is hidden.
  const hasPower = !m || m.sensors.lhm || m.power.systemW != null || m.power.batteryW != null;
  const blocks = cfg.taskbar.sensors.filter((s) => s.visible && (s.id !== "pomodoro" || (cfg.pomodoro.enabled && !vertical)) && (s.id !== "power" || embedded || hasPower));
  const divLen = `${Math.min(100, Math.max(30, cfg.taskbar.dividerLength ?? 50))}%`;
  const divColor = alpha(fg, Math.min(60, Math.max(10, cfg.taskbar.dividerOpacity ?? 22)) / 100);
  const divider = (key: string) => (
    <Box
      key={key}
      aria-hidden
      sx={vertical ? { width: divLen, height: "1px", flexShrink: 0, bgcolor: divColor } : { width: "1px", height: divLen, flexShrink: 0, bgcolor: divColor }}
    />
  );
  const edges = cfg.taskbar.dividers && cfg.taskbar.edgeDividers && blocks.length > 0;
  const fs = cfg.taskbar.fontSize;
  const zoneStep = (dir: 1 | -1) => updateConfig((c) => (c.clocks.activeId = nextZoneId(c, dir)));

  const hoverBg = alpha(fg, 0.08);
  const zoneSx = {
    display: "flex",
    flexDirection: vertical ? ("column" as const) : ("row" as const),
    alignItems: "center",
    gap: `${cfg.taskbar.gap}px`,
    px: vertical ? 0.5 : 1,
    py: vertical ? 1 : 0,
    // Square hover, like the taskbar's own buttons area between dividers.
    borderRadius: 0,
    height: vertical ? "auto" : "100%",
    cursor: "default",
    transition: "background-color .15s",
    "&:hover": { bgcolor: hoverBg },
  };

  // Zone code as quiet text, not a badge: «09:43  МСК». Click — next zone (the wheel works too).
  const tagSx = {
    all: "unset" as const,
    cursor: "pointer",
    fontSize: "0.78em",
    fontWeight: 600,
    letterSpacing: 0.4,
    opacity: 0.6,
    transition: "opacity .15s",
    "&:hover": { opacity: 1, textDecoration: "underline", textUnderlineOffset: 3 },
  };
  // With seconds the time line is long: the code moves to the second line — still quiet text, not a
  // filled badge (it competed with the time itself). The width is reserved: codes differ in length.
  const badgeSx = { ...tagSx, fontSize: "0.74em", lineHeight: 1.35, minWidth: "5ch", textAlign: "left" as const };
  const badgeMode = cfg.taskbar.showSeconds && !oneLine && !vertical;
  const tag = (z: (typeof zones)[number], badge = false) => (
    <Box
      component="button"
      title={`${zoneName(z)} — ${L("колесо мыши или клик: следующий пояс", "mouse wheel or click: next time zone")}`}
      onClick={(e: React.MouseEvent) => {
        e.stopPropagation();
        zoneStep(1);
      }}
      sx={badge ? badgeSx : tagSx}
    >
      {zoneCode(z, isEn(), now)}
    </Box>
  );
  const timeW = cfg.taskbar.hour12 || cfg.taskbar.showSeconds ? "8ch" : "5ch";

  return (
    <Box
      ref={rootRef}
      sx={{
        display: "inline-flex",
        flexDirection: vertical ? "column" : "row",
        alignItems: "center",
        gap: 0.5,
        height: vertical ? "auto" : embedded ? height : "100vh",
        width: vertical ? "100vw" : "max-content",
        whiteSpace: "nowrap",
        px: vertical ? 0 : 0.5,
        color: fg,
        fontSize: fs,
        fontFamily: `"${cfg.layout.font}", "Segoe UI Variable", "Segoe UI", sans-serif`,
        fontVariantNumeric: "tabular-nums",
        userSelect: "none",
        ...(cfg.taskbar.background === "tonal" && { bgcolor: alpha(t.md.surfaceContainerHigh, 0.85), borderRadius: 2, my: "4px", height: vertical ? "auto" : embedded ? height - 8 : "calc(100vh - 8px)" }),
      }}
    >
      {edges && divider("div-start")}
      {/* Blocks in the order of Settings → Taskbar → Capsule ribbon */}
      {blocks.map((b, i) => [
        cfg.taskbar.dividers && i > 0 ? divider(`div-${b.id}`) : null,
        b.id === "time" ? (
          <Fragment key="time">
          <Box
            ref={time.ref}
            onMouseEnter={time.onMouseEnter}
            onMouseLeave={time.onMouseLeave}
            onWheel={(e) => zoneStep(e.deltaY > 0 ? 1 : -1)}
            onClick={() => {
              if (time.toggle()) return;
              emit("preview-hide");
              invoke("open_window", { name: "planner" });
            }}
            onDoubleClick={() => {
              emit("preview-hide");
              invoke("open_window", { name: "planner" });
            }}
            sx={{ ...zoneSx, gap: 1.25 }}
          >
            {cfg.taskbar.clockCount === 2 && zones.length > 1 && !oneLine && !vertical ? (
              <Box sx={{ display: "flex", flexDirection: "column", lineHeight: 1.2 }}>
                {zones.map((z, i) => (
                  <Box key={z.id} sx={{ display: "flex", gap: 0.75, alignItems: "center", fontWeight: i === 0 ? 600 : 400, opacity: i === 0 ? 1 : 0.8 }}>
                    <span style={{ minWidth: timeW, display: "inline-block" }}>{timeText(now, z, cfg.taskbar.hour12, cfg.taskbar.showSeconds)}</span>
                    {tag(z)}
                  </Box>
                ))}
              </Box>
            ) : (
              <Box sx={{ display: "flex", flexDirection: oneLine ? "row" : "column", alignItems: vertical ? "center" : "flex-start", gap: oneLine ? 1 : 0, lineHeight: 1.15 }}>
                <Box sx={{ display: "flex", alignItems: "center", gap: 0.75 }}>
                  <Box sx={{ fontSize: oneLine || vertical ? "1em" : "1.2em", fontWeight: 600, minWidth: vertical ? undefined : timeW }}>{timeText(now, zones[0], cfg.taskbar.hour12, cfg.taskbar.showSeconds && !vertical)}</Box>
                  {!vertical && !badgeMode && tag(zones[0])}
                </Box>
                {badgeMode ? (
                  <Box sx={{ display: "flex", alignItems: "center", gap: 0.75, whiteSpace: "nowrap", fontSize: "0.92em" }}>
                    {cfg.taskbar.showDate && <Box sx={{ opacity: 0.8 }}>{dateText(now, zones[0], locale, true)}</Box>}
                    {tag(zones[0], true)}
                  </Box>
                ) : (
                  cfg.taskbar.showDate && !vertical && <Box sx={{ opacity: 0.8, whiteSpace: "nowrap", fontSize: "0.92em" }}>{dateText(now, zones[0], locale)}</Box>
                )}
              </Box>
            )}
          </Box>
          </Fragment>
        ) : b.id === "pomodoro" ? (
          cfg.pomodoro.enabled && !vertical ? <PomoButton key="pomodoro" cfg={cfg} fg={fg} hover={pomoHover} zoneSx={zoneSx} /> : null
        ) : (
          <SensorZone key={b.id} id={b.id} cfg={cfg} zoneSx={zoneSx}>
            <Sensor id={b.id} m={m} cfg={cfg} oneLine={oneLine || vertical} vertical={vertical} />
          </SensorZone>
        ),
      ])}
      {edges && divider("div-end")}
    </Box>
  );
}
