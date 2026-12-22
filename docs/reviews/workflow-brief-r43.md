# r43 재검토: r42 지적 6건 수정 확인
파일 수정 금지, git 금지. r42의 중간 5건·낮음 1건이 고쳐졌는지, 고치면서 새 결함이 생겼는지만 본다.
- 설정 읽는 중/저장 중 변경 유실: src/SettingsPanel.tsx(dirty, latest, 저장하고 닫기)
- 선행 미완료 사용자 단계 오집계: src/workflow.ts workflowTurns
- 병렬 확인 단계: src/HomeView.tsx sendNext(userStep)·추가 확인 단추
- 기존 분할 소실: src/App.tsx NeedList onOpenSession
- 다른 탭에서 스크롤: src/HomeView.tsx toShow
결과: 심각도·파일:줄·재현. 표 없이 12줄 이내. 없으면 "높음 0, 중간 0".
