//! 저장한 기록으로 세션을 어떻게 띄울지 정한다.

use crate::agent::{Agent, command_line, resume_line};
use crate::hooks;
use crate::session_worktree;
use crate::shell;
use crate::store::{SessionRecord, Store};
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
}

/// 지울 작업 폴더 하나. `run`은 잃을 것이 없을 때만 지운다(`session_worktree::remove_if_clean`).
pub struct WorktreeCleanup {
    repo: PathBuf,
    dir: PathBuf,
    session_id: String,
}

impl WorktreeCleanup {
    pub fn run(self) -> bool {
        session_worktree::remove_if_clean(&self.repo, &self.dir, &self.session_id)
    }
}

pub struct Workspace {
    pub store: Store,
    pub warning: Option<String>,
    /// 아직 시작하지 않은 세션의 첫 지시. 저장하지 않는다.
    prompts: HashMap<String, String>,
    /// 훅 설정 파일을 보관하는 디렉터리.
    pub hooks_dir: PathBuf,
    /// 세션별 훅 토큰. HookServer에 등록된 것과 일치해야 한다.
    tokens: HashMap<String, String>,
}

impl Workspace {
    pub fn open(dir: &Path) -> Workspace {
        let (store, warning) = Store::open(dir);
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
            tokens: HashMap::new(),
        }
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
        // Windows Git이 만든 worktree의 .git 파일은 Windows 경로를 가리켜 WSL의 Git이 열지 못한다.
        if worktree_repo.is_some() && shell_id.starts_with("wsl:") {
            return Err("WSL 셸에서는 worktree 방식을 쓸 수 없어요. 다른 셸을 고르거나 프로젝트의 worktree 방식을 꺼 주세요".into());
        }
        let session = self
            .store
            .add_session(project_id, name, shell_id, agent, custom_command)?;
        if !prompt.trim().is_empty() {
            self.prompts.insert(session.id.clone(), prompt.into());
        }
        Ok((session, worktree_repo))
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
                    let _ = std::thread::Builder::new()
                        .spawn(move || {
                            session_worktree::remove_if_clean(&repo, &dir, &id);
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
                Err(e)
            }
        }
    }

    /// 세션을 만든다(세 단계를 한 번에). 화면 명령은 git을 잠금 밖에서 돌리려고 단계를 나눠 쓴다.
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
                let made = session_worktree::add(&repo, &session.id);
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
        // 저장한 대화 ID가 있으면 이어받고, 없거나 쓸 수 없으면 새 대화로 시작한다.
        let resumed = session
            .agent_session
            .as_deref()
            .and_then(|id| resume_line(kind, session.agent, id, settings_path.as_deref()));
        Ok(Launch {
            shell: session.shell.clone(),
            cwd: session
                .worktree_path
                .clone()
                .unwrap_or_else(|| project.path.clone()),
            startup: resumed.or_else(|| {
                command_line(
                    kind,
                    session.agent,
                    &session.custom_command,
                    prompt,
                    settings_path.as_deref(),
                )
            }),
        })
    }

    /// Claude 세션의 훅 설정 파일을 만들고 토큰을 반환한다.
    /// 반환값: (settings 파일 경로, 토큰)
    pub fn write_hook_settings(
        &mut self,
        session_id: &str,
        port: u16,
        is_wsl: bool,
    ) -> std::io::Result<(PathBuf, String)> {
        let token = generate_token();
        hooks::write(&self.hooks_dir, session_id, port, &token, is_wsl)?;
        self.tokens.insert(session_id.to_string(), token.clone());
        Ok((self.hooks_dir.join(format!("{session_id}.json")), token))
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
        })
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
        self.remove_hook_settings(id);
    }
}

/// Windows 절대 경로를 WSL의 POSIX 마운트 경로로 변환한다.
/// `C:\Users\foo` → `/mnt/c/Users/foo`. 인식할 수 없는 형식이면 원본을 그대로 돌려준다.
fn windows_to_wsl_path(win_path: &str) -> String {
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

/// 세션별로 유일한 훅 토큰을 생성한다.
/// 형식: 초(8) + 나노초(8) + 카운터(4) = 20 hex 문자 (~80비트 예측 불가).
fn generate_token() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs();
    let nanos = dur.subsec_nanos();
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{secs:08x}{nanos:08x}{seq:04x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;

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
        let (path, _) = ws.write_hook_settings(&session.id, 9900, false).unwrap();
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
        let (path, _) = ws.write_hook_settings(&session.id, 9910, false).unwrap();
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
    fn a_wsl_shell_cannot_use_a_windows_git_worktree() {
        // Windows Git이 만든 worktree의 .git 파일은 Windows 경로를 가리켜 WSL의 Git이 열지 못한다.
        let (mut ws, project, dir) = git_workspace("wsl", true);
        ws.store.set_project_worktree(&project, true).unwrap();
        let err = ws
            .create_session(&project, "", "wsl:Ubuntu", Agent::None, "", "x")
            .unwrap_err();
        assert!(err.contains("WSL"), "{err}");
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
        let made = session_worktree::add(&repo, &session.id);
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
        ws.write_hook_settings(&claude.id, 9903, false).unwrap();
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
    fn hook_settings_deleted_on_app_exit() {
        let (mut ws, project, dir) = workspace("hook-exit");
        let session = ws
            .create_session(&project, "n", "powershell", Agent::Claude, "", "")
            .unwrap();
        let (path, _) = ws.write_hook_settings(&session.id, 9901, false).unwrap();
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
        ws.write_hook_settings(&session.id, 9902, false).unwrap();

        let launch = ws.launch(&session.id).unwrap();
        let startup = launch.startup.unwrap();
        assert!(startup.contains("--settings"), "startup: {startup}");
        assert!(startup.contains("fix it"), "startup: {startup}");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn token_has_sufficient_length_for_entropy() {
        // 20 hex chars (secs + subsec_nanos + counter) — fails with the old 12-char format
        for _ in 0..5 {
            let token = generate_token();
            assert!(
                token.len() >= 20,
                "token too short for adequate entropy: {token} (len {})",
                token.len()
            );
        }
    }

    #[test]
    fn wsl_session_gets_posix_settings_path() {
        let (mut ws, project, dir) = workspace("wsl-settings");
        let session = ws
            .create_session(&project, "n", "wsl:Ubuntu", Agent::Claude, "", "")
            .unwrap();
        ws.write_hook_settings(&session.id, 9903, true).unwrap();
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
}
