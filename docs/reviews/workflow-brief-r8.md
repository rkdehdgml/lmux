# 교차검증 8차 (읽기 전용) — 편집기 UI 변경분
**어떤 파일도 수정하지 마라**(명령도 읽기 전용만). 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 결과는 이 대화 화면에 답하라.
검토 대상: `src/WorkflowEditor.tsx`, `src/WorkflowPickers.tsx`, `src/Dialog.tsx`, `src/HomeWorkflows.tsx`, `src/workflow.ts`(newWorkflow), `src/styles.css`의 `.wf-*`·`.dialog.full`·맨 아래 블록.
변경 5가지를 반증하라: (1) 캔버스 휠 확대·축소(0.2~2.5, 커서 기준)와 빈 곳 끌기 이동, 맞춤 버튼. 노드 끌기·포트 연결·드롭 판정(`point()`, `elementFromPoint`)이 확대·이동 상태에서도 맞는지, 노드 수가 바뀔 때만 자동 맞춤하는 것이 드래그 중 좌표 상한(0~5000)·창 크기 변경과 충돌하는지, 휠 리스너 정리. (2) 새 워크플로가 빈 캔버스(노드 0개)로 시작: 노드 0개일 때 깨지는 코드(Math.max 빈 배열, combos, sessionPlan, 저장 검증, 가져오기·내보내기)가 없는지. (3) 이미 이어진 노드에서 시작점 클릭 후 끝 노드 클릭 시 연결 삭제(`onClick`의 findIndex): 되돌림 연결·반대 방향·중복 처리가 맞는지, 의도치 않게 지워지는 경로. (4) 스킬 선택 UI(`SkillPicker`)와 모델 select에서 설명(note) 제거: 접근성·검색·선택 해제·목록 밖 스킬 유지. (5) 편집기 창 전체 화면(`full`): 작은 화면에서 잘림·스크롤 불가, 다른 `wide` 대화상자(`WorkflowShareDialogs` 미리보기)에 영향.
답 형식: 항목 표 + 새 결함(심각도·파일:줄·시나리오·권장 수정) + 마지막 줄 "높음·중간 개수".
