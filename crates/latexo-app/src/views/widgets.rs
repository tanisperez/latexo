//! The small building blocks every screen shares, from the design: the card, its header with the
//! icon tile, the big value, the chart well, the bar rows, the key and value rows and the legend.
//! Colors only from the palette, sizes only from `theme::metrics`.

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::Palette;
use crate::theme::metrics::{
    CARD_ICON_SIZE, CARD_PADDING, RADIUS_LG, RADIUS_MD, RADIUS_SM, ROW_PADDING, TABLE_BAR_HEIGHT,
    TEXT_ROW, TEXT_SM, VIRTUAL_TABLE_HEADER_HEIGHT, VIRTUAL_TABLE_ROW_HEIGHT,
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

/// The header row of a table that fills the window.
pub fn table_header(palette: &Palette) -> Div {
    h_flex()
        .flex_none()
        .h(px(VIRTUAL_TABLE_HEADER_HEIGHT))
        .items_center()
        .bg(palette.surface)
        .border_b_1()
        .border_color(palette.border)
}

/// The title of a column, which sorts by it: `order` is the current one when it is this column,
/// `true` for ascending.
pub fn column_title(
    id: impl Into<ElementId>,
    label: String,
    numeric: bool,
    order: Option<bool>,
    palette: &Palette,
) -> Stateful<Div> {
    let (hover, pressed) = (palette.hover, palette.pressed);
    h_flex()
        .id(id)
        .h(px(24.0))
        .px(px(6.0))
        .gap(px(4.0))
        .items_center()
        .when(numeric, |title| title.justify_end())
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(pressed))
        .text_size(px(TEXT_SM))
        .font_weight(FontWeight::MEDIUM)
        .text_color(match order {
            Some(_) => palette.fg,
            None => palette.fg_muted,
        })
        .child(div().truncate().child(label))
        .children(order.map(|ascending| {
            Icon::new(match ascending {
                true => IconName::ArrowUp,
                false => IconName::ArrowDown,
            })
            .with_size(px(11.0))
        }))
}

/// A row of a table that fills the window.
pub fn table_row(id: impl Into<ElementId>, selected: bool, palette: &Palette) -> Stateful<Div> {
    let (hover, pressed) = (palette.hover, palette.pressed);
    h_flex()
        .id(id)
        .w_full()
        .h(px(VIRTUAL_TABLE_ROW_HEIGHT))
        .items_center()
        .border_b_1()
        .border_color(palette.border)
        .text_size(px(TEXT_ROW))
        .cursor_pointer()
        .map(|row| match selected {
            true => row.bg(palette.accent_subtle),
            false => row
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed)),
        })
}

/// A cell of a table; numbers go at the right, in monospace.
pub fn table_cell(width: f32, numeric: bool) -> Div {
    div()
        .w(relative(width))
        .px(px(12.0))
        .overflow_hidden()
        .whitespace_nowrap()
        .when(numeric, |cell| {
            cell.flex()
                .justify_end()
                .font_family(palette_mono())
                .text_size(px(TEXT_SM))
        })
}

/// The bar over a table, with what it shows.
pub fn table_bar(palette: &Palette) -> Div {
    h_flex()
        .flex_none()
        .h(px(TABLE_BAR_HEIGHT))
        .px(px(ROW_PADDING))
        .gap(px(10.0))
        .items_center()
        .border_b_1()
        .border_color(palette.border)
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
