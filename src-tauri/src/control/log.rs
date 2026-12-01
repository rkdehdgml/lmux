//! 보낸 지시의 기록 `control.log`. 누가 어느 세션에 무엇을 보냈는지 나중에 볼 수 있게 한다.

use std::path::Path;

pub const FILE: &str = "control.log";
/// 크기가 이 값(1MiB)을 넘으면 `control.log.1`로 넘기고 새로 시작한다.
pub const MAX_BYTES: u64 = 1024 * 1024;
/// 지시는 앞 200자만 남긴다.
pub const MAX_TEXT_CHARS: usize = 200;

pub struct LogEntry<'a> {
    /// 1970-01-01부터의 초(UTC).
    pub time_secs: u64,
    pub caller: Option<&'a str>,
    pub target: &'a str,
    pub text: &'a str,
    /// 알고 있으면 대상 Codex 버전.
    pub version: Option<&'a str>,
}

/// `2023-11-14T22:13:20Z` 형식(UTC).
pub fn format_time(secs: u64) -> String {
    // 날짜 계산은 Howard Hinnant의 civil_from_days 알고리즘이다.
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// 기록 한 줄(개행 없음). 지시의 줄바꿈은 `⏎`로 바꾸고 앞 200자만 쓴다.
pub fn line(entry: &LogEntry) -> String {
    let text: String = entry
        .text
        .replace("\r\n", "⏎")
        .replace('\n', "⏎")
        .chars()
        .take(MAX_TEXT_CHARS)
        .collect();
    let version = entry.version.map(|v| format!(" (codex {v})")).unwrap_or_default();
    format!(
        "{} {} -> {}{version}: {text}",
        format_time(entry.time_secs),
        entry.caller.unwrap_or("?"),
        entry.target
    )
}

/// 한 줄을 덧붙인다. 파일이 `MAX_BYTES`를 넘었으면 먼저 회전한다. 실패해도 지시 전송을 막지 않는다.
pub fn append(dir: &Path, entry: &LogEntry) {
    use std::io::Write;
    let file = dir.join(FILE);
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&file, dir.join(format!("{FILE}.1")));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
        let _ = writeln!(f, "{}", line(entry));
    }
}

/// 화면 글자에서 `OpenAI Codex (v0.172.0)` 같은 배너의 버전을 찾는다.
pub fn codex_version(screen: &str) -> Option<String> {
    let rest = screen.split("OpenAI Codex (v").nth(1)?;
    let version = rest.split(')').next()?;
    (!version.is_empty() && version.len() < 32).then(|| version.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(std::path::PathBuf);
    impl Temp {
        fn new(name: &str) -> Temp {
            let dir = std::env::temp_dir().join(format!("lmux-log-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn entry<'a>(text: &'a str) -> LogEntry<'a> {
        LogEntry { time_secs: 1_700_000_000, caller: Some("s1"), target: "s2", text, version: Some("0.172.0") }
    }

    #[test]
    fn formats_utc_time() {
        assert_eq!(format_time(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_time(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_time(951_782_400), "2000-02-29T00:00:00Z", "윤일");
    }

    #[test]
    fn line_truncates_text_to_200_chars_and_flattens_newlines() {
        let long = "가".repeat(300);
        let l = line(&entry(&long));
        assert!(l.contains(&"가".repeat(200)) && !l.contains(&"가".repeat(201)), "{l}");
        let l = line(&entry("첫 줄\n둘째 줄"));
        assert!(l.contains("첫 줄⏎둘째 줄") && !l.contains('\n'), "{l}");
        assert!(l.starts_with("2023-11-14T22:13:20Z s1 -> s2"), "{l}");
        assert!(l.contains("codex 0.172.0"), "{l}");
        let none = LogEntry { caller: None, version: None, ..entry("x") };
        let l = line(&none);
        assert!(l.contains("? -> s2") && !l.contains("codex"), "{l}");
    }

    #[test]
    fn append_writes_lines_and_rotates_at_1mib() {
        let t = Temp::new("rot");
        append(&t.0, &entry("one"));
        append(&t.0, &entry("two"));
        let body = std::fs::read_to_string(t.0.join(FILE)).unwrap();
        assert_eq!(body.lines().count(), 2);
        // 한도를 넘긴 파일 → 이전 내용은 .1로, 새 파일은 한 줄.
        std::fs::write(t.0.join(FILE), vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        append(&t.0, &entry("after"));
        let rotated = std::fs::metadata(t.0.join("control.log.1")).unwrap().len();
        assert_eq!(rotated, MAX_BYTES + 1);
        let fresh = std::fs::read_to_string(t.0.join(FILE)).unwrap();
        assert_eq!(fresh.lines().count(), 1);
        assert!(fresh.contains("after"));
    }

    #[test]
    fn append_to_a_missing_folder_does_not_panic() {
        append(Path::new("C:\\no\\such\\folder\\xyz"), &entry("x"));
    }

    #[test]
    fn finds_the_codex_version_in_the_banner() {
        assert_eq!(codex_version(">_ OpenAI Codex (v0.172.0)\n  ~\\work").as_deref(), Some("0.172.0"));
        assert_eq!(codex_version("아무 화면"), None);
    }
}
