# r45 검토: 효과 없던 설정 연결
파일 수정 금지, git 금지. 대상: src-tauri/src/lib.rs(save_settings, saved_settings, context_crossed, notify_context, 절전 스레드, process_hook_event의 알림 조건, watch_codex_state·handle_status의 notify_context 호출), src/TerminalView.tsx(스크롤백·WebGL), src/terminalPrefs.ts, src/SetLook.tsx·SetPerf.tsx·SetNotify.tsx·SetAbout.tsx.
볼 것: 잠금 순서(Mutex<Workspace>와 states)로 인한 교착이나 훅 처리 지연, 설정을 못 읽을 때 기존 동작 유지, 절전 해제·재적용 누락, 알림이 반복되거나 빠지는 경우, 실제로 동작하던 설정을 화면에서 뺀 경우. shell.css .ph-info 높이 제한(r44 중간 1)도 확인.
결과: 심각도·파일:줄·재현. 표 없이 15줄 이내. 없으면 "높음 0, 중간 0".
