// Модель Pomodoro: фазы, профили (пресеты и свои), состояние таймера и история сессий.
// Таймер хранит не «тики», а отметки времени: остаток = длительность − (накоплено + сейчас − момент старта).
// Поэтому отсчёт не дрейфует при нагрузке на CPU, а все окна показывают одно и то же.

export type PomoPhase = 'idle' | 'work' | 'short' | 'long' | 'flow' | 'flowBreak'

export interface PomoProfile {
  id: string
  name: string
  /** Минуты */
  work: number
  short: number
  long: number
  /** Рабочих сессий до длинного перерыва */
  cycles: number
  /** Flowtime: секундомер вверх, отдых = ratio % от отработанного */
  flow: boolean
  flowRatio: number
}

/** Встроенные пресеты (названия — ключи перевода) */
export const BUILTIN_PROFILES: PomoProfile[] = [
  { id: 'classic', name: 'Классика 25/5', work: 25, short: 5, long: 15, cycles: 4, flow: false, flowRatio: 20 },
  { id: 'deep50', name: 'Глубокая работа 50/10', work: 50, short: 10, long: 30, cycles: 4, flow: false, flowRatio: 20 },
  { id: 'deep90', name: 'Ультрадиан 90/20', work: 90, short: 20, long: 30, cycles: 2, flow: false, flowRatio: 20 },
  { id: 'flowtime', name: 'Flowtime (свободный поток)', work: 0, short: 0, long: 0, cycles: 4, flow: true, flowRatio: 20 }
]

export interface PomoTask {
  title: string
  tag: string
  /** Для задач из планировщика — чтобы отметить выполненной */
  dateKey?: string
  noteId?: string
}

export type PauseReason = '' | 'user' | 'lock' | 'afk' | 'suspend'

export interface PomodoroState {
  phase: PomoPhase
  running: boolean
  /** Момент последнего запуска/возобновления (мс) */
  startedAt: number
  /** Сколько мс фазы уже прошло до последней паузы */
  accumulated: number
  /** Длительность фазы (мс); 0 — отсчёт вверх (Flowtime) */
  duration: number
  /** Начало фазы — для лога в календарь */
  phaseStartedAt: number
  /** Завершённых рабочих сессий в текущем цикле (до длинного перерыва) */
  completedInSet: number
  task: PomoTask | null
  /** Завершённых сессий по текущей задаче */
  taskSessions: number
  pausedReason: PauseReason
  profileId: string
}

export const IDLE_STATE: PomodoroState = {
  phase: 'idle',
  running: false,
  startedAt: 0,
  accumulated: 0,
  duration: 0,
  phaseStartedAt: 0,
  completedInSet: 0,
  task: null,
  taskSessions: 0,
  pausedReason: '',
  profileId: 'classic'
}

/** Завершённая сессия фокуса (история и статистика) */
export interface PomoSession {
  start: number
  end: number
  /** Чистое время фокуса, мс */
  ms: number
  kind: 'work' | 'flow'
  title: string
  tag: string
}

export const isFocusPhase = (p: PomoPhase) => p === 'work' || p === 'flow'
export const isBreakPhase = (p: PomoPhase) => p === 'short' || p === 'long' || p === 'flowBreak'

export function elapsedMs(s: PomodoroState, now = Date.now()): number {
  return s.accumulated + (s.running ? Math.max(0, now - s.startedAt) : 0)
}

export function remainingMs(s: PomodoroState, now = Date.now()): number {
  return s.duration > 0 ? Math.max(0, s.duration - elapsedMs(s, now)) : 0
}

/** 0..1; для Flowtime — доля от «условного» часа */
export function progressOf(s: PomodoroState, now = Date.now()): number {
  if (s.phase === 'idle') return 0
  if (s.duration > 0) return Math.min(1, elapsedMs(s, now) / s.duration)
  return (elapsedMs(s, now) % 3_600_000) / 3_600_000
}

/** «24:15» (или «1:02:05» для длинных фаз) */
export function formatClock(ms: number): string {
  const total = Math.round(ms / 1000)
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const sec = total % 60
  const pad = (n: number) => String(n).padStart(2, '0')
  return h ? `${h}:${pad(m)}:${pad(sec)}` : `${pad(m)}:${pad(sec)}`
}

/** То, что показывать на циферблате: обратный отсчёт или секундомер (Flowtime) */
export function displayMs(s: PomodoroState, now = Date.now()): number {
  return s.duration > 0 ? remainingMs(s, now) : elapsedMs(s, now)
}

/** «Код-ревью #работа» → { title: 'Код-ревью', tag: 'работа' } */
export function parseTaskInput(raw: string): PomoTask {
  const tags = [...raw.matchAll(/#([\p{L}\p{N}_-]+)/gu)].map((m) => m[1])
  const title = raw.replace(/#[\p{L}\p{N}_-]+/gu, '').replace(/\s+/g, ' ').trim()
  return { title: title || (tags[0] ? `#${tags[0]}` : ''), tag: tags[0] ?? '' }
}

/** Подписи фаз (ключи перевода) */
export const PHASE_LABELS: Record<PomoPhase, string> = {
  idle: 'Готов к фокусу',
  work: 'Фокус',
  short: 'Короткий перерыв',
  long: 'Длинный перерыв',
  flow: 'Поток',
  flowBreak: 'Отдых после потока'
}
