use pulldown_cmark::{CodeBlockKind, Event, OffsetIter, Options, Parser, Tag};
use schemars::JsonSchema;
use serde::Serialize;

use crate::error::{Error, Result};

#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Heading {
        level: u8,
        content: Vec<Inline>,
    },
    Paragraph {
        content: Vec<Inline>,
    },
    List {
        ordered: bool,
        start: Option<u64>,
        items: Vec<ListItem>,
    },
    Code {
        lang: Option<String>,
        text: String,
    },
    Quote {
        blocks: Vec<Block>,
    },
    Rule,
    Math {
        text: String,
    },
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct ListItem {
    pub check: Option<Check>,
    pub blocks: Vec<Block>,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub struct Check {
    pub index: u32,
    pub checked: bool,
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Inline {
    Text { text: String },
    Emphasis { content: Vec<Inline> },
    Strong { content: Vec<Inline> },
    Strikethrough { content: Vec<Inline> },
    Code { text: String },
    Link { url: String, content: Vec<Inline> },
    Break,
    Math { text: String },
}

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, JsonSchema)]
pub struct Checklist {
    pub done: u32,
    pub total: u32,
}

pub struct Markdown {
    pub blocks: Vec<Block>,
    pub checklist: Checklist,
}

const UNTITLED: &str = "Untitled";
const TITLE_LENGTH: usize = 80;
const EXCERPT_LENGTH: usize = 140;

fn parser(text: &str) -> OffsetIter<'_> {
    Parser::new_ext(
        text,
        Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_MATH,
    )
    .into_offset_iter()
}

pub fn parse(text: &str) -> Markdown {
    let mut builder = Builder {
        events: parser(text),
        open_items: Vec::new(),
        checklist: Checklist::default(),
        display_math: 0,
    };
    let blocks = builder.blocks();
    Markdown {
        blocks,
        checklist: builder.checklist,
    }
}

pub fn set_check(text: &str, index: usize, checked: bool) -> Result<String> {
    let marker = parser(text)
        .filter_map(|(event, range)| matches!(event, Event::TaskListMarker(_)).then_some(range))
        .nth(index)
        .ok_or_else(|| Error::NotFound(format!("checklist item {index}")))?;
    let open = marker.start + text[marker.clone()].find('[').expect("marker has [");
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..open]);
    out.push_str(if checked { "[x]" } else { "[ ]" });
    out.push_str(&text[open + 3..]);
    Ok(out)
}

impl Markdown {
    fn title_block(&self) -> Option<usize> {
        self.blocks
            .iter()
            .position(|block| matches!(block, Block::Heading { level: 1, .. }))
    }

    pub fn title(&self) -> String {
        let title = match self.title_block() {
            Some(index) => plain_block(&self.blocks[index]),
            None => self.blocks.first().map(plain_block).unwrap_or_default(),
        };
        let first_line = title.lines().next().unwrap_or("").trim();
        if first_line.is_empty() {
            UNTITLED.to_string()
        } else {
            cut(first_line, TITLE_LENGTH)
        }
    }

    pub fn excerpt(&self) -> String {
        let skip = self.title_block().unwrap_or(0);
        let text: Vec<String> = self
            .blocks
            .iter()
            .enumerate()
            .filter(|&(index, _)| index != skip)
            .map(|(_, block)| plain_block(block))
            .collect();
        let collapsed = text
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        cut(&collapsed, EXCERPT_LENGTH)
    }

    pub fn plain(&self) -> String {
        plain_blocks(&self.blocks, "")
    }
}

fn cut(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
}

struct Builder<'a> {
    events: OffsetIter<'a>,
    open_items: Vec<Option<Check>>,
    checklist: Checklist,
    display_math: usize,
}

impl<'a> Builder<'a> {
    fn next(&mut self) -> Option<Event<'a>> {
        self.events.next().map(|(event, _)| event)
    }

    fn blocks(&mut self) -> Vec<Block> {
        let mut blocks = Vec::new();
        let mut loose = Vec::new();
        while let Some(event) = self.next() {
            match event {
                Event::End(_) => break,
                Event::Rule => {
                    flush(&mut loose, &mut blocks);
                    blocks.push(Block::Rule);
                }
                Event::Start(tag) if is_block(&tag) => {
                    flush(&mut loose, &mut blocks);
                    let block = self.block(tag);
                    blocks.extend(block);
                }
                other => self.inline(other, &mut loose),
            }
        }
        flush(&mut loose, &mut blocks);
        blocks
    }

    fn block(&mut self, tag: Tag<'_>) -> Option<Block> {
        Some(match tag {
            Tag::Paragraph => {
                let before = self.display_math;
                let content = self.inlines();
                match content.as_slice() {
                    [Inline::Math { text }] if self.display_math == before + 1 => {
                        Block::Math { text: text.clone() }
                    }
                    _ => Block::Paragraph { content },
                }
            }
            Tag::Heading { level, .. } => Block::Heading {
                level: level as u8,
                content: self.inlines(),
            },
            Tag::BlockQuote(_) => Block::Quote {
                blocks: self.blocks(),
            },
            Tag::CodeBlock(kind) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split_whitespace().next().map(str::to_string)
                    }
                    CodeBlockKind::Indented => None,
                };
                let text = self.text();
                if lang.as_deref() == Some("math") {
                    Block::Math {
                        text: text.trim_end().to_string(),
                    }
                } else {
                    Block::Code { lang, text }
                }
            }
            Tag::HtmlBlock => Block::Paragraph {
                content: vec![Inline::Text {
                    text: self.text().trim_end().to_string(),
                }],
            },
            Tag::List(start) => Block::List {
                ordered: start.is_some(),
                start,
                items: self.items(),
            },
            _ => {
                self.blocks();
                return None;
            }
        })
    }

    fn items(&mut self) -> Vec<ListItem> {
        let mut items = Vec::new();
        while let Some(event) = self.next() {
            match event {
                Event::Start(Tag::Item) => {
                    self.open_items.push(None);
                    let blocks = self.blocks();
                    let check = self.open_items.pop().flatten();
                    items.push(ListItem { check, blocks });
                }
                _ => break,
            }
        }
        items
    }

    fn text(&mut self) -> String {
        let mut text = String::new();
        while let Some(event) = self.next() {
            match event {
                Event::Text(t) | Event::Html(t) => text.push_str(&t),
                _ => break,
            }
        }
        text
    }

    fn inlines(&mut self) -> Vec<Inline> {
        let mut inlines = Vec::new();
        while let Some(event) = self.next() {
            if let Event::End(_) = event {
                break;
            }
            self.inline(event, &mut inlines);
        }
        inlines
    }

    fn inline(&mut self, event: Event<'_>, out: &mut Vec<Inline>) {
        match event {
            Event::InlineHtml(html) if is_line_break(&html) => out.push(Inline::Break),
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                push_text(out, &text)
            }
            Event::SoftBreak => push_text(out, " "),
            Event::HardBreak => out.push(Inline::Break),
            Event::Code(text) => out.push(Inline::Code {
                text: text.to_string(),
            }),
            Event::InlineMath(text) => out.push(Inline::Math {
                text: text.to_string(),
            }),
            Event::DisplayMath(text) => {
                self.display_math += 1;
                out.push(Inline::Math {
                    text: text.trim().to_string(),
                })
            }
            Event::TaskListMarker(checked) => {
                if let Some(slot @ None) = self.open_items.last_mut() {
                    *slot = Some(Check {
                        index: self.checklist.total,
                        checked,
                    });
                    self.checklist.total += 1;
                    self.checklist.done += u32::from(checked);
                }
            }
            Event::Start(Tag::Emphasis) => out.push(Inline::Emphasis {
                content: self.inlines(),
            }),
            Event::Start(Tag::Strong) => out.push(Inline::Strong {
                content: self.inlines(),
            }),
            Event::Start(Tag::Strikethrough) => out.push(Inline::Strikethrough {
                content: self.inlines(),
            }),
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                out.push(Inline::Link {
                    url: dest_url.to_string(),
                    content: self.inlines(),
                })
            }
            Event::Start(_) => {
                for inline in self.inlines() {
                    match inline {
                        Inline::Text { text } => push_text(out, &text),
                        other => out.push(other),
                    }
                }
            }
            _ => {}
        }
    }
}

fn is_block(tag: &Tag<'_>) -> bool {
    !matches!(
        tag,
        Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. }
            | Tag::Image { .. }
    )
}

fn is_line_break(html: &str) -> bool {
    let tag = html.to_ascii_lowercase();
    matches!(tag.as_str(), "<br>" | "<br/>" | "<br />")
}

fn push_text(out: &mut Vec<Inline>, text: &str) {
    if let Some(Inline::Text { text: last }) = out.last_mut() {
        last.push_str(text);
    } else {
        out.push(Inline::Text {
            text: text.to_string(),
        });
    }
}

fn flush(loose: &mut Vec<Inline>, blocks: &mut Vec<Block>) {
    if !loose.is_empty() {
        blocks.push(Block::Paragraph {
            content: std::mem::take(loose),
        });
    }
}

pub fn plain_inlines(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Text { text } | Inline::Code { text } => out.push_str(text),
            Inline::Emphasis { content }
            | Inline::Strong { content }
            | Inline::Strikethrough { content }
            | Inline::Link { content, .. } => out.push_str(&plain_inlines(content)),
            Inline::Break => out.push('\n'),
            Inline::Math { text } => {
                out.push('$');
                out.push_str(text);
                out.push('$');
            }
        }
    }
    out
}

fn plain_block(block: &Block) -> String {
    plain_blocks(std::slice::from_ref(block), "")
}

fn plain_blocks(blocks: &[Block], indent: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for block in blocks {
        match block {
            Block::Heading { content, .. } | Block::Paragraph { content } => lines.extend(
                plain_inlines(content)
                    .lines()
                    .map(|l| format!("{indent}{l}")),
            ),
            Block::Code { text, .. } => {
                lines.extend(text.trim_end().lines().map(|l| format!("{indent}{l}")))
            }
            Block::Quote { blocks } => lines.push(plain_blocks(blocks, indent)),
            Block::Rule => lines.push(format!("{indent}———")),
            Block::Math { text } => lines.push(format!("{indent}$${text}$$")),
            Block::List { start, items, .. } => {
                for (number, item) in items.iter().enumerate() {
                    let marker = match (item.check, start) {
                        (Some(Check { checked: true, .. }), _) => "☑ ".to_string(),
                        (Some(Check { checked: false, .. }), _) => "☐ ".to_string(),
                        (None, Some(start)) => format!("{}. ", start + number as u64),
                        (None, None) => "• ".to_string(),
                    };
                    let nested = format!("{indent}{}", " ".repeat(marker.chars().count()));
                    let body = plain_blocks(&item.blocks, &nested);
                    let body = body.strip_prefix(nested.as_str()).unwrap_or(&body);
                    lines.push(format!("{indent}{marker}{body}"));
                }
            }
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "# Shopping\n\nFor *Saturday*.\n\n- [ ] milk\n- [x] bread\n  - [ ] rye\n- plain\n\n1. one\n\n```sh\nls\n```\n";

    #[test]
    fn br_tags_are_line_breaks() {
        for tag in ["<br>", "<br/>", "<BR />"] {
            let markdown = parse(&format!("one{tag}two\n"));
            assert_eq!(markdown.plain(), "one\ntwo");
        }
        assert_eq!(parse("one<b>two</b>\n").plain(), "one<b>two</b>");
    }

    #[test]
    fn builds_structure_with_numbered_checks() {
        let markdown = parse(NOTE);
        assert_eq!(markdown.title(), "Shopping");
        assert_eq!(markdown.checklist, Checklist { done: 1, total: 3 });
        let Block::List { items, .. } = &markdown.blocks[2] else {
            panic!("expected list, got {:?}", markdown.blocks[2]);
        };
        assert_eq!(
            items[0].check,
            Some(Check {
                index: 0,
                checked: false
            })
        );
        assert_eq!(
            items[1].check,
            Some(Check {
                index: 1,
                checked: true
            })
        );
        assert_eq!(items[2].check, None);
        let Block::List { items: nested, .. } = &items[1].blocks[1] else {
            panic!("expected nested list");
        };
        assert_eq!(
            nested[0].check,
            Some(Check {
                index: 2,
                checked: false
            })
        );
        assert_eq!(
            markdown.plain(),
            "Shopping\nFor Saturday.\n☐ milk\n☑ bread\n  ☐ rye\n• plain\n1. one\nls"
        );
        assert_eq!(
            markdown.excerpt(),
            "For Saturday. ☐ milk ☑ bread ☐ rye • plain 1. one ls"
        );
    }

    #[test]
    fn set_check_rewrites_only_the_marker() {
        let toggled = set_check(NOTE, 2, true).unwrap();
        assert_eq!(toggled, NOTE.replace("  - [ ] rye", "  - [x] rye"));
        let toggled = set_check(&toggled, 1, false).unwrap();
        assert!(toggled.contains("- [ ] bread"));
        assert!(matches!(set_check(NOTE, 3, true), Err(Error::NotFound(_))));
    }

    #[test]
    fn title_falls_back_to_first_block() {
        assert_eq!(
            parse("just **text** here\nsecond").title(),
            "just text here second"
        );
        assert_eq!(parse("").title(), "Untitled");
        assert_eq!(parse("## Sub\n\nbody").title(), "Sub");
    }

    fn math_blocks(source: &str) -> Vec<Block> {
        parse(source).blocks
    }

    fn math(text: &str) -> Block {
        Block::Math {
            text: text.to_string(),
        }
    }

    #[test]
    fn display_math_alone_in_a_paragraph_is_a_block() {
        for source in ["$$x^2$$", "$$\nx^2\n$$", "```math\nx^2\n```"] {
            assert_eq!(math_blocks(source), vec![math("x^2")], "{source:?}");
        }
    }

    #[test]
    fn math_inside_text_stays_inline() {
        let Block::Paragraph { content } = &math_blocks("Area $\\pi r^2$ and $$e$$ too")[0] else {
            panic!("expected a paragraph");
        };
        assert_eq!(
            content,
            &vec![
                Inline::Text {
                    text: "Area ".to_string()
                },
                Inline::Math {
                    text: "\\pi r^2".to_string()
                },
                Inline::Text {
                    text: " and ".to_string()
                },
                Inline::Math {
                    text: "e".to_string()
                },
                Inline::Text {
                    text: " too".to_string()
                },
            ]
        );
        assert_eq!(
            parse("Area $\\pi r^2$\n\n$$e$$").plain(),
            "Area $\\pi r^2$\n$$e$$"
        );
    }

    #[test]
    fn prices_are_not_math() {
        let source = "costs $5 and $6";
        assert_eq!(
            math_blocks(source),
            vec![Block::Paragraph {
                content: vec![Inline::Text {
                    text: source.to_string()
                }]
            }]
        );
        assert_eq!(
            math_blocks("$5-$6"),
            vec![Block::Paragraph {
                content: vec![
                    Inline::Math {
                        text: "5-".to_string()
                    },
                    Inline::Text {
                        text: "6".to_string()
                    }
                ]
            }]
        );
    }
}
