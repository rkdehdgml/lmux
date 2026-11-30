//! 계정별 사용 한도(Claude가 statusLine으로 알려 주는 값)를 모아 둔다.
//! 공식 한도 수치는 알 수 없으므로 Claude가 준 사용률만 그대로 보여 준다.
use crate::events::{Status, Window};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;

/// 한 계정의 마지막 한도 정보.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimits {
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
    /// 마지막으로 값을 받은 시각(ms).
    pub updated_ms: u64,
}

impl RateLimits {
    pub fn is_empty(&self) -> bool {
        self.five_hour.is_none() && self.seven_day.is_none()
    }
}

/// 계정 키 → 한도. 실행 중인 세션이 statusLine을 보낼 때마다 갱신된다.
#[derive(Default)]
pub struct RateStore(pub Mutex<HashMap<String, RateLimits>>);

/// 세션의 셸이 어느 계정(설정 폴더)을 쓰는지. WSL은 배포판마다 따로, 나머지는 Windows 기본 계정이다.
pub fn key_for_shell(shell: &str) -> String {
    shell
        .strip_prefix("wsl:")
        .map_or_else(|| "default".into(), |d| format!("wsl:{d}"))
}

/// 계정 목록의 이름(`기본 계정`, `WSL:<배포판>/<사용자>`)에서 계정 키를 만든다.
pub fn key_for_account(name: &str) -> String {
    name.strip_prefix("WSL:")
        .and_then(|rest| rest.split('/').next())
        .map_or_else(|| "default".into(), |d| format!("wsl:{d}"))
}

/// 새 status의 창만 바꾸고, 들어 있지 않은 창은 이전 값을 유지한다(창마다 따로 빠질 수 있다).
pub fn merge(prev: Option<RateLimits>, status: &Status, now_ms: u64) -> RateLimits {
    let mut next = prev.unwrap_or_default();
    if let Some(w) = &status.five_hour {
        next.five_hour = Some(w.clone());
        next.updated_ms = now_ms;
    }
    if let Some(w) = &status.seven_day {
        next.seven_day = Some(w.clone());
        next.updated_ms = now_ms;
    }
    next
}

/// 초기화 시각이 지난 창은 지운다(Claude도 그렇게 한다).
pub fn fresh(mut rates: RateLimits, now_ms: u64) -> RateLimits {
    let live = |w: Option<Window>| w.filter(|w| w.resets_at.saturating_mul(1000) > now_ms);
    rates.five_hour = live(rates.five_hour);
    rates.seven_day = live(rates.seven_day);
    rates
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(five: Option<(f64, u64)>, seven: Option<(f64, u64)>) -> Status {
        let w = |p: Option<(f64, u64)>| {
            p.map(|(used_percentage, resets_at)| Window {
                used_percentage,
                resets_at,
            })
        };
        Status {
            context: None,
            five_hour: w(five),
            seven_day: w(seven),
        }
    }

    #[test]
    fn windows_use_the_account_of_the_sessions_shell() {
        assert_eq!(key_for_shell("powershell"), "default");
        assert_eq!(key_for_shell("gitbash"), "default");
        assert_eq!(key_for_shell("cmd"), "default");
        assert_eq!(key_for_shell("wsl:Ubuntu"), "wsl:Ubuntu");
        assert_eq!(key_for_account("기본 계정"), "default");
        assert_eq!(key_for_account("WSL:Ubuntu/dhkang"), "wsl:Ubuntu");
    }

    #[test]
    fn a_new_status_replaces_only_the_windows_it_contains() {
        let first = merge(
            None,
            &status(Some((7.0, 2000)), Some((1.0, 9000))),
            1_000_000,
        );
        let next = merge(Some(first), &status(Some((9.0, 2000)), None), 2_000_000);
        assert_eq!(next.five_hour.unwrap().used_percentage, 9.0);
        // 이번 값에 없는 창은 초기화 시각 전까지 이전 값을 유지한다.
        assert_eq!(next.seven_day.unwrap().used_percentage, 1.0);
        assert_eq!(next.updated_ms, 2_000_000);
    }

    #[test]
    fn windows_past_their_reset_time_are_dropped() {
        let r = merge(
            None,
            &status(Some((7.0, 2000)), Some((1.0, 9000))),
            1_000_000,
        );
        let now = fresh(r, 2_500_000);
        assert!(now.five_hour.is_none());
        assert!(now.seven_day.is_some());
    }

    #[test]
    fn nothing_is_reported_before_any_limit_arrives() {
        assert!(merge(None, &status(None, None), 5).is_empty());
    }
}
