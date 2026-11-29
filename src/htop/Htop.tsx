import { ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Alert,
  Box,
  Button,
  Checkbox,
  Chip,
  Dialog,
  DialogActions,
  DialogContent,
  DialogContentText,
  DialogTitle,
  Divider,
  IconButton,
  InputAdornment,
  ListItemIcon,
  ListItemText,
  Menu,
  MenuItem,
  Paper,
  Popover,
  Snackbar,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  TableSortLabel,
  TextField,
  ToggleButton,
  ToggleButtonGroup,
  Tooltip,
  Typography,
  useTheme,
} from "@mui/material";
import SearchIcon from "@mui/icons-material/Search";
import FilterListIcon from "@mui/icons-material/FilterList";
import AccountTreeIcon from "@mui/icons-material/AccountTree";
import ViewListIcon from "@mui/icons-material/ViewList";
import ViewColumnIcon from "@mui/icons-material/ViewColumn";
import PauseIcon from "@mui/icons-material/Pause";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import SpeedIcon from "@mui/icons-material/Speed";
import MemoryIcon from "@mui/icons-material/Memory";
import CloseIcon from "@mui/icons-material/Close";
import DeleteForeverIcon from "@mui/icons-material/DeleteForever";
import AccountTreeOutlinedIcon from "@mui/icons-material/AccountTreeOutlined";
import InfoOutlinedIcon from "@mui/icons-material/InfoOutlined";
import AddBoxOutlinedIcon from "@mui/icons-material/AddBoxOutlined";
import IndeterminateCheckBoxOutlinedIcon from "@mui/icons-material/IndeterminateCheckBoxOutlined";
import ContentCopyIcon from "@mui/icons-material/ContentCopy";
import CheckIcon from "@mui/icons-material/Check";
import ChevronRightIcon from "@mui/icons-material/ChevronRight";
import AdminPanelSettingsIcon from "@mui/icons-material/AdminPanelSettings";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { HANDED_FILTER, takeHandedFilter } from "./handoff";
import type { PriorityClass, ProcList, ProcRow } from "../types";
import { updateConfig, useConfig, useInterval, useMetrics } from "../store";
import { bytes, gb, PRIORITY_LABELS, PRIORITY_ORDER, rate, timePlus, uptime } from "../format";
import { alpha } from "../theme";
import ExpandMoreIcon from "@mui/icons-material/ExpandMore";
import KeyboardIcon from "@mui/icons-material/Keyboard";
import { CoreGrid, CoreLegend, CoreMeter, SegmentedBar } from "../components/charts";
import { project, VisibleRow } from "./tree";
import Inspector from "./Inspector";
import AffinityDialog from "./AffinityDialog";
import { L, tb } from "../i18n";

type ColKey = "pid" | "name" | "user" | "priority" | "cpu" | "mem" | "private" | "disk" | "net" | "threads" | "time";

interface Col {
  key: ColKey;
  label: string;
  width?: number;
  align?: "right" | "left";
  sort: (r: ProcRow) => number | string;
}

const COLS: Col[] = [
  { key: "pid", label: "PID", width: 72, align: "right", sort: (r) => r.pid },
  { key: "name", get label() { return L("Имя / Командная строка", "Name / Command line"); }, sort: (r) => r.name.toLowerCase() },
  { key: "user", get label() { return L("Пользователь", "User"); }, width: 130, sort: (r) => r.user.toLowerCase() },
  { key: "priority", get label() { return L("Приоритет", "Priority"); }, width: 108, sort: (r) => PRIORITY_ORDER.indexOf((r.priority ?? "normal") as never) },
  { key: "cpu", label: "CPU %", width: 96, align: "right", sort: (r) => r.cpu },
  { key: "mem", label: "RAM (WS)", width: 104, align: "right", sort: (r) => r.workingSet },
  { key: "private", label: "Private", width: 100, align: "right", sort: (r) => r.privateBytes },
  { key: "disk", label: "Disk R / W", width: 140, align: "right", sort: (r) => r.diskReadBps + r.diskWriteBps },
  { key: "net", label: "Net ↑ / ↓", width: 140, align: "right", sort: (r) => (r.netTxBps ?? 0) + (r.netRxBps ?? 0) + r.connections },
  { key: "threads", get label() { return L("Потоки", "Threads"); }, width: 96, align: "right", sort: (r) => r.threads },
  { key: "time", label: "TIME+", width: 92, align: "right", sort: (r) => r.cpuTimeMs },
];

const ROW_H = 30;
type FilterChip = "mine" | "system" | "net" | "high";
type KillMode = "close" | "terminate" | "tree";

const keyName = (e: KeyboardEvent) => (e.key === " " ? "Space" : e.key);

// ---------------------------------------------------------------- header (htop meters)

function Meters() {
  const m = useMetrics();
  const [cfg] = useConfig();
  const t = useTheme();
  if (!m) return null;
  const mem = m.memory;
  const swapPct = mem.pagefileTotal ? (mem.pagefileUsed / mem.pagefileTotal) * 100 : 0;
  const cores = m.cpu.breakdown.length ? m.cpu.breakdown : m.cpu.perCore.map((u) => ({ user: u, kernel: 0, io: 0, low: 0, total: u }));
  const toggle = (
    <Tooltip title={cfg.htop.showCores ? L("Скрыть ядра", "Hide cores") : L("Показать ядра", "Show cores")}>
      <IconButton size="small" aria-expanded={cfg.htop.showCores} onClick={() => updateConfig((c) => (c.htop.showCores = !c.htop.showCores))}>
        <ExpandMoreIcon sx={{ transform: cfg.htop.showCores ? "rotate(180deg)" : "none", transition: "transform .15s" }} />
      </IconButton>
    </Tooltip>
  );
  // Compact: one 36 px line instead of ~230 px of meters — the table gets the room (the per-core view
  // lives in the Processor section anyway). Fixed-width numbers so the line never shifts.
  if (!cfg.htop.showCores) {
    const item = (label: string, value: ReactNode) => (
      <Box component="span" sx={{ whiteSpace: "nowrap" }}>
        <Box component="span" sx={{ color: "text.secondary", mr: 0.75 }}>{label}</Box>
        <b>{value}</b>
      </Box>
    );
    return (
      <Paper variant="outlined" sx={{ pl: 2, pr: 0.5, height: 36, borderRadius: 4, bgcolor: t.md.surfaceContainerLow, display: "flex", alignItems: "center", gap: 2.5, fontSize: 13, fontVariantNumeric: "tabular-nums", overflow: "hidden" }}>
        <Box sx={{ display: "flex", alignItems: "center", gap: 1, flexShrink: 0 }}>
          <Box component="span" sx={{ color: "text.secondary" }}>{L("ЦП", "CPU")}</Box>
          <Box sx={{ width: 90 }}>
            <SegmentedBar
              height={6}
              total={100}
              segments={[
                { label: L("программы", "user"), value: m.cpu.totalBreakdown.user, color: t.md.user, hint: "" },
                { label: L("ядро ОС", "kernel"), value: m.cpu.totalBreakdown.kernel, color: t.md.kernel, hint: "" },
                { label: "IO/DPC", value: m.cpu.totalBreakdown.io, color: t.md.io, hint: "" },
                { label: L("фоновые", "low"), value: m.cpu.totalBreakdown.low, color: t.md.low, hint: "" },
              ]}
            />
          </Box>
          <b style={{ minWidth: "4ch", textAlign: "right", display: "inline-block" }}>{Math.round(m.cpu.usage)}%</b>
        </Box>
        {item(L("Память", "Memory"), `${gb(mem.inUse)} / ${gb(mem.total, 0)} ${L("ГБ", "GB")}`)}
        {item(L("Задачи", "Tasks"), `${m.cpu.processes} · ${m.cpu.threads} ${L("потоков", "threads")}`)}
        {item(L("Нагрузка", "Load"), m.cpu.loadAvg.map((l) => l.toFixed(2)).join(" "))}
        {item(L("Работает", "Uptime"), uptime(m.cpu.uptimeSecs))}
        <Box sx={{ flex: 1 }} />
        {toggle}
      </Paper>
    );
  }
  return (
    <Paper variant="outlined" sx={{ position: "relative", p: 1.5, borderRadius: 4, bgcolor: t.md.surfaceContainerLow, display: "grid", gridTemplateColumns: "minmax(0, 3fr) minmax(260px, 1fr)", gap: 2 }}>
      <Box>
        <CoreGrid cores={cores} breakdown={cfg.cpu.coreBreakdown} columns={cores.length > 16 ? 4 : 2} height={8} />
      </Box>
      <Stack spacing={0.75} sx={{ fontSize: 13, fontVariantNumeric: "tabular-nums" }}>
        <CoreMeter idx={null} load={m.cpu.totalBreakdown} breakdown={cfg.cpu.coreBreakdown} height={8} />
        <Box>
          <Typography variant="caption" color="text.secondary">
            {L("Память", "Memory")} {gb(mem.inUse)} / {gb(mem.total, 0)} {L("ГБ", "GB")}
          </Typography>
          <SegmentedBar
            height={8}
            total={mem.total}
            segments={[
              { label: L("Приложения", "Apps"), value: mem.apps, color: t.md.user, hint: `${gb(mem.apps)} ${L("ГБ", "GB")}` },
              { label: L("Сжатая", "Compressed"), value: mem.compressed, color: t.md.tertiary, hint: `${gb(mem.compressed, 2)} ${L("ГБ", "GB")}` },
              { label: L("Кэш", "Cache"), value: mem.cached, color: t.md.io, hint: `${gb(mem.cached)} ${L("ГБ", "GB")}` },
            ]}
          />
        </Box>
        <Box>
          <Typography variant="caption" color="text.secondary">
            {L("Подкачка", "Swap")} {gb(mem.pagefileUsed)} / {gb(mem.pagefileTotal, 0)} {L("ГБ", "GB")}
          </Typography>
          <SegmentedBar height={8} total={100} segments={[{ label: "Pagefile", value: swapPct, color: t.md.kernel, hint: `${swapPct.toFixed(0)}%` }]} />
        </Box>
        <Typography variant="body2">
          {L("Задачи", "Tasks")}: <b>{m.cpu.processes}</b> · <b>{m.cpu.threads}</b> {L("потоков", "threads")}
        </Typography>
        <Typography variant="body2">
          {L("Нагрузка", "Load")}: <b>{m.cpu.loadAvg.map((l) => l.toFixed(2)).join(" ")}</b>
        </Typography>
        <Typography variant="body2">
          {L("Работает", "Uptime")}: <b>{uptime(m.cpu.uptimeSecs)}</b>
        </Typography>
        {cfg.cpu.coreBreakdown && <CoreLegend />}
      </Stack>
      <Box sx={{ position: "absolute", top: 4, right: 4 }}>{toggle}</Box>
    </Paper>
  );
}

// ---------------------------------------------------------------- row

function TreeGuides({ v, onToggle }: { v: VisibleRow; onToggle: () => void }) {
  const t = useTheme();
  const c = alpha(t.md.outline, 0.7);
  return (
    <Box sx={{ display: "flex", alignItems: "stretch", height: ROW_H, flexShrink: 0 }}>
      {v.guides.map((g, i) => (
        <Box key={i} sx={{ width: 16, position: "relative" }}>
          {g && <Box sx={{ position: "absolute", left: 7, top: 0, bottom: 0, borderLeft: `1px solid ${c}` }} />}
        </Box>
      ))}
      {v.depth > 0 && (
        <Box sx={{ width: 16, position: "relative" }}>
          <Box sx={{ position: "absolute", left: 7, top: 0, height: v.last ? "50%" : "100%", borderLeft: `1px solid ${c}` }} />
          <Box sx={{ position: "absolute", left: 7, top: "50%", width: 8, borderTop: `1px solid ${c}` }} />
        </Box>
      )}
      <Box sx={{ width: 22, display: "flex", alignItems: "center" }}>
        {v.hasChildren && (
          <IconButton size="small" sx={{ p: 0.1 }} onClick={(e) => (e.stopPropagation(), onToggle())}>
            {v.expanded ? <IndeterminateCheckBoxOutlinedIcon sx={{ fontSize: 16 }} /> : <AddBoxOutlinedIcon sx={{ fontSize: 16 }} />}
          </IconButton>
        )}
      </Box>
    </Box>
  );
}

function CpuCell({ v, ncpu }: { v: number; ncpu: number }) {
  const t = useTheme();
  const c = v > 50 ? t.md.bad : v > 15 ? t.md.warn : t.md.user;
  return (
    <Box sx={{ display: "flex", alignItems: "center", gap: 0.75, justifyContent: "flex-end" }}>
      <Box sx={{ width: 34, height: 5, borderRadius: 3, bgcolor: alpha(t.md.onSurface, 0.08), overflow: "hidden" }}>
        <Box sx={{ width: `${Math.min(v * (ncpu > 8 ? 4 : 2), 100)}%`, height: "100%", bgcolor: c }} />
      </Box>
      <span style={{ minWidth: "4ch", color: v >= 1 ? c : undefined }}>{v.toFixed(1)}</span>
    </Box>
  );
}

function renderCell(col: ColKey, r: ProcRow, v: VisibleRow, tree: boolean, ncpu: number, onToggle: () => void, q: string): ReactNode {
  switch (col) {
    case "pid":
      return r.pid;
    case "name": {
      const hl = (s: string) => {
        if (!q) return s;
        const i = s.toLowerCase().indexOf(q.toLowerCase());
        if (i < 0) return s;
        return (
          <>
            {s.slice(0, i)}
            <mark style={{ background: "rgba(255,200,0,.4)", color: "inherit", borderRadius: 2 }}>{s.slice(i, i + q.length)}</mark>
            {s.slice(i + q.length)}
          </>
        );
      };
      return (
        <Box sx={{ display: "flex", alignItems: "center", minWidth: 0 }}>
          {tree && <TreeGuides v={v} onToggle={onToggle} />}
          <Typography component="span" sx={{ fontSize: 13, fontWeight: 600, whiteSpace: "nowrap", mr: 1 }}>
            {hl(r.name)}
          </Typography>
          <Typography component="span" sx={{ fontSize: 12, color: "text.secondary", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis", fontFamily: "Roboto Mono, Consolas, monospace" }}>
            {hl(r.cmd || r.exe || "")}
          </Typography>
        </Box>
      );
    }
    case "user":
      return r.user;
    case "priority":
      return r.priority ? PRIORITY_LABELS[r.priority] : "—";
    case "cpu":
      return <CpuCell v={r.cpu} ncpu={ncpu} />;
    case "mem":
      return bytes(r.workingSet);
    case "private":
      return bytes(r.privateBytes);
    case "disk":
      return r.diskReadBps + r.diskWriteBps > 0 ? `${rate(r.diskReadBps)} / ${rate(r.diskWriteBps)}` : "—";
    case "net":
      if (r.netTxBps != null && r.netTxBps + (r.netRxBps ?? 0) > 0) return `${rate(r.netTxBps)} / ${rate(r.netRxBps)}`;
      return r.connections ? `${r.connections} conn` : "—";
    case "threads":
      return r.threads;
    case "time":
      return timePlus(r.cpuTimeMs);
  }
}

// ---------------------------------------------------------------- main

export default function Htop() {
  const t = useTheme();
  const [cfg, loaded] = useConfig();
  const hc = cfg.htop;
  const [data, setData] = useState<ProcList | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [paused, setPaused] = useState(false);
  // A capsule card can hand over a process name (click on a "Using the processor" row): shown filtered.
  const [query, setQuery] = useState(() => takeHandedFilter() ?? "");
  const [mode, setMode] = useState<"filter" | "search">("filter");
  const [keysAnchor, setKeysAnchor] = useState<HTMLElement | null>(null);
  useEffect(() => {
    const un = listen<string>(HANDED_FILTER, (e) => {
      localStorage.removeItem(HANDED_FILTER);
      setMode("filter");
      setQuery(e.payload);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);
  const [chips, setChips] = useState<Set<FilterChip>>(new Set());
  const [marked, setMarked] = useState<Set<number>>(new Set());
  const [focused, setFocused] = useState<number | null>(null);
  const [collapsed, setCollapsed] = useState<Set<number>>(new Set());
  const [ctx, setCtx] = useState<{ x: number; y: number } | null>(null);
  const [prioAnchor, setPrioAnchor] = useState<HTMLElement | null>(null);
  const [killAnchor, setKillAnchor] = useState<HTMLElement | null>(null);
  const [colsAnchor, setColsAnchor] = useState<HTMLElement | null>(null);
  const [confirm, setConfirm] = useState<{ mode: KillMode; rows: ProcRow[] } | null>(null);
  const [affinity, setAffinity] = useState<ProcRow[]>([]);
  const [inspect, setInspect] = useState<{ pid: number; tab: number } | null>(null);
  const [toast, setToast] = useState<{ msg: string; error?: boolean } | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const colsBtn = useRef<HTMLButtonElement>(null);
  const killBtn = useRef<HTMLButtonElement>(null);
  const [scroll, setScroll] = useState({ top: 0, height: 600 });

  const refresh = useCallback(async () => {
    try {
      setData(await invoke<ProcList>("proc_list"));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, []);
  useEffect(() => {
    refresh();
  }, [refresh]);
  useInterval(refresh, paused || !loaded ? null : hc.refreshMs);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setScroll((s) => ({ ...s, height: el.clientHeight })));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // ------------------------------------------------ projection
  const rows = data?.rows ?? [];
  const byPid = useMemo(() => new Map(rows.map((r) => [r.pid, r])), [rows]);
  const q = query.trim().toLowerCase();
  const matches = useCallback(
    (r: ProcRow) => {
      if (chips.has("mine") && !r.isMine) return false;
      if (chips.has("system") && !r.isSystem) return false;
      if (chips.has("net") && !(r.connections > 0 || (r.netTxBps ?? 0) + (r.netRxBps ?? 0) > 0)) return false;
      if (chips.has("high") && !(r.cpu >= 10 || r.diskReadBps + r.diskWriteBps >= 1024 * 1024)) return false;
      if (!q) return true;
      return r.name.toLowerCase().includes(q) || String(r.pid) === q || (r.exe ?? "").toLowerCase().includes(q) || r.cmd.toLowerCase().includes(q);
    },
    [chips, q],
  );
  const col = COLS.find((c) => c.key === hc.sort.key) ?? COLS[4];
  const cmp = useCallback(
    (a: ProcRow, b: ProcRow) => {
      const x = col.sort(a);
      const y = col.sort(b);
      const r = x < y ? -1 : x > y ? 1 : a.pid - b.pid;
      return hc.sort.dir === "asc" ? r : -r;
    },
    [col, hc.sort.dir],
  );
  const filtering = mode === "filter" && (q.length > 0 || chips.size > 0);
  const visible = useMemo(
    () => project(rows, { tree: hc.tree, cmp, matches, filtering: filtering || chips.size > 0, collapsed }),
    [rows, hc.tree, cmp, matches, filtering, chips, collapsed],
  );
  const cols = COLS.filter((c) => hc.columns[c.key] !== false || c.key === "name");
  const ncpu = data?.logicalCpus ?? 1;

  // keep focus valid
  useEffect(() => {
    if (focused == null && visible.length) setFocused(visible[0].row.pid);
  }, [visible, focused]);
  const focusIndex = visible.findIndex((v) => v.row.pid === focused);

  const scrollTo = (idx: number) => {
    const el = scrollRef.current;
    if (!el || idx < 0) return;
    const top = idx * ROW_H;
    if (top < el.scrollTop) el.scrollTop = top;
    else if (top + ROW_H > el.scrollTop + el.clientHeight - ROW_H) el.scrollTop = top - el.clientHeight + ROW_H * 2;
  };
  const moveFocus = (delta: number) => {
    if (!visible.length) return;
    const i = Math.min(Math.max((focusIndex < 0 ? 0 : focusIndex) + delta, 0), visible.length - 1);
    setFocused(visible[i].row.pid);
    scrollTo(i);
  };

  // ------------------------------------------------ actions
  const targets = (): ProcRow[] => {
    if (marked.size) return [...marked].map((p) => byPid.get(p)).filter(Boolean) as ProcRow[];
    const f = focused != null ? byPid.get(focused) : undefined;
    return f ? [f] : [];
  };
  const report = (ok: string, e?: unknown) => setToast(e ? { msg: tb(String(e)), error: true } : { msg: ok });

  const setPriority = async (rowsT: ProcRow[], cls: PriorityClass | ((r: ProcRow) => PriorityClass)) => {
    try {
      if (typeof cls === "string") await invoke("proc_set_priority", { pids: rowsT.map((r) => r.pid), class: cls });
      else for (const r of rowsT) await invoke("proc_set_priority", { pids: [r.pid], class: cls(r) });
      report(L(`Приоритет изменён (${rowsT.length})`, `Priority changed (${rowsT.length})`));
    } catch (e) {
      report("", e);
    }
    refresh();
  };
  const stepPriority = (dir: 1 | -1) =>
    setPriority(targets(), (r) => {
      const i = PRIORITY_ORDER.indexOf((r.priority ?? "normal") as never);
      // Never step into Realtime from the keyboard — it can starve the OS.
      return PRIORITY_ORDER[Math.min(Math.max(i + dir, 0), PRIORITY_ORDER.length - 2)] as PriorityClass;
    });
  const doKill = async (m: KillMode, rowsT: ProcRow[]) => {
    try {
      await invoke("proc_kill", { pids: rowsT.map((r) => r.pid), mode: m });
      report(m === "close" ? L("WM_CLOSE отправлен", "WM_CLOSE sent") : L(`Завершено: ${rowsT.length}`, `Terminated: ${rowsT.length}`));
      setMarked(new Set());
    } catch (e) {
      report("", e);
    }
    setTimeout(refresh, 300);
  };
  const toggleMark = (pid: number) =>
    setMarked((s) => {
      const n = new Set(s);
      n.has(pid) ? n.delete(pid) : n.add(pid);
      return n;
    });
  const toggleCollapse = (pid: number) =>
    setCollapsed((s) => {
      const n = new Set(s);
      n.has(pid) ? n.delete(pid) : n.add(pid);
      return n;
    });
  const setSort = (key: string) =>
    updateConfig((c) => {
      if (c.htop.sort.key === key) c.htop.sort.dir = c.htop.sort.dir === "asc" ? "desc" : "asc";
      else c.htop.sort = { key, dir: key === "name" || key === "user" || key === "pid" ? "asc" : "desc" };
    });
  const jumpToMatch = (from = focusIndex + 1) => {
    if (!q) return;
    for (let k = 0; k < visible.length; k++) {
      const i = (from + k) % visible.length;
      if (visible[i].match) {
        setFocused(visible[i].row.pid);
        scrollTo(i);
        return;
      }
    }
  };

  // ------------------------------------------------ keyboard (htop bindings)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const k = keyName(e);
      const K = hc.keys;
      const inInput = (e.target as HTMLElement)?.tagName === "INPUT";
      if (k === K.search || k === K.filter) {
        e.preventDefault();
        if (k === K.search && mode === "search" && document.activeElement === searchRef.current) jumpToMatch();
        setMode(k === K.search ? "search" : "filter");
        searchRef.current?.focus();
        return;
      }
      if (k === "Escape") {
        if (inInput) (e.target as HTMLElement).blur();
        else if (query) setQuery("");
        else setMarked(new Set());
        return;
      }
      if (inInput) {
        if (k === "Enter" && mode === "search") jumpToMatch();
        if (k === "ArrowDown" || k === "ArrowUp") (e.target as HTMLElement).blur();
        else return;
      }
      if (k === K.tree) return e.preventDefault(), updateConfig((c) => (c.htop.tree = !c.htop.tree));
      if (k === K.sort) return e.preventDefault(), setColsAnchor(colsBtn.current);
      if (k === K.priorityUp) return e.preventDefault(), stepPriority(1);
      if (k === K.priorityDown) return e.preventDefault(), stepPriority(-1);
      if (k === K.kill) return e.preventDefault(), setKillAnchor(killBtn.current);
      if (k === K.mark && focused != null) return e.preventDefault(), toggleMark(focused), moveFocus(1);
      if (k === K.affinity) return setAffinity(targets());
      if (k === K.inspector && focused != null) return setInspect({ pid: focused, tab: 0 });
      if (k === K.environment && focused != null) return setInspect({ pid: focused, tab: 2 });
      if (k === "ArrowDown") return e.preventDefault(), moveFocus(1);
      if (k === "ArrowUp") return e.preventDefault(), moveFocus(-1);
      if (k === "PageDown") return e.preventDefault(), moveFocus(Math.floor(scroll.height / ROW_H));
      if (k === "PageUp") return e.preventDefault(), moveFocus(-Math.floor(scroll.height / ROW_H));
      if (k === "Home") return moveFocus(-1e9);
      if (k === "End") return moveFocus(1e9);
      if (k === "Enter" && focused != null) return setInspect({ pid: focused, tab: 0 });
      if (k === "Delete") return setConfirm({ mode: "terminate", rows: targets() });
      if (hc.tree && focused != null && (k === "+" || k === "-" || k === "ArrowLeft" || k === "ArrowRight")) {
        const want = k === "-" || k === "ArrowLeft";
        setCollapsed((s) => {
          const n = new Set(s);
          want ? n.add(focused) : n.delete(focused);
          return n;
        });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  // ------------------------------------------------ virtualized rows
  const start = Math.max(0, Math.floor(scroll.top / ROW_H) - 10);
  const end = Math.min(visible.length, Math.ceil((scroll.top + scroll.height) / ROW_H) + 10);
  const slice = visible.slice(start, end);
  const allMarked = visible.length > 0 && visible.every((v) => marked.has(v.row.pid));
  const t0 = targets();
  const focusRow = focused != null ? byPid.get(focused) : undefined;

  const chip = (k: FilterChip, label: string) => (
    <Chip
      key={k}
      label={label}
      variant={chips.has(k) ? "filled" : "outlined"}
      color={chips.has(k) ? "primary" : "default"}
      icon={chips.has(k) ? <CheckIcon /> : undefined}
      onClick={() =>
        setChips((s) => {
          const n = new Set(s);
          n.has(k) ? n.delete(k) : n.add(k);
          return n;
        })
      }
    />
  );

  const fkeys: [string, string, () => void][] = [
    [hc.keys.search, L("Поиск", "Search"), () => (setMode("search"), searchRef.current?.focus())],
    [hc.keys.filter, L("Фильтр", "Filter"), () => (setMode("filter"), searchRef.current?.focus())],
    [hc.keys.tree, hc.tree ? L("Список", "List") : L("Дерево", "Tree"), () => updateConfig((c) => (c.htop.tree = !c.htop.tree))],
    [hc.keys.sort, L("Сортировка", "Sort"), () => setColsAnchor(colsBtn.current)],
    [hc.keys.priorityUp, L("Приоритет ↑", "Priority ↑"), () => stepPriority(1)],
    [hc.keys.priorityDown, L("Приоритет ↓", "Priority ↓"), () => stepPriority(-1)],
    [hc.keys.kill, L("Завершить", "Kill"), () => setKillAnchor(killBtn.current)],
    [hc.keys.mark, L("Отметить", "Mark"), () => focused != null && (toggleMark(focused), moveFocus(1))],
    [hc.keys.affinity, "Affinity", () => setAffinity(targets())],
    [hc.keys.inspector, L("Сокеты/файлы", "Sockets/files"), () => focused != null && setInspect({ pid: focused, tab: 0 })],
    [hc.keys.environment, "Env", () => focused != null && setInspect({ pid: focused, tab: 2 })],
  ];

  return (
    <Box sx={{ height: "100%", minWidth: 0, display: "flex", flexDirection: "column", bgcolor: t.md.surface, color: t.md.onSurface, p: 1.5, gap: 1.25, boxSizing: "border-box" }}>
      <Meters />

      {/* Toolbar */}
      <Stack direction="row" spacing={1} alignItems="center" sx={{ flexWrap: "wrap", rowGap: 1 }}>
        <TextField
          inputRef={searchRef}
          size="small"
          placeholder={mode === "filter" ? L(`Фильтр (${hc.keys.filter}): имя, PID, путь, аргументы`, `Filter (${hc.keys.filter}): name, PID, path, arguments`) : L(`Поиск (${hc.keys.search}): Enter — следующее совпадение`, `Search (${hc.keys.search}): Enter — next match`)}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            if (mode === "search") setTimeout(() => jumpToMatch(0), 0);
          }}
          sx={{ width: 380 }}
          slotProps={{
            input: {
              startAdornment: (
                <InputAdornment position="start">
                  <Tooltip title={mode === "filter" ? L("Режим фильтра: скрывает несовпадающие", "Filter mode: hides non-matching") : L("Режим поиска: переход по совпадениям", "Search mode: jump between matches")}>
                    <IconButton size="small" onClick={() => setMode(mode === "filter" ? "search" : "filter")}>
                      {mode === "filter" ? <FilterListIcon fontSize="small" /> : <SearchIcon fontSize="small" />}
                    </IconButton>
                  </Tooltip>
                </InputAdornment>
              ),
              endAdornment: query && (
                <IconButton size="small" onClick={() => setQuery("")}>
                  <CloseIcon fontSize="small" />
                </IconButton>
              ),
            },
          }}
        />
        {chip("mine", L("Только мои", "Mine only"))}
        {chip("system", L("Системные", "System"))}
        {chip("net", L("Активная сеть", "Active network"))}
        {chip("high", L("Высокая нагрузка CPU/Disk", "High CPU/Disk load"))}
        <Box sx={{ flex: 1 }} />
        <ToggleButtonGroup size="small" exclusive value={hc.tree ? "tree" : "flat"} onChange={(_, v) => v && updateConfig((c) => (c.htop.tree = v === "tree"))}>
          <ToggleButton value="flat">
            <ViewListIcon fontSize="small" sx={{ mr: 0.5 }} /> {L("Список", "List")}
          </ToggleButton>
          <ToggleButton value="tree">
            <AccountTreeIcon fontSize="small" sx={{ mr: 0.5 }} /> {L("Дерево", "Tree")}
          </ToggleButton>
        </ToggleButtonGroup>
        <Tooltip title={L(`Колонки и сортировка (${hc.keys.sort})`, `Columns & sorting (${hc.keys.sort})`)}>
          <IconButton ref={colsBtn} onClick={(e) => setColsAnchor(e.currentTarget)}>
            <ViewColumnIcon />
          </IconButton>
        </Tooltip>
        <Tooltip title={paused ? L("Продолжить обновление", "Resume updates") : L("Пауза", "Pause")}>
          <IconButton onClick={() => setPaused((p) => !p)}>{paused ? <PlayArrowIcon /> : <PauseIcon />}</IconButton>
        </Tooltip>
      </Stack>

      {/* Selection action bar: buttons first and always in place; the status (its length changes with the
          selection) sits on the right in a fixed-width slot, so nothing jumps. */}
      <Stack direction="row" spacing={1} alignItems="center" sx={{ minHeight: 36, "& > .MuiButton-root": { flexShrink: 0, whiteSpace: "nowrap" } }}>
        <Button size="small" startIcon={<SpeedIcon />} disabled={!t0.length} onClick={(e) => setPrioAnchor(e.currentTarget)} sx={{ bgcolor: t.md.secondaryContainer, color: t.md.onSecondaryContainer }}>
          {L("Приоритет", "Priority")}
        </Button>
        <Button size="small" startIcon={<MemoryIcon />} disabled={!t0.length} onClick={() => setAffinity(t0)} sx={{ bgcolor: t.md.secondaryContainer, color: t.md.onSecondaryContainer }}>
          Affinity
        </Button>
        <Button size="small" startIcon={<InfoOutlinedIcon />} disabled={focused == null} onClick={() => focused != null && setInspect({ pid: focused, tab: 0 })} sx={{ bgcolor: t.md.secondaryContainer, color: t.md.onSecondaryContainer }}>
          {L("Инспектор", "Inspector")}
        </Button>
        {/* Tonal, not filled red: a destructive action should not be the loudest thing on screen while idle. */}
        <Button ref={killBtn} size="small" startIcon={<DeleteForeverIcon />} disabled={!t0.length} onClick={(e) => setKillAnchor(e.currentTarget)} sx={{ bgcolor: alpha(t.md.error, 0.12), color: t.md.error, "&:hover": { bgcolor: alpha(t.md.error, 0.2) } }}>
          {L("Завершить…", "Kill…")}
        </Button>
        <Button size="small" onClick={() => setMarked(new Set())} sx={{ visibility: marked.size ? "visible" : "hidden" }}>
          {L("Снять отметки", "Clear marks")}
        </Button>
        <Box sx={{ flex: 1 }} />
        {data && !data.netTracking && (
          <Tooltip title={`${L("Сеть по процессам: нужен администратор. Нажмите, чтобы перезапустить.", "Per-process network needs administrator rights. Click to restart.")} ${tb(data.netStatus)}`}>
            <IconButton size="small" aria-label={L("Сеть по процессам: нужен администратор", "Per-process network: Administrator required")} onClick={() => invoke("relaunch_as_admin").catch((e) => report("", e))}>
              <AdminPanelSettingsIcon fontSize="small" />
            </IconButton>
          </Tooltip>
        )}
        <Button size="small" startIcon={<KeyboardIcon />} onClick={(e) => setKeysAnchor(e.currentTarget)} sx={{ color: "text.secondary" }}>
          {L("Клавиши", "Keys")}
        </Button>
        <Typography variant="body2" color="text.secondary" noWrap sx={{ flex: "0 1 320px", minWidth: 0, textAlign: "right", fontVariantNumeric: "tabular-nums" }}>
          {marked.size ? L(`Отмечено: ${marked.size}`, `Marked: ${marked.size}`) : focusRow ? `${focusRow.name} · PID ${focusRow.pid}` : ""} · {L(`показано ${visible.length} из ${rows.length}`, `showing ${visible.length} of ${rows.length}`)}
        </Typography>
      </Stack>

      {error && <Alert severity="error">{tb(error)}</Alert>}

      {/* Table */}
      <Paper variant="outlined" sx={{ flex: 1, minHeight: 0, borderRadius: 4, overflow: "hidden", display: "flex", flexDirection: "column", bgcolor: t.md.surfaceContainerLowest }}>
        <Box ref={scrollRef} onScroll={(e) => setScroll({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })} sx={{ flex: 1, overflow: "auto" }}>
          <Table size="small" stickyHeader sx={{ tableLayout: "fixed", minWidth: 48 + 260 + cols.reduce((w, c) => w + (c.width ?? 0), 0), "& td, & th": { py: 0, px: 1, height: ROW_H, fontSize: 13, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" } }}>
            <TableHead>
              <TableRow>
                <TableCell padding="checkbox" sx={{ width: 48, bgcolor: t.md.surfaceContainer, overflow: "visible !important" }}>
                  <Checkbox
                    size="small"
                    sx={{ p: 0.5 }}
                    checked={allMarked}
                    indeterminate={marked.size > 0 && !allMarked}
                    onChange={() => setMarked(allMarked ? new Set() : new Set(visible.map((v) => v.row.pid)))}
                  />
                </TableCell>
                {cols.map((c) => (
                  <TableCell key={c.key} align={c.align} sx={{ width: c.width, bgcolor: t.md.surfaceContainer, fontWeight: 600 }}>
                    <TableSortLabel active={hc.sort.key === c.key} direction={hc.sort.key === c.key ? hc.sort.dir : "desc"} onClick={() => setSort(c.key)}>
                      {c.label}
                    </TableSortLabel>
                  </TableCell>
                ))}
              </TableRow>
            </TableHead>
            <TableBody>
              {start > 0 && (
                <TableRow sx={{ height: start * ROW_H }}>
                  <TableCell colSpan={cols.length + 1} sx={{ p: "0 !important", border: 0 }} />
                </TableRow>
              )}
              {slice.map((v) => {
                const r = v.row;
                const isFocus = r.pid === focused;
                const isMarked = marked.has(r.pid);
                return (
                  <TableRow
                    key={r.pid}
                    hover
                    selected={isMarked}
                    onClick={(e) => {
                      setFocused(r.pid);
                      if (e.ctrlKey) toggleMark(r.pid);
                    }}
                    onDoubleClick={() => setInspect({ pid: r.pid, tab: 0 })}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      setFocused(r.pid);
                      setCtx({ x: e.clientX, y: e.clientY });
                    }}
                    sx={{
                      cursor: "default",
                      outline: isFocus ? `2px solid ${t.md.primary}` : undefined,
                      outlineOffset: -2,
                      bgcolor: isMarked ? alpha(t.md.primary, 0.14) : v.match && mode === "search" && q ? alpha(t.md.warn, 0.1) : undefined,
                      "& td": { color: r.isSystem ? "text.secondary" : undefined },
                    }}
                  >
                    <TableCell padding="checkbox" sx={{ overflow: "visible !important" }}>
                      <Checkbox size="small" sx={{ p: 0.5 }} checked={isMarked} onClick={(e) => e.stopPropagation()} onChange={() => toggleMark(r.pid)} />
                    </TableCell>
                    {cols.map((c) => (
                      <TableCell key={c.key} align={c.align} sx={{ fontVariantNumeric: "tabular-nums" }}>
                        {renderCell(c.key, r, v, hc.tree, ncpu, () => toggleCollapse(r.pid), mode === "search" || filtering ? query.trim() : "")}
                      </TableCell>
                    ))}
                  </TableRow>
                );
              })}
              {end < visible.length && (
                <TableRow sx={{ height: (visible.length - end) * ROW_H }}>
                  <TableCell colSpan={cols.length + 1} sx={{ p: "0 !important", border: 0 }} />
                </TableRow>
              )}
            </TableBody>
          </Table>
        </Box>
      </Paper>

      {/* Keys: behind one button (the two rows of chips took table space and looked like filters). */}
      <Popover open={!!keysAnchor} anchorEl={keysAnchor} onClose={() => setKeysAnchor(null)} anchorOrigin={{ vertical: "top", horizontal: "right" }} transformOrigin={{ vertical: "bottom", horizontal: "right" }}>
        <Box sx={{ p: 1, display: "grid", gridTemplateColumns: "auto 1fr", minWidth: 220 }}>
          {fkeys.map(([k, label, fn]) => (
            <Box
              key={label}
              component="button"
              onClick={() => {
                setKeysAnchor(null);
                fn();
              }}
              sx={{ all: "unset", display: "contents", cursor: "pointer", "&:hover > *": { bgcolor: alpha(t.md.onSurface, 0.08) } }}
            >
              <Box sx={{ px: 1, py: 0.5, borderRadius: "8px 0 0 8px", fontWeight: 700, color: t.md.primary, fontFamily: "monospace" }}>{k}</Box>
              <Box sx={{ px: 1, py: 0.5, borderRadius: "0 8px 8px 0" }}>{label}</Box>
            </Box>
          ))}
        </Box>
      </Popover>

      {/* Context menu */}
      <Menu open={ctx != null} onClose={() => setCtx(null)} anchorReference="anchorPosition" anchorPosition={ctx ? { top: ctx.y, left: ctx.x } : undefined}>
        <MenuItem onClick={() => (setCtx(null), focused != null && setInspect({ pid: focused, tab: 0 }))}>
          <ListItemIcon>
            <InfoOutlinedIcon fontSize="small" />
          </ListItemIcon>
          <ListItemText primary={L("Инспектор", "Inspector")} secondary={`${hc.keys.inspector} / Enter`} />
        </MenuItem>
        <MenuItem onClick={(e) => setPrioAnchor(e.currentTarget)}>
          <ListItemIcon>
            <SpeedIcon fontSize="small" />
          </ListItemIcon>
          <ListItemText primary={L("Приоритет", "Priority")} secondary={`${hc.keys.priorityUp} / ${hc.keys.priorityDown}`} />
          <ChevronRightIcon fontSize="small" />
        </MenuItem>
        <MenuItem onClick={() => (setCtx(null), setAffinity(targets()))}>
          <ListItemIcon>
            <MemoryIcon fontSize="small" />
          </ListItemIcon>
          <ListItemText primary={L("Привязка к ядрам (Affinity)…", "CPU affinity…")} secondary={hc.keys.affinity} />
        </MenuItem>
        <Divider />
        <MenuItem onClick={() => (setCtx(null), setConfirm({ mode: "close", rows: targets() }))}>
          <ListItemIcon>
            <CloseIcon fontSize="small" />
          </ListItemIcon>
          <ListItemText primary={L("Закрыть (WM_CLOSE)", "Close (WM_CLOSE)")} />
        </MenuItem>
        <MenuItem onClick={() => (setCtx(null), setConfirm({ mode: "terminate", rows: targets() }))} sx={{ color: t.md.error }}>
          <ListItemIcon>
            <DeleteForeverIcon fontSize="small" color="error" />
          </ListItemIcon>
          <ListItemText primary={L("Снять задачу (TerminateProcess)", "End task (TerminateProcess)")} secondary="Delete" />
        </MenuItem>
        <MenuItem onClick={() => (setCtx(null), setConfirm({ mode: "tree", rows: targets() }))} sx={{ color: t.md.error }}>
          <ListItemIcon>
            <AccountTreeOutlinedIcon fontSize="small" color="error" />
          </ListItemIcon>
          <ListItemText primary={L("Завершить дерево процессов", "Kill process tree")} />
        </MenuItem>
        <Divider />
        <MenuItem onClick={() => (setCtx(null), focusRow && navigator.clipboard.writeText(focusRow.exe ?? focusRow.name))}>
          <ListItemIcon>
            <ContentCopyIcon fontSize="small" />
          </ListItemIcon>
          <ListItemText primary={L("Копировать путь", "Copy path")} />
        </MenuItem>
      </Menu>

      {/* Priority menu */}
      <Menu open={prioAnchor != null} anchorEl={prioAnchor} onClose={() => setPrioAnchor(null)} anchorOrigin={{ vertical: "top", horizontal: "right" }}>
        {[...PRIORITY_ORDER].reverse().map((p) => (
          <MenuItem
            key={p}
            selected={t0.length === 1 && t0[0].priority === p}
            onClick={() => {
              setPrioAnchor(null);
              setCtx(null);
              setPriority(targets(), p as PriorityClass);
            }}
          >
            <ListItemText primary={PRIORITY_LABELS[p]} secondary={p === "realtime" ? L("Может заблокировать систему", "May freeze the system") : undefined} />
          </MenuItem>
        ))}
      </Menu>

      {/* Kill menu (F9) */}
      <Menu open={killAnchor != null} anchorEl={killAnchor} onClose={() => setKillAnchor(null)}>
        <MenuItem onClick={() => (setKillAnchor(null), setConfirm({ mode: "close", rows: targets() }))}>{L("Мягко закрыть (WM_CLOSE)", "Close gracefully (WM_CLOSE)")}</MenuItem>
        <MenuItem onClick={() => (setKillAnchor(null), setConfirm({ mode: "terminate", rows: targets() }))}>{L("Принудительно (TerminateProcess)", "Force (TerminateProcess)")}</MenuItem>
        <MenuItem onClick={() => (setKillAnchor(null), setConfirm({ mode: "tree", rows: targets() }))}>{L("Завершить дерево процессов", "Kill process tree")}</MenuItem>
      </Menu>

      {/* Columns & sort (F6) */}
      <Menu open={colsAnchor != null} anchorEl={colsAnchor} onClose={() => setColsAnchor(null)}>
        <Typography variant="overline" sx={{ px: 2, color: "text.secondary" }}>
          {L("Колонки · клик по заголовку — сортировка", "Columns · click a header to sort")}
        </Typography>
        {COLS.filter((c) => c.key !== "name").map((c) => (
          <MenuItem key={c.key} dense onClick={() => updateConfig((cfg) => (cfg.htop.columns[c.key] = cfg.htop.columns[c.key] === false))}>
            <Checkbox size="small" checked={hc.columns[c.key] !== false} sx={{ p: 0.25, mr: 1 }} />
            <ListItemText primary={c.label} />
            <Button
              size="small"
              onClick={(e) => {
                e.stopPropagation();
                setSort(c.key);
              }}
            >
              {hc.sort.key === c.key ? (hc.sort.dir === "asc" ? "▲" : "▼") : L("сорт.", "sort")}
            </Button>
          </MenuItem>
        ))}
      </Menu>

      {/* Confirm kill */}
      <Dialog open={confirm != null} onClose={() => setConfirm(null)}>
        <DialogTitle>
          {confirm?.mode === "close" ? L("Закрыть окна процессов?", "Close process windows?") : confirm?.mode === "tree" ? L("Завершить дерево процессов?", "Kill process tree?") : L("Принудительно завершить?", "Force terminate?")}
        </DialogTitle>
        <DialogContent>
          <DialogContentText>
            {confirm?.mode === "close"
              ? L("Приложениям будет отправлено WM_CLOSE — они смогут сохранить данные.", "Applications will receive WM_CLOSE and can save their data.")
              : confirm?.mode === "tree"
                ? L("Процесс и все его дочерние процессы будут сняты через TerminateProcess. Несохранённые данные будут потеряны.", "The process and all its child processes will be killed via TerminateProcess. Unsaved data will be lost.")
                : L("TerminateProcess немедленно завершает процесс. Несохранённые данные будут потеряны.", "TerminateProcess ends the process immediately. Unsaved data will be lost.")}
          </DialogContentText>
          <Box sx={{ mt: 1.5, maxHeight: 200, overflow: "auto" }}>
            {confirm?.rows.map((r) => (
              <Typography key={r.pid} variant="body2" sx={{ fontVariantNumeric: "tabular-nums" }}>
                <b>{r.name}</b> · PID {r.pid} · {r.user}
              </Typography>
            ))}
          </Box>
        </DialogContent>
        <DialogActions sx={{ px: 3, pb: 2 }}>
          <Button onClick={() => setConfirm(null)}>{L("Отмена", "Cancel")}</Button>
          <Button
            variant="contained"
            color={confirm?.mode === "close" ? "primary" : "error"}
            onClick={() => {
              if (confirm) doKill(confirm.mode, confirm.rows);
              setConfirm(null);
            }}
          >
            {confirm?.mode === "close" ? L("Закрыть", "Close") : L("Завершить", "Kill")}
          </Button>
        </DialogActions>
      </Dialog>

      <AffinityDialog targets={affinity} onClose={() => setAffinity([])} onDone={(m) => report(m)} />
      <Inspector pid={inspect?.pid ?? null} tab={inspect?.tab ?? 0} onTab={(tab) => setInspect((s) => (s ? { ...s, tab } : s))} onClose={() => setInspect(null)} />
      <Snackbar open={toast != null} autoHideDuration={4000} onClose={() => setToast(null)} anchorOrigin={{ vertical: "bottom", horizontal: "center" }}>
        <Alert severity={toast?.error ? "error" : "success"} variant="filled" onClose={() => setToast(null)}>
          {toast?.msg}
        </Alert>
      </Snackbar>
    </Box>
  );
}
