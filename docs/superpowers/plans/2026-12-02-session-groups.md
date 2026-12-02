# 세션 묶음 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (인라인, Codex 오른쪽 패널과 병렬 검토). Steps use checkbox (`- [ ]`) syntax.

**Goal:** 같은 프로젝트의 세션을 사이드바에서 끌어다 최대 4개까지 묶고, 묶음을 누르면 묶인 개수만큼 분할 화면이 순서대로 열린다.

**Architecture:** 묶음(`groups`)은 백엔드 `State`에 저장하고(검증·정리는 Rust), 묶는 규칙은 프런트의 순수 함수 `groups.ts`가 계산해 `groups_set` 한 명령으로 통째로 저장한다. 끌기는 기존 `useSessionDrag`(포인터 이벤트)를 확장해 패널 대상과 사이드바 대상을 함께 찾는다. 묶음 클릭은 기존 `preset`과 같은 템플릿으로 분할을 만든다.

**Tech Stack:** Rust(store.rs, lib.rs), React/TS, vitest + Testing Library(jsdom), 실제 앱 e2e(agent-browser, 테스트 전용 앱 ID).

**Spec:** `docs/mockups/session-groups.dc.html`(동작 시안) + 사용자 결정(아래 Global Constraints) + 결정 기록 `docs/decisions.md` D78(Task 5에서 추가).

## Global Constraints
- 묶음은 같은 프로젝트의 세션만, 한 세션은 한 묶음에만, 묶음은 2~4개(`MAX_PANES = 4`와 같다). 1개가 되면 묶음을 해제한다.
- 문구(그대로): "최대 4개까지 세션을 묶을 수 있고 4개까지 분할이 가능합니다." / 묶음 전체 삭제 안내 "묶여져 있는 세션 모두 삭제됩니다." / 거부 "다른 프로젝트의 세션과는 묶을 수 없어요".
- 묶이지 않은 세션을 누르면 단일 화면, 묶음을 누르면 묶인 개수(1~4)만큼 분할. 분할 순서 = 묶음 안 순서.
- 사이드바 순서는 `state.sessions` 순서다. 묶음 카드는 첫 번째 멤버 위치에 나온다(세션 단독 순서 바꾸기는 만들지 않는다).
- 끌기 중에도 마우스 커서는 손바닥(`grab`·`pointer`)이 아니라 기본 화살표(`cursor: default`). 아이콘·색은 기존 `icons.tsx`·`styles.css` 변수를 쓴다(시안의 이모지·색은 예시).
- 모든 셸(WSL·PowerShell·CMD)에 같은 규칙. 새 Tauri 명령은 `lib.rs` 핸들러·`build.rs` COMMANDS·`capabilities/default.json` 세 곳 모두.
- **git 명령 금지**: 사용자가 요청 작업이 모두 끝난 뒤 커밋·푸시한다고 했다. 그래서 이 계획에는 커밋 단계가 없다. 설치 파일 빌드·바탕화면 교체는 마지막에 사용자 지시 후.
- 저장·불러오기(`savedLayouts`)는 이번에 건드리지 않는다(묶음이 안정된 뒤 숨김 여부를 사용자와 정한다).

## Review Focus
1. 묶음 멤버 세션을 삭제하면 묶음에서 빠지고 1개 남으면 해제 — Task 1, 3 (`prune_groups`, 세션 삭제 경로).
2. 저장된 `groups`에 없는 세션·다른 프로젝트 세션이 섞여 있어도(손상·옛 파일) 앱이 열린다 — Task 1.
3. 4개 묶음에 5번째를 놓거나 다른 프로젝트에 놓기: 저장하지 않고 안내만 — Task 2, 4.
4. 끌다가 Esc·창 전환·놓기 알림 유실: 아무것도 바뀌지 않고 커서·표시가 원래대로 — Task 4.
5. 자기 자신 위·같은 묶음 안에서 놓기: 변화 없음 또는 순서만 변경, 중복 멤버 없음 — Task 2.

---

### Task 1: 백엔드 묶음 저장·검증

**Files:**
- Modify: `src-tauri/src/store.rs` (State, remove_session, remove_project, load 정리, 테스트)
- Modify: `src-tauri/src/lib.rs` (명령 `groups_set`, 핸들러 등록), `src-tauri/build.rs` (COMMANDS), `src-tauri/capabilities/default.json`

**Interfaces:**
- Produces: `pub struct SessionGroup { id: String, project_id: String, name: String, members: Vec<String> }`(camelCase, `Clone, Debug, Serialize, Deserialize`), `State.groups: Vec<SessionGroup>`(`#[serde(default)]`), `Store::set_groups(&mut self, groups: Vec<SessionGroup>) -> Result<(), String>`, `fn prune_groups(state: &mut State)`, Tauri 명령 `groups_set(groups) -> StoredState`.

- [ ] **Step 1: 실패하는 테스트** (`store.rs` tests): `set_groups` 거부 — 멤버 1개·5개, 없는 세션, 다른 프로젝트 세션, 두 묶음에 같은 세션, 중복 id, 이름 빈 값·61자; 허용 — 2개·4개. `remove_session`이 마지막 둘 중 하나를 지우면 묶음이 사라지고 3→2는 유지. `remove_project`가 그 프로젝트 묶음을 지움. 옛 JSON(`groups` 없음) 읽기, `groups`에 없는 세션이 든 JSON을 열면 정리됨. 저장 실패 시 메모리 롤백(`a_failed_save_leaves_memory_unchanged` 방식).
- [ ] **Step 2:** `cargo test groups` 실행 → 컴파일 오류/실패 확인(`env -u LMUX_SESSION_ID -u LMUX_CLI`).
- [ ] **Step 3:** 위 시그니처로 구현. 검증 순서는 테스트 목록 순서와 같고 오류 문구는 한국어("묶음은 2~4개 세션이어야 해요" 등). `prune_groups`는 존재하지 않는 멤버를 빼고 2개 미만이면 묶음을 지우며, `remove_session`·`remove_project`·열기(line ~356·398의 정리 구간)에서 호출. 명령 `groups_set`은 `project_rename`과 같은 꼴(`lock`, `set_groups`, `state().clone()`), 세 곳에 등록(`command_permission_tests`가 누락을 잡는다).
- [ ] **Step 4:** `cargo test` 전체 통과(기준: 371 + 새 테스트, 실패 0).

### Task 2: 묶는 규칙(순수 함수)과 분할 만들기

**Files:**
- Create: `src/groups.ts`, `src/groups.test.ts`
- Modify: `src/layout.ts` (+ `src/layout.test.ts`), `src/api.ts`

**Interfaces:**
- Produces (api.ts): `type SessionGroup = { id: string; projectId: string; name: string; members: string[] }`, `StoredState.groups?: SessionGroup[]`, `api.setGroups(groups: SessionGroup[]) => invoke<StoredState>("groups_set", { groups })`.
- Produces (layout.ts): `forSessions(sessions: string[]): View`(1~4개, `template(n)`을 순서대로 채우고 `focus: 0`), `single(session: string): View`.
- Produces (groups.ts): `export const MAX_GROUP = 4`, `export const FULL_MESSAGE`, `export const CROSS_MESSAGE`, `type Hit = {kind:"session";id:string} | {kind:"member";group:string;id:string;after:boolean} | {kind:"group";group:string} | {kind:"free";project:string}`, `type Outcome = {groups: SessionGroup[]; focus?: {group:string; session:string}} | {error:string} | null`, `dropOnto(groups, sessions: SessionRecord[], dragged: string, hit: Hit, newId: () => string): Outcome`, `groupOf(groups, session): SessionGroup | undefined`, `describeDrop(...)`(끄는 동안 보여 줄 문구 `string | null`, 같은 입력이면 `dropOnto`와 같은 판단).

- [ ] **Step 1: 실패하는 테스트** `groups.test.ts`: (a) 단독 세션 → 단독 세션 위: 새 묶음 `[대상, 끌린 것]`; (b) 같은 위치/자기 자신: `null`; (c) 다른 프로젝트: `{error: CROSS_MESSAGE}`; (d) 묶음 카드에 추가: 끝에 붙음; 이미 4개면 `{error: FULL_MESSAGE}`이고 입력 불변; (e) 멤버 앞/뒤에 놓기: 묶음 안 순서만 바뀌고 길이 불변(중복 없음); 다른 묶음의 멤버가 끌려 들어오면 원래 묶음에서 빠지고 2→1이면 해제; (f) 묶음 밖 `free`: 멤버가 빠져나옴, 2개 묶음이면 해제; 이미 묶음 밖이면 `null`; (g) 묶음 멤버를 단독 세션 위에 놓으면 새 묶음(원래 묶음은 규칙대로 정리). `layout.test.ts`: `forSessions(["a","b","c"])`의 `leaves`가 `["a","b","c"]`이고 `presetOf`가 3, 1·2·4개도 같음; `single("a")`는 pane 하나·focus 0.
- [ ] **Step 2:** `npx vitest run src/groups.test.ts src/layout.test.ts` → 실패 확인.
- [ ] **Step 3:** 구현. `dropOnto`는 입력을 바꾸지 않고(불변) 새 배열을 반환, 프로젝트 검사는 `sessions`로 `projectId` 비교, 새 묶음 이름은 `묶음 ${번호}`(기존 이름과 겹치지 않는 가장 작은 번호). `forSessions`는 기존 `template`·`fill`을 재사용.
- [ ] **Step 4:** 위 vitest 통과 + `npx tsc --noEmit` 통과.

### Task 3: 사이드바에 묶음 표시·클릭·삭제

**Files:**
- Modify: `src/Sidebar.tsx`, `src/styles.css`, `src/App.tsx`(클릭·삭제 연결만), `src/icons.tsx`(필요 시 손잡이 아이콘)
- Test: `src/Sidebar.test.tsx`

**Interfaces:**
- Consumes: `SessionGroup`, `groupOf` (Task 2), `forSessions`·`single` (layout.ts).
- Produces: Sidebar props 추가 `onSelectGroup(group: SessionGroup, focus?: string): void`, `onDeleteGroup(group: SessionGroup): void`. 요소 표식(끌기 대상 판별용, Task 4가 사용): 세션 줄 `data-sess="<id>"`, 묶음 카드 `data-group="<gid>"`, 묶음 안 줄 `data-member="<id>" data-group="<gid>"`, 프로젝트의 세션 목록 영역 `data-free="<projectId>"`.

- [ ] **Step 1: 실패하는 테스트**: 묶음이 있으면 프로젝트 안에서 카드 하나에 멤버가 순서대로 한 줄씩(순번 1..n)·`N분할` 표시, 멤버는 바깥에 중복 표시되지 않음, 묶음 카드는 첫 멤버 위치; 묶음 헤더 클릭 → `onSelectGroup(group)`, 멤버 줄 클릭 → `onSelectGroup(group, id)`, 묶이지 않은 줄 클릭 → `onSelect`; 묶음 삭제 단추 → 확인 문구 "묶여져 있는 세션 모두 삭제됩니다."가 나오고 확인해야 `onDeleteGroup`; 멤버 개별 삭제는 기존 `onDeleteSession`; 사이드바 하단에 "최대 4개까지 세션을 묶을 수 있고 4개까지 분할이 가능합니다." 문구; 모든 표식 속성이 있다.
- [ ] **Step 2:** `npx vitest run src/Sidebar.test.tsx` → 실패 확인.
- [ ] **Step 3:** 구현. 세션 줄 마크업은 기존 `sess-wrap`/`sess`를 재사용해 묶음 안에서는 같은 줄 모양(`.sess-in-group`)으로 쌓고, 카드는 `.sess-group`(약한 테두리·배경, 기존 선택 줄과 어울리게). `cursor`는 모두 `default`(끌 수 있는 요소의 `grab` 금지). 묶음 삭제 확인은 기존 `Dialog` 컴포넌트를 쓴다. App의 클릭 연결: 묶음 → `setView(forSessions(members))` 후 `focus`를 지정한 멤버 위치로, 단독 세션 → `setView(single(id))`; 숨김 세션은 기존 `open`처럼 아직 안 켜졌으면 시작되게 한다(기존 `open(id)`의 시작 로직 재사용, 읽어서 확인). 묶음 삭제는 멤버를 기존 세션 삭제 경로(워크트리·pane 정리 포함)로 차례로 지운다.
- [ ] **Step 4:** vitest 전체 + tsc 통과.

### Task 4: 끌어서 묶기(정확도의 핵심)

**Files:**
- Modify: `src/useSessionDrag.ts`, `src/App.tsx`, `src/Sidebar.tsx`(끌기 표시), `src/styles.css`
- Test: `src/useSessionDrag.test.tsx`(신규)

**Interfaces:**
- Consumes: `dropOnto`, `describeDrop`, `Hit` (Task 2), 표식 속성(Task 3).
- Produces: `DropTarget`을 `{kind:"pane";pane:number;zone:Zone} | {kind:"group";hit:Hit}`로 확장(기존 호출부 갱신), `hitAt(x:number, y:number): Hit | undefined`(DOM에서 표식을 읽는 얇은 함수, `useSessionDrag.ts`에 export).

- [ ] **Step 1: 실패하는 테스트** (jsdom, `document.elementFromPoint`와 `getBoundingClientRect`를 가짜로): 임계값(6px) 미만 이동은 클릭으로 끝남; 세션 줄 위 놓기 → `{kind:"session"}`, 묶음 안 줄의 위쪽 절반/아래쪽 절반 → `after` false/true, 묶음 헤더·카드 여백 → `{kind:"group"}`, `data-free` 영역 → `{kind:"free"}`, 패널 위 → 기존 `pane` 동작 그대로; 끄는 동안 `body.dragging` 클래스, Esc·`pointercancel`·`blur`·`buttons===0`이면 취소되고 `onDrop` 미호출; 끝난 뒤 클릭이 삼켜짐; 거부(`error`)면 상태 불변이고 안내 문구가 한 번 나옴.
- [ ] **Step 2:** `npx vitest run src/useSessionDrag.test.tsx` → 실패 확인.
- [ ] **Step 3:** 구현. 대상 판정 우선순위: 패널(기존) → 멤버 줄 → 묶음 카드 → 세션 줄 → `data-free`. App의 `onDrop`은 `kind:"group"`이면 `dropOnto` 결과를 `api.setGroups`로 저장하고(`setState`), `error`면 `setNotice`, 성공하면 묶음을 연다(`forSessions`). 끄는 동안 대상 줄에 `.drop-merge`/`.drop-before`/`.drop-after`/`.drop-join`/`.drop-bad` 클래스를 입혀 어디에 놓일지 보여 주고, 하단 한 줄에 `describeDrop` 문구를 보인다. 끄는 동안 `body.dragging, body.dragging * { cursor: default !important }`(이미 있는 `.dragging` 규칙과 합친다).
- [ ] **Step 4:** vitest 전체 + tsc 통과.

### Task 5: 실제 앱 끌기 테스트, 교차검증, 문서

**Files:**
- Create: `scripts/e2e/groups.sh`(참고: `rename.sh`·`resume.sh`)
- Modify: `docs/decisions.md`(D78), `docs/handoff.md`, `docs/reviews/session-groups.md`(Codex 차수별 결과)

- [ ] **Step 1:** 테스트 전용 앱 ID로 따로 빌드(`CARGO_TARGET_DIR=<임시> npx tauri build --no-bundle --config '{"identifier":"io.github.lmux.e2etest"}'`)해 `agent-browser`(별도 세션·헤드리스, 사용자 창 포커스 이동 금지)로 CDP에 붙어 `scripts/e2e/groups.sh`가 확인: 묶기·4개 거부·다른 프로젝트 거부·묶음 안 순서 바꾸기→분할 순서 반영·묶음에서 빼기·묶음 전체 삭제 문구·개별 삭제·Lmux 재시작 뒤 묶음 유지·클릭 영역(줄의 가장자리 4곳과 가운데)·끌기 중 커서가 `default`. 끌기는 `Input.dispatchMouseEvent`로 실제 포인터 이동을 보낸다. Expected: 모든 항목 통과(출력에 실패 0).
- [ ] **Step 2:** 화면 확인: 위 스크립트 중간에 스크린샷을 찍어 시안과 구조를 비교(묶음 카드·세로 줄·표시선), 거슬리는 점은 고친다.
- [ ] **Step 3:** Codex(오른쪽 패널, 읽기 전용)에 변경 파일과 규칙을 보내 높음·중간 0이 될 때까지 반복(`docs/reviews/session-groups.md`). 위임문은 `docs/reviews/*-brief.md` 형식을 따른다.
- [ ] **Step 4:** `cargo test`, `npx vitest run`, `npx tsc --noEmit` 최종 통과 확인. 결정 D78(규칙·이유·`savedLayouts` 유지)과 handoff 갱신.
