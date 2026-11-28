import { useEffect, useMemo, useState } from "react";
import {
  Alert,
  Box,
  Chip,
  CircularProgress,
  Divider,
  Drawer,
  IconButton,
  InputAdornment,
  List,
  ListItem,
  ListSubheader,
  Paper,
  Stack,
  Tab,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TableRow,
  Tabs,
  TextField,
  Tooltip,
  Typography,
  useTheme,
} from "@mui/material";
import CloseIcon from "@mui/icons-material/Close";
import ContentCopyIcon from "@mui/icons-material/ContentCopy";
import SearchIcon from "@mui/icons-material/Search";
import RefreshIcon from "@mui/icons-material/Refresh";
import { invoke } from "@tauri-apps/api/core";
import type { ProcDetails, Socket } from "../types";
import { bytes, rate } from "../format";
import { alpha } from "../theme";
import { useInterval } from "../store";
import { L, tb } from "../i18n";

function StateChip({ s }: { s: string }) {
  const t = useTheme();
  const c = s === "ESTABLISHED" ? t.md.good : s === "LISTENING" ? t.md.primary : s.includes("WAIT") ? t.md.warn : t.md.onSurfaceVariant;
  return <Chip size="small" label={s} sx={{ height: 20, fontSize: 11, bgcolor: alpha(c, 0.16), color: c, fontWeight: 600 }} />;
}

function PathLine({ path, hl }: { path: string; hl: string }) {
  const i = path.lastIndexOf("\\");
  const dir = path.slice(0, i + 1);
  const name = path.slice(i + 1);
  const mark = (s: string) => {
    if (!hl) return s;
    const at = s.toLowerCase().indexOf(hl.toLowerCase());
    if (at < 0) return s;
    return (
      <>
        {s.slice(0, at)}
        <mark style={{ background: "rgba(255,200,0,.35)", color: "inherit", borderRadius: 2 }}>{s.slice(at, at + hl.length)}</mark>
        {s.slice(at + hl.length)}
      </>
    );
  };
  return (
    <Typography component="span" sx={{ fontFamily: "Roboto Mono, Consolas, monospace", fontSize: 12, wordBreak: "break-all" }}>
      <span style={{ opacity: 0.6 }}>{mark(dir)}</span>
      <b>{mark(name)}</b>
    </Typography>
  );
}

const copy = (s: string) => navigator.clipboard.writeText(s);

/** htop `l` / `e` equivalent: sockets, open files + modules, environment. */
export default function Inspector({ pid, tab, onTab, onClose }: { pid: number | null; tab: number; onTab: (t: number) => void; onClose: () => void }) {
  const t = useTheme();
  const [d, setD] = useState<ProcDetails | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [q, setQ] = useState("");
  const [hideListen, setHideListen] = useState(false);
  const [proto, setProto] = useState<"all" | "tcp" | "udp">("all");

  const load = async (quiet = false) => {
    if (pid == null) return;
    if (!quiet) setLoading(true);
    try {
      setD(await invoke<ProcDetails>("proc_details", { pid }));
      setErr(null);
    } catch (e) {
      setErr(String(e));
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => {
    setD(null);
    setQ("");
    load();
  }, [pid]); // eslint-disable-line react-hooks/exhaustive-deps
  // Live socket throughput while the network tab is visible.
  useInterval(() => load(true), pid != null && tab === 0 ? 2000 : null);

  const sockets = useMemo(() => {
    let s: Socket[] = d?.sockets ?? [];
    if (hideListen) s = s.filter((x) => x.state !== "LISTENING");
    if (proto !== "all") s = s.filter((x) => x.proto.toLowerCase().startsWith(proto));
    return s;
  }, [d, hideListen, proto]);
  const files = useMemo(() => (d?.files ?? []).filter((f) => f.toLowerCase().includes(q.toLowerCase())), [d, q]);
  const modules = useMemo(() => (d?.modules ?? []).filter((f) => f.toLowerCase().includes(q.toLowerCase())), [d, q]);
  const env = useMemo(() => (d?.environ ?? []).filter(([k, v]) => (k + "=" + v).toLowerCase().includes(q.toLowerCase())), [d, q]);
  const cmdline = d?.cmd.map((c) => (c.includes(" ") ? `"${c}"` : c)).join(" ") ?? "";

  const search = (
    <TextField
      size="small"
      fullWidth
      placeholder={tab === 1 ? L("Поиск по пути файла или DLL…", "Search file or DLL path…") : L("Фильтр переменных…", "Filter variables…")}
      value={q}
      onChange={(e) => setQ(e.target.value)}
      slotProps={{ input: { startAdornment: <InputAdornment position="start"><SearchIcon fontSize="small" /></InputAdornment> } }}
      sx={{ mb: 1.5 }}
    />
  );

  return (
    <Drawer anchor="right" open={pid != null} onClose={onClose} PaperProps={{ sx: { width: 640, maxWidth: "92vw", bgcolor: t.md.surfaceContainerLow, borderTopLeftRadius: 16, borderBottomLeftRadius: 16 } }}>
      <Box sx={{ p: 2, pb: 1, display: "flex", alignItems: "flex-start", gap: 1 }}>
        <Box sx={{ flex: 1, minWidth: 0 }}>
          <Typography variant="h6" noWrap>
            {d?.name ?? "…"}
          </Typography>
          <Stack direction="row" spacing={1} sx={{ mt: 0.5, flexWrap: "wrap" }}>
            <Chip size="small" label={`PID ${pid}`} />
            {d && <Chip size="small" label={d.user} />}
            {d?.affinity && <Chip size="small" label={`Affinity ${d.affinity.processMask.toString(2).split("1").length - 1} CPU`} />}
          </Stack>
        </Box>
        <Tooltip title={L("Обновить", "Refresh")}>
          <IconButton onClick={() => load()}>{loading ? <CircularProgress size={20} /> : <RefreshIcon />}</IconButton>
        </Tooltip>
        <IconButton onClick={onClose}>
          <CloseIcon />
        </IconButton>
      </Box>
      <Tabs value={tab} onChange={(_, v) => onTab(v)} sx={{ px: 1 }}>
        <Tab label={`${L("Сеть", "Network")}${d ? ` (${d.sockets.length})` : ""}`} />
        <Tab label={`${L("Файлы и модули", "Files & modules")}${d ? ` (${d.files.length + d.modules.length})` : ""}`} />
        <Tab label={L("Окружение и запуск", "Environment & launch")} />
      </Tabs>
      <Divider />
      <Box sx={{ p: 2, overflow: "auto", flex: 1 }}>
        {err && <Alert severity="error">{tb(err)}</Alert>}
        {!d && !err && <CircularProgress />}
        {d && tab === 0 && (
          <>
            <Stack direction="row" spacing={1} sx={{ mb: 1.5 }}>
              {(["all", "tcp", "udp"] as const).map((p) => (
                <Chip key={p} label={p.toUpperCase()} color={proto === p ? "primary" : "default"} variant={proto === p ? "filled" : "outlined"} onClick={() => setProto(p)} />
              ))}
              <Chip label={L("Скрыть LISTENING", "Hide LISTENING")} color={hideListen ? "primary" : "default"} variant={hideListen ? "filled" : "outlined"} onClick={() => setHideListen((x) => !x)} />
            </Stack>
            {d.sockets.some((s) => s.txBytes != null) ? null : (
              <Alert severity="info" sx={{ mb: 1.5 }}>
                {L("Скорость и объём трафика по соединениям доступны при запуске от имени администратора (ETW Kernel-Network).", "Per-connection speed and traffic volume are available when running as Administrator (ETW Kernel-Network).")}
              </Alert>
            )}
            <TableContainer component={Paper} variant="outlined" sx={{ bgcolor: "transparent" }}>
              <Table size="small" stickyHeader>
                <TableHead>
                  <TableRow>
                    <TableCell>Proto</TableCell>
                    <TableCell>{L("Локальный", "Local")}</TableCell>
                    <TableCell>{L("Удалённый", "Remote")}</TableCell>
                    <TableCell>{L("Статус", "State")}</TableCell>
                    <TableCell align="right">↑ / ↓</TableCell>
                    <TableCell align="right">{L("Объём", "Volume")}</TableCell>
                  </TableRow>
                </TableHead>
                <TableBody>
                  {sockets.map((s, i) => (
                    <TableRow key={i} hover>
                      <TableCell>{s.proto}</TableCell>
                      <TableCell sx={{ fontFamily: "Roboto Mono, monospace", fontSize: 12 }}>
                        {s.localAddr}:{s.localPort}
                      </TableCell>
                      <TableCell sx={{ fontFamily: "Roboto Mono, monospace", fontSize: 12 }}>{s.remoteAddr ? `${s.remoteAddr}:${s.remotePort}` : "*"}</TableCell>
                      <TableCell>
                        <StateChip s={s.state} />
                      </TableCell>
                      <TableCell align="right" sx={{ fontSize: 12, whiteSpace: "nowrap" }}>
                        {s.txBps != null ? `${rate(s.txBps)} / ${rate(s.rxBps)}` : "—"}
                      </TableCell>
                      <TableCell align="right" sx={{ fontSize: 12, whiteSpace: "nowrap" }}>
                        {s.txBytes != null ? `${bytes(s.txBytes)} / ${bytes(s.rxBytes ?? 0)}` : "—"}
                      </TableCell>
                    </TableRow>
                  ))}
                  {!sockets.length && (
                    <TableRow>
                      <TableCell colSpan={6} sx={{ color: "text.secondary" }}>
                        {L("Нет сокетов", "No sockets")}
                      </TableCell>
                    </TableRow>
                  )}
                </TableBody>
              </Table>
            </TableContainer>
          </>
        )}
        {d && tab === 1 && (
          <>
            {search}
            {d.filesError && (
              <Alert severity="warning" sx={{ mb: 1.5 }}>
                {tb(d.filesError)}
              </Alert>
            )}
            <List dense disablePadding subheader={<ListSubheader sx={{ bgcolor: t.md.surfaceContainerLow }}>{L("Открытые файлы", "Open files")} · {files.length}</ListSubheader>}>
              {files.map((f) => (
                <ListItem key={f} disableGutters secondaryAction={<IconButton size="small" onClick={() => copy(f)}><ContentCopyIcon fontSize="inherit" /></IconButton>}>
                  <PathLine path={f} hl={q} />
                </ListItem>
              ))}
            </List>
            <List dense disablePadding subheader={<ListSubheader sx={{ bgcolor: t.md.surfaceContainerLow }}>{L("Загруженные модули (.dll)", "Loaded modules (.dll)")} · {modules.length}</ListSubheader>}>
              {modules.map((f) => (
                <ListItem key={f} disableGutters>
                  <PathLine path={f} hl={q} />
                </ListItem>
              ))}
            </List>
          </>
        )}
        {d && tab === 2 && (
          <>
            <Typography variant="overline" color="text.secondary">
              {L("Командная строка", "Command line")}
            </Typography>
            <Paper variant="outlined" sx={{ p: 1.5, mb: 2, display: "flex", gap: 1, bgcolor: t.md.surfaceContainerHighest }}>
              <Typography sx={{ fontFamily: "Roboto Mono, Consolas, monospace", fontSize: 12, wordBreak: "break-all", flex: 1, userSelect: "text" }}>{cmdline || "—"}</Typography>
              <IconButton size="small" onClick={() => copy(cmdline)}>
                <ContentCopyIcon fontSize="small" />
              </IconButton>
            </Paper>
            <Table size="small" sx={{ mb: 2 }}>
              <TableBody>
                {[
                  [L("Исполняемый файл", "Executable"), d.exe ?? "—"],
                  [L("Рабочая папка", "Working directory"), d.cwd ?? "—"],
                  [L("Пользователь", "User"), d.user],
                  [L("Запущен", "Started"), d.startTime ? new Date(d.startTime * 1000).toLocaleString() : "—"],
                ].map(([k, v]) => (
                  <TableRow key={k}>
                    <TableCell sx={{ color: "text.secondary", width: 170 }}>{k}</TableCell>
                    <TableCell sx={{ fontFamily: "Roboto Mono, monospace", fontSize: 12, wordBreak: "break-all", userSelect: "text" }}>{v}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
            <Typography variant="overline" color="text.secondary">
              {L("Переменные окружения", "Environment variables")} · {env.length}
            </Typography>
            {search}
            {!d.environ.length && <Alert severity="info">{L("Окружение недоступно (защищённый процесс или нужны права администратора).", "Environment unavailable (protected process or Administrator rights required).")}</Alert>}
            <Table size="small">
              <TableBody>
                {env.map(([k, v]) => (
                  <TableRow key={k} hover>
                    <TableCell sx={{ fontFamily: "Roboto Mono, monospace", fontSize: 12, fontWeight: 600, verticalAlign: "top", whiteSpace: "nowrap" }}>{k}</TableCell>
                    <TableCell sx={{ fontFamily: "Roboto Mono, monospace", fontSize: 12, wordBreak: "break-all", userSelect: "text" }}>{v}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </>
        )}
      </Box>
    </Drawer>
  );
}
