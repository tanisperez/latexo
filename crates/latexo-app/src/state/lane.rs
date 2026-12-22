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

    /// The height it takes, next to the others.
    pub fn weight(self) -> f32 {
        match self {
            Lane::Cpu => 1.7,
            Lane::Memory => 1.2,
            _ => 1.0,
        }
    }
}
