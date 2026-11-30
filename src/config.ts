// Full configuration schema + defaults. The Rust side stores the document
// verbatim (config.json) and reads only the fields it acts on.

import { L, type Lang, SYSTEM_LANG } from "./i18n";
import type { CalendarConfig, NotificationsConfig } from "./wc/config";
import type { PomoProfile } from "./wc/pomodoro";

export type MetricId =
  | "fps"
  | "frametime"
  | "cpu"
  | "cores"
  | "gpu"
  | "vram"
  | "power"
  | "ram"
  | "pressure"
  | "temps"
  | "disk"
  | "net";

/** Language-independent list of all metric ids (defines default order). */
export const METRIC_IDS: MetricId[] = ["fps", "frametime", "cpu", "cores", "gpu", "vram", "power", "ram", "pressure", "temps", "disk", "net"];

/** Human-readable metric labels for the current UI language (call at render time). */
export function metricLabels(): Record<MetricId, string> {
  return {
    fps: L("FPS (текущий / средний / 1% low)", "FPS (current / average / 1% low)"),
    frametime: L("График Frametime", "Frametime graph"),
    cpu: L("CPU (загрузка, частота, °C, W)", "CPU (load, clock, °C, W)"),
    cores: L("Загрузка по ядрам (htop)", "Per-core load (htop)"),
    gpu: L("GPU (загрузка, частота, °C, W, вентилятор)", "GPU (load, clock, °C, W, fan)"),
    vram: L("Видеопамять (VRAM)", "Video memory (VRAM)"),
    power: L("Питание и батарея (W)", "Power and battery (W)"),
    ram: L("RAM + сегментированный бар", "RAM + segmented bar"),
    pressure: L("График давления памяти", "Memory pressure graph"),
    temps: L("График температур", "Temperature graph"),
    disk: L("Диски (МБ/с, °C)", "Disks (MB/s, °C)"),
    net: L("Сеть (Мбит/с)", "Network (Mbit/s)"),
  };
}

export const metricLabel = (id: MetricId): string => metricLabels()[id];

/** Blocks of the capsule ribbon (order and visibility in `taskbar.sensors`). */
export type SensorId = "time" | "cpu" | "gpu" | "ram" | "power" | "net" | "disk" | "pomodoro";
export const SENSOR_IDS: SensorId[] = ["time", "pomodoro", "cpu", "gpu", "ram", "power", "disk", "net"];
export function sensorLabels(): Record<SensorId, string> {
  return {
    time: L("Время и дата", "Time and date"),
    cpu: L("CPU: загрузка, °C, микро-график", "CPU: load, °C, micro graph"),
    gpu: L("GPU: загрузка, °C, VRAM", "GPU: load, °C, VRAM"),
    ram: L("RAM: занято / всего + давление памяти", "RAM: used / total + memory pressure"),
    power: L("Питание: общее потребление системы, W (CPU + GPU или батарея)", "Power: total system draw, W (CPU + GPU or battery)"),
    net: L("Сеть: приём / отдача", "Network: down / up"),
    disk: L("Диск: чтение / запись", "Disk: read / write"),
    pomodoro: L("Pomodoro: кольцо прогресса рядом с часами (когда запущен)", "Pomodoro: progress ring next to the clock (while running)"),
  };
}

export interface ClockZone {
  id: string;
  timeZone: string;
  /** Custom name; empty — city from the IANA id. */
  label: string;
}

export type Anchor = "top-left" | "top-center" | "top-right" | "bottom-left" | "bottom-right" | "free";
/** taskbar — follow the Windows taskbar (light/dark + accent colour). */
export type ThemeMode = "light" | "dark" | "system" | "steamos" | "taskbar";

export interface HtopKeys {
  search: string;
  filter: string;
  tree: string;
  sort: string;
  priorityUp: string;
  priorityDown: string;
  kill: string;
  mark: string;
  affinity: string;
  inspector: string;
  environment: string;
}

export interface Config {
  version: number;
  profile: {
    level: 0 | 1 | 2 | 3 | 4;
    custom: boolean;
    level1Metric: "fps" | "cpu" | "gpu";
    /** Switch the level by the foreground window: desktop → desktopLevel, app → appLevel. */
    auto: { enabled: boolean; trigger: "any" | "covered"; desktopLevel: 1 | 2 | 3 | 4; appLevel: 1 | 2 | 3 | 4 };
  };
  metrics: { id: MetricId; visible: boolean }[];
  thresholds: { tempWarn: number; tempCrit: number; loadWarn: number; stutterFactor: number };
  cpu: { coreBreakdown: boolean; showCoreBars: boolean };
  theme: {
    mode: ThemeMode;
    seed: string;
    bgOpacity: number; // 0..1
    contentOpacity: number; // 0..1
    blur: number; // px, 0 disables
    acrylic: boolean; // native Windows acrylic behind the overlay
    textShadow: number; // 0..1
  };
  layout: {
    font: string;
    fontSize: number;
    strokeWidth: number;
    padding: number;
    gap: number;
    radius: number;
    anchor: Anchor;
    offsetX: number;
    offsetY: number;
    barFullWidth: boolean;
    freeX: number | null;
    freeY: number | null;
  };
  window: {
    locked: boolean;
    clickThrough: boolean;
    layer: "top" | "desktop";
    clickAction: "htop" | "top5";
    /** Under the cursor: off; ghost — fade; fade — fade and let clicks through (Ctrl brings it back). */
    hoverMode: "off" | "ghost" | "fade";
    hoverOpacity: number; // %, 0..90
  };
  system: {
    language: Lang;
    /** AIDA64 as the CPU sensor source: started with Material HUD from `path` when not running. */
    aida: { autostart: boolean; path: string };
    intervalMs: number;
    adaptiveInterval: boolean;
    autostart: boolean;
    /** Check GitHub releases for a newer version (notify only, nothing is downloaded); `skipped` — version the user chose to skip. */
    updates: { check: boolean; skipped: string };
    trayMetric: "cpuTemp" | "gpuTemp" | "fps" | "cpu" | "gpu";
    hotkeys: { cycleLevel: string; toggleClickThrough: string; openSettings: string; openProcesses: string };
  };
  /** Capsule in the Windows taskbar (the main mode); the overlay is an optional floating widget. */
  taskbar: {
    enabled: boolean;
    /** "Open as a floating widget": also show the overlay (levels 1–4). */
    floating: boolean;
    /** auto — left edge when the Windows 11 taskbar is centered, otherwise left of the tray. */
    position: "auto" | "left" | "tray";
    /** Distance from the edge / tray, CSS px. */
    offset: number;
    sensors: { id: SensorId; visible: boolean }[];
    /** CPU micro-graphic next to the number. */
    cpuGraph: "breakdown" | "spark" | "none";
    showTemps: boolean;
    /** How many clocks the capsule shows: 1 — the active one, 2 — two lines. */
    clockCount: 1 | 2;
    showDate: boolean;
    showSeconds: boolean;
    hour12: boolean;
    fontSize: number;
    gap: number;
    /** Background under the capsule: none — transparent like the taskbar, tonal — MD3 pill. */
    background: "none" | "tonal";
    /** Thin vertical lines between the capsule blocks. */
    dividers: boolean;
    /** Lines at the outer edges of the capsule too (they separate it from the taskbar's own icons). */
    edgeDividers: boolean;
    /** Divider look: opacity in % (10–60) and length in % of the taskbar thickness (30–100). */
    dividerOpacity: number;
    dividerLength: number;
  };
  /** Hover cards above the capsule. */
  tooltip: {
    enabled: boolean;
    /** click — a card opens on click and hides when the cursor leaves or on a click elsewhere; hover — opens after delayMs. */
    trigger: "click" | "hover";
    delayMs: number;
    /** Which per-sensor cards exist (a sensor without a card opens the process manager on click). */
    sensors: { cpu: boolean; gpu: boolean; ram: boolean; net: boolean; disk: boolean; power: boolean; pomodoro: boolean };
    time: { zones: boolean; calendar: boolean; agenda: boolean; pomodoro: boolean };
    monitor: { details: boolean; graphs: boolean; top: boolean };
  };
  /** World clocks. timeZone "local" = system time zone. */
  clocks: { zones: ClockZone[]; activeId: string };
  /** Calendar, .ics subscriptions and the official holiday calendar (ported from World Clock). */
  calendar: CalendarConfig;
  /** Meeting reminders. */
  notifications: NotificationsConfig;
  planner: { agendaHorizon: "today" | "3days" | "week" };
  pomodoro: {
    enabled: boolean;
    profileId: string;
    /** Custom profiles; built-in presets are BUILTIN_PROFILES (src/wc/pomodoro.ts). */
    profiles: PomoProfile[];
    autoStartBreaks: boolean;
    autoStartWork: boolean;
    pauseOnAfk: boolean;
    afkMinutes: number;
    muteDuringFocus: boolean;
    logToCalendar: boolean;
    autoCompleteAfter: number;
    sound: "gong" | "bell" | "none";
    soundVolume: number;
    ambient: "off" | "white" | "pink" | "brown" | "rain" | "tick";
    ambientVolume: number;
    ambientOnlyFocus: boolean;
    workColor: string;
    breakColor: string;
  };
  htop: {
    keys: HtopKeys;
    refreshMs: number;
    /** Per-core meters above the process table (off: a one-line summary, more rows fit). */
    showCores: boolean;
    tree: boolean;
    columns: Record<string, boolean>;
    sort: { key: string; dir: "asc" | "desc" };
  };
}

export const DEFAULT_CONFIG: Config = {
  version: 1,
  profile: { level: 2, custom: false, level1Metric: "fps", auto: { enabled: true, trigger: "covered", desktopLevel: 4, appLevel: 2 } },
  metrics: METRIC_IDS.map((id) => ({ id, visible: true })),
  thresholds: { tempWarn: 75, tempCrit: 90, loadWarn: 85, stutterFactor: 1.6 },
  cpu: { coreBreakdown: true, showCoreBars: true },
  theme: {
    mode: "steamos",
    seed: "#3F51B5",
    bgOpacity: 0.72,
    contentOpacity: 1,
    blur: 18,
    acrylic: false,
    textShadow: 0.35,
  },
  layout: {
    font: "Roboto",
    fontSize: 13,
    strokeWidth: 1.6,
    padding: 12,
    gap: 8,
    radius: 18,
    anchor: "free",
    offsetX: 16,
    offsetY: 16,
    barFullWidth: false,
    freeX: 1006,
    freeY: 10,
  },
  window: { locked: false, clickThrough: true, layer: "top", clickAction: "htop", hoverMode: "off", hoverOpacity: 15 },
  system: {
    language: SYSTEM_LANG,
    aida: {
      autostart: true,
      path: "", // empty: look in the "aida" folder next to material-hud.exe (docs/AIDA64.md)
    },
    intervalMs: 1000,
    adaptiveInterval: true,
    autostart: false,
    updates: { check: true, skipped: "" },
    trayMetric: "cpuTemp",
    hotkeys: {
      cycleLevel: "Ctrl+Shift+O",
      toggleClickThrough: "Ctrl+Shift+L",
      openSettings: "Ctrl+Shift+F10",
      openProcesses: "Ctrl+Shift+H",
    },
  },
  taskbar: {
    enabled: true,
    floating: false,
    position: "auto",
    offset: 8,
    sensors: SENSOR_IDS.map((id) => ({ id, visible: id !== "disk" })),
    cpuGraph: "breakdown",
    showTemps: true,
    clockCount: 1,
    showDate: true,
    showSeconds: false,
    hour12: false,
    fontSize: 13,
    gap: 16,
    background: "none",
    dividers: false,
    edgeDividers: true,
    dividerOpacity: 22,
    dividerLength: 50,
  },
  tooltip: {
    enabled: true,
    trigger: "click",
    delayMs: 200,
    sensors: { cpu: true, gpu: true, ram: true, net: true, disk: true, power: true, pomodoro: true },
    time: { zones: true, calendar: true, agenda: true, pomodoro: true },
    monitor: { details: true, graphs: true, top: true },
  },
  calendar: {
    weekStart: 1,
    showWeekNumbers: true,
    showAdjacent: true,
    highlightWeekends: true,
    eventColor: "",
    weekendColor: "",
    localEnabled: true,
    localColor: "#3F51B5",
    sources: [],
    syncMinutes: 30,
    production: { enabled: true, country: "ru", showShortened: true },
  },
  notifications: { enabled: true, leads: [15, 5], dndUntil: 0, detectLinks: true },
  planner: { agendaHorizon: "3days" },
  pomodoro: {
    enabled: true,
    profileId: "classic",
    profiles: [],
    autoStartBreaks: true,
    autoStartWork: false,
    pauseOnAfk: true,
    afkMinutes: 5,
    muteDuringFocus: true,
    logToCalendar: true,
    autoCompleteAfter: 0,
    sound: "gong",
    soundVolume: 60,
    ambient: "off",
    ambientVolume: 35,
    ambientOnlyFocus: true,
    workColor: "",
    breakColor: "",
  },
  clocks: {
    zones: [
      { id: "z-local", timeZone: "local", label: "" },
      { id: "z-moscow", timeZone: "Europe/Moscow", label: "" },
    ],
    activeId: "z-local",
  },
  htop: {
    keys: {
      search: "F3",
      filter: "F4",
      tree: "F5",
      sort: "F6",
      priorityUp: "F7",
      priorityDown: "F8",
      kill: "F9",
      mark: "Space",
      affinity: "a",
      inspector: "l",
      environment: "e",
    },
    refreshMs: 1500,
    showCores: false,
    tree: true,
    columns: {
      pid: true,
      name: true,
      user: true,
      priority: true,
      cpu: true,
      mem: true,
      private: false,
      disk: true,
      net: true,
      threads: true,
      time: true,
    },
    sort: { key: "cpu", dir: "desc" },
  },
};

export const PALETTES: { name: string; seed: string }[] = [
  { name: "Indigo", seed: "#3F51B5" },
  { name: "Teal", seed: "#009688" },
  { name: "Emerald", seed: "#2E9E6B" },
  { name: "Deep Purple", seed: "#673AB7" },
  { name: "Amber", seed: "#FFB300" },
  { name: "Cyan", seed: "#00BCD4" },
];

export const FONTS = [
  "Roboto",
  "Roboto Mono",
  "Google Sans",
  "Inter",
  "JetBrains Mono",
  "Segoe UI Variable",
  "Segoe UI",
  "Bahnschrift",
  "Consolas",
  "Cascadia Code",
];

function isObj(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

/** Deep merge `src` over `base`; arrays and primitives from `src` win. */
export function deepMerge<T>(base: T, src: unknown): T {
  if (!isObj(base) || !isObj(src)) return (src === undefined ? base : (src as T));
  const out: Record<string, unknown> = { ...base };
  for (const [k, v] of Object.entries(src)) {
    out[k] = k in base ? deepMerge((base as Record<string, unknown>)[k], v) : v;
  }
  return out as T;
}

export function normalizeConfig(raw: unknown): Config {
  const cfg = deepMerge(DEFAULT_CONFIG, raw);
  // Keep metric list complete if new metrics were added in an update.
  const known = new Set(cfg.metrics.map((m) => m.id));
  for (const m of DEFAULT_CONFIG.metrics) if (!known.has(m.id)) cfg.metrics.push({ ...m });
  cfg.metrics = cfg.metrics.filter((m) => METRIC_IDS.includes(m.id));
  const knownS = new Set(cfg.taskbar.sensors.map((x) => x.id));
  // Migration: the time block joined the ribbon later — it goes first, as before.
  if (!knownS.has("time")) {
    // Time first and Pomodoro right after it — that is where they were drawn before.
    const pomo = cfg.taskbar.sensors.find((x) => x.id === "pomodoro");
    cfg.taskbar.sensors = cfg.taskbar.sensors.filter((x) => x.id !== "pomodoro");
    cfg.taskbar.sensors.unshift({ id: "time", visible: true }, ...(pomo ? [pomo] : []));
  }
  for (const x of DEFAULT_CONFIG.taskbar.sensors) if (!knownS.has(x.id) && x.id !== "time") cfg.taskbar.sensors.push({ ...x });
  cfg.taskbar.sensors = cfg.taskbar.sensors.filter((x) => SENSOR_IDS.includes(x.id));
  cfg.clocks.zones = (Array.isArray(cfg.clocks.zones) ? cfg.clocks.zones : []).filter((z) => z && typeof z.timeZone === "string");
  if (!cfg.clocks.zones.length) cfg.clocks.zones = structuredClone(DEFAULT_CONFIG.clocks.zones);
  if (!cfg.clocks.zones.some((z) => z.id === cfg.clocks.activeId)) cfg.clocks.activeId = cfg.clocks.zones[0].id;
  return cfg;
}

/** Blocks each preset level renders when not in custom mode. */
export const LEVEL_BLOCKS: Record<number, MetricId[]> = {
  3: ["fps", "frametime", "cpu", "gpu", "vram", "ram"],
  4: ["fps", "frametime", "cpu", "cores", "gpu", "vram", "ram", "pressure", "temps", "disk", "net", "power"],
};
