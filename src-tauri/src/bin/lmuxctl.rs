//! `lmuxctl` — Lmux 안의 에이전트 세션을 찾아 지시하고 화면을 읽는 콘솔 CLI.
//! 앱(tauri)을 링크하지 않고 접속 파일 모듈만 직접 포함해 작고 빠르게 시작한다.

#[path = "../control/discovery.rs"]
mod discovery;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

pub const USAGE: &str = "\
lmuxctl — Lmux 안의 에이전트 세션을 다룹니다

  lmuxctl sessions                                      세션 목록(종류·상태·위치)
  lmuxctl screen <세션|종류> [--lines N]                  화면 글자(기본 40줄, 최대 200줄)
  lmuxctl send <세션|종류> <텍스트|-> [--wait 초] [--notify]
                                                        지시 보내기(-는 표준입력). 대상이 쉬는 중일 때만 보낸다
  lmuxctl wait <세션|종류> [--idle 초] [--timeout 초]      출력이 멈출 때까지 기다리기
  lmuxctl spawn <codex|claude> [--project 이름|경로] [--prompt <텍스트|->] [--wait 초] [--notify]
                                                        숨김 세션 띄우기(이미 있으면 그것을 돌려줌). --prompt는 첫 지시
                                                        (새 세션은 시작 인자로, 실행 중인 세션은 send처럼 --wait 기본 60초)
  lmuxctl step <번호> [done]                              워크플로 단계 시작(done이면 완료) 기록. Lmux 세션 안에서만
  lmuxctl guide                                         사용법과 이 세션의 워크플로 진행 요약
  lmuxctl context                                       이 세션이 지금 맡은 워크플로 단계의 지시(제목·지시문·스킬·지침서·다음 담당)
  lmuxctl lessons                                       이 프로젝트에서 승인된 실수 규칙
  lmuxctl handoff <세션|종류> <텍스트|-> [--readonly]      send+wait를 한 번에 하고 결과를 4단계(전송·종료 확인·결과 수집·저장)로 보여 줌
  lmuxctl help                                          이 도움말

공통: --json 이면 JSON 그대로 출력
--notify: 대상이 끝나거나 승인을 기다리게 되면 이 세션에 한 줄로 한 번 알린다(Lmux 세션 안에서만)
<세션|종류>: 세션 id, 또는 codex·claude(자기 자신은 제외. 호출한 세션의 묶음 안 실행 중인 것이 먼저이고, 묶음에 그 종류가 아예 없을 때만 전체에서 찾는다. 묶음의 것이 모두 멈췄으면 거절. 후보가 둘 이상이면 id로 지정)
종료 코드: 0 성공, 1 거절·오류, 2 Lmux가 실행 중이 아님
";

#[derive(Debug, PartialEq)]
pub enum Text {
    Inline(String),
    Stdin,
}

#[derive(Debug, PartialEq)]
pub enum Cmd {
    Sessions,
    Screen { target: String, lines: Option<usize> },
    Send { target: String, text: Text, wait: Option<u64>, notify: bool },
    Wait { target: String, idle: Option<u64>, timeout: Option<u64> },
    Spawn { agent: String, project: Option<String>, prompt: Option<Text>, wait: Option<u64>, notify: bool },
    Step { no: usize, done: bool },
    Guide,
    Context,
    Lessons,
    /// `handoff`가 마지막에 쓴다: 기다리는 동안 이 세션에 맡겨진 지시를 꺼낸다(명령으로는 부르지 않는다).
    Inbox,
    Handoff { target: String, text: Text, readonly: bool },
    Help,
}

#[derive(Debug, PartialEq)]
pub struct Parsed {
    pub cmd: Cmd,
    pub json: bool,
}

/// 프로그램 이름을 뺀 인자를 해석한다. 오류는 사용자에게 보일 한국어 문구.
pub fn parse(args: &[String]) -> Result<Parsed, String> {
    let mut json = false;
    let mut flags: Vec<(String, String)> = Vec::new();
    let mut pos: Vec<String> = Vec::new();
    let mut help = false;
    let mut notify = false;
    let mut readonly = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json = true,
            "--help" | "-h" => help = true,
            "--notify" => notify = true,
            "--readonly" => readonly = true,
            "--lines" | "--wait" | "--idle" | "--timeout" | "--project" | "--prompt" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| format!("{a} 뒤에 값이 필요해요"))?;
                flags.push((a.to_string(), value.clone()));
                i += 1;
            }
            s if s.starts_with("--") => return Err(format!("알 수 없는 옵션이에요: {s}")),
            _ => pos.push(args[i].clone()),
        }
        i += 1;
    }
    if help || pos.is_empty() || pos[0] == "help" {
        return Ok(Parsed { cmd: Cmd::Help, json });
    }
    let mut used: Vec<&str> = Vec::new();
    let mut number = |name: &'static str| -> Result<Option<u64>, String> {
        used.push(name);
        flags
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.parse::<u64>().map_err(|_| format!("{name} 값은 숫자여야 해요")))
            .transpose()
    };
    let target = |pos: &[String]| -> Result<String, String> {
        let t = &pos[1];
        if t.is_empty() || !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(format!("세션 이름이 올바르지 않아요: {t}"));
        }
        Ok(t.clone())
    };
    let usage = |text: &str| format!("사용법: lmuxctl {text}");
    let cmd = match pos[0].as_str() {
        "sessions" if pos.len() == 1 => Cmd::Sessions,
        "sessions" => return Err(usage("sessions")),
        "screen" if pos.len() == 2 => Cmd::Screen {
            target: target(&pos)?,
            lines: number("--lines")?.map(|n| n as usize),
        },
        "screen" => return Err(usage("screen <세션|종류> [--lines N]")),
        "send" if pos.len() == 3 => Cmd::Send {
            target: target(&pos)?,
            text: if pos[2] == "-" { Text::Stdin } else { Text::Inline(pos[2].clone()) },
            wait: number("--wait")?,
            notify,
        },
        "send" => return Err(usage("send <세션|종류> <텍스트|-> [--wait 초] [--notify]")),
        "wait" if pos.len() == 2 => Cmd::Wait {
            target: target(&pos)?,
            idle: number("--idle")?,
            timeout: number("--timeout")?,
        },
        "wait" => return Err(usage("wait <세션|종류> [--idle 초] [--timeout 초]")),
        "spawn" if pos.len() == 2 => {
            let wait = number("--wait")?;
            used.push("--project");
            used.push("--prompt");
            let text = |k: &str| flags.iter().find(|(name, _)| name == k).map(|(_, v)| v.clone());
            Cmd::Spawn {
                agent: pos[1].clone(),
                project: text("--project"),
                prompt: text("--prompt").map(|p| if p == "-" { Text::Stdin } else { Text::Inline(p) }),
                wait,
                notify,
            }
        }
        "spawn" => return Err(usage("spawn <codex|claude> [--project 이름|경로] [--prompt <텍스트|->] [--wait 초] [--notify]")),
        "step" if pos.len() == 2 || (pos.len() == 3 && pos[2] == "done") => {
            let no = pos[1].parse::<usize>().ok().filter(|n| *n >= 1).ok_or_else(|| "단계 번호는 1 이상의 숫자여야 해요".to_string())?;
            Cmd::Step { no, done: pos.len() == 3 }
        }
        "step" => return Err(usage("step <번호> [done]")),
        "guide" if pos.len() == 1 => Cmd::Guide,
        "guide" => return Err(usage("guide")),
        "context" if pos.len() == 1 => Cmd::Context,
        "context" => return Err(usage("context")),
        "lessons" if pos.len() == 1 => Cmd::Lessons,
        "lessons" => return Err(usage("lessons")),
        "handoff" if pos.len() == 3 => Cmd::Handoff {
            target: target(&pos)?,
            text: if pos[2] == "-" { Text::Stdin } else { Text::Inline(pos[2].clone()) },
            readonly,
        },
        "handoff" => return Err(usage("handoff <세션|종류> <텍스트|-> [--readonly]")),
        other => return Err(format!("알 수 없는 명령이에요: {other}")),
    };
    if let Some((name, _)) = flags.iter().find(|(k, _)| !used.contains(&k.as_str())) {
        return Err(format!("{name} 옵션은 이 명령에서 쓸 수 없어요"));
    }
    if readonly && !matches!(cmd, Cmd::Handoff { .. }) {
        return Err("--readonly 옵션은 handoff에서만 쓸 수 있어요".into());
    }
    if notify && !matches!(cmd, Cmd::Send { .. } | Cmd::Spawn { .. }) {
        return Err("--notify 옵션은 send·spawn에서만 쓸 수 있어요".into());
    }
    Ok(Parsed { cmd, json })
}

/// 요청: (메서드, 경로, 본문). `text`는 표준입력에서 읽은 지시(`Text::Stdin`일 때).
pub fn request_for(cmd: &Cmd, text: Option<&str>) -> (&'static str, String, Option<String>) {
    match cmd {
        // Handoff는 send·wait·screen 요청을 차례로 보내므로 여기서는 쓰지 않는다.
        Cmd::Sessions | Cmd::Help | Cmd::Handoff { .. } => ("GET", "/v1/sessions".into(), None),
        Cmd::Step { no, done } => ("POST", "/v1/workflow/step".into(), Some(serde_json::json!({ "no": no, "done": done }).to_string())),
        Cmd::Guide => ("GET", "/v1/workflow/guide".into(), None),
        Cmd::Context => ("GET", "/v1/workflow/context".into(), None),
        Cmd::Inbox => ("POST", "/v1/workflow/inbox".into(), None),
        Cmd::Lessons => ("GET", "/v1/workflow/lessons".into(), None),
        Cmd::Screen { target, lines } => {
            let query = lines.map(|n| format!("?lines={n}")).unwrap_or_default();
            ("GET", format!("/v1/sessions/{target}/screen{query}"), None)
        }
        Cmd::Send { target, text: source, wait, notify } => {
            let body = match source {
                Text::Inline(s) => s.as_str(),
                Text::Stdin => text.unwrap_or(""),
            };
            let mut json = serde_json::json!({ "text": body });
            if let Some(w) = wait {
                json["wait"] = serde_json::json!(w);
            }
            if *notify {
                json["notify"] = serde_json::json!(true);
            }
            ("POST", format!("/v1/sessions/{target}/send"), Some(json.to_string()))
        }
        Cmd::Wait { target, idle, timeout } => {
            let mut query = Vec::new();
            if let Some(i) = idle {
                query.push(format!("idle={i}"));
            }
            if let Some(t) = timeout {
                query.push(format!("timeout={t}"));
            }
            let query = if query.is_empty() { String::new() } else { format!("?{}", query.join("&")) };
            ("GET", format!("/v1/sessions/{target}/wait{query}"), None)
        }
        Cmd::Spawn { agent, project, prompt, wait, notify } => {
            let mut json = serde_json::json!({ "agent": agent });
            if let Some(p) = project {
                json["project"] = serde_json::json!(p);
            }
            match prompt {
                Some(Text::Inline(s)) => json["prompt"] = serde_json::json!(s),
                Some(Text::Stdin) => json["prompt"] = serde_json::json!(text.unwrap_or("")),
                None => {}
            }
            if let Some(w) = wait {
                json["wait"] = serde_json::json!(w);
            }
            if *notify {
                json["notify"] = serde_json::json!(true);
            }
            ("POST", "/v1/spawn".into(), Some(json.to_string()))
        }
    }
}

/// 응답을 기다리는 최대 시간(초). 서버가 `wait`로 오래 붙잡는 만큼 더 기다린다.
pub fn read_timeout_secs(cmd: &Cmd) -> u64 {
    match cmd {
        Cmd::Wait { timeout, .. } => timeout.unwrap_or(600).min(1800) + 30,
        Cmd::Send { wait: Some(w), .. } => (*w).min(1800) + 30,
        // 실행 중인 세션에 첫 지시를 보낼 때는 서버가 기본 60초까지 기다린다.
        Cmd::Spawn { prompt: Some(_), wait, .. } => wait.unwrap_or(60).min(1800) + 30,
        _ => 30,
    }
}

/// 접속 정보를 찾는다. 실패하면 (종료 코드, 문구).
pub fn connect_info(dir: &std::path::Path) -> Result<discovery::Info, (i32, String)> {
    discovery::read_live(dir).ok_or((
        2,
        "Lmux가 실행 중이 아니에요 (접속 파일을 찾지 못했어요). Lmux를 먼저 실행해 주세요".to_string(),
    ))
}

/// 데이터 폴더: `LMUX_DATA_DIR`, 없으면 `%APPDATA%\io.github.lmux.app`.
pub fn data_dir(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(dir) = env("LMUX_DATA_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    env("APPDATA").map(|a| PathBuf::from(a).join("io.github.lmux.app"))
}

/// HTTP 응답에서 (상태, 본문)을 꺼낸다.
pub fn parse_response(raw: &[u8]) -> Option<(u16, String)> {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text.split_once("\r\n\r\n")?;
    let status = head.lines().next()?.split(' ').nth(1)?.parse().ok()?;
    Some((status, body.to_string()))
}

fn session_line(s: &serde_json::Value) -> String {
    let text = |k: &str| s.get(k).and_then(|v| v.as_str()).unwrap_or("");
    let running = s.get("running").and_then(|v| v.as_bool()).unwrap_or(false);
    let state = if running { text("state") } else { "중지" };
    let flag = |k: &str| s.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let me = if flag("isSelf") { " (나)" } else { "" };
    // 묶음에 들어 있으면 이름을, 호출한 세션과 같은 묶음이면 [같은 묶음]을 붙인다(codex·claude 이름이 먼저 풀리는 대상).
    let group = match (text("group"), flag("sameGroup")) {
        ("", _) => String::new(),
        (name, true) => format!(" [같은 묶음: {name}]"),
        (name, false) => format!(" [묶음: {name}]"),
    };
    format!(
        "{:<6} {:<7} {:<8} {:<9} {} ({}){me}{group}",
        text("id"),
        text("agent"),
        state,
        text("place"),
        text("name"),
        text("project")
    )
}

fn error_text(status: u16, body: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let mut out = value
        .get("error")
        .and_then(|v| v.as_str())
        .map_or_else(|| format!("요청이 거절됐어요 (HTTP {status})"), str::to_string);
    out.push('\n');
    if let Some(list) = value.get("candidates").and_then(|v| v.as_array()) {
        for c in list {
            out.push_str(&format!("  {}\n", session_line(c)));
        }
    }
    out
}

/// (종료 코드, 표준 출력, 표준 오류).
pub fn render(cmd: &Cmd, status: u16, body: &str, json: bool) -> (i32, String, String) {
    if status == 404 && body.is_empty() {
        return (
            2,
            String::new(),
            "인증에 실패했어요. Lmux를 다시 시작한 뒤 다시 시도해 주세요\n".into(),
        );
    }
    if status != 200 {
        return (1, String::new(), error_text(status, body));
    }
    if json {
        return (0, format!("{body}\n"), String::new());
    }
    let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let flag = |k: &str| value.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let out = match cmd {
        Cmd::Step { .. } => format!("{}\n", value.get("message").and_then(|v| v.as_str()).unwrap_or("기록했어요")),
        Cmd::Guide | Cmd::Context => format!("{}\n", value.get("text").and_then(|v| v.as_str()).unwrap_or("")),
        Cmd::Lessons => lessons_text(&value),
        Cmd::Handoff { .. } | Cmd::Inbox => String::new(),
        Cmd::Sessions | Cmd::Help => {
            let mut out = format!("{:<6} {:<7} {:<8} {:<9} 이름 (프로젝트)\n", "id", "종류", "상태", "위치");
            for s in value.as_array().map(Vec::as_slice).unwrap_or_default() {
                out.push_str(&session_line(s));
                out.push('\n');
            }
            out
        }
        Cmd::Screen { .. } => format!("{}\n", value.get("text").and_then(|v| v.as_str()).unwrap_or("")),
        Cmd::Send { target, .. } => format!("보냈어요: {target}{}\n", notify_note(&value)),
        Cmd::Wait { .. } if flag("ended") => "세션이 끝났어요\n".to_string(),
        Cmd::Wait { .. } if flag("timedOut") => "정해진 시간 안에 출력이 멈추지 않았어요\n".to_string(),
        Cmd::Wait { .. } => "출력이 멈췄어요\n".to_string(),
        Cmd::Spawn { .. } => {
            let how = match value.get("prompt").and_then(|v| v.as_str()) {
                Some("first") => "\n첫 지시: 새 세션의 시작 인자로 넣었어요",
                Some("sent") => "\n첫 지시: 실행 중인 세션에 보냈어요",
                _ => "",
            };
            format!("{}{how}{}\n", session_line(&value), notify_note(&value))
        }
    };
    // `--notify`를 등록하지 못한 이유는 표준 오류로 알린다(지시는 보냈으니 성공).
    let warning = value.get("warning").and_then(|v| v.as_str()).map(|w| format!("경고: {w}\n")).unwrap_or_default();
    (0, out, warning)
}

/// `lessons` 응답을 사람이 읽는 글로.
fn lessons_text(value: &serde_json::Value) -> String {
    let mut out = String::new();
    if let Some(note) = value.get("note").and_then(|v| v.as_str()) {
        out.push_str(note);
        out.push('\n');
    }
    let rules = value.get("rules").and_then(|v| v.as_array()).map(Vec::as_slice).unwrap_or_default();
    if rules.is_empty() && value.get("enabled").and_then(|v| v.as_bool()) != Some(false) {
        out.push_str("(승인된 규칙 0건)\n");
    }
    for (i, r) in rules.iter().enumerate() {
        out.push_str(&format!("{}. {}\n", i + 1, r.as_str().unwrap_or("")));
    }
    out
}

/// `--readonly`로 지시 앞에 붙이는 한 줄 안내(강제가 아니라 부탁이다).
const READONLY_PREFIX: &str = "[읽기 전용 요청: 파일을 수정·삭제·생성하지 말고 읽고 분석만 해 주세요] ";

/// `handoff` 결과 4단계. 앞 단계가 실패하면 뒤 단계는 시도하지 않는다.
#[derive(Debug, PartialEq, Default)]
pub struct HandoffReport {
    /// 대상이 일하는 중이라 맡겨 두었다. 대상이 이 세션을 기다리고 있을 수 있으므로 끝나기를 기다리지 않는다.
    pub queued: bool,
    /// 기다리는 동안 다른 단계가 이 세션에 되돌려 보낸 지시(대기열에서 꺼낸 것).
    pub returned: Vec<String>,
    /// 맡겨진 지시가 있는지 확인하지 못한 이유.
    pub inbox_error: Option<String>,
    pub sent: Option<Result<(), String>>,
    pub finished: Option<Result<(), String>>,
    pub collected: Option<Result<String, String>>,
}

impl HandoffReport {
    pub fn ok(&self) -> bool {
        self.queued || matches!(
            (&self.sent, &self.finished, &self.collected),
            (Some(Ok(())), Some(Ok(())), Some(Ok(text))) if !text.trim().is_empty()
        )
    }

    /// (표준 출력, 표준 오류) 글. 저장은 이 버전에서 하지 않는다.
    pub fn render(&self, target: &str, readonly: bool) -> (String, String) {
        if self.queued {
            return (format!("1. 전송: 맡겨 둠 ({target}) — 대상이 지금 일하는 중이라 그 일을 마치면 자동으로 전달돼요. 다시 보내지 마세요\n2. 결과는 기다리지 않아요: 이번 차례를 여기서 마치세요(대상이 이 세션을 기다리고 있을 수 있어요)\n"), String::new());
        }
        let step = |label: &str, r: &Option<Result<(), String>>, okay: &str| match r {
            Some(Ok(())) => format!("{label}: 성공 {okay}").trim_end().to_string(),
            Some(Err(e)) => format!("{label}: 실패 — {}", e.trim()),
            None => format!("{label}: 하지 않음(앞 단계 실패)"),
        };
        let collected = match &self.collected {
            Some(Ok(t)) if !t.trim().is_empty() => "3. 결과 수집: 성공(화면의 마지막 줄들이에요. 긴 답변은 앞부분이 잘렸을 수 있어요)".to_string(),
            Some(Ok(_)) => "3. 결과 수집: 실패 — 화면이 비어 있어요".to_string(),
            Some(Err(e)) => format!("3. 결과 수집: 실패 — {}", e.trim()),
            None => "3. 결과 수집: 하지 않음(앞 단계 실패)".to_string(),
        };
        let mut out = format!(
            "{}\n{}\n{}\n4. 결과 저장: 이 버전은 하지 않음\n",
            step("1. 전송", &self.sent, &format!("({target}{})", if readonly { ", 읽기 전용 안내 포함·강제 아님" } else { "" })),
            step("2. 작업 종료 확인", &self.finished, ""),
            collected
        );
        if matches!((&self.sent, &self.finished), (Some(Ok(())), Some(Err(_)))) {
            out.push_str("지시는 이미 전달됐어요. 같은 지시를 다시 보내지 말고 위 이유를 확인하세요\n");
        }
        if let Some(Ok(text)) = &self.collected {
            out.push_str("--- 결과 ---\n");
            out.push_str(text);
            out.push('\n');
        }
        if let Some(why) = &self.inbox_error {
            out.push_str(&format!("이 세션에 되돌아온 지시가 있는지 확인하지 못했어요({why}). `context`로 확인하세요\n"));
        }
        if !self.returned.is_empty() {
            out.push_str("--- 이 세션이 받은 지시(다시 전달되지 않으니 지금 이어서 하세요) ---\n");
            out.push_str(&self.returned.join("\n\n"));
            out.push('\n');
        }
        (out, String::new())
    }

    pub fn json(&self) -> String {
        let flag = |r: &Option<Result<(), String>>| matches!(r, Some(Ok(())));
        let err = |r: &Option<Result<(), String>>| r.as_ref().and_then(|r| r.as_ref().err().cloned());
        serde_json::json!({
            "sent": flag(&self.sent),
            "finished": flag(&self.finished),
            "collected": matches!(&self.collected, Some(Ok(t)) if !t.trim().is_empty()),
            "saved": false,
            "queued": self.queued,
            "returned": self.returned,
            "text": match &self.collected { Some(Ok(t)) => t.as_str(), _ => "" },
            "errors": { "send": err(&self.sent), "wait": err(&self.finished), "collect": match &self.collected { Some(Err(e)) => Some(e.clone()), _ => None } },
        })
        .to_string()
    }
}

/// 서버 응답 하나를 성공(본문) 또는 한 줄 이유로 바꾼다.
fn outcome(r: Result<(u16, String), (i32, String)>) -> Result<String, String> {
    match r {
        Ok((200, body)) => Ok(body),
        Ok((status, body)) => Err(error_text(status, &body)),
        Err((_, message)) => Err(message),
    }
}

/// 지시를 보내고(`send`), 쉴 때까지 기다리고(`wait`), 화면을 읽는다(`screen`). 기존 안전장치는 각 요청이 그대로 적용한다.
fn handoff(info: &discovery::Info, target: &str, text: &str, readonly: bool) -> HandoffReport {
    let mut report = deliver_and_wait(info, target, text, readonly);
    if matches!(report.sent, Some(Ok(()))) && !report.queued {
        match outcome(exchange(info, &Cmd::Inbox, None)) {
            Ok(b) => report.returned = returned_texts(&b),
            Err(e) => report.inbox_error = Some(e.trim().to_string()),
        }
    }
    report
}

/// `inbox` 응답의 글들.
fn returned_texts(body: &str) -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    v["texts"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn deliver_and_wait(info: &discovery::Info, target: &str, text: &str, readonly: bool) -> HandoffReport {
    let mut report = HandoffReport::default();
    // 종류 이름은 전송 직전에 한 번만 구체 id로 확정하고, 이후 wait·확인·screen은 모두 그 id로 한다(중간에 대상이 바뀌지 않게).
    let resolved = outcome(exchange(info, &Cmd::Sessions, None)).and_then(|b| {
        resolve_id(&serde_json::from_str(&b).unwrap_or_default(), target)
            .ok_or_else(|| "대상 세션을 하나로 확정하지 못해서 보내지 않았어요(id로 지정해 주세요)".to_string())
    });
    let target = match resolved {
        Ok(id) => id,
        Err(e) => {
            report.sent = Some(Err(e));
            return report;
        }
    };
    let target = target.as_str();
    let body = if readonly { format!("{READONLY_PREFIX}{text}") } else { text.to_string() };
    let send = Cmd::Send { target: target.to_string(), text: Text::Inline(body.clone()), wait: None, notify: false };
    // 업무 지시문이 담기므로 서버의 control.log에 본문을 남기지 않는다.
    let sent = outcome(exchange_with(info, &send, None, true));
    report.queued = sent.as_ref().is_ok_and(|b| serde_json::from_str::<serde_json::Value>(b).unwrap_or_default()["queued"] == true);
    report.sent = Some(sent.map(|_| ()));
    if report.queued || !matches!(report.sent, Some(Ok(()))) {
        return report;
    }
    let wait = Cmd::Wait { target: target.to_string(), idle: None, timeout: None };
    report.finished = Some(outcome(exchange(info, &wait, None)).and_then(|b| {
        let v: serde_json::Value = serde_json::from_str(&b).unwrap_or_default();
        if v.get("ended").and_then(|x| x.as_bool()) == Some(true) {
            Err("기다리는 동안 세션이 끝났어요".into())
        } else if v.get("timedOut").and_then(|x| x.as_bool()) == Some(true) {
            Err("정해진 시간 안에 출력이 멈추지 않았어요".into())
        } else {
            Ok(())
        }
    }));
    // 출력이 멈췄다고 해서 끝난 것은 아니다(승인 대기·응답 중 정지). 상태를 한 번 더 확인하고, 확인하지 못하면 미확인으로 둔다.
    if matches!(report.finished, Some(Ok(()))) {
        let check = outcome(exchange(info, &Cmd::Sessions, None))
            .map_err(|e| format!("작업 종료를 확인하지 못했어요: {}", e.trim()))
            .and_then(|b| match unfinished_reason(&serde_json::from_str(&b).unwrap_or_default(), target) {
                Some(why) => Err(why),
                None => Ok(()),
            });
        report.finished = Some(check);
    }
    if !matches!(report.finished, Some(Ok(()))) {
        return report;
    }
    let screen = Cmd::Screen { target: target.to_string(), lines: Some(200) };
    report.collected = Some(outcome(exchange(info, &screen, None)).map(|b| {
        let v: serde_json::Value = serde_json::from_str(&b).unwrap_or_default();
        v.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string()
    }));
    report
}

/// `--notify`가 등록됐으면 붙이는 안내.
fn notify_note(value: &serde_json::Value) -> &'static str {
    if value.get("notify").and_then(|v| v.as_bool()) == Some(true) { " (끝나면 알려 드려요)" } else { "" }
}

/// 지시 본문을 서버의 `control.log`에 남기지 않도록 요청 본문에 표식을 붙인다(`handoff`).
pub fn with_nolog(body: Option<String>) -> Option<String> {
    body.map(|b| match serde_json::from_str::<serde_json::Value>(&b) {
        Ok(mut v) if v.is_object() => {
            v["nolog"] = serde_json::json!(true);
            v.to_string()
        }
        _ => b,
    })
}

/// 대상(세션 id, 아니면 종류 이름: 실행 중이고 자기 자신이 아닌 것, 같은 묶음이 있으면 그쪽만)에 맞는 세션들.
fn candidates<'a>(sessions: &'a serde_json::Value, target: &str) -> Vec<&'a serde_json::Value> {
    let list = sessions.as_array().map(Vec::as_slice).unwrap_or_default();
    let text = |s: &serde_json::Value, k: &str| s.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let flag = |s: &serde_json::Value, k: &str| s.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let mut hit: Vec<&serde_json::Value> = list.iter().filter(|s| text(s, "id") == target).collect();
    if hit.is_empty() {
        hit = list.iter().filter(|s| text(s, "agent") == target && flag(s, "running") && !flag(s, "isSelf")).collect();
        if hit.iter().any(|s| flag(s, "sameGroup")) {
            hit.retain(|s| flag(s, "sameGroup"));
        }
    }
    hit
}

/// 종류 이름을 구체 세션 id로 확정한다. 정확히 하나일 때만 `Some`.
fn resolve_id(sessions: &serde_json::Value, target: &str) -> Option<String> {
    match candidates(sessions, target).as_slice() {
        [one] => one.get("id").and_then(|v| v.as_str()).map(String::from),
        _ => None,
    }
}

/// 대기 성공(출력이 멈춤)만으로는 작업이 끝났다고 볼 수 없다. 대상이 승인 대기·작업 중으로 보이면 그 이유를 돌려준다.
/// 대상은 세션 id, 아니면 종류 이름(실행 중이고 자기 자신이 아닌 것, 같은 묶음이 있으면 그쪽만).
pub fn unfinished_reason(sessions: &serde_json::Value, target: &str) -> Option<String> {
    let text = |s: &serde_json::Value, k: &str| s.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let hit = candidates(sessions, target);
    // 대상을 못 찾거나 상태가 idle이 아니면(알 수 없음 포함) 종료 미확인이다. 보내기 전에 idle이어야 하므로 알 수 없음은 비정상이다.
    if hit.is_empty() {
        return Some("대상 세션을 찾지 못해서 작업 종료를 확인하지 못했어요".to_string());
    }
    hit.iter().find_map(|s| match text(s, "state").as_str() {
        "idle" => None,
        "waiting" => Some("대상이 승인을 기다리고 있어서 작업 종료를 확인하지 못했어요(직접 확인해 주세요)".to_string()),
        "working" => Some("대상이 아직 작업 중으로 보여서 작업 종료를 확인하지 못했어요".to_string()),
        _ => Some("대상 상태를 알 수 없어서 작업 종료를 확인하지 못했어요".to_string()),
    })
}

fn exchange(
    info: &discovery::Info,
    cmd: &Cmd,
    text: Option<&str>,
) -> Result<(u16, String), (i32, String)> {
    exchange_with(info, cmd, text, false)
}

fn exchange_with(
    info: &discovery::Info,
    cmd: &Cmd,
    text: Option<&str>,
    nolog: bool,
) -> Result<(u16, String), (i32, String)> {
    let not_running = || (2, "Lmux가 실행 중이 아니에요 (서버에 접속하지 못했어요)".to_string());
    let (method, path, body) = request_for(cmd, text);
    let body = if nolog { with_nolog(body) } else { body };
    let addr = SocketAddr::from(([127, 0, 0, 1], info.port));
    let mut stream =
        TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|_| not_running())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(read_timeout_secs(cmd))));
    let body = body.unwrap_or_default();
    let caller = std::env::var("LMUX_SESSION_ID")
        .ok()
        .filter(|s| !s.is_empty())
        .map(|s| format!("X-Lmux-Session: {s}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\n{caller}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        info.port,
        info.token,
        body.len()
    );
    stream.write_all(request.as_bytes()).map_err(|_| not_running())?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| (1, format!("서버 응답을 기다리다 실패했어요: {e}")))?;
    parse_response(&raw).ok_or((1, "서버 응답을 읽지 못했어요".to_string()))
}

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let parsed = match parse(&args) {
        Ok(p) => p,
        Err(message) => {
            eprintln!("{message}\n\n{USAGE}");
            return 1;
        }
    };
    if parsed.cmd == Cmd::Help {
        print!("{USAGE}");
        return 0;
    }
    let Some(dir) = data_dir(&|k| std::env::var(k).ok()) else {
        eprintln!("데이터 폴더를 찾을 수 없어요");
        return 2;
    };
    let info = match connect_info(&dir) {
        Ok(info) => info,
        Err((code, message)) => {
            eprintln!("{message}");
            return code;
        }
    };
    let stdin_text = if matches!(parsed.cmd, Cmd::Send { text: Text::Stdin, .. } | Cmd::Spawn { prompt: Some(Text::Stdin), .. } | Cmd::Handoff { text: Text::Stdin, .. }) {
        let mut buf = String::new();
        if std::io::stdin().read_to_string(&mut buf).is_err() {
            eprintln!("표준입력을 읽지 못했어요");
            return 1;
        }
        Some(buf)
    } else {
        None
    };
    if let Cmd::Handoff { target, text, readonly } = &parsed.cmd {
        let body = match text {
            Text::Inline(s) => s.as_str(),
            Text::Stdin => stdin_text.as_deref().unwrap_or(""),
        };
        let report = handoff(&info, target, body, *readonly);
        if parsed.json {
            println!("{}", report.json());
        } else {
            let (out, err) = report.render(target, *readonly);
            print!("{out}");
            eprint!("{err}");
        }
        return if report.ok() { 0 } else { 1 };
    }
    match exchange(&info, &parsed.cmd, stdin_text.as_deref()) {
        Ok((status, body)) => {
            let (code, out, err) = render(&parsed.cmd, status, &body, parsed.json);
            print!("{out}");
            eprint!("{err}");
            code
        }
        Err((code, message)) => {
            eprintln!("{message}");
            code
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn args(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    fn cmd(s: &[&str]) -> Cmd {
        parse(&args(s)).unwrap().cmd
    }

    #[test]
    fn parses_all_commands_and_flags() {
        assert_eq!(cmd(&["sessions"]), Cmd::Sessions);
        assert_eq!(cmd(&["help"]), Cmd::Help);
        assert_eq!(cmd(&[]), Cmd::Help, "인자가 없으면 도움말");
        assert_eq!(cmd(&["screen", "codex"]), Cmd::Screen { target: "codex".into(), lines: None });
        assert_eq!(
            cmd(&["screen", "s2", "--lines", "80"]),
            Cmd::Screen { target: "s2".into(), lines: Some(80) }
        );
        assert_eq!(
            cmd(&["send", "codex", "검증해 줘", "--wait", "30"]),
            Cmd::Send { target: "codex".into(), text: Text::Inline("검증해 줘".into()), wait: Some(30), notify: false }
        );
        // 플래그가 앞에 와도 된다.
        assert_eq!(
            cmd(&["send", "--wait", "5", "s2", "hi"]),
            Cmd::Send { target: "s2".into(), text: Text::Inline("hi".into()), wait: Some(5), notify: false }
        );
        assert_eq!(
            cmd(&["wait", "codex", "--idle", "3", "--timeout", "60"]),
            Cmd::Wait { target: "codex".into(), idle: Some(3), timeout: Some(60) }
        );
        assert_eq!(
            cmd(&["spawn", "codex", "--project", "lmux"]),
            Cmd::Spawn { agent: "codex".into(), project: Some("lmux".into()), prompt: None, wait: None, notify: false }
        );
        assert_eq!(cmd(&["spawn", "claude"]), Cmd::Spawn { agent: "claude".into(), project: None, prompt: None, wait: None, notify: false });
        assert!(parse(&args(&["sessions", "--json"])).unwrap().json);
        assert!(!parse(&args(&["sessions"])).unwrap().json);
    }

    #[test]
    fn send_dash_means_stdin() {
        assert_eq!(
            cmd(&["send", "codex", "-"]),
            Cmd::Send { target: "codex".into(), text: Text::Stdin, wait: None, notify: false }
        );
    }

    #[test]
    fn bad_input_is_an_error_with_a_korean_reason() {
        for bad in [
            &["bogus"][..],
            &["screen"],
            &["send", "codex"],
            &["send", "codex", "hi", "extra"],
            &["screen", "codex", "--lines", "abc"],
            &["wait", "codex", "--timeout"],
            &["screen", "co/dex"],
            &["screen", "../x"],
            &["spawn"],
            &["sessions", "--nope"],
            &["screen", "codex", "--notify"],
            &["wait", "codex", "--prompt", "x"],
            &["spawn", "codex", "--prompt"],
        ] {
            let err = parse(&args(bad)).unwrap_err();
            assert!(!err.is_empty(), "{bad:?}");
        }
    }

    #[test]
    fn builds_requests_for_every_command() {
        let (m, p, b) = request_for(&Cmd::Sessions, None);
        assert_eq!((m, p.as_str(), b), ("GET", "/v1/sessions", None));
        let (m, p, _) = request_for(&Cmd::Screen { target: "codex".into(), lines: Some(80) }, None);
        assert_eq!((m, p.as_str()), ("GET", "/v1/sessions/codex/screen?lines=80"));
        let (_, p, _) = request_for(&Cmd::Screen { target: "s2".into(), lines: None }, None);
        assert_eq!(p, "/v1/sessions/s2/screen");
        let (m, p, b) = request_for(
            &Cmd::Send { target: "s2".into(), text: Text::Stdin, wait: Some(9), notify: true },
            Some("한글 \"따옴표\"\n줄"),
        );
        assert_eq!((m, p.as_str()), ("POST", "/v1/sessions/s2/send"));
        let v: serde_json::Value = serde_json::from_str(&b.unwrap()).unwrap();
        assert_eq!(v["text"], "한글 \"따옴표\"\n줄");
        assert_eq!(v["wait"], 9);
        assert_eq!(v["notify"], true);
        let (_, p, _) = request_for(&Cmd::Wait { target: "s2".into(), idle: Some(3), timeout: Some(60) }, None);
        assert_eq!(p, "/v1/sessions/s2/wait?idle=3&timeout=60");
        let (_, p, _) = request_for(&Cmd::Wait { target: "s2".into(), idle: None, timeout: None }, None);
        assert_eq!(p, "/v1/sessions/s2/wait");
        let (m, p, b) = request_for(&Cmd::Spawn { agent: "codex".into(), project: Some("lmux".into()), prompt: None, wait: None, notify: false }, None);
        assert_eq!((m, p.as_str()), ("POST", "/v1/spawn"));
        let v: serde_json::Value = serde_json::from_str(&b.unwrap()).unwrap();
        assert_eq!((v["agent"].as_str(), v["project"].as_str()), (Some("codex"), Some("lmux")));
    }

    #[test]
    fn read_timeout_covers_the_wait_the_server_will_do() {
        assert_eq!(read_timeout_secs(&Cmd::Sessions), 30);
        assert_eq!(read_timeout_secs(&Cmd::Wait { target: "x".into(), idle: None, timeout: None }), 600 + 30);
        assert_eq!(read_timeout_secs(&Cmd::Wait { target: "x".into(), idle: None, timeout: Some(60) }), 90);
        assert_eq!(
            read_timeout_secs(&Cmd::Send { target: "x".into(), text: Text::Stdin, wait: Some(100), notify: false }),
            130
        );
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Temp {
            let dir = std::env::temp_dir().join(format!("lmuxctl-{name}-{}", std::process::id()));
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

    #[test]
    fn missing_or_stale_control_file_exits_2_with_the_message() {
        let t = Temp::new("c");
        let (code, msg) = connect_info(&t.0).unwrap_err();
        assert_eq!(code, 2);
        assert!(msg.contains("Lmux가 실행 중이 아니에요"), "{msg}");
        // 죽은 프로세스의 낡은 파일.
        let mut child = std::process::Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        std::fs::write(
            discovery::path(&t.0),
            format!(r#"{{"port":1,"token":"t","pid":{pid}}}"#),
        )
        .unwrap();
        assert_eq!(connect_info(&t.0).unwrap_err().0, 2);
        // 살아 있는 파일.
        discovery::write(&t.0, 5555, "tok").unwrap();
        assert_eq!(connect_info(&t.0).unwrap().port, 5555);
    }

    #[test]
    fn data_dir_prefers_the_env_var_then_appdata() {
        let env = |k: &str| match k {
            "LMUX_DATA_DIR" => Some("D:\\data".to_string()),
            "APPDATA" => Some("C:\\Users\\x\\AppData\\Roaming".to_string()),
            _ => None,
        };
        assert_eq!(data_dir(&env), Some(PathBuf::from("D:\\data")));
        let env = |k: &str| (k == "APPDATA").then(|| "C:\\Users\\x\\AppData\\Roaming".to_string());
        assert_eq!(
            data_dir(&env),
            Some(PathBuf::from("C:\\Users\\x\\AppData\\Roaming").join("io.github.lmux.app"))
        );
        assert_eq!(data_dir(&|_| None), None);
    }

    #[test]
    fn parses_http_responses() {
        let raw = b"HTTP/1.1 409 Conflict\r\nContent-Type: application/json\r\n\r\n{\"error\":\"x\"}";
        assert_eq!(parse_response(raw), Some((409, "{\"error\":\"x\"}".to_string())));
        assert_eq!(parse_response(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"), Some((404, String::new())));
        assert_eq!(parse_response(b"garbage"), None);
    }

    const LIST: &str = r#"[
      {"id":"s1","name":"Claude 작업","project":"lmux","projectPath":"C:\\lmux","agent":"claude","shell":"cmd","running":true,"place":"1번 패널","state":"working","idleSec":0,"isSelf":true,"group":"검증팀","sameGroup":true},
      {"id":"s2","name":"Codex (자동)","project":"lmux","projectPath":"C:\\lmux","agent":"codex","shell":"cmd","running":true,"place":"숨김","state":"idle","idleSec":12,"isSelf":false,"group":"검증팀","sameGroup":true},
      {"id":"s3","name":"Codex (다른 묶음)","project":"lmux","projectPath":"C:\\lmux","agent":"codex","shell":"cmd","running":true,"place":"숨김","state":"idle","idleSec":5,"isSelf":false,"group":"딴 묶음","sameGroup":false},
      {"id":"s4","name":"Codex (단독)","project":"lmux","projectPath":"C:\\lmux","agent":"codex","shell":"cmd","running":true,"place":"숨김","state":"idle","idleSec":7,"isSelf":false}]"#;

    #[test]
    fn a_kind_name_resolves_to_one_session_id_or_nothing() {
        let list: serde_json::Value = serde_json::from_str(LIST).unwrap();
        assert_eq!(resolve_id(&list, "codex").as_deref(), Some("s2"), "같은 묶음이 우선");
        assert_eq!(resolve_id(&list, "s3").as_deref(), Some("s3"));
        assert_eq!(resolve_id(&list, "claude"), None, "자기 자신뿐이면 확정 못 함");
        let two: serde_json::Value = serde_json::from_str(
            r#"[{"id":"a","agent":"codex","running":true},{"id":"b","agent":"codex","running":true}]"#,
        )
        .unwrap();
        assert_eq!(resolve_id(&two, "codex"), None, "둘 이상이면 확정 못 함");
    }

    #[test]
    fn json_flag_prints_the_raw_body() {
        let (code, out, err) = render(&Cmd::Sessions, 200, LIST, true);
        assert_eq!((code, out.trim_end(), err.as_str()), (0, LIST, ""));
    }

    #[test]
    fn sessions_are_listed_for_humans_with_self_marked() {
        let (code, out, _) = render(&Cmd::Sessions, 200, LIST, false);
        assert_eq!(code, 0);
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines[0].contains("id") && lines[0].contains("상태"), "{out}");
        assert!(lines.iter().any(|l| l.contains("s1") && l.contains("claude") && l.contains("working") && l.contains("(나)")), "{out}");
        assert!(lines.iter().any(|l| l.contains("s2") && l.contains("codex") && l.contains("idle") && l.contains("숨김")), "{out}");
    }

    #[test]
    fn group_membership_is_shown_for_same_other_and_no_group() {
        let (_, out, _) = render(&Cmd::Sessions, 200, LIST, false);
        let line = |id: &str| out.lines().find(|l| l.starts_with(id)).unwrap().to_string();
        assert!(line("s2").contains("[같은 묶음: 검증팀]"), "{out}");
        assert!(line("s3").contains("[묶음: 딴 묶음]") && !line("s3").contains("같은 묶음"), "{out}");
        assert!(!line("s4").contains("묶음"), "묶음 없는 세션에는 표시가 없다: {out}");
    }

    #[test]
    fn rejections_exit_1_and_list_candidates() {
        let body = r#"{"error":"codex 세션이 2개예요. id로 지정해 주세요","candidates":[{"id":"s2","name":"a","project":"lmux","agent":"codex","state":"idle","place":"숨김","idleSec":3,"isSelf":false,"running":true,"shell":"cmd","projectPath":"C:\\lmux"},{"id":"s3","name":"b","project":"lmux","agent":"codex","state":"working","place":"2번 패널","idleSec":0,"isSelf":false,"running":true,"shell":"cmd","projectPath":"C:\\lmux"}]}"#;
        let (code, out, err) = render(&Cmd::Sessions, 409, body, false);
        assert_eq!((code, out.as_str()), (1, ""));
        assert!(err.contains("2개예요") && err.contains("s2") && err.contains("s3"), "{err}");
        // 본문이 없는 404는 인증 실패로 보고 종료 코드 2.
        let (code, _, err) = render(&Cmd::Sessions, 404, "", false);
        assert_eq!(code, 2);
        assert!(err.contains("인증"), "{err}");
    }

    #[test]
    fn screen_send_wait_and_spawn_results_are_readable() {
        let (_, out, _) = render(&Cmd::Screen { target: "s2".into(), lines: None }, 200, r#"{"text":"화면\n글자"}"#, false);
        assert_eq!(out, "화면\n글자\n");
        let (_, out, _) = render(&Cmd::Send { target: "s2".into(), text: Text::Stdin, wait: None, notify: false }, 200, r#"{"ok":true}"#, false);
        assert!(out.contains("보냈어요"), "{out}");
        let w = |body: &str| render(&Cmd::Wait { target: "s2".into(), idle: None, timeout: None }, 200, body, false).1;
        assert!(w(r#"{"ended":false,"timedOut":false}"#).contains("멈췄어요"));
        assert!(w(r#"{"ended":true,"timedOut":false}"#).contains("끝났어요"));
        assert!(w(r#"{"ended":false,"timedOut":true}"#).contains("시간 안에"));
        let one = r#"{"id":"s9","name":"Codex (자동)","project":"lmux","projectPath":"C:\\lmux","agent":"codex","shell":"cmd","running":true,"place":"숨김","state":"idle","idleSec":0,"isSelf":false}"#;
        let (_, out, _) = render(&Cmd::Spawn { agent: "codex".into(), project: None, prompt: None, wait: None, notify: false }, 200, one, false);
        assert!(out.contains("s9") && out.contains("숨김"), "{out}");
    }

    /// 가짜 서버로 실제 소켓 왕복을 확인한다: 헤더(토큰·호출자)와 본문이 맞게 가고 응답을 받는다.
    #[test]
    fn exchange_sends_token_caller_and_body_over_a_real_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = vec![0u8; 8192];
            let n = s.read(&mut buf).unwrap();
            let got = String::from_utf8_lossy(&buf[..n]).into_owned();
            let body = r#"{"ok":true}"#;
            write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            got
        });
        let info = discovery::Info { port, token: "tok-1".into(), pid: std::process::id() };
        // SAFETY: 이 테스트만 이 변수를 읽고 쓴다.
        unsafe { std::env::set_var("LMUX_SESSION_ID", "s7") };
        let cmd = Cmd::Send { target: "codex".into(), text: Text::Stdin, wait: None, notify: false };
        let (status, body) = exchange(&info, &cmd, Some("안녕")).unwrap();
        assert_eq!((status, body.as_str()), (200, r#"{"ok":true}"#));
        let got = server.join().unwrap();
        assert!(got.starts_with("POST /v1/sessions/codex/send HTTP/1.1"), "{got}");
        assert!(got.contains("Authorization: Bearer tok-1"), "{got}");
        assert!(got.contains("X-Lmux-Session: s7"), "{got}");
        assert!(got.contains("안녕"), "{got}");
    }

    #[test]
    fn exchange_to_a_closed_port_is_exit_2() {
        // 임시 포트를 받아 놓아주면 함께 도는 다른 시험이 그 번호를 집어 갈 수 있어, 자동 배정되지 않는 1번 포트를 쓴다.
        let info = discovery::Info { port: 1, token: "t".into(), pid: std::process::id() };
        let (code, msg) = exchange(&info, &Cmd::Sessions, None).unwrap_err();
        assert_eq!(code, 2);
        assert!(msg.contains("Lmux가 실행 중이 아니에요"), "{msg}");
    }

    /// 스킬 파일(Claude가 읽는 사용법)과 `lmuxctl help`의 명령 목록이 어긋나지 않게 한다.
    #[test]
    fn help_lists_every_command_in_the_skill() {
        const SKILL: &str = include_str!("../../../skills/lmux-cli/SKILL.md");
        let commands: Vec<&str> = USAGE
            .lines()
            .filter_map(|l| l.trim_start().strip_prefix("lmuxctl "))
            .filter_map(|rest| rest.split_whitespace().next())
            // 첫 줄 제목("lmuxctl — …")은 명령이 아니다.
            .filter(|word| word.chars().all(|c| c.is_ascii_lowercase()))
            .collect();
        assert_eq!(commands, vec!["sessions", "screen", "send", "wait", "spawn", "step", "guide", "context", "lessons", "handoff", "help"]);
        for c in &commands {
            assert!(SKILL.contains(&format!("lmuxctl {c}")), "스킬 파일에 `lmuxctl {c}`가 없어요");
        }
        // 안전 수칙이 빠지지 않게 한다.
        for must in ["승인", "wait", "spawn", "자기 자신", "WSL"] {
            assert!(SKILL.contains(must), "스킬 파일에 `{must}` 설명이 없어요");
        }
    }

    #[test]
    fn spawn_takes_a_first_prompt_wait_and_notify() {
        assert_eq!(
            cmd(&["spawn", "codex", "--prompt", "검증해 줘", "--notify", "--wait", "90"]),
            Cmd::Spawn { agent: "codex".into(), project: None, prompt: Some(Text::Inline("검증해 줘".into())), wait: Some(90), notify: true }
        );
        assert_eq!(
            cmd(&["spawn", "claude", "--prompt", "-"]),
            Cmd::Spawn { agent: "claude".into(), project: None, prompt: Some(Text::Stdin), wait: None, notify: false }
        );
        assert_eq!(
            cmd(&["send", "codex", "hi", "--notify"]),
            Cmd::Send { target: "codex".into(), text: Text::Inline("hi".into()), wait: None, notify: true }
        );
        let spawn = Cmd::Spawn { agent: "codex".into(), project: None, prompt: Some(Text::Stdin), wait: None, notify: true };
        let (_, _, b) = request_for(&spawn, Some("여러 줄\n지시"));
        let v: serde_json::Value = serde_json::from_str(&b.unwrap()).unwrap();
        assert_eq!((v["prompt"].as_str(), v["notify"].as_bool()), (Some("여러 줄\n지시"), Some(true)));
        assert_eq!(read_timeout_secs(&spawn), 90, "실행 중인 세션에 보낼 때 서버가 기본 60초 기다린다");
    }

    #[test]
    fn spawn_and_send_results_say_how_the_prompt_went_and_warn_about_notify() {
        let spawn = Cmd::Spawn { agent: "codex".into(), project: None, prompt: Some(Text::Stdin), wait: None, notify: true };
        let body = r#"{"id":"s9","agent":"codex","running":true,"place":"숨김","state":"working","name":"Codex (자동)","project":"lmux","prompt":"first","notify":true}"#;
        let (code, out, err) = render(&spawn, 200, body, false);
        assert_eq!((code, err.as_str()), (0, ""));
        assert!(out.contains("s9") && out.contains("시작 인자") && out.contains("알려 드려요"), "{out}");
        let body = r#"{"id":"s2","agent":"codex","prompt":"sent","notify":false,"warning":"호출한 세션을 알 수 없어요"}"#;
        let (code, out, err) = render(&spawn, 200, body, false);
        assert_eq!(code, 0, "지시는 전했으니 성공");
        assert!(out.contains("보냈어요") && !out.contains("알려 드려요"), "{out}");
        assert!(err.contains("경고") && err.contains("알 수 없어요"), "{err}");
    }

    #[test]
    fn parses_workflow_commands() {
        assert_eq!(cmd(&["step", "3"]), Cmd::Step { no: 3, done: false });
        assert_eq!(cmd(&["step", "3", "done"]), Cmd::Step { no: 3, done: true });
        assert_eq!(cmd(&["guide"]), Cmd::Guide);
        assert_eq!(cmd(&["context"]), Cmd::Context);
        assert!(parse(&args(&["context", "x"])).is_err());
        assert_eq!(cmd(&["lessons"]), Cmd::Lessons);
        for bad in [&["step"][..], &["step", "0"], &["step", "x"], &["step", "-1"], &["step", "2", "undone"], &["step", "2", "done", "x"], &["guide", "x"], &["lessons", "x"]] {
            assert!(parse(&args(bad)).is_err(), "{bad:?}");
        }
        assert_eq!(
            cmd(&["handoff", "codex", "검증해", "--readonly"]),
            Cmd::Handoff { target: "codex".into(), text: Text::Inline("검증해".into()), readonly: true }
        );
        assert_eq!(cmd(&["handoff", "codex", "-"]), Cmd::Handoff { target: "codex".into(), text: Text::Stdin, readonly: false });
        assert!(parse(&args(&["handoff", "codex"])).is_err());
        assert!(parse(&args(&["send", "codex", "x", "--readonly"])).is_err(), "--readonly는 handoff 전용");
    }

    #[test]
    fn workflow_requests_and_rendering() {
        assert_eq!(
            request_for(&Cmd::Step { no: 2, done: true }, None),
            ("POST", "/v1/workflow/step".to_string(), Some(r#"{"done":true,"no":2}"#.to_string()))
        );
        assert_eq!(request_for(&Cmd::Guide, None).1, "/v1/workflow/guide");
        assert_eq!(request_for(&Cmd::Context, None).1, "/v1/workflow/context");
        let (_, out, _) = render(&Cmd::Context, 200, r#"{"text":"지금 할 단계: 1"}"#, false);
        assert_eq!(out, "지금 할 단계: 1\n");
        assert_eq!(request_for(&Cmd::Lessons, None).1, "/v1/workflow/lessons");
        let (code, out, _) = render(&Cmd::Step { no: 1, done: false }, 200, r#"{"ok":true,"message":"단계 1 시작 기록"}"#, false);
        assert_eq!((code, out.as_str()), (0, "단계 1 시작 기록\n"));
        let (code, out, err) = render(&Cmd::Step { no: 1, done: false }, 409, r#"{"error":"⚠ 3회차까지 반복했어요"}"#, false);
        assert_eq!((code, out.as_str(), err.trim()), (1, "", "⚠ 3회차까지 반복했어요"));
        let (_, out, _) = render(&Cmd::Guide, 200, r#"{"text":"안내"}"#, false);
        assert_eq!(out, "안내\n");
        let (_, out, _) = render(&Cmd::Lessons, 200, r#"{"enabled":true,"note":null,"count":2,"rules":["[전체] a → b","[프로젝트] c"]}"#, false);
        assert_eq!(out, "1. [전체] a → b\n2. [프로젝트] c\n");
        let (_, out, _) = render(&Cmd::Lessons, 200, r#"{"enabled":true,"note":null,"count":0,"rules":[]}"#, false);
        assert_eq!(out, "(승인된 규칙 0건)\n");
        let (_, out, _) = render(&Cmd::Lessons, 200, r#"{"enabled":false,"note":"이 묶음은 실수 기록 전달을 껐어요","count":0,"rules":[]}"#, false);
        assert_eq!(out, "이 묶음은 실수 기록 전달을 껐어요\n");
        let (code, _, err) = render(&Cmd::Step { no: 1, done: false }, 400, r#"{"error":"이 명령은 Lmux 세션 안에서만 쓸 수 있어요"}"#, false);
        assert_eq!(code, 1);
        assert!(err.contains("세션 안에서만"));
    }

    #[test]
    fn handoff_marks_the_request_unlogged_and_idle_alone_is_not_completion() {
        let body = with_nolog(Some(r#"{"text":"지시"}"#.into())).unwrap();
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!((v["nolog"].as_bool(), v["text"].as_str()), (Some(true), Some("지시")));
        assert_eq!(with_nolog(None), None);
        let s = |id: &str, state: &str, same: bool| serde_json::json!({"id": id, "agent": "codex", "running": true, "isSelf": false, "sameGroup": same, "state": state});
        let list = serde_json::json!([s("s1", "idle", false), s("s2", "waiting", false), s("s3", "idle", true)]);
        assert!(unfinished_reason(&list, "s2").unwrap().contains("승인"));
        assert!(unfinished_reason(&list, "s1").is_none());
        assert!(unfinished_reason(&list, "codex").is_none(), "같은 묶음의 s3만 본다");
        let busy = serde_json::json!([s("s4", "working", false)]);
        assert!(unfinished_reason(&busy, "codex").unwrap().contains("작업 중"));
        assert!(unfinished_reason(&serde_json::json!([]), "s9").unwrap().contains("찾지 못"), "대상 미발견은 미확인");
        assert!(unfinished_reason(&serde_json::json!([s("s5", "unknown", false)]), "s5").unwrap().contains("알 수 없"));
    }

    #[test]
    fn a_kept_handoff_ends_the_turn_and_returned_instructions_are_shown() {
        let kept = HandoffReport { queued: true, sent: Some(Ok(())), ..Default::default() };
        assert!(kept.ok());
        let (out, _) = kept.render("s8", false);
        assert!(out.contains("맡겨 둠 (s8)") && out.contains("여기서 마치세요") && !out.contains("실패"), "{out}");
        let back = HandoffReport { sent: Some(Ok(())), returned: returned_texts(r#"{"texts":["1단계를 다시"]}"#), ..Default::default() };
        assert!(back.render("s9", false).0.contains("지금 이어서 하세요) ---\n1단계를 다시"));
        assert_eq!(returned_texts("{}"), Vec::<String>::new());
        assert_eq!(request_for(&Cmd::Inbox, None), ("POST", "/v1/workflow/inbox".to_string(), None));
    }

    #[test]
    fn handoff_report_has_four_separate_stages_and_never_claims_success_early() {
        let ok = HandoffReport { sent: Some(Ok(())), finished: Some(Ok(())), collected: Some(Ok("답변\n".into())), ..Default::default() };
        assert!(ok.ok());
        let (out, _) = ok.render("codex", true);
        assert!(out.contains("1. 전송: 성공 (codex, 읽기 전용 안내 포함·강제 아님)"));
        assert!(out.contains("2. 작업 종료 확인: 성공"));
        assert!(out.contains("3. 결과 수집: 성공"));
        assert!(out.contains("4. 결과 저장: 이 버전은 하지 않음"));
        assert!(out.contains("--- 결과 ---\n답변"));
        let sent_fail = HandoffReport { sent: Some(Err("승인 대기 중이에요".into())), ..Default::default() };
        assert!(!sent_fail.ok());
        let (out, _) = sent_fail.render("codex", false);
        assert!(out.contains("1. 전송: 실패 — 승인 대기 중이에요") && out.contains("2. 작업 종료 확인: 하지 않음") && out.contains("3. 결과 수집: 하지 않음"));
        // 종료 확인 실패(시간 초과)면 수집하지 않고 실패
        let slow = HandoffReport { sent: Some(Ok(())), finished: Some(Err("시간 초과".into())), ..Default::default() };
        assert!(!slow.ok());
        // 이미 전달된 지시를 에이전트가 실패로 알고 다시 보내지 않게 알린다. 전송이 실패했거나 다 끝났으면 붙이지 않는다.
        assert!(slow.render("s2", false).0.contains("다시 보내지 말고"));
        assert!(!out.contains("다시 보내지 말고") && !ok.render("s2", false).0.contains("다시 보내지 말고"));
        // 화면이 비면 수집 실패
        let empty = HandoffReport { sent: Some(Ok(())), finished: Some(Ok(())), collected: Some(Ok("  ".into())), ..Default::default() };
        assert!(!empty.ok());
        assert!(empty.render("x", false).0.contains("3. 결과 수집: 실패"));
        let v: serde_json::Value = serde_json::from_str(&ok.json()).unwrap();
        assert_eq!((v["sent"].as_bool(), v["finished"].as_bool(), v["collected"].as_bool(), v["saved"].as_bool()), (Some(true), Some(true), Some(true), Some(false)));
    }
}
