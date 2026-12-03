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
}

impl ApiError {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        ApiError {
            status,
            message: message.into(),
            candidates: Vec::new(),
        }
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
    fn wait(&self, caller: Option<&str>, id: &str, idle: u64, timeout: u64) -> Result<WaitResult, ApiError>;
    fn spawn(
        &self,
        caller: Option<&str>,
        agent: &str,
        project: Option<&str>,
    ) -> Result<SessionInfo, ApiError>;
}
