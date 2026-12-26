//! Named layout constants, from the design (`docs/design-system.md`). Views read sizes only from
//! here, never as a literal.

// The sizes of the standard components and the radius scale, shared with the other apps.
pub use telaio_ui::metrics::*;

/// Height of the title bar.
pub const TITLE_BAR_HEIGHT: f32 = 40.0;
/// Side of the logo in the title bar.
pub const TITLE_LOGO_SIZE: f32 = 20.0;
/// Side of the title bar's settings button.
pub const TITLE_BUTTON_SIZE: f32 = 28.0;
/// Height of a view of the title bar.
pub const NAV_HEIGHT: f32 = 26.0;
/// The search box of the title bar: its height, its widest and its narrowest.
pub const SEARCH_HEIGHT: f32 = 28.0;
pub const SEARCH_MAX_WIDTH: f32 = 310.0;
pub const SEARCH_MIN_WIDTH: f32 = 60.0;
/// Height of the status bar.
pub const STATUS_BAR_HEIGHT: f32 = 30.0;

/// Width of the column with the name and the value of each lane.
pub const LANE_HEADER_WIDTH: f32 = 232.0;
/// Space at the right of the charts, so the newest value is not on the edge.
pub const LANE_MARGIN_RIGHT: f32 = 16.0;
/// Padding of the rows of the window.
pub const ROW_PADDING: f32 = 14.0;
/// Height of the time ruler over the lanes.
pub const RULER_HEIGHT: f32 = 28.0;
/// Height of the row with the most active processes.
pub const BUSIEST_ROW_HEIGHT: f32 = 44.0;
/// Size of the value of the network over the Connections view.
pub const LANE_VALUE_SIZE: f32 = 21.0;
/// Height of a range button of the title bar.
pub const RANGE_HEIGHT: f32 = 22.0;
/// Size of the value of an open lane.
pub const LANE_VALUE_SIZE_OPEN: f32 = 32.0;
/// Height of the other lanes while one is open, and the least its chart gets.
pub const LANE_SMALL_HEIGHT: f32 = 40.0;
pub const OPEN_CHART_MIN_HEIGHT: f32 = 156.0;
/// Height of each part of an open lane, and the least it gets.
pub const PART_HEIGHT: f32 = 42.0;
pub const PART_MIN_HEIGHT: f32 = 30.0;
/// The heat map of the threads: its height, the least it gets, its columns and the space between
/// two cells.
pub const HEAT_HEIGHT: f32 = 204.0;
pub const HEAT_MIN_HEIGHT: f32 = 140.0;
pub const HEAT_COLUMNS: usize = 100;
pub const HEAT_GAP: f32 = 2.0;
/// Side of the icon of a lane.
pub const LANE_ICON_SIZE: f32 = 15.0;
/// Width of the lines of a chart: the main series, and the second one.
pub const CHART_LINE: f32 = 1.75;
pub const CHART_LINE_THIN: f32 = 1.25;
/// The columns of a chart of bars or dots, the width of one and the space between two dots.
pub const CHART_COLUMNS: usize = 124;
pub const CHART_BAR: f32 = 5.0;
pub const CHART_DOT_GAP: f32 = 3.0;
/// Side of the dot on the newest value, and the ring around it.
pub const CHART_LAST_DOT: f32 = 8.0;
pub const CHART_LAST_RING: f32 = 2.0;
/// Height of the label with the value under the pointer.
pub const CHIP_VALUE_HEIGHT: f32 = 20.0;

/// Size of the body text.
pub const TEXT_BASE: f32 = 13.0;
/// Size of the small text: labels, descriptions, legends.
pub const TEXT_SM: f32 = 12.0;
/// Size of the body text of rows.
pub const TEXT_ROW: f32 = 12.5;
/// Size of the text on the charts.
pub const TEXT_AXIS: f32 = 10.5;
/// Size of a value on a chart.
pub const TEXT_CHIP: f32 = 11.5;
/// The smallest window.
pub const MIN_WINDOW: (f32, f32) = (1024.0, 680.0);
/// The dashboard: the size of the value of a lane, of the memory and of the processor.
pub const BLOCK_VALUE_SIZE: f32 = 19.0;
pub const BLOCK_VALUE_SIZE_MEMORY: f32 = 26.0;
pub const BLOCK_VALUE_SIZE_CPU: f32 = 34.0;
/// Height of the marks of the time under the processor, and of the bar of the memory.
pub const TIME_ROW_HEIGHT: f32 = 20.0;
pub const MEMORY_SHARE_HEIGHT: f32 = 10.0;
/// The threads of the processor: the width of their part and with many of them, its header and its
/// foot, the number of a thread, its usage, its temperature, the share of the row its chart takes and the least
/// height of a row.
pub const CORES_WIDTH: f32 = 460.0;
pub const CORES_WIDTH_WIDE: f32 = 600.0;
/// The window those widths are for. In a wider one they grow as much as it does.
pub const CORES_WINDOW: f32 = 1280.0;
pub const CORES_HEADER_HEIGHT: f32 = 34.0;
pub const CORES_FOOT_HEIGHT: f32 = 30.0;
pub const CORE_NUMBER_WIDTH: f32 = 18.0;
pub const CORE_VALUE_WIDTH: f32 = 38.0;
pub const CORE_HEAT_WIDTH: f32 = 42.0;
pub const CORE_HEAT_WIDTH_MANY: f32 = 24.0;
pub const CORE_SPARK_SHARE: f32 = 0.82;
pub const CORE_ROW_MIN_HEIGHT: f32 = 14.0;
/// The larger figures of the threads: the width of the window and the height of a row they need,
/// their text and the widths of the number, the usage and the temperature.
pub const CORES_LARGE_WINDOW: f32 = 1440.0;
pub const CORE_ROW_LARGE_HEIGHT: f32 = 20.0;
pub const CORE_TEXT_LARGE: f32 = 14.0;
pub const CORE_NUMBER_WIDTH_LARGE: f32 = 20.0;
pub const CORE_VALUE_WIDTH_LARGE: f32 = 44.0;
pub const CORE_HEAT_WIDTH_LARGE: f32 = 51.0;
/// The most active programs: their header, a row and the columns.
pub const PROGRAM_HEADER_HEIGHT: f32 = 36.0;
pub const PROGRAM_ROW_HEIGHT: f32 = 26.0;
pub const PROGRAM_BAR_WIDTH: f32 = 90.0;
pub const PROGRAM_CPU_WIDTH: f32 = 64.0;
pub const PROGRAM_MEMORY_WIDTH: f32 = 82.0;
/// Height of the floating pill.
pub const PILL_HEIGHT: f32 = 40.0;
/// Height of the bar over a table.
pub const TABLE_BAR_HEIGHT: f32 = 46.0;
/// The Connections view: its lane, the bar of the selected one and the dot of a state.
pub const NETWORK_LANE_HEIGHT: f32 = 92.0;
pub const CONNECTION_BAR_HEIGHT: f32 = 52.0;
pub const STATE_DOT: f32 = 7.0;
/// The widest the filter by file gets in the bar over the table.
pub const FILTER_MAX_WIDTH: f32 = 420.0;
/// The Processes view: the indent of a row under another, a small chart and a memory bar.
pub const PROCESS_INDENT: f32 = 18.0;
pub const SPARK_HEIGHT: f32 = 22.0;
pub const MEMORY_BAR_HEIGHT: f32 = 6.0;
/// The panel of the selected process: its height until it is changed, the least it gets and the
/// most, as a share of the view; its header, its tabs, their search box and the names of its facts.
pub const PANEL_HEIGHT: f32 = 300.0;
pub const PANEL_MIN_HEIGHT: f32 = 170.0;
pub const PANEL_MAX_SHARE: f32 = 0.75;
pub const PANEL_HEADER_HEIGHT: f32 = 46.0;
pub const PANEL_TABS_HEIGHT: f32 = 40.0;
pub const PANEL_SEARCH_WIDTH: f32 = 260.0;
pub const PANEL_SEARCH_HEIGHT: f32 = 28.0;
pub const FACT_NAME_WIDTH: f32 = 112.0;
pub const STYLE_CARD_HEIGHT: f32 = 73.0;
pub const SELECT_WIDTH: f32 = 190.0;
