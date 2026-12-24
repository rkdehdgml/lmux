#![allow(dead_code)]
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenCounts {
    pub input: u64,
    pub output: u64,
    pub cache_creation: u64,
    pub cache_read: u64,
}

#[derive(Default, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowUsage {
    pub today: TokenCounts,
    pub five_hour: TokenCounts,
    pub seven_day: TokenCounts,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// ISO 8601 UTC 타임스탬프("YYYY-MM-DDTHH:MM:SS[.mmm]Z")를 Unix ms로 변환한다.
pub fn iso_to_unix_ms(s: &str) -> Option<u64> {
    // UTC 마커 'Z' 필수
    let s = s.strip_suffix('Z')?;
    let (date, rest) = s.split_once('T')?;

    let mut dp = date.splitn(3, '-');
    let year: u64 = dp.next()?.parse().ok()?;
    let month: u64 = dp.next()?.parse().ok()?;
    let day: u64 = dp.next()?.parse().ok()?;

    let (time_hms, frac) = rest.split_once('.').unwrap_or((rest, ""));
    let mut tp = time_hms.splitn(3, ':');
    let hours: u64 = tp.next()?.parse().ok()?;
    let mins: u64 = tp.next()?.parse().ok()?;
    let secs: u64 = tp.next()?.parse().ok()?;

    // 소수점 이하 → 밀리초 (최대 3자리, 오른쪽 0-패딩, UTF-8 안전 처리)
    let frac_ms: u64 = if frac.is_empty() {
        0
    } else {
        let digits: String = frac
            .chars()
            .take(3)
            .filter(|c| c.is_ascii_digit())
            .collect();
        let s3 = format!("{:0<3}", digits);
        s3.parse().unwrap_or(0)
    };

    if year < 1970 || !(1..=12).contains(&month) || day < 1 {
        return None;
    }

    let days = days_from_epoch(year, month, day);
    let unix_secs = days * 86_400 + hours * 3_600 + mins * 60 + secs;
    Some(unix_secs * 1_000 + frac_ms)
}

fn is_leap(y: u64) -> bool {
    (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400)
}

fn days_from_epoch(year: u64, month: u64, day: u64) -> u64 {
    const MONTH_DAYS: [u64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

    // 1970..year 각 연도의 일수 합산
    let mut days: u64 = (year - 1970) * 365;
    for y in 1970..year {
        if is_leap(y) {
            days += 1;
        }
    }
    // 같은 해 1월 ~ (month-1)월 일수 합산
    for m in 1..month {
        let md = MONTH_DAYS[(m as usize) - 1];
        days += if m == 2 && is_leap(year) { md + 1 } else { md };
    }
    days += day - 1;
    days
}

/// 메시지 id → (시각, 토큰). 같은 응답은 내용 조각마다, 이어 연 대화에서는 다른 파일에도 다시 적힌다.
#[derive(Default)]
struct Messages {
    by_id: HashMap<String, (u64, TokenCounts)>,
    without_id: Vec<(u64, TokenCounts)>,
}

impl Messages {
    fn add(&mut self, id: Option<&str>, at: u64, tokens: TokenCounts) {
        let Some(id) = id else {
            self.without_id.push((at, tokens));
            return;
        };
        let (_, seen) = self
            .by_id
            .entry(id.into())
            .or_insert((at, TokenCounts::default()));
        // 먼저 적힌 줄은 출력 토큰이 덜 찬 값일 수 있어 큰 값을 남긴다.
        seen.input = seen.input.max(tokens.input);
        seen.output = seen.output.max(tokens.output);
        seen.cache_creation = seen.cache_creation.max(tokens.cache_creation);
        seen.cache_read = seen.cache_read.max(tokens.cache_read);
    }
}

impl TokenCounts {
    pub(crate) fn add(&mut self, other: &TokenCounts) {
        self.input += other.input;
        self.output += other.output;
        self.cache_creation += other.cache_creation;
        self.cache_read += other.cache_read;
    }
}

/// 세 시간 창의 시작 타임스탬프(ms)를 반환한다: (today_start, five_h_start, seven_d_start).
fn window_starts(now_ms: u64, utc_offset_min: i64) -> (u64, u64, u64) {
    let offset = utc_offset_min * 60_000;
    let local = now_ms as i64 + offset;
    let start_of_today = (local - local.rem_euclid(86_400_000) - offset).max(0) as u64;
    let five_h_start = now_ms.saturating_sub(5 * 3_600_000);
    let seven_d_start = now_ms.saturating_sub(7 * 24 * 3_600_000);
    (start_of_today, five_h_start, seven_d_start)
}

/// `~/.codex/sessions/YYYY/MM/DD/*.jsonl`에서 Codex 토큰 사용량을 집계한다.
pub fn aggregate_codex_sessions(root: &Path, now_ms: u64, utc_offset_min: i64) -> WindowUsage {
    let sessions_dir = root.join("sessions");
    let (start_of_today, five_h_start, seven_d_start) = window_starts(now_ms, utc_offset_min);

    let mut messages = Messages::default();
    collect_codex(&sessions_dir, seven_d_start, &mut messages);

    let mut result = WindowUsage::default();
    for (at, tokens) in messages.by_id.values().chain(&messages.without_id) {
        if *at >= seven_d_start {
            result.seven_day.add(tokens);
        }
        if *at >= five_h_start {
            result.five_hour.add(tokens);
        }
        if *at >= start_of_today {
            result.today.add(tokens);
        }
    }
    result
}

/// `sessions/YYYY/MM/DD/*.jsonl` 디렉토리 구조를 순회한다.
fn collect_codex(sessions_dir: &Path, since: u64, messages: &mut Messages) {
    let Ok(year_entries) = std::fs::read_dir(sessions_dir) else {
        return;
    };
    for year_entry in year_entries.flatten() {
        let Ok(ft) = year_entry.file_type() else {
            continue;
        };
        if !ft.is_dir() {
            continue;
        }
        let Ok(month_entries) = std::fs::read_dir(year_entry.path()) else {
            continue;
        };
        for month_entry in month_entries.flatten() {
            let Ok(ft) = month_entry.file_type() else {
                continue;
            };
            if !ft.is_dir() {
                continue;
            }
            let Ok(day_entries) = std::fs::read_dir(month_entry.path()) else {
                continue;
            };
            for day_entry in day_entries.flatten() {
                let Ok(ft) = day_entry.file_type() else {
                    continue;
                };
                if !ft.is_dir() {
                    continue;
                }
                let Ok(file_entries) = std::fs::read_dir(day_entry.path()) else {
                    continue;
                };
                for file_entry in file_entries.flatten() {
                    let path = file_entry.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                        continue;
                    }
                    let stale = file_entry
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .is_some_and(|t| (t.as_millis() as u64) < since);
                    if !stale {
                        read_new(&path, codex_record, messages);
                    }
                }
            }
        }
    }
}

fn codex_record(line: &str) -> Option<Record> {
    if !line.contains("\"token_usage_record\"") {
        return None;
    }
    let obj = serde_json::from_str::<serde_json::Value>(line).ok()?;
    if obj.get("type")?.as_str()? != "token_usage_record" {
        return None;
    }
    let at = iso_to_unix_ms(obj.get("timestamp")?.as_str()?)?;
    let usage = obj.pointer("/payload/usage")?;
    let count = |key: &str| usage.get(key).and_then(|v| v.as_u64()).unwrap_or(0);
    let id = obj.pointer("/payload/response_id").and_then(|v| v.as_str());
    Some((
        id.map(str::to_string),
        at,
        TokenCounts {
            input: count("input_tokens"),
            output: count("output_tokens"),
            cache_creation: count("cache_write_input_tokens"),
            cache_read: count("cached_input_tokens"),
        },
    ))
}

/// `projects` 아래 폴더 깊이 한도. 대화 로그는 `<프로젝트>/<세션>/subagents/`까지 있다.
const MAX_DEPTH: u8 = 6;

/// root/.claude 폴더의 대화 로그(하위 에이전트 포함)를 시간 창별로 합산한다.
/// "오늘"은 `utc_offset_min`만큼 떨어진 현지 자정부터다.
pub fn aggregate_folder(root: &Path, now_ms: u64, utc_offset_min: i64) -> WindowUsage {
    aggregate_folders(&[root.to_path_buf()], now_ms, utc_offset_min, &mut std::collections::HashSet::new())
}

/// 한 계정의 여러 설정 폴더(기본·세션 프로필)를 메시지 id로 겹치지 않게 합산한다.
/// 계정을 바꿔 이은 대화는 기록이 폴더 사이에 복사되므로, `claimed`(앞 계정이 이미 센 id)는 세지 않고 이번에 센 id를 더한다.
pub fn aggregate_folders(
    roots: &[std::path::PathBuf],
    now_ms: u64,
    utc_offset_min: i64,
    claimed: &mut std::collections::HashSet<String>,
) -> WindowUsage {
    let (start_of_today, five_h_start, seven_d_start) = window_starts(now_ms, utc_offset_min);

    let mut messages = Messages::default();
    for root in roots {
        collect(&root.join("projects"), seven_d_start, &mut messages, 0);
    }
    messages.by_id.retain(|id, _| !claimed.contains(id));
    claimed.extend(messages.by_id.keys().cloned());

    let mut result = WindowUsage::default();
    for (at, tokens) in messages.by_id.values().chain(&messages.without_id) {
        if *at >= seven_d_start {
            result.seven_day.add(tokens);
        }
        if *at >= five_h_start {
            result.five_hour.add(tokens);
        }
        if *at >= start_of_today {
            result.today.add(tokens);
        }
    }
    result
}

/// `since` 이전에 마지막으로 쓴 파일에는 그 뒤의 기록이 없으므로 읽지 않는다.
fn collect(dir: &Path, since: u64, messages: &mut Messages, depth: u8) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        // 연결(junction·symlink)은 폴더로 보지 않아 순환하지 않는다.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            if depth < MAX_DEPTH {
                collect(&path, since, messages, depth + 1);
            }
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .is_some_and(|t| (t.as_millis() as u64) < since);
        if !stale {
            read_new(&path, claude_record, messages);
        }
    }
}

fn claude_record(line: &str) -> Option<Record> {
    // 대부분의 줄(도구 결과)은 크므로 JSON으로 풀기 전에 거른다.
    if !line.contains("\"assistant\"") {
        return None;
    }
    let obj = serde_json::from_str::<serde_json::Value>(line).ok()?;
    if obj.get("type")?.as_str()? != "assistant" {
        return None;
    }
    let at = iso_to_unix_ms(obj.get("timestamp")?.as_str()?)?;
    let usage = obj.pointer("/message/usage").or_else(|| obj.get("usage"))?;
    let count = |key: &str| usage.get(key).and_then(|v| v.as_u64()).unwrap_or(0);
    Some((
        obj.pointer("/message/id").and_then(|v| v.as_str()).map(str::to_string),
        at,
        TokenCounts {
            input: count("input_tokens"),
            output: count("output_tokens"),
            cache_creation: count("cache_creation_input_tokens"),
            cache_read: count("cache_read_input_tokens"),
        },
    ))
}

/// 메시지 id, 시각, 토큰
type Record = (Option<String>, u64, TokenCounts);

/// 파일 하나에서 지금까지 읽은 것. 기록은 뒤에 덧붙기만 하므로 다음에는 `offset`부터 읽는다.
#[derive(Default)]
struct Read {
    offset: u64,
    modified: Option<SystemTime>,
    messages: Messages,
}

/// 30초마다 7일치 기록(수백 MB)을 처음부터 다시 읽지 않게 한다.
static READS: LazyLock<Mutex<HashMap<PathBuf, Read>>> = LazyLock::new(Mutex::default);
/// 넘으면 비우고 다시 읽는다(지워진 파일의 자리가 쌓이지 않게).
const MAX_READS: usize = 5000;

fn read_new(path: &Path, parse: fn(&str) -> Option<Record>, out: &mut Messages) {
    let reads = || READS.lock().unwrap_or_else(|e| e.into_inner());
    // 읽는 동안 잠그지 않도록 꺼내 온다. 동시에 읽는 쪽은 처음부터 읽을 뿐 결과는 같다.
    let mut read = reads().remove(path).unwrap_or_default();
    read_from(path, &mut read, parse, out);
    for (id, (at, tokens)) in &read.messages.by_id {
        out.add(Some(id), *at, tokens.clone());
    }
    out.without_id.extend(read.messages.without_id.iter().cloned());
    let mut all = reads();
    if all.len() >= MAX_READS {
        all.clear();
    }
    all.insert(path.to_path_buf(), read);
}

/// 새로 늘어난 줄만 읽는다. 아직 줄이 끝나지 않은 마지막 글은 이번 합계(`out`)에만 넣고 다음에 다시 읽는다.
fn read_from(path: &Path, read: &mut Read, parse: fn(&str) -> Option<Record>, out: &mut Messages) {
    use std::io::{BufRead, BufReader, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return;
    };
    let Ok(meta) = file.metadata() else {
        return;
    };
    let modified = meta.modified().ok();
    if meta.len() == read.offset && modified == read.modified {
        return;
    }
    // 줄었거나, 길이는 같은데 고쳐졌으면 새 파일이다.
    if meta.len() <= read.offset {
        *read = Read::default();
    }
    read.modified = modified;
    if file.seek(SeekFrom::Start(read.offset)).is_err() {
        return;
    }
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut line = Vec::new();
    loop {
        line.clear();
        // 끊긴 네트워크 경로의 오류는 반복되므로 멈춘다.
        let Ok(n) = reader.read_until(b'\n', &mut line) else {
            return;
        };
        if n == 0 {
            return;
        }
        let record = std::str::from_utf8(&line).ok().and_then(parse);
        let whole = line.ends_with(b"\n");
        if whole {
            read.offset += n as u64;
        }
        if let Some((id, at, tokens)) = record {
            let to = if whole { &mut read.messages } else { &mut *out };
            to.add(id.as_deref(), at, tokens);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_what_was_added_and_starts_over_when_rewritten() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let proj = dir.path().join("projects").join("p");
        std::fs::create_dir_all(&proj).unwrap();
        let path = proj.join("s.jsonl");
        let line = |id: &str, input: u32| format!(r#"{{"type":"assistant","timestamp":"2026-11-28T00:30:00.000Z","message":{{"id":"{id}","usage":{{"input_tokens":{input},"output_tokens":0}}}}}}"#);
        let total = || aggregate_folder(dir.path(), 1_795_824_000_000 + 3_600_000, 0).today.input;
        let append = |text: &str| write!(std::fs::OpenOptions::new().append(true).open(&path).unwrap(), "{text}").unwrap();
        std::fs::write(&path, format!("{}\n", line("a", 1))).unwrap();
        assert_eq!((total(), total()), (1, 1));
        let half = line("b", 10);
        append(&half[..20]);
        assert_eq!(total(), 1, "쓰는 중인 줄은 아직 세지 않는다");
        append(&half[20..]);
        assert_eq!((total(), total()), (11, 11), "줄바꿈 전이어도 한 번만 센다");
        append(&format!("\n{}\n", line("c", 100)));
        assert_eq!(total(), 111);
        // 이미 읽은 앞부분은 다시 읽지 않는다.
        let seen = READS.lock().unwrap().get(&path).unwrap().offset;
        assert_eq!(seen, std::fs::metadata(&path).unwrap().len());
        std::fs::write(&path, format!("{}\n", line("d", 5))).unwrap();
        assert_eq!(total(), 5, "새로 쓴 파일은 처음부터 읽는다");
    }

    // iso_to_unix_ms 테스트
    #[test]
    fn parses_known_timestamp() {
        // 2026-11-28 00:00:00 UTC = 1_795_824_000_000 ms
        let ms = iso_to_unix_ms("2026-11-28T00:00:00.000Z").unwrap();
        assert_eq!(ms, 1_795_824_000_000);
    }

    #[test]
    fn parses_without_millis() {
        let ms = iso_to_unix_ms("2026-11-28T00:00:00Z").unwrap();
        assert_eq!(ms, 1_795_824_000_000);
    }

    #[test]
    fn returns_none_for_invalid() {
        assert!(iso_to_unix_ms("not-a-date").is_none());
    }

    #[test]
    fn returns_none_without_z_suffix() {
        assert!(iso_to_unix_ms("2026-11-28T00:00:00").is_none());
        assert!(iso_to_unix_ms("2026-11-28T00:00:00.000").is_none());
    }

    // aggregate_folder 테스트
    #[test]
    fn aggregates_today_tokens() {
        let dir = tempfile::tempdir().unwrap();
        // now_ms = 2026-11-28 01:00:00 UTC
        let now = 1_795_824_000_000u64 + 3_600_000;
        let ts_today = "2026-11-28T00:30:00.000Z";
        let line = format!(
            r#"{{"type":"assistant","timestamp":"{ts_today}","message":{{"usage":{{"input_tokens":100,"cache_creation_input_tokens":50,"cache_read_input_tokens":200,"output_tokens":10}}}}}}"#
        );
        let proj = dir.path().join("projects").join("test-proj");
        std::fs::create_dir_all(&proj).unwrap();
        let mut f = std::fs::File::create(proj.join("session.jsonl")).unwrap();
        use std::io::Write;
        writeln!(f, "{line}").unwrap();
        let usage = aggregate_folder(dir.path(), now, 0);
        assert_eq!(usage.today.input, 100);
        assert_eq!(usage.today.cache_creation, 50);
        assert_eq!(usage.today.cache_read, 200);
    }

    #[test]
    fn excludes_old_entries_from_five_hour() {
        let dir = tempfile::tempdir().unwrap();
        let now = 1_795_824_000_000u64 + 3_600_000; // 01:00
        // 6시간 전 항목 — 5h 창 밖 (2026-11-27T19:00:00Z)
        let ts_old = "2026-11-27T19:00:00.000Z";
        let line = format!(
            r#"{{"type":"assistant","timestamp":"{ts_old}","message":{{"usage":{{"input_tokens":999}}}}}}"#
        );
        let proj = dir.path().join("projects").join("old-proj");
        std::fs::create_dir_all(&proj).unwrap();
        let mut f = std::fs::File::create(proj.join("session.jsonl")).unwrap();
        use std::io::Write;
        writeln!(f, "{line}").unwrap();
        let usage = aggregate_folder(dir.path(), now, 0);
        assert_eq!(usage.five_hour.input, 0);
    }

    #[test]
    fn skips_non_assistant_entries() {
        let dir = tempfile::tempdir().unwrap();
        let now = 1_795_824_000_000u64 + 3_600_000;
        let ts = "2026-11-28T00:30:00.000Z";
        let line = format!(
            r#"{{"type":"user","timestamp":"{ts}","message":{{"usage":{{"input_tokens":999}}}}}}"#
        );
        let proj = dir.path().join("projects").join("user-proj");
        std::fs::create_dir_all(&proj).unwrap();
        let mut f = std::fs::File::create(proj.join("session.jsonl")).unwrap();
        use std::io::Write;
        writeln!(f, "{line}").unwrap();
        let usage = aggregate_folder(dir.path(), now, 0);
        assert_eq!(usage.today.input, 0);
    }

    /// 2026-11-28 01:00:00 UTC
    const NOW: u64 = 1_795_824_000_000 + 3_600_000;

    fn entry(id: &str, ts: &str, input: u64, output: u64) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{ts}","message":{{"id":"{id}","usage":{{"input_tokens":{input},"output_tokens":{output}}}}}}}"#
        )
    }

    fn write_log(root: &Path, relative: &str, lines: &[String]) -> std::path::PathBuf {
        let path = root.join("projects").join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }

    #[test]
    fn counts_a_message_once_however_often_it_is_logged() {
        let dir = tempfile::tempdir().unwrap();
        let ts = "2026-11-28T00:30:00.000Z";
        // 응답 하나가 내용 조각마다 한 줄씩 적히고, 이어 연 대화는 다른 파일에 다시 적는다.
        write_log(
            dir.path(),
            "p/a.jsonl",
            &[
                entry("m1", ts, 100, 1),
                entry("m1", ts, 100, 10),
                entry("m2", ts, 5, 2),
            ],
        );
        write_log(dir.path(), "p/b.jsonl", &[entry("m1", ts, 100, 10)]);
        let usage = aggregate_folder(dir.path(), NOW, 0);
        assert_eq!((usage.five_hour.input, usage.five_hour.output), (105, 12));
    }

    #[test]
    fn includes_subagent_logs_in_nested_folders() {
        let dir = tempfile::tempdir().unwrap();
        let ts = "2026-11-28T00:30:00.000Z";
        write_log(
            dir.path(),
            "p/session/subagents/agent.jsonl",
            &[entry("s1", ts, 7, 3)],
        );
        assert_eq!(aggregate_folder(dir.path(), NOW, 0).today.input, 7);
    }

    #[test]
    fn does_not_read_files_untouched_for_more_than_a_week() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_log(
            dir.path(),
            "p/old.jsonl",
            &[entry("o1", "2026-11-28T00:30:00.000Z", 9, 9)],
        );
        let eight_days_before = UNIX_EPOCH + std::time::Duration::from_millis(NOW - 8 * 86_400_000);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(eight_days_before)
            .unwrap();
        assert_eq!(aggregate_folder(dir.path(), NOW, 0).seven_day.input, 0);
    }

    #[test]
    fn today_starts_at_local_midnight() {
        let dir = tempfile::tempdir().unwrap();
        write_log(
            dir.path(),
            "p/a.jsonl",
            &[
                // 한국 시간 11-27 23:00 (어제)
                entry("y", "2026-11-27T14:00:00.000Z", 1000, 0),
                // 한국 시간 11-28 01:00 (오늘)
                entry("t", "2026-11-27T16:00:00.000Z", 1, 0),
            ],
        );
        assert_eq!(aggregate_folder(dir.path(), NOW, 540).today.input, 1);
        assert_eq!(aggregate_folder(dir.path(), NOW, 0).today.input, 0);
    }

    // aggregate_codex_sessions 테스트
    #[test]
    fn codex_sessions_dir_missing_returns_empty() {
        let dir = tempfile::tempdir().unwrap();
        let usage = aggregate_codex_sessions(dir.path(), NOW, 0);
        assert_eq!(usage.today.input, 0);
        assert_eq!(usage.five_hour.input, 0);
        assert_eq!(usage.seven_day.input, 0);
    }

    fn codex_line(response_id: &str, ts: &str, input: u64, output: u64) -> String {
        format!(
            r#"{{"type":"token_usage_record","timestamp":"{ts}","payload":{{"response_id":"{response_id}","usage":{{"input_tokens":{input},"output_tokens":{output},"cache_write_input_tokens":0,"cached_input_tokens":0}}}}}}"#
        )
    }

    fn write_codex_log(root: &Path, year: &str, month: &str, day: &str, name: &str, lines: &[String]) {
        let dir = root.join("sessions").join(year).join(month).join(day);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name), lines.join("\n") + "\n").unwrap();
    }

    #[test]
    fn codex_sessions_aggregates_tokens() {
        let dir = tempfile::tempdir().unwrap();
        let ts = "2026-11-28T00:30:00.000Z";
        write_codex_log(
            dir.path(),
            "2026",
            "11",
            "28",
            "session.jsonl",
            &[codex_line("r1", ts, 200, 50)],
        );
        let usage = aggregate_codex_sessions(dir.path(), NOW, 0);
        assert_eq!(usage.today.input, 200);
        assert_eq!(usage.today.output, 50);
        assert_eq!(usage.five_hour.input, 200);
        assert_eq!(usage.seven_day.input, 200);
    }

    #[test]
    fn codex_sessions_deduplicates_by_response_id() {
        let dir = tempfile::tempdir().unwrap();
        let ts = "2026-11-28T00:30:00.000Z";
        // 같은 response_id가 두 줄에 중복 기록된 경우 한 번만 집계
        write_codex_log(
            dir.path(),
            "2026",
            "11",
            "28",
            "session.jsonl",
            &[
                codex_line("r1", ts, 100, 10),
                codex_line("r1", ts, 100, 10),
            ],
        );
        let usage = aggregate_codex_sessions(dir.path(), NOW, 0);
        assert_eq!(usage.today.input, 100);
    }
}
