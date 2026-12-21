# 교차검증 21차 (읽기 전용) — 세션 단위: 에이전트 단계 하나당 세션 하나
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 항목당 3줄 이내.
변경: 세션 단위를 (agent, model, account) 조합에서 "사용자 확인이 아닌 노드 하나당 세션 하나(노드 배열에서 사용자 노드를 뺀 순번)"로 바꿨다. TS `src/workflow.ts`(`agentNodes`·`combos`·`firstComboIndex`·`nextStep`·`sessionPlan`/`planText`), `src/workflowLaunch.ts`(세션 이름 `[K] 단계 제목 · comboLabel`, 5~8개면 앞 4개만 묶음), Rust `src-tauri/src/workflow.rs`(`agent_nodes`·`combos`·`session_of`·`check_start`·`next_step`·`plan_send`·`context_text`, `MAX_SESSIONS` 8, 옛 Run(sessions 길이 불일치) 거절), READONLY_MIXED 제거, `WorkflowEditor.tsx`·`NewSession.tsx`·`HomeWorkflows.tsx`.
반증할 것: (1) TS·Rust 매핑 불일치(사용자 노드 위치, 노드 순서 변경 후 저장된 Run), (2) 묶음 밖 5~8번째 세션의 context·handoff·wf_send 대상 해석(`effective_run_key`/`run_keys`가 묶음 밖 세션의 Run을 찾는지 — 묶음 키 `g:`에 Run이 저장되면 묶음 밖 세션은 `s:` 키로 찾을 수 없지 않은지), (3) 옛 Run 판정 누락 경로, (4) 세션 이름 주입·길이, (5) 시작 실패 시 일부 세션만 생성되는 정리 누락.
답: 결함 표(심각도·파일:줄·시나리오·권장) + 마지막 줄 "높음·중간 개수".
