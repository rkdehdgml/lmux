# 세션 묶음 교차검증 7차 (읽기 전용: 파일 수정·git·테스트 실행 금지)

새로 넣은 4가지만 본다. 높음·중간 문제만 `파일:줄 | 심각도 | 문제 | 재현 | 제안` 한 줄씩. 없으면 "높음·중간 없음". 낮음·취향 금지.

1. 끄는 동안 커서를 따라다니는 이름표: `src/useSessionDrag.ts`(`DragState.x/y`), `src/App.tsx`의 `.drag-ghost`, `src/styles.css`.
2. 세션 이름 밑 종류 표시: `src/Sidebar.tsx`의 `kindLabel`, `.sess-kind`. 아래 줄(`sess-sub`)에서 셸 이름을 빼고 위치(왼쪽·오른쪽·숨김)만 남김.
3. 묶음 이름 바꾸기: `src/Sidebar.tsx`(연필 버튼, `NameInput`), `src/App.tsx`의 `renameGroup`(`dropQueue`에 서서 `api.setGroups`, 응답은 `setState`). 백엔드 검증은 기존 `set_groups`.
4. 같은 묶음 안의 에이전트 우선 해석: `src-tauri/src/control/app_api.rs`의 `resolve`(호출한 세션이 묶음에 있고 같은 묶음에 같은 종류가 실행 중이면 그 안에서만 고름), `SessionRow.group`, `src-tauri/src/control/host.rs`. 묶음 안에 같은 종류가 둘이면 여전히 409와 묶음 안 후보만. 확인할 점: 호출자가 없거나(WSL) 묶음이 없을 때 기존 동작과 같은지, 다른 묶음·다른 프로젝트의 에이전트로 잘못 보내지는 경로가 없는지, `send`·`screen`·`wait`·`spawn` 모두 같은 `resolve`를 거치는지.
