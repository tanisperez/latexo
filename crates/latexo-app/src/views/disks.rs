//! The disks: on the dashboard a tile for each one over their chart, always as tall no matter how
//! many there are, and in their open lane a table with all of them.

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::trace::Axis;
use latexo_core::{Sample, SeriesKey, Volume};
use rust_i18n::t;

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::readings::Readings;
use crate::theme::metrics::{
    BLOCK_VALUE_SIZE, DISK_BAR_HEIGHT, DISK_HEADER_HEIGHT, DISK_MORE_WIDTH, DISK_ROW_HEIGHT,
    DISK_SHARE_WIDTH, DISK_TEXT, DISK_TEXT_SM, DISK_TILE_ACTIVITY, DISK_TILE_CONNECTION,
    DISK_TILE_GAP, DISK_TILE_HEIGHT, DISK_TILE_MIN, DISK_TILE_MIN_MORE, DISK_TILE_SHORT,
    DISK_TILE_SIZE, RADIUS_SM, ROW_PADDING, TEXT_BASE, TEXT_CHIP, TEXT_SM, TILE_BAR_HEIGHT,
};
use crate::theme::{LatexoColors, Palette};

use super::dashboard::{block, model_line};
use super::lanes::lane_label;
use super::root::AppView;
use super::widgets::palette_mono;

/// How full a disk is when its color warns, and when it alarms.
const NEARLY_FULL: f32 = 0.90;
const FULL: f32 = 0.95;
/// The size of the percentage of a tile.
const SHARE_SIZE: f32 = 16.0;
/// The rows of the table that are always in sight.
const LEAST_ROWS: f32 = 3.0;
/// The shares of the width of the table: the name, the model, the connection, the space, how much
/// that is, the activity and each rate.
const COLUMNS: [f32; 8] = [0.13, 0.22, 0.15, 0.13, 0.14, 0.09, 0.07, 0.07];
/// The place of the activity among the columns.
const ACTIVITY: usize = 5;

/// The disks to show: every volume but the ones that start the system.
pub(super) fn shown_volumes(sample: &Sample) -> Vec<&Volume> {
    let main: Vec<&Volume> = sample
        .volumes
        .iter()
        .filter(|volume| !volume.is_boot())
        .collect();
    match main.is_empty() {
        true => sample.volumes.iter().collect(),
        false => main,
    }
}

/// How many of `count` tiles go in `width`: all of them, or the ones that fit next to the button
/// for the rest.
fn tiles_in(width: f32, count: usize) -> usize {
    let fit = |width: f32, least: f32| ((width + DISK_TILE_GAP) / (least + DISK_TILE_GAP)) as usize;
    if count <= fit(width, DISK_TILE_MIN) {
        return count;
    }
    let left = width - DISK_MORE_WIDTH - DISK_TILE_GAP;
    fit(left, DISK_TILE_MIN_MORE).clamp(1, count.max(2) - 1)
}

/// The `count` disks to keep in sight, by their place: the first one, which has the system, and
/// the fullest of the others. They stay in their order.
fn chosen(usages: &[f32], count: usize) -> Vec<usize> {
    let mut others: Vec<usize> = (1..usages.len()).collect();
    others.sort_by(|a, b| usages[*b].total_cmp(&usages[*a]));
    others.truncate(count.saturating_sub(1));
    let mut places: Vec<usize> = usages.iter().take(1).map(|_| 0).chain(others).collect();
    places.sort_unstable();
    places
}

impl AppView {
    /// The disks and their chart, in a part of the window `width` wide, with the model of a single
    /// one when there is room for it.
    pub(super) fn disk_block(
        &self,
        axis: Axis,
        readings: Option<&Readings>,
        width: f32,
        model: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let latest = self.monitor.latest.as_deref();
        let volumes = latest.map(shown_volumes).unwrap_or_default();
        let only = match volumes[..] {
            [only] => only.drive.describe().filter(|_| model),
            _ => None,
        };
        let inner = width - 2.0 * ROW_PADDING;
        let count = tiles_in(inner, volumes.len());
        let usages: Vec<f32> = volumes.iter().map(|volume| volume.usage()).collect();
        let places = chosen(&usages, count);
        let rest: Vec<&Volume> = volumes
            .iter()
            .enumerate()
            .filter(|(place, _)| !places.contains(place))
            .map(|(_, volume)| *volume)
            .collect();
        let button = if rest.is_empty() {
            0.0
        } else {
            DISK_MORE_WIDTH + DISK_TILE_GAP
        };
        let gaps = DISK_TILE_GAP * count.saturating_sub(1) as f32;
        let tile = (inner - button - gaps) / count.max(1) as f32;
        let tiles: Vec<_> = places
            .iter()
            .map(|place| {
                disk_tile(
                    *place,
                    volumes[*place],
                    readings,
                    tile,
                    only.is_none(),
                    palette,
                )
            })
            .collect();
        block()
            .child(
                self.block_name(Lane::Disk, BLOCK_VALUE_SIZE, readings, palette, cx)
                    .children(self.waits(Lane::Disk, readings, TEXT_BASE, palette, cx)),
            )
            .children(only.map(|only| model_line("disk-model", only, palette)))
            .when(!tiles.is_empty(), |view| {
                view.child(
                    h_flex()
                        .flex_none()
                        .w_full()
                        .px(px(ROW_PADDING))
                        .pb(px(8.0))
                        .gap(px(DISK_TILE_GAP))
                        .children(tiles)
                        .children((!rest.is_empty()).then(|| more_button(&rest, palette, cx))),
                )
            })
            .child(self.block_chart(Lane::Disk, axis, width, palette))
    }

    /// Every disk with its model, its connection, its space, its activity and its rates. `None`
    /// before the first sample.
    pub(super) fn disk_table(
        &self,
        readings: Option<&Readings>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let latest = self.monitor.latest.as_deref()?;
        // Windows does not tell the activity.
        let measured = latest
            .disk_io
            .as_ref()
            .is_some_and(|io| io.devices.iter().any(|device| device.busy.is_some()));
        let volumes = shown_volumes(latest);
        let count = volumes.len() as f32;
        let height = |rows: f32| px(1.0 + DISK_HEADER_HEIGHT + rows * DISK_ROW_HEIGHT);
        let rows: Vec<_> = volumes
            .into_iter()
            .enumerate()
            .map(|(index, volume)| disk_row(index, volume, readings, measured, palette))
            .collect();
        Some(
            v_flex()
                .h(height(count))
                .min_h(height(count.min(LEAST_ROWS)))
                .flex_shrink_1()
                .w_full()
                .border_t_1()
                .border_color(palette.border)
                // The lines of the times stay behind.
                .bg(palette.bg)
                .child(disk_header(measured, palette))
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
                                .id("disks")
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.lanes.disks)
                                .children(rows),
                        )
                        .child(Scrollbar::vertical(&self.lanes.disks)),
                )
                .into_any_element(),
        )
    }
}

/// The colors of the bar of the space and of its figure.
fn space_colors(usage: f32, palette: &Palette) -> (Hsla, Hsla) {
    if usage >= FULL {
        (palette.danger, palette.danger)
    } else if usage >= NEARLY_FULL {
        (palette.warning, palette.warning)
    } else {
        (palette.lane(Lane::Disk), palette.fg)
    }
}

fn disk_size(volume: &Volume) -> String {
    t!(
        "open.used_of",
        used = format::bytes(volume.used()),
        total = format::bytes_round(volume.total)
    )
    .into_owned()
}

/// `/home, 360 GB of 467 GB. Samsung SSD 990 PRO 2TB, NVMe PCIe 4.0 x4`.
fn disk_about(volume: &Volume) -> SharedString {
    let space = format!("{}, {}", volume.mount_point, disk_size(volume));
    match volume.drive.describe() {
        Some(drive) => format!("{space}. {drive}").into(),
        None => space.into(),
    }
}

/// A disk on the dashboard: how full it is, and as much of the rest as goes in `width`. The
/// `connection` is left out where it is already told.
fn disk_tile(
    index: usize,
    volume: &Volume,
    readings: Option<&Readings>,
    width: f32,
    connection: bool,
    palette: &Palette,
) -> impl IntoElement + use<> {
    let usage = volume.usage();
    let (color, text) = space_colors(usage, palette);
    let busy = readings
        .and_then(|readings| readings.get(&SeriesKey::DeviceBusy(volume.device.clone())))
        .filter(|_| width >= DISK_TILE_ACTIVITY);
    let muted = palette.fg_muted;
    let connection = volume
        .drive
        .connection
        .clone()
        .filter(|_| connection && width >= DISK_TILE_SHORT)
        .map(|name| {
            div()
                .flex_none()
                .font_family(palette_mono())
                .text_size(px(TEXT_CHIP))
                .text_color(muted)
                .child(name)
        });
    // Next to the name, or at the bottom when nothing else is there.
    let (over, under) = match (width >= DISK_TILE_CONNECTION, busy.is_some()) {
        (true, _) => (connection, None),
        (false, true) => (None, None),
        (false, false) => (None, connection),
    };
    let about = disk_about(volume);
    let line = || h_flex().w_full().items_center().gap(px(8.0));
    v_flex()
        .id(("disk", index))
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(DISK_TILE_HEIGHT))
        .px(px(9.0))
        .pt(px(5.0))
        .pb(px(TILE_BAR_HEIGHT + 5.0))
        .justify_between()
        .overflow_hidden()
        .whitespace_nowrap()
        .rounded(px(RADIUS_SM))
        .bg(palette.hover)
        .child(
            line()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(palette_mono())
                        .text_size(px(DISK_TEXT))
                        .line_height(px(15.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(volume.mount_point.clone()),
                )
                .children(over),
        )
        .child(
            line()
                .child(
                    div()
                        .flex_none()
                        .text_size(px(SHARE_SIZE))
                        .line_height(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text)
                        .child(format::percent(usage, 0)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(TEXT_SM))
                        .text_color(muted)
                        .when(width >= DISK_TILE_SIZE, |view| {
                            view.child(disk_size(volume))
                        }),
                )
                .children(busy.map(|busy| {
                    h_flex()
                        .flex_none()
                        .items_center()
                        .gap(px(4.0))
                        .font_family(palette_mono())
                        .text_size(px(DISK_TEXT_SM))
                        .text_color(muted)
                        .child(Icon::new(IconName::Activity).with_size(px(11.0)))
                        .child(format::percent(busy, 0))
                }))
                .children(under),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(TILE_BAR_HEIGHT))
                .bg(palette.border)
                .child(div().h_full().w(relative(usage.clamp(0.0, 1.0))).bg(color)),
        )
        .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
}

/// How many disks are not in sight. A click opens the lane with all of them.
fn more_button(
    rest: &[&Volume],
    palette: &Palette,
    cx: &mut Context<AppView>,
) -> impl IntoElement + use<> {
    let (hover, pressed) = (palette.hover, palette.pressed);
    let fullest = rest
        .iter()
        .max_by(|a, b| a.usage().total_cmp(&b.usage()))
        .map(|volume| {
            t!(
                "charts.disk_more_tip",
                name = volume.mount_point,
                share = format::percent(volume.usage(), 0)
            )
            .into_owned()
        });
    let about = SharedString::from(fullest.unwrap_or_default());
    v_flex()
        .id("more-disks")
        .flex_none()
        .w(px(DISK_MORE_WIDTH))
        .h(px(DISK_TILE_HEIGHT))
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(palette.border)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(pressed))
        .child(
            div()
                .text_size(px(SHARE_SIZE))
                .line_height(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.accent_text)
                .child(format!("+{}", rest.len())),
        )
        .child(
            div()
                .text_size(px(DISK_TEXT_SM))
                .line_height(px(14.0))
                .text_color(palette.fg_muted)
                .child(t!("charts.disk_more").into_owned()),
        )
        .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
        .on_click(cx.listener(|view, _, _, cx| view.open_lane(Some(Lane::Disk), cx)))
}

/// The columns of the table with their width. The model takes the room of the activity where the
/// system does not tell it.
fn columns(measured: bool) -> impl Iterator<Item = (usize, f32)> {
    COLUMNS
        .into_iter()
        .enumerate()
        .filter(move |(index, _)| measured || *index != ACTIVITY)
        .map(move |(index, width)| match index {
            1 if !measured => (index, width + COLUMNS[ACTIVITY]),
            _ => (index, width),
        })
}

fn disk_header(measured: bool, palette: &Palette) -> impl IntoElement + use<> {
    let titles = [
        lane_label(Lane::Disk),
        t!("charts.disk_model").into_owned(),
        t!("charts.disk_connection").into_owned(),
        t!("charts.disk_space").into_owned(),
        t!("charts.disk_used").into_owned(),
        t!("charts.disk_activity").into_owned(),
        t!("charts.disk_reads").into_owned(),
        t!("charts.disk_writes").into_owned(),
    ];
    h_flex()
        .flex_none()
        .h(px(DISK_HEADER_HEIGHT))
        .w_full()
        .px(px(ROW_PADDING))
        .items_center()
        .text_size(px(TEXT_SM))
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.fg_muted)
        .children(columns(measured).map(|(index, width)| {
            cell(index, width).child(div().truncate().child(titles[index].clone()))
        }))
}

/// A cell of the table: the rates go at the right.
fn cell(index: usize, width: f32) -> Div {
    h_flex()
        .flex_none()
        .w(relative(width))
        .min_w_0()
        .items_center()
        .overflow_hidden()
        .whitespace_nowrap()
        .map(|cell| match index > ACTIVITY {
            true => cell.justify_end(),
            false => cell.pr(px(10.0)).gap(px(6.0)),
        })
}

fn bar(share: f32, color: Hsla, palette: &Palette) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .h(px(DISK_BAR_HEIGHT))
        .rounded(px(3.0))
        .bg(palette.border)
        .child(
            div()
                .h_full()
                .w(relative(share.clamp(0.0, 1.0)))
                .rounded(px(3.0))
                .bg(color),
        )
}

fn percentage(text: String) -> Div {
    div()
        .flex_none()
        .w(px(DISK_SHARE_WIDTH))
        .text_right()
        .child(text)
}

/// A disk of the table.
fn disk_row(
    index: usize,
    volume: &Volume,
    readings: Option<&Readings>,
    measured: bool,
    palette: &Palette,
) -> impl IntoElement + use<> {
    let read = |key: SeriesKey| readings.and_then(|readings| readings.get(&key));
    let dash = || t!("common.dash").into_owned();
    let usage = volume.usage();
    let (color, text) = space_colors(usage, palette);
    let busy = read(SeriesKey::DeviceBusy(volume.device.clone()));
    let rate =
        |key: SeriesKey| read(key).map_or_else(dash, |rate| format::rate_round(f64::from(rate)));
    let muted = palette.fg_muted;
    let quiet = |cell: Div, text: String| {
        cell.font_weight(FontWeight::NORMAL)
            .text_color(muted)
            .child(div().truncate().child(text))
    };
    let about = disk_about(volume);
    h_flex()
        .id(("disk-row", index))
        .flex_none()
        .h(px(DISK_ROW_HEIGHT))
        .w_full()
        .px(px(ROW_PADDING))
        .items_center()
        .border_t_1()
        .border_color(palette.border)
        .font_family(palette_mono())
        .text_size(px(DISK_TEXT))
        .font_weight(FontWeight::MEDIUM)
        .children(columns(measured).map(|(index, width)| {
            let cell = cell(index, width);
            match index {
                0 => cell.child(div().truncate().child(volume.mount_point.clone())),
                1 => quiet(cell, volume.drive.model.clone().unwrap_or_else(dash))
                    .text_color(palette.fg),
                2 => quiet(
                    cell,
                    volume.drive.connection_and_link().unwrap_or_else(dash),
                ),
                3 => cell
                    .child(bar(usage, color, palette))
                    .child(percentage(format::percent(usage, 0)).text_color(text)),
                4 => quiet(cell, disk_size(volume)),
                ACTIVITY => cell
                    .child(bar(busy.unwrap_or(0.0), muted, palette))
                    .child(percentage(
                        busy.map_or_else(dash, |busy| format::percent(busy, 0)),
                    )),
                6 => quiet(cell, rate(SeriesKey::DeviceRead(volume.device.clone()))),
                _ => quiet(cell, rate(SeriesKey::DeviceWrite(volume.device.clone()))),
            }
        }))
        .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
}

#[cfg(test)]
mod tests {
    use super::{chosen, columns, shown_volumes, tiles_in};
    use latexo_core::{Sample, Volume};
    use pretty_assertions::assert_eq;

    fn mounted(points: &[&str]) -> Sample {
        Sample {
            volumes: points
                .iter()
                .map(|point| Volume {
                    mount_point: (*point).into(),
                    ..Volume::default()
                })
                .collect(),
            ..Sample::default()
        }
    }

    #[test]
    fn the_partitions_that_start_the_system_are_left_out() {
        let sample = mounted(&["/", "/boot", "/home"]);
        let names: Vec<&str> = shown_volumes(&sample)
            .iter()
            .map(|volume| volume.mount_point.as_str())
            .collect();
        assert_eq!(names, ["/", "/home"]);
        assert_eq!(shown_volumes(&mounted(&["/boot"])).len(), 1);
    }

    #[test]
    fn the_columns_fill_the_table() {
        for measured in [true, false] {
            let whole: f32 = columns(measured).map(|(_, width)| width).sum();
            assert!((whole - 1.0).abs() < 1e-6, "{whole}");
        }
    }

    #[test]
    fn the_tiles_never_take_a_second_row() {
        // The windows of 1520, 1280 and 1024.
        for (width, all, some) in [(394.0, 4, 3), (327.0, 4, 3), (256.0, 3, 2)] {
            assert_eq!(tiles_in(width, all), all, "{width}");
            assert_eq!(tiles_in(width, all + 1), some, "{width}");
            assert_eq!(tiles_in(width, 26), some, "{width}");
        }
        assert_eq!(tiles_in(394.0, 0), 0);
        assert_eq!(tiles_in(10.0, 5), 1);
    }

    #[test]
    fn the_system_and_the_fullest_disks_stay_in_sight() {
        let usages = [0.2, 0.7, 0.95, 0.1, 0.92];
        assert_eq!(chosen(&usages, 3), [0, 2, 4]);
        assert_eq!(chosen(&usages, 1), [0]);
        assert_eq!(chosen(&usages, 5), [0, 1, 2, 3, 4]);
        assert_eq!(chosen(&[], 0), Vec::<usize>::new());
    }
}
