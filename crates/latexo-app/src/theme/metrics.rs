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
/// The list under the search of the processes: its width, a row and the name of a field.
pub const SUGGESTIONS_WIDTH: f32 = 440.0;
pub const SUGGESTION_ROW_HEIGHT: f32 = 30.0;
pub const SUGGESTION_NAME_WIDTH: f32 = 84.0;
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
/// The least height of a chart with a label at its top, and with another one at its bottom.
pub const CHART_LABEL_HEIGHT: f32 = 18.0;
pub const CHART_TWO_LABELS_HEIGHT: f32 = 38.0;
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
/// The share of the height the processor takes, the least and the most.
pub const CHARTS_SPLIT: f32 = 0.34;
pub const CHARTS_SPLIT_MIN: f32 = 0.24;
pub const CHARTS_SPLIT_MAX: f32 = 0.68;
/// The threads of the processor: the width of their part and with many of them, its header and its
/// foot, the number of a thread, its usage, its temperature and the least and the most height of a
/// row.
pub const CORES_WIDTH: f32 = 460.0;
pub const CORES_WIDTH_WIDE: f32 = 600.0;
/// The window those widths are for. In a wider one they grow as much as it does.
pub const CORES_WINDOW: f32 = 1280.0;
pub const CORES_HEADER_HEIGHT: f32 = 38.0;
pub const CORES_FOOT_HEIGHT: f32 = 30.0;
/// From this width on, the header of the threads also says how many there are.
pub const CORES_COUNT_WIDTH: f32 = 520.0;
pub const CORE_NUMBER_WIDTH: f32 = 18.0;
pub const CORE_VALUE_WIDTH: f32 = 38.0;
pub const CORE_HEAT_WIDTH: f32 = 42.0;
pub const CORE_HEAT_WIDTH_MANY: f32 = 24.0;
pub const CORE_ROW_MIN_HEIGHT: f32 = 14.0;
pub const CORE_ROW_MAX_HEIGHT: f32 = 36.0;
/// The share of its row a meter takes, with many threads too, and a strip of the heat map.
pub const METER_SHARE: f32 = 0.42;
pub const METER_SHARE_MANY: f32 = 0.55;
pub const STRIP_SHARE: f32 = 0.78;
/// A segment of a meter and the space between two.
pub const METER_SEGMENT: f32 = 5.0;
pub const METER_GAP: f32 = 2.0;
/// The tiles of the threads: the space between two, the bar of the usage, the height one needs for
/// two lines and for larger figures, and the size of those.
pub const TILE_GAP: f32 = 5.0;
pub const TILE_GAP_MANY: f32 = 3.0;
pub const TILE_BAR_HEIGHT: f32 = 4.0;
pub const TILE_TALL_HEIGHT: f32 = 50.0;
pub const TILE_LARGE_HEIGHT: f32 = 64.0;
pub const TILE_TEXT_LARGE: f32 = 22.0;
pub const TILE_TEXT: f32 = 18.0;
/// The summary of the threads: its facts, the height of one and of the mark of a temperature.
pub const SUMMARY_WIDTH: f32 = 170.0;
pub const SUMMARY_FACT_HEIGHT: f32 = 37.0;
pub const SUMMARY_HEAT_HEIGHT: f32 = 5.0;
/// Side of the squares of the legend of the temperatures.
pub const LEGEND_DOT: f32 = 8.0;
/// The figures at the right of the chart of the memory: their width, in a wide part and in a narrow
/// one, how wide that is, the space between them, a row, and a module, with up to two and with more.
pub const MEMORY_WIDTH: f32 = 260.0;
pub const MEMORY_WIDTH_NARROW: f32 = 200.0;
pub const MEMORY_WIDE: f32 = 640.0;
pub const MEMORY_GAP: f32 = 9.0;
pub const MEMORY_ROW_HEIGHT: f32 = 26.0;
pub const MODULE_WIDTH: f32 = 20.0;
pub const MODULE_WIDTH_MANY: f32 = 9.0;
/// The header of a block with the largest value, and the line with the model under it.
pub const BLOCK_HEADER_HEIGHT: f32 = 45.0;
pub const MODEL_LINE_HEIGHT: f32 = 22.0;
/// The tiles of the disks: their height, the space between them, the button for the rest, the
/// least width of one, with that button too, and the ones that fit the connection, the activity,
/// both and the size.
pub const DISK_TILE_HEIGHT: f32 = 52.0;
pub const DISK_TILE_GAP: f32 = 6.0;
pub const DISK_MORE_WIDTH: f32 = 52.0;
pub const DISK_TILE_MIN: f32 = 76.0;
pub const DISK_TILE_MIN_MORE: f32 = 85.0;
pub const DISK_TILE_SHORT: f32 = 94.0;
pub const DISK_TILE_ACTIVITY: f32 = 104.0;
pub const DISK_TILE_CONNECTION: f32 = 150.0;
pub const DISK_TILE_SIZE: f32 = 190.0;
/// The table of the disks in their lane: its header, a row, its bars and a percentage.
pub const DISK_HEADER_HEIGHT: f32 = 28.0;
pub const DISK_ROW_HEIGHT: f32 = 26.0;
pub const DISK_BAR_HEIGHT: f32 = 7.0;
pub const DISK_SHARE_WIDTH: f32 = 36.0;
/// Size of the figures of the disks, and of their rates.
pub const DISK_TEXT: f32 = 11.5;
pub const DISK_TEXT_SM: f32 = 11.0;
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
pub const PROGRAM_BAR_WIDTH: f32 = 120.0;
pub const PROGRAM_CPU_WIDTH: f32 = 64.0;
pub const PROGRAM_MEMORY_WIDTH: f32 = 82.0;
/// The band of what waits along the bottom of a chart, and the open resource with the three: the
/// least height of one and a row of their table.
pub const PRESSURE_BAND_HEIGHT: f32 = 4.0;
pub const PRESSURE_LANE_MIN_HEIGHT: f32 = 90.0;
pub const PRESSURE_ROW_HEIGHT: f32 = 28.0;
/// The table of the programs that use the network: its header, a row and its bar.
pub const TRAFFIC_HEADER_HEIGHT: f32 = 30.0;
pub const TRAFFIC_ROW_HEIGHT: f32 = 28.0;
pub const TRAFFIC_BAR_HEIGHT: f32 = 6.0;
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
/// The icon before the name of a process, and the sign of the ones that have none.
pub const PROCESS_ICON: f32 = 16.0;
pub const PROCESS_GLYPH: f32 = 14.0;
pub const SPARK_HEIGHT: f32 = 22.0;
pub const MEMORY_BAR_HEIGHT: f32 = 6.0;
/// The figure at the right of a memory bar, and the menu of the columns.
pub const MEMORY_FIGURE_WIDTH: f32 = 70.0;
pub const COLUMNS_MENU_WIDTH: f32 = 256.0;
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
