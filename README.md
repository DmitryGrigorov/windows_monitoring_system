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
engines — plus a process manager in the spirit of htop.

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

Double-click a block in the capsule, press the button on its card or pick it in the tray menu. On
the left, a rail with every resource and its live graph; on the right, the resource in detail.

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

## In the taskbar

- **Capsule in the Windows taskbar**: CPU, GPU, RAM, power, disk and network blocks, time with a
  quiet zone code and a Pomodoro ring, optional dividers. Widths are reserved, so nothing jumps. It
  sits in the free space of the taskbar (UI Automation), follows auto-hide, hides for full-screen
  apps and survives an Explorer restart.
- **A card per block**: click a block for a two-minute graph and details — a core heat map and the
  processes that load the processor or memory, GPU memory and clocks, memory pressure, the power
  split. A card can be pinned.
- **Floating capsule** (optional, tray menu or settings): the same blocks in a pill on top of all
  windows, dragged anywhere with the mouse, with the same cards; hidden while a full-screen game runs.
  Ghost mode dims it under the cursor (optionally letting clicks through to the window beneath) or
  while the cursor is away; hold Ctrl to bring it back. The small dot icon in its bottom-right corner
  turns clicking through on and off. It has its own set of blocks and can be a row or a narrow
  column (the capsule turned by 90°, cards open on the left or right side).

![Graphics card](docs/card-gpu-en.png) ![Power card](docs/card-power-en.png)

![Floating capsule with a card](docs/floating-card-en.png)

![Floating capsule as a column](docs/floating-column-en.png)

## Sensors

CPU load / clock / temperature / power, GPU (NVML for NVIDIA; DXGI + Windows counters for AMD /
Intel), memory with memory pressure, disks and network from Windows performance counters and the
same sources Task Manager uses. CPU temperature and power need LibreHardwareMonitor (free,
recommended) or AIDA64 shared memory; without a source those labels are hidden and the app offers a
link to the LibreHardwareMonitor download page. Nothing is bundled or downloaded by the app.

On Windows 11 24H2 and later, the Wi-Fi network name and signal need location access for apps; the
network page explains this and opens the right Settings page.

## Also inside: calendar, Pomodoro, world clocks

A planner with a calendar (Year, Month and Week views) and tasks with reminders, Pomodoro (click the
ring in the capsule to start / pause, the mouse wheel for ± minutes) and world clocks — the capsule
shows the main zone, the mouse wheel on the clock switches it.

![Planner: calendar](docs/planner-en.png)

![Planner: Pomodoro](docs/planner-pomodoro-en.png) ![Planner: world clocks](docs/planner-clocks-en.png)

## Settings and the rest

- Settings with a side menu (capsules, mini apps, the app) and a live preview of both capsules.
- A new-version notice (notification only, checks GitHub releases); tray icon and menu (also on
  right-click on the capsule), single instance, autostart, Russian / English.
- If the app stops unexpectedly (for example when the graphics driver resets during a game), it
  restarts itself; `%APPDATA%\com.materialhud.native\log.txt` records why it stopped.

![Settings](docs/settings-en.png)

## Not ported yet

Per-process network traffic and GPU load, CPU affinity and the process inspector, FPS, .ics
subscriptions and holiday calendars, custom Pomodoro profiles and ambient sounds, the floating
overlay, hotkeys, a vertical taskbar.

## Build

```powershell
cargo build --release
```

The exe is `target\release\material-hud-native.exe`. Settings are stored in
`%APPDATA%\com.materialhud.native\config.json` (a separate folder: the Tauri version's settings
are not touched).
