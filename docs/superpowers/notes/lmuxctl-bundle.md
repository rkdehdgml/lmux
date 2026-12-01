# lmuxctl 설치 파일 포함 확인 (2026-12-01)

- `src-tauri/src/bin/lmuxctl.rs`를 추가하면 Tauri 번들러가 **설정 없이** `lmuxctl.exe`를 설치 파일에 넣는다.
  생성된 NSIS 스크립트(`src-tauri/target/release/nsis/x64/installer.nsi`)에 `; Copy external binaries` 아래
  `File /a "/oname=lmuxctl.exe" ...\target\release\lmuxctl.exe`가 있고, 제거 때 `Delete "$INSTDIR\lmuxctl.exe"`도 있다.
  메인 실행 파일(`Lmux.exe`)과 같은 `$INSTDIR`에 놓인다(설치 모드 currentUser, UAC 없음).
- 설치 파일 크기 5.61MiB → 5.71MiB(+0.1MiB). `lmuxctl.exe` 자체는 278KB.
- `Cargo.toml`에 `default-run = "lmux"`를 두어 `cargo run`이 앱을 가리키게 했다.
- **실제 설치는 하지 않았다**: 설치하면 사용자의 설치본(`%LOCALAPPDATA%\Lmux`)을 덮어쓰므로 사용자가 직접 설치할 때 확인한다.
  `control::env::cli_path()`는 실행 중인 앱 exe 옆의 `lmuxctl.exe`를 찾는다(테스트 있음).
