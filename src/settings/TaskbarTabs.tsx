// Settings tabs "Taskbar" and "Cards" + the taskbar preview strip.
import { Alert, Box, Button, Collapse, FormControl, InputLabel, MenuItem, Select, Stack, ToggleButton, ToggleButtonGroup, Typography, useTheme } from "@mui/material";
import DragIndicatorRounded from "@mui/icons-material/DragIndicatorRounded";
import AdminPanelSettingsRounded from "@mui/icons-material/AdminPanelSettingsRounded";
import ExpandMoreRounded from "@mui/icons-material/ExpandMoreRounded";
import { useEffect, useState, type ReactNode } from "react";
import MemoryRounded from "@mui/icons-material/MemoryRounded";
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
import { MainZonePicker } from "./MainZone";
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
 * One data source of the "Data sources" card: status icon + what it is + what the user gets,
 * the action below, the how-to behind "details". All rows share this shape, so the card scans
 * top to bottom: green — works, amber — something is hidden and here is the one button.
 */
function SourceRow({ ok, icon, title, text, action, details, detailsLabel, note }: { ok: boolean; icon: ReactNode; title: string; text: string; action?: ReactNode; details?: ReactNode; detailsLabel?: string; note?: string }) {
  const t = useTheme();
  const [open, setOpen] = useState(false);
  const tone = ok ? t.md.good : t.md.warn;
  return (
    <Box sx={{ py: 1.25, "&:not(:first-of-type)": { borderTop: `1px solid ${t.md.outlineVariant}` } }}>
      <Box sx={{ display: "flex", alignItems: "flex-start", gap: 1.25 }}>
        <Box sx={{ color: tone, display: "flex", mt: "2px", "& svg": { fontSize: 20 } }}>{icon}</Box>
        <Box sx={{ flex: 1, minWidth: 0 }}>
          <Box sx={{ display: "flex", alignItems: "baseline", columnGap: 1, flexWrap: "wrap" }}>
            <Typography sx={{ fontWeight: 600, fontSize: 14 }}>{title}</Typography>
            <Typography component="span" sx={{ fontSize: 12, fontWeight: 600, color: tone }}>
              {ok ? L("работает", "works") : L("нужно действие", "needs action")}
            </Typography>
          </Box>
          <Typography variant="body2" color="text.secondary" sx={{ lineHeight: 1.4 }}>
            {text}
          </Typography>
          {(action || details) && (
            <Box sx={{ display: "flex", flexWrap: "wrap", gap: 1, mt: 0.75, alignItems: "center" }}>
              {action}
              {details && (
                <Button
                  size="small"
                  color="inherit"
                  aria-expanded={open}
                  onClick={() => setOpen((v) => !v)}
                  endIcon={<ExpandMoreRounded sx={{ transform: open ? "rotate(180deg)" : "none", transition: "transform .2s" }} />}
                  sx={{ whiteSpace: "nowrap", color: "text.secondary" }}
                >
                  {detailsLabel ?? (ok ? L("Подробнее", "Details") : L("Как включить", "How to turn on"))}
                </Button>
              )}
            </Box>
          )}
          {note && (
            <Typography variant="caption" color="text.secondary" component="div" sx={{ mt: 0.5 }}>
              {note}
            </Typography>
          )}
          {details && (
            <Collapse in={open}>
              <Box sx={{ pt: 1, fontSize: 13.5, lineHeight: 1.5, "& ul, & ol": { m: 0, pl: 2.5 } }}>{details}</Box>
            </Collapse>
          )}
        </Box>
      </Box>
    </Box>
  );
}

/**
 * Where the numbers come from and what is missing: administrator rights, processor sensors
 * (AIDA64 / LibreHardwareMonitor) and the graphics driver — one of two paths by the vendor of the
 * card in this PC (NVIDIA: NVML from the driver; AMD / Intel: Windows counters, the rest through
 * the sensor programs).
 */
function DataSources() {
  const m = useMetrics();
  const [msg, setMsg] = useState<Record<string, string>>({});
  const [aidaRunning, setAidaRunning] = useState<boolean | null>(null);
  const sensorsOk = m?.sensors.lhm ?? null;
  useEffect(() => {
    if (sensorsOk !== false) return;
    const check = () => invoke<boolean>("aida_running").then(setAidaRunning).catch(() => setAidaRunning(null));
    check();
    const id = window.setInterval(check, 3000);
    return () => window.clearInterval(id);
  }, [sensorsOk]);
  if (!m) return null;
  const say = (k: string, v: string) => setMsg((p) => ({ ...p, [k]: v }));
  const g = m.gpu;
  const vendor = g?.vendor ?? "";
  const nvidia = vendor === "NVIDIA";
  const gpuFull = !!g && g.tempC != null;

  const aidaSteps = (
    <ol>
      <li>{L("Запустите AIDA64 (Extreme, Engineer или Business).", "Start AIDA64 (Extreme, Engineer or Business).")}</li>
      <li>
        {L("Откройте", "Open")} <b>File → Preferences → Hardware Monitoring → External Applications</b>.
      </li>
      <li>
        {L("Включите", "Tick")} <b>Enable shared memory</b>.
      </li>
      <li>
        {L("Отметьте датчики:", "Tick the sensors:")} <b>CPU Package</b> ({L("температура и мощность", "temperature and power")})
        {!nvidia && g ? (
          <>
            , <b>GPU</b> ({L("температура, мощность, вентилятор", "temperature, power, fan")})
          </>
        ) : null}
        {L("; для FPS без прав администратора —", "; for FPS without administrator rights —")} <b>RTSS FPS</b>.
      </li>
      <li>
        {L("Нажмите", "Press")} <b>Apply</b>. {L("Значения появятся через несколько секунд.", "The values appear within a few seconds.")}
      </li>
    </ol>
  );
  const startAida = (
    <Button
      variant="contained"
      disableElevation
      size="small"
      onClick={() =>
        invoke("launch_aida")
          .then(() => say("aida", L("AIDA64 запускается…", "AIDA64 is starting…")))
          .catch((e) => say("aida", tb(String(e))))
      }
      sx={{ whiteSpace: "nowrap" }}
    >
      {L("Запустить AIDA64", "Start AIDA64")}
    </Button>
  );

  return (
    <Card title={L("Источники данных", "Data sources")} subtitle={L("Откуда берутся показатели и чего сейчас не хватает.", "Where the readings come from and what is missing now.")}>
      {/* 1. Administrator rights */}
      <SourceRow
        ok={m.sensors.elevated}
        icon={<AdminPanelSettingsRounded />}
        title={L("Права администратора", "Administrator rights")}
        text={
          m.sensors.elevated
            ? L("Доступны FPS в играх, трафик по процессам и все счётчики памяти.", "Game FPS, per-process traffic and all memory counters are available.")
            : L("Скрыты: FPS в играх, трафик по процессам, сжатая память.", "Hidden: game FPS, per-process traffic, compressed memory.")
        }
        action={
          m.sensors.elevated ? undefined : (
            <Button
              variant="contained"
              disableElevation
              size="small"
              onClick={() => invoke("relaunch_as_admin").catch(() => say("admin", L("Перезапуск отменён.", "The restart was cancelled.")))}
              sx={{ whiteSpace: "nowrap" }}
            >
              {L("Перезапустить от администратора", "Restart as administrator")}
            </Button>
          )
        }
        note={msg.admin}
        detailsLabel={L("Что это даёт", "What it gives")}
        details={
          <>
            <ul>
              <li>{L("FPS, frametime и 1% low в играх — счётчик кадров DirectX (ETW) доступен только администратору;", "FPS, frametime and 1% low in games — the DirectX frame counter (ETW) is admin-only;")}</li>
              <li>{L("кто использует сеть — трафик по процессам в карточке «Сеть» и в диспетчере процессов;", "who uses the network — per-process traffic in the Network card and the process manager;")}</li>
              <li>{L("сжатая память — сегмент «Сжатая» в карточке памяти;", "compressed memory — the “Compressed” segment of the memory card;")}</li>
              <li>{L("открытые файлы, модули и переменные окружения системных процессов в инспекторе.", "open files, modules and environment of system processes in the inspector.")}</li>
            </ul>
            <Typography variant="caption" color="text.secondary" sx={{ display: "block", mt: 1 }}>
              {L(
                "Windows спросит подтверждение (UAC). Настройки и данные не меняются. Чтобы запускаться от администратора при входе в Windows, нужна задача в Планировщике заданий — см. README.",
                "Windows will ask for confirmation (UAC). Settings and data stay the same. To start as administrator at sign-in, use a Task Scheduler task — see the README.",
              )}
            </Typography>
          </>
        }
      />

      {/* 2. Processor sensors */}
      <SourceRow
        ok={!!sensorsOk}
        icon={<SensorsRounded />}
        title={L("Датчики процессора", "Processor sensors")}
        text={
          sensorsOk
            ? L("Температура и мощность процессора, общее потребление — из AIDA64 или LibreHardwareMonitor.", "Processor temperature and power, total power draw — from AIDA64 or LibreHardwareMonitor.")
            : aidaRunning
              ? L(
                  "AIDA64 запущена, но не передаёт датчики: включите в ней общую память. Температура и мощность процессора пока скрыты.",
                  "AIDA64 is running but shares no sensors: enable shared memory in it. Processor temperature and power are hidden for now.",
                )
              : L(
                  "Скрыты: температура и мощность процессора, блок «Потребление». Windows сама их не отдаёт — нужна AIDA64 или LibreHardwareMonitor.",
                  "Hidden: processor temperature and power, the “Power draw” block. Windows does not expose them — AIDA64 or LibreHardwareMonitor is needed.",
                )
        }
        action={sensorsOk || aidaRunning ? undefined : startAida}
        note={msg.aida}
        details={
          <>
            {aidaSteps}
            <Typography variant="caption" color="text.secondary" component="div" sx={{ mt: 0.75 }}>
              {L(
                "Путь к AIDA64 и её автозапуск — в разделе «Система и клавиши». Бесплатная замена — LibreHardwareMonitor: достаточно держать его запущенным.",
                "The AIDA64 path and its autostart are in “System and hotkeys”. A free alternative is LibreHardwareMonitor: just keep it running.",
              )}
            </Typography>
          </>
        }
      />

      {/* 3. Graphics: one of two paths, by the vendor of the card in this PC */}
      {g ? (
        nvidia ? (
          <SourceRow
            ok={m.sensors.nvml}
            icon={<MemoryRounded />}
            title={`${L("Видеокарта", "Graphics")} · NVIDIA`}
            text={
              m.sensors.nvml
                ? L(
                    "Загрузка, память, температура, мощность и вентилятор — прямо из драйвера NVIDIA, ничего ставить не нужно.",
                    "Load, memory, temperature, power and fan — straight from the NVIDIA driver, nothing else to install.",
                  )
                : L(
                    "Драйвер NVIDIA не отвечает: видны только загрузка и память из Windows. Температура, мощность и вентилятор скрыты.",
                    "The NVIDIA driver does not respond: only load and memory from Windows are shown. Temperature, power and fan are hidden.",
                  )
            }
            details={
              m.sensors.nvml ? undefined : (
                <ol>
                  <li>{L("Установите или обновите драйвер NVIDIA (приложение NVIDIA или nvidia.com/drivers).", "Install or update the NVIDIA driver (the NVIDIA app or nvidia.com/drivers).")}</li>
                  <li>{L("Перезапустите Material HUD — данные появятся сами.", "Restart Material HUD — the data appear by themselves.")}</li>
                </ol>
              )
            }
          />
        ) : (
          <SourceRow
            ok={gpuFull}
            icon={<MemoryRounded />}
            title={`${L("Видеокарта", "Graphics")} · ${vendor === "AMD" ? "AMD Radeon" : vendor === "Intel" ? "Intel" : g.name}`}
            text={
              gpuFull
                ? L(
                    "Загрузка и память — из Windows, температура и мощность — из AIDA64 или LibreHardwareMonitor.",
                    "Load and memory — from Windows, temperature and power — from AIDA64 or LibreHardwareMonitor.",
                  )
                : vendor === "AMD"
                  ? L(
                      "Загрузка и память видны из Windows. Температуру, мощность и вентилятор драйвер AMD напрямую не отдаёт — их передаёт AIDA64 или LibreHardwareMonitor.",
                      "Load and memory come from Windows. The AMD driver does not expose temperature, power and fan directly — AIDA64 or LibreHardwareMonitor provides them.",
                    )
                  : L(
                      "Загрузка и память видны из Windows. Температуру и мощность передаёт AIDA64 или LibreHardwareMonitor.",
                      "Load and memory come from Windows. Temperature and power come from AIDA64 or LibreHardwareMonitor.",
                    )
            }
            action={gpuFull || sensorsOk || aidaRunning ? undefined : startAida}
            details={
              gpuFull ? undefined : (
                <>
                  <ol>
                    <li>
                      {vendor === "AMD"
                        ? L(
                            "Установите актуальный драйвер AMD Software: Adrenalin Edition — без него Windows не показывает загрузку видеокарты.",
                            "Install the current AMD Software: Adrenalin Edition driver — without it Windows shows no GPU load.",
                          )
                        : L("Установите актуальный драйвер видеокарты.", "Install the current graphics driver.")}
                    </li>
                    <li>{L("Запустите AIDA64 или LibreHardwareMonitor и включите датчики видеокарты (шаги ниже).", "Start AIDA64 or LibreHardwareMonitor and enable the graphics sensors (steps below).")}</li>
                  </ol>
                  <Box sx={{ mt: 1 }}>{aidaSteps}</Box>
                </>
              )
            }
          />
        )
      ) : null}
    </Card>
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
      <DataSources />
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
        <Stack direction="row" useFlexGap flexWrap="wrap" spacing={2} rowGap={0.75} alignItems="center">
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
        <MainZonePicker cfg={cfg} />
        <Stack direction="row" useFlexGap flexWrap="wrap" spacing={2} rowGap={0.75} alignItems="center">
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
        <Stack direction="row" useFlexGap flexWrap="wrap" spacing={2} rowGap={0.75} alignItems="center" sx={{ mt: 1 }}>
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
        <Stack direction="row" useFlexGap flexWrap="wrap" spacing={2} rowGap={0.75} alignItems="center" sx={{ my: 1 }}>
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
