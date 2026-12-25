//! The gpui views. Kept thin: state and logic live in `crate::state`.

mod chart;
mod connections;
mod dashboard;
mod file_users;
mod flyout;
mod lanes;
mod logo;
mod open_lane;
mod palette;
mod pill;
mod process_panel;
mod processes;
mod root;
mod settings;
mod status_bar;
mod title_bar;
mod tray;
mod tray_icon;
mod update;
mod widgets;

pub use root::AppView;
