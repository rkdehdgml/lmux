# r47 재검토
파일 수정 금지, git 금지. r46의 높음 2·중간 1 수정만 확인한다.
- 편집기 미저장 확인: src/HomeWorkflows.tsx opened/leaving/closeDraft
- 저장 중 추가 편집: src/Dialog.tsx 본문 inert={busy}
- 절전 신호 유실: src-tauri/src/lib.rs 무제한 channel, send
- 라이트 편집 캔버스 색: src/styles.css .wf-hint/.wf-cv/.wf-cvi
고치면서 새 결함이 생겼는지도 본다. 결과: 심각도·파일:줄·재현. 10줄 이내. 없으면 "높음 0, 중간 0".
