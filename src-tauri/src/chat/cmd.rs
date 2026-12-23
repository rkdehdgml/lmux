//! 채팅 화면이 부르는 명령. 규칙은 `hub.rs`에 있고 여기는 연결만 한다.

use super::hub::{Change, Hub, Outcome, Page, RoomInput, RoomView};
use super::types::{Bot, BotAgent, Kind, Message, WAITING};
use super::{agents, turn};
use crate::wf_cmd::{self, WfDir, ensure_writable};
use crate::workspace::Workspace;
use serde::Serialize;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

const PAGE: usize = 200;

type Chat<'a> = State<'a, Arc<Hub>>;
type Shared<'a> = State<'a, Mutex<Workspace>>;

/// 앱의 대화 상태를 만든다. `owner`가 거짓이면(같은 데이터를 쓰는 두 번째 창) 저장된 대화를 건드리지 않는다.
pub fn build(app: &AppHandle, dir: &Path, owner: bool) -> Arc<Hub> {
    let (turns, screen) = (app.clone(), app.clone());
    Hub::new(
        dir,
        owner,
        Box::new(move |hub, job| {
            let _awake = Awake::start(&turns);
            if !hub.wait_while(&job.room, "계정을 바꾸는 중이라 기다려요", || super::switching(&turns, job.bot.agent)) {
                return Outcome::Stopped;
            }
            turn::take(hub, job)
        }),
        Box::new(move |change| {
            // 창에 초점이 있는지는 창 스레드가 답한다. 여기서는 대화 잠금을 쥐고 있어 기다리면 종료와 맞물릴 수 있다.
            if needs_alert(&change) {
                let (app, change) = (screen.clone(), change.clone());
                std::thread::spawn(move || alert(&app, &change));
            }
            let _ = screen.emit("lmux-chat", change);
        }),
    )
}

fn needs_alert(change: &Change) -> bool {
    matches!(change, Change::Message { message, .. } if message.kind == Kind::Ask && message.state == WAITING)
}

/// 봇이 허락을 기다리는데 창을 보고 있지 않으면 PC 알림을 띄운다.
fn alert(app: &AppHandle, change: &Change) {
    let Change::Message { message, .. } = change else { return };
    let focused = app.get_webview_window("main").and_then(|w| w.is_focused().ok()).unwrap_or(false);
    let wanted = crate::saved_settings(app).is_none_or(|s| s.notify_waiting);
    if !focused && wanted {
        use tauri_plugin_notification::NotificationExt;
        let _ = app.notification().builder().title(format!("{} — 확인이 필요해요", message.name)).show();
    }
}

/// 봇이 답하는 동안 절전을 막는다. 이 설정은 부른 스레드에만 걸리고, 봇마다 스레드가 달라 서로 섞이지 않는다.
struct Awake(bool);

impl Awake {
    fn start(app: &AppHandle) -> Awake {
        use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
        let on = crate::saved_settings(app).is_none_or(|s| s.prevent_sleep);
        if on {
            // SAFETY: 값만 넘기는 호출이고 현재 스레드에만 영향을 준다.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        }
        Awake(on)
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Power::{ES_CONTINUOUS, SetThreadExecutionState};
        if self.0 {
            // SAFETY: `start`와 같다.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        }
    }
}

#[derive(Serialize)]
pub struct ChatState {
    bots: Vec<Bot>,
    rooms: Vec<RoomView>,
}

/// 이 PC에서 봇으로 쓸 수 있는 에이전트인지.
#[derive(Serialize)]
pub struct ChatAgent {
    agent: BotAgent,
    installed: bool,
}

#[tauri::command(async)]
pub fn chat_state(chat: Chat<'_>) -> Result<ChatState, String> {
    chat.state().map(|(bots, rooms)| ChatState { bots, rooms })
}

#[tauri::command(async)]
pub fn chat_agents() -> Vec<ChatAgent> {
    [BotAgent::Claude, BotAgent::Codex].map(|agent| ChatAgent { agent, installed: agents::find(agent).is_some() }).into()
}

#[tauri::command(async)]
pub fn chat_messages(chat: Chat<'_>, room: String, before: Option<u64>) -> Result<Page, String> {
    chat.page(&room, before, PAGE)
}

#[tauri::command(async)]
pub fn chat_bot_save(chat: Chat<'_>, workspace: Shared<'_>, bot: Bot) -> Result<Bot, String> {
    ensure_writable(&workspace)?;
    chat.save_bot(bot)
}

#[tauri::command(async)]
pub fn chat_bot_delete(chat: Chat<'_>, workspace: Shared<'_>, bot: String) -> Result<(), String> {
    ensure_writable(&workspace)?;
    chat.delete_bot(&bot)
}

#[tauri::command(async)]
pub fn chat_room_save(app: AppHandle, chat: Chat<'_>, workspace: Shared<'_>, room: RoomInput) -> Result<String, String> {
    ensure_writable(&workspace)?;
    let id = chat.save_room(room)?;
    // "이 방에서 묻기"를 켜고 끈 것이 기다리는 확인 카드에 바로 나타나게 한다.
    super::runs_changed(&app);
    Ok(id)
}

/// 봇과의 1:1 대화방 번호(없으면 만든다).
#[tauri::command(async)]
pub fn chat_direct(chat: Chat<'_>, workspace: Shared<'_>, bot: String) -> Result<String, String> {
    ensure_writable(&workspace)?;
    chat.direct(&bot)
}

#[tauri::command(async)]
pub fn chat_room_delete(chat: Chat<'_>, workspace: Shared<'_>, room: String) -> Result<(), String> {
    ensure_writable(&workspace)?;
    chat.delete_room(&room)
}

#[tauri::command(async)]
pub fn chat_read(chat: Chat<'_>, workspace: Shared<'_>, room: String, seq: u64) -> Result<(), String> {
    ensure_writable(&workspace)?;
    chat.read(&room, seq)
}

#[tauri::command(async)]
pub fn chat_send(chat: Chat<'_>, workspace: Shared<'_>, room: String, text: String) -> Result<Message, String> {
    ensure_writable(&workspace)?;
    chat.send(&room, &text)
}

#[tauri::command(async)]
pub fn chat_stop(chat: Chat<'_>, room: String) -> Result<(), String> {
    chat.stop(&room)
}

/// 횟수를 다 쓴 대화를 더 이어 가거나(`more`) 끝낸다.
#[tauri::command(async)]
pub fn chat_continue(chat: Chat<'_>, workspace: Shared<'_>, room: String, seq: u64, more: bool) -> Result<(), String> {
    ensure_writable(&workspace)?;
    chat.go_on(&room, seq, more)
}

#[tauri::command(async)]
pub fn chat_retry(chat: Chat<'_>, workspace: Shared<'_>, room: String, seq: u64) -> Result<(), String> {
    ensure_writable(&workspace)?;
    chat.retry(&room, seq)
}

/// 허락 카드의 답. 사용자가 화면에서 누를 때만 온다.
#[tauri::command(async)]
pub fn chat_answer(chat: Chat<'_>, workspace: Shared<'_>, room: String, seq: u64, allow: bool) -> Result<(), String> {
    ensure_writable(&workspace)?;
    chat.answer(&room, seq, allow)
}

/// 방에서 시작한 워크플로 진행을 방에 잇는다.
#[tauri::command(async)]
pub fn chat_flow_started(chat: Chat<'_>, dir: State<'_, WfDir>, workspace: Shared<'_>, room: String, key: String) -> Result<(), String> {
    ensure_writable(&workspace)?;
    chat.link_run(&room, || crate::wf_store::find_run(&dir.0, &key)?.ok_or_else(|| "진행 중인 워크플로를 찾을 수 없어요".to_string()))
}

/// 확인 카드의 "확인하고 마치기". 사용자가 화면에서 누를 때만 온다.
#[tauri::command(async)]
pub fn chat_confirm(app: AppHandle, chat: Chat<'_>, dir: State<'_, WfDir>, workspace: Shared<'_>, room: String, seq: u64) -> Result<(), String> {
    ensure_writable(&workspace)?;
    let (key, no, round, started) = chat.confirm_target(&room, seq)?;
    wf_cmd::ensure_live(&workspace, &key)?;
    wf_cmd::confirm(&app, &dir.0, &key, no, round, Some(started)).map(drop)
}
