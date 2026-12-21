# 교차검증 4차 (읽기 전용)
너는 검토자다. **파일을 수정하지 마라.** 한국어로 답하라. 인증정보 출력 금지.
`docs/reviews/workflow-r3.md`(처리 기록 포함)의 4라운드 수정을 반증하며 확인하라: (1) 복구 표식 제거와 상태 없는 보호(`wf_cmd.rs run_list`: 생존 키가 비면 정리 안 함, 목록에서는 없는 키 Run 제외·디스크 유지, `wf_store::run_list prune`), (2) handoff 대상 id 1회 확정(`bin/lmuxctl.rs resolve_id`, `candidates`, `unfinished_reason`), (3) 홈 카드 현재 묶음 구성원 교집합(`src/HomeView.tsx liveSessions`).
새 결함·회귀를 찾아라: 특히 (a) 정상 단독/묶음 시작·진행·완료 화면 흐름이 깨지지 않는가, (b) `run_list`가 목록에서 숨기는 Run을 `step`·`guide`·`lessons`는 여전히 쓰는 불일치, (c) resolve_id가 정상 handoff(묶음 안 codex 1개)를 거절하는지, (d) 이번 전체 변경(워크플로 기능 전체)에서 아직 보이는 **높음** 결함. 전수 재검토가 아니라 이번 수정과 높음 결함에 집중하라.
답 형식: 항목별 고쳐짐/덜 고쳐짐/회귀 표, 새 결함은 심각도·근거(파일:줄)·시나리오·권장 수정. 마지막에 "높음·중간 개수".
