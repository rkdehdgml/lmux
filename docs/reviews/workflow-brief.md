# 교차검증 요청: 워크플로·홈·옵시디언 구현 (읽기 전용)

너는 검토자다. **파일을 수정하지 마라.** 인증정보·토큰은 출력하지 마라. 한국어로 답하라.

## 맥락
Lmux(Tauri 2 + Rust + React)에 워크플로 기능을 추가했다. 기준 문서:
- 계약: `docs/superpowers/plans/2026-12-21-workflow-contract.md`
- 설계: `docs/superpowers/specs/2026-12-18-workflow-home-design.md` (2판), 결정 `docs/decisions.md` D137
- 승인된 시안(동작 기준): `docs/mockups/Workflow-proto.html`
- 프로젝트 규칙: `CLAUDE.md` (사용자 프로젝트 파일 수정 금지 등)

## 검토 대상 (이번에 새로 쓰거나 고친 것)
- Rust: `src-tauri/src/workflow.rs`, `wf_store.rs`, `vault.rs`, `wf_cmd.rs`, `control/wf_api.rs`, 그리고 `agent.rs`·`store.rs`·`workspace.rs`·`lib.rs`·`control/{api,app_api,host,mod,server}.rs`·`bin/lmuxctl.rs`의 변경 부분
- 프런트: `src/workflow.ts`, `workflowLaunch.ts`, `obsidianMd.tsx`, `WorkflowGraph.tsx`, `HomeView.tsx`, `WorkflowEditor.tsx`, `SetWorkflow.tsx`, `SetObsidian.tsx`, `NewSession.tsx`·`App.tsx`·`Sidebar.tsx`·`api.ts` 변경 부분

## 중점 질문 (반증을 시도하라)
1. **보안**: 보관함 읽기(`vault.rs`)에서 `..`·절대경로·드라이브·UNC·`\\?\`·정션·심볼릭 링크·대소문자·후행 점/공백·NTFS 대체 스트림(`a.md:stream`)·예약 이름으로 루트 밖을 읽을 수 있는가? TOCTOU는? 위키링크 해석이 루트 밖을 가리킬 수 있는가?
2. **인증·범위**: `/workflow/step|guide|lessons`가 호출 세션 없이/남의 세션으로 상태를 바꾸거나 다른 프로젝트 규칙을 읽을 수 있는가? 세션 헤더 위조 외의 경로는?
3. **주입**: 모델 문자열·노드 제목·지시문·계정이 셸 명령줄이나 첫 지시로 들어갈 때 명령 주입·옵션 주입이 가능한가(PowerShell/cmd/posix 3종)?
4. **상태 전이 정확성**: `apply_step`이 계약·시안과 다른 경우(되돌림 회차, 후손 초기화, hold, 완료 판정, 순서 불일치, 동시 시작). 경합(`runs.json` 동시 갱신)·파일 손상 시 동작.
5. **규칙 승인**: 노트가 승인 뒤 바뀌면 정말 전달이 막히는가? 시작 지시 주입과 `lmuxctl lessons`가 같은 필터를 쓰는가? `lessonsOn=false` 우회 경로는?
6. **로그 유출**: 노트 원문·지시문 본문이 로그·오류 메시지·진단에 남는 경로.
7. **수명주기**: 세션·묶음 삭제, 앱 재시작, 시작 실패(부분 생성) 시 `runs.json`·세션·묶음의 불일치. 프런트의 롤백이 충분한가?
8. **프런트-백엔드 계약**: 명령 이름·인자(camelCase)·JSON 키 불일치, 타입 어긋남.
9. **기존 기능 회귀**: `session_create`·`command_line`·`resume_line` 변경이 기존 세션(모델·읽기 전용 없음)에 영향을 주는가?
10. 단독 세션/묶음 규칙(조합 1개=단독, 2~4=묶음, 5+ 거절)이 프런트·백엔드 양쪽에서 일관되는가.

## 답 형식
항목마다: **심각도(높음/중간/낮음)** · 제목 · 근거(`파일:줄`) · 재현/시나리오 · 권장 수정. 가장 심각한 것부터. 확실하지 않으면 "추정"이라고 표시하라. 문제가 없다고 판단한 영역은 한 줄로 적고 근거를 달아라. 마지막에 "높음·중간 개수"를 적어라.
