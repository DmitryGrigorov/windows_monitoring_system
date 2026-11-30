// "Pomodoro" tab of the planner: hero timer card, today's tasks, focus statistics; plus the compact card for the calendar tab.
// Ported from World Clock src/renderer/src/widget/Pomodoro.tsx (PomodoroCard) and the stats part of
// src/renderer/src/settings/tabs/PomodoroTab.tsx.
import { useMemo, useState } from "react";
import { Box, Button, CircularProgress, IconButton, MenuItem, Select, Slider, ToggleButton, ToggleButtonGroup, Typography, useTheme } from "@mui/material";
import PauseRounded from "@mui/icons-material/PauseRounded";
import PlayArrowRounded from "@mui/icons-material/PlayArrowRounded";
import SkipNextRounded from "@mui/icons-material/SkipNextRounded";
import StopRounded from "@mui/icons-material/StopRounded";
import ReplayRounded from "@mui/icons-material/ReplayRounded";
import GraphicEqRounded from "@mui/icons-material/GraphicEqRounded";
import AddRounded from "@mui/icons-material/AddRounded";
import RemoveRounded from "@mui/icons-material/RemoveRounded";
import DeleteOutlineRounded from "@mui/icons-material/DeleteOutlineRounded";
import SettingsRounded from "@mui/icons-material/SettingsRounded";
import { invoke } from "@tauri-apps/api/core";
import type { Config } from "../config";
import { L } from "../i18n";
import { updateConfig, useNow } from "../store";
import { alpha, type MdRoles } from "../theme";
import { dateKey, itemsForDay, timeRange } from "../wc/events";
import { locale, tr } from "../wc/i18n";
import { displayMs, formatClock, IDLE_STATE, parseTaskInput, PHASE_LABELS, progressOf, type PomoSession, type PomodoroState } from "../wc/pomodoro";
import { useEvents, useToday, wcConfig } from "./data";
import { activeProfile, allProfiles, clearPomodoroHistory, phaseColor, pomodoroCmd, usePomodoro, usePomodoroHistory } from "./pomodoro";
import { FocusButton } from "./tasksUi";

type Ambient = Config["pomodoro"]["ambient"];
/** tr() keys — translated at render time. */
export const AMBIENT_KINDS: { id: Ambient; label: string }[] = [
  { id: "off", label: "Тишина" },
  { id: "white", label: "Белый шум" },
  { id: "pink", label: "Розовый шум" },
  { id: "brown", label: "Коричневый шум" },
  { id: "rain", label: "Дождь" },
  { id: "tick", label: "Тиканье часов" },
];

/** «Сессия 2/4» */
export function sessionLabel(cfg: Config, s: PomodoroState): string {
  const p = activeProfile(cfg);
  if (p.flow) return s.phase === "flowBreak" ? tr(PHASE_LABELS.flowBreak) : tr("Flowtime");
  const n = s.phase === "work" ? s.completedInSet + 1 : Math.max(1, s.completedInSet);
  return tr("Сессия {n}/{total}", { n: ((n - 1) % p.cycles) + 1, total: p.cycles });
}

const pausedText = (s: PomodoroState) => tr(s.pausedReason === "lock" ? "пауза (экран заблокирован)" : s.pausedReason === "afk" ? "пауза (вас нет)" : "пауза");

/** Hero timer card: big ring with mm:ss, phase, task, primary Play/Pause, Skip/Reset, Focus/Break, preset, ambient. */
export function PomodoroCard({ cfg, ring = 220 }: { cfg: Config; ring?: number }) {
  const c = useTheme().md;
  const now = useNow();
  const s = usePomodoro() ?? IDLE_STATE;
  const [input, setInput] = useState("");
  const idle = s.phase === "idle";
  const color = phaseColor(cfg, c, s);
  const profile = activeProfile(cfg);
  const ms = idle ? profile.work * 60_000 : displayMs(s, now.getTime());
  const pct = idle ? 0 : progressOf(s, now.getTime()) * 100;
  const isBreak = s.phase === "short" || s.phase === "long" || s.phase === "flowBreak";
  const start = () => {
    pomodoroCmd("start", input.trim() ? parseTaskInput(input) : s.task);
    setInput("");
  };
  const pm = cfg.pomodoro;

  return (
    <Box sx={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 2, width: "100%", height: "100%" }}>
      <Box sx={{ display: "flex", alignItems: "center", gap: 1, width: "100%" }}>
        <Select
          size="small"
          value={allProfiles(cfg).some((p) => p.id === pm.profileId) ? pm.profileId : profile.id}
          onChange={(e) => updateConfig((d) => void (d.pomodoro.profileId = String(e.target.value)))}
          sx={{ flex: 1, borderRadius: "8px", bgcolor: c.surfaceContainerHigh, "& fieldset": { border: "none" } }}
        >
          {allProfiles(cfg).map((p) => (
            <MenuItem key={p.id} value={p.id}>
              {tr(p.name)}
            </MenuItem>
          ))}
        </Select>
        <IconButton onClick={() => void invoke("open_window", { name: "settings" })} title={L("Настройки Pomodoro", "Pomodoro settings")}>
          <SettingsRounded />
        </IconButton>
      </Box>

      <Box sx={{ position: "relative", width: ring, height: ring, mt: 1 }}>
        <CircularProgress variant="determinate" value={100} size={ring} thickness={2.4} sx={{ position: "absolute", color: alpha(color, 0.16) }} />
        <CircularProgress
          variant="determinate"
          value={pct}
          size={ring}
          thickness={2.4}
          sx={{ position: "absolute", color, "& .MuiCircularProgress-circle": { strokeLinecap: "round", transition: "stroke-dashoffset .9s linear" } }}
        />
        <Box sx={{ position: "absolute", inset: 0, display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center", gap: 0.5 }}>
          {/* The label sits in the narrow top part of the circle: it is limited to the chord there and may
              take two lines («Короткий / перерыв»). The height is reserved for two lines in every phase,
              so the clock below never moves. */}
          <Typography
            sx={{
              fontSize: ring < 180 ? 12 : 13,
              fontWeight: 600,
              color,
              lineHeight: 1.15,
              textAlign: "center",
              maxWidth: Math.round(ring * 0.5),
              minHeight: "2.3em",
              display: "flex",
              alignItems: "flex-end",
              justifyContent: "center",
              textWrap: "balance",
            }}
          >
            {tr(PHASE_LABELS[s.phase])}
          </Typography>
          <Typography sx={{ fontSize: Math.round(ring * 0.24), fontWeight: 400, fontVariantNumeric: "tabular-nums", letterSpacing: -1.5, lineHeight: 1, color: c.onSurface }}>{formatClock(ms)}</Typography>
          <Typography variant="caption" sx={{ color: c.onSurfaceVariant, minHeight: 20 }}>
            {!s.running && !idle ? pausedText(s) : idle ? "" : sessionLabel(cfg, s)}
          </Typography>
        </Box>
      </Box>

      <Box sx={{ width: "100%", textAlign: "center", minHeight: 40 }}>
        {idle ? (
          <Box
            component="input"
            value={input}
            onChange={(e: React.ChangeEvent<HTMLInputElement>) => setInput(e.target.value)}
            onKeyDown={(e: React.KeyboardEvent) => e.key === "Enter" && start()}
            placeholder={s.task?.title || tr("Над чем работаем?")}
            sx={{
              all: "unset",
              boxSizing: "border-box",
              width: "100%",
              px: 1.5,
              py: 1,
              textAlign: "center",
              borderRadius: "8px",
              fontSize: 15,
              bgcolor: c.surfaceContainerHigh,
              color: c.onSurface,
              "&::placeholder": { color: c.onSurfaceVariant },
              "&:focus": { outline: `2px solid ${c.primary}` },
            }}
          />
        ) : (
          <>
            <Typography noWrap sx={{ fontSize: 16, fontWeight: 600 }} title={s.task?.title}>
              {s.task?.title || tr("Без задачи")}
            </Typography>
            {s.task?.tag && (
              <Typography variant="caption" sx={{ color: c.onSurfaceVariant }}>
                #{s.task.tag}
              </Typography>
            )}
          </>
        )}
      </Box>

      <Box sx={{ display: "flex", alignItems: "center", gap: 1.5 }}>
        <IconButton onClick={() => pomodoroCmd("reset")} disabled={idle} title={tr("Сбросить")} sx={{ bgcolor: c.surfaceContainerHigh, width: 44, height: 44 }}>
          <ReplayRounded />
        </IconButton>
        <IconButton
          onClick={() => (idle ? start() : pomodoroCmd("toggle"))}
          title={idle ? tr("Старт") : s.running ? tr("Пауза") : tr("Продолжить")}
          sx={{ width: 72, height: 72, bgcolor: color, color: c.onPrimary, "&:hover": { bgcolor: color, filter: "brightness(1.08)" } }}
        >
          {s.running ? <PauseRounded sx={{ fontSize: 36 }} /> : <PlayArrowRounded sx={{ fontSize: 36 }} />}
        </IconButton>
        {s.phase === "flow" ? (
          <IconButton onClick={() => pomodoroCmd("stopFlow")} title={tr("Завершить поток и отдохнуть")} sx={{ bgcolor: c.surfaceContainerHigh, width: 44, height: 44 }}>
            <StopRounded />
          </IconButton>
        ) : (
          <IconButton onClick={() => pomodoroCmd("skip")} disabled={idle} title={tr("Пропустить этап")} sx={{ bgcolor: c.surfaceContainerHigh, width: 44, height: 44 }}>
            <SkipNextRounded />
          </IconButton>
        )}
      </Box>

      <Box sx={{ display: "flex", alignItems: "center", gap: 1, width: "100%" }}>
        <IconButton size="small" onClick={() => pomodoroCmd("minus")} title={L("Меньше времени", "Less time")}>
          <RemoveRounded fontSize="small" />
        </IconButton>
        <ToggleButtonGroup
          exclusive
          fullWidth
          size="small"
          value={idle ? null : isBreak ? "break" : "focus"}
          onChange={(_, v) => v && pomodoroCmd(v === "break" ? "break" : "focus")}
          sx={{ "& .MuiToggleButton-root": { borderRadius: "8px", py: 0.5 } }}
        >
          <ToggleButton value="focus">{tr("Фокус")}</ToggleButton>
          <ToggleButton value="break">{tr("Перерыв")}</ToggleButton>
        </ToggleButtonGroup>
        <IconButton size="small" onClick={() => pomodoroCmd("plus")} title={L("Больше времени", "More time")}>
          <AddRounded fontSize="small" />
        </IconButton>
      </Box>

      <Box sx={{ flex: 1 }} />
      <Box sx={{ display: "flex", alignItems: "center", gap: 1.5, width: "100%", px: 1.5, py: 1, borderRadius: "12px", bgcolor: c.surfaceContainer }}>
        <GraphicEqRounded sx={{ color: pm.ambient !== "off" ? color : c.onSurfaceVariant }} />
        <Select
          variant="standard"
          disableUnderline
          value={pm.ambient}
          onChange={(e) => updateConfig((d) => void (d.pomodoro.ambient = e.target.value as Ambient))}
          sx={{ fontSize: 14, minWidth: 130 }}
        >
          {AMBIENT_KINDS.map((a) => (
            <MenuItem key={a.id} value={a.id}>
              {tr(a.label)}
            </MenuItem>
          ))}
        </Select>
        <Slider
          size="small"
          disabled={pm.ambient === "off"}
          value={pm.ambientVolume}
          min={0}
          max={100}
          onChange={(_, v) => updateConfig((d) => void (d.pomodoro.ambientVolume = v as number))}
          sx={{ flex: 1, color }}
          aria-label={L("Громкость фона", "Ambient volume")}
        />
      </Box>
    </Box>
  );
}

// ---------------------------------------------------------------- compact card (calendar tab)

/** Small timer card for the calendar column: 56 px ring with mm:ss, phase, task, controls, Focus/Break. */
export function PomodoroMini({ cfg }: { cfg: Config }) {
  const c = useTheme().md;
  const now = useNow();
  const s = usePomodoro() ?? IDLE_STATE;
  const idle = s.phase === "idle";
  const color = phaseColor(cfg, c, s);
  const profile = activeProfile(cfg);
  const ms = idle ? profile.work * 60_000 : displayMs(s, now.getTime());
  const pct = idle ? 0 : progressOf(s, now.getTime()) * 100;
  const ring = 56;
  const isBreak = s.phase === "short" || s.phase === "long" || s.phase === "flowBreak";
  const iconSx = { width: 32, height: 32 };
  return (
    <Box sx={{ p: 1.5, borderRadius: "12px", bgcolor: c.surfaceContainerLow, border: `1px solid ${c.outlineVariant}`, display: "flex", flexDirection: "column", gap: 1 }}>
      <Box sx={{ display: "flex", alignItems: "center", gap: 1.5 }}>
        <Box sx={{ position: "relative", width: ring, height: ring, flexShrink: 0 }}>
          <CircularProgress variant="determinate" value={100} size={ring} thickness={3.5} sx={{ position: "absolute", color: alpha(color, 0.18) }} />
          <CircularProgress
            variant="determinate"
            value={pct}
            size={ring}
            thickness={3.5}
            sx={{ position: "absolute", color, "& .MuiCircularProgress-circle": { strokeLinecap: "round", transition: "stroke-dashoffset .9s linear" } }}
          />
          <Box sx={{ position: "absolute", inset: 0, display: "grid", placeItems: "center", fontSize: 13, fontWeight: 600, fontVariantNumeric: "tabular-nums" }}>{formatClock(ms)}</Box>
        </Box>
        <Box sx={{ flex: 1, minWidth: 0 }}>
          <Typography sx={{ fontSize: 12, fontWeight: 600, color }}>
            {tr(PHASE_LABELS[s.phase])}
            {!s.running && !idle ? ` · ${pausedText(s)}` : ""}
          </Typography>
          <Typography variant="body2" noWrap sx={{ fontWeight: 500 }} title={s.task?.title}>
            {s.task?.title || (idle ? tr("Над чем работаем?") : tr("Без задачи"))}
          </Typography>
          <Typography variant="caption" noWrap component="div" sx={{ color: c.onSurfaceVariant }}>
            {idle ? tr(profile.name) : sessionLabel(cfg, s)}
          </Typography>
        </Box>
        <IconButton
          onClick={() => pomodoroCmd(idle ? "start" : "toggle")}
          title={idle ? tr("Старт") : s.running ? tr("Пауза") : tr("Продолжить")}
          sx={{ ...iconSx, width: 40, height: 40, bgcolor: color, color: c.onPrimary, "&:hover": { bgcolor: color, filter: "brightness(1.08)" } }}
        >
          {s.running ? <PauseRounded /> : <PlayArrowRounded />}
        </IconButton>
      </Box>
      <Box sx={{ display: "flex", alignItems: "center", gap: 0.5 }}>
        <ToggleButtonGroup
          exclusive
          size="small"
          value={idle ? null : isBreak ? "break" : "focus"}
          onChange={(_, v) => v && pomodoroCmd(v === "break" ? "break" : "focus")}
          sx={{ "& .MuiToggleButton-root": { py: 0.25, px: 1.5, fontSize: 12, borderRadius: "8px" } }}
        >
          <ToggleButton value="focus">{tr("Фокус")}</ToggleButton>
          <ToggleButton value="break">{tr("Перерыв")}</ToggleButton>
        </ToggleButtonGroup>
        <Box sx={{ flex: 1 }} />
        {s.phase === "flow" ? (
          <IconButton size="small" onClick={() => pomodoroCmd("stopFlow")} title={tr("Завершить поток и отдохнуть")} sx={iconSx}>
            <StopRounded fontSize="small" />
          </IconButton>
        ) : (
          <IconButton size="small" disabled={idle} onClick={() => pomodoroCmd("skip")} title={tr("Пропустить этап")} sx={iconSx}>
            <SkipNextRounded fontSize="small" />
          </IconButton>
        )}
        <IconButton size="small" disabled={idle} onClick={() => pomodoroCmd("reset")} title={tr("Сбросить")} sx={iconSx}>
          <ReplayRounded fontSize="small" />
        </IconButton>
      </Box>
    </Box>
  );
}

// ---------------------------------------------------------------- statistics

const dayId = (ms: number) => {
  const d = new Date(ms);
  return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
};
export const fmtMin = (ms: number) => {
  const m = Math.round(ms / 60_000);
  return m >= 60 ? tr("{h} ч {m} мин", { h: Math.floor(m / 60), m: m % 60 }) : tr("{m} мин", { m });
};

function useStats() {
  const history = usePomodoroHistory();
  return useMemo(() => {
    const now = new Date();
    const days = Array.from({ length: 7 }, (_, i) => {
      const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 6 + i);
      const list = history.filter((s) => dayId(s.start) === dayId(d.getTime()));
      return { d, ms: list.reduce((a, s) => a + s.ms, 0), count: list.length };
    });
    const week = history.filter((s) => s.start >= days[0].d.getTime());
    const group = (key: (s: PomoSession) => string) => {
      const m = new Map<string, number>();
      for (const s of week) m.set(key(s), (m.get(key(s)) ?? 0) + s.ms);
      return [...m.entries()].sort((a, b) => b[1] - a[1]).slice(0, 6);
    };
    return {
      empty: history.length === 0,
      days,
      today: days[6],
      weekMs: week.reduce((a, s) => a + s.ms, 0),
      weekCount: week.length,
      tags: group((s) => (s.tag ? `#${s.tag}` : tr("без тега"))),
      tasks: group((s) => s.title || tr("Без задачи")),
    };
  }, [history]);
}

type Stats = ReturnType<typeof useStats>;

const cardSx = (c: MdRoles) => ({ p: 2, borderRadius: "12px", bgcolor: c.surfaceContainerLow, border: `1px solid ${c.outlineVariant}`, minWidth: 0 }) as const;

function Title({ children, action }: { children: React.ReactNode; action?: React.ReactNode }) {
  const c = useTheme().md;
  return (
    <Box sx={{ display: "flex", alignItems: "center", gap: 1, mb: 1, minHeight: 28 }}>
      <Typography sx={{ fontSize: 13, fontWeight: 600, color: c.onSurfaceVariant, flex: 1 }}>{children}</Typography>
      {action}
    </Box>
  );
}

function BigNumber({ label, value, sub }: { label: string; value: string; sub: string }) {
  const c = useTheme().md;
  return (
    <Box sx={cardSx(c)}>
      <Title>{label}</Title>
      <Typography sx={{ fontSize: 32, fontWeight: 400, lineHeight: 1.1, fontVariantNumeric: "tabular-nums" }}>{value}</Typography>
      <Typography variant="body2" sx={{ color: c.onSurfaceVariant }}>
        {sub}
      </Typography>
    </Box>
  );
}

function WeekChart({ stats }: { stats: Stats }) {
  const c = useTheme().md;
  const max = Math.max(30 * 60_000, ...stats.days.map((d) => d.ms));
  const W = 560;
  const H = 110;
  const bw = 40;
  const gap = (W - bw * 7) / 6;
  const wd = new Intl.DateTimeFormat(locale(), { weekday: "short" });
  return (
    <Box sx={cardSx(c)}>
      <Title
        action={
          <Button size="small" color="error" startIcon={<DeleteOutlineRounded />} onClick={clearPomodoroHistory} disabled={stats.empty} sx={{ borderRadius: "8px" }}>
            {tr("Очистить историю")}
          </Button>
        }
      >
        {L("Минуты фокуса за 7 дней", "Focus minutes, last 7 days")}
      </Title>
      <svg viewBox={`0 -18 ${W} ${H + 40}`} width="100%" height={H + 40} preserveAspectRatio="xMidYMid meet" style={{ display: "block" }} role="img" aria-label={tr("Фокус за неделю")}>
        <line x1={0} x2={W} y1={H} y2={H} stroke={c.outlineVariant} />
        {stats.days.map((d, i) => {
          const h = d.ms > 0 ? Math.max(4, (d.ms / max) * H) : 0;
          const x = i * (bw + gap);
          const isToday = i === 6;
          return (
            <g key={i}>
              {h > 0 && <rect x={x} y={H - h} width={bw} height={h} rx={6} fill={isToday ? c.primary : alpha(c.primary, 0.45)} />}
              {d.ms > 0 && (
                <text x={x + bw / 2} y={H - h - 6} textAnchor="middle" fontSize="12" fill={c.onSurfaceVariant} style={{ fontVariantNumeric: "tabular-nums" }}>
                  {Math.round(d.ms / 60_000)}
                </text>
              )}
              <text x={x + bw / 2} y={H + 18} textAnchor="middle" fontSize="12" fontWeight={isToday ? 600 : 400} fill={isToday ? c.onSurface : c.onSurfaceVariant}>
                {wd.format(d.d)}
              </text>
            </g>
          );
        })}
      </svg>
    </Box>
  );
}

function Ranked({ stats }: { stats: Stats }) {
  const c = useTheme().md;
  const [by, setBy] = useState<"tasks" | "tags">("tasks");
  const rows = by === "tags" ? stats.tags : stats.tasks;
  const top = rows[0]?.[1] || 1;
  return (
    <Box sx={{ ...cardSx(c), display: "flex", flexDirection: "column", minHeight: 0 }}>
      <Title
        action={
          <ToggleButtonGroup exclusive size="small" value={by} onChange={(_, v) => v && setBy(v)} sx={{ "& .MuiToggleButton-root": { py: 0.125, px: 1.25, fontSize: 12, borderRadius: "8px" } }}>
            <ToggleButton value="tasks">{L("Задачи", "Tasks")}</ToggleButton>
            <ToggleButton value="tags">{L("Теги", "Tags")}</ToggleButton>
          </ToggleButtonGroup>
        }
      >
        {L("Больше всего за неделю", "Top this week")}
      </Title>
      <Box sx={{ overflowY: "auto", minHeight: 0, display: "flex", flexDirection: "column", gap: 1.25 }}>
        {rows.length === 0 && (
          <Typography variant="body2" sx={{ color: c.onSurfaceVariant }}>
            {tr("Пока нет данных")}
          </Typography>
        )}
        {rows.map(([name, ms]) => (
          <Box key={name}>
            <Box sx={{ display: "flex", gap: 1, alignItems: "baseline" }}>
              <Typography variant="body2" noWrap sx={{ flex: 1, minWidth: 0 }}>
                {name}
              </Typography>
              <Typography variant="body2" sx={{ color: c.onSurfaceVariant, fontVariantNumeric: "tabular-nums", flexShrink: 0 }}>
                {fmtMin(ms)}
              </Typography>
            </Box>
            <Box sx={{ height: 4, borderRadius: "2px", bgcolor: c.surfaceContainerHighest, mt: 0.5, overflow: "hidden" }}>
              <Box sx={{ height: "100%", width: `${(ms / top) * 100}%`, bgcolor: c.primary, borderRadius: "2px" }} />
            </Box>
          </Box>
        ))}
      </Box>
    </Box>
  );
}

/** Today's open tasks, each with a "Focus" button. */
function TodayTasks({ cfg }: { cfg: Config }) {
  const c = useTheme().md;
  const snap = useEvents();
  const pomo = usePomodoro();
  const today = useToday();
  const items = itemsForDay(snap, wcConfig(cfg), dateKey(today)).filter((i) => i.kind === "local" && !i.done && !i.title.startsWith("🍅"));
  return (
    <Box sx={{ ...cardSx(c), display: "flex", flexDirection: "column", minHeight: 0 }}>
      <Title>{L("Задачи на сегодня", "Today’s tasks")}</Title>
      <Box sx={{ overflowY: "auto", minHeight: 0, display: "flex", flexDirection: "column" }}>
        {items.length === 0 && (
          <Typography variant="body2" sx={{ color: c.onSurfaceVariant }}>
            {L("На сегодня задач нет — добавьте их в календаре", "No tasks for today — add them in the calendar")}
          </Typography>
        )}
        {items.map((it) => (
          <Box key={it.id} sx={{ display: "flex", alignItems: "center", gap: 1, py: 0.75, borderTop: `1px solid ${c.outlineVariant}`, "&:first-of-type": { borderTop: "none" } }}>
            <Box sx={{ flex: 1, minWidth: 0 }}>
              <Typography variant="body2" noWrap sx={{ fontWeight: 500 }} title={it.title}>
                {it.title}
              </Typography>
              <Typography variant="caption" sx={{ color: c.onSurfaceVariant }}>
                {timeRange(it, cfg.taskbar.hour12)}
              </Typography>
            </Box>
            <FocusButton it={it} pomo={pomo ?? IDLE_STATE} />
          </Box>
        ))}
      </Box>
    </Box>
  );
}

// ---------------------------------------------------------------- tab

export default function PlannerPomodoro({ cfg }: { cfg: Config }) {
  const c = useTheme().md;
  const stats = useStats();

  if (!cfg.pomodoro.enabled) {
    return (
      <Box sx={{ ...cardSx(c), display: "flex", flexDirection: "column", alignItems: "center", gap: 2, py: 6 }}>
        <Typography sx={{ fontSize: 18, fontWeight: 500 }}>{L("Pomodoro выключен", "Pomodoro is off")}</Typography>
        <Button variant="contained" disableElevation onClick={() => updateConfig((d) => void (d.pomodoro.enabled = true))}>
          {L("Включить", "Turn on")}
        </Button>
      </Box>
    );
  }

  return (
    <Box sx={{ height: "100%", minHeight: 600, display: "grid", gridTemplateColumns: "380px minmax(0, 1fr)", gap: 2 }}>
      <Box sx={{ ...cardSx(c), p: 2.5, display: "flex" }}>
        <PomodoroCard cfg={cfg} />
      </Box>
      <Box sx={{ display: "grid", gridTemplateColumns: "1fr 1fr", gridTemplateRows: "auto auto minmax(0, 1fr)", gap: 2, minHeight: 0 }}>
        <BigNumber label={L("Сегодня", "Today")} value={fmtMin(stats.today.ms)} sub={L(`сессий: ${stats.today.count}`, `sessions: ${stats.today.count}`)} />
        <BigNumber label={L("За 7 дней", "Last 7 days")} value={fmtMin(stats.weekMs)} sub={L(`сессий: ${stats.weekCount}`, `sessions: ${stats.weekCount}`)} />
        <Box sx={{ gridColumn: "1 / -1" }}>
          <WeekChart stats={stats} />
        </Box>
        <TodayTasks cfg={cfg} />
        <Ranked stats={stats} />
      </Box>
    </Box>
  );
}
