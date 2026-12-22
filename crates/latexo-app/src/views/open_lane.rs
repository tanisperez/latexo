//! What an open lane shows besides its chart: its details, a small lane for each part of the
//! resource (or the heat map of the processor's threads) and the processes using it, all over the
//! same time as the lanes.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::busiest::Resource;
use latexo_core::trace::{Axis, Run, trace};
use latexo_core::units::{nice_bytes, nice_ceiling};
use latexo_core::{Sample, SensorKind, SeriesKey};
use rust_i18n::t;

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::nav::Screen;
use crate::state::readings::{Readings, main_gpu};
use crate::theme::metrics::{
    BUSIEST_ROW_HEIGHT, HEAT_COLUMNS, HEAT_GAP, HEAT_HEIGHT, HEAT_MIN_HEIGHT, LANE_HEADER_WIDTH,
    LANE_MARGIN_RIGHT, PART_HEIGHT, PART_MIN_HEIGHT, ROW_PADDING, TEXT_AXIS, TEXT_BASE, TEXT_SM,
};
use crate::theme::{LatexoColors, Palette};

use super::root::AppView;
use super::widgets::{link, palette_mono};

/// The most parts shown: more would leave no room for the chart in the smallest window.
const MAX_PARTS: usize = 5;
/// The opacity of each level of the heat map, from idle to full.
const HEAT_LEVELS: [f32; 6] = [0.08, 0.24, 0.42, 0.60, 0.80, 1.0];
/// A thread under this share is resting.
const RESTING: f32 = 0.05;

/// One part of a resource: a disk, a sensor, the cache.
struct Part {
    label: String,
    value: String,
    main: SeriesKey,
    /// The second series, mirrored under the first.
    other: Option<SeriesKey>,
    max: f32,
}

impl AppView {
    /// The details of an open lane, as names and values.
    pub(super) fn lane_facts(
        &self,
        lane: Lane,
        axis: Axis,
        readings: Option<&Readings>,
        palette: &Palette,
    ) -> impl IntoElement {
        let facts = self
            .monitor
            .latest
            .as_deref()
            .map(|sample| self.facts(lane, sample, axis, readings))
            .unwrap_or_default();
        fact_rows(facts, palette).mt(px(12.0))
    }

    fn facts(
        &self,
        lane: Lane,
        sample: &Sample,
        axis: Axis,
        readings: Option<&Readings>,
    ) -> Vec<(String, String)> {
        let get = |key: &SeriesKey| readings.and_then(|readings| readings.get(key));
        let unit = self.settings.temperature_unit.into();
        let mut facts = Vec::new();
        let mut add = |name: std::borrow::Cow<str>, value: Option<String>| {
            if let Some(value) = value {
                facts.push((name.into_owned(), value));
            }
        };
        match lane {
            Lane::Cpu => {
                add(
                    t!("open.clock"),
                    get(&SeriesKey::CpuFrequency).map(|mhz| format::frequency(mhz as u64)),
                );
                add(
                    t!("open.load"),
                    sample
                        .cpu
                        .load_average
                        .map(|load| load.map(|value| format::decimal(value, 1)).join(" ")),
                );
                add(
                    t!("open.cores"),
                    self.monitor.info.as_ref().map(|info| {
                        t!(
                            "open.cores_value",
                            cores = info.physical_cores.unwrap_or(info.logical_cores),
                            threads = info.logical_cores
                        )
                        .into_owned()
                    }),
                );
            }
            Lane::Memory => {
                let memory = &sample.memory;
                add(t!("open.available"), Some(format::bytes(memory.available)));
                add(t!("open.free"), Some(format::bytes(memory.free)));
                add(t!("open.total"), Some(format::bytes(memory.total)));
            }
            Lane::Gpu => {
                if let Some(gpu) = sample.gpus.get(main_gpu(&self.monitor.history)) {
                    add(
                        t!("open.clock"),
                        gpu.frequency_mhz
                            .map(|mhz| format::frequency(u64::from(mhz))),
                    );
                    add(
                        t!("lane.memory"),
                        gpu.memory_used.zip(gpu.memory_total).map(|(used, total)| {
                            t!(
                                "open.used_of",
                                used = format::bytes(used),
                                total = format::bytes_round(total)
                            )
                            .into_owned()
                        }),
                    );
                    add(t!("open.power"), gpu.power.map(format::watts));
                }
            }
            Lane::Disk => {
                let disk = sample.disk_io.as_ref();
                add(t!("open.read"), disk.map(|d| format::bytes(d.read_total)));
                add(
                    t!("open.written"),
                    disk.map(|d| format::bytes(d.written_total)),
                );
            }
            Lane::Network => {
                let network = sample.network.as_ref();
                add(
                    t!("open.received"),
                    network.map(|n| format::bytes(n.received_session)),
                );
                add(
                    t!("open.sent"),
                    network.map(|n| format::bytes(n.sent_session)),
                );
            }
            Lane::Temperature => {
                add(
                    t!("open.highest"),
                    self.lane_peak(lane, axis)
                        .map(|celsius| format::temperature(celsius, unit)),
                );
                add(
                    t!("open.critical"),
                    sample
                        .sensors
                        .iter()
                        .find(|sensor| sensor.kind == Some(SensorKind::CpuPackage))
                        .and_then(|sensor| sensor.critical)
                        .map(|celsius| format::temperature(celsius, unit)),
                );
            }
            Lane::Energy => {
                let energy = &self.monitor.energy;
                let price = f64::from(self.settings.energy_price);
                add(t!("open.today"), Some(format::energy(energy.today_wh)));
                add(t!("open.month"), Some(format::energy(energy.month_wh)));
                add(
                    t!("open.month_cost"),
                    Some(format::money(
                        latexo_core::energy::cost(energy.month_wh, price),
                        &self.settings.currency,
                    )),
                );
            }
        }
        facts
    }

    /// The parts of an open lane, under its chart.
    pub(super) fn lane_parts(
        &self,
        lane: Lane,
        axis: Axis,
        readings: Option<&Readings>,
        width: f32,
        palette: &Palette,
    ) -> Vec<AnyElement> {
        if lane == Lane::Cpu {
            return vec![self.heat_map(axis, readings, palette)];
        }
        self.parts(lane, axis, readings)
            .into_iter()
            .take(MAX_PARTS)
            .map(|part| {
                let plot = self.series_plot(
                    &part.main,
                    part.other.as_ref(),
                    true,
                    part.max,
                    self.shown(axis),
                    width,
                    palette.lane(lane),
                    palette,
                );
                h_flex()
                    .h(px(PART_HEIGHT))
                    .min_h(px(PART_MIN_HEIGHT))
                    .flex_shrink_1()
                    .border_t_1()
                    .border_color(palette.border)
                    .child(
                        h_flex()
                            .w(px(LANE_HEADER_WIDTH))
                            .h_full()
                            .flex_none()
                            .px(px(ROW_PADDING))
                            .gap(px(8.0))
                            .items_center()
                            .border_r_1()
                            .border_color(palette.border)
                            .text_size(px(TEXT_SM))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(palette.fg_muted)
                                    .child(part.label),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .font_family(palette_mono())
                                    .child(part.value),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .mr(px(LANE_MARGIN_RIGHT))
                            .child(plot),
                    )
                    .into_any_element()
            })
            .collect()
    }

    fn parts(&self, lane: Lane, axis: Axis, readings: Option<&Readings>) -> Vec<Part> {
        let Some(sample) = self.monitor.latest.as_deref() else {
            return Vec::new();
        };
        let unit = self.settings.temperature_unit.into();
        let get = |key: &SeriesKey| readings.and_then(|readings| readings.get(key));
        let written = |value: Option<f32>, write: &dyn Fn(f32) -> String| {
            value.map_or_else(|| t!("common.dash").into_owned(), write)
        };
        let single =
            |label: String, key: SeriesKey, max: f32, write: &dyn Fn(f32) -> String| Part {
                label,
                value: written(get(&key), write),
                main: key,
                other: None,
                max,
            };
        let share = |value: f32| format::percent(value, 0);
        let bytes = |value: f32| format::bytes(value as u64);
        let celsius = |value: f32| format::temperature(value, unit);
        let peak = |key: &SeriesKey| f64::from(self.peak(key, axis));
        let pair = |label: String, main: SeriesKey, other: SeriesKey| {
            let top = nice_bytes(peak(&main).max(peak(&other)), 100.0 * 1024.0);
            let sum = get(&main).zip(get(&other)).map(|(a, b)| a + b);
            Part {
                label,
                value: written(sum, &|value| format::rate(f64::from(value))),
                main,
                other: Some(other),
                max: top as f32,
            }
        };
        let mut parts = Vec::new();
        match lane {
            Lane::Cpu => {}
            Lane::Memory => {
                let total = sample.memory.total as f32;
                parts.push(single(
                    t!("open.programs").into_owned(),
                    SeriesKey::MemoryUsed,
                    total,
                    &bytes,
                ));
                parts.push(single(
                    t!("open.cache").into_owned(),
                    SeriesKey::MemoryCached,
                    total,
                    &bytes,
                ));
                if sample.memory.swap_total > 0 {
                    parts.push(single(
                        t!("open.swap").into_owned(),
                        SeriesKey::SwapUsed,
                        sample.memory.swap_total as f32,
                        &bytes,
                    ));
                }
            }
            Lane::Gpu => {
                let index = main_gpu(&self.monitor.history);
                let Some(gpu) = sample.gpus.get(index) else {
                    return parts;
                };
                for engine in &gpu.engines {
                    parts.push(single(
                        engine_label(&engine.name),
                        SeriesKey::GpuEngine(engine.name.clone()),
                        1.0,
                        &share,
                    ));
                }
                parts.truncate(MAX_PARTS - 2);
                if let Some(total) = gpu.memory_total {
                    parts.push(single(
                        t!("lane.memory").into_owned(),
                        SeriesKey::GpuMemory(index),
                        total as f32,
                        &bytes,
                    ));
                }
                if gpu.temperature.is_some() {
                    parts.push(single(
                        t!("lane.temperature").into_owned(),
                        SeriesKey::GpuTemperature(index),
                        100.0,
                        &celsius,
                    ));
                }
            }
            Lane::Disk => {
                let mut devices: Vec<&str> = sample
                    .disk_io
                    .iter()
                    .flat_map(|disk| &disk.devices)
                    .map(|device| device.name.as_str())
                    .collect();
                // The busiest first, so the ones left out are the idle partitions.
                let busy = |name: &str| {
                    peak(&SeriesKey::DeviceRead(name.into()))
                        + peak(&SeriesKey::DeviceWrite(name.into()))
                };
                devices.sort_by(|a, b| busy(b).total_cmp(&busy(a)).then(a.cmp(b)));
                devices.truncate(MAX_PARTS);
                devices.sort_unstable();
                for name in devices {
                    parts.push(pair(
                        name.to_string(),
                        SeriesKey::DeviceRead(name.into()),
                        SeriesKey::DeviceWrite(name.into()),
                    ));
                }
            }
            Lane::Network => {
                let interfaces = sample.network.iter().flat_map(|n| &n.interfaces);
                for interface in interfaces.filter(|interface| interface.is_active()) {
                    let name = &interface.name;
                    let label = match &interface.address {
                        Some(address) => format!("{name}, {address}"),
                        None => name.clone(),
                    };
                    parts.push(pair(
                        label,
                        SeriesKey::InterfaceReceived(name.clone()),
                        SeriesKey::InterfaceSent(name.clone()),
                    ));
                }
            }
            Lane::Temperature => {
                let mut kinds = Vec::new();
                for sensor in &sample.sensors {
                    // One per kind: the first sensor of a drive or a board is the main one.
                    let kind = match sensor.kind {
                        Some(
                            kind @ (SensorKind::Gpu | SensorKind::Storage | SensorKind::Board),
                        ) => kind,
                        _ => continue,
                    };
                    if kinds.contains(&kind) {
                        continue;
                    }
                    kinds.push(kind);
                    parts.push(single(
                        sensor.label.clone(),
                        SeriesKey::Sensor(sensor.label.clone()),
                        100.0,
                        &celsius,
                    ));
                }
                for fan in &sample.fans {
                    let key = SeriesKey::Fan(fan.label.clone());
                    let max = nice_ceiling(peak(&key), 1000.0) as f32;
                    parts.push(single(fan.label.clone(), key, max, &|rpm| {
                        format::rpm(rpm.max(0.0) as u32)
                    }));
                }
            }
            Lane::Energy => {
                let index = main_gpu(&self.monitor.history);
                for (label, key) in [
                    (t!("lane.cpu"), SeriesKey::PowerCpu),
                    (t!("lane.gpu"), SeriesKey::GpuPower(index)),
                ] {
                    if self.monitor.history.series(&key).is_some() {
                        let max = nice_ceiling(peak(&key), 20.0) as f32;
                        parts.push(single(label.into_owned(), key, max, &format::watts));
                    }
                }
                if sample.power.battery.is_some() {
                    parts.push(single(
                        t!("open.battery").into_owned(),
                        SeriesKey::BatteryCharge,
                        1.0,
                        &share,
                    ));
                }
            }
        }
        parts
    }

    /// Every thread of the processor over the time of the lanes, a row per thread.
    fn heat_map(&self, axis: Axis, readings: Option<&Readings>, palette: &Palette) -> AnyElement {
        let history = self.shown_history();
        let threads = self.logical_cores();
        let rows: Vec<Vec<Run>> = (0..threads)
            .map(|core| {
                let Some(series) = history.series(&SeriesKey::Core(core)) else {
                    return Vec::new();
                };
                trace(
                    history.times(),
                    |index| series.at(index),
                    axis,
                    HEAT_COLUMNS,
                    self.max_step(),
                )
            })
            .collect();
        let color = palette.lane(Lane::Cpu);
        let map = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    paint_heat(&rows, color, bounds, window)
                });
            },
        )
        .size_full();
        let usage: Vec<(usize, f32)> = (0..threads)
            .filter_map(|core| Some((core, readings?.get(&SeriesKey::Core(core))?)))
            .collect();
        let busiest = usage.iter().max_by(|a, b| a.1.total_cmp(&b.1));
        let resting = usage.iter().filter(|(_, usage)| *usage < RESTING).count();
        let latest = self.monitor.latest.as_deref();
        let hottest = latest.and_then(|sample| sample.cpu.hottest_core());
        let mut facts = Vec::new();
        if let Some((core, usage)) = busiest {
            facts.push((
                t!("open.busiest").into_owned(),
                t!(
                    "open.thread_value",
                    thread = core + 1,
                    usage = format::percent(*usage, 0)
                )
                .into_owned(),
            ));
            facts.push((
                t!("open.resting").into_owned(),
                t!("open.resting_value", count = resting, total = threads).into_owned(),
            ));
        }
        if let Some((core, celsius)) = hottest {
            facts.push((
                t!("open.hottest").into_owned(),
                t!(
                    "open.thread_value",
                    thread = core + 1,
                    usage = format::temperature(celsius, self.settings.temperature_unit.into())
                )
                .into_owned(),
            ));
        }
        h_flex()
            .h(px(HEAT_HEIGHT))
            .min_h(px(HEAT_MIN_HEIGHT))
            .flex_shrink_1()
            .border_t_1()
            .border_color(palette.border)
            .child(
                v_flex()
                    .w(px(LANE_HEADER_WIDTH))
                    .h_full()
                    .flex_none()
                    .px(px(ROW_PADDING))
                    .py(px(10.0))
                    .border_r_1()
                    .border_color(palette.border)
                    .child(
                        div()
                            .mb(px(6.0))
                            .text_size(px(TEXT_BASE))
                            .font_weight(FontWeight::MEDIUM)
                            .child(t!("open.threads", count = threads).into_owned()),
                    )
                    .child(fact_rows(facts, palette))
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .gap(px(6.0))
                            .items_center()
                            .font_family(palette_mono())
                            .text_size(px(TEXT_AXIS))
                            .text_color(palette.fg_muted)
                            .child(format::percent(0.0, 0))
                            .children(HEAT_LEVELS.map(|level| {
                                div()
                                    .flex_1()
                                    .h(px(8.0))
                                    .rounded(px(HEAT_GAP))
                                    .bg(color.opacity(level))
                            }))
                            .child(format::percent(1.0, 0)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .py(px(6.0))
                    .mr(px(LANE_MARGIN_RIGHT))
                    .child(map),
            )
            .into_any_element()
    }

    /// The row with the most active processes: of the processor, or of the open lane.
    pub(super) fn busiest_row(
        &self,
        open: Option<Lane>,
        axis: Axis,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let resource = match open {
            None | Some(Lane::Cpu) => Resource::Cpu,
            Some(Lane::Memory) => Resource::Memory,
            Some(Lane::Gpu) => Resource::Gpu,
            Some(Lane::Disk) => Resource::Disk,
            Some(Lane::Network | Lane::Temperature | Lane::Energy) => return None,
        };
        let value = |value: f32| match resource {
            Resource::Cpu => format::percent_value(f64::from(value), 1),
            Resource::Memory => format::bytes(value as u64),
            Resource::Gpu => format::percent(value, 0),
            Resource::Disk => format::rate(f64::from(value)),
        };
        let (label, processes) = self.busiest_processes(resource, axis);
        Some(
            h_flex()
                .h(px(BUSIEST_ROW_HEIGHT))
                .map(|row| match open {
                    // The smallest window has no room for it whole under the heat map.
                    Some(_) => row.flex_shrink_1().min_h(px(PART_MIN_HEIGHT)),
                    None => row.flex_none(),
                })
                .items_center()
                .when(open.is_some(), |row| {
                    row.border_t_1().border_color(palette.border)
                })
                .child(
                    div()
                        .w(px(LANE_HEADER_WIDTH))
                        .flex_none()
                        .px(px(ROW_PADDING))
                        .map(|text| match open {
                            None => text.font_weight(FontWeight::MEDIUM),
                            Some(_) => text.text_size(px(TEXT_SM)).text_color(palette.fg_muted),
                        })
                        .child(label),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .gap(px(24.0))
                        .pl(px(8.0))
                        .children(processes.into_iter().map(|(name, used)| {
                            h_flex()
                                .flex_none()
                                .items_baseline()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(SharedString::from(name)),
                                )
                                .child(
                                    div()
                                        .font_family(palette_mono())
                                        .text_size(px(TEXT_SM))
                                        .text_color(palette.fg_muted)
                                        .child(value(used)),
                                )
                        })),
                )
                .child(
                    div().flex_none().mx(px(ROW_PADDING)).child(
                        link("charts-processes", t!("charts.see_processes"), palette).on_click(
                            cx.listener(|view, _, _, cx| view.show(Screen::Processes, cx)),
                        ),
                    ),
                ),
        )
    }
}

fn paint_heat(rows: &[Vec<Run>], color: Hsla, bounds: Bounds<Pixels>, window: &mut Window) {
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let (column, row) = (
        width / HEAT_COLUMNS as f32,
        height / rows.len().max(1) as f32,
    );
    // Many threads in little room lose the space between them before their color.
    let gap = if row > 3.0 * HEAT_GAP { HEAT_GAP } else { 0.0 };
    for (index, runs) in rows.iter().enumerate() {
        for (x, usage) in runs.iter().flatten() {
            let level = (usage.clamp(0.0, 1.0) * HEAT_LEVELS.len() as f32) as usize;
            let level = HEAT_LEVELS[level.min(HEAT_LEVELS.len() - 1)];
            let cell = Bounds::new(
                bounds.origin + point(px(x * width - column), px(index as f32 * row)),
                size(px(column - HEAT_GAP), px(row - gap)),
            );
            window.paint_quad(fill(cell, color.opacity(level)).corner_radii(px(1.0)));
        }
    }
}

/// The name of an engine of the graphics card, as the drivers call it.
fn engine_label(name: &str) -> String {
    match name {
        "render" | "gfx" => t!("open.engine_3d").into_owned(),
        "compute" => t!("open.engine_compute").into_owned(),
        "video" => t!("open.engine_video").into_owned(),
        "dec" => t!("open.engine_decode").into_owned(),
        "enc" => t!("open.engine_encode").into_owned(),
        "copy" => t!("open.engine_copy").into_owned(),
        "video-enhance" => t!("open.engine_enhance").into_owned(),
        other => other.to_string(),
    }
}

/// Names and values, one per line.
fn fact_rows(facts: Vec<(String, String)>, palette: &Palette) -> Div {
    v_flex()
        .w_full()
        .flex_none()
        .gap(px(3.0))
        .text_size(px(TEXT_SM))
        .line_height(px(16.0))
        .children(facts.into_iter().map(|(name, value)| {
            h_flex()
                .justify_between()
                .gap(px(8.0))
                .whitespace_nowrap()
                .child(div().text_color(palette.fg_muted).child(name))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(palette_mono())
                        .child(value),
                )
        }))
}
