//! The views of the title bar, and the `LATEXO_OPEN` debug hook that starts on one of them.

use super::lane::Lane;

/// One view of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Screen {
    /// The lanes, the default.
    #[default]
    Charts,
    /// The process table.
    Processes,
    /// Which process uses each port.
    Connections,
    /// Alert rules and their history.
    Alerts,
}

impl Screen {
    /// Every view, in the order of the title bar.
    pub const ALL: [Screen; 4] = [
        Screen::Charts,
        Screen::Processes,
        Screen::Connections,
        Screen::Alerts,
    ];

    /// The name used by the debug hook and in the logs.
    pub fn code(self) -> &'static str {
        match self {
            Screen::Charts => "charts",
            Screen::Processes => "processes",
            Screen::Connections => "connections",
            Screen::Alerts => "alerts",
        }
    }

    /// The view named `code`, case-insensitive.
    pub fn parse(code: &str) -> Option<Self> {
        let code = code.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|screen| screen.code() == code)
    }
}

/// One category of the Settings modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsCategory {
    /// The appearance and the language.
    #[default]
    General,
    /// The style and the lanes.
    Charts,
    /// The interval and the history.
    Reading,
    /// The start, the tray and the notifications.
    System,
    /// About Latexo.
    About,
}

impl SettingsCategory {
    /// Every category, from top to bottom.
    pub const ALL: [SettingsCategory; 5] = [
        SettingsCategory::General,
        SettingsCategory::Charts,
        SettingsCategory::Reading,
        SettingsCategory::System,
        SettingsCategory::About,
    ];

    fn parse(code: &str) -> Option<Self> {
        Some(match code.trim().to_ascii_lowercase().as_str() {
            "settings" => SettingsCategory::General,
            "settings-charts" => SettingsCategory::Charts,
            "settings-reading" => SettingsCategory::Reading,
            "settings-system" => SettingsCategory::System,
            "about" => SettingsCategory::About,
            _ => return None,
        })
    }
}

/// The category of the `LATEXO_OPEN` debug hook, which starts with the Settings modal open.
pub fn startup_settings() -> Option<SettingsCategory> {
    SettingsCategory::parse(&std::env::var("LATEXO_OPEN").ok()?)
}

/// The lane of the `LATEXO_OPEN` debug hook, which starts open in the charts.
pub fn startup_lane() -> Option<Lane> {
    Lane::parse(&std::env::var("LATEXO_OPEN").ok()?)
}

/// The view of the `LATEXO_OPEN` debug hook, `None` when it is unset or unknown.
pub fn startup_screen() -> Option<Screen> {
    let value = std::env::var("LATEXO_OPEN").ok()?;
    let screen = Screen::parse(&value);
    let known = startup_lane().is_some() || startup_settings().is_some() || opens_flyout();
    if screen.is_none() && !known {
        log::warn!("ignoring LATEXO_OPEN={value:?}: not a view");
    }
    screen
}

/// Whether the `LATEXO_OPEN=flyout` debug hook asks for the tray flyout at startup.
pub fn opens_flyout() -> bool {
    std::env::var("LATEXO_OPEN").is_ok_and(|value| value.trim().eq_ignore_ascii_case("flyout"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_view_parses_back_from_its_code() {
        for screen in Screen::ALL {
            assert_eq!(Screen::parse(screen.code()), Some(screen));
        }
        assert_eq!(Screen::parse(" Charts "), Some(Screen::Charts));
        assert_eq!(Screen::parse("nope"), None);
        for lane in Lane::ALL {
            assert_eq!(Lane::parse(lane.code()), Some(lane));
            assert_eq!(Screen::parse(lane.code()), None);
        }
    }
}
