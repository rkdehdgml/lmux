//! 한 파일의 비교. 화면이 좌우로 나눠 그릴 수 있게 되도록 파일 전체를 담은 통합 diff를 만든다.
use crate::changes::count_unified_diff;

const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;
/// 통째로 보여 줄 때의 앞뒤 줄 수. 어떤 소스 파일보다 크게 잡는다.
const WHOLE_FILE: usize = 1_000_000;

#[derive(Debug, Default, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub text: String,
    /// 이진 파일이라 줄로 비교할 수 없다.
    pub binary: bool,
    /// 너무 커서 바뀐 곳 둘레만 담았다. 그래도 크면 `text`가 비어 있다(잘라서 보이면 지운 것처럼 읽힌다).
    pub partial: bool,
    /// 줄 끝 문자(CRLF·LF)만 달라 비교에서 뺀 줄이 있다.
    pub eol_changed: bool,
}

/// CP949(EUC-KR) 글. Windows가 아니면 바꾸지 못한 글자는 대체 문자로 둔다.
fn decode_cp949(bytes: &[u8]) -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Globalization::MultiByteToWideChar;
        if let Ok(len) = i32::try_from(bytes.len()) {
            // 결과의 글자 수는 입력 바이트 수를 넘지 않는다.
            let mut wide = vec![0u16; bytes.len()];
            // SAFETY: 두 버퍼의 길이를 그대로 넘기고, 호출하는 동안 살아 있다.
            let n = unsafe { MultiByteToWideChar(949, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), len) };
            if n > 0 {
                return String::from_utf16_lossy(&wide[..n as usize]);
            }
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// UTF-8이 아닌 줄만 CP949로 읽는다. 인코딩을 바꾼 파일은 한 비교에 두 가지가 섞이므로 줄마다 본다.
/// "창"처럼 CP949 두 바이트가 우연히 UTF-8 글자(â)로도 읽히는 줄은, 한글(세 바이트)이 없으면 CP949로 본다.
pub fn decode(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let lines = bytes.split(|&b| b == b'\n').map(|line| match std::str::from_utf8(line) {
        Ok(text) if text.is_ascii() || text.chars().any(|c| c >= '\u{800}') => text.to_string(),
        _ => decode_cp949(line),
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// `run(앞뒤 줄 수, 줄 끝 문자를 무시할지)`로 비교를 얻는다.
pub fn file_diff(run: impl Fn(usize, bool) -> anyhow::Result<Vec<u8>>) -> anyhow::Result<FileDiff> {
    let plain = String::from_utf8_lossy(&run(3, false)?).into_owned();
    let has_hunk = plain.lines().any(|l| l.starts_with("@@ "));
    if !has_hunk && ["Binary files ", "Cannot display: "].iter().any(|m| plain.contains(m)) {
        return Ok(FileDiff { binary: true, ..Default::default() });
    }
    let mut out = run(WHOLE_FILE, true)?;
    let eol_changed = count_unified_diff(&plain) != count_unified_diff(&String::from_utf8_lossy(&out));
    let partial = out.len() > MAX_DIFF_BYTES;
    if partial {
        out = run(3, true)?;
        if out.len() > MAX_DIFF_BYTES {
            out.clear();
        }
    }
    Ok(FileDiff { text: decode(&out), binary: false, partial, eol_changed })
}

/// 버전 관리에 없는 새 파일: 모든 줄을 더한 것으로 만든다.
pub fn new_file_diff(path: &std::path::Path) -> anyhow::Result<FileDiff> {
    use std::io::Read;
    let failed = |e: std::io::Error| anyhow::anyhow!("파일을 읽지 못했어요: {e}");
    let meta = std::fs::symlink_metadata(path).map_err(failed)?;
    if meta.is_dir() {
        return Err(anyhow::anyhow!("새 폴더예요. SVN에 추가하면 안의 파일을 하나씩 볼 수 있어요."));
    }
    if !meta.is_file() {
        return Err(anyhow::anyhow!("보통 파일이 아니라 내용을 보여 주지 않아요."));
    }
    let mut bytes = vec![];
    let file = std::fs::File::open(path).map_err(failed)?;
    file.take(MAX_DIFF_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(failed)?;
    if bytes.contains(&0) {
        return Ok(FileDiff { binary: true, ..Default::default() });
    }
    if bytes.len() > MAX_DIFF_BYTES {
        return Ok(FileDiff { partial: true, ..Default::default() });
    }
    let content = decode(&bytes);
    if content.is_empty() {
        return Ok(FileDiff::default());
    }
    let lines: Vec<&str> = content.strip_suffix('\n').unwrap_or(&content).split('\n').collect();
    let text = format!("@@ -0,0 +1,{} @@\n+{}\n", lines.len(), lines.join("\n+"));
    Ok(FileDiff { text, ..Default::default() })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::changes::{command, git_diff_file, svn_commit, svn_diff_file, svn_revert, svn_status, svn_target};
    use std::path::Path;

    type SvnStatus = (char, String);

    /// "가"를 CP949로 쓴 바이트.
    const GA: &[u8] = &[0xb0, 0xa1];

    fn block<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Runtime::new().unwrap().block_on(f)
    }

    fn run(program: &str, args: &[&str], at: &Path) {
        let out = command(program).args(args).current_dir(at).output().unwrap();
        assert!(out.status.success(), "{program} {args:?}: {}", decode(&out.stderr));
    }

    /// `files`가 커밋된 임시 저장소.
    fn repo(files: &[(&str, &[u8])]) -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        for args in [&["init", "-q"][..], &["config", "user.email", "t@t.com"], &["config", "user.name", "T"], &["config", "core.autocrlf", "false"]] {
            run("git", args, dir.path());
        }
        for (name, body) in files {
            std::fs::write(dir.path().join(name), body).unwrap();
        }
        run("git", &["add", "."], dir.path());
        run("git", &["commit", "-q", "-m", "x"], dir.path());
        let path = dir.path().to_str().unwrap().to_string();
        (dir, path)
    }

    #[test]
    fn a_line_that_reads_both_ways_is_taken_as_cp949_only_among_cp949_lines() {
        let chang: &[u8] = &[0xc3, 0xa2]; // CP949 "창", UTF-8 "â"
        assert_eq!(decode(&[GA, b"\n", chang, "\n한글".as_bytes()].concat()), "가\n창\n한글");
        assert_eq!(decode(chang), "â");
    }

    #[test]
    fn whole_file_is_shown_and_korean_reads_in_both_encodings() {
        let old: Vec<u8> = (1..=40).flat_map(|n| [format!("{n} ").as_bytes(), GA, b"\n"].concat()).collect();
        let (dir, path) = repo(&[("A.java", &old)]);
        let mut same = old.clone();
        same.extend_from_slice("끝(UTF-8)\n".as_bytes());
        std::fs::write(dir.path().join("A.java"), same).unwrap();
        let diff = block(git_diff_file(&path, "A.java")).unwrap();
        assert!(diff.text.contains("\n 1 가\n") && diff.text.contains("\n 40 가\n+끝(UTF-8)\n"), "{}", diff.text);
        assert!(!diff.binary && !diff.partial && !diff.eol_changed);
    }

    #[test]
    fn binary_files_and_line_ending_changes_are_told_apart() {
        let (dir, path) = repo(&[("a.txt", b"a\nb\n")]);
        std::fs::write(dir.path().join("x.bin"), [0u8, 1, 2]).unwrap();
        assert!(block(git_diff_file(&path, "x.bin")).unwrap().binary);
        std::fs::write(dir.path().join("a.txt"), "a\r\nc\r\n").unwrap();
        let diff = block(git_diff_file(&path, "a.txt")).unwrap();
        assert!(diff.eol_changed);
        assert_eq!(count_unified_diff(&diff.text), (1, 1), "줄 끝만 다른 줄은 세지 않는다: {}", diff.text);
    }

    #[test]
    fn a_huge_file_shows_only_around_the_change() {
        let old = format!("{}\n", "x".repeat(99)).repeat(30_000);
        let (dir, path) = repo(&[("big.txt", old.as_bytes())]);
        std::fs::write(dir.path().join("big.txt"), old + "끝\n").unwrap();
        let diff = block(git_diff_file(&path, "big.txt")).unwrap();
        assert!(diff.partial && diff.text.contains("+끝") && diff.text.len() < 2_000);
        std::fs::write(dir.path().join("big.txt"), "y".repeat(3_000_000)).unwrap();
        let whole = block(git_diff_file(&path, "big.txt")).unwrap();
        assert!(whole.partial && whole.text.is_empty(), "잘라서 보이지 않는다");
        assert_eq!(new_file_diff(&dir.path().join("big.txt")).unwrap(), whole);
    }

    /// svn 명령줄 도구가 없는 PC(CI 포함)에서는 SVN 시험을 건너뛴다.
    fn no_svn() -> bool {
        let missing = ["svn", "svnadmin"].iter().any(|p| command(p).arg("--version").output().is_err());
        if missing {
            eprintln!("svn이 없어 건너뜀");
        }
        missing
    }

    /// 임시 SVN 저장소에서만 돌린다.
    #[test]
    fn svn_covers_changed_new_and_odd_names() {
        if no_svn() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        run("svnadmin", &["create", "repo"], dir.path());
        let url = format!("file:///{}", dir.path().join("repo").to_str().unwrap().replace('\\', "/"));
        run("svn", &["checkout", "-q", &url, "wc"], dir.path());
        let wc = dir.path().join("wc");
        let root = wc.to_str().unwrap();
        let old: String = (1..=30).map(|n| format!("{n}\r\n")).collect();
        let names = ["가 나.java", "a@b.java"];
        for name in names {
            std::fs::write(wc.join(name), &old).unwrap();
            run("svn", &["add", "-q", "--", &svn_target(name)], &wc);
        }
        run("svn", &["commit", "-q", "-m", "x"], &wc);
        for name in names {
            std::fs::write(wc.join(name), old.replace("15\r\n", "열다섯\r\n")).unwrap();
            let diff = block(svn_diff_file(root, name)).unwrap();
            assert!(diff.text.contains("\n 1\r\n") && diff.text.contains("\n 30\r\n"), "파일 전체: {}", diff.text);
            assert!(diff.text.contains("-15\r\n+열다섯\r\n") && !diff.eol_changed);
        }
        std::fs::write(wc.join("새 파일.jsp"), [GA, b"\nb"].concat()).unwrap();
        assert_eq!(block(svn_diff_file(root, "새 파일.jsp")).unwrap().text, "@@ -0,0 +1,2 @@\n+가\n+b\n");
        std::fs::create_dir(wc.join("새 폴더")).unwrap();
        assert!(block(svn_diff_file(root, "새 폴더")).unwrap_err().to_string().contains("새 폴더"));
        let mut listed: Vec<String> = block(svn_status(root)).unwrap().into_iter().map(|e| e.rel_path).collect();
        listed.sort();
        assert_eq!(listed, ["a@b.java", "가 나.java", "새 파일.jsp", "새 폴더"]);
        run("svn", &["add", "-q", "새 폴더"], &wc);
        assert!(block(svn_diff_file(root, "새 폴더")).unwrap_err().to_string().contains("폴더"));
        block(svn_revert(root, &["가 나.java".into()], &["새 폴더".into()])).unwrap();
        block(svn_commit(root, &["a@b.java".into()], "한글 메시지")).unwrap();
        let left: Vec<SvnStatus> = block(svn_status(root)).unwrap().into_iter().map(|e| (e.status, e.rel_path)).collect();
        assert!(left.iter().all(|(status, _)| *status == '?'), "{left:?}");
    }

    #[test]
    fn a_deleted_svn_folder_is_not_shown_as_one_file() {
        if no_svn() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        run("svnadmin", &["create", "repo"], dir.path());
        let url = format!("file:///{}", dir.path().join("repo").to_str().unwrap().replace('\\', "/"));
        run("svn", &["checkout", "-q", &url, "wc"], dir.path());
        let wc = dir.path().join("wc");
        std::fs::create_dir(wc.join("d")).unwrap();
        std::fs::write(wc.join("d/a.txt"), "a\n").unwrap();
        std::fs::write(wc.join("d/b.txt"), "b\n").unwrap();
        run("svn", &["add", "-q", "d"], &wc);
        run("svn", &["commit", "-q", "-m", "x"], &wc);
        run("svn", &["update", "-q"], &wc);
        run("svn", &["delete", "-q", "d"], &wc);
        let root = wc.to_str().unwrap();
        assert!(block(svn_diff_file(root, "d")).unwrap_err().to_string().contains("폴더"));
        assert!(block(svn_diff_file(root, "d/a.txt")).unwrap().text.contains("-a"));
    }

    /// 폴더를 고르더라도 고르지 않은(숨긴) 파일은 커밋하거나 되돌리지 않는다.
    #[test]
    fn svn_folders_never_pull_in_files_that_were_not_picked() {
        if no_svn() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        run("svnadmin", &["create", "repo"], dir.path());
        let url = format!("file:///{}", dir.path().join("repo").to_str().unwrap().replace('\\', "/"));
        run("svn", &["checkout", "-q", &url, "wc"], dir.path());
        let wc = dir.path().join("wc");
        let root = wc.to_str().unwrap();
        let status = || {
            let mut all: Vec<SvnStatus> = block(svn_status(root)).unwrap().into_iter().map(|e| (e.status, e.rel_path)).collect();
            all.sort();
            all
        };
        let is = |want: &[(char, &str)]| assert_eq!(status(), want.iter().map(|(s, p)| (*s, p.to_string())).collect::<Vec<_>>());
        std::fs::create_dir(wc.join("d")).unwrap();
        for f in ["d/a.txt", "d/b.txt", "top.txt"] {
            std::fs::write(wc.join(f), "1\n").unwrap();
        }
        run("svn", &["add", "-q", "d", "top.txt"], &wc);
        // 새 폴더와 파일 하나만: 나머지는 남는다. 메시지가 파일 이름과 같아도 된다.
        block(svn_commit(root, &["d".into(), "d\\a.txt".into()], "top.txt")).unwrap();
        is(&[('A', "d\\b.txt"), ('A', "top.txt")]);
        block(svn_commit(root, &["d\\b.txt".into(), "top.txt".into()], "x")).unwrap();
        run("svn", &["update", "-q"], &wc);
        // 최상위 폴더의 속성만: 안에서 고친 파일은 그대로다.
        run("svn", &["propset", "-q", "svn:ignore", "*.log", "."], &wc);
        std::fs::write(wc.join("top.txt"), "2\n").unwrap();
        is(&[('M', "."), ('M', "top.txt")]);
        block(svn_commit(root, &[".".into()], "props")).unwrap();
        is(&[('M', "top.txt")]);
        run("svn", &["update", "-q"], &wc);
        run("svn", &["propset", "-q", "svn:ignore", "*.tmp", "."], &wc);
        block(svn_revert(root, &[".".into()], &[])).unwrap();
        is(&[('M', "top.txt")]);
        // 지운 폴더와 새 폴더는 안까지 되돌린다.
        run("svn", &["delete", "-q", "d"], &wc);
        std::fs::create_dir(wc.join("n")).unwrap();
        std::fs::write(wc.join("n/n.txt"), "n\n").unwrap();
        run("svn", &["add", "-q", "n"], &wc);
        block(svn_revert(root, &["top.txt".into()], &["d".into(), "n".into()])).unwrap();
        is(&[('?', "n")]);
        assert!(wc.join("d/a.txt").exists() && wc.join("n/n.txt").exists());
        run("svn", &["delete", "-q", "d"], &wc);
        block(svn_commit(root, &["d".into()], "del")).unwrap();
        is(&[('?', "n")]);
    }
}
