//! The lanes of the Charts view: one per resource, in the order of the design.

/// One lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// What keeps the programs waiting.
    Pressure,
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
        Lane::Pressure,
    ];

    /// The ones the charts always show. The others open from the palette (`Ctrl+K`).
    pub const SHOWN: [Lane; 4] = [Lane::Cpu, Lane::Memory, Lane::Gpu, Lane::Disk];

    /// The name used in the debug hook and the element ids.
    pub fn code(self) -> &'static str {
        match self {
            Lane::Cpu => "cpu",
            Lane::Memory => "memory",
            Lane::Gpu => "gpu",
            Lane::Disk => "disk",
            Lane::Network => "network",
            Lane::Temperature => "temperature",
            Lane::Pressure => "pressure",
        }
    }

    /// The lane named `code`, case-insensitive.
    pub fn parse(code: &str) -> Option<Self> {
        let code = code.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|lane| lane.code() == code)
    }
}
