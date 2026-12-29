# ⚡ Process Zen - Forge

A clean, easy-to-use Windows Process Affinity & Priority Manager built with Rust, designed for effortless game & app tuning with built-in system safety guardrails.

## Architecture

- **`processzen-core`**: Shared Win32 process engine, JSON config store, Named Pipe IPC, and **hardcoded OS safety guardrails** (blocks critical Windows processes, invalid affinity masks, and warns on `Realtime` priority).
- **`processzen-service`**: Dedicated `LocalSystem` Windows Service (`Zen Forge Service` / `ZenForgeService.exe`) that automatically enforces your saved rules at boot and on elevated/Admin games.
- **`processzen-ui`**: Modern, intuitive Tauri v2 desktop interface (`ProcessZenForge.exe`) running as **`asInvoker`** (no UAC prompt at launch), featuring live hardware monitoring, Light/Dark/System themes, and optional System Tray mode.

## Project Structure

```text
├── assets/                     # Master brand icons (ZenApp.ico, ZenInApp.png)
├── crates/
│   ├── processzen-core/        # Win32 process engine, config, IPC & OS safety guardrails
│   ├── processzen-service/     # LocalSystem Windows Service (ZenForgeService.exe)
│   └── processzen-ui/          # Tauri v2 desktop UI (ProcessZenForge.exe)
│       ├── capabilities/       # Tauri v2 permission capabilities
│       ├── frontend/           # 100% offline UI (index.html, tray.html, styles/, scripts/, assets/)
│       └── src/                # Rust Tauri commands, Win32 icons & System Tray
├── msix/                       # Microsoft Store AppxManifest.xml
└── scripts/                    # MSIX production build & packaging script (build-msix.ps1)
```

## Prerequisites

Install Rust (`rustup`):
```powershell
winget install --id Rustlang.Rustup -e
```

## Build & Local Test

```powershell
cargo build --release --workspace
```

Run the service in console mode (as Administrator if testing Admin games) in one terminal:
```powershell
.\target\release\ZenForgeService.exe --console
```

Run the UI (normal user):
```powershell
.\target\release\ProcessZenForge.exe
```

## Package for Microsoft Store (MSIX)

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-msix.ps1
```

- `crates/processzen-ui/app.manifest` uses `requestedExecutionLevel level="asInvoker"`.
- `msix/AppxManifest.xml` declares `desktop6:Service` (`Zen Forge Service`, `StartAccount="localSystem"`) with `runFullTrust`, `packagedServices`, and `localSystemServices`.
- Before submitting to Microsoft Partner Center, update `<Identity Name="..." Publisher="..." />` in `msix/AppxManifest.xml` and re-run `scripts/build-msix.ps1`.

## Contributors

- **Donver.Keve** ([@TWISTTLE-1045](https://github.com/TWISTTLE-1045)) — Creator, UI/UX Design & Product Direction
- **Antigravity** (Google DeepMind) — Co-authored Engineering, Rust/Win32 Architecture & UI Polish
