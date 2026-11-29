// Разбор iCalendar (.ics, RFC 5545) без зависимостей: VEVENT, часовые пояса (IANA и Windows-имена),
// повторения RRULE (DAILY/WEEKLY/MONTHLY/YEARLY, INTERVAL, COUNT, UNTIL, BYDAY, BYMONTHDAY, BYMONTH),
// EXDATE и переопределённые экземпляры (RECURRENCE-ID). Работает и в main, и в рендерере.

/** Событие внешнего календаря, развёрнутое в конкретный экземпляр */
export interface ExtEvent {
  /** uid + время начала: уникален для каждого экземпляра повторяющегося события */
  id: string
  sourceId: string
  title: string
  /** Начало и конец в мс (для событий на весь день — локальная полночь, конец не включается) */
  start: number
  end: number
  allDay: boolean
  description: string
  location: string
  url: string
}

/** Windows-имена часовых поясов, которые пишет Outlook/Exchange */
const WINDOWS_TZ: Record<string, string> = {
  'Russian Standard Time': 'Europe/Moscow',
  'Kaliningrad Standard Time': 'Europe/Kaliningrad',
  'Russia Time Zone 3': 'Europe/Samara',
  'Ekaterinburg Standard Time': 'Asia/Yekaterinburg',
  'Omsk Standard Time': 'Asia/Omsk',
  'N. Central Asia Standard Time': 'Asia/Novosibirsk',
  'North Asia Standard Time': 'Asia/Krasnoyarsk',
  'North Asia East Standard Time': 'Asia/Irkutsk',
  'Yakutsk Standard Time': 'Asia/Yakutsk',
  'Vladivostok Standard Time': 'Asia/Vladivostok',
  'Belarus Standard Time': 'Europe/Minsk',
  'FLE Standard Time': 'Europe/Kiev',
  'E. Europe Standard Time': 'Europe/Chisinau',
  'GTB Standard Time': 'Europe/Bucharest',
  'GMT Standard Time': 'Europe/London',
  'Greenwich Standard Time': 'Atlantic/Reykjavik',
  'W. Europe Standard Time': 'Europe/Berlin',
  'Central Europe Standard Time': 'Europe/Budapest',
  'Central European Standard Time': 'Europe/Warsaw',
  'Romance Standard Time': 'Europe/Paris',
  'Turkey Standard Time': 'Europe/Istanbul',
  'Israel Standard Time': 'Asia/Jerusalem',
  'Arabian Standard Time': 'Asia/Dubai',
  'Central Asia Standard Time': 'Asia/Almaty',
  'West Asia Standard Time': 'Asia/Tashkent',
  'India Standard Time': 'Asia/Kolkata',
  'SE Asia Standard Time': 'Asia/Bangkok',
  'China Standard Time': 'Asia/Shanghai',
  'Singapore Standard Time': 'Asia/Singapore',
  'Tokyo Standard Time': 'Asia/Tokyo',
  'Korea Standard Time': 'Asia/Seoul',
  'AUS Eastern Standard Time': 'Australia/Sydney',
  'New Zealand Standard Time': 'Pacific/Auckland',
  'Eastern Standard Time': 'America/New_York',
  'Central Standard Time': 'America/Chicago',
  'Mountain Standard Time': 'America/Denver',
  'Pacific Standard Time': 'America/Los_Angeles',
  'E. South America Standard Time': 'America/Sao_Paulo',
  UTC: 'UTC',
  'Coordinated Universal Time': 'UTC'
}

const LOCAL = '__local__'

function validTz(tz: string): boolean {
  try {
    new Intl.DateTimeFormat('en-US', { timeZone: tz })
    return true
  } catch {
    return false
  }
}

function resolveTz(raw: string | undefined): string {
  if (!raw) return LOCAL
  const t = raw.replace(/^"|"$/g, '').replace(/^\/+/, '').trim()
  if (WINDOWS_TZ[t]) return WINDOWS_TZ[t]
  if (validTz(t)) return t
  // «(UTC+03:00) Moscow, St. Petersburg» и подобное
  const win = Object.keys(WINDOWS_TZ).find((k) => t.includes(k))
  return win ? WINDOWS_TZ[win] : LOCAL
}

const fmtCache = new Map<string, Intl.DateTimeFormat>()
function tzOffsetMs(utcMs: number, tz: string): number {
  let f = fmtCache.get(tz)
  if (!f) {
    f = new Intl.DateTimeFormat('en-US', { timeZone: tz, hourCycle: 'h23', year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric' })
    fmtCache.set(tz, f)
  }
  const p: Record<string, number> = {}
  for (const x of f.formatToParts(new Date(utcMs))) if (x.type !== 'literal') p[x.type] = Number(x.value)
  return Date.UTC(p.year, p.month - 1, p.day, p.hour === 24 ? 0 : p.hour, p.minute, p.second) - Math.floor(utcMs / 1000) * 1000
}

interface Wall {
  y: number
  m: number // 1..12
  d: number
  h: number
  mi: number
  s: number
}

/** Настенное время в зоне → мс UTC (две итерации — корректно и около перехода на летнее время) */
function wallToMs(w: Wall, tz: string): number {
  if (tz === LOCAL) return new Date(w.y, w.m - 1, w.d, w.h, w.mi, w.s).getTime()
  if (tz === 'UTC') return Date.UTC(w.y, w.m - 1, w.d, w.h, w.mi, w.s)
  const guess = Date.UTC(w.y, w.m - 1, w.d, w.h, w.mi, w.s)
  let ms = guess - tzOffsetMs(guess, tz)
  ms = guess - tzOffsetMs(ms, tz)
  return ms
}

interface DateProp {
  wall: Wall
  tz: string
  allDay: boolean
}

function parseDateValue(value: string, params: Record<string, string>): DateProp | null {
  const v = value.trim()
  const m = v.match(/^(\d{4})(\d{2})(\d{2})(?:T(\d{2})(\d{2})(\d{2})?(Z)?)?$/)
  if (!m) return null
  const wall: Wall = { y: +m[1], m: +m[2], d: +m[3], h: m[4] ? +m[4] : 0, mi: m[5] ? +m[5] : 0, s: m[6] ? +m[6] : 0 }
  const allDay = params.VALUE === 'DATE' || !m[4]
  const tz = allDay ? LOCAL : m[7] ? 'UTC' : resolveTz(params.TZID)
  return { wall, tz, allDay }
}

function unescapeText(s: string): string {
  return s.replace(/\\n/gi, '\n').replace(/\\,/g, ',').replace(/\\;/g, ';').replace(/\\\\/g, '\\')
}

/** «PT1H30M», «P1D», «P2W» → мс */
function parseDuration(v: string): number {
  const m = v.match(/^([+-])?P(?:(\d+)W)?(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?)?$/)
  if (!m) return 0
  const ms = ((+(m[2] || 0) * 7 + +(m[3] || 0)) * 86400 + +(m[4] || 0) * 3600 + +(m[5] || 0) * 60 + +(m[6] || 0)) * 1000
  return m[1] === '-' ? -ms : ms
}

interface RawEvent {
  props: Record<string, { value: string; params: Record<string, string> }>
  exdates: string[]
}

function parseLine(line: string): { name: string; params: Record<string, string>; value: string } | null {
  // Двоеточие внутри кавычек параметров не считается разделителем
  let inQ = false
  let i = 0
  for (; i < line.length; i++) {
    const c = line[i]
    if (c === '"') inQ = !inQ
    else if (c === ':' && !inQ) break
  }
  if (i >= line.length) return null
  const head = line.slice(0, i)
  const value = line.slice(i + 1)
  const [name, ...rest] = head.split(';')
  const params: Record<string, string> = {}
  for (const p of rest) {
    const eq = p.indexOf('=')
    if (eq > 0) params[p.slice(0, eq).toUpperCase()] = p.slice(eq + 1).replace(/^"|"$/g, '')
  }
  return { name: name.toUpperCase(), params, value }
}

function readEvents(text: string): RawEvent[] {
  const lines = text.replace(/\r\n/g, '\n').replace(/\n[ \t]/g, '').split('\n')
  const out: RawEvent[] = []
  let cur: RawEvent | null = null
  let depth = 0 // вложенные блоки внутри VEVENT (VALARM)
  for (const raw of lines) {
    const line = raw.trimEnd()
    if (!line) continue
    if (line === 'BEGIN:VEVENT') {
      cur = { props: {}, exdates: [] }
      depth = 0
      continue
    }
    if (!cur) continue
    if (line.startsWith('BEGIN:')) {
      depth++
      continue
    }
    if (line.startsWith('END:')) {
      if (line === 'END:VEVENT' && depth === 0) {
        out.push(cur)
        cur = null
      } else depth = Math.max(0, depth - 1)
      continue
    }
    if (depth > 0) continue
    const p = parseLine(line)
    if (!p) continue
    if (p.name === 'EXDATE') {
      for (const v of p.value.split(',')) cur.exdates.push(`${v};${p.params.TZID ?? ''};${p.params.VALUE ?? ''}`)
    } else if (!cur.props[p.name]) cur.props[p.name] = { value: p.value, params: p.params }
  }
  return out
}

const DAY_CODES = ['SU', 'MO', 'TU', 'WE', 'TH', 'FR', 'SA']

/** Дата +n дней в «настенном» календаре (без часовых поясов) */
function addDays(w: Wall, n: number): Wall {
  const d = new Date(Date.UTC(w.y, w.m - 1, w.d + n))
  return { ...w, y: d.getUTCFullYear(), m: d.getUTCMonth() + 1, d: d.getUTCDate() }
}
const dow = (w: Wall) => new Date(Date.UTC(w.y, w.m - 1, w.d)).getUTCDay()
const daysInMonth = (y: number, m: number) => new Date(Date.UTC(y, m, 0)).getUTCDate()

/** n-й день недели месяца (n < 0 — с конца) */
function nthWeekday(y: number, m: number, wd: number, n: number): number | null {
  const dim = daysInMonth(y, m)
  if (n > 0) {
    const first = new Date(Date.UTC(y, m - 1, 1)).getUTCDay()
    const d = 1 + ((wd - first + 7) % 7) + (n - 1) * 7
    return d <= dim ? d : null
  }
  const last = new Date(Date.UTC(y, m - 1, dim)).getUTCDay()
  const d = dim - ((last - wd + 7) % 7) + (n + 1) * 7
  return d >= 1 ? d : null
}

/** Все даты начала (настенное время) по RRULE, по возрастанию, в пределах toMs */
function expandRule(rule: string, start: DateProp, toMs: number): Wall[] {
  const r: Record<string, string> = {}
  for (const part of rule.split(';')) {
    const [k, v] = part.split('=')
    if (k && v) r[k.toUpperCase()] = v
  }
  const freq = r.FREQ
  const interval = Math.max(1, parseInt(r.INTERVAL || '1', 10) || 1)
  const count = r.COUNT ? parseInt(r.COUNT, 10) : Infinity
  let untilMs = Infinity
  if (r.UNTIL) {
    const u = parseDateValue(r.UNTIL, {})
    if (u) untilMs = u.allDay ? wallToMs({ ...u.wall, h: 23, mi: 59, s: 59 }, start.tz) : wallToMs(u.wall, u.tz)
  }
  const limit = Math.min(toMs, untilMs)
  const byDay = (r.BYDAY || '').split(',').filter(Boolean).map((x) => {
    const m = x.match(/^([+-]?\d+)?([A-Z]{2})$/)
    return m ? { n: m[1] ? parseInt(m[1], 10) : 0, wd: DAY_CODES.indexOf(m[2]) } : null
  }).filter((x): x is { n: number; wd: number } => !!x && x.wd >= 0)
  const byMonthDay = (r.BYMONTHDAY || '').split(',').filter(Boolean).map((x) => parseInt(x, 10))
  const byMonth = (r.BYMONTH || '').split(',').filter(Boolean).map((x) => parseInt(x, 10))
  const s = start.wall
  const out: Wall[] = []
  let produced = 0
  const push = (w: Wall): boolean => {
    const ms = wallToMs(w, start.tz)
    if (ms < wallToMs(s, start.tz)) return true
    if (ms > limit || produced >= count) return false
    out.push(w)
    produced++
    return true
  }
  const MAX = 5000
  if (freq === 'DAILY') {
    for (let i = 0; i < MAX; i++) {
      const w = addDays(s, i * interval)
      if (byMonth.length && !byMonth.includes(w.m)) continue
      if (byDay.length && !byDay.some((b) => b.wd === dow(w))) continue
      if (!push(w)) break
    }
  } else if (freq === 'WEEKLY') {
    const days = byDay.length ? byDay.map((b) => b.wd) : [dow(s)]
    // начало недели — понедельник (WKST по умолчанию MO)
    const weekStart = addDays(s, -((dow(s) + 6) % 7))
    loop: for (let k = 0; k < MAX; k++) {
      const ws = addDays(weekStart, k * 7 * interval)
      const week = days.map((wd) => addDays(ws, (wd + 6) % 7)).sort((a, b) => wallToMs(a, start.tz) - wallToMs(b, start.tz))
      for (const w of week) if (!push(w)) break loop
    }
  } else if (freq === 'MONTHLY') {
    loop: for (let k = 0; k < MAX; k++) {
      const total = s.m - 1 + k * interval
      const y = s.y + Math.floor(total / 12)
      const m = (total % 12) + 1
      let days: number[] = []
      if (byDay.length) days = byDay.map((b) => (b.n ? nthWeekday(y, m, b.wd, b.n) : null)).filter((d): d is number => d !== null)
      else if (byMonthDay.length) days = byMonthDay.map((d) => (d < 0 ? daysInMonth(y, m) + d + 1 : d)).filter((d) => d >= 1 && d <= daysInMonth(y, m))
      else if (s.d <= daysInMonth(y, m)) days = [s.d]
      for (const d of days.sort((a, b) => a - b)) if (!push({ ...s, y, m, d })) break loop
      if (wallToMs({ ...s, y, m, d: 1 }, start.tz) > limit) break
    }
  } else if (freq === 'YEARLY') {
    const months = byMonth.length ? byMonth : [s.m]
    loop: for (let k = 0; k < MAX; k++) {
      const y = s.y + k * interval
      for (const m of months) {
        let days: number[]
        if (byDay.length) days = byDay.map((b) => (b.n ? nthWeekday(y, m, b.wd, b.n) : null)).filter((d): d is number => d !== null)
        else days = s.d <= daysInMonth(y, m) ? [byMonthDay[0] ?? s.d] : []
        for (const d of days) if (!push({ ...s, y, m, d })) break loop
      }
      if (wallToMs({ ...s, y, m: 1, d: 1 }, start.tz) > limit) break
    }
  } else {
    push(s)
  }
  return out
}

/**
 * Разбирает .ics и возвращает экземпляры событий, пересекающиеся с окном [fromMs, toMs].
 */
export function parseIcs(text: string, sourceId: string, fromMs: number, toMs: number): ExtEvent[] {
  const raw = readEvents(text)
  const overrides = new Map<string, RawEvent>() // uid|recurrence-id(ms) → событие-переопределение
  const masters: RawEvent[] = []
  for (const ev of raw) {
    const rid = ev.props['RECURRENCE-ID']
    if (rid && ev.props.UID) {
      const d = parseDateValue(rid.value, rid.params)
      if (d) overrides.set(`${ev.props.UID.value}|${wallToMs(d.wall, d.tz)}`, ev)
    } else masters.push(ev)
  }

  const out: ExtEvent[] = []
  const emit = (ev: RawEvent, startMs: number, durMs: number, allDay: boolean, key: string) => {
    if ((ev.props.STATUS?.value || '').toUpperCase() === 'CANCELLED') return
    const endMs = startMs + Math.max(durMs, 0)
    if (endMs < fromMs || startMs > toMs) return
    const p = ev.props
    out.push({
      id: `${sourceId}:${key}:${startMs}`,
      sourceId,
      title: unescapeText(p.SUMMARY?.value ?? '').trim() || '—',
      start: startMs,
      end: endMs,
      allDay,
      description: unescapeText(p.DESCRIPTION?.value ?? ''),
      location: unescapeText(p.LOCATION?.value ?? ''),
      url: (p.URL?.value ?? '').trim()
    })
  }

  for (const ev of masters) {
    const ds = ev.props.DTSTART
    if (!ds) continue
    const start = parseDateValue(ds.value, ds.params)
    if (!start) continue
    const startMs = wallToMs(start.wall, start.tz)
    let durMs = 0
    const de = ev.props.DTEND
    if (de) {
      const end = parseDateValue(de.value, de.params)
      if (end) durMs = wallToMs(end.wall, end.tz) - startMs
    } else if (ev.props.DURATION) durMs = parseDuration(ev.props.DURATION.value)
    else if (start.allDay) durMs = 86_400_000
    if (start.allDay && durMs <= 0) durMs = 86_400_000

    const uid = ev.props.UID?.value || `${startMs}-${ev.props.SUMMARY?.value ?? ''}`
    const rule = ev.props.RRULE?.value
    if (!rule) {
      emit(ev, startMs, durMs, start.allDay, uid)
      continue
    }
    const ex = new Set(
      ev.exdates.map((x) => {
        const [v, tzid, valueType] = x.split(';')
        const d = parseDateValue(v, { TZID: tzid, VALUE: valueType })
        return d ? (start.allDay ? wallToMs(d.wall, LOCAL) : wallToMs(d.wall, d.tz)) : NaN
      })
    )
    for (const w of expandRule(rule, start, toMs)) {
      const ms = wallToMs(w, start.tz)
      if (ex.has(ms)) continue
      const o = overrides.get(`${uid}|${ms}`)
      if (o) {
        const os = parseDateValue(o.props.DTSTART?.value ?? '', o.props.DTSTART?.params ?? {})
        if (!os) continue
        const oStart = wallToMs(os.wall, os.tz)
        const oe = o.props.DTEND ? parseDateValue(o.props.DTEND.value, o.props.DTEND.params) : null
        emit(o, oStart, oe ? wallToMs(oe.wall, oe.tz) - oStart : durMs, os.allDay, uid)
      } else emit(ev, ms, durMs, start.allDay, uid)
    }
  }
  // Переопределения, у которых нет основного события в файле
  for (const [k, o] of overrides) {
    const uid = k.split('|')[0]
    if (masters.some((m) => m.props.UID?.value === uid)) continue
    const os = parseDateValue(o.props.DTSTART?.value ?? '', o.props.DTSTART?.params ?? {})
    if (!os) continue
    const oStart = wallToMs(os.wall, os.tz)
    const oe = o.props.DTEND ? parseDateValue(o.props.DTEND.value, o.props.DTEND.params) : null
    emit(o, oStart, oe ? wallToMs(oe.wall, oe.tz) - oStart : 0, os.allDay, uid)
  }
  return out.sort((a, b) => a.start - b.start)
}

/** webcal:// → https:// */
export function normalizeIcsUrl(url: string): string {
  return url.trim().replace(/^webcals?:\/\//i, 'https://')
}
