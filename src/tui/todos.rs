use std::sync::{LazyLock, Mutex};

use nu_ansi_term::Color;

use crate::tui::sanitize::sanitize;
use crate::tui::sink::outln;
use crate::tui::status::fit_width;
use crate::utils::{color_text, dimmed_text, IS_STDOUT_TERMINAL};

/// Terminal width below which the fullscreen panel is hidden (compact layout).
const COMPACT_WIDTH: usize = 80;
/// Max rows a panel or inline block takes; extra items collapse into a count.
const MAX_ROWS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TodoStatus {
    Pending,
    InProgress,
    Done,
}

impl TodoStatus {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw {
            "pending" => Some(Self::Pending),
            "in_progress" => Some(Self::InProgress),
            "done" => Some(Self::Done),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TodoItem {
    pub content: String,
    pub status: TodoStatus,
}

#[derive(Default)]
struct State {
    items: Vec<TodoItem>,
    dirty: bool,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));

/// Replaces the session todo list; marks it changed only when it differs.
pub(crate) fn replace(items: Vec<TodoItem>) {
    if let Ok(mut state) = STATE.lock() {
        state.dirty = state.items != items;
        state.items = items;
    }
}

/// Drops the list when the session changes.
pub(crate) fn reset() {
    if let Ok(mut state) = STATE.lock() {
        state.items.clear();
        state.dirty = false;
    }
}

/// Whether the list changed since the last inline block; clears the flag.
pub(crate) fn take_dirty() -> bool {
    STATE
        .lock()
        .map(|mut state| std::mem::take(&mut state.dirty))
        .unwrap_or(false)
}

pub(crate) fn snapshot() -> Vec<TodoItem> {
    STATE
        .lock()
        .map(|state| state.items.clone())
        .unwrap_or_default()
}

fn item_row(item: &TodoItem, width: usize, color: bool) -> String {
    let symbol = match (item.status, color) {
        (TodoStatus::Pending, true) => dimmed_text("·"),
        (TodoStatus::Pending, false) => "·".to_string(),
        (TodoStatus::InProgress, true) => color_text("→", Color::Cyan),
        (TodoStatus::InProgress, false) => "→".to_string(),
        (TodoStatus::Done, true) => color_text("✓", Color::Green),
        (TodoStatus::Done, false) => "✓".to_string(),
    };
    let content = sanitize(&item.content).replace(['\n', '\t'], " ");
    let text = fit_width(&content, width.saturating_sub(4));
    format!("  {symbol} {text}")
}

fn rows(items: &[TodoItem], width: usize, color: bool) -> Vec<String> {
    if items.is_empty() {
        return Vec::new();
    }
    let total = items.len();
    let done = items
        .iter()
        .filter(|item| item.status == TodoStatus::Done)
        .count();
    let header = fit_width(&format!("todos ({done}/{total} done)"), width);
    let header = if color { dimmed_text(&header) } else { header };
    let room = MAX_ROWS - 1;
    let shown = if total > room { room - 1 } else { total };
    let mut out = vec![header];
    out.extend(
        items
            .iter()
            .take(shown)
            .map(|item| item_row(item, width, color)),
    );
    let more = total - shown;
    if more > 0 {
        let line = fit_width(&format!("  … +{more} more"), width);
        out.push(if color { dimmed_text(&line) } else { line });
    }
    out
}

/// Rows of the fixed fullscreen panel; empty with no todos or a narrow terminal.
pub(crate) fn panel_lines(width: usize) -> Vec<String> {
    if width < COMPACT_WIDTH {
        return Vec::new();
    }
    rows(&snapshot(), width, false)
}

/// Prints the compact inline block for the current list (TTY only). An emptied
/// list prints one line so the clear is visible.
pub(crate) fn print_inline() {
    if !*IS_STDOUT_TERMINAL {
        return;
    }
    let items = snapshot();
    if items.is_empty() {
        outln!("  {}", dimmed_text("todos (empty)"));
        return;
    }
    let width = crossterm::terminal::size()
        .map(|(w, _)| w as usize)
        .unwrap_or(80);
    for row in rows(&items, width.saturating_sub(2), true) {
        outln!("  {row}");
    }
}

#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use textwrap::core::display_width;

    fn item(content: &str, status: TodoStatus) -> TodoItem {
        TodoItem {
            content: content.to_string(),
            status,
        }
    }

    fn sample() -> Vec<TodoItem> {
        vec![
            item("read spec", TodoStatus::Done),
            item("write code", TodoStatus::InProgress),
            item("run tests", TodoStatus::Pending),
        ]
    }

    #[test]
    fn status_parses_the_three_values() {
        assert_eq!(TodoStatus::parse("pending"), Some(TodoStatus::Pending));
        assert_eq!(
            TodoStatus::parse("in_progress"),
            Some(TodoStatus::InProgress)
        );
        assert_eq!(TodoStatus::parse("done"), Some(TodoStatus::Done));
        assert_eq!(TodoStatus::parse("blocked"), None);
    }

    #[test]
    fn rows_show_header_and_one_line_per_item() {
        assert_eq!(
            rows(&sample(), 40, false),
            vec![
                "todos (1/3 done)",
                "  ✓ read spec",
                "  → write code",
                "  · run tests",
            ]
        );
    }

    #[test]
    fn rows_truncate_content_with_ellipsis_within_width() {
        let items = vec![item("açãoçãoçãoção", TodoStatus::Pending)];
        let rows = rows(&items, 10, false);
        assert_eq!(rows[1], "  · açãoç…");
        assert!(display_width(&rows[1]) <= 10);
    }

    #[test]
    fn rows_collapse_extra_items_into_a_count() {
        let items: Vec<TodoItem> = (1..=20)
            .map(|i| item(&format!("task {i}"), TodoStatus::Pending))
            .collect();
        let rows = rows(&items, 40, false);
        assert_eq!(rows.len(), MAX_ROWS);
        assert_eq!(rows.last().unwrap(), "  … +14 more");
    }

    #[test]
    fn panel_is_hidden_below_compact_width() {
        let _lock = TEST_LOCK.lock().unwrap();
        replace(sample());
        assert!(panel_lines(79).is_empty());
        assert_eq!(panel_lines(80).len(), 4);
        reset();
    }

    #[test]
    fn replace_marks_dirty_only_when_the_list_changes() {
        let _lock = TEST_LOCK.lock().unwrap();
        reset();
        replace(sample());
        assert!(take_dirty());
        assert!(!take_dirty());
        replace(sample());
        assert!(!take_dirty());
        replace(vec![item("other", TodoStatus::Pending)]);
        assert!(take_dirty());
        reset();
        assert!(!take_dirty());
        assert!(snapshot().is_empty());
    }
}
