# Material HUD — guide for Claude

A Windows 10/11 system monitor: an overlay in the style of SteamOS/MangoHud (levels 1–4), memory widgets in the style of macOS, and an htop-like process manager.
Stack: Tauri 2 (Rust, `windows` 0.62 crate) + React 18 + TypeScript + MUI v6, Material You colours.
The architecture, the data sources and the file layout are in [README.md](README.md). Read it first. This file covers only what is not obvious from the code.

The user writes in Russian. Answer in Russian.

## Commands

| What | Command |
|---|---|
| Type check (frontend) | `npx tsc --noEmit -p .` |
| Type check (backend) | `cd src-tauri && cargo check` |
| Rust tests | `cd src-tauri && cargo test` (there is a parser test for AIDA64 in `metrics/aida.rs`) |
| Dev | `npm run tauri dev` (Vite on port **14520**) |
| UI overflow test | `npm run check:ui` against an app started with DevTools on port 9333 (`scripts/check-overflow.mjs`): walks the capsule, all cards, planner tabs and Pomodoro phases, monitor sections, settings tabs and a reminder, in Russian and English, and reports text that is clipped, cut by a parent, sticks out of a round container, overlaps other text or leaves the window. Exit code 1 on findings; restores the config. Run it after any UI text or layout change |
| Release | `npm run release`. This runs `tauri build` and then `scripts/collect-release.mjs`, which copies the portable exe, the NSIS and the MSI into `./release` |

- **Before `npm run release`, Material HUD must not be running.** The running `target/release/material-hud.exe` or `release/*.exe` is locked, and the build or the copy fails with EPERM. Ask the user to close it via tray → "Выход"/"Quit". Killing the process yourself is blocked by the permission settings.
- `collect-release.mjs` deletes the *files* inside `release/`, not the folder itself, because the folder is often open in Explorer. It keeps **only the current version** (the user asked for this), named like the GitHub assets — `MaterialHUD-<version>-setup.exe`, `-x64.msi`, `-portable.exe` — and also deletes older installers from `target/release/bundle/{nsis,msi}` (`tauri build` never cleans them). So `gh release create vX.Y.Z release/*.exe release/*.msi` uploads exactly the right three files.
- Git: `https://github.com/DmitryGrigorov/windows_monitoring_system`, branch `main`. **The repository is public:** never commit `release/`, `aida/`, personal paths or anything from `%APPDATA%`. Releases go to GitHub Releases (`gh release create vX.Y.Z release/*`), and only when the user asks.

## Checking in the running application (CDP)

WebView2 exposes DevTools when started like this:

```powershell
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9333'; Start-Process "E:\works\windows_monitoring_system\src-tauri\target\release\material-hud.exe"
```

Next, use a small Node script that connects over CDP (`node --experimental-websocket cdp.mjs <url-substring> <png|-> <js>`). It finds the target by URL substring (`overlay`, `view=settings`, `view=htop`), runs the JS and saves a screenshot. The script is `scripts/cdp.mjs`. `scripts/screenshots.mjs` uses it to take the README screenshots in `docs/` and then puts the config back.
- **README.md and docs/ are in English, and so are the screenshots.** The script switches the UI to English for the capture. The overlay screenshots are taken with a transparent background and then placed onto the "wallpaper" from Live Preview, with a 24 px margin, inside the settings window. The hover toolbar is hidden while capturing.

- Window bounds and live data can be checked from JS. For layout problems, measure `getBoundingClientRect` and compare with `scrollWidth`.
- The tray menu opens only on right-click. Computer-use gives the taskbar only the "click" tier, so it cannot open the menu. Ask the user to check it.
- If you change the config during a check (level, language, lock), put it back afterwards.
- Elevated launch (UAC) is done by the user. Admin rights are needed for ETW FPS and for per-process traffic.

## Taskbar mode (main mode since 2026-11-29)

- **`band` window** — the capsule in the Windows taskbar (`src/band/Band.tsx`): time with a UTC-offset tag on the far left, then the Pomodoro ring, then the sensors (CPU, GPU, RAM, Σ W, net, disk). The user asked for this order and for *no city names* in the capsule.
- **`src-tauri/src/taskbar.rs`** (thread `taskbar`, 250 ms): the band is a top-level transparent **topmost** tool window + `WS_EX_NOACTIVATE`, with **no owner and no parent from explorer.exe**: a cross-process owner (`GWLP_HWNDPARENT = Shell_TrayWnd`, used up to 0.2.2) attaches input queues and deadlocked with explorer (WER `AppHangXProcB1`, frozen taskbar, app closed as hung); `SetParent` also breaks WebView2 transparency. A 50 ms check (`covered_by`) re-raises the band when a click lifts the taskbar above it; all window calls from the thread are async (`SWP_ASYNCWINDOWPOS`, `ShowWindowAsync`). Placement `auto`: left edge when `TaskbarAl` says centered, otherwise left of `TrayNotifyWnd`. Height = taskbar thickness, DPI from `GetDpiForWindow`. Hidden on auto-hide and full-screen (`SHQueryUserNotificationState`). Explorer restart = new HWND, found on the next tick. Theme from `SystemUsesLightTheme` / `ColorPrevalence` / `AccentColor` → event `taskbar-state`.
- **Auto-hide taskbar** (all in `taskbar.rs`, checked live on 2026-11-29 with the user's auto-hide taskbar):
  - The band hides at the first pixel of the slide (`inside < thick - 1`) and shows when the taskbar is fully up; with auto-hide the slide is watched every 16 ms (`slide_watch`: a moved taskbar rect triggers a full tick at once). Riding a half-hidden taskbar, or the old 250 ms / ¾ threshold, looked like flicker and a widget floating over the desktop.
  - Card open + auto-hide → the taskbar is made the **foreground window** (`TaskbarFocusHold`, `set_foreground` with an empty `SendInput` to lift the foreground lock, as PowerToys does); Explorer does not auto-hide its foreground taskbar. When the card closes, focus goes back to the previous window (only if the taskbar still has it). An owner window (`Shell_TrayWnd`) does NOT stop auto-hide — tested.
  - `held` (band keeps its own backdrop while the taskbar slid away) applies only with an open card — a fallback for when Windows refuses the foreground switch.
  - Activating the taskbar makes WebView2 send a false `document mouseleave` to the band; the card therefore asks `preview_cursor_inside` (Rust: band, card or the strip between them, ±8 px — not the whole bounding box) before hiding.
  - The watchdog repeats `preview-leave` every full tick (~240 ms); `scheduleHide` in Preview.tsx must not restart a pending 250 ms timer, or the card never closes.
  - Test scripts that move the real cursor (reveal → click → card → away) must restore it; on this PC `FindWindowW($null, …)` from PowerShell needs `[NullString]::Value`.
- **Free space on the taskbar** (`src-tauri/src/taskbar_layout.rs`, thread `taskbar-layout`, every 1.5 s): the Win32 children of the Windows 11 taskbar (`Start`, `MSTaskSwWClass`) are stale stubs, so the real spans of Start, Search, Task View, Widgets, Copilot, app buttons and the tray come from UI Automation (`Shell_TrayWnd` → `DesktopWindowContentBridge` → descendants). `place()` puts the band into a free gap: the first one from the left for a centered taskbar (so after the Widgets/weather button), the last one before the tray when Start is on the left; no gap → the old fallback. Unit tests cover centered, centered + Widgets, Start-left, no room. Checked live on the user's taskbar (2026-11-29): centered, Start on the left (band before the tray), centered + Widgets (weather button 6..158 px, band from 166). On this Windows build (26300) Explorer ignores a registry change of `TaskbarAl` and the value does not reflect the real alignment, so alignment comes from the Start button's position and layouts are switched by the user in Settings.
- **Vertical taskbar** (left/right): `Sensor` renders `VCell` — a centred column (label, value, short secondary: «55°», «15.5Г», «↓1.2M»), no micro-graphs, time without seconds. Check it without moving the user's taskbar: emit a fake `taskbar-state {edge:"left", thickness:62}` to the band over CDP and render it in a 62 px viewport (`Emulation.setDeviceMetricsOverride`).
- **`preview` window** — hover cards (`src/preview/Preview.tsx`). The band emits `preview-show {kind,x,w}` / `preview-leave` / `preview-hide`; the card measures itself and calls `place_preview`. Look: Windows 11 flyout in MD3 colours, opaque, sentence-case section titles (the user disliked all-caps labels, chips and IANA ids).
- **`planner` window** — calendar + tasks + Pomodoro + zones (`src/planner/`), ported from World Clock (`E:\works\windows_time_widget`). Ported shared logic lives verbatim in `src/wc/` (Russian-key `tr()` + `i18n-en.ts`, language follows HUD). The band window runs `startPlannerService()` (Pomodoro engine, .ics / isdayoff sync); other windows talk to it with events (`pomodoro-cmd`, `pomodoro-changed`, `events-get`, `events-changed`). Data: `store_read/store_write` (notes, pomodoro, calendar-cache JSON next to config.json), `http_get` (ureq) for .ics.
- **Cards per capsule block** (time, Pomodoro, CPU, GPU, RAM, net, disk, power — `SensorCard` in Preview.tsx). Default `tooltip.trigger = "click"`: a click toggles the card (`preview-toggle`), double-click opens the full window, the Pomodoro ring is always start / pause. The Rust watchdog in `taskbar.rs` emits `preview-leave` when the real cursor is outside band and card, `preview-hide` on a click elsewhere. For automation use `preview-pin` (otherwise the watchdog closes the card at once, because the real cursor is elsewhere).
- **No CPU sensor source** (`m.sensors.lhm` false: neither LibreHardwareMonitor nor AIDA64 shared memory): the capsule, cards and monitor hide CPU temperature, CPU power and the whole power block instead of showing dashes (the user asked for this). Settings → Taskbar starts with the **Data sources** card (`DataSources` / `SourceRow` in TaskbarTabs.tsx): one row each for administrator rights, processor sensors (AIDA64 steps, "Start AIDA64") and the graphics card — NVIDIA (NVML from the driver) or AMD / Intel (Windows counters + AIDA64 / LHM), chosen by `gpu.vendor`. Each row: status word (works / needs action), one line of what is hidden, one action, how-to behind a toggle. Both sensor states were seen live on 2026-11-30 (NVIDIA only; the AMD path is untested). The tray icon falls back to CPU / GPU load when the chosen temperature or FPS has no reading (it used to show "--").
- **Capsule dividers:** `taskbar.dividers` (between blocks), `edgeDividers` (also at both outer edges), `dividerOpacity` 10–60 %, `dividerLength` 30–100 %.
- **Right-click on the capsule** opens the tray menu at the cursor (`band_menu` in lib.rs: `popup_menu` of `TrayHandles.menu` on the band window, on the main thread; menu events reach `on_menu` through the tray's handler). Checked live: a `#32768` popup appears and closes with Esc.
- Transparent windows shown with raw `SetWindowPos(SWP_SHOWWINDOW)` must be hidden with `taskbar::hide_raw` (`ShowWindow(SW_HIDE)`): tao's `hide()` skips windows it believes hidden, and an empty transparent WebView2 window still swallows clicks (the user could not click the app behind it).
- **Main time zone** of the widget is the active zone of `clocks` (`activeId`), independent of the Windows zone. It is set in Settings → Taskbar → Time in the capsule (`MainZonePicker` in `src/settings/MainZone.tsx`: "Same as Windows" or any city; a new city is added to `clocks.zones`), by the wheel / click on the capsule clock, or in the planner. Differences («−6 ч», «Завтра») in the time card and the planner are counted from the main zone (`zoneDiff(now, z, base)`); the `local` zone is labelled "Windows time". Calendar events and reminders still use Windows time.
- The capsule shows a zone *code* next to the time (`zoneCode`: «МСК», «NYC», UTC+2 for the local Etc zone) as quiet text — the user rejected grey, outlined and filled badges.
- **System monitor** (`src/monitor/Monitor.tsx`, window label still `htop`): rail with resources + `Processes` (the `Htop` component). A capsule card opens *its* section: `open_window {name: "htop", by: "cpu"|"gpu"|"ram"|"net"|"disk"|"power"|"processes"}` (event `monitor-tab` when already open). The user objected to every card leading to the generic process list. History buffers are per window; a new window asks the band for them (`history-request` / `history-snapshot` in store.ts).
- **`notify` window** — meeting reminder cards (`src/planner/Notify.tsx`), placed by `place_notify` at the bottom-right of the work area; the reminder logic is in `service.ts` (events `notify-cards`, `notify-action`, `notify-test`). "Do not disturb" is in the planner window header.
- README screenshots of the taskbar mode: `node --experimental-websocket scripts/screenshots-taskbar.mjs` (switches to English, composes the transparent windows above a taskbar-like strip, restores the config).
- The floating overlay is shown only when `taskbar.floating` is on or the band is disabled (`Core.overlay_on`).
- All windows use the same WebView2 args (`BROWSER_ARGS`, autoplay for the Pomodoro chime) — they share one environment.
- Dev check: start with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333`, then `scripts/cdp.mjs "view=band"` etc. To see the real taskbar, capture only the bottom 48 px strip of the primary screen (don't screenshot the whole screen: the user's other windows are private). If a dev window renders empty with "Invalid hook call", Vite re-optimised deps mid-session — restart `tauri dev`.

## Key decisions and gotchas

### Overlay sizing (`src/overlay/Overlay.tsx`)
- The window grows immediately and shrinks only after 2.5 s. Position and size are set in one atomic call, `invoke("set_overlay_bounds", {x,y,w,h})` (physical px, a single `SetWindowPos`). This prevents the window "jumping" from separate move and resize calls.
- The content is attached with `position: fixed` to the side of the anchor.
- **The main rule:** anything that can appear, disappear or change length must not change the size of the card. That means:
  - reserved `minWidth` in `ch` (`Stat w=`, `V w=`);
  - `flexWrap: nowrap` in rows of numbers (`Row` in `blocks.tsx`);
  - blocks such as FPS and Frametime are always rendered, with dashes when there is no data;
  - the CPU thread grid only grows (instance names are accumulated in `core_breakdown`);
  - the memory pressure level uses hysteresis: up after 2 s, down after 6 s.
  
  The user complains every time something "jumps", so check any new block against these rules.

### Sensors
- CPU temperature and power are not available through public Windows APIs. Sources, in priority order:
  - LibreHardwareMonitor over WMI (`lhm.rs`);
  - AIDA64 shared memory `AIDA64_SensorValues` (`aida.rs`), which the user has turned on (AIDA64 → Preferences → Hardware Monitoring → External Applications → Enable shared memory).
  
  `aida::merge` fills the gaps left by LHM.
- AIDA64 is never added to the repository or the release: it is a paid program, and every user brings their own copy (see `docs/AIDA64.md`).
  - `aida::resolve` looks for it in this order: first the `system.aida.path` setting; if that is empty, the `aida\` folder next to `material-hud.exe`. That folder is in `.gitignore`, and `collect-release.mjs` does not delete it.
  - `aida::launch` starts it through `ShellExecuteW`, because AIDA asks for UAC.
  - `autostart_aida` starts it 3 s after Material HUD starts, if `aida::running()` is false.
  - In Settings → System this is the AIDA64 card: status, path, "Browse…" and "Start".
  - The user keeps the real path to their copy in their own `config.json`. Do not put it into the code or the docs, because the repository is public.
- Do not suggest copying other programs' kernel drivers (AIDA/HWiNFO). If a driver is needed, the legitimate option is PawnIO.
- The "CPU+GPU" figure (`system_w`) is shown only when both components are known. Otherwise the user sees a confusing number that is GPU-only.
- FPS:
  - **ETW** (`fps.rs`, admin only). Frames are counted per key (PID, swapchain), and the busiest swapchain is used.
  - **Without admin rights:** fallback to RTSS via AIDA64 (`SRTSSFPS`). This gives one number per second; "1% low" is the minimum over a minute and the frametime is coarse.

### Interface language (RU/EN)
- `src/i18n.ts` provides:
  - `L("по-русски", "in English")`: strings are written in pairs, right where they are used. There is no key-based dictionary;
  - `tb(s)`: translates backend strings, which are always in English, into Russian.
- The language is in `config.system.language` and defaults to `"ru"`. Do not take it from `navigator.language`: WebView2 reports `en` even for this user.
- The root (`src/main.tsx`) calls `setLang()` and remounts the view with `key={language}`. Because of this, **`L()` must not be called in module-level constants**, since they are evaluated once at import. Use functions or getters instead, as in `metricLabels()`, `htopKeyLabels()` and the getters in `COLS` in `Htop.tsx`.
- Any new user-visible string must go through `L()`. Any new status or error from Rust is written in English and gets an entry in `BACKEND_RU`.
- Rust: `config::Core.en`; `tray::set_language` renames the menu items with `set_text`; `apply_config` updates the window titles.
- The language switch appears **only in Settings** ("System and hotkeys" tab). The user asked not to put it on the overlay.

### Cursor and foreground window (`src-tauri/src/pointer.rs`, thread `pointer`, 50 ms)
- These were borrowed from `E:\works\windows_time_widget` (World Clock Widget, Electron): its fade-on-hover badge, the "Ghost" mode and `auto-switch.ts`.
- **Hover** (`window.hoverMode`: `off` | `ghost` | `fade`, opacity `window.hoverOpacity`):
  - Tauri `set_ignore_cursor_events` has no `forward` mode like Electron. Once the overlay passes clicks through, the WebView no longer sees the mouse, so `pointer.rs` compares `GetCursorPos` with `GetWindowRect` of the overlay itself.
  - It emits `overlay-hover {faded, interactive}`.
  - `fade` also enables click pass-through while faded.
  - **Ctrl** held over the overlay, or a drag already in progress (left button down), makes it solid and interactive. The hover toolbar is then shown only in that state.
  - `AppState.ignore_cursor` holds the current pass-through state. `apply_config` sets the base value (`clickThrough`), and the thread corrects it within 50 ms.
- **Auto level** (`profile.auto`: `enabled`, `trigger` `covered` | `any`, `desktopLevel`, `appLevel`):
  - Checked every 400 ms with `GetForegroundWindow`. The switch happens after two identical readings in a row.
  - Ignored: our own process, shell window classes (taskbar, Start, Alt+Tab, `#32768`) and `level == 0`.
  - `covered` checks overlap against the rectangle of the overlay at the *desktop* level. Otherwise the small app-level badge stops overlapping and the levels flip back and forth.
  - The level is changed through `mutate_config` on the main thread (`run_on_main_thread`).

### Other
- **New-version check** (`src-tauri/src/update.rs`, thread `update`): 60 s after start, then every 6 h while `system.updates.check`; GitHub `releases/latest` → `UpdateState` → event `update-state` (commands `update_status` / `update_check` / `update_dismiss` / `update_open`). The card is `UpdateCard` in `src/planner/Notify.tsx` (shares the `notify` window with reminders), the tray item is `tray::set_update`; `system.updates.skipped` hides both for one version. Notify only — the user chose not to auto-install (2026-11-29). Test in dev with `MHUD_FAKE_VERSION=0.1.0` (debug builds only; `npm run tauri dev` with that variable, then `update_check` over CDP — card and tray item seen live on 2026-11-30); `cargo test --lib live_github -- --ignored --nocapture` hits the real API.
- **Tray calls from background threads go through `run_on_main_thread`.** Menu / icon setters block until the main thread runs them; making them while holding the `tray` lock deadlocks with `apply_config` on the main thread waiting for the same lock.
- The quick-toggle buttons appear when the mouse hovers over the overlay: always on top, lock position, click-through, off. Click-through and off can be turned back on only with the hotkeys (`Ctrl+Shift+L` / `Ctrl+Shift+O`) or from the tray.
- **The defaults in `DEFAULT_CONFIG` are the user's own settings, saved at their request on 2026-11-28.** They are:
  - level 2 with auto-switching (desktop 4 / app 2, `covered`);
  - click-through on;
  - `steamos` theme;
  - anchor `free` at 1006,10;
  - the AIDA64 path is empty, which means the `aida\` folder next to the exe; AIDA64 autostart is on;
  - htop as a tree.
  
  The fallback values in `config::core` (Rust) match these. Don't "fix" them back to the old defaults.
- The config is a single JSON document: Rust stores it as-is and reads only the fields it needs (`config::core`). The frontend fills in default values (`normalizeConfig`) and writes the full document back.
- Settings → frontend: `updateConfig(fn)` in `src/store.ts` (debounced 80 ms). Backend → frontend: the `config-changed` event.
- The frametime graph (`charts.tsx`) draws reference lines and labels only when the height is at least 30 px. Labels are right-aligned and placed under the line when it is close to the top edge.
