# AIDA64 for Material HUD

Windows does not give regular programs CPU temperature and power: they are read through a kernel driver. Material HUD takes them from programs that have such a driver:

- [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) is free and open source. It is enough to keep it running.
- **AIDA64** (Extreme / Engineer / Business) is paid. Its readings arrive through shared memory, and with RivaTuner it also provides FPS without administrator rights.

AIDA64 is **not included** in the repository or in the releases: it is a commercial program, and each user installs their own licensed copy. The `aida/` folders are in `.gitignore`.

## 1. Where to put it

Two options:

**A. Next to Material HUD, in the `aida` folder.** This is the most convenient option for the portable version. Leave the path in the settings empty, and Material HUD will find AIDA64 on its own.

```
Material HUD (portable).exe
aida\
    aida64.exe            ← or ExtremePortable.exe
    ...the rest of the AIDA64 files
```

For the installed version, the `aida` folder goes next to `material-hud.exe` in the installation folder.

Material HUD looks for these, in order: `aida\ExtremePortable.exe`, `aida\aida64.exe`, `aida\App\AIDA64\aida64.exe`, `aida\AIDA64\ExtremePortable.exe`, `aida\AIDA64\aida64.exe`.

`npm run release` clears `release\` but **does not touch** `release\aida\`.

**B. Anywhere else** (for example `C:\Program Files\FinalWire\AIDA64 Extreme`). Specify the path in the settings: **Settings → System and hotkeys → AIDA64 → "Browse…"**.

## 2. What to turn on in AIDA64

1. **Shared memory** (required): *File → Preferences → Hardware Monitoring → External Applications*.
   - Tick **Enable shared memory**.
   - In the list below, tick the sensors you need. Material HUD uses:

     | Sensor | What it is |
     |---|---|
     | CPU Package / CPU | CPU temperature |
     | CPU Package (power) | CPU W |
     | CPU Clock | CPU frequency |
     | GPU Diode / GPU, GPU Hotspot | GPU temperature |
     | GPU (power), GPU fan, GPU Clock | GPU W, RPM, MHz |
     | NVMe/SSD temperatures | disk °C |
     | **RTSS FPS** | FPS without admin rights (needs RivaTuner) |

   - Click **Apply**.
2. **Start minimised to the tray** (recommended): *Preferences → General*.
   - **Load AIDA64 at Windows startup** — optional. Material HUD can start AIDA64 itself, see step 3.
   - **Start minimized** — on.
3. **RivaTuner Statistics Server** (only if FPS without admin rights is needed): RTSS must be running. AIDA64 picks it up by itself and publishes the `RTSS FPS` sensor.

## 3. What to turn on in Material HUD

**Settings → System and hotkeys → AIDA64:**

- **"Start AIDA64 with Material HUD if it isn't running"** — 3 s after launch Material HUD checks whether AIDA64 is running and starts it minimised. AIDA64 asks for administrator rights for its driver, so a UAC prompt may appear.
- The **"running / not running"** status updates every 3 s.
- The **"Start"** button starts AIDA64 right away.

## Checking that it works

- In the overlay at level 4, the "TEMPERATURES" block shows CPU in °C, and the CPU block shows W.
- If the CPU temperature stays blank:
  - shared memory is off, or Apply was not clicked;
  - the CPU Package sensor is not ticked in the External Applications list;
  - AIDA64 has not finished starting yet (wait 5–10 s).
- FPS through RTSS: the FPS block shows "RTSS (AIDA64)". If it says "needs administrator rights", RTSS is not running or the RTSS FPS sensor is not ticked.
