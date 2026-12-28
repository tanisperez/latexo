//! The gpui views. Kept thin: state and logic live in `crate::state`.

mod chart;
mod connections;
mod dashboard;
mod disks;
mod file_filter;
mod flyout;
mod icons;
mod lanes;
mod logo;
mod memory;
mod network;
mod open_lane;
mod palette;
mod panel_state;
mod panel_tables;
mod pill;
mod pressure;
mod process_panel;
mod processes;
mod root;
mod settings;
mod status_bar;
mod suggestions;
mod threads;
mod title_bar;
mod tray;
mod tray_icon;
mod update;
mod widgets;

pub use root::AppView;
