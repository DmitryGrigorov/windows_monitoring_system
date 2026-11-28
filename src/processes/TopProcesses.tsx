import { useEffect, useState } from "react";
import { Box, Button, IconButton, List, ListItem, ListItemText, Paper, ToggleButton, ToggleButtonGroup, Tooltip, Typography, useTheme } from "@mui/material";
import CloseIcon from "@mui/icons-material/Close";
import BlockIcon from "@mui/icons-material/Block";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { ProcessInfo } from "../types";
import { bytes } from "../format";
import { useInterval } from "../store";
import { alpha } from "../theme";
import { L } from "../i18n";

/** Small Material card with the top-5 processes (opened from the overlay/tray). */
export default function TopProcesses() {
  const t = useTheme();
  const [by, setBy] = useState<"cpu" | "memory">((new URLSearchParams(location.search).get("by") as "cpu" | "memory") ?? "cpu");
  const [list, setList] = useState<ProcessInfo[]>([]);
  const [err, setErr] = useState<string | null>(null);
  const win = getCurrentWindow();

  const load = () => invoke<ProcessInfo[]>("get_top_processes", { by, limit: 5 }).then(setList);
  useEffect(() => {
    load();
  }, [by]); // eslint-disable-line react-hooks/exhaustive-deps
  useInterval(load, 1500);
  useEffect(() => {
    const a = listen<string>("processes-sort", (e) => setBy(e.payload as "cpu" | "memory"));
    const b = win.onFocusChanged(({ payload }) => !payload && win.hide());
    return () => {
      a.then((f) => f());
      b.then((f) => f());
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <Paper elevation={0} sx={{ m: 1, borderRadius: 6, bgcolor: t.md.surfaceContainerHigh, border: `1px solid ${t.md.outlineVariant}`, overflow: "hidden" }}>
      <Box data-tauri-drag-region sx={{ display: "flex", alignItems: "center", p: 1.5, pb: 1 }}>
        <Typography data-tauri-drag-region variant="subtitle1" sx={{ fontWeight: 600, flex: 1 }}>
          {L("Топ процессов", "Top processes")}
        </Typography>
        <IconButton size="small" onClick={() => win.hide()}>
          <CloseIcon fontSize="small" />
        </IconButton>
      </Box>
      <Box sx={{ px: 1.5 }}>
        <ToggleButtonGroup size="small" exclusive fullWidth value={by} onChange={(_, v) => v && setBy(v)}>
          <ToggleButton value="cpu">CPU</ToggleButton>
          <ToggleButton value="memory">RAM</ToggleButton>
        </ToggleButtonGroup>
      </Box>
      <List dense>
        {list.map((p) => (
          <ListItem
            key={p.pid}
            secondaryAction={
              <Tooltip title={L("Завершить процесс", "End process")}>
                <IconButton
                  edge="end"
                  size="small"
                  onClick={() =>
                    invoke("kill_process", { pid: p.pid })
                      .then(load)
                      .catch((e) => setErr(String(e)))
                  }
                >
                  <BlockIcon fontSize="small" sx={{ color: t.md.error }} />
                </IconButton>
              </Tooltip>
            }
          >
            <Box sx={{ width: 4, height: 28, borderRadius: 2, mr: 1.5, bgcolor: alpha(t.md.primary, Math.min(1, 0.25 + (by === "cpu" ? p.cpu / 50 : p.memory / 4e9))) }} />
            <ListItemText
              primary={p.name}
              secondary={`PID ${p.pid}`}
              primaryTypographyProps={{ noWrap: true, fontWeight: 500 }}
              sx={{ minWidth: 0 }}
            />
            <Typography sx={{ fontVariantNumeric: "tabular-nums", mr: 1, fontWeight: 600 }}>{by === "cpu" ? `${p.cpu.toFixed(1)}%` : bytes(p.memory)}</Typography>
          </ListItem>
        ))}
      </List>
      {err && (
        <Typography color="error" variant="caption" sx={{ px: 2, display: "block" }}>
          {err}
        </Typography>
      )}
      <Box sx={{ p: 1.5, pt: 0 }}>
        <Button fullWidth variant="contained" onClick={() => (invoke("open_window", { name: "htop" }), win.hide())}>
          {L("Открыть диспетчер (htop)", "Open process manager (htop)")}
        </Button>
      </Box>
    </Paper>
  );
}
