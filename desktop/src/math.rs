use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode, MarkdownParseContext,
    MarkdownPlugin, markdown_ast,
};
use gpui_kit::*;
use ratex_gpui::render::{PAD, Rendered, render_latex};
use ratex_layout::{LayoutOptions, layout};

#[derive(Clone, Debug, PartialEq)]
struct Formula {
    source: String,
}

#[derive(Clone)]
struct Typeset {
    image: Arc<RenderImage>,
    width: f32,
    height: f32,
    ascent: f32,
}

type Key = (String, u32, u32, [u32; 4]);

static CACHE: LazyLock<Mutex<HashMap<Key, Option<Typeset>>>> = LazyLock::new(Mutex::default);

fn typeset(source: &str, font_size: f32, dpr: f32, color: Hsla) -> Option<Typeset> {
    let key = (
        source.to_string(),
        font_size.to_bits(),
        dpr.to_bits(),
        [color.h, color.s, color.l, color.a].map(f32::to_bits),
    );
    if let Some(found) = CACHE.lock().ok()?.get(&key) {
        return found.clone();
    }
    let result = render_latex(source, font_size, dpr, color).and_then(
        |Rendered {
             image,
             width,
             height,
         }| {
            let nodes = ratex_parser::parse(source).ok()?;
            let boxed = layout(&nodes, &LayoutOptions::default());
            Some(Typeset {
                image,
                width,
                height,
                ascent: boxed.height as f32 * font_size,
            })
        },
    );
    CACHE.lock().ok()?.insert(key, result.clone());
    result
}

fn formula(source: String, markdown: String, name: &str) -> MarkdownNode {
    MarkdownNode::new(
        name.to_string(),
        Formula {
            source: source.clone(),
        },
    )
    .text(source.clone())
    .accessibility_label(format!("Formula: {source}"))
    .markdown(markdown)
}

fn block_source(source: &str) -> Option<&str> {
    let body = source.trim().strip_prefix("$$")?.strip_suffix("$$")?.trim();
    (!body.is_empty()).then_some(body)
}

struct BlockMath;

impl MarkdownPlugin for BlockMath {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "math"
    }

    fn parse(
        &self,
        node: &markdown_ast::Node,
        cx: &MarkdownParseContext<'_>,
    ) -> Option<MarkdownNode> {
        match node {
            markdown_ast::Node::Math(math) => {
                let markdown = cx
                    .node_source(node)
                    .map_or_else(|| format!("$$\n{}\n$$", math.value), str::to_string);
                Some(formula(math.value.clone(), markdown, "math"))
            }
            markdown_ast::Node::Paragraph(_) => {
                let source = cx.node_source(node)?;
                Some(formula(
                    block_source(source)?.to_string(),
                    source.to_string(),
                    "math",
                ))
            }
            _ => None,
        }
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let source = node
            .data::<Formula>()
            .map(|formula| formula.source.clone())
            .unwrap_or_default();
        let style = window.text_style();
        let font_size = f32::from(style.font_size.to_pixels(window.rem_size())) * 1.2;
        let rendered = typeset(&source, font_size, window.scale_factor(), style.color);
        let markdown = node.as_markdown().to_string();
        div()
            .w_full()
            .on_mouse_down(MouseButton::Left, move |_, _, _| {
                crate::math_edit::formula_clicked(markdown.clone())
            })
            .flex()
            .justify_center()
            .py_1()
            .child(match rendered {
                Some(math) => img(math.image)
                    .w(px(math.width))
                    .h(px(math.height))
                    .into_any_element(),
                None => div()
                    .text_color(cx.theme().danger.opacity(0.85))
                    .child(format!("$${source}$$"))
                    .into_any_element(),
            })
    }
}

struct InlineMath;

impl MarkdownPlugin for InlineMath {
    fn name(&self) -> &str {
        "inline-math"
    }

    fn parse(
        &self,
        node: &markdown_ast::Node,
        cx: &MarkdownParseContext<'_>,
    ) -> Option<MarkdownNode> {
        let markdown_ast::Node::InlineMath(math) = node else {
            return None;
        };
        let markdown = cx
            .node_source(node)
            .map_or_else(|| format!("${}$", math.value), str::to_string);
        Some(formula(math.value.clone(), markdown, "inline-math"))
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        context: &InlineRenderContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let source = node.data::<Formula>()?.source.clone();
        let font_size = f32::from(context.font_size()) * 1.21;
        let Some(math) = typeset(
            &source,
            font_size,
            window.scale_factor(),
            context.text_style().color,
        ) else {
            return Some(InlineElement::new(
                div()
                    .text_color(cx.theme().danger.opacity(0.85))
                    .child(format!("${source}$")),
            ));
        };
        Some(
            InlineElement::new(
                div()
                    .relative()
                    .mx_0p5()
                    .w(px(math.width - 2. * PAD))
                    .h(px(math.height - 2. * PAD))
                    .child(
                        img(math.image)
                            .absolute()
                            .left(px(-PAD))
                            .top(px(-PAD))
                            .w(px(math.width))
                            .h(px(math.height)),
                    ),
            )
            .with_baseline(px(math.ascent.min(math.height - 2. * PAD))),
        )
    }
}

pub fn extensions() -> MarkdownExtensions {
    MarkdownExtensions::default()
        .plugin(BlockMath)
        .plugin(InlineMath)
}

pub fn preview(source: &str, window: &Window, color: Hsla) -> Option<AnyElement> {
    let math = typeset(source, 22., window.scale_factor(), color)?;
    Some(
        img(math.image)
            .w(px(math.width))
            .h(px(math.height))
            .into_any_element(),
    )
}
