//! The tables of the panel of the selected process: its files, its connections, its threads and its
//! environment. Only the visible rows are built.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::connections::{Connection, Protocol};
use latexo_core::environment::is_secret;
use latexo_core::process::Row;
use latexo_core::threads::{Thread, ThreadState, Threads};
use latexo_core::trace::{Axis, trace};
use latexo_core::tracks::SPAN;
use latexo_core::traffic::{Rate, Traffic};
use latexo_sensors::KNOWS_TRAFFIC;
use latexo_sensors::files::{FileUse, UsedFile};
use rust_i18n::t;

use crate::state::format;
use crate::state::lane::Lane;
use crate::theme::metrics::{RADIUS_SM, SPARK_HEIGHT, TEXT_CHIP, TEXT_SM};
use crate::theme::{LatexoColors, Palette, PaletteExt};

use super::connections::state_cell;
use super::panel_state::{Known, PanelTab};
use super::processes::{TRACK_STEP, small_plot};
use super::root::AppView;
use super::widgets::{empty_line, palette_mono, plain_row, plain_title, table_cell, table_header};

/// A column: its title, its share of the width and whether it holds numbers.
type Column = (String, f32, bool);
/// Draws the row of an item of a table.
type DrawRow = Rc<dyn Fn(&AppView, usize, &Palette, &mut Context<AppView>) -> AnyElement>;

/// The CPU a full small chart of a thread stands for at least, in percent.
const SPARK_FLOOR: f32 = 1.0;
/// What stands for a hidden value. As long for every one: the length says something too.
const HIDDEN: &str = "••••••••••";

impl AppView {
    /// The table of `tab` for `row`.
    pub(super) fn panel_table(
        &self,
        tab: PanelTab,
        row: &Row,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let text = self.panel.search.read(cx).value().trim().to_lowercase();
        let found = |parts: &[&str]| {
            text.is_empty() || parts.iter().any(|part| part.to_lowercase().contains(&text))
        };
        let private = matches!(self.panel.files, Known::Private);
        // What the search leaves, and what to say when it is nothing.
        let (shown, empty) = match tab {
            PanelTab::Summary => return div().into_any_element(),
            PanelTab::Files => shown(&self.panel.files, |file| {
                found(&[&format::path(&file.path)])
            }),
            PanelTab::Connections => {
                let (rows, empty) = shown(&self.panel.connections, |connection| {
                    found(&[
                        &connection.local.to_string(),
                        &connection.remote.map(|r| r.to_string()).unwrap_or_default(),
                        connection.protocol.name(),
                    ])
                });
                // Nobody told of the ones of another user's process, so "none" would be a guess.
                match empty {
                    Empty::Nothing if private => (rows, Empty::Private),
                    empty => (rows, empty),
                }
            }
            PanelTab::Threads => match &self.panel.threads {
                Known::Read(threads) => {
                    let list = threads.list();
                    let rows = matching(list, |thread| {
                        found(&[&thread.name, &thread.id.to_string()])
                    });
                    (rows, Empty::of(list.len()))
                }
                _ => (Vec::new(), Empty::Unread),
            },
            PanelTab::Environment => shown(&self.panel.environment, |(name, value)| {
                // A hidden value cannot be guessed by searching.
                let hidden = is_secret(name, value) && !self.panel.revealed.contains(name);
                found(&[name, if hidden { "" } else { value }])
            }),
        };
        let message = match empty {
            _ if !shown.is_empty() => None,
            Empty::Unread => Some(t!("common.reading")),
            // Programs with special permissions, as btop, and some of the session are closed to
            // their own user too.
            Empty::Private if row.own => Some(t!("panel.private_own")),
            Empty::Private => Some(match &row.user {
                Some(user) => t!("panel.private", user = user),
                None => t!("panel.private_unknown"),
            }),
            Empty::Nothing if tab == PanelTab::Connections => Some(t!("panel.no_connections")),
            Empty::Nothing => Some(t!("panel.nothing")),
            Empty::Filtered => Some(t!("panel.none_match")),
        };
        let (columns, draw) = self.columns_of(tab);
        let shown = Rc::new(shown);
        let list = uniform_list(
            "panel-rows",
            shown.len(),
            cx.processor(move |view, range: Range<usize>, _, cx| {
                let palette = cx.palette();
                let items = shown.get(range).unwrap_or_default();
                items
                    .iter()
                    .map(|index| draw(view, *index, &palette, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.panel.scroll)
        .flex_1()
        .min_h_0();
        v_flex()
            .size_full()
            .child(table_header(palette).children(columns.into_iter().map(
                |(title, width, numeric)| {
                    div()
                        .w(relative(width))
                        .px(px(12.0))
                        .child(plain_title(title, numeric, palette))
                },
            )))
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .children(message.map(|text| empty_line(text, palette)))
                    .child(list)
                    .child(Scrollbar::vertical(&self.panel.scroll)),
            )
            .into_any_element()
    }

    /// The columns of a table and what draws its rows.
    fn columns_of(&self, tab: PanelTab) -> (Vec<Column>, DrawRow) {
        let column = |title: std::borrow::Cow<str>, width: f32, numeric: bool| {
            (title.into_owned(), width, numeric)
        };
        match tab {
            PanelTab::Summary | PanelTab::Files => (
                vec![
                    column(t!("panel.file"), 0.30, false),
                    column(t!("panel.folder"), 0.44, false),
                    column(t!("panel.used_for"), 0.12, false),
                    column(t!("panel.size"), 0.14, true),
                ],
                Rc::new(|view, index, palette, _| {
                    let file = view.panel.files.get().and_then(|files| files.get(index));
                    drawn(file.map(|file| file_row(file, palette)))
                }),
            ),
            PanelTab::Connections => (
                {
                    let mut columns = vec![
                        column(t!("connections.port"), 0.10, false),
                        column(t!("connections.protocol"), 0.10, false),
                        column(t!("connections.address"), 0.20, false),
                        column(t!("connections.remote"), 0.26, false),
                        column(t!("connections.state"), 0.14, false),
                    ];
                    if KNOWS_TRAFFIC {
                        columns.push(column(t!("charts.receives"), 0.10, true));
                        columns.push(column(t!("charts.sends"), 0.10, true));
                    }
                    columns
                },
                Rc::new(|view, index, palette, _| {
                    let read = view.panel.connections.get();
                    let connection = read.and_then(|read| read.get(index));
                    let sample = view.monitor.latest.as_ref();
                    let traffic = sample.and_then(|sample| sample.traffic.as_deref());
                    drawn(connection.map(|connection| {
                        let rate = rate_of(connection, traffic);
                        connection_row(index, connection, rate, palette)
                    }))
                }),
            ),
            PanelTab::Threads => {
                let threads = self.panel.threads.get();
                let busiest = threads.map_or(0.0, |threads| threads.tracks().highest_cpu());
                let top = busiest.max(SPARK_FLOOR);
                (
                    vec![
                        column(t!("panel.thread"), 0.30, false),
                        column("TID".into(), 0.12, true),
                        column(t!("processes.last_minute"), 0.30, false),
                        column(t!("lane.cpu"), 0.12, true),
                        column(t!("connections.state"), 0.16, false),
                    ],
                    Rc::new(move |view, index, palette, _| {
                        let threads = view.panel.threads.get();
                        let row = threads.and_then(|threads| {
                            let thread = threads.list().get(index)?;
                            Some(thread_row(thread, threads, top, palette))
                        });
                        drawn(row)
                    }),
                )
            }
            PanelTab::Environment => (
                vec![
                    column(t!("panel.variable"), 0.28, false),
                    column(t!("panel.value"), 0.72, false),
                ],
                Rc::new(|view, index, palette, cx| {
                    let read = view.panel.environment.get();
                    let Some((name, value)) = read.and_then(|read| read.get(index)) else {
                        return div().into_any_element();
                    };
                    let shown = view.panel.revealed.contains(name);
                    variable_row(index, name, value, shown, palette, cx).into_any_element()
                }),
            ),
        }
    }
}

/// Why a table has no rows.
enum Empty {
    Unread,
    Private,
    Nothing,
    Filtered,
}

impl Empty {
    /// Of a table that has `count` rows before the search.
    fn of(count: usize) -> Self {
        match count {
            0 => Empty::Nothing,
            _ => Empty::Filtered,
        }
    }
}

/// The places of the items the search finds.
fn matching<T>(items: &[T], finds: impl Fn(&T) -> bool) -> Vec<usize> {
    let found = items.iter().enumerate().filter(|(_, item)| finds(item));
    found.map(|(index, _)| index).collect()
}

fn shown<T>(known: &Known<Rc<Vec<T>>>, finds: impl Fn(&T) -> bool) -> (Vec<usize>, Empty) {
    match known {
        Known::Unread => (Vec::new(), Empty::Unread),
        Known::Private => (Vec::new(), Empty::Private),
        Known::Read(items) => (matching(items, finds), Empty::of(items.len())),
    }
}

fn drawn(row: Option<Div>) -> AnyElement {
    row.unwrap_or_else(div).into_any_element()
}

fn mono(cell: Div) -> Div {
    cell.font_family(palette_mono()).text_size(px(TEXT_SM))
}

fn file_row(file: &UsedFile, palette: &Palette) -> Div {
    let name = file.path.file_name().unwrap_or(file.path.as_os_str());
    let folder = file.path.parent().map(format::path).unwrap_or_default();
    let does = match file.does {
        FileUse::Writes => t!("panel.write"),
        FileUse::Runs => t!("panel.is_program"),
        FileUse::Library => t!("panel.library"),
        FileUse::Reads | FileUse::Inside => t!("panel.read"),
    };
    plain_row(palette)
        .child(
            table_cell(0.30, false).child(
                h_flex()
                    .gap(px(7.0))
                    .items_center()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(name.to_string_lossy().into_owned()),
                    )
                    .when(file.deleted, |cell| {
                        cell.child(
                            div()
                                .flex_none()
                                .text_size(px(TEXT_CHIP))
                                .text_color(palette.fg_muted)
                                .child(t!("panel.deleted").into_owned()),
                        )
                    }),
            ),
        )
        .child(
            mono(table_cell(0.44, false))
                .truncate()
                .text_color(palette.fg_muted)
                .child(folder),
        )
        .child(
            table_cell(0.12, false)
                .truncate()
                .when(file.does != FileUse::Writes, |cell| {
                    cell.text_color(palette.fg_muted)
                })
                .child(does.into_owned()),
        )
        .child(table_cell(0.14, true).children(file.size.map(format::bytes)))
}

/// What a connection receives and sends. The system only counts what goes through TCP.
fn rate_of(connection: &Connection, traffic: Option<&Traffic>) -> Option<Rate> {
    let sides = (connection.local, connection.remote?);
    traffic?.connections.get(&sides).copied()
}

fn connection_row(
    index: usize,
    connection: &Connection,
    rate: Option<Rate>,
    palette: &Palette,
) -> Div {
    let remote = mono(table_cell(0.26, false)).truncate();
    let bytes = |id: &'static str, value: Option<f64>| {
        let text = match value {
            Some(value) if value >= 1.0 => format::rate(value),
            Some(_) => "0".to_string(),
            None => t!("common.dash").into_owned(),
        };
        let udp = connection.protocol != Protocol::Tcp;
        table_cell(0.10, true)
            .when(value.is_none_or(|value| value < 1.0), |cell| {
                cell.text_color(palette.fg_muted)
            })
            .child(
                div()
                    .id((id, index))
                    .child(text)
                    .when(value.is_none() && udp, |text| {
                        text.tooltip(|window, cx| {
                            Tooltip::new(t!("panel.udp_unknown").into_owned()).build(window, cx)
                        })
                    }),
            )
    };
    // One that waits for others neither receives nor sends.
    let listens = connection.remote.is_none() && connection.protocol == Protocol::Tcp;
    plain_row(palette)
        .child(
            mono(table_cell(0.10, false))
                .font_weight(FontWeight::SEMIBOLD)
                .child(connection.local.port().to_string()),
        )
        .child(
            table_cell(0.10, false)
                .text_color(palette.fg_muted)
                .child(connection.protocol.name()),
        )
        .child(
            mono(table_cell(0.20, false))
                .truncate()
                .child(connection.local.ip().to_string()),
        )
        .child(match connection.remote {
            Some(other) => remote.child(other.to_string()),
            None => remote
                .text_color(palette.fg_muted)
                .child(t!("connections.anyone").into_owned()),
        })
        .child(table_cell(0.14, false).child(state_cell(connection, palette)))
        .when(KNOWS_TRAFFIC && listens, |row| {
            row.child(table_cell(0.10, true))
                .child(table_cell(0.10, true))
        })
        .when(KNOWS_TRAFFIC && !listens, |row| {
            row.child(bytes("receives", rate.map(|rate| rate.received)))
                .child(bytes("sends", rate.map(|rate| rate.sent)))
        })
}

fn thread_row(thread: &Thread, threads: &Threads, top: f32, palette: &Palette) -> Div {
    let tracks = threads.tracks();
    let points = tracks.times().back().map(|end| {
        trace(
            tracks.times(),
            |index| tracks.at(&[thread.id], index).map(|point| point.cpu / top),
            Axis::ending_at(*end, SPAN),
            SPAN as usize,
            TRACK_STEP,
        )
    });
    let state = match thread.state {
        ThreadState::Running => t!("panel.works"),
        ThreadState::Waiting => t!("panel.waits"),
        ThreadState::Disk => t!("panel.waits_disk"),
        ThreadState::Paused => t!("processes.paused"),
    };
    let idle = thread.cpu.is_none_or(|cpu| cpu < 0.05);
    plain_row(palette)
        .child(
            table_cell(0.30, false)
                .truncate()
                .child(thread.name.clone()),
        )
        .child(
            table_cell(0.12, true)
                .text_color(palette.fg_muted)
                .child(thread.id.to_string()),
        )
        .child(
            table_cell(0.30, false).child(div().h(px(SPARK_HEIGHT)).w_full().child(small_plot(
                points.unwrap_or_default(),
                palette.lane(Lane::Cpu),
                palette,
            ))),
        )
        .child(
            table_cell(0.12, true)
                .when(idle, |cell| cell.text_color(palette.fg_muted))
                .child(match thread.cpu {
                    Some(cpu) => format::percent_value(f64::from(cpu), 1),
                    None => t!("common.dash").into_owned(),
                }),
        )
        .child(
            table_cell(0.16, false)
                .truncate()
                .when(thread.state != ThreadState::Running, |cell| {
                    cell.text_color(palette.fg_muted)
                })
                .child(state.into_owned()),
        )
}

fn variable_row(
    index: usize,
    name: &str,
    value: &str,
    shown: bool,
    palette: &Palette,
    cx: &mut Context<AppView>,
) -> Div {
    let (hover, pressed) = (palette.hover, palette.pressed);
    let secret = is_secret(name, value);
    let hidden = secret && !shown;
    let toggled = name.to_string();
    let eye = div()
        .id(("panel-reveal", index))
        .flex_none()
        .size(px(22.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(pressed))
        .child(
            Icon::new(match hidden {
                true => IconName::Eye,
                false => IconName::EyeOff,
            })
            .with_size(px(13.0)),
        )
        .on_click(cx.listener(move |view, _, _, cx| {
            if !view.panel.revealed.remove(&toggled) {
                view.panel.revealed.insert(toggled.clone());
            }
            cx.notify();
        }));
    plain_row(palette)
        .child(
            mono(table_cell(0.28, false))
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(name.to_string()),
        )
        .child(
            mono(table_cell(0.72, false))
                .text_color(palette.fg_muted)
                .child(
                    h_flex()
                        .gap(px(8.0))
                        .items_center()
                        .child(div().min_w_0().truncate().child(match hidden {
                            true => HIDDEN.to_string(),
                            // One line: a value may have several.
                            false => value.replace(['\n', '\r'], " "),
                        }))
                        .when(secret, |cell| cell.child(eye)),
                ),
        )
}
