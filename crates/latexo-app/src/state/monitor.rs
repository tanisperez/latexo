//! What the window shows, in plain Rust: the machine, the newest sample, the history of every
//! series, the energy account and the alerts that fired. The sampling task pushes one sample per
//! interval with [`Monitor::push`]; views only read.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use chrono::{Datelike, Local};
use latexo_core::alerts::{AlertEvent, AlertLog, Rule, Watcher};
use latexo_core::busiest::Busiest;
use latexo_core::energy::EnergyAccount;
use latexo_core::history::values_of;
use latexo_core::minutes::{self, Aggregator, MINUTE};
use latexo_core::tracks::Tracks;
use latexo_core::{History, Sample, SystemInfo};
use latexo_sensors::Capabilities;
use latexo_sensors::control::Priority;

use serde::Serialize;
use serde::de::DeserializeOwned;

use super::settings::{Priorities, config_dir};

/// The samples kept: one hour at the shortest interval (0.5 s).
pub const HISTORY_CAPACITY: usize = 7200;
/// The first samples, while the charts are as good as empty.
const STARTING_SAMPLES: u64 = 10;
/// The energy account file, in the config folder.
const ENERGY_FILE: &str = "energy.toml";
/// How often the energy account and the alerts are written, in samples.
const ACCOUNTS_SAVE_EVERY: u64 = 60;
/// The minute history file, in the config folder.
const MINUTES_FILE: &str = "history.tsv";
/// The file with the most active processes of each minute, in the config folder.
const BUSIEST_FILE: &str = "processes.tsv";
/// The readings of the most active processes kept in memory: an hour at one per second.
const BUSIEST_CAPACITY: usize = 3600;
/// How often the minute history is written, in minutes.
const MINUTES_SAVE_EVERY: u64 = 10;

/// The file of the alerts that fired, in the config folder.
const ALERTS_FILE: &str = "alerts.toml";

/// The parts of the machine that are not open yet, in the first moments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Opening {
    /// Looking for the graphics cards.
    pub gpu: bool,
    /// Reading the sensors for the first time.
    pub sensors: bool,
}

/// Everything the screens read.
#[derive(Debug, Default)]
pub struct Monitor {
    /// The machine, known after the sampler starts.
    pub info: Option<SystemInfo>,
    /// What this machine and user can read.
    pub capabilities: Option<Capabilities>,
    /// What is still opening.
    pub opening: Opening,
    /// The newest sample.
    pub latest: Option<Arc<Sample>>,
    /// Every series.
    pub history: History,
    /// Watt hours today and this month.
    pub energy: EnergyAccount,
    /// The alerts that fired, also in the last runs.
    pub alerts: AlertLog,
    /// The alerts that fired since the Alerts view was last shown.
    pub unseen_alerts: usize,
    /// The average of every series over each minute, for the long ranges.
    pub minutes: History,
    /// The most active processes of the last hour, in the clock of the samples.
    pub busiest: Busiest,
    /// The same, averaged over each minute, for the long ranges.
    pub busiest_minutes: Busiest,
    /// The last minute of every process.
    pub tracks: Tracks,
    /// The processes, by PID and start, already given the priority of the settings.
    prioritized: HashSet<(u32, u64)>,
    aggregator: Aggregator,
    keep_minutes: usize,
    keep_processes: bool,
    minutes_pushed: u64,
    watcher: Watcher,
    last_elapsed: Option<f64>,
    pushed: u64,
}

impl Monitor {
    /// An empty monitor, with the energy account and the minute history of the last runs. The
    /// minute history keeps `keep_minutes` minutes, none for 0.
    pub fn new(keep_minutes: usize, keep_processes: bool) -> Self {
        Self {
            history: History::new(HISTORY_CAPACITY),
            energy: load(ENERGY_FILE),
            alerts: load(ALERTS_FILE),
            minutes: load_minutes(keep_minutes),
            busiest: Busiest::new(BUSIEST_CAPACITY),
            busiest_minutes: load_busiest(keep_minutes),
            keep_minutes,
            keep_processes,
            ..Self::default()
        }
    }

    /// Keeps the most active processes of each minute from now on, or forgets them and deletes
    /// their file.
    pub fn set_keep_processes(&mut self, keep: bool) {
        if self.keep_processes && !keep {
            self.busiest_minutes = Busiest::new(self.keep_minutes);
            delete(BUSIEST_FILE);
        }
        self.keep_processes = keep;
    }

    /// Keeps `keep_minutes` minutes from now on: fewer drops the oldest, 0 forgets them all and
    /// deletes the file.
    pub fn set_keep(&mut self, keep_minutes: usize) {
        if keep_minutes == self.keep_minutes {
            return;
        }
        self.keep_minutes = keep_minutes;
        if keep_minutes == 0 {
            self.minutes = History::default();
            self.busiest_minutes = Busiest::default();
            self.aggregator.clear();
            delete(MINUTES_FILE);
            delete(BUSIEST_FILE);
            return;
        }
        let since = unix_now() - keep_minutes as f64 * MINUTE;
        self.minutes = minutes::from_text(&minutes::to_text(&self.minutes), keep_minutes, since);
        self.busiest_minutes =
            Busiest::from_text(&self.busiest_minutes.to_text(), keep_minutes, since);
        self.save_minutes();
    }

    /// Adds a sample: the history, the energy account and the alert rules. Returns the alerts that
    /// fire now.
    pub fn push(&mut self, sample: Sample, rules: &[Rule]) -> Vec<AlertEvent> {
        let now = Local::now();
        let secs = self
            .last_elapsed
            .replace(sample.elapsed_secs)
            .map_or(0.0, |last| sample.elapsed_secs - last);
        if let Some(watts) = sample.power.measured_total() {
            let day = i64::from(now.date_naive().num_days_from_ce());
            let month = i64::from(now.year()) * 12 + i64::from(now.month0());
            self.energy.add(f64::from(watts), secs, day, month);
        }
        if self.keep_minutes > 0
            && let Some((time, values)) = self.aggregator.add(unix_now(), values_of(&sample))
        {
            self.minutes.push_values(time, values);
            let until = sample.elapsed_secs;
            if self.keep_processes
                && let Some(tops) = self.busiest.summary(until - MINUTE, until)
            {
                self.busiest_minutes.push_tops(time, tops);
            }
            self.minutes_pushed += 1;
            if self.minutes_pushed.is_multiple_of(MINUTES_SAVE_EVERY) {
                self.save_minutes();
            }
        }
        self.history.push(&sample);
        if sample.processes_read {
            let threads = sample.cpu.cores.len();
            self.busiest
                .push(sample.elapsed_secs, &sample.processes, threads);
            self.tracks
                .push(sample.elapsed_secs, &sample.processes, threads);
        }
        let fired = self.watcher.check(rules, &sample);
        let fired = self
            .alerts
            .push(rules, &self.watcher, &fired, &sample, unix_now());
        self.unseen_alerts += fired.len();
        self.latest = Some(Arc::new(sample));
        self.pushed += 1;
        if self.pushed.is_multiple_of(ACCOUNTS_SAVE_EVERY) || !fired.is_empty() {
            self.save_accounts();
        }
        fired
    }

    /// The processes that opened since the last call and have a priority in `priorities`.
    pub fn opened_with(&mut self, priorities: &Priorities) -> Vec<(u32, Priority)> {
        let Some(sample) = self.latest.as_ref().filter(|_| !priorities.is_empty()) else {
            self.prioritized.clear();
            return Vec::new();
        };
        let mut now = HashSet::new();
        let mut opened = Vec::new();
        for process in sample.processes.iter().filter(|process| process.own) {
            if let Some(priority) = priorities.get(&process.name) {
                let key = (process.pid, process.started);
                if !self.prioritized.contains(&key) {
                    opened.push((process.pid, *priority));
                }
                now.insert(key);
            }
        }
        self.prioritized = now;
        opened
    }

    /// Whether a part of the machine is still opening.
    pub fn is_opening(&self) -> bool {
        self.latest.is_none() || self.opening != Opening::default()
    }

    /// Whether Latexo has just started, with almost nothing to draw yet.
    pub fn is_starting(&self) -> bool {
        self.pushed < STARTING_SAMPLES
    }

    /// Watches the rule at `index` from the start, after it changes.
    pub fn rule_changed(&mut self, index: usize) {
        self.watcher.changed(index);
    }

    /// Stops watching the rule at `index`, which is gone.
    pub fn rule_removed(&mut self, index: usize) {
        self.watcher.removed(index);
    }

    /// Forgets the history, the minute history and its file (Settings, Data).
    pub fn clear_history(&mut self) {
        self.history.clear();
        self.minutes.clear();
        self.aggregator.clear();
        self.busiest = Busiest::new(BUSIEST_CAPACITY);
        self.busiest_minutes = Busiest::new(self.keep_minutes);
        self.alerts.events.clear();
        self.unseen_alerts = 0;
        delete(MINUTES_FILE);
        delete(BUSIEST_FILE);
        delete(ALERTS_FILE);
    }

    /// Writes the minute history, when it is kept.
    pub fn save_minutes(&self) {
        if self.keep_minutes == 0 || self.minutes.is_empty() {
            return;
        }
        if let Some(base) = config_dir() {
            let mut saved = fs::create_dir_all(&base)
                .and_then(|()| fs::write(base.join(MINUTES_FILE), minutes::to_text(&self.minutes)));
            if self.keep_processes {
                saved = saved.and_then(|()| {
                    fs::write(base.join(BUSIEST_FILE), self.busiest_minutes.to_text())
                });
            }
            if let Err(error) = saved {
                log::warn!("could not save the minute history: {error}");
            }
        }
    }

    /// Writes the energy account and the alerts that fired.
    pub fn save_accounts(&self) {
        if let Some(base) = config_dir() {
            save_at(&base, ENERGY_FILE, &self.energy);
            save_at(&base, ALERTS_FILE, &self.alerts);
        }
    }
}

/// Unix time now, in seconds.
pub fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

fn load_minutes(keep_minutes: usize) -> History {
    if keep_minutes == 0 {
        return History::default();
    }
    let since = unix_now() - keep_minutes as f64 * MINUTE;
    let text = config_dir()
        .and_then(|base| fs::read_to_string(base.join(MINUTES_FILE)).ok())
        .unwrap_or_default();
    let history = minutes::from_text(&text, keep_minutes, since);
    log::info!("minute history: {} minutes read", history.len());
    history
}

fn load_busiest(keep_minutes: usize) -> Busiest {
    let since = unix_now() - keep_minutes as f64 * MINUTE;
    let text = config_dir()
        .and_then(|base| fs::read_to_string(base.join(BUSIEST_FILE)).ok())
        .unwrap_or_default();
    Busiest::from_text(&text, keep_minutes, since)
}

/// Deletes a file of the config folder.
fn delete(file: &str) {
    if let Some(base) = config_dir() {
        let _ = fs::remove_file(base.join(file));
    }
}

/// Reads a file of the config folder, or starts over without it.
fn load<T: DeserializeOwned + Default>(file: &str) -> T {
    config_dir()
        .and_then(|base| fs::read_to_string(base.join(file)).ok())
        .and_then(|text| toml::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_at(base: &Path, file: &str, value: &impl Serialize) {
    let saved = toml::to_string(value)
        .map_err(std::io::Error::other)
        .and_then(|text| {
            fs::create_dir_all(base)?;
            fs::write(base.join(file), text)
        });
    if let Err(error) = saved {
        log::warn!("could not save {file}: {error}");
    }
}

/// The history as CSV: one row per sample, one column per series, for Settings, Export.
pub fn history_csv(history: &History) -> String {
    let keys: Vec<_> = history_keys(history);
    let mut out = String::from("seconds");
    for key in &keys {
        out.push(',');
        out.push_str(&csv_name(key));
    }
    out.push('\n');
    for (index, time) in history.times().iter().enumerate() {
        out.push_str(&format!("{time:.1}"));
        for key in &keys {
            out.push(',');
            if let Some(value) = history
                .series(key)
                .and_then(|series| series.values().get(index))
                .filter(|value| value.is_finite())
            {
                out.push_str(&value.to_string());
            }
        }
        out.push('\n');
    }
    out
}

fn history_keys(history: &History) -> Vec<latexo_core::SeriesKey> {
    use latexo_core::SeriesKey;
    let mut keys = vec![
        SeriesKey::CpuUsage,
        SeriesKey::CpuUser,
        SeriesKey::CpuSystem,
        SeriesKey::CpuTemperature,
        SeriesKey::CpuFrequency,
        SeriesKey::MemoryUsed,
        SeriesKey::SwapUsed,
        SeriesKey::DiskRead,
        SeriesKey::DiskWrite,
        SeriesKey::NetReceived,
        SeriesKey::NetSent,
        SeriesKey::PowerTotal,
        SeriesKey::PowerCpu,
        SeriesKey::BatteryCharge,
    ];
    keys.retain(|key| history.series(key).is_some());
    keys
}

fn csv_name(key: &latexo_core::SeriesKey) -> String {
    use latexo_core::SeriesKey;
    match key {
        SeriesKey::CpuUsage => "cpu_usage".into(),
        SeriesKey::CpuUser => "cpu_user".into(),
        SeriesKey::CpuSystem => "cpu_system".into(),
        SeriesKey::CpuTemperature => "cpu_temperature_c".into(),
        SeriesKey::CpuFrequency => "cpu_frequency_mhz".into(),
        SeriesKey::MemoryUsed => "memory_used_bytes".into(),
        SeriesKey::SwapUsed => "swap_used_bytes".into(),
        SeriesKey::DiskRead => "disk_read_bytes_per_s".into(),
        SeriesKey::DiskWrite => "disk_write_bytes_per_s".into(),
        SeriesKey::NetReceived => "net_received_bytes_per_s".into(),
        SeriesKey::NetSent => "net_sent_bytes_per_s".into(),
        SeriesKey::PowerTotal => "power_total_w".into(),
        SeriesKey::PowerCpu => "power_cpu_w".into(),
        SeriesKey::BatteryCharge => "battery_charge".into(),
        other => format!("{other:?}").to_lowercase(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn the_energy_account_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let account = EnergyAccount {
            day: 3,
            month: 4,
            today_wh: 12.5,
            month_wh: 100.0,
        };
        save_at(dir.path(), ENERGY_FILE, &account);
        let text = fs::read_to_string(dir.path().join(ENERGY_FILE)).unwrap();
        assert_eq!(toml::from_str::<EnergyAccount>(&text).unwrap(), account);
    }

    #[test]
    fn the_csv_has_a_header_and_one_row_per_sample() {
        let mut history = History::new(10);
        let mut sample = Sample::default();
        sample.cpu.usage = 0.5;
        history.push(&sample);
        sample.elapsed_secs = 1.0;
        history.push(&sample);
        let csv = history_csv(&history);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("seconds,cpu_usage,"));
        assert!(lines[2].starts_with("1.0,0.5,"));
    }

    #[test]
    fn alerts_fire_into_the_log() {
        let mut monitor = Monitor {
            history: History::new(10),
            ..Monitor::default()
        };
        let rule = Rule {
            enabled: true,
            metric: latexo_core::alerts::Metric::CpuUsage,
            below: false,
            threshold: 50.0,
            duration_secs: 0,
            action: latexo_core::alerts::AlertAction::Notify,
        };
        let mut sample = Sample::default();
        sample.cpu.usage = 0.9;
        let fired = monitor.push(sample, &[rule]);
        assert_eq!(fired.len(), 1);
        assert_eq!(monitor.alerts.events.len(), 1);
        assert!(monitor.latest.is_some());
    }
}
