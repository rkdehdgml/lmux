# 교차검증 23차 (읽기 전용, 7분 안에 짧게)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `C:\dev\lmux`(WSL이면 `/mnt/c/dev/lmux`). 항목당 2줄.

재검토 대상(22차 지시 `docs/reviews/workflow-brief-r22.md`의 21차 지적 수정):
- H1 `workflow.rs` `run_index`/`effective_run_key`(Run 구성원 역조회, 최신 started_at 우선, 없으면 g:/s: 키), `control/wf_api.rs` `wf_find`
- H2 `control/host.rs` wf_send 담당은 Run.sessions 중 실재 세션, `HomeView.tsx` liveSessions
- H3 `context_text`가 다음 담당 세션 id 출력, `wf_check_handoff` + `control/app_api.rs` `send_unlogged`에서 같은 Run 구성원만 허용
- M1 `apply_step`·`confirm_step`의 run_matches
- M2 `workflowLaunch.ts` `cut()`

22차 H1 수정: `control/wf_api.rs:35` `wf_check_handoff`는 보내는 쪽과 받는 쪽의 유효 Run이 같아야 허용한다(한 세션이 두 Run에 겹치는 경우).

추가한 방어 시험(제품 코드 변경 없음):
- `control/wf_api.rs:276` `handoff_requires_the_same_effective_run_for_sender_and_recipient`: A(시작 10, s1·s2)·B(시작 20, s2·s9)에서 s1→s2 403, s9→s2 허용, s2→s1 403, s1→비구성원 403
- `control/app_api.rs:1163` `handoff_to_a_session_outside_the_run_is_403_and_writes_nothing`: 비구성원 전달 403·쓰기 없음, 같은 Run 전달은 성공

참고: Run 밖 세션으로의 handoff 403은 현재 제품 동작 그대로다. 이 정책에 대한 사용자 결정은 아직 없다.

할 일: 각 항목 해결 여부(파일:줄)와 새 높음·중간 결함만. 마지막 줄 "높음·중간 개수".
