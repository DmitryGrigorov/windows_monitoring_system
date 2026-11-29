// Pomodoro client API for every window. The engine lives in the band window (service.ts);
// windows send commands as the `pomodoro-cmd` event and receive the state as `pomodoro-changed`.
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import type { Config } from "../config";
import { BUILTIN_PROFILES, isBreakPhase, type PomoProfile, type PomoSession, type PomoTask, type PomodoroState } from "../wc/pomodoro";
import type { MdRoles } from "../theme";

export type PomoCommand = "start" | "toggle" | "pause" | "resume" | "reset" | "skip" | "stopFlow" | "setTask" | "focus" | "break" | "plus" | "minus";

export interface PomoCmdPayload {
  cmd: PomoCommand;
  task?: PomoTask | null;
}

/** Document in the "pomodoro" store. */
export interface PomoPersisted {
  state: PomodoroState;
  history: PomoSession[];
}

export function allProfiles(cfg: Config): PomoProfile[] {
  return [...BUILTIN_PROFILES, ...cfg.pomodoro.profiles];
}

export function activeProfile(cfg: Config): PomoProfile {
  return allProfiles(cfg).find((p) => p.id === cfg.pomodoro.profileId) ?? BUILTIN_PROFILES[0];
}

/** Send a command to the engine. `task === undefined` keeps the current task (for "start"). */
export function pomodoroCmd(cmd: PomoCommand, task?: PomoTask | null): void {
  const payload: PomoCmdPayload = task === undefined ? { cmd } : { cmd, task };
  void emit("pomodoro-cmd", payload);
}

export function clearPomodoroHistory(): void {
  void emit("pomodoro-clear-history");
}

/** Work colour (Primary) or break colour (Tertiary), or the custom ones from the settings. */
export function phaseColor(cfg: Config, md: MdRoles, s: PomodoroState): string {
  if (isBreakPhase(s.phase)) return cfg.pomodoro.breakColor || md.tertiary;
  return cfg.pomodoro.workColor || md.primary;
}

// ---------------------------------------------------------------- state store (one listener per window)

let state: PomodoroState | null = null;
const subs = new Set<() => void>();
let started = false;

/** Used by the service in the band window to update its own subscribers without a round trip. */
export function setLocalPomodoro(s: PomodoroState): void {
  state = s;
  subs.forEach((f) => f());
}

function subscribe(cb: () => void) {
  if (!started) {
    started = true;
    void listen<PomodoroState>("pomodoro-changed", (e) => setLocalPomodoro(e.payload)).then(() => emit("pomodoro-get"));
  }
  subs.add(cb);
  return () => {
    subs.delete(cb);
  };
}

/** Current Pomodoro state; null until the service answers. */
export function usePomodoro(): PomodoroState | null {
  return useSyncExternalStore(subscribe, () => state);
}

// ---------------------------------------------------------------- history (from the "pomodoro" store)

let history: PomoSession[] = [];
const hSubs = new Set<() => void>();
let hStarted = false;

function setHistory(h: unknown) {
  history = Array.isArray(h) ? (h as PomoSession[]).filter((x) => x && typeof x.start === "number") : [];
  hSubs.forEach((f) => f());
}

function hSubscribe(cb: () => void) {
  if (!hStarted) {
    hStarted = true;
    invoke<PomoPersisted | null>("store_read", { name: "pomodoro" })
      .then((d) => setHistory(d?.history))
      .catch(() => {});
    void listen<{ name: string; data: PomoPersisted | null }>("store-changed", (e) => {
      if (e.payload.name === "pomodoro") setHistory(e.payload.data?.history);
    });
  }
  hSubs.add(cb);
  return () => {
    hSubs.delete(cb);
  };
}

/** Completed focus sessions (last 120 days). */
export function usePomodoroHistory(): PomoSession[] {
  return useSyncExternalStore(hSubscribe, () => history);
}
