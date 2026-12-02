# WSL tmux 화면 분할 설계

> **For agentic workers:** 이 설계를 구현할 때 `superpowers:writing-plans`로 계획을 먼저 세운 뒤 진행하세요.

**목표:** Lmux의 WSL 세션 패널을 tmux pane으로 1:1 매핑하여, 같은 프로젝트의 여러 패널이 단일 tmux window 안에서 `swap-pane`, `join-pane` 등 tmux 조작을 쓸 수 있게 한다.

**채택 방식:** `tmux pipe-pane -IO` + socat 소켓 중계. 각 Lmux 패널은 tmux pane의 출력만(경계선·상태바 없이) 표시한다.

**기술 스택:** Rust (Tauri 2 백엔드), ConPTY, WSL socat/tmux

**Spec:** 이 문서가 spec.

---

## 전역 제약

- PowerShell, Git Bash, cmd 세션은 변경 없음
- socat · tmux 는 WSL 배포판에 미리 설치되어 있어야 함 (`apt install tmux socat`)
- Lmux UI의 최대 4패널 한도는 그대로 (tmux pane 수도 같이 제한됨)
- 기존 ConPTY 모델 유지 — socat이 ConPTY 안에서 구동됨
- worktree 세션도 같은 tmux 세션에 속함 (pane 추가 방식 동일)

## 검토 초점 (Review Focus)

1. **socat 연결 타이밍**: pipe-pane socat이 아직 소켓을 열기 전에 ConPTY socat이 연결 시도 → `UNIX-CONNECT:{sock},retry=5,interval=0.2` 로 재시도
2. **tmux 창 크기 vs Lmux 패널 크기 불일치**: pane 2개가 각각 다른 크기일 때 tmux 레이아웃 충돌 → 창 전체 크기를 최대로 설정, pane 크기는 허용 오차 허용
3. **Lmux 재시작 시 소켓 파일 잔존**: `/tmp/lmux/{proj}/{pane}.sock`이 남아 있어 socat이 `already in use` 오류 → `unlink=1` 옵션 또는 소켓 파일 삭제 후 재생성
4. **`stty raw` 미적용 시 Ctrl+C가 ConPTY에서 SIGINT로 처리**: ConPTY 프로세스(bash)가 socat 실행 전 `stty raw -echo` 적용 필수
5. **WSL 배포판이 다른 세션**: 같은 프로젝트라도 배포판이 다르면 별도 tmux 서버 → 프로젝트 × 배포판 단위로 tmux 세션 이름 구분

---

## 목표·비목표·안티목표

### 목표
- WSL 세션은 프로젝트별 tmux 세션(이름 `lmux-{proj_id}`)의 pane으로 실행
- 각 Lmux 패널 = tmux pane 1개. 경계선/상태바 없이 그 pane 출력만 표시
- Lmux 분할 → 같은 tmux 창에 pane 추가
- Lmux 패널 닫기 → 해당 tmux pane 종료
- Lmux 재시작 시 살아있는 tmux pane에 재연결
- WSL + 에이전트 세션(Claude·Codex) 정상 동작

### 비목표
- tmux 설정 UI (prefix 키 변경, 테마 등)
- tmux window 여러 개 사용 (창 하나에 최대 4 pane)
- tmux 자동 설치
- 외부 `tmux attach` 중 Lmux 동시 연결 (알려진 한계)

### 안티목표
- tmux 경계선/상태바가 Lmux 패널 안에 렌더링되면 안 됨
- socat을 패키지 매니저 없이 직접 빌드하거나 번들링하지 않음

---

## 아키텍처

### 데이터 흐름

```
xterm.js 키보드 입력
  → Tauri 이벤트 → Lmux 백엔드 → ConPTY PTY master (write)
    → wsl.exe bash -c 'stty raw -echo; exec socat UNIX-CONNECT:{sock} -'
      → Unix socket /tmp/lmux/{proj}/{pane}.sock
        → tmux pipe-pane -IO socat UNIX-LISTEN:{sock},reuseaddr -
          → tmux pane PTY slave (stdin)

tmux pane 출력
  → tmux pane PTY master → pipe-pane -O
    → socat UNIX-LISTEN → 소켓 → socat UNIX-CONNECT
      → wsl.exe → ConPTY PTY slave (stdout)
        → Lmux 백엔드 → Tauri 이벤트 → xterm.js 렌더링
```

### 새 모듈: `src-tauri/src/wsl_tmux.rs`

| 함수 | 역할 |
|---|---|
| `session_name(project_id, distro)` | `lmux-{proj_id}-{distro_slug}` 반환 |
| `ensure_session(distro, name, cols, rows, workdir)` | 세션 없으면 생성 |
| `add_pane(distro, session_name, direction, cols, rows, workdir) → PaneInfo` | `split-window` + 중계 소켓 시작 |
| `remove_pane(distro, session_name, pane_index)` | pipe-pane 중단 + kill-pane |
| `kill_session(distro, session_name)` | 세션 전체 종료 |
| `resize_pane(distro, session_name, pane_index, cols, rows)` | `tmux resize-pane` 호출 |
| `send_keys(distro, session_name, pane_index, keys)` | 에이전트 명령 전송 |
| `list_panes(distro, session_name) → Vec<u32>` | 살아있는 pane 목록 (재연결용) |
| `check_tools(distro)` | tmux/socat 설치 확인 |

```rust
pub struct PaneInfo {
    pub pane_index: u32,
    pub sock_path: String,  // WSL 경로: /tmp/lmux/{proj}/{pane}.sock
}
```

### ConPTY 명령 변경

```rust
// 기존 (WSL 셸)
wsl.exe -d {distro} --cd {wsl_path} -- bash -l -c "exec bash"

// 변경 (tmux pane proxy)
wsl.exe -d {distro} -- bash -c "stty raw -echo; exec socat UNIX-CONNECT:{sock},retry=5,interval=0.2 -"
```

`stty raw -echo`: ConPTY 선 규율(line discipline)이 Ctrl+C를 SIGINT로 변환하기 전에 소켓으로 전달되도록 raw 모드 설정.

### Store 변경 (`src-tauri/src/store.rs`)

`SessionRecord`에 필드 추가:

```rust
/// WSL tmux 세션의 pane 번호. None이면 비-tmux 세션.
pub tmux_pane_index: Option<u32>,
/// "lmux-{proj_id}-{distro_slug}". tmux_pane_index와 항상 같이 채워짐.
pub tmux_session_name: Option<String>,
```

---

## 세션 생명주기

### 첫 WSL 세션 생성 (`workspace.rs begin_session`)

```
1. check_tools(distro) → tmux/socat 없으면 에러 반환
2. ensure_session(distro, session_name, cols, rows, wsl_workdir)
   → wsl -d {distro} -e tmux new-session -d -s {name} -x {cols} -y {rows} -c {wsl_workdir}
3. add_pane(distro, session_name, None /*첫 pane은 split 불필요*/, ...)
   → tmux pipe-pane -IO -t {name}:0.0
      'socat UNIX-LISTEN:{sock},reuseaddr,fork -'
   → PaneInfo { pane_index: 0, sock_path }
4. ConPTY 명령: wsl.exe -d {distro} -- bash -c 'stty raw -echo; exec socat UNIX-CONNECT:{sock},...'
5. 에이전트 세션이면:
   → send_keys(distro, session_name, 0, agent_startup_cmd)
6. Store에 tmux_pane_index=0, tmux_session_name 저장
```

### 추가 WSL 세션 (같은 프로젝트 분할)

```
1. check_tools, ensure_session (이미 있으면 no-op)
2. add_pane(distro, session_name, direction)
   → tmux split-window -{h|v} -t {name}:0 -P -F '#{pane_index}'
   → pipe-pane 중계 설정
   → PaneInfo { pane_index: N, sock_path }
3. ConPTY 생성 + 에이전트 명령 전송 (동일)
4. Store 저장 (tmux_pane_index=N)
```

### 세션 닫기 (`finish_session` 롤백 / 삭제)

```
1. tmux pipe-pane -t {name}:0.{idx}  (중계 끊기, 인수 없으면 중단)
2. tmux kill-pane -t {name}:0.{idx}
3. /tmp/lmux/{proj}/{idx}.sock 삭제
4. 프로젝트의 마지막 WSL 세션이면 kill_session
```

### Lmux 재시작 시 재연결 (`workspace.rs launch`)

```
1. session.tmux_pane_index가 Some이면 tmux 재연결 경로 진입
2. list_panes(distro, session_name) → 살아있는 pane 목록
3. 목록에 pane_index 있음:
   → 소켓 파일 삭제 (잔존 파일 정리)
   → add_pane의 pipe-pane 중계만 재설정
   → ConPTY 재생성 (socat UNIX-CONNECT)
4. 목록에 없음 (pane이 죽음):
   → ensure_session으로 pane 새로 추가 (기존 세션 있으면 세션은 유지)
   → 에이전트 명령 재전송은 하지 않음 (D31 원칙: 첫 지시는 한 번만)
```

---

## 에이전트 명령 전송 방식 변경

기존: `LMUX_CMD` 환경변수 → WSL bash 로그인 셸이 `.bashrc` 등에서 읽어 실행

변경: `tmux send-keys`로 직접 전송. tmux pane의 bash에 명령줄을 그대로 입력.

```rust
// workspace.rs launch() WSL + 에이전트 경로
let cmd = build_wsl_agent_command(&session, &project);  // 기존 agent.rs 활용
wsl_tmux::send_keys(distro, &session_name, pane_index, &cmd)?;
```

**전송 방식:** `tmux send-keys -t {target} -l {cmd}` + 별도 `tmux send-keys -t {target} Enter`
`-l` 플래그: 문자열을 tmux 키바인딩 해석 없이 그대로 타이핑. 경로 안의 특수문자(`$`, `` ` `` 등) 오해 방지.

환경변수(`LMUX_SESSION_ID`, `LMUX_CLI`)는 명령줄 앞에 `export VAR=val; ` 형태로 붙여 전송.
훅 설정 파일(`--settings /mnt/c/.../hooks/{id}.json`)은 기존과 동일하게 WSL 경로 변환 후 전달.

**pane index 취득:** `tmux split-window -P -F '#{pane_index}'`의 출력을 파싱.
pane이 삭제돼도 번호는 재사용하지 않음 → Store의 `tmux_pane_index`와 1:1 대응 보장.

---

## 크기 관리

tmux window 크기 = 프로젝트 첫 세션의 ConPTY 크기로 초기화.
이후 각 pane 리사이즈 시 `tmux resize-pane`으로 개별 조정.

**알려진 한계:** 같은 창의 여러 pane 크기 합이 창 전체 크기를 초과하면 tmux가 레이아웃을 자체 조정하므로 Lmux 패널 크기와 완전히 일치하지 않을 수 있음. MVP에서는 허용.

---

## 오류 처리

| 상황 | 처리 |
|---|---|
| tmux 미설치 | "WSL에 tmux가 없습니다. `sudo apt install tmux socat`" 에러로 세션 생성 실패 |
| socat 미설치 | 위와 동일 메시지 |
| pipe-pane 소켓 연결 실패 | ConPTY에 에러 출력, 세션 생성 실패로 롤백 |
| 중계 socat 비정상 종료 | MVP에서는 자동 재시작 없음; 세션 재시작으로 복구 |
| tmux 세션 충돌 (`already exists`) | `new-session -A`(`-A`: 있으면 연결)으로 방지 |

---

## 알려진 한계 (변경 없음)

- 외부 `tmux attach`와 Lmux 동시 연결 시 키보드 입력 충돌
- WSL 배포판이 다른 패널은 별도 tmux 서버라서 pane 간 조작 불가
- 중계 비정상 종료 시 자동 재시작 없음 (MVP 이후 개선)

---

## 파일별 변경 범위

| 파일 | 변경 |
|---|---|
| `src-tauri/src/wsl_tmux.rs` | **신규** (~350줄) |
| `src-tauri/src/workspace.rs` | `begin_session`, `finish_session`, `launch` WSL 경로 분기 (~+80줄) |
| `src-tauri/src/store.rs` | `SessionRecord`에 필드 2개 추가, 직렬화 호환 |
| `src-tauri/src/shell.rs` | WSL ConPTY 명령 빌더 추가 (socat proxy) |
| `src-tauri/src/agent.rs` | WSL 에이전트 명령 문자열 반환 함수 추가 |
| `src-tauri/Cargo.toml` | 추가 의존성 없음 (wsl.exe 호출로 처리) |
| `scripts/e2e/wsl-tmux.sh` | **신규** E2E 확인 스크립트 |
