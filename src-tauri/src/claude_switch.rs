//! Claude 계정 전환의 실행: 요청을 받아 두고, 그 범위(Windows 또는 WSL 배포판)의 모든 Claude 대화가 끝나면
//! 세션을 멈추고 로그인을 바꾼 뒤 같은 대화로 다시 연다(`claude --resume`).
use crate::acct_switch::{self, Idle, Vault};
use crate::{HookStates, Shared, lock, rates, session::Sessions};
use crate::{account::ClaudeDirs, agent::Agent, events::Live};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Emitter, Manager, State};

pub(crate) fn g<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 예약(범위 키 `rates::key_for_shell` → 이메일)과 실행 상태.
#[derive(Default)]
pub struct Pending {
    pub(crate) plans: Mutex<HashMap<String, String>>,
    /// 지금 전환을 실행 중인 범위(이때는 취소할 수 없다).
    pub(crate) running: Mutex<HashSet<String>>,
    /// 세션을 멈추고 로그인을 바꾸는 사이의 범위(이 사이에는 그 범위의 Claude 세션을 시작하지 않는다).
    pub(crate) swapping: Mutex<HashSet<String>>,
}

impl Pending {
    pub fn is_swapping(&self, scope: &str) -> bool {
        g(&self.swapping).contains(scope)
    }

    /// 전환을 실행하는 중인지(세션을 멈추기 전부터 다시 열 때까지).
    pub fn is_running(&self, scope: &str) -> bool {
        g(&self.running).contains(scope)
    }
}

/// 집합에 키를 넣어 두고 벗어날 때(패닉 포함) 반드시 뺀다.
pub(crate) struct Flag<'a>(&'a Mutex<HashSet<String>>, String);

impl<'a> Flag<'a> {
    pub(crate) fn set(set: &'a Mutex<HashSet<String>>, key: &str) -> Self {
        g(set).insert(key.to_string());
        Self(set, key.to_string())
    }

    /// 이미 들어 있으면 None(확인과 넣기가 한 잠금 안이라 두 곳이 동시에 통과하지 못한다).
    pub(crate) fn try_set(set: &'a Mutex<HashSet<String>>, key: &str) -> Option<Self> {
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
    /// 기본 로그인이 아닌 계정으로 고정돼 돌고 있는 세션 수(계정별). 기본 로그인을 바꿔도 이 세션들은 그대로다.
    pinned: Vec<PinnedCount>,
    /// 화면 중계가 끊긴 채 WSL pane만 기록된 세션 수(그 안의 Claude가 살아 있는지는 확인하지 않은 값).
    unlinked: usize,
}

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct PinnedCount {
    email: String,
    count: usize,
}

/// 범위의 Claude 세션 중 (기본 로그인이 아닌 계정으로 고정돼 돌고 있는 것의 계정별 수, 중계가 끊긴 세션 수).
/// wsl.exe를 부르지 않는다(목록은 자주 다시 읽는다).
fn pinned_and_unlinked(app: &AppHandle, scope: &str, current: Option<&str>) -> (Vec<PinnedCount>, usize) {
    let workspace: Shared<'_> = app.state();
    let sessions: State<'_, Sessions> = app.state();
    let Ok(ws) = lock(&workspace) else { return (Vec::new(), 0) };
    let rows: Vec<(Option<String>, bool, bool)> = ws
        .store
        .state()
        .sessions
        .iter()
        .filter(|s| s.agent == Agent::Claude && rates::key_for_shell(&s.shell) == scope)
        .map(|s| (s.account.clone(), sessions.running(&s.id).is_some(), ws.tmux_target(&s.id).is_some()))
        .collect();
    count_pinned(&rows, current)
}

/// (지정 계정, 중계 실행 중, pane 기록 있음) 목록에서 수를 센다.
fn count_pinned(rows: &[(Option<String>, bool, bool)], current: Option<&str>) -> (Vec<PinnedCount>, usize) {
    let mut pinned: Vec<PinnedCount> = Vec::new();
    for (account, _, _) in rows.iter().filter(|r| r.1) {
        let Some(a) = account.as_deref().map(str::to_lowercase) else { continue };
        if current.is_some_and(|c| c.eq_ignore_ascii_case(&a)) {
            continue; // 지금 기본 로그인과 같은 고정은 `sessions`(기본으로 도는 세션)에 들어간다
        }
        match pinned.iter_mut().find(|p| p.email == a) {
            Some(p) => p.count += 1,
            None => pinned.push(PinnedCount { email: a, count: 1 }),
        }
    }
    let unlinked = rows.iter().filter(|(_, running, pane)| !running && *pane).count();
    (pinned, unlinked)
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
pub(crate) const QUIET_MS: u64 = 10_000;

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
    states_of(app, scope_sessions(app, scope))
}

/// 이 세션들 중 지금 돌고 있는 것: (세션 ID, 상태). Codex는 훅 대신 화면 글자로 작업 중을 알리고(`live`), 쉬면 비운다.
pub(crate) fn states_of(app: &AppHandle, ids: Vec<String>) -> Vec<(String, Idle)> {
    let sessions: State<'_, Sessions> = app.state();
    let hooks: State<'_, Arc<HookStates>> = app.state();
    ids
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
pub async fn claude_switch_list(
    app: AppHandle,
    dirs: State<'_, ClaudeDirs>,
    vault_dir: State<'_, VaultDir>,
    pending: State<'_, Pending>,
) -> Result<Vec<SwitchInfo>, String> {
    crate::account::scanned(&app).await;
    let plans = g(&pending.plans).clone();
    let list = dirs
        .keys()
        .into_iter()
        .map(|scope| {
            let now = targets(&app, &scope);
            // 예약 대기 중에만 확인한다(wsl.exe를 부른다): 중계가 끊긴 채 살아 있는 pane도 기다리는 대상이다.
            let unclear = if plans.contains_key(&scope) { unclear_panes(&app, &scope_sessions(&app, &scope)) } else { 0 };
            let current = dirs.email(&scope);
            let (pinned, unlinked) = pinned_and_unlinked(&app, &scope, current.as_deref());
            SwitchInfo {
                pinned,
                unlinked,
                current,
                saved: vault(&vault_dir).list(&scope),
                pending: plans.get(&scope).cloned(),
                sessions: now.len(),
                switching: g(&pending.running).contains(&scope),
                waiting: now.iter().filter(|(_, s)| !matches!(s, Idle::Done | Idle::Fresh)).count() + unclear,
                scope,
            }
        })
        .collect();
    Ok(list)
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
        // 실행 표시를 한 뒤에 본다. 그 뒤에 시작하는 봇은 전환이 끝나기를 기다린다.
        if crate::chat::busy(&app, crate::chat::BotAgent::Claude, &scope) {
            return Err(crate::chat::BUSY.into());
        }
        remove_plan(&pending, "claude", &scope);
        let _ = app.emit("claude-switch-changed", ());
        let message = run(&app, &scope, &email, true, false);
        drop(running);
        let _ = app.emit("claude-switch-changed", ());
        if let Some(m) = message {
            notify(&app, m);
        }
        return Ok(());
    }
    {
        // 사용자 예약은 자동 예약 표시를 지우고 같은 잠금 안에서 넣는다.
        let mut plans = g(&pending.plans);
        forget_auto_plan("claude", &scope);
        plans.insert(scope, email);
    }
    let _ = app.emit("claude-switch-changed", ());
    Ok(())
}

#[tauri::command(async)]
pub fn claude_switch_cancel(app: AppHandle, scope: String, pending: State<'_, Pending>) -> Result<(), String> {
    cancel_plan(&pending, "claude", &scope)?;
    let _ = app.emit("claude-switch-changed", ());
    Ok(())
}

fn notify(app: &AppHandle, message: String) {
    let _ = app.emit("claude-switch-done", message);
    let _ = app.emit("claude-switch-changed", ());
}

/// 자동 전환 알림: Windows 토스트와 화면 안내.
pub(crate) fn auto_notice(app: &AppHandle, message: String) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app.notification().builder().title("Lmux 계정 자동 전환").body(&message).show();
    let _ = app.emit("claude-switch-done", message);
}

/// 자동 전환을 살피는 간격(사용량 값은 이보다 자주 바뀌지 않는다).
const AUTO_EVERY: std::time::Duration = std::time::Duration::from_secs(15);

/// 자동 전환 설정과 잠시 뺀 계정(`<종류>|<범위>|<계정>`).
pub(crate) fn auto_settings(app: &AppHandle) -> Option<crate::store::Settings> {
    let workspace: Shared<'_> = app.state();
    lock(&workspace).ok().map(|ws| ws.store.state().settings.clone())
}

pub(crate) fn paused_key(kind: &str, scope: &str, id: &str) -> String {
    format!("{kind}|{scope}|{}", id.to_lowercase())
}

/// 같은 범위·계정·한도 창에서 이미 시도한 자동 전환(`rates::auto_step`). 앱을 다시 켜도 같은 창에서 되풀이하지 않게
/// `<데이터 폴더>/auto-switch-tried.json`에 남긴다(초기화 시각이 지난 항목은 지운다).
static AUTO_TRIED: Mutex<Option<Vec<(String, u64)>>> = Mutex::new(None);

fn tried_file(app: &AppHandle) -> std::path::PathBuf {
    app.state::<VaultDir>().0.with_file_name("auto-switch-tried.json")
}

/// 기록을 남기며 `rates::auto_step`을 부른다. `kind_scope`는 `<종류>|<범위>`.
/// 기록을 읽거나 쓰지 못하면 자동 전환을 보류하고(None) 한 번 알린다(같은 창에서 되풀이할 수 있어서).
pub(crate) fn auto_step(app: &AppHandle, kind_scope: &str, current: &str, limits: Option<&rates::RateLimits>, cands: &[rates::Candidate]) -> Option<rates::AutoStep> {
    static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let warn = |e: String| {
        if !WARNED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            auto_notice(app, format!("자동 전환 기록을 다루지 못해 자동 전환을 잠시 멈췄어요: {e}"));
        }
    };
    let path = tried_file(app);
    let mut guard = g(&AUTO_TRIED);
    if guard.is_none() {
        let loaded = match path.try_exists() {
            Ok(false) => Ok(Vec::new()),
            Ok(true) => acct_switch::read_json(&path).and_then(|v| serde_json::from_value(v).map_err(|_| "auto-switch-tried.json 형식 오류".to_string())),
            Err(e) => Err(format!("auto-switch-tried.json 확인 실패: {e}")),
        };
        match loaded {
            Ok(v) => *guard = Some(v),
            Err(e) => {
                warn(e);
                return None;
            }
        }
    }
    let tried = guard.as_mut()?;
    let now_secs = crate::usage::now_ms() / 1000;
    tried.retain(|(_, at)| *at > now_secs);
    let before = tried.clone();
    let step = rates::auto_step(tried, kind_scope, current, limits, cands);
    if *tried != before
        && let Err(e) = acct_switch::write_json(&path, &serde_json::json!(tried))
    {
        *tried = before; // 남기지 못했으면 이번 시도도 하지 않는다(다음에 다시 판단)
        warn(e);
        return None;
    }
    WARNED.store(false, std::sync::atomic::Ordering::SeqCst);
    Some(step)
}

/// 자동으로 넣은 예약: 실행 직전에 조건을 다시 확인하려고 출발 계정을 함께 둔다(키 `<종류>|<범위>`).
#[derive(Clone)]
pub(crate) struct AutoPlan {
    pub from: String,
    pub target: String,
}

static AUTO_PLANS: Mutex<Vec<(String, AutoPlan)>> = Mutex::new(Vec::new());

/// 예약이 비어 있고 실행 중이 아닐 때만(한 잠금 안에서) 자동 예약을 넣는다. 넣었으면 true.
pub(crate) fn insert_auto_plan(pending: &Pending, kind: &str, scope: &str, plan: AutoPlan) -> bool {
    let mut plans = g(&pending.plans);
    if plans.contains_key(scope) || g(&pending.running).contains(scope) {
        return false;
    }
    plans.insert(scope.to_string(), plan.target.clone());
    let key = format!("{kind}|{scope}");
    let mut auto = g(&AUTO_PLANS);
    auto.retain(|(k, _)| *k != key);
    auto.push((key, plan));
    true
}

/// 이 예약이 자동 예약이면 그 정보(사용자가 바꾼 예약이면 None).
pub(crate) fn auto_plan(kind: &str, scope: &str, target: &str) -> Option<AutoPlan> {
    let key = format!("{kind}|{scope}");
    g(&AUTO_PLANS).iter().find(|(k, p)| *k == key && p.target == target).map(|(_, p)| p.clone())
}

/// 사용자가 예약·취소했거나 예약이 끝났으면 자동 예약 표시를 지운다.
pub(crate) fn forget_auto_plan(kind: &str, scope: &str) {
    let key = format!("{kind}|{scope}");
    g(&AUTO_PLANS).retain(|(k, _)| *k != key);
}

/// 예약이 아직 `target`이면 실행권을 얻는다. 예약 확인과 실행 표시를 예약 잠금 하나 안에서 해서
/// `cancel_plan`과 엇갈리지 않는다(잠금 순서: 예약 → 실행 표시).
pub(crate) fn claim<'a>(pending: &'a Pending, scope: &str, target: &str) -> Option<Flag<'a>> {
    let plans = g(&pending.plans);
    if plans.get(scope).is_none_or(|t| t != target) {
        return None;
    }
    Flag::try_set(&pending.running, scope)
}

/// 예약을 취소한다. 이미 실행권을 얻었으면 거절한다(예약 잠금 안에서 확인해 `claim`과 엇갈리지 않는다).
pub(crate) fn cancel_plan(pending: &Pending, kind: &str, scope: &str) -> Result<(), String> {
    let mut plans = g(&pending.plans);
    if g(&pending.running).contains(scope) {
        return Err("이미 계정을 바꾸는 중이라 취소할 수 없어요".into());
    }
    plans.remove(scope);
    forget_auto_plan(kind, scope);
    Ok(())
}

/// 예약과 자동 예약 표시를 한 잠금 안에서 함께 지운다.
pub(crate) fn remove_plan(pending: &Pending, kind: &str, scope: &str) {
    let mut plans = g(&pending.plans);
    plans.remove(scope);
    forget_auto_plan(kind, scope);
}

/// 예약이 아직 `target`이면 예약과 자동 예약 표시를 함께 지운다(한 잠금 안). 지웠으면 true.
pub(crate) fn remove_plan_if(pending: &Pending, kind: &str, scope: &str, target: &str) -> bool {
    let mut plans = g(&pending.plans);
    if plans.get(scope).is_none_or(|t| t != target) {
        return false;
    }
    plans.remove(scope);
    forget_auto_plan(kind, scope);
    true
}

/// 자동 예약이 아직 유효한가: 설정이 켜져 있고, 출발 계정 그대로이고, 대상이 빠지지 않았고 쓸 수 있으며, 한도가 그대로 닿아 있다.
pub(crate) fn auto_still_valid(
    enabled: bool,
    paused: bool,
    target_usable: bool,
    current: Option<&str>,
    plan: &AutoPlan,
    limits: Option<&rates::RateLimits>,
    target_used: Option<f64>,
) -> Result<(), &'static str> {
    if !enabled {
        return Err("자동 전환이 꺼졌어요");
    }
    if !current.is_some_and(|c| c.eq_ignore_ascii_case(&plan.from)) {
        return Err("그사이 로그인한 계정이 바뀌었어요");
    }
    if paused || !target_usable {
        return Err("바꿀 계정이 후보에서 빠졌거나 쓸 수 없어요");
    }
    if limits.and_then(rates::limit_hit).is_none() {
        return Err("한도가 초기화됐어요");
    }
    if target_used.is_some_and(|u| u >= 100.0) {
        return Err("바꿀 계정도 한도에 닿았어요");
    }
    Ok(())
}

/// 실행 직전 다시 확인한 결과 자동 예약을 지운다(같은 예약일 때만).
pub(crate) fn drop_auto_plan(app: &AppHandle, pending: &Pending, kind: &str, scope: &str, target: &str, why: &str) {
    if remove_plan_if(pending, kind, scope, target) {
        auto_notice(app, format!("자동 전환 예약을 취소했어요: {why}"));
    }
}

/// 켜져 있으면, 현재 계정이 한도(100%)에 닿은 범위마다 다음 계정으로 전환을 **예약**한다(쉬는 때 `tick`이 실행한다).
fn auto_tick(app: &AppHandle) {
    let Some(settings) = auto_settings(app).filter(|s| s.auto_switch_claude) else { return };
    let dirs: State<'_, ClaudeDirs> = app.state();
    let vault_dir: State<'_, VaultDir> = app.state();
    let pending: State<'_, Pending> = app.state();
    for scope in dirs.keys() {
        if g(&pending.plans).contains_key(&scope) || g(&pending.running).contains(&scope) {
            continue; // 이미 예약·실행 중이면 사용자의 선택을 덮지 않는다
        }
        let Some(current) = dirs.email(&scope).map(|e| e.to_lowercase()) else { continue };
        let v = vault(&vault_dir);
        let cands: Vec<rates::Candidate> = v
            .list(&scope)
            .into_iter()
            .filter_map(|id| {
                let (usable, registered_ms) = candidate(app, &v, &scope, &id)?;
                let used = claude_limits(app, &id).as_ref().and_then(rates::peak);
                let paused = settings.auto_switch_paused.contains(&paused_key("claude", &scope, &id));
                Some(rates::Candidate { id, used, registered_ms, usable, paused })
            })
            .collect();
        let Some(step) = auto_step(app, &format!("claude|{scope}"), &current, claude_limits(app, &current).as_ref(), &cands) else { continue };
        let place = crate::codex_switch::place(&scope);
        let who = acct_switch::mask_email(&current);
        match step {
            rates::AutoStep::Stay => {}
            rates::AutoStep::NoCandidate => {
                auto_notice(app, format!("{place} Claude {who} 계정이 한도에 닿았지만 바꿀 수 있는 보관 계정이 없어요"));
            }
            rates::AutoStep::Switch(next) => {
                if insert_auto_plan(&pending, "claude", &scope, AutoPlan { from: current.clone(), target: next.clone() }) {
                    let _ = app.emit("claude-switch-changed", ());
                    let to = acct_switch::mask_email(&next);
                    auto_notice(app, format!("{place} Claude {who} 계정이 한도에 닿아 {to} 계정으로 전환을 예약했어요. 대화가 모두 끝나면 바뀌어요"));
                }
            }
        }
    }
}

/// 자동 전환 후보 판단: (쓸 수 있는가, 등록 시각). 개별 세션이 쥔 계정도 그 세션이 모두 닫혔으면 쓸 수 있다
/// (전환할 때 `run`이 `release`로 프로필의 최신 로그인을 되찾는다).
fn candidate(app: &AppHandle, v: &Vault, scope: &str, id: &str) -> Option<(bool, u64)> {
    let (usable, registered_ms) = v.candidate_info(scope, id)?;
    let free = !usable
        && (v.holder(scope, id) == Some(acct_switch::Holder::Profile) || v.is_stale_entry(scope, id))
        && crate::session_profile::running_profile_sessions(app, scope, id) == 0
        && crate::session_profile::profile_login_ok(app, scope, id);
    Some((usable || free, registered_ms))
}

/// 이 Claude 계정의 최근 한도(초기화 시각이 지난 창은 뺌).
fn claude_limits(app: &AppHandle, email: &str) -> Option<rates::RateLimits> {
    let known = g(&app.state::<rates::RateStore>().0).get(&rates::identity_key("", Some(email))).cloned();
    known.map(|r| rates::fresh(r, crate::usage::now_ms()))
}

/// 시작 중인 세션이 실행 등록을 마칠 때까지 기다린다(`start_session`은 세션 잠금을 쥔 채 전환 중인지 확인하고 등록까지 마친다).
/// 전환 표시(`swapping`)를 켠 **뒤** 부르면, 그 뒤의 시작은 거절되고 그 전에 확인을 통과한 시작은 목록에 잡힌다.
pub(crate) fn wait_for_starts(ids: &[String]) {
    for id in ids {
        let lock = crate::start_lock_for(id);
        drop(lock.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

/// 돌고 있지 않은(중계가 끊긴) 세션 중 WSL pane이 살아 있거나 살았는지 알 수 없는 것의 수.
/// 그 pane 안에서 에이전트가 일하고 있을 수 있으므로 예약 전환은 기다린다("지금 바로"만 닫는다).
pub(crate) fn unclear_panes(app: &AppHandle, ids: &[String]) -> usize {
    let sessions: State<'_, Sessions> = app.state();
    let workspace: Shared<'_> = app.state();
    ids.iter()
        .filter(|id| sessions.running(id).is_none())
        .filter_map(|id| lock(&workspace).ok()?.tmux_target(id))
        .filter(|(distro, _, pane, owner)| !matches!(crate::wsl_tmux::pane_state(distro, pane, owner), Ok(false)))
        .count()
}

/// 돌고 있는 세션의 출력이 모두 `QUIET_MS` 이상 멈췄는가(화면 판독이 늦거나 틀려도 일하는 에이전트는 화면을 계속 그린다).
pub(crate) fn all_quiet(app: &AppHandle, ids: &[String]) -> bool {
    let sessions: State<'_, Sessions> = app.state();
    ids.iter()
        .filter(|id| sessions.running(id).is_some())
        .all(|id| sessions.activity(id).is_ok_and(|a| a.idle_ms >= QUIET_MS))
}

/// 이 프로세스와 그 자손의 번호(Windows). `Sessions::kill`은 세션을 목록에서 먼저 지워 `running()`으로는 끝났는지 알 수 없으므로,
/// 멈추기 **전에** 잡아 두고 멈춘 뒤 `any_alive`로 실제로 사라졌는지 본다.
/// 스냅샷을 만들지 못하면 None(그때는 끝났는지 확인할 수 없으니 로그인을 바꾸지 않는다).
#[cfg(windows)]
fn process_tree(root: u32) -> Option<Vec<u32>> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let mut children: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    // SAFETY: 프로세스 목록 스냅샷을 읽고 바로 닫는다.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap as isize == -1 {
            return None;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        if ok == 0 {
            CloseHandle(snap);
            return None;
        }
        while ok != 0 {
            children.entry(e.th32ParentProcessID).or_default().push(e.th32ProcessID);
            ok = Process32NextW(snap, &mut e);
        }
        // 끝까지 읽어서 멈춘 것이 아니면(중간 오류) 목록이 불완전하다.
        let complete = windows_sys::Win32::Foundation::GetLastError() == windows_sys::Win32::Foundation::ERROR_NO_MORE_FILES;
        CloseHandle(snap);
        if !complete {
            return None;
        }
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
    // 상한에 걸려 아직 살펴보지 않은 프로세스가 남았으면 불완전하다.
    (at >= all.len()).then_some(all)
}

/// 이 중 아직 도는(또는 도는지 알 수 없는) 프로세스가 있는가(Windows). 없는 번호(`ERROR_INVALID_PARAMETER`)만 끝난 것으로 보고,
/// 접근 거부 등으로 열지 못하거나 종료 코드를 읽지 못하면 살아 있는 것으로 본다(안전 쪽).
#[cfg(windows)]
fn any_alive(pids: &[u32]) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    const STILL_ACTIVE: u32 = 259;
    pids.iter().any(|&pid| {
        // SAFETY: 읽기 전용 핸들로 종료 코드만 읽고 닫는다.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return GetLastError() != ERROR_INVALID_PARAMETER;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code);
            CloseHandle(h);
            ok == 0 || code == STILL_ACTIVE
        }
    })
}

#[cfg(not(windows))]
fn process_tree(root: u32) -> Option<Vec<u32>> {
    Some(vec![root])
}

#[cfg(not(windows))]
fn any_alive(_pids: &[u32]) -> bool {
    false
}

/// 예약된 전환 중 실행할 수 있는 것을 실행한다(주기적으로 부른다). Codex 전환·자동 전환 확인도 여기서 한다.
pub fn tick(app: &AppHandle) {
    static LAST_AUTO: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let due = {
        let mut last = g(&LAST_AUTO);
        let due = last.is_none_or(|t| t.elapsed() >= AUTO_EVERY);
        if due {
            *last = Some(std::time::Instant::now());
        }
        due
    };
    // 사용량 기록 조회(WSL은 느릴 수 있다)가 예약 실행을 늦추지 않게 따로 돈다. 앞의 것이 아직 돌면 건너뛴다.
    static AUTO_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if due && !AUTO_BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) {
        let app = app.clone();
        std::thread::spawn(move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                auto_tick(&app);
                crate::codex_switch::auto_tick(&app);
            }));
            AUTO_BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
        });
    }
    crate::codex_switch::tick(app);
    let pending: State<'_, Pending> = app.state();
    let plans: Vec<(String, String)> = g(&pending.plans).iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (scope, email) in plans {
        if g(&pending.running).contains(&scope) {
            continue;
        }
        // 예약 중에 직접 그 계정으로 로그인했으면 세션을 건드리지 않고 예약만 지운다.
        let dirs: State<'_, ClaudeDirs> = app.state();
        if dirs.email(&scope).is_some_and(|c| c.to_lowercase() == email) {
            let removed = remove_plan_if(&pending, "claude", &scope, &email);
            if removed {
                notify(app, format!("{email} 계정으로 이미 로그인돼 있어 예약을 지웠어요"));
            }
            continue;
        }
        let states: Vec<Idle> = targets(app, &scope).iter().map(|(_, s)| *s).collect();
        if !acct_switch::all_idle(&states) || crate::chat::busy(app, crate::chat::BotAgent::Claude, &scope) {
            continue;
        }
        // 자동 예약은 실행 직전에 조건을 다시 본다(설정 꺼짐·계정 바뀜·대상 빠짐·한도 초기화면 취소).
        let auto = auto_plan("claude", &scope, &email);
        if let Some(plan) = &auto {
            let settings = auto_settings(app).unwrap_or_default();
            let usable = candidate(app, &vault(&app.state::<VaultDir>()), &scope, &email).is_some_and(|i| i.0);
            let paused = settings.auto_switch_paused.contains(&paused_key("claude", &scope, &email));
            let current = dirs.email(&scope);
            let limits = current.as_deref().and_then(|c| claude_limits(app, c));
            let target_used = claude_limits(app, &email).as_ref().and_then(rates::peak);
            if let Err(why) = auto_still_valid(settings.auto_switch_claude, paused, usable, current.as_deref(), plan, limits.as_ref(), target_used) {
                drop_auto_plan(app, &pending, "claude", &scope, &email, why);
                let _ = app.emit("claude-switch-changed", ());
                continue;
            }
        }
        // 실행 표시를 먼저 하고 예약이 그대로인지 다시 본다(그 사이 취소·변경됐으면 하지 않는다).
        let Some(_running) = claim(&pending, &scope, &email) else { continue };
        if crate::chat::busy(app, crate::chat::BotAgent::Claude, &scope) {
            continue; // 그 사이 봇이 답하기 시작했다. 다음에 다시 본다.
        }
        let _ = app.emit("claude-switch-changed", ());
        let done = run(app, &scope, &email, false, auto.is_some());
        if done.is_some() {
            remove_plan_if(&pending, "claude", &scope, &email);
        }
        drop(_running);
        if let Some(message) = done {
            match &auto {
                // 자동 전환은 결과도 PC 알림으로 알리고, 알림·화면 안내 모두 이메일을 가린다.
                Some(plan) => {
                    let masked = message.replace(&plan.target, &acct_switch::mask_email(&plan.target));
                    auto_notice(app, masked);
                    let _ = app.emit("claude-switch-changed", ());
                }
                None => notify(app, message),
            }
        }
    }
}

/// 대화가 모두 끝난 범위에서 전환을 실행하고 결과 문구를 돌려준다. 아직 끝나지 않았으면 None(예약은 그대로).
/// `strict`(자동 예약)이면 출력이 모두 조용할 때만 바꾼다.
fn run(app: &AppHandle, scope: &str, email: &str, force: bool, strict: bool) -> Option<String> {
    let dirs: State<'_, ClaudeDirs> = app.state();
    let vault_dir: State<'_, VaultDir> = app.state();
    let workspace: Shared<'_> = app.state();
    let pending: State<'_, Pending> = app.state();
    let Some(dir) = dirs.dir(scope) else { return Some("Claude 설정 폴더를 찾지 못해 계정을 바꾸지 못했어요".into()) };
    // 바꾸기 전 로그인: 이 계정에 고정된 세션은 지금 기본 폴더에 기록하고 있고, 바꾼 뒤에는 프로필로 열린다.
    let old_login = dirs.email(scope);
    // 목록을 잡기 전에 그 범위의 Claude 세션 시작을 막는다(잡은 뒤에 막으면 그 사이 시작된 세션이 빠진다).
    let swap_flag = Flag::set(&pending.swapping, scope);
    // 이 계정의 로그인이 개별 세션(프로필)에 있으면 보관함으로 되돌린다. 그 세션이 돌고 있으면 아무것도 멈추지 않고 알린다.
    if let Err(e) = crate::session_profile::release(app, scope, email) {
        return Some(format!("계정을 바꾸지 못했어요: {e}"));
    }
    // 확인을 통과해 시작 중인 세션이 등록을 마치게 한 뒤 목록을 잡는다.
    let all = scope_sessions(app, scope);
    wait_for_starts(&all);
    // 쉬는지 판단하기 **전에** 기준을 잡는다: 그 뒤 새 출력·실행 변경·중계 끊김은 멈추기 직전에 '바뀜'으로 걸린다.
    let base = baseline(app, &all);
    // 멈추기 직전에 한 번 더 확인하고, 그때의 목록을 대상으로 삼는다.
    let now = targets(app, scope);
    let ids: Vec<String> = now.iter().map(|(id, _)| id.clone()).collect();
    if !force
        && (!acct_switch::all_idle(&now.iter().map(|(_, s)| *s).collect::<Vec<_>>())
            || unclear_panes(app, &all) > 0
            || (strict && !all_quiet(app, &ids)))
    {
        return None;
    }
    // 멈추기 전에 대상 로그인을 확인한다(손상된 보관 항목 때문에 작업을 끊고 실패하지 않게).
    if !vault(&vault_dir).candidate_info(scope, email).is_some_and(|i| i.0) {
        return Some("보관된 계정 정보가 손상됐거나 개별 세션이 쓰고 있어 계정을 바꾸지 않았어요. 다시 등록해 주세요".into());
    }
    // 지금 로그인 파일을 읽을 수 있는지도 먼저 본다(쓰는 도중·손상이면 아무것도 멈추지 않는다).
    if let Err(e) = vault(&vault_dir).precheck(&dir) {
        return Some(format!("계정을 바꾸지 못했어요: {e}"));
    }
    // 1) 멈춘다(중계가 끊겨 돌고 있지 않은 세션의 pane도 지운다. 예약 전환은 위에서 그런 pane이 없을 때만 온다).
    // 예약 전환은 세션마다 멈추기 직전에 그 사이 새 일을 시작하지 않았는지 다시 본다.
    let still_idle = |id: &str| states_of(app, vec![id.to_string()]).first().is_some_and(|(_, s)| matches!(s, Idle::Done | Idle::Fresh));
    let guard: Guard<'_> = (!force).then_some((&base, &still_idle));
    // 2) 로그인을 바꾼다(모든 대상이 멈춘 뒤에만). 아니면 멈춘 세션만 다시 열고 알린다.
    let (stopped, ids) = stop_all(app, &all, guard);
    let swapped = match stopped {
        Stopped::Done => vault(&vault_dir).switch_to(scope, &dir, email),
        Stopped::Changed => {
            drop(swap_flag);
            if let Some(m) = restore(app, &ids, None) {
                notify(app, m);
            }
            return None; // 예약은 그대로
        }
        Stopped::Failed(e) => {
            drop(swap_flag);
            return restore(app, &ids, Some(&e));
        }
    };
    // WSL 안의 로그인 파일은 소유자만 읽게 한다(실패하면 안내에 덧붙인다).
    let perm_note = swapped.as_ref().ok().and_then(|()| acct_switch::wsl_owner_only(&[dir.join(".credentials.json")]).err());
    // 고정 세션 중 실제 설정 폴더가 바뀌는 것의 대화 기록을 옮긴다(돌지 않는 세션 포함). 전환 표시를 쥔 채로 해서
    // 그사이 세션이 새 폴더로 먼저 열리지 않게 한다.
    let Carry { failed: mut carry_failed, moves, unforgotten } =
        if swapped.is_ok() { carry_pinned(app, scope, &dir, old_login.as_deref(), email) } else { Carry::default() };
    // 3) 같은 대화로 다시 연다. 대화 기록이 없으면 이어받을 수 없으니 새 대화로 시작한다.
    // 기록은 그 세션이 실제로 열릴 폴더에서 찾는다(고정 세션은 바꾼 뒤 프로필로 열릴 수 있다).
    // (세션, 대화 ID, (셸, 지정 계정))
    type Conv = (String, Option<String>, Option<(String, Option<String>)>);
    let convs: Vec<Conv> = {
        let ws = lock(&workspace).ok();
        ids.iter()
            .map(|id| {
                let s = ws.as_ref().and_then(|ws| ws.store.state().sessions.iter().find(|s| &s.id == id).cloned());
                let conv = s.as_ref().and_then(|s| s.agent_session.clone());
                (id.clone(), conv, s.map(|s| (s.shell, s.account)))
            })
            .collect()
    };
    // 기록 확인은 작업 공간 잠금 밖에서 한다(WSL 경로는 느릴 수 있다).
    // 기록이 없는데 ID를 지우지 못한 세션(세션마다 마지막 결과로 한 번만 센다).
    let mut stale_ids: std::collections::HashSet<String> = unforgotten.into_iter().collect();
    let (mut fresh, mut lost) = (0, 0);
    for (id, conv, launch) in convs {
        if carry_failed.contains(&id) {
            continue; // 기록을 옮기지 못한 세션은 대화 ID를 지우지 않고 다시 열지도 않는다(아래)
        }
        // 옮긴 뒤 늦게 온 Stop으로 대화 ID가 바뀌었을 수 있다: 세션마다 지금 ID를 다시 읽어 한 번 더 옮긴다(이미 있으면 바로 끝난다).
        let conv = match lock(&workspace) {
            Ok(ws) => ws.store.state().sessions.iter().find(|s| s.id == id).and_then(|s| s.agent_session.clone()),
            Err(_) => conv,
        };
        if let (Some(c), Some((_, from, to))) = (&conv, moves.iter().find(|m| m.0 == id))
            && crate::session_profile::copy_transcript(from, to, c).is_err()
        {
            carry_failed.push(id);
            continue;
        }
        stale_ids.remove(&id); // 아래 결과로 다시 정한다
        let home = launch
            .and_then(|(shell, account)| crate::session_profile::config_dir_of(app, &shell, account.as_deref()).ok())
            .unwrap_or_else(|| dir.clone());
        match conv {
            None => fresh += 1,
            Some(c) if !acct_switch::transcript_exists(&home, &c) => {
                // ID를 실제로 지웠을 때만 새 대화로 센다. 그사이 새 ID로 바뀌었으면 세지 않고(그 대화로 열린다),
                // 지우지 못했으면 이전 ID로 다시 열려 이어받기가 실패할 수 있다고 알린다.
                let forgot = match lock(&workspace) {
                    Ok(mut ws) if ws.store.owns_lock() => ws.store.forget_agent_session(&id, &c),
                    _ => Err(String::new()),
                };
                match forgot {
                    Ok(true) => lost += 1,
                    Ok(false) => {}
                    Err(_) => {
                        stale_ids.insert(id.clone());
                    }
                }
            }
            Some(_) => {}
        }
    }
    let stale = stale_ids.len();
    // 기록 확인·정리가 끝난 뒤 전환 표시를 푼다(그사이 세션이 열리지 않게).
    drop(swap_flag);
    let ids: Vec<String> = ids.into_iter().filter(|id| !carry_failed.contains(id)).collect();
    let (failed, first_error) = reopen(app, &ids);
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
            if !carry_failed.is_empty() {
                notes.push(format!("계정을 고정한 세션 {}개는 대화 기록을 옮기지 못해 다시 열지 않았어요(사이드바에서 열면 이어받기에 실패할 수 있어요)", carry_failed.len()));
            }
            if failed > 0 {
                let why = first_error.as_deref().map(|e| format!(": {e}")).unwrap_or_default();
                notes.push(format!("{failed}개는 다시 열지 못했어요(사이드바에서 직접 열어 주세요){why}"));
            }
            notes.extend(perm_note);
            let tail = if notes.is_empty() { String::new() } else { format!(" ({})", notes.join(", ")) };
            format!("{email} 계정으로 전환했어요. 세션 {n}개 중 {}개를 다시 열었어요{tail}", n - failed)
        }
        Err(e) => format!("계정을 바꾸지 못했어요(원래 계정 그대로 {}개를 다시 열었어요): {e}", n - failed),
    })
}

/// 기본 로그인이 `old`에서 `new`로 바뀌면 고정 세션의 실제 설정 폴더가 바뀐다: `old`에 고정한 세션은 기본 폴더 → `old` 프로필,
/// `new`에 고정한 세션은 `new` 프로필 → 기본 폴더로 열린다. 그 대화 기록을 옮겨 같은 대화로 이어지게 한다.
/// 양쪽 어디에도 기록이 없으면 대화 ID를 지운다(다음에 새 대화로 연다).
#[derive(Default)]
struct Carry {
    /// 옮기지 못한(오류) 세션.
    failed: Vec<String>,
    /// 폴더가 바뀌는 세션: (ID, 옛 폴더, 새 폴더).
    moves: Vec<(String, std::path::PathBuf, std::path::PathBuf)>,
    /// 기록이 없는데 대화 ID를 지우지 못한 세션.
    unforgotten: Vec<String>,
}

fn carry_pinned(app: &AppHandle, scope: &str, default_dir: &std::path::Path, old: Option<&str>, new: &str) -> Carry {
    let workspace: Shared<'_> = app.state();
    let pinned: Vec<(String, String, Option<String>)> = match lock(&workspace) {
        Ok(ws) => ws
            .store
            .state()
            .sessions
            .iter()
            .filter(|s| s.agent == Agent::Claude && rates::key_for_shell(&s.shell) == scope)
            .filter_map(|s| Some((s.id.clone(), s.account.clone()?.to_lowercase(), s.agent_session.clone())))
            .collect(),
        Err(_) => return Carry::default(),
    };
    // 기록 복사는 작업 공간 잠금 밖에서 한다(WSL 경로는 느릴 수 있다).
    let mut out = Carry::default();
    for (id, account, conv) in pinned {
        let toward_profile = old.is_some_and(|o| o.eq_ignore_ascii_case(&account));
        if !toward_profile && !new.eq_ignore_ascii_case(&account) {
            continue; // 다른 계정의 고정 세션은 폴더가 그대로다
        }
        let Ok(profile) = crate::session_profile::profile_dir(app, scope, &account) else {
            out.failed.push(id);
            continue;
        };
        let (from, to) = if toward_profile { (default_dir.to_path_buf(), profile) } else { (profile, default_dir.to_path_buf()) };
        // 대화 ID가 아직 없어도 경로는 남긴다(늦게 온 Stop이 ID를 저장하면 `run`이 그 ID로 옮긴다).
        let Some(conv) = conv else {
            out.moves.push((id, from, to));
            continue;
        };
        match crate::session_profile::copy_transcript(&from, &to, &conv) {
            Ok(true) => {}
            Ok(false) => {
                let forgot = match lock(&workspace) {
                    Ok(mut ws) if ws.store.owns_lock() => ws.store.forget_agent_session(&id, &conv),
                    _ => Err(String::new()),
                };
                if forgot.is_err() {
                    out.unforgotten.push(id.clone());
                }
            }
            Err(_) => {
                out.failed.push(id);
                continue;
            }
        }
        out.moves.push((id, from, to));
    }
    out
}

/// 세션들을 멈추고 실제로 끝났는지 확인한다. 멈추지 못한 것이 하나라도 있으면 그 이유(이때는 로그인 파일을 바꾸면 안 된다:
/// 살아 있는 에이전트가 옛 값으로 되돌릴 수 있다). WSL은 tmux pane을 먼저 지워야 옛 에이전트가 남지 않는다.
/// 멈추기로 정한 때 돌고 있던 세션의 모습: (ID, 실행 번호, 마지막 출력 뒤 ms, 잰 시각).
pub(crate) struct Baseline(Vec<(String, u64, u64, std::time::Instant)>);

pub(crate) fn baseline(app: &AppHandle, ids: &[String]) -> Baseline {
    let sessions: State<'_, Sessions> = app.state();
    Baseline(
        ids.iter()
            .filter_map(|id| {
                let a = sessions.activity(id).ok()?;
                (sessions.running(id) == Some(a.run)).then(|| (id.clone(), a.run, a.idle_ms, std::time::Instant::now()))
            })
            .collect(),
    )
}

/// 이 세션이 기준 때와 같은 실행이고 그 뒤 새 출력이 없는가. 기준 때 돌지 않던 세션은 지금도 돌지 않아야 한다.
fn unchanged(app: &AppHandle, base: &Baseline, id: &str) -> bool {
    let sessions: State<'_, Sessions> = app.state();
    match base.0.iter().find(|(i, ..)| i == id) {
        None => sessions.running(id).is_none(),
        Some((_, run, idle, at)) => {
            let now = sessions.activity(id).ok().filter(|a| a.run == *run && sessions.running(id) == Some(*run));
            let elapsed = u64::try_from(at.elapsed().as_millis()).unwrap_or(u64::MAX);
            now.is_some_and(|a| crate::no_new_output(Some(a.idle_ms), Some(*idle), elapsed))
        }
    }
}

/// 멈추기 직전 다시 확인할 기준과 "쉬는 중" 판단.
pub(crate) type Guard<'a> = Option<(&'a Baseline, &'a dyn Fn(&str) -> bool)>;

pub(crate) enum Stopped {
    Done,
    /// 멈추지 못했거나 멈췄는지 확인하지 못했다(로그인을 바꾸면 안 된다).
    Failed(String),
    /// 멈추는 도중 어떤 세션이 새로 일을 시작했거나 기준에서 바뀌었다(전환을 멈추고 예약을 유지한다).
    Changed,
}

/// 세션을 하나씩 멈춘다. 돌려주는 목록은 실제로 멈춘(돌고 있던) 세션이다(다시 열 대상).
/// `guard`가 있으면(예약 전환) 각 세션을 멈추기 **직전에** 기준 때와 같은 실행·새 출력 없음·쉬는 상태(`idle`)인지 다시 보고,
/// 아니면 거기서 멈춘다. 이때는 돌지 않는 세션의 pane(중계가 끊긴 것)도 건드리지 않는다. "지금 바로"는 `guard` 없이 부른다.
/// 실행 중인데 프로세스 번호나 자손 목록을 얻지 못하면 끝났는지 확인할 수 없으므로 그 세션은 멈추지 않고 실패로 끝낸다.
pub(crate) fn stop_all(app: &AppHandle, ids: &[String], guard: Guard<'_>) -> (Stopped, Vec<String>) {
    let sessions: State<'_, Sessions> = app.state();
    let workspace: Shared<'_> = app.state();
    let mut stop_error: Option<String> = None;
    let mut changed = false;
    let mut pids: Vec<u32> = Vec::new();
    let mut stopped: Vec<String> = Vec::new();
    for id in ids {
        let run = sessions.running(id);
        if guard.is_some() && run.is_none() {
            // 기준 때 돌던 세션이 지금 돌지 않으면(중계가 끊김) 바뀐 것으로 본다. 처음부터 돌지 않던 것은 그대로 둔다.
            if guard.is_some_and(|(base, _)| !unchanged(app, base, id)) {
                changed = true;
                break;
            }
            continue;
        }
        // 멈추기 전에 잡는다(멈춘 뒤에는 자손을 찾을 수 없다).
        let tree = run.and_then(|r| sessions.pid(id, r)).and_then(process_tree);
        if run.is_some() && tree.is_none() {
            stop_error = Some("세션 프로세스를 확인하지 못해 끝났는지 알 수 없어요".into());
            break;
        }
        let pane = lock(&workspace).ok().and_then(|ws| ws.tmux_cleanup(id));
        // 다시 확인은 실제로 멈추기 바로 앞에서 한다(그 사이 들어온 입력을 놓치는 틈을 줄인다).
        if let Some((base, idle)) = guard
            && !(unchanged(app, base, id) && idle(id))
        {
            changed = true;
            break;
        }
        pids.extend(tree.unwrap_or_default());
        sessions.kill(id);
        if run.is_some() {
            stopped.push(id.clone());
        }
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
    if !stopped.is_empty() {
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    // 멈추지 못한 오류가 있으면 그것을 먼저 알린다.
    let result = match (stop_error, changed) {
        (Some(e), _) => Stopped::Failed(e),
        (None, true) => Stopped::Changed,
        (None, false) => Stopped::Done,
    };
    (result, stopped)
}

/// 전환을 하지 않고 멈춘 세션만 같은 대화로 다시 연다. 알릴 문구(멈춘 것이 없고 오류도 없으면 None).
pub(crate) fn restore(app: &AppHandle, stopped: &[String], error: Option<&str>) -> Option<String> {
    let (failed, first_error) = reopen(app, stopped);
    let mut parts: Vec<String> = Vec::new();
    match error {
        Some(e) => parts.push(format!("{e}. 안전하게 하려고 계정은 바꾸지 않았어요")),
        None if stopped.is_empty() => return None,
        None => parts.push("멈추는 도중 세션이 새 작업을 시작해 전환을 멈췄어요(예약은 그대로예요)".into()),
    }
    if !stopped.is_empty() {
        parts.push(format!("멈췄던 세션 {}개 중 {}개를 다시 열었어요", stopped.len(), stopped.len() - failed));
    }
    if let Some(e) = first_error {
        parts.push(format!("다시 열지 못한 이유: {e}"));
    }
    Some(parts.join(". "))
}

/// 세션들을 다시 연다(저장된 대화가 있으면 이어받는다). (다시 열지 못한 수, 첫 오류)
pub(crate) fn reopen(app: &AppHandle, ids: &[String]) -> (usize, Option<String>) {
    let (mut failed, mut first_error) = (0, None);
    for id in ids {
        match crate::start_session(app, id, 80, 24) {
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
    (failed, first_error)
}

#[cfg(all(test, windows))]
mod process_tests {
    use super::*;

    #[test]
    fn a_stopped_process_tree_is_seen_as_gone_and_a_running_one_is_not() {
        use std::io::Read;
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "ping -n 30 127.0.0.1"])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let root = child.id();
        // ping이 첫 글자를 낼 때까지 기다린다. 개수만 세면 먼저 뜬 conhost를 ping으로 잘못 안다(루트와 함께 죽는다).
        let mut out = child.stdout.take().unwrap();
        out.read_exact(&mut [0u8; 1]).unwrap();
        let tree = process_tree(root).unwrap();
        assert!(tree.len() >= 2, "자손을 찾지 못했어요: {tree:?}");
        assert!(any_alive(&tree));
        // 루트만 죽이면 자손(ping)은 남는다: 그래서 자손까지 봐야 한다.
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(any_alive(&tree), "루트가 죽어도 자손이 남아 있으면 살아 있다고 봐야 한다");
        for pid in &tree[1..] {
            let _ = std::process::Command::new("taskkill").args(["/F", "/T", "/PID", &pid.to_string()]).output();
        }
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
    #[test]
    fn pinned_sessions_are_counted_per_account_and_unlinked_panes_separately() {
        let row = |a: Option<&str>, running: bool, pane: bool| (a.map(str::to_string), running, pane);
        let rows = [
            row(Some("Me@x.com"), true, true),
            row(Some("me@x.com"), true, true),
            row(Some("work@x.com"), true, true), // 지금 기본 로그인과 같은 고정은 기본 쪽 수에 든다
            row(None, true, true),
            row(Some("me@x.com"), false, true), // 중계가 끊긴 세션은 고정 수가 아니라 끊김 수
            row(None, false, false),            // 기록된 pane도 없으면 세지 않는다
        ];
        let (pinned, unlinked) = count_pinned(&rows, Some("WORK@x.com"));
        assert_eq!(pinned, vec![PinnedCount { email: "me@x.com".into(), count: 2 }]);
        assert_eq!(unlinked, 1);
    }

    use super::*;

    #[test]
    fn an_auto_plan_is_cancelled_when_anything_it_relied_on_changed() {
        let plan = AutoPlan { from: "a@x.com".into(), target: "b@x.com".into() };
        let hit = rates::RateLimits {
            five_hour: Some(crate::events::Window { used_percentage: 100.0, resets_at: 9 }),
            ..Default::default()
        };
        let low = rates::RateLimits {
            five_hour: Some(crate::events::Window { used_percentage: 3.0, resets_at: 99 }),
            ..Default::default()
        };
        assert_eq!(auto_still_valid(true, false, true, Some("A@x.com"), &plan, Some(&hit), Some(5.0)), Ok(()));
        assert!(auto_still_valid(false, false, true, Some("a@x.com"), &plan, Some(&hit), None).is_err(), "설정 꺼짐");
        assert!(auto_still_valid(true, false, true, Some("c@x.com"), &plan, Some(&hit), None).is_err(), "계정 바뀜");
        assert!(auto_still_valid(true, false, true, None, &plan, Some(&hit), None).is_err(), "로그아웃");
        assert!(auto_still_valid(true, true, true, Some("a@x.com"), &plan, Some(&hit), None).is_err(), "대상 잠시 뺌");
        assert!(auto_still_valid(true, false, false, Some("a@x.com"), &plan, Some(&hit), None).is_err(), "대상 손상");
        assert!(auto_still_valid(true, false, true, Some("a@x.com"), &plan, Some(&low), None).is_err(), "한도 초기화");
        assert!(auto_still_valid(true, false, true, Some("a@x.com"), &plan, None, None).is_err(), "한도 모름");
        assert!(auto_still_valid(true, false, true, Some("a@x.com"), &plan, Some(&hit), Some(100.0)).is_err(), "대상도 한도");
        let p = Pending::default();
        g(&p.plans).insert("s".into(), "b@x.com".into());
        assert!(insert_auto_plan(&p, "t2", "z", plan.clone()));
        assert!(!remove_plan_if(&p, "t2", "z", "other"));
        assert!(remove_plan_if(&p, "t2", "z", "b@x.com") && auto_plan("t2", "z", "b@x.com").is_none());
        // 실행권은 예약이 그대로일 때만 얻고, 얻은 뒤에는 취소를 거절한다.
        g(&p.plans).insert("z".into(), "b@x.com".into());
        assert!(claim(&p, "z", "other").is_none());
        let flag = claim(&p, "z", "b@x.com").expect("예약 그대로");
        assert!(claim(&p, "z", "b@x.com").is_none(), "두 번 얻지 못함");
        assert!(cancel_plan(&p, "t2", "z").is_err());
        drop(flag);
        assert!(cancel_plan(&p, "t2", "z").is_ok() && claim(&p, "z", "b@x.com").is_none());
    }

    #[test]
    fn an_auto_plan_is_inserted_only_into_an_empty_slot_and_is_forgotten_on_manual_action() {
        let p = Pending::default();
        let plan = |t: &str| AutoPlan { from: "a".into(), target: t.into() };
        g(&p.plans).insert("s1".into(), "manual".into());
        assert!(!insert_auto_plan(&p, "test", "s1", plan("b")), "사용자 예약을 덮지 않는다");
        assert_eq!(g(&p.plans)["s1"], "manual");
        g(&p.running).insert("s2".into());
        assert!(!insert_auto_plan(&p, "test", "s2", plan("b")));
        assert!(insert_auto_plan(&p, "test", "s3", plan("b")));
        assert!(auto_plan("test", "s3", "b").is_some() && auto_plan("test", "s3", "c").is_none());
        forget_auto_plan("test", "s3");
        assert!(auto_plan("test", "s3", "b").is_none());
    }

    #[test]
    fn a_session_without_hook_signal_counts_as_resting_only_after_its_output_stays_quiet() {
        assert_eq!(classify(None, false, Some(5_000)), Idle::Unknown);
        assert_eq!(classify(None, false, None), Idle::Unknown);
        assert_eq!(classify(None, false, Some(QUIET_MS)), Idle::Fresh);
        // 훅이 일하는 중이라고 알리면 조용해도 일하는 중이다.
        assert_eq!(classify(Some(Some(Live::Working)), true, Some(QUIET_MS * 9)), Idle::Busy);
    }
}
