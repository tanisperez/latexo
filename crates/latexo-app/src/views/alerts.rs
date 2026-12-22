//! The Alerts view: a lane per rule, over the last 24 hours, with a threshold that is dragged up
//! and down, and the alerts that fired, each one a click away from its moment in the charts.

use chrono::{Local, TimeZone};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::alerts::{AlertAction, AlertEvent, Metric, Rule};
use latexo_core::trace::{Axis, trace};
use latexo_core::units::nice_ceiling;
use latexo_core::{History, Range};
use rust_i18n::t;
use telaio_ui::components::{MenuEntries, MenuItem, OpenOnClickExt, ScrollbarOverlay, switch_halo};

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::monitor::unix_now;
use crate::theme::metrics::{
    ADD_RULE_HEIGHT, ALERT_ROW_HEIGHT, LANE_ICON_SIZE, LANE_MARGIN_RIGHT, RADIUS_SM, ROW_PADDING,
    RULE_HEADER_WIDTH, RULE_HEIGHT, RULE_VALUE_SIZE, RULER_HEIGHT, TEXT_AXIS, TEXT_CHIP, TEXT_SM,
};
use crate::theme::{LatexoColors, Palette, PaletteExt};

use super::chart::{AREA_SPAN, Half, Plot, points_for, position};
use super::lanes::{MAX_STEP_MINUTES, lane_icon, marks};
use super::root::AppView;
use super::widgets::{empty_line, palette_mono};

/// The durations a rule can wait, in seconds.
const DURATIONS: [u32; 6] = [0, 10, 30, 60, 120, 300];
/// The lowest tops of the scales without a natural one, W and rpm.
const POWER_FLOOR: f64 = 20.0;
const FAN_FLOOR: f64 = 1000.0;

/// The threshold being dragged.
#[derive(Debug, Clone, Copy)]
pub struct ThresholdDrag {
    rule: usize,
    /// Where the drag started and the threshold then.
    from: Pixels,
    start: f32,
    /// The top of the scale, which does not move during the drag.
    top: f32,
    /// The threshold now.
    value: f32,
}

/// The name of what a rule watches.
fn metric_name(metric: Metric) -> String {
    match metric {
        Metric::CpuTemperature => t!("alerts.cpu_temperature"),
        Metric::GpuTemperature => t!("alerts.gpu_temperature"),
        Metric::CpuUsage => t!("lane.cpu"),
        Metric::MemoryUsage => t!("lane.memory"),
        Metric::DiskUsage => t!("alerts.disk_usage"),
        Metric::Power => t!("lane.energy"),
        Metric::FanSpeed => t!("alerts.fan"),
    }
    .into_owned()
}

fn metric_lane(metric: Metric) -> Lane {
    match metric {
        Metric::CpuTemperature | Metric::GpuTemperature | Metric::FanSpeed => Lane::Temperature,
        Metric::CpuUsage => Lane::Cpu,
        Metric::MemoryUsage => Lane::Memory,
        Metric::DiskUsage => Lane::Disk,
        Metric::Power => Lane::Energy,
    }
}

fn metric_icon(metric: Metric) -> IconName {
    match metric {
        Metric::FanSpeed => IconName::Fan,
        metric => lane_icon(metric_lane(metric)),
    }
}

/// The threshold a new rule of `metric` starts with, its step and its range.
fn threshold_scale(metric: Metric) -> (f32, f32, f32, f32) {
    match metric {
        Metric::CpuTemperature => (90.0, 1.0, 30.0, 110.0),
        Metric::GpuTemperature => (83.0, 1.0, 30.0, 110.0),
        Metric::CpuUsage | Metric::MemoryUsage | Metric::DiskUsage => (90.0, 1.0, 5.0, 100.0),
        Metric::Power => (100.0, 1.0, 5.0, 2000.0),
        Metric::FanSpeed => (0.0, 50.0, 0.0, 10_000.0),
    }
}

fn duration_label(secs: u32) -> String {
    match secs {
        0 => t!("alerts.at_once").into_owned(),
        secs => t!(
            "alerts.for_at_least",
            duration = format::duration(f64::from(secs))
        )
        .into_owned(),
    }
}

/// The threshold after moving the pointer `moved` pixels down over a lane of a rule.
fn dragged(start: f32, moved: f32, top: f32, metric: Metric) -> f32 {
    let (_, step, min, max) = threshold_scale(metric);
    let value = start - moved / (RULE_HEIGHT * AREA_SPAN) * top;
    ((value / step).round() * step).clamp(min, max.min(top))
}

/// A moment in words: `today, 13:12`, `yesterday, 09:26` or the day.
fn moment(at: f64) -> String {
    let Some(at) = Local.timestamp_opt(at as i64, 0).single() else {
        return String::new();
    };
    let time = at.format("%H:%M").to_string();
    match (Local::now().date_naive() - at.date_naive()).num_days() {
        0 => t!("alerts.today", time = time).into_owned(),
        1 => t!("alerts.yesterday", time = time).into_owned(),
        _ => at.format("%d/%m, %H:%M").to_string(),
    }
}

impl AppView {
    /// `value` of `metric` written with its unit.
    fn metric_value(&self, metric: Metric, value: f32) -> String {
        match metric {
            Metric::CpuTemperature | Metric::GpuTemperature => {
                format::temperature(value, self.settings.temperature_unit.into())
            }
            Metric::CpuUsage | Metric::MemoryUsage | Metric::DiskUsage => {
                format::percent_value(f64::from(value), 0)
            }
            Metric::Power => format::watts(value),
            Metric::FanSpeed => format::rpm(value.max(0.0) as u32),
        }
    }

    /// The sentence of an alert, for the notifications and the list.
    pub(super) fn alert_text(&self, event: &AlertEvent) -> String {
        let metric = event.rule.metric;
        let value = self.metric_value(metric, event.value);
        if event.rule.below {
            return t!("alerts.fell", what = metric_name(metric), value = value).into_owned();
        }
        match metric {
            Metric::CpuTemperature => t!("alerts.reached_cpu_temperature", value = value),
            Metric::GpuTemperature => t!("alerts.reached_gpu_temperature", value = value),
            Metric::CpuUsage => t!("alerts.reached_cpu", value = value),
            Metric::MemoryUsage => t!("alerts.reached_memory", value = value),
            Metric::DiskUsage => t!("alerts.reached_disk", value = value),
            Metric::Power => t!("alerts.reached_power", value = value),
            Metric::FanSpeed => t!("alerts.reached_fan", value = value),
        }
        .into_owned()
    }

    /// The newest alert that still holds.
    pub(super) fn ongoing_alert(&self) -> Option<&AlertEvent> {
        self.monitor
            .alerts
            .events
            .iter()
            .find(|event| event.ongoing)
    }

    /// Changes the rule at `index`, which is watched from the start.
    fn edit_rule(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Rule),
    ) {
        if let Some(rule) = self.settings.alerts.get_mut(index) {
            edit(rule);
            self.monitor.rule_changed(index);
            self.apply_settings(window, cx);
        }
    }

    fn remove_rule(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.settings.alerts.len() {
            self.settings.alerts.remove(index);
            self.monitor.rule_removed(index);
            self.apply_settings(window, cx);
        }
    }

    fn add_rule(&mut self, metric: Metric, window: &mut Window, cx: &mut Context<Self>) {
        let (threshold, ..) = threshold_scale(metric);
        self.settings.alerts.push(Rule {
            enabled: true,
            metric,
            below: metric == Metric::FanSpeed,
            threshold,
            duration_secs: 30,
            action: AlertAction::Notify,
        });
        self.apply_settings(window, cx);
    }

    /// The history the rules are drawn over: a day of minutes, or the last hour when none are
    /// kept.
    fn rules_history(&self) -> (&History, Range, Axis, f64) {
        let kept = self.settings.history_keep.allows(Range::Day);
        let (history, range) = match kept {
            true => (&self.monitor.minutes, Range::Day),
            false => (&self.monitor.history, Range::OneHour),
        };
        let end = match kept {
            true => unix_now(),
            false => history.times().back().copied().unwrap_or_default(),
        };
        let step = match kept {
            true => MAX_STEP_MINUTES,
            false => self.max_step(),
        };
        (history, range, Axis::ending_at(end, range.secs()), step)
    }

    pub(crate) fn render_alerts(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette();
        let width = f32::from(window.viewport_size().width) - RULE_HEADER_WIDTH;
        let rules: Vec<AnyElement> = self
            .settings
            .alerts
            .iter()
            .enumerate()
            .map(|(index, rule)| self.rule_lane(index, rule, width, &palette, cx))
            .collect();
        let events = &self.monitor.alerts.events;
        let log: Vec<AnyElement> = events
            .iter()
            .enumerate()
            .map(|(index, event)| self.alert_row(index, event, &palette, cx))
            .collect();
        let scroll = &self.content_scroll;
        v_flex()
            .size_full()
            .child(self.rules_ruler(&palette))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("alerts")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(scroll)
                            .children(rules)
                            .child(self.add_rule_button(&palette, cx))
                            .child(
                                div()
                                    .flex_none()
                                    .px(px(ROW_PADDING))
                                    .pt(px(14.0))
                                    .pb(px(6.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t!("alerts.recent").into_owned()),
                            )
                            .when(log.is_empty(), |list| {
                                list.child(empty_line(t!("alerts.none"), &palette))
                            })
                            .children(log),
                    )
                    .child(ScrollbarOverlay::new(scroll)),
            )
            .when(self.threshold_drag.is_some(), |view| {
                view.on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, window, cx| {
                    // The button was released out of the window.
                    if event.pressed_button != Some(MouseButton::Left) {
                        view.drop_threshold(window, cx);
                        return;
                    }
                    let rules = &view.settings.alerts;
                    if let Some(drag) = &mut view.threshold_drag
                        && let Some(rule) = rules.get(drag.rule)
                    {
                        let moved = f32::from(event.position.y - drag.from);
                        drag.value = dragged(drag.start, moved, drag.top, rule.metric);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|view, _, window, cx| view.drop_threshold(window, cx)),
                )
            })
            .into_any_element()
    }

    /// Ends the drag of a threshold and keeps it.
    fn drop_threshold(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = self.threshold_drag.take() {
            if drag.value != drag.start {
                self.edit_rule(drag.rule, window, cx, |rule| rule.threshold = drag.value);
            }
            cx.notify();
        }
    }

    fn rules_ruler(&self, palette: &Palette) -> impl IntoElement {
        let (_, range, ..) = self.rules_history();
        let marks = marks(range);
        let last = marks.len() - 1;
        let title = match range {
            Range::Day => t!("alerts.last_day"),
            _ => t!("alerts.last_hour"),
        };
        h_flex()
            .flex_none()
            .h(px(RULER_HEIGHT))
            .border_b_1()
            .border_color(palette.border)
            .text_color(palette.fg_muted)
            .child(
                h_flex()
                    .w(px(RULE_HEADER_WIDTH))
                    .h_full()
                    .flex_none()
                    .px(px(ROW_PADDING))
                    .items_center()
                    .border_r_1()
                    .border_color(palette.border)
                    .text_size(px(TEXT_SM))
                    .child(title.into_owned()),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h_full()
                    .mr(px(LANE_MARGIN_RIGHT))
                    .font_family(palette_mono())
                    .text_size(px(TEXT_AXIS))
                    .children(marks.into_iter().enumerate().map(|(index, (at, label))| {
                        let mark = div().absolute().h_full().flex().items_center();
                        match index {
                            0 => mark.left(px(8.0)),
                            index if index == last => mark.right_0(),
                            _ => mark
                                .left(relative(at - 0.1))
                                .w(relative(0.2))
                                .justify_center(),
                        }
                        .child(label)
                    })),
            )
    }

    fn rule_lane(
        &self,
        index: usize,
        rule: &Rule,
        width: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let metric = rule.metric;
        let color = palette.lane(metric_lane(metric));
        let drag = self.threshold_drag.filter(|drag| drag.rule == index);
        let threshold = drag.map_or(rule.threshold, |drag| drag.value);
        let value = self.metric_value(metric, threshold);
        let limit = match rule.below {
            true => t!("alerts.less_than", value = value.clone()),
            false => t!("alerts.more_than", value = value.clone()),
        };
        let weak = cx.weak_entity();
        let toggle = switch_halo(
            ("rule-halo", index),
            Switch::new(("rule-switch", index))
                .checked(rule.enabled)
                .on_click(move |checked, window, cx| {
                    let on = *checked;
                    let _ = weak.update(cx, |view, cx| {
                        view.edit_rule(index, window, cx, |rule| rule.enabled = on)
                    });
                }),
            palette,
        );
        let header = h_flex()
            .w(px(RULE_HEADER_WIDTH))
            .h_full()
            .flex_none()
            .px(px(ROW_PADDING))
            .gap(px(12.0))
            .items_center()
            .border_r_1()
            .border_color(palette.border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .when(!rule.enabled, |words| words.opacity(0.5))
                    .child(
                        h_flex()
                            .gap(px(8.0))
                            .items_center()
                            .child(
                                Icon::new(metric_icon(metric))
                                    .with_size(px(LANE_ICON_SIZE))
                                    .flex_none()
                                    .text_color(color),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(metric_name(metric)),
                            ),
                    )
                    .child(
                        div()
                            .mt(px(2.0))
                            .text_size(px(RULE_VALUE_SIZE))
                            .line_height(relative(1.3))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(limit.into_owned()),
                    )
                    .child(self.rule_menu(index, rule, palette, cx)),
            )
            .child(toggle);
        h_flex()
            .flex_none()
            .w_full()
            .h(px(RULE_HEIGHT))
            .border_b_1()
            .border_color(palette.border)
            .child(header)
            .child(self.rule_chart(index, rule, threshold, value, width, palette, cx))
            .into_any_element()
    }

    /// How long the rule waits, a menu with the rest of what can be changed in it.
    fn rule_menu(
        &self,
        index: usize,
        rule: &Rule,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let weak = cx.weak_entity();
        let (current, notifies) = (rule.duration_secs, rule.action == AlertAction::Notify);
        h_flex().child(
            Button::new(("rule-menu", index))
                .ghost()
                .xsmall()
                .ml(px(-4.0))
                .text_size(px(TEXT_SM))
                .text_color(palette.fg_muted)
                .label(duration_label(current))
                .dropdown_caret(true)
                .open_on_click()
                .dropdown_menu(move |menu, window, cx| {
                    let durations =
                        DURATIONS
                            .into_iter()
                            .fold(MenuEntries::new(), |entries, secs| {
                                let weak = weak.clone();
                                entries.item(
                                    MenuItem::handler(duration_label(secs), move |window, cx| {
                                        let _ = weak.update(cx, |view, cx| {
                                            view.edit_rule(index, window, cx, |rule| {
                                                rule.duration_secs = secs
                                            })
                                        });
                                    })
                                    .checked(secs == current),
                                )
                            });
                    let (notify, remove) = (weak.clone(), weak.clone());
                    durations
                        .separator()
                        .item(
                            MenuItem::handler(t!("alerts.notify"), move |window, cx| {
                                let _ = notify.update(cx, |view, cx| {
                                    view.edit_rule(index, window, cx, |rule| {
                                        rule.action = match notifies {
                                            true => AlertAction::LogOnly,
                                            false => AlertAction::Notify,
                                        }
                                    })
                                });
                            })
                            .checked(notifies),
                        )
                        .separator()
                        .handler(t!("alerts.remove"), move |window, cx| {
                            let _ =
                                remove.update(cx, |view, cx| view.remove_rule(index, window, cx));
                        })
                        .render(menu, window, cx)
                }),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn rule_chart(
        &self,
        index: usize,
        rule: &Rule,
        threshold: f32,
        label: String,
        width: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let metric = rule.metric;
        let (history, _, axis, step) = self.rules_history();
        let memory = self.monitor.latest.as_ref().map(|s| s.memory.total);
        let value = |index: usize| metric.at(history, index, memory);
        let highest = || {
            let shown = history.between(axis.start, axis.end);
            let peak = shown.filter_map(value).fold(0.0, f32::max);
            // Room to raise the threshold.
            f64::from(peak.max(rule.threshold)) * 1.25
        };
        let drag = self.threshold_drag.filter(|drag| drag.rule == index);
        let top = drag.map(|drag| drag.top).unwrap_or_else(|| match metric {
            Metric::CpuTemperature | Metric::GpuTemperature => 110.0,
            Metric::CpuUsage | Metric::MemoryUsage | Metric::DiskUsage => 100.0,
            Metric::Power => nice_ceiling(highest(), POWER_FLOOR) as f32,
            Metric::FanSpeed => nice_ceiling(highest(), FAN_FLOOR) as f32,
        });
        let style = self.settings.chart_style;
        let line = match rule.enabled {
            true => palette.warning,
            false => palette.fg_muted,
        };
        let plot = Plot {
            first: trace(
                history.times(),
                |index| Some(value(index)? / top),
                axis,
                points_for(style, width),
                step,
            ),
            second: Vec::new(),
            mirrored: false,
            color: palette.lane(metric_lane(metric)),
            rule: palette.border,
            style,
            threshold: Some((threshold / top, line)),
        };
        let at = position(threshold / top, Half::Whole);
        let start = cx.listener(move |view, event: &MouseDownEvent, _, cx| {
            view.threshold_drag = Some(ThresholdDrag {
                rule: index,
                from: event.position.y,
                start: threshold,
                top,
                value: threshold,
            });
            cx.stop_propagation();
            cx.notify();
        });
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .mr(px(LANE_MARGIN_RIGHT))
            .overflow_hidden()
            .when(!rule.enabled, |chart| chart.opacity(0.5))
            .child(plot)
            .child(
                div()
                    .id(("rule-threshold", index))
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(relative(at))
                    .mt(px(-10.0))
                    .h(px(20.0))
                    .cursor_ns_resize()
                    .on_mouse_down(MouseButton::Left, start)
                    .child(
                        h_flex()
                            .absolute()
                            .right(px(12.0))
                            .h_full()
                            .px(px(7.0))
                            .gap(px(5.0))
                            .items_center()
                            .rounded(px(RADIUS_SM))
                            .bg(palette.overlay)
                            .border_1()
                            .border_color(line)
                            .font_family(palette_mono())
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(TEXT_CHIP))
                            .child(label)
                            .child(
                                Icon::new(IconName::ChevronsUpDown)
                                    .with_size(px(11.0))
                                    .text_color(palette.fg_muted),
                            ),
                    ),
            )
    }

    fn add_rule_button(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let weak = cx.weak_entity();
        h_flex()
            .flex_none()
            .h(px(ADD_RULE_HEIGHT))
            .px(px(ROW_PADDING))
            .items_center()
            .border_b_1()
            .border_color(palette.border)
            .child(
                Button::new("alerts-add")
                    .ghost()
                    .ml(px(-8.0))
                    .h(px(28.0))
                    .px(px(8.0))
                    .text_color(palette.accent_text)
                    .font_weight(FontWeight::MEDIUM)
                    .icon(Icon::new(IconName::Plus))
                    .label(t!("alerts.add").into_owned())
                    .open_on_click()
                    .dropdown_menu(move |menu, window, cx| {
                        Metric::ALL
                            .into_iter()
                            .fold(MenuEntries::new(), |entries, metric| {
                                let weak = weak.clone();
                                entries.handler(metric_name(metric), move |window, cx| {
                                    let _ = weak
                                        .update(cx, |view, cx| view.add_rule(metric, window, cx));
                                })
                            })
                            .render(menu, window, cx)
                    }),
            )
    }

    fn alert_row(
        &self,
        index: usize,
        event: &AlertEvent,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let metric = event.rule.metric;
        let lasted = format::duration(event.lasted());
        let lasted = match event.ongoing {
            true => t!("alerts.ongoing", duration = lasted),
            false => t!("alerts.lasted", duration = lasted),
        };
        let since = event.at - f64::from(event.rule.duration_secs);
        let until = event.until;
        let reachable = self.moment_range(since).is_some();
        let (hover, pressed) = (palette.hover, palette.pressed);
        h_flex()
            .id(("alert", index))
            .flex_none()
            .h(px(ALERT_ROW_HEIGHT))
            .px(px(ROW_PADDING))
            .gap(px(12.0))
            .items_center()
            .border_b_1()
            .border_color(palette.border)
            .whitespace_nowrap()
            .child(
                div()
                    .w(px(110.0))
                    .flex_none()
                    .font_family(palette_mono())
                    .text_size(px(TEXT_SM))
                    .text_color(palette.fg_muted)
                    .child(moment(event.at)),
            )
            .child(
                Icon::new(metric_icon(metric))
                    .with_size(px(14.0))
                    .flex_none()
                    .text_color(palette.lane(metric_lane(metric))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(self.alert_text(event)),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(TEXT_SM))
                    .text_color(palette.fg_muted)
                    .child(lasted.into_owned()),
            )
            .when(reachable, |row| {
                row.cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.accent_text)
                            .child(t!("alerts.see_chart").into_owned()),
                    )
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.show_moment(since, until, window, cx)
                    }))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{RULE_HEIGHT, dragged};
    use crate::views::chart::AREA_SPAN;
    use latexo_core::alerts::Metric;

    #[test]
    fn a_threshold_follows_the_pointer_within_its_range() {
        let half = RULE_HEIGHT * AREA_SPAN / 2.0;
        assert_eq!(dragged(90.0, half, 100.0, Metric::CpuUsage), 40.0);
        assert_eq!(dragged(90.0, 0.4, 100.0, Metric::CpuUsage), 90.0);
        assert_eq!(dragged(90.0, -half, 100.0, Metric::CpuUsage), 100.0);
        assert_eq!(dragged(90.0, 3.0 * half, 100.0, Metric::CpuUsage), 5.0);
        // A step of 50 rpm.
        assert_eq!(dragged(500.0, -1.0, 2000.0, Metric::FanSpeed), 500.0);
    }
}
