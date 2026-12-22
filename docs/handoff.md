# 인수인계 (최신 상태만)

이 파일에는 **지금 상태 하나만** 둔다. 새 상태를 쓰면 이 절을 고쳐 쓰고, 지난 내용은 `docs/archive/handoff-history.md` 맨 아래에 옮긴다. 문서 목차는 `docs/index.md`.

## 최신 상태 (2026-12-22 오후, 회사 PC)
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

## 다른 PC에서 시작
1. `git pull`(처음이면 `git clone https://github.com/rkdehdgml/lmux.git`)
2. `npm ci` → `npm test` → `cargo test --manifest-path src-tauri/Cargo.toml --lib` → `npx tauri build`
3. 설치 파일: `src-tauri/target/release/bundle/nsis/Lmux_<버전>_x64-setup.exe`. 설치하면 실행 중인 세션이 모두 종료된다.
- 빌드·프런트 시험은 **Windows에서** 돌린다(WSL의 `node_modules`에는 Linux 바인딩이 없다).
- Lmux 세션 안에서 `cargo test`를 돌릴 때는 `LMUX_SESSION_ID`·`LMUX_CLI`를 지운다(`control::env` 시험이 실패한다).
- WSL 세션 분할에는 배포판에 `tmux`·`socat`이 필요하다. 도구는 `docs/tooling.md`.
- `lmux-cli` 스킬 원본은 `skills/lmux-cli/SKILL.md`(앱의 설정 > 스킬에서도 설치된다).

**Claude에게 처음 할 말**: "CLAUDE.md와 docs/handoff.md를 읽고 '이어서 할 일' 1번부터 이어서 하자. git 명령은 내가 지시할 때만."

## 노트북 준비물
Windows 11 기준. 괄호는 이 작업을 한 PC에서 확인한 버전이다.

| 필요한 것 | 비고 |
|---|---|
| Git | |
| Node.js 24 (24.22.1, npm 11.19.1) | |
| Rust stable, MSVC 툴체인 (1.100.0) | rustup으로 설치 |
| Visual Studio 2022 Build Tools | "C++를 사용한 데스크톱 개발" 워크로드. 설치에 관리자 권한(UAC)이 필요 |
| WebView2 런타임 | Windows 11에는 기본 포함 |

작업 도구(앱 빌드에는 필요 없음)

| 도구 | 쓰는 곳 |
|---|---|
| Claude Code + superpowers 플러그인 | 구현. superpowers 스킬을 활용하라는 사용자 지시가 있음 |
| Codex CLI (로그인 필요) | 단계마다 교차검증. Orca에 이 폴더로 Codex 세션을 열고 권한을 **Read Only**로 두면 그 세션을 쓴다. 없으면 `codex exec --sandbox read-only` |
| agent-browser | `scripts/e2e/` 실행 확인 |
| Python 3 | `scripts/file-hashes.py` |

## 받아서 확인
```bash
git clone https://github.com/rkdehdgml/lmux.git
cd lmux
npm ci
npm run build
npm test
cargo test --manifest-path src-tauri/Cargo.toml
npx tauri build --no-bundle    # 결과: src-tauri/target/release/Lmux.exe
bash scripts/e2e/stage-3.sh    # 3단계 확인(실행 중 창을 건드리지 않는다. 최소화되면 실패한다)
bash scripts/e2e/stage-2.sh    # 선택, Git Bash에서. 실행 중에는 앱 창을 건드리지 않는다
```
첫 Rust 빌드는 몇 분 걸린다. 2026-11-27에 소스만 빈 폴더에 풀어 `npm ci`·`npm run build`·`npm test`·`cargo test`가 통과하는 것을 확인했다(같은 PC, 설치된 도구와 내려받은 패키지 캐시를 사용). 릴리스 빌드는 원래 폴더에서만 확인했고, 개발 모드(`npm run tauri dev`)는 아직 확인하지 않았다.

## git에 담기지 않는 것
- **Claude의 대화 기록과 메모리.** 필요한 규칙은 `CLAUDE.md`와 `docs/decisions.md`에 옮겨 두었다.
- **PC별 전역 지침·스킬**(`~/.claude`). 노트북에 없으면 `CLAUDE.md`의 규칙만 적용된다.
- `node_modules/`, `dist/`, `src-tauri/target/`, `backups/`(단계별 zip 스냅샷).

## 노트북에서 알아 둘 것
- 확인 스크립트는 WSL 배포판과 Git Bash가 있어야 전 항목이 돈다(WSL이 없으면 그 항목은 건너뜀). `node`가 필요한 테스트가 있다.
- `cargo test`의 실제 셸 테스트는 PowerShell·cmd·Git Bash가 설치돼 있어야 통과한다.
- 작업 데이터(프로젝트·세션 목록)는 PC마다 따로이며 git에 담기지 않는다.

## 꼭 지킬 것
- git 명령은 사용자가 지시할 때만. 프로젝트 루트의 `.git`은 지우지 않는다.
- 사용자의 프로젝트 파일(SVN 저장소)은 수정하지 않는다.
- 8단계(모바일)는 시작 전에 확인받는다.

## 아직 확인하지 못한 것
- 실제 키보드의 한글 조합 입력, 마우스 복사·붙여넣기, NSIS 설치 파일.
- PowerShell 7, bash가 없는 WSL 배포판, 폴더 선택 창에서 실제로 고르기(열림만 확인).
- 실제 Claude Code·Codex에 첫 지시가 전달되는지(가짜 프로그램으로만 확인). 앱을 두 번 열었을 때의 화면.
