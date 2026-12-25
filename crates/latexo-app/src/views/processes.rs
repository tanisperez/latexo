//! The Processes view: a virtual table (only the visible rows are built) grouped by application,
//! as a tree or as a list, with the last minute of each process drawn in its row. The rows are
//! worked out when the processes are read or the query changes, never while drawing.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::process::{ProcessColumn, ProcessView, Row};
use latexo_core::trace::{Axis, trace};
use latexo_core::tracks::SPAN;
use latexo_sensors::files::KNOWS_FILE_USERS;
use rust_i18n::t;
use telaio_ui::components::{SegmentedControl, SegmentedItem};

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::settings::ChartStyle;
use crate::theme::metrics::{
    MEMORY_BAR_HEIGHT, PROCESS_INDENT, RADIUS_MD, RADIUS_XS, SPARK_HEIGHT, TEXT_CHIP,
};
use crate::theme::{LatexoColors, Palette, PaletteExt};

use super::chart::Plot;
use super::root::AppView;
use super::widgets::{
    column_title, empty_line, palette_mono, table_bar, table_cell, table_header, table_row,
};

/// The columns: what they sort by, their share of the width, and whether they hold numbers. Two
/// have no title of their own: the last minute, which sorts by CPU, and the memory in bytes, next
/// to its bar.
const COLUMNS: [(Column, f32); 9] = [
    (Column::Name, 0.20),
    (Column::Pid, 0.07),
    (Column::LastMinute, 0.21),
    (Column::Cpu, 0.08),
    (Column::MemoryBar, 0.14),
    (Column::Memory, 0.08),
    (Column::Disk, 0.08),
    (Column::Gpu, 0.06),
    (Column::User, 0.08),
];
/// The least CPU a full height of the small charts stands for, in percent.
const SPARK_FLOOR: f32 = 10.0;
/// The longest silence a line of a small chart crosses, in seconds: the processes are read every
/// 10 s while nothing shows them.
pub(super) const TRACK_STEP: f64 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Column {
    Name,
    Pid,
    LastMinute,
    Cpu,
    MemoryBar,
    Memory,
    Disk,
    Gpu,
    User,
}

impl Column {
    fn sorts_by(self) -> ProcessColumn {
        match self {
            Column::Name => ProcessColumn::Name,
            Column::Pid => ProcessColumn::Pid,
            Column::LastMinute | Column::Cpu => ProcessColumn::Cpu,
            Column::MemoryBar | Column::Memory => ProcessColumn::Memory,
            Column::Disk => ProcessColumn::Disk,
            Column::Gpu => ProcessColumn::Gpu,
            Column::User => ProcessColumn::User,
        }
    }

    fn label(self) -> String {
        match self {
            Column::Name => t!("processes.name"),
            Column::Pid => t!("processes.pid"),
            Column::LastMinute => t!("processes.last_minute"),
            Column::Cpu => t!("lane.cpu"),
            Column::MemoryBar => t!("lane.memory"),
            Column::Memory => return String::new(),
            Column::Disk => t!("lane.disk"),
            Column::Gpu => t!("lane.gpu"),
            Column::User => t!("processes.user"),
        }
        .into_owned()
    }

    /// Whether its header shows the arrow when the table is sorted by it.
    fn shows_order(self) -> bool {
        !matches!(self, Column::LastMinute | Column::Memory)
    }

    fn numeric(self) -> bool {
        matches!(
            self,
            Column::Pid | Column::Cpu | Column::Memory | Column::Disk | Column::Gpu
        )
    }
}

/// The rows of the table and what they are drawn against.
#[derive(Default)]
pub struct ProcessRows {
    /// The rows, in order.
    pub rows: Rc<Vec<Row>>,
    /// The CPU a full small chart stands for, in percent of the machine.
    cpu_top: f32,
    /// The memory a full bar stands for, in bytes.
    memory_top: u64,
}

/// The row chosen in the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selected {
    /// Its process.
    pub pid: u32,
    /// Whether it is the whole application.
    pub app: bool,
}

impl Selected {
    pub(super) fn is(self, row: &Row) -> bool {
        self.pid == row.pid && self.app == row.app
    }
}

impl AppView {
    /// Works out the rows again: the processes were read or the query changed.
    pub(super) fn refresh_rows(&mut self) {
        let Some(sample) = self.monitor.latest.clone() else {
            return;
        };
        let rows = self.query.rows(&sample.processes, self.logical_cores());
        let cpu = rows.iter().map(|row| row.cpu).fold(0.0, f32::max);
        self.table = ProcessRows {
            cpu_top: cpu.max(self.monitor.tracks.highest_cpu()).max(SPARK_FLOOR),
            memory_top: rows.iter().map(|row| row.memory).max().unwrap_or(0).max(1),
            rows: Rc::new(rows),
        };
        // A process that ended leaves nothing to show; one the search hides stays chosen.
        if let Some(selected) = self.selected
            && !sample.processes.iter().any(|p| p.pid == selected.pid)
        {
            self.selected = None;
            self.panel.clear();
        }
    }

    /// Changes the query of the table.
    fn change_query(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut latexo_core::process::ProcessQuery),
    ) {
        change(&mut self.query);
        self.refresh_rows();
        cx.notify();
    }

    /// Moves the selection `step` rows and scrolls to it. With nothing selected, the first row.
    pub(crate) fn move_selection(&mut self, step: isize, cx: &mut Context<Self>) {
        let rows = self.table.rows.clone();
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let current = self
            .selected
            .and_then(|selected| rows.iter().position(|row| selected.is(row)));
        let index = current.map_or(0, |index| index.saturating_add_signed(step).min(last));
        self.select(&rows[index], cx);
        self.process_scroll
            .scroll_to_item(index, ScrollStrategy::Nearest);
    }

    pub(crate) fn render_processes(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette();
        if self.monitor.latest.is_none() {
            return empty_line(t!("common.reading"), &palette).into_any_element();
        }
        let count = self.table.rows.len();
        let nothing = match &self.file_filter {
            Some(filter) if filter.users.is_none() => t!("common.reading"),
            Some(filter) if filter.users.as_ref().is_some_and(|users| users.is_empty()) => {
                t!("files.nobody")
            }
            _ => t!("processes.none_match"),
        };
        let list = uniform_list(
            "process-rows",
            count,
            cx.processor(move |view, range: Range<usize>, _, cx| {
                let palette = cx.palette();
                let rows = view.table.rows.clone();
                rows.get(range)
                    .unwrap_or_default()
                    .iter()
                    .map(|row| view.process_row(row, &palette, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.process_scroll)
        .flex_1()
        .min_h_0();
        v_flex()
            .size_full()
            .child(self.process_bar(&palette, cx))
            .child(self.process_header(&palette, cx))
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .when(count == 0, |area| area.child(empty_line(nothing, &palette)))
                    .child(list)
                    .child(Scrollbar::vertical(&self.process_scroll)),
            )
            .children(self.process_panel(&palette, cx))
            .into_any_element()
    }

    /// The bar over the table: how the processes are arranged and which ones.
    fn process_bar(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let views = ProcessView::ALL.into_iter().fold(
            SegmentedControl::new("process-view"),
            |control, choice| {
                let weak = cx.weak_entity();
                let label = match choice {
                    ProcessView::Apps => t!("processes.apps"),
                    ProcessView::Tree => t!("processes.tree"),
                    ProcessView::List => t!("processes.list"),
                };
                control.item(
                    SegmentedItem::new(label.into_owned())
                        .selected(self.query.view == choice)
                        .on_click(move |_, cx| {
                            let _ = weak.update(cx, |view, cx| {
                                view.change_query(cx, |query| {
                                    query.view = choice;
                                    query.toggled.clear();
                                })
                            });
                        }),
                )
            },
        );
        let hidden = self.query.hide_system;
        let (hover, pressed) = (palette.hover, palette.pressed);
        table_bar(palette)
            .child(views)
            .child(
                div()
                    .id("process-hide-system")
                    .h(px(28.0))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .rounded(px(RADIUS_MD))
                    .cursor_pointer()
                    .font_weight(FontWeight::MEDIUM)
                    .map(|button| match hidden {
                        true => button
                            .bg(palette.accent_subtle)
                            .text_color(palette.accent_text),
                        false => button
                            .text_color(palette.fg_muted)
                            .hover(move |style| style.bg(hover))
                            .active(move |style| style.bg(pressed)),
                    })
                    .child(t!("processes.hide_system").into_owned())
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.change_query(cx, |query| query.hide_system = !query.hide_system)
                    })),
            )
            .child(div().flex_1())
            .children(self.file_chip(palette, cx))
            .when(KNOWS_FILE_USERS, |bar| {
                bar.child(
                    h_flex()
                        .id("process-file-filter")
                        .flex_none()
                        .h(px(28.0))
                        .px(px(10.0))
                        .gap(px(7.0))
                        .items_center()
                        .rounded(px(RADIUS_MD))
                        .cursor_pointer()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.fg_muted)
                        .hover(move |style| style.bg(hover))
                        .active(move |style| style.bg(pressed))
                        .child(Icon::new(IconName::FileSearch).with_size(px(14.0)))
                        .child(t!("files.filter").into_owned())
                        .tooltip(|window, cx| {
                            Tooltip::new(t!("files.or_drop").into_owned()).build(window, cx)
                        })
                        .on_click(cx.listener(|view, _, window, cx| view.pick_file(window, cx))),
                )
            })
    }

    fn process_header(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        table_header(palette).children(COLUMNS.map(|(column, width)| {
            let by = column.sorts_by();
            let sorted = column.shows_order() && self.query.column == by;
            let label = column.label();
            let id = SharedString::from(format!("sort-{column:?}"));
            div()
                .w(relative(width))
                .px(px(6.0))
                .when(!label.is_empty(), |cell| {
                    let order = sorted.then_some(self.query.ascending);
                    cell.child(
                        column_title(id, label, column.numeric(), order, palette).on_click(
                            cx.listener(move |view, _, _, cx| {
                                view.change_query(cx, |query| query.clicked(by))
                            }),
                        ),
                    )
                })
        }))
    }

    fn process_row(&self, row: &Row, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let pid = row.pid;
        let selected = self.selected.is_some_and(|selected| selected.is(row));
        let id = SharedString::from(format!("process-{pid}-{}", row.app));
        let chosen = row.clone();
        let menu_row = row.clone();
        table_row(id, selected, palette)
            .children(COLUMNS.map(|(column, width)| {
                table_cell(width, column.numeric())
                    .child(self.process_cell(column, row, palette, cx))
            }))
            .on_click(cx.listener(move |view, _, window, cx| {
                match view.selected.is_some_and(|selected| selected.is(&chosen)) {
                    true => view.deselect(cx),
                    false => view.select(&chosen, cx),
                }
                view.focus_window(window, cx);
                cx.notify();
            }))
            .context_menu({
                let weak = cx.weak_entity();
                move |menu, window, cx| {
                    let _ = weak.update(cx, |view, cx| view.select(&menu_row, cx));
                    super::process_panel::row_menu(&menu_row, &weak).render(menu, window, cx)
                }
            })
            .into_any_element()
    }

    fn process_cell(
        &self,
        column: Column,
        row: &Row,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A zero steps back, so the eye goes to what works.
        let number = |text: String, zero: bool| {
            div()
                .when(zero, |text| text.text_color(palette.fg_muted))
                .child(text)
                .into_any_element()
        };
        match column {
            Column::Name => self.process_name(row, palette, cx),
            Column::Pid => number(row.pid.to_string(), true),
            Column::Cpu | Column::Memory if row.unread() => {
                number(t!("common.dash").into_owned(), true)
            }
            Column::LastMinute | Column::MemoryBar | Column::Disk | Column::Gpu if row.unread() => {
                div().into_any_element()
            }
            Column::LastMinute => {
                let top = self.table.cpu_top;
                let points = self.track(&row.members, SPAN as usize, |point| point.cpu / top);
                div()
                    .h(px(SPARK_HEIGHT))
                    .w_full()
                    .child(small_plot(points, palette.lane(Lane::Cpu), palette))
                    .into_any_element()
            }
            Column::Cpu => number(format::percent_value(f64::from(row.cpu), 1), row.cpu < 0.05),
            Column::MemoryBar => {
                let color = palette.lane(Lane::Memory);
                let share = row.memory as f32 / self.table.memory_top as f32;
                div()
                    .h(px(MEMORY_BAR_HEIGHT))
                    .w_full()
                    .rounded_full()
                    .bg(color.opacity(0.18))
                    .child(
                        div()
                            .h_full()
                            .w(relative(share.clamp(0.015, 1.0)))
                            .rounded_full()
                            .bg(color),
                    )
                    .into_any_element()
            }
            Column::Memory => number(format::bytes(row.memory), false),
            Column::Disk => match row.disk >= 1.0 {
                true => number(format::rate(row.disk), false),
                false => number("0".to_string(), true),
            },
            Column::Gpu => match row.gpu {
                Some(share) => number(format::percent(share, 0), share < 0.005),
                None => div().into_any_element(),
            },
            Column::User => div()
                .truncate()
                .text_color(palette.fg_muted)
                .child(row.user.clone().unwrap_or_default())
                .into_any_element(),
        }
    }

    /// The name, with the arrow that opens the rows under it, how many processes it adds up and
    /// what is wrong with it.
    fn process_name(&self, row: &Row, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let pid = row.pid;
        let (hover, pressed) = (palette.hover, palette.pressed);
        let arrow = div()
            .id(SharedString::from(format!("open-{pid}-{}", row.app)))
            .flex_none()
            .size(px(18.0))
            .flex()
            .items_center()
            .justify_center()
            .when(row.children, |arrow| {
                arrow
                    .rounded(px(RADIUS_XS))
                    .text_color(palette.fg_muted)
                    .hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
                    .child(
                        Icon::new(match row.open {
                            true => IconName::ChevronDown,
                            false => IconName::ChevronRight,
                        })
                        .with_size(px(12.0)),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        cx.stop_propagation();
                        view.change_query(cx, |query| query.toggle(pid));
                    }))
            });
        let mark = if row.paused {
            Some(t!("processes.paused"))
        } else if row.members.iter().any(|pid| self.frozen.contains(pid)) {
            Some(t!("processes.frozen"))
        } else if row
            .members
            .iter()
            .any(|pid| self.monitor.tracks.grows(*pid))
        {
            Some(t!("processes.leak"))
        } else {
            None
        };
        h_flex()
            .w_full()
            .gap(px(6.0))
            .items_center()
            .pl(px(row.depth as f32 * PROCESS_INDENT))
            .child(arrow)
            .child(div().min_w_0().truncate().child(row.name.clone()))
            .when(row.app && row.members.len() > 1, |name| {
                name.child(
                    div()
                        .flex_none()
                        .font_family(palette_mono())
                        .text_size(px(11.0))
                        .text_color(palette.fg_muted)
                        .child(row.members.len().to_string()),
                )
            })
            .children(self.file_use(row).map(|text| {
                div()
                    .flex_none()
                    .text_size(px(TEXT_CHIP))
                    .text_color(palette.fg_muted)
                    .child(text)
            }))
            .children(mark.map(|text| {
                div()
                    .flex_none()
                    .px(px(7.0))
                    .rounded_full()
                    .bg(palette.warning_subtle)
                    .text_color(palette.warning)
                    .text_size(px(11.0))
                    .line_height(px(18.0))
                    .child(text.into_owned())
            }))
            .into_any_element()
    }

    /// The last minute of some processes added up, as a line of values from 0 to 1.
    pub(super) fn track(
        &self,
        pids: &[u32],
        points: usize,
        value: impl Fn(latexo_core::tracks::Point) -> f32,
    ) -> Vec<latexo_core::trace::Run> {
        let tracks = &self.monitor.tracks;
        let Some(end) = tracks.times().back().copied() else {
            return Vec::new();
        };
        trace(
            tracks.times(),
            |index| tracks.at(pids, index).map(&value),
            Axis::ending_at(end, SPAN),
            points,
            TRACK_STEP,
        )
    }
}

/// A line with its area, for a row.
pub(super) fn small_plot(
    first: Vec<latexo_core::trace::Run>,
    color: Hsla,
    palette: &Palette,
) -> Plot {
    Plot {
        first,
        second: Vec::new(),
        mirrored: false,
        color,
        rule: palette.border,
        style: ChartStyle::Line,
    }
}
