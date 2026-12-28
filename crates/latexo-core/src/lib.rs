//! The domain model of Latexo, with no IO and no `gpui`: what one sample of the machine holds
//! ([`sample`]), the history of every series ([`history`]) and its averages per minute
//! ([`minutes`]), its lines on a chart ([`trace`]), the process list ([`process`]), how it
//! is searched ([`search`]), what each process sends and receives ([`traffic`]), its last minute
//! ([`tracks`]) and who was the most active at each moment ([`busiest`]), and the units the values are shown in ([`units`]).
//!
//! `latexo-sensors` fills a [`sample::Sample`] once per interval; the app keeps the history and
//! draws it. Everything here is plain data and plain functions, unit tested without a machine.

pub mod busiest;
pub mod connections;
pub mod environment;
pub mod hardware;
pub mod history;
pub mod minutes;
pub mod process;
pub mod sample;
pub mod search;
pub mod threads;
pub mod trace;
pub mod tracks;
pub mod traffic;
pub mod units;

pub use history::{History, Range, Series, SeriesKey};
pub use sample::{
    CoreSample, CpuSample, Device, DiskIo, Fan, GpuEngine, GpuSample, Interface, MemorySample,
    NetworkSample, Pressure, Sample, Sensor, SensorKind, Stall, SystemInfo, Volume,
};
