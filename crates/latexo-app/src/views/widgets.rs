//! The small building blocks every screen shares, from the design: the card, its header with the
//! icon tile, the big value, the chart well, the bar rows, the key and value rows and the legend.
//! Colors only from the palette, sizes only from `theme::metrics`.

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::Palette;
use crate::theme::metrics::{
    CARD_ICON_SIZE, CARD_PADDING, RADIUS_LG, RADIUS_MD, TEXT_ROW, TEXT_SM,
};

/// A card: raised surface, border, large radius and padding.
pub fn card(palette: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .p(px(CARD_PADDING))
        .bg(palette.raised)
        .border_1()
        .border_color(palette.border)
        .rounded(px(RADIUS_LG))
}

/// The icon tile at the top left of a card.
pub fn icon_tile(icon: IconName, palette: &Palette) -> Div {
    div()
        .flex_none()
        .size(px(CARD_ICON_SIZE))
        .rounded(px(RADIUS_MD))
        .bg(palette.accent_subtle)
        .text_color(palette.accent_text)
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::new(icon).with_size(px(16.0)))
}

/// A muted line of small text.
pub fn muted(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .text_size(px(TEXT_SM))
        .text_color(palette.fg_muted)
        .truncate()
        .child(text.into())
}

/// A text that goes somewhere else in the window.
pub fn link(id: &'static str, text: impl Into<SharedString>, palette: &Palette) -> Stateful<Div> {
    let color = palette.accent_text;
    div()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .text_color(color)
        .hover(|style| style.underline())
        .active(move |style| style.text_color(color.opacity(0.7)))
        .child(text.into())
}

/// The monospace family of the theme, for numbers.
pub fn palette_mono() -> SharedString {
    SharedString::new_static(telaio_ui::fonts::MONO_FAMILY)
}

/// A small heading inside a card.
pub fn card_title(title: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .mb(px(6.0))
        .child(title.into())
}

/// A pill with a dot: the badges of the headers and of Settings.
pub fn badge(label: impl Into<SharedString>, fg: Hsla, bg: Hsla) -> Div {
    h_flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .h(px(22.0))
        .px(px(9.0))
        .rounded(px(11.0))
        .bg(bg)
        .text_color(fg)
        .text_size(px(TEXT_SM))
        .font_weight(FontWeight::MEDIUM)
        .child(div().size(px(6.0)).rounded_full().bg(fg))
        .child(label.into())
}

/// An empty card body: a muted line, centered.
pub fn empty_line(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .w_full()
        .py(px(24.0))
        .flex()
        .justify_center()
        .text_size(px(TEXT_ROW))
        .text_color(palette.fg_muted)
        .child(text.into())
}
