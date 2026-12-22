# 제목 표시줄 합치기 1차 교차검증 (읽기 전용)
파일 수정·git 변경 명령·빌드·시험 실행 금지. 답은 한국어.
기준 설계: `docs/handoff.md` "노트북에서 먼저 할 일" 1~7번.
대상: `src/WindowButtons.tsx`, `src/WindowButtons.test.tsx`, `src/App.tsx`(titlebar 두 곳), `src/shell.css` 앞부분과 덮는 창 규칙, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`.
볼 것:
1. 덮는 창(설정·계정·변경 사항)이 열린 동안 창 단추와 끌기가 되는가. header가 inert일 때의 이벤트 대상.
2. 상태를 읽기 전/읽기 실패 화면에서 창을 옮기고 닫을 수 있는가.
3. CSS 우선순위(shell.css는 styles.css 뒤에 읽힘), 900px 폭에서 넘침, 덮는 창과 `.settings-panel` 높이, `<dialog>`의 위치, 라이트·핑크 대비.
4. Tauri 2 권한 누락, 닫기→트레이 숨김 흐름, 최대화 상태 추적(구독 해제 포함), 터미널 초점.
5. 창 위쪽 가장자리 크기 조절과 끌기 영역의 충돌(tauri-runtime-wry의 undecorated resizing).
결과: 심각도(높음/중간/낮음)·파일:줄·재현·제안. 없으면 "높음 0, 중간 0".
