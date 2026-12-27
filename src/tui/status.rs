use crate::tool::permission::ApprovalMode;
use crate::tui::sanitize::sanitize;
use crate::utils::{color_text, dimmed_text, IS_STDOUT_TERMINAL};

use nu_ansi_term::Color;
use std::path::{Component, Path, PathBuf};
use textwrap::core::display_width;

/// Terminal width below which the status line switches to its compact layout.
const COMPACT_WIDTH: usize = 80;
/// Separator between status fields.
const SEPARATOR: &str = " · ";
/// Truncation marker.
const ELLIPSIS: char = '…';

/// Which screen the TUI is drawing on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(test), expect(dead_code))]
pub(crate) enum ScreenMode {
    Inline,
    Fullscreen,
}

impl ScreenMode {
    fn label(self) -> &'static str {
        match self {
            ScreenMode::Inline => "inline",
            ScreenMode::Fullscreen => "fullscreen",
        }
    }
}

/// Everything the status line shows, in priority order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StatusInfo {
    pub model: String,
    pub mode: ApprovalMode,
    /// Already shortened by [`current_cwd`] or [`shorten_cwd`].
    pub cwd: String,
    /// Active role or agent, if any.
    pub role: Option<String>,
    pub screen: ScreenMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusField {
    Model,
    Mode,
    Cwd,
    Role,
    Screen,
}

fn approval_label(mode: ApprovalMode) -> &'static str {
    match mode {
        ApprovalMode::Ask => "ask",
        ApprovalMode::Auto => "auto",
        ApprovalMode::Yolo => "yolo",
    }
}

fn inline_text(text: &str) -> String {
    sanitize(text).replace(['\n', '\t'], " ")
}

/// Cuts `text` to at most `max` display columns, appending `…` when cut.
fn fit_width(text: &str, max: usize) -> String {
    if display_width(text) <= max {
        return text.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut width = 0;
    for c in text.chars() {
        let w = display_width(c.to_string().as_str());
        if width + w + 1 > max {
            break;
        }
        out.push(c);
        width += w;
    }
    out.push(ELLIPSIS);
    out
}

/// Shortens `cwd` for display: paths under `home` become `~/` plus the last
/// two components; other paths keep the last two components with a leading
/// `…/` when something was dropped.
#[cfg_attr(not(test), expect(dead_code))]
pub(crate) fn shorten_cwd(cwd: &Path, home: Option<&Path>) -> String {
    let normal_parts = |path: &Path| -> Vec<String> {
        path.components()
            .filter_map(|c| match c {
                Component::Normal(p) => Some(p.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect()
    };
    if let Some(home) = home {
        if let Ok(rel) = cwd.strip_prefix(home) {
            let parts = normal_parts(rel);
            if parts.is_empty() {
                return "~".to_string();
            }
            let start = parts.len().saturating_sub(2);
            return format!("~/{}", parts[start..].join("/"));
        }
    }
    let parts = normal_parts(cwd);
    if parts.is_empty() {
        return cwd.to_string_lossy().into_owned();
    }
    if parts.len() <= 2 {
        return cwd.to_string_lossy().into_owned();
    }
    let start = parts.len() - 2;
    format!("…/{}", parts[start..].join("/"))
}

/// Current working directory shortened for the status line.
#[cfg_attr(not(test), expect(dead_code))]
pub(crate) fn current_cwd() -> String {
    let cwd = std::env::current_dir().unwrap_or_default();
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    shorten_cwd(&cwd, home.as_deref())
}

fn push_non_empty(fields: &mut Vec<(StatusField, String)>, field: StatusField, value: String) {
    if !value.trim().is_empty() {
        fields.push((field, value));
    }
}

fn status_fields(info: &StatusInfo) -> Vec<(StatusField, String)> {
    let mut fields = vec![
        (StatusField::Model, inline_text(&info.model)),
        (StatusField::Mode, approval_label(info.mode).to_string()),
    ];
    push_non_empty(&mut fields, StatusField::Cwd, inline_text(&info.cwd));
    if let Some(role) = info.role.as_deref().map(inline_text) {
        push_non_empty(&mut fields, StatusField::Role, role);
    }
    fields.push((StatusField::Screen, info.screen.label().to_string()));
    fields
}

fn joined_width(fields: &[(StatusField, String)]) -> usize {
    let fields_width: usize = fields.iter().map(|(_, value)| display_width(value)).sum();
    fields_width + display_width(SEPARATOR) * fields.len().saturating_sub(1)
}

/// Formats the status line, or `None` when there is no terminal to draw it
/// on (pipe mode stays silent).
///
/// Below [`COMPACT_WIDTH`] columns the low-priority fields (role, screen) are
/// hidden; in any width, fields are dropped from the right until the line
/// fits, and the model name is truncated with `…` as a last resort.
#[cfg_attr(not(test), expect(dead_code))]
pub(crate) fn status_line(info: &StatusInfo, width: usize, tty: bool) -> Option<String> {
    if !tty {
        return None;
    }
    let mut fields = status_fields(info);
    if width < COMPACT_WIDTH {
        fields.retain(|(field, _)| !matches!(field, StatusField::Role | StatusField::Screen));
    }
    while fields.len() > 1 && joined_width(&fields) > width {
        fields.pop();
    }
    if let Some((_, first)) = fields.first_mut() {
        *first = fit_width(first, width);
    }
    let rendered: Vec<String> = fields
        .iter()
        .map(|(field, value)| match field {
            StatusField::Model => color_text(value, Color::Cyan),
            _ => dimmed_text(value),
        })
        .collect();
    Some(rendered.join(&dimmed_text(SEPARATOR)))
}

/// Prints the status line once above the prompt (TTY only).
#[cfg_attr(not(test), expect(dead_code))]
pub(crate) fn print_status_line(info: &StatusInfo) {
    if !*IS_STDOUT_TERMINAL {
        return;
    }
    let width = crossterm::terminal::size()
        .map(|(w, _)| w as usize)
        .unwrap_or(COMPACT_WIDTH);
    if let Some(line) = status_line(info, width, true) {
        println!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn sample(screen: ScreenMode, role: Option<&str>) -> StatusInfo {
        StatusInfo {
            model: "deepseek-chat".to_string(),
            mode: ApprovalMode::Auto,
            cwd: "~/projects/aichat".to_string(),
            role: role.map(str::to_string),
            screen,
        }
    }

    #[test]
    fn status_line_is_silent_in_pipe() {
        assert!(status_line(&sample(ScreenMode::Inline, Some("coder")), 120, false).is_none());
    }

    #[test]
    fn status_line_shows_all_fields_at_80_columns() {
        let line = status_line(&sample(ScreenMode::Inline, Some("coder")), 80, true).unwrap();
        assert_eq!(
            sanitize(&line),
            "deepseek-chat · auto · ~/projects/aichat · coder · inline"
        );
    }

    #[test]
    fn status_line_hides_role_and_screen_below_80_columns() {
        let line = status_line(&sample(ScreenMode::Fullscreen, Some("coder")), 79, true).unwrap();
        assert_eq!(sanitize(&line), "deepseek-chat · auto · ~/projects/aichat");
    }

    #[test]
    fn status_line_omits_role_when_absent_or_empty() {
        let info = sample(ScreenMode::Inline, None);
        let line = status_line(&info, 120, true).unwrap();
        assert_eq!(
            sanitize(&line),
            "deepseek-chat · auto · ~/projects/aichat · inline"
        );
        let info = sample(ScreenMode::Inline, Some("  "));
        let line = status_line(&info, 120, true).unwrap();
        assert_eq!(
            sanitize(&line),
            "deepseek-chat · auto · ~/projects/aichat · inline"
        );
    }

    #[test]
    fn status_line_drops_cwd_next_when_too_narrow() {
        let line = status_line(&sample(ScreenMode::Inline, None), 40, true).unwrap();
        assert_eq!(sanitize(&line), "deepseek-chat · auto · ~/projects/aichat");
        let line = status_line(&sample(ScreenMode::Inline, None), 39, true).unwrap();
        assert_eq!(sanitize(&line), "deepseek-chat · auto");
        let line = status_line(&sample(ScreenMode::Inline, None), 20, true).unwrap();
        assert_eq!(sanitize(&line), "deepseek-chat · auto");
        let line = status_line(&sample(ScreenMode::Inline, None), 19, true).unwrap();
        assert_eq!(sanitize(&line), "deepseek-chat");
    }

    #[test]
    fn status_line_fits_exactly_at_display_width_boundary() {
        let info = StatusInfo {
            model: "m".repeat(70),
            mode: ApprovalMode::Auto,
            cwd: "~".to_string(),
            role: None,
            screen: ScreenMode::Fullscreen,
        };
        let line = status_line(&info, 94, true).unwrap();
        let plain = sanitize(&line);
        assert!(plain.ends_with("· fullscreen"), "got: {plain}");
        assert_eq!(display_width(&plain), 94);
        let line = status_line(&info, 93, true).unwrap();
        assert!(!sanitize(&line).contains("fullscreen"));
    }

    #[test]
    fn status_line_omits_empty_cwd() {
        let mut info = sample(ScreenMode::Inline, Some("coder"));
        info.cwd = String::new();
        let line = status_line(&info, 120, true).unwrap();
        assert_eq!(sanitize(&line), "deepseek-chat · auto · coder · inline");
    }

    #[test]
    fn status_line_truncates_model_with_ellipsis() {
        let line = status_line(&sample(ScreenMode::Inline, None), 8, true).unwrap();
        assert_eq!(sanitize(&line), "deepsee…");
    }

    #[test]
    fn status_line_truncates_multibyte_model_without_splitting_chars() {
        let mut info = sample(ScreenMode::Inline, None);
        info.model = "模型名字很长".to_string();
        let line = status_line(&info, 7, true).unwrap();
        assert_eq!(sanitize(&line), "模型名…");
    }

    #[test]
    fn status_line_sanitizes_fields_and_flattens_newlines() {
        let mut info = sample(ScreenMode::Inline, Some("\x1b[31mevil\x1b[0m"));
        info.model = "m\x1b[2J\nx".to_string();
        let line = status_line(&info, 120, true).unwrap();
        let plain = sanitize(&line);
        assert!(plain.starts_with("m x · auto"), "got: {plain}");
        assert!(plain.ends_with("· evil · inline"), "got: {plain}");
    }

    #[test]
    fn status_line_shows_fullscreen_label() {
        let line = status_line(&sample(ScreenMode::Fullscreen, None), 120, true).unwrap();
        assert!(sanitize(&line).ends_with("· fullscreen"));
    }

    #[test]
    fn current_cwd_is_not_empty() {
        assert!(!current_cwd().is_empty());
    }

    #[test]
    fn print_status_line_is_silent_without_tty() {
        print_status_line(&sample(ScreenMode::Inline, Some("coder")));
    }

    #[test]
    fn shorten_cwd_uses_tilde_for_home_and_keeps_last_two_components() {
        let home = Path::new("/home/u");
        assert_eq!(shorten_cwd(Path::new("/home/u"), Some(home)), "~");
        assert_eq!(
            shorten_cwd(Path::new("/home/u/aichat"), Some(home)),
            "~/aichat"
        );
        assert_eq!(
            shorten_cwd(Path::new("/home/u/projects/aichat"), Some(home)),
            "~/projects/aichat"
        );
        assert_eq!(shorten_cwd(Path::new("/home/u/a/b/c"), Some(home)), "~/b/c");
    }

    #[test]
    fn shorten_cwd_outside_home_keeps_last_two_components() {
        let home = Path::new("/home/u");
        assert_eq!(
            shorten_cwd(Path::new("/usr/local/share"), Some(home)),
            "…/local/share"
        );
        assert_eq!(shorten_cwd(Path::new("/tmp"), Some(home)), "/tmp");
        assert_eq!(shorten_cwd(Path::new("/"), Some(home)), "/");
        assert_eq!(
            shorten_cwd(Path::new("/usr/local/share"), None),
            "…/local/share"
        );
    }
}
