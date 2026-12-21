//! 프로젝트에서 worktree 방식을 켜면 세션마다 별도 작업 폴더(git worktree)와 브랜치를 만든다.
//! 폴더: `<프로젝트 상위>/<프로젝트 폴더명>.worktrees/<세션 id>`, 브랜치: `lmux/<세션 id>`(현재 HEAD에서 분기).
//!
//! WSL 셸 세션은 그 배포판의 git으로 만들고 지운다. Windows git(core.autocrlf=true)이 꺼낸 파일은 CRLF라
//! WSL의 git이 모든 파일을 바뀐 것으로 본다(실측). 만든 뒤 `.git` 파일을 상대 경로로 바꿔(서브모듈과 같은 방식)
//! Windows git(변경 사항 창)도 열 수 있게 하고, 저장소 쪽 기록은 WSL 경로라 Windows git이 "사라진 폴더"로 보고
//! `worktree prune`으로 지우지 않게 잠근다(`worktree lock`).

use std::path::{Path, PathBuf};
use std::process::Command;

fn git(project: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(project);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// 이 세션의 git을 `cwd`에서 돌린다. WSL 셸이면 그 배포판의 git.
/// `\\wsl.localhost\<배포판>\…` 폴더는 배포판 안 경로로 바꾸고, 다른 배포판의 폴더면 거절한다(셸 시작과 같은 규칙).
fn git_for(cwd: &Path, shell: &str) -> Result<Command, String> {
    let Some(distro) = shell.strip_prefix("wsl:") else {
        return Ok(git(cwd));
    };
    let dir = crate::shell::wsl_path(&cwd.to_string_lossy(), distro)?;
    let mut cmd = Command::new(crate::shell::system32("wsl.exe"));
    // WSL_UTF8: wsl.exe 자체 오류(배포판 없음 등)를 UTF-16 대신 UTF-8로 받는다.
    cmd.env("WSL_UTF8", "1").args(["-d", distro, "--cd", &dir, "--", "git"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    Ok(cmd)
}

/// 프로젝트 폴더에서 본 worktree 폴더(WSL git에 Windows 경로를 넘기지 않으려고 상대 경로를 쓴다).
fn relative_dir(project: &Path, session_id: &str) -> Option<String> {
    Some(format!("../{}.worktrees/{session_id}", project.file_name()?.to_str()?))
}

const LOCK_REASON: &str = "Lmux WSL session worktree";

fn branch(session_id: &str) -> String {
    format!("lmux/{session_id}")
}

/// 세션 id는 폴더 이름과 브랜치 이름에 쓰이므로 영문·숫자·`-`·`_`만 받는다.
fn check_id(session_id: &str) -> Result<(), String> {
    let ok = !session_id.is_empty()
        && session_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok {
        Ok(())
    } else {
        Err(format!("세션 번호가 올바르지 않아요: {session_id}"))
    }
}

pub fn folder_for(project: &Path, session_id: &str) -> Option<PathBuf> {
    let name = project.file_name()?.to_str()?;
    Some(project.parent()?.join(format!("{name}.worktrees")).join(session_id))
}

/// 세션용 worktree를 만들고 그 폴더 경로를 돌려준다. `shell`이 WSL이면 그 배포판의 git으로 만든다.
pub fn add(project: &Path, session_id: &str, shell: &str) -> Result<PathBuf, String> {
    check_id(session_id)?;
    let dir = folder_for(project, session_id).ok_or("프로젝트 폴더 이름을 알 수 없어요")?;
    let rel = relative_dir(project, session_id).ok_or("프로젝트 폴더 이름을 알 수 없어요")?;
    if dir.exists() {
        return Err(format!("이미 있는 폴더예요: {}", dir.display()));
    }
    let wsl = shell.starts_with("wsl:");
    // WSL은 만든 뒤 `.git` 파일을 `<프로젝트>/.git/worktrees/…` 기준 상대 경로로 바꾸므로 `.git`이 폴더인 저장소만 받는다
    // (`.git`이 파일인 linked worktree·서브모듈은 관리 폴더가 다른 곳에 있다).
    if wsl && !project.join(".git").is_dir() {
        return Err("WSL 세션의 worktree는 .git 폴더가 있는 저장소에서만 만들 수 있어요".into());
    }
    let mut cmd = git_for(project, shell)?;
    cmd.args(["worktree", "add", "-b", &branch(session_id), "--"]);
    if wsl { cmd.arg(&rel) } else { cmd.arg(&dir) };
    let out = cmd
        .arg("HEAD")
        .output()
        .map_err(|e| format!("git을 실행하지 못했어요: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "작업 폴더(worktree)를 만들지 못했어요: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    if wsl && let Err(e) = share_with_windows(project, &dir, &rel, shell) {
        // 반쯤 만든 것을 되돌린다. 세션 삭제와 같은 검사(세션 브랜치·무시 파일 포함 변경 없음)를 통과할 때만 지운다:
        // checkout 훅이 만든 파일(무시 대상 포함)이 있으면 폴더와 브랜치를 남기고 경로를 알린다.
        let undone = remove_if_clean(project, &dir, session_id, shell);
        let left = if undone { String::new() } else { format!(" (만들다 만 폴더가 남았어요: {})", dir.display()) };
        return Err(format!("작업 폴더(worktree)를 만들지 못했어요: {e}{left}"));
    }
    Ok(dir)
}

/// WSL git이 만든 worktree를 Windows git도 열 수 있게 `.git` 파일을 상대 경로로 바꾸고 잠근다.
/// worktree 폴더의 `.git` 파일 내용(`gitdir: …/worktrees/<이름>`)에서 관리 폴더 이름.
fn admin_name(text: &str) -> Option<&str> {
    text.trim().strip_prefix("gitdir:").and_then(|p| p.trim().rsplit('/').next()).filter(|a| !a.is_empty())
}

/// 이 worktree의 잠금 사유. 잠기지 않았으면 `None`, 알 수 없으면(관리 정보를 못 읽음) `Some("")`처럼 남의 잠금으로 본다.
fn lock_reason(project: &Path, dir: &Path) -> Option<String> {
    let Some(admin) = std::fs::read_to_string(dir.join(".git")).ok().and_then(|t| admin_name(&t).map(String::from)) else {
        return Some(String::new());
    };
    match std::fs::read_to_string(project.join(".git").join("worktrees").join(admin).join("locked")) {
        Ok(r) => Some(r.trim().to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => Some(String::new()), // 읽지 못하면 남의 잠금으로 보고 지우지 않는다
    }
}

fn share_with_windows(project: &Path, dir: &Path, rel: &str, shell: &str) -> Result<(), String> {
    let file = dir.join(".git");
    let text = std::fs::read_to_string(&file).map_err(|e| format!(".git 파일을 읽지 못했어요: {e}"))?;
    let admin = admin_name(&text).ok_or_else(|| format!(".git 파일 내용을 알 수 없어요: {}", text.trim()))?;
    // 저장소 최상위 프로젝트만 worktree 방식을 켤 수 있으므로(D74) 기록은 `<프로젝트>/.git/worktrees/<이름>`에 있다.
    if !project.join(".git").join("worktrees").join(admin).is_dir() {
        return Err(format!("worktree 기록 폴더를 찾지 못했어요: {}", text.trim()));
    }
    let name = project.file_name().and_then(|n| n.to_str()).ok_or("프로젝트 폴더 이름을 알 수 없어요")?;
    std::fs::write(&file, format!("gitdir: ../../{name}/.git/worktrees/{admin}\n"))
        .map_err(|e| format!(".git 파일을 고치지 못했어요: {e}"))?;
    let out = git_for(project, shell)?
        .args(["worktree", "lock", "--reason", LOCK_REASON, "--"])
        .arg(rel)
        .output()
        .map_err(|e| format!("git을 실행하지 못했어요: {e}"))?;
    if !out.status.success() {
        return Err(format!("worktree를 잠그지 못했어요: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

/// 지워도 잃을 것이 없다고 확인될 때만 worktree 폴더를 지우고, 병합된 브랜치도 지운다. 지웠으면 true.
/// 하나라도 어긋나면 아무것도 지우지 않는다(되돌릴 수 없는 삭제 방지):
/// - 이 세션이 만든 폴더가 아님(저장된 경로가 바뀌었거나 다른 세션의 것)
/// - HEAD가 세션 브랜치 `lmux/<id>` 위에 있지 않음(분리된 HEAD나 진행 중인 rebase의 커밋은 이름이 없어 사라짐)
/// - 바뀐 파일·새 파일, 또는 Git이 무시하는 파일(.env, node_modules, 빌드 결과)이 있음
pub fn remove_if_clean(project: &Path, dir: &Path, session_id: &str, shell: &str) -> bool {
    if check_id(session_id).is_err() || folder_for(project, session_id).as_deref() != Some(dir) {
        return false;
    }
    let Some(rel) = relative_dir(project, session_id) else {
        return false;
    };
    let out = |args: &[&str]| {
        git_for(dir, shell)
            .ok()?
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let on_session_branch = out(&["symbolic-ref", "-q", "HEAD"])
        .is_some_and(|head| head == format!("refs/heads/{}", branch(session_id)));
    let nothing_to_lose = out(&["status", "--porcelain", "--ignored"]).is_some_and(|s| s.is_empty());
    if !(on_session_branch && nothing_to_lose) {
        return false;
    }
    let wsl = shell.starts_with("wsl:");
    let Ok(mut cmd) = git_for(project, shell) else {
        return false;
    };
    let run = |c: Option<Command>| c.is_some_and(|mut c| c.output().is_ok_and(|o| o.status.success()));
    // 경로 변환은 위에서 한 번 성공했으므로 같은 입력으로는 실패하지 않는다.
    let make = || git_for(project, shell).ok();
    // Lmux가 건 잠금만 푼다. 남(사용자·훅)이 건 잠금이면 손대지 않고 남긴다(잠긴 worktree는 `remove`가 거절한다).
    let ours = match lock_reason(project, dir) {
        None => false,
        Some(r) if r == LOCK_REASON => true,
        Some(_) => return false,
    };
    if ours {
        run(make().map(|mut c| {
            c.args(["worktree", "unlock", "--"]).arg(&rel);
            c
        }));
    }
    cmd.args(["worktree", "remove", "--"]);
    if wsl { cmd.arg(&rel) } else { cmd.arg(dir) };
    let removed = run(Some(cmd));
    if removed {
        // 병합되지 않은 커밋이 있으면 git이 거절하므로 커밋은 남는다.
        run(make().map(|mut c| {
            c.args(["branch", "-d", &branch(session_id)]);
            c
        }));
    } else if ours {
        // 지우지 못했으면 Windows git의 prune에서 다시 보호한다. 다시 잠그지 못해도 폴더·파일은 지우지 않는다
        // (prune은 관리 정보만 지운다). 정리 스레드라 알릴 화면이 없어 기록만 남긴다.
        let relocked = run(make().map(|mut c| {
            c.args(["worktree", "lock", "--reason", LOCK_REASON, "--"]).arg(&rel);
            c
        }));
        if !relocked {
            eprintln!("WSL 작업 폴더를 다시 잠그지 못했어요(Windows git prune에서 보호되지 않음): {}", dir.display());
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn run(dir: &Path, args: &[&str]) -> String {
        let out = git(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// 커밋이 하나 있는 임시 저장소. 폴더 이름은 `repo`.
    fn repo() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("repo");
        fs::create_dir_all(&p).unwrap();
        run(&p, &["init", "-q"]);
        run(&p, &["config", "user.email", "t@example.com"]);
        run(&p, &["config", "user.name", "t"]);
        fs::write(p.join("a.txt"), "hello").unwrap();
        run(&p, &["add", "."]);
        run(&p, &["commit", "-q", "-m", "init"]);
        (t, p)
    }

    #[test]
    fn creates_a_worktree_and_branch_for_the_session() {
        let (_t, p) = repo();
        let dir = add(&p, "s1", "cmd").unwrap();
        assert_eq!(dir, p.parent().unwrap().join("repo.worktrees").join("s1"));
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "hello");
        assert!(run(&p, &["branch", "--list", "lmux/s1"]).contains("lmux/s1"));
        // 원본 폴더는 그대로다.
        assert!(run(&p, &["status", "--porcelain"]).trim().is_empty());
    }

    #[test]
    fn refuses_an_existing_folder_and_unsafe_ids() {
        let (_t, p) = repo();
        add(&p, "s1", "cmd").unwrap();
        assert!(add(&p, "s1", "cmd").is_err());
        for bad in ["", "a b", "../x", "s1;calc", "a/b"] {
            assert!(add(&p, bad, "cmd").is_err(), "{bad:?}");
        }
    }

    #[test]
    fn fails_clearly_outside_a_git_repository() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("plain");
        fs::create_dir_all(&p).unwrap();
        let err = add(&p, "s1", "cmd").unwrap_err();
        assert!(err.contains("worktree"), "{err}");
    }

    #[test]
    fn removes_a_clean_worktree_and_its_merged_branch() {
        let (_t, p) = repo();
        let dir = add(&p, "s1", "cmd").unwrap();
        assert!(remove_if_clean(&p, &dir, "s1", "cmd"));
        assert!(!dir.exists());
        assert!(run(&p, &["branch", "--list", "lmux/s1"]).trim().is_empty());
    }

    #[test]
    fn keeps_a_worktree_with_unsaved_work() {
        let (_t, p) = repo();
        let dir = add(&p, "s1", "cmd").unwrap();
        fs::write(dir.join("new.txt"), "work in progress").unwrap();
        assert!(!remove_if_clean(&p, &dir, "s1", "cmd"));
        assert!(dir.join("new.txt").exists());
    }

    #[test]
    fn keeps_the_branch_when_it_has_unmerged_commits() {
        let (_t, p) = repo();
        let dir = add(&p, "s1", "cmd").unwrap();
        fs::write(dir.join("b.txt"), "x").unwrap();
        run(&dir, &["add", "."]);
        run(&dir, &["-c", "user.email=t@example.com", "-c", "user.name=t", "commit", "-q", "-m", "work"]);
        assert!(remove_if_clean(&p, &dir, "s1", "cmd"), "폴더는 깨끗하므로 지운다");
        assert!(run(&p, &["branch", "--list", "lmux/s1"]).contains("lmux/s1"), "커밋은 남긴다");
    }

    #[test]
    fn keeps_a_worktree_that_has_git_ignored_files() {
        // 무시된 파일(.env, node_modules, 빌드 결과)은 `git worktree remove`가 깨끗하다고 보고 지워 버린다.
        let (_t, p) = repo();
        fs::write(p.join(".gitignore"), "*.log
").unwrap();
        run(&p, &["add", "."]);
        run(&p, &["commit", "-q", "-m", "ignore"]);
        let dir = add(&p, "s1", "cmd").unwrap();
        fs::write(dir.join("secret.log"), "keep me").unwrap();
        assert!(run(&dir, &["status", "--porcelain"]).trim().is_empty(), "git은 깨끗하다고 본다");
        assert!(!remove_if_clean(&p, &dir, "s1", "cmd"));
        assert!(dir.join("secret.log").exists());
    }

    #[test]
    fn keeps_a_worktree_whose_head_left_the_session_branch() {
        // 분리된 HEAD에 커밋하고 브랜치를 지우면 그 커밋을 가리키는 이름이 사라진다.
        let (_t, p) = repo();
        let dir = add(&p, "s1", "cmd").unwrap();
        run(&dir, &["checkout", "-q", "--detach"]);
        fs::write(dir.join("c.txt"), "x").unwrap();
        run(&dir, &["add", "."]);
        run(&dir, &["-c", "user.email=t@example.com", "-c", "user.name=t", "commit", "-q", "-m", "detached"]);
        assert!(!remove_if_clean(&p, &dir, "s1", "cmd"));
        assert!(dir.join("c.txt").exists());
        assert!(run(&p, &["branch", "--list", "lmux/s1"]).contains("lmux/s1"));
    }

    /// git이 있는 WSL 배포판. 없으면 WSL 시험을 건너뛴다.
    fn wsl_with_git() -> Option<String> {
        crate::shell::wsl_distros().into_iter().find(|d| {
            git_for(Path::new("."), &format!("wsl:{d}"))
                .is_ok_and(|mut c| c.arg("--version").output().is_ok_and(|o| o.status.success()))
        })
    }

    #[test]
    fn a_wsl_session_worktree_is_clean_for_both_gits_and_survives_windows_prune() {
        let Some(distro) = wsl_with_git() else {
            eprintln!("WSL git이 없어 건너뜀");
            return;
        };
        let shell = format!("wsl:{distro}");
        let (_t, p) = repo();
        let dir = add(&p, "s1", &shell).unwrap();
        let gitfile = fs::read_to_string(dir.join(".git")).unwrap();
        assert!(gitfile.starts_with("gitdir: ../../repo/.git/worktrees/"), "{gitfile}");
        // Windows git(변경 사항 창)과 WSL git(에이전트) 모두 바뀐 파일이 없다고 본다.
        assert!(run(&dir, &["status", "--porcelain"]).trim().is_empty());
        let wsl = git_for(&dir, &shell).unwrap().args(["status", "--porcelain"]).output().unwrap();
        assert!(wsl.status.success() && wsl.stdout.is_empty(), "{}", String::from_utf8_lossy(&wsl.stderr));
        // 저장소 쪽 기록은 WSL 경로라 Windows git이 보기엔 사라진 폴더다. 잠가 두었으므로 prune이 지우지 않는다.
        run(&p, &["worktree", "prune"]);
        assert!(run(&dir, &["symbolic-ref", "HEAD"]).contains("lmux/s1"));
        // 깨끗하면 WSL git으로 지운다.
        assert!(remove_if_clean(&p, &dir, "s1", &shell));
        assert!(!dir.exists());
        assert!(run(&p, &["branch", "--list", "lmux/s1"]).trim().is_empty());
    }

    #[test]
    fn a_wsl_session_worktree_with_work_is_kept_and_stays_locked() {
        let Some(distro) = wsl_with_git() else {
            eprintln!("WSL git이 없어 건너뜀");
            return;
        };
        let shell = format!("wsl:{distro}");
        let (_t, p) = repo();
        let dir = add(&p, "s1", &shell).unwrap();
        fs::write(dir.join("new.txt"), "work").unwrap();
        assert!(!remove_if_clean(&p, &dir, "s1", &shell));
        assert!(dir.join("new.txt").exists());
        run(&p, &["worktree", "prune"]);
        assert!(run(&p, &["worktree", "list", "--porcelain"]).contains("locked"), "지우지 못했으면 다시 잠근다");
    }

    #[test]
    fn a_wsl_worktree_needs_a_git_folder_and_the_same_distro() {
        // `.git`이 파일인 저장소(linked worktree·서브모듈)는 만들기 전에 거절한다.
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("linked");
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join(".git"), "gitdir: ../elsewhere/.git/worktrees/x").unwrap();
        let err = add(&p, "s1", "wsl:Ubuntu").unwrap_err();
        assert!(err.contains(".git"), "{err}");
        assert!(!t.path().join("linked.worktrees").exists());
        // 다른 배포판의 폴더는 셸 시작과 같은 규칙으로 거절한다.
        let other = Path::new(r"\\wsl.localhost\Debian\home\u\repo");
        assert!(git_for(other, "wsl:Ubuntu").is_err());
        assert!(git_for(other, "wsl:Debian").is_ok());
    }

    #[test]
    fn lock_reason_reads_the_admin_lock_and_treats_unknown_as_foreign() {
        let t = tempfile::tempdir().unwrap();
        let (p, d) = (t.path().join("p"), t.path().join("p.worktrees").join("s1"));
        fs::create_dir_all(p.join(".git/worktrees/s1")).unwrap();
        fs::create_dir_all(&d).unwrap();
        assert_eq!(lock_reason(&p, &d), Some(String::new()), ".git 파일이 없으면 남의 것으로 본다");
        fs::write(d.join(".git"), "gitdir: ../../p/.git/worktrees/s1\n").unwrap();
        assert_eq!(lock_reason(&p, &d), None);
        fs::write(p.join(".git/worktrees/s1/locked"), "someone else\n").unwrap();
        assert_eq!(lock_reason(&p, &d).as_deref(), Some("someone else"));
        fs::write(p.join(".git/worktrees/s1/locked"), LOCK_REASON).unwrap();
        assert_eq!(lock_reason(&p, &d).as_deref(), Some(LOCK_REASON));
    }

    #[test]
    fn only_removes_the_folder_this_session_owns() {
        let (_t, p) = repo();
        let other = add(&p, "s2", "cmd").unwrap();
        assert!(!remove_if_clean(&p, &other, "s1", "cmd"), "s1의 이름으로 s2의 폴더를 지우면 안 된다");
        assert!(other.exists());
        assert!(!remove_if_clean(&p, &p, "s1", "cmd"), "프로젝트 폴더 자체는 절대 지우지 않는다");
        assert!(p.exists());
    }
}
