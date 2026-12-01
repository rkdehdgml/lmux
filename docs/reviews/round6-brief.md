# 6차 교차검증 요청 (읽기 전용, 이번 변경분만)

수정 금지: 파일을 만들거나 고치거나 지우지 마세요. git은 status·diff·log만. 결과는 화면에만 출력하세요. 시간이 짧으니 높음·중간만 항목당 3줄 이내로 쓰세요.

5차에서 나온 2개 항목의 수정이 맞는지만 봅니다.

1. **`src-tauri/src/session.rs` `start()`** — 자연 종료 세션을 새 PTY로 교체하는지.
   - 수정 내용: `self.with(id, |s| s.run)` 대신 `self.running(id)` 사용. `running()`이 None이면 맵에서 stale 엔트리 제거 후 새 PTY 생성. 테스트 `start_replaces_a_naturally_exited_session_with_a_new_run` (RED→GREEN).

2. **`src-tauri/src/workspace.rs` `finish_session()`** — 스레드 생성 실패 시 패닉 없는지.
   - 수정 내용: `std::thread::spawn` → `std::thread::Builder::new().spawn()` (Result 반환, 패닉 없음). 실패 시 cleanup 건너뜀(worktree 폴더만 남음, 수동 삭제 가능).

이미 알고 있는 한계(지적 불필요): 스레드 생성 실패 시 worktree 폴더 남음, 자연 종료 세션은 kill() 호출 전까지 맵에 남음(start() 호출 시 제거됨).

출력: `[높음|중간|낮음] 제목 / 근거(파일:줄) / 시나리오 / 제안`. 높음·중간이 없으면 "높음·중간 없음".
