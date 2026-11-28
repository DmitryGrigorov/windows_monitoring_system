// Metric blocks used by overlay levels 3/4 and the settings live preview.

import { ReactNode } from "react";
import { Box, LinearProgress, Typography, useTheme } from "@mui/material";
import type { Metrics } from "../types";
import type { Config, MetricId } from "../config";
import type { History } from "../store";
import { AreaChart, CoreGrid, CoreLegend, CoreMeter, FrametimeGraph, LinesChart, PressureGraph, SegmentedBar } from "../components/charts";
import { fmt, gb, mbit, rate, uptime, bytes } from "../format";
import { alpha } from "../theme";
import { L, tb } from "../i18n";

export interface BlockCtx {
  m: Metrics;
  h: History;
  v: number;
  cfg: Config;
  dense: boolean; // level 3 (compact) vs level 4 (dashboard)
  onOpen?: (by: "cpu" | "memory") => void;
}

export function useTempColor(cfg: Config) {
  const t = useTheme();
  return (c: number | null | undefined) =>
    c == null ? t.md.onSurface : c >= cfg.thresholds.tempCrit ? t.md.bad : c >= cfg.thresholds.tempWarn ? t.md.warn : t.md.onSurface;
}

/** Label + big tabular value, MD3 "label-small / title" pairing. */
export function Stat({ label, value, unit, color, big, w }: { label?: string; value: ReactNode; unit?: string; color?: string; big?: boolean; w?: number }) {
  return (
    <Box sx={{ display: "flex", flexDirection: "column", minWidth: 0, flexShrink: 0 }}>
      {label && (
        <Typography component="span" sx={{ fontSize: "0.72em", letterSpacing: 0.4, color: "text.secondary", textTransform: "uppercase", lineHeight: 1.2, whiteSpace: "nowrap" }}>
          {label}
        </Typography>
      )}
      <Typography component="span" sx={{ fontSize: big ? "1.6em" : "1.05em", fontWeight: big ? 600 : 500, lineHeight: 1.15, color, fontVariantNumeric: "tabular-nums", whiteSpace: "nowrap", minWidth: `${w ?? 3}ch` }}>
        {value}
        {unit && <span style={{ fontSize: "0.7em", opacity: 0.75, marginLeft: 2 }}>{unit}</span>}
      </Typography>
    </Box>
  );
}

export function Section({ title, accent, right, children, onClick }: { title: string; accent: string; right?: ReactNode; children: ReactNode; onClick?: () => void }) {
  return (
    <Box data-click={onClick ? "1" : undefined} onClick={onClick} sx={{ display: "flex", flexDirection: "column", gap: 0.6, cursor: onClick ? "pointer" : undefined, minWidth: 0 }}>
      <Box sx={{ display: "flex", alignItems: "center", gap: 0.75 }}>
        <Box sx={{ width: 4, height: 12, borderRadius: 2, bgcolor: accent }} />
        <Typography component="span" sx={{ fontSize: "0.78em", fontWeight: 700, letterSpacing: 0.6, color: accent }}>
          {title}
        </Typography>
        <Box sx={{ flex: 1 }} />
        {right}
      </Box>
      {children}
    </Box>
  );
}

/** One line of stats. Never wraps: a wrapped value makes the card jump in height. */
function Row({ children, gap = 1.75 }: { children: ReactNode; gap?: number }) {
  return <Box sx={{ display: "flex", gap, flexWrap: "nowrap", alignItems: "flex-end", overflow: "hidden" }}>{children}</Box>;
}

function Progress({ value, color }: { value: number; color: string }) {
  const t = useTheme();
  return (
    <LinearProgress
      variant="determinate"
      value={Math.min(Math.max(value, 0), 100)}
      sx={{ height: 6, borderRadius: 3, bgcolor: alpha(t.md.onSurface, 0.1), "& .MuiLinearProgress-bar": { bgcolor: color, borderRadius: 3 } }}
    />
  );
}

export function FpsBlock({ m }: BlockCtx) {
  const t = useTheme();
  // Same layout with or without data, so the overlay never changes size when
  // a game starts / pauses presenting.
  const live = m.fps.available && m.fps.fps != null;
  const hint = !m.fps.available ? L("нужны права администратора", "needs administrator rights") : live ? m.fps.process : tb(m.fps.status);
  return (
    <Section title="FPS" accent={t.md.tertiary} right={<Typography sx={{ fontSize: "0.72em", color: "text.secondary", maxWidth: 170, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{hint}</Typography>}>
      <Row>
        <Stat value={fmt(live ? m.fps.fps : null)} big />
        <Stat label="avg" value={fmt(live ? m.fps.avgFps : null)} />
        <Stat label="1% low" value={fmt(live ? m.fps.low1 : null)} />
        <Stat label="ms" value={fmt(live ? m.fps.lastFrametimeMs : null, 1)} />
      </Row>
    </Section>
  );
}

export function FrametimeBlock({ h, v, cfg, dense }: BlockCtx) {
  const t = useTheme();
  return (
    <Section title="FRAMETIME" accent={t.md.tertiary}>
      <FrametimeGraph frames={h.frametimes} version={v} height={dense ? 40 : 64} stroke={cfg.layout.strokeWidth} stutterFactor={cfg.thresholds.stutterFactor} />
    </Section>
  );
}

export function CpuBlock({ m, h, cfg, dense, onOpen }: BlockCtx) {
  const t = useTheme();
  const tc = useTempColor(cfg);
  const c = m.cpu;
  return (
    <Section
      title="CPU"
      accent={t.md.primary}
      onClick={onOpen && (() => onOpen("cpu"))}
      right={!dense && <Typography sx={{ fontSize: "0.72em", color: "text.secondary", whiteSpace: "nowrap" }}>{c.name}</Typography>}
    >
      <Row>
        <Stat value={fmt(c.usage)} unit="%" big color={c.usage >= cfg.thresholds.loadWarn ? t.md.warn : undefined} />
        <Stat label={L("ГГц", "GHz")} value={c.freqMhz ? (c.freqMhz / 1000).toFixed(2) : "—"} />
        <Stat label="°C" value={fmt(c.tempC)} color={tc(c.tempC)} />
        <Stat label="W" value={fmt(c.powerW, 1)} />
      </Row>
      {!dense && (
        <Box sx={{ display: "flex", gap: 1.5, fontSize: "0.78em", color: "text.secondary", fontVariantNumeric: "tabular-nums", flexWrap: "wrap" }}>
          <span>
            Tasks <b style={{ color: t.md.onSurface }}>{c.processes}</b>, <b style={{ color: t.md.onSurface }}>{c.threads}</b> thr
          </span>
          <span>
            Load average <b style={{ color: t.md.onSurface }}>{c.loadAvg.map((l) => l.toFixed(2)).join(" ")}</b>
          </span>
          <span>
            Uptime <b style={{ color: t.md.onSurface }}>{uptime(c.uptimeSecs)}</b>
          </span>
        </Box>
      )}
      {cfg.cpu.coreBreakdown && <CoreMeter idx={null} load={c.totalBreakdown} breakdown height={6} />}
      <AreaChart data={h.cpu} color={t.md.primary} height={dense ? 24 : 40} stroke={cfg.layout.strokeWidth} />
    </Section>
  );
}

export function CoresBlock({ m, cfg }: BlockCtx) {
  const t = useTheme();
  const cores = m.cpu.breakdown.length
    ? m.cpu.breakdown
    : m.cpu.perCore.map((u) => ({ user: u, kernel: 0, io: 0, low: 0, total: u }));
  return (
    <Section title={`${L("ПОТОКИ CPU", "CPU THREADS")} · ${cores.length}`} accent={t.md.primary} right={cfg.cpu.coreBreakdown && <CoreLegend />}>
      <CoreGrid cores={cores} breakdown={cfg.cpu.coreBreakdown} />
    </Section>
  );
}

export function GpuBlock({ m, h, cfg, dense }: BlockCtx) {
  const t = useTheme();
  const tc = useTempColor(cfg);
  const g = m.gpu;
  if (!g) return null;
  return (
    <Section title="GPU" accent={t.md.secondary} right={!dense && <Typography sx={{ fontSize: "0.72em", color: "text.secondary", whiteSpace: "nowrap" }}>{g.name}</Typography>}>
      <Row gap={1.25}>
        <Stat value={fmt(g.usage)} unit="%" big w={3.5} />
        <Stat label={L("МГц", "MHz")} value={fmt(g.coreClockMhz)} w={4} />
        <Stat label="°C" value={fmt(g.tempC)} color={tc(g.tempC)} />
        {g.hotspotC != null && <Stat label="Hot" value={fmt(g.hotspotC)} color={tc(g.hotspotC)} />}
        <Stat label="W" value={fmt(g.powerW, 0)} />
        {(g.fanRpm != null || g.fanPct != null) && <Stat label={g.fanRpm != null ? "RPM" : "Fan %"} value={fmt(g.fanRpm ?? g.fanPct)} w={4} />}
      </Row>
      {!dense && <AreaChart data={h.gpu} color={t.md.secondary} height={40} stroke={cfg.layout.strokeWidth} />}
    </Section>
  );
}

export function VramBlock({ m }: BlockCtx) {
  const t = useTheme();
  const g = m.gpu;
  if (!g || !g.vramTotal) return null;
  const pct = (g.vramUsed / g.vramTotal) * 100;
  return (
    <Section title="VRAM" accent={t.md.secondary} right={<Typography sx={{ fontSize: "0.8em", fontVariantNumeric: "tabular-nums" }}>{gb(g.vramUsed)} / {gb(g.vramTotal, 0)} {L("ГБ", "GB")}</Typography>}>
      <Progress value={pct} color={pct > 90 ? t.md.bad : t.md.secondary} />
    </Section>
  );
}

export function RamBlock({ m, dense, onOpen }: BlockCtx) {
  const t = useTheme();
  const mem = m.memory;
  const segs = [
    { label: L("Приложения", "Apps"), value: mem.apps, color: t.md.primary, hint: `${gb(mem.apps)} ${L("ГБ", "GB")}` },
    { label: L("Сжатая", "Compressed"), value: mem.compressed, color: t.md.tertiary, hint: `${gb(mem.compressed, 2)} ${L("ГБ", "GB")}` },
    { label: L("Кэш / Standby", "Cache / Standby"), value: mem.cached, color: t.md.io, hint: `${gb(mem.cached)} ${L("ГБ", "GB")}` },
    { label: L("Свободно", "Free"), value: mem.free, color: alpha(t.md.onSurface, 0.18), hint: `${gb(mem.free)} ${L("ГБ", "GB")}` },
  ];
  return (
    <Section title="RAM" accent={t.md.primary} onClick={onOpen && (() => onOpen("memory"))}>
      <Row>
        <Stat value={gb(mem.inUse)} unit={`/ ${gb(mem.total, 0)} ${L("ГБ", "GB")}`} big />
        <Stat label={L("Доступно", "Available")} value={gb(mem.available)} unit={L("ГБ", "GB")} />
        {!dense && <Stat label="Swap" value={`${gb(mem.pagefileUsed)}/${gb(mem.pagefileTotal, 0)}`} unit={L("ГБ", "GB")} />}
        {!dense && <Stat label="Commit" value={`${gb(mem.commitUsed)}/${gb(mem.commitLimit, 0)}`} unit={L("ГБ", "GB")} />}
      </Row>
      <SegmentedBar segments={segs} total={mem.total} legend={!dense} />
    </Section>
  );
}

export function PressureBlock({ m, h }: BlockCtx) {
  const t = useTheme();
  const lvl = m.memory.pressureLevel;
  const label = lvl === "critical" ? L("Критическое", "Critical") : lvl === "warn" ? L("Повышенное", "Elevated") : L("Норма", "Normal");
  const c = lvl === "critical" ? t.md.bad : lvl === "warn" ? t.md.warn : t.md.good;
  return (
    <Section
      title={L("ДАВЛЕНИЕ ПАМЯТИ", "MEMORY PRESSURE")}
      accent={c}
      right={
        <Typography sx={{ fontSize: "0.74em", color: c, fontWeight: 600, fontVariantNumeric: "tabular-nums", whiteSpace: "nowrap" }}>
          {label} · <span style={{ display: "inline-block", minWidth: "3.5ch", textAlign: "right" }}>{m.memory.pressure.toFixed(0)}%</span> ·{" "}
          <span style={{ display: "inline-block", minWidth: "4ch", textAlign: "right" }}>{m.memory.hardFaultsPerSec.toFixed(0)}</span>&nbsp;pf/s
        </Typography>
      }
    >
      <PressureGraph values={h.pressure} levels={h.pressureLevel} height={44} />
    </Section>
  );
}

export function TempsBlock({ m, h, cfg }: BlockCtx) {
  const t = useTheme();
  const tc = useTempColor(cfg);
  const cpuT = m.cpu.tempC;
  const gpuT = m.gpu?.tempC ?? null;
  const T = ({ k, v, dot }: { k: string; v: number | null; dot: string }) => (
    <span style={{ display: "inline-flex", alignItems: "baseline", gap: 4 }}>
      <span style={{ color: dot }}>●</span>
      <span style={{ color: "inherit", opacity: 0.8 }}>{k}</span>
      <span style={{ color: tc(v), fontWeight: 600, minWidth: "4ch", textAlign: "right", display: "inline-block" }}>{v == null ? "—" : `${v.toFixed(0)}°C`}</span>
    </span>
  );
  return (
    <Section
      title={L("ТЕМПЕРАТУРЫ", "TEMPERATURES")}
      accent={t.md.warn}
      right={
        <Box sx={{ display: "flex", gap: 1.25, fontSize: "0.8em", fontVariantNumeric: "tabular-nums" }}>
          <T k="CPU" v={cpuT} dot={t.md.primary} />
          <T k="GPU" v={gpuT} dot={t.md.secondary} />
        </Box>
      }
    >
      <LinesChart
        series={[
          { data: h.cpuTemp, color: t.md.primary },
          { data: h.gpuTemp, color: t.md.secondary },
        ]}
        guides={[
          { value: cfg.thresholds.tempWarn, color: t.md.warn },
          { value: cfg.thresholds.tempCrit, color: t.md.bad },
        ]}
        stroke={cfg.layout.strokeWidth}
        height={48}
      />
      {cpuT == null && (
        <Typography sx={{ fontSize: "0.72em", color: "text.secondary" }}>
          {L("Температура CPU: включите общую память в AIDA64 или запустите LibreHardwareMonitor", "CPU temperature: enable shared memory in AIDA64 or run LibreHardwareMonitor")}
        </Typography>
      )}
    </Section>
  );
}

export function DiskBlock({ m, h, cfg }: BlockCtx) {
  const t = useTheme();
  const tc = useTempColor(cfg);
  const max = Math.max(...h.diskR, ...h.diskW, 1024 * 1024);
  return (
    <Section title={L("ДИСКИ", "DISKS")} accent={t.md.io}>
      <Row>
        <Stat label={L("Чтение", "Read")} value={rate(m.disk.readBps)} />
        <Stat label={L("Запись", "Write")} value={rate(m.disk.writeBps)} />
        {m.disk.tempC != null && <Stat label="NVMe °C" value={fmt(m.disk.tempC)} color={tc(m.disk.tempC)} />}
      </Row>
      <Box sx={{ position: "relative", height: 28 }}>
        <Box sx={{ position: "absolute", inset: 0 }}>
          <AreaChart data={h.diskR} max={max} color={t.md.io} height={28} stroke={cfg.layout.strokeWidth} />
        </Box>
        <Box sx={{ position: "absolute", inset: 0 }}>
          <AreaChart data={h.diskW} max={max} color={t.md.tertiary} height={28} stroke={cfg.layout.strokeWidth} fill={false} />
        </Box>
      </Box>
    </Section>
  );
}

export function NetBlock({ m, h, cfg }: BlockCtx) {
  const t = useTheme();
  const max = Math.max(...h.rx, ...h.tx, 128 * 1024);
  return (
    <Section title={L("СЕТЬ", "NETWORK")} accent={t.md.low}>
      <Row>
        <Stat label={L("↓ Приём", "↓ Down")} value={mbit(m.net.rxBps)} unit={L("Мбит/с", "Mbit/s")} />
        <Stat label={L("↑ Отправка", "↑ Up")} value={mbit(m.net.txBps)} unit={L("Мбит/с", "Mbit/s")} />
      </Row>
      <Box sx={{ position: "relative", height: 28 }}>
        <Box sx={{ position: "absolute", inset: 0 }}>
          <AreaChart data={h.rx} max={max} color={t.md.low} height={28} stroke={cfg.layout.strokeWidth} />
        </Box>
        <Box sx={{ position: "absolute", inset: 0 }}>
          <AreaChart data={h.tx} max={max} color={t.md.good} height={28} stroke={cfg.layout.strokeWidth} fill={false} />
        </Box>
      </Box>
    </Section>
  );
}

export function PowerBlock({ m }: BlockCtx) {
  const t = useTheme();
  const p = m.power;
  if (!p.hasBattery && p.systemW == null) return null;
  return (
    <Section title={L("ПИТАНИЕ", "POWER")} accent={t.md.good}>
      <Row>
        {p.systemW != null && <Stat label="CPU+GPU" value={fmt(p.systemW, 0)} unit="W" />}
        {p.hasBattery && <Stat label={L("Батарея", "Battery")} value={fmt(p.batteryPct)} unit="%" />}
        {p.hasBattery && <Stat label={p.onAc ? L("Заряд", "Charging") : L("Разряд", "Discharging")} value={fmt(p.batteryW, 1)} unit="W" />}
      </Row>
    </Section>
  );
}

export const BLOCKS: Record<MetricId, (c: BlockCtx) => ReactNode> = {
  fps: FpsBlock,
  frametime: FrametimeBlock,
  cpu: CpuBlock,
  cores: CoresBlock,
  gpu: GpuBlock,
  vram: VramBlock,
  power: PowerBlock,
  ram: RamBlock,
  pressure: PressureBlock,
  temps: TempsBlock,
  disk: DiskBlock,
  net: NetBlock,
};

export { bytes };
