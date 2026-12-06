//! Codex는 훅이 없어서, 대화 기록 파일(`~/.codex/sessions/**/rollout-*.jsonl`)에서 대화 ID를 찾는다.
//! 첫 줄(session_meta)에 `id`와 `cwd`가 있다.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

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

/// 이 대화의 기록 파일. Codex는 대화를 열 때 잠금만 만들고 **첫 지시를 받은 뒤에야** 기록을 남긴다.
/// 기록이 없는 ID는 `codex resume`이 "No saved session"으로 실패하므로 이어받기 전에 이것으로 확인한다.
pub fn rollout_path(codex_home: &Path, id: &str) -> Option<PathBuf> {
    if !is_thread_id(id) {
        return None;
    }
    let mut files = Vec::new();
    rollouts(&codex_home.join("sessions"), &mut files);
    let tail = format!("-{id}.jsonl");
    files.into_iter().find(|f| f.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(&tail)))
}

/// 이 대화의 컨텍스트 사용량: 기록 파일 끝쪽의 마지막 `token_count`에서 (직전 호출의 전체 토큰, 모델 컨텍스트 창).
/// 마지막 호출의 토큰이 지금 컨텍스트에 들어 있는 양이다(누적 합계가 아니다). 기록이 없거나 아직 호출 전이면 None.
pub fn context_of(codex_home: &Path, id: &str) -> Option<crate::events::Context> {
    use std::io::{Read, Seek, SeekFrom};
    if !is_thread_id(id) {
        return None;
    }
    let file = rollout_path(codex_home, id)?;
    let mut f = fs::File::open(file).ok()?;
    let len = f.metadata().ok()?.len();
    // token_count는 호출마다 쌓이므로 끝 512KB 안에 마지막 것이 있다(줄이 잘린 첫 줄은 읽히지 않아 건너뛴다).
    f.seek(SeekFrom::Start(len.saturating_sub(512 * 1024))).ok()?;
    // 바이트로 읽는다: 시작점이나 끝이 한글 등 문자 중간에서 잘려도 읽기가 실패하지 않게(깨진 줄은 JSON이 아니라 건너뛴다).
    let mut bytes = Vec::new();
    f.take(512 * 1024).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    text.lines().rev().filter(|l| l.contains("\"token_count\"")).find_map(|line| {
        let v: serde_json::Value = serde_json::from_str(line).ok()?;
        let info = v.pointer("/payload/info")?;
        let used = info.pointer("/last_token_usage/total_tokens")?.as_u64()?;
        let size = info.get("model_context_window")?.as_u64().filter(|s| *s > 0)?;
        Some(crate::events::Context { used: used.min(size), size, estimated: false })
    })
}
/// 여러 `.codex` 폴더(같은 배포판의 사용자 여럿) 중 이 대화의 기록이 있는 곳에서 컨텍스트를 읽는다.
pub fn context_in(homes: &[std::path::PathBuf], id: &str) -> Option<crate::events::Context> {
    homes.iter().find_map(|h| context_of(h, id))
}
/// Codex 시작과 그 대화의 잠금 파일이 만들어진 시각이 이만큼 가까우면 같은 시작으로 본다.
const BEFORE: Duration = Duration::from_secs(2);
const AFTER: Duration = Duration::from_secs(15);

/// 대화 ID 모양(UUID)인지. 잠금 파일 이름에서 ID를 꺼낼 때 엉뚱한 파일을 거른다.
pub fn is_thread_id(s: &str) -> bool {
    s.len() == 36 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Codex는 대화를 열 때(첫 지시 전에) `thread-writer-locks/<대화 ID>.lock`을 만든다.
/// 다른 세션이 쓰지 않는 대화 ID와 만든 시각. 폴더가 없으면(옛 Codex) None.
/// 폴더를 읽다 실패하거나 항목 하나라도 읽지 못하면 후보가 빠졌을 수 있어 빈 목록(저장 보류)을 돌려준다.
pub fn lock_threads(codex_home: &Path, taken: &[String]) -> Option<Vec<(String, SystemTime)>> {
    let entries = match fs::read_dir(codex_home.join("thread-writer-locks")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return Some(Vec::new()),
    };
    let mut out = Vec::new();
    for e in entries {
        let Ok(e) = e else { return Some(Vec::new()) };
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(".lock").filter(|id| is_thread_id(id)) else { continue };
        let Ok(created) = e.metadata().and_then(|m| m.created().or_else(|_| m.modified())) else {
            return Some(Vec::new());
        };
        out.push((id.to_string(), created));
    }
    Some(only_new(out, taken))
}

/// 다른 세션이 쓰지 않는 것만 남긴다. 시작 시각 근처인지는 `pick`이 본다(오래된 잠금 파일은 폴더에 남는다).
fn only_new(locks: Vec<(String, SystemTime)>, taken: &[String]) -> Vec<(String, SystemTime)> {
    locks.into_iter().filter(|(id, _)| !taken.iter().any(|t| t == id)).collect()
}

/// WSL 세션: `parse_probe`로 읽은 pane 아래 Codex 시작 시각들과 잠금 파일들에서 이 세션의 대화를 고른다.
/// 고른 대화는 기록 파일이 있을 때(`saved`, `parse_saved`)만 돌려준다: 첫 지시 전에는 아직 이어받을 수 없다.
pub fn pick_wsl(
    starts: &[SystemTime],
    locks: Vec<(String, SystemTime)>,
    taken: &[String],
    now: SystemTime,
    saved: &[String],
) -> Option<String> {
    pick(&only_new(locks, taken), starts, now).filter(|id| saved.contains(id))
}

/// `parse_probe`와 같은 출력에서 기록 파일이 있는 대화 ID(`R <ID>` 줄).
pub fn parse_saved(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| l.strip_prefix("R "))
        .map(str::trim)
        .filter(|id| is_thread_id(id))
        .map(String::from)
        .collect()
}

/// 이 세션 아래에서 Codex가 시작한 시각들 근처에 만들어진 대화가 **정확히 하나**일 때 그 ID.
/// 같은 때에 다른 Codex(다른 세션·바깥 터미널)가 만든 대화가 섞이면 어느 쪽인지 알 수 없어 None이다.
/// 잘못 잡아 다른 대화를 이어받는 것보다 새 대화로 시작하는 쪽이 안전하다.
/// (다시 시작한 대화는 이미 ID가 있어 후보가 아니므로, 같은 때 되살아난 다른 세션과는 섞이지 않는다.)
pub fn pick(candidates: &[(String, SystemTime)], starts: &[SystemTime], now: SystemTime) -> Option<String> {
    // 같은 때 시작한 다른 Codex의 잠금이 아직 안 생겼을 수 있어, 시작 뒤 `AFTER`가 지나 후보가 모두 보일 때까지 기다린다.
    if starts.iter().any(|&s| now < s + AFTER) {
        return None;
    }
    let near = |created: SystemTime, start: SystemTime| created + BEFORE >= start && created <= start + AFTER;
    let mut mine = candidates.iter().filter(|(_, c)| starts.iter().any(|&s| near(*c, s)));
    let only = mine.next()?;
    mine.next().is_none().then(|| only.0.clone())
}

/// WSL 안에서 Codex를 찾는 셸 스크립트의 출력을 읽는다. `P <시작 ms>`는 이 pane 아래 Codex 프로세스,
/// `L <대화 ID> <만든 ms>`는 잠금 파일이다.
pub fn parse_probe(out: &str) -> (Vec<SystemTime>, Vec<(String, SystemTime)>) {
    let at = |ms: &str| ms.parse::<u64>().ok().map(|ms| SystemTime::UNIX_EPOCH + Duration::from_millis(ms));
    let (mut starts, mut locks) = (Vec::new(), Vec::new());
    for line in out.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["P", ms] => starts.extend(at(ms)),
            ["L", id, ms] if is_thread_id(id) => locks.extend(at(ms).map(|t| (id.to_string(), t))),
            _ => {}
        }
    }
    (starts, locks)
}

/// 이 세션(셸 프로세스 `root`) 아래에서 시작한 Codex의 시작 시각들(Windows).
#[cfg(windows)]
pub fn codex_starts(root: u32) -> Vec<SystemTime> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut parent = std::collections::HashMap::new();
    let mut codex = Vec::new();
    // SAFETY: 프로세스 목록 스냅샷을 읽고 바로 닫는다.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap as isize == -1 {
            return Vec::new();
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            parent.insert(e.th32ProcessID, e.th32ParentProcessID);
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..len]).eq_ignore_ascii_case("codex.exe") {
                codex.push(e.th32ProcessID);
            }
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    let under = |pid: u32| {
        let mut at = pid;
        for _ in 0..64 {
            if at == root {
                return true;
            }
            match parent.get(&at) {
                Some(&p) if p != at && p != 0 => at = p,
                _ => return false,
            }
        }
        false
    };
    codex
        .into_iter()
        .filter(|&pid| under(pid))
        .filter_map(|pid| {
            // SAFETY: 읽기 전용 핸들로 프로세스 시간만 읽고 닫는다.
            unsafe {
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if h.is_null() {
                    return None;
                }
                let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
                let (mut created, mut x, mut y, mut z) = (zero, zero, zero, zero);
                let ok = GetProcessTimes(h, &mut created, &mut x, &mut y, &mut z);
                CloseHandle(h);
                let ticks = ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64;
                // FILETIME은 1601년부터 100ns 단위, UNIX 시각은 1970년부터.
                (ok != 0 && ticks > 116_444_736_000_000_000)
                    .then(|| SystemTime::UNIX_EPOCH + Duration::from_nanos((ticks - 116_444_736_000_000_000) * 100))
            }
        })
        .collect()
}

/// Windows 세션의 Codex 대화 ID. 잠금 폴더가 없는 옛 Codex만 기록 파일로 추정한다.
#[cfg(windows)]
pub fn locate(codex_home: &Path, cwd: &str, since: SystemTime, taken: &[String], root: Option<u32>) -> Option<String> {
    // 판정 시각은 잠금 목록을 읽기 전에 잡는다: 그 시각 전에 생긴 잠금은 모두 목록에 있다.
    let now = SystemTime::now();
    match lock_threads(codex_home, taken) {
        Some(candidates) if candidates.is_empty() => None,
        // 기록 파일은 첫 지시 뒤에야 생긴다. 그 전의 ID를 저장하면 다시 열 때 `codex resume`이 실패한다.
        Some(candidates) => pick(&candidates, &codex_starts(root?), now).filter(|id| rollout_path(codex_home, id).is_some()),
        None => find(codex_home, cwd, since, taken),
    }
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

    const A: &str = "01a23961-e313-7713-9911-8e56f7bc39ed";
    const B: &str = "01a23a31-226e-7693-9046-3a109bb71ad7";

    fn lock(home: &Path, id: &str) {
        let dir = home.join("thread-writer-locks");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{id}.lock")), "").unwrap();
    }

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn lock_threads_lists_untaken_thread_locks_only() {
        let t = tempfile::tempdir().unwrap();
        assert!(lock_threads(t.path(), &[]).is_none(), "잠금 폴더가 없으면 옛 방식으로");
        lock(t.path(), A);
        lock(t.path(), B);
        fs::write(t.path().join("thread-writer-locks/.coordination.lock"), "").unwrap();
        fs::write(t.path().join("thread-writer-locks/not-an-id.lock"), "").unwrap();
        let ids = |taken: &[String]| {
            let mut v: Vec<String> = lock_threads(t.path(), taken).unwrap().into_iter().map(|(id, _)| id).collect();
            v.sort();
            v
        };
        assert_eq!(ids(&[]), [A, B]);
        assert_eq!(ids(&[A.into()]), [B]);
    }

    #[test]
    fn lock_threads_holds_back_when_the_folder_cannot_be_read() {
        // 폴더 자리에 파일이 있으면 "없음"이 아니라 "읽지 못함"이다: 옛 방식으로 넘어가지 않고 빈 목록(저장 보류).
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("thread-writer-locks"), "x").unwrap();
        assert_eq!(lock_threads(t.path(), &[]), Some(Vec::new()));
    }

    #[test]
    fn pick_takes_the_one_conversation_created_right_after_this_sessions_codex_started() {
        let cands = vec![(A.to_string(), at(1000)), (B.to_string(), at(1500))];
        let later = at(5000);
        assert_eq!(pick(&cands, &[at(998)], later).as_deref(), Some(A));
        assert_eq!(pick(&cands, &[at(1498)], later).as_deref(), Some(B));
        // 같은 시각에 되살아난 다른 세션의 대화는 이미 ID가 있어 후보가 아니다: 후보가 하나뿐이면 그것이다.
        assert_eq!(pick(&cands[..1], &[at(1000), at(1001)], later).as_deref(), Some(A));
    }

    #[test]
    fn pick_waits_until_every_lock_created_near_the_start_can_be_seen() {
        let cands = vec![(A.to_string(), at(1000))];
        // 시작 직후에는 같은 때 시작한 다른 Codex의 잠금이 아직 없을 수 있어 정하지 않는다.
        assert_eq!(pick(&cands, &[at(999)], at(1005)), None);
        assert_eq!(pick(&cands, &[at(999)], at(1013)), None);
        assert_eq!(pick(&cands, &[at(999)], at(1014)).as_deref(), Some(A));
    }

    #[test]
    fn pick_refuses_when_codex_started_elsewhere_at_the_same_time() {
        let later = at(5000);
        // 바깥 터미널의 Codex가 같은 때 시작해 후보가 둘이면 어느 쪽이 이 세션 것인지 알 수 없다.
        let cands = vec![(A.to_string(), at(1000)), (B.to_string(), at(1003))];
        assert_eq!(pick(&cands, &[at(1000)], later), None);
        // 이 세션의 Codex가 아직 없거나, 너무 이르거나 늦은 후보도 고르지 않는다.
        assert_eq!(pick(&cands, &[], later), None);
        assert_eq!(pick(&cands[..1], &[at(900)], later), None, "시작 후 한참 뒤 만든 대화는 다른 것");
        assert_eq!(pick(&cands[..1], &[at(1010)], later), None, "시작보다 먼저 있던 대화는 다른 것");
        assert_eq!(pick(&[], &[at(1000)], later), None);
    }

    #[test]
    fn pick_wsl_ignores_taken_locks() {
        let locks = vec![(A.to_string(), at(1000)), (B.to_string(), at(1001))];
        let later = at(5000);
        let saved = [A.to_string(), B.to_string()];
        assert_eq!(pick_wsl(&[at(999)], locks.clone(), &[A.into()], later, &saved).as_deref(), Some(B));
        assert_eq!(pick_wsl(&[at(999)], locks, &[], later, &saved), None, "둘 다 가까우면 모호");
    }

    #[test]
    fn pick_wsl_waits_until_the_conversation_has_a_rollout() {
        // 첫 지시 전에는 기록 파일이 없어 `codex resume`이 실패한다: 저장하지 않고 다음 확인을 기다린다.
        let locks = vec![(A.to_string(), at(1000))];
        let later = at(5000);
        assert_eq!(pick_wsl(&[at(999)], locks.clone(), &[], later, &[]), None);
        assert_eq!(pick_wsl(&[at(999)], locks, &[], later, &[A.to_string()]).as_deref(), Some(A));
    }

    #[test]
    fn parse_saved_reads_only_thread_ids_marked_with_r() {
        let out = format!("P 1000000\nL {A} 1001000\nR {A}\nR not-an-id\nR\nL {B} 5\n");
        assert_eq!(parse_saved(&out), [A]);
    }

    #[test]
    fn parse_probe_reads_process_starts_and_locks() {
        let out = format!("P 1000000\nL {A} 1001000\nL .coordination 5\nL not-an-id 7\nnoise\nP x\nL {B} 1002500\n");
        let (starts, locks) = parse_probe(&out);
        assert_eq!(starts, [SystemTime::UNIX_EPOCH + Duration::from_millis(1_000_000)]);
        assert_eq!(locks.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), [A, B]);
        assert_eq!(locks[1].1, SystemTime::UNIX_EPOCH + Duration::from_millis(1_002_500));
        let later = SystemTime::UNIX_EPOCH + Duration::from_secs(5000);
        assert_eq!(pick(&locks, &starts, later), None, "A는 1초 뒤, B는 2.5초 뒤: 둘 다 가까워 모호");
        assert_eq!(pick(&locks[..1], &starts, later).as_deref(), Some(A));
    }
    /// 실제 Codex가 떠 있는 PC에서: 이 세션들 아래의 codex 프로세스와 그 대화 잠금이 이어져야 한다.
    #[cfg(windows)]
    #[test]
    #[ignore = "실제 Codex 세션이 열려 있어야 한다"]
    fn real_codex_processes_are_found_under_their_shell() {
        let me = std::process::id();
        let root = std::env::var("LMUX_TEST_ROOT_PID").ok().and_then(|v| v.parse().ok()).unwrap_or(me);
        let starts = codex_starts(root);
        println!("root {root}: codex starts {starts:?}");
        assert!(!starts.is_empty(), "이 셸 아래의 codex.exe를 찾지 못했다");
        let home = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap()).join(".codex");
        let since = starts[0] - Duration::from_secs(3); // 옛 Codex 방식에만 쓰인다
        let taken: Vec<String> = std::env::var("LMUX_TEST_TAKEN").unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(String::from).collect();
        println!("locate -> {:?}", locate(&home, "", since, &taken, Some(root)));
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
    #[test]
    fn context_comes_from_the_last_token_count() {
        let dir = tempfile::tempdir().unwrap();
        let id = "0198a1b2-1111-2222-3333-444455556666";
        let day = dir.path().join("sessions/2026/12/03");
        fs::create_dir_all(&day).unwrap();
        let line = |n: u64| format!(r#"{{"type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"total_tokens":999999}},"last_token_usage":{{"total_tokens":{n}}},"model_context_window":475000}}}}}}"#);
        fs::write(day.join(format!("rollout-2026-12-03T00-00-00-{id}.jsonl")), format!("{}\n{}\n{{\"type\":\"x\"}}\n", line(100), line(25029))).unwrap();
        let ctx = context_of(dir.path(), id).unwrap();
        assert_eq!((ctx.used, ctx.size, ctx.estimated), (25029, 475000, false));
        assert!(context_of(dir.path(), "0198a1b2-1111-2222-3333-000000000000").is_none());
        assert!(context_of(dir.path(), "../x").is_none());
        // 끝이 한글 중간에서 잘린 기록도 읽는다(앞 줄의 값이 남는다).
        let path = day.join(format!("rollout-2026-12-03T00-00-00-{id}.jsonl"));
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend_from_slice(&"가나다".as_bytes()[..4]);
        fs::write(&path, bytes).unwrap();
        assert_eq!(context_of(dir.path(), id).unwrap().used, 25029);
    }
    #[test]
    fn context_is_found_in_whichever_home_holds_the_rollout() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let id = "0198a1b2-1111-2222-3333-444455556666";
        let day = b.path().join("sessions/2026/12/03");
        fs::create_dir_all(&day).unwrap();
        let line = r#"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"total_tokens":50},"model_context_window":100}}}"#;
        fs::write(day.join(format!("rollout-2026-12-03T00-00-00-{id}.jsonl")), format!("{line}\n")).unwrap();
        let homes = [a.path().to_path_buf(), b.path().to_path_buf()];
        assert_eq!(context_in(&homes, id).unwrap().used, 50);
        assert!(context_in(&homes[..1], id).is_none());
        assert!(context_in(&[], id).is_none());
    }
    #[test]
    fn a_conversation_without_a_rollout_cannot_be_resumed() {
        let dir = tempfile::tempdir().unwrap();
        let id = "0198a1b2-1111-2222-3333-444455556666";
        assert!(rollout_path(dir.path(), id).is_none());
        let day = dir.path().join("sessions/2026/12/03");
        fs::create_dir_all(&day).unwrap();
        fs::write(day.join(format!("rollout-2026-12-03T00-00-00-{id}.jsonl")), "{}\n").unwrap();
        assert!(rollout_path(dir.path(), id).is_some());
        assert!(rollout_path(dir.path(), "bad").is_none());
    }
}
