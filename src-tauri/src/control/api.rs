//! 제어 서버와 실제 구현(앱)이 주고받는 타입.

use super::state::AgentState;
use serde::Serialize;

/// 세션 한 개의 모습. CLI가 목록으로 보여 준다.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: String,
    pub name: String,
    pub project: String,
    pub project_path: String,
    /// `claude`·`codex`·`custom`·`none`
    pub agent: String,
    pub shell: String,
    pub running: bool,
    /// `"1번 패널"`처럼 화면에 보이는 자리, 아니면 `"숨김"`.
    pub place: String,
    pub state: AgentState,
    /// 마지막 출력 뒤 지난 초.
    pub idle_sec: u64,
    /// 요청한 세션 자신인지(자신에게는 지시할 수 없다).
    pub is_self: bool,
    /// 속한 묶음의 이름(묶음이 없으면 JSON에서 빠진다).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// 요청한 세션과 같은 묶음인지. `codex`·`claude` 이름은 같은 묶음의 세션이 먼저 대상이 된다.
    pub same_group: bool,
}

/// `spawn`의 결과: 세션 모습과, 첫 지시를 어떻게 전했는지.
#[derive(Debug, Clone, Serialize)]
pub struct SpawnResult {
    #[serde(flatten)]
    pub info: SessionInfo,
    /// `first`(새 세션의 시작 인자로 넣음) 또는 `sent`(이미 실행 중인 세션에 보통 지시로 보냄). 지시가 없으면 빠진다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<&'static str>,
    /// `--notify`가 등록됐는지(요청하지 않았으면 빠진다).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notify: Option<bool>,
    /// `--notify`를 등록하지 못한 이유.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WaitResult {
    /// 기다리는 동안 세션이 끝났다.
    pub ended: bool,
    /// 시간 안에 조용해지지 않았다.
    pub timed_out: bool,
}

/// HTTP 상태와 한국어 이유. 종류 이름이 모호할 때는 후보를 함께 돌려준다.
#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: u16,
    pub message: String,
    pub candidates: Vec<SessionInfo>,
    /// 붙여넣기를 한 뒤에 실패했다(입력창에 글이 남았을 수 있어 같은 글을 다시 보내면 안 된다).
    pub pasted: bool,
}

impl ApiError {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        ApiError {
            status,
            message: message.into(),
            candidates: Vec::new(),
            pasted: false,
        }
    }

    pub fn after_paste(mut self) -> Self {
        self.pasted = true;
        self
    }
}

/// `handoff` 전송 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    /// 대상이 바로 받았다.
    Now,
    /// 대상(같은 워크플로 구성원)이 일하는 중이라 다음 지시 대기열에 맡겼다. 일을 마치면 전달된다.
    Later,
}

/// 앱이 구현하는 제어 기능. `caller`는 요청한 세션의 id(`X-Lmux-Session` 헤더)다.
pub trait ControlApi: Send + Sync + 'static {
    fn sessions(&self, caller: Option<&str>) -> Vec<SessionInfo>;
    fn screen(&self, caller: Option<&str>, id: &str, lines: usize) -> Result<String, ApiError>;
    fn send(
        &self,
        caller: Option<&str>,
        id: &str,
        text: &str,
        wait: Option<u64>,
    ) -> Result<(), ApiError>;
    /// `send`와 같지만 지시 본문을 `control.log`에 남기지 않는다(`handoff`처럼 업무 지시문이 담긴 전달).
    /// 구현하지 않은 쪽은 보통 `send`로 보낸다.
    fn send_unlogged(&self, caller: Option<&str>, id: &str, text: &str, wait: Option<u64>) -> Result<Sent, ApiError> {
        self.send(caller, id, text, wait).map(|()| Sent::Now)
    }
    /// 호출 세션의 대기열에 맡겨진 handoff를 꺼내 돌려준다(꺼낸 것은 다시 보내지 않는다).
    fn take_handoffs(&self, _caller: Option<&str>) -> Vec<String> {
        Vec::new()
    }
    /// `send`와 같고, 보낸 세션(실제 id·실행 번호)이 끝나거나 승인을 기다리게 되면 호출한 세션에 한 번 알리도록 등록한다.
    /// 등록하지 못하면 `Some(경고 문구)`. 지시 전송 자체는 실패로 보지 않는다.
    fn send_notify(&self, caller: Option<&str>, id: &str, text: &str, wait: Option<u64>) -> Result<Option<String>, ApiError>;
    fn wait(&self, caller: Option<&str>, id: &str, idle: u64, timeout: u64) -> Result<WaitResult, ApiError>;
    /// `prompt`가 있으면 새 세션은 시작 인자로, 이미 실행 중인 세션은 `send`(최대 `wait`초 기다림)로 전한다.
    /// `notify`면 첫 지시를 받은 그 세션(id·실행 번호)을 회신 감시에 등록한다.
    fn spawn(
        &self,
        caller: Option<&str>,
        agent: &str,
        project: Option<&str>,
        prompt: Option<&str>,
        wait: Option<u64>,
        notify: bool,
    ) -> Result<SpawnResult, ApiError>;
    /// `lmuxctl step`: 호출 세션의 워크플로 단계를 기록한다. 호출 세션이 필수다.
    fn workflow_step(&self, _caller: Option<&str>, _no: usize, _done: bool) -> Result<serde_json::Value, ApiError> {
        Err(ApiError::new(501, "워크플로를 쓸 수 없어요"))
    }
    /// `lmuxctl guide`: 정적 사용법 + 호출 세션의 진행 요약.
    fn workflow_guide(&self, _caller: Option<&str>) -> Result<String, ApiError> {
        Err(ApiError::new(501, "워크플로를 쓸 수 없어요"))
    }
    /// `lmuxctl context`: 호출 세션이 맡은 현재 단계의 지시.
    fn workflow_context(&self, _caller: Option<&str>) -> Result<String, ApiError> {
        Err(ApiError::new(501, "워크플로를 쓸 수 없어요"))
    }
    /// `lmuxctl lessons`: 호출 세션 프로젝트의 승인된 실수 규칙.
    fn workflow_lessons(&self, _caller: Option<&str>) -> Result<serde_json::Value, ApiError> {
        Err(ApiError::new(501, "워크플로를 쓸 수 없어요"))
    }
}
