//! 세션 출력(ANSI 포함 바이트)을 사람이 읽는 화면 글자로 바꾼다.

/// 0이면 파서를 만들 수 없으므로 최소 크기로 보정한다.
fn size(n: u16, min: u16) -> std::num::NonZeroU16 {
    std::num::NonZeroU16::new(n.max(min)).expect("min >= 1")
}

/// 줄 오른쪽 공백과 끝의 빈 줄을 지우고 마지막 `last_lines`줄만 합친다.
fn finish(mut lines: Vec<String>, last_lines: usize) -> String {
    for line in &mut lines {
        line.truncate(line.trim_end().len());
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let start = lines.len().saturating_sub(last_lines);
    lines[start..].join("
")
}

/// `bytes`를 `cols`×`rows` 화면에 넣어 현재 화면의 글자를 돌려준다.
/// 줄 오른쪽 공백과 끝의 빈 줄은 지우고, 마지막 `last_lines`줄만 남긴다.
pub fn render(bytes: &[u8], cols: u16, rows: u16, last_lines: usize) -> String {
    let mut parser = vt100::Parser::new(size(rows, 1), size(cols, 2), 0);
    parser.process(bytes);
    // `contents()`는 칸을 끝까지 채운 줄(가로 구분선 등) 다음 줄을 같은 줄로 이어 붙인다(자동 줄바꿈 표시가 남기 때문).
    // 상태 판별이 줄 단위라서 줄마다 따로 읽는다(`render_history`와 같은 방식).
    finish(parser.screen().rows(0, cols.max(2)).collect(), last_lines)
}

/// `render`와 같지만 화면 위로 밀려난 줄(스크롤 기록, 최대 `SCROLLBACK`줄)까지 포함한다.
/// 사람이 결과를 읽을 때(`screen`)만 쓴다. 상태 판별은 현재 화면만 본다.
pub fn render_history(bytes: &[u8], cols: u16, rows: u16, last_lines: usize) -> String {
    let width = cols.max(2);
    let mut parser = vt100::Parser::new(size(rows, 1), size(cols, 2), SCROLLBACK);
    parser.process(bytes);
    let screen = parser.screen_mut();
    screen.set_scrollback(usize::MAX);
    let total = screen.scrollback();
    // 스크롤 위치를 한 줄씩 내리며 맨 윗줄을 모으면 오래된 줄부터 하나씩 얻는다.
    let mut lines: Vec<String> = Vec::with_capacity(total + usize::from(rows));
    for offset in (1..=total).rev() {
        screen.set_scrollback(offset);
        lines.extend(screen.rows(0, width).next());
    }
    screen.set_scrollback(0);
    lines.extend(screen.rows(0, width));
    finish(lines, last_lines)
}

/// 화면 위로 밀려난 줄을 보관하는 최대 줄 수.
pub const SCROLLBACK: usize = 500;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_plain_and_colored_text() {
        let text = render(b"\x1b[31mred\x1b[0m and \x1b[1mbold\x1b[0m\r\nnext", 80, 24, 40);
        assert_eq!(text, "red and bold\nnext");
    }

    #[test]
    fn a_full_width_line_is_not_joined_with_the_next_positioned_line() {
        // 폭 10칸을 꽉 채운 줄 바로 뒤에 글자가 이어진다(자동 줄바꿈). 화면에서는 별개의 줄이다.
        let bytes = b"0123456789next\x1b[3;1Hlast";
        assert_eq!(render(bytes, 10, 5, 40), "0123456789\nnext\nlast");
    }

    #[test]
    fn cursor_overwrite_keeps_only_the_final_text() {
        // 줄 처음으로 돌아가 앞 글자를 덮어쓴다.
        assert_eq!(render(b"abc\rX", 80, 24, 40), "Xbc");
    }

    #[test]
    fn korean_wide_chars_are_not_cut() {
        assert_eq!(render("한글 test\r\n둘째".as_bytes(), 80, 24, 40), "한글 test\n둘째");
    }

    #[test]
    fn limits_to_last_lines() {
        let input: String = (1..=10).map(|n| format!("line{n}\r\n")).collect();
        assert_eq!(render(input.as_bytes(), 80, 24, 3), "line8\nline9\nline10");
    }

    #[test]
    fn empty_input_is_empty_string() {
        assert_eq!(render(b"", 80, 24, 40), "");
    }

    fn numbered(n: usize) -> String {
        (1..=n).map(|i| format!("line{i}\r\n")).collect()
    }

    #[test]
    fn history_includes_lines_scrolled_off_the_visible_screen() {
        let input = numbered(40);
        // 화면 5줄짜리: 현재 화면만 보면 마지막 몇 줄뿐이다.
        let visible = render(input.as_bytes(), 80, 5, 200);
        assert!(visible.lines().count() <= 5, "{visible}");
        let history = render_history(input.as_bytes(), 80, 5, 200);
        let lines: Vec<&str> = history.lines().collect();
        assert_eq!(lines.first(), Some(&"line1"));
        assert_eq!(lines.last(), Some(&"line40"));
        assert_eq!(lines.len(), 40, "빠지거나 겹친 줄이 없다");
        // 마지막 N줄만.
        assert_eq!(render_history(input.as_bytes(), 80, 5, 3), "line38\nline39\nline40");
    }

    #[test]
    fn history_without_scrolling_equals_the_visible_screen() {
        assert_eq!(render_history(b"a\r\nb", 80, 24, 40), render(b"a\r\nb", 80, 24, 40));
        assert_eq!(render_history(b"", 80, 24, 40), "");
    }

    #[test]
    fn history_is_capped_to_the_scrollback_size() {
        let input = numbered(SCROLLBACK + 100);
        let lines = render_history(input.as_bytes(), 80, 5, usize::MAX);
        assert!(lines.lines().count() <= SCROLLBACK + 5);
        assert!(lines.ends_with(&format!("line{}", SCROLLBACK + 100)));
    }

    /// 에이전트 TUI는 커서를 옮겨 같은 자리를 다시 그린다. 마지막 화면만 남아야 한다.
    #[test]
    fn cursor_addressed_redraw_keeps_only_the_final_screen() {
        let bytes = b"old line\r\nsecond\x1b[2J\x1b[Hnew\x1b[3;1Hthird";
        assert_eq!(render(bytes, 80, 24, 40), "new\n\nthird");
    }

    /// 폭이 2칸인 한글 위에 좁은 글자를 덮어쓰기.
    #[test]
    fn narrow_text_overwrites_a_wide_char_cell_by_cell() {
        assert_eq!(render("한글\rab".as_bytes(), 80, 24, 40), "ab글");
    }

    #[test]
    fn trailing_blank_lines_and_spaces_are_trimmed() {
        assert_eq!(render(b"a   \r\n\r\n\r\n", 80, 24, 40), "a");
    }
}
