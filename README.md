# Material HUD (native)

[![Latest release](https://img.shields.io/github/v/release/DmitryGrigorov/windows_monitoring_system?label=release)](https://github.com/DmitryGrigorov/windows_monitoring_system/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/DmitryGrigorov/windows_monitoring_system/total)](https://github.com/DmitryGrigorov/windows_monitoring_system/releases)
![Windows 10 / 11](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D4?logo=windows&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-2021-DEA584?logo=rust&logoColor=white)
![egui 0.37](https://img.shields.io/badge/egui-0.37-6E56CF)
![Portable exe ~10 MB](https://img.shields.io/badge/portable%20exe-~10%20MB-2EA44F)
[![Last commit](https://img.shields.io/github/last-commit/DmitryGrigorov/windows_monitoring_system/main)](https://github.com/DmitryGrigorov/windows_monitoring_system/commits/main)

A **system monitor for Windows 10/11** that lives in the taskbar: live CPU, GPU, memory, disk, network
and power in a small capsule, a card with two-minute graphs for every block and a full System Monitor
with what Task Manager shows — per-core load, memory modules, every disk and network adapter, GPU
engines — plus a process manager in the spirit of htop. The System Monitor, the planner and the
settings live in **one window**, switched by tabs at the top.

A native port of [Material HUD](https://github.com/DmitryGrigorov/windows_monitoring_system) to pure
Rust + egui. No WebView, no Node.js: one small exe (about 10 MB), one process, 1–1.5 % of one core
when idle.

![Capsule in the taskbar](docs/capsule-en.png)

## Why

The idea grew out of tools I liked on other systems: **htop** in the terminal, the system monitors
and small always-visible status widgets of **macOS** and **Linux** desktops, and the simple, calm
**clock widgets on Xiaomi** phones. They show what the machine is doing at a glance, without opening
a heavy app. I wanted the same kind of widgets not only on one particular OS but on **Windows** too,
so Material HUD puts them where Windows already has room for them: the taskbar.

Since 0.3.0 this native version is the main one. The previous Tauri version (0.2.9) lives in the
[`tauri` branch](https://github.com/DmitryGrigorov/windows_monitoring_system/tree/tauri).

## System Monitor

The main window has three sections — **System monitor**, **Planner** and **Settings** — with tabs at the
top. Double-click a block in the capsule, press the button on its card or pick System monitor in the
tray menu, and the window opens on that resource; if it is already open, it comes to the front. On the
left, a rail with every resource and its live graph; on the right, the resource in detail.

The toolbar opens Health and World clocks directly. Use Alt+Left / Alt+Right for screen history,
Ctrl+1 / 2 / 3 for the main sections, Ctrl+, for Settings and Ctrl+Shift+L to change light/dark mode.
With a custom palette the theme button opens its editor. Every capsule card has a Settings button.

**Health** reads the [NVMe SMART log](https://learn.microsoft.com/en-us/windows/win32/fileio/working-with-nvme-devices)
once a minute on supported drives. The estimate of life left is 100% minus reported wear, floored at zero.
The app flags wear at 90%, low spare or media errors. A critical device warning overrides that estimate.
Other drives show [Windows health](https://learn.microsoft.com/en-us/windows-hardware/drivers/storage/msft-physicaldisk)
and any available [reliability counters](https://learn.microsoft.com/en-us/windows-hardware/drivers/storage/msft-storagereliabilitycounter).
A dash indicates unavailable data. CPU/GPU temperatures and memory pressure describe current conditions.

- **Processor**: load and temperature over two minutes, every logical core with user / kernel /
  IO split, clock, power, processes, threads, handles, uptime and load average; the specifications
  — base speed, sockets, cores, logical processors, virtualization, L1 / L2 / L3 cache; the
  processes that load it most.
- **Graphics card**: load and temperature, the 3D, Copy, Video Encode and Video Decode engines with
  their own graphs, dedicated and shared memory, hot spot, fan, power and limit, core and memory
  clocks, driver version and date.
- **Memory**: what it is made of (apps, compressed, cache, free), memory pressure over two minutes,
  committed, page file, standby, paged and non-paged pools; the modules — type and speed (DDR4
  2666 MT/s), slots used, form factor, hardware reserved; who takes the most memory.
- **Disks**: every physical disk separately, as in Task Manager — model and type (NVMe, SATA,
  USB), letters, active time and response time, read and write, capacity, formatted, system disk,
  page file.
- **Network**: every connected adapter — receive and send over two minutes, connection type, link
  speed, Wi-Fi network and signal, IPv4 / IPv6 addresses, DNS suffix.
- **Power**: processor + graphics card over two minutes, who draws what, average and peak.

![System Monitor: processor](docs/monitor-cpu-en.png)

![System Monitor: disks](docs/monitor-disk-en.png)

![System Monitor: graphics card](docs/monitor-gpu-en.png)

![System Monitor: network](docs/monitor-net-en.png)

![System Monitor: memory](docs/monitor-ram-en.png)

### Process manager

The process tree (F5 switches to a flat list) with program icons, PID, user, priority, CPU, RAM,
GPU memory, disk read / write and CPU time (TIME+). Click a header to sort, type to search by name,
PID, user or command line (F3 or Ctrl+F), filter by owner, active processes or GPU memory, pick
columns, pause the list. Select one or several rows (Ctrl) to close the window, end the task or the
whole tree (F9 / Delete, with a confirmation) or change the priority; the same actions are in the
right-click menu.

![Process manager](docs/monitor-processes-en.png)

*The screenshots show a demo process list and demo network adapters (debug build with
`MHUD_DEMO_PROCS=1` and `MHUD_DEMO_NET=1`), not a real machine's.*

<details>
<summary><b>По-русски: главное окно и Системный монитор</b></summary>

В главном окне три раздела — **Системный монитор**, **Планировщик** и **Настройки**, — они переключаются
вкладками сверху. Двойной щелчок по блоку капсулы, кнопка на его карточке или пункт «Системный монитор»
в меню трея открывают окно на нужном ресурсе; если окно уже открыто, оно выходит на передний план. Слева —
список ресурсов с живыми графиками, справа — выбранный ресурс подробно.

**Здоровье** показывает состояние дисков, данные SMART для поддерживаемых NVMe и доступные
счётчики Windows. При износе от 90%, нехватке резервных блоков или ошибках носителя появится
предупреждение. Остаток ресурса — оценка по износу. Она не позволяет предсказать дату отказа.
Температура процессора, видеокарты и нагрузка на память отражают текущие условия работы.

**Навигация.** Alt+← и Alt+→ перемещают по истории экранов. Ctrl+1, Ctrl+2 и Ctrl+3 открывают
монитор, планировщик и настройки. Ctrl+, открывает настройки, Ctrl+Shift+L меняет тему.
Для своей палитры эта кнопка открывает редактор цветов. Шестерёнка в любой карточке ведёт в настройки.

**Часовые пояса.** Щёлкните по шкале или перетащите отметку для сравнения времени с шагом
15 минут. «Сейчас» вернёт текущее время. Дневной цвет обозначает местное время с 07:00 до 19:00.
Круглый переключатель выбирает часы для виджета. «Сделать рабочим» меняет пояс планировщика
и сохраняет моменты встреч. Рабочий день и обед общие с календарём. В карточке часов можно
листать города колёсиком и открыть полное сравнение по ссылке «Часовые пояса».

- **Процессор**: загрузка и температура за две минуты, каждое логическое ядро с долями пользователя,
  ядра системы и ввода-вывода, частота, мощность, процессы, потоки, дескрипторы, время работы и средняя
  нагрузка; характеристики — базовая скорость, сокеты, ядра, логические процессоры, виртуализация,
  кэши L1 / L2 / L3; процессы, которые нагружают его сильнее всего.
- **Видеокарта**: загрузка и температура, движки 3D, Copy, Video Encode и Video Decode со своими
  графиками, выделенная и общая память, горячая точка, вентилятор, мощность и её предел, частоты ядра и
  памяти, версия и дата драйвера.
- **Память**: из чего она складывается (приложения, сжатая, кэш, свободная), давление памяти за две
  минуты, выделенная, файл подкачки, резерв, выгружаемый и невыгружаемый пулы; модули — тип и скорость
  (DDR4 2666 MT/s), занятые гнёзда, форм-фактор, резерв оборудования; кто занимает больше всего памяти.
- **Диски**: каждый физический диск отдельно, как в Диспетчере задач, — модель и тип (NVMe, SATA, USB),
  буквы, активное время и время отклика, чтение и запись, ёмкость, размечено, системный диск, файл
  подкачки.
- **Сеть**: каждый подключённый адаптер — приём и отдача за две минуты, тип подключения, скорость
  канала, сеть Wi-Fi и сигнал, адреса IPv4 / IPv6, DNS-суффикс.
- **Питание**: процессор и видеокарта за две минуты, кто сколько потребляет, среднее и пик.

**Менеджер процессов.** Дерево процессов (F5 — плоский список) со значками программ, PID, пользователем,
приоритетом, CPU, RAM, видеопамятью, чтением / записью диска и временем процессора (TIME+). Щелчок по
заголовку сортирует, поиск — по имени, PID, пользователю или командной строке (F3 или Ctrl+F), фильтры —
по владельцу, активным процессам и видеопамяти; можно выбрать столбцы и поставить список на паузу.
Выделите одну или несколько строк (Ctrl), чтобы закрыть окно, завершить процесс или всё дерево (F9 /
Delete, с подтверждением) или поменять приоритет; те же действия есть в меню по правому щелчку.

*На снимках — вымышленный список процессов и вымышленные сетевые адаптеры (debug-сборка с
`MHUD_DEMO_PROCS=1` и `MHUD_DEMO_NET=1`), а не данные настоящего компьютера.*

</details>

## In the taskbar

On first launch, **Settings → Taskbar** opens with the capsule and all taskbar blocks off.
Turn on **Show the capsule in the taskbar** and choose the blocks you want. System Monitor
works even with the capsule hidden. Updates preserve your existing choices.

- **Capsule in the Windows taskbar**: CPU, GPU, RAM, power, disk and network blocks, time with a
  quiet zone code, optional dividers. Widths are reserved, so nothing jumps. It
  sits in the free space of the taskbar (UI Automation), follows auto-hide, hides for full-screen
  apps and survives an Explorer restart.
- **A card per block**: click a block for a two-minute graph and details — a core heat map and the
  processes that load the processor or memory, GPU memory and clocks, memory pressure, the power
  split. A card can be pinned.
- **Floating capsule** (optional, tray menu or settings): the same blocks in a pill on top of all
  windows, dragged anywhere with the mouse, with the same cards. It hides while a full-screen app runs,
  or, with **Over games** on, stays on top of borderless / windowed full-screen games as an overlay.
  Ghost mode dims it under the cursor (optionally letting clicks through to the window beneath) or
  while the cursor is away; hold Ctrl to bring it back. The small dot icon in its bottom-right corner
  turns clicking through on and off. It has its own set of blocks and can be a row or a narrow
  column (the capsule turned by 90°, cards open on the left or right side).

![Graphics card](docs/card-gpu-en.png) ![Power card](docs/card-power-en.png)

![Floating capsule with a card](docs/floating-card-en.png)

![Floating capsule as a column](docs/floating-column-en.png)

## Sensors

CPU load and clock, GPU (NVML for NVIDIA; DXGI + Windows counters for AMD / Intel), memory with
memory pressure, disks and network come from Windows performance counters and the same sources Task
Manager uses — they always work.

On Windows 11 24H2 and later, the Wi-Fi network name and signal need location access for apps; the
network page explains this and opens the right Settings page.

**CPU temperature and power** are something Windows does not give to apps: they need a sensor driver.
Pick the source in Settings → Data sources → Processor sensors:

| Source | What you need |
|---|---|
| **Built-in** | The [PawnIO](https://pawnio.eu/) driver, installed once. The app runs as administrator. AMD Ryzen (Zen 1–5) and Intel. |
| **LibreHardwareMonitor** | [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/latest) running as administrator. Free, any processor. |
| **AIDA64** | AIDA64 with Preferences → External Applications → Shared Memory turned on. |
| **Auto** (default) | Uses whatever answers: LibreHardwareMonitor, then AIDA64, then built-in. |

### Built-in sensors (PawnIO)

The built-in source reads the processor's own registers — no AIDA64 or LibreHardwareMonitor running in
the background:

- **Temperature.** On AMD Ryzen it is Tctl / Tdie. On Intel it is the package sensor, or the core sensor on processors without one.
- **Power.** The package power comes from the RAPL energy counter.

The registers are read through **PawnIO**, an open-source driver signed by Microsoft, the same one
LibreHardwareMonitor uses since 0.9.5. The app does not ship its own kernel driver. Windows loads only
drivers signed by Microsoft, and blocks known vulnerable hardware-access drivers.

1. Install PawnIO once (administrator rights are needed). Use the installer from [pawnio.eu](https://pawnio.eu/) or run:

   ```powershell
   winget install namazso.PawnIO
   ```

2. Run Windows Monitoring System **as administrator**: Windows opens the PawnIO device only to
   elevated programs.
3. Choose **Built-in** (or leave **Auto**). The readings appear within 30 seconds.

The app talks to the driver through `DeviceIoControl` and loads PawnIO's official signed modules,
unmodified: `AMDFamily17` and `IntelMSR` from
[PawnIO.Modules](https://github.com/namazso/PawnIO.Modules) (LGPL-2.1), kept in `resources/pawnio`.
It only reads sensor registers and changes no hardware settings.

Intel support follows LibreHardwareMonitor's code, but it has not been tested on real Intel hardware
yet. If the readings look wrong, please open an issue with your processor model.

### No source? The app works anyway

Without a source, the temperature and power labels are hidden — no dashes. On the first start the
app shows a one-time card that offers to explain how to turn the sensors on. Settings → Data
sources then lists the three ways side by side. Turning the sensors on is optional.

The app installs nothing, downloads nothing, starts no other programs and sends your readings nowhere.
Every link opens the authors' official pages.

<details>
<summary><b>По-русски: датчики процессора</b></summary>

Загрузка и частота процессора, видеокарта (NVML у NVIDIA; DXGI и счётчики Windows у AMD / Intel),
память с давлением памяти, диски и сеть берутся из счётчиков производительности Windows и тех же
источников, что у Диспетчера задач, — они работают всегда.

В Windows 11 24H2 и новее имя сети Wi-Fi и уровень сигнала доступны только с разрешением на доступ к
местоположению; страница сети объясняет это и открывает нужный раздел параметров.

**Температуру и мощность процессора** Windows приложениям не отдаёт: для них нужен драйвер датчиков.
Источник выбирается в Настройках → Источники данных → Датчики процессора:

| Источник | Что нужно |
|---|---|
| **Встроенный** | Драйвер [PawnIO](https://pawnio.eu/), установленный один раз. Приложение запущено от имени администратора. AMD Ryzen (Zen 1–5) и Intel. |
| **LHM** | [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/latest), запущенный от имени администратора. Бесплатный, любой процессор. |
| **AIDA64** | AIDA64 с включённым Preferences → External Applications → Shared Memory. |
| **Авто** (по умолчанию) | Берёт то, что отвечает: LibreHardwareMonitor, затем AIDA64, затем встроенный. |

#### Встроенные датчики (PawnIO)

Встроенный источник читает регистры самого процессора — без AIDA64 и LibreHardwareMonitor в фоне:

- **Температура.** На AMD Ryzen — Tctl / Tdie. На Intel — датчик всего процессора, а у процессоров без него — датчик ядра.
- **Мощность.** Мощность всего процессора — по счётчику энергии RAPL.

Регистры читаются через **PawnIO** — драйвер с открытым кодом, подписанный Microsoft; на него же
перешёл LibreHardwareMonitor с версии 0.9.5. Своего драйвера ядра приложение не ставит: Windows
загружает только драйверы с подписью Microsoft и блокирует известные уязвимые драйверы доступа к
оборудованию.

1. Один раз установите PawnIO (нужны права администратора) — установщиком с [pawnio.eu](https://pawnio.eu/) или командой:

   ```powershell
   winget install namazso.PawnIO
   ```

2. Запускайте Windows Monitoring System **от имени администратора**: устройство PawnIO Windows
   открывает только программам с повышенными правами.
3. Выберите **Встроенный** (или оставьте **Авто**). Показания появятся в течение 30 секунд.

Приложение говорит с драйвером через `DeviceIoControl` и загружает официальные подписанные модули
PawnIO без изменений: `AMDFamily17` и `IntelMSR` из
[PawnIO.Modules](https://github.com/namazso/PawnIO.Modules) (LGPL-2.1), они лежат в `resources/pawnio`.
Оно только читает регистры датчиков и не меняет настроек оборудования.

Поддержка Intel повторяет код LibreHardwareMonitor, но на настоящем процессоре Intel ещё не
проверялась. Если показания выглядят неверно, откройте issue и укажите модель процессора.

#### Нет источника? Приложение всё равно работает

Без источника подписи температуры и мощности скрыты — без прочерков. При первом запуске приложение
один раз показывает карточку с предложением объяснить, как включить датчики; в Настройках →
Источники данных три способа перечислены рядом. Включать датчики не обязательно.

Приложение ничего не устанавливает, ничего не скачивает, не запускает другие программы и никуда не
отправляет ваши показания. Все ссылки ведут на официальные страницы авторов.

</details>

## Also inside: calendar and world clocks

The Planner section of the main window (double-click the clock in the capsule, or pick it
in the tray menu): a calendar (Year, Month and Week views), meetings and tasks typed in one line
("Call with @Anna tomorrow 3pm 45 min CET !high — agenda"), a day timeline you can click, drag and
resize with the mouse, a task card for editing, a Kanban board, Outlook-style invites and `.ics`,
recurring busy time (lunch, gym — every day, on weekdays, on chosen days every N weeks, monthly) and
world clocks — the capsule shows the main zone's code in the corner of the time, the mouse wheel on the clock
switches it.

Click or drag a city timeline to compare the same instant across cities in 15-minute steps.
Choose Now to resume the live clock. The day colour marks 07:00–19:00 local time. The radio
button selects the taskbar clock independently of the working time zone. Working hours and lunch
are shared with the calendar. Click the zone list on the compact clock card for the full view.

![Planner: calendar](docs/planner-en.png)

![Planner: world clocks](docs/planner-clocks-en.png)

## Settings and the rest

- The Settings section of the main window: a side menu (capsules, mini apps, the app) and a live preview
  of both capsules.
- Themes: Auto (follows the Windows taskbar), Dark or Light; Material You, Graphite, High contrast or
  your own five colours. Contrast is kept automatically — main text at least 7 : 1, everything else at
  least 4.5 : 1, in the capsules too.
- Signed portable updates from 5.35.125.244 over HTTPS. Starting with 0.3.33, the app checks
  after one minute and every five minutes. It downloads in the background, verifies the signature
  and SHA-256, then restarts automatically after 30 seconds. Unsaved planner drafts, recent input
  and full-screen apps postpone the restart. Older clients install on the next launch.
  Keep the original portable filename and run without elevation. The old executable stays beside
  the new one for rollback. Turn off **Automatic updates** under **Settings → System and updates**
  to keep notifications only. Version 0.3.30 moves to the GitHub Actions signing key. Clients on
  0.3.29 receive 0.3.30 first. [Publishing guide in Russian](docs/updates.md).
- Tray icon and menu (also on right-click on the capsule), single instance, autostart, Russian / English.
- If the app stops unexpectedly (for example when the graphics driver resets during a game), it
  restarts itself; `%APPDATA%\com.materialhud.native\log.txt` records why it stopped.

![Settings: appearance, dark theme](docs/settings-en.png)

![Settings: appearance, light theme](docs/settings-light-en.png)

## Not ported yet

Per-process network traffic and GPU load, CPU affinity and the process inspector, FPS, .ics
subscriptions and holiday calendars, the floating
overlay, global hotkeys, a vertical taskbar.

## Build

```powershell
cargo build --release
```

The exe is `target\release\material-hud-native.exe`. Settings are stored in
`%APPDATA%\com.materialhud.native\config.json` (a separate folder: the Tauri version's settings
are not touched).
