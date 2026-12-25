//! Who was using the machine: the most active processes of each resource at every moment, kept
//! next to the history so a peak of an hour ago still has names. [`Busiest`] keeps the five first
//! of each resource per reading; processes with the same name count as one.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::sync::Arc;

use crate::process::ProcessInfo;

/// How many are kept per resource.
pub const TOP: usize = 5;

/// The resources a process can be the most active of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resource {
    /// The processor, in percent of the whole machine.
    Cpu,
    /// Memory, in bytes.
    Memory,
    /// The graphics card, 0 to 1.
    Gpu,
    /// Disk reads and writes, bytes per second.
    Disk,
}

impl Resource {
    /// Every resource.
    pub const ALL: [Resource; 4] = [
        Resource::Cpu,
        Resource::Memory,
        Resource::Gpu,
        Resource::Disk,
    ];

    fn code(self) -> &'static str {
        match self {
            Resource::Cpu => "cpu",
            Resource::Memory => "memory",
            Resource::Gpu => "gpu",
            Resource::Disk => "disk",
        }
    }

    fn value(self, process: &ProcessInfo, threads: f32) -> f32 {
        match self {
            Resource::Cpu => process.cpu_percent / threads,
            Resource::Memory => process.memory as f32,
            Resource::Gpu => process.gpu.unwrap_or(0.0),
            Resource::Disk => process.disk_per_sec() as f32,
        }
    }
}

/// A name and its value.
pub type Named = (Arc<str>, f32);

/// Every process with the same name, added up.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    /// The name of its processes.
    pub name: String,
    /// The one that uses the processor most.
    pub pid: u32,
    /// Its share of the whole processor, in percent.
    pub cpu: f32,
    /// Its memory in bytes.
    pub memory: u64,
}

/// The programs running on a machine with `threads` logical processors: the ones that use most
/// memory first, or the processor.
pub fn programs(processes: &[ProcessInfo], threads: usize, by_memory: bool) -> Vec<Program> {
    let threads = threads.max(1) as f32;
    let mut found: HashMap<&str, (Program, f32)> = HashMap::new();
    for process in processes {
        let cpu = process.cpu_percent / threads;
        let (program, highest) = found.entry(&process.name).or_insert_with(|| {
            let program = Program {
                name: process.name.clone(),
                pid: process.pid,
                cpu: 0.0,
                memory: 0,
            };
            (program, cpu)
        });
        program.cpu += cpu;
        program.memory += process.memory;
        if cpu > *highest {
            *highest = cpu;
            program.pid = process.pid;
        }
    }
    let mut programs: Vec<Program> = found.into_values().map(|(program, _)| program).collect();
    programs.sort_by(|a, b| {
        let cpu = b.cpu.total_cmp(&a.cpu);
        let memory = b.memory.cmp(&a.memory);
        let order = if by_memory {
            memory.then(cpu)
        } else {
            cpu.then(memory)
        };
        order.then_with(|| a.name.cmp(&b.name))
    });
    programs
}

/// The most active processes of each reading.
#[derive(Debug, Clone, Default)]
pub struct Busiest {
    capacity: usize,
    names: HashSet<Arc<str>>,
    times: VecDeque<f64>,
    tops: VecDeque<[Vec<Named>; 4]>,
}

impl Busiest {
    /// An empty list of at most `capacity` readings.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            ..Self::default()
        }
    }

    /// The times of the readings, oldest first.
    pub fn times(&self) -> &VecDeque<f64> {
        &self.times
    }

    /// Adds the processes read at `time` on a machine with `threads` logical processors.
    pub fn push(&mut self, time: f64, processes: &[ProcessInfo], threads: usize) {
        let threads = threads.max(1) as f32;
        let tops = Resource::ALL.map(|resource| {
            let mut sums: HashMap<&str, f32> = HashMap::new();
            for process in processes {
                let value = resource.value(process, threads);
                if value > 0.0 {
                    *sums.entry(&process.name).or_default() += value;
                }
            }
            first(sums.into_iter().collect())
                .into_iter()
                .map(|(name, value)| (self.name(name), value))
                .collect()
        });
        self.push_tops(time, tops);
    }

    /// Adds a reading already summed up.
    pub fn push_tops(&mut self, time: f64, tops: [Vec<Named>; 4]) {
        self.times.push_back(time);
        self.tops.push_back(tops);
        while self.times.len() > self.capacity {
            self.times.pop_front();
            self.tops.pop_front();
        }
    }

    /// One copy of each name, shared by every reading.
    fn name(&mut self, name: &str) -> Arc<str> {
        if let Some(shared) = self.names.get(name) {
            return shared.clone();
        }
        let shared: Arc<str> = name.into();
        self.names.insert(shared.clone());
        shared
    }

    /// The most active processes from `since` to `until`, by their average over the readings of
    /// that time. For a single moment, the reading nearest to it, when there is one within
    /// `reach` seconds.
    pub fn between(&self, resource: Resource, since: f64, until: f64, reach: f64) -> Vec<Named> {
        let mut indexes = self.indexes(since, until);
        if indexes.is_empty() {
            let after = indexes.start;
            let near = [after.checked_sub(1), Some(after)]
                .into_iter()
                .flatten()
                .filter_map(|index| Some((index, (self.times.get(index)? - since).abs())))
                .filter(|(_, away)| *away <= reach)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((index, _)) = near else {
                return Vec::new();
            };
            indexes = index..index + 1;
        }
        self.average(resource, indexes)
    }

    fn indexes(&self, since: f64, until: f64) -> Range<usize> {
        let start = self.times.partition_point(|time| *time < since);
        let end = self.times.partition_point(|time| *time <= until);
        start..end.max(start)
    }

    fn average(&self, resource: Resource, indexes: Range<usize>) -> Vec<Named> {
        let count = indexes.len().max(1) as f32;
        let mut sums: HashMap<Arc<str>, f32> = HashMap::new();
        for (name, value) in self
            .tops
            .range(indexes)
            .flat_map(|tops| &tops[resource as usize])
        {
            *sums.entry(name.clone()).or_default() += value / count;
        }
        first(sums.into_iter().collect())
    }

    /// The averages from `since` to `until`, to keep them as one reading of a longer history.
    /// `None` when nothing was read then.
    pub fn summary(&self, since: f64, until: f64) -> Option<[Vec<Named>; 4]> {
        let indexes = self.indexes(since, until);
        (!indexes.is_empty())
            .then(|| Resource::ALL.map(|resource| self.average(resource, indexes.clone())))
    }

    /// The readings as text: one line per process, with the time, the resource, the value and the
    /// name, separated by tabs.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (time, tops) in self.times.iter().zip(&self.tops) {
            for resource in Resource::ALL {
                for (name, value) in &tops[resource as usize] {
                    let name = name.replace(['\t', '\n', '\r'], " ");
                    let code = resource.code();
                    out.push_str(&format!("{time:.0}\t{code}\t{value}\t{name}\n"));
                }
            }
        }
        out
    }

    /// Reads what [`Busiest::to_text`] wrote, from `since` on. Broken lines are skipped.
    pub fn from_text(text: &str, capacity: usize, since: f64) -> Self {
        let mut read = Self::new(capacity);
        let mut current: Option<(f64, [Vec<Named>; 4])> = None;
        for line in text.lines() {
            let mut fields = line.splitn(4, '\t');
            let Some((time, resource, value, name)) = (|| {
                let time: f64 = fields.next()?.parse().ok()?;
                let code = fields.next()?;
                let resource = Resource::ALL.into_iter().find(|r| r.code() == code)?;
                Some((time, resource, fields.next()?.parse().ok()?, fields.next()?))
            })() else {
                continue;
            };
            if time < since || read.times.back().is_some_and(|last| time <= *last) {
                continue;
            }
            if current.as_ref().is_some_and(|(at, _)| *at != time)
                && let Some((at, tops)) = current.take()
            {
                read.push_tops(at, tops);
            }
            let name = read.name(name);
            let (_, tops) = current.get_or_insert_with(|| (time, Default::default()));
            tops[resource as usize].push((name, value));
        }
        if let Some((at, tops)) = current {
            read.push_tops(at, tops);
        }
        read
    }
}

/// The first ones by value; by name when they tie, so the order does not dance.
fn first<N: Ord>(mut named: Vec<(N, f32)>) -> Vec<(N, f32)> {
    named.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    named.truncate(TOP);
    named
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn process(name: &str, cpu: f32, memory: u64) -> ProcessInfo {
        ProcessInfo {
            name: name.to_string(),
            cpu_percent: cpu,
            memory,
            ..ProcessInfo::default()
        }
    }

    fn names(named: &[Named]) -> Vec<(&str, f32)> {
        named
            .iter()
            .map(|(name, value)| (name.as_ref(), *value))
            .collect()
    }

    #[test]
    fn processes_add_up_by_name() {
        let process = |name: &str, pid, cpu_percent, memory| ProcessInfo {
            name: name.into(),
            pid,
            cpu_percent,
            memory,
            ..ProcessInfo::default()
        };
        let read = [
            process("web", 1, 10.0, 5),
            process("idle", 2, 0.0, 50),
            process("web", 3, 30.0, 5),
            process("build", 4, 20.0, 1),
        ];
        let found: Vec<_> = programs(&read, 4, false)
            .into_iter()
            .map(|p| (p.name, p.pid, p.cpu, p.memory))
            .collect();
        let expected = [
            ("web".to_string(), 3, 10.0, 10),
            ("build".to_string(), 4, 5.0, 1),
            ("idle".to_string(), 2, 0.0, 50),
        ];
        assert_eq!(found, expected);

        let by_memory: Vec<_> = programs(&read, 4, true)
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(by_memory, ["idle", "web", "build"]);
    }

    #[test]
    fn processes_with_the_same_name_count_as_one() {
        let mut busiest = Busiest::new(10);
        let list = [
            process("web", 40.0, 10),
            process("web", 40.0, 10),
            process("editor", 60.0, 5),
            process("idle", 0.0, 1),
        ];
        busiest.push(1.0, &list, 4);
        let cpu = busiest.between(Resource::Cpu, 1.0, 1.0, 0.0);
        assert_eq!(names(&cpu), [("web", 20.0), ("editor", 15.0)]);
        let memory = busiest.between(Resource::Memory, 1.0, 1.0, 0.0);
        assert_eq!(names(&memory)[0], ("web", 20.0));
    }

    #[test]
    fn a_stretch_is_averaged_and_a_moment_takes_the_nearest_reading() {
        let mut busiest = Busiest::new(10);
        busiest.push(10.0, &[process("a", 100.0, 1)], 1);
        busiest.push(12.0, &[process("b", 50.0, 1)], 1);
        let all = busiest.between(Resource::Cpu, 0.0, 20.0, 0.0);
        assert_eq!(names(&all), [("a", 50.0), ("b", 25.0)]);
        let near = busiest.between(Resource::Cpu, 11.5, 11.5, 2.0);
        assert_eq!(names(&near), [("b", 50.0)]);
        assert_eq!(busiest.between(Resource::Cpu, 90.0, 90.0, 2.0), []);
    }

    #[test]
    fn the_text_round_trips() {
        let mut busiest = Busiest::new(10);
        busiest.push(60.0, &[process("a b", 50.0, 7)], 1);
        busiest.push(120.0, &[process("c", 25.0, 9), process("a b", 5.0, 7)], 1);
        let text = busiest.to_text();
        let read = Busiest::from_text(&text, 10, 0.0);
        assert_eq!(read.times(), busiest.times());
        assert_eq!(read.to_text(), text);
        assert_eq!(Busiest::from_text(&text, 10, 100.0).times().len(), 1);
        assert_eq!(Busiest::from_text("nope\n1\t2\n", 10, 0.0).times().len(), 0);
    }

    #[test]
    fn only_the_newest_readings_are_kept() {
        let mut busiest = Busiest::new(2);
        for time in 0..5 {
            busiest.push(f64::from(time), &[process("a", 1.0, 1)], 1);
        }
        assert_eq!(busiest.times(), &[3.0, 4.0]);
    }
}
