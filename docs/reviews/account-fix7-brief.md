# 읽기 전용 검증: 미수정 7건 수정
파일 수정·생성 금지, git 변경 명령 금지(git diff 읽기 가능), 빌드·시험 실행 금지, 토큰·로그인 파일 내용 출력 금지.
배경: docs/reviews/account-switch-ui.md 의 B-2, C, E, F, G, H, I 를 고쳤다. 변경은 `git diff -- src-tauri/src/acct_switch.rs src-tauri/src/session_profile.rs src-tauri/src/claude_switch.rs src-tauri/src/lib.rs src/App.tsx`.
수정 요지:
- C: 보관 항목에 `stale` 표시. 프로필로 옮기면 true, 회수가 프로필의 최신 로그인으로 갱신하면 false. stale이면 후보 제외·switch_to 거절·프로필 재주입 안 함(안내 문구 반환).
- E: move_to_profile이 프로필에 다른 이메일로 로그인돼 있으면 거절.
- B-2: claude_switch `candidate()`가 holder=profile이라도 그 개별 세션이 모두 닫혔으면 후보로 본다.
- F: App.tsx 세션 수정에서 에이전트 변경 뒤 계정 실패는 안내 후 창을 닫고 다시 연다.
- G: session_set_account가 멈춘 뒤 실패하면 원래 계정으로 다시 연다(시작 잠금을 먼저 푼다).
- H: copy_transcript가 읽기 오류를 Err로, 기록이 없어 새 대화면 안내 이벤트.
- I: 개별 계정 WSL 세션은 tmux 없으면 로그인 이동·세션 종료 전에 거절(start_session, session_set_account).
확인: 각 항목이 실제로 해소됐는지, 새 결함(교착·잠금 순서, 토큰 손실, 이전 버전 데이터(stale 없음) 호환, 세션 중복 실행, 안내 누락)을 만들었는지. 반증을 시도한 뒤 남긴다.
결과 형식: 항목별 판정 + 파일:줄 근거 + 심각도(높음/중간/낮음). 마지막 줄 "검토 끝".
