# ⚡ ProcessZen Forge

An ultra-lightweight Windows Process Affinity & Priority Enforcer **forged in Rust**, designed for Microsoft Store (MSIX) compliance and zero-overhead gaming.

## Architecture

- **`processzen-core`**: Shared Win32 process engine, JSON config store, Named Pipe IPC, and **hardcoded OS safety guardrails** (blocks critical Windows processes, invalid affinity masks, and warns on `Realtime` priority).
- **`processzen-service`**: Lightweight `LocalSystem` Windows Service (`ProcessZenForgeService`) that persists and enforces rules at boot and on elevated/Admin games.
- **`processzen-ui`**: Native `egui` (`eframe`) desktop configurator running as **`asInvoker`** (no UAC prompt at launch). Close the window anytime while gaming for **0% UI overhead** while the background service keeps enforcing your rules.

## Prerequisites

Install Rust (`rustup`):
```powershell
winget install --id Rustlang.Rustup -e
```

## Build & Local Test

```powershell
cargo build --release
```

Run the service in console mode (as Administrator if testing Admin games) in one terminal:
```powershell
.\target\release\processzen-service.exe --console
```

Run the UI (normal user):
```powershell
.\target\release\processzen-ui.exe
```

## Microsoft Store (MSIX) Notes

- `crates/processzen-ui/app.manifest` uses `requestedExecutionLevel level="asInvoker"`.
- `msix/AppxManifest.xml` declares `desktop6:Service` (`StartAccount="localSystem"`) with `runFullTrust`, `packagedServices`, and `localSystemServices`.
- Before submitting to Microsoft Partner Center, update `<Identity Name="..." Publisher="..." />` and generate Store-required logo sizes in `assets/`.
