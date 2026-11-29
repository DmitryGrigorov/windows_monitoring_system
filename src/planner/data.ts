// Planner data for every window: the events snapshot (from the service in the band window),
// operations with local tasks (store "notes") and calendar helpers. Ported from World Clock
// src/renderer/src/lib/calendar.ts; instead of IPC to the Electron main process, notes are
// read-modify-written as a whole document through `store_read` / `store_write`.
import { useEffect, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import type { Config } from "../config";
import type { AppConfig, Note, NotesData } from "../wc/config";
import { dateKey, EMPTY_SNAPSHOT, parseKey, type AgendaItem, type EventsSnapshot } from "../wc/events";
import { parseTask, type ParsedTask } from "../wc/taskParse";
import { locale } from "../wc/i18n";

export { dateKey, parseKey };

/** The subset of the config that src/wc/events.ts reads. */
export function wcConfig(cfg: Config): AppConfig {
  return { calendar: cfg.calendar, notifications: cfg.notifications, view: { agendaHorizon: cfg.planner.agendaHorizon } };
}

// ---------------------------------------------------------------- events snapshot

let snap: EventsSnapshot = EMPTY_SNAPSHOT;
const subs = new Set<() => void>();
let started = false;

/** Used by the service in the band window to update its own subscribers directly. */
export function setLocalSnapshot(s: EventsSnapshot): void {
  snap = s;
  subs.forEach((f) => f());
}

function subscribe(cb: () => void) {
  if (!started) {
    started = true;
    void listen<EventsSnapshot>("events-changed", (e) => setLocalSnapshot(e.payload)).then(() => emit("events-get"));
    // Notes change faster than the service re-broadcasts: apply them right away.
    void listen<{ name: string; data: unknown }>("store-changed", (e) => {
      if (e.payload.name === "notes") setLocalSnapshot({ ...snap, notes: cleanNotes(e.payload.data) });
    });
  }
  subs.add(cb);
  return () => {
    subs.delete(cb);
  };
}

/** Local tasks + external calendars + production calendar. */
export function useEvents(): EventsSnapshot {
  return useSyncExternalStore(subscribe, () => snap);
}

/** Ask the service to re-sync all calendars now; resolves when it is done (or after 40 s). */
export function syncCalendars(): Promise<void> {
  return new Promise((resolve) => {
    let done = false;
    let off: (() => void) | null = null;
    const finish = () => {
      if (done) return;
      done = true;
      off?.();
      resolve();
    };
    void listen("calendar-synced", finish).then((u) => {
      off = u;
      if (done) u();
      void emit("calendar-sync");
    });
    window.setTimeout(finish, 40_000);
  });
}

// ---------------------------------------------------------------- notes store

export function cleanNotes(raw: unknown): NotesData {
  const out: NotesData = {};
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return out;
  for (const [k, v] of Object.entries(raw as Record<string, unknown>)) {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(k) || !Array.isArray(v)) continue;
    const list = (v as Note[]).filter((n) => n && typeof n.id === "string" && typeof n.text === "string");
    if (list.length) out[k] = list;
  }
  return out;
}

export async function readNotes(): Promise<NotesData> {
  try {
    return cleanNotes(await invoke<unknown>("store_read", { name: "notes" }));
  } catch {
    return {};
  }
}

let queue: Promise<unknown> = Promise.resolve();

/** Serialized read-modify-write of the whole notes document. */
export function mutateNotes(fn: (notes: NotesData) => void): Promise<void> {
  const job = queue.then(async () => {
    const notes = await readNotes();
    fn(notes);
    for (const k of Object.keys(notes)) if (!notes[k]?.length) delete notes[k];
    await invoke("store_write", { name: "notes", data: notes });
  });
  queue = job.catch((e) => console.error("notes write failed", e));
  return job;
}

// ---------------------------------------------------------------- task operations (repeat-aware)

export const newNoteId = () => `n-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;

/** The stored note behind an agenda item (repeating ones live under the series start date). */
export function findNote(notes: NotesData, it: AgendaItem): { base: string; note: Note } | null {
  const base = it.baseDateKey ?? it.dateKey;
  const note = (notes[base] ?? []).find((n) => n.id === it.noteId);
  return note ? { base, note } : null;
}

/** One-off tasks: the done flag; repeating ones: only this day. */
export function toggleItemDone(it: AgendaItem, done: boolean): Promise<void> {
  return mutateNotes((notes) => {
    const f = findNote(notes, it);
    if (!f) return;
    const { base, note } = f;
    const next: Note = note.repeat
      ? { ...note, doneOn: done ? [...new Set([...(note.doneOn ?? []), it.dateKey])] : (note.doneOn ?? []).filter((d) => d !== it.dateKey) }
      : { ...note, done };
    notes[base] = notes[base].map((n) => (n.id === note.id ? next : n));
  });
}

/** Save a task; when the date changed, move it between days. */
export function saveNote(oldKey: string | null, note: Note, newKey: string): Promise<void> {
  return mutateNotes((notes) => {
    if (oldKey && oldKey !== newKey) notes[oldKey] = (notes[oldKey] ?? []).filter((n) => n.id !== note.id);
    const list = notes[newKey] ?? [];
    notes[newKey] = list.some((n) => n.id === note.id) ? list.map((n) => (n.id === note.id ? note : n)) : [...list, note];
  });
}

export function addNote(key: string, note: Note): Promise<void> {
  return mutateNotes((notes) => {
    notes[key] = [...(notes[key] ?? []).filter((n) => n.id !== note.id), note];
  });
}

export function deleteNote(key: string, id: string): Promise<void> {
  return mutateNotes((notes) => {
    notes[key] = (notes[key] ?? []).filter((n) => n.id !== id);
  });
}

export function deleteItem(it: AgendaItem): Promise<void> {
  return mutateNotes((notes) => {
    const f = findNote(notes, it);
    if (f) notes[f.base] = notes[f.base].filter((n) => n.id !== f.note.id);
  });
}

/** Move a one-off task to another day (overdue → today, "tomorrow", …). */
export function moveItem(it: AgendaItem, newKey: string): Promise<void> {
  return mutateNotes((notes) => {
    const f = findNote(notes, it);
    if (!f || f.note.repeat || f.base === newKey) return;
    notes[f.base] = notes[f.base].filter((n) => n.id !== f.note.id);
    notes[newKey] = [...(notes[newKey] ?? []), f.note];
  });
}

export function duplicateItem(it: AgendaItem): Promise<void> {
  return mutateNotes((notes) => {
    const f = findNote(notes, it);
    if (!f) return;
    const copy: Note = { ...f.note, id: newNoteId(), createdAt: Date.now(), done: false, doneOn: undefined };
    delete copy.doneOn;
    notes[f.base] = [...notes[f.base], copy];
  });
}

/** A task from a parsed phrase. */
export function noteFromParsed(p: ParsedTask): Note {
  return {
    id: newNoteId(),
    text: p.title || "—",
    done: false,
    createdAt: Date.now(),
    ...(p.time ? { time: p.time } : {}),
    ...(p.endTime ? { endTime: p.endTime } : {}),
    ...(p.priority ? { priority: p.priority } : {}),
    ...(p.tags.length ? { tags: p.tags } : {}),
    ...(p.repeat ? { repeat: p.repeat } : {}),
  };
}

/**
 * Natural-language quick add: «Созвон 20:30», «завтра в 15:00 отчёт», «пт 10-11 планёрка !! #работа».
 * Returns the date the task went to (the phrase's date, otherwise `key`).
 */
export function quickAddNote(key: string, raw: string): string | null {
  const text = raw.trim();
  if (!text) return null;
  const p = parseTask(text, new Date());
  const target = p.found.date ? p.dateKey : key;
  void addNote(target, noteFromParsed(p));
  return target;
}

// ---------------------------------------------------------------- calendar helpers

export function sameDay(a: Date, b: Date): boolean {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
}

export function dayOfYear(d: Date): number {
  return Math.round((Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) - Date.UTC(d.getFullYear(), 0, 1)) / 86_400_000) + 1;
}

export function daysInYear(y: number): number {
  return (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0 ? 366 : 365;
}

export const isWeekend = (d: Date) => d.getDay() === 0 || d.getDay() === 6;

/** Month grid: 6 weeks × 7 days starting at weekStart (1 — Monday). */
export function monthMatrix(year: number, month: number, weekStart: 0 | 1): Date[][] {
  const first = new Date(year, month, 1);
  const shift = (first.getDay() - weekStart + 7) % 7;
  const start = new Date(year, month, 1 - shift);
  return Array.from({ length: 6 }, (_, w) => Array.from({ length: 7 }, (_, i) => new Date(start.getFullYear(), start.getMonth(), start.getDate() + w * 7 + i)));
}

/** Weekday names in grid order: «Пн», «Вт», … */
export function weekdayNames(weekStart: 0 | 1, style: "short" | "long" = "short"): string[] {
  const f = new Intl.DateTimeFormat(locale(), { weekday: style });
  return Array.from({ length: 7 }, (_, i) => cap(f.format(new Date(2023, 0, 1 + ((i + weekStart) % 7)))));
}

export const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

export function monthTitle(year: number, month: number): string {
  return `${cap(new Intl.DateTimeFormat(locale(), { month: "long" }).format(new Date(year, month, 1)))} ${year}`;
}

/** «пятница, 27 ноября 2026 г.» */
export function longDate(d: Date): string {
  return new Intl.DateTimeFormat(locale(), { weekday: "long", day: "numeric", month: "long", year: "numeric" }).format(d);
}

/** «через 3 дня», «завтра», «вчера» */
export function relativeDays(d: Date, today = new Date()): string {
  const diff = Math.round((Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) - Date.UTC(today.getFullYear(), today.getMonth(), today.getDate())) / 86_400_000);
  return new Intl.RelativeTimeFormat(locale(), { numeric: "auto" }).format(diff, "day");
}

/** Today's date, updated at midnight. */
export function useToday(): Date {
  const [today, setToday] = useState(() => new Date());
  useEffect(() => {
    const id = window.setInterval(() => {
      const n = new Date();
      setToday((t) => (sameDay(t, n) ? t : n));
    }, 30_000);
    return () => window.clearInterval(id);
  }, []);
  return today;
}

/** Open a meeting link in the browser (http(s) only). */
export function openLink(url: string): void {
  if (/^https?:\/\/\S+$/i.test(url)) void invoke("open_url", { url }).catch(() => {});
}
