use std::sync::LazyLock;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::date_picker::{DatePicker, DatePickerEvent, DatePickerState, DateTime};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::time_field::TimePrecision;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use jiff::civil;
use markdown_editor::{BlockEditor, BlockEditorEvent, BlockEditorState};
use memo_core::views::{Action, Sort, TodoDetail, TodoRow};
use memo_core::{DueStatus, Kind, Priority, Request, Response};

use crate::app::{MemoApp, Place, Section};
use crate::roundtrip;

const DETAILS_DELAY: Duration = Duration::from_millis(600);
const DETAIL_WIDTH: f32 = 400.;
const DEFAULT_TIME: civil::Time = civil::Time::constant(9, 0, 0, 0);

pub struct OpenTodo {
    pub workspace: String,
    pub id: String,
    pub detail: TodoDetail,
    text: Entity<InputState>,
    details: Entity<BlockEditorState>,
    details_math: Entity<crate::math_edit::MathEditing>,
    details_saved: String,
    details_pending: Option<Task<()>>,
    due: Entity<DatePickerState>,
    show_from: Entity<DatePickerState>,
    all_day: bool,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone)]
pub struct DraggedTodo {
    pub workspace: String,
    pub id: String,
    pub text: SharedString,
}

impl Render for DraggedTodo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .px_3()
            .py_1p5()
            .rounded_md()
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .text_sm()
            .child(self.text.clone())
    }
}

static TOKENS: LazyLock<memo_tokens::Tokens> = LazyLock::new(|| {
    memo_tokens::parse(include_str!("../../tokens/tokens.toml")).expect("bundled tokens parse")
});

fn token_color(group: &str, name: &str, cx: &App) -> Hsla {
    let theme = cx.theme();
    let role = TOKENS
        .color
        .get(group)
        .and_then(|roles| roles.get(name))
        .map(memo_tokens::Role::as_str);
    if let Some(color) = role.and_then(|role| cx.try_global::<crate::theme::Palette>()?.color(role))
    {
        return color;
    }
    match role {
        Some("error") => theme.red,
        Some("primary") => theme.blue,
        Some("tertiary") => theme.magenta,
        Some("on_surface_variant") => theme.foreground.opacity(0.7),
        Some("outline_variant") => theme.muted_foreground,
        _ => theme.foreground,
    }
}

pub fn priority_color(priority: Priority, cx: &App) -> Hsla {
    let name = match priority {
        Priority::High => "high",
        Priority::Medium => "medium",
        Priority::Low => "low",
    };
    token_color("priority", name, cx)
}

fn done_color(cx: &App) -> Hsla {
    token_color("text", "done", cx)
}

fn status_color(status: Option<DueStatus>, cx: &App) -> Hsla {
    let name = match status {
        Some(DueStatus::Overdue) => "overdue",
        Some(DueStatus::Today) => "today",
        Some(DueStatus::Tomorrow) => "tomorrow",
        Some(DueStatus::Upcoming) => "upcoming",
        Some(DueStatus::Later) => "later",
        None => return done_color(cx),
    };
    token_color("status", name, cx)
}

fn due_pill(
    label: impl Into<SharedString>,
    status: Option<DueStatus>,
    done: bool,
    cx: &App,
) -> Div {
    let urgent = matches!(
        status,
        Some(DueStatus::Overdue | DueStatus::Today | DueStatus::Tomorrow)
    );
    match (done, urgent) {
        (false, true) => {
            let color = status_color(status, cx);
            pill(label, color, color.opacity(0.15))
        }
        (false, false) => pill(label, status_color(status, cx), cx.theme().secondary),
        (true, _) => pill(label, done_color(cx), cx.theme().secondary.opacity(0.5)),
    }
}

fn pill(text: impl Into<SharedString>, color: Hsla, background: Hsla) -> Div {
    div()
        .px_2()
        .py_0p5()
        .rounded_md()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .bg(background)
        .child(text.into())
}

fn chip(id: impl Into<ElementId>, selected: bool, tint: Option<Hsla>, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let chip = h_flex()
        .id(id)
        .gap_1p5()
        .px_3()
        .py_1()
        .rounded_full()
        .text_sm();
    match (selected, tint) {
        (true, Some(tint)) => chip
            .bg(tint.opacity(0.18))
            .text_color(tint)
            .font_weight(FontWeight::SEMIBOLD),
        (true, None) => chip
            .bg(theme.primary.opacity(0.18))
            .text_color(theme.primary)
            .font_weight(FontWeight::SEMIBOLD),
        (false, _) => chip
            .bg(theme.secondary)
            .text_color(theme.foreground.opacity(0.7))
            .hover(|chip| chip.bg(theme.secondary_hover).text_color(theme.foreground)),
    }
}

fn section_label(text: &'static str, cx: &App) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().muted_foreground)
        .child(text)
}

fn parse_due(value: &str) -> Option<(civil::DateTime, bool)> {
    if value.len() == 10 {
        let date: civil::Date = value.parse().ok()?;
        Some((date.to_datetime(DEFAULT_TIME), true))
    } else {
        Some((value.parse().ok()?, false))
    }
}

fn format_due(at: civil::DateTime, all_day: bool) -> String {
    if all_day {
        at.date().to_string()
    } else {
        at.strftime("%Y-%m-%dT%H:%M").to_string()
    }
}

impl MemoApp {
    fn fetch_todo(&mut self, workspace: &str, id: &str) -> Option<TodoDetail> {
        match self.store.handle(Request::Todo {
            workspace: workspace.to_string(),
            id: id.to_string(),
        }) {
            Ok(Response::Todo(detail)) => Some(*detail),
            _ => None,
        }
    }

    pub fn open_todo(
        &mut self,
        workspace: String,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flush_todo(cx);
        let Some(detail) = self.fetch_todo(&workspace, &id) else {
            return;
        };
        let text = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder("What needs doing?");
            input.set_value(detail.row.text.clone(), window, cx);
            input
        });
        let details = cx.new(|cx| {
            BlockEditorState::new(window, cx)
                .with_markdown_extensions(crate::math::extensions())
                .with_input_rule_filter(crate::math_edit::input_rule_filter)
                .with_source(&detail.details)
        });
        let details_math = cx.new(|cx| crate::math_edit::MathEditing::new(&details, cx));
        let parsed = detail
            .row
            .due
            .as_ref()
            .and_then(|due| parse_due(&due.value));
        let all_day = parsed.is_none_or(|(_, all_day)| all_day);
        let due = cx.new(|cx| {
            let mut picker = DatePickerState::new(window, cx).default_time(DEFAULT_TIME);
            if !all_day {
                picker = picker.time_precision(TimePrecision::Minute);
            }
            if let Some((at, _)) = parsed {
                picker.set_date_time(at, window, cx);
            }
            picker
        });
        let show_from = cx.new(|cx| {
            let mut picker = DatePickerState::new(window, cx).default_time(DEFAULT_TIME);
            if let Some(date) = detail
                .row
                .show_from
                .as_ref()
                .and_then(|show_from| show_from.value.parse::<civil::Date>().ok())
            {
                picker.set_date_time(date.to_datetime(DEFAULT_TIME), window, cx);
            }
            picker
        });
        let subscriptions = vec![
            cx.subscribe_in(&text, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.save_todo_text(cx);
                }
            }),
            cx.subscribe(&details, |this, _, event: &BlockEditorEvent, cx| {
                if let BlockEditorEvent::Changed { .. } = event {
                    this.schedule_details(cx);
                }
            }),
            cx.subscribe_in(&due, window, |this, _, event: &DatePickerEvent, _, cx| {
                let DatePickerEvent::Change(value) = event;
                if let DateTime::Single(Some(at)) = value {
                    let all_day = this.open_todo.as_ref().is_some_and(|open| open.all_day);
                    this.set_due(Some(format_due(*at, all_day)), cx);
                }
            }),
            cx.subscribe_in(
                &show_from,
                window,
                |this, _, event: &DatePickerEvent, _, cx| {
                    let DatePickerEvent::Change(value) = event;
                    if let DateTime::Single(Some(at)) = value {
                        this.set_show_from(Some(at.date().to_string()), cx);
                    }
                },
            ),
        ];
        self.open_todo = Some(OpenTodo {
            workspace,
            id,
            details_saved: detail.details.clone(),
            detail,
            text,
            details,
            details_math,
            details_pending: None,
            due,
            show_from,
            all_day,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    pub fn close_todo(&mut self, cx: &mut Context<Self>) {
        self.flush_todo(cx);
        self.open_todo = None;
        cx.notify();
    }

    fn refresh_todo(&mut self) {
        let Some((workspace, id)) = self
            .open_todo
            .as_ref()
            .map(|open| (open.workspace.clone(), open.id.clone()))
        else {
            return;
        };
        match self.fetch_todo(&workspace, &id) {
            Some(detail) => {
                if let Some(open) = &mut self.open_todo {
                    open.detail = detail;
                }
            }
            None => self.open_todo = None,
        }
    }

    pub fn todo_request(&mut self, request: Request, cx: &mut Context<Self>) {
        match self.store.handle(request) {
            Ok(_) => {}
            Err(error) => self.error = Some(error.to_string().into()),
        }
        self.reload();
        self.refresh_todo();
        cx.notify();
    }

    fn todo_ids(&self) -> Option<(String, String)> {
        self.open_todo
            .as_ref()
            .map(|open| (open.workspace.clone(), open.id.clone()))
    }

    fn save_todo_text(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.open_todo else { return };
        let text = open.text.read(cx).value().trim().to_string();
        if text.is_empty() || text == open.detail.row.text {
            return;
        }
        let request = Request::EditTodo {
            workspace: open.workspace.clone(),
            id: open.id.clone(),
            text: Some(text),
            details: None,
        };
        self.todo_request(request, cx);
    }

    fn schedule_details(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open_todo else {
            return;
        };
        open.details_pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DETAILS_DELAY).await;
            this.update(cx, |this, cx| this.save_details_when_idle(cx))
                .ok();
        }));
    }

    fn save_details_when_idle(&mut self, cx: &mut Context<Self>) {
        if self
            .open_todo
            .as_ref()
            .is_some_and(|open| open.details_math.read(cx).is_revealed())
        {
            return;
        }
        self.flush_todo(cx);
    }

    pub fn flush_todo(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &self.open_todo {
            open.details_math.update(cx, |math, cx| math.finish(cx));
        }
        let Some(open) = &mut self.open_todo else {
            return;
        };
        if open.details_pending.take().is_none() {
            return;
        }
        let details = open.details.read(cx).source();
        if roundtrip::unchanged(&open.details_saved, &details) {
            return;
        }
        open.details_saved = details.clone();
        let request = Request::EditTodo {
            workspace: open.workspace.clone(),
            id: open.id.clone(),
            text: None,
            details: Some(details),
        };
        self.todo_request(request, cx);
    }

    fn set_due(&mut self, due: Option<String>, cx: &mut Context<Self>) {
        let Some((workspace, id)) = self.todo_ids() else {
            return;
        };
        self.todo_request(Request::SetDue { workspace, id, due }, cx);
    }

    fn set_show_from(&mut self, show_from: Option<String>, cx: &mut Context<Self>) {
        let Some((workspace, id)) = self.todo_ids() else {
            return;
        };
        self.todo_request(
            Request::SetShowFrom {
                workspace,
                id,
                show_from,
            },
            cx,
        );
    }

    fn set_all_day(&mut self, all_day: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open_todo else {
            return;
        };
        open.all_day = all_day;
        let current = open
            .detail
            .row
            .due
            .as_ref()
            .and_then(|due| parse_due(&due.value))
            .map(|(at, _)| at);
        let picker = cx.new(|cx| {
            let mut picker = DatePickerState::new(window, cx).default_time(DEFAULT_TIME);
            if !all_day {
                picker = picker.time_precision(TimePrecision::Minute);
            }
            if let Some(at) = current {
                picker.set_date_time(at, window, cx);
            }
            picker
        });
        let subscription = cx.subscribe_in(
            &picker,
            window,
            |this, _, event: &DatePickerEvent, _, cx| {
                let DatePickerEvent::Change(value) = event;
                if let DateTime::Single(Some(at)) = value {
                    let all_day = this.open_todo.as_ref().is_some_and(|open| open.all_day);
                    this.set_due(Some(format_due(*at, all_day)), cx);
                }
            },
        );
        if let Some(open) = &mut self.open_todo {
            open.due = picker;
            open._subscriptions.push(subscription);
        }
        if let Some(at) = current {
            self.set_due(Some(format_due(at, all_day)), cx);
        }
        cx.notify();
    }

    fn todo_row(
        &self,
        workspace: &str,
        row: &TodoRow,
        manual: bool,
        later: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let selected = self
            .open_todo
            .as_ref()
            .is_some_and(|open| open.id == row.id);
        let (toggle_workspace, toggle_id, done) = (workspace.to_string(), row.id.clone(), row.done);
        let check = if row.done {
            IconName::SquareCheck
        } else {
            IconName::Square
        };
        let check_color = if row.done {
            done_color(cx)
        } else {
            priority_color(row.priority, cx)
        };
        let (open_workspace, open_id) = (workspace.to_string(), row.id.clone());
        let entity = cx.entity().downgrade();
        let (menu_workspace, menu_id) = (workspace.to_string(), row.id.clone());
        let dragged = DraggedTodo {
            workspace: workspace.to_string(),
            id: row.id.clone(),
            text: row.text.clone().into(),
        };
        let (drop_workspace, drop_id) = (workspace.to_string(), row.id.clone());
        let drop_color = theme.drop_target;
        h_flex()
            .id(SharedString::from(format!("todo-{}", row.id)))
            .gap_3()
            .px_3()
            .py_2()
            .rounded_md()
            .when(selected, |item| item.bg(theme.list_active))
            .when(!selected, |item| {
                item.hover(|item| item.bg(theme.list_hover))
            })
            .when(manual && !row.done, |item| {
                item.child(
                    div()
                        .id(SharedString::from(format!("grip-{}", row.id)))
                        .cursor_grab()
                        .child(
                            Icon::new(IconName::GripVertical)
                                .small()
                                .text_color(theme.muted_foreground),
                        )
                        .on_drag(dragged, |todo, _, _, cx| cx.new(|_| todo.clone())),
                )
                .drag_over::<DraggedTodo>(move |style, _, _, _| {
                    style.border_t_2().border_color(drop_color)
                })
                .on_drop(cx.listener(move |this, todo: &DraggedTodo, _, cx| {
                    if todo.workspace == drop_workspace {
                        this.move_todo_before(&drop_workspace, &todo.id, &drop_id, cx);
                    }
                }))
            })
            .child(
                div()
                    .id(SharedString::from(format!("check-{}", row.id)))
                    .child(Icon::new(check).text_color(check_color))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let (workspace, id) = (toggle_workspace.clone(), toggle_id.clone());
                        let request = if done {
                            Request::Reopen { workspace, id }
                        } else {
                            Request::Complete { workspace, id }
                        };
                        this.todo_request(request, cx);
                    })),
            )
            .child(
                div()
                    .id(SharedString::from(format!("text-{}", row.id)))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .when(row.done, |text| {
                        text.line_through().text_color(done_color(cx))
                    })
                    .child(row.text.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_todo(open_workspace.clone(), open_id.clone(), window, cx)
                    })),
            )
            .when(row.conflict, |item| {
                item.child(Icon::new(IconName::GitMerge).xsmall().text_color(theme.red))
            })
            .when(row.has_details, |item| {
                item.child(
                    Icon::new(IconName::TextAlignStart)
                        .xsmall()
                        .text_color(theme.muted_foreground),
                )
            })
            .when_some(
                row.show_from
                    .as_ref()
                    .and_then(|show_from| show_from.from.as_ref())
                    .filter(|_| later),
                |item, from| {
                    item.child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("from {}", from.label)),
                    )
                },
            )
            .when_some(row.due.as_ref(), |item, due| {
                let label = row
                    .snoozed_until
                    .as_ref()
                    .map_or(due.label.clone(), |snoozed| snoozed.label.clone());
                item.child(due_pill(label, due.status, row.done, cx))
            })
            .context_menu(move |menu, _, _| {
                let mut menu = menu;
                for (label, priority) in [
                    ("High priority", Priority::High),
                    ("Medium priority", Priority::Medium),
                    ("Low priority", Priority::Low),
                ] {
                    let (entity, workspace, id) =
                        (entity.clone(), menu_workspace.clone(), menu_id.clone());
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        entity
                            .update(cx, |this, cx| {
                                this.todo_request(
                                    Request::SetPriority {
                                        workspace: workspace.clone(),
                                        id: id.clone(),
                                        priority,
                                    },
                                    cx,
                                )
                            })
                            .ok();
                    }));
                }
                let (entity, workspace, id) =
                    (entity.clone(), menu_workspace.clone(), menu_id.clone());
                menu.separator()
                    .item(PopupMenuItem::new("Delete todo").on_click(move |_, _, cx| {
                        entity
                            .update(cx, |this, cx| {
                                this.todo_request(
                                    Request::Delete {
                                        workspace: workspace.clone(),
                                        kind: Kind::Todo,
                                        id: id.clone(),
                                    },
                                    cx,
                                )
                            })
                            .ok();
                    }))
            })
    }

    fn move_todo_before(
        &mut self,
        workspace: &str,
        moved: &str,
        target: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(list) = &self.todos else { return };
        let Some(position) = list
            .open
            .iter()
            .filter(|row| row.id != moved)
            .position(|row| row.id == target)
        else {
            return;
        };
        if moved == target {
            return;
        }
        let request = Request::MoveTodo {
            workspace: workspace.to_string(),
            id: moved.to_string(),
            position: position as u32,
        };
        self.todo_request(request, cx);
    }

    fn sort_chips(&self, workspace: &str, sort: Sort, cx: &mut Context<Self>) -> impl IntoElement {
        let mut chips = h_flex().gap_1();
        for (label, choice) in [
            ("Priority", Sort::Priority),
            ("Due", Sort::Due),
            ("Manual", Sort::Manual),
        ] {
            let workspace = workspace.to_string();
            chips = chips.child(
                chip(
                    SharedString::from(format!("sort-{label}")),
                    sort == choice,
                    None,
                    cx,
                )
                .text_xs()
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.todo_request(
                        Request::SetSort {
                            workspace: workspace.clone(),
                            sort: choice,
                        },
                        cx,
                    )
                })),
            );
        }
        chips
    }

    pub fn todo_list_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let workspace = self
            .place
            .as_ref()
            .map(|place| place.workspace.clone())
            .unwrap_or_default();
        let sort = self.todos.as_ref().map_or(Sort::Priority, |list| list.sort);
        let manual = sort == Sort::Manual;
        let mut content = v_flex()
            .w_full()
            .max_w(px(720.))
            .gap_3()
            .px_8()
            .py_6()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .child("Todos"),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(workspace.clone())
                            .when_some(
                                self.todos.as_ref().and_then(|list| list.mute.label.clone()),
                                |header, label| {
                                    header.child(
                                        h_flex()
                                            .gap_1()
                                            .text_xs()
                                            .child(Icon::new(IconName::BellOff).xsmall())
                                            .child(div().truncate().child(label)),
                                    )
                                },
                            ),
                    )
                    .child(self.sort_chips(&workspace, sort, cx)),
            );
        content =
            content.child(Input::new(&self.new_todo).prefix(Icon::new(IconName::Plus).small()));
        if let Some(list) = &self.todos {
            let mut open = v_flex().gap_0p5();
            for row in &list.open {
                open = open.child(self.todo_row(&workspace, row, manual, false, cx));
            }
            if list.open.is_empty() {
                open = open.child(
                    div()
                        .p_3()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("Nothing to do."),
                );
            }
            content = content.child(open);
            if !list.later.is_empty() {
                let expanded = self.show_later;
                let next = list.later[0]
                    .show_from
                    .as_ref()
                    .and_then(|show_from| show_from.from.as_ref())
                    .map(|from| format!(" · next {}", from.label))
                    .unwrap_or_default();
                content = content.child(
                    h_flex()
                        .id("later-toggle")
                        .px_3()
                        .gap_1()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(format!("{} later{next}", list.later.len()))
                        .child(
                            Icon::new(if expanded {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            })
                            .xsmall(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_later = !this.show_later;
                            cx.notify();
                        })),
                );
                if expanded {
                    let mut later = v_flex().gap_0p5();
                    for row in &list.later {
                        later = later.child(self.todo_row(&workspace, row, false, true, cx));
                    }
                    content = content.child(later);
                }
            }
            if !list.done.is_empty() {
                let expanded = self.show_done;
                let clear_workspace = workspace.clone();
                let done_ids: Vec<String> = list.done.iter().map(|row| row.id.clone()).collect();
                content = content.child(
                    h_flex()
                        .px_3()
                        .pt_2()
                        .gap_1()
                        .child(
                            h_flex()
                                .id("done-toggle")
                                .gap_1()
                                .flex_1()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.muted_foreground)
                                .child(format!("Done ({})", list.done.len()))
                                .child(
                                    Icon::new(if expanded {
                                        IconName::ChevronUp
                                    } else {
                                        IconName::ChevronDown
                                    })
                                    .xsmall(),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_done = !this.show_done;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("clear-done")
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(IconName::Trash))
                                .tooltip("Delete every done todo")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    for id in &done_ids {
                                        this.store
                                            .handle(Request::Delete {
                                                workspace: clear_workspace.clone(),
                                                kind: Kind::Todo,
                                                id: id.clone(),
                                            })
                                            .ok();
                                    }
                                    this.todo_request(
                                        Request::Todos {
                                            workspace: clear_workspace.clone(),
                                        },
                                        cx,
                                    );
                                })),
                        ),
                );
                if expanded {
                    let mut done = v_flex().gap_0p5();
                    for row in &list.done {
                        done = done.child(self.todo_row(&workspace, row, false, false, cx));
                    }
                    content = content.child(done);
                }
            }
        }
        div()
            .id("todo-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .child(content)
    }

    pub fn todo_detail_panel(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let open = self.open_todo.as_ref()?;
        let theme = cx.theme().clone();
        let detail = &open.detail;
        let row = &detail.row;
        let (workspace, id) = (open.workspace.clone(), open.id.clone());
        let targets: Vec<String> = self
            .workspaces
            .iter()
            .map(|workspace| workspace.name.clone())
            .filter(|name| *name != open.workspace)
            .collect();
        let entity = cx.entity().downgrade();

        let header = h_flex()
            .gap_2()
            .child(pill(
                open.workspace.clone(),
                theme.foreground.opacity(0.7),
                theme.secondary,
            ))
            .child(div().flex_1())
            .when(!targets.is_empty(), |header| {
                let (workspace, id, entity) = (workspace.clone(), id.clone(), entity.clone());
                header.child(
                    Button::new("todo-move")
                        .ghost()
                        .small()
                        .icon(Icon::new(IconName::FolderInput))
                        .tooltip("Move to workspace")
                        .dropdown_menu(move |mut menu, _, _| {
                            for target in &targets {
                                let (entity, workspace, id, target) = (
                                    entity.clone(),
                                    workspace.clone(),
                                    id.clone(),
                                    target.clone(),
                                );
                                menu = menu.item(PopupMenuItem::new(target.clone()).on_click(
                                    move |_, _, cx| {
                                        entity
                                            .update(cx, |this, cx| {
                                                this.open_todo = None;
                                                this.todo_request(
                                                    Request::MoveToWorkspace {
                                                        workspace: workspace.clone(),
                                                        kind: Kind::Todo,
                                                        id: id.clone(),
                                                        to: target.clone(),
                                                    },
                                                    cx,
                                                );
                                            })
                                            .ok();
                                    },
                                ));
                            }
                            menu
                        }),
                )
            })
            .child({
                let (workspace, id) = (workspace.clone(), id.clone());
                Button::new("todo-delete")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::Trash).text_color(theme.red))
                    .tooltip("Delete")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_todo = None;
                        this.todo_request(
                            Request::Delete {
                                workspace: workspace.clone(),
                                kind: Kind::Todo,
                                id: id.clone(),
                            },
                            cx,
                        );
                    }))
            })
            .child(
                Button::new("todo-close")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::X))
                    .tooltip("Close")
                    .on_click(cx.listener(|this, _, _, cx| this.close_todo(cx))),
            );

        let mut priorities = h_flex().gap_2();
        for (label, priority) in [
            ("Low", Priority::Low),
            ("Medium", Priority::Medium),
            ("High", Priority::High),
        ] {
            let (workspace, id) = (workspace.clone(), id.clone());
            priorities = priorities.child(
                chip(
                    SharedString::from(format!("priority-{label}")),
                    row.priority == priority,
                    Some(priority_color(priority, cx)),
                    cx,
                )
                .child(
                    div()
                        .size_2()
                        .rounded_full()
                        .bg(priority_color(priority, cx)),
                )
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.todo_request(
                        Request::SetPriority {
                            workspace: workspace.clone(),
                            id: id.clone(),
                            priority,
                        },
                        cx,
                    )
                })),
            );
        }

        let due_row = h_flex()
            .gap_2()
            .child(
                div().w(px(220.)).child(
                    DatePicker::new(&open.due)
                        .small()
                        .placeholder("Set a due date"),
                ),
            )
            .child(
                Switch::new("all-day")
                    .label("All day")
                    .checked(open.all_day)
                    .on_change(cx.listener(|this, value: &bool, window, cx| {
                        this.set_all_day(*value, window, cx)
                    })),
            )
            .when(row.due.is_some(), |due| {
                due.child(
                    Button::new("due-clear")
                        .ghost()
                        .small()
                        .icon(Icon::new(IconName::X))
                        .tooltip("Remove the due date")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.set_due(None, cx);
                            if let Some(open) = &this.open_todo {
                                let picker = open.due.clone();
                                picker.update(cx, |picker, cx| {
                                    picker.set_date(
                                        gpui_kit::component::calendar::Date::Single(None),
                                        window,
                                        cx,
                                    )
                                });
                            }
                        })),
                )
            });

        let mut parts = v_flex()
            .gap_4()
            .child(header)
            .child(Input::new(&open.text).large().appearance(false).text_xl())
            .child(
                v_flex()
                    .gap_1p5()
                    .child(section_label("Details", cx))
                    .child(crate::insert::insert_menu(
                        div()
                            .id("todo-details")
                            .min_h(px(96.))
                            .rounded_lg()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.secondary.opacity(0.5))
                            .child(BlockEditor::new(&open.details).min_h(px(96.)).px_3().py_2()),
                        &open.details,
                    )),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(section_label("Priority", cx))
                    .child(priorities),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(section_label("Due", cx))
                    .child(due_row)
                    .when_some(row.due.as_ref(), |section, due| {
                        section.child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if row.done {
                                    done_color(cx)
                                } else {
                                    status_color(due.status, cx)
                                })
                                .child(due.label.clone()),
                        )
                    }),
            );

        if !row.done && row.due.is_some() && !detail.snooze_options.is_empty() {
            let title = row
                .snoozed_until
                .as_ref()
                .map_or("Snooze".to_string(), |until| {
                    format!("Snoozed until {}", until.label)
                });
            let mut options = h_flex().gap_2().flex_wrap();
            for option in &detail.snooze_options {
                let (workspace, id, until) = (workspace.clone(), id.clone(), option.until.clone());
                options = options.child(
                    chip(
                        SharedString::from(format!("snooze-{}", option.label)),
                        false,
                        None,
                        cx,
                    )
                    .child(
                        Icon::new(IconName::AlarmClock)
                            .xsmall()
                            .text_color(theme.primary),
                    )
                    .child(option.label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.todo_request(
                            Request::Snooze {
                                workspace: workspace.clone(),
                                id: id.clone(),
                                until: until.clone(),
                            },
                            cx,
                        )
                    })),
                );
            }
            parts = parts.child(
                v_flex()
                    .gap_1p5()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child(title),
                    )
                    .child(options),
            );
        }

        if row.actions.contains(&Action::SetShowFrom) {
            let title = row.show_from.as_ref().map_or_else(
                || "Show from".to_string(),
                |show_from| match &show_from.from {
                    Some(from) => format!("Shown from {}", from.label),
                    None => format!("Show {}", show_from.label),
                },
            );
            let current = row
                .show_from
                .as_ref()
                .map(|show_from| show_from.value.clone());
            let mut options = h_flex().gap_2().flex_wrap();
            for option in &detail.show_from_options {
                let value = option.value.clone();
                options = options.child(
                    chip(
                        SharedString::from(format!("show-from-{}", option.value)),
                        current.as_deref() == Some(option.value.as_str()),
                        None,
                        cx,
                    )
                    .child(Icon::new(IconName::Eye).xsmall().text_color(theme.primary))
                    .child(option.label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_show_from(Some(value.clone()), cx)
                    })),
                );
            }
            let picker = h_flex()
                .gap_2()
                .child(
                    div().w(px(220.)).child(
                        DatePicker::new(&open.show_from)
                            .small()
                            .placeholder("Pick a date…"),
                    ),
                )
                .when(current.is_some(), |picker| {
                    picker.child(
                        Button::new("show-from-clear")
                            .ghost()
                            .small()
                            .icon(Icon::new(IconName::X))
                            .label("Clear")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_show_from(None, cx);
                                if let Some(open) = &this.open_todo {
                                    let picker = open.show_from.clone();
                                    picker.update(cx, |picker, cx| {
                                        picker.set_date(
                                            gpui_kit::component::calendar::Date::Single(None),
                                            window,
                                            cx,
                                        )
                                    });
                                }
                            })),
                    )
                });
            parts = parts.child(
                v_flex()
                    .gap_1p5()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child(title),
                    )
                    .when(!detail.show_from_options.is_empty(), |section| {
                        section.child(options)
                    })
                    .child(picker),
            );
        }

        let stamps = [
            detail
                .created
                .as_ref()
                .map(|at| format!("Created {}", at.label)),
            detail
                .updated
                .as_ref()
                .map(|at| format!("updated {}", at.label)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        let (complete_workspace, complete_id, done) = (workspace.clone(), id.clone(), row.done);
        parts = parts.child(
            h_flex()
                .gap_2()
                .pt_2()
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(stamps),
                )
                .child(
                    Button::new("todo-done")
                        .when(done, |button| {
                            button.icon(Icon::new(IconName::Undo2)).label("Reopen")
                        })
                        .when(!done, |button| {
                            button
                                .primary()
                                .icon(Icon::new(IconName::Check))
                                .label("Done")
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let (workspace, id) = (complete_workspace.clone(), complete_id.clone());
                            let request = if done {
                                Request::Reopen { workspace, id }
                            } else {
                                Request::Complete { workspace, id }
                            };
                            this.todo_request(request, cx);
                        })),
                ),
        );

        Some(
            div()
                .id("todo-detail")
                .w(px(DETAIL_WIDTH))
                .h_full()
                .flex_none()
                .border_l_1()
                .border_color(theme.border)
                .overflow_y_scroll()
                .child(parts.px_6().py_6()),
        )
    }

    pub fn is_todo_place(&self) -> bool {
        matches!(
            &self.place,
            Some(Place {
                section: Section::Todos,
                ..
            })
        )
    }
}
