/**
 * Расчёт времени по IANA-зонам через Intl.DateTimeFormat.
 * Никаких таблиц смещений: переходы на летнее время берутся из ICU-базы Chromium.
 */
import { locale, tr } from './i18n'

export const LOCAL_TZ = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'

export interface ZoneParts {
  year: number
  month: number
  day: number
  hour: number
  minute: number
  second: number
}

const partsFormatters = new Map<string, Intl.DateTimeFormat>()

function partsFormatter(timeZone: string): Intl.DateTimeFormat {
  let f = partsFormatters.get(timeZone)
  if (!f) {
    f = new Intl.DateTimeFormat('en-US', {
      timeZone,
      hourCycle: 'h23',
      year: 'numeric',
      month: 'numeric',
      day: 'numeric',
      hour: 'numeric',
      minute: 'numeric',
      second: 'numeric'
    })
    partsFormatters.set(timeZone, f)
  }
  return f
}

export function isValidTimeZone(tz: string): boolean {
  try {
    partsFormatter(tz)
    return true
  } catch {
    return false
  }
}

/** Календарные компоненты момента `date` в зоне `timeZone` */
export function zoneParts(date: Date, timeZone: string): ZoneParts {
  const out: Record<string, number> = {}
  for (const p of partsFormatter(timeZone).formatToParts(date)) {
    if (p.type !== 'literal') out[p.type] = Number(p.value)
  }
  return {
    year: out.year,
    month: out.month,
    day: out.day,
    hour: out.hour === 24 ? 0 : out.hour,
    minute: out.minute,
    second: out.second
  }
}

/** Смещение зоны от UTC в минутах на момент `date` (учитывает летнее время) */
export function offsetMinutes(date: Date, timeZone: string): number {
  const p = zoneParts(date, timeZone)
  const asUtc = Date.UTC(p.year, p.month - 1, p.day, p.hour, p.minute, p.second)
  const truncated = Math.floor(date.getTime() / 1000) * 1000
  return Math.round((asUtc - truncated) / 60000)
}

const dayIndex = (p: ZoneParts) => Math.round(Date.UTC(p.year, p.month - 1, p.day) / 86_400_000)

/** -1 = вчера, 0 = сегодня, 1 = завтра (относительно локального дня) */
export function dayRelation(date: Date, timeZone: string, baseZone = LOCAL_TZ): number {
  return dayIndex(zoneParts(date, timeZone)) - dayIndex(zoneParts(date, baseZone))
}

export function dayRelationLabel(rel: number): string {
  if (rel === 0) return tr('Сегодня')
  if (rel === 1) return tr('Завтра')
  if (rel === -1) return tr('Вчера')
  return tr('{n} дн.', { n: rel > 0 ? `+${rel}` : rel })
}

/** «+3 ч», «−7 ч», «+5:30 ч», «0 ч» */
export function formatDiff(minutes: number): string {
  if (minutes === 0) return tr('{n} ч', { n: 0 })
  const sign = minutes > 0 ? '+' : '−'
  const abs = Math.abs(minutes)
  const h = Math.floor(abs / 60)
  const m = abs % 60
  return tr('{n} ч', { n: m ? `${sign}${h}:${String(m).padStart(2, '0')}` : `${sign}${h}` })
}

/** «UTC+03:00» */
export function formatUtcOffset(minutes: number): string {
  const sign = minutes >= 0 ? '+' : '−'
  const abs = Math.abs(minutes)
  return `UTC${sign}${String(Math.floor(abs / 60)).padStart(2, '0')}:${String(abs % 60).padStart(2, '0')}`
}

export interface TimeText {
  /** «09:41» или «9:41» */
  hm: string
  /** «07» или null, если секунды скрыты */
  seconds: string | null
  /** «AM»/«PM» в 12-часовом формате */
  period: string | null
}

export function formatTime(date: Date, timeZone: string, hour12: boolean, showSeconds: boolean): TimeText {
  const p = zoneParts(date, timeZone)
  const pad = (n: number) => String(n).padStart(2, '0')
  if (hour12) {
    const h = p.hour % 12 || 12
    return { hm: `${h}:${pad(p.minute)}`, seconds: showSeconds ? pad(p.second) : null, period: p.hour < 12 ? 'AM' : 'PM' }
  }
  return { hm: `${pad(p.hour)}:${pad(p.minute)}`, seconds: showSeconds ? pad(p.second) : null, period: null }
}

const dateFormatters = new Map<string, Intl.DateTimeFormat>()

/** «пт, 27 нояб.» */
export function formatDate(date: Date, timeZone: string): string {
  const key = `${locale()}|${timeZone}`
  let f = dateFormatters.get(key)
  if (!f) {
    f = new Intl.DateTimeFormat(locale(), { timeZone, weekday: 'short', day: 'numeric', month: 'short' })
    dateFormatters.set(key, f)
  }
  return f.format(date)
}

/** Упрощённый индикатор дня/ночи: 6:00–18:00 — день */
export function isDaytime(date: Date, timeZone: string): boolean {
  const h = zoneParts(date, timeZone).hour
  return h >= 6 && h < 18
}

/** Все IANA-зоны, которые знает движок, плюс UTC */
export function allTimeZones(): string[] {
  let list: string[] = []
  try {
    list = (Intl as unknown as { supportedValuesOf(k: string): string[] }).supportedValuesOf('timeZone')
  } catch {
    list = []
  }
  if (!list.includes('UTC')) list = ['UTC', ...list]
  if (!list.includes(LOCAL_TZ)) list = [LOCAL_TZ, ...list]
  return list
}

const genericNames = new Map<string, string>()

/** Русское «общее» имя зоны, например «Центральная Европа» */
export function genericZoneName(timeZone: string): string {
  const key = `${locale()}|${timeZone}`
  let n = genericNames.get(key)
  if (n === undefined) {
    try {
      n =
        new Intl.DateTimeFormat(locale(), { timeZone, timeZoneName: 'longGeneric' })
          .formatToParts(new Date())
          .find((p) => p.type === 'timeZoneName')?.value ?? ''
    } catch {
      n = ''
    }
    genericNames.set(key, n)
  }
  return n
}
