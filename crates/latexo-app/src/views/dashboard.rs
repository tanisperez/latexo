//! The Charts view with no lane open: the processor first, with each of its cores and their
//! temperature, then the memory, the other lanes in the background and the most active programs.
//! The pointer over any chart reads all of them at the same moment.

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::SeriesKey;
use latexo_core::busiest::{Resource, programs};
use latexo_core::trace::Axis;
use latexo_core::units::Heat;
use rust_i18n::t;
use telaio_ui::components::{Splitter, SplitterDrag};

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::readings::{Readings, main_gpu};
use crate::state::settings::save_settings;
use crate::theme::metrics::{
    BLOCK_HEADER_HEIGHT, BLOCK_VALUE_SIZE, BLOCK_VALUE_SIZE_CPU, BLOCK_VALUE_SIZE_MEMORY,
    CHARTS_SPLIT, CHARTS_SPLIT_MAX, CHARTS_SPLIT_MIN, LANE_ICON_SIZE, LANE_MARGIN_RIGHT,
    MODEL_LINE_HEIGHT, PROGRAM_BAR_WIDTH, PROGRAM_CPU_WIDTH, PROGRAM_HEADER_HEIGHT,
    PROGRAM_MEMORY_WIDTH, PROGRAM_ROW_HEIGHT, RADIUS_SM, RADIUS_XS, ROW_PADDING, STATUS_BAR_HEIGHT,
    TEXT_AXIS, TEXT_SM, TIME_ROW_HEIGHT, TITLE_BAR_HEIGHT,
};
use crate::theme::{LatexoColors, Palette, PaletteExt};

use super::disks::shown_volumes;
use super::icons::process_icon;
use super::lanes::{Look, lane_icon, lane_label, marks};
use super::memory::installed;
use super::root::AppView;
use super::widgets::{column_title, palette_mono};

/// The share of the width of the charts under the processor, next to the programs.
const CHARTS_SHARE: f32 = 1.25;
/// The share of the height of the memory, over the row of the other lanes.
const MEMORY_SHARE: f32 = 1.2;

/// The usage under which a program is written as 0.0 %.
const IDLE: f32 = 0.05;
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
        let guess = f32::from(window.viewport_size().width);
        // Under the header, the status bar and the processor.
        let under =
            (f32::from(window.viewport_size().height) - TITLE_BAR_HEIGHT - STATUS_BAR_HEIGHT)
                * (1.0 - self.settings.charts_split);
        let shares = (MEMORY_SHARE + 1.0).max(1.0);
        let memory_height = match others.is_empty() {
            true => under,
            false => under * MEMORY_SHARE / shares,
        };
        let small_height = under / shares;
        let charts_width = guess * CHARTS_SHARE / (CHARTS_SHARE + 1.0);
        let small = charts_width / others.len().max(1) as f32;
        // The smallest parts have no room for the model.
        let model = small_height >= BLOCK_HEADER_HEIGHT + 3.0 * MODEL_LINE_HEIGHT;
        let charts = v_flex()
            .flex_grow(CHARTS_SHARE)
            .flex_basis(px(0.0))
            .min_w_0()
            .h_full()
            .when(memory, |view| {
                view.child(
                    self.memory_block(axis, readings, (charts_width, memory_height), &palette, cx)
                        .flex_grow(MEMORY_SHARE)
                        .flex_basis(px(0.0)),
                )
                .when(!cpu, |view| view.child(self.time_row(axis, &palette)))
            })
            .when(!others.is_empty(), |view| {
                let row = h_flex()
                    .flex_grow(1.0)
                    .flex_basis(px(0.0))
                    .min_h_0()
                    .w_full()
                    .items_stretch()
                    .when(memory, |view| {
                        view.border_t_1().border_color(palette.border)
                    })
                    .children(others.iter().enumerate().map(|(index, lane)| {
                        match lane {
                            Lane::Disk => {
                                self.disk_block(axis, readings, small, model, &palette, cx)
                            }
                            _ => block()
                                .child(
                                    self.block_name(
                                        *lane,
                                        BLOCK_VALUE_SIZE,
                                        readings,
                                        &palette,
                                        cx,
                                    )
                                    .children(self.gpu_heat(*lane, readings, &palette))
                                    .children(self.block_power(*lane, readings, &palette)),
                                )
                                .children(
                                    self.gpu_model(*lane, readings)
                                        .filter(|_| model)
                                        .map(|name| model_line("gpu-model", name, &palette)),
                                )
                                .child(self.block_chart(*lane, axis, small, &palette)),
                        }
                        .flex_1()
                        .when(index > 0, |view| {
                            view.border_l_1().border_color(palette.border)
                        })
                    }));
                view.child(row)
            });
        let body = v_flex()
            .id("dashboard")
            .relative()
            .size_full()
            .when(cpu, |view| {
                view.child(
                    h_flex()
                        .flex_none()
                        .h(relative(self.settings.charts_split))
                        .w_full()
                        .items_stretch()
                        .child(self.cpu_block(axis, readings, guess * 0.7, &palette, cx))
                        .child(self.threads(axis, readings, window.viewport_size(), &palette, cx)),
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
            )
            .when(cpu, |view| view.child(self.charts_splitter(cx)));
        self.follow_pointer(body, cx)
    }

    /// The line under the processor, that changes its height. A double click restores it.
    fn charts_splitter(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Splitter::new("charts-edge", gpui_kit::Axis::Vertical)
            .at(relative(self.settings.charts_split))
            .dragging(self.lanes.resizing)
            .on_press(cx.listener(|view, event: &MouseDownEvent, _, cx| {
                view.lanes.resizing = event.click_count < 2;
                if event.click_count == 2 {
                    view.settings.charts_split = CHARTS_SPLIT;
                    save_settings(&view.settings);
                }
                cx.notify();
            }))
            .on_drag(cx.listener(|view, drag: &SplitterDrag, _, cx| {
                let share = drag.share().clamp(CHARTS_SPLIT_MIN, CHARTS_SPLIT_MAX);
                view.settings.charts_split = share;
                cx.notify();
            }))
            .on_release(cx.listener(|view, _: &SplitterDrag, _, cx| {
                view.lanes.resizing = false;
                save_settings(&view.settings);
                cx.notify();
            }))
    }

    /// The name of a lane, which opens it, its value and what it is made of.
    pub(super) fn block_name(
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
        let axis = self.axis();
        let detail = self.lane_detail(lane, readings);
        if readings.is_missing() || readings.highest(lane).is_some() {
            return detail;
        }
        let latest = self.monitor.latest.as_deref();
        match lane {
            Lane::Cpu => {
                let peak = format::percent(self.peak(&SeriesKey::CpuUsage, axis), 0);
                let peak = t!("charts.peak", max = peak).into_owned();
                match detail.is_empty() {
                    true => peak,
                    false => format!("{detail}, {peak}"),
                }
            }
            // The rates are in the chart.
            Lane::Disk => match latest.map_or(0, |sample| shown_volumes(sample).len()) {
                0 | 1 => String::new(),
                count => t!("charts.disks", count = count).into_owned(),
            },
            Lane::Memory => {
                let total = latest.map_or(0, |sample| sample.memory.total);
                let whole = latest.map_or(0, installed);
                let get = |key| readings.get(&key).unwrap_or(0.0);
                let used = get(SeriesKey::MemoryUsed);
                let free = total as f32 - used - get(SeriesKey::MemoryCached);
                t!(
                    "charts.memory_share",
                    share = format::percent(used / whole.max(1) as f32, 0),
                    total = format::bytes_round(whole),
                    free = format::bytes(free.max(0.0) as u64)
                )
                .into_owned()
            }
            // With more figures in the header, it goes with the model.
            Lane::Gpu if self.gpu_has_figures(readings) => String::new(),
            Lane::Gpu => self.gpu_memory(readings).unwrap_or_default(),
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
                    .children(self.waits(Lane::Cpu, readings, BLOCK_VALUE_SIZE, palette, cx))
                    .children(readings.and_then(|readings| self.power(readings, palette)))
                    .children(readings.and_then(|readings| self.hottest(readings, palette))),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.block_chart(Lane::Cpu, axis, width, palette))
                    .child(self.scale_button(axis, palette, cx)),
            )
            .child(self.time_row(axis, palette))
    }

    /// The top of the chart of the processor. A click fixes it at 100 %, or fits it again.
    fn scale_button(
        &self,
        axis: Axis,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (hover, pressed) = (palette.hover, palette.pressed);
        let top = self.share_top(Lane::Cpu, axis);
        let about = match self.settings.fit_scale {
            true => t!("charts.fix_scale", share = format::percent(1.0, 0)),
            false => t!("charts.fit_scale"),
        };
        let about = SharedString::from(about.into_owned());
        div()
            .id("cpu-scale")
            .absolute()
            .left(px(4.0))
            .top(px(3.0))
            .px(px(4.0))
            .rounded(px(RADIUS_XS))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(pressed))
            .font_family(palette_mono())
            .text_size(px(TEXT_AXIS))
            .text_color(match top < 1.0 {
                true => palette.accent_text,
                false => palette.fg_muted,
            })
            .child(format::percent(top, 0))
            .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
            // It does not start a selection.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|view, _, _, cx| {
                view.settings.fit_scale = !view.settings.fit_scale;
                save_settings(&view.settings);
                cx.notify();
            }))
    }

    /// The watts of the processor, when this user may read them.
    fn power(&self, readings: &Readings, palette: &Palette) -> Option<impl IntoElement + use<>> {
        let watts = readings.get(&SeriesKey::CpuPower)?;
        Some(
            h_flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .child(
                    Icon::new(IconName::Zap)
                        .with_size(px(14.0))
                        .text_color(palette.warning),
                )
                .child(
                    div()
                        .text_size(px(BLOCK_VALUE_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format::watts(watts)),
                ),
        )
    }

    /// The model of the graphics card, and its memory when the header has no room for it.
    fn gpu_model(&self, lane: Lane, readings: Option<&Readings>) -> Option<String> {
        let latest = self.monitor.latest.as_deref()?;
        let gpu = latest.gpus.get(main_gpu(&self.monitor.history))?;
        let memory = readings
            .filter(|readings| self.gpu_has_figures(readings))
            .and_then(|readings| self.gpu_memory(readings));
        let parts: Vec<String> = [Some(gpu.name.clone()), memory]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect();
        (lane == Lane::Gpu && !parts.is_empty()).then(|| parts.join(", "))
    }

    /// Whether the header has the temperature or the watts of the graphics card.
    fn gpu_has_figures(&self, readings: &Readings) -> bool {
        let gpu = main_gpu(&self.monitor.history);
        [SeriesKey::GpuTemperature(gpu), SeriesKey::GpuPower(gpu)]
            .iter()
            .any(|key| readings.get(key).is_some())
    }

    /// `3.2 GB of 12 GB`, when the driver tells the memory of the graphics card.
    fn gpu_memory(&self, readings: &Readings) -> Option<String> {
        let index = main_gpu(&self.monitor.history);
        let used = readings.get(&SeriesKey::GpuMemory(index))?;
        let total = self
            .monitor
            .latest
            .as_ref()?
            .gpus
            .get(index)?
            .memory_total?;
        Some(
            t!(
                "open.used_of",
                used = format::bytes(used as u64),
                total = format::bytes_round(total)
            )
            .into_owned(),
        )
    }

    /// The temperature of the graphics card, when its driver tells it.
    fn gpu_heat(&self, lane: Lane, readings: Option<&Readings>, palette: &Palette) -> Option<Div> {
        let gpu = main_gpu(&self.monitor.history);
        let celsius = readings
            .filter(|_| lane == Lane::Gpu)?
            .get(&SeriesKey::GpuTemperature(gpu))?;
        let color = palette.heat(Heat::of(celsius));
        let text = self.lane_value(Lane::Temperature, celsius);
        Some(small_figure(IconName::Thermometer, color, text).text_color(color))
    }

    /// The watts of the graphics card, at the end of its header.
    fn block_power(
        &self,
        lane: Lane,
        readings: Option<&Readings>,
        palette: &Palette,
    ) -> Option<Div> {
        let gpu = main_gpu(&self.monitor.history);
        let watts = readings
            .filter(|_| lane == Lane::Gpu)?
            .get(&SeriesKey::GpuPower(gpu))?;
        Some(small_figure(
            IconName::Zap,
            palette.warning,
            format::watts(watts),
        ))
    }

    /// The temperature of the hottest core, or of the processor when it does not tell each one.
    fn hottest(&self, readings: &Readings, palette: &Palette) -> Option<impl IntoElement + use<>> {
        let celsius = self
            .threads_shown()
            .into_iter()
            .filter_map(|core| readings.get(&SeriesKey::CoreTemperature(core)))
            .max_by(f32::total_cmp)
            .or_else(|| readings.get(&SeriesKey::CpuTemperature))?;
        let color = palette.heat(Heat::of(celsius));
        Some(
            h_flex()
                .min_w_0()
                .items_center()
                .gap(px(6.0))
                .child(
                    Icon::new(IconName::Thermometer)
                        .with_size(px(14.0))
                        .flex_none()
                        .text_color(color),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(BLOCK_VALUE_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color)
                        .child(self.lane_value(Lane::Temperature, celsius)),
                ),
        )
    }

    /// The memory: its chart, and its figures at the right, in a part of the window of this size.
    fn memory_block(
        &self,
        axis: Axis,
        readings: Option<&Readings>,
        (width, height): (f32, f32),
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let facts = readings.and_then(|readings| {
            self.memory_facts(readings, width, height - BLOCK_HEADER_HEIGHT, palette)
        });
        block()
            .w_full()
            .child(
                self.block_name(Lane::Memory, BLOCK_VALUE_SIZE_MEMORY, readings, palette, cx)
                    .children(self.waits(Lane::Memory, readings, BLOCK_VALUE_SIZE, palette, cx)),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_stretch()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .items_stretch()
                            .child(self.block_chart(Lane::Memory, axis, width / 2.0, palette)),
                    )
                    .children(facts),
            )
    }

    /// The chart of a lane under its name, with the lines of the ruler, the selection and the
    /// pointer.
    pub(super) fn block_chart(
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
        let whole = match by_memory {
            true => Whole::Memory(latest.map_or(0, |sample| sample.memory.total)),
            // As tall as the chart of the processor.
            false => Whole::Processor(self.share_top(Lane::Cpu, axis)),
        };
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
                    .children(rows.into_iter().enumerate().map(|(index, row)| {
                        let icon = process_icon(self.icons.named(&row.name), palette);
                        program_row(index, row, icon, whole, palette, cx)
                    })),
            )
    }
}

/// A figure at the end of the header of a small block, with its icon.
fn small_figure(icon: IconName, color: Hsla, text: String) -> Div {
    h_flex()
        .flex_none()
        .items_center()
        .gap(px(4.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(Icon::new(icon).with_size(px(12.0)).text_color(color))
        .child(text)
}

/// The model of what a block shows, under its header, whole under the pointer.
pub(super) fn model_line(
    id: &'static str,
    text: String,
    palette: &Palette,
) -> impl IntoElement + use<> {
    let about = SharedString::from(text.clone());
    div()
        .id(id)
        .flex_none()
        .w_full()
        .h(px(MODEL_LINE_HEIGHT))
        .px(px(ROW_PADDING))
        .truncate()
        .text_size(px(TEXT_SM))
        .line_height(px(16.0))
        .text_color(palette.fg_muted)
        .child(text)
        .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
}

/// A part of the dashboard: its name over its chart.
pub(super) fn block() -> Div {
    v_flex().min_w_0().min_h_0().overflow_hidden()
}

/// Something centered at `at` of the width.
fn centered(element: Div, at: f32) -> Div {
    element
        .left(relative(at - 0.1))
        .w(relative(0.2))
        .justify_center()
}

/// What the bar of a program is a share of.
#[derive(Clone, Copy)]
enum Whole {
    /// The memory installed, in bytes.
    Memory(u64),
    /// This share of the processor.
    Processor(f32),
}

/// A program, with the bar of its share of the `whole`. One that does nothing is dimmed when they
/// go by the processor.
fn program_row(
    index: usize,
    row: ProgramRow,
    icon: Div,
    whole: Whole,
    palette: &Palette,
    cx: &mut Context<AppView>,
) -> impl IntoElement + use<> {
    let (hover, pressed) = (palette.hover, palette.pressed);
    let (lane, share, idle) = match whole {
        Whole::Memory(total) => {
            let used = row.memory.unwrap_or(0) as f64 / total.max(1) as f64;
            (Lane::Memory, used as f32, false)
        }
        Whole::Processor(top) => {
            let cpu = row.cpu.unwrap_or(0.0);
            (Lane::Cpu, cpu / 100.0 / top, cpu < IDLE)
        }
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
        .when(idle, |view| view.text_color(palette.fg_muted))
        .child(icon)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(px(8.0))
                .truncate()
                .child(row.name),
        )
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
