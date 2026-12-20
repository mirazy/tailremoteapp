# TailRemote Desktop

**English** | [한국어](README.ko.md)

A **Tauri v2 desktop wrapper** around [TailRemote](https://github.com/LewisOrton/tailremote) that adds **Windows HID Raw Input (`RIDEV_NOHOTKEYS`)** OS-level key capture, **multi-session remote windows**, **system tray persistence**, **automatic TailRemote Remote Unlock Service installation**, and a **Tailscale login, device hub, and QR code launcher**.

> **Upstream Project:** https://github.com/LewisOrton/tailremote

## Motivation

TailRemote delivers 120fps hardware-accelerated HEVC WebRTC remote desktop directly in the browser, but browser security restrictions prevent OS-reserved keys—such as **`Win` / `Super`, `Alt+Tab`, and `Alt+F4`**—from reaching remote hosts (Linux, macOS, Windows) when using a Windows client.

This repository keeps the upstream TailRemote hosts and `web/` client untouched and adds a Windows-first desktop app (`viewer/`) that forwards **`Win` / `Super` and OS shortcuts directly to the remote host in both windowed and fullscreen modes**.

## Key Features

- **Tailscale Login, Device Hub & QR Launcher (`tailscale.rs`, `ui/index.html`)**
  - Queries local `tailscale status --json` automatically on startup.
  - Prompts for **Tailscale login** when signed out; when signed in, displays **this PC's connection URL with a scannable QR code** alongside online/offline Tailnet peers.
  - Detects peer OS (`linux`, `macos`, `windows`) for one-click connection, with optional automatic **`Win ↔ Ctrl` swap** for macOS hosts.
- **Windowed & Fullscreen `Win` / `Super` Capture (`keyhook/windows.rs`)**
  - Uses Windows **HID Raw Input (`RIDEV_NOHOTKEYS`)** with per-window `WM_INPUT` subclassing so local Start menu triggers are suppressed and `MetaLeft` / `MetaRight` are forwarded cleanly even alongside WebView2 or keyboard security software.
  - Pairs with a dedicated `WH_KEYBOARD_LL` hook for `Alt+Tab`, `Alt+F4`, `Alt+Space`, and `Ctrl+Esc`.
  - Press **`Right Ctrl` twice** quickly to toggle capture ON/OFF at any time; losing window focus automatically releases all held modifier keys.
- **Multi-Session Windows & System Tray (`lib.rs`)**
  - Connect to multiple remote PCs simultaneously in separate windows. Switching focus automatically switches each session's capture state, Raw Input target, and `Win ↔ Ctrl` swap setting.
  - Closing the main hub window hides it to the system tray instead of exiting. Left-click the tray icon to reopen, or right-click to open/quit.
- **Windows Installer with Remote Unlock Service (`tauri.conf.json`, `windows/hooks.nsh`)**
  - Bundles `TailRemote.exe` into the per-machine NSIS installer and automatically registers and starts **TailRemote Remote Unlock Service** on install (and cleanly stops/removes it on uninstall).
- **Cross-Platform Keyhook Layout**
  - Organized under `viewer/src-tauri/src/keyhook/` (`windows.rs`, `macos.rs`, `linux.rs`).

## Directory Structure

```text
tailremoteapp/
├── viewer/                         # Tauri v2 desktop app
│   ├── scripts/prepare-host.ps1    # Stages TailRemote.exe for installer bundling
│   ├── ui/index.html               # Tailscale login, QR code & device hub UI
│   └── src-tauri/
│       ├── Cargo.toml
│       ├── tauri.conf.json         # Per-machine NSIS bundle & resource config
│       ├── windows/hooks.nsh       # NSIS hooks for Remote Unlock Service
│       ├── icons/                  # App icon set generated from TailRemote logo
│       ├── capabilities/default.json
│       └── src/
│           ├── lib.rs              # Multi-session windows, tray & event bridge
│           ├── tailscale.rs        # Tailscale CLI status/peer query & QR SVG
│           ├── inject.js           # Synthetic keyboard event bridge for remote sessions
│           └── keyhook/
│               ├── mod.rs          # Cross-platform keyhook interface
│               ├── windows.rs      # Windows HID Raw Input (RIDEV_NOHOTKEYS) + WH_KEYBOARD_LL
│               ├── macos.rs        # macOS CGEventTap stub
│               └── linux.rs        # Linux Wayland/X11 stub
├── web/                            # Upstream TailRemote web viewer
├── windows/                        # Upstream TailRemote Windows host
├── macos/                          # Upstream TailRemote macOS host
├── linux/                          # Upstream TailRemote Linux host
└── tailrtc/                        # Upstream pure-C WebRTC stack
```

## Build & Run (Windows)

### Prerequisites
- **Node.js** (v18+)
- **Rust (rustup)** and **Visual Studio C++ Build Tools** (WebView2 is built into Windows 10/11)

### Development & Installer Build

```powershell
cd viewer
npm install

# Run in development mode
npm run tauri dev

# Stage TailRemote.exe host binary (from local build or existing TailRemote install)
.\scripts\prepare-host.ps1

# Build Windows NSIS installer (includes TailRemote Remote Unlock Service)
npm run tauri build
```

The generated installer is written to:
- `viewer/src-tauri/target/release/bundle/nsis/TailRemote Desktop_0.1.1_x64-setup.exe`

## License

Licensed under `LICENSE` (AGPL-3.0), matching the upstream [LewisOrton/tailremote](https://github.com/LewisOrton/tailremote) project.
