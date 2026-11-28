// Full configuration schema + defaults. The Rust side stores the document
// verbatim (config.json) and reads only the fields it acts on.

import { L, type Lang, SYSTEM_LANG } from "./i18n";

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

export type Anchor = "top-left" | "top-center" | "top-right" | "bottom-left" | "bottom-right" | "free";
export type ThemeMode = "light" | "dark" | "system" | "steamos";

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
    trayMetric: "cpuTemp" | "gpuTemp" | "fps" | "cpu" | "gpu";
    hotkeys: { cycleLevel: string; toggleClickThrough: string; openSettings: string; openProcesses: string };
  };
  htop: {
    keys: HtopKeys;
    refreshMs: number;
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
    trayMetric: "cpuTemp",
    hotkeys: {
      cycleLevel: "Ctrl+Shift+O",
      toggleClickThrough: "Ctrl+Shift+L",
      openSettings: "Ctrl+Shift+F10",
      openProcesses: "Ctrl+Shift+H",
    },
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
  return cfg;
}

/** Blocks each preset level renders when not in custom mode. */
export const LEVEL_BLOCKS: Record<number, MetricId[]> = {
  3: ["fps", "frametime", "cpu", "gpu", "vram", "ram"],
  4: ["fps", "frametime", "cpu", "cores", "gpu", "vram", "ram", "pressure", "temps", "disk", "net", "power"],
};
