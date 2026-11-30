import { type KeyboardEvent, ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  Alert,
  Box,
  Button,
  Chip,
  FormControl,
  IconButton,
  InputLabel,
  MenuItem,
  Paper,
  Select,
  Slider,
  Stack,
  Switch,
  TextField,
  ToggleButton,
  ToggleButtonGroup,
  Tooltip,
  Typography,
  alpha,
  useTheme,
} from "@mui/material";
import DragIndicatorIcon from "@mui/icons-material/DragIndicator";
import TuneIcon from "@mui/icons-material/Tune";
import PaletteIcon from "@mui/icons-material/Palette";
import TextFieldsIcon from "@mui/icons-material/TextFields";
import KeyboardIcon from "@mui/icons-material/Keyboard";
import AdminPanelSettingsIcon from "@mui/icons-material/AdminPanelSettings";
import CheckCircleIcon from "@mui/icons-material/CheckCircle";
import ErrorOutlineIcon from "@mui/icons-material/ErrorOutline";
import FileUploadIcon from "@mui/icons-material/FileUpload";
import FileDownloadIcon from "@mui/icons-material/FileDownload";
import RestartAltIcon from "@mui/icons-material/RestartAlt";
import ListAltIcon from "@mui/icons-material/ListAlt";
import ViewDayIcon from "@mui/icons-material/ViewDay";
import ChatBubbleOutlineIcon from "@mui/icons-material/ChatBubbleOutline";
import EventIcon from "@mui/icons-material/Event";
import { TaskbarPreview, TaskbarTab, TooltipTab } from "./TaskbarTabs";
import PlannerTab from "./PlannerTab";
import { useUpdateState } from "../planner/Notify";
import { DndContext, closestCenter, PointerSensor, useSensor, useSensors, DragEndEvent } from "@dnd-kit/core";
import { SortableContext, useSortable, verticalListSortingStrategy, arrayMove } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { invoke } from "@tauri-apps/api/core";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Config, DEFAULT_CONFIG, FONTS, HtopKeys, metricLabel, MetricId, normalizeConfig, PALETTES } from "../config";
import { L, tb, type Lang } from "../i18n";
import { replaceConfig, updateConfig, useConfig, useHistory, useMetrics } from "../store";
import { tonalPalette } from "../theme";
import { OverlayContent } from "../overlay/Overlay";

// ---------------------------------------------------------------- helpers

export function Card({ title, subtitle, children, action }: { title: string; subtitle?: string; children: ReactNode; action?: ReactNode }) {
  const t = useTheme();
  return (
    <Paper elevation={0} sx={{ p: 2.5, borderRadius: 4, bgcolor: t.md.surfaceContainerLow, border: `1px solid ${t.md.outlineVariant}` }}>
      <Stack direction="row" alignItems="flex-start" sx={{ mb: 1.5 }}>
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
      {children}
    </Paper>
  );
}

export function SliderRow({ label, value, min, max, step = 1, unit = "", onChange, format }: { label: string; value: number; min: number; max: number; step?: number; unit?: string; onChange: (v: number) => void; format?: (v: number) => string }) {
  return (
    <Box sx={{ display: "grid", gridTemplateColumns: "180px 1fr 64px", alignItems: "center", gap: 2 }}>
      <Typography variant="body2">{label}</Typography>
      <Slider size="small" value={value} min={min} max={max} step={step} onChange={(_, v) => onChange(v as number)} />
      <Typography variant="body2" sx={{ textAlign: "right", fontVariantNumeric: "tabular-nums" }}>
        {format ? format(value) : `${value}${unit}`}
      </Typography>
    </Box>
  );
}

export function SwitchRow({ label, hint, checked, onChange }: { label: string; hint?: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <Stack direction="row" alignItems="center" sx={{ py: 0.5 }}>
      <Box sx={{ flex: 1 }}>
        <Typography variant="body2">{label}</Typography>
        {hint && (
          <Typography variant="caption" color="text.secondary">
            {hint}
          </Typography>
        )}
      </Box>
      <Switch checked={checked} onChange={(e) => onChange(e.target.checked)} />
    </Stack>
  );
}

/** Captures a global accelerator, e.g. "Ctrl+Shift+O". */
function HotkeyField({ label, value, onChange, single }: { label: string; value: string; onChange: (v: string) => void; single?: boolean }) {
  const [rec, setRec] = useState(false);
  return (
    <TextField
      size="small"
      label={label}
      value={rec ? L("Нажмите сочетание…", "Press a key combination…") : value || "—"}
      onFocus={() => setRec(true)}
      onBlur={() => setRec(false)}
      onKeyDown={(e) => {
        e.preventDefault();
        if (e.key === "Escape") return (e.target as HTMLElement).blur();
        if (e.key === "Backspace" || e.key === "Delete") {
          onChange("");
          return (e.target as HTMLElement).blur();
        }
        if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
        const key = e.key === " " ? "Space" : e.key.length === 1 ? (single ? e.key : e.key.toUpperCase()) : e.key;
        const combo = single ? key : [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super", key].filter(Boolean).join("+");
        onChange(combo);
        (e.target as HTMLElement).blur();
      }}
      slotProps={{ input: { readOnly: true, sx: { fontFamily: "Roboto Mono, monospace", cursor: "pointer" } } }}
      fullWidth
    />
  );
}

function SortableMetric({ id, visible, onToggle }: { id: MetricId; visible: boolean; onToggle: (v: boolean) => void }) {
  const t = useTheme();
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({ id });
  return (
    <Box
      ref={setNodeRef}
      style={{ transform: CSS.Transform.toString(transform), transition }}
      sx={{ display: "flex", alignItems: "center", gap: 1, py: 0.25, px: 1, borderRadius: 2, bgcolor: isDragging ? t.md.secondaryContainer : "transparent", zIndex: isDragging ? 2 : 0, position: "relative" }}
    >
      <IconButton size="small" {...attributes} {...listeners} sx={{ cursor: "grab" }}>
        <DragIndicatorIcon fontSize="small" />
      </IconButton>
      <Typography variant="body2" sx={{ flex: 1 }}>
        {metricLabel(id)}
      </Typography>
      <Switch size="small" checked={visible} onChange={(e) => onToggle(e.target.checked)} />
    </Box>
  );
}

// ---------------------------------------------------------------- tabs

type AutoLevel = Config["profile"]["auto"]["desktopLevel"];
function AutoLevelSelect({ label, value, onChange }: { label: string; value: AutoLevel; onChange: (v: AutoLevel) => void }) {
  return (
    <FormControl size="small" sx={{ minWidth: 200 }}>
      <InputLabel>{label}</InputLabel>
      <Select label={label} value={value} onChange={(e) => onChange(Number(e.target.value) as AutoLevel)}>
        <MenuItem value={1}>1 · FPS</MenuItem>
        <MenuItem value={2}>{L("2 · Лента SteamOS", "2 · SteamOS bar")}</MenuItem>
        <MenuItem value={3}>{L("3 · Компактный", "3 · Compact")}</MenuItem>
        <MenuItem value={4}>{L("4 · Дашборд", "4 · Dashboard")}</MenuItem>
      </Select>
    </FormControl>
  );
}

function ProfilesTab({ cfg }: { cfg: Config }) {
  const m = useMetrics();
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 4 } }));
  const preset = cfg.profile.custom ? "custom" : String(cfg.profile.level);
  const onDragEnd = (e: DragEndEvent) => {
    if (!e.over || e.active.id === e.over.id) return;
    updateConfig((c) => {
      const from = c.metrics.findIndex((x) => x.id === e.active.id);
      const to = c.metrics.findIndex((x) => x.id === e.over!.id);
      c.metrics = arrayMove(c.metrics, from, to);
    });
  };
  const S = m?.sensors;
  const sensorChip = (ok: boolean | undefined, label: string, hint: string) => (
    <Tooltip title={hint}>
      <Chip icon={ok ? <CheckCircleIcon /> : <ErrorOutlineIcon />} color={ok ? "success" : "default"} variant={ok ? "filled" : "outlined"} label={label} />
    </Tooltip>
  );
  return (
    <Stack spacing={2}>
      <Card title={L("Профиль оверлея", "Overlay profile")} subtitle={L("Уровни детализации в стиле SteamOS / MangoHud. Горячая клавиша циклически переключает Выкл → 1 → 2 → 3 → 4.", "SteamOS / MangoHud-style detail levels. The hotkey cycles Off → 1 → 2 → 3 → 4.")}>
        <ToggleButtonGroup
          exclusive
          value={preset}
          onChange={(_, v) => {
            if (!v) return;
            updateConfig((c) => {
              if (v === "custom") {
                c.profile.custom = true;
                if (c.profile.level < 3) c.profile.level = 3;
              } else {
                c.profile.custom = false;
                c.profile.level = Number(v) as Config["profile"]["level"];
              }
            });
          }}
          sx={{ flexWrap: "wrap", gap: 1, "& .MuiToggleButton-root": { border: "1px solid", borderRadius: "20px !important", px: 2 } }}
        >
          <ToggleButton value="0">{L("Выкл", "Off")}</ToggleButton>
          <ToggleButton value="1">1 · FPS</ToggleButton>
          <ToggleButton value="2">{L("2 · Лента SteamOS", "2 · SteamOS bar")}</ToggleButton>
          <ToggleButton value="3">{L("3 · Компактный", "3 · Compact")}</ToggleButton>
          <ToggleButton value="4">{L("4 · Дашборд", "4 · Dashboard")}</ToggleButton>
          <ToggleButton value="custom">{L("Кастомный", "Custom")}</ToggleButton>
        </ToggleButtonGroup>
        {cfg.profile.level === 1 && (
          <FormControl size="small" sx={{ mt: 2, minWidth: 260 }}>
            <InputLabel>{L("Метрика уровня 1", "Level 1 metric")}</InputLabel>
            <Select label={L("Метрика уровня 1", "Level 1 metric")} value={cfg.profile.level1Metric} onChange={(e) => updateConfig((c) => (c.profile.level1Metric = e.target.value as Config["profile"]["level1Metric"]))}>
              <MenuItem value="fps">{L("FPS (если нет игры — CPU)", "FPS (CPU if no game is running)")}</MenuItem>
              <MenuItem value="cpu">{L("Загрузка CPU", "CPU load")}</MenuItem>
              <MenuItem value="gpu">{L("Загрузка GPU", "GPU load")}</MenuItem>
            </Select>
          </FormControl>
        )}
      </Card>

      <Card
        title={L("Автопереключение уровня", "Auto level switching")}
        subtitle={L(
          "Пока активен рабочий стол — подробный уровень, как только активно приложение или игра — компактный. Переключается после двух одинаковых замеров (~0,8 с); панель задач, «Пуск» и Alt+Tab не учитываются.",
          "While the desktop is active — a detailed level; as soon as an app or game is active — a compact one. Switches after two equal samples (~0.8 s); the taskbar, Start and Alt+Tab are ignored.",
        )}
      >
        <SwitchRow label={L("Переключать уровень по активному окну", "Switch level by the active window")} checked={cfg.profile.auto.enabled} onChange={(v) => updateConfig((c) => (c.profile.auto.enabled = v))} />
        {cfg.profile.auto.enabled && (
          <Stack direction="row" spacing={2} sx={{ mt: 1, flexWrap: "wrap", rowGap: 2 }}>
            <AutoLevelSelect label={L("Рабочий стол", "Desktop")} value={cfg.profile.auto.desktopLevel} onChange={(v) => updateConfig((c) => (c.profile.auto.desktopLevel = v))} />
            <AutoLevelSelect label={L("Приложение / игра", "App / game")} value={cfg.profile.auto.appLevel} onChange={(v) => updateConfig((c) => (c.profile.auto.appLevel = v))} />
            <FormControl size="small" sx={{ minWidth: 320 }}>
              <InputLabel>{L("Когда считать, что активно приложение", "When an app counts as active")}</InputLabel>
              <Select label={L("Когда считать, что активно приложение", "When an app counts as active")} value={cfg.profile.auto.trigger} onChange={(e) => updateConfig((c) => (c.profile.auto.trigger = e.target.value as "any" | "covered"))}>
                <MenuItem value="covered">{L("Только если окно перекрывает оверлей", "Only if its window overlaps the overlay")}</MenuItem>
                <MenuItem value="any">{L("Любое активное окно", "Any active window")}</MenuItem>
              </Select>
            </FormControl>
          </Stack>
        )}
      </Card>

      <Card title={L("Метрики и порядок", "Metrics and order")} subtitle={L("Перетаскивайте строки, чтобы изменить порядок. Любое изменение видимости включает «Кастомный» профиль.", "Drag rows to reorder. Any visibility change switches to the “Custom” profile.")} action={<Chip size="small" label={cfg.profile.custom ? L("Кастомный", "Custom") : L("Пресет", "Preset")} color={cfg.profile.custom ? "primary" : "default"} />}>
        <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={onDragEnd}>
          <SortableContext items={cfg.metrics.map((x) => x.id)} strategy={verticalListSortingStrategy}>
            {cfg.metrics.map((x) => (
              <SortableMetric
                key={x.id}
                id={x.id}
                visible={x.visible}
                onToggle={(v) =>
                  updateConfig((c) => {
                    c.metrics.find((y) => y.id === x.id)!.visible = v;
                    c.profile.custom = true;
                    if (c.profile.level < 2) c.profile.level = 3;
                  })
                }
              />
            ))}
          </SortableContext>
        </DndContext>
      </Card>

      <Card title={L("CPU в стиле htop", "htop-style CPU")}>
        <SwitchRow
          label={L("Цветовая разбивка загрузки ядер", "Color-coded per-core load breakdown")}
          hint={L("Зелёный — user, красный — kernel, бирюзовый — I/O · DPC · прерывания, синий — low priority", "Green — user, red — kernel, teal — I/O · DPC · interrupts, blue — low priority")}
          checked={cfg.cpu.coreBreakdown}
          onChange={(v) => updateConfig((c) => (c.cpu.coreBreakdown = v))}
        />
      </Card>

      <Card title={L("Цветовые пороги", "Color thresholds")}>
        <Stack spacing={1}>
          <SliderRow label={L("Температура: жёлтый от", "Temperature: yellow from")} value={cfg.thresholds.tempWarn} min={40} max={100} unit="°C" onChange={(v) => updateConfig((c) => (c.thresholds.tempWarn = Math.min(v, c.thresholds.tempCrit - 1)))} />
          <SliderRow label={L("Температура: красный от", "Temperature: red from")} value={cfg.thresholds.tempCrit} min={50} max={110} unit="°C" onChange={(v) => updateConfig((c) => (c.thresholds.tempCrit = Math.max(v, c.thresholds.tempWarn + 1)))} />
          <SliderRow label={L("Высокая загрузка CPU", "High CPU load")} value={cfg.thresholds.loadWarn} min={50} max={100} unit="%" onChange={(v) => updateConfig((c) => (c.thresholds.loadWarn = v))} />
          <SliderRow label={L("Статтер: кадр длиннее медианы в", "Stutter: frame longer than median by")} value={cfg.thresholds.stutterFactor} min={1.2} max={3} step={0.1} format={(v) => `×${v.toFixed(1)}`} onChange={(v) => updateConfig((c) => (c.thresholds.stutterFactor = v))} />
        </Stack>
      </Card>

      <Card
        title={L("Датчики", "Sensors")}
        subtitle={L("Температуры CPU/NVMe и мощность в W берутся из AIDA64 (Настройки → Аппаратный мониторинг → Внешние приложения → «Включить общую память») или из запущенного LibreHardwareMonitor. FPS и сеть по процессам — права администратора (ETW).", "CPU/NVMe temperatures and power in W come from AIDA64 (Preferences → Hardware Monitoring → External Applications → “Enable shared memory”) or from a running LibreHardwareMonitor. FPS and per-process network need administrator rights (ETW).")}
        action={
          !S?.elevated && (
            <Button startIcon={<AdminPanelSettingsIcon />} variant="outlined" onClick={() => invoke("relaunch_as_admin")}>
              {L("Перезапуск от администратора", "Restart as administrator")}
            </Button>
          )
        }
      >
        <Stack direction="row" spacing={1} sx={{ flexWrap: "wrap", rowGap: 1 }}>
          {sensorChip(S?.etw, "FPS / Frametime (ETW)", L("PresentMon-подобный захват событий DXGI/D3D9 Present", "PresentMon-like capture of DXGI/D3D9 Present events"))}
          {sensorChip(S?.nvml, "NVIDIA NVML", L("Загрузка, частоты, температура, вентилятор и мощность GPU", "GPU load, clocks, temperature, fan and power"))}
          {sensorChip(S?.lhm, "AIDA64 / LibreHardwareMonitor", L("Температура/мощность CPU, Hot Spot, RPM, NVMe", "CPU temperature/power, Hot Spot, RPM, NVMe"))}
          {sensorChip(S?.elevated, L("Администратор", "Administrator"), L("Нужен для ETW-сессий", "Required for ETW sessions"))}
        </Stack>
      </Card>
    </Stack>
  );
}

function ThemeTab({ cfg }: { cfg: Config }) {
  const t = useTheme();
  const dark = t.palette.mode === "dark";
  const tones = tonalPalette(cfg.theme.mode === "steamos" ? "#1A9FFF" : cfg.theme.seed, dark);
  const th = cfg.theme;
  return (
    <Stack spacing={2}>
      <Card title={L("Режим темы", "Theme mode")}>
        <ToggleButtonGroup exclusive value={th.mode} onChange={(_, v) => v && updateConfig((c) => (c.theme.mode = v))} sx={{ gap: 1, "& .MuiToggleButton-root": { border: "1px solid", borderRadius: "20px !important", px: 2 } }}>
          <ToggleButton value="light">{L("Светлая", "Light")}</ToggleButton>
          <ToggleButton value="dark">{L("Тёмная", "Dark")}</ToggleButton>
          <ToggleButton value="system">{L("Системная (Windows)", "System (Windows)")}</ToggleButton>
          <ToggleButton value="taskbar">{L("Как панель задач", "Like the taskbar")}</ToggleButton>
          <ToggleButton value="steamos">SteamOS Dark</ToggleButton>
        </ToggleButtonGroup>
      </Card>
      <Card title={L("Цвет акцента", "Accent colour")} subtitle={L("Тональная палитра MD3 генерируется из исходного цвета (HCT).", "The MD3 tonal palette is generated from the source color (HCT).")}>
        <Stack direction="row" spacing={1} sx={{ flexWrap: "wrap", rowGap: 1, mb: 2 }} alignItems="center">
          {PALETTES.map((p) => (
            <Chip
              key={p.name}
              label={p.name}
              onClick={() => updateConfig((c) => (c.theme.seed = p.seed))}
              variant={th.seed.toLowerCase() === p.seed.toLowerCase() ? "filled" : "outlined"}
              avatar={<Box sx={{ width: 18, height: 18, borderRadius: "50%", bgcolor: p.seed, ml: "6px !important" }} />}
            />
          ))}
          <Tooltip title={L("Свой цвет", "Custom color")}>
            <Box component="label" sx={{ display: "flex", alignItems: "center", gap: 1, ml: 1, cursor: "pointer" }}>
              <input type="color" value={th.seed} onChange={(e) => updateConfig((c) => (c.theme.seed = e.target.value))} style={{ width: 36, height: 36, border: "none", background: "none", cursor: "pointer" }} />
              <Typography variant="body2" sx={{ fontFamily: "Roboto Mono, monospace" }}>
                {th.seed.toUpperCase()}
              </Typography>
            </Box>
          </Tooltip>
        </Stack>
        <Box sx={{ display: "flex", borderRadius: 3, overflow: "hidden", height: 36 }}>
          {tones.map((c, i) => (
            <Tooltip key={i} title={`T${[0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 95, 99, 100][i]} ${c}`}>
              <Box sx={{ flex: 1, bgcolor: c }} />
            </Tooltip>
          ))}
        </Box>
      </Card>
      <Card title={L("Прозрачность и стекло", "Transparency and glass")}>
        <Stack spacing={1}>
          <SliderRow label={L("Непрозрачность фона", "Background opacity")} value={Math.round(th.bgOpacity * 100)} min={0} max={100} unit="%" onChange={(v) => updateConfig((c) => (c.theme.bgOpacity = v / 100))} />
          <SliderRow label={L("Непрозрачность текста и графиков", "Text and graph opacity")} value={Math.round(th.contentOpacity * 100)} min={20} max={100} unit="%" onChange={(v) => updateConfig((c) => (c.theme.contentOpacity = v / 100))} />
          <SliderRow label={L("Размытие (Blur)", "Blur")} value={th.blur} min={0} max={40} unit=" px" onChange={(v) => updateConfig((c) => (c.theme.blur = v))} />
          <SliderRow label={L("Тень / контур текста", "Text shadow / outline")} value={Math.round(th.textShadow * 100)} min={0} max={100} unit="%" onChange={(v) => updateConfig((c) => (c.theme.textShadow = v / 100))} />
          <SwitchRow label={L("Системный Acrylic Windows", "Native Windows Acrylic")} hint={L("Настоящее размытие рабочего стола под окном оверлея (DWM). CSS blur размывает только содержимое самого окна.", "True blur of the desktop behind the overlay window (DWM). CSS blur only blurs the window’s own content.")} checked={th.acrylic} onChange={(v) => updateConfig((c) => (c.theme.acrylic = v))} />
        </Stack>
      </Card>
    </Stack>
  );
}

function LayoutTab({ cfg }: { cfg: Config }) {
  const lay = cfg.layout;
  const set = <K extends keyof Config["layout"]>(k: K) => (v: Config["layout"][K]) => updateConfig((c) => (c.layout[k] = v));
  return (
    <Stack spacing={2}>
      <Card title={L("Шрифт", "Font")}>
        <Stack spacing={1.5}>
          <FormControl size="small" sx={{ maxWidth: 320 }}>
            <InputLabel>{L("Шрифт", "Font")}</InputLabel>
            <Select label={L("Шрифт", "Font")} value={lay.font} onChange={(e) => set("font")(e.target.value)}>
              {FONTS.map((f) => (
                <MenuItem key={f} value={f} sx={{ fontFamily: `"${f}"` }}>
                  {f}
                </MenuItem>
              ))}
            </Select>
          </FormControl>
          <SliderRow label={L("Размер шрифта", "Font size")} value={lay.fontSize} min={9} max={22} unit=" px" onChange={set("fontSize")} />
        </Stack>
      </Card>
      <Card title={L("Компоновка", "Layout")}>
        <Stack spacing={1}>
          <SliderRow label={L("Толщина линий графиков", "Graph line width")} value={lay.strokeWidth} min={0.5} max={4} step={0.1} format={(v) => v.toFixed(1)} onChange={set("strokeWidth")} />
          <SliderRow label={L("Внутренний отступ", "Inner padding")} value={lay.padding} min={2} max={28} unit=" px" onChange={set("padding")} />
          <SliderRow label={L("Промежуток между блоками", "Gap between blocks")} value={lay.gap} min={0} max={24} unit=" px" onChange={set("gap")} />
          <SliderRow label={L("Скругление углов", "Corner radius")} value={lay.radius} min={0} max={32} unit=" px" onChange={set("radius")} />
        </Stack>
      </Card>
      <Card title={L("Привязка к экрану", "Screen anchor")} subtitle={L("Перетаскивание оверлея мышью переключает привязку на «Свободно».", "Dragging the overlay with the mouse switches the anchor to “Free”.")}>
        <ToggleButtonGroup exclusive value={lay.anchor} onChange={(_, v) => v && updateConfig((c) => ((c.layout.anchor = v), (c.layout.freeX = null), (c.layout.freeY = null)))} sx={{ flexWrap: "wrap", gap: 1, "& .MuiToggleButton-root": { border: "1px solid", borderRadius: "20px !important" } }}>
          <ToggleButton value="top-left">{L("↖ Верх-лево", "↖ Top left")}</ToggleButton>
          <ToggleButton value="top-center">{L("⬆ Лента сверху", "⬆ Top bar")}</ToggleButton>
          <ToggleButton value="top-right">{L("↗ Верх-право", "↗ Top right")}</ToggleButton>
          <ToggleButton value="bottom-left">{L("↙ Низ-лево", "↙ Bottom left")}</ToggleButton>
          <ToggleButton value="bottom-right">{L("↘ Низ-право", "↘ Bottom right")}</ToggleButton>
          <ToggleButton value="free">{L("Свободно", "Free")}</ToggleButton>
        </ToggleButtonGroup>
        <Stack spacing={1} sx={{ mt: 2 }}>
          <SliderRow label={L("Отступ X", "Offset X")} value={lay.offsetX} min={0} max={200} unit=" px" onChange={set("offsetX")} />
          <SliderRow label={L("Отступ Y", "Offset Y")} value={lay.offsetY} min={0} max={200} unit=" px" onChange={set("offsetY")} />
          <SwitchRow label={L("Уровень 2: лента во всю ширину экрана", "Level 2: full-screen-width bar")} checked={lay.barFullWidth} onChange={set("barFullWidth")} />
        </Stack>
      </Card>
    </Stack>
  );
}

const htopKeyLabels = (): [keyof HtopKeys, string][] => [
  ["search", L("Поиск (F3)", "Search (F3)")],
  ["filter", L("Фильтр (F4)", "Filter (F4)")],
  ["tree", L("Дерево / список (F5)", "Tree / list (F5)")],
  ["sort", L("Сортировка и колонки (F6)", "Sort and columns (F6)")],
  ["priorityUp", L("Приоритет выше (F7)", "Raise priority (F7)")],
  ["priorityDown", L("Приоритет ниже (F8)", "Lower priority (F8)")],
  ["kill", L("Завершить (F9)", "Terminate (F9)")],
  ["mark", L("Отметить (Space)", "Mark (Space)")],
  ["affinity", "Affinity (a)"],
  ["inspector", L("Сокеты и файлы (l)", "Sockets and files (l)")],
  ["environment", L("Окружение (e)", "Environment (e)")],
];

/** AIDA64 as the CPU temperature / power source (see src-tauri/src/metrics/aida.rs). */
function AidaCard({ cfg }: { cfg: Config }) {
  const [running, setRunning] = useState<boolean | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  useEffect(() => {
    const check = () => invoke<boolean>("aida_running").then(setRunning).catch(() => setRunning(null));
    check();
    const id = window.setInterval(check, 3000);
    return () => window.clearInterval(id);
  }, []);
  const a = cfg.system.aida;
  return (
    <Card
      title="AIDA64"
      subtitle={L(
        "Источник температуры и мощности CPU и FPS из RTSS. В AIDA64 должна быть включена общая память: Preferences → Hardware Monitoring → External Applications → Enable shared memory.",
        "Source of CPU temperature and power, and of FPS from RTSS. Shared memory must be enabled in AIDA64: Preferences → Hardware Monitoring → External Applications → Enable shared memory.",
      )}
      action={<Chip size="small" label={running == null ? "…" : running ? L("запущена", "running") : L("не запущена", "not running")} color={running ? "success" : "default"} />}
    >
      <SwitchRow label={L("Запускать AIDA64 вместе с Material HUD, если она не запущена", "Start AIDA64 with Material HUD if it isn't running")} checked={a.autostart} onChange={(v) => updateConfig((c) => (c.system.aida.autostart = v))} />
      <Stack direction="row" spacing={1} sx={{ mt: 1, alignItems: "center" }}>
        <TextField
          size="small"
          fullWidth
          label={L("Путь к AIDA64", "AIDA64 path")}
          placeholder={L("пусто — папка aida рядом с Material HUD", "empty — the aida folder next to Material HUD")}
          slotProps={{ inputLabel: { shrink: true } }}
          value={a.path}
          onChange={(e) => updateConfig((c) => (c.system.aida.path = e.target.value))}
        />
        <Button
          variant="outlined"
          onClick={async () => {
            const f = await openDialog({ multiple: false, filters: [{ name: "AIDA64", extensions: ["exe"] }] });
            if (typeof f === "string") updateConfig((c) => (c.system.aida.path = f));
          }}
        >
          {L("Обзор…", "Browse…")}
        </Button>
        <Button
          variant="contained"
          disabled={!!running}
          onClick={() =>
            invoke("launch_aida")
              .then(() => setMsg(L("AIDA64 запускается…", "AIDA64 is starting…")))
              .catch((e) => setMsg(tb(String(e))))
          }
          sx={{ whiteSpace: "nowrap" }}
        >
          {L("Запустить", "Start")}
        </Button>
      </Stack>
      {msg && (
        <Typography variant="caption" color="text.secondary" component="div" sx={{ mt: 0.75 }}>
          {msg}
        </Typography>
      )}
    </Card>
  );
}

function UpdatesCard({ cfg }: { cfg: Config }) {
  const st = useUpdateState();
  const u = cfg.system.updates;
  const when = st?.checkedAt ? new Date(st.checkedAt).toLocaleString(L("ru-RU", "en-US"), { dateStyle: "short", timeStyle: "short" }) : null;
  let status: string;
  if (!st) status = "";
  else if (st.checking) status = L("Проверяю…", "Checking…");
  else if (st.error && !st.latest) status = `${L("Не удалось проверить", "Check failed")}: ${st.error}`;
  else if (!st.latest) status = L("Ещё не проверялось", "Not checked yet");
  else if (st.newer) status = `${L("Доступна версия", "Version available")} ${st.latest}${st.latest === u.skipped ? ` (${L("пропущена", "skipped")})` : ""}`;
  else status = L("Установлена последняя версия", "You have the latest version");
  return (
    <Card
      title={L("Обновления", "Updates")}
      subtitle={L(
        "Material HUD только сообщает о новой версии на GitHub: ничего не скачивает и не устанавливает сам. Обращается лишь к api.github.com.",
        "Material HUD only tells you about a new version on GitHub: it never downloads or installs anything itself. It only contacts api.github.com.",
      )}
    >
      <SwitchRow label={L("Проверять новые версии (при запуске и раз в 6 часов)", "Check for new versions (at start and every 6 hours)")} checked={u.check} onChange={(v) => updateConfig((c) => (c.system.updates.check = v))} />
      <Stack direction="row" spacing={1} alignItems="center" sx={{ mt: 1, flexWrap: "wrap" }}>
        <Button variant="outlined" disabled={!!st?.checking} onClick={() => invoke("update_check")}>
          {L("Проверить сейчас", "Check now")}
        </Button>
        {st?.newer && (
          <Button variant="contained" disableElevation onClick={() => invoke("update_open")}>
            {L("Открыть страницу релиза", "Open the release page")}
          </Button>
        )}
        {st?.newer && st.latest === u.skipped && <Button onClick={() => updateConfig((c) => (c.system.updates.skipped = ""))}>{L("Снова напоминать", "Remind me again")}</Button>}
      </Stack>
      <Typography variant="body2" color="text.secondary" sx={{ mt: 1 }}>
        {L("У вас", "You have")} v{st?.current ?? "…"}
        {status && ` · ${status}`}
        {when && ` · ${L("проверено", "checked")} ${when}`}
      </Typography>
    </Card>
  );
}

function SystemTab({ cfg }: { cfg: Config }) {
  const [info, setInfo] = useState<{ configPath: string; hotkeyErrors: string[]; version: string } | null>(null);
  const [msg, setMsg] = useState<{ text: string; error?: boolean } | null>(null);
  useEffect(() => {
    invoke<typeof info>("get_runtime_info").then(setInfo);
  }, [cfg.system.hotkeys]);
  const hk = (k: keyof Config["system"]["hotkeys"]) => (v: string) => updateConfig((c) => (c.system.hotkeys[k] = v));

  const exportCfg = async () => {
    const path = await saveDialog({ defaultPath: "material-hud-config.json", filters: [{ name: "JSON", extensions: ["json"] }] });
    if (!path) return;
    await invoke("export_config", { path })
      .then(() => setMsg({ text: `${L("Сохранено", "Saved")}: ${path}` }))
      .catch((e) => setMsg({ text: String(e), error: true }));
  };
  const importCfg = async () => {
    const path = await openDialog({ multiple: false, filters: [{ name: "JSON", extensions: ["json"] }] });
    if (!path || Array.isArray(path)) return;
    try {
      const v = await invoke<unknown>("import_config", { path });
      replaceConfig(normalizeConfig(v));
      setMsg({ text: L("Конфигурация импортирована", "Configuration imported") });
    } catch (e) {
      setMsg({ text: String(e), error: true });
    }
  };

  return (
    <Stack spacing={2}>
      <Card title={L("Язык интерфейса", "Interface language")}>
        <ToggleButtonGroup exclusive value={cfg.system.language} onChange={(_, v: Lang | null) => v && updateConfig((c) => (c.system.language = v))} sx={{ gap: 1, "& .MuiToggleButton-root": { border: "1px solid", borderRadius: "20px !important", px: 2 } }}>
          <ToggleButton value="ru">Русский</ToggleButton>
          <ToggleButton value="en">English</ToggleButton>
        </ToggleButtonGroup>
      </Card>

      <Card title={L("Глобальные горячие клавиши", "Global hotkeys")} subtitle={L("Кликните по полю и нажмите сочетание. Backspace — отключить.", "Click a field and press a key combination. Backspace disables it.")}>
        <Box sx={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 2 }}>
          <HotkeyField label={L("Переключить уровень оверлея (Выкл→1→2→3→4)", "Cycle overlay level (Off→1→2→3→4)")} value={cfg.system.hotkeys.cycleLevel} onChange={hk("cycleLevel")} />
          <HotkeyField label={L("Click-through вкл/выкл", "Toggle click-through")} value={cfg.system.hotkeys.toggleClickThrough} onChange={hk("toggleClickThrough")} />
          <HotkeyField label={L("Открыть настройки", "Open settings")} value={cfg.system.hotkeys.openSettings} onChange={hk("openSettings")} />
          <HotkeyField label={L("Диспетчер процессов (htop)", "Process manager (htop)")} value={cfg.system.hotkeys.openProcesses} onChange={hk("openProcesses")} />
        </Box>
        {!!info?.hotkeyErrors.length && (
          <Alert severity="warning" sx={{ mt: 2 }}>
            {L("Не удалось зарегистрировать", "Failed to register")}: {info.hotkeyErrors.join("; ")}
          </Alert>
        )}
      </Card>

      <Card title={L("Клавиши диспетчера процессов", "Process manager keys")} subtitle={L("Работают внутри окна диспетчера процессов.", "Active inside the process manager window.")}>
        <Box sx={{ display: "grid", gridTemplateColumns: "repeat(3, 1fr)", gap: 1.5 }}>
          {htopKeyLabels().map(([k, label]) => (
            <HotkeyField key={k} single label={label} value={cfg.htop.keys[k]} onChange={(v) => updateConfig((c) => (c.htop.keys[k] = v || DEFAULT_CONFIG.htop.keys[k]))} />
          ))}
        </Box>
        <Stack direction="row" useFlexGap flexWrap="wrap" spacing={2} rowGap={0.75} alignItems="center" sx={{ mt: 2 }}>
          <Box sx={{ flex: 1 }}>
            <SliderRow label={L("Обновление списка", "List refresh")} value={cfg.htop.refreshMs} min={500} max={5000} step={250} format={(v) => `${(v / 1000).toFixed(2)} ${L("с", "s")}`} onChange={(v) => updateConfig((c) => (c.htop.refreshMs = v))} />
          </Box>
          <Button startIcon={<ListAltIcon />} variant="outlined" onClick={() => invoke("open_window", { name: "htop" })}>
            {L("Открыть диспетчер", "Open process manager")}
          </Button>
        </Stack>
      </Card>

      <Card title={L("Поведение окна", "Window behavior")}>
        <SwitchRow label={L("Заблокировать позицию", "Lock position")} checked={cfg.window.locked} onChange={(v) => updateConfig((c) => (c.window.locked = v))} />
        <Typography variant="body2" sx={{ mt: 1, mb: 1 }}>
          {L("Под курсором мыши", "Under the mouse cursor")}
        </Typography>
        <ToggleButtonGroup exclusive size="small" value={cfg.window.hoverMode} onChange={(_, v) => v && updateConfig((c) => (c.window.hoverMode = v))} sx={{ gap: 1, flexWrap: "wrap", "& .MuiToggleButton-root": { border: "1px solid", borderRadius: "20px !important", px: 2 } }}>
          <ToggleButton value="off">{L("Ничего", "Nothing")}</ToggleButton>
          <ToggleButton value="ghost">{L("Призрак: полупрозрачный", "Ghost: semi-transparent")}</ToggleButton>
          <ToggleButton value="fade">{L("Исчезать и пропускать клики", "Fade and pass clicks through")}</ToggleButton>
        </ToggleButtonGroup>
        <Typography variant="caption" color="text.secondary" component="div" sx={{ mt: 0.75 }}>
          {cfg.window.hoverMode === "fade"
            ? L("Под курсором оверлей почти исчезает, а клики уходят в окно под ним. Зажмите Ctrl — оверлей вернётся: можно двигать и нажимать кнопки.", "Under the cursor the overlay almost disappears and clicks go to the window beneath. Hold Ctrl to bring it back: you can drag it and press buttons.")
            : cfg.window.hoverMode === "ghost"
              ? L("Под курсором оверлей становится полупрозрачным, клики по нему работают. Зажмите Ctrl — вернётся непрозрачность и кнопки.", "Under the cursor the overlay turns semi-transparent; clicks on it still work. Hold Ctrl to make it solid and show the buttons.")
              : L("Под курсором появляются кнопки быстрых переключателей.", "Quick toggle buttons appear under the cursor.")}
        </Typography>
        {cfg.window.hoverMode !== "off" && <SliderRow label={L("Непрозрачность под курсором", "Opacity under the cursor")} value={cfg.window.hoverOpacity} min={0} max={90} unit=" %" onChange={(v) => updateConfig((c) => (c.window.hoverOpacity = v))} />}
        <SwitchRow label={L("Пропускать клики сквозь оверлей (click-through)", "Pass clicks through the overlay (click-through)")} hint={L("Окно становится полностью «прозрачным» для мыши. Вернуть — хоткеем или из трея.", "The window becomes fully “transparent” to the mouse. Undo with the hotkey or from the tray.")} checked={cfg.window.clickThrough} onChange={(v) => updateConfig((c) => (c.window.clickThrough = v))} />
        <Stack direction="row" spacing={2} sx={{ mt: 1 }}>
          <FormControl size="small" sx={{ minWidth: 300 }}>
            <InputLabel>{L("Слой окна", "Window layer")}</InputLabel>
            <Select label={L("Слой окна", "Window layer")} value={cfg.window.layer} onChange={(e) => updateConfig((c) => (c.window.layer = e.target.value as "top" | "desktop"))}>
              <MenuItem value="top">{L("Поверх всех окон и игр (Borderless)", "Above all windows and games (Borderless)")}</MenuItem>
              <MenuItem value="desktop">{L("На уровне рабочего стола (виджет)", "At desktop level (widget)")}</MenuItem>
            </Select>
          </FormControl>
          <FormControl size="small" sx={{ minWidth: 300 }}>
            <InputLabel>{L("Клик по CPU / RAM", "Click on CPU / RAM")}</InputLabel>
            <Select label={L("Клик по CPU / RAM", "Click on CPU / RAM")} value={cfg.window.clickAction} onChange={(e) => updateConfig((c) => (c.window.clickAction = e.target.value as "htop" | "top5"))}>
              <MenuItem value="htop">{L("Открыть диспетчер процессов (htop)", "Open process manager (htop)")}</MenuItem>
              <MenuItem value="top5">{L("Карточка топ-5 процессов", "Top 5 processes card")}</MenuItem>
            </Select>
          </FormControl>
        </Stack>
      </Card>

      <Card title={L("Датчики и система", "Sensors and system")}>
        <Typography variant="body2" sx={{ mb: 1 }}>
          {L("Интервал обновления датчиков", "Sensor polling interval")}
        </Typography>
        <ToggleButtonGroup exclusive size="small" value={cfg.system.intervalMs} onChange={(_, v) => v && updateConfig((c) => (c.system.intervalMs = v))}>
          {[250, 500, 1000, 2000, 5000].map((v) => (
            <ToggleButton key={v} value={v}>
              {v < 1000 ? `${v} ${L("мс", "ms")}` : `${v / 1000} ${L("с", "s")}`}
            </ToggleButton>
          ))}
        </ToggleButtonGroup>
        <SwitchRow label={L("Адаптивно: 250 мс во время игры", "Adaptive: 250 ms while gaming")} hint={L("Ускоряет опрос, когда захвачен FPS, и возвращает интервал на рабочем столе.", "Speeds up polling while FPS is captured and restores the interval on the desktop.")} checked={cfg.system.adaptiveInterval} onChange={(v) => updateConfig((c) => (c.system.adaptiveInterval = v))} />
        <SwitchRow label={L("Автозапуск при входе в Windows", "Start on Windows sign-in")} hint={L("HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run — старт в трей без консоли", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run — starts in the tray without a console")} checked={cfg.system.autostart} onChange={(v) => updateConfig((c) => (c.system.autostart = v))} />
        <FormControl size="small" sx={{ minWidth: 300, mt: 1 }}>
          <InputLabel>{L("Индикатор в трее", "Tray indicator")}</InputLabel>
          <Select label={L("Индикатор в трее", "Tray indicator")} value={cfg.system.trayMetric} onChange={(e) => updateConfig((c) => (c.system.trayMetric = e.target.value as Config["system"]["trayMetric"]))}>
            <MenuItem value="cpuTemp">{L("Температура CPU", "CPU temperature")}</MenuItem>
            <MenuItem value="gpuTemp">{L("Температура GPU", "GPU temperature")}</MenuItem>
            <MenuItem value="fps">FPS</MenuItem>
            <MenuItem value="cpu">{L("Загрузка CPU", "CPU load")}</MenuItem>
            <MenuItem value="gpu">{L("Загрузка GPU", "GPU load")}</MenuItem>
          </Select>
        </FormControl>
      </Card>

      <AidaCard cfg={cfg} />

      <UpdatesCard cfg={cfg} />

      <Card title={L("Конфигурация", "Configuration")} subtitle={info ? `${L("Автосохранение", "Autosave")}: ${info.configPath}` : undefined}>
        <Stack direction="row" spacing={1}>
          <Button startIcon={<FileDownloadIcon />} variant="outlined" onClick={exportCfg}>
            {L("Экспорт JSON", "Export JSON")}
          </Button>
          <Button startIcon={<FileUploadIcon />} variant="outlined" onClick={importCfg}>
            {L("Импорт JSON", "Import JSON")}
          </Button>
          <Button startIcon={<RestartAltIcon />} color="error" onClick={() => replaceConfig(structuredClone(DEFAULT_CONFIG))}>
            {L("Сбросить", "Reset")}
          </Button>
        </Stack>
        {msg && (
          <Alert severity={msg.error ? "error" : "success"} sx={{ mt: 1.5 }}>
            {msg.text}
          </Alert>
        )}
        {info && (
          <Typography variant="caption" color="text.secondary" sx={{ display: "block", mt: 1.5 }}>
            Material HUD v{info.version}
          </Typography>
        )}
      </Card>
    </Stack>
  );
}

// ---------------------------------------------------------------- preview

/**
 * Shrinks its content to the available width (never enlarges). transform: scale
 * does not change the layout box, so the outer box takes the scaled size and the
 * content is scaled from the top-left corner inside it.
 */
export function FitWidth({ children }: { children: ReactNode }) {
  const outer = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  const [fit, setFit] = useState({ s: 1, w: 0, h: 0 });
  useLayoutEffect(() => {
    const o = outer.current?.parentElement;
    const i = inner.current;
    if (!o || !i) return;
    const measure = () => {
      const cs = getComputedStyle(o);
      const avail = o.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight);
      const w = i.offsetWidth;
      const h = i.offsetHeight;
      const s = w > 0 ? Math.min(1, avail / w) : 1;
      setFit((p) => (Math.abs(p.s - s) < 0.005 && p.w === w && p.h === h ? p : { s, w, h }));
    };
    const ro = new ResizeObserver(measure);
    ro.observe(o);
    ro.observe(i);
    measure();
    return () => ro.disconnect();
  }, []);
  return (
    <Box ref={outer} sx={{ position: "relative", width: fit.w ? fit.w * fit.s : undefined, height: fit.h ? fit.h * fit.s : undefined, flexShrink: 0 }}>
      <Box ref={inner} sx={{ position: fit.w ? "absolute" : "static", left: 0, top: 0, width: "max-content", transform: `scale(${fit.s})`, transformOrigin: "top left" }}>
        {children}
      </Box>
    </Box>
  );
}

function Preview({ cfg }: { cfg: Config }) {
  const t = useTheme();
  const m = useMetrics();
  const { h, version } = useHistory();
  const [lvl, setLvl] = useState<number | null>(null);
  const level = lvl ?? (cfg.profile.level || 3);
  return (
    <Box sx={{ position: "sticky", top: 16 }}>
      <Stack direction="row" alignItems="center" sx={{ mb: 1 }}>
        <Typography variant="subtitle2" sx={{ flex: 1 }}>
          {L("Предпросмотр оверлея", "Overlay preview")}
        </Typography>
        <ToggleButtonGroup size="small" exclusive value={level} onChange={(_, v) => setLvl(v)}>
          {[1, 2, 3, 4].map((l) => (
            <ToggleButton key={l} value={l} sx={{ px: 1.25 }}>
              {l}
            </ToggleButton>
          ))}
        </ToggleButtonGroup>
      </Stack>
      <Box
        sx={{
          borderRadius: 4,
          p: 2,
          minHeight: 260,
          // A busy "game-like" backdrop to judge transparency & text shadows.
          background: `radial-gradient(circle at 20% 30%, #ff7a59 0, transparent 40%), radial-gradient(circle at 80% 20%, #3fb6ff 0, transparent 45%), radial-gradient(circle at 60% 85%, #9cff6b 0, transparent 40%), linear-gradient(135deg, #20304a, #4a2040)`,
          border: `1px solid ${t.md.outlineVariant}`,
          display: "flex",
          justifyContent: "center",
          alignItems: "flex-start",
          overflow: "hidden",
        }}
      >
        {m ? (
          <FitWidth>
            <OverlayContent cfg={{ ...cfg, layout: { ...cfg.layout, barFullWidth: false } }} m={m} h={h} v={version} levelOverride={level} />
          </FitWidth>
        ) : (
          <Typography color="#fff">{L("Ожидание данных…", "Waiting for data…")}</Typography>
        )}
      </Box>
    </Box>
  );
}

// ---------------------------------------------------------------- window

/** One item of the side rail (same look as RailItem in the system monitor). */
function NavItem({ active, onClick, icon, label }: { active: boolean; onClick: () => void; icon: ReactNode; label: string }) {
  const t = useTheme();
  return (
    <Box
      component="button"
      type="button"
      aria-current={active ? "page" : undefined}
      onClick={onClick}
      sx={{
        all: "unset",
        boxSizing: "border-box",
        cursor: "pointer",
        display: "flex",
        alignItems: "center",
        gap: 1.5,
        width: "100%",
        height: 44,
        flexShrink: 0,
        px: 1.5,
        borderRadius: "12px",
        bgcolor: active ? t.md.secondaryContainer : "transparent",
        color: active ? t.md.onSecondaryContainer : t.md.onSurface,
        "&:hover": { bgcolor: active ? t.md.secondaryContainer : alpha(t.md.onSurface, 0.08) },
        "&:focus-visible": { outline: `2px solid ${t.md.primary}`, outlineOffset: -2 },
        "& .MuiSvgIcon-root": { fontSize: 20, flexShrink: 0 },
      }}
    >
      {icon}
      <Typography noWrap sx={{ fontSize: 14, fontWeight: 500, minWidth: 0 }}>
        {label}
      </Typography>
    </Box>
  );
}

/** App version at the bottom of the rail, always visible; a newer release shows as a link to the Updates card. */
function RailVersion({ skipped, onOpen }: { skipped: string; onOpen: () => void }) {
  const t = useTheme();
  const st = useUpdateState();
  if (!st) return null;
  const newer = st.newer && !!st.latest && st.latest !== skipped;
  return (
    <Box sx={{ px: 1.5, pb: 0.5, fontSize: 12, lineHeight: 1.4, color: t.md.onSurfaceVariant, flexShrink: 0, userSelect: "text" }}>
      <Box>
        Material HUD <b style={{ color: t.md.onSurface, fontVariantNumeric: "tabular-nums" }}>{st.current}</b>
      </Box>
      {newer && (
        <Box component="button" onClick={onOpen} sx={{ all: "unset", cursor: "pointer", color: t.md.primary, "&:hover": { textDecoration: "underline" }, "&:focus-visible": { outline: `2px solid ${t.md.primary}`, outlineOffset: 2, borderRadius: 4 } }}>
          {L(`Доступна версия ${st.latest}`, `Version ${st.latest} is available`)}
        </Box>
      )}
    </Box>
  );
}

export default function Settings() {
  const [cfg, loaded] = useConfig();
  const [tab, setTab] = useState(0);
  const t = useTheme();
  if (!loaded) return null;
  // Tab indexes are stable (0–6); the rail only groups them.
  const item = (i: number, icon: ReactNode, label: string) => <NavItem key={i} active={tab === i} onClick={() => setTab(i)} icon={icon} label={label} />;
  // Up / Down move the focus along the rail.
  const onRailKey = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const items = Array.from(e.currentTarget.querySelectorAll<HTMLElement>("button"));
    const i = items.indexOf(document.activeElement as HTMLElement);
    if (i < 0) return;
    e.preventDefault();
    items[(i + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length].focus();
  };
  // The System tab has nothing to preview: one column.
  const single = tab === 6;
  return (
    <Box sx={{ height: "100vh", display: "flex", bgcolor: t.md.surface, color: t.md.onSurface }}>
      <Box
        component="nav"
        aria-label={L("Разделы настроек", "Settings sections")}
        onKeyDown={onRailKey}
        sx={{ width: 220, flexShrink: 0, display: "flex", flexDirection: "column", gap: 0.5, p: 1, overflowY: "auto", borderRight: `1px solid ${t.md.outlineVariant}` }}
      >
        {item(0, <ViewDayIcon />, L("Панель задач", "Taskbar"))}
        {item(1, <ChatBubbleOutlineIcon />, L("Карточки", "Cards"))}
        {item(2, <EventIcon />, L("Планировщик", "Planner"))}
        <Typography sx={{ fontSize: 12, color: t.md.onSurfaceVariant, px: 1.5, pt: 1.5, pb: 0.25, flexShrink: 0 }}>{L("Оверлей", "Overlay")}</Typography>
        {item(3, <TuneIcon />, L("Профиль и метрики", "Profile and metrics"))}
        {item(4, <PaletteIcon />, L("Тема и цвета", "Theme and colours"))}
        {item(5, <TextFieldsIcon />, L("Шрифт и макет", "Font and layout"))}
        <Box sx={{ height: 12, flexShrink: 0 }} />
        {item(6, <KeyboardIcon />, L("Система и клавиши", "System and hotkeys"))}
        <Box sx={{ flex: 1, minHeight: 8 }} />
        <RailVersion skipped={cfg.system.updates.skipped} onOpen={() => setTab(6)} />
      </Box>
      <Box sx={{ flex: 1, minWidth: 0, overflow: "auto", p: 2, display: "grid", gridTemplateColumns: single ? "minmax(0, 1fr)" : "minmax(0, 1fr) min(400px, 38%)", gap: 2, alignItems: "start", userSelect: "text",
          // The rail narrowed the content column: option buttons keep their text on one line
          // (a row that does not fit wraps under its label instead of breaking words).
          "& .MuiToggleButton-root": { whiteSpace: "nowrap" },
          "& .MuiToggleButtonGroup-root": { flexWrap: "wrap", maxWidth: "100%" },
        }}>
        <Box>
          {tab === 0 && <TaskbarTab cfg={cfg} />}
          {tab === 1 && <TooltipTab cfg={cfg} />}
          {tab === 2 && <PlannerTab cfg={cfg} />}
          {tab === 3 && <ProfilesTab cfg={cfg} />}
          {tab === 4 && <ThemeTab cfg={cfg} />}
          {tab === 5 && <LayoutTab cfg={cfg} />}
          {tab === 6 && <SystemTab cfg={cfg} />}
        </Box>
        {!single && (tab <= 2 ? <TaskbarPreview cfg={cfg} /> : <Preview cfg={cfg} />)}
      </Box>
    </Box>
  );
}
