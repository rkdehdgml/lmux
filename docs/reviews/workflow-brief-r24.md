# 교차검증 24차 (읽기 전용)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 항목당 3줄 이내.
대상: 커밋 `52e280b`(노트북의 "24차 보완 후보", 검증 미완료)과 그 앞 `6adbd89`의 21·22차 수정. `git show 52e280b`로 변경을 볼 수 있다(git은 읽기만).
- 21차 수정(H1 `run_index`/`effective_run_key` 구성원 역조회, H2 wf_send 담당은 Run.sessions, H3 `context_text` 담당 세션 id·`wf_check_handoff`·`app_api.rs` send_unlogged 같은 Run만, M1 `apply_step`·`confirm_step` run_matches, M2 `cut()`), 22차 H1(`wf_check_handoff`가 보내는 쪽·받는 쪽 유효 Run 일치).
- 52e280b: `control/host.rs` wf_send → `workflow::plan_home_send`/`recheck_home_send` + `app_api.rs` `send_gated`(대상이 쉬는 것을 확인한 뒤 첫 쓰기 직전 최신 상태 재확인), `wf_api.rs` 변경, 방어 시험(`wf_api.rs` handoff 유효 Run 일치, `app_api.rs` 비구성원 403·쓰기 없음).
반증할 것: (1) 위 수정이 실제로 해결됐는지 파일:줄, (2) send_gated의 잠금 순서·교착·재확인 실패 시 부분 쓰기(붙여넣고 Enter 못 보냄), 큐/회신(`--notify`) 경로와의 상호작용, (3) plan_home_send·recheck 판단과 context·handoff의 Run 해석 불일치, (4) 새 회귀.
답: 확인 표 + 새 결함 표(심각도·파일:줄·시나리오·권장) + 마지막 줄 "높음·중간 개수".
