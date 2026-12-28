//! The figures of the memory on the dashboard, at the right of its chart: how it is shared out and
//! the modules it is made of.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::hardware::MemoryModules;
use latexo_core::{Sample, SeriesKey};
use rust_i18n::t;

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::readings::Readings;
use crate::theme::metrics::{
    CORE_TEXT_LARGE, LEGEND_DOT, MEMORY_GAP, MEMORY_ROW_HEIGHT, MEMORY_SHARE_HEIGHT, MEMORY_WIDE,
    MEMORY_WIDTH, MEMORY_WIDTH_NARROW, MODULE_WIDTH, MODULE_WIDTH_MANY, ROW_PADDING, TEXT_SM,
};
use crate::theme::{LatexoColors, Palette};

use super::root::AppView;
use super::widgets::palette_mono;

/// The opacity of the cache, next to the memory in use.
const CACHE: f32 = 0.45;
/// The most places for modules that are drawn. A server has dozens.
const MAX_DRAWN: usize = 8;

impl AppView {
    /// How the memory is shared out and its modules, in a block `width` wide with this `height`
    /// left. What does not fit is left out, from the bottom up.
    pub(super) fn memory_facts(
        &self,
        readings: &Readings,
        width: f32,
        height: f32,
        palette: &Palette,
    ) -> Option<impl IntoElement + use<>> {
        let sample = self.monitor.latest.as_deref()?;
        let get = |key: SeriesKey| readings.get(&key);
        let total = sample.memory.total;
        let used = get(SeriesKey::MemoryUsed);
        // Windows does not tell the cache apart from the free memory.
        let cached = get(SeriesKey::MemoryCached).filter(|cached| *cached > 0.0);
        let swap = get(SeriesKey::SwapUsed).filter(|_| sample.memory.swap_total > 0);

        let color = palette.lane(Lane::Memory);
        let light = color.opacity(CACHE);
        let part = |value: Option<f32>, color: Hsla| {
            let share = value.unwrap_or(0.0) / total.max(1) as f32;
            div()
                .h_full()
                .w(relative(share.clamp(0.0, 1.0)))
                .rounded(px(3.0))
                .bg(color)
        };
        let bar = h_flex()
            .flex_none()
            .h(px(MEMORY_SHARE_HEIGHT))
            .gap(px(2.0))
            .child(part(used, color))
            .children(cached.map(|cached| part(Some(cached), light)))
            .child(div().flex_1().h_full().rounded(px(3.0)).bg(palette.hover));

        // The rows stay where they are over a moment without readings.
        let missing =
            |known: bool| (known && readings.is_missing()).then(|| t!("common.dash").into_owned());
        let bytes = |value: Option<f32>, known: bool| {
            let value = value.map(|value| format::bytes(value as u64));
            value.or_else(|| missing(known))
        };
        let caches = sample.memory.cached() > 0;
        let swaps = sample.memory.swap_total > 0;
        let rows = [
            (
                t!("charts.memory_installed"),
                Some(format::bytes_round(installed(sample))),
                None,
            ),
            (t!("charts.memory_in_use"), bytes(used, true), Some(color)),
            (t!("open.cache"), bytes(cached, caches), Some(light)),
            (t!("open.swap"), bytes(swap, swaps), None),
        ];
        let border = palette.border;
        let rows = rows
            .into_iter()
            .filter_map(|(name, value, color)| Some((name.into_owned(), value?, color)))
            .enumerate()
            .map(|(index, (name, value, color))| {
                h_flex()
                    .flex_none()
                    .h(px(MEMORY_ROW_HEIGHT))
                    .items_center()
                    .when(index > 0, |row| row.border_t_1().border_color(border))
                    .child(
                        h_flex()
                            .flex_1()
                            .items_center()
                            .gap(px(7.0))
                            .text_color(palette.fg_muted)
                            .child(name)
                            .children(color.map(|color| {
                                div().size(px(LEGEND_DOT)).rounded(px(2.0)).bg(color)
                            })),
                    )
                    .child(
                        div()
                            .font_family(palette_mono())
                            .text_size(px(CORE_TEXT_LARGE))
                            .font_weight(FontWeight::MEDIUM)
                            .child(value),
                    )
            });
        let left = height - MEMORY_SHARE_HEIGHT - 2.0 * MEMORY_GAP;
        let fit = (left / MEMORY_ROW_HEIGHT).max(0.0) as usize;
        let rows: Vec<_> = rows.take(fit).collect();
        let wide = width >= MEMORY_WIDE;
        let modules = sample
            .modules
            .as_ref()
            .filter(|_| fit > rows.len())
            .map(|modules| modules_line(modules, wide, palette));
        Some(
            v_flex()
                .flex_none()
                .w(px(if wide {
                    MEMORY_WIDTH
                } else {
                    MEMORY_WIDTH_NARROW
                }))
                .h_full()
                .mr(px(ROW_PADDING))
                .justify_center()
                .gap(px(MEMORY_GAP))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(TEXT_SM))
                .when(height >= MEMORY_ROW_HEIGHT, |facts| facts.child(bar))
                .child(v_flex().flex_none().children(rows))
                .children(modules),
        )
    }
}

/// The memory of the machine. The system keeps a part of it for itself, the modules have it whole.
pub(super) fn installed(sample: &Sample) -> u64 {
    sample
        .modules
        .as_ref()
        .map_or(sample.memory.total, |modules| modules.sizes.iter().sum())
}

/// The places for modules, the full ones filled, and what is in them.
fn modules_line(
    modules: &MemoryModules,
    wide: bool,
    palette: &Palette,
) -> impl IntoElement + use<> {
    let count = modules.sizes.len();
    let slots = modules.slots.unwrap_or(count);
    let few = slots <= 2;
    let color = palette.lane(Lane::Memory);
    let (full, empty) = (color.opacity(CACHE), palette.border_strong);
    let sizes: Vec<String> = modules
        .sizes
        .iter()
        .map(|size| format::bytes_round(*size))
        .collect();
    let about = SharedString::from(sizes.join(" + "));
    h_flex()
        .id("memory-modules")
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .text_color(palette.fg_muted)
        .when(slots <= MAX_DRAWN, |line| {
            line.child(
                h_flex()
                    .flex_none()
                    .gap(px(3.0))
                    .children((0..slots).map(move |slot| {
                        let place = div()
                            .w(px(if few { MODULE_WIDTH } else { MODULE_WIDTH_MANY }))
                            .h(px(MODULE_WIDTH_MANY))
                            .rounded(px(2.0))
                            .border_1();
                        match slot < count {
                            true => place.border_color(color).bg(full),
                            false => place.border_color(empty),
                        }
                    })),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(modules_text(modules, wide && few)),
        )
        .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
}

/// `2 of 2 modules, DDR4 at 3200 MT/s`, or `2 of 2, DDR4 3200 MT/s`.
fn modules_text(modules: &MemoryModules, whole: bool) -> String {
    let count = modules.sizes.len();
    let slots = modules.slots.unwrap_or(count);
    let places = match whole {
        true => t!("charts.modules", modules = count, slots = slots),
        false => t!("charts.modules_short", modules = count, slots = slots),
    };
    let memory = match (&modules.kind, modules.speed_mts) {
        (Some(kind), Some(speed)) if whole => {
            t!("charts.memory_speed", kind = kind, speed = speed).into_owned()
        }
        (Some(kind), Some(speed)) => format!("{kind} {speed} MT/s"),
        (Some(kind), None) => kind.clone(),
        (None, Some(speed)) => format!("{speed} MT/s"),
        (None, None) => return places.into_owned(),
    };
    format!("{places}, {memory}")
}

#[cfg(test)]
mod tests {
    use super::{installed, modules_text};
    use latexo_core::Sample;
    use latexo_core::hardware::MemoryModules;
    use pretty_assertions::assert_eq;

    #[test]
    fn the_memory_installed_is_the_one_of_the_modules() {
        let mut sample = Sample::default();
        sample.memory.total = 31;
        assert_eq!(installed(&sample), 31);
        sample.modules = Some(MemoryModules {
            sizes: vec![16, 16],
            ..MemoryModules::default()
        });
        assert_eq!(installed(&sample), 32);
    }

    #[test]
    fn the_modules_tell_only_what_is_known() {
        let mut modules = MemoryModules {
            sizes: vec![16],
            slots: Some(2),
            ..MemoryModules::default()
        };
        assert!(!modules_text(&modules, true).contains("MT/s"));
        modules.kind = Some("DDR5".into());
        assert!(modules_text(&modules, false).ends_with(", DDR5"));
        modules.speed_mts = Some(5600);
        assert!(modules_text(&modules, false).ends_with(", DDR5 5600 MT/s"));
    }
}
