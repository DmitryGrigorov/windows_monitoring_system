// Settings → "Calendar and Pomodoro": calendar sources (.ics), production calendar, grid and agenda,
// Pomodoro timings/automation/sounds. Ported from World Clock CalendarTab.tsx and PomodoroTab.tsx.
import { ReactNode, useState } from "react";
import { Alert, Box, Button, Chip, IconButton, MenuItem, Paper, Select, Slider, Stack, Switch, TextField, ToggleButton, ToggleButtonGroup, Typography, useTheme } from "@mui/material";
import AddLinkRounded from "@mui/icons-material/AddLinkRounded";
import CalendarMonthRounded from "@mui/icons-material/CalendarMonthRounded";
import DeleteOutlineRounded from "@mui/icons-material/DeleteOutlineRounded";
import EventNoteRounded from "@mui/icons-material/EventNoteRounded";
import SyncRounded from "@mui/icons-material/SyncRounded";
import TimerRounded from "@mui/icons-material/TimerRounded";
import VolumeUpRounded from "@mui/icons-material/VolumeUpRounded";
import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import NotificationsActiveRounded from "@mui/icons-material/NotificationsActiveRounded";
import type { Config } from "../config";
import { L } from "../i18n";
import { updateConfig } from "../store";
import type { CalendarSource, ProductionCountry } from "../wc/config";
import { locale, tr } from "../wc/i18n";
import { PRODUCTION_COUNTRIES } from "../wc/production";
import { BUILTIN_PROFILES, type PomoProfile } from "../wc/pomodoro";
import { sound } from "../wc/audio";
import { syncCalendars, useEvents } from "../planner/data";
import { activeProfile } from "../planner/pomodoro";
import { AMBIENT_KINDS } from "../planner/PlannerPomodoro";

// ---------------------------------------------------------------- helpers (same look as Settings.tsx)

function Card({ title, subtitle, children, action }: { title: string; subtitle?: string; children: ReactNode; action?: ReactNode }) {
  const t = useTheme();
  return (
    <Paper elevation={0} sx={{ p: 2.5, borderRadius: 4, bgcolor: t.md.surfaceContainerLow, border: `1px solid ${t.md.outlineVariant}` }}>
      <Stack direction="row" alignItems="flex-start" sx={{ mb: 1.5, gap: 1 }}>
        <Box sx={{ flex: 1 }}>
          <Typography variant="subtitle1" sx={{ fontWeight: 600 }}>
            {title}
          </Typography>
          {subtitle && (
            <Typography variant="body2" color="text.secondary">
              {subtitle}
            </Typography>
          )}
        </Box>
        {action}
      </Stack>
      <Stack spacing={1.25}>{children}</Stack>
    </Paper>
  );
}

function SliderRow({ label, value, min, max, step = 1, unit = "", onChange, disabled }: { label: string; value: number; min: number; max: number; step?: number; unit?: string; onChange: (v: number) => void; disabled?: boolean }) {
  return (
    <Box sx={{ display: "grid", gridTemplateColumns: "220px 1fr 72px", alignItems: "center", gap: 2 }}>
      <Typography variant="body2">{label}</Typography>
      <Slider size="small" value={value} min={min} max={max} step={step} disabled={disabled} onChange={(_, v) => onChange(v as number)} />
      <Typography variant="body2" sx={{ textAlign: "right", fontVariantNumeric: "tabular-nums" }}>
        {`${value}${unit}`}
      </Typography>
    </Box>
  );
}

function SwitchRow({ label, hint, checked, onChange, disabled }: { label: string; hint?: string; checked: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <Stack direction="row" alignItems="center" sx={{ py: 0.25 }}>
      <Box sx={{ flex: 1 }}>
        <Typography variant="body2">{label}</Typography>
        {hint && (
          <Typography variant="caption" color="text.secondary">
            {hint}
          </Typography>
        )}
      </Box>
      <Switch checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
    </Stack>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <Stack direction="row" alignItems="center" sx={{ gap: 2, py: 0.25, flexWrap: "wrap" }}>
      <Box sx={{ flex: 1, minWidth: 180 }}>
        <Typography variant="body2">{label}</Typography>
        {hint && (
          <Typography variant="caption" color="text.secondary">
            {hint}
          </Typography>
        )}
      </Box>
      <Stack direction="row" alignItems="center" sx={{ gap: 1 }}>
        {children}
      </Stack>
    </Stack>
  );
}

/** Colour circle picker. */
function ColorDot({ value, onChange, title }: { value: string; onChange: (c: string) => void; title: string }) {
  return (
    <Box
      component="label"
      title={title}
      sx={{ position: "relative", width: 26, height: 26, borderRadius: "50%", bgcolor: value, cursor: "pointer", flexShrink: 0, boxShadow: "inset 0 0 0 2px rgba(255,255,255,.35)" }}
    >
      <input type="color" value={value} onChange={(e) => onChange(e.target.value)} style={{ position: "absolute", inset: 0, opacity: 0, width: "100%", height: "100%", cursor: "pointer" }} />
    </Box>
  );
}

function PhaseColor({ value, fallback, onChange }: { value: string; fallback: string; onChange: (v: string) => void }) {
  return (
    <>
      {value && (
        <Button size="small" onClick={() => onChange("")}>
          {L("Из темы", "From theme")}
        </Button>
      )}
      <Box component="label" sx={{ position: "relative", width: 40, height: 28, borderRadius: "8px", bgcolor: value || fallback, cursor: "pointer", boxShadow: "inset 0 0 0 1px rgba(0,0,0,.2)" }}>
        <input type="color" value={value || fallback} onChange={(e) => onChange(e.target.value)} style={{ position: "absolute", inset: 0, opacity: 0, width: "100%", height: "100%", cursor: "pointer" }} />
      </Box>
    </>
  );
}

const SOURCE_COLORS = ["#0B8043", "#D50000", "#F4511E", "#F6BF26", "#039BE5", "#3F51B5", "#8E24AA", "#616161"];

const ago = (ms: number) => (ms ? new Intl.DateTimeFormat(locale(), { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }).format(ms) : "—");

/** Step-by-step instructions for getting a private .ics link (a function: L() at render time). */
function connectGuides(): { title: string; steps: string[]; note?: string }[] {
  return [
    {
      title: "Google Calendar",
      steps: [
        L("Откройте calendar.google.com в браузере на компьютере.", "Open calendar.google.com in a desktop browser."),
        L("Слева в «Мои календари» наведите на календарь → ⋮ → «Настройки и общий доступ».", "In “My calendars” on the left, hover the calendar → ⋮ → “Settings and sharing”."),
        L("Прокрутите до раздела «Интеграция календаря».", "Scroll down to “Integrate calendar”."),
        L("Скопируйте «Секретный адрес в формате iCal» (оканчивается на basic.ics).", "Copy “Secret address in iCal format” (it ends with basic.ics)."),
        L("Вставьте ссылку в поле выше и нажмите «Подключить».", "Paste the link into the field above and press “Connect”."),
      ],
      note: L(
        "Секретную ссылку никому не показывайте: по ней видны все события. Если она утекла — нажмите «Сбросить» там же.",
        "Keep the secret link private: it shows all events. If it leaks, press “Reset” in the same place.",
      ),
    },
    {
      title: "Outlook / Microsoft 365",
      steps: [
        L("Откройте Outlook в браузере: outlook.live.com (личный) или outlook.office.com (рабочий).", "Open Outlook on the web: outlook.live.com (personal) or outlook.office.com (work)."),
        L("⚙ Параметры → Календарь → «Общие календари».", "⚙ Settings → Calendar → “Shared calendars”."),
        L("В блоке «Опубликовать календарь» выберите календарь и «Может просматривать все сведения» → «Опубликовать».", "Under “Publish a calendar”, pick the calendar and “Can view all details” → “Publish”."),
        L("Скопируйте ссылку ICS (не HTML).", "Copy the ICS link (not the HTML one)."),
        L("Вставьте ссылку в поле выше и нажмите «Подключить».", "Paste the link into the field above and press “Connect”."),
      ],
      note: L("В рабочем аккаунте публикацию может запретить администратор.", "In a work account the administrator may have disabled publishing."),
    },
    {
      title: "iCloud",
      steps: [
        L("Откройте icloud.com/calendar (или «Календарь» на Mac).", "Open icloud.com/calendar (or Calendar on a Mac)."),
        L("Нажмите значок «Поделиться» рядом с календарём и включите «Публичный календарь».", "Click the share icon next to the calendar and turn on “Public Calendar”."),
        L("Скопируйте ссылку webcal:// и вставьте её в поле выше.", "Copy the webcal:// link and paste it into the field above."),
      ],
    },
    {
      title: L("Яндекс Календарь", "Yandex Calendar"),
      steps: [
        L("Откройте calendar.yandex.ru, наведите на календарь слева → ⚙.", "Open calendar.yandex.com, hover the calendar on the left → ⚙."),
        L("Перейдите в «Экспорт» и скопируйте ссылку в формате iCal.", "Go to “Export” and copy the iCal link."),
        L("Вставьте ссылку в поле выше и нажмите «Подключить».", "Paste the link into the field above and press “Connect”."),
      ],
    },
  ];
}

// ---------------------------------------------------------------- calendar

function CalendarSettings({ cfg }: { cfg: Config }) {
  const t = useTheme();
  const snap = useEvents();
  const cal = cfg.calendar;
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [guide, setGuide] = useState(0);

  const setSources = (fn: (s: CalendarSource[]) => CalendarSource[]) => updateConfig((d) => void (d.calendar.sources = fn(d.calendar.sources)));
  const patchSource = (id: string, p: Partial<CalendarSource>) => setSources((list) => list.map((s) => (s.id === id ? { ...s, ...p } : s)));
  const validUrl = /^(https?|webcals?):\/\/\S+$/i.test(url.trim());
  const addSource = () => {
    if (!validUrl) return;
    const u = url.trim();
    let host = "";
    try {
      host = new URL(u.replace(/^webcals?/i, "https")).hostname.replace(/^www\./, "");
    } catch {
      host = "";
    }
    setSources((list) => [...list, { id: `s-${Date.now().toString(36)}`, name: name.trim() || host || tr("Календарь"), url: u, color: SOURCE_COLORS[list.length % SOURCE_COLORS.length], enabled: true }]);
    setUrl("");
    setName("");
  };
  const syncNow = async () => {
    setBusy(true);
    await syncCalendars();
    setBusy(false);
  };
  const guides = connectGuides();
  const g = guides[guide];

  return (
    <>
      <Card
        title={L("Источники событий", "Event sources")}
        subtitle={L(
          "Встроенный планировщик и подписки на внешние календари в формате .ics. Изменения во внешних календарях подтягиваются автоматически.",
          "The built-in planner and subscriptions to external calendars in .ics format. Changes in external calendars are pulled automatically.",
        )}
        action={
          <Button
            variant="outlined"
            startIcon={<SyncRounded sx={{ animation: busy ? "spin 1s linear infinite" : "none", "@keyframes spin": { to: { transform: "rotate(360deg)" } } }} />}
            onClick={syncNow}
            disabled={busy}
          >
            {L("Синхронизировать", "Sync now")}
          </Button>
        }
      >
        <Box sx={{ display: "flex", alignItems: "center", gap: 1.5, p: 1.25, borderRadius: "12px", bgcolor: t.md.surfaceContainer }}>
          <ColorDot value={cal.localColor} onChange={(c) => updateConfig((d) => void (d.calendar.localColor = c))} title={L("Цвет", "Colour")} />
          <EventNoteRounded sx={{ color: t.md.onSurfaceVariant }} />
          <Box sx={{ flex: 1 }}>
            <Typography sx={{ fontWeight: 500 }}>{tr("Мой планировщик")}</Typography>
            <Typography variant="caption" sx={{ color: t.md.onSurfaceVariant }}>
              {L("Локальные задачи и события (notes.json), можно отмечать выполненными", "Local tasks and events (notes.json); they can be marked as done")}
            </Typography>
          </Box>
          <Switch checked={cal.localEnabled} onChange={(_, v) => updateConfig((d) => void (d.calendar.localEnabled = v))} />
        </Box>

        {cal.sources.map((s) => {
          const st = snap.sources.find((x) => x.id === s.id);
          return (
            <Box key={s.id} sx={{ display: "flex", alignItems: "center", gap: 1.5, p: 1.25, borderRadius: "12px", bgcolor: t.md.surfaceContainer, opacity: s.enabled ? 1 : 0.6 }}>
              <ColorDot value={s.color} onChange={(color) => patchSource(s.id, { color })} title={L("Цвет", "Colour")} />
              <Box sx={{ flex: 1, minWidth: 0 }}>
                <TextField variant="standard" value={s.name} onChange={(e) => patchSource(s.id, { name: e.target.value })} fullWidth slotProps={{ input: { disableUnderline: true, sx: { fontWeight: 500 } } }} />
                <Typography variant="caption" noWrap component="div" sx={{ color: t.md.onSurfaceVariant }} title={s.url}>
                  {s.url.replace(/^(https?|webcals?):\/\//i, "").slice(0, 70)}
                </Typography>
              </Box>
              {st?.error ? (
                <Chip size="small" color="error" variant="outlined" label={L("Ошибка", "Error")} title={st.error} />
              ) : st?.lastSync ? (
                <Chip size="small" variant="outlined" label={L(`${st.count} соб. · ${ago(st.lastSync)}`, `${st.count} events · ${ago(st.lastSync)}`)} />
              ) : (
                <Chip size="small" variant="outlined" label={s.enabled ? L("Загрузка…", "Loading…") : "—"} />
              )}
              <Switch checked={s.enabled} onChange={(_, v) => patchSource(s.id, { enabled: v })} />
              <IconButton size="small" onClick={() => setSources((list) => list.filter((x) => x.id !== s.id))} title={L("Удалить", "Delete")} sx={{ color: t.md.error }}>
                <DeleteOutlineRounded fontSize="small" />
              </IconButton>
            </Box>
          );
        })}

        {/* The link field takes its own line: next to "Name" its long label ran into the neighbour. */}
        <Box sx={{ display: "flex", flexWrap: "wrap", gap: 1, alignItems: "flex-start" }}>
          <TextField
            size="small"
            label={L("Ссылка на календарь (.ics / webcal)", "Calendar link (.ics / webcal)")}
            placeholder="https://calendar.google.com/calendar/ical/…/basic.ics"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && addSource()}
            error={!!url && !validUrl}
            sx={{ flex: "1 1 100%" }}
          />
          <TextField size="small" label={L("Название", "Name")} value={name} onChange={(e) => setName(e.target.value)} sx={{ flex: 1 }} />
          <Button variant="contained" disableElevation startIcon={<AddLinkRounded />} onClick={addSource} disabled={!validUrl} sx={{ height: 40 }}>
            {L("Подключить", "Connect")}
          </Button>
        </Box>

        <Box sx={{ p: 1.5, borderRadius: "12px", border: `1px solid ${t.md.outlineVariant}` }}>
          <Typography variant="body2" sx={{ fontWeight: 600, mb: 1 }}>
            {L("Как получить ссылку на календарь", "How to get a calendar link")}
          </Typography>
          <ToggleButtonGroup exclusive size="small" value={guide} onChange={(_, v) => v !== null && setGuide(v)} sx={{ flexWrap: "wrap", mb: 1 }}>
            {guides.map((x, i) => (
              <ToggleButton key={x.title} value={i} sx={{ px: 1.5 }}>
                {x.title}
              </ToggleButton>
            ))}
          </ToggleButtonGroup>
          <Box component="ol" sx={{ m: 0, pl: 3, display: "flex", flexDirection: "column", gap: 0.5 }}>
            {g.steps.map((s) => (
              <Typography key={s} component="li" variant="body2">
                {s}
              </Typography>
            ))}
          </Box>
          {g.note && (
            <Typography variant="caption" sx={{ display: "block", mt: 1, color: t.md.onSurfaceVariant }}>
              {g.note}
            </Typography>
          )}
        </Box>
        <Alert severity="info" sx={{ borderRadius: "12px" }}>
          {L(
            "Вход в аккаунт Google/Microsoft (OAuth) и CalDAV с паролем не поддерживаются: используйте секретную ссылку .ics — она только для чтения и не требует пароля. События внешних календарей нельзя изменять из Material HUD.",
            "Signing in to Google/Microsoft (OAuth) and CalDAV with a password are not supported: use the secret .ics link — it is read-only and needs no password. External events cannot be edited from Material HUD.",
          )}
        </Alert>
        <SliderRow
          label={L("Обновлять внешние календари каждые", "Refresh external calendars every")}
          value={cal.syncMinutes}
          min={5}
          max={240}
          step={5}
          unit={L(" мин", " min")}
          onChange={(v) => updateConfig((d) => void (d.calendar.syncMinutes = v))}
        />
      </Card>

      <Card
        title={L("Напоминания о встречах", "Meeting reminders")}
        subtitle={L("Карточки в правом нижнем углу экрана перед событиями со временем: «Подключиться», «Отложить на 5 мин», «Закрыть».", "Cards in the bottom-right corner before timed events: “Join”, “Snooze 5 min”, “Close”.")}
        action={
          <Button variant="outlined" startIcon={<NotificationsActiveRounded />} onClick={() => void emit("notify-test", { title: L("Пример напоминания", "Sample reminder") })}>
            {L("Показать пример", "Show a sample")}
          </Button>
        }
      >
        <SwitchRow label={L("Показывать напоминания", "Show reminders")} checked={cfg.notifications.enabled} onChange={(v) => updateConfig((d) => void (d.notifications.enabled = v))} />
        <Row label={L("Когда напоминать", "When to remind")} hint={L("Можно выбрать несколько; «0» — в момент начала", "Several can be picked; “0” — at the start")}>
          <Box sx={{ display: "flex", gap: 0.75, flexWrap: "wrap", justifyContent: "flex-end" }}>
            {[0, 5, 10, 15, 30, 60].map((m) => {
              const sel = cfg.notifications.leads.includes(m);
              return (
                <Chip
                  key={m}
                  label={m === 0 ? L("В начале", "At start") : L(`за ${m} мин`, `${m} min before`)}
                  color={sel ? "primary" : "default"}
                  variant={sel ? "filled" : "outlined"}
                  disabled={!cfg.notifications.enabled}
                  onClick={() =>
                    updateConfig((d) => {
                      const l = d.notifications.leads;
                      d.notifications.leads = (l.includes(m) ? l.filter((x) => x !== m) : [...l, m]).sort((a, b) => b - a);
                    })
                  }
                />
              );
            })}
          </Box>
        </Row>
        <SwitchRow
          label={L("Тишина во время фокуса Pomodoro", "Quiet during Pomodoro focus")}
          hint={L("Во время рабочих интервалов всплывают только встречи со ссылкой на видеозвонок", "During work intervals only meetings with a video call link pop up")}
          checked={cfg.pomodoro.muteDuringFocus}
          disabled={!cfg.notifications.enabled}
          onChange={(v) => updateConfig((d) => void (d.pomodoro.muteDuringFocus = v))}
        />
        <Typography variant="caption" color="text.secondary">
          {L("«Не беспокоить» включается в окне планировщика (кнопка справа от вкладок).", "“Do not disturb” is in the planner window (the button right of the tabs).")}
        </Typography>
      </Card>

      <Card
        title={L("Производственный календарь", "Official holiday calendar")}
        subtitle={L(
          "Государственные праздники, перенесённые выходные, рабочие субботы и сокращённые дни. Данные: isdayoff.ru, обновляются раз в неделю.",
          "Public holidays, moved days off, working Saturdays and shortened days. Data: isdayoff.ru, refreshed weekly.",
        )}
      >
        <SwitchRow label={L("Подсвечивать праздники и переносы", "Highlight holidays and moved days")} checked={cal.production.enabled} onChange={(v) => updateConfig((d) => void (d.calendar.production.enabled = v))} />
        <Row label={L("Страна", "Country")}>
          <Select
            size="small"
            value={cal.production.country}
            onChange={(e) => updateConfig((d) => void (d.calendar.production.country = e.target.value as ProductionCountry))}
            sx={{ minWidth: 200 }}
            disabled={!cal.production.enabled}
          >
            {PRODUCTION_COUNTRIES.map((c) => (
              <MenuItem key={c.code} value={c.code}>
                {tr(c.name)}
              </MenuItem>
            ))}
          </Select>
        </Row>
        <SwitchRow
          label={L("Отмечать сокращённые предпраздничные дни", "Mark shortened pre-holiday days")}
          hint={L("Дата подчёркивается пунктиром", "The date gets a dotted underline")}
          checked={cal.production.showShortened}
          disabled={!cal.production.enabled}
          onChange={(v) => updateConfig((d) => void (d.calendar.production.showShortened = v))}
        />
        {cal.production.enabled && (
          <Box sx={{ display: "flex", gap: 1, flexWrap: "wrap" }}>
            {snap.production.map((p) => (
              <Chip
                key={p.year}
                size="small"
                color={p.ok ? "success" : "default"}
                variant="outlined"
                label={
                  p.ok
                    ? L(`${p.year}: загружен`, `${p.year}: loaded`)
                    : p.error
                      ? L(`${p.year}: нет данных — только фиксированные праздники`, `${p.year}: no data — fixed holidays only`)
                      : L(`${p.year}: загрузка…`, `${p.year}: loading…`)
                }
                title={p.error}
              />
            ))}
          </Box>
        )}
      </Card>

      <Card
        title={L("Сетка и повестка", "Grid and agenda")}
        action={
          <Button variant="outlined" startIcon={<CalendarMonthRounded />} onClick={() => void invoke("open_window", { name: "planner", by: "calendar" })}>
            {L("Открыть календарь", "Open calendar")}
          </Button>
        }
      >
        <Row label={L("Первый день недели", "First day of the week")}>
          <ToggleButtonGroup exclusive size="small" value={cal.weekStart} onChange={(_, v) => v !== null && updateConfig((d) => void (d.calendar.weekStart = v))}>
            <ToggleButton value={1} sx={{ px: 2 }}>
              {L("Понедельник", "Monday")}
            </ToggleButton>
            <ToggleButton value={0} sx={{ px: 2 }}>
              {L("Воскресенье", "Sunday")}
            </ToggleButton>
          </ToggleButtonGroup>
        </Row>
        <SwitchRow label={L("Номера недель (ISO)", "Week numbers (ISO)")} checked={cal.showWeekNumbers} onChange={(v) => updateConfig((d) => void (d.calendar.showWeekNumbers = v))} />
        <SwitchRow label={L("Показывать дни соседних месяцев", "Show days of adjacent months")} checked={cal.showAdjacent} onChange={(v) => updateConfig((d) => void (d.calendar.showAdjacent = v))} />
        <SwitchRow label={L("Выделять выходные и праздники", "Highlight weekends and holidays")} checked={cal.highlightWeekends} onChange={(v) => updateConfig((d) => void (d.calendar.highlightWeekends = v))} />
        <SwitchRow
          label={L("Находить ссылки на видеовстречи", "Detect video meeting links")}
          hint={L("Кнопка «Подключиться» для Zoom, Google Meet, Teams, Телемоста и Jitsi", "A “Join” button for Zoom, Google Meet, Teams, Telemost and Jitsi")}
          checked={cfg.notifications.detectLinks}
          onChange={(v) => updateConfig((d) => void (d.notifications.detectLinks = v))}
        />
        <Row label={L("Горизонт повестки", "Agenda horizon")} hint={L("Сколько дней показывать в карточке повестки над капсулой", "How many days the agenda card above the capsule shows")}>
          <ToggleButtonGroup exclusive size="small" value={cfg.planner.agendaHorizon} onChange={(_, v) => v && updateConfig((d) => void (d.planner.agendaHorizon = v))}>
            <ToggleButton value="today" sx={{ px: 2 }}>
              {L("Сегодня", "Today")}
            </ToggleButton>
            <ToggleButton value="3days" sx={{ px: 2 }}>
              {L("3 дня", "3 days")}
            </ToggleButton>
            <ToggleButton value="week" sx={{ px: 2 }}>
              {L("Неделя", "Week")}
            </ToggleButton>
          </ToggleButtonGroup>
        </Row>
      </Card>
    </>
  );
}

// ---------------------------------------------------------------- Pomodoro

function PomodoroSettings({ cfg }: { cfg: Config }) {
  const t = useTheme();
  const pm = cfg.pomodoro;
  const profile = activeProfile(cfg);
  const custom = pm.profiles.find((p) => p.id === pm.profileId);
  const [newName, setNewName] = useState("");
  const presetValue = BUILTIN_PROFILES.some((p) => p.id === pm.profileId) ? pm.profileId : "custom";
  const off = !pm.enabled;

  /** Editing the timings of a built-in preset copies it into the "Custom" profile. */
  const editProfile = (patch: Partial<PomoProfile>) =>
    updateConfig((d) => {
      const p = d.pomodoro;
      if (custom) {
        p.profiles = p.profiles.map((x) => (x.id === custom.id ? { ...x, ...patch } : x));
        return;
      }
      const base = p.profiles.find((x) => x.id === "custom");
      const next: PomoProfile = { ...(base ?? { ...profile }), ...patch, id: "custom", name: base?.name ?? "Свой" };
      p.profileId = "custom";
      p.profiles = [...p.profiles.filter((x) => x.id !== "custom"), next];
    });

  return (
    <>
      <Card
        title="Pomodoro"
        subtitle={L("Таймер фокуса: кольцо в капсуле, карточка в окне планировщика, история и статистика.", "Focus timer: a ring in the capsule, a card in the planner window, history and statistics.")}
        action={
          <Button variant="outlined" startIcon={<TimerRounded />} onClick={() => void invoke("open_window", { name: "planner", by: "pomodoro" })}>
            {L("Открыть таймер", "Open timer")}
          </Button>
        }
      >
        <SwitchRow label={L("Включить Pomodoro", "Enable Pomodoro")} checked={pm.enabled} onChange={(v) => updateConfig((d) => void (d.pomodoro.enabled = v))} />
      </Card>

      <Card title={L("Тайминги и циклы", "Timings and cycles")}>
        <ToggleButtonGroup
          exclusive
          fullWidth
          disabled={off}
          value={presetValue}
          onChange={(_, v) => {
            if (!v) return;
            if (v === "custom") editProfile({});
            else updateConfig((d) => void (d.pomodoro.profileId = v));
          }}
        >
          {BUILTIN_PROFILES.map((p) => (
            <ToggleButton key={p.id} value={p.id} sx={{ px: 1 }}>
              {p.flow ? "Flowtime" : `${p.work}/${p.short}`}
            </ToggleButton>
          ))}
          <ToggleButton value="custom">{L("Свой", "Custom")}</ToggleButton>
        </ToggleButtonGroup>
        <Typography variant="body2" sx={{ color: t.md.onSurfaceVariant }}>
          {tr(profile.name)}
          {profile.flow
            ? ` — ${tr("секундомер вверх, отдых = {r}% от отработанного", { r: profile.flowRatio })}`
            : ` — ${tr("{w} мин работа / {s} мин перерыв / {l} мин длинный после {n} сессий", { w: profile.work, s: profile.short, l: profile.long, n: profile.cycles })}`}
        </Typography>
        {profile.flow ? (
          <SliderRow label={L("Отдых, % от времени потока", "Rest, % of the flow time")} value={profile.flowRatio} min={5} max={50} unit=" %" disabled={off} onChange={(v) => editProfile({ flowRatio: v, flow: true })} />
        ) : (
          <>
            <SliderRow label={L("Работа", "Work")} value={profile.work} min={5} max={120} step={5} unit={L(" мин", " min")} disabled={off} onChange={(v) => editProfile({ work: v, flow: false })} />
            <SliderRow label={L("Короткий перерыв", "Short break")} value={profile.short} min={1} max={30} unit={L(" мин", " min")} disabled={off} onChange={(v) => editProfile({ short: v, flow: false })} />
            <SliderRow label={L("Длинный перерыв", "Long break")} value={profile.long} min={5} max={60} step={5} unit={L(" мин", " min")} disabled={off} onChange={(v) => editProfile({ long: v, flow: false })} />
            <SliderRow label={L("Сессий до длинного перерыва", "Sessions before a long break")} value={profile.cycles} min={1} max={8} disabled={off} onChange={(v) => editProfile({ cycles: v, flow: false })} />
          </>
        )}
        {pm.profiles.length > 0 && (
          <Row label={L("Свои профили", "Custom profiles")}>
            <Box sx={{ display: "flex", gap: 0.75, flexWrap: "wrap", justifyContent: "flex-end", maxWidth: 420 }}>
              {pm.profiles.map((p) => (
                <Chip
                  key={p.id}
                  label={tr(p.name)}
                  color={p.id === pm.profileId ? "primary" : "default"}
                  variant={p.id === pm.profileId ? "filled" : "outlined"}
                  onClick={() => updateConfig((d) => void (d.pomodoro.profileId = p.id))}
                  onDelete={() =>
                    updateConfig((d) => {
                      d.pomodoro.profiles = d.pomodoro.profiles.filter((x) => x.id !== p.id);
                      if (d.pomodoro.profileId === p.id) d.pomodoro.profileId = "classic";
                    })
                  }
                />
              ))}
            </Box>
          </Row>
        )}
        <Box sx={{ display: "flex", gap: 1 }}>
          <TextField size="small" label={L("Название профиля", "Profile name")} value={newName} onChange={(e) => setNewName(e.target.value)} sx={{ flex: 1 }} disabled={off} />
          <Button
            variant="outlined"
            disabled={off || !newName.trim()}
            onClick={() => {
              const id = `p-${Date.now().toString(36)}`;
              const nm = newName.trim();
              updateConfig((d) => {
                d.pomodoro.profiles = [...d.pomodoro.profiles, { ...profile, id, name: nm }];
                d.pomodoro.profileId = id;
              });
              setNewName("");
            }}
          >
            {L("Сохранить текущие тайминги как профиль", "Save the current timings as a profile")}
          </Button>
        </Box>
      </Card>

      <Card title={L("Автоматизация и защита фокуса", "Automation and focus protection")}>
        <SwitchRow label={L("Автостарт перерывов", "Auto-start breaks")} checked={pm.autoStartBreaks} disabled={off} onChange={(v) => updateConfig((d) => void (d.pomodoro.autoStartBreaks = v))} />
        <SwitchRow label={L("Автостарт следующей рабочей сессии", "Auto-start the next work session")} checked={pm.autoStartWork} disabled={off} onChange={(v) => updateConfig((d) => void (d.pomodoro.autoStartWork = v))} />
        <SwitchRow
          label={L("Пауза при бездействии (AFK)", "Pause when away (AFK)")}
          hint={L(
            "Нет ввода с клавиатуры и мыши (в том числе при заблокированном экране). Время бездействия не засчитывается в фокус; при возвращении таймер продолжит сам. Время сна ПК тоже не считается.",
            "No keyboard or mouse input (including a locked screen). Idle time is not counted as focus; the timer resumes when you are back. Sleep time is not counted either.",
          )}
          checked={pm.pauseOnAfk}
          disabled={off}
          onChange={(v) => updateConfig((d) => void (d.pomodoro.pauseOnAfk = v))}
        />
        {pm.pauseOnAfk && (
          <SliderRow label={L("Бездействие дольше", "Idle for longer than")} value={pm.afkMinutes} min={1} max={30} unit={L(" мин", " min")} disabled={off} onChange={(v) => updateConfig((d) => void (d.pomodoro.afkMinutes = v))} />
        )}
      </Card>

      <Card title={L("Интеграция с календарём", "Calendar integration")}>
        <SwitchRow
          label={L("Записывать сессии в календарь (Time Blocking)", "Log sessions to the calendar (Time Blocking)")}
          hint={L("Завершённая сессия появляется в «Моём планировщике» блоком «🍅 Задача» с фактическим временем", "A finished session appears in “My planner” as a “🍅 Task” block with the actual time")}
          checked={pm.logToCalendar}
          disabled={off}
          onChange={(v) => updateConfig((d) => void (d.pomodoro.logToCalendar = v))}
        />
        <SliderRow
          label={L("Отмечать задачу выполненной после N сессий (0 — нет)", "Mark the task done after N sessions (0 — never)")}
          value={pm.autoCompleteAfter}
          min={0}
          max={8}
          disabled={off}
          onChange={(v) => updateConfig((d) => void (d.pomodoro.autoCompleteAfter = v))}
        />
      </Card>

      <Card title={L("Звук и цвета", "Sound and colours")}>
        <Row label={L("Звук завершения этапа", "Phase end sound")}>
          <Select size="small" value={pm.sound} onChange={(e) => updateConfig((d) => void (d.pomodoro.sound = e.target.value as Config["pomodoro"]["sound"]))} sx={{ minWidth: 180 }} disabled={off}>
            <MenuItem value="gong">{L("Мягкий гонг", "Soft gong")}</MenuItem>
            <MenuItem value="bell">{L("Колокольчик", "Bell")}</MenuItem>
            <MenuItem value="none">{L("Без звука", "No sound")}</MenuItem>
          </Select>
          <Button size="small" startIcon={<VolumeUpRounded />} onClick={() => sound.chime(pm.sound, pm.soundVolume / 100)} disabled={off || pm.sound === "none"}>
            {L("Прослушать", "Preview")}
          </Button>
        </Row>
        <SliderRow label={L("Громкость сигнала", "Sound volume")} value={pm.soundVolume} min={0} max={100} unit=" %" disabled={off} onChange={(v) => updateConfig((d) => void (d.pomodoro.soundVolume = v))} />
        <Row label={L("Фоновый звук", "Ambient sound")} hint={L("Синтезируется локально (Web Audio), играет, пока таймер идёт", "Synthesized locally (Web Audio); plays while the timer runs")}>
          <Select size="small" value={pm.ambient} onChange={(e) => updateConfig((d) => void (d.pomodoro.ambient = e.target.value as Config["pomodoro"]["ambient"]))} sx={{ minWidth: 180 }} disabled={off}>
            {AMBIENT_KINDS.map((a) => (
              <MenuItem key={a.id} value={a.id}>
                {tr(a.label)}
              </MenuItem>
            ))}
          </Select>
        </Row>
        <SliderRow label={L("Громкость фона", "Ambient volume")} value={pm.ambientVolume} min={0} max={100} unit=" %" disabled={off} onChange={(v) => updateConfig((d) => void (d.pomodoro.ambientVolume = v))} />
        <SwitchRow label={L("Фон только во время работы (не в перерывах)", "Ambient only during work (not in breaks)")} checked={pm.ambientOnlyFocus} disabled={off} onChange={(v) => updateConfig((d) => void (d.pomodoro.ambientOnlyFocus = v))} />
        <Row label={L("Цвет фазы «Работа»", "“Work” phase colour")} hint={pm.workColor ? pm.workColor.toUpperCase() : L("Из темы (Primary)", "From theme (Primary)")}>
          <PhaseColor value={pm.workColor} fallback={t.md.primary} onChange={(v) => updateConfig((d) => void (d.pomodoro.workColor = v))} />
        </Row>
        <Row label={L("Цвет фазы «Отдых»", "“Break” phase colour")} hint={pm.breakColor ? pm.breakColor.toUpperCase() : L("Из темы (Tertiary)", "From theme (Tertiary)")}>
          <PhaseColor value={pm.breakColor} fallback={t.md.tertiary} onChange={(v) => updateConfig((d) => void (d.pomodoro.breakColor = v))} />
        </Row>
      </Card>
    </>
  );
}

export default function PlannerTab({ cfg }: { cfg: Config }) {
  return (
    <Stack spacing={2}>
      <CalendarSettings cfg={cfg} />
      <PomodoroSettings cfg={cfg} />
    </Stack>
  );
}
