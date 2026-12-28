//! What Linux exposes in `/sys` and `/proc` beyond sysinfo: fans (`hwmon`), the user and
//! kernel split of the CPU time (`/proc/stat`) and which physical core each logical processor is
//! (`topology/core_id`). Every reader takes the root folder, so the tests point it at fixtures.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use latexo_core::{Fan, Pressure, Stall};

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|text| text.trim().to_string())
}

fn read_number<T: std::str::FromStr>(path: &Path) -> Option<T> {
    read_trimmed(path)?.parse().ok()
}

/// What keeps the programs waiting, from `/proc/pressure` (since Linux 4.20). `None` when the
/// kernel was built or started without it.
pub fn read_pressure(proc: &Path) -> Option<Pressure> {
    let stall = |name: &str| {
        let text = fs::read_to_string(proc.join("pressure").join(name)).ok()?;
        let line = |kind: &str| {
            let fields = text.lines().find_map(|line| line.strip_prefix(kind))?;
            let share = |name: &str| {
                let value = fields
                    .split_whitespace()
                    .find_map(|f| f.strip_prefix(name))?;
                Some((value.parse::<f32>().ok()? / 100.0).clamp(0.0, 1.0))
            };
            Some([share("avg10=")?, share("avg60=")?, share("avg300=")?])
        };
        Some(Stall {
            some: line("some ")?,
            full: line("full "),
        })
    };
    Some(Pressure {
        // Some program always has the processor: the line of all of them is only zeros.
        cpu: Stall {
            full: None,
            ..stall("cpu")?
        },
        memory: stall("memory")?,
        disk: stall("io")?,
    })
}

/// The memory a process has in the disk, in bytes, and how many threads it has.
pub fn swap_and_threads(proc: &Path, pid: u32) -> (Option<u64>, Option<u32>) {
    let status = fs::read_to_string(proc.join(pid.to_string()).join("status")).unwrap_or_default();
    let field = |name: &str| {
        let value = status.lines().find_map(|line| line.strip_prefix(name))?;
        value.split_whitespace().next()?.parse::<u64>().ok()
    };
    (
        field("VmSwap:").map(|kilobytes| kilobytes * 1024),
        field("Threads:").map(|threads| threads as u32),
    )
}

/// Every fan of every `hwmon` device under `sys` (usually `/sys`).
pub fn read_fans(sys: &Path) -> Vec<Fan> {
    let mut fans = Vec::new();
    let Ok(devices) = fs::read_dir(sys.join("class/hwmon")) else {
        return fans;
    };
    let mut devices: Vec<PathBuf> = devices.flatten().map(|entry| entry.path()).collect();
    devices.sort();
    for device in devices {
        let driver = read_trimmed(&device.join("name")).unwrap_or_default();
        let Ok(entries) = fs::read_dir(&device) else {
            continue;
        };
        let mut inputs: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.starts_with("fan") && name.ends_with("_input"))
            .collect();
        inputs.sort();
        for input in inputs {
            let Some(rpm) = read_number::<u32>(&device.join(&input)) else {
                continue;
            };
            let base = input.trim_end_matches("_input");
            let label = read_trimmed(&device.join(format!("{base}_label")))
                .filter(|label| !label.is_empty())
                .unwrap_or_else(|| format!("{driver} {base}"));
            fans.push(Fan { label, rpm });
        }
    }
    fans
}

/// The use of the processor between two readings of `/proc/stat`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CpuUse {
    /// Share of user time, 0 to 1.
    pub user: f32,
    /// Share of kernel time, 0 to 1.
    pub system: f32,
    /// The busy share of each logical processor, by its number.
    pub cores: HashMap<usize, f32>,
}

/// Measures the processor from `/proc/stat`, over any time: sysinfo needs 200 ms at least.
#[derive(Debug, Default)]
pub struct CpuTimes {
    last: Option<Vec<(Option<usize>, [u64; 3])>>,
}

impl CpuTimes {
    /// The use since the last call. `None` the first time.
    pub fn read(&mut self, proc: &Path) -> Option<CpuUse> {
        let text = fs::read_to_string(proc.join("stat")).ok()?;
        let now = parse_stat(&text);
        let before = self.last.replace(now.clone())?;
        let mut measured = CpuUse::default();
        let mut any = false;
        for (cpu, times) in now {
            // A processor can be turned on or off between two readings.
            let Some((_, old)) = before.iter().find(|(other, _)| *other == cpu) else {
                continue;
            };
            let total = times[2].saturating_sub(old[2]);
            if total == 0 {
                continue;
            }
            let share =
                |index: usize| times[index].saturating_sub(old[index]) as f32 / total as f32;
            match cpu {
                None => {
                    any = true;
                    (measured.user, measured.system) = (share(0), share(1));
                }
                Some(cpu) => {
                    measured.cores.insert(cpu, share(0) + share(1));
                }
            }
        }
        any.then_some(measured)
    }
}

/// Measures how busy each disk is, from `/proc/diskstats`.
#[derive(Debug, Default)]
pub struct DiskTimes {
    last: HashMap<String, u64>,
}

impl DiskTimes {
    /// The share of the last `secs` each disk or partition was busy, by its name in the kernel
    /// (`nvme0n1p2`, `dm-0`). One that was not there the last time is left out.
    pub fn read(&mut self, proc: &Path, secs: f64) -> HashMap<String, f32> {
        let text = fs::read_to_string(proc.join("diskstats")).unwrap_or_default();
        let now = parse_diskstats(&text);
        let before = std::mem::replace(&mut self.last, now);
        self.last
            .iter()
            .filter_map(|(name, busy)| {
                let millis = busy.checked_sub(*before.get(name)?)?;
                let share = millis as f64 / (secs * 1000.0);
                Some((name.clone(), share.clamp(0.0, 1.0) as f32))
            })
            .collect()
    }
}

/// The milliseconds each disk has been busy: the tenth number after its name.
fn parse_diskstats(text: &str) -> HashMap<String, u64> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace().skip(2);
            let name = fields.next()?.to_string();
            Some((name, fields.nth(9)?.parse().ok()?))
        })
        .collect()
}

/// The name the kernel gives to a disk: `/dev/mapper/root` is a link to `/dev/dm-0`.
pub fn kernel_name(device: &str) -> Option<String> {
    let path = fs::canonicalize(device).ok()?;
    Some(path.file_name()?.to_str()?.to_string())
}

/// `[user, system, total]` jiffies of the whole processor (`None`) and of each logical one.
fn parse_stat(text: &str) -> Vec<(Option<usize>, [u64; 3])> {
    text.lines()
        .map_while(|line| line.strip_prefix("cpu"))
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let cpu = match line.starts_with(' ') {
                true => None,
                false => Some(parts.next()?.parse().ok()?),
            };
            let fields: Vec<u64> = parts.filter_map(|field| field.parse().ok()).collect();
            let get = |index: usize| fields.get(index).copied().unwrap_or(0);
            let user = get(0) + get(1);
            let system = get(2) + get(5) + get(6);
            // Guest time is already counted in user time.
            let total: u64 = fields.iter().take(8).sum();
            Some((cpu, [user, system, total]))
        })
        .collect()
}

/// The physical core id of each logical processor, `None` where the topology is unknown.
pub fn core_ids(sys: &Path, logical: usize) -> Vec<Option<u32>> {
    (0..logical)
        .map(|cpu| read_number(&sys.join(format!("devices/system/cpu/cpu{cpu}/topology/core_id"))))
        .collect()
}

/// The busy time of each engine of one DRM client, from one `fdinfo` file: its client id and
/// `(engine, nanoseconds)`, plus the capacity of the engines that have more than one unit.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DrmClient {
    /// The client id; several files (threads, duplicated descriptors) can show the same client.
    pub id: u64,
    /// Busy nanoseconds per engine since the client started.
    pub engines: Vec<(String, u64)>,
    /// Units per engine, for the engines with more than one.
    pub capacity: Vec<(String, u32)>,
}

/// Reads the DRM client of an `fdinfo` file, `None` when it is not one.
pub fn parse_fdinfo(text: &str) -> Option<DrmClient> {
    let mut client = DrmClient::default();
    let mut found = false;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if key == "drm-client-id" {
            client.id = value.parse().ok()?;
            found = true;
        } else if let Some(engine) = key.strip_prefix("drm-engine-capacity-") {
            if let Ok(units) = value.parse() {
                client.capacity.push((engine.to_string(), units));
            }
        } else if let Some(engine) = key.strip_prefix("drm-engine-") {
            let nanos = value.trim_end_matches("ns").trim().parse().ok();
            if let Some(nanos) = nanos {
                client.engines.push((engine.to_string(), nanos));
            }
        }
    }
    found.then_some(client)
}

/// The busy share of each GPU engine (`render`, `video`, `copy`, ...), added up over the DRM
/// clients of every process this user can read. Only read while the GPU screen is shown: it
/// looks at every file descriptor of every process.
#[derive(Debug, Default)]
pub struct GpuEngines {
    last: Option<(Instant, EngineTimes)>,
}

/// Busy nanoseconds by DRM client and engine.
type EngineTimes = HashMap<(u64, String), u64>;

impl GpuEngines {
    /// The share of each engine since the previous call, 0 to 1, in a stable order. Empty the
    /// first time and when no client can be read.
    pub fn read(&mut self, proc: &Path) -> Vec<(String, f32)> {
        let now = Instant::now();
        let mut busy: EngineTimes = HashMap::new();
        let mut capacity: HashMap<String, u32> = HashMap::new();
        for client in drm_clients(proc) {
            for (engine, units) in client.capacity {
                capacity.insert(engine, units.max(1));
            }
            for (engine, nanos) in client.engines {
                let entry = busy.entry((client.id, engine)).or_insert(0);
                *entry = (*entry).max(nanos);
            }
        }
        let previous = self.last.replace((now, busy.clone()));
        let Some((then, before)) = previous else {
            return Vec::new();
        };
        let elapsed = now.duration_since(then).as_nanos() as f64;
        if elapsed <= 0.0 {
            return Vec::new();
        }
        let mut totals: Vec<(String, f64)> = Vec::new();
        for ((client, engine), nanos) in &busy {
            let delta = before
                .get(&(*client, engine.clone()))
                .map_or(0, |old| nanos.saturating_sub(*old));
            match totals.iter_mut().find(|(name, _)| name == engine) {
                Some((_, total)) => *total += delta as f64,
                None => totals.push((engine.clone(), delta as f64)),
            }
        }
        let mut shares: Vec<(String, f32)> = totals
            .into_iter()
            .map(|(engine, total)| {
                let units = f64::from(capacity.get(&engine).copied().unwrap_or(1));
                let share = (total / (elapsed * units)).clamp(0.0, 1.0) as f32;
                (engine, share)
            })
            .collect();
        shares.sort_by_key(|(engine, _)| engine_order(engine));
        shares
    }

    /// Forgets the previous reading, when the GPU screen is left.
    pub fn reset(&mut self) {
        self.last = None;
    }
}

/// The order engines are listed in: 3D first, then video, copy and the rest.
fn engine_order(engine: &str) -> (u8, String) {
    let rank = match engine {
        "render" | "gfx" => 0,
        "compute" => 1,
        "video" | "dec" | "enc" => 2,
        "video-enhance" => 3,
        "copy" => 4,
        _ => 5,
    };
    (rank, engine.to_string())
}

/// Every DRM client in the `fdinfo` of the processes under `proc` this user can read.
fn drm_clients(proc: &Path) -> Vec<DrmClient> {
    let mut clients = Vec::new();
    let Ok(entries) = fs::read_dir(proc) else {
        return clients;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(fds) = fs::read_dir(entry.path().join("fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            let is_drm =
                fs::read_link(fd.path()).is_ok_and(|target| target.starts_with("/dev/dri/"));
            if !is_drm {
                continue;
            }
            let info = entry.path().join("fdinfo").join(fd.file_name());
            if let Some(client) = fs::read_to_string(info)
                .ok()
                .as_deref()
                .and_then(parse_fdinfo)
            {
                clients.push(client);
            }
        }
    }
    clients
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_pressure_is_read_in_shares() {
        let proc = tempfile::tempdir().unwrap();
        assert_eq!(read_pressure(proc.path()), None);
        let folder = proc.path().join("pressure");
        fs::create_dir(&folder).unwrap();
        let some = "some avg10=41.50 avg60=22.00 avg300=17.25 total=1234\n";
        let full = "full avg10=17.00 avg60=9.00 avg300=6.00 total=99\n";
        fs::write(folder.join("cpu"), format!("{some}{full}")).unwrap();
        fs::write(folder.join("memory"), some).unwrap();
        fs::write(folder.join("io"), format!("{some}{full}")).unwrap();
        let pressure = read_pressure(proc.path()).unwrap();
        assert_eq!(pressure.disk.some, [0.415, 0.22, 0.1725]);
        assert_eq!(pressure.disk.full, Some([0.17, 0.09, 0.06]));
        assert_eq!((pressure.cpu.full, pressure.memory.full), (None, None));
    }

    #[test]
    fn a_process_tells_its_swap_and_its_threads() {
        let proc = tempfile::tempdir().unwrap();
        fs::create_dir(proc.path().join("7")).unwrap();
        let status = "Name:\tapp\nVmSwap:\t     212 kB\nThreads:\t48\n";
        fs::write(proc.path().join("7/status"), status).unwrap();
        let read = swap_and_threads(proc.path(), 7);
        assert_eq!(read, (Some(212 * 1024), Some(48)));
        assert_eq!(swap_and_threads(proc.path(), 8), (None, None));
    }

    use pretty_assertions::assert_eq;

    fn write(root: &Path, path: &str, text: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn fans_are_read_with_their_labels() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "class/hwmon/hwmon4/name", "thinkpad\n");
        write(dir.path(), "class/hwmon/hwmon4/fan1_input", "2400\n");
        write(dir.path(), "class/hwmon/hwmon7/name", "nct6798\n");
        write(dir.path(), "class/hwmon/hwmon7/fan2_input", "820\n");
        write(dir.path(), "class/hwmon/hwmon7/fan2_label", "CPU fan\n");
        assert_eq!(
            read_fans(dir.path()),
            vec![
                Fan {
                    label: "thinkpad fan1".to_string(),
                    rpm: 2400
                },
                Fan {
                    label: "CPU fan".to_string(),
                    rpm: 820
                },
            ]
        );
    }

    #[test]
    fn the_cpu_split_comes_from_the_deltas() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "stat",
            "cpu  100 0 50 850 0 0 0 0 0 0\ncpu0 10 0 0 90\nintr 5\n",
        );
        let mut times = CpuTimes::default();
        assert_eq!(times.read(dir.path()), None);
        write(
            dir.path(),
            "stat",
            "cpu  130 0 60 910 0 0 0 0 0 0\ncpu0 60 0 0 140\ncpu1 1 1 1 1\n",
        );
        assert_eq!(
            times.read(dir.path()),
            Some(CpuUse {
                user: 0.3,
                system: 0.1,
                cores: HashMap::from([(0, 0.5)]),
            })
        );
    }

    #[test]
    fn a_disk_is_busy_for_a_share_of_the_time() {
        let dir = tempfile::tempdir().unwrap();
        let line = |name: &str, busy: u32| {
            format!(
                " 259       2 {name} 698441 268825 28112202 85199 602631 266396 67165200 874137 0 {busy} 959336 0 0 0 0 0 0\n"
            )
        };
        let mut times = DiskTimes::default();
        assert!(times.read(dir.path(), 1.0).is_empty());
        write(dir.path(), "diskstats", &line("sda1", 1000));
        assert!(times.read(dir.path(), 2.0).is_empty());
        write(
            dir.path(),
            "diskstats",
            &(line("sda1", 1500) + &line("sdb1", 9000)),
        );
        assert_eq!(
            times.read(dir.path(), 2.0),
            HashMap::from([("sda1".to_string(), 0.25)])
        );
        write(
            dir.path(),
            "diskstats",
            &(line("sda1", 9999) + "short 1 sdb1\n"),
        );
        assert_eq!(
            times.read(dir.path(), 2.0),
            HashMap::from([("sda1".to_string(), 1.0)])
        );
    }

    #[test]
    fn a_drm_fdinfo_gives_its_client_and_engines() {
        let text = "pos:\t0\ndrm-driver:\ti915\ndrm-client-id:\t638\ndrm-engine-render:\t213512 ns\ndrm-engine-copy:\t0 ns\ndrm-engine-capacity-video:\t2\ndrm-engine-video:\t40 ns\n";
        let client = parse_fdinfo(text).unwrap();
        assert_eq!(client.id, 638);
        assert_eq!(
            client.engines,
            vec![
                ("render".to_string(), 213_512),
                ("copy".to_string(), 0),
                ("video".to_string(), 40)
            ]
        );
        assert_eq!(client.capacity, vec![("video".to_string(), 2)]);
        assert_eq!(parse_fdinfo("pos:\t0\nflags:\t02\n"), None);
    }

    #[test]
    fn engines_are_listed_3d_first() {
        let mut engines = vec!["copy", "video", "render"];
        engines.sort_by_key(|engine| engine_order(engine));
        assert_eq!(engines, vec!["render", "video", "copy"]);
    }

    #[test]
    fn core_ids_follow_the_topology() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "devices/system/cpu/cpu0/topology/core_id",
            "0\n",
        );
        write(
            dir.path(),
            "devices/system/cpu/cpu1/topology/core_id",
            "8\n",
        );
        assert_eq!(core_ids(dir.path(), 3), vec![Some(0), Some(8), None]);
    }
}
