// Быстрый ввод задач на естественном языке (RU/EN):
//   «Созвон 20:30», «завтра в 15:00 отчёт», «пт 10:00-11:00 планёрка», «28.11 подать документы»,
//   «каждый понедельник 9:00 стендап», «купить молоко !!! #дом», «call at 3pm tomorrow #work».
// Распознанные части вырезаются из названия; что осталось — заголовок задачи.
import type { TaskRepeat } from './config'

export interface ParsedTask {
  title: string
  /** YYYY-MM-DD */
  dateKey: string
  time?: string
  endTime?: string
  priority?: 1 | 2 | 3
  tags: string[]
  repeat?: TaskRepeat
  /** Что именно распознано — для подсказки под полем ввода */
  found: { date: boolean; time: boolean }
}

const pad = (n: number) => String(n).padStart(2, '0')
const keyOf = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`

const WEEKDAYS: [RegExp, number][] = [
  [/^(пн|пон|понедельник[а-я]*|mon|monday)$/i, 1],
  [/^(вт|вто|вторник[а-я]*|tue|tues|tuesday)$/i, 2],
  [/^(ср|сре|сред[ауеы]|wed|wednesday)$/i, 3],
  [/^(чт|чет|четверг[а-я]*|thu|thur|thurs|thursday)$/i, 4],
  [/^(пт|пят|пятниц[ауеы]|fri|friday)$/i, 5],
  [/^(сб|суб|суббот[ауеы]|sat|saturday)$/i, 6],
  [/^(вс|вос|воскресенье|воскресенья|sun|sunday)$/i, 0]
]

const MONTHS: [RegExp, number][] = [
  [/^(янв|январ[ья]|jan|january)$/i, 0],
  [/^(фев|феврал[ья]|feb|february)$/i, 1],
  [/^(мар|марта?|mar|march)$/i, 2],
  [/^(апр|апрел[ья]|apr|april)$/i, 3],
  [/^(ма[йя]|may)$/i, 4],
  [/^(июн[ья]?|jun|june)$/i, 5],
  [/^(июл[ья]?|jul|july)$/i, 6],
  [/^(авг|августа?|aug|august)$/i, 7],
  [/^(сен|сент|сентябр[ья]|sep|sept|september)$/i, 8],
  [/^(окт|октябр[ья]|oct|october)$/i, 9],
  [/^(ноя|нояб|ноябр[ья]|nov|november)$/i, 10],
  [/^(дек|декабр[ья]|dec|december)$/i, 11]
]

/** «15:30», «15.30», «9», «3pm», «3:15 pm», «15ч» → «HH:MM» */
function parseTime(s: string): string | null {
  let m = s.match(/^(\d{1,2})(?:[:.](\d{2}))?\s*(am|pm)$/i)
  if (m) {
    let h = +m[1] % 12
    if (m[3].toLowerCase() === 'pm') h += 12
    return `${pad(h)}:${m[2] ?? '00'}`
  }
  m = s.match(/^(\d{1,2})[:.](\d{2})$/)
  if (m && +m[1] < 24 && +m[2] < 60) return `${pad(+m[1])}:${m[2]}`
  m = s.match(/^(\d{1,2})ч$/i)
  if (m && +m[1] < 24) return `${pad(+m[1])}:00`
  return null
}

export function parseTask(raw: string, today = new Date()): ParsedTask {
  // Скобки и запятые отделяем пробелами, чтобы «(Созвон 20:30)» и «20:30,» тоже распознавались
  let text = ` ${raw.trim().replace(/([()[\],;])/g, ' $1 ')} `
  const base = new Date(today.getFullYear(), today.getMonth(), today.getDate())
  let date: Date | null = null
  let time: string | undefined
  let endTime: string | undefined
  let priority: 1 | 2 | 3 | undefined
  let repeat: TaskRepeat | undefined
  const tags: string[] = []
  const cut = (re: RegExp) => {
    text = text.replace(re, ' ')
  }

  // #теги
  text = text.replace(/(^|\s)#([\p{L}\p{N}_-]+)/gu, (_, sp: string, t: string) => {
    tags.push(t)
    return sp
  })
  // !, !!, !!! — приоритет
  text = text.replace(/(^|\s)(!{1,3})(?=\s)/g, (_, sp: string, b: string) => {
    priority = b.length as 1 | 2 | 3
    return sp
  })

  // Повтор: «каждый день», «ежедневно», «по будням», «каждую неделю», «каждый понедельник», «every day», «weekly»…
  const rep: [RegExp, TaskRepeat][] = [
    [/\s(каждый\s+день|ежедневно|every\s*day|daily)\s/i, 'daily'],
    [/\s(по\s+будням|в\s+будни|weekdays|every\s+weekday)\s/i, 'weekdays'],
    [/\s(каждую\s+неделю|еженедельно|every\s+week|weekly)\s/i, 'weekly'],
    [/\s(каждый\s+месяц|ежемесячно|every\s+month|monthly)\s/i, 'monthly'],
    [/\s(каждый\s+год|ежегодно|every\s+year|yearly|annually)\s/i, 'yearly']
  ]
  for (const [re, r] of rep) {
    if (re.test(text)) {
      repeat = r
      cut(re)
      break
    }
  }
  // «каждый понедельник» / «every monday» — еженедельно с ближайшего такого дня
  const everyDay = text.match(/\s(кажд(?:ый|ую|ое)|every)\s+([\p{L}]+)\s/iu)
  if (everyDay) {
    const wd = WEEKDAYS.find(([re]) => re.test(everyDay[2]))
    if (wd) {
      repeat = 'weekly'
      const d = new Date(base)
      d.setDate(d.getDate() + ((wd[1] - d.getDay() + 7) % 7))
      date = d
      text = text.replace(everyDay[0], ' ')
    }
  }

  // Время: диапазон «10:00-11:30», «с 10 до 11», «в 15:30», «at 3pm», «15:30»
  const range = text.match(/\s(?:с\s+|from\s+)?(\d{1,2}(?:[:.]\d{2})?\s*(?:am|pm)?)\s*(?:-|–|—|до|to)\s*(\d{1,2}(?:[:.]\d{2})?\s*(?:am|pm)?)\s/i)
  if (range) {
    const r1 = range[1].replace(/\s+/g, '')
    const r2 = range[2].replace(/\s+/g, '')
    const a = parseTime(r1)
    const b = parseTime(r2)
    // «с 10 до 11» — часы без минут допустимы только с предлогами
    const a2 = a ?? (/^\d{1,2}$/.test(r1) && +r1 < 24 && /(с|from)\s/i.test(range[0]) ? `${pad(+r1)}:00` : null)
    const b2 = b ?? (/^\d{1,2}$/.test(r2) && +r2 < 24 && a2 ? `${pad(+r2)}:00` : null)
    if (a2 && b2) {
      time = a2
      endTime = b2
      text = text.replace(range[0], ' ')
    }
  }
  if (!time) {
    const m = text.match(/\s(?:в|во|at|@)\s+(\d{1,2}(?:[:.]\d{2})?\s*(?:am|pm)?)\s/i)
    const t = m ? parseTime(m[1].replace(/\s+/g, '')) ?? (/^\d{1,2}$/.test(m[1]) && +m[1] < 24 ? `${pad(+m[1])}:00` : null) : null
    if (m && t) {
      time = t
      text = text.replace(m[0], ' ')
    } else {
      const m2 = text.match(/\s(\d{1,2}[:.]\d{2}\s*(?:am|pm)?|\d{1,2}\s*(?:am|pm)|\d{1,2}ч)\s/i)
      const t2 = m2 ? parseTime(m2[1].replace(/\s+/g, '')) : null
      if (m2 && t2) {
        time = t2
        text = text.replace(m2[0], ' ')
      }
    }
  }

  // Дата: сегодня/завтра/послезавтра, «через 3 дня», день недели, «28.11», «28 ноября», «nov 28»
  if (!date) {
    const words: [RegExp, number][] = [
      [/\s(сегодня|today)\s/i, 0],
      [/\s(завтра|tomorrow|tmrw)\s/i, 1],
      [/\s(послезавтра|day\s+after\s+tomorrow)\s/i, 2]
    ]
    // послезавтра проверяем раньше «завтра»
    for (const [re, add] of [words[2], words[1], words[0]]) {
      if (re.test(text)) {
        date = new Date(base)
        date.setDate(date.getDate() + add)
        cut(re)
        break
      }
    }
  }
  if (!date) {
    const m = text.match(/\s(?:через|in)\s+(\d{1,3})\s*(дн[еяи]й?|день|days?|d|недел[юиь]|weeks?|w)\s/i)
    if (m) {
      date = new Date(base)
      date.setDate(date.getDate() + +m[1] * (/^(недел|week|w)/i.test(m[2]) ? 7 : 1))
      text = text.replace(m[0], ' ')
    }
  }
  if (!date) {
    const m = text.match(/\s(\d{1,2})[./](\d{1,2})(?:[./](\d{2,4}))?\s/)
    if (m && +m[1] >= 1 && +m[1] <= 31 && +m[2] >= 1 && +m[2] <= 12) {
      const y = m[3] ? (+m[3] < 100 ? 2000 + +m[3] : +m[3]) : base.getFullYear()
      date = new Date(y, +m[2] - 1, +m[1])
      if (!m[3] && date < base) date.setFullYear(y + 1)
      text = text.replace(m[0], ' ')
    }
  }
  if (!date) {
    // «5 декабря» или «dec 5»: перебираем все пары «число + слово» и «слово + число»
    const pairs = [...text.matchAll(/(?<=\s)(\d{1,2})\s+([\p{L}]+)(?=\s)/gu), ...text.matchAll(/(?<=\s)([\p{L}]+)\s+(\d{1,2})(?=\s)/gu)]
    for (const m of pairs) {
      const [dayStr, monStr] = /^\d/.test(m[1]) ? [m[1], m[2]] : [m[2], m[1]]
      const mon = MONTHS.find(([re]) => re.test(monStr))
      if (mon && +dayStr >= 1 && +dayStr <= 31) {
        date = new Date(base.getFullYear(), mon[1], +dayStr)
        if (date < base) date.setFullYear(base.getFullYear() + 1)
        text = text.replace(m[0], ' ')
        break
      }
    }
  }
  if (!date) {
    const tokens = text.trim().split(/\s+/)
    for (const tok of tokens) {
      const wd = WEEKDAYS.find(([re]) => re.test(tok))
      if (wd) {
        const d = new Date(base)
        const diff = (wd[1] - d.getDay() + 7) % 7
        d.setDate(d.getDate() + (diff === 0 ? 7 : diff))
        date = d
        text = text.replace(new RegExp(`\\s(?:в|во|on|next)?\\s*${tok}\\s`, 'i'), ' ')
        break
      }
    }
  }

  const title = text
    .replace(/\(\s*\)|\[\s*\]/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/([([])\s+/g, '$1')
    .replace(/\s+([)\],;])/g, '$1')
    .trim()
  return {
    title,
    dateKey: keyOf(date ?? base),
    ...(time ? { time } : {}),
    ...(endTime ? { endTime } : {}),
    ...(priority ? { priority } : {}),
    ...(repeat ? { repeat } : {}),
    tags,
    found: { date: !!date, time: !!time }
  }
}
