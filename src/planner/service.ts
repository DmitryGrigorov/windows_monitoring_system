// Planner background service. Runs once, in the band window (it is always alive), and owns:
//  - the Pomodoro engine (port of World Clock src/main/pomodoro-engine.ts) + its sounds;
//  - calendar sync (port of src/main/calendar-sync.ts): .ics subscriptions and isdayoff.ru;
//  - the events snapshot every window shows.
// Protocol (Tauri events, all windows):
//   pomodoro-cmd {cmd, task}  → engine;  pomodoro-changed (PomodoroState) ←;  pomodoro-get → re-broadcast
//   pomodoro-clear-history    → engine
//   events-changed (EventsSnapshot) ←;  events-get → re-broadcast;  calendar-sync → sync now, then calendar-synced
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { Config, DEFAULT_CONFIG, normalizeConfig } from "../config";
import type { CalendarSource, Note, ProductionCountry } from "../wc/config";
import { dateKey, itemsForDay, type AgendaItem, type EventsSnapshot, type NotifyCard, type SourceStatus } from "../wc/events";
import { normalizeIcsUrl, parseIcs, type ExtEvent } from "../wc/ics";
import { classifyYear, productionUrl, validCodes, type DayInfo } from "../wc/production";
import { elapsedMs, IDLE_STATE, isBreakPhase, isFocusPhase, remainingMs, type PauseReason, type PomoPhase, type PomoSession, type PomoTask, type PomodoroState } from "../wc/pomodoro";
import { tr } from "../wc/i18n";
import { sound, type AmbientKind } from "../wc/audio";
import { activeProfile, setLocalPomodoro, type PomoCmdPayload, type PomoCommand, type PomoPersisted } from "./pomodoro";
import { cleanNotes, mutateNotes, readNotes, setLocalSnapshot, wcConfig } from "./data";

let cfg: Config = DEFAULT_CONFIG;
let started = false;

export function startPlannerService(): void {
  if (started) return;
  started = true;
  void init().catch((e) => console.error("planner service", e));
}

async function init() {
  cfg = normalizeConfig(await invoke<unknown>("get_config"));
  await listen<unknown>("config-changed", (e) => {
    const prev = cfg;
    cfg = normalizeConfig(e.payload);
    onConfig(prev, cfg);
  });

  // ---- Pomodoro
  await engine.load();
  await listen<PomoCmdPayload>("pomodoro-cmd", (e) => {
    if (!cfg.pomodoro.enabled) return;
    engine.command(e.payload.cmd, e.payload.task);
  });
  await listen("pomodoro-get", () => engine.broadcast());
  await listen("pomodoro-clear-history", () => engine.clearHistory());
  engine.attachSystem();
  engine.finishIfExpired();
  engine.broadcast();

  // ---- Calendar
  notes = await readNotes();
  await sync.load();
  await listen<{ name: string; data: unknown }>("store-changed", (e) => {
    if (e.payload.name === "notes") {
      notes = cleanNotes(e.payload.data);
      broadcastEvents();
    }
  });
  await listen("events-get", () => broadcastEvents(true));
  await listen("calendar-sync", async () => {
    await sync.syncAll(true);
    void emit("calendar-synced");
  });
  broadcastEvents(true);
  void sync.syncAll();
  sync.schedule();

  // ---- Reminders (cards in the `notify` window)
  await listen("notify-get", () => reminders.broadcast());
  await listen<{ id: string; action: NotifyAction }>("notify-action", (e) => reminders.action(e.payload.id, e.payload.action));
  await listen<{ title?: string }>("notify-test", (e) => reminders.test(e.payload?.title || tr("Пример напоминания")));
  reminders.start();
}

function onConfig(prev: Config, next: Config) {
  const pc = prev.calendar;
  const nc = next.calendar;
  const sourcesChanged = JSON.stringify(pc.sources) !== JSON.stringify(nc.sources);
  const prodChanged = JSON.stringify(pc.production) !== JSON.stringify(nc.production);
  if (sourcesChanged) {
    const changed = sync.prune();
    for (const id of changed) {
      const s = nc.sources.find((x) => x.id === id);
      if (s?.enabled && s.url) void sync.syncSource(s);
    }
    // A source that was switched on but has no cache yet
    for (const s of nc.sources) {
      const was = pc.sources.find((x) => x.id === s.id);
      if (s.enabled && was && !was.enabled && !sync.has(s.id)) void sync.syncSource(s);
    }
  }
  if (prodChanged && nc.production.enabled) void sync.syncProduction(nc.production.country);
  if (pc.syncMinutes !== nc.syncMinutes) sync.schedule();
  if (sourcesChanged || prodChanged || JSON.stringify(prev.notifications) !== JSON.stringify(next.notifications)) broadcastEvents();
  // Pomodoro: switched off → stop the timer; ambient follows the settings
  if (prev.pomodoro.enabled && !next.pomodoro.enabled && engine.state.phase !== "idle") engine.reset();
  updateAmbient();
}

// ================================================================ events snapshot

let notes: EventsSnapshot["notes"] = {};
let eventsTimer: number | undefined;

function broadcastEvents(now = false) {
  window.clearTimeout(eventsTimer);
  const send = () => {
    const s = sync.snapshot(notes);
    setLocalSnapshot(s);
    void emit("events-changed", s);
  };
  if (now) send();
  else eventsTimer = window.setTimeout(send, 120);
}

// ================================================================ calendar sync

interface CacheFile {
  sources: Record<string, { url: string; lastSync: number; error: string; events: ExtEvent[] }>;
  production: Record<string, { codes: string; fetchedAt: number }>;
}

const WEEK = 7 * 86_400_000;

async function fetchText(url: string): Promise<string> {
  return await invoke<string>("http_get", { url });
}

const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

class CalendarSync {
  private cache: CacheFile = { sources: {}, production: {} };
  private timer: number | undefined;
  private saveTimer: number | undefined;
  private syncing = new Set<string>();
  private prodErrors = new Map<string, string>();

  async load() {
    try {
      const raw = await invoke<Partial<CacheFile> | null>("store_read", { name: "calendar-cache" });
      if (raw && typeof raw === "object") this.cache = { sources: raw.sources ?? {}, production: raw.production ?? {} };
    } catch (e) {
      console.error("calendar-cache", e);
    }
  }

  has(id: string) {
    return !!this.cache.sources[id];
  }

  /** Window in which repeating events are expanded. */
  private window(): [number, number] {
    const now = Date.now();
    return [now - 60 * 86_400_000, now + 400 * 86_400_000];
  }

  async syncSource(src: CalendarSource): Promise<void> {
    if (this.syncing.has(src.id)) return;
    this.syncing.add(src.id);
    const prev = this.cache.sources[src.id];
    try {
      const text = await fetchText(normalizeIcsUrl(src.url));
      if (!/BEGIN:VCALENDAR/i.test(text)) throw new Error("not an iCalendar (.ics) file");
      const [from, to] = this.window();
      this.cache.sources[src.id] = { url: src.url, lastSync: Date.now(), error: "", events: parseIcs(text, src.id, from, to) };
    } catch (err) {
      // Keep the last good events, only mark the error
      this.cache.sources[src.id] = { url: src.url, lastSync: prev?.lastSync ?? 0, error: errText(err), events: prev?.url === src.url ? prev.events : [] };
    } finally {
      this.syncing.delete(src.id);
      this.scheduleSave();
      broadcastEvents();
    }
  }

  async syncProduction(country: ProductionCountry, force = false): Promise<void> {
    const y = new Date().getFullYear();
    await Promise.all(
      [y, y + 1].map(async (year) => {
        const key = `${country}-${year}`;
        const hit = this.cache.production[key];
        if (hit && !force && Date.now() - hit.fetchedAt < WEEK) return;
        try {
          const body = (await fetchText(productionUrl(country, year))).trim();
          if (!validCodes(body, year)) throw new Error(`unexpected response: ${body.slice(0, 20)}`);
          this.cache.production[key] = { codes: body, fetchedAt: Date.now() };
          this.prodErrors.delete(key);
        } catch (err) {
          this.prodErrors.set(key, errText(err));
        }
      }),
    );
    this.scheduleSave();
    broadcastEvents();
  }

  async syncAll(force = false): Promise<void> {
    const jobs: Promise<void>[] = cfg.calendar.sources.filter((s) => s.enabled && s.url).map((s) => this.syncSource(s));
    if (cfg.calendar.production.enabled) jobs.push(this.syncProduction(cfg.calendar.production.country, force));
    await Promise.all(jobs);
  }

  schedule() {
    window.clearInterval(this.timer);
    this.timer = window.setInterval(() => void this.syncAll(), Math.max(5, cfg.calendar.syncMinutes) * 60_000);
  }

  /** Drop removed subscriptions; returns ids that are new or whose URL changed. */
  prune(): string[] {
    const changed: string[] = [];
    for (const id of Object.keys(this.cache.sources)) {
      const src = cfg.calendar.sources.find((s) => s.id === id);
      if (!src) delete this.cache.sources[id];
      else if (src.url !== this.cache.sources[id].url) changed.push(id);
    }
    for (const s of cfg.calendar.sources) if (!this.cache.sources[s.id]) changed.push(s.id);
    this.scheduleSave();
    return changed;
  }

  snapshot(n: EventsSnapshot["notes"]): EventsSnapshot {
    const enabled = new Set(cfg.calendar.sources.filter((s) => s.enabled).map((s) => s.id));
    const external: ExtEvent[] = [];
    const sources: SourceStatus[] = [];
    for (const s of cfg.calendar.sources) {
      const c = this.cache.sources[s.id];
      sources.push({ id: s.id, lastSync: c?.lastSync ?? 0, error: c?.error ?? "", count: c?.events.length ?? 0 });
      if (c && enabled.has(s.id)) external.push(...c.events);
    }
    const days: Record<string, DayInfo> = {};
    const production: EventsSnapshot["production"] = [];
    const p = cfg.calendar.production;
    if (p.enabled) {
      const y = new Date().getFullYear();
      for (const year of [y - 1, y, y + 1]) {
        const key = `${p.country}-${year}`;
        const codes = this.cache.production[key]?.codes ?? null;
        Object.assign(days, classifyYear(year, p.country, codes, p.showShortened));
        if (year >= y) production.push({ year, ok: !!codes, error: this.prodErrors.get(key) ?? "" });
      }
    }
    return { notes: n, external, days, sources, production };
  }

  private scheduleSave() {
    window.clearTimeout(this.saveTimer);
    this.saveTimer = window.setTimeout(() => {
      invoke("store_write", { name: "calendar-cache", data: this.cache }).catch((e) => console.error("calendar-cache write", e));
    }, 800);
  }
}

const sync = new CalendarSync();

// ================================================================ Pomodoro engine

const HISTORY_DAYS = 120;

/**
 * Timestamps (startedAt + accumulated) are the source of truth, not a tick counter: setTimeout only
 * wakes the engine near the end of the phase and re-checks the remainder against Date.now().
 */
class PomodoroEngine {
  state: PomodoroState = { ...IDLE_STATE };
  history: PomoSession[] = [];
  private timer: number | undefined;
  private saveTimer: number | undefined;
  private lastTick = Date.now();
  private expired = false;

  /** Called once after load: count the session / go to the next phase for a phase that ended meanwhile. */
  finishIfExpired() {
    if (!this.expired) return;
    this.expired = false;
    this.finish(true);
  }

  async load() {
    try {
      const raw = await invoke<Partial<PomoPersisted> | null>("store_read", { name: "pomodoro" });
      if (!raw) return;
      this.history = Array.isArray(raw.history) ? raw.history.filter((x) => x && typeof x.start === "number") : [];
      if (raw.state && typeof raw.state.phase === "string") {
        // After a restart the timer does not keep running by itself — restore it paused
        const s = { ...IDLE_STATE, ...raw.state };
        if (s.phase !== "idle" && s.duration > 0 && elapsedMs(s) >= s.duration) {
          // The phase ran out while the window was closed: finish it properly after load
          s.accumulated = s.duration;
          s.running = false;
          this.expired = true;
        } else if (s.running) {
          s.accumulated = elapsedMs(s);
          s.running = false;
          s.pausedReason = "user";
        }
        this.state = s;
      }
    } catch (e) {
      console.error("pomodoro store", e);
    }
  }

  // ---------------------------------------------------------------- system: AFK and sleep
  attachSystem() {
    // There is no lock/suspend event in the WebView: idle_secs covers AFK (and a locked screen),
    // a gap between ticks means the PC slept — that time is not counted as focus.
    window.setInterval(() => void this.checkSystem(), 10_000);
  }

  private async checkSystem() {
    const now = Date.now();
    const gap = now - this.lastTick;
    this.lastTick = now;
    const s = this.state;
    // 3 min: well above the 1-minute timer throttling Chromium may apply to background pages
    if (gap > 180_000 && s.running && isFocusPhase(s.phase)) {
      const slept = gap - 10_000;
      this.state = { ...s, startedAt: s.startedAt + slept };
      this.emit();
    }
    let idleSec = 0;
    try {
      idleSec = await invoke<number>("idle_secs");
    } catch {
      return;
    }
    const st = this.state;
    const pm = cfg.pomodoro;
    if (st.running && isFocusPhase(st.phase) && pm.pauseOnAfk && idleSec >= pm.afkMinutes * 60) {
      // Idle time is not focus — subtract it
      this.pause("afk");
      this.state = { ...this.state, accumulated: Math.max(0, this.state.accumulated - idleSec * 1000) };
      this.emit();
    } else if (!st.running && st.pausedReason === "afk" && idleSec < 5) {
      this.resume();
    }
  }

  // ---------------------------------------------------------------- commands
  command(cmd: PomoCommand, task?: PomoTask | null) {
    switch (cmd) {
      case "start":
        if (task !== undefined) this.setTask(task, false);
        if (this.state.phase === "idle") this.begin(this.focusPhase(), true);
        else if (!this.state.running) this.resume();
        else this.emit();
        break;
      case "toggle":
        if (this.state.phase === "idle") this.begin(this.focusPhase(), true);
        else if (this.state.running) this.pause("user");
        else this.resume();
        break;
      case "pause":
        this.pause("user");
        break;
      case "resume":
        this.resume();
        break;
      case "reset":
        this.reset();
        break;
      case "skip":
        this.finish(false);
        break;
      case "stopFlow":
        if (this.state.phase === "flow") this.finish(true);
        break;
      case "setTask":
        this.setTask(task ?? null, true);
        break;
      case "focus":
        // Simple card: "Focus" / "Break" prepare the phase paused, ▶ starts it
        if (this.state.phase === "idle" || !isFocusPhase(this.state.phase)) this.begin(this.focusPhase(), false);
        break;
      case "break":
        if (!isBreakPhase(this.state.phase)) this.begin("short", false);
        break;
      case "plus":
      case "minus":
        this.adjust(cmd === "plus" ? 1 : -1);
        break;
    }
  }

  /** ± to the current phase: 5-minute steps (1 minute for short phases), never below 1 min or the elapsed time. */
  private adjust(dir: 1 | -1) {
    if (this.state.phase === "idle") this.begin(this.focusPhase(), false);
    const s = this.state;
    if (s.duration <= 0) return;
    const min = Math.round(s.duration / 60_000);
    const step = min > 10 || (dir > 0 && min >= 10) ? 5 : 1;
    const target = dir > 0 ? (min % step ? Math.ceil(min / step) * step : min + step) : min % step ? Math.floor(min / step) * step : min - step;
    const next = Math.max(1, Math.min(240, target)) * 60_000;
    if (next <= elapsedMs(s) + 30_000 && dir < 0) return;
    this.state = { ...s, duration: next };
    this.emit();
  }

  private focusPhase(): PomoPhase {
    return activeProfile(cfg).flow ? "flow" : "work";
  }

  private phaseDuration(phase: PomoPhase): number {
    const p = activeProfile(cfg);
    const min = phase === "work" ? p.work : phase === "short" ? p.short : phase === "long" ? p.long : 0;
    return min * 60_000;
  }

  private begin(phase: PomoPhase, running: boolean, duration = this.phaseDuration(phase)) {
    const now = Date.now();
    this.state = {
      ...this.state,
      phase,
      running,
      startedAt: now,
      accumulated: 0,
      duration,
      phaseStartedAt: now,
      pausedReason: running ? "" : "user",
      profileId: cfg.pomodoro.profileId,
    };
    this.emit();
  }

  private pause(reason: PauseReason) {
    if (!this.state.running) return;
    this.state = { ...this.state, running: false, accumulated: elapsedMs(this.state), pausedReason: reason };
    this.emit();
  }

  private resume() {
    if (this.state.running || this.state.phase === "idle") return;
    this.state = { ...this.state, running: true, startedAt: Date.now(), pausedReason: "" };
    this.emit();
  }

  reset() {
    this.state = { ...IDLE_STATE, task: this.state.task, taskSessions: this.state.taskSessions, profileId: cfg.pomodoro.profileId };
    this.emit();
  }

  private setTask(task: PomoTask | null, emitNow: boolean) {
    const same = task && this.state.task && task.title === this.state.task.title && task.noteId === this.state.task.noteId;
    this.state = { ...this.state, task: task && (task.title || task.tag) ? task : null, taskSessions: same ? this.state.taskSessions : 0 };
    if (emitNow) this.emit();
  }

  /** Finish the phase (timer, "Skip" or "Stop" in Flowtime) and go to the next one. */
  private finish(countIt: boolean) {
    const s = this.state;
    if (s.phase === "idle") return;
    const p = activeProfile(cfg);
    const now = Date.now();
    const worked = elapsedMs(s, now);
    let next: PomoPhase = "idle";
    let nextDuration = 0;
    let running = false;

    if (isFocusPhase(s.phase)) {
      if (countIt && worked >= 60_000) {
        const session: PomoSession = { start: s.phaseStartedAt, end: now, ms: worked, kind: s.phase === "flow" ? "flow" : "work", title: s.task?.title ?? "", tag: s.task?.tag ?? "" };
        this.history.push(session);
        this.state = { ...this.state, completedInSet: s.phase === "work" ? s.completedInSet + 1 : s.completedInSet, taskSessions: s.taskSessions + 1 };
        void onSession(session, this.state);
      }
      if (s.phase === "flow") {
        next = "flowBreak";
        nextDuration = Math.max(60_000, Math.round((worked * p.flowRatio) / 100 / 60_000) * 60_000);
      } else {
        const long = this.state.completedInSet > 0 && this.state.completedInSet % p.cycles === 0;
        next = long ? "long" : "short";
        nextDuration = this.phaseDuration(next);
      }
      running = cfg.pomodoro.autoStartBreaks;
    } else {
      if (s.phase === "long") this.state = { ...this.state, completedInSet: 0 };
      next = this.focusPhase();
      nextDuration = this.phaseDuration(next);
      running = cfg.pomodoro.autoStartWork;
    }
    playChime(cfg.pomodoro.sound);
    this.begin(next, running, nextDuration);
  }

  /** Phase end check against real time. */
  check() {
    const s = this.state;
    if (s.running && s.duration > 0 && remainingMs(s) <= 0) this.finish(true);
  }

  private schedule() {
    window.clearTimeout(this.timer);
    const s = this.state;
    if (!s.running || s.duration <= 0) return;
    // Wake slightly after the end; split long waits so OS timer accuracy does not matter
    const wait = Math.min(remainingMs(s) + 50, 60_000);
    this.timer = window.setTimeout(() => {
      this.check();
      this.schedule();
    }, wait);
  }

  broadcast() {
    setLocalPomodoro(this.state);
    void emit("pomodoro-changed", this.state);
  }

  private emit() {
    this.schedule();
    this.broadcast();
    updateAmbient();
    this.scheduleSave();
  }

  clearHistory() {
    this.history = [];
    this.scheduleSave();
  }

  private scheduleSave() {
    window.clearTimeout(this.saveTimer);
    this.saveTimer = window.setTimeout(() => {
      const cutoff = Date.now() - HISTORY_DAYS * 86_400_000;
      this.history = this.history.filter((x) => x.end >= cutoff);
      const data: PomoPersisted = { state: this.state, history: this.history };
      invoke("store_write", { name: "pomodoro", data }).catch((e) => console.error("pomodoro write", e));
    }, 500);
  }
}

const engine = new PomodoroEngine();

// ---------------------------------------------------------------- sounds

function playChime(kind: string) {
  if (kind === "none") return;
  try {
    sound.chime(kind, cfg.pomodoro.soundVolume / 100);
  } catch (e) {
    console.error("chime", e);
  }
}

/** Ambient noise: only while the timer runs (and, optionally, only in focus phases). */
function updateAmbient() {
  const pm = cfg.pomodoro;
  const s = engine.state;
  const on = pm.enabled && pm.ambient !== "off" && s.running && (!pm.ambientOnlyFocus || isFocusPhase(s.phase));
  try {
    sound.setAmbient(on ? (pm.ambient as AmbientKind) : "off", pm.ambientVolume / 100);
  } catch (e) {
    console.error("ambient", e);
  }
}

// ---------------------------------------------------------------- session → calendar

const hm = (ms: number) => {
  const d = new Date(ms);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
};

/** A completed focus session: log it to the planner (Time Blocking) and auto-complete the task after N sessions. */
async function onSession(session: PomoSession, s: PomodoroState) {
  const pm = cfg.pomodoro;
  const t = s.task;
  const n = pm.autoCompleteAfter;
  const complete = !!(t?.noteId && t.dateKey && n > 0 && s.taskSessions >= n);
  if (!pm.logToCalendar && !complete) return;
  await mutateNotes((notes) => {
    if (pm.logToCalendar) {
      const key = dateKey(new Date(session.start));
      const note: Note = {
        id: `pomo-${session.start.toString(36)}`,
        text: `🍅 ${session.title || tr("Фокус")}`,
        done: true,
        createdAt: Date.now(),
        time: hm(session.start),
        endTime: hm(session.end),
        description: [session.tag ? `#${session.tag}` : "", tr("Сессия фокуса: {n} мин", { n: Math.round(session.ms / 60_000) })].filter(Boolean).join(" · "),
      };
      notes[key] = [...(notes[key] ?? []).filter((x) => x.id !== note.id), note];
    }
    if (complete && t?.dateKey && t.noteId) {
      const list = notes[t.dateKey] ?? [];
      notes[t.dateKey] = list.map((x) => (x.id === t.noteId && !x.repeat ? { ...x, done: true } : x));
    }
  }).catch((e) => console.error("pomodoro → notes", e));
}

// ================================================================ reminders (port of World Clock src/main/reminders.ts)

export type NotifyAction = "dismiss" | "snooze" | "dismissAll";

const GRACE = 2 * 60_000;

/**
 * Every 20 s: cards N minutes before timed events (cfg.notifications.leads, 0 = at the start).
 * In "Do not disturb" nothing is shown (and nothing pops up later in a batch). Cards are broadcast
 * as `notify-cards`; the `notify` window (Notify.tsx) draws them and sends `notify-action`.
 */
class Reminders {
  cards: NotifyCard[] = [];
  private fired = new Set<string>();
  private snoozed = new Map<string, { item: AgendaItem; at: number }>();
  /** Reminders whose moment passed before this start are not shown again after a restart. */
  private readonly bootAt = Date.now();

  start() {
    window.setInterval(() => this.tick(), 20_000);
    window.setTimeout(() => this.tick(), 3000);
  }

  private muted(it: AgendaItem): boolean {
    const pm = cfg.pomodoro;
    const s = engine.state;
    return pm.enabled && pm.muteDuringFocus && s.running && isFocusPhase(s.phase) && !it.joinUrl;
  }

  private toCard(it: AgendaItem, lead: number): NotifyCard {
    const now = Date.now();
    return {
      id: `${it.id}|${lead}|${now}`,
      itemId: it.id,
      title: it.title,
      start: it.start ?? now,
      end: it.end ?? it.start ?? now,
      color: it.color,
      sourceName: it.sourceName,
      location: it.location,
      joinUrl: it.joinUrl,
      joinService: it.joinService,
      lead,
      createdAt: now,
    };
  }

  private push(card: NotifyCard) {
    this.cards = [...this.cards.filter((c) => c.itemId !== card.itemId), card].slice(-4);
    this.broadcast();
  }

  broadcast() {
    void emit("notify-cards", this.cards);
  }

  tick(now = Date.now()) {
    const n = cfg.notifications;
    const dnd = n.dndUntil > now;
    for (const [id, s] of this.snoozed) {
      if (now >= s.at) {
        this.snoozed.delete(id);
        if (!dnd && n.enabled) this.push(this.toCard(s.item, -1));
      }
    }
    if (!n.enabled) return;
    const wc = wcConfig(cfg);
    const snap = sync.snapshot(notes);
    const today = new Date(now);
    const keys = [dateKey(today), dateKey(new Date(today.getFullYear(), today.getMonth(), today.getDate() + 1))];
    for (const key of keys) {
      for (const it of itemsForDay(snap, wc, key)) {
        if (it.done || it.allDay || it.start === undefined) continue;
        for (const lead of n.leads) {
          const at = it.start - lead * 60_000;
          const k = `${it.id}|${it.start}|${lead}`;
          if (this.fired.has(k) || now < at || now - at > GRACE) continue;
          this.fired.add(k);
          if (at < this.bootAt - 30_000) continue; // already due before the app started
          if (!dnd && !this.muted(it)) this.push(this.toCard(it, lead));
        }
      }
    }
  }

  /** Sample card from the settings. */
  test(title: string) {
    const start = Date.now() + 5 * 60_000;
    this.push({
      id: `test|${Date.now()}`,
      itemId: "test",
      title,
      start,
      end: start + 30 * 60_000,
      color: cfg.calendar.localColor,
      sourceName: "Material HUD",
      location: "",
      joinUrl: "https://meet.google.com/abc-defg-hij",
      joinService: "Google Meet",
      lead: 5,
      createdAt: Date.now(),
    });
  }

  action(id: string, action: NotifyAction) {
    if (action === "dismissAll") this.cards = [];
    else {
      const card = this.cards.find((c) => c.id === id);
      this.cards = this.cards.filter((c) => c.id !== id);
      if (card && action === "snooze") {
        if (card.itemId === "test") {
          this.snoozed.set(card.id, { item: { id: "test", kind: "local", dateKey: dateKey(new Date()), title: card.title, start: card.start, end: card.end, allDay: false, done: false, description: "", location: "", color: card.color, sourceName: card.sourceName, joinUrl: card.joinUrl, joinService: card.joinService }, at: Date.now() + 5 * 60_000 });
        } else {
          const item = itemsForDay(sync.snapshot(notes), wcConfig(cfg), dateKey(new Date(card.start))).find((i) => i.id === card.itemId);
          if (item) this.snoozed.set(card.itemId, { item, at: Date.now() + 5 * 60_000 });
        }
      }
    }
    this.broadcast();
  }
}

const reminders = new Reminders();
