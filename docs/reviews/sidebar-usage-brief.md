# 교차검증 의뢰: 사이드바 A안·새 기능 3가지, 사용량 머리줄 계정 취합 (2026-12-17)

**읽기 전용이다. 파일을 고치거나 만들지 말고, git 명령(status·diff 포함)도 쓰지 말 것. 토큰·로그인 파일 내용·이메일 주소를 출력하지 말 것.**
변경 내용은 파일을 직접 읽어서 확인한다(git diff 대신).

## 바뀐 것
1. 사용량 머리줄(오른쪽 위): 세션별 계정으로 띄운 Claude 세션(WSL·Windows)의 프로필 계정도 모아 보이고, Claude 계정이 항상 Codex보다 앞(왼쪽)에 온다.
   - `src-tauri/src/account.rs` `all_summaries`(4번째 인자 `profiles`, 끝의 `sort_by_key(|a| a.kind != "claude")`), 시험 `session_profile_logins_are_shown_too_and_claude_comes_before_codex`
   - `src-tauri/src/lib.rs` `account_list`·`profile_accounts`
   - 화면: `src/AccountsPanel.tsx`의 `UsageCluster`/`usagesFor`(백엔드 순서를 그대로 쓰는지)
2. 사이드바 트리 A안: 프로젝트 세로선·가로 가지선을 없애고, 묶음에만 왼쪽 3px 막대 + 옅은 바탕(화면에 띄운 묶음은 보라, 승인 대기는 노랑). `src/styles.css`(`.project-children`, `.sess-group`, `.sess-members` 근처), 시안 `docs/mockups/Sidebar-tree.html`의 A.
3. 새 기능 3가지(`src/Sidebar.tsx`, `src/icons.tsx`, 시험 `src/Sidebar.test.tsx` 끝 3건)
   - 고정 구역: 줄의 핀 단추 → 맨 위 "고정" 구역에 사본(원래 자리에도 남음), localStorage `lmux.pinnedSessions`
   - 안 읽은 완료: 화면에 없는 동안 done이 된 세션에 녹색 점, 화면에 띄우면 지움
   - 정보 카드: 줄에 0.4초 머무르면 뜨는 카드(에이전트·계정·작업 폴더·컨텍스트·지난 시간, 화면에 띄우기·고정 단추)

## 봐 줄 것
- 버그(잘못된 동작, 상태 꼬임, 끌어 놓기·묶음 놓을 자리와의 충돌, 고정 사본의 data-* 속성, 지워진 세션의 고정 id, 타이머 정리, 카드 위치가 화면 밖으로 나가는 경우)
- 사용량: 같은 계정이 중복으로 나오는지, 프로필 폴더가 없을 때, Windows/WSL 이름 규칙(`key_for_account`)과 맞는지, 정렬이 Claude 안의 기존 순서를 깨는지
- 접근성(단추 이름), 테마(밝은·핑크)에서 색

## 결과 형식
항목마다 `[높음|중간|낮음] 파일:줄 — 문제 — 근거 — 제안`. 문제가 없으면 "높음·중간 없음"이라고 쓴다.

## 재검토(2차) — 1차 지적 7건을 고침
1. 최대화: `src/App.tsx`가 `seen={maximized && selected ? [selected] : visible}`을 넘기고, `src/Sidebar.tsx`는 창이 숨겨지면(`document.hidden`, visibilitychange) 보이는 세션을 비운다.
2. 고정 구역 `max-height: 30vh; overflow-y: auto`(`src/styles.css` `.side-pinned`).
3. 사용량: `src-tauri/src/usage.rs` `aggregate_folders`(여러 폴더를 메시지 id로 합치고 `claimed`로 계정 사이 중복 제외), `account.rs` `all_summaries` 끝에서 Claude 계정마다 한 번에 셈(앞 계정 우선). 시험 `a_conversation_copied_into_a_profile_is_counted_once`.
4. 카드: 실제 높이로 아래 넘침 보정(ref), `max-height`·스크롤.
5. 다른 줄로 옮기면 앞 카드를 바로 닫음.
6. 줄 초점(onFocus/onBlur)으로도 열리고 Esc로 닫힘, `role="dialog"`+`aria-label`.
7. ref 갱신을 상태 갱신 함수 밖으로.

같은 규칙(읽기 전용·git 금지·민감정보 출력 금지)으로 고친 부분과 새로 생긴 문제를 봐 주세요. 결과 형식은 같다.

## 재검토(3차) — 2차 지적 처리
1. 최소화: `src/App.tsx` `seen={minimized ? [] : maximized ? (selected ? [selected] : []) : visible}` (`useMinimized` 반영, 4번 빈 칸 최대화도 함께).
2. 로그아웃 계정은 `claimed`에 넣지 않음(`account.rs` 끝, 시험 `a_conversation_copied_into_a_profile_is_counted_once`에 추가).
3. 귀속(프로필 → 기본 계정으로 되돌려 이은 대화): **수정 안 함** — 합계는 맞고 두 번 세지 않으며, 한도 %는 Claude가 준 값이라 영향 없음. 원래 계정을 알려면 복사 때 기록을 새로 남겨야 해 한계로 `docs/decisions.md` D133에 적었다. 이 판단이 받아들일 만한지도 봐 주세요.
5. 키보드: 줄에서 오른쪽 화살표 → 카드 첫 단추, 카드에서 Esc → 카드 닫고 그 줄로 초점(`src/Sidebar.tsx` 사이드바 onKeyDown).

같은 규칙으로 재검토. 결과 형식 같다.
