# 교차검증 29차 (읽기 전용, 짧게)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`.
사용자 화면에서 발견한 결함: 미리보기 Lmux(`LMUX_DATA_DIR=D:\dev\lmux-preview\data`로 실행)의 **WSL 세션**에서 `"$LMUX_CLI" context`를 부르면 설치판 Lmux(기본 `%APPDATA%` 데이터 폴더)에 붙었다. WSL 세션에는 WSLENV로 `LMUX_SESSION_ID`만 넘기고 `LMUX_DATA_DIR`은 안 넘겼기 때문(`bin/lmuxctl.rs:255` 데이터 폴더 결정).
수정: `src-tauri/src/wsl_tmux.rs` `session_env` — 앱 프로세스에 `LMUX_DATA_DIR`이 있으면(빈 값·줄바꿈 제외) `-e LMUX_DATA_DIR=<Windows 경로>`와 WSLENV에 `LMUX_DATA_DIR`(플래그 없음, 값 그대로) 추가.
할 일: (1) 수정 확인, (2) 같은 원인으로 미리보기와 설치판이 서로의 세션·파일에 닿는 다른 경로(Windows 세션 env 상속, 훅 설정 경로, tmux 세션 이름 `lmux-<project>-<distro>` 충돌, kill 조건) 중 높음·중간만. 마지막 줄 "높음·중간 개수".
