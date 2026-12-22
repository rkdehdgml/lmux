# 교차검증 31차 (읽기 전용, 짧게)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`.
30차 M1 수정: `src-tauri/src/shell.rs` WSL 직접 실행(tmux 없는 대체 경로) — 앱에 `LMUX_DATA_DIR`이 있으면 WSLENV에 `LMUX_DATA_DIR`(값 그대로)을 붙여 WSL 안과 거기서 부른 `lmuxctl.exe`로 전달. 첫 명령(`LMUX_CMD/u`)이 있을 때와 합쳐 기존 WSLENV 뒤에 덧붙인다. `wsl.exe` 프로세스는 앱 환경을 물려받는다.
할 일: 수정 확인과 새 높음·중간만. 마지막 줄 "높음·중간 개수".
