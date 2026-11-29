// Локализация RU/EN. Ключ — русская строка, английский перевод берётся из словаря EN.
// Нет перевода — показываем русский текст (и scripts/check-i18n.mjs об этом сообщит).
// Ported from World Clock Widget: keys are Russian strings, EN holds translations.
// The language follows Material HUD (`src/i18n.ts`), so `setLang` here is a no-op.
import { EN } from './i18n-en'
import { getLang as hudLang } from '../i18n'

export type Lang = 'ru' | 'en'

export function setLang(_lang: unknown): void {}

export const getLang = (): Lang => hudLang()

/** Локаль для Intl: даты, дни недели, месяцы */
export const locale = (): string => (getLang() === 'en' ? 'en-US' : 'ru-RU')

/** tr('Заметок: {n}', { n: 3 }) */
export function tr(ru: string, params?: Record<string, string | number>): string {
  let s = getLang() === 'en' ? (EN[ru] ?? ru) : ru
  if (params) s = s.replace(/\{(\w+)\}/g, (_, k: string) => String(params[k] ?? ''))
  return s
}

/** Русские формы множественного числа: plural(5, 'час', 'часа', 'часов') */
export function plural(n: number, one: string, few: string, many: string): string {
  const m10 = n % 10
  const m100 = n % 100
  if (m10 === 1 && m100 !== 11) return one
  if (m10 >= 2 && m10 <= 4 && (m100 < 10 || m100 >= 20)) return few
  return many
}
