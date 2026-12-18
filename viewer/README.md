# TailRemote Desktop (Tauri v2 + OS 키보드 후킹)

기존 TailRemote 웹 클라이언트(`web/`)와 호스트 코드를 수정하지 않고, **Windows(주력) / macOS / Linux** 데스크톱 앱으로 감싸 **`Win` / `Super` / `Alt+Tab` / `Alt+F4` / `Win+조합키`**를 원격 호스트로 직접 전달하는 뷰어입니다.

## 실행 방법 (Windows)

사전 요구사항: [Rust (rustup)](https://rustup.rs/), Node.js, Visual Studio C++ Build Tools.

```powershell
cd D:\Project\MangoTangoo\Goguma\tailremoteapp\viewer
npm install
npm run tauri dev
```

## 주요 기능

- **Windows 저수준 키보드 훅 (`WH_KEYBOARD_LL`)**: `session` 창 포커스 + 캡처 ON 상태에서 `Win`, `Win+조합키(Win+D/E/R/1~9/방향키 등)`, `Alt+Tab`, `Alt+F4`, `Alt+Space`, `Ctrl+Esc`를 OS 대신 가로채 원격 호스트로 전달
- **탈출/토글 단축키**: `Right Ctrl` 빠르게 2회 탭 (350ms 이내)
- **macOS 제어용 `Win ↔ Ctrl` 스왑 옵션** 및 창 포커스 해제 시 자동 키 해제(`release_all`)
