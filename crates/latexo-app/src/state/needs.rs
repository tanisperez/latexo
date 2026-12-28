//! What has to be read for what is in sight, besides what every sample has.

use latexo_sensors::Wants;

use super::columns::Column;
use super::lane::Lane;
use super::nav::Screen;
use super::settings::Settings;

/// How often the processes are read with the charts, which only name the most active ones, in
/// seconds.
const PROCESSES_WITH_CHARTS: f64 = 2.0;
/// How often what each program receives and sends is read while nothing shows it, in seconds:
/// enough to miss few of the connections that open and close in between.
const TRAFFIC_OUT_OF_SIGHT: f64 = 10.0;

/// What the sampler reads for `screen`, with the lane `open` in the charts.
pub fn needs(screen: Screen, open: Option<Lane>, settings: &Settings) -> Wants {
    let table = screen == Screen::Processes;
    let lane = open.filter(|_| screen == Screen::Charts);
    let columns = &settings.process_columns;
    Wants {
        processes_every: match screen {
            Screen::Processes => 0.0,
            Screen::Charts | Screen::Connections => PROCESSES_WITH_CHARTS,
        },
        gpu_engines: lane == Some(Lane::Gpu),
        process_details: table && (columns.has(Column::Swap) || columns.has(Column::Threads)),
        traffic_every: match table || lane == Some(Lane::Network) {
            true => 0.0,
            false => TRAFFIC_OUT_OF_SIGHT,
        },
    }
}
