//! Claude 계정 전환의 실행: 요청을 받아 두고, 그 범위(Windows 또는 WSL 배포판)의 모든 Claude 대화가 끝나면
//! 세션을 멈추고 로그인을 바꾼 뒤 같은 대화로 다시 연다(`claude --resume`).
use crate::acct_switch::{self, Idle, Vault};
use crate::{HookStates, Shared, lock, rates, session::Sessions};
use crate::{account::ClaudeDirs, agent::Agent, events::Live};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Emitter, Manager, State};

fn g<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 예약(범위 키 `rates::key_for_shell` → 이메일)과 실행 상태.
#[derive(Default)]
pub struct Pending {
    plans: Mutex<HashMap<String, String>>,
    /// 지금 전환을 실행 중인 범위(이때는 취소할 수 없다).
    running: Mutex<HashSet<String>>,
    /// 세션을 멈추고 로그인을 바꾸는 사이의 범위(이 사이에는 그 범위의 Claude 세션을 시작하지 않는다).
    swapping: Mutex<HashSet<String>>,
}

impl Pending {
    pub fn is_swapping(&self, scope: &str) -> bool {
        g(&self.swapping).contains(scope)
    }
}

/// 집합에 키를 넣어 두고 벗어날 때(패닉 포함) 반드시 뺀다.
struct Flag<'a>(&'a Mutex<HashSet<String>>, String);

impl<'a> Flag<'a> {
    fn set(set: &'a Mutex<HashSet<String>>, key: &str) -> Self {
        g(set).insert(key.to_string());
        Self(set, key.to_string())
    }

    /// 이미 들어 있으면 None(확인과 넣기가 한 잠금 안이라 두 곳이 동시에 통과하지 못한다).
    fn try_set(set: &'a Mutex<HashSet<String>>, key: &str) -> Option<Self> {
        g(set).insert(key.to_string()).then(|| Self(set, key.to_string()))
    }
}

impl Drop for Flag<'_> {
    fn drop(&mut self) {
        g(self.0).remove(&self.1);
    }
}

pub struct VaultDir(pub std::path::PathBuf);

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchInfo {
    scope: String,
    current: Option<String>,
    saved: Vec<String>,
    pending: Option<String>,
    /// 이 범위에서 돌고 있는 Claude 세션 수(전환하면 다시 열리는 세션).
    sessions: usize,
    /// 지금 계정을 바꾸는 중(세션을 닫고 다시 여는 동안).
    switching: bool,
    /// 예약 대기 중 아직 끝나지 않은(끝남·새로 시작이 아닌) 세션 수.
    waiting: usize,
}

fn vault(dir: &VaultDir) -> Vault {
    Vault(dir.0.clone())
}

/// 범위의 Claude 세션 ID(돌고 있지 않은 것도 포함).
fn scope_sessions(app: &AppHandle, scope: &str) -> Vec<String> {
    let workspace: Shared<'_> = app.state();
    let current = app.state::<ClaudeDirs>().email(scope);
    match lock(&workspace) {
        Ok(ws) => ws
            .store
            .state()
            .sessions
            .iter()
            .filter(|s| s.agent == Agent::Claude && rates::key_for_shell(&s.shell) == scope)
            // 개별 계정(프로필)으로 도는 세션은 기본 로그인과 무관하다: 현재 로그인과 같은 계정이거나 지정이 없는 세션만 센다.
            .filter(|s| s.account.as_deref().is_none_or(|a| current.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(a))))
            .map(|s| s.id.clone())
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// 출력이 이만큼(ms) 멈춰 있으면 훅 신호가 없어도 쉬는 중으로 본다(일하는 Claude는 진행 표시를 계속 그린다).
const QUIET_MS: u64 = 10_000;

/// 훅 상태로 판단하되, 훅 신호가 없는 세션(앱을 다시 켜기 전에 시작돼 `SessionStart`를 못 받은 것 등)은 출력이 오래 멈춰 있으면 쉬는 중으로 본다.
fn classify(live: Option<Option<Live>>, started: bool, quiet_ms: Option<u64>) -> Idle {
    match live {
        Some(Some(Live::Done)) => Idle::Done,
        Some(Some(_)) => Idle::Busy,
        Some(None) if started => Idle::Fresh,
        _ if quiet_ms.is_some_and(|q| q >= QUIET_MS) => Idle::Fresh,
        _ => Idle::Unknown,
    }
}

/// 범위의 Claude 세션 중 지금 돌고 있는 것: (세션 ID, 상태).
fn targets(app: &AppHandle, scope: &str) -> Vec<(String, Idle)> {
    let sessions: State<'_, Sessions> = app.state();
    let hooks: State<'_, Arc<HookStates>> = app.state();
    scope_sessions(app, scope)
        .into_iter()
        .filter(|id| sessions.running(id).is_some())
        .map(|id| {
            let live = g(&hooks.states).get(&id).map(|e| e.live.clone());
            let started = g(&hooks.started).contains_key(&id);
            let quiet = sessions.activity(&id).ok().map(|a| a.idle_ms);
            (id.clone(), classify(live, started, quiet))
        })
        .collect()
}

#[tauri::command(async)]
pub fn claude_switch_list(
    app: AppHandle,
    dirs: State<'_, ClaudeDirs>,
    vault_dir: State<'_, VaultDir>,
    pending: State<'_, Pending>,
) -> Vec<SwitchInfo> {
    let plans = g(&pending.plans).clone();
    dirs.keys()
        .into_iter()
        .map(|scope| {
            let now = targets(&app, &scope);
            SwitchInfo {
                current: dirs.email(&scope),
                saved: vault(&vault_dir).list(&scope),
                pending: plans.get(&scope).cloned(),
                sessions: now.len(),
                switching: g(&pending.running).contains(&scope),
                waiting: now.iter().filter(|(_, s)| !matches!(s, Idle::Done | Idle::Fresh)).count(),
                scope,
            }
        })
        .collect()
}

/// 지금 로그인한 계정을 이 PC에 보관한다.
#[tauri::command(async)]
pub fn claude_switch_register(
    app: AppHandle,
    scope: String,
    dirs: State<'_, ClaudeDirs>,
    vault_dir: State<'_, VaultDir>,
) -> Result<String, String> {
    let dir = dirs.dir(&scope).ok_or("이 위치의 Claude 설정 폴더를 하나로 정할 수 없어요")?;
    // Lmux 밖에서 같은 계정으로 기본 폴더에 직접 로그인했고 그 계정의 개별 세션이 닫혀 있으면, 남은 프로필의 소유를 정리한 뒤 등록한다
    // (정리하지 않으면 보관 항목이 영원히 "프로필이 쥠"으로 남아 등록·전환이 모두 막힌다). 개별 세션이 돌고 있으면 거절된다.
    if let Some(email) = dirs.email(&scope) {
        crate::session_profile::release(&app, &scope, &email.to_lowercase())?;
    }
    let email = vault(&vault_dir).register_current(&scope, &dir)?;
    let _ = app.emit("claude-switch-changed", ());
    Ok(email)
}

/// 전환을 예약한다. 모든 대화가 끝나면 자동으로 바뀐다.
#[tauri::command(async)]
pub fn claude_switch_request(
    app: AppHandle,
    scope: String,
    email: String,
    now: Option<bool>,
    dirs: State<'_, ClaudeDirs>,
    vault_dir: State<'_, VaultDir>,
    pending: State<'_, Pending>,
) -> Result<(), String> {
    if !dirs.keys().contains(&scope) {
        return Err("알 수 없는 위치예요".into());
    }
    let email = email.to_lowercase();
    if dirs.email(&scope).is_some_and(|c| c.to_lowercase() == email) {
        return Err("이미 그 계정으로 로그인돼 있어요".into());
    }
    if !vault(&vault_dir).list(&scope).contains(&email) {
        return Err("보관된 계정이 아니에요".into());
    }
    if g(&pending.running).contains(&scope) {
        return Err("지금 계정을 바꾸는 중이에요".into());
    }
    // 그 계정을 개별 세션이 쓰는 중이면 미리 알린다(실제 전환 때는 `release`가 다시 확인한다).
    if vault(&vault_dir).holder(&scope, &email) == Some(acct_switch::Holder::Profile)
        && crate::session_profile::running_profile_sessions(&app, &scope, &email) > 0
    {
        return Err(acct_switch::IN_USE.into());
    }
    if now == Some(true) {
        // 기다리지 않고 지금 바꾼다. 이 범위의 Claude는(숨김 포함) 상태와 관계없이 멈췄다가 같은 대화로 다시 열린다.
        let Some(running) = Flag::try_set(&pending.running, &scope) else {
            return Err("지금 계정을 바꾸는 중이에요".into());
        };
        g(&pending.plans).remove(&scope);
        let _ = app.emit("claude-switch-changed", ());
        let message = run(&app, &scope, &email, true);
        drop(running);
        let _ = app.emit("claude-switch-changed", ());
        if let Some(m) = message {
            notify(&app, m);
        }
        return Ok(());
    }
    g(&pending.plans).insert(scope, email);
    let _ = app.emit("claude-switch-changed", ());
    Ok(())
}

#[tauri::command(async)]
pub fn claude_switch_cancel(app: AppHandle, scope: String, pending: State<'_, Pending>) -> Result<(), String> {
    if g(&pending.running).contains(&scope) {
        return Err("이미 계정을 바꾸는 중이라 취소할 수 없어요".into());
    }
    g(&pending.plans).remove(&scope);
    let _ = app.emit("claude-switch-changed", ());
    Ok(())
}

fn notify(app: &AppHandle, message: String) {
    let _ = app.emit("claude-switch-done", message);
    let _ = app.emit("claude-switch-changed", ());
}

/// 이 프로세스와 그 자손의 번호(Windows). `Sessions::kill`은 세션을 목록에서 먼저 지워 `running()`으로는 끝났는지 알 수 없으므로,
/// 멈추기 **전에** 잡아 두고 멈춘 뒤 `any_alive`로 실제로 사라졌는지 본다.
#[cfg(windows)]
fn process_tree(root: u32) -> Vec<u32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let mut children: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    // SAFETY: 프로세스 목록 스냅샷을 읽고 바로 닫는다.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap as isize == -1 {
            return vec![root];
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            children.entry(e.th32ParentProcessID).or_default().push(e.th32ProcessID);
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    let mut all = vec![root];
    let mut at = 0;
    while at < all.len() && all.len() < 512 {
        if let Some(kids) = children.get(&all[at]) {
            for &k in kids {
                if !all.contains(&k) {
                    all.push(k);
                }
            }
        }
        at += 1;
    }
    all
}

/// 이 중 아직 도는 프로세스가 있는가(Windows). 열 수 없는 번호는 이미 없는 것으로 본다.
#[cfg(windows)]
fn any_alive(pids: &[u32]) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    const STILL_ACTIVE: u32 = 259;
    pids.iter().any(|&pid| {
        // SAFETY: 읽기 전용 핸들로 종료 코드만 읽고 닫는다.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code);
            CloseHandle(h);
            ok != 0 && code == STILL_ACTIVE
        }
    })
}

#[cfg(not(windows))]
fn process_tree(root: u32) -> Vec<u32> {
    vec![root]
}

#[cfg(not(windows))]
fn any_alive(_pids: &[u32]) -> bool {
    false
}

/// 예약된 전환 중 실행할 수 있는 것을 실행한다(주기적으로 부른다).
pub fn tick(app: &AppHandle) {
    let pending: State<'_, Pending> = app.state();
    let plans: Vec<(String, String)> = g(&pending.plans).iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (scope, email) in plans {
        if g(&pending.running).contains(&scope) {
            continue;
        }
        // 예약 중에 직접 그 계정으로 로그인했으면 세션을 건드리지 않고 예약만 지운다.
        let dirs: State<'_, ClaudeDirs> = app.state();
        if dirs.email(&scope).is_some_and(|c| c.to_lowercase() == email) {
            let mut plans = g(&pending.plans);
            let removed = plans.get(&scope) == Some(&email) && plans.remove(&scope).is_some();
            drop(plans);
            if removed {
                notify(app, format!("{email} 계정으로 이미 로그인돼 있어 예약을 지웠어요"));
            }
            continue;
        }
        let states: Vec<Idle> = targets(app, &scope).iter().map(|(_, s)| *s).collect();
        if !acct_switch::all_idle(&states) {
            continue;
        }
        // 실행 표시를 먼저 하고 예약이 그대로인지 다시 본다(그 사이 취소·변경됐으면 하지 않는다).
        let Some(_running) = Flag::try_set(&pending.running, &scope) else { continue };
        if g(&pending.plans).get(&scope) != Some(&email) {
            continue;
        }
        let _ = app.emit("claude-switch-changed", ());
        let done = run(app, &scope, &email, false);
        if done.is_some() {
            let mut plans = g(&pending.plans);
            if plans.get(&scope) == Some(&email) {
                plans.remove(&scope);
            }
        }
        drop(_running);
        if let Some(message) = done {
            notify(app, message);
        }
    }
}

/// 대화가 모두 끝난 범위에서 전환을 실행하고 결과 문구를 돌려준다. 아직 끝나지 않았으면 None(예약은 그대로).
fn run(app: &AppHandle, scope: &str, email: &str, force: bool) -> Option<String> {
    let dirs: State<'_, ClaudeDirs> = app.state();
    let vault_dir: State<'_, VaultDir> = app.state();
    let sessions: State<'_, Sessions> = app.state();
    let workspace: Shared<'_> = app.state();
    let pending: State<'_, Pending> = app.state();
    let Some(dir) = dirs.dir(scope) else { return Some("Claude 설정 폴더를 찾지 못해 계정을 바꾸지 못했어요".into()) };
    // 목록을 잡기 전에 그 범위의 Claude 세션 시작을 막는다(잡은 뒤에 막으면 그 사이 시작된 세션이 빠진다).
    let swap_flag = Flag::set(&pending.swapping, scope);
    // 이 계정의 로그인이 개별 세션(프로필)에 있으면 보관함으로 되돌린다. 그 세션이 돌고 있으면 아무것도 멈추지 않고 알린다.
    if let Err(e) = crate::session_profile::release(app, scope, email) {
        return Some(format!("계정을 바꾸지 못했어요: {e}"));
    }
    // 멈추기 직전에 한 번 더 확인하고, 그때의 목록을 대상으로 삼는다.
    let now = targets(app, scope);
    if !force && !acct_switch::all_idle(&now.iter().map(|(_, s)| *s).collect::<Vec<_>>()) {
        return None;
    }
    let ids: Vec<String> = now.into_iter().map(|(id, _)| id).collect();
    // 1) 멈춘다. WSL은 tmux pane을 먼저 지워야 옛 Claude가 남지 않는다. 중계가 끊겨 돌고 있지 않은 세션의 pane도 지운다.
    // 멈추지 못한 것이 하나라도 있으면 로그인 파일을 바꾸지 않는다(살아 있는 Claude가 옛 값으로 되돌릴 수 있다).
    let mut stop_error: Option<String> = None;
    let mut pids: Vec<u32> = Vec::new();
    for id in scope_sessions(app, scope) {
        if let Some(pid) = sessions.running(&id).and_then(|r| sessions.pid(&id, r)) {
            pids.extend(process_tree(pid)); // 멈추기 전에 잡는다(멈춘 뒤에는 자손을 찾을 수 없다)
        }
        let pane = lock(&workspace).ok().and_then(|ws| ws.tmux_cleanup(&id));
        sessions.kill(&id);
        if let Some(pane) = pane
            && let Err(e) = pane.run_checked()
        {
            stop_error.get_or_insert(format!("tmux pane을 닫지 못했어요: {e}"));
        }
    }
    // 프로세스가 실제로 사라졌는지 확인한다(최대 5초). `running()`은 kill이 세션을 목록에서 지워 항상 None이라 쓸 수 없다.
    for _ in 0..50 {
        if !any_alive(&pids) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if stop_error.is_none() && any_alive(&pids) {
        stop_error = Some("세션 프로세스가 아직 남아 있어요".into());
    }
    // 파일 핸들이 풀릴 시간을 더 준다.
    std::thread::sleep(std::time::Duration::from_millis(300));
    // 2) 로그인을 바꾼다(모든 대상이 멈춘 뒤에만).
    let swapped = match stop_error {
        Some(e) => Err(format!("{e}. 안전하게 하려고 계정은 바꾸지 않았어요")),
        None => vault(&vault_dir).switch_to(scope, &dir, email),
    };
    drop(swap_flag);
    // 3) 같은 대화로 다시 연다. 대화 기록이 없으면 이어받을 수 없으니 새 대화로 시작한다.
    let convs: Vec<(String, Option<String>)> = {
        let ws = lock(&workspace).ok();
        ids.iter()
            .map(|id| {
                let conv = ws.as_ref().and_then(|ws| ws.store.state().sessions.iter().find(|s| &s.id == id).and_then(|s| s.agent_session.clone()));
                (id.clone(), conv)
            })
            .collect()
    };
    // 기록 확인은 작업 공간 잠금 밖에서 한다(WSL 경로는 느릴 수 있다).
    let (mut fresh, mut lost, mut failed, mut stale) = (0, 0, 0, 0);
    let mut first_error: Option<String> = None;
    for (id, conv) in convs {
        match conv {
            None => fresh += 1,
            Some(c) if !acct_switch::transcript_exists(&dir, &c) => {
                // ID를 실제로 지웠을 때만 새 대화로 센다(못 지웠으면 이전 ID로 다시 열린다).
                if let Ok(mut ws) = lock(&workspace)
                    && ws.store.owns_lock()
                    && ws.store.clear_agent_session(&id).is_ok()
                {
                    lost += 1;
                } else {
                    stale += 1;
                }
            }
            Some(_) => {}
        }
        match crate::start_session(app, &id, 80, 24) {
            Ok(started) => {
                let _ = app.emit("session-spawned", serde_json::json!({"id": id, "run": started.run, "os_build": started.os_build}));
            }
            Err(e) => {
                failed += 1;
                first_error.get_or_insert(e);
            }
        }
    }
    let _ = app.emit("state-changed", ());
    let n = ids.len();
    Some(match swapped {
        Ok(()) => {
            let mut notes = Vec::new();
            if fresh + lost > 0 {
                notes.push(format!("이어받을 대화가 없는 {}개는 새 대화로 열렸어요", fresh + lost));
            }
            if stale > 0 {
                notes.push(format!("{stale}개는 대화 기록이 없는데 지우지 못해 이어받기에 실패할 수 있어요"));
            }
            if failed > 0 {
                let why = first_error.as_deref().map(|e| format!(": {e}")).unwrap_or_default();
                notes.push(format!("{failed}개는 다시 열지 못했어요(사이드바에서 직접 열어 주세요){why}"));
            }
            let tail = if notes.is_empty() { String::new() } else { format!(" ({})", notes.join(", ")) };
            format!("{email} 계정으로 전환했어요. 세션 {n}개 중 {}개를 다시 열었어요{tail}", n - failed)
        }
        Err(e) => format!("계정을 바꾸지 못했어요(원래 계정 그대로 {}개를 다시 열었어요): {e}", n - failed),
    })
}

#[cfg(all(test, windows))]
mod process_tests {
    use super::*;

    #[test]
    fn a_stopped_process_tree_is_seen_as_gone_and_a_running_one_is_not() {
        let mut child = std::process::Command::new("cmd").args(["/C", "ping -n 30 127.0.0.1 > nul"]).spawn().unwrap();
        let root = child.id();
        // ping이 뜰 때까지 기다린다(자손까지 잡혀야 한다).
        let mut tree = process_tree(root);
        for _ in 0..30 {
            if tree.len() >= 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            tree = process_tree(root);
        }
        assert!(tree.len() >= 2, "자손을 찾지 못했어요: {tree:?}");
        assert!(any_alive(&tree));
        // 루트만 죽이면 자손(ping)은 남는다: 그래서 자손까지 봐야 한다.
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(any_alive(&tree), "루트가 죽어도 자손이 남아 있으면 살아 있다고 봐야 한다");
        let _ = std::process::Command::new("taskkill").args(["/F", "/T", "/PID", &tree[1].to_string()]).output();
        for _ in 0..50 {
            if !any_alive(&tree) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("프로세스가 사라지지 않았어요: {tree:?}");
    }
}

#[cfg(test)]
mod classify_tests {
    use super::*;

    #[test]
    fn a_session_without_hook_signal_counts_as_resting_only_after_its_output_stays_quiet() {
        assert_eq!(classify(None, false, Some(5_000)), Idle::Unknown);
        assert_eq!(classify(None, false, None), Idle::Unknown);
        assert_eq!(classify(None, false, Some(QUIET_MS)), Idle::Fresh);
        // 훅이 일하는 중이라고 알리면 조용해도 일하는 중이다.
        assert_eq!(classify(Some(Some(Live::Working)), true, Some(QUIET_MS * 9)), Idle::Busy);
    }
}
