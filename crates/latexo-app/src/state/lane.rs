//! The lanes of the Charts view: one per resource, in the order of the design.

use serde::Serialize;

/// One lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lane {
    /// The processor.
    Cpu,
    /// Memory.
    Memory,
    /// The graphics card.
    Gpu,
    /// The disks.
    Disk,
    /// The network.
    Network,
    /// The processor temperature, with the other sensors and the fans.
    Temperature,
    /// The measured power.
    Energy,
}

impl Lane {
    /// Every lane, from top to bottom.
    pub const ALL: [Lane; 7] = [
        Lane::Cpu,
        Lane::Memory,
        Lane::Gpu,
        Lane::Disk,
        Lane::Network,
        Lane::Temperature,
        Lane::Energy,
    ];

    /// The name used in the settings file, the debug hook and the element ids.
    pub fn code(self) -> &'static str {
        match self {
            Lane::Cpu => "cpu",
            Lane::Memory => "memory",
            Lane::Gpu => "gpu",
            Lane::Disk => "disk",
            Lane::Network => "network",
            Lane::Temperature => "temperature",
            Lane::Energy => "energy",
        }
    }

    /// The lane named `code`, case-insensitive.
    pub fn parse(code: &str) -> Option<Self> {
        let code = code.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|lane| lane.code() == code)
    }

    /// The height it takes, next to the others.
    pub fn weight(self) -> f32 {
        match self {
            Lane::Cpu => 1.7,
            Lane::Memory => 1.2,
            _ => 1.0,
        }
    }
}
