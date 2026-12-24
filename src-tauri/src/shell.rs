//! 셸 감지와 실행 명령. 실행 파일은 PATH를 뒤지지 않고 정해진 설치 위치의 절대 경로만 쓴다.

use crate::agent::ShellKind;
use portable_pty::CommandBuilder;
use serde::Serialize;
use std::ffi::OsStr;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const ATTRIBUTE_DIRECTORY: u32 = 0x10;
const ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WSL_TIMEOUT: Duration = Duration::from_secs(5);
const WSL_PREFIX: &str = "wsl:";

/// PowerShell을 UTF-8로 시작시키는 초기화 명령.
const PS_UTF8: &str = "[Console]::InputEncoding = [Console]::OutputEncoding = \
    [System.Text.UTF8Encoding]::new($false); $OutputEncoding = [Console]::OutputEncoding";

#[derive(Serialize, Clone, Debug)]
pub struct ShellInfo {
    pub id: String,
    pub name: String,
}

/// Windows에 맡겨 프로그램이나 웹 주소를 연다. 우리 입출력을 물려주지 않는다. 실패하면 오류 번호를 준다.
pub fn execute(target: &OsStr, args: &str) -> Result<(), isize> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide = |s: &OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (target, args) = (wide(target), wide(OsStr::new(args)));
    // SAFETY: 두 글자열은 0으로 끝나고 호출이 끝날 때까지 살아 있다. 나머지 포인터는 비워도 된다.
    let code = unsafe { ShellExecuteW(std::ptr::null_mut(), std::ptr::null(), target.as_ptr(), args.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) } as isize;
    // 32보다 크면 성공이다.
    if code > 32 { Ok(()) } else { Err(code) }
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

pub(crate) fn system32(file: &str) -> PathBuf {
    env_dir("SystemRoot")
        .unwrap_or_else(|| r"C:\Windows".into())
        .join("System32")
        .join(file)
}

fn powershell7_path() -> Option<PathBuf> {
    let msi = env_dir("ProgramFiles")
        .map(|d| d.join(r"PowerShell\7\pwsh.exe"))
        .filter(|p| p.is_file());
    // 스토어 앱 실행 별칭은 재분석 지점이라 일반 파일 검사에 실패한다. 그 형태만 받는다.
    let store = || {
        env_dir("LOCALAPPDATA")
            .map(|d| d.join(r"Microsoft\WindowsApps\pwsh.exe"))
            .filter(|p| {
                p.symlink_metadata().is_ok_and(|m| {
                    m.file_attributes() & (ATTRIBUTE_DIRECTORY | ATTRIBUTE_REPARSE_POINT)
                        == ATTRIBUTE_REPARSE_POINT
                })
            })
    };
    msi.or_else(store)
}

/// PowerShell 7(MSI 설치 또는 스토어 설치)이 있으면 그것을, 없으면 Windows PowerShell을 쓴다.
pub fn powershell_path() -> PathBuf {
    powershell7_path().unwrap_or_else(|| system32(r"WindowsPowerShell\v1.0\powershell.exe"))
}

fn git_bash_path() -> Option<PathBuf> {
    [
        ("ProgramFiles", r"Git\bin\bash.exe"),
        ("ProgramFiles(x86)", r"Git\bin\bash.exe"),
        ("LOCALAPPDATA", r"Programs\Git\bin\bash.exe"),
    ]
    .iter()
    .filter_map(|(base, rest)| env_dir(base).map(|d| d.join(rest)))
    .find(|p| p.is_file())
}

/// `wsl.exe -l -q`의 UTF-16LE 출력에서 배포판 이름을 읽는다.
pub fn parse_wsl_list(bytes: &[u8]) -> Vec<String> {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .collect();
    String::from_utf16_lossy(&units)
        .lines()
        .map(|line| line.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}'))
        // Docker Desktop의 내부 배포판은 작업용 셸이 아니다.
        .filter(|name| !name.is_empty() && !name.starts_with("docker-desktop"))
        .map(String::from)
        .collect()
}

/// WSL이 없거나 응답하지 않으면 빈 목록.
pub(crate) fn wsl_distros() -> Vec<String> {
    wsl_list(&["-l", "-q"])
}

/// 지금 **켜져 있는** 배포판만. `\\wsl$`를 읽으면 꺼진 배포판이 시작되므로(부팅 직후 WSL 오류 알림의 원인이 될 수 있다),
/// 계정 확인처럼 꼭 켤 필요 없는 읽기는 이 목록에만 한다. 켜진 배포판이 없을 때 나오는 안내 문장은 전체 목록과 겹치지 않아 걸러진다.
pub(crate) fn wsl_running_distros() -> Vec<String> {
    let all = wsl_distros();
    wsl_list(&["-l", "--running", "-q"]).into_iter().filter(|name| all.contains(name)).collect()
}

fn wsl_list(args: &[&str]) -> Vec<String> {
    let mut command = Command::new(system32("wsl.exe"));
    command
        .args(args)
        .env_remove("WSL_UTF8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    let Ok(mut child) = command.spawn() else {
        return Vec::new();
    };
    // 출력은 짧아 파이프가 차지 않으므로 끝난 뒤에 읽는다.
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(None) if start.elapsed() < WSL_TIMEOUT => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }
    let mut output = Vec::new();
    if let Some(mut pipe) = child.stdout.take()
        && pipe.read_to_end(&mut output).is_err()
    {
        return Vec::new();
    }
    parse_wsl_list(&output)
}

/// 이 PC에서 고를 수 있는 셸. WSL 확인은 몇 초 걸릴 수 있어 뺄 수 있다.
pub fn list(include_wsl: bool) -> Vec<ShellInfo> {
    let info = |id: &str, name: &str| ShellInfo {
        id: id.into(),
        name: name.into(),
    };
    let ps = if powershell7_path().is_some() {
        "PowerShell 7"
    } else {
        "Windows PowerShell"
    };
    let mut shells = vec![info("powershell", ps)];
    let distros = if include_wsl {
        wsl_distros()
    } else {
        Vec::new()
    };
    for distro in distros {
        shells.push(info(
            &format!("{WSL_PREFIX}{distro}"),
            &format!("WSL · {distro}"),
        ));
    }
    if git_bash_path().is_some() {
        shells.push(info("gitbash", "Git Bash"));
    }
    shells.push(info("cmd", "cmd"));
    shells
}

/// 셸 id의 인용 규칙. 모르는 id는 오류.
pub fn kind(id: &str) -> Result<ShellKind, String> {
    match id {
        "powershell" => Ok(ShellKind::PowerShell),
        "cmd" => Ok(ShellKind::Cmd),
        "gitbash" => Ok(ShellKind::Posix),
        _ => id
            .strip_prefix(WSL_PREFIX)
            // 이름이 `-`로 시작하면 wsl.exe의 옵션이 된다.
            .filter(|distro| !distro.is_empty() && !distro.starts_with('-'))
            .map(|_| ShellKind::Posix)
            .ok_or_else(|| format!("알 수 없는 셸이에요: {id}")),
    }
}

/// `\\wsl$\<배포판>\…` 경로는 배포판 안의 경로로 바꾼다. 그 밖에는 그대로 둔다.
pub fn wsl_path(cwd: &str, distro: &str) -> Result<String, String> {
    let Some(share) = cwd.strip_prefix(r"\\") else {
        return Ok(cwd.into());
    };
    let mut parts = share.splitn(3, '\\');
    let host = parts.next().unwrap_or_default();
    if !host.eq_ignore_ascii_case("wsl$") && !host.eq_ignore_ascii_case("wsl.localhost") {
        return Ok(cwd.into());
    }
    let owner = parts.next().unwrap_or_default();
    if owner.to_lowercase() != distro.to_lowercase() {
        return Err(format!(
            "이 폴더는 WSL {owner} 안에 있어요. {distro} 셸에서는 열 수 없어요"
        ));
    }
    Ok(format!(
        "/{}",
        parts.next().unwrap_or_default().replace('\\', "/")
    ))
}

/// 에이전트 명령을 셸에 넘기는 환경 변수. 인수 인용을 거치지 않는다.
const RUN_ENV: &str = "LMUX_CMD";
/// PowerShell은 프로필을 읽은 뒤 `-Command`를 실행한다. 변수는 에이전트에 물려주지 않는다.
const PS_RUN: &str = "$lmux = $env:LMUX_CMD; Remove-Item Env:LMUX_CMD; Invoke-Expression $lmux";

/// 로그인 셸이 시작 파일을 읽은 뒤 명령을 실행하고, 끝나면 대화형 셸을 남긴다.
/// 에이전트가 물려받지 않게 변수는 먼저 지우고, 남는 셸은 로그인 시작 파일을 다시 읽지 않는다.
fn posix_run(next: &str) -> String {
    // 자동 내보내기(`set -a`)나 이미 내보낸 같은 이름이 있어도 복사본이 넘어가지 않게 한다.
    format!(
        "set +a; unset lmux; lmux=${RUN_ENV}; unset {RUN_ENV}; eval \"$lmux\"; unset lmux; exec {next} -i"
    )
}

/// WSL에서는 bash가 있으면 bash, 없으면 sh로 `$0`의 스크립트를 실행한다.
const WSL_LOGIN: &str = "S=$(command -v bash || command -v sh); exec \"$S\" -lic \"$0\"";

/// `cwd`에서 시작하는 셸 명령. `run`은 셸이 뜨면 실행할 명령 줄이다.
/// 시작 파일이 입력을 읽어도 빼앗기지 않게 시작 인수로 넘기고, 그럴 수 없는 cmd만
/// 돌려받은 줄을 셸이 뜬 뒤 입력한다.
pub fn command(
    id: &str,
    cwd: &str,
    run: Option<&str>,
) -> Result<(CommandBuilder, Option<String>), String> {
    kind(id)?;
    if id == "cmd" && cwd.starts_with(r"\\") {
        return Err("cmd는 네트워크 경로를 시작 폴더로 쓸 수 없어요".into());
    }
    // 없는 폴더를 넘기면 다른 폴더에서 셸이 뜬다.
    if !Path::new(cwd).is_dir() {
        return Err(format!("프로젝트 폴더가 없어요: {cwd}"));
    }
    let mut cmd;
    let mut typed = None;
    if let Some(distro) = id.strip_prefix(WSL_PREFIX) {
        cmd = CommandBuilder::new(system32("wsl.exe"));
        cmd.args(["-d", distro, "--cd", &wsl_path(cwd, distro)?]);
        if let Some(line) = run {
            // `--exec`는 기본 셸이 인수를 다시 해석하지 않게 한다.
            let script = posix_run("\"${SHELL:-sh}\"");
            cmd.args(["--exec", "sh", "-c", WSL_LOGIN, &script]);
            cmd.env(RUN_ENV, line);
        }
        // 이 목록에 있는 변수만 WSL 안으로 전달된다. 데이터 폴더를 따로 쓰는 앱(미리보기)은 그 폴더도 넘겨
        // WSL에서 부른 `lmuxctl.exe`가 다른 Lmux(설치판)에 붙지 않게 한다.
        let mut add: Vec<String> = Vec::new();
        if run.is_some() {
            add.push(format!("{RUN_ENV}/u"));
        }
        if std::env::var("LMUX_DATA_DIR").is_ok_and(|d| !d.is_empty()) {
            add.push("LMUX_DATA_DIR".into());
        }
        if !add.is_empty() {
            let add = add.join(":");
            let shared = match cmd.get_env("WSLENV").and_then(|v| v.to_str()) {
                Some(list) if !list.is_empty() => format!("{list}:{add}"),
                _ => add,
            };
            cmd.env("WSLENV", shared);
        }
        // 시작 폴더는 --cd로 넘긴다. 네트워크 경로는 프로세스 폴더로 쓰지 않는다.
        if let Some(home) = env_dir("USERPROFILE") {
            cmd.cwd(home);
        }
    } else {
        match id {
            "cmd" => {
                cmd = CommandBuilder::new(system32("cmd.exe"));
                // 전체 경로로 불러야 프로젝트 폴더의 `chcp.cmd`가 실행되지 않는다.
                let utf8 = format!("{} 65001>nul", system32("chcp.com").display());
                // 에이전트를 띄울 때는 입력을 읽는 AutoRun이 시작 명령을 가져가지 않게 건너뛴다.
                if run.is_some() {
                    cmd.arg("/D");
                }
                // 지연 확장이 켜져 있으면 첫 지시의 `!`가 바뀐다.
                cmd.args(["/V:OFF", "/K", &utf8]);
                typed = run.map(String::from);
            }
            "gitbash" => {
                let bash = git_bash_path().ok_or("Git Bash를 찾지 못했어요")?;
                cmd = CommandBuilder::new(bash);
                cmd.args(["--login", "-i"]);
                if let Some(line) = run {
                    cmd.args(["-c", &posix_run("bash")]);
                    cmd.env(RUN_ENV, line);
                }
                // 로그인 셸이 홈 폴더로 옮기지 않게 한다.
                cmd.env("CHERE_INVOKING", "1");
                if std::env::var_os("LANG").is_none() {
                    cmd.env("LANG", "ko_KR.UTF-8");
                }
            }
            _ => {
                cmd = CommandBuilder::new(powershell_path());
                let init = match run {
                    Some(line) => {
                        cmd.env(RUN_ENV, line);
                        format!("{PS_UTF8}; {}; {PS_RUN}", crate::control::env::PS_CLAUDE)
                    }
                    None => format!("{PS_UTF8}; {}", crate::control::env::PS_CLAUDE),
                };
                cmd.args(["-NoLogo", "-NoExit", "-Command", &init]);
            }
        }
        cmd.cwd(cwd);
    }
    prepare_env(&mut cmd);
    Ok((cmd, typed))
}

/// tmux pane 중계 소켓에 연결해 ConPTY와 이어 주는 셸 스크립트.
/// `pane`(tmux pane 번호, 호출자가 검증)을 주면 연결 직전에 그 pane의 화면 모드(대체 화면·마우스 추적)를 읽어 터미널에 먼저 알린다.
pub(crate) fn socat_proxy_script(sock_path: &str, pane: Option<&str>) -> String {
    let modes = pane.map_or_else(String::new, |pane| {
        format!(
            "set -- $(tmux display-message -p -t '{pane}' '#{{alternate_on}} #{{mouse_standard_flag}} #{{mouse_button_flag}} #{{mouse_all_flag}} #{{mouse_sgr_flag}}' 2>/dev/null); \
             [ \"$1\" = 1 ] && printf '\\033[?1049h'; [ \"$2\" = 1 ] && printf '\\033[?1000h'; [ \"$3\" = 1 ] && printf '\\033[?1002h'; \
             [ \"$4\" = 1 ] && printf '\\033[?1003h'; [ \"$5\" = 1 ] && printf '\\033[?1006h'; "
        )
    });
    format!("stty raw -echo; {modes}exec socat UNIX-CONNECT:'{sock_path}',retry=5,interval=0.2 -")
}

/// WSL tmux pane에 붙는 ConPTY 명령. 작업 폴더는 필요 없다(pane의 셸이 이미 그 폴더에 있다).
pub fn wsl_socat_proxy(distro: &str, sock_path: &str, pane: Option<&str>) -> Result<CommandBuilder, String> {
    kind(&format!("{WSL_PREFIX}{distro}"))?; // 배포판 이름 검증(`-`로 시작하는 이름 등 거절)
    if let Some(pane) = pane {
        crate::wsl_tmux::valid_pane_id(pane)?; // 셸 스크립트에 넣으므로 `%숫자` 꼴만 받는다
    }
    let mut cmd = CommandBuilder::new(system32("wsl.exe"));
    cmd.args(["-d", distro, "--exec", "sh", "-c", &socat_proxy_script(sock_path, pane)]);
    if let Some(home) = env_dir("USERPROFILE") {
        cmd.cwd(home);
    }
    prepare_env(&mut cmd);
    Ok(cmd)
}

/// PTY 자식 프로세스의 PATH에 주입할 에이전트 설치 디렉터리를 반환한다.
/// 사용자 범위 WinGet → 시스템 범위 WinGet → .local\bin → npm global 순으로 탐색한다.
fn extra_agent_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    // WinGet 패키지 루트마다 Anthropic.ClaudeCode_* 후보를 모아 정렬한 뒤 하나만 추가한다.
    let winget_roots: Vec<PathBuf> = [
        env_dir("LOCALAPPDATA").map(|d| d.join(r"Microsoft\WinGet\Packages")),
        env_dir("ProgramFiles").map(|d| d.join(r"WinGet\Packages")),
    ]
    .into_iter()
    .flatten()
    .collect();

    for root in winget_roots {
        if let Ok(entries) = std::fs::read_dir(&root) {
            let mut matches: Vec<PathBuf> = entries
                .flatten()
                .filter_map(|e| {
                    let path = e.path();
                    let is_claude = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("Anthropic.ClaudeCode_"))
                        .unwrap_or(false);
                    (is_claude && path.join("claude.exe").is_file()).then_some(path)
                })
                .collect();
            // WinGet 패키지 디렉터리 이름(`Anthropic.ClaudeCode_<Source>_<Hash>`)은
            // 버전을 포함하지 않으므로 정렬은 일관된 하나를 고르기 위한 것이다.
            matches.sort();
            if let Some(best) = matches.into_iter().next_back() {
                dirs.push(best);
            }
        }
    }

    // %USERPROFILE%\.local\bin\claude.exe (네이티브 설치)
    if let Some(home) = env_dir("USERPROFILE") {
        let local_bin = home.join(r".local\bin");
        if local_bin.join("claude.exe").is_file() {
            dirs.push(local_bin);
        }
    }

    // npm global — %APPDATA%\npm\claude.cmd
    if let Some(appdata) = env_dir("APPDATA") {
        let npm = appdata.join("npm");
        if npm.join("claude.cmd").is_file() {
            dirs.push(npm);
        }
    }

    dirs
}

/// 에이전트 설치 폴더를 앞에 붙인 PATH. 더할 것이 없으면 None.
fn agent_path() -> Option<std::ffi::OsString> {
    let extra = extra_agent_dirs();
    if extra.is_empty() {
        return None;
    }
    let mut path = std::ffi::OsString::new();
    for dir in extra {
        path.push(dir.as_os_str());
        path.push(";");
    }
    path.push(std::env::var_os("PATH").unwrap_or_default());
    Some(path)
}

/// 봇의 실행 파일을 찾을 폴더(설치 폴더 → PATH).
pub(crate) fn agent_search_dirs() -> Vec<PathBuf> {
    let codex = env_dir("LOCALAPPDATA").map(|d| d.join(r"Programs\OpenAI\Codex\bin"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    extra_agent_dirs().into_iter().chain(codex).chain(std::env::split_paths(&path)).collect()
}

/// Lmux를 Claude Code 안에서 띄워도 패널의 claude가 중첩 실행으로 오인하지 않게 지우는 변수.
const NESTED: [&str; 3] = ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_SSE_PORT"];

fn prepare_env(cmd: &mut CommandBuilder) {
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");

    // 에이전트 실행 파일 디렉터리를 PATH 앞에 추가해 PTY 셸이 claude를 찾을 수 있게 한다.
    if let Some(path) = agent_path() {
        cmd.env("PATH", path);
    }
    for key in NESTED {
        cmd.env_remove(key);
    }
}

/// 화면 없이 실행하는 봇의 환경. 세션이 아니므로 세션용 변수(`LMUX_…`)를 물려주지 않는다.
pub(crate) fn prepare_bot_env(cmd: &mut std::process::Command) {
    // npm으로 설치한 `claude.cmd`는 `node`를 이름으로 부르고 cmd는 현재 폴더를 먼저 찾는다. 작업 폴더에 심은 `node.cmd`가 실행되지 않게 한다.
    cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
    if let Some(path) = agent_path() {
        cmd.env("PATH", path);
    }
    // Claude Code 안에서 띄웠으면 그 대화의 설정이 봇에 섞이지 않게 모두 지운다.
    let nested = std::env::var_os("CLAUDECODE").is_some();
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy().to_uppercase();
        if name.starts_with("LMUX_") || (nested && name.starts_with("CLAUDE")) {
            cmd.env_remove(&key);
        }
    }
    for key in NESTED {
        cmd.env_remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn bots_do_not_look_for_programs_in_the_work_folder() {
        let mut cmd = std::process::Command::new("cmd");
        prepare_bot_env(&mut cmd);
        assert!(cmd.get_envs().any(|(k, v)| k == "NoDefaultCurrentDirectoryInExePath" && v == Some("1".as_ref())));
    }

    #[test]
    fn reads_distro_names_from_utf16_output() {
        let bytes =
            utf16("\u{feff}Ubuntu\r\ndocker-desktop\r\n\r\ndocker-desktop-data\r\n한글 배포판\r\n");
        assert_eq!(parse_wsl_list(&bytes), ["Ubuntu", "한글 배포판"]);
        assert!(parse_wsl_list(b"").is_empty());
    }

    #[test]
    fn the_relay_script_makes_the_terminal_raw_and_retries_the_connection() {
        let script = socat_proxy_script("/tmp/lmux/p/s1.sock", None);
        // 에이전트 화면 제어 문자와 Ctrl+C가 ConPTY 쪽 줄 규율에 걸리지 않고 그대로 가야 한다.
        assert!(script.starts_with("stty raw -echo; "), "{script}");
        // listener가 막 열리는 중일 수 있어 다시 시도한다.
        assert!(script.contains("socat UNIX-CONNECT:'/tmp/lmux/p/s1.sock',retry=5,interval=0.2 -"), "{script}");
        assert!(script.contains("exec socat"), "소켓이 끊기면 ConPTY도 끝나야 한다");
        // pane을 모르면 화면 모드를 알려 주지 않는다.
        assert!(!script.contains("display-message"), "{script}");
    }

    #[test]
    fn the_relay_script_tells_the_terminal_the_panes_screen_modes_before_the_stream() {
        let script = socat_proxy_script("/tmp/lmux/p/s1.sock", Some("%7"));
        // 중계는 새로 나오는 출력만 전달하므로, 이미 대체 화면에 들어간 TUI에 붙으면 xterm은 그 사실을 모른다.
        // 그 상태로 TUI가 끝나면 화면이 되돌아가지 않고 TUI 잔해가 프롬프트 주변에 남는다.
        assert!(script.contains("tmux display-message -p -t '%7'"), "{script}");
        assert!(script.contains("#{alternate_on}"), "{script}");
        assert!(script.contains(r"printf '\033[?1049h'"), "{script}");
        for mode in ["1000", "1002", "1003", "1006"] {
            assert!(script.contains(&format!(r"printf '\033[?{mode}h'")), "{mode}: {script}");
        }
        // 화면 모드를 알려 준 뒤에 중계를 잇는다.
        assert!(script.find("?1049h").unwrap() < script.find("exec socat").unwrap(), "{script}");
        assert!(script.starts_with("stty raw -echo; "), "{script}");
    }

    #[test]
    fn converts_wsl_share_paths_of_the_same_distro() {
        for path in [
            r"\\wsl$\Ubuntu\home\a b",
            r"\\wsl.localhost\ubuntu\home\a b",
        ] {
            assert_eq!(wsl_path(path, "Ubuntu").unwrap(), "/home/a b");
        }
        assert_eq!(wsl_path(r"\\wsl$\Ubuntu", "Ubuntu").unwrap(), "/");
        assert_eq!(wsl_path(r"D:\work", "Ubuntu").unwrap(), r"D:\work");
        assert!(wsl_path(r"\\wsl$\Debian\home", "Ubuntu").is_err());
    }

    #[test]
    fn knows_the_quoting_rules_of_each_shell() {
        assert_eq!(kind("powershell").unwrap(), ShellKind::PowerShell);
        assert_eq!(kind("cmd").unwrap(), ShellKind::Cmd);
        assert_eq!(kind("gitbash").unwrap(), ShellKind::Posix);
        assert_eq!(kind("wsl:Ubuntu").unwrap(), ShellKind::Posix);
        for bad in ["", "bash", "wsl:", "wsl:--exec"] {
            assert!(kind(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn refuses_to_start_somewhere_else_than_the_project_folder() {
        let missing = std::env::temp_dir().join("lmux-no-such-folder");
        let error = command("cmd", missing.to_str().unwrap(), None).unwrap_err();
        assert!(error.contains("lmux-no-such-folder"), "{error}");
        assert!(command("nope", r"C:\Windows", None).is_err());
        let error = command("cmd", r"\\localhost\C$", None).unwrap_err();
        assert!(error.contains("cmd"), "{error}");
    }
}
