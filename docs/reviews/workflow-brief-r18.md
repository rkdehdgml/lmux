# 교차검증 18차 (읽기 전용) — 17차 지적 수정 확인
**어떤 파일도 수정하지 마라**(읽기 전용 명령만). 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 항목당 3줄 이내.
17차 지적(H1 규칙문에 워크플로 이름, H2 wf_send 대상·본문을 프런트가 결정, M1 confirm_step 검증, M2 셸별 호출문, M3 규칙 파일 유실 시 무경고 실행, M4 합류 단계 조기 handoff, M5 되돌림 출발 단계 안내, M6 PowerShell 경로 인용, L1 드래그 Esc, L2 재계산)이 고쳐졌다고 한다.
관련: `src/workflowLaunch.ts`, `src/workflow.ts`(cliCall·nextStep), `src/HomeView.tsx`, `src/api.ts`, `src/WorkflowEditor.tsx`, `src-tauri/src/workflow.rs`(context_text·confirm_step·plan_send·cli_call), `control/host.rs`(wf_send), `agent.rs`(ps_quote·path_arg), `workspace.rs`(wf-rules·.need).
할 일: (1) 각 항목이 실제로 고쳐졌는지 파일:줄로 확인, (2) 수정으로 생긴 새 결함·회귀(특히 주입, 다른 run/묶음 세션으로 전송, 이중 확인 경합, 셸 판정 오류, .need 파일 정리 누락, 리스너 누수)를 반증 시도.
답: 항목별 확인 결과 표 + 새 결함 표(심각도·파일:줄·시나리오·권장) + 마지막 줄 "높음·중간 개수".
