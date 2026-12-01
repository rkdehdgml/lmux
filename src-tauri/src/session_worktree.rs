//! 프로젝트에서 worktree 방식을 켜면 세션마다 별도 작업 폴더(git worktree)와 브랜치를 만든다.
//! 폴더: `<프로젝트 상위>/<프로젝트 폴더명>.worktrees/<세션 id>`, 브랜치: `lmux/<세션 id>`(현재 HEAD에서 분기).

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

/// 세션용 worktree를 만들고 그 폴더 경로를 돌려준다.
pub fn add(project: &Path, session_id: &str) -> Result<PathBuf, String> {
    check_id(session_id)?;
    let dir = folder_for(project, session_id).ok_or("프로젝트 폴더 이름을 알 수 없어요")?;
    if dir.exists() {
        return Err(format!("이미 있는 폴더예요: {}", dir.display()));
    }
    let out = git(project)
        .args(["worktree", "add", "-b", &branch(session_id), "--"])
        .arg(&dir)
        .arg("HEAD")
        .output()
        .map_err(|e| format!("git을 실행하지 못했어요: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "작업 폴더(worktree)를 만들지 못했어요: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(dir)
}

/// 지워도 잃을 것이 없다고 확인될 때만 worktree 폴더를 지우고, 병합된 브랜치도 지운다. 지웠으면 true.
/// 하나라도 어긋나면 아무것도 지우지 않는다(되돌릴 수 없는 삭제 방지):
/// - 이 세션이 만든 폴더가 아님(저장된 경로가 바뀌었거나 다른 세션의 것)
/// - HEAD가 세션 브랜치 `lmux/<id>` 위에 있지 않음(분리된 HEAD나 진행 중인 rebase의 커밋은 이름이 없어 사라짐)
/// - 바뀐 파일·새 파일, 또는 Git이 무시하는 파일(.env, node_modules, 빌드 결과)이 있음
pub fn remove_if_clean(project: &Path, dir: &Path, session_id: &str) -> bool {
    if check_id(session_id).is_err() || folder_for(project, session_id).as_deref() != Some(dir) {
        return false;
    }
    let out = |args: &[&str]| {
        git(dir)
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
    let removed = git(project)
        .args(["worktree", "remove", "--"])
        .arg(dir)
        .output()
        .is_ok_and(|o| o.status.success());
    if removed {
        // 병합되지 않은 커밋이 있으면 git이 거절하므로 커밋은 남는다.
        let _ = git(project).args(["branch", "-d", &branch(session_id)]).output();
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
        let dir = add(&p, "s1").unwrap();
        assert_eq!(dir, p.parent().unwrap().join("repo.worktrees").join("s1"));
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "hello");
        assert!(run(&p, &["branch", "--list", "lmux/s1"]).contains("lmux/s1"));
        // 원본 폴더는 그대로다.
        assert!(run(&p, &["status", "--porcelain"]).trim().is_empty());
    }

    #[test]
    fn refuses_an_existing_folder_and_unsafe_ids() {
        let (_t, p) = repo();
        add(&p, "s1").unwrap();
        assert!(add(&p, "s1").is_err());
        for bad in ["", "a b", "../x", "s1;calc", "a/b"] {
            assert!(add(&p, bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn fails_clearly_outside_a_git_repository() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("plain");
        fs::create_dir_all(&p).unwrap();
        let err = add(&p, "s1").unwrap_err();
        assert!(err.contains("worktree"), "{err}");
    }

    #[test]
    fn removes_a_clean_worktree_and_its_merged_branch() {
        let (_t, p) = repo();
        let dir = add(&p, "s1").unwrap();
        assert!(remove_if_clean(&p, &dir, "s1"));
        assert!(!dir.exists());
        assert!(run(&p, &["branch", "--list", "lmux/s1"]).trim().is_empty());
    }

    #[test]
    fn keeps_a_worktree_with_unsaved_work() {
        let (_t, p) = repo();
        let dir = add(&p, "s1").unwrap();
        fs::write(dir.join("new.txt"), "work in progress").unwrap();
        assert!(!remove_if_clean(&p, &dir, "s1"));
        assert!(dir.join("new.txt").exists());
    }

    #[test]
    fn keeps_the_branch_when_it_has_unmerged_commits() {
        let (_t, p) = repo();
        let dir = add(&p, "s1").unwrap();
        fs::write(dir.join("b.txt"), "x").unwrap();
        run(&dir, &["add", "."]);
        run(&dir, &["-c", "user.email=t@example.com", "-c", "user.name=t", "commit", "-q", "-m", "work"]);
        assert!(remove_if_clean(&p, &dir, "s1"), "폴더는 깨끗하므로 지운다");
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
        let dir = add(&p, "s1").unwrap();
        fs::write(dir.join("secret.log"), "keep me").unwrap();
        assert!(run(&dir, &["status", "--porcelain"]).trim().is_empty(), "git은 깨끗하다고 본다");
        assert!(!remove_if_clean(&p, &dir, "s1"));
        assert!(dir.join("secret.log").exists());
    }

    #[test]
    fn keeps_a_worktree_whose_head_left_the_session_branch() {
        // 분리된 HEAD에 커밋하고 브랜치를 지우면 그 커밋을 가리키는 이름이 사라진다.
        let (_t, p) = repo();
        let dir = add(&p, "s1").unwrap();
        run(&dir, &["checkout", "-q", "--detach"]);
        fs::write(dir.join("c.txt"), "x").unwrap();
        run(&dir, &["add", "."]);
        run(&dir, &["-c", "user.email=t@example.com", "-c", "user.name=t", "commit", "-q", "-m", "detached"]);
        assert!(!remove_if_clean(&p, &dir, "s1"));
        assert!(dir.join("c.txt").exists());
        assert!(run(&p, &["branch", "--list", "lmux/s1"]).contains("lmux/s1"));
    }

    #[test]
    fn only_removes_the_folder_this_session_owns() {
        let (_t, p) = repo();
        let other = add(&p, "s2").unwrap();
        assert!(!remove_if_clean(&p, &other, "s1"), "s1의 이름으로 s2의 폴더를 지우면 안 된다");
        assert!(other.exists());
        assert!(!remove_if_clean(&p, &p, "s1"), "프로젝트 폴더 자체는 절대 지우지 않는다");
        assert!(p.exists());
    }
}
