//! 제어 서버. 127.0.0.1 전용이고 모든 요청에 Bearer 토큰이 필요하다.

use super::api::{ApiError, ControlApi, Sent};
use serde::Deserialize;
use std::io::{self, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tiny_http::{Header, Method, Request, Response, Server};

/// 요청 본문 상한.
pub const MAX_BODY: usize = 64 * 1024;
pub const DEFAULT_LINES: usize = 40;
pub const MAX_LINES: usize = 200;
pub const DEFAULT_IDLE_SEC: u64 = 5;
pub const DEFAULT_TIMEOUT_SEC: u64 = 600;
pub const MAX_TIMEOUT_SEC: u64 = 1800;
/// 인증을 통과한 요청을 동시에 처리하는 최대 수.
pub const MAX_INFLIGHT: usize = 16;

/// 모든 요청 스레드가 함께 쓰는 서버 상태.
struct Guard {
    token: String,
    stopping: AtomicBool,
    inflight: AtomicUsize,
}

/// 처리 중인 요청 수를 세고, 끝나면(패닉 포함) 줄인다.
struct Inflight<'a>(&'a AtomicUsize);

impl Drop for Inflight<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub struct ControlServer {
    port: u16,
    guard: Arc<Guard>,
}

impl ControlServer {
    /// 임의 포트에서 시작한다. `token`이 없는 요청은 404로 거절한다.
    pub fn start(token: String, api: Arc<dyn ControlApi>) -> io::Result<ControlServer> {
        let server = Server::http("127.0.0.1:0").map_err(|e| io::Error::other(e.to_string()))?;
        let port = server
            .server_addr()
            .to_ip()
            .ok_or_else(|| io::Error::other("expected IP listen addr"))?
            .port();
        let guard = Arc::new(Guard {
            token,
            stopping: AtomicBool::new(false),
            inflight: AtomicUsize::new(0),
        });
        let shared = Arc::clone(&guard);
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let api = Arc::clone(&api);
                let guard = Arc::clone(&shared);
                // 오래 기다리는 요청(wait)이 다른 요청을 막지 않게 요청마다 스레드를 쓴다.
                // 동시에 처리하는 수는 `route`가 인증 뒤에 제한한다.
                std::thread::spawn(move || handle(request, &guard, &*api));
            }
        });
        Ok(ControlServer { port, guard })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// 앱을 끄는 중: 인증된 요청도 503으로 거절한다.
    pub fn stop_accepting(&self) {
        self.guard.stopping.store(true, Ordering::SeqCst);
    }
}

#[derive(Deserialize)]
struct SendBody {
    text: String,
    wait: Option<u64>,
    /// 대상이 끝나면 호출한 세션에 알린다.
    #[serde(default)]
    notify: bool,
    /// 참이면 지시 본문을 `control.log`에 남기지 않는다(`handoff`).
    #[serde(default)]
    nolog: bool,
}

#[derive(Deserialize)]
struct StepBody {
    no: usize,
    #[serde(default)]
    done: bool,
}

#[derive(Deserialize)]
struct SpawnBody {
    agent: String,
    project: Option<String>,
    /// 첫 지시.
    prompt: Option<String>,
    /// 이미 실행 중인 세션에 첫 지시를 보낼 때 쉬기를 기다리는 최대 초.
    wait: Option<u64>,
    #[serde(default)]
    notify: bool,
}



fn handle(mut request: Request, guard: &Guard, api: &dyn ControlApi) {
    let (status, body) = route(&mut request, guard, api);
    let mut response = Response::from_string(body).with_status_code(status);
    if let Ok(h) = Header::from_bytes("Content-Type", "application/json; charset=utf-8") {
        response.add_header(h);
    }
    let _ = request.respond(response);
}

fn header(request: &Request, name: &'static str) -> Option<String> {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str().to_string())
}

/// 길이가 같으면 모든 바이트를 비교해 시간이 내용에 따라 달라지지 않게 한다.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn json(status: u16, value: serde_json::Value) -> (u16, String) {
    (status, value.to_string())
}

fn error(e: ApiError) -> (u16, String) {
    json(
        e.status,
        serde_json::json!({"error": e.message, "candidates": e.candidates}),
    )
}

fn query<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}

fn read_body(request: &mut Request) -> Result<Vec<u8>, (u16, String)> {
    if request.body_length().is_some_and(|l| l > MAX_BODY) {
        return Err(json(413, serde_json::json!({"error": "요청이 너무 커요"})));
    }
    let mut body = Vec::new();
    if request
        .as_reader()
        .take(MAX_BODY as u64 + 1)
        .read_to_end(&mut body)
        .is_err()
    {
        return Err(json(500, serde_json::json!({"error": "요청을 읽지 못했어요"})));
    }
    if body.len() > MAX_BODY {
        return Err(json(413, serde_json::json!({"error": "요청이 너무 커요"})));
    }
    Ok(body)
}

fn route(request: &mut Request, guard: &Guard, api: &dyn ControlApi) -> (u16, String) {
    let bearer = header(request, "Authorization");
    let authorized = bearer
        .as_deref()
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| same(t.as_bytes(), guard.token.as_bytes()));
    if !authorized {
        return (404, String::new());
    }
    let busy = |m: &str| json(503, serde_json::json!({"error": m}));
    if guard.stopping.load(Ordering::SeqCst) {
        return busy("Lmux가 종료하는 중이에요");
    }
    // 인증을 통과한 요청만 센다. 한도를 넘으면 기다리게 하지 않고 바로 돌려보낸다.
    if guard.inflight.fetch_add(1, Ordering::SeqCst) >= MAX_INFLIGHT {
        guard.inflight.fetch_sub(1, Ordering::SeqCst);
        return busy("요청이 너무 많아요. 잠시 뒤 다시 시도해 주세요");
    }
    let _inflight = Inflight(&guard.inflight);
    let caller = header(request, "X-Lmux-Session");
    let caller = caller.as_deref();
    let url = request.url().to_string();
    let (path, qs) = url.split_once('?').unwrap_or((url.as_str(), ""));
    let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
    let method = request.method().clone();

    let bad = |m: &str| json(400, serde_json::json!({"error": m}));
    match (method, segments.as_slice()) {
        (Method::Get, ["v1", "sessions"]) => {
            json(200, serde_json::json!(api.sessions(caller)))
        }
        (Method::Get, ["v1", "sessions", id, "screen"]) => {
            let lines = query(qs, "lines")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(DEFAULT_LINES)
                .clamp(1, MAX_LINES);
            match api.screen(caller, id, lines) {
                Ok(text) => json(200, serde_json::json!({"text": text})),
                Err(e) => error(e),
            }
        }
        (Method::Get, ["v1", "sessions", id, "wait"]) => {
            let idle = query(qs, "idle")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(DEFAULT_IDLE_SEC);
            let timeout = query(qs, "timeout")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(DEFAULT_TIMEOUT_SEC)
                .min(MAX_TIMEOUT_SEC);
            match api.wait(caller, id, idle, timeout) {
                Ok(result) => json(200, serde_json::json!(result)),
                Err(e) => error(e),
            }
        }
        (Method::Post, ["v1", "sessions", id, "send"]) => {
            let body = match read_body(request) {
                Ok(b) => b,
                Err(e) => return e,
            };
            let Ok(body) = serde_json::from_slice::<SendBody>(&body) else {
                return bad("요청 형식이 맞지 않아요");
            };
            // 아주 긴 대기는 늦게 보내지는 지시와 시간 계산 넘침을 부르므로 상한을 둔다.
            let wait = body.wait.map(|w| w.min(MAX_TIMEOUT_SEC));
            if body.notify {
                // 감시는 실제로 받은 세션(id·실행 번호)으로 등록한다(이름을 다시 풀지 않는다).
                return match api.send_notify(caller, id, &body.text, wait) {
                    Ok(None) => json(200, serde_json::json!({"ok": true, "notify": true})),
                    Ok(Some(w)) => json(200, serde_json::json!({"ok": true, "notify": false, "warning": w})),
                    Err(e) => error(e),
                };
            }
            let sent = if body.nolog { api.send_unlogged(caller, id, &body.text, wait) } else { api.send(caller, id, &body.text, wait).map(|()| Sent::Now) };
            match sent {
                Ok(Sent::Now) => json(200, serde_json::json!({"ok": true})),
                Ok(Sent::Later) => json(200, serde_json::json!({"ok": true, "queued": true})),
                Err(e) => error(e),
            }
        }
        (Method::Post, ["v1", "spawn"]) => {
            let body = match read_body(request) {
                Ok(b) => b,
                Err(e) => return e,
            };
            let Ok(body) = serde_json::from_slice::<SpawnBody>(&body) else {
                return bad("요청 형식이 맞지 않아요");
            };
            let wait = body.wait.map(|w| w.min(MAX_TIMEOUT_SEC));
            match api.spawn(caller, &body.agent, body.project.as_deref(), body.prompt.as_deref(), wait, body.notify) {
                Ok(result) => json(200, serde_json::json!(result)),
                Err(e) => error(e),
            }
        }
        (Method::Post, ["v1", "workflow", "step"] | ["workflow", "step"]) => {
            let body = match read_body(request) {
                Ok(b) => b,
                Err(e) => return e,
            };
            let Ok(body) = serde_json::from_slice::<StepBody>(&body) else {
                return bad("요청 형식이 맞지 않아요");
            };
            match api.workflow_step(caller, body.no, body.done) {
                Ok(v) => json(200, v),
                Err(e) => error(e),
            }
        }
        (Method::Post, ["v1", "workflow", "inbox"]) => json(200, serde_json::json!({"texts": api.take_handoffs(caller)})),
        (Method::Get, ["v1", "workflow", "guide"] | ["workflow", "guide"]) => match api.workflow_guide(caller) {
            Ok(text) => json(200, serde_json::json!({"text": text})),
            Err(e) => error(e),
        },
        (Method::Get, ["v1", "workflow", "context"] | ["workflow", "context"]) => match api.workflow_context(caller) {
            Ok(text) => json(200, serde_json::json!({"text": text})),
            Err(e) => error(e),
        },
        (Method::Get, ["v1", "workflow", "lessons"] | ["workflow", "lessons"]) => match api.workflow_lessons(caller) {
            Ok(v) => json(200, v),
            Err(e) => error(e),
        },
        _ => json(404, serde_json::json!({"error": "없는 경로예요"})),
    }
}

#[cfg(test)]
mod tests {
    use super::super::api::{ApiError, SessionInfo, SpawnResult, WaitResult};
    use super::super::state::AgentState;
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::Mutex;
    use std::time::Duration;

    const TOKEN: &str = "t0ken-abcdef";

    fn info(id: &str) -> SessionInfo {
        SessionInfo {
            id: id.into(),
            name: "이름".into(),
            project: "p".into(),
            project_path: "C:\\p".into(),
            agent: "codex".into(),
            shell: "cmd".into(),
            running: true,
            place: "숨김".into(),
            state: AgentState::Idle,
            idle_sec: 9,
            is_self: false,
            group: None,
            same_group: false,
        }
    }

    /// 호출을 기록하는 가짜 구현.
    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<String>>,
        fail_send: bool,
        /// `sessions()`가 이만큼(ms) 걸리는 척한다.
        slow_ms: u64,
    }

    impl ControlApi for Fake {
        fn sessions(&self, caller: Option<&str>) -> Vec<SessionInfo> {
            self.calls.lock().unwrap().push(format!("sessions caller={caller:?}"));
            std::thread::sleep(Duration::from_millis(self.slow_ms));
            vec![info("s1")]
        }
        fn screen(&self, _caller: Option<&str>, id: &str, lines: usize) -> Result<String, ApiError> {
            self.calls.lock().unwrap().push(format!("screen {id} lines={lines}"));
            Ok("화면\n글자".into())
        }
        fn send(&self, caller: Option<&str>, id: &str, text: &str, wait: Option<u64>) -> Result<(), ApiError> {
            self.calls.lock().unwrap().push(format!("send {id} text={text} wait={wait:?} caller={caller:?}"));
            if self.fail_send {
                let mut e = ApiError::new(409, "여러 개예요");
                e.candidates = vec![info("s1"), info("s2")];
                return Err(e);
            }
            Ok(())
        }
        fn send_unlogged(&self, _caller: Option<&str>, id: &str, text: &str, _wait: Option<u64>) -> Result<Sent, ApiError> {
            self.calls.lock().unwrap().push(format!("unlogged {id} text={text}"));
            Ok(if text == "바쁨" { Sent::Later } else { Sent::Now })
        }
        fn wait(&self, _caller: Option<&str>, id: &str, idle: u64, timeout: u64) -> Result<WaitResult, ApiError> {
            self.calls.lock().unwrap().push(format!("wait {id} idle={idle} timeout={timeout}"));
            Ok(WaitResult { ended: false, timed_out: false })
        }
        fn spawn(&self, caller: Option<&str>, agent: &str, project: Option<&str>, prompt: Option<&str>, wait: Option<u64>, notify: bool) -> Result<SpawnResult, ApiError> {
            self.calls.lock().unwrap().push(format!("spawn {agent} project={project:?} caller={caller:?} prompt={prompt:?} wait={wait:?} notify={notify}"));
            let (notify, warning) = match (notify, prompt) {
                (false, _) => (None, None),
                (true, Some(_)) => (Some(true), None),
                (true, None) => (Some(false), Some("--prompt 없음".to_string())),
            };
            Ok(SpawnResult { info: info("s9"), prompt: prompt.map(|_| "first"), notify, warning })
        }
        fn workflow_step(&self, caller: Option<&str>, no: usize, done: bool) -> Result<serde_json::Value, ApiError> {
            self.calls.lock().unwrap().push(format!("step {no} done={done} caller={caller:?}"));
            if caller.is_none() {
                return Err(ApiError::new(400, "세션 안에서만"));
            }
            Ok(serde_json::json!({"ok": true, "message": "기록"}))
        }
        fn workflow_guide(&self, caller: Option<&str>) -> Result<String, ApiError> {
            self.calls.lock().unwrap().push(format!("guide caller={caller:?}"));
            Ok("안내".into())
        }
        fn workflow_context(&self, caller: Option<&str>) -> Result<String, ApiError> {
            self.calls.lock().unwrap().push(format!("context caller={caller:?}"));
            Ok("지금 할 단계".into())
        }
        fn workflow_lessons(&self, caller: Option<&str>) -> Result<serde_json::Value, ApiError> {
            self.calls.lock().unwrap().push(format!("lessons caller={caller:?}"));
            Ok(serde_json::json!({"enabled": true, "rules": []}))
        }
        fn send_notify(&self, caller: Option<&str>, id: &str, text: &str, wait: Option<u64>) -> Result<Option<String>, ApiError> {
            self.calls.lock().unwrap().push(format!("notify {id} text={text} wait={wait:?} caller={caller:?}"));
            Ok(if caller.is_some() { None } else { Some("호출자 없음".into()) })
        }
    }

    #[test]
    fn nolog_send_takes_the_unlogged_path() {
        let (server, fake) = start(Fake::default());
        let p = server.port();
        let hdr = [("X-Lmux-Session", "s7")];
        let (s, _) = http(p, "POST", "/v1/sessions/codex/send", Some(&bearer()), &hdr, r#"{"text":"hi","nolog":true}"#.as_bytes());
        assert_eq!(s, 200);
        let calls = fake.calls.lock().unwrap().clone();
        assert_eq!(calls, vec!["unlogged codex text=hi".to_string()], "{calls:?}");
        let (s, body) = http(p, "POST", "/v1/sessions/codex/send", Some(&bearer()), &hdr, r#"{"text":"바쁨","nolog":true}"#.as_bytes());
        assert!(s == 200 && body.contains(r#""queued":true"#), "맡겨 둔 것을 알린다: {body}");
        let (s, body) = http(p, "POST", "/v1/workflow/inbox", Some(&bearer()), &hdr, b"");
        assert!(s == 200 && body.contains(r#""texts":[]"#), "{s} {body}");
        assert_eq!(http(p, "POST", "/v1/workflow/inbox", None, &hdr, b"").0, 404, "토큰이 없으면 꺼낼 수 없다");
    }

    #[test]
    fn send_and_spawn_register_notify_only_when_asked() {
        let (server, fake) = start(Fake::default());
        let p = server.port();
        let hdr = [("X-Lmux-Session", "s7")];
        let v = |body: &str| serde_json::from_str::<serde_json::Value>(body).unwrap();
        let (_, body) = http(p, "POST", "/v1/sessions/codex/send", Some(&bearer()), &hdr, br#"{"text":"hi","notify":true}"#);
        assert_eq!((v(&body)["ok"].as_bool(), v(&body)["notify"].as_bool()), (Some(true), Some(true)));
        // 호출자가 없으면 경고와 함께 무시하고 지시는 보낸다(400이 아니다).
        let (s, body) = http(p, "POST", "/v1/sessions/codex/send", Some(&bearer()), &[], br#"{"text":"hi","notify":true}"#);
        assert_eq!((s, v(&body)["notify"].as_bool(), v(&body)["warning"].as_str()), (200, Some(false), Some("호출자 없음")));
        let (_, body) = http(p, "POST", "/v1/spawn", Some(&bearer()), &hdr, "{\"agent\":\"codex\",\"prompt\":\"검증\",\"wait\":99999,\"notify\":true}".as_bytes());
        assert_eq!((v(&body)["id"].as_str(), v(&body)["prompt"].as_str(), v(&body)["notify"].as_bool()), (Some("s9"), Some("first"), Some(true)));
        // 첫 지시 없는 spawn의 notify는 무시한다.
        let (_, body) = http(p, "POST", "/v1/spawn", Some(&bearer()), &hdr, br#"{"agent":"codex","notify":true}"#);
        assert_eq!(v(&body)["notify"].as_bool(), Some(false));
        assert!(v(&body).get("prompt").is_none());
        http(p, "POST", "/v1/sessions/s2/send", Some(&bearer()), &hdr, br#"{"text":"hi"}"#);
        let calls = fake.calls.lock().unwrap().clone();
        assert_eq!(calls.iter().filter(|c| c.starts_with("notify")).count(), 2, "{calls:?}");
        assert!(calls.contains(&format!("spawn codex project=None caller=Some(\"s7\") prompt=Some(\"검증\") wait=Some({MAX_TIMEOUT_SEC}) notify=true")), "{calls:?}");
        assert!(calls.contains(&"send s2 text=hi wait=None caller=Some(\"s7\")".to_string()), "notify 없으면 보통 send: {calls:?}");
    }

    #[test]
    fn workflow_routes_need_auth_pass_the_caller_and_validate_the_body() {
        let (server, fake) = start(Fake::default());
        let p = server.port();
        let hdr = [("X-Lmux-Session", "s7")];
        assert_eq!(http(p, "POST", "/v1/workflow/step", None, &hdr, br#"{"no":1}"#).0, 404);
        let (s, body) = http(p, "POST", "/v1/workflow/step", Some(&bearer()), &hdr, br#"{"no":2,"done":true}"#);
        assert_eq!((s, serde_json::from_str::<serde_json::Value>(&body).unwrap()["message"].as_str().map(str::to_string)), (200, Some("기록".into())));
        assert_eq!(http(p, "POST", "/workflow/step", Some(&bearer()), &hdr, br#"{"no":1}"#).0, 200, "접두사 없는 경로도 받는다");
        assert_eq!(http(p, "POST", "/v1/workflow/step", Some(&bearer()), &[], br#"{"no":1}"#).0, 400, "호출 세션이 없으면 거절");
        assert_eq!(http(p, "POST", "/v1/workflow/step", Some(&bearer()), &hdr, br#"{"no":-1}"#).0, 400);
        assert_eq!(http(p, "POST", "/v1/workflow/step", Some(&bearer()), &hdr, b"x").0, 400);
        assert_eq!(http(p, "GET", "/v1/workflow/guide", Some(&bearer()), &hdr, b"").0, 200);
        assert_eq!(http(p, "GET", "/v1/workflow/lessons", Some(&bearer()), &hdr, b"").0, 200);
        let (s, body) = http(p, "GET", "/v1/workflow/context", Some(&bearer()), &hdr, b"");
        assert_eq!((s, serde_json::from_str::<serde_json::Value>(&body).unwrap()["text"].as_str().map(str::to_string)), (200, Some("지금 할 단계".into())));
        let calls = fake.calls.lock().unwrap().clone();
        assert_eq!(calls[0], "step 2 done=true caller=Some(\"s7\")");
        assert_eq!(calls[1], "step 1 done=false caller=Some(\"s7\")");
        assert_eq!(calls[2], "step 1 done=false caller=None");
        assert!(calls.contains(&"guide caller=Some(\"s7\")".to_string()) && calls.contains(&"lessons caller=Some(\"s7\")".to_string()));
        assert!(calls.contains(&"context caller=Some(\"s7\")".to_string()));
    }

    fn start(fake: Fake) -> (ControlServer, Arc<Fake>) {
        let fake = Arc::new(fake);
        let api: Arc<dyn ControlApi> = fake.clone();
        (ControlServer::start(TOKEN.into(), api).unwrap(), fake)
    }

    /// (상태 코드, 본문). `auth`가 `None`이면 인증 헤더를 보내지 않는다.
    fn http(port: u16, method: &str, path: &str, auth: Option<&str>, extra: &[(&str, &str)], body: &[u8]) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut head = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
        if let Some(a) = auth {
            head.push_str(&format!("Authorization: {a}\r\n"));
        }
        for (k, v) in extra {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        // 본문이 너무 크면 서버가 먼저 끊을 수 있어 쓰기 오류는 무시한다.
        let _ = stream.write_all(body);
        let mut raw = Vec::new();
        let _ = stream.read_to_end(&mut raw);
        let text = String::from_utf8_lossy(&raw).into_owned();
        let status = text.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        (status, body)
    }

    fn bearer() -> String {
        format!("Bearer {TOKEN}")
    }

    #[test]
    fn no_token_or_wrong_token_is_404() {
        let (server, fake) = start(Fake::default());
        let p = server.port();
        for auth in [None, Some("Bearer wrong"), Some("Bearer t0ken-abcde"), Some(TOKEN), Some("Basic t0ken-abcdef")] {
            assert_eq!(http(p, "GET", "/v1/sessions", auth, &[], b"").0, 404, "{auth:?}");
        }
        assert!(fake.calls.lock().unwrap().is_empty(), "인증 실패는 API에 닿지 않는다");
    }

    #[test]
    fn valid_token_reaches_the_api_and_returns_json() {
        let (server, _fake) = start(Fake::default());
        let (status, body) = http(server.port(), "GET", "/v1/sessions", Some(&bearer()), &[], b"");
        assert_eq!(status, 200);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v[0]["id"], "s1");
        assert_eq!(v[0]["state"], "idle");
        assert_eq!(v[0]["idleSec"], 9);
        assert_eq!(v[0]["isSelf"], false);
    }

    #[test]
    fn unknown_route_is_404() {
        let (server, _) = start(Fake::default());
        assert_eq!(http(server.port(), "GET", "/v1/nothing", Some(&bearer()), &[], b"").0, 404);
        assert_eq!(http(server.port(), "GET", "/other", Some(&bearer()), &[], b"").0, 404);
    }

    #[test]
    fn body_over_64kib_is_413() {
        let (server, fake) = start(Fake::default());
        let big = vec![b'a'; MAX_BODY + 1];
        let (status, _) = http(server.port(), "POST", "/v1/sessions/s1/send", Some(&bearer()), &[], &big);
        assert_eq!(status, 413);
        assert!(fake.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn api_error_status_and_candidates_are_returned_as_json() {
        let (server, _) = start(Fake { fail_send: true, ..Fake::default() });
        let (status, body) = http(server.port(), "POST", "/v1/sessions/codex/send", Some(&bearer()), &[], br#"{"text":"hi"}"#);
        assert_eq!(status, 409);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["error"], "여러 개예요");
        assert_eq!(v["candidates"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn screen_lines_default_and_are_clamped_to_200() {
        let (server, fake) = start(Fake::default());
        let p = server.port();
        let (status, body) = http(p, "GET", "/v1/sessions/s1/screen", Some(&bearer()), &[], b"");
        assert_eq!(status, 200);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap()["text"], "화면\n글자");
        http(p, "GET", "/v1/sessions/s1/screen?lines=5000", Some(&bearer()), &[], b"");
        http(p, "GET", "/v1/sessions/s1/screen?lines=0", Some(&bearer()), &[], b"");
        http(p, "GET", "/v1/sessions/s1/screen?lines=abc", Some(&bearer()), &[], b"");
        let calls = fake.calls.lock().unwrap().clone();
        assert_eq!(calls, vec!["screen s1 lines=40", "screen s1 lines=200", "screen s1 lines=1", "screen s1 lines=40"]);
    }

    #[test]
    fn wait_defaults_and_caps() {
        let (server, fake) = start(Fake::default());
        let p = server.port();
        http(p, "GET", "/v1/sessions/s1/wait", Some(&bearer()), &[], b"");
        http(p, "GET", "/v1/sessions/s1/wait?idle=2&timeout=99999", Some(&bearer()), &[], b"");
        let calls = fake.calls.lock().unwrap().clone();
        assert_eq!(calls, vec!["wait s1 idle=5 timeout=600", "wait s1 idle=2 timeout=1800"]);
    }

    #[test]
    fn caller_header_text_and_wait_are_passed_to_send_and_spawn() {
        let (server, fake) = start(Fake::default());
        let p = server.port();
        let hdr = [("X-Lmux-Session", "s7")];
        let (s, _) = http(p, "POST", "/v1/sessions/codex/send", Some(&bearer()), &hdr, "{\"text\":\"검증해 줘\",\"wait\":30}".as_bytes());
        assert_eq!(s, 200);
        let (s, body) = http(p, "POST", "/v1/spawn", Some(&bearer()), &hdr, br#"{"agent":"codex","project":"lmux"}"#);
        assert_eq!(s, 200);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap()["id"], "s9");
        http(p, "GET", "/v1/sessions", Some(&bearer()), &[], b"");
        let calls = fake.calls.lock().unwrap().clone();
        assert_eq!(calls[0], "send codex text=검증해 줘 wait=Some(30) caller=Some(\"s7\")");
        assert_eq!(calls[1], "spawn codex project=Some(\"lmux\") caller=Some(\"s7\") prompt=None wait=None notify=false");
        assert_eq!(calls[2], "sessions caller=None");
    }

    #[test]
    fn send_wait_is_clamped_to_the_server_cap_so_a_huge_value_cannot_overflow() {
        let (server, fake) = start(Fake::default());
        let p = server.port();
        let body = format!("{{\"text\":\"x\",\"wait\":{}}}", u64::MAX);
        assert_eq!(http(p, "POST", "/v1/sessions/s1/send", Some(&bearer()), &[], body.as_bytes()).0, 200);
        let calls = fake.calls.lock().unwrap().clone();
        assert_eq!(calls, vec![format!("send s1 text=x wait=Some({MAX_TIMEOUT_SEC}) caller=None")]);
    }

    #[test]
    fn after_stop_accepting_authorized_requests_get_503_and_others_still_404() {
        let (server, fake) = start(Fake::default());
        let p = server.port();
        assert_eq!(http(p, "GET", "/v1/sessions", Some(&bearer()), &[], b"").0, 200);
        server.stop_accepting();
        assert_eq!(http(p, "GET", "/v1/sessions", Some(&bearer()), &[], b"").0, 503);
        assert_eq!(http(p, "GET", "/v1/sessions", None, &[], b"").0, 404, "인증 실패는 그대로 404");
        assert_eq!(fake.calls.lock().unwrap().len(), 1, "종료 중 요청은 API에 닿지 않는다");
    }

    #[test]
    fn too_many_concurrent_authorized_requests_get_503() {
        let (server, _) = start(Fake { slow_ms: 600, ..Fake::default() });
        let p = server.port();
        let results: Vec<u16> = (0..MAX_INFLIGHT + 8)
            .map(|_| std::thread::spawn(move || http(p, "GET", "/v1/sessions", Some(&format!("Bearer {TOKEN}")), &[], b"").0))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect();
        let ok = results.iter().filter(|s| **s == 200).count();
        let busy = results.iter().filter(|s| **s == 503).count();
        assert!(busy >= 1, "상한을 넘은 요청은 503이어야 한다: {results:?}");
        assert!(ok >= 1 && ok + busy == results.len(), "{results:?}");
        // 느린 요청이 끝나면 다시 받는다.
        std::thread::sleep(Duration::from_millis(900));
        assert_eq!(http(p, "GET", "/v1/sessions", Some(&bearer()), &[], b"").0, 200);
    }

    #[test]
    fn malformed_json_is_400() {
        let (server, fake) = start(Fake::default());
        let (status, _) = http(server.port(), "POST", "/v1/sessions/s1/send", Some(&bearer()), &[], b"not json");
        assert_eq!(status, 400);
        assert!(fake.calls.lock().unwrap().is_empty());
    }
}
