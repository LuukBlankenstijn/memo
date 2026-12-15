use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::date_picker::{DatePicker, DatePickerState};
use gpui_kit::component::dialog::{Confirm, DialogAction, DialogClose, DialogFooter};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::time_field::{TimeField, TimeFieldState, TimePrecision};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use jiff::civil;
use memo_core::views::{MuteView, ScheduleView};
use memo_core::{Day, Request};

use crate::app::MemoApp;

const DAYS: [(Day, &str); 7] = [
    (Day::Mon, "Mon"),
    (Day::Tue, "Tue"),
    (Day::Wed, "Wed"),
    (Day::Thu, "Thu"),
    (Day::Fri, "Fri"),
    (Day::Sat, "Sat"),
    (Day::Sun, "Sun"),
];
const WORK_DAYS: [bool; 7] = [true, true, true, true, true, false, false];
const DAY_START: civil::Time = civil::Time::constant(8, 0, 0, 0);
const DAY_END: civil::Time = civil::Time::constant(18, 0, 0, 0);

impl MemoApp {
    pub fn mute_request(
        &mut self,
        request: Request,
        cx: &mut Context<Self>,
    ) -> Result<(), SharedString> {
        let result = self
            .store
            .handle(request)
            .map(drop)
            .map_err(|error| error.to_string().into());
        self.reload();
        cx.notify();
        result
    }
}

fn apply(entity: &WeakEntity<MemoApp>, request: Request, cx: &mut App) {
    entity
        .update(cx, |this, cx| {
            if let Err(error) = this.mute_request(request, cx) {
                this.error = Some(error);
            }
        })
        .ok();
}

pub fn mute_menu(
    mut menu: PopupMenu,
    workspace: &str,
    mute: &MuteView,
    entity: &WeakEntity<MemoApp>,
) -> PopupMenu {
    if let Some(label) = &mute.label {
        menu = menu.label(label.clone());
    }
    for option in &mute.options {
        let (entity, request) = (
            entity.clone(),
            Request::Mute {
                workspace: workspace.to_string(),
                until: option.until.clone(),
            },
        );
        menu = menu.item(
            PopupMenuItem::new(option.label.clone())
                .on_click(move |_, _, cx| apply(&entity, request.clone(), cx)),
        );
    }
    let (custom_entity, custom_workspace) = (entity.clone(), workspace.to_string());
    menu = menu.item(
        PopupMenuItem::new("Custom…").on_click(move |_, window, cx| {
            open_custom(custom_entity.clone(), custom_workspace.clone(), window, cx)
        }),
    );
    if mute.muted {
        let (entity, request) = (
            entity.clone(),
            Request::Unmute {
                workspace: workspace.to_string(),
            },
        );
        menu = menu.separator().item(
            PopupMenuItem::new("Unmute")
                .icon(Icon::new(IconName::Bell))
                .on_click(move |_, _, cx| apply(&entity, request.clone(), cx)),
        );
    }
    menu = menu.separator();
    if let Some(schedule) = &mute.schedule {
        menu = menu.label(format!("Active {}", schedule.label));
    }
    let (hours_entity, hours_workspace, schedule) =
        (entity.clone(), workspace.to_string(), mute.schedule.clone());
    menu.item(
        PopupMenuItem::new("Active hours…")
            .icon(Icon::new(IconName::Clock))
            .on_click(move |_, window, cx| {
                open_active_hours(
                    hours_entity.clone(),
                    hours_workspace.clone(),
                    schedule.clone(),
                    window,
                    cx,
                )
            }),
    )
}

fn hint(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

fn error_line(error: &Option<SharedString>, cx: &App) -> Option<Div> {
    error
        .clone()
        .map(|error| div().text_xs().text_color(cx.theme().danger).child(error))
}

struct CustomMute {
    duration: Entity<InputState>,
    until: Entity<DatePickerState>,
    error: Option<SharedString>,
    _changes: Subscription,
}

impl CustomMute {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let duration = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. 30m, 3h, 2d, 1w"));
        let until = cx.new(|cx| {
            DatePickerState::new(window, cx)
                .time_precision(TimePrecision::Minute)
                .default_time(civil::Time::midnight())
        });
        let changes = cx.subscribe_in(
            &duration,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.error = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    window.dispatch_action(Box::new(Confirm { secondary: false }), cx)
                }
                _ => {}
            },
        );
        duration.read(cx).focus_handle(cx).focus(window, cx);
        Self {
            duration,
            until,
            error: None,
            _changes: changes,
        }
    }

    fn until(&self, cx: &App) -> Option<String> {
        let duration = self.duration.read(cx).value().trim().to_string();
        if !duration.is_empty() {
            return Some(duration);
        }
        self.until
            .read(cx)
            .date_time()
            .start()
            .map(|at| at.strftime("%Y-%m-%dT%H:%M").to_string())
    }
}

impl Render for CustomMute {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_3()
            .child(
                v_flex()
                    .gap_1p5()
                    .child(hint("For", cx))
                    .child(Input::new(&self.duration)),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(hint("Or until", cx))
                    .child(DatePicker::new(&self.until).placeholder("Pick a date and time")),
            )
            .children(error_line(&self.error, cx))
    }
}

fn open_custom(entity: WeakEntity<MemoApp>, workspace: String, window: &mut Window, cx: &mut App) {
    let dialog = cx.new(|cx| CustomMute::new(window, cx));
    window.open_dialog(cx, move |modal, _, _| {
        let (dialog, entity, workspace) = (dialog.clone(), entity.clone(), workspace.clone());
        modal
            .title(format!("Mute {workspace}"))
            .w(px(420.))
            .child(dialog.clone())
            .footer(
                DialogFooter::new()
                    .child(DialogClose::new().trigger(|button| button.ghost().label("Cancel")))
                    .child(
                        DialogAction::new()
                            .child(Button::new("mute-custom").primary().label("Mute")),
                    ),
            )
            .on_ok(move |_, _, cx| {
                let Some(until) = dialog.read(cx).until(cx) else {
                    return false;
                };
                let request = Request::Mute {
                    workspace: workspace.clone(),
                    until,
                };
                match entity.update(cx, |this, cx| this.mute_request(request, cx)) {
                    Ok(Err(error)) => {
                        dialog.update(cx, |dialog, cx| {
                            dialog.error = Some(error);
                            cx.notify();
                        });
                        false
                    }
                    _ => true,
                }
            })
    });
}

struct ActiveHours {
    current: Option<SharedString>,
    days: [bool; 7],
    all_day: bool,
    start: Entity<TimeFieldState>,
    end: Entity<TimeFieldState>,
    error: Option<SharedString>,
}

impl ActiveHours {
    fn new(schedule: Option<&ScheduleView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let days = schedule.map_or(WORK_DAYS, |schedule| {
            DAYS.map(|(day, _)| schedule.days.contains(&day))
        });
        let hours = schedule
            .and_then(|schedule| schedule.hours.as_deref())
            .and_then(|hours| hours.split_once('-'))
            .and_then(|(start, end)| Some((start.parse().ok()?, end.parse().ok()?)));
        let (start, end) = hours.unwrap_or((DAY_START, DAY_END));
        let field = |time: civil::Time, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut field = TimeFieldState::new(window, cx);
                field.set_time(time, window, cx);
                field
            })
        };
        Self {
            current: schedule.map(|schedule| schedule.label.clone().into()),
            days,
            all_day: schedule.is_some() && hours.is_none(),
            start: field(start, window, cx),
            end: field(end, window, cx),
            error: None,
        }
    }

    fn request(&self, workspace: String, cx: &App) -> Result<Request, SharedString> {
        if !self.days.contains(&true) {
            return Err("Pick at least one day.".into());
        }
        let days = (!self.days.iter().all(|on| *on)).then(|| {
            DAYS.iter()
                .zip(self.days)
                .filter(|(_, on)| *on)
                .map(|((day, _), _)| *day)
                .collect()
        });
        let hours = if self.all_day {
            None
        } else {
            let (start, end) = (self.start.read(cx).time(), self.end.read(cx).time());
            if start == end {
                return Err("Start and end must differ.".into());
            }
            Some(format!(
                "{}-{}",
                start.strftime("%H:%M"),
                end.strftime("%H:%M")
            ))
        };
        Ok(Request::SetMuteSchedule {
            workspace,
            days,
            hours,
        })
    }
}

impl Render for ActiveHours {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut days = h_flex().gap_1();
        for (index, (_, name)) in DAYS.iter().enumerate() {
            let on = self.days[index];
            let button = Button::new(SharedString::from(format!("mute-day-{name}")))
                .small()
                .label(*name)
                .toggled(on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.days[index] = !this.days[index];
                    this.error = None;
                    cx.notify();
                }));
            days = days.child(if on {
                button.primary()
            } else {
                button.outline()
            });
        }
        v_flex()
            .gap_3()
            .children(self.current.clone().map(|current| hint(current, cx)))
            .child(days)
            .child(
                Switch::new("mute-all-day")
                    .label("All day")
                    .checked(self.all_day)
                    .on_change(cx.listener(|this, value: &bool, _, cx| {
                        this.all_day = *value;
                        this.error = None;
                        cx.notify();
                    })),
            )
            .when(!self.all_day, |body| {
                body.child(
                    h_flex()
                        .gap_2()
                        .child(TimeField::new(&self.start))
                        .child("–")
                        .child(TimeField::new(&self.end)),
                )
            })
            .child(hint(
                "Muted outside these hours. Hours past midnight belong to the day they start on.",
                cx,
            ))
            .children(error_line(&self.error, cx))
    }
}

fn open_active_hours(
    entity: WeakEntity<MemoApp>,
    workspace: String,
    schedule: Option<ScheduleView>,
    window: &mut Window,
    cx: &mut App,
) {
    let removable = schedule.is_some();
    let dialog = cx.new(|cx| ActiveHours::new(schedule.as_ref(), window, cx));
    window.open_dialog(cx, move |modal, _, _| {
        let (dialog, entity, workspace) = (dialog.clone(), entity.clone(), workspace.clone());
        let (remove_entity, remove_workspace) = (entity.clone(), workspace.clone());
        modal
            .title(format!("Active hours of {workspace}"))
            .w(px(440.))
            .child(dialog.clone())
            .footer(
                DialogFooter::new()
                    .when(removable, |footer| {
                        footer.child(
                            Button::new("mute-schedule-remove")
                                .ghost()
                                .label("Remove")
                                .on_click(move |_, window, cx| {
                                    apply(
                                        &remove_entity,
                                        Request::SetMuteSchedule {
                                            workspace: remove_workspace.clone(),
                                            days: None,
                                            hours: None,
                                        },
                                        cx,
                                    );
                                    window.close_dialog(cx);
                                }),
                        )
                    })
                    .child(DialogClose::new().trigger(|button| button.ghost().label("Cancel")))
                    .child(
                        DialogAction::new()
                            .child(Button::new("mute-schedule-save").primary().label("Save")),
                    ),
            )
            .on_ok(move |_, _, cx| {
                let request = match dialog.read(cx).request(workspace.clone(), cx) {
                    Ok(request) => request,
                    Err(error) => {
                        dialog.update(cx, |dialog, cx| {
                            dialog.error = Some(error);
                            cx.notify();
                        });
                        return false;
                    }
                };
                match entity.update(cx, |this, cx| this.mute_request(request, cx)) {
                    Ok(Err(error)) => {
                        dialog.update(cx, |dialog, cx| {
                            dialog.error = Some(error);
                            cx.notify();
                        });
                        false
                    }
                    _ => true,
                }
            })
    });
}
