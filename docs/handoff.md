# 다른 PC에서 이어서 작업하기

## 지금 상태 (2026-11-30 갱신, 아래 "2026-12-01 저녁 갱신"이 최신)
- **1~9단계 구현 완료**(4~9단계는 다른 세션에서 구현해 푸시). 2026-11-30 작업은 아래 커밋에 있다.
  - `60f70a3` Claude 구독 한도 표시(statusLine `rate_limits`), 훅 URL에 이벤트명, 사이드바 프로젝트→세션 트리, 아이콘 교체, ACL 누락 수정
  - `efcfa2b` 트레이 아이콘 중복 제거, 터미널 이미지 붙여넣기(Alt+V)
- 결정 기록은 `docs/decisions.md` D52~D57. 단계별 진행은 `docs/progress.md`.
- 검증 상태: vitest 83개, cargo test 190개 통과. 실제 앱 e2e(`scripts/e2e/stage-4.sh`가 stage-2·3을 이어서 실행, `paste-image.sh`)는 통과했으나 **stage-3은 PC 부하가 있으면 간헐적으로 실패**한다(타이밍). 실패하면 Lmux가 모두 꺼져 있는지 확인하고 다시 돌린다.

## 2026-12-01 저녁 갱신: 이어받기·worktree·Enter 수정 (집에서 이어서)
**한 일(구현·검증 완료, 이 커밋에 포함)**
- 대화 이어받기(D71): Claude는 `Stop` 훅의 `session_id`를 저장해 `claude --resume`, Codex는 `~/.codex/sessions`의 기록 파일에서 **생성 시각·같은 폴더·후보 1개**일 때만 ID를 저장해 `codex resume`. 코드 `agent.rs`(`resume_line`), `codex_resume.rs`, `lib.rs`(`watch_codex_conversation`).
- 프로젝트별 worktree 방식(D72, D74): `session_worktree.rs`, `workspace.rs`(`begin_session`·`finish_session`·`worktree_cleanup`), `store.rs`(`worktree_allowed`), 프런트 `NewProject.tsx`(체크박스)·`Sidebar.tsx`(`WT` 단추)·`ChangesPanel.tsx`(작업 폴더 선택).
- `lmuxctl send` Enter 수정(D73): 붙여넣은 뒤 재확인 루프, Codex의 `[Pasted Content N chars]` 인식. **앱 안(제어 서버) 수정이라 설치본에는 재설치 후 적용**된다.
- 검증: cargo test 346, vitest 103, `tsc` 통과. 실제 앱(테스트용 앱 ID로 따로 빌드, `E2E_TARGET` 필요): `scripts/e2e/resume.sh`(`AGENT=claude|codex`), `worktree.sh`(16항목), `send-long.sh`(1039·1483자) 통과.
- 교차검증: Codex 4차까지 진행(`docs/reviews/resume-worktree.md`, `round3-brief.md`, `round4-brief.md`). **4차의 일부는 시간이 없어 반영 안 했다** — 아래 "남은 일".

**남은 일(우선순위 순)**
1. 4차 Codex 지적 중 미반영: ① [높음, 결정 필요] 아주 긴 붙여넣기 표식(`[Pasted Content…]`)만 보고 자동 Enter를 보내는 것 — 붙여넣기 전 표식이 없을 때만 인정하도록 줄였지만 "현재 붙여넣기와 연결된 신호"는 아님. 안전을 더 높이면 긴 지시에서 자동 Enter를 포기해야 함(사용자 판단). ② Codex 감시 스레드가 자연 종료한 실행을 `running()`으로 못 거름(`session.rs:290,425`). ③ 숨김 세션 롤백이 `finish_session` 안(잠금 안)에서 Git 정리. ④ e2e가 "이번 실행이 띄운 PID"만 닫도록 더 엄격히.
2. **4차 수정(host.rs 시작 실패 시 폴더 정리, 저장 임계 구역 재확인, diff 요청 번호, e2e 사전 점검) 이후 Codex 재검증은 아직 안 했다.** 5차를 돌려 높음·중간이 없을 때까지 반복(프로젝트 규칙).
3. 설치본 재설치: 설치본(`%LOCALAPPDATA%\Lmux`)은 아직 옛 버전이다. 설치 파일은 `src-tauri/target/release/bundle/nsis/Lmux_0.1.0_x64-setup.exe`(git에 없음, `npx tauri build`로 만든다). **설치하면 실행 중인 Lmux와 그 안의 Claude·Codex 세션이 모두 종료**되므로 진행 중인 작업이 없을 때 한다. 옛 세션은 대화 ID가 저장돼 있지 않아 새 대화로 시작한다.
4. **다음 단계: WSL에서 tmux로 화면 분할**(사용자 요청 2026-12-01, "현재 작업이 모두 이상 없으면 다음 단계"). 아직 설계도 시작 안 했다. superpowers 브레인스토밍부터.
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
