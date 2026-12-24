<p align="center">
  <img src="docs/images/header.svg" alt="Lmux — 에이전트는 여럿, 창은 하나" width="100%" />
</p>

<p align="center">
  <b>한국어</b> · <a href="docs/README.en.md">English</a>
</p>

**Lmux(엘묵스)** 는 Windows용 AI 코딩 에이전트 멀티플렉서입니다.
Claude Code와 Codex, 평소 쓰던 셸을 한 창에 나란히 띄우고, 지금 누가 일하고 있고 누가 내 답을 기다리는지 한눈에 봅니다.

![네 개의 세션을 한 창에 나눠 띄운 Lmux](docs/images/main.png)

<p align="center">
  <a href="#하루를-이렇게-씁니다">사용 흐름</a> ·
  <a href="#손에-익히면-좋은-키">단축키</a> ·
  <a href="#직접-빌드하기">빌드</a> ·
  <a href="#에이전트가-에이전트를-부를-때">lmuxctl</a> ·
  <a href="#아직-안-되는-것">아직 안 되는 것</a>
</p>

## 하루를 이렇게 씁니다

### ① 띄운다

프로젝트를 고르고 셸과 에이전트를 정하면 그 폴더에서 바로 시작합니다.
PowerShell 7, Git Bash, cmd, WSL을 지원하고, 에이전트 없이 셸만 열어도 됩니다.

<p align="center"><img src="docs/images/new-session.png" alt="프로젝트, 셸, 에이전트를 고르는 새 세션 창" width="820" /></p>

### ② 나란히 본다

최대 8칸까지 나눕니다. 세션을 끌어다 원하는 칸에 놓고, 자주 쓰는 배치는 저장해 두었다가 다시 부르세요.
Claude 세션은 훅으로 상태와 컨텍스트 사용률을 읽어 옵니다. 승인을 기다리거나 비정상 종료된 세션은 상단의 **확인 필요**에 모입니다.

> [!NOTE]
> **확인 필요**에는 승인 단추가 없습니다. 내용을 보지 않고 승인하는 일이 없도록 그 세션으로 데려다주기만 합니다.

세션이 많아지면 <kbd>Ctrl</kbd>+<kbd>K</kbd>로 세션과 명령을 한 번에 찾습니다.

<p align="center"><img src="docs/images/find.png" alt="Ctrl+K로 여는 통합 찾기" width="820" /></p>

### ③ 고친 것을 확인하고 커밋한다

에이전트가 바꾼 파일과 diff를 앱 안에서 보고, **체크한 파일만** 커밋합니다. Git과 SVN을 모두 지원합니다.
두 세션이 같은 파일을 고치면 경고합니다.

<p align="center"><img src="docs/images/changes.png" alt="변경된 파일과 diff, 커밋 메시지를 보여 주는 변경 사항 화면" width="820" /></p>

### ④ 반복되는 흐름은 묶어 둔다

"계획은 Claude, 검토는 Codex, 마지막은 내가 확인"처럼 늘 하던 순서를 워크플로로 그려 두세요.
시작하면 단계마다 세션이 하나씩 열려 한 화면에 묶입니다. 검토에서 걸리면 앞 단계로 되돌리는 선도 그릴 수 있습니다.

<p align="center"><img src="docs/images/workflow.png" alt="계획, 구현, 교차 검토, 사용자 확인 단계를 이은 워크플로 편집 화면" width="820" /></p>

> [!IMPORTANT]
> Lmux는 다음 단계를 스스로 실행하지 않습니다. 예약 실행도 없습니다. 시작과 확인은 늘 사람이 합니다.

## 그 밖에

- **사용량** — Claude와 Codex 계정의 5시간·주간 사용량을 상단에서 확인
- **계정** — 여러 계정을 등록해 전환하고, Claude 세션마다 다른 계정을 지정
- **옵시디언** — 홈에서 보관함의 노트를 읽고 편집
- **WSL** — tmux로 연결해 Lmux를 닫아도 세션 유지
- **트레이** — 창을 닫아도 세션은 계속 실행

### 세 가지 색

| 다크 | 라이트 | 핑크 |
|:---:|:---:|:---:|
| ![다크 테마](docs/images/theme-dark.png) | ![라이트 테마](docs/images/theme-light.png) | ![핑크 테마](docs/images/theme-pink.png) |

<sub>모든 화면은 Lmux 0.3.0을 데모 프로젝트로 실행해 찍었습니다. 맨 위 머리 그림만 따로 그렸습니다.</sub>

## 손에 익히면 좋은 키

| 하고 싶은 일 | 키 |
|---|---|
| 세션 · 명령 찾기 | <kbd>Ctrl</kbd>+<kbd>K</kbd> |
| 새 세션 | <kbd>Ctrl</kbd>+<kbd>N</kbd> |
| 승인을 기다리는 세션으로 가기 | <kbd>Ctrl</kbd>+<kbd>J</kbd> |
| 오른쪽 / 아래로 나누기 | <kbd>Ctrl</kbd>+<kbd>\\</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>\\</kbd> |
| 1~8번 칸으로 이동 | <kbd>Ctrl</kbd>+<kbd>1</kbd> ~ <kbd>8</kbd> |
| 지금 칸 크게 보기 | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> |
| 변경 사항 · 커밋 | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>G</kbd> |

<kbd>Ctrl</kbd>+<kbd>K</kbd>, <kbd>N</kbd>, <kbd>J</kbd>는 터미널에 초점이 있으면 터미널로 갑니다. <kbd>Ctrl</kbd>+<kbd>F6</kbd>으로 터미널에서 나온 뒤 누르세요. 전체 목록은 **설정 > 단축키**에 있습니다.

## 설치와 업데이트

설치 파일은 [Releases](https://github.com/rkdehdgml/lmux/releases)에 올립니다. 아직 없으면 아래처럼 직접 빌드하세요.

0.3.4부터는 새 버전이 나오면 뒤에서 내려받아 두었다가 다음에 켤 때 설치합니다. **설정 > 정보 · 업데이트**에서 바로 확인하거나 설치하고, 자동 업데이트를 끌 수 있습니다.

## 직접 빌드하기

**준비물** — Windows 10/11(x64), Node.js 24.15 이상(24.x), Rust 1.90 이상, [Visual Studio Build Tools 2022](https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio-2022)(C++ 데스크톱 워크로드), [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/)(Windows 11에는 기본 포함)

```powershell
git clone https://github.com/rkdehdgml/lmux.git
cd lmux
npm ci
npx tauri build
```

설치 파일은 `src-tauri/target/release/bundle/nsis/`에 생깁니다. 개발 중에는 `npm run tauri dev`로 실행하세요.

<details>
<summary><b>쓰는 기능에 따라 더 필요한 것</b></summary>

| 기능 | 필요한 것 |
|---|---|
| Claude 세션 | [Claude Code](https://claude.ai/code) (`claude`) |
| Codex 세션 | [Codex CLI](https://github.com/openai/codex) (`codex`) |
| 변경 사항 · 커밋 | `git` 또는 `svn` |
| WSL 세션 | 배포판 안에 `tmux`, `socat` |

</details>

<details>
<summary><b>시험 돌리기</b></summary>

```powershell
npm test
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

</details>

## 에이전트가 에이전트를 부를 때

Lmux 안의 Claude는 `lmuxctl`로 옆 칸의 Codex에게 일을 맡기고 결과를 읽을 수 있습니다.

```powershell
lmuxctl sessions    # 지금 떠 있는 세션 보기
lmuxctl help        # screen · send · wait · spawn 등 전체 사용법
```

- 제어할 수 있는 것은 Lmux에서 **Claude·Codex 에이전트로 띄운 세션**뿐입니다.
- 서버는 `127.0.0.1`에서만 열리고 토큰이 있어야 합니다.
- 상대가 쉬고 있을 때만 지시를 보내고, 승인 대기 중이면 보내지 않습니다.

Claude에게 사용법을 알려 주려면 **설정 > 스킬**에서 `lmux-cli` 스킬을 설치하세요. 내용은 [`SKILL.md`](skills/lmux-cli/SKILL.md)에 있습니다.

## 아직 안 되는 것

- **휴대폰 접속** — 서버와 화면은 있지만 TLS 연결이 끝나지 않아 QR 코드로 연결할 수 없습니다. 완성되면 [Tailscale](https://tailscale.com) 사설망 안에서만 접속하게 됩니다.
- **Codex 알림** — Codex 세션은 작업 완료와 승인 대기를 PC 알림으로 알려 주지 않습니다.

## 만든 재료

[Tauri 2](https://tauri.app) · Rust · portable-pty(ConPTY) · React 19 · TypeScript · [xterm.js](https://xtermjs.org) · Noto Sans KR · JetBrains Mono

설계 결정과 작업 기록은 [`docs/`](docs/index.md)에 있습니다.

[MIT 라이선스](LICENSE)
