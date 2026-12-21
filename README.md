# SalahTime

**A simple Windows prayer-times app with a next-prayer countdown and an optional taskbar widget.**

[English](README.md) · [العربية](README.ar.md)

<img width="1800" height="1280" alt="salahtime-github-preview" src="https://github.com/user-attachments/assets/a5fdf490-9236-4ca3-8633-63956d57b321" />

SalahTime keeps the daily prayer schedule close at hand. View today's prayer times, follow the time remaining until the next prayer, and open a compact schedule directly from the Windows taskbar.

## Features

- **Daily prayer schedule** — Fajr, Sunrise, Dhuhr, Asr, Maghrib, and Isha.
- **Next-prayer countdown** — see the remaining time or the next prayer's clock time.
- **Windows taskbar widget** — a compact countdown with a click-to-open prayer schedule.
- **English and Arabic** — includes right-to-left layout for Arabic.
- **Flexible location setup** — search for a city or enter latitude, longitude, and timezone manually.
- **Prayer calculation options** — multiple calculation methods, Standard or Hanafi Asr, high-latitude rules, and per-prayer minute adjustments.
- **Customizable reminders** — notifications before, at, and after prayer times, with a built-in chime or your own WAV/MP3 sound.
- **Windows integration** — optional startup, minimized-to-tray launch, system-tray access, and 12/24-hour time formats.
- **Offline fallback** — when the online prayer-time service is unavailable, SalahTime can calculate times locally using your saved location and settings.

## Compatibility

SalahTime runs on Windows 10 and Windows 11. The **embedded taskbar widget requires Windows 11 version 24H2 (build 26100) or later**. On earlier Windows versions, the app remains available through its system-tray icon and tooltip.

The supplied build scripts create Windows x64 packages.

## Download and install

1. Open the project's [GitHub Releases](../../releases).
2. Download `SalahTime-Setup-2.1.2-x64.exe` to install the app, or `SalahTime-Portable-2.1.2-x64.zip` for the portable version.
3. Launch SalahTime and complete the initial setup by choosing your language, location, and prayer calculation preferences.

For the portable version, extract the ZIP and run `SalahTime.exe`. Keep the included `Audio` folder beside the executable.

## Build from source

Build on Windows with the following installed:

- Rust stable for `x86_64-pc-windows-msvc`.
- Visual Studio Build Tools with the **Desktop development with C++** workload and a Windows SDK.
- PowerShell.
- Inno Setup 6 or 7 (optional; required only to produce the setup installer).

Run `check-requirements.bat` first. When it finishes checking the tools, choose **Y** to start the build immediately. Choose **N** if you want to run `build-all.bat` yourself afterward.

The build script creates the release executable, a portable folder and ZIP, and (when Inno Setup is installed) the setup installer in the `artifacts` folder.

To build only the release executable:

```powershell
cargo build --release --locked
```

## Privacy

SalahTime has no accounts, ads, analytics, or tracking. The app uses the internet for city search and online prayer-time data. Your settings and location coordinates are stored locally on your PC. If the online prayer-time provider is unavailable, the app can use its local calculation engine.

## Prayer-time accuracy

Prayer times can differ depending on the calculation method, Asr school, location, timezone, and local practice. Review the settings for your area and confirm them with your local mosque or religious authority when needed.

## Data sources and credits

- Online prayer times: [AlAdhan Prayer Times API](https://aladhan.com/prayer-times-api).
- City search: [Open-Meteo Geocoding API](https://open-meteo.com/).
- Built-in notification chime: original synthesized audio created for SalahTime and released under **CC0 1.0**.
- Additional notices: see [`THIRD_PARTY_NOTICES.txt`](THIRD_PARTY_NOTICES.txt) and the `docs` folder.

---

**Version:** 2.1.2
