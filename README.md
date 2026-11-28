# Material HUD

Material HUD — системный монитор для Windows 10/11. Объединяет три вещи:

- **оверлей производительности** с уровнями 1–4 в стиле SteamOS / MangoHud;
- **виджет памяти**, как в macOS и Ubuntu: сегментированный бар RAM и цветной график давления памяти;
- **диспетчер процессов**, как `htop`: дерево процессов, фильтры, приоритеты, CPU affinity, инспектор сокетов, файлов и переменных окружения.

Стек: **Tauri 2 (Rust)**, **React 18 + TypeScript**, **MUI v6**. Цвета Material You (Material 3) генерируются из исходного цвета через `@material/material-color-utilities`.

---

## Скриншоты

### Оверлей: уровни 1–4

| Уровень 1 — FPS | Уровень 3 — компактный |
|---|---|
| <img src="docs/overlay-level1.png" alt="Уровень 1" height="60"> | <img src="docs/overlay-level3.png" alt="Уровень 3" width="300"> |

**Уровень 2 — лента в стиле SteamOS:**

<img src="docs/overlay-level2.png" alt="Уровень 2 — лента SteamOS">

**Уровень 4 — дашборд:** CPU, GPU, VRAM, питание, RAM с сегментированным баром, давление памяти, температуры, диски, сеть и потоки CPU в стиле htop (user / kernel / io-dpc / low).

<img src="docs/overlay-level4.png" alt="Уровень 4 — дашборд">

На скриншотах Material HUD запущен без прав администратора, поэтому FPS и frametime пустые.

### Диспетчер процессов (htop)

Дерево процессов, фильтры, приоритеты, CPU affinity, инспектор сокетов, файлов, модулей и переменных окружения.

<img src="docs/htop.png" alt="Диспетчер процессов">

<img src="docs/htop-inspector.png" alt="Инспектор процесса">

### Настройки

| Профили и датчики | Тема и прозрачность |
|---|---|
| <img src="docs/settings-profiles.png" alt="Профили"> | <img src="docs/settings-theme.png" alt="Тема"> |
| **Шрифты и компоновка** | **Система и горячие клавиши** |
| <img src="docs/settings-layout.png" alt="Компоновка"> | <img src="docs/settings-system.png" alt="Система"> |

Скриншоты обновляются скриптом `scripts/screenshots.mjs` (см. раздел «Сборка»).

---

## 1. Архитектура

```
┌──────────────────────────── Rust (src-tauri) ─────────────────────────────┐
│ metrics thread  ─ every intervalMs ─►  emit("metrics", Metrics)  ─┐       │
│   ├─ sysinfo           CPU %, per-core, network                   │       │
│   ├─ PDH               freq, User/Kernel/DPC/IRQ/Priority per CPU,│       │
│   │                    standby/modified/free pages, hard faults,  │       │
│   │                    disk B/s, thermal zones, GPU engines (WDDM)│       │
│   ├─ NVML              NVIDIA load/clocks/°C/fan/W/VRAM           │       │
│   ├─ DXGI              adapter name + VRAM size (AMD/Intel)       │       │
│   ├─ WMI → LHM         CPU °C/W, Hot Spot, RPM, NVMe °C, battery W│       │
│   └─ ETW (ferrisetw)   DXGI/D3D9 Present → FPS, frametime, 1% low │       │
│                                                                   ▼       │
│ tray (dynamic glyph) · global shortcuts · autostart · click-through      │
│ procs::ProcessManager (lazy, only while the htop window is open)          │
│   ├─ sysinfo + Toolhelp32   tree (ppid), threads, user, CPU, WS, private  │
│   ├─ Get/SetPriorityClass, Get/SetProcessAffinityMask, TerminateProcess,  │
│   │   WM_CLOSE, kill tree                                                 │
│   ├─ GetExtendedTcp/UdpTable  sockets (IPv4/IPv6)                         │
│   ├─ ETW Kernel-Network       per-process / per-connection bytes          │
│   └─ NtQueryInformationProcess(ProcessHandleInformation) + DuplicateHandle│
│       → open files; EnumProcessModulesEx → DLLs; PEB → env/cmdline        │
└───────────────────────────────────────────────────────────────────────────┘
            ▲ invoke() commands                     │ events
┌───────────┴──────────────── WebView2 (src) ────────▼──────────────────────┐
│ overlay   (transparent, frameless, always-on-top)  levels 1–4             │
│ settings  (MUI Tabs, live preview)                                         │
│ htop      (process manager + inspector Drawer)                             │
│ processes (top-5 popup card)                                               │
└───────────────────────────────────────────────────────────────────────────┘
```

Бэкенд хранит только последний снимок метрик. История графиков (120 точек, около 2 минут при интервале 1 с) живёт в кольцевых буферах во фронтенде (`src/store.ts`). WebView ничего не опрашивает сам: он подписан на событие `metrics`. Таблица процессов, самый дорогой вызов sysinfo, обновляется только пока открыто окно htop.

### Структура

| Путь | Назначение |
|---|---|
| `src-tauri/src/lib.rs` | окна, команды IPC, цикл сборщика, хоткеи, автозапуск, Acrylic |
| `src-tauri/src/config.rs` | `config.json` (атомарная запись), типизированный вид полей для бэкенда |
| `src-tauri/src/tray.rs` | меню трея и динамическая иконка (растровые цифры 3×5, цвет по порогам) |
| `src-tauri/src/metrics/` | `pdh.rs`, `gpu.rs`, `lhm.rs`, `aida.rs` (AIDA64 shared memory, запуск AIDA64), `fps.rs`, `model.rs`, `mod.rs` (сборщик) |
| `src-tauri/src/pointer.rs` | курсор над оверлеем («Призрак», пропуск кликов, Ctrl) и автопереключение уровня по активному окну |
| `src-tauri/src/procs/` | `mod.rs` (ProcessManager), `win.rs` (Win32), `net.rs` (ETW-трафик) |
| `src/overlay/` | `Overlay.tsx` (окно, уровни 1–4), `blocks.tsx` (блоки метрик) |
| `src/components/charts.tsx` | Area, Lines, Frametime (canvas), PressureGraph, SegmentedBar, htop CoreMeter/CoreGrid |
| `src/htop/` | `Htop.tsx`, `Inspector.tsx`, `AffinityDialog.tsx`, `tree.ts` |
| `src/settings/Settings.tsx` | 4 вкладки настроек и Live Preview |
| `src/i18n.ts` | язык интерфейса: `L("рус", "eng")`, перевод строк бэкенда |
| `scripts/` | `collect-release.mjs` (папка `release\`), `cdp.mjs` и `screenshots.mjs` (DevTools и скриншоты), `make-icon.mjs` |
| `src/theme.ts` | MD3 dynamic color → тема MUI, пресет SteamOS Dark |
| `src/config.ts` | схема конфигурации, значения по умолчанию, deep merge |

---

## 2. Метрики

**CPU.** Загрузка берётся из sysinfo. Реальная частота считается из PDH так же, как в Диспетчере задач: `% Processor Performance × Processor Frequency`. Температура и W берутся из LHM, запасной источник — ACPI Thermal Zone.

**Разбивка ядер в стиле htop.** Источник — PDH `Processor Information(*)`:

- `kernel = % Privileged − (% DPC + % Interrupt)`;
- `io = % DPC + % Interrupt`;
- `low = % Processor − % Priority` (низкоприоритетные и idle-class потоки);
- `user = % User − low`.

Сегменты нормируются так, чтобы их сумма точно совпала с общей загрузкой.

В Windows нет load average. Он эмулируется как экспоненциальное среднее за 1, 5 и 15 минут от величины `занятые CPU + Processor Queue Length`.

**GPU.** Для NVIDIA используется NVML. Для AMD и Intel — PDH `GPU Engine` (загрузка, как в Диспетчере задач) и `GPU Adapter Memory`. Hot Spot и RPM берутся из LHM.

**RAM.** Сегменты бара:

- *Приложения* = In use − Compressed;
- *Сжатая* = рабочий набор процесса `Memory Compression`;
- *Кэш* = Standby + Modified;
- *Свободно* = Free & Zero.

Swap — размер файла подкачки (`Commit Limit − RAM`), умноженный на `Paging File % Usage`.

**Давление памяти.** Уровни выставляются так:

- красный: доступно < 8%, commit > 95% или много hard faults при малом объёме доступной памяти;
- жёлтый: доступно < 20%, сжато > 8% или commit > 85%;
- зелёный: во всех остальных случаях.

**FPS и frametime.** Используется ETW-сессия с событиями `Present_Start` провайдеров DXGI и D3D9 — тот же механизм, что у PresentMon. В процесс игры ничего не внедряется, поэтому это безопасно для анти-читов. Источником FPS выбирается окно на переднем плане, а если оно не рисует кадры — самый активный процесс. `1% low` — среднее худшего 1% кадров за последние 30 с.

---

## 3. Права и датчики

| Возможность | Что нужно |
|---|---|
| CPU/RAM/диск/сеть, NVIDIA GPU, AMD/Intel загрузка | ничего |
| **FPS / Frametime**, сетевой трафик по процессам и соединениям | запуск **от имени администратора** (ETW). В настройках и в htop есть кнопка «Перезапуск от администратора». Альтернатива — добавить пользователя в группу *Performance Log Users* |
| Температура/мощность CPU, Hot Spot, RPM, NVMe °C, W батареи | запущенный [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) (его WMI-провайдер, повторная попытка каждые 15 с) **или AIDA64** с включённой общей памятью: Preferences → Hardware Monitoring → External Applications → *Enable shared memory*. Пропуски LHM заполняются из AIDA64. Material HUD может сам запускать AIDA64 по указанному пути или из папки `aida\` рядом с exe. Куда положить AIDA64 и что в ней включить — **[docs/AIDA64.md](docs/AIDA64.md)**. AIDA64 платная и в репозиторий и релизы не входит |
| FPS без прав администратора | RivaTuner Statistics Server + AIDA64 с общей памятью: FPS берётся из сенсора `RTSS FPS`. Это одно значение в секунду, поэтому frametime грубый, а «1% low» — минимум за минуту |
| Открытые файлы, env и модули чужих/системных процессов | администратор |
| Сегмент «Сжатая память» | рабочий набор защищённого процесса `Memory Compression` читается только с правами администратора; без них сегмент показывает 0 |

Чтобы приложение стартовало с правами администратора автоматически, вместо ключа `Run` нужна задача Планировщика: «При входе в систему», «Выполнять с наивысшими правами», аргумент `--autostart`. Через ключ `Run` повышенные права невозможны: UAC блокирует такой запуск.

Ограничения:

- окно не рисуется поверх игр в **эксклюзивном полноэкранном режиме**: без внедрения в процесс это невозможно. Используйте режим «Borderless / оконный без рамки»;
- Vulkan/OpenGL-игры, которые выводят кадры не через DXGI, не дадут событий Present.

---

## 4. Окно и система

| Что | Где |
|---|---|
| Прозрачное frameless-окно | `tauri.conf.json` → `transparent`, `decorations: false`, `shadow: false` |
| Click-through | `WebviewWindow::set_ignore_cursor_events` (`apply_config`) |
| Под курсором: «Призрак» / «Исчезать и пропускать клики» | поток `pointer` (`pointer.rs`) раз в 50 мс сравнивает `GetCursorPos` с прямоугольником оверлея. Под курсором оверлей гаснет до заданной прозрачности, в режиме «Исчезать» ещё и пропускает клики. **Ctrl** возвращает его, чтобы двигать и нажимать кнопки |
| Автопереключение уровня | тот же поток раз в 400 мс смотрит `GetForegroundWindow`: рабочий стол → подробный уровень, приложение или игра → компактный (по умолчанию 4 / 2). Можно реагировать только на окна, которые перекрывают оверлей |
| Быстрые кнопки | при наведении на оверлей: поверх всех окон, закрепить позицию, клики насквозь, выключить |
| Язык интерфейса | русский / английский, переключатель в Настройках → Система. Меняет оверлей, окна, меню трея и заголовки без перезапуска |
| Поверх игр / на рабочем столе | `set_always_on_top` / `set_always_on_bottom` |
| Блюр | CSS `backdrop-filter` и опциональный нативный **Acrylic** (`set_overlay_effect`): только DWM может размыть рабочий стол под окном |
| Перетаскивание | `startDragging()` после сдвига мыши больше чем на 4 px. Простой клик по CPU/RAM открывает htop |
| Автоматический размер и привязка | `ResizeObserver` → `setSize` → `setPosition` с учётом масштаба монитора |
| Хоткеи | `tauri-plugin-global-shortcut`, перерегистрируются при каждом изменении конфигурации |
| Автозапуск | `tauri-plugin-autostart` (HKCU `…\CurrentVersion\Run`, аргумент `--autostart`). Окно настроек при этом не открывается |
| Без консоли | `windows_subsystem = "windows"` в release |
| Трей | `TrayIconBuilder`. Иконка перерисовывается только при смене значения. Подсказка показывает CPU / RAM / GPU / FPS |
| Один экземпляр | `tauri-plugin-single-instance`: повторный запуск открывает настройки |

Горячие клавиши по умолчанию:

| Клавиши | Действие |
|---|---|
| `Ctrl+Shift+O` | цикл уровней Выкл → 1 → 2 → 3 → 4 |
| `Ctrl+Shift+L` | click-through |
| `Ctrl+Shift+H` | диспетчер процессов (htop) |
| `Ctrl+Shift+F10` | настройки |

Внутри окна htop:

| Клавиша | Действие |
|---|---|
| F3 | поиск |
| F4 | фильтр |
| F5 | дерево |
| F6 | колонки и сортировка |
| F7 / F8 | приоритет выше / ниже |
| F9 | завершить |
| Space | отметить |
| `a` | affinity |
| `l` | сокеты и файлы |
| `e` | окружение |
| Enter | инспектор |
| Del | TerminateProcess |
| ← / → | свернуть / развернуть ветку |

Все клавиши переназначаются в настройках, вкладка «Система и горячие клавиши».

Конфигурация сохраняется автоматически в `%APPDATA%\dev.materialhud.app\config.json`. Экспорт и импорт — во вкладке «Система».

---

## 5. Сборка

Требования:

- Windows 10/11;
- **Rust** (stable, MSVC toolchain);
- **Node.js 20+**;
- Visual Studio Build Tools (C++);
- WebView2 Runtime (встроен в Windows 11).

```powershell
npm install
```

```powershell
npm run tauri dev
```

Release-сборка (`.exe` и установщики NSIS/MSI):

```powershell
npm run release
```

Готовые файлы копируются в папку `release\` в корне проекта:

- `Material HUD_0.1.0_x64-setup.exe` — установщик (для текущего пользователя, загрузчик WebView2 встроен);
- `Material HUD_0.1.0_x64_en-US.msi` — MSI;
- `Material HUD (portable).exe` — портативный exe без установки.

`npm run tauri build` собирает то же самое, но оставляет файлы только в `src-tauri\target\release\` (exe) и `src-tauri\target\release\bundle\` (установщики).

Обновить скриншоты для README: запустить собранное приложение с DevTools на порту 9333 и прогнать скрипт. Он переключает уровни, вкладки настроек и открывает htop, а потом возвращает конфиг как был.

```powershell
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9333'; Start-Process "src-tauri\target\release\material-hud.exe"
```

```powershell
node --experimental-websocket scripts/screenshots.mjs
```

Перегенерировать иконки:

```powershell
npm run icons
```

---

## 6. Интеграция htop-модулей (для существующего проекта)

1. **Бэкенд.** Скопируйте `src-tauri/src/procs/` (`mod.rs`, `win.rs`, `net.rs`). В `lib.rs` нужно:
   - объявить `mod procs;`;
   - добавить поле `procman: Mutex<Option<procs::ProcessManager>>` в состояние;
   - зарегистрировать команды `proc_list`, `proc_kill`, `proc_set_priority`, `proc_get_affinity`, `proc_set_affinity`, `proc_details`;
   - добавить функцию `open_htop` (окно с меткой `htop`);
   - добавить пункт трея `htop` и действие хоткея `openProcesses`.
2. **Features крейта `windows`** в `Cargo.toml`: `Win32_System_Diagnostics_ToolHelp`, `Win32_NetworkManagement_IpHelper`, `Win32_Networking_WinSock`, `Win32_Storage_FileSystem`, `Win32_Security_Authorization`, `Win32_UI_Shell`.
3. **Разбивка CPU.** В `metrics/mod.rs` добавьте:
   - PDH-счётчики `Processor Information(*)` (User/Privileged/DPC/Interrupt/Priority Time);
   - счётчики `System\Processes`, `System\Threads`, `System\Processor Queue Length`;
   - функцию `core_breakdown()`.

   В `model.rs` добавьте `CoreLoad` и поля `breakdown`, `totalBreakdown`, `processes`, `threads`, `loadAvg`, `uptimeSecs`.
4. **Права окон.** Добавьте `"htop"` в `capabilities/default.json` → `windows`.
5. **Фронтенд.**
   - скопируйте `src/htop/` и `CoreMeter` / `CoreGrid` / `CoreLegend` из `charts.tsx`;
   - добавьте маршрут `view=htop` в `main.tsx`;
   - добавьте секции `htop` и `cpu.coreBreakdown` в `config.ts`;
   - добавьте цветовые роли `user` / `kernel` / `io` / `low` в `theme.ts`.
6. **Настройки.** Секции «Клавиши диспетчера процессов (htop Mode)» и переключатель «Цветовая разбивка загрузки ядер» уже есть в `Settings.tsx`.
