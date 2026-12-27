//! The units values are shown in. Only the choice of unit and of decimals lives here; the app
//! writes the number with the separators of the active language (`telaio_app::number`).

/// A size or rate scaled to a readable unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scaled {
    /// The value in [`Scaled::unit`].
    pub value: f64,
    /// The unit: `B`, `KB`, `MB`, `GB` or `TB` (binary multiples, as Windows names them).
    pub unit: &'static str,
    /// The decimals worth showing: about three significant digits, none for bytes.
    pub decimals: usize,
}

const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

/// `bytes` in the biggest unit that keeps the value at 1 or more.
pub fn scale_bytes(bytes: f64) -> Scaled {
    let mut value = bytes.max(0.0);
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    // 1023.6 KB rounds to "1024 KB": show the next unit instead.
    if unit < UNITS.len() - 1 && value >= 999.5 {
        value /= 1024.0;
        unit += 1;
    }
    let decimals = if unit == 0 { 0 } else { decimals_for(value) };
    Scaled {
        value,
        unit: UNITS[unit],
        decimals,
    }
}

/// About three significant digits: 2 decimals under 10, 1 under 100, none above.
pub fn decimals_for(value: f64) -> usize {
    let value = value.abs();
    if value < 10.0 {
        2
    } else if value < 100.0 {
        1
    } else {
        0
    }
}

/// The top of a chart whose highest value is `max`: the next round number (1, 2, 3, 4, 6 or 8 in
/// front of the zeros), never under `floor`, so the scale changes seldom.
pub fn nice_ceiling(max: f64, floor: f64) -> f64 {
    let max = if max.is_finite() { max } else { 0.0 }.max(floor);
    if max <= 0.0 {
        return 1.0;
    }
    let base = 10f64.powf(max.log10().floor());
    [1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 10.0]
        .into_iter()
        .map(|step| step * base)
        .find(|top| *top >= max * 0.999)
        .unwrap_or(max)
}

/// As [`nice_ceiling`], for bytes: round in the unit it is written in (`40 MB`, not `38,1 MB`).
pub fn nice_bytes(max: f64, floor: f64) -> f64 {
    let max = max.max(floor).max(1.0);
    let unit = 1024f64.powf(max.log(1024.0).floor());
    let top = nice_ceiling(max / unit, 0.0);
    if top >= 1000.0 {
        1024.0 * unit
    } else {
        top * unit
    }
}

/// The top of a chart of shares whose highest value is `max`: 10, 25, 50 or 100 %, the first one
/// with some room over it.
pub fn share_ceiling(max: f32) -> f32 {
    [0.1, 0.25, 0.5]
        .into_iter()
        .find(|top| max <= top * 0.95)
        .unwrap_or(1.0)
}

/// How hot a processor is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Heat {
    /// Under 55 °C.
    Cool,
    /// From 55 °C.
    Warm,
    /// From 70 °C.
    Hot,
    /// From 85 °C.
    Critical,
}

impl Heat {
    /// Every one, the coolest first.
    pub const ALL: [Heat; 4] = [Heat::Cool, Heat::Warm, Heat::Hot, Heat::Critical];

    /// Where it starts, °C. The first one has no start.
    pub fn from_celsius(self) -> Option<f32> {
        match self {
            Heat::Cool => None,
            Heat::Warm => Some(55.0),
            Heat::Hot => Some(70.0),
            Heat::Critical => Some(85.0),
        }
    }

    /// The one of `celsius`, rounded as it is written.
    pub fn of(celsius: f32) -> Self {
        Self::ALL
            .into_iter()
            .rev()
            .find(|heat| {
                heat.from_celsius()
                    .is_none_or(|from| celsius.round() >= from)
            })
            .unwrap_or(Heat::Cool)
    }
}

/// The temperature unit of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TemperatureUnit {
    /// Degrees Celsius, the default.
    #[default]
    Celsius,
    /// Degrees Fahrenheit.
    Fahrenheit,
}

impl TemperatureUnit {
    /// `celsius` in this unit.
    pub fn convert(self, celsius: f32) -> f32 {
        match self {
            TemperatureUnit::Celsius => celsius,
            TemperatureUnit::Fahrenheit => celsius * 9.0 / 5.0 + 32.0,
        }
    }

    /// The symbol written after the number.
    pub fn symbol(self) -> &'static str {
        match self {
            TemperatureUnit::Celsius => "°C",
            TemperatureUnit::Fahrenheit => "°F",
        }
    }
}

/// A duration split for display: `13 d 5 h`, `5 h 12 min`, `3 min`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Uptime {
    /// Whole days.
    pub days: u64,
    /// Hours after the days.
    pub hours: u64,
    /// Minutes after the hours.
    pub minutes: u64,
}

impl Uptime {
    /// Splits `secs`.
    pub fn from_secs(secs: u64) -> Self {
        Self {
            days: secs / 86_400,
            hours: secs % 86_400 / 3600,
            minutes: secs % 3600 / 60,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn bytes_scale_to_the_biggest_unit() {
        assert_eq!(scale_bytes(512.0).unit, "B");
        assert_eq!(scale_bytes(512.0).decimals, 0);
        let kb = scale_bytes(42_188.8);
        assert_eq!(kb.unit, "KB");
        assert!((kb.value - 41.2).abs() < 0.01);
        assert_eq!(kb.decimals, 1);
        let gb = scale_bytes(16.6 * 1024.0 * 1024.0 * 1024.0);
        assert_eq!(gb.unit, "GB");
        assert_eq!(gb.decimals, 1);
        assert_eq!(scale_bytes(1023.9 * 1024.0).unit, "MB");
        assert_eq!(scale_bytes(-3.0).value, 0.0);
    }

    #[test]
    fn fahrenheit_converts() {
        assert_eq!(TemperatureUnit::Fahrenheit.convert(100.0), 212.0);
        assert_eq!(TemperatureUnit::Celsius.convert(58.0), 58.0);
    }

    #[test]
    fn shares_get_the_lowest_top_with_room() {
        assert_eq!(share_ceiling(0.0), 0.1);
        assert_eq!(share_ceiling(0.09), 0.1);
        assert_eq!(share_ceiling(0.1), 0.25);
        assert_eq!(share_ceiling(0.4), 0.5);
        assert_eq!(share_ceiling(0.49), 1.0);
        assert_eq!(share_ceiling(1.0), 1.0);
    }

    #[test]
    fn heat_goes_by_the_temperature_written() {
        assert_eq!(Heat::of(20.0), Heat::Cool);
        assert_eq!(Heat::of(54.4), Heat::Cool);
        assert_eq!(Heat::of(54.6), Heat::Warm);
        assert_eq!(Heat::of(70.0), Heat::Hot);
        assert_eq!(Heat::of(101.0), Heat::Critical);
    }

    #[test]
    fn uptime_splits() {
        assert_eq!(
            Uptime::from_secs(13 * 86_400 + 5 * 3600 + 61),
            Uptime {
                days: 13,
                hours: 5,
                minutes: 1
            }
        );
    }

    #[test]
    fn chart_tops_are_round() {
        assert_eq!(nice_ceiling(173.0, 20.0), 200.0);
        assert_eq!(nice_ceiling(3.0, 20.0), 20.0);
        assert_eq!(nice_ceiling(0.0, 0.0), 1.0);
        let mega = 1024.0 * 1024.0;
        assert_eq!(nice_bytes(35.0 * mega, 0.0), 40.0 * mega);
        assert_eq!(nice_bytes(990.0 * mega, 0.0), 1024.0 * mega);
        assert_eq!(nice_bytes(10.0, mega), mega);
    }
}
