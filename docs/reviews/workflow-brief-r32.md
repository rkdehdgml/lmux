# 교차검증 32차 (읽기 전용, 짧게)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`.
사용자 화면 결함: 워크플로 세션은 첫 지시 없이 뜨는데, Claude 세션은 훅 상태(`live`)가 None이면 `classify`가 Unknown이라 1단계→2단계 handoff가 "대상 상태를 알 수 없어서 보내지 않았어요"로 거절됐다(사람이 2단계 세션에 한 번 입력해야 풀림).
수정:
- `src-tauri/src/control/host.rs` `hook()`: `live`가 None이고, 이 세션 HookEntry가 있고, 이번 실행에서 `SessionStart`(프로세스 시작, `events::is_process_start`)를 받아 `HookStates.started`에 있으면 `Live::Done`(=Idle)으로 본다. 잠금 순서 states→started(`handle_start`와 같음).
- `src-tauri/src/lib.rs` `process_hook_event`: `SessionEnd`가 오면 `started`에서 제거(셸만 남은 세션에 보내지 않게). `started`는 실행마다 `session launch`에서도 지워진다(lib.rs 487 부근).
알려진 한계: Claude가 `SessionEnd` 없이 죽으면 started가 남는다 — 기존에도 `Stop` 뒤 죽으면 Done이 남는 같은 위험이 있고, `paste_and_submit`가 입력창 확인 후 Enter를 보낸다.
반증할 것: (1) 이 판단이 UI 상태 표시(완료 배지·작업 수)에 새어 나가는지, (2) /clear·resume 등 `SessionStart`(process start 아님)로 잘못 켜지는지, (3) 잠금 순서·교착, (4) `SubagentStop`(End로 매핑)과의 상호작용, (5) 큐/`--notify` 회신이 새로 뜬 세션을 '끝남'으로 오인해 알림을 보내는지.
마지막 줄 "높음·중간 개수".
