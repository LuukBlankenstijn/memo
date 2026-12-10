use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{Confirm, DialogAction, DialogClose, DialogFooter};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use markdown_editor::BlockEditorState;

use crate::math;

pub struct MathDialog {
    pub input: Entity<InputState>,
    pub display: bool,
    _changes: Subscription,
}

impl MathDialog {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(r"e.g. \frac{a}{b} + \sqrt{x^2}"));
        let changes =
            cx.subscribe_in(
                &input,
                window,
                |_, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => {
                        window.dispatch_action(Box::new(Confirm { secondary: false }), cx)
                    }
                    _ => {}
                },
            );
        input.read(cx).focus_handle(cx).focus(window, cx);
        Self {
            input,
            display: false,
            _changes: changes,
        }
    }

    pub fn markdown(&self, cx: &App) -> Option<String> {
        let source = self.input.read(cx).value().trim().to_string();
        if source.is_empty() {
            return None;
        }
        Some(if self.display {
            format!("$$\n{source}\n$$")
        } else {
            format!("${source}$ ")
        })
    }
}

impl Render for MathDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let source = self.input.read(cx).value().trim().to_string();
        let preview = if source.is_empty() {
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("Type LaTeX to see the formula")
                .into_any_element()
        } else {
            match math::preview(&source, window, theme.foreground) {
                Some(element) => element,
                None => div()
                    .text_sm()
                    .text_color(theme.danger)
                    .child("This LaTeX does not parse yet")
                    .into_any_element(),
            }
        };
        v_flex()
            .gap_3()
            .child(Input::new(&self.input))
            .child(
                div()
                    .min_h(px(72.))
                    .p_3()
                    .rounded_md()
                    .bg(theme.secondary)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(preview),
            )
            .child(
                h_flex().child(
                    Switch::new("math-display")
                        .label("On its own line")
                        .checked(self.display)
                        .on_change(cx.listener(|this, value: &bool, _, cx| {
                            this.display = *value;
                            cx.notify();
                        })),
                ),
            )
    }
}

pub fn open(editor: Entity<BlockEditorState>, window: &mut Window, cx: &mut App) {
    let dialog = cx.new(|cx| MathDialog::new(window, cx));
    window.open_dialog(cx, move |modal, _, _| {
        let (dialog, editor, refocus) = (dialog.clone(), editor.clone(), editor.clone());
        modal
            .title("Insert math")
            .w(px(480.))
            .child(dialog.clone())
            .footer(
                DialogFooter::new()
                    .child(DialogClose::new().trigger(|button| button.ghost().label("Cancel")))
                    .child(
                        DialogAction::new()
                            .child(Button::new("insert-math").primary().label("Insert")),
                    ),
            )
            .on_ok(move |_, _, cx| {
                let Some(markdown) = dialog.read(cx).markdown(cx) else {
                    return false;
                };
                editor.update(cx, |editor, cx| editor.insert_markdown(&markdown, cx));
                true
            })
            .on_close(move |_, window, cx| {
                let editor = refocus.clone();
                window.defer(cx, move |window, cx| {
                    editor.update(cx, |editor, cx| editor.focus(window, cx))
                });
            })
    });
}
