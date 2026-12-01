# 5차 교차검증 요청 (읽기 전용, 이번 변경분만)

수정 금지: 파일을 만들거나 고치거나 지우지 마세요. git은 status·diff·log만. 결과는 화면에만 출력하세요. 시간이 짧으니 높음·중간만 항목당 3줄 이내로 쓰세요.

4차 미해결 항목 ② ③의 수정이 맞는지만 봅니다.

1. **`src-tauri/src/session.rs` `running()`** — 자연 종료한 프로세스를 거르는지.
   - 수정 내용: `exit_code.is_some()`이면 `None`을 돌려줌. 테스트 `running_returns_none_when_process_has_exited_naturally` (RED→GREEN).
   - 확인: `lib.rs`와 `mobile.rs`의 `running()` 호출부에서 이 변화가 의도치 않은 부작용을 일으키지 않는지.

2. **`src-tauri/src/workspace.rs` `finish_session()`** — 롤백 Git 정리가 잠금 밖에서 실행되는지.
   - 수정 내용: `inspect_err` 안의 `remove_if_clean`을 `std::thread::spawn`으로 별도 스레드에서 실행.
   - 확인: 스레드 누수, 패닉 전파, 정리 미완료 상태 등 새 문제가 없는지.

이미 알고 있는 한계(지적 불필요): 스레드가 완료되기 전에 프로세스가 종료되면 worktree 폴더가 남음(드문 경로, 수동 삭제 가능), `running()` 변경 후에도 세션 맵에서 항목이 제거되지 않음(만료된 세션은 계속 맵에 남음 — 이 부분은 이전부터 있던 동작).

출력: `[높음|중간|낮음] 제목 / 근거(파일:줄) / 시나리오 / 제안`. 높음·중간이 없으면 "높음·중간 없음".
