mod account;
mod agent_options;
mod acct_switch;
mod agent;
mod changes;
mod chat;
mod claude_switch;
mod claude_version;
mod codex_resume;
mod codex_switch;
mod context;
mod control;
mod events;
mod file_diff;
mod hook_server;
mod hooks;
mod identity;
mod layout;
mod mobile;
mod mobile_pwa;
mod notifications;
mod profiles;
mod rates;
mod ring;
mod session;
mod session_profile;
mod session_worktree;
mod shell;
mod skills;
mod stall;
mod store;
mod main_window;
mod update;
mod usage;
mod vault;
mod vcs_tool;
mod wf_cmd;
mod wf_store;
mod window_drag;
mod windows;
mod workflow;
mod workspace;
mod wsl_tmux;

use account::AccountRegistry;
use changes::{FileTracker, GitWorktreeInfo};
use events::{Context, Live};
use hook_server::{HookServer, SessionEvent};
use std::collections::HashMap;

use agent::Agent;
use layout::Node;
use session::{AttachInfo, Sessions};
use shell::ShellInfo;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use store::{Kind, State as StoredState};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, Manager, State};
use workspace::Workspace;

/// 세션별 훅 상태 (실행 번호·상태·컨텍스트).
#[derive(Default)]
pub struct HookStates {
    states: Mutex<HashMap<String, HookEntry>>,
    /// 이번 실행에서 `SessionStart`가 알려 준 로그인. 상태 등록보다 훅이 먼저 올 수 있다(WSL tmux).
    started: Mutex<HashMap<String, Option<String>>>,
}

struct HookEntry {
    run: u64,
    name: String,
    /// 이 세션이 쓰는 계정(`rates::key_for_shell`). statusLine의 구독 한도를 그 계정에 모은다.
    account: String,
    /// 세션을 시작할 때 로그인해 있던 이메일(`rates::record`).
    email: Option<String>,
    live: Option<Live>,
    context: Option<Context>,
}

/// Tauri 이벤트 `session-state` 페이로드.
#[derive(serde::Serialize, Clone)]
struct SessionStatePayload {
    id: String,
    run: u64,
    live: Option<LivePayload>,
    context: Option<ContextPayload>,
}

#[derive(serde::Serialize, Clone)]
#[serde(tag = "type", rename_all = "lowercase")]
enum LivePayload {
    Working,
    Waiting { request: String },
    Done,
}

#[derive(serde::Serialize, Clone)]
struct ContextPayload {
    used: u64,
    size: u64,
    estimated: bool,
}

impl From<Live> for LivePayload {
    fn from(l: Live) -> Self {
        match l {
            Live::Working => LivePayload::Working,
            Live::Waiting { request } => LivePayload::Waiting { request },
            Live::Done => LivePayload::Done,
        }
    }
}

impl From<Context> for ContextPayload {
    fn from(c: Context) -> Self {
        ContextPayload {
            used: c.used,
            size: c.size,
            estimated: c.estimated,
        }
    }
}

#[derive(serde::Serialize, Clone)]
struct ConflictDetected {
    session_id: String,
    files: Vec<String>,
}

#[derive(serde::Serialize, Clone)]
struct SessionExit {
    id: String,
    run: u64,
    code: u32,
}

#[derive(serde::Serialize)]
struct SessionStarted {
    run: u64,
    os_build: u32,
}

#[derive(serde::Serialize)]
struct AppState {
    state: StoredState,
    warning: Option<String>,
}

#[derive(serde::Serialize)]
struct Detected {
    kind: Kind,
    name: String,
}

#[derive(serde::Serialize)]
struct Created {
    id: String,
    state: StoredState,
}

/// 갱신할 때인지 본다. 주기가 바뀌면 바로 한 번 갱신해 화면과 타이머가 새 주기를 처음부터 센다.
fn usage_tick_due(secs: &mut u32, now: u32, elapsed: std::time::Duration) -> bool {
    let changed = std::mem::replace(secs, now) != now;
    changed || elapsed >= std::time::Duration::from_secs(now.into())
}

#[cfg(test)]
mod usage_tick_tests {
    use std::time::Duration;

    #[test]
    fn a_changed_interval_ticks_at_once_then_counts_the_new_one() {
        let mut secs = 30;
        assert!(!super::usage_tick_due(&mut secs, 30, Duration::from_secs(2)));
        assert!(super::usage_tick_due(&mut secs, 60, Duration::from_secs(2)));
        assert!(!super::usage_tick_due(&mut secs, 60, Duration::from_secs(59)));
        assert!(super::usage_tick_due(&mut secs, 60, Duration::from_secs(60)));
    }
}

type Shared<'a> = State<'a, Mutex<Workspace>>;

fn lock<'a>(workspace: &'a Shared<'_>) -> Result<MutexGuard<'a, Workspace>, String> {
    workspace
        .lock()
        .map_err(|_| "저장 상태를 쓸 수 없어요. 앱을 다시 시작해 주세요".to_string())
}

// 새 명령을 추가하면 build.rs의 목록과 capabilities/default.json에도 추가한다.

#[tauri::command(async)]
fn app_state(workspace: Shared<'_>) -> Result<AppState, String> {
    let ws = lock(&workspace)?;
    Ok(AppState {
        state: ws.store.state().clone(),
        warning: ws.warning.clone(),
    })
}

#[tauri::command(async)]
fn shells_list(include_wsl: bool) -> Vec<ShellInfo> {
    shell::list(include_wsl)
}

#[tauri::command(async)]
fn project_detect(path: String) -> Result<Detected, String> {
    let folder = store::inspect(&path)?;
    Ok(Detected {
        kind: folder.kind,
        name: Path::new(&folder.path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    })
}

#[tauri::command(async)]
fn project_add(
    workspace: Shared<'_>,
    name: String,
    path: String,
    shell: String,
    agent: Agent,
    worktree: Option<bool>,
) -> Result<Created, String> {
    shell::kind(&shell)?;
    let folder = store::inspect(&path)?;
    if worktree == Some(true) {
        store::worktree_allowed(folder.kind, &folder.path)?;
    }
    let mut ws = lock(&workspace)?;
    let project = ws.store.add_project(&name, folder, &shell, agent)?;
    if worktree == Some(true)
        && let Err(e) = ws.store.set_project_worktree(&project.id, true)
    {
        // 설정만 실패했을 때 반쪽 등록을 남기지 않는다(다시 시도하면 "이미 등록한 폴더"가 되므로).
        let _ = ws.store.remove_project(&project.id);
        return Err(e);
    }
    Ok(Created {
        id: project.id,
        state: ws.store.state().clone(),
    })
}

/// 등록과 세션 기록만 지우고 실행 중인 셸을 끝낸다. 폴더의 파일은 건드리지 않는다.
#[tauri::command(async)]
fn project_remove(
    workspace: Shared<'_>,
    sessions: State<'_, Sessions>,
    id: String,
) -> Result<StoredState, String> {
    // 시작 중인 세션이 pane을 기록할 때까지 기다린다(기록 전이면 pane을 놓쳐 살아 있는 pane 아래 폴더를 지울 수 있다).
    // 잠금 순서는 시작과 같다: 세션 시작 잠금 → 작업 공간 잠금.
    // 기다리는 사이 이 프로젝트에 세션이 더해지면 그 잠금이 빠지므로, 작업 공간 잠금을 다시 쥔 뒤 목록이 같을 때까지 되풀이한다.
    let ids_of = |ws: &workspace::Workspace| {
        let mut ids: Vec<String> = ws.store.state().sessions.iter().filter(|s| s.project_id == id).map(|s| s.id.clone()).collect();
        ids.sort();
        ids.dedup(); // 같은 잠금을 두 번 쥐면 스스로 멈춘다
        ids
    };
    let mut ids = ids_of(&*lock(&workspace)?);
    let (state, cleanups, panes) = loop {
        let start_locks: Vec<_> = ids.iter().map(|s| start_lock_for(s)).collect();
        let _starting: Vec<_> = start_locks.iter().map(|l| l.lock().unwrap_or_else(|e| e.into_inner())).collect();
        let mut ws = lock(&workspace)?;
        let now = ids_of(&ws);
        if now != ids {
            ids = now;
            continue;
        }
        // 정리 정보는 기록을 지우기 전에 얻고, 기록 삭제가 **성공한 뒤** 셸을 끝내고 잠금 밖에서 정리한다
        // (기록 삭제가 실패했는데 셸만 죽거나 폴더만 사라지는 일을 막는다).
        let cleanups = ws.project_worktree_cleanups(&id);
        let panes = ws.project_tmux_cleanups(&id);
        for session in ws.store.remove_project(&id)? {
            ws.forget(&session);
            sessions.kill(&session);
        }
        break (ws.store.state().clone(), cleanups, panes);
    };
    workspace::close_then_clean(panes, cleanups);
    Ok(state)
}

#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
fn session_create(
    workspace: Shared<'_>,
    project_id: String,
    name: String,
    shell: String,
    agent: Agent,
    custom_command: String,
    prompt: String,
    account: Option<String>,
    model: Option<String>,
    readonly: Option<bool>,
    rules: Option<String>,
) -> Result<Created, String> {
    // 모델·읽기 전용은 세션 기록을 만들기 전에 검사한다(둘 다 없으면 기존 동작 그대로).
    let (model, readonly) = agent::check_options(agent, model.as_deref(), readonly)?;
    // 워크플로 규칙(시스템 지침): Claude·Codex 세션에만, 길이·제어 문자를 검사한다. 없으면 일반 세션 그대로.
    let rules = agent::check_rules(rules.as_deref().unwrap_or(""))?;
    if !rules.is_empty() && !matches!(agent, Agent::Claude | Agent::Codex) {
        return Err("워크플로 규칙은 Claude·Codex 세션에만 지정할 수 있어요".into());
    }
    // 느린 git(worktree 만들기)은 작업 공간 잠금 밖에서 한다. 잠금 안에서 하면 그동안 다른 명령이 모두 멈춘다.
    let (session, repo) = {
        let mut ws = lock(&workspace)?;
        let made = ws.begin_session(&project_id, &name, &shell, agent, &custom_command, &prompt)?;
        // 개별 계정은 Claude 세션에만 지정한다. 형식이 틀리면 방금 만든 세션을 되돌린다.
        if let Some(email) = account.as_deref().filter(|_| agent == Agent::Claude)
            && let Err(e) = ws.store.set_session_account(&made.0.id, Some(email))
        {
            let _ = ws.store.remove_session(&made.0.id);
            ws.forget(&made.0.id);
            return Err(e);
        }
        if (!model.is_empty() || readonly)
            && let Err(e) = ws.store.set_session_options(&made.0.id, &model, readonly)
        {
            let _ = ws.store.remove_session(&made.0.id);
            ws.forget(&made.0.id);
            return Err(e);
        }
        if let Err(e) = ws.set_rules(&made.0.id, &rules) {
            let _ = ws.store.remove_session(&made.0.id);
            ws.forget(&made.0.id);
            return Err(e);
        }
        made
    };
    let session = match repo {
        None => session,
        Some(repo) => {
            let made = session_worktree::add(&repo, &session.id, &session.shell);
            lock(&workspace)?.finish_session(session, &repo, made)?
        }
    };
    let ws = lock(&workspace)?;
    Ok(Created {
        id: session.id,
        state: ws.store.state().clone(),
    })
}

/// 이름만 바꾼다. 폴더·셸·에이전트는 그대로다.
#[tauri::command(async)]
fn project_rename(workspace: Shared<'_>, id: String, name: String) -> Result<StoredState, String> {
    let mut ws = lock(&workspace)?;
    ws.store.rename_project(&id, &name)?;
    Ok(ws.store.state().clone())
}

/// 프로젝트의 worktree 방식을 켜고 끈다. 이미 만든 세션의 작업 폴더는 그대로 둔다.
#[tauri::command(async)]
fn project_set_worktree(
    workspace: Shared<'_>,
    id: String,
    enabled: bool,
) -> Result<StoredState, String> {
    let mut ws = lock(&workspace)?;
    ws.store.set_project_worktree(&id, enabled)?;
    Ok(ws.store.state().clone())
}

/// 변경 사항에서 숨길 폴더·파일·확장자를 저장한다. 실제 파일과 `svn:ignore`는 건드리지 않는다.
#[tauri::command(async)]
fn project_set_hidden(workspace: Shared<'_>, id: String, rules: Vec<String>) -> Result<StoredState, String> {
    let mut ws = lock(&workspace)?;
    ws.store.set_project_hidden(&id, rules)?;
    Ok(ws.store.state().clone())
}

/// 세션 묶음 전체를 저장한다. 규칙을 어기면(다른 프로젝트·5개 등) 저장하지 않고 이유를 돌려준다.
#[tauri::command(async)]
fn groups_set(workspace: Shared<'_>, groups: Vec<store::SessionGroup>) -> Result<StoredState, String> {
    let mut ws = lock(&workspace)?;
    ws.store.set_groups(groups)?;
    Ok(ws.store.state().clone())
}

#[tauri::command(async)]
fn session_rename(
    workspace: Shared<'_>,
    hook_states: State<'_, Arc<HookStates>>,
    id: String,
    name: String,
) -> Result<StoredState, String> {
    let mut ws = lock(&workspace)?;
    ws.store.rename_session(&id, &name)?;
    // 알림 문구에 쓰는 이름도 같이 바꾼다.
    if let Some(entry) = hook_states.states.lock().unwrap().get_mut(&id) {
        entry.name = ws
            .store
            .state()
            .sessions
            .iter()
            .find(|s| s.id == id)
            .map_or_else(|| id.clone(), |s| s.name.clone());
    }
    Ok(ws.store.state().clone())
}

#[tauri::command(async)]
fn session_delete(
    workspace: Shared<'_>,
    sessions: State<'_, Sessions>,
    id: String,
) -> Result<StoredState, String> {
    // 시작 중이면 pane 기록까지 기다린다(project_remove와 같은 이유·같은 잠금 순서).
    let start_lock = start_lock_for(&id);
    let _starting = start_lock.lock().unwrap_or_else(|e| e.into_inner());
    let (state, cleanup, pane) = {
        let mut ws = lock(&workspace)?;
        // 정리 정보는 기록을 지우기 전에 얻고, 기록 삭제가 **성공한 뒤** 셸을 끝내고 잠금 밖에서 정리한다.
        let cleanup = ws.worktree_cleanup(&id);
        let pane = ws.tmux_cleanup(&id);
        ws.store.remove_session(&id)?;
        ws.forget(&id);
        sessions.kill(&id);
        (ws.store.state().clone(), cleanup, pane)
    };
    workspace::close_then_clean(pane.into_iter().collect(), cleanup.into_iter().collect());
    Ok(state)
}

/// 저장한 기록대로 셸을 띄운다. 이미 떠 있으면 그 실행 번호를 돌려준다.
#[tauri::command(async)]
async fn session_start(
    app: AppHandle,
    id: String,
    cols: u16,
    rows: u16,
) -> Result<SessionStarted, String> {
    // 앱을 켤 때 여러 세션이 한꺼번에 시작한다. 오래 걸려도 다른 명령을 막지 않게 전용 스레드에서 돌린다.
    tauri::async_runtime::spawn_blocking(move || start_session(&app, &id, cols, rows))
        .await
        .map_err(|e| e.to_string())?
}

/// 화면 없이도 세션을 시작하는 핵심. 에이전트 제어(`spawn`)도 이것을 쓴다.
fn start_session(
    app: &AppHandle,
    id: &str,
    cols: u16,
    rows: u16,
) -> Result<SessionStarted, String> {
    let workspace: Shared<'_> = app.state();
    let sessions: State<'_, Sessions> = app.state();
    let hook_server: State<'_, HookServer> = app.state();
    let hook_states: State<'_, Arc<HookStates>> = app.state();
    let file_tracker: State<'_, Arc<FileTracker>> = app.state();
    let id = id.to_string();
    let exit_app = app.clone();
    let os_build = windows::build_number();
    // 이미 띄운 셸에 다시 붙을 때는 폴더나 셸 설치를 확인하지 않는다.
    if let Some(run) = sessions.running(&id) {
        return Ok(SessionStarted { run, os_build });
    }
    let shell = lock(&workspace)?.store.state().sessions.iter().find(|s| s.id == id).map(|s| s.shell.clone());
    app.state::<account::ClaudeDirs>().ready_for(shell.as_deref().unwrap_or_default())?;
    // 같은 세션의 시작은 한 번에 하나. 기다리는 동안 다른 요청이 시작했을 수 있어 다시 확인한다.
    let start_lock = start_lock_for(&id);
    let _starting = start_lock.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(run) = sessions.running(&id) {
        return Ok(SessionStarted { run, os_build });
    }
    // 계정을 바꾸는 사이에는 그 범위의 Claude 세션을 시작하지 않는다(옛·반쯤 바뀐 로그인으로 뜨는 것을 막는다).
    let swapping_shell = lock(&workspace)?
        .store
        .state()
        .sessions
        .iter()
        .find(|s| s.id == id && s.agent == agent::Agent::Claude)
        .map(|s| s.shell.clone());
    if let Some(shell) = swapping_shell
        && app.state::<claude_switch::Pending>().is_swapping(&rates::key_for_shell(&shell))
    {
        return Err("Claude 계정을 바꾸는 중이에요. 잠시 뒤 다시 열어 주세요".into());
    }
    if codex_switch::blocks_start(&workspace, &id) {
        return Err("Codex 계정을 바꾸는 중이에요. 잠시 뒤 다시 열어 주세요".into());
    }

    // 훅 설정 파일을 만들고 토큰을 HookServer에 등록한다. 셸 세션에서도 손으로 claude를 켤 수 있어 모든 세션에 만든다.
    {
        let shell = lock(&workspace)?.store.state().sessions.iter().find(|s| s.id == id).map(|s| s.shell.clone()).unwrap_or_default();
        let interrupt = claude_version::knows_interrupt(&shell); // 잠금 밖: WSL은 느릴 수 있다
        let is_wsl = shell.starts_with("wsl:");
        let mut ws = lock(&workspace)?;
        // 데이터 잠금을 가진 인스턴스만 훅 파일을 만들거나 덮어쓴다.
        if ws.store.owns_lock()
            && let Ok((_, token)) = ws.write_hook_settings(&id, hook_server.port(), is_wsl, interrupt)
        {
            hook_server.register(&id, &token);
        }
    }
    // 폴더 확인은 응답 없는 네트워크 경로에서 오래 걸릴 수 있어 잠금 밖에서 한다.
    drop_unsaved_codex_id(&workspace, &id);
    drop_lost_claude_id(app, &workspace, &id);
    let launch = lock(&workspace)?.launch(&id)?;
    hook_states.started.lock().unwrap().remove(&id);
    // 로그인 이메일은 잠금 밖에서 읽는다(WSL 경로는 느릴 수 있다).
    // 개별 계정(Claude)이면 프로필을 준비하고 보관함의 로그인을 옮긴다(잠금 밖: WSL 경로는 느리다).
    let account = lock(&workspace)?
        .store
        .state()
        .sessions
        .iter()
        .find(|s| s.id == id && s.agent == agent::Agent::Claude)
        .and_then(|s| s.account.clone());
    // 프로필 준비부터 실행 등록까지 로그인 회수(`release`)와 겹치지 않게 이 잠금을 끝까지 쥔다.
    let profile_guard = account.as_ref().map(|_| session_profile::guard());
    // 잠금을 기다리는 사이 계정 전환이 시작됐을 수 있다: 전환 중에는 개별 계정 세션도 열지 않는다(`release`가 회수한 로그인을 다시 가져가는 것을 막는다).
    if profile_guard.is_some() && app.state::<claude_switch::Pending>().is_swapping(&rates::key_for_shell(&launch.shell)) {
        return Err("Claude 계정을 바꾸는 중이에요. 잠시 뒤 다시 열어 주세요".into());
    }
    // 개별 계정 WSL 세션은 tmux로만 환경 변수를 넣을 수 있다: 없으면 로그인을 프로필로 옮기기 **전에** 거절한다.
    // 지금 기본 로그인과 같은 계정의 고정도 본다(기본 로그인이 바뀌면 프로필로 열려야 한다).
    if let Some(distro) = launch.shell.strip_prefix("wsl:")
        && account.is_some()
        && (launch.tmux.is_none() || !profile_tmux_ready(distro))
    {
        return Err(NO_TMUX_PROFILE.into());
    }
    let account_for_heal = account.clone();
    let profile = {
        match account {
            Some(account) => session_profile::prepare(app, &launch.shell, &account)?,
            None => None,
        }
    };
    if let Some(plan) = &profile
        && !plan.warnings.is_empty()
    {
        let _ = app.emit("session-profile-warning", serde_json::json!({ "id": id, "warnings": plan.warnings }));
    }
    let account_key = profile.as_ref().map_or_else(|| rates::key_for_shell(&launch.shell), |p| p.key.clone());
    let login = || login_email_now(app, &account_key);
    let email_before = login();
    // WSL 세션은 tmux pane에 붙는다. tmux·socat이 없으면 예전 방식으로 띄운다.
    // 고정 세션은 이어받을 대화 기록이 열릴 폴더에 있게 한다(기본 로그인이 바뀐 뒤 처음 열 때).
    // 실행 명령이 이어받는 바로 그 대화 ID로 한다(기록 확인·복사는 잠금 밖: WSL 경로는 느릴 수 있다).
    if let (Some(account), Some(conv)) = (account_for_heal.as_deref(), launch.resume.as_deref()) {
        session_profile::heal_transcript(app, &launch.shell, account, conv);
    }
    let attached = match &launch.tmux {
        Some(plan) => attach_tmux(&workspace, plan, profile.as_ref().map(|p| p.config_dir.as_str()))?,
        None => None,
    };
    // tmux 없이 예전 방식으로 뜨는 WSL 세션은 환경 변수를 넣을 수 없어 개별 계정을 쓸 수 없다(다른 계정 세션이 기본 로그인으로 뜨는 사고 방지).
    if profile.is_some() && launch.shell.starts_with("wsl:") && attached.is_none() {
        return Err(NO_TMUX_PROFILE.into());
    }
    let (mut command, typed) = match (&launch.tmux, &attached) {
        (Some(plan), Some(pane)) => (shell::wsl_socat_proxy(&plan.distro, &plan.sock, Some(&pane.pane_id))?, None),
        _ => shell::command(&launch.shell, &launch.cwd, launch.startup.as_deref())?,
    };
    // 이 세션에서 lmuxctl을 부르면 누가 불렀는지 알 수 있게 한다(WSL 제외).
    control::env::apply(&mut command, &id, launch.shell.starts_with("wsl:"));
    if let Some(plan) = profile.as_ref().filter(|_| !launch.shell.starts_with("wsl:")) {
        command.env("CLAUDE_CONFIG_DIR", &plan.config_dir);
    }
    if let Some(settings) = lock(&workspace)?.hook_settings(&id) {
        control::env::claude_hooks(&mut command, &launch.shell, &settings);
    }
    // 준비(tmux에 시작 명령 전송 포함) 도중 계정이 바뀌었으면 출처를 알 수 없으므로 저장하지 않는다.
    let login_email = login().filter(|e| Some(e) == email_before.as_ref());
    // 삭제와 겹쳐 기록 없는 셸이 남지 않도록 기록을 다시 확인하고 시작이 끝날 때까지 잠근다.
    let mut ws = lock(&workspace)?;
    ws.launch(&id)?;

    // 새 실행 시작 시 훅 상태를 초기화한다.
    hook_states.states.lock().unwrap().remove(&id);

    let exit_id = id.clone();
    // Codex 대화 기록 탐색의 기준 시각은 셸을 띄우기 전에 잡는다.
    let launched_at = std::time::SystemTime::now();
    let run = sessions.start(&id, command, cols, rows, typed, move |run, code| {
        let _ = exit_app.emit(
            "session-exit",
            SessionExit {
                id: exit_id,
                run,
                code,
            },
        );
    })?;
    // 실행 번호가 확정되면 엔트리를 만든다.
    let session_name = ws
        .store
        .state()
        .sessions
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| id.clone());
    hook_states.states.lock().unwrap().insert(
        id.clone(),
        HookEntry {
            run,
            name: session_name,
            email: hook_states.started.lock().unwrap().get(&id).cloned().unwrap_or(login_email),
            account: account_key,
            live: None,
            context: None,
        },
    );

    // 세션이 실제로 일하는 폴더(worktree 방식이면 그 작업 폴더)를 FileTracker에 등록한다.
    {
        file_tracker.register_session(&id, &launch.cwd);
        // Codex는 훅이 없으므로 대화를 여는 때 생기는 잠금 파일에서 ID를 찾는다. WSL의 Codex는 WSL 안의 기록을
        // 보므로 tmux pane에 붙은 세션만 찾는다(tmux 없는 예전 방식은 pane을 몰라 제외).
        let wsl = launch.shell.starts_with("wsl:");
        let pane = match (&launch.tmux, &attached) {
            (Some(plan), Some(p)) => Some((plan.distro.clone(), p.pane_id.clone(), plan.owner.clone())),
            _ => None,
        };
        let needs_id = ws.store.state().sessions.iter().any(|s| {
            s.id == id && s.agent == agent::Agent::Codex && s.agent_session.is_none() && (!wsl || pane.is_some())
        });
        // Codex는 훅이 없어 화면 글자로 작업 중·승인 대기를 알아낸다(사이드바 점).
        if ws.store.state().sessions.iter().any(|s| s.id == id && s.agent == agent::Agent::Codex) {
            watch_codex_state(app.clone(), id.clone(), run);
        }
        if needs_id {
            watch_codex_conversation(app.clone(), id.clone(), run, launch.cwd.clone(), launched_at, wsl.then_some(pane).flatten());
        }
    }

    ws.launched(&id);
    if let (Some(plan), Some(pane)) = (launch.tmux.clone(), attached) {
        // 시작할 때의 크기를 모아 적용한다. 화면이 글자 크기를 잰 뒤 `session_resize`로 보내는 크기가 나중에 오면
        // 그것이 이긴다(`resize_soon`은 가장 나중 요청만 적용). 화면 없는 숨김 세션은 이 크기로 남는다.
        wsl_tmux::resize_soon(&id, plan.distro.clone(), plan.session_name.clone(), pane.pane_id.clone(), plan.owner.clone(), cols, rows);
        // 접속이 끝난 뒤 화면을 다시 그리게 한다(중계는 새로 나오는 출력만 전달한다).
        // 중계 접속 전에 그린 화면은 사라지므로(접속은 WSL을 여럿 띄우면 몇 초 걸리기도 한다) 접속한 뒤에 그린다.
        std::thread::spawn(move || {
            let _ = wsl_tmux::refresh(&plan.distro, &pane.pane_id, &plan.sock);
        });
    }
    Ok(SessionStarted { run, os_build })
}

/// 붙은 tmux pane.
struct TmuxPane {
    pane_id: String,
}

/// 같은 세션의 시작을 한 번에 하나씩 하게 하는 잠금. 두 요청이 pane을 따로 만들거나 서로의 중계를 교체하지 않게,
/// 뒤에 온 요청은 앞의 시작이 끝나길 기다렸다가 이미 시작됐으면 그 실행을 돌려받는다.
fn start_lock_for(session_id: &str) -> std::sync::Arc<std::sync::Mutex<()>> {
    static LOCKS: std::sync::Mutex<Vec<(String, std::sync::Arc<std::sync::Mutex<()>>)>> = std::sync::Mutex::new(Vec::new());
    let mut locks = LOCKS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, lock)) = locks.iter().find(|(id, _)| id == session_id) {
        return lock.clone();
    }
    let lock = std::sync::Arc::new(std::sync::Mutex::new(()));
    locks.push((session_id.to_string(), lock.clone()));
    lock
}

/// WSL 세션을 tmux pane에 붙인다(작업 공간 잠금 밖). 저장한 pane이 살아 있으면 중계만 다시 걸고,
/// 없으면 새로 만들어 에이전트 명령을 입력한 뒤 기록한다. tmux·socat이 없으면 `None`(예전 방식).
/// 새 pane을 만든 뒤 어느 단계든 실패하면 이번에 만든 pane만 닫는다(재시도에서 에이전트 명령을 건너뛰지 않게).
fn attach_tmux(workspace: &Shared<'_>, plan: &workspace::TmuxPlan, config_dir: Option<&str>) -> Result<Option<TmuxPane>, String> {
    // 계획을 읽은 뒤 기록이 바뀌었을 수 있다(삭제 등). 지금 기록의 pane을 쓴다.
    let stored = lock(workspace)?
        .store
        .state()
        .sessions
        .iter()
        .find(|s| s.id == plan.session_id)
        .and_then(|s| s.tmux_pane_id.clone());
    match wsl_tmux::probe_tools(&plan.distro) {
        Ok(None) => {}
        // tmux가 없으면 살아 있는 tmux 창도 없다: 예전 방식으로 연다.
        Ok(Some("tmux")) => return Ok(None),
        // socat만 없으면 저장된 tmux 창이 살아 있거나 확인하지 못할 때 하나 더 띄우지 않는다.
        Ok(Some(_)) => {
            if let Some(pane) = stored.as_deref()
                && !matches!(wsl_tmux::pane_state(&plan.distro, pane, &plan.owner), Ok(false))
            {
                return Err("WSL에 socat(또는 tmux)이 없어 살아 있는 tmux 창에 다시 연결할 수 없어요. `sudo apt install tmux socat`으로 설치해 주세요".into());
            }
            return Ok(None);
        }
        // 확인하지 못했는데 저장된 pane이 있으면 그 안의 에이전트가 살아 있을 수 있다: 예전 방식으로 하나 더 띄우지 않는다.
        Err(e) if stored.is_some() => return Err(format!("WSL tmux를 확인하지 못했어요. 잠시 뒤 다시 열어 주세요: {e}")),
        Err(_) => return Ok(None),
    }
    // 살았는지 알 수 없으면(시간 초과 등) 새 pane을 만들지 않는다: 옛 에이전트가 살아 있으면 둘이 돈다.
    let alive = match stored.as_deref() {
        Some(pane) => wsl_tmux::pane_state(&plan.distro, pane, &plan.owner)
            .map_err(|e| format!("WSL tmux 창 상태를 확인하지 못했어요. 잠시 뒤 다시 열어 주세요: {e}"))?
            .then_some(pane),
        None => None,
    };
    if let Some(pane) = alive {
        // 이미 도는 pane에는 다시 입력하지 않는다(재시작 때 `claude --resume`이 TUI에 입력되는 사고 방지).
        wsl_tmux::arm_relay(&plan.distro, pane, &plan.sock)?;
        return Ok(Some(TmuxPane { pane_id: pane.to_string() }));
    }
    // 이 pane 안에서 lmuxctl을 부르면 누가 불렀는지 알 수 있게 한다.
    let mut env = wsl_tmux::session_env(&plan.distro, &plan.session_name, &plan.session_id, control::env::cli_path().as_deref());
    // 데이터 폴더를 따로 쓰는 앱(미리보기)이 그 폴더를 세션에 넘기지 못하면 세션 안 `lmuxctl`이 다른 Lmux에 붙는다. 띄우지 않는다.
    if std::env::var("LMUX_DATA_DIR").is_ok_and(|d| !d.is_empty()) && !env.iter().any(|e| e.starts_with("LMUX_DATA_DIR=")) {
        return Err("이 WSL 세션에 데이터 폴더를 넘기지 못했어요(tmux 3.2 이상 필요). 이대로 띄우면 다른 Lmux에 연결돼요".into());
    }
    let settings = lock(workspace)?.hook_settings(&plan.session_id);
    if let Some(path) = settings.filter(|_| wsl_tmux::can_set_env(&plan.distro)) {
        env.push(format!("LMUX_CLAUDE_SETTINGS={}", workspace::windows_to_wsl_path(&path.to_string_lossy())));
        env.push(format!("BASH_FUNC_claude%%={}", control::env::BASH_CLAUDE));
    }
    if let Some(dir) = config_dir {
        // 개별 계정: 이 pane의 claude가 프로필 폴더를 쓰게 한다. 환경 변수를 못 넣으면 기본 로그인으로 뜨므로 시작하지 않는다.
        if !wsl_tmux::can_set_env(&plan.distro) {
            return Err("이 WSL의 tmux가 오래돼 개별 계정으로 열 수 없어요. 기본 계정으로 바꿔 주세요".into());
        }
        env.push(format!("CLAUDE_CONFIG_DIR={dir}"));
    }
    wsl_tmux::forget_sizes(&plan.session_id); // 새 pane이므로 이전 pane의 크기 기록은 쓰지 않는다
    let pane = wsl_tmux::create_pane(&plan.distro, &plan.session_name, &plan.workdir, wsl_tmux::SplitDir::Vertical, &plan.owner, &env)?;
    let setup = (|| -> Result<(), String> {
        wsl_tmux::arm_relay(&plan.distro, &pane, &plan.sock)?;
        if let Some(line) = &plan.startup {
            wsl_tmux::type_command(&plan.distro, &pane, line)?;
        }
        lock(workspace)?
            .store
            .set_session_tmux(&plan.session_id, &pane, &plan.session_name)
    })();
    match setup {
        Ok(()) => Ok(Some(TmuxPane { pane_id: pane })),
        Err(error) => {
            let _ = wsl_tmux::remove_pane(&plan.distro, &pane, &plan.sock, &plan.owner);
            Err(error)
        }
    }
}

/// 저장된 Codex 대화 ID에 기록 파일이 없으면 지운다: 첫 지시 전에 닫은 대화는 기록이 남지 않아
/// `codex resume <ID>`가 "No saved session"으로 실패한다. 지우면 새 대화로 시작하고 ID를 다시 찾는다.
/// WSL 세션은 WSL 안의 기록을 `wsl.exe`로 확인한다(확인하지 못하면 그대로 둔다). 확인은 작업 공간 잠금 밖에서 한다.
fn drop_unsaved_codex_id(workspace: &Shared<'_>, id: &str) {
    let Some((shell, conversation)) = lock(workspace).ok().and_then(|ws| {
        ws.store
            .state()
            .sessions
            .iter()
            .find(|s| s.id == id && s.agent == agent::Agent::Codex)
            .and_then(|s| Some((s.shell.clone(), s.agent_session.clone()?)))
    }) else {
        return;
    };
    let saved = match shell.strip_prefix("wsl:") {
        Some(distro) => wsl_tmux::codex_rollout_exists(distro, &conversation).ok(),
        None => std::env::var_os("CODEX_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("USERPROFILE").map(|p| std::path::Path::new(&p).join(".codex")))
            .map(|home| codex_resume::rollout_path(&home, &conversation).is_some()),
    };
    if saved == Some(false)
        && let Ok(mut ws) = lock(workspace)
    {
        // 확인하는 사이 다른 ID로 바뀌었으면 건드리지 않는다.
        if ws.store.state().sessions.iter().any(|s| s.id == id && s.agent_session.as_deref() == Some(conversation.as_str())) {
            let _ = ws.store.clear_agent_session(id);
        }
    }
}

/// 저장된 Claude 대화 ID에 기록 파일이 없으면 지운다: Claude는 오래된 기록을 스스로 지우고(기본 30일),
/// 그러면 `claude --resume <ID>`가 "No conversation found"로 끝나 셸만 남는다. 지우면 새 대화로 시작한다.
/// WSL은 세션을 열 때마다 네트워크 경로를 훑게 되어 보지 않는다.
fn drop_lost_claude_id(app: &AppHandle, workspace: &Shared<'_>, id: &str) {
    let Some((shell, account, conversation)) = lock(workspace).ok().and_then(|ws| {
        let s = ws.store.state().sessions.iter().find(|s| s.id == id && s.agent == agent::Agent::Claude)?;
        Some((s.shell.clone(), s.account.clone(), s.agent_session.clone()?))
    }) else {
        return;
    };
    // 설정 폴더를 따로 정해 쓰는 PC에서는 기록이 다른 곳에 있을 수 있어 판단하지 않는다.
    if shell.starts_with("wsl:") || std::env::var_os("CLAUDE_CONFIG_DIR").is_some() {
        return;
    }
    // 고정 계정 세션의 기록은 기본 폴더와 프로필 가운데 어느 쪽에든 있을 수 있다(열기 직전에 옮긴다). 한 곳이라도 알 수 없으면 그대로 둔다.
    let mut dirs = vec![session_profile::config_dir_of(app, &shell, None)];
    if let Some(account) = &account {
        dirs.push(session_profile::profile_dir(app, &rates::key_for_shell(&shell), account));
    }
    let lost = dirs.iter().all(|d| d.as_ref().is_ok_and(|d| !acct_switch::transcript_exists(d, &conversation)));
    if lost
        && let Ok(mut ws) = lock(workspace)
        && ws.store.owns_lock()
    {
        let _ = ws.store.forget_agent_session(id, &conversation);
    }
}

/// 끝난 Codex 실행의 작업 중·승인 대기 표시를 지우고, 절전 방지를 다시 계산한다(같은 실행의 상태일 때만).
fn clear_codex_live(app: &AppHandle, id: &str, run: u64) {
    let states: State<'_, Arc<HookStates>> = app.state();
    let mut guard = states.states.lock().unwrap();
    let Some(entry) = guard.get_mut(id) else { return };
    if entry.run != run || entry.live.is_none() {
        return;
    }
    entry.live = None;
    let payload = SessionStatePayload {
        id: id.to_string(),
        run,
        live: None,
        context: entry.context.clone().map(ContextPayload::from),
    };
    drop(guard);
    let _ = app.emit("session-state", payload);
    if !any_session_working(&states) {
        let wake: State<'_, std::sync::mpsc::Sender<bool>> = app.state();
        let _ = wake.send(false);
    }
}

/// 화면에서 읽은 Codex 상태로 사이드바 표시를 정한다. `used`: 이 세션에 이미 대화가 있는지(저장된 대화 ID).
/// 일하다 멈추면 완료. 앱을 다시 켜서 이미 입력만 기다리는 대화에 붙었을 때도(`used`) 완료로 본다:
/// Working을 못 봤다고 "실행 중"에 머물면 끝난 세션과 구분되지 않는다. 한 번도 쓰지 않은 새 세션만 표시가 없다.
fn codex_next_live(seen: control::state::AgentState, live: &Option<Live>, used: bool) -> Option<Live> {
    use control::state::AgentState;
    match (seen, live) {
        (AgentState::Working, _) => Some(Live::Working),
        (AgentState::Waiting, _) => Some(Live::Waiting { request: String::new() }),
        (AgentState::Idle, Some(_)) => Some(Live::Done),
        (AgentState::Idle, None) => used.then_some(Live::Done),
        (AgentState::Unknown, live) => live.clone(),
    }
}

/// 지난 확인 뒤 `elapsed_ms`가 지났는데 마지막 출력 뒤 시간이 그만큼(±오차) 늘었으면 그 사이 새 출력이 없던 것이다.
/// 단순히 "줄지 않았다"만 보면, 직전 값이 작았을 때 확인 직전에 온 새 출력을 놓친다.
fn no_new_output(now_idle: Option<u64>, prev_idle: Option<u64>, elapsed_ms: u64) -> bool {
    const SLACK_MS: u64 = 50;
    matches!((now_idle, prev_idle), (Some(now), Some(prev)) if now + SLACK_MS >= prev.saturating_add(elapsed_ms))
}

#[cfg(test)]
mod no_new_output_tests {
    use super::no_new_output;

    #[test]
    fn idle_must_have_grown_by_the_elapsed_time() {
        assert!(no_new_output(Some(2000), Some(1000), 1000));
        assert!(no_new_output(Some(1990), Some(1000), 1000), "타이머 오차");
        assert!(!no_new_output(Some(500), Some(100), 1000), "직전 값이 작아도 새 출력을 놓치지 않는다");
        assert!(!no_new_output(Some(50), Some(1000), 1000));
        assert!(!no_new_output(Some(1000), None, 1000), "처음 확인");
        assert!(!no_new_output(None, Some(1000), 1000), "활동을 알 수 없음");
    }
}

/// Codex 세션의 화면을 1초마다 읽어 작업 중·승인 대기·완료를 세션 상태(`live`)로 반영한다.
/// 승인 대기는 훅이 아니라 화면에서 알아낸 것이라 `request`가 비어 있고, 화면의 승인 단추는 보이지 않는다.
/// 알 수 없는 화면(`Unknown`)은 이전 상태를 그대로 둔다. 세션이 끝나거나 다시 시작되면 멈춘다.
fn watch_codex_state(app: AppHandle, id: String, run: u64) {
    std::thread::spawn(move || {
        use control::state::codex_screen_state;
        let home = std::env::var_os("CODEX_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("USERPROFILE").map(|p| std::path::Path::new(&p).join(".codex")));
        // WSL 세션의 기록은 WSL 홈(`\\wsl$\<배포판>\home\<사용자>\.codex`)에 있다. 목록은 1분마다만 다시 만든다.
        let distro = lock(&app.state::<Mutex<Workspace>>()).ok().and_then(|ws| {
            ws.store.state().sessions.iter().find(|s| s.id == id).and_then(|s| s.shell.strip_prefix("wsl:").map(String::from))
        });
        let mut wsl_homes: (Vec<std::path::PathBuf>, Option<std::time::Instant>) = (Vec::new(), None);
        let mut tick = 0u32;
        let has_conversation = || {
            lock(&app.state::<Mutex<Workspace>>())
                .ok()
                .and_then(|ws| ws.store.state().sessions.iter().find(|s| s.id == id).and_then(|s| s.agent_session.clone()))
        };
        let mut used = has_conversation().is_some();
        let mut last_idle: Option<u64> = None;
        let mut last_checked: Option<std::time::Instant> = None;
        let mut last_seen: Option<control::state::AgentState> = None;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            tick = tick.wrapping_add(1);
            let sessions: State<'_, Sessions> = app.state();
            if sessions.running(&id) != Some(run) {
                clear_codex_live(&app, &id, run);
                return;
            }
            // 출력이 없던 사이(마지막 출력 뒤 시간이 계속 늘기만 함)에는 8MB까지 되는 링을 복사·재생하지 않고 이전 판정을 쓴다.
            let idle = sessions.activity(&id).ok().filter(|a| a.run == run).map(|a| a.idle_ms);
            let checked = std::time::Instant::now();
            let elapsed = last_checked.map_or(0, |t| u64::try_from(checked.duration_since(t).as_millis()).unwrap_or(u64::MAX));
            // 5번에 한 번은 무조건 다시 읽어, 판정이 굳는 일이 있어도 곧 바로잡는다.
            let quiet = !tick.is_multiple_of(5) && no_new_output(idle, last_idle, elapsed);
            last_idle = idle;
            last_checked = Some(checked);
            let seen = match last_seen.filter(|_| quiet) {
                Some(seen) => seen,
                None => {
                    let Ok(snap) = sessions.snapshot(&id) else { continue };
                    if snap.run != run {
                        clear_codex_live(&app, &id, run);
                        return;
                    }
                    let screen = control::screen::render(&snap.bytes, snap.cols, snap.rows, 60);
                    let seen = codex_screen_state(&screen);
                    last_seen = Some(seen);
                    seen
                }
            };
            // 컨텍스트는 대화 기록 파일에서 5초마다 읽는다(Codex는 상태줄을 Lmux에 알리지 않는다).
            let read_ctx = if tick.is_multiple_of(5) {
                let conversation = has_conversation();
                used = conversation.is_some();
                if let Some(distro) = &distro
                    && wsl_homes.1.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(60))
                {
                    wsl_homes = (account::wsl_codex_homes(distro), Some(std::time::Instant::now()));
                }
                match (&distro, conversation) {
                    (Some(_), Some(c)) => codex_resume::context_in(&wsl_homes.0, &c),
                    (None, Some(c)) => home.as_deref().and_then(|h| codex_resume::context_of(h, &c)),
                    _ => None,
                }
            } else {
                None
            };
            let states: State<'_, Arc<HookStates>> = app.state();
            let mut guard = states.states.lock().unwrap();
            let Some(entry) = guard.get_mut(&id) else { continue };
            if entry.run != run {
                return;
            }
            let next = codex_next_live(seen, &entry.live, used);
            let ctx_changed = read_ctx.is_some() && read_ctx != entry.context;
            let old_context = entry.context.clone();
            if ctx_changed {
                entry.context = read_ctx;
            }
            if next == entry.live && !ctx_changed {
                continue;
            }
            entry.live = next.clone();
            let payload = SessionStatePayload {
                id: id.clone(),
                run,
                live: next.clone().map(LivePayload::from),
                context: entry.context.clone().map(ContextPayload::from),
            };
            let (name, new_context) = (entry.name.clone(), entry.context.clone());
            drop(guard);
            let _ = app.emit("session-state", payload);
            notify_context(&app, &name, old_context.as_ref(), new_context.as_ref());
            // 절전 방지: 일하는 세션이 있으면 켜고, 모두 멈췄으면 끈다(Claude 훅과 같은 규칙).
            let wake: State<'_, std::sync::mpsc::Sender<bool>> = app.state();
            if matches!(next, Some(Live::Working)) {
                let _ = wake.send(true);
            } else if !any_session_working(&states) {
                let _ = wake.send(false);
            }
        }
    });
}

/// 시작한 Codex 세션의 대화 ID를 찾아 저장한다. Codex가 대화를 열면서 잡는 잠금 파일과 그 파일을 쥔
/// 프로세스로 이 세션 것인지 확인한다(`codex_resume::locate`). 세션이 끝나거나 다시 시작되면 멈춘다.
/// `since`는 셸을 띄우기 전에 잡은 시각이다. 디스크 탐색은 작업 공간 잠금 밖에서 하고,
/// 저장 직전에 같은 실행이 아직 살아 있고 ID가 비어 있는지 다시 확인한다.
/// 후보가 모호하면(`codex_resume::find`) 저장하지 않고 새 대화로 남긴다.
/// `wsl`은 WSL 세션의 (배포판, tmux pane, 소유 표시)이다.
fn watch_codex_conversation(
    app: AppHandle,
    id: String,
    run: u64,
    cwd: String,
    since: std::time::SystemTime,
    wsl: Option<(String, String, String)>,
) {
    let home = std::env::var_os("CODEX_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| std::path::Path::new(&p).join(".codex")));
    let Some(home) = home.or_else(|| wsl.as_ref().map(|_| std::path::PathBuf::new())) else { return };
    std::thread::spawn(move || {
        let alive = |app: &AppHandle| {
            let sessions: State<'_, Sessions> = app.state();
            sessions.running(&id) == Some(run)
        };
        // 잠금 파일은 대화를 여는 즉시 생기지만 같은 때 시작한 다른 Codex를 가리려고 시작 뒤 15초는 기다린다.
        // 세션이 끝날 때까지 보되, 오래 못 정하면 호출 비용(WSL은 wsl.exe 실행)을 줄이려고 간격을 늘린다.
        let began = std::time::Instant::now();
        loop {
            let waited = began.elapsed();
            let every = if waited < std::time::Duration::from_secs(60) {
                2
            } else if waited < std::time::Duration::from_secs(600) {
                10
            } else {
                30
            };
            std::thread::sleep(std::time::Duration::from_secs(every));
            if !alive(&app) {
                return;
            }
            let workspace: Shared<'_> = app.state();
            let taken: Vec<String> = {
                let Ok(ws) = lock(&workspace) else { return };
                if ws
                    .store
                    .state()
                    .sessions
                    .iter()
                    .any(|s| s.id == id && s.agent_session.is_some())
                {
                    return;
                }
                ws.store.state().sessions.iter().filter_map(|s| s.agent_session.clone()).collect()
            };
            // 프로세스 확인(WSL은 wsl.exe 호출)은 잠금 밖에서 한다.
            let found = match &wsl {
                Some((distro, pane, owner)) => {
                    // 판정 시각은 잠금 목록을 읽기 전에 잡는다(그 시각 전에 생긴 잠금은 모두 목록에 있다).
                    let now = std::time::SystemTime::now();
                    wsl_tmux::codex_probe(distro, pane, owner).ok().and_then(|out| {
                        let (starts, locks) = codex_resume::parse_probe(&out);
                        codex_resume::pick_wsl(&starts, locks, &taken, now, &codex_resume::parse_saved(&out))
                    })
                }
                None => codex_resume::locate(&home, &cwd, since, &taken, app.state::<Sessions>().pid(&id, run)),
            };
            let Some(found) = found else { continue };
            // 탐색 중에 세션이 끝났거나 다시 시작됐으면 이 ID는 버린다.
            if !alive(&app) {
                return;
            }
            let Ok(mut ws) = lock(&workspace) else { return };
            // 잠금을 기다리는 사이 세션이 끝났거나 다시 시작됐을 수 있으니, 잠금 안에서 한 번 더 본다.
            if !alive(&app) {
                return;
            }
            // 저장 직전에, 그 사이 다른 세션이 같은 ID를 가져갔거나 이 세션이 이미 ID를 얻었는지 다시 본다.
            let claimed = ws.store.state().sessions.iter().any(|s| {
                s.agent_session.as_deref() == Some(found.as_str()) || (s.id == id && s.agent_session.is_some())
            });
            if claimed {
                continue;
            }
            if ws.store.owns_lock() && ws.store.set_agent_session(&id, &found).is_ok() {
                return;
            }
        }
    });
}

/// 승인 대기 중인 훅 요청에 응답한다.
/// `request`는 `PermissionRequest` 훅의 tool_use_id/tool_name (오래된 클릭 방지),
/// `choice`는 1(예) · 2(세션 동안 허용) · 3(아니요).
#[tauri::command(async)]
fn session_approve(
    sessions: State<'_, Sessions>,
    hook_states: State<'_, Arc<HookStates>>,
    id: String,
    run: u64,
    request: String,
    choice: u8,
) -> Result<(), String> {
    if choice == 0 || choice > 3 {
        return Err("선택 번호는 1·2·3이에요".into());
    }
    if request.is_empty() {
        return Err("화면에서 알아낸 승인 대기라 Lmux가 대신 답할 수 없어요".into());
    }
    claim_approval(&mut hook_states.states.lock().unwrap(), &id, run, &request)?;
    let sent = sessions.write(&id, run, 0, format!("{choice}\r").into_bytes());
    if sent.is_err() {
        // 보내지 못했으면 다시 답할 수 있게 되돌린다(그 사이 새 훅이 왔으면 그대로 둔다).
        if let Some(entry) = hook_states.states.lock().unwrap().get_mut(&id)
            && entry.run == run
            && entry.live.is_none()
        {
            entry.live = Some(Live::Waiting { request });
        }
    }
    sent
}

/// 같은 승인 요청에 한 번만 답하게, 확인과 동시에 대기 상태를 비운다(Alt+1 연타·단추 중복 클릭).
/// 다음 상태는 다음 훅이 알려 준다.
fn claim_approval(states: &mut HashMap<String, HookEntry>, id: &str, run: u64, request: &str) -> Result<(), String> {
    let entry = states.get_mut(id).ok_or("세션이 없어요")?;
    if entry.run != run {
        return Err("실행 번호가 맞지 않아요".into());
    }
    match &entry.live {
        Some(Live::Waiting { request: r }) if r == request => {
            entry.live = None;
            Ok(())
        }
        _ => Err("지금은 승인 대기 상태가 아니에요".into()),
    }
}

#[cfg(test)]
mod approval_tests {
    use super::*;

    #[test]
    fn the_same_request_is_answered_only_once() {
        let entry = HookEntry {
            run: 2,
            name: String::new(),
            account: String::new(),
            email: None,
            live: Some(Live::Waiting { request: "t1".into() }),
            context: None,
        };
        let mut states = HashMap::from([("s".to_string(), entry)]);
        assert!(claim_approval(&mut states, "s", 1, "t1").is_err(), "옛 실행");
        assert!(claim_approval(&mut states, "s", 2, "t0").is_err(), "옛 요청");
        assert!(claim_approval(&mut states, "s", 2, "t1").is_ok());
        assert!(claim_approval(&mut states, "s", 2, "t1").is_err(), "두 번째는 거절");
        assert_eq!(states["s"].live, None);
    }
}

#[tauri::command(async)]
fn session_attach(
    sessions: State<'_, Sessions>,
    id: String,
    viewer: u64,
    on_output: Channel<InvokeResponseBody>,
) -> Result<AttachInfo, String> {
    sessions.attach(
        &id,
        viewer,
        Box::new(move |data| on_output.send(InvokeResponseBody::Raw(data)).is_ok()),
    )
}

#[tauri::command(async)]
fn session_detach(sessions: State<'_, Sessions>, id: String, viewer: u64) {
    sessions.detach(&id, viewer);
}

#[tauri::command(async)]
fn session_ack(sessions: State<'_, Sessions>, id: String, viewer: u64, bytes: usize) {
    sessions.ack(&id, viewer, bytes);
}

// 입력은 화면이 하나씩 차례로 보낸다. 실제 쓰기는 세션의 전용 스레드가 하므로 막히지 않는다.
#[tauri::command]
fn session_write(
    app: AppHandle,
    sessions: State<'_, Sessions>,
    id: String,
    run: u64,
    viewer: u64,
    data: String,
    binary: bool,
) -> Result<(), String> {
    // 바이너리 입력(마우스 보고)은 문자 하나가 바이트 하나다.
    let bytes = if binary {
        data.chars().map(|c| c as u8).collect()
    } else {
        data.into_bytes()
    };
    // 사람이 입력창에 쓰다 만 글이 있으면 위임 회신·다음 지시를 자동으로 보내지 않는다(마우스 보고는 제외, 쓰기 성공 뒤에만).
    let typed = (!binary).then(|| bytes.clone());
    sessions.write(&id, run, viewer, bytes)?;
    if let Some(typed) = typed {
        control::host::note_input(&app, &id, run, &typed);
    }
    Ok(())
}

// 리사이즈도 화면이 하나씩 보낸다. OS 호출이 늦어도 UI가 멈추지 않게 메인 스레드 밖에서 돈다.
#[tauri::command(async)]
fn session_resize(
    workspace: Shared<'_>,
    sessions: State<'_, Sessions>,
    id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    // WSL 세션은 tmux pane의 크기도 맞춘다(모아서 마지막 크기만, 이 스레드는 기다리지 않는다).
    if let Some((distro, name, pane, owner)) = lock(&workspace).ok().and_then(|ws| ws.tmux_target(&id)) {
        wsl_tmux::resize_soon(&id, distro, name, pane, owner, cols, rows);
    }
    sessions.resize(&id, cols, rows)
}

#[tauri::command(async)]
fn session_kill(sessions: State<'_, Sessions>, id: String) {
    sessions.kill(&id);
}

const NO_TMUX_PROFILE: &str = "이 WSL에는 tmux 3.2 이상(또는 socat)이 없어 개별 계정으로 열 수 없어요. 기본 계정으로 바꿔 주세요";

/// 개별 계정 WSL 세션을 열 수 있는가: tmux·socat이 있고 새 창에 환경 변수를 넣을 수 있다(`CLAUDE_CONFIG_DIR`).
fn profile_tmux_ready(distro: &str) -> bool {
    wsl_tmux::check_tools(distro).is_ok() && wsl_tmux::can_set_env(distro)
}

/// 계정 변경 요청을 저장된 지정(`old`)과 견줘 새 지정을 정한다. 바깥 `None`은 바꿀 것 없음.
/// 고른 계정은 지금 기본 로그인과 같아도 그대로 지정한다: 나중에 기본 로그인이 바뀌어도 세션은 그 계정을 지킨다
/// (같은 동안에는 `session_profile`이 기본 폴더로 연다). "기본 계정"을 고르면 지정을 푼다.
fn account_change(requested: Option<String>, old: Option<String>) -> Option<Option<String>> {
    let normal = |a: Option<String>| a.map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty());
    let (requested, old) = (normal(requested), normal(old));
    (requested != old).then_some(requested)
}

#[cfg(test)]
mod account_change_tests {
    use super::account_change;
    fn s(v: &str) -> Option<String> {
        Some(v.to_string())
    }

    #[test]
    fn the_change_log_line_masks_emails_and_cleans_the_caller() {
        let line = super::account_change_line(5, "s1", "wsl:U", Some("Me@x.com"), None, "edit\nX y", "옮김");
        assert!(line.starts_with("5 s1 wsl:U 고정 #") && line.ends_with(" -> 기본 via=unknown 옮김\n"), "{line}");
        assert!(!line.contains('@') && !line.contains("me"));
        let again = super::account_change_line(5, "s1", "wsl:U", None, Some("me@x.com"), "restart", "옮김");
        assert_eq!(line.split(' ').nth(4), again.split(' ').nth(6), "같은 계정은 같은 지문");
    }

    #[test]
    fn choosing_the_default_releases_a_pin() {
        assert_eq!(account_change(None, s("b@x.com")), Some(None));
    }

    #[test]
    fn nothing_changes_when_the_same_choice_is_saved_again() {
        assert_eq!(account_change(s("B@x.com"), s("b@x.com")), None);
        assert_eq!(account_change(None, None), None);
        assert_eq!(account_change(s(" "), None), None);
    }

    #[test]
    fn a_chosen_account_is_pinned_even_when_it_is_the_current_login() {
        // 기본 로그인이 지금 a여도 a를 고르면 a로 고정한다(나중에 기본 로그인이 바뀌어도 따라가지 않는다).
        assert_eq!(account_change(s("A@x.com"), None), Some(s("a@x.com")));
        assert_eq!(account_change(s("a@x.com"), s("b@x.com")), Some(s("a@x.com")));
    }
}

/// 세션이 쓸 Claude 계정을 바꾼다(`None`은 그 위치의 기본 로그인). 도는 세션은 멈추고(WSL은 pane도 닫는다) 같은 대화의
/// 기록을 새 계정의 설정 폴더로 복사해 `--resume`으로 이어지게 한다. 다시 여는 것은 화면이 한다.
/// 세션 계정 변경 기록 한 줄(이메일은 가린다). `via`는 부른 화면.
fn account_change_line(at_ms: u64, id: &str, scope: &str, old: Option<&str>, new: Option<&str>, via: &str, outcome: &str) -> String {
    // 계정은 이메일 대신 짧은 지문(SHA-256 앞 8자리)으로 남긴다. 같은 계정끼리만 견줄 수 있다.
    let side = |a: Option<&str>| {
        a.map_or_else(|| "기본".to_string(), |a| {
            use sha2::{Digest, Sha256};
            let h = Sha256::digest(a.trim().to_lowercase().as_bytes());
            format!("고정 #{}", h.iter().take(4).map(|b| format!("{b:02x}")).collect::<String>())
        })
    };
    let via = if matches!(via, "edit" | "restart") { via } else { "unknown" };
    format!("{at_ms} {id} {scope} {} -> {} via={via} {outcome}\n", side(old), side(new))
}

/// 세션 계정 변경을 데이터 폴더 `diag/account-changes.log`에 남긴다(누가 언제 바꿨는지 나중에 확인용). 실패는 무시한다.
/// 256KiB가 넘으면 `.old`로 돌려 쓴다.
fn log_account_change(app: &AppHandle, line: &str) {
    use std::io::Write;
    let Some(dir) = app.state::<claude_switch::VaultDir>().0.parent().map(|d| d.join("diag")) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("account-changes.log");
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::rename(&file, dir.join("account-changes.log.old"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
        let _ = f.write_all(line.as_bytes());
    }
}

#[tauri::command(async)]
fn session_set_account(app: AppHandle, id: String, account: Option<String>, via: Option<String>) -> Result<StoredState, String> {
    let via = via.unwrap_or_default();
    let workspace: Shared<'_> = app.state();
    let sessions: State<'_, Sessions> = app.state();
    // 이 세션의 시작·다른 계정 변경과 겹치지 않게 **읽기 전에** 잠근다(기다린 뒤의 최신 값으로 판단한다).
    let start_lock = start_lock_for(&id);
    let _starting = start_lock.lock().unwrap_or_else(|e| e.into_inner());
    let (shell, old) = {
        let ws = lock(&workspace)?;
        let s = ws.store.state().sessions.iter().find(|s| s.id == id).ok_or("세션이 없어요")?;
        if s.agent != agent::Agent::Claude {
            return Err("Claude 세션만 계정을 바꿀 수 있어요".into());
        }
        (s.shell.clone(), s.account.clone())
    };
    let scope = rates::key_for_shell(&shell);
    if app.state::<claude_switch::Pending>().is_swapping(&scope) {
        return Err("Claude 계정을 바꾸는 중이에요. 잠시 뒤 다시 시도해 주세요".into());
    }
    // 현재 로그인과 같은 계정을 고정해도 그동안은 기본 폴더로 열린다(`config_dir_of`가 같으면 아래에서 지정만 저장).
    let Some(new) = account_change(account, old.clone()) else {
        return Ok(lock(&workspace)?.store.state().clone());
    };
    if let Some(email) = &new {
        let vault_dir: State<'_, claude_switch::VaultDir> = app.state();
        if acct_switch::Vault(vault_dir.0.clone()).holder(&scope, email).is_none() {
            return Err(format!("{email} 계정이 이 위치에 등록돼 있지 않아요. 계정·사용량에서 먼저 등록해 주세요"));
        }
    }
    let (from, to) = (
        session_profile::config_dir_of(&app, &shell, old.as_deref())?,
        session_profile::config_dir_of(&app, &shell, new.as_deref())?,
    );
    // 설정 폴더가 같으면(지금 로그인과 같은 계정의 지정을 푸는 경우) 지정만 저장한다: 종료·기록 복사를 하면 대화를 잃을 수 있다.
    let note = |outcome: &str| {
        let line = account_change_line(usage::now_ms(), &id, &scope, old.as_deref(), new.as_deref(), &via, outcome);
        log_account_change(&app, &line);
    };
    // 개별 계정 WSL 세션은 tmux가 있어야 열린다: 멈추기 전에 확인한다(멈춘 뒤 다시 열지 못하는 일이 없게).
    // 지금 로그인과 같은 계정의 고정도 본다: 기본 로그인이 바뀌면 그때부터 프로필로 열린다.
    if new.is_some()
        && let Some(distro) = shell.strip_prefix("wsl:")
        && !profile_tmux_ready(distro)
    {
        return Err(NO_TMUX_PROFILE.into());
    }
    if from == to {
        let mut ws = lock(&workspace)?;
        ws.store.set_session_account(&id, new.as_deref())?;
        note("지정만");
        return Ok(ws.store.state().clone());
    }
    // 옛 계정으로 도는 프로세스를 먼저 멈춘다(WSL은 pane까지 닫아야 새 환경으로 다시 만들어진다).
    let pane = lock(&workspace)?.tmux_cleanup(&id);
    // 중계가 끊겨도 pane 안의 에이전트가 살아 있으면 돌던 세션이다(확인하지 못하면 돌던 것으로 본다).
    let was_running = sessions.running(&id).is_some()
        || pane.as_ref().is_some_and(|p| wsl_tmux::pane_state(&p.distro, &p.pane_id, &p.owner).unwrap_or(true));
    sessions.kill(&id);
    let finish = || -> Result<(StoredState, bool), String> {
        if let Some(pane) = pane {
            pane.run_checked().map_err(|e| format!("tmux pane을 닫지 못했어요: {e}"))?;
        }
        std::thread::sleep(std::time::Duration::from_millis(300)); // 대화 기록의 마지막 줄이 디스크에 쓰일 시간
        // 멈춘 뒤의 대화 ID로 기록을 옮긴다. 옮기는 사이 늦게 온 Stop 훅이 ID를 바꿨으면 새 ID로 다시 옮긴다.
        let current = |ws: &workspace::Workspace| ws.store.state().sessions.iter().find(|s| s.id == id).and_then(|s| s.agent_session.clone());
        let mut conversation = current(&*lock(&workspace)?);
        for _ in 0..3 {
            let lost = match &conversation {
                Some(c) => !session_profile::copy_transcript(&from, &to, c)?,
                None => false,
            };
            let mut ws = lock(&workspace)?;
            let now = current(&ws);
            if now != conversation {
                conversation = now;
                continue;
            }
            // 원본 기록이 없으면 이어받을 수 없다: 새 대화로 시작한다(계정과 대화 ID를 한 번에 저장한다).
            ws.store.set_session_account_with(&id, new.as_deref(), conversation.as_deref().filter(|_| lost))?;
            return Ok((ws.store.state().clone(), lost));
        }
        Err("대화 기록을 옮기는 사이 대화가 계속 바뀌었어요. 잠시 뒤 다시 시도해 주세요".into())
    };
    match finish() {
        Ok((state, lost)) => {
            note(if lost { "옮김(새 대화)" } else { "옮김" });
            if lost {
                let _ = app.emit("claude-switch-done", "이어받을 대화 기록을 찾지 못해 새 대화로 시작해요");
            }
            Ok(state)
        }
        Err(e) => {
            note("실패");
            // 멈춘 세션을 원래 계정으로 다시 연다(시작이 이 잠금을 쓰므로 먼저 푼다).
            drop(_starting);
            if !was_running {
                return Err(e);
            }
            let (failed, _) = claude_switch::reopen(&app, std::slice::from_ref(&id));
            let tail = if failed == 0 { "원래 계정으로 다시 열었어요" } else { "세션을 다시 열지 못했어요. 사이드바에서 직접 열어 주세요" };
            Err(format!("계정을 바꾸지 못했어요: {e} ({tail})"))
        }
    }
}

/// 세션의 에이전트를 바꾼다. 도는 프로세스는 멈추고(WSL은 pane도 닫는다) 대화 ID는 지운다. 다시 여는 것은 화면이 한다.
/// 바뀐 것이 없으면 `false`를 돌려주고 아무것도 멈추지 않는다.
#[tauri::command(async)]
fn session_set_agent(
    app: AppHandle,
    id: String,
    agent: agent::Agent,
    custom_command: String,
) -> Result<(StoredState, bool), String> {
    let workspace: Shared<'_> = app.state();
    let sessions: State<'_, Sessions> = app.state();
    let start_lock = start_lock_for(&id);
    let _starting = start_lock.lock().unwrap_or_else(|e| e.into_inner());
    // 잘못된 입력이 도는 세션을 끄지 않게 멈추기 전에 먼저 거른다.
    let command = store::checked_agent_command(agent, &custom_command)?;
    let pane = {
        let ws = lock(&workspace)?;
        let s = ws.store.state().sessions.iter().find(|s| s.id == id).ok_or("세션이 없어요")?;
        if s.agent == agent && s.custom_command == command {
            return Ok((ws.store.state().clone(), false));
        }
        ws.tmux_cleanup(&id)
    };
    sessions.kill(&id);
    if let Some(pane) = pane {
        pane.run_checked().map_err(|e| format!("tmux pane을 닫지 못했어요: {e}"))?;
    }
    let mut ws = lock(&workspace)?;
    let changed = ws.store.set_session_agent(&id, agent, &custom_command)?;
    Ok((ws.store.state().clone(), changed))
}

#[tauri::command(async)]
fn layout_set(workspace: Shared<'_>, tree: Node) -> Result<(), String> {
    lock(&workspace)?.store.set_layout(tree)
}

#[tauri::command(async)]
fn layout_save(workspace: Shared<'_>, name: String, tree: Node) -> Result<StoredState, String> {
    let mut ws = lock(&workspace)?;
    ws.store.save_layout(&name, tree)?;
    Ok(ws.store.state().clone())
}

#[tauri::command(async)]
fn layout_delete(workspace: Shared<'_>, id: String) -> Result<StoredState, String> {
    let mut ws = lock(&workspace)?;
    ws.store.delete_layout(&id)?;
    Ok(ws.store.state().clone())
}

/// 계정 목록(WSL 홈 포함)을 다시 만드는 간격.
const ACCOUNT_REFRESH: std::time::Duration = std::time::Duration::from_secs(60);

/// wsl.exe를 부르는 일이라 잠금 밖에서 만들고 바꿔 끼운다.
fn rebuild_registry(registry: &Mutex<AccountRegistry>, claude_dirs: &account::ClaudeDirs) {
    let fresh = AccountRegistry::new();
    claude_dirs.replace(fresh.claude_dir_list());
    *registry.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = fresh;
}

/// "지금 갱신" 단추가 자동 갱신 카운트다운을 처음부터 다시 세게 하는 신호.
struct UsageTickReset(Arc<std::sync::atomic::AtomicBool>);

/// 계정 목록을 기다리지 않고 다시 만들고, 갱신 시각과 카운트다운을 지금부터로 맞춘다.
/// 프런트는 `usage-tick`을 받아 목록을 다시 읽는다.
#[tauri::command(async)]
fn account_refresh(
    app: AppHandle,
    registry: State<'_, Mutex<AccountRegistry>>,
    claude_dirs: State<'_, account::ClaudeDirs>,
    reset: State<'_, UsageTickReset>,
) {
    rebuild_registry(&registry, &claude_dirs);
    reset.0.store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = app.emit("usage-tick", ());
}

/// 대화 기록을 모두 읽어 몇 초 걸리므로 전용 스레드에서 돌린다(앱을 켤 때 다른 명령을 막지 않는다).
#[tauri::command(async)]
async fn account_list(app: AppHandle, utc_offset_minutes: i64) -> Result<Vec<account::AccountSummary>, String> {
    tauri::async_runtime::spawn_blocking(move || summarize_accounts(&app, utc_offset_minutes))
        .await
        .map_err(|e| e.to_string())
}

fn summarize_accounts(app: &AppHandle, utc_offset_minutes: i64) -> Vec<account::AccountSummary> {
    let registry: State<'_, Mutex<AccountRegistry>> = app.state();
    let claude_dirs: State<'_, account::ClaudeDirs> = app.state();
    let rate_store: State<'_, rates::RateStore> = app.state();
    claude_dirs.wait_scan();
    // 계정 목록은 주기적으로 다시 만든다: WSL이 앱보다 늦게 켜져도, 홈이 늘어도 따라간다.
    let stale = registry
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_stale(ACCOUNT_REFRESH);
    if stale {
        rebuild_registry(&registry, &claude_dirs);
    }
    // 한도는 복사만 하고 바로 잠금을 푼다. 로그 집계는 잠금 밖에서 한다.
    let limits = rate_store
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let profiles = profile_accounts(app);
    let reg = registry
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // 지금 로그인한 계정만 보인다(로그아웃했거나 이메일을 못 읽는 계정은 뺀다).
    let mut all = reg.all_summaries(usage::now_ms(), utc_offset_minutes.clamp(-14 * 60, 14 * 60), &limits, &profiles);
    all.retain(|a| a.email.is_some());
    all
}

/// 세션이 개별 계정(프로필)으로 쓰는 Claude 설정 폴더: (계정 목록 이름, 폴더). 같은 위치·계정은 하나만.
/// 위치의 기본 로그인과 같은 계정이면 프로필을 쓰지 않으므로 빠진다(기본 폴더 쪽에 이미 있다).
fn profile_accounts(app: &AppHandle) -> Vec<(String, std::path::PathBuf)> {
    let workspace: Shared<'_> = app.state();
    let used: Vec<(String, String)> = match lock(&workspace) {
        Ok(ws) => ws
            .store
            .state()
            .sessions
            .iter()
            .filter(|s| s.agent == agent::Agent::Claude)
            .filter_map(|s| Some((s.shell.clone(), s.account.clone()?)))
            .collect(),
        Err(_) => return Vec::new(),
    };
    let mut out: Vec<(String, std::path::PathBuf)> = Vec::new();
    for (shell, account) in used {
        let key = session_profile::effective_key(app, &shell, Some(&account));
        if !rates::is_profile_key(&key) {
            continue;
        }
        let Ok(dir) = session_profile::config_dir_of(app, &shell, Some(&account)) else { continue };
        // 이름의 앞부분이 위치를 정한다(`account::key_for_account`·플랫폼 표시).
        let name = match shell.strip_prefix("wsl:") {
            Some(d) => format!("WSL:{d}/{}", account.to_lowercase()),
            None => format!("Windows/{}", account.to_lowercase()),
        };
        if dir.is_dir() && !out.iter().any(|(n, _)| *n == name) {
            out.push((name, dir));
        }
    }
    out
}

// ─────────────────────── 변경 사항 명령 ───────────────────────

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangedFilePayload {
    rel_path: String,
    status: String,
    session_ids: Vec<String>,
    is_conflict: bool,
    is_dir: bool,
    /// SVN 속성만 바뀌었다.
    prop_only: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangeSummaryPayload {
    kind: String,
    revision: Option<String>,
    branch: Option<String>,
    files: Vec<ChangedFilePayload>,
}

/// 블로킹 `svn`·`git` 실행을 비동기 런타임 작업 스레드가 아니라 전용 블로킹 스레드에서 돌린다
/// (느린 작업 몇 개가 다른 모든 비동기 명령을 막지 않게). 인자는 `move`로 옮겨지므로 호출 전에 복제해 둔다.
macro_rules! blocking {
    ($fut:expr) => {{
        tauri::async_runtime::spawn_blocking(move || tauri::async_runtime::block_on($fut))
            .await
            .map_err(|e| e.to_string())?
    }};
}

#[tauri::command(async)]
async fn get_changes(
    workspace: Shared<'_>,
    file_tracker: State<'_, Arc<FileTracker>>,
    project_path: String,
) -> Result<ChangeSummaryPayload, String> {
    let kind = {
        let ws = lock(&workspace)?;
        let state = ws.store.state();
        // worktree 폴더는 프로젝트 목록에 없고 세션에만 적혀 있다.
        let is_worktree = || state.sessions.iter().any(|s| s.worktree_path.as_deref() == Some(project_path.as_str()));
        match state.projects.iter().find(|p| p.path == project_path) {
            Some(p) => p.kind,
            None if is_worktree() => Kind::Git,
            None => Kind::Folder,
        }
    };

    let pp = project_path.clone();
    let (entries, branch) = match kind {
        Kind::Svn => blocking!(async move {
            let entries = changes::svn_status(&pp).await?;
            let root = std::path::Path::new(&pp);
            Ok::<_, anyhow::Error>((
                entries.into_iter().map(|e| (root.join(&e.rel_path).is_dir(), e.prop_only, e.status, e.rel_path)).collect(),
                None,
            ))
        })
        .map_err(|e| e.to_string())?,
        Kind::Git => blocking!(async move {
            let entries = changes::git_status(&pp).await?;
            // 폴더로 오는 것은 끝에 `/`가 붙은 안쪽 저장소뿐이다.
            let entries = entries.into_iter().map(|e| (e.rel_path.ends_with('/'), false, e.status, e.rel_path)).collect();
            Ok::<_, anyhow::Error>((entries, get_git_branch(&pp)))
        })
        .map_err(|e| e.to_string())?,
        Kind::Folder => (vec![], None),
    };

    let files = entries
        .into_iter()
        .map(|(is_dir, prop_only, status, rel_path)| {
            let session_ids = file_tracker.sessions_for_file(&format!("{project_path}/{rel_path}"));
            ChangedFilePayload { rel_path, status: status.to_string(), is_conflict: session_ids.len() > 1, session_ids, is_dir, prop_only }
        })
        .collect();

    Ok(ChangeSummaryPayload { kind: format!("{kind:?}").to_lowercase(), revision: None, branch, files })
}

/// 바뀌지 않은 것까지 포함한 파일 목록. 화면에서 전체 보기나 숨길 파일 설정을 열 때만 부른다.
#[tauri::command(async)]
async fn list_project_files(project_path: String, is_git: bool) -> Result<changes::FileList, String> {
    blocking!(changes::list_files(&project_path, is_git)).map_err(|e| e.to_string())
}

/// `git`·`svn`이 있는지와 설치 방법.
#[tauri::command(async)]
fn vcs_tool_info(tool: vcs_tool::Tool) -> vcs_tool::ToolInfo {
    vcs_tool::info(tool)
}

/// 사용자가 확인한 뒤에만 부른다. 정해 둔 설치 명령을 새 창에서 돌린다.
#[tauri::command(async)]
fn vcs_tool_install(tool: vcs_tool::Tool) -> Result<(), String> {
    vcs_tool::install(tool)
}

fn get_git_branch(project_path: &str) -> Option<String> {
    changes::command("git")
        .args(["-C", project_path, "branch", "--show-current"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[tauri::command(async)]
async fn get_diff(project_path: String, file_path: String, is_git: bool) -> Result<file_diff::FileDiff, String> {
    if is_git {
        blocking!(changes::git_diff_file(&project_path, &file_path)).map_err(|e| e.to_string())
    } else {
        blocking!(changes::svn_diff_file(&project_path, &file_path)).map_err(|e| e.to_string())
    }
}

#[tauri::command(async)]
async fn svn_commit_cmd(
    project_path: String,
    files: Vec<String>,
    message: String,
) -> Result<String, String> {
    blocking!(changes::svn_commit(&project_path, &files, &message)).map_err(|e| e.to_string())
}

#[tauri::command(async)]
async fn svn_revert_cmd(project_path: String, files: Vec<String>, folders: Vec<String>) -> Result<String, String> {
    blocking!(changes::svn_revert(&project_path, &files, &folders)).map_err(|e| e.to_string())
}

#[tauri::command(async)]
async fn svn_update_cmd(project_path: String) -> Result<String, String> {
    blocking!(changes::svn_update(&project_path)).map_err(|e| e.to_string())
}

#[tauri::command(async)]
async fn git_commit_cmd(
    project_path: String,
    files: Vec<String>,
    message: String,
) -> Result<String, String> {
    blocking!(changes::git_commit(&project_path, &files, &message)).map_err(|e| e.to_string())
}

#[tauri::command(async)]
async fn git_worktree_list_cmd(project_path: String) -> Result<Vec<GitWorktreeInfo>, String> {
    blocking!(changes::git_worktree_list(&project_path)).map_err(|e| e.to_string())
}

#[tauri::command(async)]
async fn git_worktree_add_cmd(
    project_path: String,
    branch: String,
    worktree_path: String,
) -> Result<String, String> {
    blocking!(changes::git_worktree_add(&project_path, &branch, &worktree_path)).map_err(|e| e.to_string())
}

#[tauri::command(async)]
async fn git_worktree_remove_cmd(
    project_path: String,
    worktree_path: String,
) -> Result<String, String> {
    blocking!(changes::git_worktree_remove(&project_path, &worktree_path)).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn get_settings(workspace: Shared<'_>) -> Result<store::Settings, String> {
    let mut ws = lock(&workspace)?;
    let current = ws.store.state().settings.clone();
    if current.line_height_migrated {
        return Ok(current);
    }
    // 옛 저장 파일: 정정한 값을 저장해 두어야 뒤에 사용자가 고른 값과 구별된다.
    let fixed = current.normalized().sanitized();
    // 저장은 쓸 수 있을 때만 된다(읽기 전용 인스턴스·일시적 디스크 오류여도 읽기는 돌려준다).
    let _ = ws.store.set_settings(fixed.clone());
    Ok(fixed)
}

#[tauri::command(async)]
fn save_settings(
    app: AppHandle,
    workspace: Shared<'_>,
    wake: State<'_, std::sync::mpsc::Sender<bool>>,
    states: State<'_, Arc<HookStates>>,
    settings: store::Settings,
) -> Result<(), String> {
    let prevent = settings.prevent_sleep;
    let auto_update = settings.auto_update;
    let turned_off = {
        let mut ws = lock(&workspace)?;
        let was = ws.store.state().settings.auto_update;
        ws.store.set_settings(settings)?;
        was && !auto_update
    };
    if turned_off {
        update::forget(&app);
    }
    // 다음 상태 변화를 기다리지 않고 바로 맞춘다: 끄면 풀고, 켜면 일하는 세션이 있을 때 막는다.
    let _ = wake.send(prevent && any_session_working(&states));
    Ok(())
}

/// 저장된 설정. 읽지 못하면 None(부르는 쪽은 설정이 없던 때의 동작을 유지한다).
fn saved_settings(app: &AppHandle) -> Option<store::Settings> {
    let workspace = app.try_state::<Mutex<Workspace>>()?;
    let ws = workspace.lock().ok()?;
    Some(ws.store.state().settings.clone())
}

/// 컨텍스트 사용률이 기준(%)을 이번에 처음 넘었으면 그 값.
fn context_crossed(old: Option<&Context>, new: Option<&Context>, threshold: u8) -> Option<u64> {
    let threshold = if (1..=100).contains(&threshold) { u64::from(threshold) } else { 80 };
    let pct = |c: &Context| c.used.saturating_mul(100).checked_div(c.size);
    let now = new.and_then(pct)?;
    (now >= threshold && old.and_then(pct).is_none_or(|before| before < threshold)).then_some(now)
}

/// 창이 활성이 아닐 때만 띄운다. `states` 잠금을 쥔 채 부르지 않는다.
fn notify_context(app: &AppHandle, name: &str, old: Option<&Context>, new: Option<&Context>) {
    let Some(s) = saved_settings(app).filter(|s| s.notify_context) else {
        return;
    };
    let Some(pct) = context_crossed(old, new, s.notify_context_threshold) else {
        return;
    };
    let focused = app.get_webview_window("main").and_then(|w| w.is_focused().ok()).unwrap_or(false);
    if !focused {
        use tauri_plugin_notification::NotificationExt;
        let _ = app.notification().builder().title(format!("{name} — 컨텍스트 {pct}%")).show();
    }
}

#[tauri::command]
fn prevent_sleep(tx: State<'_, std::sync::mpsc::Sender<bool>>, enable: bool) {
    let _ = tx.send(enable);
}

#[tauri::command(async)]
fn update_last_running(workspace: Shared<'_>, ids: Vec<String>) -> Result<(), String> {
    if closing() {
        return Ok(());
    }
    lock(&workspace)?.store.update_last_running(ids)
}

#[tauri::command(async)]
fn get_last_running(workspace: Shared<'_>) -> Result<Vec<String>, String> {
    let ws = lock(&workspace)?;
    if ws.store.state().settings.restore_sessions {
        Ok(ws.store.state().last_running.clone())
    } else {
        Ok(Vec::new())
    }
}

// ──────────────────────── 모바일 커맨드 ────────────────────────

#[tauri::command(async)]
fn mobile_start(
    app_handle: AppHandle,
    workspace: Shared<'_>,
) -> Result<mobile::MobileStatus, String> {
    let _ = workspace; // lock 획득 테스트 (오류 조기 반환)
    drop(lock(&workspace)?);
    // 이미 실행 중이면 현재 상태 반환
    if let Ok(srv) = app_handle
        .state::<std::sync::Mutex<Option<mobile::MobileServer>>>()
        .lock()
        && let Some(ref s) = *srv {
        return Ok(s.status.clone());
    }
    let srv = mobile::MobileServer::start(app_handle.clone())?;
    let status = srv.status.clone();
    if let Ok(mut guard) = app_handle
        .state::<std::sync::Mutex<Option<mobile::MobileServer>>>()
        .lock()
    {
        *guard = Some(srv);
    }
    Ok(status)
}

#[tauri::command]
fn mobile_status(app_handle: AppHandle) -> mobile::MobileStatus {
    if let Ok(srv) = app_handle
        .state::<std::sync::Mutex<Option<mobile::MobileServer>>>()
        .lock()
        && let Some(ref s) = *srv {
        return s.status.clone();
    }
    mobile::MobileStatus {
        server_running: false,
        ip: None,
        port: mobile::MOBILE_PORT,
        tls_ok: false,
        hostname: None,
    }
}

#[tauri::command]
fn mobile_qr_info(app_handle: AppHandle) -> Result<mobile::QrInfo, String> {
    let binding = app_handle.state::<std::sync::Mutex<Option<mobile::MobileServer>>>();
    let guard = binding.lock().map_err(|_| "상태 잠금 실패".to_string())?;
    guard
        .as_ref()
        .map(|s| s.qr_info())
        .ok_or_else(|| "모바일 서버가 실행 중이 아니에요".to_string())
}

#[tauri::command(async)]
fn mobile_approve_pairing(
    app_handle: AppHandle,
    workspace: Shared<'_>,
    pair_id: String,
) -> Result<(), String> {
    let binding = app_handle.state::<std::sync::Mutex<Option<mobile::MobileServer>>>();
    let guard = binding.lock().map_err(|_| "상태 잠금 실패".to_string())?;
    let srv = guard
        .as_ref()
        .ok_or_else(|| "모바일 서버가 실행 중이 아니에요".to_string())?;

    let device_name = srv
        .pairing
        .pair_device_name(&pair_id)
        .unwrap_or_else(|| "모바일 기기".to_string());

    // 디스크 저장 전에 토큰만 생성 — 저장 실패 시 phone에 노출 안 함
    let token = srv
        .pairing
        .stage_pair_token(&pair_id)
        .ok_or_else(|| "페어링 세션 없음".to_string())?;

    let token_hash = mobile::hash_token(&token);
    lock(&workspace)?.store.add_mobile_device(
        &device_name,
        &token_hash,
        store::MobilePermission::View,
    )?;

    // 디스크 저장 성공 후에 phone이 조회 가능하도록 커밋
    srv.pairing.commit_pair_token(&pair_id, token);
    Ok(())
}

#[tauri::command(async)]
fn mobile_reject_pairing(app_handle: AppHandle, pair_id: String) -> Result<(), String> {
    let binding = app_handle.state::<std::sync::Mutex<Option<mobile::MobileServer>>>();
    let guard = binding.lock().map_err(|_| "상태 잠금 실패".to_string())?;
    let srv = guard
        .as_ref()
        .ok_or_else(|| "모바일 서버가 실행 중이 아니에요".to_string())?;
    srv.pairing.reject_pair(&pair_id);
    Ok(())
}

#[tauri::command(async)]
fn mobile_revoke_device(workspace: Shared<'_>, device_id: String) -> Result<(), String> {
    lock(&workspace)?.store.revoke_mobile_device(&device_id)
}

#[tauri::command(async)]
fn mobile_set_permission(
    workspace: Shared<'_>,
    device_id: String,
    permission: store::MobilePermission,
) -> Result<(), String> {
    lock(&workspace)?
        .store
        .set_mobile_permission(&device_id, permission)
}

#[tauri::command(async)]
fn mobile_get_devices(workspace: Shared<'_>) -> Result<Vec<store::MobileDevice>, String> {
    Ok(lock(&workspace)?.store.state().mobile_devices.clone())
}

#[tauri::command]
fn mobile_access_log(app_handle: AppHandle) -> Vec<mobile::AccessEntry> {
    if let Ok(guard) = app_handle
        .state::<std::sync::Mutex<Option<mobile::MobileServer>>>()
        .lock()
        && let Some(ref s) = *guard {
        return s.logger.recent(100);
    }
    Vec::new()
}

pub fn run() {
    windows::restrict_dll_search();
    let windows_accounts = AccountRegistry::windows_only();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            // 두 번째 인스턴스가 시작되면 첫 번째 창을 화면에 보이고 포커스한다.
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(update::before_window())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .manage(Sessions::default())
        .manage(Arc::new(HookStates::default()))
        .manage(rates::RateStore::default())
        .manage(Arc::new(FileTracker::default()))
        // WSL 계정은 창을 띄운 뒤에 찾는다(`setup`).
        .manage(windows_accounts.claude_dirs())
        .manage(Mutex::new(windows_accounts))
        .manage(claude_switch::Pending::default())
        .manage(Mutex::new(Option::<mobile::MobileServer>::None))
        .setup(|app| {
            main_window::open(app)?;
            let scan_app = app.handle().clone();
            std::thread::spawn(move || {
                let dirs = scan_app.state::<account::ClaudeDirs>();
                let _done = dirs.first_scan();
                rebuild_registry(&scan_app.state(), &dirs);
            });
            let dir = data_dir(app.handle())?;
            app.manage(wf_cmd::WfDir(dir.clone()));
            app.manage(claude_switch::VaultDir(dir.join("claude-accounts")));
            app.manage(skills::PromptMarker(dir.join("skill-prompt-done")));
            app.manage(Mutex::new(Workspace::open(&dir)));
            // 예약된 계정 전환은 모든 대화가 끝나는 때를 기다려 실행한다.
            let switch_app = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(2));
                // 한 번의 패닉으로 예약 확인이 영영 멈추지 않게 한다.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| claude_switch::tick(&switch_app)));
            });
            // 작업 중인데 출력이 오래 없는 세션을 알린다(`stall.rs`).
            let stall_app = app.handle().clone();
            std::thread::spawn(move || {
                let mut shown = std::collections::HashMap::new();
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(stall::TICK_SECS));
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| stall::tick(&stall_app, &mut shown)));
                }
            });

            // 절전 방지 전용 스레드: SetThreadExecutionState는 호출한 스레드에만 적용돼서
            // 임시 IPC 스레드에서 호출하면 스레드 종료 시 무효화된다.
            let (sleep_tx, sleep_rx) = std::sync::mpsc::channel::<bool>(); // 신호를 버리지 않는다(버리면 절전 방지가 풀리지 않을 수 있다)
            let sleep_app = app.handle().clone();
            std::thread::spawn(move || {
                use windows_sys::Win32::System::Power::{
                    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
                };
                let mut active = false;
                for enable in sleep_rx {
                    let enable = enable && saved_settings(&sleep_app).is_none_or(|s| s.prevent_sleep);
                    if enable == active {
                        continue;
                    }
                    active = enable;
                    unsafe {
                        if enable {
                            SetThreadExecutionState(
                                ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
                            );
                        } else {
                            SetThreadExecutionState(ES_CONTINUOUS);
                        }
                    }
                }
            });
            app.manage(sleep_tx);

            // 훅 수신 서버 시작 및 이벤트 처리.
            // Arc 클론을 클로저에 이동해 HookServer 스레드가 앱 종료 순서와 무관하게
            // 데이터를 안전하게 참조할 수 있도록 한다.
            let hook_app = app.handle().clone();
            let hs_arc = Arc::clone(&*app.state::<Arc<HookStates>>());
            let ft_arc = Arc::clone(&*app.state::<Arc<FileTracker>>());
            let owns_data = app
                .state::<Mutex<Workspace>>()
                .lock()
                .map(|ws| ws.store.owns_lock())
                .unwrap_or(false);
            // 지난 실행의 포트를 먼저 쓴다: 앱을 다시 켜도 살아 있던 claude가 시작할 때 받은 주소로 상태를 보낸다.
            let port_file = dir.join("hook-port");
            let last_port = std::fs::read_to_string(&port_file).ok().and_then(|p| p.trim().parse::<u16>().ok());
            let server = HookServer::start_on(last_port, move |ev: SessionEvent| {
                process_hook_event(&hook_app, &hs_arc, &ft_arc, ev);
            })
            .expect("훅 수신 서버를 시작하지 못했어요");
            if last_port.is_some_and(|last| last != server.port()) {
                eprintln!("지난 훅 포트를 쓸 수 없어 {}번 포트로 열었어요: 그 전에 시작한 claude의 상태는 다시 시작하기 전까지 안 보여요", server.port());
            }
            // 데이터 잠금을 가진 인스턴스만 포트를 기록한다(같은 폴더의 두 번째 인스턴스가 첫 번째의 기록을 덮지 않게).
            if owns_data {
                let _ = std::fs::write(&port_file, server.port().to_string());
            }
            app.manage(server);

            // 에이전트 제어 서버: 데이터 잠금을 가진 인스턴스만 연다. 실패해도 앱은 계속 쓸 수 있다.
            if owns_data {
                let token = control::new_token();
                let api = Arc::new(control::app_api::Control::new(control::host::AppHost::new(
                    app.handle().clone(),
                    dir.clone(),
                )));
                // 위임 회신·다음 지시 대기열: 같은 제어 상태를 화면 명령과 감시 스레드가 함께 쓴다.
                app.manage(Arc::clone(&api));
                control::delegate::start(Arc::clone(&api));
                match control::server::ControlServer::start(token.clone(), api) {
                    Ok(server) => match control::discovery::write(&dir, server.port(), &token) {
                        Ok(()) => {
                            app.manage(server);
                            app.manage(control::DataDir(dir.clone()));
                        }
                        Err(e) => eprintln!("제어 접속 파일을 쓰지 못했어요: {e}"),
                    },
                    Err(e) => eprintln!("에이전트 제어 서버를 시작하지 못했어요: {e}"),
                }
            }

            app.manage(chat::cmd::build(app.handle(), &dir, owns_data));
            update::watch(app.handle().clone());

            // 설정한 주기마다 "usage-tick" 이벤트 발송 (프론트가 account_list를 호출해 갱신).
            // 1초씩 자며 설정을 다시 읽어, 주기를 바꾸면 바로 반영한다.
            let tick_app = app.handle().clone();
            let tick_reset = Arc::new(std::sync::atomic::AtomicBool::new(false));
            app.manage(UsageTickReset(tick_reset.clone()));
            std::thread::spawn(move || {
                let read = || {
                    tick_app
                        .try_state::<Mutex<Workspace>>()
                        .and_then(|ws| ws.lock().ok().map(|ws| ws.store.state().settings.usage_refresh_secs))
                };
                let mut secs = read().unwrap_or(30);
                let mut last = std::time::Instant::now();
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    let now = read().unwrap_or(secs);
                    // 수동 갱신이 방금 신호를 보냈으면 그 시각부터 다시 센다.
                    if tick_reset.swap(false, std::sync::atomic::Ordering::SeqCst) {
                        last = std::time::Instant::now();
                        continue;
                    }
                    if usage_tick_due(&mut secs, now, last.elapsed()) {
                        last = std::time::Instant::now();
                        let _ = tick_app.emit("usage-tick", ());
                    }
                }
            });

            // 시스템 트레이 아이콘
            use tauri::menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem};
            use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
            let menu = MenuBuilder::new(app)
                .item(&MenuItemBuilder::with_id("open", "Lmux 열기").build(app)?)
                .item(&PredefinedMenuItem::separator(app)?)
                .item(&MenuItemBuilder::with_id("quit", "종료").build(app)?)
                .build()?;
            TrayIconBuilder::new()
                .tooltip("Lmux")
                .icon(app.default_window_icon().cloned().unwrap())
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|icon, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = icon.app_handle();
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                })
                .build(app)?;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            agent_options::agent_options,
            wf_cmd::workflow_list,
            wf_cmd::workflow_save,
            wf_cmd::workflow_delete,
            wf_cmd::run_list,
            wf_cmd::run_start,
            wf_cmd::run_remove,
            wf_cmd::run_brief,
            wf_cmd::run_confirm,
            wf_cmd::run_release,
            wf_cmd::vault_get,
            wf_cmd::vault_set_root,
            wf_cmd::vault_list,
            wf_cmd::vault_read,
            wf_cmd::vault_write_note,
            wf_cmd::vault_resolve_link,
            wf_cmd::lessons_list,
            wf_cmd::lessons_active,
            wf_cmd::lesson_approve,
            wf_cmd::lesson_revoke,
            chat::cmd::chat_state,
            chat::cmd::chat_agents,
            chat::cmd::chat_messages,
            chat::cmd::chat_bot_save,
            chat::cmd::chat_bot_delete,
            chat::cmd::chat_room_save,
            chat::cmd::chat_direct,
            chat::cmd::chat_room_delete,
            chat::cmd::chat_read,
            chat::cmd::chat_send,
            chat::cmd::chat_stop,
            chat::cmd::chat_continue,
            chat::cmd::chat_retry,
            chat::cmd::chat_answer,
            chat::cmd::chat_flow_started,
            chat::cmd::chat_confirm,
            app_state,
            shells_list,
            project_detect,
            project_add,
            project_remove,
            session_create,
            project_rename,
            project_set_worktree,
            project_set_hidden,
            session_rename,
            groups_set,
            session_delete,
            session_start,
            session_attach,
            session_detach,
            session_ack,
            session_write,
            session_resize,
            session_kill,
            session_set_account,
            session_set_agent,
            layout_set,
            layout_save,
            layout_delete,
            session_approve,
            account_list,
            account_refresh,
            claude_switch::claude_switch_list,
            claude_switch::claude_switch_register,
            claude_switch::claude_switch_request,
            claude_switch::claude_switch_cancel,
            codex_switch::codex_switch_list,
            codex_switch::codex_switch_register,
            codex_switch::codex_switch_request,
            codex_switch::codex_switch_cancel,
            skills::skill_status,
            skills::skill_install,
            skills::skill_uninstall,
            skills::skill_prompt_pending,
            skills::skill_prompt_done,
            control::host::queue_list,
            control::host::queue_add,
            control::host::queue_remove,
            control::host::wf_send,
            get_changes,
            list_project_files,
            vcs_tool_info,
            vcs_tool_install,
            get_diff,
            svn_commit_cmd,
            svn_revert_cmd,
            svn_update_cmd,
            git_commit_cmd,
            git_worktree_list_cmd,
            git_worktree_add_cmd,
            git_worktree_remove_cmd,
            get_settings,
            save_settings,
            prevent_sleep,
            window_drag::window_drag,
            update_last_running,
            get_last_running,
            update::update_state,
            update::update_check,
            update::update_install,
            update::update_cancel,
            mobile_start,
            mobile_status,
            mobile_qr_info,
            mobile_approve_pairing,
            mobile_reject_pairing,
            mobile_revoke_device,
            mobile_set_permission,
            mobile_get_devices,
            mobile_access_log,
        ])
        .on_window_event(|win, ev| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = ev {
                let minimize = win
                    .app_handle()
                    .state::<Mutex<Workspace>>()
                    .lock()
                    .ok()
                    .map(|ws| ws.store.state().settings.minimize_to_tray)
                    .unwrap_or(true);
                if minimize {
                    api.prevent_close();
                    let _ = win.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                shut_down(app);
            }
        });
}

/// 종료를 시작했는지(`shut_down`). 세션을 끝내면서 생긴 변화를 "마지막에 켜 둔 세션"으로 저장하지 않는다.
static CLOSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn closing() -> bool {
    CLOSING.load(std::sync::atomic::Ordering::SeqCst)
}

/// 앱을 끝내기 전의 정리. 종료와 업데이트 설치가 함께 쓴다.
fn shut_down(app: &AppHandle) {
    CLOSING.store(true, std::sync::atomic::Ordering::SeqCst);
    // 종료하는 동안 들어오는 제어 요청은 거절한다(세션을 새로 만들다 끊기는 일을 막는다).
    if let Some(server) = app.try_state::<control::server::ControlServer>() {
        server.stop_accepting();
    }
    // 낡은 접속 파일이 남아 CLI가 죽은 서버로 접속하지 않게 한다.
    if let Some(dir) = app.try_state::<control::DataDir>() {
        control::discovery::remove(&dir.0);
    }
    if let Some(hub) = app.try_state::<Arc<chat::Hub>>() {
        hub.close();
    }
    app.state::<Sessions>().kill_all();
    if let Ok(mut ws) = app.state::<Mutex<Workspace>>().lock() {
        // 데이터 잠금을 가진 인스턴스만 훅 파일을 정리한다.
        if ws.store.owns_lock() {
            ws.remove_all_hook_settings();
        }
    }
}

/// LMUX_DATA_DIR은 확인 스크립트가 실제 데이터와 분리할 때 쓴다.
fn data_dir(app: &AppHandle) -> tauri::Result<std::path::PathBuf> {
    match std::env::var_os("LMUX_DATA_DIR") {
        Some(dir) => Ok(dir.into()),
        None => app.path().app_data_dir(),
    }
}

/// 앱을 끄면 하던 일이 끊기는 상태인지. 승인을 기다리는 세션도 일하는 중이다.
fn interrupts(live: Option<&Live>) -> bool {
    matches!(live, Some(Live::Working | Live::Waiting { .. }))
}

/// 일하는 세션이나 답하는 봇이 있는지.
fn agents_busy(app: &AppHandle) -> bool {
    // 일하다 셸이 꺼진 세션은 마지막 상태가 남아 있어 실행 중인 것만 본다.
    let sessions = app.state::<Sessions>();
    let states = app.state::<Arc<HookStates>>();
    let working: Vec<String> = {
        let states = states.states.lock().unwrap();
        states.iter().filter(|(_, e)| interrupts(e.live.as_ref())).map(|(id, _)| id.clone()).collect()
    };
    working.iter().any(|id| sessions.running(id).is_some())
        || app
            .try_state::<Arc<chat::Hub>>()
            .is_some_and(|hub| hub.busy(chat::BotAgent::Claude) || hub.busy(chat::BotAgent::Codex))
}

#[cfg(test)]
mod interrupts_tests {
    use super::*;

    #[test]
    fn working_and_waiting_sessions_would_be_interrupted() {
        assert!(interrupts(Some(&Live::Working)));
        assert!(interrupts(Some(&Live::Waiting { request: "r".into() })));
        assert!(!interrupts(Some(&Live::Done)));
        assert!(!interrupts(None));
    }
}

fn any_session_working(states: &HookStates) -> bool {
    states
        .states
        .lock()
        .unwrap()
        .values()
        .any(|e| matches!(e.live, Some(Live::Working)))
}

/// `claude`가 (다시) 시작됐다. 그 시점의 로그인을 이 세션의 시작 로그인으로 삼고(`rates::record`),
/// 이전 프로세스의 상태·컨텍스트는 지운다.
/// 지금 로그인한 Claude 이메일. 못 읽으면 계정 폴더 목록을 다시 만들어 본다.
fn login_email_now(app: &AppHandle, account: &str) -> Option<String> {
    app.state::<account::ClaudeDirs>()
        .email_or_refresh(account, account::scan_claude_dirs)
}

fn handle_start(app: &AppHandle, states: &HookStates, ev: &SessionEvent) {
    if !events::is_process_start(&ev.body) {
        return;
    }
    let run = states.states.lock().unwrap().get(&ev.session).map(|e| e.run);
    let account = states.states.lock().unwrap().get(&ev.session).map(|e| e.account.clone());
    // 아직 등록 전이면 기록의 셸에서 계정을 구한다.
    if account.is_none() {
        app.state::<account::ClaudeDirs>().wait_scan();
    }
    let account = account.or_else(|| {
        let workspace: Shared<'_> = app.state();
        let ws = lock(&workspace).ok()?;
        let session = ws.store.state().sessions.iter().find(|s| s.id == ev.session)?;
        Some(session_profile::effective_key(app, &session.shell, session.account.as_deref()))
    });
    let Some(account) = account else { return };
    let email = login_email_now(app, &account);
    // 실행 번호 확인과 갱신은 같은 잠금 안에서 한다. 이메일을 읽는 동안 다시 시작됐으면 이전 실행의 이벤트다.
    let payload = {
        let mut guard = states.states.lock().unwrap();
        if run.is_some() && guard.get(&ev.session).map(|e| e.run) != run {
            return;
        }
        states.started.lock().unwrap().insert(ev.session.clone(), email.clone());
        guard.get_mut(&ev.session).map(|entry| {
            entry.email = email;
            entry.live = None;
            entry.context = None;
            SessionStatePayload { id: ev.session.clone(), run: entry.run, live: None, context: None }
        })
    };
    if let Some(payload) = payload {
        let _ = app.emit("session-state", payload);
        // 작업 중 표시를 지웠으므로 절전 방지도 다시 판단한다.
        if !any_session_working(states) {
            let _ = app.state::<std::sync::mpsc::Sender<bool>>().send(false);
        }
    }
}
/// statusLine 값(컨텍스트 사용량, 구독 한도)을 반영하고 화면에 알린다.
fn handle_status(app: &AppHandle, states: &HookStates, ev: &SessionEvent) {
    let Some(status) = events::parse_status(&ev.body) else {
        return;
    };
    let mut guard = states.states.lock().unwrap();
    let Some(entry) = guard.get_mut(&ev.session) else {
        return; // 등록되지 않은 세션의 늦은 이벤트 무시
    };
    let old_context = entry.context.clone();
    if status.context.is_some() {
        entry.context = status.context.clone();
    }
    let (account, started) = (entry.account.clone(), entry.email.clone());
    let payload = SessionStatePayload {
        id: ev.session.clone(),
        run: entry.run,
        live: entry.live.clone().map(LivePayload::from),
        context: entry.context.clone().map(ContextPayload::from),
    };
    let (name, new_context) = (entry.name.clone(), entry.context.clone());
    drop(guard);
    notify_context(app, &name, old_context.as_ref(), new_context.as_ref());

    if status.five_hour.is_some() || status.seven_day.is_some() {
        let email = app.state::<account::ClaudeDirs>().email(&account);
        let store = app.state::<rates::RateStore>();
        let mut map = store
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        rates::record(&mut map, &account, started.as_deref(), email.as_deref(), &status, usage::now_ms());
        drop(map);
        let _ = app.emit("rate-limits", ());
    }
    let _ = app.emit("session-state", payload);
}

/// 훅 이벤트를 받아 세션 상태를 갱신하고 Tauri 이벤트를 발행한다.
fn process_hook_event(
    app: &AppHandle,
    states: &HookStates,
    file_tracker: &FileTracker,
    ev: SessionEvent,
) {
    use tauri_plugin_notification::NotificationExt;

    if ev.hook == hooks::STATUS_EVENT {
        handle_status(app, states, &ev);
        return;
    }
    if ev.hook == hooks::START_EVENT {
        handle_start(app, states, &ev);
        return;
    }
    let hook = match events::parse(&ev.hook, &ev.body) {
        Ok(h) => h,
        Err(_) => return,
    };
    if ev.hook == "SessionEnd" {
        // Claude가 끝났다. 이제 셸만 남았을 수 있으니 "막 떠서 입력을 기다림"으로 보지 않는다(`control::host` hook).
        // 상태를 비우기 전에, 아직 등록되지 않은 세션이라도 먼저 지운다(그 사이 쉬는 중으로 보이지 않게).
        states.started.lock().unwrap().remove(&ev.session);
    }

    if ev.hook == hooks::INTERRUPT_EVENT {
        // 상태가 쉬는 중으로 바뀌기 전에 알린다(그 틈에 대기열의 다음 지시가 나가지 않게).
        control::host::note_interrupt(app, &ev.session);
    }

    // 응답이 끝난 때(Stop)의 ID를 저장해 재시작 때 이어받는다. Claude는 첫 응답이 끝나야 대화 기록
    // 파일을 만들므로, 지시를 보낸 직후에 저장하면 그 전에 앱을 닫았을 때 --resume이 실패한다.
    if ev.hook == "Stop"
        && let Some(conversation) = events::conversation_id(&ev.body)
    {
        let workspace: Shared<'_> = app.state();
        if let Ok(mut ws) = lock(&workspace)
            && ws.store.owns_lock()
        {
            let _ = ws.store.set_agent_session(&ev.session, &conversation);
        }
    }

    // PostToolUse: 파일 경로 추출·추적, 충돌 감지
    if ev.hook == "PostToolUse" {
        let paths = events::extract_files("PostToolUse", &ev.body);
        for path in &paths {
            file_tracker.track(&ev.session, path);
        }
        if !paths.is_empty()
            && let Some(project_path) = file_tracker.project_path(&ev.session)
        {
            let conflicts = file_tracker.conflicts(&ev.session, &project_path);
            if !conflicts.is_empty() {
                let _ = app.emit(
                    "conflict-detected",
                    ConflictDetected {
                        session_id: ev.session.clone(),
                        files: conflicts,
                    },
                );
            }
        }
    }

    // 설정은 `states` 잠금을 잡기 전에 읽는다(작업 공간 잠금과 겹치지 않게).
    let settings = saved_settings(app);
    let mut guard = states.states.lock().unwrap();
    let Some(entry) = guard.get_mut(&ev.session) else {
        return; // 등록되지 않은 세션의 늦은 이벤트 무시
    };

    // 이전 live 상태를 가져와 전이 계산
    let prev = entry.live.clone();
    let next_live = events::next(prev.clone(), hook.clone());
    // 사람이 직접 중단한 것은 완료 알림을 띄우지 않는다.
    let notify = ev.hook != hooks::INTERRUPT_EVENT && notifications::should_notify(prev.as_ref(), next_live.as_ref());
    // 설정에서 끈 상황은 알리지 않는다. 설정을 못 읽으면 알린다.
    let notify = notify
        && settings.as_ref().is_none_or(|s| match next_live {
            Some(Live::Waiting { .. }) => s.notify_waiting,
            Some(Live::Done) => s.notify_done,
            _ => true,
        });
    let notify_title = next_live
        .as_ref()
        .map(|l| notifications::notification_title(&entry.name, l));
    entry.live = next_live;

    // 절전 방지: Working 전이 시 활성화, 모든 세션이 Done일 때 해제
    let now_working = matches!(entry.live, Some(Live::Working));
    drop(guard);
    // 위임 감시의 작업 시작 판정: 상태를 바꾼 뒤에 표식을 늘린다(감시는 표식 → 상태 순으로 읽는다).
    control::host::note_hook(app, &ev.session, &ev.hook);
    if now_working {
        let _ = app
            .state::<std::sync::mpsc::Sender<bool>>()
            .send(true);
    } else if !any_session_working(states) {
        let _ = app
            .state::<std::sync::mpsc::Sender<bool>>()
            .send(false);
    }

    // 컨텍스트는 Stop 이벤트에서 transcript를 읽어 갱신 (추후 구현; 현재는 유지)
    let guard = states.states.lock().unwrap();
    let Some(entry) = guard.get(&ev.session) else {
        return;
    };
    let payload = SessionStatePayload {
        id: ev.session.clone(),
        run: entry.run,
        live: entry.live.clone().map(LivePayload::from),
        context: entry.context.clone().map(ContextPayload::from),
    };
    drop(guard);

    let _ = app.emit("session-state", payload);

    // 세션 종료 시 파일 추적 정보 삭제
    if matches!(hook, events::Hook::End) {
        file_tracker.clear(&ev.session);
        file_tracker.unregister_session(&ev.session);
    }

    // 창이 활성이 아닐 때만 알림 발송
    if notify && let Some(title) = notify_title {
        let is_focused = app
            .get_webview_window("main")
            .and_then(|w| w.is_focused().ok())
            .unwrap_or(false);
        if !is_focused {
            let _ = app.notification().builder().title(&title).show();
        }
    }
}

#[cfg(test)]
mod context_notify_tests {
    use super::*;

    #[test]
    fn notifies_only_when_the_threshold_is_first_crossed() {
        let at = |used| Context { used, size: 100, estimated: false };
        assert_eq!(context_crossed(Some(&at(79)), Some(&at(80)), 80), Some(80));
        assert_eq!(context_crossed(Some(&at(80)), Some(&at(90)), 80), None);
        assert_eq!(context_crossed(None, Some(&at(70)), 80), None);
        assert_eq!(context_crossed(None, Some(&at(85)), 0), Some(85)); // 이상한 기준은 80
    }
}

#[cfg(test)]
mod codex_live_tests {
    use super::*;
    use control::state::AgentState::{Idle, Unknown, Waiting, Working};

    #[test]
    fn an_idle_codex_with_a_conversation_shows_done_even_if_work_was_never_seen() {
        // 앱을 다시 켜면 이미 끝난 대화에 붙는다: Working을 본 적이 없어도 완료로 보여야 "실행 중"에 머물지 않는다.
        assert_eq!(codex_next_live(Idle, &None, true), Some(Live::Done));
        // 한 번도 쓰지 않은 새 세션은 표시가 없다.
        assert_eq!(codex_next_live(Idle, &None, false), None);
        // 일하다 멈춘 세션은 대화 ID가 아직 없어도 완료.
        assert_eq!(codex_next_live(Idle, &Some(Live::Working), false), Some(Live::Done));
    }

    #[test]
    fn working_waiting_and_unknown_screens_keep_their_meaning() {
        assert_eq!(codex_next_live(Working, &None, true), Some(Live::Working));
        assert_eq!(codex_next_live(Waiting, &Some(Live::Working), false), Some(Live::Waiting { request: String::new() }));
        assert_eq!(codex_next_live(Unknown, &Some(Live::Done), true), Some(Live::Done));
        assert_eq!(codex_next_live(Unknown, &None, true), None);
    }
}

#[cfg(test)]
mod command_permission_tests {
    /// 핸들러에 있는 명령은 build.rs 목록과 capabilities에도 있어야 화면에서 부를 수 있다.
    /// 빠지면 빌드는 되지만 실행 중에 "not allowed by ACL"로 막힌다.
    #[test]
    fn every_command_is_declared_and_allowed() {
        let lib = include_str!("lib.rs");
        let list = lib.split_once("generate_handler![").unwrap().1;
        let list = list.split_once("])").unwrap().0;
        let commands: Vec<&str> = list
            .lines()
            .map(|line| line.split("//").next().unwrap())
            .flat_map(|line| line.split(','))
            .filter_map(|item| item.trim().rsplit("::").next())
            .filter(|name| !name.is_empty())
            .collect();
        assert!(commands.len() > 30, "{commands:?}");
        let build = include_str!("../build.rs");
        let allowed = include_str!("../capabilities/default.json");
        let missing: Vec<&str> = commands
            .into_iter()
            .filter(|name| {
                !build.contains(&format!("\"{name}\""))
                    || !allowed.contains(&format!("\"allow-{}\"", name.replace('_', "-")))
            })
            .collect();
        assert!(missing.is_empty(), "권한이 빠진 명령: {missing:?}");
    }

    /// 트레이 아이콘은 setup의 TrayIconBuilder 하나만 만든다.
    /// 설정 파일에도 trayIcon을 두면 아이콘이 2개 뜬다(2026-11-30 실제로 발생).
    #[test]
    fn tray_icon_is_created_only_in_code() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert!(conf["app"]["trayIcon"].is_null(), "tauri.conf.json에 trayIcon이 있으면 트레이 아이콘이 둘이 된다");
        assert_eq!(include_str!("lib.rs").matches(concat!("TrayIconBuilder", "::new()")).count(), 1);
    }
}
