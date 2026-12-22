//! What can be done to a process: ending it, pausing it, changing its priority and reading what
//! the list leaves out (its command and its folder).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, Signal, System, UpdateKind};

/// The same command without a console flashing for a moment.
#[cfg(windows)]
pub fn silent(command: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW)
}

/// Whether this platform can pause a process. Windows has no public way to.
pub const CAN_PAUSE: bool = cfg!(target_os = "linux");

/// Whether this platform tells which programs do not answer. On Linux only the compositor knows,
/// and it keeps it to itself.
pub const KNOWS_FROZEN: bool = cfg!(windows);

/// Why something could not be done to a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlError {
    /// It is gone already.
    NotFound,
    /// The OS refused (another user's process, a protected one, a priority only root can give).
    Denied,
}

/// How much of the processor a process gets when others want it too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    /// Before the others.
    High,
    /// As the others.
    Normal,
    /// After the others.
    Low,
}

impl Priority {
    /// Every priority, highest first.
    pub const ALL: [Priority; 3] = [Priority::High, Priority::Normal, Priority::Low];
}

/// What the process list leaves out, because only the selected process shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Details {
    /// The command line, `None` when it cannot be read.
    pub command: Option<String>,
    /// The executable file.
    pub executable: Option<PathBuf>,
    /// The priority, `None` when it cannot be read.
    pub priority: Option<Priority>,
}

/// Only the processes in `pids`, with what `kind` asks for.
fn only(pids: &[u32], kind: ProcessRefreshKind) -> Option<System> {
    let targets: Vec<Pid> = pids.iter().map(|pid| Pid::from_u32(*pid)).collect();
    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&targets), false, kind);
    Some(system)
}

/// Runs `act` on each process, in order, and returns the first error after trying them all.
fn each(
    pids: &[u32],
    act: impl Fn(&sysinfo::Process) -> Result<(), ControlError>,
) -> Result<(), ControlError> {
    let system = only(pids, ProcessRefreshKind::nothing()).ok_or(ControlError::NotFound)?;
    let mut result = Ok(());
    for pid in pids {
        let done = system
            .process(Pid::from_u32(*pid))
            .ok_or(ControlError::NotFound)
            .and_then(&act);
        result = result.and(done);
    }
    result
}

/// Sends a signal, `None` where the platform does not have it.
fn send(process: &sysinfo::Process, signal: Signal) -> Option<Result<(), ControlError>> {
    let sent = process.kill_with(signal)?;
    let pid = process.pid();
    log::info!(
        "{signal:?} to process {pid}: {}",
        if sent { "sent" } else { "refused" }
    );
    Some(if sent {
        Ok(())
    } else {
        Err(ControlError::Denied)
    })
}

/// Ends the processes in `pids`: a polite request first where the OS has one (`SIGTERM` on
/// Linux), the hard way on Windows. A paused one goes on first, or it would never hear of it.
pub fn end(pids: &[u32]) -> Result<(), ControlError> {
    each(pids, |process| match send(process, Signal::Term) {
        Some(result) => {
            if result.is_ok() {
                process.kill_with(Signal::Continue);
            }
            result
        }
        None if process.kill() => Ok(()),
        None => Err(ControlError::Denied),
    })
}

/// Pauses the processes in `pids`, or lets them go on.
pub fn pause(pids: &[u32], paused: bool) -> Result<(), ControlError> {
    let signal = if paused {
        Signal::Stop
    } else {
        Signal::Continue
    };
    each(pids, |process| {
        send(process, signal).unwrap_or(Err(ControlError::Denied))
    })
}

/// Reads what the list leaves out of a process, `None` when it is gone.
pub fn details(pid: u32) -> Option<Details> {
    let kind = ProcessRefreshKind::nothing()
        .with_cmd(UpdateKind::Always)
        .with_exe(UpdateKind::Always);
    let system = only(&[pid], kind)?;
    let process = system.process(Pid::from_u32(pid))?;
    let words: Vec<_> = process
        .cmd()
        .iter()
        .map(|word| word.to_string_lossy())
        .collect();
    let command = words.join(" ").trim().to_string();
    Some(Details {
        command: (!command.is_empty()).then_some(command),
        executable: process.exe().map(Path::to_path_buf),
        priority: priority(pid),
    })
}

/// The programs whose window does not answer, asked to the `tasklist` every Windows has. It takes
/// a moment: never call it on the interface's thread.
#[cfg(windows)]
pub fn frozen() -> Vec<u32> {
    let output = silent(&mut std::process::Command::new("tasklist"))
        .args(["/FI", "STATUS eq NOT RESPONDING", "/FO", "CSV", "/NH"])
        .output();
    match output {
        Ok(output) => listed(&String::from_utf8_lossy(&output.stdout)),
        Err(error) => {
            log::debug!("could not ask which programs do not answer: {error}");
            Vec::new()
        }
    }
}

/// Nobody can tell here, see [`KNOWS_FROZEN`].
#[cfg(not(windows))]
pub fn frozen() -> Vec<u32> {
    Vec::new()
}

/// The PIDs of a `tasklist` in CSV: the second column. Its "no tasks" message has none.
#[cfg(any(windows, test))]
fn listed(csv: &str) -> Vec<u32> {
    csv.lines()
        .filter_map(|line| line.split("\",\"").nth(1)?.parse().ok())
        .collect()
}

#[cfg(target_os = "linux")]
fn priority(pid: u32) -> Option<Priority> {
    let nice = rustix::process::getpriority_process(Some(linux_pid(pid)?)).ok()?;
    Some(match nice {
        ..0 => Priority::High,
        0 => Priority::Normal,
        1.. => Priority::Low,
    })
}

#[cfg(target_os = "linux")]
fn linux_pid(pid: u32) -> Option<rustix::process::Pid> {
    rustix::process::Pid::from_raw(i32::try_from(pid).ok()?)
}

/// Changes the priority of the processes in `pids`. On Linux only root can raise it, not even
/// back to what it was.
#[cfg(target_os = "linux")]
pub fn set_priority(pids: &[u32], priority: Priority) -> Result<(), ControlError> {
    let nice = match priority {
        Priority::High => -5,
        Priority::Normal => 0,
        Priority::Low => 10,
    };
    let mut result = Ok(());
    for pid in pids {
        let done = linux_pid(*pid)
            .ok_or(ControlError::NotFound)
            .and_then(|target| {
                rustix::process::setpriority_process(Some(target), nice).map_err(
                    |error| match error {
                        rustix::io::Errno::SRCH => ControlError::NotFound,
                        _ => ControlError::Denied,
                    },
                )
            });
        log::info!("priority of process {pid} to {priority:?}: {done:?}");
        result = result.and(done);
    }
    result
}

/// Windows tells the priority through a handle, which needs `unsafe`: it is left out.
#[cfg(not(target_os = "linux"))]
fn priority(_pid: u32) -> Option<Priority> {
    None
}

/// Changes the priority of the processes in `pids`, with the PowerShell every Windows has.
#[cfg(windows)]
pub fn set_priority(pids: &[u32], priority: Priority) -> Result<(), ControlError> {
    let class = match priority {
        Priority::High => "High",
        Priority::Normal => "Normal",
        Priority::Low => "BelowNormal",
    };
    let list: Vec<String> = pids.iter().map(u32::to_string).collect();
    let script = format!(
        "$ErrorActionPreference = 'Stop'; Get-Process -Id {} | ForEach-Object {{ $_.PriorityClass = '{class}' }}",
        list.join(",")
    );
    let done = silent(&mut std::process::Command::new("powershell"))
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status()
        .is_ok_and(|status| status.success());
    log::info!("priority of processes {list:?} to {class}: {done}");
    if done {
        Ok(())
    } else {
        Err(ControlError::Denied)
    }
}

/// No other platform is supported.
#[cfg(not(any(target_os = "linux", windows)))]
pub fn set_priority(_pids: &[u32], _priority: Priority) -> Result<(), ControlError> {
    Err(ControlError::Denied)
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::process::{Child, Command};
    use std::time::Duration;

    fn sleeper() -> Child {
        Command::new("sleep").arg("30").spawn().unwrap()
    }

    fn stopped(pid: u32) -> bool {
        // The state follows the name, which ends in a parenthesis.
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        stat.rsplit(") ").next().unwrap().starts_with('T')
    }

    #[test]
    fn the_programs_that_do_not_answer_are_listed_by_pid() {
        let csv = "\"gimp.exe\",\"3620\",\"Console\",\"1\",\"655,360 K\"\r\n\"a, b.exe\",\"12\",\"Console\",\"1\",\"8 K\"\r\n";
        assert_eq!(listed(csv), [3620, 12]);
        assert!(
            listed("INFO: No tasks are running which match the specified criteria.").is_empty()
        );
    }

    #[test]
    fn a_process_is_described_paused_and_ended() {
        let mut child = sleeper();
        let pid = child.id();
        // Until the child runs `sleep`, it is still a copy of the test.
        for _ in 0..100 {
            if details(pid).unwrap().command.as_deref() == Some("sleep 30") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let read = details(pid).unwrap();
        assert_eq!(read.command.as_deref(), Some("sleep 30"));
        assert!(read.executable.is_some());

        pause(&[pid], true).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        assert!(stopped(pid));
        // A paused process ends too.
        end(&[pid]).unwrap();
        assert!(!child.wait().unwrap().success());
        assert_eq!(end(&[pid]), Err(ControlError::NotFound));
    }

    #[test]
    fn the_priority_goes_down() {
        let mut child = sleeper();
        set_priority(&[child.id()], Priority::Low).unwrap();
        assert_eq!(details(child.id()).unwrap().priority, Some(Priority::Low));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(details(child.id()), None);
    }
}
