import { L } from "./i18n";
export const GB = 1024 ** 3;
export const MB = 1024 ** 2;

export const fmt = (v: number | null | undefined, digits = 0, unit = "") =>
  v == null || Number.isNaN(v) ? "—" : `${v.toFixed(digits)}${unit}`;

export const gb = (b: number, digits = 1) => (b / GB).toFixed(digits);

export function bytes(b: number) {
  if (b >= GB) return `${(b / GB).toFixed(2)} ${L("ГБ", "GB")}`;
  if (b >= MB) return `${(b / MB).toFixed(b >= 100 * MB ? 0 : 1)} ${L("МБ", "MB")}`;
  if (b >= 1024) return `${(b / 1024).toFixed(0)} ${L("КБ", "KB")}`;
  return `${b} ${L("Б", "B")}`;
}

export function rate(bps: number | null | undefined) {
  if (bps == null) return "—";
  if (bps >= MB) return `${(bps / MB).toFixed(1)} ${L("МБ/с", "MB/s")}`;
  if (bps >= 1024) return `${(bps / 1024).toFixed(0)} ${L("КБ/с", "KB/s")}`;
  return `${bps.toFixed(0)} ${L("Б/с", "B/s")}`;
}

export function mbit(bps: number) {
  const v = (bps * 8) / 1e6;
  return v >= 100 ? v.toFixed(0) : v >= 10 ? v.toFixed(1) : v.toFixed(2);
}

export function uptime(secs: number) {
  const d = Math.floor(secs / 86400);
  const h = Math.floor((secs % 86400) / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = Math.floor(secs % 60);
  const hms = `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  return d > 0 ? `${d} ${L("д", "d")} ${hms}` : hms;
}

/** htop TIME+ : m:ss.cc */
export function timePlus(ms: number) {
  const totalSec = ms / 1000;
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  if (h > 0) return `${h}h${String(m).padStart(2, "0")}:${s.toFixed(0).padStart(2, "0")}`;
  return `${m}:${s.toFixed(2).padStart(5, "0")}`;
}

export const PRIORITY_LABELS: Record<string, string> = {
  realtime: "Realtime",
  high: "High",
  aboveNormal: "Above Normal",
  normal: "Normal",
  belowNormal: "Below Normal",
  idle: "Idle",
};

export const PRIORITY_ORDER = ["idle", "belowNormal", "normal", "aboveNormal", "high", "realtime"] as const;

/** Fan speed: «1350 об/мин»; 0 is the quiet mode of modern cards, not a failure. */
export function fanText(rpm: number | null | undefined, pct: number | null | undefined): string {
  if (rpm != null) return rpm > 0 ? `${rpm} ${L("об/мин", "RPM")}` : L("стоит (тихий режим)", "stopped (quiet mode)");
  return pct != null ? `${Math.round(pct)}%` : "—";
}
