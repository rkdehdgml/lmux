#![allow(dead_code)] // Task 5에서 hook_server/workspace에 연결 시 제거
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq)]
pub enum Hook {
    Prompt,
    ToolUse,
    Permission { request: String },
    Stop,
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Context {
    pub used: u64,
    pub size: u64,
    pub estimated: bool,
}

/// 구독 한도 창 하나. `resets_at`은 초기화 시각(Unix epoch 초).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub used_percentage: f64,
    pub resets_at: u64,
}

/// statusLine이 알려 주는 값. 없는 항목은 `None`이다.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub context: Option<Context>,
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Live {
    Working,
    Waiting { request: String },
    Done,
}

#[derive(Deserialize)]
struct HookBody {
    hook_event_name: Option<String>,
    tool_use_id: Option<String>,
    tool_name: Option<String>,
}

pub fn parse(event: &str, body: &[u8]) -> Result<Hook, String> {
    match event {
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" => match event {
            "UserPromptSubmit" => Ok(Hook::Prompt),
            _ => Ok(Hook::ToolUse),
        },
        "PermissionRequest" => {
            let b: HookBody =
                serde_json::from_slice(body).map_err(|e| format!("parse error: {e}"))?;
            let request = b
                .tool_use_id
                // tool_use_id가 없으면 도구 이름만으로는 다음 같은 이름 요청과 구분되지 않아 시각을 붙인다.
                .unwrap_or_else(|| {
                    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
                    format!("{}#{nanos}", b.tool_name.as_deref().unwrap_or("unknown"))
                });
            Ok(Hook::Permission { request })
        }
        // 중단도 응답이 끝난 것이다. `Stop`이 오지 않아 이것이 없으면 "작업 중"에 묶인다.
        "Stop" | crate::hooks::INTERRUPT_EVENT => Ok(Hook::Stop),
        "SessionEnd" | "SubagentStop" => Ok(Hook::End),
        other => Err(format!("unknown event: {other}")),
    }
}

/// 훅 body의 Claude 대화 ID(`session_id`). 다시 시작할 때 `--resume`에 쓴다.
pub fn conversation_id(body: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let id = v.get("session_id")?.as_str()?;
    (!id.is_empty()).then(|| id.to_string())
}

/// PostToolUse 이벤트 body에서 수정된 파일 경로를 추출한다.
/// Write/Edit/MultiEdit/NotebookEdit 도구만 처리하고, 나머지는 빈 Vec을 반환한다.
pub fn extract_files(hook: &str, body: &[u8]) -> Vec<String> {
    if hook != "PostToolUse" {
        return vec![];
    }
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(body) else {
        return vec![];
    };
    let tool_name = val.get("tool_name").and_then(|v| v.as_str()).unwrap_or("");
    let input = &val["tool_input"];
    match tool_name {
        "Write" | "Edit" | "NotebookEdit" => {
            if let Some(path) = input.get("file_path").and_then(|v| v.as_str()) {
                vec![path.to_string()]
            } else {
                vec![]
            }
        }
        "MultiEdit" => input["edits"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| e.get("path").and_then(|v| v.as_str()))
            .map(|s| s.to_string())
            .collect(),
        _ => vec![],
    }
}

/// `SessionStart` 훅이 새 프로세스의 시작(처음 또는 이어받기)인지. `/clear`·압축은 같은 프로세스다.
pub fn is_process_start(body: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(body)
        .is_ok_and(|v| matches!(v["source"].as_str(), Some("startup" | "resume")))
}

/// statusLine 본문에서 컨텍스트 사용량과 구독 한도를 읽는다.
/// 첫 응답 전에는 값이 비어 있고, 한도는 구독(Pro·Max 등)에서만 오며 창마다 따로 빠질 수 있다.
pub fn parse_status(body: &[u8]) -> Option<Status> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let window = |name: &str| {
        let w = v.pointer(&format!("/rate_limits/{name}"))?;
        Some(Window {
            used_percentage: w.get("used_percentage")?.as_f64()?.clamp(0.0, 100.0),
            resets_at: w.get("resets_at")?.as_f64()? as u64,
        })
    };
    let context = (|| {
        let cw = v.get("context_window")?;
        let size = cw.get("context_window_size")?.as_u64().filter(|s| *s > 0)?;
        let count = |usage: &serde_json::Value, key: &str| usage.get(key).and_then(|x| x.as_u64());
        let used = match cw.get("current_usage").filter(|u| u.is_object()) {
            Some(u) => {
                count(u, "input_tokens").unwrap_or(0)
                    + count(u, "cache_creation_input_tokens").unwrap_or(0)
                    + count(u, "cache_read_input_tokens").unwrap_or(0)
            }
            None => {
                let pct = cw.get("used_percentage")?.as_f64()?.clamp(0.0, 100.0);
                (size as f64 * pct / 100.0).round() as u64
            }
        };
        Some(Context {
            used,
            size,
            estimated: false,
        })
    })();
    Some(Status {
        context,
        five_hour: window("five_hour"),
        seven_day: window("seven_day"),
    })
}

pub fn next(_now: Option<Live>, hook: Hook) -> Option<Live> {
    match hook {
        Hook::End => None,
        Hook::Prompt | Hook::ToolUse => Some(Live::Working),
        Hook::Permission { request } => Some(Live::Waiting { request }),
        Hook::Stop => Some(Live::Done),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- parse() ---

    #[test]
    fn reads_the_claude_conversation_id_from_a_hook_body() {
        let body = br#"{"hook_event_name":"UserPromptSubmit","session_id":"0a1b-22"}"#;
        assert_eq!(conversation_id(body).as_deref(), Some("0a1b-22"));
        assert_eq!(conversation_id(br#"{"hook_event_name":"Stop"}"#), None);
        assert_eq!(conversation_id(br#"{"session_id":""}"#), None);
        assert_eq!(conversation_id(br#"{"session_id":7}"#), None);
        assert_eq!(conversation_id(b"not json"), None);
    }

    #[test]
    fn parses_user_prompt_submit() {
        let body = br#"{"hook_event_name":"UserPromptSubmit","session_id":"x"}"#;
        assert_eq!(parse("UserPromptSubmit", body).unwrap(), Hook::Prompt);
    }

    #[test]
    fn parses_pre_tool_use_as_tool_use() {
        let body = br#"{"hook_event_name":"PreToolUse","tool_use_id":"tu_1","tool_name":"Bash"}"#;
        assert_eq!(parse("PreToolUse", body).unwrap(), Hook::ToolUse);
    }

    #[test]
    fn parses_post_tool_use_as_tool_use() {
        let body = br#"{"hook_event_name":"PostToolUse","tool_use_id":"tu_1"}"#;
        assert_eq!(parse("PostToolUse", body).unwrap(), Hook::ToolUse);
    }

    #[test]
    fn parses_permission_request_uses_tool_use_id() {
        let body =
            br#"{"hook_event_name":"PermissionRequest","tool_use_id":"tu_42","tool_name":"Bash"}"#;
        assert_eq!(
            parse("PermissionRequest", body).unwrap(),
            Hook::Permission {
                request: "tu_42".to_string()
            }
        );
    }

    #[test]
    fn parses_permission_request_falls_back_to_unique_tool_name() {
        let body = br#"{"hook_event_name":"PermissionRequest","tool_name":"Read"}"#;
        let Hook::Permission { request: a } = parse("PermissionRequest", body).unwrap() else { panic!() };
        std::thread::sleep(std::time::Duration::from_millis(1));
        let Hook::Permission { request: b } = parse("PermissionRequest", body).unwrap() else { panic!() };
        assert!(a.starts_with("Read#"), "{a}");
        assert_ne!(a, b, "같은 이름의 다음 요청과 구분돼야 한다");
    }

    #[test]
    fn parses_permission_request_unknown_when_no_id() {
        let body = br#"{"hook_event_name":"PermissionRequest"}"#;
        let Hook::Permission { request } = parse("PermissionRequest", body).unwrap() else { panic!() };
        assert!(request.starts_with("unknown#"), "{request}");
    }

    #[test]
    fn parses_stop() {
        let body = br#"{"hook_event_name":"Stop"}"#;
        assert_eq!(parse("Stop", body).unwrap(), Hook::Stop);
    }

    #[test]
    fn an_interrupted_turn_ends_as_done() {
        let hook = parse("Interrupt", br#"{"hook_event_name":"Interrupt","reason":"stop"}"#).unwrap();
        assert_eq!(next(Some(Live::Working), hook), Some(Live::Done));
    }

    #[test]
    fn parses_session_end_as_end() {
        let body = br#"{"hook_event_name":"SessionEnd"}"#;
        assert_eq!(parse("SessionEnd", body).unwrap(), Hook::End);
    }

    #[test]
    fn parses_subagent_stop_as_end() {
        let body = br#"{"hook_event_name":"SubagentStop"}"#;
        assert_eq!(parse("SubagentStop", body).unwrap(), Hook::End);
    }

    #[test]
    fn rejects_unknown_event() {
        let body = br#"{}"#;
        assert!(parse("Unknown", body).is_err());
    }

    #[test]
    fn rejects_broken_json_for_permission() {
        assert!(parse("PermissionRequest", b"not-json").is_err());
    }

    // --- next() ---

    #[test]
    fn prompt_moves_to_working() {
        assert_eq!(next(None, Hook::Prompt), Some(Live::Working));
    }

    #[test]
    fn tool_use_moves_to_working() {
        assert_eq!(
            next(Some(Live::Working), Hook::ToolUse),
            Some(Live::Working)
        );
    }

    #[test]
    fn permission_moves_to_waiting() {
        assert_eq!(
            next(
                Some(Live::Working),
                Hook::Permission {
                    request: "tu_1".to_string()
                }
            ),
            Some(Live::Waiting {
                request: "tu_1".to_string()
            })
        );
    }

    #[test]
    fn stop_moves_to_done() {
        assert_eq!(next(Some(Live::Working), Hook::Stop), Some(Live::Done));
    }

    #[test]
    fn end_returns_none() {
        assert_eq!(next(Some(Live::Done), Hook::End), None);
    }

    // --- extract_files() ---

    #[test]
    fn extracts_write_path() {
        let body = br#"{"tool_name":"Write","tool_input":{"file_path":"/a/b.rs"}}"#;
        assert_eq!(extract_files("PostToolUse", body), vec!["/a/b.rs"]);
    }

    #[test]
    fn extract_files_bash_no_panic() {
        let body = br#"{"tool_name":"Bash","tool_input":{"command":"ls"}}"#;
        assert!(extract_files("PostToolUse", body).is_empty());
    }

    #[test]
    fn extract_files_non_post_tool_use_empty() {
        let body = br#"{"tool_name":"Write","tool_input":{"file_path":"/a/b.rs"}}"#;
        assert!(extract_files("PreToolUse", body).is_empty());
    }

    #[test]
    fn extracts_edit_path() {
        let body = br#"{"tool_name":"Edit","tool_input":{"file_path":"/src/main.rs"}}"#;
        assert_eq!(extract_files("PostToolUse", body), vec!["/src/main.rs"]);
    }

    #[test]
    fn extracts_multi_edit_paths() {
        let body = br#"{"tool_name":"MultiEdit","tool_input":{"edits":[{"path":"/a.rs"},{"path":"/b.rs"}]}}"#;
        let paths = extract_files("PostToolUse", body);
        assert_eq!(paths, vec!["/a.rs", "/b.rs"]);
    }

    #[test]
    fn pre_tool_use_after_stop_returns_working() {
        // Stop 뒤 PreToolUse가 오면 Working으로 돌아간다 (계획서 명시)
        assert_eq!(next(Some(Live::Done), Hook::ToolUse), Some(Live::Working));
    }

    #[test]
    fn state_transition_full_cycle() {
        let s = next(None, Hook::Prompt);
        assert_eq!(s, Some(Live::Working));
        let s = next(
            s,
            Hook::Permission {
                request: "tu_1".to_string(),
            },
        );
        assert_eq!(
            s,
            Some(Live::Waiting {
                request: "tu_1".to_string()
            })
        );
        let s = next(s, Hook::ToolUse);
        assert_eq!(s, Some(Live::Working));
        let s = next(s, Hook::Stop);
        assert_eq!(s, Some(Live::Done));
        let s = next(s, Hook::End);
        assert_eq!(s, None);
    }

    #[test]
    fn only_a_new_claude_process_counts_as_a_start() {
        assert!(is_process_start(br#"{"source":"startup"}"#));
        assert!(is_process_start(br#"{"source":"resume"}"#));
        assert!(!is_process_start(br#"{"source":"compact"}"#));
        assert!(!is_process_start(br#"{"source":"clear"}"#));
        assert!(!is_process_start(b"x"));
    }

    // ── statusLine ───────────────────────────────────────────────────────────
    const STATUS: &str = r#"{
        "context_window": {"context_window_size": 1000000, "used_percentage": 7,
            "current_usage": {"input_tokens": 10, "cache_creation_input_tokens": 20000, "cache_read_input_tokens": 50000, "output_tokens": 5}},
        "rate_limits": {"five_hour": {"used_percentage": 23.5, "resets_at": 1796029200},
                        "seven_day": {"used_percentage": 41, "resets_at": 1796522400}}}"#;

    #[test]
    fn status_gives_exact_context_and_both_limits() {
        let s = parse_status(STATUS.as_bytes()).unwrap();
        assert_eq!(
            s.context,
            Some(Context {
                used: 70_010,
                size: 1_000_000,
                estimated: false
            })
        );
        assert_eq!(
            s.five_hour,
            Some(Window {
                used_percentage: 23.5,
                resets_at: 1_796_029_200
            })
        );
        assert_eq!(
            s.seven_day,
            Some(Window {
                used_percentage: 41.0,
                resets_at: 1_796_522_400
            })
        );
    }

    #[test]
    fn status_before_the_first_response_has_no_numbers() {
        let body = r#"{"context_window":{"context_window_size":1000000,"used_percentage":null,"current_usage":null}}"#;
        let s = parse_status(body.as_bytes()).unwrap();
        assert_eq!((s.context, s.five_hour, s.seven_day), (None, None, None));
    }

    #[test]
    fn each_limit_window_may_be_missing() {
        let body = r#"{"rate_limits":{"seven_day":{"used_percentage":1,"resets_at":5}}}"#;
        let s = parse_status(body.as_bytes()).unwrap();
        assert_eq!(s.five_hour, None);
        assert_eq!(
            s.seven_day,
            Some(Window {
                used_percentage: 1.0,
                resets_at: 5
            })
        );
    }

    #[test]
    fn context_falls_back_to_the_percentage_without_usage_details() {
        let body = r#"{"context_window":{"context_window_size":200000,"used_percentage":50}}"#;
        let ctx = parse_status(body.as_bytes()).unwrap().context.unwrap();
        assert_eq!((ctx.used, ctx.size), (100_000, 200_000));
    }

    #[test]
    fn broken_status_is_ignored_and_percentages_are_clamped() {
        assert!(parse_status(b"not json").is_none());
        let body = r#"{"rate_limits":{"five_hour":{"used_percentage":250,"resets_at":5}}}"#;
        assert_eq!(
            parse_status(body.as_bytes())
                .unwrap()
                .five_hour
                .unwrap()
                .used_percentage,
            100.0
        );
    }
}
