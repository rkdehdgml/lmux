# 교차검증 의뢰: WSL 세션의 개별 계정이 기본 계정으로 바뀐 원인 (2026-12-18)

**읽기 전용이다. 파일을 고치거나 만들지 말고 git 명령도 쓰지 말 것. 토큰·로그인 파일(.credentials.json 등) 내용·이메일 주소를 출력하지 말 것(필요하면 "계정 A/B"로).**

## 상황
- 사용자: WSL에서 몇 세션은 개인 계정, 몇 세션은 회사 계정으로 돌리는데, 설정 > "Claude 계정 전환" 칸에는 WSL의 기본 로그인(회사)만 보이고 "Claude 세션 2개"로 나온다. 무조건 기본 계정으로만 가는 것 같다고 함.
- Claude 조사 결과(검증 대상):
  1. 그 칸은 위치별 기본 로그인만 보이는 것이 설계(`src/ClaudeSwitch.tsx`), 세션 수는 `src-tauri/src/claude_switch.rs` `scope_sessions`(개별 계정 세션 제외) → `targets`/`states_of`로 **돌고 있는 것만** 센다.
  2. 지금 `%APPDATA%\io.github.lmux.app\state.json`의 WSL Claude 세션 4개 모두 `account` 없음, 실행 중 claude 프로세스 4개 모두 `CLAUDE_CONFIG_DIR` 없음(= 기본 로그인).
  3. 오늘 09:20~09:22에 두 대화 기록이 개인 계정 프로필(`~/.lmux/claude-profiles/<hex>/projects/...`)에서 기본 폴더(`~/.claude/projects/...`)로 복사된 흔적 → `src-tauri/src/lib.rs` `session_set_account`(개별 → 기본, `copy_transcript`)가 불렸다고 추정.
  4. `session_set_account`를 부르는 곳은 `src/App.tsx`의 세션 수정 창(`EditSession`)과 "계정 바꿔 다시 시작"(`AccountRestart`)뿐이라 사람의 조작으로 추정. 자동 전환·재설치·재시작이 세션 `account`를 지우는 경로는 못 찾음.

## 봐 줄 것
- 위 1~4가 코드와 맞는지. 특히 **사람이 의도하지 않았는데 세션 `account`가 비워지거나 기본으로 바뀌는 경로**가 있는지:
  - `EditSession.tsx`/`AccountRestart.tsx`: 계정을 바꾸지 않고 이름만 저장해도 `null`이 보내지는 경우(예: `infos`가 비었거나 늦게 와서 목록에 그 계정이 없을 때, 대소문자, `options.length === 0`이라 select가 안 보일 때)
  - `lib.rs` `account_change`(현재 로그인과 같은 계정은 None으로 저장) — 기본 로그인이 잠시 개인 계정이었다가 회사로 돌아오면 개별 지정이 사라지는지
  - `store.rs`(`set_session_agent`·`set_session_account_with`·불러오기·마이그레이션), 세션 복원·재시작(`restart`)·워크스페이스 저장에서 `account`가 빠지는 경우
  - `claude_switch.rs`(기본 로그인 전환·자동 전환·`release`)가 세션 지정을 바꾸는지
- "Claude 세션 N개"가 실제 돌고 있는 세션보다 적게 나오는 이유(`states_of`의 판정)가 맞는지

## 결과 형식
항목마다 `[높음|중간|낮음] 파일:줄 — 문제 — 근거 — 제안`. 조사 1~4 각각 "맞음/틀림(근거)". 문제가 없으면 "높음·중간 없음".
