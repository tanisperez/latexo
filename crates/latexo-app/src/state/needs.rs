//! What has to be read for what is in sight: a hidden lane costs nothing.

use latexo_sensors::Wants;

use super::lane::Lane;
use super::nav::Screen;
use super::settings::Settings;

/// How often the processes are read with the charts, which only name the most active ones, in
/// seconds.
const PROCESSES_WITH_CHARTS: f64 = 2.0;

/// What the sampler reads for `screen`, with the lane `open` in the charts.
pub fn needs(settings: &Settings, screen: Screen, open: Option<Lane>) -> Wants {
    let lane = |lane: Lane| settings.shown_lanes().any(|shown| shown == lane);
    let charts = screen == Screen::Charts;
    Wants {
        processes_every: match screen {
            Screen::Processes => 0.0,
            Screen::Charts | Screen::Connections => PROCESSES_WITH_CHARTS,
        },
        // Its power is part of the machine's.
        gpu: lane(Lane::Gpu) || lane(Lane::Energy),
        gpu_engines: charts && open == Some(Lane::Gpu),
        disk: lane(Lane::Disk),
        network: lane(Lane::Network),
        sensors: lane(Lane::Temperature),
        power: lane(Lane::Energy),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_lane_is_not_read() {
        let mut settings = Settings::default();
        for lane in [Lane::Gpu, Lane::Disk, Lane::Temperature, Lane::Energy] {
            settings.show_lane(lane, false);
        }
        let wants = needs(&settings, Screen::Charts, None);
        assert!(wants.network);
        assert!(!wants.gpu && !wants.disk && !wants.sensors && !wants.power);
    }
}
