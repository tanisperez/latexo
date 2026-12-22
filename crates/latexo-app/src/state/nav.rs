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
    /// Alert rules and their history.
    Alerts,
    /// Settings, inside the window.
    Settings,
    /// About Latexo.
    About,
}

impl Screen {
    /// The views of the title bar.
    pub const NAV: [Screen; 3] = [Screen::Charts, Screen::Processes, Screen::Alerts];
    /// Every view.
    const ALL: [Screen; 5] = [
        Screen::Charts,
        Screen::Processes,
        Screen::Alerts,
        Screen::Settings,
        Screen::About,
    ];

    /// The name used by the debug hook and in the logs.
    pub fn code(self) -> &'static str {
        match self {
            Screen::Charts => "charts",
            Screen::Processes => "processes",
            Screen::Alerts => "alerts",
            Screen::Settings => "settings",
            Screen::About => "about",
        }
    }

    /// The view named `code`, case-insensitive.
    pub fn parse(code: &str) -> Option<Self> {
        let code = code.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|screen| screen.code() == code)
    }
}

/// The lane of the `LATEXO_OPEN` debug hook, which starts open in the charts.
pub fn startup_lane() -> Option<Lane> {
    Lane::parse(&std::env::var("LATEXO_OPEN").ok()?)
}

/// The view of the `LATEXO_OPEN` debug hook, `None` when it is unset or unknown.
pub fn startup_screen() -> Option<Screen> {
    let value = std::env::var("LATEXO_OPEN").ok()?;
    let screen = Screen::parse(&value);
    if screen.is_none() && startup_lane().is_none() && !opens_flyout() {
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
