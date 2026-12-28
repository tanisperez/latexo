//! The Charts view: every resource over the same stretch of time, on the dashboard or, with one of
//! them open, as lanes. The pointer reads every chart at the same moment, and dragging over a
//! stretch shows its averages.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::busiest::{Named, Resource};
use latexo_core::minutes::MINUTE;
use latexo_core::trace::{Axis, gaps, trace};
use latexo_core::units::{nice_bytes, share_ceiling};
use latexo_core::{History, Range, SeriesKey};
use rust_i18n::t;

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::readings::{Moment, Readings, highest, lane_series, main_gpu};
use crate::theme::metrics::{
    CHART_LABEL_HEIGHT, CHART_LAST_DOT, CHART_LAST_RING, CHART_TWO_LABELS_HEIGHT,
    CHIP_VALUE_HEIGHT, LANE_HEADER_WIDTH, LANE_ICON_SIZE, LANE_MARGIN_RIGHT, LANE_SMALL_HEIGHT,
    LANE_VALUE_SIZE, LANE_VALUE_SIZE_OPEN, NETWORK_LANE_HEIGHT, OPEN_CHART_MIN_HEIGHT,
    PRESSURE_BAND_HEIGHT, RADIUS_SM, RADIUS_XS, ROW_PADDING, RULER_HEIGHT, TEXT_AXIS, TEXT_CHIP,
    TEXT_ROW, TEXT_SM,
};
use crate::theme::{LatexoColors, Palette, PaletteExt};

use super::chart::{Half, Plot, points_for, position};
use super::network::TrafficColumn;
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
/// How far from the pointer a point of the line still is the one under it.
const DOT_REACH: f32 = 0.02;
/// The narrowest gap with room for its text, as a share of the width.
const GAP_LABEL_MIN: f32 = 0.1;
/// The lowest tops of the automatic scales.
const DISK_FLOOR: f64 = 1024.0 * 1024.0;
const NETWORK_FLOOR: f64 = 100.0 * 1024.0;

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
    /// Where the drag in progress started, and the chart it goes over.
    drag: Option<(f32, Bounds<Pixels>)>,
    /// The stretch of time selected, in the clock of the history shown.
    selection: Option<(f64, f64)>,
    /// The lane open, with its details.
    open: Option<Lane>,
    /// Where the charts stopped, while they are paused.
    paused: Option<End>,
    /// Where the lanes are in the window with one open, measured while painting.
    area: Area,
    /// Where the chart of each lane is on the dashboard, in the order of `Lane::ALL`.
    areas: [Area; Lane::ALL.len()],
    /// Whether the most active programs are the ones that use most memory.
    pub(super) by_memory: bool,
    /// Where the most active programs are.
    pub(super) programs: Area,
    /// Whether the height of the processor is being changed.
    pub(super) resizing: bool,
    /// The scroll of the disks.
    pub(super) disks: ScrollHandle,
    /// The scroll of the programs that use the network, and what they are sorted by.
    pub(super) traffic: ScrollHandle,
    pub(super) traffic_by: TrafficColumn,
}

/// A part of the window, measured while painting.
pub(super) type Area = Rc<Cell<Bounds<Pixels>>>;

/// How a chart is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    /// A line of a lane, while another one is open.
    Thin,
    /// A whole lane.
    Lane,
    /// A block of the dashboard, with its values over it.
    Block,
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

    /// Where the chart of a lane is on the dashboard.
    pub(super) fn area_of(&self, lane: Lane) -> Area {
        self.areas[lane as usize].clone()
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

    /// Closes the open lane when it has nothing to show any more.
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
        if let (Some((from, _)), Some(to)) = (self.lanes.drag, self.lanes.hover)
            && (to - from).abs() >= MIN_DRAG
        {
            return Some((axis.time_at(from.min(to)), axis.time_at(from.max(to))));
        }
        self.lanes.selection
    }

    /// The moment the headers describe: the selection, the pointer or now.
    pub(super) fn readings(&self, axis: Axis) -> Option<Readings<'_>> {
        let history = self.shown_history();
        if let Some((since, until)) = self.selection(axis) {
            let indexes = history.between(since, until);
            return Some(Readings::new(history, Moment::Span(indexes)));
        }
        if let Some(hover) = self.lanes.hover {
            let read = history.read_at(axis.time_at(hover), self.max_step());
            let moment = read.map_or(Moment::Missing, Moment::At);
            return Some(Readings::new(history, moment));
        }
        let samples = &self.monitor.history;
        let index = match self.lanes.paused {
            Some(end) => samples.nearest(end.samples)?,
            None => samples.len().checked_sub(1)?,
        };
        Some(Readings::new(samples, Moment::At(index)))
    }

    /// The lanes in sight: the ones always shown, and the open one after them.
    pub(super) fn shown_lanes(&self, axis: Axis) -> Vec<Lane> {
        let mut lanes = self.reported(&Lane::ALL, axis);
        lanes.retain(|lane| Lane::SHOWN.contains(lane) || self.lanes.open == Some(*lane));
        lanes
    }

    /// The ones of `lanes` with something to show: a resource the machine does not report is left
    /// out once that is known.
    pub(super) fn reported(&self, lanes: &[Lane], axis: Axis) -> Vec<Lane> {
        let history = self.shown_history();
        let samples = &self.monitor.history;
        let opening = self.monitor.opening;
        let indexes = history.between(axis.start, axis.end);
        lanes
            .iter()
            .copied()
            .filter(|lane| {
                let waiting = match lane {
                    Lane::Gpu => opening.gpu,
                    Lane::Temperature => opening.sensors,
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

    /// The chart at a place of the window: the whole width of the lanes, or a block.
    fn chart_at(&self, position: Point<Pixels>) -> Option<Bounds<Pixels>> {
        if self.lanes.open.is_some() {
            let area = self.lanes.area.get();
            return (area.size.width > px(0.0)).then_some(area);
        }
        self.shown_lanes(self.axis())
            .into_iter()
            .map(|lane| self.lanes.areas[lane as usize].get())
            .find(|area| area.contains(&position))
    }

    pub(super) fn render_charts(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match self.lanes.open {
            Some(open) => self.render_lanes(open, window, cx).into_any_element(),
            None => self.render_dashboard(window, cx).into_any_element(),
        }
    }

    /// The lanes, with one open and the others as lines.
    fn render_lanes(
        &self,
        open: Lane,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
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
        let body = v_flex()
            .id("lanes")
            .relative()
            .flex_1()
            .min_h_0()
            // The lines of the ruler, under the charts, and where the charts are.
            .child(self.ruler_lines(self.lanes.area.clone(), LANE_HEADER_WIDTH, &palette))
            .children(lanes.iter().enumerate().map(|(index, lane)| {
                if *lane == Lane::Pressure {
                    let lanes = self.pressure_lanes(axis, readings.as_ref(), width, &palette, cx);
                    return lanes.into_any_element();
                }
                self.lane(
                    *lane,
                    *lane == open,
                    index == 0,
                    axis,
                    readings.as_ref(),
                    width,
                    &palette,
                    cx,
                )
            }))
            // The pointer and the selection, over every lane.
            .child(self.pointer(axis, LANE_HEADER_WIDTH, &palette));
        v_flex()
            .size_full()
            .child(self.ruler(axis, &palette))
            .child(self.follow_pointer(body, cx))
    }

    /// The lines of the ruler under the charts, from `left` on, and where they are.
    pub(super) fn ruler_lines(
        &self,
        area: Area,
        left: f32,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        overlay(left)
            .child(
                canvas(move |bounds, _, _| area.set(bounds), |_, _, _, _| ())
                    .absolute()
                    .size_full(),
            )
            .children(marks(self.range()).into_iter().filter_map(|(at, _)| {
                (at > 0.0 && at < 1.0)
                    .then(|| vertical(at).w(px(1.0)).bg(palette.border.opacity(0.7)))
            }))
    }

    /// The pointer and the selection over the charts, from `left` on.
    pub(super) fn pointer(
        &self,
        axis: Axis,
        left: f32,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        overlay(left)
            .when_some(self.selection(axis), |overlay, (since, until)| {
                let (from, to) = (axis.fraction(since), axis.fraction(until));
                let edge = palette.accent_text.opacity(0.6);
                overlay.overflow_hidden().child(
                    vertical(from)
                        .w(relative(to - from))
                        .bg(palette.accent.opacity(0.14))
                        .border_x_1()
                        .border_color(edge),
                )
            })
            .when_some(self.lanes.hover, |overlay, at| {
                overlay.child(vertical(at).w(px(1.0)).bg(palette.fg.opacity(0.4)))
            })
    }

    /// Makes `charts` read the moment under the pointer and select what is dragged over.
    pub(super) fn follow_pointer(
        &self,
        charts: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        charts
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                if !event.dragging() {
                    view.lanes.drag = None;
                }
                let hover = match view.lanes.drag {
                    _ if view.lanes.resizing => None,
                    Some((_, area)) => Some(fraction(area, event.position).clamp(0.0, 1.0)),
                    None => view
                        .chart_at(event.position)
                        .map(|area| fraction(area, event.position))
                        .filter(|at| (0.0..=1.0).contains(at)),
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
                        .chart_at(event.position)
                        .map(|area| (fraction(area, event.position), area))
                        .filter(|(at, _)| (0.0..=1.0).contains(at));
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
            )
    }

    /// Keeps the stretch dragged over; a click without moving forgets the one there was.
    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.lanes.drag.is_some() {
            let axis = self.axis();
            let (from, to) = (self.lanes.drag.take(), self.lanes.hover);
            self.lanes.selection = match (from, to) {
                (Some((from, _)), Some(to)) if (to - from).abs() >= MIN_DRAG => {
                    Some((axis.time_at(from.min(to)), axis.time_at(from.max(to))))
                }
                _ => None,
            };
            cx.notify();
        }
    }

    /// Whether the values are the ones of now, not of the pointer, a selection or a pause.
    pub(super) fn reads_now(&self, axis: Axis) -> bool {
        self.lanes.paused.is_none() && self.moment_at(axis).is_none()
    }

    /// Where the moment read is over the width, `None` for the newest one.
    pub(super) fn moment_at(&self, axis: Axis) -> Option<f32> {
        if let Some((since, until)) = self.selection(axis) {
            let middle = axis.fraction((since + until) / 2.0);
            return Some(middle).filter(|at| (0.0..=1.0).contains(at));
        }
        self.lanes
            .hover
            .filter(|at| axis.end - axis.time_at(*at) >= self.settings.interval.secs())
    }

    /// What moment the headers describe, in words.
    pub(super) fn moment_label(&self, axis: Axis) -> String {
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

    fn ruler(&self, axis: Axis, palette: &Palette) -> impl IntoElement {
        let marks = marks(self.range());
        let last = marks.len().saturating_sub(1);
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
                            index if index == last => mark.right_0().child(label),
                            // Centered on its line.
                            _ => mark
                                .left(relative(at - 0.1))
                                .w(relative(0.2))
                                .justify_center()
                                .child(label),
                        }
                    })),
            )
    }

    /// One lane, as wide as the window: open with its details, or as a line while another one is.
    #[allow(clippy::too_many_arguments)]
    fn lane(
        &self,
        lane: Lane,
        open: bool,
        first: bool,
        axis: Axis,
        readings: Option<&Readings>,
        width: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
            .when(!open, |name| {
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
            .when(open && !waiting, |header| {
                header
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(LANE_VALUE_SIZE_OPEN))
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
        let look = if open { Look::Lane } else { Look::Thin };
        let chart = h_flex()
            .w_full()
            .map(|chart| match open {
                true => chart.flex_1().min_h(px(OPEN_CHART_MIN_HEIGHT)),
                false => chart.h(px(LANE_SMALL_HEIGHT)),
            })
            .child(header)
            .child(self.lane_chart(lane, first, look, axis, width, palette));
        v_flex()
            .map(|row| match open {
                true => row.flex_1(),
                false => row.flex_none(),
            })
            .min_h_0()
            .overflow_hidden()
            .border_b_1()
            .border_color(palette.border)
            .child(chart)
            .when(open, |row| {
                row.children(self.lane_parts(lane, axis, readings, width, palette, cx))
                    .children(self.busiest_row(lane, axis, palette, cx))
            })
            .into_any_element()
    }

    pub(super) fn lane_is_opening(&self, lane: Lane) -> bool {
        match lane {
            Lane::Gpu => self.monitor.opening.gpu,
            Lane::Temperature => self.monitor.opening.sensors,
            _ => self.monitor.latest.is_none(),
        }
    }

    /// The chart of a lane, with its scale, its gaps and the value under the pointer.
    pub(super) fn lane_chart(
        &self,
        lane: Lane,
        first: bool,
        look: Look,
        axis: Axis,
        width: f32,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let small = look == Look::Thin;
        let history = self.shown_history();
        let color = palette.lane(lane);
        let source = self.shown(axis);
        let mut scale = self.scale(lane, source);
        let mut both = String::new();
        if look == Look::Block && matches!(lane, Lane::Cpu | Lane::Gpu) {
            scale.max = self.share_top(lane, axis);
            scale.top = format::percent(scale.max, 0);
        }
        // The small block of the disk has no room for its rates next to its name.
        let rates = self.readings(axis).filter(|rates| !rates.is_missing());
        if let Some(rates) = rates.filter(|_| look == Look::Block && lane == Lane::Disk) {
            let rate = |key| format::rate(f64::from(rates.get(key).unwrap_or(0.0)));
            let read = rate(&SeriesKey::DiskRead);
            let written = rate(&SeriesKey::DiskWrite);
            scale.top = t!("charts.reading_at", rate = read).into_owned();
            scale.bottom = Some(t!("charts.writing_at", rate = written).into_owned());
            both = t!("charts.disk_detail", read = read, write = written).into_owned();
        }
        let mirrored = scale.bottom.is_some();
        // A low chart has room for one line of text, or for none.
        let height = f32::from(self.lanes.area_of(lane).get().size.height);
        if look == Look::Block && mirrored && height > 0.0 && height < CHART_TWO_LABELS_HEIGHT {
            scale.bottom = None;
            scale.top = both;
        }
        let labels = height <= 0.0 || height >= CHART_LABEL_HEIGHT;
        let plot = self.plot(lane, source, scale.max, width, palette);
        let dot = match self.lanes.hover.filter(|_| look == Look::Block) {
            // The point under the pointer.
            Some(at) => plot
                .first
                .iter()
                .flatten()
                .min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))
                .filter(|(x, _)| (x - at).abs() < DOT_REACH)
                .map(|(_, value)| (at, *value)),
            // The newest value, only while the chart reaches it.
            None => plot
                .first
                .last()
                .and_then(|run| run.last())
                .filter(|(x, _)| *x > 0.99)
                .map(|(_, value)| (1.0, *value)),
        }
        .map(|(x, value)| {
            let half = if mirrored { Half::Up } else { Half::Whole };
            (x, position(value, half))
        });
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
        let chip = self.lanes.hover.filter(|_| look != Look::Block);
        let chip = chip.and_then(|at| {
            let index = history.read_at(axis.time_at(at), self.max_step())?;
            let value = Readings::new(history, Moment::At(index)).value(lane)?;
            Some((at, self.lane_value(lane, value)))
        });
        div()
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .mr(px(LANE_MARGIN_RIGHT))
            .children(self.closed(axis, first, palette))
            .child(div().absolute().size_full().child(plot))
            // The one of the processor on the dashboard is a button.
            .when(
                !small
                    && labels
                    && !scale.top.is_empty()
                    && (look, lane) != (Look::Block, Lane::Cpu),
                |chart| chart.child(label(scale.top).top(px(4.0))),
            )
            .children(
                scale
                    .bottom
                    .filter(|_| !small)
                    .map(|text| label(text).bottom(px(4.0 + PRESSURE_BAND_HEIGHT))),
            )
            .when(look == Look::Block, |chart| {
                chart.children(self.pressure_band(lane, axis, palette))
            })
            .when_some(dot.filter(|_| !small), |chart, (x, at)| {
                let side = CHART_LAST_DOT + 2.0 * CHART_LAST_RING;
                chart.child(
                    div()
                        .absolute()
                        .left(relative(x))
                        .ml(px(-side / 2.0))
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
                            Lane::Temperature => t!("charts.reading_sensors").into_owned(),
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

    /// The stretches Latexo was closed, striped. The `first` chart says why.
    pub(super) fn closed(
        &self,
        axis: Axis,
        first: bool,
        palette: &Palette,
    ) -> impl IntoIterator<Item = Div> + use<> {
        let history = self.shown_history();
        let closed = gaps(
            history.times(),
            |index| history.at(&SeriesKey::CpuUsage, index).is_some(),
            axis,
            self.max_step(),
        );
        let (stripes, text) = (palette.hover, palette.fg_muted);
        closed.into_iter().map(move |(from, to)| {
            vertical(from)
                .w(relative(to - from))
                .bg(pattern_slash(stripes, 1.0, 8.0))
                .when(first && to - from > GAP_LABEL_MIN, |gap| {
                    gap.flex().justify_center().pt(px(10.0)).child(
                        div()
                            .text_size(px(TEXT_SM))
                            .text_color(text)
                            .child(t!("charts.closed").into_owned()),
                    )
                })
        })
    }

    /// The chart of a lane over `axis`, as tall as `max`.
    fn plot(&self, lane: Lane, source: Source, max: f32, width: f32, palette: &Palette) -> Plot {
        let (main, other) = lane_series(source.history, lane);
        let mirrored = matches!(lane, Lane::Disk | Lane::Network);
        let color = palette.lane(lane);
        self.series_plot(
            &main,
            other.as_ref(),
            mirrored,
            max,
            source,
            width,
            color,
            palette,
        )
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
            .child(self.lane_chart(Lane::Network, false, Look::Lane, axis, width, palette))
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
        self.plot(lane, source, max, width, palette)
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
            Lane::Cpu | Lane::Gpu | Lane::Pressure => plain(1.0, format::percent(1.0, 0)),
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
        }
    }

    /// The top of the chart of the processor or the GPU on the dashboard: what it shows fits, or
    /// 100 % when the settings fix it.
    pub(super) fn share_top(&self, lane: Lane, axis: Axis) -> f32 {
        let key = match lane {
            _ if !self.settings.fit_scale => return 1.0,
            Lane::Cpu => SeriesKey::CpuUsage,
            _ => SeriesKey::GpuUsage(main_gpu(self.shown_history())),
        };
        share_ceiling(self.peak(&key, axis))
    }

    fn memory_total(&self) -> Option<u64> {
        let latest = self.monitor.latest.as_deref();
        latest.map(|sample| sample.memory.total)
    }

    /// The value of a lane in big, with its unit.
    pub(super) fn lane_value(&self, lane: Lane, value: f32) -> String {
        match lane {
            Lane::Cpu | Lane::Gpu | Lane::Pressure => format::percent(value, 0),
            Lane::Memory => format::bytes(value as u64),
            Lane::Disk | Lane::Network => format::rate(f64::from(value)),
            Lane::Temperature => format::temperature(value, self.settings.temperature_unit.into()),
        }
    }

    /// The line under the value: what it is made of, or the highest value of the selection.
    pub(super) fn lane_detail(&self, lane: Lane, readings: &Readings) -> String {
        if readings.is_missing() {
            return String::new();
        }
        if let Some(highest) = readings.highest(lane) {
            return t!("charts.span_detail", max = self.lane_value(lane, highest)).into_owned();
        }
        let sample = self.monitor.latest.as_deref();
        match lane {
            Lane::Pressure => String::new(),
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
                let share = format::percent(used / total.max(1) as f32, 0);
                let total = format::bytes_round(total);
                if cached > 0.0 {
                    let cached = format::bytes(cached as u64);
                    t!(
                        "charts.memory_detail",
                        share = share,
                        total = total,
                        cached = cached
                    )
                } else {
                    t!("charts.memory_share", share = share, total = total)
                }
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

    /// The newest value of the ones of `lanes` the machine reports, for the tray flyout and the
    /// pill.
    pub(super) fn lane_values(&self, lanes: &[Lane]) -> Vec<(Lane, String)> {
        let samples = &self.monitor.history;
        let Some(index) = samples.len().checked_sub(1) else {
            return Vec::new();
        };
        let now = Readings::new(samples, Moment::At(index));
        lanes
            .iter()
            .copied()
            .filter_map(|lane| Some((lane, self.lane_value(lane, now.value(lane)?))))
            .collect()
    }
}

/// Where a place of the window falls over the width of `area`, 0 to 1 inside of it.
fn fraction(area: Bounds<Pixels>, position: Point<Pixels>) -> f32 {
    (position.x - area.origin.x) / area.size.width
}

/// The part the charts take, from `left` on, over all of them.
fn overlay(left: f32) -> Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(left))
        .right(px(LANE_MARGIN_RIGHT))
}

/// Something as tall as its parent, at `at` of its width.
fn vertical(at: f32) -> Div {
    div().absolute().top_0().bottom_0().left(relative(at))
}

/// The marks of the ruler: where they go and their text.
pub(super) fn marks(range: Range) -> Vec<(f32, String)> {
    let hour = 60.0 * MINUTE;
    let ago: &[f64] = match range {
        Range::OneMinute => &[60.0, 45.0, 30.0, 15.0],
        Range::FiveMinutes => &[300.0, 240.0, 180.0, 120.0, 60.0],
        Range::FifteenMinutes => &[900.0, 600.0, 300.0],
        Range::OneHour => &[3600.0, 2700.0, 1800.0, 900.0],
        Range::SixHours => &[21600.0, 14400.0, 7200.0],
        Range::Day => &[86400.0, 64800.0, 43200.0, 21600.0],
    };
    ago.iter()
        .map(|secs| {
            let text = if *secs >= hour {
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
        Lane::Pressure => IconName::Hourglass,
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
        Lane::Pressure => t!("lane.pressure"),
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
