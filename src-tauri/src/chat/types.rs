//! 봇·대화방·메시지의 모양과 검사 규칙(화면의 `src/chat/rules.ts`와 같은 규칙).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MAX_NAME: usize = 12;
pub const MAX_ROOM_NAME: usize = 30;
pub const MAX_RULES: usize = 4000;
pub const MAX_SKILLS: usize = 20;
pub const MAX_TEXT: usize = 20_000;
pub const MAX_MEMBERS: usize = 8;
pub const COLORS: u8 = 6;
pub const LIMITS: std::ops::RangeInclusive<u32> = 2..=20;
pub const DEFAULT_LIMIT: u32 = 6;
/// 봇 이름으로 쓰면 누가 한 말인지, 누구를 부른 것인지 헷갈리는 이름.
const RESERVED: [&str; 4] = ["나", "모두", "사용자", "워크플로"];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum BotAgent {
    Claude,
    Codex,
}

impl BotAgent {
    pub fn label(self) -> &'static str {
        match self {
            BotAgent::Claude => "Claude Code",
            BotAgent::Codex => "Codex",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    /// 읽기만
    Read,
    /// 물어보고 하기(Claude만)
    Ask,
    /// 작업 폴더 안 수정
    Edit,
    /// 위험한 일만 막는다(Claude의 auto 모드). 방의 작업 모드로만 정한다.
    Auto,
}

/// 방의 작업 모드. 정하지 않으면 봇마다 정한 권한을 쓴다.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Ask,
    Edit,
    /// 고치지 않고 계획만 답한다
    Plan,
    Auto,
}

/// 이 방에서 봇이 실제로 받는 권한. "읽기만"인 봇은 어떤 모드에서도 읽기만 한다.
pub fn allowed(bot: &Bot, access: Option<Access>) -> Permission {
    let Some(access) = access.filter(|_| bot.permission != Permission::Read) else { return bot.permission };
    match (access, bot.agent) {
        (Access::Plan, _) => Permission::Read,
        // Codex는 실행 중에 물어볼 수 없으므로 고치지 못하게 한다.
        (Access::Ask, BotAgent::Codex) => Permission::Read,
        (Access::Ask, BotAgent::Claude) => Permission::Ask,
        (Access::Edit, _) | (Access::Auto, BotAgent::Codex) => Permission::Edit,
        (Access::Auto, BotAgent::Claude) => Permission::Auto,
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Bot {
    /// 새로 만들 때는 비워 보낸다.
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: u8,
    pub agent: BotAgent,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub rules: String,
    /// 작업 폴더. 비면 폴더 없이 대화만 한다.
    #[serde(default)]
    pub folder: String,
    pub permission: Permission,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// 부르면 답하기
    #[default]
    Call,
    /// 차례대로
    Turn,
    /// 자유롭게
    Free,
}

/// 방에서 봇마다 이어 가는 에이전트 대화.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub session: String,
    /// 이 번호의 글까지 전했다.
    pub seen: u64,
    /// 에이전트·폴더가 바뀌면 이어 갈 수 없다.
    pub key: String,
}

/// 방에 연결한 워크플로.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Flow {
    pub workflow_id: String,
    /// 단계 번호 → 담당 봇
    #[serde(default)]
    pub owners: HashMap<String, String>,
    #[serde(default)]
    pub notify: bool,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// 봇 하나와 하는 1:1 대화
    #[serde(default)]
    pub direct: bool,
    /// 들어온 순서. 첫 봇이 대표다.
    pub bots: Vec<String>,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default = "default_limit")]
    pub limit: u32,
    #[serde(default)]
    pub access: Option<Access>,
    #[serde(default)]
    pub threads: HashMap<String, Thread>,
    /// 사용자가 읽은 마지막 글
    #[serde(default)]
    pub read: u64,
    /// 답하던 봇(앱이 꺼지면 다음에 켤 때 "중단"으로 남긴다)
    #[serde(default)]
    pub running: String,
    #[serde(default)]
    pub flow: Option<Flow>,
    /// 이 방에서 시작한 워크플로 진행의 키
    #[serde(default)]
    pub run_key: String,
    /// 마지막으로 방에 알린 진행 상태(같은 알림을 되풀이하지 않는다)
    #[serde(default)]
    pub run_seen: String,
}

fn default_limit() -> u32 {
    DEFAULT_LIMIT
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    User,
    Bot,
    /// 가운데에 작게 보이는 안내
    Note,
    /// 허락을 묻는 카드
    Ask,
    Fail,
    /// 봇끼리 정한 횟수를 다 썼다
    Limit,
    /// 워크플로가 사용자 확인을 기다린다
    Confirm,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub seq: u64,
    pub at: u64,
    pub kind: Kind,
    /// 말한 봇. 이름·색·에이전트는 봇을 지워도 남도록 함께 적는다.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default)]
    pub color: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<BotAgent>,
    #[serde(default)]
    pub text: String,
    /// 허락을 묻는 명령이나 고칠 내용(카드에 그대로 보인다)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// 기다리는 중이면 `waiting`, 끝나면 결과(`allowed`·`denied`·`expired`·`done`)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub state: String,
}

pub const WAITING: &str = "waiting";
pub const EXPIRED: &str = "expired";

impl Message {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Message { seq: 0, at: crate::wf_store::now_ms(), kind, from: String::new(), name: String::new(), color: 0, agent: None, text: text.into(), code: String::new(), state: String::new() }
    }

    pub fn by(mut self, bot: &Bot) -> Self {
        self.from = bot.id.clone();
        self.name = bot.name.clone();
        self.color = bot.color;
        self.agent = Some(bot.agent);
        self
    }

    pub fn waiting(mut self) -> Self {
        self.state = WAITING.into();
        self
    }
}

fn has_control(text: &str) -> bool {
    text.chars().any(|c| (c.is_control() && c != '\n' && c != '\t') || matches!(c, '\u{2028}' | '\u{2029}'))
}

/// 저장하기 전에 봇 설정을 다듬고 검사한다. `others`는 같은 이름이 있는지 볼 나머지 봇.
pub fn check_bot(mut bot: Bot, others: &[Bot]) -> Result<Bot, String> {
    bot.name = bot.name.trim().to_string();
    let count = bot.name.chars().count();
    if count == 0 || count > MAX_NAME {
        return Err(format!("이름은 1~{MAX_NAME}자로 적어 주세요"));
    }
    if bot.name.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '@' | '"' | '\\')) {
        return Err("이름에 띄어쓰기, @, 따옴표는 쓸 수 없어요".into());
    }
    if RESERVED.contains(&bot.name.as_str()) {
        return Err(format!("'{}'은(는) 봇 이름으로 쓸 수 없어요", bot.name));
    }
    if others.iter().any(|b| b.id != bot.id && b.name.to_lowercase() == bot.name.to_lowercase()) {
        return Err("같은 이름의 봇이 있어요".into());
    }
    bot.color %= COLORS;
    bot.model = crate::agent::check_model(&bot.model)?.unwrap_or_default().to_string();
    bot.skills.dedup();
    if bot.skills.len() > MAX_SKILLS {
        return Err(format!("스킬은 {MAX_SKILLS}개까지 고를 수 있어요"));
    }
    if let Some(bad) = bot.skills.iter().find(|s| !crate::workflow::valid_skill_name(s)) {
        return Err(format!("쓸 수 없는 스킬 이름이에요: {bad}"));
    }
    bot.rules = bot.rules.replace("\r\n", "\n").trim().to_string();
    if bot.rules.chars().count() > MAX_RULES {
        return Err(format!("지침은 {MAX_RULES}자까지 적을 수 있어요"));
    }
    if has_control(&bot.rules) {
        return Err("지침에 쓸 수 없는 문자가 들어 있어요".into());
    }
    bot.folder = bot.folder.trim().to_string();
    if bot.folder.replace('/', r"\").starts_with(r"\\") {
        return Err("WSL이나 네트워크 폴더는 봇의 작업 폴더로 쓸 수 없어요".into());
    }
    if !bot.folder.is_empty() && !std::path::Path::new(&bot.folder).is_absolute() {
        return Err("작업 폴더를 다시 골라 주세요".into());
    }
    if bot.folder.is_empty() && bot.permission != Permission::Read {
        return Err("폴더 없이 대화만 하는 봇은 '읽기만'으로 정해 주세요".into());
    }
    if bot.permission == Permission::Auto {
        return Err("자동 모드는 대화방에서 정해 주세요".into());
    }
    if bot.agent == BotAgent::Codex && bot.permission == Permission::Ask {
        return Err("Codex 봇은 중간에 물어볼 수 없어요. '읽기만'이나 '폴더 안 수정'을 골라 주세요".into());
    }
    Ok(bot)
}

/// 방 설정 검사. 봇은 있는 것만, 겹치지 않게.
pub fn check_room(name: &str, members: &[String], limit: u32, bots: &[Bot]) -> Result<String, String> {
    let name = name.trim();
    let count = name.chars().count();
    if count == 0 || count > MAX_ROOM_NAME || has_control(name) || name.contains('\n') {
        return Err(format!("방 이름은 1~{MAX_ROOM_NAME}자로 적어 주세요"));
    }
    if members.is_empty() {
        return Err("봇을 하나 이상 골라 주세요".into());
    }
    if members.len() > MAX_MEMBERS {
        return Err(format!("한 방에는 봇을 {MAX_MEMBERS}개까지 넣을 수 있어요"));
    }
    if members.iter().any(|m| !bots.iter().any(|b| &b.id == m)) {
        return Err("지워진 봇이 들어 있어요. 다시 골라 주세요".into());
    }
    if members.iter().collect::<std::collections::HashSet<_>>().len() != members.len() {
        return Err("같은 봇을 두 번 넣을 수 없어요".into());
    }
    if !LIMITS.contains(&limit) {
        return Err("봇끼리 이어서 답하는 횟수는 2~20번이에요".into());
    }
    Ok(name.to_string())
}

pub fn check_text(text: &str) -> Result<String, String> {
    let text = text.replace("\r\n", "\n");
    let text = text.trim();
    if text.is_empty() {
        return Err("보낼 글을 적어 주세요".into());
    }
    if text.chars().count() > MAX_TEXT {
        return Err(format!("한 번에 {MAX_TEXT}자까지 보낼 수 있어요"));
    }
    Ok(text.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn bot(id: &str, name: &str) -> Bot {
        Bot { id: id.into(), name: name.into(), color: 0, agent: BotAgent::Claude, model: String::new(), skills: vec![], rules: String::new(), folder: String::new(), permission: Permission::Read }
    }

    #[test]
    fn a_bot_needs_a_callable_unique_name() {
        let others = [bot("a", "검토관")];
        assert_eq!(check_bot(bot("", " 구현이 "), &others).unwrap().name, "구현이");
        for bad in ["", "검 토", "@검토", "모두", "열세글자가넘어가는이름이에요", "검토관"] {
            assert!(check_bot(bot("", bad), &others).is_err(), "{bad}");
        }
        assert!(check_bot(bot("a", "검토관"), &others).is_ok(), "자기 이름은 그대로 저장된다");
    }

    #[test]
    fn a_bot_cannot_get_more_permission_than_its_agent_or_folder_allows() {
        let with = |agent, permission, folder: &str| check_bot(Bot { agent, permission, folder: folder.into(), ..bot("", "봇") }, &[]);
        assert!(with(BotAgent::Codex, Permission::Ask, r"C:\w").is_err());
        assert!(with(BotAgent::Codex, Permission::Edit, r"C:\w").is_ok());
        assert!(with(BotAgent::Claude, Permission::Edit, "").is_err());
        assert!(with(BotAgent::Claude, Permission::Read, "").is_ok());
        assert!(with(BotAgent::Claude, Permission::Read, r"\\wsl$\Ubuntu\home").is_err());
        assert!(with(BotAgent::Claude, Permission::Read, "work").is_err());
    }

    #[test]
    fn a_room_mode_never_lifts_a_read_only_bot() {
        let with = |agent, permission| Bot { agent, permission, ..bot("a", "봇") };
        let (claude, codex) = (with(BotAgent::Claude, Permission::Ask), with(BotAgent::Codex, Permission::Edit));
        let all = [Some(Access::Ask), Some(Access::Edit), Some(Access::Plan), Some(Access::Auto), None];
        assert_eq!(all.map(|a| allowed(&claude, a)), [Permission::Ask, Permission::Edit, Permission::Read, Permission::Auto, Permission::Ask]);
        assert_eq!(all.map(|a| allowed(&codex, a)), [Permission::Read, Permission::Edit, Permission::Read, Permission::Edit, Permission::Edit]);
        assert!(all.iter().all(|a| allowed(&with(BotAgent::Claude, Permission::Read), *a) == Permission::Read));
        assert!(check_bot(Bot { folder: r"C:\w".into(), ..with(BotAgent::Claude, Permission::Auto) }, &[]).is_err());
    }

    #[test]
    fn long_or_unsafe_settings_are_refused() {
        assert!(check_bot(Bot { rules: "가".repeat(MAX_RULES + 1), ..bot("", "봇") }, &[]).is_err());
        assert!(check_bot(Bot { rules: "a\u{1b}[31m".into(), ..bot("", "봇") }, &[]).is_err());
        assert!(check_bot(Bot { skills: vec!["../x".into()], ..bot("", "봇") }, &[]).is_err());
        assert!(check_bot(Bot { model: "--dangerously".into(), ..bot("", "봇") }, &[]).is_err());
    }

    #[test]
    fn a_room_holds_existing_bots_once_each() {
        let bots = [bot("a", "하나"), bot("b", "둘")];
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(check_room(" 팀 ", &ids(&["a", "b"]), 6, &bots).unwrap(), "팀");
        assert!(check_room("팀", &ids(&[]), 6, &bots).is_err());
        assert!(check_room("팀", &ids(&["a", "a"]), 6, &bots).is_err());
        assert!(check_room("팀", &ids(&["x"]), 6, &bots).is_err());
        assert!(check_room("팀", &ids(&["a"]), 21, &bots).is_err());
        assert!(check_room("", &ids(&["a"]), 6, &bots).is_err());
    }
}
