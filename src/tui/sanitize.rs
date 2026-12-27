use std::iter::Peekable;
use std::str::Chars;

/// Strips ANSI escape sequences and control characters from text that comes
/// from outside (tool output, file content, names, arguments), keeping `\n`,
/// `\t` and printable Unicode. Color added by the render layer goes on after.
#[cfg_attr(not(test), expect(dead_code))]
pub(crate) fn sanitize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => skip_escape(&mut chars),
            '\u{9b}' => skip_csi(&mut chars),
            '\u{9d}' => skip_string(&mut chars, true),
            '\u{90}' | '\u{98}' | '\u{9e}' | '\u{9f}' => skip_string(&mut chars, false),
            '\n' | '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn skip_escape(chars: &mut Peekable<Chars<'_>>) {
    match chars.peek().copied() {
        Some('[') => {
            chars.next();
            skip_csi(chars);
        }
        Some(']') => {
            chars.next();
            skip_string(chars, true);
        }
        Some('P' | 'X' | '^' | '_') => {
            chars.next();
            skip_string(chars, false);
        }
        Some(c) if ('\x20'..='/').contains(&c) => {
            chars.next();
            while matches!(chars.peek(), Some('\x20'..='/')) {
                chars.next();
            }
            if matches!(chars.peek(), Some('\x30'..='~')) {
                chars.next();
            }
        }
        Some(c) if ('\x30'..='~').contains(&c) => {
            chars.next();
        }
        _ => {}
    }
}

fn skip_csi(chars: &mut Peekable<Chars<'_>>) {
    while matches!(chars.peek(), Some('\x20'..='?')) {
        chars.next();
    }
    if matches!(chars.peek(), Some('\x40'..='~')) {
        chars.next();
    }
}

/// Skips a control string (OSC, DCS, SOS, PM, APC) up to its terminator.
/// Stops before an unescaped newline so an unterminated sequence cannot eat
/// the following lines.
fn skip_string(chars: &mut Peekable<Chars<'_>>, allow_bel: bool) {
    while let Some(&c) = chars.peek() {
        match c {
            '\x07' if allow_bel => {
                chars.next();
                break;
            }
            '\u{9c}' => {
                chars.next();
                break;
            }
            '\x1b' => {
                chars.next();
                if chars.peek() == Some(&'\\') {
                    chars.next();
                    break;
                }
            }
            '\n' => break,
            _ => {
                chars.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn strips_csi_color_and_cursor_sequences() {
        assert_eq!(sanitize("\x1b[31mred\x1b[0m"), "red");
        assert_eq!(sanitize("\x1b[2J\x1b[Hok"), "ok");
    }

    #[test]
    fn strips_osc_terminated_by_bel_and_st() {
        assert_eq!(sanitize("\x1b]0;title\x07after"), "after");
        assert_eq!(
            sanitize("\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\"),
            "link"
        );
    }

    #[test]
    fn strips_dcs_and_other_control_strings() {
        assert_eq!(sanitize("\x1bPq#0\x1b\\text"), "text");
        assert_eq!(sanitize("\x1b_a\x1b\\ok"), "ok");
    }

    #[test]
    fn strips_short_and_charset_escapes() {
        assert_eq!(sanitize("\x1b(Bhello"), "hello");
        assert_eq!(sanitize("\x1b7text\x1b8"), "text");
    }

    #[test]
    fn keeps_newline_tab_and_unicode() {
        assert_eq!(sanitize("a\n\tb"), "a\n\tb");
        assert_eq!(sanitize("ação 🚀 — ok"), "ação 🚀 — ok");
    }

    #[test]
    fn strips_control_characters_including_c1() {
        assert_eq!(sanitize("a\x00b\x07c\rd\x7fe\u{85}f"), "abcdef");
    }

    #[test]
    fn strips_8bit_csi_and_osc() {
        assert_eq!(sanitize("a\u{9b}31mb"), "ab");
        assert_eq!(sanitize("a\u{9d}0;t\u{9c}b"), "ab");
    }

    #[test]
    fn drops_unterminated_escapes() {
        assert_eq!(sanitize("abc\x1b["), "abc");
        assert_eq!(sanitize("abc\x1b"), "abc");
        assert_eq!(sanitize("a\x1b]0;title"), "a");
    }

    #[test]
    fn unterminated_escape_does_not_eat_newline() {
        assert_eq!(sanitize("a\x1b\nb"), "a\nb");
        assert_eq!(sanitize("a\x1b]0;title\nb"), "a\nb");
    }

    #[test]
    fn plain_text_is_unchanged() {
        assert_eq!(sanitize("hello world"), "hello world");
    }
}
