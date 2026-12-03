//! `Host`의 실제 구현. Tauri 앱 상태에서 세션·프로젝트·훅 상태를 읽고 입력을 쓴다.

use super::app_api::{Host, ProjectRow, SessionRow, auto_name};
use crate::agent::Agent;
use crate::events::Live;
use crate::session::{Activity, Sessions, Snapshot};
use crate::workspace::Workspace;
use crate::{HookStates, start_session};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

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
        map.get(id).and_then(|e| e.live.clone())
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

    fn start_hidden(&self, project_id: &str, agent: Agent) -> Result<String, String> {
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
                ws.begin_session(project_id, &auto_name(agent), &shell, agent, "", "")?;
            drop(ws);
            match repo {
                None => session.id,
                // worktree 방식이면 느린 git은 작업 공간 잠금 밖에서 한다(화면 명령과 같은 순서).
                Some(repo) => {
                    let made = crate::session_worktree::add(&repo, &session.id);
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
                if let Some(cleanup) = cleanup.flatten() {
                    cleanup.run();
                }
                if let Some(pane) = pane.flatten() {
                    pane.run();
                }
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
        Ok(id)
    }
}
