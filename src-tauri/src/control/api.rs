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
}
