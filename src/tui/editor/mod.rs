mod buffer;
mod completion;
mod history;
mod layout;

pub(crate) use self::completion::{Completer, Completion, Menu};
pub(crate) use self::history::History;
pub(crate) use self::layout::{char_width, frame};

use self::buffer::{
    next_char_boundary, next_word_start, prev_char_boundary, word_end_after, Buffer,
};

use crate::tui::sanitize::sanitize;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// Which keybinding flavour the editor honours (`keybindings` in config.yaml).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeybindingMode {
    Emacs,
    Vi,
}

impl KeybindingMode {
    pub(crate) fn from_config(value: &str) -> Self {
        if value == "vi" {
            Self::Vi
        } else {
            Self::Emacs
        }
    }
}

/// What the REPL should do after the editor handled a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EditorEvent {
    /// Keep editing.
    Continue,
    /// Message finished: history already updated, buffer cleared.
    Submit(String),
    /// Esc / Ctrl+C on a non-empty input: cancel the current turn.
    Interrupt,
    /// Ctrl+D, or Ctrl+C on an empty input.
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViState {
    Insert,
    Normal,
}

#[derive(Debug, Clone)]
struct Search {
    term: String,
    original: String,
    original_cursor: usize,
    match_index: Option<usize>,
}

/// Line editor state: buffer, cursor, vi/emacs modes, multi-line input,
/// bracketed paste, history and completion menu. Does no terminal I/O; the
/// REPL loop (or the fullscreen TUI) feeds it keys and draws the result.
#[derive(Debug)]
pub(crate) struct Editor {
    buffer: Buffer,
    mode: KeybindingMode,
    vi_state: ViState,
    vi_pending: Option<char>,
    history: History,
    history_pos: Option<usize>,
    draft: String,
    menu: Option<Menu>,
    search: Option<Search>,
}

impl Editor {
    #[cfg(test)]
    pub(crate) fn new(mode: KeybindingMode) -> Self {
        Self::with_history(mode, History::in_memory())
    }

    pub(crate) fn with_history(mode: KeybindingMode, history: History) -> Self {
        Self {
            buffer: Buffer::new(),
            mode,
            vi_state: ViState::Insert,
            vi_pending: None,
            history,
            history_pos: None,
            draft: String::new(),
            menu: None,
            search: None,
        }
    }

    pub(crate) fn buffer(&self) -> &str {
        self.buffer.text()
    }

    pub(crate) fn cursor(&self) -> usize {
        self.buffer.cursor()
    }

    /// True when vi normal mode is active (cursor drawn as a block).
    pub(crate) fn is_vi_normal(&self) -> bool {
        self.mode == KeybindingMode::Vi && self.vi_state == ViState::Normal
    }

    pub(crate) fn menu(&self) -> Option<&Menu> {
        self.menu.as_ref()
    }

    /// Current reverse-search term while Ctrl+R is active.
    pub(crate) fn search_term(&self) -> Option<&str> {
        self.search.as_ref().map(|s| s.term.as_str())
    }

    pub(crate) fn search_failed(&self) -> bool {
        self.search
            .as_ref()
            .is_some_and(|s| s.match_index.is_none())
    }

    pub(crate) fn handle_key(
        &mut self,
        key: KeyEvent,
        completer: &mut dyn Completer,
    ) -> EditorEvent {
        if key.kind == KeyEventKind::Release {
            return EditorEvent::Continue;
        }
        if self.search.is_some() {
            return self.handle_search_key(key);
        }
        if self.menu.is_some() {
            match key.code {
                KeyCode::Tab => {
                    self.menu_next();
                    return EditorEvent::Continue;
                }
                KeyCode::BackTab => {
                    self.menu_prev();
                    return EditorEvent::Continue;
                }
                KeyCode::Enter
                    if !key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::SHIFT) =>
                {
                    self.menu_accept();
                    return EditorEvent::Continue;
                }
                KeyCode::Esc => {
                    self.menu_cancel();
                    return EditorEvent::Continue;
                }
                _ => self.menu_cancel(),
            }
        }
        if self.mode == KeybindingMode::Vi && self.vi_state == ViState::Normal {
            return self.handle_vi_normal_key(key);
        }
        self.handle_insert_key(key, completer)
    }

    /// Bracketed paste: inserted as one block, CRLF/CR become LF and escape
    /// sequences are stripped; nothing is submitted.
    pub(crate) fn handle_paste(&mut self, text: &str) -> EditorEvent {
        self.cancel_overlays();
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = sanitize(&normalized);
        self.with_edit(|b| b.insert_str(&text));
        EditorEvent::Continue
    }

    fn handle_insert_key(&mut self, key: KeyEvent, completer: &mut dyn Completer) -> EditorEvent {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char(c) if ctrl => return self.handle_ctrl_char(c),
            KeyCode::Char(c) if alt => self.handle_alt_char(c),
            KeyCode::Char(c) => self.with_edit(|b| b.insert_char(c)),
            KeyCode::Enter if ctrl || key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.with_edit(|b| b.insert_char('\n'));
            }
            KeyCode::Enter => return self.submit(),
            KeyCode::Backspace if alt => self.with_edit(|b| b.kill_word_back()),
            KeyCode::Backspace => self.with_edit(|b| b.backspace()),
            KeyCode::Delete => self.with_edit(|b| b.delete()),
            KeyCode::Left => self.buffer.move_left(),
            KeyCode::Right => self.buffer.move_right(),
            KeyCode::Up => self.up_or_history(),
            KeyCode::Down => self.down_or_history(),
            KeyCode::Home => self.buffer.move_line_start(),
            KeyCode::End => self.buffer.move_line_end(),
            KeyCode::Tab => return self.complete(completer, true),
            KeyCode::BackTab => return self.complete(completer, false),
            KeyCode::Esc => {
                if self.mode == KeybindingMode::Vi {
                    self.enter_vi_normal();
                    return EditorEvent::Continue;
                }
                return self.interrupt();
            }
            _ => {}
        }
        EditorEvent::Continue
    }

    fn handle_ctrl_char(&mut self, c: char) -> EditorEvent {
        match c.to_ascii_lowercase() {
            'a' => self.buffer.move_line_start(),
            'b' => self.buffer.move_left(),
            'c' => return self.ctrl_c(),
            'd' => return EditorEvent::Exit,
            'e' => self.buffer.move_line_end(),
            'f' => self.buffer.move_right(),
            'h' => self.with_edit(|b| b.backspace()),
            'j' => self.with_edit(|b| b.insert_char('\n')),
            'k' => self.with_edit(|b| b.kill_to_line_end()),
            'n' => self.history_next(),
            'p' => self.history_prev(),
            'r' => self.search_start(),
            'u' => self.with_edit(|b| b.kill_to_line_start()),
            'w' => self.with_edit(|b| b.kill_word_back()),
            _ => {}
        }
        EditorEvent::Continue
    }

    fn handle_alt_char(&mut self, c: char) {
        match c.to_ascii_lowercase() {
            'b' => self.buffer.move_word_left(),
            'f' => self.buffer.move_word_right(),
            'd' => self.with_edit(|b| b.kill_word_forward()),
            _ => {}
        }
    }

    fn handle_vi_normal_key(&mut self, key: KeyEvent) -> EditorEvent {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(op) = self.vi_pending.take() {
            match (op, key.code) {
                ('d', KeyCode::Char('d')) => self.vi_delete_line(),
                ('d', KeyCode::Char('w')) => self.vi_delete_word(),
                _ => {}
            }
            return EditorEvent::Continue;
        }
        match key.code {
            KeyCode::Char('c') if ctrl => return self.ctrl_c(),
            KeyCode::Char('d') if ctrl => return EditorEvent::Exit,
            KeyCode::Esc => return self.interrupt(),
            KeyCode::Enter if ctrl || key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.with_edit(|b| b.insert_char('\n'));
            }
            KeyCode::Enter => return self.submit(),
            KeyCode::Char('d') if !ctrl => self.vi_pending = Some('d'),
            KeyCode::Char('h') if !ctrl => self.vi_move_left(),
            KeyCode::Char('l') if !ctrl => self.vi_move_right(),
            KeyCode::Char('j') if !ctrl => self.vi_down(),
            KeyCode::Char('k') if !ctrl => self.vi_up(),
            KeyCode::Char('0') if !ctrl => self.buffer.move_line_start(),
            KeyCode::Char('$') if !ctrl => self.vi_line_end(),
            KeyCode::Char('w') if !ctrl => {
                let target = next_word_start(self.buffer.text(), self.buffer.cursor());
                self.buffer.move_to(target);
            }
            KeyCode::Char('b') if !ctrl => self.buffer.move_word_left(),
            KeyCode::Char('e') if !ctrl => self.vi_word_end(),
            KeyCode::Char('i') if !ctrl => self.vi_state = ViState::Insert,
            KeyCode::Char('a') if !ctrl => self.vi_append(),
            KeyCode::Char('I') if !ctrl => {
                self.buffer.move_line_start();
                self.vi_state = ViState::Insert;
            }
            KeyCode::Char('A') if !ctrl => {
                self.buffer.move_line_end();
                self.vi_state = ViState::Insert;
            }
            KeyCode::Char('o') if !ctrl => self.vi_open_line_below(),
            KeyCode::Char('O') if !ctrl => self.vi_open_line_above(),
            KeyCode::Char('x') if !ctrl => self.vi_delete_char(),
            KeyCode::Char('D') if !ctrl => {
                self.with_edit(|b| b.kill_to_line_end());
                self.clamp_vi_normal();
            }
            KeyCode::Left => self.vi_move_left(),
            KeyCode::Right => self.vi_move_right(),
            KeyCode::Up => self.vi_up(),
            KeyCode::Down => self.vi_down(),
            KeyCode::Home => {
                self.buffer.move_line_start();
                self.clamp_vi_normal();
            }
            KeyCode::End => self.vi_line_end(),
            _ => {}
        }
        self.clamp_vi_normal();
        EditorEvent::Continue
    }

    fn handle_search_key(&mut self, key: KeyEvent) -> EditorEvent {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('r') if ctrl => self.search_next(),
            KeyCode::Char('c') if ctrl => self.search_cancel(),
            KeyCode::Esc => self.search_cancel(),
            KeyCode::Enter => return self.search_accept(),
            KeyCode::Backspace => {
                if let Some(search) = &mut self.search {
                    search.term.pop();
                }
                self.search_rerun();
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                if let Some(search) = &mut self.search {
                    search.term.push(c);
                }
                self.search_rerun();
            }
            _ => {}
        }
        EditorEvent::Continue
    }

    fn with_edit(&mut self, f: impl FnOnce(&mut Buffer)) {
        f(&mut self.buffer);
        self.history_pos = None;
        self.draft.clear();
    }

    fn interrupt(&mut self) -> EditorEvent {
        self.buffer.clear();
        self.history_pos = None;
        self.draft.clear();
        self.vi_state = ViState::Insert;
        self.vi_pending = None;
        EditorEvent::Interrupt
    }

    fn ctrl_c(&mut self) -> EditorEvent {
        if self.buffer.is_empty() {
            EditorEvent::Exit
        } else {
            self.interrupt()
        }
    }

    fn submit(&mut self) -> EditorEvent {
        let text = self.buffer.text().to_string();
        let cursor = self.buffer.cursor();
        let continues_line = text[..cursor].ends_with('\\')
            && (cursor == text.len() || text[cursor..].starts_with('\n'));
        if continues_line {
            self.with_edit(|b| b.replace_range(cursor - 1, cursor, "\n"));
            return EditorEvent::Continue;
        }
        self.history.add(&text);
        self.buffer.clear();
        self.history_pos = None;
        self.draft.clear();
        self.vi_state = ViState::Insert;
        self.vi_pending = None;
        EditorEvent::Submit(text)
    }

    fn up_or_history(&mut self) {
        if self.buffer.on_first_line() {
            self.history_prev();
        } else {
            self.buffer.move_up();
        }
    }

    fn down_or_history(&mut self) {
        if self.buffer.on_last_line() {
            self.history_next();
        } else {
            self.buffer.move_down();
        }
    }

    fn history_prev(&mut self) {
        if self.history.is_empty() {
            return;
        }
        match self.history_pos {
            None => {
                self.draft = self.buffer.text().to_string();
                let last = self.history.len() - 1;
                self.history_pos = Some(last);
                self.set_from_history(last);
            }
            Some(pos) if pos > 0 => {
                self.history_pos = Some(pos - 1);
                self.set_from_history(pos - 1);
            }
            Some(_) => {}
        }
    }

    fn history_next(&mut self) {
        match self.history_pos {
            Some(pos) if pos + 1 < self.history.len() => {
                self.history_pos = Some(pos + 1);
                self.set_from_history(pos + 1);
            }
            Some(_) => {
                self.history_pos = None;
                let draft = std::mem::take(&mut self.draft);
                self.buffer.set_text(draft);
            }
            None => {}
        }
    }

    fn set_from_history(&mut self, index: usize) {
        if let Some(entry) = self.history.get(index) {
            self.buffer.set_text(entry.to_string());
        }
    }

    fn search_start(&mut self) {
        if self.search.is_none() {
            let original = self.buffer.text().to_string();
            let original_cursor = self.buffer.cursor();
            self.search = Some(Search {
                term: String::new(),
                original,
                original_cursor,
                match_index: None,
            });
        }
        self.search_next();
    }

    /// Ctrl+R: move to the next older entry matching the current term.
    fn search_next(&mut self) {
        let Some(search) = &self.search else {
            return;
        };
        let end = search.match_index.unwrap_or(self.history.len());
        let term = search.term.clone();
        let found = (0..end)
            .rev()
            .find(|&i| self.history.get(i).is_some_and(|e| e.contains(&term)));
        if let Some(index) = found {
            if let Some(search) = &mut self.search {
                search.match_index = Some(index);
            }
            self.search_preview();
        }
    }

    /// Re-runs the search after the term changed, from the newest entry.
    fn search_rerun(&mut self) {
        let Some(search) = &self.search else {
            return;
        };
        let term = search.term.clone();
        let found = (0..self.history.len())
            .rev()
            .find(|&i| self.history.get(i).is_some_and(|e| e.contains(&term)));
        if let Some(search) = &mut self.search {
            search.match_index = found;
        }
        self.search_preview();
    }

    fn search_preview(&mut self) {
        let Some(index) = self.search.as_ref().and_then(|s| s.match_index) else {
            return;
        };
        if let Some(entry) = self.history.get(index).map(str::to_string) {
            self.buffer.set_text(entry);
        }
    }

    fn search_accept(&mut self) -> EditorEvent {
        if let Some(search) = self.search.take() {
            match search.match_index {
                Some(index) => {
                    self.draft = search.original;
                    self.history_pos = Some(index);
                    self.set_from_history(index);
                }
                None => {
                    self.history_pos = None;
                    let (original, cursor) = (search.original, search.original_cursor);
                    self.buffer.set_text(original);
                    self.buffer.move_to(cursor);
                }
            }
        }
        EditorEvent::Continue
    }

    fn search_cancel(&mut self) {
        if let Some(search) = self.search.take() {
            let (original, cursor) = (search.original, search.original_cursor);
            self.buffer.set_text(original);
            self.buffer.move_to(cursor);
        }
    }

    fn complete(&mut self, completer: &mut dyn Completer, forward: bool) -> EditorEvent {
        let original = self.buffer.text().to_string();
        let cursor = self.buffer.cursor();
        let candidates: Vec<Completion> = completer
            .complete(&original, cursor)
            .into_iter()
            .filter(|c| {
                c.start <= c.end
                    && c.end <= original.len()
                    && original.is_char_boundary(c.start)
                    && original.is_char_boundary(c.end)
            })
            .collect();
        match candidates.len() {
            0 => {}
            1 => {
                let c = &candidates[0];
                let text = format!("{}{}{}", &original[..c.start], c.value, &original[c.end..]);
                let cursor = c.start + c.value.len();
                self.with_edit(|b| {
                    b.set_text(text);
                    b.move_to(cursor);
                });
            }
            _ => {
                let mut menu = Menu::new(candidates, original, cursor);
                if !forward {
                    menu.prev();
                }
                self.menu = Some(menu);
                self.apply_menu_preview();
            }
        }
        EditorEvent::Continue
    }

    fn menu_next(&mut self) {
        if let Some(menu) = &mut self.menu {
            menu.next();
        }
        self.apply_menu_preview();
    }

    fn menu_prev(&mut self) {
        if let Some(menu) = &mut self.menu {
            menu.prev();
        }
        self.apply_menu_preview();
    }

    fn apply_menu_preview(&mut self) {
        if let Some(menu) = &self.menu {
            let (text, cursor) = menu.preview();
            self.buffer.set_text(text);
            self.buffer.move_to(cursor);
        }
    }

    fn menu_accept(&mut self) {
        self.menu = None;
        self.history_pos = None;
        self.draft.clear();
    }

    fn menu_cancel(&mut self) {
        if let Some(menu) = self.menu.take() {
            let (original, cursor) = menu.original();
            let original = original.to_string();
            self.buffer.set_text(original);
            self.buffer.move_to(cursor);
        }
    }

    fn cancel_overlays(&mut self) {
        self.menu_cancel();
        self.search_cancel();
    }

    fn enter_vi_normal(&mut self) {
        self.vi_state = ViState::Normal;
        self.vi_pending = None;
        if self.buffer.cursor() > 0 {
            let cursor = self.buffer.cursor();
            let prev = prev_char_boundary(self.buffer.text(), cursor);
            self.buffer.move_to(prev);
        }
        self.clamp_vi_normal();
    }

    /// Keeps the normal-mode cursor on a char of the current line.
    fn clamp_vi_normal(&mut self) {
        if self.mode != KeybindingMode::Vi || self.vi_state != ViState::Normal {
            return;
        }
        let (start, end) = self.buffer.line_bounds();
        let last = if end > start {
            prev_char_boundary(self.buffer.text(), end)
        } else {
            start
        };
        let cursor = self.buffer.cursor();
        self.buffer.move_to(cursor.clamp(start, last));
    }

    fn vi_move_left(&mut self) {
        let (start, _) = self.buffer.line_bounds();
        if self.buffer.cursor() > start {
            let prev = prev_char_boundary(self.buffer.text(), self.buffer.cursor());
            self.buffer.move_to(prev);
        }
    }

    fn vi_move_right(&mut self) {
        let (_, end) = self.buffer.line_bounds();
        let cursor = self.buffer.cursor();
        if cursor < end {
            let next = next_char_boundary(self.buffer.text(), cursor);
            if next < end {
                self.buffer.move_to(next);
            }
        }
    }

    /// `a`: insert after the cursor; at the last char of the line, end of line.
    fn vi_append(&mut self) {
        let (_, end) = self.buffer.line_bounds();
        let cursor = self.buffer.cursor();
        let next = next_char_boundary(self.buffer.text(), cursor).min(end);
        self.buffer.move_to(next);
        self.vi_state = ViState::Insert;
    }

    fn vi_line_end(&mut self) {
        let (start, end) = self.buffer.line_bounds();
        let target = if end > start {
            prev_char_boundary(self.buffer.text(), end)
        } else {
            start
        };
        self.buffer.move_to(target);
    }

    fn vi_word_end(&mut self) {
        let (start, end) = self.buffer.line_bounds();
        let cursor = self.buffer.cursor();
        let next = next_char_boundary(self.buffer.text(), cursor);
        let target = word_end_after(self.buffer.text(), next).min(end);
        let target = if target > start {
            prev_char_boundary(self.buffer.text(), target).max(start)
        } else {
            start
        };
        if target > cursor {
            self.buffer.move_to(target);
        }
    }

    fn vi_up(&mut self) {
        if self.buffer.move_up() {
            self.clamp_vi_normal();
        } else {
            self.history_prev();
            self.clamp_vi_normal();
        }
    }

    fn vi_down(&mut self) {
        if self.buffer.move_down() {
            self.clamp_vi_normal();
        } else {
            self.history_next();
            self.clamp_vi_normal();
        }
    }

    fn vi_delete_char(&mut self) {
        let (start, end) = self.buffer.line_bounds();
        let cursor = self.buffer.cursor();
        if cursor < end {
            let next = next_char_boundary(self.buffer.text(), cursor).min(end);
            self.with_edit(|b| b.replace_range(cursor, next, ""));
        } else if end > start {
            let last = prev_char_boundary(self.buffer.text(), end);
            self.with_edit(|b| b.replace_range(last, end, ""));
        }
        self.clamp_vi_normal();
    }

    /// `dd`: deletes the whole line and the adjacent newline.
    fn vi_delete_line(&mut self) {
        let (start, end) = self.buffer.line_bounds();
        let len = self.buffer.text().len();
        if end < len {
            self.with_edit(|b| b.replace_range(start, end + 1, ""));
        } else if start > 0 {
            self.with_edit(|b| b.replace_range(start - 1, end, ""));
        } else {
            self.with_edit(|b| b.replace_range(start, end, ""));
        }
        self.clamp_vi_normal();
    }

    /// `dw`: deletes to the start of the next word, never past the line end.
    fn vi_delete_word(&mut self) {
        let (_, end) = self.buffer.line_bounds();
        let cursor = self.buffer.cursor();
        let target = next_word_start(self.buffer.text(), cursor)
            .min(end)
            .max(cursor);
        if target > cursor {
            self.with_edit(|b| b.replace_range(cursor, target, ""));
        }
        self.clamp_vi_normal();
    }

    fn vi_open_line_below(&mut self) {
        let (_, end) = self.buffer.line_bounds();
        self.with_edit(|b| b.replace_range(end, end, "\n"));
        self.vi_state = ViState::Insert;
    }

    fn vi_open_line_above(&mut self) {
        let (start, _) = self.buffer.line_bounds();
        self.with_edit(|b| {
            b.replace_range(start, start, "\n");
            b.move_to(start);
        });
        self.vi_state = ViState::Insert;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn alt(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT)
    }

    fn shift_enter() -> KeyEvent {
        KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT)
    }

    struct NoCompleter;

    impl Completer for NoCompleter {
        fn complete(&mut self, _line: &str, _cursor: usize) -> Vec<Completion> {
            vec![]
        }
    }

    fn write(editor: &mut Editor, text: &str) -> EditorEvent {
        let mut completer = NoCompleter;
        let mut event = EditorEvent::Continue;
        for c in text.chars() {
            event = editor.handle_key(key(KeyCode::Char(c)), &mut completer);
        }
        event
    }

    fn press(editor: &mut Editor, k: KeyEvent) -> EditorEvent {
        let mut completer = NoCompleter;
        editor.handle_key(k, &mut completer)
    }

    fn editor_with(mode: KeybindingMode, history: &[&str]) -> Editor {
        let mut h = History::in_memory();
        for entry in history {
            h.add(entry);
        }
        Editor::with_history(mode, h)
    }

    #[test]
    fn emacs_inserts_moves_and_deletes() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, "hello");
        press(&mut e, key(KeyCode::Left));
        write(&mut e, "X");
        assert_eq!(e.buffer(), "hellXo");
        press(&mut e, ctrl('a'));
        press(&mut e, ctrl('f'));
        press(&mut e, ctrl('k'));
        assert_eq!(e.buffer(), "h");
        press(&mut e, key(KeyCode::End));
        press(&mut e, ctrl('w'));
        assert_eq!(e.buffer(), "");
    }

    #[test]
    fn emacs_word_motions_and_unicode() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, "ação boa");
        press(&mut e, alt('b'));
        assert_eq!(e.cursor(), "ação ".len());
        press(&mut e, alt('f'));
        assert_eq!(e.cursor(), "ação boa".len());
        press(&mut e, key(KeyCode::Left));
        press(&mut e, key(KeyCode::Backspace));
        assert_eq!(e.buffer(), "ação ba");
    }

    #[test]
    fn enter_submits_clears_and_records_history() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, "hi");
        assert_eq!(
            press(&mut e, key(KeyCode::Enter)),
            EditorEvent::Submit("hi".into())
        );
        assert_eq!(e.buffer(), "");
        assert_eq!(e.cursor(), 0);

        write(&mut e, "other");
        press(&mut e, key(KeyCode::Enter));
        press(&mut e, key(KeyCode::Up));
        assert_eq!(e.buffer(), "other");
        press(&mut e, key(KeyCode::Up));
        assert_eq!(e.buffer(), "hi");
    }

    #[test]
    fn multiline_enter_variants_insert_newline() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, "a");
        press(&mut e, ctrl('j'));
        write(&mut e, "b");
        press(&mut e, shift_enter());
        write(&mut e, "c");
        press(&mut e, KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
        assert_eq!(e.buffer(), "a\nb\nc\n");
        assert_eq!(
            press(&mut e, key(KeyCode::Enter)),
            EditorEvent::Submit("a\nb\nc\n".into())
        );
    }

    #[test]
    fn trailing_backslash_continues_line() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, "line\\");
        assert_eq!(press(&mut e, key(KeyCode::Enter)), EditorEvent::Continue);
        assert_eq!(e.buffer(), "line\n");
        write(&mut e, "next");
        assert_eq!(
            press(&mut e, key(KeyCode::Enter)),
            EditorEvent::Submit("line\nnext".into())
        );
    }

    #[test]
    fn backslash_in_the_middle_still_submits() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, "a\\b");
        assert_eq!(
            press(&mut e, key(KeyCode::Enter)),
            EditorEvent::Submit("a\\b".into())
        );
    }

    #[test]
    fn ctrl_c_exits_empty_and_interrupts_text() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        assert_eq!(press(&mut e, ctrl('c')), EditorEvent::Exit);

        write(&mut e, "abc");
        assert_eq!(press(&mut e, ctrl('c')), EditorEvent::Interrupt);
        assert_eq!(e.buffer(), "");
    }

    #[test]
    fn ctrl_d_always_exits() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, "abc");
        assert_eq!(press(&mut e, ctrl('d')), EditorEvent::Exit);
    }

    #[test]
    fn esc_interrupts_in_emacs() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, "abc");
        assert_eq!(press(&mut e, key(KeyCode::Esc)), EditorEvent::Interrupt);
        assert_eq!(e.buffer(), "");
    }

    #[test]
    fn paste_normalizes_newlines_strips_escapes_and_does_not_submit() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, "> ");
        let ev = e.handle_paste("a\r\nb\rc\x1b[31m!\x1b[0m");
        assert_eq!(ev, EditorEvent::Continue);
        assert_eq!(e.buffer(), "> a\nb\nc!");
        assert_eq!(e.cursor(), e.buffer().len());
    }

    #[test]
    fn release_events_are_ignored() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        let mut completer = NoCompleter;
        let release = KeyEvent::new_with_kind(
            KeyCode::Char('a'),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        );
        assert_eq!(e.handle_key(release, &mut completer), EditorEvent::Continue);
        assert_eq!(e.buffer(), "");
    }

    #[test]
    fn up_down_walk_lines_then_history_and_restore_draft() {
        let mut e = editor_with(KeybindingMode::Emacs, &["one", "two"]);
        write(&mut e, "a\nb");
        press(&mut e, key(KeyCode::Up));
        assert_eq!(e.cursor(), 1);
        press(&mut e, key(KeyCode::Up));
        assert_eq!(e.buffer(), "two");
        press(&mut e, key(KeyCode::Up));
        assert_eq!(e.buffer(), "one");
        press(&mut e, key(KeyCode::Up));
        assert_eq!(e.buffer(), "one");
        press(&mut e, key(KeyCode::Down));
        assert_eq!(e.buffer(), "two");
        press(&mut e, key(KeyCode::Down));
        assert_eq!(e.buffer(), "a\nb");
    }

    #[test]
    fn editing_after_history_recall_detaches_from_history() {
        let mut e = editor_with(KeybindingMode::Emacs, &["one"]);
        press(&mut e, key(KeyCode::Up));
        assert_eq!(e.buffer(), "one");
        write(&mut e, "!");
        press(&mut e, key(KeyCode::Down));
        assert_eq!(e.buffer(), "one!");
    }

    #[test]
    fn ctrl_r_searches_newest_first_and_accepts() {
        let mut e = editor_with(
            KeybindingMode::Emacs,
            &["git status", "cargo test", "git log"],
        );
        write(&mut e, "draft");
        press(&mut e, ctrl('r'));
        assert_eq!(e.search_term(), Some(""));
        assert_eq!(e.buffer(), "git log");
        write(&mut e, "gi");
        assert_eq!(e.search_term(), Some("gi"));
        assert_eq!(e.buffer(), "git log");
        press(&mut e, ctrl('r'));
        assert_eq!(e.buffer(), "git status");
        assert_eq!(press(&mut e, key(KeyCode::Enter)), EditorEvent::Continue);
        assert_eq!(e.search_term(), None);
        assert_eq!(e.buffer(), "git status");
        assert_eq!(e.cursor(), "git status".len());
    }

    #[test]
    fn ctrl_r_cancel_restores_original_and_failure_keeps_preview() {
        let mut e = editor_with(KeybindingMode::Emacs, &["alpha", "beta"]);
        write(&mut e, "draft");
        press(&mut e, ctrl('r'));
        write(&mut e, "zzz");
        assert!(e.search_failed());
        assert_eq!(e.buffer(), "beta");
        for _ in 0..3 {
            press(&mut e, key(KeyCode::Backspace));
        }
        assert_eq!(e.search_term(), Some(""));
        assert!(!e.search_failed());
        assert_eq!(e.buffer(), "beta");
        press(&mut e, key(KeyCode::Esc));
        assert_eq!(e.search_term(), None);
        assert_eq!(e.buffer(), "draft");
        assert_eq!(e.cursor(), "draft".len());
    }

    struct FixedCompleter {
        calls: Vec<(String, usize)>,
        candidates: Vec<Completion>,
    }

    impl FixedCompleter {
        fn new(values: &[&str], start: usize, end: usize) -> Self {
            Self {
                calls: vec![],
                candidates: values
                    .iter()
                    .map(|v| Completion {
                        value: v.to_string(),
                        description: None,
                        start,
                        end,
                    })
                    .collect(),
            }
        }
    }

    impl Completer for FixedCompleter {
        fn complete(&mut self, line: &str, cursor: usize) -> Vec<Completion> {
            self.calls.push((line.to_string(), cursor));
            self.candidates.clone()
        }
    }

    #[test]
    fn completion_menu_cycles_accepts_and_cancels() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, ".");
        let mut completer = FixedCompleter::new(&[".help ", ".info "], 0, 1);
        assert_eq!(
            e.handle_key(key(KeyCode::Tab), &mut completer),
            EditorEvent::Continue
        );
        assert_eq!(e.buffer(), ".help ");
        assert_eq!(e.cursor(), 6);
        assert_eq!(completer.calls, vec![(".".to_string(), 1)]);
        assert_eq!(e.menu().map(|m| m.selected()), Some(0));

        e.handle_key(key(KeyCode::Tab), &mut completer);
        assert_eq!(e.buffer(), ".info ");
        e.handle_key(key(KeyCode::Tab), &mut completer);
        assert_eq!(e.buffer(), ".help ");
        e.handle_key(key(KeyCode::BackTab), &mut completer);
        assert_eq!(e.buffer(), ".info ");

        e.handle_key(key(KeyCode::Enter), &mut completer);
        assert!(e.menu().is_none());
        assert_eq!(e.buffer(), ".info ");
        assert_eq!(
            e.handle_key(key(KeyCode::Enter), &mut completer),
            EditorEvent::Submit(".info ".into())
        );
    }

    #[test]
    fn completion_menu_cancels_on_esc_and_restores_on_typing() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, ".");
        let mut completer = FixedCompleter::new(&[".help ", ".info "], 0, 1);
        e.handle_key(key(KeyCode::Tab), &mut completer);
        assert_eq!(e.buffer(), ".help ");
        e.handle_key(key(KeyCode::Esc), &mut completer);
        assert!(e.menu().is_none());
        assert_eq!(e.buffer(), ".");
        assert_eq!(e.cursor(), 1);

        e.handle_key(key(KeyCode::Tab), &mut completer);
        e.handle_key(key(KeyCode::Char('x')), &mut completer);
        assert!(e.menu().is_none());
        assert_eq!(e.buffer(), ".x");
    }

    #[test]
    fn single_completion_applies_directly() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, ".h");
        let mut completer = FixedCompleter::new(&[".help "], 0, 2);
        e.handle_key(key(KeyCode::Tab), &mut completer);
        assert!(e.menu().is_none());
        assert_eq!(e.buffer(), ".help ");
        assert_eq!(e.cursor(), 6);
    }

    #[test]
    fn no_candidates_leaves_buffer_alone() {
        let mut e = Editor::new(KeybindingMode::Emacs);
        write(&mut e, "plain");
        let mut completer = FixedCompleter::new(&[], 0, 5);
        e.handle_key(key(KeyCode::Tab), &mut completer);
        assert_eq!(e.buffer(), "plain");
        assert!(e.menu().is_none());
    }

    #[test]
    fn vi_escape_enters_normal_and_moves_cursor_back() {
        let mut e = Editor::new(KeybindingMode::Vi);
        write(&mut e, "hello");
        press(&mut e, key(KeyCode::Esc));
        assert!(e.is_vi_normal());
        assert_eq!(e.cursor(), 4);
        press(&mut e, key(KeyCode::Char('0')));
        assert_eq!(e.cursor(), 0);
        press(&mut e, key(KeyCode::Char('$')));
        assert_eq!(e.cursor(), 4);
        press(&mut e, key(KeyCode::Char('h')));
        assert_eq!(e.cursor(), 3);
        press(&mut e, key(KeyCode::Char('l')));
        assert_eq!(e.cursor(), 4);
        press(&mut e, key(KeyCode::Char('l')));
        assert_eq!(e.cursor(), 4);
    }

    #[test]
    fn vi_word_motions_stay_in_normal_mode() {
        let mut e = Editor::new(KeybindingMode::Vi);
        write(&mut e, "foo bar baz");
        press(&mut e, key(KeyCode::Esc));
        press(&mut e, key(KeyCode::Char('0')));
        press(&mut e, key(KeyCode::Char('w')));
        assert_eq!(e.cursor(), 4);
        press(&mut e, key(KeyCode::Char('e')));
        assert_eq!(e.cursor(), 6);
        press(&mut e, key(KeyCode::Char('b')));
        assert_eq!(e.cursor(), 4);
        press(&mut e, key(KeyCode::Char('$')));
        assert_eq!(e.cursor(), 10);
    }

    #[test]
    fn vi_insert_append_and_open_lines() {
        let mut e = Editor::new(KeybindingMode::Vi);
        write(&mut e, "ab");
        press(&mut e, key(KeyCode::Esc));
        press(&mut e, key(KeyCode::Char('0')));
        press(&mut e, key(KeyCode::Char('a')));
        write(&mut e, "X");
        assert_eq!(e.buffer(), "aXb");
        press(&mut e, key(KeyCode::Esc));
        press(&mut e, key(KeyCode::Char('A')));
        write(&mut e, "!");
        assert_eq!(e.buffer(), "aXb!");
        press(&mut e, key(KeyCode::Esc));
        press(&mut e, key(KeyCode::Char('o')));
        write(&mut e, "below");
        assert_eq!(e.buffer(), "aXb!\nbelow");
        press(&mut e, key(KeyCode::Esc));
        press(&mut e, key(KeyCode::Char('0')));
        press(&mut e, key(KeyCode::Char('O')));
        write(&mut e, "above");
        assert_eq!(e.buffer(), "aXb!\nabove\nbelow");
        assert_eq!(e.buffer().lines().count(), 3);
    }

    #[test]
    fn vi_x_dd_shift_d_and_dw() {
        let mut e = Editor::new(KeybindingMode::Vi);
        write(&mut e, "abc\ndef");
        press(&mut e, key(KeyCode::Esc));
        press(&mut e, key(KeyCode::Char('0')));
        press(&mut e, key(KeyCode::Char('x')));
        assert_eq!(e.buffer(), "abc\nef");
        press(&mut e, key(KeyCode::Char('D')));
        assert_eq!(e.buffer(), "abc\n");

        let mut e = Editor::new(KeybindingMode::Vi);
        write(&mut e, "one\ntwo");
        press(&mut e, key(KeyCode::Esc));
        press(&mut e, key(KeyCode::Char('0')));
        press(&mut e, key(KeyCode::Char('d')));
        press(&mut e, key(KeyCode::Char('d')));
        assert_eq!(e.buffer(), "one");
        assert_eq!(e.cursor(), 2);

        let mut e = Editor::new(KeybindingMode::Vi);
        write(&mut e, "foo bar baz");
        press(&mut e, key(KeyCode::Esc));
        press(&mut e, key(KeyCode::Char('0')));
        press(&mut e, key(KeyCode::Char('d')));
        press(&mut e, key(KeyCode::Char('w')));
        assert_eq!(e.buffer(), "bar baz");
        assert_eq!(e.cursor(), 0);
    }

    #[test]
    fn vi_dd_on_last_line_removes_previous_newline() {
        let mut e = Editor::new(KeybindingMode::Vi);
        write(&mut e, "one\ntwo");
        press(&mut e, key(KeyCode::Esc));
        press(&mut e, key(KeyCode::Char('0')));
        assert_eq!(e.buffer(), "one\ntwo");
        press(&mut e, key(KeyCode::Char('d')));
        press(&mut e, key(KeyCode::Char('d')));
        assert_eq!(e.buffer(), "one");
        assert_eq!(e.cursor(), 2);
    }

    #[test]
    fn vi_vertical_motion_clamps_cursor_on_shorter_line() {
        let mut e = Editor::new(KeybindingMode::Vi);
        write(&mut e, "abcdef\nxy");
        press(&mut e, key(KeyCode::Esc));
        press(&mut e, key(KeyCode::Char('k')));
        assert_eq!(e.cursor(), 1);
        press(&mut e, key(KeyCode::Char('0')));
        for _ in 0..5 {
            press(&mut e, key(KeyCode::Char('l')));
        }
        assert_eq!(e.cursor(), 5);
        press(&mut e, key(KeyCode::Char('j')));
        assert_eq!(e.cursor(), 8);
    }

    #[test]
    fn vi_k_on_first_line_recalls_history() {
        let mut e = editor_with(KeybindingMode::Vi, &["previous"]);
        press(&mut e, key(KeyCode::Esc));
        press(&mut e, key(KeyCode::Char('k')));
        assert_eq!(e.buffer(), "previous");
        assert_eq!(e.cursor(), 7);
        assert!(e.is_vi_normal());
    }

    #[test]
    fn vi_ctrl_c_and_ctrl_d_match_emacs() {
        let mut e = Editor::new(KeybindingMode::Vi);
        press(&mut e, key(KeyCode::Esc));
        assert_eq!(press(&mut e, ctrl('d')), EditorEvent::Exit);

        let mut e = Editor::new(KeybindingMode::Vi);
        write(&mut e, "x");
        press(&mut e, key(KeyCode::Esc));
        assert_eq!(press(&mut e, ctrl('c')), EditorEvent::Interrupt);

        let mut e = Editor::new(KeybindingMode::Vi);
        assert_eq!(press(&mut e, key(KeyCode::Esc)), EditorEvent::Continue);
        assert_eq!(press(&mut e, key(KeyCode::Esc)), EditorEvent::Interrupt);
    }

    #[test]
    fn vi_enter_submits_and_returns_to_insert_mode() {
        let mut e = Editor::new(KeybindingMode::Vi);
        write(&mut e, "hello");
        press(&mut e, key(KeyCode::Esc));
        assert_eq!(
            press(&mut e, key(KeyCode::Enter)),
            EditorEvent::Submit("hello".into())
        );
        assert!(!e.is_vi_normal());
    }

    #[test]
    fn keybinding_mode_from_config() {
        assert_eq!(KeybindingMode::from_config("vi"), KeybindingMode::Vi);
        assert_eq!(KeybindingMode::from_config("emacs"), KeybindingMode::Emacs);
        assert_eq!(KeybindingMode::from_config("other"), KeybindingMode::Emacs);
    }
}
