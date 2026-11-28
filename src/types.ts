// Mirrors src-tauri/src/metrics/model.rs and src-tauri/src/procs/*.rs

export interface CoreLoad {
  user: number;
  kernel: number;
  io: number;
  low: number;
  total: number;
}

export interface CpuMetrics {
  name: string;
  usage: number;
  perCore: number[];
  freqMhz: number | null;
  tempC: number | null;
  powerW: number | null;
  breakdown: CoreLoad[];
  totalBreakdown: CoreLoad;
  processes: number;
  threads: number;
  loadAvg: [number, number, number];
  uptimeSecs: number;
}

export interface GpuMetrics {
  name: string;
  vendor: string;
  usage: number;
  coreClockMhz: number | null;
  memClockMhz: number | null;
  tempC: number | null;
  hotspotC: number | null;
  fanPct: number | null;
  fanRpm: number | null;
  powerW: number | null;
  powerLimitW: number | null;
  vramUsed: number;
  vramTotal: number;
}

export type PressureLevel = "normal" | "warn" | "critical";

export interface MemoryMetrics {
  total: number;
  inUse: number;
  available: number;
  apps: number;
  compressed: number;
  cached: number;
  standby: number;
  modified: number;
  free: number;
  commitUsed: number;
  commitLimit: number;
  pagefileTotal: number;
  pagefileUsed: number;
  hardFaultsPerSec: number;
  pressure: number;
  pressureLevel: PressureLevel;
}

export interface FpsMetrics {
  available: boolean;
  status: string;
  pid: number | null;
  process: string | null;
  fps: number | null;
  avgFps: number | null;
  low1: number | null;
  lastFrametimeMs: number | null;
  frametimes: number[];
}

export interface Metrics {
  ts: number;
  intervalMs: number;
  cpu: CpuMetrics;
  gpu: GpuMetrics | null;
  memory: MemoryMetrics;
  disk: { readBps: number; writeBps: number; tempC: number | null };
  net: { rxBps: number; txBps: number };
  power: {
    hasBattery: boolean;
    batteryPct: number | null;
    onAc: boolean | null;
    batteryW: number | null;
    systemW: number | null;
  };
  fps: FpsMetrics;
  sensors: { lhm: boolean; nvml: boolean; etw: boolean; elevated: boolean };
}

export interface ProcessInfo {
  pid: number;
  name: string;
  cpu: number;
  memory: number;
}

export type PriorityClass = "realtime" | "high" | "aboveNormal" | "normal" | "belowNormal" | "idle";

export interface ProcRow {
  pid: number;
  ppid: number | null;
  name: string;
  exe: string | null;
  cmd: string;
  user: string;
  isMine: boolean;
  isSystem: boolean;
  priority: PriorityClass | null;
  cpu: number;
  workingSet: number;
  privateBytes: number;
  diskReadBps: number;
  diskWriteBps: number;
  netTxBps: number | null;
  netRxBps: number | null;
  connections: number;
  threads: number;
  cpuTimeMs: number;
  startTime: number;
}

export interface ProcList {
  rows: ProcRow[];
  totalCpu: number;
  logicalCpus: number;
  netTracking: boolean;
  netStatus: string;
}

export interface Socket {
  proto: "TCP" | "TCP6" | "UDP" | "UDP6";
  localAddr: string;
  localPort: number;
  remoteAddr: string | null;
  remotePort: number | null;
  state: string;
  pid: number;
  txBytes: number | null;
  rxBytes: number | null;
  txBps: number | null;
  rxBps: number | null;
}

export interface Affinity {
  processMask: number;
  systemMask: number;
}

export interface ProcDetails {
  pid: number;
  name: string;
  exe: string | null;
  cmd: string[];
  cwd: string | null;
  user: string;
  startTime: number;
  environ: [string, string][];
  modules: string[];
  files: string[];
  filesError: string | null;
  sockets: Socket[];
  affinity: Affinity | null;
}
