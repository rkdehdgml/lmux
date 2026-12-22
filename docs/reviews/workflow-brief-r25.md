# 교차검증 25차 (읽기 전용, 짧게)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`.
24차 M1 수정: `src-tauri/src/control/app_api.rs` 보내기 루프에서 `gate()` 통과 직후 입력 세대(`input_gen != seen`)와 유휴 상태(같은 run의 activity로 `send_state == Idle`)를 다시 확인하고, 바뀌었으면 잠금을 풀고 기다렸다 재시도(기한 넘으면 busy 오류). 또 `workflow.rs:968` clippy 수정(assert_eq! bool → assert!).
할 일: 수정 확인(파일:줄), 이 재시도가 만든 새 결함(무한 루프, 일반 `send` 경로 회귀, 오류 문구)만. 마지막 줄 "높음·중간 개수".
