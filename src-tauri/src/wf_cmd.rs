//! 워크플로·Run·옵시디언 Tauri 명령. 규칙은 `workflow.rs`·`wf_store.rs`·`vault.rs`에 있고 여기는 연결만 한다.
//! 로그·오류 문구에 노트 원문·지시문 본문을 쓰지 않는다.

use crate::chat::flow;
use crate::vault::{self, Entry, Lesson, Note};
use crate::wf_store;
use crate::workflow::{self, Run, SessionFacts, Workflow};
use crate::workspace::Workspace;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

/// 앱 데이터 폴더(`LMUX_DATA_DIR` 우선, Workspace와 같은 폴더).
pub struct WfDir(pub PathBuf);

type Shared<'a> = State<'a, Mutex<Workspace>>;

/// 화면이 `lmux-runs`를 받아 홈을 다시 그린다(내용 없음).
pub fn emit_runs(app: &AppHandle) {
    let _ = app.emit("lmux-runs", ());
    crate::chat::runs_changed(app);
}

/// 살아 있는 묶음(`g:`)·세션(`s:`) 키.
fn live_keys(ws: &Workspace) -> HashSet<String> {
    let s = ws.store.state();
    s.groups.iter().map(|g| format!("g:{}", g.id)).chain(s.sessions.iter().map(|x| format!("s:{}", x.id))).collect()
}

/// 진행을 맡은 세션이나 묶음이 아직 있는지.
pub(crate) fn ensure_live(workspace: &Shared<'_>, key: &str) -> Result<(), String> {
    let ws = workspace.lock().map_err(|_| LOCK_ERR.to_string())?;
    if live_keys(&ws).contains(key) { Ok(()) } else { Err("이 워크플로를 맡은 세션이 지워졌어요".into()) }
}

/// 규칙 전달 범위(프로젝트 id → 전달할 프로젝트 이름). 못 찾으면 오류, 이름이 겹치면 `None`.
fn delivery_scope(ws: &Workspace, project_id: &str) -> Result<Option<String>, String> {
    let list: Vec<(String, String)> = ws.store.state().projects.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
    vault::delivery_scope(&list, project_id)
}

const LOCK_ERR: &str = "저장 상태를 읽을 수 없어요";
const READONLY_ERR: &str = "다른 Lmux 창이 같은 데이터를 쓰고 있거나 저장할 수 없는 상태라서 이 창에서는 바꿀 수 없어요";

/// 읽기 전용(두 번째 인스턴스 등)이면 설정·Run·규칙 변경을 거절한다.
pub(crate) fn ensure_writable(workspace: &Shared<'_>) -> Result<(), String> {
    if workspace.lock().map_err(|_| LOCK_ERR.to_string())?.store.writable() { Ok(()) } else { Err(READONLY_ERR.into()) }
}

#[tauri::command(async)]
pub fn workflow_list(dir: State<'_, WfDir>) -> Result<Vec<Workflow>, String> {
    wf_store::workflow_list(&dir.0)
}

#[tauri::command(async)]
pub fn workflow_save(dir: State<'_, WfDir>, workspace: Shared<'_>, workflow: Workflow) -> Result<Vec<Workflow>, String> {
    // `run_start`와 같은 Workspace 잠금 안에서 저장한다(검증한 워크플로와 저장되는 워크플로가 갈라지지 않게).
    let ws = workspace.lock().map_err(|_| LOCK_ERR.to_string())?;
    if !ws.store.writable() {
        return Err(READONLY_ERR.into());
    }
    wf_store::workflow_save(&dir.0, workflow)
}

#[tauri::command(async)]
pub fn workflow_delete(dir: State<'_, WfDir>, workspace: Shared<'_>, id: String) -> Result<Vec<Workflow>, String> {
    let ws = workspace.lock().map_err(|_| LOCK_ERR.to_string())?;
    if !ws.store.writable() {
        return Err(READONLY_ERR.into());
    }
    wf_store::workflow_delete(&dir.0, &id)
}

#[tauri::command(async)]
pub fn run_list(app: AppHandle, dir: State<'_, WfDir>, workspace: Shared<'_>) -> Result<Vec<Run>, String> {
    let dropped = std::cell::Cell::new(false);
    let runs = {
        // 살아 있는 키 확인과 정리를 같은 잠금 안에서 한다(그 사이 `run_start`가 끼어들어 새 Run이 지워지지 않게).
        let ws = workspace.lock().map_err(|_| LOCK_ERR.to_string())?;
        let live = live_keys(&ws);
        // 생존 키가 비었는데 Run이 있으면 손상 복구일 수 있어 지우지 않고 목록에서만 뺀다.
        let prune = ws.store.runs_prunable() && !live.is_empty();
        let keep = |k: &str| {
            let alive = live.contains(k);
            dropped.set(dropped.get() || (prune && !alive));
            alive
        };
        wf_store::run_list(&dir.0, keep, prune)?
    };
    // 지운 진행에 이어져 있던 대화방도 정리한다.
    if dropped.get() {
        crate::chat::runs_changed(&app);
    }
    Ok(runs)
}

#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
pub fn run_start(
    app: AppHandle,
    dir: State<'_, WfDir>,
    workspace: Shared<'_>,
    key: String,
    workflow_id: String,
    project_id: String,
    sessions: Vec<String>,
    lessons_on: bool,
    // 대화방에서 시작하면 단계 id → 담당 봇. 그 봇의 에이전트·모델·스킬·지침으로 진행한다.
    owners: Option<HashMap<String, String>>,
) -> Result<Run, String> {
    let owners = owners.unwrap_or_default();
    let bots = if owners.is_empty() { Vec::new() } else { app.state::<Arc<crate::chat::Hub>>().bots()? };
    // 검증과 Run 저장을 같은 잠금 안에서 한다(`run_list` 정리와 겹치지 않게).
    let run = {
        let ws = workspace.lock().map_err(|_| LOCK_ERR.to_string())?;
        if !ws.store.writable() {
            return Err(READONLY_ERR.into());
        }
        if !live_keys(&ws).contains(&key) {
            return Err("시작할 묶음 또는 세션을 찾을 수 없어요".into());
        }
        let state = ws.store.state();
        if !state.projects.iter().any(|p| p.id == project_id) {
            return Err("프로젝트가 없어요".into());
        }
        let wf = wf_store::workflow_list(&dir.0)?
            .into_iter()
            .find(|w| w.id == workflow_id)
            .ok_or("워크플로가 없어요")?;
        let wf = flow::with_owners(&wf, &owners, &bots)?;
        let facts: Vec<SessionFacts> = state
            .sessions
            .iter()
            .map(|s| SessionFacts {
                id: s.id.clone(),
                project_id: s.project_id.clone(),
                agent: format!("{:?}", s.agent).to_lowercase(),
                model: s.model.clone(),
                account: s.account.clone().unwrap_or_default(),
                readonly: s.readonly,
            })
            .collect();
        let members: Option<Vec<String>> =
            key.strip_prefix("g:").and_then(|g| state.groups.iter().find(|x| x.id == g)).map(|g| g.members.clone());
        workflow::check_start(&key, &wf, &project_id, &sessions, &facts, members.as_deref())?;
        // 봇의 지침은 단계 지시의 길이 제한과 따로라서 검증한 뒤에 붙이고, 한 번에 저장한다.
        let mut run = workflow::new_run(&key, &wf, &project_id, sessions, lessons_on, wf_store::now_ms())?;
        flow::add_rules(&mut run, &owners, &bots)?;
        wf_store::run_add(&dir.0, run)?
    };
    emit_runs(&app);
    Ok(run)
}

#[tauri::command(async)]
pub fn run_remove(app: AppHandle, dir: State<'_, WfDir>, workspace: Shared<'_>, key: String) -> Result<(), String> {
    ensure_writable(&workspace)?;
    wf_store::run_remove(&dir.0, &key)?;
    emit_runs(&app);
    Ok(())
}

/// 홈의 "확인 후 다음으로": 사용자 확인 단계(`no`는 1부터)를 완료로 기록한다. 에이전트 단계는 에이전트가 `step`으로 알리므로 거절한다.
#[tauri::command(async)]
pub fn run_confirm(app: AppHandle, dir: State<'_, WfDir>, workspace: Shared<'_>, key: String, no: usize, round: u32) -> Result<String, String> {
    ensure_writable(&workspace)?;
    confirm(&app, &dir.0, &key, no, round, None)
}

/// 사용자 확인 단계를 마친다. `started`를 주면 그때 시작한 진행일 때만 받는다(같은 키로 다시 시작한 것과 섞이지 않게).
pub(crate) fn confirm(app: &AppHandle, dir: &std::path::Path, key: &str, no: usize, round: u32, started: Option<u64>) -> Result<String, String> {
    let now = wf_store::now_ms();
    let outcome = wf_store::with_runs(dir, |runs| {
        let run = runs.iter_mut().find(|r| r.key == key && started.is_none_or(|s| s == r.started_at)).ok_or("진행 중인 워크플로를 찾을 수 없어요")?;
        workflow::confirm_step(run, no, round, now)
    })?;
    emit_runs(app);
    Ok(outcome)
}

/// 최대 회차에 걸려 멈춘 진행을 푼다. `more`면 한 번 더 반복, 아니면 지금 결과로 넘어간다. 사람이 홈에서 누를 때만 부른다.
#[tauri::command(async)]
pub fn run_release(app: AppHandle, dir: State<'_, WfDir>, workspace: Shared<'_>, key: String, round: u32, more: bool) -> Result<workflow::Released, String> {
    ensure_writable(&workspace)?;
    let now = wf_store::now_ms();
    let out = wf_store::with_runs(&dir.0, |runs| {
        let run = runs.iter_mut().find(|r| r.key == key).ok_or("진행 중인 워크플로를 찾을 수 없어요")?;
        workflow::release_hold(run, round, more, now)
    })?;
    emit_runs(&app);
    Ok(out)
}

/// 승인된 규칙 한 줄씩(`lessonsOn`이고 보관함이 설정돼 있고 프로젝트를 확인했을 때만). 오류는 규칙 없음으로 본다.
/// `project`가 `None`이면 전체 범위 규칙만(이름이 같은 프로젝트가 둘 이상일 때).
fn rules_for(dir: &std::path::Path, run: &Run, project: Option<&str>) -> Vec<String> {
    if !run.lessons_on {
        return Vec::new();
    }
    vault::get_root(dir)
        .and_then(|root| vault::lessons_for_delivery(dir, &root, project).ok())
        .map(|l| l.iter().map(vault::rule_line).collect())
        .unwrap_or_default()
}

/// 시작 지시문(`workflow::brief`)을 돌려준다. 길이는 `MAX_BRIEF` 이하. 첫 지시 전달은 폐지해(D142) 지금 화면은 부르지 않는다.
#[tauri::command(async)]
pub fn run_brief(dir: State<'_, WfDir>, workspace: Shared<'_>, key: String) -> Result<String, String> {
    let run = wf_store::find_run(&dir.0, &key)?.ok_or("진행 중인 워크플로를 찾을 수 없어요")?;
    // 프로젝트를 확인하지 못하면 규칙 없이(전달 차단) 지시문만 만든다.
    let scope = {
        let ws = workspace.lock().map_err(|_| LOCK_ERR.to_string())?;
        delivery_scope(&ws, &run.project_id)
    };
    let rules = match scope {
        Ok(p) => rules_for(&dir.0, &run, p.as_deref()),
        Err(_) => Vec::new(),
    };
    Ok(workflow::brief(&run.workflow, &rules))
}

// ---------- 옵시디언 ----------

#[derive(Serialize)]
pub struct VaultInfo {
    pub root: Option<String>,
    pub installed: bool,
}

#[derive(Serialize)]
pub struct VaultRoot {
    pub root: String,
}

fn root_of(dir: &State<'_, WfDir>) -> Result<PathBuf, String> {
    vault::get_root(&dir.0).ok_or_else(|| "보관함 경로를 먼저 지정해 주세요".to_string())
}

#[tauri::command(async)]
pub fn vault_get(dir: State<'_, WfDir>) -> VaultInfo {
    VaultInfo { root: vault::get_root(&dir.0).map(|p| p.to_string_lossy().into_owned()), installed: vault::installed() }
}

#[tauri::command(async)]
pub fn vault_set_root(dir: State<'_, WfDir>, workspace: Shared<'_>, path: String) -> Result<VaultRoot, String> {
    ensure_writable(&workspace)?;
    vault::set_root(&dir.0, &path).map(|root| VaultRoot { root })
}

#[tauri::command(async)]
pub fn vault_list(wf: State<'_, WfDir>, dir: String) -> Result<Vec<Entry>, String> {
    vault::list(&root_of(&wf)?, &dir)
}

#[tauri::command(async)]
pub fn vault_read(dir: State<'_, WfDir>, rel: String) -> Result<Note, String> {
    vault::read(&root_of(&dir)?, &rel)
}

#[tauri::command(async)]
pub fn vault_write_note(dir: State<'_, WfDir>, workspace: Shared<'_>, root: String, rel: String, text: String, expected_hash: String) -> Result<String, String> {
    ensure_writable(&workspace)?;
    vault::save(&dir.0, &root, &rel, &text, &expected_hash)
}

#[tauri::command(async)]
pub fn vault_resolve_link(dir: State<'_, WfDir>, from_rel: String, link: String) -> Result<Option<String>, String> {
    vault::resolve_link(&root_of(&dir)?, &from_rel, &link)
}

#[tauri::command(async)]
pub fn lessons_list(dir: State<'_, WfDir>, project: String) -> Result<Vec<Lesson>, String> {
    vault::lessons_list(&dir.0, &root_of(&dir)?, &project)
}

#[tauri::command(async)]
/// 설정 화면용(빈 이름은 전체 목록). 에이전트 전달에는 쓰지 않는다(`vault::lessons_for_delivery`).
pub fn lessons_active(dir: State<'_, WfDir>, project: String) -> Result<Vec<Lesson>, String> {
    vault::lessons_active(&dir.0, &root_of(&dir)?, &project)
}

#[tauri::command(async)]
pub fn lesson_approve(dir: State<'_, WfDir>, workspace: Shared<'_>, id: String, expected_hash: String) -> Result<(), String> {
    ensure_writable(&workspace)?;
    vault::lesson_approve(&dir.0, &root_of(&dir)?, &id, &expected_hash)
}

#[tauri::command(async)]
pub fn lesson_revoke(dir: State<'_, WfDir>, workspace: Shared<'_>, id: String) -> Result<(), String> {
    ensure_writable(&workspace)?;
    vault::lesson_revoke(&dir.0, &id)
}
