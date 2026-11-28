import { useEffect, useState } from "react";
import { Alert, Box, Button, Checkbox, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel, Stack, Typography } from "@mui/material";
import { invoke } from "@tauri-apps/api/core";
import type { Affinity, ProcRow } from "../types";
import { L, tb } from "../i18n";

/** CPU affinity editor (htop `a`): one checkbox per logical processor. */
export default function AffinityDialog({ targets, onClose, onDone }: { targets: ProcRow[]; onClose: () => void; onDone: (msg: string, error?: boolean) => void }) {
  const [aff, setAff] = useState<Affinity | null>(null);
  const [mask, setMask] = useState<bigint>(0n);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!targets.length) return;
    invoke<Affinity>("proc_get_affinity", { pid: targets[0].pid })
      .then((a) => {
        setAff(a);
        setMask(BigInt(a.processMask));
      })
      .catch((e) => setError(String(e)));
  }, [targets]);

  const sys = aff ? BigInt(aff.systemMask) : 0n;
  const cpus: number[] = [];
  for (let i = 0; i < 64; i++) if (sys & (1n << BigInt(i))) cpus.push(i);
  const toggle = (i: number) => setMask((m) => m ^ (1n << BigInt(i)));
  const setWhere = (f: (i: number) => boolean) => setMask(cpus.reduce((m, i) => (f(i) ? m | (1n << BigInt(i)) : m), 0n));

  const apply = async () => {
    try {
      await invoke("proc_set_affinity", { pids: targets.map((t) => t.pid), mask: Number(mask) });
      onDone(L(`Привязка к ядрам применена (${targets.length} проц.)`, `CPU affinity applied (${targets.length} proc.)`));
      onClose();
    } catch (e) {
      setError(String(e));
    }
  };

  const cols = cpus.length > 32 ? 8 : cpus.length > 8 ? 4 : 2;
  return (
    <Dialog open={targets.length > 0} onClose={onClose} maxWidth="sm" fullWidth>
      <DialogTitle>
        CPU Affinity
        <Typography variant="body2" color="text.secondary">
          {targets.length === 1 ? `${targets[0].name} · PID ${targets[0].pid}` : L(`${targets.length} процессов`, `${targets.length} processes`)}
        </Typography>
      </DialogTitle>
      <DialogContent>
        {error && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {tb(error)}
          </Alert>
        )}
        <Stack direction="row" spacing={1} sx={{ mb: 1.5 }}>
          <Button size="small" variant="outlined" onClick={() => setWhere(() => true)}>
            {L("Все", "All")}
          </Button>
          <Button size="small" variant="outlined" onClick={() => setWhere((i) => i % 2 === 0)}>
            {L("Чётные (без SMT)", "Even (no SMT)")}
          </Button>
          <Button size="small" variant="outlined" onClick={() => setWhere((i) => i < cpus.length / 2)}>
            {L("Первая половина", "First half")}
          </Button>
          <Button size="small" variant="outlined" onClick={() => setWhere((i) => i === cpus[0])}>
            {L("Только CPU 0", "CPU 0 only")}
          </Button>
        </Stack>
        <Box sx={{ display: "grid", gridTemplateColumns: `repeat(${cols}, 1fr)` }}>
          {cpus.map((i) => (
            <FormControlLabel key={i} control={<Checkbox size="small" checked={(mask & (1n << BigInt(i))) !== 0n} onChange={() => toggle(i)} />} label={`CPU ${i}`} sx={{ fontVariantNumeric: "tabular-nums" }} />
          ))}
        </Box>
      </DialogContent>
      <DialogActions sx={{ px: 3, pb: 2 }}>
        <Button onClick={onClose}>{L("Отмена", "Cancel")}</Button>
        <Button variant="contained" disabled={mask === 0n} onClick={apply}>
          {L("Применить", "Apply")}
        </Button>
      </DialogActions>
    </Dialog>
  );
}
