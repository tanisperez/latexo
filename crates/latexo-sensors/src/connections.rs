//! Reads the network connections and the process each one belongs to: the tables of `/proc/net`
//! on Linux, the `netstat` every Windows has. Only what listens and what is connected: a
//! connection being opened or closed is gone before anyone reads its row.

#[cfg(target_os = "linux")]
use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::net::IpAddr;
use std::net::SocketAddr;
#[cfg(target_os = "linux")]
use std::path::Path;

use latexo_core::connections::{Connection, Protocol};

#[cfg(target_os = "linux")]
use crate::sockets::{self, Owner};

/// The connections of the machine, without repeated ones. It reads the open files of every
/// process: never call it on the interface's thread.
pub fn read() -> Vec<Connection> {
    let mut connections = platform();
    connections.sort_unstable();
    connections.dedup();
    connections
}

#[cfg(target_os = "linux")]
fn platform() -> Vec<Connection> {
    linux(Path::new("/proc"), |unowned| {
        let groups = sockets::groups();
        let mut wanted: Vec<u64> = unowned
            .iter()
            .filter_map(|inode| groups.get(inode).copied())
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        let owners = sockets::owners(Path::new("/sys/fs/cgroup"), Path::new("/proc"), &wanted);
        groups
            .into_iter()
            .filter_map(|(inode, group)| Some((inode, owners.get(&group)?.clone())))
            .collect()
    })
}

#[cfg(windows)]
fn platform() -> Vec<Connection> {
    let mut command = std::process::Command::new("netstat");
    match crate::control::silent(&mut command).arg("-ano").output() {
        Ok(output) => netstat(&String::from_utf8_lossy(&output.stdout)),
        Err(error) => {
            log::warn!("could not read the connections: {error}");
            Vec::new()
        }
    }
}

/// No other platform is supported.
#[cfg(not(any(target_os = "linux", windows)))]
fn platform() -> Vec<Connection> {
    Vec::new()
}

/// An IPv4 address inside an IPv6 one, as the IPv4 it is.
fn plain(address: SocketAddr) -> SocketAddr {
    SocketAddr::new(address.ip().to_canonical(), address.port())
}

/// The other side, `None` for the empty address of a socket that listens.
fn other_side(address: SocketAddr) -> Option<SocketAddr> {
    (address.port() != 0).then(|| plain(address))
}

#[cfg(target_os = "linux")]
fn linux(proc: &Path, owners: impl FnOnce(&[u64]) -> HashMap<u64, Owner>) -> Vec<Connection> {
    // The sockets by inode; the processes that hold them are looked up after.
    let mut sockets: HashMap<u64, Connection> = HashMap::new();
    let mut unowned = Vec::new();
    for (file, protocol) in [
        ("tcp", Protocol::Tcp),
        ("tcp6", Protocol::Tcp),
        ("udp", Protocol::Udp),
        ("udp6", Protocol::Udp),
    ] {
        let table = std::fs::read_to_string(proc.join("net").join(file)).unwrap_or_default();
        for line in table.lines().skip(1) {
            match socket(line, protocol) {
                Some((0, connection)) => unowned.push(connection),
                Some((inode, connection)) => {
                    sockets.insert(inode, connection);
                }
                None => {}
            }
        }
    }
    for entry in std::fs::read_dir(proc).into_iter().flatten().flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
            continue;
        };
        // Not readable for the processes of other users.
        let files = std::fs::read_dir(entry.path().join("fd"));
        for file in files.into_iter().flatten().flatten() {
            let Ok(target) = std::fs::read_link(file.path()) else {
                continue;
            };
            let inode = target.to_str().and_then(|name| {
                name.strip_prefix("socket:[")?
                    .strip_suffix(']')?
                    .parse()
                    .ok()
            });
            if let Some(connection) = inode.and_then(|inode: u64| sockets.get_mut(&inode)) {
                connection.pid = Some(pid);
            }
        }
    }
    // The ones of other users, by the group they were opened in.
    let hidden: Vec<u64> = sockets
        .iter()
        .filter(|(_, connection)| connection.pid.is_none())
        .map(|(inode, _)| *inode)
        .collect();
    if !hidden.is_empty() {
        let mut owners = owners(&hidden);
        for inode in hidden {
            if let (Some(owner), Some(connection)) =
                (owners.remove(&inode), sockets.get_mut(&inode))
            {
                match owner {
                    Owner::Process(pid) => connection.pid = Some(pid),
                    Owner::Service(name) => connection.service = Some(name),
                }
            }
        }
    }
    sockets.into_values().chain(unowned).collect()
}

/// One line of a table of `/proc/net`: the inode of the socket and its connection.
#[cfg(target_os = "linux")]
fn socket(line: &str, protocol: Protocol) -> Option<(u64, Connection)> {
    const ESTABLISHED: &str = "01";
    const LISTEN: &str = "0A";
    /// What a UDP socket without another side has.
    const CLOSE: &str = "07";
    let mut fields = line.split_whitespace();
    let local = address(fields.nth(1)?)?;
    let remote = address(fields.next()?)?;
    let remote = match (fields.next()?, protocol) {
        (ESTABLISHED, _) => Some(other_side(remote)?),
        (LISTEN, Protocol::Tcp) | (CLOSE, Protocol::Udp) => None,
        _ => return None,
    };
    let connection = Connection {
        protocol,
        local: plain(local),
        remote,
        pid: None,
        service: None,
    };
    Some((fields.nth(5)?.parse().ok()?, connection))
}

/// An address of `/proc/net`: groups of 32 bits in the order of the processor, then the port.
#[cfg(target_os = "linux")]
fn address(text: &str) -> Option<SocketAddr> {
    let (ip, port) = text.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let mut bytes = Vec::with_capacity(16);
    for start in (0..ip.len()).step_by(8) {
        let group = u32::from_str_radix(ip.get(start..start + 8)?, 16).ok()?;
        bytes.extend(group.to_ne_bytes());
    }
    let ip = match bytes.len() {
        4 => IpAddr::from(<[u8; 4]>::try_from(bytes).ok()?),
        _ => IpAddr::from(<[u8; 16]>::try_from(bytes).ok()?),
    };
    Some(SocketAddr::new(ip, port))
}

/// The table of `netstat -ano`. Its words are translated, so only the columns are looked at: a
/// socket listens when the other side is empty, and the states in between carry an underscore.
#[cfg(any(windows, test))]
fn netstat(table: &str) -> Vec<Connection> {
    table
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let protocol = match *fields.first()? {
                "TCP" => Protocol::Tcp,
                "UDP" => Protocol::Udp,
                _ => return None,
            };
            if protocol == Protocol::Tcp && fields.get(3)?.contains('_') {
                return None;
            }
            let pid = fields.last()?.parse().ok()?;
            Some(Connection {
                protocol,
                local: plain(fields.get(1)?.parse().ok()?),
                remote: fields.get(2)?.parse().ok().and_then(other_side),
                pid: (pid != 0).then_some(pid),
                service: None,
            })
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn text(connection: &Connection) -> String {
        let remote = connection.remote.map(|remote| remote.to_string());
        format!(
            "{} {} {} {}",
            connection.protocol.name(),
            connection.local,
            remote.unwrap_or_else(|| "-".to_string()),
            match (&connection.pid, &connection.service) {
                (Some(pid), _) => pid.to_string(),
                (None, Some(service)) => service.to_string(),
                (None, None) => "-".to_string(),
            }
        )
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_tables_of_linux_are_joined_with_the_open_files() {
        let proc = std::env::temp_dir().join(format!("latexo-connections-{}", std::process::id()));
        std::fs::create_dir_all(proc.join("net")).unwrap();
        std::fs::create_dir_all(proc.join("38/fd")).unwrap();
        std::os::unix::fs::symlink("socket:[501]", proc.join("38/fd/7")).unwrap();
        std::os::unix::fs::symlink("/dev/null", proc.join("38/fd/0")).unwrap();
        let tail = "00000000:00000000 00:00000000 00000000  1000        0";
        std::fs::write(
            proc.join("net/tcp"),
            format!(
                "  sl  local_address rem_address   st\n\
                 0: 0100007F:1F90 00000000:0000 0A {tail} 501 1\n\
                 1: 0A0200C0:CA6C 186433C6:01BB 01 {tail} 502 1\n\
                 2: 0A0200C0:CA6D 186433C6:01BB 06 {tail} 0 1\n"
            ),
        )
        .unwrap();
        std::fs::write(
            proc.join("net/udp6"),
            format!(
                "  sl\n0: 00000000000000000000000000000000:14E9 00000000000000000000000000000000:0000 07 {tail} 503 1\n\
                 1: 0000000000000000FFFF00000100007F:0035 00000000000000000000000000000000:0000 07 {tail} 504 1\n"
            ),
        )
        .unwrap();
        let owners = |hidden: &[u64]| {
            assert_eq!(hidden.len(), 3);
            HashMap::from([
                (503, Owner::Process(744)),
                (504, Owner::Service("resolver".into())),
            ])
        };
        let mut read: Vec<String> = linux(&proc, owners).iter().map(text).collect();
        read.sort();
        std::fs::remove_dir_all(&proc).unwrap();
        assert_eq!(
            read,
            [
                "TCP 127.0.0.1:8080 - 38",
                "TCP 192.0.2.10:51820 198.51.100.24:443 -",
                "UDP 127.0.0.1:53 - resolver",
                "UDP [::]:5353 - 744",
            ]
        );
    }

    #[test]
    fn netstat_is_read_in_any_language() {
        let table = "\r\nAktive Verbindungen\r\n\r\n  Proto  Lokale Adresse  Remoteadresse  Status  PID\r\n\
            \x20 TCP    0.0.0.0:135     0.0.0.0:0        ABH\u{d6}REN       1044\r\n\
            \x20 TCP    192.0.2.10:49210  203.0.113.15:443  HERGESTELLT  2210\r\n\
            \x20 TCP    192.0.2.10:49211  203.0.113.15:443  TIME_WAIT  0\r\n\
            \x20 TCP    [::1]:5432      [::]:0           ABH\u{d6}REN       2411\r\n\
            \x20 UDP    0.0.0.0:5353    *:*                             744\r\n";
        let read: Vec<String> = netstat(table).iter().map(text).collect();
        assert_eq!(
            read,
            [
                "TCP 0.0.0.0:135 - 1044",
                "TCP 192.0.2.10:49210 203.0.113.15:443 2210",
                "TCP [::1]:5432 - 2411",
                "UDP 0.0.0.0:5353 - 744",
            ]
        );
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn a_port_opened_here_belongs_to_this_process() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let local = listener.local_addr().unwrap();
        let found = read().into_iter().find(|c| c.local == local).unwrap();
        assert!(found.listens());
        assert_eq!(found.pid, Some(std::process::id()));
    }
}
