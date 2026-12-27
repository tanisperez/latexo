//! The disk on the dashboard: each disk with how full it is over the chart of all of them, and
//! where the system tells how busy each one is (Linux), a table with that and its rates.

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
    BLOCK_VALUE_SIZE, DISK_BAR_HEIGHT, DISK_CHAR_WIDTH, DISK_CHART_MIN_HEIGHT, DISK_HEADER_HEIGHT,
    DISK_NAME_WIDTH, DISK_RATES_WIDTH, DISK_ROW_HEIGHT, DISK_SHARE_WIDTH, DISK_SIZE_WIDTH,
    DISK_TEXT, DISK_TEXT_SM, ROW_PADDING, TEXT_SM,
};
use crate::theme::{LatexoColors, Palette};

use super::dashboard::block;
use super::lanes::lane_label;
use super::root::AppView;
use super::widgets::palette_mono;

/// How full a disk is when its color warns, and when it alarms.
const NEARLY_FULL: f32 = 0.90;
const FULL: f32 = 0.95;
/// The shares of the width of the table: the name, the space, the activity and each rate, and the
/// first three without the rates.
const COLUMNS: [f32; 5] = [0.22, 0.25, 0.21, 0.16, 0.16];
const COLUMNS_NARROW: [f32; 3] = [0.32, 0.36, 0.32];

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

impl AppView {
    /// The disks and their chart, in a part of the window `width` wide.
    pub(super) fn disk_block(
        &self,
        axis: Axis,
        readings: Option<&Readings>,
        width: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let latest = self.monitor.latest.as_deref();
        let volumes = latest.map(shown_volumes).unwrap_or_default();
        let measured = latest
            .and_then(|sample| sample.disk_io.as_ref())
            .is_some_and(|io| io.devices.iter().any(|device| device.busy.is_some()));
        let inner = width - 2.0 * ROW_PADDING;
        let columns: &[f32] = match inner >= DISK_RATES_WIDTH {
            true => &COLUMNS,
            false => &COLUMNS_NARROW,
        };
        let longest = volumes
            .iter()
            .map(|volume| volume.mount_point.chars().count())
            .max()
            .unwrap_or(0);
        // The bars of the lines start at the same place.
        let name = (longest as f32 * DISK_CHAR_WIDTH).min(DISK_NAME_WIDTH);
        let rows: Vec<AnyElement> = volumes
            .into_iter()
            .enumerate()
            .map(|(index, volume)| match measured {
                true => disk_row(index, volume, readings, columns, palette).into_any_element(),
                false => disk_line(index, volume, name, inner, palette).into_any_element(),
            })
            .collect();
        block()
            .child(self.block_name(Lane::Disk, BLOCK_VALUE_SIZE, readings, palette, cx))
            .children(measured.then(|| disk_header(columns, palette)))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .w_full()
                    .min_h(px(DISK_ROW_HEIGHT))
                    .child(
                        v_flex()
                            .id("disks")
                            .min_h_0()
                            .w_full()
                            .px(px(ROW_PADDING))
                            .overflow_y_scroll()
                            .track_scroll(&self.lanes.disks)
                            .children(rows),
                    )
                    .child(Scrollbar::vertical(&self.lanes.disks)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .flex_basis(px(DISK_CHART_MIN_HEIGHT))
                    .min_h(px(DISK_CHART_MIN_HEIGHT))
                    .w_full()
                    .mt(px(6.0))
                    .child(self.block_chart(Lane::Disk, axis, width, palette)),
            )
    }
}

fn disk_header(columns: &[f32], palette: &Palette) -> impl IntoElement + use<> {
    let titles = [
        lane_label(Lane::Disk),
        t!("charts.disk_space").into_owned(),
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
        .text_size(px(DISK_TEXT))
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.fg_muted)
        .children(titles.into_iter().zip(columns.to_vec()).enumerate().map(
            |(index, (title, width))| cell(width, index > 2).child(div().truncate().child(title)),
        ))
}

/// A cell of the table: the rates go at the right.
fn cell(width: f32, rate: bool) -> Div {
    h_flex()
        .flex_none()
        .w(relative(width))
        .min_w_0()
        .items_center()
        .overflow_hidden()
        .whitespace_nowrap()
        .map(|cell| match rate {
            true => cell.justify_end(),
            false => cell.pr(px(8.0)).gap(px(4.0)),
        })
}

/// A row with a line over it, in the font of the figures.
fn row(palette: &Palette) -> Div {
    h_flex()
        .flex_none()
        .h(px(DISK_ROW_HEIGHT))
        .w_full()
        .items_center()
        .whitespace_nowrap()
        .font_family(palette_mono())
        .font_weight(FontWeight::MEDIUM)
        .border_color(palette.border)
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

/// The name of a disk, whole and with its size under the pointer.
fn disk_name(index: usize, volume: &Volume, size: &str) -> Stateful<Div> {
    let about = SharedString::from(format!("{}, {size}", volume.mount_point));
    div()
        .id(("disk", index))
        .min_w_0()
        .truncate()
        .child(volume.mount_point.clone())
        .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
}

fn disk_size(volume: &Volume) -> String {
    t!(
        "open.used_of",
        used = format::bytes(volume.used()),
        total = format::bytes_round(volume.total)
    )
    .into_owned()
}

/// A disk of the table: its space, how busy it is, and what it reads and writes.
fn disk_row(
    index: usize,
    volume: &Volume,
    readings: Option<&Readings>,
    columns: &[f32],
    palette: &Palette,
) -> impl IntoElement + use<> {
    let read = |key: SeriesKey| readings.and_then(|readings| readings.get(&key));
    let dash = || t!("common.dash").into_owned();
    let usage = volume.usage();
    let (color, text) = space_colors(usage, palette);
    let busy = read(SeriesKey::DeviceBusy(volume.device.clone()));
    let rates = [
        read(SeriesKey::DeviceRead(volume.device.clone())),
        read(SeriesKey::DeviceWrite(volume.device.clone())),
    ];
    row(palette)
        .border_t_1()
        .text_size(px(DISK_TEXT))
        .child(cell(columns[0], false).child(disk_name(index, volume, &disk_size(volume))))
        .child(
            cell(columns[1], false)
                .child(bar(usage, color, palette))
                .child(percentage(format::percent(usage, 0)).text_color(text)),
        )
        .child(
            cell(columns[2], false)
                .child(bar(busy.unwrap_or(0.0), palette.fg_muted, palette))
                .child(percentage(
                    busy.map_or_else(dash, |busy| format::percent(busy, 0)),
                )),
        )
        .children(rates.into_iter().zip(&columns[3..]).map(|(rate, width)| {
            cell(*width, true)
                .text_size(px(DISK_TEXT_SM))
                .font_weight(FontWeight::NORMAL)
                .text_color(palette.fg_muted)
                .child(rate.map_or_else(dash, |rate| format::rate_round(f64::from(rate))))
        }))
}

/// A disk where only its space is known.
fn disk_line(
    index: usize,
    volume: &Volume,
    name: f32,
    width: f32,
    palette: &Palette,
) -> impl IntoElement + use<> {
    let usage = volume.usage();
    let (color, text) = space_colors(usage, palette);
    let size = disk_size(volume);
    row(palette)
        .gap(px(10.0))
        .text_size(px(TEXT_SM))
        .child(disk_name(index, volume, &size).flex_none().w(px(name)))
        .child(bar(usage, color, palette))
        .child(percentage(format::percent(usage, 0)).text_color(text))
        .children((width >= DISK_RATES_WIDTH).then(|| {
            div()
                .flex_none()
                .w(px(DISK_SIZE_WIDTH))
                .text_right()
                .font_weight(FontWeight::NORMAL)
                .text_color(palette.fg_muted)
                .child(size)
        }))
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, COLUMNS_NARROW, shown_volumes};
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
        assert!((COLUMNS.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert!((COLUMNS_NARROW.iter().sum::<f32>() - 1.0).abs() < 1e-6);
    }
}
