//! The network connections: one [`Connection`] per socket, and the rows of the Connections view
//! ([`ConnectionQuery::rows`]), filtered, searched and sorted.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;

/// The protocol of a socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Protocol {
    /// TCP.
    Tcp,
    /// UDP.
    Udp,
}

impl Protocol {
    /// Its name, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Protocol::Tcp => "TCP",
            Protocol::Udp => "UDP",
        }
    }
}

/// One socket in use.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Connection {
    /// The protocol.
    pub protocol: Protocol,
    /// The address and the port on this machine.
    pub local: SocketAddr,
    /// The other side, `None` while it listens to anyone.
    pub remote: Option<SocketAddr>,
    /// The process that has it open, `None` when the system does not tell.
    pub pid: Option<u32>,
    /// The system service it belongs to, when which of its processes is not known.
    pub service: Option<Arc<str>>,
}

impl Connection {
    /// Whether it waits for others instead of being connected to one.
    pub fn listens(&self) -> bool {
        self.remote.is_none()
    }
}

/// The columns of the table, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectionColumn {
    /// The port on this machine, the default.
    #[default]
    Port,
    /// The name of the process.
    Process,
    /// The process id.
    Pid,
    /// TCP or UDP.
    Protocol,
    /// The address on this machine.
    Address,
    /// The other side.
    Remote,
    /// Listening or connected.
    State,
}

impl ConnectionColumn {
    /// Every column, in the order of the table.
    pub const ALL: [ConnectionColumn; 7] = [
        ConnectionColumn::Port,
        ConnectionColumn::Process,
        ConnectionColumn::Pid,
        ConnectionColumn::Protocol,
        ConnectionColumn::Address,
        ConnectionColumn::Remote,
        ConnectionColumn::State,
    ];
}

/// Which connections show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectionFilter {
    /// All of them.
    #[default]
    All,
    /// The ones others open: the ports that wait for them and what connected to those ports.
    Incoming,
    /// The ones this machine opened to another side.
    Outgoing,
}

impl ConnectionFilter {
    /// Every filter, in the order of the selector.
    pub const ALL: [ConnectionFilter; 3] = [
        ConnectionFilter::All,
        ConnectionFilter::Incoming,
        ConnectionFilter::Outgoing,
    ];
}

/// One row of the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionRow {
    /// The connection.
    pub connection: Connection,
    /// The name of its process or of its service, empty when it is not known.
    pub name: String,
}

/// How the table is filtered, searched and sorted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionQuery {
    /// Which ones show.
    pub filter: ConnectionFilter,
    /// The sorted column.
    pub column: ConnectionColumn,
    /// Ascending order.
    pub ascending: bool,
    /// The search text: part of a port, a process, a PID or an address.
    pub search: String,
}

impl Default for ConnectionQuery {
    fn default() -> Self {
        Self {
            filter: ConnectionFilter::default(),
            column: ConnectionColumn::default(),
            ascending: true,
            search: String::new(),
        }
    }
}

impl ConnectionQuery {
    /// The query after a click on a column header.
    pub fn clicked(&mut self, column: ConnectionColumn) {
        self.ascending = self.column != column || !self.ascending;
        self.column = column;
    }

    /// The rows of the table; `name` tells the name of a process.
    pub fn rows(
        &self,
        connections: &[Connection],
        name: impl Fn(u32) -> Option<String>,
    ) -> Vec<ConnectionRow> {
        let search = self.search.trim().to_lowercase();
        // The system does not tell who opened a connection: one on a port that listens came in.
        let listening: HashSet<(Protocol, u16)> = connections
            .iter()
            .filter(|connection| connection.listens())
            .map(|connection| (connection.protocol, connection.local.port()))
            .collect();
        let incoming = |connection: &Connection| {
            listening.contains(&(connection.protocol, connection.local.port()))
        };
        let mut rows: Vec<ConnectionRow> = connections
            .iter()
            .filter(|connection| match self.filter {
                ConnectionFilter::All => true,
                ConnectionFilter::Incoming => incoming(connection),
                ConnectionFilter::Outgoing => !incoming(connection),
            })
            .map(|connection| ConnectionRow {
                connection: connection.clone(),
                name: match &connection.service {
                    Some(service) => service.to_string(),
                    None => connection.pid.and_then(&name).unwrap_or_default(),
                },
            })
            .filter(|row| search.is_empty() || row.has(&search))
            .collect();
        rows.sort_by(|a, b| {
            let order = compare(self.column, a, b);
            let order = match self.ascending {
                true => order,
                false => order.reverse(),
            };
            order.then_with(|| by_port(a).cmp(&by_port(b)))
        });
        rows
    }
}

impl ConnectionRow {
    fn has(&self, search: &str) -> bool {
        let connection = &self.connection;
        self.name.to_lowercase().contains(search)
            || connection.local.to_string().contains(search)
            || connection
                .remote
                .is_some_and(|remote| remote.to_string().contains(search))
            || connection
                .pid
                .is_some_and(|pid| pid.to_string().starts_with(search))
    }
}

fn by_port(row: &ConnectionRow) -> (u16, &Connection) {
    (row.connection.local.port(), &row.connection)
}

fn compare(column: ConnectionColumn, a: &ConnectionRow, b: &ConnectionRow) -> Ordering {
    let (one, other) = (&a.connection, &b.connection);
    match column {
        ConnectionColumn::Port => one.local.port().cmp(&other.local.port()),
        ConnectionColumn::Process => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        ConnectionColumn::Pid => one.pid.cmp(&other.pid),
        ConnectionColumn::Protocol => one.protocol.cmp(&other.protocol),
        ConnectionColumn::Address => one.local.ip().cmp(&other.local.ip()),
        ConnectionColumn::Remote => one.remote.cmp(&other.remote),
        ConnectionColumn::State => other.listens().cmp(&one.listens()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn connection(local: &str, remote: Option<&str>, pid: u32) -> Connection {
        Connection {
            protocol: Protocol::Tcp,
            local: local.parse().unwrap(),
            remote: remote.map(|remote| remote.parse().unwrap()),
            pid: Some(pid),
            service: None,
        }
    }

    fn ports(query: &ConnectionQuery) -> Vec<u16> {
        let list = [
            connection("192.0.2.10:51820", Some("198.51.100.24:443"), 33),
            connection("127.0.0.1:8080", None, 38),
            connection("[::]:22", None, 9),
        ];
        let name = |pid| Some(if pid == 38 { "postino" } else { "other" }.to_string());
        let rows = query.rows(&list, name);
        rows.iter().map(|row| row.connection.local.port()).collect()
    }

    #[test]
    fn rows_are_filtered_and_sorted() {
        let mut query = ConnectionQuery::default();
        assert_eq!(ports(&query), [22, 8080, 51820]);
        query.clicked(ConnectionColumn::Port);
        assert_eq!(ports(&query), [51820, 8080, 22]);
        query.clicked(ConnectionColumn::Pid);
        assert_eq!(ports(&query), [22, 51820, 8080]);
        query.filter = ConnectionFilter::Incoming;
        assert_eq!(ports(&query), [22, 8080]);
        query.filter = ConnectionFilter::Outgoing;
        assert_eq!(ports(&query), [51820]);
    }

    #[test]
    fn what_connects_to_a_port_that_listens_is_incoming() {
        let list = [
            connection("[::]:22", None, 9),
            connection("192.0.2.10:22", Some("198.51.100.24:50000"), 10),
            connection("192.0.2.10:40000", Some("198.51.100.24:22"), 11),
        ];
        let pids = |filter| {
            let query = ConnectionQuery {
                filter,
                column: ConnectionColumn::Pid,
                ..ConnectionQuery::default()
            };
            let rows = query.rows(&list, |_| None);
            rows.iter()
                .filter_map(|row| row.connection.pid)
                .collect::<Vec<_>>()
        };
        assert_eq!(pids(ConnectionFilter::Incoming), [9, 10]);
        assert_eq!(pids(ConnectionFilter::Outgoing), [11]);
    }

    #[test]
    fn a_connection_of_a_service_has_its_name() {
        let mut resolver = connection("127.0.0.53:53", None, 0);
        resolver.pid = None;
        resolver.service = Some("libvirtd".into());
        let query = ConnectionQuery {
            search: "virt".into(),
            ..ConnectionQuery::default()
        };
        let rows = query.rows(&[resolver], |_| None);
        assert_eq!(rows[0].name, "libvirtd");
    }

    #[test]
    fn a_search_finds_ports_processes_and_addresses() {
        let found = |search: &str| {
            ports(&ConnectionQuery {
                search: search.into(),
                ..ConnectionQuery::default()
            })
        };
        assert_eq!(found("8080"), [8080]);
        assert_eq!(found("Postino"), [8080]);
        assert_eq!(found("198.51"), [51820]);
        assert_eq!(found("33"), [51820]);
        assert!(found("nothing").is_empty());
    }
}
