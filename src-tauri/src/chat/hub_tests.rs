use super::super::types::tests::bot;
use super::*;
use std::time::{Duration, Instant};

/// 이름마다 정해 둔 말을 하는 가짜 봇으로 대화를 돌린다.
fn hub(dir: &Path, say: impl Fn(&Job) -> Outcome + Send + Sync + 'static) -> Arc<Hub> {
    Hub::new(dir, true, Box::new(move |_, job| say(job)), Box::new(|_| {}))
}

fn answer(text: &str) -> Outcome {
    Outcome::Answer { text: text.into(), session: "s".into() }
}

fn room(hub: &Arc<Hub>, names: &[&str], mode: Mode, limit: u32) -> String {
    let bots = names.iter().map(|n| hub.save_bot(bot("", n)).unwrap().id).collect();
    hub.save_room(RoomInput { id: None, name: "팀".into(), bots, mode, limit, access: None, flow: None }).unwrap()
}

fn settle(hub: &Hub, room: &str) -> Vec<Message> {
    let until = Instant::now() + Duration::from_secs(10);
    while hub.lock().live.get(room).is_some_and(|l| l.worker) {
        assert!(Instant::now() < until, "대화가 끝나지 않는다");
        std::thread::sleep(Duration::from_millis(5));
    }
    hub.page(room, None, 200).unwrap().messages
}

fn speakers(log: &[Message]) -> Vec<&str> {
    log.iter().filter(|m| m.kind == Kind::Bot).map(|m| m.name.as_str()).collect()
}

#[test]
fn the_lead_answers_and_calls_pass_the_turn() {
    let tmp = tempfile::tempdir().unwrap();
    let hub = hub(tmp.path(), |j| answer(if j.bot.name == "하나" { "@둘 부탁해요" } else { "했어요" }));
    let id = room(&hub, &["하나", "둘"], Mode::Call, 6);
    hub.send(&id, "시작").unwrap();
    assert_eq!(speakers(&settle(&hub, &id)), ["하나", "둘"]);
}

#[test]
fn turn_mode_lets_each_bot_speak_once() {
    let tmp = tempfile::tempdir().unwrap();
    let hub = hub(tmp.path(), |_| answer("@하나 @둘 의견"));
    let id = room(&hub, &["하나", "둘", "셋"], Mode::Turn, 2);
    hub.send(&id, "의견 주세요").unwrap();
    assert_eq!(speakers(&settle(&hub, &id)), ["하나", "둘", "셋"]);
}

#[test]
fn free_talk_stops_at_the_limit_and_can_go_on() {
    let tmp = tempfile::tempdir().unwrap();
    let hub = hub(tmp.path(), |_| answer("그래서요"));
    let id = room(&hub, &["하나", "둘"], Mode::Free, 2);
    hub.send(&id, "토론").unwrap();
    let log = settle(&hub, &id);
    assert_eq!(speakers(&log).len(), 3, "처음 답과 이어진 2번");
    let limit = log.last().unwrap();
    assert_eq!((limit.kind, limit.state.as_str()), (Kind::Limit, WAITING));
    hub.go_on(&id, limit.seq, true).unwrap();
    assert_eq!(speakers(&settle(&hub, &id)).len(), 5);
    assert!(hub.go_on(&id, limit.seq, true).is_err(), "두 번 누를 수 없다");
}

#[test]
fn a_failed_turn_can_be_retried_and_keeps_the_conversation() {
    let tmp = tempfile::tempdir().unwrap();
    let count = std::sync::atomic::AtomicU32::new(0);
    let hub = hub(tmp.path(), move |_| if count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 { Outcome::Failed("한도".into()) } else { answer("됐어요") });
    let id = room(&hub, &["하나"], Mode::Call, 6);
    hub.send(&id, "시작").unwrap();
    let fail = settle(&hub, &id).last().unwrap().clone();
    assert_eq!(fail.kind, Kind::Fail);
    hub.retry(&id, fail.seq).unwrap();
    assert_eq!(settle(&hub, &id).last().unwrap().text, "됐어요");
}

#[test]
fn a_talk_cut_off_by_closing_the_app_is_marked_after_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let first = hub(tmp.path(), |_| answer("네"));
    let id = room(&first, &["하나"], Mode::Call, 6);
    first.send(&id, "시작").unwrap();
    settle(&first, &id);
    let mut rooms = first.store.rooms().unwrap();
    rooms[0].running = rooms[0].bots[0].clone();
    first.store.save_rooms(&rooms).unwrap();
    let again = hub(tmp.path(), |_| answer("네"));
    let log = again.page(&id, None, 200).unwrap().messages;
    assert_eq!(log.last().unwrap().kind, Kind::Fail);
    assert_eq!(speakers(&log), ["하나"]);
}

/// 풀어 줄 때까지 답하지 않는 봇. 앞의 것은 시작한 횟수, 뒤의 것은 풀어 주는 스위치.
fn held(dir: &Path, end: fn() -> Outcome) -> (Arc<Hub>, Arc<std::sync::atomic::AtomicU32>, Arc<std::sync::atomic::AtomicBool>) {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
    let (started, free) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
    let (s, f) = (Arc::clone(&started), Arc::clone(&free));
    let hub = hub(dir, move |_| {
        s.fetch_add(1, SeqCst);
        while !f.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        end()
    });
    (hub, started, free)
}

fn until(what: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !what() {
        assert!(Instant::now() < end, "기다리던 일이 일어나지 않는다");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn stopping_again_also_drops_what_was_sent_while_stopping() {
    use std::sync::atomic::Ordering::SeqCst;
    let tmp = tempfile::tempdir().unwrap();
    let (hub, started, free) = held(tmp.path(), || Outcome::Stopped);
    let id = room(&hub, &["하나"], Mode::Call, 6);
    hub.send(&id, "시작").unwrap();
    until(|| started.load(SeqCst) == 1);
    hub.stop(&id).unwrap();
    hub.send(&id, "하나 더").unwrap();
    hub.stop(&id).unwrap();
    free.store(true, SeqCst);
    settle(&hub, &id);
    assert_eq!(started.load(SeqCst), 1, "멈춘 뒤에는 시작하지 않는다");
}

#[test]
fn closing_keeps_the_mark_of_the_answer_it_cut() {
    use std::sync::atomic::Ordering::SeqCst;
    let tmp = tempfile::tempdir().unwrap();
    let (first, started, free) = held(tmp.path(), || Outcome::Stopped);
    let id = room(&first, &["하나"], Mode::Call, 6);
    first.send(&id, "시작").unwrap();
    until(|| started.load(SeqCst) == 1);
    first.close();
    free.store(true, SeqCst);
    settle(&first, &id);
    let again = hub(tmp.path(), |_| answer("네"));
    assert_eq!(again.page(&id, None, 200).unwrap().messages.last().unwrap().kind, Kind::Fail);
}

#[test]
fn busy_goes_by_the_agent_that_is_running() {
    use std::sync::atomic::Ordering::SeqCst;
    let tmp = tempfile::tempdir().unwrap();
    let (hub, started, free) = held(tmp.path(), || answer("네"));
    let id = room(&hub, &["하나"], Mode::Call, 6);
    hub.send(&id, "시작").unwrap();
    until(|| started.load(SeqCst) == 1);
    let mut b = hub.bots().unwrap()[0].clone();
    b.agent = BotAgent::Codex;
    hub.save_bot(b).unwrap();
    assert!(hub.busy(BotAgent::Claude) && !hub.busy(BotAgent::Codex));
    free.store(true, SeqCst);
    settle(&hub, &id);
    assert!(!hub.busy(BotAgent::Claude));
}

#[test]
fn a_turn_waits_while_blocked_and_gives_up_when_stopped() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let tmp = tempfile::tempdir().unwrap();
    let blocked = Arc::new(AtomicBool::new(true));
    let b = Arc::clone(&blocked);
    let hub = Hub::new(tmp.path(), true, Box::new(move |hub, job| if hub.wait_while(&job.room, "기다려요", || b.load(SeqCst)) { answer("네") } else { Outcome::Stopped }), Box::new(|_| {}));
    let id = room(&hub, &["하나"], Mode::Call, 6);
    let waiting = |hub: &Hub| hub.lock().live.get(&id).and_then(|l| l.run.as_ref()).is_some_and(|r| r.view.note == "기다려요");
    hub.send(&id, "시작").unwrap();
    until(|| waiting(&hub));
    hub.stop(&id).unwrap();
    assert!(speakers(&settle(&hub, &id)).is_empty());
    hub.send(&id, "다시").unwrap();
    until(|| waiting(&hub));
    blocked.store(false, SeqCst);
    assert_eq!(speakers(&settle(&hub, &id)), ["하나"]);
}
