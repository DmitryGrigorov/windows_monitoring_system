// "System monitor" window (label `htop`): one place for everything the capsule cards hint at.
// Like Task Manager: a rail with live resources on the left, the chosen resource in detail on the
// right, and the process manager (htop) as its own section. A card opens *its* section:
// `open_window {name: "htop", by: "cpu" | "gpu" | "ram" | "net" | "disk" | "power" | "processes"}`.

import { useEffect, useState, type ReactNode } from "react";
import { Box, Button, Typography, useTheme } from "@mui/material";
import ListAltRounded from "@mui/icons-material/ListAltRounded";
import AdminPanelSettingsRounded from "@mui/icons-material/AdminPanelSettingsRounded";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { updateConfig, useConfig, useHistory, useMetrics } from "../store";
import type { Config } from "../config";
import type { Metrics } from "../types";
import { alpha } from "../theme";
import { fmt, gb, rate, uptime, fanText } from "../format";
import { L } from "../i18n";
import { AreaChart, CoreGrid, CoreLegend, FrametimeGraph, LinesChart, PressureGraph, SegmentedBar } from "../components/charts";
import { Bar, Legend, shortHw, tempCol, TopProcs } from "../preview/Preview";
import Htop from "../htop/Htop";

type Tab = "cpu" | "gpu" | "ram" | "net" | "disk" | "power" | "processes";
const TABS: Tab[] = ["cpu", "gpu", "ram", "net", "disk", "power", "processes"];

const temp = (c: number | null | undefined) => (c != null && c > 1 ? `${Math.round(c)}°C` : "—");

// ---------------------------------------------------------------- building blocks

function Panel({ title, action, children, sx }: { title?: string; action?: ReactNode; children: ReactNode; sx?: object }) {
  const t = useTheme();
  return (
    <Box sx={{ p: 2, borderRadius: "12px", bgcolor: t.md.surfaceContainerLow, border: `1px solid ${t.md.outlineVariant}`, minWidth: 0, ...sx }}>
      {title && (
        <Box sx={{ display: "flex", alignItems: "center", mb: 1.25, minHeight: 28 }}>
          <Typography sx={{ flex: 1, fontSize: 13, fontWeight: 600, color: t.md.onSurfaceVariant }}>{title}</Typography>
          {action}
        </Box>
      )}
      {children}
    </Box>
  );
}

/** Label over a value; the grid of these replaces a wall of "key: value" lines. */
function Stat({ label, value, color }: { label: string; value: ReactNode; color?: string }) {
  const t = useTheme();
  return (
    <Box sx={{ minWidth: 0 }}>
      <Typography noWrap sx={{ fontSize: 12, color: t.md.onSurfaceVariant }}>
        {label}
      </Typography>
      <Typography noWrap sx={{ fontSize: 18, fontWeight: 500, color, fontVariantNumeric: "tabular-nums" }}>
        {value}
      </Typography>
    </Box>
  );
}

function Stats({ children }: { children: ReactNode }) {
  return <Box sx={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(150px, 1fr))", columnGap: 2, rowGap: 1.5 }}>{children}</Box>;
}

function Header({ title, hw, value, unit, sub, subColor }: { title: string; hw?: string; value: string; unit?: string; sub?: string; subColor?: string }) {
  const t = useTheme();
  return (
    <Box sx={{ display: "flex", alignItems: "flex-end", gap: 2, mb: 2 }}>
      <Box sx={{ flex: 1, minWidth: 0 }}>
        <Typography sx={{ fontSize: 24, fontWeight: 500, lineHeight: 1.2 }}>{title}</Typography>
        {hw && (
          <Typography noWrap sx={{ fontSize: 13, color: t.md.onSurfaceVariant }}>
            {hw}
          </Typography>
        )}
      </Box>
      <Box sx={{ textAlign: "right" }}>
        <Box sx={{ display: "flex", alignItems: "baseline", justifyContent: "flex-end", gap: 0.5 }}>
          <Typography sx={{ fontSize: 40, fontWeight: 400, lineHeight: 1, letterSpacing: -0.5, fontVariantNumeric: "tabular-nums" }}>{value}</Typography>
          {unit && <Typography sx={{ fontSize: 18, color: t.md.onSurfaceVariant }}>{unit}</Typography>}
        </Box>
        {sub && <Typography sx={{ fontSize: 13, color: subColor ?? t.md.onSurfaceVariant }}>{sub}</Typography>}
      </Box>
    </Box>
  );
}

/** Chart with a caption and a 0…max scale hint, so a graph is never an unlabelled squiggle. */
function Chart({ caption, scale, children }: { caption: string; scale?: string; children: ReactNode }) {
  const t = useTheme();
  return (
    <Box>
      <Box sx={{ display: "flex", justifyContent: "space-between", fontSize: 12, color: t.md.onSurfaceVariant, mb: 0.5 }}>
        <span>{caption}</span>
        {scale && <span>{scale}</span>}
      </Box>
      <Box sx={{ borderRadius: "8px", overflow: "hidden", bgcolor: alpha(t.md.onSurface, 0.04), border: `1px solid ${alpha(t.md.outlineVariant, 0.6)}` }}>{children}</Box>
    </Box>
  );
}

function AllProcesses({ sort, go }: { sort: string; go: (t: Tab) => void }) {
  return (
    <Button
      size="small"
      startIcon={<ListAltRounded />}
      onClick={() => {
        updateConfig((c) => (c.htop.sort = { key: sort, dir: "desc" }));
        go("processes");
      }}
    >
      {L("Все процессы", "All processes")}
    </Button>
  );
}

/** "Who uses it" list with an action in the corner (TopProcs brings its own title). */
function ProcPanel({ by, action, sx }: { by: "cpu" | "memory" | "net"; action: ReactNode; sx?: object }) {
  return (
    <Panel sx={{ position: "relative", ...sx }}>
      <Box sx={{ position: "absolute", top: 10, right: 12 }}>{action}</Box>
      <Box sx={{ mt: -1.75 }}>
        <TopProcs by={by} limit={8} />
      </Box>
    </Panel>
  );
}

// ---------------------------------------------------------------- pages

type PageProps = { cfg: Config; m: Metrics; go: (t: Tab) => void };
const TWO_MIN = () => L("за 2 минуты", "last 2 minutes");

function CpuPage({ cfg, m, go }: PageProps) {
  const t = useTheme();
  const { h } = useHistory();
  const b = m.cpu.totalBreakdown;
  return (
    <>
      <Header title={L("Процессор", "Processor")} hw={m.cpu.name} value={`${Math.round(m.cpu.usage)}`} unit="%" sub={temp(m.cpu.tempC)} subColor={tempCol(cfg, t, m.cpu.tempC)} />
      <Box sx={{ display: "grid", gridTemplateColumns: "minmax(0, 1.5fr) minmax(0, 1fr)", gap: 2 }}>
        <Panel>
          <Chart caption={`${L("Загрузка", "Load")}, ${TWO_MIN()}`} scale="0–100%">
            <AreaChart data={h.cpu} color={t.md.primary} height={150} />
          </Chart>
          {(m.cpu.tempC != null || m.sensors.lhm) && (
            <Box sx={{ mt: 2 }}>
              <Chart caption={`${L("Температура", "Temperature")}, ${TWO_MIN()}`} scale="20–100°C">
                <LinesChart series={[{ data: h.cpuTemp, color: t.md.warn }]} min={20} max={100} height={70} guides={[{ value: cfg.thresholds.tempWarn, color: t.md.warn }, { value: cfg.thresholds.tempCrit, color: t.md.bad }]} />
              </Chart>
            </Box>
          )}
        </Panel>
        <Panel title={L("Сейчас", "Now")}>
          <Stats>
            <Stat label={L("Частота", "Clock")} value={fmt(m.cpu.freqMhz != null ? m.cpu.freqMhz / 1000 : null, 2, L(" ГГц", " GHz"))} />
            {(m.cpu.powerW != null || m.sensors.lhm) && <Stat label={L("Мощность", "Power")} value={fmt(m.cpu.powerW, 0, L(" Вт", " W"))} />}
            <Stat label={L("Процессы", "Processes")} value={m.cpu.processes} />
            <Stat label={L("Потоки", "Threads")} value={m.cpu.threads} />
            <Stat label={L("Средняя нагрузка", "Load average")} value={m.cpu.loadAvg.map((x) => x.toFixed(1)).join(" / ")} />
            <Stat label={L("Время работы", "Uptime")} value={uptime(m.cpu.uptimeSecs)} />
          </Stats>
          <Legend
            items={[
              [t.md.user, L("программы", "user"), `${Math.round(b.user)}%`],
              [t.md.kernel, L("ядро ОС", "kernel"), `${Math.round(b.kernel)}%`],
              [t.md.io, "IO / DPC", `${Math.round(b.io)}%`],
              [t.md.low, L("фоновые", "low"), `${Math.round(b.low)}%`],
            ]}
          />
        </Panel>
        <Panel title={L(`Логические ядра · ${m.cpu.breakdown.length}`, `Logical cores · ${m.cpu.breakdown.length}`)} action={<CoreLegend />}>
          <CoreGrid cores={m.cpu.breakdown} breakdown={cfg.cpu.coreBreakdown} columns={m.cpu.breakdown.length > 16 ? 4 : 2} height={8} />
        </Panel>
        <ProcPanel by="cpu" action={<AllProcesses sort="cpu" go={go} />} />
      </Box>
    </>
  );
}

function GpuPage({ cfg, m }: PageProps) {
  const t = useTheme();
  const { h, version } = useHistory();
  const g = m.gpu;
  if (!g) return <Header title={L("Видеокарта", "Graphics")} value="—" sub={L("Видеокарта не найдена", "No GPU found")} />;
  const vr = g.vramTotal > 0 ? (g.vramUsed / g.vramTotal) * 100 : 0;
  return (
    <>
      <Header title={L("Видеокарта", "Graphics")} hw={g.name} value={`${Math.round(g.usage)}`} unit="%" sub={temp(g.tempC)} subColor={tempCol(cfg, t, g.tempC)} />
      <Box sx={{ display: "grid", gridTemplateColumns: "minmax(0, 1.5fr) minmax(0, 1fr)", gap: 2 }}>
        <Panel>
          <Chart caption={`${L("Загрузка", "Load")}, ${TWO_MIN()}`} scale="0–100%">
            <AreaChart data={h.gpu} color={t.md.tertiary} height={150} />
          </Chart>
          <Box sx={{ mt: 2 }}>
            <Chart caption={`${L("Температура", "Temperature")}, ${TWO_MIN()}`} scale="20–100°C">
              <LinesChart series={[{ data: h.gpuTemp, color: t.md.warn }]} min={20} max={100} height={70} guides={[{ value: cfg.thresholds.tempWarn, color: t.md.warn }, { value: cfg.thresholds.tempCrit, color: t.md.bad }]} />
            </Chart>
          </Box>
        </Panel>
        <Box sx={{ display: "flex", flexDirection: "column", gap: 2, minWidth: 0 }}>
          <Panel title={L("Видеопамять", "Video memory")}>
            <Box sx={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", mb: 0.75 }}>
              <Typography sx={{ fontSize: 18, fontWeight: 500 }}>
                {gb(g.vramUsed)} / {gb(g.vramTotal)} {L("ГБ", "GB")}
              </Typography>
              <Typography sx={{ fontSize: 13, color: t.md.onSurfaceVariant }}>{Math.round(vr)}%</Typography>
            </Box>
            <Bar value={vr} color={t.md.tertiary} />
          </Panel>
          <Panel title={L("Сейчас", "Now")}>
            <Stats>
              <Stat label={L("Горячая точка", "Hot spot")} value={fmt(g.hotspotC, 0, "°C")} color={tempCol(cfg, t, g.hotspotC)} />
              <Stat label={L("Вентилятор", "Fan")} value={fanText(g.fanRpm, g.fanPct)} />
              <Stat label={L("Мощность", "Power")} value={`${fmt(g.powerW, 0)} / ${fmt(g.powerLimitW, 0, L(" Вт", " W"))}`} />
              <Stat label={L("Частота ядра", "Core clock")} value={fmt(g.coreClockMhz, 0, L(" МГц", " MHz"))} />
              <Stat label={L("Частота памяти", "Memory clock")} value={fmt(g.memClockMhz, 0, L(" МГц", " MHz"))} />
            </Stats>
          </Panel>
        </Box>
        <Panel title={L("Игра: FPS и время кадра", "Game: FPS and frametime")} sx={{ gridColumn: "1 / -1" }}>
          {m.fps.fps != null ? (
            <>
              <Stats>
                <Stat label="FPS" value={fmt(m.fps.fps, 0)} />
                <Stat label={L("Средний", "Average")} value={fmt(m.fps.avgFps, 0)} />
                <Stat label="1% low" value={fmt(m.fps.low1, 0)} />
                <Stat label={L("Время кадра", "Frametime")} value={fmt(m.fps.lastFrametimeMs, 1, L(" мс", " ms"))} />
                <Stat label={L("Процесс", "Process")} value={m.fps.process ?? "—"} />
              </Stats>
              <Box sx={{ mt: 1.5 }}>
                <FrametimeGraph frames={h.frametimes} height={80} stutterFactor={cfg.thresholds.stutterFactor} version={version} />
              </Box>
            </>
          ) : (
            <Typography sx={{ fontSize: 13, color: t.md.onSurfaceVariant }}>
              {m.sensors.elevated
                ? L("Сейчас ни одно приложение не выводит кадры через DirectX.", "No app is presenting DirectX frames right now.")
                : L("Счётчик кадров доступен только при запуске от администратора (или через RivaTuner + AIDA64).", "The frame counter needs administrator rights (or RivaTuner + AIDA64).")}
            </Typography>
          )}
        </Panel>
      </Box>
    </>
  );
}

function RamPage({ m, go }: PageProps) {
  const t = useTheme();
  const { h } = useHistory();
  const mem = m.memory;
  const lvl = mem.pressureLevel;
  const col = lvl === "critical" ? t.md.bad : lvl === "warn" ? t.md.warn : t.md.good;
  const G = L("ГБ", "GB");
  const segs = [
    { label: L("Приложения", "Apps"), value: mem.apps, color: t.md.primary, hint: `${gb(mem.apps)} ${G}` },
    { label: L("Сжатая", "Compressed"), value: mem.compressed, color: t.md.tertiary, hint: mem.compressed > 0 ? `${gb(mem.compressed, 2)} ${G}` : L("— (нужны права администратора)", "— (needs administrator rights)") },
    { label: L("Кэш", "Cache"), value: mem.cached, color: t.md.io, hint: `${gb(mem.cached)} ${G}` },
    { label: L("Свободно", "Free"), value: mem.free, color: alpha(t.md.onSurface, 0.18), hint: `${gb(mem.free)} ${G}` },
  ];
  return (
    <>
      <Header
        title={L("Память", "Memory")}
        value={gb(mem.inUse)}
        unit={`/ ${gb(mem.total, 0)} ${G}`}
        sub={lvl === "critical" ? L("Давление высокое — памяти не хватает", "High pressure — short of memory") : lvl === "warn" ? L("Давление растёт", "Pressure rising") : L("Давление в норме", "Pressure normal")}
        subColor={col}
      />
      <Box sx={{ display: "grid", gridTemplateColumns: "minmax(0, 1.5fr) minmax(0, 1fr)", gap: 2 }}>
        <Panel title={L("Из чего состоит", "Composition")} sx={{ gridColumn: "1 / -1" }}>
          <SegmentedBar segments={segs} total={mem.total} height={14} />
          <Legend items={segs.map((s) => [s.color, s.label, s.hint] as [string, string, string])} />
        </Panel>
        <Panel>
          <Chart caption={`${L("Давление памяти", "Memory pressure")}, ${TWO_MIN()}`} scale="0–100%">
            <PressureGraph values={h.pressure} levels={h.pressureLevel} height={130} />
          </Chart>
          <Typography sx={{ fontSize: 12, color: t.md.onSurfaceVariant, mt: 1 }}>
            {L(
              "Давление — насколько системе тесно: растёт, когда мало доступной памяти, много сжатой или идёт обмен с диском. Занятая кэшем память давлением не считается.",
              "Pressure shows how cramped the system is: it rises when little memory is available, much is compressed or the disk is paged. Memory used by the cache does not count.",
            )}
          </Typography>
        </Panel>
        <Panel title={L("Сейчас", "Now")}>
          <Stats>
            <Stat label={L("Доступно", "Available")} value={`${gb(mem.available)} ${G}`} />
            <Stat label={L("Выделено", "Committed")} value={`${gb(mem.commitUsed)} / ${gb(mem.commitLimit, 0)} ${G}`} />
            <Stat label={L("Файл подкачки", "Page file")} value={`${gb(mem.pagefileUsed)} / ${gb(mem.pagefileTotal, 0)} ${G}`} />
            <Stat label={L("Ошибки страниц", "Hard faults")} value={`${Math.round(mem.hardFaultsPerSec)}${L("/с", "/s")}`} />
            <Stat label={L("Резерв (standby)", "Standby")} value={`${gb(mem.standby)} ${G}`} />
            <Stat label={L("Изменённая", "Modified")} value={`${gb(mem.modified, 2)} ${G}`} />
          </Stats>
        </Panel>
        <ProcPanel by="memory" action={<AllProcesses sort="mem" go={go} />} sx={{ gridColumn: "1 / -1" }} />
      </Box>
    </>
  );
}

function RatesPage({ title, a, b, ha, hb, top, extra }: { title: string; a: [string, number]; b: [string, number]; ha: number[]; hb: number[]; top?: ReactNode; extra?: ReactNode }) {
  const t = useTheme();
  const max = Math.max(1024, ...ha, ...hb);
  return (
    <>
      <Box sx={{ display: "flex", alignItems: "flex-end", gap: 4, mb: 2 }}>
        <Typography sx={{ flex: 1, fontSize: 24, fontWeight: 500 }}>{title}</Typography>
        {[
          [a, t.md.primary],
          [b, t.md.tertiary],
        ].map(([[label, v], c]) => (
          <Box key={label as string} sx={{ textAlign: "right" }}>
            <Typography sx={{ fontSize: 13, fontWeight: 600, color: c as string }}>{label as string}</Typography>
            <Typography sx={{ fontSize: 28, lineHeight: 1.1, minWidth: "9ch", fontVariantNumeric: "tabular-nums" }}>{rate(v as number)}</Typography>
          </Box>
        ))}
      </Box>
      <Box sx={{ display: "flex", flexDirection: "column", gap: 2 }}>
        <Panel>
          <Chart caption={TWO_MIN()} scale={L(`пик ${rate(max)}`, `peak ${rate(max)}`)}>
            <LinesChart series={[{ data: ha.map((v) => (v / max) * 100), color: t.md.primary }, { data: hb.map((v) => (v / max) * 100), color: t.md.tertiary }]} min={0} max={100} height={170} />
          </Chart>
          <Legend items={[[t.md.primary, a[0], ""], [t.md.tertiary, b[0], ""]]} />
        </Panel>
        {extra}
        {top}
      </Box>
    </>
  );
}

function NetPage({ m, go }: PageProps) {
  const { h } = useHistory();
  return (
    <RatesPage
      title={L("Сеть", "Network")}
      a={[`↓ ${L("Загрузка", "Download")}`, m.net.rxBps]}
      b={[`↑ ${L("Отдача", "Upload")}`, m.net.txBps]}
      ha={h.rx}
      hb={h.tx}
      top={
        <ProcPanel
          by="net"
          action={
            m.sensors.elevated ? (
              <AllProcesses sort="net" go={go} />
            ) : (
              <Button size="small" startIcon={<AdminPanelSettingsRounded />} onClick={() => invoke("relaunch_as_admin").catch(() => {})}>
                {L("Перезапустить от администратора", "Restart as administrator")}
              </Button>
            )
          }
        />
      }
    />
  );
}

function DiskPage({ cfg, m, go }: PageProps) {
  const t = useTheme();
  const { h } = useHistory();
  return (
    <RatesPage
      title={L("Диск", "Disk")}
      a={[L("Чтение", "Read"), m.disk.readBps]}
      b={[L("Запись", "Write"), m.disk.writeBps]}
      ha={h.diskR}
      hb={h.diskW}
      extra={
        <Panel title={L("Сейчас", "Now")} action={<AllProcesses sort="disk" go={go} />}>
          <Stats>
            <Stat label={L("Температура NVMe", "NVMe temperature")} value={fmt(m.disk.tempC, 0, "°C")} color={tempCol(cfg, t, m.disk.tempC)} />
            <Stat label={L("Ошибки страниц (обмен с диском)", "Hard faults (paging)")} value={`${Math.round(m.memory.hardFaultsPerSec)}${L("/с", "/s")}`} />
          </Stats>
        </Panel>
      }
    />
  );
}

function PowerPage({ m }: PageProps) {
  const t = useTheme();
  const { h } = useHistory();
  const W = L(" Вт", " W");
  const cpuW = m.cpu.powerW;
  const gpuW = m.gpu?.powerW ?? null;
  const total = m.power.systemW ?? m.power.batteryW;
  const hist = h.power.map((v) => v ?? 0);
  const peak = Math.max(1, ...hist);
  const known = hist.filter((v) => v > 0);
  const avg = known.length ? known.reduce((a, b) => a + b, 0) / known.length : null;
  const part = (label: string, w: number | null, color: string) => (
    <Box sx={{ mb: 1.25 }}>
      <Box sx={{ display: "flex", justifyContent: "space-between", fontSize: 13, mb: 0.5 }}>
        <span>{label}</span>
        <span style={{ fontWeight: 500 }}>{fmt(w, 0, W)}</span>
      </Box>
      <Bar value={total && w ? (w / total) * 100 : 0} color={color} />
    </Box>
  );
  return (
    <>
      <Header
        title={L("Потребление", "Power")}
        value={total != null ? `${Math.round(total)}` : "—"}
        unit={L("Вт", "W")}
        sub={m.power.systemW != null ? L("Процессор + видеокарта", "Processor + graphics") : m.power.batteryW != null ? L("Разряд батареи", "Battery discharge") : L("Датчики мощности недоступны", "Power sensors unavailable")}
      />
      <Box sx={{ display: "grid", gridTemplateColumns: "minmax(0, 1.5fr) minmax(0, 1fr)", gap: 2 }}>
        <Panel>
          <Chart caption={TWO_MIN()} scale={L(`0–${Math.round(peak * 1.15)} Вт`, `0–${Math.round(peak * 1.15)} W`)}>
            <AreaChart data={hist} color={t.md.warn} height={170} max={peak * 1.15} />
          </Chart>
        </Panel>
        <Panel title={L("Кто потребляет", "Where it goes")}>
          {part(L("Процессор", "Processor"), cpuW, t.md.primary)}
          {m.gpu && part(L("Видеокарта", "Graphics"), gpuW, t.md.tertiary)}
          <Box sx={{ mt: 2 }}>
            <Stats>
              <Stat label={L("В среднем", "Average")} value={fmt(avg, 0, W)} />
              <Stat label={L("Пик", "Peak")} value={fmt(known.length ? peak : null, 0, W)} />
              {m.gpu?.powerLimitW != null && <Stat label={L("Лимит видеокарты", "Graphics limit")} value={fmt(m.gpu.powerLimitW, 0, W)} />}
              {m.power.hasBattery && <Stat label={L("Батарея", "Battery")} value={`${fmt(m.power.batteryPct, 0, "%")}${m.power.onAc ? L(" · сеть", " · AC") : ""}`} />}
            </Stats>
          </Box>
        </Panel>
        <Panel sx={{ gridColumn: "1 / -1" }}>
          <Typography sx={{ fontSize: 13, color: t.md.onSurfaceVariant }}>
            {L(
              "Считаются процессор и видеокарта — у них есть датчики мощности. У дисков, вентиляторов, памяти и материнской платы таких датчиков нет, поэтому реальное потребление от розетки выше (обычно на 40–80 Вт у настольного ПК, плюс потери блока питания). Мощность процессора берётся из LibreHardwareMonitor или AIDA64.",
              "The processor and graphics are counted — they have power sensors. Disks, fans, memory and the motherboard have none, so the real draw from the wall is higher (typically by 40–80 W on a desktop, plus PSU losses). Processor power comes from LibreHardwareMonitor or AIDA64.",
            )}
          </Typography>
        </Panel>
      </Box>
    </>
  );
}

// ---------------------------------------------------------------- rail

function RailItem({ active, onClick, title, value, data, color, max = 100 }: { active: boolean; onClick: () => void; title: string; value: string; data?: number[]; color?: string; max?: number }) {
  const t = useTheme();
  return (
    <Box
      component="button"
      onClick={onClick}
      sx={{
        all: "unset",
        boxSizing: "border-box",
        cursor: "pointer",
        display: "flex",
        alignItems: "center",
        gap: 1.25,
        width: "100%",
        px: 1.5,
        py: 1,
        borderRadius: "10px",
        bgcolor: active ? t.md.secondaryContainer : "transparent",
        color: active ? t.md.onSecondaryContainer : t.md.onSurface,
        "&:hover": { bgcolor: active ? t.md.secondaryContainer : alpha(t.md.onSurface, 0.06) },
        "&:focus-visible": { outline: `2px solid ${t.md.primary}`, outlineOffset: -2 },
      }}
    >
      <Box sx={{ flex: 1, minWidth: 0 }}>
        <Typography noWrap sx={{ fontSize: 14, fontWeight: 600 }}>
          {title}
        </Typography>
        <Typography noWrap sx={{ fontSize: 12.5, opacity: 0.8, fontVariantNumeric: "tabular-nums" }}>
          {value}
        </Typography>
      </Box>
      {data && color && (
        <Box sx={{ width: 64, flexShrink: 0 }}>
          <AreaChart data={data} color={color} height={28} max={max} points={60} />
        </Box>
      )}
    </Box>
  );
}

// ---------------------------------------------------------------- window

export default function Monitor() {
  const t = useTheme();
  const [cfg, loaded] = useConfig();
  const m = useMetrics();
  const { h } = useHistory();
  const [tab, setTab] = useState<Tab>(() => {
    const q = new URLSearchParams(location.search).get("tab") as Tab | null;
    return q && TABS.includes(q) ? q : "processes";
  });
  useEffect(() => {
    const un = listen<string>("monitor-tab", (e) => TABS.includes(e.payload as Tab) && setTab(e.payload as Tab));
    return () => {
      un.then((f) => f());
    };
  }, []);
  if (!loaded) return null;

  const g = m?.gpu;
  const total = m ? m.power.systemW ?? m.power.batteryW : null;
  const netMax = Math.max(1024, ...h.rx, ...h.tx);
  const diskMax = Math.max(1024, ...h.diskR, ...h.diskW);
  const powerHist = h.power.map((v) => v ?? 0);
  const props = m ? { cfg, m, go: setTab } : null;

  return (
    <Box sx={{ height: "100vh", display: "flex", bgcolor: t.md.surface, color: t.md.onSurface }}>
      <Box sx={{ width: 232, flexShrink: 0, p: 1, display: "flex", flexDirection: "column", gap: 0.25, borderRight: `1px solid ${t.md.outlineVariant}`, bgcolor: t.md.surfaceContainerLow, overflowY: "auto" }}>
        <RailItem active={tab === "cpu"} onClick={() => setTab("cpu")} title={L("Процессор", "Processor")} value={m ? (m.cpu.tempC != null || m.sensors.lhm ? `${Math.round(m.cpu.usage)}% · ${temp(m.cpu.tempC)}` : `${Math.round(m.cpu.usage)}%`) : "—"} data={h.cpu} color={t.md.primary} />
        {(!m || g) && <RailItem active={tab === "gpu"} onClick={() => setTab("gpu")} title={L("Видеокарта", "Graphics")} value={g ? `${Math.round(g.usage)}% · ${temp(g.tempC)}` : "—"} data={h.gpu} color={t.md.tertiary} />}
        <RailItem active={tab === "ram"} onClick={() => setTab("ram")} title={L("Память", "Memory")} value={m ? `${gb(m.memory.inUse)} / ${gb(m.memory.total, 0)} ${L("ГБ", "GB")}` : "—"} data={h.pressure} color={t.md.good} />
        <RailItem active={tab === "net"} onClick={() => setTab("net")} title={L("Сеть", "Network")} value={m ? `↓ ${rate(m.net.rxBps)}` : "—"} data={h.rx} color={t.md.primary} max={netMax} />
        <RailItem active={tab === "disk"} onClick={() => setTab("disk")} title={L("Диск", "Disk")} value={m ? `${rate(m.disk.readBps + m.disk.writeBps)}` : "—"} data={h.diskW.map((v, i) => v + (h.diskR[i] ?? 0))} color={t.md.io} max={diskMax} />
        {/* No power sensors (no AIDA64 / LibreHardwareMonitor, no battery): nothing to show — hidden unless already open. */}
        {(total != null || m?.sensors.lhm || tab === "power") && (
          <RailItem active={tab === "power"} onClick={() => setTab("power")} title={L("Потребление", "Power")} value={total != null ? `${Math.round(total)} ${L("Вт", "W")}` : "—"} data={powerHist} color={t.md.warn} max={Math.max(1, ...powerHist) * 1.15} />
        )}
        <Box sx={{ height: "1px", bgcolor: t.md.outlineVariant, my: 0.75, mx: 1 }} />
        <RailItem active={tab === "processes"} onClick={() => setTab("processes")} title={L("Процессы", "Processes")} value={m ? L(`${m.cpu.processes} процессов`, `${m.cpu.processes} processes`) : "—"} />
        {m && (
          <Typography sx={{ mt: "auto", px: 1.5, py: 1, fontSize: 11.5, color: t.md.onSurfaceVariant }}>
            {shortHw(m.cpu.name)}
            {g ? ` · ${shortHw(g.name)}` : ""}
          </Typography>
        )}
      </Box>
      <Box sx={{ flex: 1, minWidth: 0, height: "100%", overflow: tab === "processes" ? "hidden" : "auto" }}>
        {tab === "processes" ? (
          <Htop />
        ) : !props ? (
          <Typography sx={{ p: 3, color: t.md.onSurfaceVariant }}>{L("Ждём данные датчиков…", "Waiting for sensor data…")}</Typography>
        ) : (
          <Box sx={{ p: 3, maxWidth: 1100, mx: "auto", userSelect: "text" }}>
            {tab === "cpu" && <CpuPage {...props} />}
            {tab === "gpu" && <GpuPage {...props} />}
            {tab === "ram" && <RamPage {...props} />}
            {tab === "net" && <NetPage {...props} />}
            {tab === "disk" && <DiskPage {...props} />}
            {tab === "power" && <PowerPage {...props} />}
          </Box>
        )}
      </Box>
    </Box>
  );
}
