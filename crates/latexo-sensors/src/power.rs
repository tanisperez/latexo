//! The power of the processor and of the graphics card, on Linux. The counters of the processor are
//! only for root, so `latexo-power`, a small program with that permission and no other use, reads
//! them. Without it, or without its permission, there is no power of the processor. A card of its
//! own tells its power to anyone, in `hwmon`.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// The name of the program.
const PROGRAM: &str = "latexo-power";

/// The power of one moment, in watts.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Power {
    /// The processor, its graphics included.
    pub processor: Option<f32>,
    /// The graphics inside of the processor.
    pub graphics: Option<f32>,
}

/// The program that reads the counters, while it runs.
pub struct PowerMeter {
    child: Child,
    ask: Option<ChildStdin>,
    told: BufReader<ChildStdout>,
}

impl PowerMeter {
    /// Starts the program, `None` when it is not there or has no permission.
    pub fn open() -> Option<Self> {
        let own = std::env::current_exe().ok()?;
        let program = places(&own).into_iter().find(|place| place.is_file())?;
        let mut child = Command::new(&program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| log::warn!("could not start {}: {error}", program.display()))
            .ok()?;
        let ask = child.stdin.take();
        let told = BufReader::new(child.stdout.take()?);
        let mut meter = Self { child, ask, told };
        // It ends at once without the permission.
        let first = meter.read();
        if first.is_none() {
            log::info!("the power of the processor needs a permission: see the documentation");
        }
        first.map(|_| meter)
    }

    /// The power since the last call, `None` when the program is gone.
    pub fn read(&mut self) -> Option<Power> {
        let ask = self.ask.as_mut()?;
        ask.write_all(b"\n").and_then(|()| ask.flush()).ok()?;
        let mut line = String::new();
        self.told.read_line(&mut line).ok()?;
        parse(&line)
    }
}

impl Drop for PowerMeter {
    fn drop(&mut self) {
        // Closing its input ends it.
        self.ask = None;
        let _ = self.child.wait();
    }
}

/// Where the program can be: installed, and next to Latexo in a build.
fn places(own: &Path) -> Vec<PathBuf> {
    let Some(folder) = own.parent() else {
        return Vec::new();
    };
    let installed = folder
        .parent()
        .map(|prefix| prefix.join("lib/latexo").join(PROGRAM));
    installed
        .into_iter()
        .chain([folder.join(PROGRAM)])
        .collect()
}

fn parse(line: &str) -> Option<Power> {
    let (processor, graphics) = line.trim().split_once(' ')?;
    let watts = |text: &str| text.parse().ok().filter(|watts: &f32| watts.is_finite());
    Some(Power {
        processor: watts(processor),
        graphics: watts(graphics),
    })
}

/// The power a graphics card at the PCI address `pci` tells (AMD), in watts. The graphics inside of
/// an AMD processor tell the power of all of it, so they are left out: only they have the voltage of
/// the north bridge.
pub fn card(sys: &Path, pci: &str) -> Option<f32> {
    let devices = fs::read_dir(sys.join("bus/pci/devices").join(pci).join("hwmon")).ok()?;
    devices.flatten().find_map(|device| {
        let voltage = fs::read_to_string(device.path().join("in1_label")).unwrap_or_default();
        if voltage.trim() == "vddnb" {
            return None;
        }
        ["power1_average", "power1_input"].iter().find_map(|file| {
            let text = fs::read_to_string(device.path().join(file)).ok()?;
            let microwatts: f64 = text.trim().parse().ok()?;
            Some((microwatts / 1e6) as f32)
        })
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn an_answer_has_the_processor_and_its_graphics() {
        let power = parse("5.96 0.16\n").unwrap();
        assert_eq!(power.processor, Some(5.96));
        assert_eq!(power.graphics, Some(0.16));
        assert_eq!(parse("- -\n"), Some(Power::default()));
        assert_eq!(parse(""), None);
    }

    #[test]
    fn the_program_is_looked_for_where_it_is_installed_first() {
        let found = places(Path::new("/home/ana/.local/bin/latexo"));
        assert_eq!(
            found,
            [
                PathBuf::from("/home/ana/.local/lib/latexo/latexo-power"),
                PathBuf::from("/home/ana/.local/bin/latexo-power"),
            ]
        );
    }

    #[test]
    fn a_card_tells_its_power_in_microwatts() {
        let sys = tempfile::tempdir().unwrap();
        let hwmon = sys.path().join("bus/pci/devices/0000:03:00.0/hwmon/hwmon4");
        fs::create_dir_all(&hwmon).unwrap();
        fs::write(hwmon.join("power1_average"), "135000000\n").unwrap();
        assert_eq!(card(sys.path(), "0000:03:00.0"), Some(135.0));
        assert_eq!(card(sys.path(), "0000:04:00.0"), None);
        fs::write(hwmon.join("in1_label"), "vddnb\n").unwrap();
        assert_eq!(card(sys.path(), "0000:03:00.0"), None);
    }
}
