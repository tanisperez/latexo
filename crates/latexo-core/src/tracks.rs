//! What each process did lately: its CPU, memory, disk, network and GPU over the last minute, for the
//! small charts of the Processes view, and its memory once per minute, to notice one that only grows.

use std::collections::{HashMap, VecDeque};

use crate::minutes::MINUTE;
use crate::process::ProcessInfo;

/// How long the small charts are, in seconds.
pub const SPAN: f64 = 60.0;
/// The minutes of memory looked at for a leak, and the fewest that say something.
const LEAK_MINUTES: usize = 15;
const LEAK_LEAST: usize = 10;
/// What the memory has to grow over them: this share of itself and this many bytes.
const LEAK_GROWTH: f64 = 1.25;
const LEAK_BYTES: u64 = 100 * 1024 * 1024;

/// One reading of a process.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// CPU, in percent of the whole machine.
    pub cpu: f32,
    /// Resident memory in bytes.
    pub memory: f32,
    /// Disk throughput, bytes per second.
    pub disk: f32,
    /// Share of the graphics card, 0 to 1. Zero too where the driver does not tell.
    pub gpu: f32,
    /// Network throughput, bytes per second. Zero too where the system does not tell.
    pub network: f32,
}

#[derive(Debug, Clone, Default)]
struct Track {
    started: u64,
    /// The newest readings, up to the last one of [`Tracks::times`].
    points: VecDeque<Point>,
    /// The memory at each minute.
    minutes: VecDeque<u64>,
}

/// The last minute of every process.
#[derive(Debug, Clone, Default)]
pub struct Tracks {
    times: VecDeque<f64>,
    last_minute: Option<f64>,
    tracks: HashMap<u32, Track>,
}

impl Tracks {
    /// The times of the readings, oldest first.
    pub fn times(&self) -> &VecDeque<f64> {
        &self.times
    }

    /// Adds the processes read at `time` on a machine with `threads` logical processors, and
    /// forgets the ones that ended.
    pub fn push(&mut self, time: f64, processes: &[ProcessInfo], threads: usize) {
        let threads = threads.max(1) as f32;
        self.times.push_back(time);
        // One reading before the span, so the line enters from the edge.
        while self
            .times
            .get(1)
            .is_some_and(|second| *second < time - SPAN)
        {
            self.times.pop_front();
        }
        let minute = self.last_minute.is_none_or(|last| time - last >= MINUTE);
        if minute {
            self.last_minute = Some(time);
        }
        let mut before = std::mem::take(&mut self.tracks);
        for process in processes {
            let mut track = before
                .remove(&process.pid)
                .filter(|track| track.started == process.started)
                .unwrap_or_else(|| Track {
                    started: process.started,
                    ..Track::default()
                });
            track.points.push_back(Point {
                cpu: process.cpu_percent / threads,
                memory: process.memory as f32,
                disk: process.disk_per_sec() as f32,
                gpu: process.gpu.unwrap_or(0.0),
                network: process.network.map_or(0.0, |rate| rate.total() as f32),
            });
            while track.points.len() > self.times.len() {
                track.points.pop_front();
            }
            if minute {
                track.minutes.push_back(process.memory);
                while track.minutes.len() > LEAK_MINUTES {
                    track.minutes.pop_front();
                }
            }
            self.tracks.insert(process.pid, track);
        }
    }

    /// The reading at `index` of [`Tracks::times`] of the processes in `pids`, added up. `None`
    /// before the first of them started.
    pub fn at(&self, pids: &[u32], index: usize) -> Option<Point> {
        let point = |pid: &u32| {
            let points = &self.tracks.get(pid)?.points;
            let missing = self.times.len() - points.len();
            points.get(index.checked_sub(missing)?).copied()
        };
        pids.iter().filter_map(point).reduce(|a, b| Point {
            cpu: a.cpu + b.cpu,
            memory: a.memory + b.memory,
            disk: a.disk + b.disk,
            gpu: a.gpu + b.gpu,
            network: a.network + b.network,
        })
    }

    /// The highest CPU of one process in the readings kept, in percent of the whole machine.
    pub fn highest_cpu(&self) -> f32 {
        self.tracks
            .values()
            .flat_map(|track| &track.points)
            .map(|point| point.cpu)
            .fold(0.0, f32::max)
    }

    /// Whether the memory of a process has only grown for minutes, and by a lot.
    pub fn grows(&self, pid: u32) -> bool {
        let Some(minutes) = self.tracks.get(&pid).map(|track| &track.minutes) else {
            return false;
        };
        let (Some(first), Some(last)) = (minutes.front(), minutes.back()) else {
            return false;
        };
        minutes.len() >= LEAK_LEAST
            && minutes
                .iter()
                .zip(minutes.iter().skip(1))
                .all(|(a, b)| a < b)
            && last.saturating_sub(*first) >= LEAK_BYTES
            && *last as f64 >= *first as f64 * LEAK_GROWTH
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn process(pid: u32, started: u64, cpu: f32, megabytes: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            started,
            cpu_percent: cpu,
            memory: megabytes * 1024 * 1024,
            ..ProcessInfo::default()
        }
    }

    #[test]
    fn readings_line_up_with_their_times() {
        let mut tracks = Tracks::default();
        tracks.push(0.0, &[process(1, 1, 40.0, 1)], 4);
        tracks.push(1.0, &[process(1, 1, 80.0, 1), process(2, 9, 4.0, 1)], 4);
        assert_eq!(tracks.at(&[1], 0).map(|p| p.cpu), Some(10.0));
        assert_eq!(tracks.at(&[2], 0), None);
        assert_eq!(tracks.at(&[1, 2], 1).map(|p| p.cpu), Some(21.0));
        // Another process with the same PID starts over.
        tracks.push(2.0, &[process(1, 7, 4.0, 1)], 4);
        assert_eq!(tracks.at(&[1], 1), None);
        assert_eq!(tracks.at(&[2], 1), None);
        for second in 3..200 {
            tracks.push(f64::from(second), &[process(1, 7, 4.0, 1)], 4);
        }
        assert_eq!(tracks.times().len(), 62);
    }

    #[test]
    fn only_a_memory_that_never_stops_growing_looks_like_a_leak() {
        let mut tracks = Tracks::default();
        for minute in 0..12u32 {
            let grown = 200 + u64::from(minute) * 20;
            let list = [
                process(1, 1, 0.0, grown),
                process(2, 1, 0.0, if minute == 6 { 200 } else { grown }),
                process(3, 1, 0.0, 4000 + u64::from(minute) * 20),
            ];
            tracks.push(f64::from(minute) * 60.0, &list, 1);
            assert!(minute >= 9 || !tracks.grows(1));
        }
        assert!(tracks.grows(1));
        assert!(!tracks.grows(2));
        // A lot of bytes, but little next to what it has.
        assert!(!tracks.grows(3));
        assert!(!tracks.grows(4));
    }
}
