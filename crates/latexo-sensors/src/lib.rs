//! Reads the machine for Latexo. A [`Sampler`] keeps the platform handles and the previous
//! counters between calls, and [`Sampler::sample`] returns one [`latexo_core::Sample`]: rates are
//! per second over the time since the previous call. No `gpui`: the app calls it on a background
//! thread once per interval.
//!
//! sysinfo covers what Linux and Windows share (CPU, memory, disks, networks, processes,
//! temperature sensors and GPUs). On Linux the [`linux`] readers add the fans, the user and kernel split and the temperature of each core.

pub mod classify;
pub mod connections;
pub mod control;
pub mod files;
pub mod hardware;
pub mod linux;
#[cfg(target_os = "linux")]
mod power;
#[cfg(target_os = "linux")]
mod sockets;
pub mod threads;
#[cfg(target_os = "linux")]
mod traffic;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use latexo_core::process::ProcessInfo;
use latexo_core::traffic::{Rate, Traffic};
use latexo_core::{
    CoreSample, CpuSample, Device, DiskIo, GpuEngine, GpuSample, Interface, MemorySample,
    NetworkSample, Sample, Sensor, SensorKind, SystemInfo, Volume,
};
use sysinfo::{
    Components, CpuRefreshKind, DiskRefreshKind, Disks, Gpus, MemoryRefreshKind, Networks, Pid,
    ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, RefreshKind, System, Uid, UpdateKind,
    Users,
};

/// How often the slow temperature sensors are read, in samples.
const SLOW_SENSORS_EVERY: u64 = 5;
/// How often the list of temperature sensors is read again, in samples.
const SENSOR_LIST_EVERY: u64 = 60;
/// How much earlier than asked the processes may be read, in seconds, so a sample that comes a few
/// milliseconds early does not wait for the next one.
const PROCESSES_EARLY: f64 = 0.1;

/// Whether this platform tells what each program receives and sends.
pub const KNOWS_TRAFFIC: bool = cfg!(target_os = "linux");
/// Whether it tells the memory each process has in the disk.
pub const KNOWS_SWAP: bool = cfg!(target_os = "linux");
/// Whether it tells what keeps the programs waiting.
pub const KNOWS_PRESSURE: bool = cfg!(target_os = "linux");

/// What the platform can read, for the "Sensors" section of Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// Temperature sensors were found.
    pub temperatures: bool,
    /// Fans were found.
    pub fans: bool,
    /// A graphics card with readable usage was found.
    pub gpu: bool,
}

/// What is left to open after [`Sampler::new`], in the order [`Sampler::open_next`] opens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The temperature sensors and the fans.
    Sensors,
    /// The process list.
    Processes,
    /// The graphics cards, the slowest to open.
    Gpu,
}

/// What the view in sight needs read, besides what every sample has.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Wants {
    /// The shortest time between two readings of the processes, in seconds: 0 reads them on every
    /// sample. They are the most expensive part.
    pub processes_every: f64,
    /// The busy share of each GPU engine (Linux), which looks at every open file.
    pub gpu_engines: bool,
    /// The swap and the threads of every process (Linux), one more file for each of them.
    pub process_details: bool,
    /// The shortest time between two readings of what each program receives and sends (Linux), in
    /// seconds. They never stop, or the totals would miss what nobody was looking at.
    pub traffic_every: f64,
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
    run: PathBuf,
    hardware: hardware::Hardware,
    cpu_times: linux::CpuTimes,
    disk_times: linux::DiskTimes,
    core_ids: Vec<Option<u32>>,
    disk_read_total: u64,
    disk_written_total: u64,
    samples: u64,
    last_processes: Option<Instant>,
    cached_processes: Arc<Vec<ProcessInfo>>,
    cpu_times_ms: HashMap<u32, u64>,
    gpu_engines: linux::GpuEngines,
    net_received_session: u64,
    net_sent_session: u64,
    pending: VecDeque<Part>,
    #[cfg(target_os = "linux")]
    power: Option<power::PowerMeter>,
    #[cfg(target_os = "linux")]
    traffic_meter: traffic::Meter,
    traffic: Option<Arc<Traffic>>,
    last_traffic: Option<Instant>,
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
            run: PathBuf::from("/run"),
            hardware: hardware::Hardware::open(Path::new("/run")),
            cpu_times: linux::CpuTimes::default(),
            disk_times: linux::DiskTimes::default(),
            core_ids: Vec::new(),
            disk_read_total: 0,
            disk_written_total: 0,
            samples: 0,
            last_processes: None,
            cached_processes: Arc::default(),
            cpu_times_ms: HashMap::new(),
            gpu_engines: linux::GpuEngines::default(),
            net_received_session: 0,
            net_sent_session: 0,
            pending: VecDeque::from([Part::Sensors, Part::Processes, Part::Gpu]),
            #[cfg(target_os = "linux")]
            power: None,
            #[cfg(target_os = "linux")]
            traffic_meter: traffic::Meter::default(),
            traffic: None,
            last_traffic: None,
        };
        if cfg!(target_os = "linux") {
            sampler.cpu_times.read(&sampler.proc);
            sampler.disk_times.read(&sampler.proc, 1.0);
        }
        Ok(sampler)
    }

    /// Opens the next part, and returns it. `None` once they all are open.
    pub fn open_next(&mut self) -> Option<Part> {
        let part = self.pending.pop_front()?;
        match part {
            Part::Sensors => {
                self.components = optional("sensors", Components::new_with_refreshed_list());
                if cfg!(target_os = "linux") {
                    self.core_ids = linux::core_ids(&self.sys, self.system.cpus().len());
                }
                #[cfg(target_os = "linux")]
                {
                    self.power = power::PowerMeter::open();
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

    /// Whether every part is open.
    pub fn is_open(&self) -> bool {
        self.pending.is_empty()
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
            gpu: sample.gpus.iter().any(|gpu| gpu.usage.is_some()),
        }
    }

    /// Refreshes the processes, without their threads: a third of the cost on Linux.
    fn refresh_processes(&mut self) {
        let kind = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_disk_usage()
            .with_gpu_usage()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_user(UpdateKind::OnlyIfNotSet);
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

    /// Reads what is open once. The rates cover the time since the previous call. The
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
        if let Some(disks) = self.disks.as_mut() {
            disks.refresh_specifics(
                true,
                DiskRefreshKind::nothing().with_storage().with_io_usage(),
            );
        }
        if let Some(networks) = self.networks.as_mut() {
            networks.refresh(true);
        }
        let devices: Vec<String> = self
            .disks
            .iter()
            .flat_map(|disks| disks.iter())
            .map(device_path)
            .collect();
        self.hardware.refresh(&self.sys, &self.run, &devices);
        self.refresh_sensors();
        if let Some(gpus) = self.gpus.as_mut() {
            gpus.refresh(true);
        }
        self.refresh_traffic(now, wants.traffic_every);
        if read_processes {
            self.refresh_processes();
            let process_secs = self
                .last_processes
                .replace(now)
                .map_or(secs, |last| now.duration_since(last).as_secs_f64())
                .max(0.001);
            self.cached_processes = Arc::new(self.processes(process_secs, wants.process_details));
        }
        let (sensors, core_temps) = self.sensors();
        let (cpu_power, graphics_power) = self.power();
        let mut cpu = self.cpu(&core_temps);
        cpu.power = cpu_power;
        let gpus = self.gpus(&sensors, wants.gpu_engines, graphics_power);
        Sample {
            elapsed_secs: now.duration_since(self.started).as_secs_f64(),
            uptime_secs: System::uptime().unwrap_or(0),
            cpu,
            memory: self.memory(),
            modules: self.hardware.modules().cloned(),
            disk_io: Some(self.disk_io(secs)),
            volumes: self.volumes(),
            network: Some(self.network(secs)),
            pressure: cfg!(target_os = "linux")
                .then(|| linux::read_pressure(&self.proc))
                .flatten(),
            traffic: self.traffic.clone(),
            sensors,
            fans: if cfg!(target_os = "linux") && !self.is_pending(Part::Sensors) {
                linux::read_fans(&self.sys)
            } else {
                Vec::new()
            },
            gpus,
            processes: self.cached_processes.clone(),
            processes_read: read_processes,
        }
    }

    /// Reads what each program receives and sends, when it is time to. The programs are known by
    /// the previous list of processes, so it waits for the first one.
    #[cfg(target_os = "linux")]
    fn refresh_traffic(&mut self, now: Instant, every: f64) {
        let since = self
            .last_traffic
            .map(|last| now.duration_since(last).as_secs_f64());
        if self.cached_processes.is_empty()
            || since.is_some_and(|since| since + PROCESSES_EARLY < every)
        {
            return;
        }
        self.last_traffic = Some(now);
        let secs = since.unwrap_or(1.0).max(0.001);
        self.traffic = self
            .traffic_meter
            .read(&self.proc, &self.cached_processes, secs)
            .map(Arc::new);
    }

    #[cfg(not(target_os = "linux"))]
    fn refresh_traffic(&mut self, now: Instant, _: f64) {
        self.last_traffic = Some(now);
    }

    /// What a process receives and sends, `None` when nobody tells.
    #[cfg(target_os = "linux")]
    fn rate(&self, process: &ProcessInfo) -> Option<Rate> {
        let read = self.traffic.as_ref()?.processes.get(&process.pid).copied();
        read.or_else(|| self.traffic_meter.knows(process).then(Rate::default))
    }

    #[cfg(not(target_os = "linux"))]
    fn rate(&self, _: &ProcessInfo) -> Option<Rate> {
        None
    }

    /// The watts of the processor and of the graphics inside of it.
    #[cfg(target_os = "linux")]
    fn power(&mut self) -> (Option<f32>, Option<f32>) {
        let Some(meter) = self.power.as_mut() else {
            return (None, None);
        };
        if let Some(power) = meter.read() {
            return (power.processor, power.graphics);
        }
        log::warn!("the program that reads the power ended");
        self.power = None;
        (None, None)
    }

    #[cfg(not(target_os = "linux"))]
    fn power(&mut self) -> (Option<f32>, Option<f32>) {
        (None, None)
    }

    /// The watts of a graphics card: its own reading, or the one of the processor it is part of.
    #[cfg(target_os = "linux")]
    fn gpu_power(&self, gpu: &sysinfo::Gpu, inside: Option<f32>) -> Option<f32> {
        let pci = gpu.pci();
        // The graphics of an Intel processor are always on the first bus, a card never is.
        let integrated = pci.bus == 0 && gpu.vendor().is_some_and(|name| name.contains("Intel"));
        power::card(&self.sys, &pci.to_string()).or(inside.filter(|_| integrated))
    }

    #[cfg(not(target_os = "linux"))]
    fn gpu_power(&self, _: &sysinfo::Gpu, _: Option<f32>) -> Option<f32> {
        None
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
                core_id: self.core_ids.get(index).copied().flatten(),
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
            power: None,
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
        let busy = if cfg!(target_os = "linux") {
            self.disk_times.read(&self.proc, secs)
        } else {
            HashMap::new()
        };
        for disk in self.disks.iter().flat_map(|disks| disks.iter()) {
            let path = device_path(disk);
            if !seen.insert(path.clone()) {
                continue;
            }
            let usage = disk.usage();
            devices.push(Device {
                name: device_name(&path),
                read_per_sec: usage.read_bytes as f64 / secs,
                write_per_sec: usage.written_bytes as f64 / secs,
                busy: (!busy.is_empty())
                    .then(|| linux::kernel_name(&path))
                    .flatten()
                    .and_then(|name| busy.get(&name).copied()),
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
            let device = device_path(disk);
            let mount_point = disk.mount_point().to_string_lossy().to_string();
            let volume = Volume {
                mount_point,
                name: disk.name().to_string_lossy().to_string(),
                device: device_name(&device),
                file_system: disk.file_system().to_string_lossy().to_string(),
                total: disk.total_space(),
                available: disk.available_space(),
                drive: self.hardware.drive(&device),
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
                Interface {
                    name: name.to_string_lossy().to_string(),
                    received_per_sec: data.received() as f64 / secs,
                    sent_per_sec: data.transmitted() as f64 / secs,
                    received_total: data.total_received(),
                    sent_total: data.total_transmitted(),
                    address,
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

    fn gpus(&mut self, sensors: &[Sensor], engines: bool, inside: Option<f32>) -> Vec<GpuSample> {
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
                // A driver that does not tell its memory answers zero.
                let known = gpu.total_memory() != Some(0);
                GpuSample {
                    name,
                    usage,
                    engines: if single { engines.clone() } else { Vec::new() },
                    memory_used: gpu.used_memory().filter(|_| known),
                    memory_total: gpu.total_memory().filter(|_| known),
                    temperature,
                    power: self.gpu_power(gpu, inside),
                    frequency_mhz: None,
                }
            })
            .collect()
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

    fn processes(&mut self, secs: f64, details: bool) -> Vec<ProcessInfo> {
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
                let (swap, threads) = match details && cfg!(target_os = "linux") {
                    true => linux::swap_and_threads(&self.proc, process.pid().as_u32()),
                    false => (None, None),
                };
                let mut info = ProcessInfo {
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
                    disk_read_per_sec: disk.read_bytes as f64 / secs,
                    disk_write_per_sec: disk.written_bytes as f64 / secs,
                    gpu: process.gpu_usage().map(|usage| usage / 100.0),
                    own: self.own_user.is_some() && process.user_id() == self.own_user.as_ref(),
                    started: process.start_time(),
                    paused: process.status() == ProcessStatus::Stop,
                    command: command_line(process),
                    path: process.exe().map(|exe| exe.to_string_lossy().into()),
                    swap,
                    threads,
                    network: None,
                };
                info.network = self.rate(&info);
                info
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

/// What a process was opened with. It may hold passwords: it must never reach the log.
fn command_line(process: &sysinfo::Process) -> Option<Arc<str>> {
    let words: Vec<_> = process
        .cmd()
        .iter()
        .map(|word| word.to_string_lossy())
        .collect();
    let command = words.join(" ");
    let command = command.trim();
    (!command.is_empty()).then(|| command.into())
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

/// What tells a disk from the others: its device on Linux and its letter on Windows, where the
/// name is a label that is often empty or repeated.
fn device_path(disk: &sysinfo::Disk) -> String {
    let path = if cfg!(windows) {
        disk.mount_point().as_os_str()
    } else {
        disk.name()
    };
    path.to_string_lossy().to_string()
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
