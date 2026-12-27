//! The threads of the processor, next to its chart on the dashboard, in the four views of the
//! settings: meters, a heat map, tiles and a summary. The blue is the usage, and the color of a
//! temperature tells its range.

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::SeriesKey;
use latexo_core::trace::{Axis, cells};
use latexo_core::units::{Heat, TemperatureUnit};
use rust_i18n::t;
use telaio_ui::components::{SegmentedControl, SegmentedItem};

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::readings::Readings;
use crate::state::settings::{ThreadsView, save_settings};
use crate::theme::metrics::{
    CORE_HEAT_WIDTH, CORE_HEAT_WIDTH_LARGE, CORE_HEAT_WIDTH_MANY, CORE_NUMBER_WIDTH,
    CORE_NUMBER_WIDTH_LARGE, CORE_ROW_LARGE_HEIGHT, CORE_ROW_MAX_HEIGHT, CORE_ROW_MIN_HEIGHT,
    CORE_TEXT_LARGE, CORE_VALUE_WIDTH, CORE_VALUE_WIDTH_LARGE, CORES_COUNT_WIDTH,
    CORES_FOOT_HEIGHT, CORES_HEADER_HEIGHT, CORES_LARGE_WINDOW, CORES_WIDTH, CORES_WIDTH_WIDE,
    CORES_WINDOW, LEGEND_DOT, METER_GAP, METER_SEGMENT, METER_SHARE, METER_SHARE_MANY, RADIUS_SM,
    ROW_PADDING, STATUS_BAR_HEIGHT, STRIP_SHARE, SUMMARY_FACT_HEIGHT, SUMMARY_HEAT_HEIGHT,
    SUMMARY_WIDTH, TEXT_AXIS, TEXT_CHIP, TEXT_SM, TILE_BAR_HEIGHT, TILE_GAP, TILE_GAP_MANY,
    TILE_LARGE_HEIGHT, TILE_TALL_HEIGHT, TILE_TEXT, TILE_TEXT_LARGE, TITLE_BAR_HEIGHT,
};
use crate::theme::{LatexoColors, Palette};

use super::root::AppView;
use super::widgets::palette_mono;

/// The most threads in two columns, more go in four.
const THREADS_IN_TWO: usize = 32;
/// The most threads with their number under their bar in the summary.
const THREADS_NUMBERED: usize = 24;
/// The cells of a strip of the heat map, and with four columns.
const STRIP_CELLS: usize = 44;
const STRIP_CELLS_MANY: usize = 16;
/// The peak of a meter is the one of this time, in seconds.
const PEAK_SECS: f64 = 60.0;
/// The opacity of the peak of a meter.
const PEAK: f32 = 0.32;
/// The opacity of a cell without usage. The rest goes with the square root of the usage, so a low
/// one also shows.
const CELL_LEAST: f32 = 0.08;
/// The opacity of the temperature under a tile, in the dark and in the light.
const TINT: (f32, f32) = (0.17, 0.13);
/// What the summary counts as a busy thread.
const HALF: f32 = 0.5;

/// How the figures of the threads are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Figures {
    /// In four columns, with the temperature without its unit.
    Many,
    Small,
    /// In a large window.
    Large,
}

impl Figures {
    fn fitting(many: bool, row: f32, window: f32) -> Self {
        if many {
            Self::Many
        } else if window >= CORES_LARGE_WINDOW && row >= CORE_ROW_LARGE_HEIGHT {
            Self::Large
        } else {
            Self::Small
        }
    }

    /// The size of the text, and the widths of the number, the usage and the temperature.
    fn sizes(self) -> (f32, f32, f32, f32) {
        let (number, value) = (CORE_NUMBER_WIDTH, CORE_VALUE_WIDTH);
        match self {
            Self::Many => (TEXT_SM, number, value, CORE_HEAT_WIDTH_MANY),
            Self::Small => (TEXT_SM, number, value, CORE_HEAT_WIDTH),
            Self::Large => (
                CORE_TEXT_LARGE,
                CORE_NUMBER_WIDTH_LARGE,
                CORE_VALUE_WIDTH_LARGE,
                CORE_HEAT_WIDTH_LARGE,
            ),
        }
    }
}

/// What a tile has room for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tile {
    /// Two lines: the number and the temperature over the usage.
    Tall,
    /// The three in one line.
    Line,
    /// Only the usage.
    Tiny,
}

impl Tile {
    /// The tiles in a row, for this many threads.
    fn columns(threads: usize) -> usize {
        match threads {
            0..=16 => 4,
            17..=32 => 8,
            _ => 16,
        }
    }

    fn fitting(threads: usize, height: f32) -> Self {
        if Self::columns(threads) > 4 {
            Self::Tiny
        } else if height >= TILE_TALL_HEIGHT {
            Self::Tall
        } else {
            Self::Line
        }
    }
}

/// One thread at the moment read.
struct Thread {
    number: usize,
    /// 0 to 1.
    usage: Option<f32>,
    /// The highest usage of the last minute.
    peak: Option<f32>,
    /// The one of its core.
    celsius: Option<f32>,
}

impl AppView {
    /// The core of each thread, by its place in `CpuSample::physical_cores`.
    pub(super) fn threads_shown(&self) -> Vec<usize> {
        let Some(sample) = self.monitor.latest.as_deref() else {
            return Vec::new();
        };
        let mut found = vec![0; sample.cpu.cores.len()];
        for (core, threads) in sample.cpu.physical_cores().into_iter().enumerate() {
            for thread in threads {
                found[thread] = core;
            }
        }
        found
    }

    /// The processor by its threads: its name and clock, each thread, and the load.
    pub(super) fn threads(
        &self,
        axis: Axis,
        readings: Option<&Readings>,
        window: gpui_kit::gpui::Size<Pixels>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let latest = self.monitor.latest.as_deref();
        // From the last sample: the columns stay in place over a moment without temperatures.
        let warm = latest.is_some_and(|sample| sample.cpu.hottest_core().is_some());
        let read = |key: SeriesKey| readings.and_then(|readings| readings.get(&key));
        let threads: Vec<Thread> = self
            .threads_shown()
            .into_iter()
            .enumerate()
            .map(|(number, core)| Thread {
                number,
                usage: read(SeriesKey::Core(number)),
                peak: readings
                    .and_then(|readings| readings.recent_peak(&SeriesKey::Core(number), PEAK_SECS)),
                celsius: read(SeriesKey::CoreTemperature(core)),
            })
            .collect();
        let least = match threads.len() > THREADS_IN_TWO {
            true => CORES_WIDTH_WIDE,
            false => CORES_WIDTH,
        };
        // It grows with the window, as the chart next to it.
        let window_width = f32::from(window.width);
        let width = least * (window_width / CORES_WINDOW).max(1.0);
        let bars = TITLE_BAR_HEIGHT + STATUS_BAR_HEIGHT;
        let height = (f32::from(window.height) - bars) * self.settings.charts_split
            - CORES_HEADER_HEIGHT
            - CORES_FOOT_HEIGHT;
        let body = match self.settings.threads_view {
            ThreadsView::Meters | ThreadsView::Heatmap => self
                .thread_rows(&threads, warm, axis, height, window_width, palette)
                .into_any_element(),
            ThreadsView::Tiles => self
                .thread_tiles(&threads, height, palette)
                .into_any_element(),
            ThreadsView::Summary => self
                .thread_summary(&threads, warm, height, palette)
                .into_any_element(),
        };
        v_flex()
            .flex_none()
            .w(px(width))
            .px(px(ROW_PADDING))
            .border_l_1()
            .border_color(palette.border)
            .text_size(px(TEXT_SM))
            .child(self.threads_header(readings, width, palette, cx))
            .child(body)
            .child(self.threads_foot(warm, palette))
    }

    /// The model of the processor, its cores, its clock and the views.
    fn threads_header(
        &self,
        readings: Option<&Readings>,
        width: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let info = self.monitor.info.as_ref();
        let clock = readings.and_then(|readings| readings.get(&SeriesKey::CpuFrequency));
        let model = info.map(|info| format::processor(&info.cpu_brand));
        let count = info.map(|info| {
            t!(
                "charts.cores",
                cores = info.physical_cores.unwrap_or(info.logical_cores),
                threads = info.logical_cores
            )
            .into_owned()
        });
        let about = [model.clone(), count.clone()];
        let about = SharedString::from(about.into_iter().flatten().collect::<Vec<_>>().join(", "));
        h_flex()
            .flex_none()
            .h(px(CORES_HEADER_HEIGHT))
            .items_center()
            .gap(px(10.0))
            .whitespace_nowrap()
            .child(
                div()
                    .id("processor")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .children(model)
                    .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx)),
            )
            .children(
                count
                    .filter(|_| width >= CORES_COUNT_WIDTH)
                    .map(|count| div().flex_none().text_color(palette.fg_muted).child(count)),
            )
            .children(clock.map(|mhz| {
                div()
                    .flex_none()
                    .font_family(palette_mono())
                    .font_weight(FontWeight::MEDIUM)
                    .child(format::frequency(mhz as u64))
            }))
            .child(div().flex_none().child(self.threads_views(cx)))
    }

    fn threads_views(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shown = self.settings.threads_view;
        ThreadsView::ALL.into_iter().fold(
            SegmentedControl::new("threads-view"),
            |control, choice| {
                let weak = cx.weak_entity();
                let (label, icon) = match choice {
                    ThreadsView::Meters => (t!("charts.threads_meters"), IconName::TextAlignStart),
                    ThreadsView::Heatmap => (t!("charts.threads_heatmap"), IconName::Grid3x3),
                    ThreadsView::Tiles => (t!("charts.threads_tiles"), IconName::LayoutGrid),
                    ThreadsView::Summary => {
                        (t!("charts.threads_summary"), IconName::ChartNoAxesColumn)
                    }
                };
                control.item(
                    SegmentedItem::new(label.into_owned())
                        .icon(Icon::new(icon))
                        .icon_only(true)
                        .selected(shown == choice)
                        .on_click(move |_, cx| {
                            let _ = weak.update(cx, |view, cx| {
                                view.settings.threads_view = choice;
                                save_settings(&view.settings);
                                cx.notify();
                            });
                        }),
                )
            },
        )
    }

    /// The colors of the temperatures, and the load average on the systems that have it.
    fn threads_foot(&self, warm: bool, palette: &Palette) -> impl IntoElement + use<> {
        let latest = self.monitor.latest.as_deref();
        let load = latest.and_then(|sample| sample.cpu.load_average);
        let unit = TemperatureUnit::from(self.settings.temperature_unit);
        let legend = Heat::ALL.into_iter().filter(|_| warm).map(|heat| {
            let from = |heat: Heat| {
                let celsius = heat.from_celsius().unwrap_or_default();
                format::temperature(celsius, unit)
            };
            let text = match heat {
                Heat::Cool => format!("<{}", without_unit(&from(Heat::Warm))),
                Heat::Critical => from(heat),
                _ => without_unit(&from(heat)).to_string(),
            };
            h_flex()
                .flex_none()
                .items_center()
                .gap(px(5.0))
                .child(
                    div()
                        .size(px(LEGEND_DOT))
                        .rounded(px(2.0))
                        .bg(palette.heat(heat)),
                )
                .child(text)
        });
        h_flex()
            .flex_none()
            .h(px(CORES_FOOT_HEIGHT))
            .items_center()
            .gap(px(12.0))
            .whitespace_nowrap()
            .text_color(palette.fg_muted)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .gap(px(10.0))
                    .font_family(palette_mono())
                    .text_size(px(TEXT_CHIP))
                    .children(legend),
            )
            .children(load.map(|_| t!("open.load").into_owned()))
            .children(load.map(|load| {
                div()
                    .font_family(palette_mono())
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.fg)
                    .child(load.map(|value| format::decimal(value, 2)).join("  "))
            }))
    }

    /// A row per thread, with its meter or its strip of the heat map.
    fn thread_rows(
        &self,
        threads: &[Thread],
        warm: bool,
        axis: Axis,
        height: f32,
        window: f32,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let many = threads.len() > THREADS_IN_TWO;
        let (columns, gap) = if many { (4, 14.0) } else { (2, 24.0) };
        let rows = threads.len().div_ceil(columns).max(1);
        let figures = Figures::fitting(many, height / rows as f32, window);
        let history = self.shown_history();
        let map = self.settings.threads_view == ThreadsView::Heatmap;
        let strip = map.then(|| {
            let count = if many { STRIP_CELLS_MANY } else { STRIP_CELLS };
            cells(history.times(), axis, count)
        });
        let share = match (map, many) {
            (true, _) => STRIP_SHARE,
            (false, true) => METER_SHARE_MANY,
            (false, false) => METER_SHARE,
        };
        let bar = |thread: &Thread| Bar {
            shape: match &strip {
                Some(strip) => Shape::Strip(
                    strip
                        .iter()
                        .map(|cell| history.max_in(&SeriesKey::Core(thread.number), cell.clone()))
                        .collect(),
                ),
                None => Shape::meter(thread, false),
            },
            color: palette.lane(Lane::Cpu),
            track: palette.border,
        };
        h_flex()
            .id("threads")
            .flex_1()
            .min_h_0()
            .w_full()
            .items_stretch()
            .gap(px(gap))
            .overflow_y_scroll()
            .children(threads.chunks(rows).map(|chunk| {
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .min_h(px(rows as f32 * CORE_ROW_MIN_HEIGHT))
                    .justify_center()
                    .children(chunk.iter().map(|thread| {
                        self.thread_row(thread, warm, bar(thread), share, figures, palette)
                    }))
                    // The last column is as tall as the others.
                    .children(
                        (chunk.len()..rows).map(|_| div().flex_1().max_h(px(CORE_ROW_MAX_HEIGHT))),
                    )
            }))
    }

    /// A thread: its number, its bar, its usage and the temperature of its core.
    fn thread_row(
        &self,
        thread: &Thread,
        warm: bool,
        bar: Bar,
        share: f32,
        figures: Figures,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let many = figures == Figures::Many;
        let (size, number, value, heat) = figures.sizes();
        let figure = |width: f32| {
            h_flex()
                .flex_none()
                .w(px(width))
                .justify_end()
                .font_weight(FontWeight::MEDIUM)
        };
        h_flex()
            .flex_1()
            .min_h(px(CORE_ROW_MIN_HEIGHT))
            .max_h(px(CORE_ROW_MAX_HEIGHT))
            .items_center()
            .gap(px(if many { 5.0 } else { 10.0 }))
            .whitespace_nowrap()
            .font_family(palette_mono())
            .text_size(px(size))
            .line_height(relative(1.15))
            .child(
                div()
                    .flex_none()
                    .w(px(number))
                    .text_color(palette.fg_muted)
                    .child(thread.number.to_string()),
            )
            .child(div().flex_1().min_w_0().h(relative(share)).child(bar))
            .child(figure(value).children(thread.usage.map(|usage| format::percent(usage, 0))))
            .children(warm.then(|| {
                figure(heat).children(thread.celsius.map(|celsius| {
                    let text = self.lane_value(Lane::Temperature, celsius);
                    div()
                        .text_color(palette.heat(Heat::of(celsius)))
                        // Without the unit, for the bars to have some room.
                        .child(match many {
                            true => format!("{}°", without_unit(&text)),
                            false => text,
                        })
                }))
            }))
    }

    /// A tile per thread, in the color of its temperature, with its usage at the bottom.
    fn thread_tiles(
        &self,
        threads: &[Thread],
        height: f32,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let columns = Tile::columns(threads.len());
        let gap = if columns > 8 { TILE_GAP_MANY } else { TILE_GAP };
        let rows = threads.len().div_ceil(columns).max(1);
        let tall = (height - gap * (rows - 1) as f32) / rows as f32;
        let tile = Tile::fitting(threads.len(), tall);
        let size = if tall >= TILE_LARGE_HEIGHT {
            TILE_TEXT_LARGE
        } else {
            TILE_TEXT
        };
        v_flex()
            .id("threads")
            .flex_1()
            .min_h_0()
            .w_full()
            .gap(px(gap))
            .overflow_y_scroll()
            .children(threads.chunks(columns).map(|chunk| {
                h_flex()
                    .flex_1()
                    .min_h(px(CORE_ROW_MIN_HEIGHT + TILE_BAR_HEIGHT))
                    .w_full()
                    .items_stretch()
                    .gap(px(gap))
                    .children(
                        chunk
                            .iter()
                            .map(|thread| self.thread_tile(thread, tile, size, palette)),
                    )
                    .children((chunk.len()..columns).map(|_| div().flex_1()))
            }))
    }

    fn thread_tile(
        &self,
        thread: &Thread,
        tile: Tile,
        size: f32,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let heat = thread
            .celsius
            .map(|celsius| palette.heat(Heat::of(celsius)));
        let tint = if palette.dark { TINT.0 } else { TINT.1 };
        let number = div()
            .font_family(palette_mono())
            .text_size(px(TEXT_CHIP))
            .text_color(palette.fg_muted)
            .child(thread.number.to_string());
        let celsius = thread.celsius.zip(heat).map(|(celsius, color)| {
            div()
                .font_family(palette_mono())
                .text_size(px(TEXT_CHIP))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(self.lane_value(Lane::Temperature, celsius))
        });
        let usage = |size: f32| {
            div()
                .text_size(px(size))
                .line_height(relative(1.1))
                .font_weight(FontWeight::SEMIBOLD)
                .children(thread.usage.map(|usage| format::percent(usage, 0)))
        };
        let line = || h_flex().w_full().items_center().justify_between();
        let content = match tile {
            Tile::Tall => v_flex()
                .justify_between()
                .px(px(9.0))
                .pt(px(5.0))
                .pb(px(TILE_BAR_HEIGHT + 4.0))
                .child(line().child(number).children(celsius))
                .child(usage(size)),
            Tile::Line => v_flex()
                .justify_center()
                .px(px(9.0))
                .pb(px(TILE_BAR_HEIGHT))
                .child(line().child(number).child(usage(TEXT_SM)).children(celsius)),
            Tile::Tiny => v_flex()
                .justify_center()
                .items_center()
                .pb(px(TILE_BAR_HEIGHT))
                .child(usage(TEXT_SM)),
        };
        let about = self.thread_about(thread);
        div()
            .id(("tile", thread.number))
            .relative()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .rounded(px(RADIUS_SM))
            .bg(palette.hover)
            .whitespace_nowrap()
            .children(heat.map(|color| div().absolute().inset_0().bg(color.opacity(tint))))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .h(px(TILE_BAR_HEIGHT))
                    .w(relative(thread.usage.unwrap_or(0.0).clamp(0.0, 1.0)))
                    .bg(palette.lane(Lane::Cpu)),
            )
            .child(content.relative().size_full())
            .when(tile == Tile::Tiny, |tile| {
                tile.tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
            })
    }

    /// Which thread it is, its usage and its temperature, for the views without room for them.
    fn thread_about(&self, thread: &Thread) -> SharedString {
        let usage = thread.usage.map(|usage| format::percent(usage, 0));
        let celsius = thread
            .celsius
            .map(|celsius| self.lane_value(Lane::Temperature, celsius));
        let values: Vec<String> = [usage, celsius].into_iter().flatten().collect();
        thread_value(thread.number, values.join(", ")).into()
    }

    /// A bar per thread over the color of its temperature, and what stands out.
    fn thread_summary(
        &self,
        threads: &[Thread],
        warm: bool,
        height: f32,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let numbered = threads.len() <= THREADS_NUMBERED;
        let bars = threads.iter().map(|thread| {
            let about = self.thread_about(thread);
            v_flex()
                .id(("thread-bar", thread.number))
                .flex_1()
                .min_w_0()
                .gap(px(4.0))
                .child(div().flex_1().min_h_0().w_full().child(Bar {
                    shape: Shape::meter(thread, true),
                    color: palette.lane(Lane::Cpu),
                    track: palette.border,
                }))
                .children(warm.then(|| {
                    div()
                        .flex_none()
                        .h(px(SUMMARY_HEAT_HEIGHT))
                        .rounded(px(2.0))
                        .bg(match thread.celsius {
                            Some(celsius) => palette.heat(Heat::of(celsius)),
                            None => palette.border,
                        })
                }))
                .children(numbered.then(|| {
                    div()
                        .flex_none()
                        .text_center()
                        .font_family(palette_mono())
                        .text_size(px(TEXT_AXIS))
                        .line_height(px(13.0))
                        .text_color(palette.fg_muted)
                        .child(thread.number.to_string())
                }))
                .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
        });
        let busiest = highest(threads, |thread| thread.usage);
        let hottest = highest(threads, |thread| thread.celsius);
        let busy = threads
            .iter()
            .filter(|thread| thread.usage.is_some_and(|usage| usage > HALF))
            .count();
        let facts = [
            busiest.map(|(number, usage)| {
                let value = thread_value(number, format::percent(usage, 0));
                (t!("open.busiest").into_owned(), value, palette.fg)
            }),
            hottest.map(|(number, celsius)| {
                let value = thread_value(number, self.lane_value(Lane::Temperature, celsius));
                let color = palette.heat(Heat::of(celsius));
                (t!("open.hottest").into_owned(), value, color)
            }),
            busiest.map(|_| {
                let name = t!("charts.over_half", share = format::percent(HALF, 0)).into_owned();
                let value = t!("open.resting_value", count = busy, total = threads.len());
                (name, value.into_owned(), palette.fg)
            }),
        ];
        let room = (height / SUMMARY_FACT_HEIGHT).max(1.0) as usize;
        h_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .items_stretch()
            .gap(px(22.0))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_stretch()
                    .gap(px(if numbered { 5.0 } else { 1.0 }))
                    .children(bars),
            )
            .child(
                v_flex()
                    .flex_none()
                    .w(px(SUMMARY_WIDTH))
                    .justify_around()
                    .whitespace_nowrap()
                    .children(facts.into_iter().flatten().take(room).map(
                        |(name, value, color)| {
                            v_flex()
                                .line_height(relative(1.4))
                                .child(div().text_color(palette.fg_muted).child(name))
                                .child(
                                    div()
                                        .font_family(palette_mono())
                                        .text_size(px(CORE_TEXT_LARGE))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(color)
                                        .child(value),
                                )
                        },
                    )),
            )
    }
}

/// `46` of `46 °C`.
fn without_unit(text: &str) -> &str {
    text.split_once(' ').map_or(text, |(value, _)| value)
}

/// `thread 4, 48 °C`.
fn thread_value(thread: usize, value: String) -> String {
    t!("open.thread_value", thread = thread, usage = value).into_owned()
}

/// The first of the threads with the highest value, and the value.
fn highest(threads: &[Thread], value: impl Fn(&Thread) -> Option<f32>) -> Option<(usize, f32)> {
    threads
        .iter()
        .filter_map(|thread| Some((thread.number, value(thread)?)))
        .rev()
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// What the bar of a thread draws.
enum Shape {
    /// The usage and the highest one of the last minute, in segments.
    Meter {
        usage: Option<f32>,
        peak: Option<f32>,
        /// From the bottom up, instead of from the left.
        upwards: bool,
    },
    /// The highest usage in each cell of the time, `None` without samples.
    Strip(Vec<Option<f32>>),
}

impl Shape {
    fn meter(thread: &Thread, upwards: bool) -> Self {
        Self::Meter {
            usage: thread.usage,
            peak: thread.peak,
            upwards,
        }
    }
}

/// The bar of a thread, painted on a `canvas`.
struct Bar {
    shape: Shape,
    color: Hsla,
    /// The color of the segments that are off.
    track: Hsla,
}

impl IntoElement for Bar {
    type Element = Canvas<()>;

    fn into_element(self) -> Self::Element {
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| self.paint(bounds, window),
        )
        .size_full()
    }
}

impl Bar {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let mut quad = |x: f32, y: f32, width: f32, height: f32, color: Hsla| {
            window.paint_quad(fill(
                Bounds::new(
                    bounds.origin + point(px(x), px(y)),
                    size(px(width), px(height)),
                ),
                color,
            ));
        };
        match &self.shape {
            Shape::Meter {
                usage,
                peak,
                upwards,
            } => {
                let count = segments(if *upwards { height } else { width });
                let (on, reached) = (lit(*usage, count), lit(*peak, count));
                for index in 0..count {
                    let color = if index < on {
                        self.color
                    } else if index < reached {
                        self.color.opacity(PEAK)
                    } else {
                        self.track
                    };
                    let at = index as f32 * (METER_SEGMENT + METER_GAP);
                    if *upwards {
                        quad(
                            0.0,
                            height - at - METER_SEGMENT,
                            width,
                            METER_SEGMENT,
                            color,
                        );
                    } else {
                        quad(at, 0.0, METER_SEGMENT, height, color);
                    }
                }
            }
            Shape::Strip(cells) => {
                let edge = |index: usize| (width * index as f32 / cells.len() as f32).round();
                for (index, usage) in cells.iter().enumerate() {
                    let Some(usage) = usage else {
                        continue;
                    };
                    let level = CELL_LEAST + (1.0 - CELL_LEAST) * usage.clamp(0.0, 1.0).sqrt();
                    let (from, to) = (edge(index), edge(index + 1));
                    quad(from, 0.0, to - from, height, self.color.opacity(level));
                }
            }
        }
    }
}

/// The segments of a meter that fit in `length`.
fn segments(length: f32) -> usize {
    ((length + METER_GAP) / (METER_SEGMENT + METER_GAP)).max(0.0) as usize
}

/// The segments that are on: any usage lights the first one.
fn lit(share: Option<f32>, count: usize) -> usize {
    (share.unwrap_or(0.0).clamp(0.0, 1.0) * count as f32).ceil() as usize
}

#[cfg(test)]
mod tests {
    use super::{Figures, Thread, Tile, highest, lit, segments, without_unit};
    use pretty_assertions::assert_eq;

    #[test]
    fn the_figures_of_the_threads_grow_only_where_they_fit() {
        assert_eq!(Figures::fitting(false, 33.0, 1520.0), Figures::Large);
        assert_eq!(Figures::fitting(false, 33.0, 1280.0), Figures::Small);
        assert_eq!(Figures::fitting(false, 14.0, 1520.0), Figures::Small);
        assert_eq!(Figures::fitting(true, 40.0, 2560.0), Figures::Many);
    }

    #[test]
    fn a_tile_says_less_when_it_is_small() {
        assert_eq!(Tile::fitting(12, 56.0), Tile::Tall);
        assert_eq!(Tile::fitting(12, 27.0), Tile::Line);
        assert_eq!(Tile::fitting(64, 80.0), Tile::Tiny);
    }

    #[test]
    fn a_meter_lights_a_segment_for_any_usage() {
        assert_eq!(segments(68.0), 10);
        assert_eq!(segments(0.0), 0);
        assert_eq!(lit(None, 10), 0);
        assert_eq!(lit(Some(0.0), 10), 0);
        assert_eq!(lit(Some(0.004), 10), 1);
        assert_eq!(lit(Some(0.5), 10), 5);
        assert_eq!(lit(Some(1.3), 10), 10);
    }

    #[test]
    fn the_highest_is_the_first_of_the_threads_of_a_core() {
        let threads: Vec<Thread> = [Some(40.0), Some(48.0), Some(48.0), None]
            .into_iter()
            .enumerate()
            .map(|(number, celsius)| Thread {
                number,
                usage: None,
                peak: None,
                celsius,
            })
            .collect();
        assert_eq!(highest(&threads, |thread| thread.celsius), Some((1, 48.0)));
        assert_eq!(highest(&threads, |thread| thread.usage), None);
    }

    #[test]
    fn a_temperature_loses_its_unit() {
        assert_eq!(without_unit("46 °C"), "46");
        assert_eq!(without_unit("46"), "46");
    }
}
