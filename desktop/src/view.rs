use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, tooltip::Tooltip, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use markdown_editor::BlockEditor;
use memo_core::views::FolderView;
use memo_core::{Hit, Kind};

use crate::app::{DraggedNote, Layout, MemoApp, Naming, Place, Section};
use crate::insert::insert_menu;
use crate::mute::mute_menu;

const SIDEBAR_WIDTH: f32 = 230.;
const LIST_WIDTH: f32 = 310.;
const INDENT: f32 = 14.;
const EXPANDER: f32 = 14.;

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
    expander: Option<AnyElement>,
    mute: Option<SharedString>,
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
        expander,
        mute,
    } = row;
    let indent = 8. + depth as f32 * INDENT;
    h_flex()
        .id(id)
        .gap_2()
        .pl(px(if expander.is_some() {
            (indent - EXPANDER - 8.).max(2.)
        } else {
            indent
        }))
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
        .when(mute.is_some(), |row| row.text_color(theme.muted_foreground))
        .children(expander)
        .child(
            Icon::new(if mute.is_some() {
                IconName::BellOff
            } else {
                icon
            })
            .small()
            .text_color(if selected && mute.is_none() {
                theme.primary
            } else {
                theme.muted_foreground
            }),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(label))
                .when_some(mute.clone(), |text, mute| {
                    text.child(div().text_xs().truncate().child(mute))
                }),
        )
        .when_some(
            count.filter(|count| *count > 0 && mute.is_none()),
            |row, count| {
                row.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(count.to_string()),
                )
            },
        )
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

    fn mode_switch(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let todos = self.is_todo_place();
        let mut switch = h_flex()
            .mx_3()
            .mb_3()
            .p(px(3.))
            .gap(px(3.))
            .rounded_lg()
            .bg(theme.sidebar_accent.opacity(0.6));
        for (label, icon, to_todos) in [
            ("Notes", IconName::Notebook, false),
            ("Todos", IconName::ListTodo, true),
        ] {
            let active = todos == to_todos;
            switch = switch.child(
                h_flex()
                    .id(SharedString::from(format!("mode-{label}")))
                    .flex_1()
                    .justify_center()
                    .gap_1p5()
                    .py_1()
                    .rounded_md()
                    .text_sm()
                    .when(active, |segment| {
                        segment
                            .bg(theme.background)
                            .shadow_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                    })
                    .when(!active, |segment| {
                        segment
                            .text_color(theme.muted_foreground)
                            .hover(|segment| segment.text_color(theme.sidebar_foreground))
                    })
                    .child(Icon::new(icon).small().text_color(if active {
                        theme.primary
                    } else {
                        theme.muted_foreground
                    }))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.switch_mode(to_todos, window, cx)
                    })),
            );
        }
        switch
    }

    fn folder_row(
        &self,
        workspace: &str,
        folder: &FolderView,
        children: bool,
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
        let collapsed = self.is_collapsed(workspace, &folder.path);
        let (toggle_workspace, toggle_path) = (workspace.to_string(), folder.path.clone());
        let expander = div()
            .id(SharedString::from(format!(
                "fold-{workspace}-{}",
                folder.path
            )))
            .w(px(EXPANDER))
            .flex()
            .justify_center()
            .when(children, |expander| {
                expander
                    .rounded_sm()
                    .hover(|expander| expander.bg(cx.theme().list_hover))
                    .child(
                        Icon::new(if collapsed {
                            IconName::ChevronRight
                        } else {
                            IconName::ChevronDown
                        })
                        .xsmall()
                        .text_color(cx.theme().muted_foreground),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_folder(&toggle_workspace, &toggle_path, cx);
                    }))
            });
        sidebar_row(
            SidebarRow {
                id: format!("folder-{workspace}-{}", folder.path).into(),
                icon: IconName::Folder,
                label: folder.name.clone().into(),
                count: Some(folder.notes),
                selected,
                depth: folder.depth + 1,
                expander: Some(expander.into_any_element()),
                mute: None,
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
                PopupMenuItem::new("New folder inside").on_click(move |_, window, cx| {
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
                }),
            )
            .item(PopupMenuItem::new("Rename").on_click(move |_, window, cx| {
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
            }))
            .separator()
            .item(
                PopupMenuItem::new("Delete folder (keeps its notes)").on_click(
                    move |_, window, cx| {
                        del_e
                            .update(cx, |this, cx| {
                                this.delete_folder(del_w.clone(), del_p.clone(), window, cx)
                            })
                            .ok();
                    },
                ),
            )
        })
        .into_any_element()
    }

    fn todo_workspaces(&self, cx: &mut Context<Self>) -> Div {
        let entity = cx.entity().downgrade();
        let mut rows = v_flex().gap_0p5().px_2().pb_4();
        for workspace in &self.workspaces {
            let place = Place {
                workspace: workspace.name.clone(),
                section: Section::Todos,
            };
            let selected = self.place.as_ref() == Some(&place);
            let (entity, name, mute) = (
                entity.clone(),
                workspace.name.clone(),
                workspace.mute.clone(),
            );
            rows = rows.child(
                sidebar_row(
                    SidebarRow {
                        id: format!("todo-workspace-{}", workspace.name).into(),
                        icon: IconName::ListTodo,
                        label: workspace.name.clone().into(),
                        count: Some(workspace.open),
                        selected,
                        depth: 0,
                        expander: None,
                        mute: workspace.mute.label.clone().map(Into::into),
                    },
                    cx,
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.go(place.clone(), window, cx)),
                )
                .context_menu(move |menu, _, _| mute_menu(menu, &name, &mute, &entity)),
            );
        }
        rows
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let switch = self.layout == Layout::Switch;
        let entity = cx.entity().downgrade();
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
            let muted = workspace.mute.muted;
            let (menu_entity, menu_name, menu_mute) =
                (entity.clone(), name.clone(), workspace.mute.clone());
            let (button_entity, button_name, button_mute) =
                (entity.clone(), name.clone(), workspace.mute.clone());
            let mut section = v_flex().gap_0p5().child(
                h_flex()
                    .id(SharedString::from(format!("workspace-{name}")))
                    .pl_2()
                    .pr_1()
                    .pb_1()
                    .gap_1()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .when(muted, |title| title.opacity(0.6))
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(div().truncate().child(name.to_uppercase()))
                                    .when(muted, |title| {
                                        title.child(Icon::new(IconName::BellOff).xsmall())
                                    }),
                            )
                            .when_some(
                                workspace.mute.label.clone().filter(|_| switch),
                                |title, label| title.child(div().truncate().child(label)),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("mute-{name}")))
                            .ghost()
                            .xsmall()
                            .icon(
                                Icon::new(if muted {
                                    IconName::BellOff
                                } else {
                                    IconName::Bell
                                })
                                .text_color(theme.muted_foreground),
                            )
                            .tooltip(if muted { "Muted" } else { "Mute" })
                            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                                mute_menu(menu, &button_name, &button_mute, &button_entity)
                            }),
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
                    )
                    .context_menu(move |menu, _, _| {
                        mute_menu(menu, &menu_name, &menu_mute, &menu_entity)
                    }),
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
                            expander: None,
                            mute: None,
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
            let folders = list.map(|list| list.folders.as_slice()).unwrap_or_default();
            for (index, folder) in folders.iter().enumerate() {
                let hidden = folder
                    .path
                    .match_indices('/')
                    .any(|(end, _)| self.is_collapsed(&name, &folder.path[..end]));
                if hidden {
                    continue;
                }
                let children = folders
                    .get(index + 1)
                    .is_some_and(|next| next.path.starts_with(&format!("{}/", folder.path)));
                section = section.child(self.folder_row(&name, folder, children, cx));
                if self.naming_here(&name, Some(&folder.path)) {
                    section = section.children(self.naming_row(folder.depth + 2));
                }
            }
            if !switch {
                let selected_todos = self.place.as_ref() == Some(&todos_place);
                section = section.child(
                    sidebar_row(
                        SidebarRow {
                            id: format!("todos-{name}").into(),
                            icon: IconName::ListTodo,
                            label: "Todos".into(),
                            count: Some(workspace.open),
                            selected: selected_todos,
                            depth: 0,
                            expander: None,
                            mute: workspace.mute.label.clone().map(Into::into),
                        },
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.go(todos_place.clone(), window, cx)
                    })),
                );
            }
            sections = sections.child(section);
        }
        let body = if switch && self.is_todo_place() {
            self.todo_workspaces(cx)
        } else {
            sections
        };
        let body = v_flex()
            .when(switch, |body| body.child(self.mode_switch(cx)))
            .child(body);
        let layout = self.layout;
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
                    .child(body),
            )
            .when(creating_workspace, |sidebar| {
                sidebar.children(self.naming_row(0))
            })
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .gap_1()
                    .border_t_1()
                    .border_color(theme.sidebar_border)
                    .child(
                        icon_button("new-workspace", IconName::Plus, "New workspace", cx).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.start_naming(Naming::NewWorkspace, window, cx)
                            }),
                        ),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("settings")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(IconName::Settings))
                            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                                let (sidebar_entity, switch_entity) =
                                    (entity.clone(), entity.clone());
                                menu.label("Todos")
                                    .item(
                                        PopupMenuItem::new("In the sidebar, per workspace")
                                            .checked(layout == Layout::Sidebar)
                                            .on_click(move |_, _, cx| {
                                                sidebar_entity
                                                    .update(cx, |this, cx| {
                                                        this.set_layout(Layout::Sidebar, cx)
                                                    })
                                                    .ok();
                                            }),
                                    )
                                    .item(
                                        PopupMenuItem::new("Notes / Todos switch at the top")
                                            .checked(layout == Layout::Switch)
                                            .on_click(move |_, _, cx| {
                                                switch_entity
                                                    .update(cx, |this, cx| {
                                                        this.set_layout(Layout::Switch, cx)
                                                    })
                                                    .ok();
                                            }),
                                    )
                            }),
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
                                submenu = submenu.item(PopupMenuItem::new(label).on_click(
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
                                ));
                            }
                            submenu
                        });
                        let (entity, workspace, id) =
                            (menu_entity.clone(), menu_workspace.clone(), menu_id.clone());
                        menu.separator()
                            .item(PopupMenuItem::new("Delete note").on_click(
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
                            ))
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
        insert_menu(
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
                ),
            &open.editor,
        )
        .into_any_element()
    }
}

impl Render for MemoApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (background, foreground, danger) = (theme.background, theme.foreground, theme.danger);
        let todos = self.is_todo_place() && self.results.is_none();
        let mut body = h_flex().flex_1().min_h_0().w_full().child(self.sidebar(cx));
        body = if todos {
            body.child(self.todo_list_panel(cx))
                .children(self.todo_detail_panel(cx))
        } else {
            body.child(self.note_list(cx)).child(self.editor(cx))
        };
        let mut root = v_flex()
            .size_full()
            .bg(background)
            .text_color(foreground)
            .child(body);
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
