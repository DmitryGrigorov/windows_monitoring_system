// Settings tabs "Taskbar" and "Cards" + the taskbar preview strip.
import { Alert, Box, Button, Collapse, FormControl, InputLabel, MenuItem, Select, Stack, ToggleButton, ToggleButtonGroup, Typography, useTheme } from "@mui/material";
import DragIndicatorRounded from "@mui/icons-material/DragIndicatorRounded";
import AdminPanelSettingsRounded from "@mui/icons-material/AdminPanelSettingsRounded";
import ExpandMoreRounded from "@mui/icons-material/ExpandMoreRounded";
import { useEffect, useState } from "react";
import SensorsRounded from "@mui/icons-material/SensorsRounded";
import VisibilityRounded from "@mui/icons-material/VisibilityRounded";
import VisibilityOffRounded from "@mui/icons-material/VisibilityOffRounded";
import { DndContext, closestCenter, PointerSensor, useSensor, useSensors, type DragEndEvent } from "@dnd-kit/core";
import { SortableContext, useSortable, horizontalListSortingStrategy, arrayMove } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { invoke } from "@tauri-apps/api/core";
import type { Config, SensorId } from "../config";
import { L, tb } from "../i18n";
import { updateConfig, useMetrics, useTaskbarState } from "../store";
import Band from "../band/Band";
import { Card, FitWidth, SliderRow, SwitchRow } from "./Settings";

/** A strip that looks like the Windows taskbar with the real capsule inside. */
export function TaskbarPreview({ cfg }: { cfg: Config }) {
  const t = useTheme();
  const tb = useTaskbarState();
  return (
    <Box sx={{ position: "sticky", top: 16 }}>
      <Typography variant="subtitle2" sx={{ mb: 1 }}>
        {L("Предпросмотр капсулы", "Capsule preview")}
      </Typography>
      <Box sx={{ borderRadius: 3, overflow: "hidden", border: `1px solid ${t.md.outlineVariant}` }}>
        <Box sx={{ height: 120, background: "linear-gradient(135deg, #2b3a67, #6b3a6b 60%, #1f5a57)" }} />
        <Box sx={{ height: 48, display: "flex", alignItems: "center", justifyContent: cfg.taskbar.position === "left" || (cfg.taskbar.position === "auto" && tb?.centered) ? "flex-start" : "flex-end", bgcolor: t.md.surfaceContainerHigh, px: 1, overflow: "hidden" }}>
          <FitWidth>
            <Band embedded height={48} />
          </FitWidth>
        </Box>
      </Box>
      <Typography variant="caption" color="text.secondary" sx={{ display: "block", mt: 1 }}>
        {tb?.found
          ? L(
              `Панель задач: ${tb.edge === "bottom" ? "снизу" : tb.edge === "top" ? "сверху" : tb.edge === "left" ? "слева" : "справа"}, ${Math.round(tb.thickness)} px, масштаб ${Math.round(tb.scale * 100)} %, тема ${tb.light ? "светлая" : "тёмная"}${tb.centered ? ", значки по центру" : ""}.`,
              `Taskbar: ${tb.edge}, ${Math.round(tb.thickness)} px, scale ${Math.round(tb.scale * 100)} %, ${tb.light ? "light" : "dark"} theme${tb.centered ? ", centered icons" : ""}.`,
            )
          : L("Панель задач не найдена (перезапускается проводник?)", "Taskbar not found (is Explorer restarting?)")}
      </Typography>
    </Box>
  );
}

/**
 * Administrator rights: what they unlock and a one-click restart (UAC). Shown first on the Taskbar tab.
 * Without them Windows hides several data sources from a normal process.
 */
function AdminCard() {
  const t = useTheme();
  const m = useMetrics();
  const [err, setErr] = useState("");
  const [open, setOpen] = useState(false);
  const elevated = m?.sensors.elevated ?? null;
  if (elevated === null) return null;
  if (elevated)
    return (
      <Alert severity="success" icon={<AdminPanelSettingsRounded />} sx={{ borderRadius: "12px" }}>
        {L("Запущено от администратора: доступны FPS в играх, трафик по процессам и все счётчики памяти.", "Running as administrator: game FPS, per-process traffic and all memory counters are available.")}
      </Alert>
    );
  return (
    <Box>
      {/* The column can be ~360 px wide: the buttons wrap under the text instead of overflowing. */}
      <Alert severity="info" icon={<AdminPanelSettingsRounded />} sx={{ borderRadius: "12px", "& .MuiAlert-message": { flex: 1, minWidth: 0 } }}>
        <Box sx={{ display: "flex", flexWrap: "wrap", alignItems: "center", columnGap: 1, rowGap: 0.5 }}>
          <Box sx={{ flex: "1 1 200px" }}>{L("Обычные права: Windows скрывает часть данных.", "Normal rights: Windows hides some data.")}</Box>
          <Button
            color="inherit"
            size="small"
            aria-expanded={open}
            onClick={() => setOpen((v) => !v)}
            endIcon={<ExpandMoreRounded sx={{ transform: open ? "rotate(180deg)" : "none", transition: "transform .2s" }} />}
            sx={{ whiteSpace: "nowrap" }}
          >
            {L("Что это даёт", "What it gives")}
          </Button>
          <Button variant="contained" disableElevation size="small" onClick={() => invoke("relaunch_as_admin").catch((e) => setErr(String(e)))} sx={{ whiteSpace: "nowrap" }}>
            {L("Перезапустить от администратора", "Restart as administrator")}
          </Button>
        </Box>
      </Alert>
      <Collapse in={open}>
        <Box sx={{ px: 2, pt: 1.5 }}>
          <Box component="ul" sx={{ m: 0, pl: 2.5, color: t.md.onSurfaceVariant, fontSize: 13.5, lineHeight: 1.7 }}>
            <li>{L("FPS, frametime и 1% low в играх — счётчик кадров DirectX (ETW) доступен только администратору;", "FPS, frametime and 1% low in games — the DirectX frame counter (ETW) is admin-only;")}</li>
            <li>{L("кто использует сеть — трафик по процессам в карточке «Сеть» и в диспетчере процессов;", "who uses the network — per-process traffic in the Network card and the process manager;")}</li>
            <li>{L("сжатая память — сегмент «Сжатая» в карточке памяти (защищённый процесс Memory Compression);", "compressed memory — the “Compressed” segment of the memory card (protected Memory Compression process);")}</li>
            <li>{L("открытые файлы, модули и переменные окружения системных процессов в инспекторе htop.", "open files, modules and environment of system processes in the htop inspector.")}</li>
          </Box>
          <Typography variant="caption" color="text.secondary" sx={{ display: "block", mt: 1 }}>
            {L(
              "Windows спросит подтверждение (UAC). Ваши настройки и данные не меняются. Чтобы запускаться от администратора при входе в Windows, нужна задача в Планировщике заданий — см. README.",
              "Windows will ask for confirmation (UAC). Your settings and data stay the same. To start as administrator at sign-in, use a Task Scheduler task — see the README.",
            )}
          </Typography>
        </Box>
      </Collapse>
      {err && (
        <Alert severity="warning" sx={{ mt: 1 }}>
          {L("Перезапуск отменён.", "The restart was cancelled.")}
        </Alert>
      )}
    </Box>
  );
}

/**
 * CPU sensors: temperature and power of the processor come only from AIDA64 (shared memory) or
 * LibreHardwareMonitor. Without a source the capsule hides those labels; this notice says what to
 * turn on. Same shape as the administrator notice above.
 */
function SensorsNotice() {
  const m = useMetrics();
  const [open, setOpen] = useState(false);
  const [running, setRunning] = useState<boolean | null>(null);
  const [msg, setMsg] = useState("");
  const ok = m?.sensors.lhm ?? null;
  useEffect(() => {
    if (ok !== false) return;
    const check = () => invoke<boolean>("aida_running").then(setRunning).catch(() => setRunning(null));
    check();
    const id = window.setInterval(check, 3000);
    return () => window.clearInterval(id);
  }, [ok]);
  if (ok === null) return null;
  if (ok)
    return (
      <Alert severity="success" icon={<SensorsRounded />} sx={{ borderRadius: "12px", mt: 1 }}>
        {L("Датчики процессора подключены: температура и мощность CPU, общее потребление.", "Processor sensors are connected: CPU temperature and power, total power draw.")}
      </Alert>
    );
  return (
    <Box sx={{ mt: 1 }}>
      <Alert severity="info" icon={<SensorsRounded />} sx={{ borderRadius: "12px", "& .MuiAlert-message": { flex: 1, minWidth: 0 } }}>
        <Box sx={{ display: "flex", flexWrap: "wrap", alignItems: "center", columnGap: 1, rowGap: 0.5 }}>
          <Box sx={{ flex: "1 1 200px" }}>
            {running
              ? L("AIDA64 запущена, но не передаёт датчики: температура и мощность процессора скрыты.", "AIDA64 is running but shares no sensors: processor temperature and power are hidden.")
              : L("Нет датчиков процессора: температура, мощность CPU и блок «Потребление» скрыты.", "No processor sensors: CPU temperature, power and the “Power draw” block are hidden.")}
          </Box>
          <Button
            color="inherit"
            size="small"
            aria-expanded={open}
            onClick={() => setOpen((v) => !v)}
            endIcon={<ExpandMoreRounded sx={{ transform: open ? "rotate(180deg)" : "none", transition: "transform .2s" }} />}
            sx={{ whiteSpace: "nowrap" }}
          >
            {L("Что включить", "What to turn on")}
          </Button>
          {!running && (
            <Button
              variant="contained"
              disableElevation
              size="small"
              onClick={() =>
                invoke("launch_aida")
                  .then(() => setMsg(L("AIDA64 запускается…", "AIDA64 is starting…")))
                  .catch((e) => setMsg(tb(String(e))))
              }
              sx={{ whiteSpace: "nowrap" }}
            >
              {L("Запустить AIDA64", "Start AIDA64")}
            </Button>
          )}
        </Box>
      </Alert>
      <Collapse in={open}>
        <Box sx={{ px: 2, pt: 1, fontSize: 13.5, lineHeight: 1.5 }}>
          <Box component="ol" sx={{ m: 0, pl: 2.5 }}>
            <li>{L("Запустите AIDA64 (Extreme, Engineer или Business).", "Start AIDA64 (Extreme, Engineer or Business).")}</li>
            <li>
              {L("В AIDA64 откройте", "In AIDA64 open")} <b>File → Preferences → Hardware Monitoring → External Applications</b>.
            </li>
            <li>
              {L("Включите", "Tick")} <b>Enable shared memory</b>.
            </li>
            <li>
              {L("В списке ниже отметьте датчики:", "In the list below tick the sensors:")} <b>CPU Package</b> ({L("температура", "temperature")}), <b>CPU Package</b> ({L("мощность", "power")}), <b>GPU</b> ({L("мощность", "power")}){L("; для FPS без прав администратора —", "; for FPS without administrator rights —")} <b>RTSS FPS</b>.
            </li>
            <li>
              {L("Нажмите", "Press")} <b>Apply</b>. {L("Значения появятся через несколько секунд.", "The values appear within a few seconds.")}
            </li>
          </Box>
          <Typography variant="caption" color="text.secondary" component="div" sx={{ mt: 0.75 }}>
            {L(
              "Путь к AIDA64 и автозапуск вместе с Material HUD — в разделе «Система и клавиши». Бесплатная замена — LibreHardwareMonitor: достаточно держать его запущенным.",
              "The AIDA64 path and starting it with Material HUD are in “System and hotkeys”. A free alternative is LibreHardwareMonitor: just keep it running.",
            )}
          </Typography>
        </Box>
      </Collapse>
      {msg && (
        <Typography variant="caption" color="text.secondary" component="div" sx={{ px: 2, mt: 0.5 }}>
          {msg}
        </Typography>
      )}
    </Box>
  );
}

// ---------------------------------------------------------------- ribbon editor

const SHORT: Record<SensorId, () => string> = {
  time: () => L("Время", "Time"),
  cpu: () => "CPU",
  gpu: () => "GPU",
  ram: () => "RAM",
  power: () => L("Потребление", "Power draw"),
  net: () => L("Сеть", "Network"),
  disk: () => L("Диск", "Disk"),
  pomodoro: () => "Pomodoro",
};

/** One block of the ribbon: drag by the handle, click to show / hide. */
function RibbonChip({ id, visible, onToggle }: { id: SensorId; visible: boolean; onToggle: () => void }) {
  const t = useTheme();
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({ id });
  return (
    <Box
      ref={setNodeRef}
      style={{ transform: CSS.Transform.toString(transform), transition }}
      sx={{
        display: "flex",
        alignItems: "center",
        gap: 0.25,
        pl: 0.25,
        pr: 1.25,
        height: 36,
        borderRadius: "10px",
        border: `1px solid ${visible ? t.md.outline : t.md.outlineVariant}`,
        bgcolor: isDragging ? t.md.secondaryContainer : visible ? t.md.surfaceContainerHigh : "transparent",
        color: visible ? t.md.onSurface : t.md.onSurfaceVariant,
        opacity: visible ? 1 : 0.6,
        zIndex: isDragging ? 2 : 0,
        position: "relative",
        userSelect: "none",
      }}
    >
      <Box {...attributes} {...listeners} title={L("Перетащите, чтобы изменить порядок", "Drag to reorder")} sx={{ display: "grid", placeItems: "center", width: 24, height: 32, cursor: "grab", color: t.md.onSurfaceVariant }}>
        <DragIndicatorRounded sx={{ fontSize: 18 }} />
      </Box>
      <Box component="button" onClick={onToggle} title={visible ? L("Скрыть блок", "Hide block") : L("Показать блок", "Show block")} sx={{ all: "unset", cursor: "pointer", display: "flex", alignItems: "center", gap: 0.75, fontSize: 13, fontWeight: 600 }}>
        {SHORT[id]()}
        {visible ? <VisibilityRounded sx={{ fontSize: 16, opacity: 0.6 }} /> : <VisibilityOffRounded sx={{ fontSize: 16 }} />}
      </Box>
    </Box>
  );
}

/**
 * «Ribbon» card: the order of the capsule blocks as chips in one line, exactly as they appear
 * on the taskbar; the live capsule preview is in the right column of the Settings window.
 */
function RibbonEditor({ cfg }: { cfg: Config }) {
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 4 } }));
  const list = cfg.taskbar.sensors;
  const onDragEnd = (e: DragEndEvent) => {
    if (!e.over || e.active.id === e.over.id) return;
    updateConfig((c) => {
      const ids = c.taskbar.sensors.map((x) => x.id);
      const from = ids.indexOf(e.active.id as SensorId);
      const to = ids.indexOf(e.over!.id as SensorId);
      c.taskbar.sensors = arrayMove(c.taskbar.sensors, from, to);
    });
  };
  const toggle = (id: SensorId) =>
    updateConfig((c) => {
      const s = c.taskbar.sensors.find((x) => x.id === id);
      if (s) s.visible = !s.visible;
    });
  return (
    <Card
      title={L("Лента капсулы", "Capsule ribbon")}
      subtitle={L(
        "Блоки в том порядке, в каком они стоят на панели задач. Перетащите за ⠿, чтобы поменять местами; клик по названию — скрыть или показать.",
        "Blocks in the order they appear on the taskbar. Drag by ⠿ to reorder; click a name to hide or show it.",
      )}
    >
      <Box sx={{ display: "flex", flexWrap: "wrap", gap: 1, alignItems: "center" }}>
        <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={onDragEnd}>
          <SortableContext items={list.map((s) => s.id)} strategy={horizontalListSortingStrategy}>
            {list.map((s) => (
              <RibbonChip key={s.id} id={s.id} visible={s.visible} onToggle={() => toggle(s.id)} />
            ))}
          </SortableContext>
        </DndContext>
      </Box>
    </Card>
  );
}

export function TaskbarTab({ cfg }: { cfg: Config }) {
  const tbc = cfg.taskbar;
  return (
    <Stack spacing={2}>
      <AdminCard />
      <SensorsNotice />
      <RibbonEditor cfg={cfg} />
      <Card
        title={L("Встраивание в панель задач", "Taskbar integration")}
        subtitle={L(
          "Капсула «Мониторинг + Время» живёт в свободном месте панели задач и не перекрывает «Пуск» и значки окон. Высота и тема подстраиваются под панель, после перезапуска проводника позиция восстанавливается сама.",
          "The “Monitoring + Time” capsule lives in the free space of the taskbar and does not cover Start or app buttons. Height and theme follow the taskbar; after Explorer restarts the position is restored automatically.",
        )}
      >
        <SwitchRow label={L("Показывать капсулу на панели задач", "Show the capsule on the taskbar")} checked={tbc.enabled} onChange={(v) => updateConfig((c) => (c.taskbar.enabled = v))} />
        <SwitchRow
          label={L("Открепить как плавающий виджет", "Open as a floating widget")}
          hint={L("Дополнительно показывает плавающий оверлей (уровни 1–4) — его настройки в разделе «Оверлей».", "Also shows the floating overlay (levels 1–4) — configure it in the “Overlay” section.")}
          checked={tbc.floating}
          onChange={(v) =>
            updateConfig((c) => {
              c.taskbar.floating = v;
              if (v && c.profile.level === 0) c.profile.level = 2;
            })
          }
        />
        <Stack direction="row" spacing={2} sx={{ mt: 1.5 }}>
          <FormControl size="small" sx={{ minWidth: 300 }}>
            <InputLabel>{L("Расположение", "Placement")}</InputLabel>
            <Select label={L("Расположение", "Placement")} value={tbc.position} onChange={(e) => updateConfig((c) => (c.taskbar.position = e.target.value as Config["taskbar"]["position"]))}>
              <MenuItem value="auto">{L("Авто: слева, если значки по центру, иначе у трея", "Auto: left if icons are centered, else near the tray")}</MenuItem>
              <MenuItem value="left">{L("У левого края (вместо виджета погоды)", "Left edge (instead of the weather widget)")}</MenuItem>
              <MenuItem value="tray">{L("Слева от системного трея", "Left of the system tray")}</MenuItem>
            </Select>
          </FormControl>
        </Stack>
        <Box sx={{ mt: 1.5 }}>
          <SliderRow label={L("Отступ от края / трея", "Offset from edge / tray")} value={tbc.offset} min={0} max={400} unit=" px" onChange={(v) => updateConfig((c) => (c.taskbar.offset = v))} />
        </Box>
        <Alert severity="info" sx={{ mt: 1.5 }}>
          {L(
            "Капсула сама находит свободное место: при значках по центру встаёт слева (правее виджета погоды, если он включён), при «Пуске» слева — перед треем.",
            "The capsule finds free space itself: with centered icons it sits on the left (to the right of the weather widget, if enabled); with Start on the left — before the tray.",
          )}
        </Alert>
      </Card>

      <Card title={L("Вид датчиков", "Sensor look")}>
        <Stack direction="row" spacing={2} alignItems="center">
          <Typography variant="body2" sx={{ minWidth: 180 }}>
            {L("Микро-график CPU", "CPU micro graph")}
          </Typography>
          <ToggleButtonGroup size="small" exclusive value={tbc.cpuGraph} onChange={(_, v) => v && updateConfig((c) => (c.taskbar.cpuGraph = v))}>
            <ToggleButton value="breakdown">{L("User / Kernel / IO", "User / Kernel / IO")}</ToggleButton>
            <ToggleButton value="spark">{L("Спарклайн", "Sparkline")}</ToggleButton>
            <ToggleButton value="none">{L("Нет", "None")}</ToggleButton>
          </ToggleButtonGroup>
        </Stack>
        <SwitchRow label={L("Температуры CPU / GPU", "CPU / GPU temperatures")} checked={tbc.showTemps} onChange={(v) => updateConfig((c) => (c.taskbar.showTemps = v))} />
      </Card>

      <Card title={L("Время в капсуле", "Time in the capsule")} subtitle={L("Колесо мыши над временем или клик по чипу города переключают пояс. Клик по времени открывает календарь, задачи и Pomodoro.", "The mouse wheel over the time or a click on the city chip switches the zone. A click on the time opens the calendar, tasks and Pomodoro.")}>
        <Stack direction="row" spacing={2} alignItems="center">
          <Typography variant="body2" sx={{ minWidth: 180 }}>
            {L("Поясов в капсуле", "Zones in the capsule")}
          </Typography>
          <ToggleButtonGroup size="small" exclusive value={tbc.clockCount} onChange={(_, v) => v && updateConfig((c) => (c.taskbar.clockCount = v))}>
            <ToggleButton value={1}>{L("1 — активный + дата", "1 — active + date")}</ToggleButton>
            <ToggleButton value={2}>{L("2 — в две строки", "2 — two lines")}</ToggleButton>
          </ToggleButtonGroup>
        </Stack>
        <SwitchRow label={L("12-часовой формат", "12-hour format")} checked={tbc.hour12} onChange={(v) => updateConfig((c) => (c.taskbar.hour12 = v))} />
        <SwitchRow label={L("Секунды", "Seconds")} checked={tbc.showSeconds} onChange={(v) => updateConfig((c) => (c.taskbar.showSeconds = v))} />
        <SwitchRow label={L("День недели и дата", "Weekday and date")} checked={tbc.showDate} onChange={(v) => updateConfig((c) => (c.taskbar.showDate = v))} />
        <Button sx={{ mt: 1 }} variant="outlined" onClick={() => invoke("open_window", { name: "planner", by: "zones" })}>
          {L(`Часовые пояса (${cfg.clocks.zones.length})…`, `Time zones (${cfg.clocks.zones.length})…`)}
        </Button>
      </Card>

      <Card title={L("Вид", "Look")}>
        <SliderRow label={L("Размер шрифта", "Font size")} value={tbc.fontSize} min={9} max={16} unit=" px" onChange={(v) => updateConfig((c) => (c.taskbar.fontSize = v))} />
        <SliderRow label={L("Промежуток между датчиками", "Gap between sensors")} value={tbc.gap} min={4} max={28} unit=" px" onChange={(v) => updateConfig((c) => (c.taskbar.gap = v))} />
        <SwitchRow
          label={L("Разделители между блоками", "Dividers between blocks")}
          checked={tbc.dividers}
          onChange={(v) => updateConfig((c) => (c.taskbar.dividers = v))}
        />
        {tbc.dividers && (
          <>
            <SwitchRow
              label={L("Разделители по краям капсулы", "Dividers at the capsule edges")}
              hint={L("Отделяют капсулу от значков панели задач слева и справа.", "Separate the capsule from the taskbar's own icons on the left and right.")}
              checked={tbc.edgeDividers}
              onChange={(v) => updateConfig((c) => (c.taskbar.edgeDividers = v))}
            />
            <SliderRow label={L("Яркость разделителей", "Divider opacity")} value={tbc.dividerOpacity} min={10} max={60} unit=" %" onChange={(v) => updateConfig((c) => (c.taskbar.dividerOpacity = v))} />
            <SliderRow label={L("Высота разделителей", "Divider length")} value={tbc.dividerLength} min={30} max={100} step={5} unit=" %" onChange={(v) => updateConfig((c) => (c.taskbar.dividerLength = v))} />
          </>
        )}
        <Stack direction="row" spacing={2} alignItems="center" sx={{ mt: 1 }}>
          <Typography variant="body2" sx={{ minWidth: 180 }}>
            {L("Подложка", "Background")}
          </Typography>
          <ToggleButtonGroup size="small" exclusive value={tbc.background} onChange={(_, v) => v && updateConfig((c) => (c.taskbar.background = v))}>
            <ToggleButton value="none">{L("Прозрачная, как панель", "Transparent, like the taskbar")}</ToggleButton>
            <ToggleButton value="tonal">{L("Тональная капсула MD3", "MD3 tonal pill")}</ToggleButton>
          </ToggleButtonGroup>
        </Stack>
      </Card>
    </Stack>
  );
}

export function TooltipTab({ cfg }: { cfg: Config }) {
  const tt = cfg.tooltip;
  return (
    <Stack spacing={2}>
      <Card
        title={L("Карточки над капсулой", "Cards above the capsule")}
        subtitle={L(
          "У каждого блока капсулы своя карточка: время, Pomodoro, процессор, видеокарта, память, сеть, диск, питание. Карточка прячется, когда курсор уходит с неё и с капсулы, или при клике в другом месте. «Закрепить» оставляет её открытой.",
          "Every block of the capsule has its own card: time, Pomodoro, processor, graphics, memory, network, disk, power. A card hides when the cursor leaves it and the capsule, or on a click elsewhere. “Pin” keeps it open.",
        )}
      >
        <SwitchRow label={L("Показывать карточки", "Show cards")} checked={tt.enabled} onChange={(v) => updateConfig((c) => (c.tooltip.enabled = v))} />
        <Stack direction="row" spacing={2} alignItems="center" sx={{ my: 1 }}>
          <Typography variant="body2" sx={{ minWidth: 180 }}>
            {L("Как открывать", "How to open")}
          </Typography>
          <ToggleButtonGroup size="small" exclusive value={tt.trigger} disabled={!tt.enabled} onChange={(_, v) => v && updateConfig((c) => (c.tooltip.trigger = v))}>
            <ToggleButton value="click">{L("По клику", "On click")}</ToggleButton>
            <ToggleButton value="hover">{L("При наведении", "On hover")}</ToggleButton>
          </ToggleButtonGroup>
        </Stack>
        {tt.trigger === "hover" && <SliderRow label={L("Задержка", "Delay")} value={tt.delayMs} min={100} max={800} step={50} unit=" ms" onChange={(v) => updateConfig((c) => (c.tooltip.delayMs = v))} />}
        <Typography variant="caption" color="text.secondary" sx={{ display: "block", mt: 0.5 }}>
          {tt.trigger === "click"
            ? L("Двойной клик открывает полное окно: по времени — календарь, по датчику — диспетчер процессов. Клик по кольцу Pomodoro — старт / пауза.", "Double-click opens the full window: the time — the calendar, a sensor — the process manager. A click on the Pomodoro ring — start / pause.")
            : L("Клик открывает полное окно: по времени — календарь, по датчику — диспетчер процессов.", "A click opens the full window: the time — the calendar, a sensor — the process manager.")}
        </Typography>
      </Card>
      <Card title={L("Карточки датчиков", "Sensor cards")} subtitle={L("Выключенная карточка не открывается — клик по датчику сразу открывает диспетчер процессов.", "A disabled card does not open — a click on the sensor opens the process manager directly.")}>
        {(
          [
            ["cpu", L("Процессор: ядра, разбивка нагрузки, кто нагружает", "Processor: cores, load breakdown, top processes")],
            ["gpu", L("Видеокарта: видеопамять, частоты, лимит мощности, FPS", "Graphics: video memory, clocks, power limit, FPS")],
            ["ram", L("Память: из чего состоит, давление, кто занимает", "Memory: composition, pressure, top processes")],
            ["net", L("Сеть: загрузка и отдача, кто использует сеть", "Network: down / up, processes using it")],
            ["disk", L("Диск: чтение и запись, температура NVMe", "Disk: read / write, NVMe temperature")],
            ["power", L("Питание: процессор и видеокарта, график", "Power: processor and graphics, graph")],
            ["pomodoro", L("Pomodoro: управление таймером и пресеты", "Pomodoro: timer controls and presets")],
          ] as const
        ).map(([k, label]) => (
          <SwitchRow key={k} label={label} checked={tt.sensors[k]} onChange={(v) => updateConfig((c) => (c.tooltip.sensors[k] = v))} />
        ))}
      </Card>
      <Card title={L("Карточка времени", "Time card")}>
        <SwitchRow label={L("Все часовые пояса с разницей во времени", "All time zones with the time difference")} checked={tt.time.zones} onChange={(v) => updateConfig((c) => (c.tooltip.time.zones = v))} />
        <SwitchRow label={L("Мини-календарь месяца", "Mini month calendar")} checked={tt.time.calendar} onChange={(v) => updateConfig((c) => (c.tooltip.time.calendar = v))} />
        <SwitchRow label={L("Дела и заметки на сегодня", "Today’s tasks and notes")} checked={tt.time.agenda} onChange={(v) => updateConfig((c) => (c.tooltip.time.agenda = v))} />
        <SwitchRow label={L("Статус Pomodoro", "Pomodoro status")} checked={tt.time.pomodoro} onChange={(v) => updateConfig((c) => (c.tooltip.time.pomodoro = v))} />
      </Card>
    </Stack>
  );
}
