# 3차 교차검증 요청 (읽기 전용)

수정 금지: 파일을 만들거나 고치거나 지우지 마세요. git은 status·diff·log만. 결과는 화면에만 출력하세요.

## 범위 (미커밋 변경 전체, `git diff HEAD` 와 새 파일)
2차 검증 지적(`docs/reviews/resume-worktree.md` 2차 표)의 수정이 맞는지, 그 수정이 새 문제를 만들지 않았는지 봅니다.
1. `src-tauri/src/session_worktree.rs` — `remove_if_clean` 강화(소유 폴더·HEAD 브랜치·무시된 파일 확인). 안전 조건 우회, Windows 경로 비교(대소문자·슬래시·`\?\` 접두) 문제.
2. `src-tauri/src/workspace.rs` — `begin_session` / `finish_session` / `create_session` / `worktree_cleanup` / `WorktreeCleanup`. 롤백 누락, 첫 지시(prompts) 누수.
3. `src-tauri/src/lib.rs` — `project_add` 롤백, `project_remove`·`session_delete`(정리 정보를 먼저 얻고 기록 삭제 뒤 잠금 밖에서 정리), `session_create`(git을 잠금 밖에서). 잠금 순서, begin~finish 사이에 세션·프로젝트가 지워지는 경합.
4. `src-tauri/src/store.rs` — `worktree_allowed`(저장소 최상위 폴더 조건: `.git` 존재), `set_project_worktree`.
5. `src-tauri/src/control/app_api.rs`·`state.rs` — `lmuxctl send`의 Enter 직전 확인 재시도 루프(`INTACT_TRIES`)와 `[Pasted Content N chars]` 인정. 승인 질문 앞에서 Enter가 나가는 경우가 생기지 않는지.
6. `src/ChangesPanel.tsx` — 작업 폴더 전환 시 요청 번호(`loadSeq`)·선택 초기화·커밋 비활성화.
7. `src-tauri/src/codex_resume.rs`, `lib.rs`의 `watch_codex_conversation` — 1차 수정 재확인.

## 이미 알고 있는 한계(지적 불필요)
무시된 파일(node_modules 등)이 있으면 worktree 폴더가 남음(안전 우선), WSL 셸은 worktree 세션 거절, 하위 폴더 프로젝트는 worktree 불가, 후보가 둘이면 Codex 대화 ID를 저장하지 않음, `--settings` 경로 인용(이번 변경 전부터).

## 출력 형식
항목마다 `[높음|중간|낮음] 제목 / 근거(파일:줄) / 실패 시나리오 / 제안`. 높음·중간이 없으면 "높음·중간 없음"이라고 쓰세요.
