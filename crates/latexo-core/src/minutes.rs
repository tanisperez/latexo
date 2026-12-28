//! The minute history: the average of every series over each minute, kept for a day and
//! saved between runs, for the 6 hour and day ranges. Its times are Unix seconds (the
//! start of each minute), so a saved history lines up with a new run.
//!
//! [`Aggregator`] turns samples into minute averages, and [`to_text`] and [`from_text`] read and
//! write the file: a header with the series names ([`SeriesKey::code`]), then one line per minute.
//! The minutes Latexo was not running are missing.

use std::collections::BTreeMap;

use crate::history::{History, SeriesKey};

/// The length of a minute, in seconds.
pub const MINUTE: f64 = 60.0;

impl SeriesKey {
    /// A stable name for the file: `cpu_usage`, `core:3`, `sensor:coretemp Core 4`.
    pub fn code(&self) -> String {
        match self {
            SeriesKey::CpuUsage => "cpu_usage".into(),
            SeriesKey::CpuUser => "cpu_user".into(),
            SeriesKey::CpuSystem => "cpu_system".into(),
            SeriesKey::CpuTemperature => "cpu_temperature".into(),
            SeriesKey::CpuFrequency => "cpu_frequency".into(),
            SeriesKey::CpuPower => "cpu_power".into(),
            SeriesKey::Core(index) => format!("core:{index}"),
            SeriesKey::CoreTemperature(index) => format!("core_temperature:{index}"),
            SeriesKey::MemoryUsed => "memory_used".into(),
            SeriesKey::MemoryCached => "memory_cached".into(),
            SeriesKey::SwapUsed => "swap_used".into(),
            SeriesKey::DiskRead => "disk_read".into(),
            SeriesKey::DiskWrite => "disk_write".into(),
            SeriesKey::NetReceived => "net_received".into(),
            SeriesKey::NetSent => "net_sent".into(),
            SeriesKey::CpuPressure => "cpu_pressure".into(),
            SeriesKey::MemoryPressure => "memory_pressure".into(),
            SeriesKey::MemoryFullPressure => "memory_full_pressure".into(),
            SeriesKey::DiskPressure => "disk_pressure".into(),
            SeriesKey::DiskFullPressure => "disk_full_pressure".into(),
            SeriesKey::DeviceRead(name) => format!("device_read:{}", clean(name)),
            SeriesKey::DeviceWrite(name) => format!("device_write:{}", clean(name)),
            SeriesKey::DeviceBusy(name) => format!("device_busy:{}", clean(name)),
            SeriesKey::InterfaceReceived(name) => format!("interface_received:{}", clean(name)),
            SeriesKey::InterfaceSent(name) => format!("interface_sent:{}", clean(name)),
            SeriesKey::GpuEngine(name) => format!("gpu_engine:{}", clean(name)),
            SeriesKey::GpuUsage(index) => format!("gpu_usage:{index}"),
            SeriesKey::GpuMemory(index) => format!("gpu_memory:{index}"),
            SeriesKey::GpuTemperature(index) => format!("gpu_temperature:{index}"),
            SeriesKey::GpuPower(index) => format!("gpu_power:{index}"),
            SeriesKey::Sensor(label) => format!("sensor:{}", clean(label)),
            SeriesKey::Fan(label) => format!("fan:{}", clean(label)),
        }
    }

    /// The series named `code`, `None` for a name this version does not know.
    pub fn parse(code: &str) -> Option<Self> {
        let simple = match code {
            "cpu_usage" => Some(SeriesKey::CpuUsage),
            "cpu_user" => Some(SeriesKey::CpuUser),
            "cpu_system" => Some(SeriesKey::CpuSystem),
            "cpu_temperature" => Some(SeriesKey::CpuTemperature),
            "cpu_frequency" => Some(SeriesKey::CpuFrequency),
            "cpu_power" => Some(SeriesKey::CpuPower),
            "memory_used" => Some(SeriesKey::MemoryUsed),
            "memory_cached" => Some(SeriesKey::MemoryCached),
            "swap_used" => Some(SeriesKey::SwapUsed),
            "disk_read" => Some(SeriesKey::DiskRead),
            "disk_write" => Some(SeriesKey::DiskWrite),
            "net_received" => Some(SeriesKey::NetReceived),
            "net_sent" => Some(SeriesKey::NetSent),
            "cpu_pressure" => Some(SeriesKey::CpuPressure),
            "memory_pressure" => Some(SeriesKey::MemoryPressure),
            "memory_full_pressure" => Some(SeriesKey::MemoryFullPressure),
            "disk_pressure" => Some(SeriesKey::DiskPressure),
            "disk_full_pressure" => Some(SeriesKey::DiskFullPressure),
            _ => None,
        };
        if simple.is_some() {
            return simple;
        }
        let (kind, rest) = code.split_once(':')?;
        let index = || rest.parse::<usize>().ok();
        match kind {
            "core" => index().map(SeriesKey::Core),
            "core_temperature" => index().map(SeriesKey::CoreTemperature),
            "gpu_usage" => index().map(SeriesKey::GpuUsage),
            "gpu_memory" => index().map(SeriesKey::GpuMemory),
            "gpu_temperature" => index().map(SeriesKey::GpuTemperature),
            "gpu_power" => index().map(SeriesKey::GpuPower),
            "device_read" => Some(SeriesKey::DeviceRead(rest.to_string())),
            "device_write" => Some(SeriesKey::DeviceWrite(rest.to_string())),
            "device_busy" => Some(SeriesKey::DeviceBusy(rest.to_string())),
            "interface_received" => Some(SeriesKey::InterfaceReceived(rest.to_string())),
            "interface_sent" => Some(SeriesKey::InterfaceSent(rest.to_string())),
            "gpu_engine" => Some(SeriesKey::GpuEngine(rest.to_string())),
            "sensor" => Some(SeriesKey::Sensor(rest.to_string())),
            "fan" => Some(SeriesKey::Fan(rest.to_string())),
            _ => None,
        }
    }
}

/// A label without the characters the file uses as separators.
fn clean(label: &str) -> String {
    label.replace(['\t', '\n', '\r'], " ")
}

/// Adds up the samples of the current minute and gives their averages when the minute ends.
#[derive(Debug, Clone, Default)]
pub struct Aggregator {
    minute: Option<i64>,
    sums: BTreeMap<SeriesKey, (f64, u32)>,
}

impl Aggregator {
    /// Adds the values read at Unix time `now`. Returns the averages of the previous minute,
    /// with the time of its start, once `now` falls in a new one.
    pub fn add(
        &mut self,
        now: f64,
        values: Vec<(SeriesKey, f32)>,
    ) -> Option<(f64, Vec<(SeriesKey, f32)>)> {
        let minute = (now / MINUTE).floor() as i64;
        let finished = match self.minute {
            Some(current) if current != minute => Some(self.take(current)),
            _ => None,
        };
        self.minute = Some(minute);
        for (key, value) in values {
            if value.is_finite() {
                let entry = self.sums.entry(key).or_insert((0.0, 0));
                entry.0 += f64::from(value);
                entry.1 += 1;
            }
        }
        finished
    }

    fn take(&mut self, minute: i64) -> (f64, Vec<(SeriesKey, f32)>) {
        let values = std::mem::take(&mut self.sums)
            .into_iter()
            .map(|(key, (sum, count))| (key, (sum / f64::from(count)) as f32))
            .collect();
        (minute as f64 * MINUTE, values)
    }

    /// Forgets the minute in progress.
    pub fn clear(&mut self) {
        self.minute = None;
        self.sums.clear();
    }
}

/// The history as text: a header with the series names, then one line per minute, the time
/// first. Values are separated by tabs; a gap is an empty field.
pub fn to_text(history: &History) -> String {
    let keys: Vec<&SeriesKey> = history.keys().collect();
    let mut out = String::from("time");
    for key in &keys {
        out.push('\t');
        out.push_str(&key.code());
    }
    out.push('\n');
    for (index, time) in history.times().iter().enumerate() {
        out.push_str(&format!("{time:.0}"));
        for key in &keys {
            out.push('\t');
            if let Some(value) = history
                .series(key)
                .and_then(|series| series.values().get(index))
                .filter(|value| value.is_finite())
            {
                out.push_str(&value.to_string());
            }
        }
        out.push('\n');
    }
    out
}

/// Reads a history written by [`to_text`] into one of `capacity` minutes, dropping the minutes
/// before `since` (Unix seconds). Unknown series and broken lines are skipped.
pub fn from_text(text: &str, capacity: usize, since: f64) -> History {
    let mut history = History::new(capacity);
    let mut lines = text.lines();
    let Some(header) = lines.next() else {
        return history;
    };
    let keys: Vec<Option<SeriesKey>> = header.split('\t').skip(1).map(SeriesKey::parse).collect();
    for line in lines {
        let mut fields = line.split('\t');
        let Some(time) = fields.next().and_then(|time| time.parse::<f64>().ok()) else {
            continue;
        };
        if time < since || history.times().back().is_some_and(|last| time <= *last) {
            continue;
        }
        let values = keys
            .iter()
            .zip(fields)
            .filter_map(|(key, field)| Some((key.clone()?, field.parse::<f32>().ok()?)))
            .collect();
        history.push_values(time, values);
    }
    history
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn every_key_parses_back_from_its_code() {
        for key in [
            SeriesKey::CpuUsage,
            SeriesKey::Core(7),
            SeriesKey::CoreTemperature(3),
            SeriesKey::GpuUsage(1),
            SeriesKey::Sensor("coretemp Core 4".into()),
            SeriesKey::Fan("thinkpad fan1".into()),
            SeriesKey::InterfaceSent("wlan0".into()),
            SeriesKey::DeviceRead("nvme0n1p2".into()),
            SeriesKey::GpuEngine("render".into()),
            SeriesKey::DiskFullPressure,
        ] {
            assert_eq!(SeriesKey::parse(&key.code()), Some(key));
        }
        assert_eq!(SeriesKey::parse("nope"), None);
        assert_eq!(SeriesKey::parse("core:x"), None);
    }

    #[test]
    fn the_aggregator_averages_each_minute() {
        let mut aggregator = Aggregator::default();
        assert_eq!(aggregator.add(60.0, vec![(SeriesKey::CpuUsage, 0.2)]), None);
        assert_eq!(aggregator.add(90.0, vec![(SeriesKey::CpuUsage, 0.4)]), None);
        let (time, values) = aggregator
            .add(125.0, vec![(SeriesKey::CpuUsage, 1.0)])
            .unwrap_or_default();
        assert_eq!(time, 60.0);
        assert_eq!(values.len(), 1);
        assert!((values[0].1 - 0.3).abs() < 1e-6);
    }

    #[test]
    fn the_text_round_trips_and_old_minutes_are_dropped() {
        let mut history = History::new(10);
        history.push_values(60.0, vec![(SeriesKey::CpuUsage, 0.5)]);
        history.push_values(120.0, vec![(SeriesKey::Sensor("a b".into()), 40.0)]);
        history.push_values(180.0, vec![(SeriesKey::CpuUsage, 0.25)]);
        let text = to_text(&history);
        let read = from_text(&text, 10, 0.0);
        assert_eq!(read.times(), history.times());
        assert_eq!(read.at(&SeriesKey::CpuUsage, 2), Some(0.25));
        assert_eq!(
            read.max_in(&SeriesKey::Sensor("a b".into()), 0..3),
            Some(40.0)
        );
        let recent = from_text(&text, 10, 100.0);
        assert_eq!(recent.len(), 2);
        assert_eq!(from_text("", 10, 0.0).len(), 0);
    }
}
