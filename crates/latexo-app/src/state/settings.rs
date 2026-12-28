//! Application settings, persisted to `<OS config dir>/latexo/settings.toml` and applied live:
//! there is no Save button, every change made in the Settings modal writes the file at once.
//!
//! Every field is read and validated on its own: a field of the wrong type or out of range falls
//! back to its own default instead of discarding the whole file, and an unknown key is ignored.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use latexo_core::Range;
use latexo_core::units::TemperatureUnit;
use latexo_sensors::control::Priority;
use serde::Serialize;
use telaio_ui::ColorTheme;

use super::columns::Columns;
use crate::theme::metrics::{
    CHARTS_SPLIT, CHARTS_SPLIT_MAX, CHARTS_SPLIT_MIN, PANEL_HEIGHT, PANEL_MIN_HEIGHT,
};

pub use telaio_app::language::LanguageChoice;
pub use telaio_app::logging::LogLevel;

/// Programs and their priority.
pub type Priorities = BTreeMap<String, Priority>;

/// The settings file, relative to the config directory.
const SETTINGS_FILE: &str = "settings.toml";

/// `<config dir>/latexo`, `None` when the OS does not report the config directory.
pub fn config_dir() -> Option<PathBuf> {
    telaio_app::paths::config_dir(&latexo_cli::IDENTITY)
}

/// Which theme mode the app follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// Follow the OS light/dark setting.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl From<ThemeChoice> for telaio_ui::ThemeChoice {
    fn from(choice: ThemeChoice) -> Self {
        match choice {
            ThemeChoice::System => telaio_ui::ThemeChoice::System,
            ThemeChoice::Light => telaio_ui::ThemeChoice::Light,
            ThemeChoice::Dark => telaio_ui::ThemeChoice::Dark,
        }
    }
}

/// How often the machine is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum Interval {
    /// Every half second.
    #[serde(rename = "0.5s")]
    HalfSecond,
    /// Every second, the default.
    #[default]
    #[serde(rename = "1s")]
    OneSecond,
    /// Every two seconds.
    #[serde(rename = "2s")]
    TwoSeconds,
    /// Every five seconds.
    #[serde(rename = "5s")]
    FiveSeconds,
}

impl Interval {
    /// Every interval, shortest first.
    pub const ALL: [Interval; 4] = [
        Interval::HalfSecond,
        Interval::OneSecond,
        Interval::TwoSeconds,
        Interval::FiveSeconds,
    ];

    /// The length in seconds.
    pub fn secs(self) -> f64 {
        match self {
            Interval::HalfSecond => 0.5,
            Interval::OneSecond => 1.0,
            Interval::TwoSeconds => 2.0,
            Interval::FiveSeconds => 5.0,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Interval::HalfSecond => "0.5s",
            Interval::OneSecond => "1s",
            Interval::TwoSeconds => "2s",
            Interval::FiveSeconds => "5s",
        }
    }
}

/// How every chart is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChartStyle {
    /// A line with a soft area under it, the default.
    #[default]
    Line,
    /// One thin bar per sample.
    Bars,
    /// A flat value between samples.
    Steps,
    /// Columns of dots.
    Dots,
}

impl ChartStyle {
    /// Every style, in the order of the selector.
    pub const ALL: [ChartStyle; 4] = [
        ChartStyle::Line,
        ChartStyle::Bars,
        ChartStyle::Steps,
        ChartStyle::Dots,
    ];
}

/// How the main view shows the threads of the processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ThreadsView {
    /// A row per thread, with its usage as a meter, the default.
    #[default]
    Meters,
    /// A row per thread, with its usage over the time of the charts.
    Heatmap,
    /// A tile per thread.
    Tiles,
    /// A bar per thread, and what stands out.
    Summary,
}

impl ThreadsView {
    /// Every view, in the order of the selector.
    pub const ALL: [ThreadsView; 4] = [
        ThreadsView::Meters,
        ThreadsView::Heatmap,
        ThreadsView::Tiles,
        ThreadsView::Summary,
    ];

    /// Its name in the file.
    pub fn code(self) -> &'static str {
        match self {
            ThreadsView::Meters => "meters",
            ThreadsView::Heatmap => "heatmap",
            ThreadsView::Tiles => "tiles",
            ThreadsView::Summary => "summary",
        }
    }
}

/// The temperature unit, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TemperatureChoice {
    /// Degrees Celsius.
    #[default]
    Celsius,
    /// Degrees Fahrenheit.
    Fahrenheit,
}

impl From<TemperatureChoice> for TemperatureUnit {
    fn from(choice: TemperatureChoice) -> Self {
        match choice {
            TemperatureChoice::Celsius => TemperatureUnit::Celsius,
            TemperatureChoice::Fahrenheit => TemperatureUnit::Fahrenheit,
        }
    }
}

/// The chart range, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum RangeChoice {
    /// One minute.
    #[serde(rename = "1m")]
    OneMinute,
    /// Five minutes.
    #[default]
    #[serde(rename = "5m")]
    FiveMinutes,
    /// Fifteen minutes.
    #[serde(rename = "15m")]
    FifteenMinutes,
    /// One hour.
    #[serde(rename = "1h")]
    OneHour,
    /// Six hours.
    #[serde(rename = "6h")]
    SixHours,
    /// A day.
    #[serde(rename = "24h")]
    Day,
}

impl From<RangeChoice> for Range {
    fn from(choice: RangeChoice) -> Self {
        match choice {
            RangeChoice::OneMinute => Range::OneMinute,
            RangeChoice::FiveMinutes => Range::FiveMinutes,
            RangeChoice::FifteenMinutes => Range::FifteenMinutes,
            RangeChoice::OneHour => Range::OneHour,
            RangeChoice::SixHours => Range::SixHours,
            RangeChoice::Day => Range::Day,
        }
    }
}

impl From<Range> for RangeChoice {
    fn from(range: Range) -> Self {
        match range {
            Range::OneMinute => RangeChoice::OneMinute,
            Range::FiveMinutes => RangeChoice::FiveMinutes,
            Range::FifteenMinutes => RangeChoice::FifteenMinutes,
            Range::OneHour => RangeChoice::OneHour,
            Range::SixHours => RangeChoice::SixHours,
            Range::Day => RangeChoice::Day,
        }
    }
}

/// How long the minute history is kept on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum HistoryKeep {
    /// Only the last hour, in memory; nothing is written.
    #[serde(rename = "1h")]
    OneHour,
    /// A day, the default.
    #[default]
    #[serde(rename = "24h")]
    Day,
}

impl HistoryKeep {
    /// Every choice, shortest first.
    pub const ALL: [HistoryKeep; 2] = [HistoryKeep::OneHour, HistoryKeep::Day];

    /// The minutes kept on disk, 0 for none.
    pub fn minutes(self) -> usize {
        match self {
            HistoryKeep::OneHour => 0,
            HistoryKeep::Day => 24 * 60,
        }
    }

    /// Whether the charts may show `range`.
    pub fn allows(self, range: Range) -> bool {
        range.secs() <= (self.minutes() as f64 * 60.0).max(3600.0)
    }

    fn code(self) -> &'static str {
        match self {
            HistoryKeep::OneHour => "1h",
            HistoryKeep::Day => "24h",
        }
    }
}

fn serialize_color_theme<S: serde::Serializer>(
    theme: &ColorTheme,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(theme.key())
}

/// Every setting.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    /// The UI language.
    pub language: LanguageChoice,
    /// The theme mode.
    pub theme: ThemeChoice,
    /// The colors of the interface. Those of the charts do not change.
    #[serde(serialize_with = "serialize_color_theme")]
    pub color_theme: ColorTheme,
    /// Whether the window has rounded corners, only on Linux.
    pub rounded_corners: bool,
    /// How often the machine is read.
    pub interval: Interval,
    /// How long the minute history is kept.
    pub history_keep: HistoryKeep,
    /// Keep the most active processes of each minute with the history.
    pub keep_processes: bool,
    /// Read the machine less often while no chart is in sight.
    pub slow_when_hidden: bool,
    /// How every chart is drawn.
    pub chart_style: ChartStyle,
    /// How the main view shows the threads of the processor.
    pub threads_view: ThreadsView,
    /// Whether the main view draws the processor and the GPU as tall as what they show, instead of
    /// up to 100 %.
    pub fit_scale: bool,
    /// The share of the height of the main view the processor takes.
    pub charts_split: f32,
    /// The range every chart shows.
    pub range: RangeChoice,
    /// °C or °F.
    pub temperature_unit: TemperatureChoice,
    /// Start Latexo when the user logs in.
    pub start_at_login: bool,
    /// Show the floating pill, always above the other windows.
    pub floating_pill: bool,
    /// Show an icon in the tray (the notification area).
    pub tray_icon: bool,
    /// Look for a new version at startup (only in builds with the updater).
    pub check_updates: bool,
    /// The log level.
    pub log_level: LogLevel,
    /// The height of the panel of the selected process.
    pub process_panel_height: f32,
    /// The columns of the table of processes, besides the name.
    pub process_columns: Columns,
    /// The priority some programs get every time they open, by the name of their process.
    pub priorities: Priorities,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LanguageChoice::default(),
            theme: ThemeChoice::default(),
            color_theme: ColorTheme::BlueMoon,
            rounded_corners: true,
            interval: Interval::default(),
            history_keep: HistoryKeep::default(),
            keep_processes: true,
            slow_when_hidden: true,
            chart_style: ChartStyle::default(),
            threads_view: ThreadsView::default(),
            fit_scale: true,
            charts_split: CHARTS_SPLIT,
            range: RangeChoice::default(),
            temperature_unit: TemperatureChoice::default(),
            start_at_login: false,
            floating_pill: false,
            tray_icon: true,
            check_updates: true,
            log_level: LogLevel::default(),
            process_panel_height: PANEL_HEIGHT,
            process_columns: Columns::default(),
            priorities: Priorities::new(),
        }
    }
}

/// Loads the settings, or the defaults when the folder is unknown, the file is missing or it is
/// not valid TOML.
pub fn load_settings() -> Settings {
    config_dir().map_or_else(Settings::default, |base| read_settings(&base))
}

/// Writes the settings. Failures are logged: the change stays applied for this session.
pub fn save_settings(settings: &Settings) {
    if let Some(base) = config_dir() {
        write_settings(&base, settings);
    }
}

/// The path of the settings file, `None` when the config folder is unknown.
pub fn settings_path() -> Option<PathBuf> {
    config_dir().map(|base| base.join(SETTINGS_FILE))
}

fn write_settings(base: &Path, settings: &Settings) {
    if let Err(error) = fs::create_dir_all(base) {
        log::warn!("could not create {}: {error}", base.display());
        return;
    }
    let text = match toml::to_string_pretty(settings) {
        Ok(text) => text,
        Err(error) => {
            log::warn!("could not serialize the settings: {error}");
            return;
        }
    };
    let path = base.join(SETTINGS_FILE);
    if let Err(error) = fs::write(&path, text) {
        log::warn!("could not save {}: {error}", path.display());
    }
}

fn read_settings(base: &Path) -> Settings {
    match fs::read_to_string(base.join(SETTINGS_FILE)) {
        Ok(content) => parse_settings(&content),
        Err(_) => Settings::default(),
    }
}

/// One enum field: the variant whose stored name is `text`, case-insensitive.
fn parse_choice<T: Copy>(text: &str, all: &[T], name: impl Fn(T) -> &'static str) -> Option<T> {
    let text = text.trim().to_ascii_lowercase();
    all.iter().copied().find(|choice| name(*choice) == text)
}

fn parse_settings(content: &str) -> Settings {
    let mut settings = Settings::default();
    let Ok(table) = content.parse::<toml::Table>() else {
        log::warn!("settings.toml is not valid TOML, using the defaults");
        return settings;
    };
    let text = |key: &str| table.get(key).and_then(toml::Value::as_str);
    let flag = |key: &str| table.get(key).and_then(toml::Value::as_bool);
    if let Some(value) = text("language").and_then(LanguageChoice::parse) {
        settings.language = value;
    }
    if let Some(value) = text("theme").and_then(|t| {
        parse_choice(
            t,
            &[ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark],
            |c| match c {
                ThemeChoice::System => "system",
                ThemeChoice::Light => "light",
                ThemeChoice::Dark => "dark",
            },
        )
    }) {
        settings.theme = value;
    }
    if let Some(value) = text("color_theme").and_then(ColorTheme::parse) {
        settings.color_theme = value;
    }
    if let Some(value) =
        text("interval").and_then(|t| parse_choice(t, &Interval::ALL, Interval::code))
    {
        settings.interval = value;
    }
    if let Some(value) =
        text("history_keep").and_then(|t| parse_choice(t, &HistoryKeep::ALL, HistoryKeep::code))
    {
        settings.history_keep = value;
    }
    if let Some(value) = text("chart_style").and_then(|t| {
        parse_choice(t, &ChartStyle::ALL, |c| match c {
            ChartStyle::Line => "line",
            ChartStyle::Bars => "bars",
            ChartStyle::Steps => "steps",
            ChartStyle::Dots => "dots",
        })
    }) {
        settings.chart_style = value;
    }
    if let Some(value) =
        text("threads_view").and_then(|t| parse_choice(t, &ThreadsView::ALL, ThreadsView::code))
    {
        settings.threads_view = value;
    }
    if let Some(value) = flag("fit_scale") {
        settings.fit_scale = value;
    }
    if let Some(value) = table.get("charts_split").and_then(as_f32)
        && (CHARTS_SPLIT_MIN..=CHARTS_SPLIT_MAX).contains(&value)
    {
        settings.charts_split = value;
    }
    if let Some(value) = text("range").and_then(|t| {
        let all = [
            RangeChoice::OneMinute,
            RangeChoice::FiveMinutes,
            RangeChoice::FifteenMinutes,
            RangeChoice::OneHour,
            RangeChoice::SixHours,
            RangeChoice::Day,
        ];
        parse_choice(t, &all, |c| match c {
            RangeChoice::OneMinute => "1m",
            RangeChoice::FiveMinutes => "5m",
            RangeChoice::FifteenMinutes => "15m",
            RangeChoice::OneHour => "1h",
            RangeChoice::SixHours => "6h",
            RangeChoice::Day => "24h",
        })
    }) {
        settings.range = value;
    }
    if let Some(value) = text("temperature_unit").and_then(|t| {
        parse_choice(
            t,
            &[TemperatureChoice::Celsius, TemperatureChoice::Fahrenheit],
            |c| match c {
                TemperatureChoice::Celsius => "celsius",
                TemperatureChoice::Fahrenheit => "fahrenheit",
            },
        )
    }) {
        settings.temperature_unit = value;
    }
    if let Some(value) = flag("keep_processes") {
        settings.keep_processes = value;
    }
    if let Some(value) = flag("slow_when_hidden") {
        settings.slow_when_hidden = value;
    }
    if let Some(value) = flag("start_at_login") {
        settings.start_at_login = value;
    }
    if let Some(value) = flag("rounded_corners") {
        settings.rounded_corners = value;
    }
    if let Some(value) = flag("floating_pill") {
        settings.floating_pill = value;
    }
    if let Some(value) = flag("tray_icon") {
        settings.tray_icon = value;
    }
    if let Some(value) = flag("check_updates") {
        settings.check_updates = value;
    }
    if let Some(value) = text("log_level").and_then(LogLevel::parse) {
        settings.log_level = value;
    }
    if let Some(value) = table.get("process_panel_height").and_then(as_f32)
        && value >= PANEL_MIN_HEIGHT
    {
        settings.process_panel_height = value;
    }
    if let Some(names) = table.get("process_columns").and_then(toml::Value::as_array) {
        let names: Vec<&str> = names.iter().filter_map(toml::Value::as_str).collect();
        settings.process_columns = Columns::parse(&names);
    }
    if let Some(priorities) = table.get("priorities").and_then(toml::Value::as_table) {
        settings.priorities = priorities
            .iter()
            .filter_map(|(name, value)| Some((name.clone(), value.clone().try_into().ok()?)))
            .collect();
    }
    if !settings.history_keep.allows(settings.range.into()) {
        settings.range = RangeChoice::OneHour;
    }
    settings
}

fn as_f32(value: &toml::Value) -> Option<f32> {
    value
        .as_float()
        .map(|v| v as f32)
        .or_else(|| value.as_integer().map(|v| v as f32))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_missing_or_broken_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_settings(dir.path()), Settings::default());
        assert_eq!(parse_settings("not = [toml"), Settings::default());
    }

    #[test]
    fn saved_settings_read_back_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings {
            language: LanguageChoice::Gl,
            theme: ThemeChoice::Dark,
            color_theme: ColorTheme::Graphite,
            rounded_corners: false,
            interval: Interval::TwoSeconds,
            history_keep: HistoryKeep::OneHour,
            keep_processes: false,
            slow_when_hidden: false,
            chart_style: ChartStyle::Steps,
            threads_view: ThreadsView::Heatmap,
            fit_scale: false,
            charts_split: 0.5,
            range: RangeChoice::OneHour,
            temperature_unit: TemperatureChoice::Fahrenheit,
            start_at_login: true,
            floating_pill: true,
            tray_icon: false,
            check_updates: false,
            log_level: LogLevel::Debug,
            process_panel_height: 412.0,
            process_columns: Columns::parse(&["cpu", "threads"]),
            priorities: Priorities::from([("rustc".to_string(), Priority::Low)]),
        };
        write_settings(dir.path(), &settings);
        assert_eq!(read_settings(dir.path()), settings);
    }

    #[test]
    fn each_field_falls_back_on_its_own() {
        let settings = parse_settings(
            "theme = \"purple\"\ninterval = \"5s\"\nprocess_panel_height = 3\ncharts_split = 0.9\nthreads_view = \"pie\"\n",
        );
        assert_eq!(settings.theme, ThemeChoice::System);
        assert_eq!(settings.interval, Interval::FiveSeconds);
        assert_eq!(settings.process_panel_height, PANEL_HEIGHT);
        assert_eq!(settings.charts_split, CHARTS_SPLIT);
        assert_eq!(settings.threads_view, ThreadsView::Meters);
    }

    #[test]
    fn the_week_of_0_1_0_becomes_a_day() {
        let settings = parse_settings("history_keep = \"7d\"\nrange = \"7d\"\nhidden_lanes = []\n");
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn the_resources_and_the_price_of_0_1_0_are_ignored() {
        let settings = parse_settings(
            "lanes = [\"gpu\", \"energy\"]\nhidden_charts = [\"cpu\"]\nenergy_price = 0.25\ncurrency = \"$\"\n",
        );
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn the_alert_rules_of_0_1_0_are_ignored() {
        let settings = parse_settings(
            "theme = \"dark\"\nsystem_notifications = true\n\n[[alert]]\nenabled = true\nmetric = \"cpu_usage\"\n",
        );
        let expected = Settings {
            theme: ThemeChoice::Dark,
            ..Settings::default()
        };
        assert_eq!(settings, expected);
    }
}
