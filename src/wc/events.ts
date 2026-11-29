// Единая модель повестки: локальные задачи/события (notes.json) + внешние календари (.ics) + особые дни.
// Используется и в main (напоминания, подсказка трея), и во всех окнах.
import type { AppConfig, Note, NotesData, TaskRepeat } from './config'
import type { ExtEvent } from './ics'
import type { DayInfo } from './production'
import { locale, tr } from './i18n'

export interface SourceStatus {
  id: string
  lastSync: number
  error: string
  count: number
}

/** Всё, что main отдаёт окнам о событиях */
export interface EventsSnapshot {
  notes: NotesData
  external: ExtEvent[]
  /** Особые дни производственного календаря: дата → описание */
  days: Record<string, DayInfo>
  sources: SourceStatus[]
  production: { year: number; ok: boolean; error: string }[]
}

export const EMPTY_SNAPSHOT: EventsSnapshot = { notes: {}, external: [], days: {}, sources: [], production: [] }

/** Карточка напоминания (рисуется окном notify) */
export interface NotifyCard {
  id: string
  itemId: string
  title: string
  start: number
  end: number
  color: string
  sourceName: string
  location: string
  joinUrl: string
  joinService: string
  /** За сколько минут сработало (0 — в момент начала, -1 — после «Отложить») */
  lead: number
  createdAt: number
}

export interface AgendaItem {
  id: string
  kind: 'local' | 'external'
  /** Для локальных: дата и id заметки, чтобы её изменить */
  dateKey: string
  noteId?: string
  title: string
  /** Начало/конец в мс; у задач без времени — не заданы */
  start?: number
  end?: number
  allDay: boolean
  done: boolean
  description: string
  location: string
  color: string
  sourceName: string
  /** Ссылка на видеовстречу, если нашлась */
  joinUrl: string
  joinService: string
  /** Для локальных задач: дата, под которой задача хранится (у повторов — дата начала серии) */
  baseDateKey?: string
  priority?: 1 | 2 | 3
  tags?: string[]
  repeat?: TaskRepeat
  /** Невыполненная задача из прошлого дня */
  overdue?: boolean
}

export const dateKey = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`

export function parseKey(key: string): Date {
  const [y, m, d] = key.split('-').map(Number)
  return new Date(y, (m || 1) - 1, d || 1)
}

const dayStart = (key: string) => parseKey(key).getTime()
const dayEnd = (key: string) => {
  const d = parseKey(key)
  d.setDate(d.getDate() + 1)
  return d.getTime()
}

function timeOnDay(key: string, hm: string | undefined): number | undefined {
  if (!hm || !/^\d{1,2}:\d{2}$/.test(hm)) return undefined
  const [h, m] = hm.split(':').map(Number)
  const d = parseKey(key)
  d.setHours(h, m, 0, 0)
  return d.getTime()
}

// ---------------------------------------------------------------- ссылки на видеозвонки
const MEETING_PATTERNS: { service: string; re: RegExp }[] = [
  { service: 'Zoom', re: /https?:\/\/(?:[\w-]+\.)?zoom\.us\/(?:j|my|w|s)\/[^\s<>"')\]]+/i },
  { service: 'Google Meet', re: /https?:\/\/meet\.google\.com\/[a-z]{3}-[a-z]{4}-[a-z]{3}[^\s<>"')\]]*/i },
  { service: 'Microsoft Teams', re: /https?:\/\/teams\.(?:microsoft|live)\.com\/(?:l\/meetup-join|meet)\/[^\s<>"')\]]+/i },
  { service: 'Яндекс Телемост', re: /https?:\/\/telemost\.yandex\.(?:ru|com)\/j\/[^\s<>"')\]]+/i },
  { service: 'Jitsi', re: /https?:\/\/meet\.jit\.si\/[^\s<>"')\]]+/i }
]

export function findMeetingLink(...texts: string[]): { url: string; service: string } | null {
  for (const t of texts) {
    if (!t) continue
    for (const p of MEETING_PATTERNS) {
      const m = t.match(p.re)
      if (m) return { url: m[0].replace(/[.,;]+$/, ''), service: p.service }
    }
  }
  return null
}

/** Открывать наружу только http(s) */
export const isSafeUrl = (u: string) => /^https?:\/\/[^\s]+$/i.test(u)

// ---------------------------------------------------------------- сборка повестки
/** Повторяется ли задача, хранящаяся под baseKey, в день key */
export function occursOn(n: Note, baseKey: string, key: string): boolean {
  if (!n.repeat) return key === baseKey
  if (key < baseKey) return false
  const b = parseKey(baseKey)
  const d = parseKey(key)
  switch (n.repeat) {
    case 'daily':
      return true
    case 'weekdays':
      return d.getDay() >= 1 && d.getDay() <= 5
    case 'weekly':
      return d.getDay() === b.getDay()
    case 'monthly':
      return d.getDate() === b.getDate()
    case 'yearly':
      return d.getDate() === b.getDate() && d.getMonth() === b.getMonth()
  }
}

/** Выполнена ли задача в конкретный день (у повторов — отдельно для каждого дня) */
export const noteDoneOn = (n: Note, key: string) => (n.repeat ? (n.doneOn ?? []).includes(key) : n.done)

function noteItem(cfg: AppConfig, key: string, n: Note, baseKey = key): AgendaItem {
  const start = timeOnDay(key, n.time)
  const end = timeOnDay(key, n.endTime) ?? (start !== undefined ? start + 30 * 60_000 : undefined)
  const link = cfg.notifications.detectLinks ? findMeetingLink(n.description ?? '', n.text) : null
  return {
    id: `local:${key}:${n.id}`,
    kind: 'local',
    dateKey: key,
    baseDateKey: baseKey,
    noteId: n.id,
    priority: n.priority,
    tags: n.tags,
    repeat: n.repeat,
    title: n.text,
    start,
    end,
    allDay: start === undefined,
    done: noteDoneOn(n, key),
    description: n.description ?? '',
    location: '',
    color: cfg.calendar.localColor,
    sourceName: tr('Мой планировщик'),
    joinUrl: link?.url ?? '',
    joinService: link?.service ?? ''
  }
}

function extItem(cfg: AppConfig, e: ExtEvent, key: string): AgendaItem {
  const src = cfg.calendar.sources.find((s) => s.id === e.sourceId)
  const link = cfg.notifications.detectLinks ? findMeetingLink(e.url, e.location, e.description) : null
  return {
    id: `${e.id}@${key}`,
    kind: 'external',
    dateKey: key,
    title: e.title,
    start: e.allDay ? undefined : e.start,
    end: e.allDay ? undefined : e.end,
    allDay: e.allDay,
    done: false,
    description: e.description,
    location: e.location,
    color: src?.color ?? '#888888',
    sourceName: src?.name || tr('Календарь'),
    joinUrl: link?.url ?? '',
    joinService: link?.service ?? ''
  }
}

const sortItems = (a: AgendaItem, b: AgendaItem) =>
  Number(a.done) - Number(b.done) ||
  Number(!a.allDay) - Number(!b.allDay) ||
  (a.start ?? 0) - (b.start ?? 0) ||
  (b.priority ?? 0) - (a.priority ?? 0) ||
  a.title.localeCompare(b.title)

/** Повторяющиеся задачи: кэш по объекту notes, чтобы не перебирать всё на каждый день сетки */
const repeatCache = new WeakMap<NotesData, { key: string; note: Note }[]>()
function repeatingNotes(notes: NotesData): { key: string; note: Note }[] {
  let r = repeatCache.get(notes)
  if (!r) {
    r = []
    for (const [key, list] of Object.entries(notes)) for (const note of list) if (note.repeat) r.push({ key, note })
    repeatCache.set(notes, r)
  }
  return r
}

/** Все пункты повестки на день */
export function itemsForDay(snap: EventsSnapshot, cfg: AppConfig, key: string): AgendaItem[] {
  const out: AgendaItem[] = []
  if (cfg.calendar.localEnabled) {
    for (const n of snap.notes[key] ?? []) if (!n.repeat || occursOn(n, key, key)) out.push(noteItem(cfg, key, n))
    for (const { key: base, note } of repeatingNotes(snap.notes)) if (base !== key && occursOn(note, base, key)) out.push(noteItem(cfg, key, note, base))
  }
  const from = dayStart(key)
  const to = dayEnd(key)
  for (const e of snap.external) {
    // Событие попадает в день, если пересекается с ним (конец не включается)
    if (e.start < to && (e.end > from || (e.end === e.start && e.start >= from))) out.push(extItem(cfg, e, key))
  }
  return out.sort(sortItems)
}

/** Сколько и каких цветов точек рисовать под датой */
export function dayDots(snap: EventsSnapshot, cfg: AppConfig, key: string): string[] {
  const items = itemsForDay(snap, cfg, key).filter((i) => !i.done)
  return items.slice(0, 3).map((i) => (i.kind === 'local' ? cfg.calendar.eventColor || i.color : i.color))
}

/** Повестка на несколько дней: [{ key, items }] без пустых дней (кроме сегодняшнего) */
export function agendaDays(snap: EventsSnapshot, cfg: AppConfig, from: Date, days: number): { key: string; items: AgendaItem[] }[] {
  const out: { key: string; items: AgendaItem[] }[] = []
  for (let i = 0; i < days; i++) {
    const d = new Date(from.getFullYear(), from.getMonth(), from.getDate() + i)
    const key = dateKey(d)
    const items = itemsForDay(snap, cfg, key)
    if (items.length || i === 0) out.push({ key, items })
  }
  return out
}

export const horizonDays = (h: AppConfig['view']['agendaHorizon']) => (h === 'today' ? 1 : h === '3days' ? 3 : 7)

/** Невыполненные разовые задачи из прошлых дней (не старше days дней) — показываются в «Сегодня» как просроченные */
export function overdueItems(snap: EventsSnapshot, cfg: AppConfig, todayKey: string, days = 30): AgendaItem[] {
  if (!cfg.calendar.localEnabled) return []
  const from = parseKey(todayKey)
  from.setDate(from.getDate() - days)
  const fromKey = dateKey(from)
  const out: AgendaItem[] = []
  for (const [key, list] of Object.entries(snap.notes)) {
    if (key >= todayKey || key < fromKey) continue
    for (const n of list) if (!n.repeat && !n.done) out.push({ ...noteItem(cfg, key, n), overdue: true })
  }
  return out.sort((a, b) => a.dateKey.localeCompare(b.dateKey) || (b.priority ?? 0) - (a.priority ?? 0))
}

/** Ближайшее событие со временем (идёт сейчас или начнётся в ближайшие 7 дней) */
export function nextEvent(snap: EventsSnapshot, cfg: AppConfig, now = Date.now()): AgendaItem | null {
  let best: AgendaItem | null = null
  const today = new Date(now)
  for (let i = 0; i < 8; i++) {
    const key = dateKey(new Date(today.getFullYear(), today.getMonth(), today.getDate() + i))
    for (const it of itemsForDay(snap, cfg, key)) {
      if (it.done || it.allDay || it.start === undefined) continue
      const ongoing = it.start <= now && (it.end ?? it.start) > now
      if (it.start < now && !ongoing) continue
      if (!best || it.start < (best.start ?? Infinity)) best = it
    }
    if (best) break
  }
  return best
}

/** «через 15 мин», «через 2 ч 5 мин», «идёт сейчас», «завтра в 10:00» */
export function countdown(it: AgendaItem, now = Date.now(), hour12 = false): string {
  if (it.start === undefined) return ''
  if (it.start <= now) return tr('идёт сейчас')
  const min = Math.round((it.start - now) / 60_000)
  if (min < 60) return tr('через {n} мин', { n: Math.max(1, min) })
  if (min < 12 * 60) {
    const h = Math.floor(min / 60)
    const m = min % 60
    return m ? tr('через {h} ч {m} мин', { h, m }) : tr('через {h} ч', { h })
  }
  const d = new Date(it.start)
  const isTomorrow = dateKey(d) === dateKey(new Date(now + 86_400_000))
  const t = formatHm(it.start, hour12)
  if (isTomorrow) return tr('завтра в {t}', { t })
  return `${new Intl.DateTimeFormat(locale(), { weekday: 'short', day: 'numeric', month: 'short' }).format(d)}, ${t}`
}

export function formatHm(ms: number, hour12 = false): string {
  return new Intl.DateTimeFormat(locale(), { hour: hour12 ? 'numeric' : '2-digit', minute: '2-digit', hour12 }).format(new Date(ms))
}

/** «10:00–11:30» или «Весь день» */
export function timeRange(it: AgendaItem, hour12 = false): string {
  if (it.allDay || it.start === undefined) return tr('Весь день')
  if (it.end === undefined || it.end <= it.start) return formatHm(it.start, hour12)
  return `${formatHm(it.start, hour12)}–${formatHm(it.end, hour12)}`
}

/** Номер недели по ISO 8601 */
export function isoWeek(d: Date): number {
  const t = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()))
  const day = t.getUTCDay() || 7
  t.setUTCDate(t.getUTCDate() + 4 - day)
  const yearStart = new Date(Date.UTC(t.getUTCFullYear(), 0, 1))
  return Math.ceil(((t.getTime() - yearStart.getTime()) / 86_400_000 + 1) / 7)
}
