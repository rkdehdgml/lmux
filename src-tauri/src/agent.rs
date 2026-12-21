//! 세션에서 실행할 에이전트 명령 한 줄. 셸이 뜬 뒤 그 줄을 입력한다.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    #[default]
    None,
    Claude,
    Codex,
    Custom,
}

/// 인용 규칙이 같은 셸 묶음.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellKind {
    PowerShell,
    Cmd,
    Posix,
}

/// 줄바꿈·탭 같은 문자는 입력하면 키로 동작하므로 공백으로 바꾼다.
fn flatten(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{2028}' | '\u{2029}' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}

/// PowerShell 작은따옴표 문자열. PowerShell은 굽은 작은따옴표도 작은따옴표로 보므로 모두 겹쳐 쓴다.
fn ps_quote(text: &str) -> String {
    let mut text = text.to_string();
    for quote in ['\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'] {
        text = text.replace(quote, &format!("{quote}{quote}"));
    }
    format!("'{text}'")
}

/// 첫 지시를 셸에 한 인수로 넘기는 형태. 넘길 것이 없으면 None.
pub fn argument(kind: ShellKind, prompt: &str) -> Option<String> {
    let mut text = flatten(prompt).trim().to_string();
    // Windows의 네이티브 명령 인수 전달은 큰따옴표와 끝의 역슬래시를 깨뜨린다.
    if kind != ShellKind::Posix {
        text = text.replace('"', "'").replace('%', "％");
        text = text.trim_end_matches('\\').to_string();
    }
    if text.is_empty() {
        return None;
    }
    // 옵션으로 해석되지 않게 한다.
    if text.starts_with('-') {
        text.insert(0, ' ');
    }
    Some(match kind {
        ShellKind::PowerShell => {
            // 공백이 없으면 인용 없이 넘어가 .cmd 셔임에서 &가 명령을 나눈다.
            if !text.contains(' ') {
                text.push(' ');
            }
            ps_quote(&text)
        }
        ShellKind::Cmd => format!("\"{text}\""),
        ShellKind::Posix => format!("'{}'", text.replace('\'', r"'\''")),
    })
}

/// `<flag> <path>` 인수(Claude의 `--settings`·`--append-system-prompt-file`). 경로는 셸 규칙에 맞게 인용한다.
fn path_arg(flag: &str, kind: ShellKind, path: &str) -> String {
    let quoted = match kind {
        ShellKind::PowerShell => ps_quote(path),
        ShellKind::Cmd => format!("\"{}\"", path),
        ShellKind::Posix => format!("'{}'", path.replace('\'', "'\\''")),
    };
    format!("{flag} {quoted}")
}

fn settings_arg(kind: ShellKind, path: &str) -> String {
    path_arg("--settings", kind, path)
}

/// 워크플로 규칙(시스템 지침) 길이 상한(글자 수). Codex는 명령 줄로 전달하므로 줄여 둔다.
pub const MAX_RULES: usize = 2000;

/// 규칙 문구 검사. 줄바꿈(`\n`)만 허용하고(CRLF는 LF로) 그 밖의 제어 문자·`\0`은 거절한다. 빈 문자열은 "규칙 없음".
pub fn check_rules(rules: &str) -> Result<String, String> {
    let text = rules.replace("\r\n", "\n");
    let text = text.trim();
    if text.chars().count() > MAX_RULES {
        return Err(format!("워크플로 규칙은 {MAX_RULES}자까지 넣을 수 있어요"));
    }
    if text.chars().any(|c| (c.is_control() && c != '\n') || matches!(c, '\u{2028}' | '\u{2029}')) {
        return Err("워크플로 규칙에 제어 문자가 들어 있어요".into());
    }
    Ok(text.to_string())
}

/// TOML 기본 문자열(큰따옴표 포함). 따옴표·역슬래시·줄바꿈·제어 문자를 이스케이프한다.
pub fn toml_basic(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Codex `-c developer_instructions=…` 인수. Posix는 TOML 기본 문자열(줄바꿈 `\n` 이스케이프).
/// Windows 셸(PowerShell·cmd)은 큰따옴표가 네이티브 인수 전달에서 깨지므로, 따옴표·줄바꿈 없는 TOML 리터럴 문자열(작은따옴표)로 보낸다.
fn codex_rules_arg(kind: ShellKind, rules: &str) -> Option<String> {
    let value = if kind == ShellKind::Posix {
        format!("developer_instructions={}", toml_basic(rules))
    } else {
        let flat: String = rules
            .chars()
            .map(|c| match c {
                '"' | '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}' | '\u{201c}' | '\u{201d}' => ' ',
                c if c.is_control() => ' ',
                c => c,
            })
            .collect();
        format!("developer_instructions='{}'", flat.trim())
    };
    argument(kind, &value).map(|a| format!("-c {a}"))
}

/// 규칙 인수. Claude는 `rules`가 파일 경로(`--append-system-prompt-file`), Codex는 본문(`-c developer_instructions=…`).
fn rules_args(kind: ShellKind, agent: Agent, rules: Option<&str>) -> Option<String> {
    let rules = rules.filter(|r| !r.trim().is_empty())?;
    match agent {
        Agent::Claude => Some(path_arg("--append-system-prompt-file", kind, rules)),
        Agent::Codex => codex_rules_arg(kind, rules),
        _ => None,
    }
}

/// 모델 문자열 검사: `[A-Za-z0-9._:/-]{1,60}`만 허용한다(셸에 그대로 입력되므로 주입 방지).
/// 맨 앞 `-`는 다음 옵션으로 읽히므로 거절한다. 빈 문자열은 "기본 모델"이라 `None`.
pub fn check_model(model: &str) -> Result<Option<String>, String> {
    let model = model.trim();
    if model.is_empty() {
        return Ok(None);
    }
    let ok = model.chars().count() <= 60
        && !model.starts_with('-')
        && model.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '-'));
    if ok { Ok(Some(model.to_string())) } else { Err("모델 이름이 올바르지 않아요(영문·숫자·. _ : / - 만, 60자까지)".into()) }
}

/// 세션 생성 때의 모델·읽기 전용 지정을 검사한다. 돌려주는 값은 (정규화한 모델, 읽기 전용).
pub fn check_options(agent: Agent, model: Option<&str>, readonly: Option<bool>) -> Result<(String, bool), String> {
    let model = check_model(model.unwrap_or(""))?.unwrap_or_default();
    let readonly = readonly.unwrap_or(false);
    if !model.is_empty() && !matches!(agent, Agent::Claude | Agent::Codex) {
        return Err("모델은 Claude·Codex 세션에만 지정할 수 있어요".into());
    }
    if readonly && agent != Agent::Codex {
        return Err("읽기 전용은 Codex 세션에만 지정할 수 있어요(Claude에는 적용할 수 없어요)".into());
    }
    Ok((model, readonly))
}

/// 모델·읽기 전용 인수(검증을 통과하지 못한 모델은 넣지 않는다).
fn option_args(agent: Agent, model: &str, readonly: bool) -> Vec<String> {
    let mut out = Vec::new();
    let model = check_model(model).ok().flatten();
    match agent {
        Agent::Claude => {
            if let Some(m) = model {
                out.push(format!("--model {m}"));
            }
        }
        Agent::Codex => {
            if let Some(m) = model {
                out.push(format!("-m {m}"));
            }
            if readonly {
                out.push("-s read-only".into());
            }
        }
        _ => {}
    }
    out
}

/// 입력할 명령 줄. 에이전트가 없으면 None.
/// `settings_path`는 Claude일 때만 적용된다. (앱은 `command_line_with`를 쓴다. 이것은 시험용 줄임이다.)
#[cfg(test)]
pub fn command_line(
    kind: ShellKind,
    agent: Agent,
    custom: &str,
    prompt: &str,
    settings_path: Option<&str>,
) -> Option<String> {
    command_line_with(kind, agent, custom, prompt, settings_path, "", false, None)
}

/// `command_line` + 모델(`""`=기본)·읽기 전용(Codex만)·워크플로 규칙(`rules_args` 참고).
#[allow(clippy::too_many_arguments)]
pub fn command_line_with(
    kind: ShellKind,
    agent: Agent,
    custom: &str,
    prompt: &str,
    settings_path: Option<&str>,
    model: &str,
    readonly: bool,
    rules: Option<&str>,
) -> Option<String> {
    let program = match agent {
        Agent::None => return None,
        Agent::Claude => "claude",
        Agent::Codex => "codex",
        // 사용자가 직접 쓴 명령은 그대로 입력한다.
        Agent::Custom => {
            return Some(flatten(custom).trim().to_string()).filter(|c| !c.is_empty());
        }
    };

    let mut parts = vec![program.to_string()];
    parts.extend(option_args(agent, model, readonly));
    if agent == Agent::Claude
        && let Some(path) = settings_path
    {
        parts.push(settings_arg(kind, path));
    }
    parts.extend(rules_args(kind, agent, rules));
    if let Some(arg) = argument(kind, prompt) {
        parts.push(arg);
    }
    Some(guard_cwd(kind, parts.join(" ")))
}

/// cmd는 현재 폴더를 먼저 찾아, 프로젝트에 심은 `claude.cmd`가 대신 실행될 수 있다.
fn guard_cwd(kind: ShellKind, line: String) -> String {
    match kind {
        ShellKind::Cmd => format!("set \"NoDefaultCurrentDirectoryInExePath=1\" & {line}"),
        _ => line,
    }
}

/// 에이전트 세션 ID로 이전 대화를 이어받는 명령 줄. 이어받을 수 없으면 None.
/// ID는 셸에 그대로 입력되므로 영문·숫자·`-`·`_`만 허용한다. (앱은 `resume_line_with`를 쓴다.)
#[cfg(test)]
pub fn resume_line(
    kind: ShellKind,
    agent: Agent,
    id: &str,
    settings_path: Option<&str>,
) -> Option<String> {
    resume_line_with(kind, agent, id, settings_path, "", false, None)
}

/// `resume_line` + 모델·읽기 전용(이어받아도 읽기 전용이 풀리지 않게 한다).
pub fn resume_line_with(
    kind: ShellKind,
    agent: Agent,
    id: &str,
    settings_path: Option<&str>,
    model: &str,
    readonly: bool,
    rules: Option<&str>,
) -> Option<String> {
    let safe = !id.is_empty()
        && !id.starts_with('-')
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !safe {
        return None;
    }
    let opts = option_args(agent, model, readonly).join(" ");
    let line = match agent {
        Agent::Claude => {
            let mut parts = vec![format!("claude --resume {id}")];
            if !opts.is_empty() {
                parts.push(opts);
            }
            if let Some(path) = settings_path {
                parts.push(settings_arg(kind, path));
            }
            parts.extend(rules_args(kind, agent, rules));
            parts.join(" ")
        }
        Agent::Codex => {
            let extra = rules_args(kind, agent, rules).map(|r| format!("{r} ")).unwrap_or_default();
            format!("codex resume {extra}{}{id}", if opts.is_empty() { String::new() } else { format!("{opts} ") })
        }
        Agent::None | Agent::Custom => return None,
    };
    Some(guard_cwd(kind, line))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ShellKind::{Cmd, Posix, PowerShell};

    fn claude(kind: ShellKind, prompt: &str) -> String {
        command_line(kind, Agent::Claude, "", prompt, None).unwrap()
    }

    #[test]
    fn powershell_path_arg_doubles_curly_quotes_too() {
        let a = path_arg("--x", ShellKind::PowerShell, "C:\\a\u{2019}b\\it's.md");
        assert_eq!(a, "--x 'C:\\a\u{2019}\u{2019}b\\it''s.md'");
    }

    #[test]
    fn runs_the_agent_with_no_argument_when_there_is_no_prompt() {
        assert_eq!(command_line(PowerShell, Agent::None, "", "x", None), None);
        assert_eq!(claude(PowerShell, ""), "claude");
        assert_eq!(claude(Posix, " \r\n "), "claude");
        assert_eq!(
            command_line(Cmd, Agent::Codex, "", "", None).as_deref(),
            Some(r#"set "NoDefaultCurrentDirectoryInExePath=1" & codex"#)
        );
    }

    #[test]
    fn quotes_the_prompt_for_each_shell() {
        assert_eq!(
            claude(PowerShell, "it's $(x) done"),
            "claude 'it''s $(x) done'"
        );
        assert_eq!(
            claude(Posix, "it's $(x) done"),
            r"claude 'it'\''s $(x) done'"
        );
        assert_eq!(
            claude(Cmd, "a & b"),
            r#"set "NoDefaultCurrentDirectoryInExePath=1" & claude "a & b""#
        );
    }

    #[test]
    fn doubles_the_curly_quotes_powershell_treats_as_quotes() {
        assert_eq!(
            claude(PowerShell, "a \u{2019}; calc \u{2018}\u{201a}\u{201b}"),
            "claude 'a \u{2019}\u{2019}; calc \u{2018}\u{2018}\u{201a}\u{201a}\u{201b}\u{201b}'"
        );
    }

    #[test]
    fn removes_characters_that_would_act_as_keys_or_break_quoting() {
        assert_eq!(
            claude(Posix, "a\r\nb\tc\u{3}d\u{2028}e"),
            "claude 'a  b c d e'"
        );
        assert_eq!(
            claude(PowerShell, "say \"hi\" now"),
            "claude 'say ''hi'' now'"
        );
        assert_eq!(argument(Cmd, "say \"hi\" now").unwrap(), "\"say 'hi' now\"");
        assert_eq!(argument(Cmd, "%PATH% 50%").unwrap(), "\"％PATH％ 50％\"");
        assert_eq!(claude(PowerShell, "%PATH% x"), "claude '％PATH％ x'");
        assert_eq!(claude(Posix, "50% x"), "claude '50% x'");
    }

    #[test]
    fn keeps_a_prompt_from_becoming_an_option_or_splitting_in_a_cmd_shim() {
        // 공백이 없으면 PowerShell이 인용 없이 넘겨 .cmd 셔임에서 &가 명령을 나눈다.
        assert_eq!(claude(PowerShell, "a&calc"), "claude 'a&calc '");
        assert_eq!(claude(Posix, "--help me"), "claude ' --help me'");
        assert_eq!(claude(PowerShell, r"in C:\dir \\"), r"claude 'in C:\dir '");
    }

    #[test]
    fn types_a_custom_command_as_written() {
        assert_eq!(
            command_line(
                Cmd,
                Agent::Custom,
                "  aider --model \"x\"\n",
                "ignored",
                None
            )
            .as_deref(),
            Some("aider --model \"x\"")
        );
        assert_eq!(command_line(Cmd, Agent::Custom, "  ", "", None), None);
    }

    #[test]
    fn settings_path_added_only_for_claude() {
        let path = r"C:\data\hooks\sess.json";
        // Claude: --settings 추가
        let ps = command_line(PowerShell, Agent::Claude, "", "", Some(path)).unwrap();
        assert!(ps.contains("--settings"), "PowerShell: {ps}");
        // Codex/None: --settings 없음
        let codex = command_line(PowerShell, Agent::Codex, "", "", Some(path)).unwrap();
        assert!(!codex.contains("--settings"), "Codex: {codex}");
        assert_eq!(
            command_line(PowerShell, Agent::None, "", "", Some(path)),
            None
        );
    }

    #[test]
    fn settings_path_quoted_for_each_shell() {
        let path = r"C:\Users\some user\AppData\hooks\s.json";
        // PowerShell: 작은따옴표
        let ps = command_line(PowerShell, Agent::Claude, "", "", Some(path)).unwrap();
        assert!(
            ps.contains(&format!("--settings '{path}'")),
            "PowerShell: {ps}"
        );
        // Cmd: 큰따옴표
        let cmd = command_line(Cmd, Agent::Claude, "", "", Some(path)).unwrap();
        assert!(
            cmd.contains(&format!("--settings \"{path}\"")),
            "Cmd: {cmd}"
        );
        // Posix: 작은따옴표
        let posix = command_line(Posix, Agent::Claude, "", "", Some(path)).unwrap();
        assert!(
            posix.contains(&format!("--settings '{path}'")),
            "Posix: {posix}"
        );
    }

    #[test]
    fn resumes_claude_by_id_keeping_the_hook_settings() {
        let id = "0a1b2c3d-1111-2222-3333-444455556666";
        assert_eq!(
            resume_line(Posix, Agent::Claude, id, Some("/h/s.json")).as_deref(),
            Some("claude --resume 0a1b2c3d-1111-2222-3333-444455556666 --settings '/h/s.json'")
        );
        assert_eq!(
            resume_line(Cmd, Agent::Claude, id, None).as_deref(),
            Some(r#"set "NoDefaultCurrentDirectoryInExePath=1" & claude --resume 0a1b2c3d-1111-2222-3333-444455556666"#)
        );
    }

    #[test]
    fn resumes_codex_by_id() {
        let id = "01a23017-d228-7d13-8c8f-17260bc60320";
        assert_eq!(
            resume_line(PowerShell, Agent::Codex, id, Some("ignored")).as_deref(),
            Some("codex resume 01a23017-d228-7d13-8c8f-17260bc60320")
        );
    }

    #[test]
    fn never_resumes_an_unsafe_id_or_a_non_agent() {
        // 셸에 그대로 입력되므로 ID 모양이 아니면 거부한다.
        for bad in ["", "a b", "x;calc", "$(x)", "a&b", "--help", "a\nb"] {
            assert_eq!(resume_line(PowerShell, Agent::Claude, bad, None), None, "{bad:?}");
        }
        assert_eq!(resume_line(Posix, Agent::None, "abc-123", None), None);
        assert_eq!(resume_line(Posix, Agent::Custom, "abc-123", None), None);
    }

    #[test]
    fn settings_comes_before_prompt_argument() {
        let ps = command_line(
            PowerShell,
            Agent::Claude,
            "",
            "do it",
            Some(r"C:\hooks\s.json"),
        )
        .unwrap();
        let settings_pos = ps.find("--settings").unwrap();
        let prompt_pos = ps.find("do it").unwrap();
        assert!(
            settings_pos < prompt_pos,
            "--settings must come before prompt: {ps}"
        );
    }

    #[test]
    fn model_and_readonly_flags_per_agent() {
        let m = |a, model: &str, ro| command_line_with(Posix, a, "", "go", Some("/s.json"), model, ro, None).unwrap();
        assert_eq!(m(Agent::Claude, "opus", false), "claude --model opus --settings '/s.json' 'go'");
        assert_eq!(m(Agent::Codex, "gpt-5.1:high", true), "codex -m gpt-5.1:high -s read-only 'go'");
        assert_eq!(m(Agent::Codex, "", true), "codex -s read-only 'go'");
        assert_eq!(m(Agent::Codex, "", false), "codex 'go'");
        // 검증 못 한 모델은 입력하지 않는다.
        assert_eq!(m(Agent::Codex, "x;calc", false), "codex 'go'");
        assert_eq!(command_line_with(Posix, Agent::Claude, "", "", None, "", false, None), command_line(Posix, Agent::Claude, "", "", None));
    }

    #[test]
    fn model_validation_is_strict() {
        assert_eq!(check_model("  "), Ok(None));
        assert_eq!(check_model("claude-opus-4.1"), Ok(Some("claude-opus-4.1".into())));
        assert_eq!(check_model("a/b:c_d"), Ok(Some("a/b:c_d".into())));
        for bad in ["a b", "a;b", "$(x)", "a&b", "-x", "a\nb", "한글", "a'b", "a\"b", &"a".repeat(61)] {
            assert!(check_model(bad).is_err(), "{bad:?}");
        }
        assert!(check_model(&"a".repeat(60)).is_ok());
    }

    #[test]
    fn options_rules_readonly_is_codex_only() {
        assert_eq!(check_options(Agent::Codex, Some("m1"), Some(true)), Ok(("m1".into(), true)));
        assert_eq!(check_options(Agent::Claude, None, None), Ok((String::new(), false)));
        assert!(check_options(Agent::Claude, None, Some(true)).is_err());
        assert!(check_options(Agent::Custom, Some("m"), None).is_err());
        assert!(check_options(Agent::None, None, Some(true)).is_err());
        assert!(check_options(Agent::Codex, Some("a b"), None).is_err());
        assert_eq!(check_options(Agent::Claude, Some("sonnet"), Some(false)), Ok(("sonnet".into(), false)));
    }

    #[test]
    fn resume_keeps_model_and_readonly() {
        let id = "01a23017-d228-7d13-8c8f-17260bc60320";
        assert_eq!(
            resume_line_with(Posix, Agent::Codex, id, None, "m1", true, None).as_deref(),
            Some("codex resume -m m1 -s read-only 01a23017-d228-7d13-8c8f-17260bc60320")
        );
        assert_eq!(resume_line_with(Posix, Agent::Claude, id, None, "opus", false, None).as_deref(), Some("claude --resume 01a23017-d228-7d13-8c8f-17260bc60320 --model opus"));
        assert_eq!(resume_line_with(Posix, Agent::Claude, id, Some("/s"), "opus", false, None).as_deref(), Some("claude --resume 01a23017-d228-7d13-8c8f-17260bc60320 --model opus --settings '/s'"));
        assert_eq!(resume_line_with(Posix, Agent::Codex, id, None, "", false, None), resume_line(Posix, Agent::Codex, id, None));
    }

    #[test]
    fn rules_are_checked_for_length_and_control_characters() {
        assert_eq!(check_rules("  "), Ok(String::new()));
        assert_eq!(check_rules(" a\r\nb \n"), Ok("a\nb".into()));
        assert!(check_rules(&"가".repeat(MAX_RULES)).is_ok());
        assert!(check_rules(&"가".repeat(MAX_RULES + 1)).is_err());
        for bad in ["a\0b", "a\x1bb", "a\rb", "a\u{7f}b", "a\u{2028}b", "a\u{85}b"] {
            assert!(check_rules(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn toml_basic_escapes_quotes_backslashes_and_newlines() {
        assert_eq!(toml_basic("a\"b\\c\nd\te"), r#""a\"b\\c\nd\te""#);
        assert_eq!(toml_basic("\u{7f}"), r#""\u007F""#);
        assert_eq!(toml_basic("한글 $X"), "\"한글 $X\"");
    }

    #[test]
    fn claude_gets_the_rules_file_and_codex_gets_developer_instructions() {
        let c = command_line_with(Posix, Agent::Claude, "", "", Some("/s.json"), "", false, Some("/d/wf-rules/s1.md")).unwrap();
        assert_eq!(c, "claude --settings '/s.json' --append-system-prompt-file '/d/wf-rules/s1.md'");
        let x = command_line_with(Posix, Agent::Codex, "", "", None, "", false, Some("규칙 \"$X\"\n둘째 'q'")).unwrap();
        assert_eq!(x, r#"codex -c 'developer_instructions="규칙 \"$X\"\n둘째 '\''q'\''"'"#);
        // 규칙이 없거나 비면 인수가 없다(일반 세션은 그대로)
        for none in [None, Some(""), Some("  ")] {
            assert_eq!(command_line_with(Posix, Agent::Codex, "", "", None, "", false, none).as_deref(), Some("codex"));
        }
        // 에이전트가 아니면 무시
        assert_eq!(command_line_with(Posix, Agent::Custom, "aider", "", None, "", false, Some("x")).as_deref(), Some("aider"));
    }

    #[test]
    fn windows_shells_send_codex_rules_as_a_flat_toml_literal() {
        let r = "한 줄 \"따옴표\"\n둘째 'q' 100%";
        let ps = command_line_with(PowerShell, Agent::Codex, "", "", None, "", false, Some(r)).unwrap();
        assert_eq!(ps, "codex -c 'developer_instructions=''한 줄  따옴표  둘째  q  100％'''");
        let cmd = command_line_with(Cmd, Agent::Codex, "", "", None, "", false, Some(r)).unwrap();
        assert!(cmd.ends_with(r#"-c "developer_instructions='한 줄  따옴표  둘째  q  100％'""#), "{cmd}");
        let claude = command_line_with(PowerShell, Agent::Claude, "", "", None, "", false, Some(r"C:\d\r.md")).unwrap();
        assert_eq!(claude, r"claude --append-system-prompt-file 'C:\d\r.md'");
    }

    #[test]
    fn resume_keeps_the_rules() {
        let id = "01a23017-d228-7d13-8c8f-17260bc60320";
        assert_eq!(
            resume_line_with(Posix, Agent::Claude, id, Some("/s"), "", false, Some("/r.md")).as_deref(),
            Some("claude --resume 01a23017-d228-7d13-8c8f-17260bc60320 --settings '/s' --append-system-prompt-file '/r.md'")
        );
        assert_eq!(
            resume_line_with(Posix, Agent::Codex, id, None, "m1", false, Some("a")).as_deref(),
            Some(r#"codex resume -c 'developer_instructions="a"' -m m1 01a23017-d228-7d13-8c8f-17260bc60320"#)
        );
    }
}
