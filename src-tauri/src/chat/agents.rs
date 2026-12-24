//! 에이전트 연결부: 실행 파일 찾기, 실행 인수, 출력 한 줄 읽기. 화면 없이 실행하고 구조화된 글로 답을 받는다.
//!
//! 봇에는 사용자의 MCP·훅·플러그인을 붙이지 않는다. MCP 도구는 "읽기만"과 샌드박스 밖에서 돌기 때문이다.

use super::types::{Bot, BotAgent, Permission};
use crate::agent::toml_basic;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// 봇이 쓰면 안 되는 Claude 도구: 화면이 없으면 답할 수 없는 것과, 답이 끝난 뒤에도 남는 일을 만드는 것.
const BLOCKED_TOOLS: &str = "AskUserQuestion,EnterPlanMode,ExitPlanMode,EnterWorktree,ExitWorktree,CronCreate,CronDelete,CronList,ScheduleWakeup,RemoteTrigger,PushNotification,DesignSync,Monitor";
const READ_TOOLS: &str = "Read,Glob,Grep,Skill";
/// 사용자가 터미널용으로 늘 허락해 둔 규칙이 있어도 봇은 다시 묻는다(묻기 규칙이 허락 규칙을 이긴다).
const ASK_RUN: [&str; 4] = ["Bash", "PowerShell", "WebFetch", "WebSearch"];
const ASK_EDIT: [&str; 3] = ["Edit", "Write", "NotebookEdit"];
/// 카드에 보여 줄 수 있는 길이. 넘으면 내용을 다 볼 수 없으므로 묻지 않고 거절한다.
pub const MAX_ASK: usize = 20_000;

/// 출력 한 줄의 뜻.
#[derive(Debug, PartialEq)]
pub enum Event {
    /// 이어서 말할 때 쓸 대화 번호
    Session(String),
    /// 지금 하는 일(진행 표시)
    Working(String),
    /// 답의 글. 마지막 글이 답이다.
    Text(String),
    Ask { request: String, tool: String, input: Value, why: String },
    AskCancelled(String),
    /// 답할 줄 모르는 물음(오류로 답해 멈춰 있지 않게 한다)
    Unknown(String),
    /// 실패는 아니지만 이유를 알릴 때 쓸 글
    Warning(String),
    Done(Result<Option<String>, String>),
}

fn exe_names(agent: BotAgent) -> [&'static str; 2] {
    match agent {
        BotAgent::Claude => ["claude.exe", "claude.cmd"],
        BotAgent::Codex => ["codex.exe", "codex.cmd"],
    }
}

/// `dirs`에서 순서대로 찾는다. 상대 경로는 작업 폴더의 파일을 실행하게 되므로 건너뛴다.
pub fn find_in(agent: BotAgent, dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    dirs.into_iter().filter(|d| d.is_absolute()).find_map(|d| exe_names(agent).iter().map(|n| d.join(n)).find(|p| p.is_file()))
}

/// 이 PC에서 실행할 파일. 설정 폴더만 있고 실행 파일이 없으면 설치된 것이 아니다.
pub fn find(agent: BotAgent) -> Option<PathBuf> {
    // 확인 스크립트가 가짜 에이전트로 바꿔 끼울 때만 쓴다.
    let key = match agent {
        BotAgent::Claude => "LMUX_CHAT_CLAUDE",
        BotAgent::Codex => "LMUX_CHAT_CODEX",
    };
    if let Some(path) = std::env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute() && p.is_file()) {
        return Some(path);
    }
    find_in(agent, crate::shell::agent_search_dirs())
}

fn own(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| a.to_string()).collect()
}

/// `claude` 실행 인수. 지침은 길고 줄바꿈이 있어 파일로 넘긴다.
pub fn claude_args(bot: &Bot, session: &str, rules_file: &Path) -> Vec<String> {
    let mode = match bot.permission {
        Permission::Edit => "acceptEdits",
        Permission::Auto => "auto",
        Permission::Read | Permission::Ask => "default",
    };
    let ask: Vec<&str> = match bot.permission {
        // 묻기 규칙은 자동 모드보다 앞서므로 넣지 않는다. 위험한 일은 Claude가 가려 막거나 묻는다.
        Permission::Read | Permission::Auto => Vec::new(),
        Permission::Edit => ASK_RUN.to_vec(),
        Permission::Ask => [&ASK_RUN[..], &ASK_EDIT[..]].concat(),
    };
    // 스킬 글 안의 `!`명령``은 허락을 묻지 않고 실행되므로 끈다.
    let settings = json!({"disableAllHooks": true, "disableSkillShellExecution": true, "permissions": {"ask": ask}}).to_string();
    let mut args = own(&[
        "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
        "--permission-prompt-tool", "stdio", "--permission-mode", mode,
        // 작업 폴더의 `.claude/settings.json`은 읽지 않는다. 받아 온 폴더의 `apiKeyHelper` 같은 값이 묻지도 않고 명령을 실행한다.
        "--setting-sources", "user", "--strict-mcp-config", "--settings", &settings,
        "--append-system-prompt-file", &rules_file.to_string_lossy(),
    ]);
    match bot.permission {
        Permission::Read => args.extend(own(&["--tools", READ_TOOLS])),
        _ => args.extend(own(&["--disallowedTools", BLOCKED_TOOLS])),
    }
    if !bot.model.is_empty() {
        args.extend(own(&["--model", &bot.model]));
    }
    if !session.is_empty() {
        args.extend(own(&["--resume", session]));
    }
    args
}

/// `codex exec` 실행 인수. `servers`는 끌 MCP 서버 이름(`mcp_servers`).
pub fn codex_args(bot: &Bot, session: &str, rules: &str, servers: &[String]) -> Vec<String> {
    let mut args = own(&["exec"]);
    if !session.is_empty() {
        args.push("resume".into());
    }
    // `.rules`의 allow는 샌드박스 밖에서 실행하라는 뜻이라 봇에게는 쓰지 않는다.
    args.extend(own(&["--json", "--skip-git-repo-check", "--ignore-rules"]));
    for feature in ["plugins", "apps", "hooks"] {
        args.extend(own(&["--disable", feature]));
    }
    let mut set = |value: String| args.extend(["-c".to_string(), value]);
    set("notify=[]".into());
    set(r#"approval_policy="never""#.into());
    for name in servers {
        set(format!("mcp_servers.{name}.enabled=false"));
    }
    if bot.permission == Permission::Edit {
        set(r#"sandbox_mode="workspace-write""#.into());
        // 이 넷을 정하지 않으면 임시 폴더나 사용자가 더해 둔 폴더에도 쓸 수 있다.
        set("sandbox_workspace_write.writable_roots=[]".into());
        set("sandbox_workspace_write.exclude_tmpdir_env_var=true".into());
        set("sandbox_workspace_write.exclude_slash_tmp=true".into());
        set("sandbox_workspace_write.network_access=false".into());
    } else {
        set(r#"sandbox_mode="read-only""#.into());
    }
    set(format!("developer_instructions={}", toml_basic(rules)));
    if !bot.model.is_empty() {
        args.extend(own(&["-m", &bot.model]));
    }
    if !session.is_empty() {
        args.push(session.to_string());
    }
    args.push("-".into());
    args
}

/// Codex 설정에 적힌 MCP 서버 이름. 읽을 수 없으면 끌 수도 없으므로 오류(실행하지 않는다).
pub fn codex_servers(home: &Path, folder: &Path) -> Result<Vec<String>, String> {
    let files = std::iter::once(home.join("config.toml")).chain(folder.ancestors().map(|d| d.join(".codex").join("config.toml")));
    let mut names = std::collections::BTreeSet::new();
    for file in files {
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(format!("Codex 설정을 읽지 못해 시작하지 않았어요: {}", file.display())),
        };
        let config: toml::Table = text.parse().map_err(|_| format!("Codex 설정의 형식이 깨져 시작하지 않았어요: {}", file.display()))?;
        for name in config.get("mcp_servers").and_then(|v| v.as_table()).into_iter().flat_map(|t| t.keys()) {
            if !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
                return Err(format!("Codex 설정의 MCP 서버 '{name}'을(를) 끌 수 없어 시작하지 않았어요"));
            }
            names.insert(name.clone());
        }
    }
    Ok(names.into_iter().collect())
}

/// Claude에 보내는 글 한 줄.
pub fn claude_prompt(text: &str) -> String {
    format!("{}\n", json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": text}]}}))
}

pub fn claude_allow(request: &str, input: &Value) -> String {
    claude_reply(request, json!({"behavior": "allow", "updatedInput": input}))
}

pub fn claude_deny(request: &str, why: &str) -> String {
    claude_reply(request, json!({"behavior": "deny", "message": why}))
}

fn claude_reply(request: &str, response: Value) -> String {
    format!("{}\n", json!({"type": "control_response", "response": {"subtype": "success", "request_id": request, "response": response}}))
}

pub fn claude_unsupported(request: &str) -> String {
    format!("{}\n", json!({"type": "control_response", "response": {"subtype": "error", "request_id": request, "error": "unsupported"}}))
}

fn text_of(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

pub fn short(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max { flat } else { format!("{}…", flat.chars().take(max).collect::<String>()) }
}

/// 도구 이름과 대상을 짧은 말로.
fn doing(tool: &str, input: &Value) -> String {
    let target = ["file_path", "path", "pattern", "command", "skill", "description", "url", "query"].iter().find_map(|k| input[k].as_str()).unwrap_or("");
    let verb = match tool {
        "Read" => "파일 읽는 중",
        "Glob" | "Grep" => "찾는 중",
        "Bash" | "PowerShell" => "명령 실행 중",
        "Edit" | "Write" | "NotebookEdit" => "파일 고치는 중",
        "Skill" => "스킬 쓰는 중",
        _ => return short(&format!("{tool} {target}"), 80),
    };
    short(&format!("{verb}: {target}"), 80)
}

pub fn parse(agent: BotAgent, line: &str) -> Vec<Event> {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return Vec::new() };
    match agent {
        BotAgent::Claude => parse_claude(&v),
        BotAgent::Codex => parse_codex(&v),
    }
}

fn parse_claude(v: &Value) -> Vec<Event> {
    match v["type"].as_str().unwrap_or_default() {
        "system" if v["subtype"] == "init" => vec![Event::Session(text_of(&v["session_id"]))],
        "assistant" => v["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| match c["type"].as_str()? {
                // 도우미 에이전트의 글은 이 봇의 답이 아니다.
                "text" if v["parent_tool_use_id"].is_null() => Some(Event::Text(text_of(&c["text"]))),
                "tool_use" => Some(Event::Working(doing(c["name"].as_str()?, &c["input"]))),
                _ => None,
            })
            .collect(),
        "control_request" => {
            let request = text_of(&v["request_id"]);
            let r = &v["request"];
            if r["subtype"] != "can_use_tool" {
                return vec![Event::Unknown(request)];
            }
            let why = [&r["description"], &r["decision_reason"]].iter().filter_map(|x| x.as_str()).find(|x| !x.trim().is_empty()).unwrap_or("").to_string();
            vec![Event::Ask { request, tool: text_of(&r["tool_name"]), input: r["input"].clone(), why }]
        }
        "control_cancel_request" => vec![Event::AskCancelled(text_of(&v["request_id"]))],
        "result" => {
            let ok = v["subtype"] == "success" && v["is_error"] != true;
            let text = text_of(&v["result"]);
            let errors: Vec<_> = v["errors"].as_array().into_iter().flatten().filter_map(|e| e.as_str()).collect();
            let done = if ok {
                Ok((!text.trim().is_empty()).then_some(text))
            } else if !text.trim().is_empty() {
                Err(text)
            } else if !errors.is_empty() {
                Err(errors.join("\n"))
            } else {
                Err(text_of(&v["subtype"]))
            };
            vec![Event::Session(text_of(&v["session_id"])), Event::Done(done)]
        }
        _ => Vec::new(),
    }
}

fn parse_codex(v: &Value) -> Vec<Event> {
    let item = &v["item"];
    match (v["type"].as_str().unwrap_or_default(), item["type"].as_str().unwrap_or_default()) {
        ("thread.started", _) => vec![Event::Session(text_of(&v["thread_id"]))],
        ("item.completed", "agent_message") => vec![Event::Text(text_of(&item["text"]))],
        // 항목의 오류는 경고일 뿐 답은 계속된다.
        ("item.completed", "error") => vec![Event::Warning(text_of(&item["message"]))],
        ("item.started", "command_execution") => vec![Event::Working(short(&format!("명령 실행 중: {}", text_of(&item["command"])), 80))],
        ("item.started" | "item.completed", "file_change") => vec![Event::Working("파일 고치는 중".into())],
        ("item.started", "web_search") => vec![Event::Working("웹에서 찾는 중".into())],
        ("error", _) => vec![Event::Warning(text_of(&v["message"]))],
        ("turn.completed", _) => vec![Event::Done(Ok(None))],
        ("turn.failed", _) => vec![Event::Done(Err(text_of(&v["error"]["message"])))],
        _ => Vec::new(),
    }
}

/// 허락을 묻는 카드에 보일 내용. 승인할 것을 숨기지 않도록 줄이지 않는다.
pub fn ask_code(tool: &str, input: &Value) -> String {
    let path = input["file_path"].as_str().or(input["notebook_path"].as_str()).unwrap_or("");
    let (main, shown): (String, &[&str]) = match tool {
        "Bash" | "PowerShell" if input["command"].is_string() => (text_of(&input["command"]), &["command", "description", "timeout"]),
        "Write" => (format!("{path}\n\n{}", text_of(&input["content"])), &["file_path", "content"]),
        "Edit" => (
            format!("{path}\n\n- {}\n+ {}", text_of(&input["old_string"]).replace('\n', "\n- "), text_of(&input["new_string"]).replace('\n', "\n+ ")),
            &["file_path", "old_string", "new_string"],
        ),
        _ => return format!("{tool}\n{}", serde_json::to_string_pretty(input).unwrap_or_default()),
    };
    format!("{main}{}", rest_of(input, shown))
}

/// 카드에 아직 보이지 않은 값. 허락하면 이것도 함께 쓰인다.
fn rest_of(input: &Value, shown: &[&str]) -> String {
    let rest = input.as_object().into_iter().flatten().filter(|(k, v)| !shown.contains(&k.as_str()) && !v.is_null() && **v != false);
    let lines: Vec<String> = rest.map(|(k, v)| if k == "replace_all" { "같은 부분을 모두 바꿔요 (replace_all)".into() } else { format!("{k}: {v}") }).collect();
    if lines.is_empty() { String::new() } else { format!("\n\n[함께 쓰는 값]\n{}", lines.join("\n")) }
}

pub fn ask_title(tool: &str) -> &'static str {
    match tool {
        "Bash" => "이 명령을 Bash로 실행하려고 해요.",
        "PowerShell" => "이 명령을 PowerShell로 실행하려고 해요.",
        "Edit" | "Write" | "NotebookEdit" => "이 파일을 고치려고 해요.",
        "WebFetch" | "WebSearch" => "인터넷에서 찾아보려고 해요.",
        _ => "이 도구를 쓰려고 해요.",
    }
}

/// 실패 이유를 무엇을 하면 되는지와 함께.
pub fn friendly(agent: BotAgent, raw: &str) -> String {
    let raw = raw.trim();
    let low = raw.to_lowercase();
    let cli = if agent == BotAgent::Claude { "claude" } else { "codex" };
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let detail = short(raw, 600);
    if has(&["/login", "not logged in", "invalid api key", "401 unauthorized", "authentication_error", "oauth token has expired", "please run codex login"]) {
        return format!("{} 로그인이 필요해요. 터미널에서 {cli}를 실행해 로그인한 뒤 다시 시도해 주세요. ({detail})", agent.label());
    }
    if has(&["usage limit", "session limit", "weekly limit", "hit your limit", "rate limit", "limit reached"]) {
        return format!("{} 사용량을 다 썼어요. ({detail})", agent.label());
    }
    if detail.is_empty() { format!("{}가 답하지 않고 끝났어요.", agent.label()) } else { detail }
}

/// 이어 갈 대화가 지워졌을 때 나는 오류인지.
pub fn lost_session(raw: &str) -> bool {
    let low = raw.to_lowercase();
    ["no conversation found", "no rollout found", "thread not found", "session not found", "no saved session"].iter().any(|w| low.contains(w))
}

#[cfg(test)]
mod tests {
    use super::super::types::tests::bot;
    use super::*;

    fn has(args: &[String], pair: [&str; 2]) -> bool {
        args.windows(2).any(|w| w[0] == pair[0] && w[1] == pair[1])
    }

    #[test]
    fn a_read_only_claude_bot_gets_only_reading_tools() {
        let args = claude_args(&bot("a", "봇"), "", Path::new("r.txt"));
        assert!(has(&args, ["--tools", "Read,Glob,Grep,Skill"]));
        assert!(has(&args, ["--permission-mode", "default"]));
        assert!(has(&args, ["--setting-sources", "user"]), "작업 폴더의 설정은 명령을 실행할 수 있다");
        assert!(args.contains(&"--strict-mcp-config".to_string()) && args.iter().any(|a| a.contains("disableAllHooks") && a.contains(r#""disableSkillShellExecution":true"#)));
        assert!(!args.contains(&"--resume".to_string()));
    }

    #[test]
    fn permission_and_model_are_given_again_on_every_resume() {
        let b = Bot { permission: Permission::Edit, model: "haiku".into(), ..bot("a", "봇") };
        let args = claude_args(&b, "sess-1", Path::new("r.txt"));
        assert!(has(&args, ["--permission-mode", "acceptEdits"]) && has(&args, ["--resume", "sess-1"]) && has(&args, ["--model", "haiku"]));
        assert!(has(&args, ["--disallowedTools", BLOCKED_TOOLS]));
        let auto = claude_args(&Bot { permission: Permission::Auto, ..bot("a", "봇") }, "", Path::new("r"));
        assert!(has(&auto, ["--permission-mode", "auto"]) && has(&auto, ["--disallowedTools", BLOCKED_TOOLS]));
        assert!(auto.iter().any(|a| a.contains(r#""ask":[]"#)) && !auto.iter().any(|a| a.contains("bypass")));
        let codex = codex_args(&Bot { agent: BotAgent::Codex, ..b }, "th-1", "규칙\n\"둘\"", &["node_repl".into()]);
        assert_eq!(codex[..2], ["exec", "resume"]);
        assert_eq!(codex[codex.len() - 2..], ["th-1", "-"]);
        for value in [
            r#"sandbox_mode="workspace-write""#, "sandbox_workspace_write.exclude_tmpdir_env_var=true", "sandbox_workspace_write.exclude_slash_tmp=true",
            "sandbox_workspace_write.writable_roots=[]", "mcp_servers.node_repl.enabled=false", r#"approval_policy="never""#, r#"developer_instructions="규칙\n\"둘\"""#,
        ] {
            assert!(has(&codex, ["-c", value]), "{value}: {codex:?}");
        }
    }

    #[test]
    fn a_codex_bot_that_only_reads_is_sandboxed_read_only() {
        let args = codex_args(&Bot { agent: BotAgent::Codex, ..bot("a", "봇") }, "", "", &[]);
        assert!(has(&args, ["-c", r#"sandbox_mode="read-only""#]));
        assert!(!args.iter().any(|a| a.contains("workspace")));
        assert!(args.contains(&"--ignore-rules".to_string()));
        assert!(has(&args, ["--disable", "plugins"]) && has(&args, ["--disable", "apps"]) && has(&args, ["--disable", "hooks"]));
    }

    #[test]
    fn mcp_servers_come_from_the_user_and_the_folder_and_unreadable_settings_stop_the_bot() {
        let tmp = tempfile::tempdir().unwrap();
        let (home, work) = (tmp.path().join("home"), tmp.path().join("p").join("sub"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(work.join(".codex")).unwrap();
        std::fs::create_dir_all(tmp.path().join("p").join(".codex")).unwrap();
        std::fs::write(home.join("config.toml"), "[mcp_servers.node_repl]\ncommand='x'\n[mcp_servers.node_repl.env]\nA='1'\n").unwrap();
        std::fs::write(tmp.path().join("p").join(".codex").join("config.toml"), "[mcp_servers.db-tool]\ncommand='x'\n").unwrap();
        assert_eq!(codex_servers(&home, &work).unwrap(), ["db-tool", "node_repl"]);
        std::fs::write(work.join(".codex").join("config.toml"), "[mcp_servers.\"a.b\"]\ncommand='x'\n").unwrap();
        assert!(codex_servers(&home, &work).is_err());
        std::fs::write(work.join(".codex").join("config.toml"), "깨짐 [").unwrap();
        assert!(codex_servers(&home, &work).is_err());
    }

    #[test]
    fn reads_claude_output() {
        let p = |v: Value| parse(BotAgent::Claude, &v.to_string());
        assert_eq!(p(json!({"type":"system","subtype":"init","session_id":"s1"})), [Event::Session("s1".into())]);
        assert_eq!(p(json!({"type":"system","subtype":"hook_started"})), []);
        assert_eq!(
            p(json!({"type":"assistant","message":{"content":[{"type":"thinking","thinking":"x"},{"type":"text","text":"안녕"},{"type":"tool_use","name":"Read","input":{"file_path":"a.ts"}}]}})),
            [Event::Text("안녕".into()), Event::Working("파일 읽는 중: a.ts".into())]
        );
        assert_eq!(p(json!({"type":"assistant","parent_tool_use_id":"t1","message":{"content":[{"type":"text","text":"도우미"}]}})), []);
        assert_eq!(
            p(json!({"type":"control_request","request_id":"q1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"npm test"},"description":"시험"}})),
            [Event::Ask { request: "q1".into(), tool: "Bash".into(), input: json!({"command":"npm test"}), why: "시험".into() }]
        );
        assert_eq!(p(json!({"type":"control_request","request_id":"q2","request":{"subtype":"새것"}})), [Event::Unknown("q2".into())]);
        assert_eq!(p(json!({"type":"result","subtype":"success","is_error":false,"result":"끝","session_id":"s1"})), [Event::Session("s1".into()), Event::Done(Ok(Some("끝".into())))]);
        assert_eq!(p(json!({"type":"result","subtype":"success","is_error":true,"result":"한도","session_id":"s1"}))[1], Event::Done(Err("한도".into())));
        assert_eq!(parse(BotAgent::Claude, "글자만 있는 줄"), []);
    }

    #[test]
    fn a_codex_warning_is_not_a_failure() {
        let p = |v: Value| parse(BotAgent::Codex, &v.to_string());
        assert_eq!(p(json!({"type":"thread.started","thread_id":"t1"})), [Event::Session("t1".into())]);
        assert_eq!(p(json!({"type":"item.completed","item":{"type":"error","message":"줄임"}})), [Event::Warning("줄임".into())]);
        assert_eq!(p(json!({"type":"item.completed","item":{"type":"agent_message","text":"답"}})), [Event::Text("답".into())]);
        assert_eq!(p(json!({"type":"turn.completed","usage":{}})), [Event::Done(Ok(None))]);
        assert_eq!(p(json!({"type":"turn.failed","error":{"message":"한도"}})), [Event::Done(Err("한도".into()))]);
    }

    #[test]
    fn the_card_shows_exactly_what_would_run() {
        let long = format!("echo {}", "가".repeat(3000));
        assert_eq!(ask_code("Bash", &json!({"command": long, "description": "가벼운 일"})), long);
        assert!(ask_code("Edit", &json!({"file_path":"a.ts","old_string":"1\n2","new_string":"3"})).contains("a.ts\n\n- 1\n- 2\n+ 3"));
        let all = ask_code("Edit", &json!({"file_path":"a","old_string":"1","new_string":"2","replace_all":true}));
        assert!(all.contains("모두 바꿔요"), "{all}");
        assert!(ask_code("Bash", &json!({"command":"npm run dev","run_in_background":true})).contains("run_in_background: true"));
        assert_eq!(ask_code("Bash", &json!({"command":"ls","timeout":5,"run_in_background":false})), "ls");
        assert!(ask_code("Mystery", &json!({"x": 1})).contains("\"x\": 1"));
    }

    #[test]
    fn only_absolute_folders_are_searched_for_the_agent() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("codex.cmd"), "").unwrap();
        assert_eq!(find_in(BotAgent::Codex, [PathBuf::from("."), tmp.path().to_path_buf()]), Some(tmp.path().join("codex.cmd")));
        assert_eq!(find_in(BotAgent::Claude, [tmp.path().to_path_buf()]), None);
    }

    #[test]
    fn answers_to_claude_are_one_line_each() {
        for line in [claude_prompt("두\n줄"), claude_allow("q", &json!({"command":"a\nb"})), claude_deny("q", "안 돼요"), claude_unsupported("q")] {
            assert_eq!(line.matches('\n').count(), 1, "{line}");
        }
        let v: Value = serde_json::from_str(&claude_allow("q", &json!({"command":"x"}))).unwrap();
        assert_eq!(v["response"]["response"]["updatedInput"]["command"], "x");
    }
}
