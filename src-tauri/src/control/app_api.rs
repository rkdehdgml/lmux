//! 제어 API의 실제 규칙: 어떤 세션이 대상인지, 언제 지시를 보낼 수 있는지.
//! 앱 상태에는 `Host`로만 접근해서 가짜 호스트로 규칙을 시험한다.

use super::api::{ApiError, ControlApi, Sent, SessionInfo, SpawnResult, WaitResult};
use super::delegate::HandedOff;
use super::patterns::BUSY_MS;
use super::screen::{render, render_history};
use super::send::{payload, sanitize};
use super::server::MAX_TIMEOUT_SEC;
use super::state::{AgentState, classify, claude_input_is_empty, current_input_line, draft_is_in_input_checked, has_paste_marker, handoff_in_input, has_working_line, looks_waiting};

/// 붙여넣은 글이 입력창에 보이는지 확인하는 최대 횟수. 간격은 붙여넣기 뒤 대기 시간(300ms)이라 약 3초다.
/// 1000자가 넘는 글은 Codex가 입력창에 다 그리기까지 걸려, 한 번만 보면 Enter를 잘못 거부한다.
const INTACT_TRIES: u32 = 10;
/// Enter를 보낸 뒤에도 글이 입력창에 그대로면(Enter가 줄바꿈 등으로 씹힌 것) Enter를 다시 보내는 최대 횟수.
const SUBMIT_RETRIES: u32 = 2;
use crate::agent::Agent;
use crate::events::Live;
use crate::session::{Activity, Snapshot};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// 저장된 세션 한 줄(실행 여부와 무관).
#[derive(Debug, Clone)]
pub struct SessionRow {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub project: String,
    pub project_path: String,
    pub agent: Agent,
    pub shell: String,
    /// `"1번 패널"` 또는 `"숨김"`.
    pub place: String,
    /// 묶음에 들어 있으면 그 묶음의 id. 같은 묶음의 세션끼리는 `codex`·`claude` 이름을 먼저 서로에게 푼다.
    pub group: Option<String>,
    /// 묶음의 이름(사람과 에이전트가 보는 표시용).
    pub group_name: Option<String>,
}

/// 등록된 프로젝트 한 줄.
#[derive(Debug, Clone)]
pub struct ProjectRow {
    pub id: String,
    pub name: String,
    pub path: String,
}

/// 자동으로 띄운 세션의 이름.
pub fn auto_name(agent: Agent) -> String {
    match agent {
        Agent::Claude => "Claude (자동)".into(),
        _ => "Codex (자동)".into(),
    }
}

/// 경로를 비교하기 쉽게 소문자와 `\`로 통일한다(끝의 구분자 제거).
fn norm(path: &str) -> String {
    path.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// 앱이 제공하는 것. 실제 구현은 Tauri 상태를, 테스트는 가짜를 쓴다.
pub trait Host: Send + Sync + 'static {
    fn rows(&self) -> Vec<SessionRow>;
    fn projects(&self) -> Vec<ProjectRow>;
    fn hook(&self, id: &str) -> Option<Live>;
    /// 실행 중이 아니면 `None`.
    fn snapshot(&self, id: &str) -> Option<Snapshot>;
    /// 출력 버퍼를 복사하지 않는 조회. 기다리며 자주 확인할 때 쓴다. 실행 중이 아니면 `None`.
    fn activity(&self, id: &str) -> Option<Activity> {
        self.snapshot(id).map(|s| Activity {
            run: s.run,
            exited: s.exit_code.is_some(),
            idle_ms: s.idle_ms,
        })
    }
    fn write(&self, id: &str, run: u64, data: Vec<u8>) -> Result<(), String>;
    fn log_send(&self, caller: Option<&str>, target: &str, text: &str);
    /// 숨김 세션을 새로 띄우고 그 id와 실행 번호를 돌려준다. `prompt`가 비어 있지 않으면 에이전트의 첫 지시(시작 인자)가 된다.
    fn start_hidden(&self, project_id: &str, agent: Agent, prompt: &str) -> Result<(String, u64), String>;
    /// 세션의 다음 지시 대기열이 바뀌었다(화면에 알린다).
    fn queue_changed(&self, _id: &str, _queue: &super::delegate::QueueView) {}
    /// 앱 데이터 폴더(워크플로·Run 저장 위치). 없으면 워크플로 명령을 쓸 수 없다.
    fn data_dir(&self) -> Option<std::path::PathBuf> {
        None
    }
    /// Run이 바뀌었다(`lmux-runs` 이벤트로 홈 화면에 알린다).
    fn runs_changed(&self) {}
}

pub struct Control<H: Host> {
    pub(super) host: H,
    /// 상태를 다시 확인하는 간격.
    poll: Duration,
    /// 붙여넣기와 Enter 사이 간격.
    enter_delay: Duration,
    /// 같은 대상에 대한 상태 확인·쓰기를 한 번에 하나씩 하게 하는 세션별 잠금.
    send_locks: Mutex<HashMap<String, std::sync::Arc<Mutex<()>>>>,
    /// 마지막으로 지시를 보낸 시각. 화면이 반응하기 전에도 바쁜 것으로 본다.
    sent_at: Mutex<HashMap<String, Instant>>,
    /// 같은 프로젝트·종류의 spawn이 겹쳐 세션이 둘 생기지 않게 한다.
    spawn_lock: Mutex<()>,
    /// 회신 감시와 다음 지시 대기열(`delegate.rs`).
    pub(super) delegate: Mutex<super::delegate::Book>,
}

impl<H: Host> Control<H> {
    pub fn new(host: H) -> Self {
        Self::with_timing(
            host,
            Duration::from_millis(200),
            Duration::from_millis(super::send::ENTER_DELAY_MS),
        )
    }

    pub fn with_timing(host: H, poll: Duration, enter_delay: Duration) -> Self {
        Control {
            host,
            poll,
            enter_delay,
            send_locks: Mutex::default(),
            sent_at: Mutex::default(),
            spawn_lock: Mutex::new(()),
            delegate: Mutex::default(),
        }
    }
}

pub(super) fn kind_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "claude",
        Agent::Codex => "codex",
        Agent::Custom => "custom",
        Agent::None => "none",
    }
}

pub(super) fn controllable(agent: Agent) -> bool {
    matches!(agent, Agent::Claude | Agent::Codex)
}

fn busy_error(state: AgentState) -> ApiError {
    let message = match state {
        AgentState::Working => "대상이 작업 중이에요. 끝날 때까지 기다리려면 wait 옵션을 쓰세요",
        AgentState::Waiting => "대상이 승인을 기다리고 있어요. 사용자가 직접 답해야 해요",
        _ => "대상 상태를 알 수 없어서 보내지 않았어요",
    };
    ApiError::new(409, message)
}

impl<H: Host> Control<H> {

    /// `my_group`은 호출한 세션의 묶음 id. 목록 하나를 만들 때 한 번만 구해 모든 줄에 같은 값을 쓴다.
    fn info(&self, row: &SessionRow, caller: Option<&str>, my_group: Option<&str>) -> SessionInfo {
        let snap = self.host.snapshot(&row.id);
        let (running, state, idle_sec) = match &snap {
            Some(s) if s.exit_code.is_none() => {
                // Claude는 훅 상태만 보므로 화면을 재생하지 않는다(재생은 링 전체를 읽어 비싸다).
                let screen = if row.agent == Agent::Codex { render(&s.bytes, s.cols, s.rows, 60) } else { String::new() };
                let hook = self.host.hook(&row.id);
                (true, classify(row.agent, hook.as_ref(), &screen, s.idle_ms), s.idle_ms / 1000)
            }
            _ => (false, AgentState::Unknown, 0),
        };
        SessionInfo {
            id: row.id.clone(),
            name: row.name.clone(),
            project: row.project.clone(),
            project_path: row.project_path.clone(),
            agent: kind_name(row.agent).into(),
            shell: row.shell.clone(),
            running,
            place: row.place.clone(),
            state,
            idle_sec,
            is_self: caller == Some(row.id.as_str()),
            group: row.group_name.clone(),
            same_group: my_group.is_some() && row.group.as_deref() == my_group,
        }
    }

    /// 세션 id, 또는 `codex`·`claude` 같은 종류 이름으로 대상을 찾는다.
    /// 종류 이름은 실행 중인 세션이 하나일 때만 인정한다. 호출한 세션이 묶음 안에 있고 같은 묶음에 그 종류가
    /// 실행 중이면 묶음 안에서만 고른다(묶음 밖에 같은 종류가 더 있어도 묶음 쪽이 먼저).
    pub(super) fn resolve(&self, target: &str, caller: Option<&str>) -> Result<SessionRow, ApiError> {
        let rows = self.host.rows();
        if let Some(row) = rows.iter().find(|r| r.id == target) {
            return Ok(row.clone());
        }
        let kind = match target {
            "codex" => Agent::Codex,
            "claude" => Agent::Claude,
            _ => return Err(ApiError::new(404, format!("세션을 찾을 수 없어요: {target}"))),
        };
        let mut running: Vec<&SessionRow> = rows
            .iter()
            .filter(|r| {
                r.agent == kind
                    // 호출한 세션 자신은 대상 후보가 아니다.
                    && caller != Some(r.id.as_str())
                    && self.host.activity(&r.id).is_some_and(|a| !a.exited)
            })
            .collect();
        let my_group = rows.iter().find(|r| caller == Some(r.id.as_str())).and_then(|r| r.group.as_ref());
        if let Some(group) = my_group {
            if running.iter().any(|r| r.group.as_ref() == Some(group)) {
                running.retain(|r| r.group.as_ref() == Some(group));
            } else if rows.iter().any(|r| r.group.as_ref() == Some(group) && r.agent == kind && caller != Some(r.id.as_str())) {
                // 묶음에 그 종류가 있는데 꺼져 있다. 묶음 밖의 다른 세션으로 몰래 돌리지 않고 알린다.
                return Err(ApiError::new(
                    409,
                    format!("같은 묶음의 {target} 세션이 실행 중이 아니에요. 시작한 뒤 다시 시도하거나 id로 지정해 주세요"),
                ));
            }
        }
        match running.as_slice() {
            [] => Err(ApiError::new(
                404,
                format!("실행 중인 {target} 세션이 없어요. `lmuxctl spawn {target}` 명령으로 띄울 수 있어요"),
            )),
            [one] => Ok((*one).clone()),
            many => {
                let mut error = ApiError::new(
                    409,
                    format!("{target} 세션이 {}개예요. id로 지정해 주세요", many.len()),
                );
                error.candidates = many.iter().map(|r| self.info(r, caller, my_group.map(String::as_str))).collect();
                Err(error)
            }
        }
    }

    /// 대상이 Claude·Codex 세션이고 실행 중인지 확인하고 지금 모습을 돌려준다.
    fn live(&self, target: &str, caller: Option<&str>) -> Result<(SessionRow, Snapshot), ApiError> {
        let row = self.resolve(target, caller)?;
        if !controllable(row.agent) {
            return Err(ApiError::new(
                403,
                "에이전트(Claude·Codex)로 띄운 세션만 다룰 수 있어요",
            ));
        }
        match self.host.snapshot(&row.id) {
            Some(s) if s.exit_code.is_none() => Ok((row, s)),
            _ => Err(ApiError::new(409, "세션이 실행 중이 아니에요")),
        }
    }

    fn send_lock(&self, id: &str) -> std::sync::Arc<Mutex<()>> {
        let mut locks = self.send_locks.lock().unwrap_or_else(PoisonError::into_inner);
        std::sync::Arc::clone(locks.entry(id.to_string()).or_default())
    }

    /// 시험용: 방금 보낸 표시를 지워 `BUSY_MS`가 지난 것처럼 만든다.
    #[cfg(test)]
    pub(super) fn forget_sent(&self, id: &str) {
        self.sent_at.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
    }

    fn sent_recently(&self, id: &str) -> bool {
        let sent = self.sent_at.lock().unwrap_or_else(PoisonError::into_inner);
        sent.get(id)
            .is_some_and(|t| t.elapsed() < Duration::from_millis(BUSY_MS))
    }

    /// 보내기 전 상태. 출력 버퍼를 복사하지 않고 알 수 있으면 그렇게 한다.
    /// - 방금 지시를 보냈으면 바쁨.
    /// - Claude는 훅 상태만 본다.
    /// - Codex는 출력이 계속 나오는 동안은 바쁨이고, 조용해진 뒤에야 화면을 해석한다.
    ///
    /// Codex는 붙여넣은 직후의 Enter를 줄바꿈으로 받아 제출하지 않을 때가 있다. Enter 뒤에 글이 입력창에 그대로 있고
    /// 일하는 중도 아니고 승인 질문도 아니면 Enter를 다시 보낸다(빈 입력창의 Enter는 아무 일도 하지 않는다).
    /// 지금 입력줄(`current_input_line`)만 본다. Enter 직전과 입력줄이 달라졌으면(사람이 고쳤거나 다른 글) 다시 보내지 않는다.
    /// 마지막 재시도 뒤에도 글이 남아 있으면 실패다(붙여넣은 뒤 실패로 다룬다).
    /// 화면을 읽지 못해(끝남·다시 시작·입력줄 없음) 제출을 확인하지 못해도 성공으로 보지 않고 실패로 다룬다.
    fn resend_enter_if_unsubmitted(&self, target: &SessionRow, run: u64, text: &str, allow_marker: bool, before: Option<&str>, seen: u64) -> Result<(), ApiError> {
        let unreadable = || ApiError::new(409, "Enter 뒤 화면을 읽지 못해 제출됐는지 확인하지 못했어요. 입력창을 사용자가 확인해 주세요");
        for attempt in 0..=SUBMIT_RETRIES {
            std::thread::sleep(self.enter_delay * 4);
            let snap = self.same_run_snapshot(&target.id, run).ok_or_else(unreadable)?;
            let screen = render(&snap.bytes, snap.cols, snap.rows, 60);
            let line = current_input_line(&screen);
            if has_working_line(&screen)
                || looks_waiting(target.agent, &screen)
                || matches!(self.host.hook(&target.id), Some(Live::Waiting { .. }))
            {
                return Ok(());
            }
            let Some(l) = line else { return Err(unreadable()) };
            if !draft_is_in_input_checked(&l, text, allow_marker) {
                return Ok(());
            }
            if Some(l.as_str()) != before {
                return Err(ApiError::new(409, "Enter 뒤 입력창이 바뀌어 Enter를 다시 보내지 않았어요. 입력창을 사용자가 확인해 주세요"));
            }
            if attempt == SUBMIT_RETRIES {
                return Err(ApiError::new(409, "Enter를 보냈지만 지시가 입력창에 그대로 남아 있어요. 사용자가 확인해 주세요"));
            }
            self.no_human_input_since(&target.id, seen)?;
            self.host.write(&target.id, run, b"\r".to_vec()).map_err(|m| ApiError::new(500, m))?;
        }
        Ok(())
    }

    pub(super) fn send_state(&self, row: &SessionRow, act: &Activity) -> AgentState {
        if self.sent_recently(&row.id) {
            return AgentState::Working;
        }
        self.raw_state(row, act)
    }

    /// 방금 보낸 표시(`sent_at`)를 빼고 본 실제 상태. "실제로 일을 시작했는지"를 볼 때 쓴다.
    pub(super) fn raw_state(&self, row: &SessionRow, act: &Activity) -> AgentState {
        let hook = self.host.hook(&row.id);
        if row.agent == Agent::Claude {
            return classify(Agent::Claude, hook.as_ref(), "", act.idle_ms);
        }
        if act.idle_ms < BUSY_MS {
            return AgentState::Working;
        }
        match self.host.snapshot(&row.id) {
            Some(s) if s.run == act.run => self.state_of(row, &s),
            _ => AgentState::Unknown,
        }
    }

    /// 지금 일하는 중인가(승인 대기·알 수 없음·끝난 세션은 아니다).
    fn is_working(&self, row: &SessionRow) -> bool {
        self.host.activity(&row.id).filter(|a| !a.exited).is_some_and(|act| {
            let state = self.send_state(row, &act);
            self.refine_for_message(row, Some(act.run), state) == AgentState::Working
        })
    }

    fn state_of(&self, row: &SessionRow, snap: &Snapshot) -> AgentState {
        let screen = render(&snap.bytes, snap.cols, snap.rows, 60);
        classify(row.agent, self.host.hook(&row.id).as_ref(), &screen, snap.idle_ms)
    }

    /// 거절 안내 문구를 정할 때만 쓴다. 출력이 막 나온 Codex는 가볍게는 "작업 중"으로만 보이지만,
    /// 승인 질문이 막 떴을 수도 있다. 그 경우 사용자에게 "승인 대기"라고 알려야 하므로 한 번 화면을 본다.
    fn refine_for_message(&self, row: &SessionRow, run: Option<u64>, state: AgentState) -> AgentState {
        if state != AgentState::Working || row.agent != Agent::Codex {
            return state;
        }
        match run.and_then(|r| self.same_run_snapshot(&row.id, r)) {
            Some(s) if self.state_of(row, &s) == AgentState::Waiting => AgentState::Waiting,
            _ => state,
        }
    }

    /// 실행 중인 같은 실행(`run`)의 스냅샷만 인정한다. 다시 시작됐거나 끝났으면 `None`.
    fn same_run_snapshot(&self, id: &str, run: u64) -> Option<Snapshot> {
        self.host
            .snapshot(id)
            .filter(|s| s.run == run && s.exit_code.is_none())
    }

    /// 붙여넣은 뒤 사람이 입력했으면(세대가 바뀌었으면) Enter를 보내지 않는다(사람 글까지 함께 제출되지 않게).
    fn no_human_input_since(&self, id: &str, seen: u64) -> Result<(), ApiError> {
        if self.input_gen(id) != seen {
            return Err(ApiError::new(409, "붙여넣는 사이 사용자가 입력해 Enter를 보내지 않았어요. 입력창을 사용자가 확인해 주세요"));
        }
        Ok(())
    }

    /// 지시를 보내고 실제로 받은 세션 id, 실행 번호, 보내기 직전의 작업 표식을 돌려준다. `pin`이 있으면 그 실행 번호일 때만 보낸다.
    /// 붙여넣은 뒤 실패하면 그 실행에는 자동 전송(회신·대기열)을 사람이 다시 입력할 때까지 멈춘다.
    /// `log`가 거짓이면 본문을 `control.log`에 남기지 않는다(사람이 넣은 대기열).
    pub(super) fn deliver(
        &self,
        caller: Option<&str>,
        id: &str,
        text: &str,
        wait: Option<u64>,
        pin: Option<u64>,
        log: bool,
    ) -> Result<(String, u64, u64), ApiError> {
        let text = sanitize(text).map_err(|m| ApiError::new(400, m))?;
        let target = self.resolve(id, caller)?;
        self.deliver_to(caller, &target, &text, wait, pin, log, &|| Ok(()))
    }

    /// 홈 전송: 정확한 세션 id로 기록 없이 바로 보내되, 첫 쓰기 직전에 `gate`가 다시 확인한다.
    pub(super) fn send_gated(&self, id: &str, text: &str, gate: &dyn Fn() -> Result<(), ApiError>) -> Result<(), ApiError> {
        let text = sanitize(text).map_err(|m| ApiError::new(400, m))?;
        let target = self.resolve(id, None)?;
        self.deliver_to(None, &target, &text, None, None, false, gate).map(|_| ())
    }

    /// 이미 정한 대상(`target`)에게 보낸다. 대상 이름을 다시 풀지 않는다. `text`는 `sanitize`한 글이다.
    /// `gate`는 기다림이 끝난 뒤 첫 쓰기 직전에 대상의 전송 잠금 안에서 부른다. 거절하면 아무것도 쓰거나 기록하지 않는다.
    /// `gate` 뒤에 바뀐 상태(붙여넣고 Enter를 보내기까지)는 다시 보지 않는다.
    #[allow(clippy::too_many_arguments)]
    fn deliver_to(
        &self,
        caller: Option<&str>,
        target: &SessionRow,
        text: &str,
        wait: Option<u64>,
        pin: Option<u64>,
        log: bool,
        gate: &dyn Fn() -> Result<(), ApiError>,
    ) -> Result<(String, u64, u64), ApiError> {
        if caller == Some(target.id.as_str()) {
            return Err(ApiError::new(409, "자기 자신에게는 지시를 보낼 수 없어요"));
        }
        if !controllable(target.agent) {
            return Err(ApiError::new(
                403,
                "에이전트(Claude·Codex)로 띄운 세션만 다룰 수 있어요",
            ));
        }
        let deadline =
            Instant::now() + Duration::from_secs(wait.unwrap_or(0).min(MAX_TIMEOUT_SEC));
        let not_running = || ApiError::new(409, "세션이 실행 중이 아니에요");
        let mut pinned = pin;
        loop {
            // 상태 확인부터 Enter까지 같은 대상에 대해 한 번에 하나만 한다.
            let lock = self.send_lock(&target.id);
            let guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
            let act = self
                .host
                .activity(&target.id)
                .filter(|a| !a.exited)
                .ok_or_else(not_running)?;
            match pinned {
                Some(run) if run != act.run => {
                    return Err(ApiError::new(
                        409,
                        "기다리는 동안 세션이 다시 시작되어 지시를 보내지 않았어요",
                    ));
                }
                _ => pinned = Some(act.run),
            }
            let state = self.send_state(target, &act);
            if state == AgentState::Idle {
                let snap = self.same_run_snapshot(&target.id, act.run).ok_or_else(not_running)?;
                if !snap.bracketed_paste && text.contains('\n') {
                    return Err(ApiError::new(
                        400,
                        "대상이 붙여넣기 모드를 켜지 않아 여러 줄 지시는 보낼 수 없어요(줄마다 제출될 수 있어요). 한 줄로 보내 주세요",
                    ));
                }
                if target.agent == Agent::Claude
                    && self.was_interrupted(&target.id, act.run)
                    && !claude_input_is_empty(&render(&snap.bytes, snap.cols, snap.rows, 60))
                {
                    return Err(ApiError::new(
                        409,
                        "대상이 방금 중단됐고 입력창에 이전 지시가 남아 있을 수 있어 보내지 않았어요. 그 세션에서 입력창을 확인하고 직접 한 번 입력하세요",
                    ));
                }
                // 보내다 만 인계문이 입력창에 있으면 새 글과 함께 제출되고, 표시가 같아 우리 글이 들어갔는지도 구별할 수 없다.
                if target.agent == Agent::Codex
                    && handoff_in_input(&render(&snap.bytes, snap.cols, snap.rows, 60))
                {
                    return Err(ApiError::new(409, "대상 입력창에 보내지 못한 지시가 남아 있어 보내지 않았어요. 그 세션에서 입력창을 확인해 주세요"));
                }
                // 붙여넣기 전부터 접힌 표식이 있었다면 그것을 우리 글로 인정하지 않는다.
                let marker_before = has_paste_marker(&render(&snap.bytes, snap.cols, snap.rows, 60));
                // 잠금 안에서 보내기 직전에 잡는다(--wait 동안 앞 작업의 훅이 섞이지 않게).
                let mark = self.work_mark(&target.id);
                let seen = self.input_gen(&target.id);
                gate()?;
                // gate가 디스크를 읽는 동안 사람이 입력했거나 승인 질문이 떴으면 이번에는 보내지 않고 다시 기다린다.
                let now_state = self
                    .host
                    .activity(&target.id)
                    .filter(|a| !a.exited && a.run == act.run)
                    .map(|a| self.send_state(target, &a));
                if now_state != Some(AgentState::Idle) {
                    // 그 사이 사람이 입력했다면 다음 바퀴에서 세대를 새로 잡지 말고 여기서 거절한다.
                    if self.input_gen(&target.id) != seen {
                        return Err(ApiError::new(409, "보내기 직전에 사람이 입력해서 지시를 보내지 않았어요"));
                    }
                    drop(guard);
                    if Instant::now() >= deadline {
                        let st = now_state.ok_or_else(not_running)?;
                        return Err(busy_error(self.refine_for_message(target, pinned, st)));
                    }
                    std::thread::sleep(self.poll);
                    continue;
                }
                // 사람이 입력창에 쓰기 시작했으면 그 초안 뒤에 붙지 않게 거절한다. 붙여넣기 바로 앞, 마지막 검사로 둔다.
                if self.input_gen(&target.id) != seen {
                    return Err(ApiError::new(409, "보내기 직전에 사람이 입력해서 지시를 보내지 않았어요"));
                }
                // 여기부터의 실패는 입력창에 글이 남았을 수 있다(같은 글을 다시 보내면 겹친다).
                self.paste_and_submit(target, act.run, text, snap.bracketed_paste, marker_before, seen)
                    .map_err(|e| {
                        self.note_leftover(&target.id, act.run);
                        e.after_paste()
                    })?;
                // 사람이 넣은 대기열 본문은 기록에 남기지 않는다.
                self.host.log_send(caller, &target.id, if log { text } else { "[본문 기록 안 함: 대기열·handoff]" });
                return Ok((target.id.clone(), act.run, mark));
            }
            drop(guard);
            if Instant::now() >= deadline {
                return Err(busy_error(self.refine_for_message(target, pinned, state)));
            }
            std::thread::sleep(self.poll);
        }
    }

    /// 붙여넣고, 글이 입력창에 그대로인지(승인 질문이 끼어들지 않았는지) 확인한 뒤 Enter를 보낸다.
    fn paste_and_submit(&self, target: &SessionRow, run: u64, text: &str, bracketed: bool, marker_before: bool, seen: u64) -> Result<(), ApiError> {
        self.host
            .write(&target.id, run, payload(text, bracketed))
            .map_err(|m| ApiError::new(500, m))?;
        self.sent_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(target.id.clone(), Instant::now());
        // 긴 글은 Codex가 입력창에 다 그리기까지 시간이 걸린다. 승인 질문은 매번 바로 막고,
        // 글이 보이는지만 몇 번 더 확인한 뒤에도 안 보이면 Enter를 보내지 않는다.
        let mut tries = 0;
        // Enter 직전의 입력줄(재시도 때 사람이 고쳤는지 비교한다).
        let before: Option<String>;
        loop {
            std::thread::sleep(self.enter_delay);
            // 붙여넣는 사이 승인 질문이 떴거나 세션이 다시 시작됐으면 Enter를 보내지 않는다.
            // (질문에 Enter가 들어가면 사용자 대신 승인하게 된다)
            let after = self.same_run_snapshot(&target.id, run).ok_or_else(|| {
                ApiError::new(
                    409,
                    "붙여넣는 사이 세션이 끝났거나 다시 시작되어 Enter를 보내지 않았어요",
                )
            })?;
            let screen = render(&after.bytes, after.cols, after.rows, 60);
            if looks_waiting(target.agent, &screen) {
                return Err(ApiError::new(
                    409,
                    "지시를 붙여넣은 뒤 승인 질문이 떠서 Enter를 보내지 않았어요. 입력창에 지시가 남아 있을 수 있으니 사용자가 확인해 주세요",
                ));
            }
            // 알려진 승인 표식이 아니어도, "우리가 넣은 글이 입력창에 그대로 있다"고 확실히 보이지 않으면
            // Enter를 보내지 않는다(다른 창이 끼어들었을 수 있다).
            let hook = self.host.hook(&target.id);
            if matches!(hook, Some(Live::Waiting { .. })) {
                return Err(ApiError::new(
                    409,
                    "지시를 붙여넣은 뒤 승인을 기다리는 상태가 되어 Enter를 보내지 않았어요. 입력창에 지시가 남아 있을 수 있으니 사용자가 확인해 주세요",
                ));
            }
            let intact = match target.agent {
                Agent::Claude => matches!(
                    classify(Agent::Claude, hook.as_ref(), "", u64::MAX),
                    AgentState::Idle
                ),
                // 지금 입력줄만 본다(위쪽 `›` 줄은 이미 제출한 지시 기록이다).
                Agent::Codex => {
                    !has_working_line(&screen)
                        && current_input_line(&screen).is_some_and(|l| draft_is_in_input_checked(&l, text, !marker_before))
                }
                _ => false,
            };
            if intact {
                before = current_input_line(&screen);
                break;
            }
            tries += 1;
            if tries >= INTACT_TRIES {
                return Err(ApiError::new(
                    409,
                    "지시를 붙여넣은 뒤 화면을 알아볼 수 없어 Enter를 보내지 않았어요. 입력창에 지시가 남아 있을 수 있으니 사용자가 확인해 주세요",
                ));
            }
        }
        self.no_human_input_since(&target.id, seen)?;
        self.host
            .write(&target.id, run, b"\r".to_vec())
            .map_err(|m| ApiError::new(500, m))?;
        if target.agent == Agent::Codex {
            self.resend_enter_if_unsubmitted(target, run, text, !marker_before, before.as_deref(), seen)?;
        }
        Ok(())
    }
}

impl<H: Host> ControlApi for Control<H> {
    fn sessions(&self, caller: Option<&str>) -> Vec<SessionInfo> {
        let rows = self.host.rows();
        let mine = caller.and_then(|c| rows.iter().find(|r| r.id == c)).and_then(|r| r.group.clone());
        rows.iter().map(|r| self.info(r, caller, mine.as_deref())).collect()
    }

    fn screen(&self, caller: Option<&str>, id: &str, lines: usize) -> Result<String, ApiError> {
        // 찍기 직전 시각까지 끝난 작업만 "읽음"으로 본다(이 뒤에 끝난 작업은 찍은 화면에 없다). 찍기에 실패하면 지우지 않는다.
        let at = self.before_read();
        let (row, snap) = self.live(id, caller)?;
        self.read_by(caller, &row.id, at);
        // 사람이 결과를 읽는 용도라 화면 위로 밀려난 줄까지 포함한다.
        Ok(render_history(&snap.bytes, snap.cols, snap.rows, lines))
    }

    fn send(
        &self,
        caller: Option<&str>,
        id: &str,
        text: &str,
        wait: Option<u64>,
    ) -> Result<(), ApiError> {
        self.deliver(caller, id, text, wait, None, true).map(|_| ())
    }

    fn send_unlogged(&self, caller: Option<&str>, id: &str, text: &str, wait: Option<u64>) -> Result<Sent, ApiError> {
        // handoff(호출 세션이 있는 비기록 전송): 워크플로 구성원은 같은 Run 구성원에게만 넘길 수 있다.
        // 대상은 한 번만 정하고, 처음 본 워크플로 범위를 기다린 뒤 첫 쓰기 직전에 다시 확인한다.
        if caller.is_none() {
            return self.deliver(caller, id, text, wait, None, false).map(|_| Sent::Now);
        }
        let target = self.resolve(id, caller)?;
        let (scope, mark) = self.wf_check_handoff(caller, &target.id)?;
        let mut text = sanitize(text).map_err(|m| ApiError::new(400, m))?;
        let same_run = mark.is_some();
        if let Some(mark) = mark {
            // 표시를 붙인 최종 본문으로 길이 한도를 다시 본다.
            text = sanitize(&crate::workflow::handoff_body(&mark, &text)).map_err(|m| ApiError::new(400, m))?;
        }
        // 앞 단계 세션은 넘긴 일이 끝나기를 기다리는 동안 "작업 중"이다. 거절하면 되돌림을 받을 수 없으므로 맡겨 두고 바로 돌아간다.
        if same_run && wait.is_none() && caller != Some(target.id.as_str()) && self.is_working(&target) {
            return self.queue_handoff(&target.id, &text, HandedOff { from: caller.unwrap_or_default().to_string(), scope }).map(|()| Sent::Later).map_err(|m| ApiError::new(409, m));
        }
        let gate = || self.wf_recheck_handoff(caller, &target.id, &scope);
        self.deliver_to(caller, &target, &text, wait, None, false, &gate).map(|_| Sent::Now)
    }

    fn take_handoffs(&self, caller: Option<&str>) -> Vec<String> {
        caller.map(|c| self.take_queued_handoffs(c)).unwrap_or_default()
    }

    fn send_notify(&self, caller: Option<&str>, id: &str, text: &str, wait: Option<u64>) -> Result<Option<String>, ApiError> {
        // 호출 세션의 실행 번호는 요청을 받은 때로 고정한다(--wait 동안 다시 시작되면 회신하지 않는다).
        let caller_run = caller.and_then(|c| self.running_run(c));
        // 작업 표식은 deliver가 잠금 안에서 보내기 직전에 잡는다(이 뒤의 훅 이벤트만 "일을 시작했다"로 본다).
        let (target, run, mark) = self.deliver(caller, id, text, wait, None, true)?;
        Ok(self.watch(caller, caller_run, &target, run, mark).err())
    }

    fn wait(&self, caller: Option<&str>, id: &str, idle: u64, timeout: u64) -> Result<WaitResult, ApiError> {
        let row = self.resolve(id, caller)?;
        if !controllable(row.agent) {
            return Err(ApiError::new(
                403,
                "에이전트(Claude·Codex)로 띄운 세션만 다룰 수 있어요",
            ));
        }
        let deadline = Instant::now() + Duration::from_secs(timeout.min(MAX_TIMEOUT_SEC));
        let ended = WaitResult { ended: true, timed_out: false };
        let mut pinned: Option<u64> = None;
        loop {
            // 출력 버퍼를 복사하지 않는 가벼운 조회만 쓴다.
            let Some(act) = self.host.activity(&row.id).filter(|a| !a.exited) else {
                return Ok(ended);
            };
            match pinned {
                // 기다리는 동안 다시 시작됐으면 처음 보던 실행은 끝난 것이다.
                Some(run) if run != act.run => return Ok(ended),
                _ => pinned = Some(act.run),
            }
            if act.idle_ms >= idle.min(MAX_TIMEOUT_SEC).saturating_mul(1000) {
                return Ok(WaitResult { ended: false, timed_out: false });
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(WaitResult { ended: false, timed_out: true });
            }
            std::thread::sleep(self.poll.min(left));
        }
    }

    fn spawn(
        &self,
        caller: Option<&str>,
        agent: &str,
        project: Option<&str>,
        prompt: Option<&str>,
        wait: Option<u64>,
        notify: bool,
    ) -> Result<SpawnResult, ApiError> {
        let kind = match agent {
            "codex" => Agent::Codex,
            "claude" => Agent::Claude,
            _ => return Err(ApiError::new(400, "codex 또는 claude만 띄울 수 있어요")),
        };
        // 첫 지시는 아무것도 띄우기 전에 보통 지시와 같은 규칙으로 검사한다.
        let prompt = prompt.map(sanitize).transpose().map_err(|m| ApiError::new(400, m))?;
        // 회신받을 호출 세션의 실행 번호는 요청을 받은 때로 고정한다(기다리는 동안 다시 시작되면 회신하지 않는다).
        let caller_run = caller.and_then(|c| self.running_run(c));
        // (실행 번호, 지시 전 작업 표식)
        let (info, how, delivered) = match self.spawn_or_reuse(caller, kind, project, prompt.as_deref())? {
            Spawned::New(info, run) => (info, "first", Some((run, 0))),
            Spawned::Reused(row) => {
                // 이미 실행 중인 세션에는 보통 지시와 같은 안전 검사를 거쳐 보낸다(spawn 잠금 밖에서 기다린다).
                let delivered = match &prompt {
                    Some(text) => Some(
                        self.deliver(caller, &row.id, text, Some(wait.unwrap_or(SPAWN_SEND_WAIT_SEC)), None, true)
                            .map_err(|mut e| {
                                e.message = format!("{} 세션은 이미 실행 중이지만 첫 지시를 보내지 못했어요: {}", row.id, e.message);
                                e
                            })?,
                    )
                    .map(|(_, run, mark)| (run, mark)),
                    None => None,
                };
                let rows = self.host.rows();
                let mine = caller.and_then(|c| rows.iter().find(|r| r.id == c)).and_then(|r| r.group.as_deref());
                (self.info(&row, caller, mine), "sent", delivered)
            }
        };
        let prompt = prompt.map(|_| how);
        // 감시는 첫 지시를 실제로 받은 세션(id·실행 번호)으로 등록한다.
        let (notify, warning) = match (notify, prompt, delivered) {
            (false, ..) => (None, None),
            (true, None, _) => (Some(false), Some("--notify는 --prompt와 함께 써야 해요. 무시했어요".to_string())),
            (true, Some(_), None) => (Some(false), Some("--notify를 등록하지 못했어요".to_string())),
            (true, Some(_), Some((run, mark))) => match self.watch(caller, caller_run, &info.id, run, mark) {
                Ok(()) => (Some(true), None),
                Err(w) => (Some(false), Some(w)),
            },
        };
        Ok(SpawnResult { info, prompt, notify, warning })
    }

    fn workflow_step(&self, caller: Option<&str>, no: usize, done: bool) -> Result<serde_json::Value, ApiError> {
        self.wf_step(caller, no, done)
    }

    fn workflow_guide(&self, caller: Option<&str>) -> Result<String, ApiError> {
        self.wf_guide(caller)
    }

    fn workflow_context(&self, caller: Option<&str>) -> Result<String, ApiError> {
        self.wf_context(caller)
    }

    fn workflow_lessons(&self, caller: Option<&str>) -> Result<serde_json::Value, ApiError> {
        self.wf_lessons(caller)
    }
}

/// 새 세션 첫 지시(시작 인자)의 최대 글자 수. `workspace::MAX_PROMPT`와 같게 둔다.
const FIRST_PROMPT_MAX: usize = 4000;

/// 이미 실행 중인 세션에 첫 지시를 보낼 때 쉬기를 기다리는 기본 시간(초).
const SPAWN_SEND_WAIT_SEC: u64 = 60;

enum Spawned {
    /// 새 세션의 모습과 시작한 실행 번호.
    New(SessionInfo, u64),
    Reused(SessionRow),
}

impl<H: Host> Control<H> {
    /// 같은 프로젝트에 같은 종류가 실행 중이면 그 줄을, 없으면 새로 띄운 세션의 모습을 돌려준다.
    fn spawn_or_reuse(&self, caller: Option<&str>, kind: Agent, project: Option<&str>, prompt: Option<&str>) -> Result<Spawned, ApiError> {
        // 같은 요청이 겹쳐 숨김 세션이 둘 생기지 않게 확인부터 시작까지 한 번에 하나씩 한다.
        let _serial = self.spawn_lock.lock().unwrap_or_else(PoisonError::into_inner);
        let rows = self.host.rows();
        let projects = self.host.projects();
        let project_id = match (project, caller) {
            (Some(p), _) => {
                // 이름이 같거나, 경로가 그 프로젝트 폴더 안이면 그 프로젝트다(가장 깊은 폴더 우선).
                let want = norm(p);
                projects
                    .iter()
                    .filter(|r| {
                        r.name.to_lowercase() == p.to_lowercase() || {
                            let root = norm(&r.path);
                            want == root || want.starts_with(&format!("{root}\\"))
                        }
                    })
                    .max_by_key(|r| norm(&r.path).len())
                    .map(|r| r.id.clone())
                    .ok_or_else(|| ApiError::new(404, format!("등록된 프로젝트를 찾을 수 없어요: {p}")))?
            }
            (None, Some(c)) => rows
                .iter()
                .find(|r| r.id == c)
                .map(|r| r.project_id.clone())
                .ok_or_else(|| ApiError::new(404, "호출한 세션을 찾을 수 없어요"))?,
            (None, None) => {
                return Err(ApiError::new(400, "프로젝트를 알 수 없어요. --project로 지정해 주세요"));
            }
        };
        // 같은 프로젝트에 같은 종류가 실행 중이면 그것을 쓴다.
        // 호출한 세션의 묶음에 있는 것을 먼저 쓴다(`min_by_key`는 같은 값이면 앞의 것).
        let my_group = rows.iter().find(|r| caller == Some(r.id.as_str())).and_then(|r| r.group.clone());
        let reusable = rows
            .iter()
            .filter(|r| {
                r.project_id == project_id
                    && r.agent == kind
                    // 첫 지시를 맡기려는 것이면 호출한 세션 자신은 쓰지 않는다(자기에게는 보낼 수 없다).
                    && (prompt.is_none() || caller != Some(r.id.as_str()))
                    && self.host.activity(&r.id).is_some_and(|a| !a.exited)
            })
            .min_by_key(|r| my_group.is_none() || r.group != my_group);
        if let Some(row) = reusable {
            return Ok(Spawned::Reused(row.clone()));
        }
        if let Some(text) = prompt {
            // 시작 인자는 `workspace::MAX_PROMPT`(4000자)까지라 새 세션에서만 더 짧다. 입력 오류이니 400으로 알린다.
            if text.chars().count() > FIRST_PROMPT_MAX {
                return Err(ApiError::new(400, format!("새 세션의 첫 지시는 {FIRST_PROMPT_MAX}자까지 넣을 수 있어요. 띄운 뒤 send로 보내 주세요")));
            }
            // Windows 셸 인자로 바꾸면 끝의 역슬래시가 지워진다. 남는 글이 없으면 지시가 빠진 채 시작된다.
            if text.trim_matches(|c: char| c == '\\' || c.is_whitespace()).is_empty() {
                return Err(ApiError::new(400, "첫 지시에 보낼 내용이 없어요"));
            }
        }
        let (id, run) = self
            .host
            .start_hidden(&project_id, kind, prompt.unwrap_or(""))
            .map_err(|m| ApiError::new(500, m))?;
        // 새 세션과 호출자의 묶음은 같은 목록 한 번에서 구한다.
        let rows = self.host.rows();
        let row = rows
            .iter()
            .find(|r| r.id == id)
            .ok_or_else(|| ApiError::new(500, "새 세션을 찾을 수 없어요"))?;
        let mine = caller.and_then(|c| rows.iter().find(|r| r.id == c)).and_then(|r| r.group.as_deref());
        Ok(Spawned::New(self.info(row, caller, mine), run))
    }
}

#[cfg(test)]
pub(super) mod test_support {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    pub const IDLE_SCREEN: &str = "> OpenAI Codex\n\n› Ask Codex to do anything\n\n? for shortcuts";
    pub const WORKING_SCREEN: &str = "• Working (5s • esc to interrupt)\n\n› Ask Codex to do anything";
    pub const APPROVAL_SCREEN: &str = "Would you like to run the following command?\n\n› 1. Yes, proceed (y)\n\nPress enter to confirm or esc to cancel";

    #[derive(Clone)]
    pub struct Fake {
        pub project: String,
        pub agent: Agent,
        pub screen: String,
        pub idle_ms: u64,
        pub running: bool,
        pub exit_code: Option<u32>,
        pub bracketed: bool,
        pub hook: Option<Live>,
        pub run: u64,
        /// 첫 쓰기가 일어나면 화면이 이렇게 바뀐다(붙여넣은 뒤 승인 질문이 뜨는 경우).
        pub after_write_screen: Option<String>,
        /// `snapshot`이 느린 척한다(경합 시험용).
        pub slow_snapshot: bool,
        /// 첫 쓰기가 일어나면 훅 상태가 이렇게 바뀐다.
        pub after_write_hook: Option<Live>,
        /// 긴 글은 Codex가 입력창에 늦게 그린다: 붙여넣은 뒤 이 횟수만큼 `snapshot`을 부른 다음에야 글이 보인다.
        pub draft_after_snapshots: usize,
        /// 아직 그려지지 않은 글 화면(남은 `snapshot` 횟수, 화면).
        pub pending: Option<(usize, String)>,
        /// 묶음 id(같은 묶음의 세션끼리는 종류 이름을 먼저 서로에게 푼다).
        pub group: Option<String>,
        /// 앞의 Enter 몇 번은 제출되지 않고 씹힌다(Codex가 줄바꿈으로 받는 경우).
        pub enter_swallowed: usize,
        /// Enter가 제출되면 화면이 이렇게 바뀐다(없으면 작업 화면).
        pub after_enter_screen: Option<String>,
    }

    impl Fake {
        pub fn codex(screen: &str) -> Self {
            Fake { project: "p1".into(), agent: Agent::Codex, screen: screen.into(), idle_ms: 60_000, running: true, exit_code: None, bracketed: true, hook: None, run: 3, after_write_screen: None, slow_snapshot: false, after_write_hook: None, draft_after_snapshots: 0, pending: None, group: None, enter_swallowed: 0, after_enter_screen: None }
        }
    }

    #[derive(Default)]
    pub struct Inner {
        pub sessions: HashMap<String, Fake>,
        pub writes: Vec<(String, Vec<u8>)>,
        pub logs: Vec<String>,
        pub started: Vec<(String, Agent)>,
        pub snapshot_calls: usize,
        pub prompts: Vec<String>,
        pub queue_events: Vec<(String, super::super::delegate::QueueView)>,
        /// 워크플로 시험용 데이터 폴더와 프로젝트 목록(없으면 기본값).
        pub data_dir: Option<std::path::PathBuf>,
        pub projects: Option<Vec<ProjectRow>>,
        /// 기다리는 사이의 상태 변화를 흉내 낸다: 남은 호출 횟수가 0이 되는 `rows`·`activity`에서 한 번 실행한다.
        pub on_rows: Option<(usize, Change)>,
        pub on_activity: Option<(usize, Change)>,
    }

    pub type Change = Box<dyn FnOnce(&mut HashMap<String, Fake>) + Send>;

    fn fire(slot: &mut Option<(usize, Change)>, sessions: &mut HashMap<String, Fake>) {
        let Some((left, change)) = slot.take() else { return };
        if left > 1 {
            *slot = Some((left - 1, change));
        } else {
            change(sessions);
        }
    }

    #[derive(Clone, Default)]
    pub struct FakeHost(pub Arc<Mutex<Inner>>);

    impl FakeHost {
        pub fn with(sessions: &[(&str, Fake)]) -> Self {
            let host = FakeHost::default();
            for (id, f) in sessions {
                host.0.lock().unwrap().sessions.insert((*id).into(), f.clone());
            }
            host
        }
        pub fn set(&self, id: &str, f: impl FnOnce(&mut Fake)) {
            f(self.0.lock().unwrap().sessions.get_mut(id).unwrap());
        }
        pub fn writes(&self) -> Vec<(String, Vec<u8>)> {
            self.0.lock().unwrap().writes.clone()
        }
    }

    impl Host for FakeHost {
        fn rows(&self) -> Vec<SessionRow> {
            let mut guard = self.0.lock().unwrap();
            let inner = &mut *guard;
            fire(&mut inner.on_rows, &mut inner.sessions);
            let mut rows: Vec<SessionRow> = inner
                .sessions
                .iter()
                .map(|(id, f)| SessionRow {
                    id: id.clone(),
                    project_id: f.project.clone(),
                    name: format!("이름-{id}"),
                    project: if f.project == "p1" { "lmux".into() } else { "other".into() },
                    project_path: if f.project == "p1" { "C:\\lmux".into() } else { "C:\\other".into() },
                    agent: f.agent,
                    shell: "cmd".into(),
                    place: if id == "s1" { "1번 패널".into() } else { "숨김".into() },
                    group: f.group.clone(),
                    group_name: f.group.as_ref().map(|g| format!("묶음-{g}")),
                })
                .collect();
            rows.sort_by(|a, b| a.id.cmp(&b.id));
            rows
        }
        fn data_dir(&self) -> Option<std::path::PathBuf> {
            self.0.lock().unwrap().data_dir.clone()
        }
        fn projects(&self) -> Vec<ProjectRow> {
            if let Some(list) = self.0.lock().unwrap().projects.clone() {
                return list;
            }
            vec![
                ProjectRow { id: "p1".into(), name: "lmux".into(), path: "C:\\lmux".into() },
                ProjectRow { id: "p2".into(), name: "other".into(), path: "C:\\other".into() },
            ]
        }
        fn hook(&self, id: &str) -> Option<Live> {
            self.0.lock().unwrap().sessions.get(id).and_then(|f| f.hook.clone())
        }
        fn activity(&self, id: &str) -> Option<Activity> {
            let mut guard = self.0.lock().unwrap();
            let inner = &mut *guard;
            fire(&mut inner.on_activity, &mut inner.sessions);
            let f = inner.sessions.get(id)?;
            f.running.then(|| Activity { run: f.run, exited: f.exit_code.is_some(), idle_ms: f.idle_ms })
        }
        fn snapshot(&self, id: &str) -> Option<Snapshot> {
            let slow = self.0.lock().unwrap().sessions.get(id).is_some_and(|f| f.slow_snapshot);
            if slow {
                std::thread::sleep(Duration::from_millis(4));
            }
            let mut inner = self.0.lock().unwrap();
            inner.snapshot_calls += 1;
            let f = inner.sessions.get_mut(id)?;
            if let Some((left, screen)) = f.pending.as_mut() {
                if *left == 0 {
                    f.screen = std::mem::take(screen);
                    f.pending = None;
                } else {
                    *left -= 1;
                }
            }
            f.running.then(|| Snapshot {
                bytes: f.screen.replace('\n', "\r\n").into_bytes(),
                cols: 80,
                rows: 24,
                run: f.run,
                exit_code: f.exit_code,
                idle_ms: f.idle_ms,
                bracketed_paste: f.bracketed,
            })
        }
        fn write(&self, id: &str, _run: u64, data: Vec<u8>) -> Result<(), String> {
            let mut inner = self.0.lock().unwrap();
            // 붙여넣기(Enter가 아닌 쓰기)마다 입력줄에 글이 그려진다.
            let first = data != b"\r";
            inner.writes.push((id.into(), data.clone()));
            if data == b"\r" && let Some(f) = inner.sessions.get_mut(id) {
                if f.agent == Agent::Codex && f.enter_swallowed > 0 {
                    f.enter_swallowed -= 1; // 이 Enter는 씹힌다(글이 입력창에 그대로)
                } else if f.agent == Agent::Codex && f.after_write_screen.is_none() {
                    // 제출되어 일하기 시작한다
                    f.screen = f.after_enter_screen.take().unwrap_or_else(|| WORKING_SCREEN.into());
                }
            }
            if first && let Some(f) = inner.sessions.get_mut(id) {
                if let Some(screen) = f.after_write_screen.take() {
                    f.screen = screen;
                } else if f.agent == Agent::Codex {
                    // 실제 Codex처럼 붙여넣은 글이 입력줄에 보이고 안내가 모델·폴더 줄로 바뀐다.
                    let text = String::from_utf8_lossy(&data).replace("\x1b[200~", "").replace("\x1b[201~", "");
                    let drawn = format!("› {}\n\n  GPT-6.2-Sol medium · C:\\work", text.lines().next().unwrap_or(""));
                    if f.draft_after_snapshots > 0 {
                        f.pending = Some((f.draft_after_snapshots, drawn));
                    } else {
                        f.screen = drawn;
                    }
                }
                if let Some(hook) = f.after_write_hook.take() {
                    f.hook = Some(hook);
                }
            }
            Ok(())
        }
        fn queue_changed(&self, id: &str, queue: &super::super::delegate::QueueView) {
            self.0.lock().unwrap().queue_events.push((id.into(), queue.clone()));
        }
        fn log_send(&self, caller: Option<&str>, target: &str, text: &str) {
            self.0.lock().unwrap().logs.push(format!("{caller:?}->{target}:{text}"));
        }
        fn start_hidden(&self, project_id: &str, agent: Agent, prompt: &str) -> Result<(String, u64), String> {
            std::thread::sleep(Duration::from_millis(10));
            let mut inner = self.0.lock().unwrap();
            inner.started.push((project_id.into(), agent));
            inner.prompts.push(prompt.into());
            let fake = Fake { project: project_id.into(), agent, ..Fake::codex(IDLE_SCREEN) };
            let run = fake.run;
            inner.sessions.insert("new".into(), fake);
            Ok(("new".into(), run))
        }
    }

    pub fn control(host: &FakeHost) -> Control<FakeHost> {
        Control::with_timing(host.clone(), Duration::from_millis(10), Duration::from_millis(5))
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use super::test_support::*;
    use crate::control::state::AgentState;
    use std::sync::Arc;

    fn status(r: Result<(), ApiError>) -> u16 {
        r.unwrap_err().status
    }

    #[test]
    fn list_marks_self_hidden_and_state() {
        let host = FakeHost::with(&[
            ("s1", Fake { agent: Agent::Claude, hook: Some(Live::Working), ..Fake::codex("") }),
            ("s2", Fake::codex(WORKING_SCREEN)),
            ("s3", Fake { agent: Agent::None, ..Fake::codex("") }),
        ]);
        let list = control(&host).sessions(Some("s1"));
        let by = |id: &str| list.iter().find(|i| i.id == id).unwrap().clone();
        assert!(by("s1").is_self && !by("s2").is_self);
        assert_eq!(by("s1").place, "1번 패널");
        assert_eq!(by("s2").place, "숨김");
        assert_eq!(by("s1").state, AgentState::Working);
        assert_eq!(by("s2").state, AgentState::Working);
        assert_eq!(by("s3").state, AgentState::Unknown, "에이전트가 아니면 알 수 없음");
        assert_eq!(by("s2").agent, "codex");
        assert_eq!(by("s2").idle_sec, 60);
    }

    #[test]
    fn list_shows_a_stopped_session_as_not_running() {
        let host = FakeHost::with(&[("s2", Fake { running: false, ..Fake::codex(IDLE_SCREEN) })]);
        let info = control(&host).sessions(None).remove(0);
        assert!(!info.running);
        assert_eq!(info.state, AgentState::Unknown);
    }

    #[test]
    fn kind_name_with_two_running_sessions_is_409_with_candidates() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN)), ("s3", Fake::codex(IDLE_SCREEN))]);
        let err = control(&host).send(Some("s1"), "codex", "hi", None).unwrap_err();
        assert_eq!(err.status, 409);
        assert_eq!(err.candidates.len(), 2);
        assert!(host.writes().is_empty(), "자동으로 고르지 않는다");
    }

    #[test]
    fn kind_name_ignores_stopped_sessions_and_none_is_404_with_spawn_hint() {
        let host = FakeHost::with(&[("s2", Fake { running: false, ..Fake::codex(IDLE_SCREEN) })]);
        let err = control(&host).send(None, "codex", "hi", None).unwrap_err();
        assert_eq!(err.status, 404);
        assert!(err.message.contains("spawn"), "{}", err.message);
        // 실행 중인 하나만 있으면 그것을 고른다.
        let host = FakeHost::with(&[("s2", Fake { running: false, ..Fake::codex(IDLE_SCREEN) }), ("s3", Fake::codex(IDLE_SCREEN))]);
        control(&host).send(Some("s1"), "codex", "hi", None).unwrap();
        assert_eq!(host.writes()[0].0, "s3");
    }

    #[test]
    fn unknown_id_is_404() {
        let host = FakeHost::with(&[]);
        assert_eq!(status(control(&host).send(None, "zzz", "hi", None)), 404);
        assert_eq!(control(&host).screen(None, "zzz", 10).unwrap_err().status, 404);
    }

    #[test]
    fn send_screen_and_wait_reject_sessions_that_are_not_claude_or_codex() {
        let host = FakeHost::with(&[
            ("s2", Fake { agent: Agent::None, ..Fake::codex(IDLE_SCREEN) }),
            ("s3", Fake { agent: Agent::Custom, ..Fake::codex(IDLE_SCREEN) }),
        ]);
        let c = control(&host);
        for id in ["s2", "s3"] {
            assert_eq!(status(c.send(None, id, "hi", None)), 403, "{id}");
            assert_eq!(c.screen(None, id, 10).unwrap_err().status, 403, "{id}");
            assert_eq!(c.wait(None, id, 1, 1).unwrap_err().status, 403, "{id}");
        }
        assert!(host.writes().is_empty());
    }

    #[test]
    fn send_to_self_and_to_an_ended_or_stopped_session_is_rejected() {
        let host = FakeHost::with(&[
            ("s1", Fake::codex(IDLE_SCREEN)),
            ("s2", Fake { exit_code: Some(0), ..Fake::codex(IDLE_SCREEN) }),
            ("s3", Fake { running: false, ..Fake::codex(IDLE_SCREEN) }),
        ]);
        let c = control(&host);
        assert_eq!(status(c.send(Some("s1"), "s1", "hi", None)), 409);
        assert_eq!(status(c.send(None, "s2", "hi", None)), 409);
        assert_eq!(status(c.send(None, "s3", "hi", None)), 409);
        assert!(host.writes().is_empty());
    }

    #[test]
    fn send_while_working_waiting_or_unknown_is_409_with_the_reason() {
        let host = FakeHost::with(&[
            ("w", Fake::codex(WORKING_SCREEN)),
            ("a", Fake::codex(APPROVAL_SCREEN)),
            ("u", Fake::codex("아무 표식 없음")),
        ]);
        let c = control(&host);
        let w = c.send(None, "w", "hi", None).unwrap_err();
        let a = c.send(None, "a", "hi", None).unwrap_err();
        let u = c.send(None, "u", "hi", None).unwrap_err();
        assert_eq!((w.status, a.status, u.status), (409, 409, 409));
        assert!(w.message.contains("작업 중"), "{}", w.message);
        assert!(a.message.contains("승인"), "{}", a.message);
        assert!(u.message.contains("알 수 없"), "{}", u.message);
        assert!(host.writes().is_empty(), "거절하면 아무것도 쓰지 않는다");
    }

    #[test]
    fn a_just_finished_codex_is_not_sent_to() {
        let host = FakeHost::with(&[("s2", Fake { idle_ms: 500, ..Fake::codex(IDLE_SCREEN) })]);
        assert_eq!(status(control(&host).send(None, "s2", "hi", None)), 409);
    }

    #[test]
    fn send_rejects_control_chars_and_empty_text() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        let c = control(&host);
        assert_eq!(status(c.send(None, "s2", "a\x1b[31m", None)), 400);
        assert_eq!(status(c.send(None, "s2", "  ", None)), 400);
        assert!(host.writes().is_empty());
    }

    #[test]
    fn send_writes_a_bracketed_payload_then_enter_and_logs() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        control(&host).send(Some("s1"), "s2", "검증해 줘\n두 번째 줄\n", None).unwrap();
        let writes = host.writes();
        let mut want = b"\x1b[200~".to_vec();
        want.extend_from_slice("검증해 줘\n두 번째 줄".as_bytes());
        want.extend_from_slice(b"\x1b[201~");
        assert_eq!(writes, vec![("s2".to_string(), want), ("s2".to_string(), b"\r".to_vec())]);
        assert_eq!(host.0.lock().unwrap().logs, vec!["Some(\"s1\")->s2:검증해 줘\n두 번째 줄".to_string()]);
    }

    #[test]
    fn unlogged_send_delivers_but_never_logs_the_instruction_text() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        control(&host).send_unlogged(Some("s1"), "s2", "비밀 업무 지시", None).unwrap();
        assert_eq!(host.writes().len(), 2, "전달은 된다");
        let logs = host.0.lock().unwrap().logs.clone();
        assert_eq!(logs.len(), 1);
        assert!(!logs[0].contains("비밀"), "{logs:?}");
    }

    #[test]
    fn enter_is_sent_again_when_codex_swallowed_it_and_the_draft_is_still_in_the_input() {
        let host = FakeHost::with(&[("s2", Fake { enter_swallowed: 1, ..Fake::codex(IDLE_SCREEN) })]);
        control(&host).send(Some("s1"), "s2", "검증해 줘", None).unwrap();
        let enters = host.writes().iter().filter(|(_, d)| d == b"\r").count();
        assert_eq!(enters, 2, "첫 Enter가 씹혔으니 한 번 더");
    }

    #[test]
    fn a_draft_still_in_the_input_after_the_last_retry_is_a_failure_after_paste() {
        let host = FakeHost::with(&[("s2", Fake { enter_swallowed: 10, ..Fake::codex(IDLE_SCREEN) })]);
        let err = control(&host).send(Some("s1"), "s2", "검증해 줘", None).unwrap_err();
        assert!(err.pasted && err.message.contains("그대로"), "{err:?}");
        assert_eq!(host.writes().iter().filter(|(_, d)| d == b"\r").count(), 1 + SUBMIT_RETRIES as usize);
    }

    #[test]
    fn the_submitted_instruction_left_above_is_not_taken_for_the_current_draft() {
        // 제출 뒤 작업 줄이 늦게 뜨고, 위쪽 기록에 지시가, 아래 입력줄에는 사람이 새로 쓰는 글이 있다.
        let later = "› 검증해 줘\n\n› 사람이 새로 쓰는 글\n\n  ? for shortcuts";
        let host = FakeHost::with(&[("s2", Fake { after_enter_screen: Some(later.into()), ..Fake::codex(IDLE_SCREEN) })]);
        control(&host).send(Some("s1"), "s2", "검증해 줘", None).unwrap();
        assert_eq!(host.writes().iter().filter(|(_, d)| d == b"\r").count(), 1, "사람의 초안에 Enter를 다시 보내면 안 된다");
    }

    #[test]
    fn enter_is_not_repeated_once_codex_is_working() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        control(&host).send(Some("s1"), "s2", "검증해 줘", None).unwrap();
        assert_eq!(host.writes().iter().filter(|(_, d)| d == b"\r").count(), 1);
    }

    #[test]
    fn enter_waits_for_a_slow_draft_to_appear_in_the_input() {
        // 긴 글은 Codex가 입력창에 늦게 그린다. 몇 번 더 확인해 보이면 Enter를 보낸다.
        let host = FakeHost::with(&[("s2", Fake { draft_after_snapshots: 4, ..Fake::codex(IDLE_SCREEN) })]);
        control(&host).send(Some("s1"), "s2", "아주 긴 지시", None).unwrap();
        let writes = host.writes();
        assert_eq!(writes.last().unwrap().1, b"\r");
    }

    #[test]
    fn enter_is_withheld_when_a_collapsed_paste_marker_was_already_on_screen_before_pasting() {
        // 이전에 남은 표식으로 "우리 글이 들어갔다"고 착각하면 엉뚱한 입력을 제출할 수 있다.
        let old = "> OpenAI Codex\n\n› [Pasted Content 99 chars]\n\n? for shortcuts";
        let host = FakeHost::with(&[("s2", Fake { draft_after_snapshots: 1_000_000, ..Fake::codex(old) })]);
        let long = "가나다라 ".repeat(400);
        let err = control(&host).send(Some("s1"), "s2", &long, None).unwrap_err();
        assert_eq!(err.status, 409);
        assert!(host.writes().iter().all(|(_, d)| d != b"\r"), "Enter를 보내면 안 된다");
    }

    #[test]
    fn enter_is_sent_when_a_long_paste_newly_collapses_into_a_marker() {
        let collapsed = "› [Pasted Content 2662 chars]\n\n  GPT-6.2-Sol medium · C:\\work";
        let host = FakeHost::with(&[("s2", Fake { after_write_screen: Some(collapsed.into()), ..Fake::codex(IDLE_SCREEN) })]);
        let long = "가나다라 ".repeat(400);
        control(&host).send(Some("s1"), "s2", &long, None).unwrap();
        assert_eq!(host.writes().last().unwrap().1, b"\r");
    }

    #[test]
    fn enter_is_still_withheld_when_the_draft_never_appears() {
        let host = FakeHost::with(&[("s2", Fake { draft_after_snapshots: 1_000_000, ..Fake::codex(IDLE_SCREEN) })]);
        let err = control(&host).send(Some("s1"), "s2", "지시", None).unwrap_err();
        assert_eq!(err.status, 409);
        assert!(host.writes().iter().all(|(_, d)| d != b"\r"), "Enter를 보내면 안 된다");
    }

    /// 워크플로 구성원이 Run 밖 세션으로 넘기면 403이고 아무것도 쓰지 않는다.
    #[test]
    fn handoff_to_a_session_outside_the_run_is_403_and_writes_nothing() {
        use crate::workflow::{Edge, Node, Workflow};
        let d = tempfile::tempdir().unwrap();
        let node = |id: &str| Node { id: id.into(), title: id.into(), agent: "codex".into(), model: String::new(), account: String::new(), skills: vec![], readonly: false, prompt: String::new(), guide: String::new(), x: 0.0, y: 0.0 };
        let wf = Workflow {
            id: "w".into(),
            name: "w".into(),
            env: "WSL".into(),
            max_rounds: 3,
            nodes: vec![node("a"), node("b")],
            edges: vec![Edge { from: "a".into(), to: "b".into(), is_loop: false }],
            imported: false,
        };
        crate::wf_store::run_start(d.path(), "g:g1", &wf, "p1", vec!["s1".into(), "s2".into()], true).unwrap();
        let host = FakeHost::with(&[("s1", Fake::codex(IDLE_SCREEN)), ("s2", Fake::codex(IDLE_SCREEN)), ("s3", Fake::codex(IDLE_SCREEN))]);
        host.0.lock().unwrap().data_dir = Some(d.path().to_path_buf());
        let c = control(&host);

        let err = c.send_unlogged(Some("s1"), "s3", "다음 단계", None).unwrap_err();
        assert_eq!(err.status, 403);
        assert!(err.message.contains("구성원이 아닌"), "{}", err.message);
        assert!(host.writes().is_empty());

        c.send_unlogged(Some("s1"), "s2", "다음 단계", None).unwrap();
        assert_eq!(host.writes()[0].0, "s2", "같은 Run 구성원에게는 전달된다");
        let sent = String::from_utf8_lossy(&host.writes()[0].1).into_owned();
        assert!(sent.contains("[워크플로 1단계 → 2단계 인계]") && sent.contains("인계] 다음 단계 (다른 단계"), "{sent}");

        c.send_unlogged(Some("s3"), "s1", "그냥 부탁", None).unwrap();
        let sent = String::from_utf8_lossy(&host.writes().iter().rev().find(|(id, d)| id == "s1" && d != b"\r").unwrap().1).into_owned();
        assert!(sent.contains("그냥 부탁") && !sent.contains("인계]"), "워크플로 밖에서 보내면 붙이지 않는다: {sent}");
    }

    fn save_run(dir: &std::path::Path, key: &str, sessions: [&str; 2], started_at: u64) {
        use crate::workflow::{Edge, Node, Workflow};
        let node = |id: &str| Node { id: id.into(), title: id.into(), agent: "codex".into(), model: String::new(), account: String::new(), skills: vec![], readonly: false, prompt: String::new(), guide: String::new(), x: 0.0, y: 0.0 };
        let wf = Workflow { id: "w".into(), name: "w".into(), env: "WSL".into(), max_rounds: 3, nodes: vec![node("a"), node("b")], edges: vec![Edge { from: "a".into(), to: "b".into(), is_loop: false }], imported: false };
        crate::wf_store::run_start(dir, key, &wf, "p1", sessions.iter().map(|s| s.to_string()).collect(), true).unwrap();
        crate::wf_store::with_runs(dir, |runs| {
            runs.iter_mut().filter(|r| r.key == key).for_each(|r| r.started_at = started_at);
            Ok(())
        })
        .unwrap();
    }

    /// 같은 키로 다시 시작한 진행(시작 시각이 다르다).
    fn restart_run(dir: &std::path::Path, key: &str, started_at: u64) {
        crate::wf_store::with_runs(dir, |runs| {
            runs.iter_mut().filter(|r| r.key == key).for_each(|r| r.started_at = started_at);
            Ok(())
        })
        .unwrap();
    }

    /// 보내지 못하고 입력창에 남은 이전 인계문을 새 인계문으로 착각해 제출하지 않는다.
    #[test]
    fn a_leftover_handoff_in_the_codex_input_is_refused_before_writing() {
        let d = tempfile::tempdir().unwrap();
        save_run(d.path(), "g:g1", ["s1", "s2"], 10);
        let screen = IDLE_SCREEN.lines().map(|l| if l.trim_start().starts_with('›') { "› [워크플로 1단계 → 2단계 인계] 로그인 오류를 고쳐 주세요" } else { l }).collect::<Vec<_>>().join("\r\n");
        assert!(screen.contains("인계]"));
        let host = FakeHost::with(&[("s1", Fake::codex(IDLE_SCREEN)), ("s2", Fake::codex(&screen))]);
        host.0.lock().unwrap().data_dir = Some(d.path().to_path_buf());
        let err = control(&host).send_unlogged(Some("s1"), "s2", "본문이 다른 새 지시", None).unwrap_err();
        assert_eq!(err.status, 409, "{}", err.message);
        assert!(host.writes().is_empty());
    }

    #[test]
    fn the_handoff_mark_counts_toward_the_size_limit() {
        let d = tempfile::tempdir().unwrap();
        save_run(d.path(), "g:g1", ["s1", "s2"], 10);
        let host = FakeHost::with(&[("s1", Fake::codex(IDLE_SCREEN)), ("s2", Fake::codex(IDLE_SCREEN))]);
        host.0.lock().unwrap().data_dir = Some(d.path().to_path_buf());
        let err = control(&host).send_unlogged(Some("s1"), "s2", &"a".repeat(16 * 1024), None).unwrap_err();
        assert_eq!(err.status, 400);
        assert!(host.writes().is_empty());
    }

    /// 앞 단계(s1)는 넘긴 일이 끝나기를 기다리느라 작업 중이다. 뒤 단계(s2)가 되돌리면 맡겨 두고, s1이 꺼내 가거나 쉬게 되면 전달된다.
    #[test]
    fn a_handoff_to_a_busy_member_is_kept_until_it_can_take_it() {
        let d = tempfile::tempdir().unwrap();
        save_run(d.path(), "g:g1", ["s1", "s2"], 10);
        let host = FakeHost::with(&[("s1", Fake::codex(WORKING_SCREEN)), ("s2", Fake::codex(IDLE_SCREEN)), ("s3", Fake::codex(IDLE_SCREEN))]);
        host.0.lock().unwrap().data_dir = Some(d.path().to_path_buf());
        let c = control(&host);
        assert_eq!(c.send_unlogged(Some("s2"), "s1", "1단계를 다시 해 주세요", None).unwrap(), Sent::Later);
        assert!(host.writes().is_empty(), "일하는 중에는 쓰지 않는다");
        assert_eq!(c.queue_list("s1").items.len(), 1);

        c.queue_add("s1", "사람이 넣은 지시").unwrap();
        let got = c.take_handoffs(Some("s1"));
        assert_eq!(got.len(), 1);
        assert!(got[0].contains("[워크플로 2단계 → 1단계 인계] 1단계를 다시"), "{got:?}");
        assert_eq!(c.queue_list("s1").items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["사람이 넣은 지시"]);
        assert!(c.take_handoffs(Some("s1")).is_empty() && c.take_handoffs(None).is_empty());

        // 같은 것을 다시 보내면 한 번만 맡긴다
        for _ in 0..2 {
            assert_eq!(c.send_unlogged(Some("s2"), "s1", "또", None).unwrap(), Sent::Later);
        }
        assert_eq!(c.queue_list("s1").items.len(), 2);
        // 그사이 워크플로를 다시 시작하면 지난 진행의 되돌림은 버린다
        restart_run(d.path(), "g:g1", 20);
        assert!(c.take_handoffs(Some("s1")).is_empty());
        assert_eq!(c.queue_list("s1").items.len(), 1, "사람이 넣은 것만 남는다");
        // 워크플로 밖에서 보낸 것은 지금처럼 거절한다
        assert_eq!(c.send_unlogged(Some("s3"), "s1", "부탁", None).unwrap_err().status, 409);
    }

    /// 맡긴 뒤 워크플로가 바뀌면 쉬게 되어도 보내지 않는다.
    #[test]
    fn a_kept_handoff_of_a_replaced_run_is_dropped_instead_of_sent() {
        let d = tempfile::tempdir().unwrap();
        save_run(d.path(), "g:g1", ["s1", "s2"], 10);
        let host = FakeHost::with(&[("s1", Fake::codex(WORKING_SCREEN)), ("s2", Fake::codex(IDLE_SCREEN))]);
        host.0.lock().unwrap().data_dir = Some(d.path().to_path_buf());
        let c = control(&host);
        c.send_unlogged(Some("s2"), "s1", "다시 해 주세요", None).unwrap();
        restart_run(d.path(), "g:g1", 20);
        host.0.lock().unwrap().sessions.get_mut("s1").unwrap().screen = IDLE_SCREEN.into();
        c.tick();
        assert!(host.writes().is_empty() && c.queue_list("s1").items.is_empty());
    }

    /// 꺼내 가지 않으면(기다리던 명령이 끊긴 경우) 쉬게 된 뒤 대기열이 전달한다.
    #[test]
    fn a_kept_handoff_is_delivered_when_the_member_becomes_idle() {
        let d = tempfile::tempdir().unwrap();
        save_run(d.path(), "g:g1", ["s1", "s2"], 10);
        let host = FakeHost::with(&[("s1", Fake::codex(WORKING_SCREEN)), ("s2", Fake::codex(IDLE_SCREEN))]);
        host.0.lock().unwrap().data_dir = Some(d.path().to_path_buf());
        let c = control(&host);
        c.send_unlogged(Some("s2"), "s1", "다시 해 주세요", None).unwrap();
        c.tick();
        assert!(host.writes().is_empty());
        host.0.lock().unwrap().sessions.get_mut("s1").unwrap().screen = IDLE_SCREEN.into();
        c.tick();
        assert!(host.writes().iter().any(|(id, t)| id == "s1" && String::from_utf8_lossy(t).contains("다시 해 주세요")));
        assert!(c.take_handoffs(Some("s1")).is_empty(), "보낸 것은 다시 받지 않는다");
    }

    type Handoff = (FakeHost, Control<FakeHost>, Result<Sent, ApiError>);

    /// s1이 바쁜 s2에게 `--wait`로 넘긴다. 두 번째 상태 확인 때 `change`를 적용하고 s2가 쉬게 만든다.
    fn handoff_after_waiting(in_run: bool, change: impl FnOnce(&std::path::Path) + Send + 'static) -> Handoff {
        let d = tempfile::tempdir().unwrap();
        if in_run {
            save_run(d.path(), "g:g1", ["s1", "s2"], 10);
        }
        let host = FakeHost::with(&[("s1", Fake::codex(IDLE_SCREEN)), ("s2", Fake::codex(WORKING_SCREEN))]);
        let dir = d.path().to_path_buf();
        {
            let mut inner = host.0.lock().unwrap();
            inner.data_dir = Some(dir.clone());
            inner.on_activity = Some((2, Box::new(move |sessions| {
                change(&dir);
                sessions.get_mut("s2").unwrap().screen = IDLE_SCREEN.into();
            })));
        }
        let c = control(&host);
        let result = c.send_unlogged(Some("s1"), "s2", "다음 단계", Some(5));
        (host, c, result)
    }

    fn assert_refused_before_writing((host, c, result): Handoff, want: u16) {
        let err = result.unwrap_err();
        assert_eq!((err.status, err.pasted), (want, false), "{}", err.message);
        assert!(host.writes().is_empty());
        assert!(host.0.lock().unwrap().logs.is_empty());
        assert_eq!(c.queue_add("s2", "다음").unwrap().held, None, "남은 글 표시가 생기지 않는다");
    }

    #[test]
    fn a_handoff_is_refused_when_the_callers_run_is_removed_while_waiting() {
        let done = handoff_after_waiting(true, |d| {
            crate::wf_store::run_remove(d, "g:g1").unwrap();
        });
        assert_refused_before_writing(done, 409);
    }

    #[test]
    fn a_handoff_is_refused_when_the_callers_run_is_restarted_while_waiting() {
        let done = handoff_after_waiting(true, |d| {
            crate::wf_store::run_remove(d, "g:g1").unwrap();
            save_run(d, "g:g1", ["s1", "s2"], 20);
        });
        assert_refused_before_writing(done, 409);
    }

    /// 처음 속한 Run이 달라진 것은 새 Run에 대상이 없어도 "바뀌었다"(409)로 알린다.
    #[test]
    fn a_changed_run_is_reported_as_changed_even_if_the_new_one_excludes_the_recipient() {
        assert_refused_before_writing(handoff_after_waiting(true, |d| save_run(d, "g:g2", ["s1", "s9"], 20)), 409);
    }

    #[test]
    fn a_handoff_is_refused_when_the_recipient_moves_to_a_newer_run_while_waiting() {
        assert_refused_before_writing(handoff_after_waiting(true, |d| save_run(d, "g:g2", ["s2", "s9"], 20)), 403);
    }

    #[test]
    fn a_caller_that_joins_a_run_while_waiting_must_call_again() {
        // 인계 표시 없이 나가지 않도록, 같은 Run에 함께 들어갔어도 다시 부르게 한다.
        for peers in [["s1", "s9"], ["s1", "s2"]] {
            assert_refused_before_writing(handoff_after_waiting(false, move |d| save_run(d, "g:g1", peers, 20)), 409);
        }
    }

    #[test]
    fn a_handoff_with_an_unchanged_scope_is_sent_after_waiting() {
        for in_run in [true, false] {
            let (host, _c, result) = handoff_after_waiting(in_run, |_| {});
            result.unwrap();
            assert!(host.writes().iter().all(|(id, _)| id == "s2"), "{:?}", host.writes());
            assert_eq!(host.writes().len(), 2);
        }
    }

    #[test]
    fn a_handoff_by_kind_name_keeps_the_recipient_it_checked() {
        let d = tempfile::tempdir().unwrap();
        let stopped = Fake { running: false, ..Fake::codex(IDLE_SCREEN) };
        let host = FakeHost::with(&[("s1", Fake::codex(IDLE_SCREEN)), ("s2", Fake::codex(IDLE_SCREEN)), ("s3", stopped)]);
        {
            let mut inner = host.0.lock().unwrap();
            inner.data_dir = Some(d.path().to_path_buf());
            // 대상을 정한 뒤 s2가 꺼지고 s3가 켜진다.
            inner.on_rows = Some((2, Box::new(|sessions| {
                sessions.get_mut("s2").unwrap().running = false;
                sessions.get_mut("s3").unwrap().running = true;
            })));
        }
        let result = control(&host).send_unlogged(Some("s1"), "codex", "다음 단계", None);
        assert_eq!(result.unwrap_err().status, 409);
        assert!(host.writes().is_empty(), "검사하지 않은 세션에는 쓰지 않는다: {:?}", host.writes());
    }

    #[test]
    fn a_gated_send_refused_by_the_gate_writes_and_records_nothing() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        let c = control(&host);
        let result = c.send_gated("s2", "지시", &|| Err(ApiError::new(409, "바뀜"))).map(|()| Sent::Now);
        assert_refused_before_writing((host, c, result), 409);
    }

    #[test]
    fn a_gated_send_that_passes_goes_to_the_exact_session() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN)), ("s3", Fake::codex(IDLE_SCREEN))]);
        control(&host).send_gated("s3", "지시", &|| Ok(())).unwrap();
        assert_eq!(host.writes().len(), 2);
        assert!(host.writes().iter().all(|(id, _)| id == "s3"));
    }

    #[test]
    fn send_without_bracketed_paste_sends_plain_text() {
        let host = FakeHost::with(&[("s2", Fake { bracketed: false, ..Fake::codex(IDLE_SCREEN) })]);
        control(&host).send(None, "s2", "hi", None).unwrap();
        assert_eq!(host.writes()[0].1, b"hi");
    }

    #[test]
    fn send_with_wait_sends_once_the_target_becomes_idle() {
        let host = FakeHost::with(&[("s2", Fake::codex(WORKING_SCREEN))]);
        let h = host.clone();
        let flip = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            h.set("s2", |f| f.screen = IDLE_SCREEN.into());
        });
        control(&host).send(None, "s2", "hi", Some(5)).unwrap();
        flip.join().unwrap();
        assert_eq!(host.writes().len(), 2);
        // 시간 안에 끝나지 않으면 거절한다.
        let host = FakeHost::with(&[("s2", Fake::codex(WORKING_SCREEN))]);
        assert_eq!(status(control(&host).send(None, "s2", "hi", Some(0))), 409);
    }

    #[test]
    fn screen_renders_the_current_text() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        let text = control(&host).screen(None, "s2", 40).unwrap();
        assert!(text.contains("› Ask Codex to do anything") && !text.contains('\x1b'), "{text}");
        assert_eq!(control(&host).screen(None, "s2", 1).unwrap(), "? for shortcuts");
    }

    fn snapshot_calls(host: &FakeHost) -> usize {
        host.0.lock().unwrap().snapshot_calls
    }

    #[test]
    fn concurrent_sends_to_one_target_are_serialized_so_only_one_gets_through() {
        let host = FakeHost::with(&[("s2", Fake { slow_snapshot: true, ..Fake::codex(IDLE_SCREEN) })]);
        let c = Arc::new(control(&host));
        let handles: Vec<_> = (0..8)
            .map(|i| {
                let c = Arc::clone(&c);
                std::thread::spawn(move || c.send(Some("s1"), "s2", &format!("지시{i}"), None).is_ok())
            })
            .collect();
        let ok = handles.into_iter().map(|h| h.join().unwrap()).filter(|ok| *ok).count();
        assert_eq!(ok, 1, "동시에 보낸 8개 중 하나만 전달돼야 한다");
        assert_eq!(host.writes().len(), 2, "붙여넣기 한 번과 Enter 한 번");
    }

    #[test]
    fn a_sent_instruction_marks_the_target_busy_even_if_it_shows_no_output_yet() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        let c = control(&host);
        c.send(None, "s2", "첫째", None).unwrap();
        // 화면과 출력 시각은 그대로(아직 반응이 없다) — 그래도 방금 보냈으니 바쁘다.
        let err = c.send(None, "s2", "둘째", None).unwrap_err();
        assert_eq!(err.status, 409);
        assert!(err.message.contains("작업 중"), "{}", err.message);
        assert_eq!(host.writes().len(), 2);
    }

    #[test]
    fn enter_is_not_sent_when_an_approval_appears_after_the_paste() {
        let host = FakeHost::with(&[("s2", Fake { after_write_screen: Some(APPROVAL_SCREEN.into()), ..Fake::codex(IDLE_SCREEN) })]);
        let err = control(&host).send(None, "s2", "지시", None).unwrap_err();
        assert_eq!(err.status, 409);
        assert!(err.message.contains("승인") && err.message.contains("Enter"), "{}", err.message);
        let writes = host.writes();
        assert_eq!(writes.len(), 1, "붙여넣기만 있고 Enter는 없다: {writes:?}");
        assert!(!writes.iter().any(|(_, d)| d == b"\r"));
        assert!(host.0.lock().unwrap().logs.is_empty(), "전달 확인 전에는 기록하지 않는다");
    }

    #[test]
    fn enter_is_not_sent_when_a_claude_approval_hook_arrives_after_the_paste() {
        let host = FakeHost::with(&[(
            "s2",
            Fake { agent: Agent::Claude, hook: Some(Live::Done), after_write_hook: Some(Live::Waiting { request: "r".into() }), ..Fake::codex("") },
        )]);
        let err = control(&host).send(None, "s2", "지시", None).unwrap_err();
        assert_eq!(err.status, 409);
        assert!(err.message.contains("Enter"), "{}", err.message);
        assert_eq!(host.writes().len(), 1, "붙여넣기만 있고 Enter는 없다");
    }

    /// 실제 Codex 0.172.0에서 붙여넣은 직후 화면(입력줄에 글이 보이고 `? for shortcuts` 안내는 사라진다).
    #[test]
    fn enter_is_sent_when_the_real_codex_shows_the_pasted_draft_in_its_input_line() {
        let real = "› Reply with just the word pong. Do not use any tools.\n\n  GPT-6.2-Sol medium · ~\\work";
        let host = FakeHost::with(&[("s2", Fake { after_write_screen: Some(real.into()), ..Fake::codex(IDLE_SCREEN) })]);
        control(&host).send(None, "s2", "Reply with just the word pong. Do not use any tools.", None).unwrap();
        assert_eq!(host.writes().len(), 2, "붙여넣기와 Enter");
    }

    #[test]
    fn enter_is_not_sent_when_the_screen_becomes_unrecognizable_after_the_paste() {
        let host = FakeHost::with(&[("s2", Fake { after_write_screen: Some("모르는 화면".into()), ..Fake::codex(IDLE_SCREEN) })]);
        let err = control(&host).send(None, "s2", "지시", None).unwrap_err();
        assert_eq!(err.status, 409);
        assert!(err.message.contains("Enter") && err.message.contains("알아볼 수 없"), "{}", err.message);
        assert_eq!(host.writes().len(), 1);
    }

    #[test]
    fn a_target_restarted_while_waiting_is_not_written_to() {
        let host = FakeHost::with(&[("s2", Fake::codex(WORKING_SCREEN))]);
        let h = host.clone();
        let flip = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            h.set("s2", |f| {
                f.screen = IDLE_SCREEN.into();
                f.run = 4;
            });
        });
        let err = control(&host).send(None, "s2", "hi", Some(5)).unwrap_err();
        flip.join().unwrap();
        assert_eq!(err.status, 409);
        assert!(err.message.contains("다시 시작"), "{}", err.message);
        assert!(host.writes().is_empty());
    }

    #[test]
    fn wait_ends_when_the_session_is_restarted() {
        let host = FakeHost::with(&[("s2", Fake { idle_ms: 0, ..Fake::codex(WORKING_SCREEN) })]);
        let h = host.clone();
        let flip = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            h.set("s2", |f| f.run = 9);
        });
        let result = control(&host).wait(None, "s2", 5, 5).unwrap();
        flip.join().unwrap();
        assert_eq!(result, WaitResult { ended: true, timed_out: false });
    }

    #[test]
    fn a_huge_wait_value_does_not_overflow() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        control(&host).send(None, "s2", "hi", Some(u64::MAX)).unwrap();
        // 타임아웃이 아주 커도 조용한 대상이면 바로 돌아오고, idle이 아주 커도 넘치지 않는다.
        assert_eq!(control(&host).wait(None, "s2", 5, u64::MAX).unwrap(), WaitResult { ended: false, timed_out: false });
        assert!(control(&host).wait(None, "s2", u64::MAX, 0).unwrap().timed_out);
    }

    #[test]
    fn multi_line_text_is_rejected_when_the_target_has_no_bracketed_paste() {
        let host = FakeHost::with(&[("s2", Fake { bracketed: false, ..Fake::codex(IDLE_SCREEN) })]);
        let err = control(&host).send(None, "s2", "a\nb", None).unwrap_err();
        assert_eq!(err.status, 400);
        assert!(host.writes().is_empty(), "줄마다 제출되는 일을 막는다");
        control(&host).send(None, "s2", "한 줄은 괜찮다", None).unwrap();
    }

    #[test]
    fn kind_name_does_not_pick_the_caller_itself() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN)), ("s3", Fake::codex(IDLE_SCREEN))]);
        control(&host).send(Some("s2"), "codex", "hi", None).unwrap();
        assert_eq!(host.writes()[0].0, "s3");
    }

    #[test]
    fn kind_name_prefers_the_codex_in_the_callers_group() {
        let g = |s: &str| Fake { group: Some("g1".into()), ..Fake::codex(s) };
        let claude = Fake { agent: Agent::Claude, ..g("") };
        // s1(Claude)과 s2(Codex)는 같은 묶음, s3(Codex)는 묶음 밖. 묶음 밖에 Codex가 있어도 묶음 쪽을 고른다.
        let host = FakeHost::with(&[("s1", claude), ("s2", g(IDLE_SCREEN)), ("s3", Fake::codex(IDLE_SCREEN))]);
        control(&host).send(Some("s1"), "codex", "검증해 줘", None).unwrap();
        assert_eq!(host.writes()[0].0, "s2");
    }

    #[test]
    fn sessions_reports_group_name_and_same_group() {
        let g = |s: &str| Fake { group: Some("g1".into()), ..Fake::codex(s) };
        let host = FakeHost::with(&[("s1", g("")), ("s2", g(IDLE_SCREEN)), ("s3", Fake::codex(IDLE_SCREEN))]);
        let by = |list: &[SessionInfo], id: &str| list.iter().find(|i| i.id == id).unwrap().clone();
        // 묶음 있음: 같은 묶음이면 sameGroup, 묶음 없는 세션은 group 없음.
        let list = control(&host).sessions(Some("s1"));
        assert_eq!((by(&list, "s2").group.as_deref(), by(&list, "s2").same_group), (Some("묶음-g1"), true));
        assert_eq!((by(&list, "s3").group, by(&list, "s3").same_group), (None, false));
        // 호출자 없음: 묶음 이름은 보이지만 sameGroup은 모두 false.
        let list = control(&host).sessions(None);
        assert_eq!(by(&list, "s2").group.as_deref(), Some("묶음-g1"));
        assert!(list.iter().all(|i| !i.same_group));
        // 묶음 없는 호출자: 묶음 세션도 sameGroup이 아니다.
        let list = control(&host).sessions(Some("s3"));
        assert!(list.iter().all(|i| !i.same_group));
    }

    #[test]
    fn kind_name_falls_back_to_all_sessions_when_the_group_has_none() {
        let claude = Fake { agent: Agent::Claude, group: Some("g1".into()), ..Fake::codex("") };
        let host = FakeHost::with(&[("s1", claude), ("s3", Fake::codex(IDLE_SCREEN))]);
        control(&host).send(Some("s1"), "codex", "hi", None).unwrap();
        assert_eq!(host.writes()[0].0, "s3");
    }

    #[test]
    fn screen_and_wait_resolve_a_kind_name_the_same_way_as_send() {
        let g = |s: &str| Fake { group: Some("g1".into()), ..Fake::codex(s) };
        let claude = Fake { agent: Agent::Claude, ..g("") };
        let host = FakeHost::with(&[("s1", claude), ("s2", g(IDLE_SCREEN)), ("s3", Fake::codex(IDLE_SCREEN))]);
        let c = control(&host);
        assert!(c.screen(Some("s1"), "codex", 10).is_ok(), "묶음 안 Codex 하나로 정해져야 한다");
        assert!(c.wait(Some("s1"), "codex", 0, 0).is_ok());
        // 묶음 없는 호출자는 둘 다 후보라 모호하다(기존 동작).
        assert_eq!(c.screen(None, "codex", 10).unwrap_err().status, 409);
    }

    #[test]
    fn spawn_reuses_the_callers_group_member_before_other_sessions_of_the_project() {
        let g = |s: &str| Fake { group: Some("g1".into()), ..Fake::codex(s) };
        let claude = Fake { agent: Agent::Claude, ..g("") };
        // s2는 묶음 밖(목록에서 앞), s3는 묶음 안. 같은 프로젝트의 Codex 중 묶음 안 것을 쓴다.
        let host = FakeHost::with(&[("s1", claude), ("s2", Fake::codex(IDLE_SCREEN)), ("s3", g(IDLE_SCREEN))]);
        let info = control(&host).spawn(Some("s1"), "codex", None, None, None, false).unwrap().info;
        assert_eq!(info.id, "s3");
    }

    #[test]
    fn a_stopped_codex_in_the_callers_group_is_not_replaced_by_one_elsewhere() {
        let g = |s: &str| Fake { group: Some("g1".into()), ..Fake::codex(s) };
        let claude = Fake { agent: Agent::Claude, ..g("") };
        let stopped = Fake { running: false, exit_code: Some(0), ..g(IDLE_SCREEN) };
        let host = FakeHost::with(&[("s1", claude), ("s2", stopped), ("s3", Fake::codex(IDLE_SCREEN))]);
        let err = control(&host).send(Some("s1"), "codex", "hi", None).unwrap_err();
        assert_eq!(err.status, 409);
        assert!(host.writes().is_empty(), "묶음 밖 Codex에 보내지 않는다");
    }

    #[test]
    fn two_codex_in_the_callers_group_still_ask_for_an_id() {
        let g = |s: &str| Fake { group: Some("g1".into()), ..Fake::codex(s) };
        let claude = Fake { agent: Agent::Claude, ..g("") };
        let host = FakeHost::with(&[("s1", claude), ("s2", g(IDLE_SCREEN)), ("s3", g(IDLE_SCREEN)), ("s4", Fake::codex(IDLE_SCREEN))]);
        let err = control(&host).send(Some("s1"), "codex", "hi", None).unwrap_err();
        assert_eq!(err.status, 409);
        assert_eq!(err.candidates.len(), 2, "후보는 묶음 안의 것만");
    }

    #[test]
    fn parallel_spawns_of_the_same_kind_create_one_session() {
        let host = FakeHost::with(&[("s1", Fake { agent: Agent::Claude, ..Fake::codex("") })]);
        let c = Arc::new(control(&host));
        let handles: Vec<_> = (0..6)
            .map(|_| {
                let c = Arc::clone(&c);
                std::thread::spawn(move || c.spawn(Some("s1"), "codex", None, None, None, false).unwrap().info.id)
            })
            .collect();
        let ids: Vec<String> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(started(&host).len(), 1, "{ids:?}");
        assert!(ids.iter().all(|id| id == "new"));
    }

    #[test]
    fn screen_includes_history_beyond_the_visible_rows() {
        let long: String = (1..=100).map(|i| format!("줄{i}\n")).collect();
        let host = FakeHost::with(&[("s2", Fake::codex(&long))]);
        let text = control(&host).screen(None, "s2", 200).unwrap();
        assert!(text.starts_with("줄1\n") && text.ends_with("줄100"), "{}", &text[..20.min(text.len())]);
        assert_eq!(text.lines().count(), 100);
    }

    /// 승인 화면이 막 떴을 때(출력이 3초 안)도 "작업 중"이 아니라 "승인 대기"로 안내해야 한다.
    #[test]
    fn a_just_drawn_approval_screen_is_reported_as_waiting_not_working() {
        let host = FakeHost::with(&[("s2", Fake { idle_ms: 500, ..Fake::codex(APPROVAL_SCREEN) })]);
        let err = control(&host).send(None, "s2", "hi", None).unwrap_err();
        assert!(err.message.contains("승인"), "{}", err.message);
        assert!(host.writes().is_empty());
    }

    #[test]
    fn polling_a_busy_codex_needs_no_screen_snapshot() {
        let host = FakeHost::with(&[("s2", Fake { idle_ms: 500, ..Fake::codex("화면 해석이 필요 없다") })]);
        let err = control(&host).send(None, "s2", "hi", Some(0)).unwrap_err();
        assert!(err.message.contains("작업 중"), "{}", err.message);
        assert!(snapshot_calls(&host) <= 1, "거절할 때 안내 문구를 정하려고 한 번만 본다");
        // 기다리는 동안(폴링 100번쯤)에는 출력 버퍼를 복사하지 않는다. 마지막 안내 문구를 정할 때만 본다.
        let before = snapshot_calls(&host);
        let _ = control(&host).send(None, "s2", "hi", Some(1));
        assert!(snapshot_calls(&host) - before <= 1, "폴링마다 복사하면 안 된다: {}", snapshot_calls(&host));
    }

    fn started(host: &FakeHost) -> Vec<(String, Agent)> {
        host.0.lock().unwrap().started.clone()
    }

    #[test]
    fn auto_names_are_labeled() {
        assert_eq!(auto_name(Agent::Codex), "Codex (자동)");
        assert_eq!(auto_name(Agent::Claude), "Claude (자동)");
    }

    #[test]
    fn spawn_creates_a_hidden_session_in_the_callers_project() {
        let host = FakeHost::with(&[("s1", Fake { agent: Agent::Claude, ..Fake::codex("") })]);
        let info = control(&host).spawn(Some("s1"), "codex", None, None, None, false).unwrap().info;
        assert_eq!(started(&host), vec![("p1".to_string(), Agent::Codex)]);
        assert_eq!((info.id.as_str(), info.agent.as_str(), info.place.as_str()), ("new", "codex", "숨김"));
    }

    #[test]
    fn spawn_finds_the_project_by_name_or_by_a_path_inside_it() {
        let host = FakeHost::with(&[]);
        let c = control(&host);
        c.spawn(None, "codex", Some("OTHER"), None, None, false).unwrap();
        host.0.lock().unwrap().sessions.clear();
        c.spawn(None, "claude", Some("c:\\other\\sub\\deep"), None, None, false).unwrap();
        assert_eq!(started(&host), vec![("p2".to_string(), Agent::Codex), ("p2".to_string(), Agent::Claude)]);
    }

    #[test]
    fn spawn_reuses_a_running_session_of_the_same_kind_and_project() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        let info = control(&host).spawn(Some("s2"), "codex", None, None, None, false).unwrap().info;
        assert_eq!(info.id, "s2");
        assert!(started(&host).is_empty(), "이미 있으면 새로 띄우지 않는다");
        // 종료된 세션이나 다른 프로젝트의 세션은 재사용하지 않는다.
        let host = FakeHost::with(&[
            ("s2", Fake { exit_code: Some(0), ..Fake::codex(IDLE_SCREEN) }),
            ("s3", Fake { project: "p2".into(), ..Fake::codex(IDLE_SCREEN) }),
            ("s1", Fake { agent: Agent::Claude, ..Fake::codex("") }),
        ]);
        let info = control(&host).spawn(Some("s1"), "codex", None, None, None, false).unwrap().info;
        assert_eq!(info.id, "new");
    }

    #[test]
    fn spawn_rejects_other_kinds_and_unknown_or_missing_projects() {
        let host = FakeHost::with(&[("s1", Fake { agent: Agent::Claude, ..Fake::codex("") })]);
        let c = control(&host);
        for kind in ["custom", "none", "bash", ""] {
            assert_eq!(c.spawn(Some("s1"), kind, None, None, None, false).unwrap_err().status, 400, "{kind:?}");
        }
        assert_eq!(c.spawn(None, "codex", None, None, None, false).unwrap_err().status, 400, "호출자도 프로젝트도 없음");
        assert_eq!(c.spawn(Some("s1"), "codex", Some("없는 프로젝트"), None, None, false).unwrap_err().status, 404);
        assert!(started(&host).is_empty());
    }

    #[test]
    fn wait_returns_when_output_stops_ended_or_timed_out() {
        // 이미 조용하면 바로.
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        assert_eq!(control(&host).wait(None, "s2", 5, 5).unwrap(), WaitResult { ended: false, timed_out: false });
        // 계속 출력 중이면 시간 초과.
        host.set("s2", |f| f.idle_ms = 0);
        assert_eq!(control(&host).wait(None, "s2", 5, 0).unwrap(), WaitResult { ended: false, timed_out: true });
        // 끝난 세션.
        host.set("s2", |f| f.exit_code = Some(1));
        assert_eq!(control(&host).wait(None, "s2", 5, 5).unwrap(), WaitResult { ended: true, timed_out: false });
    }

    #[test]
    fn spawn_with_a_prompt_starts_a_new_session_with_it_as_the_first_instruction() {
        let host = FakeHost::with(&[("s1", Fake { agent: Agent::Claude, ..Fake::codex("") })]);
        // 호출한 Claude 자신은 재사용 후보가 아니다: 새 Claude를 띄운다.
        let r = control(&host).spawn(Some("s1"), "claude", None, Some("검증해 줘\n"), None, false).unwrap();
        assert_eq!((r.info.id.as_str(), r.prompt), ("new", Some("first")));
        assert_eq!(host.0.lock().unwrap().prompts, vec!["검증해 줘".to_string()], "sanitize한 글이 시작 인자로 간다");
        assert!(host.writes().is_empty(), "새 세션은 입력으로 보내지 않는다");
        // 지시가 없으면 빈 첫 지시, prompt 표시도 없다.
        let host = FakeHost::with(&[("s1", Fake { agent: Agent::Claude, ..Fake::codex("") })]);
        let r = control(&host).spawn(Some("s1"), "codex", None, None, None, false).unwrap();
        assert_eq!((r.prompt, host.0.lock().unwrap().prompts.clone()), (None, vec![String::new()]));
    }

    #[test]
    fn spawn_with_a_prompt_sends_it_to_a_running_session_with_the_usual_checks() {
        let claude = Fake { agent: Agent::Claude, ..Fake::codex("") };
        let host = FakeHost::with(&[("s1", claude.clone()), ("s2", Fake::codex(IDLE_SCREEN))]);
        let r = control(&host).spawn(Some("s1"), "codex", None, Some("검증해 줘"), None, false).unwrap();
        assert_eq!((r.info.id.as_str(), r.prompt), ("s2", Some("sent")));
        assert!(started(&host).is_empty());
        assert_eq!(host.writes().last().unwrap(), &("s2".to_string(), b"\r".to_vec()));
        // 작업 중이면 기다리고, 시간 안에 쉬지 않으면 거절한다(세션 id를 알려 준다).
        let host = FakeHost::with(&[("s1", claude.clone()), ("s2", Fake::codex(WORKING_SCREEN))]);
        let err = control(&host).spawn(Some("s1"), "codex", None, Some("검증"), Some(0), false).unwrap_err();
        assert_eq!(err.status, 409);
        assert!(err.message.contains("s2") && err.message.contains("작업 중"), "{}", err.message);
        assert!(host.writes().is_empty());
        // 승인 대기 중이면 보내지 않는다.
        let host = FakeHost::with(&[("s1", claude), ("s2", Fake::codex(APPROVAL_SCREEN))]);
        assert!(control(&host).spawn(Some("s1"), "codex", None, Some("검증"), Some(0), false).unwrap_err().message.contains("승인"));
        assert!(host.writes().is_empty());
    }

    #[test]
    fn spawn_rejects_a_bad_prompt_before_starting_anything() {
        let host = FakeHost::with(&[("s1", Fake { agent: Agent::Claude, ..Fake::codex("") })]);
        let c = control(&host);
        assert_eq!(c.spawn(Some("s1"), "codex", None, Some("a\x1b[31m"), None, false).unwrap_err().status, 400);
        assert_eq!(c.spawn(Some("s1"), "codex", None, Some("  "), None, false).unwrap_err().status, 400);
        // 새 세션의 시작 인자로 넣을 수 없는 지시는 입력 오류(400)다.
        assert_eq!(c.spawn(Some("s1"), "codex", None, Some(&"a".repeat(FIRST_PROMPT_MAX + 1)), None, false).unwrap_err().status, 400);
        assert_eq!(c.spawn(Some("s1"), "codex", None, Some("\\\\"), None, false).unwrap_err().status, 400);
        assert!(started(&host).is_empty());
        // 실행 중인 세션에 보내는 경로는 send와 같은 한도(16KiB)라 4000자를 넘어도 된다.
        let host = FakeHost::with(&[("s1", Fake { agent: Agent::Claude, ..Fake::codex("") }), ("s2", Fake::codex(IDLE_SCREEN))]);
        // (가짜 화면은 24줄이라 첫 줄이 보이도록 여러 줄로 보낸다)
        let long = format!("검증해 줘\n{}", "a".repeat(FIRST_PROMPT_MAX));
        let r = control(&host).spawn(Some("s1"), "codex", None, Some(&long), None, false).unwrap();
        assert_eq!(r.prompt, Some("sent"));
    }

    #[test]
    fn spawn_notify_watches_the_session_that_got_the_prompt() {
        let host = FakeHost::with(&[("s1", Fake { agent: Agent::Claude, hook: Some(Live::Done), ..Fake::codex("") })]);
        let c = control(&host);
        let r = c.spawn(Some("s1"), "codex", None, Some("검증"), None, true).unwrap();
        assert_eq!((r.info.id.as_str(), r.notify, r.warning), ("new", Some(true), None));
        let r = c.spawn(Some("s1"), "codex", None, None, None, true).unwrap();
        assert_eq!(r.notify, Some(false));
        assert!(r.warning.unwrap().contains("--prompt"));
        host.set("new", |f| f.screen = WORKING_SCREEN.into());
        let r = c.spawn(None, "codex", Some("lmux"), Some("검증"), Some(0), true).unwrap_err();
        assert_eq!(r.status, 409, "재사용 세션이 바쁘면 그대로 거절: {}", r.message);
    }
}
