# 교차검증 12차 (읽기 전용) — 11차 수정분 재검토
**어떤 파일도 수정하지 마라**. 한국어, 짧게(항목당 3줄). 작업 폴더 `/mnt/d/dev/lmux`.
11차 M1(절대경로 규칙 `valid_guide`/`GUIDE_OK`), L1(U+3164 등), M2(`firstComboIndex` 위상 정렬), M3(같은 세션/사용자 확인/다른 세션 구분 문구), M4(`launchWorkflow` 시작 시 `validate`)가 `src/workflow.ts`, `src/workflowLaunch.ts`, `src-tauri/src/workflow.rs`에서 제대로 고쳐졌는지 반증하고 새 결함을 찾아라. 제외: 요청 대기 중 '진행 중' 표시, 지침서 실제 존재 확인.
답: 항목별 해결/미해결 + 새 결함(심각도·파일:줄·시나리오·권장 수정) + 마지막 줄 "높음·중간 개수".
