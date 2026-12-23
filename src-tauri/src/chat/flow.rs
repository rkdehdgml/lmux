//! 대화방에 연결한 워크플로: 단계마다 담당 봇을 넣고, 진행과 사용자 확인을 방에 알린다.
//! 단계는 작업 화면의 터미널 세션이 진행한다. 여기서는 봇을 실행하지 않는다.

use super::super::types::*;
use super::{Change, Hub, Inner, room_mut};
use crate::workflow::{Node, Run, Workflow};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{MutexGuard, PoisonError};

/// 방에 마지막으로 알린 진행 상태(`Room::run_seen`에 JSON으로 적는다).
#[derive(Serialize, Deserialize, Default, PartialEq)]
struct Seen {
    round: u32,
    hold: bool,
    states: BTreeMap<String, String>,
}

/// 단계의 에이전트·모델·스킬을 담당 봇의 것으로 바꾼다. 화면의 `flow.ts` `withOwners`와 같다.
pub fn with_owners(wf: &Workflow, owners: &HashMap<String, String>, bots: &[Bot]) -> Result<Workflow, String> {
    let nodes = wf.nodes.iter().map(|n| own(n, owners, bots)).collect::<Result<_, _>>()?;
    Ok(Workflow { nodes, ..wf.clone() })
}

fn owner_of<'a>(node: &Node, owners: &HashMap<String, String>, bots: &'a [Bot]) -> Result<Option<&'a Bot>, String> {
    let Some(id) = owners.get(&node.id).filter(|id| node.agent != "user" && !id.is_empty()) else { return Ok(None) };
    let missing = || format!("\"{}\" 단계를 맡은 봇이 지워졌어요. 담당을 다시 골라 주세요", node.title);
    bots.iter().find(|b| &b.id == id).map(Some).ok_or_else(missing)
}

fn own(node: &Node, owners: &HashMap<String, String>, bots: &[Bot]) -> Result<Node, String> {
    let Some(bot) = owner_of(node, owners, bots)? else { return Ok(node.clone()) };
    let agent = if bot.agent == BotAgent::Claude { "claude" } else { "codex" };
    let kept = node.agent == agent;
    let mut skills = if kept { node.skills.clone() } else { vec![] };
    skills.extend(bot.skills.iter().filter(|s| !node.skills.contains(s) || !kept).cloned());
    Ok(Node {
        agent: agent.into(),
        model: bot.model.clone(),
        account: if kept && agent == "claude" { node.account.clone() } else { String::new() },
        readonly: agent == "codex" && (bot.permission == Permission::Read || (kept && node.readonly)),
        skills,
        ..node.clone()
    })
}

/// 담당 봇의 지침을 진행 기록의 단계 지시 뒤에 붙인다(세션이 `context`로 읽는다).
pub fn add_rules(run: &mut Run, owners: &HashMap<String, String>, bots: &[Bot]) -> Result<(), String> {
    for node in &mut run.workflow.nodes {
        let Some(bot) = owner_of(node, owners, bots)?.filter(|b| !b.rules.is_empty()) else { continue };
        let gap = if node.prompt.trim().is_empty() { "" } else { "\n" };
        node.prompt = format!("{}{gap}[담당 '{}'의 지침]\n{}", node.prompt.trim(), bot.name, bot.rules);
    }
    Ok(())
}

fn step(run: &Run, id: &str) -> String {
    let at = run.workflow.nodes.iter().position(|n| n.id == id);
    at.map_or_else(String::new, |i| format!("{}단계 '{}'", i + 1, run.workflow.nodes[i].title))
}

/// 지난번에 알린 뒤로 바뀐 것을 한 줄씩.
fn news(run: &Run, seen: &Seen, owner: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut lines = Vec::new();
    if run.round > seen.round && seen.round > 0 {
        lines.push(format!("앞 단계로 돌아가 {}회차를 시작했어요.", run.round));
    }
    let again = run.round != seen.round;
    for node in run.workflow.nodes.iter().filter(|n| n.agent != "user") {
        let now = run.node_state.get(&node.id).map(String::as_str);
        let before = seen.states.get(&node.id).map(String::as_str);
        if now == before && !(again && now == Some("run")) {
            continue;
        }
        match now {
            Some("done") => lines.push(format!("{} 완료", step(run, &node.id))),
            Some("run") => {
                let who = owner(&node.id).map(|n| format!(", 담당 {n}")).unwrap_or_default();
                lines.push(format!("{} 시작{who}", step(run, &node.id)));
            }
            _ => {}
        }
    }
    if run.hold && !seen.hold {
        lines.push("정한 회차를 다 써서 워크플로가 멈췄어요. 홈에서 확인해 주세요.".into());
    }
    if finished(run) && !seen.states.is_empty() {
        lines.push("워크플로가 모두 끝났어요.".into());
    }
    lines
}

fn finished(run: &Run) -> bool {
    run.workflow.nodes.iter().all(|n| run.node_state.get(&n.id).is_some_and(|s| s == "done"))
}

/// 지금 사용자가 확인할 수 있는 단계의 번호(1부터). 홈의 `workflowTurns`와 같은 조건이다.
fn confirmable(run: &Run) -> Vec<usize> {
    let done = |id: &str| run.node_state.get(id).is_some_and(|s| s == "done");
    let ready = |n: &Node| run.workflow.edges.iter().filter(|e| !e.is_loop && e.to == n.id).all(|e| done(&e.from));
    let nodes = run.workflow.nodes.iter().enumerate();
    if run.hold { vec![] } else { nodes.filter(|(_, n)| n.agent == "user" && !done(&n.id) && ready(n)).map(|(i, _)| i + 1).collect() }
}

/// 확인 카드가 가리키는 단계와 회차(`Message::code`).
fn card_code(run: &Run, no: usize) -> String {
    format!("{no}:{}:{}", run.round, run.started_at)
}

impl Hub {
    pub fn bots(&self) -> Result<Vec<Bot>, String> {
        Ok(self.open()?.bots.clone())
    }

    /// 방에서 시작한 진행을 방에 잇는다.
    pub fn link_run(&self, id: &str, read: impl FnOnce() -> Result<Run, String>) -> Result<(), String> {
        let _turn = self.flow_turn();
        let run = &read()?;
        let mut inner = self.open()?;
        self.expire(&mut inner, id, &[Kind::Confirm]);
        let mut rooms = inner.rooms.clone();
        let room = room_mut(&mut rooms, id)?;
        (room.run_key, room.run_seen) = (run.key.clone(), String::new());
        self.commit_rooms(&mut inner, rooms)?;
        let text = format!("이 대화로 '{}' 워크플로를 시작했어요. 단계는 작업 화면의 터미널에서 진행돼요.", run.workflow.name);
        self.say(&mut inner, id, Message::new(Kind::Note, text));
        self.report(&mut inner, id, run);
        Ok(())
    }

    /// 진행이 바뀔 때마다 부른다. 연결된 방에만 바뀐 것을 적는다.
    pub fn runs_changed(&self, read: impl FnOnce() -> Result<Vec<Run>, String>) -> Result<(), String> {
        if !self.owner {
            return Ok(());
        }
        let _turn = self.flow_turn();
        let runs = read()?;
        let mut inner = self.open()?;
        let linked: Vec<_> = inner.rooms.iter().filter(|r| !r.run_key.is_empty()).map(|r| (r.id.clone(), r.run_key.clone())).collect();
        for (id, key) in linked {
            match runs.iter().find(|r| r.key == key) {
                Some(run) => self.report(&mut inner, &id, run),
                None => self.unlink(&mut inner, &id),
            }
        }
        Ok(())
    }

    fn flow_turn(&self) -> MutexGuard<'_, ()> {
        self.flow_gate.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 진행 기록이 지워졌다. 남은 확인 카드는 더 누를 수 없다.
    fn unlink(&self, inner: &mut Inner, id: &str) {
        self.expire(inner, id, &[Kind::Confirm]);
        if let Ok(room) = room_mut(&mut inner.rooms, id) {
            (room.run_key, room.run_seen) = (String::new(), String::new());
        }
        self.save_rooms(inner);
        (self.sink)(Change::Lists);
    }

    fn report(&self, inner: &mut Inner, id: &str, run: &Run) {
        let Ok(room) = room_mut(&mut inner.rooms, id) else { return };
        let flow = room.flow.clone().unwrap_or_default();
        let seen: Seen = serde_json::from_str(&room.run_seen).unwrap_or_default();
        let now = Seen { round: run.round, hold: run.hold, states: run.node_state.clone() };
        if now != seen {
            room.run_seen = serde_json::to_string(&now).unwrap_or_default();
            self.save_rooms(inner);
            if flow.notify {
                let name = |node: &str| flow.owners.get(node).and_then(|b| inner.bots.iter().find(|x| &x.id == b)).map(|b| b.name.clone());
                let lines = news(run, &seen, name);
                if !lines.is_empty() {
                    self.say(inner, id, Message::new(Kind::Note, lines.join("\n")));
                }
            }
        }
        self.show_confirms(inner, id, run, flow.confirm);
    }

    /// 확인할 단계마다 카드를 하나씩 두고, 지나간 카드는 닫는다.
    fn show_confirms(&self, inner: &mut Inner, id: &str, run: &Run, wanted: bool) {
        let open: Vec<usize> = if wanted { confirmable(run) } else { vec![] };
        let codes: Vec<String> = open.iter().map(|no| card_code(run, *no)).collect();
        let shown: Vec<(u64, String)> = inner.messages.get(id).into_iter().flatten().filter(|m| m.kind == Kind::Confirm && m.state == WAITING).map(|m| (m.seq, m.code.clone())).collect();
        for (seq, code) in shown.iter().filter(|(_, code)| !codes.contains(code)) {
            let no = code.split(':').next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
            let node = no.checked_sub(1).and_then(|i| run.workflow.nodes.get(i));
            let same = card_code(run, no) == *code;
            let done = same && node.is_some_and(|n| run.node_state.get(&n.id).is_some_and(|s| s == "done"));
            self.set_state(inner, id, *seq, if done { "done" } else { EXPIRED });
        }
        for (no, code) in open.iter().zip(codes).filter(|(_, code)| !shown.iter().any(|(_, c)| c == code)) {
            let node = &run.workflow.nodes[no - 1];
            let text = format!("{} 차례예요. 앞 단계의 결과를 터미널에서 살펴본 뒤 마쳐 주세요.", step(run, &node.id));
            self.say(inner, id, Message { code, ..Message::new(Kind::Confirm, text).waiting() });
        }
    }

    /// 확인 카드가 가리키는 (진행 키, 단계 번호, 회차, 시작 시각).
    pub fn confirm_target(&self, id: &str, seq: u64) -> Result<(String, usize, u32, u64), String> {
        const GONE: &str = "이미 지나간 확인이에요";
        let inner = self.open()?;
        let key = inner.rooms.iter().find(|r| r.id == id).ok_or("대화방이 없어요")?.run_key.clone();
        let card = inner.messages.get(id).into_iter().flatten().find(|m| m.seq == seq && m.kind == Kind::Confirm && m.state == WAITING).ok_or(GONE)?;
        let parts: Vec<u64> = card.code.split(':').filter_map(|p| p.parse().ok()).collect();
        match parts[..] {
            [no, round, started] if !key.is_empty() => Ok((key, no as usize, round as u32, started)),
            _ => Err(GONE.into()),
        }
    }
}

#[cfg(test)]
#[path = "flow_tests.rs"]
mod tests;
