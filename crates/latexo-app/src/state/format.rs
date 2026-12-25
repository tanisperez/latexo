//! Values as people read them, in the active language: the number with its separators
//! (`telaio_app::number`) and the unit from the locale files, so `18 %` in Spanish is `18%` in
//! English. Never used in logs.

use std::path::{MAIN_SEPARATOR, Path};

use latexo_core::units::{Scaled, TemperatureUnit, Uptime, scale_bytes};
use rust_i18n::t;
use telaio_app::number::{format_decimal, format_integer};

/// A share from 0 to 1 as a percentage with `decimals` decimals: `18 %`, `99,1 %`.
pub fn percent(ratio: f32, decimals: usize) -> String {
    percent_value(f64::from(ratio) * 100.0, decimals)
}

/// A value already in percent: `18 %`.
pub fn percent_value(value: f64, decimals: usize) -> String {
    t!("units.percent", value = format_decimal(value, decimals)).into_owned()
}

fn scaled(scaled: Scaled) -> String {
    format!(
        "{} {}",
        format_decimal(scaled.value, scaled.decimals),
        scaled.unit
    )
}

/// A size: `16,6 GB`.
pub fn bytes(bytes: u64) -> String {
    scaled(scale_bytes(bytes as f64))
}

/// A rate: `41,2 KB/s`.
pub fn rate(per_sec: f64) -> String {
    t!("units.per_second", value = scaled(scale_bytes(per_sec))).into_owned()
}

/// A size without decimals, for the top of a scale and the memory installed: `32 GB`.
pub fn bytes_round(bytes: u64) -> String {
    scaled(Scaled {
        decimals: 0,
        ..scale_bytes(bytes as f64)
    })
}

/// A rate without decimals, for the top of a scale: `40 MB/s`.
pub fn rate_round(per_sec: f64) -> String {
    t!("units.per_second", value = bytes_round(per_sec as u64)).into_owned()
}

/// A temperature in the unit of the settings: `58 °C`.
pub fn temperature(celsius: f32, unit: TemperatureUnit) -> String {
    format!(
        "{} {}",
        format_decimal(f64::from(unit.convert(celsius)).round(), 0),
        unit.symbol()
    )
}

/// Power: `214 W`, `7,5 W`.
pub fn watts(watts: f32) -> String {
    let value = f64::from(watts.abs());
    let decimals = if value < 10.0 { 1 } else { 0 };
    format!("{} W", format_decimal(value, decimals))
}

/// The model of a processor without the marks and words around it: `Intel Core i5-1235U`.
pub fn processor(brand: &str) -> String {
    let name = brand.replace("(R)", "").replace("(TM)", "");
    let name = name.split_once(" Gen ").map_or(&*name, |(_, name)| name);
    let name = name.split(" @ ").next().unwrap_or(name);
    name.split_whitespace()
        .filter(|word| !word.ends_with("-Core") && !matches!(*word, "CPU" | "Processor"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A clock: `4,62 GHz`, `800 MHz`.
pub fn frequency(mhz: u64) -> String {
    if mhz >= 1000 {
        format!("{} GHz", format_decimal(mhz as f64 / 1000.0, 2))
    } else {
        format!("{} MHz", format_integer(mhz))
    }
}

/// A fan speed: `1.240 rpm`.
pub fn rpm(rpm: u32) -> String {
    format!("{} rpm", format_integer(u64::from(rpm)))
}

/// A decimal number with the separators of the language.
pub fn decimal(value: f64, decimals: usize) -> String {
    format_decimal(value, decimals)
}

/// Seconds: `1 s`, `0,5 s`.
pub fn seconds(secs: f64) -> String {
    let decimals = if secs.fract() == 0.0 { 0 } else { 1 };
    format!("{} s", format_decimal(secs, decimals))
}

/// An integer with the separators of the language: `3.412`.
pub fn integer(value: usize) -> String {
    format_integer(value as u64)
}

/// A length of time with its two biggest units: `9 s`, `2 min 9 s`, `3 h 4 min`, `2 d 6 h`.
pub fn duration(secs: f64) -> String {
    let secs = secs.max(0.0).round() as u64;
    match secs {
        0..60 => t!("units.seconds", seconds = secs).into_owned(),
        60..3600 if secs.is_multiple_of(60) => {
            t!("units.minutes", minutes = secs / 60).into_owned()
        }
        60..3600 => t!(
            "units.minutes_seconds",
            minutes = secs / 60,
            seconds = secs % 60
        )
        .into_owned(),
        _ => uptime(secs),
    }
}

/// A path with the home folder as `~`.
pub fn path(path: &Path) -> String {
    let home = std::env::home_dir().filter(|home| home.parent().is_some());
    match home.and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

/// A path in at most `most` characters when its last part fits, without its first folders:
/// `…/release/deps`.
pub fn short_path(whole: &Path, most: usize) -> String {
    let whole = path(whole);
    let excess = whole.chars().count().saturating_sub(most);
    if excess == 0 {
        return whole;
    }
    let cut = whole.char_indices().nth(excess + 1).map_or(0, |(at, _)| at);
    let tail = whole.get(cut..).unwrap_or_default();
    let start = tail.find(MAIN_SEPARATOR).map(|at| cut + at);
    match start.or_else(|| whole.rfind(MAIN_SEPARATOR)) {
        Some(at) if at > 0 => format!("…{}", whole.get(at..).unwrap_or_default()),
        _ => whole,
    }
}

/// A duration: `13 d 5 h`, `5 h 12 min`, `3 min`.
pub fn uptime(secs: u64) -> String {
    let Uptime {
        days,
        hours,
        minutes,
    } = Uptime::from_secs(secs);
    if days > 0 {
        t!("units.days_hours", days = days, hours = hours).into_owned()
    } else if hours > 0 {
        t!("units.hours_minutes", hours = hours, minutes = minutes).into_owned()
    } else {
        t!("units.minutes", minutes = minutes).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_long_path_loses_its_first_folders() {
        let path = Path::new("/srv/one/two/three/file.txt");
        assert_eq!(short_path(path, 40), "/srv/one/two/three/file.txt");
        assert_eq!(short_path(path, 20), "…/two/three/file.txt");
        assert_eq!(short_path(path, 5), "…/file.txt");
    }

    #[test]
    fn a_processor_is_only_its_model() {
        let intel = "12th Gen Intel(R) Core(TM) i5-1235U";
        assert_eq!(processor(intel), "Intel Core i5-1235U");
        let older = "Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz";
        assert_eq!(processor(older), "Intel Core i7-8700K");
        let amd = "AMD Ryzen 9 9900X 12-Core Processor";
        assert_eq!(processor(amd), "AMD Ryzen 9 9900X");
    }

    #[test]
    fn units_follow_the_values() {
        assert!(watts(214.4).starts_with("214"));
        assert!(frequency(4620).ends_with("GHz"));
        assert!(frequency(800).ends_with("MHz"));
        assert!(bytes_round(33_313_157_120).starts_with("31 "));
        assert!(rpm(1240).ends_with("rpm"));
        assert_eq!(duration(9.2), "9 s");
        assert_eq!(duration(129.0), "2 min 9 s");
        assert_eq!(duration(120.0), "2 min");
        assert!(temperature(100.0, TemperatureUnit::Fahrenheit).starts_with("212"));
    }
}
