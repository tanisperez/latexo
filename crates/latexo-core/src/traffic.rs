//! What each program receives and sends, from the counters of its connections. A counter goes with
//! its connection: [`Counter`] keeps the previous ones and adds up what is new.

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::ops::{Add, AddAssign};

/// Bytes per second.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rate {
    /// Received.
    pub received: f64,
    /// Sent.
    pub sent: f64,
}

impl Rate {
    /// Both ways together.
    pub fn total(self) -> f64 {
        self.received + self.sent
    }
}

impl Add for Rate {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            received: self.received + other.received,
            sent: self.sent + other.sent,
        }
    }
}

impl AddAssign for Rate {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

/// Whose a connection is.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Owner {
    /// A program, by the name of its application.
    Program(String),
    /// Another user's: the system and its services.
    System,
}

/// One reading of the counters of a connection.
#[derive(Debug, Clone, PartialEq)]
pub struct Counted {
    /// What tells it from any other one, also from a later one between the same two sides.
    pub id: u64,
    /// This side.
    pub local: SocketAddr,
    /// The other side.
    pub remote: SocketAddr,
    /// The process that has it open, when it is known.
    pub pid: Option<u32>,
    /// Whose it is, `None` when nobody tells.
    pub owner: Option<Owner>,
    /// Bytes received since it was opened.
    pub received: u64,
    /// Bytes sent since it was opened.
    pub sent: u64,
}

/// What a program used.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Use {
    /// Now.
    pub rate: Rate,
    /// Its open connections.
    pub connections: usize,
    /// Bytes both ways since the counting began.
    pub total: u64,
}

/// What every program uses.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Traffic {
    /// By program. One that has nothing open stays, with its total.
    pub programs: BTreeMap<Owner, Use>,
    /// By process.
    pub processes: HashMap<u32, Rate>,
    /// The bytes received and sent by each process since the counting began.
    pub totals: HashMap<u32, (u64, u64)>,
    /// By connection: this side and the other one.
    pub connections: HashMap<(SocketAddr, SocketAddr), Rate>,
}

/// The counters of the connections as they were.
#[derive(Debug, Clone, Default)]
pub struct Counter {
    previous: Option<HashMap<u64, (u64, u64)>>,
    totals: BTreeMap<Owner, u64>,
    processes: HashMap<u32, (u64, u64)>,
}

impl Counter {
    /// Forgets the processes that ended: their number may be given to another one.
    pub fn keep(&mut self, runs: impl Fn(u32) -> bool) {
        self.processes.retain(|pid, _| runs(*pid));
    }

    /// Adds the connections open now, `secs` after the previous ones. The first reading only says
    /// where the counters are: what they hold is from before.
    pub fn push(&mut self, connections: Vec<Counted>, secs: f64) -> Traffic {
        let mut traffic = Traffic::default();
        let mut now = HashMap::with_capacity(connections.len());
        for counted in connections {
            now.insert(counted.id, (counted.received, counted.sent));
            // One that was not there opened since then.
            let (received, sent) = match &self.previous {
                None => (counted.received, counted.sent),
                Some(previous) => previous.get(&counted.id).copied().unwrap_or_default(),
            };
            let received = counted.received.saturating_sub(received);
            let sent = counted.sent.saturating_sub(sent);
            let rate = Rate {
                received: received as f64 / secs,
                sent: sent as f64 / secs,
            };
            *traffic
                .connections
                .entry((counted.local, counted.remote))
                .or_default() += rate;
            if let Some(pid) = counted.pid {
                *traffic.processes.entry(pid).or_default() += rate;
                let total = self.processes.entry(pid).or_default();
                total.0 += received;
                total.1 += sent;
            }
            if let Some(owner) = counted.owner {
                *self.totals.entry(owner.clone()).or_default() += received + sent;
                let used = traffic.programs.entry(owner).or_default();
                used.rate += rate;
                used.connections += 1;
            }
        }
        self.previous = Some(now);
        traffic.totals.clone_from(&self.processes);
        for (owner, total) in &self.totals {
            if *total > 0 {
                traffic.programs.entry(owner.clone()).or_default().total = *total;
            }
        }
        traffic
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn counted(id: u64, program: &str, received: u64, sent: u64) -> Counted {
        Counted {
            id,
            local: format!("192.0.2.10:{id}").parse().unwrap(),
            remote: "198.51.100.24:443".parse().unwrap(),
            pid: Some(id as u32 / 10),
            owner: Some(Owner::Program(program.into())),
            received,
            sent,
        }
    }

    #[test]
    fn a_rate_is_what_the_counters_grew() {
        let mut counter = Counter::default();
        let first = counter.push(vec![counted(10, "web", 5_000, 100)], 1.0);
        let web = Owner::Program("web".into());
        assert_eq!(first.programs[&web].rate, Rate::default());
        assert_eq!(first.programs[&web].total, 0);

        // The second one opened in between: all it has is new.
        let read = vec![counted(10, "web", 7_000, 100), counted(11, "web", 400, 200)];
        let second = counter.push(read, 2.0);
        let rate = Rate {
            received: 1_200.0,
            sent: 100.0,
        };
        assert_eq!(second.programs[&web].rate, rate);
        assert_eq!(second.programs[&web].connections, 2);
        assert_eq!(second.programs[&web].total, 2_600);
        assert_eq!(second.processes[&1], rate);
        let side = |port| format!("192.0.2.10:{port}").parse().unwrap();
        let key = (side(11), "198.51.100.24:443".parse().unwrap());
        assert_eq!(second.connections[&key].received, 200.0);
    }

    #[test]
    fn a_program_keeps_its_total_once_its_connections_close() {
        let mut counter = Counter::default();
        counter.push(Vec::new(), 1.0);
        counter.push(vec![counted(10, "web", 900, 100)], 1.0);
        let closed = counter.push(Vec::new(), 1.0);
        let web = &closed.programs[&Owner::Program("web".into())];
        assert_eq!((web.total, web.connections), (1_000, 0));
        assert_eq!(web.rate, Rate::default());
        assert!(closed.processes.is_empty());
    }

    #[test]
    fn a_connection_nobody_tells_is_of_no_program() {
        let mut counter = Counter::default();
        counter.push(Vec::new(), 1.0);
        let unknown = Counted {
            owner: None,
            pid: None,
            ..counted(10, "", 900, 100)
        };
        let traffic = counter.push(vec![unknown], 1.0);
        assert!(traffic.programs.is_empty());
        assert_eq!(traffic.connections.len(), 1);
    }
}
