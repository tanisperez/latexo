//! The columns of the table of processes: which ones show, in what order and how wide.

use latexo_core::process::ProcessColumn;
use latexo_sensors::{KNOWS_SWAP, KNOWS_TRAFFIC, threads::KNOWS_THREADS};
use rust_i18n::t;
use serde::{Serialize, Serializer};

/// A column of the table of processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Column {
    /// The name, always there.
    Name,
    /// The process id.
    Pid,
    /// The CPU of the last minute, drawn.
    LastMinute,
    /// The CPU now.
    Cpu,
    /// The memory, with its bar.
    Memory,
    /// The memory moved to the disk.
    Swap,
    /// The disk throughput.
    Disk,
    /// The network throughput.
    Network,
    /// The share of the graphics card.
    Gpu,
    /// How many threads.
    Threads,
    /// How long it has been open.
    Open,
    /// The owner.
    User,
    /// What it was opened with.
    Command,
}

/// How wide a column is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Width {
    /// Always these pixels.
    Fixed(f32),
    /// At least `least` pixels, and `weight` parts of the space left.
    Flexible {
        /// Its parts of the space left.
        weight: f32,
        /// The least it gets, in pixels.
        least: f32,
    },
}

impl Width {
    /// The least it takes, in pixels.
    pub fn least(self) -> f32 {
        match self {
            Width::Fixed(width) => width,
            Width::Flexible { least, .. } => least,
        }
    }
}

impl Column {
    /// The ones that can be chosen, in the order of the table.
    pub const CHOICES: [Column; 12] = [
        Column::Pid,
        Column::LastMinute,
        Column::Cpu,
        Column::Memory,
        Column::Swap,
        Column::Disk,
        Column::Network,
        Column::Gpu,
        Column::Threads,
        Column::Open,
        Column::User,
        Column::Command,
    ];

    /// Whether this platform tells what goes in it.
    pub fn available(self) -> bool {
        match self {
            Column::Swap => KNOWS_SWAP,
            Column::Threads => KNOWS_THREADS,
            Column::Network => KNOWS_TRAFFIC,
            _ => true,
        }
    }

    /// Whether it shows until the user chooses.
    fn initial(self) -> bool {
        !matches!(
            self,
            Column::Swap | Column::Threads | Column::Open | Column::Command
        )
    }

    /// Its name in the settings file.
    pub fn code(self) -> &'static str {
        match self {
            Column::Name => "name",
            Column::Pid => "pid",
            Column::LastMinute => "last_minute",
            Column::Cpu => "cpu",
            Column::Memory => "memory",
            Column::Swap => "swap",
            Column::Disk => "disk",
            Column::Network => "network",
            Column::Gpu => "gpu",
            Column::Threads => "threads",
            Column::Open => "open",
            Column::User => "user",
            Column::Command => "command",
        }
    }

    /// What a click on its title sorts by.
    pub fn sorts_by(self) -> ProcessColumn {
        match self {
            Column::Name => ProcessColumn::Name,
            Column::Pid => ProcessColumn::Pid,
            Column::LastMinute | Column::Cpu => ProcessColumn::Cpu,
            Column::Memory => ProcessColumn::Memory,
            Column::Swap => ProcessColumn::Swap,
            Column::Disk => ProcessColumn::Disk,
            Column::Network => ProcessColumn::Network,
            Column::Gpu => ProcessColumn::Gpu,
            Column::Threads => ProcessColumn::Threads,
            Column::Open => ProcessColumn::Open,
            Column::User => ProcessColumn::User,
            Column::Command => ProcessColumn::Command,
        }
    }

    /// Its title.
    pub fn label(self) -> String {
        match self {
            Column::Name => t!("processes.name"),
            Column::Pid => t!("processes.pid"),
            Column::LastMinute => t!("processes.last_minute"),
            Column::Cpu => t!("lane.cpu"),
            Column::Memory => t!("lane.memory"),
            Column::Swap => t!("processes.swap"),
            Column::Disk => t!("lane.disk"),
            Column::Network => t!("lane.network"),
            Column::Gpu => t!("lane.gpu"),
            Column::Threads => t!("panel.threads"),
            Column::Open => t!("processes.open"),
            Column::User => t!("processes.user"),
            Column::Command => t!("processes.command"),
        }
        .into_owned()
    }

    /// Whether its title shows the arrow when the table is sorted by it.
    pub fn shows_order(self) -> bool {
        self != Column::LastMinute
    }

    /// Whether it holds a number, at the right.
    pub fn numeric(self) -> bool {
        !matches!(
            self,
            Column::Name | Column::LastMinute | Column::Memory | Column::User | Column::Command
        )
    }

    /// How wide it is.
    pub fn width(self) -> Width {
        let flexible = |weight, least| Width::Flexible { weight, least };
        match self {
            Column::Name => flexible(3.0, 180.0),
            Column::Pid => Width::Fixed(74.0),
            Column::LastMinute => flexible(2.0, 120.0),
            Column::Cpu => Width::Fixed(78.0),
            Column::Memory => flexible(2.0, 160.0),
            Column::Swap => Width::Fixed(104.0),
            Column::Disk => Width::Fixed(98.0),
            Column::Network => Width::Fixed(98.0),
            Column::Gpu => Width::Fixed(68.0),
            Column::Threads => Width::Fixed(70.0),
            Column::Open => Width::Fixed(112.0),
            Column::User => Width::Fixed(88.0),
            Column::Command => flexible(3.0, 200.0),
        }
    }
}

/// The columns chosen, besides the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Columns(Vec<Column>);

impl Default for Columns {
    fn default() -> Self {
        Self::of(Column::initial)
    }
}

impl Columns {
    fn of(wanted: impl Fn(Column) -> bool) -> Self {
        Self(Column::CHOICES.into_iter().filter(|c| wanted(*c)).collect())
    }

    /// Reads them from the settings: names nobody knows are left out.
    pub fn parse(names: &[&str]) -> Self {
        Self::of(|column| names.contains(&column.code()))
    }

    /// Whether `column` is chosen.
    pub fn has(&self, column: Column) -> bool {
        self.0.contains(&column)
    }

    /// Shows or hides `column`.
    pub fn toggle(&mut self, column: Column) {
        let had = self.has(column);
        *self = Self::of(|c| if c == column { !had } else { self.has(c) });
    }

    /// The columns of the table, with the name first and without the ones this platform cannot
    /// fill.
    pub fn shown(&self) -> impl Iterator<Item = Column> + '_ {
        let chosen = self.0.iter().copied().filter(|column| column.available());
        std::iter::once(Column::Name).chain(chosen)
    }
}

impl Serialize for Columns {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(|column| column.code()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn every_code_reads_back() {
        let codes: Vec<&str> = Column::CHOICES.iter().map(|c| c.code()).collect();
        assert_eq!(Columns::parse(&codes), Columns::of(|_| true));
    }

    #[test]
    fn a_column_goes_back_to_its_place() {
        let mut columns = Columns::default();
        columns.toggle(Column::Cpu);
        assert!(!columns.has(Column::Cpu));
        columns.toggle(Column::Cpu);
        assert_eq!(columns, Columns::default());
    }

    #[test]
    fn the_name_stays_with_nothing_chosen() {
        let shown: Vec<Column> = Columns::parse(&["nothing"]).shown().collect();
        assert_eq!(shown, vec![Column::Name]);
    }
}
