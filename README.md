# Material HUD (native)

A Windows 10/11 system monitor that lives in the taskbar — a native port of
[Material HUD](https://github.com/DmitryGrigorov/windows_monitoring_system) to pure Rust + egui.
No WebView, no Node.js: one small exe (about 5.5 MB), one process.

![Capsule in the taskbar](docs/capsule-en.png)

**Status: early port.** The Tauri version stays the released one until this port catches up.

## What works

- Capsule in the Windows taskbar: time with a quiet zone code, CPU, GPU, RAM, power, disk and
  network blocks, optional dividers (also at the outer edges). Widths are reserved, so nothing jumps.
- Placement in the free space of the taskbar (UI Automation), follows auto-hide, hides for
  full-screen apps, survives an Explorer restart.
- Metrics: CPU load / clock / temperature / power, GPU (NVML for NVIDIA; DXGI + Windows counters
  for AMD / Intel), RAM with memory pressure, disk and network throughput.
- Sensor sources for CPU temperature and power: LibreHardwareMonitor (WMI) or AIDA64 shared
  memory. Without a source those labels are hidden. AIDA64 is not bundled.
- Tray icon and menu (also on right-click on the capsule), single instance, autostart,
  Russian / English.

## Not ported yet

Cards per block, the System monitor window with the process manager, planner / Pomodoro /
time zones, reminder cards, full settings with a live preview, the new-version notice, FPS,
the floating overlay, hotkeys, a vertical taskbar.

## Build

```powershell
cargo build --release
```

The exe is `target\release\material-hud-native.exe`. Settings are stored in
`%APPDATA%\com.materialhud.native\config.json` (a separate folder: the Tauri version's settings
are not touched).
