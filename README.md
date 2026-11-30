# Material HUD — Windows monitoring system for Windows 11 / 10

**Material HUD is a Windows monitoring system for Windows 11 and Windows 10** that lives right in the taskbar: CPU, GPU, RAM, network and power at a glance, plus time zones, a calendar, tasks and a Pomodoro timer. It combines:

- a **capsule in the Windows taskbar** (the default mode): time with a time-zone tag, a Pomodoro ring and live sensors, with hover cards and full windows on click;
- **calendar, tasks and Pomodoro**: month view with `.ics` subscriptions (Google, Outlook, iCloud…) and the official holiday calendar, natural-language tasks, meeting reminders, focus timer with statistics;
- an optional floating **performance overlay** with levels 1–4 in the style of SteamOS / MangoHud;
- a **memory widget** like the ones in macOS and Ubuntu: a segmented RAM bar and a colour-coded memory pressure graph;
- a **process manager** like `htop`: process tree, filters, priorities, CPU affinity, and an inspector for sockets, files and environment variables.

Stack: **Tauri 2 (Rust)**, **React 18 + TypeScript**, **MUI v6**. Material You (Material 3) colours are generated from a source colour with `@material/material-color-utilities`.

---

## Taskbar mode

<img src="docs/taskbar-capsule.png" alt="Capsule in the taskbar">

The capsule lives in the free space of the taskbar and never covers Start or app buttons. From left to right:

- **time** of the chosen zone with its city code (`MSK`, `NYC`; the UTC offset for a zone without a city) and the date. The mouse wheel or a click on the code switches the zone;
- **Pomodoro**: a click on the ring starts / pauses, the mouse wheel adds or removes minutes;
- **sensors**: CPU (load, °C, user / kernel / IO micro-bar), GPU (load, °C, VRAM), RAM (used / total, memory-pressure dot), total system power (CPU + GPU, or battery W), network and disk.

Every block has its own card. By default a click opens it (double-click opens the full window); it hides when the cursor leaves the card and the capsule, or on a click elsewhere. "On hover" with a 100–800 ms delay is an option; "Pin" keeps a card open.

- **time** — the primary zone with the date and week, other zones ("Today, +1 h"), a month calendar, today's tasks, Pomodoro status;
- **processor** — load, °C, clock, W, graph, a heatmap of the logical cores with the busiest one, the user / kernel / IO split and the processes using the CPU;
- **graphics** — load, Hot Spot, video memory, clocks, power and its limit, fan, FPS of the game;
- **memory** — used / total and in words whether memory is enough, composition (apps / compressed / cache / free), pressure graph, commit and page file, the processes using memory;
- **network** — download / upload, graph and peak, processes using the network (per-process traffic needs administrator rights);
- **power** — total W, the processor and graphics shares, graph and what is not measured;
- **Pomodoro** — the full timer: start / pause, skip, reset, focus / break, ± minutes, presets.

| Time | Processor | Memory |
|---|---|---|
| <img src="docs/taskbar-hover-time.png" alt="Time card" width="260"> | <img src="docs/taskbar-hover-cpu.png" alt="Processor card" width="260"> | <img src="docs/taskbar-hover-ram.png" alt="Memory card" width="260"> |

**System monitor.** The "open" button of a sensor card (or a double-click on the sensor) opens the matching section of one window, like the Performance tab of Task Manager: Processor, Graphics, Memory, Network, Disk, Power — each with large graphs, the numbers of that resource and the processes using it — plus **Processes**, the htop-style process manager. "All processes" in a section opens the process list sorted by that resource.

| Processor | Memory |
|---|---|
| <img src="docs/monitor-cpu.png" alt="System monitor — Processor" width="420"> | <img src="docs/monitor-ram.png" alt="System monitor — Memory" width="420"> |

Calendar with tasks and Pomodoro, the Pomodoro timer with statistics, time zones (click on the time):

<img src="docs/planner-calendar.png" alt="Calendar and tasks">

| Pomodoro | Time zones |
|---|---|
| <img src="docs/planner-pomodoro.png" alt="Pomodoro" width="420"> | <img src="docs/planner-zones.png" alt="Time zones" width="420"> |

Meeting reminders appear in the bottom-right corner with "Join" for Zoom / Meet / Teams links and "Snooze 5 min"; "Do not disturb" is in the calendar window.

<img src="docs/reminder.png" alt="Reminder" width="380">

<img src="docs/settings-taskbar.png" alt="Taskbar settings">

**How the capsule is attached** (`src-tauri/src/taskbar.rs`, thread `taskbar`, 250 ms):

- the `band` window is a transparent, topmost, non-activating tool window of the app itself. It is deliberately **not** owned by or parented to the taskbar: a cross-process owner or parent ties the input queues of `explorer.exe` and the app together, and one slow call can freeze both. When a click lifts the taskbar above the band, a 50 ms check raises the band again; every window call is asynchronous. A `SetParent` into the taskbar would also break WebView2 transparency on the Windows 11 XAML taskbar;
- placement: `auto` uses the left edge when the Windows 11 icons are centered (`TaskbarAl`; the weather widget sits there — turn it off in Settings → Personalization → Taskbar → Widgets), otherwise the spot left of the notification area (`TrayNotifyWnd`); manual `left` / `tray` and an offset are available;
- height = taskbar thickness (40 / 48 px …), DPI from `GetDpiForWindow`; the frontend reports its content width and Rust sizes the window;
- theme: `SystemUsesLightTheme`, `ColorPrevalence` + `AccentColor` (taskbar light/dark and accent) — the theme mode "Like the taskbar" follows it;
- hidden while the taskbar auto-hides or a full-screen app or presentation runs (`SHQueryUserNotificationState`);
- `explorer.exe` restart: the taskbar HWND changes, the next tick finds it and re-owns the band; nothing to restore by hand.

The floating overlay below is still available: **Settings → Taskbar → "Open as a floating widget"**, or the tray menu.

## Connecting Google Calendar and Outlook

Settings → "Clocks, calendar and Pomodoro" → **Add a calendar by link** (step-by-step instructions are in the app):

- **Google Calendar**: calendar.google.com → ⚙ Settings → choose the calendar on the left → "Integrate calendar" → copy **"Secret address in iCal format"**.
- **Outlook / Microsoft 365**: outlook.com or Outlook on the web → ⚙ Settings → Calendar → Shared calendars → **Publish a calendar** → choose the calendar and "Can view all details" → Publish → copy the **ICS** link.
- iCloud: Calendar → share icon → "Public calendar" → copy the `webcal://` link. Yandex: calendar settings → "Export" → copy the iCal link.

Subscriptions are read-only and synced every N minutes (and on demand). OAuth sign-in and CalDAV are not supported.

## Screenshots

### Overlay: levels 1–4

| Level 1 — FPS | Level 3 — Compact |
|---|---|
| <img src="docs/overlay-level1.png" alt="Level 1" height="60"> | <img src="docs/overlay-level3.png" alt="Level 3" width="300"> |

**Level 2 — SteamOS-style bar:**

<img src="docs/overlay-level2.png" alt="Level 2 — SteamOS bar">

**Level 4 — Dashboard:** CPU, GPU, VRAM, power, RAM with a segmented bar, memory pressure, temperatures, disks, network and htop-style CPU threads (user / kernel / io-dpc / low).

<img src="docs/overlay-level4.png" alt="Level 4 — Dashboard">

The screenshots were taken with Material HUD running without administrator rights, so FPS and frametime are empty.

### Process manager (htop)

Process tree, filters, priorities, CPU affinity, and an inspector for sockets, files, modules and environment variables.

<img src="docs/htop.png" alt="Process manager">

<img src="docs/htop-inspector.png" alt="Process inspector">

### Settings

| SteamOS profiles and sensors | Theme and transparency |
|---|---|
| <img src="docs/settings-profiles.png" alt="Profiles"> | <img src="docs/settings-theme.png" alt="Theme"> |
| **Fonts and layout** | **System and hotkeys** |
| <img src="docs/settings-layout.png" alt="Layout"> | <img src="docs/settings-system.png" alt="System"> |

The screenshots are refreshed by `scripts/screenshots.mjs` (see "Building").

---

## 1. Architecture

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

The backend keeps only the latest metrics snapshot. Chart history (120 points, about 2 minutes at a 1 s interval) lives in ring buffers on the frontend (`src/store.ts`). The WebView does not poll anything itself: it subscribes to the `metrics` event. The process table, the most expensive sysinfo call, is refreshed only while the htop window is open.

### Layout

| Path | Purpose |
|---|---|
| `src-tauri/src/lib.rs` | windows, IPC commands, collector loop, hotkeys, autostart, Acrylic |
| `src-tauri/src/config.rs` | `config.json` (atomic write), typed view of the fields the backend needs |
| `src-tauri/src/tray.rs` | tray menu and dynamic icon (3×5 bitmap digits, colour by threshold) |
| `src-tauri/src/update.rs` | new-version check against GitHub releases (notify only) |
| `src-tauri/src/metrics/` | `pdh.rs`, `gpu.rs`, `lhm.rs`, `aida.rs` (AIDA64 shared memory, launching AIDA64), `fps.rs`, `model.rs`, `mod.rs` (collector) |
| `src-tauri/src/pointer.rs` | cursor over the overlay ("Ghost", click pass-through, Ctrl) and automatic level switching by the foreground window |
| `src-tauri/src/procs/` | `mod.rs` (ProcessManager), `win.rs` (Win32), `net.rs` (ETW traffic) |
| `src/overlay/` | `Overlay.tsx` (window, levels 1–4), `blocks.tsx` (metric blocks) |
| `src/components/charts.tsx` | Area, Lines, Frametime (canvas), PressureGraph, SegmentedBar, htop CoreMeter/CoreGrid |
| `src/htop/` | `Htop.tsx`, `Inspector.tsx`, `AffinityDialog.tsx`, `tree.ts` |
| `src/settings/Settings.tsx` | settings tabs and Live Preview; `TaskbarTabs.tsx` (Taskbar, Mini mode), `PlannerTab.tsx` (clocks, calendars, reminders, Pomodoro) |
| `src-tauri/src/taskbar.rs` | taskbar band: owner window, placement, DPI, taskbar theme, explorer restart, hover card and reminder placement |
| `src/band/` | the capsule (`Band.tsx`) and time-zone helpers |
| `src/preview/Preview.tsx` | hover cards (time / monitor) |
| `src/planner/` | calendar, tasks, Pomodoro, zones, reminders (`service.ts` runs in the band window: Pomodoro engine, `.ics` / isdayoff sync, reminders) |
| `src/wc/` | calendar / tasks / Pomodoro logic ported from World Clock Widget (`.ics` parser, production calendar, natural-language task parser) |
| `src/i18n.ts` | interface language: `L("рус", "eng")`, translation of backend strings |
| `scripts/` | `collect-release.mjs` (the `release\` folder), `cdp.mjs`, `screenshots.mjs` and `screenshots-taskbar.mjs` (DevTools and screenshots), `make-icon.mjs` |
| `src/theme.ts` | MD3 dynamic color → MUI theme, SteamOS Dark preset |
| `src/config.ts` | config schema, defaults, deep merge |

---

## 2. Metrics

**CPU.** Load comes from sysinfo. The real frequency is computed from PDH the same way Task Manager does it: `% Processor Performance × Processor Frequency`. Temperature and W come from LHM, with ACPI Thermal Zone as the fallback.

**htop-style per-core breakdown.** The source is PDH `Processor Information(*)`:

- `kernel = % Privileged − (% DPC + % Interrupt)`;
- `io = % DPC + % Interrupt`;
- `low = % Processor − % Priority` (low-priority and idle-class threads);
- `user = % User − low`.

The segments are normalised so that their sum matches the total load exactly.

Windows has no load average. It is emulated as an exponential average over 1, 5 and 15 minutes of `busy CPUs + Processor Queue Length`.

**GPU.** NVIDIA uses NVML. AMD and Intel use PDH `GPU Engine` (load, as in Task Manager) and `GPU Adapter Memory`. Hot Spot and RPM come from LHM.

**RAM.** Bar segments:

- *Apps* = In use − Compressed;
- *Compressed* = working set of the `Memory Compression` process;
- *Cache* = Standby + Modified;
- *Free* = Free & Zero.

Swap is the page file size (`Commit Limit − RAM`) multiplied by `Paging File % Usage`.

**Memory pressure.** Levels are set as follows:

- red: available < 8%, commit > 95%, or many hard faults while little memory is available;
- yellow: available < 20%, compressed > 8%, or commit > 85%;
- green: everything else.

**FPS and frametime.** An ETW session with `Present_Start` events from the DXGI and D3D9 providers is used, the same mechanism as PresentMon. Nothing is injected into the game process, so it is safe for anti-cheat. The FPS source is the foreground window, or the most active process if that window is not presenting frames. `1% low` is the average of the worst 1% of frames over the last 30 s.

---

## 3. Permissions and sensors

| Feature | Requirement |
|---|---|
| CPU/RAM/disk/network, NVIDIA GPU, AMD/Intel load | nothing |
| **FPS / Frametime**, per-process and per-connection network traffic | running **as administrator** (ETW). "Restart as administrator" is in the tray menu, first on the Settings → Taskbar tab (with what it unlocks) and in htop. Alternatively, add the user to the *Performance Log Users* group |
| CPU temperature/power, Hot Spot, RPM, NVMe °C, battery W | a running [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) (its WMI provider, retried every 15 s) **or AIDA64** with shared memory enabled: Preferences → Hardware Monitoring → External Applications → *Enable shared memory*. Gaps in LHM data are filled from AIDA64. Material HUD can start AIDA64 itself from a configured path or from an `aida\` folder next to the exe. Where to put AIDA64 and what to enable in it: **[docs/AIDA64.md](docs/AIDA64.md)**. AIDA64 is paid and is not included in the repository or the releases |
| FPS without administrator rights | RivaTuner Statistics Server + AIDA64 with shared memory: FPS is read from the `RTSS FPS` sensor. This is one value per second, so frametime is coarse and "1% low" is the minimum over a minute |
| Open files, env and modules of other users' / system processes | administrator |
| "Compressed" memory segment | the working set of the protected `Memory Compression` process can be read only with administrator rights; without them the segment shows 0 |

To have the app start with administrator rights automatically, you need a Task Scheduler task instead of the `Run` key: "At log on", "Run with highest privileges", argument `--autostart`. Elevation is not possible through the `Run` key: UAC blocks such a launch.

Limitations:

- the window is not drawn over games in **exclusive fullscreen**: that is impossible without injecting into the process. Use "Borderless / borderless windowed" mode;
- Vulkan/OpenGL games that do not present frames through DXGI produce no Present events.

---

## 4. Window and system

| What | Where |
|---|---|
| Transparent frameless window | `tauri.conf.json` → `transparent`, `decorations: false`, `shadow: false` |
| Click-through | `WebviewWindow::set_ignore_cursor_events` (`apply_config`) |
| Under the mouse cursor: "Ghost: semi-transparent" / "Fade and pass clicks through" | the `pointer` thread (`pointer.rs`) compares `GetCursorPos` with the overlay rectangle every 50 ms. Under the cursor the overlay fades to the configured opacity, and in "Fade" mode it also passes clicks through. **Ctrl** brings it back so you can drag it and press buttons |
| Auto level switching | the same thread checks `GetForegroundWindow` every 400 ms: desktop → detailed level, app or game → compact level (4 / 2 by default). It can react only to windows that cover the overlay |
| Quick toggle buttons | on hover over the overlay: always on top, lock position, click-through, turn overlay off |
| Interface language | Russian / English, switch in Settings → System and hotkeys. Updates the overlay, windows, tray menu and titles without a restart |
| Over games / on the desktop | `set_always_on_top` / `set_always_on_bottom` |
| Blur | CSS `backdrop-filter` and optional native **Acrylic** (`set_overlay_effect`): only DWM can blur the desktop under the window |
| Dragging | `startDragging()` after the mouse moves more than 4 px. A plain click on CPU/RAM opens htop |
| Automatic sizing and anchoring | `ResizeObserver` → `setSize` → `setPosition`, taking monitor scaling into account |
| Hotkeys | `tauri-plugin-global-shortcut`, re-registered on every config change |
| Autostart | `tauri-plugin-autostart` (HKCU `…\CurrentVersion\Run`, argument `--autostart`). The settings window does not open in this case |
| No console | `windows_subsystem = "windows"` in release |
| Tray | `TrayIconBuilder`. The icon is redrawn only when the value changes. The tooltip shows CPU / RAM / GPU / FPS |
| Single instance | `tauri-plugin-single-instance`: launching again opens the settings |
| New-version check | one minute after start and then every 6 hours the app asks the GitHub API for the latest published release (`releases/latest`) and compares it with its own version. A newer one shows a card in the bottom-right corner ("Download" opens the release page, "Later", "Skip this version") and a "Version … available" item at the top of the tray menu. Nothing is downloaded or installed automatically, and only api.github.com is contacted. Turn it off or check by hand in Settings → System and hotkeys → Updates |

Default hotkeys:

| Keys | Action |
|---|---|
| `Ctrl+Shift+O` | cycle levels Off → 1 → 2 → 3 → 4 |
| `Ctrl+Shift+L` | click-through |
| `Ctrl+Shift+H` | process manager (htop) |
| `Ctrl+Shift+F10` | settings |

Inside the htop window:

| Key | Action |
|---|---|
| F3 | search |
| F4 | filter |
| F5 | tree |
| F6 | columns and sorting |
| F7 / F8 | raise / lower priority |
| F9 | kill |
| Space | tag |
| `a` | affinity |
| `l` | sockets and files |
| `e` | environment |
| Enter | inspector |
| Del | TerminateProcess |
| ← / → | collapse / expand branch |

All keys can be remapped in the settings, on the "System and hotkeys" tab.

The config is saved automatically to `%APPDATA%\dev.materialhud.app\config.json`. Export and import are on the "System and hotkeys" tab.

---

## 5. Building

Requirements:

- Windows 10/11;
- **Rust** (stable, MSVC toolchain);
- **Node.js 20+**;
- Visual Studio Build Tools (C++);
- WebView2 Runtime (built into Windows 11).

```powershell
npm install
```

```powershell
npm run tauri dev
```

Release build (`.exe` and NSIS/MSI installers):

```powershell
npm run release
```

The finished files are copied to the `release\` folder in the project root:

- `MaterialHUD-<version>-setup.exe` — installer (per-user, with the WebView2 bootstrapper embedded);
- `MaterialHUD-<version>-x64.msi` — MSI;
- `MaterialHUD-<version>-portable.exe` — portable exe, no installation needed.

Only the current version is kept there: the script removes older installers from `release\` and from the Tauri bundle folders.

`npm run tauri build` builds the same thing but leaves the files only in `src-tauri\target\release\` (exe) and `src-tauri\target\release\bundle\` (installers).

To refresh the README screenshots, start the built app with DevTools on port 9333 and run the script. It switches levels and settings tabs, opens htop, and then restores the config.

```powershell
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9333'; Start-Process "src-tauri\target\release\material-hud.exe"
```

```powershell
node --experimental-websocket scripts/screenshots.mjs
```

To regenerate the icons:

```powershell
npm run icons
```

---

## 6. Integrating the htop modules (into an existing project)

1. **Backend.** Copy `src-tauri/src/procs/` (`mod.rs`, `win.rs`, `net.rs`). In `lib.rs`:
   - declare `mod procs;`;
   - add a `procman: Mutex<Option<procs::ProcessManager>>` field to the state;
   - register the commands `proc_list`, `proc_kill`, `proc_set_priority`, `proc_get_affinity`, `proc_set_affinity`, `proc_details`;
   - add an `open_htop` function (a window labelled `htop`);
   - add an `htop` tray item and an `openProcesses` hotkey action.
2. **`windows` crate features** in `Cargo.toml`: `Win32_System_Diagnostics_ToolHelp`, `Win32_NetworkManagement_IpHelper`, `Win32_Networking_WinSock`, `Win32_Storage_FileSystem`, `Win32_Security_Authorization`, `Win32_UI_Shell`.
3. **CPU breakdown.** In `metrics/mod.rs`, add:
   - PDH counters `Processor Information(*)` (User/Privileged/DPC/Interrupt/Priority Time);
   - the counters `System\Processes`, `System\Threads`, `System\Processor Queue Length`;
   - a `core_breakdown()` function.

   In `model.rs`, add `CoreLoad` and the fields `breakdown`, `totalBreakdown`, `processes`, `threads`, `loadAvg`, `uptimeSecs`.
4. **Window permissions.** Add `"htop"` to `capabilities/default.json` → `windows`.
5. **Frontend.**
   - copy `src/htop/` and `CoreMeter` / `CoreGrid` / `CoreLegend` from `charts.tsx`;
   - add the `view=htop` route in `main.tsx`;
   - add the `htop` and `cpu.coreBreakdown` sections to `config.ts`;
   - add the colour roles `user` / `kernel` / `io` / `low` to `theme.ts`.
6. **Settings.** The "Process manager keys (htop Mode)" section and the "Color-coded per-core load breakdown" switch already exist in `Settings.tsx`.
