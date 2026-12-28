//! What each program receives and sends, without any permission: the kernel tells anyone what every
//! TCP connection carried, and the open files of the user's processes tell which one has it. The
//! processes of other users keep their files to themselves, so theirs are counted together. What
//! goes through UDP is counted by nobody.

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::path::Path;

use latexo_core::process::{ProcessInfo, app_of};
use latexo_core::traffic::{Counted, Counter, Owner, Traffic};

use crate::sockets::{self, Counters};

/// Reads what the programs use. It keeps the counters of the previous reading, and whose each
/// connection is, so the open files are only looked at when there is a new one.
#[derive(Debug, Default)]
pub struct Meter {
    counter: Counter,
    /// The process of each connection, by its cookie. `None` when it was looked for in vain.
    holders: HashMap<u64, Option<u32>>,
    /// The program of each one, once it is known. It stays when its process ends first.
    owners: HashMap<u64, Owner>,
    /// The user's processes that do not show their files.
    private: HashSet<u32>,
    refused: bool,
}

impl Meter {
    /// What every program used in the last `secs`. `None` when the kernel does not tell.
    pub fn read(&mut self, proc: &Path, processes: &[ProcessInfo], secs: f64) -> Option<Traffic> {
        if self.refused {
            return None;
        }
        let connections = match sockets::counters() {
            Ok(connections) => connections,
            Err(error) => {
                log::warn!("could not read what the connections carry: {error}");
                self.refused = true;
                return None;
            }
        };
        let user = rustix::process::getuid().as_raw();
        Some(self.count(connections, proc, processes, user, secs))
    }

    /// Whether the connections of a process can be told from the ones of nobody.
    pub fn knows(&self, process: &ProcessInfo) -> bool {
        process.own && !self.private.contains(&process.pid)
    }

    fn count(
        &mut self,
        mut connections: Vec<Counters>,
        proc: &Path,
        processes: &[ProcessInfo],
        user: u32,
        secs: f64,
    ) -> Traffic {
        // What stays inside of the machine is not in the interfaces either.
        connections.retain(|one| !stays(one.local, one.remote));
        let open: HashSet<u64> = connections.iter().map(|one| one.cookie).collect();
        self.holders.retain(|cookie, _| open.contains(cookie));
        self.owners.retain(|cookie, _| open.contains(cookie));
        let new = |one: &&Counters| {
            one.inode != 0 && one.user == user && !self.holders.contains_key(&one.cookie)
        };
        let wanted: HashMap<u64, u64> = connections
            .iter()
            .filter(new)
            .map(|one| (one.inode, one.cookie))
            .collect();
        if !wanted.is_empty() {
            self.look_for(proc, &wanted);
        }
        let nameless = connections
            .iter()
            .any(|one| !self.owners.contains_key(&one.cookie));
        if nameless {
            let by_pid: HashMap<u32, &ProcessInfo> = processes
                .iter()
                .map(|process| (process.pid, process))
                .collect();
            for one in &connections {
                let holder = self.holders.get(&one.cookie).copied().flatten();
                let program = holder
                    .and_then(|pid| by_pid.get(&pid))
                    .map(|process| match process.own {
                        true => Owner::Program(app_of(process, &by_pid).name.clone()),
                        false => Owner::System,
                    });
                let owner = program.or_else(|| (one.user != user).then_some(Owner::System));
                if let Some(owner) = owner {
                    self.owners.entry(one.cookie).or_insert(owner);
                }
            }
        }
        let counted = connections.into_iter().map(|one| Counted {
            id: one.cookie,
            local: one.local,
            remote: one.remote,
            pid: self.holders.get(&one.cookie).copied().flatten(),
            owner: self.owners.get(&one.cookie).cloned(),
            received: one.received,
            sent: one.sent,
        });
        let running: HashSet<u32> = processes.iter().map(|process| process.pid).collect();
        self.counter.keep(|pid| running.contains(&pid));
        self.counter.push(counted.collect(), secs)
    }

    /// Looks for the processes that have the sockets of `wanted` open, by inode.
    fn look_for(&mut self, proc: &Path, wanted: &HashMap<u64, u64>) {
        self.private.clear();
        for entry in std::fs::read_dir(proc).into_iter().flatten().flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
                continue;
            };
            let files = match std::fs::read_dir(entry.path().join("fd")) {
                Ok(files) => files,
                Err(error) => {
                    if error.kind() == ErrorKind::PermissionDenied {
                        self.private.insert(pid);
                    }
                    continue;
                }
            };
            for file in files.flatten() {
                let inode = std::fs::read_link(file.path()).ok().and_then(|target| {
                    let name = target.to_str()?.strip_prefix("socket:[")?;
                    name.strip_suffix(']')?.parse::<u64>().ok()
                });
                if let Some(cookie) = inode.and_then(|inode| wanted.get(&inode)) {
                    self.holders.insert(*cookie, Some(pid));
                }
            }
        }
        for cookie in wanted.values() {
            self.holders.entry(*cookie).or_insert(None);
        }
    }
}

/// Whether a connection never leaves the machine.
fn stays(local: SocketAddr, remote: SocketAddr) -> bool {
    remote.ip().is_loopback() || local.ip() == remote.ip()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use latexo_core::traffic::Rate;
    use pretty_assertions::assert_eq;

    fn counters(inode: u64, user: u32, remote: &str, received: u64) -> Counters {
        Counters {
            cookie: inode * 10,
            inode,
            user,
            local: "192.0.2.10:40000".parse().unwrap(),
            remote: remote.parse().unwrap(),
            received,
            sent: 0,
        }
    }

    fn process(pid: u32, parent: u32, name: &str) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent: Some(parent),
            name: name.into(),
            own: true,
            ..ProcessInfo::default()
        }
    }

    #[test]
    fn each_connection_goes_to_its_program() {
        let proc = tempfile::tempdir().unwrap();
        let files = proc.path().join("31/fd");
        std::fs::create_dir_all(&files).unwrap();
        std::os::unix::fs::symlink("socket:[501]", files.join("7")).unwrap();
        let list = [process(30, 1, "browser"), process(31, 30, "net helper")];
        let mut meter = Meter::default();
        let read = |received| {
            vec![
                counters(501, 1000, "198.51.100.24:443", received),
                counters(502, 0, "198.51.100.25:443", received),
                counters(503, 1000, "198.51.100.26:443", received),
                counters(504, 1000, "127.0.0.1:80", received),
                counters(505, 1000, "192.0.2.10:80", received),
            ]
        };
        meter.count(read(0), proc.path(), &list, 1000, 1.0);
        let traffic = meter.count(read(100), proc.path(), &list, 1000, 1.0);
        let rate = Rate {
            received: 100.0,
            sent: 0.0,
        };
        assert_eq!(traffic.processes, HashMap::from([(31, rate)]));
        let programs: Vec<_> = traffic.programs.iter().map(|(o, u)| (o, u.rate)).collect();
        let browser = Owner::Program("browser".into());
        assert_eq!(programs, [(&browser, rate), (&Owner::System, rate)]);
        // The one nobody has is still a connection; the ones that stay here are not counted.
        assert_eq!(traffic.connections.len(), 3);

        // Its process closed it, but what it still receives is of the same program.
        let closed = Counters {
            inode: 0,
            ..counters(501, 0, "198.51.100.24:443", 150)
        };
        let traffic = meter.count(vec![closed], proc.path(), &[], 1000, 1.0);
        assert_eq!(traffic.programs[&browser].total, 150);
    }
}
