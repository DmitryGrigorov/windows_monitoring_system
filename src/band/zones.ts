// World clocks of the capsule: resolve "local", names, formatting (logic ported from World Clock).
import type { ClockZone, Config } from "../config";
import { displayName, localDisplayName } from "../wc/cities";
import { dayRelation, dayRelationLabel, formatDiff, formatTime, LOCAL_TZ, offsetMinutes } from "../wc/time";

export const resolveZone = (tz: string) => (tz === "local" ? LOCAL_TZ : tz);

export function zoneName(z: ClockZone): string {
  return z.timeZone === "local" ? localDisplayName(z.label) : displayName(z.timeZone, z.label);
}

export function activeZone(cfg: Config): ClockZone {
  return cfg.clocks.zones.find((z) => z.id === cfg.clocks.activeId) ?? cfg.clocks.zones[0];
}

/** Zones shown in the capsule: the active one first, then the next ones. */
export function capsuleZones(cfg: Config): ClockZone[] {
  const zs = cfg.clocks.zones;
  const i = Math.max(0, zs.findIndex((z) => z.id === cfg.clocks.activeId));
  return [...zs.slice(i), ...zs.slice(0, i)].slice(0, cfg.taskbar.clockCount);
}

export function nextZoneId(cfg: Config, step: 1 | -1): string {
  const zs = cfg.clocks.zones;
  const i = zs.findIndex((z) => z.id === cfg.clocks.activeId);
  return zs[(i + step + zs.length) % zs.length].id;
}

export function timeText(now: Date, z: ClockZone, hour12: boolean, seconds: boolean): string {
  const t = formatTime(now, resolveZone(z.timeZone), hour12, seconds);
  return `${t.hm}${t.seconds ? ":" + t.seconds : ""}${t.period ? " " + t.period : ""}`;
}

/**
 * «+3 ч», «Завтра» relative to the widget's main zone (`base`; the system zone when omitted).
 * `local` — the row is the base itself, nothing to compare.
 */
export function zoneDiff(now: Date, z: ClockZone, base?: ClockZone): { diff: string; day: string; local: boolean } {
  const tz = resolveZone(z.timeZone);
  const baseTz = base ? resolveZone(base.timeZone) : LOCAL_TZ;
  const local = base ? z.id === base.id || tz === baseTz : z.timeZone === "local" || tz === LOCAL_TZ;
  return {
    diff: local ? "" : formatDiff(offsetMinutes(now, tz) - offsetMinutes(now, baseTz)),
    day: dayRelationLabel(dayRelation(now, tz, baseTz)),
    local,
  };
}

/** «вс, 29 нояб.»; `short` — «вс, 29» (when the date line also carries the zone badge). */
export function dateText(now: Date, z: ClockZone, locale: string, short = false): string {
  return new Intl.DateTimeFormat(locale, { timeZone: resolveZone(z.timeZone), weekday: "short", day: "numeric", ...(short ? {} : { month: "short" as const }) }).format(now);
}

/** Well-known city codes (RU / EN); others — the first three letters of the city name. */
const CODES: Record<string, [string, string]> = {
  "Europe/Moscow": ["МСК", "MSK"],
  "Europe/London": ["ЛОН", "LON"],
  "Europe/Berlin": ["БЕР", "BER"],
  "Europe/Paris": ["ПАР", "PAR"],
  "Europe/Kyiv": ["КИЕ", "KYV"],
  "Europe/Minsk": ["МИН", "MSQ"],
  "Europe/Istanbul": ["СТМ", "IST"],
  "Asia/Dubai": ["ДУБ", "DXB"],
  "Asia/Tokyo": ["ТОК", "TYO"],
  "Asia/Shanghai": ["ШАН", "SHA"],
  "Asia/Singapore": ["СИН", "SIN"],
  "Asia/Kolkata": ["ДЕЛ", "DEL"],
  "Asia/Almaty": ["АЛА", "ALA"],
  "Asia/Tashkent": ["ТАШ", "TAS"],
  "Asia/Yekaterinburg": ["ЕКБ", "YEK"],
  "Asia/Novosibirsk": ["НСК", "NSK"],
  "Asia/Vladivostok": ["ВЛД", "VVO"],
  "America/New_York": ["НЙ", "NYC"],
  "America/Chicago": ["ЧИК", "CHI"],
  "America/Denver": ["ДЕН", "DEN"],
  "America/Los_Angeles": ["ЛА", "LA"],
  "America/Sao_Paulo": ["САН", "SAO"],
  "Australia/Sydney": ["СИД", "SYD"],
  UTC: ["UTC", "UTC"],
};

/**
 * Short zone code for the capsule: «МСК», «НЙ», «TYO». The local zone without a city name
 * (Etc/GMT-2) gets its UTC offset — there is no honest code for it.
 */
export function zoneCode(z: ClockZone, en: boolean, now = new Date()): string {
  const tz = resolveZone(z.timeZone);
  if (z.label.trim() && z.label.trim().length <= 4) return z.label.trim().toUpperCase();
  const known = CODES[tz];
  if (known) return en ? known[1] : known[0];
  if (/^Etc\//.test(tz) || !tz.includes("/")) {
    const m = offsetMinutes(now, tz);
    const a = Math.abs(m);
    return `UTC${m >= 0 ? "+" : "−"}${Math.floor(a / 60)}${a % 60 ? ":" + String(a % 60).padStart(2, "0") : ""}`;
  }
  const name = z.label.trim() || zoneName(z);
  return name.replace(/[^\p{L}]/gu, "").slice(0, 3).toUpperCase();
}
