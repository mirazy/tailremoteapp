# TailRemote Desktop

**English** | [한국어](README.ko.md)

A **Tauri v2 desktop wrapper** around [TailRemote](https://github.com/LewisOrton/tailremote) that adds **Windows HID Raw Input (`RIDEV_NOHOTKEYS`) + out-of-process `WH_KEYBOARD_LL`** OS-level key capture, **seamless bidirectional file copy & local clipboard auto-paste (`Ctrl+C` → `Ctrl+V`)** (including **Linux host** support), **multi-session remote windows**, **system tray persistence**, **automatic TailRemote Remote Unlock Service installation**, and a **Tailscale login, HTTPS status, device alias hub, and QR code launcher**.

> **Upstream Project:** https://github.com/LewisOrton/tailremote

## Motivation

TailRemote delivers 120fps hardware-accelerated HEVC WebRTC remote desktop directly in the browser, but browser security restrictions prevent OS-reserved keys—such as **`Win` / `Super`, `Alt+Tab`, and `Alt+F4`**—from reaching remote hosts (Linux, macOS, Windows) when using a Windows client, and browser downloads require manual clicks before pasting files locally.

This repository builds on the upstream TailRemote hosts and `web/` client—extending the Linux host with remote-to-local file clipboard transfer—and adds a Windows-first desktop app (`viewer/`) that forwards **`Win` / `Super`, `Alt+Tab`, and OS shortcuts directly to the remote host in both windowed and fullscreen modes**.

## Key Features

- **Seamless Bidirectional File Copy & Auto-Paste (`lib.rs`, `inject.js`, `linux/`)**
  - **Local → Remote**: Copy/paste or drag-and-drop files from your local PC directly onto the remote host as supported by TailRemote.
  - **Remote → Local (`Ctrl+C` → `Ctrl+V`)**: Copying a file on a remote Windows or Linux host automatically downloads it into your local `Downloads` folder and registers it on the local Windows clipboard (`CF_HDROP` + `DROPEFFECT_COPY`) so you can immediately press `Ctrl+V` in Explorer or any local app.
  - **Linux Host Support**: Adds Wayland `text/uri-list` / `x-special/gnome-copied-files` clipboard polling, WebRTC `clipboard-file` broadcast, and `/api/files/download?token=...` streaming to the Linux host (`linux/`).
- **Windowed & Fullscreen `Win` / `Super` & `Alt+Tab` Capture (`keyhook/windows.rs`)**
  - Uses Windows **HID Raw Input (`RIDEV_NOHOTKEYS`)** with per-window `WM_INPUT` subclassing so local Start menu triggers are suppressed and `MetaLeft` / `MetaRight` are forwarded cleanly even alongside WebView2 or keyboard security software.
  - Runs `WH_KEYBOARD_LL` in a dedicated out-of-process helper (`--keyhook-helper`) so `Alt+Tab`, `Alt+F4`, `Alt+Space`, `Alt+Esc`, and `Ctrl+Esc` are captured reliably without being suppressed by `win32k.sys` when Raw Input is active.
  - Press **`Right Ctrl` twice** quickly to toggle capture ON/OFF at any time; losing window focus automatically releases all held modifier keys.
- **Tailscale Login, HTTPS Check, Device Aliases & QR Hub (`tailscale.rs`, `ui/index.html`)**
  - Queries local `tailscale status --json` automatically on startup.
  - Prompts for **Tailscale login** when signed out; when signed in, displays **this PC's connection URL with a scannable QR code** alongside online/offline Tailnet peers.
  - Verifies **Tailscale HTTPS / MagicDNS** readiness (`HTTPS ON/OFF` badge + warning banner linking to the Tailscale DNS admin console).
  - Supports **local device rename aliases** (saved to `%APPDATA%\com.tailremote.desktop\device_aliases.json` and shown in session window titles) and per-OS one-click connection with optional **`Win ↔ Ctrl` swap** for macOS hosts.
- **Multi-Session Windows & System Tray (`lib.rs`)**
  - Connect to multiple remote PCs simultaneously in separate windows. Switching focus automatically switches each session's capture state, Raw Input target, and `Win ↔ Ctrl` swap setting.
  - Closing the main hub window hides it to the system tray instead of exiting. Left-click the tray icon to reopen, or right-click to open/quit.
- **Windows Installer, Remote Unlock Service & Unattended Remote Update (`tauri.conf.json`, `windows/hooks.nsh`, `scripts/silent-install.cmd`)**
  - Bundles `TailRemote.exe`, `tailremote.com`, and `web/` assets into a per-machine NSIS installer that automatically registers and starts **TailRemote Remote Unlock Service** on install (and cleanly stops/removes it on uninstall).
  - Hardened NSIS hooks cleanly stop and replace running host processes during unattended `/S` upgrades, paired with `viewer/scripts/silent-install.cmd` for updating remote Windows PCs over an active session.
- **Cross-Platform Keyhook Layout**
  - Organized under `viewer/src-tauri/src/keyhook/` (`windows.rs`, `macos.rs`, `linux.rs`).

## Directory Structure

```text
tailremoteapp/
├── viewer/                         # Tauri v2 desktop app
│   ├── scripts/
│   │   ├── prepare-host.ps1        # Stages TailRemote.exe for installer bundling
│   │   └── silent-install.cmd      # Elevated unattended (/S) installer helper
│   ├── ui/index.html               # Tailscale login, HTTPS check, QR & device hub UI
│   └── src-tauri/
│       ├── Cargo.toml
│       ├── tauri.conf.json         # Per-machine NSIS bundle & resource config
│       ├── windows/hooks.nsh       # NSIS hooks for Remote Unlock Service & silent upgrades
│       ├── icons/                  # App icon set generated from TailRemote logo
│       ├── capabilities/default.json
│       └── src/
│           ├── lib.rs              # Multi-session windows, tray, aliases & CF_HDROP clipboard
│           ├── tailscale.rs        # Tailscale CLI status/HTTPS/peer query & QR SVG
│           ├── inject.js           # Synthetic keyboard bridge & auto-download trigger
│           └── keyhook/
│               ├── mod.rs          # Cross-platform keyhook interface
│               ├── windows.rs      # HID Raw Input (RIDEV_NOHOTKEYS) + out-of-process WH_KEYBOARD_LL
│               ├── macos.rs        # macOS CGEventTap stub
│               └── linux.rs        # Linux Wayland/X11 stub
├── web/                            # Upstream TailRemote web viewer
├── windows/                        # Upstream TailRemote Windows host
├── macos/                          # Upstream TailRemote macOS host
├── linux/                          # TailRemote Linux host (+ clipboard-file download support)
└── tailrtc/                        # Upstream pure-C WebRTC stack
```

## Build & Run

### Windows Desktop App (`viewer/`)

#### Prerequisites
- **Node.js** (v18+)
- **Rust (rustup)** and **Visual Studio C++ Build Tools** (WebView2 is built into Windows 10/11)

#### Development & Installer Build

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
- `viewer/src-tauri/target/release/bundle/nsis/TailRemote Desktop_0.1.3_x64-setup.exe`

#### Unattended Remote Update (Windows)
Copy the installer and `viewer/scripts/silent-install.cmd` to the remote Windows PC and run `silent-install.cmd` (or execute `Start-Process ".\TailRemote Desktop_0.1.3_x64-setup.exe" -ArgumentList "/S" -Verb RunAs`). The session reconnects automatically once the service restarts.

### Linux Host (`linux/`)

To enable remote → local file clipboard copy on a Linux Wayland host:

```bash
cd linux
cmake -B build
cmake --build build -j
```

## License

Licensed under `LICENSE` (AGPL-3.0), matching the upstream [LewisOrton/tailremote](https://github.com/LewisOrton/tailremote) project.
