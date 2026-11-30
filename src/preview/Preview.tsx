// Hover cards above the taskbar capsule ("mini mode").
// The band emits `preview-show {kind, x, w}` after the hover delay and `preview-leave`
// when the cursor leaves a zone. This window renders the card, measures it and asks Rust
// to place it next to the zone (`place_preview`). It hides ~250 ms after the cursor has
// left both the zone and the card, unless pinned.
//
// Look: a Windows 11 flyout in Material You colours — an opaque surface (8–12 px corners,
// thin outline, soft shadow), no all-caps section titles, one big number per card,
// secondary facts as quiet text instead of chips.

import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { Theme } from "@mui/material/styles";
import { Box, Button, IconButton, Tooltip, Typography, useTheme } from "@mui/material";
import PushPinRounded from "@mui/icons-material/PushPinRounded";
import PushPinOutlined from "@mui/icons-material/PushPinOutlined";
import OpenInNewRounded from "@mui/icons-material/OpenInNewRounded";
import ChevronLeftRounded from "@mui/icons-material/ChevronLeftRounded";
import ChevronRightRounded from "@mui/icons-material/ChevronRightRounded";
import AddRounded from "@mui/icons-material/AddRounded";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { showProcessInManager } from "../htop/handoff";
import { updateConfig, useConfig, useHistory, useInterval, useMetrics, useNow } from "../store";
import type { Config } from "../config";
import type { Metrics, ProcessInfo, ProcList } from "../types";
import { alpha } from "../theme";
import { bytes, fmt, gb, rate, fanText } from "../format";
import { L, isEn } from "../i18n";
import { AreaChart, LinesChart, PressureGraph, SegmentedBar } from "../components/charts";
import { activeZone, resolveZone, timeText, zoneDiff, zoneName } from "../band/zones";
import { usePomodoro } from "../planner/pomodoro";
import { useEvents, wcConfig } from "../planner/data";
import { dateKey, dayDots, isoWeek, itemsForDay, timeRange, type EventsSnapshot } from "../wc/events";
import { displayMs, formatClock, isBreakPhase, PHASE_LABELS } from "../wc/pomodoro";
import { tr } from "../wc/i18n";
import type { PreviewKind } from "../band/Band";
import { PomodoroCard } from "../planner/PlannerPomodoro";

const WIDTH: Record<PreviewKind, number> = { time: 320, monitor: 360, pomodoro: 340, cpu: 360, gpu: 340, ram: 340, net: 340, disk: 320, power: 320 };
const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
const loc = () => (isEn() ? "en-US" : "ru-RU");

/** Quiet section label (sentence case, no all-caps). */
export function Label({ children, action }: { children: ReactNode; action?: ReactNode }) {
  const t = useTheme();
  return (
    <Box sx={{ display: "flex", alignItems: "center", mt: 1.75, mb: 0.75 }}>
      <Typography sx={{ flex: 1, fontSize: 12, fontWeight: 600, color: t.md.onSurfaceVariant }}>{children}</Typography>
      {action}
    </Box>
  );
}

const iconBtn = (t: Theme) => ({ width: 28, height: 28, color: t.md.onSurfaceVariant, "&:hover": { bgcolor: alpha(t.md.onSurface, 0.08) } });

// ---------------------------------------------------------------- time card

/** Weekday + date of the zone, e.g. «Воскресенье, 29 ноября». */
function longDate(now: Date, tz: string): string {
  return cap(new Intl.DateTimeFormat(loc(), { timeZone: tz, weekday: "long", day: "numeric", month: "long" }).format(now));
}

function MiniMonth({ cfg, now, snap }: { cfg: Config; now: Date; snap: EventsSnapshot }) {
  const t = useTheme();
  const [off, setOff] = useState(0);
  const ws = cfg.calendar.weekStart;
  const base = new Date(now.getFullYear(), now.getMonth() + off, 1);
  const y = base.getFullYear();
  const mth = base.getMonth();
  const shift = (base.getDay() - ws + 7) % 7;
  const start = new Date(y, mth, 1 - shift);
  const weeks = Math.ceil((shift + new Date(y, mth + 1, 0).getDate()) / 7);
  const wc = wcConfig(cfg);
  // «Пн», «Вт» … — two letters read better than single ambiguous ones («П В С Ч П С В»).
  const names = Array.from({ length: 7 }, (_, i) => cap(new Intl.DateTimeFormat(loc(), { weekday: "short" }).format(new Date(2024, 0, 7 + ((i + ws) % 7)))).slice(0, 2));
  const title = `${cap(new Intl.DateTimeFormat(loc(), { month: "long" }).format(base))} ${y}`;
  const cols = cfg.calendar.showWeekNumbers ? "22px repeat(7, 1fr)" : "repeat(7, 1fr)";
  const todayKey = dateKey(now);
  return (
    <Box>
      <Box sx={{ display: "flex", alignItems: "center", mb: 0.5 }}>
        <Typography sx={{ flex: 1, fontSize: 13, fontWeight: 600 }}>{title}</Typography>
        <IconButton size="small" sx={iconBtn(t)} onClick={() => setOff((o) => o - 1)}>
          <ChevronLeftRounded fontSize="small" />
        </IconButton>
        <IconButton size="small" sx={iconBtn(t)} onClick={() => setOff((o) => o + 1)}>
          <ChevronRightRounded fontSize="small" />
        </IconButton>
      </Box>
      <Box sx={{ display: "grid", gridTemplateColumns: cols, textAlign: "center", fontSize: 12.5 }}>
        {cfg.calendar.showWeekNumbers && <Box />}
        {names.map((n, i) => (
          <Box key={`h${i}`} sx={{ color: t.md.onSurfaceVariant, fontSize: 11.5, fontWeight: 500, pb: 0.5 }}>
            {n}
          </Box>
        ))}
        {Array.from({ length: weeks }, (_, w) => {
          const rowStart = new Date(start.getFullYear(), start.getMonth(), start.getDate() + w * 7);
          return [
            cfg.calendar.showWeekNumbers ? (
              <Box key={`w${w}`} sx={{ fontSize: 10.5, color: alpha(t.md.onSurfaceVariant, 0.7), display: "grid", placeItems: "center" }}>
                {isoWeek(rowStart)}
              </Box>
            ) : null,
            ...Array.from({ length: 7 }, (_, i) => {
              const d = new Date(rowStart.getFullYear(), rowStart.getMonth(), rowStart.getDate() + i);
              const key = dateKey(d);
              const inMonth = d.getMonth() === mth;
              const today = key === todayKey;
              const holiday = snap.days[key]?.kind === "holiday" || snap.days[key]?.kind === "dayoff";
              const weekend = d.getDay() === 0 || d.getDay() === 6;
              const dots = inMonth ? dayDots(snap, wc, key) : [];
              return (
                <Box key={key} sx={{ height: 32, display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center" }}>
                  <Box
                    sx={{
                      width: 26,
                      height: 26,
                      borderRadius: "50%",
                      display: "grid",
                      placeItems: "center",
                      bgcolor: today ? t.md.primary : "transparent",
                      color: today ? t.md.onPrimary : !inMonth ? alpha(t.md.onSurfaceVariant, 0.45) : holiday || (weekend && cfg.calendar.highlightWeekends) ? t.md.onSurfaceVariant : t.md.onSurface,
                      fontWeight: today ? 600 : 400,
                    }}
                  >
                    {d.getDate()}
                  </Box>
                  <Box sx={{ display: "flex", gap: "2px", height: 4, mt: "-1px" }}>
                    {dots.map((c, j) => (
                      <Box key={j} sx={{ width: 4, height: 4, borderRadius: "50%", bgcolor: c }} />
                    ))}
                  </Box>
                </Box>
              );
            }),
          ];
        })}
      </Box>
    </Box>
  );
}

function TimeCard({ cfg }: { cfg: Config }) {
  const t = useTheme();
  const now = useNow();
  const snap = useEvents();
  const pomo = usePomodoro();
  const tc = cfg.tooltip.time;
  const az = activeZone(cfg);
  const tz = resolveZone(az.timeZone);
  const others = cfg.clocks.zones.filter((z) => z.id !== az.id);
  const items = itemsForDay(snap, wcConfig(cfg), dateKey(now)).filter((i) => !i.done);
  const special = snap.days[dateKey(now)];
  return (
    <Box>
      {/* Header: the active zone, like the Windows clock flyout */}
      <Typography sx={{ fontSize: 38, fontWeight: 300, lineHeight: 1.1, letterSpacing: -0.5 }}>{timeText(now, az, cfg.taskbar.hour12, false)}</Typography>
      <Typography sx={{ fontSize: 13, mt: 0.25 }}>{longDate(now, tz)}</Typography>
      <Typography sx={{ fontSize: 12, color: t.md.onSurfaceVariant }}>
        {zoneName(az)} · {L(`неделя ${isoWeek(now)}`, `week ${isoWeek(now)}`)}
        {special?.name ? ` · ${tr(special.name)}` : ""}
      </Typography>

      {tc.zones && others.length > 0 && (
        <>
          <Label>{L("Другие часовые пояса", "Other time zones")}</Label>
          {others.map((z) => {
            const d = zoneDiff(now, z, az);
            return (
              <Box
                key={z.id}
                title={L("Сделать основным", "Make primary")}
                onClick={() => updateConfig((c) => (c.clocks.activeId = z.id))}
                sx={{ display: "flex", alignItems: "center", gap: 1, py: 0.6, px: 1, mx: -1, borderRadius: 1, cursor: "pointer", "&:hover": { bgcolor: alpha(t.md.onSurface, 0.06) } }}
              >
                <Box sx={{ flex: 1, minWidth: 0 }}>
                  <Typography noWrap sx={{ fontSize: 13, fontWeight: 500 }}>
                    {zoneName(z)}
                  </Typography>
                  <Typography sx={{ fontSize: 11.5, color: t.md.onSurfaceVariant }}>{[z.timeZone === "local" ? L("Время Windows", "Windows time") : "", d.local ? "" : d.day, d.local ? "" : d.diff].filter(Boolean).join(", ")}</Typography>
                </Box>
                <Typography sx={{ fontSize: 16, fontWeight: 500 }}>{timeText(now, z, cfg.taskbar.hour12, false)}</Typography>
              </Box>
            );
          })}
        </>
      )}

      {tc.calendar && (
        <Box sx={{ mt: 1.75, pt: 1.5, borderTop: `1px solid ${alpha(t.md.outlineVariant, 0.6)}` }}>
          <MiniMonth cfg={cfg} now={now} snap={snap} />
        </Box>
      )}

      {tc.agenda && (
        <>
          <Label
            action={
              <Tooltip title={L("Новое дело", "New task")}>
                <IconButton size="small" sx={iconBtn(t)} onClick={() => invoke("open_window", { name: "planner", by: "calendar" })}>
                  <AddRounded fontSize="small" />
                </IconButton>
              </Tooltip>
            }
          >
            {L("Сегодня", "Today")}
          </Label>
          {items.length === 0 ? (
            <Typography sx={{ fontSize: 12.5, color: t.md.onSurfaceVariant }}>{L("Ничего не запланировано", "Nothing planned")}</Typography>
          ) : (
            items.slice(0, 4).map((it) => (
              <Box key={it.id} sx={{ display: "flex", gap: 1, alignItems: "center", py: 0.4 }}>
                <Box sx={{ width: 3, alignSelf: "stretch", borderRadius: 2, bgcolor: it.color, flexShrink: 0 }} />
                <Typography noWrap sx={{ fontSize: 13, flex: 1 }}>
                  {it.title}
                </Typography>
                <Typography sx={{ fontSize: 12, color: t.md.onSurfaceVariant, whiteSpace: "nowrap" }}>{it.allDay ? L("весь день", "all day") : timeRange(it, cfg.taskbar.hour12)}</Typography>
              </Box>
            ))
          )}
          {items.length > 4 && (
            <Button size="small" sx={{ px: 0, minWidth: 0, mt: 0.25 }} onClick={() => invoke("open_window", { name: "planner", by: "calendar" })}>
              {L(`Ещё ${items.length - 4}`, `${items.length - 4} more`)}
            </Button>
          )}
        </>
      )}

      {tc.pomodoro && pomo && pomo.phase !== "idle" && (
        <Box sx={{ mt: 1.5, p: 1, borderRadius: 1, bgcolor: alpha(isBreakPhase(pomo.phase) ? t.md.tertiary : t.md.primary, 0.12), display: "flex", alignItems: "center", gap: 1 }}>
          <Typography sx={{ fontSize: 18, fontWeight: 500 }}>{formatClock(displayMs(pomo, now.getTime()))}</Typography>
          <Typography noWrap sx={{ fontSize: 12.5, flex: 1, color: t.md.onSurfaceVariant }}>
            {tr(PHASE_LABELS[pomo.phase])}
            {pomo.task?.title ? ` · ${pomo.task.title}` : ""}
            {!pomo.running ? ` · ${L("пауза", "paused")}` : ""}
          </Typography>
        </Box>
      )}
    </Box>
  );
}

// ---------------------------------------------------------------- monitor card

/** «AMD Ryzen 9 5950X 16-Core Processor» → «Ryzen 9 5950X», «NVIDIA GeForce RTX 4090» → «RTX 4090». */
export function shortHw(name: string): string {
  return name
    .replace(/\(R\)|\(TM\)|®|™/gi, "")
    .replace(/\b(AMD|Intel|NVIDIA|GeForce|Radeon\s+(?=RX))\b/gi, "")
    .replace(/\b\d+-Core Processor\b|\bProcessor\b|\bCPU\b|@.*$|\bwith Radeon Graphics\b/gi, "")
    .replace(/\s+/g, " ")
    .trim();
}

export function tempCol(cfg: Config, t: Theme, c: number | null | undefined) {
  if (c == null) return undefined;
  return c >= cfg.thresholds.tempCrit ? t.md.bad : c >= cfg.thresholds.tempWarn ? t.md.warn : undefined;
}

/** Big number tile with a small graph: CPU / GPU / RAM. */
function Tile({ label, value, sub, subColor, data, color, max = 100 }: { label: string; value: string; sub: string; subColor?: string; data: number[]; color: string; max?: number }) {
  const t = useTheme();
  return (
    <Box sx={{ p: 1.25, borderRadius: 1, bgcolor: t.md.surfaceContainerHigh, minWidth: 0 }}>
      <Typography sx={{ fontSize: 11.5, fontWeight: 600, color: t.md.onSurfaceVariant }}>{label}</Typography>
      <Typography sx={{ fontSize: 22, fontWeight: 500, lineHeight: 1.2 }}>{value}</Typography>
      <Typography noWrap sx={{ fontSize: 11.5, color: subColor ?? t.md.onSurfaceVariant }}>
        {sub}
      </Typography>
      <Box sx={{ mt: 0.5 }}>
        <AreaChart data={data} color={color} height={22} max={max} />
      </Box>
    </Box>
  );
}

export function KV({ k, v, color }: { k: string; v: ReactNode; color?: string }) {
  const t = useTheme();
  return (
    <Box sx={{ display: "flex", justifyContent: "space-between", gap: 1, fontSize: 12.5, lineHeight: 1.7 }}>
      <Box sx={{ color: t.md.onSurfaceVariant }}>{k}</Box>
      <Box sx={{ fontWeight: 500, color, whiteSpace: "nowrap" }}>{v}</Box>
    </Box>
  );
}

function TopList({ by, title }: { by: "cpu" | "memory"; title: string }) {
  const t = useTheme();
  const [list, setList] = useState<ProcessInfo[]>([]);
  const load = () => invoke<ProcessInfo[]>("get_top_processes", { by, limit: 3 }).then(setList).catch(() => {});
  useEffect(() => {
    load();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useInterval(load, 2000);
  return (
    <Box sx={{ flex: 1, minWidth: 0 }}>
      <Typography sx={{ fontSize: 11.5, color: t.md.onSurfaceVariant, mb: 0.25 }}>{title}</Typography>
      {list.map((p) => (
        <Box key={p.pid} sx={{ display: "flex", gap: 0.5, fontSize: 12.5, lineHeight: 1.7 }}>
          <Box sx={{ flex: 1, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{p.name.replace(/\.exe$/i, "")}</Box>
          <Box sx={{ fontWeight: 500, whiteSpace: "nowrap" }}>{by === "cpu" ? `${p.cpu.toFixed(1)}%` : bytes(p.memory)}</Box>
        </Box>
      ))}
    </Box>
  );
}

function MonitorCard({ cfg, m }: { cfg: Config; m: Metrics | null }) {
  const t = useTheme();
  const { h } = useHistory();
  const mc = cfg.tooltip.monitor;
  if (!m) return <Typography sx={{ fontSize: 12.5 }}>{L("Ждём данные датчиков…", "Waiting for sensor data…")}</Typography>;
  const g = m.gpu;
  const memPct = (m.memory.inUse / Math.max(1, m.memory.total)) * 100;
  const pressureCol = m.memory.pressureLevel === "critical" ? t.md.bad : m.memory.pressureLevel === "warn" ? t.md.warn : t.md.good;
  const pressureText = m.memory.pressureLevel === "critical" ? L("высокое давл.", "high pressure") : m.memory.pressureLevel === "warn" ? L("давл. растёт", "rising") : L("норма", "normal");
  const totalW = m.power.systemW ?? m.power.batteryW;
  const temp = (c: number | null | undefined) => (c != null && c > 1 ? `${Math.round(c)}°C` : "—");
  return (
    <Box>
      <Typography sx={{ fontSize: 15, fontWeight: 600, pr: 8 }}>
        {L("Система", "System")}
        {totalW != null && (
          <Box component="span" sx={{ fontWeight: 400, color: t.md.onSurfaceVariant }}>
            {" · "}
            {Math.round(totalW)} {L("Вт", "W")}
          </Box>
        )}
      </Typography>
      {/* Short hardware names on their own lines instead of one truncated string */}
      <Box sx={{ mb: 1.25, pr: 6, fontSize: 12, color: t.md.onSurfaceVariant, lineHeight: 1.5 }}>
        <Box title={m.cpu.name}>{shortHw(m.cpu.name)}</Box>
        {g && <Box title={g.name}>{shortHw(g.name)}</Box>}
      </Box>
      <Box sx={{ display: "grid", gridTemplateColumns: g ? "1fr 1fr 1fr" : "1fr 1fr", gap: 0.75 }}>
        <Tile label="CPU" value={`${Math.round(m.cpu.usage)}%`} sub={m.cpu.tempC != null || m.sensors.lhm ? temp(m.cpu.tempC) : ""} subColor={tempCol(cfg, t, m.cpu.tempC)} data={h.cpu} color={t.md.primary} />
        {g && <Tile label="GPU" value={`${Math.round(g.usage)}%`} sub={temp(g.tempC)} subColor={tempCol(cfg, t, g.tempC)} data={h.gpu} color={t.md.tertiary} />}
        <Tile label="RAM" value={`${Math.round(memPct)}%`} sub={pressureText} subColor={pressureCol} data={h.pressure} color={pressureCol} />
      </Box>

      {mc.details && (
        <>
          <Label>{L("Подробно", "Details")}</Label>
          {m.cpu.powerW != null || m.sensors.lhm ? (
            <KV k={L("CPU: частота · мощность", "CPU: clock · power")} v={`${fmt(m.cpu.freqMhz != null ? m.cpu.freqMhz / 1000 : null, 2, " GHz")} · ${fmt(m.cpu.powerW, 0, " W")}`} />
          ) : (
            <KV k={L("CPU: частота", "CPU: clock")} v={fmt(m.cpu.freqMhz != null ? m.cpu.freqMhz / 1000 : null, 2, " GHz")} />
          )}
          {g && <KV k={L("GPU: частота · мощность", "GPU: clock · power")} v={`${fmt(g.coreClockMhz, 0, " MHz")} · ${fmt(g.powerW, 0, " W")}`} />}
          {g && <KV k={L("GPU: горячая точка · вентилятор", "GPU: hot spot · fan")} v={`${fmt(g.hotspotC, 0, "°C")} · ${fanText(g.fanRpm, g.fanPct)}`} color={tempCol(cfg, t, g.hotspotC)} />}
          {g && g.vramTotal > 0 && <KV k="VRAM" v={`${gb(g.vramUsed)} / ${gb(g.vramTotal)} ${L("ГБ", "GB")}`} />}
          <KV k="RAM" v={`${gb(m.memory.inUse)} / ${gb(m.memory.total)} ${L("ГБ", "GB")}`} />
          <KV k={L("Диск: чтение · запись", "Disk: read · write")} v={`${rate(m.disk.readBps)} · ${rate(m.disk.writeBps)}`} />
          {m.disk.tempC != null && <KV k="NVMe" v={fmt(m.disk.tempC, 0, "°C")} color={tempCol(cfg, t, m.disk.tempC)} />}
          {m.fps.fps != null && <KV k="FPS · frametime" v={`${fmt(m.fps.fps, 0)} · ${fmt(m.fps.lastFrametimeMs, 1, " ms")}`} />}
        </>
      )}
      {mc.graphs && (
        <>
          <Label>{L("Давление памяти, 2 мин", "Memory pressure, 2 min")}</Label>
          <PressureGraph values={h.pressure} levels={h.pressureLevel} height={28} />
        </>
      )}
      {mc.top && (
        <>
          <Label>{L("Больше всего нагружают", "Top consumers")}</Label>
          <Box sx={{ display: "flex", gap: 2 }}>
            <TopList by="cpu" title={L("Процессор", "Processor")} />
            <TopList by="memory" title={L("Память", "Memory")} />
          </Box>
        </>
      )}
    </Box>
  );
}

// ---------------------------------------------------------------- per-sensor cards

/** Card header: what it is + the hardware name, one big number with its unit and a quiet line under it. */
export function Hero({ title, hw, value, unit, sub, subColor }: { title: string; hw?: string; value: string; unit?: string; sub?: ReactNode; subColor?: string }) {
  const t = useTheme();
  return (
    <Box sx={{ mb: 1 }}>
      <Typography sx={{ fontSize: 15, fontWeight: 600, pr: 7 }}>{title}</Typography>
      {hw && (
        <Typography noWrap sx={{ fontSize: 12, color: t.md.onSurfaceVariant, pr: 7 }} title={hw}>
          {shortHw(hw)}
        </Typography>
      )}
      <Box sx={{ display: "flex", alignItems: "baseline", gap: 0.5, mt: 0.75 }}>
        <Typography sx={{ fontSize: 34, fontWeight: 400, lineHeight: 1.1, letterSpacing: -0.5, minWidth: `${Math.max(2, value.length)}ch` }}>{value}</Typography>
        {unit && <Typography sx={{ fontSize: 18, color: t.md.onSurfaceVariant }}>{unit}</Typography>}
      </Box>
      {sub && <Typography sx={{ fontSize: 12.5, color: subColor ?? t.md.onSurfaceVariant }}>{sub}</Typography>}
    </Box>
  );
}

type ProcRowView = { key: string; name: string; v: string; value: number; share: number; count: number };

/**
 * Keeps the list calm: a row moves up only when it beats the row above by 25 %, so two processes
 * with nearly equal load don't swap places every refresh. New rows enter at the bottom.
 */
function stableRank(prev: string[], rows: ProcRowView[], limit: number, minGap: number): ProcRowView[] {
  const byKey = new Map(rows.map((r) => [r.key, r]));
  const kept = prev.map((k) => byKey.get(k)).filter((r): r is ProcRowView => !!r);
  const fresh = rows.filter((r) => !prev.includes(r.key)).sort((a, b) => b.value - a.value);
  const list = [...kept, ...fresh];
  for (let i = 1; i < list.length; i++) {
    for (let j = i; j > 0 && list[j].value > list[j - 1].value * 1.25 && list[j].value - list[j - 1].value > minGap; j--) [list[j - 1], list[j]] = [list[j], list[j - 1]];
  }
  return list.slice(0, limit);
}

/**
 * Processes ranked by the resource of the card, grouped by name (svchost × 12 is one row),
 * always exactly `limit` rows tall so the card never changes height. Traffic needs admin (ETW).
 */
export function TopProcs({ by, limit = 5 }: { by: "cpu" | "memory" | "net"; limit?: number }) {
  const t = useTheme();
  const [rows, setRows] = useState<ProcRowView[]>([]);
  const [note, setNote] = useState("");
  const order = useRef<string[]>([]);
  const tick = useRef(0);
  const fmtV = (v: number) => (by === "cpu" ? `${v.toFixed(1)}%` : by === "net" ? rate(v) : bytes(v));
  const load = async () => {
    try {
      let raw: { name: string; value: number }[];
      if (by === "net") {
        const list = await invoke<ProcList>("proc_list");
        if (!list.netTracking) {
          setNote(L("Трафик по процессам виден только при запуске от администратора.", "Per-process traffic needs the app to run as administrator."));
          setRows([]);
          return;
        }
        raw = list.rows.map((r) => ({ name: r.name, value: (r.netRxBps ?? 0) + (r.netTxBps ?? 0) }));
      } else {
        const list = await invoke<ProcessInfo[]>("get_top_processes", { by, limit: limit * 4 });
        raw = list.map((p) => ({ name: p.name, value: by === "cpu" ? p.cpu : p.memory }));
      }
      const groups = new Map<string, { value: number; count: number }>();
      for (const r of raw) {
        const name = r.name.replace(/\.exe$/i, "");
        const g = groups.get(name) ?? { value: 0, count: 0 };
        g.value += r.value;
        g.count++;
        groups.set(name, g);
      }
      const all = [...groups.entries()].map(([name, g]) => ({ key: name, name, value: g.value, count: g.count, v: "", share: 0 })).filter((r) => r.value > 0);
      // Absolute gap too: 0.1 % vs 0.2 % CPU is noise, not a reason to reorder.
      // Between full re-sorts (every 5th refresh, ~10 s) rows only move on a clear difference.
      if (++tick.current % 5 === 0) order.current = [];
      const ranked = stableRank(order.current, all, limit, by === "cpu" ? 1 : by === "memory" ? 64 * 1024 ** 2 : 32 * 1024);
      // The calm order above may leave visible inversions among small values (0.4 → 0.2 → 0.4 %):
      // the list reads as a ranking, so fix those — comparing the values as displayed, so rows with
      // equal numbers on screen never swap and nothing jitters.
      const shown = (v: number) => (by === "cpu" ? Math.round(v * 10) : by === "memory" ? Math.round(v / 1024 ** 2) : Math.round(v / 1024));
      for (let pass = 0; pass < ranked.length; pass++) {
        let swapped = false;
        for (let i = 0; i + 1 < ranked.length; i++) {
          if (shown(ranked[i].value) < shown(ranked[i + 1].value)) {
            [ranked[i], ranked[i + 1]] = [ranked[i + 1], ranked[i]];
            swapped = true;
          }
        }
        if (!swapped) break;
      }
      order.current = ranked.map((r) => r.key);
      const max = Math.max(1e-9, ...ranked.map((r) => r.value));
      setRows(ranked.map((r) => ({ ...r, v: fmtV(r.value), share: r.value / max })));
      setNote(by === "net" && !ranked.length ? L("Сейчас сетью никто не пользуется", "No traffic right now") : "");
    } catch {
      /* the window is closing */
    }
  };
  useEffect(() => {
    load();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useInterval(load, 2000);
  const title = by === "net" ? L("Кто использует сеть", "Using the network") : by === "cpu" ? L("Кто нагружает процессор", "Using the processor") : L("Кто занимает память", "Using memory");
  const slots: (ProcRowView | null)[] = Array.from({ length: limit }, (_, i) => rows[i] ?? null);
  return (
    <>
      <Label>{title}</Label>
      {note ? (
        <Typography sx={{ fontSize: 12, color: t.md.onSurfaceVariant, minHeight: 24 * limit }}>{note}</Typography>
      ) : (
        slots.map((p, i) => (
          <Box
            key={p?.key ?? `empty-${i}`}
            component={p ? "button" : "div"}
            title={p ? L("Показать в диспетчере процессов", "Show in the process manager") : undefined}
            onClick={p ? () => showProcessInManager(p.name) : undefined}
            sx={{
              ...(p && { all: "unset", boxSizing: "border-box", width: "calc(100% + 12px)", cursor: "pointer" }),
              position: "relative",
              display: "flex",
              gap: 1,
              fontSize: 12.5,
              height: 24,
              alignItems: "center",
              px: 0.75,
              mx: -0.75,
              borderRadius: 0.75,
              overflow: "hidden",
              transition: "background-color .12s",
              ...(p && { "&:hover": { bgcolor: alpha(t.md.onSurface, 0.08) }, "&:focus-visible": { outline: `2px solid ${t.md.primary}`, outlineOffset: -2 } }),
            }}
          >
            {p && (
              <>
                <Box sx={{ position: "absolute", left: 0, top: 0, bottom: 0, width: `${Math.max(2, p.share * 100)}%`, bgcolor: alpha(t.md.primary, 0.16), transition: "width .6s ease" }} />
                <Box sx={{ position: "relative", flex: 1, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                  {p.name}
                  {p.count > 1 && <Box component="span" sx={{ color: t.md.onSurfaceVariant, ml: 0.5 }}>×{p.count}</Box>}
                </Box>
                <Box sx={{ position: "relative", fontWeight: 500, whiteSpace: "nowrap", minWidth: "7ch", textAlign: "right" }}>{p.v}</Box>
              </>
            )}
          </Box>
        ))
      )}
    </>
  );
}

/**
 * Logical cores as a heatmap: one square per core, colour = load. Reads at a glance
 * («one core is pegged» vs «everything is busy»), unlike 32 rows of tiny bars.
 */
export function CoreHeatmap({ cores: rawCores }: { cores: number[] }) {
  const t = useTheme();
  // Exponential smoothing: per-second spikes of single cores made the grid flicker.
  const ema = useRef<number[]>([]);
  if (ema.current.length !== rawCores.length) ema.current = [...rawCores];
  else ema.current = ema.current.map((v, i) => v * 0.6 + rawCores[i] * 0.4);
  const cores = ema.current;
  // The marker stays on its core until another one is clearly (10 points) busier.
  const sticky = useRef(0);
  const top = cores.reduce((bi, v, i) => (v > cores[bi] ? i : bi), 0);
  if (sticky.current >= cores.length || cores[top] > cores[sticky.current] + 10) sticky.current = top;
  const busiest = sticky.current;
  if (!cores.length) return null;
  const cols = cores.length > 16 ? 8 : cores.length > 8 ? 8 : cores.length;
  const avg = cores.reduce((a, b) => a + b, 0) / cores.length;
  const color = (v: number) => (v >= 85 ? t.md.bad : v >= 60 ? t.md.warn : t.md.primary);
  return (
    <>
      <Label>{L(`Ядра · ${cores.length}`, `Cores · ${cores.length}`)}</Label>
      <Box sx={{ display: "grid", gridTemplateColumns: `repeat(${cols}, 1fr)`, gap: "4px" }}>
        {cores.map((v, i) => (
          <Box
            key={i}
            title={L(`Ядро ${i}: ${Math.round(v)}%`, `Core ${i}: ${Math.round(v)}%`)}
            sx={{
              height: 18,
              borderRadius: "4px",
              bgcolor: alpha(color(v), 0.12 + Math.min(1, v / 100) * 0.88),
              transition: "background-color .8s ease",
              outline: i === busiest && cores[busiest] >= 5 ? `1.5px solid ${t.md.onSurface}` : "none",
              outlineOffset: -1.5,
            }}
          />
        ))}
      </Box>
      <Box sx={{ display: "flex", justifyContent: "space-between", mt: 0.75, fontSize: 12, color: t.md.onSurfaceVariant }}>
        <span>
          {L("Самое загруженное: ядро", "Busiest: core")} <span style={{ display: "inline-block", minWidth: "2ch" }}>{busiest}</span> — <span style={{ display: "inline-block", minWidth: "4ch" }}>{Math.round(cores[busiest])}%</span>
        </span>
        <span>{L(`в среднем ${Math.round(avg)}%`, `avg ${Math.round(avg)}%`)}</span>
      </Box>
    </>
  );
}

export function Legend({ items }: { items: [string, string, string][] }) {
  const t = useTheme();
  // Fixed grid (2 columns from 3 items up): name on the left, value right-aligned — nothing is clipped
  // and the columns don't shift when numbers change.
  const cols = items.length > 2 ? 2 : items.length;
  return (
    <Box sx={{ display: "grid", gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))`, columnGap: 2, rowGap: 0.25, mt: 0.75, fontSize: 11.5, color: t.md.onSurfaceVariant }}>
      {items.map(([c, n, v]) => (
        <Box key={n} sx={{ display: "flex", alignItems: "center", gap: 0.75, minWidth: 0 }}>
          <Box sx={{ width: 8, height: 8, borderRadius: "2px", bgcolor: c, flexShrink: 0 }} />
          <Box component="span" sx={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{n}</Box>
          {v && (
            <Box component="span" sx={{ ml: "auto", pl: 1, whiteSpace: "nowrap", color: t.md.onSurface, fontVariantNumeric: "tabular-nums" }}>{v}</Box>
          )}
        </Box>
      ))}
    </Box>
  );
}

export function Bar({ value, color }: { value: number; color: string }) {
  const t = useTheme();
  return (
    <Box sx={{ height: 6, borderRadius: 3, bgcolor: alpha(t.md.onSurface, 0.12), overflow: "hidden" }}>
      <Box sx={{ width: `${Math.max(0, Math.min(100, value))}%`, height: "100%", bgcolor: color }} />
    </Box>
  );
}

export function TwoRates({ a, b }: { a: [string, string, string]; b: [string, string, string] }) {
  return (
    <Box sx={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 1, mt: 1, mb: 1 }}>
      {[a, b].map(([c, n, v]) => (
        <Box key={n}>
          <Typography sx={{ fontSize: 12, color: c, fontWeight: 600 }}>{n}</Typography>
          <Typography sx={{ fontSize: 24 }}>{v}</Typography>
        </Box>
      ))}
    </Box>
  );
}

function SensorCard({ kind, cfg, m }: { kind: PreviewKind; cfg: Config; m: Metrics | null }) {
  const t = useTheme();
  const { h } = useHistory();
  if (!m) return <Typography sx={{ fontSize: 12.5 }}>{L("Ждём данные датчиков…", "Waiting for sensor data…")}</Typography>;
  const temp = (c: number | null | undefined) => (c != null && c > 1 ? `${Math.round(c)}°C` : "—");
  const W = L(" Вт", " W");
  const g = m.gpu;
  switch (kind) {
    case "cpu": {
      const b = m.cpu.totalBreakdown;
      return (
        <Box>
          <Hero
            title={L("Процессор", "Processor")}
            hw={m.cpu.name}
            value={`${Math.round(m.cpu.usage)}`}
            unit="%"
            sub={[
              m.cpu.tempC != null || m.sensors.lhm ? temp(m.cpu.tempC) : null,
              fmt(m.cpu.freqMhz != null ? m.cpu.freqMhz / 1000 : null, 2, L(" ГГц", " GHz")),
              m.cpu.powerW != null || m.sensors.lhm ? fmt(m.cpu.powerW, 0, W) : null,
            ]
              .filter(Boolean)
              .join(" · ")}
            subColor={tempCol(cfg, t, m.cpu.tempC)}
          />
          <AreaChart data={h.cpu} color={t.md.primary} height={40} />
          <CoreHeatmap cores={m.cpu.breakdown.map((c) => c.total)} />
          <Legend
            items={[
              [t.md.user, L("программы", "user"), `${Math.round(b.user)}%`],
              [t.md.kernel, L("ядро ОС", "kernel"), `${Math.round(b.kernel)}%`],
              [t.md.io, "IO / DPC", `${Math.round(b.io)}%`],
              [t.md.low, L("фоновые", "low"), `${Math.round(b.low)}%`],
            ]}
          />
          <Box sx={{ mt: 0.75 }}>
            <KV k={L("Процессы · потоки", "Processes · threads")} v={`${m.cpu.processes} · ${m.cpu.threads}`} />
            <KV k={L("Средняя нагрузка 1 / 5 / 15 мин", "Load average 1 / 5 / 15 min")} v={m.cpu.loadAvg.map((x) => x.toFixed(1)).join(" / ")} />
          </Box>
          <TopProcs by="cpu" />
        </Box>
      );
    }
    case "gpu": {
      if (!g) return <Typography sx={{ fontSize: 12.5 }}>{L("Видеокарта не найдена", "No GPU found")}</Typography>;
      const vr = g.vramTotal > 0 ? (g.vramUsed / g.vramTotal) * 100 : 0;
      return (
        <Box>
          <Hero title={L("Видеокарта", "Graphics")} hw={g.name} value={`${Math.round(g.usage)}`} unit="%" sub={`${temp(g.tempC)} · ${L("горячая точка", "hot spot")} ${fmt(g.hotspotC, 0, "°C")}`} subColor={tempCol(cfg, t, g.tempC)} />
          <AreaChart data={h.gpu} color={t.md.tertiary} height={40} />
          {g.vramTotal > 0 && (
            <>
              <Label>{L("Видеопамять", "Video memory")}</Label>
              <Box sx={{ display: "flex", justifyContent: "space-between", fontSize: 12.5, mb: 0.5 }}>
                <span>
                  {gb(g.vramUsed)} / {gb(g.vramTotal)} {L("ГБ", "GB")}
                </span>
                <span style={{ color: t.md.onSurfaceVariant }}>{Math.round(vr)}%</span>
              </Box>
              <Bar value={vr} color={t.md.tertiary} />
            </>
          )}
          <Label>{L("Подробно", "Details")}</Label>
          <KV k={L("Частота ядра · памяти", "Core · memory clock")} v={`${fmt(g.coreClockMhz, 0, L(" МГц", " MHz"))} · ${fmt(g.memClockMhz, 0, L(" МГц", " MHz"))}`} />
          <KV k={L("Мощность · лимит", "Power · limit")} v={`${fmt(g.powerW, 0, W)} / ${fmt(g.powerLimitW, 0, W)}`} />
          <KV k={L("Вентилятор", "Fan")} v={fanText(g.fanRpm, g.fanPct)} />
          {m.fps.fps != null && <KV k={`FPS · ${m.fps.process ?? ""}`} v={`${fmt(m.fps.fps, 0)} · 1% low ${fmt(m.fps.low1, 0)}`} />}
        </Box>
      );
    }
    case "ram": {
      const mem = m.memory;
      const lvl = mem.pressureLevel;
      const col = lvl === "critical" ? t.md.bad : lvl === "warn" ? t.md.warn : t.md.good;
      const segs = [
        { label: L("Приложения", "Apps"), value: mem.apps, color: t.md.primary },
        { label: L("Сжатая", "Compressed"), value: mem.compressed, color: t.md.tertiary },
        { label: L("Кэш", "Cache"), value: mem.cached, color: t.md.io },
        { label: L("Свободно", "Free"), value: mem.free, color: alpha(t.md.onSurface, 0.18) },
      ];
      return (
        <Box>
          <Hero
            title={L("Память", "Memory")}
            value={gb(mem.inUse)}
            unit={`/ ${gb(mem.total, 0)} ${L("ГБ", "GB")}`}
            sub={
              lvl === "critical"
                ? L("Давление высокое — системе не хватает памяти", "High pressure — the system is short of memory")
                : lvl === "warn"
                  ? L("Давление растёт — память заканчивается", "Pressure rising — memory is getting low")
                  : L("Давление в норме — памяти достаточно", "Pressure normal — enough memory")
            }
            subColor={col}
          />
          <SegmentedBar segments={segs} total={mem.total} height={10} />
          <Legend items={segs.map((sg) => [sg.color, sg.label, `${gb(sg.value)} ${L("ГБ", "GB")}`] as [string, string, string])} />
          <Label>{L("Давление памяти, 2 мин", "Memory pressure, 2 min")}</Label>
          <PressureGraph values={h.pressure} levels={h.pressureLevel} height={28} />
          <Box sx={{ mt: 0.75 }}>
            <KV k={L("Доступно", "Available")} v={`${gb(mem.available)} ${L("ГБ", "GB")}`} />
            <KV k={L("Выделено (commit)", "Committed")} v={`${gb(mem.commitUsed)} / ${gb(mem.commitLimit, 0)} ${L("ГБ", "GB")}`} />
            <KV k={L("Файл подкачки", "Page file")} v={`${gb(mem.pagefileUsed)} / ${gb(mem.pagefileTotal, 0)} ${L("ГБ", "GB")}`} />
          </Box>
          <TopProcs by="memory" />
        </Box>
      );
    }
    case "net": {
      const max = Math.max(1, ...h.rx, ...h.tx);
      return (
        <Box>
          <Typography sx={{ fontSize: 15, fontWeight: 600 }}>{L("Сеть", "Network")}</Typography>
          <TwoRates a={[t.md.primary, `↓ ${L("Загрузка", "Download")}`, rate(m.net.rxBps)]} b={[t.md.tertiary, `↑ ${L("Отдача", "Upload")}`, rate(m.net.txBps)]} />
          <LinesChart series={[{ data: h.rx.map((v) => (v / max) * 100), color: t.md.primary }, { data: h.tx.map((v) => (v / max) * 100), color: t.md.tertiary }]} min={0} max={100} height={48} />
          <Typography sx={{ fontSize: 11.5, color: t.md.onSurfaceVariant, mt: 0.25 }}>{L(`За 2 мин, пик ${rate(max)}`, `Last 2 min, peak ${rate(max)}`)}</Typography>
          <TopProcs by="net" />
        </Box>
      );
    }
    case "disk": {
      const max = Math.max(1, ...h.diskR, ...h.diskW);
      return (
        <Box>
          <Typography sx={{ fontSize: 15, fontWeight: 600 }}>{L("Диск", "Disk")}</Typography>
          <TwoRates a={[t.md.primary, L("Чтение", "Read"), rate(m.disk.readBps)]} b={[t.md.tertiary, L("Запись", "Write"), rate(m.disk.writeBps)]} />
          <LinesChart series={[{ data: h.diskR.map((v) => (v / max) * 100), color: t.md.primary }, { data: h.diskW.map((v) => (v / max) * 100), color: t.md.tertiary }]} min={0} max={100} height={48} />
          {m.disk.tempC != null && <KV k={L("Температура NVMe", "NVMe temperature")} v={fmt(m.disk.tempC, 0, "°C")} color={tempCol(cfg, t, m.disk.tempC)} />}
        </Box>
      );
    }
    case "power": {
      const cpuW = m.cpu.powerW;
      const gpuW = g?.powerW ?? null;
      const total = m.power.systemW ?? m.power.batteryW;
      const hist = h.power.map((v) => v ?? 0);
      const peak = Math.max(1, ...hist);
      const part = (label: string, w: number | null, color: string) => (
        <Box sx={{ mb: 0.75 }}>
          <Box sx={{ display: "flex", justifyContent: "space-between", fontSize: 12.5, mb: 0.25 }}>
            <span>{label}</span>
            <span style={{ fontWeight: 500 }}>{fmt(w, 0, W)}</span>
          </Box>
          <Bar value={total && w ? (w / total) * 100 : 0} color={color} />
        </Box>
      );
      return (
        <Box>
          <Hero
            title={L("Потребление", "Power")}
            value={total != null ? `${Math.round(total)}` : "—"}
            unit={L("Вт", "W")}
            sub={m.power.systemW != null ? L("Процессор + видеокарта", "Processor + graphics") : m.power.batteryW != null ? L("Разряд батареи", "Battery discharge") : L("Датчики мощности недоступны", "Power sensors unavailable")}
          />
          <AreaChart data={hist} color={t.md.warn} height={40} max={peak * 1.15} />
          <Typography sx={{ fontSize: 11.5, color: t.md.onSurfaceVariant, mt: 0.25, mb: 1 }}>{L(`За 2 мин, пик ${Math.round(peak)} Вт`, `Last 2 min, peak ${Math.round(peak)} W`)}</Typography>
          {part(L("Процессор", "Processor"), cpuW, t.md.primary)}
          {g && part(L("Видеокарта", "Graphics"), gpuW, t.md.tertiary)}
          {m.power.hasBattery && <KV k={L("Батарея", "Battery")} v={`${fmt(m.power.batteryPct, 0, "%")}${m.power.onAc ? L(" · от сети", " · on AC") : ""}`} />}
          <Typography sx={{ fontSize: 11.5, color: t.md.onSurfaceVariant, mt: 1 }}>
            {L(
              "Учитываются процессор и видеокарта. У дисков, вентиляторов и материнской платы нет датчиков мощности, поэтому реальное потребление от розетки выше.",
              "Counts the processor and graphics. Disks, fans and the motherboard have no power sensors, so the real draw from the wall is higher.",
            )}
          </Typography>
        </Box>
      );
    }
    default:
      return null;
  }
}

// ---------------------------------------------------------------- window

export default function Preview() {
  const [cfg] = useConfig();
  const t = useTheme();
  const m = useMetrics();
  const [kind, setKind] = useState<PreviewKind | null>(null);
  const [anchor, setAnchor] = useState({ x: 0, w: 0 });
  const [pinned, setPinned] = useState(false);
  const hovering = useRef(false);
  const pinnedRef = useRef(false);
  pinnedRef.current = pinned;
  const kindRef = useRef<PreviewKind | null>(null);
  kindRef.current = kind;
  const hideTimer = useRef<number>();
  const cancelHide = () => {
    window.clearTimeout(hideTimer.current);
    hideTimer.current = undefined;
  };
  const cardRef = useRef<HTMLDivElement>(null);

  const hideNow = () => {
    setKind(null);
    setPinned(false);
    invoke("hide_preview").catch(() => {});
  };
  const scheduleHide = () => {
    // Keep a pending hide: the Rust watchdog repeats `preview-leave` every ~240 ms while the cursor
    // is away, and restarting the 250 ms timer each time meant the card never closed.
    if (hideTimer.current) return;
    hideTimer.current = window.setTimeout(() => {
      hideTimer.current = undefined;
      if (hovering.current || pinnedRef.current) return;
      // A `mouseleave` also arrives when only the foreground window changes (the auto-hide hold
      // activates the taskbar) — ask where the real cursor is. If it really left, the Rust
      // watchdog keeps sending `preview-leave`, so the card still closes.
      invoke<boolean>("preview_cursor_inside")
        .then((inside) => {
          if (!inside && !hovering.current && !pinnedRef.current) hideNow();
        })
        .catch(() => hideNow());
    }, 250);
  };

  useEffect(() => {
    const a = listen<{ kind: PreviewKind; x: number; w: number }>("preview-show", (e) => {
      cancelHide();
      if (pinnedRef.current && e.payload.kind !== kindRef.current) return;
      setKind(e.payload.kind);
      setAnchor({ x: e.payload.x, w: e.payload.w });
    });
    const b = listen<string>("preview-leave", (e) => {
      // The Rust watchdog knows the real cursor position: trust it over a stale `hovering`.
      if (e.payload === "watchdog") hovering.current = false;
      if (!pinnedRef.current) scheduleHide();
    });
    const c = listen("preview-hide", hideNow);
    // Automation (screenshots, checks): show a card pinned, so the cursor watchdog does not close it.
    const f = listen<{ kind: PreviewKind; x: number; w: number }>("preview-pin", (e) => {
      cancelHide();
      setPinned(true);
      setKind(e.payload.kind);
      setAnchor({ x: e.payload.x, w: e.payload.w });
    });
    const d = listen<{ kind: PreviewKind; x: number; w: number }>("preview-toggle", (e) => {
      cancelHide();
      if (kindRef.current === e.payload.kind) return hideNow();
      setPinned(false);
      setKind(e.payload.kind);
      setAnchor({ x: e.payload.x, w: e.payload.w });
    });
    return () => {
      [a, b, c, d, f].forEach((p) => p.then((fn) => fn()));
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // No card → the window must be hidden: even fully transparent pixels of a WebView2 window
  // catch clicks (the user could not click the app behind an "invisible" card).
  useEffect(() => {
    if (!kind) invoke("hide_preview").catch(() => {});
  }, [kind]);

  // Measure and place next to the hovered zone; re-place when the card grows.
  useLayoutEffect(() => {
    const el = cardRef.current;
    if (!kind || !el) return;
    let first = true;
    const place = () => {
      const r = el.getBoundingClientRect();
      invoke("place_preview", { anchorX: anchor.x, anchorW: anchor.w, w: Math.ceil(r.width) + 24, h: Math.ceil(r.height) + 24, show: first }).catch(() => {});
      first = false;
    };
    const ro = new ResizeObserver(place);
    ro.observe(el);
    place();
    return () => ro.disconnect();
  }, [kind, anchor.x, anchor.w]);

  if (!kind) return null;
  return (
    <Box sx={{ p: "12px", display: "inline-block" }}>
      <Box
        ref={cardRef}
        onMouseEnter={() => {
          hovering.current = true;
          cancelHide();
        }}
        onMouseLeave={() => {
          hovering.current = false;
          if (!pinnedRef.current) scheduleHide();
        }}
        sx={{
          position: "relative",
          width: WIDTH[kind],
          p: 2,
          borderRadius: "12px",
          bgcolor: t.md.surfaceContainer,
          border: `1px solid ${alpha(t.md.outlineVariant, 0.7)}`,
          boxShadow: "0 8px 24px rgba(0,0,0,.32), 0 1px 3px rgba(0,0,0,.2)",
          color: t.md.onSurface,
          fontVariantNumeric: "tabular-nums",
          animation: "pv-in .14s ease-out",
          "@keyframes pv-in": { from: { opacity: 0, transform: "translateY(4px)" }, to: { opacity: 1, transform: "none" } },
        }}
      >
        <Box sx={{ position: "absolute", top: 8, right: 8, display: "flex", gap: 0.25 }}>
          <Tooltip title={kind === "time" || kind === "pomodoro" ? L("Открыть окно", "Open window") : L("Подробнее в системном мониторе", "Details in the System monitor")}>
            <IconButton size="small" sx={iconBtn(t)} onClick={() => invoke("open_window", kind === "time" || kind === "pomodoro" ? { name: "planner", by: kind === "pomodoro" ? "pomodoro" : "calendar" } : { name: "htop", by: kind === "monitor" ? "cpu" : kind })}>
              <OpenInNewRounded sx={{ fontSize: 16 }} />
            </IconButton>
          </Tooltip>
          <Tooltip title={pinned ? L("Открепить", "Unpin") : L("Закрепить", "Pin")}>
            <IconButton size="small" sx={{ ...iconBtn(t), color: pinned ? t.md.primary : t.md.onSurfaceVariant }} onClick={() => setPinned((p) => !p)}>
              {pinned ? <PushPinRounded sx={{ fontSize: 16 }} /> : <PushPinOutlined sx={{ fontSize: 16 }} />}
            </IconButton>
          </Tooltip>
        </Box>
        {kind === "time" ? (
          <TimeCard cfg={cfg} />
        ) : kind === "pomodoro" ? (
          <Box sx={{ pt: 3 }}>
            <PomodoroCard cfg={cfg} ring={132} />
          </Box>
        ) : kind === "monitor" ? (
          <MonitorCard cfg={cfg} m={m} />
        ) : (
          <SensorCard kind={kind} cfg={cfg} m={m} />
        )}
      </Box>
    </Box>
  );
}
