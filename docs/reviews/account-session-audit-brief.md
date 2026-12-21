# 읽기 전용 전수 검토: 계정 전환과 세션
파일 수정·생성 금지, git 변경 명령 금지(git diff·log 읽기 가능), 빌드·시험 실행 금지, 토큰·로그인 파일 내용 출력 금지.
범위: Claude·Codex 계정 전환(수동 예약·지금 바로·자동 전환), 세션별 개별 계정(프로필), 세션 시작·재시작·종료·삭제·복원, 세션 수정 창, 사이드바 계정 작업, WSL tmux 세션.
파일: src-tauri/src/{claude_switch,codex_switch,acct_switch,session_profile,profiles,session,store,rates,codex_resume,wsl_tmux,workspace}.rs, lib.rs(start_session·session_set_account·session_set_agent·kill/delete·복원), src/{App,ClaudeSwitch,CodexSwitch,AccountRestart,EditSession,Sidebar,sessionAccounts,AccountsPanel}.tsx.
이미 알려진 것(다시 보고하지 말고 "남아 있음/해소됨"만 표시): docs/reviews/account-switch-ui.md 의 B-2, C, E, F, G, H, I.
찾을 것: 새 버그, 경쟁 상태, 잠금 순서 문제, 로그인 손실·토큰 덮어쓰기, 대화 승계 실패, 시험이 빠진 위험 경로. 각 지적은 반증을 시도한 뒤 남긴다.
결과 형식: 항목별 제목 + 파일:줄 근거 + 재현 순서 + 심각도(높음/중간/낮음) + 확신도. 마지막에 알려진 항목 상태 표. 마지막 줄 "검토 끝".
