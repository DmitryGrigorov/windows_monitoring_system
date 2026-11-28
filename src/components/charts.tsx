import { memo, useEffect, useId, useRef } from "react";
import { Box, Tooltip, Typography, useTheme } from "@mui/material";
import type { CoreLoad, PressureLevel } from "../types";
import { alpha } from "../theme";
import { HISTORY } from "../store";
import { L } from "../i18n";

// ---------------------------------------------------------------- Area chart

interface AreaProps {
  data: (number | null)[];
  max?: number;
  color: string;
  height?: number;
  stroke?: number;
  points?: number;
  fill?: boolean;
}

/** History sparkline with MD3 gradient fill (SVG, scales to container width). */
export const AreaChart = memo(function AreaChart({ data, max = 100, color, height = 36, stroke = 1.6, points = HISTORY, fill = true }: AreaProps) {
  const id = useId();
  const W = 300;
  const H = 100;
  const n = Math.max(points, 2);
  const vals = data.slice(-n);
  const off = n - vals.length;
  const pts: [number, number][] = [];
  vals.forEach((v, i) => {
    if (v == null) return;
    const x = ((off + i) / (n - 1)) * W;
    const y = H - Math.min(Math.max(v / max, 0), 1) * (H - 4) - 2;
    pts.push([x, y]);
  });
  const line = pts.map((p, i) => `${i ? "L" : "M"}${p[0].toFixed(1)},${p[1].toFixed(1)}`).join("");
  const area = pts.length ? `${line}L${pts[pts.length - 1][0]},${H}L${pts[0][0]},${H}Z` : "";
  return (
    <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" width="100%" height={height} style={{ display: "block", overflow: "visible" }}>
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={color} stopOpacity={0.45} />
          <stop offset="100%" stopColor={color} stopOpacity={0.02} />
        </linearGradient>
      </defs>
      {fill && area && <path d={area} fill={`url(#${id})`} />}
      {line && <path d={line} fill="none" stroke={color} strokeWidth={stroke} vectorEffect="non-scaling-stroke" strokeLinejoin="round" />}
    </svg>
  );
});

// ---------------------------------------------------------------- Multi-line

export const LinesChart = memo(function LinesChart({
  series,
  min = 20,
  max = 100,
  height = 60,
  stroke = 1.6,
  guides = [],
}: {
  series: { data: (number | null)[]; color: string }[];
  min?: number;
  max?: number;
  height?: number;
  stroke?: number;
  guides?: { value: number; color: string }[];
}) {
  const W = 300;
  const H = 100;
  const n = HISTORY;
  const y = (v: number) => H - ((Math.min(Math.max(v, min), max) - min) / (max - min)) * (H - 4) - 2;
  return (
    <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" width="100%" height={height} style={{ display: "block" }}>
      {guides.map((g) => (
        <line key={g.value} x1={0} x2={W} y1={y(g.value)} y2={y(g.value)} stroke={g.color} strokeDasharray="4 4" strokeWidth={1} vectorEffect="non-scaling-stroke" opacity={0.7} />
      ))}
      {series.map((s, si) => {
        const vals = s.data.slice(-n);
        const off = n - vals.length;
        let d = "";
        let pen = false;
        vals.forEach((v, i) => {
          if (v == null) {
            pen = false;
            return;
          }
          d += `${pen ? "L" : "M"}${(((off + i) / (n - 1)) * W).toFixed(1)},${y(v).toFixed(1)}`;
          pen = true;
        });
        return <path key={si} d={d} fill="none" stroke={s.color} strokeWidth={stroke} vectorEffect="non-scaling-stroke" strokeLinejoin="round" />;
      })}
    </svg>
  );
});

// ---------------------------------------------------------------- Frametime

/**
 * SteamOS/MangoHud-style frametime oscilloscope. One sample per presented
 * frame; spikes above `stutterFactor × median` are painted in the error color.
 */
export function FrametimeGraph({ frames, height = 56, stroke = 1.4, stutterFactor = 1.6, version }: { frames: number[]; height?: number; stroke?: number; stutterFactor?: number; version: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const t = useTheme();
  useEffect(() => {
    const c = ref.current;
    if (!c) return;
    const dpr = window.devicePixelRatio || 1;
    const w = c.clientWidth;
    const h = height;
    if (c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) {
      c.width = Math.round(w * dpr);
      c.height = Math.round(h * dpr);
    }
    const g = c.getContext("2d")!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const n = Math.min(frames.length, Math.max(60, Math.floor(w / 1.2)));
    const data = frames.slice(-n);
    const sorted = [...data].sort((a, b) => a - b);
    const median = sorted[Math.floor(sorted.length / 2)] ?? 16.7;
    const p99 = sorted[Math.floor(sorted.length * 0.99)] ?? 33;
    const top = Math.max(median * 2.2, p99 * 1.15, 10);
    const y = (ms: number) => h - 2 - (Math.min(ms, top) / top) * (h - 4);

    // Reference lines: 60 / 120 FPS budgets when in range.
    g.font = `9px ${t.typography.fontFamily}`;
    g.lineWidth = 1;
    let lastLabelY = Infinity;
    // Mini graphs (SteamOS bar) have no room for reference lines / labels.
    for (const ref of h < 30 ? [] : [8.33, 16.67, 33.3]) {
      if (ref > top || h - y(ref) < 8) continue;
      g.strokeStyle = alpha(t.md.outlineVariant, 0.9);
      g.setLineDash([3, 3]);
      g.beginPath();
      g.moveTo(0, y(ref));
      g.lineTo(w, y(ref));
      g.stroke();
      g.setLineDash([]);
      // Label sits above its line, or below it when the line is too close to the top edge.
      // Skip labels that would overlap the previous (lower) one.
      const ly = y(ref);
      const above = ly >= 11;
      const labelTop = above ? ly - 11 : ly + 1;
      if (labelTop + 10 <= lastLabelY) {
        g.fillStyle = t.md.onSurfaceVariant;
        g.textAlign = "right";
        g.textBaseline = "top";
        g.fillText(`${ref.toFixed(1)}`, w - 2, labelTop);
        g.textAlign = "left";
        g.textBaseline = "alphabetic";
        lastLabelY = labelTop;
      }
    }
    if (!data.length) return;
    const dx = w / Math.max(n - 1, 1);
    g.lineWidth = stroke;
    g.lineJoin = "round";
    g.strokeStyle = t.md.primary;
    g.beginPath();
    data.forEach((ms, i) => (i ? g.lineTo(i * dx, y(ms)) : g.moveTo(0, y(ms))));
    g.stroke();
    // Stutters
    g.strokeStyle = t.md.bad;
    g.lineWidth = stroke + 0.6;
    data.forEach((ms, i) => {
      if (i && ms > median * stutterFactor && ms - median > 4) {
        g.beginPath();
        g.moveTo((i - 1) * dx, y(data[i - 1]));
        g.lineTo(i * dx, y(ms));
        g.lineTo(Math.min(i + 1, n - 1) * dx, y(data[Math.min(i + 1, data.length - 1)]));
        g.stroke();
      }
    });
  }, [version, frames, height, stroke, stutterFactor, t]);
  return <canvas ref={ref} style={{ width: "100%", height, display: "block" }} />;
}

// ---------------------------------------------------------------- Memory pressure

/**
 * macOS Activity Monitor–style pressure graph: one column per sample, filled
 * up to the pressure value and colored green / amber / red by level.
 */
export const PressureGraph = memo(function PressureGraph({ values, levels, height = 48 }: { values: number[]; levels: PressureLevel[]; height?: number }) {
  const t = useTheme();
  const n = HISTORY;
  const W = 300;
  const H = 100;
  const bw = W / n;
  const color = (l: PressureLevel) => (l === "critical" ? t.md.bad : l === "warn" ? t.md.warn : t.md.good);
  const off = n - values.length;
  return (
    <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" width="100%" height={height} style={{ display: "block", borderRadius: 6, background: alpha(t.md.onSurface, 0.05) }}>
      {values.map((v, i) => {
        const hh = (Math.min(Math.max(v, 0), 100) / 100) * H;
        const c = color(levels[i]);
        return (
          <g key={i}>
            <rect x={(off + i) * bw} y={H - hh} width={bw + 0.3} height={hh} fill={alpha(c, 0.55)} />
            <rect x={(off + i) * bw} y={H - hh} width={bw + 0.3} height={2.5} fill={c} />
          </g>
        );
      })}
    </svg>
  );
});

// ---------------------------------------------------------------- Segmented bar

export interface Segment {
  label: string;
  value: number;
  color: string;
  hint?: string;
}

/** Ubuntu / macOS style single bar split into colored segments. */
export function SegmentedBar({ segments, total, height = 10, radius = 6, legend = false }: { segments: Segment[]; total: number; height?: number; radius?: number; legend?: boolean }) {
  const t = useTheme();
  const tip = (
    <Box sx={{ p: 0.5 }}>
      {segments.map((s) => (
        <Box key={s.label} sx={{ display: "flex", alignItems: "center", gap: 1, fontVariantNumeric: "tabular-nums" }}>
          <Box sx={{ width: 10, height: 10, borderRadius: 0.5, bgcolor: s.color }} />
          <span style={{ flex: 1 }}>{s.label}</span>
          <b>{s.hint ?? `${((s.value / Math.max(total, 1)) * 100).toFixed(1)}%`}</b>
        </Box>
      ))}
    </Box>
  );
  return (
    <Box>
      <Tooltip title={tip} placement="top" arrow>
        <Box sx={{ display: "flex", height, borderRadius: `${radius}px`, overflow: "hidden", bgcolor: alpha(t.md.onSurface, 0.08), gap: "2px" }}>
          {segments.map((s) => (
            <Box
              key={s.label}
              sx={{
                width: `${(s.value / Math.max(total, 1)) * 100}%`,
                bgcolor: s.color,
                transition: "width .6s cubic-bezier(.2,0,0,1)",
                minWidth: s.value > 0 ? 2 : 0,
              }}
            />
          ))}
        </Box>
      </Tooltip>
      {legend && (
        <Box sx={{ display: "flex", flexWrap: "wrap", columnGap: 1.5, rowGap: 0.25, mt: 0.75 }}>
          {segments.map((s) => (
            <Box key={s.label} sx={{ display: "flex", alignItems: "center", gap: 0.5, fontSize: "0.85em", color: "text.secondary" }}>
              <Box sx={{ width: 8, height: 8, borderRadius: "2px", bgcolor: s.color }} />
              {s.label} <b style={{ color: t.md.onSurface }}>{s.hint}</b>
            </Box>
          ))}
        </Box>
      )}
    </Box>
  );
}

// ---------------------------------------------------------------- htop core bars

function CoreTooltip({ idx, c }: { idx: number | null; c: CoreLoad }) {
  const t = useTheme();
  const rows: [string, number, string][] = [
    ["User space", c.user, t.md.user],
    ["Kernel / Privileged", c.kernel, t.md.kernel],
    ["I/O · DPC · Interrupts", c.io, t.md.io],
    ["Low priority / Idle-class", c.low, t.md.low],
  ];
  return (
    <Box sx={{ p: 0.5, minWidth: 190, fontVariantNumeric: "tabular-nums" }}>
      <Typography variant="caption" sx={{ fontWeight: 700 }}>
        {idx == null ? L("Все ядра", "All cores") : `${L("Поток CPU", "CPU thread")} ${idx}`} — {c.total.toFixed(1)}%
      </Typography>
      {rows.map(([l, v, col]) => (
        <Box key={l} sx={{ display: "flex", alignItems: "center", gap: 1 }}>
          <Box sx={{ width: 10, height: 10, borderRadius: "2px", bgcolor: col }} />
          <span style={{ flex: 1 }}>{l}</span>
          <b>{v.toFixed(1)}%</b>
        </Box>
      ))}
    </Box>
  );
}

/** One htop-style meter: `N [|||||||||      42.0%]` with stacked load classes. */
export function CoreMeter({ idx, load, breakdown = true, height = 8, label = true }: { idx: number | null; load: CoreLoad; breakdown?: boolean; height?: number; label?: boolean }) {
  const t = useTheme();
  const segs: [number, string][] = breakdown
    ? [
        [load.low, t.md.low],
        [load.user, t.md.user],
        [load.kernel, t.md.kernel],
        [load.io, t.md.io],
      ]
    : [[load.total, t.md.primary]];
  return (
    <Tooltip title={<CoreTooltip idx={idx} c={load} />} placement="top" disableInteractive>
      <Box sx={{ display: "flex", alignItems: "center", gap: 0.75, minWidth: 0 }}>
        {label && (
          <Typography component="span" sx={{ fontSize: "0.78em", width: "2.2ch", textAlign: "right", color: "text.secondary", fontVariantNumeric: "tabular-nums" }}>
            {idx ?? "Σ"}
          </Typography>
        )}
        <Box sx={{ flex: 1, height, display: "flex", borderRadius: height / 2, overflow: "hidden", bgcolor: alpha(t.md.onSurface, 0.08) }}>
          {segs.map(([v, c], i) => (
            <Box key={i} sx={{ width: `${Math.min(v, 100)}%`, bgcolor: c, transition: "width .35s ease-out" }} />
          ))}
        </Box>
        <Typography component="span" sx={{ fontSize: "0.78em", width: "4.5ch", textAlign: "right", fontVariantNumeric: "tabular-nums" }}>
          {load.total.toFixed(0)}%
        </Typography>
      </Box>
    </Tooltip>
  );
}

export function CoreGrid({ cores, breakdown, columns, height = 7 }: { cores: CoreLoad[]; breakdown: boolean; columns?: number; height?: number }) {
  const cols = columns ?? (cores.length > 16 ? 4 : cores.length > 4 ? 2 : 1);
  return (
    <Box sx={{ display: "grid", gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))`, columnGap: 1.5, rowGap: 0.4 }}>
      {cores.map((c, i) => (
        <CoreMeter key={i} idx={i} load={c} breakdown={breakdown} height={height} />
      ))}
    </Box>
  );
}

export function CoreLegend() {
  const t = useTheme();
  const items: [string, string][] = [
    ["user", t.md.user],
    ["kernel", t.md.kernel],
    ["io/dpc", t.md.io],
    ["low", t.md.low],
  ];
  return (
    <Box sx={{ display: "flex", gap: 1.25 }}>
      {items.map(([l, c]) => (
        <Box key={l} sx={{ display: "flex", alignItems: "center", gap: 0.5, fontSize: "0.75em", color: "text.secondary" }}>
          <Box sx={{ width: 8, height: 8, borderRadius: "2px", bgcolor: c }} />
          {l}
        </Box>
      ))}
    </Box>
  );
}
