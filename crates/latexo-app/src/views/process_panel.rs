//! The selected process, at the bottom of the Processes view: what it is, what can be done to it
//! and its last minute in two lanes. Also the dialog that asks before ending it.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::button::Button;
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::process::{Row, tree};
use latexo_core::units::{nice_bytes, nice_ceiling};
use latexo_sensors::control::{self, CAN_PAUSE, ControlError, Details, KNOWS_FROZEN, Priority};
use rust_i18n::t;
use telaio_ui::components::{
    DangerButton, MenuEntries, MenuItem, ModalPlacement, OpenOnClickExt as _, SecondaryButton,
    framed_dialog, labelled_checkbox, modal_body, modal_footer, modal_header,
};

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::locale::plural;
use crate::theme::metrics::{
    CONTROL_HEIGHT, PROCESS_INFO_WIDTH, PROCESS_PANEL_HEIGHT, RADIUS_XS, ROW_PADDING, TEXT_CHIP,
    TEXT_ROW, TEXT_SM,
};
use crate::theme::{LatexoColors, Palette, PaletteExt};

use super::chart::{Plot, points_for};
use super::processes::Selected;
use super::root::AppView;
use super::widgets::palette_mono;

/// The width of the dialog that ends a process.
const END_WIDTH: f32 = 448.0;
/// How often the programs that do not answer are asked for.
const FROZEN_EVERY: Duration = Duration::from_secs(10);

/// What can be done to a row, for its menu.
pub(super) fn row_menu(row: &Row, view: &WeakEntity<AppView>) -> MenuEntries {
    let (end, pause, folder) = (view.clone(), view.clone(), view.clone());
    let paused = row.paused;
    let mut menu = MenuEntries::new().handler(t!("processes.end"), move |window, cx| {
        let _ = end.update(cx, |view, cx| view.confirm_end(window, cx));
    });
    if CAN_PAUSE {
        let label = match paused {
            true => t!("processes.resume"),
            false => t!("processes.pause"),
        };
        menu = menu.handler(label, move |window, cx| {
            let _ = pause.update(cx, |view, cx| view.pause_selected(!paused, window, cx));
        });
    }
    menu.separator()
        .handler(t!("processes.open_folder"), move |_, cx| {
            let _ = folder.update(cx, |view, cx| view.open_folder(cx));
        })
}

impl AppView {
    /// Chooses a row and reads what the table does not know about it.
    pub(super) fn select(&mut self, row: &Row, cx: &mut Context<Self>) {
        let selected = Selected {
            pid: row.pid,
            app: row.app,
        };
        cx.notify();
        if self.selected == Some(selected) {
            return;
        }
        self.selected = Some(selected);
        self.read_details(cx);
    }

    fn read_details(&mut self, cx: &mut Context<Self>) {
        let Some(Selected { pid, .. }) = self.selected else {
            return;
        };
        self.details = None;
        let read = cx.background_spawn(async move { control::details(pid) });
        cx.spawn(async move |view, cx| {
            let details = read.await;
            let _ = view.update(cx, |view, cx| {
                if view.selected.is_some_and(|selected| selected.pid == pid) {
                    view.details = details;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The selected row as it is now, also while a search or a closed row hides it.
    fn selected_row(&self) -> Option<Row> {
        self.row_of(self.selected?)
    }

    /// The row of a process or an application, shown or not.
    pub(super) fn row_of(&self, selected: Selected) -> Option<Row> {
        if let Some(row) = self.table.rows.iter().find(|row| selected.is(row)) {
            return Some(row.clone());
        }
        let sample = self.monitor.latest.as_ref()?;
        let query = latexo_core::process::ProcessQuery {
            view: match selected.app {
                true => latexo_core::process::ProcessView::Apps,
                false => latexo_core::process::ProcessView::List,
            },
            ..Default::default()
        };
        let rows = query.rows(&sample.processes, self.logical_cores());
        rows.into_iter().find(|row| selected.is(row))
    }

    pub(super) fn process_panel(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let row = self.selected_row()?;
        let details = self.details.clone().unwrap_or_default();
        let since = crate::state::monitor::unix_now() - row.started as f64;
        let user = row.user.clone().unwrap_or_default();
        let about = match row.members.len() {
            _ if row.unread() => t!("processes.about_unread", pid = row.pid),
            1 => t!(
                "processes.about",
                pid = row.pid,
                user = user,
                time = format::duration(since.max(0.0))
            ),
            count => t!(
                "processes.about_app",
                count = format::integer(count),
                user = user,
                time = format::duration(since.max(0.0))
            ),
        }
        .into_owned();
        let paused = row.paused;
        let buttons = h_flex()
            .gap(px(8.0))
            .child(
                DangerButton::new("process-end", t!("processes.end_confirm"))
                    .on_click(cx.listener(|view, _, window, cx| view.confirm_end(window, cx))),
            )
            .when(CAN_PAUSE, |buttons| {
                let label = match paused {
                    true => t!("processes.resume"),
                    false => t!("processes.pause"),
                };
                buttons.child(SecondaryButton::new("process-pause", label).on_click(
                    cx.listener(move |view, _, window, cx| {
                        view.pause_selected(!paused, window, cx)
                    }),
                ))
            })
            .child(self.priority_button(&row, &details, cx));
        let info = v_flex()
            .w(px(PROCESS_INFO_WIDTH))
            .h_full()
            .flex_none()
            .px(px(ROW_PADDING))
            .py(px(12.0))
            .border_r_1()
            .border_color(palette.border)
            .child(
                div()
                    .text_size(px(15.0))
                    .line_height(px(20.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(row.name.clone()),
            )
            .child(
                div()
                    .mt(px(2.0))
                    .text_size(px(TEXT_SM))
                    .text_color(palette.fg_muted)
                    .truncate()
                    .child(about),
            )
            .child(
                div()
                    .mt(px(6.0))
                    .font_family(palette_mono())
                    .text_size(px(TEXT_CHIP))
                    .text_color(palette.fg_muted)
                    .truncate()
                    .child(details.command.unwrap_or_default()),
            )
            .child(div().flex_1())
            .child(buttons);
        Some(
            h_flex()
                .flex_none()
                .h(px(PROCESS_PANEL_HEIGHT))
                .border_t_1()
                .border_color(palette.border_strong)
                .child(info)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(self.process_lane(Lane::Cpu, &row, palette))
                        .child(self.process_lane(Lane::Memory, &row, palette)),
                ),
        )
    }

    /// The last minute of the selected process, as the lanes of the charts.
    fn process_lane(&self, lane: Lane, row: &Row, palette: &Palette) -> impl IntoElement + use<> {
        let style = self.settings.chart_style;
        // As many points as the readings of a minute: there are no more to draw.
        let points = points_for(style, 240.0);
        let highest = |value: fn(latexo_core::tracks::Point) -> f32| {
            let times = self.monitor.tracks.times().len();
            (0..times)
                .filter_map(|index| self.monitor.tracks.at(&row.members, index).map(value))
                .fold(0.0, f32::max)
        };
        let cpu = lane == Lane::Cpu;
        let or_missing = |value: String| match row.unread() {
            true => t!("common.dash").into_owned(),
            false => value,
        };
        let (first, label, value) = if cpu {
            let top = nice_ceiling(f64::from(highest(|point| point.cpu)) * 1.2, 5.0) as f32;
            (
                self.track(&row.members, points, |point| point.cpu / top),
                t!("lane.cpu"),
                or_missing(format::percent_value(f64::from(row.cpu), 1)),
            )
        } else {
            let top = nice_bytes(f64::from(highest(|point| point.memory)) * 1.2, 1024.0) as f32;
            (
                self.track(&row.members, points, |point| point.memory / top),
                t!("lane.memory"),
                or_missing(format::bytes(row.memory)),
            )
        };
        let plot = Plot {
            first: if row.unread() { Vec::new() } else { first },
            second: Vec::new(),
            mirrored: false,
            color: palette.lane(lane),
            rule: palette.border,
            style,
            threshold: None,
        };
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .when(cpu, |lane| lane.border_b_1().border_color(palette.border))
            .child(plot)
            .child(
                div()
                    .absolute()
                    .left(px(10.0))
                    .top(px(7.0))
                    .text_size(px(TEXT_SM))
                    .text_color(palette.fg_muted)
                    .child(label.into_owned()),
            )
            .child(
                div()
                    .absolute()
                    .right(px(12.0))
                    .top(px(6.0))
                    .px(px(6.0))
                    .rounded(px(RADIUS_XS))
                    .bg(palette.bg)
                    .font_family(palette_mono())
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(TEXT_ROW))
                    .child(value),
            )
    }

    fn priority_button(
        &self,
        row: &Row,
        details: &Details,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let weak = cx.weak_entity();
        let current = details.priority;
        let name = row.name.clone();
        let always = self.settings.priorities.get(&name).copied();
        Button::new("process-priority")
            .label(t!("processes.priority").into_owned())
            .outline()
            .h(px(CONTROL_HEIGHT))
            .dropdown_caret(true)
            .open_on_click()
            .dropdown_menu(move |menu, window, cx| {
                let entries =
                    Priority::ALL
                        .into_iter()
                        .fold(MenuEntries::new(), |entries, priority| {
                            let label = match priority {
                                Priority::High => t!("processes.priority_high"),
                                Priority::Normal => t!("processes.priority_normal"),
                                Priority::Low => t!("processes.priority_low"),
                            };
                            let weak = weak.clone();
                            entries.item(
                                MenuItem::handler(label, move |window, cx| {
                                    let _ = weak.update(cx, |view, cx| {
                                        view.prioritize_selected(priority, window, cx)
                                    });
                                })
                                .checked(current == Some(priority)),
                            )
                        });
                let (weak, name) = (weak.clone(), name.clone());
                entries
                    .separator()
                    .item(
                        MenuItem::handler(t!("processes.priority_always"), move |window, cx| {
                            let _ = weak.update(cx, |view, cx| {
                                let wanted = match always {
                                    Some(_) => None,
                                    None => Some(current.unwrap_or(Priority::Normal)),
                                };
                                view.keep_priority(name.clone(), wanted, window, cx);
                            });
                        })
                        .checked(always.is_some()),
                    )
                    .render(menu, window, cx)
            })
    }

    /// Remembers the priority a program gets every time it opens, or forgets it.
    fn keep_priority(
        &mut self,
        name: String,
        priority: Option<Priority>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change(window, cx, |settings| {
            match priority {
                Some(priority) => settings.priorities.insert(name, priority),
                None => settings.priorities.remove(&name),
            };
        });
    }

    fn prioritize_selected(
        &mut self,
        priority: Priority,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.selected_row() else {
            return;
        };
        if self.settings.priorities.contains_key(&row.name) {
            self.keep_priority(row.name.clone(), Some(priority), window, cx);
        }
        let denied = t!("processes.priority_denied");
        self.control(
            move || control::set_priority(&row.members, priority),
            denied.into_owned(),
            window,
            cx,
        );
    }

    /// Gives their priority to the programs that open with one of the settings.
    pub(super) fn apply_priorities(&mut self, cx: &mut Context<Self>) {
        let opened = self.monitor.opened_with(&self.settings.priorities);
        if !opened.is_empty() {
            cx.background_spawn(async move {
                for (pid, priority) in opened {
                    // It is in the log if the system says no.
                    let _ = control::set_priority(&[pid], priority);
                }
            })
            .detach();
        }
    }

    /// Asks which programs do not answer, now and then while the table shows.
    pub(super) fn check_frozen(&mut self, cx: &mut Context<Self>) {
        let recent = |at: Instant| at.elapsed() < FROZEN_EVERY;
        if !KNOWS_FROZEN || self.frozen_read.is_some_and(recent) {
            return;
        }
        self.frozen_read = Some(Instant::now());
        let read = cx.background_spawn(async { control::frozen() });
        cx.spawn(async move |view, cx| {
            let frozen = read.await;
            let _ = view.update(cx, |view, cx| {
                view.frozen = frozen;
                cx.notify();
            });
        })
        .detach();
    }

    fn pause_selected(&mut self, paused: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.selected_row() else {
            return;
        };
        let denied = t!("processes.pause_denied");
        self.control(
            move || control::pause(&row.members, paused),
            denied.into_owned(),
            window,
            cx,
        );
    }

    fn open_folder(&self, cx: &mut Context<Self>) {
        let Some(Selected { pid, .. }) = self.selected else {
            return;
        };
        let read = cx.background_spawn(async move { control::details(pid)?.executable });
        cx.spawn(async move |_, cx| {
            let executable: Option<PathBuf> = read.await;
            if let Some(path) = executable {
                cx.update(|cx| cx.reveal_path(&path));
            }
        })
        .detach();
    }

    /// Does something to processes off the interface's thread, reads them again and says what
    /// went wrong.
    fn control(
        &mut self,
        act: impl FnOnce() -> Result<(), ControlError> + Send + 'static,
        denied: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let done = cx.background_spawn(async move { act() });
        cx.spawn_in(window, async move |view, cx| {
            let result = done.await;
            let _ = view.update_in(cx, |view, window, cx| {
                let text = match result {
                    Ok(()) => None,
                    Err(ControlError::NotFound) => Some(t!("processes.end_gone").into_owned()),
                    Err(ControlError::Denied) => Some(denied),
                };
                if let Some(text) = text {
                    window.push_notification(Notification::error(text), cx);
                }
                view.read_details(cx);
            });
        })
        .detach();
    }

    /// Asks before ending the selected process.
    pub(crate) fn confirm_end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.selected_row() {
            self.ask_end(row, window, cx);
        }
    }

    /// Asks before ending a process: what is lost, and whether the ones that hang from it end
    /// too. Enter ends it, Escape closes.
    pub(super) fn ask_end(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sample) = self.monitor.latest.clone() else {
            return;
        };
        let pids = match row.app {
            true => row.members.clone(),
            false => tree(&sample.processes, row.pid),
        };
        let others = pids.len() - 1;
        let all = Rc::new(Cell::new(true));
        let weak = cx.weak_entity();
        let end = {
            let all = all.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let pids = match all.get() {
                    true => pids.clone(),
                    false => pids[..1].to_vec(),
                };
                let _ = weak.update(cx, |view, cx| {
                    let denied = t!("processes.end_denied").into_owned();
                    view.control(move || control::end(&pids), denied, window, cx);
                    view.focus_window(window, cx);
                });
            })
        };
        let title: SharedString = t!("processes.end_title", name = row.name)
            .into_owned()
            .into();
        window.open_dialog(cx, move |dialog, window, _| {
            let on_ok = end.clone();
            let dialog = dialog.overlay_closable(false).on_ok(move |_, window, cx| {
                on_ok(window, cx);
                true
            });
            let (end, all, title) = (end.clone(), all.clone(), title.clone());
            framed_dialog(
                dialog,
                END_WIDTH,
                None,
                ModalPlacement::DEFAULT,
                window,
                move |_, cx| {
                    let palette = cx.palette();
                    let toggle = all.clone();
                    let end = end.clone();
                    let body = modal_body()
                        .child(t!("processes.end_text").into_owned())
                        .when(others > 0, |body| {
                            body.child(
                                labelled_checkbox(
                                    "end-others",
                                    all.get(),
                                    plural("processes.end_others", others),
                                    &palette,
                                )
                                .on_change(move |on, window, _| {
                                    toggle.set(*on);
                                    window.refresh();
                                }),
                            )
                        });
                    v_flex()
                        .child(modal_header(title.clone(), cx))
                        .child(body)
                        .child(
                            modal_footer(cx)
                                .child(
                                    SecondaryButton::new("end-cancel", t!("processes.cancel"))
                                        .on_click(|_, window, cx| window.close_dialog(cx)),
                                )
                                .child(
                                    DangerButton::new("end-confirm", t!("processes.end_confirm"))
                                        .on_click(move |_, window, cx| {
                                            end(window, cx);
                                            window.close_dialog(cx);
                                        }),
                                ),
                        )
                        .into_any_element()
                },
            )
        });
    }
}
