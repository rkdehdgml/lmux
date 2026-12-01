//! 다른 세션에 보낼 지시 텍스트의 검증과 전송 바이트.

/// 지시 최대 크기(바이트).
pub const MAX_TEXT: usize = 16 * 1024;
/// 붙여넣기 뒤 Enter를 보내기까지 기다리는 시간(ms). 여러 줄 지시가 중간에 실행되지 않게 한다.
pub const ENTER_DELAY_MS: u64 = 300;

/// 보내도 되는 텍스트로 정리한다. CRLF는 LF로 바꾸고 끝의 개행은 지운다.
/// 비었거나, 16KiB를 넘거나, 개행·탭 외의 제어 문자(ESC 포함, 홀로 있는 CR 포함)가 있으면 거절한다.
pub fn sanitize(text: &str) -> Result<String, String> {
    let text = text.replace("\r\n", "\n");
    let text = text.trim_end_matches('\n');
    if text.trim().is_empty() {
        return Err("보낼 내용이 비었어요".into());
    }
    if text.len() > MAX_TEXT {
        return Err(format!("지시는 {MAX_TEXT}바이트(16KiB)까지 보낼 수 있어요"));
    }
    if text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err("제어 문자(ESC 등)가 들어 있는 지시는 보낼 수 없어요".into());
    }
    Ok(text.into())
}

/// 붙여넣기 괄호 모드면 `ESC[200~ … ESC[201~`로 감싼 바이트, 아니면 텍스트 그대로.
pub fn payload(text: &str, bracketed: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 12);
    if bracketed {
        out.extend_from_slice(b"\x1b[200~");
    }
    out.extend_from_slice(text.as_bytes());
    if bracketed {
        out.extend_from_slice(b"\x1b[201~");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_escape_and_control_chars() {
        for bad in ["a\x1b[31mb", "x\x07", "nul\0", "del\x7f", "c1\u{9b}"] {
            assert!(sanitize(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn accepts_korean_emoji_newline_and_tab() {
        assert_eq!(sanitize("검증해 줘 🙂\n\t두 번째 줄").unwrap(), "검증해 줘 🙂\n\t두 번째 줄");
    }

    #[test]
    fn rejects_over_16kib_but_accepts_exactly_16kib() {
        assert!(sanitize(&"a".repeat(MAX_TEXT)).is_ok());
        assert!(sanitize(&"a".repeat(MAX_TEXT + 1)).is_err());
        // 바이트 기준이라 한글은 글자 수보다 먼저 넘는다.
        assert!(sanitize(&"가".repeat(MAX_TEXT / 3 + 1)).is_err());
    }

    #[test]
    fn rejects_empty_and_whitespace_only() {
        for bad in ["", "   ", "\n\n", "\t \n"] {
            assert!(sanitize(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn strips_trailing_newlines_only() {
        assert_eq!(sanitize("hi\n\n").unwrap(), "hi");
        assert_eq!(sanitize("  hi  \n").unwrap(), "  hi  ");
    }

    #[test]
    fn crlf_is_normalized_but_a_lone_cr_is_rejected() {
        assert_eq!(sanitize("a\r\nb").unwrap(), "a\nb");
        assert!(sanitize("a\rb").is_err());
    }

    #[test]
    fn wraps_in_bracketed_paste_only_when_enabled() {
        assert_eq!(payload("hi", true), b"\x1b[200~hi\x1b[201~");
        assert_eq!(payload("hi", false), b"hi");
    }

    #[test]
    fn payload_is_exact_utf8() {
        assert_eq!(payload("한🙂", false), "한🙂".as_bytes());
        let mut want = b"\x1b[200~".to_vec();
        want.extend_from_slice("한🙂\n둘".as_bytes());
        want.extend_from_slice(b"\x1b[201~");
        assert_eq!(payload("한🙂\n둘", true), want);
    }
}
