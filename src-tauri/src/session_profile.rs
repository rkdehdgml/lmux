//! 세션별 Claude 계정: 프로필 폴더 준비(`profiles`)와 보관함 규칙(`acct_switch::Vault`)을 앱 상태와 잇는 층.
//! 세션의 계정이 그 위치의 현재 로그인과 같으면 프로필을 쓰지 않는다(기존 동작 그대로).
use crate::account::ClaudeDirs;
use crate::acct_switch::{Holder, Vault};
use crate::claude_switch::VaultDir;
use crate::profiles::{self, Junction, Loc, WslSymlink};
use crate::{Shared, lock, rates, session::Sessions, shell};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Manager, State};

static PROFILE_GUARD: Mutex<()> = Mutex::new(());

/// 개별 계정 세션의 시작(프로필 준비~실행 등록)과 로그인 회수(`release`)가 겹치지 않게 하는 잠금.
/// 시작 쪽은 이 잠금을 쥔 채 프로필 준비·로그인 이동·세션 실행까지 끝내므로, 회수는 그 사이를 보지 못한다.
pub fn guard() -> MutexGuard<'static, ()> {
    PROFILE_GUARD.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 세션을 시작할 때 쓸 프로필.
#[derive(Debug, PartialEq)]
pub struct Plan {
    /// 계정 키(`rates::key_for_session`). 사용량·이메일 조회에 쓴다.
    pub key: String,
    /// Claude가 보는 `CLAUDE_CONFIG_DIR` 값(WSL은 배포판 안의 경로, 슬래시).
    pub config_dir: String,
    /// 링크를 못 만든 폴더 등(세션은 열린다).
    pub warnings: Vec<String>,
}

/// 위치(scope)의 기본 설정 폴더와 이 이메일의 프로필 폴더. `data_dir`은 Windows 쪽 프로필이 놓일 곳이다.
fn locs(scope: &str, default_dir: &Path, data_dir: &Path, email: &str) -> Result<(Loc, Loc), String> {
    let name = profiles::dir_name(email);
    match scope.strip_prefix("wsl:") {
        None => Ok((Loc::windows(default_dir), Loc::windows(data_dir.join("claude-profiles").join(name)))),
        Some(distro) => {
            // WSL 프로필은 그 배포판 홈 안에 둔다(WSL의 claude가 직접 읽는 경로).
            let home = default_dir.parent().ok_or("WSL 홈 폴더를 찾지 못했어요")?;
            let host = home.join(".lmux").join("claude-profiles").join(name);
            let claude = shell::wsl_path(&host.to_string_lossy(), distro)?.replace('\\', "/");
            let default_claude = shell::wsl_path(&default_dir.to_string_lossy(), distro)?.replace('\\', "/");
            Ok((Loc { host: default_dir.to_path_buf(), claude: default_claude }, Loc { host, claude }))
        }
    }
}

/// 고정 세션을 열기 직전: 이어받을 대화 기록이 열릴 폴더에 없고 다른 쪽(기본 폴더↔프로필)에 있으면 옮긴다.
/// 기본 로그인이 바뀐 뒤(전환 중 늦게 저장된 대화 ID 포함) 같은 대화로 이어지게 한다. 실패는 무시한다(이어받기만 실패).
pub fn heal_transcript(app: &AppHandle, shell_id: &str, account: &str, conversation: &str) {
    let scope = rates::key_for_shell(shell_id);
    let (Ok(here), Ok(profile)) = (config_dir_of(app, shell_id, Some(account)), profile_dir(app, &scope, account)) else { return };
    // 열릴 폴더에 기록이 있으면 손대지 않는다(살아 있는 pane에 다시 붙는 경우 그 기록을 쓰는 중일 수 있다).
    // 복사는 임시 파일을 거쳐 이름을 바꾸므로 반쯤 복사된 기록은 남지 않는다.
    if crate::acct_switch::transcript_exists(&here, conversation) {
        return;
    }
    let other = if here == profile { app.state::<ClaudeDirs>().dir(&scope) } else { Some(profile) };
    if let Some(other) = other {
        let _ = copy_transcript(&other, &here, conversation);
    }
}

/// 이 위치에서 이 계정의 개별 프로필 폴더(Windows 쪽 경로). 만들지는 않는다.
pub fn profile_dir(app: &AppHandle, scope: &str, email: &str) -> Result<PathBuf, String> {
    let dirs: State<'_, ClaudeDirs> = app.state();
    let vault_dir: State<'_, VaultDir> = app.state();
    let default_dir = dirs.dir_or_refresh(scope, crate::account::scan_claude_dirs).ok_or("이 위치의 Claude 설정 폴더를 하나로 정할 수 없어요")?;
    Ok(locs(scope, &default_dir, data_dir(&vault_dir)?, &email.to_lowercase())?.1.host)
}

fn data_dir(vault_dir: &VaultDir) -> Result<&Path, String> {
    vault_dir.0.parent().ok_or_else(|| "데이터 폴더를 찾지 못했어요".to_string())
}

/// 이 세션의 설정 폴더(Windows 쪽 경로). 개별 계정이면 프로필, 아니면 기본 폴더.
pub fn config_dir_of(app: &AppHandle, shell_id: &str, account: Option<&str>) -> Result<PathBuf, String> {
    let scope = rates::key_for_shell(shell_id);
    let dirs: State<'_, ClaudeDirs> = app.state();
    let vault_dir: State<'_, VaultDir> = app.state();
    let default_dir = dirs.dir_or_refresh(&scope, crate::account::scan_claude_dirs).ok_or("이 위치의 Claude 설정 폴더를 하나로 정할 수 없어요")?;
    match account.map(str::to_lowercase) {
        Some(a) if !dirs.email(&scope).is_some_and(|c| c.to_lowercase() == a) => {
            Ok(locs(&scope, &default_dir, data_dir(&vault_dir)?, &a)?.1.host)
        }
        _ => Ok(default_dir),
    }
}

/// 세션의 실제 계정 키: 현재 로그인과 다른 개별 계정이면 프로필 키, 아니면 위치 키.
pub fn effective_key(app: &AppHandle, shell_id: &str, account: Option<&str>) -> String {
    let scope = rates::key_for_shell(shell_id);
    let dirs: State<'_, ClaudeDirs> = app.state();
    let profile = account.filter(|a| !dirs.email(&scope).is_some_and(|c| c.eq_ignore_ascii_case(a)));
    rates::key_for_session(shell_id, profile)
}

/// 개별 계정으로 시작할 프로필을 준비한다. 현재 로그인과 같은 계정이면 `Ok(None)`(기본으로 시작).
/// 보관함의 로그인을 프로필로 옮기고(`move_to_profile`) 프로필 키의 설정 폴더를 등록한다.
pub fn prepare(app: &AppHandle, shell_id: &str, account: &str) -> Result<Option<Plan>, String> {
    let scope = rates::key_for_shell(shell_id);
    let account = account.to_lowercase();
    let dirs: State<'_, ClaudeDirs> = app.state();
    let vault_dir: State<'_, VaultDir> = app.state();
    if dirs.email(&scope).is_some_and(|c| c.to_lowercase() == account) {
        return Ok(None);
    }
    let vault = Vault(vault_dir.0.clone());
    if vault.holder(&scope, &account).is_none() {
        return Err(format!("{account} 계정이 이 위치에 등록돼 있지 않아요. 계정·사용량에서 먼저 등록해 주세요"));
    }
    let default_dir = dirs.dir_or_refresh(&scope, crate::account::scan_claude_dirs).ok_or("이 위치의 Claude 설정 폴더를 하나로 정할 수 없어요")?;
    let (default, profile) = locs(&scope, &default_dir, data_dir(&vault_dir)?, &account)?;
    let done = match scope.strip_prefix("wsl:") {
        Some(distro) => profiles::prepare(&profile, &default, &WslSymlink(distro))?,
        None => profiles::prepare(&profile, &default, &Junction)?,
    };
    let note = vault.move_to_profile(&scope, &account, &profile.host)?;
    let key = rates::key_for_session(shell_id, Some(&account));
    dirs.replace(vec![(key.clone(), profile.host.clone())]);
    let mut warnings = done.warnings;
    warnings.extend(note);
    Ok(Some(Plan { key, config_dir: profile.claude, warnings }))
}

/// 이 위치에서 이 계정의 개별 세션이 지금 돌고 있는 수.
pub fn running_profile_sessions(app: &AppHandle, scope: &str, email: &str) -> usize {
    // 지금 기본 로그인과 같은 계정에 고정된 세션(기본 폴더로 돈다)도 센다: 밖에서 기본 로그인을 바꿨다면 프로필로 돌고
    // 있을 수 있어, 회수를 막는 쪽(덜 위험한 쪽)으로 센다.
    let workspace: Shared<'_> = app.state();
    let running: State<'_, Sessions> = app.state();
    // WSL 세션은 화면 중계가 끊겨도 tmux pane 안의 Claude가 살아 있을 수 있어 pane도 본다.
    type Found = Vec<(String, Option<(String, String, String)>)>;
    let found: Found = match lock(&workspace) {
        Ok(ws) => ws
            .store
            .state()
            .sessions
            .iter()
            .filter(|s| s.agent == crate::agent::Agent::Claude && rates::key_for_shell(&s.shell) == scope)
            .filter(|s| s.account.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(email)))
            .map(|s| (s.id.clone(), ws.tmux_target(&s.id).map(|(distro, _, pane, owner)| (distro, pane, owner))))
            .collect(),
        Err(_) => return 0,
    };
    found
        .iter()
        .filter(|(id, pane)| {
            // tmux가 답하지 못하면(시간 초과 등) 살아 있는 것으로 본다: 돌고 있는 Claude의 로그인을 회수하는 쪽이 더 위험하다.
            running.running(id).is_some() || pane.as_ref().is_some_and(|(d, p, o)| crate::wsl_tmux::pane_state(d, p, o).unwrap_or(true))
        })
        .count()
}

/// 이 계정의 개별 프로필에 그 계정의 쓸 수 있는 로그인이 있는가(되찾을 수 있는가).
pub fn profile_login_ok(app: &AppHandle, scope: &str, email: &str) -> bool {
    let dirs: State<'_, ClaudeDirs> = app.state();
    let vault_dir: State<'_, VaultDir> = app.state();
    let (Some(default_dir), Ok(data)) = (dirs.dir(scope), data_dir(&vault_dir)) else { return false };
    locs(scope, &default_dir, data, email).is_ok_and(|(_, p)| crate::acct_switch::profile_has_login(&p.host, email))
}

/// 이 계정을 기본 로그인으로 쓰기 전에: 개별 세션이 쓰는 중이면 막고, 아니면 로그인을 보관함으로 되돌린다.
pub fn release(app: &AppHandle, scope: &str, email: &str) -> Result<(), String> {
    let vault_dir: State<'_, VaultDir> = app.state();
    let vault = Vault(vault_dir.0.clone());
    let _starts_wait = guard();
    // 프로필이 쥐었거나, 낡은 사본만 남은 뒤 프로필에서 다시 로그인했으면(그 최신 로그인을) 되찾는다.
    let held = vault.holder(scope, email) == Some(Holder::Profile);
    if !held && !(vault.is_stale_entry(scope, email) && profile_login_ok(app, scope, email)) {
        return Ok(());
    }
    if running_profile_sessions(app, scope, email) > 0 {
        return Err(crate::acct_switch::IN_USE.into());
    }
    let dirs: State<'_, ClaudeDirs> = app.state();
    let default_dir = dirs.dir_or_refresh(scope, crate::account::scan_claude_dirs).ok_or("이 위치의 Claude 설정 폴더를 하나로 정할 수 없어요")?;
    let (_, profile) = locs(scope, &default_dir, data_dir(&vault_dir)?, email)?;
    vault.reclaim_from_profile(scope, email, &profile.host)
}

/// 대화 기록(`projects/*/<id>.jsonl`) 하나를 다른 설정 폴더로 복사한다(같은 대화를 다른 계정으로 잇기 위해).
/// 복사했거나 이미 있으면 true, 원본이 없으면 false.
/// `short` 파일 내용이 `long` 파일의 앞부분과 같은가.
fn is_prefix_of(short: &Path, long: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let short = std::fs::read(short)?;
    let mut head = Vec::with_capacity(short.len());
    std::fs::File::open(long)?.take(short.len() as u64).read_to_end(&mut head)?;
    Ok(head == short)
}

pub fn copy_transcript(from: &Path, to: &Path, conversation: &str) -> Result<bool, String> {
    let safe = !conversation.is_empty() && conversation.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !safe {
        return Ok(false);
    }
    let file = format!("{conversation}.jsonl");
    // 읽지 못했을 뿐이면(WSL 연결 등) 기록이 없다고 단정하지 않는다: 오류로 멈춰 대화 ID를 지우지 않게 한다.
    // 없는 것(NotFound)만 "없음"이다.
    let read_err = |e: std::io::Error| format!("대화 기록 폴더를 읽지 못했어요: {e}");
    let len_of = |p: &Path| match std::fs::metadata(p) {
        Ok(m) if m.is_file() => Ok(Some(m.len())),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(read_err(e)),
    };
    let projects = |root: &Path| -> Result<Vec<std::ffi::OsString>, String> {
        match std::fs::read_dir(root.join("projects")) {
            Ok(rd) => rd.map(|d| d.map(|d| d.file_name()).map_err(read_err)).collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(read_err(e)),
        }
    };
    let has = |root: &Path| -> Result<bool, String> {
        for p in projects(root)? {
            if len_of(&root.join("projects").join(p).join(&file))?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    };
    for project in projects(from)? {
        let src = from.join("projects").join(&project).join(&file);
        let Some(src_len) = len_of(&src)? else { continue };
        let dir = to.join("projects").join(&project);
        let dest = dir.join(&file);
        match len_of(&dest)? {
            Some(dest_len) if dest_len >= src_len => return Ok(true),
            // 짧은 사본은 원본의 앞부분일 때만 바꾼다(내용이 갈렸으면 그쪽 기록을 지킨다).
            Some(_) if !is_prefix_of(&dest, &src).map_err(read_err)? => return Ok(true),
            _ => {}
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("대화 기록 폴더를 만들지 못했어요: {e}"))?;
        // 임시 파일에 다 쓴 뒤 이름을 바꾼다: 중간에 실패해도 반쯤 복사된 기록이 남지 않는다.
        let tmp = dir.join(format!("{conversation}.jsonl.lmux-tmp"));
        let copied = std::fs::copy(&src, &tmp).and_then(|_| std::fs::rename(&tmp, &dest));
        if let Err(e) = copied {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("대화 기록을 옮기지 못했어요: {e}"));
        }
        return Ok(true);
    }
    has(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_locations_use_the_data_dir_and_hex_names() {
        let t = tempfile::tempdir().unwrap();
        let default = t.path().join(".claude");
        let (d, p) = locs("default", &default, &t.path().join("데이터 폴더"), "A@x.com").unwrap();
        assert_eq!(d.host, default);
        assert_eq!(p.host, t.path().join("데이터 폴더").join("claude-profiles").join(profiles::dir_name("a@x.com")));
        assert_eq!(p.claude, p.host.to_string_lossy());
    }

    #[cfg(windows)]
    #[test]
    fn wsl_locations_live_in_the_distro_home_with_linux_paths() {
        let default = PathBuf::from(r"\\wsl$\Ubuntu\home\kim\.claude");
        let (d, p) = locs("wsl:Ubuntu", &default, Path::new("unused"), "a@x.com").unwrap();
        assert_eq!(d.claude, "/home/kim/.claude");
        assert_eq!(p.claude, format!("/home/kim/.lmux/claude-profiles/{}", profiles::dir_name("a@x.com")));
        assert!(p.host.to_string_lossy().starts_with(r"\\wsl$\Ubuntu\home\kim"));
        // 다른 배포판의 경로는 거절한다.
        assert!(locs("wsl:Debian", &default, Path::new("unused"), "a@x.com").is_err());
    }

    fn transcript(dir: &Path, project: &str, id: &str, body: &str) {
        let p = dir.join("projects").join(project);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join(format!("{id}.jsonl")), body).unwrap();
    }

    #[test]
    fn a_transcript_is_copied_to_the_same_project_folder_and_not_overwritten_by_a_shorter_one() {
        let t = tempfile::tempdir().unwrap();
        let (from, to) = (t.path().join("a b"), t.path().join("프로필"));
        transcript(&from, "proj-1", "abc-123", "line1\nline2\n");
        assert!(copy_transcript(&from, &to, "abc-123").unwrap());
        assert_eq!(std::fs::read_to_string(to.join("projects/proj-1/abc-123.jsonl")).unwrap(), "line1\nline2\n");
        assert_eq!(std::fs::read_dir(to.join("projects/proj-1")).unwrap().count(), 1, "임시 파일이 남지 않는다");
        // 원본의 앞부분인 짧은 사본은 다시 복사한다(이름 바꾸기가 있는 파일을 바꾼다).
        std::fs::write(to.join("projects/proj-1/abc-123.jsonl"), "line1\n").unwrap();
        assert!(copy_transcript(&from, &to, "abc-123").unwrap());
        assert_eq!(std::fs::read_to_string(to.join("projects/proj-1/abc-123.jsonl")).unwrap(), "line1\nline2\n");
        // 내용이 갈린 짧은 기록은 지킨다.
        std::fs::write(to.join("projects/proj-1/abc-123.jsonl"), "other\n").unwrap();
        assert!(copy_transcript(&from, &to, "abc-123").unwrap());
        assert_eq!(std::fs::read_to_string(to.join("projects/proj-1/abc-123.jsonl")).unwrap(), "other\n");
        // 대상이 더 길면(그쪽에서 더 이어 썼으면) 덮어쓰지 않는다.
        std::fs::write(to.join("projects/proj-1/abc-123.jsonl"), "longer longer longer\n").unwrap();
        assert!(copy_transcript(&from, &to, "abc-123").unwrap());
        assert_eq!(std::fs::read_to_string(to.join("projects/proj-1/abc-123.jsonl")).unwrap(), "longer longer longer\n");
    }

    /// 원본 기록 폴더가 있는데 읽지 못하면(파일 자리 등) "기록 없음"으로 보지 않고 실패한다(대화 ID를 지우지 않게).
    #[test]
    fn an_unreadable_source_is_an_error_not_a_missing_transcript() {
        let t = tempfile::tempdir().unwrap();
        let (from, to) = (t.path().join("a"), t.path().join("b"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("projects"), "not a folder").unwrap();
        assert!(copy_transcript(&from, &to, "abc").is_err());
    }

    #[test]
    fn a_missing_or_unsafe_conversation_is_not_copied() {
        let t = tempfile::tempdir().unwrap();
        let (from, to) = (t.path().join("a"), t.path().join("b"));
        std::fs::create_dir_all(from.join("projects")).unwrap();
        assert!(!copy_transcript(&from, &to, "nope").unwrap());
        for bad in ["", "../x", "a/b", "a\\b", "a.jsonl"] {
            transcript(&from, "p", "x", "1");
            assert!(!copy_transcript(&from, &to, bad).unwrap(), "{bad}");
        }
        assert!(!to.exists());
    }
}
