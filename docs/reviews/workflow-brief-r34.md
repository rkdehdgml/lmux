# 교차검증 34차 (읽기 전용, 짧게)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`(모든 경로는 `src-tauri/src/` 기준).
사용자 화면 결함: Claude 응답을 Esc로 중단하면 `Stop` 훅이 오지 않아 세션이 "작업 중"에 묶이고 handoff가 막혔다. Claude 2.1.335부터 `Interrupt` 훅이 있다(2.1.354에서 실제로 받음: `source:user, reason:stop`). 답변 시작 전에 Esc를 누르면 지시가 입력창에 되돌아오는 것도 실제로 확인했다.
수정:
- `hooks.rs` EVENTS에 `Interrupt`, `events.rs` parse에서 `Hook::Stop`과 같게(→ `Live::Done`).
- `lib.rs` process_hook_event: 상태를 바꾸기 **전에** `note_interrupt`, 중단은 완료 알림을 띄우지 않음.
- `control/delegate.rs`: `note_interrupt`는 (세션→실행 번호)를 기억하고 남은 대기열을 멈춘다(사람이 고치면 풀림). `UserPromptSubmit`에서 지운다. `--notify` 회신은 `Fired::Interrupted`("사용자가 중단했어요").
- `control/app_api.rs` 보내기 루프: 중단된 세션이면 `state.rs` `claude_interrupt_left_empty`(입력줄이 비었거나 바로 위가 중단 표시)일 때만 보내고 아니면 409.
반증할 것: (1) 중단 직후 대기열·회신이 새어 나가는 틈, (2) 되돌아온 지시 뒤에 붙여넣을 수 있는 화면 모양, (3) 잠금 순서(book과 host.activity), (4) 영구히 막히는 경우, (5) 승인 대기 중 Esc.
답: 확인과 새 높음·중간만. 마지막 줄 "높음·중간 개수".
