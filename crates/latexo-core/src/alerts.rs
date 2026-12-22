//! Alert rules: a metric over (or under) a threshold for a while fires once, and fires again only
//! after the condition has cleared. [`Watcher`] keeps that state between samples, and
//! [`AlertLog`] what fired, how far it went and how long it lasted, also between runs.

use serde::{Deserialize, Serialize};

use crate::history::{History, SeriesKey};
use crate::sample::Sample;

/// What a rule watches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    /// The processor temperature, °C.
    CpuTemperature,
    /// The hottest graphics card, °C.
    GpuTemperature,
    /// CPU usage, percent.
    CpuUsage,
    /// Memory usage, percent.
    MemoryUsage,
    /// The fullest volume, percent used.
    DiskUsage,
    /// The measured power of the machine, W.
    Power,
    /// The slowest fan, rpm (a stopped fan reads 0).
    FanSpeed,
}

impl Metric {
    /// Every metric, in the order of the rule editor.
    pub const ALL: [Metric; 7] = [
        Metric::CpuTemperature,
        Metric::GpuTemperature,
        Metric::CpuUsage,
        Metric::MemoryUsage,
        Metric::DiskUsage,
        Metric::Power,
        Metric::FanSpeed,
    ];

    /// The current value in `sample`, `None` when the machine does not report it.
    pub fn value(self, sample: &Sample) -> Option<f32> {
        match self {
            Metric::CpuTemperature => sample.cpu_temperature(),
            Metric::GpuTemperature => sample
                .gpus
                .iter()
                .filter_map(|gpu| gpu.temperature)
                .max_by(f32::total_cmp),
            Metric::CpuUsage => Some(sample.cpu.usage * 100.0),
            Metric::MemoryUsage => Some(sample.memory.usage() * 100.0),
            Metric::DiskUsage => sample
                .volumes
                .iter()
                .map(|volume| volume.usage() * 100.0)
                .max_by(f32::total_cmp),
            Metric::Power => sample.power.measured_total(),
            Metric::FanSpeed => sample
                .fans
                .iter()
                .map(|fan| fan.rpm as f32)
                .min_by(f32::total_cmp),
        }
    }
}

impl Metric {
    /// The value at `index` of a history, in the same unit as [`Metric::value`].
    pub fn at(self, history: &History, index: usize, memory_total: Option<u64>) -> Option<f32> {
        let of = |matches: fn(&SeriesKey) -> bool| {
            let keys = history.keys().filter(move |key| matches(key));
            keys.filter_map(|key| history.at(key, index))
        };
        match self {
            Metric::CpuTemperature => history.at(&SeriesKey::CpuTemperature, index),
            Metric::GpuTemperature => {
                of(|key| matches!(key, SeriesKey::GpuTemperature(_))).max_by(f32::total_cmp)
            }
            Metric::CpuUsage => Some(history.at(&SeriesKey::CpuUsage, index)? * 100.0),
            Metric::MemoryUsage => {
                let used = history.at(&SeriesKey::MemoryUsed, index)?;
                Some(used / memory_total.filter(|total| *total > 0)? as f32 * 100.0)
            }
            Metric::DiskUsage => Some(history.at(&SeriesKey::FullestVolume, index)? * 100.0),
            Metric::Power => history.at(&SeriesKey::PowerTotal, index),
            Metric::FanSpeed => of(|key| matches!(key, SeriesKey::Fan(_))).min_by(f32::total_cmp),
        }
    }
}

/// What happens when a rule fires.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertAction {
    /// A notification in the window and in the history.
    #[default]
    Notify,
    /// Only a line in the history.
    LogOnly,
}

/// One rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    /// Whether it is watched.
    pub enabled: bool,
    /// The metric.
    pub metric: Metric,
    /// Fires below the threshold instead of above it.
    #[serde(default)]
    pub below: bool,
    /// The threshold, in the metric's unit (°C, percent, W, rpm).
    pub threshold: f32,
    /// How long the condition must hold, in seconds.
    pub duration_secs: u32,
    /// What happens when it fires.
    #[serde(default)]
    pub action: AlertAction,
}

impl Rule {
    /// Whether `value` meets the condition.
    pub fn holds(&self, value: f32) -> bool {
        if self.below {
            value <= self.threshold
        } else {
            value >= self.threshold
        }
    }
}

/// The rules of a new install, from the design.
pub fn default_rules() -> Vec<Rule> {
    let rule = |metric, below, threshold, duration_secs, action| Rule {
        enabled: true,
        metric,
        below,
        threshold,
        duration_secs,
        action,
    };
    vec![
        rule(Metric::CpuTemperature, false, 90.0, 30, AlertAction::Notify),
        rule(Metric::GpuTemperature, false, 83.0, 60, AlertAction::Notify),
        rule(Metric::MemoryUsage, false, 90.0, 120, AlertAction::Notify),
        rule(Metric::DiskUsage, false, 90.0, 0, AlertAction::Notify),
        Rule {
            enabled: false,
            ..rule(Metric::Power, false, 300.0, 60, AlertAction::LogOnly)
        },
    ]
}

/// A rule that fired.
#[derive(Debug, Clone, PartialEq)]
pub struct Fired {
    /// The index of the rule.
    pub rule: usize,
    /// The value that fired it.
    pub value: f32,
}

/// The state of every rule between samples: since when each condition holds and whether it
/// already fired.
#[derive(Debug, Clone, Default)]
pub struct Watcher {
    states: Vec<RuleState>,
}

#[derive(Debug, Clone, Copy, Default)]
struct RuleState {
    since: Option<f64>,
    fired: bool,
}

impl Watcher {
    /// Checks `rules` against `sample` and returns the ones that fire now.
    pub fn check(&mut self, rules: &[Rule], sample: &Sample) -> Vec<Fired> {
        self.states.resize(rules.len(), RuleState::default());
        let now = sample.elapsed_secs;
        let mut fired = Vec::new();
        for (index, (rule, state)) in rules.iter().zip(self.states.iter_mut()).enumerate() {
            let value = rule
                .enabled
                .then(|| rule.metric.value(sample))
                .flatten()
                .filter(|value| rule.holds(*value));
            let Some(value) = value else {
                *state = RuleState::default();
                continue;
            };
            let since = *state.since.get_or_insert(now);
            if !state.fired && now - since >= f64::from(rule.duration_secs) {
                state.fired = true;
                fired.push(Fired { rule: index, value });
            }
        }
        fired
    }

    /// Whether the rule at `index` fired and still holds.
    fn holds(&self, index: usize) -> bool {
        self.states.get(index).is_some_and(|state| state.fired)
    }

    /// Starts over with the rule at `index`, which changed.
    pub fn changed(&mut self, index: usize) {
        if let Some(state) = self.states.get_mut(index) {
            *state = RuleState::default();
        }
    }

    /// Forgets the rule at `index`: the ones after it move up.
    pub fn removed(&mut self, index: usize) {
        if index < self.states.len() {
            self.states.remove(index);
        }
    }
}

/// The most alerts kept.
const LOG_SIZE: usize = 50;

/// One alert that fired.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertEvent {
    /// When it fired, in Unix seconds.
    pub at: f64,
    /// The last time it was seen to hold.
    pub until: f64,
    /// Whether it still held the last time the rule was checked.
    pub ongoing: bool,
    /// How far it went: the highest value, or the lowest of a rule that fires below.
    pub value: f32,
    /// The rule, as it was.
    pub rule: Rule,
}

impl AlertEvent {
    /// How long it has lasted, in seconds, with the time the condition held before it fired.
    pub fn lasted(&self) -> f64 {
        self.until - self.at + f64::from(self.rule.duration_secs)
    }

    fn of(&self, rule: &Rule) -> bool {
        self.rule.metric == rule.metric && self.rule.below == rule.below
    }
}

/// The alerts that fired, the newest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AlertLog {
    /// The alerts.
    #[serde(default, rename = "alert")]
    pub events: Vec<AlertEvent>,
}

impl AlertLog {
    /// Follows the alerts that still hold and adds the ones that `fired` now, at Unix time `now`.
    /// Returns the new ones. A disk that was already full when Latexo closed is the same alert,
    /// not a new one.
    pub fn push(
        &mut self,
        rules: &[Rule],
        watcher: &Watcher,
        fired: &[Fired],
        sample: &Sample,
        now: f64,
    ) -> Vec<AlertEvent> {
        for event in self.events.iter_mut().filter(|event| event.ongoing) {
            let found = rules.iter().position(|rule| rule.enabled && event.of(rule));
            let value = event.rule.metric.value(sample);
            match (found, value) {
                (Some(index), Some(value)) if watcher.holds(index) => {
                    event.until = now;
                    event.value = match event.rule.below {
                        true => event.value.min(value),
                        false => event.value.max(value),
                    };
                }
                // Back to normal, or without a rule.
                (Some(index), Some(value)) if !rules[index].holds(value) => event.ongoing = false,
                (None, _) => event.ongoing = false,
                // Not read yet, or not long enough: it is known later.
                _ => {}
            }
        }
        let mut new = Vec::new();
        for Fired { rule, value } in fired {
            let Some(rule) = rules.get(*rule) else {
                continue;
            };
            if self
                .events
                .iter()
                .any(|event| event.ongoing && event.of(rule))
            {
                continue;
            }
            new.push(AlertEvent {
                at: now,
                until: now,
                ongoing: true,
                value: *value,
                rule: rule.clone(),
            });
        }
        for event in &new {
            self.events.insert(0, event.clone());
        }
        self.events.truncate(LOG_SIZE);
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn at(secs: f64, cpu: f32) -> Sample {
        let mut sample = Sample {
            elapsed_secs: secs,
            ..Sample::default()
        };
        sample.cpu.usage = cpu;
        sample
    }

    fn cpu_rule() -> Rule {
        Rule {
            enabled: true,
            metric: Metric::CpuUsage,
            below: false,
            threshold: 80.0,
            duration_secs: 2,
            action: AlertAction::Notify,
        }
    }

    #[test]
    fn fires_once_after_the_duration_and_rearms_when_cleared() {
        let rules = [cpu_rule()];
        let mut watcher = Watcher::default();
        assert!(watcher.check(&rules, &at(0.0, 0.9)).is_empty());
        assert!(watcher.check(&rules, &at(1.0, 0.9)).is_empty());
        assert_eq!(watcher.check(&rules, &at(2.0, 0.95)).len(), 1);
        assert!(watcher.check(&rules, &at(3.0, 0.95)).is_empty());
        assert!(watcher.check(&rules, &at(4.0, 0.1)).is_empty());
        assert!(watcher.check(&rules, &at(5.0, 0.9)).is_empty());
        assert_eq!(watcher.check(&rules, &at(7.0, 0.9)).len(), 1);
    }

    #[test]
    fn a_changed_rule_starts_over_and_the_others_do_not() {
        let mut rules = vec![cpu_rule(), cpu_rule()];
        rules[1].duration_secs = 0;
        let mut watcher = Watcher::default();
        assert_eq!(watcher.check(&rules, &at(0.0, 0.9)).len(), 1);
        watcher.changed(0);
        assert!(watcher.check(&rules, &at(1.0, 0.9)).is_empty());
        watcher.removed(0);
        rules.remove(0);
        assert!(watcher.check(&rules, &at(2.0, 0.9)).is_empty());
    }

    #[test]
    fn the_log_follows_an_alert_until_it_clears() {
        let rules = [cpu_rule()];
        let (mut watcher, mut log) = (Watcher::default(), AlertLog::default());
        let mut run = |log: &mut AlertLog, secs: f64, cpu: f32| {
            let sample = at(secs, cpu);
            let fired = watcher.check(&rules, &sample);
            log.push(&rules, &watcher, &fired, &sample, 1000.0 + secs)
                .len()
        };
        assert_eq!(run(&mut log, 0.0, 0.9), 0);
        assert_eq!(run(&mut log, 2.0, 0.9), 1);
        assert_eq!(run(&mut log, 3.0, 0.97), 0);
        assert_eq!(run(&mut log, 9.0, 0.85), 0);
        assert_eq!(run(&mut log, 10.0, 0.1), 0);
        let event = &log.events[0];
        assert!(!event.ongoing);
        assert_eq!((event.at, event.value.round()), (1002.0, 97.0));
        assert_eq!(event.lasted(), 9.0);
    }

    #[test]
    fn an_alert_that_held_at_the_end_of_the_last_run_does_not_fire_again() {
        let rules = [cpu_rule()];
        let old = AlertEvent {
            at: 10.0,
            until: 20.0,
            ongoing: true,
            value: 90.0,
            rule: cpu_rule(),
        };
        for (cpu, new, ongoing) in [(0.9, 0, true), (0.1, 0, false)] {
            let mut log = AlertLog {
                events: vec![old.clone()],
            };
            let mut watcher = Watcher::default();
            let mut count = 0;
            for secs in 0..5 {
                let sample = at(f64::from(secs), cpu);
                let fired = watcher.check(&rules, &sample);
                let now = 100.0 + f64::from(secs);
                count += log.push(&rules, &watcher, &fired, &sample, now).len();
            }
            assert_eq!((count, log.events[0].ongoing), (new, ongoing));
        }
    }

    #[test]
    fn a_disabled_rule_or_a_missing_metric_never_fires() {
        let mut rule = cpu_rule();
        rule.enabled = false;
        rule.duration_secs = 0;
        let mut watcher = Watcher::default();
        assert!(watcher.check(&[rule], &at(0.0, 1.0)).is_empty());
        let gpu = Rule {
            metric: Metric::GpuTemperature,
            duration_secs: 0,
            ..cpu_rule()
        };
        assert!(watcher.check(&[gpu], &at(0.0, 1.0)).is_empty());
    }

    #[test]
    fn below_rules_fire_under_the_threshold() {
        let rule = Rule {
            below: true,
            threshold: 10.0,
            duration_secs: 0,
            ..cpu_rule()
        };
        let mut watcher = Watcher::default();
        assert_eq!(watcher.check(&[rule], &at(0.0, 0.05)).len(), 1);
    }
}
