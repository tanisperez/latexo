//! The Connections view: the network lane, and which process uses each port and each address. The
//! connections are read only while the view shows.

use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::connections::{
    Connection, ConnectionColumn, ConnectionFilter, ConnectionQuery, ConnectionRow,
};
use latexo_core::process::{ProcessQuery, ProcessView};
use latexo_sensors::connections;
use rust_i18n::t;
use telaio_ui::components::{DangerButton, SecondaryButton, SegmentedControl, SegmentedItem};

use crate::state::lane::Lane;
use crate::state::locale::plural;
use crate::state::nav::Screen;
use crate::theme::metrics::{CONNECTION_BAR_HEIGHT, ROW_PADDING, STATE_DOT, TEXT_SM};
use crate::theme::{LatexoColors, Palette, PaletteExt};

use super::processes::Selected;
use super::root::AppView;
use super::widgets::{
    column_title, empty_line, palette_mono, table_bar, table_cell, table_header, table_row,
};

/// How often the connections are read while they show.
const READ_EVERY: Duration = Duration::from_secs(2);

/// The columns and their share of the width.
const COLUMNS: [(ConnectionColumn, f32); 7] = [
    (ConnectionColumn::Port, 0.10),
    (ConnectionColumn::Process, 0.22),
    (ConnectionColumn::Pid, 0.09),
    (ConnectionColumn::Protocol, 0.09),
    (ConnectionColumn::Address, 0.18),
    (ConnectionColumn::Remote, 0.20),
    (ConnectionColumn::State, 0.12),
];

/// What the view keeps.
pub struct ConnectionsState {
    /// The search box.
    pub search: Entity<InputState>,
    query: ConnectionQuery,
    /// The connections as they were read, `None` until the first time.
    read: Option<Vec<Connection>>,
    rows: Rc<Vec<ConnectionRow>>,
    selected: Option<Connection>,
    scroll: UniformListScrollHandle,
    /// Reads them while the view shows.
    reading: Option<Task<()>>,
}

impl ConnectionsState {
    /// Nothing read yet.
    pub fn new(search: Entity<InputState>) -> Self {
        Self {
            search,
            query: ConnectionQuery::default(),
            read: None,
            rows: Rc::default(),
            selected: None,
            scroll: UniformListScrollHandle::new(),
            reading: None,
        }
    }
}

fn column_label(column: ConnectionColumn) -> String {
    match column {
        ConnectionColumn::Port => t!("connections.port"),
        ConnectionColumn::Process => t!("processes.name"),
        ConnectionColumn::Pid => t!("processes.pid"),
        ConnectionColumn::Protocol => t!("connections.protocol"),
        ConnectionColumn::Address => t!("connections.address"),
        ConnectionColumn::Remote => t!("connections.remote"),
        ConnectionColumn::State => t!("connections.state"),
    }
    .into_owned()
}

impl AppView {
    /// Starts or stops reading the connections with the view shown.
    pub(super) fn read_connections(&mut self, cx: &mut Context<Self>) {
        if self.screen != Screen::Connections {
            self.connections.reading = None;
            return;
        }
        if self.connections.reading.is_some() {
            return;
        }
        self.connections.reading = Some(cx.spawn(async move |view, cx| {
            loop {
                let read = cx.background_spawn(async { connections::read() }).await;
                let updated = view.update(cx, |view, cx| {
                    view.connections.read = Some(read);
                    view.refresh_connections();
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
                cx.background_executor().timer(READ_EVERY).await;
            }
        }));
    }

    fn refresh_connections(&mut self) {
        let processes = self.monitor.latest.as_ref().map(|s| s.processes.clone());
        let state = &mut self.connections;
        let Some(read) = &state.read else {
            return;
        };
        let rows = state.query.rows(read, |pid| {
            let process = processes.as_ref()?.iter().find(|p| p.pid == pid)?;
            Some(process.name.clone())
        });
        if state
            .selected
            .as_ref()
            .is_some_and(|selected| !read.contains(selected))
        {
            state.selected = None;
        }
        state.rows = Rc::new(rows);
    }

    /// Changes what the table shows.
    pub(super) fn change_connections(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut ConnectionQuery),
    ) {
        change(&mut self.connections.query);
        self.refresh_connections();
        cx.notify();
    }

    /// Forgets the selected connection.
    pub(super) fn deselect_connection(&mut self, cx: &mut Context<Self>) {
        self.connections.selected = None;
        cx.notify();
    }

    pub(crate) fn render_connections(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette();
        let state = &self.connections;
        let count = state.rows.len();
        let message = match (&state.read, count) {
            (None, _) => Some(t!("common.reading")),
            (_, 0) => Some(t!("connections.none_match")),
            _ => None,
        };
        let list = uniform_list(
            "connection-rows",
            count,
            cx.processor(move |view, range: Range<usize>, _, cx| {
                let palette = cx.palette();
                let rows = view.connections.rows.clone();
                let start = range.start;
                rows.get(range)
                    .unwrap_or_default()
                    .iter()
                    .enumerate()
                    .map(|(index, row)| view.connection_row(start + index, row, &palette, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&state.scroll)
        .flex_1()
        .min_h_0();
        let show_lane = self
            .settings
            .shown_lanes()
            .any(|lane| lane == Lane::Network);
        v_flex()
            .size_full()
            .when(show_lane, |view| {
                view.child(self.network_lane(window, &palette))
            })
            .child(self.connection_bar(&palette, cx))
            .child(self.connection_header(&palette, cx))
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .children(message.map(|text| empty_line(text, &palette)))
                    .child(list)
                    .child(Scrollbar::vertical(&state.scroll)),
            )
            .children(self.selected_connection(&palette, cx))
            .into_any_element()
    }

    fn connection_bar(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let state = &self.connections;
        let filters = ConnectionFilter::ALL.into_iter().fold(
            SegmentedControl::new("connection-filter"),
            |control, choice| {
                let weak = cx.weak_entity();
                let label = match choice {
                    ConnectionFilter::All => t!("connections.all"),
                    ConnectionFilter::Listening => t!("connections.listening"),
                    ConnectionFilter::Connected => t!("connections.connected"),
                };
                control.item(
                    SegmentedItem::new(label.into_owned())
                        .selected(state.query.filter == choice)
                        .on_click(move |_, cx| {
                            let _ = weak.update(cx, |view, cx| {
                                view.change_connections(cx, |query| query.filter = choice)
                            });
                        }),
                )
            },
        );
        table_bar(palette)
            .child(filters)
            .child(div().flex_1())
            .when(state.read.is_some(), |bar| {
                bar.child(
                    div()
                        .text_size(px(TEXT_SM))
                        .text_color(palette.fg_muted)
                        .child(plural("connections.count", state.rows.len())),
                )
            })
    }

    fn connection_header(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let query = &self.connections.query;
        table_header(palette).children(COLUMNS.map(|(column, width)| {
            let order = (query.column == column).then_some(query.ascending);
            let numeric = column == ConnectionColumn::Pid;
            let id = SharedString::from(format!("connections-{column:?}"));
            div().w(relative(width)).px(px(6.0)).child(
                column_title(id, column_label(column), numeric, order, palette).on_click(
                    cx.listener(move |view, _, _, cx| {
                        view.change_connections(cx, |query| query.clicked(column))
                    }),
                ),
            )
        }))
    }

    fn connection_row(
        &self,
        index: usize,
        row: &ConnectionRow,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let connection = row.connection.clone();
        let selected = self.connections.selected.as_ref() == Some(&connection);
        table_row(("connection", index), selected, palette)
            .children(COLUMNS.map(|(column, width)| {
                let mono = |cell: Div| cell.font_family(palette_mono()).text_size(px(TEXT_SM));
                let cell = table_cell(width, column == ConnectionColumn::Pid).truncate();
                match column {
                    ConnectionColumn::Port => mono(cell)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(connection.local.port().to_string()),
                    // Without a name, it belongs to a process Latexo may not look into.
                    ConnectionColumn::Process if row.name.is_empty() => cell
                        .text_color(palette.fg_muted)
                        .child(t!("connections.not_yours").into_owned()),
                    // Several processes of the service could be the one.
                    ConnectionColumn::Process if connection.service.is_some() => {
                        cell.child(t!("connections.service", name = row.name).into_owned())
                    }
                    ConnectionColumn::Process => cell.child(row.name.clone()),
                    ConnectionColumn::Pid => cell
                        .text_color(palette.fg_muted)
                        .children(connection.pid.map(|pid| pid.to_string())),
                    ConnectionColumn::Protocol => cell
                        .text_color(palette.fg_muted)
                        .child(connection.protocol.name()),
                    ConnectionColumn::Address => {
                        mono(cell).child(connection.local.ip().to_string())
                    }
                    ConnectionColumn::Remote => match connection.remote {
                        Some(remote) => mono(cell).child(remote.to_string()),
                        None => mono(cell)
                            .text_color(palette.fg_muted)
                            .child(t!("connections.anyone").into_owned()),
                    },
                    ConnectionColumn::State => {
                        let color = palette.lane(Lane::Network);
                        let dot = div().flex_none().size(px(STATE_DOT)).rounded_full();
                        let (dot, text) = match connection.listens() {
                            true => (
                                dot.border_1().border_color(palette.fg_muted),
                                t!("connections.listens"),
                            ),
                            false => (dot.bg(color), t!("connections.is_connected")),
                        };
                        cell.child(
                            h_flex()
                                .gap(px(7.0))
                                .items_center()
                                .child(dot)
                                .child(text.into_owned()),
                        )
                    }
                }
            }))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.connections.selected = (!selected).then(|| connection.clone());
                view.focus_window(window, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    /// The selected connection in a sentence, with what can be done to its process.
    fn selected_connection(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let connection = self.connections.selected.as_ref()?;
        let pid = connection.pid?;
        let row = self.row_of(Selected { pid, app: false })?;
        let sentence = match connection.remote {
            Some(remote) => t!("connections.sentence_connected", remote = remote),
            None => t!(
                "connections.sentence_listens",
                port = connection.local.port()
            ),
        };
        let name = row.name.clone();
        Some(
            h_flex()
                .flex_none()
                .h(px(CONNECTION_BAR_HEIGHT))
                .px(px(ROW_PADDING))
                .gap(px(8.0))
                .items_center()
                .border_t_1()
                .border_color(palette.border_strong)
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(name),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(palette.fg_muted)
                                .child(sentence.into_owned()),
                        ),
                )
                .child(
                    SecondaryButton::new("connection-process", t!("connections.see_process"))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.show_process(pid, window, cx)
                        })),
                )
                .child(
                    DangerButton::new("connection-end", t!("processes.end_confirm")).on_click(
                        cx.listener(move |view, _, window, cx| {
                            view.ask_end(row.clone(), window, cx)
                        }),
                    ),
                ),
        )
    }

    /// Shows a process in the list of the Processes view, selected.
    pub(super) fn show_process(&mut self, pid: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.query = ProcessQuery {
            view: ProcessView::List,
            ..ProcessQuery::default()
        };
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.show(Screen::Processes, cx);
        self.refresh_rows();
        let rows = self.table.rows.clone();
        if let Some(index) = rows.iter().position(|row| row.pid == pid) {
            self.select(&rows[index], cx);
            self.process_scroll
                .scroll_to_item(index, ScrollStrategy::Center);
        }
        self.focus_window(window, cx);
    }
}
