//! Codex는 훅이 없어서, 대화 기록 파일(`~/.codex/sessions/**/rollout-*.jsonl`)에서 대화 ID를 찾는다.
//! 첫 줄(session_meta)에 `id`와 `cwd`가 있다.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// 같은 폴더를 가리키는지 본다. 대소문자·구분자·끝 구분자는 무시한다(Windows 경로).
fn same_dir(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_lowercase();
    norm(a) == norm(b)
}

/// 기록 파일 첫 줄에서 (id, cwd)를 읽는다. 첫 줄이 session_meta가 아니면 None.
fn meta(path: &Path) -> Option<(String, String)> {
    use std::io::{BufRead, BufReader};
    let mut line = String::new();
    BufReader::new(fs::File::open(path).ok()?)
        .read_line(&mut line)
        .ok()?;
    let v: serde_json::Value = serde_json::from_str(&line).ok()?;
    if v.get("type")?.as_str()? != "session_meta" {
        return None;
    }
    let p = v.get("payload")?;
    Some((p.get("id")?.as_str()?.into(), p.get("cwd")?.as_str()?.into()))
}

fn rollouts(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            rollouts(&p, out);
        } else if p
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("rollout-") && n.ends_with(".jsonl"))
        {
            out.push(p);
        }
    }
}

/// `since` 이후에 **만들어진** 이 폴더의 Codex 대화 중, 다른 세션이 쓰지 않는 것이 **정확히 하나**일 때 그 ID.
/// 후보가 둘 이상이면(같은 폴더의 다른 세션이나 바깥 터미널의 Codex) 어느 쪽인지 알 수 없어 None이다.
/// 잘못 잡아 다른 대화를 이어받는 것보다 새 대화로 시작하는 쪽이 안전하다.
/// `taken`은 이미 다른 세션이 쓰는 ID라 제외한다.
pub fn find(codex_home: &Path, cwd: &str, since: SystemTime, taken: &[String]) -> Option<String> {
    let mut files = Vec::new();
    rollouts(&codex_home.join("sessions"), &mut files);
    let mut found = files.into_iter().filter_map(|f| {
        // 수정 시각이 아니라 **생성** 시각으로 본다: 이 세션이 시작한 뒤에 만들어진 대화만 이 세션 것이다.
        // 먼저 시작해 계속 쓰이는 대화(다른 실행·바깥 터미널)는 수정 시각만 새로워 걸러진다.
        let fresh = fs::metadata(&f)
            .and_then(|m| m.created().or_else(|_| m.modified()))
            .is_ok_and(|t| t >= since);
        let (id, dir) = meta(&f).filter(|_| fresh)?;
        (same_dir(&dir, cwd) && !taken.contains(&id)).then_some(id)
    });
    let only = found.next()?;
    found.next().is_none().then_some(only)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn write(home: &Path, name: &str, id: &str, cwd: &str) {
        let dir = home.join("sessions/2026/12/01");
        fs::create_dir_all(&dir).unwrap();
        let first = serde_json::json!({"type":"session_meta","payload":{"id":id,"cwd":cwd}});
        fs::write(dir.join(name), format!("{first}\n{{\"type\":\"x\"}}\n")).unwrap();
    }

    fn ago() -> SystemTime {
        SystemTime::now() - Duration::from_secs(60)
    }

    #[test]
    fn finds_the_conversation_of_this_folder_started_after_launch() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "rollout-2026-12-01T10-00-00-a.jsonl", "a", r"D:\other");
        write(t.path(), "rollout-2026-12-01T10-00-01-b.jsonl", "b", r"D:\dev\lmux");
        assert_eq!(find(t.path(), "d:/dev/lmux/", ago(), &[]).as_deref(), Some("b"));
    }

    #[test]
    fn refuses_to_guess_when_two_conversations_could_belong_to_the_session() {
        // 같은 폴더에서 Codex를 둘 이상 쓰면(다른 세션·바깥 터미널) 어느 쪽 대화인지 알 수 없다.
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "rollout-2026-12-01T10-00-00-a.jsonl", "a", r"D:\dev\lmux");
        write(t.path(), "rollout-2026-12-01T10-00-01-b.jsonl", "b", r"D:\dev\lmux");
        assert_eq!(find(t.path(), r"D:\dev\lmux", ago(), &[]), None);
        // 하나가 이미 다른 세션 것으로 확인되면 나머지 하나로 확정된다.
        assert_eq!(find(t.path(), r"D:\dev\lmux", ago(), &["a".into()]).as_deref(), Some("b"));
    }

    #[test]
    fn skips_conversations_already_taken_by_another_session() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "rollout-2026-12-01T10-00-00-a.jsonl", "a", r"D:\dev\lmux");
        write(t.path(), "rollout-2026-12-01T10-00-01-b.jsonl", "b", r"D:\dev\lmux");
        assert_eq!(find(t.path(), r"D:\dev\lmux", ago(), &["a".into()]).as_deref(), Some("b"));
        assert_eq!(find(t.path(), r"D:\dev\lmux", ago(), &["a".into(), "b".into()]), None);
    }

    #[test]
    fn ignores_an_older_conversation_that_was_only_updated_after_launch() {
        // 같은 폴더에서 먼저 시작해 계속 쓰이는 대화(다른 실행·바깥 터미널)는 이 세션의 대화가 아니다.
        let t = tempfile::tempdir().unwrap();
        let cwd = r"D:\dev\lmux";
        write(t.path(), "rollout-2026-12-01T10-00-00-a.jsonl", "a", cwd);
        std::thread::sleep(Duration::from_millis(80));
        let since = SystemTime::now();
        std::thread::sleep(Duration::from_millis(80));
        let old = t.path().join("sessions/2026/12/01/rollout-2026-12-01T10-00-00-a.jsonl");
        std::io::Write::write_all(&mut fs::OpenOptions::new().append(true).open(old).unwrap(), b"more").unwrap();
        assert_eq!(find(t.path(), cwd, since, &[]), None, "수정은 새롭지만 시작은 이전이다");
        write(t.path(), "rollout-2026-12-01T10-00-05-b.jsonl", "b", cwd);
        assert_eq!(find(t.path(), cwd, since, &[]).as_deref(), Some("b"));
    }

    #[test]
    fn ignores_conversations_not_touched_since_launch() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "rollout-2026-12-01T10-00-00-a.jsonl", "a", r"D:\dev\lmux");
        let later = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(find(t.path(), r"D:\dev\lmux", later, &[]), None);
    }

    #[test]
    fn tolerates_a_missing_folder_and_broken_files() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(find(&t.path().join("none"), "x", ago(), &[]), None);
        let dir = t.path().join("sessions");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("rollout-1.jsonl"), "not json").unwrap();
        fs::write(dir.join("rollout-2.jsonl"), "").unwrap();
        assert_eq!(find(t.path(), "x", ago(), &[]), None);
    }
}
