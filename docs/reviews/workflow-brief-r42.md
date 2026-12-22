# r42 검토 요청: 디자인 B안 1차(상단 한 줄·확인 필요·정보 카드·통합 찾기·덮는 창 결함)
파일 수정 금지, git 명령 금지. 기준 문서: docs/design/orca-uiux-analysis.md 8.1·8.3·8.4·8.6. 시안: docs/mockups/Redesign-B.html.
바뀐 파일: src/App.tsx, UsageBar.tsx, NeedList.tsx, SidebarGrip.tsx, shell.css, SessionPanel.tsx, LayoutBar.tsx, Sidebar.tsx, AttentionList.tsx, HomeView.tsx(focusRun), workflow.ts(workflowTurns), keys.ts, QuickSwitch.tsx, quickItems.ts, quick.css, ChangesPanel.tsx, SettingsPanel.tsx, AccountsPanel.tsx, ClaudeSwitch.tsx, useEsc.ts, overlay.css, src-tauri/capabilities/default.json.
확인할 것(실제로 잘못되는 경우만):
1. 커밋·되돌리기 확인을 취소했는데 실행되거나, 확인 중 프로젝트가 바뀌어 다른 폴더에 실행되는 경우.
2. 덮는 창·홈 뒤의 세션에 키 입력·승인·배치 변경이 가는 경우. Esc가 에이전트로 새는 경우.
3. App.tsx에서 단축키 실행을 exec로 뽑으며 달라진 동작, 통합 찾기에서 오래된 상태로 실행되는 경우.
4. workflowTurns가 확인할 것을 놓치거나 잘못 세는 경우.
5. 사이드바 폭 끌기 뒤 fitGate가 풀리지 않거나 두 번 풀리는 경우.
6. 설정을 저장하지 않고 닫을 때 값이 사라지는 경우.
결과: 심각도(높음/중간/낮음)·파일:줄·재현 순서·근거. 표 없이 25줄 이내. 없으면 "높음 0, 중간 0".
