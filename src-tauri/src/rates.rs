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

/// 세션이 쓰는 계정 키. 개별 계정(프로필)을 쓰는 세션은 `<위치>/<이메일>`, 아니면 `key_for_shell`과 같다.
/// 프로필 키는 슬래시를 품는다(`is_profile_key`): 위치 목록·계정 전환 화면에는 나오지 않는다.
pub fn key_for_session(shell: &str, profile: Option<&str>) -> String {
    let scope = key_for_shell(shell);
    profile.map_or(scope.clone(), |email| format!("{scope}/{}", email.to_lowercase()))
}

pub fn is_profile_key(key: &str) -> bool {
    key.contains('/')
}

/// 계정 목록의 이름(`기본 계정`, `WSL:<배포판>/<사용자>`)에서 계정 키를 만든다.
pub fn key_for_account(name: &str) -> String {
    name.strip_prefix("WSL:")
        .and_then(|rest| rest.split('/').next())
        .map_or_else(|| "default".into(), |d| format!("wsl:{d}"))
}

/// 같은 창으로 보는 `resets_at` 차이(초). 초기화 시각이 1~2초 흔들려도 같은 창이다.
const SAME_WINDOW_SECS: u64 = 60;

/// 새로 온 창 값을 받을지.
/// - 이미 아는 창보다 이른 창(= 지난 창)에서 온 보고는 버린다.
/// - 같은 창(`resets_at`이 1~2초 흔들려도 같은 창) 안에서는 사용률이 줄지 않으므로, 더 낮은 값은 버린다.
///   쉬는 세션의 statusLine은 마지막 응답 때의 낮은 값을 계속 되풀이해서(실제 로그: 작업 중 34%, 쉬는 세션 3%·6%),
///   나중에 온 낮은 값이 덮어쓰면 사용률이 오르내렸다.
/// - 더 새 창이면 받는다(초기화됨).
fn accept(prev: &Option<Window>, new: &Window) -> bool {
    let Some(p) = prev else { return true };
    if new.resets_at > p.resets_at.saturating_add(SAME_WINDOW_SECS) {
        return true;
    }
    if new.resets_at.saturating_add(SAME_WINDOW_SECS) < p.resets_at {
        return false;
    }
    new.used_percentage >= p.used_percentage
}

/// 새 status의 창만 바꾸고, 들어 있지 않은 창은 이전 값을 유지한다(창마다 따로 빠질 수 있다).
/// 이전 창에서 온 보고와 같은 창 안의 더 낮은 값은 무시한다(`accept`).
pub fn merge(prev: Option<RateLimits>, status: &Status, now_ms: u64) -> RateLimits {
    let mut next = prev.unwrap_or_default();
    if let Some(w) = &status.five_hour
        && accept(&next.five_hour, w)
    {
        next.five_hour = Some(w.clone());
        next.updated_ms = now_ms;
    }
    if let Some(w) = &status.seven_day
        && accept(&next.seven_day, w)
    {
        next.seven_day = Some(w.clone());
        next.updated_ms = now_ms;
    }
    next
}

/// 저장 키: 로그인한 이메일(대소문자 무시). 한도는 계정의 것이라 PowerShell이든 WSL이든 같은 이메일이면 하나다.
/// 계정을 바꾸면 이전 계정의 한도가 새 계정에 보이지 않는다. 이메일을 모르면 누구 값인지 알 수 없어 셸 계정별로 따로 둔다.
pub fn identity_key(account: &str, email: Option<&str>) -> String {
    match email {
        Some(e) if !e.is_empty() => e.to_lowercase(),
        _ => format!("{account}|"),
    }
}

/// statusLine의 한도를 로그인한 계정에 담는다. 이벤트에는 계정 정보가 없으므로, 세션을 시작할 때의
/// 로그인(`started`)이 지금 로그인(`current`)과 다르면 출처를 알 수 없어 버린다.
/// shortcut: 계정 전환 전에 켠 세션의 한도는 다시 시작할 때까지 안 보인다. statusLine이 계정을 알려 주면 그 값을 쓴다.
pub fn record(map: &mut HashMap<String, RateLimits>, account: &str, started: Option<&str>, current: Option<&str>, status: &Status, now_ms: u64) {
    if current.is_some() && started == current {
        let key = identity_key(account, current);
        let merged = merge(map.remove(&key), status, now_ms);
        map.insert(key, merged);
    }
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
    fn a_report_is_kept_only_when_the_session_started_under_the_current_login() {
        let mut map = HashMap::new();
        let s = status(Some((80.0, 100)), Some((60.0, 900)));
        let (old, new) = (Some("old@x.com"), Some("new@x.com"));
        // 이메일을 못 읽은 것끼리는 같은 계정으로 보지 않는다.
        record(&mut map, "default", None, None, &s, 1);
        assert!(map.is_empty());
        record(&mut map, "default", old, old, &s, 1);
        // 전환 전에 켠 세션: 어느 계정 값인지 알 수 없어 새 계정에도 이전 계정에도 넣지 않는다.
        record(&mut map, "default", old, new, &status(Some((99.0, 100)), None), 2);
        assert!(!map.contains_key(&identity_key("default", new)));
        assert_eq!(map[&identity_key("default", old)].updated_ms, 1);
        // 전환 뒤에 켠 세션: 초기화 시각이 이전 계정과 같아도 받는다.
        record(&mut map, "default", new, new, &s, 3);
        assert_eq!(map[&identity_key("default", new)].updated_ms, 3);
    }
    #[test]
    fn the_same_login_shares_one_limit_whichever_shell_reports_it() {
        // 같은 계정(이메일)이면 PowerShell이든 WSL이든 한도는 하나다. 같은 창에서는 더 높은 값이 남는다(쉬는 세션의 낮은 옛 값이 덮지 않는다).
        let mut map = HashMap::new();
        let me = Some("Me@X.com");
        record(&mut map, "default", me, me, &status(Some((34.0, 100)), Some((79.0, 900))), 1);
        record(&mut map, "wsl:Ubuntu", me, me, &status(Some((32.0, 100)), None), 2);
        record(&mut map, "wsl:Ubuntu", me, me, &status(Some((36.0, 100)), None), 3);
        assert_eq!(map.len(), 1, "{map:?}");
        let shown = &map[&identity_key("wsl:Ubuntu", Some("me@x.com"))];
        assert_eq!(shown.five_hour.as_ref().unwrap().used_percentage, 36.0, "34 → (낮은 32 무시) → 36");
        assert_eq!(shown.seven_day.as_ref().unwrap().used_percentage, 79.0);
        assert_eq!(identity_key("default", Some("me@x.com")), identity_key("wsl:Ubuntu", Some("ME@x.com")));
        // 이메일을 모르면 셸 계정마다 따로 둔다(누구 값인지 알 수 없다).
        assert_ne!(identity_key("default", None), identity_key("wsl:Ubuntu", None));
    }

    #[test]
    fn windows_use_the_account_of_the_sessions_shell() {
        assert_eq!(key_for_shell("powershell"), "default");
        assert_eq!(key_for_shell("gitbash"), "default");
        assert_eq!(key_for_shell("cmd"), "default");
        assert_eq!(key_for_shell("wsl:Ubuntu"), "wsl:Ubuntu");
        assert_eq!(key_for_account("기본 계정"), "default");
        assert_eq!(key_for_account("WSL:Ubuntu/user"), "wsl:Ubuntu");
        assert_eq!(key_for_session("cmd", None), "default");
        assert_eq!(key_for_session("wsl:Ubuntu", None), "wsl:Ubuntu");
        assert_eq!(key_for_session("powershell", Some("A@X.com")), "default/a@x.com");
        assert_eq!(key_for_session("wsl:Ubuntu", Some("a@x.com")), "wsl:Ubuntu/a@x.com");
        assert!(is_profile_key("wsl:Ubuntu/a@x.com") && !is_profile_key("wsl:Ubuntu") && !is_profile_key("default"));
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
    fn a_late_report_from_an_older_window_is_ignored() {
        let now = 1_000_000;
        let cur = merge(None, &status(Some((5.0, 20_000)), Some((31.0, 900_000))), now);
        // 지난 창(초기화 시각이 더 이름)에서 늦게 온 높은 값: 무시.
        let next = merge(Some(cur.clone()), &status(Some((30.0, 2_000)), Some((29.0, 800_000))), now + 1);
        assert_eq!(next.five_hour.as_ref().unwrap().used_percentage, 5.0);
        assert_eq!(next.seven_day.as_ref().unwrap().used_percentage, 31.0);
        assert_eq!(next.updated_ms, now, "받지 않았으니 갱신 시각도 그대로");
        // 초기화 시각이 몇 초 흔들리는 같은 창의 값은 받는다.
        let jitter = merge(Some(cur.clone()), &status(Some((6.0, 19_999)), None), now + 2);
        assert_eq!(jitter.five_hour.unwrap().used_percentage, 6.0);
        // 더 새 창이 오면 받는다(초기화됨).
        let reset = merge(Some(cur), &status(Some((1.0, 40_000)), None), now + 3);
        assert_eq!(reset.five_hour.unwrap().used_percentage, 1.0);
    }

    #[test]
    fn a_stale_lower_value_in_the_same_window_does_not_overwrite() {
        // 실제 로그: 같은 창(5h@같은 초기화 시각)에서 작업 중 세션 34%, 쉬는 세션 6%·3%가 번갈아 온다.
        let now = 1_000_000;
        let mut cur = merge(None, &status(Some((34.0, 20_000)), Some((97.0, 900_000))), now);
        for (pct7, pct5) in [(92.0, 6.0), (92.0, 3.0)] {
            cur = merge(Some(cur), &status(Some((pct5, 20_000)), Some((pct7, 900_000))), now + 1);
        }
        assert_eq!(cur.five_hour.as_ref().unwrap().used_percentage, 34.0);
        assert_eq!(cur.seven_day.as_ref().unwrap().used_percentage, 97.0);
        // 같은 창에서 더 높은 값은 받는다.
        cur = merge(Some(cur), &status(Some((35.0, 20_000)), None), now + 2);
        assert_eq!(cur.five_hour.unwrap().used_percentage, 35.0);
    }

    #[test]
    fn extreme_reset_times_do_not_overflow() {
        let big = merge(None, &status(Some((1.0, u64::MAX)), None), 1);
        let next = merge(Some(big), &status(Some((2.0, u64::MAX)), None), 2);
        assert_eq!(next.five_hour.unwrap().used_percentage, 2.0);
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
