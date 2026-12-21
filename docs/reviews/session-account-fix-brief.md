# 병렬 사전 검토: 세션 계정 지정 수정 계획 (2026-12-18)

**읽기 전용. 파일 수정·생성·git 금지. 토큰·로그인 파일 내용·이메일 출력 금지.** Claude가 지금 아래를 구현 중이다. 구현을 기다리지 말고 **현재 코드 기준으로** 계획의 위험을 찾아 달라.

## 계획
1. `src-tauri/src/lib.rs` `account_change`: 고른 계정이 현재 기본 로그인과 같아도 **그대로 지정 저장**(지금은 None으로 바꿈). "기본 계정"을 고르면 None.
   - 지정 계정 == 현재 로그인이면 기존처럼 기본 폴더로 실행(`session_profile::config_dir_of`/`prepare`가 이미 그렇게 함).
   - 화면(`src/sessionAccounts.ts` `accountChoices`)은 현재 로그인 계정도 "고정" 선택지로 보이게(지금은 빠짐).
2. 계정 전환 칸(`src/ClaudeSwitch.tsx`, 백엔드 `claude_switch.rs`의 info): 위치마다 **개별 계정 세션 수**(계정별, 이메일은 화면에서만)와 **연결이 끊긴(중계 없음) 세션 수**를 따로 보이고, 세션 시작·종료 때 목록을 다시 조회.
3. 세션 계정 변경 기록: `session_set_account`가 바뀔 때 데이터 폴더 `diag/`에 시각·세션 id·전/후(기본/개별, 이메일은 가림)·호출 경로를 한 줄 남김.

## 봐 줄 것
- 1번으로 지정 계정 == 현재 로그인인 세션이 생길 때 `claude_switch.rs`(수동·자동 전환 `run`, `scope_sessions`, `candidate`, `release`), `session_profile.rs`(`running_profile_sessions`, `prepare`, `move_to_profile`), `acct_switch.rs`(보관함 holder·stale), `rates`/사용량 키, `profile_accounts`(lib.rs)에서 깨지는 곳. 예: 기본 로그인을 그 계정에서 다른 계정으로 바꿀 때 그 세션이 다시 열리며 프로필로 옮겨지는지, 보관함에 그 계정 로그인이 없으면 어떻게 되는지, 자동 전환이 IN_USE로 막히는지.
- 2번에서 "돌고 있음" 판정에 쓸 기존 함수와 갱신 이벤트(어떤 이벤트를 들으면 되는지).
- 3번 기록에 넣으면 안 되는 것.

## 결과 형식
`[높음|중간|낮음] 파일:줄 — 위험 — 근거 — 제안`, 마지막에 "구현 때 꼭 지킬 것" 목록.
