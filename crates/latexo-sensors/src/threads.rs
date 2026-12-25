//! The threads of a process, from `/proc` on Linux. Windows only lists them, without a name,
//! through calls that need `unsafe` or a PowerShell every time, so there they are left out
//! ([`KNOWS_THREADS`]).

use std::path::Path;

use latexo_core::threads::{ThreadReading, ThreadState};

/// Whether this platform tells the threads of a process.
pub const KNOWS_THREADS: bool = cfg!(target_os = "linux");

/// The threads of the processes in `pids`. Never call it on the interface's thread.
pub fn read(pids: &[u32]) -> Vec<ThreadReading> {
    let ticks = ticks_per_second();
    pids.iter()
        .flat_map(|pid| read_in(&Path::new("/proc").join(pid.to_string()), ticks))
        .collect()
}

#[cfg(target_os = "linux")]
fn ticks_per_second() -> f64 {
    rustix::param::clock_ticks_per_second() as f64
}

#[cfg(not(target_os = "linux"))]
fn ticks_per_second() -> f64 {
    1.0
}

fn read_in(process: &Path, ticks: f64) -> Vec<ThreadReading> {
    let threads = std::fs::read_dir(process.join("task"));
    threads
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|thread| {
            thread_of(
                &std::fs::read_to_string(thread.path().join("stat")).ok()?,
                ticks,
            )
        })
        .collect()
}

/// The thread of a `stat`. Its name goes between parentheses and may have some of its own.
fn thread_of(stat: &str, ticks: f64) -> Option<ThreadReading> {
    let (id, rest) = stat.split_once(" (")?;
    let (name, rest) = rest.rsplit_once(") ")?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // Counted from the state, the third field of `proc_pid_stat(5)`.
    let number = |field: usize| fields.get(field - 3)?.parse::<u64>().ok();
    Some(ThreadReading {
        id: id.parse().ok()?,
        name: name.to_string(),
        state: match *fields.first()? {
            "R" => ThreadState::Running,
            "D" => ThreadState::Disk,
            "T" | "t" => ThreadState::Paused,
            _ => ThreadState::Waiting,
        },
        cpu_secs: (number(14)? + number(15)?) as f64 / ticks,
        started: number(22)?,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_stat_is_read_past_its_name() {
        let stat =
            "412 (tokio (rt) 1) R 1 412 412 0 -1 4194624 50 0 0 0 150 50 0 0 20 0 9 0 8812 1 2";
        let thread = thread_of(stat, 100.0).unwrap();
        assert_eq!(thread.id, 412);
        assert_eq!(thread.name, "tokio (rt) 1");
        assert_eq!(thread.state, ThreadState::Running);
        assert_eq!(thread.cpu_secs, 2.0);
        assert_eq!(thread.started, 8812);
        assert!(thread_of("412 (cut", 100.0).is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_thread_opened_here_is_listed() {
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let (ready, started) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("latexo-a-thread".into())
            .spawn(move || {
                ready.send(()).unwrap();
                let _ = wait.recv();
            })
            .unwrap();
        started.recv().unwrap();
        let read = read(&[std::process::id()]);
        assert!(read.iter().any(|thread| thread.name == "latexo-a-thread"));
        drop(done);
        thread.join().unwrap();
    }
}
