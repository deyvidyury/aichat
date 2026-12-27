/// Text plus a cursor kept on a char boundary. Shared by the emacs and vi
/// handlers; knows nothing about the terminal.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Buffer {
    text: String,
    cursor: usize,
}

pub(crate) fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub(crate) fn prev_char_boundary(text: &str, pos: usize) -> usize {
    if pos == 0 {
        0
    } else {
        text[..pos]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }
}

pub(crate) fn next_char_boundary(text: &str, pos: usize) -> usize {
    match text[pos..].chars().next() {
        Some(c) => pos + c.len_utf8(),
        None => pos,
    }
}

/// Byte offset of char-column `col` in `line`, clamped to the line end.
fn byte_col(line: &str, col: usize) -> usize {
    line.char_indices()
        .nth(col)
        .map(|(i, _)| i)
        .unwrap_or(line.len())
}

/// Start of the word before `pos` (skips non-word chars, then word chars).
pub(crate) fn word_start_before(text: &str, mut pos: usize) -> usize {
    while let Some(c) = text[..pos].chars().next_back() {
        if is_word_char(c) {
            break;
        }
        pos -= c.len_utf8();
    }
    while let Some(c) = text[..pos].chars().next_back() {
        if !is_word_char(c) {
            break;
        }
        pos -= c.len_utf8();
    }
    pos
}

/// Position after the next word (skips non-word chars, then word chars).
pub(crate) fn word_end_after(text: &str, mut pos: usize) -> usize {
    while let Some(c) = text[pos..].chars().next() {
        if is_word_char(c) {
            break;
        }
        pos += c.len_utf8();
    }
    while let Some(c) = text[pos..].chars().next() {
        if !is_word_char(c) {
            break;
        }
        pos += c.len_utf8();
    }
    pos
}

/// Start of the next word after the current one (vi `w`).
pub(crate) fn next_word_start(text: &str, mut pos: usize) -> usize {
    while let Some(c) = text[pos..].chars().next() {
        if !is_word_char(c) {
            break;
        }
        pos += c.len_utf8();
    }
    while let Some(c) = text[pos..].chars().next() {
        if is_word_char(c) {
            break;
        }
        pos += c.len_utf8();
    }
    pos
}

fn snap_boundary(text: &str, mut pos: usize) -> usize {
    while pos > 0 && !text.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

impl Buffer {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) fn cursor(&self) -> usize {
        self.cursor
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Replaces the whole text; the cursor goes to the end.
    pub(crate) fn set_text(&mut self, text: String) {
        self.text = text;
        self.cursor = self.text.len();
    }

    pub(crate) fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    /// Moves the cursor to `pos`, clamped to a char boundary in `0..=len`.
    pub(crate) fn move_to(&mut self, pos: usize) {
        self.cursor = snap_boundary(&self.text, pos.min(self.text.len()));
    }

    pub(crate) fn replace_range(&mut self, start: usize, end: usize, insert: &str) {
        if start > end || end > self.text.len() {
            return;
        }
        let start = snap_boundary(&self.text, start);
        let end = snap_boundary(&self.text, end).max(start);
        self.text.replace_range(start..end, insert);
        self.cursor = start + insert.len();
    }

    pub(crate) fn insert_char(&mut self, c: char) {
        self.text.insert(self.cursor, c);
        self.cursor += c.len_utf8();
    }

    pub(crate) fn insert_str(&mut self, s: &str) {
        self.text.insert_str(self.cursor, s);
        self.cursor += s.len();
    }

    pub(crate) fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let prev = prev_char_boundary(&self.text, self.cursor);
        self.text.remove(prev);
        self.cursor = prev;
    }

    pub(crate) fn delete(&mut self) {
        if self.cursor < self.text.len() {
            self.text.remove(self.cursor);
        }
    }

    pub(crate) fn move_left(&mut self) {
        self.cursor = prev_char_boundary(&self.text, self.cursor);
    }

    pub(crate) fn move_right(&mut self) {
        self.cursor = next_char_boundary(&self.text, self.cursor);
    }

    /// Byte range of the logical line containing the cursor (newline excluded).
    pub(crate) fn line_bounds(&self) -> (usize, usize) {
        let start = self.text[..self.cursor]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        let end = self.text[self.cursor..]
            .find('\n')
            .map(|i| self.cursor + i)
            .unwrap_or(self.text.len());
        (start, end)
    }

    /// Char column of the cursor inside its line.
    pub(crate) fn char_column(&self) -> usize {
        let (start, _) = self.line_bounds();
        self.text[start..self.cursor].chars().count()
    }

    pub(crate) fn on_first_line(&self) -> bool {
        self.line_bounds().0 == 0
    }

    pub(crate) fn on_last_line(&self) -> bool {
        self.line_bounds().1 == self.text.len()
    }

    pub(crate) fn move_line_start(&mut self) {
        self.cursor = self.line_bounds().0;
    }

    pub(crate) fn move_line_end(&mut self) {
        self.cursor = self.line_bounds().1;
    }

    /// Moves to the previous line keeping the char column; false at the top.
    pub(crate) fn move_up(&mut self) -> bool {
        let (start, _) = self.line_bounds();
        if start == 0 {
            return false;
        }
        let col = self.char_column();
        let prev_end = start - 1;
        let prev_start = self.text[..prev_end]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        self.cursor = prev_start + byte_col(&self.text[prev_start..prev_end], col);
        true
    }

    /// Moves to the next line keeping the char column; false at the bottom.
    pub(crate) fn move_down(&mut self) -> bool {
        let (_, end) = self.line_bounds();
        if end >= self.text.len() {
            return false;
        }
        let col = self.char_column();
        let next_start = end + 1;
        let next_end = self.text[next_start..]
            .find('\n')
            .map(|i| next_start + i)
            .unwrap_or(self.text.len());
        self.cursor = next_start + byte_col(&self.text[next_start..next_end], col);
        true
    }

    pub(crate) fn move_word_left(&mut self) {
        self.cursor = word_start_before(&self.text, self.cursor);
    }

    pub(crate) fn move_word_right(&mut self) {
        self.cursor = word_end_after(&self.text, self.cursor);
    }

    pub(crate) fn kill_to_line_end(&mut self) {
        let (_, end) = self.line_bounds();
        if self.cursor < end {
            self.replace_range(self.cursor, end, "");
        }
    }

    pub(crate) fn kill_to_line_start(&mut self) {
        let (start, _) = self.line_bounds();
        if self.cursor > start {
            self.replace_range(start, self.cursor, "");
        }
    }

    pub(crate) fn kill_word_back(&mut self) {
        let start = word_start_before(&self.text, self.cursor);
        self.replace_range(start, self.cursor, "");
    }

    pub(crate) fn kill_word_forward(&mut self) {
        let end = word_end_after(&self.text, self.cursor);
        if end > self.cursor {
            self.replace_range(self.cursor, end, "");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn buffer(text: &str) -> Buffer {
        let mut b = Buffer::new();
        b.set_text(text.to_string());
        b
    }

    #[test]
    fn insert_and_backspace_are_unicode_safe() {
        let mut b = Buffer::new();
        for c in "ação".chars() {
            b.insert_char(c);
        }
        assert_eq!(b.text(), "ação");
        assert_eq!(b.cursor(), "ação".len());
        b.backspace();
        b.backspace();
        assert_eq!(b.text(), "aç");
        b.move_left();
        b.insert_char('x');
        assert_eq!(b.text(), "axç");
    }

    #[test]
    fn delete_removes_char_at_cursor() {
        let mut b = buffer("abc");
        b.move_line_start();
        b.delete();
        assert_eq!(b.text(), "bc");
        assert_eq!(b.cursor(), 0);
    }

    #[test]
    fn line_bounds_on_multiline() {
        let mut b = buffer("ab\ncd\nef");
        b.move_line_start();
        assert!(b.move_up());
        assert_eq!(b.cursor(), 3);
        assert_eq!(b.line_bounds(), (3, 5));
        assert!(b.move_up());
        assert_eq!(b.cursor(), 0);
        assert_eq!(b.line_bounds(), (0, 2));
        assert!(!b.move_up());
        assert!(b.move_down());
        assert_eq!(b.line_bounds(), (3, 5));
        b.move_line_end();
        assert!(b.move_down());
        assert_eq!(b.line_bounds(), (6, 8));
        assert!(!b.move_down());
    }

    #[test]
    fn up_down_keep_unicode_column() {
        let mut b = buffer("ação\nx");
        b.move_line_start();
        b.move_to("aç".len());
        assert_eq!(b.char_column(), 2);
        assert!(b.move_down());
        assert_eq!(b.cursor(), "ação\n".len() + "x".len());
    }

    #[test]
    fn word_motions() {
        let text = "foo bar_baz qux";
        assert_eq!(word_start_before(text, text.len()), "foo bar_baz ".len());
        assert_eq!(word_start_before(text, "foo ".len()), 0);
        assert_eq!(word_end_after(text, 0), "foo".len());
        assert_eq!(word_end_after(text, "foo ".len()), "foo bar_baz".len());
        assert_eq!(next_word_start(text, 0), "foo ".len());
        assert_eq!(next_word_start(text, "foo bar".len()), "foo bar_baz ".len());
    }

    #[test]
    fn kills_stay_inside_line() {
        let mut b = buffer("hello world\nnext");
        b.move_to(3);
        b.kill_word_back();
        assert_eq!(b.text(), "lo world\nnext");
        assert_eq!(b.cursor(), 0);

        let mut b = buffer("hello world\nnext");
        b.move_to(5);
        b.kill_word_forward();
        assert_eq!(b.text(), "hello\nnext");

        let mut b = buffer("hello world\nnext");
        b.move_to(5);
        b.kill_to_line_end();
        assert_eq!(b.text(), "hello\nnext");

        let mut b = buffer("hello world\nnext");
        b.move_to(5);
        b.kill_to_line_start();
        assert_eq!(b.text(), " world\nnext");
        assert_eq!(b.cursor(), 0);
    }
}
