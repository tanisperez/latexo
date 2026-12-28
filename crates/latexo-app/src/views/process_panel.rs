//! The selected process, at the bottom of the Processes view: what can be done to it, and its parts:
//! here the summary, with its last minute, and the others in [`super::panel_tables`]. Also the
//! dialog that asks before ending it.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::process::{ProcessView, Row, tree};
use latexo_core::tracks::Point;
use latexo_core::units::{nice_bytes, nice_ceiling};
use latexo_sensors::KNOWS_TRAFFIC;
use latexo_sensors::control::{self, CAN_PAUSE, ControlError, KNOWS_FROZEN, Priority};
use rust_i18n::t;
use telaio_ui::components::{
    CloseButton, DangerButton, MenuEntries, MenuItem, ModalPlacement, OpenOnClickExt as _,
    SecondaryButton, Splitter, SplitterDrag, UnderlineTabItem, UnderlineTabs, edit_menu_area,
    framed_dialog, labelled_checkbox, modal_body, modal_footer, modal_header, no_input_menu,
};

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::locale::plural;
use crate::state::settings::save_settings;
use crate::theme::metrics::{
    CONTROL_HEIGHT, FACT_NAME_WIDTH, PANEL_HEADER_HEIGHT, PANEL_HEIGHT, PANEL_MAX_SHARE,
    PANEL_MIN_HEIGHT, PANEL_SEARCH_HEIGHT, PANEL_SEARCH_WIDTH, PANEL_TABS_HEIGHT, RADIUS_SM,
    RADIUS_XS, ROW_PADDING, TEXT_ROW, TEXT_SM,
};
use crate::theme::{LatexoColors, Palette, PaletteExt};

use super::chart::{Plot, points_for};
use super::icons::process_icon;
use super::lanes::lane_label;
use super::panel_state::{Known, PanelTab};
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

/// Where a fact of the summary leads.
#[derive(Clone, Copy)]
enum Place {
    /// The process, in the list.
    Process(u32),
    /// The process with the ones it opened, in the tree.
    Tree(u32),
}

/// A line of the summary.
struct Fact {
    name: String,
    value: String,
    leads: Option<Place>,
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
        self.panel.clear();
        self.reread_panel(cx);
    }

    /// Closes the panel.
    pub(super) fn deselect(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        self.panel.clear();
        cx.notify();
    }

    /// The selected row as it is now, also while a search or a closed row hides it.
    pub(super) fn selected_row(&self) -> Option<Row> {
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
        let content = match self.panel.tab {
            PanelTab::Summary => self.panel_summary(&row, palette, cx).into_any_element(),
            tab => self.panel_table(tab, &row, palette, cx),
        };
        Some(
            v_flex()
                .relative()
                .flex_none()
                .w_full()
                .h(px(self.settings.process_panel_height))
                .min_h(px(PANEL_MIN_HEIGHT))
                .max_h(relative(PANEL_MAX_SHARE))
                .border_t_1()
                .border_color(palette.border_strong)
                .child(self.panel_header(&row, palette, cx))
                .child(self.panel_tabs(palette, cx))
                .child(div().flex_1().min_h_0().w_full().child(content))
                .child(self.panel_splitter(cx)),
        )
    }

    /// The line over the panel, that changes its height. A double click restores it.
    fn panel_splitter(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Splitter::new("process-panel-edge", Axis::Vertical)
            .dragging(self.panel.resizing)
            .on_press(cx.listener(|view, event: &MouseDownEvent, _, cx| {
                view.panel.resizing = event.click_count < 2;
                if event.click_count == 2 {
                    view.settings.process_panel_height = PANEL_HEIGHT;
                    save_settings(&view.settings);
                }
                cx.notify();
            }))
            .on_drag(cx.listener(|view, drag: &SplitterDrag, _, cx| {
                // From the top of the panel, which moves with the line.
                let height = f32::from(drag.length - drag.offset).max(PANEL_MIN_HEIGHT);
                view.settings.process_panel_height = height;
                cx.notify();
            }))
            .on_release(cx.listener(|view, _: &SplitterDrag, _, cx| {
                view.panel.resizing = false;
                save_settings(&view.settings);
                cx.notify();
            }))
    }

    /// What it is and what can be done to it.
    fn panel_header(
        &self,
        row: &Row,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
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
        h_flex()
            .flex_none()
            .h(px(PANEL_HEADER_HEIGHT))
            .pl(px(ROW_PADDING))
            .pr(px(10.0))
            .gap(px(8.0))
            .items_center()
            .child(process_icon(self.icons.of(row.pid), palette))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(row.name.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(px(4.0))
                    .truncate()
                    .text_size(px(TEXT_SM))
                    .text_color(palette.fg_muted)
                    .child(about),
            )
            .when(CAN_PAUSE, |header| {
                let label = match paused {
                    true => t!("processes.resume"),
                    false => t!("processes.pause"),
                };
                header.child(SecondaryButton::new("process-pause", label).on_click(
                    cx.listener(move |view, _, window, cx| {
                        view.pause_selected(!paused, window, cx)
                    }),
                ))
            })
            .child(self.priority_button(row, cx))
            .child(
                DangerButton::new("process-end", t!("processes.end_confirm"))
                    .on_click(cx.listener(|view, _, window, cx| view.confirm_end(window, cx))),
            )
            .child(
                CloseButton::new("process-panel-close")
                    .on_click(cx.listener(|view, _, _, cx| view.deselect(cx))),
            )
    }

    /// The parts of the panel, with how much each one holds, and their search box.
    fn panel_tabs(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shown = self.panel.tab;
        let count = |tab: PanelTab| match tab {
            PanelTab::Files => self.panel.files.get().map(|files| files.len()),
            // None of another user's process may only mean that nobody told.
            PanelTab::Connections => self
                .panel
                .connections
                .get()
                .map(|connections| connections.len())
                .filter(|count| *count > 0 || !matches!(self.panel.files, Known::Private)),
            PanelTab::Threads => self.panel.threads.get().map(|threads| threads.list().len()),
            PanelTab::Summary | PanelTab::Environment => None,
        };
        let tabs = PanelTab::all().fold(
            UnderlineTabs::new("process-panel-tabs").height(PANEL_TABS_HEIGHT - 1.0),
            |tabs, tab| {
                let weak = cx.weak_entity();
                let item = UnderlineTabItem::new(tab.label())
                    .selected(tab == shown)
                    .on_click(move |window, cx| {
                        let _ = weak.update(cx, |view, cx| view.show_tab(tab, window, cx));
                    });
                tabs.item(match count(tab) {
                    Some(count) => item.count(format::integer(count)),
                    None => item,
                })
            },
        );
        let search = &self.panel.search;
        let hovered = palette.border_hover;
        let tabs = match shown {
            PanelTab::Summary => tabs,
            _ => tabs.suffix(
                h_flex()
                    .id("process-panel-search")
                    .w(px(PANEL_SEARCH_WIDTH))
                    .h(px(PANEL_SEARCH_HEIGHT))
                    .px(px(8.0))
                    .gap(px(7.0))
                    .items_center()
                    .rounded(px(RADIUS_SM))
                    .bg(palette.raised)
                    .border_1()
                    .border_color(palette.border_strong)
                    .hover(move |style| style.border_color(hovered))
                    .child(
                        Icon::new(IconName::Search)
                            .with_size(px(13.0))
                            .text_color(palette.fg_muted),
                    )
                    .child(
                        edit_menu_area(search).flex_1().min_w_0().child(
                            Input::new(search)
                                .appearance(false)
                                .px_0()
                                .cleanable(true)
                                .context_menu(no_input_menu()),
                        ),
                    ),
            ),
        };
        div()
            .relative()
            .flex_none()
            .h(px(PANEL_TABS_HEIGHT))
            .px(px(ROW_PADDING))
            // The line of the tabs, from side to side.
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(1.0))
                    .bg(palette.border),
            )
            .child(tabs)
    }

    /// What it is, at the left, and its last minute, at the right.
    fn panel_summary(
        &self,
        row: &Row,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let facts = self.process_facts(row).into_iter().enumerate();
        let facts = facts.map(|(index, fact)| {
            let value = div()
                .id(("panel-fact", index))
                .min_w_0()
                .truncate()
                .text_size(px(TEXT_SM));
            let value = match fact.leads {
                Some(place) => value
                    .cursor_pointer()
                    .text_color(palette.accent_text)
                    .hover(|style| style.underline())
                    .on_click(cx.listener(move |view, _, window, cx| match place {
                        Place::Process(pid) => view.show_process(pid, window, cx),
                        Place::Tree(pid) => view.reveal_process(pid, ProcessView::Tree, window, cx),
                    })),
                None => {
                    // Paths and commands seldom fit.
                    let whole = SharedString::from(fact.value.clone());
                    value
                        .font_family(palette_mono())
                        .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
                }
            };
            h_flex()
                .flex_none()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_none()
                        .w(px(FACT_NAME_WIDTH))
                        .text_size(px(TEXT_ROW))
                        .text_color(palette.fg_muted)
                        .child(fact.name),
                )
                .child(value.child(fact.value))
        });
        // Without the network, two and two; with it, the processor is as wide as two of the others.
        let rows: [&[(Lane, f32)]; 2] = match KNOWS_TRAFFIC {
            true => [
                &[(Lane::Cpu, 2.0), (Lane::Memory, 1.0)],
                &[(Lane::Disk, 1.0), (Lane::Gpu, 1.0), (Lane::Network, 1.0)],
            ],
            false => [
                &[(Lane::Cpu, 1.0), (Lane::Memory, 1.0)],
                &[(Lane::Disk, 1.0), (Lane::Gpu, 1.0)],
            ],
        };
        let lanes = rows.into_iter().enumerate().map(|(at, lanes)| {
            h_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .when(at == 0, |row| row.border_b_1().border_color(palette.border))
                .children(lanes.iter().enumerate().map(|(index, (lane, weight))| {
                    self.process_lane(*lane, row, palette)
                        .w_0()
                        .flex_grow(*weight)
                        .when(index > 0, |lane| {
                            lane.border_l_1().border_color(palette.border)
                        })
                }))
        });
        h_flex()
            .size_full()
            .items_start()
            .child(
                v_flex()
                    .id("process-facts")
                    .w(relative(0.45))
                    .h_full()
                    .px(px(ROW_PADDING))
                    .py(px(10.0))
                    .gap(px(2.0))
                    .overflow_y_scroll()
                    .children(facts),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .border_l_1()
                    .border_color(palette.border)
                    .children(lanes),
            )
    }

    /// What is known of the process. What the system does not tell is left out.
    fn process_facts(&self, row: &Row) -> Vec<Fact> {
        let mut facts = Vec::new();
        let mut add = |name: std::borrow::Cow<str>, value: Option<String>, leads| {
            if let Some(value) = value {
                facts.push(Fact {
                    name: name.into_owned(),
                    value,
                    leads,
                });
            }
        };
        let details = self.panel.details.clone().unwrap_or_default();
        let path = |path: Option<PathBuf>| path.map(|path| format::path(&path));
        add(t!("panel.program"), path(details.executable), None);
        add(t!("panel.command"), details.command, None);
        add(t!("panel.folder"), path(details.folder), None);
        add(t!("panel.service"), details.service, None);
        if let Some(sample) = &self.monitor.latest {
            let find = |pid: u32| sample.processes.iter().find(|p| p.pid == pid);
            let parent = find(row.pid).and_then(|p| find(p.parent?));
            add(
                t!("panel.opened_by"),
                parent.map(|parent| format!("{}, {}", parent.name, parent.pid)),
                parent.map(|parent| Place::Process(parent.pid)),
            );
            let opened = tree(&sample.processes, row.pid).len() - 1;
            add(
                t!("panel.opened"),
                (opened > 0).then(|| plural("panel.processes", opened)),
                Some(Place::Tree(row.pid)),
            );
        }
        // The peaks of several processes were not at once: they cannot be added up.
        let peak = details.peak_memory.filter(|_| row.members.len() == 1);
        let now = format::bytes(row.memory);
        add(
            t!("lane.memory"),
            (!row.unread()).then(|| match peak {
                Some(peak) => t!(
                    "panel.memory_peak",
                    now = now,
                    peak = format::bytes(peak.max(row.memory))
                )
                .into_owned(),
                None => now,
            }),
            None,
        );
        add(
            t!("lane.disk"),
            details.disk.map(|(read, written)| {
                t!(
                    "panel.disk_total",
                    read = format::bytes(read),
                    written = format::bytes(written)
                )
                .into_owned()
            }),
            None,
        );
        add(t!("lane.network"), self.network_total(row), None);
        add(
            t!("panel.cpu_time"),
            (self.panel.details.is_some() && !row.unread())
                .then(|| format::duration(details.cpu_secs)),
            None,
        );
        facts
    }

    /// What the processes of a row received and sent since Latexo opened.
    fn network_total(&self, row: &Row) -> Option<String> {
        let traffic = self.monitor.latest.as_ref()?.traffic.as_ref()?;
        row.network?;
        let totals = row.members.iter().filter_map(|pid| traffic.totals.get(pid));
        let (received, sent) = totals.fold((0, 0), |all, one| (all.0 + one.0, all.1 + one.1));
        Some(
            t!(
                "panel.network_total",
                received = format::bytes(received),
                sent = format::bytes(sent),
                time = self.monitor.opened_at()
            )
            .into_owned(),
        )
    }

    /// The last minute of the selected process, as the lanes of the charts.
    fn process_lane(&self, lane: Lane, row: &Row, palette: &Palette) -> Div {
        let style = self.settings.chart_style;
        // As many points as the readings of a minute: there are no more to draw.
        let points = points_for(style, 240.0);
        let highest = |value: fn(Point) -> f32| {
            let times = self.monitor.tracks.times().len();
            (0..times)
                .filter_map(|index| self.monitor.tracks.at(&row.members, index).map(value))
                .fold(0.0, f32::max)
        };
        // Its value in the last minute, the least the top of the chart is, and its value now.
        type Value = fn(Point) -> f32;
        let details = self.panel.details.as_ref();
        let (value, top, now): (Value, f64, Option<String>) = match lane {
            Lane::Memory => (
                |point| point.memory,
                nice_bytes(f64::from(highest(|point| point.memory)) * 1.2, 1024.0),
                Some(format::bytes(row.memory)),
            ),
            Lane::Disk => (
                |point| point.disk,
                nice_bytes(f64::from(highest(|point| point.disk)) * 1.2, 1024.0),
                // Linux keeps what the processes of others read and write to itself.
                details
                    .is_none_or(|details| details.disk.is_some())
                    .then(|| format::rate(row.disk)),
            ),
            Lane::Gpu => (
                |point| point.gpu,
                nice_ceiling(f64::from(highest(|point| point.gpu)) * 1.2, 0.05),
                row.gpu.map(|share| format::percent(share, 0)),
            ),
            Lane::Network => (
                |point| point.network,
                nice_bytes(f64::from(highest(|point| point.network)) * 1.2, 1024.0),
                row.network.map(|rate| match rate.total() >= 1.0 {
                    true => format!(
                        "↓ {} ↑ {}",
                        format::rate(rate.received),
                        format::rate(rate.sent)
                    ),
                    false => "0".to_string(),
                }),
            ),
            _ => (
                |point| point.cpu,
                nice_ceiling(f64::from(highest(|point| point.cpu)) * 1.2, 5.0),
                Some(format::percent_value(f64::from(row.cpu), 1)),
            ),
        };
        let now = now.filter(|_| !row.unread());
        let top = top as f32;
        let plot = Plot {
            first: match now {
                Some(_) => self.track(&row.members, points, |point| value(point) / top),
                None => Vec::new(),
            },
            second: Vec::new(),
            mirrored: false,
            color: palette.lane(lane),
            rule: palette.border,
            style,
        };
        div()
            .relative()
            .min_w_0()
            .h_full()
            .child(plot)
            .child(
                div()
                    .absolute()
                    .left(px(10.0))
                    .top(px(7.0))
                    .text_size(px(TEXT_SM))
                    .text_color(palette.fg_muted)
                    .child(lane_label(lane)),
            )
            .child(
                div()
                    .absolute()
                    .right(px(10.0))
                    .top(px(6.0))
                    .px(px(6.0))
                    .rounded(px(RADIUS_XS))
                    .bg(palette.bg)
                    .font_family(palette_mono())
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(TEXT_ROW))
                    .child(now.unwrap_or_else(|| t!("common.dash").into_owned())),
            )
    }

    fn priority_button(&self, row: &Row, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let weak = cx.weak_entity();
        let current = self.panel.details.as_ref().and_then(|d| d.priority);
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
        let read = cx.background_spawn(async move { control::details(&[pid])?.executable });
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
                view.reread_panel(cx);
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
