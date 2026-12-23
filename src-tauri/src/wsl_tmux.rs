//! WSL 세션을 tmux pane에 1:1로 매단다. `wsl.exe --exec tmux …`로 tmux를 조작하고,
//! pane의 입출력은 `pipe-pane -IO` + socat 소켓으로 Lmux의 ConPTY와 이어 준다.
//!
//! pane은 `pane_id`(`%N`)로만 가리킨다. `pane_index`는 pane을 닫으면 다시 매겨져
//! 엉뚱한 pane을 가리킬 수 있다(2026-12-02 실측).

use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TIMEOUT: Duration = Duration::from_secs(10);
/// tmux 창의 기본 크기. Lmux 패널 크기는 `resize_pane`으로 맞춘다.
const COLS: u16 = 220;
const ROWS: u16 = 50;

/// 같은 프로젝트의 pane 만들기가 겹쳐 `new-session`이 두 번 실행되는 것을 막는다.
static CREATE: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SplitDir {
    #[allow(dead_code)]
    Horizontal,
    Vertical,
}

/// tmux 세션 이름. 배포판 이름의 공백·점 등은 `-`로 바꾼다(tmux 세션 이름에 `.`·`:`는 쓸 수 없다).
pub fn session_name(project_id: &str, distro: &str) -> String {
    format!("lmux-{}-{}", slug(project_id), slug(distro))
}

/// pipe-pane 중계 소켓(WSL 경로). 세션 id 기준이라 pane이 다시 만들어져도 같다.
pub fn sock_path(project_id: &str, session_id: &str) -> String {
    format!("/tmp/lmux/{}/{}.sock", slug(project_id), slug(session_id))
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = if c.is_ascii_alphanumeric() || c == '_' { c } else { '-' };
        if c != '-' || !out.ends_with('-') {
            out.push(c);
        }
    }
    out.trim_matches('-').to_string()
}

/// `if-shell -F`의 조건: 이 pane의 소유 표시가 `owner`와 같다.
fn kill_condition(owner: &str) -> String {
    format!("#{{==:#{{@lmux}},{owner}}}")
}

/// 크기를 바꿀 때의 조건: 이 pane이 프로젝트의 tmux 세션 `name` 안에 있고 소유 표시가 `owner`와 같다
/// (이름은 영문·숫자·`-`만 쓰는 꼴). 같은 프로젝트에서 번호가 재사용돼도 다른 세션의 pane은 건드리지 않는다.
/// 같은 창이 연결된 다른 세션(WSLmux 등 `new-session -t`)에도 속하면 `#{session_name}`은 연결 세션의 이름으로
/// 풀리므로 `#{session_group}`(원본 세션 이름)도 받는다. 아니면 조건이 거짓이 돼 크기가 조용히 안 바뀐다.
fn resize_condition(name: &str, owner: &str) -> String {
    format!("#{{&&:#{{||:#{{==:#{{session_name}},{name}}},#{{==:#{{session_group}},{name}}}}},#{{==:#{{@lmux}},{owner}}}}}")
}

/// 소유 표시로 쓰는 Lmux 세션 id. tmux 명령 인수에 들어가므로 영문·숫자·`-`·`_`만 받는다.
fn valid_owner(owner: &str) -> bool {
    !owner.is_empty() && owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `display-message '#{pane_id} #{pane_dead} #{@lmux}'`의 출력이 살아 있는 이 pane과 이 소유자를 가리키는지.
/// 사용자의 tmux 설정(`remain-on-exit`)으로 남은 죽은 pane은 쓰지 않는다.
fn owned_by(output: &str, pane_id: &str, owner: &str) -> bool {
    let mut parts = output.split_whitespace();
    matches!((parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(id), Some("0"), Some(tag), None) if id == pane_id && tag == owner)
}

/// `%12` 꼴만 받는다. 명령 인수에 그대로 들어가므로 다른 글자는 거절한다.
pub(crate) fn valid_pane_id(id: &str) -> Result<(), String> {
    match id.strip_prefix('%') {
        Some(n) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => Ok(()),
        _ => Err(format!("tmux pane 번호가 올바르지 않아요: {id}")),
    }
}

/// tmux는 `-c` 값을 포맷으로 해석한다(`#{…}`, `#(명령)`). 폴더 이름의 `#`이 해석되지 않게 `##`로 쓴다(`#[`는 제외).
fn tmux_literal(text: &str) -> String {
    // `#`이 이어진 덩어리마다 본다. `[` 바로 앞의 덩어리는 포맷 해석이 스타일 표지로 그대로 남기므로(실측)
    // 그대로 두고, 그 밖의 `#`은 `##`가 `#` 하나로 바뀌므로 두 배로 쓴다.
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 4);
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '#' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i] == '#' {
            i += 1;
        }
        let run = i - start;
        let times = if chars.get(i) == Some(&'[') { run } else { run * 2 };
        out.extend(std::iter::repeat_n('#', times));
    }
    out
}

/// 새 창의 셸에 넣을 환경 변수(`KEY=값`)를 `-e`로 붙인다(tmux 3.2 이상).
fn env_args(env: &[String]) -> Vec<String> {
    env.iter().flat_map(|kv| ["-e".to_string(), kv.clone()]).collect()
}

fn new_session_args(name: &str, workdir: &str) -> Vec<String> {
    let mut a: Vec<String> = ["new-session", "-d", "-s", name, "-x"].map(String::from).into();
    a.extend([COLS.to_string(), "-y".into(), ROWS.to_string(), "-c".into(), tmux_literal(workdir)]);
    a.extend(["-P", "-F", "#{pane_id}"].map(String::from));
    // 임시 첫 창은 셸 초기화에 기대지 않게 대기만 하는 프로세스를 띄운다(곧 닫고, 못 닫아도 10분 뒤 스스로 끝난다).
    a.extend(["sleep", "600"].map(String::from)); // 셸을 거치지 않고 바로 실행한다
    a
}

/// Lmux 패널마다 크기가 다르므로 pane을 나누지 않고 tmux 창을 하나씩 따로 만든다(같은 창에서 나누면
/// pane끼리 높이·너비를 빼앗아 한쪽이 3행으로 눌린다).
fn split_args(name: &str, workdir: &str, _dir: SplitDir, env: &[String]) -> Vec<String> {
    let mut a: Vec<String> = ["new-window", "-d", "-t", name, "-c", &tmux_literal(workdir)].map(String::from).into();
    a.extend(env_args(env));
    a.extend(["-P", "-F", "#{pane_id}"].map(String::from));
    a
}

/// 이미 있는 tmux 세션에 창을 만드는 인수. 예전 방식으로 만든 세션이 환경에 남긴 호출자 ID를 먼저 지우고(없으면 아무 일도 없다)
/// 창을 만든다 — 한 번의 tmux 호출로 묶어 `wsl.exe`를 아낀다(앞 명령이 실패하면 창을 만들지 않는다).
fn window_in_session_args(name: &str, workdir: &str, dir: SplitDir, env: &[String]) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    for key in ["LMUX_SESSION_ID", "LMUX_CLI"] {
        a.extend(["set-environment", "-r", "-t"].map(String::from));
        a.extend([format!("={name}"), key.to_string(), ";".to_string()]);
    }
    a.extend(split_args(&format!("={name}:"), workdir, dir, env));
    a
}

/// `tmux -V` 출력(`tmux 3.5a`, `tmux next-3.4` 등)이 `new-window -e`를 지원하는 3.2 이상인지.
fn supports_env(version: &str) -> bool {
    let digits: String = version.chars().skip_while(|c| !c.is_ascii_digit()).collect();
    let mut parts = digits.split(|c: char| !c.is_ascii_digit());
    match (parts.next().and_then(|v| v.parse::<u32>().ok()), parts.next().and_then(|v| v.parse::<u32>().ok())) {
        (Some(major), Some(minor)) => (major, minor) >= (3, 2),
        (Some(major), None) => major > 3,
        _ => false,
    }
}

/// 새 창이 물려받을 `WSLENV`. 프로젝트의 tmux 세션 환경에 값이 있으면 그것, 없으면 도는 서버의 전역 환경, 서버가 없으면
/// (새 서버가 이 프로세스의 환경을 물려받는다) 지금 WSL 환경에서 읽는다. 어느 쪽이든 알 수 없으면 `None`.
/// tmux 조회 오류가 "그 세션·변수·서버가 없음"인지(시간 초과·해석 불가와 구분한다).
fn is_absent(error: &str) -> bool {
    ["unknown variable", "can't find session"].iter().any(|m| error.contains(m)) || server_absent(error)
}

/// tmux 서버(소켓)가 없다는 오류. 소켓 접근 거부 같은 다른 연결 오류는 포함하지 않는다.
fn server_absent(error: &str) -> bool {
    error.contains("no server running") || (error.contains("error connecting") && error.to_lowercase().contains("no such file"))
}

fn current_wslenv(distro: &str, session_name: &str) -> Option<String> {
    let own = ["show-environment".to_string(), "-t".to_string(), format!("={session_name}"), "WSLENV".to_string()];
    // 세션이 없으면(이 프로젝트의 첫 창) 세션 환경 조회는 건너뛴다(tmux는 없는 세션 조회에 빈 오류로 실패한다).
    let has_session = match tmux(distro, &["has-session".into(), "-t".into(), format!("={session_name}")], None) {
        Ok(_) => true,
        Err(e) if is_absent(&e) => false,
        Err(_) => return None, // 시간 초과·접근 오류 등은 세션이 없다는 뜻이 아니다
    };
    match if has_session { tmux(distro, &own, None) } else { Err("can't find session".to_string()) } {
        Ok(out) => {
            let out = out.trim();
            // `-WSLENV`는 세션 환경에서 일부러 지운 것이다. 전역 값으로 되돌리지 않는다.
            if out == "-WSLENV" {
                return Some(String::new());
            }
            if let Some(value) = out.strip_prefix("WSLENV=") {
                return Some(value.to_string());
            }
            return None; // 해석할 수 없는 응답
        }
        // 세션·변수·서버가 없다고 확인된 경우에만 다음(전역) 조회로 넘어간다. 시간 초과 등은 주입을 건너뛴다.
        Err(e) if is_absent(&e) => {}
        Err(_) => return None,
    }
    let show = ["show-environment", "-g", "WSLENV"].map(String::from);
    let from_shell = || exec(distro, "sh", &["-c".to_string(), "printf %s \"$WSLENV\"".to_string()], None).ok();
    match tmux(distro, &show, None) {
        Ok(out) => {
            let out = out.trim();
            if let Some(value) = out.strip_prefix("WSLENV=") {
                Some(value.to_string())
            } else if out == "-WSLENV" {
                Some(String::new())
            } else {
                None
            }
        }
        Err(e) if e.contains("unknown variable") => Some(String::new()),
        Err(e) if server_absent(&e) => from_shell(),
        Err(_) => None,
    }
}

/// WSL 세션 안에서 `lmuxctl`이 호출한 세션을 알 수 있게 하는 환경 변수. `LMUX_SESSION_ID`는 `WSLENV`에 올려
/// WSL에서 부른 `lmuxctl.exe`로 넘어가게 하고, `LMUX_CLI`는 `lmuxctl.exe`의 WSL 경로다(PATH에는 넣지 않는다).
/// 일부가 안 구해져도 구한 것만 돌려준다(세션 시작을 막지 않는다).
/// `new-window -e`는 tmux 3.2부터다. 그보다 낮거나 버전을 모르면 넣지 않는다(pane 만들기가 실패하면 안 된다).
pub fn can_set_env(distro: &str) -> bool {
    tmux(distro, &["-V".to_string()], None).is_ok_and(|v| supports_env(&v))
}

pub fn session_env(distro: &str, session_name: &str, session_id: &str, cli: Option<&std::path::Path>) -> Vec<String> {
    if !valid_owner(session_id) {
        return Vec::new();
    }
    if !can_set_env(distro) {
        return Vec::new();
    }
    // 이미 있는 WSLENV 목록은 지키고 뒤에 붙인다. 지금 값을 알 수 없으면 덮어쓰지 않도록 아무것도 넣지 않는다.
    let Some(current) = current_wslenv(distro, session_name) else {
        return Vec::new();
    };
    let current = current.trim();
    let mut env = vec![format!("LMUX_SESSION_ID={session_id}")];
    let mut shared = "LMUX_SESSION_ID".to_string();
    // 데이터 폴더를 따로 쓰는 앱(미리보기)이면 WSL에서 부른 `lmuxctl.exe`도 그 앱에 붙어야 한다.
    // 없으면 기본 폴더의 다른 Lmux(설치판)에 붙어 다른 세션에 지시가 갈 수 있다. 값은 Windows 경로 그대로 넘긴다.
    if let Some(dir) = std::env::var("LMUX_DATA_DIR").ok().filter(|d| !d.is_empty() && !d.contains(['\n', '\r'])) {
        env.push(format!("LMUX_DATA_DIR={dir}"));
        shared.push_str(":LMUX_DATA_DIR");
    }
    env.push(if current.is_empty() { format!("WSLENV={shared}") } else { format!("WSLENV={current}:{shared}") });
    if let Some(cli) = cli.and_then(|p| p.to_str()) {
        let args = ["-c".to_string(), "wslpath -u \"$1\"".to_string(), "sh".to_string(), cli.to_string()];
        if let Ok(path) = exec(distro, "sh", &args, None) {
            let path = path.trim();
            if path.starts_with('/') {
                env.push(format!("LMUX_CLI={path}"));
            }
        }
    }
    env
}

fn load_buffer_args(buffer: &str) -> Vec<String> {
    ["load-buffer", "-b", buffer, "-"].map(String::from).into()
}

fn paste_buffer_args(buffer: &str, pane_id: &str) -> Vec<String> {
    ["paste-buffer", "-d", "-b", buffer, "-t", pane_id].map(String::from).into()
}

/// `wsl.exe -d <배포판> --exec <program> <args…>`를 창 없이 실행하고 표준 출력을 돌려준다.
pub(crate) fn exec(distro: &str, program: &str, args: &[String], input: Option<&[u8]>) -> Result<String, String> {
    let mut command = Command::new(crate::shell::system32("wsl.exe"));
    command
        .args(["-d", distro, "--exec", program])
        .args(args)
        .env_remove("WSL_UTF8")
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    let mut child = command.spawn().map_err(|e| format!("wsl.exe를 실행하지 못했어요: {e}"))?;
    if let (Some(data), Some(mut stdin)) = (input, child.stdin.take()) {
        let _ = stdin.write_all(data);
    }
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} 응답이 없어요"));
            }
        }
    };
    let mut out = String::new();
    if let Some(mut pipe) = child.stdout.take() {
        let _ = pipe.read_to_string(&mut out);
    }
    if status.success() {
        return Ok(out);
    }
    let mut err = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut err);
    }
    Err(format!("{program} 실패: {}", err.trim()))
}

fn tmux(distro: &str, args: &[String], input: Option<&[u8]>) -> Result<String, String> {
    exec(distro, "tmux", args, input)
}

/// tmux와 socat이 모두 있는지 한 번에 보는 스크립트. 없는 도구 이름을 stderr로 알린다.
fn tools_probe_script() -> String {
    "for t in tmux socat; do command -v \"$t\" >/dev/null 2>&1 || { echo \"$t\" >&2; exit 1; }; done".to_string()
}

/// `tools_probe_script`가 실패하며 남긴 오류에서 없는 도구를 찾는다(알 수 없으면 tmux).
fn missing_tool(error: &str) -> &'static str {
    if error.trim_end().ends_with("socat") { "socat" } else { "tmux" }
}

/// tmux와 socat이 WSL 배포판에 있는지 본다(`wsl.exe` 한 번).
pub fn check_tools(distro: &str) -> Result<(), String> {
    let probe = ["-c".to_string(), tools_probe_script()];
    exec(distro, "sh", &probe, None).map(|_| ()).map_err(|e| {
        let tool = missing_tool(&e);
        format!("WSL {distro}에 {tool} 프로그램이 없어요. `sudo apt install tmux socat`으로 설치해 주세요")
    })
}

/// `check_tools`와 같지만 "확실히 없음"(`Ok(Some(없는 도구))`)과 "확인하지 못함"(`Err`, 시간 초과 등)을 구분한다.
pub fn probe_tools(distro: &str) -> Result<Option<&'static str>, String> {
    let probe = ["-c".to_string(), tools_probe_script()];
    match exec(distro, "sh", &probe, None) {
        Ok(_) => Ok(None),
        Err(e) => tool_reported_missing(&e).map(Some).ok_or(e),
    }
}

/// 검사 스크립트가 남긴 없는 도구 이름.
fn tool_reported_missing(error: &str) -> Option<&'static str> {
    match error.split_whitespace().last() {
        Some("tmux") => Some("tmux"),
        Some("socat") => Some("socat"),
        _ => None,
    }
}

/// 프로젝트의 tmux 세션에 pane을 하나 만들고 그 `pane_id`를 돌려준다.
/// 세션이 없으면 세션을 만들고(그 첫 pane), 있으면 `split`으로 나눈다.
pub fn create_pane(distro: &str, name: &str, workdir: &str, split: SplitDir, owner: &str, env: &[String]) -> Result<String, String> {
    if !valid_owner(owner) {
        return Err(format!("세션 번호가 올바르지 않아요: {owner}"));
    }
    // tmux는 인수 끝의 `;`를 명령 구분자로 처리해 `-c <폴더>`가 깨진다.
    if workdir.ends_with(';') {
        return Err(format!("폴더 이름이 ;로 끝나면 WSL tmux에서 쓸 수 없어요: {workdir}"));
    }
    // tmux는 폴더로 옮기지 못하면 오류 없이 홈이나 /에서 셸을 연다. 그 셸에 에이전트 명령이 들어가지 않게 먼저 본다.
    let check = ["-c".to_string(), "test -d \"$1\" && test -x \"$1\"".to_string(), "sh".to_string(), workdir.to_string()];
    exec(distro, "sh", &check, None).map_err(|_| format!("WSL에서 프로젝트 폴더를 열 수 없어요: {workdir}"))?;
    // 잠금은 세션 확인과 pane 할당 구간만 잡는다(느릴 수 있는 폴더 확인은 밖에서 한다).
    let id = {
        let _guard = CREATE.lock().unwrap_or_else(|e| e.into_inner());
        let exists = tmux(distro, &["has-session".into(), "-t".into(), format!("={name}")], None).is_ok();
        let id = if exists {
            // 예전 방식으로 만든 세션이 환경에 남긴 호출자 ID를 지우는 일까지 한 번의 tmux 호출로 한다.
            // 지우지 못하면 새 창이 옛 호출자 ID를 물려받을 수 있으므로 창을 만들지 않고 오류로 돌려준다.
            tmux(distro, &window_in_session_args(name, workdir, split, env), None)?
        } else {
            // 세션은 환경 변수 없이 만든다(`new-session -e`는 값을 세션 환경에 저장해 이후 창이 물려받는다).
            // Lmux pane은 항상 `new-window -e`(그 창의 프로세스에만 적용)로 만들고, 세션이 만든 첫 창은 뒤에 닫는다.
            let placeholder = tmux(distro, &new_session_args(name, workdir), None)?.trim().to_string();
            // 상태줄이 pane 높이를 1행 가져간다.
            let off = ["set-option".into(), "-t".into(), format!("={name}:"), "status".into(), "off".into()];
            if let Err(e) = tmux(distro, &off, None) {
                // 호출자가 pane 번호를 받기 전에 끝나므로 방금 만든 세션을 여기서 정리한다.
                let _ = tmux(distro, &["kill-session".into(), "-t".into(), format!("={name}")], None);
                return Err(e);
            }
            let cleanup = |e: String| {
                let _ = tmux(distro, &["kill-session".into(), "-t".into(), format!("={name}")], None);
                e
            };
            let made = tmux(distro, &split_args(&format!("={name}:"), workdir, split, env), None).map_err(cleanup)?;
            // 임시 pane은 이미 사라졌거나 못 닫아도 괜찮다(세션 전체를 닫지 않는다). 못 닫으면 `sleep`이 끝나며 닫힌다.
            if valid_pane_id(&placeholder).is_ok() {
                let _ = tmux(distro, &["kill-pane".into(), "-t".into(), placeholder], None);
            }
            made
        };
        let id = id.trim().to_string();
        valid_pane_id(&id)?;
        id
    };
    // 소유 표시와 정리는 pane 번호가 정해진 뒤라 전역 잠금 밖에서 한다(잠금 안의 `wsl.exe` 호출이 세션 수만큼 줄지어 쌓이지 않게).
    // 소유 표시: 이 pane은 이 Lmux 세션의 것이다.
    if let Err(e) = tmux(distro, &["set-option", "-p", "-t", &id, "@lmux", owner].map(String::from), None) {
        // 표시 없는 pane은 아무도 지우지 못하니 바로 닫는다.
        let _ = tmux(distro, &["kill-pane".into(), "-t".into(), id.clone()], None);
        return Err(e);
    }
    // 사용자의 tmux 설정(`pane-border-status top` 등)이 pane 높이를 1행 가져가면 에이전트가 줄 되돌리기를 틀린다. 이 창만 끈다(실패해도 계속).
    let _ = tmux(distro, &["set-option", "-w", "-t", &id, "pane-border-status", "off"].map(String::from), None);
    // 폴더로 옮기지 못하면 tmux는 오류 없이 홈이나 /에서 셸을 연다(확인한 뒤 폴더가 사라진 경우). 그 셸에는 명령을 보내지 않는다.
    if !starts_in(distro, &id, workdir) {
        let _ = tmux(distro, &["kill-pane".into(), "-t".into(), id.clone()], None);
        return Err(format!("WSL에서 프로젝트 폴더로 옮기지 못했어요: {workdir}"));
    }
    Ok(id)
}


/// pane의 입출력을 `sock`으로 중계하게 건다. 여러 번 불러도 된다(이전 중계는 교체된다).
pub fn arm_relay(distro: &str, pane_id: &str, sock: &str) -> Result<(), String> {
    valid_pane_id(pane_id)?;
    // 테두리 끄기·이전 중계 정리·pipe-pane을 `wsl.exe` 한 번으로 한다(마지막 명령인 pipe-pane의 실패만 오류로 돌려준다).
    exec(distro, "sh", &["-c".to_string(), relay_script(pane_id, sock)?], None).map(|_| ())
}

/// `arm_relay`가 WSL에서 돌리는 스크립트. 소켓 경로는 셸 문장에 들어가므로 안전한 글자만 받는다.
fn relay_script(pane_id: &str, sock: &str) -> Result<String, String> {
    valid_pane_id(pane_id)?;
    let safe = !sock.is_empty() && sock.starts_with('/') && sock.chars().all(|c| c.is_ascii_alphanumeric() || "/-_.".contains(c));
    if !safe {
        return Err(format!("중계 소켓 경로가 올바르지 않아요: {sock}"));
    }
    let dir = sock.rsplit_once('/').map_or("/tmp", |(d, _)| d);
    // 이전 실행이 남긴 소켓 파일이 있으면 listener가 `Address already in use`로 실패한다.
    // fork한 listener는 pipe가 닫혀도 남는다. 이전 것을 끝낸다(`[U]`는 이 명령 줄 자신이 걸리지 않게 하는 꼴).
    // 한 줄 스크립트라 아래 pipe-pane 문구도 이 명령줄에 들어간다: `UNIX-LIS''TEN`으로 끊어 적어 pkill이 자기를 죽이지 않게 한다.
    Ok(format!(
        "tmux set-option -w -t {pane_id} pane-border-status off >/dev/null 2>&1; \
         pkill -f '[U]NIX-LISTEN:{sock},'; mkdir -p '{dir}' && rm -f '{sock}' && \
         tmux pipe-pane -IO -t {pane_id} 'socat UNIX-LIS''TEN:{sock},reuseaddr,fork -'"
    ))
}

/// pane의 셸이 실제로 `workdir`에서 시작했는지(심볼릭 링크는 실제 경로로 비교). 셸이 막 떠서 아직 옮기는 중일 수
/// 있어 3초까지 기다리며 본다. 두 경로를 각각 열 수 있고(`cd`·`pwd -P` 성공) 비어 있지 않을 때만 같다고 본다.
fn starts_in(distro: &str, pane_id: &str, workdir: &str) -> bool {
    const SAME: &str = "a=$(cd -- \"$1\" 2>/dev/null && pwd -P) && b=$(cd -- \"$2\" 2>/dev/null && pwd -P) && [ -n \"$a\" ] && [ \"$a\" = \"$b\" ]";
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let args = ["display-message", "-p", "-t", pane_id, "#{pane_current_path}"].map(String::from);
        let Ok(path) = tmux(distro, &args, None) else { return false };
        // 폴더 이름 끝의 공백까지 보존하려고 줄 끝의 개행만 뗀다.
        let path = path.trim_end_matches(['\n', '\r']).to_string();
        let check = ["-c".to_string(), SAME.to_string(), "sh".to_string(), workdir.to_string(), path];
        if exec(distro, "sh", &check, None).is_ok() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// pane 아래에서 도는 Codex 프로세스의 시작 시각과 WSL의 Codex 대화 잠금 파일(`P`·`L` 줄, `codex_resume::parse_probe`).
/// 시각은 밀리초: 프로세스는 `/proc/<pid>/stat`의 starttime(부팅 시각 기준), 잠금은 파일 수정 시각이다.
/// pane이 이 Lmux 세션 것(`@lmux` 표시)이 아니거나 재어 보지 못한 값이 있으면 실패로 끝낸다(번호가 재사용된 pane을 보지 않게).
pub fn codex_probe(distro: &str, pane_id: &str, owner: &str) -> Result<String, String> {
    valid_pane_id(pane_id)?;
    if !valid_owner(owner) {
        return Err(format!("세션 번호가 올바르지 않아요: {owner}"));
    }
    const SCRIPT: &str = r##"home="${CODEX_HOME:-$HOME/.codex}"
# pane 번호·소유 표시·프로세스 번호를 한 번의 호출로 읽어 함께 확인한다(두 호출 사이에 tmux가 다시 시작돼 번호가 재사용돼도 섞이지 않게).
set -- "$1" "$2" $(tmux display-message -p -t "$1" "#{pane_id} #{@lmux} #{pane_pid}" 2>/dev/null)
[ "$#" -eq 5 ] && [ "$3" = "$1" ] && [ "$4" = "$2" ] || exit 3
root=$5
btime=$(awk '/^btime/{print $2}' /proc/stat) || exit 4
hz=$(getconf CLK_TCK) || exit 4
# stat의 이름(comm)에는 공백·괄호가 들어갈 수 있어 마지막 ")" 뒤에서 읽는다: 필드 4(ppid)=f[2], 22(starttime)=f[20]
info() { awk -v bt="$btime" -v hz="$hz" '{s=$0; sub(/^.*\) /,"",s); n=split(s,f," "); if (n<20) exit 1; ms=(bt+f[20]/hz)*1000; if (ms < 1e12) exit 1; printf "%s %.0f\n", f[2], ms}' "/proc/$1/stat" 2>/dev/null; }
under() { p=$1; i=0; while [ -n "$p" ] && [ "$p" -gt 1 ] && [ "$i" -lt 64 ]; do [ "$p" = "$root" ] && return 0; p=$(info "$p" | cut -d" " -f1); i=$((i+1)); done; return 1; }
for d in /proc/[0-9]*; do
  pid=${d#/proc/}
  [ "$(cat "$d/comm" 2>/dev/null)" = codex ] || continue
  under "$pid" || continue
  ms=$(info "$pid" | cut -d" " -f2); [ -n "$ms" ] || exit 5
  echo "P $ms"
done
# 기록 파일은 첫 지시 뒤에야 생긴다: 있는 대화만 `R`로 알려 준다(없는 ID로는 `codex resume`이 실패한다).
saved=$(find "$home/sessions" -name 'rollout-*.jsonl' 2>/dev/null)
for f in "$home"/thread-writer-locks/*.lock; do
  [ -e "$f" ] || continue
  b=${f##*/}
  ms=$(date -r "$f" +%s%3N) || exit 5
  echo "L ${b%.lock} $ms"
  case "$saved" in *"-${b%.lock}.jsonl"*) echo "R ${b%.lock}" ;; esac
done
exit 0"##;
    exec(
        distro,
        "sh",
        &["-c".to_string(), SCRIPT.to_string(), "lmux-codex".to_string(), pane_id.to_string(), owner.to_string()],
        None,
    )
}
/// WSL에 이 Codex 대화의 기록 파일이 있는지(없으면 `codex resume <ID>`가 실패한다). 확인하지 못하면 Err.
pub fn codex_rollout_exists(distro: &str, id: &str) -> Result<bool, String> {
    if !crate::codex_resume::is_thread_id(id) {
        return Ok(false);
    }
    const SCRIPT: &str = r##"home="${CODEX_HOME:-$HOME/.codex}"
if find "$home/sessions" -name "*-$1.jsonl" 2>/dev/null | grep -q .; then echo yes; else echo no; fi"##;
    exec(distro, "sh", &["-c".to_string(), SCRIPT.to_string(), "lmux-codex".to_string(), id.to_string()], None)
        .map(|out| out.trim() == "yes")
}
/// 이 pane이 살아 있고 이 Lmux 세션의 것인지. tmux 서버가 다시 시작되면 pane 번호가 재사용되므로
/// 번호만으로는 알 수 없다(소유 표시 `@lmux`를 본다). 앱은 오류를 구분하는 `pane_state`를 쓴다(시험용).
#[cfg(test)]
pub fn pane_alive(distro: &str, pane_id: &str, owner: &str) -> bool {
    valid_pane_id(pane_id).is_ok()
        && valid_owner(owner)
        && tmux(
            distro,
            &["display-message", "-p", "-t", pane_id, "#{pane_id} #{pane_dead} #{@lmux}"].map(String::from),
            None,
        )
        .is_ok_and(|out| owned_by(&out, pane_id, owner))
}

/// `pane_alive`와 같지만 tmux가 답하지 못한 경우(시간 초과 등)를 "없음"으로 단정하지 않고 오류로 알린다.
/// 안전이 걸린 판단(살아 있는 Claude의 로그인을 회수해도 되는가)에 쓴다.
pub fn pane_state(distro: &str, pane_id: &str, owner: &str) -> Result<bool, String> {
    if valid_pane_id(pane_id).is_err() || !valid_owner(owner) {
        return Ok(false);
    }
    let args = ["display-message", "-p", "-t", pane_id, "#{pane_id} #{pane_dead} #{@lmux}"].map(String::from);
    match tmux(distro, &args, None) {
        Ok(out) => Ok(owned_by(&out, pane_id, owner)),
        Err(e) if e.contains("can't find") || server_absent(&e) || e.contains("no current") => Ok(false),
        Err(e) => Err(e),
    }
}

/// pane을 닫고 중계 소켓을 지운다. 그 세션의 마지막 pane이면 tmux 세션도 사라진다.
/// 이 Lmux 세션의 pane이 아니면(이미 사라졌거나 번호가 재사용됨) pane은 건드리지 않는다.
pub fn remove_pane(distro: &str, pane_id: &str, sock: &str, owner: &str) -> Result<(), String> {
    valid_pane_id(pane_id)?;
    if !valid_owner(owner) {
        return Err(format!("세션 번호가 올바르지 않아요: {owner}"));
    }
    // 소유자 확인과 닫기를 tmux 서버 안에서 한 번에 한다(확인한 뒤 서버가 다시 시작돼 번호가 재사용되어도
    // 남의 pane을 닫지 않는다). 죽은 채 남은 자기 pane(`remain-on-exit`)도 닫는다.
    let args = ["if-shell", "-F", "-t", pane_id, &kill_condition(owner), &format!("kill-pane -t {pane_id}")].map(String::from);
    let result = match tmux(distro, &args, None) {
        Err(e) if e.contains("can't find") || server_absent(&e) => Ok(()), // 이미 없다(pane 또는 tmux 서버째)
        other => other.map(|_| ()),
    };
    let cleanup = ["-c".to_string(), format!("pkill -f '[U]NIX-LISTEN:{sock},'; rm -f '{sock}'")];
    let _ = exec(distro, "sh", &cleanup, None);
    result
}

/// pane의 크기를 Lmux 패널에 맞춘다. pane마다 tmux 창이 따로라 서로 영향을 주지 않는다.
pub fn resize_pane(distro: &str, session_name: &str, pane_id: &str, owner: &str, cols: u16, rows: u16) -> Result<(), String> {
    valid_pane_id(pane_id)?;
    if !valid_owner(owner) {
        return Err(format!("세션 번호가 올바르지 않아요: {owner}"));
    }
    // pane마다 창이 따로라 창 크기를 그대로 맞춘다. 예약한 뒤 tmux 서버가 다시 시작돼 같은 번호를 다른
    // 프로젝트가 받았을 수 있으니, 그 pane이 이 프로젝트의 tmux 세션 것일 때만 바꾼다(서버 안에서 한 번에).
    let (c, r) = (cols.to_string(), rows.to_string());
    let args = ["if-shell", "-F", "-t", pane_id, &resize_condition(session_name, owner), &format!("resize-window -t {pane_id} -x {c} -y {r}")];
    tmux(distro, &args.map(String::from), None).map(|_| ())
}

/// 마지막 크기 요청의 순번(세션·pane별). 적용한 크기는 기억하지 않는다: 같은 tmux 창의 다른 pane이 창 너비를 바꿀 수
/// 있어 "이미 적용했다"는 기록이 틀릴 수 있다. 같은 크기를 다시 적용하는 비용은 호출 한 번이다.
static SIZES: Mutex<Option<std::collections::HashMap<String, u64>>> = Mutex::new(None);
static RESIZE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 크기 적용을 세션마다 한 번에 하나씩 하는 잠금(한 배포판의 느린 호출이 다른 세션을 막지 않게 전역으로 쓰지 않는다).
fn apply_lock_for(key: &str) -> std::sync::Arc<Mutex<()>> {
    static LOCKS: Mutex<Vec<(String, std::sync::Arc<Mutex<()>>)>> = Mutex::new(Vec::new());
    let mut locks = LOCKS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, lock)) = locks.iter().find(|(k, _)| k == key) {
        return lock.clone();
    }
    let lock = std::sync::Arc::new(Mutex::new(()));
    locks.push((key.to_string(), lock.clone()));
    lock
}

/// pane이 다시 만들어졌으니 그 세션의 이전 크기 요청 기록을 지운다.
pub fn forget_sizes(key: &str) {
    let prefix = format!("{key}/");
    if let Some(map) = SIZES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        map.retain(|k, _| !k.starts_with(&prefix));
    }
}

/// 끝까지 기다린 뒤 마지막 요청(순번이 같은 것)일 때만 적용한다. 크기가 같아도 순번으로 가려야
/// 100 → 120 → 100열처럼 몰린 요청이 한 번만 적용된다.
fn should_apply(latest_seq: u64, my_seq: u64) -> bool {
    latest_seq == my_seq
}

/// 크기 변경을 모아서(200ms) 마지막 크기만 적용한다. 호출한 스레드는 기다리지 않는다.
pub fn resize_soon(key: &str, distro: String, session_name: String, pane_id: String, owner: String, cols: u16, rows: u16) {
    let key = format!("{key}/{pane_id}"); // pane이 다시 만들어지면 이전 기록과 섞이지 않는다
    // 순번 발급과 기록을 같은 잠금 안에서 한다(순번 1이 늦게 기록되어 순번 2를 덮어쓰는 일을 막는다).
    let seq = {
        let mut sizes = SIZES.lock().unwrap_or_else(|e| e.into_inner());
        let seq = RESIZE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        sizes.get_or_insert_with(Default::default).insert(key.clone(), seq);
        seq
    };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        // WSL 호출을 한 번에 하나씩 한다. 앞의 호출이 느려도 뒤 요청이 끝난 뒤에 앞의 것이 덮어쓰지 못한다.
        // 같은 tmux 창을 바꾸는 호출(창 너비는 pane들이 공유한다)끼리 한 줄로 세운다.
        let serial = apply_lock_for(&format!("{distro}/{session_name}"));
        let _serial = serial.lock().unwrap_or_else(|e| e.into_inner());
        let latest = SIZES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&key).copied());
        if latest.is_some_and(|latest| should_apply(latest, seq)) {
            let _ = resize_pane(&distro, &session_name, &pane_id, &owner, cols, rows);
        }
    });
}

/// 세션의 pane 번호(`%N`) 목록.
#[allow(dead_code)]
pub fn list_panes(distro: &str, session_name: &str) -> Result<Vec<String>, String> {
    let args = ["list-panes", "-s", "-t", &format!("={session_name}:"), "-F", "#{pane_id}"].map(String::from);
    Ok(parse_pane_list(&tmux(distro, &args, None)?))
}

fn parse_pane_list(output: &str) -> Vec<String> {
    output.lines().map(str::trim).filter(|l| valid_pane_id(l).is_ok()).map(String::from).collect()
}

/// 중계에 새로 붙은 화면을 다시 그리게 한다. 중계는 새로 나오는 출력만 전달하므로 그대로 두면 비어 보인다.
/// 먼저 중계 소켓에 Lmux가 접속할 때까지 기다린다(최대 약 7초): 접속 전에 그린 화면은 어디로도 가지 않아 사라진다.
/// 그다음 셸이면 Ctrl+L(프롬프트를 다시 그림), 그 밖의 프로그램(TUI)이면 높이를 흔들어 처음부터 다시 그리게 한다.
pub fn refresh(distro: &str, pane_id: &str, sock: &str) -> Result<(), String> {
    valid_pane_id(pane_id)?;
    // 접속 대기는 최선을 다할 뿐이다: 못 기다려도 그린다.
    let _ = exec(distro, "sh", &["-c".to_string(), wait_connected_script(sock)], None);
    let current = tmux(
        distro,
        &["display-message", "-p", "-t", pane_id, "#{pane_current_command}"].map(String::from),
        None,
    )?;
    if is_shell(current.trim()) {
        return tmux(distro, &["send-keys", "-t", pane_id, "C-l"].map(String::from), None).map(|_| ());
    }
    exec(distro, "sh", &["-c".to_string(), redraw_script(pane_id)], None).map(|_| ())
}

/// 소켓에 접속한 쪽이 생길 때까지 0.2초마다 본다(`/proc/net/unix`의 연결된 소켓 상태 03). 접속하면 0.4초 더 기다려 중계가
/// 자리 잡게 한다. 소켓 경로는 작은따옴표로 감싸므로 따옴표가 든 경로는 기다리지 않는다.
fn wait_connected_script(sock: &str) -> String {
    if sock.contains('\'') || sock.contains('\n') {
        return "true".to_string();
    }
    format!(
        "i=0; while [ $i -lt 35 ]; do \
           awk -v s='{sock}' '$NF==s && $6==\"03\" {{f=1}} END {{exit !f}}' /proc/net/unix && {{ sleep 0.4; exit 0; }}; \
           sleep 0.2; i=$((i+1)); done; exit 0"
    )
}

/// TUI를 처음부터 다시 그리게 하는 셸 스크립트. 크기가 그대로면 SIGWINCH만으로는 바뀐 부분만 다시 그려(Codex·Claude 모두
/// 화면이 빈 채로 남는다) 창 높이를 1줄 줄였다 되돌려 실제로 크기를 바꾼다. 너비를 바꾸면 줄 길이가 달라진 조각이
/// 화면에 남아 깨지므로(Lmux 터미널은 열 수가 그대로다) 높이만 바꾼다. 높이를 못 읽으면 SIGWINCH만 보낸다.
fn redraw_script(pane_id: &str) -> String {
    format!(
        "h=$(tmux display-message -p -t {pane_id} '#{{window_height}}'); \
         if [ \"${{h:-0}}\" -gt 5 ] 2>/dev/null; then \
           tmux resize-window -t {pane_id} -y $((h-1)) && sleep 0.3; tmux resize-window -t {pane_id} -y \"$h\"; \
         fi; \
         tty=$(tmux display-message -p -t {pane_id} '#{{pane_tty}}'); pkill -WINCH -t \"${{tty#/dev/}}\" || true"
    )
}

fn is_shell(command: &str) -> bool {
    matches!(command, "bash" | "zsh" | "sh" | "dash" | "fish" | "ash" | "ksh")
}

#[cfg(test)]
mod probe_tests {
    #[test]
    fn only_a_named_missing_tool_counts_as_missing() {
        assert_eq!(super::tool_reported_missing("exit 1: tmux\n"), Some("tmux"));
        assert_eq!(super::tool_reported_missing("socat"), Some("socat"));
        assert_eq!(super::tool_reported_missing("wsl.exe 응답 시간 초과"), None);
        assert_eq!(super::tool_reported_missing(""), None);
    }
}

#[cfg(test)]
mod redraw_tests {
    #[test]
    fn waits_for_a_connected_client_on_the_relay_socket() {
        let s = super::wait_connected_script("/tmp/lmux/p/s1.sock");
        assert!(s.contains("/proc/net/unix") && s.contains("s='/tmp/lmux/p/s1.sock'"), "{s}");
        assert_eq!(super::wait_connected_script("/tmp/a'b"), "true");
    }

    #[test]
    fn redraw_bounces_the_height_only_and_restores_it() {
        let s = super::redraw_script("%7");
        assert!(s.contains("resize-window -t %7 -y $((h-1))"), "{s}");
        assert!(s.contains("resize-window -t %7 -y \"$h\""), "{s}");
        assert!(!s.contains(" -x "), "너비를 바꾸면 화면이 깨진다: {s}");
        assert!(s.contains("pkill -WINCH"), "{s}");
    }
}

/// pane의 셸에 한 줄을 입력하고 Enter를 누른다. 글은 표준 입력으로 넘겨 인수 인용과 끝의 `;` 문제를 피한다.
pub fn type_command(distro: &str, pane_id: &str, text: &str) -> Result<(), String> {
    valid_pane_id(pane_id)?;
    let buffer = format!("lmux{}", &pane_id[1..]);
    tmux(distro, &load_buffer_args(&buffer), Some(text.as_bytes()))?;
    tmux(distro, &paste_buffer_args(&buffer, pane_id), None)?;
    tmux(distro, &["send-keys".into(), "-t".into(), pane_id.into(), "Enter".into()], None).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 실측 도구(평소에는 돌지 않는다): 재시작 복원에서 WSL 세션 하나가 거치는 단계별 시간을 잰다.
    /// `LMUX_BENCH_DISTRO=Ubuntu LMUX_BENCH_N=1,5 cargo test bench_restore -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_restore_sequence() {
        use portable_pty::{PtySize, native_pty_system};
        let distro = std::env::var("LMUX_BENCH_DISTRO").unwrap_or_else(|_| "Ubuntu".into());
        let counts: Vec<usize> = std::env::var("LMUX_BENCH_N").unwrap_or_else(|_| "1,5".into()).split(',').filter_map(|n| n.parse().ok()).collect();
        let name = format!("lmux-bench-{}", std::process::id());
        let ms = |t: Instant| t.elapsed().as_millis();
        for &n in &counts {
            // 준비(재지 않음): 세션마다 pane 하나.
            let panes: Vec<String> = (0..n)
                .map(|i| create_pane(&distro, &name, "/tmp", SplitDir::Vertical, &format!("bench{i}"), &[]).expect("pane"))
                .collect();
            let wall = Instant::now();
            let handles: Vec<_> = panes
                .iter()
                .enumerate()
                .map(|(i, pane)| {
                    let (distro, pane) = (distro.clone(), pane.clone());
                    std::thread::spawn(move || {
                        let owner = format!("bench{i}");
                        let sock = format!("/tmp/lmux-bench/{i}.sock");
                        let t = Instant::now();
                        let mut steps: Vec<(&str, u128)> = Vec::new();
                        let mut lap = |label: &'static str, t0: Instant| steps.push((label, t0.elapsed().as_millis()));
                        let t0 = Instant::now(); let _ = check_tools(&distro); lap("check_tools", t0);
                        let t0 = Instant::now(); let _ = pane_alive(&distro, &pane, &owner); lap("pane_alive", t0);
                        let t0 = Instant::now(); arm_relay(&distro, &pane, &sock).expect("arm"); lap("arm_relay", t0);
                        let t0 = Instant::now();
                        let mut cmd = crate::shell::wsl_socat_proxy(&distro, &sock, Some(&pane)).expect("proxy");
                        cmd.env("TERM", "xterm-256color");
                        let pty = native_pty_system().openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 }).expect("pty");
                        let mut child = pty.slave.spawn_command(cmd).expect("spawn");
                        let mut reader = pty.master.try_clone_reader().expect("reader");
                        // ConPTY는 출력을 읽어야 진행한다(앱은 읽기 스레드가 한다).
                        // 시작할 때 오는 커서 위치 질의(ESC[6n)에 답해 준다(앱에서는 xterm이 한다).
                        let mut writer = pty.master.take_writer().expect("writer");
                        std::thread::spawn(move || {
                            let mut b = [0u8; 4096];
                            while let Ok(n) = reader.read(&mut b) {
                                if n == 0 { break; }
                                if b[..n].windows(4).any(|w| w == b"\x1b[6n") { let _ = writer.write_all(b"\x1b[1;1R"); }
                            }
                        });
                        lap("proxy_spawn", t0);
                        if i == 0 && std::env::var("LMUX_BENCH_DEBUG").is_ok() {
                            std::thread::sleep(Duration::from_millis(4000));
                            let st = exec(&distro, "sh", &["-c".into(), "grep -c lmux-bench /proc/net/unix; grep lmux-bench /proc/net/unix | awk '{print $6}'".into()], None);
                            eprintln!("BENCHDEBUG child={:?} unix={:?}", child.try_wait(), st);
                        }
                        let t0 = Instant::now(); let _ = refresh(&distro, &pane, &sock); lap("refresh", t0);
                        let total = t.elapsed().as_millis();
                        let _ = child.kill();
                        (i, total, steps)
                    })
                })
                .collect();
            let mut worst = 0;
            for h in handles {
                let (i, total, steps) = h.join().expect("join");
                worst = worst.max(total);
                let line: Vec<String> = steps.iter().map(|(l, t)| format!("{l}={t}ms")).collect();
                eprintln!("BENCH n={n} session{i}: total={total}ms {}", line.join(" "));
            }
            eprintln!("BENCH n={n} wall={}ms worst_session={worst}ms", ms(wall));
            let _ = tmux(&distro, &["kill-session".into(), "-t".into(), format!("={name}")], None);
            let _ = exec(&distro, "sh", &["-c".into(), "pkill -f '[l]mux-bench/'; rm -rf /tmp/lmux-bench".into()], None);
        }
    }

    /// 실측 도구: tmux pane이 죽어 새로 만들어야 할 때(PC 재부팅 뒤)의 단계별 시간.
    #[test]
    #[ignore]
    fn bench_cold_pane() {
        let distro = std::env::var("LMUX_BENCH_DISTRO").unwrap_or_else(|_| "Ubuntu".into());
        let name = format!("lmux-bench-cold-{}", std::process::id());
        for round in 0..3 {
            let owner = format!("benchc{round}");
            let t0 = Instant::now();
            let pane = create_pane(&distro, &name, "/tmp", SplitDir::Vertical, &owner, &[]).expect("pane");
            let create = t0.elapsed().as_millis();
            let t0 = Instant::now();
            arm_relay(&distro, &pane, &format!("/tmp/lmux-bench/c{round}.sock")).expect("arm");
            let arm = t0.elapsed().as_millis();
            let t0 = Instant::now();
            type_command(&distro, &pane, "echo bench").expect("type");
            let typed = t0.elapsed().as_millis();
            eprintln!("BENCHCOLD round={round} create_pane={create}ms arm_relay={arm}ms type_command={typed}ms");
        }
        let _ = tmux(&distro, &["kill-session".into(), "-t".into(), format!("={name}")], None);
        let _ = exec(&distro, "sh", &["-c".into(), "pkill -f '[l]mux-bench/'; rm -rf /tmp/lmux-bench".into()], None);
    }

    /// 실측 도구: 같은 프로젝트의 pane 여러 개를 동시에 새로 만들 때(재부팅 뒤 복원) 걸리는 시간.
    #[test]
    #[ignore]
    fn bench_cold_parallel() {
        let distro = std::env::var("LMUX_BENCH_DISTRO").unwrap_or_else(|_| "Ubuntu".into());
        let n: usize = std::env::var("LMUX_BENCH_N").ok().and_then(|v| v.parse().ok()).unwrap_or(5);
        let name = format!("lmux-bench-par-{}", std::process::id());
        let wall = Instant::now();
        let handles: Vec<_> = (0..n)
            .map(|i| {
                let (distro, name) = (distro.clone(), name.clone());
                std::thread::spawn(move || {
                    let t0 = Instant::now();
                    let pane = create_pane(&distro, &name, "/tmp", SplitDir::Vertical, &format!("benchp{i}"), &[]).expect("pane");
                    let c = t0.elapsed().as_millis();
                    arm_relay(&distro, &pane, &format!("/tmp/lmux-bench/p{i}.sock")).expect("arm");
                    type_command(&distro, &pane, "echo bench").expect("type");
                    (c, t0.elapsed().as_millis())
                })
            })
            .collect();
        for (i, h) in handles.into_iter().enumerate() {
            let (c, total) = h.join().expect("join");
            eprintln!("BENCHPAR n={n} session{i}: create_pane={c}ms total={total}ms");
        }
        eprintln!("BENCHPAR n={n} wall={}ms", wall.elapsed().as_millis());
        let _ = tmux(&distro, &["kill-session".into(), "-t".into(), format!("={name}")], None);
        let _ = exec(&distro, "sh", &["-c".into(), "pkill -f '[l]mux-bench/'; rm -rf /tmp/lmux-bench".into()], None);
    }

    #[test]
    fn tools_probe_is_one_script_and_names_the_missing_tool() {
        let script = tools_probe_script();
        assert!(script.contains("tmux") && script.contains("socat") && script.contains(">&2"));
        assert_eq!(missing_tool("sh 실패: socat"), "socat");
        assert_eq!(missing_tool("sh 실패: tmux"), "tmux");
        assert_eq!(missing_tool("알 수 없는 오류"), "tmux");
    }

    #[test]
    fn relay_script_is_one_command_and_rejects_unsafe_socket_paths() {
        let script = relay_script("%7", "/tmp/lmux/p1/s1.sock").unwrap();
        let (border, pipe) = (script.find("pane-border-status").unwrap(), script.find("pipe-pane").unwrap());
        assert!(border < script.find("rm -f").unwrap() && script.find("rm -f").unwrap() < pipe, "{script}");
        // pkill -f 패턴이 이 스크립트 자신의 명령줄에 걸려 자기를 죽이지 않게, 문구를 이어 붙이지 않고 적는다.
        assert!(!script.contains("UNIX-LISTEN:/tmp/lmux/p1/s1.sock,"), "{script}");
        assert!(script.contains("[U]NIX-LISTEN:/tmp/lmux/p1/s1.sock,") && script.contains("UNIX-LIS''TEN:/tmp/lmux/p1/s1.sock,reuseaddr,fork"), "{script}");
        assert!(script.trim_end().ends_with("-'"), "마지막 명령이 pipe-pane이어야 실패가 오류로 전달된다: {script}");
        for bad in ["/tmp/a b.sock", "/tmp/a'b.sock", "/tmp/$x.sock", "/tmp/`x`.sock", "/tmp/a;b.sock", ""] {
            assert!(relay_script("%7", bad).is_err(), "{bad}");
        }
        assert!(relay_script("7", "/tmp/a.sock").is_err());
    }

    #[test]
    fn existing_session_window_is_created_in_one_tmux_call_that_clears_inherited_ids_first() {
        let args = window_in_session_args("lmux-p1", "/work", SplitDir::Vertical, &["A=1".to_string()]);
        let seps: Vec<usize> = args.iter().enumerate().filter(|(_, a)| *a == ";").map(|(i, _)| i).collect();
        assert_eq!(seps.len(), 2, "{args:?}");
        assert_eq!(&args[..seps[0]], ["set-environment", "-r", "-t", "=lmux-p1", "LMUX_SESSION_ID"]);
        assert_eq!(&args[seps[0] + 1..seps[1]], ["set-environment", "-r", "-t", "=lmux-p1", "LMUX_CLI"]);
        assert_eq!(args[seps[1] + 1], "new-window");
        assert!(args.contains(&"A=1".to_string()) && args.contains(&"#{pane_id}".to_string()));
    }

    #[test]
    fn session_name_slugifies_the_distro() {
        assert_eq!(session_name("proj1", "Ubuntu"), "lmux-proj1-ubuntu");
        assert_eq!(session_name("p", "Ubuntu 22.04"), "lmux-p-ubuntu-22-04");
        assert_eq!(session_name("p", "한글 배포판"), "lmux-p-");
    }

    #[test]
    fn sock_path_is_per_project_and_lmux_session() {
        assert_eq!(sock_path("p1", "s7"), "/tmp/lmux/p1/s7.sock");
        assert_eq!(sock_path("../x", "a b"), "/tmp/lmux/x/a-b.sock", "경로를 벗어나는 글자는 걸러진다");
    }

    #[test]
    fn only_percent_numbers_are_accepted_as_pane_ids() {
        assert!(valid_pane_id("%0").is_ok());
        assert!(valid_pane_id("%123").is_ok());
        for bad in ["", "%", "3", "%1;kill-server", "%a", "lmux:0.1", "%1 -x"] {
            assert!(valid_pane_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_new_session_is_detached_and_reports_its_first_pane() {
        let a = new_session_args("lmux-p-ubuntu", "/home/u/proj");
        for flag in ["-d", "-P"] {
            assert!(a.iter().any(|x| x == flag), "{flag}");
        }
        assert!(a.windows(2).any(|w| w[0] == "-F" && w[1] == "#{pane_id}"));
        assert!(a.windows(2).any(|w| w[0] == "-c" && w[1] == "/home/u/proj"));
    }

    #[test]
    fn splitting_adds_a_pane_and_reports_its_id() {
        let v = split_args("=lmux-p", "/w", SplitDir::Vertical, &[]);
        assert_eq!(v[0], "new-window");
        assert!(v.contains(&"-d".to_string()));
        assert!(v.windows(2).any(|w| w[0] == "-F" && w[1] == "#{pane_id}"));
    }

    #[test]
    fn session_env_goes_to_the_new_window_with_dash_e() {
        let env = vec!["LMUX_SESSION_ID=s7".to_string(), "WSLENV=LMUX_SESSION_ID".to_string()];
        let v = split_args("=lmux-p:", "/w", SplitDir::Vertical, &env);
        assert!(v.windows(2).any(|w| w[0] == "-e" && w[1] == "LMUX_SESSION_ID=s7"), "{v:?}");
        assert!(v.windows(2).any(|w| w[0] == "-e" && w[1] == "WSLENV=LMUX_SESSION_ID"), "{v:?}");
        // -e는 -P·-F(출력 지정)와 섞이지 않는다.
        assert!(v.windows(2).any(|w| w[0] == "-F" && w[1] == "#{pane_id}"), "{v:?}");
    }

    #[test]
    fn only_tmux_3_2_or_newer_gets_env_injection() {
        for ok in ["tmux 3.2", "tmux 3.2a", "tmux 3.5a", "tmux 3.10", "tmux 4.0", "tmux next-3.4"] {
            assert!(supports_env(ok), "{ok}");
        }
        for bad in ["tmux 3.1c", "tmux 2.9a", "tmux 1.8", "tmux master", "", "tmux"] {
            assert!(!supports_env(bad), "{bad}");
        }
    }

    #[test]
    fn only_absence_errors_fall_through_to_the_next_wslenv_lookup() {
        for absent in ["tmux 실패: unknown variable: WSLENV", "tmux 실패: can't find session: lmux-p", "tmux 실패: no server running on /tmp/tmux-1000/default"] {
            assert!(is_absent(absent), "{absent}");
        }
        assert!(is_absent("tmux 실패: error connecting to /tmp/tmux-1000/default (No such file or directory)"));
        assert!(!is_absent("tmux 실패: error connecting to /tmp/tmux-1000/default (Permission denied)"));
        assert!(!is_absent("tmux 응답이 없어요"));
        assert!(!is_absent("wsl.exe를 실행하지 못했어요: 접근 거부"));
    }

    #[test]
    fn session_env_rejects_unsafe_session_ids() {
        assert!(session_env("Ubuntu", "lmux-x", "s1;rm", None).is_empty());
        assert!(session_env("Ubuntu", "lmux-x", "", None).is_empty());
    }

    /// 실제 WSL에서 새 pane의 셸이 환경 변수를 받고 `WSLENV`로 Windows 프로그램에 넘기는지.
    #[test]
    #[ignore = "실제 WSL Ubuntu 필요"]
    fn real_wsl_pane_receives_session_env() {
        let distro = "Ubuntu";
        check_tools(distro).unwrap();
        let name = format!("lmux-envtest-{}", std::process::id());
        let env = session_env(distro, &name, "s77", None);
        assert!(env.contains(&"LMUX_SESSION_ID=s77".to_string()), "{env:?}");
        let pane = create_pane(distro, &name, "/tmp", SplitDir::Vertical, "env-s77", &env).unwrap();
        // 주입 없이 만든 둘째 창은 첫 창의 값을 물려받지 않는다(값은 `new-window -e`로 그 창에만 들어간다).
        let second = create_pane(distro, &name, "/tmp", SplitDir::Vertical, "env-s78", &[]).unwrap();
        let second_file = format!("/tmp/{name}-second.txt");
        type_command(distro, &second, &format!("echo \"[$LMUX_SESSION_ID]\" > {second_file}")).unwrap();
        let file = format!("/tmp/{name}.txt");
        type_command(distro, &pane, &format!("echo \"$LMUX_SESSION_ID|$WSLENV\" > {file}")).unwrap();
        let mut got = String::new();
        for _ in 0..30 {
            got = exec(distro, "cat", std::slice::from_ref(&file), None).unwrap_or_default();
            if !got.is_empty() { break; }
            std::thread::sleep(Duration::from_millis(200));
        }
        let mut second_got = String::new();
        for _ in 0..30 {
            second_got = exec(distro, "cat", std::slice::from_ref(&second_file), None).unwrap_or_default();
            if !second_got.is_empty() { break; }
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = tmux(distro, &["kill-session".into(), "-t".into(), format!("={name}")], None);
        let _ = exec(distro, "rm", &["-f".into(), file, second_file], None);
        assert_eq!(second_got.trim(), "[]", "주입 없는 둘째 창이 첫 창의 ID를 물려받음: {second_got}");
        assert!(got.trim().starts_with("s77|") && got.contains("LMUX_SESSION_ID"), "{got}");
    }

    /// 이미 있는 세션의 새 창에도 `-e` 값과 claude 래퍼가 들어가는지(`set-environment -r` 뒤).
    #[test]
    #[ignore = "실제 WSL Ubuntu 필요"]
    fn real_wsl_typed_claude_gets_the_settings_file() {
        let distro = "Ubuntu";
        check_tools(distro).unwrap();
        let name = format!("lmux-claudetest-{}", std::process::id());
        let dir = format!("/tmp/{name}");
        let fake = format!("mkdir -p {dir} && printf '#!/bin/sh\\necho \"ARGS=$*\"\\n' > {dir}/claude && chmod +x {dir}/claude");
        exec(distro, "sh", &["-c".to_string(), fake], None).unwrap();
        create_pane(distro, &name, "/tmp", SplitDir::Vertical, "c-s1", &session_env(distro, &name, "s1", None)).unwrap();
        let mut env = session_env(distro, &name, "s2", None);
        env.push("LMUX_CLAUDE_SETTINGS=/mnt/c/h/s2.json".into());
        env.push(format!("BASH_FUNC_claude%%={}", crate::control::env::BASH_CLAUDE));
        let pane = create_pane(distro, &name, "/tmp", SplitDir::Vertical, "c-s2", &env).unwrap();
        let file = format!("{dir}/out.txt");
        type_command(distro, &pane, &format!("PATH={dir}:$PATH; {{ echo $LMUX_SESSION_ID; claude a b; }} > {file}")).unwrap();
        let mut got = String::new();
        for _ in 0..40 {
            got = exec(distro, "cat", std::slice::from_ref(&file), None).unwrap_or_default();
            if got.contains("ARGS=") { break; }
            std::thread::sleep(Duration::from_millis(250));
        }
        let _ = tmux(distro, &["kill-session".into(), "-t".into(), format!("={name}")], None);
        let _ = exec(distro, "rm", &["-rf".into(), dir], None);
        assert_eq!(got.trim(), "s2\nARGS=--settings /mnt/c/h/s2.json a b");
    }

    #[test]
    fn resizing_only_touches_a_pane_of_this_projects_tmux_session() {
        assert_eq!(
            resize_condition("lmux-7cdf637d-p1-ubuntu", "ab12cd34-s7"),
            "#{&&:#{||:#{==:#{session_name},lmux-7cdf637d-p1-ubuntu},#{==:#{session_group},lmux-7cdf637d-p1-ubuntu}},#{==:#{@lmux},ab12cd34-s7}}"
        );
    }

    /// 같은 창이 연결된 다른 tmux 세션(WSLmux 등, `new-session -t`)에도 속하면 pane의 `#{session_name}`은 연결 세션의
    /// 이름으로 풀린다. 그래도 크기는 바뀌어야 한다(2026-12-04: 조용히 건너뛰어 재시작 뒤 화면이 깨졌다).
    /// 실제 WSL: `cargo test grouped_session -- --ignored`
    #[test]
    #[ignore = "실제 WSL Ubuntu 필요"]
    fn grouped_session_does_not_block_resize() {
        let distro = "Ubuntu";
        check_tools(distro).unwrap();
        let name = format!("lmux-e2e-grp-{}", std::process::id());
        let pane = create_pane(distro, &name, "/tmp", SplitDir::Vertical, "sg", &[]).unwrap();
        let linked = format!("wslmux-e2e-{}", std::process::id());
        let args = ["new-session", "-d", "-t", &name, "-s", &linked, "-x", "181", "-y", "40"].map(String::from);
        tmux(distro, &args, None).unwrap();
        let size = |p: &str| tmux(distro, &["display-message", "-p", "-t", p, "#{window_width}x#{window_height}"].map(String::from), None).unwrap();
        let seen = tmux(distro, &["display-message", "-p", "-t", &pane, "#{session_name}"].map(String::from), None).unwrap();
        let result = resize_pane(distro, &name, &pane, "sg", 107, 38);
        let after = size(&pane);
        let _ = tmux(distro, &["kill-session".into(), "-t".into(), format!("={linked}")], None);
        let _ = remove_pane(distro, &pane, "/tmp/lmux/e2e-grp.sock", "sg");
        let _ = tmux(distro, &["kill-session".into(), "-t".into(), format!("={name}")], None);
        assert_eq!(seen.trim(), linked, "전제: 연결 세션 이름으로 풀린다");
        result.unwrap();
        assert_eq!(after.trim(), "107x38", "연결 세션이 있어도 크기가 적용돼야 한다");
    }

    #[test]
    fn the_pane_border_line_is_turned_off_for_that_window_only() {
        // 사용자의 tmux 설정(`pane-border-status top` 등)이 pane 높이를 1행 가져가면 에이전트가 줄 되돌리기를 틀린다. 이 창만 끈다.
        let script = relay_script("%4", "/tmp/lmux/p/s1.sock").unwrap();
        assert!(script.starts_with("tmux set-option -w -t %4 pane-border-status off"), "{script}");
    }

    #[test]
    fn the_relay_listens_on_the_socket_and_survives_reconnects() {
        // fork: 클라이언트(Lmux)가 끊겨도 listener가 남아 다시 붙을 수 있다.
        let script = relay_script("%4", "/tmp/lmux/p/s1.sock").unwrap();
        assert!(script.contains("tmux pipe-pane -IO -t %4 'socat UNIX-LIS''TEN:/tmp/lmux/p/s1.sock,reuseaddr,fork -'"), "{script}");
    }

    /// 실제 WSL Ubuntu(tmux·socat 필요)에서 pane을 만들고 입력·중계·삭제를 해 본다.
    /// 평소 `cargo test`에서는 건너뛴다: `cargo test wsl_tmux -- --ignored`
    #[test]
    #[ignore = "실제 WSL Ubuntu 필요"]
    fn real_wsl_pane_lifecycle() {
        let distro = "Ubuntu";
        check_tools(distro).unwrap();
        let name = format!("lmux-e2e-{}", std::process::id());
        let sock = format!("/tmp/lmux/e2e-{}/s1.sock", std::process::id());
        let a = create_pane(distro, &name, "/tmp", SplitDir::Vertical, "sa", &[]).unwrap();
        let b = create_pane(distro, &name, "/tmp", SplitDir::Vertical, "sb", &[]).unwrap();
        assert_ne!(a, b);
        assert!(pane_alive(distro, &a, "sa") && pane_alive(distro, &b, "sb"));
        assert!(!pane_alive(distro, &a, "sb"), "다른 세션의 소유 표시");
        // 순서는 tmux가 비어 있는 창 번호를 다시 쓰므로 정해져 있지 않다. 임시 첫 창이 남아 있지 않은지(둘뿐)만 본다.
        let mut listed = list_panes(distro, &name).unwrap();
        listed.sort();
        let mut expected = [a.clone(), b.clone()];
        expected.sort();
        assert_eq!(listed, expected);
        resize_pane(distro, &name, &a, "sa", 100, 30).unwrap();
        resize_pane(distro, &name, &b, "sb", 80, 20).unwrap();
        let size_a = tmux(distro, &["display-message", "-p", "-t", &a, "#{pane_width}"].map(String::from), None).unwrap();
        resize_pane(distro, &name, &a, "sb", 50, 10).unwrap(); // 소유자가 다르면 건드리지 않는다
        let after = tmux(distro, &["display-message", "-p", "-t", &a, "#{pane_width}"].map(String::from), None).unwrap();
        assert_eq!(size_a, after, "다른 세션의 소유 표시로는 크기를 바꾸지 못한다");
        let size = |p: &str| tmux(distro, &["display-message", "-p", "-t", p, "#{pane_width}x#{pane_height}"].map(String::from), None).unwrap();
        assert_ne!(size(&a).trim(), size(&b).trim(), "pane마다 크기가 따로여야 한다");
        assert!(size(&b).trim().ends_with("x20"), "테두리 줄이 높이를 가져가면 안 된다: {}", size(&b));
        refresh(distro, &a, &sock).unwrap();
        arm_relay(distro, &a, &sock).unwrap();
        let listeners = |sock: &str| -> usize {
            let script = ["-c".to_string(), format!("pgrep -fc '[U]NIX-LISTEN:{sock},' || true")];
            exec(distro, "sh", &script, None).unwrap().trim().parse().unwrap()
        };
        let one_relay = listeners(&sock);
        assert!(one_relay > 0, "중계가 떠 있어야 한다");
        arm_relay(distro, &a, &sock).unwrap(); // 다시 걸어도 된다
        assert_eq!(listeners(&sock), one_relay, "이전 listener가 남아 쌓이면 안 된다");
        // 위험한 글(따옴표·한글·끝의 `;`·여러 줄)이 그대로 입력되는지
        let text = "echo 'it\"s' 한글 && echo end;\necho second";
        type_command(distro, &a, text).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        let shown = tmux(distro, &["capture-pane".into(), "-p".into(), "-t".into(), a.clone()], None).unwrap();
        assert!(shown.contains("한글") && shown.contains("second"), "{shown}");
        // 가운데 pane을 닫아도 다른 pane의 id는 그대로다
        remove_pane(distro, &b, &sock, "sa").unwrap(); // 남의 pane은 닫지 않는다
        assert!(pane_alive(distro, &b, "sb"));
        remove_pane(distro, &a, &sock, "sa").unwrap();
        assert!(!pane_alive(distro, &a, "sa") && pane_alive(distro, &b, "sb"));
        remove_pane(distro, &b, &sock, "sb").unwrap(); // 마지막 pane이면 세션도 사라진다
        assert_eq!(listeners(&sock), 0, "pane을 지우면 listener도 끝난다");
        assert!(tmux(distro, &["has-session".into(), "-t".into(), format!("={name}")], None).is_err());
    }

    /// 실제 ConPTY → wsl.exe → socat → tmux pane 전체 경로. 입력과 출력이 모두 오가고,
    /// Lmux 쪽 연결이 끊겼다가 다시 붙어도 같은 pane에서 이어지는지 본다.
    #[test]
    #[ignore = "실제 WSL Ubuntu 필요"]
    fn real_conpty_relay_round_trip_and_reconnect() {
        use portable_pty::{PtySize, native_pty_system};
        let distro = "Ubuntu";
        let id = std::process::id();
        let name = format!("lmux-e2e-rt-{id}");
        let sock = format!("/tmp/lmux/e2e-rt-{id}/s1.sock");
        let pane = create_pane(distro, &name, "/tmp", SplitDir::Vertical, "s1", &[]).unwrap();
        arm_relay(distro, &pane, &sock).unwrap();

        let connect = || {
            let pty = native_pty_system()
                .openpty(PtySize { rows: 30, cols: 100, pixel_width: 0, pixel_height: 0 })
                .unwrap();
            let child = pty.slave.spawn_command(crate::shell::wsl_socat_proxy(distro, &sock, None).unwrap()).unwrap();
            let out = std::sync::Arc::new(Mutex::new(String::new()));
            let writer = std::sync::Arc::new(Mutex::new(pty.master.take_writer().unwrap()));
            let mut reader = pty.master.try_clone_reader().unwrap();
            let (sink, reply) = (out.clone(), writer.clone());
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = reader.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                    // ConPTY는 시작할 때 커서 위치를 묻고 답을 기다린다(xterm.js가 하는 일).
                    if text.contains("\x1b[6n") {
                        let _ = reply.lock().unwrap().write_all(b"\x1b[1;1R");
                    }
                    sink.lock().unwrap().push_str(&text);
                }
            });
            (pty, child, out, writer)
        };
        let wait_for = |out: &std::sync::Arc<Mutex<String>>, needle: &str| {
            for _ in 0..80 {
                if out.lock().unwrap().contains(needle) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("{needle} 가 나타나지 않았어요: {:?}", out.lock().unwrap());
        };

        let (pty, mut child, out, writer) = connect();
        // pane 쪽에서 입력한 것이 Lmux로 나온다(계산 결과 42는 입력한 글에는 없다).
        type_command(distro, &pane, "echo RT-$((6*7))").unwrap();
        wait_for(&out, "RT-42");
        // Lmux 쪽에서 입력한 것이 pane으로 들어간다.
        writer.lock().unwrap().write_all(b"echo IN-$((5*5))\r").unwrap();
        wait_for(&out, "IN-25");

        // Lmux 연결이 끊겨도 pane은 살아 있고, 다시 붙으면 이어진다.
        drop(writer);
        let _ = child.kill();
        drop(pty);
        std::thread::sleep(Duration::from_millis(500));
        assert!(pane_alive(distro, &pane, "s1"));
        let (pty2, mut child2, out2, writer2) = connect();
        std::thread::sleep(Duration::from_millis(700));
        writer2.lock().unwrap().write_all(b"echo AGAIN-$((7*7))\r").unwrap();
        wait_for(&out2, "AGAIN-49");
        let _ = child2.kill();
        drop(pty2);
        remove_pane(distro, &pane, &sock, "s1").unwrap();
    }

    /// 이미 대체 화면에 들어간 pane에 나중에 붙어도 xterm이 그 모드를 먼저 알게 되는지(ConPTY를 거쳐 실제로 도착하는지)와,
    /// 일반 pane에는 아무것도 덧붙이지 않는지 본다. 모드는 중계를 걸기 **전에** 켜서, 도착한 신호가 중계 출력이 아님을 보장한다.
    #[test]
    #[ignore = "실제 WSL Ubuntu 필요"]
    fn real_conpty_relay_announces_the_panes_screen_modes_first() {
        use portable_pty::{PtySize, native_pty_system};
        let distro = "Ubuntu";
        let id = std::process::id();
        let name = format!("lmux-e2e-modes-{id}");
        let attach = |pane: &str, owner: &str| {
            let sock = format!("/tmp/lmux/e2e-modes-{id}/{owner}.sock");
            arm_relay(distro, pane, &sock).unwrap();
            let pty = native_pty_system().openpty(PtySize { rows: 30, cols: 100, pixel_width: 0, pixel_height: 0 }).unwrap();
            let child = pty.slave.spawn_command(crate::shell::wsl_socat_proxy(distro, &sock, Some(pane)).unwrap()).unwrap();
            let out = std::sync::Arc::new(Mutex::new(String::new()));
            let writer = std::sync::Arc::new(Mutex::new(pty.master.take_writer().unwrap()));
            let mut reader = pty.master.try_clone_reader().unwrap();
            let (sink, reply) = (out.clone(), writer.clone());
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = reader.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                    if text.contains("\x1b[6n") {
                        let _ = reply.lock().unwrap().write_all(b"\x1b[1;1R");
                    }
                    sink.lock().unwrap().push_str(&text);
                }
            });
            (pty, child, out, sock)
        };
        let wait_for = |out: &std::sync::Arc<Mutex<String>>, needle: &str| {
            for _ in 0..80 {
                if out.lock().unwrap().contains(needle) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("{needle} 가 나타나지 않았어요: {:?}", out.lock().unwrap());
        };

        // 1) 대체 화면 + 마우스 추적을 켠 pane에 나중에 붙는다.
        let alt = create_pane(distro, &name, "/tmp", SplitDir::Vertical, "sa", &[]).unwrap();
        type_command(distro, &alt, r"printf '\033[?1049h\033[?1002h\033[?1006h'").unwrap();
        std::thread::sleep(Duration::from_millis(800)); // 중계를 걸기 전에 모드가 켜지게 한다
        let (pty_a, mut child_a, out_a, sock_a) = attach(&alt, "sa");
        type_command(distro, &alt, "echo MODES-$((6*7))").unwrap();
        wait_for(&out_a, "MODES-42"); // socat이 실제로 이어졌다
        let text = out_a.lock().unwrap().clone();
        let at = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("{needle} 없음: {text:?}"));
        assert!(at("\x1b[?1049h") < at("MODES-42"), "대체 화면 신호는 중계 출력보다 먼저 와야 한다: {text:?}");
        assert!(text.contains("\x1b[?1002h") && text.contains("\x1b[?1006h"), "{text:?}");
        let _ = child_a.kill();
        drop(pty_a);

        // 2) 일반 pane에는 모드 신호를 덧붙이지 않는다.
        let plain = create_pane(distro, &name, "/tmp", SplitDir::Vertical, "sp", &[]).unwrap();
        let (pty_p, mut child_p, out_p, sock_p) = attach(&plain, "sp");
        type_command(distro, &plain, "echo PLAIN-$((5*5))").unwrap();
        wait_for(&out_p, "PLAIN-25");
        let text = out_p.lock().unwrap().clone();
        assert!(!text.contains("\x1b[?1049h") && !text.contains("\x1b[?1002h"), "{text:?}");
        let _ = child_p.kill();
        drop(pty_p);
        remove_pane(distro, &alt, &sock_a, "sa").unwrap();
        remove_pane(distro, &plain, &sock_p, "sp").unwrap();
    }

    #[test]
    fn size_records_are_dropped_when_a_pane_is_recreated() {
        // 같은 %N·같은 크기로 pane을 다시 만들면 이전 기록 때문에 첫 크기가 건너뛰어지면 안 된다.
        SIZES.lock().unwrap().get_or_insert_with(Default::default).insert("sx/%0".into(), 1);
        SIZES.lock().unwrap().get_or_insert_with(Default::default).insert("sy/%0".into(), 2);
        forget_sizes("sx");
        let map = SIZES.lock().unwrap();
        let map = map.as_ref().unwrap();
        assert!(!map.contains_key("sx/%0") && map.contains_key("sy/%0"));
    }

    #[test]
    fn the_kill_condition_checks_the_owner_inside_the_tmux_server() {
        assert_eq!(kill_condition("ab12cd34-s7"), "#{==:#{@lmux},ab12cd34-s7}");
    }

    #[test]
    #[ignore = "실제 WSL Ubuntu 필요"]
    fn real_odd_folder_names_stay_literal_and_nothing_runs() {
        let distro = "Ubuntu";
        let id = std::process::id();
        let base = format!("/tmp/lmux-odd-{id}");
        let names = [
            format!("{base}/a#(touch /tmp/lmux-pwn-{id})b"),
            format!("{base}/c#{{pane_id}} 한글"),
            format!("{base}/d#[fg=red]e"),
            format!("{base}/f##[g"),
            format!("{base}/h#,i#j#"),
        ];
        exec(distro, "sh", &["-c".to_string(), format!("rm -f /tmp/lmux-pwn-{id}")], None).unwrap();
        let name = format!("lmux-e2e-odd-{id}");
        // 기준 pane을 남겨 두면 아래 pane들은 모두 `split-window` 경로로 만들어진다.
        let keep = create_pane(distro, &name, "/tmp", SplitDir::Vertical, "keep", &[]).unwrap();
        let missing = create_pane(distro, &name, &format!("{base}/없는폴더"), SplitDir::Vertical, "kx", &[]);
        assert!(missing.is_err(), "없는 폴더는 홈에서 열지 않고 오류로 알린다");
        for (i, dir) in names.iter().enumerate() {
            exec(distro, "mkdir", &["-p".into(), dir.clone()], None).unwrap();
            let owner = format!("so{i}");
            let pane = create_pane(distro, &name, dir, SplitDir::Vertical, &owner, &[]).unwrap();
            let args = ["display-message", "-p", "-t", &pane, "#{pane_current_path}"].map(String::from);
            assert_eq!(tmux(distro, &args, None).unwrap().trim(), dir, "시작 폴더가 달라졌다");
            assert!(!starts_in(distro, &pane, "/etc"), "다른 폴더를 같다고 하면 안 된다");
            assert!(!starts_in(distro, &pane, "/없는/폴더"), "열 수 없는 폴더를 같다고 하면 안 된다");
            remove_pane(distro, &pane, "/tmp/lmux/none.sock", &owner).unwrap();
        }
        let check = ["-c".to_string(), format!("test ! -e /tmp/lmux-pwn-{id}")];
        exec(distro, "sh", &check, None).expect("폴더 이름의 #(명령)이 실행됐다");
        assert!(create_pane(distro, &name, "/tmp/끝;", SplitDir::Vertical, "so9", &[]).is_err(), ";로 끝나는 폴더는 거절");
        remove_pane(distro, &keep, "/tmp/lmux/none.sock", "keep").unwrap();
        let _ = exec(distro, "rm", &["-rf".into(), base], None);
    }

    #[test]
    fn folder_names_are_not_read_as_tmux_formats() {
        // `#(명령)`이 든 폴더 이름이 tmux의 포맷 해석으로 실행되면 안 된다.
        assert_eq!(tmux_literal("/mnt/c/a#(touch x)b"), "/mnt/c/a##(touch x)b");
        assert_eq!(tmux_literal("a#[b"), "a#[b", "#[는 그대로");
        assert_eq!(tmux_literal("a##[b"), "a##[b", "[ 바로 앞의 해시 덩어리도 그대로");
        assert_eq!(tmux_literal("x##y#z"), "x####y##z");
        assert_eq!(tmux_literal("m#x#[y"), "m##x#[y");
        assert_eq!(tmux_literal("end#"), "end##");
        let a = new_session_args("lmux-p-ubuntu", "/w/#{pane_id}");
        assert!(a.contains(&"/w/##{pane_id}".to_string()), "{a:?}");
        let s = split_args("=lmux-p:", "/w/#(x)", SplitDir::Vertical, &[]);
        assert!(s.contains(&"/w/##(x)".to_string()), "{s:?}");
    }

    #[test]
    fn a_pane_is_ours_only_if_the_owner_tag_matches() {
        // tmux 서버가 다시 시작되면 pane 번호가 0부터 다시 매겨진다. 번호만 믿으면 남의 pane을 쓰거나 닫는다.
        assert!(owned_by("%3 0 s7\n", "%3", "s7"));
        assert!(!owned_by("%3 0 s8", "%3", "s7"), "다른 Lmux 세션의 pane");
        assert!(!owned_by("%3 0 ", "%3", "s7"), "표시가 없는 pane(사용자가 만든 것)");
        assert!(!owned_by("%3 1 s7", "%3", "s7"), "죽은 pane");
        assert!(!owned_by("%4 0 s7", "%3", "s7"), "다른 번호");
        assert!(!owned_by("", "%3", "s7"));
        assert!(valid_owner("s7") && valid_owner("a-b_1"));
        assert!(!valid_owner("") && !valid_owner("s7 x") && !valid_owner("s7;kill-server"));
    }

    #[test]
    fn a_resize_burst_applies_only_the_last_size_once() {
        // 끌어서 창 크기를 바꾸면 크기 알림이 연달아 온다. 마지막 크기만 적용한다.
        // 요청 순번 1(100열) → 2(120열) → 3(100열): 마지막 순번만 적용한다(첫 100열은 건너뜀).
        assert!(should_apply(3, 3));
        assert!(!should_apply(3, 1), "크기가 같아도 이전 요청은 건너뛴다");
        assert!(!should_apply(3, 2));
        // 같은 크기를 나중에 다시 요청하면 새 순번이라 적용한다(같은 창의 다른 pane이 너비를 바꿨을 수 있다).
        assert!(should_apply(4, 4));
    }

    /// 실제 WSL에서: pane 아래의 codex 프로세스와 잠금 파일이 `codex_probe`에 나와야 한다. LMUX_TEST_PANE=%번호
    #[test]
    #[ignore = "실제 WSL의 tmux pane에서 Codex가 돌고 있어야 한다"]
    fn real_wsl_codex_probe_lists_the_codex_under_a_pane() {
        let pane = std::env::var("LMUX_TEST_PANE").unwrap_or_else(|_| "%0".into());
        let owner = std::env::var("LMUX_TEST_OWNER").unwrap_or_default();
        let out = codex_probe("Ubuntu", &pane, &owner).expect("probe");
        println!("{out}");
        let (starts, locks) = crate::codex_resume::parse_probe(&out);
        assert!(!starts.is_empty(), "pane 아래 codex 프로세스를 찾지 못했다: {out}");
        assert!(!locks.is_empty(), "잠금 파일이 없다: {out}");
        println!("pick = {:?}", crate::codex_resume::pick(&locks, &starts, std::time::SystemTime::now() + std::time::Duration::from_secs(60)));
    }

    #[test]
    fn pane_lists_keep_only_pane_ids() {
        assert_eq!(parse_pane_list("%3\n%5\n\n경고 문구\n %7 \n"), ["%3", "%5", "%7"]);
        assert!(parse_pane_list("").is_empty());
    }

    #[test]
    fn a_login_shell_is_redrawn_with_a_key_and_other_programs_with_a_signal() {
        for shell in ["bash", "zsh", "sh"] {
            assert!(is_shell(shell), "{shell}");
        }
        for program in ["claude", "codex", "node", "vim"] {
            assert!(!is_shell(program), "{program}");
        }
    }

    #[test]
    fn long_text_goes_through_a_named_buffer_not_the_command_line() {
        assert_eq!(load_buffer_args("lmux4"), ["load-buffer", "-b", "lmux4", "-"]);
        assert_eq!(paste_buffer_args("lmux4", "%4"), ["paste-buffer", "-d", "-b", "lmux4", "-t", "%4"]);
    }
}
