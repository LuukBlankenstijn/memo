use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, tooltip::Tooltip, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use markdown_editor::BlockEditor;
use memo_core::views::{FolderView, TodoRow};
use memo_core::{DueStatus, Hit, Kind, Priority, Request};

use crate::app::{DraggedNote, MemoApp, Naming, Place, Section};

const SIDEBAR_WIDTH: f32 = 230.;
const LIST_WIDTH: f32 = 310.;
const INDENT: f32 = 14.;

fn priority_color(priority: Priority, cx: &App) -> Hsla {
    match priority {
        Priority::High => cx.theme().red,
        Priority::Medium => cx.theme().magenta,
        Priority::Low => cx.theme().blue,
    }
}

fn status_color(status: Option<DueStatus>, cx: &App) -> Hsla {
    match status {
        Some(DueStatus::Overdue) => cx.theme().red,
        Some(DueStatus::Today) => cx.theme().blue,
        Some(DueStatus::Tomorrow) => cx.theme().magenta,
        _ => cx.theme().muted_foreground,
    }
}

fn pill(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .px_2()
        .py_0p5()
        .rounded_md()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .bg(color.opacity(0.15))
        .child(text.into())
}

fn icon_button(
    id: impl Into<ElementId>,
    icon: IconName,
    tooltip: &'static str,
    cx: &App,
) -> Stateful<Div> {
    div()
        .id(id)
        .p_1()
        .rounded_md()
        .hover(|button| button.bg(cx.theme().list_hover))
        .child(
            Icon::new(icon)
                .small()
                .text_color(cx.theme().muted_foreground),
        )
        .tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx))
}

struct SidebarRow {
    id: SharedString,
    icon: IconName,
    label: SharedString,
    count: Option<u32>,
    selected: bool,
    depth: u32,
}

fn sidebar_row(row: SidebarRow, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let SidebarRow {
        id,
        icon,
        label,
        count,
        selected,
        depth,
    } = row;
    h_flex()
        .id(id)
        .gap_2()
        .pl(px(8. + depth as f32 * INDENT))
        .pr_2()
        .py_1()
        .rounded_md()
        .text_sm()
        .when(selected, |row| {
            row.bg(theme.sidebar_accent)
                .text_color(theme.sidebar_accent_foreground)
        })
        .when(!selected, |row| {
            row.hover(|row| row.bg(theme.sidebar_accent.opacity(0.5)))
        })
        .child(Icon::new(icon).small().text_color(if selected {
            theme.primary
        } else {
            theme.muted_foreground
        }))
        .child(div().flex_1().truncate().child(label))
        .when_some(count.filter(|count| *count > 0), |row, count| {
            row.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(count.to_string()),
            )
        })
}

impl MemoApp {
    fn naming_row(&self, depth: u32) -> Option<Div> {
        let inline = self.inline.as_ref()?;
        Some(
            div()
                .pl(px(8. + depth as f32 * INDENT))
                .pr_2()
                .py_0p5()
                .child(Input::new(&inline.input).small()),
        )
    }

    fn naming_here(&self, workspace: &str, parent: Option<&str>) -> bool {
        matches!(&self.inline, Some(inline) if matches!(&inline.naming, Naming::NewFolder { workspace: w, parent: p } if w == workspace && p.as_deref() == parent))
    }

    fn renaming(&self, workspace: &str, path: &str) -> bool {
        matches!(&self.inline, Some(inline) if matches!(&inline.naming, Naming::RenameFolder { workspace: w, path: p } if w == workspace && p == path))
    }

    fn folder_row(
        &self,
        workspace: &str,
        folder: &FolderView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.renaming(workspace, &folder.path) {
            return div()
                .children(self.naming_row(folder.depth + 1))
                .into_any_element();
        }
        let selected = self.place.as_ref()
            == Some(&Place {
                workspace: workspace.to_string(),
                section: Section::Notes(Some(folder.path.clone())),
            });
        let place = Place {
            workspace: workspace.to_string(),
            section: Section::Notes(Some(folder.path.clone())),
        };
        let (target, drop_workspace, note_workspace) = (
            folder.path.clone(),
            workspace.to_string(),
            workspace.to_string(),
        );
        let (menu_workspace, menu_path) = (workspace.to_string(), folder.path.clone());
        let entity = cx.entity().downgrade();
        let drop_color = cx.theme().drop_target;
        sidebar_row(
            SidebarRow {
                id: format!("folder-{workspace}-{}", folder.path).into(),
                icon: IconName::Folder,
                label: folder.name.clone().into(),
                count: Some(folder.notes),
                selected,
                depth: folder.depth + 1,
            },
            cx,
        )
        .on_click(cx.listener(move |this, _, window, cx| this.go(place.clone(), window, cx)))
        .drag_over::<DraggedNote>(move |style, note, _, _| {
            if note.workspace == drop_workspace {
                style.bg(drop_color)
            } else {
                style
            }
        })
        .on_drop(cx.listener(move |this, note: &DraggedNote, _, cx| {
            if note.workspace == note_workspace {
                this.move_note(
                    note.workspace.clone(),
                    note.id.clone(),
                    Some(target.clone()),
                    cx,
                );
            }
        }))
        .context_menu(move |menu, _, _| {
            let (new_w, new_p) = (menu_workspace.clone(), menu_path.clone());
            let (ren_w, ren_p) = (menu_workspace.clone(), menu_path.clone());
            let (del_w, del_p) = (menu_workspace.clone(), menu_path.clone());
            let (new_e, ren_e, del_e) = (entity.clone(), entity.clone(), entity.clone());
            menu.item(
                gpui_kit::component::menu::PopupMenuItem::new("New folder inside").on_click(
                    move |_, window, cx| {
                        new_e
                            .update(cx, |this, cx| {
                                this.start_naming(
                                    Naming::NewFolder {
                                        workspace: new_w.clone(),
                                        parent: Some(new_p.clone()),
                                    },
                                    window,
                                    cx,
                                )
                            })
                            .ok();
                    },
                ),
            )
            .item(
                gpui_kit::component::menu::PopupMenuItem::new("Rename").on_click(
                    move |_, window, cx| {
                        ren_e
                            .update(cx, |this, cx| {
                                this.start_naming(
                                    Naming::RenameFolder {
                                        workspace: ren_w.clone(),
                                        path: ren_p.clone(),
                                    },
                                    window,
                                    cx,
                                )
                            })
                            .ok();
                    },
                ),
            )
            .separator()
            .item(
                gpui_kit::component::menu::PopupMenuItem::new("Delete folder (keeps its notes)")
                    .on_click(move |_, window, cx| {
                        del_e
                            .update(cx, |this, cx| {
                                this.delete_folder(del_w.clone(), del_p.clone(), window, cx)
                            })
                            .ok();
                    }),
            )
        })
        .into_any_element()
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut sections = v_flex().gap_3().px_2().pb_4();
        for workspace in &self.workspaces {
            let name = workspace.name.clone();
            let list = self.lists.get(&name);
            let all = list.map(|list| list.notes.len() as u32);
            let notes_place = Place {
                workspace: name.clone(),
                section: Section::Notes(None),
            };
            let todos_place = Place {
                workspace: name.clone(),
                section: Section::Todos,
            };
            let header_workspace = name.clone();
            let drop_workspace = name.clone();
            let mut section = v_flex().gap_0p5().child(
                h_flex()
                    .pl_2()
                    .pr_1()
                    .pb_1()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child(name.to_uppercase()),
                    )
                    .child(
                        icon_button(
                            SharedString::from(format!("new-folder-{name}")),
                            IconName::FolderPlus,
                            "New folder",
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.start_naming(
                                    Naming::NewFolder {
                                        workspace: header_workspace.clone(),
                                        parent: None,
                                    },
                                    window,
                                    cx,
                                )
                            },
                        )),
                    ),
            );
            let selected_notes = self.place.as_ref() == Some(&notes_place);
            section =
                section.child(
                    sidebar_row(
                        SidebarRow {
                            id: format!("notes-{name}").into(),
                            icon: IconName::Notebook,
                            label: "All notes".into(),
                            count: all,
                            selected: selected_notes,
                            depth: 0,
                        },
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.go(notes_place.clone(), window, cx)
                    }))
                    .drag_over::<DraggedNote>({
                        let drop_color = theme.drop_target;
                        let workspace = drop_workspace.clone();
                        move |style, note, _, _| {
                            if note.workspace == workspace {
                                style.bg(drop_color)
                            } else {
                                style
                            }
                        }
                    })
                    .on_drop(cx.listener({
                        let workspace = drop_workspace.clone();
                        move |this, note: &DraggedNote, _, cx| {
                            if note.workspace == workspace {
                                this.move_note(note.workspace.clone(), note.id.clone(), None, cx);
                            }
                        }
                    })),
                );
            if self.naming_here(&name, None) {
                section = section.children(self.naming_row(1));
            }
            for folder in list.map(|list| list.folders.as_slice()).unwrap_or_default() {
                section = section.child(self.folder_row(&name, folder, cx));
                if self.naming_here(&name, Some(&folder.path)) {
                    section = section.children(self.naming_row(folder.depth + 2));
                }
            }
            let selected_todos = self.place.as_ref() == Some(&todos_place);
            section =
                section.child(
                    sidebar_row(
                        SidebarRow {
                            id: format!("todos-{name}").into(),
                            icon: IconName::ListTodo,
                            label: "Todos".into(),
                            count: Some(workspace.open),
                            selected: selected_todos,
                            depth: 0,
                        },
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.go(todos_place.clone(), window, cx)
                    })),
                );
            sections = sections.child(section);
        }
        let creating_workspace =
            matches!(&self.inline, Some(inline) if matches!(inline.naming, Naming::NewWorkspace));
        v_flex()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex_none()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .text_color(theme.sidebar_foreground)
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .pt_4()
                    .child(sections),
            )
            .when(creating_workspace, |sidebar| {
                sidebar.children(self.naming_row(0))
            })
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(theme.sidebar_border)
                    .child(
                        icon_button("new-workspace", IconName::Plus, "New workspace", cx).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.start_naming(Naming::NewWorkspace, window, cx)
                            }),
                        ),
                    ),
            )
    }

    fn list_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match &self.place {
            _ if self.results.is_some() => "Search".to_string(),
            Some(Place {
                section: Section::Notes(Some(path)),
                ..
            }) => memo_core::folders::name(path).to_string(),
            Some(Place {
                workspace,
                section: Section::Notes(None),
            }) => workspace.clone(),
            _ => String::new(),
        };
        v_flex()
            .px_3()
            .pt_3()
            .pb_2()
            .gap_2()
            .child(
                Input::new(&self.search)
                    .small()
                    .prefix(Icon::new(IconName::Search).small())
                    .cleanable(true),
            )
            .child(
                h_flex()
                    .px_1()
                    .justify_between()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(title),
                    )
                    .child(
                        icon_button("new-note", IconName::SquarePen, "New note", cx)
                            .on_click(cx.listener(|this, _, window, cx| this.new_note(window, cx))),
                    ),
            )
    }

    fn note_rows(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let workspace = self
            .place
            .as_ref()
            .map(|place| place.workspace.clone())
            .unwrap_or_default();
        let folders: Vec<String> = self
            .lists
            .get(&workspace)
            .map(|list| {
                list.folders
                    .iter()
                    .map(|folder| folder.path.clone())
                    .collect()
            })
            .unwrap_or_default();
        let entity = cx.entity().downgrade();
        let mut rows = v_flex().gap_0p5().px_2().pb_2();
        for row in self.visible_notes() {
            let selected = self.open.as_ref().is_some_and(|open| open.id == row.id);
            let id = row.id.clone();
            let title: SharedString = if row.title.is_empty() {
                "Untitled".into()
            } else {
                row.title.clone().into()
            };
            let updated = row
                .updated
                .as_ref()
                .map(|moment| moment.label.clone())
                .unwrap_or_default();
            let mut meta = h_flex()
                .gap_2()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(updated);
            if let Some(checklist) = &row.checklist {
                meta = meta.child(format!("☑ {}/{}", checklist.done, checklist.total));
            }
            if row.conflict {
                meta = meta.child(Icon::new(IconName::GitMerge).xsmall().text_color(theme.red));
            }
            meta = meta.child(div().flex_1().truncate().child(row.excerpt.clone()));
            let dragged = DraggedNote {
                workspace: workspace.clone(),
                id: row.id.clone(),
                title: title.clone(),
            };
            let (menu_workspace, menu_id, menu_folders, current_folder) = (
                workspace.clone(),
                row.id.clone(),
                folders.clone(),
                row.folder.clone(),
            );
            let menu_entity = entity.clone();
            rows = rows.child(
                v_flex()
                    .id(SharedString::from(format!("note-{}", row.id)))
                    .gap_1()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .when(selected, |item| item.bg(theme.list_active))
                    .when(!selected, |item| {
                        item.hover(|item| item.bg(theme.list_hover))
                    })
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(title),
                    )
                    .child(meta)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_note(id.clone(), window, cx)
                    }))
                    .on_drag(dragged, |note, _, _, cx| cx.new(|_| note.clone()))
                    .context_menu(move |menu, window, cx| {
                        let (workspace, id) = (menu_workspace.clone(), menu_id.clone());
                        let (folders, current) = (menu_folders.clone(), current_folder.clone());
                        let move_entity = menu_entity.clone();
                        let menu = menu.submenu("Move to", window, cx, move |mut submenu, _, _| {
                            let targets =
                                std::iter::once(None).chain(folders.iter().cloned().map(Some));
                            for target in targets {
                                if target == current {
                                    continue;
                                }
                                let label =
                                    target.clone().unwrap_or_else(|| "No folder".to_string());
                                let (entity, workspace, id) =
                                    (move_entity.clone(), workspace.clone(), id.clone());
                                submenu = submenu.item(
                                    gpui_kit::component::menu::PopupMenuItem::new(label).on_click(
                                        move |_, _, cx| {
                                            entity
                                                .update(cx, |this, cx| {
                                                    this.move_note(
                                                        workspace.clone(),
                                                        id.clone(),
                                                        target.clone(),
                                                        cx,
                                                    )
                                                })
                                                .ok();
                                        },
                                    ),
                                );
                            }
                            submenu
                        });
                        let (entity, workspace, id) =
                            (menu_entity.clone(), menu_workspace.clone(), menu_id.clone());
                        menu.separator().item(
                            gpui_kit::component::menu::PopupMenuItem::new("Delete note").on_click(
                                move |_, window, cx| {
                                    entity
                                        .update(cx, |this, cx| {
                                            this.delete_note(
                                                workspace.clone(),
                                                id.clone(),
                                                window,
                                                cx,
                                            )
                                        })
                                        .ok();
                                },
                            ),
                        )
                    }),
            );
        }
        div()
            .id("note-list")
            .flex_1()
            .overflow_y_scroll()
            .child(rows)
    }

    fn search_rows(&self, hits: &[Hit], cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut rows = v_flex().gap_0p5().px_2().pb_2();
        if hits.is_empty() {
            rows = rows.child(
                div()
                    .p_4()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("No matches"),
            );
        }
        for (index, hit) in hits.iter().enumerate() {
            let mut title = h_flex().text_sm();
            for segment in &hit.title {
                title = title.child(
                    div()
                        .when(segment.highlight, |text| {
                            text.text_color(theme.primary).font_weight(FontWeight::BOLD)
                        })
                        .when(hit.done, |text| text.line_through())
                        .child(segment.text.clone()),
                );
            }
            let snippet: String = hit
                .snippet
                .as_ref()
                .map(|segments| {
                    segments
                        .iter()
                        .map(|segment| segment.text.as_str())
                        .collect()
                })
                .unwrap_or_default();
            let icon = if hit.kind == Kind::Note {
                IconName::Notebook
            } else {
                IconName::SquareCheck
            };
            let target = hit.clone();
            rows = rows.child(
                v_flex()
                    .id(SharedString::from(format!("hit-{index}-{}", hit.id)))
                    .gap_1()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .hover(|item| item.bg(theme.list_hover))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Icon::new(icon).small().text_color(theme.muted_foreground))
                            .child(title.flex_1().truncate()),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(hit.workspace.clone())
                            .child(div().flex_1().truncate().child(snippet)),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_hit(target.clone(), window, cx)
                    })),
            );
        }
        div()
            .id("search-results")
            .flex_1()
            .overflow_y_scroll()
            .child(rows)
    }

    fn note_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let body = match self.results.clone() {
            Some(hits) => self.search_rows(&hits, cx).into_any_element(),
            None => self.note_rows(cx).into_any_element(),
        };
        v_flex()
            .w(px(LIST_WIDTH))
            .h_full()
            .flex_none()
            .border_r_1()
            .border_color(theme.border)
            .child(self.list_header(cx))
            .child(body)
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
            .min_w_0()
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

    fn todo_row(&self, workspace: &str, row: &TodoRow, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (toggle_workspace, toggle_id, done) = (workspace.to_string(), row.id.clone(), row.done);
        let check = if row.done {
            IconName::SquareCheck
        } else {
            IconName::Square
        };
        let check_color = if row.done {
            theme.muted_foreground
        } else {
            priority_color(row.priority, cx)
        };
        let entity = cx.entity().downgrade();
        let (menu_workspace, menu_id) = (workspace.to_string(), row.id.clone());
        h_flex()
            .id(SharedString::from(format!("todo-{}", row.id)))
            .gap_3()
            .px_3()
            .py_2()
            .rounded_md()
            .hover(|item| item.bg(theme.list_hover))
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
                        this.todo_action(request, cx);
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_sm()
                    .when(row.done, |text| {
                        text.line_through().text_color(theme.muted_foreground)
                    })
                    .child(row.text.clone()),
            )
            .when(row.has_details, |item| {
                item.child(
                    Icon::new(IconName::TextAlignStart)
                        .xsmall()
                        .text_color(theme.muted_foreground),
                )
            })
            .when_some(row.due.as_ref(), |item, due| {
                let label = row
                    .snoozed_until
                    .as_ref()
                    .map_or(due.label.clone(), |snoozed| snoozed.label.clone());
                item.child(pill(
                    label,
                    if row.done {
                        theme.muted_foreground
                    } else {
                        status_color(due.status, cx)
                    },
                ))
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
                    menu = menu.item(
                        gpui_kit::component::menu::PopupMenuItem::new(label).on_click(
                            move |_, _, cx| {
                                entity
                                    .update(cx, |this, cx| {
                                        this.todo_action(
                                            Request::SetPriority {
                                                workspace: workspace.clone(),
                                                id: id.clone(),
                                                priority,
                                            },
                                            cx,
                                        )
                                    })
                                    .ok();
                            },
                        ),
                    );
                }
                let (entity, workspace, id) =
                    (entity.clone(), menu_workspace.clone(), menu_id.clone());
                menu.separator().item(
                    gpui_kit::component::menu::PopupMenuItem::new("Delete todo").on_click(
                        move |_, _, cx| {
                            entity
                                .update(cx, |this, cx| {
                                    this.todo_action(
                                        Request::Delete {
                                            workspace: workspace.clone(),
                                            kind: Kind::Todo,
                                            id: id.clone(),
                                        },
                                        cx,
                                    )
                                })
                                .ok();
                        },
                    ),
                )
            })
    }

    fn todo_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let workspace = self
            .place
            .as_ref()
            .map(|place| place.workspace.clone())
            .unwrap_or_default();
        let mut content = v_flex()
            .w_full()
            .max_w(px(720.))
            .gap_3()
            .px_10()
            .py_8()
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
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(workspace.clone()),
                    ),
            );
        content =
            content.child(Input::new(&self.new_todo).prefix(Icon::new(IconName::Plus).small()));
        if let Some(list) = &self.todos {
            let mut open = v_flex().gap_0p5();
            for row in &list.open {
                open = open.child(self.todo_row(&workspace, row, cx));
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
            if !list.done.is_empty() {
                let expanded = self.show_done;
                content = content.child(
                    h_flex()
                        .id("done-toggle")
                        .gap_1()
                        .px_3()
                        .pt_2()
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
                );
                if expanded {
                    let mut done = v_flex().gap_0p5();
                    for row in &list.done {
                        done = done.child(self.todo_row(&workspace, row, cx));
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
}

impl Render for MemoApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (background, foreground, danger) = (theme.background, theme.foreground, theme.danger);
        let todos = matches!(
            &self.place,
            Some(Place {
                section: Section::Todos,
                ..
            })
        ) && self.results.is_none();
        let mut root = h_flex()
            .size_full()
            .bg(background)
            .text_color(foreground)
            .child(self.sidebar(cx));
        root = if todos {
            root.child(self.todo_panel(cx))
        } else {
            root.child(self.note_list(cx)).child(self.editor(cx))
        };
        if let Some(error) = &self.error {
            root = root.child(
                div()
                    .id("error")
                    .absolute()
                    .bottom_3()
                    .right_3()
                    .max_w(px(420.))
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(danger.opacity(0.15))
                    .text_xs()
                    .text_color(danger)
                    .child(error.clone())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.error = None;
                        cx.notify();
                    })),
            );
        }
        root
    }
}
