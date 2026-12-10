use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::*;
use markdown_editor::{BlockEditorState, BlockKind, EditorCommand};

use crate::math_dialog;

actions!(memo, [InsertMath]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "ctrl-shift-m",
        InsertMath,
        Some("BlockEditor"),
    )]);
}

fn run(
    editor: &Entity<BlockEditorState>,
    command: EditorCommand,
    window: &mut Window,
    cx: &mut App,
) {
    editor.update(cx, |editor, cx| {
        let _ = editor.run(command, cx);
        editor.focus(window, cx);
    });
}

pub fn insert_menu(element: Stateful<Div>, editor: &Entity<BlockEditorState>) -> impl IntoElement {
    let shortcut = editor.clone();
    let menu_editor = editor.clone();
    element
        .on_action(move |_: &InsertMath, window, cx| {
            math_dialog::open(shortcut.clone(), window, cx)
        })
        .context_menu(move |menu, _, _| {
            let item = |label: &'static str, command: EditorCommand| {
                let editor = menu_editor.clone();
                PopupMenuItem::new(label)
                    .on_click(move |_, window, cx| run(&editor, command.clone(), window, cx))
            };
            let math = menu_editor.clone();
            menu.item(
                PopupMenuItem::new("Math…   Ctrl+Shift+M")
                    .on_click(move |_, window, cx| math_dialog::open(math.clone(), window, cx)),
            )
            .item(item(
                "Table",
                EditorCommand::InsertTable { rows: 3, cols: 3 },
            ))
            .item(item(
                "Code block",
                EditorCommand::SetCodeBlock { lang: None },
            ))
            .item(item(
                "Horizontal rule",
                EditorCommand::InsertBlock(BlockKind::HorizontalRule),
            ))
            .separator()
            .item(item(
                "Heading 1",
                EditorCommand::SetBlockKind(BlockKind::Heading { level: 1 }),
            ))
            .item(item(
                "Heading 2",
                EditorCommand::SetBlockKind(BlockKind::Heading { level: 2 }),
            ))
            .item(item(
                "Normal text",
                EditorCommand::SetBlockKind(BlockKind::Paragraph),
            ))
            .separator()
            .item(item(
                "Bulleted list",
                EditorCommand::ToggleList { ordered: false },
            ))
            .item(item(
                "Numbered list",
                EditorCommand::ToggleList { ordered: true },
            ))
            .item(item("Task list", EditorCommand::ToggleTask))
            .item(item("Quote", EditorCommand::ToggleBlockquote))
        })
}
