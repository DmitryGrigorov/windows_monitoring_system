// "Calendar" tab of the planner, in the style of the Windows 11 Calendar / Outlook month view:
// left — month grid with event chips in the cells; right — a 360 px column with a compact Pomodoro
// card and the selected day (quick add, overdue, tasks, external events, upcoming).
// Logic ported from World Clock src/renderer/src/calendar/main.tsx.
import { useEffect, useMemo, useState } from "react";
import { Box, Button, IconButton, Tooltip, Typography, useTheme } from "@mui/material";
import ChevronLeftRounded from "@mui/icons-material/ChevronLeftRounded";
import ChevronRightRounded from "@mui/icons-material/ChevronRightRounded";
import EventNoteRounded from "@mui/icons-material/EventNoteRounded";
import TuneRounded from "@mui/icons-material/TuneRounded";
import VideocamRounded from "@mui/icons-material/VideocamRounded";
import type { Config } from "../config";
import { L } from "../i18n";
import { alpha } from "../theme";
import type { AppConfig } from "../wc/config";
import { agendaDays, formatHm, isoWeek, itemsForDay, overdueItems, timeRange, type AgendaItem, type EventsSnapshot } from "../wc/events";
import { locale, tr } from "../wc/i18n";
import { cap, dateKey, isWeekend, longDate, monthMatrix, monthTitle, moveItem, openLink, parseKey, relativeDays, sameDay, useEvents, useToday, wcConfig, weekdayNames } from "./data";
import { usePomodoro } from "./pomodoro";
import { PomodoroMini } from "./PlannerPomodoro";
import { TaskQuickInput, TaskRow, useTaskEditor } from "./tasksUi";

/** Sentence-case section header used across the planner. */
export function SectionLabel({ children, color }: { children: React.ReactNode; color?: string }) {
  const c = useTheme().md;
  return <Typography sx={{ fontSize: 13, fontWeight: 600, color: color ?? c.onSurfaceVariant, flex: 1 }}>{children}</Typography>;
}

/** «Воскресенье, 29 ноября» (+ year when it is not the current one). */
function dayTitle(d: Date, today: Date): string {
  const s = cap(new Intl.DateTimeFormat(locale(), { weekday: "long", day: "numeric", month: "long" }).format(d));
  return d.getFullYear() === today.getFullYear() ? s : `${s} ${d.getFullYear()}`;
}

// ---------------------------------------------------------------- month grid

function CellChip({ it, cfg, hour12 }: { it: AgendaItem; cfg: AppConfig; hour12: boolean }) {
  const c = useTheme().md;
  const color = it.kind === "local" ? cfg.calendar.eventColor || it.color : it.color;
  const time = !it.allDay && it.start !== undefined ? formatHm(it.start, hour12) : "";
  return (
    <Box
      sx={{
        display: "flex",
        alignItems: "center",
        gap: 0.5,
        minWidth: 0,
        height: 18,
        px: 0.5,
        borderRadius: "4px",
        borderLeft: `3px solid ${color}`,
        bgcolor: alpha(color, it.allDay ? 0.28 : 0.14),
        fontSize: 11,
        lineHeight: "18px",
        color: it.done ? c.onSurfaceVariant : c.onSurface,
        textDecoration: it.done ? "line-through" : "none",
        overflow: "hidden",
        whiteSpace: "nowrap",
      }}
    >
      {time && <Box component="span" sx={{ color: c.onSurfaceVariant, fontVariantNumeric: "tabular-nums", flexShrink: 0 }}>{time}</Box>}
      <Box component="span" sx={{ overflow: "hidden", textOverflow: "ellipsis" }}>
        {it.title}
      </Box>
    </Box>
  );
}

function MonthGrid({ year, month, selected, today, snap, cfg, hour12, onSelect }: { year: number; month: number; selected: Date; today: Date; snap: EventsSnapshot; cfg: AppConfig; hour12: boolean; onSelect: (d: Date) => void }) {
  const c = useTheme().md;
  const { weekStart, showWeekNumbers } = cfg.calendar;
  const weeks = monthMatrix(year, month, weekStart);
  const names = weekdayNames(weekStart);
  const cols = showWeekNumbers ? "28px repeat(7, minmax(0, 1fr))" : "repeat(7, minmax(0, 1fr))";
  const line = `1px solid ${c.outlineVariant}`;

  return (
    <Box sx={{ display: "grid", gridTemplateColumns: cols, gridTemplateRows: "auto repeat(6, minmax(0, 1fr))", flex: 1, minHeight: 0 }}>
      {showWeekNumbers && <Box />}
      {names.map((n) => (
        <Typography key={n} sx={{ fontSize: 12, fontWeight: 600, color: c.onSurfaceVariant, px: 1, pb: 0.75 }}>
          {n}
        </Typography>
      ))}
      {weeks.map((week) => [
        showWeekNumbers && (
          <Typography key={`w${dateKey(week[0])}`} sx={{ fontSize: 11, color: c.outline, pt: 0.75, textAlign: "center", fontVariantNumeric: "tabular-nums", borderTop: line }}>
            {isoWeek(week[weekStart === 1 ? 0 : 1])}
          </Typography>
        ),
        ...week.map((d, di) => {
          const key = dateKey(d);
          const items = itemsForDay(snap, cfg, key);
          const info = snap.days[key];
          const off = info?.kind === "holiday" || info?.kind === "dayoff";
          const muted = cfg.calendar.highlightWeekends && (off || (isWeekend(d) && info?.kind !== "workday"));
          const inMonth = d.getMonth() === month;
          const isToday = sameDay(d, today);
          const isSel = sameDay(d, selected);
          const shown = items.slice(0, 3);
          const more = items.length - shown.length;
          const hidden = !inMonth && !cfg.calendar.showAdjacent;
          return (
            <Box
              key={key}
              component="button"
              onClick={() => onSelect(d)}
              title={`${cap(longDate(d))}${info ? ` · ${tr(info.name)}` : ""}`}
              sx={{
                all: "unset",
                boxSizing: "border-box",
                cursor: hidden ? "default" : "pointer",
                pointerEvents: hidden ? "none" : "auto",
                display: "flex",
                flexDirection: "column",
                gap: "2px",
                minWidth: 0,
                minHeight: 0,
                overflow: "hidden",
                p: 0.5,
                borderTop: line,
                borderLeft: di === 0 && !showWeekNumbers ? "none" : line,
                bgcolor: isSel ? c.surfaceContainerHigh : "transparent",
                // Dim the content, not the cell: the grid lines must stay continuous.
                "& > *": { opacity: hidden ? 0 : inMonth ? 1 : 0.45 },
                transition: "background-color .12s",
                "&:hover": { bgcolor: isSel ? c.surfaceContainerHigh : alpha(c.onSurface, 0.04) },
                "&:focus-visible": { outline: `2px solid ${c.primary}`, outlineOffset: -2 },
              }}
            >
              <Box sx={{ display: "flex", alignItems: "center", gap: 0.5, minWidth: 0 }}>
                <Box
                  sx={{
                    minWidth: 24,
                    height: 24,
                    px: 0.5,
                    borderRadius: "12px",
                    display: "grid",
                    placeItems: "center",
                    fontSize: 13,
                    fontWeight: isToday ? 700 : 500,
                    fontVariantNumeric: "tabular-nums",
                    bgcolor: isToday ? c.primary : "transparent",
                    color: isToday ? c.onPrimary : muted ? cfg.calendar.weekendColor || c.onSurfaceVariant : c.onSurface,
                    textDecoration: info?.kind === "short" ? "underline dotted" : "none",
                    textUnderlineOffset: 3,
                  }}
                >
                  {d.getDate()}
                </Box>
                {info && info.kind !== "short" && (
                  <Typography noWrap sx={{ fontSize: 10, color: c.onSurfaceVariant, minWidth: 0 }}>
                    {tr(info.name)}
                  </Typography>
                )}
              </Box>
              {shown.map((it) => (
                <CellChip key={it.id} it={it} cfg={cfg} hour12={hour12} />
              ))}
              {more > 0 && <Typography sx={{ fontSize: 11, color: c.onSurfaceVariant, px: 0.5, lineHeight: "16px" }}>+{more}</Typography>}
            </Box>
          );
        }),
      ])}
    </Box>
  );
}

// ---------------------------------------------------------------- day column

/** An external calendar event (read only). */
function ExternalItem({ it, hour12 }: { it: AgendaItem; hour12: boolean }) {
  const t = useTheme();
  return (
    <Box sx={{ display: "flex", alignItems: "center", gap: 1, p: 1, borderRadius: "12px", bgcolor: t.md.surfaceContainer }}>
      <Box sx={{ width: 3, alignSelf: "stretch", borderRadius: "2px", bgcolor: it.color, ml: 0.25 }} />
      <Box sx={{ flex: 1, minWidth: 0 }}>
        <Typography variant="body2" sx={{ fontWeight: 500, wordBreak: "break-word" }}>
          {it.title}
        </Typography>
        <Typography variant="caption" sx={{ color: t.md.onSurfaceVariant }}>
          {timeRange(it, hour12)} · {it.sourceName}
          {it.location && !it.joinUrl ? ` · ${it.location}` : ""}
        </Typography>
      </Box>
      {it.joinUrl && (
        <Button size="small" variant="contained" disableElevation startIcon={<VideocamRounded />} onClick={() => openLink(it.joinUrl)} title={it.joinService} sx={{ borderRadius: "8px", px: 1.25 }}>
          {tr("Подключиться")}
        </Button>
      )}
    </Box>
  );
}

function DayColumn({ date, snap, cfg, hour12, pomoOn, today, onSelect }: { date: Date; snap: EventsSnapshot; cfg: AppConfig; hour12: boolean; pomoOn: boolean; today: Date; onSelect: (d: Date) => void }) {
  const t = useTheme();
  const c = t.md;
  const pomoState = usePomodoro();
  const pomo = pomoOn ? pomoState : undefined;
  const key = dateKey(date);
  const items = itemsForDay(snap, cfg, key);
  const local = items.filter((i) => i.kind === "local");
  const external = items.filter((i) => i.kind === "external");
  const info = snap.days[key];
  const editor = useTaskEditor(snap);
  const isToday = key === dateKey(today);
  const overdue = isToday ? overdueItems(snap, cfg, key) : [];

  // Next 30 days with open one-off tasks (repeating ones would fill everything)
  const upcoming = useMemo(
    () =>
      agendaDays(snap, cfg, today, 31)
        .filter((d) => d.key !== key && d.key > dateKey(today) && d.items.some((i) => !i.done && !i.repeat))
        .slice(0, 4),
    [snap, cfg, today, key],
  );

  return (
    <Box sx={{ display: "flex", flexDirection: "column", gap: 1.5, minHeight: 0, flex: 1 }}>
      <Box>
        <Typography sx={{ fontSize: 18, fontWeight: 500, lineHeight: 1.3 }}>{dayTitle(date, today)}</Typography>
        <Typography variant="body2" sx={{ color: c.onSurfaceVariant }}>
          {cap(relativeDays(date, today))}
          {info ? ` · ${tr(info.name)}` : ""}
        </Typography>
      </Box>

      <TaskQuickInput
        dayKey={key}
        action={
          <Tooltip title={L("Подробная задача", "Detailed task")}>
            <IconButton onClick={() => editor.openNew(key)} sx={{ borderRadius: "12px", color: c.onSurfaceVariant }}>
              <TuneRounded />
            </IconButton>
          </Tooltip>
        }
      />

      <Box sx={{ display: "flex", flexDirection: "column", gap: 0.75, overflowY: "auto", minHeight: 0, flex: 1, pr: 0.5 }}>
        {overdue.length > 0 && (
          <>
            <Box sx={{ display: "flex", alignItems: "center", gap: 1 }}>
              <SectionLabel color={c.error}>{tr("Просрочено: {n}", { n: overdue.length })}</SectionLabel>
              <Button size="small" onClick={() => overdue.forEach((it) => void moveItem(it, key))} sx={{ borderRadius: "8px", px: 1 }}>
                {tr("Всё на сегодня")}
              </Button>
            </Box>
            {overdue.map((it) => (
              <TaskRow key={it.id} it={it} hour12={hour12} onEdit={editor.open} pomo={pomo} />
            ))}
          </>
        )}

        {(overdue.length > 0 || external.length > 0) && local.length > 0 && <SectionLabel>{L("Задачи", "Tasks")}</SectionLabel>}
        {local.map((it) => (
          <TaskRow key={it.id} it={it} hour12={hour12} onEdit={editor.open} pomo={isToday ? pomo : undefined} />
        ))}

        {external.length > 0 && <SectionLabel>{L("События", "Events")}</SectionLabel>}
        {external.map((it) => (
          <ExternalItem key={it.id} it={it} hour12={hour12} />
        ))}

        {items.length === 0 && overdue.length === 0 && (
          <Box sx={{ textAlign: "center", color: c.onSurfaceVariant, py: 2 }}>
            <EventNoteRounded sx={{ fontSize: 28, opacity: 0.5 }} />
            <Typography variant="body2">{L("На этот день ничего нет", "Nothing on this day")}</Typography>
          </Box>
        )}

        {upcoming.length > 0 && (
          <Box sx={{ mt: 1, display: "flex", flexDirection: "column", gap: 0.25 }}>
            <SectionLabel>{L("Ближайшие", "Upcoming")}</SectionLabel>
            {upcoming.map(({ key: k, items: dayItems }) => {
              const d = parseKey(k);
              const open = dayItems.filter((n) => !n.done && !n.repeat);
              return (
                <Box
                  key={k}
                  component="button"
                  onClick={() => onSelect(d)}
                  sx={{ all: "unset", cursor: "pointer", display: "flex", gap: 1.5, alignItems: "baseline", px: 0.75, py: 0.5, borderRadius: "8px", "&:hover": { bgcolor: c.surfaceContainerHigh } }}
                >
                  <Typography variant="body2" sx={{ width: 84, flexShrink: 0, color: c.primary, fontWeight: 600 }}>
                    {new Intl.DateTimeFormat(locale(), { day: "numeric", month: "short", weekday: "short" }).format(d)}
                  </Typography>
                  <Typography variant="body2" noWrap sx={{ color: c.onSurfaceVariant }}>
                    {open[0].title}
                    {open.length > 1 ? tr(" · ещё {n}", { n: open.length - 1 }) : ""}
                  </Typography>
                </Box>
              );
            })}
          </Box>
        )}
      </Box>
      {editor.element}
    </Box>
  );
}

// ---------------------------------------------------------------- tab

export default function PlannerCalendar({ cfg: hud }: { cfg: Config }) {
  const c = useTheme().md;
  const cfg = useMemo(() => wcConfig(hud), [hud]);
  const snap = useEvents();
  const today = useToday();
  const [selected, setSelected] = useState(() => {
    const k = new URLSearchParams(location.search).get("date");
    return k && /^\d{4}-\d{2}-\d{2}$/.test(k) ? parseKey(k) : new Date();
  });
  const [view, setView] = useState(() => ({ y: selected.getFullYear(), m: selected.getMonth() }));
  const select = (d: Date) => {
    setSelected(d);
    setView({ y: d.getFullYear(), m: d.getMonth() });
  };
  const shiftMonth = (delta: number) =>
    setView((v) => {
      const d = new Date(v.y, v.m + delta, 1);
      return { y: d.getFullYear(), m: d.getMonth() };
    });

  // Keyboard: arrows — days, PageUp/PageDown — months, Home — today
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement | null)?.closest?.("input, textarea, [role=dialog], [role=menu], [role=listbox]")) return;
      const step: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 };
      if (e.key in step) {
        e.preventDefault();
        select(new Date(selected.getFullYear(), selected.getMonth(), selected.getDate() + step[e.key]));
      } else if (e.key === "PageUp" || e.key === "PageDown") {
        e.preventDefault();
        select(new Date(selected.getFullYear(), selected.getMonth() + (e.key === "PageUp" ? -1 : 1), Math.min(selected.getDate(), 28)));
      } else if (e.key === "Home") {
        select(new Date());
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selected]);

  const panel = { borderRadius: "12px", bgcolor: c.surfaceContainerLow, border: `1px solid ${c.outlineVariant}` } as const;

  return (
    <Box sx={{ height: "100%", display: "flex", gap: 2, minHeight: 0 }}>
      <Box sx={{ ...panel, flex: 1, minWidth: 0, p: 2, display: "flex", flexDirection: "column", gap: 1.5 }}>
        <Box sx={{ display: "flex", alignItems: "center", gap: 1 }}>
          <Typography sx={{ fontSize: 22, fontWeight: 500 }}>{monthTitle(view.y, view.m)}</Typography>
          <Typography sx={{ fontSize: 13, color: c.onSurfaceVariant, ml: 0.5, flex: 1 }}>{L(`неделя ${isoWeek(selected)}`, `week ${isoWeek(selected)}`)}</Typography>
          <Button
            size="small"
            disableElevation
            onClick={() => select(new Date())}
            sx={{ bgcolor: c.secondaryContainer, color: c.onSecondaryContainer, borderRadius: "20px", px: 2, "&:hover": { bgcolor: alpha(c.secondaryContainer, 0.85) } }}
          >
            {tr("Сегодня")}
          </Button>
          <IconButton size="small" onClick={() => shiftMonth(-1)} title={tr("Предыдущий месяц (PageUp)")}>
            <ChevronLeftRounded />
          </IconButton>
          <IconButton size="small" onClick={() => shiftMonth(1)} title={tr("Следующий месяц (PageDown)")}>
            <ChevronRightRounded />
          </IconButton>
        </Box>
        <MonthGrid year={view.y} month={view.m} selected={selected} today={today} snap={snap} cfg={cfg} hour12={hud.taskbar.hour12} onSelect={select} />
      </Box>

      <Box sx={{ width: 360, flexShrink: 0, display: "flex", flexDirection: "column", gap: 1.5, minHeight: 0 }}>
        {hud.pomodoro.enabled && <PomodoroMini cfg={hud} />}
        <Box sx={{ ...panel, p: 2, flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}>
          <DayColumn date={selected} snap={snap} cfg={cfg} hour12={hud.taskbar.hour12} pomoOn={hud.pomodoro.enabled} today={today} onSelect={select} />
        </Box>
      </Box>
    </Box>
  );
}
