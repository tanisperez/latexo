//! What has to be read for what is in sight: a hidden lane costs nothing, unless an alert rule
//! looks at it.

use latexo_core::alerts::Metric;
use latexo_sensors::Wants;

use super::lane::Lane;
use super::nav::Screen;
use super::settings::Settings;

/// How often the processes are read, in seconds: with the charts, which only name the most active
/// ones, and without anything that shows them.
const PROCESSES_WITH_CHARTS: f64 = 2.0;
const PROCESSES_HIDDEN: f64 = 10.0;

/// What the sampler reads for `screen`, with the lane `open` in the charts.
pub fn needs(settings: &Settings, screen: Screen, open: Option<Lane>) -> Wants {
    let lane = |lane: Lane| settings.shown_lanes().any(|shown| shown == lane);
    let alert = |metrics: &[Metric]| {
        settings
            .alerts
            .iter()
            .any(|rule| rule.enabled && metrics.contains(&rule.metric))
    };
    let charts = screen == Screen::Charts;
    Wants {
        processes_every: match screen {
            Screen::Processes => 0.0,
            Screen::Charts | Screen::Connections => PROCESSES_WITH_CHARTS,
            Screen::Alerts => PROCESSES_HIDDEN,
        },
        // Its power is part of the machine's.
        gpu: lane(Lane::Gpu)
            || lane(Lane::Energy)
            || alert(&[Metric::GpuTemperature, Metric::Power]),
        gpu_engines: charts && open == Some(Lane::Gpu),
        disk: lane(Lane::Disk) || alert(&[Metric::DiskUsage]),
        network: lane(Lane::Network),
        sensors: lane(Lane::Temperature)
            || alert(&[
                Metric::CpuTemperature,
                Metric::GpuTemperature,
                Metric::FanSpeed,
            ]),
        power: lane(Lane::Energy) || alert(&[Metric::Power]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_lane_is_read_only_for_an_alert() {
        let mut settings = Settings::default();
        settings.alerts.clear();
        for lane in [Lane::Gpu, Lane::Disk, Lane::Temperature, Lane::Energy] {
            settings.show_lane(lane, false);
        }
        let wants = needs(&settings, Screen::Charts, None);
        assert!(wants.network);
        assert!(!wants.gpu && !wants.disk && !wants.sensors && !wants.power);

        settings.alerts = latexo_core::alerts::default_rules();
        settings
            .alerts
            .retain(|rule| rule.metric == Metric::DiskUsage);
        for rule in &mut settings.alerts {
            rule.enabled = true;
        }
        let wants = needs(&settings, Screen::Charts, None);
        assert!(wants.disk && !wants.sensors);
    }
}
