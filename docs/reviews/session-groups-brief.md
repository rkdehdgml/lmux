# 세션 묶음 교차검증 위임문 (읽기 전용: 파일 수정·git 금지)

D:\dev\lmux (Tauri 2 + React/TS + Rust)에서 "사이드바 세션 묶음"과 "WSL tmux 세션당 창 분리"를 구현했다. 아래 변경만 읽고 **높음·중간 문제**를 찾아라. 결과는 `파일:줄 | 심각도(높음/중간) | 문제 | 재현 입력과 잘못되는 결과 | 제안` 한 줄씩. 없으면 "높음·중간 없음". 낮음·취향은 쓰지 마라. 파일은 수정하지 말고 테스트도 실행하지 마라(읽기만).

## 규칙(사용자 결정)
- 묶음은 같은 프로젝트의 세션만, 한 세션은 한 묶음에만, 2~4개. 1개가 되면 해제. 5번째·다른 프로젝트는 거부(저장 안 함, 안내만).
- 묶음 클릭 = 묶인 개수만큼 분할(순서 = 묶음 안 순서), 묶이지 않은 세션 클릭 = 한 칸.
- 묶음 전체 삭제는 안내 후 멤버 모두 삭제, 개별 삭제는 따로. 삭제된 세션은 묶음에서 빠지고 1개 남으면 묶음 해제.
- 끌기 판정: 단독 줄 위=새 묶음, 멤버 줄 위/아래 절반=앞/뒤, 묶음 카드=끝에 추가, 프로젝트 이름 위=묶음에서 빼기. Esc·창 전환·pointercancel이면 취소.
- tmux: 세션마다 tmux 창(`new-window`) 하나, 크기는 `resize-window -t <pane>`.

## 읽을 파일
- Rust: `src-tauri/src/store.rs`(`SessionGroup`, `State::prune_groups`, `set_groups`, `remove_session`, `remove_project`, 열기), `src-tauri/src/lib.rs`(`groups_set`), `src-tauri/src/wsl_tmux.rs`(`split_args`, `resize_pane`, `create_pane`)
- 프런트: `src/groups.ts`(`dropOnto`, `describeDrop`), `src/useSessionDrag.ts`(`hitAt`, 끌기 흐름), `src/Sidebar.tsx`(`itemsOf`, 묶음 카드), `src/App.tsx`(`openGroup`, `deleteGroup`, `openSingle`, onDropSide, mark/dropNote), `src/layout.ts`(`forSessions`, `single`)
- 테스트: `src/groups.test.ts`, `src/useSessionDrag.test.tsx`, `src/SidebarGroups.test.tsx`, store.rs의 groups 테스트

## 특히 볼 것
1. `dropOnto`가 중복 멤버·사라진 묶음·잘못된 프로젝트·입력 변형을 일으키는 경우. 서버(`set_groups`)가 거절할 입력을 프런트가 보낼 수 있는지.
2. 끌기 중 상태 경쟁: 저장(`api.setGroups`) 응답 전에 또 끌기, 응답 후 `openGroup`이 이미 지워진 세션을 여는 경우, 같은 세션 `start` 중복 호출.
3. `deleteGroup` 중간 실패 시 화면·저장 불일치.
4. `prune_groups`가 열기 때 묶음을 잘못 지우거나 남기는 경우(같은 세션이 두 묶음, 5개짜리, 없는 세션).
5. tmux `new-window -t =이름:` 인덱스 충돌·창 개수 많을 때, `resize-window -t %N`이 다른 세션의 pane을 건드릴 수 있는지, 기존(예전 방식으로 만든) 한 창 안 분할 pane이 있는 상태에서 새 코드가 하는 일.
