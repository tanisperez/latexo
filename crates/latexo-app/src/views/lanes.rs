//! The Charts view: one lane per resource, all over the same stretch of time. The pointer reads
//! every lane at the same moment, and dragging over a stretch shows its averages.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::alerts::Metric;
use latexo_core::busiest::{Named, Resource};
use latexo_core::minutes::MINUTE;
use latexo_core::trace::{Axis, gaps, trace};
use latexo_core::units::{nice_bytes, nice_ceiling};
use latexo_core::{History, Range, SeriesKey};
use rust_i18n::t;

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::nav::Screen;
use crate::state::readings::{Moment, Readings, highest, lane_series, main_gpu};
use crate::theme::metrics::{
    CHART_LAST_DOT, CHART_LAST_RING, CHIP_VALUE_HEIGHT, LANE_HEADER_WIDTH, LANE_ICON_SIZE,
    LANE_MARGIN_RIGHT, LANE_SMALL_HEIGHT, LANE_VALUE_SIZE, LANE_VALUE_SIZE_CPU,
    LANE_VALUE_SIZE_OPEN, NETWORK_LANE_HEIGHT, OPEN_CHART_MIN_HEIGHT, RADIUS_SM, RADIUS_XS,
    ROW_PADDING, RULER_HEIGHT, TEXT_AXIS, TEXT_CHIP, TEXT_ROW, TEXT_SM,
};
use crate::theme::{LatexoColors, Palette, PaletteExt};

use super::chart::{Half, Plot, points_for, position};
use super::root::AppView;
use super::widgets::palette_mono;

/// The longest time between two samples of the last hour that is not a gap, in seconds.
const MAX_STEP: f64 = 15.0;
/// The same for the minute history.
pub(super) const MAX_STEP_MINUTES: f64 = 90.0;
/// The newest minute can be this old and still be the right edge of the chart.
const MINUTES_EDGE: f64 = 180.0;
/// The shortest stretch a drag selects, as a share of the width; less is a click.
const MIN_DRAG: f32 = 0.008;
/// From here on, the value under the pointer goes at its left.
const CHIP_FLIP: f32 = 0.88;
/// The narrowest gap with room for its text, as a share of the width.
const GAP_LABEL_MIN: f32 = 0.1;
/// How far from the top a threshold leaves room for the text of the scale, as a share of the height.
const SCALE_LABEL_ROOM: f32 = 0.22;
/// The lowest tops of the automatic scales.
const DISK_FLOOR: f64 = 1024.0 * 1024.0;
const NETWORK_FLOOR: f64 = 100.0 * 1024.0;
const POWER_FLOOR: f64 = 20.0;

/// The time an axis ends at, in the clock of each history.
#[derive(Debug, Clone, Copy)]
struct End {
    samples: f64,
    minutes: f64,
}

/// What the pointer does over the lanes.
#[derive(Default)]
pub struct LanesState {
    /// The moment under the pointer, 0 to 1 over the width.
    hover: Option<f32>,
    /// Where the drag in progress started.
    drag: Option<f32>,
    /// The stretch of time selected, in the clock of the history shown.
    selection: Option<(f64, f64)>,
    /// The lane open, with its details.
    open: Option<Lane>,
    /// Where the charts stopped, while they are paused.
    paused: Option<End>,
    /// Where the charts are in the window, measured while painting.
    area: Rc<Cell<Bounds<Pixels>>>,
}

impl LanesState {
    /// The lane open, with its details.
    pub fn open(&self) -> Option<Lane> {
        self.open
    }

    /// Whether the charts are paused.
    pub fn is_paused(&self) -> bool {
        self.paused.is_some()
    }

    /// Forgets the selection, `false` when there was none.
    pub fn clear_selection(&mut self) -> bool {
        self.drag = None;
        self.selection.take().is_some()
    }

    fn fraction(&self, position: Point<Pixels>) -> Option<f32> {
        let area = self.area.get();
        (area.size.width > px(0.0)).then(|| (position.x - area.origin.x) / area.size.width)
    }
}

/// What a chart is drawn from: a history, the stretch of it and the longest silence a line
/// crosses.
#[derive(Clone, Copy)]
pub(super) struct Source<'a> {
    history: &'a History,
    axis: Axis,
    step: f64,
}

/// The scale of a lane: the value at the top and how it is written.
struct Scale {
    max: f32,
    top: String,
    bottom: Option<String>,
}

impl AppView {
    /// The history the charts read: the samples, or the minutes for the long ranges.
    pub(super) fn shown_history(&self) -> &History {
        if self.range().is_long() {
            &self.monitor.minutes
        } else {
            &self.monitor.history
        }
    }

    fn end(&self) -> End {
        let now = crate::state::monitor::unix_now();
        let minute = self.monitor.minutes.times().back().copied();
        End {
            samples: self.monitor.history.times().back().copied().unwrap_or(0.0),
            minutes: minute
                .filter(|last| now - last < MINUTES_EDGE)
                .unwrap_or(now),
        }
    }

    /// The stretch of time the lanes show.
    pub(super) fn axis(&self) -> Axis {
        let end = self.lanes.paused.unwrap_or_else(|| self.end());
        let range = self.range();
        Axis::ending_at(
            if range.is_long() {
                end.minutes
            } else {
                end.samples
            },
            range.secs(),
        )
    }

    pub(super) fn max_step(&self) -> f64 {
        if self.range().is_long() {
            MAX_STEP_MINUTES
        } else {
            self.samples_step()
        }
    }

    fn samples_step(&self) -> f64 {
        MAX_STEP.max(self.settings.interval.secs() * 3.0)
    }

    /// The history the charts show, over `axis`.
    pub(super) fn shown(&self, axis: Axis) -> Source<'_> {
        Source {
            history: self.shown_history(),
            axis,
            step: self.max_step(),
        }
    }

    /// Opens a lane with its details, or closes the open one.
    pub fn open_lane(&mut self, lane: Option<Lane>, cx: &mut Context<Self>) {
        if self.lanes.open != lane {
            self.lanes.open = lane;
            self.update_wants();
            cx.notify();
        }
    }

    /// Closes the open lane when it has nothing to show any more, such as the energy of a laptop
    /// that was plugged in.
    pub(super) fn close_empty_lane(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.lanes.open
            && !self.shown_lanes(self.axis()).contains(&open)
        {
            self.open_lane(None, cx);
        }
    }

    /// Pauses the charts, or follows the machine again. The machine is read either way.
    pub fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        self.lanes.paused = match self.lanes.paused {
            Some(_) => None,
            None => Some(self.end()),
        };
        cx.notify();
    }

    /// The selection, as it is while it is being dragged.
    fn selection(&self, axis: Axis) -> Option<(f64, f64)> {
        if let (Some(from), Some(to)) = (self.lanes.drag, self.lanes.hover)
            && (to - from).abs() >= MIN_DRAG
        {
            return Some((axis.time_at(from.min(to)), axis.time_at(from.max(to))));
        }
        self.lanes.selection
    }

    /// The moment the headers describe: the selection, the pointer or now.
    fn readings(&self, axis: Axis) -> Option<Readings<'_>> {
        let history = self.shown_history();
        if let Some((since, until)) = self.selection(axis) {
            let indexes = history.between(since, until);
            return Some(Readings::new(history, Moment::Span(indexes)));
        }
        if let Some(hover) = self.lanes.hover {
            let index = history.nearest(axis.time_at(hover))?;
            return Some(Readings::new(history, Moment::At(index)));
        }
        let samples = &self.monitor.history;
        let index = match self.lanes.paused {
            Some(end) => samples.nearest(end.samples)?,
            None => samples.len().checked_sub(1)?,
        };
        Some(Readings::new(samples, Moment::At(index)))
    }

    /// The lanes with something to show: a resource the machine does not report is left out once
    /// that is known.
    pub(super) fn shown_lanes(&self, axis: Axis) -> Vec<Lane> {
        let history = self.shown_history();
        let samples = &self.monitor.history;
        let opening = self.monitor.opening;
        let indexes = history.between(axis.start, axis.end);
        self.settings
            .shown_lanes()
            .filter(|lane| {
                let waiting = match lane {
                    Lane::Gpu => opening.gpu,
                    Lane::Temperature | Lane::Energy => opening.sensors,
                    _ => samples.is_empty(),
                };
                let key = lane_series(history, *lane).0;
                let live = lane_series(samples, *lane).0;
                waiting
                    || samples.is_empty()
                    || samples.at(&live, samples.len().saturating_sub(1)).is_some()
                    || history.max_in(&key, indexes.clone()).is_some()
            })
            .collect()
    }

    pub(super) fn render_charts(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette();
        let axis = self.axis();
        let lanes = self.shown_lanes(axis);
        let readings = self.readings(axis);
        let width = {
            let measured = f32::from(self.lanes.area.get().size.width);
            let window = f32::from(window.viewport_size().width);
            if measured > 0.0 {
                measured
            } else {
                window - LANE_HEADER_WIDTH - LANE_MARGIN_RIGHT
            }
        };
        let area = self.lanes.area.clone();
        let selection = self.selection(axis);
        let body = v_flex()
            .id("lanes")
            .relative()
            .flex_1()
            .min_h_0()
            // The lines of the ruler, under the charts, and where the charts are.
            .child(
                overlay()
                    .child(
                        canvas(move |bounds, _, _| area.set(bounds), |_, _, _, _| ())
                            .absolute()
                            .size_full(),
                    )
                    .children(marks(self.range()).into_iter().filter_map(|(at, _)| {
                        (at > 0.0 && at < 1.0)
                            .then(|| vertical(at).w(px(1.0)).bg(palette.border.opacity(0.7)))
                    })),
            )
            .children(lanes.iter().enumerate().map(|(index, lane)| {
                self.lane(
                    *lane,
                    index == 0,
                    axis,
                    readings.as_ref(),
                    width,
                    &palette,
                    cx,
                )
            }))
            // The pointer and the selection, over every lane.
            .child(
                overlay()
                    .when_some(selection, |overlay, (since, until)| {
                        let (from, to) = (axis.fraction(since), axis.fraction(until));
                        let edge = palette.accent_text.opacity(0.6);
                        overlay.child(
                            vertical(from)
                                .w(relative(to - from))
                                .bg(palette.accent.opacity(0.14))
                                .border_x_1()
                                .border_color(edge),
                        )
                    })
                    .when_some(self.lanes.hover, |overlay, at| {
                        overlay.child(vertical(at).w(px(1.0)).bg(palette.fg.opacity(0.4)))
                    }),
            )
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                let Some(at) = view.lanes.fraction(event.position) else {
                    return;
                };
                let dragging = view.lanes.drag.is_some() && event.dragging();
                if !event.dragging() {
                    view.lanes.drag = None;
                }
                let hover = if dragging {
                    Some(at.clamp(0.0, 1.0))
                } else {
                    Some(at).filter(|at| (0.0..=1.0).contains(at))
                };
                if view.lanes.hover != hover {
                    view.lanes.hover = hover;
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|view, inside: &bool, _, cx| {
                if !inside && view.lanes.drag.is_none() && view.lanes.hover.take().is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, _, _| {
                    view.lanes.drag = view
                        .lanes
                        .fraction(event.position)
                        .filter(|at| (0.0..=1.0).contains(at));
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| view.end_drag(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    view.end_drag(cx);
                    view.lanes.hover = None;
                }),
            );
        v_flex()
            .size_full()
            .child(self.ruler(axis, &palette, cx))
            .child(body)
            .when(self.lanes.open.is_none(), |view| {
                view.children(self.busiest_row(None, axis, &palette, cx))
            })
            .into_any_element()
    }

    /// Keeps the stretch dragged over; a click without moving forgets the one there was.
    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.lanes.drag.is_some() {
            let axis = self.axis();
            let (from, to) = (self.lanes.drag.take(), self.lanes.hover);
            self.lanes.selection = match (from, to) {
                (Some(from), Some(to)) if (to - from).abs() >= MIN_DRAG => {
                    Some((axis.time_at(from.min(to)), axis.time_at(from.max(to))))
                }
                _ => None,
            };
            cx.notify();
        }
    }

    /// What moment the headers describe, in words.
    fn moment_label(&self, axis: Axis) -> String {
        if let Some((since, until)) = self.selection(axis) {
            return t!("charts.span", time = format::duration(until - since)).into_owned();
        }
        if let Some(hover) = self.lanes.hover {
            let ago = axis.end - axis.time_at(hover);
            if ago >= self.settings.interval.secs() {
                return t!("charts.ago", time = format::duration(ago)).into_owned();
            }
        }
        if self.monitor.is_starting() && !self.range().is_long() {
            t!("charts.since_now").into_owned()
        } else {
            t!("charts.now").into_owned()
        }
    }

    fn ruler(&self, axis: Axis, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let marks = marks(self.range());
        let last = marks.len().saturating_sub(1);
        let now = crate::state::monitor::unix_now();
        let alerts: Vec<f32> = self
            .monitor
            .alerts
            .events
            .iter()
            .map(|event| {
                let ago = now - event.at;
                let end = self.lanes.paused.map_or(0.0, |paused| {
                    crate::state::monitor::unix_now() - paused.minutes
                });
                axis.fraction(axis.end - ago + end)
            })
            .filter(|at| (0.0..=1.0).contains(at))
            .collect();
        let covered = alerts.iter().any(|at| *at > 0.95);
        h_flex()
            .flex_none()
            .h(px(RULER_HEIGHT))
            .border_b_1()
            .border_color(palette.border)
            .text_color(palette.fg_muted)
            .child(
                div()
                    .w(px(LANE_HEADER_WIDTH))
                    .h_full()
                    .flex_none()
                    .px(px(ROW_PADDING))
                    .flex()
                    .items_center()
                    .border_r_1()
                    .border_color(palette.border)
                    .text_size(px(TEXT_SM))
                    .child(self.moment_label(axis)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h_full()
                    .mr(px(LANE_MARGIN_RIGHT))
                    .font_family(palette_mono())
                    .text_size(px(TEXT_AXIS))
                    .children(marks.into_iter().enumerate().map(|(index, (at, label))| {
                        let mark = div().absolute().h_full().flex().items_center();
                        match index {
                            0 => mark.left(px(8.0)).child(label),
                            // An alert of right now takes its place.
                            index if index == last => {
                                mark.right_0().when(!covered, |mark| mark.child(label))
                            }
                            // Centered on its line.
                            _ => mark
                                .left(relative(at - 0.1))
                                .w(relative(0.2))
                                .justify_center()
                                .child(label),
                        }
                    }))
                    .children(alerts.into_iter().enumerate().map(|(index, at)| {
                        div()
                            .absolute()
                            .left(relative(at))
                            .top(px(3.0))
                            .ml(px(-11.0))
                            .child(
                                div()
                                    .id(("ruler-alert", index))
                                    .w(px(22.0))
                                    .h(px(21.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(RADIUS_SM))
                                    .cursor_pointer()
                                    .bg(palette.warning_subtle)
                                    .text_color(palette.warning)
                                    .hover(|style| style.opacity(0.85))
                                    .active(|style| style.opacity(0.7))
                                    .child(Icon::new(IconName::TriangleAlert).with_size(px(12.0)))
                                    .on_click(
                                        cx.listener(|view, _, _, cx| view.show(Screen::Alerts, cx)),
                                    ),
                            )
                    })),
            )
    }

    /// One lane, as wide as the window: whole, open with its details, or as a line while another
    /// one is open.
    #[allow(clippy::too_many_arguments)]
    fn lane(
        &self,
        lane: Lane,
        first: bool,
        axis: Axis,
        readings: Option<&Readings>,
        width: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.lanes.open == Some(lane);
        let small = !open && self.lanes.open.is_some();
        let value = readings.and_then(|readings| readings.value(lane));
        let waiting = value.is_none() && self.lane_is_opening(lane);
        let value = match value {
            Some(value) => self.lane_value(lane, value),
            None if waiting => String::new(),
            None => t!("common.dash").into_owned(),
        };
        let detail = readings
            .map(|readings| self.lane_detail(lane, readings))
            .unwrap_or_default();
        let (hover, pressed) = (palette.hover, palette.pressed);
        let name = h_flex()
            .w_full()
            .gap(px(8.0))
            .items_center()
            .child(
                Icon::new(lane_icon(lane))
                    .with_size(px(LANE_ICON_SIZE))
                    .flex_none()
                    .text_color(palette.lane(lane)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(lane_label(lane)),
            )
            .when(small, |name| {
                name.child(
                    div()
                        .flex_none()
                        .font_family(palette_mono())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(TEXT_ROW))
                        .child(value.clone()),
                )
            })
            .when(open, |name| {
                name.child(
                    Icon::new(IconName::ChevronUp)
                        .with_size(px(14.0))
                        .flex_none()
                        .text_color(palette.fg_muted),
                )
            });
        let header = v_flex()
            .id(lane.code())
            .w(px(LANE_HEADER_WIDTH))
            .h_full()
            .flex_none()
            .px(px(ROW_PADDING))
            .map(|header| match open {
                true => header.pt(px(12.0)),
                false => header.justify_center(),
            })
            .border_r_1()
            .border_color(palette.border)
            .overflow_hidden()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(pressed))
            .child(name)
            .when(!small && !waiting, |header| {
                let size = match (open, lane) {
                    (true, _) => LANE_VALUE_SIZE_OPEN,
                    (false, Lane::Cpu) => LANE_VALUE_SIZE_CPU,
                    _ => LANE_VALUE_SIZE,
                };
                header
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(size))
                            .line_height(relative(1.2))
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_nowrap()
                            .child(value),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_SM))
                            .line_height(px(16.0))
                            .text_color(palette.fg_muted)
                            .truncate()
                            .child(detail),
                    )
            })
            .when(open, |header| {
                header.child(self.lane_facts(lane, axis, readings, palette))
            })
            .on_click(cx.listener(move |view, _, _, cx| {
                view.open_lane((!open).then_some(lane), cx);
            }));
        let chart = h_flex()
            .w_full()
            .map(|chart| match (open, small) {
                (true, _) => chart.flex_1().min_h(px(OPEN_CHART_MIN_HEIGHT)),
                (_, true) => chart.h(px(LANE_SMALL_HEIGHT)),
                _ => chart.size_full(),
            })
            .child(header)
            .child(self.lane_chart(lane, first, small, axis, width, palette));
        v_flex()
            .map(|row| match (open, small) {
                (true, _) => row.flex_1(),
                (_, true) => row.flex_none(),
                _ => row.flex_grow(lane.weight()).flex_basis(px(0.0)),
            })
            .min_h_0()
            .overflow_hidden()
            .border_b_1()
            .border_color(palette.border)
            .child(chart)
            .when(open, |row| {
                row.children(self.lane_parts(lane, axis, readings, width, palette))
                    .children(self.busiest_row(Some(lane), axis, palette, cx))
            })
            .into_any_element()
    }

    fn lane_is_opening(&self, lane: Lane) -> bool {
        match lane {
            Lane::Gpu => self.monitor.opening.gpu,
            Lane::Temperature | Lane::Energy => self.monitor.opening.sensors,
            _ => self.monitor.latest.is_none(),
        }
    }

    /// The chart of a lane, with its scale, its gaps and the value under the pointer.
    fn lane_chart(
        &self,
        lane: Lane,
        first: bool,
        small: bool,
        axis: Axis,
        width: f32,
        palette: &Palette,
    ) -> impl IntoElement {
        let history = self.shown_history();
        let color = palette.lane(lane);
        let source = self.shown(axis);
        let scale = self.scale(lane, source);
        let mirrored = scale.bottom.is_some();
        let plot = self.plot(lane, source, scale.max, width, palette);
        // The newest value, only while the chart reaches it.
        let last = plot
            .first
            .last()
            .and_then(|run| run.last())
            .filter(|(x, _)| *x > 0.99)
            .map(|(_, value)| position(*value, if mirrored { Half::Up } else { Half::Whole }));
        let threshold = plot
            .threshold
            .map(|(value, _)| position(value, Half::Whole));
        let closed = gaps(
            history.times(),
            |index| history.at(&SeriesKey::CpuUsage, index).is_some(),
            axis,
            self.max_step(),
        );
        let label = |text: String| {
            div()
                .absolute()
                .left(px(5.0))
                .px(px(3.0))
                .rounded(px(RADIUS_XS))
                .bg(palette.bg.opacity(0.75))
                .font_family(palette_mono())
                .text_size(px(TEXT_AXIS))
                .text_color(palette.fg_muted)
                .child(text)
        };
        let chip = self.lanes.hover.and_then(|at| {
            let index = history.nearest(axis.time_at(at))?;
            let value = Readings::new(history, Moment::At(index)).value(lane)?;
            Some((at, self.lane_value(lane, value)))
        });
        div()
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .mr(px(LANE_MARGIN_RIGHT))
            .children(closed.into_iter().map(|(from, to)| {
                vertical(from)
                    .w(relative(to - from))
                    .bg(pattern_slash(palette.hover, 1.0, 8.0))
                    .when(first && to - from > GAP_LABEL_MIN, |gap| {
                        gap.flex().justify_center().pt(px(10.0)).child(
                            div()
                                .text_size(px(TEXT_SM))
                                .text_color(palette.fg_muted)
                                .child(t!("charts.closed").into_owned()),
                        )
                    })
            }))
            .child(div().absolute().size_full().child(plot))
            // A threshold close to the top would cross it.
            .when(
                !small && threshold.is_none_or(|at| at > SCALE_LABEL_ROOM),
                |chart| chart.child(label(scale.top).top(px(4.0))),
            )
            .children(
                scale
                    .bottom
                    .filter(|_| !small)
                    .map(|text| label(text).bottom(px(4.0))),
            )
            .when_some(threshold.filter(|_| !small), |chart, at| {
                let value = self.warning_temperature().unwrap_or_default();
                chart.child(
                    div()
                        .absolute()
                        .right(px(16.0))
                        .top(relative(at))
                        .mt(px(-8.0))
                        .px(px(6.0))
                        .h(px(16.0))
                        .flex()
                        .items_center()
                        .bg(palette.bg)
                        .font_family(palette_mono())
                        .text_size(px(TEXT_AXIS))
                        .text_color(palette.warning)
                        .child(
                            t!(
                                "charts.warning",
                                value = format::temperature(
                                    value,
                                    self.settings.temperature_unit.into()
                                )
                            )
                            .into_owned(),
                        ),
                )
            })
            .when_some(last.filter(|_| !small), |chart, at| {
                let side = CHART_LAST_DOT + 2.0 * CHART_LAST_RING;
                chart.child(
                    div()
                        .absolute()
                        .right(px(-side / 2.0))
                        .top(relative(at))
                        .mt(px(-side / 2.0))
                        .size(px(side))
                        .rounded_full()
                        .border(px(CHART_LAST_RING))
                        .border_color(palette.bg)
                        .bg(color),
                )
            })
            .when(self.lane_is_opening(lane), |chart| {
                chart.child(
                    div()
                        .absolute()
                        .right(px(8.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .text_size(px(TEXT_SM))
                        .text_color(palette.fg_muted)
                        .child(match lane {
                            Lane::Gpu => t!("charts.finding_gpu").into_owned(),
                            Lane::Temperature | Lane::Energy => {
                                t!("charts.reading_sensors").into_owned()
                            }
                            _ => String::new(),
                        }),
                )
            })
            .when_some(chip, |chart, (at, value)| {
                let chip = div()
                    .absolute()
                    .top(px(6.0))
                    .h(px(CHIP_VALUE_HEIGHT))
                    .px(px(6.0))
                    .flex()
                    .items_center()
                    .rounded(px(RADIUS_SM))
                    .bg(palette.overlay)
                    .border_1()
                    .border_color(palette.border_strong)
                    .font_family(palette_mono())
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(TEXT_CHIP))
                    .whitespace_nowrap()
                    .child(value);
                chart.child(if at > CHIP_FLIP {
                    chip.right(relative(1.0 - at)).mr(px(10.0))
                } else {
                    chip.left(relative(at)).ml(px(10.0))
                })
            })
    }

    /// The chart of a lane over `axis`, as tall as `max`.
    fn plot(&self, lane: Lane, source: Source, max: f32, width: f32, palette: &Palette) -> Plot {
        let (main, other) = lane_series(source.history, lane);
        let mirrored = matches!(lane, Lane::Disk | Lane::Network);
        let color = palette.lane(lane);
        let plot = self.series_plot(
            &main,
            other.as_ref(),
            mirrored,
            max,
            source,
            width,
            color,
            palette,
        );
        Plot {
            threshold: (lane == Lane::Temperature)
                .then(|| self.warning_temperature())
                .flatten()
                .map(|celsius| (celsius / max, palette.warning)),
            ..plot
        }
    }

    /// The chart of one series, or of two: the second mirrored under the first, or stacked on it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn series_plot(
        &self,
        main: &SeriesKey,
        other: Option<&SeriesKey>,
        mirrored: bool,
        max: f32,
        source: Source,
        width: f32,
        color: Hsla,
        palette: &Palette,
    ) -> Plot {
        let Source {
            history,
            axis,
            step,
        } = source;
        let style = self.settings.chart_style;
        let points = points_for(style, width);
        let main = history.series(main);
        let other = other.and_then(|key| history.series(key));
        let first = |index: usize| Some(main?.at(index)? / max);
        let second = |index: usize| {
            let value = other?.at(index)? / max;
            Some(if mirrored {
                value
            } else {
                value + first(index)?
            })
        };
        Plot {
            first: trace(history.times(), first, axis, points, step),
            second: if other.is_some() {
                trace(history.times(), second, axis, points, step)
            } else {
                Vec::new()
            },
            mirrored: mirrored && other.is_some(),
            color,
            rule: palette.border,
            style,
            threshold: None,
        }
    }

    /// The network lane as it is now, over the Connections view.
    pub(super) fn network_lane(&self, window: &Window, palette: &Palette) -> impl IntoElement {
        let axis = self.axis();
        let readings = self.readings(axis);
        let value = readings.as_ref().and_then(|r| r.value(Lane::Network));
        let detail = readings.map(|r| self.lane_detail(Lane::Network, &r));
        let width = f32::from(window.viewport_size().width) - LANE_HEADER_WIDTH - LANE_MARGIN_RIGHT;
        h_flex()
            .flex_none()
            .h(px(NETWORK_LANE_HEIGHT))
            .border_b_1()
            .border_color(palette.border)
            .child(
                v_flex()
                    .w(px(LANE_HEADER_WIDTH))
                    .h_full()
                    .flex_none()
                    .justify_center()
                    .px(px(ROW_PADDING))
                    .border_r_1()
                    .border_color(palette.border)
                    .child(
                        h_flex()
                            .gap(px(8.0))
                            .items_center()
                            .font_weight(FontWeight::MEDIUM)
                            .child(
                                Icon::new(lane_icon(Lane::Network))
                                    .with_size(px(LANE_ICON_SIZE))
                                    .text_color(palette.lane(Lane::Network)),
                            )
                            .child(lane_label(Lane::Network)),
                    )
                    .child(
                        div()
                            .text_size(px(LANE_VALUE_SIZE))
                            .line_height(relative(1.2))
                            .font_weight(FontWeight::SEMIBOLD)
                            .children(value.map(|value| self.lane_value(Lane::Network, value))),
                    )
                    .child(
                        div()
                            .text_size(px(TEXT_SM))
                            .text_color(palette.fg_muted)
                            .truncate()
                            .children(detail),
                    ),
            )
            .child(self.lane_chart(Lane::Network, false, false, axis, width, palette))
    }

    /// The range that reaches back to the Unix time `since`: the one shown if it does, or the
    /// shortest. `None` when nothing that old is kept.
    pub(super) fn moment_range(&self, since: f64) -> Option<Range> {
        let ago = crate::state::monitor::unix_now() - since;
        let samples = self.monitor.history.times();
        let run = match (samples.front(), samples.back()) {
            (Some(first), Some(last)) => last - first,
            _ => 0.0,
        };
        let last_minute = self.monitor.minutes.times().back().copied();
        let reaches = |range: &Range| {
            range.secs() >= ago
                && match range.is_long() {
                    // The minute in progress is not in it yet.
                    true => {
                        self.settings.history_keep.allows(*range)
                            && last_minute.is_some_and(|last| since < last + MINUTE)
                    }
                    // The samples are the ones of this run.
                    false => run + MAX_STEP >= ago,
                }
        };
        Some(self.range())
            .into_iter()
            .chain(Range::ALL)
            .find(reaches)
    }

    /// Shows the charts with the stretch between two Unix times selected.
    pub(super) fn show_moment(
        &mut self,
        since: f64,
        until: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(range) = self.moment_range(since) else {
            return;
        };
        self.show(Screen::Charts, cx);
        if self.range() != range {
            self.change(window, cx, |settings| settings.range = range.into());
        }
        // Wide enough to be seen.
        let until = until.max(since + range.secs() * 0.01);
        let end = self.monitor.history.times().back().copied();
        let clock = match (range.is_long(), end) {
            (false, Some(end)) => end - crate::state::monitor::unix_now(),
            _ => 0.0,
        };
        self.lanes.paused = None;
        self.lanes.selection = Some((since + clock, until + clock));
        cx.notify();
    }

    /// Forgets the pointer and the selection, when the charts are left.
    pub(super) fn leave_charts(&mut self) {
        self.lanes.hover = None;
        self.lanes.clear_selection();
    }

    /// A small chart of a lane over the last 5 minutes, for the tray flyout and the pill.
    pub(super) fn small_plot(&self, lane: Lane, width: f32, palette: &Palette) -> Plot {
        let history = &self.monitor.history;
        let end = history.times().back().copied().unwrap_or(0.0);
        let source = Source {
            history,
            axis: Axis::ending_at(end, Range::FiveMinutes.secs()),
            step: self.samples_step(),
        };
        let max = self.scale(lane, source).max;
        Plot {
            threshold: None,
            ..self.plot(lane, source, max, width, palette)
        }
    }

    /// The temperature the alert rules warn at, °C.
    fn warning_temperature(&self) -> Option<f32> {
        self.settings
            .alerts
            .iter()
            .find(|rule| rule.enabled && !rule.below && rule.metric == Metric::CpuTemperature)
            .map(|rule| rule.threshold)
    }

    /// The scale of a lane over what `axis` shows.
    fn scale(&self, lane: Lane, source: Source) -> Scale {
        let Source { history, axis, .. } = source;
        let shown = history.between(axis.start, axis.end);
        let peak = |key: &SeriesKey| f64::from(history.max_in(key, shown.clone()).unwrap_or(0.0));
        let plain = |max: f32, top: String| Scale {
            max,
            top,
            bottom: None,
        };
        match lane {
            Lane::Cpu | Lane::Gpu => plain(1.0, format::percent(1.0, 0)),
            Lane::Memory => match self.memory_total() {
                Some(total) => plain(total as f32, format::bytes_round(total)),
                None => plain(1.0, String::new()),
            },
            Lane::Disk => {
                let max = peak(&SeriesKey::DiskRead).max(peak(&SeriesKey::DiskWrite));
                let max = nice_bytes(max, DISK_FLOOR);
                Scale {
                    max: max as f32,
                    top: t!("charts.read", max = format::rate_round(max)).into_owned(),
                    bottom: Some(t!("charts.write").into_owned()),
                }
            }
            Lane::Network => {
                let max = peak(&SeriesKey::NetReceived).max(peak(&SeriesKey::NetSent));
                let max = nice_bytes(max, NETWORK_FLOOR);
                Scale {
                    max: max as f32,
                    top: t!("charts.download", max = format::rate_round(max)).into_owned(),
                    bottom: Some(t!("charts.upload").into_owned()),
                }
            }
            Lane::Temperature => {
                let peak = peak(&lane_series(history, lane).0) as f32;
                let max = if peak > 100.0 { 120.0 } else { 100.0 };
                plain(
                    max,
                    format::temperature(max, self.settings.temperature_unit.into()),
                )
            }
            Lane::Energy => {
                let max = nice_ceiling(peak(&SeriesKey::PowerTotal), POWER_FLOOR) as f32;
                plain(max, format::watts(max))
            }
        }
    }

    fn memory_total(&self) -> Option<u64> {
        let latest = self.monitor.latest.as_deref();
        latest.map(|sample| sample.memory.total)
    }

    /// The value of a lane in big, with its unit.
    fn lane_value(&self, lane: Lane, value: f32) -> String {
        match lane {
            Lane::Cpu | Lane::Gpu => format::percent(value, 0),
            Lane::Memory => format::bytes(value as u64),
            Lane::Disk | Lane::Network => format::rate(f64::from(value)),
            Lane::Temperature => format::temperature(value, self.settings.temperature_unit.into()),
            Lane::Energy => format::watts(value),
        }
    }

    /// The line under the value: what it is made of, or the highest value of the selection.
    fn lane_detail(&self, lane: Lane, readings: &Readings) -> String {
        if let Some(highest) = readings.highest(lane) {
            return t!("charts.span_detail", max = self.lane_value(lane, highest)).into_owned();
        }
        let sample = self.monitor.latest.as_deref();
        match lane {
            Lane::Cpu => match (
                readings.get(&SeriesKey::CpuUser),
                readings.get(&SeriesKey::CpuSystem),
            ) {
                (Some(user), Some(system)) => t!(
                    "charts.cpu_detail",
                    user = format::percent(user, 0),
                    system = format::percent(system, 0)
                )
                .into_owned(),
                _ => String::new(),
            },
            Lane::Memory => {
                let total = self.memory_total().unwrap_or(0);
                let used = readings.get(&SeriesKey::MemoryUsed).unwrap_or(0.0);
                let cached = readings.get(&SeriesKey::MemoryCached).unwrap_or(0.0);
                t!(
                    "charts.memory_detail",
                    share = format::percent(used / total.max(1) as f32, 0),
                    total = format::bytes_round(total),
                    cached = format::bytes(cached as u64)
                )
                .into_owned()
            }
            Lane::Gpu => sample
                .and_then(|sample| sample.gpus.get(main_gpu(&self.monitor.history)))
                .map(|gpu| gpu.name.clone())
                .unwrap_or_default(),
            Lane::Disk => {
                let rate = |key| format::rate(f64::from(readings.get(key).unwrap_or(0.0)));
                t!(
                    "charts.disk_detail",
                    read = rate(&SeriesKey::DiskRead),
                    write = rate(&SeriesKey::DiskWrite)
                )
                .into_owned()
            }
            Lane::Network => {
                let rate = |key| format::rate(f64::from(readings.get(key).unwrap_or(0.0)));
                t!(
                    "charts.network_detail",
                    down = rate(&SeriesKey::NetReceived),
                    up = rate(&SeriesKey::NetSent)
                )
                .into_owned()
            }
            Lane::Temperature => {
                let source = match lane_series(&self.monitor.history, lane).0 {
                    SeriesKey::Sensor(label) => label,
                    _ => t!("lane.cpu").into_owned(),
                };
                let fan = sample
                    .and_then(|sample| sample.fans.iter().max_by_key(|fan| fan.rpm))
                    .and_then(|fan| readings.get(&SeriesKey::Fan(fan.label.clone())));
                match fan {
                    Some(rpm) => t!(
                        "charts.fan_detail",
                        source = source,
                        rpm = format::rpm(rpm.max(0.0) as u32)
                    )
                    .into_owned(),
                    None => source,
                }
            }
            Lane::Energy => {
                let wh = self.monitor.energy.today_wh;
                let price = f64::from(self.settings.energy_price);
                t!(
                    "charts.energy_detail",
                    energy = format::energy(wh),
                    cost = format::money(
                        latexo_core::energy::cost(wh, price),
                        &self.settings.currency
                    )
                )
                .into_owned()
            }
        }
    }

    /// The most active processes of the moment the headers describe, and how to call them.
    pub(super) fn busiest_processes(&self, resource: Resource, axis: Axis) -> (String, Vec<Named>) {
        let long = self.range().is_long();
        let (busiest, reach) = if long {
            (&self.monitor.busiest_minutes, MAX_STEP_MINUTES)
        } else {
            (&self.monitor.busiest, MAX_STEP)
        };
        if let Some((since, until)) = self.selection(axis) {
            return (
                t!("charts.busiest_span").into_owned(),
                busiest.between(resource, since, until, reach),
            );
        }
        if let Some(hover) = self.lanes.hover {
            let time = axis.time_at(hover);
            if axis.end - time >= self.settings.interval.secs() {
                return (
                    t!("charts.busiest_then").into_owned(),
                    busiest.between(resource, time, time, reach),
                );
            }
        }
        let now = match self.lanes.paused {
            Some(end) => end.samples,
            None => self.end().samples,
        };
        (
            t!("charts.busiest_now").into_owned(),
            self.monitor.busiest.between(resource, now, now, MAX_STEP),
        )
    }

    /// The highest value of a series in the time shown.
    pub(super) fn peak(&self, key: &SeriesKey, axis: Axis) -> f32 {
        let history = self.shown_history();
        let indexes = history.between(axis.start, axis.end);
        history.max_in(key, indexes).unwrap_or(0.0)
    }

    /// The highest value of a lane in the time shown.
    pub(super) fn lane_peak(&self, lane: Lane, axis: Axis) -> Option<f32> {
        let history = self.shown_history();
        highest(history, lane, history.between(axis.start, axis.end))
    }

    /// The newest value of each lane the machine reports, for the tray flyout.
    pub(super) fn lane_values(&self) -> Vec<(Lane, String)> {
        let samples = &self.monitor.history;
        let Some(index) = samples.len().checked_sub(1) else {
            return Vec::new();
        };
        let now = Readings::new(samples, Moment::At(index));
        self.settings
            .shown_lanes()
            .filter_map(|lane| Some((lane, self.lane_value(lane, now.value(lane)?))))
            .collect()
    }
}

/// The part of the lanes the charts take, over all of them.
fn overlay() -> Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(LANE_HEADER_WIDTH))
        .right(px(LANE_MARGIN_RIGHT))
}

/// Something as tall as its parent, at `at` of its width.
fn vertical(at: f32) -> Div {
    div().absolute().top_0().bottom_0().left(relative(at))
}

/// The marks of the ruler: where they go and their text.
pub(super) fn marks(range: Range) -> Vec<(f32, String)> {
    let hour = 60.0 * MINUTE;
    let day = 24.0 * hour;
    let ago: &[f64] = match range {
        Range::OneMinute => &[60.0, 45.0, 30.0, 15.0],
        Range::FiveMinutes => &[300.0, 240.0, 180.0, 120.0, 60.0],
        Range::FifteenMinutes => &[900.0, 600.0, 300.0],
        Range::OneHour => &[3600.0, 2700.0, 1800.0, 900.0],
        Range::SixHours => &[21600.0, 14400.0, 7200.0],
        Range::Day => &[86400.0, 64800.0, 43200.0, 21600.0],
        Range::Week => &[
            604800.0, 518400.0, 432000.0, 345600.0, 259200.0, 172800.0, 86400.0,
        ],
    };
    ago.iter()
        .map(|secs| {
            let text = if *secs >= day && range == Range::Week {
                t!("charts.mark_days", value = secs / day)
            } else if *secs >= hour {
                t!("charts.mark_hours", value = secs / hour)
            } else if *secs >= MINUTE {
                t!("charts.mark_minutes", value = secs / MINUTE)
            } else {
                t!("charts.mark_seconds", value = secs)
            };
            ((1.0 - secs / range.secs()) as f32, text.into_owned())
        })
        .chain([(1.0, t!("charts.mark_now").into_owned())])
        .collect()
}

/// The icon of a lane.
pub fn lane_icon(lane: Lane) -> IconName {
    match lane {
        Lane::Cpu => IconName::Cpu,
        Lane::Memory => IconName::MemoryStick,
        Lane::Gpu => IconName::Box,
        Lane::Disk => IconName::HardDrive,
        Lane::Network => IconName::ArrowDownUp,
        Lane::Temperature => IconName::Thermometer,
        Lane::Energy => IconName::Zap,
    }
}

/// The name of a lane.
pub fn lane_label(lane: Lane) -> String {
    match lane {
        Lane::Cpu => t!("lane.cpu"),
        Lane::Memory => t!("lane.memory"),
        Lane::Gpu => t!("lane.gpu"),
        Lane::Disk => t!("lane.disk"),
        Lane::Network => t!("lane.network"),
        Lane::Temperature => t!("lane.temperature"),
        Lane::Energy => t!("lane.energy"),
    }
    .into_owned()
}

#[cfg(test)]
mod tests {
    use super::marks;
    use latexo_core::Range;

    #[test]
    fn the_ruler_goes_from_the_start_of_the_range_to_now() {
        for range in Range::ALL {
            let marks = marks(range);
            assert_eq!(marks.first().map(|(at, _)| *at), Some(0.0), "{range:?}");
            assert_eq!(marks.last().map(|(at, _)| *at), Some(1.0), "{range:?}");
            assert!(marks.windows(2).all(|pair| pair[0].0 < pair[1].0));
        }
    }
}
