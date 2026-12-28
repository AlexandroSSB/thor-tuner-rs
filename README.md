<div align="center">

# Thor Tuner RS

**The AYN Thor, tuned by itself — rewritten in Rust with a native 120 FPS UI.**<br>
One zero-WebView, No-Magisk app that runs clocks, refresh rate, fan, both screens, stick LEDs, audio DSP, sleep, and battery for every game you play.

![version](https://img.shields.io/badge/version-3.1.0--rs-FF7A1A?style=flat-square&labelColor=19191B)
![device](https://img.shields.io/badge/device-AYN%20Thor-F4F4F5?style=flat-square&labelColor=19191B)
![root](https://img.shields.io/badge/root-not%20needed%20(No%20Magisk)-34D399?style=flat-square&labelColor=19191B)
![rust](https://img.shields.io/badge/engine-100%25%20Rust%20(zero%20crates)-FF7A1A?style=flat-square&labelColor=19191B)
![ui](https://img.shields.io/badge/UI-Native%20120%20FPS%20Views-38BDF8?style=flat-square&labelColor=19191B)
[![Forked from](https://img.shields.io/badge/forked%20from-CamdenDk%2Fthor--tuner-A1A1AA?style=flat-square&labelColor=19191B)](https://github.com/CamdenDk/thor-tuner)

[Overview](#overview) &nbsp;·&nbsp; [The App](#the-app) &nbsp;·&nbsp; [Thor Manager RS](#thor-manager-rs) &nbsp;·&nbsp; [AYN Stock Mode](#optional-ayn-thor-stock-mode) &nbsp;·&nbsp; [Architecture](#architecture) &nbsp;·&nbsp; [Features](#features) &nbsp;·&nbsp; [Install & Build](#install--build) &nbsp;·&nbsp; [Credits](#credits)

<img src="docs/screenshots/hero.png" alt="Both screens of the AYN Thor running Thor Tuner RS: native 120 FPS main app on the top screen and live Remote Companion on the bottom screen" width="1000">

<sub>Captured live on a stock unrooted AYN Thor running Thor Tuner RS v3.1.0-rs (English &amp; Spanish auto-detected from system locale).</sub>

</div>

## Overview

**Thor Tuner RS** is a Rust + native Android Views fork and full rewrite of [CamdenDk/thor-tuner](https://github.com/CamdenDk/thor-tuner), designed for buttery-smooth 120 FPS responsiveness, minimal RAM overhead (~3–5 MB daemon), instant startup (<10 ms daemon boot), and 100% **No-Magisk** operation on a stock AYN Thor.

- **Zero WebView, zero shell-fork lag.** Every screen uses lightweight native Android Views backed by `libthor_core.so` (JNI) and a persistent Rust daemon (`thortuner-d`) talking over Unix domain sockets (`SO_PEERCRED`).
- **Cooler, quieter games.** Per-game learned CPU/GPU clocks, core parking, DDR scaling, and a smooth Rust PWM fan curve (`gpio5_pwm2`) with an 85 °C thermal guard.
- **Accurate FPS monitoring (including DroidDeck & Wayland).** Priority-tiered SurfaceFlinger tracker that locks onto `droiddeck_wayland_game#` surfaces (supporting `com.droiddeck.hydra` and `com.droiddeck.launcher`), validates frames against `CLOCK_MONOTONIC`, and keeps tracking Display 0 even while using Display 4.
- **Dual-profile engine.** Use Thor Tuner RS autopilot by default, or flip the compact **`• AYN`** toggle anytime to switch to isolated AYN Thor Stock hardware profiles without losing your saved settings.
- **Built-in English & Spanish.** Automatically follows your Android system language.

| | **Thor Tuner RS** | **Thor Manager RS** |
|---|---|---|
| **Where** | Main app on the top screen + live Remote Companion on the bottom screen | Fullscreen bottom-screen dashboard opened with the physical **AYN button** |
| **What for** | Device-wide tuning, fan curve, stick LEDs, audio DSP, sleep, Frosty, health, backup | Live FPS/frame-time telemetry, quick Bento tiles, per-game overrides, guides & apps |

> [!IMPORTANT]
> **AYN Thor only.** Thor Tuner RS writes directly to AYN Thor kernel sysfs nodes, SN3112 LED controllers, PWM fan drivers, and system settings via AYN's built-in `pservice`. Do not install on other devices.

<br>

## The App

Clean Voimathor-inspired dark UI organized into **7 tabs** (`Home`, `Display`, `Power`, `Capture`, `Sleep`, `Lights`, `System`) with Material You accent themes, live gauges, sparklines, interactive fan curve, and a dual-stick RGB/HSL color picker.

<div align="center">

<img src="docs/screenshots/app-grid.png" alt="Four Thor Tuner RS app screens: Home with live gauges and sparklines, Power with interactive Rust PWM fan curve, Stick Lights with live SN3112 preview, and optional AYN Thor Stock Mode" width="1000">

</div>

- **Live telemetry & history:** 600 ms delta-polled gauges, temp/GPU sparklines, and per-game session history with FPS / 1% lows / temperature / wattage charts.
- **Dual-screen Remote Companion:** Opening the app automatically shows live gauges, tab navigation, and quick actions on Display 4.
- **Health & Backup:** Subsystem health monitor with one-tap repair, crash log viewer, scrubbed diagnostic report export, and full `.tar.gz` config/profile backup & restore.

<details>
<summary><b>More app pages (Display &amp; System)</b></summary>

<br>

<div align="center">

<img src="docs/screenshots/app-more.png" alt="Display and System pages in Thor Tuner RS: independent top/bottom brightness sliders, screen blanking, Extra Dim, AYN mode toggle, Material You themes, and Backup & Restore" width="1000">

</div>

</details>

<br>

## Thor Manager RS

Press the physical **AYN button** anytime to open **Thor Manager RS** on the bottom screen with zero lag. In Thor mode you get customizable Bento quick tiles; in AYN mode the first slide mirrors stock AYN Control Center 1:1.

<div align="center">

<img src="docs/screenshots/manager-showcase.png" alt="Thor Manager RS on Display 4: Thor Mode Bento dashboard, AYN Stock Mode Bento dashboard, and Per-Game Performance settings" width="1000">

</div>

- **Live Bento dashboard:** Refresh-rate pill (`60/120 Hz`), FPS & frame-time bar, temp/fan cards, CPU/GPU/Power/RAM rings, and swipeable editable quick-tile pages.
- **Per-game overrides:** FPS cap (`30 / 40 / 60 / 120`), CPU/GPU modes, render resolution scaling, 20 screen filters, Adaptive HDR, crosshair overlay, turbo buttons, gyro aim, stick LED color, and power limit (`3–15 W`).
- **Top Screen Views & Media:** Zoomable live top-screen crops (e.g., minimaps) on Display 4, instant RAM-ring replay clip saving, dual-screen screenshots, and quick game pause/close.
- **Thor Keys RS:** Bottom-screen keyboard + multi-touch touchpad (1-finger move/tap, 2-finger scroll/right-click) so typing never covers your game.

<br>

## Optional AYN Thor Stock Mode

Off by default and tucked into a compact **`• AYN`** chip in the top bar (and **System → General**). Enabling it swaps to an isolated AYN Thor Stock profile while preserving all your Thor Tuner RS settings separately:

- **Native AYN Performance Modes:** Standard / Performance / High Perf (with automatic `kgsl-3d0/min_pwrlevel` reset so the GPU floor never gets stuck after High Perf).
- **Native AYN Fan Control:** Off (`0%`), Quiet (`18%`), Smart (`fan_mode=4`), Sport (`46%`), and real **Max 100%** (`fan_mode=6`, `duty=50000`, ~12,300 RPM).
- **Full AYN Hardware Parity:** Hardware Direct Power (`is_charging_separation` + `/sys/class/qcom-battery/usb_charge_now`), 3-state Focus Lock (`Auto / Top / Bottom`) + Home/Back Focus Lock, OLED Ultra Black Mura filter (`0x1`/`0x0`), 3-way L2/R2 Trigger Mode (`Analog / Digital / Both`), Vibration (`vibrate_on` + haptic sync), Charge 5V/80%/SOH, and Gamepad-to-Mouse.
- **AYN Button Choice:** Toggle seamlessly between **Thor Manager RS** and **Stock AYN Control Center** (`TccServices` is automatically enabled/started or disabled/stopped to prevent conflicts).

<br>

## Architecture

Everything performance-critical runs in **zero-dependency Rust** (`std` only — zero external crates):

```
thor-tuner-rs/
├── daemon/   # thortuner-d (~500 KB static aarch64 Rust binary, root via pservice)
│             #   - Autopilot governor, thermal guard, PWM fan curve, SN3112 LED engine
│             #   - DroidDeck/Wayland SurfaceFlinger FPS tracker, sleep/lid saver
│             #   - UDS (\0thor_tuner_rs_v1, SO_PEERCRED) + TCP fallback IPC
│             #   - OOM-invincible (-1000 daemon, -900 app) so heavy games never kill it
├── core/     # thor-core (shared Rust logic: i18n EN/ES, themes, color, gyro, touchpad, charts)
├── jni/      # libthor_core.so (JNI bridge exposing thor-core to Android Views)
├── app/      # dev.thortuner.rs (native 120 FPS Android Views, OverlayService, KeysIme)
├── tools/    # ThorDsp (6-band speaker EQ), ThorViews (Display 4 capture/crop helper)
└── xtask/    # Single-command Rust + dex + APK build & ADB install orchestrator
```

<br>

## Features

| Area | What Thor Tuner RS manages |
|---|---|
| **Autopilot & Clocks** | Learned per-game CPU/GPU ceilings, core parking, DDR scaling, smart loading boost, and optional 3–15 W battery power limit. |
| **FPS Monitor** | `CLOCK_MONOTONIC`-validated SurfaceFlinger tracker with priority tiers for `droiddeck_wayland_game#` (Hydra/DroidDeck), `SurfaceView`, and Display 0 `ResumedActivity` tracking even while interacting with Display 4. |
| **Fan & Thermal Guard** | Smooth Rust PWM fan curves (`Off / Quiet / Balanced / Cool / Max`), 85 °C thermal clamp + auto heat dimming, or native AYN hardware fan modes. |
| **Stick Lights (SN3112)** | Direct Rust SN3112 LED engine: `Static`, `Breath`, `Rainbow`, `Cycle`, `Ambient` (per-half screen color), `Temp`, `Battery`, `FPS`, plus custom RGB/HSL wheel, anti-white fix, and anti-Odin-fight brightness sync. |
| **Screens & Filters** | Independent or synced top/bottom brightness, single-tap screen blanking (physical AYN button always wakes), Extra Dim, OLED Ultra Black, burn-in-safe Standby clock, Adaptive HDR, and 20 screen filters. |
| **Audio DSP** | Native 6-band speaker EQ & dynamics (`ThorDsp`) with preset profiles and clean bypass. |
| **Controls & Input** | Auto Nintendo / Xbox / PS5 ABXY layout per game, Turbo fire, Gyro aim (with L2 hold), 3-state Focus Lock, L2/R2 Analog/Digital/Both, and Thor Keys RS bottom-screen keyboard + touchpad. |
| **Capture & Replay** | In-RAM H.264 instant replay ring buffer (`Save Clip`), live screen recording, and single/dual-screen screenshots with built-in Gallery. |
| **Sleep & Frosty** | Wi-Fi-safe deep sleep & lid guard, game freeze on sleep, charge limit hysteresis (80% / 5V / Direct Power), and bundled Frosty battery/doze/background controls. |
| **Network & Storage** | Game low-latency Wi-Fi, TCP tuning, `fq_codel`, `mq-deadline` I/O scheduler, RAM boost, storage TRIM, dexopt compile, and cache cleanup. |

<br>

## Install & Build

### No-Magisk Install (Stock AYN Thor)
1. Build the APK (or grab a built `ThorTunerRS.apk`) and install it on your AYN Thor.
2. Open **Thor Tuner RS**. On first launch it bootstraps `thortuner-d` as root automatically through AYN's built-in `pservice` and installs boot autostart (`/data/boot_start.sh`).
3. No Magisk, no bootloader unlock, and no root manager required.

### Build from Source

Requires the Rust `aarch64-linux-android` target, Android NDK (clang linker configured in `.cargo/config.toml`), Android SDK build-tools (`aapt2`, `d8`, `zipalign`, `apksigner`), and JDK (`javac`).

```bash
# Run unit tests & lints
cargo test --workspace
cargo clippy --workspace -- -D warnings

# Build ThorTunerRS.apk into build/ThorTunerRS.apk
./build.sh

# Build, install via ADB, and launch on your connected AYN Thor
ADB_SERIAL=<your-serial> ./build.sh --install
```

<br>

## Credits

**Thor Tuner RS** is a Rust fork and rewrite built on the shoulders of awesome community projects:

- **[CamdenDk/thor-tuner](https://github.com/CamdenDk/thor-tuner)** by CamdenDk — the original Thor Tuner project, governor concepts, AYN Thor hardware research, Frosty/AynRamScript/DSP integration, and feature roadmap that Thor Tuner RS maintains parity with.
- **[azijnwater/Voimathor](https://github.com/azijnwater/Voimathor)** — native Android UI architecture and design philosophy inspiration.
- **[Frosty](https://github.com/Drsexo/Frosty)** by Drsexo, **[AynRamScript](https://github.com/asa07-salihg/AynRamScript)** by asa07-salihg, **Wayfinder**, **[ThorTune](https://github.com/androosio/thortune)** by androosio, and the **libretro** shader authors for filter color references.

## Disclaimer

Thor Tuner RS is an independent community fork and is not affiliated with, endorsed by, or supported by AYN. Use at your own risk: it modifies clocks, fan PWM, thermal limits, and system settings via the AYN Thor's built-in root service.
