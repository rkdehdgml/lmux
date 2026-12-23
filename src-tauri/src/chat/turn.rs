//! 봇의 한 차례: 에이전트를 실행하고 출력을 읽어 답·실패·허락 요청으로 바꾼다.

use super::agents::{self, Event};
use super::hub::{Hub, Job, Outcome};
use super::proc::{self, Launch, Proc};
use super::types::{BotAgent, Kind, Message, Permission};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 에이전트가 말한 것을 모은 결과.
#[derive(Default)]
struct Heard {
    session: String,
    text: String,
    warning: String,
    done: Option<Result<Option<String>, String>>,
}

pub fn take(hub: &Arc<Hub>, job: &Job) -> Outcome {
    let Some(exe) = agents::find(job.bot.agent) else {
        return Outcome::Failed(format!("{}가 이 PC에 설치돼 있지 않아요.", job.bot.agent.label()));
    };
    with_exe(hub, job, exe)
}

/// 실행 파일을 정해 한 차례를 진행한다(시험에서는 가짜 에이전트를 준다).
pub fn with_exe(hub: &Arc<Hub>, job: &Job, exe: PathBuf) -> Outcome {
    let folder = match work_folder(hub, job) {
        Ok(folder) => folder,
        Err(why) => return Outcome::Failed(why),
    };
    let launch = match prepare(hub, job, exe, &folder) {
        Ok(launch) => launch,
        Err(why) => return Outcome::Failed(why),
    };
    // 고칠 수 있는 봇끼리는 같은 폴더에서 동시에 일하지 않는다.
    let _held = if job.bot.permission == Permission::Read {
        None
    } else {
        match hub.take_folder(&job.room, &folder) {
            Some(held) => Some(held),
            None => return Outcome::Stopped,
        }
    };
    let mut heard = Heard::default();
    let ran = proc::run(launch, |p| hub.attach(&job.room, p), |p, line| listen(hub, job, &mut heard, p, line));
    if hub.stopping(&job.room) {
        return Outcome::Stopped;
    }
    match ran {
        Ok(stderr) => conclude(job, heard, &stderr),
        Err(why) => Outcome::Failed(why),
    }
}

fn work_folder(hub: &Hub, job: &Job) -> Result<PathBuf, String> {
    if job.bot.folder.is_empty() {
        return hub.store.empty_folder();
    }
    let folder = PathBuf::from(&job.bot.folder);
    // 여러 이름으로 부르는 같은 폴더를 하나로 본다. `\\?\` 머리는 에이전트가 읽지 못해 뗀다.
    let real = folder.canonicalize().map_err(|_| format!("작업 폴더를 찾지 못했어요: {}", job.bot.folder))?;
    if !real.is_dir() {
        return Err(format!("작업 폴더가 아니에요: {}", job.bot.folder));
    }
    let text = real.to_string_lossy();
    Ok(match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => folder,
    })
}

fn prepare(hub: &Hub, job: &Job, exe: PathBuf, folder: &Path) -> Result<Launch, String> {
    let bot = &job.bot;
    let (args, first, keep_input) = match bot.agent {
        BotAgent::Claude => {
            let file = hub.store.room_dir(&job.room)?.join(format!("rules-{}.txt", bot.id));
            crate::wf_store::atomic_write(&file, &job.rules).map_err(|_| "봇의 지침을 준비하지 못했어요".to_string())?;
            (agents::claude_args(bot, &job.session, &file), agents::claude_prompt(&job.prompt), true)
        }
        BotAgent::Codex => {
            let home = crate::codex_switch::windows_home().ok_or("Codex 설정 폴더를 찾지 못했어요")?;
            let servers = agents::codex_servers(&home, folder)?;
            (agents::codex_args(bot, &job.session, &job.rules, &servers), job.prompt.clone(), false)
        }
    };
    Ok(Launch { exe, args, folder: folder.to_path_buf(), first, keep_input })
}

/// 출력 한 줄을 처리한다. 참이면 답이 끝났다.
fn listen(hub: &Arc<Hub>, job: &Job, heard: &mut Heard, proc: &Proc, line: &str) -> bool {
    for event in agents::parse(job.bot.agent, line) {
        match event {
            Event::Session(id) if !id.is_empty() => heard.session = id,
            Event::Session(_) => {}
            Event::Working(note) => hub.note(&job.room, &note),
            Event::Text(text) if !text.trim().is_empty() => {
                heard.text = text;
                hub.note(&job.room, "");
            }
            Event::Text(_) => {}
            Event::Warning(text) => heard.warning = text,
            Event::Unknown(request) => drop(proc.send(&agents::claude_unsupported(&request))),
            Event::AskCancelled(request) => hub.cancel_ask(&job.room, &request),
            Event::Ask { request, tool, input, why } => {
                let code = agents::ask_code(&tool, &input);
                let refuse = if job.bot.permission == Permission::Read {
                    "이 봇은 읽기만 할 수 있어요"
                } else if code.chars().count() > agents::MAX_ASK {
                    "내용이 너무 길어 사용자에게 다 보여 줄 수 없어요. 나눠서 해 주세요"
                } else {
                    let title = agents::ask_title(&tool);
                    let text = if why.is_empty() { title.to_string() } else { format!("{title} 봇의 설명: “{}”", agents::short(&why, 200).replace(['“', '”'], "'")) };
                    hub.ask(job, request, input, Message { code, ..Message::new(Kind::Ask, text) });
                    continue;
                };
                let _ = proc.send(&agents::claude_deny(&request, refuse));
            }
            Event::Done(result) => {
                heard.done = Some(result);
                return true;
            }
        }
    }
    false
}

fn conclude(job: &Job, heard: Heard, stderr: &str) -> Outcome {
    let agent = job.bot.agent;
    let raw = match heard.done {
        Some(Ok(text)) => {
            return Outcome::Answer { text: text.unwrap_or(heard.text), session: heard.session };
        }
        Some(Err(why)) if !why.trim().is_empty() => why,
        _ if !stderr.is_empty() => stderr.to_string(),
        _ => heard.warning,
    };
    if !job.session.is_empty() && (agents::lost_session(&raw) || agents::lost_session(stderr)) {
        return Outcome::LostSession;
    }
    Outcome::Failed(agents::friendly(agent, &raw))
}

#[cfg(test)]
#[path = "turn_tests.rs"]
mod tests;
