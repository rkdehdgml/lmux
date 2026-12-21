# 읽기 전용 교차검증: 계정 전환 동작
파일 수정·생성 금지, git 명령·빌드 금지, 토큰·로그인 파일 내용 출력 금지.
사용자 증상: 계정·사용량 창의 Claude 계정 전환, 사이드바 "계정 바꿔 다시 시작" 등 계정 관련 동작이 정상 동작하지 않는 것 같다.
대상: src/{App,ClaudeSwitch,AccountsPanel,Sidebar,AccountRestart,EditSession}.tsx, src/styles.css, src-tauri/src/{claude_switch,acct_switch,session_profile,profiles}.rs, lib.rs(session_set_account, start_session).

Claude의 주장(각각 반증을 시도해 판정):
- A. 전환 결과·거절 문구(App.tsx의 .banner)는 계정 모달(.accounts-overlay, fixed z-index 200) 뒤에 가려 사용자에게 안 보인다.
- B. 개별 계정(프로필) 세션이 도는 계정으로의 기본 로그인 전환은 IN_USE로 거절된다(설계). holder=profile 계정은 candidate_info가 usable=false라 그 계정의 세션이 없어도 자동 전환 후보에서 계속 제외된다.
- C. 보관함의 오래된(만료·갱신 회전된) 토큰 사본이 move_to_profile/reclaim_from_profile 경로로 다시 주입돼 재로그인이 필요해질 수 있다(추정). 실제 가능한 순서를 코드 경로로 제시.

Claude가 놓친 계정 전환 버그(사이드바·세션 수정 창 포함)도 찾아라.
결과 형식: 항목별 판정 + 파일:줄 근거 + 재현 순서 + 심각도(높음/중간/낮음). 마지막 줄에 "검토 끝".
