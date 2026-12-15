use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::h_flex;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use jiff::{ZonedDateTime, civil};
use markdown_editor::{BlockEditorEvent, BlockEditorState};
use memo_core::views::{NoteList, NoteRow, TodoList, WorkspaceSummary};
use memo_core::{Hit, Kind, Priority, Request, Response, Store, Watch};

use crate::roundtrip;

const SAVE_DELAY: Duration = Duration::from_millis(600);
const POLL: Duration = Duration::from_millis(500);
const SEARCH_LIMIT: u32 = 50;

#[derive(Clone, Copy, PartialEq)]
pub enum Layout {
    Sidebar,
    Switch,
}

pub fn config_file(name: &str) -> Option<std::path::PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".config"))
        })?;
    Some(config.join("memo").join(name))
}

fn read_config(name: &str) -> Option<String> {
    std::fs::read_to_string(config_file(name)?).ok()
}

fn write_config(name: &str, value: &str) -> Result<(), String> {
    let path = config_file(name).ok_or("no config directory")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    }
    std::fs::write(&path, value).map_err(|error| error.to_string())
}

fn load_layout() -> Layout {
    match read_config("desktop-layout").as_deref().map(str::trim) {
        Some("sidebar") => Layout::Sidebar,
        _ => Layout::Switch,
    }
}

fn load_collapsed() -> BTreeSet<(String, String)> {
    read_config("desktop-collapsed")
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(workspace, path)| (workspace.to_string(), path.to_string()))
        .collect()
}

#[derive(Clone, PartialEq)]
pub enum Section {
    Notes(Option<String>),
    Todos,
}

#[derive(Clone, PartialEq)]
pub struct Place {
    pub workspace: String,
    pub section: Section,
}

pub enum Naming {
    NewFolder {
        workspace: String,
        parent: Option<String>,
    },
    RenameFolder {
        workspace: String,
        path: String,
    },
    NewWorkspace,
}

pub struct Inline {
    pub naming: Naming,
    pub input: Entity<InputState>,
    _events: Subscription,
}

pub struct OpenNote {
    pub workspace: String,
    pub id: String,
    pub saved: String,
    pub editor: Entity<BlockEditorState>,
    pub scroll: ScrollHandle,
    pub math: Entity<crate::math_edit::MathEditing>,
    pub pending: Option<Task<()>>,
    _changes: Subscription,
}

#[derive(Clone)]
pub struct DraggedNote {
    pub workspace: String,
    pub id: String,
    pub title: SharedString,
}

impl Render for DraggedNote {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .px_3()
            .py_1p5()
            .rounded_md()
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .text_sm()
            .child(self.title.clone())
    }
}

pub struct MemoApp {
    pub store: Store,
    pub workspaces: Vec<WorkspaceSummary>,
    pub lists: HashMap<String, NoteList>,
    pub place: Option<Place>,
    pub todos: Option<TodoList>,
    pub show_done: bool,
    pub show_later: bool,
    pub layout: Layout,
    pub collapsed: BTreeSet<(String, String)>,
    pub open_todo: Option<crate::todos::OpenTodo>,
    pub open: Option<OpenNote>,
    pub inline: Option<Inline>,
    pub search: Entity<InputState>,
    pub results: Option<Vec<Hit>>,
    pub new_todo: Entity<InputState>,
    pub error: Option<SharedString>,
    pub next_change: Option<civil::DateTime>,
    _watch: Option<Watch>,
    _poll: Task<()>,
    _subscriptions: Vec<Subscription>,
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
                let changed = changed.swap(false, Ordering::Relaxed);
                if this
                    .update(cx, |this, cx| {
                        if changed || this.mute_changed() {
                            this.reload_from_disk(cx)
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search everything"));
        let new_todo = cx.new(|cx| InputState::new(window, cx).placeholder("Add a todo"));
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.run_search(cx);
                }
            }),
            cx.subscribe_in(&new_todo, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.add_todo(window, cx);
                }
            }),
        ];
        let mut app = Self {
            store,
            workspaces: Vec::new(),
            lists: HashMap::new(),
            place: None,
            todos: None,
            show_done: false,
            show_later: false,
            layout: load_layout(),
            collapsed: load_collapsed(),
            open_todo: None,
            open: None,
            inline: None,
            search,
            results: None,
            new_todo,
            error: None,
            next_change: None,
            _watch: watch,
            _poll: poll,
            _subscriptions: subscriptions,
        };
        app.reload();
        if let Some(first) = app.visible_notes().first().map(|row| row.id.clone()) {
            app.open_note(first, window, cx);
        }
        app
    }

    fn report<T>(&mut self, result: memo_core::Result<T>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                self.error = Some(error.to_string().into());
                None
            }
        }
    }

    pub fn reload(&mut self) {
        if let Some(Response::Workspaces(list)) =
            self.report(self.store.handle(Request::Workspaces))
        {
            self.workspaces = list.workspaces;
            self.next_change = list.next_change.and_then(|at| at.parse().ok());
        }
        self.lists.clear();
        for workspace in &self.workspaces {
            if let Ok(Response::Notes(list)) = self.store.handle(Request::Notes {
                workspace: workspace.name.clone(),
            }) {
                self.lists.insert(workspace.name.clone(), list);
            }
        }
        let valid = self.place.as_ref().is_some_and(|place| {
            self.lists
                .get(&place.workspace)
                .is_some_and(|list| match &place.section {
                    Section::Notes(Some(path)) => {
                        list.folders.iter().any(|folder| &folder.path == path)
                    }
                    _ => true,
                })
        });
        if !valid {
            self.place = self.workspaces.first().map(|workspace| Place {
                workspace: workspace.name.clone(),
                section: Section::Notes(None),
            });
        }
        self.todos = match &self.place {
            Some(Place {
                workspace,
                section: Section::Todos,
            }) => {
                match self.store.handle(Request::Todos {
                    workspace: workspace.clone(),
                }) {
                    Ok(Response::Todos(list)) => Some(*list),
                    _ => None,
                }
            }
            _ => None,
        };
    }

    fn mute_changed(&self) -> bool {
        self.next_change
            .is_some_and(|at| ZonedDateTime::now().datetime() >= at)
    }

    pub fn visible_notes(&self) -> Vec<&NoteRow> {
        let Some(Place {
            workspace,
            section: Section::Notes(folder),
        }) = &self.place
        else {
            return Vec::new();
        };
        let Some(list) = self.lists.get(workspace) else {
            return Vec::new();
        };
        list.notes
            .iter()
            .filter(|row| folder.is_none() || row.folder == *folder)
            .collect()
    }

    fn reload_from_disk(&mut self, cx: &mut Context<Self>) {
        self.reload();
        if let Some(open) = &self.open_todo {
            let (workspace, id) = (open.workspace.clone(), open.id.clone());
            if let Ok(Response::Todo(detail)) = self.store.handle(Request::Todo { workspace, id }) {
                if let Some(open) = &mut self.open_todo {
                    open.detail = *detail;
                }
            } else {
                self.open_todo = None;
            }
        }
        if let Some(open) = &self.open
            && open.pending.is_none()
            && let Ok(Response::Note(note)) = self.store.handle(Request::Note {
                workspace: open.workspace.clone(),
                id: open.id.clone(),
            })
            && !roundtrip::unchanged(&note.body, &open.saved)
        {
            let body = note.body.clone();
            open.editor
                .update(cx, |editor, cx| editor.set_source(&body, cx).ok());
            if let Some(open) = &mut self.open {
                open.saved = body;
            }
        }
        if self.results.is_some() {
            self.run_search(cx);
        }
        cx.notify();
    }

    pub fn go(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        self.flush(cx);
        self.flush_todo(cx);
        if self.place.as_ref() != Some(&place) {
            self.open_todo = None;
        }
        let workspace_changed = self
            .place
            .as_ref()
            .is_none_or(|old| old.workspace != place.workspace);
        self.place = Some(place);
        self.reload();
        let keep = self.open.as_ref().is_some_and(|open| {
            !workspace_changed && self.visible_notes().iter().any(|row| row.id == open.id)
        });
        if !keep {
            self.open = None;
            if let Some(first) = self.visible_notes().first().map(|row| row.id.clone()) {
                self.open_note(first, window, cx);
            }
        }
        cx.notify();
    }

    pub fn open_note(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.flush(cx);
        let Some(workspace) = self.place.as_ref().map(|place| place.workspace.clone()) else {
            return;
        };
        let Ok(Response::Note(note)) = self.store.handle(Request::Note {
            workspace: workspace.clone(),
            id: id.clone(),
        }) else {
            return;
        };
        let scroll = ScrollHandle::new();
        let editor = cx.new(|cx| {
            let mut state = BlockEditorState::new(window, cx)
                .with_markdown_extensions(crate::math::extensions())
                .with_input_rule_filter(crate::math_edit::input_rule_filter)
                .with_source(&note.body);
            state.set_scroll_handle(scroll.clone());
            state
        });
        let math = cx.new(|cx| crate::math_edit::MathEditing::new(&editor, cx));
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
            math,
            pending: None,
            _changes: changes,
        });
        cx.notify();
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        open.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            this.update(cx, |this, cx| this.save_when_idle(cx)).ok();
        }));
    }

    fn save_when_idle(&mut self, cx: &mut Context<Self>) {
        if self
            .open
            .as_ref()
            .is_some_and(|open| open.math.read(cx).is_revealed())
        {
            return;
        }
        self.flush(cx);
    }

    pub fn flush(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &self.open {
            open.math.update(cx, |math, cx| math.finish(cx));
        }
        let Some(open) = &mut self.open else { return };
        if open.pending.take().is_none() {
            return;
        }
        let body = open.editor.read(cx).source();
        if roundtrip::unchanged(&open.saved, &body) {
            return;
        }
        let request = Request::EditNote {
            workspace: open.workspace.clone(),
            id: open.id.clone(),
            body,
            base: Some(open.saved.clone()),
        };
        if let Some(Response::Note(note)) = self.report(self.store.handle(request)) {
            if note.row.conflict {
                self.error = Some(
                    "This note also changed elsewhere; both versions are kept as a conflict."
                        .into(),
                );
            }
            if let Some(open) = &mut self.open {
                open.saved = note.body.clone();
            }
            self.reload();
        }
        cx.notify();
    }

    pub fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush(cx);
        let Some(Place {
            workspace,
            section: Section::Notes(folder),
        }) = self.place.clone()
        else {
            return;
        };
        let request = Request::AddNote {
            workspace,
            body: String::new(),
            folder,
        };
        if let Some(Response::Note(note)) = self.report(self.store.handle(request)) {
            self.reload();
            self.open_note(note.row.id.clone(), window, cx);
            if let Some(open) = &self.open {
                open.editor.read(cx).focus_handle(cx).focus(window, cx);
            }
        }
        cx.notify();
    }

    pub fn delete_note(
        &mut self,
        workspace: String,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open.as_ref().is_some_and(|open| open.id == id) {
            if let Some(open) = &mut self.open {
                open.pending = None;
            }
            self.open = None;
        }
        self.report(self.store.handle(Request::Delete {
            workspace,
            kind: Kind::Note,
            id,
        }));
        self.reload();
        if self.open.is_none()
            && let Some(first) = self.visible_notes().first().map(|row| row.id.clone())
        {
            self.open_note(first, window, cx);
        }
        cx.notify();
    }

    pub fn move_note(
        &mut self,
        workspace: String,
        id: String,
        folder: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.flush(cx);
        self.report(self.store.handle(Request::SetFolder {
            workspace,
            id,
            folder,
        }));
        self.reload();
        cx.notify();
    }

    pub fn start_naming(&mut self, naming: Naming, window: &mut Window, cx: &mut Context<Self>) {
        let initial = match &naming {
            Naming::RenameFolder { path, .. } => memo_core::folders::name(path).to_string(),
            _ => String::new(),
        };
        let placeholder = match &naming {
            Naming::NewWorkspace => "Workspace name",
            _ => "Folder name",
        };
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(placeholder);
            state.set_value(initial, window, cx);
            state
        });
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.finish_naming(window, cx),
            InputEvent::Blur => {
                this.inline = None;
                cx.notify();
            }
            _ => {}
        });
        input.read(cx).focus_handle(cx).focus(window, cx);
        self.inline = Some(Inline {
            naming,
            input,
            _events: events,
        });
        cx.notify();
    }

    fn finish_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(inline) = self.inline.take() else {
            return;
        };
        let name = inline.input.read(cx).value().trim().to_string();
        if name.is_empty() {
            cx.notify();
            return;
        }
        match inline.naming {
            Naming::NewFolder { workspace, parent } => {
                let path = parent.map_or(name.clone(), |parent| format!("{parent}/{name}"));
                if self
                    .report(self.store.handle(Request::CreateFolder {
                        workspace: workspace.clone(),
                        path: path.clone(),
                    }))
                    .is_some()
                {
                    self.go(
                        Place {
                            workspace,
                            section: Section::Notes(Some(path)),
                        },
                        window,
                        cx,
                    );
                }
            }
            Naming::RenameFolder { workspace, path } => {
                let new_path = memo_core::folders::parent(&path)
                    .map_or(name.clone(), |parent| format!("{parent}/{name}"));
                let request = Request::RenameFolder {
                    workspace: workspace.clone(),
                    path: path.clone(),
                    new_path: new_path.clone(),
                };
                if self.report(self.store.handle(request)).is_some()
                    && self
                        .place
                        .as_ref()
                        .is_some_and(|place| place.section == Section::Notes(Some(path.clone())))
                {
                    self.place = Some(Place {
                        workspace,
                        section: Section::Notes(Some(new_path)),
                    });
                }
                self.reload();
            }
            Naming::NewWorkspace => {
                if self
                    .report(
                        self.store
                            .handle(Request::CreateWorkspace { name: name.clone() }),
                    )
                    .is_some()
                {
                    self.reload();
                    self.go(
                        Place {
                            workspace: name,
                            section: Section::Notes(None),
                        },
                        window,
                        cx,
                    );
                }
            }
        }
        cx.notify();
    }

    pub fn delete_folder(
        &mut self,
        workspace: String,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flush(cx);
        self.report(self.store.handle(Request::DeleteFolder {
            workspace: workspace.clone(),
            path: path.clone(),
        }));
        let parent = memo_core::folders::parent(&path).map(str::to_string);
        self.go(
            Place {
                workspace,
                section: Section::Notes(parent),
            },
            window,
            cx,
        );
    }

    fn run_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_string();
        self.results = if query.is_empty() {
            None
        } else {
            match self.store.handle(Request::Search {
                query,
                workspace: None,
                limit: Some(SEARCH_LIMIT),
            }) {
                Ok(Response::Search(found)) => Some(found.results),
                _ => Some(Vec::new()),
            }
        };
        cx.notify();
    }

    pub fn open_hit(&mut self, hit: Hit, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.results = None;
        match hit.kind {
            Kind::Note => {
                self.go(
                    Place {
                        workspace: hit.workspace,
                        section: Section::Notes(None),
                    },
                    window,
                    cx,
                );
                self.open_note(hit.id, window, cx);
            }
            Kind::Todo => self.go(
                Place {
                    workspace: hit.workspace,
                    section: Section::Todos,
                },
                window,
                cx,
            ),
        }
    }

    fn add_todo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.new_todo.read(cx).value().trim().to_string();
        let Some(Place {
            workspace,
            section: Section::Todos,
        }) = self.place.clone()
        else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let request = Request::AddTodo {
            workspace,
            text,
            details: String::new(),
            due: None,
            priority: Priority::Medium,
        };
        if self.report(self.store.handle(request)).is_some() {
            self.new_todo
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.reload();
        }
        cx.notify();
    }

    pub fn set_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        self.layout = layout;
        let value = if layout == Layout::Switch {
            "switch\n"
        } else {
            "sidebar\n"
        };
        if let Err(error) = write_config("desktop-layout", value) {
            self.error = Some(format!("Could not save the layout: {error}").into());
        }
        cx.notify();
    }

    pub fn is_collapsed(&self, workspace: &str, path: &str) -> bool {
        self.collapsed
            .contains(&(workspace.to_string(), path.to_string()))
    }

    pub fn toggle_folder(&mut self, workspace: &str, path: &str, cx: &mut Context<Self>) {
        let key = (workspace.to_string(), path.to_string());
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
        let value: String = self
            .collapsed
            .iter()
            .map(|(workspace, path)| format!("{workspace}\t{path}\n"))
            .collect();
        if let Err(error) = write_config("desktop-collapsed", &value) {
            self.error = Some(format!("Could not save the folder state: {error}").into());
        }
        cx.notify();
    }

    pub fn switch_mode(&mut self, todos: bool, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self
            .place
            .as_ref()
            .map(|place| place.workspace.clone())
            .or_else(|| {
                self.workspaces
                    .first()
                    .map(|workspace| workspace.name.clone())
            });
        let Some(workspace) = workspace else { return };
        let section = if todos {
            Section::Todos
        } else {
            Section::Notes(None)
        };
        self.go(Place { workspace, section }, window, cx);
    }
}
