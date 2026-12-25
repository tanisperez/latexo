//! The threads of the selected process: what each one takes of the processor, worked out between
//! two readings, and its last minute.

use std::collections::HashMap;

use crate::process::ProcessInfo;
use crate::tracks::Tracks;

/// What a thread was doing when it was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadState {
    /// It runs, or waits for its turn.
    Running,
    /// It waits for something to happen.
    Waiting,
    /// It waits for the disk.
    Disk,
    /// It was stopped.
    Paused,
}

/// A thread as it was read.
#[derive(Debug, Clone, PartialEq)]
pub struct ThreadReading {
    /// Its id.
    pub id: u32,
    /// Its name.
    pub name: String,
    /// What it was doing.
    pub state: ThreadState,
    /// The time of processor it has used, in seconds.
    pub cpu_secs: f64,
    /// When it started, in a unit that only tells two threads with the same id apart.
    pub started: u64,
}

/// A thread as it is shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Thread {
    /// Its id.
    pub id: u32,
    /// Its name.
    pub name: String,
    /// What it does.
    pub state: ThreadState,
    /// CPU in percent of the whole machine, `None` until its second reading.
    pub cpu: Option<f32>,
}

/// What each thread had used, by its id and when it started.
type Used = HashMap<(u32, u64), f64>;

/// The threads of one process or application.
#[derive(Debug, Clone, Default)]
pub struct Threads {
    /// The time of the last reading, and what each thread had used by then.
    last: Option<(f64, Used)>,
    list: Vec<Thread>,
    tracks: Tracks,
}

impl Threads {
    /// Adds the threads read at `time`, in seconds, on a machine with `processors` logical
    /// processors.
    pub fn push(&mut self, time: f64, readings: Vec<ThreadReading>, processors: usize) {
        let last = self.last.take();
        let used = |reading: &ThreadReading| {
            let (before, used) = last.as_ref()?;
            let elapsed = time - before;
            let used = used.get(&(reading.id, reading.started))?;
            // In percent of one processor, as the processes.
            (elapsed > 0.0).then(|| (100.0 * (reading.cpu_secs - used).max(0.0) / elapsed) as f32)
        };
        let shares: Vec<Option<f32>> = readings.iter().map(used).collect();
        let known: Vec<ProcessInfo> = readings
            .iter()
            .zip(&shares)
            .filter_map(|(reading, share)| {
                Some(ProcessInfo {
                    pid: reading.id,
                    started: reading.started,
                    cpu_percent: (*share)?,
                    ..ProcessInfo::default()
                })
            })
            .collect();
        if last.is_some() {
            self.tracks.push(time, &known, processors);
        }
        let spent = readings.iter().map(|r| ((r.id, r.started), r.cpu_secs));
        self.last = Some((time, spent.collect()));
        self.list = readings
            .into_iter()
            .zip(shares)
            .map(|(reading, share)| Thread {
                id: reading.id,
                name: reading.name,
                // One that has worked since the last reading works, wherever it was caught.
                state: match reading.state {
                    ThreadState::Waiting if share.is_some_and(|share| share >= WORKING) => {
                        ThreadState::Running
                    }
                    state => state,
                },
                cpu: share.map(|share| share / processors.max(1) as f32),
            })
            .collect();
        self.list.sort_by(|a, b| {
            let cpu = |thread: &Thread| thread.cpu.unwrap_or(0.0);
            cpu(b).total_cmp(&cpu(a)).then(a.id.cmp(&b.id))
        });
    }

    /// The threads, the busiest first.
    pub fn list(&self) -> &[Thread] {
        &self.list
    }

    /// The last minute of each thread, by its id.
    pub fn tracks(&self) -> &Tracks {
        &self.tracks
    }

    /// Whether what they take is known: it needs two readings.
    pub fn measured(&self) -> bool {
        !self.tracks.times().is_empty()
    }
}

/// From this share of one processor, in percent, a thread works.
const WORKING: f32 = 1.0;

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn reading(id: u32, started: u64, cpu_secs: f64) -> ThreadReading {
        ThreadReading {
            id,
            name: format!("t{id}"),
            state: ThreadState::Waiting,
            cpu_secs,
            started,
        }
    }

    #[test]
    fn the_share_of_a_thread_comes_from_two_readings() {
        let mut threads = Threads::default();
        threads.push(10.0, vec![reading(1, 5, 3.0), reading(2, 5, 1.0)], 4);
        assert!(threads.list().iter().all(|thread| thread.cpu.is_none()));
        assert!(!threads.measured());
        // Two seconds later, one worked half of them. The other id is another thread now.
        threads.push(12.0, vec![reading(2, 9, 0.5), reading(1, 5, 4.0)], 4);
        let list: Vec<_> = threads
            .list()
            .iter()
            .map(|thread| (thread.id, thread.cpu, thread.state))
            .collect();
        assert_eq!(
            list,
            [
                (1, Some(12.5), ThreadState::Running),
                (2, None, ThreadState::Waiting)
            ]
        );
        assert_eq!(threads.tracks().at(&[1], 0).map(|p| p.cpu), Some(12.5));
        assert_eq!(threads.tracks().at(&[2], 0), None);
    }
}
