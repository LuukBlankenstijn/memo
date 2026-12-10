use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, tooltip::Tooltip, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use markdown_editor::{BlockEditor, BlockEditorEvent, BlockEditorState};
use memo_core::views::{NoteRow, WorkspaceSummary};
use memo_core::{Request, Response, Store, Watch};

use crate::roundtrip;

const SAVE_DELAY: Duration = Duration::from_millis(600);
const POLL: Duration = Duration::from_millis(500);

struct OpenNote {
    workspace: String,
    id: String,
    saved: String,
    editor: Entity<BlockEditorState>,
    scroll: ScrollHandle,
    pending: Option<Task<()>>,
    _changes: Subscription,
}

pub struct MemoApp {
    store: Store,
    workspaces: Vec<WorkspaceSummary>,
    current: Option<String>,
    notes: Vec<NoteRow>,
    open: Option<OpenNote>,
    error: Option<SharedString>,
    _watch: Option<Watch>,
    _poll: Task<()>,
}

impl MemoApp {
    pub fn new(store: Store, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let changed = Arc::new(AtomicBool::new(false));
        let flag = changed.clone();
        let watch = store
            .watch(move |_| flag.store(true, Ordering::Relaxed))
            .ok();
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                if changed.swap(false, Ordering::Relaxed)
                    && this.update(cx, |this, cx| this.reload_from_disk(cx)).is_err()
                {
                    break;
                }
            }
        });
        let mut app = Self {
            store,
            workspaces: Vec::new(),
            current: None,
            notes: Vec::new(),
            open: None,
            error: None,
            _watch: watch,
            _poll: poll,
        };
        app.load_workspaces();
        if let Some(first) = app.notes.first().map(|row| row.id.clone()) {
            app.open_note(first, window, cx);
        }
        app
    }

    fn load_workspaces(&mut self) {
        match self.store.handle(Request::Workspaces) {
            Ok(Response::Workspaces(list)) => self.workspaces = list.workspaces,
            Ok(_) => {}
            Err(error) => self.error = Some(error.to_string().into()),
        }
        if self.current.as_ref().is_none_or(|name| !self.workspaces.iter().any(|w| &w.name == name)) {
            self.current = self.workspaces.first().map(|workspace| workspace.name.clone());
        }
        self.load_notes();
    }

    fn load_notes(&mut self) {
        self.notes = match &self.current {
            Some(workspace) => match self.store.handle(Request::Notes { workspace: workspace.clone() }) {
                Ok(Response::Notes(list)) => list.notes,
                _ => Vec::new(),
            },
            None => Vec::new(),
        };
    }

    fn reload_from_disk(&mut self, cx: &mut Context<Self>) {
        self.load_workspaces();
        if let Some(open) = &self.open
            && open.pending.is_none()
            && let Ok(Response::Note(note)) = self
                .store
                .handle(Request::Note { workspace: open.workspace.clone(), id: open.id.clone() })
            && !roundtrip::unchanged(&note.body, &open.saved)
        {
            let body = note.body.clone();
            open.editor.update(cx, |editor, cx| editor.set_source(&body, cx).ok());
            if let Some(open) = &mut self.open {
                open.saved = body;
            }
        }
        cx.notify();
    }

    fn select_workspace(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.flush(cx);
        self.current = Some(name);
        self.open = None;
        self.load_notes();
        if let Some(first) = self.notes.first().map(|row| row.id.clone()) {
            self.open_note(first, window, cx);
        }
        cx.notify();
    }

    fn open_note(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.flush(cx);
        let Some(workspace) = self.current.clone() else { return };
        let Ok(Response::Note(note)) = self.store.handle(Request::Note { workspace: workspace.clone(), id: id.clone() })
        else {
            return;
        };
        let scroll = ScrollHandle::new();
        let editor = cx.new(|cx| {
            let mut state = BlockEditorState::new(window, cx).with_source(&note.body);
            state.set_scroll_handle(scroll.clone());
            state
        });
        let changes = cx.subscribe(&editor, |this, _, event: &BlockEditorEvent, cx| {
            if let BlockEditorEvent::Changed { .. } = event {
                this.schedule_save(cx);
            }
        });
        self.open = Some(OpenNote {
            workspace,
            id,
            saved: note.body.clone(),
            editor,
            scroll,
            pending: None,
            _changes: changes,
        });
        cx.notify();
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        open.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            this.update(cx, |this, cx| this.flush(cx)).ok();
        }));
    }

    fn flush(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        if open.pending.take().is_none() {
            return;
        }
        let body = open.editor.read(cx).source();
        if roundtrip::unchanged(&open.saved, &body) {
            return;
        }
        let (workspace, id) = (open.workspace.clone(), open.id.clone());
        if let Ok(Response::Note(disk)) = self.store.handle(Request::Note { workspace: workspace.clone(), id: id.clone() })
            && !roundtrip::unchanged(&disk.body, &open.saved)
        {
            match self.store.handle(Request::AddNote { workspace: workspace.clone(), body: disk.body.clone() }) {
                Ok(_) => self.error = Some("This note changed elsewhere while you typed; that version is kept as a separate note.".into()),
                Err(error) => {
                    self.error = Some(error.to_string().into());
                    return;
                }
            }
        }
        match self.store.handle(Request::EditNote { workspace, id, body }) {
            Ok(Response::Note(note)) => {
                if let Some(open) = &mut self.open {
                    open.saved = note.body.clone();
                }
                self.load_notes();
            }
            Ok(_) => {}
            Err(error) => self.error = Some(error.to_string().into()),
        }
        cx.notify();
    }

    fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush(cx);
        let Some(workspace) = self.current.clone() else { return };
        match self.store.handle(Request::AddNote { workspace, body: String::new() }) {
            Ok(Response::Note(note)) => {
                self.load_notes();
                self.open_note(note.row.id.clone(), window, cx);
                if let Some(open) = &self.open {
                    open.editor.read(cx).focus_handle(cx).focus(window, cx);
                }
            }
            Ok(_) => {}
            Err(error) => self.error = Some(error.to_string().into()),
        }
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let mut items = v_flex().gap_0p5().px_2();
        for workspace in &self.workspaces {
            let selected = self.current.as_deref() == Some(workspace.name.as_str());
            let name = workspace.name.clone();
            items = items.child(
                h_flex()
                    .id(SharedString::from(format!("workspace-{}", workspace.name)))
                    .gap_2()
                    .px_2()
                    .py_1p5()
                    .rounded_md()
                    .text_sm()
                    .when(selected, |row| row.bg(theme.sidebar_accent).text_color(theme.sidebar_accent_foreground))
                    .when(!selected, |row| row.hover(|row| row.bg(theme.sidebar_accent.opacity(0.5))))
                    .child(Icon::new(IconName::Folder).small().text_color(theme.primary))
                    .child(div().flex_1().truncate().child(workspace.name.clone()))
                    .child(div().text_xs().text_color(theme.muted_foreground).child(workspace.notes.to_string()))
                    .on_click(cx.listener(move |this, _, window, cx| this.select_workspace(name.clone(), window, cx))),
            );
        }
        v_flex()
            .w(px(220.))
            .h_full()
            .flex_none()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .text_color(theme.sidebar_foreground)
            .child(
                div()
                    .px_4()
                    .pt_4()
                    .pb_2()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted_foreground)
                    .child("WORKSPACES"),
            )
            .child(items)
    }

    fn note_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let title = self.current.clone().unwrap_or_default();
        let mut rows = v_flex().gap_0p5().px_2().pb_2();
        for row in &self.notes {
            let selected = self.open.as_ref().is_some_and(|open| open.id == row.id);
            let id = row.id.clone();
            let updated = row.updated.as_ref().map(|moment| moment.label.clone()).unwrap_or_default();
            let mut meta = h_flex().gap_2().text_xs().text_color(theme.muted_foreground).child(updated);
            if let Some(checklist) = &row.checklist {
                meta = meta.child(format!("☑ {}/{}", checklist.done, checklist.total));
            }
            meta = meta.child(div().flex_1().truncate().child(row.excerpt.clone()));
            rows = rows.child(
                v_flex()
                    .id(SharedString::from(format!("note-{}", row.id)))
                    .gap_1()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .when(selected, |item| item.bg(theme.list_active))
                    .when(!selected, |item| item.hover(|item| item.bg(theme.list_hover)))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(if row.title.is_empty() { "Untitled".to_string() } else { row.title.clone() }),
                    )
                    .child(meta)
                    .on_click(cx.listener(move |this, _, window, cx| this.open_note(id.clone(), window, cx))),
            );
        }
        v_flex()
            .w(px(300.))
            .h_full()
            .flex_none()
            .border_r_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .px_4()
                    .pt_3()
                    .pb_2()
                    .justify_between()
                    .child(div().text_base().font_weight(FontWeight::BOLD).child(title))
                    .child(
                        div()
                            .id("new-note")
                            .p_1()
                            .rounded_md()
                            .hover(|button| button.bg(theme.list_hover))
                            .child(Icon::new(IconName::SquarePen).text_color(theme.muted_foreground))
                            .tooltip(|window, cx| Tooltip::new("New note").build(window, cx))
                            .on_click(cx.listener(|this, _, window, cx| this.new_note(window, cx))),
                    ),
            )
            .child(div().id("note-list").flex_1().overflow_y_scroll().child(rows))
    }

    fn editor(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let Some(open) = &self.open else {
            return div()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.muted_foreground)
                .child("No note selected")
                .into_any_element();
        };
        div()
            .id("editor-scroll")
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&open.scroll)
            .child(
                div()
                    .w_full()
                    .max_w(px(760.))
                    .min_h_full()
                    .child(BlockEditor::new(&open.editor).min_h_full().px_10().py_8()),
            )
            .into_any_element()
    }
}

impl Render for MemoApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (background, foreground, danger) = (theme.background, theme.foreground, theme.danger);
        let mut root = h_flex()
            .size_full()
            .bg(background)
            .text_color(foreground)
            .child(self.sidebar(cx))
            .child(self.note_list(cx))
            .child(self.editor(cx));
        if let Some(error) = &self.error {
            root = root.child(div().absolute().bottom_2().right_2().text_xs().text_color(danger).child(error.clone()));
        }
        root
    }
}
