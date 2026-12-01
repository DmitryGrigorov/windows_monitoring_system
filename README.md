# Material HUD (native)

A Windows 10/11 system monitor that lives in the taskbar — a native port of
[Material HUD](https://github.com/DmitryGrigorov/windows_monitoring_system) to pure Rust + egui.
No WebView, no Node.js: one small exe (about 8 MB), one process.

![Capsule in the taskbar](docs/capsule-en.png)

**Status: early port.** The Tauri version stays the released one until this port catches up.

## What works

- Capsule in the Windows taskbar: time with a quiet zone code, CPU, GPU, RAM, power, disk and
  network blocks, optional dividers (also at the outer edges). Widths are reserved, so nothing jumps.
- Placement in the free space of the taskbar (UI Automation), follows auto-hide, hides for
  full-screen apps, survives an Explorer restart.
- Metrics: CPU load / clock / temperature / power, GPU (NVML for NVIDIA; DXGI + Windows counters
  for AMD / Intel), RAM with memory pressure, disk and network throughput.
- Sensor sources for CPU temperature and power: LibreHardwareMonitor (free, the recommended
  one) or AIDA64 shared memory. Without a source those labels are hidden and the app offers
  a link to the LibreHardwareMonitor download page. Nothing is bundled or downloaded by the app.
- Floating capsule (optional, tray menu or settings): the same blocks in a pill on top of all
  windows, draggable, hidden while a full-screen game runs.
- Settings window with a side menu and a live preview of the capsule; a new-version notice
  (notification only, checks GitHub releases).
- A card per block: click a block to see details — a two-minute graph, a core heat map and
  the processes that load the processor or memory, GPU memory and clocks, memory pressure,
  power split, a month calendar. A card can be pinned; with an auto-hiding taskbar the taskbar
  stays up while a card is open.
- Tray icon and menu (also on right-click on the capsule), single instance, autostart,
  Russian / English.

- System monitor window (double-click a block, the button on a card, or the tray menu): a rail
  with live resources, a detailed page per resource and a process manager in the spirit of
  htop — tree or flat list, CPU / RAM / VRAM per process, a column chooser, sorting, search and
  filters (mine / system, active, using video memory), end task / end tree / close window,
  priority.

- Planner window: a calendar with tasks for each day and reminders, Pomodoro (ring in the
  capsule: click to start / pause, wheel for ± minutes) and world clocks — the capsule shows
  the main zone, the mouse wheel on the clock switches it.

![Graphics card](docs/card-gpu-en.png) ![Power card](docs/card-power-en.png)

![Planner](docs/planner-pomodoro-en.png)

![Settings](docs/settings-en.png)

![System monitor](docs/monitor-gpu-en.png)

## Not ported yet

Per-process network traffic, CPU affinity and the process inspector, .ics subscriptions and
holiday calendars, custom Pomodoro profiles and ambient sounds, FPS,
the floating overlay, hotkeys, a vertical taskbar.

## Build

```powershell
cargo build --release
```

The exe is `target\release\material-hud-native.exe`. Settings are stored in
`%APPDATA%\com.materialhud.native\config.json` (a separate folder: the Tauri version's settings
are not touched).
