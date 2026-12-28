//! The programs that use the network, under the chart of its open lane. What the system does not
//! attribute to anybody goes in a row of its own, so the figures add up.

use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::Sample;
use latexo_core::traffic::{Owner, Rate, Traffic};
use rust_i18n::t;

use crate::state::format;
use crate::state::icons::ProcessIcon;
use crate::state::lane::Lane;
use crate::theme::metrics::{
    TEXT_ROW, TRAFFIC_BAR_HEIGHT, TRAFFIC_HEADER_HEIGHT, TRAFFIC_ROW_HEIGHT,
};
use crate::theme::{LatexoColors, Palette};

use super::icons::process_icon;
use super::root::AppView;
use super::widgets::{column_title, plain_title, table_cell};

/// The rows that always fit, in a small window too.
const LEAST_ROWS: usize = 3;
/// The most rows before the table scrolls.
const MOST_ROWS: usize = 7;

/// What the programs are sorted by, the highest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum TrafficColumn {
    #[default]
    Received,
    Sent,
    Connections,
    Total,
}

/// What a row stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Who {
    Program(String),
    /// What belongs to other users.
    System,
    /// What nobody is known to have used.
    Nobody,
}

#[derive(Debug, Clone, PartialEq)]
struct User {
    who: Who,
    rate: Rate,
    connections: Option<usize>,
    total: u64,
}

/// The programs in order, then the system and what is left to share out.
fn users(traffic: &Traffic, sample: &Sample, by: TrafficColumn) -> Vec<User> {
    let mut users: Vec<User> = traffic
        .programs
        .iter()
        .map(|(owner, used)| User {
            who: match owner {
                Owner::Program(name) => Who::Program(name.clone()),
                Owner::System => Who::System,
            },
            rate: used.rate,
            connections: Some(used.connections),
            total: used.total,
        })
        .collect();
    let key = |user: &User| match by {
        TrafficColumn::Received => user.rate.received,
        TrafficColumn::Sent => user.rate.sent,
        TrafficColumn::Connections => user.connections.unwrap_or(0) as f64,
        TrafficColumn::Total => user.total as f64,
    };
    users.sort_by(|a, b| {
        let last = |user: &User| user.who == Who::System;
        last(a)
            .cmp(&last(b))
            .then(key(b).total_cmp(&key(a)))
            .then(b.total.cmp(&a.total))
    });
    if let Some(network) = &sample.network {
        let known = users
            .iter()
            .fold((Rate::default(), 0), |(rate, total), user| {
                (rate + user.rate, total + user.total)
            });
        // The interfaces and the connections are not read at the same instant.
        let left = |all: f64, known: f64| (all - known).max(0.0);
        users.push(User {
            who: Who::Nobody,
            rate: Rate {
                received: left(network.received_per_sec, known.0.received),
                sent: left(network.sent_per_sec, known.0.sent),
            },
            connections: None,
            total: (network.received_session + network.sent_session).saturating_sub(known.1),
        });
    }
    users
}

/// The widths of the columns: program, share, receives, sends, connections and total.
const WIDTHS: [f32; 6] = [0.32, 0.22, 0.12, 0.12, 0.10, 0.12];

impl AppView {
    /// The table, `None` where the system does not tell what each program uses.
    pub(super) fn network_table(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let sample = self.monitor.latest.as_deref()?;
        let traffic = sample.traffic.as_deref()?;
        let by = self.lanes.traffic_by;
        let users = users(traffic, sample, by);
        let whole: f64 = users.iter().map(|user| user.rate.total()).sum();
        let sorted = |column: TrafficColumn| (column == by).then_some(false);
        let title = |id: &'static str, text: String, column: TrafficColumn| {
            column_title(id, text, true, sorted(column), palette)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.lanes.traffic_by = column;
                    cx.notify();
                }))
                .into_any_element()
        };
        let titles = [
            plain_title(t!("charts.program").into_owned(), false, palette).into_any_element(),
            plain_title(t!("charts.share").into_owned(), false, palette).into_any_element(),
            title(
                "traffic-received",
                t!("charts.receives").into_owned(),
                TrafficColumn::Received,
            ),
            title(
                "traffic-sent",
                t!("charts.sends").into_owned(),
                TrafficColumn::Sent,
            ),
            title(
                "traffic-connections",
                t!("nav.connections").into_owned(),
                TrafficColumn::Connections,
            ),
            title(
                "traffic-total",
                t!("charts.since", time = self.monitor.opened_at()).into_owned(),
                TrafficColumn::Total,
            ),
        ];
        let header =
            h_flex()
                .flex_none()
                .h(px(TRAFFIC_HEADER_HEIGHT))
                .w_full()
                .items_center()
                .children(titles.into_iter().zip(WIDTHS).enumerate().map(
                    |(index, (title, width))| {
                        // A title that sorts has its own space around.
                        let space = if index > 1 { 6.0 } else { 12.0 };
                        div().w(relative(width)).px(px(space)).child(title)
                    },
                ));
        let count = users.len();
        let rows = users.into_iter().map(|user| {
            let icon = match &user.who {
                Who::Program(name) => self.icons.named(name),
                Who::System => Some(&ProcessIcon::Service),
                Who::Nobody => None,
            };
            traffic_row(user, process_icon(icon, palette), whole, palette)
        });
        let rows: Vec<_> = rows.collect();
        let height =
            |rows: usize| px(1.0 + TRAFFIC_HEADER_HEIGHT + rows as f32 * TRAFFIC_ROW_HEIGHT);
        Some(
            v_flex()
                .h(height(count.min(MOST_ROWS)))
                .min_h(height(count.min(LEAST_ROWS)))
                .flex_shrink_1()
                .w_full()
                .border_t_1()
                .border_color(palette.border)
                // The lines of the times stay behind.
                .bg(palette.bg)
                .child(header)
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .child(
                            v_flex()
                                .id("traffic")
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.lanes.traffic)
                                .children(rows),
                        )
                        .child(Scrollbar::vertical(&self.lanes.traffic)),
                )
                .into_any_element(),
        )
    }
}

fn traffic_row(user: User, icon: Div, whole: f64, palette: &Palette) -> impl IntoElement + use<> {
    let nobody = user.who == Who::Nobody;
    let name = match user.who {
        Who::Program(name) => name,
        Who::System => t!("charts.system_services").into_owned(),
        Who::Nobody => t!("charts.not_shared").into_owned(),
    };
    let share = match whole >= 1.0 {
        true => (user.rate.total() / whole) as f32,
        false => 0.0,
    };
    let color = match nobody {
        true => palette.fg_muted,
        false => palette.lane(Lane::Network),
    };
    let figure = |index: usize, text: String, muted: bool| {
        table_cell(WIDTHS[index], true)
            .when(muted || nobody, |cell| cell.text_color(palette.fg_muted))
            .child(text)
    };
    let rate = |index: usize, value: f64| match value >= 1.0 {
        true => figure(index, format::rate(value), false),
        false => figure(index, "0".to_string(), true),
    };
    let connections = user.connections.map(format::integer).unwrap_or_default();
    h_flex()
        .flex_none()
        .h(px(TRAFFIC_ROW_HEIGHT))
        .w_full()
        .items_center()
        .border_t_1()
        .border_color(palette.border)
        .text_size(px(TEXT_ROW))
        .child(
            table_cell(WIDTHS[0], false)
                .flex()
                .items_center()
                .gap(px(8.0))
                .when(nobody, |cell| cell.text_color(palette.fg_muted))
                .child(icon)
                .child(div().min_w_0().truncate().child(name)),
        )
        .child(
            table_cell(WIDTHS[1], false).child(
                div()
                    .h(px(TRAFFIC_BAR_HEIGHT))
                    .w_full()
                    .rounded_full()
                    .bg(palette.border)
                    .when(share > 0.0, |bar| {
                        bar.child(
                            div()
                                .h_full()
                                .w(relative(share.clamp(0.008, 1.0)))
                                .rounded_full()
                                .bg(color),
                        )
                    }),
            ),
        )
        .child(rate(2, user.rate.received))
        .child(rate(3, user.rate.sent))
        .child(figure(4, connections, true))
        .child(figure(5, format::bytes(user.total), true))
}

#[cfg(test)]
mod tests {
    use super::{Owner, Rate, Sample, Traffic, TrafficColumn, Who, users};
    use latexo_core::NetworkSample;
    use latexo_core::traffic::Use;
    use pretty_assertions::assert_eq;

    fn used(received: f64, total: u64) -> Use {
        Use {
            rate: Rate {
                received,
                sent: 0.0,
            },
            connections: 1,
            total,
        }
    }

    #[test]
    fn what_nobody_used_is_told_apart_and_never_negative() {
        let mut traffic = Traffic::default();
        traffic.programs.insert(Owner::System, used(900.0, 1));
        let program = |name: &str| Owner::Program(name.to_string());
        traffic.programs.insert(program("node"), used(10.0, 5));
        traffic.programs.insert(program("chrome"), used(80.0, 3));
        let sample = Sample {
            network: Some(NetworkSample {
                received_per_sec: 1000.0,
                received_session: 4,
                ..NetworkSample::default()
            }),
            ..Sample::default()
        };
        let rows = users(&traffic, &sample, TrafficColumn::Received);
        let who: Vec<Who> = rows.iter().map(|user| user.who.clone()).collect();
        assert_eq!(
            who,
            vec![
                Who::Program("chrome".to_string()),
                Who::Program("node".to_string()),
                Who::System,
                Who::Nobody
            ]
        );
        let left = rows.last().map(|user| (user.rate.received, user.total));
        assert_eq!(left, Some((10.0, 0)));
        let by_total = users(&traffic, &sample, TrafficColumn::Total);
        assert_eq!(by_total[0].who, Who::Program("node".to_string()));
    }
}
