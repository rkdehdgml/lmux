//! 멈춤 감지: 작업 중(`Live::Working`)인데 화면 출력이 오래 없는 세션을 알린다.
//!
//! 판정 근거: Claude·Codex는 작업하는 동안 경과 시간·진행 표시를 1초 단위로 다시 그려 출력이 계속 생긴다
//! (D112 `QUIET_MS`와 같은 전제). 그래서 작업 중인데 몇 분씩 출력이 없으면 실제로 멈췄을(네트워크 끊김·무한 대기) 가능성이 높다.
//! 한 번의 작업 구간에 한 번만 알리고, 출력이 다시 오거나 상태가 바뀌면 해제한다(해제도 이벤트로 알린다).

use crate::events::Live;
use crate::session::Sessions;
use crate::workspace::Workspace;
use crate::HookStates;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

/// 확인 간격.
pub const TICK_SECS: u64 = 10;

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// 새로 멈췄다: 이벤트와 알림을 보낸다.
    Alert,
    /// 멈춤 표시를 지운다.
    Clear,
    /// 그대로.
    Keep,
}

/// `limit_ms`가 0이면 감지를 끈다. `shown`은 멈춤을 알린 실행 번호다. 다른 실행(다시 시작)의 표시는
/// 이 실행에 이어지지 않으므로 아직 알리지 않은 것으로 본다(화면도 실행 번호가 다른 표시는 무시한다).
pub fn judge(live: Option<&Live>, idle_ms: u64, limit_ms: u64, shown: Option<u64>, run: u64) -> Verdict {
    let shown = shown == Some(run);
    let stalled = limit_ms > 0 && matches!(live, Some(Live::Working)) && idle_ms >= limit_ms;
    match (stalled, shown) {
        (true, false) => Verdict::Alert,
        (false, true) => Verdict::Clear,
        _ => Verdict::Keep,
    }
}

/// 설정의 분을 ms로. 0은 끔, 나머지는 1~120분으로 제한한다.
pub fn limit_ms(minutes: u32) -> u64 {
    if minutes == 0 { 0 } else { u64::from(minutes.clamp(1, 120)) * 60_000 }
}

/// Tauri 이벤트 `session-stalled` 페이로드.
#[derive(serde::Serialize, Clone)]
struct Stalled {
    id: String,
    run: u64,
    idle_ms: u64,
    stalled: bool,
}

/// `shown`: 지금 멈춤으로 표시한 세션 → 그 실행 번호. 스레드가 계속 들고 있다.
pub fn tick(app: &AppHandle, shown: &mut HashMap<String, u64>) {
    let (notify, minutes) = match app.state::<Mutex<Workspace>>().lock() {
        Ok(ws) => {
            let s = &ws.store.state().settings;
            (s.notify_stall, s.stall_minutes)
        }
        Err(_) => return,
    };
    let limit = limit_ms(minutes);
    // 끄면(0분) 남은 표시만 지우고 판정하지 않는다.
    if limit == 0 {
        for (id, run) in shown.drain() {
            emit(app, &id, run, 0, false);
        }
        return;
    }
    let hooks: State<'_, Arc<HookStates>> = app.state();
    let rows: Vec<(String, u64, String, Option<Live>)> = {
        let guard = hooks.states.lock().unwrap();
        guard.iter().map(|(id, e)| (id.clone(), e.run, e.name.clone(), e.live.clone())).collect()
    };
    let sessions: State<'_, Sessions> = app.state();
    // 목록에서 사라진 세션과 이전 실행의 표시는 잊는다(화면도 실행 번호가 다른 표시는 무시한다).
    shown.retain(|id, r| rows.iter().any(|(i, run, ..)| i == id && run == r));
    for (id, run, name, live) in rows {
        // 실행 번호가 맞는 활동만 본다. 끝났거나 모르면 멈춘 게 아니다.
        let idle = sessions.activity(&id).ok().filter(|a| a.run == run && !a.exited).map_or(0, |a| a.idle_ms);
        match judge(live.as_ref(), idle, limit, shown.get(&id).copied(), run) {
            Verdict::Alert => {
                // 복사한 뒤 완료·승인 대기가 왔으면 알리지 않는다(완료 알림 뒤에 멈춤 알림이 가지 않게).
                let still = hooks.states.lock().unwrap().get(&id).is_some_and(|e| e.run == run && matches!(e.live, Some(Live::Working)));
                // 조회한 뒤 출력이 다시 왔으면(같은 실행의 idle이 기준 아래로 줄었으면) 알리지 않는다.
                let quiet = sessions.activity(&id).ok().is_some_and(|a| a.run == run && !a.exited && a.idle_ms >= limit);
                if !still || !quiet {
                    continue;
                }
                shown.insert(id.clone(), run);
                emit(app, &id, run, idle, true);
                if notify {
                    toast(app, &crate::notifications::stall_title(&name, idle / 60_000));
                }
            }
            Verdict::Clear => {
                shown.remove(&id);
                emit(app, &id, run, idle, false);
            }
            // 이미 표시한 멈춤은 매번 다시 보내 웹뷰를 새로 고쳐도 목록이 되살아나게 한다(토스트는 처음 한 번만).
            Verdict::Keep if shown.contains_key(&id) => emit(app, &id, run, idle, true),
            Verdict::Keep => {}
        }
    }
}

fn emit(app: &AppHandle, id: &str, run: u64, idle_ms: u64, stalled: bool) {
    let _ = app.emit("session-stalled", Stalled { id: id.to_string(), run, idle_ms, stalled });
}

/// 창이 활성이 아닐 때만 띄운다(훅 상태 알림과 같은 규칙).
fn toast(app: &AppHandle, title: &str) {
    let focused = app.get_webview_window("main").and_then(|w| w.is_focused().ok()).unwrap_or(false);
    if !focused {
        let _ = app.notification().builder().title(title).show();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Live::{Done, Working};

    const MIN: u64 = 60_000;

    #[test]
    fn alerts_only_when_working_and_quiet_past_the_limit() {
        assert_eq!(judge(Some(&Working), 10 * MIN - 1, 10 * MIN, None, 1), Verdict::Keep, "기준 미만");
        assert_eq!(judge(Some(&Working), 10 * MIN, 10 * MIN, None, 1), Verdict::Alert, "기준 이상");
        assert_eq!(judge(Some(&Done), 60 * MIN, 10 * MIN, None, 1), Verdict::Keep, "작업 중이 아님");
        assert_eq!(judge(Some(&Live::Waiting { request: String::new() }), 60 * MIN, 10 * MIN, None, 1), Verdict::Keep);
        assert_eq!(judge(None, 60 * MIN, 10 * MIN, None, 1), Verdict::Keep);
    }

    #[test]
    fn alerts_once_per_stall_and_clears_when_output_or_state_changes() {
        assert_eq!(judge(Some(&Working), 20 * MIN, 10 * MIN, Some(1), 1), Verdict::Keep, "한 번만 알린다");
        assert_eq!(judge(Some(&Working), 0, 10 * MIN, Some(1), 1), Verdict::Clear, "출력이 다시 옴");
        assert_eq!(judge(Some(&Done), 20 * MIN, 10 * MIN, Some(1), 1), Verdict::Clear, "상태가 바뀜");
        assert_eq!(judge(Some(&Working), 10 * MIN, 10 * MIN, None, 1), Verdict::Alert, "해제 뒤 다시 멈추면 다시 알림");
    }

    #[test]
    fn a_new_run_starts_fresh() {
        assert_eq!(judge(Some(&Working), 20 * MIN, 10 * MIN, Some(1), 2), Verdict::Alert, "다시 시작한 실행은 새로 알린다");
        assert_eq!(judge(Some(&Working), 0, 10 * MIN, Some(1), 2), Verdict::Keep, "이전 실행 표시를 이 실행에서 지우지 않는다");
    }

    #[test]
    fn zero_minutes_turns_detection_off_and_clears() {
        assert_eq!(limit_ms(0), 0);
        assert_eq!(judge(Some(&Working), u64::MAX, 0, None, 1), Verdict::Keep);
        assert_eq!(judge(Some(&Working), u64::MAX, 0, Some(1), 1), Verdict::Clear, "끄면 남은 표시도 지운다");
    }

    #[test]
    fn minutes_are_kept_within_range() {
        assert_eq!(limit_ms(1), MIN);
        assert_eq!(limit_ms(10), 10 * MIN);
        assert_eq!(limit_ms(500), 120 * MIN);
    }
}
