// "Time zones" tab, like the Windows "Additional clocks": a list of zone rows (name, "Сегодня, +1 ч",
// big time on the right), the main one marked, actions on hover; add field on top.
import { useMemo, useState } from "react";
import { Autocomplete, Box, IconButton, TextField, Typography, useTheme } from "@mui/material";
import ArrowUpwardRounded from "@mui/icons-material/ArrowUpwardRounded";
import ArrowDownwardRounded from "@mui/icons-material/ArrowDownwardRounded";
import DeleteOutlineRounded from "@mui/icons-material/DeleteOutlineRounded";
import EditRounded from "@mui/icons-material/EditRounded";
import PushPinOutlined from "@mui/icons-material/PushPinOutlined";
import SearchRounded from "@mui/icons-material/SearchRounded";
import type { ClockZone, Config } from "../config";
import { L } from "../i18n";
import { updateConfig, useNow } from "../store";
import { dateText, timeText, zoneDiff, zoneName } from "../band/zones";
import { cityName, countryName } from "../wc/cities";
import { locale } from "../wc/i18n";
import { allTimeZones, LOCAL_TZ, offsetMinutes } from "../wc/time";

interface ZoneOption {
  tz: string;
  city: string;
  label: string;
}

/** «UTC+3», «UTC−3:30», «UTC» */
function utcShort(min: number): string {
  if (!min) return "UTC";
  const sign = min > 0 ? "+" : "−";
  const a = Math.abs(min);
  return `UTC${sign}${Math.floor(a / 60)}${a % 60 ? `:${String(a % 60).padStart(2, "0")}` : ""}`;
}

function ZoneRow({ z, i, count, cfg, now }: { z: ClockZone; i: number; count: number; cfg: Config; now: Date }) {
  const c = useTheme().md;
  const [editing, setEditing] = useState(false);
  const active = z.id === cfg.clocks.activeId;
  const local = z.timeZone === "local";
  // Differences are counted from the widget's main zone (which may differ from Windows).
  const d = zoneDiff(now, z, cfg.clocks.zones.find((q) => q.id === cfg.clocks.activeId));
  const sub = [local ? L("Время Windows", "Windows time") : "", d.local ? "" : d.day, d.local ? "" : d.diff].filter(Boolean).join(", ");
  const move = (dir: -1 | 1) =>
    updateConfig((x) => {
      const j = i + dir;
      const zs = x.clocks.zones;
      if (j >= 0 && j < zs.length) [zs[i], zs[j]] = [zs[j], zs[i]];
    });
  const btn = { width: 32, height: 32, color: c.onSurfaceVariant } as const;
  return (
    <Box
      sx={{
        display: "flex",
        alignItems: "center",
        gap: 2,
        px: 2,
        py: 1.25,
        borderTop: i ? `1px solid ${c.outlineVariant}` : "none",
        "&:hover": { bgcolor: c.surfaceContainer },
        "&:hover .zone-actions, &:focus-within .zone-actions": { opacity: 1 },
      }}
    >
      <Box sx={{ flex: 1, minWidth: 0 }}>
        {editing ? (
          <TextField
            autoFocus
            size="small"
            variant="standard"
            fullWidth
            value={z.label}
            placeholder={zoneName({ ...z, label: "" })}
            onChange={(e) => updateConfig((x) => void (x.clocks.zones[i].label = e.target.value))}
            onBlur={() => setEditing(false)}
            onKeyDown={(e) => (e.key === "Enter" || e.key === "Escape") && setEditing(false)}
            slotProps={{ input: { sx: { fontSize: 15, fontWeight: 500 } } }}
          />
        ) : (
          <Box sx={{ display: "flex", alignItems: "center", gap: 1, minWidth: 0 }}>
            <Typography noWrap sx={{ fontSize: 15, fontWeight: 500 }}>
              {zoneName(z)}
            </Typography>
            {active && (
              <Box component="span" sx={{ px: 0.75, borderRadius: "8px", fontSize: 11, fontWeight: 600, lineHeight: "18px", bgcolor: c.secondaryContainer, color: c.onSecondaryContainer, flexShrink: 0 }}>
                {L("Основной", "Main")}
              </Box>
            )}
          </Box>
        )}
        <Typography variant="body2" sx={{ color: c.onSurfaceVariant }}>
          {sub}
        </Typography>
      </Box>

      <Box className="zone-actions" sx={{ display: "flex", gap: 0.25, opacity: 0, transition: "opacity .12s" }}>
        {!active && (
          <IconButton sx={btn} onClick={() => updateConfig((x) => void (x.clocks.activeId = z.id))} title={L("Сделать основным", "Make main")}>
            <PushPinOutlined fontSize="small" />
          </IconButton>
        )}
        <IconButton sx={btn} onClick={() => setEditing(true)} title={L("Переименовать", "Rename")}>
          <EditRounded fontSize="small" />
        </IconButton>
        <IconButton sx={btn} disabled={i === 0} onClick={() => move(-1)} title={L("Выше", "Move up")}>
          <ArrowUpwardRounded fontSize="small" />
        </IconButton>
        <IconButton sx={btn} disabled={i === count - 1} onClick={() => move(1)} title={L("Ниже", "Move down")}>
          <ArrowDownwardRounded fontSize="small" />
        </IconButton>
        <IconButton
          sx={{ ...btn, color: c.error }}
          disabled={count <= 1}
          onClick={() =>
            updateConfig((x) => {
              x.clocks.zones = x.clocks.zones.filter((q) => q.id !== z.id);
              if (x.clocks.activeId === z.id) x.clocks.activeId = x.clocks.zones[0].id;
            })
          }
          title={L("Удалить", "Delete")}
        >
          <DeleteOutlineRounded fontSize="small" />
        </IconButton>
      </Box>

      <Box sx={{ textAlign: "right", flexShrink: 0, minWidth: 110 }}>
        <Typography sx={{ fontSize: 28, fontWeight: 400, lineHeight: 1.1, fontVariantNumeric: "tabular-nums" }}>{timeText(now, z, cfg.taskbar.hour12, false)}</Typography>
        <Typography variant="caption" sx={{ color: c.onSurfaceVariant }}>
          {dateText(now, z, locale())}
        </Typography>
      </Box>
    </Box>
  );
}

export default function PlannerZones({ cfg }: { cfg: Config }) {
  const c = useTheme().md;
  const now = useNow();
  const zones = cfg.clocks.zones;
  const [input, setInput] = useState("");
  const options = useMemo<ZoneOption[]>(() => {
    const d = new Date();
    const list: ZoneOption[] = [{ tz: "local", city: L("Это устройство", "This device"), label: `${cityName(LOCAL_TZ)} · ${utcShort(offsetMinutes(d, LOCAL_TZ))}` }];
    for (const tz of allTimeZones()) {
      const country = countryName(tz);
      const city = cityName(tz);
      list.push({ tz, city, label: `${country && country !== city ? `${country} · ` : ""}${utcShort(offsetMinutes(d, tz))}` });
    }
    return list;
  }, []);

  const add = (o: ZoneOption | null) => {
    if (!o) return;
    updateConfig((x) => void x.clocks.zones.push({ id: `z-${Date.now().toString(36)}`, timeZone: o.tz, label: "" }));
    setInput("");
  };

  return (
    <Box sx={{ maxWidth: 760, mx: "auto", display: "flex", flexDirection: "column", gap: 2 }}>
      <Autocomplete
        options={options}
        value={null}
        inputValue={input}
        onInputChange={(_, v) => setInput(v)}
        onChange={(_, v) => add(v)}
        getOptionLabel={(o) => o.city}
        filterOptions={(opts, st) => {
          const q = st.inputValue.trim().toLowerCase();
          const hit = q ? opts.filter((o) => o.city.toLowerCase().includes(q) || o.label.toLowerCase().includes(q) || o.tz.toLowerCase().includes(q)) : opts;
          return hit.slice(0, 60);
        }}
        isOptionEqualToValue={(a, b) => a.tz === b.tz}
        renderOption={(props, o) => {
          const { key, ...rest } = props as typeof props & { key: string };
          return (
            <li key={key} {...rest}>
              <Typography variant="body2" sx={{ fontWeight: 500 }}>
                {o.city}
              </Typography>
              <Typography variant="body2" sx={{ color: c.onSurfaceVariant, ml: 0.75 }}>
                — {o.label}
              </Typography>
            </li>
          );
        }}
        renderInput={(params) => (
          <TextField
            {...params}
            size="small"
            placeholder={L("Добавить город: Токио, Нью-Йорк, UTC…", "Add a city: Tokyo, New York, UTC…")}
            slotProps={{
              input: {
                ...params.InputProps,
                startAdornment: <SearchRounded sx={{ color: c.onSurfaceVariant, ml: 0.5 }} />,
                sx: { borderRadius: "12px", bgcolor: c.surfaceContainerLow },
              },
            }}
          />
        )}
      />

      <Box>
        <Typography sx={{ fontSize: 13, fontWeight: 600, color: c.onSurfaceVariant, mb: 1 }}>{L("Часы в капсуле", "Clocks in the capsule")}</Typography>
        <Box sx={{ borderRadius: "12px", bgcolor: c.surfaceContainerLow, border: `1px solid ${c.outlineVariant}`, overflow: "hidden" }}>
          {zones.map((z, i) => (
            <ZoneRow key={z.id} z={z} i={i} count={zones.length} cfg={cfg} now={now} />
          ))}
        </Box>
        <Typography variant="caption" sx={{ display: "block", mt: 1, color: c.onSurfaceVariant }}>
          {L("Основной пояс показывается в капсуле первым; колесо мыши над часами переключает пояса.", "The main zone is shown first in the capsule; the mouse wheel over the clock switches zones.")}
        </Typography>
      </Box>
    </Box>
  );
}
