# r46 재검토
파일 수정 금지, git 금지.
1. r45 중간 1·2 수정 확인: src-tauri/src/lib.rs save_settings(prevent && any_session_working, Arc<HookStates>), sync_channel 1024. 중간 3(Codex 대기·완료 PC 알림 없음)은 원래 없던 기능이라 이번에 넣지 않고 남은 일로 적는다. 이 판단이 틀렸으면 지적.
2. 새 화면: src/HomeWorkflows.tsx(목록+미리보기, 복제·삭제), src/WorkflowEditor.tsx(세부 설정 접기), src/SetObsidian.tsx(경로 한 줄, 규칙 묶음), src/homeTabs.css. 볼 것: 데이터 유실(저장하지 않은 노트·편집, 다른 항목 삭제), 규칙이 화면에서 사라지는 상태, 접힌 칸의 오류를 못 보는 경우.
결과: 심각도·파일:줄·재현. 표 없이 12줄 이내. 없으면 "높음 0, 중간 0".
