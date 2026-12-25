//! What has to be read for what is in sight, besides what every sample has.

use latexo_sensors::Wants;

use super::lane::Lane;
use super::nav::Screen;

/// How often the processes are read with the charts, which only name the most active ones, in
/// seconds.
const PROCESSES_WITH_CHARTS: f64 = 2.0;

/// What the sampler reads for `screen`, with the lane `open` in the charts.
pub fn needs(screen: Screen, open: Option<Lane>) -> Wants {
    Wants {
        processes_every: match screen {
            Screen::Processes => 0.0,
            Screen::Charts | Screen::Connections => PROCESSES_WITH_CHARTS,
        },
        gpu_engines: screen == Screen::Charts && open == Some(Lane::Gpu),
    }
}
