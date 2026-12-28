//! What keeps the programs waiting: a figure in the header of the processor, the memory and the
//! disk, a band along their charts, a line in the status bar and the open resource with the three.
//! At rest there is nothing of it.

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::trace::{Axis, Run, trace};
use latexo_core::{Pressure, SeriesKey, Stall};
use rust_i18n::t;

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::readings::Readings;
use crate::theme::metrics::{
    HEAT_COLUMNS, LANE_HEADER_WIDTH, LANE_ICON_SIZE, LANE_MARGIN_RIGHT, LANE_VALUE_SIZE_OPEN,
    PART_HEIGHT, PRESSURE_BAND_HEIGHT, PRESSURE_LANE_MIN_HEIGHT, PRESSURE_ROW_HEIGHT, RADIUS_SM,
    ROW_PADDING, TEXT_AXIS, TEXT_ROW, TEXT_SM,
};
use crate::theme::{LatexoColors, Palette};

use super::chart::{Plot, points_for};
use super::lanes::lane_label;
use super::root::AppView;
use super::widgets::{cell, palette_mono};

/// From these shares of the time on, it shows, it is worth a look and it is a problem.
const SHOWS: f32 = 0.01;
const WORTH_A_LOOK: f32 = 0.10;
const PROBLEM: f32 = 0.40;

/// How much something waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Rest,
    Little,
    Some,
    Much,
}

impl Level {
    fn of(share: f32) -> Self {
        match share {
            share if share >= PROBLEM => Level::Much,
            share if share >= WORTH_A_LOOK => Level::Some,
            share if share >= SHOWS => Level::Little,
            _ => Level::Rest,
        }
    }

    /// The color of its figure.
    fn text(self, palette: &Palette) -> Hsla {
        match self {
            Level::Rest | Level::Little => palette.fg_muted,
            Level::Some => palette.warning,
            Level::Much => palette.danger,
        }
    }

    /// The color of its stretch of the band.
    fn band(self, palette: &Palette) -> Option<Hsla> {
        match self {
            Level::Rest => None,
            Level::Little => Some(palette.warning.opacity(0.35)),
            Level::Some => Some(palette.warning),
            Level::Much => Some(palette.danger),
        }
    }
}

/// The ones that make programs wait.
const WAITED: [Lane; 3] = [Lane::Cpu, Lane::Memory, Lane::Disk];

/// The series of what waits for a lane: some program and, where it can happen, all of them.
fn keys(lane: Lane) -> Option<(SeriesKey, Option<SeriesKey>)> {
    match lane {
        Lane::Cpu => Some((SeriesKey::CpuPressure, None)),
        Lane::Memory => Some((
            SeriesKey::MemoryPressure,
            Some(SeriesKey::MemoryFullPressure),
        )),
        Lane::Disk => Some((SeriesKey::DiskPressure, Some(SeriesKey::DiskFullPressure))),
        _ => None,
    }
}

fn stall(pressure: &Pressure, lane: Lane) -> Stall {
    match lane {
        Lane::Cpu => pressure.cpu,
        Lane::Memory => pressure.memory,
        _ => pressure.disk,
    }
}

impl AppView {
    /// How much the programs wait for a lane, for its header. A click opens the three.
    pub(super) fn waits(
        &self,
        lane: Lane,
        readings: Option<&Readings>,
        size: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let share = readings?.get(&keys(lane)?.0)?;
        let level = Level::of(share);
        if level == Level::Rest {
            return None;
        }
        let color = level.text(palette);
        let (hover, pressed) = (palette.hover, palette.pressed);
        let about = SharedString::from(about(lane));
        Some(
            h_flex()
                .id(SharedString::from(format!("waits-{}", lane.code())))
                .flex_none()
                .items_center()
                .gap(px(5.0))
                .px(px(4.0))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .text_color(color)
                .child(Icon::new(IconName::Hourglass).with_size(px((size * 0.75).min(14.0))))
                .child(
                    div()
                        .text_size(px(size))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format::percent(share, 0)),
                )
                .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
                .on_click(cx.listener(|view, _, _, cx| view.open_lane(Some(Lane::Pressure), cx))),
        )
    }

    /// The band along the bottom of the chart of a lane, over the same time.
    pub(super) fn pressure_band(
        &self,
        lane: Lane,
        axis: Axis,
        palette: &Palette,
    ) -> Option<impl IntoElement + use<>> {
        let runs = self.waiting(&keys(lane)?.0, axis, HEAT_COLUMNS);
        let worst = runs.iter().flatten().map(|(_, share)| *share);
        if Level::of(worst.fold(0.0, f32::max)) == Level::Rest {
            return None;
        }
        let palette = palette.clone();
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        for (from, to, color) in stretches(&runs, &palette) {
                            let width = bounds.size.width;
                            let stretch = Bounds::new(
                                bounds.origin + point(width * from, px(0.0)),
                                gpui_kit::size(width * (to - from), bounds.size.height),
                            );
                            window.paint_quad(fill(stretch, color));
                        }
                    });
                },
            )
            .absolute()
            .bottom_0()
            .left_0()
            .w_full()
            .h(px(PRESSURE_BAND_HEIGHT)),
        )
    }

    fn waiting(&self, key: &SeriesKey, axis: Axis, points: usize) -> Vec<Run> {
        let history = self.shown_history();
        let series = history.series(key);
        let value = |index: usize| series?.at(index);
        trace(history.times(), value, axis, points, self.max_step())
    }

    /// The worst of the three now, in words, when it is worth a look.
    pub(super) fn pressure_notice(&self) -> Option<String> {
        let pressure = self.monitor.latest.as_ref()?.pressure?;
        let share = |lane: &Lane| stall(&pressure, *lane).some[0];
        let worst = WAITED
            .into_iter()
            .max_by(|a, b| share(a).total_cmp(&share(b)))?;
        let share = share(&worst);
        (share >= WORTH_A_LOOK).then(|| {
            let share = format::percent(share, 0);
            match worst {
                Lane::Cpu => t!("pressure.cpu_notice", share = share),
                Lane::Memory => t!("pressure.memory_notice", share = share),
                _ => t!("pressure.disk_notice", share = share),
            }
            .into_owned()
        })
    }

    /// The three of them, one under the other, and their table.
    pub(super) fn pressure_lanes(
        &self,
        axis: Axis,
        readings: Option<&Readings>,
        width: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .children(
                WAITED.map(|lane| self.pressure_lane(lane, axis, readings, width, palette, cx)),
            )
            .children(self.pressure_table(palette))
    }

    fn pressure_lane(
        &self,
        lane: Lane,
        axis: Axis,
        readings: Option<&Readings>,
        width: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (some, full) = keys(lane).unwrap_or((SeriesKey::CpuPressure, None));
        let get = |key: &SeriesKey| readings.and_then(|readings| readings.get(key));
        let share = get(&some);
        let detail = match full.as_ref().map(get) {
            None => t!("pressure.cpu_some").into_owned(),
            Some(Some(all)) => t!("pressure.all", share = format::percent(all, 0)).into_owned(),
            Some(None) => String::new(),
        };
        let style = self.settings.chart_style;
        let points = points_for(style, width);
        let (main, whole) = match &full {
            Some(full) => (
                self.waiting(full, axis, points),
                self.waiting(&some, axis, points),
            ),
            None => (self.waiting(&some, axis, points), Vec::new()),
        };
        let color = palette.lane(lane);
        let plot = Plot {
            first: main,
            second: whole,
            mirrored: false,
            color,
            rule: palette.border,
            style,
        };
        let (hover, pressed) = (palette.hover, palette.pressed);
        h_flex()
            .flex_1()
            .min_h(px(PRESSURE_LANE_MIN_HEIGHT))
            .w_full()
            .border_b_1()
            .border_color(palette.border)
            .child(
                v_flex()
                    .id(SharedString::from(format!("pressure-{}", lane.code())))
                    .w(px(LANE_HEADER_WIDTH))
                    .h_full()
                    .flex_none()
                    .px(px(ROW_PADDING))
                    .pt(px(12.0))
                    .border_r_1()
                    .border_color(palette.border)
                    .overflow_hidden()
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(8.0))
                            .items_center()
                            .child(
                                Icon::new(super::lanes::lane_icon(lane))
                                    .with_size(px(LANE_ICON_SIZE))
                                    .flex_none()
                                    .text_color(color),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(title(lane)),
                            )
                            .when(lane == WAITED[0], |name| {
                                name.child(
                                    Icon::new(IconName::ChevronUp)
                                        .with_size(px(14.0))
                                        .flex_none()
                                        .text_color(palette.fg_muted),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(LANE_VALUE_SIZE_OPEN))
                            .line_height(relative(1.2))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(match share.map(Level::of) {
                                Some(level @ (Level::Some | Level::Much)) => level.text(palette),
                                _ => palette.fg,
                            })
                            .child(share.map_or_else(
                                || t!("common.dash").into_owned(),
                                |share| format::percent(share, 0),
                            )),
                    )
                    .child(
                        div()
                            .flex_none()
                            .truncate()
                            .text_size(px(TEXT_SM))
                            .text_color(palette.fg_muted)
                            .child(detail),
                    )
                    .on_click(cx.listener(|view, _, _, cx| view.open_lane(None, cx))),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .mr(px(LANE_MARGIN_RIGHT))
                    .children(self.closed(axis, false, palette))
                    .child(div().absolute().size_full().child(plot))
                    .child(
                        div()
                            .absolute()
                            .left(px(8.0))
                            .top(px(4.0))
                            .font_family(palette_mono())
                            .text_size(px(TEXT_AXIS))
                            .text_color(palette.fg_muted)
                            .child(format::percent(1.0, 0)),
                    ),
            )
    }

    /// The averages the system keeps, now.
    fn pressure_table(&self, palette: &Palette) -> Option<impl IntoElement + use<>> {
        let pressure = self.monitor.latest.as_ref()?.pressure?;
        let widths = [0.12, 0.40, 0.12, 0.12, 0.12, 0.12];
        let row = || {
            h_flex()
                .flex_none()
                .w_full()
                .h(px(PRESSURE_ROW_HEIGHT))
                .items_center()
                .text_size(px(TEXT_ROW))
        };
        let titles = [
            t!("pressure.resource"),
            t!("pressure.what"),
            t!("pressure.ten_seconds"),
            t!("pressure.one_minute"),
            t!("pressure.five_minutes"),
            t!("pressure.everything"),
        ];
        let titles = titles.into_iter().zip(widths).enumerate();
        let header = row()
            .h(px(PART_HEIGHT * 0.7))
            .text_size(px(TEXT_SM))
            .text_color(palette.fg_muted)
            .font_weight(FontWeight::MEDIUM)
            .children(titles.map(|(index, (title, width))| {
                div()
                    .w(relative(width))
                    .px(px(ROW_PADDING))
                    .truncate()
                    .when(index > 1, |cell| cell.text_right())
                    .child(title.into_owned())
            }));
        let rows = WAITED.map(|lane| {
            let stall = stall(&pressure, lane);
            let figure = |share: f32, muted: bool| {
                let color = match Level::of(share) {
                    level @ (Level::Some | Level::Much) if !muted => level.text(palette),
                    _ if muted || share < 0.005 => palette.fg_muted,
                    _ => palette.fg,
                };
                cell(true)
                    .w(relative(0.12))
                    .px(px(ROW_PADDING))
                    .text_color(color)
                    .child(format::percent(share, 0))
            };
            row()
                .border_t_1()
                .border_color(palette.border)
                .child(
                    div()
                        .w(relative(widths[0]))
                        .px(px(ROW_PADDING))
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(lane_label(lane)),
                )
                .child(
                    div()
                        .w(relative(widths[1]))
                        .px(px(ROW_PADDING))
                        .truncate()
                        .text_color(palette.fg_muted)
                        .child(about(lane)),
                )
                .children(stall.some.map(|share| figure(share, false)))
                .child(match stall.full {
                    Some(full) => figure(full[0], true),
                    None => cell(true)
                        .w(relative(0.12))
                        .px(px(ROW_PADDING))
                        .text_color(palette.fg_muted)
                        .child(t!("pressure.never").into_owned()),
                })
        });
        Some(
            v_flex()
                .flex_none()
                .w_full()
                .bg(palette.bg)
                .child(header)
                .children(rows),
        )
    }
}

/// What happens when a lane makes programs wait.
fn about(lane: Lane) -> String {
    match lane {
        Lane::Cpu => t!("pressure.cpu_about"),
        Lane::Memory => t!("pressure.memory_about"),
        _ => t!("pressure.disk_about"),
    }
    .into_owned()
}

fn title(lane: Lane) -> String {
    match lane {
        Lane::Cpu => t!("pressure.cpu"),
        Lane::Memory => t!("pressure.memory"),
        _ => t!("pressure.disk"),
    }
    .into_owned()
}

/// The stretches of the band that have a color, from 0 to 1 over the width, with the points next
/// to each other of the same color together.
fn stretches(runs: &[Run], palette: &Palette) -> Vec<(f32, f32, Hsla)> {
    let mut out: Vec<(f32, f32, Hsla)> = Vec::new();
    for run in runs {
        let mut from = run.first().map_or(0.0, |(x, _)| *x);
        for (x, share) in run {
            if let Some(color) = Level::of(*share).band(palette) {
                match out.last_mut() {
                    Some((_, to, last)) if *to == from && *last == color => *to = *x,
                    _ => out.push((from, *x, color)),
                }
            }
            from = *x;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Level, stretches};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_rest_has_no_color_and_the_same_one_goes_together() {
        let palette = telaio_ui::Palette::default_dark();
        let run = vec![(0.0, 0.0), (0.1, 0.2), (0.2, 0.3), (0.3, 0.0), (0.4, 0.5)];
        assert_eq!(
            stretches(&[run], &palette),
            vec![(0.0, 0.2, palette.warning), (0.3, 0.4, palette.danger)]
        );
    }

    #[test]
    fn the_levels_start_at_one_ten_and_forty_percent() {
        let levels = [0.0, 0.01, 0.1, 0.4].map(Level::of);
        assert_eq!(
            levels,
            [Level::Rest, Level::Little, Level::Some, Level::Much]
        );
    }
}
