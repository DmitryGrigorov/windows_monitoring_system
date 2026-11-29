// Производственный календарь. Какие дни нерабочие, перенесённые или сокращённые — берётся с isdayoff.ru
// (переносы утверждаются постановлением каждый год, поэтому их нельзя «вшить»). Формат ответа
// /api/getdata?year=YYYY&cc=ru&pre=1: строка из 365/366 цифр, по одной на день года:
// 0 — рабочий, 1 — нерабочий (выходной/праздник), 2 — сокращённый предпраздничный.
// Здесь хранятся только названия государственных праздников — они фиксированы законом.
import type { ProductionCountry } from './config'

export type DayKind = 'holiday' | 'dayoff' | 'short' | 'workday'

export interface DayInfo {
  kind: DayKind
  /** Русская строка-ключ для tr() */
  name: string
}

/** Фиксированные праздники по странам: «ММ-ДД» → название */
const HOLIDAYS: Record<ProductionCountry, Record<string, string>> = {
  ru: {
    '01-01': 'Новогодние каникулы',
    '01-02': 'Новогодние каникулы',
    '01-03': 'Новогодние каникулы',
    '01-04': 'Новогодние каникулы',
    '01-05': 'Новогодние каникулы',
    '01-06': 'Новогодние каникулы',
    '01-07': 'Рождество Христово',
    '01-08': 'Новогодние каникулы',
    '02-23': 'День защитника Отечества',
    '03-08': 'Международный женский день',
    '05-01': 'Праздник Весны и Труда',
    '05-09': 'День Победы',
    '06-12': 'День России',
    '11-04': 'День народного единства'
  },
  by: {
    '01-01': 'Новый год',
    '01-02': 'Новый год',
    '01-07': 'Рождество Христово',
    '03-08': 'Международный женский день',
    '05-01': 'Праздник труда',
    '05-09': 'День Победы',
    '07-03': 'День Независимости',
    '11-07': 'День Октябрьской революции',
    '12-25': 'Рождество Христово (католическое)'
  },
  kz: {
    '01-01': 'Новый год',
    '01-02': 'Новый год',
    '01-07': 'Рождество Христово',
    '03-08': 'Международный женский день',
    '03-21': 'Наурыз мейрамы',
    '03-22': 'Наурыз мейрамы',
    '03-23': 'Наурыз мейрамы',
    '05-01': 'Праздник единства народа Казахстана',
    '05-07': 'День защитника Отечества',
    '05-09': 'День Победы',
    '07-06': 'День столицы',
    '08-30': 'День Конституции',
    '10-25': 'День Республики',
    '12-16': 'День Независимости'
  },
  uz: {
    '01-01': 'Новый год',
    '03-08': 'Международный женский день',
    '03-21': 'Навруз',
    '05-09': 'День памяти и почестей',
    '09-01': 'День независимости',
    '10-01': 'День учителей и наставников',
    '12-08': 'День Конституции'
  }
}

export const PRODUCTION_COUNTRIES: { code: ProductionCountry; name: string }[] = [
  { code: 'ru', name: 'Россия' },
  { code: 'by', name: 'Беларусь' },
  { code: 'kz', name: 'Казахстан' },
  { code: 'uz', name: 'Узбекистан' }
]

export const productionUrl = (country: ProductionCountry, year: number) =>
  `https://isdayoff.ru/api/getdata?year=${year}&cc=${country}&pre=1`

/** Проверка ответа сервиса: только цифры, по одной на каждый день года */
export function validCodes(body: string, year: number): boolean {
  const days = (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0 ? 366 : 365
  return body.length === days && /^[0-9]+$/.test(body)
}

const pad = (n: number) => String(n).padStart(2, '0')

/**
 * Особые дни года: праздники, перенесённые выходные, рабочие субботы/воскресенья, сокращённые дни.
 * codes — ответ isdayoff (или null: тогда только фиксированные праздники, без переносов).
 */
export function classifyYear(year: number, country: ProductionCountry, codes: string | null, showShortened: boolean): Record<string, DayInfo> {
  const names = HOLIDAYS[country]
  const out: Record<string, DayInfo> = {}
  const d = new Date(year, 0, 1)
  for (let i = 0; d.getFullYear() === year; i++, d.setDate(d.getDate() + 1)) {
    const md = `${pad(d.getMonth() + 1)}-${pad(d.getDate())}`
    const key = `${year}-${md}`
    const weekend = d.getDay() === 0 || d.getDay() === 6
    const name = names[md]
    const code = codes ? codes[i] : name ? '1' : weekend ? '1' : '0'
    if (code === '1') {
      if (name) out[key] = { kind: 'holiday', name }
      else if (!weekend) out[key] = { kind: 'dayoff', name: 'Перенесённый выходной' }
    } else if (code === '2') {
      if (showShortened) out[key] = { kind: 'short', name: 'Сокращённый рабочий день' }
    } else if (code === '0' && weekend) {
      out[key] = { kind: 'workday', name: 'Рабочий день (перенос)' }
    } else if (name && codes) {
      // Праздник, который в этой стране не выходной (например, памятная дата)
      out[key] = { kind: 'short', name }
    }
  }
  return out
}
