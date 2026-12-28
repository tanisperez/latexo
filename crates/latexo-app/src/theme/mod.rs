//! Latexo's visual foundations on top of telaio: the color theme of the settings, the colors of
//! the data ([`LatexoColors`]) and the layout metrics.

pub mod metrics;

pub use telaio_ui::{Palette, PaletteExt};

use gpui_kit::{App, Hsla, rgb};
use latexo_core::units::Heat;

use crate::state::lane::Lane;
use crate::state::settings::Settings;

/// Loads the light and dark themes. Call once, after `window::init`, before opening the window.
pub fn install(cx: &mut App, settings: &Settings) {
    telaio_ui::install(cx, &theme_family(settings));
}

/// Applies the color theme and the window corners of `settings`, live.
pub fn apply(cx: &mut App, settings: &Settings) {
    telaio_ui::apply(cx, &theme_family(settings));
}

fn theme_family(settings: &Settings) -> telaio_ui::ThemeFamily {
    telaio_ui::ThemeFamily::new("Latexo")
        .color_theme(settings.color_theme)
        .square_corners(!settings.rounded_corners)
}

/// The colors of the data. They do not change with the color theme, so a resource always looks
/// the same; the pairs were checked for color blindness next to each other.
pub trait LatexoColors {
    /// The color of a lane: blue for the processor, violet for the GPU, green for memory, magenta
    /// for what flows and orange for heat.
    fn lane(&self, lane: Lane) -> Hsla;

    /// The color of a range of temperature, readable as text on the background.
    fn heat(&self, heat: Heat) -> Hsla;
}

impl LatexoColors for Palette {
    fn lane(&self, lane: Lane) -> Hsla {
        let (dark, light) = match lane {
            Lane::Cpu => (0x0078d4, 0x005fb8),
            Lane::Gpu => (0xa283ff, 0x8a5cf5),
            Lane::Memory => (0x00a888, 0x009d80),
            Lane::Disk | Lane::Network => (0xb946a2, 0x9b3b78),
            Lane::Temperature => (0xe07a2e, 0xd9661a),
            Lane::Pressure => (0xd9a441, 0x9a6700),
        };
        rgb(if self.dark { dark } else { light }).into()
    }

    fn heat(&self, heat: Heat) -> Hsla {
        let (dark, light) = match heat {
            Heat::Cool => (0x6cb8d9, 0x1f6f91),
            Heat::Warm => (0xe8b75a, 0x8a5a00),
            Heat::Hot => (0xf08a3c, 0xb04c0c),
            Heat::Critical => (0xff5c6c, 0xc0262d),
        };
        rgb(if self.dark { dark } else { light }).into()
    }
}
