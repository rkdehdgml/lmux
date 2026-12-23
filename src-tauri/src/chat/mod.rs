//! 채팅: 봇과 대화방. 봇은 화면 없이 실행하는 Claude Code·Codex다.

mod agents;
pub mod cmd;
mod hub;
mod proc;
mod store;
mod talk;
mod turn;
mod types;

pub use hub::{Hub, flow};
pub use types::BotAgent;

use std::sync::Arc;
use tauri::{AppHandle, Manager};

pub const BUSY: &str = "채팅에서 봇이 답하고 있어요. 답이 끝난 뒤 다시 시도해 주세요";

/// 터미널 세션이 쓰는 Claude 실행 파일.
pub fn installed_claude() -> Option<std::path::PathBuf> {
    agents::find_in(BotAgent::Claude, crate::shell::agent_search_dirs())
}

/// 워크플로 진행이 바뀌었다. 연결된 방에 알린다.
pub fn runs_changed(app: &AppHandle) {
    let (Some(hub), Some(dir)) = (app.try_state::<Arc<Hub>>(), app.try_state::<crate::wf_cmd::WfDir>()) else { return };
    if let Err(e) = hub.runs_changed(|| crate::wf_store::with_runs(&dir.0, |runs| Ok(runs.clone()))) {
        hub.problem(format!("워크플로 진행을 대화방에 알리지 못했어요: {e}"));
    }
}

/// 지금 이 에이전트의 로그인을 바꾸는 중인지. 바꾸는 쪽은 표시를 먼저 하고 `busy`를 보고,
/// 봇은 답하는 중이라고 먼저 적고 이것을 본다. 그래서 둘이 함께 진행하지 않는다.
fn switching(app: &AppHandle, agent: BotAgent) -> bool {
    let scope = crate::rates::key_for_shell("");
    match agent {
        BotAgent::Claude => app.try_state::<crate::claude_switch::Pending>().is_some_and(|p| p.is_running(&scope)),
        BotAgent::Codex => crate::codex_switch::is_running(&scope),
    }
}

/// 봇이 이 로그인(`rates::key_for_shell`의 위치)으로 답하고 있는지. 봇은 Windows 기본 로그인만 쓴다.
pub fn busy(app: &AppHandle, agent: BotAgent, scope: &str) -> bool {
    scope == crate::rates::key_for_shell("") && app.try_state::<Arc<Hub>>().is_some_and(|hub| hub.busy(agent))
}
