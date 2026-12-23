//! 최대 회차에 걸려 멈춘 진행을 사람이 푸는 두 가지: 한 번 더 반복, 이대로 넘어가기. 홈의 단추만 부른다(에이전트는 풀 수 없다).

use super::{OLD_RUN, Run, STALE_VIEW, apply_step, idx, is_user, open_step, run_matches};
use serde::Serialize;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Released {
    pub message: String,
    /// 이어서 시작 지시를 보낼 에이전트 단계(1부터). 보낼 것이 없으면 None.
    pub no: Option<usize>,
    pub round: u32,
}

/// 되돌아가려다 멈춘 단계. 기록이 없는 옛 진행이면 끝난 단계로 돌아가는 첫 되돌림 연결에서 찾는다.
fn target(run: &Run) -> Option<usize> {
    let done = |id: &str| run.node_state.get(id).is_some_and(|s| s == "done");
    let kept = run.hold_step.as_deref().and_then(|id| idx(&run.workflow, id));
    kept.or_else(|| run.workflow.edges.iter().find(|e| e.is_loop && done(&e.to)).and_then(|e| idx(&run.workflow, &e.to)))
}

/// `more`면 이 진행의 최대 회차만 하나 늘려 그 단계부터 다시 돈다(저장된 워크플로는 그대로).
/// 아니면 지금 결과를 받아들인다: 되돌리려던 단계를 완료로 적고 다음으로 간다. 되돌릴 수 있는 단계가 여럿 열려 있으면
/// 누가 멈췄는지 알 수 없으므로 아무것도 완료로 적지 않는다(아직 하던 검토를 끝난 것으로 만들지 않게).
pub fn release_hold(run: &mut Run, round: u32, more: bool, now: u64) -> Result<Released, String> {
    if round != run.round || !run.hold {
        return Err(STALE_VIEW.into());
    }
    if !run_matches(run) {
        return Err(OLD_RUN.into());
    }
    let at = target(run).ok_or("되돌아갈 단계를 찾을 수 없어요")?;
    let node = run.workflow.nodes[at].clone();
    run.hold = false;
    run.hold_step = None;
    if more {
        run.workflow.max_rounds = run.workflow.max_rounds.max(run.round) + 1;
        let message = apply_step(run, at + 1, false, now)?.message();
        return Ok(Released { message, no: (!is_user(&node)).then_some(at + 1), round: run.round });
    }
    let mut open: Vec<usize> = run.workflow.edges.iter().filter(|e| e.is_loop && e.to == node.id).filter_map(|e| idx(&run.workflow, &e.from)).filter(|&i| open_step(run, i).is_some()).collect();
    open.sort_unstable();
    open.dedup();
    run.last_report_at = now;
    let message = match open[..] {
        [] => "지금 결과로 넘어갔어요".to_string(),
        [i] => {
            run.node_state.insert(run.workflow.nodes[i].id.clone(), "done".into());
            format!("{}단계를 완료로 적고 넘어갔어요", i + 1)
        }
        _ => format!("멈춤을 풀었어요. 아직 끝나지 않은 단계 {}은(는) 그대로 이어져요", open.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(", ")),
    };
    Ok(Released { message, no: None, round: run.round })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{chain, run_of};
    use super::super::next_step;
    use super::*;

    /// 2번이 1번으로 되돌리려다 한도(2회)에 걸린 진행. 3번은 사용자 확인.
    fn held() -> Run {
        let mut w = chain();
        w.max_rounds = 2;
        let e = w.edges.iter_mut().find(|e| e.is_loop).unwrap();
        (e.from, e.to) = ("b".into(), "a".into());
        let mut r = run_of(&w);
        for (no, done) in [(1, true), (2, false), (1, false), (1, true), (2, false), (1, false)] {
            apply_step(&mut r, no, done, 10).unwrap();
        }
        assert!(r.hold && r.round == 2);
        r
    }

    #[test]
    fn one_more_round_restarts_the_step_it_stopped_at() {
        let mut r = held();
        let out = release_hold(&mut r, 2, true, 50).unwrap();
        assert_eq!((out.no, out.round), (Some(1), 3));
        assert_eq!((r.hold, r.round, r.workflow.max_rounds, r.last_report_at), (false, 3, 3, 50));
        assert_eq!(r.node_state.get("a").map(String::as_str), Some("run"));
        assert!(!r.node_state.contains_key("b"));
        assert_eq!(next_step(&r).unwrap().no, 1);
        // 에이전트가 이어서 `step 1`을 알려도 회차가 또 오르지 않는다.
        assert!(!apply_step(&mut r, 1, false, 60).unwrap().rewound);
        // 다음에 또 되돌리면 다시 멈춘다.
        apply_step(&mut r, 1, true, 70).unwrap();
        assert!(apply_step(&mut r, 1, false, 80).unwrap().hold);
    }

    #[test]
    fn accepting_the_result_finishes_the_reviewing_step_and_moves_on() {
        let mut r = held();
        let out = release_hold(&mut r, 2, false, 50).unwrap();
        assert_eq!((out.no, r.hold, r.round, r.workflow.max_rounds), (None, false, 2, 2));
        assert_eq!(r.node_state.get("b").map(String::as_str), Some("done"));
        assert_eq!(next_step(&r).unwrap().no, 3, "사용자 확인 차례");
    }

    #[test]
    fn accepting_does_not_finish_another_review_still_in_progress() {
        let node = |id: &str| super::super::tests::node(id, "claude");
        let edge = super::super::tests::e;
        let mut w = super::super::tests::wf(
            vec![node("a"), node("b"), node("c"), node("d")],
            vec![edge("a", "b", false), edge("a", "c", false), edge("b", "d", false), edge("c", "d", false), edge("b", "a", true), edge("c", "a", true)],
        );
        w.max_rounds = 1;
        let ids = ["1", "2", "3", "4"].map(String::from).to_vec();
        let mut r = super::super::new_run("g:1", &w, "p", ids, false, 0).unwrap();
        for (no, done) in [(1, true), (2, false), (3, false), (1, false)] {
            apply_step(&mut r, no, done, 1).unwrap();
        }
        assert!(r.hold);
        let out = release_hold(&mut r, 1, false, 9).unwrap();
        assert!(!r.hold && out.message.contains("2, 3"));
        assert_eq!((r.node_state["b"].as_str(), r.node_state["c"].as_str()), ("run", "run"));
    }

    #[test]
    fn a_review_that_never_reported_is_finished_when_accepted() {
        let mut r = held();
        r.node_state.remove("b");
        release_hold(&mut r, 2, false, 9).unwrap();
        assert_eq!(r.node_state["b"], "done");
    }

    #[test]
    fn a_run_saved_before_the_step_was_recorded_can_be_released() {
        let mut r = held();
        r.hold_step = None;
        assert_eq!(release_hold(&mut r, 2, true, 50).unwrap().no, Some(1));
    }

    #[test]
    fn a_stale_view_or_a_running_run_is_refused() {
        let mut r = held();
        assert_eq!(release_hold(&mut r, 1, true, 50).unwrap_err(), STALE_VIEW);
        release_hold(&mut r, 2, true, 50).unwrap();
        let before = r.clone();
        assert_eq!(release_hold(&mut r, 3, true, 60).unwrap_err(), STALE_VIEW, "두 번 누르면 한 번만");
        assert_eq!(r.node_state, before.node_state);
    }
}
