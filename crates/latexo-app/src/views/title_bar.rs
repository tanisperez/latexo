//! The title bar: the app, the views, the search box, the time ranges of the charts and Settings.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::Range;
use rust_i18n::t;
use telaio_ui::components::{IconButton, KeyCap, edit_menu_area, no_input_menu};

use crate::actions::{OpenPalette, OpenSettings};
use crate::state::nav::Screen;
use crate::theme::metrics::{
    NAV_HEIGHT, RADIUS_MD, RADIUS_SM, RANGE_HEIGHT, SEARCH_HEIGHT, SEARCH_MAX_WIDTH,
    SEARCH_MIN_WIDTH, TEXT_AXIS, TEXT_SM, TITLE_BAR_HEIGHT, TITLE_BUTTON_SIZE, TITLE_LOGO_SIZE,
};
use crate::theme::{Palette, PaletteExt};

use super::logo::logo;
use super::root::AppView;

impl AppView {
    pub(super) fn render_title_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = cx.palette();
        let ranges = no_drag(self.range_control(cx));
        telaio_app::window::title_bar(window, cx)
            .h(px(TITLE_BAR_HEIGHT))
            .bg(palette.surface)
            .border_color(palette.border)
            .child(
                h_flex()
                    .size_full()
                    .items_center()
                    .child(logo(TITLE_LOGO_SIZE))
                    .child(
                        div()
                            .ml(px(10.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(latexo_cli::IDENTITY.name),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(1.0))
                            .h(px(16.0))
                            .mx(px(10.0))
                            .bg(palette.border),
                    )
                    .child(no_drag(h_flex().gap(px(2.0)).children(
                        Screen::ALL.map(|screen| self.nav_button(screen, &palette, cx)),
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(px(14.0))
                            .flex()
                            .justify_center()
                            .child(self.search_box(&palette, cx)),
                    )
                    // Kept in its place in every view, so the search box does not move.
                    .child(if self.screen == Screen::Charts {
                        ranges
                    } else {
                        ranges.invisible()
                    })
                    .children(self.render_update_button(cx).map(no_drag))
                    .child(
                        no_drag(
                            IconButton::new("title-settings", IconName::Settings)
                                .box_size(TITLE_BUTTON_SIZE)
                                .icon_size(16.0)
                                .tooltip(t!("nav.settings").into_owned())
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(OpenSettings), cx)
                                }),
                        )
                        .mx(px(8.0)),
                    ),
            )
    }

    fn nav_button(&self, screen: Screen, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.screen == screen;
        let (hover, pressed, fg) = (palette.hover, palette.pressed, palette.fg);
        let alerts = if screen == Screen::Alerts {
            self.monitor.unseen_alerts
        } else {
            0
        };
        h_flex()
            .id(screen.code())
            .h(px(NAV_HEIGHT))
            .px(px(9.0))
            .gap(px(6.0))
            .items_center()
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .font_weight(FontWeight::MEDIUM)
            .when(selected, |button| button.bg(hover))
            .when(!selected, |button| button.text_color(palette.fg_muted))
            .hover(move |style| style.bg(hover).text_color(fg))
            .active(move |style| style.bg(pressed))
            .child(screen_label(screen))
            .when(alerts > 0, |button| {
                button.child(
                    div()
                        .min_w(px(16.0))
                        .h(px(16.0))
                        .px(px(4.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(palette.warning_subtle)
                        .text_color(palette.warning)
                        .text_size(px(TEXT_AXIS))
                        .child(alerts.to_string()),
                )
            })
            .on_click(cx.listener(move |view, _, _, cx| view.show(screen, cx)))
            .into_any_element()
    }

    /// The search box: the search of the table shown, or the palette in the other views.
    fn search_box(&self, palette: &Palette, cx: &App) -> impl IntoElement {
        let (accent, muted) = (palette.border_hover, palette.fg_muted);
        let input = match self.screen {
            Screen::Processes => Some(&self.search),
            Screen::Connections => Some(&self.connections.search),
            _ => None,
        };
        let keys = if input.is_some() { "Ctrl+F" } else { "Ctrl+K" };
        let empty = input.is_none_or(|input| input.read(cx).value().is_empty());
        no_drag(
            h_flex()
                .id("title-search")
                .w_full()
                .h(px(SEARCH_HEIGHT))
                .px(px(9.0))
                .gap(px(8.0))
                .items_center()
                .rounded(px(RADIUS_MD))
                .bg(palette.raised)
                .border_1()
                .border_color(palette.border_strong)
                .hover(move |style| style.border_color(accent))
                .child(
                    Icon::new(IconName::Search)
                        .with_size(px(13.0))
                        .text_color(palette.fg_muted),
                )
                .map(|search| match input {
                    Some(input) => search.child(
                        edit_menu_area(input).flex_1().min_w_0().child(
                            Input::new(input)
                                .appearance(false)
                                .px_0()
                                .cleanable(true)
                                .context_menu(no_input_menu()),
                        ),
                    ),
                    None => search
                        .cursor_pointer()
                        .active(move |style| style.border_color(muted))
                        .child(
                            // No width of its own, or the bar would not get narrower than it.
                            div()
                                .w_0()
                                .flex_grow(1.0)
                                .truncate()
                                .text_color(palette.fg_muted)
                                .child(t!("search.everything").into_owned()),
                        )
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(OpenPalette), cx)
                        }),
                })
                .when(empty, |search| search.child(KeyCap::new(keys).small())),
        )
        .flex_1()
        .max_w(px(SEARCH_MAX_WIDTH))
        .min_w(px(SEARCH_MIN_WIDTH))
    }

    /// The time ranges of the charts, as long as the history kept. The active one wears the
    /// interface color, as the one choice of the bar that changes what the charts show.
    fn range_control(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let keep = self.settings.history_keep;
        h_flex()
            .flex_none()
            .p(px(2.0))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(palette.border)
            .children(
                Range::ALL
                    .into_iter()
                    .enumerate()
                    .filter(|(_, range)| keep.allows(*range))
                    .map(|(index, range)| {
                        let active = self.range() == range;
                        let (hover, pressed) = (palette.hover, palette.pressed);
                        div()
                            .id(("range", index))
                            .h(px(RANGE_HEIGHT))
                            .px(px(9.0))
                            .flex()
                            .items_center()
                            .rounded(px(RADIUS_SM))
                            .cursor_pointer()
                            .whitespace_nowrap()
                            .text_size(px(TEXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .map(|button| match active {
                                true => button
                                    .bg(palette.accent_subtle)
                                    .text_color(palette.accent_text),
                                false => button
                                    .text_color(palette.fg_muted)
                                    .hover(move |style| style.bg(hover))
                                    .active(move |style| style.bg(pressed)),
                            })
                            .child(range_label(range))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.lanes.clear_selection();
                                view.change(window, cx, |settings| settings.range = range.into());
                            }))
                    }),
            )
    }
}

/// The name of a view.
pub(super) fn screen_label(screen: Screen) -> String {
    match screen {
        Screen::Charts => t!("nav.charts"),
        Screen::Processes => t!("nav.processes"),
        Screen::Connections => t!("nav.connections"),
        Screen::Alerts => t!("nav.alerts"),
    }
    .into_owned()
}

fn range_label(range: Range) -> String {
    match range {
        Range::OneMinute => t!("charts.range_1m"),
        Range::FiveMinutes => t!("charts.range_5m"),
        Range::FifteenMinutes => t!("charts.range_15m"),
        Range::OneHour => t!("charts.range_1h"),
        Range::SixHours => t!("charts.range_6h"),
        Range::Day => t!("charts.range_24h"),
        Range::Week => t!("charts.range_7d"),
    }
    .into_owned()
}

/// Wraps a control so the mouse reaches it: the whole bar is a window drag area, and on Windows
/// the system would take the clicks.
fn no_drag(control: impl IntoElement) -> Div {
    div().flex_none().occlude().child(control)
}
