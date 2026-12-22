//! `Host`의 실제 구현. Tauri 앱 상태에서 세션·프로젝트·훅 상태를 읽고 입력을 쓴다.

use super::app_api::{Control, Host, ProjectRow, SessionRow, auto_name};
use super::delegate::QueueView;
use crate::agent::Agent;
use crate::events::Live;
use crate::session::{Activity, Sessions, Snapshot};
use crate::workspace::Workspace;
use crate::{HookStates, start_session};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

/// 화면 없이 띄우는 세션의 터미널 크기. 화면이 붙으면 그때 맞춰진다.
const HIDDEN_COLS: u16 = 120;
const HIDDEN_ROWS: u16 = 32;

pub struct AppHost {
    app: AppHandle,
    /// 데이터 폴더(기록 파일 위치).
    dir: PathBuf,
}

impl AppHost {
    pub fn new(app: AppHandle, dir: PathBuf) -> Self {
        AppHost { app, dir }
    }
}

impl Host for AppHost {
    fn rows(&self) -> Vec<SessionRow> {
        let workspace = self.app.state::<Mutex<Workspace>>();
        let Ok(ws) = workspace.lock() else {
            return Vec::new();
        };
        let state = ws.store.state();
        let panes = state.layout.as_ref().map(|n| n.pane_sessions()).unwrap_or_default();
        state
            .sessions
            .iter()
            .map(|s| {
                let project = state.projects.iter().find(|p| p.id == s.project_id);
                let place = panes
                    .iter()
                    .position(|p| p.as_deref() == Some(s.id.as_str()))
                    .map_or_else(|| "숨김".to_string(), |i| format!("{}번 패널", i + 1));
                SessionRow {
                    id: s.id.clone(),
                    project_id: s.project_id.clone(),
                    name: s.name.clone(),
                    project: project.map(|p| p.name.clone()).unwrap_or_default(),
                    project_path: project.map(|p| p.path.clone()).unwrap_or_default(),
                    agent: s.agent,
                    shell: s.shell.clone(),
                    place,
                    group: state.groups.iter().find(|g| g.members.contains(&s.id)).map(|g| g.id.clone()),
                    group_name: state.groups.iter().find(|g| g.members.contains(&s.id)).map(|g| g.name.clone()),
                }
            })
            .collect()
    }

    fn projects(&self) -> Vec<ProjectRow> {
        let workspace = self.app.state::<Mutex<Workspace>>();
        let Ok(ws) = workspace.lock() else {
            return Vec::new();
        };
        ws.store
            .state()
            .projects
            .iter()
            .map(|p| ProjectRow {
                id: p.id.clone(),
                name: p.name.clone(),
                path: p.path.clone(),
            })
            .collect()
    }

    fn hook(&self, id: &str) -> Option<Live> {
        let states = self.app.state::<Arc<HookStates>>();
        let map = states.states.lock().ok()?;
        let live = map.get(id).and_then(|e| e.live.clone());
        // 이번 실행에서 Claude가 막 떴고(`SessionStart`) 아직 아무 훅도 없으면 입력을 기다리는 중이다.
        // 워크플로 세션은 첫 지시 없이 뜨므로, 이것이 없으면 사람이 한 번 입력하기 전까지 handoff가 막힌다.
        // `SessionEnd`가 오면 `started`에서 지워 셸만 남은 세션에는 보내지 않는다.
        if live.is_none() && map.contains_key(id) && states.started.lock().ok()?.contains_key(id) {
            return Some(Live::Done);
        }
        live
    }

    fn snapshot(&self, id: &str) -> Option<Snapshot> {
        self.app.state::<Sessions>().snapshot(id).ok()
    }

    /// 출력 버퍼를 복사하지 않는 조회(기다리는 동안 자주 부른다).
    fn activity(&self, id: &str) -> Option<Activity> {
        self.app.state::<Sessions>().activity(id).ok()
    }

    fn write(&self, id: &str, run: u64, data: Vec<u8>) -> Result<(), String> {
        // 화면 번호 0은 화면이 아닌 쪽에서 보내는 입력이다(승인 단추와 같다).
        self.app.state::<Sessions>().write(id, run, 0, data)
    }

    fn log_send(&self, caller: Option<&str>, target: &str, text: &str) {
        // 대상 화면에 Codex 배너가 보이면 버전도 남긴다(표식이 버전에 따라 달라질 수 있어서).
        let version = self.snapshot(target).and_then(|s| {
            super::log::codex_version(&super::screen::render(&s.bytes, s.cols, s.rows, 200))
        });
        let time_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        super::log::append(
            &self.dir,
            &super::log::LogEntry {
                time_secs,
                caller,
                target,
                text,
                version: version.as_deref(),
            },
        );
    }

    fn queue_changed(&self, id: &str, queue: &QueueView) {
        let _ = self.app.emit("queue-changed", serde_json::json!({"id": id, "items": queue.items, "error": queue.error, "rev": queue.rev, "held": queue.held}));
    }

    fn data_dir(&self) -> Option<PathBuf> {
        Some(self.dir.clone())
    }

    fn runs_changed(&self) {
        crate::wf_cmd::emit_runs(&self.app);
    }

    fn start_hidden(&self, project_id: &str, agent: Agent, prompt: &str) -> Result<(String, u64), String> {
        let id = {
            let workspace = self.app.state::<Mutex<Workspace>>();
            let mut ws = workspace
                .lock()
                .map_err(|_| "저장 상태를 쓸 수 없어요".to_string())?;
            let shell = ws
                .store
                .state()
                .projects
                .iter()
                .find(|p| p.id == project_id)
                .map(|p| p.default_shell.clone())
                .ok_or("프로젝트가 없어요")?;
            let (session, repo) =
                ws.begin_session(project_id, &auto_name(agent), &shell, agent, "", prompt)?;
            drop(ws);
            match repo {
                None => session.id,
                // worktree 방식이면 느린 git은 작업 공간 잠금 밖에서 한다(화면 명령과 같은 순서).
                Some(repo) => {
                    let made = crate::session_worktree::add(&repo, &session.id, &session.shell);
                    workspace
                        .lock()
                        .map_err(|_| "저장 상태를 쓸 수 없어요".to_string())?
                        .finish_session(session, &repo, made)?
                        .id
                }
            }
        };
        let started = match start_session(&self.app, &id, HIDDEN_COLS, HIDDEN_ROWS) {
            Ok(started) => started,
            Err(error) => {
                // 시작하지 못한 세션 기록이 사이드바에 남지 않게 지운다.
                // 만든 작업 폴더(worktree)도 잠금 밖에서 함께 정리한다(기록만 지우면 폴더와 브랜치가 남는다).
                let (cleanup, pane) = self
                    .app
                    .state::<Mutex<Workspace>>()
                    .lock()
                    .ok()
                    .map(|mut ws| {
                        let cleanup = ws.worktree_cleanup(&id);
                        let pane = ws.tmux_cleanup(&id); // WSL이면 만들다 만 tmux pane도 닫는다
                        let _ = ws.store.remove_session(&id);
                        ws.forget(&id);
                        (cleanup, pane)
                    })
                    .unzip();
                crate::workspace::close_then_clean(pane.flatten().into_iter().collect(), cleanup.flatten().into_iter().collect());
                return Err(error);
            }
        };
        // 화면은 자기가 시작하지 않은 세션의 실행 번호를 모르므로 알려 준다(안 그러면 "시작 전"으로 보인다).
        let _ = self.app.emit(
            "session-spawned",
            serde_json::json!({"id": id, "run": started.run, "os_build": started.os_build}),
        );
        // 사이드바가 새 세션을 보이게 한다.
        let _ = self.app.emit("state-changed", ());
        Ok((id, started.run))
    }
}

/// 앱이 관리하는 제어 상태(데이터 잠금을 가진 창에만 있다).
pub type AppControl = Arc<Control<AppHost>>;

fn app_control(app: &AppHandle) -> Result<State<'_, AppControl>, String> {
    app.try_state::<AppControl>().ok_or_else(|| "이 창에서는 다음 지시를 쓸 수 없어요(다른 Lmux 창이 데이터를 쓰는 중)".to_string())
}

/// 세션의 다음 지시 대기열(앱 메모리에만 있다).
#[tauri::command]
pub fn queue_list(app: AppHandle, id: String) -> Result<QueueView, String> {
    Ok(app_control(&app)?.queue_list(&id))
}

#[tauri::command]
pub fn queue_add(app: AppHandle, id: String, text: String) -> Result<QueueView, String> {
    app_control(&app)?.queue_add(&id, &text)
}

#[tauri::command]
pub fn queue_remove(app: AppHandle, id: String, item_id: u64) -> Result<QueueView, String> {
    app_control(&app)?.queue_remove(&id, item_id)
}

/// 홈의 "다음 단계 보내기": 화면은 Run 키와 단계 번호만 보낸다. 대상 세션·본문은 현재 Run 상태로 다시 계산한다(상태가 바뀌었으면 거절).
/// 세션이 쉬는 중일 때만 보낸다(`lmuxctl send`와 같은 상태 검사). 본문은 `control.log`에 남기지 않는다. 사람이 버튼을 눌렀을 때만 부른다(자동 전송 없음).
#[tauri::command(async)]
pub fn wf_send(app: AppHandle, key: String, no: usize, round: u32) -> Result<(), String> {
    use super::api::ApiError;
    let dir = app.state::<crate::wf_cmd::WfDir>();
    // 읽기만 한다. 작업 공간 잠금을 풀고 나서 Run 저장 잠금을 잡고, 둘 다 풀고 돌아온다.
    // 조회 오류는 다른 Run으로 넘어가지 않고 전송 거절로 처리한다.
    let read = || -> Result<HomeState, String> {
        let (sessions, groups) = {
            let ws = app.state::<Mutex<Workspace>>();
            let ws = ws.lock().map_err(|_| "저장 상태를 읽을 수 없어요".to_string())?;
            let st = ws.store.state();
            let sessions = st.sessions.iter().map(|s| (s.id.clone(), s.shell.clone())).collect();
            let groups = st.groups.iter().map(|g| (g.id.clone(), g.members.clone())).collect();
            (sessions, groups)
        };
        let runs = crate::wf_store::run_list(&dir.0, |_| true, false)?;
        Ok(HomeState { runs, sessions, groups })
    };
    let now = read()?;
    let stamp = crate::workflow::plan_home_send(&now.runs, &key, no, round, &now.sessions, &now.groups)?;
    // 대상이 쉬는 것을 확인한 뒤, 첫 쓰기 직전에 최신 상태로 한 번 더 확인한다.
    let gate = || {
        let now = read().map_err(|m| ApiError::new(500, m))?;
        crate::workflow::recheck_home_send(&stamp, &now.runs, &now.sessions, &now.groups).map_err(|m| ApiError::new(409, m))
    };
    app_control(&app)?.send_gated(&stamp.id, &stamp.text, &gate).map_err(|e| e.message)
}

/// 홈 전송이 판단에 쓰는 지금 상태.
struct HomeState {
    runs: Vec<crate::workflow::Run>,
    sessions: Vec<(String, String)>,
    groups: Vec<(String, Vec<String>)>,
}

/// 화면에서 사람이 세션에 입력했다(`session_write`). 자동 전송이 쓰다 만 글 뒤에 붙지 않게 기록한다.
pub fn note_input(app: &AppHandle, id: &str, run: u64, data: &[u8]) {
    if let Some(control) = app.try_state::<AppControl>() {
        control.note_input(id, run, data);
    }
}

/// 사람이 Claude의 응답을 중단했다. 상태를 바꾸기 전에 부른다.
pub fn note_interrupt(app: &AppHandle, id: &str) {
    if let Some(control) = app.try_state::<AppControl>() {
        control.note_interrupt(id);
    }
}

/// Claude 훅 이벤트를 받았다(작업 시작 판정용).
pub fn note_hook(app: &AppHandle, id: &str, hook: &str) {
    if let Some(control) = app.try_state::<AppControl>() {
        control.note_hook(id, hook);
    }
}
