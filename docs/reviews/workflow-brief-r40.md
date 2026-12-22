# 교차검증 40차 (읽기 전용)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 표 없이 10줄 이내(화면이 작아 길면 잘린다).
39차 높음 1·중간 3 수정 확인:
1. 표시를 짧게(`[워크플로 a단계 → b단계 인계]`) 앞에, 안내는 본문 뒤에(`workflow.rs` `handoff_mark`·`handoff_body`). 붙이기 전 Codex 입력창이 이미 같은 글로 시작하면 409(`control/state.rs` `leftover_in_input`, `control/app_api.rs` `deliver_to`).
2. 최종 본문 기준 16KiB 재검사(`send_unlogged`).
3. 기다리는 동안 Run에 편입(None→Some)되어도 409(`control/wf_api.rs` `wf_recheck_handoff`).
4. 좁은 칸에서 넘어간 입력줄을 이어서 비교(`control/state.rs` `current_input_line`).
답: 해결 여부 한 줄, 새 높음·중간만(파일:줄, 재현, 권장 수정 각 2줄). 마지막 줄 "높음 N개·중간 N개".
