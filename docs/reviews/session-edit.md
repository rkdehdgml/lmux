# 세션 수정 창 (이름·에이전트·계정) 검증

변경: 사이드바 세션 연필 → `EditSession` 창(이름·에이전트·직접 입력 명령·계정). 셸은 바꾸지 않음(사용자 결정: 이름·에이전트·계정).
백엔드 `session_set_agent`(store `set_session_agent`, `checked_agent_command`), 권한 `build.rs`·`capabilities/default.json`.

## 시험 (최종: 실패 0건)
- Rust `cargo test --lib`(LMUX_SESSION_ID 해제): 484 통과 / 0 실패. 새 시험 `changing_the_agent_drops_the_old_conversation_and_account_and_validates_the_command`.
- 프런트 `tsc --noEmit` + `vitest run`: 28파일 203 통과 / 0 실패. 새 파일 `src/EditSession.test.tsx`(6개).
- 시험 중 발견·수정: ① 명령 권한 누락(`every_command_is_declared_and_allowed`) ② 시험 파일 타입 오류.
- 변이 검사: `agent_session = None` 줄을 지우면 새 시험이 실패함을 확인하고 복원.
- 환경 의존: `wsl_sessions_are_left_alone`는 Lmux 세션 안에서 `LMUX_SESSION_ID`가 있으면 실패(기존 동작).

## Codex 교차검증 (읽기 전용, s62)
| 지적 | 판정 |
|---|---|
| 제어 문자 든 명령은 세션을 끈 뒤에야 거절 | 수정함: 멈추기 전에 `checked_agent_command`로 거름, 시험 추가 |
| 에이전트만 저장되고 계정 거절 시 재시작 누락 | 수정함: `finally`에서 다시 열기 |
| 이름·에이전트·계정이 별도 호출(부분 저장) | 수정 안 함: 기존 계정 변경과 같은 구조, 이름만 남는 정도의 경미한 결과 |
| 프로세스를 먼저 끄므로 저장 실패 시 복구 안 됨 | 수정 안 함: 기존 `session_set_account`와 동일한 순서 |
| 늦은 Stop 훅이 옛 대화 ID를 다시 기록할 수 있음 | 수정 안 함: 기존 계정 변경에도 있는 경합, 후속 과제 |
| 재시작 겹침/모달이 재시작 전에 닫힘 | 수정 안 함: 기존 계정 변경 흐름과 동일 |

## 한계
화면(실제 앱) 클릭 확인은 하지 못함: 설치 후 사용자 확인 필요. Windows 설치 파일 빌드 후 확인.
