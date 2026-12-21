# 세션 계정 고정 수정 — 검증 요청 (읽기 전용)

**규칙**: 파일 수정·생성·삭제 금지, git 명령 금지, 빌드·시험 실행 금지. 토큰·로그인 파일 내용·실제 이메일 출력 금지. 근거는 `파일:줄`로.

## 바뀐 것 (D:\dev\lmux, 작업 트리)
1. `src-tauri/src/lib.rs` `account_change`: 고른 계정은 지금 기본 로그인과 같아도 그대로 지정한다("기본 계정 따라가기"만 지정을 푼다). `session_set_account`: WSL tmux 준비 검사를 "지정만 저장" 분기 **앞**으로 옮김. 성공·실패를 `diag/account-changes.log`에 가린 이메일로 남김(`account_change_line`, `log_account_change`, `via` 인자).
2. `src/sessionAccounts.ts` `accountChoices`: 현재 로그인도 선택지에 넣고 `hasOther`로 표시 여부를 정함. `optionLabel`·`defaultLabel` 글자. 소비처 `EditSession.tsx`·`AccountRestart.tsx`·`NewSession.tsx`·`Sidebar.tsx`, `App.tsx`(`via`).
3. `src-tauri/src/claude_switch.rs`: `SwitchInfo.pinned`(현재 로그인이 아닌 계정에 고정돼 중계가 도는 세션 수, 계정별)·`unlinked`(중계가 없고 pane 기록만 있는 세션 수, wsl.exe 미호출), `count_pinned` 시험. `run`에서 기본 로그인 전환 뒤 `carry_pinned`로 옛 로그인·새 로그인에 고정된 세션의 대화 기록을 기본 폴더↔프로필로 복사.
4. `src-tauri/src/session_profile.rs`: `profile_dir` 추가, `running_profile_sessions`는 계정이 지금 기본 로그인이면 0.
5. `src/ClaudeSwitch.tsx`: 고정·끊김 수 표시, `session-spawned`·`session-exit` 구독, 평소 5초 주기 새로 읽기.

## 확인해 줄 것
- 위 변경의 정확성·회귀(특히 `carry_pinned`의 방향, 잠금 순서, 실패 처리, 전환 중 세션 시작과의 경합, `running_profile_sessions` 변경이 `release`/`candidate`/전환 거절 판단에 미치는 영향).
- 진단 기록에 개인정보·비밀이 새지 않는지.
- 이전 사전 검토(`docs/reviews/session-account-fix-brief.md`에 대한 답)의 높음·중간 항목이 해소됐는지.

## 결과 형식
`[높음|중간|낮음] 파일:줄 — 문제 — 근거 — 제안`. 없으면 "높음·중간 없음". 마지막 줄에 수정·git 미실행 확인.
