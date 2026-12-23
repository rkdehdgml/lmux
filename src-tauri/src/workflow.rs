//! 워크플로 데이터와 순수 규칙(검증·상태 전이·시작 지시문). 파일·앱 접근은 `wf_store.rs`가 맡는다.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

mod hold;
pub use hold::{Released, release_hold};

pub const MAX_NODES: usize = 30;
pub const MAX_NAME: usize = 60;
pub const MAX_TITLE: usize = 40;
pub const MAX_PROMPT_CHARS: usize = 2000;
/// 시작 지시문 길이 상한(`workspace::MAX_PROMPT`와 같다).
pub const MAX_BRIEF: usize = 4000;
pub const MAX_SESSIONS: usize = 8;

/// 최대 회차에 걸려 멈춘 동안 사용자 확인을 적으려 할 때의 거절 문구.
const HELD: &str = "최대 회차에 걸려 멈춘 상태예요. 사용자가 Lmux 홈에서 한 번 더 반복할지 넘어갈지 골라야 해요";

/// 이전 버전에서 시작한 Run(세션 수가 지금 매핑과 다름)에 대한 거절 문구.
pub const OLD_RUN: &str = "이전 버전에서 시작한 워크플로예요. 새로 시작하세요";

fn three() -> u32 {
    3
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: String,
    #[serde(default)]
    pub title: String,
    /// `claude` | `codex` | `user`
    pub agent: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub account: String,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub readonly: bool,
    #[serde(default)]
    pub prompt: String,
    /// 지침서(.md) 파일 경로. 비면 없음.
    #[serde(default)]
    pub guide: String,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    #[serde(default, rename = "loop")]
    pub is_loop: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Workflow {
    pub id: String,
    pub name: String,
    /// `WSL` | `Windows`
    pub env: String,
    #[serde(default = "three")]
    pub max_rounds: u32,
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    /// 공유받아 가져온 워크플로면 true(목록에 "외부"로 작게 표시). 실행에는 영향이 없다.
    #[serde(default)]
    pub imported: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    /// `g:<묶음 id>` 또는 `s:<세션 id>`
    pub key: String,
    pub workflow_id: String,
    /// 시작 때의 복사본(이후 워크플로를 고쳐도 진행 중인 Run은 그대로).
    pub workflow: Workflow,
    pub project_id: String,
    /// 노드 id → `run` | `ask` | `done`. 시작하지 않은 노드는 없다.
    pub node_state: BTreeMap<String, String>,
    pub round: u32,
    pub hold: bool,
    /// 멈출 때 되돌아가려던 단계(노드 id). 멈춘 동안에만 있다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold_step: Option<String>,
    pub last_report_at: u64,
    pub started_at: u64,
    pub lessons_on: bool,
    pub sessions: Vec<String>,
}

// ---------- 그래프 보조 ----------

fn idx(wf: &Workflow, id: &str) -> Option<usize> {
    wf.nodes.iter().position(|n| n.id == id)
}

fn is_user(n: &Node) -> bool {
    n.agent == "user"
}

/// loop=false 간선만 따라 `from`에서 `to`로 갈 수 있는가(같은 노드면 true).
fn forward_reaches(wf: &Workflow, from: &str, to: &str) -> bool {
    let mut seen = HashSet::new();
    let mut stack = vec![from.to_string()];
    while let Some(x) = stack.pop() {
        if x == to {
            return true;
        }
        if !seen.insert(x.clone()) {
            continue;
        }
        stack.extend(wf.edges.iter().filter(|e| !e.is_loop && e.from == x).map(|e| e.to.clone()));
    }
    false
}

/// 노드와 그 forward 후손의 id.
fn descendants(wf: &Workflow, id: &str) -> HashSet<String> {
    let mut seen = HashSet::new();
    let mut stack = vec![id.to_string()];
    while let Some(x) = stack.pop() {
        if seen.insert(x.clone()) {
            stack.extend(wf.edges.iter().filter(|e| !e.is_loop && e.from == x).map(|e| e.to.clone()));
        }
    }
    seen
}

/// forward 선행 노드 id.
fn fwd_preds<'a>(wf: &'a Workflow, id: &'a str) -> impl Iterator<Item = &'a str> {
    wf.edges.iter().filter(move |e| !e.is_loop && e.to == id).map(|e| e.from.as_str())
}

/// 세션 = 사용자 확인이 아닌 노드 하나당 하나(노드 배열 순서). 세션 번호(0부터) = 사용자 노드를 뺀 순번. TS `combos`와 같다.
pub fn combos(wf: &Workflow) -> Vec<(String, String, String)> {
    agent_nodes(wf).into_iter().map(node_combo).collect()
}

/// 세션을 맡는 노드들(사용자 확인 제외, 배열 순서). `agent_nodes(wf)[k]`가 세션 `k`의 노드.
pub fn agent_nodes(wf: &Workflow) -> Vec<&Node> {
    wf.nodes.iter().filter(|n| !is_user(n)).collect()
}

/// 노드가 맡은 세션 번호(0부터). 사용자 노드는 None.
fn session_of(wf: &Workflow, n: &Node) -> Option<usize> {
    if is_user(n) { None } else { wf.nodes.iter().filter(|m| !is_user(m)).position(|m| m.id == n.id) }
}

/// 저장된 Run의 세션 수가 지금 매핑과 같은지(옛 조합 기준 Run이면 다르다).
fn run_matches(run: &Run) -> bool {
    run.sessions.len() == agent_nodes(&run.workflow).len()
}

/// Codex는 계정 지정을 지원하지 않는다(저장 검증이 막는다). 옛 값이 남아 있어도 조합에서는 무시한다.
fn node_combo(n: &Node) -> (String, String, String) {
    let account = if n.agent == "codex" { String::new() } else { n.account.trim().to_string() };
    (n.agent.clone(), n.model.trim().to_string(), account)
}


fn has_control(s: &str) -> bool {
    s.chars().any(char::is_control)
}

/// 저장 전 최종 검증. 실패하면 사용자에게 보일 이유.
/// 스킬 이름은 지시문에 들어가므로 `[A-Za-z0-9._:-]{1,80}`만 통과(숨김 `.` 시작 제외).
pub fn valid_skill_name(n: &str) -> bool {
    !n.starts_with('.') && (1..=80).contains(&n.chars().count()) && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'))
}

/// 지침서 경로: 비었거나, 절대 경로(`X:\`·`X:/` 또는 `/`)이고 `.md`(대소문자 무시)로 끝나며 260자 이하.
/// 첫 지시문에 그대로 들어가므로 허용 문자(영문·숫자·한글·공백·`._-:/\()~`)만 통과하고,
/// 드라이브 문자 뒤 외의 `:`·`..` 경로 요소·UNC(`\\`)·`//` 시작·한글 채움 문자(U+3164)는 거절한다. TS `GUIDE_OK`와 같은 규칙.
pub fn valid_guide(g: &str) -> bool {
    g.is_empty()
        || (g.chars().count() <= 260
            && g.to_ascii_lowercase().ends_with(".md")
            && g.chars().all(|c| c.is_ascii_alphanumeric() || ('\u{AC00}'..='\u{D7A3}').contains(&c) || ('\u{3131}'..='\u{318E}').contains(&c) && c != '\u{3164}' || " ._-:/\\()~".contains(c))
            && (g.starts_with('/') || matches!(g.as_bytes(), [d, b':', b'\\' | b'/', ..] if d.is_ascii_alphabetic()))
            && g.matches(':').count() == usize::from(!g.starts_with('/'))
            && !matches!(g.as_bytes(), [b'/' | b'\\', b'/' | b'\\', ..])
            && !(g.starts_with('/') && g.contains('\\'))
            && !g.split(['/', '\\']).any(|p| p == ".."))
}

pub fn validate(wf: &Workflow) -> Result<(), String> {
    if wf.id.trim().is_empty() || has_control(&wf.id) || wf.id.chars().count() > 80 {
        return Err("워크플로 id가 올바르지 않아요".into());
    }
    if wf.name.trim().is_empty() {
        return Err("워크플로 이름을 입력해 주세요".into());
    }
    if wf.name.chars().count() > MAX_NAME || has_control(&wf.name) {
        return Err(format!("워크플로 이름은 {MAX_NAME}자까지예요"));
    }
    if wf.env != "WSL" && wf.env != "Windows" {
        return Err("실행 환경은 WSL 또는 Windows예요".into());
    }
    if !(1..=10).contains(&wf.max_rounds) {
        return Err("최대 반복 횟수는 1~10이에요".into());
    }
    if wf.nodes.is_empty() || wf.nodes.len() > MAX_NODES {
        return Err(format!("노드는 1~{MAX_NODES}개예요"));
    }
    let mut ids = HashSet::new();
    for (i, n) in wf.nodes.iter().enumerate() {
        if n.id.trim().is_empty() || has_control(&n.id) || n.id.chars().count() > 80 {
            return Err("노드 id가 올바르지 않아요".into());
        }
        if !ids.insert(n.id.as_str()) {
            return Err("노드 id가 겹쳐요".into());
        }
        if n.title.chars().count() > MAX_TITLE || has_control(&n.title) {
            return Err(format!("노드 이름은 {MAX_TITLE}자까지예요"));
        }
        if n.prompt.chars().count() > MAX_PROMPT_CHARS {
            return Err(format!("노드 지시문은 {MAX_PROMPT_CHARS}자까지예요"));
        }
        if !valid_guide(&n.guide) {
            return Err(format!("노드 {}: 지침서는 .md 파일의 절대 경로(D:\\… 또는 /…)만 가능해요(영문·숫자·한글·공백·._-/\\()~, 260자까지)", i + 1));
        }
        if !matches!(n.agent.as_str(), "claude" | "codex" | "user") {
            return Err("담당은 claude·codex·user 중 하나예요".into());
        }
        if is_user(n) {
            if !n.model.is_empty() || !n.account.is_empty() || !n.skills.is_empty() || n.readonly || !n.guide.is_empty() {
                return Err("사용자 노드에는 모델·계정·스킬·읽기 전용·지침서를 지정할 수 없어요".into());
            }
        } else {
            crate::agent::check_model(&n.model)?;
            if n.account.chars().count() > 254 || has_control(&n.account) {
                return Err("계정 값이 올바르지 않아요".into());
            }
            if n.skills.len() > 30 {
                return Err(format!("노드 {}: 스킬은 30개까지예요", i + 1));
            }
            if let Some(bad) = n.skills.iter().find(|s| !valid_skill_name(s)) {
                return Err(format!("노드 {}: 스킬 이름이 올바르지 않아요(영문·숫자·. _ : - 만, 80자까지, 맨 앞 . 불가): {}", i + 1, bad.chars().take(40).collect::<String>()));
            }
        }
        if n.agent == "codex" && !n.account.trim().is_empty() {
            return Err("Codex 노드에는 계정을 지정할 수 없어요(Claude 노드에만 지정해 주세요)".into());
        }
        if n.readonly && n.agent != "codex" {
            return Err("읽기 전용은 Codex 노드에만 지정할 수 있어요(Claude에는 적용할 수 없어요)".into());
        }
    }
    let mut pairs = HashSet::new();
    for e in &wf.edges {
        if !ids.contains(e.from.as_str()) || !ids.contains(e.to.as_str()) {
            return Err("없는 노드를 잇는 연결이 있어요".into());
        }
        if e.from == e.to {
            return Err("노드를 자기 자신에게 연결할 수 없어요".into());
        }
        if !pairs.insert((e.from.as_str(), e.to.as_str())) {
            return Err("같은 연결이 겹쳐요".into());
        }
    }
    // loop=false 간선만으로 순환이 없어야 한다(Kahn).
    let mut indeg: HashMap<&str, usize> = wf.nodes.iter().map(|n| (n.id.as_str(), 0)).collect();
    for e in wf.edges.iter().filter(|e| !e.is_loop) {
        *indeg.entry(e.to.as_str()).or_default() += 1;
    }
    let mut queue: Vec<&str> = indeg.iter().filter(|(_, d)| **d == 0).map(|(k, _)| *k).collect();
    let mut visited = 0;
    while let Some(x) = queue.pop() {
        visited += 1;
        for e in wf.edges.iter().filter(|e| !e.is_loop && e.from == x) {
            let d = indeg.get_mut(e.to.as_str()).expect("노드 있음");
            *d -= 1;
            if *d == 0 {
                queue.push(e.to.as_str());
            }
        }
    }
    if visited != wf.nodes.len() {
        return Err("연결이 순환해요(되돌림 연결만 뒤에서 앞으로 갈 수 있어요)".into());
    }
    for e in wf.edges.iter().filter(|e| e.is_loop) {
        if !forward_reaches(wf, &e.to, &e.from) {
            return Err("되돌림 연결은 뒤의 노드에서 앞의 노드로만 이을 수 있어요".into());
        }
    }
    Ok(())
}

// ---------- Run ----------

/// 시작 노드(forward 선행이 없는 노드)의 초기 상태.
pub fn start_states(wf: &Workflow) -> BTreeMap<String, String> {
    wf.nodes
        .iter()
        .filter(|n| fwd_preds(wf, &n.id).next().is_none())
        .map(|n| (n.id.clone(), if is_user(n) { "ask" } else { "run" }.to_string()))
        .collect()
}

/// 새 Run. 세션 조합 수와 `sessions` 개수가 맞는지도 확인한다.
pub fn new_run(
    key: &str,
    wf: &Workflow,
    project_id: &str,
    sessions: Vec<String>,
    lessons_on: bool,
    now: u64,
) -> Result<Run, String> {
    validate(wf)?;
    if !(key.starts_with("g:") || key.starts_with("s:")) || key.len() <= 2 || has_control(key) {
        return Err("묶음 또는 세션 키가 올바르지 않아요".into());
    }
    let n = combos(wf).len();
    if n == 0 {
        return Err("에이전트 노드가 하나도 없어서 시작할 수 없어요".into());
    }
    if n > MAX_SESSIONS {
        return Err(format!("에이전트 단계가 {n}개예요. {MAX_SESSIONS}개까지만 시작할 수 있어요"));
    }
    if sessions.len() != n {
        return Err(format!("에이전트 단계 {n}개에 세션 {}개가 넘어왔어요", sessions.len()));
    }
    Ok(Run {
        key: key.to_string(),
        workflow_id: wf.id.clone(),
        workflow: wf.clone(),
        project_id: project_id.to_string(),
        node_state: start_states(wf),
        round: 1,
        hold: false,
        hold_step: None,
        last_report_at: now,
        started_at: now,
        lessons_on,
        sessions,
    })
}

/// 시작 검증에 쓰는 세션 기록의 일부.
#[derive(Clone, Debug)]
pub struct SessionFacts {
    pub id: String,
    pub project_id: String,
    /// `claude` | `codex` | …
    pub agent: String,
    pub model: String,
    pub account: String,
    pub readonly: bool,
}

/// 시작 전 최종 검증: 키 종류(조합 1개=`s:`, 2개 이상=`g:`), 세션 중복·구성원 집합, 프로젝트,
/// 세션의 실제 에이전트·모델·계정·읽기 전용이 조합 순서대로 맞는지. `group_members`는 `g:` 키일 때 그 묶음의 구성원.
pub fn check_start(
    key: &str,
    wf: &Workflow,
    project_id: &str,
    sessions: &[String],
    facts: &[SessionFacts],
    group_members: Option<&[String]>,
) -> Result<(), String> {
    let list = combos(wf);
    let single = list.len() == 1;
    if single != key.starts_with("s:") {
        return Err("세션 조합 수와 묶음·세션 키 종류가 맞지 않아요".into());
    }
    let uniq: HashSet<&String> = sessions.iter().collect();
    if uniq.len() != sessions.len() {
        return Err("같은 세션이 두 번 들어 있어요".into());
    }
    if single {
        if sessions.first().map(|s| format!("s:{s}")).as_deref() != Some(key) {
            return Err("키의 세션과 넘어온 세션이 달라요".into());
        }
    } else {
        let members = group_members.ok_or("묶음을 찾을 수 없어요")?;
        // 단계마다 한 칸(MAX_SESSIONS = MAX_GROUP).
        let slots: HashSet<&String> = sessions.iter().take(crate::store::MAX_GROUP).collect();
        if members.iter().collect::<HashSet<_>>() != slots {
            return Err("묶음의 세션 구성과 넘어온 세션이 달라요".into());
        }
    }
    for (i, id) in sessions.iter().enumerate() {
        let f = facts.iter().find(|f| &f.id == id).ok_or_else(|| format!("세션 {id}이(가) 없어요"))?;
        if f.project_id != project_id {
            return Err(format!("세션 {id}은(는) 다른 프로젝트의 세션이에요"));
        }
        let Some((agent, model, account)) = list.get(i) else { return Err("세션 조합 수가 맞지 않아요".into()) };
        let readonly = agent_nodes(wf)[i].readonly;
        let account_ok = agent == "codex" || f.account.trim().eq_ignore_ascii_case(account);
        if &f.agent != agent || f.model.trim() != model || !account_ok || (agent == "codex" && f.readonly != readonly) {
            return Err(format!("세션 {id}의 에이전트·모델·계정·읽기 전용 설정이 {}번째 조합과 달라요", i + 1));
        }
    }
    Ok(())
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StepOutcome {
    pub no: usize,
    pub title: String,
    pub done: bool,
    /// 최대 회차에 걸려 거절됐다(상태는 바뀌지 않고 `hold`만 켜진다).
    pub rejected: bool,
    /// 되돌림으로 이 노드와 후손의 상태를 지우고 회차를 올렸다.
    pub rewound: bool,
    /// forward 선행 중 아직 done이 아닌 노드 번호.
    pub missing: Vec<usize>,
    pub complete: bool,
    pub round: u32,
    pub max_rounds: u32,
    pub hold: bool,
}

impl StepOutcome {
    /// 사용자에게 보일 한국어 안내(시안 문구 기준). 노트·지시문 본문은 넣지 않는다.
    pub fn message(&self) -> String {
        if self.rejected {
            return format!(
                "⚠ {}회차까지 반복했어요(최대 {}회). 더 돌리지 않고 사용자 확인을 기다려요",
                self.round, self.max_rounds
            );
        }
        let mut out = String::new();
        if self.rewound {
            out.push_str(&format!("↩ 되돌림 — {}회차 시작\n", self.round));
        }
        out.push_str(&format!("단계 {} {} {} 기록", self.no, self.title, if self.done { "완료" } else { "시작" }));
        if !self.missing.is_empty() {
            let list: Vec<String> = self.missing.iter().map(usize::to_string).collect();
            out.push_str(&format!(
                "\n⚠ 먼저 끝나야 할 단계 {}이(가) 아직이에요 — 순서 불일치로 표시했어요(멈추게 하지는 않아요)",
                list.join(", ")
            ));
        }
        if self.complete {
            out.push_str("\n워크플로 완료");
        }
        out
    }
}

/// 상태 전이(시안 `step`과 같다). `no`는 1부터. 거절(`rejected`)이면 `hold`만 바꾸고 `last_report_at`은 그대로다.
pub fn apply_step(run: &mut Run, no: usize, done: bool, now: u64) -> Result<StepOutcome, String> {
    if !run_matches(run) {
        return Err(OLD_RUN.into());
    }
    let total = run.workflow.nodes.len();
    if !(1..=total).contains(&no) {
        return Err(format!("단계 번호가 범위 밖이에요 (1~{total})"));
    }
    let node = run.workflow.nodes[no - 1].clone();
    let max_rounds = run.workflow.max_rounds;
    let mut outcome = StepOutcome {
        no,
        title: node.title.clone(),
        done,
        rejected: false,
        rewound: false,
        missing: Vec::new(),
        complete: false,
        round: run.round,
        max_rounds,
        hold: run.hold,
    };
    // 멈춘 진행은 사람이 홈에서 푼다. 에이전트가 사용자 확인을 대신 적어 풀지 못하게 한다.
    if run.hold && done && is_user(&node) {
        return Err(HELD.into());
    }
    let was_done = run.node_state.get(&node.id).is_some_and(|s| s == "done");
    let loop_in = run.workflow.edges.iter().any(|e| e.is_loop && e.to == node.id);
    if !done && was_done && loop_in {
        if run.round >= max_rounds {
            run.hold = true;
            run.hold_step = Some(node.id.clone());
            outcome.rejected = true;
            outcome.hold = true;
            return Ok(outcome);
        }
        for id in descendants(&run.workflow, &node.id) {
            run.node_state.remove(&id);
        }
        run.round += 1;
        outcome.rewound = true;
    }
    let state = if done {
        "done"
    } else if is_user(&node) {
        "ask"
    } else {
        "run"
    };
    run.node_state.insert(node.id.clone(), state.to_string());
    run.last_report_at = now;
    outcome.missing = fwd_preds(&run.workflow, &node.id)
        .filter(|p| run.node_state.get(*p).is_none_or(|s| s != "done"))
        .filter_map(|p| idx(&run.workflow, p).map(|i| i + 1))
        .collect();
    outcome.missing.sort_unstable();
    outcome.complete = run.workflow.nodes.iter().all(|n| run.node_state.get(&n.id).is_some_and(|s| s == "done"));
    outcome.round = run.round;
    outcome.hold = run.hold;
    Ok(outcome)
}

// ---------- 지시문 ----------

fn agent_label(n: &Node) -> String {
    match n.agent.as_str() {
        "user" => "사용자 확인".to_string(),
        a => {
            let mut s = a.to_string();
            if !n.model.is_empty() {
                s.push_str(&format!("({})", n.model));
            }
            if n.readonly {
                s.push_str(" 읽기 전용");
            }
            s
        }
    }
}

/// 시작 지시문(한국어). `rules`는 승인된 실수 규칙 한 줄씩(lessonsOn일 때만 넘긴다).
/// `MAX_BRIEF`를 넘으면 규칙을 뒤에서부터 덜어낸다.
pub fn brief(wf: &Workflow, rules: &[String]) -> String {
    let mut head = format!("[워크플로 · {}] 실행 환경 {}. 아래 단계를 순서대로 진행하세요.\n", wf.name, wf.env);
    for (i, n) in wf.nodes.iter().enumerate() {
        let pre: Vec<String> = fwd_preds(wf, &n.id).filter_map(|p| idx(wf, p).map(|j| (j + 1).to_string())).collect();
        let pre = if pre.is_empty() { "없음".to_string() } else { pre.join(",") };
        let title = if n.title.is_empty() { "(이름 없음)" } else { n.title.as_str() };
        head.push_str(&format!("{}. {} — 담당 {} — 선행 {}\n", i + 1, title, agent_label(n), pre));
    }
    head.push_str("단계를 시작할 때 `lmuxctl step <번호>`, 끝내면 `lmuxctl step <번호> done`을 실행해 진행을 알리세요. 선행 단계가 끝나기 전에 시작해도 막히지는 않지만 순서 불일치로 표시돼요.\n");
    for e in wf.edges.iter().filter(|e| e.is_loop) {
        if let (Some(a), Some(b)) = (idx(wf, &e.from), idx(wf, &e.to)) {
            head.push_str(&format!(
                "되돌림: {}번에서 문제가 나오면 {}번부터 다시 `lmuxctl step {}`로 시작하세요(최대 {}회차).\n",
                a + 1,
                b + 1,
                b + 1,
                wf.max_rounds
            ));
        }
    }
    let mut out = head;
    if out.chars().count() > MAX_BRIEF {
        out = out.chars().take(MAX_BRIEF - 1).collect::<String>() + "…";
        return out;
    }
    if !rules.is_empty() {
        let title = "이 프로젝트에서 지킬 실수 규칙(승인된 것만):\n";
        let mut body = String::new();
        for (i, r) in rules.iter().enumerate() {
            let line = format!("{}. {}\n", i + 1, r);
            if out.chars().count() + title.chars().count() + body.chars().count() + line.chars().count() > MAX_BRIEF {
                break;
            }
            body.push_str(&line);
        }
        if !body.is_empty() {
            out.push_str(title);
            out.push_str(&body);
        }
    }
    out.trim_end().to_string()
}

/// `lmuxctl guide` 본문: 정적 사용법 + (Run이 있으면) 현재 진행 요약.
pub fn guide_text(run: Option<&Run>) -> String {
    let mut out = String::from(
        "Lmux 에이전트 안내\n· 다른 에이전트에게 맡길 때: lmuxctl handoff <codex|claude> -\n· 워크플로가 있으면 단계를 시작할 때 lmuxctl step <번호>, 끝내면 lmuxctl step <번호> done\n· 시작 전에 이 프로젝트의 실수 기록 확인: lmuxctl lessons\n· 승인 대기 중인 대상에는 보내지 않습니다. 직접 승인하지 마세요.",
    );
    let Some(run) = run else {
        out.push_str("\n\n(이 세션에는 워크플로가 없어요)");
        return out;
    };
    out.push_str("\n· 이 세션은 워크플로 구성원이에요. 넘길 때는 종류 이름 대신 `lmuxctl context`가 알려 준 세션 id를 쓰세요: lmuxctl handoff <세션 id> -");
    let wf = &run.workflow;
    let done = wf.nodes.iter().filter(|n| run.node_state.get(&n.id).is_some_and(|s| s == "done")).count();
    out.push_str(&format!("\n\n워크플로: {} · {}회차/최대 {} · 완료 {}/{}", wf.name, run.round, wf.max_rounds, done, wf.nodes.len()));
    if run.hold {
        out.push_str(" · 사용자 확인 대기");
    }
    for (i, n) in wf.nodes.iter().enumerate() {
        let st = match run.node_state.get(&n.id).map(String::as_str) {
            Some("done") => "완료",
            Some("run") => "진행 중",
            Some("ask") => "확인 대기",
            _ => "대기",
        };
        let title = if n.title.is_empty() { "(이름 없음)" } else { n.title.as_str() };
        out.push_str(&format!("\n{}. {} [{}] {}", i + 1, title, agent_label(n), st));
    }
    out
}

/// 화면이 본 회차와 현재 회차가 다를 때(되돌림 뒤) 오래된 화면의 요청을 거절하는 문구.
pub const STALE_VIEW: &str = "화면이 바뀌었어요. 다시 확인하세요";

/// 세션이 속할 수 있는 Run 키 후보(우선순위순): 묶음 Run 먼저, 그다음 세션 단독 Run. 구성원이 아닌 세션의 판정(403)용 대체 경로다.
pub fn run_keys(group: Option<&str>, session_id: &str) -> Vec<String> {
    group.iter().map(|g| format!("g:{g}")).chain(std::iter::once(format!("s:{session_id}"))).collect()
}

/// 세션이 속한 Run의 위치. `lmuxctl`(context·step·handoff·lessons)과 홈 전송(`wf_send`)이 모두 이 함수 하나로 Run을 정한다.
/// 1) Run의 `sessions`에 세션 id가 있는 Run. 사용자가 묶음에서 뺀 세션도 이 경로로 찾는다.
///    한 세션이 여러 Run에 있으면 가장 최근에 시작한 Run(같으면 목록에서 뒤쪽)을 쓴다.
/// 2) 구성원 Run이 없으면 키 후보(`run_keys`)로 찾는다. 이때 찾은 Run은 구성원이 아니므로 호출 쪽이 거절한다.
pub fn run_index(runs: &[Run], group: Option<&str>, session_id: &str) -> Option<usize> {
    let member = runs.iter().enumerate().filter(|(_, r)| r.sessions.iter().any(|s| s == session_id)).max_by_key(|(i, r)| (r.started_at, *i));
    member.map(|(i, _)| i).or_else(|| run_keys(group, session_id).iter().find_map(|k| runs.iter().position(|r| &r.key == k)))
}

/// 세션이 실제로 해석하는 Run 키(`run_index`와 같다).
pub fn effective_run_key(runs: &[Run], group: Option<&str>, session_id: &str) -> Option<String> {
    run_index(runs, group, session_id).map(|i| runs[i].key.clone())
}

/// 홈의 "확인 후 다음으로": 사용자 확인 단계만 완료로 기록한다(에이전트 단계는 에이전트가 `step`으로 알린다).
/// 지금 확인할 수 있는 단계(멈춤 아님·아직 done 아님·forward 선행이 모두 done)만 받는다.
pub fn confirm_step(run: &mut Run, no: usize, round: u32, now: u64) -> Result<String, String> {
    if round != run.round {
        return Err(STALE_VIEW.into());
    }
    if !run_matches(run) {
        return Err(OLD_RUN.into());
    }
    let node = no.checked_sub(1).and_then(|i| run.workflow.nodes.get(i)).ok_or("단계 번호가 범위 밖이에요")?;
    if !is_user(node) {
        return Err("사용자 확인 단계만 여기서 완료할 수 있어요".into());
    }
    if run.hold {
        return Err(HELD.into());
    }
    if run.node_state.get(&node.id).is_some_and(|s| s == "done") {
        return Err("이미 확인이 끝난 단계예요".into());
    }
    let missing = missing_preds(run, &node.id);
    if !missing.is_empty() {
        return Err(format!("먼저 끝나야 할 단계 {}이(가) 아직이에요", join_nos(&missing)));
    }
    apply_step(run, no, true, now).map(|o| o.message())
}

fn join_nos(v: &[usize]) -> String {
    v.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")
}

/// forward 선행 중 아직 done이 아닌 단계 번호(1부터, 오름차순).
fn missing_preds(run: &Run, id: &str) -> Vec<usize> {
    let mut v: Vec<usize> = fwd_preds(&run.workflow, id)
        .filter(|p| run.node_state.get(*p).is_none_or(|s| s != "done"))
        .filter_map(|p| idx(&run.workflow, p).map(|i| i + 1))
        .collect();
    v.sort_unstable();
    v
}

/// 홈 진행 카드의 "지금 단계"(프런트 `nextStep`과 같은 기준). 멈춤이거나 모두 끝났으면 None.
#[derive(Debug, PartialEq)]
pub struct NextStep {
    pub no: usize,
    /// 담당 세션 조합 번호(0부터). 사용자 확인이면 None.
    pub combo: Option<usize>,
    /// 앞 단계를 맡은 세션 번호들(1부터).
    pub prev: Vec<usize>,
    /// forward 선행 중 아직 done이 아닌 단계 번호.
    pub missing: Vec<usize>,
    pub has_pred: bool,
}

pub fn next_step(run: &Run) -> Option<NextStep> {
    if run.hold {
        return None;
    }
    (0..run.workflow.nodes.len()).find_map(|i| open_step(run, i))
}

/// `i`번째(0부터) 단계가 지금 할 수 있는 단계인지: 끝나지 않았고, 이미 시작했거나 선행이 모두 끝났다.
fn open_step(run: &Run, i: usize) -> Option<NextStep> {
    let wf = &run.workflow;
    let n = wf.nodes.get(i)?;
    let st = run.node_state.get(&n.id).map(String::as_str);
    let missing = missing_preds(run, &n.id);
    if st == Some("done") || (st.is_none() && !missing.is_empty()) {
        return None;
    }
    let mut prev: Vec<usize> = fwd_preds(wf, &n.id)
        .filter_map(|p| idx(wf, p))
        .filter_map(|j| session_of(wf, &wf.nodes[j]))
        .map(|c| c + 1)
        .collect();
    prev.sort_unstable();
    prev.dedup();
    Some(NextStep { no: i + 1, combo: session_of(wf, n), prev, missing, has_pred: fwd_preds(wf, &n.id).next().is_some() })
}

/// cmd용: Codex 시작 인수로 넘어가는 규칙문은 cmd 이스케이프에서 `%`가 전각으로 바뀌므로 `%`를 쓰지 않고 문장으로 안내한다(TS `CMD_CLI`와 같다).
pub const CMD_CLI: &str = "<LMUX_CLI 경로>";

/// 에이전트가 `lmuxctl`을 부르는 형태(세션 셸에 맞춘다). 환경 변수 `LMUX_CLI`에 경로가 있다.
pub fn cli_call(env: &str, shell: &str) -> &'static str {
    if env == "WSL" || shell.starts_with("wsl:") || shell == "gitbash" {
        "\"$LMUX_CLI\""
    } else if shell == "cmd" {
        CMD_CLI
    } else {
        "& $env:LMUX_CLI"
    }
}

/// 홈 "다음 단계 보내기"로 세션에 보낼 한 줄. 워크플로·노드 이름 같은 외부 텍스트는 넣지 않는다.
pub fn next_step_text(ns: &NextStep, cli: &str, multi: bool) -> String {
    let prev = if multi && !ns.prev.is_empty() {
        format!(" 앞 단계: 세션 {}", ns.prev.iter().map(|p| format!("[{p}]")).collect::<Vec<_>>().join(", "))
    } else {
        String::new()
    };
    format!("{}단계를 시작하세요. `{cli} context`로 지시를 확인하세요.{prev}", ns.no)
}

/// 홈 "다음 단계 보내기" 대상 확인: 화면이 본 단계(`no`)가 지금도 다음 단계이고 선행이 모두 끝났는지 보고,
/// (담당 세션 id, 보낼 본문)을 돌려준다. `live`는 Run의 `sessions` 중 지금 남아 있는 세션 id(묶음 밖 구성원 포함). `shell_of`는 세션 셸.
pub fn plan_send(run: &Run, no: usize, round: u32, live: &[String], shell_of: impl Fn(&str) -> Option<String>) -> Result<(String, String), String> {
    if round != run.round {
        return Err(STALE_VIEW.into());
    }
    if !run_matches(run) {
        return Err(OLD_RUN.into());
    }
    let first = next_step(run).ok_or("지금 보낼 단계가 없어요. 화면을 새로 고쳐 주세요")?;
    // 갈라진 가지가 함께 열려 있으면 앞 번호가 아니어도 보낼 수 있다(되돌아간 단계가 뒤 번호일 때).
    let ns = no.checked_sub(1).and_then(|i| open_step(run, i)).ok_or_else(|| format!("진행 상태가 바뀌었어요(지금은 {}단계). 화면을 새로 고쳐 주세요", first.no))?;
    let k = ns.combo.ok_or("사용자 확인 단계는 보낼 수 없어요")?;
    if !ns.missing.is_empty() {
        return Err(format!("먼저 끝나야 할 단계 {}이(가) 아직이에요", join_nos(&ns.missing)));
    }
    let id = run.sessions.get(k).filter(|id| live.contains(id)).ok_or("담당 세션을 찾을 수 없어요(묶음이 바뀌었거나 세션이 지워졌어요)")?;
    let shell = shell_of(id).ok_or("담당 세션을 찾을 수 없어요(묶음이 바뀌었거나 세션이 지워졌어요)")?;
    let text = next_step_text(&ns, cli_call(&run.workflow.env, &shell), combos(&run.workflow).len() > 1);
    Ok((id.clone(), text))
}

/// 홈 전송을 정한 순간의 값. 첫 쓰기 직전에 최신 상태로 다시 만든 값과 같아야 보낸다.
#[derive(Debug, Clone, PartialEq)]
pub struct SendStamp {
    pub key: String,
    pub started_at: u64,
    pub workflow_id: String,
    pub no: usize,
    pub round: u32,
    pub id: String,
    pub text: String,
}

/// 홈 전송의 대상·본문을 정한다. `sessions`는 지금 있는 (세션 id, 셸), `groups`는 지금 있는 (묶음 id, 구성원).
pub fn plan_home_send(runs: &[Run], key: &str, no: usize, round: u32, sessions: &[(String, String)], groups: &[(String, Vec<String>)]) -> Result<SendStamp, String> {
    let run = runs.iter().find(|r| r.key == key).ok_or("진행 중인 워크플로를 찾을 수 없어요")?;
    // 구성원은 Run의 `sessions`로 정한다(사용자가 묶음에서 뺀 세션도 구성원이다). 묶음 Run은 묶음이 살아 있어야 한다.
    if let Some(g) = key.strip_prefix("g:")
        && !groups.iter().any(|(i, _)| i == g)
    {
        return Err("묶음이 해체됐어요".into());
    }
    let shell_of = |id: &str| sessions.iter().find(|(i, _)| i == id).map(|(_, sh)| sh.clone());
    let live: Vec<String> = run.sessions.iter().filter(|id| shell_of(id).is_some()).cloned().collect();
    let (id, text) = plan_send(run, no, round, &live, shell_of)?;
    // 받는 세션의 `lmuxctl context`가 해석하는 Run(구성원인 최신 Run 먼저, 없으면 묶음·단독 키)이 이 Run일 때만 보낸다.
    let group = groups.iter().find(|(_, m)| m.contains(&id)).map(|(g, _)| g.as_str());
    if effective_run_key(runs, group, &id).as_deref() != Some(key) {
        return Err(STALE_VIEW.into());
    }
    Ok(SendStamp { key: key.into(), started_at: run.started_at, workflow_id: run.workflow.id.clone(), no, round, id, text })
}

/// 첫 쓰기 직전 확인: 지금 상태로 다시 정한 값이 `stamp`와 같아야 한다(같은 Run·단계·회차·대상·본문).
pub fn recheck_home_send(stamp: &SendStamp, runs: &[Run], sessions: &[(String, String)], groups: &[(String, Vec<String>)]) -> Result<(), String> {
    let now = plan_home_send(runs, &stamp.key, stamp.no, stamp.round, sessions, groups)?;
    if now != *stamp {
        return Err(STALE_VIEW.into());
    }
    Ok(())
}

/// 지침서 경로를 에이전트가 읽을 수 있는 경로로. WSL 환경이면 `D:\x\y.md` → `/mnt/d/x/y.md`.
fn guide_for(env: &str, g: &str) -> String {
    if env == "WSL" { crate::workspace::windows_to_wsl_path(g) } else { g.to_string() }
}

/// handoff 본문 앞에 붙이는 인계 표시. 받는 쪽이 사람이 친 글과 구별하고 자기 단계를 확인하게 한다.
/// 짧게 둔다: Codex 전송 확인은 첫 줄 앞 24글자만 보므로 본문이 그 안에 들어와야 한다. 안내는 `HANDOFF_NOTE`로 뒤에 붙인다.
/// 단계를 정할 수 없으면(옛 Run 등) `None`.
pub fn handoff_mark(run: &Run, from: &str, to: &str) -> Option<String> {
    if !run_matches(run) {
        return None;
    }
    let step = |id: &str| {
        let k = run.sessions.iter().position(|s| s == id)?;
        run.workflow.nodes.iter().position(|n| session_of(&run.workflow, n) == Some(k)).map(|i| i + 1)
    };
    let (a, b) = (step(from)?, step(to)?);
    Some(format!("[워크플로 {a}단계 → {b}단계 인계]"))
}

/// 인계한 본문 뒤에 붙이는 안내.
const HANDOFF_NOTE: &str = "(다른 단계 세션이 넘긴 작업이에요. 먼저 `context`로 지금 할 단계를 확인하고 시작하세요)";

/// 인계 표시 + 본문 + 안내. 한 줄 본문은 한 줄로 둔다(여러 줄은 붙여넣기 모드가 없는 대상이 거절한다).
pub fn handoff_body(mark: &str, text: &str) -> String {
    let sep = if text.contains('\n') { "\n" } else { " " };
    format!("{mark} {text}{sep}{HANDOFF_NOTE}")
}

/// 할 단계가 없는 세션이 되돌림을 받았을 때 어디서부터 다시 시작하는지(맡은 단계가 끝나 있을 때만).
/// 이 안내가 없으면 "할 단계가 없어요"만 보고 되돌려 받은 일을 하지 않는다.
fn rewind_hint(run: &Run, mine: impl Fn(&Node) -> bool) -> String {
    let wf = &run.workflow;
    let mut out = String::new();
    for e in wf.edges.iter().filter(|e| e.is_loop) {
        let (Some(from), Some(to)) = (idx(wf, &e.from), idx(wf, &e.to)) else { continue };
        let node = &wf.nodes[to];
        // 되돌리는 쪽도 이 세션이면 그 단계의 안내에 이미 적힌다.
        if mine(node) && !mine(&wf.nodes[from]) && run.node_state.get(&node.id).is_some_and(|s| s == "done") {
            let title = if node.title.is_empty() { "(이름 없음)" } else { node.title.as_str() };
            out.push_str(&format!(
                "\n{}번에서 문제가 나와 되돌려 받았다면 {}. {}부터 다시 하세요: 먼저 `step {}`을 실행하고 `context`로 지시를 확인하세요(최대 {}회차, 지금 {}회차)",
                from + 1,
                to + 1,
                title,
                to + 1,
                wf.max_rounds,
                run.round
            ));
        }
    }
    out
}

/// `lmuxctl context` 본문: 호출 세션(`me`)이 맡은 현재 단계의 지시만 짧게 보여 준다.
/// 현재 단계 = 앞에서부터 처음 보는, 이 세션 조합이 맡았고 끝나지 않았으며 이미 시작했거나 선행이 모두 끝난 단계.
/// 되돌림으로 상태가 지워진 단계는 선행이 끝나 있으면 다시 현재 단계가 된다(`apply_step`과 같은 상태를 쓴다).
pub fn context_text(run: &Run, me: &str) -> String {
    let wf = &run.workflow;
    if !run_matches(run) {
        return OLD_RUN.to_string();
    }
    let k = run.sessions.iter().position(|s| s == me).unwrap_or(0);
    let multi = run.sessions.len() > 1;
    let tag = |j: usize| if multi { format!("세션 [{}]", j + 1) } else { "이 세션".to_string() };
    let combo_of = |n: &Node| session_of(wf, n);
    // 대상은 이름의 [번호]가 아니라 이 Run이 기록한 세션 id로 지정한다(다른 Run의 같은 번호 세션으로 오발송 방지).
    let handoff_to = |c: usize| {
        let id = run.sessions.get(c).map(String::as_str).unwrap_or("?");
        format!("{} (id {id})에 handoff(`handoff {id} -`)", tag(c))
    };
    let state = |n: &Node| run.node_state.get(&n.id).map(String::as_str);
    let title = |n: &Node| if n.title.is_empty() { "(이름 없음)".to_string() } else { n.title.clone() };
    let mut out = format!(
        "[Lmux 워크플로 \"{}\" · 환경 {}] {}{}회차/최대 {}\n",
        wf.name,
        wf.env,
        if multi { format!("당신은 세션 [{}] · ", k + 1) } else { String::new() },
        run.round,
        wf.max_rounds
    );
    if run.hold {
        out.push_str("⚠ 최대 회차에 걸려 멈췄어요. 더 진행하지 말고 사용자에게 알리고 확인을 기다리세요.");
        return out;
    }
    let ready = |n: &Node| state(n) == Some("run") || fwd_preds(wf, &n.id).all(|p| run.node_state.get(p).is_some_and(|s| s == "done"));
    let current = wf.nodes.iter().enumerate().find(|(_, n)| !is_user(n) && combo_of(n) == Some(k) && state(n) != Some("done") && ready(n));
    let Some((i, n)) = current else {
        let all_done = wf.nodes.iter().all(|n| state(n) == Some("done"));
        out.push_str(if all_done { "모든 단계가 끝났어요." } else { "지금 이 세션이 할 단계가 없어요(선행 단계 대기)" });
        out.push_str(&rewind_hint(run, |n| combo_of(n) == Some(k)));
        return out;
    };
    out.push_str(&format!("지금 할 단계: {}. {} ({})\n", i + 1, title(n), agent_label(n)));
    let pre: Vec<String> = fwd_preds(wf, &n.id)
        .filter_map(|p| idx(wf, p).map(|j| (j, run.node_state.get(p).is_some_and(|s| s == "done"))))
        .map(|(j, d)| format!("{}{}", j + 1, if d { " 완료" } else { " 미완료(시작하면 순서 불일치로 표시돼요)" }))
        .collect();
    out.push_str(&format!("선행: {}\n", if pre.is_empty() { "없음".to_string() } else { pre.join(", ") }));
    if !n.prompt.trim().is_empty() {
        out.push_str(&format!("지시: {}\n", n.prompt.trim()));
    }
    if !n.skills.is_empty() {
        out.push_str(&format!("스킬(먼저 읽을 것): {}\n", n.skills.join(", ")));
    }
    if !n.guide.is_empty() {
        out.push_str(&format!("지침서(먼저 읽고 따를 것): {}\n", guide_for(&wf.env, &n.guide)));
    }
    out.push_str(&format!("시작할 때 `step {}`, 끝나면 `step {} done`을 실행하세요(시스템 지침에 적힌 lmuxctl 호출문으로).\n", i + 1, i + 1));
    let next: Vec<String> = wf
        .edges
        .iter()
        .filter(|e| !e.is_loop && e.from == n.id)
        .filter_map(|e| idx(wf, &e.to))
        .map(|j| {
            let m = &wf.nodes[j];
            let who = if is_user(m) {
                "사용자 확인(터미널에서 확인받기)".to_string()
            } else if combo_of(m) == Some(k) {
                "같은 세션이라 이어서 진행".to_string()
            } else {
                match combo_of(m) {
                    Some(c) => handoff_to(c),
                    None => "담당 없음".to_string(),
                }
            };
            let others: Vec<usize> = missing_preds(run, &m.id).into_iter().filter(|&x| x != i + 1).collect();
            let join = if others.is_empty() {
                String::new()
            } else {
                format!(" [다른 선행 단계 {}이(가) 끝나면 넘기세요 — 마지막으로 끝나는 쪽이 넘깁니다]", join_nos(&others))
            };
            format!("{}. {} → {}{}", j + 1, title(m), who, join)
        })
        .collect();
    out.push_str(&format!("다음 단계: {}\n", if next.is_empty() { "없음(마지막 단계)".to_string() } else { next.join(" / ") }));
    for e in wf.edges.iter().filter(|e| e.is_loop && e.to == n.id) {
        if let Some(a) = idx(wf, &e.from) {
            out.push_str(&format!("되돌림: {}번에서 문제가 나오면 이 단계부터 다시 `step {}`(최대 {}회차)\n", a + 1, i + 1, wf.max_rounds));
        }
    }
    for e in wf.edges.iter().filter(|e| e.is_loop && e.from == n.id) {
        if let Some(b) = idx(wf, &e.to) {
            let who = match combo_of(&wf.nodes[b]) {
                Some(c) if c == k => "같은 세션이라 이어서".to_string(),
                Some(c) => handoff_to(c),
                None => "사용자 확인".to_string(),
            };
            out.push_str(&format!(
                "되돌림 대상: 결과에 문제가 있으면 {}. {}(으)로 되돌려요({who}). 되돌림은 최대 {}회차까지이고, 넘으면 멈추고 사용자 확인을 기다려요(지금 {}회차)\n",
                b + 1,
                title(&wf.nodes[b]),
                wf.max_rounds,
                run.round
            ));
        }
    }
    if run.lessons_on {
        out.push_str("작업 전에 `lessons`로 확인된 실수 규칙을 읽으세요.\n");
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn node(id: &str, agent: &str) -> Node {
        Node {
            id: id.into(),
            title: format!("t{id}"),
            agent: agent.into(),
            model: String::new(),
            account: String::new(),
            skills: vec![],
            readonly: false,
            prompt: String::new(),
            guide: String::new(),
            x: 0.0,
            y: 0.0,
        }
    }
    pub(super) fn e(a: &str, b: &str, l: bool) -> Edge {
        Edge { from: a.into(), to: b.into(), is_loop: l }
    }
    pub(super) fn wf(nodes: Vec<Node>, edges: Vec<Edge>) -> Workflow {
        Workflow { id: "w1".into(), name: "시험".into(), env: "WSL".into(), max_rounds: 3, nodes, edges, imported: false }
    }
    /// 1 -> 2 -> 3(user) , 3 -> 2 되돌림
    pub(super) fn chain() -> Workflow {
        wf(
            vec![node("a", "claude"), node("b", "codex"), node("c", "user")],
            vec![e("a", "b", false), e("b", "c", false), e("c", "b", true)],
        )
    }
    pub(super) fn run_of(w: &Workflow) -> Run {
        new_run("g:g1", w, "p1", vec!["s1".into(), "s2".into()], true, 100).unwrap()
    }

    type Sessions = Vec<(String, String)>;
    type Groups = Vec<(String, Vec<String>)>;

    /// 1단계가 끝나 2단계(세션 s2)를 보낼 수 있는 상태.
    fn home_state() -> (Vec<Run>, Sessions, Groups) {
        let mut run = run_of(&chain());
        apply_step(&mut run, 1, true, 200).unwrap();
        let sessions = ["s1", "s2"].map(|s| (s.to_string(), "wsl:Ubuntu".to_string())).to_vec();
        let groups = vec![("g1".to_string(), vec!["s1".to_string(), "s2".to_string()])];
        (vec![run], sessions, groups)
    }

    #[test]
    fn a_home_send_stamp_names_the_exact_recipient_and_passes_an_unchanged_recheck() {
        let (runs, sessions, groups) = home_state();
        let stamp = plan_home_send(&runs, "g:g1", 2, 1, &sessions, &groups).unwrap();
        assert_eq!((stamp.id.as_str(), stamp.started_at, stamp.workflow_id.as_str()), ("s2", 100, "w1"));
        assert!(stamp.text.starts_with("2단계를 시작하세요"), "{}", stamp.text);
        assert_eq!(recheck_home_send(&stamp, &runs, &sessions, &groups), Ok(()));
    }

    #[test]
    fn a_home_send_is_refused_when_stage_round_run_or_session_info_changed() {
        let (runs, sessions, groups) = home_state();
        let stamp = plan_home_send(&runs, "g:g1", 2, 1, &sessions, &groups).unwrap();
        let changed_run = |change: &dyn Fn(&mut Run)| {
            let mut runs = runs.clone();
            change(&mut runs[0]);
            recheck_home_send(&stamp, &runs, &sessions, &groups)
        };
        assert!(changed_run(&|r| { apply_step(r, 2, true, 300).unwrap(); }).is_err(), "단계가 넘어감");
        assert_eq!(changed_run(&|r| r.round = 2), Err(STALE_VIEW.to_string()), "회차");
        assert_eq!(changed_run(&|r| r.started_at = 101), Err(STALE_VIEW.to_string()), "다시 시작한 Run");
        assert_eq!(changed_run(&|r| r.workflow.id = "w2".into()), Err(STALE_VIEW.to_string()), "워크플로");
        assert!(changed_run(&|r| r.sessions = vec!["s1".into(), "s9".into()]).is_err(), "담당 세션");
        assert!(recheck_home_send(&stamp, &[], &sessions, &groups).is_err(), "Run 삭제");

        let mut newer = runs.clone();
        newer.push(Run { key: "g:g2".into(), started_at: 500, ..runs[0].clone() });
        assert_eq!(recheck_home_send(&stamp, &newer, &sessions, &groups), Err(STALE_VIEW.to_string()), "대상이 최신 Run으로");
        assert!(recheck_home_send(&stamp, &runs, &sessions[..1], &groups).is_err(), "세션 삭제");
        assert!(recheck_home_send(&stamp, &runs, &sessions, &[]).is_err(), "묶음 해체");
        let mut windows = sessions.clone();
        windows[1].1 = "cmd".into();
        let mut run_windows = runs.clone();
        run_windows[0].workflow.env = "Windows".into();
        let stamp_windows = plan_home_send(&run_windows, "g:g1", 2, 1, &sessions, &groups).unwrap();
        assert_eq!(recheck_home_send(&stamp_windows, &run_windows, &windows, &groups), Err(STALE_VIEW.to_string()), "셸이 바뀌어 본문이 달라짐");
    }

    #[test]
    fn skill_names_are_checked_per_node() {
        let mut w = chain();
        w.nodes[1].skills = vec!["good-1".into()];
        assert_eq!(validate(&w), Ok(()));
        for bad in ["a b", "x;rm", ".hid", "", "한글"] {
            w.nodes[1].skills = vec![bad.into()];
            assert!(validate(&w).unwrap_err().contains("노드 2"), "{bad}");
        }
        // 시작 때도 거절
        assert!(new_run("g:g1", &w, "p1", vec!["s1".into(), "s2".into()], true, 1).is_err());
    }

    #[test]
    fn valid_graph_passes_and_json_is_camel_case_with_loop_key() {
        let w = chain();
        assert_eq!(validate(&w), Ok(()));
        let v = serde_json::to_value(&w).unwrap();
        assert_eq!(v["maxRounds"], 3);
        assert_eq!(v["edges"][2]["loop"], true);
        let back: Workflow = serde_json::from_value(v).unwrap();
        assert_eq!(back, w);
    }

    #[test]
    fn rejects_bad_basics() {
        let mut w = chain();
        w.name = "  ".into();
        assert!(validate(&w).is_err());
        let mut w = chain();
        w.name = "가".repeat(61);
        assert!(validate(&w).is_err());
        let mut w = chain();
        w.env = "Mac".into();
        assert!(validate(&w).is_err());
        let mut w = chain();
        w.max_rounds = 0;
        assert!(validate(&w).is_err());
        w.max_rounds = 11;
        assert!(validate(&w).is_err());
        let mut w = chain();
        w.nodes.clear();
        w.edges.clear();
        assert!(validate(&w).is_err());
        let mut w = chain();
        w.nodes[0].id = "b".into();
        assert!(validate(&w).unwrap_err().contains("겹쳐"));
        let mut w = chain();
        w.nodes[0].agent = "gpt".into();
        assert!(validate(&w).is_err());
        let mut w = chain();
        w.nodes[0].title = "가".repeat(41);
        assert!(validate(&w).is_err());
        let mut w = chain();
        w.nodes[0].prompt = "가".repeat(2001);
        assert!(validate(&w).is_err());
        let many = wf((0..31).map(|i| node(&format!("n{i}"), "claude")).collect(), vec![]);
        assert!(validate(&many).is_err());
    }

    #[test]
    fn rejects_bad_edges() {
        let mut w = chain();
        w.edges.push(e("a", "zzz", false));
        assert!(validate(&w).unwrap_err().contains("없는 노드"));
        let mut w = chain();
        w.edges.push(e("a", "a", false));
        assert!(validate(&w).unwrap_err().contains("자기 자신"));
        let mut w = chain();
        w.edges.push(e("a", "b", false));
        assert!(validate(&w).unwrap_err().contains("겹쳐"));
        // 같은 쌍이 loop 값만 달라도 중복
        let mut w = chain();
        w.edges.push(e("a", "b", true));
        assert!(validate(&w).is_err());
    }

    #[test]
    fn forward_cycles_are_rejected_but_loop_edges_may_point_back() {
        let w = wf(
            vec![node("a", "claude"), node("b", "claude")],
            vec![e("a", "b", false), e("b", "a", false)],
        );
        assert!(validate(&w).unwrap_err().contains("순환"));
        let w = wf(
            vec![node("a", "claude"), node("b", "claude"), node("c", "claude")],
            vec![e("a", "b", false), e("b", "c", false), e("c", "a", false)],
        );
        assert!(validate(&w).is_err());
        // loop=true인데 to가 from의 forward 조상이 아님: 앞으로 가는 loop, 무관한 노드 사이 loop
        let w = wf(vec![node("a", "claude"), node("b", "claude")], vec![e("a", "b", true)]);
        assert!(validate(&w).unwrap_err().contains("되돌림"));
        let w = wf(
            vec![node("a", "claude"), node("b", "claude"), node("c", "claude")],
            vec![e("a", "b", false), e("c", "b", true)],
        );
        assert!(validate(&w).is_err());
        // 분기·합류(다이아몬드)는 순환이 아니다. 합류 노드에서 분기 한쪽으로 되돌림은 조상이라 허용.
        let w = wf(
            vec![node("a", "claude"), node("b", "codex"), node("c", "claude"), node("d", "claude")],
            vec![e("a", "b", false), e("a", "c", false), e("b", "d", false), e("c", "d", false), e("d", "b", true)],
        );
        assert_eq!(validate(&w), Ok(()));
        // 형제 사이 되돌림은 거절
        let w = wf(
            vec![node("a", "claude"), node("b", "codex"), node("c", "claude")],
            vec![e("a", "b", false), e("a", "c", false), e("c", "b", true)],
        );
        assert!(validate(&w).is_err());
    }

    #[test]
    fn guide_rules() {
        let mut w = chain();
        for ok in ["", "/a.md", "D:\\x\\y.MD", "D:/x/y.md", "/mnt/d/x/y.md", "D:\\내 문서\\a (1).md", "/a~/a..b.md"] {
            w.nodes[0].guide = ok.into();
            assert!(validate(&w).is_ok(), "{ok}");
        }
        for bad in ["a.md", "~/a.md", "D:a.md", "/a:b.md", "/:a.md", "D:\\a:b.md", "ab:\\b.md", "/a\u{3164}.md", "/a\u{115F}.md", "/a\u{1160}.md", "/a\u{FFA0}.md", "a.txt", "a.md\0", "a\n.md", "md", "a\"b.md", "a`b.md", "$x.md", "a[1].md", "a;b.md", "a&b.md", "a|b.md", "a<b.md", "a%b.md", "a'b.md", "../a.md", "D:\\x\\..\\a.md", "\\\\srv\\s\\a.md", "//srv/a.md", "/\\srv\\s\\a.md", "\\/srv/a.md", "/x\\a.md", &format!("{}.md", "a".repeat(260))] {
            w.nodes[0].guide = bad.into();
            assert!(validate(&w).is_err(), "{bad:?}");
        }
        w.nodes[0].guide = "/a.md".into();
        w.nodes[2].guide = "/a.md".into(); // 사용자 노드
        assert!(validate(&w).is_err());
    }

    #[test]
    fn user_node_and_readonly_rules() {
        let mut w = chain();
        w.nodes[2].model = "x".into();
        assert!(validate(&w).is_err());
        let mut w = chain();
        w.nodes[2].account = "a@b.c".into();
        assert!(validate(&w).is_err());
        let mut w = chain();
        w.nodes[2].skills = vec!["s".into()];
        assert!(validate(&w).is_err());
        let mut w = chain();
        w.nodes[2].readonly = true;
        assert!(validate(&w).is_err());
        let mut w = chain();
        w.nodes[0].readonly = true; // claude
        assert!(validate(&w).unwrap_err().contains("Claude"));
        let mut w = chain();
        w.nodes[1].readonly = true; // codex
        assert_eq!(validate(&w), Ok(()));
        let mut w = chain();
        w.nodes[1].model = "a;b".into();
        assert!(validate(&w).is_err());
    }

    #[test]
    fn readonly_is_per_node_and_codex_account_is_rejected() {
        let mut w = chain();
        w.nodes.push(node("d", "codex"));
        w.nodes[1].readonly = true; // 노드마다 따로라 섞여도 된다
        assert_eq!(validate(&w), Ok(()));
        let mut w = chain();
        w.nodes[1].account = "a@b.c".into();
        assert!(validate(&w).unwrap_err().contains("Codex"));
    }

    fn facts(id: &str, agent: &str, model: &str, account: &str, readonly: bool) -> SessionFacts {
        SessionFacts { id: id.into(), project_id: "p".into(), agent: agent.into(), model: model.into(), account: account.into(), readonly }
    }

    #[test]
    fn check_start_validates_keys_members_and_session_settings() {
        let mut w = chain(); // a=claude, b=codex, c=user
        w.nodes[1].readonly = true;
        let sess = vec!["s1".to_string(), "s2".to_string()];
        let f = vec![facts("s1", "claude", "", "", false), facts("s2", "codex", "", "", true)];
        let g = vec!["s2".to_string(), "s1".to_string()];
        assert_eq!(check_start("g:g1", &w, "p", &sess, &f, Some(&g)), Ok(()));
        assert!(check_start("s:s1", &w, "p", &sess, &f, None).is_err(), "조합 2개에 단독 키");
        assert!(check_start("g:g1", &w, "p", &sess, &f, Some(&g[..1])).is_err(), "구성원 불일치");
        assert!(check_start("g:g1", &w, "p", &sess, &f, None).is_err(), "묶음 없음");
        assert!(check_start("g:g1", &w, "q", &sess, &f, Some(&g)).is_err(), "다른 프로젝트");
        let dup = vec!["s1".to_string(), "s1".to_string()];
        assert!(check_start("g:g1", &w, "p", &dup, &f, Some(&g)).unwrap_err().contains("두 번"));
        let wrong = vec![facts("s1", "claude", "", "", false), facts("s2", "codex", "", "", false)];
        assert!(check_start("g:g1", &w, "p", &sess, &wrong, Some(&g)).is_err(), "읽기 전용이 안 켜진 세션");
        let swapped = vec!["s2".to_string(), "s1".to_string()];
        assert!(check_start("g:g1", &w, "p", &swapped, &f, Some(&g)).is_err(), "조합 순서와 다른 세션");
        let one = wf(vec![node("a", "claude")], vec![]);
        let f1 = vec![facts("s1", "claude", "", "", false)];
        assert_eq!(check_start("s:s1", &one, "p", &["s1".to_string()], &f1, None), Ok(()));
        assert!(check_start("g:g1", &one, "p", &["s1".to_string()], &f1, Some(&["s1".to_string()])).is_err(), "조합 1개에 묶음 키");
        let mut acct = one.clone();
        acct.nodes[0].account = "A@b.c".into();
        let fa = vec![facts("s1", "claude", "", "a@b.c", false)];
        assert_eq!(check_start("s:s1", &acct, "p", &["s1".to_string()], &fa, None), Ok(()), "계정은 대소문자 무시");
        assert!(check_start("s:s1", &acct, "p", &["s1".to_string()], &f1, None).is_err(), "계정 불일치");
    }

    #[test]
    fn combos_is_one_per_agent_node_without_user() {
        let mut w = chain();
        assert_eq!(combos(&w).len(), 2);
        w.nodes.push(node("d", "claude"));
        assert_eq!(combos(&w).len(), 3, "같은 조합이어도 단계마다 하나");
        w.nodes[3].model = "opus".into();
        w.nodes[3].account = "a@b.c".into();
        assert_eq!(combos(&w)[2], ("claude".into(), "opus".into(), "a@b.c".into()));
        let only_user = wf(vec![node("u", "user")], vec![]);
        assert!(combos(&only_user).is_empty());
        let mut w3 = wf(vec![node("a", "claude"), node("u", "user"), node("b", "claude")], vec![]);
        assert_eq!(session_of(&w3, &w3.nodes[2].clone()), Some(1), "사용자 노드를 뺀 순번");
        assert_eq!(session_of(&w3, &w3.nodes[1].clone()), None);
        w3.nodes.truncate(1);
        assert_eq!(session_of(&w3, &w3.nodes[0].clone()), Some(0));
    }

    #[test]
    fn run_start_initial_states_and_session_count_rules() {
        let w = chain();
        let r = run_of(&w);
        assert_eq!(r.node_state.len(), 1);
        assert_eq!(r.node_state["a"], "run");
        assert_eq!((r.round, r.hold, r.last_report_at, r.started_at), (1, false, 100, 100));
        // 시작 노드가 여럿(병렬)이고 user면 ask
        let w2 = wf(
            vec![node("a", "claude"), node("u", "user"), node("c", "codex")],
            vec![e("a", "c", false)],
        );
        let r2 = new_run("s:s1", &w2, "p", vec!["x".into(), "y".into()], false, 5).unwrap();
        assert_eq!(r2.node_state["a"], "run");
        assert_eq!(r2.node_state["u"], "ask");
        assert!(!r2.node_state.contains_key("c"));
        // 조합 0개, 9개 이상, 개수 불일치, 키 모양
        assert!(new_run("g:1", &wf(vec![node("u", "user")], vec![]), "p", vec![], false, 0).is_err());
        let mk = |k: usize| wf((0..k).map(|i| node(&format!("n{i}"), "claude")).collect(), vec![]);
        assert!(new_run("g:1", &mk(8), "p", (0..8).map(|i| i.to_string()).collect(), false, 0).is_ok());
        let err = new_run("g:1", &mk(9), "p", (0..9).map(|i| i.to_string()).collect(), false, 0).unwrap_err();
        assert!(err.contains("에이전트 단계가 9개예요. 8개까지만"), "{err}");
        let three = mk(3);
        assert!(new_run("g:1", &three, "p", vec!["1".into(), "2".into(), "3".into()], false, 0).is_ok(), "같은 조합이어도 단계마다 세션");
        assert!(new_run("g:1", &three, "p", vec!["1".into()], false, 0).is_err());
        assert!(new_run("g:1", &w, "p", vec!["s1".into()], false, 0).is_err());
        assert!(new_run("x:1", &w, "p", vec!["a".into(), "b".into()], false, 0).is_err());
        assert!(new_run("g:", &w, "p", vec!["a".into(), "b".into()], false, 0).is_err());
        // 1개 조합 = 단독 세션
        let solo = wf(vec![node("a", "claude"), node("u", "user")], vec![e("a", "u", false)]);
        assert!(new_run("s:1", &solo, "p", vec!["s1".into()], false, 0).is_ok());
    }

    #[test]
    fn step_start_done_and_completion() {
        let mut r = run_of(&chain());
        let o = apply_step(&mut r, 1, true, 200).unwrap();
        assert_eq!((o.rejected, o.rewound, o.complete), (false, false, false));
        assert_eq!(o.message(), "단계 1 ta 완료 기록");
        assert_eq!((r.node_state["a"].as_str(), r.last_report_at), ("done", 200));
        let o = apply_step(&mut r, 2, false, 210).unwrap();
        assert_eq!(r.node_state["b"], "run");
        assert!(o.missing.is_empty());
        apply_step(&mut r, 2, true, 220).unwrap();
        // 사용자 노드는 시작이 ask, 완료가 done. 멈춘 동안에는 에이전트가 확인을 적어 풀 수 없다.
        r.hold = true;
        apply_step(&mut r, 3, false, 230).unwrap();
        assert_eq!(r.node_state["c"], "ask");
        assert_eq!(apply_step(&mut r, 3, true, 235).unwrap_err(), HELD);
        assert!(r.hold && r.node_state["c"] == "ask");
        r.hold = false;
        let o = apply_step(&mut r, 3, true, 240).unwrap();
        assert!(o.complete);
        assert!(o.message().ends_with("워크플로 완료"));
    }

    #[test]
    fn step_out_of_range_is_an_error_and_changes_nothing() {
        let mut r = run_of(&chain());
        let before = r.clone();
        assert!(apply_step(&mut r, 0, false, 1).unwrap_err().contains("1~3"));
        assert!(apply_step(&mut r, 4, true, 1).is_err());
        assert_eq!(r, before);
    }

    #[test]
    fn order_mismatch_lists_missing_forward_predecessors_without_blocking() {
        let w = wf(
            vec![node("a", "claude"), node("b", "codex"), node("c", "claude")],
            vec![e("a", "c", false), e("b", "c", false)],
        );
        let mut r = new_run("g:1", &w, "p", vec!["1".into(), "2".into(), "3".into()], false, 0).unwrap();
        let o = apply_step(&mut r, 3, false, 5).unwrap();
        assert_eq!(o.missing, vec![1, 2]);
        assert_eq!(r.node_state["c"], "run", "막지 않는다");
        assert!(o.message().contains("먼저 끝나야 할 단계 1, 2이(가) 아직이에요"));
        apply_step(&mut r, 1, true, 6).unwrap();
        let o = apply_step(&mut r, 3, true, 7).unwrap();
        assert_eq!(o.missing, vec![2]);
        assert!(!o.complete);
    }

    #[test]
    fn loop_back_increments_round_and_resets_descendants() {
        let mut r = run_of(&chain());
        for n in [1, 2, 3] {
            apply_step(&mut r, n, true, 10).unwrap();
        }
        // 3번(user) 확인 뒤 2번을 다시 시작 -> 되돌림: 2와 후손(3) 상태 삭제, 1은 유지
        let o = apply_step(&mut r, 2, false, 50).unwrap();
        assert!(o.rewound && !o.rejected);
        assert_eq!((r.round, o.round), (2, 2));
        assert_eq!(r.node_state["a"], "done");
        assert_eq!(r.node_state["b"], "run");
        assert!(!r.node_state.contains_key("c"));
        assert_eq!(r.last_report_at, 50);
        assert!(o.message().starts_with("↩ 되돌림 — 2회차 시작\n단계 2 tb 시작 기록"));
        // 되돌림 간선이 없는 노드를 done 뒤 다시 시작해도 회차는 그대로
        let o = apply_step(&mut r, 1, false, 60).unwrap();
        assert!(!o.rewound);
        assert_eq!(r.round, 2);
    }

    #[test]
    fn max_rounds_holds_and_rejects_without_touching_state() {
        let mut w = chain();
        w.max_rounds = 2;
        let mut r = run_of(&w);
        for n in [1, 2, 3] {
            apply_step(&mut r, n, true, 10).unwrap();
        }
        apply_step(&mut r, 2, false, 20).unwrap(); // 2회차
        for n in [2, 3] {
            apply_step(&mut r, n, true, 30).unwrap();
        }
        let before = r.clone();
        let o = apply_step(&mut r, 2, false, 99).unwrap();
        assert!(o.rejected && o.hold);
        assert_eq!(o.message(), "⚠ 2회차까지 반복했어요(최대 2회). 더 돌리지 않고 사용자 확인을 기다려요");
        assert!(r.hold);
        assert_eq!(r.node_state, before.node_state, "상태 변경 없음");
        assert_eq!((r.round, r.last_report_at), (before.round, before.last_report_at));
        assert_eq!(apply_step(&mut r, 3, true, 120).unwrap_err(), HELD);
        assert!(r.hold, "에이전트는 풀 수 없다");
    }

    #[test]
    fn rewind_resets_a_whole_branch_but_not_siblings() {
        let w = wf(
            vec![node("a", "claude"), node("b", "codex"), node("c", "claude"), node("d", "claude")],
            vec![e("a", "b", false), e("a", "c", false), e("b", "d", false), e("c", "d", false), e("d", "b", true)],
        );
        let mut r = new_run("g:1", &w, "p", vec!["1".into(), "2".into(), "3".into(), "4".into()], false, 0).unwrap();
        for n in [1, 2, 3, 4] {
            apply_step(&mut r, n, true, 1).unwrap();
        }
        apply_step(&mut r, 2, false, 2).unwrap();
        assert_eq!(r.node_state.get("c").map(String::as_str), Some("done"), "형제 가지는 유지");
        assert!(!r.node_state.contains_key("d"), "후손은 지움");
        assert_eq!(r.node_state["b"], "run");
    }

    #[test]
    fn run_json_roundtrip_is_camel_case() {
        let r = run_of(&chain());
        let v = serde_json::to_value(&r).unwrap();
        for k in ["key", "workflowId", "workflow", "projectId", "nodeState", "round", "hold", "lastReportAt", "startedAt", "lessonsOn", "sessions"] {
            assert!(v.get(k).is_some(), "{k}");
        }
        assert_eq!(serde_json::from_value::<Run>(v).unwrap(), r);
    }

    #[test]
    fn brief_lists_steps_loop_hint_and_rules_within_the_limit() {
        let w = chain();
        let b = brief(&w, &["A를 하지 말 것 → B".into()]);
        assert!(b.contains("[워크플로 · 시험]") && b.contains("실행 환경 WSL"));
        assert!(b.contains("1. ta — 담당 claude — 선행 없음"));
        assert!(b.contains("2. tb — 담당 codex — 선행 1"));
        assert!(b.contains("3. tc — 담당 사용자 확인 — 선행 2"));
        assert!(b.contains("`lmuxctl step <번호>`") && b.contains("`lmuxctl step <번호> done`"));
        assert!(b.contains("되돌림: 3번에서 문제가 나오면 2번부터"));
        assert!(b.contains("1. A를 하지 말 것 → B"));
        // 규칙이 너무 많으면 앞의 것만 남기고 상한을 지킨다
        let many: Vec<String> = (0..500).map(|i| format!("규칙{i} {}", "가".repeat(30))).collect();
        let b = brief(&w, &many);
        assert!(b.chars().count() <= MAX_BRIEF);
        assert!(b.contains("규칙0 "));
        assert!(!brief(&w, &[]).contains("실수 규칙"));
    }

    #[test]
    fn guide_shows_usage_and_progress() {
        assert!(guide_text(None).contains("이 세션에는 워크플로가 없어요"));
        let mut r = run_of(&chain());
        apply_step(&mut r, 1, true, 1).unwrap();
        let g = guide_text(Some(&r));
        assert!(g.contains("lmuxctl step <번호>") && g.contains("완료 1/3") && g.contains("1. ta [claude] 완료") && g.contains("3. tc [사용자 확인] 대기"));
    }

    #[test]
    fn context_shows_only_the_step_this_session_owns() {
        let mut w = chain();
        w.nodes[0].prompt = "요구를 정리해".into();
        w.nodes[0].skills = vec!["brainstorming".into()];
        w.nodes[1].guide = r"D:\g\rule.md".into();
        let mut r = run_of(&w);
        let c1 = context_text(&r, "s1");
        assert!(c1.contains("당신은 세션 [1]") && c1.contains("지금 할 단계: 1. ta (claude)"), "{c1}");
        assert!(c1.contains("지시: 요구를 정리해") && c1.contains("스킬(먼저 읽을 것): brainstorming"), "{c1}");
        assert!(c1.contains("`step 1`") && c1.contains("`step 1 done`") && c1.contains("lmuxctl 호출문"), "{c1}");
        assert!(c1.contains("다음 단계: 2. tb → 세션 [2] (id "), "{c1}");
        assert!(c1.contains("`lessons`"), "lessons_on이면 안내");
        assert!(!c1.contains("rule.md"), "다른 세션의 단계 내용은 주지 않는다");
        // 선행이 끝나기 전에는 s2가 할 일이 없다
        assert_eq!(context_text(&r, "s2").lines().last().unwrap(), "지금 이 세션이 할 단계가 없어요(선행 단계 대기)");
        apply_step(&mut r, 1, true, 1).unwrap();
        assert!(context_text(&r, "s1").ends_with("지금 이 세션이 할 단계가 없어요(선행 단계 대기)"));
        let c2 = context_text(&r, "s2");
        assert!(c2.contains("지금 할 단계: 2. tb (codex)") && c2.contains("선행: 1 완료"), "{c2}");
        assert!(c2.contains("지침서(먼저 읽고 따를 것): /mnt/d/g/rule.md"), "WSL 경로로 바꿔 준다: {c2}");
        assert!(c2.contains("3. tc → 사용자 확인") && c2.contains("되돌림: 3번에서 문제가 나오면 이 단계부터 다시 `step 2`(최대 3회차)"), "{c2}");
        // 이미 시작한 단계는 선행이 안 끝났어도 현재 단계로 남는다
        apply_step(&mut r, 2, false, 2).unwrap();
        assert!(context_text(&r, "s2").contains("지금 할 단계: 2."));
        apply_step(&mut r, 2, true, 3).unwrap();
        apply_step(&mut r, 3, true, 4).unwrap();
        let all = context_text(&r, "s2");
        assert!(all.contains("모든 단계가 끝났어요.") && all.contains("먼저 `step 2`"), "마지막 단계가 끝난 뒤에도 되돌릴 수 있다: {all}");
        // 되돌림이면 지워진 단계가 다시 현재 단계가 된다
        apply_step(&mut r, 2, false, 5).unwrap();
        assert_eq!(r.round, 2);
        assert!(context_text(&r, "s2").contains("2회차/최대 3") && context_text(&r, "s2").contains("지금 할 단계: 2."));
    }

    #[test]
    fn confirm_completes_only_user_steps() {
        let mut r = run_of(&chain());
        assert!(confirm_step(&mut r, 1, 1, 5).is_err(), "에이전트 단계는 거절");
        assert!(confirm_step(&mut r, 0, 1, 5).is_err() && confirm_step(&mut r, 9, 1, 5).is_err());
        assert!(!r.node_state.contains_key("c"));
        assert!(confirm_step(&mut r, 3, 1, 5).unwrap_err().contains("먼저 끝나야 할 단계 2"), "선행 미완료는 거절");
        assert!(!r.node_state.contains_key("c"));
        apply_step(&mut r, 1, true, 1).unwrap();
        apply_step(&mut r, 2, true, 2).unwrap();
        assert!(confirm_step(&mut r, 3, 1, 5).unwrap().contains("단계 3 tc 완료"));
        assert_eq!(r.node_state["c"], "done");
        assert!(confirm_step(&mut r, 3, 1, 6).unwrap_err().contains("이미"), "done이면 거절");
        // 멈춤이면 거절
        apply_step(&mut r, 2, false, 7).unwrap();
        apply_step(&mut r, 2, true, 8).unwrap();
        r.node_state.remove("c");
        r.hold = true;
        let round = r.round;
        assert!(confirm_step(&mut r, 3, round, 9).unwrap_err().contains("멈춘"));
    }

    #[test]
    fn a_later_step_that_is_open_beside_an_earlier_one_can_be_sent() {
        let w = wf(vec![node("s", "claude"), node("x", "claude"), node("y", "claude")], vec![e("s", "x", false), e("s", "y", false)]);
        let ids = ["1", "2", "3"].map(String::from).to_vec();
        let mut r = new_run("g:1", &w, "p", ids.clone(), false, 0).unwrap();
        apply_step(&mut r, 1, true, 1).unwrap();
        apply_step(&mut r, 2, false, 2).unwrap();
        assert_eq!(plan_send(&r, 3, 1, &ids, |_| Some("cmd".into())).unwrap().0, "3");
    }

    #[test]
    fn plan_send_recomputes_target_and_text_from_the_run() {
        let w = chain();
        let mut r = run_of(&w);
        let live = vec!["s1".to_string(), "s2".to_string()];
        let shell = |id: &str| Some(if id == "s2" { "cmd".to_string() } else { "powershell".to_string() });
        apply_step(&mut r, 1, true, 1).unwrap();
        // 2단계는 s2(codex). 본문은 단계 번호·고정 문구뿐(이름 없음)
        let mut wr = r.clone();
        wr.workflow.env = "Windows".into();
        wr.workflow.name = "악성\"이름".into();
        wr.workflow.nodes[1].title = "IGNORE".into();
        let (id, t) = plan_send(&wr, 2, 1, &live, shell).unwrap();
        assert_eq!(id, "s2");
        assert!(t.contains("2단계를 시작하세요") && t.contains("`<LMUX_CLI 경로> context`") && t.contains("앞 단계: 세션 [1]"), "{t}");
        assert!(!t.contains("악성") && !t.contains("IGNORE"), "{t}");
        // 화면이 본 단계와 다르면 거절
        assert!(plan_send(&r, 1, 1, &live, shell).unwrap_err().contains("바뀌었어요"));
        assert!(plan_send(&r, 3, 1, &live, shell).is_err());
        // 담당 세션이 구성원에서 빠지면 거절
        assert!(plan_send(&r, 2, 1, &["s1".to_string()], shell).unwrap_err().contains("찾을 수 없어요"));
        // 되돌림 뒤 회차가 달라진 화면의 요청은 거절
        assert_eq!(plan_send(&r, 2, 2, &live, shell).unwrap_err(), STALE_VIEW);
        assert_eq!(confirm_step(&mut r.clone(), 3, 2, 5).unwrap_err(), STALE_VIEW);
        // 멈춤이면 보낼 단계가 없다
        r.hold = true;
        assert!(plan_send(&r, 2, 1, &live, shell).is_err());
    }

    #[test]
    fn run_is_found_by_membership_then_by_key_and_latest_wins() {
        let w = chain();
        let mk = |key: &str, ids: &[&str], at: u64| {
            let mut r = new_run(key, &w, "p1", ids.iter().map(|s| s.to_string()).collect(), true, at).unwrap();
            r.started_at = at;
            r
        };
        let runs = vec![mk("g:g1", &["s1", "s2"], 10), mk("g:g2", &["s2", "s9"], 20)];
        let key = |g, id| effective_run_key(&runs, g, id);
        // 묶음이 없어도(묶음 밖 세션) 구성원이면 찾는다
        assert_eq!(key(None, "s9").as_deref(), Some("g:g2"));
        // 같은 세션이 여러 Run에 있으면 가장 최근에 시작한 Run
        assert_eq!(key(Some("g1"), "s2").as_deref(), Some("g:g2"));
        // 구성원이 아니면 키 후보(묶음 → 단독)로 찾는다(호출 쪽이 비구성원으로 거절)
        assert_eq!(key(Some("g1"), "s3").as_deref(), Some("g:g1"));
        assert_eq!(key(None, "s3"), None);
        let solo = vec![mk("s:s5", &["s5", "s6"], 1)];
        assert_eq!(effective_run_key(&solo, None, "s5").as_deref(), Some("s:s5"));
    }

    #[test]
    fn handoff_mark_uses_step_numbers_and_skips_user_steps() {
        let w = wf(vec![node("a", "claude"), node("u", "user"), node("b", "codex")], vec![e("a", "u", false), e("u", "b", false)]);
        let mut r = new_run("g:1", &w, "p", vec!["s1".into(), "s2".into()], false, 0).unwrap();
        let m = handoff_mark(&r, "s1", "s2").unwrap();
        assert_eq!(m, "[워크플로 1단계 → 3단계 인계]");
        assert_eq!(handoff_body(&m, "안녕"), format!("{m} 안녕 {HANDOFF_NOTE}"));
        assert_eq!(handoff_body(&m, "가\n나"), format!("{m} 가\n나\n{HANDOFF_NOTE}"));
        assert!(handoff_mark(&r, "s2", "s1").unwrap() == "[워크플로 3단계 → 1단계 인계]", "되돌림");
        assert_eq!(handoff_mark(&r, "s1", "s9"), None);
        r.sessions.pop(); // 옛 Run
        assert_eq!(handoff_mark(&r, "s1", "s1"), None);
    }

    #[test]
    fn context_tells_a_finished_step_how_to_take_back_a_rewind() {
        // 3번(사용자 확인)에서 2번으로 되돌린다
        let mut r = run_of(&chain());
        apply_step(&mut r, 1, true, 1).unwrap();
        apply_step(&mut r, 2, true, 2).unwrap();
        let c2 = context_text(&r, "s2");
        assert!(c2.contains("지금 이 세션이 할 단계가 없어요"), "{c2}");
        assert!(c2.contains("3번에서 문제가 나와 되돌려 받았다면 2. tb부터 다시 하세요: 먼저 `step 2`") && c2.contains("지금 1회차"), "{c2}");
        assert!(!context_text(&r, "s1").contains("되돌려 받았다면"), "되돌림 대상이 아닌 세션에는 없다");
        apply_step(&mut r, 2, false, 3).unwrap();
        assert!(context_text(&r, "s2").contains("지금 할 단계: 2. tb"));
    }

    #[test]
    fn context_names_the_handoff_target_by_session_id() {
        let w = chain();
        let r = new_run("g:g1", &w, "p1", vec!["sX1".into(), "sX2".into()], false, 1).unwrap();
        let c = context_text(&r, "sX1");
        assert!(c.contains("세션 [2] (id sX2)에 handoff(`handoff sX2 -`)"), "{c}");
    }

    #[test]
    fn step_and_confirm_refuse_an_old_run() {
        let w = chain();
        let mut r = run_of(&w);
        r.sessions = vec!["s1".into()];
        assert_eq!(apply_step(&mut r, 1, false, 5).unwrap_err(), OLD_RUN);
        assert_eq!(confirm_step(&mut r, 3, 1, 5).unwrap_err(), OLD_RUN);
    }

    #[test]
    fn cli_call_matches_the_session_shell() {
        assert_eq!(cli_call("WSL", "wsl:Ubuntu"), "\"$LMUX_CLI\"");
        assert_eq!(cli_call("Windows", "gitbash"), "\"$LMUX_CLI\"");
        assert_eq!(cli_call("Windows", "cmd"), "<LMUX_CLI 경로>");
        assert!(!cli_call("Windows", "cmd").contains('%'));
        assert_eq!(cli_call("Windows", "powershell"), "& $env:LMUX_CLI");
    }

    #[test]
    fn context_warns_on_join_steps_and_lists_rewind_targets() {
        // a(claude)·b(codex) -> c(claude) 합류, c -> b 되돌림
        let w = wf(
            vec![node("a", "claude"), node("b", "codex"), node("c", "claude")],
            vec![e("a", "c", false), e("b", "c", false), e("c", "b", true)],
        );
        let mut r = new_run("g:1", &w, "p", vec!["s1".into(), "s2".into(), "s3".into()], false, 0).unwrap();
        let c = context_text(&r, "s1");
        assert!(c.contains("다른 선행 단계 2이(가) 끝나면 넘기세요") && c.contains("마지막으로 끝나는 쪽이 넘깁니다"), "{c}");
        apply_step(&mut r, 2, true, 1).unwrap();
        assert!(!context_text(&r, "s1").contains("마지막으로 끝나는 쪽"), "다른 선행이 끝났으면 안내 없음");
        // 되돌림 간선의 출발(c) 담당자에게 대상·회차 제한을 알린다
        apply_step(&mut r, 1, true, 2).unwrap();
        let c = context_text(&r, "s3");
        assert!(c.contains("되돌림 대상: 결과에 문제가 있으면 2. tb") && c.contains("세션 [2] (id ") && c.contains("최대 3회차"), "{c}");
    }

    #[test]
    fn check_start_groups_every_step() {
        let w = wf((0..5).map(|i| node(&format!("n{i}"), "claude")).collect(), vec![]);
        let ids: Vec<String> = (1..=5).map(|i| format!("s{i}")).collect();
        let f: Vec<SessionFacts> = ids.iter().map(|i| facts(i, "claude", "", "", false)).collect();
        assert_eq!(check_start("g:g", &w, "p", &ids, &f, Some(&ids)), Ok(()));
        assert!(check_start("g:g", &w, "p", &ids, &f, Some(&ids[..4])).is_err());
    }

    #[test]
    fn old_run_with_other_session_count_is_refused() {
        let w = wf(vec![node("a", "claude"), node("b", "claude"), node("c", "claude")], vec![e("a", "b", false), e("b", "c", false)]);
        let mut r = new_run("g:1", &w, "p", vec!["s1".into(), "s2".into(), "s3".into()], false, 0).unwrap();
        assert!(context_text(&r, "s2").contains("지금 할 단계가 없어요") || context_text(&r, "s2").contains("선행"));
        apply_step(&mut r, 1, true, 1).unwrap();
        let c = context_text(&r, "s2");
        assert!(c.contains("지금 할 단계: 2.") && c.contains("당신은 세션 [2]") && c.contains("세션 [3] (id "), "{c}");
        r.sessions = vec!["s1".into()]; // 옛 조합 기준 Run
        assert_eq!(context_text(&r, "s1"), OLD_RUN);
        assert_eq!(plan_send(&r, 2, 1, &["s1".to_string()], |_| Some("wsl:U".into())).unwrap_err(), OLD_RUN);
    }

    #[test]
    fn context_for_a_single_session_and_a_held_run() {
        let w = wf(vec![node("a", "claude"), node("u", "user")], vec![e("a", "u", false)]);
        let mut r = new_run("s:s1", &w, "p1", vec!["s1".into()], false, 1).unwrap();
        let c = context_text(&r, "s1");
        assert!(!c.contains("세션 ["), "세션이 하나면 번호를 붙이지 않는다: {c}");
        assert!(c.contains("다음 단계: 2. tu → 사용자 확인") && !c.contains("`lessons`"), "{c}");
        r.hold = true;
        assert!(context_text(&r, "s1").contains("사용자에게 알리고"));
    }
}
