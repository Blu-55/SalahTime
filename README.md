<div align="center">

# SalahTime

**A simple, lightweight Windows app for daily prayer times.**

[English](README.md) · [العربية](README.ar.md) · [Latest Release](https://github.com/Blu-55/SalahTime/releases/latest)

<img width="1760" height="1470" alt="SalahTime-2 2 0-Preview" src="https://github.com/user-attachments/assets/7de1472e-b39a-427d-bc62-be20cd94bdb0" />


**Version 2.2.0** · Windows 10 / Windows 11 · MIT License

</div>

SalahTime keeps your daily prayers close at hand. Check today's prayer schedule, see how long remains until the next prayer, and keep a compact countdown in the Windows taskbar.

## Features

- **Daily prayer times** — Fajr, Sunrise, Dhuhr, Asr, Maghrib, and Isha.
- **Next-prayer countdown** — a clear countdown on the main screen and in the taskbar widget.
- **Calendar** — browse dates with month and week views, view the selected day's prayer schedule, and see the Hijri date (tabular estimate).
- **Daily prayer diary** — a simple checklist for the five daily prayers with a recent-days progress view.
- **Taskbar widget** — keep the next prayer visible and open a compact panel with the day's prayer times.
- **Built-in tools** — Calendar, Health check, Verification, and Privacy screens.
- **Prayer-time transparency** — use **Why this time?** to review information about the displayed schedule, its source, and relevant calculation details.
- **English and Arabic** — includes right-to-left layout support for Arabic.
- **Flexible location setup** — search for a city or enter latitude, longitude, and timezone manually.
- **Calculation options** — multiple calculation methods, Standard or Hanafi Asr, high-latitude rules, and per-prayer minute adjustments.
- **Customizable reminders** — notifications before, at, and after prayer time, with a built-in chime or your own WAV/MP3 audio.
- **Windows integration** — optional startup, system-tray access, minimized-to-tray behavior, and 12/24-hour time formats.
- **Offline options** — local prayer-time calculation is available as a fallback; Strict Offline Mode can prevent online requests.
- **Performance and internal optimizations** — ongoing refinements to keep the app lightweight and dependable.

## Download and install

1. Open [GitHub Releases](https://github.com/Blu-55/SalahTime/releases).
2. Download the **2.2.0 x64 installer** or the **2.2.0 portable ZIP**.
3. Run SalahTime and complete the initial setup by choosing your language, location, and prayer calculation preferences.

The portable package does not need installation. Extract it, run `SalahTime.exe`, and keep the included `Audio` folder beside the executable.

## Compatibility

- The desktop app and system-tray experience support **Windows 10 and Windows 11**.
- The embedded taskbar widget requires **Windows 11 version 24H2 (build 26100) or later**. On earlier Windows versions, SalahTime remains available through the system tray.
- Release packages are built for **Windows x64**.

## Build from source

Build on Windows with the following tools installed:

- Rust stable for `x86_64-pc-windows-msvc` (the workspace uses Rust edition 2024).
- Visual Studio Build Tools with the **Desktop development with C++** workload and a Windows SDK.
- PowerShell.
- Inno Setup 6 or 7 (optional; required only to create the setup installer).

Run `check-requirements.bat` and follow its prompt, or run `build-all.bat` directly. The build script creates the release executable, portable folder and ZIP, and—when Inno Setup is available—the setup installer in the `artifacts` folder.

To build only the release executable:

```bat
cargo build --release --locked
```

To run the workspace tests:

```bat
cargo test --workspace
```

## Privacy

SalahTime does not require an account and does not include ads, analytics, or tracking. Settings and location coordinates are stored locally on your PC. The app uses online services for city search and online prayer-time data unless Strict Offline Mode is enabled. When online prayer-time data is unavailable, the app can use its local calculation engine.

## Prayer-time accuracy

Prayer times can differ depending on the calculation method, Asr school, location, timezone, and local practice. Review the settings for your area and confirm them with your local mosque or religious authority when needed. The Hijri date shown in the calendar is labelled as a tabular estimate.

## Data sources and credits

- Online prayer times: [AlAdhan Prayer Times API](https://aladhan.com/prayer-times-api).
- City search: [Open-Meteo Geocoding API](https://open-meteo.com/).
- Built-in notification chime: original synthesized audio created for SalahTime and released under CC0 1.0.
- Third-party acknowledgements and license details: [`THIRD_PARTY_NOTICES.txt`](THIRD_PARTY_NOTICES.txt) and the `docs` folder.

## License

SalahTime is released under the [MIT License](LICENSE).
