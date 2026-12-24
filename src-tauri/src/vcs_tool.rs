//! `git`·`svn`을 찾고, 없으면 설치를 돕는다(D170).
//!
//! 앱이 켜진 뒤에 설치하면 앱의 PATH는 옛것이라, 레지스트리에 적힌 지금 PATH와 기본 설치 폴더까지 본다.
//! 설치 명령은 여기에 고정해 둔다. 화면은 도구 이름만 보낸다.

use crate::shell;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    Git,
    Svn,
}

/// 화면에 보일 상태.
#[derive(Debug, serde::Serialize)]
pub struct ToolInfo {
    pub installed: bool,
    /// 바로 설치할 수 있는지(Windows의 winget이 있는지).
    pub winget: bool,
    pub command: String,
    pub page: &'static str,
}

impl Tool {
    fn from_program(program: &str) -> Option<Self> {
        match program {
            "git" => Some(Tool::Git),
            "svn" => Some(Tool::Svn),
            _ => None,
        }
    }

    fn exe(self) -> &'static str {
        match self {
            Tool::Git => "git.exe",
            Tool::Svn => "svn.exe",
        }
    }

    /// TortoiseSVN은 기본 설치에 `svn` 명령이 빠져 있어, 명령만 넣는 Slik을 쓴다.
    fn winget_id(self) -> &'static str {
        match self {
            Tool::Git => "Git.Git",
            Tool::Svn => "Slik.Subversion",
        }
    }

    fn page(self) -> &'static str {
        match self {
            Tool::Git => "https://gitforwindows.org/",
            Tool::Svn => "https://tortoisesvn.net/downloads.html",
        }
    }

    /// 기본 설치 폴더.
    fn usual_dirs(self) -> Vec<PathBuf> {
        let dirs: &[(&str, &str)] = match self {
            Tool::Git => &[("ProgramFiles", r"Git\cmd"), ("LOCALAPPDATA", r"Programs\Git\cmd")],
            Tool::Svn => &[("ProgramFiles", r"SlikSvn\bin"), ("ProgramFiles", r"TortoiseSVN\bin")],
        };
        dirs.iter().filter_map(|(base, rest)| Some(PathBuf::from(std::env::var_os(base)?).join(rest))).collect()
    }

    fn install_args(self) -> String {
        format!("install --id {} -e --source winget", self.winget_id())
    }
}

/// 절대 경로인 폴더만 본다. PATH의 빈 칸이나 `.`은 지금 폴더(프로젝트)의 파일을 실행하게 만든다.
fn find_in(exe: &str, dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    dirs.into_iter().filter(|d| d.is_absolute()).map(|d| d.join(exe)).find(|p| p.is_file())
}

fn split(path: Option<&OsStr>) -> Vec<PathBuf> {
    path.map(|p| std::env::split_paths(p).collect()).unwrap_or_default()
}

fn locate(tool: Tool) -> Option<PathBuf> {
    let exe = tool.exe();
    find_in(exe, split(std::env::var_os("PATH").as_deref()))
        // 새 명령의 환경은 레지스트리에서 다시 읽은 PATH를 담는다.
        .or_else(|| find_in(exe, split(portable_pty::CommandBuilder::new(exe).get_env("PATH"))))
        .or_else(|| find_in(exe, tool.usual_dirs()))
}

/// 실행할 파일. 찾지 못하면 이름 그대로 돌려줘, 실행할 때 "없음" 오류가 나게 한다.
pub fn resolve(program: &str) -> PathBuf {
    Tool::from_program(program).and_then(locate).unwrap_or_else(|| program.into())
}

/// 실행하지 못한 까닭. 폴더가 없어도 Windows는 "파일 없음"이라고만 하므로 나눠서 알린다.
pub fn launch_error(program: &str, dir: &str, e: &std::io::Error) -> anyhow::Error {
    if e.kind() != std::io::ErrorKind::NotFound {
        return anyhow::anyhow!("{program} 실행 오류: {e}");
    }
    if !Path::new(dir).is_dir() {
        return anyhow::anyhow!("폴더를 찾지 못했어요: {dir}");
    }
    anyhow::anyhow!("{program} 명령을 찾지 못했어요. 설치한 뒤 다시 시도해 주세요.")
}

/// winget은 스토어 앱 실행 별칭이라 일반 파일 검사로는 찾지 못한다.
fn winget() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps\winget.exe");
    path.symlink_metadata().is_ok_and(|m| !m.is_dir()).then_some(path)
}

pub fn info(tool: Tool) -> ToolInfo {
    ToolInfo { installed: locate(tool).is_some(), winget: winget().is_some(), command: format!("winget {}", tool.install_args()), page: tool.page() }
}

/// 새 PowerShell 창에서 돌릴 글.
fn script(tool: Tool, winget: &Path) -> String {
    let args = tool.install_args();
    let exe = winget.to_string_lossy().replace('\'', "''");
    format!("Write-Host 'winget {args}'; & '{exe}' {args}; Write-Host; Read-Host '설치가 끝났으면 Lmux에서 [다시 확인]을 눌러 주세요. Enter를 누르면 이 창이 닫혀요'")
}

/// 설치 과정을 볼 수 있게 새 창에서 연다. Lmux 세션으로 열면 앱을 다시 켤 때 설치가 되풀이될 수 있다.
pub fn install(tool: Tool) -> Result<(), String> {
    let winget = winget().ok_or("이 PC에서 winget을 찾지 못했어요. 다운로드 페이지에서 받아 주세요.")?;
    // 글에는 큰따옴표가 없다(Windows 경로에도 쓸 수 없다).
    open_console(&shell::powershell_path(), &format!("-NoLogo -NoProfile -Command \"{}\"", script(tool, &winget)))
}

/// 프로그램을 새 콘솔 창에서 연다. `Command`는 Lmux의 입출력을 물려줘서, 다른 프로그램이 켠 Lmux에서는
/// 창에 아무것도 나오지 않고 입력을 기다리지도 않은 채 닫힌다(실측). `ShellExecute`는 물려주지 않는다.
fn open_console(exe: &Path, args: &str) -> Result<(), String> {
    shell::execute(exe.as_os_str(), args).map_err(|code| format!("설치 창을 열지 못했어요(오류 {code})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_only_in_absolute_folders_in_order() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for dir in [&a, &b] {
            std::fs::write(dir.path().join("svn.exe"), "").unwrap();
        }
        std::fs::create_dir(a.path().join("git.exe")).unwrap();
        let dirs = || [PathBuf::new(), ".".into(), r"relative\bin".into(), b.path().into(), a.path().into()];
        assert_eq!(find_in("svn.exe", dirs()), Some(b.path().join("svn.exe")));
        assert_eq!(find_in("git.exe", dirs()), None, "같은 이름의 폴더는 아니다");
        assert_eq!(find_in("svn.exe", [PathBuf::from(".")]), None);
    }

    #[test]
    fn finds_git_and_leaves_other_programs_alone() {
        assert!(resolve("git").is_absolute(), "시험하는 PC에는 git이 있다");
        assert_eq!(resolve("svnadmin"), PathBuf::from("svnadmin"));
    }

    #[test]
    fn a_missing_folder_is_not_reported_as_a_missing_tool() {
        let dir = tempfile::tempdir().unwrap();
        let here = dir.path().to_str().unwrap();
        let gone = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert!(launch_error("svn", here, &gone).to_string().contains("svn 명령을 찾지 못했어요"));
        assert!(launch_error("svn", &format!("{here}\\없음"), &gone).to_string().starts_with("폴더를"));
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert!(launch_error("git", here, &denied).to_string().starts_with("git 실행 오류"));
    }

    #[test]
    fn install_commands_are_fixed_and_the_path_is_quoted() {
        assert_eq!(info(Tool::Git).command, "winget install --id Git.Git -e --source winget");
        assert_eq!(info(Tool::Svn).command, "winget install --id Slik.Subversion -e --source winget");
        assert!(script(Tool::Svn, Path::new(r"C:\Users\O'Neil\winget.exe")).contains(r"& 'C:\Users\O''Neil\winget.exe' install --id Slik.Subversion -e --source winget;"));
    }

    /// 물려받은 입력이 막혀 있어도(시험 도구가 그렇다) 새 창은 제 입력을 기다려야 한다.
    #[test]
    fn the_new_console_has_its_own_input() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("redirected.txt");
        let script = format!("-NoProfile -Command \"[IO.File]::WriteAllText('{}', [string][Console]::IsInputRedirected)\"", out.display());
        open_console(&shell::powershell_path(), &script).unwrap();
        let read = || std::fs::read_to_string(&out).unwrap_or_default();
        for _ in 0..150 {
            if !read().is_empty() { break; }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert_eq!(read(), "False");
    }

    #[test]
    fn only_known_tool_names_are_accepted() {
        assert_eq!(serde_json::from_str::<Tool>("\"svn\"").unwrap(), Tool::Svn);
        assert!(serde_json::from_str::<Tool>("\"calc\"").is_err());
    }
}
