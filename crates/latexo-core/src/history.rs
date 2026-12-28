//! The history of every series the charts draw, kept in memory as rings of `f32` aligned on one
//! ring of times: entry `i` of every series was read at `times[i]`. A series that appears later
//! (a USB disk's sensor) is padded with `NaN` before its first value, and a sample that misses it
//! adds a `NaN`, which the charts draw as a gap.
//!
//! The history holds at most [`History::capacity`] samples, enough for the longest range at the
//! shortest interval.

use std::collections::{BTreeMap, VecDeque};

use crate::sample::{Sample, Stall};

/// One series.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SeriesKey {
    /// CPU usage, 0 to 1.
    CpuUsage,
    /// CPU user share, 0 to 1.
    CpuUser,
    /// CPU kernel share, 0 to 1.
    CpuSystem,
    /// The processor temperature to show first, °C.
    CpuTemperature,
    /// Average clock, MHz.
    CpuFrequency,
    /// Power of the processor, watts.
    CpuPower,
    /// One logical processor's usage, 0 to 1.
    Core(usize),
    /// The temperature of a physical core, °C, by its place in `CpuSample::physical_cores`.
    CoreTemperature(usize),
    /// Memory in use, bytes.
    MemoryUsed,
    /// The page cache and other reclaimable memory, bytes.
    MemoryCached,
    /// Swap in use, bytes.
    SwapUsed,
    /// Disk reads, bytes per second.
    DiskRead,
    /// Disk writes, bytes per second.
    DiskWrite,
    /// Network received, bytes per second.
    NetReceived,
    /// Network sent, bytes per second.
    NetSent,
    /// The share of the time some program waited for a processor, 0 to 1.
    CpuPressure,
    /// The same for memory.
    MemoryPressure,
    /// The share of the time every program waited for memory, 0 to 1.
    MemoryFullPressure,
    /// The share of the time some program waited for a disk, 0 to 1.
    DiskPressure,
    /// The share of the time every program waited for a disk, 0 to 1.
    DiskFullPressure,
    /// One disk's reads, by its name, bytes per second.
    DeviceRead(String),
    /// One disk's writes, by its name, bytes per second.
    DeviceWrite(String),
    /// The share of the time one disk was busy, by its name, 0 to 1.
    DeviceBusy(String),
    /// One interface's download, by its name, bytes per second.
    InterfaceReceived(String),
    /// One interface's upload, by its name, bytes per second.
    InterfaceSent(String),
    /// One graphics card's usage, 0 to 1.
    GpuUsage(usize),
    /// One graphics card's memory, bytes.
    GpuMemory(usize),
    /// One graphics card's temperature, °C.
    GpuTemperature(usize),
    /// One graphics card's power, watts.
    GpuPower(usize),
    /// One engine of the graphics card, by its name, 0 to 1.
    GpuEngine(String),
    /// A temperature sensor by label, °C.
    Sensor(String),
    /// A fan by label, rpm.
    Fan(String),
}

/// The values of one series, oldest first, aligned with [`History::times`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Series {
    values: VecDeque<f32>,
}

impl Series {
    /// Every value, oldest first.
    pub fn values(&self) -> &VecDeque<f32> {
        &self.values
    }

    /// The value at `index`, `None` for a gap.
    pub fn at(&self, index: usize) -> Option<f32> {
        self.values.get(index).copied().filter(|v| v.is_finite())
    }
}

/// The time ranges the charts offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord)]
pub enum Range {
    /// The last minute.
    OneMinute,
    /// The last five minutes, the default.
    #[default]
    FiveMinutes,
    /// The last fifteen minutes.
    FifteenMinutes,
    /// The last hour.
    OneHour,
    /// The last six hours, from the minute history.
    SixHours,
    /// The last day, from the minute history.
    Day,
}

impl Range {
    /// Every range, shortest first.
    pub const ALL: [Range; 6] = [
        Range::OneMinute,
        Range::FiveMinutes,
        Range::FifteenMinutes,
        Range::OneHour,
        Range::SixHours,
        Range::Day,
    ];

    /// Whether the range reads the minute history instead of the samples of the last hour.
    pub fn is_long(self) -> bool {
        self.secs() > 3600.0
    }

    /// The length in seconds.
    pub fn secs(self) -> f64 {
        match self {
            Range::OneMinute => 60.0,
            Range::FiveMinutes => 300.0,
            Range::FifteenMinutes => 900.0,
            Range::OneHour => 3600.0,
            Range::SixHours => 6.0 * 3600.0,
            Range::Day => 24.0 * 3600.0,
        }
    }
}

/// Every series, aligned on one ring of times.
#[derive(Debug, Clone, Default)]
pub struct History {
    capacity: usize,
    times: VecDeque<f64>,
    series: BTreeMap<SeriesKey, Series>,
    generation: u64,
}

impl History {
    /// An empty history of at most `capacity` samples.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(2),
            ..Self::default()
        }
    }

    /// The most samples kept.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// The number of samples kept.
    pub fn len(&self) -> usize {
        self.times.len()
    }

    /// Whether no sample was pushed yet.
    pub fn is_empty(&self) -> bool {
        self.times.is_empty()
    }

    /// Grows with every push, a cheap key for caches of derived data.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// When each sample was taken, in seconds since sampling started, oldest first.
    pub fn times(&self) -> &VecDeque<f64> {
        &self.times
    }

    /// Every series kept, in a stable order.
    pub fn keys(&self) -> impl Iterator<Item = &SeriesKey> {
        self.series.keys()
    }

    /// One series, `None` when it was never seen.
    pub fn series(&self, key: &SeriesKey) -> Option<&Series> {
        self.series.get(key)
    }

    /// The value of a series at `index`, `None` for a gap or a series never seen.
    pub fn at(&self, key: &SeriesKey, index: usize) -> Option<f32> {
        self.series(key)?.at(index)
    }

    /// The index of the sample taken nearest to `time`, `None` without samples.
    pub fn nearest(&self, time: f64) -> Option<usize> {
        let after = self.times.partition_point(|t| *t < time);
        let before = after.checked_sub(1);
        match (before, self.times.get(after)) {
            (None, None) => None,
            (Some(before), None) => Some(before),
            (None, Some(_)) => Some(after),
            (Some(before), Some(next)) => Some(if time - self.times[before] <= next - time {
                before
            } else {
                after
            }),
        }
    }

    /// The index of the sample that tells about `time`: the nearest one, `None` in a stretch
    /// without samples longer than `max_step` seconds. It is the same rule the gaps of a chart
    /// follow.
    pub fn read_at(&self, time: f64, max_step: f64) -> Option<usize> {
        let after = self.times.partition_point(|t| *t < time);
        let next = self.times.get(after).copied();
        let last = after
            .checked_sub(1)
            .and_then(|before| self.times.get(before))
            .copied();
        let read = match (last, next) {
            (_, Some(next)) if next == time => true,
            (Some(last), Some(next)) => next - last <= max_step,
            (Some(last), None) => time - last <= max_step,
            (None, Some(next)) => next - time <= max_step,
            (None, None) => false,
        };
        self.nearest(time).filter(|_| read)
    }

    /// The indexes of the samples taken from `since` to `until`, both included.
    pub fn between(&self, since: f64, until: f64) -> std::ops::Range<usize> {
        let start = self.times.partition_point(|time| *time < since);
        let end = self.times.partition_point(|time| *time <= until);
        start..end.max(start)
    }

    /// The highest value of a series over `indexes`.
    pub fn max_in(&self, key: &SeriesKey, indexes: std::ops::Range<usize>) -> Option<f32> {
        let series = self.series(key)?;
        indexes
            .filter_map(|index| series.at(index))
            .max_by(f32::total_cmp)
    }

    /// Adds one value per series read from `sample`, taken at `sample.elapsed_secs`.
    pub fn push(&mut self, sample: &Sample) {
        self.push_values(sample.elapsed_secs, values_of(sample));
    }

    /// Adds `values` taken at `time`; series left out get a gap.
    pub fn push_values(&mut self, time: f64, values: Vec<(SeriesKey, f32)>) {
        if self.times.len() == self.capacity {
            self.times.pop_front();
            for series in self.series.values_mut() {
                series.values.pop_front();
            }
        }
        let padding = self.times.len();
        self.times.push_back(time);
        for (key, value) in values {
            let series = self.series.entry(key).or_insert_with(|| Series {
                values: std::iter::repeat_n(f32::NAN, padding).collect(),
            });
            series.values.push_back(value);
        }
        let len = self.times.len();
        for series in self.series.values_mut() {
            if series.values.len() < len {
                series.values.push_back(f32::NAN);
            }
        }
        // A series missing for the whole window is dropped (an unplugged disk).
        self.series
            .retain(|_, series| series.values.iter().any(|v| v.is_finite()));
        self.generation += 1;
    }

    /// Forgets every sample.
    pub fn clear(&mut self) {
        self.times.clear();
        self.series.clear();
        self.generation += 1;
    }
}

/// The values of one sample, one per series.
pub fn values_of(sample: &Sample) -> Vec<(SeriesKey, f32)> {
    let mut values = vec![
        (SeriesKey::CpuUsage, sample.cpu.usage),
        (SeriesKey::MemoryUsed, sample.memory.used as f32),
        (SeriesKey::MemoryCached, sample.memory.cached() as f32),
        (SeriesKey::SwapUsed, sample.memory.swap_used as f32),
    ];
    if let Some(disk) = &sample.disk_io {
        values.push((SeriesKey::DiskRead, disk.read_per_sec as f32));
        values.push((SeriesKey::DiskWrite, disk.write_per_sec as f32));
        for device in &disk.devices {
            let name = &device.name;
            values.push((
                SeriesKey::DeviceRead(name.clone()),
                device.read_per_sec as f32,
            ));
            values.push((
                SeriesKey::DeviceWrite(name.clone()),
                device.write_per_sec as f32,
            ));
            if let Some(busy) = device.busy {
                values.push((SeriesKey::DeviceBusy(name.clone()), busy));
            }
        }
    }
    if let Some(network) = &sample.network {
        values.push((SeriesKey::NetReceived, network.received_per_sec as f32));
        values.push((SeriesKey::NetSent, network.sent_per_sec as f32));
        for interface in network.interfaces.iter().filter(|i| i.is_active()) {
            let name = &interface.name;
            values.push((
                SeriesKey::InterfaceReceived(name.clone()),
                interface.received_per_sec as f32,
            ));
            values.push((
                SeriesKey::InterfaceSent(name.clone()),
                interface.sent_per_sec as f32,
            ));
        }
    }
    let mut optional = |key, value: Option<f32>| {
        if let Some(value) = value {
            values.push((key, value));
        }
    };
    if let Some(pressure) = &sample.pressure {
        let last = |stall: &Stall| Some(stall.some[0]);
        let full = |stall: &Stall| stall.full.map(|full| full[0]);
        optional(SeriesKey::CpuPressure, last(&pressure.cpu));
        optional(SeriesKey::MemoryPressure, last(&pressure.memory));
        optional(SeriesKey::MemoryFullPressure, full(&pressure.memory));
        optional(SeriesKey::DiskPressure, last(&pressure.disk));
        optional(SeriesKey::DiskFullPressure, full(&pressure.disk));
    }
    optional(SeriesKey::CpuUser, sample.cpu.user);
    optional(SeriesKey::CpuSystem, sample.cpu.system);
    optional(SeriesKey::CpuTemperature, sample.cpu_temperature());
    optional(
        SeriesKey::CpuFrequency,
        sample.cpu.average_frequency_mhz().map(|mhz| mhz as f32),
    );
    optional(SeriesKey::CpuPower, sample.cpu.power);
    for (index, gpu) in sample.gpus.iter().enumerate() {
        optional(SeriesKey::GpuUsage(index), gpu.usage);
        optional(
            SeriesKey::GpuMemory(index),
            gpu.memory_used.map(|b| b as f32),
        );
        optional(SeriesKey::GpuTemperature(index), gpu.temperature);
        optional(SeriesKey::GpuPower(index), gpu.power);
    }
    for engine in sample.gpus.iter().flat_map(|gpu| &gpu.engines) {
        values.push((SeriesKey::GpuEngine(engine.name.clone()), engine.usage));
    }
    for (index, core) in sample.cpu.cores.iter().enumerate() {
        values.push((SeriesKey::Core(index), core.usage));
    }
    for (index, threads) in sample.cpu.physical_cores().iter().enumerate() {
        let first = threads
            .first()
            .and_then(|first| sample.cpu.cores.get(*first));
        if let Some(celsius) = first.and_then(|core| core.temperature) {
            values.push((SeriesKey::CoreTemperature(index), celsius));
        }
    }
    for sensor in &sample.sensors {
        values.push((SeriesKey::Sensor(sensor.label.clone()), sensor.celsius));
    }
    for fan in &sample.fans {
        values.push((SeriesKey::Fan(fan.label.clone()), fan.rpm as f32));
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::{Sensor, SensorKind};
    use pretty_assertions::assert_eq;

    fn sample(at: f64, cpu: f32) -> Sample {
        let mut sample = Sample {
            elapsed_secs: at,
            ..Sample::default()
        };
        sample.cpu.usage = cpu;
        sample
    }

    #[test]
    fn keeps_at_most_its_capacity() {
        let mut history = History::new(3);
        for i in 0..5 {
            history.push(&sample(i as f64, i as f32 / 10.0));
        }
        assert_eq!(history.len(), 3);
        assert_eq!(history.times().front(), Some(&2.0));
        assert_eq!(
            history
                .series(&SeriesKey::CpuUsage)
                .map(|s| s.values().len()),
            Some(3)
        );
        assert_eq!(history.at(&SeriesKey::CpuUsage, 2), Some(0.4));
    }

    #[test]
    fn a_late_series_is_padded_and_a_missing_value_is_a_gap() {
        let mut history = History::new(10);
        history.push(&sample(0.0, 0.1));
        let mut with_sensor = sample(1.0, 0.2);
        with_sensor.sensors.push(Sensor {
            label: "disk".to_string(),
            kind: Some(SensorKind::Storage),
            celsius: 40.0,
            critical: None,
        });
        history.push(&with_sensor);
        history.push(&sample(2.0, 0.3));
        let key = SeriesKey::Sensor("disk".to_string());
        assert_eq!(history.at(&key, 0), None);
        assert_eq!(history.at(&key, 1), Some(40.0));
        assert_eq!(history.at(&key, 2), None);
        assert_eq!(history.max_in(&key, 0..3), Some(40.0));
    }

    #[test]
    fn samples_are_found_by_their_time() {
        let mut history = History::new(1000);
        assert_eq!(history.nearest(3.0), None);
        for i in 0..200 {
            history.push(&sample(i as f64, 0.5));
        }
        assert_eq!(history.nearest(-5.0), Some(0));
        assert_eq!(history.nearest(7.4), Some(7));
        assert_eq!(history.nearest(7.6), Some(8));
        assert_eq!(history.nearest(1e6), Some(199));
        assert_eq!(history.between(139.0, 199.0), 139..200);
        assert_eq!(history.between(500.0, 600.0), 200..200);
    }

    #[test]
    fn a_stretch_without_samples_has_no_reading() {
        let mut history = History::new(1000);
        assert_eq!(history.read_at(3.0, 15.0), None);
        for time in [100.0, 101.0, 102.0, 300.0, 301.0] {
            history.push(&sample(time, 0.5));
        }
        // Between two samples, on one, and close to the ends.
        assert_eq!(history.read_at(100.6, 15.0), Some(1));
        assert_eq!(history.read_at(102.0, 15.0), Some(2));
        assert_eq!(history.read_at(300.0, 15.0), Some(3));
        assert_eq!(history.read_at(303.0, 15.0), Some(4));
        assert_eq!(history.read_at(90.0, 15.0), Some(0));
        // While it was closed, also right after the last sample of a run.
        assert_eq!(history.read_at(103.0, 15.0), None);
        assert_eq!(history.read_at(299.0, 15.0), None);
        assert_eq!(history.read_at(50.0, 15.0), None);
        assert_eq!(history.read_at(400.0, 15.0), None);
    }
}
