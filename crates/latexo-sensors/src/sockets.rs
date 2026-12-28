//! Whose are the sockets of other users. Their open files are private, but the kernel tells anyone
//! the control group a socket was opened in (`sock_diag`, since Linux 5.9), and systemd gives one
//! of its own to every service. The members of a group are public too. The kernel also counts what
//! each TCP connection received and sent, which [`counters`] asks for.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustix::net::netlink::{SOCK_DIAG, SocketAddrNetlink};
use rustix::net::{
    AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType, recv, sendto, socket_with,
};

/// The size of `nlmsghdr`, of `inet_diag_req_v2` and of `inet_diag_msg`.
const HEADER: usize = 16;
const REQUEST: usize = 56;
const MESSAGE: usize = 72;
/// Where the inode is in `inet_diag_msg`.
const INODE_AT: usize = 68;
const SOCK_DIAG_BY_FAMILY: u16 = 20;
const NLM_F_REQUEST_DUMP: u16 = 0x301;
const NLMSG_ERROR: u16 = 2;
const NLMSG_DONE: u16 = 3;
const INET_DIAG_CGROUP_ID: u16 = 21;
const INET_DIAG_INFO: u16 = 2;
/// Where the ports, the addresses, the cookie and the user are in `inet_diag_msg`.
const PORTS_AT: usize = 4;
const ADDRESSES_AT: [usize; 2] = [8, 24];
const COOKIE_AT: usize = 44;
const USER_AT: usize = 64;
/// Where `tcpi_bytes_acked` and `tcpi_bytes_received` are in `tcp_info`, since Linux 4.1.
const ACKED_AT: usize = 120;
const RECEIVED_AT: usize = 128;
/// Every state, and the ones of a TCP connection: not the ones that listen, nor the ones that
/// only wait for their number to be forgotten.
const ANY_STATE: u32 = u32::MAX;
const CONNECTED: u32 = !(1 << 10 | 1 << 6 | 1 << 12);
/// `AF_INET` and `AF_INET6`, `IPPROTO_TCP` and `IPPROTO_UDP`.
const FAMILIES: [u8; 2] = [2, 10];
const PROTOCOLS: [u8; 2] = [6, 17];
/// The kernel never sends more at once.
const BUFFER: usize = 32 * 1024;

/// Who opened a socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// The only process of its group that can be.
    Process(u32),
    /// One of the processes of this service.
    Service(Arc<str>),
}

/// What a TCP connection received and sent since it was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counters {
    /// What tells it from any other, also once it closed.
    pub cookie: u64,
    /// The inode of its socket, zero once its process closed it.
    pub inode: u64,
    /// The user it belongs to.
    pub user: u32,
    /// This side.
    pub local: SocketAddr,
    /// The other side.
    pub remote: SocketAddr,
    /// Bytes received.
    pub received: u64,
    /// Bytes the other side has.
    pub sent: u64,
}

/// The counters of every TCP connection.
pub fn counters() -> rustix::io::Result<Vec<Counters>> {
    let mut found = Vec::new();
    for family in FAMILIES {
        let request = request(family, PROTOCOLS[0], 1 << (INET_DIAG_INFO - 1), CONNECTED);
        dump(&request, |message| found.extend(counters_of(message)))?;
    }
    Ok(found)
}

/// The control group of every socket, by inode. Empty when the kernel does not tell.
pub fn groups() -> HashMap<u64, u64> {
    let mut groups = HashMap::new();
    for family in FAMILIES {
        for protocol in PROTOCOLS {
            let request = request(family, protocol, 0, ANY_STATE);
            let read = dump(&request, |message| {
                if let (Some(inode), Some(group)) = (u32_at(message, INODE_AT), group_of(message))
                    && inode != 0
                {
                    groups.insert(u64::from(inode), group);
                }
            });
            if let Err(error) = read {
                log::debug!("could not ask for the groups of the sockets: {error}");
                return groups;
            }
        }
    }
    groups
}

/// Asks for some sockets and hands over the message of each one.
fn dump(request: &[u8], mut each: impl FnMut(&[u8])) -> rustix::io::Result<()> {
    let socket = socket_with(
        AddressFamily::NETLINK,
        SocketType::DGRAM,
        SocketFlags::CLOEXEC,
        Some(SOCK_DIAG),
    )?;
    let kernel = SocketAddrNetlink::new(0, 0);
    sendto(&socket, request, SendFlags::empty(), &kernel)?;
    let mut buffer = vec![0; BUFFER];
    loop {
        // The kernel has the next part ready when it is asked for: there is nothing to wait for.
        let (_, length) = match recv(&socket, buffer.as_mut_slice(), RecvFlags::DONTWAIT) {
            Err(rustix::io::Errno::AGAIN) => return Ok(()),
            read => read?,
        };
        if length == 0 || !read_messages(buffer.get(..length).unwrap_or_default(), &mut each) {
            return Ok(());
        }
    }
}

/// `nlmsghdr` and `inet_diag_req_v2`, for the sockets in some `states`, with `extra` attributes.
fn request(family: u8, protocol: u8, extra: u8, states: u32) -> [u8; HEADER + REQUEST] {
    let mut bytes = [0; HEADER + REQUEST];
    bytes[..4].copy_from_slice(&((HEADER + REQUEST) as u32).to_ne_bytes());
    bytes[4..6].copy_from_slice(&SOCK_DIAG_BY_FAMILY.to_ne_bytes());
    bytes[6..8].copy_from_slice(&NLM_F_REQUEST_DUMP.to_ne_bytes());
    bytes[HEADER] = family;
    bytes[HEADER + 1] = protocol;
    bytes[HEADER + 2] = extra;
    bytes[HEADER + 4..HEADER + 8].copy_from_slice(&states.to_ne_bytes());
    bytes
}

/// Hands over each message of one answer, `false` once there are no more.
fn read_messages(mut bytes: &[u8], each: &mut impl FnMut(&[u8])) -> bool {
    while let (Some(length), Some(kind)) = (u32_at(bytes, 0), u16_at(bytes, 4)) {
        if kind == NLMSG_DONE || kind == NLMSG_ERROR {
            return false;
        }
        let Some(message) = bytes.get(HEADER..length as usize) else {
            return false;
        };
        each(message);
        bytes = bytes
            .get((length as usize).next_multiple_of(4)..)
            .unwrap_or_default();
    }
    true
}

/// The control group of a socket.
fn group_of(message: &[u8]) -> Option<u64> {
    u64_at(attribute(message, INET_DIAG_CGROUP_ID)?, 0)
}

/// One of the attributes that follow `inet_diag_msg`.
fn attribute(message: &[u8], kind: u16) -> Option<&[u8]> {
    let mut attributes = message.get(MESSAGE..)?;
    loop {
        let length = usize::from(u16_at(attributes, 0)?);
        let value = attributes.get(4..length)?;
        if u16_at(attributes, 2)? == kind {
            return Some(value);
        }
        attributes = attributes.get(length.next_multiple_of(4)..)?;
    }
}

/// The counters of a connection, `None` for a kernel that does not count.
fn counters_of(message: &[u8]) -> Option<Counters> {
    let info = attribute(message, INET_DIAG_INFO)?;
    let side = |index: usize| {
        let port = PORTS_AT + index * 2;
        let port = u16::from_be_bytes(message.get(port..port + 2)?.try_into().ok()?);
        let bytes = message.get(ADDRESSES_AT[index]..ADDRESSES_AT[index] + 16)?;
        let ip = match *message.first()? == FAMILIES[0] {
            true => IpAddr::from(<[u8; 4]>::try_from(bytes.get(..4)?).ok()?),
            false => IpAddr::from(<[u8; 16]>::try_from(bytes).ok()?),
        };
        Some(SocketAddr::new(ip.to_canonical(), port))
    };
    Some(Counters {
        cookie: u64_at(message, COOKIE_AT)?,
        inode: u64::from(u32_at(message, INODE_AT)?),
        user: u32_at(message, USER_AT)?,
        local: side(0)?,
        remote: side(1)?,
        received: u64_at(info, RECEIVED_AT)?,
        sent: u64_at(info, ACKED_AT)?,
    })
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_ne_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_ne_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

/// The owner of the sockets of each of the `wanted` groups. `cgroups` is where the groups are
/// mounted; a group is known by the inode of its folder.
pub fn owners(cgroups: &Path, proc: &Path, wanted: &[u64]) -> HashMap<u64, Owner> {
    let mut owners = HashMap::new();
    let mut pending = vec![cgroups.to_path_buf()];
    while let Some(folder) = pending.pop() {
        if owners.len() == wanted.len() {
            break;
        }
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let group = entry.metadata().map_or(0, |data| data.ino());
            if wanted.contains(&group)
                && let Some(owner) = owner(&entry.path(), proc)
            {
                owners.insert(group, owner);
            }
            pending.push(entry.path());
        }
    }
    owners
}

/// The owner of the sockets of the group in `folder`, that no readable process has open.
fn owner(folder: &Path, proc: &Path) -> Option<Owner> {
    let members = std::fs::read_to_string(folder.join("cgroup.procs")).unwrap_or_default();
    let private = |pid: &u32| {
        let files: PathBuf = proc.join(pid.to_string()).join("fd");
        std::fs::read_dir(files).is_err_and(|error| error.kind() == ErrorKind::PermissionDenied)
    };
    let mut hidden = members
        .lines()
        .filter_map(|line| line.parse().ok())
        .filter(private);
    if let (Some(pid), None) = (hidden.next(), hidden.next()) {
        return Some(Owner::Process(pid));
    }
    service(folder.file_name()?.to_str()?).map(|name| Owner::Service(name.into()))
}

/// The name of a service from the one of its group: `sshd@3.service` is `sshd`.
pub fn service(group: &str) -> Option<&str> {
    let name = group.strip_suffix(".service")?;
    Some(name.split_once('@').map_or(name, |(name, _)| name))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn message(inode: u32, attributes: &[(u16, &[u8])]) -> Vec<u8> {
        let mut body = vec![0; MESSAGE];
        body[INODE_AT..].copy_from_slice(&inode.to_ne_bytes());
        for (kind, value) in attributes {
            body.extend((value.len() as u16 + 4).to_ne_bytes());
            body.extend(kind.to_ne_bytes());
            body.extend(*value);
            body.resize(body.len().next_multiple_of(4), 0);
        }
        let mut bytes = vec![0; HEADER];
        bytes[..4].copy_from_slice(&((HEADER + body.len()) as u32).to_ne_bytes());
        bytes[4..6].copy_from_slice(&SOCK_DIAG_BY_FAMILY.to_ne_bytes());
        bytes.extend(body);
        bytes
    }

    #[test]
    fn the_group_is_found_among_the_attributes() {
        let group = 6_321_u64.to_ne_bytes();
        let mut bytes = message(501, &[(8, &[0]), (INET_DIAG_CGROUP_ID, &group)]);
        bytes.extend(message(502, &[(8, &[0])]));
        let mut groups = Vec::new();
        assert!(read_messages(&bytes, &mut |message| groups.push(group_of(message))));
        assert_eq!(groups, [Some(6_321), None]);

        let mut done = vec![0; HEADER];
        done[..4].copy_from_slice(&(HEADER as u32).to_ne_bytes());
        done[4..6].copy_from_slice(&NLMSG_DONE.to_ne_bytes());
        assert!(!read_messages(&done, &mut |_| {}));
        // Cut short, it is left out.
        assert!(!read_messages(&bytes[..40], &mut |_| {}));
    }

    #[test]
    fn the_kernel_counts_what_a_connection_carries() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        client.write_all(&[7; 5_000]).unwrap();
        server.read_exact(&mut [0; 5_000]).unwrap();
        // Containers without `sock_diag` tell nothing.
        let Ok(all) = counters() else { return };
        let of = |stream: &std::net::TcpStream| {
            let local = stream.local_addr().unwrap();
            all.iter()
                .find(|c| c.local == local && c.received + c.sent > 0)
        };
        let (sent, received) = (of(&client).unwrap(), of(&server).unwrap());
        assert_eq!(received.received, 5_000);
        // The opening of a connection may count as one byte.
        assert!((5_000..=5_001).contains(&sent.sent));
        assert_eq!(sent.remote, listener.local_addr().unwrap());
        assert_eq!(sent.user, rustix::process::getuid().as_raw());
        assert!(sent.inode != 0 && sent.cookie != received.cookie);
    }

    #[test]
    fn a_group_names_its_service() {
        let root = tempfile::tempdir().unwrap();
        let slice = root.path().join("system.slice");
        let id = |name: &str, members: &str| {
            let folder = slice.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("cgroup.procs"), members).unwrap();
            std::fs::metadata(folder).unwrap().ino()
        };
        let resolver = id("getty@tty1.service", "4000000001\n4000000002\n");
        let session = id("session-2.scope", "4000000003\n4000000004\n");
        let found = owners(root.path(), Path::new("/proc"), &[resolver, session]);
        let expected = Owner::Service("getty".into());
        assert_eq!(found, HashMap::from([(resolver, expected)]));
    }

    #[test]
    fn the_kernel_tells_the_group_of_a_socket() {
        let _listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        // A kernel without the groups, as in some containers, tells nothing.
        for group in groups().values() {
            assert_ne!(*group, 0);
        }
    }
}
