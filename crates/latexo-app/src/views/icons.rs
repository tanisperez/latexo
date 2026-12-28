//! The icon before the name of a process.

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::state::icons::{ProcessIcon, look_up};
use crate::theme::Palette;
use crate::theme::metrics::{PROCESS_GLYPH, PROCESS_ICON};

use super::root::AppView;

impl AppView {
    /// Looks up the icons of the processes that are new, outside of the thread of the window. They
    /// are drawn with the next reading, except the first ones.
    pub(super) fn look_up_icons(&mut self, cx: &mut Context<Self>) {
        let pixels = self.icon_pixels;
        self.icons.resize(pixels);
        let Some(sample) = self.monitor.latest.clone() else {
            return;
        };
        if self.icons.looking.is_some() || pixels == 0 {
            return;
        }
        let unknown = self.icons.unknown(&sample.processes);
        if unknown.is_empty() {
            return;
        }
        let source = self.icons.source.clone();
        let first = source.is_none();
        let renderer = cx.svg_renderer();
        let read = cx.background_spawn(async move { look_up(source, renderer, pixels, unknown) });
        self.icons.looking = Some(cx.spawn(async move |view, cx| {
            let (source, found) = read.await;
            let _ = view.update(cx, |view, cx| {
                view.icons.looking = None;
                view.icons.source = Some(source);
                view.icons.keep(found);
                if first {
                    cx.notify();
                }
            });
        }));
    }
}

/// The size of the icons in a window, in pixels of the screen.
pub(super) fn pixels_in(window: &Window) -> u32 {
    (PROCESS_ICON * window.scale_factor()).round() as u32
}

/// An icon, or its place while it is not known.
pub(super) fn process_icon(icon: Option<&ProcessIcon>, palette: &Palette) -> Div {
    let glyph = |name| Icon::new(name).with_size(px(PROCESS_GLYPH));
    div()
        .flex_none()
        .size(px(PROCESS_ICON))
        .flex()
        .items_center()
        .justify_center()
        .text_color(palette.fg_muted)
        .map(|place| match icon {
            Some(ProcessIcon::Picture(picture)) => {
                place.child(img(picture.clone()).size(px(PROCESS_ICON)))
            }
            Some(ProcessIcon::Terminal) => place.child(glyph(IconName::Terminal)),
            Some(ProcessIcon::Service) => place.child(glyph(IconName::Cog)),
            None => place,
        })
}
