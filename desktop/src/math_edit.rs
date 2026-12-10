use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::ops::Range;

use gpui_kit::*;
use markdown_editor::{
    BlockEditorEvent, BlockEditorState, BlockId, BlockKind, BlockPosition, BlockSelection,
    EditOrigin, EditorCommand, InputRule, MarkKind, MarkState,
};

const ATOM: char = '\u{FFFC}';
const ATOM_LEN: usize = ATOM.len_utf8();

thread_local! {
    static POINTER: Cell<bool> = const { Cell::new(false) };
    static CLICKED: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn pointer_down() {
    POINTER.with(|pointer| pointer.set(true));
}

pub fn formula_clicked(markdown: String) {
    CLICKED.with(|clicked| *clicked.borrow_mut() = Some(markdown));
}

pub fn input_rule_filter(_: InputRule, prefix: &str) -> bool {
    !inside_dollars(prefix)
}

fn inside_dollars(prefix: &str) -> bool {
    let mut open = false;
    let mut escaped = false;
    for c in prefix.chars() {
        match c {
            '\\' if !escaped => escaped = true,
            '$' if !escaped => open = !open,
            _ => escaped = false,
        }
        if c != '\\' {
            escaped = false;
        }
    }
    open
}

struct Reveal {
    block: BlockId,
    span: Range<usize>,
    inline: bool,
    formula: Option<String>,
    text: String,
    revision: u64,
}

pub struct MathEditing {
    editor: Entity<BlockEditorState>,
    reveal: Option<Reveal>,
    last_caret: Option<BlockPosition>,
    last_selection: Option<BlockSelection>,
    last_text: Option<(BlockId, String)>,
    last_revision: u64,
    last_origin: Option<EditOrigin>,
    math_blocks: HashSet<BlockId>,
    _events: Subscription,
}

impl MathEditing {
    pub fn new(editor: &Entity<BlockEditorState>, cx: &mut Context<Self>) -> Self {
        let events = cx.subscribe(
            editor,
            |this, _, event: &BlockEditorEvent, cx| match event {
                BlockEditorEvent::Changed { origin, .. } => this.last_origin = Some(*origin),
                BlockEditorEvent::SelectionChanged => this.sync(cx),
                _ => {}
            },
        );
        Self {
            editor: editor.clone(),
            reveal: None,
            last_caret: None,
            last_selection: None,
            last_text: None,
            last_revision: editor.read(cx).revision(),
            last_origin: None,
            math_blocks: HashSet::new(),
            _events: events,
        }
    }

    pub fn is_revealed(&self) -> bool {
        self.reveal.is_some()
    }

    pub fn finish(&mut self, cx: &mut Context<Self>) {
        self.collapse(cx);
        self.last_revision = self.editor.read(cx).revision();
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let revision = self.editor.read(cx).revision();
        let origin = self.last_origin.take();
        let pointer = POINTER.with(|pointer| pointer.replace(false));
        if revision != self.last_revision {
            if matches!(origin, Some(EditOrigin::Undo | EditOrigin::Redo)) {
                self.reveal = None;
                self.adopt(cx);
            } else {
                self.track(cx);
                if self.left(cx) {
                    self.collapse(cx);
                } else if matches!(origin, Some(EditOrigin::Typing | EditOrigin::Ime)) {
                    self.typed(cx);
                } else {
                    self.math_fence(cx);
                }
            }
        } else {
            if self.left(cx) {
                self.collapse(cx);
            }
            let selection = self.editor.read(cx).selection().clone();
            if self.reveal.is_none() && self.last_selection.as_ref() != Some(&selection) {
                self.reveal_at_caret(pointer, cx);
            }
        }
        self.last_caret = self.caret(cx);
        self.last_selection = Some(self.editor.read(cx).selection().clone());
        self.last_text = self
            .caret(cx)
            .and_then(|caret| Some((caret.block, self.leaf(caret.block, cx)?.1)));
        self.last_revision = self.editor.read(cx).revision();
    }

    fn caret(&self, cx: &App) -> Option<BlockPosition> {
        match self.editor.read(cx).selection() {
            BlockSelection::Text { anchor, head } if anchor == head => Some(*head),
            _ => None,
        }
    }

    fn leaf(&self, block: BlockId, cx: &App) -> Option<(BlockKind, String)> {
        let editor = self.editor.read(cx);
        let document = editor.model().document();
        let leaf = document.block(block)?;
        Some((leaf.kind(), leaf.text().unwrap_or_default().to_string()))
    }

    fn custom(&self, block: BlockId, offset: usize, cx: &App) -> Option<String> {
        self.editor
            .read(cx)
            .model()
            .document()
            .block(block)?
            .custom_markdown(offset)
    }

    fn leaves(&self, cx: &App) -> Vec<BlockId> {
        self.editor
            .read(cx)
            .model()
            .document()
            .leaves()
            .map(|leaf| leaf.id())
            .collect()
    }

    fn select(&self, selection: BlockSelection, cx: &mut App) {
        self.editor.update(cx, |editor, cx| {
            let _ = editor.set_selection(selection, cx);
        });
    }

    fn insert(&self, markdown: &str, cx: &mut App) {
        self.editor
            .update(cx, |editor, cx| editor.insert_markdown(markdown, cx));
    }

    fn text_range(block: BlockId, range: Range<usize>) -> BlockSelection {
        BlockSelection::Text {
            anchor: BlockPosition::new(block, range.start),
            head: BlockPosition::new(block, range.end),
        }
    }

    fn left(&self, cx: &App) -> bool {
        let Some(reveal) = &self.reveal else {
            return false;
        };
        let BlockSelection::Text { head, .. } = self.editor.read(cx).selection() else {
            return true;
        };
        head.block != reveal.block
            || (reveal.inline && (head.offset < reveal.span.start || head.offset > reveal.span.end))
    }

    fn track(&mut self, cx: &App) {
        let Some(reveal) = &self.reveal else {
            return;
        };
        let leaf = self.leaf(reveal.block, cx);
        let Some(reveal) = self.reveal.as_mut() else {
            return;
        };
        match leaf {
            Some((kind, text)) if reveal.inline && kind != BlockKind::CodeBlock => {
                reveal.span = track_span(&reveal.text, &text, reveal.span.clone());
                reveal.text = text;
            }
            Some((BlockKind::CodeBlock, text)) if !reveal.inline => reveal.text = text,
            _ => self.reveal = None,
        }
    }

    fn adopt(&mut self, cx: &App) {
        let selection = self.editor.read(cx).selection().clone();
        let BlockSelection::Text { anchor, head } = selection else {
            return;
        };
        if anchor.block != head.block {
            return;
        }
        let Some((kind, text)) = self.leaf(head.block, cx) else {
            return;
        };
        let revision = self.editor.read(cx).revision();
        if kind == BlockKind::CodeBlock && self.math_blocks.contains(&head.block) {
            self.reveal = Some(Reveal {
                block: head.block,
                span: 0..text.len(),
                inline: false,
                formula: Some(format!("$$\n{}\n$$", text.trim_end_matches('\n'))),
                text,
                revision,
            });
            return;
        }
        let (low, high) = (
            anchor.offset.min(head.offset),
            anchor.offset.max(head.offset),
        );
        let span = dollar_spans(&text)
            .into_iter()
            .find(|span| (span.start < low && high < span.end) || *span == (low..high));
        if let Some(span) = span {
            self.reveal = Some(Reveal {
                block: head.block,
                formula: text.get(span.clone()).map(str::to_string),
                span,
                inline: true,
                text,
                revision,
            });
        }
    }

    fn reveal_at_caret(&mut self, pointer: bool, cx: &mut App) {
        if self.editor.read(cx).is_readonly() {
            return;
        }
        let clicked = CLICKED.with(|clicked| clicked.borrow_mut().take());
        let selection = self.editor.read(cx).selection().clone();
        let BlockSelection::Text { anchor, head } = selection else {
            return;
        };
        if anchor.block != head.block {
            return;
        }
        let block = head.block;
        let Some((kind, text)) = self.leaf(block, cx) else {
            return;
        };
        let (low, high) = (
            anchor.offset.min(head.offset),
            anchor.offset.max(head.offset),
        );
        if high - low == ATOM_LEN && text.get(low..high) == Some(ATOM.encode_utf8(&mut [0; 4])) {
            if let Some(source) = self.custom(block, low, cx).filter(|s| s.starts_with('$')) {
                self.reveal_inline(block, low, source, false, cx);
            }
            return;
        }
        if low != high {
            return;
        }
        if kind == BlockKind::Custom {
            if let Some(source) = self.custom(block, 0, cx).filter(|s| s.starts_with("$$")) {
                let from_below = self.came_from_below(block, cx);
                self.reveal_block(block, &source, from_below, cx);
            }
            return;
        }
        if let Some(markdown) = clicked.filter(|_| pointer) {
            if let Some(found) = self.nearest_block_with(block, &markdown, cx) {
                self.reveal_block(found, &markdown, false, cx);
            }
            return;
        }
        if !pointer && let Some(found) = self.skipped_math_block(block, cx) {
            let source = self.custom(found, 0, cx).unwrap_or_default();
            let from_below = self.came_from_below(found, cx);
            self.reveal_block(found, &source, from_below, cx);
            return;
        }
        if text.is_empty() {
            return;
        }
        let from_right = self
            .last_caret
            .is_some_and(|previous| previous.block == block && previous.offset > head.offset);
        let before = head
            .offset
            .checked_sub(ATOM_LEN)
            .and_then(|start| self.custom(block, start, cx).map(|source| (start, source)));
        let after = self
            .custom(block, head.offset, cx)
            .map(|source| (head.offset, source));
        let found = if from_right {
            after.or(before)
        } else {
            before.or(after)
        };
        if let Some((start, source)) = found.filter(|(_, source)| source.starts_with('$')) {
            let at_end = start < head.offset;
            self.reveal_inline(block, start, source, at_end, cx);
        }
    }

    fn came_from_below(&self, block: BlockId, cx: &App) -> bool {
        let Some(previous) = self.last_caret else {
            return false;
        };
        let leaves = self.leaves(cx);
        let rank = |id: BlockId| leaves.iter().position(|leaf| *leaf == id);
        rank(previous.block)
            .zip(rank(block))
            .is_some_and(|(previous, here)| previous > here)
    }

    fn is_math_block(&self, block: BlockId, cx: &App) -> bool {
        self.custom(block, 0, cx)
            .is_some_and(|source| source.trim_start().starts_with("$$"))
    }

    fn skipped_math_block(&self, block: BlockId, cx: &App) -> Option<BlockId> {
        let previous = self.last_caret?.block;
        if previous == block {
            return None;
        }
        let leaves = self.leaves(cx);
        let from = leaves.iter().position(|leaf| *leaf == previous)?;
        let to = leaves.iter().position(|leaf| *leaf == block)?;
        if from < to {
            let between = &leaves[from + 1..to];
            (between.len()
                == between
                    .iter()
                    .filter(|id| self.is_math_block(**id, cx))
                    .count())
            .then(|| between.first().copied())
            .flatten()
        } else {
            let between = &leaves[to + 1..from];
            (between.len()
                == between
                    .iter()
                    .filter(|id| self.is_math_block(**id, cx))
                    .count())
            .then(|| between.last().copied())
            .flatten()
        }
    }

    fn nearest_block_with(&self, near: BlockId, markdown: &str, cx: &App) -> Option<BlockId> {
        let leaves = self.leaves(cx);
        let here = leaves.iter().position(|leaf| *leaf == near)?;
        leaves
            .iter()
            .enumerate()
            .filter(|(_, id)| self.custom(**id, 0, cx).as_deref() == Some(markdown))
            .min_by_key(|(ix, _)| ix.abs_diff(here))
            .map(|(_, id)| *id)
    }

    fn reveal_inline(
        &mut self,
        block: BlockId,
        start: usize,
        source: String,
        at_end: bool,
        cx: &mut App,
    ) {
        self.select(Self::text_range(block, start..start + ATOM_LEN), cx);
        let replaced = self.editor.update(cx, |editor, cx| {
            let mut range = editor.capture_leaf_range(start..start + ATOM_LEN).ok()?;
            editor.replace_captured(&mut range, &source, cx).ok()
        });
        if replaced.is_none() {
            return;
        }
        let span = start..start + source.len();
        let offset = if at_end { span.end - 1 } else { span.start + 1 };
        self.select(BlockSelection::caret(BlockPosition::new(block, offset)), cx);
        let text = self
            .leaf(block, cx)
            .map(|(_, text)| text)
            .unwrap_or_default();
        self.reveal = Some(Reveal {
            block,
            span,
            inline: true,
            formula: Some(source),
            text,
            revision: self.editor.read(cx).revision(),
        });
    }

    fn reveal_block(&mut self, block: BlockId, source: &str, at_end: bool, cx: &mut App) {
        let Some(body) = source
            .trim()
            .strip_prefix("$$")
            .and_then(|rest| rest.strip_suffix("$$"))
            .map(|body| body.trim_matches('\n').to_string())
        else {
            return;
        };
        self.select(
            BlockSelection::Blocks {
                anchor: block,
                head: block,
            },
            cx,
        );
        self.insert(&format!("```math\n{body}\n```"), cx);
        let Some(code) = self.code_block_near(cx) else {
            return;
        };
        self.math_blocks.insert(code);
        let offset = if at_end { body.len() } else { 0 };
        self.select(BlockSelection::caret(BlockPosition::new(code, offset)), cx);
        self.reveal = Some(Reveal {
            block: code,
            span: 0..body.len(),
            inline: false,
            formula: Some(source.to_string()),
            text: body,
            revision: self.editor.read(cx).revision(),
        });
    }

    fn code_block_near(&self, cx: &App) -> Option<BlockId> {
        let editor = self.editor.read(cx);
        let caret = match editor.selection() {
            BlockSelection::Text { head, .. } => head.block,
            _ => return None,
        };
        let leaves = self.leaves(cx);
        let here = leaves.iter().position(|leaf| *leaf == caret)?;
        [Some(here), here.checked_sub(1), Some(here + 1)]
            .into_iter()
            .flatten()
            .filter_map(|ix| leaves.get(ix).copied())
            .find(|id| matches!(self.leaf(*id, cx), Some((BlockKind::CodeBlock, _))))
    }

    fn collapse(&mut self, cx: &mut App) {
        let Some(reveal) = self.reveal.take() else {
            return;
        };
        let selection = self.editor.read(cx).selection().clone();
        let Some((_, text)) = self.leaf(reveal.block, cx) else {
            return;
        };
        let pristine = self.editor.read(cx).revision() == reveal.revision;
        let restored = pristine
            && reveal
                .formula
                .as_deref()
                .is_some_and(|formula| self.undo_to(&reveal, formula, cx));
        if reveal.inline {
            let Some(raw) = text.get(reveal.span.clone()).map(str::to_string) else {
                return;
            };
            let start = reveal.span.start;
            let new_len = if restored {
                ATOM_LEN
            } else {
                self.select(Self::text_range(reveal.block, reveal.span.clone()), cx);
                self.insert(&raw, cx);
                self.editor
                    .read(cx)
                    .model()
                    .caret()
                    .map_or(raw.len(), |caret| caret.offset.saturating_sub(start))
            };
            let end = reveal.span.end;
            let map = |p: BlockPosition| {
                if p.block != reveal.block || p.offset <= start {
                    p
                } else if p.offset >= end {
                    BlockPosition::new(p.block, p.offset - end + start + new_len)
                } else {
                    BlockPosition::new(p.block, start + new_len)
                }
            };
            let restored = match selection {
                BlockSelection::Text { anchor, head } => BlockSelection::Text {
                    anchor: map(anchor),
                    head: map(head),
                },
                other => other,
            };
            self.select(restored, cx);
        } else {
            let body = text.trim_end_matches('\n');
            if !restored {
                self.select(
                    BlockSelection::Blocks {
                        anchor: reveal.block,
                        head: reveal.block,
                    },
                    cx,
                );
                if body.trim().is_empty() {
                    self.select(
                        BlockSelection::caret(BlockPosition::new(reveal.block, 0)),
                        cx,
                    );
                    self.editor.update(cx, |editor, cx| {
                        let _ = editor.run(EditorCommand::SetBlockKind(BlockKind::Paragraph), cx);
                    });
                } else {
                    self.insert(&format!("$$\n{body}\n$$"), cx);
                }
            }
            self.select(selection, cx);
        }
    }

    fn undo_to(&self, reveal: &Reveal, formula: &str, cx: &mut App) -> bool {
        let before = self.editor.read(cx).revision();
        self.editor.update(cx, |editor, cx| editor.undo(cx));
        if self.editor.read(cx).revision() == before {
            return false;
        }
        let back = if reveal.inline {
            self.custom(reveal.block, reveal.span.start, cx).as_deref() == Some(formula)
        } else {
            self.leaf(reveal.block, cx).is_none()
                && self
                    .leaves(cx)
                    .into_iter()
                    .any(|block| self.custom(block, 0, cx).as_deref() == Some(formula))
        };
        if !back {
            self.editor.update(cx, |editor, cx| editor.redo(cx));
        }
        back
    }

    fn typed(&mut self, cx: &mut App) {
        let Some(caret) = self.caret(cx) else {
            return;
        };
        let Some((kind, text)) = self.leaf(caret.block, cx) else {
            return;
        };
        if let Some(reveal) = &self.reveal {
            if !reveal.inline && caret.offset == text.len() && text.ends_with("\n$$") {
                self.select(
                    Self::text_range(caret.block, text.len() - 3..text.len()),
                    cx,
                );
                self.editor.update(cx, |editor, cx| {
                    let _ = editor.run(EditorCommand::DeleteSelection, cx);
                });
                self.collapse(cx);
                self.step_off_atom(cx);
            }
            return;
        }
        let Some(prefix) = text.get(..caret.offset) else {
            return;
        };
        if !prefix.ends_with('$')
            || !matches!(kind, BlockKind::Paragraph | BlockKind::Heading { .. })
        {
            return;
        }
        let mut before = text.clone();
        before.remove(caret.offset - 1);
        if self.last_text != Some((caret.block, before))
            || self.editor.read(cx).model().mark_state(MarkKind::Code) == MarkState::On
        {
            return;
        }
        if kind == BlockKind::Paragraph
            && caret.offset == text.len()
            && let Some(body) = text
                .strip_prefix("$$")
                .and_then(|rest| rest.strip_suffix("$$"))
                .map(str::trim)
                .filter(|body| !body.is_empty() && !body.contains(ATOM))
        {
            if self.leaves(cx).last() == Some(&caret.block) {
                self.editor.update(cx, |editor, cx| {
                    let _ = editor.run(EditorCommand::InsertBlock(BlockKind::Paragraph), cx);
                });
            }
            self.select(
                BlockSelection::Blocks {
                    anchor: caret.block,
                    head: caret.block,
                },
                cx,
            );
            self.insert(&format!("$$\n{body}\n$$"), cx);
            self.step_off_atom(cx);
            return;
        }
        let Some(start) = dollar_span(prefix) else {
            return;
        };
        if prefix[..start].matches('`').count() % 2 == 1 {
            return;
        }
        let source = prefix[start..].to_string();
        self.select(Self::text_range(caret.block, start..caret.offset), cx);
        self.insert(&source, cx);
    }

    fn step_off_atom(&self, cx: &mut App) {
        let Some(caret) = (match self.editor.read(cx).selection() {
            BlockSelection::Text { head, .. } => Some(*head),
            _ => None,
        }) else {
            return;
        };
        if self
            .leaf(caret.block, cx)
            .is_some_and(|(kind, _)| kind != BlockKind::Custom)
        {
            return;
        }
        let leaves = self.leaves(cx);
        match leaves
            .iter()
            .position(|leaf| *leaf == caret.block)
            .and_then(|ix| leaves.get(ix + 1).copied())
        {
            Some(next) => self.select(BlockSelection::caret(BlockPosition::new(next, 0)), cx),
            None => self.editor.update(cx, |editor, cx| {
                let _ = editor.run(EditorCommand::InsertBlock(BlockKind::Paragraph), cx);
            }),
        }
    }

    fn math_fence(&mut self, cx: &mut App) {
        if self.reveal.is_some() {
            return;
        }
        let Some(caret) = self.caret(cx) else {
            return;
        };
        if caret.offset != 0
            || self.leaf(caret.block, cx) != Some((BlockKind::Paragraph, String::new()))
        {
            return;
        }
        let leaves = self.leaves(cx);
        let Some(previous) = leaves
            .iter()
            .position(|leaf| *leaf == caret.block)
            .and_then(|ix| ix.checked_sub(1))
            .and_then(|ix| leaves.get(ix).copied())
        else {
            return;
        };
        if self.leaf(previous, cx) != Some((BlockKind::Paragraph, "$$".to_string())) {
            return;
        }
        self.select(
            BlockSelection::Text {
                anchor: BlockPosition::new(previous, 0),
                head: BlockPosition::new(caret.block, 0),
            },
            cx,
        );
        self.insert("```math\n\n```", cx);
        let Some(code) = self.code_block_near(cx) else {
            return;
        };
        self.math_blocks.insert(code);
        self.select(BlockSelection::caret(BlockPosition::new(code, 0)), cx);
        self.reveal = Some(Reveal {
            block: code,
            span: 0..0,
            inline: false,
            formula: None,
            text: String::new(),
            revision: self.editor.read(cx).revision(),
        });
    }
}

fn dollar_span(prefix: &str) -> Option<usize> {
    let before = prefix.strip_suffix('$')?;
    let open = before.rfind('$')?;
    let body = &before[open + 1..];
    let invalid = body.is_empty()
        || body.starts_with(char::is_whitespace)
        || body.ends_with(char::is_whitespace)
        || body.ends_with('\\')
        || body.contains(ATOM)
        || before[..open].ends_with(['$', '\\']);
    (!invalid).then_some(open)
}

fn dollar_spans(text: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(open) = text[from..].find('$').map(|at| from + at) {
        match closing_delimiter(text, open) {
            Some(end) => {
                spans.push(open..end);
                from = end;
            }
            None => break,
        }
    }
    spans
}

fn track_span(old: &str, new: &str, span: Range<usize>) -> Range<usize> {
    if old == new {
        return span;
    }
    let mut prefix = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(prefix) || !new.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let mut suffix = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take_while(|(a, b)| a == b)
        .count()
        .min(old.len().min(new.len()) - prefix);
    while !old.is_char_boundary(old.len() - suffix) || !new.is_char_boundary(new.len() - suffix) {
        suffix -= 1;
    }
    let (old_end, new_end) = (old.len() - suffix, new.len() - suffix);
    let start = if span.start < prefix {
        span.start
    } else if span.start >= old_end {
        span.start - old_end + new_end
    } else {
        prefix
    };
    let mapped_end = if span.end <= prefix {
        span.end
    } else if span.end >= old_end {
        span.end - old_end + new_end
    } else {
        new_end
    };
    let end = closing_delimiter(new, start)
        .unwrap_or(mapped_end)
        .clamp(start, new.len());
    start..end
}

fn closing_delimiter(text: &str, start: usize) -> Option<usize> {
    let rest = text.get(start..)?;
    if let Some(body) = rest.strip_prefix("$$") {
        return body.find("$$").map(|at| start + 2 + at + 2);
    }
    let body = rest.strip_prefix('$')?;
    let mut escaped = false;
    for (at, c) in body.char_indices() {
        match c {
            '\\' if !escaped => escaped = true,
            '$' if !escaped => return Some(start + 1 + at + 1),
            _ => escaped = false,
        }
    }
    None
}
