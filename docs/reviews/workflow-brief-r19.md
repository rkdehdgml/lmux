# 교차검증 19차 (읽기 전용) — 18차 지적 수정 확인
**어떤 파일도 수정하지 마라**(읽기 전용 명령만). 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 항목당 3줄 이내.
18차 지적 수정: H1 `workflow.rs` `run_keys`/`effective_run_key`를 `control/wf_api.rs`(context)와 `control/host.rs`(wf_send)가 공유, 키 불일치면 거절. M1 `confirm_step`/`plan_send`에 `round` 인자(불일치면 STALE_VIEW), `api.ts`·`HomeView.tsx`가 run.round 전송. M2 cmd 호출문을 `%` 없는 문장 안내(`CMD_CLI`, TS `cliCall`·Rust `cli_call`). M3 `store.rs` `SessionRecord.rules_needed`로 판단(`.need` 제거), `workspace.rs` `rules_for_launch`. L1 `WorkflowEditor.tsx` 언마운트·lostpointercapture 정리, `src/WorkflowEditor.test.tsx`.
할 일: (1) 각 항목이 실제로 고쳐졌는지 파일:줄로 확인, (2) 수정이 만든 새 결함·회귀 반증(옛 세션 레코드 역직렬화, rules_needed 기록 시점과 세션 생성 실패 경합, round 미전송 호출자, effective_run_key와 실제 handoff 대상 불일치, 규칙문 주입). 이미 검토한 17차 범위의 재지적은 새 근거가 있을 때만.
답: 항목별 확인 표 + 새 결함 표(심각도·파일:줄·시나리오·권장) + 마지막 줄 "높음·중간 개수".
