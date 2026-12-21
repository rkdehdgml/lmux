# 교차검증 10차 (읽기 전용) — 지침서(.md) 지정, 터미널 요청 대기 방식
**어떤 파일도 수정하지 마라**(읽기 전용 명령만). 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 결과는 화면에 짧게 답하라(항목당 4줄 이내).
대상: `src/workflowLaunch.ts`(지침서 경로 변환 `guidePath`, 첫 지시 `tail`의 "준비됐어요" 대기 문구, 세션별 `first` 구분), `src/WorkflowEditor.tsx`(지침서 행), `src-tauri/src/workflow.rs`(`valid_guide`), `src/workflowJson.ts`·`WorkflowShareDialogs.tsx`(내보내기 제외·가져오기 무시), `src/NewSession.tsx`.
반증할 것: (1) 지침서 경로가 첫 지시문에 그대로 들어가는데 경로에 따옴표·백틱·`$()`·줄바꿈·공백이 있으면 프롬프트/셸 주입이나 지시문 구조 파괴가 되는지(`valid_guide` 검사로 충분한지), WSL 변환(`D:\x` → `/mnt/d/x`)의 오류(UNC·대소문자 드라이브·`..`), `.md`가 아닌 파일을 가리키는 우회, (2) 가져온 JSON이 `guide`를 통해 임의 파일을 읽게 만드는 경로가 정말 막혔는지, (3) 대기 문구: 묶음의 2번째 이후 세션이 대기하다 영영 시작 못 하는 경우, 단독 세션, 되돌림(loop)·사용자 확인 노드가 첫 노드인 경우 `first` 판정이 틀리는지, 첫 지시 3900자 상한 초과 시 대기 문구가 잘리는지, (4) 기존 `lmuxctl guide/step/handoff`와 새 대기 문구가 충돌하는지.
답 형식: 항목 표 + 새 결함(심각도·파일:줄·시나리오·권장 수정) + 마지막 줄 "높음·중간 개수".
