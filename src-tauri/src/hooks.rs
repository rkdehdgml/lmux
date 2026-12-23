#![allow(dead_code)] // Task 5에서 연결 시 제거
use std::io;
use std::path::{Path, PathBuf};

/// 세션별 Claude --settings JSON을 생성한다.
/// 훅 명령은 항상 정상 종료(|| true)하고 timeout: 5초.
/// 훅 이벤트. 실제 Claude의 훅 환경에는 이벤트 이름을 담은 변수가 없어서(2.1.332에서 확인)
/// 이벤트마다 이름을 URL에 직접 넣는다.
pub const EVENTS: &[&str] = &[
    START_EVENT,
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PermissionRequest",
    "Stop",
    INTERRUPT_EVENT,
    "SessionEnd",
];

/// 사람이 Esc로 응답을 중단했을 때(Claude 2.1.335부터). 이때 `Stop`은 오지 않는다.
pub const INTERRUPT_EVENT: &str = "Interrupt";

/// `claude` 프로세스가 시작될 때. 그 시점의 로그인 계정을 기록한다.
pub const START_EVENT: &str = "SessionStart";

/// statusLine이 보내는 곳. Claude가 알려 주는 컨텍스트 사용률과 구독 한도가 온다.
pub const STATUS_EVENT: &str = "StatusLine";

/// 본문(stdin)을 그대로 보내고 화면에는 아무것도 내지 않는다(statusLine 출력이 곧 화면 표시이므로).
/// Windows는 셸에 따라 달라지는 문법(`%VAR%`, `||`, `;`)을 쓰지 않는다.
fn command(url_base: &str, event: &str, wsl: bool) -> String {
    if wsl {
        // WSL(bash): Windows의 curl.exe가 안 되면 Linux curl
        format!(
            "curl.exe -s -m 3 -o NUL --data-binary \"@-\" '{url_base}/{event}' 2>/dev/null || curl -s -m 3 -o /dev/null --data-binary \"@-\" '{url_base}/{event}' 2>/dev/null || true"
        )
    } else {
        format!("curl.exe -s -m 3 -o NUL --data-binary \"@-\" \"{url_base}/{event}\"")
    }
}

/// `interrupt`는 이 Claude가 `Interrupt` 훅을 아는지. 모르는 버전에 넣으면 세션을 열 때마다 경고에서 멈춘다.
pub fn settings_json(port: u16, session: &str, token: &str, wsl: bool, interrupt: bool) -> String {
    let url_base = format!("http://127.0.0.1:{port}/event/{session}/{token}");
    let mut hooks = serde_json::Map::new();
    for event in EVENTS.iter().filter(|e| interrupt || **e != INTERRUPT_EVENT) {
        hooks.insert(
            (*event).into(),
            serde_json::json!([{"hooks": [{
                "type": "command",
                "command": command(&url_base, event, wsl),
                "timeout": 5
            }]}]),
        );
    }
    serde_json::json!({
        "hooks": hooks,
        "statusLine": {"type": "command", "command": command(&url_base, STATUS_EVENT, wsl)}
    })
    .to_string()
}

pub fn write(dir: &Path, session: &str, port: u16, token: &str, wsl: bool, interrupt: bool) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{session}.json"));
    let json = settings_json(port, session, token, wsl, interrupt);
    std::fs::write(&path, json)?;
    Ok(path)
}

pub fn remove(dir: &Path, session: &str) {
    let path = dir.join(format!("{session}.json"));
    let _ = std::fs::remove_file(path);
}

pub fn remove_all(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.path().extension().and_then(|e| e.to_str()) == Some("json") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn generated_json_is_valid() {
        let json = settings_json(9000, "sess-1", "tok-abc", false, true);
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
        assert!(parsed["hooks"].is_object());
    }

    #[test]
    fn url_contains_session_and_token_only() {
        let json = settings_json(9000, "sess-XYZ", "tok-123", false, true);
        assert!(json.contains("sess-XYZ"));
        assert!(json.contains("tok-123"));
        // 외부 입력(경로·프롬프트)이 URL에 없음
        assert!(!json.contains("project"));
    }

    #[test]
    fn all_hook_events_present() {
        let json = settings_json(9000, "s", "t", false, true);
        for event in EVENTS {
            assert!(json.contains(event), "missing event: {event}");
        }
        // 파일 충돌 추적(6단계)이 쓰는 이벤트
        assert!(EVENTS.contains(&"PostToolUse"));
    }

    #[test]
    fn an_older_claude_is_not_given_a_hook_it_does_not_know() {
        let json: serde_json::Value = serde_json::from_str(&settings_json(9000, "s", "t", false, false)).unwrap();
        let hooks = json["hooks"].as_object().unwrap();
        assert!(!hooks.contains_key(INTERRUPT_EVENT) && hooks.contains_key("Stop"));
        assert_eq!(hooks.len(), EVENTS.len() - 1);
    }

    /// 실제 Claude의 훅 환경에는 이벤트 이름을 담은 변수가 없다(2.1.332에서 확인).
    /// 그래서 이벤트마다 이름을 URL에 직접 넣어야 한다.
    #[test]
    fn each_hook_posts_to_its_own_event_name() {
        let json = settings_json(9000, "s1", "tok", false, true);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        for event in EVENTS {
            let command = parsed["hooks"][*event][0]["hooks"][0]["command"]
                .as_str()
                .unwrap();
            assert!(
                command.contains(&format!("/event/s1/tok/{event}\"")),
                "{event}: {command}"
            );
            assert!(
                !command.contains('%') && !command.contains("${"),
                "{command}"
            );
        }
    }

    #[test]
    fn windows_commands_do_not_depend_on_the_shell() {
        let json = settings_json(9000, "s", "t", false, true);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        for command in [
            parsed["hooks"]["Stop"][0]["hooks"][0]["command"]
                .as_str()
                .unwrap(),
            parsed["statusLine"]["command"].as_str().unwrap(),
        ] {
            assert!(
                !command.contains("||") && !command.contains(';'),
                "{command}"
            );
            assert!(
                command.contains("-o NUL"),
                "응답을 화면에 내지 않는다: {command}"
            );
            // `@-`는 PowerShell에서 따옴표 없이는 문법 오류라서 따옴표로 감싼다(bash·cmd·PowerShell 5에서 실행해 확인).
            assert!(command.contains("--data-binary \"@-\""), "{command}");
        }
    }

    #[test]
    fn status_line_posts_to_the_status_event() {
        let json = settings_json(9000, "s1", "tok", false, true);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["statusLine"]["type"], "command");
        assert!(
            parsed["statusLine"]["command"]
                .as_str()
                .unwrap()
                .contains("/event/s1/tok/StatusLine\"")
        );
    }

    #[test]
    fn wsl_commands_fall_back_to_linux_curl() {
        let json = settings_json(9000, "s", "t", true, true);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let command = parsed["statusLine"]["command"].as_str().unwrap();
        assert!(
            command.starts_with("curl.exe") && command.contains("|| curl "),
            "{command}"
        );
        assert!(command.contains("/StatusLine"), "{command}");
    }

    #[test]
    fn hook_has_timeout_5() {
        let json = settings_json(9000, "s", "t", false, true);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let hooks = parsed["hooks"]["Stop"][0]["hooks"][0].clone();
        assert_eq!(hooks["timeout"], 5);
    }

    #[test]
    fn wsl_uses_curl_exe_first() {
        let json = settings_json(9000, "s", "t", true, true);
        assert!(json.contains("curl.exe"));
    }

    #[test]
    fn write_creates_file_and_remove_deletes_it() {
        let dir = TempDir::new().unwrap();
        let path = write(dir.path(), "sess-1", 9000, "tok", false, true).unwrap();
        assert!(path.exists());
        remove(dir.path(), "sess-1");
        assert!(!path.exists());
    }

    #[test]
    fn remove_all_deletes_all_json_files() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "sess-1", 9000, "tok1", false, true).unwrap();
        write(dir.path(), "sess-2", 9000, "tok2", false, true).unwrap();
        // 비-json 파일은 그대로여야 함
        std::fs::write(dir.path().join("other.txt"), "x").unwrap();
        remove_all(dir.path());
        assert!(!dir.path().join("sess-1.json").exists());
        assert!(!dir.path().join("sess-2.json").exists());
        assert!(dir.path().join("other.txt").exists());
    }

    #[test]
    fn remove_nonexistent_file_is_noop() {
        let dir = TempDir::new().unwrap();
        // 존재하지 않는 세션 삭제 — 오류 없이 종료
        remove(dir.path(), "no-such-session");
    }

    #[test]
    fn remove_all_on_missing_dir_is_noop() {
        remove_all(Path::new("C:/nonexistent/path/xyz"));
    }
}
