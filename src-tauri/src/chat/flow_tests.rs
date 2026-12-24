use super::super::super::types::tests::bot;
use super::super::{Outcome, RoomInput};
use super::*;
use crate::workflow::{Edge, apply_step, confirm_step, new_run};
use std::path::Path;
use std::sync::Arc;

fn node(id: &str, agent: &str) -> Node {
    serde_json::from_value(serde_json::json!({ "id": id, "title": id, "agent": agent })).unwrap()
}

fn wf() -> Workflow {
    let edge = |a: &str, b: &str| Edge { from: a.into(), to: b.into(), is_loop: false };
    Workflow { id: "w".into(), name: "배포".into(), env: "Windows".into(), max_rounds: 3, imported: Default::default(), nodes: vec![node("구현", "claude"), node("검토", "codex"), node("확인", "user")], edges: vec![edge("구현", "검토"), edge("검토", "확인")] }
}

fn run() -> Run {
    new_run("g:1", &wf(), "p", vec!["s1".into(), "s2".into()], false, 7).unwrap()
}

fn setup(dir: &Path, notify: bool, confirm: bool) -> (Arc<Hub>, String) {
    let hub = Hub::new(dir, true, Box::new(|_, _| Outcome::Stopped), Box::new(|_| {}));
    let b = hub.save_bot(bot("", "구현이")).unwrap().id;
    let flow = Flow { workflow_id: "w".into(), owners: HashMap::from([("구현".into(), b.clone())]), notify, confirm };
    let id = hub.save_room(RoomInput { id: None, name: "팀".into(), bots: vec![b], mode: Mode::Call, limit: 6, access: None, flow: Some(flow) }).unwrap();
    (hub, id)
}

fn log(hub: &Hub, id: &str) -> Vec<Message> {
    hub.page(id, None, 200).unwrap().messages
}

fn notes(hub: &Hub, id: &str) -> String {
    log(hub, id).iter().filter(|m| m.kind == Kind::Note).map(|m| m.text.as_str()).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_step_uses_the_settings_of_its_bot() {
    let mut w = wf();
    (w.nodes[0].account, w.nodes[0].skills) = ("me@x.y".into(), vec!["a".into()]);
    let codex = Bot { agent: BotAgent::Codex, model: "gpt".into(), skills: vec!["b".into()], rules: "짧게".into(), ..bot("c", "검토관") };
    let claude = Bot { skills: vec!["a".into(), "b".into()], ..bot("k", "구현이") };
    let owners = HashMap::from([("구현".to_string(), "c".to_string())]);
    let to_codex = with_owners(&w, &owners, std::slice::from_ref(&codex)).unwrap().nodes[0].clone();
    assert_eq!((to_codex.agent.as_str(), to_codex.model.as_str(), to_codex.account.as_str(), to_codex.readonly), ("codex", "gpt", "", true));
    assert_eq!(to_codex.skills, ["b"], "다른 에이전트의 스킬은 가져가지 않는다");
    let kept = with_owners(&w, &HashMap::from([("구현".into(), "k".into())]), &[claude]).unwrap().nodes[0].clone();
    assert_eq!((kept.account.as_str(), kept.skills), ("me@x.y", vec!["a".to_string(), "b".into()]));
    assert!(with_owners(&w, &HashMap::from([("구현".into(), "없음".into())]), &[]).unwrap_err().contains("지워졌어요"));

    let mut r = run();
    add_rules(&mut r, &owners, &[codex]).unwrap();
    assert!(r.workflow.nodes[0].prompt.contains("짧게") && r.workflow.nodes[1].prompt.is_empty());
}

#[test]
fn the_room_hears_each_change_once() {
    let tmp = tempfile::tempdir().unwrap();
    let (hub, id) = setup(tmp.path(), true, true);
    let mut r = run();
    hub.link_run(&id, || Ok(r.clone())).unwrap();
    assert!(notes(&hub, &id).contains("1단계 '구현' 시작, 담당 구현이"), "{}", notes(&hub, &id));
    let before = log(&hub, &id).len();
    hub.runs_changed(|| Ok(vec![r.clone()])).unwrap();
    assert_eq!(log(&hub, &id).len(), before, "바뀐 것이 없으면 조용하다");
    apply_step(&mut r, 1, true, 8).unwrap();
    apply_step(&mut r, 2, false, 9).unwrap();
    hub.runs_changed(|| Ok(vec![r.clone()])).unwrap();
    let text = notes(&hub, &id);
    assert!(text.contains("1단계 '구현' 완료") && text.contains("2단계 '검토' 시작"), "{text}");
}

#[test]
fn a_confirm_card_waits_until_the_step_is_done() {
    let tmp = tempfile::tempdir().unwrap();
    let (hub, id) = setup(tmp.path(), false, true);
    let mut r = run();
    hub.link_run(&id, || Ok(r.clone())).unwrap();
    for no in [1, 2] {
        apply_step(&mut r, no, true, 8).unwrap();
    }
    hub.runs_changed(|| Ok(vec![r.clone()])).unwrap();
    hub.runs_changed(|| Ok(vec![r.clone()])).unwrap();
    let cards: Vec<_> = log(&hub, &id).into_iter().filter(|m| m.kind == Kind::Confirm).collect();
    assert_eq!(cards.len(), 1);
    assert_eq!(hub.confirm_target(&id, cards[0].seq).unwrap(), ("g:1".into(), 3, r.round, 7));
    let round = r.round;
    confirm_step(&mut r, 3, round, 9).unwrap();
    hub.runs_changed(|| Ok(vec![r.clone()])).unwrap();
    assert_eq!(log(&hub, &id).iter().find(|m| m.kind == Kind::Confirm).unwrap().state, "done");
    assert!(hub.confirm_target(&id, cards[0].seq).is_err());
}

#[test]
fn a_removed_run_closes_its_card_and_frees_the_room() {
    let tmp = tempfile::tempdir().unwrap();
    let (hub, id) = setup(tmp.path(), false, true);
    let mut r = run();
    for no in [1, 2] {
        apply_step(&mut r, no, true, 8).unwrap();
    }
    hub.link_run(&id, || Ok(r.clone())).unwrap();
    hub.runs_changed(|| Ok(vec![])).unwrap();
    assert_eq!(log(&hub, &id).iter().find(|m| m.kind == Kind::Confirm).unwrap().state, EXPIRED);
    assert!(hub.state().unwrap().1[0].run_key.is_empty());
}

#[test]
fn a_room_that_turned_both_off_stays_quiet() {
    let tmp = tempfile::tempdir().unwrap();
    let (hub, id) = setup(tmp.path(), false, false);
    let mut r = run();
    hub.link_run(&id, || Ok(r.clone())).unwrap();
    for no in [1, 2] {
        apply_step(&mut r, no, true, 8).unwrap();
    }
    hub.runs_changed(|| Ok(vec![r.clone()])).unwrap();
    assert_eq!(log(&hub, &id).len(), 1, "시작했다는 안내만 남는다");
}

#[test]
fn an_older_reading_never_overwrites_a_newer_one() {
    let tmp = tempfile::tempdir().unwrap();
    let (hub, id) = setup(tmp.path(), true, true);
    let old = run();
    hub.link_run(&id, || Ok(old.clone())).unwrap();
    // 첫 번째가 옛 상태를 읽고 적기 전에 멈춰 있어도, 두 번째는 그 뒤에 읽고 적는다.
    let (read, wait) = std::sync::mpsc::channel();
    let slow = {
        let (hub, old) = (Arc::clone(&hub), old.clone());
        std::thread::spawn(move || {
            hub.runs_changed(|| {
                read.send(()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(150));
                Ok(vec![old])
            })
            .unwrap();
        })
    };
    wait.recv().unwrap();
    let mut new = old;
    new.node_state.insert("구현".into(), "done".into());
    hub.runs_changed(|| Ok(vec![new.clone()])).unwrap();
    slow.join().unwrap();
    let all = notes(&hub, &id);
    assert_eq!(all.matches("'구현' 완료").count(), 1, "{all}");
    let seen = hub.lock().rooms[0].run_seen.clone();
    assert!(seen.contains("done"), "{seen}");
}

#[test]
fn a_reading_that_fails_is_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let (hub, _) = setup(tmp.path(), true, true);
    assert_eq!(hub.runs_changed(|| Err("깨졌어요".into())).unwrap_err(), "깨졌어요");
}
