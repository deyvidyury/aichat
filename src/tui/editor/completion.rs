/// A completion candidate; accepting it replaces `line[start..end]` with `value`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Completion {
    pub value: String,
    pub description: Option<String>,
    pub start: usize,
    pub end: usize,
}

/// Source of completion candidates for the line editor.
pub(crate) trait Completer {
    fn complete(&mut self, line: &str, cursor: usize) -> Vec<Completion>;
}

/// Open completion menu. The original line is kept so cancelling (or typing
/// another key) can put it back untouched.
#[derive(Debug, Clone)]
pub(crate) struct Menu {
    candidates: Vec<Completion>,
    selected: usize,
    original: String,
    original_cursor: usize,
}

impl Menu {
    pub(crate) fn new(
        candidates: Vec<Completion>,
        original: String,
        original_cursor: usize,
    ) -> Self {
        debug_assert!(!candidates.is_empty());
        Self {
            candidates,
            selected: 0,
            original,
            original_cursor,
        }
    }

    #[cfg_attr(not(test), expect(dead_code))]
    pub(crate) fn candidates(&self) -> &[Completion] {
        &self.candidates
    }

    pub(crate) fn selected(&self) -> usize {
        self.selected
    }

    pub(crate) fn next(&mut self) {
        if !self.candidates.is_empty() {
            self.selected = (self.selected + 1) % self.candidates.len();
        }
    }

    pub(crate) fn prev(&mut self) {
        if !self.candidates.is_empty() {
            self.selected = (self.selected + self.candidates.len() - 1) % self.candidates.len();
        }
    }

    /// The original line with the selected candidate applied, plus the cursor
    /// position after the inserted value.
    pub(crate) fn preview(&self) -> (String, usize) {
        let Some(c) = self.candidates.get(self.selected) else {
            return (self.original.clone(), self.original_cursor);
        };
        let mut text = String::with_capacity(self.original.len() + c.value.len());
        text.push_str(&self.original[..c.start]);
        text.push_str(&c.value);
        text.push_str(&self.original[c.end..]);
        (text, c.start + c.value.len())
    }

    pub(crate) fn original(&self) -> (&str, usize) {
        (&self.original, self.original_cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn completion(value: &str, start: usize, end: usize) -> Completion {
        Completion {
            value: value.to_string(),
            description: None,
            start,
            end,
        }
    }

    #[test]
    fn menu_cycles_and_previews_candidate() {
        let mut menu = Menu::new(
            vec![completion(".help ", 0, 1), completion(".info ", 0, 1)],
            ".".to_string(),
            1,
        );
        assert_eq!(menu.selected(), 0);
        assert_eq!(menu.candidates().len(), 2);
        assert_eq!(menu.preview(), (".help ".to_string(), 6));
        menu.next();
        assert_eq!(menu.selected(), 1);
        assert_eq!(menu.preview(), (".info ".to_string(), 6));
        menu.next();
        assert_eq!(menu.selected(), 0);
        menu.prev();
        assert_eq!(menu.selected(), 1);
        assert_eq!(menu.original(), (".", 1));
    }

    #[test]
    fn menu_preview_keeps_text_after_span() {
        let menu = Menu::new(vec![completion("role", 1, 2)], ".r tail".to_string(), 2);
        assert_eq!(menu.preview(), (".role tail".to_string(), 5));
    }
}
