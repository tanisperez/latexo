//! The Charts view with no lane open: the processor first, with each of its cores and their
//! temperature, then the memory, the other lanes in the background and the most active programs.
//! The pointer over any chart reads all of them at the same moment.

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::busiest::{Resource, programs};
use latexo_core::trace::{Axis, trace};
use latexo_core::{History, SeriesKey};
use rust_i18n::t;

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::readings::{Readings, main_gpu};
use crate::theme::metrics::{
    BLOCK_VALUE_SIZE, BLOCK_VALUE_SIZE_CPU, BLOCK_VALUE_SIZE_MEMORY, CORE_COLUMN_MAX,
    CORE_NUMBER_WIDTH, CORE_SPARK_HEIGHT, CORE_VALUE_WIDTH, CORES_WIDTH, CORES_WIDTH_WIDE,
    LANE_ICON_SIZE, LANE_MARGIN_RIGHT, MEMORY_SHARE_HEIGHT, PROGRAM_BAR_WIDTH, PROGRAM_CPU_WIDTH,
    PROGRAM_HEADER_HEIGHT, PROGRAM_MEMORY_WIDTH, PROGRAM_ROW_HEIGHT, RADIUS_SM, ROW_PADDING,
    TEXT_AXIS, TEXT_SM, TIME_ROW_HEIGHT,
};
use crate::theme::{LatexoColors, Palette, PaletteExt};

use super::chart::{Plot, points_for};
use super::lanes::{Look, lane_icon, lane_label, marks};
use super::root::AppView;
use super::widgets::{column_title, palette_mono};

/// The share of the height of the processor and of what is under it.
const CPU_SHARE: f32 = 1.05;
/// The share of the width of the charts under the processor, next to the programs.
const CHARTS_SHARE: f32 = 1.25;
/// The share of the height of the memory, over a row of the other lanes.
const MEMORY_SHARE: f32 = 1.2;
/// What the memory gets more for each other row of lanes, so its chart keeps some height.
const MEMORY_EXTRA: f32 = 0.5;
/// The most lanes in a row under the memory.
const ROW_LANES: usize = 3;
/// More cores than this have no room for their charts.
const CORES_WITH_CHART: usize = 32;
/// The bar of a temperature goes from the first to the second, °C.
const TEMPERATURE_BAR: (f32, f32) = (30.0, 100.0);
/// The rows of the programs until their room is measured.
const PROGRAMS_AT_FIRST: usize = 12;
/// The time over the ruler stays inside of it this close to its sides.
const TIME_EDGE: f32 = 0.1;

/// A row of the most active programs.
struct ProgramRow {
    name: SharedString,
    /// The process to show when it is chosen, while it runs.
    pid: Option<u32>,
    cpu: Option<f32>,
    memory: Option<u64>,
}

impl AppView {
    pub(super) fn render_dashboard(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = cx.palette();
        let axis = self.axis();
        let lanes = self.shown_lanes(axis);
        let readings = self.readings(axis);
        let readings = readings.as_ref();
        let (cpu, memory) = (lanes.contains(&Lane::Cpu), lanes.contains(&Lane::Memory));
        let others: Vec<Lane> = lanes
            .iter()
            .copied()
            .filter(|lane| !matches!(lane, Lane::Cpu | Lane::Memory))
            .collect();
        let rows = others.len().div_ceil(ROW_LANES);
        let per_row = others.len().div_ceil(rows.max(1)).max(1);
        let guess = f32::from(window.viewport_size().width);
        let charts = v_flex()
            .flex_grow(CHARTS_SHARE)
            .flex_basis(px(0.0))
            .min_w_0()
            .h_full()
            .when(memory, |view| {
                view.child(
                    self.memory_block(axis, readings, guess / 2.0, &palette, cx)
                        .flex_grow(MEMORY_SHARE + rows.saturating_sub(1) as f32 * MEMORY_EXTRA)
                        .flex_basis(px(0.0)),
                )
                .when(!cpu, |view| view.child(self.time_row(axis, &palette)))
            })
            .children(others.chunks(per_row).enumerate().map(|(row, lanes)| {
                h_flex()
                    .flex_grow(1.0)
                    .flex_basis(px(0.0))
                    .min_h_0()
                    .w_full()
                    .items_stretch()
                    .when(memory || row > 0, |view| {
                        view.border_t_1().border_color(palette.border)
                    })
                    .children(lanes.iter().enumerate().map(|(index, lane)| {
                        let name = self.block_name(*lane, BLOCK_VALUE_SIZE, readings, &palette, cx);
                        let chart = self.block_chart(*lane, axis, guess / 4.0, &palette);
                        block()
                            .flex_1()
                            .when(index > 0, |view| {
                                view.border_l_1().border_color(palette.border)
                            })
                            .child(name)
                            .child(chart)
                    }))
            }));
        let body = v_flex()
            .id("dashboard")
            .size_full()
            .when(cpu, |view| {
                view.child(
                    h_flex()
                        .flex_grow(CPU_SHARE)
                        .flex_basis(px(0.0))
                        .min_h_0()
                        .w_full()
                        .items_stretch()
                        .border_b_1()
                        .border_color(palette.border)
                        .child(self.cpu_block(axis, readings, guess * 0.7, &palette, cx))
                        .child(self.cores(axis, readings, &palette)),
                )
            })
            .child(
                h_flex()
                    .flex_grow(1.0)
                    .flex_basis(px(0.0))
                    .min_h_0()
                    .w_full()
                    .items_stretch()
                    .when(memory || !others.is_empty(), |view| view.child(charts))
                    .child(self.programs(axis, &palette, cx)),
            );
        self.follow_pointer(body, cx)
    }

    /// The name of a lane, which opens it, its value and what it is made of.
    fn block_name(
        &self,
        lane: Lane,
        size: f32,
        readings: Option<&Readings>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let value = readings.and_then(|readings| readings.value(lane));
        let waiting = value.is_none() && self.lane_is_opening(lane);
        let value = match value {
            Some(value) => self.lane_value(lane, value),
            None if waiting => String::new(),
            None => t!("common.dash").into_owned(),
        };
        let detail = readings
            .filter(|_| !waiting)
            .map(|readings| self.block_detail(lane, readings))
            .unwrap_or_default();
        let (hover, pressed) = (palette.hover, palette.pressed);
        h_flex()
            .flex_none()
            .w_full()
            .items_center()
            .gap(px(10.0))
            .pl(px(ROW_PADDING - 6.0))
            .pr(px(ROW_PADDING))
            .pt(px(8.0))
            .pb(px(5.0))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(
                h_flex()
                    .id(lane.code())
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
                    .font_weight(FontWeight::MEDIUM)
                    .child(
                        Icon::new(lane_icon(lane))
                            .with_size(px(LANE_ICON_SIZE))
                            .flex_none()
                            .text_color(palette.lane(lane)),
                    )
                    .child(lane_label(lane))
                    .on_click(cx.listener(move |view, _, _, cx| view.open_lane(Some(lane), cx))),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(size))
                    .line_height(relative(1.15))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(value),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(TEXT_SM))
                    .text_color(palette.fg_muted)
                    .child(detail),
            )
    }

    /// What the value is made of, shorter than in an open lane when the block shows the rest.
    fn block_detail(&self, lane: Lane, readings: &Readings) -> String {
        let detail = self.lane_detail(lane, readings);
        if readings.highest(lane).is_some() {
            return detail;
        }
        let latest = self.monitor.latest.as_deref();
        match lane {
            Lane::Cpu => [
                Some(detail).filter(|detail| !detail.is_empty()),
                readings
                    .get(&SeriesKey::CpuFrequency)
                    .map(|mhz| format::frequency(mhz as u64)),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", "),
            Lane::Memory => {
                let total = latest.map_or(0, |sample| sample.memory.total);
                let used = readings.get(&SeriesKey::MemoryUsed).unwrap_or(0.0);
                t!(
                    "charts.memory_share",
                    share = format::percent(used / total.max(1) as f32, 0),
                    total = format::bytes_round(total)
                )
                .into_owned()
            }
            Lane::Gpu => {
                let index = main_gpu(&self.monitor.history);
                let total = latest
                    .and_then(|sample| sample.gpus.get(index))
                    .and_then(|gpu| gpu.memory_total);
                match (readings.get(&SeriesKey::GpuMemory(index)), total) {
                    (Some(used), Some(total)) => t!(
                        "open.used_of",
                        used = format::bytes(used as u64),
                        total = format::bytes_round(total)
                    )
                    .into_owned(),
                    _ => detail,
                }
            }
            _ => detail,
        }
    }

    fn cpu_block(
        &self,
        axis: Axis,
        readings: Option<&Readings>,
        width: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        block()
            .flex_1()
            .child(
                self.block_name(Lane::Cpu, BLOCK_VALUE_SIZE_CPU, readings, palette, cx)
                    .children(readings.and_then(|readings| self.hottest(readings, palette))),
            )
            .child(self.block_chart(Lane::Cpu, axis, width, palette))
            .child(self.time_row(axis, palette))
    }

    /// The temperature of the hottest core, or of the processor when it does not tell each one.
    fn hottest(&self, readings: &Readings, palette: &Palette) -> Option<impl IntoElement + use<>> {
        let core = self
            .cores_shown()
            .into_iter()
            .enumerate()
            .filter_map(|(core, _)| Some((core, readings.get(&SeriesKey::CoreTemperature(core))?)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let celsius = match core {
            Some((_, celsius)) => celsius,
            None => readings.get(&SeriesKey::CpuTemperature)?,
        };
        Some(
            h_flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .child(
                    Icon::new(IconName::Thermometer)
                        .with_size(px(14.0))
                        .text_color(palette.lane(Lane::Temperature)),
                )
                .child(
                    div()
                        .text_size(px(BLOCK_VALUE_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.lane_value(Lane::Temperature, celsius)),
                )
                .children(core.map(|(core, _)| {
                    div()
                        .text_size(px(TEXT_SM))
                        .text_color(palette.fg_muted)
                        .child(t!("charts.hottest", core = core + 1).into_owned())
                })),
        )
    }

    /// The logical processors of each core.
    fn cores_shown(&self) -> Vec<Vec<usize>> {
        let latest = self.monitor.latest.as_deref();
        latest
            .map(|sample| sample.cpu.physical_cores())
            .unwrap_or_default()
    }

    /// Every core with its last usage as a line, its usage and its temperature.
    fn cores(
        &self,
        axis: Axis,
        readings: Option<&Readings>,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let cores = self.cores_shown();
        let with_chart = cores.len() <= CORES_WITH_CHART;
        let columns = match cores.len() {
            0..=CORE_COLUMN_MAX => 1,
            _ if with_chart => 2,
            _ => 4,
        };
        let width = if columns == 1 {
            CORES_WIDTH
        } else {
            CORES_WIDTH_WIDE
        };
        let warm = readings.is_some_and(|readings| {
            (0..cores.len()).any(|core| readings.get(&SeriesKey::CoreTemperature(core)).is_some())
        });
        let rows = cores.len().div_ceil(columns).max(1);
        h_flex()
            .flex_none()
            .w(px(width))
            .items_stretch()
            .gap(px(if with_chart { 24.0 } else { 14.0 }))
            .px(px(ROW_PADDING))
            .py(px(8.0))
            .border_l_1()
            .border_color(palette.border)
            .children(cores.chunks(rows).enumerate().map(|(column, chunk)| {
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .children(chunk.iter().enumerate().map(|(row, threads)| {
                        let core = column * rows + row;
                        let plot = with_chart.then(|| {
                            self.core_plot(threads, axis, width / columns as f32, palette)
                        });
                        self.core_row(core, threads, plot, warm, readings, palette)
                    }))
                    // The last column is as tall as the others.
                    .children((chunk.len()..rows).map(|_| div().flex_1()))
            }))
    }

    fn core_row(
        &self,
        core: usize,
        threads: &[usize],
        plot: Option<Plot>,
        warm: bool,
        readings: Option<&Readings>,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let usage = average(threads, |thread| readings?.get(&SeriesKey::Core(thread)));
        let celsius = readings.and_then(|readings| readings.get(&SeriesKey::CoreTemperature(core)));
        let number = |width: f32| {
            h_flex()
                .flex_none()
                .w(px(width))
                .justify_end()
                .items_center()
                .gap(px(6.0))
                .font_weight(FontWeight::MEDIUM)
        };
        h_flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .gap(px(8.0))
            .whitespace_nowrap()
            .font_family(palette_mono())
            .text_size(px(TEXT_SM))
            .child(
                div()
                    .flex_none()
                    .w(px(CORE_NUMBER_WIDTH))
                    .text_color(palette.fg_muted)
                    .child((core + 1).to_string()),
            )
            .child(match plot {
                Some(plot) => div()
                    .flex_1()
                    .min_w_0()
                    .h(px(CORE_SPARK_HEIGHT))
                    .border_b_1()
                    .border_color(palette.border)
                    .child(plot),
                None => div().flex_1(),
            })
            .child(number(CORE_VALUE_WIDTH).children(usage.map(|usage| format::percent(usage, 0))))
            .when(warm, |row| {
                row.child(
                    number(CORE_VALUE_WIDTH + 10.0)
                        .children(celsius.map(|celsius| {
                            let (low, high) = TEMPERATURE_BAR;
                            let share = ((celsius - low) / (high - low)).clamp(0.05, 1.0);
                            div()
                                .flex_none()
                                .w(px(4.0))
                                .h(px(14.0))
                                .flex()
                                .flex_col()
                                .justify_end()
                                .rounded(px(2.0))
                                .bg(palette.hover)
                                .child(
                                    div()
                                        .w_full()
                                        .h(relative(share))
                                        .rounded(px(2.0))
                                        .bg(palette.lane(Lane::Temperature)),
                                )
                        }))
                        .children(
                            celsius.map(|celsius| self.lane_value(Lane::Temperature, celsius)),
                        ),
                )
            })
    }

    /// The usage of a core: the average of its logical processors.
    fn core_plot(&self, threads: &[usize], axis: Axis, width: f32, palette: &Palette) -> Plot {
        let history: &History = self.shown_history();
        let series: Vec<_> = threads
            .iter()
            .map(|thread| history.series(&SeriesKey::Core(*thread)))
            .collect();
        let all: Vec<usize> = (0..series.len()).collect();
        let style = self.settings.chart_style;
        Plot {
            first: trace(
                history.times(),
                |index| average(&all, |thread| series[thread]?.at(index)),
                axis,
                points_for(style, width / 2.0),
                self.max_step(),
            ),
            second: Vec::new(),
            mirrored: false,
            color: palette.lane(Lane::Cpu),
            rule: palette.border,
            style,
        }
    }

    fn memory_block(
        &self,
        axis: Axis,
        readings: Option<&Readings>,
        width: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let total = self
            .monitor
            .latest
            .as_deref()
            .map(|sample| (sample.memory.total, sample.memory.swap_total));
        block()
            .w_full()
            .child(self.block_name(Lane::Memory, BLOCK_VALUE_SIZE_MEMORY, readings, palette, cx))
            .children(
                total.zip(readings).map(|((total, swap), readings)| {
                    memory_shares(total, swap > 0, readings, palette)
                }),
            )
            .child(self.block_chart(Lane::Memory, axis, width, palette))
    }

    /// The chart of a lane under its name, with the lines of the ruler, the selection and the
    /// pointer.
    fn block_chart(
        &self,
        lane: Lane,
        axis: Axis,
        guess: f32,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let area = self.lanes.area_of(lane);
        let measured = f32::from(area.get().size.width);
        let width = if measured > 0.0 { measured } else { guess };
        h_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .items_stretch()
            .child(self.ruler_lines(area, 0.0, palette))
            .child(self.lane_chart(lane, lane == Lane::Cpu, Look::Block, axis, width, palette))
            .child(self.pointer(axis, 0.0, palette))
    }

    /// The marks of the time under a chart, and the moment read when it is not now.
    fn time_row(&self, axis: Axis, palette: &Palette) -> impl IntoElement + use<> {
        let marks = marks(self.range());
        let last = marks.len().saturating_sub(1);
        div()
            .flex_none()
            .h(px(TIME_ROW_HEIGHT))
            .w_full()
            .pr(px(LANE_MARGIN_RIGHT))
            .border_t_1()
            .border_color(palette.border)
            .font_family(palette_mono())
            .text_size(px(TEXT_AXIS))
            .text_color(palette.fg_muted)
            .child(
                div()
                    .relative()
                    .size_full()
                    .children(marks.into_iter().enumerate().map(|(index, (at, label))| {
                        let mark = div().absolute().h_full().flex().items_center();
                        match index {
                            0 => mark.left(px(8.0)).child(label),
                            index if index == last => mark.right_0().child(label),
                            _ => centered(mark, at).child(label),
                        }
                    }))
                    .children(self.moment_at(axis).map(|at| {
                        let place = div().absolute().h_full().flex().items_center();
                        let place = if at < TIME_EDGE {
                            place.left_0()
                        } else if at > 1.0 - TIME_EDGE {
                            place.right_0()
                        } else {
                            centered(place, at)
                        };
                        place.child(
                            div()
                                .px(px(6.0))
                                .rounded(px(RADIUS_SM))
                                .bg(palette.overlay)
                                .text_color(palette.fg)
                                .whitespace_nowrap()
                                .child(self.moment_label(axis)),
                        )
                    })),
            )
    }

    /// The most active programs of the moment read: every one now, the first five in the past.
    fn programs(
        &self,
        axis: Axis,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let by_memory = self.lanes.by_memory;
        let (resource, other) = match by_memory {
            true => (Resource::Memory, Resource::Cpu),
            false => (Resource::Cpu, Resource::Memory),
        };
        let (label, busiest) = self.busiest_processes(resource, axis);
        let area = self.lanes.programs.clone();
        let room = f32::from(area.get().size.height);
        let count = match (room / PROGRAM_ROW_HEIGHT) as usize {
            0 => PROGRAMS_AT_FIRST,
            count => count,
        };
        let latest = self.monitor.latest.as_deref();
        let rows: Vec<ProgramRow> = match latest.filter(|_| self.reads_now(axis)) {
            Some(sample) => programs(&sample.processes, sample.cpu.cores.len(), by_memory)
                .into_iter()
                .take(count)
                .map(|program| ProgramRow {
                    name: program.name.into(),
                    pid: Some(program.pid),
                    cpu: Some(program.cpu),
                    memory: Some(program.memory),
                })
                .collect(),
            None => {
                // Only the first of each resource are kept.
                let others = self.busiest_processes(other, axis).1;
                busiest
                    .into_iter()
                    .take(count)
                    .map(|(name, value)| {
                        let other = others
                            .iter()
                            .find(|(other, _)| *other == name)
                            .map(|(_, value)| *value);
                        let (cpu, memory) = match by_memory {
                            true => (other, Some(value)),
                            false => (Some(value), other),
                        };
                        ProgramRow {
                            name: name.into(),
                            pid: None,
                            cpu,
                            memory: memory.map(|bytes| bytes as u64),
                        }
                    })
                    .collect()
            }
        };
        // The bars are of what sorts the table: the share of the memory, or of the processor.
        let installed = by_memory.then(|| latest.map_or(0, |sample| sample.memory.total));
        let title = |lane: Lane, width: f32, memory: bool| {
            let order = (by_memory == memory).then_some(false);
            let id = SharedString::from(format!("programs-by-{}", lane.code()));
            // The title goes a little past the numbers under it, by its padding.
            div()
                .flex_none()
                .w(px(width))
                .mr(px(-6.0))
                .pl(px(6.0))
                .child(
                    column_title(id, lane_label(lane), true, order, palette).on_click(cx.listener(
                        move |view, _, _, cx| {
                            view.lanes.by_memory = memory;
                            cx.notify();
                        },
                    )),
                )
        };
        v_flex()
            .flex_grow(1.0)
            .flex_basis(px(0.0))
            .min_w_0()
            .h_full()
            .border_l_1()
            .border_color(palette.border)
            .child(
                h_flex()
                    .flex_none()
                    .h(px(PROGRAM_HEADER_HEIGHT))
                    .px(px(ROW_PADDING))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(TEXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .child(label),
                    )
                    .child(title(Lane::Cpu, PROGRAM_CPU_WIDTH + 6.0, false))
                    .child(title(Lane::Memory, PROGRAM_MEMORY_WIDTH + 6.0, true)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        canvas(move |bounds, _, _| area.set(bounds), |_, _, _, _| ())
                            .absolute()
                            .size_full(),
                    )
                    .children(
                        rows.into_iter()
                            .enumerate()
                            .map(|(index, row)| program_row(index, row, installed, palette, cx)),
                    ),
            )
    }
}

/// A part of the dashboard: its name over its chart.
fn block() -> Div {
    v_flex().min_w_0().min_h_0().overflow_hidden()
}

/// Something centered at `at` of the width.
fn centered(element: Div, at: f32) -> Div {
    element
        .left(relative(at - 0.1))
        .w(relative(0.2))
        .justify_center()
}

/// The average of what `value` gives for each of `of`, `None` when it gives nothing.
fn average(of: &[usize], value: impl Fn(usize) -> Option<f32>) -> Option<f32> {
    let (mut sum, mut count) = (0.0, 0.0);
    for value in of.iter().filter_map(|item| value(*item)) {
        sum += value;
        count += 1.0;
    }
    (count > 0.0).then(|| sum / count)
}

/// How the memory is shared out: a bar and its legend.
fn memory_shares(
    total: u64,
    swap: bool,
    readings: &Readings,
    palette: &Palette,
) -> impl IntoElement + use<> {
    let total = total.max(1) as f32;
    let get = |key: SeriesKey| readings.get(&key);
    let used = get(SeriesKey::MemoryUsed);
    let cached = get(SeriesKey::MemoryCached);
    let free = used
        .zip(cached)
        .map(|(used, cached)| (total - used - cached).max(0.0));
    let color = palette.lane(Lane::Memory);
    let light = color.opacity(0.45);
    let part = |value: Option<f32>, color: Hsla| {
        div()
            .h_full()
            .w(relative((value.unwrap_or(0.0) / total).clamp(0.0, 1.0)))
            .rounded(px(3.0))
            .bg(color)
    };
    let (muted, mono) = (palette.fg_muted, palette_mono());
    let fg = palette.fg;
    let legend = move |name: String, value: Option<f32>, color: Option<Hsla>| {
        value.map(|value| {
            h_flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .text_color(muted)
                .children(color.map(|color| div().size(px(8.0)).rounded(px(2.0)).bg(color)))
                .child(name)
                .child(
                    div()
                        .font_family(mono.clone())
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .child(format::bytes(value as u64)),
                )
        })
    };
    v_flex()
        .flex_none()
        .w_full()
        .gap(px(6.0))
        .px(px(ROW_PADDING))
        .pb(px(8.0))
        .text_size(px(TEXT_SM))
        .child(
            h_flex()
                .h(px(MEMORY_SHARE_HEIGHT))
                .gap(px(2.0))
                .child(part(used, color))
                .child(part(cached, light))
                .child(div().flex_1().h_full().rounded(px(3.0)).bg(palette.hover)),
        )
        .child(
            h_flex()
                .gap(px(14.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .children(legend(t!("open.programs").into_owned(), used, Some(color)))
                .children(legend(t!("open.cache").into_owned(), cached, Some(light)))
                .children(legend(t!("open.free").into_owned(), free, None))
                .children(legend(
                    t!("open.swap").into_owned(),
                    get(SeriesKey::SwapUsed).filter(|_| swap),
                    None,
                )),
        )
}

/// A program, with the bar of its share of the `installed` memory, or of the processor without it.
fn program_row(
    index: usize,
    row: ProgramRow,
    installed: Option<u64>,
    palette: &Palette,
    cx: &mut Context<AppView>,
) -> impl IntoElement + use<> {
    let (hover, pressed) = (palette.hover, palette.pressed);
    let (lane, share) = match installed {
        Some(total) => {
            let used = row.memory.unwrap_or(0) as f64 / total.max(1) as f64;
            (Lane::Memory, used as f32)
        }
        None => (Lane::Cpu, row.cpu.unwrap_or(0.0) / 100.0),
    };
    let number = |width: f32, text: String| {
        div()
            .flex_none()
            .w(px(width))
            .text_right()
            .font_family(palette_mono())
            .text_size(px(TEXT_SM))
            .child(text)
    };
    h_flex()
        .id(("program", index))
        .h(px(PROGRAM_ROW_HEIGHT))
        .w_full()
        .px(px(ROW_PADDING))
        .items_center()
        .border_t_1()
        .border_color(palette.border)
        .whitespace_nowrap()
        .child(div().flex_1().min_w_0().truncate().child(row.name))
        .child(
            div()
                .flex_none()
                .w(px(PROGRAM_BAR_WIDTH))
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(palette.hover)
                .child(
                    div()
                        .h_full()
                        .w(relative(share.clamp(0.0, 1.0)))
                        .rounded(px(3.0))
                        .bg(palette.lane(lane)),
                ),
        )
        .child(
            number(
                PROGRAM_CPU_WIDTH,
                row.cpu.map_or_else(
                    || t!("common.dash").into_owned(),
                    |cpu| format::percent_value(f64::from(cpu), 1),
                ),
            )
            .font_weight(FontWeight::MEDIUM),
        )
        .child(
            number(
                PROGRAM_MEMORY_WIDTH,
                row.memory
                    .map_or_else(|| t!("common.dash").into_owned(), format::bytes),
            )
            .text_color(palette.fg_muted),
        )
        .when_some(row.pid, |view, pid| {
            view.cursor_pointer()
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.show_process(pid, window, cx);
                }))
        })
}

#[cfg(test)]
mod tests {
    use super::average;

    #[test]
    fn a_core_is_the_average_of_its_threads() {
        let usage = [Some(0.2), Some(0.6), None];
        assert_eq!(average(&[0, 1], |thread| usage[thread]), Some(0.4));
        assert_eq!(average(&[1, 2], |thread| usage[thread]), Some(0.6));
        assert_eq!(average(&[2], |thread| usage[thread]), None);
    }
}
