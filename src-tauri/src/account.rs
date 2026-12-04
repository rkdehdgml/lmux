#![allow(dead_code)]

use crate::identity;
use crate::rates::{RateLimits, fresh, identity_key, key_for_account};
use crate::usage::{WindowUsage, aggregate_codex_sessions, aggregate_folder};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, serde::Serialize)]
pub struct AccountSummary {
    pub name: String,
    pub kind: String,
    /// 로그인한 계정의 이메일. 알 수 없으면 `None`.
    pub email: Option<String>,
    pub paths: Vec<String>,
    pub usage: WindowUsage,
    /// 구독 한도. Claude는 statusLine으로 받은 값, Codex는 세션 기록의 마지막 값.
    #[serde(rename = "rateLimits")]
    pub rate_limits: Option<RateLimits>,
}

/// Claude 계정 키 → 설정 폴더. 계정 목록을 새로 만들 때 함께 바꿔 끼운다(`replace`).
pub struct ClaudeDirs(std::sync::Mutex<Vec<(String, PathBuf)>>);

impl ClaudeDirs {
    pub fn new(dirs: Vec<(String, PathBuf)>) -> Self {
        Self(std::sync::Mutex::new(dirs))
    }

    pub fn replace(&self, dirs: Vec<(String, PathBuf)>) {
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = dirs;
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
    pub fn new() -> Self {
        let mut accounts: Vec<(String, Vec<PathBuf>, AccountKind)> = Vec::new();

        if let Ok(profile) = std::env::var("USERPROFILE") {
            let claude_path = PathBuf::from(&profile).join(".claude");
            if claude_path.is_dir() {
                accounts.push(("기본 계정".to_string(), vec![claude_path], AccountKind::Claude));
            }
            let codex_path = PathBuf::from(&profile).join(".codex");
            if codex_path.is_dir() {
                accounts.push(("Codex".to_string(), vec![codex_path], AccountKind::Codex));
            }
        }

        for (name, path) in wsl_claude_paths() {
            accounts.push((name, vec![path], AccountKind::Claude));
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

    /// `rates`는 계정 키(`rates::key_for_account`) → Claude가 알려 준 한도.
    pub fn all_summaries(
        &self,
        now_ms: u64,
        utc_offset_min: i64,
        rates: &HashMap<String, RateLimits>,
    ) -> Vec<AccountSummary> {
        let mut summaries: Vec<AccountSummary> = Vec::new();
        for summary in self
            .accounts
            .iter()
            .map(|(name, paths, kind)| {
                let mut combined = WindowUsage::default();
                for path in paths {
                    let usage = match kind {
                        AccountKind::Claude => aggregate_folder(path, now_ms, utc_offset_min),
                        AccountKind::Codex => {
                            aggregate_codex_sessions(path, now_ms, utc_offset_min)
                        }
                    };
                    merge_window(&mut combined, &usage);
                }
                let kind_str = match kind {
                    AccountKind::Claude => "claude",
                    AccountKind::Codex => "codex",
                };
                let email = paths.first().and_then(|p| match kind {
                    AccountKind::Claude => identity::claude_email(p),
                    AccountKind::Codex => identity::codex_email(p),
                });
                AccountSummary {
                    name: name.clone(),
                    kind: kind_str.to_string(),
                    paths: paths
                        .iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect(),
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
            // 같은 이메일로 로그인한 Claude 계정(PowerShell·WSL 등)은 한 계정이다: 사용량은 합치고 한도는 하나만 둔다.
            let same = summary.email.as_deref().filter(|_| summary.kind == "claude").and_then(|e| {
                summaries.iter().position(|a| a.kind == "claude" && a.email.as_deref().is_some_and(|o| o.eq_ignore_ascii_case(e)))
            });
            match same {
                Some(i) => {
                    let first = &mut summaries[i];
                    merge_window(&mut first.usage, &summary.usage);
                    first.paths.extend(summary.paths);
                    first.rate_limits = first.rate_limits.take().or(summary.rate_limits);
                }
                None => summaries.push(summary),
            }
        }
        summaries
    }
}

fn merge_window(dst: &mut WindowUsage, src: &WindowUsage) {
    dst.today.add(&src.today);
    dst.five_hour.add(&src.five_hour);
    dst.seven_day.add(&src.seven_day);
}

fn wsl_claude_paths() -> Vec<(String, PathBuf)> {
    let mut result = Vec::new();
    // 꺼진 WSL은 깨우지 않는다(`\\wsl$`를 읽으면 시작된다). 켜진 배포판의 계정만 보인다.
    for distro in crate::shell::wsl_running_distros() {
        let home_root = PathBuf::from(format!(r"\\wsl$\{distro}\home"));
        let Ok(entries) = std::fs::read_dir(&home_root) else {
            continue;
        };
        for entry in entries.flatten() {
            let claude_path = entry.path().join(".claude");
            if claude_path.is_dir() {
                let user_name = entry.file_name().to_string_lossy().into_owned();
                result.push((format!("WSL:{distro}/{user_name}"), claude_path));
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Window;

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
        let _ = reg.all_summaries(crate::usage::now_ms(), 0, &HashMap::new());
    }

    fn one_account() -> (tempfile::TempDir, AccountRegistry) {
        let dir = tempfile::tempdir().unwrap();
        let reg = AccountRegistry {
            accounts: vec![("기본 계정".to_string(), vec![dir.path().to_path_buf()], AccountKind::Claude)],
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
        let summaries = reg.all_summaries(crate::usage::now_ms(), 0, &HashMap::new());
        assert_eq!(summaries.len(), 1);
        assert!(summaries[0].rate_limits.is_none());
    }

    #[test]
    fn the_limit_claude_reported_is_attached_to_its_account() {
        let (_dir, reg) = one_account();
        let now = crate::usage::now_ms();
        let shown = reg.all_summaries(now, 0, &rates(now / 1000 + 3600))[0]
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
        assert!(reg.all_summaries(now, 0, &map)[0].rate_limits.is_some());
        assert_eq!(reg.claude_dirs().email("default").as_deref(), Some("old@x.com"));
        login("new@x.com");
        let shown = &reg.all_summaries(now, 0, &map)[0];
        assert_eq!(shown.email.as_deref(), Some("new@x.com"));
        assert!(shown.rate_limits.is_none());
    }

    #[test]
    fn the_same_login_in_two_homes_is_one_account() {
        // PowerShell(기본 계정)과 WSL에 같은 이메일로 로그인했으면 한 계정이다: 사용량은 합치고 한도는 하나다.
        let login = |dir: &std::path::Path, email: &str| {
            std::fs::write(dir.join(".claude.json"), format!(r#"{{"oauthAccount":{{"emailAddress":"{email}"}}}}"#)).unwrap();
        };
        let (win, wsl, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        login(win.path(), "Me@x.com");
        login(wsl.path(), "me@x.com");
        login(other.path(), "else@x.com");
        let reg = AccountRegistry {
            accounts: vec![
                ("기본 계정".to_string(), vec![win.path().to_path_buf()], AccountKind::Claude),
                ("WSL:Ubuntu/dhkang".to_string(), vec![wsl.path().to_path_buf()], AccountKind::Claude),
                ("WSL:Ubuntu/other".to_string(), vec![other.path().to_path_buf()], AccountKind::Claude),
            ],
            built: std::time::Instant::now(),
        };
        let now = crate::usage::now_ms();
        let w = Window { used_percentage: 32.0, resets_at: now / 1000 + 3600 };
        let limits = RateLimits { five_hour: Some(w), seven_day: None, updated_ms: 1 };
        let map = HashMap::from([(identity_key("default", Some("me@x.com")), limits)]);
        let shown = reg.all_summaries(now, 0, &map);
        assert_eq!(shown.len(), 2, "같은 이메일은 한 줄: {:?}", shown.iter().map(|a| &a.name).collect::<Vec<_>>());
        assert_eq!(shown[0].name, "기본 계정");
        assert_eq!(shown[0].paths.len(), 2, "두 폴더의 사용량을 합친다");
        assert_eq!(shown[0].rate_limits.as_ref().unwrap().five_hour.as_ref().unwrap().used_percentage, 32.0);
        assert_eq!(shown[1].email.as_deref(), Some("else@x.com"));
        assert!(shown[1].rate_limits.is_none(), "다른 계정에는 보이지 않는다");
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
            reg.all_summaries(now, 0, &rates(now / 1000 - 1))[0]
                .rate_limits
                .is_none()
        );
    }
}
