# 교차검증 22차 (읽기 전용, 7분 안에 짧게)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 항목당 2줄.
21차 지적 수정: H1 `workflow.rs` `run_index`/`effective_run_key`(Run의 sessions 구성원으로 역조회, 최신 started_at 우선, 없으면 g:/s: 키), `control/wf_api.rs` `wf_find`; H2 `control/host.rs` wf_send 담당은 Run.sessions 중 실재 세션, `HomeView.tsx` liveSessions; H3 `context_text`가 다음 담당 세션 id 출력, 규칙문 "context가 알려 준 id로", `wf_api.rs` `wf_check_handoff` + `control/app_api.rs` send_unlogged 경로에서 같은 Run 구성원만 허용; M1 `apply_step`·`confirm_step`에 run_matches; M2 `workflowLaunch.ts` `cut()`.
할 일: 각 항목 해결 여부(파일:줄)와 새 높음·중간 결함만. 마지막 줄 "높음·중간 개수".
