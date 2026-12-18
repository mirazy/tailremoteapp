# TailRemote App (Desktop Viewer Wrapper)

[TailRemote](https://github.com/LewisOrton/tailremote)의 브라우저 기반 원격 데스크톱 클라이언트를 **Tauri v2 데스크톱 앱**으로 감싸고, **OS 저수준 키보드 후킹**을 추가한 프로젝트입니다.

> **원본 프로젝트 (Upstream):** https://github.com/LewisOrton/tailremote

## 배경 및 목적

기존 TailRemote는 브라우저만으로 120fps 하드웨어 HEVC WebRTC 원격 제어가 가능하지만, 브라우저 보안 제약으로 인해 **`Win` / `Super`, `Win+조합키`, `Alt+Tab`, `Alt+F4`** 같은 OS 예약 단축키가 로컬 OS에 가로채져 원격 호스트(Linux · macOS 등)로 전달되지 않는 단점이 있습니다.

이 저장소는 기존 TailRemote 호스트와 `web/` 클라이언트를 그대로 활용하면서, Windows를 주력 클라이언트 환경으로 하여 시스템 키 입력을 앱 내부로 독점 캡처해 원격 호스트에 직접 전달하는 경량 데스크톱 뷰어(`viewer/`)를 추가합니다.

## 주요 기능

- **Windows 저수준 키보드 후킹 (`WH_KEYBOARD_LL`)**
  - 전용 Win32 메시지 루프 스레드에서 키 이벤트를 가로채며, 세션 창에 포커스가 있고 캡처 모드가 활성화된 동안에만 동작합니다.
  - **캡처 대상 키:** `Win` (`MetaLeft`/`MetaRight`), `Win + 모든 조합키` (`Win+D`, `Win+E`, `Win+R`, `Win+1~9`, `Win+방향키` 등), `Alt+Tab`, `Alt+F4`, `Alt+Space`, `Alt+Esc`, `Ctrl+Esc`
  - **탈출/토글 단축키:** 세션 창에서 `Right Ctrl`을 빠르게 두 번(350ms 이내) 누르면 키 캡처 ON/OFF 전환
  - **키 걸림 방지:** 창 포커스가 해제되거나 닫히면 즉시 모든 수정키(`release_all`)를 해제합니다.
- **기존 TailRemote 호스트 무수정 호환**
  - 런처 UI에서 호스트 주소(`https://<host>.ts.net:7443` 등)에 직접 연결하고, `initialization_script`(`inject.js`)를 주입해 후킹된 키를 기존 `web/input.js`가 처리하는 표준 DOM `KeyboardEvent`로 전달합니다.
  - Windows WebView2(Edge Chromium)를 사용해 하드웨어 HEVC WebRTC 디코딩 성능을 그대로 유지합니다.
- **호스트 OS 프리셋 및 키 스왑**
  - 원격 호스트 프리셋(`Linux / Hyprland`, `macOS`, `Windows`)과 macOS 제어 시 유용한 **`Win ↔ Ctrl` 스왑** 옵션을 제공합니다.
- **크로스플랫폼 확장 구조**
  - `viewer/src-tauri/src/keyhook/` 아래 OS별 모듈(`windows.rs`, `macos.rs`, `linux.rs`)을 분리해 추후 macOS(`CGEventTap`) 및 Linux(Wayland `zwp_keyboard_shortcuts_inhibit_manager_v1` / X11 `XGrabKeyboard`) 확장이 가능합니다.

## 디렉토리 구조

```text
tailremoteapp/
├── viewer/                         # Tauri v2 데스크톱 뷰어 (신규 추가)
│   ├── ui/index.html               # 호스트 연결 및 키 매핑 런처 UI
│   └── src-tauri/
│       ├── Cargo.toml
│       ├── tauri.conf.json
│       ├── capabilities/default.json
│       └── src/
│           ├── lib.rs              # Tauri 세션 창 생성 및 이벤트 브릿지
│           ├── inject.js           # 원격 웹 세션 주입용 키보드 브릿지 & 상태 토스트
│           └── keyhook/
│               ├── mod.rs          # OS 공통 키보드 훅 인터페이스 및 상태 관리
│               ├── windows.rs      # Windows WH_KEYBOARD_LL 구현
│               ├── macos.rs        # macOS CGEventTap 확장 스텁
│               └── linux.rs        # Linux Wayland/X11 확장 스텁
├── web/                            # 원본 TailRemote 웹 뷰어
├── windows/                        # 원본 TailRemote Windows 호스트
├── macos/                          # 원본 TailRemote macOS 호스트
├── linux/                          # 원본 TailRemote Linux 호스트
└── tailrtc/                        # 원본 TailRemote 순수 C WebRTC 스택
```

## 빌드 및 실행 방법 (Windows)

### 사전 요구사항
- **Node.js** (v18 이상)
- **Rust (rustup)** 및 **Visual Studio C++ Build Tools** (WebView2는 Windows 10/11 기본 포함)

```powershell
# Rust 미설치 시
winget install Rustlang.Rustup
```

### 개발 모드 실행 및 빌드

```powershell
cd viewer
npm install

# 개발 모드 실행
npm run tauri dev

# 배포용 실행 파일 / 설치 프로그램 빌드
npm run tauri build
```

## 라이선스

원본 프로젝트([LewisOrton/tailremote](https://github.com/LewisOrton/tailremote))와 동일하게 `LICENSE`(AGPL-3.0)를 따릅니다.
