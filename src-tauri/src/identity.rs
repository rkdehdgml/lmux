//! 계정 표시용 정보를 로컬 파일에서 읽는다: 이메일(Claude·Codex)과 Codex 한도.
//! 인증 파일에서는 이메일 한 칸만 꺼내고 토큰 값은 변수에 담지 않는다.
use crate::events::Window;
use crate::rates::RateLimits;
use base64::Engine;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Claude 로그인 이메일. 설정 폴더 안, 또는 폴더 옆의 `.claude.json`(기본 위치)에 있다.
pub fn claude_email(config_dir: &Path) -> Option<String> {
    let mut candidates = vec![config_dir.join(".claude.json")];
    if let Some(parent) = config_dir.parent() {
        candidates.push(parent.join(".claude.json"));
    }
    candidates.iter().find_map(|path| {
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        non_empty(json["oauthAccount"]["emailAddress"].as_str())
    })
}

/// Claude에 로그인돼 있는지. `/logout`은 인증 파일에서 로그인 항목만 지우고 `.claude.json`의 이메일은 남길 수 있다.
/// 인증 파일이 없거나 읽을 수 없으면 판단할 수 없으므로 로그인으로 본다(이메일로만 판단). 토큰 값은 읽지 않는다.
pub fn claude_logged_in(config_dir: &Path) -> bool {
    #[derive(serde::Deserialize)]
    struct Credentials {
        #[serde(rename = "claudeAiOauth")]
        oauth: Option<serde::de::IgnoredAny>,
    }
    let Ok(bytes) = std::fs::read(config_dir.join(".credentials.json")) else { return true };
    serde_json::from_slice::<Credentials>(&bytes).map_or(true, |c| c.oauth.is_some())
}

/// Codex 로그인 이메일. `auth.json`의 `id_token`(JWT) 본문에서 `email`만 읽는다.
pub fn codex_email(codex_dir: &Path) -> Option<String> {
    // 인증 파일에서 id_token 한 칸만 역직렬화한다(다른 토큰은 메모리에 올리지 않는다).
    #[derive(serde::Deserialize)]
    struct Auth {
        tokens: Option<Tokens>,
    }
    #[derive(serde::Deserialize)]
    struct Tokens {
        id_token: Option<String>,
    }
    let auth: Auth = serde_json::from_slice(&std::fs::read(codex_dir.join("auth.json")).ok()?).ok()?;
    let id_token = auth.tokens?.id_token?;
    let payload = id_token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    non_empty(claims["email"].as_str())
        .or_else(|| non_empty(claims["https://api.openai.com/profile"]["email"].as_str()))
}

fn non_empty(s: Option<&str>) -> Option<String> {
    s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// 최근 Codex 세션 기록에서 가장 마지막 `rate_limits`를 읽는다.
/// 창 길이(`window_minutes`)로 5시간/주간을 가린다. Codex는 요금제에 따라 한쪽만 줄 수 있다.
pub fn codex_rate_limits(codex_dir: &Path) -> Option<RateLimits> {
    let mut files = session_files(&codex_dir.join("sessions"));
    files.sort_by_key(|a| std::cmp::Reverse(a.1));
    // 가장 최근 몇 개 파일만 본다. 그보다 오래된 값은 어차피 초기화 시각이 지났다.
    files.iter().take(8).find_map(|(path, _)| limits_in_file(path))
}

fn session_files(root: &Path) -> Vec<(PathBuf, std::time::SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0u8)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() && depth < 3 {
                stack.push((path, depth + 1));
            } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl")
                && let Ok(modified) = meta.modified() {
                out.push((path, modified));
            }
        }
    }
    out
}

/// 파일 끝 512KiB에서 마지막으로 나온 한도 줄을 해석한다.
fn limits_in_file(path: &Path) -> Option<RateLimits> {
    const TAIL: u64 = 512 * 1024;
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    text.lines().rev().filter(|l| l.contains("\"rate_limits\"")).find_map(|line| {
        let json: serde_json::Value = serde_json::from_str(line).ok()?; // 잘린 첫 줄은 건너뛴다
        let limits = json.pointer("/payload/rate_limits")?;
        let mut out = RateLimits {
            updated_ms: json["timestamp"].as_str().and_then(crate::usage::iso_to_unix_ms).unwrap_or(0),
            ..Default::default()
        };
        for key in ["primary", "secondary"] {
            let w = &limits[key];
            let (Some(used), Some(minutes), Some(resets)) =
                (w["used_percent"].as_f64(), w["window_minutes"].as_u64(), w["resets_at"].as_u64())
            else {
                continue;
            };
            let window = Some(Window { used_percentage: used, resets_at: resets });
            if minutes <= 360 {
                out.five_hour = window;
            } else {
                out.seven_day = window;
            }
        }
        (!out.is_empty()).then_some(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, rel: &str, body: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }

    fn jwt(claims: &str) -> String {
        let enc = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
        format!("{}.{}.sig", enc("{\"alg\":\"none\"}"), enc(claims))
    }

    #[test]
    fn claude_email_is_read_next_to_the_config_folder() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join(".claude")).unwrap();
        write(home.path(), ".claude.json", r#"{"oauthAccount":{"emailAddress":"a@b.com"}}"#);
        assert_eq!(claude_email(&home.path().join(".claude")).as_deref(), Some("a@b.com"));
    }

    #[test]
    fn claude_email_is_read_inside_a_custom_config_folder() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), ".claude.json", r#"{"oauthAccount":{"emailAddress":"c@d.com"}}"#);
        assert_eq!(claude_email(dir.path()).as_deref(), Some("c@d.com"));
    }

    #[test]
    fn claude_email_is_none_when_missing_blank_or_broken() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(claude_email(dir.path()), None);
        write(dir.path(), ".claude.json", r#"{"oauthAccount":{"emailAddress":"  "}}"#);
        assert_eq!(claude_email(dir.path()), None);
        write(dir.path(), ".claude.json", "{깨진");
        assert_eq!(claude_email(dir.path()), None);
    }

    #[test]
    fn codex_email_comes_from_the_id_token_payload() {
        let dir = tempfile::tempdir().unwrap();
        let body = format!(r#"{{"tokens":{{"id_token":"{}"}}}}"#, jwt(r#"{"email":"x@y.com"}"#));
        write(dir.path(), "auth.json", &body);
        assert_eq!(codex_email(dir.path()).as_deref(), Some("x@y.com"));
    }

    #[test]
    fn codex_email_is_none_without_a_usable_token() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(codex_email(dir.path()), None);
        write(dir.path(), "auth.json", r#"{"OPENAI_API_KEY":"k","tokens":null}"#);
        assert_eq!(codex_email(dir.path()), None);
        write(dir.path(), "auth.json", r#"{"tokens":{"id_token":"not-a-jwt"}}"#);
        assert_eq!(codex_email(dir.path()), None);
    }

    fn event(ts: &str, rate_limits: &str) -> String {
        format!(r#"{{"timestamp":"{ts}","type":"event_msg","payload":{{"type":"token_count","rate_limits":{rate_limits}}}}}"#)
    }

    #[test]
    fn the_weekly_only_plan_fills_the_seven_day_window() {
        let dir = tempfile::tempdir().unwrap();
        let line = event(
            "2026-12-01T05:00:00.000Z",
            r#"{"primary":{"used_percent":2.0,"window_minutes":10080,"resets_at":1796696796},"secondary":null}"#,
        );
        write(dir.path(), "sessions/2026/12/01/a.jsonl", &format!("{line}\n"));
        let got = codex_rate_limits(dir.path()).unwrap();
        assert!(got.five_hour.is_none());
        assert_eq!(got.seven_day, Some(Window { used_percentage: 2.0, resets_at: 1796696796 }));
        assert!(got.updated_ms > 0);
    }

    #[test]
    fn five_hour_and_weekly_windows_are_told_apart_by_length_and_the_last_event_wins() {
        let dir = tempfile::tempdir().unwrap();
        let old = event("2026-12-01T01:00:00Z", r#"{"primary":{"used_percent":1.0,"window_minutes":300,"resets_at":100},"secondary":null}"#);
        let new = event(
            "2026-12-01T02:00:00Z",
            r#"{"primary":{"used_percent":40.0,"window_minutes":300,"resets_at":200},"secondary":{"used_percent":9.0,"window_minutes":10080,"resets_at":300}}"#,
        );
        write(dir.path(), "sessions/2026/12/01/a.jsonl", &format!("{old}\n{{\"x\":1}}\n{new}\n"));
        let got = codex_rate_limits(dir.path()).unwrap();
        assert_eq!(got.five_hour.unwrap().used_percentage, 40.0);
        assert_eq!(got.seven_day.unwrap().resets_at, 300);
    }

    #[test]
    fn no_sessions_or_no_limit_lines_give_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(codex_rate_limits(dir.path()), None);
        write(dir.path(), "sessions/2026/12/01/a.jsonl", "{\"type\":\"x\"}\n깨진 줄\n");
        assert_eq!(codex_rate_limits(dir.path()), None);
    }
}
