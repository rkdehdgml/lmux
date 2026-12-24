# 인수인계 (최신 상태만)

이 파일에는 **지금 상태 하나만** 둔다. 새 상태를 쓰면 이 절을 고쳐 쓰고, 지난 내용은 `docs/archive/handoff-history.md` 맨 아래에 옮긴다. 문서 목차는 `docs/index.md`.

## 최신 상태 (2026-12-24 오후. 0.3.3까지 커밋·푸시함)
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

**남긴 것**
- 휴대폰 연결은 이번에 시험하지 않았다(사용자 지시).
- `Interrupt` 훅이 없는 옛 Claude Code(이 노트북 2.1.178)는 Esc로 멈춰도 "작업 중"으로 남을 수 있다.
- 사용자 확인 단계에서 되돌리려면 홈이 아니라 터미널에서 앞 단계를 다시 시작한다.
- 에이전트 단계는 한 흐름에 8개까지다.
- `scripts/e2e`는 화면 틀이 바뀌어 다시 맞춰야 한다.
- 디자인에서 남긴 것(테마 덮어쓰기 규칙 정리 등)과 알려진 한계는 `docs/archive/handoff-history.md`의 마지막 절에 있다.

**검토 방식**: 옆에 띄운 Codex 세션에 읽기 전용으로 맡기고, 전송 전후 해시를 `scripts/file-hashes.py`로 비교한다. Rust 시험은 `cargo test ... -- --test-threads=4`로 돌린다(기본값은 바쁜 PC에서 시간 초과로 실패한다). 빌드·시험은 **한 번에 하나씩**(동시에 돌리면 conhost R6016 충돌).
시험용 가짜 에이전트는 `scripts/fake-agent/`(채팅). `LMUX_CHAT_CLAUDE`·`LMUX_CHAT_CODEX`로 지정한다.

## 다른 PC에서 시작
1. `git pull`(처음이면 `git clone https://github.com/rkdehdgml/lmux.git`)
2. `npm ci` → `npm test` → `cargo test --manifest-path src-tauri/Cargo.toml --lib` → `npx tauri build`
3. 설치 파일: `src-tauri/target/release/bundle/nsis/Lmux_<버전>_x64-setup.exe`. 설치하면 실행 중인 세션이 모두 종료된다.
- 빌드·프런트 시험은 **Windows에서** 돌린다(WSL의 `node_modules`에는 Linux 바인딩이 없다).
- Lmux 세션 안에서 `cargo test`를 돌릴 때는 `LMUX_SESSION_ID`·`LMUX_CLI`를 지운다(`control::env` 시험이 실패한다).
- WSL 세션 분할에는 배포판에 `tmux`·`socat`이 필요하다. 도구는 `docs/tooling.md`.
- `lmux-cli` 스킬 원본은 `skills/lmux-cli/SKILL.md`(앱의 설정 > 스킬에서도 설치된다).

**Claude에게 처음 할 말**: "CLAUDE.md와 docs/handoff.md를 읽고 '먼저 할 일' 1번부터 이어서 하자. git 명령은 내가 지시할 때만."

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
