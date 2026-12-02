# WSL tmux 화면 분할 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** WSL 세션 패널을 tmux pane에 1:1 매핑하여 같은 프로젝트의 여러 패널이 단일 tmux window 안에서 `swap-pane`, `join-pane` 등 tmux 조작을 쓸 수 있게 한다.

**Architecture:** ConPTY는 `wsl.exe … bash -c "stty raw -echo; exec socat UNIX-CONNECT:{sock} -"`로 socat 중계자 역할을 하고, WSL 안의 `tmux pipe-pane -IO`가 그 소켓과 tmux pane PTY를 연결하는 양방향 중계를 맡는다. 에이전트 명령은 `tmux send-keys -l`로 직접 tmux pane에 전달한다.

**Tech Stack:** Rust (Tauri 2 백엔드), ConPTY(portable-pty), wsl.exe 서브프로세스, tmux/socat (WSL 안에 미리 설치)

**Spec:** `docs/superpowers/specs/2026-12-02-wsl-tmux-pane-design.md`

## Global Constraints

- PowerShell, Git Bash, cmd 세션은 변경 없음 — WSL 세션(`session.shell.starts_with("wsl:")`)에만 tmux 경로 적용
- socat · tmux는 WSL 배포판에 미리 설치되어 있어야 함 (`apt install tmux socat`)
- Lmux UI 최대 4패널 한도 그대로 (tmux pane 수도 같이 제한됨)
- tmux pane_index는 삭제 후 재사용하지 않음 → Store의 `tmux_pane_index`와 1:1 보장
- tmux 세션 이름: `lmux-{proj_id}-{distro_slug}` 형식
- socat 소켓: `/tmp/lmux/{project_id}/{pane_index}.sock` (WSL 경로)
- worktree 세션도 동일 tmux 세션에 속함
- `git` 명령은 사용자가 지시할 때만 — 계획 실행 시 커밋하지 않음

## Review Focus

1. **socat 연결 타이밍**: pipe-pane 소켓이 열리기 전에 ConPTY socat이 연결 시도 → `UNIX-CONNECT:{sock},retry=5,interval=0.2` 재시도 커버. Task 3 테스트: `wsl_socat_proxy` 명령 인수에 `retry=5,interval=0.2` 포함 확인.
2. **sock 파일 잔존 (Lmux 재시작 시)**: 이전 `/tmp/lmux/{proj}/{pane}.sock`이 남아 socat `already in use` → `add_pane`은 pipe-pane 실행 전에 소켓 파일을 삭제. Task 1 테스트: `add_pane`에 해당하는 `prepare_sock` 함수가 `rm -f {sock}`을 wsl.exe 호출에 포함하는지 확인.
3. **Windows 프로젝트 경로 변환**: `C:\Users\...` 경로가 WSL 작업 디렉터리로 쓰일 때 `/mnt/c/...`로 변환 필요. Task 4 테스트: `project_to_wsl_path("C:\\Users\\foo", "Ubuntu")` = `"/mnt/c/Users/foo"`.
4. **두 번째 패널 pane 생성**: 프로젝트에 이미 tmux pane이 있으면 `split-window`로 추가, 없으면 pane 0 재사용. Task 4 테스트: `already_has_panes=true` 경로에서 `add_pane`이 `split-window` 호출 포함 여부.
5. **tmux 세션 충돌 (`already exists`)**: `ensure_session`에서 `-A` 플래그로 방지. Task 1 테스트: `ensure_session` 명령 인수에 `-A` 포함 확인.

---

## File Map

| 파일 | 역할 |
|---|---|
| **NEW** `src-tauri/src/wsl_tmux.rs` | wsl.exe 서브프로세스로 tmux를 제어하는 모든 함수 |
| `src-tauri/src/store.rs` | `SessionRecord`에 필드 2개 + `set_session_tmux` 메서드 추가 |
| `src-tauri/src/shell.rs` | `wsl_socat_proxy()` ConPTY 명령 빌더 추가 |
| `src-tauri/src/workspace.rs` | `begin_session` WSL 경로, `Launch` 구조체 확장, `launch()` WSL+tmux 분기 |
| `src-tauri/src/lib.rs` | `start_session`에서 socat proxy 사용 + `send_keys` 에이전트 명령 전달 |
| `src-tauri/src/workspace.rs` (Task 6) | `launch()` 재연결 경로, `finish_session` tmux 롤백, resize 메서드 |
| **NEW** `scripts/e2e/wsl-tmux.sh` | E2E 확인 스크립트 |

---

### Task 1: wsl_tmux.rs — WSL→tmux bridge 모듈 신규

**Files:**
- Create: `src-tauri/src/wsl_tmux.rs`

**Interfaces:**
- Produces:
  - `pub struct PaneInfo { pub pane_index: u32, pub sock_path: String }`
  - `pub enum SplitDir { Horizontal, Vertical }`
  - `pub fn session_name(project_id: &str, distro: &str) -> String`
  - `pub fn sock_path(project_id: &str, pane_index: u32) -> String`
  - `pub fn check_tools(distro: &str) -> Result<(), String>`
  - `pub fn ensure_session(distro: &str, name: &str, cols: u16, rows: u16, workdir: &str) -> Result<(), String>`
  - `pub fn add_pane(distro: &str, session_name: &str, project_id: &str, split: Option<SplitDir>) -> Result<PaneInfo, String>`
  - `pub fn remove_pane(distro: &str, session_name: &str, pane_index: u32, project_id: &str) -> Result<(), String>`
  - `pub fn kill_session(distro: &str, session_name: &str) -> Result<(), String>`
  - `pub fn resize_pane(distro: &str, session_name: &str, pane_index: u32, cols: u16, rows: u16) -> Result<(), String>`
  - `pub fn send_keys(distro: &str, session_name: &str, pane_index: u32, keys: &str) -> Result<(), String>`
  - `pub fn list_panes(distro: &str, session_name: &str) -> Result<Vec<u32>, String>`

- [ ] **Step 1: 실패하는 단위 테스트 작성**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_name_slugifies_distro() {
        assert_eq!(session_name("proj1", "Ubuntu"), "lmux-proj1-ubuntu");
        assert_eq!(session_name("p", "Ubuntu 22.04"), "lmux-p-ubuntu-22-04");
    }
    #[test]
    fn sock_path_uses_project_and_pane() {
        assert_eq!(sock_path("abc", 0), "/tmp/lmux/abc/0.sock");
        assert_eq!(sock_path("abc", 3), "/tmp/lmux/abc/3.sock");
    }
    #[test]
    fn ensure_session_command_has_A_flag() {
        // wsl_command_args 헬퍼(내부)를 쓰거나 직접 확인
        let args = ensure_session_args("Ubuntu", "lmux-p-ubuntu", 220, 50, "/home/user");
        assert!(args.contains(&"-A"), "must use -A to avoid duplicate-session error");
        assert!(args.contains(&"-d"), "must detach");
    }
    #[test]
    fn add_pane_first_pane_does_not_split() {
        let cmds = add_pane_commands("Ubuntu", "lmux-p", "proj1", None);
        assert!(cmds.iter().any(|c| c.contains("pipe-pane")), "must set up pipe-pane");
        assert!(!cmds.iter().any(|c| c.contains("split-window")), "first pane must not split");
    }
    #[test]
    fn add_pane_second_pane_splits() {
        let cmds = add_pane_commands("Ubuntu", "lmux-p", "proj1", Some(SplitDir::Vertical));
        assert!(cmds.iter().any(|c| c.contains("split-window")), "must split-window");
        assert!(cmds.iter().any(|c| c.contains("pipe-pane")), "must set up pipe-pane");
    }
    #[test]
    fn add_pane_deletes_sock_before_pipe_pane() {
        // sock 파일 삭제가 pipe-pane보다 먼저 오는지 확인
        let cmds = add_pane_commands("Ubuntu", "lmux-p", "proj1", None);
        let rm_pos = cmds.iter().position(|c| c.contains("rm -f")).unwrap();
        let pipe_pos = cmds.iter().position(|c| c.contains("pipe-pane")).unwrap();
        assert!(rm_pos < pipe_pos, "rm -f sock must precede pipe-pane");
    }
    #[test]
    fn send_keys_sends_literal_then_enter() {
        let cmds = send_keys_commands("Ubuntu", "sess", 2, "claude");
        assert!(cmds[0].contains("-l"), "first send-keys must use -l literal flag");
        assert!(cmds[1].contains("Enter"), "second send-keys must send Enter");
    }
}
```

- [ ] **Step 2: 테스트 실행 — 모두 FAIL 확인**

`cd src-tauri && cargo test wsl_tmux::tests -- --nocapture`
Expected: compile error (module not found)

- [ ] **Step 3: `src-tauri/src/wsl_tmux.rs` 구현**

내부 헬퍼 `wsl_run(distro: &str, args: &[&str]) -> Command` — `wsl.exe -d {distro} --exec ...` 패턴.

`add_pane_commands` 등 테스트용 헬퍼는 `#[cfg(test)]` 블록에 넣거나 별도 `args_for_*` 함수로 추출하여 순수 함수 단위로 테스트 가능하게.

`add_pane`: `split.is_none()` → pane 0 사용; `split.is_some()` → `tmux split-window -{h|v} -P -F '#{pane_index}'` 출력 파싱 → pane_index N. 두 경우 모두 pipe-pane 전에 `rm -f {sock}`, `mkdir -p /tmp/lmux/{project_id}`.

`send_keys`: 두 번 호출 — `tmux send-keys -t {target} -l {keys}` 다음 `tmux send-keys -t {target} Enter`.

- [ ] **Step 4: `src-tauri/src/lib.rs`에 `mod wsl_tmux;` 추가**

- [ ] **Step 5: 테스트 실행 — 모두 PASS 확인**

`cargo test wsl_tmux::tests -- --nocapture`
Expected: PASS (wsl.exe 없이도 순수 함수 테스트만 실행됨)

- [ ] **Step 6: `cargo build` 통과 확인**

---

### Task 2: store.rs — SessionRecord tmux 필드 + set_session_tmux

**Files:**
- Modify: `src-tauri/src/store.rs`

**Interfaces:**
- Consumes: (없음)
- Produces:
  - `SessionRecord.tmux_pane_index: Option<u32>` (serde default)
  - `SessionRecord.tmux_session_name: Option<String>` (serde default)
  - `Store::set_session_tmux(session_id: &str, pane_index: u32, session_name: &str) -> Result<(), String>`

- [ ] **Step 1: 실패하는 단위 테스트 작성 (`store.rs` `#[cfg(test)]` 블록에 추가)**

```rust
#[test]
fn old_json_without_tmux_fields_deserializes_as_none() {
    let json = r#"{"id":"s1","projectId":"p1","name":"n","shell":"wsl:Ubuntu",
        "agent":"none","customCommand":"","agentSession":null,"worktreePath":null}"#;
    let rec: SessionRecord = serde_json::from_str(json).unwrap();
    assert_eq!(rec.tmux_pane_index, None);
    assert_eq!(rec.tmux_session_name, None);
}

#[test]
fn set_session_tmux_saves_both_fields() {
    let (mut ws, project, dir) = workspace("tmux-fields");
    let s = ws.create_session(&project, "n", "wsl:Ubuntu", Agent::None, "", "").unwrap();
    let saved = ws.store.state().sessions.iter().find(|x| x.id == s.id).unwrap().clone();
    assert_eq!(saved.tmux_pane_index, None);
    ws.store.set_session_tmux(&s.id, 0, "lmux-p-ubuntu").unwrap();
    let updated = ws.store.state().sessions.iter().find(|x| x.id == s.id).unwrap().clone();
    assert_eq!(updated.tmux_pane_index, Some(0));
    assert_eq!(updated.tmux_session_name.as_deref(), Some("lmux-p-ubuntu"));
    let _ = std::fs::remove_dir_all(dir);
}
```

- [ ] **Step 2: 테스트 실행 — FAIL 확인**

`cargo test store::tests::old_json_without_tmux_fields -- --nocapture`

- [ ] **Step 3: `SessionRecord`에 필드 2개 추가**

```rust
#[serde(default)]
pub tmux_pane_index: Option<u32>,
#[serde(default)]
pub tmux_session_name: Option<String>,
```

- [ ] **Step 4: `Store`에 `set_session_tmux` 메서드 추가**

기존 `set_session_worktree` 패턴 그대로 — `sessions.iter_mut().find(|s| s.id == id)` → 두 필드 업데이트 → `save()`.

- [ ] **Step 5: 테스트 실행 — PASS 확인**

`cargo test store::tests -- --nocapture`
Expected: 기존 테스트 포함 전부 PASS

- [ ] **Step 6: `cargo build` 통과 확인**

---

### Task 3: shell.rs — WSL socat proxy ConPTY 명령 빌더

**Files:**
- Modify: `src-tauri/src/shell.rs`

**Interfaces:**
- Consumes: `system32()` (기존 private 헬퍼)
- Produces:
  - `pub fn wsl_socat_proxy(distro: &str, sock_path: &str) -> CommandBuilder`

- [ ] **Step 1: 실패하는 단위 테스트 작성**

```rust
#[test]
fn wsl_socat_proxy_command_has_required_args() {
    // CommandBuilder는 args를 inspect할 수 없으므로 함수 반환 성공만 확인하고
    // 명령 문자열을 별도 헬퍼로 테스트한다.
    let script = socat_proxy_script("Ubuntu", "/tmp/lmux/p/0.sock");
    assert!(script.contains("stty raw -echo"), "must set raw mode");
    assert!(script.contains("socat UNIX-CONNECT:/tmp/lmux/p/0.sock"), "must connect to sock");
    assert!(script.contains("retry=5"), "must retry on connect");
    assert!(script.contains("interval=0.2"), "must set retry interval");
}
```

- [ ] **Step 2: 테스트 실행 — FAIL 확인**

`cargo test shell::tests::wsl_socat_proxy -- --nocapture`

- [ ] **Step 3: `wsl_socat_proxy` 구현**

```rust
pub(crate) fn socat_proxy_script(distro: &str, sock_path: &str) -> String {
    // 테스트용 순수 함수
    format!("stty raw -echo; exec socat UNIX-CONNECT:{sock_path},retry=5,interval=0.2 -")
}

pub fn wsl_socat_proxy(distro: &str, sock_path: &str) -> CommandBuilder {
    let script = socat_proxy_script(distro, sock_path);
    let mut cmd = CommandBuilder::new(system32("wsl.exe"));
    cmd.args(["-d", distro, "--", "bash", "-c", &script]);
    prepare_env(&mut cmd);
    cmd
}
```

`wsl_socat_proxy`는 `--cd`를 넘기지 않음 — socat 중계자는 작업 폴더가 필요 없음.

- [ ] **Step 4: 테스트 실행 — PASS 확인**

`cargo test shell::tests -- --nocapture`

- [ ] **Step 5: `cargo build` 통과 확인**

---

### Task 4: workspace.rs — WSL 세션 생성 시 tmux pane 셋업

**Files:**
- Modify: `src-tauri/src/workspace.rs`

**Interfaces:**
- Consumes:
  - `wsl_tmux::check_tools(distro) -> Result<(), String>` (Task 1)
  - `wsl_tmux::session_name(project_id, distro) -> String` (Task 1)
  - `wsl_tmux::ensure_session(distro, name, cols, rows, workdir) -> Result<(), String>` (Task 1)
  - `wsl_tmux::add_pane(distro, session_name, project_id, split) -> Result<PaneInfo, String>` (Task 1)
  - `store.set_session_tmux(id, pane_index, session_name)` (Task 2)
- Produces:
  - `Launch.tmux_sock_path: Option<String>` — 추가 필드
  - `Launch.tmux_startup: Option<TmuxStartup>` — 추가 필드 (`{ distro: String, session_name: String, pane_index: u32, cmd: String }`)
  - `Workspace::begin_session()` — WSL 세션에서 tmux pane 생성 + 저장
  - `Workspace::launch()` — WSL+tmux 세션에서 tmux 필드 채움

- [ ] **Step 1: 실패하는 단위 테스트 작성**

```rust
#[test]
fn project_to_wsl_path_converts_windows_path() {
    assert_eq!(
        project_to_wsl_path(r"C:\Users\foo\proj", "Ubuntu").unwrap(),
        "/mnt/c/Users/foo/proj"
    );
}

#[test]
fn project_to_wsl_path_passes_through_wsl_share_path() {
    let result = project_to_wsl_path(r"\\wsl$\Ubuntu\home\proj", "Ubuntu").unwrap();
    assert_eq!(result, "/home/proj");
}

#[test]
fn launch_populates_tmux_sock_path_for_tmux_session() {
    // Store에 tmux_pane_index=0, tmux_session_name="lmux-p-ubuntu"가 있는 세션을 직접 삽입
    let (mut ws, project, dir) = workspace("tmux-launch");
    let session = ws.create_session(&project, "n", "wsl:Ubuntu", Agent::None, "", "").unwrap();
    // 직접 tmux 정보 주입 (begin_session은 wsl.exe 없어 호출 불가)
    ws.store.set_session_tmux(&session.id, 0, "lmux-p-ubuntu").unwrap();
    let launch = ws.launch(&session.id).unwrap();
    assert!(launch.tmux_sock_path.is_some(), "tmux session must have sock_path");
    assert!(launch.tmux_sock_path.unwrap().ends_with("0.sock"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn launch_tmux_startup_has_agent_cmd_when_prompt_exists() {
    let (mut ws, project, dir) = workspace("tmux-agent");
    let session = ws.create_session(&project, "n", "wsl:Ubuntu", Agent::Claude, "", "fix it").unwrap();
    ws.store.set_session_tmux(&session.id, 2, "lmux-p-ubuntu").unwrap();
    let launch = ws.launch(&session.id).unwrap();
    let ts = launch.tmux_startup.unwrap();
    assert!(ts.cmd.contains("claude"), "agent cmd must include claude");
    assert!(ts.cmd.contains("fix it"), "agent cmd must include prompt");
    assert_eq!(ts.pane_index, 2);
    let _ = std::fs::remove_dir_all(dir);
}
```

- [ ] **Step 2: 테스트 실행 — FAIL 확인**

`cargo test workspace::tests::project_to_wsl -- --nocapture`

- [ ] **Step 3: `Launch` 구조체 확장**

```rust
pub struct TmuxStartup {
    pub distro: String,
    pub session_name: String,
    pub pane_index: u32,
    pub cmd: String,
}

pub struct Launch {
    pub shell: String,
    pub cwd: String,
    pub startup: Option<String>,
    pub tmux_sock_path: Option<String>,
    pub tmux_startup: Option<TmuxStartup>,
}
```

- [ ] **Step 4: `project_to_wsl_path(path: &str, distro: &str) -> Result<String, String>` 추가 (private)**

`path.starts_with(r"\\")` → `shell::wsl_path(path, distro)`, 그 외 → `windows_to_wsl_path(path)`.

- [ ] **Step 5: `begin_session`에 WSL 경로 추가**

`add_session` 성공 후, `session.shell.starts_with("wsl:")` 이면:
1. `distro = session.shell.strip_prefix("wsl:").unwrap()`
2. `wsl_tmux::check_tools(distro)?` — 실패 시 `store.remove_session(&session.id)` 후 Err 반환
3. `let session_name = wsl_tmux::session_name(&project.id, distro)`
4. `let wsl_workdir = project_to_wsl_path(&project_path, distro)?`
5. `wsl_tmux::ensure_session(distro, &session_name, 220, 50, &wsl_workdir)?`
6. `already_has_panes = store.state().sessions.iter().any(|s| s.project_id == project_id && s.tmux_pane_index.is_some())`
7. `let split = if already_has_panes { Some(wsl_tmux::SplitDir::Vertical) } else { None }`
8. `let pane_info = wsl_tmux::add_pane(distro, &session_name, &project.id, split)?`
9. `store.set_session_tmux(&session.id, pane_info.pane_index, &session_name)?`

에러 발생 시 `store.remove_session(&session.id)` 항상 호출 (early return 전).

`project_path`는 `store.state().projects.iter().find(|p| p.id == project_id).map(|p| p.path.clone()).unwrap_or_default()`.

- [ ] **Step 6: `launch()`에 WSL+tmux 분기 추가**

`session.tmux_pane_index`가 `Some(pane_index)`이면:
- `Launch.tmux_sock_path = Some(wsl_tmux::sock_path(&session.project_id, pane_index))`
- `Launch.cwd`는 기존 로직 유지 (worktree_path 또는 project.path)
- `Launch.startup = None` (socat 중계자에게는 startup 타이핑 없음)
- 에이전트 명령이 있으면(prompt 또는 resume):
  - `distro = session.shell.strip_prefix("wsl:").unwrap()`
  - `session_name = session.tmux_session_name.as_deref().unwrap()`
  - `cmd = build_tmux_agent_cmd(kind, session, settings_path.as_deref(), prompt)` — `command_line`과 `resume_line`을 활용해 에이전트 명령 문자열 생성
  - `Launch.tmux_startup = Some(TmuxStartup { distro, session_name, pane_index, cmd })`

`build_tmux_agent_cmd`는 `workspace.rs` 내 private 함수. `resume_line`이 있으면 그것, 없으면 `command_line`.

- [ ] **Step 7: 테스트 실행 — PASS 확인**

`cargo test workspace::tests -- --nocapture`

- [ ] **Step 8: `cargo build` 통과 확인**

---

### Task 5: lib.rs — start_session socat proxy + 에이전트 send_keys 전달

**Files:**
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes:
  - `Launch.tmux_sock_path: Option<String>` (Task 4)
  - `Launch.tmux_startup: Option<TmuxStartup>` (Task 4)
  - `shell::wsl_socat_proxy(distro, sock_path)` (Task 3)
  - `wsl_tmux::send_keys(distro, session_name, pane_index, keys)` (Task 1)
- Produces: (변경 없음 — 기존 `start_session` 반환 타입 유지)

- [ ] **Step 1: `start_session`의 command 빌드 로직 분기 추가**

현재:
```rust
let (mut command, typed) =
    shell::command(&launch.shell, &launch.cwd, launch.startup.as_deref())?;
```

변경:
```rust
let (mut command, typed) = if let Some(ref sock) = launch.tmux_sock_path {
    let distro = launch.shell.strip_prefix("wsl:").expect("tmux_sock_path implies wsl");
    (shell::wsl_socat_proxy(distro, sock), None)
} else {
    shell::command(&launch.shell, &launch.cwd, launch.startup.as_deref())?
};
```

- [ ] **Step 2: `sessions.start()` 이후 에이전트 send_keys 전달 추가**

`sessions.start(...)` 성공 후, `ws.launched(&id)` 호출 전에:

```rust
if let Some(ref ts) = launch.tmux_startup {
    // 실패해도 세션 시작 자체는 성공으로 처리 (에이전트 명령은 재시도 가능)
    let _ = wsl_tmux::send_keys(&ts.distro, &ts.session_name, ts.pane_index, &ts.cmd);
}
```

- [ ] **Step 3: `cargo build` 통과 확인**

`cargo build`

- [ ] **Step 4: 기존 단위 테스트 모두 PASS 확인**

`cargo test -- --nocapture`
Expected: 기존 테스트 PASS, 새 tmux 경로는 wsl.exe 없어 단위 테스트에서 직접 실행 안 됨

---

### Task 6: workspace.rs — 재연결 / 정리 / resize

**Files:**
- Modify: `src-tauri/src/workspace.rs`
- Modify: `src-tauri/src/lib.rs` (resize 호출 추가)

**Interfaces:**
- Consumes:
  - `wsl_tmux::list_panes(distro, session_name)` (Task 1)
  - `wsl_tmux::remove_pane(distro, session_name, pane_index, project_id)` (Task 1)
  - `wsl_tmux::kill_session(distro, session_name)` (Task 1)
  - `wsl_tmux::resize_pane(distro, session_name, pane_index, cols, rows)` (Task 1)
- Produces:
  - `launch()` 재연결 경로 (기존 tmux pane 살아있으면 pipe-pane 재설정)
  - `Workspace::remove_session_tmux(session_id)` — session 삭제 시 tmux pane 정리
  - `Workspace::resize_tmux(session_id, cols, rows) -> Result<(), String>`

- [ ] **Step 1: 실패하는 단위 테스트 작성**

```rust
#[test]
fn launch_reconnect_path_uses_tmux_sock_path() {
    // tmux_pane_index가 Some인 세션 두 번 launch() → 두 번 모두 tmux_sock_path 반환
    let (mut ws, project, dir) = workspace("reconnect");
    let session = ws.create_session(&project, "n", "wsl:Ubuntu", Agent::None, "", "").unwrap();
    ws.store.set_session_tmux(&session.id, 1, "lmux-p-ubuntu").unwrap();
    let l1 = ws.launch(&session.id).unwrap();
    ws.launched(&session.id);
    let l2 = ws.launch(&session.id).unwrap();
    assert_eq!(l1.tmux_sock_path, l2.tmux_sock_path, "reconnect gives same sock path");
    let _ = std::fs::remove_dir_all(dir);
}
```

- [ ] **Step 2: 테스트 실행 — PASS 확인** (Task 4 구현으로 이미 동작해야 함)

`cargo test workspace::tests::launch_reconnect -- --nocapture`

- [ ] **Step 3: `Workspace::remove_session_tmux(session_id)` 추가**

```rust
pub fn remove_session_tmux(&self, session_id: &str) {
    let state = self.store.state();
    let Some(session) = state.sessions.iter().find(|s| s.id == session_id) else { return };
    let (Some(pane_index), Some(session_name)) = (session.tmux_pane_index, session.tmux_session_name.as_deref()) else { return };
    let Some(distro) = session.shell.strip_prefix("wsl:") else { return };
    let project_id = &state.projects.iter().find(|p| p.id == session.project_id).map(|p| p.id.clone()).unwrap_or_default();
    let _ = wsl_tmux::remove_pane(distro, session_name, pane_index, project_id);
    // 이 프로젝트의 tmux 세션에 pane이 더 없으면 세션 종료
    let remaining = state.sessions.iter()
        .filter(|s| s.id != session_id && s.project_id == session.project_id && s.tmux_pane_index.is_some())
        .count();
    if remaining == 0 {
        let _ = wsl_tmux::kill_session(distro, session_name);
    }
}
```

- [ ] **Step 4: `Workspace::resize_tmux(session_id, cols, rows) -> Result<(), String>` 추가**

세션의 `tmux_pane_index`, `tmux_session_name`, distro 조회 → `wsl_tmux::resize_pane(...)`.

- [ ] **Step 5: lib.rs의 세션 삭제 경로에 `remove_session_tmux` 호출 추가**

`session_remove` 커맨드 핸들러에서 `store.remove_session()` 전에 `ws.remove_session_tmux(id)` 호출.

- [ ] **Step 6: lib.rs의 PTY resize 경로에 `resize_tmux` 호출 추가**

기존 resize 커맨드 핸들러에서 PTY resize 후 `ws.resize_tmux(id, cols, rows)` 시도 (실패는 무시).

- [ ] **Step 7: 기존 테스트 모두 PASS 확인**

`cargo test -- --nocapture`

- [ ] **Step 8: `cargo build` 통과 확인**

---

### Task 7: E2E 확인 스크립트

**Files:**
- Create: `scripts/e2e/wsl-tmux.sh`

**Interfaces:**
- Consumes: 실행 중인 WSL, tmux, socat (Ubuntu 가정)

- [ ] **Step 1: 스크립트 작성**

```bash
#!/usr/bin/env bash
# WSL tmux pane 연동 E2E 확인
# 사용법: bash scripts/e2e/wsl-tmux.sh Ubuntu
set -euo pipefail
DISTRO="${1:-Ubuntu}"
PROJ="e2e-test-$(date +%s)"
SESSION="lmux-${PROJ}-$(echo $DISTRO | tr '[:upper:]' '[:lower:]' | tr ' .' '-')"
SOCK="/tmp/lmux/${PROJ}/0.sock"

cleanup() {
  wsl.exe -d "$DISTRO" --exec tmux kill-session -t "$SESSION" 2>/dev/null || true
  wsl.exe -d "$DISTRO" --exec rm -rf "/tmp/lmux/${PROJ}" 2>/dev/null || true
}
trap cleanup EXIT

echo "[1] check_tools"
wsl.exe -d "$DISTRO" --exec bash -c "command -v tmux && command -v socat" || { echo "FAIL: tmux or socat not installed"; exit 1; }

echo "[2] ensure_session"
wsl.exe -d "$DISTRO" --exec tmux new-session -A -d -s "$SESSION" -x 220 -y 50 -c /tmp
wsl.exe -d "$DISTRO" --exec tmux has-session -t "$SESSION" || { echo "FAIL: session not created"; exit 1; }

echo "[3] add_pane (pane 0, pipe-pane)"
wsl.exe -d "$DISTRO" --exec mkdir -p "/tmp/lmux/${PROJ}"
wsl.exe -d "$DISTRO" --exec rm -f "$SOCK"
wsl.exe -d "$DISTRO" --exec tmux pipe-pane -IO -t "${SESSION}:0.0" "socat UNIX-LISTEN:${SOCK},reuseaddr,fork -"
sleep 0.3  # pipe-pane 소켓 열릴 때까지 대기

echo "[4] socat connect (round-trip)"
echo "hello-lmux" | wsl.exe -d "$DISTRO" --exec bash -c "socat UNIX-CONNECT:${SOCK},retry=5,interval=0.2 - &"
sleep 0.5
OUTPUT=$(wsl.exe -d "$DISTRO" --exec tmux capture-pane -p -t "${SESSION}:0.0" 2>/dev/null || echo "")
echo "$OUTPUT" | grep -q "hello-lmux" || { echo "FAIL: round-trip data not seen in pane (got: $OUTPUT)"; exit 1; }

echo "[5] send_keys"
wsl.exe -d "$DISTRO" --exec tmux send-keys -t "${SESSION}:0.0" -l "echo tmux-send-test"
wsl.exe -d "$DISTRO" --exec tmux send-keys -t "${SESSION}:0.0" Enter
sleep 0.3
OUT2=$(wsl.exe -d "$DISTRO" --exec tmux capture-pane -p -t "${SESSION}:0.0")
echo "$OUT2" | grep -q "tmux-send-test" || { echo "FAIL: send-keys not reflected (got: $OUT2)"; exit 1; }

echo "[6] list_panes"
PANES=$(wsl.exe -d "$DISTRO" --exec tmux list-panes -t "${SESSION}:0" -F '#{pane_index}')
echo "$PANES" | grep -q "^0$" || { echo "FAIL: pane 0 not listed"; exit 1; }

echo "ALL PASS"
```

- [ ] **Step 2: 스크립트에 실행 권한 설정**

`chmod +x scripts/e2e/wsl-tmux.sh` (WSL 안에서 또는 Git Bash에서)

- [ ] **Step 3: WSL 환경에서 E2E 스크립트 실행**

```
bash scripts/e2e/wsl-tmux.sh Ubuntu
```
Expected: `ALL PASS`

- [ ] **Step 4: 최종 전체 단위 테스트 통과 확인**

`cd src-tauri && cargo test -- --nocapture`
Expected: PASS

---

## Self-Review

**Spec coverage:**
- ✅ check_tools → Task 1 + Task 4 begin_session
- ✅ ensure_session → Task 1 + Task 4
- ✅ add_pane (first / split) → Task 1 + Task 4
- ✅ ConPTY socat proxy 명령 → Task 3
- ✅ stty raw -echo → Task 3 socat_proxy_script
- ✅ send_keys 에이전트 명령 → Task 1 + Task 5
- ✅ tmux_pane_index / tmux_session_name 저장 → Task 2 + Task 4
- ✅ 재연결 (sock_path 동일 반환) → Task 6
- ✅ remove_pane + kill_session on close → Task 6
- ✅ resize_pane → Task 6
- ✅ E2E 확인 → Task 7
- ⚠️ reconnect에서 pane이 죽어 `list_panes`에 없는 경우 — Task 6에서 `launch()` 재연결 경로 커버하되 wsl.exe 없는 단위 환경에서 직접 테스트 불가 → E2E에서 커버

**Type consistency:**
- `TmuxStartup` Task 4에서 정의, Task 5에서 소비 ✅
- `SplitDir` Task 1에서 정의, Task 4에서 소비 ✅
- `PaneInfo` Task 1에서 정의, Task 4에서 소비 ✅
- `wsl_socat_proxy` Task 3에서 정의, Task 5에서 소비 ✅

**Step scan:** 각 step은 하나의 행동(테스트 작성 / 구현 / 실행). 구현 step은 함수 시그니처와 핵심 로직만 기술, 본문은 implementer가 작성. ✅

**Proportion:** 스펙(~250줄)에 대해 계획(~400줄). 코드 블록은 테스트 assertions + 시그니처 위주. ✅
