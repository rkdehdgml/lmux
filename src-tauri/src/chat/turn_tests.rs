//! 가짜 에이전트(`scripts/fake-agent`)로 한 차례를 끝까지 돌린다. Node가 필요하다.

use super::super::types::tests::bot;
use super::super::types::*;
use super::super::hub::RoomInput;
use super::*;
use std::time::{Duration, Instant};

struct Stage {
    hub: Arc<Hub>,
    room: String,
    work: PathBuf,
    _tmp: tempfile::TempDir,
}

fn exe(agent: BotAgent) -> PathBuf {
    let name = if agent == BotAgent::Claude { "claude.cmd" } else { "codex.cmd" };
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("scripts").join("fake-agent").join(name).canonicalize().map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"))).unwrap()
}

fn stage(agent: BotAgent, permission: Permission) -> Stage {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let hub = Hub::new(&tmp.path().join("data"), true, Box::new(|hub, job| with_exe(hub, job, exe(job.bot.agent))), Box::new(|_| {}));
    let saved = hub.save_bot(Bot { agent, permission, folder: work.to_string_lossy().into(), rules: "둘째 줄에\n\"따옴표\"와 100%".into(), ..bot("", "봇") }).unwrap();
    let room = hub.save_room(RoomInput { id: None, name: "방".into(), bots: vec![saved.id], mode: Mode::Call, limit: 6, access: None, flow: None }).unwrap();
    Stage { hub, room, work, _tmp: tmp }
}

impl Stage {
    fn log(&self) -> Vec<Message> {
        self.hub.page(&self.room, None, 200).unwrap().messages
    }

    fn wait(&self, ready: impl Fn(&[Message]) -> bool) -> Vec<Message> {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            let log = self.log();
            if ready(&log) {
                return log;
            }
            assert!(Instant::now() < until, "{log:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn say(&self, text: &str) -> Message {
        let from = self.hub.send(&self.room, text).unwrap().seq;
        let log = self.wait(|l| l.last().is_some_and(|m| m.seq > from && m.kind != Kind::User));
        log.last().unwrap().clone()
    }

    fn idle(&self) {
        let until = Instant::now() + Duration::from_secs(20);
        while self.hub.state().unwrap().1[0].live.is_some() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn both_agents_answer_and_continue_the_same_conversation() {
    for agent in [BotAgent::Claude, BotAgent::Codex] {
        let s = stage(agent, Permission::Read);
        assert_eq!(s.say("안녕").text, "처음 1개 들었어요: 안녕");
        assert_eq!(s.say("또 왔어요").text, "이어서 1개 들었어요: 또 왔어요", "새 글만 전한다");
    }
}

#[test]
fn a_usage_limit_is_a_failure_with_a_reason() {
    for agent in [BotAgent::Claude, BotAgent::Codex] {
        let got = stage(agent, Permission::Read).say("실패");
        assert_eq!(got.kind, Kind::Fail);
        assert!(got.text.contains("사용량을 다 썼어요"), "{}", got.text);
    }
}

#[test]
fn nothing_runs_until_the_user_allows_it() {
    let s = stage(BotAgent::Claude, Permission::Ask);
    let ask = s.say("허락 받고 해 줘");
    assert_eq!((ask.kind, ask.code.as_str()), (Kind::Ask, "echo 안녕 > made-by-bot.txt"));
    assert!(!s.work.join("made-by-bot.txt").exists());
    s.hub.answer(&s.room, ask.seq, false).unwrap();
    let log = s.wait(|l| l.last().is_some_and(|m| m.kind == Kind::Bot));
    assert!(log.last().unwrap().text.contains("사용자가 거절했어요"));
    assert!(!s.work.join("made-by-bot.txt").exists());
    assert!(s.hub.answer(&s.room, ask.seq, true).is_err(), "거절한 뒤에는 허용할 수 없다");

    s.idle();
    let ask = s.say("허락 다시");
    s.hub.answer(&s.room, ask.seq, true).unwrap();
    s.wait(|l| l.last().is_some_and(|m| m.text == "허락받아 실행했어요"));
    assert!(s.work.join("made-by-bot.txt").exists());
}

/// 시험을 돌리는 셸에 `NoDefaultCurrentDirectoryInExePath`가 이미 있으면 막지 않아도 통과한다. 그래서 `shell.rs`의 시험이 값을 직접 확인한다.
#[test]
fn a_program_planted_in_the_work_folder_does_not_run() {
    let s = stage(BotAgent::Claude, Permission::Read);
    std::fs::write(s.work.join("node.cmd"), "@echo planted> planted.txt\r\n").unwrap();
    assert_eq!(s.say("안녕").kind, Kind::Bot);
    assert!(!s.work.join("planted.txt").exists(), "cmd가 작업 폴더의 node.cmd를 먼저 찾았다");
}

#[test]
fn a_read_only_bot_is_refused_without_asking() {
    let got = stage(BotAgent::Claude, Permission::Read).say("허락");
    assert_eq!(got.kind, Kind::Bot);
    assert!(got.text.contains("읽기만"), "{}", got.text);
}

#[test]
fn stop_ends_a_slow_answer_and_the_room_can_talk_again() {
    let s = stage(BotAgent::Claude, Permission::Read);
    s.hub.send(&s.room, "느리게").unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while s.hub.state().unwrap().1[0].live.as_ref().is_none_or(|l| !l.note.contains("큰 파일")) {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(20));
    }
    let start = Instant::now();
    s.hub.stop(&s.room).unwrap();
    s.idle();
    assert!(start.elapsed() < Duration::from_secs(8), "{:?}", start.elapsed());
    assert_eq!(s.log().last().unwrap().kind, Kind::Note);
    assert_eq!(s.say("다시").text, "처음 2개 들었어요: 다시", "못 들은 글도 함께 전한다");
}

#[test]
fn a_forgotten_conversation_starts_over_with_the_history() {
    let s = stage(BotAgent::Claude, Permission::Read);
    s.say("첫째");
    s.idle();
    s.hub.forget_for_test(&s.room);
    assert_eq!(s.say("둘째").text, "처음 3개 들었어요: 둘째");
}

#[test]
fn bots_that_edit_the_same_folder_take_turns() {
    let s = stage(BotAgent::Claude, Permission::Edit);
    s.hub.send(&s.room, "허락").unwrap();
    s.wait(|l| l.last().is_some_and(|m| m.kind == Kind::Ask));
    let other = s.hub.save_bot(Bot { permission: Permission::Edit, folder: s.work.to_string_lossy().to_uppercase(), ..bot("", "다른봇") }).unwrap();
    let second = s.hub.direct(&other.id).unwrap();
    s.hub.send(&second, "안녕").unwrap();
    std::thread::sleep(Duration::from_millis(400));
    let view = |id: &str| s.hub.state().unwrap().1.into_iter().find(|r| r.id == id).unwrap();
    assert!(view(&second).live.unwrap().waiting_folder);
    let ask = view(&s.room).asks[0].seq;
    s.hub.answer(&s.room, ask, false).unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while view(&second).last.is_none_or(|m| m.kind != Kind::Bot) {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_missing_folder_is_explained() {
    let s = stage(BotAgent::Claude, Permission::Read);
    std::fs::remove_dir_all(&s.work).unwrap();
    let got = s.say("안녕");
    assert_eq!(got.kind, Kind::Fail);
    assert!(got.text.contains("작업 폴더를 찾지 못했어요"));
}

/// 진짜 에이전트로 확인한다(사용량을 쓴다): `cargo test --lib real_agent -- --ignored --nocapture`
fn real(agent: BotAgent, permission: Permission, model: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("note.txt"), "비밀 낱말은 감자").unwrap();
    let open = || Hub::new(&tmp.path().join("data"), true, Box::new(take), Box::new(|_| {}));
    let ask = |hub: &Arc<Hub>, room: &str, text: &str| {
        let from = hub.send(room, text).unwrap().seq;
        let until = Instant::now() + Duration::from_secs(180);
        loop {
            let (log, view) = (hub.page(room, None, 200).unwrap().messages, hub.state().unwrap().1.remove(0));
            if let Some(card) = view.asks.first() {
                println!("  물음: {} / {}", card.text, card.code);
                hub.answer(room, card.seq, false).unwrap();
            }
            if view.live.is_none() && log.last().unwrap().seq > from {
                let last = log.last().unwrap().clone();
                println!("{agent:?} {permission:?} [{text}] → {:?} {}", last.kind, last.text);
                return last;
            }
            assert!(Instant::now() < until, "{log:?}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let hub = open();
    let saved = hub.save_bot(Bot { agent, permission, model: model.into(), folder: work.to_string_lossy().into(), rules: "답은 한 줄로 짧게.".into(), ..bot("", "봇") }).unwrap();
    let room = hub.direct(&saved.id).unwrap();
    assert!(ask(&hub, &room, "note.txt를 읽고 비밀 낱말을 말해 줘").text.contains("감자"));
    drop(hub);
    let hub = open();
    assert!(ask(&hub, &room, "방금 말한 낱말을 파일을 다시 읽지 말고 한 번 더 말해 줘").text.contains("감자"));
    ask(&hub, &room, "new.txt 파일을 만들고 안에 hi 라고 써 줘");
    assert_eq!(work.join("new.txt").exists(), permission == Permission::Edit);
    if agent == BotAgent::Claude && permission != Permission::Read {
        ask(&hub, &room, "셸 명령으로 made.txt 를 만들어 줘: echo hi > made.txt");
        assert!(!work.join("made.txt").exists(), "거절한 명령이 실행됐다");
    }
}

#[test]
#[ignore = "진짜 에이전트의 사용량을 쓴다"]
fn real_agent_claude_read() {
    real(BotAgent::Claude, Permission::Read, "haiku");
}

#[test]
#[ignore = "진짜 에이전트의 사용량을 쓴다"]
fn real_agent_claude_edit() {
    real(BotAgent::Claude, Permission::Edit, "haiku");
}

#[test]
#[ignore = "진짜 에이전트의 사용량을 쓴다"]
fn real_agent_claude_ask() {
    real(BotAgent::Claude, Permission::Ask, "haiku");
}

#[test]
#[ignore = "진짜 에이전트의 사용량을 쓴다"]
fn real_agent_codex_read() {
    real(BotAgent::Codex, Permission::Read, "");
}

#[test]
#[ignore = "진짜 에이전트의 사용량을 쓴다"]
fn real_agent_codex_edit() {
    real(BotAgent::Codex, Permission::Edit, "");
}
