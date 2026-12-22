# 교차검증 36차 (읽기 전용)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 표 없이 글로 15줄 이내(화면이 잘리지 않게).
A. 35차 수정 확인
- 중간: `src-tauri/src/control/state.rs` `claude_input_is_empty` — `❯`만 있는 줄의 바로 위와 아래가 모두 구분선일 때만 빈 입력창.
- 높음(홈 이동 시 옵시디언 미저장 글 유실): `src/App.tsx` `homeDirty` — 저장하지 않은 글이 있으면 홈을 닫아도 HomeView를 `display:none`으로 남긴다(사이드바 클릭 등 모든 이탈 경로 포함).
B. 새 기능(사용자 요청: 워크플로 단계마다 화면 분할): 묶음·분할 최대 4 → 8.
- `src/layout.ts` MAX_PANES·template(5~8칸은 위아래 두 칸짜리 열, 너비 동일), `src/groups.ts`, `src/workflowLaunch.ts`(모든 세션을 묶음에), `src/LayoutBar.tsx`, `src-tauri/src/{layout,store,workflow}.rs`.
반증할 것: 4를 전제로 남은 곳(모바일 포함), 저장된 배치·묶음 호환, 작은 창에서 5~8칸, 터미널 8개 동시 표시의 문제(WebGL 컨텍스트 등), `check_start`와 화면 묶음 불일치.
답: 해결 여부와 새 높음·중간만(파일:줄, 재현, 권장 수정). 마지막 줄 "높음·중간 개수".
