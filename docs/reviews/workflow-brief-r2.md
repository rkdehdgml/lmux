# 교차검증 2차 (읽기 전용) — 수정 확인과 새 화면

너는 검토자다. **파일을 수정하지 마라.** 한국어로 답하라. 인증정보 출력 금지.
1차 결과 `docs/reviews/workflow-r1.md`(처리 기록 포함)의 높음·중간 항목이 정말 고쳐졌는지 코드에서 **반증을 시도하며** 확인하라. 고쳐졌다고 보고된 것: H1 H2 H3 H4 H6 H7 M1 M2 M3 M4 M5 M6 M7 M8 M9 M10 M11 L1 L2 L3. 수정 안 함: H5.
추가 변경(D138, `docs/decisions.md`): 워크플로 추가·편집은 홈의 '워크플로' 메뉴 ＋ 버튼의 모달, 옵시디언도 홈 메뉴, 설정에는 사용/미사용 토글(`workflowEnabled`)만. 미사용이면 홈 메뉴·새 세션 선택·사이드바 이름표 숨김(데이터 유지). 이 새 화면(`src/HomeView.tsx`, `HomeWorkflows.tsx`, `SetWorkflow.tsx`, `SettingsPanel.tsx`, `NewSession.tsx`, `App.tsx`)과 새 백엔드 코드(`workflow.rs check_start`, `wf_cmd.rs`, `wf_store.rs`, `vault.rs lessons_for_delivery`, `store.rs writable/runs_prunable`, `control/*`, `bin/lmuxctl.rs`)에서 **수정 때문에 새로 생긴 결함·회귀**도 찾아라.
특히: (a) 수정 코드가 정상 흐름(단독 1조합, 묶음 2~4, 되돌림, 사용 안 함 전환)을 잘못 거절하지 않는가, (b) 프런트·백엔드 인자·키 불일치(`lesson_approve expectedHash`, `workflowEnabled`, `nolog`), (c) 검사 누락, (d) 시험이 실제로 결함을 잡는가.
답 형식: 항목마다 심각도(높음/중간/낮음)·제목·근거(파일:줄)·시나리오·권장 수정. 확실치 않으면 "추정". 1차 항목별 "고쳐짐/덜 고쳐짐/회귀" 표를 넣고, 마지막에 "높음·중간 개수"를 적어라.
