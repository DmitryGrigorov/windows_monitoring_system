// Planner window ("Время, календарь, задачи и Pomodoro"): opened by a click on the capsule.
// URL: index.html?view=planner&tab=calendar|pomodoro|zones; when already open, the `planner-tab` event switches the tab.
import { useEffect, useState } from "react";
import { Box, Button, ListItemIcon, Menu, MenuItem, Tab, Tabs, useTheme } from "@mui/material";
import CheckRounded from "@mui/icons-material/CheckRounded";
import NotificationsOffRounded from "@mui/icons-material/NotificationsOffRounded";
import NotificationsNoneRounded from "@mui/icons-material/NotificationsNoneRounded";
import type { Config } from "../config";
import CalendarMonthRounded from "@mui/icons-material/CalendarMonthRounded";
import TimerRounded from "@mui/icons-material/TimerRounded";
import PublicRounded from "@mui/icons-material/PublicRounded";
import { listen } from "@tauri-apps/api/event";
import { L } from "../i18n";
import { updateConfig, useConfig, useNow } from "../store";
import { formatHm } from "../wc/events";
import PlannerCalendar from "./PlannerCalendar";
import PlannerPomodoro from "./PlannerPomodoro";
import PlannerZones from "./PlannerZones";

export type PlannerTab = "calendar" | "pomodoro" | "zones";

function toTab(v: unknown): PlannerTab | null {
  if (v === "calendar" || v === "pomodoro" || v === "zones") return v;
  if (v === "time" || v === "clock" || v === "clocks") return "zones";
  if (v === "agenda" || v === "tasks") return "calendar";
  return null;
}

export default function Planner() {
  const [cfg, loaded] = useConfig();
  const t = useTheme();
  const [tab, setTab] = useState<PlannerTab>(() => toTab(new URLSearchParams(location.search).get("tab")) ?? "calendar");

  useEffect(() => {
    const un = listen<string>("planner-tab", (e) => {
      const next = toTab(e.payload);
      if (next) setTab(next);
    });
    return () => {
      void un.then((f) => f());
    };
  }, []);

  if (!loaded) return null;
  return (
    <Box sx={{ height: "100vh", display: "flex", flexDirection: "column", bgcolor: t.md.surface, color: t.md.onSurface }}>
      <Box sx={{ display: "flex", alignItems: "center", borderBottom: `1px solid ${t.md.outlineVariant}`, flexShrink: 0, pr: 2 }}>
      <Tabs value={tab} onChange={(_, v) => setTab(v)} sx={{ px: 2, flex: 1, minWidth: 0 }} variant="scrollable">
        <Tab value="calendar" icon={<CalendarMonthRounded />} iconPosition="start" label={L("Календарь и задачи", "Calendar and tasks")} />
        <Tab value="pomodoro" icon={<TimerRounded />} iconPosition="start" label="Pomodoro" />
        <Tab value="zones" icon={<PublicRounded />} iconPosition="start" label={L("Часовые пояса", "Time zones")} />
      </Tabs>
      <DndMenu cfg={cfg} />
      </Box>
      <Box sx={{ flex: 1, minHeight: 0, overflow: tab === "calendar" ? "hidden" : "auto", p: 2, userSelect: "text" }}>
        {tab === "calendar" && <PlannerCalendar cfg={cfg} />}
        {tab === "pomodoro" && <PlannerPomodoro cfg={cfg} />}
        {tab === "zones" && <PlannerZones cfg={cfg} />}
      </Box>
    </Box>
  );
}

/** "Do not disturb" for meeting reminders: off / 1 hour / until the end of the day. */
function DndMenu({ cfg }: { cfg: Config }) {
  const t = useTheme();
  const now = useNow(30_000);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const until = cfg.notifications.dndUntil;
  const on = until > now.getTime();
  const set = (v: number) => {
    updateConfig((d) => void (d.notifications.dndUntil = v));
    setAnchor(null);
  };
  const endOfDay = () => {
    const d = new Date();
    d.setHours(23, 59, 59, 0);
    return d.getTime();
  };
  return (
    <>
      <Button
        size="small"
        onClick={(e) => setAnchor(e.currentTarget)}
        startIcon={on ? <NotificationsOffRounded /> : <NotificationsNoneRounded />}
        sx={{ borderRadius: "8px", px: 1.5, flexShrink: 0, color: on ? t.md.onSecondaryContainer : t.md.onSurfaceVariant, bgcolor: on ? t.md.secondaryContainer : "transparent" }}
      >
        {on ? L(`Не беспокоить до ${formatHm(until, cfg.taskbar.hour12)}`, `Do not disturb until ${formatHm(until, cfg.taskbar.hour12)}`) : L("Не беспокоить", "Do not disturb")}
      </Button>
      <Menu anchorEl={anchor} open={!!anchor} onClose={() => setAnchor(null)}>
        {[
          [L("Выключено", "Off"), 0, !on],
          [L("На 1 час", "For 1 hour"), Date.now() + 3_600_000, false],
          [L("До конца дня", "Until the end of the day"), endOfDay(), false],
        ].map(([label, v, checked]) => (
          <MenuItem key={String(label)} onClick={() => set(v as number)}>
            <ListItemIcon>{checked ? <CheckRounded fontSize="small" /> : null}</ListItemIcon>
            {label as string}
          </MenuItem>
        ))}
      </Menu>
    </>
  );
}
