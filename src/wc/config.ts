// Types of the World Clock modules ported into Material HUD (calendar, tasks, Pomodoro).
// `AppConfig` here is the subset these modules read; `wcConfig()` in ../planner/data.ts builds it
// from the Material HUD config.

export type ProductionCountry = 'ru' | 'by' | 'kz' | 'uz'

/** Внешний календарь: подписка на .ics (Google, Outlook, iCloud, Яндекс и т.п.) */
export interface CalendarSource {
  id: string
  name: string
  url: string
  color: string
  enabled: boolean
}

export interface Note {
  id: string
  text: string
  done: boolean
  createdAt: number
  /** Время начала «HH:MM»; без него — задача на весь день */
  time?: string
  endTime?: string
  description?: string
  /** Приоритет: 1 — низкий, 2 — средний, 3 — высокий */
  priority?: 1 | 2 | 3
  tags?: string[]
  repeat?: TaskRepeat
  /** Для повторяющихся задач — даты (YYYY-MM-DD), в которые экземпляр выполнен */
  doneOn?: string[]
}

export type TaskRepeat = 'daily' | 'weekdays' | 'weekly' | 'monthly' | 'yearly'
export const TASK_REPEATS: TaskRepeat[] = ['daily', 'weekdays', 'weekly', 'monthly', 'yearly']

export type NotesData = Record<string, Note[]>

export interface CalendarConfig {
  /** 1 — неделя с понедельника, 0 — с воскресенья */
  weekStart: 0 | 1
  showWeekNumbers: boolean
  showAdjacent: boolean
  highlightWeekends: boolean
  eventColor: string
  weekendColor: string
  localEnabled: boolean
  localColor: string
  sources: CalendarSource[]
  syncMinutes: number
  production: { enabled: boolean; country: ProductionCountry; showShortened: boolean }
}

export interface NotificationsConfig {
  enabled: boolean
  leads: number[]
  dndUntil: number
  detectLinks: boolean
}

export interface AppConfig {
  calendar: CalendarConfig
  notifications: NotificationsConfig
  view: { agendaHorizon: 'today' | '3days' | 'week' }
}
