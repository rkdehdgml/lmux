# 워크플로 구현 계약 (백엔드·프런트 공통, 2026-12-21)

설계: `docs/superpowers/specs/2026-12-18-workflow-home-design.md` (2판), 결정 D137, 시안 `docs/mockups/Workflow-proto.html`(화면·문구·동작의 기준).
Tauri 명령 인자는 Rust snake_case ↔ JS camelCase(기존 방식). 모든 JSON은 camelCase.

## 데이터
```
Workflow { id:string, name:string(≤60), env:"WSL"|"Windows", maxRounds:number(1..10, 기본3),
  nodes:Node[](1..30), edges:Edge[] }
Node { id:string(안정 id), title:string(≤40), agent:"claude"|"codex"|"user", model:string("" =기본),
  account:string("" =기본), skills:string[], readonly:bool(codex만 true 가능), prompt:string(≤2000), x:number, y:number }
Edge { from:string, to:string, loop:bool }   // loop=true는 뒤→앞(from에서 to로 forward 경로 to→…→from 존재)
```
- 번호(`no`)는 nodes 배열 순서+1. 노드 삭제·순서 변경 시 번호가 바뀐다(시안과 동일).
- 검증(저장 시 Rust가 최종): id 유일, 간선 양끝 존재, 자기연결·중복 금지, **loop=false 간선만으로 순환 없음**, loop=true는 to가 from의 forward 조상일 때만, user 노드는 model/account/skills 비어 있고 readonly=false, claude 노드 readonly=true 거절(적용 불가), name 비어 있으면 거절.
- 세션 조합 = distinct (agent, model, account) of non-user nodes. 조합 0개 거절(시작 시), 1개=단독 세션(묶음 없음), 2~4개=묶음, 5개 이상 시작 거절.

```
Run { key:string("g:<groupId>"|"s:<sessionId>"), workflowId:string, workflow:Workflow(시작 시 복사본),
  projectId:string, nodeState:{[nodeId]:"run"|"ask"|"done"}, round:number(시작 1), hold:bool,
  lastReportAt:number(ms), startedAt:number(ms), lessonsOn:bool, sessions:string[] }
```
- 저장: 앱 데이터 폴더 `workflows.json`, `runs.json`(원자적 쓰기 tmp→rename). **묶음 저장소(state.json)에는 넣지 않는다.** 프로젝트 폴더에는 아무것도 쓰지 않는다.
- 상태 전이(순수 함수 `apply_step(run, no, done)`, 단위 테스트 필수) — 시안 `step` 동작과 동일:
  - no가 1..=nodes 밖이면 오류. done=true: nodeState[id]="done"(사용자 노드 완료면 hold=false). done=false(시작): 이미 done이고 그 노드로 들어오는 loop 간선이 있으면 → round>=maxRounds면 hold=true로 하고 **상태 변경 없이** 거절 응답("N회차까지 반복…"), 아니면 그 노드와 forward 후손의 상태를 지우고 round+1. 그 외 시작은 user면 "ask" 아니면 "run". 매 호출 lastReportAt 갱신(거절 제외).
  - 응답에 `missing`: 시작/완료한 노드의 forward 선행 중 done이 아닌 노드 번호들(순서 불일치, 막지 않음), `complete`: 모든 노드 done.
- run_start: 시작 노드(forward 선행 없는 노드들)를 "run"(user면 "ask")으로, round=1, lastReportAt=now.

## Tauri 명령
- `workflow_list() -> Workflow[]`, `workflow_save(workflow) -> Workflow[]`(없으면 추가·있으면 교체, 검증 실패 시 이유 문자열), `workflow_delete(id) -> Workflow[]`(진행 중 Run은 스냅샷이라 영향 없음)
- `run_list() -> Run[]`(없어진 묶음·세션의 Run은 정리), `run_start(key, workflowId, projectId, sessions, lessonsOn) -> Run`, `run_remove(key)`
- 변경 시 이벤트 `lmux-runs`(payload 없음) emit. 프런트는 홈이 열려 있을 때만 구독.
- `session_create`에 선택 인자 추가: `model: Option<String>`, `readonly: Option<bool>` (둘 다 없으면 기존 동작 그대로). Claude: `--model <m>`; Codex: `-m <m>`, readonly면 `-s read-only`. 모델 문자열은 `[A-Za-z0-9._:/-]{1,60}`만 허용(셸 주입 방지), 아니면 거절. Claude에 readonly=true면 거절. `SessionRecord`에 `model`, `readonly` 저장(옛 파일 호환 `#[serde(default)]`).
- 시작 지시: 기존 `prompt`(첫 지시) 인자로 워크플로 요약 + (lessonsOn이면) 승인된 규칙 + `lmuxctl step` 사용법을 전달(프런트가 `workflow_brief(key_or_draft…)` 대신 `run_brief(key) -> string` 호출로 받는다. 길이는 기존 MAX_PROMPT 이하로 자른다).
  - `run_brief(key) -> string`: 한국어 한 덩어리(줄바꿈 포함 가능, 셸 전달 시 기존 flatten이 처리). 내용: 워크플로 이름·환경, 단계 목록(번호 제목 담당 선행), "단계를 시작할 때 `lmuxctl step <번호>`, 끝내면 `lmuxctl step <번호> done`", 되돌림 안내, 승인된 규칙(lessonsOn일 때 `lessons_active` 결과).

## 옵시디언 명령 (제한된 읽기만)
- `vault_get() -> { root: string|null, installed: bool }`(installed: Windows 설치 흔적 `%LOCALAPPDATA%\Obsidian\Obsidian.exe` 존재), `vault_set_root(path) -> {root}`(존재하는 폴더여야 함, 정규화해 저장, 설정은 앱 데이터 `vault.json`)
- `vault_list(dir: string) -> {name, rel, isDir}[]`: dir은 루트 기준 상대("" = 루트). `.`로 시작하는 항목·`.obsidian` 제외, 폴더와 `.md`만, 항목 500개·깊이 8 제한.
- `vault_read(rel) -> { rel, props:{[k]:string}, body:string }`: front matter(`---` YAML 간단 키: 값 / 목록은 `,`로 이은 문자열)와 본문 분리. 256KB 초과·비UTF-8 거절.
- `vault_resolve_link(fromRel, link) -> string|null`: 위키링크를 노트 이름(파일명 stem, `|별칭`·`#제목` 제거)으로 루트 안에서 찾아 상대 경로 반환. 절대 경로·`..` 포함 링크는 null.
- **경로 안전(필수, 테스트)**: rel은 상대 경로만. `..`·절대 경로·드라이브·UNC·`\\?\`·NUL 거절. 해석한 실제 경로(canonicalize, Windows 정션·심볼릭 링크 따라감)가 루트 canonical 안인지 **다시 검사**, 아니면 거절. 프런트가 임의 절대 경로를 넘겨 읽는 명령은 만들지 않는다.
- 실수 규칙: `lessons_list(project) -> Lesson[]` — `<root>/AI작업법/실수기록/**/*.md` 중 front matter에 `하지 말 것`이 있는 노트만(목차 노트 제외). `Lesson { id(rel), title, scope("프로젝트"|"전체"), project, when, dont, instead, status("초안"|"확인됨"), recur:number, hash(내용 SHA-256 앞 16자), approved:bool }`. `project`가 빈 문자열이면 전체 목록, 아니면 `scope=="전체"` 또는 project 필드가 이름과 대소문자 무시로 같은 것만.
  - `approved` = 앱 데이터 `lesson-approvals.json`에 (id, hash)가 있고 **현재 hash와 같음**. 노트의 `상태: 확인됨`만으로는 approved가 아니다.
  - `lesson_approve(id)`(현재 파일을 읽어 hash 기록), `lesson_revoke(id)`. 노트 파일은 **절대 수정하지 않는다**(읽기 전용).
  - `lessons_active(project) -> Lesson[]` = approved 이고 범위 일치인 것만(주입·`lmuxctl lessons` 공용 필터, Rust 한 곳).
- 로그: 워크플로·규칙 관련 로그/오류에 노트 원문·지시문 본문을 쓰지 않는다(실행 키·노드 id·개수·코드만). 기존 `control.log`가 보낸 텍스트 앞 200자를 남기므로 `lmuxctl guide/step/lessons`는 그 경로로 본문을 기록하지 않는다.

## lmuxctl (control 서버 + CLI)
- `lmuxctl step <번호> [done]` → `POST /workflow/step {no, done}`. 호출 세션 필수(없으면 거절). 호출 세션이 속한 묶음의 Run, 없으면 세션 단독 Run을 찾는다(없으면 "이 세션에는 워크플로가 없어요"). 다른 묶음·프로젝트를 지정하는 인자는 없다. 응답: 시작/완료 기록, missing·complete·round·hold 메시지(시안 문구 기준).
- `lmuxctl guide` → 정적 사용법 + (Run이 있으면) 현재 워크플로·진행 요약. `lmuxctl lessons` → 호출 세션 프로젝트의 `lessons_active`(Run.lessonsOn=false면 "이 묶음은 실수 기록 전달을 껐어요"). 소속 Run이 없는 세션의 `lessons`는 프로젝트 기준으로 허용하되 lessonsOn 확인이 불가하므로 안내만.
- `lmuxctl handoff <대상> <텍스트|-> [--readonly]` = 기존 `send`+`wait`를 한 번에, 결과를 4단계(전송 성공 / 작업 종료 확인 / 결과 수집 성공 / 결과 저장)로 분리해 출력(저장은 "이 버전은 하지 않음"). 기존 안전장치 유지.
- 이벤트: step 반영 후 `lmux-runs` emit.

## 프런트 (React/TS)
- `src/api.ts`에 위 명령 래퍼 + 타입. 시안과 같은 문구·색(앱 CSS 변수 사용, 하드코딩 금지, 다크·라이트·핑크 테마 모두 동작).
- **홈**: 사이드바 맨 위 "홈" 항목(확인 필요 수 이름표), 오른쪽 영역 전체를 덮는 보기. 진행 상태만(버튼 없음, "터미널 ›" 이동 링크만). 묶음/세션별 카드: 워크플로 이름·프로젝트·환경·단독/묶음 N개·상태 이름표·N회차·순서 불일치·마지막 보고, 가로 노드 그래프(SVG, 분기·합류·되돌림 점선), 완료 N/M. 상태 판정은 시안 `gst`와 같다(승인 대기는 기존 세션 상태 사용). 홈을 열었을 때만 `lmux-runs` 구독·갱신.
- **설정**: 기존 화면에 "워크플로", "옵시디언" 두 탭 추가(시안 그대로). 워크플로: 목록 + 노드 편집기(드래그 이동, 포트 드래그 연결, 다중 연결, 뒤→앞 연결은 자동으로 되돌림(점선), 자동 맞춤(스크롤 없음), 노드 패널: 이름·담당·모델·계정·스킬·읽기 전용(Codex만)·지시문·연결 목록, "파일 보기" 모달, 워크플로 단위 실행 환경, "적용 확인 전" 표시, 세션 조합 수 안내와 5개 이상 경고). 옵시디언: 보관함 경로·확인, 설치 링크(미설치여도 경로 지정 가능), 노트 보기(트리·본문 렌더, 위키링크는 `vault_resolve_link`로 이동), 규칙 관리(목록·상태·`확인`=lesson_approve/`해제`).
- **새 묶음/세션 시작**: 기존 새 세션·묶음 창에 "워크플로" 선택 추가. 선택하면 조합 목록·세션 수 안내(1=단독, 2~4=묶음, 5+ 시작 막음) → 시작 시 조합마다 `session_create`(agent/model/readonly/account, 실행 환경에 맞는 셸, 첫 지시 = `run_brief`), 2개 이상이면 기존 `groups_set`으로 묶음 생성, `run_start`. 실패 시 만든 세션을 되돌린다.
- 사이드바: 워크플로 진행 이름표 `이름 · 완료/전체`.
- 테스트: 변경·추가 컴포넌트마다 vitest, `npx tsc --noEmit` 0 오류, 기존 테스트 유지.

## 금지·주의
git 명령 금지. 사용자 프로젝트(SVN) 파일·`docs/spec.md`·`CLAUDE.md`·`docs/decisions.md`·`docs/progress.md` 수정 금지(기록은 내가 한다). 기존 동작·테스트를 깨지 않는다. Windows Rust는 `/mnt/c/Users/CEO/.cargo/bin/cargo.exe`를 PowerShell 경유로 실행하고(`docs/progress.md`의 검증 기록 참고), 테스트 전 환경변수 `LMUX_SESSION_ID`·`LMUX_CLI`·`CLAUDE*`를 비운다.


## 정정 (2026-12-21, 구현 중 확정)
- `run_brief`는 시작 경로에서 쓰지 않는다. 첫 지시는 프런트 `firstPrompt()`가 만들고(≤3900자, step 사용법·규칙 조회 안내는 항상 유지), 승인된 규칙 본문은 에이전트가 `lmuxctl lessons`로 읽는다(Run 생성 전에 첫 지시를 넘겨야 하는 순환 때문).
- 규칙 전달 범위는 프로젝트 표시 이름 비교(중복 이름이 둘 이상이면 전체 범위만, 프로젝트를 못 찾으면 차단).
- 워크플로 화면은 D138: 홈 메뉴 + 모달, 설정은 `workflowEnabled` 토글만.
