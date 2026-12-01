# 4차 교차검증 요청 (읽기 전용, 이번 변경분만)

수정 금지: 파일을 만들거나 고치거나 지우지 마세요. git은 status·diff만. 결과는 화면에만 출력하세요. 시간이 짧으니 높음·중간만 항목당 3줄 이내로 쓰세요.

3차 지적(`docs/reviews/resume-worktree.md` 3차 아래 표가 아니라 아래 목록)의 수정이 맞는지만 봅니다.
1. `src-tauri/src/control/state.rs`·`app_api.rs` — 붙여넣기 전 화면에 접힌 표식(`[Pasted Content N chars]`)이 있었으면 인정하지 않음(`has_paste_marker`, `draft_is_in_input_checked`, `marker_before`).
2. `src-tauri/src/codex_resume.rs` — 후보를 **생성 시각**으로 판단. `lib.rs` `watch_codex_conversation`의 저장 직전 중복 확인.
3. `src-tauri/src/lib.rs` — `session_delete`·`project_remove`: 기록 삭제 성공 뒤 셸 종료, 정리는 잠금 밖.
4. `src-tauri/src/control/host.rs` — `start_hidden`의 세션 생성을 begin→git(잠금 밖)→finish로 변경. 잠금 해제 시점, 실패 시 롤백.
5. `src/ChangesPanel.tsx` — `rootRef`로 커밋·되돌리기·업데이트·diff 완료 시 폴더가 바뀌었으면 결과 폐기.
6. `scripts/e2e/*.sh` — `E2E_TARGET` 필수, 설치 경로 거부.

이미 알고 있는 한계(지적 불필요): 생성 도중 프로세스가 죽으면 고아 worktree 폴더가 남음, 경로 표기 차이로 정리가 거부될 수 있음, 재확인과 Enter 사이 몇 ms 틈(결정 D70으로 사용자가 수용).

출력: `[높음|중간|낮음] 제목 / 근거(파일:줄) / 시나리오 / 제안`. 높음·중간이 없으면 "높음·중간 없음".
