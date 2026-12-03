//! Lmux가 띄우는 세션의 환경 변수: 호출자 식별과 `lmuxctl` 위치.

use portable_pty::CommandBuilder;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

pub const CLI_NAME: &str = "lmuxctl.exe";

/// 앱 실행 파일과 같은 폴더의 `lmuxctl.exe`. 없으면 `None`.
pub fn cli_path() -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.parent()?.join(CLI_NAME);
    path.is_file().then_some(path)
}

/// `dir`을 PATH 맨 앞에 붙인다.
pub fn prepend_path(path: &OsStr, dir: &Path) -> OsString {
    let mut out = OsString::from(dir);
    if !path.is_empty() {
        out.push(";");
        out.push(path);
    }
    out
}

/// 세션 명령에 `LMUX_SESSION_ID`, `LMUX_CLI`, PATH 앞 `lmuxctl` 폴더를 넣는다. WSL 세션은 건드리지 않는다.
pub fn apply(cmd: &mut CommandBuilder, session_id: &str, wsl: bool) {
    apply_with(cmd, session_id, wsl, cli_path().as_deref());
}

pub fn apply_with(cmd: &mut CommandBuilder, session_id: &str, wsl: bool, cli: Option<&Path>) {
    if wsl {
        return;
    }
    cmd.env("LMUX_SESSION_ID", session_id);
    let Some(cli) = cli else { return };
    cmd.env("LMUX_CLI", cli);
    if let Some(dir) = cli.parent() {
        let base = cmd
            .get_env("PATH")
            .map(OsStr::to_os_string)
            .or_else(|| std::env::var_os("PATH"))
            .unwrap_or_default();
        cmd.env("PATH", prepend_path(&base, dir));
    }
}

/// 손으로 `claude`를 다시 입력해도 Lmux 훅이 붙게 하는 bash 함수. 직접 `--settings`를 주면 그대로 둔다.
/// Git Bash와 WSL bash가 환경 변수 `BASH_FUNC_claude%%`로 물려받는다.
pub const BASH_CLAUDE: &str = r#"() { local a; for a in "$@"; do case $a in --settings|--settings=*) command claude "$@"; return;; esac; done; command claude --settings "$LMUX_CLAUDE_SETTINGS" "$@"; }"#;

/// 같은 일을 하는 PowerShell 정의. 명령 줄 인수로 넘기므로 큰따옴표를 쓰지 않는다.
pub const PS_CLAUDE: &str = "if ($env:LMUX_CLAUDE_SETTINGS -and (Get-Command claude -ErrorAction SilentlyContinue).CommandType -in 'Application','ExternalScript') { \
function global:claude { $x = @(Get-Command claude -CommandType Application,ExternalScript)[0].Source; \
$a = if ($args -contains '--settings') { $args } else { @('--settings', $env:LMUX_CLAUDE_SETTINGS) + $args }; \
if ($MyInvocation.ExpectingInput) { $input | & $x @a } else { & $x @a } } }";

/// 훅 설정 파일 경로를 셸에 알린다. cmd는 `doskey`로 정의하며 공백 있는 경로는 건너뛴다.
/// shortcut: cmd에서 사용자 폴더에 공백이 있으면 손으로 친 claude에는 훅이 없다. 필요해지면 macrofile을 쓴다.
pub fn claude_hooks(cmd: &mut CommandBuilder, shell: &str, settings: &Path) {
    let path = settings.to_string_lossy();
    match shell {
        "cmd" => {
            if path.contains([' ', '&', '^', '%', '(', ')']) {
                return;
            }
            if let Some(last) = cmd.get_argv_mut().last_mut() {
                last.push(format!(" & doskey claude=claude --settings {path} $*"));
            }
        }
        "gitbash" => cmd.env("BASH_FUNC_claude%%", BASH_CLAUDE),
        s if s.starts_with("wsl:") => return, // tmux pane 환경으로 따로 넘긴다
        _ => {}
    }
    cmd.env("LMUX_CLAUDE_SETTINGS", settings);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(cmd: &CommandBuilder, key: &str) -> Option<String> {
        cmd.get_env(key).map(|v| v.to_string_lossy().into_owned())
    }

    #[test]
    fn prepend_path_puts_the_folder_first() {
        let out = prepend_path(OsStr::new(r"C:\a;C:\b"), Path::new(r"C:\lmux"));
        assert_eq!(out.to_string_lossy(), r"C:\lmux;C:\a;C:\b");
        assert_eq!(prepend_path(OsStr::new(""), Path::new(r"C:\lmux")).to_string_lossy(), r"C:\lmux");
    }

    #[test]
    fn session_env_contains_ids_and_path() {
        let mut cmd = CommandBuilder::new("cmd");
        cmd.env("PATH", r"C:\existing");
        apply_with(&mut cmd, "s7", false, Some(Path::new(r"C:\Lmux\lmuxctl.exe")));
        assert_eq!(get(&cmd, "LMUX_SESSION_ID").as_deref(), Some("s7"));
        assert_eq!(get(&cmd, "LMUX_CLI").as_deref(), Some(r"C:\Lmux\lmuxctl.exe"));
        assert_eq!(get(&cmd, "PATH").as_deref(), Some(r"C:\Lmux;C:\existing"));
    }

    /// 실제 셸에서 `claude`를 쳤을 때 가짜 claude가 받는 인수.
    #[test]
    fn typed_claude_gets_the_settings_file_in_powershell_and_gitbash() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("claude.cmd"), "@echo ARGS=%*\r\n").unwrap();
        std::fs::write(dir.path().join("claude"), "#!/bin/sh\necho ARGS=$*\n").unwrap();
        let path = prepend_path(&std::env::var_os("PATH").unwrap(), dir.path());
        let ps = std::process::Command::new(crate::shell::powershell_path())
            .args(["-NoProfile", "-Command", &format!("{PS_CLAUDE}; claude a b; claude --settings mine; 'x' | claude -p")])
            .env("PATH", &path)
            .env("LMUX_CLAUDE_SETTINGS", r"C:\h\s1.json")
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&ps.stdout);
        assert!(out.contains(r"ARGS=--settings C:\h\s1.json a b"), "{out} {}", String::from_utf8_lossy(&ps.stderr));
        assert!(out.contains("ARGS=--settings mine") && !out.contains("s1.json --settings"), "{out}");
        assert!(out.contains(r"ARGS=--settings C:\h\s1.json -p"), "{out}");
        let bash = std::path::Path::new(r"C:\Program Files\Git\bin\bash.exe");
        if bash.is_file() {
            let run = std::process::Command::new(bash)
                .args(["-c", r#"PATH="$(cygpath -u "$D"):$PATH"; claude a b; claude --settings mine"#])
                .env("D", dir.path())
                .env("BASH_FUNC_claude%%", BASH_CLAUDE)
                .env("LMUX_CLAUDE_SETTINGS", r"C:\h\s1.json")
                .output()
                .unwrap();
            let out = String::from_utf8_lossy(&run.stdout);
            assert!(out.contains(r"ARGS=--settings C:\h\s1.json a b") && out.contains("ARGS=--settings mine"), "{out} {}", String::from_utf8_lossy(&run.stderr));
        }
    }

    #[test]
    fn wsl_sessions_are_left_alone() {
        let mut cmd = CommandBuilder::new("wsl.exe");
        // CommandBuilder는 부모 환경을 상속하므로 PATH는 "바뀌지 않았는지"로 확인한다.
        let path_before = get(&cmd, "PATH");
        apply_with(&mut cmd, "s7", true, Some(Path::new(r"C:\Lmux\lmuxctl.exe")));
        assert_eq!(get(&cmd, "LMUX_SESSION_ID"), None);
        assert_eq!(get(&cmd, "LMUX_CLI"), None);
        assert_eq!(get(&cmd, "PATH"), path_before);
    }

    #[test]
    fn without_a_cli_only_the_session_id_is_set() {
        let mut cmd = CommandBuilder::new("cmd");
        let path_before = get(&cmd, "PATH");
        apply_with(&mut cmd, "s7", false, None);
        assert_eq!(get(&cmd, "LMUX_SESSION_ID").as_deref(), Some("s7"));
        assert_eq!(get(&cmd, "LMUX_CLI"), None);
        assert_eq!(get(&cmd, "PATH"), path_before);
    }

    #[test]
    fn cli_path_is_next_to_the_app_exe_when_it_exists() {
        // 테스트 실행 파일 옆에 lmuxctl.exe가 없으면 None, 있으면 같은 폴더의 경로.
        let exe_dir = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
        match cli_path() {
            Some(p) => assert_eq!(p.parent().unwrap(), exe_dir),
            None => assert!(!exe_dir.join(CLI_NAME).exists()),
        }
    }
}
