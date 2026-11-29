#![allow(dead_code)] // Task 4에서 Tauri 명령에 연결 시 제거
use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::sync::Mutex;

const MAX_DIFF_BYTES: usize = 200 * 1024; // 200 KB

/// SVN `svn status` 한 줄 결과.
#[derive(Debug, PartialEq)]
pub struct SvnEntry {
    pub rel_path: String,
    pub status: char,
}

/// Git `git status --porcelain` 한 줄 결과.
#[derive(Debug, PartialEq)]
pub struct GitEntry {
    pub rel_path: String,
    pub status: char,
}

/// Git 워크트리 항목.
#[derive(Debug, serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GitWorktreeInfo {
    pub path: String,
    pub branch: String,
    pub is_locked: bool,
}

// ─────────────────────── SVN 명령 ───────────────────────

/// `svn status` 출력(텍스트)을 파싱한다.
pub fn parse_svn_status(output: &[u8]) -> Vec<SvnEntry> {
    output
        .split(|&b| b == b'\n')
        .filter_map(|line| {
            if line.is_empty() {
                return None;
            }
            let ch = *line.first()? as char;
            let path = std::str::from_utf8(line.get(1..)?).ok()?.trim().to_string();
            if path.is_empty() {
                return None;
            }
            Some(SvnEntry {
                status: ch,
                rel_path: path,
            })
        })
        .collect()
}

pub async fn svn_status(project_path: &str) -> anyhow::Result<Vec<SvnEntry>> {
    let output = Command::new("svn")
        .args(["status"])
        .current_dir(project_path)
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                anyhow::anyhow!(
                    "svn CLI를 찾지 못했어요. TortoiseSVN의 커맨드라인 도구를 설치해 주세요."
                )
            } else {
                anyhow::anyhow!("svn 실행 오류: {e}")
            }
        })?;
    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "svn status 오류: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(parse_svn_status(&output.stdout))
}

pub async fn svn_diff_file(project_path: &str, rel_path: &str) -> anyhow::Result<String> {
    let output = Command::new("svn")
        .args(["diff", "--", rel_path])
        .current_dir(project_path)
        .output()
        .map_err(|e| anyhow::anyhow!("svn 실행 오류: {e}"))?;
    let mut s = String::from_utf8_lossy(&output.stdout).into_owned();
    if s.len() > MAX_DIFF_BYTES {
        let cut = s.floor_char_boundary(MAX_DIFF_BYTES);
        s.truncate(cut);
        s.push_str("\n... (diff truncated) ...");
    }
    Ok(s)
}

pub async fn svn_update(project_path: &str) -> anyhow::Result<String> {
    let output = Command::new("svn")
        .args(["update"])
        .current_dir(project_path)
        .output()
        .map_err(|e| anyhow::anyhow!("svn 실행 오류: {e}"))?;
    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "svn update 오류: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub async fn svn_commit(
    project_path: &str,
    files: &[String],
    message: &str,
) -> anyhow::Result<String> {
    let mut args = vec!["commit", "-m", message];
    for f in files {
        args.push(f.as_str());
    }
    let output = Command::new("svn")
        .args(&args)
        .current_dir(project_path)
        .output()
        .map_err(|e| anyhow::anyhow!("svn 실행 오류: {e}"))?;
    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "svn commit 오류: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub async fn svn_revert(project_path: &str, files: &[String]) -> anyhow::Result<String> {
    let mut args = vec!["revert"];
    for f in files {
        args.push(f.as_str());
    }
    let output = Command::new("svn")
        .args(&args)
        .current_dir(project_path)
        .output()
        .map_err(|e| anyhow::anyhow!("svn 실행 오류: {e}"))?;
    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "svn revert 오류: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

// ─────────────────────── Git 명령 ───────────────────────

/// `git status --porcelain` 출력을 파싱한다.
pub fn parse_git_status(output: &[u8]) -> Vec<GitEntry> {
    output
        .split(|&b| b == b'\n')
        .filter_map(|line| {
            if line.len() < 4 {
                return None;
            }
            let xy = std::str::from_utf8(&line[..2]).ok()?;
            let status_char = xy.chars().find(|c| !c.is_whitespace()).unwrap_or('?');
            let path = std::str::from_utf8(line.get(3..)?).ok()?.trim().to_string();
            if path.is_empty() {
                return None;
            }
            Some(GitEntry {
                status: status_char,
                rel_path: path,
            })
        })
        .collect()
}

/// `git worktree list --porcelain` 출력을 파싱한다.
pub fn parse_git_worktree_list(output: &[u8]) -> Vec<GitWorktreeInfo> {
    let text = String::from_utf8_lossy(output);
    let mut result = vec![];
    let mut current_path = String::new();
    let mut current_branch = String::new();
    let mut is_locked = false;

    for line in text.lines() {
        if line.starts_with("worktree ") {
            if !current_path.is_empty() {
                result.push(GitWorktreeInfo {
                    path: current_path.clone(),
                    branch: current_branch.clone(),
                    is_locked,
                });
            }
            current_path = line.trim_start_matches("worktree ").to_string();
            current_branch = String::new();
            is_locked = false;
        } else if line.starts_with("branch ") {
            let rest = line.strip_prefix("branch ").unwrap_or(line);
            current_branch = rest
                .strip_prefix("refs/heads/")
                .unwrap_or(rest)
                .to_string();
        } else if line.starts_with("locked") {
            is_locked = true;
        }
    }
    if !current_path.is_empty() {
        result.push(GitWorktreeInfo {
            path: current_path,
            branch: current_branch,
            is_locked,
        });
    }
    result
}

pub async fn git_status(project_path: &str) -> anyhow::Result<Vec<GitEntry>> {
    let output = Command::new("git")
        .args(["-C", project_path, "status", "--porcelain"])
        .output()
        .map_err(|e| anyhow::anyhow!("git 실행 오류: {e}"))?;
    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "git status 오류: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(parse_git_status(&output.stdout))
}

pub async fn git_diff_file(project_path: &str, rel_path: &str) -> anyhow::Result<String> {
    let output = Command::new("git")
        .args(["-C", project_path, "diff", "--", rel_path])
        .output()
        .map_err(|e| anyhow::anyhow!("git 실행 오류: {e}"))?;
    let mut s = String::from_utf8_lossy(&output.stdout).into_owned();
    if s.len() > MAX_DIFF_BYTES {
        let cut = s.floor_char_boundary(MAX_DIFF_BYTES);
        s.truncate(cut);
        s.push_str("\n... (diff truncated) ...");
    }
    Ok(s)
}

/// reset HEAD로 임시 언스테이지된 파일들을 staged 상태로 복원.
/// HEAD에 있는 파일: git restore --staged (작업트리 불변)
/// HEAD에 없는 새 파일: git add (작업트리 내용으로 복원)
/// 에러는 경고로만 처리해 호출자에게 전파하지 않는다.
fn restore_staged_after_reset(project_path: &str, to_restore: &[String]) {
    let (in_head, new_files): (Vec<&String>, Vec<&String>) =
        to_restore.iter().partition(|f| {
            Command::new("git")
                .args(["-C", project_path, "cat-file", "-e", &format!("HEAD:{f}")])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        });
    if !in_head.is_empty() {
        let mut args: Vec<&str> =
            vec!["--literal-pathspecs", "-C", project_path, "restore", "--staged", "--"];
        for f in &in_head {
            args.push(f.as_str());
        }
        if let Ok(out) = Command::new("git").args(&args).output() {
            if !out.status.success() {
                eprintln!("staged 복원 경고: {}", String::from_utf8_lossy(&out.stderr));
            }
        }
    }
    if !new_files.is_empty() {
        let mut args: Vec<&str> =
            vec!["--literal-pathspecs", "-C", project_path, "add", "--"];
        for f in &new_files {
            args.push(f.as_str());
        }
        if let Ok(out) = Command::new("git").args(&args).output() {
            if !out.status.success() {
                eprintln!(
                    "staged 복원(신규 파일) 경고: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
    }
}

pub async fn git_commit(
    project_path: &str,
    files: &[String],
    message: &str,
) -> anyhow::Result<String> {
    // 병합/cherry-pick/revert 중에는 선택 커밋이 의도치 않게 완료할 수 있으므로 차단
    for in_progress_ref in &["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD"] {
        let active = Command::new("git")
            .args(["-C", project_path, "rev-parse", "--verify", in_progress_ref])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if active {
            return Err(anyhow::anyhow!(
                "병합/cherry-pick/revert 중에는 선택 커밋을 사용할 수 없습니다. 완료한 뒤 다시 시도하세요."
            ));
        }
    }
    // -z: NUL 구분, --no-renames: rename을 삭제+추가로 분리해 두 경로 모두 반환
    let staged_out = Command::new("git")
        .args(["-C", project_path, "diff", "--cached", "--name-only", "--no-renames", "-z"])
        .output()
        .map_err(|e| anyhow::anyhow!("git 실행 오류: {e}"))?;
    if !staged_out.status.success() {
        return Err(anyhow::anyhow!(
            "git diff --cached 오류: {}",
            String::from_utf8_lossy(&staged_out.stderr)
        ));
    }
    let staged_text = String::from_utf8_lossy(&staged_out.stdout).into_owned();
    let selected_set: HashSet<&str> = files.iter().map(|f| f.as_str()).collect();
    // NUL 구분으로 파싱해서 경로를 정확히 비교
    let to_restore: Vec<String> = staged_text
        .split('\0')
        .filter(|l| !l.is_empty() && !selected_set.contains(*l))
        .map(|l| l.to_string())
        .collect();
    if !to_restore.is_empty() {
        // HEAD 없는 첫 커밋에서는 reset HEAD가 불가 → 선택 파일만 커밋할 수 없으므로 에러
        let has_head = Command::new("git")
            .args(["-C", project_path, "rev-parse", "--verify", "HEAD"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !has_head {
            return Err(anyhow::anyhow!(
                "첫 커밋에서 선택하지 않은 staged 파일이 있습니다: {}",
                to_restore.join(", ")
            ));
        }
        let mut reset_args: Vec<&str> =
            vec!["--literal-pathspecs", "-C", project_path, "reset", "HEAD", "--"];
        for f in &to_restore {
            reset_args.push(f.as_str());
        }
        let reset_out = Command::new("git")
            .args(&reset_args)
            .output()
            .map_err(|e| anyhow::anyhow!("git 실행 오류: {e}"))?;
        if !reset_out.status.success() {
            return Err(anyhow::anyhow!(
                "git reset 오류: {}",
                String::from_utf8_lossy(&reset_out.stderr)
            ));
        }
    }
    // 선택 파일 스테이징
    let mut add_args = vec!["--literal-pathspecs", "-C", project_path, "add", "--"];
    for f in files {
        add_args.push(f.as_str());
    }
    let add_out = Command::new("git")
        .args(&add_args)
        .output()
        .map_err(|e| anyhow::anyhow!("git 실행 오류: {e}"))?;
    if !add_out.status.success() {
        // add 실패 시 언스테이지된 파일 복원 후 에러 반환
        restore_staged_after_reset(project_path, &to_restore);
        return Err(anyhow::anyhow!(
            "git add 오류: {}",
            String::from_utf8_lossy(&add_out.stderr)
        ));
    }
    // 커밋
    let output = Command::new("git")
        .args(["-C", project_path, "commit", "-m", message])
        .output()
        .map_err(|e| anyhow::anyhow!("git 실행 오류: {e}"))?;
    if !output.status.success() {
        // 커밋 실패(훅 거부 등) 시 언스테이지된 파일 복원 후 에러 반환
        restore_staged_after_reset(project_path, &to_restore);
        return Err(anyhow::anyhow!(
            "git commit 오류: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    // 커밋 성공 후 임시 언스테이지된 파일 복원 (to_restore가 비어 있으면 no-op)
    restore_staged_after_reset(project_path, &to_restore);
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub async fn git_worktree_list(project_path: &str) -> anyhow::Result<Vec<GitWorktreeInfo>> {
    let output = Command::new("git")
        .args(["-C", project_path, "worktree", "list", "--porcelain"])
        .output()
        .map_err(|e| anyhow::anyhow!("git 실행 오류: {e}"))?;
    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "git worktree list 오류: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(parse_git_worktree_list(&output.stdout))
}

pub async fn git_worktree_add(
    project_path: &str,
    branch: &str,
    worktree_path: &str,
) -> anyhow::Result<String> {
    // 경로 이미 존재 여부 확인
    if std::path::Path::new(worktree_path).exists() {
        return Err(anyhow::anyhow!("이미 있는 경로예요: {worktree_path}"));
    }
    let output = Command::new("git")
        .args(["-C", project_path, "worktree", "add", "--", worktree_path, branch])
        .output()
        .map_err(|e| anyhow::anyhow!("git 실행 오류: {e}"))?;
    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "git worktree add 오류: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub async fn git_worktree_remove(
    project_path: &str,
    worktree_path: &str,
) -> anyhow::Result<String> {
    let output = Command::new("git")
        .args([
            "-C",
            project_path,
            "worktree",
            "remove",
            "--force",
            worktree_path,
        ])
        .output()
        .map_err(|e| anyhow::anyhow!("git 실행 오류: {e}"))?;
    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "git worktree remove 오류: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// 세션별 수정 파일 추적기. 충돌 감지(2개 이상 세션이 같은 파일 수정)에 사용된다.
#[derive(Default)]
pub struct FileTracker {
    files: Mutex<HashMap<String, HashSet<String>>>,
    /// session_id → project_path (훅 핸들러가 workspace 없이 충돌을 판단할 수 있도록)
    session_projects: Mutex<HashMap<String, String>>,
}

impl FileTracker {
    /// 세션이 시작될 때 세션과 프로젝트 경로를 연결한다.
    pub fn register_session(&self, session: &str, project_path: &str) {
        self.session_projects
            .lock()
            .unwrap()
            .insert(session.to_string(), project_path.to_string());
    }

    /// 세션 종료 시 프로젝트 연결을 해제한다.
    pub fn unregister_session(&self, session: &str) {
        self.session_projects.lock().unwrap().remove(session);
    }

    /// 세션이 속한 프로젝트 경로를 반환한다.
    pub fn project_path(&self, session: &str) -> Option<String> {
        self.session_projects.lock().unwrap().get(session).cloned()
    }

    /// 세션이 파일을 수정했음을 기록한다.
    pub fn track(&self, session: &str, path: &str) {
        let mut guard = self.files.lock().unwrap();
        guard
            .entry(session.to_string())
            .or_default()
            .insert(path.to_string());
    }

    /// 세션이 수정한 파일 집합을 반환한다.
    #[allow(dead_code)]
    pub fn files(&self, session: &str) -> HashSet<String> {
        self.files
            .lock()
            .unwrap()
            .get(session)
            .cloned()
            .unwrap_or_default()
    }

    /// 세션 종료 시 추적 정보를 지운다.
    pub fn clear(&self, session: &str) {
        self.files.lock().unwrap().remove(session);
    }

    /// 해당 경로를 수정한 모든 세션 목록을 반환한다.
    pub fn sessions_for_file(&self, path: &str) -> Vec<String> {
        self.files
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, files)| files.contains(path))
            .map(|(s, _)| s.clone())
            .collect()
    }

    /// 주어진 프로젝트 경로에 속한 세션 목록을 반환한다.
    pub fn sessions_in_project(&self, project_path: &str) -> Vec<String> {
        self.session_projects
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, p)| p.as_str() == project_path)
            .map(|(s, _)| s.clone())
            .collect()
    }

    /// project_path 하위 파일을 수정한 다른 세션이 있으면 충돌 경로 목록을 반환한다.
    pub fn conflicts(&self, session: &str, project_path: &str) -> Vec<String> {
        let guard = self.files.lock().unwrap();
        let my_files = match guard.get(session) {
            Some(f) => f,
            None => return vec![],
        };
        let mut result = vec![];
        for (other_session, other_files) in guard.iter() {
            if other_session == session {
                continue;
            }
            for path in other_files {
                if path.starts_with(project_path) && my_files.contains(path) {
                    result.push(path.clone());
                }
            }
        }
        result.sort();
        result.dedup();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- SVN ---

    #[test]
    fn parses_svn_status_output() {
        let result = parse_svn_status(b"? unversioned.txt\nM  modified.java\n");
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].status, '?');
        assert_eq!(result[0].rel_path, "unversioned.txt");
        assert_eq!(result[1].status, 'M');
        assert_eq!(result[1].rel_path, "modified.java");
    }

    #[test]
    fn svn_status_ignores_blank_lines() {
        let result = parse_svn_status(b"\nM  foo.rs\n\n");
        assert_eq!(result.len(), 1);
    }

    // --- Git ---

    #[test]
    fn parses_git_status_output() {
        let out = b" M src/lib.rs\n?? new_file.txt\n";
        let entries = parse_git_status(out);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].status, 'M');
        assert_eq!(entries[0].rel_path, "src/lib.rs");
        assert_eq!(entries[1].rel_path, "new_file.txt");
    }

    #[test]
    fn parses_git_worktree_list_output() {
        let list_output = b"worktree /a/main\nHEAD abc123\nbranch refs/heads/main\n\nworktree /a/feat\nHEAD def456\nbranch refs/heads/feat\n";
        let list = parse_git_worktree_list(list_output);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].branch, "main");
        assert_eq!(list[1].path, "/a/feat");
    }

    // --- FileTracker ---

    #[test]
    fn conflict_when_two_sessions_share_file() {
        let ft = FileTracker::default();
        ft.track("s1", "/proj/a.rs");
        ft.track("s2", "/proj/a.rs");
        let c = ft.conflicts("s1", "/proj");
        assert!(c.contains(&"/proj/a.rs".to_string()));
    }

    #[test]
    fn cleared_on_session_end() {
        let ft = FileTracker::default();
        ft.track("s1", "/proj/a.rs");
        ft.clear("s1");
        assert!(ft.files("s1").is_empty());
    }

    #[test]
    fn no_conflict_when_different_files() {
        let ft = FileTracker::default();
        ft.track("s1", "/proj/a.rs");
        ft.track("s2", "/proj/b.rs");
        let c = ft.conflicts("s1", "/proj");
        assert!(c.is_empty());
    }

    // --- git_commit selective staging ---

    #[test]
    fn git_commit_errors_during_revert_in_progress() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        Command::new("git").args(["-C", path, "init"]).output().unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.email", "t@t.com"])
            .output()
            .unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.name", "Test"])
            .output()
            .unwrap();
        std::fs::write(format!("{path}/file.txt"), "content").unwrap();
        Command::new("git").args(["-C", path, "add", "file.txt"]).output().unwrap();
        Command::new("git").args(["-C", path, "commit", "-m", "init"]).output().unwrap();
        std::fs::write(
            format!("{path}/.git/REVERT_HEAD"),
            "0000000000000000000000000000000000000000",
        )
        .unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let result = rt.block_on(git_commit(path, &["file.txt".to_string()], "revert commit"));
        assert!(result.is_err(), "must error during revert");
        let err = result.unwrap_err().to_string();
        assert!(err.contains("병합"), "error must mention revert/merge, got: {err}");
    }

    #[test]
    fn git_commit_restores_staged_when_commit_hook_rejects() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        Command::new("git").args(["-C", path, "init"]).output().unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.email", "t@t.com"])
            .output()
            .unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.name", "Test"])
            .output()
            .unwrap();
        // 초기 커밋
        std::fs::write(format!("{path}/init.txt"), "init").unwrap();
        Command::new("git").args(["-C", path, "add", "init.txt"]).output().unwrap();
        Command::new("git").args(["-C", path, "commit", "-m", "init"]).output().unwrap();
        // 테스트 파일
        std::fs::write(format!("{path}/selected.txt"), "sel").unwrap();
        std::fs::write(format!("{path}/other.txt"), "oth").unwrap();
        // other.txt 미리 staged
        Command::new("git").args(["-C", path, "add", "other.txt"]).output().unwrap();
        // pre-commit 훅으로 항상 실패
        let hooks_dir = format!("{path}/.git/hooks");
        std::fs::write(format!("{hooks_dir}/pre-commit"), "#!/bin/sh\nexit 1").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                format!("{hooks_dir}/pre-commit"),
                std::fs::Permissions::from_mode(0o755),
            )
            .unwrap();
        }
        let rt = tokio::runtime::Runtime::new().unwrap();
        let result =
            rt.block_on(git_commit(path, &["selected.txt".to_string()], "hook rejected"));
        assert!(result.is_err(), "must fail when pre-commit hook rejects");
        // 커밋 실패 후 other.txt 는 staged 상태로 복원돼야 한다
        let staged_out = Command::new("git")
            .args(["-C", path, "diff", "--cached", "--name-only"])
            .output()
            .unwrap();
        let staged = String::from_utf8_lossy(&staged_out.stdout);
        assert!(
            staged.contains("other.txt"),
            "other.txt must be re-staged after failed commit, got: {staged}"
        );
    }

    #[test]
    fn git_commit_errors_during_cherry_pick_in_progress() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        Command::new("git").args(["-C", path, "init"]).output().unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.email", "t@t.com"])
            .output()
            .unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.name", "Test"])
            .output()
            .unwrap();
        std::fs::write(format!("{path}/file.txt"), "content").unwrap();
        Command::new("git").args(["-C", path, "add", "file.txt"]).output().unwrap();
        Command::new("git").args(["-C", path, "commit", "-m", "init"]).output().unwrap();
        // CHERRY_PICK_HEAD 파일 생성으로 cherry-pick 중 상태 시뮬레이션
        std::fs::write(
            format!("{path}/.git/CHERRY_PICK_HEAD"),
            "0000000000000000000000000000000000000000",
        )
        .unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let result = rt.block_on(git_commit(path, &["file.txt".to_string()], "cherry commit"));
        assert!(result.is_err(), "must error during cherry-pick");
        let err = result.unwrap_err().to_string();
        assert!(err.contains("병합"), "error must mention merge/cherry-pick, got: {err}");
    }

    #[test]
    fn git_commit_errors_during_merge_in_progress() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        Command::new("git").args(["-C", path, "init"]).output().unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.email", "t@t.com"])
            .output()
            .unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.name", "Test"])
            .output()
            .unwrap();
        std::fs::write(format!("{path}/file.txt"), "content").unwrap();
        Command::new("git").args(["-C", path, "add", "file.txt"]).output().unwrap();
        Command::new("git").args(["-C", path, "commit", "-m", "init"]).output().unwrap();
        // MERGE_HEAD 파일을 직접 생성해 병합 중 상태를 시뮬레이션
        std::fs::write(format!("{path}/.git/MERGE_HEAD"), "0000000000000000000000000000000000000000")
            .unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let result = rt.block_on(git_commit(path, &["file.txt".to_string()], "merge commit"));
        assert!(result.is_err(), "must error during merge in progress");
        let err = result.unwrap_err().to_string();
        assert!(err.contains("병합"), "error must mention merge, got: {err}");
    }

    #[test]
    fn git_commit_errors_on_first_commit_with_extra_staged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        Command::new("git").args(["-C", path, "init"]).output().unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.email", "t@t.com"])
            .output()
            .unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.name", "Test"])
            .output()
            .unwrap();
        std::fs::write(format!("{path}/selected.txt"), "sel").unwrap();
        std::fs::write(format!("{path}/other.txt"), "oth").unwrap();
        Command::new("git")
            .args(["-C", path, "add", "selected.txt", "other.txt"])
            .output()
            .unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let result =
            rt.block_on(git_commit(path, &["selected.txt".to_string()], "first commit"));
        assert!(result.is_err(), "must error when unselected files staged on first commit");
    }

    #[test]
    fn git_commit_does_not_include_pre_staged_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        Command::new("git").args(["-C", path, "init"]).output().unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.email", "t@t.com"])
            .output()
            .unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.name", "Test"])
            .output()
            .unwrap();
        // 초기 커밋 (git diff --cached 베이스 확보)
        std::fs::write(format!("{path}/init.txt"), "init").unwrap();
        Command::new("git").args(["-C", path, "add", "init.txt"]).output().unwrap();
        Command::new("git").args(["-C", path, "commit", "-m", "init"]).output().unwrap();
        // 테스트 파일 생성
        std::fs::write(format!("{path}/selected.txt"), "sel").unwrap();
        std::fs::write(format!("{path}/other.txt"), "oth").unwrap();
        // other.txt 먼저 스테이징 (외부 git add 시뮬레이션)
        Command::new("git").args(["-C", path, "add", "other.txt"]).output().unwrap();
        // selected.txt 만 커밋
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(git_commit(path, &["selected.txt".to_string()], "selective commit"))
            .unwrap();
        // other.txt 는 커밋 후에도 staged 상태여야 한다
        let staged_out = Command::new("git")
            .args(["-C", path, "diff", "--cached", "--name-only"])
            .output()
            .unwrap();
        let staged = String::from_utf8_lossy(&staged_out.stdout);
        assert!(
            staged.contains("other.txt"),
            "other.txt must remain staged after selective commit, got: {staged}"
        );
        // selected.txt 는 HEAD 에 포함돼야 한다
        let show_out = Command::new("git")
            .args(["-C", path, "show", "--name-only", "--format=", "HEAD"])
            .output()
            .unwrap();
        let committed = String::from_utf8_lossy(&show_out.stdout);
        assert!(
            committed.contains("selected.txt"),
            "selected.txt must be in HEAD commit"
        );
        assert!(
            !committed.contains("other.txt"),
            "other.txt must NOT be in HEAD commit"
        );
    }

    #[test]
    fn git_commit_handles_bracket_in_filename() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        Command::new("git").args(["-C", path, "init"]).output().unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.email", "t@t.com"])
            .output()
            .unwrap();
        Command::new("git")
            .args(["-C", path, "config", "user.name", "Test"])
            .output()
            .unwrap();
        std::fs::write(format!("{path}/init.txt"), "init").unwrap();
        Command::new("git").args(["-C", path, "add", "init.txt"]).output().unwrap();
        Command::new("git").args(["-C", path, "commit", "-m", "init"]).output().unwrap();
        // glob 메타문자가 포함된 파일명과 glob 매칭 후보 모두 생성
        // --literal-pathspecs 없으면 "a[1].txt" pathspec이 "a1.txt"에 매칭되어 의도치 않은 커밋 발생
        std::fs::write(format!("{path}/a[1].txt"), "bracket").unwrap();
        std::fs::write(format!("{path}/a1.txt"), "a1content").unwrap();
        std::fs::write(format!("{path}/other.txt"), "other").unwrap();
        Command::new("git").args(["-C", path, "add", "other.txt"]).output().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let result =
            rt.block_on(git_commit(path, &["a[1].txt".to_string()], "bracket commit"));
        assert!(result.is_ok(), "must succeed with bracket filename: {:?}", result);
        // a[1].txt 만 커밋됐는지 확인 (a1.txt 는 미포함)
        let show_out = Command::new("git")
            .args(["-C", path, "show", "--name-only", "--format=", "HEAD"])
            .output()
            .unwrap();
        let committed = String::from_utf8_lossy(&show_out.stdout);
        assert!(
            committed.contains("a[1].txt"),
            "a[1].txt must be in HEAD commit, got: {committed}"
        );
        assert!(
            !committed.contains("a1.txt"),
            "a1.txt must NOT be in HEAD commit (literal-pathspecs), got: {committed}"
        );
        // other.txt 는 staged 상태 유지
        let staged_out = Command::new("git")
            .args(["-C", path, "diff", "--cached", "--name-only"])
            .output()
            .unwrap();
        let staged = String::from_utf8_lossy(&staged_out.stdout);
        assert!(staged.contains("other.txt"), "other.txt must still be staged, got: {staged}");
    }
}
