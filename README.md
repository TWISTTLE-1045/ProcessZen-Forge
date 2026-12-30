<div align="center">

<img src="assets/AppIcon.png" alt="Process Zen - Forge Logo" width="96" height="96" />

# Process Zen - Forge

**A clean, easy-to-use Windows Process Affinity & Priority Manager built with Rust and Tauri.**

![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-0078D4?style=flat-square&logo=windows11&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-2021-DEA584?style=flat-square&logo=rust&logoColor=black)
![Tauri](https://img.shields.io/badge/Tauri-v2-24C8D8?style=flat-square&logo=tauri&logoColor=black)
![License](https://img.shields.io/badge/License-MIT-30D158?style=flat-square)

<br /><br />

<a href="https://apps.microsoft.com/detail/9NHJZJCVLVZH">
  <img src="https://get.microsoft.com/images/en-us%20dark.svg" alt="Get it from Microsoft" width="200" />
</a>

</div>

---

## Download

- **Microsoft Store (Recommended):** [Download Process Zen - Forge on Microsoft Store](https://apps.microsoft.com/detail/9NHJZJCVLVZH) — One-click install with automatic updates and no administrator prompt required.
- **GitHub Releases:** [View Releases](https://github.com/TWISTTLE-1045/ProcessZen-Forge/releases) — Packaged `.msix` releases and changelogs.

## Overview

**Process Zen - Forge** helps Windows users manage CPU core affinity and process priority effortlessly through a clean, modern desktop interface. Configure per-app or per-game rules once, and let the background engine (`ZenForgeService`) apply them automatically whenever those apps launch.

## Screenshots

| Live Hardware Monitor | Process Manager |
| :---: | :---: |
| ![Dashboard](docs/screenshots/dashboard.png) | ![Processes](docs/screenshots/processes.png) |
| **Saved Rules** | **Settings** |
| ![Saved Rules](docs/screenshots/saved-rules.png) | ![Settings](docs/screenshots/settings.png) |

## Features

- **Intuitive Affinity & Priority Control** — Assign CPU cores (`All`, `Even`, `Odd`, or individual cores) and process priority with a clean visual picker.
- **Automatic Background Enforcement** — Powered by `ZenForgeService` (packaged as a standard user-level `StartupTask`), saved rules are automatically applied at login without requiring administrator privileges during installation.
- **Live Hardware Monitor** — Built-in real-time graphs and hardware telemetry for CPU, Memory, Disks, Network, and GPUs.
- **Built-in OS Safety Guardrails** — Automatically hides and protects critical Windows system processes, validates CPU affinity masks, and warns before applying `Realtime` priority.
- **Customizable Desktop Experience** — Supports **Light Mode**, **Dark Mode**, and **Follow System** themes, plus an optional **System Tray** mode with quick-access controls.
- **100% Offline & Privacy-First** — No telemetry, no external API calls, and no internet connection required. All rules and preferences stay strictly on your machine.

## Architecture

| Crate | Output Binary | Responsibility |
| --- | --- | --- |
| `processzen-core` | Library | Win32 process engine, JSON config store, Named Pipe IPC, and OS safety guardrails |
| `processzen-service` | `ZenForgeService.exe` | User-level background engine (`StartupTask`) that persists and enforces saved rules |
| `processzen-ui` | `Process Zen - Forge.exe` | Tauri v2 desktop interface (`asInvoker`) with live telemetry, rule manager, and System Tray |

## Getting Started

### Prerequisites

- **Windows 10 / 11 (x64)**
- **Rust toolchain** (`rustup`) — [Install Rust](https://rustup.rs/) or via winget:
  ```powershell
  winget install --id Rustlang.Rustup -e
  ```
- **Windows 10/11 SDK** *(optional, required only for MSIX packaging via `makeappx.exe`)*

### Build from Source

```powershell
git clone https://github.com/TWISTTLE-1045/ProcessZen-Forge.git
cd ProcessZen-Forge
cargo build --release --workspace
```

### Run Locally

1. Start the background service in console mode (run terminal as Administrator to manage elevated processes):
   ```powershell
   .\target\release\ZenForgeService.exe --console
   ```
2. Launch the desktop UI as a standard user:
   ```powershell
   .\target\release\ProcessZenForge.exe
   ```

### Package for Microsoft Store (MSIX)

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-msix.ps1
```

The script builds both release binaries, generates the required Store PNG logo assets, and packs the MSIX output into `dist/Process Zen - Forge_1.0.0.0_x64.msix`.

> **Note for Store submission:** Update `<Identity Name="..." Publisher="..." />` in `msix/AppxManifest.xml` with the values assigned by Microsoft Partner Center before running the packaging script.

## Project Structure

```text
├── assets/                     # Master brand assets (ZenApp.ico, ZenInApp.png)
├── crates/
│   ├── processzen-core/        # Core Win32 process engine, IPC, config & safety guardrails
│   ├── processzen-service/     # Background Windows Service (ZenForgeService.exe)
│   └── processzen-ui/          # Tauri v2 desktop UI (ProcessZenForge.exe)
│       ├── capabilities/       # Tauri v2 security capabilities
│       ├── frontend/           # Offline HTML/CSS/JS interface & tray menu
│       └── src/                # Rust commands, Win32 icon extraction & System Tray
├── msix/                       # Microsoft Store AppxManifest.xml
└── scripts/                    # Automated release build & MSIX packaging script
```

## Safety & Privacy

- **System Protection:** Critical Windows processes (`csrss`, `lsass`, `dwm`, `svchost`, `explorer`, PID `<= 4`, and binaries under `System32`/`SysWOW64`) are hardcoded as protected in both the UI and the background service.
- **Zero Data Collection:** Process Zen - Forge operates 100% locally with strict Content Security Policy (`default-src 'self'`).

## Contributors

- **Donver.Keve** ([@TWISTTLE-1045](https://github.com/TWISTTLE-1045)) — Creator, UI/UX Design & Product Direction
- **Antigravity** (Google DeepMind) — Co-authored Engineering, Rust/Win32 Architecture & UI Polish

## License

This project is licensed under the **MIT License**.
