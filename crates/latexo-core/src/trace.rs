//! From the history to what a chart draws: the visible stretch of time ([`Axis`]), the line of a
//! series over it ([`trace`]) and the stretches without data ([`gaps`]).
//!
//! Everything is placed by time, not by sample, so the reading interval can change and samples can
//! be missing without bending the chart. A line never has more points than buckets: the samples of
//! each bucket are averaged. The buckets are aligned on absolute time, so a moving chart slides
//! instead of shimmering.

use std::collections::VecDeque;
use std::ops::Range;

/// The stretch of time every lane shows, in the seconds of the history.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Axis {
    /// The left edge.
    pub start: f64,
    /// The right edge.
    pub end: f64,
}

impl Axis {
    /// The last `secs` seconds up to `end`.
    pub fn ending_at(end: f64, secs: f64) -> Self {
        Self {
            start: end - secs,
            end,
        }
    }

    /// Its length in seconds.
    pub fn secs(&self) -> f64 {
        self.end - self.start
    }

    /// Where `time` falls, 0 at the left edge and 1 at the right one.
    pub fn fraction(&self, time: f64) -> f32 {
        if self.secs() <= 0.0 {
            return 1.0;
        }
        ((time - self.start) / self.secs()) as f32
    }

    /// The time at `fraction` of the width.
    pub fn time_at(&self, fraction: f32) -> f64 {
        self.start + f64::from(fraction) * self.secs()
    }
}

/// A stretch of a line without gaps: positions on the axis and values, left to right.
pub type Run = Vec<(f32, f32)>;

/// The line of the values `value(index)` read at `times`, over `axis`, with at most about
/// `buckets` points. A missing value, or more than `max_step` seconds without one, ends a run. The
/// bucket before the axis is included, so the line reaches the left edge (the chart clips it).
pub fn trace(
    times: &VecDeque<f64>,
    value: impl Fn(usize) -> Option<f32>,
    axis: Axis,
    buckets: usize,
    max_step: f64,
) -> Vec<Run> {
    let width = axis.secs() / buckets.max(1) as f64;
    if width <= 0.0 {
        return Vec::new();
    }
    let first = times.partition_point(|time| *time < axis.start - width.max(max_step));
    let mut runs: Vec<Run> = Vec::new();
    let mut run: Run = Vec::new();
    let mut bucket = Bucket::default();
    let mut last: Option<f64> = None;
    for (index, &time) in times.iter().enumerate().skip(first) {
        if time > axis.end {
            break;
        }
        let broken = last.is_some_and(|last| time - last > max_step);
        let value = value(index).filter(|v| v.is_finite());
        if broken || value.is_none() {
            bucket.close(axis, &mut run);
            if !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
        }
        let Some(value) = value else {
            last = None;
            continue;
        };
        let slot = (time / width).floor() as i64;
        if bucket.slot != Some(slot) {
            bucket.close(axis, &mut run);
            bucket.slot = Some(slot);
        }
        bucket.add(time, value);
        last = Some(time);
    }
    bucket.close(axis, &mut run);
    if !run.is_empty() {
        runs.push(run);
    }
    runs
}

/// The indexes of the samples in each of `count` cells of the same length, the last one with the
/// end of `axis`. As the buckets of [`trace`], they are aligned on absolute time: a cell keeps its
/// samples while the chart moves.
pub fn cells(times: &VecDeque<f64>, axis: Axis, count: usize) -> Vec<Range<usize>> {
    let width = axis.secs() / count.max(1) as f64;
    if width <= 0.0 {
        return Vec::new();
    }
    let end = (axis.end / width).floor() + 1.0;
    let edge = |cell: usize| {
        let time = (end - (count - cell) as f64) * width;
        times.partition_point(|at| *at < time)
    };
    // What is after the axis is not shown while the charts are paused.
    let shown = times.partition_point(|at| *at <= axis.end);
    (0..count)
        .map(|cell| edge(cell).min(shown)..edge(cell + 1).min(shown))
        .collect()
}

/// The samples of one bucket, added up.
#[derive(Default)]
struct Bucket {
    slot: Option<i64>,
    time: f64,
    value: f64,
    count: u32,
}

impl Bucket {
    fn add(&mut self, time: f64, value: f32) {
        self.time += time;
        self.value += f64::from(value);
        self.count += 1;
    }

    /// Adds its average to `run`, if it has any sample, and empties it.
    fn close(&mut self, axis: Axis, run: &mut Run) {
        if self.count > 0 {
            let count = f64::from(self.count);
            run.push((
                axis.fraction(self.time / count),
                (self.value / count) as f32,
            ));
        }
        *self = Self::default();
    }
}

/// The stretches of `axis` with no sample for more than `max_step` seconds, as fractions of its
/// width. `present` tells whether the sample at an index has any data.
pub fn gaps(
    times: &VecDeque<f64>,
    present: impl Fn(usize) -> bool,
    axis: Axis,
    max_step: f64,
) -> Vec<(f32, f32)> {
    let mut found = Vec::new();
    let mut add = |from: f64, to: f64| {
        let (from, to) = (from.max(axis.start), to.min(axis.end));
        if to > from {
            found.push((axis.fraction(from), axis.fraction(to)));
        }
    };
    let mut last: Option<f64> = None;
    let first = times.partition_point(|time| *time < axis.start - max_step);
    let read = times.iter().enumerate().skip(first);
    for (_, &time) in read.filter(|(index, _)| present(*index)) {
        match last {
            Some(last) if time - last > max_step => add(last, time),
            None if time - axis.start > max_step => add(axis.start, time),
            _ => {}
        }
        last = Some(time);
    }
    match last {
        Some(last) if axis.end - last > max_step => add(last, axis.end),
        None => add(axis.start, axis.end),
        _ => {}
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn seconds(count: usize) -> VecDeque<f64> {
        (0..count).map(|second| second as f64).collect()
    }

    #[test]
    fn a_line_is_placed_by_time() {
        let times = seconds(11);
        let runs = trace(
            &times,
            |i| Some(i as f32),
            Axis::ending_at(10.0, 20.0),
            200,
            2.0,
        );
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].len(), 11);
        assert_eq!(runs[0][0], (0.5, 0.0));
        assert_eq!(runs[0][10], (1.0, 10.0));
    }

    #[test]
    fn cells_keep_their_samples_while_the_chart_moves() {
        let times = seconds(100);
        let at = |end: f64| cells(&times, Axis::ending_at(end, 20.0), 4);
        assert_eq!(at(39.0), vec![20..25, 25..30, 30..35, 35..40]);
        assert_eq!(at(40.0), vec![25..30, 30..35, 35..40, 40..41]);
        assert_eq!(at(42.0), vec![25..30, 30..35, 35..40, 40..43]);
        assert_eq!(
            cells(&VecDeque::new(), Axis::ending_at(5.0, 20.0), 2),
            vec![0..0, 0..0]
        );
    }

    #[test]
    fn many_samples_are_averaged_into_the_buckets() {
        let times = seconds(1000);
        let runs = trace(
            &times,
            |_| Some(2.0),
            Axis::ending_at(999.0, 1000.0),
            50,
            2.0,
        );
        assert_eq!(runs.len(), 1);
        assert!(runs[0].len() <= 52, "{}", runs[0].len());
        assert!(runs[0].iter().all(|(_, value)| *value == 2.0));
    }

    #[test]
    fn missing_values_and_long_silences_end_a_run() {
        let mut times = seconds(5);
        times.extend([60.0, 61.0]);
        let axis = Axis::ending_at(61.0, 61.0);
        let runs = trace(&times, |i| (i != 2).then_some(1.0), axis, 1000, 5.0);
        assert_eq!(runs.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2]);
    }

    #[test]
    fn gaps_cover_the_time_without_samples() {
        let times: VecDeque<f64> = [50.0, 51.0, 80.0, 81.0].into();
        let axis = Axis::ending_at(100.0, 100.0);
        assert_eq!(
            gaps(&times, |_| true, axis, 5.0),
            [(0.0, 0.5), (0.51, 0.8), (0.81, 1.0)]
        );
        assert_eq!(gaps(&seconds(101), |_| true, axis, 5.0), []);
        assert_eq!(gaps(&VecDeque::new(), |_| true, axis, 5.0), [(0.0, 1.0)]);
    }

    #[test]
    fn the_axis_goes_both_ways() {
        let axis = Axis::ending_at(100.0, 50.0);
        assert_eq!(axis.fraction(75.0), 0.5);
        assert_eq!(axis.time_at(0.5), 75.0);
    }
}
