//! 에이전트 세션이 지시를 받을 수 있는 상태인지 판별한다.

use super::patterns::{BUSY_MS, CODEX_FOOTER, CODEX_PROMPT_MARK, CODEX_WAITING, CODEX_WORKING};
use crate::agent::Agent;
use crate::events::Live;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentState {
    Idle,
    Working,
    Waiting,
    Unknown,
}

/// Claude는 훅 상태를, Codex는 화면 글자를 본다. 근거가 없으면 `Unknown`(보내지 않는다).
pub fn classify(agent: Agent, hook: Option<&Live>, screen: &str, idle_ms: u64) -> AgentState {
    match agent {
        Agent::Claude => match hook {
            Some(Live::Working) => AgentState::Working,
            Some(Live::Waiting { .. }) => AgentState::Waiting,
            Some(Live::Done) => AgentState::Idle,
            // 훅이 없으면 에이전트가 끝나 셸만 남은 것인지 알 수 없다. 보내지 않는다.
            None => AgentState::Unknown,
        },
        Agent::Codex => classify_codex(screen, idle_ms),
        Agent::None | Agent::Custom => AgentState::Unknown,
    }
}

/// 중단된 Claude의 입력창이 비어 있는지: 마지막 입력줄(`❯`)에 글자가 없고 바로 위와 아래가 구분선이어야 한다
/// (여러 줄 글 가운데의 `❯`만 있는 줄과 구별한다).
/// 답변 전에 중단하면 지시가 입력창에 되돌아온다. 안내문과 구별할 수 없으므로 글자가 있으면 비었다고 하지 않는다.
pub fn claude_input_is_empty(screen: &str) -> bool {
    let lines: Vec<&str> = screen.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let rule = |l: &&str| l.chars().all(|c| c == '─');
    lines.iter().rposition(|l| l.starts_with('❯')).is_some_and(|i| {
        lines[i] == "❯" && i > 0 && rule(&lines[i - 1]) && lines.get(i + 1).is_some_and(rule)
    })
}

/// 이 글자 수를 넘는 붙여넣기는 Codex가 입력줄에 접어 보인다(1483자는 그대로 보이고 2000자대는 접혔다).
const COLLAPSED_PASTE_MIN: usize = 1000;

fn quiet_or_busy(idle_ms: u64) -> AgentState {
    if idle_ms < BUSY_MS {
        AgentState::Working
    } else {
        AgentState::Idle
    }
}

/// `› 1. Yes, …`처럼 번호가 붙은 선택 메뉴 줄인지. 입력줄과 달리 사용자가 답해야 하는 질문이다.
fn is_numbered_menu_line(line: &str) -> bool {
    line.trim_start()
        .strip_prefix(CODEX_PROMPT_MARK)
        .map(str::trim_start)
        .is_some_and(|rest| {
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            digits > 0 && rest[digits..].starts_with('.')
        })
}

/// 붙여넣은 글(`text`)의 첫 줄이 입력줄(`›`로 시작하는 줄)에 보이는지. Enter를 보내기 직전에,
/// 우리가 넣은 글이 입력창에 그대로 있고 다른 창이 끼어들지 않았음을 확인하는 데 쓴다.
#[allow(dead_code)]
pub fn draft_is_in_input(screen: &str, text: &str) -> bool {
    draft_is_in_input_checked(screen, text, true)
}

/// 입력줄이 `[Pasted Content N chars]`로 접힌 붙여넣기 표식인지(Codex가 아주 긴 붙여넣기를 이렇게 보인다).
pub fn has_paste_marker(screen: &str) -> bool {
    screen.lines().any(|line| {
        line.trim_start().strip_prefix(CODEX_PROMPT_MARK).is_some_and(|rest| {
            let rest = rest.trim();
            // 좁은 화면에서는 표식이 여러 줄로 나뉘어 `chars]`가 다음 줄에 있을 수 있어 앞부분만 본다.
            // 화면에서는 `› [새 [Pasted Content 1028 chars]`처럼 표식 앞에 글이 붙어 보이기도 한다.
            rest.contains("[Pasted Content ")
        })
    })
}

/// `allow_marker`가 거짓이면 접힌 표식을 우리 글로 보지 않는다. 붙여넣기 **전** 화면에 이미 표식이 있었다면
/// (이전에 남은 입력) 그 표식으로 "우리 글이 들어갔다"고 착각하면 엉뚱한 입력을 제출하게 된다.
pub fn draft_is_in_input_checked(screen: &str, text: &str, allow_marker: bool) -> bool {
    // 첫 줄의 앞부분만 본다(입력줄이 길면 화면 폭에서 넘어가기 때문). 화면이 `·` 같은 기호를 빼고
    // 그리는 경우가 있어 글자·숫자만 비교한다.
    let alnum = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    // Codex는 아주 긴 붙여넣기를 입력줄에 접어 보여 준다. 글 내용이 화면에 없으므로
    // 긴 글(접히는 크기)을 보냈을 때만, 입력줄이 이 표식인 것을 우리 글로 본다.
    if allow_marker && text.chars().count() > COLLAPSED_PASTE_MIN && has_paste_marker(screen) {
        return true;
    }
    let Some(first) = text.lines().map(str::trim).find(|l| !alnum(l).is_empty()) else {
        return false;
    };
    let snippet: String = alnum(first).chars().take(24).collect();
    screen.lines().any(|line| {
        let line = line.trim_start();
        line.strip_prefix(CODEX_PROMPT_MARK)
            .is_some_and(|rest| !is_numbered_menu_line(line) && alnum(rest).contains(&snippet))
    })
}

/// 지금 편집 중인 입력줄: 맨 아래에 있는 `›` 줄(번호 선택 메뉴 제외). 위쪽의 `›` 줄은 이미 제출한 지시 기록이다.
/// 좁은 칸에서 다음 줄로 넘어간 글은 한 줄로 이어 붙인다(빈 줄이나 구분선에서 끝난다).
pub fn current_input_line(screen: &str) -> Option<String> {
    let lines: Vec<&str> = screen.lines().map(str::trim_end).collect();
    let at = lines.iter().rposition(|l| l.trim_start().starts_with(CODEX_PROMPT_MARK) && !is_numbered_menu_line(l))?;
    let mut out = lines[at].to_string();
    for l in lines[at + 1..].iter().map(|l| l.trim()).take_while(|l| !l.is_empty() && !l.chars().all(|c| c == '─')) {
        out.push(' ');
        out.push_str(l);
    }
    Some(out)
}

/// 입력줄에 보내지 못한 인계문(`workflow::handoff_mark`)이 남아 있는지. 그 뒤에 새 글을 붙이면 둘이 함께 제출된다.
/// 사람이 쓰다 만 일반 글은 Codex 안내문과 구별할 수 없어 보지 않는다.
pub fn handoff_in_input(screen: &str) -> bool {
    current_input_line(screen).is_some_and(|l| {
        let line: String = l.chars().filter(|c| !c.is_whitespace()).collect();
        line.split_once("[워크플로").is_some_and(|(_, rest)| rest.contains("인계]"))
    })
}

/// 화면에 사용자가 답해야 하는 질문(승인·신뢰 확인 등)이 떠 있는지. 보낸 직후 재확인에도 쓴다.
pub fn looks_waiting(agent: Agent, screen: &str) -> bool {
    agent == Agent::Codex
        && screen
            .lines()
            .any(|l| CODEX_WAITING.iter().any(|m| line_starts_with(l, m)) || is_numbered_menu_line(l))
}

/// `• Working (5s • esc to interrupt)` 줄이 있는지. 본문 속에 같은 문구가 섞여 있어도(예: 이 문구를 설명하는 답변) 작업 중으로 보지 않는다.
pub fn has_working_line(screen: &str) -> bool {
    screen.lines().any(|l| line_starts_with(l, "Working") && l.contains(CODEX_WORKING))
}

/// 줄이 표식으로 **시작**하는지(앞의 `›`·`•`·번호 같은 기호는 건너뛴다). 대화 본문이나 입력한 글 속에
/// 표식 문구가 섞여 있어도(예: 이 문구를 설명하는 답변) 상태로 오인하지 않기 위해 줄 중간은 보지 않는다.
fn line_starts_with(line: &str, marker: &str) -> bool {
    let rest = line.trim_start().trim_start_matches(|c: char| !c.is_alphanumeric());
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let rest = match rest[digits..].strip_prefix('.') {
        Some(after) if digits > 0 => after.trim_start(),
        _ => rest,
    };
    rest.starts_with(marker)
}

/// tmux 상태줄인지: `<창 번호>:<이름><표시 기호>`로 시작한다(예: `0:codex*`).
fn is_tmux_status_line(line: &str) -> bool {
    let t = line.trim_start();
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && t[digits..].starts_with(':') && t.split_whitespace().next().is_some_and(|w| w.ends_with(['*', '-', '#', 'Z', '!']))
}

fn classify_codex(screen: &str, idle_ms: u64) -> AgentState {
    match codex_screen_state(screen) {
        AgentState::Idle => quiet_or_busy(idle_ms),
        other => other,
    }
}

/// 화면 글자만으로 본 Codex 상태. 입력줄에서 글을 치는 동안의 출력은 작업 중이 아니므로 `Idle`을 그대로 돌려준다
/// (사이드바 표시용; 지시를 보낼 수 있는지는 `classify`가 출력 정지 시간까지 본다).
pub fn codex_screen_state(screen: &str) -> AgentState {
    if looks_waiting(Agent::Codex, screen) {
        return AgentState::Waiting;
    }
    // `• Working (5s • esc to interrupt)`: 줄이 Working으로 시작하고 표식을 담을 때만(본문 속 문구는 제외).
    if has_working_line(screen) {
        return AgentState::Working;
    }
    let has_prompt = screen
        .lines()
        .any(|l| l.trim_start().starts_with(CODEX_PROMPT_MARK));
    // 입력줄이 있어도 마지막 줄이 Codex의 안내가 아니면(셸로 돌아갔거나 모르는 화면) 알 수 없다.
    // tmux 상태줄(`0:codex*  main`)이 맨 아래에 붙는 WSL 세션이 있어 그 줄은 건너뛴다.
    let footer_is_last = screen
        .lines()
        .rev()
        .filter(|l| !l.trim().is_empty())
        .find(|l| !is_tmux_status_line(l))
        .is_some_and(|l| l.contains(CODEX_FOOTER));
    if !has_prompt || !footer_is_last {
        return AgentState::Unknown;
    }
    AgentState::Idle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_input_is_empty_only_when_the_input_line_has_no_text() {
        let ok = claude_input_is_empty;
        assert!(ok("∷ Interrupted · What should Claude do instead?\n────\n❯ \n────\n  auto mode"));
        assert!(!ok("∷ Interrupted · What should Claude do instead?\n────\n❯ 쓰던 글\n────\n  auto mode"));
        assert!(!ok("Claude Code\n────\n❯ 되돌아온 지시\n────\n  auto mode"));
        assert!(!ok("────\n❯\n  둘째 줄\n────"), "여러 줄 글");
        assert!(!ok("────\n❯ 쓰던 글\n  ❯\n────"), "여러 줄 글의 마지막 줄이 기호뿐");
        assert!(!ok("$ "));
    }

    #[test]
    fn body_text_mentioning_the_working_marker_is_not_a_working_line() {
        let body = "• 원인: 화면에 esc to interrupt 문구가 남으면 작업 중으로 본다\n› [Pasted Content 1192 chars]\n";
        assert!(!has_working_line(body));
        assert!(draft_is_in_input_checked(body, &"가".repeat(1192), true));
        assert!(has_paste_marker("› [새 [Pasted Content 1028 chars]\n"));
        assert!(has_working_line("• Working (5s • esc to interrupt)\n"));
    }

    /// Codex는 아주 긴 붙여넣기를 입력창에 `[Pasted Content N chars]`로 접어 보여 준다(글 내용은 보이지 않는다).
    #[test]
    fn a_collapsed_long_paste_placeholder_counts_as_our_draft() {
        let screen = "• You have 2 usage limit resets available.\n› [Pasted Content 2662 chars]\n  GPT-6.2-Sol medium · C:\\work\n  ← for agents";
        let long = "가나다라 ".repeat(400);
        assert!(draft_is_in_input(screen, &long));
        // 짧은 글이 이렇게 접힐 리 없으므로, 이전에 남은 표식으로 보고 인정하지 않는다.
        assert!(!draft_is_in_input(screen, "짧은 지시"));
        // 입력줄이 아닌 곳의 같은 글자는 인정하지 않는다.
        let quoted = "  [Pasted Content 2662 chars]\n  GPT-6.2-Sol medium";
        assert!(!draft_is_in_input(quoted, &long));
    }

    /// 실제 Codex에 1000자가 넘는 한 줄 지시를 붙여넣은 직후의 화면(scripts/e2e/send-long.sh로 얻음).
    /// 이 화면에서도 "입력창에 우리가 넣은 글이 그대로 있음"으로 알아봐야 Enter를 보낸다.
    #[test]
    fn a_long_one_line_draft_pasted_into_real_codex_is_recognized() {
        let screen = include_str!("testdata/codex-long-draft-screen.txt");
        let text = include_str!("testdata/codex-long-draft-text.txt");
        assert!(!screen.contains(CODEX_WORKING), "작업 중 표식이 보이면 안 됨");
        assert!(!looks_waiting(Agent::Codex, screen), "승인 질문으로 오인하면 안 됨");
        assert!(draft_is_in_input(screen, text), "입력창의 글을 알아봐야 함");
    }

    /// 실제 Codex 0.172.0 화면에서 옮긴 글자.
    const IDLE: &str = "\
>_ OpenAI Codex (v0.172.0)
   ~\\AppData\\Local\\Temp\\lmux-e2e\\codex-probe\\work

To get started, describe a task or try one of these commands:

/init - create an AGENTS.md file with instructions for Codex
/status - show current session configuration

› Ask Codex to do anything

GPT-6.2-Sol medium · ~\\AppData\\Local\\Temp\\lmux-e2e\\codex-probe\\work
← for agents · ? for shortcuts";

    const WORKING: &str = "\
› Create a file named probe.txt in the current directory containing the word hi.

• Working (5s • esc to interrupt)

› Ask Codex to do anything

GPT-6.2-Sol medium · ~\\AppData\\Local\\Temp\\lmux-e2e\\codex-probe\\work";

    const APPROVAL: &str = "\
• Running Set-Content -LiteralPath 'probe.txt' -Value 'hi' -NoNewline

Would you like to run the following command?

Environment: local

$ Set-Content -LiteralPath 'probe.txt' -Value 'hi' -NoNewline

› 1. Yes, proceed (y)
  2. Yes, and don't ask again for commands that start with `Set-Content` (p)
  3. No, and tell Codex what to do differently (esc)

Press enter to confirm or esc to cancel";

    const QUIET: u64 = 10_000;

    /// 실제 Codex 0.172.0: 지시를 붙여넣은 직후 화면(입력줄에 글이 있고 안내가 모델·폴더 줄로 바뀐다).
    const PASTED: &str = "\
› Reply with just the word pong. Do not use any tools.

  GPT-6.2-Sol medium · ~\\AppData\\Local\\Temp\\lmux-e2e\\control-real\\work";

    #[test]
    fn the_pasted_draft_is_recognized_in_the_real_codex_input_line() {
        assert!(draft_is_in_input(PASTED, "Reply with just the word pong. Do not use any tools."));
        // 여러 줄 지시는 첫 줄로 확인한다.
        assert!(draft_is_in_input(PASTED, "Reply with just the word pong. Do not use any tools.\n두 번째 줄"));
    }

    /// 실제 화면은 `·` 같은 기호를 빼고 그린 적이 있다(2026-12-01 확인). 글자·숫자만 비교한다.
    #[test]
    fn symbols_dropped_by_the_screen_do_not_hide_the_draft() {
        let screen = "› [읽기 전용 검증 요청  파일 수정git 명령 금지] 저장소 확인해 줘\n\n  GPT-6.2-Sol medium · ~/work";
        assert!(draft_is_in_input(screen, "[읽기 전용 검증 요청 · 파일 수정·git 명령 금지] 저장소 확인해 줘"));
        assert!(!draft_is_in_input(screen, "[쓰기 전용 검증 요청 · 파일 수정·git 명령 금지] 저장소 확인해 줘"));
        assert!(!draft_is_in_input(screen, "···"), "기호뿐인 지시는 확인할 수 없다");
    }

    #[test]
    fn a_different_or_missing_draft_is_not_recognized() {
        assert!(!draft_is_in_input(PASTED, "전혀 다른 지시"));
        assert!(!draft_is_in_input(IDLE, "Reply with just the word pong"), "안내문만 있는 입력줄");
        assert!(!draft_is_in_input("모르는 화면", "Reply"));
        assert!(!draft_is_in_input(APPROVAL, "Yes, proceed"), "선택 메뉴 줄은 입력줄이 아니다");
        assert!(!draft_is_in_input(PASTED, "   \n"));
    }

    #[test]
    fn only_the_bottom_prompt_line_is_the_current_input() {
        let screen = "› 이미 제출한 지시\n\n• 답변\n\n› 사람이 새로 쓰는 글\n\n  ? for shortcuts";
        assert_eq!(current_input_line(screen).as_deref(), Some("› 사람이 새로 쓰는 글"));
        assert!(!draft_is_in_input(&current_input_line(screen).unwrap(), "이미 제출한 지시"));
        assert_eq!(current_input_line(APPROVAL), None, "선택 메뉴는 입력줄이 아니다");
        // 좁은 칸: 넘어간 줄까지 이어 비교하고, 구분선 아래 안내는 섞지 않는다.
        let text = "[워크플로 1단계 → 2단계 인계] 로그인 오류를 고쳐 주세요";
        let narrow = "────\n› [워크플로 1단계 → 2단계 인계]\n  로그인 오류를\n  고쳐 주세요\n────\n  ? for shortcuts";
        assert!(draft_is_in_input(&current_input_line(narrow).unwrap(), text));
        assert!(!current_input_line(narrow).unwrap().contains("shortcuts"));
        assert!(handoff_in_input(narrow));
        assert!(handoff_in_input("› [워크플로 1단계 →\n  2단계 인계] 고쳐 주세요"));
        assert!(!handoff_in_input("› [워크플로 1단계 → 2단계 인계] 이미 제출\n\n› Ask Codex to do anything"), "제출한 기록은 보지 않는다");
    }

    #[test]
    fn codex_approval_screen_is_waiting() {
        assert_eq!(classify(Agent::Codex, None, APPROVAL, QUIET), AgentState::Waiting);
    }

    #[test]
    fn codex_working_line_is_working() {
        assert_eq!(classify(Agent::Codex, None, WORKING, QUIET), AgentState::Working);
    }

    #[test]
    fn codex_idle_prompt_is_idle() {
        assert_eq!(classify(Agent::Codex, None, IDLE, QUIET), AgentState::Idle);
    }

    /// 사이드바 점은 화면 글자만 본다: 입력줄에서 글을 치는 동안(출력이 계속 나와도)은 작업 중이 아니다.
    #[test]
    fn sidebar_state_reads_only_the_screen() {
        assert_eq!(codex_screen_state(WORKING), AgentState::Working);
        assert_eq!(codex_screen_state(APPROVAL), AgentState::Waiting);
        assert_eq!(codex_screen_state(IDLE), AgentState::Idle);
        // 글을 치는 중에는 안내줄이 모델·폴더 줄로 바뀌어 알 수 없다: 이전 표시를 그대로 둔다(작업 중으로 바뀌지 않는다).
        assert_eq!(codex_screen_state(PASTED), AgentState::Unknown);
        assert_eq!(codex_screen_state("셸 화면"), AgentState::Unknown);
        // 지시를 보낼 수 있는지는 출력 정지 시간까지 본다(기존 동작 그대로).
        assert_eq!(classify(Agent::Codex, None, IDLE, 500), AgentState::Working);
    }

    #[test]
    fn codex_just_finished_is_working_within_busy_ms() {
        // 표식은 없고 입력줄만 있지만 방금까지 출력이 있었다.
        assert_eq!(classify(Agent::Codex, None, IDLE, 500), AgentState::Working);
    }

    #[test]
    fn codex_prompt_after_busy_ms_is_idle() {
        assert_eq!(classify(Agent::Codex, None, IDLE, BUSY_MS), AgentState::Idle);
    }

    #[test]
    fn codex_without_any_marker_is_unknown() {
        assert_eq!(classify(Agent::Codex, None, "빈 화면", QUIET), AgentState::Unknown);
        assert_eq!(classify(Agent::Codex, None, "", QUIET), AgentState::Unknown);
    }

    #[test]
    fn waiting_wins_over_working_when_both_are_visible() {
        let both = format!("{WORKING}\n{APPROVAL}");
        assert_eq!(classify(Agent::Codex, None, &both, QUIET), AgentState::Waiting);
    }

    #[test]
    fn claude_hook_states_map_directly() {
        let ask = Live::Waiting { request: "r".into() };
        assert_eq!(classify(Agent::Claude, Some(&Live::Working), "", 0), AgentState::Working);
        assert_eq!(classify(Agent::Claude, Some(&ask), "", QUIET), AgentState::Waiting);
        // 완료는 화면과 출력 시간에 상관없이 대기.
        assert_eq!(classify(Agent::Claude, Some(&Live::Done), "", 0), AgentState::Idle);
    }

    /// Claude가 끝나도 바깥 셸은 살아 있다. 훅이 없으면 지금 에이전트가 입력을 받는지 알 수 없다.
    #[test]
    fn claude_without_a_hook_is_unknown() {
        assert_eq!(classify(Agent::Claude, None, "", 100), AgentState::Unknown);
        assert_eq!(classify(Agent::Claude, None, "", QUIET), AgentState::Unknown);
        assert_eq!(classify(Agent::Claude, None, "PS C:\\work>", QUIET), AgentState::Unknown);
    }

    /// Codex가 끝나면 화면에 이전 입력줄이 남은 채 셸 프롬프트가 이어진다.
    #[test]
    fn codex_screen_with_a_shell_prompt_after_it_is_unknown_not_idle() {
        let after_exit = format!("{IDLE}\nPS C:\\work>");
        assert_eq!(classify(Agent::Codex, None, &after_exit, QUIET), AgentState::Unknown);
    }

    #[test]
    fn codex_prompt_without_the_footer_as_last_line_is_unknown() {
        let no_footer = "› Ask Codex to do anything\n\n다른 내용";
        assert_eq!(classify(Agent::Codex, None, no_footer, QUIET), AgentState::Unknown);
    }

    /// 신뢰 확인 같은 번호 선택 메뉴도 `›`로 시작한다. 입력줄이 아니라 사용자가 답할 질문이다.
    #[test]
    fn numbered_selection_menus_are_waiting() {
        let trust = "Do you trust the contents of this directory?\n\n› 1. Yes, continue\n  2. No, quit\n\nPress enter to continue";
        assert_eq!(classify(Agent::Codex, None, trust, QUIET), AgentState::Waiting);
        let menu_without_footer_text = "› 2. 어떤 선택지\n  3. 다른 선택지";
        assert_eq!(classify(Agent::Codex, None, menu_without_footer_text, QUIET), AgentState::Waiting);
    }

    #[test]
    fn other_agents_are_never_controllable() {
        assert_eq!(classify(Agent::None, None, IDLE, QUIET), AgentState::Unknown);
        assert_eq!(classify(Agent::Custom, None, IDLE, QUIET), AgentState::Unknown);
    }
    #[test]
    fn marker_words_inside_prose_are_not_a_state() {
        let prose = "  3. 중간 — 사용자 입력에 Yes, proceed (y) 또는 esc to interrupt가 보이면 오인합니다.\n› Ask Codex to do anything\n  ← for agents · ? for shortcuts\n";
        assert_eq!(codex_screen_state(prose), AgentState::Idle);
        assert_eq!(codex_screen_state("• Working (5s • esc to interrupt)\n› x\n  ? for shortcuts\n"), AgentState::Working);
        assert_eq!(codex_screen_state("  Press enter to confirm or esc to cancel\n"), AgentState::Waiting);
        assert_eq!(codex_screen_state("› 1. Yes, proceed (y)\n  2. No\n"), AgentState::Waiting);
    }
}

#[cfg(test)]
mod tmux_tests {
    use super::*;

    /// 실제 Codex 0.174.0을 tmux(상태줄 켬)에 띄우고 `tmux attach` 출력 바이트를 캡처한 것(107x40).
    #[test]
    fn codex_0174_under_tmux_status_bar_is_idle() {
        let bytes = include_bytes!("testdata/codex-0174-tmux-attach.bin");
        let screen = crate::control::screen::render(bytes, 107, 40, 60);
        assert!(screen.contains("0:codex*"), "상태줄이 화면에 있어야 이 시험이 의미 있음");
        assert_eq!(codex_screen_state(&screen), AgentState::Idle);
    }

    #[test]
    fn a_shell_after_codex_exit_is_still_unknown() {
        let s = "› Ask Codex to do anything\n  ← for agents · ? for shortcuts\n$ ls";
        assert_eq!(codex_screen_state(s), AgentState::Unknown);
        assert!(!is_tmux_status_line("2024:x"));
    }

    /// 실제 앱의 s62 화면(107x38): 구분선이 칸을 꽉 채워 `contents()`가 줄을 이어 붙이던 때 Unknown이었다.
    #[test]
    fn full_width_rules_do_not_hide_the_prompt_line() {
        let rule = "─".repeat(107);
        // 구분선이 칸을 꽉 채우고, 바로 이어서 입력줄·구분선·상태줄이 자동 줄바꿈으로 그려진다.
        let mut b = format!("\x1b[34;1H{rule}› Ask Codex to do anything").into_bytes();
        b.extend_from_slice(format!("\x1b[36;1H{rule}GPT-6.2-Sol default · /mnt/d/dev/lmux").as_bytes());
        b.extend_from_slice("\x1b[38;3H← for agents · ? for shortcuts".as_bytes());
        let screen = crate::control::screen::render(&b, 107, 38, 60);
        assert_eq!(codex_screen_state(&screen), AgentState::Idle, "{screen}");
    }
}
