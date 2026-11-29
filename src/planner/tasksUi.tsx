// Tasks UI (MUI): quick input with live parsing, task editor dialog, task row with actions.
// Ported from World Clock src/renderer/src/lib/tasksUi.tsx.
import { ReactNode, useEffect, useMemo, useState } from "react";
import {
  Autocomplete,
  Box,
  Button,
  Checkbox,
  Chip,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControlLabel,
  IconButton,
  Menu,
  MenuItem,
  Select,
  Switch,
  TextField,
  ToggleButton,
  ToggleButtonGroup,
  Typography,
  useTheme,
} from "@mui/material";
import AddRounded from "@mui/icons-material/AddRounded";
import ContentCopyRounded from "@mui/icons-material/ContentCopyRounded";
import DeleteOutlineRounded from "@mui/icons-material/DeleteOutlineRounded";
import EditRounded from "@mui/icons-material/EditRounded";
import EventRounded from "@mui/icons-material/EventRounded";
import FlagRounded from "@mui/icons-material/FlagRounded";
import MoreVertRounded from "@mui/icons-material/MoreVertRounded";
import RepeatRounded from "@mui/icons-material/RepeatRounded";
import ScheduleRounded from "@mui/icons-material/ScheduleRounded";
import TimerRounded from "@mui/icons-material/TimerRounded";
import TodayRounded from "@mui/icons-material/TodayRounded";
import VideocamRounded from "@mui/icons-material/VideocamRounded";
import WarningAmberRounded from "@mui/icons-material/WarningAmberRounded";
import { TASK_REPEATS, type Note, type TaskRepeat } from "../wc/config";
import { locale, tr } from "../wc/i18n";
import { dateKey, findMeetingLink, parseKey, timeRange, type AgendaItem, type EventsSnapshot } from "../wc/events";
import { parseTask } from "../wc/taskParse";
import { displayMs, formatClock, type PomoTask, type PomodoroState } from "../wc/pomodoro";
import { addNote, deleteItem, deleteNote, duplicateItem, findNote, moveItem, newNoteId, noteFromParsed, openLink, saveNote, toggleItemDone } from "./data";
import { pomodoroCmd } from "./pomodoro";
import { L } from "../i18n";

/** Repeat labels (tr() keys, translated at render time). */
export const REPEAT_LABELS: Record<TaskRepeat, string> = {
  daily: "Каждый день",
  weekdays: "По будням",
  weekly: "Каждую неделю",
  monthly: "Каждый месяц",
  yearly: "Каждый год",
};
export const PRIORITY_LABELS = ["Без приоритета", "Низкий", "Средний", "Высокий"];
export const priorityColor = (p: number | undefined, fallback: string) => (p === 3 ? "#E5484D" : p === 2 ? "#F5A524" : p === 1 ? "#3E9EFF" : fallback);

const shortDate = (key: string) => new Intl.DateTimeFormat(locale(), { weekday: "short", day: "numeric", month: "short" }).format(parseKey(key));
const plusDays = (n: number) => {
  const d = new Date();
  d.setDate(d.getDate() + n);
  return dateKey(d);
};

export const taskFromItem = (it: AgendaItem): PomoTask => ({
  title: it.title,
  tag: it.tags?.[0] ?? "",
  ...(it.noteId ? { noteId: it.noteId, dateKey: it.baseDateKey ?? it.dateKey } : {}),
});

/** All tags used in the planner — for suggestions. */
export function useAllTags(snap: EventsSnapshot): string[] {
  return useMemo(() => [...new Set(Object.values(snap.notes).flatMap((l) => l.flatMap((n) => n.tags ?? [])))].sort(), [snap.notes]);
}

// ---------------------------------------------------------------- quick input
/** "New task" field with live parsing: chips «Завтра · 15:00–16:00 · !! · #работа» under the field. */
export function TaskQuickInput({ dayKey, compact = false, action }: { dayKey: string; compact?: boolean; action?: ReactNode }) {
  const t = useTheme();
  const [text, setText] = useState("");
  const [focused, setFocused] = useState(false);
  const parsed = text.trim() ? parseTask(text, new Date()) : null;
  const add = () => {
    if (!parsed) return;
    const target = parsed.found.date ? parsed.dateKey : dayKey;
    void addNote(target, noteFromParsed(parsed));
    setText("");
  };
  const chips: string[] = [];
  if (parsed) {
    if (parsed.found.date && parsed.dateKey !== dayKey) chips.push(`📅 ${shortDate(parsed.dateKey)}`);
    if (parsed.time) chips.push(`🕒 ${parsed.time}${parsed.endTime ? `–${parsed.endTime}` : ""}`);
    if (parsed.priority) chips.push(`⚑ ${tr(PRIORITY_LABELS[parsed.priority])}`);
    if (parsed.repeat) chips.push(`↻ ${tr(REPEAT_LABELS[parsed.repeat])}`);
    for (const tag of parsed.tags) chips.push(`#${tag}`);
  }
  return (
    <Box>
      <Box sx={{ display: "flex", gap: 0.5, alignItems: "center" }}>
        <TextField
          fullWidth
          size="small"
          placeholder={L("Добавить задачу", "Add a task")}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onFocus={() => setFocused(true)}
          onBlur={() => setFocused(false)}
          onKeyDown={(e) => e.key === "Enter" && add()}
          slotProps={{ input: { sx: { borderRadius: "12px", bgcolor: t.md.surfaceContainerHigh } } }}
        />
        <IconButton
          onClick={add}
          disabled={!parsed}
          title={tr("Добавить")}
          sx={{ bgcolor: t.md.primaryContainer, color: t.md.onPrimaryContainer, borderRadius: "12px", "&:hover": { bgcolor: t.md.primaryContainer } }}
        >
          <AddRounded />
        </IconButton>
        {action}
      </Box>
      {focused && !parsed && (
        <Typography variant="caption" sx={{ display: "block", mt: 0.5, color: t.md.onSurfaceVariant }}>
          {L("Например: «завтра 15:00 Созвон !! #работа»", "For example: “tomorrow 15:00 Call !! #work”")}
        </Typography>
      )}
      {parsed && (
        <Box sx={{ display: "flex", gap: 0.5, flexWrap: "wrap", mt: 0.75, minHeight: 24 }}>
          <Typography variant="caption" sx={{ color: t.md.onSurfaceVariant, alignSelf: "center", mr: 0.5 }}>
            {parsed.title ? `«${parsed.title}»` : "—"}
          </Typography>
          {chips.length === 0 && !compact && (
            <Typography variant="caption" sx={{ color: t.md.onSurfaceVariant, alignSelf: "center" }}>
              {tr("без времени — задача на весь день")}
            </Typography>
          )}
          {chips.map((c) => (
            <Chip key={c} size="small" label={c} sx={{ height: 22, borderRadius: "8px", bgcolor: t.md.secondaryContainer, color: t.md.onSecondaryContainer }} />
          ))}
        </Box>
      )}
    </Box>
  );
}

// ---------------------------------------------------------------- editor
interface EditorState {
  baseKey: string | null;
  note: Note;
  dateKey: string;
}

/** Task editor: open for an agenda item, by id, or for a new task on a date. */
export function useTaskEditor(snap: EventsSnapshot) {
  const [state, setState] = useState<EditorState | null>(null);
  const open = (it: AgendaItem) => {
    const f = findNote(snap.notes, it);
    if (f) setState({ baseKey: f.base, note: { ...f.note }, dateKey: f.base });
  };
  const openById = (key: string, id: string) => {
    const note = (snap.notes[key] ?? []).find((n) => n.id === id);
    if (note) setState({ baseKey: key, note: { ...note }, dateKey: key });
  };
  const openNew = (key: string) => setState({ baseKey: null, note: { id: newNoteId(), text: "", done: false, createdAt: Date.now() }, dateKey: key });
  const element = state ? <TaskEditor snap={snap} initial={state} onClose={() => setState(null)} /> : null;
  return { open, openById, openNew, element };
}

function TaskEditor({ snap, initial, onClose }: { snap: EventsSnapshot; initial: EditorState; onClose: () => void }) {
  const t = useTheme();
  const allTags = useAllTags(snap);
  const [note, setNote] = useState<Note>(initial.note);
  const [day, setDay] = useState(initial.dateKey);
  const [allDay, setAllDay] = useState(!initial.note.time);
  const isNew = initial.baseKey === null;
  const set = (p: Partial<Note>) => setNote((n) => ({ ...n, ...p }));
  const link = findMeetingLink(note.description ?? "", note.text);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const save = () => {
    if (!note.text.trim()) return;
    const clean: Note = { ...note, text: note.text.trim() };
    if (allDay) {
      delete clean.time;
      delete clean.endTime;
    } else if (!clean.time) clean.time = "09:00";
    if (!clean.endTime) delete clean.endTime;
    if (!clean.tags?.length) delete clean.tags;
    if (!clean.priority) delete clean.priority;
    if (!clean.repeat) {
      delete clean.repeat;
      delete clean.doneOn;
    }
    if (!clean.description?.trim()) delete clean.description;
    void saveNote(initial.baseKey, clean, day).then(onClose);
  };

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="sm">
      <DialogTitle sx={{ pb: 1 }}>{isNew ? tr("Новая задача") : tr("Задача")}</DialogTitle>
      <DialogContent sx={{ display: "flex", flexDirection: "column", gap: 2, pt: "8px !important" }}>
        <TextField autoFocus label={tr("Название")} value={note.text} onChange={(e) => set({ text: e.target.value })} onKeyDown={(e) => e.key === "Enter" && save()} fullWidth />

        <Box sx={{ display: "flex", gap: 1.5, alignItems: "center", flexWrap: "wrap" }}>
          <TextField
            type="date"
            label={note.repeat ? tr("Начало серии") : tr("Дата")}
            value={day}
            onChange={(e) => e.target.value && setDay(e.target.value)}
            slotProps={{ inputLabel: { shrink: true } }}
            sx={{ width: 170 }}
          />
          <Box sx={{ display: "flex", gap: 0.5 }}>
            {[
              [tr("Сегодня"), plusDays(0)],
              [tr("Завтра"), plusDays(1)],
              [tr("+неделя"), plusDays(7)],
            ].map(([l, k]) => (
              <Chip key={l} size="small" label={l} onClick={() => setDay(k)} color={day === k ? "primary" : "default"} variant={day === k ? "filled" : "outlined"} />
            ))}
          </Box>
        </Box>

        <Box sx={{ display: "flex", gap: 1.5, alignItems: "center", flexWrap: "wrap" }}>
          <FormControlLabel control={<Switch checked={allDay} onChange={(_, v) => setAllDay(v)} />} label={tr("Весь день")} />
          {!allDay && (
            <>
              <TextField type="time" label={tr("Начало")} value={note.time ?? "09:00"} onChange={(e) => set({ time: e.target.value })} slotProps={{ inputLabel: { shrink: true } }} sx={{ width: 130 }} />
              <TextField type="time" label={tr("Конец")} value={note.endTime ?? ""} onChange={(e) => set({ endTime: e.target.value || undefined })} slotProps={{ inputLabel: { shrink: true } }} sx={{ width: 130 }} />
            </>
          )}
        </Box>

        <Box>
          <Typography variant="body2" sx={{ color: t.md.onSurfaceVariant, mb: 0.75 }}>
            {tr("Приоритет")}
          </Typography>
          <ToggleButtonGroup exclusive size="small" value={note.priority ?? 0} onChange={(_, v) => v !== null && set({ priority: v || undefined })}>
            {[0, 1, 2, 3].map((p) => (
              <ToggleButton key={p} value={p} sx={{ gap: 0.5, px: 1.5 }}>
                {p > 0 && <FlagRounded fontSize="small" sx={{ color: priorityColor(p, "inherit") }} />}
                {tr(PRIORITY_LABELS[p])}
              </ToggleButton>
            ))}
          </ToggleButtonGroup>
        </Box>

        <Box sx={{ display: "flex", gap: 1.5, flexWrap: "wrap" }}>
          <Select
            size="small"
            value={note.repeat ?? ""}
            displayEmpty
            onChange={(e) => set({ repeat: (e.target.value || undefined) as TaskRepeat | undefined })}
            sx={{ minWidth: 200 }}
            startAdornment={<RepeatRounded fontSize="small" sx={{ mr: 1, color: t.md.onSurfaceVariant }} />}
          >
            <MenuItem value="">{tr("Не повторять")}</MenuItem>
            {TASK_REPEATS.map((r) => (
              <MenuItem key={r} value={r}>
                {tr(REPEAT_LABELS[r])}
              </MenuItem>
            ))}
          </Select>
          <Autocomplete
            multiple
            freeSolo
            size="small"
            options={allTags}
            value={note.tags ?? []}
            onChange={(_, v) => set({ tags: (v as string[]).map((x) => x.replace(/^#/, "").trim()).filter(Boolean) })}
            renderTags={(value, getTagProps) => value.map((v, i) => <Chip size="small" label={`#${v}`} {...getTagProps({ index: i })} key={v} />)}
            renderInput={(params) => <TextField {...params} label={tr("Теги")} placeholder={tr("Enter — добавить")} />}
            sx={{ flex: 1, minWidth: 200 }}
          />
        </Box>

        <TextField label={tr("Описание или ссылка на встречу")} value={note.description ?? ""} onChange={(e) => set({ description: e.target.value })} multiline minRows={2} maxRows={6} />
        {link && <Chip icon={<VideocamRounded />} color="primary" label={tr("Кнопка «Подключиться»: {service}", { service: link.service })} sx={{ alignSelf: "flex-start" }} />}
      </DialogContent>
      <DialogActions sx={{ px: 3, pb: 2 }}>
        {!isNew && (
          <Button color="error" startIcon={<DeleteOutlineRounded />} onClick={() => void deleteNote(initial.baseKey!, note.id).then(onClose)}>
            {note.repeat ? tr("Удалить серию") : tr("Удалить")}
          </Button>
        )}
        <Box sx={{ flex: 1 }} />
        <Button onClick={onClose}>{tr("Отмена")}</Button>
        <Button variant="contained" disableElevation onClick={save} disabled={!note.text.trim()}>
          {tr("Сохранить")}
        </Button>
      </DialogActions>
    </Dialog>
  );
}

// ---------------------------------------------------------------- focus button
/** "▶ Focus" in a task row: one click binds the timer to the task. */
export function FocusButton({ it, pomo }: { it: AgendaItem; pomo: PomodoroState | null }) {
  const t = useTheme();
  if (!pomo || it.done) return null;
  const active = pomo.phase !== "idle" && pomo.task?.title === it.title && (!it.noteId || pomo.task?.noteId === it.noteId);
  return (
    <Button
      size="small"
      variant={active ? "contained" : "outlined"}
      disableElevation
      startIcon={<TimerRounded sx={{ fontSize: 16 }} />}
      onClick={() => (active ? pomodoroCmd("toggle") : pomodoroCmd("start", taskFromItem(it)))}
      title={active ? (pomo.running ? tr("Пауза") : tr("Продолжить")) : tr("Начать фокус на задаче")}
      sx={{ mt: 0.25, minWidth: 0, px: 1.25, py: 0.125, fontSize: 12, borderColor: t.md.outlineVariant, fontVariantNumeric: "tabular-nums" }}
    >
      {active ? formatClock(displayMs(pomo)) : L("Начать фокус", "Focus")}
    </Button>
  );
}

// ---------------------------------------------------------------- task row
/** Task row: checkbox, title (click — editor), time/priority/tags/repeat, actions menu. */
export function TaskRow({ it, hour12, onEdit, pomo }: { it: AgendaItem; hour12: boolean; onEdit: (it: AgendaItem) => void; pomo?: PomodoroState | null }) {
  const t = useTheme();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const today = dateKey(new Date());
  const close = () => setAnchor(null);
  const timeText = it.allDay ? tr("Весь день") : timeRange(it, hour12);
  const weekLater = () => {
    const d = parseKey(it.dateKey);
    d.setDate(d.getDate() + 7);
    return dateKey(d);
  };
  return (
    <Box
      sx={{
        display: "flex",
        alignItems: "flex-start",
        gap: 0.5,
        p: 0.5,
        pr: 0,
        borderRadius: "12px",
        bgcolor: t.md.surfaceContainer,
        borderLeft: `3px solid ${it.priority ? priorityColor(it.priority, "transparent") : "transparent"}`,
        "&:hover .task-actions": { opacity: 1 },
      }}
    >
      <Checkbox size="small" checked={it.done} onChange={(_, done) => void toggleItemDone(it, done)} sx={{ p: 0.75 }} />
      <Box sx={{ flex: 1, minWidth: 0, py: 0.5, cursor: "pointer" }} onClick={() => onEdit(it)} title={tr("Нажмите, чтобы изменить")}>
        <Typography sx={{ fontWeight: 500, wordBreak: "break-word", textDecoration: it.done ? "line-through" : "none", color: it.done ? t.md.onSurfaceVariant : t.md.onSurface, lineHeight: 1.3 }}>
          {it.title}
        </Typography>
        <Box sx={{ display: "flex", alignItems: "center", gap: 0.75, flexWrap: "wrap", mt: 0.25 }}>
          {it.overdue && (
            <Typography variant="caption" sx={{ color: t.md.error, display: "flex", alignItems: "center", gap: 0.25, fontWeight: 600 }}>
              <WarningAmberRounded sx={{ fontSize: 14 }} />
              {tr("просрочено · {d}", { d: shortDate(it.dateKey) })}
            </Typography>
          )}
          <Typography
            variant="caption"
            sx={{ color: it.allDay ? t.md.onSurfaceVariant : t.md.primary, fontWeight: it.allDay ? 400 : 600, display: "flex", alignItems: "center", gap: 0.25, fontVariantNumeric: "tabular-nums" }}
          >
            {!it.allDay && <ScheduleRounded sx={{ fontSize: 14 }} />}
            {timeText}
          </Typography>
          {it.repeat && (
            <Typography variant="caption" sx={{ color: t.md.onSurfaceVariant, display: "flex", alignItems: "center", gap: 0.25 }}>
              <RepeatRounded sx={{ fontSize: 14 }} />
              {tr(REPEAT_LABELS[it.repeat])}
            </Typography>
          )}
          {it.priority && <FlagRounded sx={{ fontSize: 14, color: priorityColor(it.priority, "inherit") }} titleAccess={tr(PRIORITY_LABELS[it.priority])} />}
          {(it.tags ?? []).map((tag) => (
            <Box key={tag} component="span" sx={{ px: 0.75, borderRadius: "4px", fontSize: 11, fontWeight: 600, bgcolor: t.md.secondaryContainer, color: t.md.onSecondaryContainer }}>
              #{tag}
            </Box>
          ))}
        </Box>
      </Box>
      {pomo !== undefined && <FocusButton it={it} pomo={pomo} />}
      {it.joinUrl && !it.done && (
        <IconButton size="small" onClick={() => openLink(it.joinUrl)} title={tr("Подключиться ({service})", { service: it.joinService })} sx={{ color: t.md.primary, mt: 0.25 }}>
          <VideocamRounded fontSize="small" />
        </IconButton>
      )}
      {it.overdue && (
        <Button size="small" onClick={() => void moveItem(it, today)} sx={{ mt: 0.25, minWidth: 0, px: 1 }} title={tr("Перенести на сегодня")}>
          {tr("На сегодня")}
        </Button>
      )}
      <IconButton className="task-actions" size="small" onClick={(e) => setAnchor(e.currentTarget)} sx={{ opacity: 0.5, mt: 0.25 }} title={tr("Действия")}>
        <MoreVertRounded fontSize="small" />
      </IconButton>
      <Menu anchorEl={anchor} open={!!anchor} onClose={close}>
        <MenuItem onClick={() => (close(), onEdit(it))}>
          <EditRounded fontSize="small" sx={{ mr: 1.5 }} />
          {tr("Изменить…")}
        </MenuItem>
        {!it.repeat && it.dateKey !== today && (
          <MenuItem onClick={() => (close(), void moveItem(it, today))}>
            <TodayRounded fontSize="small" sx={{ mr: 1.5 }} />
            {tr("Перенести на сегодня")}
          </MenuItem>
        )}
        {!it.repeat && (
          <MenuItem onClick={() => (close(), void moveItem(it, plusDays(1)))}>
            <EventRounded fontSize="small" sx={{ mr: 1.5 }} />
            {tr("Перенести на завтра")}
          </MenuItem>
        )}
        {!it.repeat && (
          <MenuItem onClick={() => (close(), void moveItem(it, weekLater()))}>
            <EventRounded fontSize="small" sx={{ mr: 1.5 }} />
            {tr("Перенести на неделю вперёд")}
          </MenuItem>
        )}
        <MenuItem onClick={() => (close(), void duplicateItem(it))}>
          <ContentCopyRounded fontSize="small" sx={{ mr: 1.5 }} />
          {tr("Дублировать")}
        </MenuItem>
        <MenuItem onClick={() => (close(), void deleteItem(it))} sx={{ color: t.md.error }}>
          <DeleteOutlineRounded fontSize="small" sx={{ mr: 1.5 }} />
          {it.repeat ? tr("Удалить серию") : tr("Удалить")}
        </MenuItem>
      </Menu>
    </Box>
  );
}
