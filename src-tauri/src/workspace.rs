//! 저장한 기록으로 세션을 어떻게 띄울지 정한다.

use crate::agent::{Agent, command_line_with, resume_line_with};
use crate::hooks;
use crate::session_worktree;
use crate::shell;
use crate::store::{SessionRecord, Store};
use crate::wsl_tmux;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// cmd의 명령 줄 한도(8191자) 안에 들어가는 길이.
const MAX_PROMPT: usize = 4000;

#[derive(Debug)]
pub struct Launch {
    pub shell: String,
    pub cwd: String,
    /// 셸이 뜬 뒤 입력할 명령 줄.
    pub startup: Option<String>,
    /// `startup`이 이어받는 대화 ID(이어받지 않으면 None).
    pub resume: Option<String>,
    /// WSL 세션을 tmux pane에 매다는 계획. tmux·socat이 없으면 쓰지 않고 예전 방식(`startup`)으로 띄운다.
    pub tmux: Option<TmuxPlan>,
}

/// WSL 세션이 붙을 tmux pane. 만들기·연결은 작업 공간 잠금 밖(`start_session`)에서 한다.
#[derive(Debug, Clone)]
pub struct TmuxPlan {
    pub distro: String,
    pub session_id: String,
    pub session_name: String,
    /// pane의 소유 표시(`@lmux`). 서로 다른 데이터 폴더의 같은 세션 번호가 섞이지 않게 데이터 폴더 표식을 포함한다.
    pub owner: String,
    /// 이미 만든 pane. 없으면 새로 만든다.
    #[allow(dead_code)]
    pub pane_id: Option<String>,
    /// pane의 셸이 시작할 WSL 경로.
    pub workdir: String,
    /// 새 pane에만 입력하는 에이전트 명령(이미 도는 pane에 다시 입력하지 않는다).
    pub startup: Option<String>,
    /// pipe-pane 중계 소켓(WSL 경로).
    pub sock: String,
}

/// 닫을 tmux pane 하나. 기록을 지운 뒤 작업 공간 잠금 밖에서 `run`한다(wsl.exe 호출이 느릴 수 있다).
pub struct TmuxCleanup {
    pub distro: String,
    pub pane_id: String,
    pub sock: String,
    /// 이 pane의 주인(Lmux 세션 id). 번호가 재사용된 남의 pane을 닫지 않으려고 확인한다.
    pub owner: String,
}

impl TmuxCleanup {
    /// pane을 닫고 중계 소켓을 지운다. 그 세션의 마지막 pane이면 tmux 세션도 함께 사라진다. 실패를 알려 준다
    /// (계정 전환·작업 폴더 삭제처럼 옛 프로세스가 남으면 안 되는 곳).
    pub fn run_checked(self) -> Result<(), String> {
        wsl_tmux::remove_pane(&self.distro, &self.pane_id, &self.sock, &self.owner)
    }
}

/// 지울 작업 폴더 하나. `run`은 잃을 것이 없을 때만 지운다(`session_worktree::remove_if_clean`).
pub struct WorktreeCleanup {
    repo: PathBuf,
    dir: PathBuf,
    session_id: String,
    shell: String,
}

impl WorktreeCleanup {
    pub fn run(self) -> bool {
        session_worktree::remove_if_clean(&self.repo, &self.dir, &self.session_id, &self.shell)
    }
}

/// 세션을 지운 뒤 정리: tmux pane을 **먼저** 닫고, 모두 닫혔을 때만 작업 폴더를 지운다.
/// pane 안의 에이전트가 살아 있으면 확인(깨끗함)과 삭제 사이에 파일을 쓸 수 있어서다(닫지 못하면 폴더를 남긴다).
pub fn close_then_clean(panes: Vec<TmuxCleanup>, cleanups: Vec<WorktreeCleanup>) {
    let mut closed = true;
    for pane in panes {
        closed &= pane.run_checked().is_ok();
    }
    if closed {
        for cleanup in cleanups {
            cleanup.run();
        }
    }
}

pub struct Workspace {
    pub store: Store,
    pub warning: Option<String>,
    /// 아직 시작하지 않은 세션의 첫 지시. 저장하지 않는다.
    prompts: HashMap<String, String>,
    /// 훅 설정 파일을 보관하는 디렉터리.
    pub hooks_dir: PathBuf,
    /// 워크플로 규칙(시스템 지침) 파일 폴더. 앱 데이터 폴더 안이라 프로젝트 폴더를 건드리지 않는다. 다시 시작해도 남는다.
    rules_dir: PathBuf,
    /// 세션별 훅 토큰. HookServer에 등록된 것과 일치해야 한다.
    tokens: HashMap<String, String>,
    /// 훅 토큰을 만드는 이 데이터 폴더의 비밀값. 앱을 다시 켜도 같아서 토큰도 같다(살아 있는 claude가 쥔 옛 설정이 계속 통한다).
    hook_secret: String,
    /// 이 데이터 폴더의 짧은 표식(경로의 해시). tmux 세션 이름과 소유 표시에 들어간다.
    instance: String,
}

impl Workspace {
    pub fn open(dir: &Path) -> Workspace {
        let (mut store, warning) = Store::open(dir);
        // 손상 복구로 카운터가 되돌아가도 옛 Run 키와 새 id가 겹치지 않게 한다.
        store.raise_next_id(crate::wf_store::max_run_id(dir).saturating_add(1));
        let hooks_dir = dir.join("hooks");
        // 데이터 잠금을 가진 인스턴스만 이전 실행의 설정 파일을 정리한다.
        // 잠금을 갖지 못하면 다른 인스턴스의 훅 파일을 건드리지 않는다.
        if store.owns_lock() {
            hooks::remove_all(&hooks_dir);
        }
        Workspace {
            store,
            warning,
            prompts: HashMap::new(),
            hooks_dir,
            rules_dir: dir.join("wf-rules"),
            tokens: HashMap::new(),
            hook_secret: load_hook_secret(dir),
            instance: instance_id(dir),
        }
    }

    /// tmux 이름·소켓에 쓰는 범위. 데이터 폴더마다 다르다(개발·시험용 데이터 폴더가 같은 번호를 발급해도 섞이지 않는다).
    fn scope(&self, project_id: &str) -> String {
        format!("{}-{project_id}", self.instance)
    }

    fn owner(&self, session_id: &str) -> String {
        format!("{}-{session_id}", self.instance)
    }

    /// 1단계(작업 공간 잠금 안): 세션 기록을 만든다. worktree 방식이면 git으로 폴더를 만들어야 할
    /// 저장소 경로를 함께 돌려준다. 느린 git 실행은 잠금 밖에서 하도록 나눈 것이다(`finish_session`).
    pub fn begin_session(
        &mut self,
        project_id: &str,
        name: &str,
        shell_id: &str,
        agent: Agent,
        custom_command: &str,
        prompt: &str,
    ) -> Result<(SessionRecord, Option<PathBuf>), String> {
        shell::kind(shell_id)?;
        if prompt.chars().count() > MAX_PROMPT {
            return Err(format!("첫 지시는 {MAX_PROMPT}자까지 넣을 수 있어요"));
        }
        let worktree_repo = self
            .store
            .state()
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .filter(|p| p.worktree)
            .map(|p| PathBuf::from(&p.path));
        let session = self
            .store
            .add_session(project_id, name, shell_id, agent, custom_command)?;
        if !prompt.trim().is_empty() {
            self.prompts.insert(session.id.clone(), prompt.into());
        }
        Ok((session, worktree_repo))
    }

    /// 워크플로 세션의 규칙(시스템 지침)을 저장한다. 빈 규칙이면 아무것도 하지 않는다. 시작 때마다 이 파일을 다시 읽어 전달한다.
    pub fn set_rules(&mut self, session_id: &str, rules: &str) -> Result<(), String> {
        let rules = crate::agent::check_rules(rules)?;
        if rules.is_empty() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.rules_dir).map_err(|e| format!("규칙 폴더를 만들지 못했어요: {e}"))?;
        std::fs::write(self.rules_file(session_id), rules).map_err(|e| format!("규칙 파일을 쓰지 못했어요: {e}"))?;
        // "규칙 필요" 표시는 세션 저장 상태에 둔다: 규칙 폴더째 사라져도 남아, 규칙 파일을 못 읽으면 지침 없이 에이전트를 띄우지 않는다.
        self.store.set_session_rules_needed(session_id, true)
    }

    fn rules_file(&self, session_id: &str) -> PathBuf {
        self.rules_dir.join(format!("{session_id}.md"))
    }

    pub fn remove_rules(&self, session_id: &str) {
        let _ = std::fs::remove_file(self.rules_file(session_id));
    }

    /// 시작 명령에 넣을 규칙: Claude는 파일 경로(WSL이면 WSL 경로), Codex는 본문. 규칙이 없으면 None.
    fn rules_for_launch(&self, session_id: &str, agent: Agent, is_wsl: bool) -> Result<Option<String>, String> {
        let file = self.rules_file(session_id);
        let needed = self.store.state().sessions.iter().any(|s| s.id == session_id && s.rules_needed);
        let text = std::fs::read_to_string(&file).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        if needed && text.is_none() {
            return Err("워크플로 규칙 파일을 찾지 못했어요. 세션을 다시 만드세요".into());
        }
        Ok(match agent {
            Agent::Claude if text.is_some() => {
                let win = file.to_string_lossy().into_owned();
                Some(if is_wsl { windows_to_wsl_path(&win) } else { win })
            }
            Agent::Codex => text,
            _ => None,
        })
    }

    /// 3단계(잠금 안): `session_worktree::add`의 결과를 반영한다. 실패하면 세션과 첫 지시를 지우고,
    /// 만든 폴더를 기록하지 못했으면 그 폴더도 되돌린다(Git 정리는 잠금 밖 스레드에서).
    pub fn finish_session(
        &mut self,
        mut session: SessionRecord,
        repo: &Path,
        made: Result<PathBuf, String>,
    ) -> Result<SessionRecord, String> {
        let attached = made.and_then(|dir| {
            let text = dir.to_string_lossy().into_owned();
            self.store
                .set_session_worktree(&session.id, &text)
                .map(|()| text)
                .inspect_err(|_| {
                    // 잠금 점유를 피하려고 Git 정리를 별도 스레드에서 한다.
                    // Builder::spawn은 Result를 돌려줘 패닉이 없다. 스레드 생성
                    // 실패(매우 드문 OS 오류)이면 worktree 폴더만 남는다(수동 삭제 가능).
                    let repo = repo.to_path_buf();
                    let dir = dir.clone();
                    let id = session.id.clone();
                    let shell = session.shell.clone();
                    let _ = std::thread::Builder::new()
                        .spawn(move || {
                            session_worktree::remove_if_clean(&repo, &dir, &id, &shell);
                        });
                })
        });
        match attached {
            Ok(dir) => {
                session.worktree_path = Some(dir);
                Ok(session)
            }
            Err(e) => {
                let _ = self.store.remove_session(&session.id);
                self.prompts.remove(&session.id);
                self.remove_rules(&session.id);
                Err(e)
            }
        }
    }

    /// 세션을 만든다(세 단계를 한 번에). 화면 명령은 git을 잠금 밖에서 돌리려고 단계를 나눠 쓴다.
    #[allow(dead_code)]
    pub fn create_session(
        &mut self,
        project_id: &str,
        name: &str,
        shell_id: &str,
        agent: Agent,
        custom_command: &str,
        prompt: &str,
    ) -> Result<SessionRecord, String> {
        let (session, repo) =
            self.begin_session(project_id, name, shell_id, agent, custom_command, prompt)?;
        match repo {
            None => Ok(session),
            Some(repo) => {
                let made = session_worktree::add(&repo, &session.id, &session.shell);
                self.finish_session(session, &repo, made)
            }
        }
    }

    pub fn launch(&self, id: &str) -> Result<Launch, String> {
        if self.store.used_elsewhere() {
            // 두 창이 같은 폴더에서 에이전트를 겹쳐 띄우지 않게 한다.
            return Err("다른 Lmux 창에서 사용 중이에요. 그 창에서 세션을 열어 주세요".into());
        }
        let state = self.store.state();
        let session = state
            .sessions
            .iter()
            .find(|s| s.id == id)
            .ok_or("세션이 없어요")?;
        let project = state
            .projects
            .iter()
            .find(|p| p.id == session.project_id)
            .ok_or("프로젝트가 없어요")?;
        let prompt = self.prompts.get(id).map_or("", String::as_str);
        let is_wsl = session.shell.starts_with("wsl:");
        let settings_path = self.tokens.get(id).map(|_| {
            let win = self
                .hooks_dir
                .join(format!("{id}.json"))
                .to_string_lossy()
                .into_owned();
            if is_wsl {
                windows_to_wsl_path(&win)
            } else {
                win
            }
        });
        let kind = shell::kind(&session.shell)?;
        let rules = self.rules_for_launch(id, session.agent, is_wsl)?;
        // 저장한 대화 ID가 있으면 이어받고, 없거나 쓸 수 없으면 새 대화로 시작한다.
        let resumed = session
            .agent_session
            .as_deref()
            .and_then(|id| resume_line_with(kind, session.agent, id, settings_path.as_deref(), &session.model, session.readonly, rules.as_deref()));
        let resume = resumed.as_ref().and(session.agent_session.clone());
        let startup = resumed.or_else(|| {
            command_line_with(
                kind,
                session.agent,
                &session.custom_command,
                prompt,
                settings_path.as_deref(),
                &session.model,
                session.readonly,
                rules.as_deref(),
            )
        });
        let cwd = session
            .worktree_path
            .clone()
            .unwrap_or_else(|| project.path.clone());
        let tmux = match session.shell.strip_prefix("wsl:") {
            Some(distro) => Some(TmuxPlan {
                distro: distro.into(),
                session_id: session.id.clone(),
                // 저장해 둔 이름이 아니라 지금 규칙의 이름을 쓴다(옛 빌드가 남긴 이름·표식과 섞이지 않게).
                session_name: wsl_tmux::session_name(&self.scope(&project.id), distro),
                owner: self.owner(&session.id),
                pane_id: session.tmux_pane_id.clone(),
                workdir: project_to_wsl_path(&cwd, distro)?,
                startup: startup.clone(),
                sock: wsl_tmux::sock_path(&self.scope(&project.id), &session.id),
            }),
            None => None,
        };
        Ok(Launch {
            shell: session.shell.clone(),
            cwd,
            startup,
            resume,
            tmux,
        })
    }

    /// Claude 세션의 훅 설정 파일을 만들고 토큰을 반환한다.
    /// 반환값: (settings 파일 경로, 토큰)
    pub fn write_hook_settings(
        &mut self,
        session_id: &str,
        port: u16,
        is_wsl: bool,
        interrupt: bool,
    ) -> std::io::Result<(PathBuf, String)> {
        let token = session_token(&self.hook_secret, session_id);
        hooks::write(&self.hooks_dir, session_id, port, &token, is_wsl, interrupt)?;
        self.tokens.insert(session_id.to_string(), token.clone());
        Ok((self.hooks_dir.join(format!("{session_id}.json")), token))
    }

    /// 이 세션의 훅 설정 파일(토큰을 만든 세션만).
    pub fn hook_settings(&self, session_id: &str) -> Option<PathBuf> {
        self.tokens.get(session_id).map(|_| self.hooks_dir.join(format!("{session_id}.json")))
    }

    /// 훅 설정 파일과 토큰을 삭제한다.
    pub fn remove_hook_settings(&mut self, session_id: &str) {
        self.tokens.remove(session_id);
        hooks::remove(&self.hooks_dir, session_id);
    }

    /// 앱 종료 시 모든 훅 설정 파일을 삭제한다.
    pub fn remove_all_hook_settings(&mut self) {
        self.tokens.clear();
        hooks::remove_all(&self.hooks_dir);
    }

    /// 셸을 띄웠으면 첫 지시를 버린다. 다시 시작할 때는 에이전트만 실행한다.
    /// 훅 설정 파일은 세션이 살아 있는 동안 유지해야 하므로 여기서 지우지 않는다.
    pub fn launched(&mut self, id: &str) {
        self.prompts.remove(id);
    }

    /// 세션의 작업 폴더(worktree) 정리 정보. 기록을 지우기 **전에** 얻어 두고, 기록 삭제가 성공한 뒤
    /// 작업 공간 잠금 밖에서 `run`한다(삭제가 실패했는데 폴더만 사라지는 일과 잠금 점유를 막는다).
    pub fn worktree_cleanup(&self, session_id: &str) -> Option<WorktreeCleanup> {
        let state = self.store.state();
        let session = state.sessions.iter().find(|s| s.id == session_id)?;
        let dir = session.worktree_path.as_ref()?;
        let project = state.projects.iter().find(|p| p.id == session.project_id)?;
        Some(WorktreeCleanup {
            repo: PathBuf::from(&project.path),
            dir: PathBuf::from(dir),
            session_id: session_id.into(),
            shell: session.shell.clone(),
        })
    }

    /// 세션의 tmux pane 정리 정보. WSL이 아니거나 pane을 만든 적이 없으면 `None`.
    /// 기록을 지우기 **전에** 얻어 두고, 기록 삭제가 성공한 뒤 잠금 밖에서 `run`한다.
    pub fn tmux_cleanup(&self, session_id: &str) -> Option<TmuxCleanup> {
        let state = self.store.state();
        let session = state.sessions.iter().find(|s| s.id == session_id)?;
        Some(TmuxCleanup {
            distro: session.shell.strip_prefix("wsl:")?.into(),
            pane_id: session.tmux_pane_id.clone()?,
            sock: wsl_tmux::sock_path(&self.scope(&session.project_id), &session.id),
            owner: self.owner(&session.id),
        })
    }

    /// 크기를 맞출 pane: (배포판, tmux 세션 이름, pane 번호, 소유 표시).
    pub fn tmux_target(&self, session_id: &str) -> Option<(String, String, String, String)> {
        let state = self.store.state();
        let s = state.sessions.iter().find(|s| s.id == session_id)?;
        Some((s.shell.strip_prefix("wsl:")?.into(), s.tmux_session_name.clone()?, s.tmux_pane_id.clone()?, self.owner(&s.id)))
    }

    pub fn project_tmux_cleanups(&self, project_id: &str) -> Vec<TmuxCleanup> {
        self.store
            .state()
            .sessions
            .iter()
            .filter(|s| s.project_id == project_id)
            .filter_map(|s| self.tmux_cleanup(&s.id))
            .collect()
    }

    /// 프로젝트의 모든 세션에 대한 정리 정보.
    pub fn project_worktree_cleanups(&self, project_id: &str) -> Vec<WorktreeCleanup> {
        self.store
            .state()
            .sessions
            .iter()
            .filter(|s| s.project_id == project_id)
            .filter_map(|s| self.worktree_cleanup(&s.id))
            .collect()
    }

    /// 세션·프로젝트 삭제 시 프롬프트와 훅 설정을 함께 지운다.
    pub fn forget(&mut self, id: &str) {
        self.prompts.remove(id);
        self.remove_rules(id);
        self.remove_hook_settings(id);
    }
}

/// 데이터 폴더 경로의 짧은 해시(16진수 8자). 같은 폴더면 늘 같다.
fn instance_id(dir: &Path) -> String {
    let mut hash: u32 = 0x811c_9dc5; // FNV-1a
    for byte in dir.to_string_lossy().to_lowercase().bytes() {
        hash = (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193);
    }
    format!("{hash:08x}")
}

/// 프로젝트 폴더를 WSL 안의 경로로 바꾼다. `\\wsl$\<배포판>\…`는 배포판 안의 경로로, 그 밖의
/// Windows 경로는 `/mnt/<드라이브>/…`로 바꾼다.
fn project_to_wsl_path(path: &str, distro: &str) -> Result<String, String> {
    if path.starts_with(r"\\") {
        shell::wsl_path(path, distro)
    } else {
        Ok(windows_to_wsl_path(path))
    }
}

/// Windows 절대 경로를 WSL의 POSIX 마운트 경로로 변환한다.
/// `C:\Users\foo` → `/mnt/c/Users/foo`. 인식할 수 없는 형식이면 원본을 그대로 돌려준다.
pub(crate) fn windows_to_wsl_path(win_path: &str) -> String {
    let p = win_path.replace('\\', "/");
    if p.len() >= 3 {
        let drive = p.chars().next().unwrap().to_ascii_lowercase();
        if drive.is_ascii_alphabetic()
            && p.chars().nth(1) == Some(':')
            && p.chars().nth(2) == Some('/')
        {
            return format!("/mnt/{}/{}", drive, &p[3..]);
        }
    }
    win_path.to_string()
}

/// 훅 토큰: 데이터 폴더의 비밀값과 세션 id에서 정해진다(세션마다 다르고, 재시작해도 같다).
/// 이 값을 아는 쪽만 그 세션의 상태 신호를 보낼 수 있다.
fn session_token(secret: &str, session_id: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(format!("{secret}:{session_id}")))
}

/// 데이터 폴더의 훅 비밀값. 없으면 만들어 저장한다(저장하지 못하면 이번 실행에서만 쓰는 값이라 재시작 뒤 신호는 안 닿는다).
/// 비밀값은 훅 설정 폴더(`hooks/`) 밖에 둔다: 그 폴더는 시작·종료 때 비워진다.
fn load_hook_secret(dir: &Path) -> String {
    let path = dir.join("hook-secret");
    if let Ok(saved) = std::fs::read_to_string(&path)
        && saved.trim().len() >= 32
    {
        return saved.trim().to_string();
    }
    let secret = crate::control::new_token();
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(&path, &secret);
    secret
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;

    #[test]
    fn ids_skip_past_those_used_by_old_runs() {
        let dir = std::env::temp_dir().join(format!("lmux-ws-{}-oldruns", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let run = r#"[{"key":"s:s7","workflowId":"w","workflow":{"id":"w","name":"n","env":"WSL","nodes":[]},"projectId":"p4","nodeState":{},"round":0,"hold":false,"lastReportAt":0,"startedAt":0,"lessonsOn":false,"sessions":["s7"]}]"#;
        std::fs::write(dir.join("runs.json"), run).unwrap();
        assert_eq!(crate::wf_store::max_run_id(&dir), 7);
        let ws = Workspace::open(&dir);
        assert!(ws.store.state().next_id >= 8);
        std::fs::write(dir.join("runs.json"), "broken").unwrap();
        assert_eq!(crate::wf_store::max_run_id(&dir), 0);
        // 경계값(u64::MAX 근처)은 무시해 카운터가 넘치지 않는다.
        std::fs::write(dir.join("runs.json"), run.replace("s7", "s18446744073709551615")).unwrap();
        assert_eq!(crate::wf_store::max_run_id(&dir), 4); // 큰 값은 무시하고 projectId p4만 남는다
        let ws = Workspace::open(&dir);
        assert!(ws.store.state().next_id < 1_000_000_000);
    }

    fn workspace(name: &str) -> (Workspace, String, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("lmux-ws-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut ws = Workspace::open(&dir.join("data"));
        let project = ws
            .store
            .add_project(
                "p",
                store::inspect(work.to_str().unwrap()).unwrap(),
                "cmd",
                Agent::None,
            )
            .unwrap();
        (ws, project.id, dir)
    }

    #[test]
    fn uses_the_first_prompt_only_until_the_first_start() {
        let (mut ws, project, dir) = workspace("prompt");
        let session = ws
            .create_session(&project, "n", "gitbash", Agent::Claude, "", "고쳐 줘")
            .unwrap();
        let first = ws.launch(&session.id).unwrap();
        assert_eq!(first.shell, "gitbash");
        assert_eq!(first.cwd, dir.join("work").to_str().unwrap());
        assert_eq!(first.startup.as_deref(), Some("claude '고쳐 줘'"));
        // 시작에 실패하면 다음 시도에 다시 쓴다.
        assert_eq!(ws.launch(&session.id).unwrap().startup, first.startup);
        ws.launched(&session.id);
        assert_eq!(
            ws.launch(&session.id).unwrap().startup.as_deref(),
            Some("claude")
        );
        let saved = std::fs::read_to_string(dir.join("data/state.json")).unwrap();
        assert!(!saved.contains("고쳐 줘"), "첫 지시는 저장하지 않는다");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_second_instance_does_not_start_sessions() {
        let (mut first, project, dir) = workspace("second");
        let session = first
            .create_session(&project, "n", "cmd", Agent::None, "", "")
            .unwrap();
        let second = Workspace::open(&dir.join("data"));
        assert!(
            second
                .launch(&session.id)
                .unwrap_err()
                .contains("다른 Lmux")
        );
        assert!(first.launch(&session.id).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn second_instance_does_not_purge_first_instance_hooks() {
        let (first, _project, dir) = workspace("hooks-purge");
        let data_dir = dir.join("data");

        // 첫 번째 인스턴스의 훅 디렉터리에 파일을 쓴다.
        let hooks_dir = data_dir.join("hooks");
        std::fs::create_dir_all(&hooks_dir).unwrap();
        let hook_file = hooks_dir.join("session42.json");
        std::fs::write(&hook_file, r#"{"port":9000}"#).unwrap();

        // 두 번째 인스턴스를 열면 데이터 잠금을 갖지 못한다.
        let second = Workspace::open(&data_dir);
        assert!(second.store.used_elsewhere(), "second instance must see used_elsewhere");
        assert!(!second.store.owns_lock(), "second instance must not own the lock");

        // 훅 파일은 여전히 남아 있어야 한다.
        assert!(hook_file.exists(), "second instance must not delete first instance's hooks file");

        // 첫 번째 인스턴스는 잠금을 소유한다.
        assert!(first.store.owns_lock(), "first instance must own the lock");

        drop(first);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn forgets_the_prompt_of_a_removed_session() {
        let (mut ws, project, dir) = workspace("forget");
        let session = ws
            .create_session(&project, "n", "gitbash", Agent::Claude, "", "일")
            .unwrap();
        ws.forget(&session.id);
        assert_eq!(
            ws.launch(&session.id).unwrap().startup.as_deref(),
            Some("claude")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rejects_unknown_shells_and_oversized_prompts() {
        let (mut ws, project, dir) = workspace("reject");
        assert!(
            ws.create_session(&project, "", "zsh", Agent::None, "", "")
                .is_err()
        );
        let long = "가".repeat(MAX_PROMPT + 1);
        assert!(
            ws.create_session(&project, "", "cmd", Agent::Claude, "", &long)
                .is_err()
        );
        assert!(ws.store.state().sessions.is_empty());
        assert!(ws.launch("s999").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn hook_settings_created_and_deleted_with_session() {
        let (mut ws, project, dir) = workspace("hook-lifecycle");
        let session = ws
            .create_session(&project, "n", "powershell", Agent::Claude, "", "")
            .unwrap();

        // 토큰 등록 전에는 --settings 없음
        let before = ws.launch(&session.id).unwrap();
        assert!(
            !before
                .startup
                .as_deref()
                .unwrap_or("")
                .contains("--settings"),
            "before: {:?}",
            before.startup
        );

        // 토큰 등록 후: 파일 생성 + --settings 추가됨
        let (path, _) = ws.write_hook_settings(&session.id, 9900, false, true).unwrap();
        assert!(path.exists(), "settings file must exist");
        let after = ws.launch(&session.id).unwrap();
        assert!(
            after
                .startup
                .as_deref()
                .unwrap_or("")
                .contains("--settings"),
            "after: {:?}",
            after.startup
        );

        // forget() 호출 시 파일 삭제
        ws.forget(&session.id);
        assert!(!path.exists(), "settings file must be deleted after forget");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn launched_keeps_hook_settings_file_alive() {
        // 세션이 뜬 뒤 훅 파일이 살아있어야 한다.
        // launched() 가 파일을 지우면 Claude Code 가 --settings 를 읽지 못한다.
        let (mut ws, project, dir) = workspace("hook-launched");
        let session = ws
            .create_session(&project, "n", "powershell", Agent::Claude, "", "fix it")
            .unwrap();
        let (path, _) = ws.write_hook_settings(&session.id, 9910, false, true).unwrap();
        assert!(path.exists(), "settings file must exist before launched");

        ws.launched(&session.id);

        assert!(
            path.exists(),
            "settings file must still exist after launched — Claude Code needs to read it"
        );

        // 명시적 forget() 에서만 삭제된다
        ws.forget(&session.id);
        assert!(!path.exists(), "settings file removed by forget");

        let _ = std::fs::remove_dir_all(dir);
    }

    fn git_in(dir: &std::path::Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    /// 커밋이 있는 Git 프로젝트 하나를 가진 작업 공간.
    fn git_workspace(name: &str, commit: bool) -> (Workspace, String, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("lmux-wt-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let work = dir.join("repo");
        std::fs::create_dir_all(&work).unwrap();
        git_in(&work, &["init", "-q"]);
        if commit {
            std::fs::write(work.join("a.txt"), "x").unwrap();
            git_in(&work, &["add", "."]);
            git_in(
                &work,
                &["-c", "user.email=t@e.com", "-c", "user.name=t", "commit", "-q", "-m", "i"],
            );
        }
        let mut ws = Workspace::open(&dir.join("data"));
        let project = ws
            .store
            .add_project("g", store::inspect(work.to_str().unwrap()).unwrap(), "cmd", Agent::None)
            .unwrap();
        (ws, project.id, dir)
    }

    #[test]
    fn worktree_projects_give_each_session_its_own_folder() {
        let (mut ws, project, dir) = git_workspace("own", true);
        let repo = dir.join("repo").to_str().unwrap().to_string();
        // 꺼져 있으면 프로젝트 폴더에서 일한다.
        let plain = ws.create_session(&project, "", "cmd", Agent::None, "", "").unwrap();
        assert_eq!(plain.worktree_path, None);
        assert_eq!(ws.launch(&plain.id).unwrap().cwd, repo);

        ws.store.set_project_worktree(&project, true).unwrap();
        let a = ws.create_session(&project, "", "cmd", Agent::None, "", "").unwrap();
        let b = ws.create_session(&project, "", "cmd", Agent::None, "", "").unwrap();
        let (pa, pb) = (a.worktree_path.clone().unwrap(), b.worktree_path.clone().unwrap());
        assert_ne!(pa, pb);
        assert!(std::path::Path::new(&pa).join("a.txt").exists());
        assert_eq!(ws.launch(&a.id).unwrap().cwd, pa);
        assert_eq!(ws.launch(&b.id).unwrap().cwd, pb);
        // 저장한 기록에도 남는다.
        let saved = ws.store.state().sessions.iter().find(|s| s.id == a.id).unwrap().clone();
        assert_eq!(saved.worktree_path.as_deref(), Some(pa.as_str()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_worktree_leaves_no_session_behind() {
        // 커밋이 없는 저장소는 HEAD가 없어 worktree를 만들 수 없다.
        let (mut ws, project, dir) = git_workspace("fail", false);
        ws.store.set_project_worktree(&project, true).unwrap();
        let err = ws
            .create_session(&project, "", "cmd", Agent::None, "", "")
            .unwrap_err();
        assert!(err.contains("worktree"), "{err}");
        assert!(ws.store.state().sessions.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_wsl_shell_that_cannot_run_git_leaves_nothing_behind() {
        // 없는 배포판: WSL git을 부르지 못하면 세션·폴더를 남기지 않는다.
        let (mut ws, project, dir) = git_workspace("wsl", true);
        ws.store.set_project_worktree(&project, true).unwrap();
        let err = ws
            .create_session(&project, "", "wsl:No-Such-Distro-lmux", Agent::None, "", "x")
            .unwrap_err();
        assert!(err.contains("worktree") || err.contains("git"), "{err}");
        assert!(ws.store.state().sessions.is_empty(), "세션이 남으면 안 된다");
        assert!(!dir.join("repo.worktrees").exists(), "폴더도 만들지 않는다");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn creation_can_run_git_outside_the_lock_and_still_roll_back() {
        let (mut ws, project, dir) = git_workspace("twophase", true);
        ws.store.set_project_worktree(&project, true).unwrap();
        // 1단계(잠금 안): 기록만 만들고 git으로 할 일을 돌려준다.
        let (session, todo) = ws
            .begin_session(&project, "", "cmd", Agent::None, "", "첫 지시")
            .unwrap();
        let repo = todo.expect("worktree를 만들어야 한다");
        assert_eq!(session.worktree_path, None, "아직 폴더가 없다");
        // 2단계(잠금 밖): git. 3단계(잠금 안): 성공이면 기록, 실패면 세션을 지운다.
        let made = session_worktree::add(&repo, &session.id, &session.shell);
        let done = ws.finish_session(session.clone(), &repo, made).unwrap();
        assert!(done.worktree_path.is_some());

        let (second, todo) = ws.begin_session(&project, "", "cmd", Agent::None, "", "").unwrap();
        let repo = todo.unwrap();
        let err = ws
            .finish_session(second.clone(), &repo, Err("git이 실패했어요".into()))
            .unwrap_err();
        assert!(err.contains("git"), "{err}");
        assert!(ws.store.state().sessions.iter().all(|s| s.id != second.id), "실패하면 세션도 지운다");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cleanup_info_taken_before_the_record_is_removed_still_works() {
        // 기록을 먼저 지우고(실패하면 폴더는 그대로) 그 뒤 잠금 밖에서 폴더를 정리한다.
        let (mut ws, project, dir) = git_workspace("late-clean", true);
        ws.store.set_project_worktree(&project, true).unwrap();
        let s = ws.create_session(&project, "", "cmd", Agent::None, "", "").unwrap();
        let wt = s.worktree_path.clone().unwrap();
        let cleanup = ws.worktree_cleanup(&s.id).expect("정리할 폴더가 있다");
        ws.store.remove_session(&s.id).unwrap();
        assert!(std::path::Path::new(&wt).exists(), "기록을 지워도 폴더는 아직 있다");
        assert!(cleanup.run());
        assert!(!std::path::Path::new(&wt).exists());
        assert!(ws.worktree_cleanup("nope").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cleanup_removes_only_clean_worktrees() {
        let (mut ws, project, dir) = git_workspace("clean", true);
        ws.store.set_project_worktree(&project, true).unwrap();
        let clean = ws.create_session(&project, "", "cmd", Agent::None, "", "").unwrap();
        let dirty = ws.create_session(&project, "", "cmd", Agent::None, "", "").unwrap();
        let (pc, pd) = (clean.worktree_path.clone().unwrap(), dirty.worktree_path.clone().unwrap());
        std::fs::write(std::path::Path::new(&pd).join("wip.txt"), "wip").unwrap();
        ws.worktree_cleanup(&clean.id).map(WorktreeCleanup::run);
        ws.worktree_cleanup(&dirty.id).map(WorktreeCleanup::run);
        assert!(!std::path::Path::new(&pc).exists(), "깨끗한 폴더는 지운다");
        assert!(std::path::Path::new(&pd).join("wip.txt").exists(), "작업 중인 폴더는 남긴다");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn launch_resumes_the_saved_agent_conversation() {
        let (mut ws, project, dir) = workspace("resume");
        let claude = ws
            .create_session(&project, "c", "gitbash", Agent::Claude, "", "")
            .unwrap();
        let codex = ws
            .create_session(&project, "x", "gitbash", Agent::Codex, "", "")
            .unwrap();
        // 저장한 ID가 없으면 새 대화로 시작한다.
        assert_eq!(ws.launch(&claude.id).unwrap().startup.as_deref(), Some("claude"));
        ws.store.set_agent_session(&claude.id, "c-1").unwrap();
        ws.store.set_agent_session(&codex.id, "x-1").unwrap();
        ws.write_hook_settings(&claude.id, 9903, false, true).unwrap();
        let c = ws.launch(&claude.id).unwrap().startup.unwrap();
        assert!(c.starts_with("claude --resume c-1 --settings"), "{c}");
        assert_eq!(
            ws.launch(&codex.id).unwrap().startup.as_deref(),
            Some("codex resume x-1")
        );
        // 모양이 이상한 ID는 새 대화로 되돌린다.
        ws.store.set_agent_session(&codex.id, "x;calc").unwrap();
        assert_eq!(ws.launch(&codex.id).unwrap().startup.as_deref(), Some("codex"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn workflow_rules_are_kept_in_the_data_folder_and_survive_restarts() {
        let (mut ws, project, dir) = workspace("rules");
        let claude = ws.create_session(&project, "c", "gitbash", Agent::Claude, "", "").unwrap();
        let codex = ws.create_session(&project, "x", "gitbash", Agent::Codex, "", "").unwrap();
        let plain = ws.create_session(&project, "p", "gitbash", Agent::Codex, "", "").unwrap();
        ws.set_rules(&claude.id, "규칙 A\n둘째 줄").unwrap();
        ws.set_rules(&codex.id, "규칙 B").unwrap();
        ws.set_rules(&plain.id, "  ").unwrap(); // 빈 규칙은 파일을 만들지 않는다
        assert!(ws.set_rules(&plain.id, "a\0b").is_err());
        let file = dir.join("data").join("wf-rules").join(format!("{}.md", claude.id));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "규칙 A\n둘째 줄");
        let c = ws.launch(&claude.id).unwrap().startup.unwrap();
        assert!(c.starts_with("claude --append-system-prompt-file '") && c.contains(&format!("{}.md", claude.id)), "{c}");
        assert!(!c.contains("규칙 A"), "Claude는 본문이 아니라 파일 경로만 받는다: {c}");
        let x = ws.launch(&codex.id).unwrap().startup.unwrap();
        assert_eq!(x, r#"codex -c 'developer_instructions="규칙 B"'"#);
        assert_eq!(ws.launch(&plain.id).unwrap().startup.as_deref(), Some("codex"));
        // 이어받아도 규칙을 다시 전달한다
        ws.store.set_agent_session(&codex.id, "x-1").unwrap();
        assert_eq!(ws.launch(&codex.id).unwrap().startup.unwrap(), r#"codex resume -c 'developer_instructions="규칙 B"' x-1"#);
        // 규칙 필요 표시가 있는데 규칙 파일이 없으면 지침 없이 띄우지 않고 실패한다
        std::fs::remove_file(dir.join("data").join("wf-rules").join(format!("{}.md", codex.id))).unwrap();
        let Err(err) = ws.launch(&codex.id) else { panic!("규칙 없이 시작하면 안 된다") };
        assert!(err.contains("워크플로 규칙 파일을 찾지 못했어요"), "{err}");
        // 규칙 폴더째 사라져도 저장 상태의 표시가 남아 막는다
        std::fs::remove_dir_all(dir.join("data").join("wf-rules")).unwrap();
        assert!(ws.launch(&claude.id).is_err() && ws.launch(&codex.id).is_err());
        assert!(ws.launch(&plain.id).is_ok(), "규칙을 지정하지 않은 세션은 그대로 시작");
        // 세션을 잊으면 파일도 지운다
        ws.forget(&claude.id);
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn hook_settings_deleted_on_app_exit() {
        let (mut ws, project, dir) = workspace("hook-exit");
        let session = ws
            .create_session(&project, "n", "powershell", Agent::Claude, "", "")
            .unwrap();
        let (path, _) = ws.write_hook_settings(&session.id, 9901, false, true).unwrap();
        assert!(path.exists());

        ws.remove_all_hook_settings();
        assert!(!path.exists(), "settings file must be deleted on exit");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn startup_includes_settings_in_launch() {
        let (mut ws, project, dir) = workspace("hook-startup");
        let session = ws
            .create_session(&project, "n", "gitbash", Agent::Claude, "", "fix it")
            .unwrap();
        ws.write_hook_settings(&session.id, 9902, false, true).unwrap();

        let launch = ws.launch(&session.id).unwrap();
        let startup = launch.startup.unwrap();
        assert!(startup.contains("--settings"), "startup: {startup}");
        assert!(startup.contains("fix it"), "startup: {startup}");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_sessions_hook_token_is_the_same_after_the_app_restarts() {
        // 앱을 다시 켜도 살아 있는 claude(옛 설정을 쥐고 있다)의 신호가 맞는 토큰으로 인정돼야 한다.
        let dir = std::env::temp_dir().join(format!("lmux-ws-{}-tok", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let token = |ws: &mut Workspace, id: &str| ws.write_hook_settings(id, 9000, false, true).unwrap().1;
        let mut first = Workspace::open(&dir);
        let (a1, b1) = (token(&mut first, "s1"), token(&mut first, "s2"));
        drop(first);
        let mut second = Workspace::open(&dir);
        assert_eq!(token(&mut second, "s1"), a1, "재시작 뒤에도 같은 토큰");
        assert_ne!(a1, b1, "세션마다 다르다");
        drop(second);
        let other = std::env::temp_dir().join(format!("lmux-ws-{}-tok2", std::process::id()));
        let _ = std::fs::remove_dir_all(&other);
        assert_ne!(token(&mut Workspace::open(&other), "s1"), a1, "데이터 폴더마다 다르다");
        assert!(a1.len() >= 32, "{a1}");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn wsl_session_gets_posix_settings_path() {
        let (mut ws, project, dir) = workspace("wsl-settings");
        let session = ws
            .create_session(&project, "n", "wsl:Ubuntu", Agent::Claude, "", "")
            .unwrap();
        ws.write_hook_settings(&session.id, 9903, true, true).unwrap();
        let launch = ws.launch(&session.id).unwrap();
        let startup = launch.startup.unwrap();
        // WSL session must get a POSIX /mnt/... path, not a Windows backslash path
        assert!(
            !startup.contains('\\'),
            "WSL settings path must not contain backslashes: {startup}"
        );
        assert!(
            startup.contains("/mnt/"),
            "WSL settings path must be POSIX /mnt/ path: {startup}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn project_folders_become_wsl_paths() {
        assert_eq!(project_to_wsl_path(r"C:\Users\foo\proj", "Ubuntu").unwrap(), "/mnt/c/Users/foo/proj");
        assert_eq!(project_to_wsl_path(r"\\wsl$\Ubuntu\home\proj", "Ubuntu").unwrap(), "/home/proj");
        assert!(project_to_wsl_path(r"\\wsl$\Debian\home\proj", "Ubuntu").is_err(), "다른 배포판의 폴더");
    }

    #[test]
    fn different_data_folders_never_share_tmux_names() {
        let a = instance_id(Path::new(r"C:\Users\a\AppData\io.github.lmux.app"));
        let b = instance_id(Path::new(r"C:\Temp\lmux-e2e\data"));
        assert_ne!(a, b);
        assert_eq!(a, instance_id(Path::new(r"c:\users\a\appdata\io.github.lmux.app")), "대소문자는 같은 폴더");
        assert_eq!(a.len(), 8);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn only_wsl_sessions_get_a_tmux_plan() {
        let (mut ws, project, dir) = workspace("tmux-plan-none");
        let s = ws.create_session(&project, "n", "gitbash", Agent::Claude, "", "x").unwrap();
        assert!(ws.launch(&s.id).unwrap().tmux.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_wsl_session_plans_its_tmux_pane_and_agent_command() {
        let (mut ws, project, dir) = workspace("tmux-plan");
        let s = ws.create_session(&project, "n", "wsl:Ubuntu", Agent::Claude, "", "fix it").unwrap();
        let plan = ws.launch(&s.id).unwrap().tmux.unwrap();
        assert_eq!(plan.distro, "Ubuntu");
        let scope = ws.scope(&project);
        assert_eq!(plan.session_name, format!("lmux-{scope}-ubuntu"));
        assert_eq!(plan.sock, format!("/tmp/lmux/{scope}/{}.sock", s.id));
        assert_eq!(plan.owner, ws.owner(&s.id));
        assert!(plan.owner.starts_with(&ws.instance), "데이터 폴더 표식이 들어간다");
        assert_eq!(plan.pane_id, None, "아직 pane을 만들지 않았다");
        assert!(plan.workdir.starts_with("/mnt/"), "{}", plan.workdir);
        let cmd = plan.startup.unwrap();
        assert!(cmd.contains("claude") && cmd.contains("fix it"), "{cmd}");
        // pane을 기록하면 다음 시작은 그 pane을 가리킨다(재연결).
        ws.store.set_session_tmux(&s.id, "%7", &plan.session_name).unwrap();
        assert_eq!(ws.launch(&s.id).unwrap().tmux.unwrap().pane_id.as_deref(), Some("%7"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn deleting_a_session_closes_only_its_own_tmux_pane() {
        let (mut ws, project, dir) = workspace("tmux-cleanup");
        let plain = ws.create_session(&project, "a", "gitbash", Agent::None, "", "").unwrap();
        let fresh = ws.create_session(&project, "b", "wsl:Ubuntu", Agent::None, "", "").unwrap();
        let live = ws.create_session(&project, "c", "wsl:Ubuntu", Agent::None, "", "").unwrap();
        ws.store.set_session_tmux(&live.id, "%4", "lmux-p-ubuntu").unwrap();
        assert!(ws.tmux_cleanup(&plain.id).is_none(), "WSL이 아니다");
        assert!(ws.tmux_cleanup(&fresh.id).is_none(), "아직 pane을 만들지 않았다");
        let c = ws.tmux_cleanup(&live.id).unwrap();
        assert_eq!((c.pane_id.as_str(), c.distro.as_str()), ("%4", "Ubuntu"));
        assert_eq!(c.sock, format!("/tmp/lmux/{}/{}.sock", ws.scope(&project), live.id));
        assert_eq!(c.owner, ws.owner(&live.id));
        // 프로젝트를 지우면 pane이 있는 세션들만 나온다.
        assert_eq!(ws.project_tmux_cleanups(&project).len(), 1);
        assert!(ws.tmux_cleanup("nope").is_none());
        let t = ws.tmux_target(&live.id).unwrap();
        assert_eq!((t.0.as_str(), t.1.as_str(), t.2.as_str()), ("Ubuntu", "lmux-p-ubuntu", "%4"));
        assert!(ws.tmux_target(&fresh.id).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
