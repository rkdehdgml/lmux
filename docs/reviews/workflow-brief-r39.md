# 교차검증 39차 (읽기 전용)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 표 없이 10줄 이내.
새 기능(사용자 요청): 워크플로 구성원끼리의 handoff 본문 앞에 인계 표시 한 줄을 서버가 붙인다.
- `src-tauri/src/workflow.rs` `handoff_mark`, `control/wf_api.rs` `wf_handoff_view`·`wf_check_handoff`, `control/app_api.rs` `send_unlogged`, 시험 2곳.
반증할 것: 단계 번호가 `context`의 번호와 다른 경우, 홈 전송·일반 send·대기열에 잘못 붙는 경우, 16KiB 한도, `--readonly` 접두사와의 조합, Codex 입력 확인(`resend_enter_if_unsubmitted`) 영향, 기다리는 동안 Run이 바뀐 경우.
답: 새 높음·중간만(파일:줄, 재현, 권장 수정). 마지막 줄 "높음 N개·중간 N개".
