/// Matches a glob over `/`-separated paths: `*` (anything but `/`), `**`
/// (anything, including `/`; `**/` also matches zero directories) and `?`
/// (one char that is not `/`).
pub(crate) fn glob_match(pattern: &str, path: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let path: Vec<char> = path.chars().collect();
    match_chars(&pattern, &path)
}

fn match_chars(pattern: &[char], path: &[char]) -> bool {
    if pattern.is_empty() {
        return path.is_empty();
    }
    if pattern.len() >= 2 && pattern[0] == '*' && pattern[1] == '*' {
        let rest = &pattern[2..];
        if rest.first() == Some(&'/') {
            let after = &rest[1..];
            if match_chars(after, path) {
                return true;
            }
            for i in 0..path.len() {
                if path[i] == '/' && match_chars(after, &path[i + 1..]) {
                    return true;
                }
            }
            return false;
        }
        for i in 0..=path.len() {
            if match_chars(rest, &path[i..]) {
                return true;
            }
        }
        return false;
    }
    match pattern[0] {
        '*' => {
            let rest = &pattern[1..];
            if match_chars(rest, path) {
                return true;
            }
            for i in 0..path.len() {
                if path[i] == '/' {
                    break;
                }
                if match_chars(rest, &path[i + 1..]) {
                    return true;
                }
            }
            false
        }
        '?' => !path.is_empty() && path[0] != '/' && match_chars(&pattern[1..], &path[1..]),
        c => !path.is_empty() && path[0] == c && match_chars(&pattern[1..], &path[1..]),
    }
}

/// `applyTo` holds one glob or a comma-separated list of globs.
pub(crate) fn matches_apply_to(apply_to: &str, targets: &[String]) -> bool {
    apply_to
        .split(',')
        .map(str::trim)
        .filter(|pattern| !pattern.is_empty())
        .any(|pattern| targets.iter().any(|target| glob_match(pattern, target)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_stays_inside_one_segment() {
        assert!(glob_match("*.rs", "lib.rs"));
        assert!(!glob_match("*.rs", "src/lib.rs"));
        assert!(glob_match("src/*.rs", "src/lib.rs"));
        assert!(!glob_match("src/*.rs", "src/a/lib.rs"));
    }

    #[test]
    fn double_star_crosses_segments_and_matches_zero_dirs() {
        assert!(glob_match("**/*.rs", "lib.rs"));
        assert!(glob_match("**/*.rs", "src/a/lib.rs"));
        assert!(glob_match("**", "src/"));
        assert!(glob_match("src/**", "src/"));
        assert!(glob_match("src/**", "src/a/b.rs"));
        assert!(!glob_match("src/**", "docs/a.rs"));
    }

    #[test]
    fn question_mark_matches_one_non_slash_char() {
        assert!(glob_match("a?.rs", "ab.rs"));
        assert!(!glob_match("a?.rs", "a.rs"));
        assert!(!glob_match("a?b", "a/b"));
    }

    #[test]
    fn comma_separated_apply_to_matches_any_pattern() {
        let targets = vec!["src/".to_string(), "src/app.ts".to_string()];
        assert!(matches_apply_to("docs/**, src/**", &targets));
        assert!(matches_apply_to("**/*.ts", &targets));
        assert!(!matches_apply_to("docs/**", &targets));
        assert!(!matches_apply_to("", &targets));
    }
}
