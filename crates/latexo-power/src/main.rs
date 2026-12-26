//! The power of the processor on Linux. The kernel lets only root read the energy counters of RAPL,
//! so this program gets one permission, `cap_dac_read_search`, as btop does. Latexo itself gets
//! none: a window with a graphics driver must not be able to read every file.
//!
//! It answers each line it gets with the watts of the processor and of its integrated graphics,
//! `5.96 0.16`, and `-` for the one it cannot tell. It ends when its input closes. It takes no path
//! and no option but `--protocol`, and it never tells the power over less than [`SHORTEST`]: finer
//! readings can leak the keys of other programs (PLATYPUS, CVE-2020-8694).

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// Changes with what it answers or with a fix of its security. The install script keeps the
/// program that has the permission while this is the same.
const PROTOCOL: u32 = 1;
/// The least time the power is measured over.
const SHORTEST: Duration = Duration::from_millis(400);
/// Where the kernel lists the counters.
const POWERCAP: &str = "/sys/class/powercap";

fn main() -> ExitCode {
    match std::env::args_os().nth(1) {
        None => {}
        Some(option) if option == "--protocol" => {
            println!("{PROTOCOL}");
            return ExitCode::SUCCESS;
        }
        Some(_) => {
            eprintln!("latexo-power: it only takes --protocol, see the documentation of Latexo");
            return ExitCode::from(2);
        }
    }
    let mut meter = Meter::new(Path::new(POWERCAP));
    if !meter.reads() {
        return ExitCode::FAILURE;
    }
    match answer(&mut meter, io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        // Latexo is gone.
        Err(_) => ExitCode::FAILURE,
    }
}

fn answer(meter: &mut Meter, asked: impl BufRead, mut told: impl Write) -> io::Result<()> {
    for line in asked.split(b'\n') {
        line?;
        meter.measure(Instant::now());
        writeln!(told, "{} {}", text(meter.watts.0), text(meter.watts.1))?;
        told.flush()?;
    }
    Ok(())
}

fn text(watts: Option<f64>) -> String {
    watts.map_or_else(|| "-".to_string(), |watts| format!("{watts:.2}"))
}

/// One energy counter.
struct Counter {
    energy: PathBuf,
    /// Where it goes back to zero, in microjoules.
    range: Option<u64>,
    last: Option<u64>,
}

impl Counter {
    fn new(zone: &Path) -> Self {
        Self {
            energy: zone.join("energy_uj"),
            range: number(&zone.join("max_energy_range_uj")),
            last: None,
        }
    }

    /// The joules used since the last call, `None` the first time.
    fn joules(&mut self) -> Option<f64> {
        let energy = number(&self.energy);
        let last = std::mem::replace(&mut self.last, energy)?;
        let energy = energy?;
        let used = if energy >= last {
            energy - last
        } else {
            self.range?.checked_sub(last)? + energy
        };
        Some(used as f64 / 1e6)
    }
}

/// The counters of the processor and its last power.
struct Meter {
    /// One for each processor on the board.
    packages: Vec<Counter>,
    /// The integrated graphics, which Intel calls the uncore.
    graphics: Vec<Counter>,
    measured: Option<Instant>,
    watts: (Option<f64>, Option<f64>),
}

impl Meter {
    fn new(powercap: &Path) -> Self {
        let mut meter = Self {
            packages: Vec::new(),
            graphics: Vec::new(),
            measured: None,
            watts: (None, None),
        };
        for zone in fs::read_dir(powercap).into_iter().flatten().flatten() {
            // `intel-rapl-mmio` has the same processor again. AMD uses `intel-rapl` too.
            let file = zone.file_name();
            if !file.to_string_lossy().starts_with("intel-rapl:") {
                continue;
            }
            let name = fs::read_to_string(zone.path().join("name")).unwrap_or_default();
            match name.trim() {
                "uncore" => meter.graphics.push(Counter::new(&zone.path())),
                name if name.starts_with("package") => {
                    meter.packages.push(Counter::new(&zone.path()));
                }
                _ => {}
            }
        }
        meter
    }

    /// Whether this user may read the processor.
    fn reads(&self) -> bool {
        self.packages
            .iter()
            .any(|counter| number(&counter.energy).is_some())
    }

    fn measure(&mut self, now: Instant) {
        let secs = match self.measured {
            Some(then) if now.duration_since(then) < SHORTEST => return,
            Some(then) => now.duration_since(then).as_secs_f64(),
            None => f64::INFINITY,
        };
        self.measured = Some(now);
        self.watts = (
            watts(&mut self.packages, secs),
            watts(&mut self.graphics, secs),
        );
    }
}

/// The power of all the counters together, `None` when one of them does not tell.
fn watts(counters: &mut [Counter], secs: f64) -> Option<f64> {
    // Every counter is read, also after one that fails: the next power is over the same time.
    let joules: Vec<Option<f64>> = counters.iter_mut().map(Counter::joules).collect();
    let joules: Option<Vec<f64>> = joules.into_iter().collect();
    let joules = joules.filter(|joules| !joules.is_empty())?;
    Some(joules.iter().sum::<f64>() / secs)
}

fn number(file: &Path) -> Option<u64> {
    fs::read_to_string(file).ok()?.trim().parse().ok()
}

// Only on Linux: Windows allows no `:` in the name of a folder, and the zones have it.
#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn zone(root: &Path, zone: &str, name: &str, energy: u64) {
        let folder = root.join(zone);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("name"), format!("{name}\n")).unwrap();
        fs::write(folder.join("energy_uj"), format!("{energy}\n")).unwrap();
        fs::write(folder.join("max_energy_range_uj"), "100000000\n").unwrap();
    }

    fn machine(package: u64, uncore: u64) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        zone(root.path(), "intel-rapl:0", "package-0", package);
        zone(root.path(), "intel-rapl:0:0", "core", 5);
        zone(root.path(), "intel-rapl:0:1", "uncore", uncore);
        zone(root.path(), "intel-rapl:1", "psys", 7);
        zone(root.path(), "intel-rapl-mmio:0", "package-0", package);
        root
    }

    #[test]
    fn the_power_is_the_energy_over_the_time() {
        let root = machine(10_000_000, 1_000_000);
        let mut meter = Meter::new(root.path());
        assert!(meter.reads());
        let start = Instant::now();
        meter.measure(start);
        assert_eq!(meter.watts, (None, None));
        zone(root.path(), "intel-rapl:0", "package-0", 22_000_000);
        zone(root.path(), "intel-rapl:0:1", "uncore", 2_000_000);
        meter.measure(start + Duration::from_secs(2));
        assert_eq!(meter.watts, (Some(6.0), Some(0.5)));
    }

    #[test]
    fn a_counter_goes_back_to_zero() {
        let root = machine(99_000_000, 0);
        let mut meter = Meter::new(root.path());
        let start = Instant::now();
        meter.measure(start);
        zone(root.path(), "intel-rapl:0", "package-0", 3_000_000);
        meter.measure(start + Duration::from_secs(1));
        assert_eq!(meter.watts.0, Some(4.0));
    }

    #[test]
    fn asking_too_often_gives_the_last_power() {
        let root = machine(0, 0);
        let mut meter = Meter::new(root.path());
        let start = Instant::now();
        meter.measure(start);
        zone(root.path(), "intel-rapl:0", "package-0", 5_000_000);
        meter.measure(start + Duration::from_secs(1));
        zone(root.path(), "intel-rapl:0", "package-0", 90_000_000);
        meter.measure(start + Duration::from_millis(1100));
        assert_eq!(meter.watts.0, Some(5.0));
    }

    #[test]
    fn each_line_gets_an_answer() {
        let root = machine(0, 0);
        let mut meter = Meter::new(root.path());
        let mut told = Vec::new();
        answer(&mut meter, &b"\n\n"[..], &mut told).unwrap();
        assert_eq!(told, b"- -\n- -\n");
    }

    #[test]
    fn a_machine_without_counters_cannot_be_read() {
        let root = tempfile::tempdir().unwrap();
        assert!(!Meter::new(root.path()).reads());
    }
}
