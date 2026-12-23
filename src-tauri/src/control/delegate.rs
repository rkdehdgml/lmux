//! 위임 뒤에 따라오는 일 두 가지.
//! - 회신(`--notify`): 맡긴 세션이 끝나거나 승인을 기다리게 되면 맡긴 세션에 한 줄로 알린다(한 번만).
//! - 다음 지시 대기열: 사람이 세션마다 넣어 둔 지시를, 그 세션이 쉬는 중이 되면 앞에서부터 하나씩 보낸다.
//!
//! 둘 다 앱 메모리에만 있다(앱을 다시 시작하면 사라진다). 실제 전송은 모두 `Control::deliver`를 거쳐
//! 쉬는 중 확인·승인 질문 확인 같은 안전 검사를 그대로 받는다.

use super::app_api::{Control, Host, SessionRow, controllable, kind_name};
use super::screen::render;
use super::send::sanitize;
use super::state::{AgentState, has_working_line};
use super::wf_api::HandoffScope;
use crate::agent::Agent;
use crate::events::Live;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// 호출 세션 하나가 동시에 기다릴 수 있는 회신 수(감시 + 보내지 못한 회신, 처리 중인 것 포함).
pub const MAX_WATCHES: usize = 8;
/// 세션 하나의 다음 지시 대기열 최대 길이.
pub const MAX_QUEUE: usize = 5;
/// 상태 변화가 이만큼 없으면 감시를 버리고, 보내지 못한 회신도 이만큼 지나면 버린다.
const TTL: Duration = Duration::from_secs(30 * 60);
/// 대기열 지시를 보낸 뒤 이 시간 안에 실제로 일을 시작하는 것을 못 보면 대기열을 멈춘다.
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// 자동 전송(대기열·회신) 전에 출력이 이만큼 멈춰 있어야 한다.
const AUTO_QUIET_MS: u64 = 5000;
/// 감시 주기.
const TICK: Duration = Duration::from_millis(1500);
/// 쓰다 만 글로 자동 전송을 보류하는 최대 시간(마지막 입력부터). 지난 뒤에는 글을 다 지운 것으로 본다.
const DRAFT_HOLD: Duration = Duration::from_secs(5 * 60);
/// 보류 이유(대기열 화면에 한 줄로 보인다).
const HELD_DRAFT: &str = "입력 중이라 보류";
const HELD_LEFTOVER: &str = "보낸 지시가 입력창에 남았을 수 있어 보류(세션에 직접 입력하면 풀려요)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fired {
    Done,
    /// 사람이 Esc로 중단했다.
    Interrupted,
    Waiting,
    Ended,
}

struct Watch {
    target: String,
    agent: Agent,
    run: u64,
    caller: String,
    caller_run: u64,
    /// 지시를 보내기 전의 작업 표식(`work_mark`). 이보다 뒤의 신호만 "일을 시작했다"로 본다.
    mark: u64,
    /// 대상이 실제로 일을 시작한 것을 봤는지. 보기 전의 "쉬는 중"은 끝난 것이 아니다.
    started: bool,
    last: Option<AgentState>,
    /// 마지막으로 상태가 바뀐 시각(등록 시각부터).
    changed: Instant,
}

struct Reply {
    caller: String,
    target: String,
    fired: Fired,
    caller_run: u64,
    text: String,
    since: Instant,
}

/// 다른 단계 세션이 넘겨 맡겨 둔 것이라는 표시. 맡길 때의 진행(Run)이 그대로일 때만 전달한다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HandedOff {
    pub from: String,
    pub scope: HandoffScope,
}

/// 대기열 항목. `id`로 지우고 보낸 것을 지운다(순번은 그사이 바뀔 수 있다).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct QueueItem {
    pub id: u64,
    pub text: String,
    /// 넣을 때 세션의 실행 번호. 세션이 다시 시작되면 이 지시는 보내지 않는다.
    #[serde(skip)]
    run: u64,
    /// 다른 단계 세션이 넘긴 것(사람이 넣은 것과 달리 `take_handoffs`로 바로 받을 수 있다).
    #[serde(skip)]
    handoff: Option<HandedOff>,
}

/// 화면에 보내는 대기열 모습.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct QueueView {
    pub items: Vec<QueueItem>,
    /// 멈춘 이유. 있으면 보내지 않는다.
    pub error: Option<String>,
    /// 변경 번호(앱 전체에서 늘어나기만 한다). 화면은 이보다 작은 번호의 응답을 버린다.
    pub rev: u64,
    /// 잠시 보내지 않는 이유(사람이 입력 중 등). 멈춤과 달리 저절로 풀린다.
    pub held: Option<String>,
}

struct Block {
    /// 이 항목을 지워야 풀린다. `None`이면 사람이 대기열을 고치면 풀린다.
    item: Option<u64>,
    reason: String,
}

/// 대기열에서 마지막으로 보낸 지시의 추적.
struct AfterSend {
    at: Instant,
    run: u64,
    mark: u64,
    started: bool,
}

#[derive(Default)]
struct Queue {
    items: Vec<QueueItem>,
    block: Option<Block>,
    /// 지금 보내는 항목(지울 수 없다).
    sending: Option<u64>,
    /// 보낸 지시가 실제로 시작했다가 끝나야(쉬는 중) 다음 것을 보낸다.
    after_send: Option<AfterSend>,
    /// 마지막으로 항목을 넣은 시각(세션 목록을 읽은 뒤 생긴 대기열을 지우지 않게).
    touched: Option<Instant>,
    rev: u64,
    held: Option<String>,
}

impl Queue {
    fn view(&self) -> QueueView {
        QueueView { items: self.items.clone(), error: self.block.as_ref().map(|b| b.reason.clone()), rev: self.rev, held: self.held.clone() }
    }

    /// 사람이 대기열을 고쳤다: 항목에 묶이지 않은 멈춤은 푼다.
    fn edited(&mut self) {
        if self.block.as_ref().is_some_and(|b| b.item.is_none()) {
            self.block = None;
            self.after_send = None;
        }
    }
}

pub struct Book {
    watches: Vec<Watch>,
    replies: Vec<Reply>,
    /// (호출 세션, 대상)별로 호출 세션이 대상 화면을 마지막으로 읽은 시각. 이보다 먼저 끝난 Done 회신은 보내지 않는다.
    read: HashMap<(String, String), Instant>,
    queues: HashMap<String, Queue>,
    /// 호출 세션별 예약 수(감시·회신, 처리 중인 것 포함).
    reserved: HashMap<String, usize>,
    /// 세션별 (실행 번호, 사람이 입력창에 쓰다 만 글이 있는지, 마지막 입력 시각).
    drafts: HashMap<String, (u64, bool, Instant)>,
    /// 세션별 사람 입력 세대(입력마다 늘어난다). 붙여넣기 전과 Enter 직전이 다르면 Enter를 보내지 않는다.
    input_gen: HashMap<String, u64>,
    /// 붙여넣은 뒤 실패한 세션의 실행 번호. 입력창에 글이 남았을 수 있어 사람이 다시 입력할 때까지 자동 전송을 멈춘다.
    leftover: HashMap<String, u64>,
    /// 세션별 Claude 작업 훅(UserPromptSubmit·PreToolUse·PostToolUse) 수신 수.
    work_hooks: HashMap<String, u64>,
    /// 마지막 응답이 사람의 중단(Esc)으로 끝난 Claude 세션과 그 실행 번호. 다음 지시를 받으면 지운다.
    interrupted: HashMap<String, u64>,
    /// 세션별 마지막 중단 때의 작업 표식(`work_hooks`). 감시한 작업이 중단됐는지 본다(그 뒤 새 지시를 받아도 남는다).
    interrupt_marks: HashMap<String, u64>,
    next_item: u64,
    rev: u64,
    ttl: Duration,
    start_timeout: Duration,
    draft_hold: Duration,
}

impl Default for Book {
    fn default() -> Self {
        Book {
            watches: Vec::new(),
            replies: Vec::new(),
            queues: HashMap::new(),
            reserved: HashMap::new(),
            read: HashMap::new(),
            drafts: HashMap::new(),
            input_gen: HashMap::new(),
            leftover: HashMap::new(),
            work_hooks: HashMap::new(),
            interrupted: HashMap::new(),
            interrupt_marks: HashMap::new(),
            next_item: 1,
            rev: 0,
            ttl: TTL,
            start_timeout: START_TIMEOUT,
            draft_hold: DRAFT_HOLD,
        }
    }
}

impl Book {
    fn release(&mut self, caller: &str) {
        if let Some(n) = self.reserved.get_mut(caller) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                self.reserved.remove(caller);
            }
        }
    }

    /// 대기열 하나를 바꿀 때 새 변경 번호를 붙인다.
    fn queue_mut(&mut self, id: &str) -> Option<&mut Queue> {
        self.rev += 1;
        let rev = self.rev;
        let q = self.queues.get_mut(id)?;
        q.rev = rev;
        Some(q)
    }
}

/// 화면이 보낸 입력이 사람의 타자인지 보고, 그렇다면 입력 뒤 "쓰다 만 글이 있다"(true)·"제출했다"(false)를 돌려준다.
/// 터미널 질의 응답·좌우 방향키 같은 제어 순서는 타자로 보지 않는다. 붙여넣기 괄호 안의 글은 모두 타자다.
/// ↑·↓(입력 기록 불러오기)와 Alt+글자(이미지 붙여넣기 Alt+V 등)는 입력창을 채울 수 있어 쓰다 만 글로 본다.
pub fn typed_draft(data: &[u8]) -> Option<bool> {
    let mut draft = None;
    let mut pasting = false;
    let mut i = 0;
    while i < data.len() {
        if data[i] == 0x1b {
            match data.get(i + 1) {
                Some(b'[') => {
                    let start = i + 2;
                    let mut end = start;
                    while end < data.len() && !(0x40..=0x7e).contains(&data[end]) {
                        end += 1;
                    }
                    match &data[start..(end + 1).min(data.len())] {
                        b"200~" => pasting = true,
                        b"201~" => pasting = false,
                        [.., b'A' | b'B'] => draft = Some(true),
                        _ => {}
                    }
                    i = end + 1;
                }
                Some(b']') => {
                    // OSC: BEL 또는 ESC \ 까지.
                    let mut end = i + 2;
                    while end < data.len() && data[end] != 0x07 && !(data[end] == 0x1b && data.get(end + 1) == Some(&b'\\')) {
                        end += 1;
                    }
                    i = end + if data.get(end) == Some(&0x07) { 1 } else { 2 };
                }
                Some(b'O') => {
                    if matches!(data.get(i + 2), Some(b'A' | b'B')) {
                        draft = Some(true);
                    }
                    i += 3
                }
                Some(c) => {
                    if c.is_ascii_graphic() {
                        draft = Some(true);
                    }
                    i += 2
                }
                None => i += 1,
            }
            continue;
        }
        draft = Some(pasting || !matches!(data[i], b'\r' | 0x03));
        i += 1;
    }
    draft
}

fn book_read(read: &HashMap<(String, String), Instant>, r: &Reply) -> Option<Instant> {
    read.get(&(r.caller.clone(), r.target.clone())).copied()
}

/// Done 회신이 읽은 시각 이전에 울렸으면(결과가 읽은 화면에 있었다) 이미 읽은 것이다.
fn already_read(read_at: &Option<Instant>, r: &Reply) -> bool {
    r.fired == Fired::Done && read_at.is_some_and(|at| r.since <= at)
}

fn reply_text(fired: Fired, id: &str, agent: Agent) -> String {
    let who = format!("{id}({})", kind_name(agent));
    match fired {
        Fired::Done => format!("[lmux] {who} 작업이 끝났어요. 결과: lmuxctl screen {id}"),
        Fired::Interrupted => format!("[lmux] {who} 작업을 사용자가 중단했어요. 끝난 결과가 아니에요. 화면: lmuxctl screen {id}"),
        Fired::Waiting => format!("[lmux] {who} 세션이 승인을 기다려요. 사용자가 답해야 해요. 화면: lmuxctl screen {id}"),
        Fired::Ended => format!("[lmux] {who} 세션이 종료되었거나 다시 시작되었어요. 결과는 확인하지 못했어요"),
    }
}

/// 앱이 켜져 있는 동안 감시 스레드를 돌린다.
pub fn start<H: Host>(control: Arc<Control<H>>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(TICK);
        control.tick();
    });
}

impl<H: Host> Control<H> {
    fn book(&self) -> MutexGuard<'_, Book> {
        self.delegate.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn running_run(&self, id: &str) -> Option<u64> {
        self.host.activity(id).filter(|a| !a.exited).map(|a| a.run)
    }

    /// 사람이 화면에서 세션에 입력했다(화면의 `session_write`).
    /// 쓰기가 성공한 뒤에 부른다. 사람이 입력했으니 붙여넣기 실패로 남은 글의 보류도 푼다.
    pub fn note_input(&self, id: &str, run: u64, data: &[u8]) {
        if let Some(draft) = typed_draft(data) {
            let mut book = self.book();
            book.drafts.insert(id.into(), (run, draft, Instant::now()));
            *book.input_gen.entry(id.into()).or_default() += 1;
            book.leftover.remove(id);
        }
    }

    /// 사람 입력 세대. 붙여넣기 전과 Enter 직전에 비교한다.
    pub(super) fn input_gen(&self, id: &str) -> u64 {
        self.book().input_gen.get(id).copied().unwrap_or(0)
    }

    /// 붙여넣은 뒤 실패했다: 이 실행에서는 사람이 다시 입력할 때까지 자동으로 보내지 않는다.
    pub(super) fn note_leftover(&self, id: &str, run: u64) {
        self.book().leftover.insert(id.into(), run);
    }

    /// 자동 전송을 잠시 보류하는 이유(붙여넣기 실패로 글이 남았을 수 있음, 사람이 쓰다 만 글).
    fn hold_reason(&self, id: &str, run: u64) -> Option<&'static str> {
        let book = self.book();
        if book.leftover.get(id) == Some(&run) {
            return Some(HELD_LEFTOVER);
        }
        match book.drafts.get(id) {
            Some(&(r, true, at)) if r == run && at.elapsed() < book.draft_hold => Some(HELD_DRAFT),
            _ => None,
        }
    }

    /// Claude 훅 이벤트를 받았다. 작업 훅이면 작업 표식을 늘린다.
    pub fn note_hook(&self, id: &str, hook: &str) {
        if matches!(hook, "UserPromptSubmit" | "PreToolUse" | "PostToolUse") {
            let mut book = self.book();
            *book.work_hooks.entry(id.into()).or_default() += 1;
            if hook == "UserPromptSubmit" {
                book.interrupted.remove(id);
            }
        }
    }

    /// 사람이 Claude의 응답을 중단했다. 남은 대기열은 사람이 고칠 때까지 멈춘다(중단하자마자 다음 지시가 나가지 않게).
    pub fn note_interrupt(&self, id: &str) {
        let run = self.host.activity(id).map(|a| a.run);
        let view = {
            let mut book = self.book();
            if let Some(run) = run {
                book.interrupted.insert(id.into(), run);
            }
            let mark = book.work_hooks.get(id).copied().unwrap_or(0);
            book.interrupt_marks.insert(id.into(), mark);
            if !book.queues.get(id).is_some_and(|q| !q.items.is_empty() && q.block.is_none()) {
                return;
            }
            let Some(q) = book.queue_mut(id) else { return };
            q.block = Some(Block { item: None, reason: "작업을 중단해서 멈췄어요. 대기열을 고치면 다시 보내요".into() });
            q.view()
        };
        self.host.queue_changed(id, &view);
    }

    /// 이 실행의 마지막 응답이 사람의 중단으로 끝났고 아직 새 지시를 받지 않았는지.
    pub(super) fn was_interrupted(&self, id: &str, run: u64) -> bool {
        self.book().interrupted.get(id) == Some(&run)
    }

    /// 지시를 보내기 전에 잡아 두는 작업 표식.
    pub(super) fn work_mark(&self, id: &str) -> u64 {
        self.book().work_hooks.get(id).copied().unwrap_or(0)
    }

    /// 표식 뒤에 실제로 일을 시작했는지. Claude는 작업 훅을 받았거나 지금 작업 중, Codex는 화면의 작업 줄만 인정한다
    /// (최근 출력만으로는 인정하지 않는다: 입력 반향·화면 갱신일 수 있다).
    fn work_started(&self, row: &SessionRow, run: u64, mark: u64) -> bool {
        match row.agent {
            Agent::Claude => self.work_mark(&row.id) > mark || matches!(self.host.hook(&row.id), Some(Live::Working)),
            _ => self
                .host
                .snapshot(&row.id)
                .filter(|s| s.run == run && s.exit_code.is_none())
                .is_some_and(|s| has_working_line(&render(&s.bytes, s.cols, s.rows, 60))),
        }
    }

    /// 자동으로 보내도 되는 실행 번호: 쉬는 중이고(방금 보낸 것도 아니고) 출력이 `AUTO_QUIET_MS` 이상 멈췄고,
    /// 사람이 입력창에 쓰다 만 글이 없다(쓰다 만 글 뒤에 붙어 함께 제출되지 않게).
    fn auto_ready(&self, row: &SessionRow) -> Option<u64> {
        let act = self.host.activity(&row.id).filter(|a| !a.exited)?;
        if self.hold_reason(&row.id, act.run).is_some() {
            return None;
        }
        (act.idle_ms >= AUTO_QUIET_MS && self.send_state(row, &act) == AgentState::Idle).then_some(act.run)
    }

    /// `--notify` 등록: 지시를 실제로 받은 세션 `target`의 실행 번호 `run`을 감시한다.
    /// `caller_run`은 요청을 받은 때의 호출 세션 실행 번호다. 등록하지 못하면 경고 문구.
    pub(super) fn watch(&self, caller: Option<&str>, caller_run: Option<u64>, target: &str, run: u64, mark: u64) -> Result<(), String> {
        let caller = caller.ok_or("호출한 세션을 알 수 없어(LMUX_SESSION_ID 없음) --notify는 무시했어요")?;
        let rows = self.host.rows();
        let agent = |id: &str| rows.iter().find(|r| r.id == id && controllable(r.agent)).map(|r| r.agent);
        if agent(caller).is_none() {
            return Err("호출한 세션이 Claude·Codex 세션이 아니라 --notify는 무시했어요".into());
        }
        let caller_run = caller_run
            .filter(|r| self.running_run(caller) == Some(*r))
            .ok_or("요청한 뒤 호출한 세션이 끝났거나 다시 시작되어 --notify는 무시했어요")?;
        let target_agent = agent(target).ok_or("대상을 찾지 못해 --notify는 무시했어요")?;
        let mut book = self.book();
        let mine = book.reserved.entry(caller.into()).or_default();
        if *mine >= MAX_WATCHES {
            return Err(format!("기다리는 회신이 이미 {MAX_WATCHES}개라 --notify는 무시했어요"));
        }
        *mine += 1;
        book.watches.push(Watch {
            target: target.into(),
            agent: target_agent,
            run,
            caller: caller.into(),
            caller_run,
            mark,
            started: false,
            last: None,
            changed: Instant::now(),
        });
        Ok(())
    }

    /// 호출 세션이 대상 화면을 읽었다(`lmuxctl screen`): 이미 끝나 기다리는 "작업이 끝났어요" 회신은 보내지 않는다
    /// (결과를 이미 봤는데 뒤늦게 들어오면 불필요한 대화가 한 번 더 생긴다). 승인 대기·종료 알림은 그대로 둔다.
    /// 화면을 찍는 데 **성공한 뒤** 부른다(`at`은 `before_read`의 시각): 그 시각까지 끝난 회신만 지운다
    /// (찍은 뒤에 끝난 작업은 화면에 없으니 알린다). 다른 스레드의 주기가 회신을 처리하는 중이어도
    /// 읽은 시각을 남겨 두어 보내기 직전에 다시 걸러진다.
    pub(super) fn read_by(&self, caller: Option<&str>, target: &str, at: Instant) {
        let Some(caller) = caller else { return };
        let mut book = self.book();
        let key = (caller.to_string(), target.to_string());
        if book.read.get(&key).is_none_or(|old| *old < at) {
            book.read.insert(key, at);
        }
        let read = book.read.clone();
        let (gone, kept): (Vec<Reply>, Vec<Reply>) = std::mem::take(&mut book.replies).into_iter().partition(|r| already_read(&book_read(&read, r), r));
        book.replies = kept;
        for r in gone {
            book.release(&r.caller); // 지운 회신마다 그 주인의 예약을 돌려준다
        }
    }

    /// 화면을 찍기 직전에 부른다: 막 끝난 감시를 회신으로 옮기고 그 시각을 돌려준다(찍기에 성공하면 `read_by`에 넘긴다).
    pub(super) fn before_read(&self) -> Instant {
        self.tick_watches();
        Instant::now()
    }

    /// 이 회신의 결과를 호출 세션이 이미 읽었는가(잠금 안에서 다시 본다).
    fn read_already(&self, r: &Reply) -> bool {
        let book = self.book();
        already_read(&book_read(&book.read, r), r)
    }

    /// 감시 한 주기: 회신 감시 → 회신 전송 → 대기열 전송.
    pub fn tick(&self) {
        self.tick_watches();
        self.tick_replies();
        self.tick_queues();
    }

    fn tick_watches(&self) {
        // 목록을 먼저 꺼내고 세션 목록은 그 뒤에 읽는다(꺼낸 감시의 대상은 이 목록에 반드시 있다).
        let (watches, ttl) = {
            let mut book = self.book();
            (std::mem::take(&mut book.watches), book.ttl)
        };
        let rows = self.host.rows();
        let mut keep = Vec::new();
        let mut replies = Vec::new();
        let mut released = Vec::new();
        for mut w in watches {
            // 호출 세션이 끝났거나 다시 시작됐으면(다른 대화) 회신할 곳이 없다: 바로 예약을 돌려준다.
            if self.running_run(&w.caller) != Some(w.caller_run) {
                released.push(w.caller);
                continue;
            }
            let row = rows.iter().find(|r| r.id == w.target);
            // 작업 표식을 상태보다 먼저 읽는다(훅은 상태를 바꾼 뒤 표식을 늘린다: 새 표식과 지난 쉬는 중이 섞이지 않게).
            let seen = row.and_then(|r| {
                let act = self.host.activity(&r.id).filter(|a| !a.exited)?;
                let started = act.run == w.run && (w.started || self.work_started(r, act.run, w.mark));
                Some((act.run, started, self.raw_state(r, &act)))
            });
            let fired = match seen {
                None => Some(Fired::Ended),
                Some((run, ..)) if run != w.run => Some(Fired::Ended),
                // 이 지시로 시작한 작업이 중단됐다(그 뒤 새 지시로 바쁘거나 끝났어도 이 작업의 결과가 아니다).
                Some(_) if self.book().interrupt_marks.get(&w.target).is_some_and(|m| *m > w.mark) => Some(Fired::Interrupted),
                Some((_, _, AgentState::Waiting)) => Some(Fired::Waiting),
                Some((_, started, state)) => {
                    w.started = started;
                    if w.started && state == AgentState::Idle {
                        Some(Fired::Done)
                    } else {
                        if w.last != Some(state) {
                            w.last = Some(state);
                            w.changed = Instant::now();
                        }
                        None
                    }
                }
            };
            match fired {
                Some(f) => replies.push(Reply {
                    caller: w.caller.clone(),
                    target: w.target.clone(),
                    fired: f,
                    caller_run: w.caller_run,
                    text: reply_text(f, &w.target, w.agent),
                    since: Instant::now(),
                }),
                None if w.changed.elapsed() >= ttl => {
                    eprintln!("회신 감시를 버렸어요: {} → {} ({}분 동안 변화 없음)", w.target, w.caller, ttl.as_secs() / 60);
                    released.push(w.caller);
                }
                None => keep.push(w),
            }
        }
        let mut book = self.book();
        // 주기 동안 새로 등록된 감시는 뒤에 붙인다.
        keep.append(&mut book.watches);
        book.watches = keep;
        book.replies.extend(replies);
        for caller in released {
            book.release(&caller);
        }
    }

    fn tick_replies(&self) {
        let (replies, ttl) = {
            let mut book = self.book();
            (std::mem::take(&mut book.replies), book.ttl)
        };
        let rows = self.host.rows();
        let mut keep = Vec::new();
        let mut done = Vec::new();
        for r in replies {
            if r.since.elapsed() >= ttl {
                eprintln!("회신을 보내지 못하고 버렸어요: → {} (호출 세션이 계속 바빴어요)", r.caller);
                done.push(r.caller);
                continue;
            }
            // 호출 세션이 없어졌거나 끝났거나 다시 시작됐으면(다른 대화) 버린다.
            let Some(row) = rows.iter().find(|row| row.id == r.caller) else {
                done.push(r.caller);
                continue;
            };
            if self.running_run(&r.caller) != Some(r.caller_run) {
                done.push(r.caller);
                continue;
            }
            if self.auto_ready(row).is_none() {
                keep.push(r); // 바쁘거나 사람이 쓰는 중이면 다음 주기에 다시
                continue;
            }
            // 이 주기가 회신을 꺼낸 사이 호출 세션이 결과 화면을 읽었으면 보내지 않는다.
            if self.read_already(&r) {
                done.push(r.caller);
                continue;
            }
            match self.deliver(None, &r.caller, &r.text, None, Some(r.caller_run), true) {
                // 붙여넣기 전에 바빠진 것이면 다시 시도한다.
                Err(e) if !e.pasted && e.status == 409 && !e.message.contains("다시 시작") => keep.push(r),
                Err(e) => {
                    // 붙여넣은 뒤 실패했으면 입력창에 글이 남았을 수 있어 다시 보내지 않는다.
                    eprintln!("회신을 보내지 못했어요: → {} ({})", r.caller, e.message);
                    done.push(r.caller);
                }
                Ok(_) => done.push(r.caller),
            }
        }
        let mut book = self.book();
        book.replies.extend(keep);
        book.read.retain(|_, at| at.elapsed() < ttl);
        for caller in done {
            book.release(&caller);
        }
    }

    fn tick_queues(&self) {
        let at = Instant::now();
        let rows = self.host.rows();
        let ids: Vec<String> = {
            let mut book = self.book();
            // 세션이 지워진 대기열은 지운다. 세션 목록을 읽은 뒤에 생긴 것은 다음 주기에 본다.
            book.queues.retain(|id, q| rows.iter().any(|r| &r.id == id) || q.touched.is_some_and(|t| t >= at));
            book.queues.keys().cloned().collect()
        };
        for id in ids {
            let Some(row) = rows.iter().find(|r| r.id == id) else { continue };
            let Some(act) = self.host.activity(&id).filter(|a| !a.exited) else { continue };
            // 작업 표식을 상태보다 먼저 읽는다(tick_watches와 같은 이유).
            let tracked = self.book().queues.get(&id).and_then(|q| q.after_send.as_ref().map(|a| (a.run, a.mark, a.started)));
            let started = tracked.is_some_and(|(run, mark, started)| run == act.run && (started || self.work_started(row, run, mark)));
            let raw = self.raw_state(row, &act);
            let ready = self.auto_ready(row);
            let held = self.hold_reason(&id, act.run).map(str::to_string);
            let next = {
                let mut book = self.book();
                let start_timeout = book.start_timeout;
                let Some(q) = book.queue_mut(&id) else { continue };
                let mut changed = false;
                let mut next = None;
                let held = held.filter(|_| !q.items.is_empty());
                if q.held != held {
                    q.held = held;
                    changed = true;
                }
                if let Some(a) = q.after_send.as_mut() {
                    if a.run != act.run {
                        // 다시 시작됐다: 지난 실행의 추적은 버리고 맨 앞 항목의 실행 번호부터 본다.
                        q.after_send = None;
                    } else {
                        a.started = started;
                        if started && raw == AgentState::Idle {
                            q.after_send = None;
                        } else if !started && a.at.elapsed() >= start_timeout && q.block.is_none() {
                            q.block = Some(Block {
                                item: None,
                                reason: "보낸 지시가 시작되는 것을 보지 못해 멈췄어요. 세션 화면을 확인한 뒤 대기열을 고치면 다시 보내요".into(),
                            });
                            changed = true;
                        }
                    }
                }
                if q.after_send.is_none() && q.block.is_none() && q.sending.is_none() && let Some(front) = q.items.first() {
                    if front.run != act.run {
                        q.block = Some(Block {
                            item: Some(front.id),
                            reason: "세션이 다시 시작되어 멈췄어요. 이 지시를 확인해 지우면 다음 것을 보내요".into(),
                        });
                        changed = true;
                    } else if ready == Some(act.run) {
                        q.sending = Some(front.id);
                        next = Some((front.id, front.text.clone(), front.handoff.clone()));
                    }
                }
                if changed {
                    let view = q.view();
                    drop(book);
                    self.host.queue_changed(&id, &view);
                }
                next
            };
            let Some((item, text, handoff)) = next else { continue };
            if handoff.is_some_and(|h| self.handoff_is_stale(&id, &h)) {
                self.drop_item(&id, item);
                continue;
            }
            let result = self.deliver(None, &id, &text, None, Some(act.run), false);
            let view = {
                let mut book = self.book();
                let Some(q) = book.queue_mut(&id) else { continue };
                q.sending = None;
                match result {
                    Ok((_, _, mark)) => {
                        q.items.retain(|i| i.id != item);
                        q.after_send = Some(AfterSend { at: Instant::now(), run: act.run, mark, started: false });
                    }
                    // 붙여넣기 전에 바빠진 것이면 다음 기회에 다시 보낸다.
                    Err(e) if !e.pasted && e.status == 409 && !e.message.contains("다시 시작") => {}
                    // 그 밖의 실패는 이 항목을 지울 때까지 멈춘다(같은 글을 두 번 붙여넣지 않게).
                    Err(e) => q.block = Some(Block { item: Some(item), reason: e.message }),
                }
                q.view()
            };
            self.host.queue_changed(&id, &view);
        }
    }

    /// 보내려던 항목을 보내지 않고 버린다.
    fn drop_item(&self, id: &str, item: u64) {
        let view = {
            let mut book = self.book();
            let Some(q) = book.queue_mut(id) else { return };
            q.sending = None;
            q.items.retain(|i| i.id != item);
            q.view()
        };
        self.host.queue_changed(id, &view);
    }

    pub fn queue_list(&self, id: &str) -> QueueView {
        let book = self.book();
        book.queues.get(id).map(Queue::view).unwrap_or(QueueView { rev: book.rev, ..QueueView::default() })
    }

    /// 대기열 끝에 지시를 넣는다. 지금 실행 중인 세션(실행 번호)에 묶인다.
    pub fn queue_add(&self, id: &str, text: &str) -> Result<QueueView, String> {
        self.enqueue(id, text, None)
    }

    /// 일하는 중인 같은 워크플로 세션에게 넘긴 글을 맡긴다. 그 세션이 일을 마치면 대기열이 보낸다.
    pub(super) fn queue_handoff(&self, id: &str, text: &str, handoff: HandedOff) -> Result<(), String> {
        self.enqueue(id, text, Some(handoff)).map(|_| ())
    }

    /// 맡길 때의 진행이 끝나거나 바뀌었는가. 진행 기록을 읽지 못했으면 바뀌었다고 보지 않는다.
    fn handoff_is_stale(&self, id: &str, h: &HandedOff) -> bool {
        self.wf_recheck_handoff(Some(&h.from), id, &h.scope).is_err_and(|e| e.status != 500)
    }

    /// 이 세션에 맡겨진 handoff를 꺼낸다. 보내는 중이거나 붙여넣다 멈춘 것(이미 입력창에 갔을 수 있다)과 지난 실행의 것은 두고,
    /// 진행이 바뀐 것은 버린다.
    pub(super) fn take_queued_handoffs(&self, id: &str) -> Vec<String> {
        let Some(run) = self.running_run(id) else { return Vec::new() };
        let kept: Vec<(u64, HandedOff)> = {
            let book = self.book();
            let items = book.queues.get(id).map(|q| q.items.as_slice()).unwrap_or_default();
            items.iter().filter(|i| i.run == run).filter_map(|i| Some((i.id, i.handoff.clone()?))).collect()
        };
        if kept.is_empty() {
            return Vec::new();
        }
        // 진행 기록은 파일이라 잠금 밖에서 읽는다.
        let stale: Vec<u64> = kept.iter().filter(|(_, h)| self.handoff_is_stale(id, h)).map(|(n, _)| *n).collect();
        let (taken, view) = {
            let mut book = self.book();
            let Some(q) = book.queue_mut(id) else { return Vec::new() };
            let held = [q.sending, q.block.as_ref().and_then(|b| b.item)];
            let (taken, rest): (Vec<QueueItem>, Vec<QueueItem>) =
                std::mem::take(&mut q.items).into_iter().partition(|i| kept.iter().any(|(n, _)| *n == i.id) && !held.contains(&Some(i.id)));
            q.items = rest;
            (taken, q.view())
        };
        self.host.queue_changed(id, &view);
        taken.into_iter().filter(|i| !stale.contains(&i.id)).map(|i| i.text).collect()
    }

    fn enqueue(&self, id: &str, text: &str, handoff: Option<HandedOff>) -> Result<QueueView, String> {
        let text = sanitize(text)?;
        if !self.host.rows().iter().any(|r| r.id == id && controllable(r.agent)) {
            return Err("Claude·Codex 세션에만 다음 지시를 넣을 수 있어요".into());
        }
        let run = self.running_run(id).ok_or("실행 중인 세션에만 다음 지시를 넣을 수 있어요")?;
        let view = {
            let mut book = self.book();
            let item = book.next_item;
            book.queues.entry(id.into()).or_default();
            let q = book.queue_mut(id).ok_or("없는 대기열이에요")?;
            // 같은 handoff를 다시 보낸 것이면 이미 맡겨져 있다.
            if handoff.is_some() && q.items.iter().any(|i| i.text == text && i.handoff == handoff) {
                return Ok(q.view());
            }
            // 사람이 넣은 것과 다른 단계가 넘긴 것은 따로 센다(사람의 지시가 가득 차도 되돌림은 받는다).
            if q.items.iter().filter(|i| i.handoff.is_some() == handoff.is_some()).count() >= MAX_QUEUE {
                return Err(format!("다음 지시는 {MAX_QUEUE}개까지 넣을 수 있어요"));
            }
            // 보내는 중인 항목도 목록에 남아 있으니 함께 걸러진다(단축키를 두 번 눌러도 한 번만 들어간다).
            if q.items.iter().any(|i| i.text == text) {
                return Err("이미 대기열에 같은 지시가 있어요".into());
            }
            let by_human = handoff.is_none();
            q.items.push(QueueItem { id: item, text, run, handoff });
            q.touched = Some(Instant::now());
            // 멈춘 대기열은 사람이 고쳤을 때만 푼다.
            if by_human {
                q.edited();
            }
            let view = q.view();
            book.next_item += 1;
            view
        };
        self.host.queue_changed(id, &view);
        Ok(view)
    }

    /// `item` 번 항목을 지운다. 그 항목 때문에 멈춘 대기열이면 다시 보낸다.
    pub fn queue_remove(&self, id: &str, item: u64) -> Result<QueueView, String> {
        let view = {
            let mut book = self.book();
            let q = book.queue_mut(id).ok_or("없는 항목이에요")?;
            if q.sending == Some(item) {
                return Err("지금 보내는 중이라 지울 수 없어요".into());
            }
            let before = q.items.len();
            q.items.retain(|i| i.id != item);
            if q.items.len() == before {
                return Err("없는 항목이에요(이미 보냈거나 지웠어요)".into());
            }
            if q.block.as_ref().is_some_and(|b| b.item == Some(item)) {
                q.block = None;
            }
            q.edited();
            q.view()
        };
        self.host.queue_changed(id, &view);
        Ok(view)
    }

    #[cfg(test)]
    fn set_timing(&self, ttl: Duration, start_timeout: Duration) {
        let mut book = self.book();
        book.ttl = ttl;
        book.start_timeout = start_timeout;
    }

    #[cfg(test)]
    fn pending(&self) -> (usize, usize) {
        let book = self.book();
        (book.watches.len(), book.replies.len())
    }

    #[cfg(test)]
    fn reserved(&self, caller: &str) -> usize {
        self.book().reserved.get(caller).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::api::ControlApi;
    use super::super::app_api::test_support::{APPROVAL_SCREEN, Fake, FakeHost, IDLE_SCREEN, WORKING_SCREEN, control};
    use crate::events::Live;

    /// 바쁜 Codex를 작업이 끝난 쉬는 화면으로 바꾼다.
    fn finish(host: &FakeHost, id: &str) {
        host.set(id, |f| {
            f.screen = IDLE_SCREEN.into();
            f.idle_ms = 60_000;
        });
    }

    fn claude(hook: Live) -> Fake {
        Fake { agent: Agent::Claude, hook: Some(hook), ..Fake::codex("") }
    }

    /// 호출자 s1(Claude, 쉬는 중) → 대상 s2(Codex, 작업 중). 실행 번호는 둘 다 3.
    fn setup() -> (FakeHost, Control<FakeHost>) {
        let host = FakeHost::with(&[("s1", claude(Live::Done)), ("s2", Fake::codex(WORKING_SCREEN))]);
        let c = control(&host);
        (host, c)
    }

    fn sent_to(host: &FakeHost, id: &str) -> Vec<String> {
        host.writes()
            .into_iter()
            .filter(|(to, d)| to == id && d != b"\r")
            .map(|(_, d)| String::from_utf8_lossy(&d).replace("\x1b[200~", "").replace("\x1b[201~", ""))
            .collect()
    }

    fn texts(v: &QueueView) -> Vec<&str> {
        v.items.iter().map(|i| i.text.as_str()).collect()
    }

    #[test]
    fn notify_fires_once_when_the_target_goes_from_busy_to_idle() {
        let (host, c) = setup();
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        c.tick();
        assert!(sent_to(&host, "s1").is_empty(), "아직 작업 중");
        finish(&host, "s2");
        c.tick();
        let got = sent_to(&host, "s1");
        assert_eq!(got.len(), 1);
        assert!(got[0].contains("s2(codex) 작업이 끝났어요") && got[0].contains("lmuxctl screen s2"), "{got:?}");
        assert_eq!((c.pending(), c.reserved("s1")), ((0, 0), 0), "한 번 울리면 지우고 예약도 푼다");
        c.tick();
        assert_eq!(sent_to(&host, "s1").len(), 1, "다시 울리지 않는다");
    }

    #[test]
    fn a_done_reply_is_dropped_once_the_caller_read_the_target_screen() {
        let (host, c) = setup();
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        c.tick();
        finish(&host, "s2");
        let at = c.before_read();
        c.read_by(Some("s1"), "s2", at); // 회신이 가기 전에 화면을 직접 읽었다
        c.tick();
        assert!(sent_to(&host, "s1").is_empty(), "이미 읽은 결과는 알리지 않는다");
        assert_eq!((c.pending(), c.reserved("s1")), ((0, 0), 0));
        // 다른 세션이 읽은 것은 상관없다.
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        host.set("s2", |f| {
            f.screen = WORKING_SCREEN.into();
            f.idle_ms = 0;
        });
        c.tick();
        finish(&host, "s2");
        let at = c.before_read();
        c.read_by(Some("s9"), "s2", at);
        c.tick();
        assert_eq!(sent_to(&host, "s1").len(), 1);
        // 화면을 읽은 **뒤에** 끝난 작업은 알린다.
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        host.set("s2", |f| {
            f.screen = WORKING_SCREEN.into();
            f.idle_ms = 0;
        });
        c.tick();
        let at = c.before_read();
        c.read_by(Some("s1"), "s2", at);
        std::thread::sleep(std::time::Duration::from_millis(5));
        finish(&host, "s2");
        c.tick();
        // 지우지 않았다: 보냈거나(s1이 바로 쉬면) 아직 대기열에 있다(방금 받은 회신으로 s1이 잠시 바쁘면).
        assert!(sent_to(&host, "s1").len() == 2 || c.pending() == (0, 1), "읽은 뒤 끝난 작업은 남긴다");
    }

    #[test]
    fn the_artificial_busy_right_after_send_is_not_real_work() {
        // 지시를 보낸 뒤 대상이 반응하지 않으면(훅이 계속 완료) 끝남으로 알리지 않는다(방금 보낸 표시는 실제 작업이 아니다).
        let host = FakeHost::with(&[("s1", claude(Live::Done)), ("s2", claude(Live::Done))]);
        let c = control(&host);
        let warning = c.send_notify(Some("s1"), "s2", "검증해 줘", None).unwrap();
        assert_eq!(warning, None);
        c.tick();
        c.tick();
        assert!(sent_to(&host, "s1").is_empty());
        assert_eq!(c.pending(), (1, 0));
        // 실제로 일을 시작했다가 끝나면 알린다.
        host.set("s2", |f| f.hook = Some(Live::Working));
        c.tick();
        host.set("s2", |f| f.hook = Some(Live::Done));
        c.tick();
        assert_eq!(sent_to(&host, "s1").len(), 1);
    }

    #[test]
    fn a_work_hook_between_samples_counts_as_started() {
        // 1.5초 표본 사이에 시작했다 끝나도(훅이 이미 완료) 작업 훅 수신 수가 늘었으면 시작한 것이다.
        let host = FakeHost::with(&[("s1", claude(Live::Done)), ("s2", claude(Live::Done))]);
        let c = control(&host);
        c.send_notify(Some("s1"), "s2", "검증해 줘", None).unwrap();
        c.note_hook("s2", "UserPromptSubmit");
        c.note_hook("s2", "Stop");
        c.tick();
        assert_eq!(sent_to(&host, "s1").len(), 1);
    }

    #[test]
    fn recent_codex_output_alone_is_not_work() {
        let (host, c) = setup();
        host.set("s2", |f| {
            f.screen = IDLE_SCREEN.into();
            f.idle_ms = 500; // 화면 갱신·입력 반향만 있었다
        });
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        c.tick();
        finish(&host, "s2");
        c.tick();
        assert!(sent_to(&host, "s1").is_empty(), "작업 줄을 보지 못했으니 끝남이 아니다");
    }

    #[test]
    fn a_caller_restarted_before_registration_or_while_watching_gets_nothing() {
        let (host, c) = setup();
        assert!(c.watch(Some("s1"), Some(2), "s2", 3, 0).unwrap_err().contains("다시 시작"), "요청 때와 실행 번호가 다르다");
        assert!(c.watch(Some("s1"), None, "s2", 3, 0).is_err());
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        host.set("s1", |f| f.run = 4);
        c.tick();
        assert_eq!((c.pending(), c.reserved("s1")), ((0, 0), 0), "예약을 바로 돌려준다");
    }

    #[test]
    fn human_typing_holds_automatic_sends_until_submitted() {
        assert_eq!(typed_draft(b"\x1b[?1;2c"), None, "터미널 질의 응답");
        assert_eq!(typed_draft(b"\x1b[C\x1b]11;rgb:0/0/0\x07"), None, "좌우 방향키·OSC 응답");
        assert_eq!(typed_draft(b"\x1b[A"), Some(true), "↑는 입력 기록을 불러온다");
        assert_eq!(typed_draft(b"\x1bOB"), Some(true), "응용 모드 ↓");
        assert_eq!(typed_draft(b"\x1bv"), Some(true), "Alt+V 이미지 붙여넣기");
        assert_eq!(typed_draft(b"ab"), Some(true));
        assert_eq!(typed_draft(b"ab\r"), Some(false));
        assert_eq!(typed_draft(b"\x1b[200~a\rb\r\x1b[201~"), Some(true), "붙여넣은 글은 줄바꿈이 있어도 초안");
        let (host, c) = setup();
        c.note_input("s1", 3, b"\xea\xb0\x80");
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        c.tick();
        finish(&host, "s2");
        c.tick();
        assert!(sent_to(&host, "s1").is_empty(), "사람이 쓰는 중이면 붙이지 않는다");
        c.note_input("s1", 3, b"\r");
        c.tick();
        assert_eq!(sent_to(&host, "s1").len(), 1);
        // 지난 실행에서 쓰던 글은 지금 실행을 막지 않는다.
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        let c = control(&host);
        c.note_input("s2", 2, b"x");
        c.queue_add("s2", "지시").unwrap();
        c.tick();
        assert_eq!(sent_to(&host, "s2"), vec!["지시"]);
    }

    #[test]
    fn queue_tracking_is_dropped_when_the_session_restarts() {
        let host = FakeHost::with(&[("s2", claude(Live::Done))]);
        let c = control(&host);
        c.queue_add("s2", "첫째").unwrap();
        c.tick();
        assert_eq!(sent_to(&host, "s2"), vec!["첫째"]);
        host.set("s2", |f| f.run = 4); // 시작을 보지 못한 채 다시 시작됐다
        c.forget_sent("s2");
        c.queue_add("s2", "새 실행의 지시").unwrap();
        c.tick();
        assert_eq!(sent_to(&host, "s2"), vec!["첫째", "새 실행의 지시"], "지난 실행의 추적에 막히지 않는다");
    }

    #[test]
    fn queue_views_carry_an_increasing_revision() {
        let host = FakeHost::with(&[("s2", Fake::codex(WORKING_SCREEN))]);
        let c = control(&host);
        let a = c.queue_add("s2", "가").unwrap().rev;
        let b = c.queue_add("s2", "나").unwrap().rev;
        assert!(b > a);
        assert_eq!(c.queue_list("s2").rev, b);
        let id = c.queue_list("s2").items[0].id;
        assert!(c.queue_remove("s2", id).unwrap().rev > b);
    }

    #[test]
    fn send_notify_watches_the_session_that_actually_received_it() {
        let (_, c) = setup();
        c.send_notify(Some("s1"), "codex", "x", None).unwrap_err(); // 작업 중이라 거절: 감시도 없다
        assert_eq!(c.pending(), (0, 0));
        let host = FakeHost::with(&[("s1", claude(Live::Done)), ("s2", Fake::codex(IDLE_SCREEN))]);
        let c = control(&host);
        assert_eq!(c.send_notify(Some("s1"), "codex", "검증", None).unwrap(), None);
        let book = c.book();
        assert_eq!((book.watches[0].target.as_str(), book.watches[0].run), ("s2", 3));
    }

    #[test]
    fn approval_wait_and_restart_fire_their_own_messages() {
        let (host, c) = setup();
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        host.set("s2", |f| {
            f.screen = APPROVAL_SCREEN.into();
            f.idle_ms = 60_000;
        });
        c.tick();
        assert!(sent_to(&host, "s1")[0].contains("승인을 기다려요"));

        let (host, c) = setup();
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        host.set("s2", |f| f.run = 99);
        c.tick();
        assert!(sent_to(&host, "s1")[0].contains("종료되었거나 다시 시작"));

        let (host, c) = setup();
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        host.set("s2", |f| f.exit_code = Some(0));
        c.tick();
        assert!(sent_to(&host, "s1")[0].contains("종료되었거나"));
    }

    #[test]
    fn a_watch_without_change_expires_quietly_and_frees_its_slot() {
        let (host, c) = setup();
        c.set_timing(Duration::from_millis(30), START_TIMEOUT);
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        c.tick();
        std::thread::sleep(Duration::from_millis(40));
        c.tick();
        assert_eq!((c.pending(), c.reserved("s1")), ((0, 0), 0));
        assert!(sent_to(&host, "s1").is_empty());
    }

    #[test]
    fn a_busy_caller_gets_the_reply_later_and_a_restarted_caller_gets_none() {
        let (host, c) = setup();
        host.set("s1", |f| f.hook = Some(Live::Working));
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        c.tick();
        finish(&host, "s2");
        c.tick();
        assert!(sent_to(&host, "s1").is_empty(), "호출 세션이 바쁘면 보내지 않는다");
        assert_eq!(c.pending(), (0, 1));
        host.set("s1", |f| f.hook = Some(Live::Done));
        c.tick();
        assert_eq!(sent_to(&host, "s1").len(), 1);
        assert_eq!(c.pending(), (0, 0), "회신 글은 감시를 만들지 않는다");
        // 기다리는 동안 호출 세션이 다시 시작되면(다른 대화) 회신하지 않는다.
        let (host, c) = setup();
        host.set("s1", |f| f.hook = Some(Live::Working));
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        c.tick();
        finish(&host, "s2");
        c.tick();
        host.set("s1", |f| {
            f.hook = Some(Live::Done);
            f.run = 7;
        });
        c.tick();
        assert!(sent_to(&host, "s1").is_empty());
        assert_eq!((c.pending(), c.reserved("s1")), ((0, 0), 0));
    }

    #[test]
    fn a_caller_typing_in_its_input_does_not_get_the_reply_pasted_in() {
        let (host, c) = setup();
        host.set("s1", |f| f.idle_ms = 1000); // 방금 출력이 있었다(사람이 치는 중일 수 있다)
        c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        c.tick();
        finish(&host, "s2");
        c.tick();
        assert!(sent_to(&host, "s1").is_empty());
        host.set("s1", |f| f.idle_ms = 60_000);
        c.tick();
        assert_eq!(sent_to(&host, "s1").len(), 1);
    }

    #[test]
    fn notify_needs_a_known_agent_caller_and_is_capped_including_pending_replies() {
        let (host, c) = setup();
        assert!(c.watch(None, Some(3), "s2", 3, 0).unwrap_err().contains("LMUX_SESSION_ID"));
        host.0.lock().unwrap().sessions.insert("sh".into(), Fake { agent: Agent::None, ..Fake::codex("") });
        assert!(c.watch(Some("sh"), Some(3), "s2", 3, 0).is_err());
        assert!(c.watch(Some("s1"), Some(3), "없음", 3, 0).is_err());
        host.set("s1", |f| f.hook = Some(Live::Working)); // 회신을 받지 못하는 상태
        for _ in 0..MAX_WATCHES {
            c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap();
        }
        assert!(c.watch(Some("s1"), Some(3), "s2", 3, 0).unwrap_err().contains("이미"));
        c.tick();
        finish(&host, "s2");
        c.tick();
        assert_eq!(c.pending(), (0, MAX_WATCHES), "모두 울렸지만 아직 보내지 못한 회신");
        assert!(c.watch(Some("s1"), Some(3), "s2", 3, 0).is_err(), "보내지 못한 회신도 개수에 든다");
    }

    #[test]
    fn the_queue_waits_for_real_work_to_start_and_finish_before_the_next_item() {
        let host = FakeHost::with(&[("s2", Fake::codex(WORKING_SCREEN))]);
        let c = control(&host);
        c.queue_add("s2", "첫째").unwrap();
        c.queue_add("s2", "둘째").unwrap();
        c.tick();
        assert!(sent_to(&host, "s2").is_empty(), "작업 중에는 보내지 않는다");
        finish(&host, "s2");
        c.tick();
        assert_eq!(sent_to(&host, "s2"), vec!["첫째"]);
        assert_eq!(texts(&c.queue_list("s2")), vec!["둘째"]);
        c.tick(); // 제출된 지시로 작업 중(가짜 Codex는 Enter 뒤 작업 화면)
        c.forget_sent("s2");
        finish(&host, "s2");
        c.tick(); // 바빴다가 쉬었다: 이제 다음 것
        assert_eq!(sent_to(&host, "s2"), vec!["첫째", "둘째"]);
        assert!(c.queue_list("s2").items.is_empty());
        let logs = host.0.lock().unwrap().logs.clone();
        assert!(logs.iter().all(|l| !l.contains("첫째")), "대기열 본문은 기록하지 않는다: {logs:?}");
    }

    #[test]
    fn a_handoff_does_not_release_a_queue_only_a_human_may_release() {
        let (_host, c) = setup();
        c.queue_add("s1", "사람 지시").unwrap();
        if let Some(q) = c.book().queue_mut("s1") {
            q.block = Some(Block { item: None, reason: "멈춤".into() });
        }
        c.queue_handoff("s1", "되돌림", HandedOff { from: "s2".into(), scope: None }).unwrap();
        assert_eq!(c.queue_list("s1").error.as_deref(), Some("멈춤"));
        c.queue_add("s1", "사람 지시 둘").unwrap();
        assert_eq!(c.queue_list("s1").error, None);
    }

    #[test]
    fn interrupting_stops_the_queue_and_the_reply_says_so() {
        let host = FakeHost::with(&[("s1", claude(Live::Done)), ("s2", claude(Live::Done))]);
        let c = control(&host);
        c.send_notify(Some("s1"), "s2", "검증해 줘", None).unwrap();
        c.note_hook("s2", "UserPromptSubmit");
        host.set("s2", |f| f.hook = Some(Live::Working));
        c.queue_add("s2", "다음").unwrap();
        let before = sent_to(&host, "s2");
        c.note_interrupt("s2");
        c.forget_sent("s2");
        host.set("s2", |f| f.hook = Some(Live::Done));
        c.tick();
        assert_eq!(sent_to(&host, "s2"), before, "중단하자마자 다음 지시를 보내지 않는다");
        assert!(c.queue_list("s2").error.is_some_and(|e| e.contains("중단")));
        let reply = sent_to(&host, "s1");
        assert!(reply.len() == 1 && reply[0].contains("중단했어요"), "{reply:?}");
        // 답변 전에 중단하면 지시가 입력창에 되돌아온다: 그 뒤에 붙이지 않는다.
        host.set("s2", |f| f.screen = "────\n❯ 검증해 줘\n────".into());
        let err = ControlApi::send(&c, None, "s2", "새 지시", None).unwrap_err();
        assert!(err.status == 409 && err.message.contains("입력창"), "{}", err.message);
        assert_eq!(sent_to(&host, "s2"), before);
        host.set("s2", |f| f.screen = "∷ Interrupted · What should Claude do instead?\n────\n❯ \n────".into());
        // 사람이 대기열을 고치면 다시 보낸다.
        c.queue_add("s2", "그다음").unwrap();
        c.tick();
        assert_eq!(sent_to(&host, "s2").last().map(String::as_str), Some("다음"));
    }

    #[test]
    fn a_new_prompt_right_after_an_interrupt_does_not_turn_the_reply_into_done() {
        let host = FakeHost::with(&[("s1", claude(Live::Done)), ("s2", claude(Live::Done))]);
        let c = control(&host);
        c.note_hook("s2", "UserPromptSubmit");
        c.note_interrupt("s2"); // 보내기 전의 중단은 상관없다
        c.note_hook("s2", "UserPromptSubmit");
        c.send_notify(Some("s1"), "s2", "검증해 줘", None).unwrap();
        c.tick();
        assert!(sent_to(&host, "s1").is_empty());
        c.note_hook("s2", "UserPromptSubmit");
        c.note_interrupt("s2");
        c.note_hook("s2", "UserPromptSubmit"); // 감시 주기 전에 사람이 새 지시를 냈다
        c.note_hook("s2", "Stop");
        c.tick();
        let reply = sent_to(&host, "s1");
        assert!(reply.len() == 1 && reply[0].contains("중단했어요"), "{reply:?}");
    }

    #[test]
    fn an_item_that_never_started_stops_the_queue_until_a_human_edits_it() {
        // 훅이 계속 완료(반응 없음)면 다음 것을 보내지 않고, 시간이 지나면 멈춤을 알린다.
        let host = FakeHost::with(&[("s2", claude(Live::Done))]);
        let c = control(&host);
        c.set_timing(TTL, Duration::from_millis(30));
        c.queue_add("s2", "첫째").unwrap();
        c.queue_add("s2", "둘째").unwrap();
        c.tick();
        c.forget_sent("s2");
        c.tick();
        assert_eq!(sent_to(&host, "s2"), vec!["첫째"], "실제 작업을 보지 못했으니 둘째는 보내지 않는다");
        std::thread::sleep(Duration::from_millis(40));
        c.tick();
        assert!(c.queue_list("s2").error.is_some());
        c.queue_add("s2", "셋째").unwrap();
        assert!(c.queue_list("s2").error.is_none(), "사람이 고치면 풀린다");
        c.tick();
        assert_eq!(sent_to(&host, "s2"), vec!["첫째", "둘째"]);
    }

    #[test]
    fn items_from_an_earlier_run_are_not_sent_after_a_restart() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        let c = control(&host);
        let first = c.queue_add("s2", "옛 지시").unwrap().items[0].id;
        host.set("s2", |f| f.run = 4);
        c.queue_add("s2", "새 지시").unwrap();
        c.tick();
        assert!(host.writes().is_empty());
        assert!(c.queue_list("s2").error.unwrap().contains("다시 시작"));
        let other = c.queue_list("s2").items[1].id;
        c.queue_remove("s2", other).unwrap();
        c.queue_add("s2", "새 지시").unwrap();
        assert!(c.queue_list("s2").error.is_some(), "다른 편집으로는 풀리지 않는다");
        c.queue_remove("s2", first).unwrap();
        c.tick();
        assert_eq!(sent_to(&host, "s2"), vec!["새 지시"]);
    }

    #[test]
    fn a_failed_item_stays_locked_until_that_item_is_removed() {
        // 붙여넣은 뒤 승인 질문이 뜨면 Enter를 보내지 않고 실패한다.
        let host = FakeHost::with(&[("s2", Fake { after_write_screen: Some(APPROVAL_SCREEN.into()), ..Fake::codex(IDLE_SCREEN) })]);
        let c = control(&host);
        let a = c.queue_add("s2", "가").unwrap().items[0].id;
        c.tick();
        assert!(c.queue_list("s2").error.is_some());
        c.queue_add("s2", "나").unwrap();
        host.set("s2", |f| f.screen = IDLE_SCREEN.into());
        c.forget_sent("s2");
        c.tick();
        assert_eq!(host.writes().len(), 1, "무관한 편집으로 풀려 같은 글을 다시 붙여넣으면 안 된다");
        c.queue_remove("s2", a).unwrap();
        c.tick();
        assert_eq!(host.writes().len(), 1, "남은 글을 사람이 정리(입력)하기 전에는 보내지 않는다");
        c.note_input("s2", 3, b"\x03"); // 사람이 입력창을 비웠다(Ctrl+C)
        c.tick();
        assert_eq!(sent_to(&host, "s2"), vec!["가", "나"]);
    }

    #[test]
    fn items_are_removed_by_id_and_not_while_sending() {
        let host = FakeHost::with(&[("s2", Fake::codex(WORKING_SCREEN))]);
        let c = control(&host);
        for t in ["A", "B", "C"] {
            c.queue_add("s2", t).unwrap();
        }
        let ids: Vec<u64> = c.queue_list("s2").items.iter().map(|i| i.id).collect();
        assert_eq!(texts(&c.queue_remove("s2", ids[1]).unwrap()), vec!["A", "C"]);
        assert!(c.queue_remove("s2", ids[1]).is_err(), "이미 지운 id");
        c.book().queues.get_mut("s2").unwrap().sending = Some(ids[0]);
        assert!(c.queue_remove("s2", ids[0]).unwrap_err().contains("보내는 중"));
    }

    #[test]
    fn the_queue_holds_while_the_session_waits_for_approval_is_unknown_or_has_fresh_output() {
        let host = FakeHost::with(&[
            ("a", Fake::codex(APPROVAL_SCREEN)),
            ("u", Fake::codex("모르는 화면")),
            ("t", Fake { idle_ms: 1000, ..claude(Live::Done) }),
        ]);
        let c = control(&host);
        for id in ["a", "u", "t"] {
            c.queue_add(id, "지시").unwrap();
        }
        c.tick();
        assert!(host.writes().is_empty());
    }

    #[test]
    fn the_same_text_is_not_queued_twice_even_while_it_is_being_sent() {
        let host = FakeHost::with(&[("s2", Fake::codex(WORKING_SCREEN))]);
        let c = control(&host);
        let id = c.queue_add("s2", "/compact").unwrap().items[0].id;
        assert!(c.queue_add("s2", "/compact").unwrap_err().contains("같은 지시"));
        c.book().queues.get_mut("s2").unwrap().sending = Some(id);
        assert!(c.queue_add("s2", "/compact\n").is_err(), "정리한 글로 비교한다");
        assert_eq!(c.queue_list("s2").items.len(), 1);
        c.queue_add("s2", "다른 지시").unwrap();
    }

    #[test]
    fn queue_limits_and_validation() {
        let host = FakeHost::with(&[
            ("s2", Fake::codex(WORKING_SCREEN)),
            ("sh", Fake { agent: Agent::None, ..Fake::codex("") }),
            ("off", Fake { running: false, ..Fake::codex("") }),
        ]);
        let c = control(&host);
        for i in 0..MAX_QUEUE {
            c.queue_add("s2", &format!("{i}")).unwrap();
        }
        assert!(c.queue_add("s2", "넘침").is_err());
        assert!(c.queue_add("s2", "a\x1b[31m").is_err(), "send와 같은 검사");
        assert!(c.queue_add("sh", "셸").is_err(), "에이전트 세션만");
        assert!(c.queue_add("off", "x").is_err(), "실행 중인 세션만");
        assert!(c.queue_add("없음", "x").is_err());
        assert!(c.queue_remove("s2", 999).is_err());
        let events = host.0.lock().unwrap().queue_events.len();
        assert_eq!(events, MAX_QUEUE);
        // 세션이 지워지면 대기열도 지운다.
        host.0.lock().unwrap().sessions.remove("s2");
        c.tick();
        assert!(c.queue_list("s2").items.is_empty());
    }

    #[test]
    fn a_failure_after_paste_holds_automatic_sends_until_the_human_types() {
        let host = FakeHost::with(&[("s2", Fake { after_write_screen: Some(APPROVAL_SCREEN.into()), ..Fake::codex(IDLE_SCREEN) })]);
        let c = control(&host);
        assert!(c.deliver(None, "s2", "첫째", None, None, true).unwrap_err().pasted);
        finish(&host, "s2");
        c.forget_sent("s2");
        c.queue_add("s2", "둘째").unwrap();
        c.tick();
        assert_eq!(sent_to(&host, "s2"), vec!["첫째"], "남은 글 뒤에 붙이지 않는다");
        assert_eq!(c.queue_list("s2").held.as_deref(), Some(HELD_LEFTOVER));
        c.note_input("s2", 3, b"\r");
        c.tick();
        assert_eq!(sent_to(&host, "s2"), vec!["첫째", "둘째"]);
        assert_eq!(c.queue_list("s2").held, None);
    }

    #[test]
    fn a_draft_hold_ends_after_the_time_limit_and_is_shown() {
        let host = FakeHost::with(&[("s2", Fake::codex(IDLE_SCREEN))]);
        let c = control(&host);
        c.note_input("s2", 3, b"x");
        c.queue_add("s2", "지시").unwrap();
        c.tick();
        assert!(sent_to(&host, "s2").is_empty());
        assert_eq!(c.queue_list("s2").held.as_deref(), Some(HELD_DRAFT));
        c.book().draft_hold = Duration::ZERO;
        c.tick();
        assert_eq!(sent_to(&host, "s2"), vec!["지시"], "오래 입력이 없으면 글을 다 지운 것으로 본다");
    }

    #[test]
    fn human_input_between_paste_and_enter_stops_the_enter() {
        let host = FakeHost::with(&[("s2", Fake { draft_after_snapshots: 3, ..Fake::codex(IDLE_SCREEN) })]);
        let c = Arc::new(Control::with_timing(host.clone(), Duration::from_millis(10), Duration::from_millis(30)));
        let sender = {
            let c = Arc::clone(&c);
            std::thread::spawn(move || c.deliver(None, "s2", "지시", None, None, true))
        };
        while host.writes().is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
        c.note_input("s2", 3, b"y");
        let err = sender.join().unwrap().unwrap_err();
        assert!(err.pasted && err.message.contains("사용자가 입력"), "{}", err.message);
        assert!(!host.writes().iter().any(|(_, d)| d == b"\r"), "Enter를 보내지 않는다");
    }

    #[test]
    fn an_unreadable_screen_after_enter_is_not_a_success() {
        let host = FakeHost::with(&[("s2", Fake { after_enter_screen: Some("화면이 바뀌었어요".into()), ..Fake::codex(IDLE_SCREEN) })]);
        let c = control(&host);
        let err = c.deliver(None, "s2", "지시", None, None, true).unwrap_err();
        assert!(err.pasted && err.message.contains("확인하지 못했어요"), "{}", err.message);
        assert_eq!(host.writes().iter().filter(|(_, d)| d == b"\r").count(), 1, "다시 보내지 않는다");
    }

    #[test]
    fn the_work_mark_is_taken_right_before_sending_not_before_waiting() {
        let host = FakeHost::with(&[("s1", claude(Live::Done)), ("s2", claude(Live::Working))]);
        let c = Arc::new(control(&host));
        let sender = {
            let c = Arc::clone(&c);
            std::thread::spawn(move || c.send_notify(Some("s1"), "s2", "지시", Some(5)))
        };
        std::thread::sleep(Duration::from_millis(30));
        c.note_hook("s2", "PostToolUse"); // 앞 작업의 늦은 훅
        host.set("s2", |f| f.hook = Some(Live::Done));
        assert_eq!(sender.join().unwrap().unwrap(), None);
        c.tick();
        assert!(sent_to(&host, "s1").is_empty(), "새 지시가 시작되기 전의 쉬는 중은 끝난 것이 아니다");
        c.note_hook("s2", "UserPromptSubmit");
        c.tick();
        assert_eq!(sent_to(&host, "s1").len(), 1);
    }
}
