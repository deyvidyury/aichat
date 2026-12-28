use std::collections::HashMap;

/// Parses a leading YAML frontmatter block (`---` ... `---`). Returns the
/// top-level scalar keys and the body after the closing delimiter. Text without
/// a leading delimiter has no frontmatter.
pub(crate) fn parse_frontmatter(text: &str) -> Result<(HashMap<String, String>, &str), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut chunks = text.split_inclusive('\n');
    let Some(first) = chunks.next() else {
        return Ok((HashMap::new(), text));
    };
    if line_of(first) != "---" {
        return Ok((HashMap::new(), text));
    }
    let mut offset = first.len();
    let mut lines = Vec::new();
    let mut closed = false;
    for chunk in chunks {
        offset += chunk.len();
        let line = line_of(chunk);
        if line == "---" {
            closed = true;
            break;
        }
        lines.push(line);
    }
    if !closed {
        return Err("unterminated frontmatter".into());
    }
    let meta = parse_lines(&lines)?;
    Ok((meta, &text[offset..]))
}

fn line_of(chunk: &str) -> &str {
    chunk.trim_end_matches('\n').trim_end_matches('\r')
}

fn parse_lines(lines: &[&str]) -> Result<HashMap<String, String>, String> {
    let mut meta = HashMap::new();
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }
        if raw.starts_with(' ') || raw.starts_with('\t') {
            return Err(format!("invalid frontmatter line: {trimmed}"));
        }
        let Some((key, value)) = raw.split_once(':') else {
            return Err(format!("invalid frontmatter line: {trimmed}"));
        };
        let key = key.trim();
        if key.is_empty() || key.chars().any(char::is_whitespace) {
            return Err(format!("invalid frontmatter line: {trimmed}"));
        }
        let value = value.trim();
        i += 1;

        let mut cont: Vec<&str> = Vec::new();
        while i < lines.len() {
            let next = lines[i];
            if next.starts_with(' ') || next.starts_with('\t') {
                cont.push(next.trim());
                i += 1;
            } else if next.trim().is_empty() && !cont.is_empty() {
                cont.push("");
                i += 1;
            } else {
                break;
            }
        }
        while cont.last() == Some(&"") {
            cont.pop();
        }

        let parsed = match value {
            "" => String::new(),
            "|" | "|-" | "|+" => cont.join("\n").trim_end().to_string(),
            ">" | ">-" | ">+" => fold(&cont),
            v if v.starts_with('"') || v.starts_with('\'') => {
                let joined = if cont.is_empty() {
                    v.to_string()
                } else {
                    format!("{v} {}", cont.join(" "))
                };
                unquote(&joined)?
            }
            v => {
                let mut text = v.to_string();
                if !cont.is_empty() {
                    text.push(' ');
                    text.push_str(&cont.join(" "));
                }
                strip_comment(&text).trim().to_string()
            }
        };
        meta.insert(key.to_string(), parsed);
    }
    Ok(meta)
}

fn fold(lines: &[&str]) -> String {
    let mut out = String::new();
    let mut after_blank = true;
    for line in lines {
        if line.is_empty() {
            out.push('\n');
            after_blank = true;
            continue;
        }
        if !after_blank && !out.ends_with('\n') {
            out.push(' ');
        }
        out.push_str(line);
        after_blank = false;
    }
    out.trim().to_string()
}

fn strip_comment(text: &str) -> &str {
    let mut prev_blank = true;
    for (index, c) in text.char_indices() {
        if c == '#' && prev_blank {
            return &text[..index];
        }
        prev_blank = c.is_whitespace();
    }
    text
}

fn unquote(text: &str) -> Result<String, String> {
    let mut chars = text.chars();
    let Some(quote) = chars.next() else {
        return Ok(String::new());
    };
    if quote != '"' && quote != '\'' {
        return Ok(text.to_string());
    }
    let rest = chars.as_str();
    if let Some(inner) = rest.strip_suffix(quote) {
        if quote == '\'' {
            return Ok(inner.replace("''", "'"));
        }
        let mut out = String::with_capacity(inner.len());
        let mut it = inner.chars();
        while let Some(c) = it.next() {
            if c == '\\' {
                match it.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some(other) => out.push(other),
                    None => return Err("unterminated escape in frontmatter".into()),
                }
            } else {
                out.push(c);
            }
        }
        Ok(out)
    } else {
        Err("unterminated quoted value in frontmatter".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_frontmatter_returns_full_text() {
        let (meta, body) = parse_frontmatter("# title\nhello").unwrap();
        assert!(meta.is_empty());
        assert_eq!(body, "# title\nhello");
    }

    #[test]
    fn parses_simple_keys_and_body() {
        let text = "---\napplyTo: \"src/**\"\nname: demo\n---\n# Body\n";
        let (meta, body) = parse_frontmatter(text).unwrap();
        assert_eq!(meta.get("applyTo").unwrap(), "src/**");
        assert_eq!(meta.get("name").unwrap(), "demo");
        assert_eq!(body, "# Body\n");
    }

    #[test]
    fn parses_quotes_folded_literal_and_comments() {
        let text = concat!(
            "---\n",
            "single: 'it''s ok'\n",
            "double: \"a \\\"b\\\" c\"\n",
            "plain: value # comment\n",
            "folded: >\n  line one\n  line two\n",
            "literal: |\n  one\n  two\n",
            "metadata:\n  nested: ignored\n",
            "---\nbody"
        );
        let (meta, body) = parse_frontmatter(text).unwrap();
        assert_eq!(meta.get("single").unwrap(), "it's ok");
        assert_eq!(meta.get("double").unwrap(), "a \"b\" c");
        assert_eq!(meta.get("plain").unwrap(), "value");
        assert_eq!(meta.get("folded").unwrap(), "line one line two");
        assert_eq!(meta.get("literal").unwrap(), "one\ntwo");
        assert_eq!(meta.get("metadata").unwrap(), "");
        assert_eq!(body, "body");
    }

    #[test]
    fn handles_crlf_and_bom() {
        let text = "\u{feff}---\r\nname: x\r\n---\r\nbody\r\n";
        let (meta, body) = parse_frontmatter(text).unwrap();
        assert_eq!(meta.get("name").unwrap(), "x");
        assert_eq!(body, "body\r\n");
    }

    #[test]
    fn rejects_unterminated_and_malformed_frontmatter() {
        assert!(parse_frontmatter("---\nname: x\nbody").is_err());
        assert!(parse_frontmatter("---\nnot a key\n---\nbody").is_err());
        assert!(parse_frontmatter("---\n: empty key\n---\nbody").is_err());
        assert!(parse_frontmatter("---\nname: \"open\n---\nbody").is_err());
    }
}
