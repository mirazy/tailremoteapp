# TailRemote Desktop

[English](README.md) | **한국어**

[TailRemote](https://github.com/LewisOrton/tailremote)의 브라우저 기반 원격 데스크톱 클라이언트를 **Tauri v2 데스크톱 앱**으로 감싸고, **Windows HID Raw Input (`RIDEV_NOHOTKEYS`) + 별도 프로세스 `WH_KEYBOARD_LL`** 키 캡처, **양방향 파일 복사 및 로컬 클립보드 자동 붙여넣기(`Ctrl+C` → `Ctrl+V`)**(**Linux 호스트 포함**), **다중 원격 연결**, **시스템 트레이 상주**, **TailRemote Remote Unlock Service 자동 설치**, 그리고 **Tailscale 로그인 · HTTPS 상태 확인 · 기기 별칭 · QR 연결 허브**를 추가한 프로젝트입니다.

> **원본 프로젝트 (Upstream):** https://github.com/LewisOrton/tailremote

## 배경 및 목적

기존 TailRemote는 브라우저만으로 120fps 하드웨어 HEVC WebRTC 원격 제어가 가능하지만, 브라우저 보안 제약으로 인해 **`Win` / `Super`, `Alt+Tab`, `Alt+F4`** 같은 OS 예약 키가 로컬 Windows에 가로채져 원격 호스트(Linux · macOS · Windows)로 전달되지 않으며, 원격에서 복사한 파일도 브라우저 다운로드를 수동으로 눌러야 로컬에서 사용할 수 있는 불편함이 있었습니다.

이 저장소는 기존 TailRemote 호스트와 `web/` 클라이언트를 기반으로 Linux 호스트에 원격→로컬 파일 클립보드 전송 기능을 확장하고, **창모드와 전체화면 모두에서 `Win` / `Super`, `Alt+Tab` 등 OS 단축키가 원격 호스트로 직접 전달**되는 Windows 주력 데스크톱 앱(`viewer/`)을 제공합니다.

## 주요 기능

- **양방향 파일 복사 & 로컬 클립보드 자동 붙여넣기 (`lib.rs`, `inject.js`, `linux/`)**
  - **로컬 → 원격**: 로컬 PC에서 파일을 복사/붙여넣기하거나 드래그 앤 드롭으로 원격 호스트에 바로 전송합니다.
  - **원격 → 로컬 (`Ctrl+C` → `Ctrl+V`)**: 원격 Windows 또는 Linux 호스트에서 파일을 복사(`Ctrl+C`)하면 로컬 `Downloads` 폴더에 자동 다운로드한 뒤 Windows 클립보드(`CF_HDROP` + `DROPEFFECT_COPY`)에 자동 등록합니다. 로컬 탐색기나 바탕화면에서 바로 `Ctrl+V`로 붙여넣을 수 있습니다.
  - **Linux 호스트 지원**: Linux Wayland 호스트(`linux/`)에 `text/uri-list` / `x-special/gnome-copied-files` 클립보드 감시, WebRTC `clipboard-file` 브로드캐스트, `/api/files/download?token=...` 스트리밍을 추가해 Windows 호스트와 동일하게 동작합니다.
- **창모드/전체화면 `Win` / `Super` & `Alt+Tab` 키 캡처 (`keyhook/windows.rs`)**
  - 세션 창에 Windows **HID Raw Input (`RIDEV_NOHOTKEYS`)**과 창별 `WM_INPUT` 서브클래싱을 적용해, 키보드 보안 프로그램이나 WebView2 훅 차단 환경에서도 로컬 시작 메뉴를 막고 `MetaLeft` / `MetaRight`를 원격 호스트로 직접 전달합니다.
  - `WH_KEYBOARD_LL` 훅을 별도 헬퍼 프로세스(`--keyhook-helper`)로 분리해, Raw Input 활성 상태에서도 `win32k.sys` 간섭 없이 `Alt+Tab`, `Alt+F4`, `Alt+Space`, `Alt+Esc`, `Ctrl+Esc`를 원격지로 안정적으로 전달합니다.
  - **`Right Ctrl` 2회 연속 탭**으로 언제든 캡처 ON/OFF를 전환할 수 있으며, 창 포커스가 벗어나면 눌린 수정키를 자동 해제합니다.
- **Tailscale 로그인 · HTTPS 상태 확인 · 기기 별칭 · QR 허브 (`tailscale.rs`, `ui/index.html`)**
  - 앱 실행 시 로컬 `tailscale status --json`을 자동 조회합니다.
  - 미로그인 상태에서는 **Tailscale 로그인** 화면을 표시하고, 로그인 상태에서는 **현재 PC 연결 주소 및 스캔용 QR 코드**와 **Tailnet 온라인/오프라인 기기 목록**을 한눈에 보여줍니다.
  - **Tailscale HTTPS / MagicDNS** 활성화 여부를 자동 점검(`HTTPS ON/OFF` 배지 및 Tailscale DNS 설정 콘솔 바로가기 배너)합니다.
  - 기기 이름을 원하는 별칭으로 수정해 로컬(`%APPDATA%\com.tailremote.desktop\device_aliases.json`)에 영구 저장(세션 창 제목에도 반영)할 수 있으며, macOS 호스트 연결 시 `Win ↔ Ctrl` 자동 스왑 옵션을 제공합니다.
- **멀티 원격 연결 & 시스템 트레이 상주 (`lib.rs`)**
  - 여러 원격 PC를 동시에 별도 창으로 연결할 수 있으며, 포커스를 전환할 때 각 세션의 키 캡처, Raw Input 타겟 및 `Win ↔ Ctrl` 스왑 설정이 자동 전환됩니다.
  - 메인 창을 닫아도 종료되지 않고 시스템 트레이에 상주하며, 트레이 클릭으로 다시 열거나 우클릭 메뉴에서 종료할 수 있습니다.
- **Windows 설치 파일 · Remote Unlock Service · 무인 원격 업데이트 (`tauri.conf.json`, `windows/hooks.nsh`, `scripts/silent-install.cmd`)**
  - NSIS 설치 파일에 `TailRemote.exe`, `tailremote.com`, `web/` 리소스를 함께 번들해 설치 시 `TailRemote Remote Unlock Service`를 자동 등록·실행하고, 제거 시 깔끔하게 정리합니다.
  - `/S` 무인 업그레이드 시 기존 실행 중인 호스트 프로세스를 안전하게 종료·교체하는 NSIS 훅과, 원격 연결 상태에서 바로 실행할 수 있는 `viewer/scripts/silent-install.cmd` 헬퍼를 제공합니다.
- **크로스플랫폼 확장 구조**
  - `viewer/src-tauri/src/keyhook/` 아래 OS별 모듈(`windows.rs`, `macos.rs`, `linux.rs`)로 분리되어 있습니다.

## 디렉토리 구조

```text
tailremoteapp/
├── viewer/                         # Tauri v2 데스크톱 앱
│   ├── scripts/
│   │   ├── prepare-host.ps1        # 설치 파일 번들용 TailRemote.exe 스테이징 스크립트
│   │   └── silent-install.cmd      # 관리자 권한 무인(/S) 설치·업데이트 헬퍼
│   ├── ui/index.html               # Tailscale 로그인 · HTTPS 점검 · QR · 기기 관리 허브 UI
│   └── src-tauri/
│       ├── Cargo.toml
│       ├── tauri.conf.json         # NSIS Windows 설치 파일 및 리소스 번들 설정
│       ├── windows/hooks.nsh       # Remote Unlock Service 설치/제거 및 무인 업그레이드 NSIS 훅
│       ├── icons/                  # TailRemote 로고 기반 앱 아이콘 세트
│       ├── capabilities/default.json
│       └── src/
│           ├── lib.rs              # 멀티 세션 창, 트레이, 기기 별칭 및 CF_HDROP 클립보드 복사
│           ├── tailscale.rs        # Tailscale CLI 상태/HTTPS/피어 조회 및 QR SVG 생성
│           ├── inject.js           # 원격 세션 키보드 브릿지 및 파일 자동 다운로드 트리거
│           └── keyhook/
│               ├── mod.rs          # OS 공통 키 캡처 인터페이스
│               ├── windows.rs      # HID Raw Input (RIDEV_NOHOTKEYS) + 별도 프로세스 WH_KEYBOARD_LL
│               ├── macos.rs        # macOS CGEventTap 확장 스텁
│               └── linux.rs        # Linux Wayland/X11 확장 스텁
├── web/                            # 원본 TailRemote 웹 뷰어
├── windows/                        # 원본 TailRemote Windows 호스트
├── macos/                          # 원본 TailRemote macOS 호스트
├── linux/                          # TailRemote Linux 호스트 (+ 원격→로컬 파일 복사 지원)
└── tailrtc/                        # 원본 TailRemote 순수 C WebRTC 스택
```

## 빌드 및 실행 방법

### Windows 데스크톱 앱 (`viewer/`)

#### 사전 요구사항
- **Node.js** (v18 이상)
- **Rust (rustup)** 및 **Visual Studio C++ Build Tools** (WebView2는 Windows 10/11 기본 포함)

#### 개발 실행 및 설치 파일 빌드

```powershell
cd viewer
npm install

# 개발 모드 실행
npm run tauri dev

# 설치 파일에 포함할 TailRemote.exe 스테이징 (로컬 빌드 또는 기존 설치본)
.\scripts\prepare-host.ps1

# Windows 설치 파일 (NSIS .exe, Remote Unlock Service 포함) 빌드
npm run tauri build
```

빌드가 완료되면 설치 파일은 아래 경로에 생성됩니다.
- `viewer/src-tauri/target/release/bundle/nsis/TailRemote Desktop_0.1.4_x64-setup.exe`

#### 원격 PC 무인 업데이트 (Windows)
설치 파일과 `viewer/scripts/silent-install.cmd`를 원격 PC에 복사해 실행하거나, 아래 명령으로 무인 설치를 실행하면 서비스 재시작 후 자동으로 다시 연결할 수 있습니다.
```powershell
Start-Process ".\TailRemote Desktop_0.1.4_x64-setup.exe" -ArgumentList "/S" -Verb RunAs
```

### Linux 호스트 (`linux/`)

Linux Wayland 호스트에서 원격 → 로컬 파일 복사 기능을 적용하려면 호스트를 다시 빌드합니다.

```bash
cd linux
cmake -B build
cmake --build build -j
```

## 라이선스

원본 프로젝트([LewisOrton/tailremote](https://github.com/LewisOrton/tailremote))와 동일하게 `LICENSE`(AGPL-3.0)를 따릅니다.
