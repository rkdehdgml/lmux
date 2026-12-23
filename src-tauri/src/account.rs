#![allow(dead_code)]

use crate::identity;
use crate::rates::{RateLimits, fresh, identity_key, key_for_account};
use crate::usage::{WindowUsage, aggregate_codex_sessions, aggregate_folders};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, serde::Serialize)]
pub struct AccountSummary {
    pub name: String,
    pub kind: String,
    /// 로그인한 계정의 이메일. 알 수 없으면 `None`.
    pub email: Option<String>,
    pub paths: Vec<String>,
    /// 이 계정을 쓰는 곳: `windows`·`wsl`(같은 이메일이면 합쳐 둘 다).
    pub platforms: Vec<String>,
    pub usage: WindowUsage,
    /// 구독 한도. Claude는 statusLine으로 받은 값, Codex는 세션 기록의 마지막 값.
    #[serde(rename = "rateLimits")]
    pub rate_limits: Option<RateLimits>,
}

/// Claude 계정 키 → 설정 폴더. 계정 목록을 새로 만들 때 함께 바꿔 끼운다(`replace`).
pub struct ClaudeDirs(std::sync::Mutex<Vec<(String, PathBuf)>>, std::sync::Mutex<HashMap<String, std::time::Instant>>, FirstScan);

/// 앱을 켠 뒤 첫 WSL 계정 확인이 끝났는지. 창은 이것을 기다리지 않고 뜬다(재부팅 직후 `wsl.exe`는 몇 초 걸린다).
#[derive(Default)]
struct FirstScan(std::sync::Mutex<bool>, std::sync::Condvar);

/// 첫 확인을 기다리는 한도. `wsl.exe` 두 번의 한도(5초씩)와 `\\wsl$` 읽기보다 넉넉하다.
const SCAN_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// 사라질 때 첫 확인이 끝났다고 알린다: 확인하던 스레드가 패닉해도 기다리던 쪽이 풀린다.
pub struct ScanDone<'a>(&'a ClaudeDirs);

impl Drop for ScanDone<'_> {
    fn drop(&mut self) {
        let FirstScan(done, changed) = &self.0.2;
        *done.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        changed.notify_all();
    }
}

/// 못 읽는 홈(로그아웃·사용자 여럿)에서 `wsl.exe`를 계속 부르지 않게 하는 다시 만들기 최소 간격.
const REFRESH_GAP: std::time::Duration = std::time::Duration::from_secs(10);

impl ClaudeDirs {
    pub fn new(dirs: Vec<(String, PathBuf)>) -> Self {
        Self(std::sync::Mutex::new(dirs), Default::default(), FirstScan::default())
    }

    /// 첫 확인을 시작한다. 돌려준 값이 사라지면 끝난 것으로 본다.
    pub fn first_scan(&self) -> ScanDone<'_> {
        ScanDone(self)
    }

    /// 첫 확인이 끝날 때까지 기다린다(끝났으면 바로 돌아온다). WSL 계정까지 다 있어야 하는 일의 맨 앞에서,
    /// **작업 공간 잠금을 쥐지 않고** 부른다(쥔 채 기다리면 화면이 상태를 읽지 못한다). 한도를 넘기면 false.
    pub fn wait_scan(&self) -> bool {
        self.wait_scan_for(SCAN_WAIT)
    }

    fn wait_scan_for(&self, limit: std::time::Duration) -> bool {
        let FirstScan(done, changed) = &self.2;
        let done = done.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *changed.wait_timeout_while(done, limit, |done| !*done).unwrap_or_else(std::sync::PoisonError::into_inner).0
    }

    /// 세션을 시작하기 전: WSL 셸이면 첫 확인을 기다린다. 확인 전에는 지금 로그인을 몰라 개별 계정을 잘못 고를 수 있다.
    pub fn ready_for(&self, shell_id: &str) -> Result<(), String> {
        self.ready_within(shell_id, SCAN_WAIT)
    }

    fn ready_within(&self, shell_id: &str, limit: std::time::Duration) -> Result<(), String> {
        if !shell_id.starts_with("wsl:") || self.wait_scan_for(limit) {
            return Ok(());
        }
        Err("WSL이 아직 응답하지 않아요. 잠시 뒤 다시 열어 주세요".into())
    }

    /// 새 목록에 없는 키는 이전 폴더를 남긴다: `wsl.exe` 조회가 잠깐 실패하면 WSL 계정이 통째로 빠지기 때문이다.
    pub fn replace(&self, mut dirs: Vec<(String, PathBuf)>) {
        let mut all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let kept: Vec<_> = all.iter().filter(|(k, _)| !dirs.iter().any(|(n, _)| n == k)).cloned().collect();
        dirs.extend(kept);
        *all = dirs;
    }

    /// 이 계정 키의 설정 폴더(같은 키에 폴더가 여럿이면 어느 것인지 알 수 없으므로 None).
    pub fn dir(&self, key: &str) -> Option<PathBuf> {
        let all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut dirs = all.iter().filter(|(k, _)| k == key);
        match (dirs.next(), dirs.next()) {
            (Some((_, dir)), None) => Some(dir.clone()),
            _ => None,
        }
    }

    /// `dir`와 같되, 못 찾으면 목록을 지금 다시 만들어 한 번 더 찾는다(WSL이 방금 켜졌으면 60초 목록에 아직 없다).
    pub fn dir_or_refresh(&self, key: &str, list: impl FnOnce() -> Vec<(String, PathBuf)>) -> Option<PathBuf> {
        self.dir(key).or_else(|| {
            let mut last = self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(found) = self.dir(key) {
                return Some(found);
            }
            if last.get(key).is_some_and(|t| t.elapsed() < REFRESH_GAP) {
                return None;
            }
            self.replace(list());
            last.insert(key.to_string(), std::time::Instant::now());
            self.dir(key)
        })
    }

    pub fn keys(&self) -> Vec<String> {
        let all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // 프로필 키(세션별 계정)는 위치가 아니므로 위치 목록에서 뺀다.
        let mut keys: Vec<String> = all.iter().filter(|(k, _)| !crate::rates::is_profile_key(k)).map(|(k, _)| k.clone()).collect();
        keys.sort();
        keys.dedup();
        keys
    }

    /// 이 계정 키로 지금 로그인한 이메일.
    pub fn email(&self, key: &str) -> Option<String> {
        // 폴더만 복사하고 잠금을 풀어 파일을 읽는다.
        let dir = {
            let all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // 같은 WSL 배포판에 `.claude`를 가진 사용자가 여럿이면 누구 값인지 알 수 없다.
            let mut dirs = all.iter().filter(|(k, _)| k == key);
            match (dirs.next(), dirs.next()) {
                (Some((_, dir)), None) => dir.clone(),
                _ => return None,
            }
        };
        identity::claude_email(&dir)
    }

    /// 이메일을 못 읽으면 폴더 목록을 지금 다시 만들어 한 번 더 읽는다.
    /// WSL이 방금 켜졌으면 목록(60초마다 갱신)에 아직 없고, 그대로 두면 그 세션의 한도를 끝까지 버린다.
    pub fn email_or_refresh(&self, key: &str, list: impl FnOnce() -> Vec<(String, PathBuf)>) -> Option<String> {
        self.email(key).or_else(|| {
            // 검색이 끝날 때까지 잠금을 쥔다: 겹친 호출은 기다렸다가 그 결과를 읽는다.
            let mut last = self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(found) = self.email(key) {
                return Some(found);
            }
            if last.get(key).is_some_and(|t| t.elapsed() < REFRESH_GAP) {
                return None;
            }
            self.replace(list());
            last.insert(key.to_string(), std::time::Instant::now());
            self.email(key)
        })
    }
}

#[derive(Clone, PartialEq)]
enum AccountKind {
    Claude,
    Codex,
}

pub struct AccountRegistry {
    accounts: Vec<(String, Vec<PathBuf>, AccountKind)>,
    built: std::time::Instant,
}

impl Default for AccountRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl AccountRegistry {
    /// Windows 계정만. `wsl.exe`를 부르지 않아 창을 띄우기 전에 써도 된다.
    pub fn windows_only() -> Self {
        let mut accounts: Vec<(String, Vec<PathBuf>, AccountKind)> = Vec::new();

        if let Ok(profile) = std::env::var("USERPROFILE") {
            let claude_path = PathBuf::from(&profile).join(".claude");
            if claude_path.is_dir() {
                accounts.push(("Claude".to_string(), vec![claude_path], AccountKind::Claude));
            }
            let codex_path = PathBuf::from(&profile).join(".codex");
            if codex_path.is_dir() {
                accounts.push(("Codex".to_string(), vec![codex_path], AccountKind::Codex));
            }
        }
        Self { accounts, built: std::time::Instant::now() }
    }

    pub fn new() -> Self {
        let mut accounts = Self::windows_only().accounts;
        let distros = crate::shell::wsl_running_distros();
        for (name, path) in wsl_dot_dirs(&distros, ".claude") {
            accounts.push((name, vec![path], AccountKind::Claude));
        }
        // WSL의 Codex는 WSL 안에 기록을 남긴다.
        for (name, path) in wsl_dot_dirs(&distros, ".codex") {
            accounts.push((format!("{name} Codex"), vec![path], AccountKind::Codex));
        }

        Self { accounts, built: std::time::Instant::now() }
    }

    /// 만든 지 `max`가 지났는가(WSL이 나중에 켜지거나 계정이 늘어도 따라가려고 주기적으로 다시 만든다).
    pub fn is_stale(&self, max: std::time::Duration) -> bool {
        self.built.elapsed() >= max
    }

    /// Claude 계정 키 → 설정 폴더. statusLine을 받을 때 집계 잠금 없이 이메일을 읽으려고 따로 둔다.
    pub fn claude_dirs(&self) -> ClaudeDirs {
        ClaudeDirs::new(self.claude_dir_list())
    }

    pub fn claude_dir_list(&self) -> Vec<(String, PathBuf)> {
        let claude = self.accounts.iter().filter(|(_, _, kind)| *kind == AccountKind::Claude);
        claude.filter_map(|(name, paths, _)| Some((key_for_account(name), paths.first()?.clone()))).collect()
    }

    /// WSL Codex 범위(`wsl:<배포판>`) → `.codex` 폴더. 한 배포판에 사용자가 여럿이면 어느 것인지 알 수 없어 뺀다.
    pub fn wsl_codex_dirs(&self) -> Vec<(String, PathBuf)> {
        let wsl: Vec<(String, PathBuf)> = self
            .accounts
            .iter()
            .filter(|(name, _, kind)| *kind == AccountKind::Codex && name.starts_with("WSL:"))
            .filter_map(|(name, paths, _)| Some((key_for_account(name), paths.first()?.clone())))
            .collect();
        wsl.iter().filter(|(k, _)| wsl.iter().filter(|(o, _)| o == k).count() == 1).cloned().collect()
    }

    /// `rates`는 계정 키(`rates::key_for_account`) → Claude가 알려 준 한도.
    /// `profiles`는 세션이 개별 계정으로 쓰는 Claude 프로필 폴더(이름은 `WSL:<배포판>/…` 또는 `Windows/…`).
    /// 결과는 Claude 계정이 먼저, 그다음 Codex(헤더 왼쪽부터 Claude).
    pub fn all_summaries(
        &self,
        now_ms: u64,
        utc_offset_min: i64,
        rates: &HashMap<String, RateLimits>,
        profiles: &[(String, PathBuf)],
    ) -> Vec<AccountSummary> {
        let mut summaries: Vec<AccountSummary> = Vec::new();
        let extra: Vec<(String, Vec<PathBuf>, AccountKind)> =
            profiles.iter().map(|(n, p)| (n.clone(), vec![p.clone()], AccountKind::Claude)).collect();
        for summary in self
            .accounts
            .iter()
            .chain(extra.iter())
            .map(|(name, paths, kind)| {
                // Claude는 같은 계정 폴더를 모두 모은 뒤 아래에서 한 번에 센다(복사된 대화 기록을 두 번 세지 않게).
                let mut combined = WindowUsage::default();
                if matches!(kind, AccountKind::Codex) {
                    for path in paths {
                        merge_window(&mut combined, &aggregate_codex_sessions(path, now_ms, utc_offset_min));
                    }
                }
                let kind_str = match kind {
                    AccountKind::Claude => "claude",
                    AccountKind::Codex => "codex",
                };
                // 로그아웃한 계정은 이메일이 남아 있어도 없는 것으로 본다(헤더에서 빠진다).
                let email = paths.first().and_then(|p| match kind {
                    AccountKind::Claude => identity::claude_logged_in(p).then(|| identity::claude_email(p)).flatten(),
                    AccountKind::Codex => identity::codex_email(p),
                });
                AccountSummary {
                    name: name.clone(),
                    kind: kind_str.to_string(),
                    paths: paths
                        .iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect(),
                    platforms: vec![(if name.starts_with("WSL:") { "wsl" } else { "windows" }).to_string()],
                    usage: combined,
                    rate_limits: match kind {
                        AccountKind::Claude => rates.get(&identity_key(&key_for_account(name), email.as_deref())).cloned(),
                        AccountKind::Codex => paths.first().and_then(|p| identity::codex_rate_limits(p)),
                    }
                    .map(|r| fresh(r, now_ms))
                    .filter(|r| !r.is_empty()),
                    email,
                }
            })
        {
            // 같은 이메일로 로그인한 같은 종류의 계정(PowerShell·WSL 등)은 한 계정이다: 사용량은 합치고 한도는 하나만 둔다.
            let same = summary.email.as_deref().and_then(|e| {
                summaries.iter().position(|a| a.kind == summary.kind && a.email.as_deref().is_some_and(|o| o.eq_ignore_ascii_case(e)))
            });
            match same {
                Some(i) => {
                    let first = &mut summaries[i];
                    merge_window(&mut first.usage, &summary.usage);
                    first.paths.extend(summary.paths);
                    for p in summary.platforms {
                        if !first.platforms.contains(&p) {
                            first.platforms.push(p);
                        }
                    }
                    // 가장 최근에 받은 값(Codex는 홈마다 기록 시각이 다르다. Claude는 같은 저장값이다).
                    first.rate_limits = [first.rate_limits.take(), summary.rate_limits].into_iter().flatten().max_by_key(|r| r.updated_ms);
                }
                None => summaries.push(summary),
            }
        }
        // 앞(기본 폴더 계정)이 먼저 센 메시지는 뒤(세션 프로필) 계정에서 빼서 계정 사이에도 겹치지 않게 한다.
        // 로그아웃한 계정(이메일 없음)은 화면에서 빠지므로 메시지를 선점하지 않는다.
        let mut claimed = std::collections::HashSet::new();
        for summary in summaries.iter_mut().filter(|a| a.kind == "claude") {
            let roots: Vec<PathBuf> = summary.paths.iter().map(PathBuf::from).collect();
            let mut own = std::collections::HashSet::new();
            let set = if summary.email.is_some() { &mut claimed } else { &mut own };
            summary.usage = aggregate_folders(&roots, now_ms, utc_offset_min, set);
        }
        summaries.sort_by_key(|a| a.kind != "claude"); // 안정 정렬: 같은 종류 안의 순서는 그대로
        summaries
    }
}

fn merge_window(dst: &mut WindowUsage, src: &WindowUsage) {
    dst.today.add(&src.today);
    dst.five_hour.add(&src.five_hour);
    dst.seven_day.add(&src.seven_day);
}

/// `wait_scan`을 비동기 명령에서 기다린다: 명령을 돌리는 작업 스레드를 붙잡지 않는다(화면이 상태를 읽는 명령도 같은 스레드를 쓴다).
pub async fn scanned(app: &tauri::AppHandle) {
    use tauri::Manager;
    let app = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || app.state::<ClaudeDirs>().wait_scan()).await;
}

/// Claude 설정 폴더만 지금 다시 찾는다(이메일 확인용).
pub fn scan_claude_dirs() -> Vec<(String, PathBuf)> {
    let windows = std::env::var("USERPROFILE").ok().map(|p| PathBuf::from(p).join(".claude")).filter(|p| p.is_dir());
    let mut dirs: Vec<_> = windows.map(|p| ("default".to_string(), p)).into_iter().collect();
    let wsl = wsl_dot_dirs(&crate::shell::wsl_running_distros(), ".claude");
    dirs.extend(wsl.into_iter().map(|(name, path)| (key_for_account(&name), path)));
    dirs
}

/// 켜진 WSL 배포판의 모든 사용자 `.codex` 폴더(Windows에서 읽는 `\\wsl$` 경로).
pub fn wsl_codex_homes(distro: &str) -> Vec<PathBuf> {
    let mut homes: Vec<PathBuf> = wsl_dot_dirs(&[distro.to_string()], ".codex").into_iter().map(|(_, p)| p).collect();
    let root = PathBuf::from(format!(r"\\wsl$\{distro}\root\.codex"));
    if root.is_dir() {
        homes.push(root);
    }
    homes
}

fn wsl_dot_dirs(distros: &[String], dir: &str) -> Vec<(String, PathBuf)> {
    let mut result = Vec::new();
    // 꺼진 WSL은 깨우지 않는다(`\\wsl$`를 읽으면 시작된다). 켜진 배포판의 계정만 보인다.
    for distro in distros {
        let home_root = PathBuf::from(format!(r"\\wsl$\{distro}\home"));
        let Ok(entries) = std::fs::read_dir(&home_root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path().join(dir);
            if path.is_dir() {
                let user_name = entry.file_name().to_string_lossy().into_owned();
                result.push((format!("WSL:{distro}/{user_name}"), path));
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Window;

    const SHORT: std::time::Duration = std::time::Duration::from_millis(30);

    #[test]
    fn a_wsl_session_waits_for_the_first_account_scan() {
        let dirs = ClaudeDirs::new(Vec::new());
        assert!(dirs.ready_within("wsl:Ubuntu", SHORT).is_err());
        std::thread::scope(|s| {
            let scan = dirs.first_scan();
            let waiting = s.spawn(|| dirs.ready_for("wsl:Ubuntu").map(|()| dirs.dir("wsl:Ubuntu")));
            std::thread::sleep(SHORT);
            assert!(!waiting.is_finished());
            dirs.replace(vec![("wsl:Ubuntu".into(), PathBuf::from("found"))]);
            drop(scan);
            assert_eq!(waiting.join().unwrap(), Ok(Some(PathBuf::from("found"))));
        });
        assert!(dirs.wait_scan_for(std::time::Duration::ZERO));
    }

    #[test]
    fn a_windows_session_does_not_wait_for_the_account_scan() {
        let dirs = ClaudeDirs::new(Vec::new());
        for shell in ["powershell", "gitbash", "cmd"] {
            assert_eq!(dirs.ready_within(shell, std::time::Duration::ZERO), Ok(()));
        }
    }

    #[test]
    fn a_failed_account_scan_still_releases_the_waiters() {
        let dirs = ClaudeDirs::new(Vec::new());
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _scan = dirs.first_scan();
            panic!("scan failed");
        }));
        assert!(failed.is_err());
        assert!(dirs.wait_scan_for(std::time::Duration::ZERO));
    }

    #[test]
    fn the_list_used_before_the_window_opens_has_no_wsl_accounts() {
        assert!(AccountRegistry::windows_only().accounts.iter().all(|(name, ..)| !name.starts_with("WSL:")));
    }

    #[test]
    fn the_login_email_follows_a_replaced_folder_list() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for (dir, email) in [(&a, "a@x.com"), (&b, "b@x.com")] {
            std::fs::write(dir.path().join(".claude.json"), format!(r#"{{"oauthAccount":{{"emailAddress":"{email}"}}}}"#)).unwrap();
        }
        let dirs = ClaudeDirs::new(vec![("default".to_string(), a.path().to_path_buf())]);
        assert_eq!(dirs.email("default").as_deref(), Some("a@x.com"));
        dirs.replace(vec![("default".to_string(), b.path().to_path_buf())]);
        assert_eq!(dirs.email("default").as_deref(), Some("b@x.com"));
    }

    #[test]
    fn a_registry_older_than_the_limit_is_stale() {
        let mut reg = AccountRegistry { accounts: Vec::new(), built: std::time::Instant::now() };
        assert!(!reg.is_stale(std::time::Duration::from_secs(60)));
        reg.built = std::time::Instant::now() - std::time::Duration::from_secs(120);
        assert!(reg.is_stale(std::time::Duration::from_secs(60)));
    }

    #[test]
    fn registry_new_includes_windows_claude() {
        let reg = AccountRegistry::new();
        let _ = reg.all_summaries(crate::usage::now_ms(), 0, &HashMap::new(), &[]);
    }

    fn one_account() -> (tempfile::TempDir, AccountRegistry) {
        let dir = tempfile::tempdir().unwrap();
        let reg = AccountRegistry {
            accounts: vec![("Claude".to_string(), vec![dir.path().to_path_buf()], AccountKind::Claude)],
            built: std::time::Instant::now(),
        };
        (dir, reg)
    }

    fn rates(resets_at: u64) -> HashMap<String, RateLimits> {
        let w = Window {
            used_percentage: 23.5,
            resets_at,
        };
        let limits = RateLimits {
            five_hour: Some(w),
            seven_day: None,
            updated_ms: 1,
        };
        // one_account의 설정 폴더에는 로그인 이메일이 없다.
        HashMap::from([(identity_key("default", None), limits)])
    }

    #[test]
    fn without_a_report_from_claude_no_limit_is_shown() {
        let (_dir, reg) = one_account();
        let summaries = reg.all_summaries(crate::usage::now_ms(), 0, &HashMap::new(), &[]);
        assert_eq!(summaries.len(), 1);
        assert!(summaries[0].rate_limits.is_none());
    }

    #[test]
    fn the_limit_claude_reported_is_attached_to_its_account() {
        let (_dir, reg) = one_account();
        let now = crate::usage::now_ms();
        let shown = reg.all_summaries(now, 0, &rates(now / 1000 + 3600), &[])[0]
            .rate_limits
            .clone()
            .unwrap();
        assert_eq!(shown.five_hour.unwrap().used_percentage, 23.5);
    }

    #[test]
    fn after_switching_the_login_the_previous_accounts_limit_is_not_shown() {
        let (dir, reg) = one_account();
        let login = |email: &str| {
            let json = format!(r#"{{"oauthAccount":{{"emailAddress":"{email}"}}}}"#);
            std::fs::write(dir.path().join(".claude.json"), json).unwrap();
        };
        let now = crate::usage::now_ms();
        let mut map = HashMap::new();
        let old = rates(now / 1000 + 3600).into_values().next().unwrap();
        map.insert(identity_key("default", Some("old@x.com")), old);
        login("old@x.com");
        assert!(reg.all_summaries(now, 0, &map, &[])[0].rate_limits.is_some());
        assert_eq!(reg.claude_dirs().email("default").as_deref(), Some("old@x.com"));
        login("new@x.com");
        let shown = &reg.all_summaries(now, 0, &map, &[])[0];
        assert_eq!(shown.email.as_deref(), Some("new@x.com"));
        assert!(shown.rate_limits.is_none());
    }

    #[test]
    fn the_same_login_in_two_homes_is_one_account() {
        // PowerShell(Claude)과 WSL에 같은 이메일로 로그인했으면 한 계정이다: 사용량은 합치고 한도는 하나다.
        let login = |dir: &std::path::Path, email: &str| {
            std::fs::write(dir.join(".claude.json"), format!(r#"{{"oauthAccount":{{"emailAddress":"{email}"}}}}"#)).unwrap();
        };
        let (win, wsl, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        login(win.path(), "Me@x.com");
        login(wsl.path(), "me@x.com");
        login(other.path(), "else@x.com");
        let reg = AccountRegistry {
            accounts: vec![
                ("Claude".to_string(), vec![win.path().to_path_buf()], AccountKind::Claude),
                ("WSL:Ubuntu/user".to_string(), vec![wsl.path().to_path_buf()], AccountKind::Claude),
                ("WSL:Ubuntu/other".to_string(), vec![other.path().to_path_buf()], AccountKind::Claude),
            ],
            built: std::time::Instant::now(),
        };
        let now = crate::usage::now_ms();
        let w = Window { used_percentage: 32.0, resets_at: now / 1000 + 3600 };
        let limits = RateLimits { five_hour: Some(w), seven_day: None, updated_ms: 1 };
        let map = HashMap::from([(identity_key("default", Some("me@x.com")), limits)]);
        let shown = reg.all_summaries(now, 0, &map, &[]);
        assert_eq!(shown.len(), 2, "같은 이메일은 한 줄: {:?}", shown.iter().map(|a| &a.name).collect::<Vec<_>>());
        assert_eq!(shown[0].name, "Claude");
        assert_eq!(shown[0].paths.len(), 2, "두 폴더의 사용량을 합친다");
        assert_eq!(shown[0].platforms, ["windows", "wsl"], "합친 계정은 두 곳 모두");
        assert_eq!(shown[1].platforms, ["wsl"]);
        assert_eq!(shown[0].rate_limits.as_ref().unwrap().five_hour.as_ref().unwrap().used_percentage, 32.0);
        assert_eq!(shown[1].email.as_deref(), Some("else@x.com"));
        assert!(shown[1].rate_limits.is_none(), "다른 계정에는 보이지 않는다");
    }

    #[test]
    fn session_profile_logins_are_shown_too_and_claude_comes_before_codex() {
        // WSL에서 A 세션은 기본 로그인(회사), B 세션은 개별 계정 프로필(개인)을 쓰면 두 계정이 모두 보인다.
        let login = |dir: &std::path::Path, email: &str| {
            std::fs::write(dir.join(".claude.json"), format!(r#"{{"oauthAccount":{{"emailAddress":"{email}"}}}}"#)).unwrap();
        };
        let (codex, wsl, profile) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        login(wsl.path(), "work@x.com");
        login(profile.path(), "me@x.com");
        let reg = AccountRegistry {
            accounts: vec![
                ("Codex".to_string(), vec![codex.path().to_path_buf()], AccountKind::Codex),
                ("WSL:Ubuntu/user".to_string(), vec![wsl.path().to_path_buf()], AccountKind::Claude),
            ],
            built: std::time::Instant::now(),
        };
        let now = crate::usage::now_ms();
        let w = Window { used_percentage: 40.0, resets_at: now / 1000 + 3600 };
        let map = HashMap::from([(identity_key("wsl:Ubuntu/me@x.com", Some("me@x.com")), RateLimits { five_hour: Some(w), seven_day: None, updated_ms: 1 })]);
        let shown = reg.all_summaries(now, 0, &map, &[("WSL:Ubuntu/me@x.com".to_string(), profile.path().to_path_buf())]);
        let names: Vec<_> = shown.iter().map(|a| (a.kind.as_str(), a.email.clone())).collect();
        assert_eq!(names[0], ("claude", Some("work@x.com".to_string())), "{names:?}");
        assert_eq!(names[1], ("claude", Some("me@x.com".to_string())), "{names:?}");
        assert_eq!(names[2].0, "codex", "Codex는 Claude 뒤");
        assert_eq!(shown[1].platforms, ["wsl"]);
        assert_eq!(shown[1].rate_limits.as_ref().unwrap().five_hour.as_ref().unwrap().used_percentage, 40.0, "프로필 세션의 한도");
    }

    #[test]
    fn a_conversation_copied_into_a_profile_is_counted_once() {
        // 계정을 바꿔 이은 대화는 기본 폴더의 기록이 프로필로 복사된다: 같은 메시지를 두 계정(또는 한 계정의 두 폴더)에서 두 번 세지 않는다.
        let ts = "2026-11-28T00:30:00.000Z";
        let now = crate::usage::iso_to_unix_ms(ts).unwrap() + 60_000;
        let write = |dir: &std::path::Path, email: &str, ids: &[&str]| {
            std::fs::write(dir.join(".claude.json"), format!(r#"{{"oauthAccount":{{"emailAddress":"{email}"}}}}"#)).unwrap();
            let proj = dir.join("projects/p");
            std::fs::create_dir_all(&proj).unwrap();
            let lines: Vec<String> = ids.iter().map(|id| format!(r#"{{"type":"assistant","timestamp":"{ts}","message":{{"id":"{id}","usage":{{"input_tokens":10,"output_tokens":1}}}}}}"#)).collect();
            std::fs::write(proj.join("c.jsonl"), lines.join("\n")).unwrap();
        };
        let (base, profile) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        write(base.path(), "work@x.com", &["m1"]);
        let reg = AccountRegistry {
            accounts: vec![("WSL:U/user".to_string(), vec![base.path().to_path_buf()], AccountKind::Claude)],
            built: std::time::Instant::now(),
        };
        // 다른 계정 프로필: 복사된 m1은 앞 계정 몫, 새 m2만 프로필 몫
        write(profile.path(), "me@x.com", &["m1", "m2"]);
        let shown = reg.all_summaries(now, 0, &HashMap::new(), &[("WSL:U/me@x.com".to_string(), profile.path().to_path_buf())]);
        assert_eq!((shown[0].usage.today.input, shown[1].usage.today.input), (10, 10));
        // 같은 계정 프로필: 한 계정으로 합치고 m1은 한 번
        write(profile.path(), "work@x.com", &["m1", "m2"]);
        let shown = reg.all_summaries(now, 0, &HashMap::new(), &[("WSL:U/work@x.com".to_string(), profile.path().to_path_buf())]);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].usage.today.input, 20);
        // 로그아웃한 기본 폴더는 메시지를 선점하지 않는다
        write(profile.path(), "me@x.com", &["m1", "m2"]);
        std::fs::write(base.path().join(".credentials.json"), r#"{"mcpOAuth":{}}"#).unwrap();
        let shown = reg.all_summaries(now, 0, &HashMap::new(), &[("WSL:U/me@x.com".to_string(), profile.path().to_path_buf())]);
        let me = shown.iter().find(|a| a.email.as_deref() == Some("me@x.com")).unwrap();
        assert_eq!(me.usage.today.input, 20);
    }

    #[test]
    fn a_logged_out_claude_folder_has_no_email_even_if_the_old_one_is_left() {
        let (dir, reg) = one_account();
        std::fs::write(dir.path().join(".claude.json"), r#"{"oauthAccount":{"emailAddress":"old@x.com"}}"#).unwrap();
        let shown = |reg: &AccountRegistry| reg.all_summaries(crate::usage::now_ms(), 0, &HashMap::new(), &[])[0].email.clone();
        assert_eq!(shown(&reg).as_deref(), Some("old@x.com"), "인증 파일이 없으면 이메일로만 판단한다");
        std::fs::write(dir.path().join(".credentials.json"), r#"{"mcpOAuth":{}}"#).unwrap();
        assert_eq!(shown(&reg), None, "로그인 항목이 없으면 로그아웃");
        std::fs::write(dir.path().join(".credentials.json"), r#"{"claudeAiOauth":{"accessToken":"x"}}"#).unwrap();
        assert_eq!(shown(&reg).as_deref(), Some("old@x.com"));
    }

    #[test]
    fn codex_homes_with_one_login_show_the_latest_limit() {
        use base64::Engine;
        let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"email":"me@x.com"}"#);
        let now = crate::usage::now_ms();
        let home = |used: u32, time: &str| {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("auth.json"), format!(r#"{{"tokens":{{"id_token":"a.{claims}.s"}}}}"#)).unwrap();
            std::fs::create_dir(dir.path().join("sessions")).unwrap();
            let line = format!(r#"{{"timestamp":"{time}","payload":{{"rate_limits":{{"primary":{{"used_percent":{used},"window_minutes":10080,"resets_at":{}}}}}}}}}"#, now / 1000 + 3600);
            std::fs::write(dir.path().join("sessions/r.jsonl"), line).unwrap();
            dir
        };
        let (old, new) = (home(4, "2026-01-01T00:00:00Z"), home(12, "2026-01-02T00:00:00Z"));
        let reg = AccountRegistry {
            accounts: vec![
                ("Codex".to_string(), vec![old.path().to_path_buf()], AccountKind::Codex),
                ("WSL:U/u Codex".to_string(), vec![new.path().to_path_buf()], AccountKind::Codex),
            ],
            built: std::time::Instant::now(),
        };
        let shown = reg.all_summaries(now, 0, &HashMap::new(), &[]);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].rate_limits.as_ref().unwrap().seven_day.as_ref().unwrap().used_percentage, 12.0);
    }

    #[test]
    fn wsl_codex_scopes_skip_distros_with_more_than_one_home() {
        let p = |s: &str| PathBuf::from(s);
        let reg = AccountRegistry {
            accounts: vec![
                ("Codex".to_string(), vec![p("w")], AccountKind::Codex),
                ("WSL:U/a Codex".to_string(), vec![p("u")], AccountKind::Codex),
                ("WSL:D/a Codex".to_string(), vec![p("d1")], AccountKind::Codex),
                ("WSL:D/b Codex".to_string(), vec![p("d2")], AccountKind::Codex),
                ("WSL:U/a".to_string(), vec![p("claude")], AccountKind::Claude),
            ],
            built: std::time::Instant::now(),
        };
        assert_eq!(reg.wsl_codex_dirs(), vec![("wsl:U".to_string(), p("u"))]);
    }

    #[test]
    fn an_unknown_login_is_read_again_from_a_fresh_folder_list() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".claude.json"), r#"{"oauthAccount":{"emailAddress":"a@x.com"}}"#).unwrap();
        let dirs = ClaudeDirs::new(Vec::new());
        let got = dirs.email_or_refresh("wsl:U", || vec![("wsl:U".into(), dir.path().to_path_buf())]);
        assert_eq!(got.as_deref(), Some("a@x.com"));
        assert_eq!(dirs.email_or_refresh("wsl:U", || panic!("읽혔으면 다시 만들지 않는다")), got);
    }

    #[test]
    fn a_failed_scan_keeps_the_known_folders_and_is_not_repeated_at_once() {
        let (dir, _) = one_account();
        std::fs::write(dir.path().join(".claude.json"), r#"{"oauthAccount":{"emailAddress":"a@x.com"}}"#).unwrap();
        let dirs = ClaudeDirs::new(vec![("wsl:U".into(), dir.path().to_path_buf())]);
        dirs.replace(Vec::new());
        assert_eq!(dirs.email("wsl:U").as_deref(), Some("a@x.com"));
        assert_eq!(dirs.email_or_refresh("wsl:none", Vec::new), None);
        assert_eq!(dirs.email_or_refresh("wsl:none", || panic!("간격 안에는 다시 만들지 않는다")), None);
    }

    #[test]
    fn two_users_behind_one_key_have_no_known_email() {
        let (dir, _) = one_account();
        std::fs::write(dir.path().join(".claude.json"), r#"{"oauthAccount":{"emailAddress":"a@x.com"}}"#).unwrap();
        let path = dir.path().to_path_buf();
        let one = ClaudeDirs::new(vec![("wsl:U".into(), path.clone())]);
        let two = ClaudeDirs::new(vec![("wsl:U".into(), path.clone()), ("wsl:U".into(), path)]);
        assert_eq!(one.email("wsl:U").as_deref(), Some("a@x.com"));
        assert_eq!(two.email("wsl:U"), None);
    }

    #[test]
    fn a_limit_past_its_reset_time_is_not_shown() {
        let (_dir, reg) = one_account();
        let now = crate::usage::now_ms();
        assert!(
            reg.all_summaries(now, 0, &rates(now / 1000 - 1), &[])[0]
                .rate_limits
                .is_none()
        );
    }
}
