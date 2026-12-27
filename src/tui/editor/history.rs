use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 1000;

/// One entry per line: backslash escapes keep a multi-line message in one record.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

fn decode(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn trim_oldest(mut entries: Vec<String>) -> Vec<String> {
    if entries.len() > MAX_ENTRIES {
        let overflow = entries.len() - MAX_ENTRIES;
        entries.drain(..overflow);
    }
    entries
}

fn load_entries(path: &Path) -> Vec<String> {
    let Ok(content) = fs::read_to_string(path) else {
        return vec![];
    };
    let entries = content
        .lines()
        .map(decode)
        .filter(|entry| !entry.trim().is_empty())
        .collect();
    trim_oldest(entries)
}

#[derive(Debug, Default, Clone)]
pub(crate) struct History {
    entries: Vec<String>,
    path: Option<PathBuf>,
}

impl History {
    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        Self::default()
    }

    pub(crate) fn open(path: PathBuf) -> Self {
        let entries = load_entries(&path);
        Self {
            entries,
            path: Some(path),
        }
    }

    #[cfg(test)]
    pub(crate) fn entries(&self) -> &[String] {
        &self.entries
    }

    pub(crate) fn get(&self, index: usize) -> Option<&str> {
        self.entries.get(index).map(String::as_str)
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Appends `text` (blank entries are ignored), keeps the newest 1000 and
    /// rewrites the file. Write errors are ignored: history is best effort and
    /// must never break the REPL.
    pub(crate) fn add(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        self.entries.push(text.to_string());
        self.entries = trim_oldest(std::mem::take(&mut self.entries));
        if let Some(path) = &self.path {
            let _ = self.save(path);
        }
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut options = OpenOptions::new();
        options.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path)?;
        for entry in &self.entries {
            writeln!(file, "{}", encode(entry))?;
        }
        file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("aichat-history-{name}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn encode_decode_round_trips_multiline_and_backslashes() {
        for text in [
            "plain",
            "two\nlines",
            "trailing\\",
            "literal \\n stays literal",
            "a\r\nb",
            "tab\there",
        ] {
            assert_eq!(decode(&encode(text)), text);
        }
    }

    #[test]
    fn add_ignores_blank_entries() {
        let mut history = History::in_memory();
        history.add("");
        history.add("   \n\t");
        history.add("first");
        assert_eq!(history.entries(), &["first".to_string()]);
        assert_eq!(history.len(), 1);
        assert!(!history.is_empty());
    }

    #[test]
    fn add_caps_at_1000_dropping_oldest() {
        let mut history = History::in_memory();
        for i in 0..MAX_ENTRIES + 5 {
            history.add(&format!("entry {i}"));
        }
        assert_eq!(history.len(), MAX_ENTRIES);
        assert_eq!(history.get(0), Some("entry 5"));
        let expected = format!("entry {}", MAX_ENTRIES + 4);
        assert_eq!(history.get(MAX_ENTRIES - 1), Some(expected.as_str()));
    }

    #[test]
    fn file_persists_multiline_entries_across_reopen() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("history.txt");

        let mut history = History::open(path.clone());
        history.add("first line\nsecond line");
        history.add("with \\ backslash");
        drop(history);

        let history = History::open(path);
        assert_eq!(
            history.entries(),
            &[
                "first line\nsecond line".to_string(),
                "with \\ backslash".to_string()
            ]
        );
        let raw = fs::read_to_string(dir.join("history.txt")).unwrap();
        assert_eq!(raw.lines().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_file_starts_empty() {
        let dir = temp_dir("missing");
        let history = History::open(dir.join("nope.txt"));
        assert!(history.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn history_file_is_created_with_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("perms");
        let path = dir.join("history.txt");
        let mut history = History::open(path.clone());
        history.add("secret-ish user text");
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        fs::remove_dir_all(dir).unwrap();
    }
}
