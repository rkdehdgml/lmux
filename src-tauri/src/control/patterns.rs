//! 에이전트 화면에서 상태를 알아보는 표식 글자. 에이전트 버전이 바뀌면 여기만 고친다.
//! 출처: 실제 Codex 0.172.0 화면(2026-12-01, 설계서 11절).

/// 승인 대기 표식. 하나라도 보이면 `waiting`.
pub const CODEX_WAITING: &[&str] = &[
    "Press enter to confirm or esc to cancel",
    "Yes, proceed (y)",
];

/// 작업 중 표식(`Working (5s • esc to interrupt)` 줄).
pub const CODEX_WORKING: &str = "esc to interrupt";

/// 입력줄은 `›`로 시작한다(안내문 `Ask Codex to do anything` 또는 입력 중인 글).
pub const CODEX_PROMPT_MARK: char = '›';

/// 입력줄 아래 마지막 줄에 보이는 안내(`← for agents · ? for shortcuts`). 이것이 화면 맨 아래에 있어야
/// "Codex가 입력을 기다리는 화면"이다. 에이전트가 끝나 셸 프롬프트가 이어지면 마지막 줄이 달라진다.
pub const CODEX_FOOTER: &str = "? for shortcuts";

/// 표식이 없어도 마지막 출력이 이 시간(ms) 안이면 방금 끝났거나 그리는 중으로 본다.
pub const BUSY_MS: u64 = 3000;
