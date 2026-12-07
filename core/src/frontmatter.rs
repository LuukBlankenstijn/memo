#[derive(Clone, Debug, PartialEq)]
enum Line {
    Field { key: String, value: String },
    Other(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrontMatter {
    lines: Vec<Line>,
}

pub struct Document {
    pub front: FrontMatter,
    pub body: String,
    pub unterminated: bool,
}

pub fn split(text: &str) -> Document {
    let mut lines = text.split_inclusive('\n');
    let opens = lines.next().is_some_and(|first| first.trim_end() == "---");
    if !opens {
        return Document {
            front: FrontMatter::default(),
            body: text.to_string(),
            unterminated: false,
        };
    }
    let mut front = FrontMatter::default();
    let mut consumed = text.split_inclusive('\n').next().map_or(0, str::len);
    for line in lines {
        consumed += line.len();
        let line = line.trim_end_matches(['\n', '\r']);
        if line.trim_end() == "---" {
            return Document {
                front,
                body: text[consumed..].to_string(),
                unterminated: false,
            };
        }
        front.lines.push(parse_line(line));
    }
    Document {
        front: FrontMatter::default(),
        body: text.to_string(),
        unterminated: true,
    }
}

fn parse_line(line: &str) -> Line {
    let Some((key, rest)) = line.split_once(':') else {
        return Line::Other(line.to_string());
    };
    let valid_key = !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !valid_key || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return Line::Other(line.to_string());
    }
    Line::Field {
        key: key.to_string(),
        value: rest.trim().to_string(),
    }
}

impl FrontMatter {
    pub fn get(&self, key: &str) -> Option<String> {
        self.lines.iter().find_map(|line| match line {
            Line::Field { key: k, value } if k == key => decode(value),
            _ => None,
        })
    }

    pub fn raw(&self, key: &str) -> Option<&str> {
        self.lines.iter().find_map(|line| match line {
            Line::Field { key: k, value } if k == key => Some(value.as_str()),
            _ => None,
        })
    }

    pub fn duplicates(&self, known: &[&str]) -> Vec<String> {
        let mut seen = Vec::new();
        let mut duplicates = Vec::new();
        for line in &self.lines {
            if let Line::Field { key, .. } = line
                && known.contains(&key.as_str())
            {
                if seen.contains(key) {
                    duplicates.push(key.clone());
                } else {
                    seen.push(key.clone());
                }
            }
        }
        duplicates
    }

    pub fn set(&mut self, key: &str, value: Option<String>) {
        let existing = self
            .lines
            .iter()
            .position(|line| matches!(line, Line::Field { key: k, .. } if k == key));
        match (existing, value) {
            (Some(index), Some(value)) => {
                self.lines[index] = Line::Field {
                    key: key.to_string(),
                    value,
                }
            }
            (Some(index), None) => {
                self.lines.remove(index);
            }
            (None, Some(value)) => self.lines.push(Line::Field {
                key: key.to_string(),
                value,
            }),
            (None, None) => {}
        }
    }

    pub fn set_text(&mut self, key: &str, value: &str) {
        self.set(key, Some(encode(value)));
    }

    pub fn render(&self, known: &[&str]) -> String {
        let mut out = String::from("---\n");
        for key in known {
            if let Some(value) = self.raw(key) {
                push_line(&mut out, key, value);
            }
        }
        for line in &self.lines {
            match line {
                Line::Field { key, value } if !known.contains(&key.as_str()) => {
                    push_line(&mut out, key, value)
                }
                Line::Other(text) => {
                    out.push_str(text);
                    out.push('\n');
                }
                Line::Field { .. } => {}
            }
        }
        out.push_str("---\n");
        out
    }
}

fn push_line(out: &mut String, key: &str, value: &str) {
    out.push_str(key);
    out.push(':');
    if !value.is_empty() {
        out.push(' ');
        out.push_str(value);
    }
    out.push('\n');
}

fn decode(value: &str) -> Option<String> {
    let decoded = if let Some(inner) = quoted(value, '"') {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            match (c, chars.clone().next()) {
                ('\\', Some(next @ ('"' | '\\'))) => {
                    out.push(next);
                    chars.next();
                }
                _ => out.push(c),
            }
        }
        out
    } else if let Some(inner) = quoted(value, '\'') {
        inner.replace("''", "'")
    } else {
        match value {
            "" | "null" | "~" => return None,
            _ => value.to_string(),
        }
    };
    Some(decoded)
}

fn quoted(value: &str, quote: char) -> Option<&str> {
    value
        .strip_prefix(quote)
        .and_then(|rest| rest.strip_suffix(quote))
}

fn encode(value: &str) -> String {
    let plain = value.chars().next().is_some_and(|c| c.is_alphanumeric())
        && !value.ends_with(char::is_whitespace)
        && !value.contains(": ")
        && !value.contains(" #")
        && value.chars().all(|c| !c.is_control());
    if plain && !matches!(value, "null" | "true" | "false" | "~") {
        return value.to_string();
    }
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_unknown_lines_and_orders_known_fields() {
        let text = "---\r\nupdated: 2026-12-07T09:00:00Z\r\n# comment\r\ncolour: 'it''s red'\r\nid: A\r\n---\r\nbody\r\n";
        let doc = split(text);
        assert_eq!(doc.body, "body\r\n");
        assert_eq!(doc.front.get("colour").as_deref(), Some("it's red"));
        assert_eq!(
            doc.front.render(&["id", "updated"]),
            "---\nid: A\nupdated: 2026-12-07T09:00:00Z\n# comment\ncolour: 'it''s red'\n---\n"
        );
    }

    #[test]
    fn quotes_text_that_would_not_survive_as_a_plain_scalar() {
        let mut front = FrontMatter::default();
        front.set_text("id", "my: list");
        front.set_text("other", "true");
        front.set("done", Some("true".into()));
        let rendered = front.render(&["id"]);
        assert_eq!(
            rendered,
            "---\nid: \"my: list\"\nother: \"true\"\ndone: true\n---\n"
        );
        let reparsed = split(&rendered).front;
        assert_eq!(reparsed.get("id").as_deref(), Some("my: list"));
        assert_eq!(reparsed.get("other").as_deref(), Some("true"));
    }

    #[test]
    fn unterminated_front_matter_is_body() {
        let doc = split("---\nid: A\nno end\n");
        assert!(doc.unterminated);
        assert_eq!(doc.body, "---\nid: A\nno end\n");
    }
}
