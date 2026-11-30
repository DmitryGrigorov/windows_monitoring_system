// "Main time zone" of the widget clock: any city, independent of the Windows time zone.
// The choice is stored as the active zone of `clocks` (added to the list when it is not there yet),
// so the capsule, the time card and the planner all follow it.
import { useMemo } from "react";
import { Autocomplete, Box, TextField, Typography, useTheme } from "@mui/material";
import type { Config } from "../config";
import { L } from "../i18n";
import { updateConfig, useNow } from "../store";
import { activeZone, timeText } from "../band/zones";
import { cityName, countryName } from "../wc/cities";
import { allTimeZones, LOCAL_TZ, offsetMinutes } from "../wc/time";

interface ZoneOption {
  tz: string;
  city: string;
  label: string;
}

/** «UTC+3», «UTC−3:30», «UTC» */
function utcShort(min: number): string {
  if (!min) return "UTC";
  const a = Math.abs(min);
  return `UTC${min > 0 ? "+" : "−"}${Math.floor(a / 60)}${a % 60 ? `:${String(a % 60).padStart(2, "0")}` : ""}`;
}

export function MainZonePicker({ cfg }: { cfg: Config }) {
  const c = useTheme().md;
  const now = useNow();
  const options = useMemo<ZoneOption[]>(() => {
    const d = new Date();
    const list: ZoneOption[] = [{ tz: "local", city: L("Как в Windows", "Same as Windows"), label: `${cityName(LOCAL_TZ)} · ${utcShort(offsetMinutes(d, LOCAL_TZ))}` }];
    for (const tz of allTimeZones()) {
      const country = countryName(tz);
      const city = cityName(tz);
      list.push({ tz, city, label: `${country && country !== city ? `${country} · ` : ""}${utcShort(offsetMinutes(d, tz))}` });
    }
    return list;
  }, []);
  const az = activeZone(cfg);
  const value = options.find((o) => o.tz === az.timeZone) ?? options[0];
  const system = az.timeZone === "local";

  const pick = (o: ZoneOption | null) => {
    if (!o) return;
    updateConfig((x) => {
      let z = x.clocks.zones.find((q) => q.timeZone === o.tz);
      if (!z) {
        z = { id: `z-${Date.now().toString(36)}`, timeZone: o.tz, label: "" };
        x.clocks.zones.unshift(z);
      }
      x.clocks.activeId = z.id;
    });
  };

  return (
    <Box sx={{ mb: 1 }}>
      <Autocomplete
        options={options}
        value={value}
        onChange={(_, v) => pick(v)}
        disableClearable
        getOptionLabel={(o) => o.city}
        filterOptions={(opts, st) => {
          const q = st.inputValue.trim().toLowerCase();
          // The current value is shown as the input text: do not filter by it, list everything.
          const hit = q && q !== value.city.toLowerCase() ? opts.filter((o) => o.city.toLowerCase().includes(q) || o.label.toLowerCase().includes(q) || o.tz.toLowerCase().includes(q)) : opts;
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
        renderInput={(params) => <TextField {...params} size="small" label={L("Основной часовой пояс", "Main time zone")} placeholder={L("Город: Москва, Токио, UTC…", "City: Moscow, Tokyo, UTC…")} />}
      />
      <Typography variant="caption" color="text.secondary" component="div" sx={{ mt: 0.5 }}>
        {system
          ? L(`Сейчас часы идут по времени Windows: ${timeText(now, az, cfg.taskbar.hour12, false)}.`, `The clock follows Windows time now: ${timeText(now, az, cfg.taskbar.hour12, false)}.`)
          : L(
              `Часы виджета: ${timeText(now, az, cfg.taskbar.hour12, false)} · в Windows: ${timeText(now, { id: "", timeZone: "local", label: "" }, cfg.taskbar.hour12, false)}. Время системы не меняется.`,
              `Widget clock: ${timeText(now, az, cfg.taskbar.hour12, false)} · Windows: ${timeText(now, { id: "", timeZone: "local", label: "" }, cfg.taskbar.hour12, false)}. The system time is not changed.`,
            )}
      </Typography>
    </Box>
  );
}
