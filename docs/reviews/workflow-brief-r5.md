# 교차검증 5차 (읽기 전용, 좁게)
**파일을 수정하지 마라.** 한국어. `docs/reviews/workflow-r4.md` 처리 기록의 5라운드 수정만 확인하라: `wf_store.rs max_run_id`, `store.rs raise_next_id`, `workspace.rs Workspace::open`. (1) 손상 복구된 빈 Store에서 새 id가 옛 Run id와 겹치지 않는가 (2) runs.json 읽기 실패·악의적 큰 숫자(u64 초과, 매우 큰 값)로 앱 시작이 실패하거나 id가 오버플로하는가 (3) 읽기 전용 인스턴스·카운터 저장 시점 문제 (4) 이 변경이 만든 높음·중간 회귀. 간결히: 항목별 판정 표 + 새 결함(심각도·근거 파일:줄) + 마지막에 "높음·중간 개수".
