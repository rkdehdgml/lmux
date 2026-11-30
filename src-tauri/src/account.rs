#![allow(dead_code)]

use crate::rates::{RateLimits, fresh, key_for_account};
use crate::usage::{WindowUsage, aggregate_folder};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, serde::Serialize)]
pub struct AccountSummary {
    pub name: String,
    pub paths: Vec<String>,
    pub usage: WindowUsage,
    /// Claude가 알려 준 구독 한도. 이 계정으로 띄운 세션이 아직 응답하지 않았으면 `None`.
    #[serde(rename = "rateLimits")]
    pub rate_limits: Option<RateLimits>,
}

pub struct AccountRegistry {
    accounts: Vec<(String, Vec<PathBuf>)>,
}

impl Default for AccountRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl AccountRegistry {
    pub fn new() -> Self {
        let mut accounts: Vec<(String, Vec<PathBuf>)> = Vec::new();

        if let Ok(profile) = std::env::var("USERPROFILE") {
            let path = PathBuf::from(profile).join(".claude");
            if path.is_dir() {
                accounts.push(("기본 계정".to_string(), vec![path]));
            }
        }

        for (name, path) in wsl_claude_paths() {
            accounts.push((name, vec![path]));
        }

        Self { accounts }
    }

    /// `rates`는 계정 키(`rates::key_for_account`) → Claude가 알려 준 한도.
    pub fn all_summaries(
        &self,
        now_ms: u64,
        utc_offset_min: i64,
        rates: &HashMap<String, RateLimits>,
    ) -> Vec<AccountSummary> {
        self.accounts
            .iter()
            .map(|(name, paths)| {
                let mut combined = WindowUsage::default();
                for path in paths {
                    merge_window(
                        &mut combined,
                        &aggregate_folder(path, now_ms, utc_offset_min),
                    );
                }
                AccountSummary {
                    name: name.clone(),
                    paths: paths
                        .iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect(),
                    usage: combined,
                    rate_limits: rates
                        .get(&key_for_account(name))
                        .map(|r| fresh(r.clone(), now_ms))
                        .filter(|r| !r.is_empty()),
                }
            })
            .collect()
    }
}

fn merge_window(dst: &mut WindowUsage, src: &WindowUsage) {
    dst.today.input += src.today.input;
    dst.today.output += src.today.output;
    dst.today.cache_creation += src.today.cache_creation;
    dst.today.cache_read += src.today.cache_read;
    dst.five_hour.input += src.five_hour.input;
    dst.five_hour.output += src.five_hour.output;
    dst.five_hour.cache_creation += src.five_hour.cache_creation;
    dst.five_hour.cache_read += src.five_hour.cache_read;
    dst.seven_day.input += src.seven_day.input;
    dst.seven_day.output += src.seven_day.output;
    dst.seven_day.cache_creation += src.seven_day.cache_creation;
    dst.seven_day.cache_read += src.seven_day.cache_read;
}

fn wsl_claude_paths() -> Vec<(String, PathBuf)> {
    let mut result = Vec::new();
    for distro in crate::shell::wsl_distros() {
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
    fn registry_new_includes_windows_claude() {
        let reg = AccountRegistry::new();
        let _ = reg.all_summaries(crate::usage::now_ms(), 0, &HashMap::new());
    }

    fn one_account() -> (tempfile::TempDir, AccountRegistry) {
        let dir = tempfile::tempdir().unwrap();
        let reg = AccountRegistry {
            accounts: vec![("기본 계정".to_string(), vec![dir.path().to_path_buf()])],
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
        HashMap::from([("default".to_string(), limits)])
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
