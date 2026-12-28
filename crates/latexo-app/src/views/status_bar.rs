//! The status bar: whether the charts follow the machine, the system, what Latexo itself uses and
//! the floating pill.

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::search::Search;
use rust_i18n::t;
use telaio_app::window::WindowCorners as _;

use crate::state::format;
use crate::state::nav::Screen;
use crate::theme::metrics::{RADIUS_SM, STATUS_BAR_HEIGHT, TEXT_SM};
use crate::theme::{Palette, PaletteExt};

use super::root::AppView;

impl AppView {
    pub(super) fn render_status_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = cx.palette();
        let line = || div().flex_none().w(px(1.0)).h(px(14.0)).bg(palette.border);
        h_flex()
            .flex_none()
            .h(px(STATUS_BAR_HEIGHT))
            .px(px(8.0))
            .gap(px(4.0))
            .items_center()
            .bg(palette.surface)
            .window_bottom_corners(window, cx)
            .border_t_1()
            .border_color(palette.border)
            .text_size(px(TEXT_SM))
            .text_color(palette.fg_muted)
            .child(self.live_button(&palette, cx))
            .child(line())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(8.0))
                    .truncate()
                    .child(self.status_text()),
            )
            .children(self.own_usage().map(|(cpu, memory)| {
                div().flex_none().px(px(8.0)).child(
                    t!(
                        "status.own",
                        cpu = format::percent_value(cpu, 1),
                        memory = format::bytes(memory)
                    )
                    .into_owned(),
                )
            }))
            .child(line())
            .child(
                bar_button("status-pill", &palette)
                    .when(self.pill.is_some(), |button| button.text_color(palette.fg))
                    .child(Icon::new(IconName::RectangleHorizontal).with_size(px(13.0)))
                    .child(t!("status.pill").into_owned())
                    .on_click(cx.listener(|view, _, window, cx| {
                        let on = view.pill.is_none();
                        view.set_floating_pill(on, window, cx);
                    })),
            )
    }

    /// The state of the charts; a click pauses them or follows the machine again.
    fn live_button(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let dot = |color: Hsla| {
            div()
                .flex_none()
                .size(px(8.0))
                .rounded_full()
                .bg(color)
                .into_any_element()
        };
        let (mark, text, color) = if self.lanes.is_paused() {
            (
                Icon::new(IconName::Play)
                    .with_size(px(12.0))
                    .into_any_element(),
                t!("status.paused"),
                palette.warning,
            )
        } else if self.monitor.is_opening() {
            (
                dot(palette.fg_muted),
                t!("status.reading"),
                palette.fg_muted,
            )
        } else {
            (
                dot(palette.success),
                t!(
                    "status.live",
                    interval = format::seconds(self.settings.interval.secs())
                ),
                palette.success,
            )
        };
        bar_button("status-live", palette)
            .text_color(color)
            .font_weight(FontWeight::MEDIUM)
            .child(mark)
            .child(text.into_owned())
            .on_click(cx.listener(|view, _, _, cx| view.toggle_pause(cx)))
    }

    /// What the view shown says about itself.
    fn status_text(&self) -> String {
        match self.screen {
            Screen::Processes => {
                let total = self
                    .monitor
                    .latest
                    .as_ref()
                    .map_or(0, |s| s.processes.len());
                let total = format::integer(total);
                if let Some(filter) = &self.file_filter
                    && let Some(users) = &filter.users
                {
                    let found = format::integer(users.len());
                    return match filter.folder {
                        true => t!("status.folder_users", found = found, total = total),
                        false => t!("status.file_users", found = found, total = total),
                    }
                    .into_owned();
                }
                match Search::parse(&self.query.search).is_empty() {
                    true => t!("status.processes", total = total),
                    false => t!(
                        "status.processes_found",
                        found = format::integer(self.table.rows.len()),
                        total = total
                    ),
                }
                .into_owned()
            }
            Screen::Connections => t!("status.connections").into_owned(),
            _ => {
                if let Some(notice) = self.pressure_notice() {
                    return notice;
                }
                let (Some(info), Some(sample)) = (&self.monitor.info, &self.monitor.latest) else {
                    return String::new();
                };
                t!(
                    "status.uptime",
                    os = short_system(&info.os_name, &info.os_version),
                    uptime = format::uptime(sample.uptime_secs)
                )
                .into_owned()
            }
        }
    }

    /// The processor, in percent of the whole machine, and the memory Latexo uses.
    fn own_usage(&self) -> Option<(f64, u64)> {
        let sample = self.monitor.latest.as_deref()?;
        let pid = std::process::id();
        let own = sample.processes.iter().find(|p| p.pid == pid)?;
        let threads = self.logical_cores() as f64;
        Some((f64::from(own.cpu_percent) / threads, own.memory))
    }

    /// The logical processors of the machine, 1 until they are known.
    pub(super) fn logical_cores(&self) -> usize {
        let info = self.monitor.info.as_ref();
        info.map_or(1, |info| info.logical_cores.max(1))
    }
}

/// The system in two words: `Linux 6.18`, `Windows 11`.
fn short_system(name: &str, version: &str) -> String {
    if name.starts_with("Linux") {
        let release: Vec<&str> = version.splitn(3, '.').take(2).collect();
        return format!("Linux {}", release.join("."));
    }
    name.to_string()
}

/// A button of the status bar.
fn bar_button(id: &'static str, palette: &Palette) -> Stateful<Div> {
    let (hover, pressed) = (palette.hover, palette.pressed);
    h_flex()
        .id(id)
        .flex_none()
        .h(px(22.0))
        .px(px(8.0))
        .gap(px(7.0))
        .items_center()
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(pressed))
}

#[cfg(test)]
mod tests {
    use super::short_system;

    #[test]
    fn the_system_takes_two_words() {
        assert_eq!(
            short_system("Linux (Fedora Linux 45)", "6.18.2-200.fc45"),
            "Linux 6.18"
        );
        assert_eq!(short_system("Windows 11", "11 (26100)"), "Windows 11");
    }
}
