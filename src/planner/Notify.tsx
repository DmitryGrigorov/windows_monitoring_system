// Meeting reminder cards (window `notify`: transparent, frameless, non-activating, bottom-right of the work area).
// Ported from World Clock src/renderer/src/notify/main.tsx. Cards come from the service in the band window
// (`notify-cards`); actions go back as `notify-action {id, action}`.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Box, Button, IconButton, Paper, Typography, useTheme } from "@mui/material";
import CloseRounded from "@mui/icons-material/CloseRounded";
import NotificationsActiveRounded from "@mui/icons-material/NotificationsActiveRounded";
import SnoozeRounded from "@mui/icons-material/SnoozeRounded";
import VideocamRounded from "@mui/icons-material/VideocamRounded";
import SystemUpdateAltRounded from "@mui/icons-material/SystemUpdateAltRounded";
import OpenInNewRounded from "@mui/icons-material/OpenInNewRounded";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { updateConfig, useConfig, useNow } from "../store";
import { L } from "../i18n";
import { countdown, formatHm, type AgendaItem, type NotifyCard } from "../wc/events";
import { tr } from "../wc/i18n";
import { openLink } from "./data";
import type { NotifyAction } from "./service";

const act = (id: string, action: NotifyAction) => void emit("notify-action", { id, action });

function Card({ card, hour12 }: { card: NotifyCard; hour12: boolean }) {
  const c = useTheme().md;
  const now = useNow();
  const item = { start: card.start, end: card.end } as AgendaItem;
  const when = `${formatHm(card.start, hour12)}–${formatHm(card.end, hour12)}`;
  return (
    <Paper
      elevation={0}
      sx={{
        width: 360,
        borderRadius: "12px",
        overflow: "hidden",
        display: "flex",
        bgcolor: c.surfaceContainerHigh,
        border: `1px solid ${c.outlineVariant}`,
        boxShadow: "0 4px 12px rgba(0,0,0,.35)",
        animation: "hud-in .22s ease-out",
        "@keyframes hud-in": { from: { transform: "translateY(10px)", opacity: 0 }, to: { transform: "none", opacity: 1 } },
      }}
    >
      <Box sx={{ width: 4, bgcolor: card.color, flexShrink: 0 }} />
      <Box sx={{ flex: 1, p: 1.5, pr: 1, minWidth: 0 }}>
        <Box sx={{ display: "flex", alignItems: "center", gap: 0.75 }}>
          <NotificationsActiveRounded sx={{ fontSize: 16, color: c.primary }} />
          <Typography sx={{ fontSize: 13, fontWeight: 600, color: c.primary, flex: 1 }}>{countdown(item, now.getTime(), hour12)}</Typography>
          <IconButton size="small" onClick={() => act(card.id, "dismiss")} title={tr("Закрыть")}>
            <CloseRounded fontSize="small" />
          </IconButton>
        </Box>
        <Typography sx={{ fontWeight: 600, fontSize: 15, lineHeight: 1.3, wordBreak: "break-word", color: c.onSurface }}>{card.title}</Typography>
        <Typography variant="body2" sx={{ color: c.onSurfaceVariant, mb: 1 }}>
          {when} · {card.sourceName}
          {card.location && !card.joinUrl ? ` · ${card.location}` : ""}
        </Typography>
        <Box sx={{ display: "flex", gap: 1 }}>
          {card.joinUrl && (
            <Button
              size="small"
              variant="contained"
              disableElevation
              startIcon={<VideocamRounded />}
              onClick={() => {
                openLink(card.joinUrl);
                act(card.id, "dismiss");
              }}
              title={card.joinService}
              sx={{ borderRadius: "8px" }}
            >
              {tr("Подключиться")}
            </Button>
          )}
          <Button size="small" startIcon={<SnoozeRounded />} onClick={() => act(card.id, "snooze")} sx={{ borderRadius: "8px" }}>
            {tr("Отложить на 5 мин")}
          </Button>
        </Box>
      </Box>
    </Paper>
  );
}

/** Matches `UpdateState` in src-tauri/src/update.rs. */
export type UpdateState = {
  current: string;
  latest: string | null;
  newer: boolean;
  url: string | null;
  notes: string | null;
  checking: boolean;
  checkedAt: number | null;
  error: string | null;
  dismissed: boolean;
};

export function useUpdateState(): UpdateState | null {
  const [st, setSt] = useState<UpdateState | null>(null);
  useEffect(() => {
    const un = listen<UpdateState>("update-state", (e) => setSt(e.payload));
    invoke<UpdateState>("update_status").then(setSt).catch(() => {});
    return () => {
      void un.then((f) => f());
    };
  }, []);
  return st;
}

/** "A new version is available" card: notify only, the download happens in the browser. */
function UpdateCard({ st }: { st: UpdateState }) {
  const c = useTheme().md;
  return (
    <Paper
      elevation={0}
      sx={{
        width: 360,
        borderRadius: "12px",
        overflow: "hidden",
        display: "flex",
        bgcolor: c.surfaceContainerHigh,
        border: `1px solid ${c.outlineVariant}`,
        boxShadow: "0 4px 12px rgba(0,0,0,.35)",
        animation: "hud-in .22s ease-out",
        "@keyframes hud-in": { from: { transform: "translateY(10px)", opacity: 0 }, to: { transform: "none", opacity: 1 } },
      }}
    >
      <Box sx={{ width: 4, bgcolor: c.primary, flexShrink: 0 }} />
      <Box sx={{ flex: 1, p: 1.5, pr: 1, minWidth: 0 }}>
        <Box sx={{ display: "flex", alignItems: "center", gap: 0.75 }}>
          <SystemUpdateAltRounded sx={{ fontSize: 16, color: c.primary }} />
          <Typography sx={{ fontSize: 13, fontWeight: 600, color: c.primary, flex: 1 }}>{L("Доступно обновление", "Update available")}</Typography>
          <IconButton size="small" onClick={() => invoke("update_dismiss")} title={tr("Закрыть")}>
            <CloseRounded fontSize="small" />
          </IconButton>
        </Box>
        <Typography sx={{ fontWeight: 600, fontSize: 15, lineHeight: 1.3, color: c.onSurface }}>
          Material HUD {st.latest}
          <Box component="span" sx={{ fontWeight: 400, fontSize: 13, color: c.onSurfaceVariant }}>
            {" "}
            · {L("у вас", "you have")} {st.current}
          </Box>
        </Typography>
        {st.notes && (
          <Typography
            variant="body2"
            sx={{ color: c.onSurfaceVariant, mt: 0.5, whiteSpace: "pre-line", display: "-webkit-box", WebkitLineClamp: 4, WebkitBoxOrient: "vertical", overflow: "hidden" }}
          >
            {st.notes}
          </Typography>
        )}
        <Box sx={{ display: "flex", gap: 1, mt: 1, flexWrap: "wrap" }}>
          <Button size="small" variant="contained" disableElevation startIcon={<OpenInNewRounded />} onClick={() => invoke("update_open")} title={st.url ?? "https://github.com/DmitryGrigorov/windows_monitoring_system/releases/latest"} sx={{ borderRadius: "8px", whiteSpace: "nowrap" }}>
            {L("Скачать на GitHub", "Download on GitHub")}
          </Button>
          <Button size="small" onClick={() => invoke("update_dismiss")} sx={{ borderRadius: "8px" }}>
            {L("Позже", "Later")}
          </Button>
          <Button size="small" onClick={() => updateConfig((cf) => (cf.system.updates.skipped = st.latest ?? ""))} sx={{ borderRadius: "8px" }}>
            {L("Пропустить версию", "Skip this version")}
          </Button>
        </Box>
      </Box>
    </Paper>
  );
}

export default function Notify() {
  const [cfg] = useConfig();
  const c = useTheme().md;
  const [cards, setCards] = useState<NotifyCard[]>([]);
  const ref = useRef<HTMLDivElement>(null);
  const upd = useUpdateState();
  const showUpd = !!upd && upd.newer && !upd.dismissed && !!upd.latest && upd.latest !== cfg.system.updates.skipped;
  const count = cards.length + (showUpd ? 1 : 0);

  useEffect(() => {
    const un = listen<NotifyCard[]>("notify-cards", (e) => setCards(Array.isArray(e.payload) ? e.payload : []));
    void un.then(() => emit("notify-get"));
    return () => {
      void un.then((f) => f());
    };
  }, []);

  // Fit the window to the card stack (+12 px margin on each side for the shadow); hide when empty.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!count || !el) {
      invoke("hide_notify").catch(() => {});
      return;
    }
    const place = () => {
      const r = el.getBoundingClientRect();
      invoke("place_notify", { w: Math.ceil(r.width) + 24, h: Math.ceil(r.height) + 24, show: true }).catch(() => {});
    };
    const ro = new ResizeObserver(place);
    ro.observe(el);
    place();
    return () => ro.disconnect();
  }, [count]);

  if (!count) return null;
  return (
    <Box sx={{ p: "12px", display: "inline-block" }}>
      <Box ref={ref} sx={{ display: "flex", flexDirection: "column", gap: 1, alignItems: "flex-end" }}>
        {cards.length > 1 && (
          <Button
            size="small"
            disableElevation
            onClick={() => act("", "dismissAll")}
            sx={{ borderRadius: "8px", px: 1.5, bgcolor: c.surfaceContainerHighest, color: c.onSurface, border: `1px solid ${c.outlineVariant}`, "&:hover": { bgcolor: c.surfaceContainerHighest } }}
          >
            {tr("Закрыть все")}
          </Button>
        )}
        {cards.map((card) => (
          <Card key={card.id} card={card} hour12={cfg.taskbar.hour12} />
        ))}
        {showUpd && upd && <UpdateCard st={upd} />}
      </Box>
    </Box>
  );
}
