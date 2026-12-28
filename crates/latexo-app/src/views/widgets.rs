//! The small building blocks the views share: the parts of a table that fills the window, a link
//! and an empty line.
//! Colors only from the palette, sizes only from `theme::metrics`.

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::Palette;
use crate::theme::metrics::{
    RADIUS_SM, ROW_PADDING, TABLE_BAR_HEIGHT, TEXT_ROW, TEXT_SM, VIRTUAL_TABLE_HEADER_HEIGHT,
    VIRTUAL_TABLE_ROW_HEIGHT,
};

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

/// The title of a column that does not sort.
pub fn plain_title(label: String, numeric: bool, palette: &Palette) -> Div {
    div()
        .truncate()
        .when(numeric, |title| title.text_right())
        .text_size(px(TEXT_SM))
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.fg_muted)
        .child(label)
}

/// A row of a table nothing is chosen in.
pub fn plain_row(palette: &Palette) -> Div {
    let hover = palette.hover;
    h_flex()
        .w_full()
        .h(px(VIRTUAL_TABLE_ROW_HEIGHT))
        .items_center()
        .border_b_1()
        .border_color(palette.border)
        .text_size(px(TEXT_ROW))
        .hover(move |style| style.bg(hover))
}

/// A cell of a table; numbers go at the right, in monospace.
pub fn table_cell(width: f32, numeric: bool) -> Div {
    cell(numeric).w(relative(width))
}

/// A cell without a width.
pub fn cell(numeric: bool) -> Div {
    div()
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
