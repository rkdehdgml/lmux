#![allow(dead_code)] // Task 4에서 Tauri 명령에 연결 시 제거
use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::sync::Mutex;

use crate::file_diff::{decode, file_diff, new_file_diff, FileDiff};

/// 콘솔 창이 깜빡이지 않게 실행한다.
pub fn command(program: &str) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// SVN이 아직 관리하지 않는 새 파일의 줄 수. 폴더와 이진 파일은 0.
fn count_new_file_lines(path: &std::path::Path) -> usize {
    use std::io::Read;
    if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return 0;
    }
    let Ok(mut file) = std::fs::File::open(path) else { return 0 };
    let (mut lines, mut last) = (0, b'\n');
    let mut buf = [0u8; 64 * 1024];
    loop {
        match file.read(&mut buf) {
            Ok(0) => return lines + usize::from(last != b'\n'),
            Ok(n) if !buf[..n].contains(&0) => {
                lines += buf[..n].iter().filter(|&&b| b == b'\n').count();
                last = buf[n - 1];
            }
            _ => return 0,
        }
    }
}

/// `git diff --numstat -z` 출력의 추가·삭제 줄 수 합계. 이진 파일(`-`)은 세지 않는다.
/// 이름이 바뀐 파일은 뒤에 옛 이름·새 이름이 따로 오므로 세 칸짜리 기록만 읽는다.
pub fn parse_numstat(output: &[u8]) -> (usize, usize) {
    output.split(|&b| b == 0).fold((0, 0), |(add, del), record| {
        let text = String::from_utf8_lossy(record);
        let cols: Vec<&str> = text.splitn(3, '\t').collect();
        match cols[..] {
            [a, d, _] => (add + a.trim().parse().unwrap_or(0), del + d.trim().parse().unwrap_or(0)),
            _ => (add, del),
        }
    })
}

/// 통합 diff의 추가·삭제 줄 수. `---`로 시작하는 본문을 머리글로 오해하지 않게 묶음(@@) 길이로 센다.
pub fn count_unified_diff(diff: &str) -> (usize, usize) {
    let (mut add, mut del) = (0, 0);
    let (mut old_left, mut new_left) = (0usize, 0usize);
    for line in diff.lines() {
        if old_left == 0 && new_left == 0 {
            if let Some((old, new)) = parse_hunk_lengths(line) {
                (old_left, new_left) = (old, new);
            }
            continue;
        }
        match line.as_bytes().first() {
            Some(b'+') => {
                add += 1;
                new_left = new_left.saturating_sub(1);
            }
            Some(b'-') => {
                del += 1;
                old_left = old_left.saturating_sub(1);
            }
            Some(b'\\') => {}
            _ => {
                old_left = old_left.saturating_sub(1);
                new_left = new_left.saturating_sub(1);
            }
        }
    }
    (add, del)
}

/// `@@ -1,7 +1,11 @@` → (7, 11). 길이가 없으면 1.
fn parse_hunk_lengths(line: &str) -> Option<(usize, usize)> {
    let mut parts = line.strip_prefix("@@ -")?.split(' ');
    let len = |range: &str| match range.split_once(',') {
        Some((_, n)) => n.parse().ok(),
        None => Some(1),
    };
    Some((len(parts.next()?)?, len(parts.next()?.strip_prefix('+')?)?))
}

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
            // Windows의 svn은 이름을 CP949로 낸다. 한글 이름 파일이 목록에서 빠지지 않게 한다.
            let path = decode(line.get(1..)?).trim().to_string();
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
    let output = command("svn")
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

/// svn은 이름의 마지막 `@` 뒤를 리비전으로 읽으므로, `@`가 든 이름에는 하나를 더 붙인다.
pub fn svn_target(rel_path: &str) -> String {
    if rel_path.contains('@') { format!("{rel_path}@") } else { rel_path.to_string() }
}

/// 받아 온 원본(BASE)과 지금 파일의 비교.
pub async fn svn_diff_file(project_path: &str, rel_path: &str) -> anyhow::Result<FileDiff> {
    let run = |args: &[&str], target: &str| -> anyhow::Result<Vec<u8>> {
        let output = command("svn")
            .args(args)
            .args(["--", target])
            .current_dir(project_path)
            .output()
            .map_err(|e| anyhow::anyhow!("svn 실행 오류: {e}"))?;
        if !output.status.success() {
            return Err(anyhow::anyhow!("svn {} 오류: {}", args[0], decode(&output.stderr)));
        }
        Ok(output.stdout)
    };
    if run(&["status", "--depth", "empty"], &svn_target(rel_path))?.starts_with(b"?") {
        return new_file_diff(&std::path::Path::new(project_path).join(rel_path));
    }
    if std::path::Path::new(project_path).join(rel_path).is_dir() {
        return Err(anyhow::anyhow!("폴더예요. 안의 파일을 골라 비교해 주세요."));
    }
    file_diff(|context, ignore_eol| {
        let ext = format!("-U {context}{}", if ignore_eol { " --ignore-eol-style" } else { "" });
        // 작업 사본끼리 비교하는 diff는 다른 명령과 달리 `@`를 떼지 않으므로 이름을 그대로 넘긴다.
        let out = run(&["diff", "--internal-diff", "-x", &ext], rel_path)?;
        // 지운 폴더는 디스크에 없어 위에서 걸리지 않는다. 여러 파일의 비교를 한 파일처럼 보이지 않게 한다.
        if out.split(|&b| b == b'\n').filter(|l| l.starts_with(b"Index: ")).count() > 1 {
            return Err(anyhow::anyhow!("폴더예요. 안의 파일을 골라 비교해 주세요."));
        }
        Ok(out)
    })
}

/// 작업 사본 전체의 추가·삭제 줄 수. 버전 관리에 없는 새 파일의 줄도 더한다.
pub async fn svn_line_counts(project_path: &str, entries: &[SvnEntry]) -> anyhow::Result<(usize, usize)> {
    let output = command("svn")
        .args(["diff"])
        .current_dir(project_path)
        .output()
        .map_err(|e| anyhow::anyhow!("svn 실행 오류: {e}"))?;
    if !output.status.success() {
        return Err(anyhow::anyhow!("svn diff 오류: {}", String::from_utf8_lossy(&output.stderr)));
    }
    let (add, del) = count_unified_diff(&String::from_utf8_lossy(&output.stdout));
    let root = std::path::Path::new(project_path);
    let new_lines: usize =
        entries.iter().filter(|e| e.status == '?').map(|e| count_new_file_lines(&root.join(&e.rel_path))).sum();
    Ok((add + new_lines, del))
}

pub async fn svn_update(project_path: &str) -> anyhow::Result<String> {
    let output = command("svn")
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
    let targets: Vec<String> = files.iter().map(|f| svn_target(f)).collect();
    args.push("--");
    args.extend(targets.iter().map(String::as_str));
    let output = command("svn")
        .args(&args)
        .current_dir(project_path)
        .output()
        .map_err(|e| anyhow::anyhow!("svn 실행 오류: {e}"))?;
    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "svn commit 오류: {}",
            decode(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub async fn svn_revert(project_path: &str, files: &[String]) -> anyhow::Result<String> {
    let mut args = vec!["revert"];
    let targets: Vec<String> = files.iter().map(|f| svn_target(f)).collect();
    args.push("--");
    args.extend(targets.iter().map(String::as_str));
    let output = command("svn")
        .args(&args)
        .current_dir(project_path)
        .output()
        .map_err(|e| anyhow::anyhow!("svn 실행 오류: {e}"))?;
    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "svn revert 오류: {}",
            decode(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

// ─────────────────────── Git 명령 ───────────────────────

/// `git status --porcelain -z` 출력을 파싱한다. `-z`는 한글·공백 이름을 따옴표로 바꾸지 않는다.
pub fn parse_git_status(output: &[u8]) -> Vec<GitEntry> {
    output
        .split(|&b| b == 0)
        .filter_map(|line| {
            if line.len() < 4 {
                return None;
            }
            let xy = std::str::from_utf8(&line[..2]).ok()?;
            let status_char = xy.chars().find(|c| !c.is_whitespace()).unwrap_or('?');
            let path = std::str::from_utf8(line.get(3..)?).ok()?.to_string();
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

/// 삭제를 스테이지한 뒤 같은 이름으로 다시 만든 파일은 두 줄(`D`, `??`)로 온다.
/// 커밋하면 지금 내용이 들어가므로 수정 한 건으로 합친다.
fn merge_same_path(entries: Vec<GitEntry>) -> Vec<GitEntry> {
    let new_files: HashSet<String> =
        entries.iter().filter(|e| e.status == '?').map(|e| e.rel_path.clone()).collect();
    let mut merged = HashSet::new();
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        if entry.status != '?' && new_files.contains(&entry.rel_path) {
            merged.insert(entry.rel_path.clone());
            out.push(GitEntry { status: 'M', ..entry });
        } else if !merged.contains(&entry.rel_path) {
            out.push(entry);
        }
    }
    out
}

pub async fn git_status(project_path: &str) -> anyhow::Result<Vec<GitEntry>> {
    let output = command("git")
        .args(["-C", project_path, "status", "--porcelain", "-z", "--no-renames", "--untracked-files=all"])
        .output()
        .map_err(|e| anyhow::anyhow!("git 실행 오류: {e}"))?;
    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "git status 오류: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(merge_same_path(parse_git_status(&output.stdout)))
}

/// git을 실행해 표준 출력을 돌려준다. 경로는 명령줄 길이 제한에 걸리지 않게 표준 입력으로 넘긴다.
fn run_git_paths(
    project_path: &str,
    index: Option<&std::path::Path>,
    args: &[&str],
    paths: &[&str],
) -> anyhow::Result<Vec<u8>> {
    use std::io::Write;
    use std::process::Stdio;
    let mut cmd = command("git");
    cmd.args(["--literal-pathspecs", "-C", project_path]).args(args);
    if !paths.is_empty() {
        cmd.args(["--pathspec-from-file=-", "--pathspec-file-nul"]);
    }
    if let Some(index) = index {
        cmd.env("GIT_INDEX_FILE", index);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| anyhow::anyhow!("git 실행 오류: {e}"))?;
    // git이 먼저 끝나면 쓰기가 실패할 수 있다. 원인은 아래 종료 코드와 오류 글로 알린다.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(paths.join("\0").as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| anyhow::anyhow!("git 실행 오류: {e}"))?;
    if !out.status.success() {
        let detail = [&out.stderr, &out.stdout].map(|b| String::from_utf8_lossy(b).trim().to_string()).join("\n");
        return Err(anyhow::anyhow!("git {} 오류: {}", args[0], detail.trim()));
    }
    Ok(out.stdout)
}

/// 새 파일까지 등록한 스테이지 사본. 원래 스테이지를 건드리지 않고 마지막 커밋과 지금 파일을 비교하는 데 쓴다.
struct ScratchIndex(std::path::PathBuf);

impl ScratchIndex {
    fn new(project_path: &str, new_files: &[&str]) -> anyhow::Result<Self> {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let scratch = Self(std::env::temp_dir().join(format!("lmux-index-{}-{seq}", std::process::id())));
        let real = run_git_paths(project_path, None, &["rev-parse", "--git-path", "index"], &[])?;
        let real = std::path::Path::new(project_path).join(String::from_utf8_lossy(&real).trim_end());
        match std::fs::copy(&real, &scratch.0) {
            Ok(_) => {}
            // 아직 아무것도 스테이지하지 않은 새 저장소에는 파일이 없다.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(anyhow::anyhow!("git 스테이지 읽기 오류: {e}")),
        }
        // 이미 등록된 파일은 그대로 두면 되고, 무시 목록에 있는 파일은 git이 등록을 거절한다.
        let addable = git_untracked(project_path)?;
        let new_files: Vec<&str> = new_files.iter().copied().filter(|f| addable.contains(*f)).collect();
        if !new_files.is_empty() {
            run_git_paths(project_path, Some(&scratch.0), &["add", "-N"], &new_files)?;
        }
        Ok(scratch)
    }
}

impl Drop for ScratchIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// 추적하지 않는 파일(무시 목록에 있는 것은 빼고).
fn git_untracked(project_path: &str) -> anyhow::Result<HashSet<String>> {
    let out = run_git_paths(project_path, None, &["ls-files", "--others", "--exclude-standard", "-z"], &[])?;
    Ok(String::from_utf8_lossy(&out).split('\0').filter(|l| !l.is_empty()).map(String::from).collect())
}

fn git_has_head(project_path: &str) -> bool {
    run_git_paths(project_path, None, &["rev-parse", "--verify", "--quiet", "HEAD"], &[]).is_ok()
}

/// 비교 기준. 커밋이 없으면 빈 트리와 비교한다.
fn git_base(project_path: &str) -> anyhow::Result<String> {
    if git_has_head(project_path) {
        return Ok("HEAD".into());
    }
    let tree = run_git_paths(project_path, None, &["hash-object", "-t", "tree", "--stdin"], &[])?;
    Ok(String::from_utf8_lossy(&tree).trim().to_string())
}

/// 파일이 있는지. 권한 문제 같은 오류를 "없음"으로 보지 않는다.
fn exists_on_disk(project_path: &str, rel_path: &str) -> anyhow::Result<bool> {
    match std::fs::symlink_metadata(std::path::Path::new(project_path).join(rel_path)) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(anyhow::anyhow!("{rel_path} 파일을 확인하지 못했어요: {e}")),
    }
}

/// 마지막 커밋과 지금 파일을 비교한 추가·삭제 줄 수(스테이지 여부 무관, 새 파일 포함).
pub async fn git_line_counts(project_path: &str, entries: &[GitEntry]) -> anyhow::Result<(usize, usize)> {
    let mut on_disk = vec![];
    for e in entries {
        if exists_on_disk(project_path, &e.rel_path)? {
            on_disk.push(e.rel_path.as_str());
        }
    }
    let scratch = ScratchIndex::new(project_path, &on_disk)?;
    let base = git_base(project_path)?;
    let out = run_git_paths(project_path, Some(&scratch.0), &["diff", &base, "--numstat", "-z", "-M"], &[])?;
    Ok(parse_numstat(&out))
}

/// 커밋하면 들어갈 내용(마지막 커밋과 지금 파일의 차이).
pub async fn git_diff_file(project_path: &str, rel_path: &str) -> anyhow::Result<FileDiff> {
    let new_files: &[&str] = if exists_on_disk(project_path, rel_path)? { &[rel_path] } else { &[] };
    let scratch = ScratchIndex::new(project_path, new_files)?;
    let base = git_base(project_path)?;
    file_diff(|context, ignore_eol| {
        let unified = format!("-U{context}");
        let mut args = vec!["-c", "core.quotepath=false", "diff", "--no-ext-diff", "--no-textconv", "--no-color", &unified];
        if ignore_eol {
            args.push("--ignore-cr-at-eol");
        }
        args.extend([base.as_str(), "--", rel_path]);
        run_git_paths(project_path, Some(&scratch.0), &args, &[])
    })
}

pub async fn git_commit(
    project_path: &str,
    files: &[String],
    message: &str,
) -> anyhow::Result<String> {
    // 병합/cherry-pick/revert 중에는 선택 커밋이 의도치 않게 완료할 수 있으므로 차단
    for in_progress_ref in &["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD"] {
        let active = command("git")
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
    if files.is_empty() {
        return Err(anyhow::anyhow!("커밋할 파일을 선택해 주세요."));
    }
    let list = |args: &[&str]| -> anyhow::Result<HashSet<String>> {
        let out = run_git_paths(project_path, None, args, &[])?;
        Ok(String::from_utf8_lossy(&out).split('\0').filter(|l| !l.is_empty()).map(String::from).collect())
    };
    let selected: Vec<&str> = files.iter().map(|f| f.as_str()).collect();
    if !git_has_head(project_path) {
        let mut others: Vec<String> = list(&["diff", "--cached", "--name-only", "--no-renames", "-z"])?
            .into_iter()
            .filter(|f| !selected.contains(&f.as_str()))
            .collect();
        if !others.is_empty() {
            others.sort();
            return Err(anyhow::anyhow!(
                "첫 커밋에서 선택하지 않은 staged 파일이 있습니다: {}",
                others.join(", ")
            ));
        }
    }
    // 파일이 폴더로 바뀐 경로를 넘기면 git이 그 안의 고르지 않은 파일까지 커밋한다(서브모듈은 제외).
    let root = std::path::Path::new(project_path);
    if let Some(dir) = selected.iter().find(|f| root.join(f).is_dir() && !root.join(f).join(".git").exists()) {
        return Err(anyhow::anyhow!("{dir}은(는) 파일에서 폴더로 바뀌어 여기서 나눠 커밋할 수 없어요. 터미널에서 커밋해 주세요."));
    }
    refuse_losing_staged_only_changes(project_path, &selected)?;
    // `commit --only`는 git이 아는 파일만 받으므로 새 파일은 이름만 먼저 등록한다.
    let known = list(&["ls-files", "-z"])?;
    let mut added = vec![];
    for f in selected.iter().filter(|f| !known.contains(**f)) {
        if exists_on_disk(project_path, f)? {
            added.push(*f);
        }
    }
    let addable = git_untracked(project_path)?;
    let ignored: Vec<&str> = added.iter().copied().filter(|f| !addable.contains(*f)).collect();
    if !ignored.is_empty() {
        // `--only`는 디스크에 있는 파일을 도로 추가하므로 "추적만 끄기"를 커밋할 수 없다.
        return Err(anyhow::anyhow!(
            "추적만 끄고 파일은 남겨 둔 변경은 여기서 커밋할 수 없어요. 체크를 빼거나 터미널에서 커밋해 주세요: {}",
            ignored.join(", ")
        ));
    }
    // `--only`: 고른 파일의 지금 내용만 커밋한다. 고르지 않은 파일의 스테이지는 git이 그대로 둔다.
    if !added.is_empty() {
        run_git_paths(project_path, None, &["add", "-N"], &added)?;
    }
    match run_git_paths(project_path, None, &["commit", "--only", "-m", message], &selected) {
        Ok(out) => Ok(String::from_utf8_lossy(&out).into_owned()),
        Err(e) => match unregister_new_files(project_path, &added) {
            Ok(()) => Err(e),
            Err(undo) => Err(anyhow::anyhow!("{e}\n새 파일 등록을 되돌리지 못했어요: {undo}")),
        },
    }
}

/// 스테이지에는 변경이 있는데 지금 파일은 마지막 커밋과 같으면, 커밋할 내용은 없고 스테이지만 지워진다. 막는다.
fn refuse_losing_staged_only_changes(project_path: &str, selected: &[&str]) -> anyhow::Result<()> {
    let base = git_base(project_path)?;
    let names = |index: Option<&std::path::Path>, args: &[&str]| -> anyhow::Result<HashSet<String>> {
        let out = run_git_paths(project_path, index, args, &[])?;
        Ok(String::from_utf8_lossy(&out).split('\0').filter(|l| !l.is_empty()).map(String::from).collect())
    };
    let staged = names(None, &["diff", "--cached", &base, "--name-only", "--no-renames", "-z"])?;
    // 삭제만 스테이지하고 파일은 남아 있으면 진짜 스테이지로는 "삭제"로 보인다. 화면과 같은 사본으로 비교한다.
    let mut on_disk = vec![];
    for f in selected {
        if exists_on_disk(project_path, f)? {
            on_disk.push(*f);
        }
    }
    let scratch = ScratchIndex::new(project_path, &on_disk)?;
    let current = names(Some(&scratch.0), &["diff", &base, "--name-only", "--no-renames", "-z"])?;
    let lost: Vec<&str> = selected.iter().copied().filter(|f| staged.contains(*f) && !current.contains(*f)).collect();
    if lost.is_empty() {
        return Ok(());
    }
    Err(anyhow::anyhow!(
        "스테이지에만 변경이 남아 있고 지금 파일은 마지막 커밋과 같아요. 커밋하면 그 변경이 사라지니 체크를 빼 주세요: {}",
        lost.join(", ")
    ))
}

/// 커밋이 실패했을 때 이름만 등록해 둔 새 파일을 뺀다. 그사이 다른 곳에서 내용까지 스테이지한 파일은 건드리지 않는다.
fn unregister_new_files(project_path: &str, added: &[&str]) -> anyhow::Result<()> {
    if added.is_empty() {
        return Ok(());
    }
    let out = run_git_paths(project_path, None, &["diff", "--name-only", "--diff-filter=A", "--no-renames", "-z"], &[])?;
    let out = String::from_utf8_lossy(&out);
    let name_only: HashSet<&str> = out.split('\0').collect();
    let ours: Vec<&str> = added.iter().copied().filter(|f| name_only.contains(f)).collect();
    if ours.is_empty() {
        return Ok(());
    }
    run_git_paths(project_path, None, &["rm", "--cached", "-f", "-q", "--ignore-unmatch"], &ours).map(|_| ())
}

pub async fn git_worktree_list(project_path: &str) -> anyhow::Result<Vec<GitWorktreeInfo>> {
    let output = command("git")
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
    let output = command("git")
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
    let output = command("git")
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
        let out = b" M src/lib.rs\0?? new_file.txt\0";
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

    // --- 변경 사항 창: 이름·diff·줄 수 ---

    fn run_git(path: &str, args: &[&str]) {
        let out = Command::new("git").args(["-C", path]).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    /// `한글 이름.txt`(2줄)와 `지울 파일.txt`(1줄)가 커밋된 저장소.
    fn sample_repo() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap().to_string();
        run_git(&path, &["init", "-q"]);
        run_git(&path, &["config", "user.email", "t@t.com"]);
        run_git(&path, &["config", "user.name", "Test"]);
        std::fs::write(dir.path().join("한글 이름.txt"), "a\nb\n").unwrap();
        std::fs::write(dir.path().join("지울 파일.txt"), "z\n").unwrap();
        run_git(&path, &["add", "."]);
        run_git(&path, &["commit", "-q", "-m", "init"]);
        (dir, path)
    }

    fn block<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Runtime::new().unwrap().block_on(f)
    }

    #[test]
    fn korean_and_spaced_names_can_be_listed_diffed_and_committed() {
        let (dir, path) = sample_repo();
        std::fs::write(dir.path().join("한글 이름.txt"), "a\nc\n").unwrap();
        let entries = block(git_status(&path)).unwrap();
        assert_eq!(entries, vec![GitEntry { status: 'M', rel_path: "한글 이름.txt".into() }]);
        let diff = block(git_diff_file(&path, "한글 이름.txt")).unwrap().text;
        assert!(diff.contains("+c"));
        assert!(diff.contains("+++ b/한글 이름.txt"), "머리글의 한글 이름이 숫자로 바뀌지 않는다: {diff}");
        block(git_commit(&path, &["한글 이름.txt".into()], "msg")).unwrap();
        assert!(block(git_status(&path)).unwrap().is_empty());
    }

    #[test]
    fn diff_shows_staged_and_untracked_content() {
        let (dir, path) = sample_repo();
        std::fs::write(dir.path().join("한글 이름.txt"), "a\nstaged\n").unwrap();
        run_git(&path, &["add", "."]);
        std::fs::write(dir.path().join("새 파일.txt"), "new\n").unwrap();
        assert!(block(git_diff_file(&path, "한글 이름.txt")).unwrap().text.contains("+staged"));
        assert!(block(git_diff_file(&path, "새 파일.txt")).unwrap().text.contains("+new"));
    }

    #[test]
    fn line_counts_cover_staged_unstaged_deleted_and_new_files() {
        let (dir, path) = sample_repo();
        std::fs::write(dir.path().join("한글 이름.txt"), "a\nc\nd\n").unwrap(); // +2 -1
        std::fs::remove_file(dir.path().join("지울 파일.txt")).unwrap(); // -1
        run_git(&path, &["add", "."]);
        std::fs::write(dir.path().join("new.txt"), "1\n2").unwrap(); // +2
        let entries = block(git_status(&path)).unwrap();
        assert_eq!(block(git_line_counts(&path, &entries)).unwrap(), (4, 2));
    }

    #[test]
    fn line_counts_and_diff_work_before_first_commit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        run_git(path, &["init", "-q"]);
        std::fs::write(dir.path().join("a.txt"), "1\n2\n").unwrap();
        run_git(path, &["add", "."]);
        let entries = block(git_status(path)).unwrap();
        assert_eq!(block(git_line_counts(path, &entries)).unwrap(), (2, 0));
        assert!(block(git_diff_file(path, "a.txt")).unwrap().text.contains("+1"));
    }

    #[test]
    fn git_commit_accepts_deleted_files_staged_or_not() {
        for staged in [true, false] {
            let (dir, path) = sample_repo();
            std::fs::remove_file(dir.path().join("지울 파일.txt")).unwrap();
            if staged {
                run_git(&path, &["add", "-A"]);
            }
            block(git_commit(&path, &["지울 파일.txt".into()], "del")).unwrap();
            assert!(block(git_status(&path)).unwrap().is_empty(), "staged={staged}");
        }
    }

    #[test]
    fn unified_diff_count_ignores_headers_but_not_dashed_content() {
        let diff = "Index: a\n--- a\t(revision 1)\n+++ a\t(working copy)\n@@ -1,3 +1,3 @@\n x\n--- old\n+++ new\n y\n\\ No newline at end of file\nIndex: b\n--- b\n+++ b\n@@ -0,0 +1 @@\n+one\n";
        assert_eq!(count_unified_diff(diff), (2, 1));
    }

    #[test]
    fn numstat_skips_binary_files() {
        assert_eq!(parse_numstat(b"3\t1\ta.txt\0-\t-\tb.png\x002\t0\tc.txt\0"), (5, 1));
    }

    fn git_out(path: &str, args: &[&str]) -> String {
        let out = Command::new("git").args(["-C", path]).args(args).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn committing_one_file_keeps_partial_staging_of_others() {
        let (dir, path) = sample_repo();
        let other = dir.path().join("한글 이름.txt");
        std::fs::write(&other, "staged only\n").unwrap();
        std::fs::write(dir.path().join("new.txt"), "new staged\n").unwrap();
        run_git(&path, &["add", "."]);
        std::fs::write(&other, "work tree\n").unwrap();
        std::fs::write(dir.path().join("new.txt"), "new later\n").unwrap();
        std::fs::write(dir.path().join("골라.txt"), "pick\n").unwrap();
        block(git_commit(&path, &["골라.txt".into()], "msg")).unwrap();
        assert_eq!(git_out(&path, &["show", ":한글 이름.txt"]), "staged only\n");
        assert_eq!(git_out(&path, &["show", ":new.txt"]), "new staged\n");
        assert_eq!(git_out(&path, &["-c", "core.quotepath=false", "show", "--name-only", "--format="]), "골라.txt\n");
    }

    #[test]
    fn rejected_commit_leaves_the_index_as_it_was() {
        let (dir, path) = sample_repo();
        std::fs::write(dir.path().join(".git/hooks/pre-commit"), "#!/bin/sh\nexit 1\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let hook = dir.path().join(".git/hooks/pre-commit");
            std::fs::set_permissions(hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(dir.path().join("한글 이름.txt"), "staged\n").unwrap();
        run_git(&path, &["add", "."]);
        std::fs::write(dir.path().join("new.txt"), "n\n").unwrap();
        let before = git_out(&path, &["status", "--porcelain"]);
        assert!(block(git_commit(&path, &["new.txt".into()], "msg")).is_err());
        assert_eq!(git_out(&path, &["status", "--porcelain"]), before);
    }

    #[test]
    fn files_in_a_new_folder_are_listed_one_by_one() {
        let (dir, path) = sample_repo();
        std::fs::create_dir(dir.path().join("새 폴더")).unwrap();
        std::fs::write(dir.path().join("새 폴더/a.txt"), "a\n").unwrap();
        std::fs::write(dir.path().join("새 폴더/b.txt"), "b\n").unwrap();
        block(git_commit(&path, &["새 폴더/a.txt".into()], "msg")).unwrap();
        let left: Vec<String> = block(git_status(&path)).unwrap().into_iter().map(|e| e.rel_path).collect();
        assert_eq!(left, ["새 폴더/b.txt"]);
    }

    #[test]
    fn recreated_file_after_staged_delete_is_one_change_with_its_real_diff() {
        let (dir, path) = sample_repo();
        run_git(&path, &["rm", "-q", "지울 파일.txt"]);
        std::fs::write(dir.path().join("지울 파일.txt"), "again\n").unwrap();
        let entries = block(git_status(&path)).unwrap();
        assert_eq!(entries, vec![GitEntry { status: 'M', rel_path: "지울 파일.txt".into() }]);
        let diff = block(git_diff_file(&path, "지울 파일.txt")).unwrap().text;
        assert!(diff.contains("-z") && diff.contains("+again"), "{diff}");
        assert_eq!(block(git_line_counts(&path, &entries)).unwrap(), (1, 1));
        block(git_commit(&path, &["지울 파일.txt".into()], "msg")).unwrap();
        assert_eq!(git_out(&path, &["show", "HEAD:지울 파일.txt"]), "again\n");
    }

    #[test]
    fn staged_delete_of_an_unchanged_recreated_file_is_not_silently_dropped() {
        let (dir, path) = sample_repo();
        run_git(&path, &["rm", "-q", "--cached", "지울 파일.txt"]);
        std::fs::write(dir.path().join("한글 이름.txt"), "edited\n").unwrap();
        let both = ["지울 파일.txt".to_string(), "한글 이름.txt".to_string()];
        let before = git_out(&path, &["status", "--porcelain"]);
        let e = block(git_commit(&path, &both, "msg")).unwrap_err().to_string();
        assert!(e.contains("지울 파일.txt") && !e.contains("한글 이름.txt"), "{e}");
        assert_eq!(git_out(&path, &["status", "--porcelain"]), before);
    }

    #[test]
    fn untracked_and_ignored_file_shows_as_deleted_and_is_refused_clearly() {
        let (dir, path) = sample_repo();
        std::fs::write(dir.path().join(".gitignore"), "지울*\n").unwrap();
        run_git(&path, &["rm", "-q", "--cached", "지울 파일.txt"]);
        let entries = block(git_status(&path)).unwrap();
        assert!(entries.contains(&GitEntry { status: 'D', rel_path: "지울 파일.txt".into() }), "{entries:?}");
        assert!(block(git_diff_file(&path, "지울 파일.txt")).unwrap().text.contains("-z"));
        assert_eq!(block(git_line_counts(&path, &entries)).unwrap(), (1, 1));
        let before = git_out(&path, &["status", "--porcelain"]);
        let both = ["지울 파일.txt".to_string(), ".gitignore".to_string()];
        let e = block(git_commit(&path, &both, "msg")).unwrap_err().to_string();
        assert!(e.contains("지울 파일.txt") && e.contains("터미널"), "{e}");
        assert_eq!(git_out(&path, &["status", "--porcelain"]), before);
        // 나머지 파일은 그대로 커밋되고 삭제 스테이지는 남는다
        block(git_commit(&path, &[".gitignore".into()], "msg")).unwrap();
        assert!(git_out(&path, &["-c", "core.quotepath=false", "status", "--porcelain"]).starts_with("D  "));
    }

    #[test]
    fn renaming_without_edits_counts_no_lines_and_reading_never_touches_the_index() {
        let (dir, path) = sample_repo();
        std::fs::rename(dir.path().join("한글 이름.txt"), dir.path().join("123")).unwrap();
        let before = std::fs::read(dir.path().join(".git/index")).unwrap();
        let entries = block(git_status(&path)).unwrap();
        assert_eq!(block(git_line_counts(&path, &entries)).unwrap(), (0, 0));
        block(git_diff_file(&path, "123")).unwrap();
        assert_eq!(std::fs::read(dir.path().join(".git/index")).unwrap(), before);
    }

    #[test]
    fn hundreds_of_long_names_do_not_hit_the_command_line_limit() {
        let (dir, path) = sample_repo();
        let names: Vec<String> = (0..400).map(|i| format!("{}-{i}.txt", "n".repeat(100))).collect();
        for n in &names {
            std::fs::write(dir.path().join(n), "x\n").unwrap();
        }
        block(git_commit(&path, &names, "many")).unwrap();
        assert!(block(git_status(&path)).unwrap().is_empty());
    }

    #[test]
    fn staged_only_change_is_not_silently_dropped() {
        let (dir, path) = sample_repo();
        let file = dir.path().join("한글 이름.txt");
        std::fs::write(&file, "staged only\n").unwrap();
        run_git(&path, &["add", "."]);
        std::fs::write(&file, "a\nb\n").unwrap();
        std::fs::write(dir.path().join("지울 파일.txt"), "edit\n").unwrap();
        let both = ["한글 이름.txt".to_string(), "지울 파일.txt".to_string()];
        assert!(block(git_commit(&path, &both, "msg")).unwrap_err().to_string().contains("한글 이름.txt"));
        assert_eq!(git_out(&path, &["show", ":한글 이름.txt"]), "staged only\n");
        block(git_commit(&path, &both[1..], "msg")).unwrap();
        assert_eq!(git_out(&path, &["show", ":한글 이름.txt"]), "staged only\n");
    }

    #[test]
    fn file_replaced_by_folder_does_not_pull_in_unselected_children() {
        let (dir, path) = sample_repo();
        let target = dir.path().join("지울 파일.txt");
        std::fs::remove_file(&target).unwrap();
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("child.txt"), "c\n").unwrap();
        run_git(&path, &["add", "-A"]);
        assert!(block(git_commit(&path, &["지울 파일.txt".into()], "msg")).is_err());
        assert_eq!(git_out(&path, &["rev-list", "--count", "HEAD"]).trim(), "1");
    }

    #[test]
    fn undoing_registration_keeps_content_staged_by_someone_else() {
        let (dir, path) = sample_repo();
        for name in ["ours.txt", "theirs.txt"] {
            std::fs::write(dir.path().join(name), "x\n").unwrap();
        }
        run_git(&path, &["add", "-N", "ours.txt", "theirs.txt"]);
        run_git(&path, &["add", "theirs.txt"]);
        unregister_new_files(&path, &["ours.txt", "theirs.txt"]).unwrap();
        assert_eq!(git_out(&path, &["status", "--porcelain"]), "A  theirs.txt\n?? ours.txt\n");
    }

    #[test]
    fn sha256_repository_works_before_first_commit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        run_git(path, &["init", "-q", "--object-format=sha256"]);
        std::fs::write(dir.path().join("a.txt"), "1\n").unwrap();
        let entries = block(git_status(path)).unwrap();
        assert_eq!(block(git_line_counts(path, &entries)).unwrap(), (1, 0));
        assert!(block(git_diff_file(path, "a.txt")).unwrap().text.contains("+1"));
    }
}
