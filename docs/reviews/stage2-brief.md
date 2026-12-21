# 2단계 교차검증 요청 (2026-12-17)

**규칙: 파일을 수정하지 말 것(읽기 전용). git 명령 금지(status·diff 읽기도 하지 말고 파일을 직접 읽을 것). 토큰·로그인 파일 내용·이메일을 출력하지 말 것.**

Lmux(D:\dev\lmux, Tauri 2 + React/TS + Rust)의 아래 변경을 독립적으로 검토하고, 버그·회귀·보안·데이터 손실 위험을 찾아 주세요. 반증을 시도하고(이 변경이 틀릴 수 있는 입력·상태), 근거는 `파일:줄`로 적어 주세요.

## 변경 1. WSL 세션도 worktree 방식 (docs/decisions.md D128)
- `src-tauri/src/session_worktree.rs`: `git_for`(WSL이면 `wsl.exe -d <배포판> --cd <폴더> -- git`), `relative_dir`, `add(project, id, shell)`, `share_with_windows`(.git 파일 상대 경로로 바꾸기 + `worktree lock`), `remove_if_clean(project, dir, id, shell)`(WSL이면 unlock → remove → 실패 시 다시 lock). 새 시험 2개(WSL 왕복).
- `src-tauri/src/workspace.rs`: WSL 거절 제거(`begin_session`), `WorktreeCleanup.shell`, `finish_session`의 정리 스레드가 shell을 넘김. 시험 `a_wsl_shell_that_cannot_run_git_leaves_nothing_behind`.
- 호출부: `src-tauri/src/lib.rs`(session_create), `src-tauri/src/control/host.rs`(lmuxctl spawn).
- 실측 근거: Windows git(core.autocrlf=true)이 만든 worktree는 CRLF라 WSL git이 전부 바뀐 것으로 봄. WSL git이 만든 것은 .git 절대 경로(/mnt/..)라 Windows git이 못 엶 → 상대 경로로 바꾸면 양쪽 모두 깨끗. Windows `worktree prune`은 WSL 경로 기록을 지우므로 lock.
- 확인할 점: 되돌리기(rollback) 경로, 경로 인용(공백·한글·UNC `\\wsl.localhost\..`), wsl.exe 오류 처리, 잠금 해제 후 삭제 실패 시 상태, Windows 세션 동작 회귀 여부, 다른 곳(변경 사항 창 `src-tauri/src/changes.rs`, `src/ChangesPanel.tsx`)이 이 worktree를 잘못 다루는지.

## 변경 2. 새 세션 창에서 묶음 지정 (D129)
- `src/NewSession.tsx`: "묶음" 선택, `onCreated(created, hit?)`.
- `src/App.tsx`: 사이드바 드롭 처리를 `groupDrop(session, hit, failPrefix)` 함수로 꺼내 새 세션 생성 뒤에도 사용.
- 시험: `src/NewSessionGroup.test.tsx`.
- 확인할 점: 생성 직후 stateRef가 새 세션을 포함하는지(경합), 묶음이 가득 찬 경우, 다른 프로젝트로 바꿨을 때 선택 초기화, inPane 경로.

## 변경 3. 사이드바 트리 모양 (D130)
- `src/Sidebar.tsx`(AgentMark·shellLabel·twistie·SplitIcon), `src/icons.tsx`, `src/styles.css`(묶음·트리·에이전트 표시 부분).
- 확인할 점: 접근성(aria·화면 읽기 글), 상태 점 클래스가 그대로 쓰이는지(테스트 `.project-toggle .dot`), 라이트·핑크 테마에서 깨지는 선택자, 끌어놓기 표시(drop-join 등)와의 충돌.

## 변경 4. 기타
- 버전 0.2.2: `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`(tauri.conf.json은 package.json을 참조).
- 설치기 훅 제거(D127): `src-tauri/tauri.conf.json`에서 resources·installerHooks 제거, `src-tauri/installer/hooks.nsh` 삭제. 남은 참조가 있는지.

## 검증 결과(Claude 쪽)
cargo test --lib 562 통과, lmuxctl 24, clippy 0, tsc 0, vitest 254. e2e `scripts/e2e/wsl-worktree.sh` 14/14 통과(격리 앱).

## 결과 형식
항목마다: 심각도(높음/중간/낮음) · `파일:줄` · 문제 · 재현 조건 · 제안. 문제가 없으면 "높음·중간·낮음 0건"과 확인한 범위를 적어 주세요.

## 재검토 요청(1차 지적 8건 반영)
1. 중간1: 삭제 순서 — `workspace::close_then_clean`(pane을 먼저 `run_checked`로 닫고, 모두 닫혔을 때만 작업 폴더 정리). lib.rs project_remove·session_delete, control/host.rs spawn 실패 경로. `TmuxCleanup::run` 제거.
2. 중간2: `session_worktree::add` 되돌리기 실패 시 오류에 "만들다 만 폴더가 남았어요: <경로>"를 붙임. 재잠금 실패는 지우지 않고 남김(주석). 강제 삭제는 방금 꺼낸 폴더라 유지(사용자 작업 없음).
3. 중간3: WSL이면 `<프로젝트>/.git`이 폴더가 아닐 때 만들기 전에 거절.
4. 중간4: `git_for`가 `shell::wsl_path`로 변환·배포판 불일치 거절(`Result<Command,String>`).
5. 낮음5: 프로젝트 바꾸면 `setBundle("")`.
6. 낮음6·7: `groupDrop(session, hit, fromNew)` — 새 세션 경로는 바뀔 것 없음도 안내, 초점은 새 세션.
7. 낮음8: 라이트·핑크 테마 Claude 표시 #a8461f.
시험: cargo test --lib 563, lmuxctl 24, clippy 0, tsc 0, vitest 255(SetSkills 1건이 한 번 실패했으나 5회 재실행 재현 안 됨, 이 변경과 무관한 파일).
반영이 맞는지, 새 결함이 생기지 않았는지 같은 형식으로 답해 주세요. 마지막 줄 "검토 끝".

## 재검토 2차(2차 지적 중간 2건 반영)
1. 시작 중 삭제: `lib.rs` `session_delete`는 세션 시작 잠금(`start_lock_for`)을, `project_remove`는 그 프로젝트 모든 세션의 시작 잠금(id 정렬)을 쥔 뒤 정리 정보를 모은다. 잠금 순서는 `start_session`과 같다(시작 잠금 → 작업 공간 잠금).
2. `session_worktree::add` 되돌리기에서 `--force` 제거(훅이 만든 파일이 있으면 git이 거절 → 폴더 남기고 경로 안내). `remove_if_clean` 재잠금 실패는 `eprintln!` 기록(정리 스레드라 화면 없음, 폴더·파일은 지우지 않음).
시험: cargo test --lib 563, lmuxctl 24, clippy 0, tsc 0, vitest 255.
반영 여부와 새 결함(특히 잠금 교착 가능성)을 같은 형식으로 답해 주세요. 마지막 줄 "검토 끝".

## 재검토 3차(3차 지적 3건 반영)
1. `project_remove`: 시작 잠금을 쥐고 작업 공간 잠금을 다시 얻은 뒤 대상 ID 목록을 다시 구해, 달라졌으면 잠금을 모두 풀고 새 목록으로 되풀이(`loop`).
2. `session_worktree::add` 되돌리기: `remove_if_clean`(세션 브랜치 확인 + `status --porcelain --ignored` 비었을 때만 삭제)을 그대로 쓴다. 남으면 경로 안내.
3. `ids.dedup()` 추가.
시험: cargo test --lib 563, lmuxctl 24, clippy 0.
반영 여부와 새 결함을 같은 형식으로 답해 주세요. 마지막 줄 "검토 끝".

## 재검토 4차(4차 지적 중간 1건 반영)
`remove_if_clean`: `lock_reason(project, dir)`로 `<프로젝트>/.git/worktrees/<이름>/locked`를 읽어 사유가 `LOCK_REASON`일 때만 unlock하고 실패 시 재잠금한다. 잠김 없음이면 unlock하지 않고, 남의 잠금(사유가 다르거나 관리 정보를 못 읽음)이면 아무것도 지우지 않고 false. 생성 되돌리기도 같은 함수를 쓰므로 남의 잠금은 풀지 않는다. 시험 `lock_reason_reads_the_admin_lock_and_treats_unknown_as_foreign` 추가. cargo test --lib 564, clippy 0.
같은 형식으로 답해 주세요. 마지막 줄 "검토 끝".
