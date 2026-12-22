//! The picture of the tray icon: the last readings of the processor as five bars on a dark tile,
//! yellow while an alert holds and gray while the charts are paused.

/// Side of the picture, in pixels.
pub const SIZE: usize = 32;
/// The bars.
pub const BARS: usize = 5;
/// The highest bar, in pixels, and the lowest, so an idle processor still shows.
const HIGHEST: u8 = 21;
const LOWEST: u8 = 2;
/// Where the bars go: the first column, their width, the distance between two and their base.
const FIRST: usize = 5;
const WIDTH: usize = 3;
const STEP: usize = 5;
const BASE: usize = 27;
const CORNER: f32 = 8.0;

const TILE: [u8; 3] = [0x0b, 0x0b, 0x10];
const EDGE: [u8; 3] = [0x3a, 0x3c, 0x46];
const CALM: [u8; 3] = [0x4d, 0xaa, 0xfc];
const WARNING: [u8; 3] = [0xe8, 0xb7, 0x5a];
const PAUSED: [u8; 3] = [0x8b, 0x8e, 0x9c];

/// What the bars say with their color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mood {
    /// Nothing to say.
    #[default]
    Calm,
    /// An alert holds.
    Warning,
    /// The charts are paused.
    Paused,
}

/// What the icon shows. Two equal ones have the same picture, so it is only sent when it changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrayPicture {
    heights: [u8; BARS],
    mood: Mood,
}

impl TrayPicture {
    /// The picture of the processor's last readings, 0 to 1, oldest first.
    pub fn new(readings: [f32; BARS], mood: Mood) -> Self {
        let height = |value: f32| {
            let height = (value.clamp(0.0, 1.0) * f32::from(HIGHEST)).round() as u8;
            height.max(LOWEST)
        };
        Self {
            heights: readings.map(height),
            mood,
        }
    }

    /// Its pixels, RGBA.
    pub fn rgba(self) -> Vec<u8> {
        let bar = match self.mood {
            Mood::Calm => CALM,
            Mood::Warning => WARNING,
            Mood::Paused => PAUSED,
        };
        let mut pixels = Vec::with_capacity(SIZE * SIZE * 4);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let inside = coverage(x, y, 0.0);
                let [r, g, b] = match self.is_bar(x, y) {
                    true => bar,
                    false => mix(EDGE, TILE, coverage(x, y, 1.0)),
                };
                pixels.extend([r, g, b, (inside * 255.0).round() as u8]);
            }
        }
        pixels
    }

    fn is_bar(self, x: usize, y: usize) -> bool {
        let Some(from_first) = x.checked_sub(FIRST) else {
            return false;
        };
        let height = self.heights.get(from_first / STEP).copied().unwrap_or(0);
        from_first % STEP < WIDTH && y < BASE && y + usize::from(height) >= BASE
    }
}

/// How much of a pixel is inside the rounded tile made smaller by `inset`, 0 to 1.
fn coverage(x: usize, y: usize, inset: f32) -> f32 {
    let half = SIZE as f32 / 2.0;
    let from_center = |at: usize| (at as f32 + 0.5 - half).abs();
    let straight = half - CORNER;
    let (dx, dy) = (from_center(x) - straight, from_center(y) - straight);
    let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0);
    (CORNER - inset - distance + 0.5).clamp(0.0, 1.0)
}

fn mix(from: [u8; 3], to: [u8; 3], share: f32) -> [u8; 3] {
    std::array::from_fn(|index| {
        let (from, to) = (f32::from(from[index]), f32::from(to[index]));
        (from + (to - from) * share).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn pixel(picture: TrayPicture, x: usize, y: usize) -> [u8; 4] {
        let at = (y * SIZE + x) * 4;
        std::array::from_fn(|index| picture.rgba()[at + index])
    }

    #[test]
    fn the_bars_are_as_high_as_the_readings() {
        let picture = TrayPicture::new([0.0, 0.25, 0.5, 0.75, 1.0], Mood::Calm);
        assert_eq!(picture.rgba().len(), SIZE * SIZE * 4);
        assert_eq!(picture.heights, [2, 5, 11, 16, 21]);
        let blue = [0x4d, 0xaa, 0xfc, 255];
        assert_eq!(pixel(picture, FIRST, BASE - 1), blue);
        assert_ne!(pixel(picture, FIRST, BASE - 3), blue);
        assert_eq!(pixel(picture, FIRST + 4 * STEP, BASE - 21), blue);
        assert_ne!(pixel(picture, FIRST + 4 * STEP, BASE - 22), blue);
        // Out of the rounded corner.
        assert_eq!(pixel(picture, 0, 0)[3], 0);
    }

    #[test]
    fn a_small_change_is_the_same_picture() {
        let calm = |value| TrayPicture::new([value; BARS], Mood::Calm);
        assert_eq!(calm(0.01), calm(0.06));
        assert_ne!(calm(0.01), calm(0.5));
        assert_ne!(calm(0.0), TrayPicture::new([0.0; BARS], Mood::Warning));
    }
}
