//! Reads the machine for Latexo. A [`Sampler`] keeps the platform handles and the previous
//! counters between calls, and [`Sampler::sample`] returns one [`latexo_core::Sample`]: rates are
//! per second over the time since the previous call. No `gpui`: the app calls it on a background
//! thread once per interval.
//!
//! sysinfo covers what Linux and Windows share (CPU, memory, disks, networks, processes,
//! temperature sensors and GPUs). On Linux the [`linux`] readers add the fans, the battery, the
//! processor package power, the user and kernel split and the temperature of each core.

pub mod classify;
pub mod linux;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use latexo_core::process::ProcessInfo;
use latexo_core::{
    CoreSample, CpuSample, Device, DiskIo, GpuEngine, GpuSample, Interface, MemorySample,
    NetworkSample, PowerSample, Sample, Sensor, SensorKind, SystemInfo, Volume,
};
use sysinfo::{
    Components, CpuRefreshKind, DiskRefreshKind, Disks, Gpus, MemoryRefreshKind, Networks, Pid,
    ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System, Uid, UpdateKind, Users,
};

/// How often the threads of each process are counted, in process refreshes.
const THREADS_EVERY: u64 = 5;
/// How often the slow temperature sensors are read, in samples.
const SLOW_SENSORS_EVERY: u64 = 5;
/// How often the list of temperature sensors is read again, in samples.
const SENSOR_LIST_EVERY: u64 = 60;
/// How much earlier than asked the processes may be read, in seconds, so a sample that comes a few
/// milliseconds early does not wait for the next one.
const PROCESSES_EARLY: f64 = 0.1;

/// The first battery on Windows, through `starship-battery`; `None` on a desktop.
#[cfg(windows)]
fn windows_battery() -> Option<latexo_core::Battery> {
    use starship_battery::State;
    use starship_battery::units::power::watt;
    use starship_battery::units::ratio::ratio;

    let manager = starship_battery::Manager::new().ok()?;
    let battery = manager.batteries().ok()?.flatten().next()?;
    let watts = battery.energy_rate().get::<watt>();
    let state = battery.state();
    let watts = match state {
        State::Discharging => -watts.abs(),
        _ => watts.abs(),
    };
    Some(latexo_core::Battery {
        charge: battery.state_of_charge().get::<ratio>().clamp(0.0, 1.0),
        watts: watts.is_finite().then_some(watts),
        on_ac: !matches!(state, State::Discharging),
    })
}

/// No battery reader besides Linux and Windows.
#[cfg(not(windows))]
fn windows_battery() -> Option<latexo_core::Battery> {
    None
}

/// What the platform can read, for the "Sensors" section of Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// Temperature sensors were found.
    pub temperatures: bool,
    /// Fans were found.
    pub fans: bool,
    /// The processor package power can be read (Linux needs root for it).
    pub package_power: Option<bool>,
    /// A graphics card with readable usage was found.
    pub gpu: bool,
    /// A battery was found.
    pub battery: bool,
}

/// What is left to open after [`Sampler::new`], in the order [`Sampler::open_next`] opens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The temperature sensors, the fans and the power.
    Sensors,
    /// The process list.
    Processes,
    /// The graphics cards, the slowest to open.
    Gpu,
}

/// What the app needs read, besides the CPU and the memory, which every sample has. A part that
/// is not wanted costs nothing and is left out of the sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wants {
    /// The shortest time between two readings of the processes, in seconds: 0 reads them on every
    /// sample. They are the most expensive part.
    pub processes_every: f64,
    /// The graphics cards.
    pub gpu: bool,
    /// The busy share of each GPU engine (Linux), which looks at every open file.
    pub gpu_engines: bool,
    /// The disks.
    pub disk: bool,
    /// The network.
    pub network: bool,
    /// The temperatures and the fans.
    pub sensors: bool,
    /// The power and the battery.
    pub power: bool,
}

impl Wants {
    /// Whether a sample needs `part` open.
    pub fn needs(self, part: Part) -> bool {
        match part {
            Part::Sensors => self.sensors || self.power,
            Part::Processes => true,
            Part::Gpu => self.gpu,
        }
    }
}

impl Default for Wants {
    fn default() -> Self {
        Self {
            processes_every: 0.0,
            gpu: true,
            gpu_engines: false,
            disk: true,
            network: true,
            sensors: true,
            power: true,
        }
    }
}

/// The platform handles and the counters of the previous call.
pub struct Sampler {
    system: System,
    disks: Option<Disks>,
    networks: Option<Networks>,
    components: Option<Components>,
    gpus: Option<Gpus>,
    users: Option<Users>,
    user_names: HashMap<Uid, String>,
    own_user: Option<Uid>,
    started: Instant,
    last: Option<Instant>,
    sys: PathBuf,
    proc: PathBuf,
    cpu_times: linux::CpuTimes,
    package_power: Option<linux::PackagePower>,
    core_ids: Vec<Option<u32>>,
    disk_read_total: u64,
    disk_written_total: u64,
    samples: u64,
    process_refreshes: u64,
    last_processes: Option<Instant>,
    cached_processes: Arc<Vec<ProcessInfo>>,
    cpu_times_ms: HashMap<u32, u64>,
    gpu_engines: linux::GpuEngines,
    net_received_session: u64,
    net_sent_session: u64,
    pending: VecDeque<Part>,
}

impl Sampler {
    /// Opens what is quick to open: the CPU, the memory, the disks and the network, and takes the
    /// first readings the first [`Sampler::sample`] compares against. The rest
    /// ([`Part`]) is left out of the samples until [`Sampler::open_next`] opens it. Fails only
    /// when the system information cannot be read at all; a missing part is left out of every
    /// sample instead.
    pub fn new() -> Result<Self, sysinfo::Error> {
        let system = System::new_with_specifics(
            RefreshKind::nothing()
                .with_cpu(CpuRefreshKind::everything())
                .with_memory(MemoryRefreshKind::everything()),
        )?;
        let now = Instant::now();
        let mut sampler = Self {
            disks: optional(
                "disks",
                Disks::new_with_refreshed_list_specifics(
                    DiskRefreshKind::nothing().with_storage().with_io_usage(),
                ),
            ),
            networks: optional("networks", Networks::new_with_refreshed_list()),
            components: None,
            gpus: None,
            system,
            users: None,
            user_names: HashMap::new(),
            own_user: None,
            started: now,
            last: Some(now),
            sys: PathBuf::from("/sys"),
            proc: PathBuf::from("/proc"),
            cpu_times: linux::CpuTimes::default(),
            package_power: None,
            core_ids: Vec::new(),
            disk_read_total: 0,
            disk_written_total: 0,
            samples: 0,
            process_refreshes: 0,
            last_processes: None,
            cached_processes: Arc::default(),
            cpu_times_ms: HashMap::new(),
            gpu_engines: linux::GpuEngines::default(),
            net_received_session: 0,
            net_sent_session: 0,
            pending: VecDeque::from([Part::Sensors, Part::Processes, Part::Gpu]),
        };
        if cfg!(target_os = "linux") {
            sampler.cpu_times.read(&sampler.proc.clone());
        }
        Ok(sampler)
    }

    /// Opens the next part that `wants` needs, and returns it. `None` once they all are open.
    pub fn open_next(&mut self, wants: Wants) -> Option<Part> {
        let next = self.pending.iter().position(|part| wants.needs(*part))?;
        let part = self.pending.remove(next)?;
        match part {
            Part::Sensors => {
                self.components = optional("sensors", Components::new_with_refreshed_list());
                if cfg!(target_os = "linux") {
                    self.package_power = linux::PackagePower::new(&self.sys);
                    if let Some(power) = self.package_power.as_mut() {
                        power.watts();
                    }
                    self.core_ids = linux::core_ids(&self.sys, self.system.cpus().len());
                }
            }
            Part::Processes => {
                self.users = optional("users", Users::new_with_refreshed_list());
                self.user_names = user_names(self.users.as_ref());
                self.refresh_processes();
                self.cpu_times_ms = self.process_times();
                self.last_processes = Some(Instant::now());
                self.own_user = sysinfo::get_current_pid()
                    .ok()
                    .and_then(|pid| self.system.process(pid)?.user_id().cloned());
            }
            Part::Gpu => self.gpus = optional("GPUs", Gpus::new_with_refreshed_list()),
        }
        Some(part)
    }

    /// Whether everything `wants` needs is open.
    pub fn is_open(&self, wants: Wants) -> bool {
        !self.pending.iter().any(|part| wants.needs(*part))
    }

    /// Whether `part` is not open yet, so the app can tell "looking for it" from "not there".
    pub fn is_pending(&self, part: Part) -> bool {
        self.pending.contains(&part)
    }

    /// The machine: model, OS, cores and memory.
    pub fn system_info(&self) -> SystemInfo {
        let cpu_brand = self
            .system
            .cpus()
            .first()
            .map(|cpu| cpu.brand().trim().to_string())
            .unwrap_or_default();
        SystemInfo {
            host_name: System::host_name().ok(),
            os_name: System::long_os_version()
                .or_else(|_| System::name())
                .unwrap_or_default(),
            os_version: System::kernel_version().unwrap_or_default(),
            cpu_brand,
            physical_cores: System::physical_core_count().ok(),
            logical_cores: self.system.cpus().len(),
            memory_total: self.system.total_memory(),
        }
    }

    /// What this machine and this user can read.
    pub fn capabilities(&self, sample: &Sample) -> Capabilities {
        Capabilities {
            temperatures: !sample.sensors.is_empty(),
            fans: !sample.fans.is_empty(),
            package_power: self
                .package_power
                .as_ref()
                .map(linux::PackagePower::readable),
            gpu: sample.gpus.iter().any(|gpu| gpu.usage.is_some()),
            battery: sample.power.battery.is_some(),
        }
    }

    /// Refreshes the processes. The threads of each process (a third of the cost on Linux, where
    /// sysinfo lists every thread) only every [`THREADS_EVERY`] refreshes.
    fn refresh_processes(&mut self) {
        let kind = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_disk_usage()
            .with_gpu_usage()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_user(UpdateKind::OnlyIfNotSet);
        let kind = if self.process_refreshes.is_multiple_of(THREADS_EVERY) {
            kind.with_tasks()
        } else {
            kind
        };
        self.process_refreshes += 1;
        self.system
            .refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    }

    /// Refreshes the temperature sensors. Each one is read on its own, without listing the
    /// devices again; the slow ones (an NVMe drive answers in about 2 ms, an ACPI zone or a
    /// laptop's embedded controller in 0.5 to 2 ms) only every [`SLOW_SENSORS_EVERY`] samples.
    /// The list itself is read again every [`SENSOR_LIST_EVERY`] samples, for a drive plugged in.
    fn refresh_sensors(&mut self) {
        let Some(components) = self.components.as_mut() else {
            return;
        };
        if self.samples.is_multiple_of(SENSOR_LIST_EVERY) {
            components.refresh(true);
            return;
        }
        let slow_turn = self.samples.is_multiple_of(SLOW_SENSORS_EVERY);
        for component in components.iter_mut() {
            if slow_turn || !classify::is_slow(component.label()) {
                component.refresh();
            }
        }
    }

    /// Reads what is open and wanted once. The rates cover the time since the previous call. The
    /// process list is read as often as [`Wants::processes_every`] asks, and the previous one is
    /// repeated in between.
    pub fn sample(&mut self, wants: Wants) -> Sample {
        let now = Instant::now();
        let secs = self
            .last
            .replace(now)
            .map_or(1.0, |last| now.duration_since(last).as_secs_f64())
            .max(0.001);
        let read_processes = !self.is_pending(Part::Processes)
            && self.last_processes.is_none_or(|last| {
                now.duration_since(last).as_secs_f64() + PROCESSES_EARLY >= wants.processes_every
            });
        self.samples += 1;

        self.system
            .refresh_cpu_specifics(CpuRefreshKind::everything());
        self.system.refresh_memory();
        if let Some(disks) = self.disks.as_mut().filter(|_| wants.disk) {
            disks.refresh_specifics(
                true,
                DiskRefreshKind::nothing().with_storage().with_io_usage(),
            );
        }
        if let Some(networks) = self.networks.as_mut().filter(|_| wants.network) {
            networks.refresh(true);
        }
        if wants.sensors {
            self.refresh_sensors();
        }
        if let Some(gpus) = self.gpus.as_mut().filter(|_| wants.gpu) {
            gpus.refresh(true);
        }
        if read_processes {
            self.refresh_processes();
            let process_secs = self
                .last_processes
                .replace(now)
                .map_or(secs, |last| now.duration_since(last).as_secs_f64())
                .max(0.001);
            self.cached_processes = Arc::new(self.processes(process_secs));
        }
        let (sensors, core_temps) = if wants.sensors {
            self.sensors()
        } else {
            Default::default()
        };
        let gpus = if wants.gpu {
            self.gpus(&sensors, wants.gpu_engines)
        } else {
            Vec::new()
        };
        Sample {
            elapsed_secs: now.duration_since(self.started).as_secs_f64(),
            uptime_secs: System::uptime().unwrap_or(0),
            cpu: self.cpu(&core_temps),
            memory: self.memory(),
            disk_io: wants.disk.then(|| self.disk_io(secs)),
            volumes: if wants.disk {
                self.volumes()
            } else {
                Vec::new()
            },
            network: wants.network.then(|| self.network(secs)),
            sensors,
            fans: if wants.sensors && cfg!(target_os = "linux") && !self.is_pending(Part::Sensors) {
                linux::read_fans(&self.sys)
            } else {
                Vec::new()
            },
            power: if wants.power {
                self.power(&gpus)
            } else {
                PowerSample::default()
            },
            gpus,
            processes: self.cached_processes.clone(),
            processes_read: read_processes,
        }
    }

    fn cpu(&mut self, core_temps: &HashMap<u32, f32>) -> CpuSample {
        // sysinfo does not measure over less than 200 ms, too long for the first sample.
        let measured = if cfg!(target_os = "linux") {
            self.cpu_times.read(&self.proc)
        } else {
            None
        };
        let cores = self
            .system
            .cpus()
            .iter()
            .enumerate()
            .map(|(index, cpu)| CoreSample {
                usage: measured
                    .as_ref()
                    .and_then(|measured| measured.cores.get(&index).copied())
                    .unwrap_or_else(|| cpu.usage() / 100.0)
                    .clamp(0.0, 1.0),
                frequency_mhz: cpu.frequency(),
                temperature: self
                    .core_ids
                    .get(index)
                    .copied()
                    .flatten()
                    .and_then(|id| core_temps.get(&id).copied()),
            })
            .collect();
        CpuSample {
            usage: measured
                .as_ref()
                .map_or(self.system.global_cpu_usage() / 100.0, |measured| {
                    measured.user + measured.system
                })
                .clamp(0.0, 1.0),
            user: measured.as_ref().map(|measured| measured.user),
            system: measured.as_ref().map(|measured| measured.system),
            cores,
            load_average: cfg!(unix)
                .then(|| System::load_average().ok())
                .flatten()
                .map(|load| [load.one, load.five, load.fifteen]),
        }
    }

    fn memory(&self) -> MemorySample {
        let total = self.system.total_memory();
        let available = self.system.available_memory();
        MemorySample {
            total,
            used: total.saturating_sub(available),
            available,
            free: self.system.free_memory(),
            swap_total: self.system.total_swap(),
            swap_used: self.system.used_swap(),
        }
    }

    /// Disk throughput, each device counted once (btrfs mounts one device many times).
    fn disk_io(&mut self, secs: f64) -> DiskIo {
        let mut seen = HashSet::new();
        let (mut read, mut written) = (0u64, 0u64);
        let mut devices = Vec::new();
        for disk in self.disks.iter().flat_map(|disks| disks.iter()) {
            if !seen.insert(disk.name().to_os_string()) {
                continue;
            }
            let usage = disk.usage();
            devices.push(Device {
                name: device_name(&disk.name().to_string_lossy()),
                read_per_sec: usage.read_bytes as f64 / secs,
                write_per_sec: usage.written_bytes as f64 / secs,
            });
            read += usage.read_bytes;
            written += usage.written_bytes;
        }
        devices.sort_by(|a, b| a.name.cmp(&b.name));
        self.disk_read_total += read;
        self.disk_written_total += written;
        DiskIo {
            read_per_sec: read as f64 / secs,
            write_per_sec: written as f64 / secs,
            read_total: self.disk_read_total,
            written_total: self.disk_written_total,
            devices,
        }
    }

    /// The volumes, each device once under its shortest mount point.
    fn volumes(&self) -> Vec<Volume> {
        let mut by_device: HashMap<String, Volume> = HashMap::new();
        for disk in self.disks.iter().flat_map(|disks| disks.iter()) {
            let device = disk.name().to_string_lossy().to_string();
            let mount_point = disk.mount_point().to_string_lossy().to_string();
            let volume = Volume {
                mount_point,
                name: device.clone(),
                file_system: disk.file_system().to_string_lossy().to_string(),
                total: disk.total_space(),
                available: disk.available_space(),
                removable: disk.is_removable(),
            };
            if volume.total == 0 {
                continue;
            }
            match by_device.get(&device) {
                Some(kept) if kept.mount_point.len() <= volume.mount_point.len() => {}
                _ => {
                    by_device.insert(device, volume);
                }
            }
        }
        let mut volumes: Vec<Volume> = by_device.into_values().collect();
        volumes.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
        volumes
    }

    fn network(&mut self, secs: f64) -> NetworkSample {
        let mut interfaces: Vec<Interface> = self
            .networks
            .iter()
            .flat_map(|networks| networks.iter())
            .filter(|(name, _)| !is_loopback(&name.to_string_lossy()))
            .map(|(name, data)| {
                let address = data
                    .ip_networks()
                    .iter()
                    .map(|network| network.addr)
                    .find(|addr| addr.is_ipv4())
                    .or_else(|| data.ip_networks().first().map(|network| network.addr))
                    .map(|addr| addr.to_string());
                let mac = data.mac_address();
                Interface {
                    name: name.to_string_lossy().to_string(),
                    received_per_sec: data.received() as f64 / secs,
                    sent_per_sec: data.transmitted() as f64 / secs,
                    received_total: data.total_received(),
                    sent_total: data.total_transmitted(),
                    address,
                    mac: (!mac.is_unspecified()).then(|| mac.to_string()),
                }
            })
            .collect();
        interfaces.sort_by(|a, b| a.name.cmp(&b.name));
        let received: f64 = interfaces.iter().map(|i| i.received_per_sec).sum();
        let sent: f64 = interfaces.iter().map(|i| i.sent_per_sec).sum();
        self.net_received_session += (received * secs) as u64;
        self.net_sent_session += (sent * secs) as u64;
        NetworkSample {
            received_per_sec: received,
            sent_per_sec: sent,
            received_session: self.net_received_session,
            sent_session: self.net_sent_session,
            interfaces,
        }
    }

    /// The sensors, and the temperature of each physical core by its id (Linux `coretemp`).
    fn sensors(&self) -> (Vec<Sensor>, HashMap<u32, f32>) {
        let mut core_temps = HashMap::new();
        let mut sensors: Vec<Sensor> = self
            .components
            .iter()
            .flat_map(|components| components.iter())
            .filter_map(|component| {
                let celsius = component.temperature()?;
                if !celsius.is_finite() || celsius <= -40.0 {
                    return None;
                }
                let label = component.label().to_string();
                if let Some(id) = classify::core_id(&label) {
                    core_temps.insert(id, celsius);
                }
                Some(Sensor {
                    kind: Some(classify::sensor_kind(&label)),
                    critical: component.critical().filter(|c| c.is_finite() && *c > 0.0),
                    label,
                    celsius,
                })
            })
            .collect();
        sensors.sort_by(|a, b| a.kind.cmp(&b.kind).then(natural_cmp(&a.label, &b.label)));
        (sensors, core_temps)
    }

    fn gpus(&mut self, sensors: &[Sensor], engines: bool) -> Vec<GpuSample> {
        let Some(gpus) = self.gpus.as_ref() else {
            return Vec::new();
        };
        let engines: Vec<GpuEngine> = if engines && cfg!(target_os = "linux") {
            let shares = self.gpu_engines.read(&self.proc);
            shares
                .into_iter()
                .map(|(name, usage)| GpuEngine { name, usage })
                .collect()
        } else {
            self.gpu_engines.reset();
            Vec::new()
        };
        let single = gpus.len() == 1;
        let temperature = sensors
            .iter()
            .filter(|sensor| single && sensor.kind == Some(SensorKind::Gpu))
            .map(|sensor| sensor.celsius)
            .max_by(f32::total_cmp);
        // Without a reading of the device (Intel on Linux), the busy share of every process using
        // it added up: the user's processes only, which is where the work of a desktop is. `None`
        // when no process reports it either.
        let added_up = self
            .system
            .processes()
            .values()
            // Threads share their process's GPU files and would count it once per thread.
            .filter(|process| process.thread_kind().is_none())
            .filter_map(|process| process.gpu_usage())
            .reduce(|a, b| a + b)
            .filter(|_| single);
        gpus.iter()
            .map(|gpu| {
                let name = match (gpu.vendor(), gpu.model()) {
                    (_, Some(model)) if !model.is_empty() => gpu_name(model),
                    (Some(vendor), _) => vendor.to_string(),
                    _ => "GPU".to_string(),
                };
                let usage = gpu
                    .usage()
                    .or(added_up)
                    .map(|usage| (usage / 100.0).clamp(0.0, 1.0));
                GpuSample {
                    name,
                    usage,
                    engines: if single { engines.clone() } else { Vec::new() },
                    memory_used: gpu.used_memory(),
                    memory_total: gpu.total_memory(),
                    temperature,
                    power: None,
                    frequency_mhz: None,
                }
            })
            .collect()
    }

    fn power(&mut self, gpus: &[GpuSample]) -> PowerSample {
        let gpu: Option<f32> = gpus.iter().filter_map(|gpu| gpu.power).reduce(|a, b| a + b);
        if !cfg!(target_os = "linux") {
            return PowerSample {
                gpu,
                battery: windows_battery(),
                ..PowerSample::default()
            };
        }
        PowerSample {
            cpu_package: self
                .package_power
                .as_mut()
                .and_then(linux::PackagePower::watts),
            gpu,
            battery: linux::read_battery(&self.sys),
        }
    }

    /// The CPU time of every process, in milliseconds.
    fn process_times(&self) -> HashMap<u32, u64> {
        self.system
            .processes()
            .values()
            .filter(|process| process.thread_kind().is_none())
            .map(|process| (process.pid().as_u32(), process.accumulated_cpu_time()))
            .collect()
    }

    fn processes(&mut self, secs: f64) -> Vec<ProcessInfo> {
        let mut unknown_user = false;
        let list: Vec<ProcessInfo> = self
            .system
            .processes()
            .values()
            // Linux lists threads as processes too; they belong to their process.
            .filter(|process| process.thread_kind().is_none())
            .map(|process| {
                let user = process.user_id().and_then(|uid| {
                    let name = self.user_names.get(uid).cloned();
                    unknown_user |= name.is_none();
                    name
                });
                let disk = process.disk_usage();
                ProcessInfo {
                    pid: process.pid().as_u32(),
                    parent: process.parent().map(Pid::as_u32),
                    name: process_name(process),
                    user,
                    cpu_percent: process_cpu(
                        self.cpu_times_ms.get(&process.pid().as_u32()).copied(),
                        process.accumulated_cpu_time(),
                        secs,
                    )
                    .unwrap_or_else(|| process.cpu_usage()),
                    memory: process.memory(),
                    threads: process.tasks().map(|tasks| tasks.len().max(1) as u32),
                    disk_read_per_sec: disk.read_bytes as f64 / secs,
                    disk_write_per_sec: disk.written_bytes as f64 / secs,
                    gpu: process.gpu_usage().map(|usage| usage / 100.0),
                    own: self.own_user.is_some() && process.user_id() == self.own_user.as_ref(),
                }
            })
            .collect();
        self.cpu_times_ms = self.process_times();
        if unknown_user && let Some(users) = self.users.as_mut() {
            users.refresh();
            self.user_names = user_names(Some(users));
        }
        list
    }
}

/// A part of the system information, `None` (logged) when the platform cannot read it.
fn optional<T>(what: &str, result: Result<T, sysinfo::Error>) -> Option<T> {
    result
        .map_err(|error| log::warn!("could not read the {what}: {error}"))
        .ok()
}

fn user_names(users: Option<&Users>) -> HashMap<Uid, String> {
    users
        .iter()
        .flat_map(|users| users.iter())
        .map(|user| (user.id().clone(), user.name().to_string()))
        .collect()
}

/// The CPU of a process in percent of one logical processor, from its CPU time (milliseconds)
/// now and at the previous refresh `secs` seconds ago. sysinfo's own figure divides by the time
/// since the last refresh of the whole CPU, which is wrong when the processes are not read on
/// every sample. `None` for a process seen for the first time.
fn process_cpu(before_ms: Option<u64>, now_ms: u64, secs: f64) -> Option<f32> {
    let before = before_ms?;
    let busy = now_ms.saturating_sub(before) as f64 / 1000.0;
    Some((busy / secs * 100.0) as f32)
}

/// The name of a process. Linux cuts the name it reports at 15 characters (`systemd-timesyn`):
/// when the executable's file name starts with that name, it is the full one.
fn process_name(process: &sysinfo::Process) -> String {
    let name = process.name().to_string_lossy();
    full_name(
        &name,
        process
            .exe()
            .and_then(|exe| exe.file_name())
            .map(|f| f.to_string_lossy())
            .as_deref(),
    )
}

fn full_name(name: &str, exe: Option<&str>) -> String {
    match exe {
        Some(exe) if name.len() >= 15 && exe.len() > name.len() && exe.starts_with(name) => {
            exe.to_string()
        }
        _ => name.to_string(),
    }
}

/// Compares labels with their numbers as numbers: `Core 4` before `Core 10`.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn split(text: &str) -> (&str, Option<u64>) {
        let digits = text.len() - text.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        let (head, tail) = text.split_at(text.len() - digits);
        (head, tail.parse().ok())
    }
    let (a_head, a_number) = split(a);
    let (b_head, b_number) = split(b);
    a_head
        .cmp(b_head)
        .then(a_number.cmp(&b_number))
        .then(a.cmp(b))
}

/// The name a graphics card is sold with, which the PCI list puts in brackets after the chip's:
/// `Alder Lake-UP3 GT2 [Iris Xe Graphics]`.
fn gpu_name(model: &str) -> String {
    model
        .split_once('[')
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(name, _)| name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or(model)
        .to_string()
}

/// The name of a disk without its folder: `/dev/nvme0n1p2` is `nvme0n1p2`.
fn device_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .to_string()
}

fn is_loopback(name: &str) -> bool {
    name == "lo" || name.starts_with("Loopback")
}

/// Why a process could not be ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KillError {
    /// It is gone already.
    NotFound,
    /// The OS refused (another user's process, a protected one).
    Denied,
}

/// Ends the processes in `pids`, in order: a polite request first where the OS has one (`SIGTERM`
/// on Linux), the hard way on Windows. Returns the first error, after trying every PID.
pub fn end_processes(pids: &[u32]) -> Result<(), KillError> {
    let targets: Vec<Pid> = pids.iter().map(|pid| Pid::from_u32(*pid)).collect();
    let Ok(mut system) = System::new() else {
        return Err(KillError::NotFound);
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&targets),
        false,
        ProcessRefreshKind::nothing(),
    );
    let mut result = Ok(());
    for pid in targets {
        let Some(process) = system.process(pid) else {
            result = result.and(Err(KillError::NotFound));
            continue;
        };
        let ended = process
            .kill_with(sysinfo::Signal::Term)
            .unwrap_or_else(|| process.kill());
        log::info!(
            "ending process {}: {}",
            pid.as_u32(),
            if ended { "sent" } else { "refused" }
        );
        if !ended {
            result = result.and(Err(KillError::Denied));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_name_takes_the_executable_name() {
        assert_eq!(
            full_name("systemd-timesyn", Some("systemd-timesyncd")),
            "systemd-timesyncd"
        );
        assert_eq!(full_name("bash", Some("bash")), "bash");
        assert_eq!(full_name("Web Content", Some("firefox")), "Web Content");
    }

    #[test]
    fn labels_sort_with_their_numbers() {
        let mut labels = vec!["Core 10", "Core 4", "Composite", "Core 0"];
        labels.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(labels, vec!["Composite", "Core 0", "Core 4", "Core 10"]);
    }

    #[test]
    fn process_cpu_is_cpu_time_over_wall_time() {
        assert_eq!(process_cpu(None, 500, 1.0), None);
        assert_eq!(process_cpu(Some(1000), 3000, 2.0), Some(100.0));
        assert_eq!(process_cpu(Some(1000), 1250, 1.0), Some(25.0));
    }

    #[test]
    fn graphics_cards_have_the_name_they_are_sold_with() {
        assert_eq!(
            gpu_name("Alder Lake-UP3 GT2 [Iris Xe Graphics]"),
            "Iris Xe Graphics"
        );
        assert_eq!(gpu_name("GeForce RTX 5070"), "GeForce RTX 5070");
    }

    #[test]
    fn disks_are_named_without_their_folder() {
        assert_eq!(device_name("/dev/nvme0n1p2"), "nvme0n1p2");
        assert_eq!(device_name("C:\\"), "C:");
    }

    #[test]
    fn loopback_interfaces_are_left_out() {
        assert!(is_loopback("lo"));
        assert!(is_loopback("Loopback Pseudo-Interface 1"));
        assert!(!is_loopback("eth0"));
    }

    #[test]
    fn sensor_kinds_are_ordered_cpu_first() {
        use latexo_core::SensorKind;
        assert!(SensorKind::CpuPackage < SensorKind::Gpu);
        assert!(SensorKind::Storage < SensorKind::Other);
    }
}
