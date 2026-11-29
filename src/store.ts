// Live data store shared by all components of a window.
// Metrics arrive as Tauri events; history ring buffers live outside React so
// the 250 ms tick only re-renders subscribers.

import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import type { Metrics, PressureLevel } from "./types";
import { Config, DEFAULT_CONFIG, normalizeConfig } from "./config";

export const HISTORY = 120; // samples (≈ 2 min at 1 s)
export const FRAME_HISTORY = 360; // individual frames

export interface History {
  cpu: number[];
  gpu: number[];
  cpuTemp: (number | null)[];
  gpuTemp: (number | null)[];
  pressure: number[];
  pressureLevel: PressureLevel[];
  fps: (number | null)[];
  rx: number[];
  tx: number[];
  diskR: number[];
  diskW: number[];
  /** Total system power, W (CPU + GPU or battery) */
  power: (number | null)[];
  frametimes: number[];
}

const emptyHistory = (): History => ({
  cpu: [],
  gpu: [],
  cpuTemp: [],
  gpuTemp: [],
  pressure: [],
  pressureLevel: [],
  fps: [],
  rx: [],
  tx: [],
  diskR: [],
  diskW: [],
  power: [],
  frametimes: [],
});

let latest: Metrics | null = null;
let history: History = emptyHistory();
let version = 0;
const subs = new Set<() => void>();
let started = false;

function push<T>(arr: T[], v: T, max = HISTORY) {
  arr.push(v);
  if (arr.length > max) arr.splice(0, arr.length - max);
}

function ingest(m: Metrics) {
  latest = m;
  const h = history;
  push(h.cpu, m.cpu.usage);
  push(h.gpu, m.gpu?.usage ?? 0);
  push(h.cpuTemp, m.cpu.tempC && m.cpu.tempC > 1 ? m.cpu.tempC : null);
  push(h.gpuTemp, m.gpu?.tempC && m.gpu.tempC > 1 ? m.gpu.tempC : null);
  push(h.pressure, m.memory.pressure);
  push(h.pressureLevel, m.memory.pressureLevel);
  push(h.fps, m.fps.fps);
  push(h.rx, m.net.rxBps);
  push(h.tx, m.net.txBps);
  push(h.diskR, m.disk.readBps);
  push(h.diskW, m.disk.writeBps);
  push(h.power, m.power.systemW ?? m.power.batteryW ?? null);
  if (m.fps.frametimes.length) {
    h.frametimes.push(...m.fps.frametimes);
    if (h.frametimes.length > FRAME_HISTORY) h.frametimes.splice(0, h.frametimes.length - FRAME_HISTORY);
  } else if (m.fps.fps == null) {
    h.frametimes.length = 0;
  }
  version++;
  subs.forEach((s) => s());
}

function ensureStarted() {
  if (started) return;
  started = true;
  listen<Metrics>("metrics", (e) => ingest(e.payload));
  // History lives per window, so a freshly opened window would start with empty graphs.
  // The band window is always alive: it hands its buffers to whoever asks.
  const isBand = new URLSearchParams(location.search).get("view") === "band";
  if (isBand) {
    listen("history-request", () => void emit("history-snapshot", history));
  } else {
    listen<History>("history-snapshot", (e) => {
      if (!e.payload?.cpu || e.payload.cpu.length <= history.cpu.length) return;
      history = { ...emptyHistory(), ...e.payload };
      version++;
      subs.forEach((s) => s());
    }).then(() => emit("history-request"));
  }
}

function subscribe(cb: () => void) {
  ensureStarted();
  subs.add(cb);
  return () => subs.delete(cb);
}

/** Latest metrics snapshot (re-renders on each tick). */
export function useMetrics(): Metrics | null {
  return useSyncExternalStore(subscribe, () => latest);
}

/** History buffers; the returned object is mutated in place, `version` changes each tick. */
export function useHistory(): { h: History; version: number } {
  const v = useSyncExternalStore(subscribe, () => version);
  return { h: history, version: v };
}

// ------------------------------------------------------------------ config

let cfgState: Config = DEFAULT_CONFIG;
let cfgLoaded = false;
const cfgSubs = new Set<() => void>();
let pendingWrites = 0;
let writeTimer: number | undefined;

function setLocal(c: Config) {
  cfgState = c;
  cfgSubs.forEach((s) => s());
}

let cfgInit: Promise<void> | null = null;
function initConfig() {
  if (cfgInit) return cfgInit;
  cfgInit = (async () => {
    const raw = await invoke<unknown>("get_config");
    const merged = normalizeConfig(raw);
    cfgLoaded = true;
    setLocal(merged);
    // Persist defaults on first run so the backend sees the full document.
    if (JSON.stringify(raw) !== JSON.stringify(merged)) await invoke("set_config", { cfg: merged });
    listen<unknown>("config-changed", (e) => {
      if (pendingWrites > 0) return; // our own echo while the user is dragging a slider
      setLocal(normalizeConfig(e.payload));
    });
  })();
  return cfgInit;
}

export function updateConfig(fn: (c: Config) => void) {
  const next = structuredClone(cfgState);
  fn(next);
  setLocal(next);
  pendingWrites++;
  window.clearTimeout(writeTimer);
  writeTimer = window.setTimeout(async () => {
    try {
      await invoke("set_config", { cfg: cfgState });
    } finally {
      // Allow echoes again shortly after the last write settles.
      window.setTimeout(() => (pendingWrites = 0), 150);
    }
  }, 80);
}

export function replaceConfig(c: Config) {
  updateConfig((draft) => Object.assign(draft, c));
}

export function useConfig(): [Config, boolean] {
  const [, force] = useState(0);
  useEffect(() => {
    initConfig();
    const cb = () => force((x) => x + 1);
    cfgSubs.add(cb);
    return () => {
      cfgSubs.delete(cb);
    };
  }, []);
  return [cfgState, cfgLoaded];
}

/** setInterval that always calls the latest callback. */
export function useInterval(cb: () => void, ms: number | null) {
  const ref = useRef(cb);
  ref.current = cb;
  useEffect(() => {
    if (ms == null) return;
    const id = window.setInterval(() => ref.current(), ms);
    return () => window.clearInterval(id);
  }, [ms]);
}

// ------------------------------------------------------------------ taskbar

export interface TaskbarState {
  found: boolean;
  edge: "bottom" | "top" | "left" | "right";
  scale: number;
  thickness: number;
  light: boolean;
  accent: string | null;
  win11: boolean;
  centered: boolean;
  visible: boolean;
  placement: "left" | "tray";
  /** Auto-hidden taskbar slid away, the band stays under the cursor and paints its own backdrop. */
  held: boolean;
}

let tbState: TaskbarState | null = null;
const tbSubs = new Set<() => void>();
let tbStarted = false;

function tbSubscribe(cb: () => void) {
  if (!tbStarted) {
    tbStarted = true;
    const set = (s: TaskbarState) => {
      tbState = s;
      tbSubs.forEach((f) => f());
    };
    invoke<TaskbarState>("get_taskbar_state").then(set).catch(() => {});
    listen<TaskbarState>("taskbar-state", (e) => set(e.payload));
  }
  tbSubs.add(cb);
  return () => tbSubs.delete(cb);
}

/** Geometry and theme of the Windows taskbar (from the Rust `taskbar` thread). */
export function useTaskbarState(): TaskbarState | null {
  return useSyncExternalStore(tbSubscribe, () => tbState);
}

/** Current time, re-rendered every second (aligned to the second boundary). */
export function useNow(stepMs = 1000): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    let t: number;
    const tick = () => {
      setNow(new Date());
      t = window.setTimeout(tick, stepMs - (Date.now() % stepMs) + 5);
    };
    t = window.setTimeout(tick, stepMs - (Date.now() % stepMs) + 5);
    return () => window.clearTimeout(t);
  }, [stepMs]);
  return now;
}
