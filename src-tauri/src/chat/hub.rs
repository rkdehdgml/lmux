//! 대화방의 상태와 차례. 방마다 일꾼 스레드가 하나라 한 방에서는 한 번에 한 봇만 답한다.
//! 에이전트를 실제로 부르는 일은 `turn.rs`가 맡고, 시험에서는 가짜로 바꿔 끼운다.

use super::proc::Proc;
use super::store::ChatStore;
use super::talk;
use super::types::*;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

const STORED_ANSWER: usize = 100_000;
const WAIT_STEP: std::time::Duration = std::time::Duration::from_millis(200);

/// 화면에 알리는 바뀐 것.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Change {
    Message { room: String, message: Message },
    Live { room: String, live: Option<LiveView> },
    /// 봇·방 목록을 다시 읽는다
    Lists,
    /// 화면에서 시키지 않은 일이 실패했다
    Problem { text: String },
}

/// 답하는 중인 방의 모습.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LiveView {
    pub bot: String,
    pub since: u64,
    pub note: String,
    /// 다른 봇이 같은 폴더를 고치고 있어 기다린다
    pub waiting_folder: bool,
    /// 봇끼리 이어 답한 횟수(차례대로에서는 몇 번째 봇인지)
    pub count: u32,
    pub total: u32,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RoomView {
    pub id: String,
    pub name: String,
    pub direct: bool,
    pub bots: Vec<String>,
    pub mode: Mode,
    pub limit: u32,
    pub access: Option<Access>,
    pub flow: Option<Flow>,
    pub run_key: String,
    pub read: u64,
    pub unread: usize,
    pub last: Option<Message>,
    /// 허락을 기다리는 카드
    pub asks: Vec<Message>,
    pub live: Option<LiveView>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Page {
    pub messages: Vec<Message>,
    /// 더 오래된 글이 있는지
    pub more: bool,
}

/// 봇 하나가 답할 한 차례.
#[derive(Clone, Debug)]
pub struct Job {
    pub room: String,
    pub bot: Bot,
    pub session: String,
    pub prompt: String,
    pub rules: String,
    upto: u64,
    plan: u64,
}

#[derive(Debug)]
pub enum Outcome {
    Answer { text: String, session: String },
    Stopped,
    Failed(String),
    /// 이어 갈 대화가 지워졌다. 새 대화로 다시 묻는다.
    LostSession,
}

type Turn = dyn Fn(&Arc<Hub>, &Job) -> Outcome + Send + Sync;
type Sink = dyn Fn(Change) + Send + Sync;

struct Plan {
    id: u64,
    /// (봇, 사용자가 직접 불렀는지)
    queue: VecDeque<(String, bool)>,
    count: u32,
    total: u32,
}

struct Running {
    view: LiveView,
    /// 시작할 때의 에이전트. 답하는 동안 봇 설정이 바뀌어도 실행 중인 것은 그대로다.
    agent: BotAgent,
    proc: Option<Arc<Proc>>,
    /// 카드 번호 → (에이전트의 요청 번호, 입력)
    asks: HashMap<u64, (String, Value)>,
}

#[derive(Default)]
struct Live {
    worker: bool,
    stopping: bool,
    plan: Option<Plan>,
    /// 횟수를 다 써서 멈춘 대화
    paused: Option<Plan>,
    run: Option<Running>,
}

#[derive(Default)]
struct Inner {
    loaded: bool,
    bots: Vec<Bot>,
    rooms: Vec<Room>,
    messages: HashMap<String, Vec<Message>>,
    live: HashMap<String, Live>,
    /// 고치는 중인 폴더와 그 방
    folders: Vec<(PathBuf, String)>,
    plans: u64,
    closing: bool,
}

pub struct Hub {
    pub store: ChatStore,
    inner: Mutex<Inner>,
    /// 워크플로 진행을 읽어 방에 적는 일을 하나씩 한다. 먼저 읽은 옛 상태가 나중에 적히지 않게 한다(잠금 순서: 이것 → 진행 기록 → `inner`).
    flow_gate: Mutex<()>,
    changed: Condvar,
    /// 저장된 대화의 주인인지. 아니면(두 번째 창) 읽기만 한다.
    owner: bool,
    turn: Box<Turn>,
    sink: Box<Sink>,
}

fn new_id(prefix: char) -> String {
    format!("{prefix}{:016x}", rand::random::<u64>())
}

/// 이어 갈 수 있는 대화인지 가리는 값.
fn thread_key(bot: &Bot) -> String {
    format!("{:?}|{}", bot.agent, bot.folder.to_lowercase())
}

fn room_mut<'a>(rooms: &'a mut [Room], id: &str) -> Result<&'a mut Room, String> {
    rooms.iter_mut().find(|r| r.id == id).ok_or_else(|| "대화방이 없어요".to_string())
}

fn members<'a>(room: &Room, bots: &'a [Bot]) -> Vec<&'a Bot> {
    room.bots.iter().filter_map(|id| bots.iter().find(|b| &b.id == id)).collect()
}

impl Hub {
    pub fn new(data_dir: &Path, owner: bool, turn: Box<Turn>, sink: Box<Sink>) -> Arc<Hub> {
        Arc::new(Hub { store: ChatStore::new(data_dir), inner: Mutex::new(Inner::default()), flow_gate: Mutex::new(()), changed: Condvar::new(), owner, turn, sink })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 처음 쓸 때 저장된 대화를 읽는다. 파일이 깨졌으면 오류이고, 고칠 때까지 아무것도 덮어쓰지 않는다.
    fn open(&self) -> Result<MutexGuard<'_, Inner>, String> {
        let mut inner = self.lock();
        if inner.loaded {
            return Ok(inner);
        }
        let (bots, rooms) = (self.store.bots()?, self.store.rooms()?);
        let mut messages = HashMap::new();
        for room in &rooms {
            messages.insert(room.id.clone(), self.store.messages(&room.id)?);
        }
        (inner.bots, inner.rooms, inner.messages, inner.loaded) = (bots, rooms, messages, true);
        if self.owner {
            self.settle_last_run(&mut inner);
        }
        Ok(inner)
    }

    /// 앱이 꺼질 때 하던 일은 이어 가지 않고 끊겼다고 남긴다.
    fn settle_last_run(&self, inner: &mut Inner) {
        let ids: Vec<_> = inner.rooms.iter().map(|r| r.id.clone()).collect();
        for id in ids {
            self.expire(inner, &id, &[Kind::Ask, Kind::Limit]);
            let Ok(room) = room_mut(&mut inner.rooms, &id) else { continue };
            let bot = std::mem::take(&mut room.running);
            if let Some(bot) = inner.bots.iter().find(|b| b.id == bot).cloned() {
                self.say(inner, &id, Message::new(Kind::Fail, "앱이 꺼져서 답이 끊겼어요.").by(&bot).waiting());
            }
        }
        let _ = self.store.save_rooms(&inner.rooms);
    }

    fn save_rooms(&self, inner: &Inner) {
        // 답은 이미 글 파일에 있다. 다음 저장 때 다시 쓴다.
        if let Err(e) = self.store.save_rooms(&inner.rooms) {
            eprintln!("대화방 목록: {e}");
        }
    }

    fn push(&self, inner: &mut Inner, room: &str, mut message: Message) -> Result<Message, String> {
        let list = inner.messages.entry(room.to_string()).or_default();
        message.seq = list.last().map_or(1, |m| m.seq + 1);
        self.store.append(room, &message)?;
        list.push(message.clone());
        (self.sink)(Change::Message { room: room.into(), message: message.clone() });
        Ok(message)
    }

    /// 저장하지 못해도 화면에는 보인다(답을 잃었다고 여기지 않게).
    fn say(&self, inner: &mut Inner, room: &str, message: Message) -> u64 {
        if let Ok(saved) = self.push(inner, room, message.clone()) {
            return saved.seq;
        }
        let list = inner.messages.entry(room.to_string()).or_default();
        let seq = list.last().map_or(1, |m| m.seq + 1);
        let message = Message { seq, text: format!("{}\n\n(이 글은 저장하지 못했어요)", message.text), ..message };
        list.push(message.clone());
        (self.sink)(Change::Message { room: room.into(), message });
        seq
    }

    fn set_state(&self, inner: &mut Inner, room: &str, seq: u64, state: &str) {
        let Some(slot) = inner.messages.get_mut(room).and_then(|l| l.iter_mut().find(|m| m.seq == seq)) else { return };
        let message = Message { state: state.into(), ..slot.clone() };
        *slot = message.clone();
        if let Err(e) = self.store.append(room, &message) {
            eprintln!("대화 상태: {e}");
        }
        (self.sink)(Change::Message { room: room.into(), message });
    }

    /// 기다리던 카드를 더 누를 수 없게 한다.
    fn expire(&self, inner: &mut Inner, room: &str, kinds: &[Kind]) {
        let waiting: Vec<u64> = inner.messages.get(room).into_iter().flatten().filter(|m| kinds.contains(&m.kind) && m.state == WAITING).map(|m| m.seq).collect();
        for seq in waiting {
            self.set_state(inner, room, seq, EXPIRED);
        }
    }

    fn show_live(&self, inner: &Inner, room: &str) {
        let live = inner.live.get(room).and_then(|l| l.run.as_ref()).map(|r| r.view.clone());
        (self.sink)(Change::Live { room: room.into(), live });
    }

    // ── 목록과 설정 ──

    pub fn state(&self) -> Result<(Vec<Bot>, Vec<RoomView>), String> {
        let inner = self.open()?;
        let rooms = inner
            .rooms
            .iter()
            .map(|r| {
                let list = inner.messages.get(&r.id).map(Vec::as_slice).unwrap_or_default();
                RoomView {
                    id: r.id.clone(),
                    name: r.name.clone(),
                    direct: r.direct,
                    bots: r.bots.clone(),
                    mode: r.mode,
                    limit: r.limit,
                    access: r.access,
                    flow: r.flow.clone(),
                    run_key: r.run_key.clone(),
                    read: r.read,
                    unread: list.iter().filter(|m| m.seq > r.read && matches!(m.kind, Kind::Bot | Kind::Fail)).count(),
                    last: list.last().cloned(),
                    asks: list.iter().filter(|m| m.kind == Kind::Ask && m.state == WAITING).cloned().collect(),
                    live: inner.live.get(&r.id).and_then(|l| l.run.as_ref()).map(|x| x.view.clone()),
                }
            })
            .collect();
        Ok((inner.bots.clone(), rooms))
    }

    pub fn page(&self, room: &str, before: Option<u64>, limit: usize) -> Result<Page, String> {
        let inner = self.open()?;
        let list = inner.messages.get(room).ok_or("대화방이 없어요")?;
        let end = before.map_or(list.len(), |b| list.partition_point(|m| m.seq < b));
        let start = end.saturating_sub(limit);
        Ok(Page { messages: list[start..end].to_vec(), more: start > 0 })
    }

    pub fn save_bot(&self, bot: Bot) -> Result<Bot, String> {
        let mut inner = self.open()?;
        let mut bot = check_bot(bot, &inner.bots)?;
        let mut bots = inner.bots.clone();
        if bot.id.is_empty() {
            bot.id = new_id('b');
            bots.push(bot.clone());
        } else {
            *bots.iter_mut().find(|b| b.id == bot.id).ok_or("지워진 봇이에요")? = bot.clone();
        }
        self.store.save_bots(&bots)?;
        inner.bots = bots;
        for room in inner.rooms.iter_mut().filter(|r| r.direct && r.bots.contains(&bot.id)) {
            room.name = bot.name.clone();
        }
        self.save_rooms(&inner);
        (self.sink)(Change::Lists);
        Ok(bot)
    }

    /// 봇을 지워도 지난 대화는 남긴다.
    pub fn delete_bot(&self, id: &str) -> Result<(), String> {
        let mut inner = self.open()?;
        if inner.live.values().any(|l| l.run.as_ref().is_some_and(|r| r.view.bot == id)) {
            return Err("지금 답하고 있는 봇이에요. 대화를 멈춘 뒤 지워 주세요".into());
        }
        let bots: Vec<_> = inner.bots.iter().filter(|b| b.id != id).cloned().collect();
        self.store.save_bots(&bots)?;
        inner.bots = bots;
        for room in &mut inner.rooms {
            room.threads.remove(id);
            if !room.direct {
                room.bots.retain(|b| b != id);
            }
        }
        self.save_rooms(&inner);
        (self.sink)(Change::Lists);
        Ok(())
    }

    pub fn save_room(&self, input: RoomInput) -> Result<String, String> {
        let mut inner = self.open()?;
        let name = check_room(&input.name, &input.bots, input.limit, &inner.bots)?;
        let mut rooms = inner.rooms.clone();
        let id = match &input.id {
            Some(id) => {
                let room = room_mut(&mut rooms, id)?;
                if room.direct && room.bots != input.bots {
                    return Err("1:1 대화에는 다른 봇을 넣을 수 없어요".into());
                }
                room.threads.retain(|bot, _| input.bots.contains(bot));
                (room.name, room.bots, room.mode, room.limit, room.access, room.flow) = (name, input.bots, input.mode, input.limit, input.access, input.flow);
                id.clone()
            }
            None => {
                let id = new_id('r');
                rooms.push(Room { id: id.clone(), name, direct: false, bots: input.bots, mode: input.mode, limit: input.limit, access: input.access, threads: HashMap::new(), read: 0, running: String::new(), flow: input.flow, run_key: String::new(), run_seen: String::new() });
                id
            }
        };
        self.commit_rooms(&mut inner, rooms)?;
        Ok(id)
    }

    fn commit_rooms(&self, inner: &mut Inner, rooms: Vec<Room>) -> Result<(), String> {
        self.store.save_rooms(&rooms)?;
        for room in &rooms {
            inner.messages.entry(room.id.clone()).or_default();
        }
        inner.rooms = rooms;
        (self.sink)(Change::Lists);
        Ok(())
    }

    /// 봇과의 1:1 대화방. 없으면 만든다.
    pub fn direct(&self, bot: &str) -> Result<String, String> {
        let mut inner = self.open()?;
        if let Some(room) = inner.rooms.iter().find(|r| r.direct && r.bots == [bot]) {
            return Ok(room.id.clone());
        }
        let bot = inner.bots.iter().find(|b| b.id == bot).ok_or("지워진 봇이에요")?.clone();
        let id = new_id('r');
        let room = Room { id: id.clone(), name: bot.name, direct: true, bots: vec![bot.id], mode: Mode::Call, limit: DEFAULT_LIMIT, access: None, threads: HashMap::new(), read: 0, running: String::new(), flow: None, run_key: String::new(), run_seen: String::new() };
        let rooms = inner.rooms.iter().cloned().chain([room]).collect();
        self.commit_rooms(&mut inner, rooms)?;
        Ok(id)
    }

    pub fn delete_room(&self, id: &str) -> Result<(), String> {
        let mut inner = self.open()?;
        if inner.live.get(id).is_some_and(|l| l.worker) {
            return Err("봇이 답하고 있어요. 대화를 멈춘 뒤 지워 주세요".into());
        }
        room_mut(&mut inner.rooms, id)?;
        let rooms = inner.rooms.iter().filter(|r| r.id != id).cloned().collect();
        self.commit_rooms(&mut inner, rooms)?;
        inner.messages.remove(id);
        inner.live.remove(id);
        self.store.remove_room(id)
    }

    pub fn read(&self, id: &str, seq: u64) -> Result<(), String> {
        let mut inner = self.open()?;
        let room = room_mut(&mut inner.rooms, id)?;
        if seq > room.read {
            room.read = seq;
            self.save_rooms(&inner);
            (self.sink)(Change::Lists);
        }
        Ok(())
    }

    // ── 말하기 ──

    pub fn send(self: &Arc<Self>, id: &str, text: &str) -> Result<Message, String> {
        let text = check_text(text)?;
        let mut inner = self.open()?;
        let room = room_mut(&mut inner.rooms, id)?.clone();
        let present = members(&room, &inner.bots);
        let lead = present.first().ok_or("이 방에 봇이 없어요. 봇을 초대해 주세요")?.id.clone();
        let mut called = if room.direct { Vec::new() } else { talk::mentions(&text, &present) };
        if room.mode == Mode::Turn {
            called = present.iter().map(|b| b.id.clone()).collect();
        } else if called.is_empty() {
            called = vec![lead];
        }
        let message = self.push(&mut inner, id, Message::new(Kind::User, text))?;
        if let Some(room) = inner.rooms.iter_mut().find(|r| r.id == id) {
            room.read = room.read.max(message.seq);
        }
        self.expire(&mut inner, id, &[Kind::Limit]);
        self.start(inner, id, called);
        Ok(message)
    }

    /// 하던 이야기를 새 차례로 바꾼다. 지금 답하는 봇은 답을 마치고, 그 답은 더 이어지지 않는다.
    fn start(self: &Arc<Self>, mut inner: MutexGuard<'_, Inner>, room: &str, called: Vec<String>) {
        inner.plans += 1;
        let total = called.len() as u32;
        let plan = Plan { id: inner.plans, queue: called.into_iter().map(|b| (b, true)).collect(), count: 0, total };
        let live = inner.live.entry(room.to_string()).or_default();
        live.paused = None;
        live.plan = Some(plan);
        self.wake(inner, room);
    }

    fn wake(self: &Arc<Self>, mut inner: MutexGuard<'_, Inner>, room: &str) {
        let live = inner.live.entry(room.to_string()).or_default();
        if live.worker {
            return;
        }
        live.worker = true;
        drop(inner);
        let (hub, room) = (Arc::clone(self), room.to_string());
        std::thread::spawn(move || hub.work(&room));
    }

    fn work(self: &Arc<Self>, room: &str) {
        while let Some(job) = self.next_job(room) {
            let mut outcome = (self.turn)(self, &job);
            if matches!(outcome, Outcome::LostSession) {
                let again = self.fresh(&job);
                outcome = (self.turn)(self, &again);
            }
            self.finish(&job, outcome);
        }
    }

    /// 대화 기록이 사라진 봇에게 지난 글을 모아 처음부터 전한다.
    fn fresh(&self, job: &Job) -> Job {
        let inner = self.lock();
        let log = inner.messages.get(&job.room).map(Vec::as_slice).unwrap_or_default();
        let until = log.partition_point(|m| m.seq <= job.upto);
        Job { session: String::new(), prompt: talk::prompt(&job.bot, &log[..until], 0, false), ..job.clone() }
    }

    fn next_job(&self, id: &str) -> Option<Job> {
        let mut inner = self.lock();
        let inner = &mut *inner;
        let closing = inner.closing;
        let room = inner.rooms.iter().find(|r| r.id == id).cloned();
        let live = inner.live.entry(id.to_string()).or_default();
        live.stopping = false;
        let next = room.filter(|_| !closing).and_then(|room| {
            let plan = live.plan.as_mut()?;
            while let Some((bot, direct)) = plan.queue.pop_front() {
                let Some(found) = room.bots.contains(&bot).then(|| inner.bots.iter().find(|b| b.id == bot)).flatten() else { continue };
                if !direct && plan.count >= room.limit {
                    plan.queue.push_front((bot, direct));
                    live.paused = live.plan.take();
                    return Some(Err(room.limit));
                }
                if !direct || room.mode == Mode::Turn {
                    plan.count += 1;
                }
                let view = LiveView { bot, since: crate::wf_store::now_ms(), note: String::new(), waiting_folder: false, count: plan.count, total: if room.mode == Mode::Turn { plan.total } else { room.limit } };
                return Some(Ok((room, found.clone(), plan.id, view)));
            }
            None
        });
        match next {
            Some(Ok((room, mut bot, plan, view))) => {
                bot.permission = allowed(&bot, room.access);
                live.run = Some(Running { view, agent: bot.agent, proc: None, asks: HashMap::new() });
                let thread = room.threads.get(&bot.id).filter(|t| t.key == thread_key(&bot)).cloned().unwrap_or_default();
                let log = inner.messages.get(id).map(Vec::as_slice).unwrap_or_default();
                let job = Job {
                    room: id.into(),
                    prompt: talk::prompt(&bot, log, thread.seen, !thread.session.is_empty()),
                    rules: talk::rules(&bot, &room, &members(&room, &inner.bots)),
                    session: thread.session,
                    upto: log.last().map_or(0, |m| m.seq),
                    plan,
                    bot,
                };
                if let Ok(room) = room_mut(&mut inner.rooms, id) {
                    room.running = job.bot.id.clone();
                }
                self.save_rooms(inner);
                self.show_live(inner, id);
                Some(job)
            }
            other => {
                live.worker = false;
                live.run = None;
                live.plan = None;
                if let Some(Err(limit)) = other {
                    self.say(inner, id, Message::new(Kind::Limit, format!("봇끼리 {limit}번 주고받아 멈췄어요.")).waiting());
                }
                self.show_live(inner, id);
                None
            }
        }
    }

    fn finish(&self, job: &Job, outcome: Outcome) {
        let mut inner = self.lock();
        let inner = &mut *inner;
        self.expire(inner, &job.room, &[Kind::Ask]);
        let live = inner.live.entry(job.room.clone()).or_default();
        live.run = None;
        // 앱이 꺼져서 끊긴 답은 표시를 남겨, 다음에 켤 때 다시 시도할 수 있게 한다.
        let cut = inner.closing && !live.stopping && matches!(outcome, Outcome::Stopped);
        if let Ok(room) = room_mut(&mut inner.rooms, &job.room) {
            if !cut {
                room.running.clear();
            }
            if let Outcome::Answer { session, .. } = &outcome {
                room.threads.insert(job.bot.id.clone(), Thread { session: session.clone(), seen: job.upto, key: thread_key(&job.bot) });
            }
        }
        match outcome {
            Outcome::Answer { text, .. } => {
                let (mut text, ended) = talk::take_end_mark(&text);
                if text.chars().count() > STORED_ANSWER {
                    text = format!("{}…\n\n(답이 너무 길어 여기까지만 보여요)", text.chars().take(STORED_ANSWER).collect::<String>());
                }
                self.follow(inner, job, &text, ended);
                let text = if text.is_empty() { if ended { "더 할 말이 없어요.".into() } else { "(빈 답을 받았어요)".to_string() } } else { text };
                self.say(inner, &job.room, Message::new(Kind::Bot, text).by(&job.bot));
            }
            Outcome::Failed(why) => {
                self.say(inner, &job.room, Message::new(Kind::Fail, why).by(&job.bot).waiting());
            }
            Outcome::LostSession => {
                self.say(inner, &job.room, Message::new(Kind::Fail, "이어 갈 대화를 찾지 못했어요.").by(&job.bot).waiting());
            }
            Outcome::Stopped => {}
        }
        self.save_rooms(inner);
    }

    /// 이 답 다음에 누가 말할지 정한다. 사용자가 새 글을 썼으면(차례가 바뀌었으면) 아무도 더하지 않는다.
    fn follow(&self, inner: &mut Inner, job: &Job, text: &str, ended: bool) {
        let Some(room) = inner.rooms.iter().find(|r| r.id == job.room) else { return };
        let present = members(room, &inner.bots);
        let Some(plan) = inner.live.get_mut(&job.room).and_then(|l| l.plan.as_mut()).filter(|p| p.id == job.plan) else { return };
        if room.mode == Mode::Turn || room.direct {
            return;
        }
        let called: Vec<_> = talk::mentions(text, &present).into_iter().filter(|b| b != &job.bot.id).collect();
        if called.is_empty() && room.mode == Mode::Free && !ended && plan.queue.is_empty() && present.len() > 1 {
            let me = present.iter().position(|b| b.id == job.bot.id).unwrap_or(0);
            plan.queue.push_back((present[(me + 1) % present.len()].id.clone(), false));
        }
        for bot in called {
            if !plan.queue.iter().any(|(b, _)| b == &bot) {
                plan.queue.push_back((bot, false));
            }
        }
    }

    pub fn stop(&self, id: &str) -> Result<(), String> {
        let proc = {
            let mut inner = self.open()?;
            let live = inner.live.entry(id.to_string()).or_default();
            if !live.worker {
                return Ok(());
            }
            // 멈추는 사이에 보낸 글의 차례도 함께 지운다.
            let queued = live.plan.take().is_some();
            if live.stopping && !queued {
                return Ok(());
            }
            live.stopping = true;
            let proc = live.run.as_ref().and_then(|r| r.proc.clone());
            self.say(&mut inner, id, Message::new(Kind::Note, "내가 대화를 멈췄어요."));
            proc
        };
        self.changed.notify_all();
        if let Some(proc) = proc {
            proc.kill();
        }
        Ok(())
    }

    /// 횟수를 다 쓴 대화를 이어 간다(`more`가 거짓이면 여기서 끝낸다).
    pub fn go_on(self: &Arc<Self>, id: &str, seq: u64, more: bool) -> Result<(), String> {
        let mut inner = self.open()?;
        self.waiting(&inner, id, seq, Kind::Limit)?;
        let paused = inner.live.entry(id.to_string()).or_default().paused.take().ok_or("이미 끝난 대화예요")?;
        self.set_state(&mut inner, id, seq, if more { "done" } else { "ended" });
        if more {
            inner.live.entry(id.to_string()).or_default().plan = Some(Plan { count: 0, ..paused });
            self.wake(inner, id);
        }
        Ok(())
    }

    /// 실패한 답을 다시 부탁한다.
    pub fn retry(self: &Arc<Self>, id: &str, seq: u64) -> Result<(), String> {
        let mut inner = self.open()?;
        let bot = self.waiting(&inner, id, seq, Kind::Fail)?.from;
        if !room_mut(&mut inner.rooms, id)?.bots.contains(&bot) || !inner.bots.iter().any(|b| b.id == bot) {
            return Err("이 방에 없는 봇이에요".into());
        }
        if inner.live.get(id).is_some_and(|l| l.worker) {
            return Err("다른 봇의 답이 끝난 뒤에 다시 시도해 주세요".into());
        }
        self.set_state(&mut inner, id, seq, "done");
        self.expire(&mut inner, id, &[Kind::Limit]);
        self.start(inner, id, vec![bot]);
        Ok(())
    }

    fn waiting(&self, inner: &Inner, room: &str, seq: u64, kind: Kind) -> Result<Message, String> {
        inner.messages.get(room).and_then(|l| l.iter().find(|m| m.seq == seq && m.kind == kind && m.state == WAITING)).cloned().ok_or_else(|| "이미 처리한 일이에요".to_string())
    }

    /// 사용자가 카드에서 고른 답을 에이전트에 전한다. 봇은 부를 수 없다(화면 명령으로만 온다).
    pub fn answer(&self, id: &str, seq: u64, allow: bool) -> Result<(), String> {
        let (proc, request, input) = {
            let mut inner = self.open()?;
            self.waiting(&inner, id, seq, Kind::Ask)?;
            let run = inner.live.get_mut(id).and_then(|l| l.run.as_mut()).ok_or("이미 끝난 답이에요")?;
            let (request, input) = run.asks.remove(&seq).ok_or("이미 처리한 일이에요")?;
            (run.proc.clone().ok_or("이미 끝난 답이에요")?, request, input)
        };
        let line = if allow { super::agents::claude_allow(&request, &input) } else { super::agents::claude_deny(&request, "사용자가 거절했어요") };
        let sent = proc.send(&line);
        let state = if sent.is_err() { EXPIRED } else if allow { "allowed" } else { "denied" };
        self.set_state(&mut self.lock(), id, seq, state);
        sent
    }

    // ── 실행 중인 차례가 부르는 것 ──

    pub fn attach(&self, room: &str, proc: &Arc<Proc>) {
        let mut inner = self.lock();
        let closing = inner.closing;
        let live = inner.live.entry(room.to_string()).or_default();
        if let Some(run) = live.run.as_mut() {
            run.proc = Some(Arc::clone(proc));
        }
        if live.stopping || closing {
            proc.kill();
        }
    }

    pub fn stopping(&self, room: &str) -> bool {
        let inner = self.lock();
        inner.closing || inner.live.get(room).is_some_and(|l| l.stopping)
    }

    pub fn note(&self, room: &str, note: &str) {
        let mut inner = self.lock();
        if let Some(run) = inner.live.get_mut(room).and_then(|l| l.run.as_mut()) {
            run.view.note = note.to_string();
        }
        self.show_live(&inner, room);
    }

    pub fn ask(&self, job: &Job, request: String, input: Value, message: Message) {
        let mut inner = self.lock();
        let seq = self.say(&mut inner, &job.room, message.by(&job.bot).waiting());
        if let Some(run) = inner.live.get_mut(&job.room).and_then(|l| l.run.as_mut()) {
            run.asks.insert(seq, (request, input));
        }
        (self.sink)(Change::Lists);
    }

    pub fn cancel_ask(&self, room: &str, request: &str) {
        let mut inner = self.lock();
        let Some(run) = inner.live.get_mut(room).and_then(|l| l.run.as_mut()) else { return };
        let Some(seq) = run.asks.iter().find(|(_, (r, _))| r == request).map(|(s, _)| *s) else { return };
        run.asks.remove(&seq);
        self.set_state(&mut inner, room, seq, EXPIRED);
    }

    /// `blocked`인 동안 기다린다. 그 사이 멈추면 거짓.
    pub fn wait_while(&self, room: &str, note: &str, blocked: impl Fn() -> bool) -> bool {
        let mut waited = false;
        while !self.stopping(room) {
            if !blocked() {
                if waited {
                    self.note(room, "");
                }
                return true;
            }
            if !waited {
                self.note(room, note);
                waited = true;
            }
            std::thread::sleep(WAIT_STEP);
        }
        false
    }

    pub fn problem(&self, text: String) {
        (self.sink)(Change::Problem { text });
    }

    /// 고칠 폴더를 잡는다. 다른 방의 봇이 같은 폴더(위·아래 폴더 포함)를 고치고 있으면 기다린다. 멈추면 None.
    pub fn take_folder<'a>(&'a self, room: &str, folder: &Path) -> Option<FolderGuard<'a>> {
        let folder = PathBuf::from(folder.to_string_lossy().to_lowercase());
        let mut inner = self.lock();
        let mut waited = false;
        loop {
            if inner.closing || inner.live.get(room).is_none_or(|l| l.stopping) {
                return None;
            }
            let busy = inner.folders.iter().any(|(f, _)| f.starts_with(&folder) || folder.starts_with(f));
            if busy != waited {
                waited = busy;
                if let Some(run) = inner.live.get_mut(room).and_then(|l| l.run.as_mut()) {
                    run.view.waiting_folder = busy;
                }
                self.show_live(&inner, room);
            }
            if !busy {
                inner.folders.push((folder.clone(), room.to_string()));
                return Some(FolderGuard { hub: self, room: room.to_string() });
            }
            inner = self.changed.wait(inner).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// 지금 이 에이전트로 답하는 봇이 있는지(계정 전환은 답이 끝난 뒤에 한다).
    pub fn busy(&self, agent: BotAgent) -> bool {
        let inner = self.lock();
        inner.live.values().filter_map(|l| l.run.as_ref()).any(|r| r.agent == agent)
    }

    /// 에이전트 쪽 대화 기록이 지워진 상황을 만든다.
    #[cfg(test)]
    pub fn forget_for_test(&self, id: &str) {
        let mut inner = self.lock();
        for thread in inner.rooms.iter_mut().filter(|r| r.id == id).flat_map(|r| r.threads.values_mut()) {
            thread.session = "gone-1".into();
        }
    }

    /// 앱이 꺼질 때 모든 에이전트를 끝낸다.
    pub fn close(&self) {
        let procs: Vec<_> = {
            let mut inner = self.lock();
            inner.closing = true;
            inner.live.values().filter_map(|l| l.run.as_ref()?.proc.clone()).collect()
        };
        self.changed.notify_all();
        for proc in procs {
            proc.kill();
        }
    }
}

pub struct FolderGuard<'a> {
    hub: &'a Hub,
    room: String,
}

impl Drop for FolderGuard<'_> {
    fn drop(&mut self) {
        self.hub.lock().folders.retain(|(_, r)| r != &self.room);
        self.hub.changed.notify_all();
    }
}

/// 화면이 보내는 방 설정. 번호가 없으면 새 방이다.
#[derive(serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RoomInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub bots: Vec<String>,
    #[serde(default)]
    pub mode: Mode,
    pub limit: u32,
    #[serde(default)]
    pub access: Option<Access>,
    #[serde(default)]
    pub flow: Option<Flow>,
}

#[path = "flow.rs"]
pub mod flow;

#[cfg(test)]
#[path = "hub_tests.rs"]
mod tests;
