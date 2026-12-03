# Material HUD (native)

A Windows 10/11 system monitor that lives in the taskbar — a native port of
[Material HUD](https://github.com/DmitryGrigorov/windows_monitoring_system) to pure Rust + egui.
No WebView, no Node.js: one small exe (about 10 MB), one process.

![Capsule in the taskbar](docs/capsule-en.png)

Since 0.3.0 this native version is the main one. The previous Tauri version (0.2.9) lives in the
[`tauri` branch](https://github.com/DmitryGrigorov/windows_monitoring_system/tree/tauri).

## What works

- **Capsule in the Windows taskbar**: time with a quiet zone code, a Pomodoro ring, CPU, GPU, RAM,
  power, disk and network blocks, optional dividers. Widths are reserved, so nothing jumps. It sits in
  the free space of the taskbar (UI Automation), follows auto-hide, hides for full-screen apps and
  survives an Explorer restart.
- **A card per block**: click a block for a two-minute graph and details — a core heat map and the
  processes that load the processor or memory, GPU memory and clocks, memory pressure, the power
  split, a month calendar with today's tasks. A card can be pinned.
- **Floating capsule** (optional, tray menu or settings): the same blocks in a pill on top of all
  windows, dragged anywhere with the mouse, with the same cards; hidden while a full-screen game runs.
  Ghost mode dims it under the cursor (optionally letting clicks through to the window beneath) or
  while the cursor is away; hold Ctrl to bring it back. The small dot icon in its bottom-right corner
  turns clicking through on and off (the capsule then stays dim; the icon itself never dims). It has its own set of blocks and can be a row
  or a narrow column (the capsule turned by 90°: blocks one under another, cards open on the left or
  right side, as you choose).

![Floating capsule with a card](docs/floating-card-en.png)

![Floating capsule as a column](docs/floating-column-en.png)

![Graphics card](docs/card-gpu-en.png) ![Power card](docs/card-power-en.png)

- **System monitor** (double-click a block, the button on a card, or the tray menu): a rail with live
  resources, a page per resource and a process manager in the spirit of htop — tree or flat list,
  CPU / RAM / VRAM per process, a column chooser, sorting, search and filters, end task / end tree /
  close window, priority.

![System monitor](docs/monitor-gpu-en.png)

- **Process manager in the spirit of htop**: the process tree (F5 switches to a flat list) with PID,
  user, priority, CPU, RAM, GPU memory, disk read / write and CPU time (TIME+); click a header to sort,
  type to search by name, PID, user or command line (F3 or Ctrl+F), filter by owner, active processes
  or GPU memory, pick columns, pause the list. Select one or several rows (Ctrl) to close the window,
  end the task or the whole tree (F9 / Delete, with a confirmation) or change the priority; the same
  actions are in the right-click menu.

![Process manager](docs/monitor-processes-en.png)

*The screenshot shows a demo process list (debug build with `MHUD_DEMO_PROCS=1`), not a real machine.*

- **Planner**: a calendar with tasks for each day and reminders, Pomodoro (click the ring in the
  capsule to start / pause, the mouse wheel for ± minutes) and world clocks — the capsule shows the
  main zone, the mouse wheel on the clock switches it. The calendar has three views — Year, Month
  and Week — and a Today button; click the month or the year in its header to jump through a grid
  of months or years. In Month, up to three dots under a day show how busy it is; in Week, the days
  open and close like an accordion (+ / −) and a busy day's list scrolls.

![Planner: month](docs/planner-en.png)

![Calendar: week](docs/calendar-week-en.png) ![Calendar: year](docs/calendar-year-en.png)

- **Settings** with a side menu (capsules, mini apps — Pomodoro, clocks, calendar — and the app) and a
  live preview of both capsules; a new-version notice
  (notification only, checks GitHub releases); tray icon and menu (also on right-click on the
  capsule), single instance, autostart, Russian / English.

![Settings](docs/settings-en.png)

- **Sensors**: CPU load / clock / temperature / power, GPU (NVML for NVIDIA; DXGI + Windows counters
  for AMD / Intel), RAM with memory pressure, disk and network throughput. CPU temperature and power
  need LibreHardwareMonitor (free, recommended) or AIDA64 shared memory; without a source those
  labels are hidden and the app offers a link to the LibreHardwareMonitor download page. Nothing is
  bundled or downloaded by the app.
- If the app stops unexpectedly (for example when the graphics driver resets during a game), it
  restarts itself; `%APPDATA%\com.materialhud.native\log.txt` records why it stopped.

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
