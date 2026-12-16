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
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--json" => json = true,
            "--help" | "-h" => help = true,
            "--notify" => notify = true,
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
        other => return Err(format!("알 수 없는 명령이에요: {other}")),
    };
    if let Some((name, _)) = flags.iter().find(|(k, _)| !used.contains(&k.as_str())) {
        return Err(format!("{name} 옵션은 이 명령에서 쓸 수 없어요"));
    }
    if notify && !matches!(cmd, Cmd::Send { .. } | Cmd::Spawn { .. }) {
        return Err("--notify 옵션은 send·spawn에서만 쓸 수 있어요".into());
    }
    Ok(Parsed { cmd, json })
}

/// 요청: (메서드, 경로, 본문). `text`는 표준입력에서 읽은 지시(`Text::Stdin`일 때).
pub fn request_for(cmd: &Cmd, text: Option<&str>) -> (&'static str, String, Option<String>) {
    match cmd {
        Cmd::Sessions | Cmd::Help => ("GET", "/v1/sessions".into(), None),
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

/// `--notify`가 등록됐으면 붙이는 안내.
fn notify_note(value: &serde_json::Value) -> &'static str {
    if value.get("notify").and_then(|v| v.as_bool()) == Some(true) { " (끝나면 알려 드려요)" } else { "" }
}

fn exchange(
    info: &discovery::Info,
    cmd: &Cmd,
    text: Option<&str>,
) -> Result<(u16, String), (i32, String)> {
    let not_running = || (2, "Lmux가 실행 중이 아니에요 (서버에 접속하지 못했어요)".to_string());
    let (method, path, body) = request_for(cmd, text);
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
    let stdin_text = if matches!(parsed.cmd, Cmd::Send { text: Text::Stdin, .. } | Cmd::Spawn { prompt: Some(Text::Stdin), .. }) {
        let mut buf = String::new();
        if std::io::stdin().read_to_string(&mut buf).is_err() {
            eprintln!("표준입력을 읽지 못했어요");
            return 1;
        }
        Some(buf)
    } else {
        None
    };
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
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let info = discovery::Info { port, token: "t".into(), pid: std::process::id() };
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
        assert_eq!(commands, vec!["sessions", "screen", "send", "wait", "spawn", "help"]);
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
}
