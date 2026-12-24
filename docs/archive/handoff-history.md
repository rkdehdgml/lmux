# handoff 지난 기록 (2026-11-30 ~ 2026-12-06)

`docs/handoff.md`에서 2026-12-16에 옮겨 온 원문이다. 고치지 않았다. 최신 상태는 `docs/handoff.md`를 본다.

## 최신 상태 (2026-12-06 15:40) — 가장 먼저 읽을 것
- 새로 한 것(미빌드·미커밋): D114 lmux-cli 스킬 설치(설정>스킬, 첫 실행 모달, Windows·WSL 각각), D115 Codex Enter 재전송. 재빌드·재설치 뒤 ① 첫 실행 모달 ② 설정>스킬의 설치·제거·덮어쓰기 모달 ③ 긴 지시 전송에서 Enter가 씹히는지 확인할 것. 직전 커밋은 ddca5a8.

## 최신 상태 (2026-12-06 13:00) — 가장 먼저 읽을 것
- D112: 훅 없는 세션은 출력 10초 정지 시 쉬는 중으로 판정, 안내창에 "지금 바로 전환" 추가. 사용자가 재설치 뒤 WSL 전환(예약·즉시)과 같은 대화 이어짐을 확인할 차례. 아래 12:45 절은 유효.

## 최신 상태 (2026-12-06 12:45) — 가장 먼저 읽을 것
- D111: 빈 토큰 로그인은 등록·전환 불가, 등록 알림에 이메일·범위 표시. 재설치 뒤 Windows에서 `/login`으로 두 번째 계정 로그인 → "현재 계정 등록"으로 빈 보관 항목을 덮어쓸 것. 아래 12:30 절은 그대로 유효.

## 최신 상태 (2026-12-06 12:30) — 가장 먼저 읽을 것 (아래 11:40 절보다 우선)
- **새로 한 것(미커밋·미빌드)**: D109 WSL `/logout`·`/exit` 화면 깨짐 수정(접속 스크립트가 pane의 대체 화면·마우스 모드를 xterm에 먼저 알림, 원인은 부분 재현·e2e 검증), D110 계정 전환 보강(교체 중단 조건·읽기 실패 처리·임시 파일 삭제·안내 보강), 사용량 카드 전환 직후 즉시 갱신(`App.tsx`).
- 검증: `tsc` 0, vitest 178, `cargo test --lib` 442(무시 8), ConPTY e2e 2건 통과. Lmux 세션 안에서 cargo test를 돌릴 땐 `LMUX_SESSION_ID`·`LMUX_CLI`를 비워야 `control::env` 테스트가 통과한다.
- **검토**: ecc:silent-failure-hunter(계정 전환)·ecc:rust-reviewer(이번 Rust 변경) 독립 검토. Codex(s62)는 지시가 입력창에 걸려 이번 변경은 검토하지 못함(사용자가 s62에서 Enter를 눌러야 함).
- **확인 완료(사용자, 설치본)**: WSL `/exit`·`/logout` 화면 깨짐 해결. 남은 확인은 아래 ②(실제 두 계정 전환).
- **사용자가 재설치 뒤 확인할 것**: ① WSL에서 Claude를 `/exit`·`/logout`으로 끝낼 때 화면이 깨끗한지(특히 Lmux를 다시 켠 뒤 이어서 쓰던 세션) ② 실제 두 계정 전환(예약→자동 전환→같은 대화로 재개, 사용량 카드가 바로 바뀌는지) ③ 아래 11:40 절의 나머지.
- **알려진 한계(미수정)**: 중계가 끊겼지만 pane 안에서 일하는 WSL Claude는 대기 판단에 안 잡히고 전환 때 닫힌다(옛 Claude가 남지 않게 하려는 설계), 예약은 메모리에만 있어 앱을 닫으면 사라진다, 붙여넣기 괄호·포커스 모드는 접속 때 알리지 못한다, WSL 로그인 파일 권한(0600) 미확인.

## 최신 상태 (2026-12-06 11:40) — 가장 먼저 읽을 것
- **구현 완료(미커밋)**: D105 사용량 표시(현재 로그인 계정만·Windows/WSL 배지), D106 tmux 테두리 줄 끄기, D107 **Claude 계정 전환**(`acct_switch.rs`·`claude_switch.rs`·`ClaudeSwitch.tsx`), D108 WSL Codex 컨텍스트. 기록: `docs/decisions.md` D105~D108, `docs/reviews/maint-2026-12-05.md` 맨 아래 표.
- 검증: `tsc` 0, vitest 178, `cargo test --lib` 440(경고 0). ECC rust-reviewer + Codex(s62) 검토 후 수정, 재검증 통과. 설치 파일은 11:3x에 빌드(결과는 아래 progress).
- **사람이 확인할 것(설치본)**: ① 계정 패널 하단 "Claude 계정 전환": 현재 계정 등록 → 다른 계정 `/login` → 등록 → 전환 예약 → 모든 대화가 끝나면 자동 전환되고 같은 대화로 다시 열리는지(**실제 두 계정 전환은 미검증, 임시 폴더 가짜 파일로만 시험**). 첫 실제 전환 전에 백업이 `%APPDATA%`의 Lmux 데이터 폴더 `claude-accounts\backup\`에 남는다. ② `/logout` 뒤 화면 깨짐이 사라졌는지(원인 미확정). ③ 헤더에 Windows/WSL 배지와 "Claude"/"Codex" 표시, WSL만 열었을 때 WSL만 나오는지. ④ WSL Codex 사이드바에 컨텍스트 %가 뜨는지.
- 한계: 직접 터미널에서 켠 Claude 미감지, 보관 로그인이 무효화돼도 성공 안내, WSL `CODEX_HOME` 지정 시 컨텍스트 없음. Codex 계정 전환은 아직 없음(Claude 확인 뒤).
- ECC 플러그인(`ecc@ecc`)을 WSL 쪽에 설치함(settings 백업 `~/.claude/settings.json.bak-before-ecc-20261206`). 매 세션 약 51k 토큰 추가·훅 28개: 느리면 `claude plugin disable ecc@ecc`.

## 다음 작업: 합의한 요구사항 (2026-12-06 10:50) — 가장 먼저 읽을 것. 11시 계정 전환 뒤 구현 시작 지시. 진행 상황은 아래
1. 갱신 주기를 바꾸면 즉시 새 주기 전체부터(백엔드 tick 타이머도 초기화, 그때 한 번 갱신).
2. 화면에 띄운 묶음·단일 세션만 별도 색. 시안 `docs/mockups/session-shown.dc.html`, 색은 A(보라) 확정, Codex는 읽기 전용(A) 확정.
3. 사이드바의 `새 세션`·`+`는 1칸 화면으로 연다. 분할 빈 칸의 `새 세션`은 그 칸에.
4. 계정 전환(Claude 먼저, 문제 없으면 Codex): 버튼 → 안내문 → 모든 대화가 끝나면 자동 전환·`--resume`으로 재시작, 사용량은 현재 계정. 계정 등록 안내 문구 필요. 같은 로그인을 쓰는 모든 세션이 대상(사용자 확인함). 먼저 로그인 파일 교체 후 이어받기가 되는지 임시 폴더에서 시험. 실제 로그인 파일은 백업·고지 없이 쓰지 않는다.
- 진행 방식(사용자 지시): 스킬 적극 사용(추가는 find-skills 등으로 찾고 승인 뒤 설치), Codex(s62, 빈 대화 01a2490a)와 병렬, 테스트·검증 오류 0건일 때 설치 파일 갱신 → 사용자가 재설치해 확인.

# 다른 PC에서 이어서 작업하기

### 진행 상황 (2026-12-06 10:55)
- **1~3 구현 완료**: `lib.rs`(`usage_tick_due`), `Sidebar.tsx`·`styles.css`(`--shown`), `App.tsx`(`inPane`). `tsc`·vitest 171·`cargo test --lib` 429 통과. Codex(s62) 검토: 높음·중간 없음, 낮음 2건 수정(`docs/reviews/maint-2026-12-05.md`), 그 수정 뒤 `tsc`·vitest 171 통과. 화면 확인·설치 파일 빌드 안 함(설치 파일은 4번까지 끝나고 0건일 때).
- **4 조사만 함, 구현 0**:
  - 로그인 = `.claude/.credentials.json`의 `claudeAiOauth`(`mcpOAuth`는 남겨 둘 것) + `.claude.json`의 `oauthAccount`. Windows·WSL 각각(Claude 2.1.337, 키 이름만 확인).
  - 토큰이 갱신될 수 있으니 바꾸기 직전에 현재 계정 사본을 다시 저장하고, 대상 Claude를 모두 끈 상태에서 바꾼다.
  - 전환 조건은 대상 실행이 모두 Idle(Waiting·Unknown은 보류, `any_session_working`으로 부족).
  - 재시작은 `start_session`→`resume_line`. tmux pane은 먼저 지워야 한다(`Workspace::tmux_cleanup`·`wsl_tmux::remove_pane`), 안 그러면 중계만 다시 붙어 옛 Claude가 남는다.
  - 대화 ID가 없거나 낡을 수 있다(Stop 훅에서만 저장). 기록 파일 존재를 확인하고 없으면 재시작하지 않고 알린다.
  - Lmux 밖·일반 셸에서 손으로 켠 Claude는 목록에 없다. 안내가 필요하다.
  - 실제 두 계정 전환 + `--resume`은 미검증. 사용자의 두 번째 로그인이 필요하다.

## 최신 상태 (2026-12-06) — 먼저 읽을 것
- 한 일: 계정 갱신 주기 설정 연결(D102). `tsc`·vitest 170·`cargo test --lib` 428 통과. **미커밋, 설치 파일 안 만듦, 화면 확인 안 함.**
- 남은 일: ① 휠로 올린 내용 어긋남(재현 필요, D103의 확인 순서) ② 속도 개선 폭 미측정(측정을 시도하지 않음).
- 설치본에서 사람이 확인: 갱신 주기를 1분·5분으로 바꾸면 헤더 카운트다운이 0까지 내려간 뒤 그 주기로 다시 시작하는지(30초에 되돌아가면 실패), "300초" 표시에도 헤더가 안 깨지고 사용량이 계속 보이는지, 헤더 Codex 7d가 Codex 화면과 맞는지, PC 재부팅 직후 Claude 사용량이 남는지.
- 아래 2026-12-05 절의 "남은 일 2"와 "Codex 미검증"은 처리됨(`docs/reviews/maint-2026-12-05.md`).

## 최신 상태 (2026-12-05) — 먼저 읽을 것. 아래 날짜별 기록보다 이 절이 우선
**한 일**(`e131bd0`, 결정 D96~D101): `lmuxctl` 전송 거절(unknown) 수정, 렉 개선, 분할선 드래그 깨짐 수정, 터미널 스크롤 막대 숨김, Claude 사용량이 튀거나 `—`로 남는 문제, WSL Codex 사용량 미집계 수정. 임시 진단 로그는 제거.
**검증**: `tsc`, vitest 169, `cargo test --lib` 427 통과. Codex 검증 결과와 "수정 안 함" 이유는 `docs/reviews/maint-2026-12-05.md`.

**다른 PC에서 시작**
1. `git pull`(처음이면 `git clone https://github.com/rkdehdgml/lmux.git`)
2. `npm ci` → `npm test` → `cargo test --manifest-path src-tauri/Cargo.toml --lib` → `npx tauri build`
3. 설치 파일: `src-tauri/target/release/bundle/nsis/Lmux_0.1.0_x64-setup.exe`. 설치하면 실행 중인 세션이 모두 종료된다.
- 빌드·프런트 시험은 **Windows에서** 돌린다(WSL의 `node_modules`에는 Linux 바인딩이 없다).
- Lmux 세션 안에서 `cargo test`를 돌릴 때는 `LMUX_SESSION_ID`·`LMUX_CLI`를 지운다.
- WSL 세션 분할에는 배포판에 `tmux`·`socat`이 필요하다. 준비물은 아래 "노트북 준비물", 도구는 `docs/tooling.md`.
- `lmux-cli` 스킬은 `skills/lmux-cli/SKILL.md`를 `~/.claude/skills/lmux-cli/`에 복사해 쓴다(작업한 PC의 설치본은 저장소와 내용이 일부 다르다).
- WSL git에는 사용자 설정·GitHub 인증이 없을 수 있다. 그 PC에서 확인한다.

**남은 일(우선순위)**
1. 휠로 올리면 지난 내용이 어긋나 보임(원인 추정만, 재현 안 함: WSL tmux 중계가 원본 출력을 그대로 쌓음).
2. 설정의 계정 갱신 주기가 실제 주기(30초)에 연결되지 않음.
3. 속도 개선 폭 미측정.
- 설치본 확인 필요: 헤더 Codex 7d가 Codex 화면의 사용량과 맞는지, PC 재부팅 직후(WSL 꺼짐) Claude 사용량이 남는지.
- Codex 미검증: 계정 재검색 대기 처리(`account.rs` `email_or_refresh`), 진단 로그 제거.

**Claude에게 처음 할 말**: "CLAUDE.md, docs/handoff.md의 최신 상태, docs/reviews/maint-2026-12-05.md를 읽고 남은 일 1번부터 해줘. git 명령은 내가 지시할 때만."

## 지금 상태 (2026-11-30 갱신, 아래 "2026-12-01 저녁 갱신"이 최신)
- **1~9단계 구현 완료**(4~9단계는 다른 세션에서 구현해 푸시). 2026-11-30 작업은 아래 커밋에 있다.
  - `60f70a3` Claude 구독 한도 표시(statusLine `rate_limits`), 훅 URL에 이벤트명, 사이드바 프로젝트→세션 트리, 아이콘 교체, ACL 누락 수정
  - `efcfa2b` 트레이 아이콘 중복 제거, 터미널 이미지 붙여넣기(Alt+V)
- 결정 기록은 `docs/decisions.md` D52~D57. 단계별 진행은 `docs/progress.md`.
- 검증 상태: vitest 83개, cargo test 190개 통과. 실제 앱 e2e(`scripts/e2e/stage-4.sh`가 stage-2·3을 이어서 실행, `paste-image.sh`)는 통과했으나 **stage-3은 PC 부하가 있으면 간헐적으로 실패**한다(타이밍). 실패하면 Lmux가 모두 꺼져 있는지 확인하고 다시 돌린다.

## 2026-12-02 오후 갱신: 세션 묶음 (D78) + tmux 창 분리
**한 일**: ① tmux를 **세션마다 창 하나**로 바꿈(같은 창에 pane을 나누면 한쪽이 3행으로 눌렸다). `wsl_tmux.rs`의 `split_args`(`new-window`)·`resize_pane`(`resize-window -t <pane>`). 헤더에 `tmux`/`tmux 없음` 배지(`SessionPanel.tsx`의 `tmuxBadge`), 새 세션 창에 WSL 안내. ② **세션 묶음**: 계획서 `docs/superpowers/plans/2026-12-02-session-groups.md`, 시안 `docs/mockups/session-groups.dc.html`. 코드 `store.rs`(`SessionGroup`·`set_groups`·`prune_groups`), `lib.rs`(`groups_set`), `src/groups.ts`(규칙), `layout.ts`(`forSessions`·`single`), `useSessionDrag.ts`(`hitAt`), `Sidebar.tsx`(묶음 카드), `App.tsx`(`openGroup`·`deleteGroup`).
**검증**: cargo test 383(+실제 WSL 3, 터미널에 `LMUX_SESSION_ID`·`LMUX_CLI`가 있으면 `control::env` 시험 2개가 실패하니 지우고 실행), vitest 155, tsc 통과. 실제 앱 e2e `scripts/e2e/groups.sh`(테스트 전용 앱 ID 빌드 `E2E_TARGET` 필요; 직전 실행의 agent-browser 세션이 남아 있으면 오탐하니 `agent-browser --session lmux-e2e-groups close` 먼저): 묶기·4개 한도·다른 프로젝트 거부·순서 바꾸기→분할 순서·빼기·클릭 영역·Esc 취소·커서·끄는 중 이름표·세션 종류 표시·cmd+PowerShell+WSL tmux 혼합 묶음·재시작 뒤 꺼진 세션 시작·묶음 이름 바꾸기·삭제. 추가 기능(이름표·종류 표시·묶음 이름 바꾸기·같은 묶음 에이전트 우선 해석)도 Codex 8차에서 높음·중간 없음(`docs/reviews/session-groups.md`). 같은 묶음 우선 해석은 `LMUX_SESSION_ID`가 있는 PowerShell·CMD 세션에서만 작동(WSL은 환경을 건드리지 않아 기존처럼 전체에서 고름).
**2026-12-02 18시 푸시 시점 상태**: 위 기능은 모두 구현·테스트됨. 사용자가 퇴근해 **집 노트북에서 이어서** 한다. 설치 파일(`Lmux_0.1.0_x64-setup.exe`)은 16:40에 만든 것이 바탕화면에 있으나 **그 뒤 추가분**(끄는 중 이름표, 세션 종류 표시, 묶음 이름 바꾸기, 같은 묶음 에이전트 우선 해석, 개정 번호 `rev`)은 **미포함**이다. 집에서 `npm install` 뒤 `npx tauri build`로 다시 만든다.
**남은 일(집에서)**: ① 최신 설치 파일 빌드·설치 후 사람이 확인: 끄는 중 이름표가 보이는지, 세션 이름 밑 종류 표시(Claude/Codex/셸 · PowerShell/WSL · tmux)가 잘리지 않는지, 묶음 이름 바꾸기(연필), 재시작 뒤 꺼진 세션이 든 묶음 열기, WSL 세션 2개 분할·재시작 재연결. ② PowerShell·CMD의 Claude에서 `lmuxctl send codex "…"`가 **같은 묶음의 Codex**로 가는지 실제로 확인(단위 시험만 했고 실제 Claude·Codex로는 안 해 봄). ③ `savedLayouts`(저장·불러오기) 숨길지 결정. ④ 선택: 키보드·우클릭 메뉴로 묶기, 드래그 중 사이드바 자동 스크롤(요구에 없어 안 함).
**알려진 한계**: 같은 묶음 우선 해석은 `LMUX_SESSION_ID`가 있는 PowerShell·CMD에서만(WSL 호출자는 기존처럼 전체에서 고름). 이 PC의 Lmux에서 이 세션을 돌리면 터미널에 `LMUX_*` 환경변수가 있어 `cargo test`의 `control::env` 2건이 실패하니 `Remove-Item Env:LMUX_SESSION_ID,Env:LMUX_CLI` 뒤 실행.

## 2026-12-02 갱신: WSL tmux 분할 + 글꼴 적용
**한 일**: ① WSL 세션을 tmux pane에 매닮(D75). 코드 `src-tauri/src/wsl_tmux.rs`(신규), `workspace.rs`(`TmuxPlan`·`TmuxCleanup`), `lib.rs`(`attach_tmux`·`session_resize`), `shell.rs`(`wsl_socat_proxy`), `store.rs`(`tmux_pane_id`). 계획서 `docs/superpowers/plans/2026-12-02-wsl-tmux-pane.md`와 **다르게 정한 것**은 D75와 `.superpowers/sdd/2026-12-02-wsl-tmux-pane/progress.md`(git에 없음)에 있다. ② 설정의 글꼴·크기·줄 간격·커서가 터미널에 **적용되지 않던 것**을 고치고 글꼴을 22종으로(D76, D77). 코드 `src/fonts.ts`·`fontFaces.ts`·`terminalPrefs.ts`·`TerminalView.tsx`·`SetLook.tsx`.
**검증**: cargo test 374(실제 WSL 시험 3개 포함: `cargo test wsl_tmux -- --include-ignored`, Ubuntu에 tmux·socat 필요, 시험이 느리다 약 45초), vitest 123, tsc 통과. 실제 ConPTY→wsl.exe→socat→tmux 왕복·재연결(`real_conpty_relay_round_trip_and_reconnect`)과 22종 글꼴 렌더링(브라우저)을 확인했다. **Codex 교차검증 11차에서 높음·중간 없음**(`docs/reviews/tmux-fonts.md`, 위임문 `tmux-fonts-brief.md`).
**WSL 준비**: Ubuntu에 `socat`이 없으면 tmux 경로를 쓰지 않고 예전 방식으로 뜬다. 설치 `wsl -d Ubuntu -u root -- apt-get install -y socat`(이 PC에는 2026-12-02 설치함).
**남은 일**: ① 설치 파일 빌드(`npx tauri build`)·바탕화면 교체·커밋·푸시(사용자가 요청 작업이 모두 끝난 뒤 하겠다고 함) ② 설치본에서 사람이 확인: WSL 세션 두 개 분할, 앱을 닫았다 열어 같은 pane에 다시 붙는지, 설정에서 글꼴 22종·크기·줄 간격·커서 변경이 열린 터미널에 바로 반영되는지 ③ (선택) 실제 앱 자동 확인 스크립트 `scripts/e2e/wsl-tmux.sh`(테스트 전용 앱 ID 빌드가 필요, `rename.sh`·`resume.sh` 참고) — 아직 없음 ④ 한계(D75): 패널 크기가 서로 다른 pane의 너비 불일치, 재시작 뒤 Claude 훅 포트 불일치 ⑤ 성능 탭의 WebGL·스크롤백 설정은 아직 터미널에 적용되지 않음(글꼴과 같은 문제, 요청 없어 손대지 않음).

## 2026-12-01 저녁 갱신: 이어받기·worktree·Enter 수정 (집에서 이어서)
**한 일(구현·검증 완료, 이 커밋에 포함)**
- 대화 이어받기(D71): Claude는 `Stop` 훅의 `session_id`를 저장해 `claude --resume`, Codex는 `~/.codex/sessions`의 기록 파일에서 **생성 시각·같은 폴더·후보 1개**일 때만 ID를 저장해 `codex resume`. 코드 `agent.rs`(`resume_line`), `codex_resume.rs`, `lib.rs`(`watch_codex_conversation`).
- 프로젝트별 worktree 방식(D72, D74): `session_worktree.rs`, `workspace.rs`(`begin_session`·`finish_session`·`worktree_cleanup`), `store.rs`(`worktree_allowed`), 프런트 `NewProject.tsx`(체크박스)·`Sidebar.tsx`(`WT` 단추)·`ChangesPanel.tsx`(작업 폴더 선택).
- `lmuxctl send` Enter 수정(D73): 붙여넣은 뒤 재확인 루프, Codex의 `[Pasted Content N chars]` 인식. **앱 안(제어 서버) 수정이라 설치본에는 재설치 후 적용**된다.
- 검증: cargo test 346, vitest 103, `tsc` 통과. 실제 앱(테스트용 앱 ID로 따로 빌드, `E2E_TARGET` 필요): `scripts/e2e/resume.sh`(`AGENT=claude|codex`), `worktree.sh`(16항목), `send-long.sh`(1039·1483자) 통과.
- 교차검증: Codex 4차까지 진행(`docs/reviews/resume-worktree.md`, `round3-brief.md`, `round4-brief.md`). **4차의 일부는 시간이 없어 반영 안 했다** — 아래 "남은 일".

**남은 일(우선순위 순)**
1. 4차 Codex 지적 중 미반영: ① [높음, 결정 필요] 아주 긴 붙여넣기 표식(`[Pasted Content…]`)만 보고 자동 Enter를 보내는 것 — 사용자가 "현재 유지(보류)" 결정. ~~② Codex 감시 스레드가 자연 종료한 실행을 `running()`으로 못 거름.~~ ✅ 수정 완료(7차 검증까지 통과). ~~③ 숨김 세션 롤백이 `finish_session` 안(잠금 안)에서 Git 정리.~~ ✅ 수정 완료(7차 검증까지 통과).
2. ~~**4차 수정 이후 Codex 재검증.** 5차~7차까지 진행, 높음·중간 없음 확인.~~ ✅ 완료.
3. 설치본 재설치: 설치본(`%LOCALAPPDATA%\Lmux`)은 아직 옛 버전이다. 설치 파일은 `src-tauri/target/release/bundle/nsis/Lmux_0.1.0_x64-setup.exe`(git에 없음, `npx tauri build`로 만든다). **설치하면 실행 중인 Lmux와 그 안의 Claude·Codex 세션이 모두 종료**되므로 진행 중인 작업이 없을 때 한다. 옛 세션은 대화 ID가 저장돼 있지 않아 새 대화로 시작한다.
4. ~~다음 단계: WSL에서 tmux로 화면 분할~~ → **구현 완료(2026-12-02, 미커밋이면 `git status`)**. 아래 "2026-12-02 갱신" 참고.
5. 알려진 한계: worktree 폴더에 Git이 무시하는 파일(node_modules 등)이 있으면 지우지 않고 남김, WSL 셸은 worktree 세션 거절, 저장소 하위 폴더 프로젝트는 worktree 불가, 새 worktree 폴더마다 Claude·Codex가 신뢰 확인을 물음, `--resume` 대상 기록이 지워졌으면 셸만 남음.

**e2e 주의**: 테스트 앱은 앱 ID를 바꿔 따로 빌드한다(`CARGO_TARGET_DIR=<임시> npx tauri build --no-bundle --config '{"identifier":"io.github.lmux.e2etest"}'`). 그렇지 않으면 단일 인스턴스 규칙 때문에 사용자의 Lmux 창이 앞으로 올라온다. 스크립트를 돌리는 Claude의 환경변수(`CLAUDE*`)를 물려받으면 안쪽 Claude가 대화를 저장하지 않으므로 스크립트가 비워서 실행한다.

## 다음 작업 (노트북에서)
### A. 에이전트 제어 CLI `lmuxctl` — **구현 완료 2026-12-01**(미커밋이면 `git log`로 확인)
- 설계 `docs/superpowers/specs/2026-11-30-agent-control-cli-design.md`, 계획 `docs/superpowers/plans/2026-12-01-agent-control-cli.md`, 결정 D59~D65, 사용법 `skills/lmux-cli/SKILL.md`.
- 코드: `src-tauri/src/control/`(서버·규칙·상태 판별·화면 변환·접속 파일·기록·환경 변수), `src-tauri/src/bin/lmuxctl.rs`(CLI), `session.rs`(스냅샷), `lib.rs`(`start_session` 분리·서버 시작).
- 검증: cargo test 267 + CLI 20, vitest 87. 실제 앱 e2e `scripts/e2e/control.sh`(가짜 Codex 33개), `scripts/e2e/control-real-codex.sh`(실제 Codex 0.172.0, 사용량 소모·승인은 하지 않음).
- **아직 안 한 것**: 설치본에서 `lmuxctl`이 세션 PATH에 보이는지(설치는 사용자 설치본을 덮어써서 하지 않음), 실제 Claude가 이 스킬로 Codex를 부리는 전체 시나리오, Codex 파일 수정·네트워크 승인 화면과 거부(Esc) 직후 화면.
- 알려진 불안정: `stage-4.sh`의 "실제 훅 명령(UserPromptSubmit) → 작업 중"이 전체 체인에서 가끔 실패(단독 실행은 통과). 원인 미특정.

### B. 프로젝트·세션 이름 수정 (요청 2026-11-30, **구현 완료 2026-12-01**, 미커밋이면 `git log`로 확인)
- 구현: `store.rs`(`rename_project`·`rename_session`, 1~60자), `lib.rs` 명령 2개 + 권한, `Sidebar.tsx` 연필 단추(Enter·벗어남 저장, Esc 취소), `scripts/e2e/rename.sh`. 아래는 구현 전 계획 기록이다.
- 지금은 프로젝트·세션 이름을 바꿀 수 없다(사이드바에 수정 단추 없음). **이름만이라도** 바꿀 수 있게 한다.
- 범위(제안): 프로젝트 이름 변경, 세션 이름 변경. 폴더 경로·셸·에이전트 변경은 이번에 넣지 않는다.
- 만들 곳: `src-tauri/src/store.rs`에 이름 변경 함수(빈 이름·너무 긴 이름·중복 규칙 검증, 저장 실패 시 메모리 롤백 — 기존 `a_failed_save_leaves_memory_unchanged` 방식), `lib.rs`에 명령 2개(`project_rename`, `session_rename`).
  **새 명령은 `lib.rs` 핸들러·`build.rs` COMMANDS·`capabilities/default.json`에 모두 넣어야 한다**(빠지면 실행 중 "not allowed by ACL". `command_permission_tests`가 잡아 준다). UI는 `src/Sidebar.tsx`(이름 두 번 클릭 또는 연필 단추 → 입력칸, Enter 저장·Esc 취소)와 `src/api.ts`.
- 같은 이름의 세션이 훅 상태(`HookEntry.name`)에도 복사돼 있으니 이름을 바꾸면 거기도 갱신한다.
- 확인: 단위 테스트 + 실제 앱에서 이름 변경 후 재시작해도 유지되는지(e2e 한 줄 추가).

## Claude Code에서 이어가기 (노트북용 프롬프트)
프로젝트 폴더에서 `claude`를 실행하고 이렇게 요청한다.

> 먼저 `bash scripts/check-tooling.sh`를 실행해서 docs/tooling.md의 스킬·플러그인·도구가 설치됐는지 확인해줘. 빠진 게 있으면 목록을 보여 주고 나에게 한 번 확인받은 뒤 `--install`로 설치해(프로그램은 안내만 하고, 플러그인을 설치했으면 Claude Code 재시작이 필요하다고 알려줘). 그다음 CLAUDE.md, docs/handoff.md, docs/progress.md, docs/decisions.md를 읽고, docs/superpowers/specs/2026-11-30-agent-control-cli-design.md도 읽어줘. 먼저 handoff.md의 "다음 작업 B(이름 수정)"을 superpowers 스킬로 구현·테스트·실제 앱 확인까지 해줘. (A는 구현이 끝났다.) git 명령은 내가 지시할 때만 써.

## 2026-12-03 묶음 후속: 끌어내기·라이트 테마·lmuxctl 묶음 표시
- 묶음 멤버를 사이드바 빈 곳(단추·입력칸 제외)으로 끌어 놓으면 묶음에서 빠지고, 그 묶음이 펼쳐져 있었으면 남은 멤버로 분할이 줄어든다(1개 남으면 단일 화면). 라이트 테마는 어두운 배경용 하드코딩 색을 CSS 변수로 바꾸고 라이트 `--dim`을 `#6f778a`로 했다(터미널 미리보기·색 견본은 일부러 고정).
- `lmuxctl sessions`: `group`·`sameGroup`, `[같은 묶음]` 표시(D80). 종류 이름 해석은 호출자 묶음의 실행 중인 세션이 먼저.
- 검증: cargo 384+22 통과, vitest 155, tsc 깨끗, e2e `groups.sh` 66 통과, 신규 `scripts/e2e/control-group.sh` 통과(묶음 안 Codex가 묶음 밖 Codex보다 먼저 지시를 받음, 묶음 안 Codex가 끝나도 밖으로 우회하지 않음), 라이트 대비 점검 0건. 이전 실행에서 `groups.sh`가 한 번 "실패 있음"이었으나 원인 항목을 남기지 못했고 재실행에서 66/66 통과(오래된 agent-browser 세션 영향으로 추정, 미확정).
- 실제 Claude+Codex 대화로 한 확인은 아니다. 가짜 Codex(`fake-codex.cjs`)와 실제 Lmux 앱·실제 `lmuxctl.exe`·실제 묶음으로 확인했다. 설치본(2026-12-03 09:07)은 이 변경 전 빌드다. 새 설치 파일은 아직 만들지 않았다.
- 남은 한계: WSL 세션 호출자 미식별(D80 ⑤), `sessions`의 `[같은 묶음]`은 이 변경이 들어간 Lmux에서만 보인다.
### 2026-12-03 WSL 호출자 식별 추가 (D81)
- 새 WSL pane의 셸에 `LMUX_SESSION_ID`·`LMUX_CLI`(WSL 경로)·`WSLENV`가 들어간다(tmux `new-window -e`). WSL에서는 `"$LMUX_CLI" sessions`처럼 부르고 묶음 우선 규칙은 PowerShell과 같다. 묶음을 tmux 한 창의 pane 분할로 바꾸지는 않았다(D75: 패널마다 크기가 달라 세션마다 창을 따로 씀).
- 검증: cargo 388+22 통과, 실제 WSL 시험 4건(`cargo test wsl_tmux -- --ignored`, 둘째 창이 첫 창 ID를 물려받지 않는지 포함), vitest 155, tsc 깨끗, clippy `-D warnings`, e2e `control-group.sh` 24 통과(WSL 세션에서 `(나)`·`[같은 묶음]`·묶음 안 Codex로 전송), `groups.sh` 66 통과, 라이트 대비 0건. 컨텍스트 관련 단위 시험(cargo `context` 11·`hook` 31, vitest ctx 3개 파일) 통과, 이번 변경은 컨텍스트 코드를 건드리지 않았다.
- 못 한 것: `stage-4.sh`(컨텍스트 링·훅 화면 확인)는 실행 중인 다른 Lmux가 있으면(사용자의 실제 Lmux 포함) `win.ps1`이 창을 잘못 잡아 실패하므로 이번에는 돌리지 못했다. Lmux를 모두 닫은 상태에서 따로 돌려야 한다.
- Codex 교차검토: 15~26차 기록은 `docs/reviews/session-groups.md`. 26차에 중간 1건을 "수정 안 함(이유)"으로 남겼다(지적이 점점 드문 시나리오로 좁혀져 마무리).
- 설치본(2026-12-03 09:07)은 이 변경 전 빌드다. 새 설치 파일은 사용자 확인 뒤에 만든다.
## 2026-12-03 오후: 계정 전환·손으로 입력한 claude (D82·D83)
- 계정별 한도 저장, 모든 세션 셸에 claude 래퍼, SessionStart로 시작 계정 기록.
- 검증: cargo 393+22, 실제 WSL 5, vitest 155, tsc, clippy, e2e context-account 11·control-group 24·groups 66, Codex 높음·중간 없음(수정 안 함은 docs/reviews/session-groups.md).
- 새 설치 파일을 바탕화면에 교체(설치는 사용자). 커밋·푸시는 사용자 지시 대기. stage-4.sh(Lmux 전부 종료 필요)는 미실행.


## 지난 상태 (2026-12-17, 2026-12-21에 옮김)
- **12-18**: 세션 계정 고정 수정(D134~D136, `progress.md` 마지막 절, Codex 10회 높음·중간 0). 계정을 고르면 기본 로그인과 같아도 고정되고, 계정 전환 칸에 고정·끊김 세션 수가 나오고, 변경이 `diag/account-changes.log`에 지문으로 남는다. 커밋 안 함.
- 버전 **0.2.2**(커밋 안 함 — 사용자 지시 대기). 12-17 작업은 `docs/progress.md` "v0.2.2" 절: 계정 전환 오류 수정(D125~D126), 설치기 스킬 훅 제거(D127), WSL worktree(D128), 새 세션 창 묶음(D129), 사이드바 트리(D130). Codex 교차검증 `docs/reviews/stage2.md`(높음·중간 0). 이어서 사이드바 A안(D131)·고정 구역·안 읽은 완료·정보 카드(D132), 사용량 머리줄 세션별 계정 취합·Claude 먼저(D133) — `docs/reviews/sidebar-usage.md`(Codex 3회, 높음·중간 0). 설치 파일 `Lmux_0.2.2_x64-setup.exe` 다시 만듦.
- 이전 상태(0.2.1):
- 버전 **0.2.1**. 마지막 기능 커밋 `ce7f342`(사이드바 개편), 푸시됨.
- 12-08 이후 한 일(자세히는 `docs/progress.md`, `git log`):
  - `9f4ac52` 세션 수정 창(이름·에이전트·계정), 재부팅 복원 7.8초→4.5초, Codex Enter 전송 수정
  - `3546692` 사이드바 묶음 이름 단어 단위 줄바꿈
  - `d1f3bef` 핑크 테마(`docs/reviews/pink-theme.md`)
  - `ce7f342` v0.2.0 작업분(위임 회신 `--notify`·`spawn --prompt`·대기열, 자동 계정 전환, Codex 계정 전환, 확인 필요 목록, 단축키 수정, D118~D123)과 사이드바 개편(상태 칩·검색·한 줄 행, `docs/reviews/sidebar-v2.md`)
- 검증(v0.2.0 기준, `progress.md`): `cargo test --lib` 545, `--bin lmuxctl` 24, clippy 0, tsc 0, vitest 245. 사이드바 개편은 Codex 4라운드, 높음·중간 없음.

**재설치 뒤 사람이 확인할 것(미확인)**
1. 실제 두 계정 전환(Claude·Codex), 한도 도달 자동 전환, 같은 대화로 이어지는지
2. 단축키가 WebView2에서 실제로 먹는지
3. 사이드바 드래그로 묶기·빼기(시험은 좌표 모의라 실제 화면 미확인), 핑크 테마 화면

**알려진 한계**: 중계가 끊긴 WSL Claude는 대기 판단에 안 잡힘, 전환 예약은 메모리에만 있음, WSL 로그인 파일 권한(0600) 미확인, 라이트 테마 상태색 대비 미달. 지난 한계 목록은 `docs/archive/handoff-history.md`.

## 지난 상태 (2026-12-22, 회사 PC)
- 버전 **0.3.0**. 결정 D137~D146(`docs/decisions.md`), 기록 `docs/progress.md` 마지막 절들, 검토 `docs/reviews/workflow-r7.md`.
- 워크플로 전달(D142): 첫 메시지 없이 뜨고 짧은 규칙을 시스템 지침으로, 단계는 `lmuxctl context`. 세션 단위(D143): 에이전트 단계 하나당 세션 하나(최대 8, 모두 한 묶음에 단계마다 한 칸, D145).
- Codex 21~41차 반영, **41차 높음·중간 0 통과**. 시험: tsc 0, vitest 368, cargo lib 683, lmuxctl 29, clippy 깨끗.

- 커밋: 2026-12-22 작업 전부를 origin/main에 푸시(사용자 지시, 노트북에서 이어서 작업).
- 사용자가 미리보기에서 확인함: 입력 없이 1→2→3 전달, 5단계 5칸 표시, Esc 중단 뒤 상태 해제.
- 아직 확인 못 함: 인계 표시(D146)를 받은 에이전트가 `context`를 먼저 부르는지, 홈 "다음 단계 보내기", 6~8칸. 인계 표시가 든 미리보기는 회사 PC에만 있으므로 노트북에서는 새로 빌드한다.

**이어서 할 일(순서대로)**
1. 위 "아직 확인 못 함" 세 가지를 미리보기에서 사용자 확인.
2. 디자인 구현 **전에** 고칠 결함: `src/ChangesPanel.tsx:174,197`의 커밋·되돌리기가 확인 없이 실행됨. `window.confirm`을 `await` 없이 쓰는데, Tauri에서는 결과가 Promise라 늘 통과한다는 분석이다. 고치는 법은 `docs/design/orca-uiux-analysis.md` 2.1절·8.1절. **코드 읽기로 찾았고 앱에서 재현하지 않았다.** 고치기 전에는 변경 사항 창의 커밋·되돌리기를 조심한다.
3. 디자인 개편(B안) 구현. 아래 결정을 따른다.
4. 사용자 확인 통과 뒤 최종 설치 파일. 그다음 회사 PC의 빌드 캐시·미리보기·임시 스크립트 삭제(사용자 지시).

**디자인 결정(2026-12-22 사용자)**
- B안으로 확정. 기준은 `docs/design/orca-uiux-analysis.md` 8절과 `docs/mockups/Redesign-B.html`.
- 상단 사용량은 Windows와 WSL을 따로 묶어 표시(8.3절).
- 바꿔도 결과가 같은 설정 목록은 8.6절.
- 분석 문서의 `파일:줄`은 코드가 바뀌어 어긋난 곳이 있다. 고칠 때는 이름으로 찾는다.

**알려진 한계**: 시스템 지침도 강제가 아님, `codex -c`는 도움말에 Deprecated, Windows cmd·Git Bash 호출문 실제 미확인, 요청 대기 중 '진행 중' 표시, 지침서 파일 존재 확인 없음.

**검토 방식**: 옆에 띄운 Codex 세션에 `lmuxctl send`로 `docs/reviews/workflow-brief-rN.md`를 읽게 하고(읽기 전용), 전송 전후 `src src-tauri/src docs/superpowers docs/mockups CLAUDE.md skills` 해시를 비교한다. 빌드·시험은 **한 번에 하나씩**(동시에 돌리면 conhost R6016 충돌). 서브 에이전트는 sonnet.

---

## 지난 상태 (2026-12-22 오후, 회사 PC)
- 버전 **0.3.0**. 결정 D137~D147(`docs/decisions.md`), 기록 `docs/progress.md` 마지막 절, 검토 `docs/reviews/workflow-r8.md`.
- **디자인 개편 B안의 주요 화면을 구현했다**(D147). 상단 한 줄, 확인 필요 목록, Windows·WSL 사용량 묶음, 패널 머리글 30px와 정보 카드, 사이드바 폭 조절, 통합 찾기(Ctrl+K), 설정·워크플로·옵시디언 화면, 라이트 대비.
- 시험: tsc 0, vitest 385, cargo lib 684, lmuxctl 29, clippy 깨끗. Codex 48차 재검토까지 높음·중간 0.
- 실제 앱은 시험용 빌드에서 **cmd 세션으로만** 확인했다(항목은 `docs/progress.md`). Claude·Codex 세션과 사용자 확인은 남았다.

**노트북에서 먼저 할 일: 제목 표시줄을 상단 한 줄에 합치기** (2026-12-22 사용자 지시. 코드는 아직 손대지 않았다)

Orca처럼 윈도우 기본 제목 표시줄을 없애고, 최소화·최대화·닫기 단추를 Lmux 상단 줄 오른쪽 끝에 둔다.
1. `src-tauri/tauri.conf.json` 창 설정에 `"decorations": false`. 미리보기용 설정 파일은 `windows` 배열을 통째로 바꾸므로 **거기에도 같은 값**을 넣는다.
2. `src-tauri/capabilities/default.json`에 `core:window:allow-start-dragging`, `allow-minimize`, `allow-toggle-maximize`, `allow-close`(앞에 모두 `core:window:`).
3. `src/App.tsx`의 `<header className="topbar" inert={covered}>`를 새 바깥 틀(`titlebar`)로 감싸고 창 단추는 그 옆에 둔다. header 안에 넣으면 설정을 연 동안 `inert`라 눌리지 않는다. 끌기 영역(`data-tauri-drag-region`)은 틀, header, `.topbar-spacer`에 붙인다(누른 요소 자신에만 적용된다).
4. 상태를 읽기 전의 "불러오는 중" 화면에도 창 단추를 넣는다. 없으면 읽기에 실패했을 때 창을 닫을 단추가 없다.
5. `.settings-overlay`·`.accounts-overlay`·`.changes-overlay`는 `inset:0`이라 상단을 덮는다. `top`을 상단 줄 높이(40px)로 내린다.
6. 닫기는 `getCurrentWindow().close()`를 쓴다. 그래야 트레이로 숨기는 기존 처리(`CloseRequested`)를 그대로 탄다.
7. 확인: 끌어 옮기기, 두 번 눌러 최대화, 가장자리로 크기 조절, 최대화했을 때 화면 밖으로 넘치지 않는지, 라이트·핑크, 900px 폭, 트레이 숨김. `<dialog>`가 열린 동안은 창 단추도 막힌다(작업 표시줄과 Alt+F4는 된다). 최대화 단추에 마우스를 올릴 때 뜨는 Windows 배치 메뉴는 사라질 수 있다.

---

## 지난 상태 (2026-12-22 저녁, 노트북)
- 버전 **0.3.0**. 결정 D137~D148(`docs/decisions.md`), 기록 `docs/progress.md` 마지막 절, 검토 `docs/reviews/titlebar.md`.
- **제목 표시줄을 상단 한 줄에 합쳤다**(D148). 창 단추는 `src/WindowButtons.tsx`.
- 시험: tsc 0, vitest 391, cargo lib 684, lmuxctl 29, clippy 깨끗. Codex 2차 재검토 높음·중간·낮음 0.
- 실제 앱(식별자와 데이터 폴더를 나눈 미리보기)에서 cmd 세션으로 화면 기능을 입력을 보내 확인했다. **실제 마우스가 필요한 항목은 미확인**: 상단을 끌어 옮기기, 두 번 눌러 최대화, 가장자리 크기 조절, 트레이에서 다시 열기.

**먼저 할 일**: 위 미확인 항목은 사용자가 직접 확인하기로 했다(2026-12-22). Codex computer use는 자체 안전 규칙(터미널 앱 조작 금지)으로 Lmux를 조작하지 않으므로 쓸 수 없다.

**그다음 할 일(순서대로)**
1. 새 미리보기를 띄워 사용자 확인. 특히: 터미널이 새 틀에서 크기에 맞는지, 사이드바 폭을 끈 뒤 터미널 크기, 라이트·핑크에서 끌어 묶기, Claude·Codex 세션의 승인 줄과 확인 필요 목록.
   - 빈 터미널: 글꼴 응답이 없으면 열리지 않던 원인은 고쳤다. 시험 중 그려진 터미널이 사라진 일이 4번 중 2번 있었는데, 창 상태를 기록한 재시험 7번에서는 나오지 않았다. 시험 창이 최소화된 탓으로 추정한다(확정 아님).
   - 화면을 빠르게 7번 새로고침하면 앱 안의 파일·명령 요청이 응답하지 않는다. 앱 창은 살아 있다. 원인 미확인. 평소 쓰는 흐름에는 새로고침이 없다.
2. 변경 사항 창에서 확인을 취소하면 커밋·되돌리기가 실행되지 않는지. **임시 시험 저장소에서만** 확인한다.
3. 앞서 남은 확인: 인계 표시(D146)를 받은 에이전트가 `context`를 먼저 부르는지, 홈 "다음 단계 보내기", 6~8칸.
4. `scripts/e2e` 실행. **실행 중인 모든 Lmux를 닫으므로 설치판을 먼저 직접 닫고 돌린다**(`stage-3.sh`의 단추 이름만 맞춰 두었다. `wsl-grouped-resize.sh`, `groups.sh`, `stage-4.sh`, `control.sh`, `context-account.sh`도 화면 틀이 바뀌어 다시 돌려야 한다).
5. 사용자 확인 통과 뒤 최종 설치 파일. 그다음 회사 PC의 빌드 캐시·미리보기·임시 스크립트 삭제(사용자 지시).

**디자인에서 남긴 것(모습은 같거나 작은 차이)**
- 테마 덮어쓰기 규칙 제거, TSX 인라인 스타일 이동, 글자 크기·모서리 단계 줄이기(8.2절 순서 2·3·5번). `shell.css`가 `styles.css`의 옛 규칙을 덮고 있어 함께 정리한다.
- 새 세션 창에서 셸·계정·묶음 접기(3.2절). 목업에 없어서 손대지 않았다.
- 덮는 창을 닫으면 초점이 연 단추가 아니라 터미널로 간다(지금까지의 동작 유지. 8.1절 2번과 다름).
- Codex 세션은 작업 완료·승인 대기 PC 알림이 없다(원래 없던 기능).
- 알림 화면의 폰·소리 칸은 아직 쓸 수 없는 자리표시다.

**디자인 기준**: `docs/design/orca-uiux-analysis.md` 8절, `docs/mockups/Redesign-B.html`. 분석 문서의 `파일:줄`은 어긋난 곳이 있으니 이름으로 찾는다.

**알려진 한계**: 시스템 지침도 강제가 아님, `codex -c`는 도움말에 Deprecated, Windows cmd·Git Bash 호출문 실제 미확인, 요청 대기 중 '진행 중' 표시, 지침서 파일 존재 확인 없음.

**검토 방식**: 옆에 띄운 Codex 세션에 `lmuxctl send`로 `docs/reviews/workflow-brief-rN.md`를 읽게 하고(읽기 전용), 전송 전후 `src src-tauri/src docs/superpowers docs/mockups CLAUDE.md skills` 해시를 비교한다. 빌드·시험은 **한 번에 하나씩**(동시에 돌리면 conhost R6016 충돌). 서브 에이전트는 sonnet.

## 지난 상태 (2026-12-24. 0.3.2 첫 판까지 커밋·푸시함, 아래 D166은 커밋 안 함)
- **0.3.2 다시 만듦(커밋 안 함): 변경 사항에 폴더 트리, 바뀐 곳을 잇는 점선, 숨길 파일 설정(D166).** 버전은 같고 설치 파일만 새것이다.
- **0.3.2: 변경 사항을 페이지로 열고 소스를 좌우로 비교한다(D165).** 검토 `docs/reviews/changes-page.md`.
- 결정 D149~D166(`docs/decisions.md`), 기록 `docs/progress.md` 마지막 절, 자세한 진행표 `docs/superpowers/plans/2026-12-22-main-chat.md`.
- **사용자가 고른 새 메인 화면과 채팅을 실제 앱에 넣었다.** 기준 그림은 `docs/mockups/Main-v6.html`, `Chat-v6.html`. 왼쪽 위에서 작업과 채팅을 바꾼다.
- 채팅: 봇(이름·에이전트·모델·스킬·지침·폴더·권한), 대화방(부르면 답하기·차례대로·자유롭게), 1:1, 허락 카드, 워크플로 연결. 화면 `src/chat/`, 뒤쪽 `src-tauri/src/chat/`.
- 워크플로: 되돌림이 늘 거절되던 것(D158), 회차 한도에 걸리면 풀 수 없던 것(D159), 넘긴 지시를 다시 보내게 하던 안내(D161)를 고쳤다.
- **0.3.1: 앱을 켤 때 창이 바로 뜬다(D164).** 창을 띄우기 전에 `wsl.exe`를 기다리던 것을 뒤로 옮겼다. 측정값은 `docs/reviews/startup-window.md`. WSL이 있는 PC와 재부팅 직후에는 아직 확인하지 못했다.
- 설치 파일은 `Lmux_0.3.2_x64-setup.exe`. `AGENTS.md`는 이 작업에서 만든 파일이 아니라서 커밋에서 뺐다. 올릴지는 사용자에게 묻는다.

**먼저 할 일**
1. 사용자가 0.3.2 설치 파일로 다시 설치하고 직접 확인한다. WSL이 있는 PC에서는 다시 켠 직후 창이 바로 뜨는지, WSL 세션이 복원되는지 본다.
2. Codex 교차검증. 사용량 한도로 하지 못했다(2026-12-27 08:00에 풀림). 대상은 `8c68eb7` 다음 커밋 전체다(0.3.1, 0.3.2 포함).
3. README 화면 그림이 옛 배치다(변경 사항도 옛 창). 새 화면으로 다시 찍는다(계정 이름·이메일이 보이는 화면은 쓰지 않는다).
4. 채팅의 자동화. 채팅이 끝난 뒤에 설계하기로 했다(사용자 지시). 지금은 자리만 있다.

## 2026-12-24 오후 (0.3.3까지 커밋·푸시함)
- **0.3.3**: 채팅 작업 모드(Shift+Tab, D167), 대화방 목록의 ⋯ 메뉴, 사용량 집계가 디스크를 계속 읽던 문제 수정(D168), 변경 사항의 폴더 트리·점선·숨길 파일 설정(D166).
- **0.3.2**: 변경 사항을 페이지로 열고 소스를 좌우로 비교한다(D165). **0.3.1**: 앱을 켤 때 창이 바로 뜬다(D164).
- 결정 D149~D168(`docs/decisions.md`), 기록 `docs/progress.md` 마지막 두 절, 검토 `docs/reviews/chat-access.md`·`changes-page.md`.
- 채팅: 봇, 대화방(부르면 답하기·차례대로·자유롭게), 1:1, 허락 카드, 워크플로 연결. 화면 `src/chat/`, 뒤쪽 `src-tauri/src/chat/`. 기준 그림은 `docs/mockups/Main-v6.html`, `Chat-v6.html`.
- 설치 파일은 저장소에 없다. 다른 PC에서는 아래 "다른 PC에서 시작"대로 만든다.
- `AGENTS.md`는 이 작업에서 만든 파일이 아니라서 커밋에서 뺐다.

**먼저 할 일 (노트북에서 이어서)**
0. **사용자가 새로 요청한 세 가지부터 한다. `docs/next-tasks.md`를 먼저 읽는다**: SVN·Git 설치 안내와 바로 설치, 대화방 대표 봇 고르기 분리, 작업 모드 버튼을 알아보기 쉽게. 화면 시안을 먼저 보여 주고 확인받는다.
1. **메모리 줄이기. `docs/memory-investigation.md`를 먼저 읽는다.** 원인은 WSL의 Claude 세션마다 뜨는 브라우저 MCP다. 사용자에게 두 가지를 정해 달라고 묻는다: (가) 브라우저 플러그인 둘을 끌지, (나) 앱을 켤 때 보이는 세션만 되살릴지.
2. 같은 문서의 3~5번(Codex 화면 감시, 최소화 때 WebView2 메모리, 출력 버퍼)은 먼저 재고 효과가 있을 때만 고친다.
3. Codex 교차검증. 사용량 한도로 하지 못했다(2026-12-27 08:00에 풀림). 대상은 `8c68eb7` 다음 커밋 전체다.
4. README 화면 그림이 옛 배치다(변경 사항도 옛 창). 계정 이름·이메일이 보이는 화면은 쓰지 않는다.
5. 채팅의 자동화. 지금은 자리만 있다.
