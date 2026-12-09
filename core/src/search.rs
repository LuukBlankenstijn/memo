use std::cmp::Reverse;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use schemars::JsonSchema;
use serde::Serialize;

use crate::item::{Item, Kind};
use crate::markdown;

const SNIPPET_LENGTH: usize = 120;
const SNIPPET_LEAD: usize = 40;

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct Segment {
    pub text: String,
    pub highlight: bool,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Title,
    Body,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SearchResults {
    pub query: String,
    pub results: Vec<Hit>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Hit {
    pub kind: Kind,
    pub workspace: String,
    pub id: String,
    pub done: bool,
    pub matched: Field,
    pub title: Vec<Segment>,
    pub snippet: Option<Vec<Segment>>,
}

struct Ranked {
    title_score: Option<u32>,
    body_count: usize,
    updated: Option<jiff::Timestamp>,
    hit: Hit,
}

pub fn search(query: &str, candidates: Vec<(String, Item)>, limit: usize) -> SearchResults {
    let mut ranked = Vec::new();
    if !query.trim().is_empty() {
        let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
        let mut matcher = Matcher::new(Config::DEFAULT);
        let query_words = words(query);
        let mut buffer = Vec::new();
        let mut indices = Vec::new();
        for (workspace, item) in candidates {
            let body = markdown::parse(match item.kind {
                Kind::Todo => item.details(),
                Kind::Note => &item.body,
            });
            let title = match item.kind {
                Kind::Todo => item.text().to_string(),
                Kind::Note => body.title(),
            };
            indices.clear();
            let title_score = pattern.indices(
                Utf32Str::new(&title, &mut buffer),
                &mut matcher,
                &mut indices,
            );
            let body_text = body.plain();
            let body_count = if title_score.is_none() {
                occurrences(&body_text, &query_words)
            } else {
                0
            };
            if title_score.is_none() && body_count == 0 {
                continue;
            }
            indices.sort_unstable();
            indices.dedup();
            let hit = Hit {
                kind: item.kind,
                workspace,
                id: item.id.clone(),
                done: item.done,
                matched: if title_score.is_some() {
                    Field::Title
                } else {
                    Field::Body
                },
                title: highlight_chars(&title, &indices),
                snippet: title_score
                    .is_none()
                    .then(|| snippet(&body_text, &query_words)),
            };
            ranked.push(Ranked {
                title_score,
                body_count,
                updated: item.updated,
                hit,
            });
        }
    }
    ranked.sort_by_key(|r| {
        (
            r.title_score.is_none(),
            Reverse(r.title_score),
            Reverse(r.body_count),
            Reverse(r.updated),
            r.hit.id.clone(),
        )
    });
    SearchResults {
        query: query.to_string(),
        results: ranked.into_iter().take(limit).map(|r| r.hit).collect(),
    }
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn occurrences(text: &str, query_words: &[String]) -> usize {
    if query_words.is_empty() {
        return 0;
    }
    let text_words = words(text);
    let counts: Vec<usize> = query_words
        .iter()
        .map(|query| text_words.iter().filter(|word| *word == query).count())
        .collect();
    if counts.contains(&0) {
        0
    } else {
        counts.iter().sum()
    }
}

fn highlight_chars(text: &str, indices: &[u32]) -> Vec<Segment> {
    let mut segments: Vec<Segment> = Vec::new();
    for (index, c) in text.chars().enumerate() {
        let highlight = u32::try_from(index).is_ok_and(|i| indices.binary_search(&i).is_ok());
        match segments.last_mut() {
            Some(last) if last.highlight == highlight => last.text.push(c),
            _ => segments.push(Segment {
                text: c.to_string(),
                highlight,
            }),
        }
    }
    segments
}

fn word_spans(line: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (index, c) in line
        .char_indices()
        .chain(std::iter::once((line.len(), ' ')))
    {
        match (start, c.is_alphanumeric()) {
            (None, true) => start = Some(index),
            (Some(begin), false) => {
                spans.push((begin, index));
                start = None;
            }
            _ => {}
        }
    }
    spans
}

fn snippet(text: &str, query_words: &[String]) -> Vec<Segment> {
    let is_match = |word: &str| query_words.contains(&word.to_lowercase());
    let (line, first) = text
        .lines()
        .find_map(|line| {
            word_spans(line)
                .into_iter()
                .find(|&(start, end)| is_match(&line[start..end]))
                .map(|(start, _)| (line, start))
        })
        .unwrap_or((text, 0));
    let line = line.trim();
    let first = line[..first.min(line.len())].chars().count();
    let skip = first.saturating_sub(SNIPPET_LEAD);
    let mut window: String = line.chars().skip(skip).take(SNIPPET_LENGTH).collect();
    if skip > 0 {
        window.insert(0, '…');
    }
    if line.chars().count() > skip + SNIPPET_LENGTH {
        window.push('…');
    }
    let mut segments = Vec::new();
    let mut cursor = 0;
    for (start, end) in word_spans(&window) {
        if is_match(&window[start..end]) {
            if cursor < start {
                segments.push(Segment {
                    text: window[cursor..start].to_string(),
                    highlight: false,
                });
            }
            segments.push(Segment {
                text: window[start..end].to_string(),
                highlight: true,
            });
            cursor = end;
        }
    }
    if cursor < window.len() {
        segments.push(Segment {
            text: window[cursor..].to_string(),
            highlight: false,
        });
    }
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    fn todo(id: &str, text: &str) -> (String, Item) {
        ("work".to_string(), Item::parse(Kind::Todo, id.into(), text))
    }

    #[test]
    fn title_hits_rank_above_body_hits() {
        let results = search(
            "milk",
            vec![
                todo("A", "Groceries\n\nget milk and eggs\n"),
                todo("B", "Buy milk\n"),
                todo("C", "Mail kids\n"),
                todo("D", "Nothing here\n\nmilky way\n"),
            ],
            10,
        );
        let ids: Vec<_> = results.results.iter().map(|hit| hit.id.as_str()).collect();
        assert_eq!(ids, ["B", "C", "A"]);
        assert_eq!(
            results.results[0].title,
            [
                Segment {
                    text: "Buy ".into(),
                    highlight: false
                },
                Segment {
                    text: "milk".into(),
                    highlight: true
                },
            ]
        );
        assert_eq!(
            results.results[2].snippet.as_deref().unwrap(),
            [
                Segment {
                    text: "get ".into(),
                    highlight: false
                },
                Segment {
                    text: "milk".into(),
                    highlight: true
                },
                Segment {
                    text: " and eggs".into(),
                    highlight: false
                },
            ]
        );
    }

    #[test]
    fn body_hits_need_every_word() {
        let results = search(
            "eggs bacon",
            vec![todo("A", "Groceries\n\nget milk and eggs\n")],
            10,
        );
        assert!(results.results.is_empty());
    }

    #[test]
    fn long_snippets_are_cut_around_the_match() {
        let line = format!("{} needle {}", "a ".repeat(60), "b ".repeat(80));
        let segments = snippet(&line, &["needle".to_string()]);
        let text: String = segments.iter().map(|s| s.text.as_str()).collect();
        assert!(text.starts_with('…') && text.ends_with('…'));
        assert!(segments.iter().any(|s| s.highlight && s.text == "needle"));
    }
}
