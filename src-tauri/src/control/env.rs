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
