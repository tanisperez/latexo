//! What a lane says about a moment: now, the time under the pointer or a stretch of time. Values
//! come from the history, so the three read the same way.

use std::ops::Range;

use latexo_core::{History, SeriesKey};

use super::lane::Lane;

/// The moment the headers of the lanes describe, as indexes of the history they come from.
#[derive(Debug, Clone, PartialEq)]
pub enum Moment {
    /// One sample.
    At(usize),
    /// A stretch of samples: the average.
    Span(Range<usize>),
    /// A moment Latexo was closed: nothing has a value.
    Missing,
}

/// The readings of one moment.
#[derive(Debug, Clone)]
pub struct Readings<'a> {
    history: &'a History,
    moment: Moment,
}

impl<'a> Readings<'a> {
    /// The readings of `moment` in `history`.
    pub fn new(history: &'a History, moment: Moment) -> Self {
        Self { history, moment }
    }

    /// Whether nothing was read at the moment.
    pub fn is_missing(&self) -> bool {
        self.moment == Moment::Missing
    }

    /// The value of a series: the sample's, or its average over the stretch.
    pub fn get(&self, key: &SeriesKey) -> Option<f32> {
        match &self.moment {
            Moment::At(index) => self.history.at(key, *index),
            Moment::Span(indexes) => {
                let series = self.history.series(key)?;
                let (mut sum, mut count) = (0.0f64, 0u32);
                for value in indexes.clone().filter_map(|index| series.at(index)) {
                    sum += f64::from(value);
                    count += 1;
                }
                (count > 0).then(|| (sum / f64::from(count)) as f32)
            }
            Moment::Missing => None,
        }
    }

    /// The highest value of a series over the `secs` before the sample, or over the stretch.
    pub fn recent_peak(&self, key: &SeriesKey, secs: f64) -> Option<f32> {
        let indexes = match &self.moment {
            Moment::At(index) => {
                let at = *self.history.times().get(*index)?;
                self.history.between(at - secs, at)
            }
            Moment::Span(indexes) => indexes.clone(),
            Moment::Missing => return None,
        };
        self.history.max_in(key, indexes)
    }

    /// The value a lane shows in big.
    pub fn value(&self, lane: Lane) -> Option<f32> {
        lane_value(self.history, lane, |key| self.get(key))
    }

    /// The highest value of a lane over the stretch, `None` for a single sample.
    pub fn highest(&self, lane: Lane) -> Option<f32> {
        let Moment::Span(indexes) = &self.moment else {
            return None;
        };
        highest(self.history, lane, indexes.clone())
    }
}

/// The two series of a lane, the second stacked on the first or mirrored under it.
pub fn lane_series(history: &History, lane: Lane) -> (SeriesKey, Option<SeriesKey>) {
    match lane {
        Lane::Cpu if history.series(&SeriesKey::CpuUser).is_some() => {
            (SeriesKey::CpuUser, Some(SeriesKey::CpuSystem))
        }
        Lane::Cpu => (SeriesKey::CpuUsage, None),
        Lane::Memory => (SeriesKey::MemoryUsed, Some(SeriesKey::MemoryCached)),
        Lane::Gpu => (SeriesKey::GpuUsage(main_gpu(history)), None),
        Lane::Disk => (SeriesKey::DiskRead, Some(SeriesKey::DiskWrite)),
        Lane::Network => (SeriesKey::NetReceived, Some(SeriesKey::NetSent)),
        Lane::Temperature => (temperature_key(history), None),
        Lane::Pressure => (SeriesKey::CpuPressure, None),
    }
}

/// The highest value of a lane over `indexes`.
pub fn highest(history: &History, lane: Lane, indexes: Range<usize>) -> Option<f32> {
    indexes
        .filter_map(|index| lane_value(history, lane, |key| history.at(key, index)))
        .max_by(f32::total_cmp)
}

/// The graphics card the lane shows: the first one whose usage can be read.
pub fn main_gpu(history: &History) -> usize {
    (0..8)
        .find(|index| history.series(&SeriesKey::GpuUsage(*index)).is_some())
        .unwrap_or(0)
}

/// The processor temperature, or the first sensor on a machine that does not report it.
fn temperature_key(history: &History) -> SeriesKey {
    if history.series(&SeriesKey::CpuTemperature).is_some() {
        return SeriesKey::CpuTemperature;
    }
    history
        .keys()
        .find(|key| matches!(key, SeriesKey::Sensor(_)))
        .cloned()
        .unwrap_or(SeriesKey::CpuTemperature)
}

fn lane_value(
    history: &History,
    lane: Lane,
    get: impl Fn(&SeriesKey) -> Option<f32>,
) -> Option<f32> {
    match lane {
        Lane::Cpu => get(&SeriesKey::CpuUsage),
        Lane::Memory => get(&SeriesKey::MemoryUsed),
        Lane::Gpu => get(&SeriesKey::GpuUsage(main_gpu(history))),
        Lane::Disk => Some(get(&SeriesKey::DiskRead)? + get(&SeriesKey::DiskWrite)?),
        Lane::Network => Some(get(&SeriesKey::NetReceived)? + get(&SeriesKey::NetSent)?),
        Lane::Temperature => get(&temperature_key(history)),
        // The worst of them.
        Lane::Pressure => [
            SeriesKey::CpuPressure,
            SeriesKey::MemoryPressure,
            SeriesKey::DiskPressure,
        ]
        .iter()
        .filter_map(get)
        .max_by(f32::total_cmp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn history() -> History {
        let mut history = History::new(10);
        for (index, usage) in [0.2, 0.4, 0.9].into_iter().enumerate() {
            history.push_values(
                index as f64,
                vec![
                    (SeriesKey::CpuUsage, usage),
                    (SeriesKey::DiskRead, 10.0),
                    (SeriesKey::DiskWrite, usage * 100.0),
                ],
            );
        }
        history
    }

    #[test]
    fn a_moment_is_one_sample_or_the_average_of_a_stretch() {
        let history = history();
        let at = Readings::new(&history, Moment::At(2));
        assert_eq!(at.value(Lane::Cpu), Some(0.9));
        assert_eq!(at.value(Lane::Disk), Some(100.0));
        assert_eq!(at.highest(Lane::Cpu), None);
        let span = Readings::new(&history, Moment::Span(0..3));
        assert_eq!(span.value(Lane::Cpu), Some(0.5));
        assert_eq!(span.highest(Lane::Disk), Some(100.0));
    }

    #[test]
    fn a_moment_latexo_was_closed_has_no_value() {
        let history = history();
        let closed = Readings::new(&history, Moment::Missing);
        assert!(closed.is_missing());
        for lane in Lane::ALL {
            assert_eq!(closed.value(lane), None);
            assert_eq!(closed.highest(lane), None);
        }
        assert_eq!(closed.recent_peak(&SeriesKey::CpuUsage, 60.0), None);
    }

    #[test]
    fn the_recent_peak_ends_at_the_moment_read() {
        let mut history = history();
        history.push_values(3.0, vec![(SeriesKey::CpuUsage, 0.1)]);
        let peak =
            |moment, secs| Readings::new(&history, moment).recent_peak(&SeriesKey::CpuUsage, secs);
        assert_eq!(peak(Moment::At(3), 1.0), Some(0.9));
        assert_eq!(peak(Moment::At(3), 0.5), Some(0.1));
        assert_eq!(peak(Moment::At(1), 60.0), Some(0.4));
        assert_eq!(peak(Moment::Span(0..2), 60.0), Some(0.4));
    }

    #[test]
    fn what_the_machine_does_not_report_has_no_value() {
        let history = history();
        let now = Readings::new(&history, Moment::At(2));
        assert_eq!(now.value(Lane::Gpu), None);
        assert_eq!(now.value(Lane::Temperature), None);
    }

    #[test]
    fn without_the_split_the_cpu_lane_draws_the_usage() {
        let mut history = history();
        assert_eq!(
            lane_series(&history, Lane::Cpu),
            (SeriesKey::CpuUsage, None)
        );
        history.push_values(3.0, vec![(SeriesKey::CpuUser, 0.1)]);
        assert_eq!(lane_series(&history, Lane::Cpu).0, SeriesKey::CpuUser);
    }
}
