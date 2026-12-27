//! The memory modules and the drives. On Linux from the udev database and `/sys`, which any user
//! can read, and on Windows from one question to PowerShell, which takes a second or two and so
//! runs on a thread of its own.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::sync::mpsc::{Receiver, channel};

use latexo_core::hardware::{Drive, MemoryModules};

/// Reads each thing once, and again only for a drive that was not there.
#[derive(Default)]
pub struct Hardware {
    modules: Option<MemoryModules>,
    drives: HashMap<String, Drive>,
    #[cfg(windows)]
    answer: Option<Receiver<Report>>,
}

impl Hardware {
    /// The memory modules, `None` when the system does not tell them, or not yet.
    pub fn modules(&self) -> Option<&MemoryModules> {
        self.modules.as_ref()
    }

    /// The drive of a volume, by the path [`Hardware::refresh`] was given.
    pub fn drive(&self, device: &str) -> Drive {
        self.drives.get(device).cloned().unwrap_or_default()
    }
}

#[cfg(not(windows))]
impl Hardware {
    /// Reads the modules of the machine.
    pub fn open(run: &Path) -> Self {
        Self {
            modules: read_modules(run),
            drives: HashMap::new(),
        }
    }

    /// Reads the drives in `devices` that are new, and forgets the ones that are gone.
    pub fn refresh(&mut self, sys: &Path, run: &Path, devices: &[String]) {
        self.drives.retain(|device, _| devices.contains(device));
        for device in devices {
            if !self.drives.contains_key(device) {
                let drive = crate::linux::kernel_name(device)
                    .and_then(|name| read_drive(sys, run, &name))
                    .unwrap_or_default();
                log::debug!("drive of {device}: {drive:?}");
                self.drives.insert(device.clone(), drive);
            }
        }
    }
}

#[cfg(windows)]
impl Hardware {
    /// Nothing yet: the first [`Hardware::refresh`] asks for everything.
    pub fn open(_run: &Path) -> Self {
        Self::default()
    }

    /// Asks for the hardware when there is a new drive, and takes the answer once it is there.
    pub fn refresh(&mut self, _sys: &Path, _run: &Path, devices: &[String]) {
        if let Some(answer) = &self.answer {
            match answer.try_recv() {
                Ok(report) => {
                    self.answer = None;
                    if report.modules.is_some() {
                        self.modules = report.modules;
                    }
                    for (device, drive) in &mut self.drives {
                        if let Some(found) = report.drives.get(letter(device)) {
                            *drive = found.clone();
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.answer = None,
            }
        }
        self.drives.retain(|device, _| devices.contains(device));
        let before = self.drives.len();
        for device in devices {
            self.drives.entry(device.clone()).or_default();
        }
        if self.drives.len() > before {
            let (sender, answer) = channel();
            let spawned = std::thread::Builder::new()
                .name("latexo-hardware".to_string())
                .spawn(move || {
                    let _ = sender.send(ask());
                });
            match spawned {
                Ok(_) => self.answer = Some(answer),
                Err(error) => log::warn!("could not ask for the hardware: {error}"),
            }
        }
    }
}

/// `C:` of `C:\`.
#[cfg(windows)]
fn letter(device: &str) -> &str {
    device.trim_end_matches('\\')
}

/// The properties udev keeps in one of its files.
fn udev(run: &Path, name: &str) -> HashMap<String, String> {
    let path = run.join("udev/data").join(name);
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.strip_prefix("E:")?.split_once('='))
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// The modules udev found in the firmware (systemd 248 and later).
pub fn read_modules(run: &Path) -> Option<MemoryModules> {
    let dmi = udev(run, "+dmi:id");
    let slots: Option<usize> = dmi
        .get("MEMORY_ARRAY_NUM_DEVICES")
        .and_then(|count| count.parse().ok())
        .filter(|slots| *slots > 0);
    let get = |index: usize, what: &str| dmi.get(&format!("MEMORY_DEVICE_{index}_{what}"));
    let modules: Vec<Module> = (0..slots?)
        .filter_map(|index| {
            Some(Module {
                size: get(index, "SIZE")?.parse().ok()?,
                kind: get(index, "TYPE").cloned(),
                speed_mts: get(index, "CONFIGURED_SPEED_MTS")
                    .or_else(|| get(index, "SPEED_MTS"))
                    .and_then(|speed| speed.parse().ok()),
            })
        })
        .collect();
    together(&modules, slots)
}

/// One memory module.
struct Module {
    size: u64,
    kind: Option<String>,
    speed_mts: Option<u32>,
}

fn together(modules: &[Module], slots: Option<usize>) -> Option<MemoryModules> {
    let sizes: Vec<u64> = modules
        .iter()
        .map(|module| module.size)
        .filter(|size| *size > 0)
        .collect();
    if sizes.is_empty() {
        return None;
    }
    Some(MemoryModules {
        // A virtual machine says `RAM` or `Unknown`, which tells nothing.
        kind: modules
            .iter()
            .find_map(|module| module.kind.clone().filter(|kind| kind.contains("DDR"))),
        speed_mts: modules
            .iter()
            .filter_map(|module| module.speed_mts)
            .filter(|speed| *speed > 0)
            .min(),
        slots: slots.filter(|slots| *slots >= sizes.len()),
        sizes,
    })
}

/// The drive the disk or partition `name` (`nvme0n1p2`, `dm-0`) is on. `None` for one that is not
/// in `/sys`, or that is made of several.
pub fn read_drive(sys: &Path, run: &Path, name: &str) -> Option<Drive> {
    let disk = whole_disk(&sys.join("class/block").join(name).canonicalize().ok()?)?;
    let read = |path: &str| read_line(&disk.join(path));
    let kernel = disk.file_name()?.to_str()?;
    let model = || {
        // The kernel cuts the name of a SATA drive at 16 characters, udev has it whole.
        read("dev")
            .and_then(|number| udev(run, &format!("b{number}")).remove("ID_MODEL_ENC"))
            .map(|model| unescape(&model))
            .filter(|model| !model.is_empty())
            .or_else(|| read("device/model"))
    };
    let path = disk.to_string_lossy();
    if kernel.starts_with("nvme") {
        return Some(Drive {
            model: read("device/model"),
            connection: Some("NVMe".into()),
            link: pci_link(&disk),
        });
    }
    if kernel.starts_with("mmcblk") {
        return Some(Drive {
            model: read("device/name"),
            connection: match read("device/type").as_deref() {
                Some("SD") => Some("SD".into()),
                Some("MMC") => Some("eMMC".into()),
                _ => None,
            },
            link: None,
        });
    }
    // A drive on USB goes first: its adapter may also have a SATA port.
    if path.split('/').any(|part| numbered(part, "usb").is_some()) {
        return Some(Drive {
            model: model(),
            connection: Some("USB".into()),
            link: disk
                .ancestors()
                .filter(|folder| folder.join("idVendor").exists())
                .find_map(|folder| read_line(&folder.join("speed")))
                .and_then(|speed| speed.parse().ok())
                .map(bits_per_sec),
        });
    }
    if let Some(port) = path.split('/').find_map(|part| numbered(part, "ata")) {
        let speed = sys.join(format!("class/ata_link/link{port}/sata_spd"));
        return Some(Drive {
            model: model(),
            connection: Some("SATA".into()),
            link: read_line(&speed)
                .and_then(|speed| speed.strip_suffix(" Gbps")?.parse::<f32>().ok())
                .map(|gigabits| bits_per_sec(gigabits * 1000.0)),
        });
    }
    Some(Drive {
        model: model(),
        ..Drive::default()
    })
}

/// The folder of the disk of a partition, or of the one under an encrypted or logical volume.
fn whole_disk(folder: &Path) -> Option<PathBuf> {
    let mut folder = folder.to_path_buf();
    // A logical volume over an encrypted one over a partition: a few steps are enough.
    for _ in 0..8 {
        if folder.join("partition").exists() {
            folder = folder.parent()?.to_path_buf();
            continue;
        }
        let mut under = std::fs::read_dir(folder.join("slaves"))
            .into_iter()
            .flatten()
            .flatten();
        match (under.next(), under.next()) {
            (None, _) => return Some(folder),
            (Some(only), None) => folder = only.path().canonicalize().ok()?,
            (Some(_), Some(_)) => return None,
        }
    }
    None
}

/// `PCIe 4.0 x4`, from the controller of an NVMe drive.
fn pci_link(disk: &Path) -> Option<String> {
    let device = disk.join("device");
    // With several paths to a drive, its device is a group of controllers.
    let group = std::fs::read_dir(&device).into_iter().flatten().flatten();
    let controller = std::iter::once(device.join("device"))
        .chain(
            group
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("nvme"))
                .map(|entry| entry.path().join("device")),
        )
        .find(|folder| folder.join("current_link_speed").exists())?;
    let speed = read_line(&controller.join("current_link_speed"))?;
    let version = match speed.split_once(' ')?.0 {
        "2.5" => "1.0",
        "5.0" => "2.0",
        "8.0" => "3.0",
        "16.0" => "4.0",
        "32.0" => "5.0",
        "64.0" => "6.0",
        _ => return None,
    };
    let lanes = read_line(&controller.join("current_link_width"))?;
    Some(format!("PCIe {version} x{lanes}"))
}

/// `6 Gb/s` or `480 Mb/s`, from megabits per second.
fn bits_per_sec(megabits: f32) -> String {
    if megabits >= 1000.0 {
        format!("{} Gb/s", megabits / 1000.0)
    } else {
        format!("{megabits} Mb/s")
    }
}

/// The number of a folder like `ata3`, when its name is `prefix` and a number.
fn numbered(part: &str, prefix: &str) -> Option<u32> {
    part.strip_prefix(prefix)?.parse().ok()
}

fn read_line(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// udev writes a space as `\x20`.
fn unescape(text: &str) -> String {
    text.replace("\\x20", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// What Windows answers.
#[cfg(any(windows, test))]
#[derive(Debug, Default, PartialEq)]
struct Report {
    modules: Option<MemoryModules>,
    /// By the letter of the volume: `C:`.
    drives: HashMap<String, Drive>,
}

/// Prints a line per thing, with tabs between its values. Each part stands on its own: what one
/// cannot read does not stop the others.
#[cfg(windows)]
const QUESTION: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Get-CimInstance Win32_PhysicalMemoryArray | ForEach-Object { "slots`t$($_.MemoryDevices)" }
Get-CimInstance Win32_PhysicalMemory | ForEach-Object { "module`t$($_.Capacity)`t$($_.SMBIOSMemoryType)`t$($_.ConfiguredClockSpeed)" }
$bus = @{}
Get-PhysicalDisk | ForEach-Object { $bus["$($_.DeviceId)"] = $_.BusType }
Get-CimInstance Win32_DiskDrive | ForEach-Object {
  $disk = $_
  Get-CimAssociatedInstance $disk -ResultClassName Win32_DiskPartition | ForEach-Object {
    Get-CimAssociatedInstance $_ -ResultClassName Win32_LogicalDisk | ForEach-Object {
      "drive`t$($_.DeviceID)`t$($disk.Model)`t$($bus["$($disk.Index)"])"
    }
  }
}
"#;

#[cfg(windows)]
fn ask() -> Report {
    let mut command = std::process::Command::new("powershell");
    let output = crate::control::silent(&mut command)
        .args(["-NoProfile", "-NonInteractive", "-Command", QUESTION])
        .output();
    match output {
        Ok(output) => {
            let report = parse_report(&String::from_utf8_lossy(&output.stdout));
            log::debug!("hardware: {report:?}");
            report
        }
        Err(error) => {
            log::warn!("could not ask for the hardware: {error}");
            Report::default()
        }
    }
}

#[cfg(any(windows, test))]
fn parse_report(text: &str) -> Report {
    let (mut slots, mut modules, mut drives) = (0, Vec::new(), HashMap::new());
    for line in text.lines() {
        let fields: Vec<&str> = line.trim_end().split('\t').collect();
        match fields[..] {
            ["slots", count] => slots += count.parse().unwrap_or(0),
            ["module", size, kind, speed] => modules.push(Module {
                size: size.parse().unwrap_or(0),
                kind: memory_kind(kind).map(str::to_string),
                speed_mts: speed.parse().ok(),
            }),
            ["drive", letter, model, ref bus @ ..] => {
                let known = |text: &str| Some(text.trim().to_string()).filter(|t| !t.is_empty());
                let drive = Drive {
                    model: known(model),
                    connection: bus
                        .first()
                        .filter(|bus| ["NVMe", "SATA", "USB", "SD", "SAS", "RAID"].contains(bus))
                        .and_then(|bus| known(bus)),
                    link: None,
                };
                drives.insert(letter.to_string(), drive);
            }
            _ => {}
        }
    }
    Report {
        modules: together(&modules, Some(slots).filter(|slots| *slots > 0)),
        drives,
    }
}

/// The name of a type of memory by its number in the SMBIOS specification.
#[cfg(any(windows, test))]
fn memory_kind(number: &str) -> Option<&'static str> {
    Some(match number {
        "20" => "DDR",
        "21" => "DDR2",
        "24" => "DDR3",
        "26" => "DDR4",
        "27" => "LPDDR",
        "28" => "LPDDR2",
        "29" => "LPDDR3",
        "30" => "LPDDR4",
        "34" => "DDR5",
        "35" => "LPDDR5",
        _ => return None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    const GIB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn windows_answers_a_line_per_thing() {
        let report = parse_report(
            "slots\t4\r\nmodule\t17179869184\t34\t5600\r\nmodule\t17179869184\t34\t4800\r\n\
             drive\tC:\tSamsung SSD 990 PRO 2TB\tNVMe\r\ndrive\tE:\tQEMU HARDDISK\t\r\nother\r\n",
        );
        assert_eq!(
            report.modules,
            Some(MemoryModules {
                sizes: vec![16 * GIB; 2],
                slots: Some(4),
                kind: Some("DDR5".into()),
                speed_mts: Some(4800),
            })
        );
        assert_eq!(
            report.drives["C:"].describe().as_deref(),
            Some("Samsung SSD 990 PRO 2TB, NVMe")
        );
        assert_eq!(
            report.drives["E:"].describe().as_deref(),
            Some("QEMU HARDDISK")
        );
        assert_eq!(parse_report(""), Report::default());
    }

    #[test]
    fn a_speed_is_written_in_its_unit() {
        assert_eq!(bits_per_sec(480.0), "480 Mb/s");
        assert_eq!(bits_per_sec(6000.0), "6 Gb/s");
        assert_eq!(bits_per_sec(1500.0), "1.5 Gb/s");
    }

    #[cfg(target_os = "linux")]
    mod linux {
        use super::*;
        use pretty_assertions::assert_eq;
        use std::fs;
        use std::os::unix::fs::symlink;

        fn write(root: &Path, path: &str, text: &str) {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        /// Puts the disk in `folder` in `class/block`.
        fn link(root: &Path, folder: &str) {
            let folder = root.join(folder);
            fs::create_dir_all(&folder).unwrap();
            fs::create_dir_all(root.join("class/block")).unwrap();
            let name = folder.file_name().unwrap();
            symlink(&folder, root.join("class/block").join(name)).unwrap();
        }

        #[test]
        fn the_modules_come_from_udev() {
            let dir = tempfile::tempdir().unwrap();
            assert_eq!(read_modules(dir.path()), None);
            write(
                dir.path(),
                "udev/data/+dmi:id",
                "I:1\nE:MEMORY_ARRAY_NUM_DEVICES=3\nE:MEMORY_DEVICE_0_SIZE=17179869184\n\
                 E:MEMORY_DEVICE_0_TYPE=DDR4\nE:MEMORY_DEVICE_0_SPEED_MTS=3200\n\
                 E:MEMORY_DEVICE_0_CONFIGURED_SPEED_MTS=2667\nE:MEMORY_DEVICE_1_PRESENT=0\n\
                 E:MEMORY_DEVICE_2_SIZE=8589934592\nE:MEMORY_DEVICE_2_SPEED_MTS=3200\n",
            );
            assert_eq!(
                read_modules(dir.path()),
                Some(MemoryModules {
                    sizes: vec![16 * GIB, 8 * GIB],
                    slots: Some(3),
                    kind: Some("DDR4".into()),
                    speed_mts: Some(2667),
                })
            );
        }

        #[test]
        fn an_encrypted_partition_is_on_its_nvme_drive() {
            let dir = tempfile::tempdir().unwrap();
            let sys = dir.path();
            let disk = "devices/pci0/0000:02:00.0/nvme/nvme0/nvme0n1";
            link(sys, disk);
            link(sys, &format!("{disk}/nvme0n1p2"));
            write(sys, &format!("{disk}/nvme0n1p2/partition"), "2\n");
            write(sys, &format!("{disk}/dev"), "259:0\n");
            write(
                sys,
                "devices/pci0/0000:02:00.0/nvme/nvme0/model",
                "WD SN740   \n",
            );
            write(
                sys,
                "devices/pci0/0000:02:00.0/current_link_speed",
                "16.0 GT/s PCIe\n",
            );
            write(sys, "devices/pci0/0000:02:00.0/current_link_width", "4\n");
            symlink(
                sys.join("devices/pci0/0000:02:00.0/nvme/nvme0"),
                sys.join(disk).join("device"),
            )
            .unwrap();
            symlink(
                sys.join("devices/pci0/0000:02:00.0"),
                sys.join("devices/pci0/0000:02:00.0/nvme/nvme0/device"),
            )
            .unwrap();
            link(sys, "devices/virtual/block/dm-0");
            fs::create_dir_all(sys.join("devices/virtual/block/dm-0/slaves")).unwrap();
            symlink(
                sys.join(disk).join("nvme0n1p2"),
                sys.join("devices/virtual/block/dm-0/slaves/nvme0n1p2"),
            )
            .unwrap();
            for name in ["nvme0n1", "nvme0n1p2", "dm-0"] {
                let drive = read_drive(sys, sys, name).unwrap();
                assert_eq!(
                    drive.describe().as_deref(),
                    Some("WD SN740, NVMe PCIe 4.0 x4"),
                    "{name}"
                );
            }
            assert_eq!(read_drive(sys, sys, "sdz"), None);
        }

        #[test]
        fn a_sata_and_a_usb_drive_tell_their_speed() {
            let dir = tempfile::tempdir().unwrap();
            let sys = dir.path();
            let sata = "devices/pci0/ata3/host2/target2:0:0/2:0:0:0/block/sda";
            link(sys, sata);
            write(sys, &format!("{sata}/dev"), "8:0\n");
            write(sys, "class/ata_link/link3/sata_spd", "6.0 Gbps\n");
            write(
                sys,
                "udev/data/b8:0",
                "E:ID_MODEL_ENC=WDC\\x20WD40EFRX-68N32N0\\x20\\x20\n",
            );
            let drive = read_drive(sys, sys, "sda").unwrap();
            assert_eq!(
                drive.describe().as_deref(),
                Some("WDC WD40EFRX-68N32N0, SATA 6 Gb/s")
            );
            let usb = "devices/pci0/usb2/2-1/2-1:1.0/host3/target3:0:0/3:0:0:0/block/sdb";
            link(sys, usb);
            write(sys, "devices/pci0/usb2/2-1/idVendor", "0bc2\n");
            write(sys, "devices/pci0/usb2/2-1/speed", "5000\n");
            write(sys, "devices/pci0/usb2/idVendor", "1d6b\n");
            write(sys, "devices/pci0/usb2/speed", "10000\n");
            write(sys, &format!("{usb}/device/model"), "Expansion       \n");
            let drive = read_drive(sys, sys, "sdb").unwrap();
            assert_eq!(drive.describe().as_deref(), Some("Expansion, USB 5 Gb/s"));
        }
    }
}
