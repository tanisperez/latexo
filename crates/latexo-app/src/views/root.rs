//! The window: the title bar, the view shown and the status bar. It owns the settings and the
//! [`Monitor`], and runs the sampling task.

use std::time::Instant;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::process::ProcessQuery;
use latexo_core::{Range, Sample};
use latexo_sensors::Wants;
use rust_i18n::t;
use telaio_ui::components::ScrollbarOverlay;

use crate::state::lane::Lane;
use crate::state::monitor::{AlertEvent, Monitor};
use crate::state::nav::Screen;
use crate::state::sampling::{Message, Sampling};
use crate::state::settings::{ChartStyle, Settings, ThemeChoice, save_settings};
use crate::theme::PaletteExt;
use crate::theme::metrics::{CONTENT_PADDING_X, CONTENT_PADDING_Y, GAP, TEXT_BASE};

use super::lanes::LanesState;

/// The window's root view.
pub struct AppView {
    /// The settings, applied live.
    pub settings: Settings,
    /// What the screens show.
    pub monitor: Monitor,
    /// The screen shown.
    pub screen: Screen,
    /// The pointer, the selection and the pause of the charts.
    pub lanes: LanesState,
    /// The sorting, filter and search of the process table.
    pub query: ProcessQuery,
    /// The selected process.
    pub selected_pid: Option<u32>,
    /// The search box of the process table.
    pub search: Entity<InputState>,
    /// The scroll of the process table.
    pub process_scroll: UniformListScrollHandle,
    /// The in-app updater.
    pub updater: Entity<telaio_app::update::Updater>,
    /// The floating pill's window, while it is open.
    pub pill: Option<AnyWindowHandle>,
    /// The tray flyout's window, while it is open.
    pub flyout: Option<AnyWindowHandle>,
    /// The tray icon, while it is shown.
    pub tray: Option<super::tray::TrayIcon>,
    content_scroll: ScrollHandle,
    focus_handle: FocusHandle,
    sampling: Sampling,
    _samples: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl AppView {
    /// The view, over a `sampling` thread already running. `started` is when Latexo did.
    pub fn new(
        settings: Settings,
        screen: Option<Screen>,
        sampling: Sampling,
        started: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx
            .new(|cx| InputState::new(window, cx).placeholder(t!("processes.search_placeholder")));
        let subscription = cx.subscribe_in(&search, window, |view, input, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                view.query.search = input.read(cx).value().to_string();
                cx.notify();
            }
        });
        let keep_minutes = settings.history_keep.minutes();
        let keep_processes = settings.keep_processes;
        let updater = Self::new_updater(settings.check_updates, cx);
        let mut view = Self {
            settings,
            monitor: Monitor::new(keep_minutes, keep_processes),
            screen: screen.unwrap_or_default(),
            lanes: LanesState::default(),
            query: ProcessQuery::default(),
            selected_pid: None,
            search,
            process_scroll: UniformListScrollHandle::new(),
            updater,
            pill: None,
            tray: None,
            flyout: None,
            content_scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            sampling,
            _samples: Task::ready(()),
            _subscriptions: vec![subscription],
        };
        view.open_lane(crate::state::nav::startup_lane(), cx);
        view.update_wants();
        view.focus_handle.focus(window, cx);
        view._samples = view.receive_samples(started, window, cx);
        if view.settings.floating_pill {
            view.set_pill(true, window, cx);
        }
        if view.settings.tray_icon {
            view.set_tray(true, window, cx);
        }
        if crate::state::nav::opens_flyout() {
            view.toggle_flyout(window, cx);
        }
        view
    }

    /// Receives the samples until the window closes. Nothing else wakes the window: an idle Latexo
    /// redraws once per sample.
    fn receive_samples(
        &self,
        started: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let receiver = self.sampling.messages.clone();
        cx.spawn_in(window, async move |view, cx| {
            while let Ok(message) = receiver.recv().await {
                let updated = view.update_in(cx, |view, window, cx| match message {
                    Message::Info(info) => {
                        log::info!(
                            "machine: {} ({} logical processors), {}",
                            info.cpu_brand,
                            info.logical_cores,
                            info.os_name
                        );
                        view.monitor.info = Some(*info);
                        cx.notify();
                    }
                    Message::Sample(sample, capabilities, opening) => {
                        if view.monitor.latest.is_none() {
                            log::debug!("first sample after {} ms", started.elapsed().as_millis());
                        }
                        if let Some(capabilities) = capabilities
                            && view.monitor.capabilities != Some(capabilities)
                        {
                            log::info!("sensors: {capabilities:?}");
                            view.monitor.capabilities = Some(capabilities);
                        }
                        view.monitor.opening = opening;
                        view.push_sample(*sample, window, cx);
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
    }

    fn push_sample(&mut self, sample: Sample, window: &mut Window, cx: &mut Context<Self>) {
        let fired = self.monitor.push(sample, &self.settings.alerts);
        for event in fired {
            log::info!(
                "alert: {:?} at {:.1} (threshold {:.1})",
                event.rule.metric,
                event.value,
                event.rule.threshold
            );
            if event.rule.action == latexo_core::alerts::AlertAction::Notify {
                let text = self.alert_text(&event);
                // Out of sight (minimized, behind other windows), the system shows it too.
                if !window.is_window_active() {
                    crate::state::notify::send(
                        t!("alerts.notification_title").into_owned(),
                        text.clone(),
                    );
                }
                window.push_notification(Notification::warning(text), cx);
            }
        }
        cx.notify();
    }

    /// The sentence of an alert, for the notification and the history.
    pub fn alert_text(&self, event: &AlertEvent) -> String {
        let value = self.metric_value(event.rule.metric, event.value);
        t!(
            "alerts.fired",
            rule = super::alerts::rule_name(event.rule.metric),
            value = value
        )
        .into_owned()
    }

    /// Saves the settings and applies them: theme, language, log level.
    pub fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.history_keep.allows(self.range()) {
            self.settings.range = Range::OneHour.into();
        }
        self.monitor.set_keep(self.settings.history_keep.minutes());
        self.monitor
            .set_keep_processes(self.settings.keep_processes);
        save_settings(&self.settings);
        self.sampling.set_interval(self.settings.interval.secs());
        telaio_app::logging::set_level(self.settings.log_level.to_filter());
        let language = crate::state::locale::resolve(self.settings.language);
        crate::state::locale::apply(language);
        self.search.update(cx, |search, cx| {
            search.set_placeholder(t!("processes.search_placeholder"), window, cx)
        });
        crate::theme::apply(cx, self.settings.color_theme);
        telaio_ui::ThemeChoice::from(self.settings.theme).apply(Some(window), cx);
        let check = self.settings.check_updates;
        self.updater
            .update(cx, |updater, cx| updater.set_check_setting(check, cx));
        self.set_tray(self.settings.tray_icon, window, cx);
        self.sync_tray();
        cx.notify();
    }

    /// Changes the settings with `change`, then saves and applies them.
    pub fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Settings),
    ) {
        change(&mut self.settings);
        self.apply_settings(window, cx);
    }

    /// Shows `screen`.
    pub fn show(&mut self, screen: Screen, cx: &mut Context<Self>) {
        if self.screen != screen {
            log::debug!("screen: {}", screen.code());
            self.screen = screen;
            if screen == Screen::Alerts {
                self.monitor.unseen_alerts = 0;
            }
            self.update_wants();
            self.content_scroll.set_offset(point(px(0.0), px(0.0)));
            cx.notify();
        }
    }

    /// Tells the sampling thread what the view shown needs.
    pub(super) fn update_wants(&self) {
        let wants = Wants {
            processes_every: match self.screen {
                Screen::Processes => 0.0,
                Screen::Charts => PROCESSES_WITH_CHARTS,
                _ => PROCESSES_HIDDEN,
            },
            gpu_engines: self.screen == Screen::Charts && self.lanes.open() == Some(Lane::Gpu),
            ..Wants::default()
        };
        self.sampling.set_wants(wants);
    }

    /// The chart range of the settings.
    pub fn range(&self) -> Range {
        self.settings.range.into()
    }

    /// Whether the theme follows the system.
    pub fn follows_system(&self) -> bool {
        self.settings.theme == ThemeChoice::System
    }

    /// Gives the keyboard back to the window, out of the search box, so `Delete` ends the
    /// selected process instead of deleting text.
    pub fn focus_window(&self, window: &mut Window, cx: &mut App) {
        self.focus_handle.focus(window, cx);
    }

    /// Writes the energy account and the minute history, when the window closes.
    pub fn on_close(&self) {
        self.monitor.save_energy();
        self.monitor.save_minutes();
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        log::trace!("render root, view {}", self.screen.code());
        let palette = cx.palette();
        let content = match self.screen {
            Screen::Charts => self.render_charts(window, cx),
            // The table scrolls on its own and fills the height.
            Screen::Processes => v_flex()
                .size_full()
                .px(px(CONTENT_PADDING_X))
                .py(px(CONTENT_PADDING_Y))
                .gap(px(GAP))
                .child(self.render_processes(&palette, window, cx))
                .into_any_element(),
            Screen::Alerts => self.scrolling(self.render_alerts(&palette, cx)),
            Screen::Settings => self.scrolling(self.render_settings(&palette, window, cx)),
            Screen::About => self.scrolling(self.render_about(&palette, cx)),
        };
        v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .key_context(if self.screen == Screen::Processes {
                crate::actions::PROCESSES_CONTEXT
            } else {
                "Latexo"
            })
            .on_action(
                cx.listener(|view, _: &crate::actions::FocusSearch, window, cx| {
                    view.show(Screen::Processes, cx);
                    view.search
                        .update(cx, |search, cx| search.focus(window, cx));
                }),
            )
            .on_action(
                cx.listener(|view, _: &crate::actions::EndProcess, window, cx| {
                    view.confirm_end(false, window, cx);
                }),
            )
            .on_action(
                cx.listener(|view, _: &crate::actions::SelectPrevious, _, cx| {
                    view.move_selection(-1, cx);
                }),
            )
            .on_action(cx.listener(|view, _: &crate::actions::SelectNext, _, cx| {
                view.move_selection(1, cx);
            }))
            .on_action(
                cx.listener(|view, _: &crate::actions::OpenSettings, _, cx| {
                    view.show(Screen::Settings, cx);
                }),
            )
            .on_action(cx.listener(|view, _: &crate::actions::Back, _, cx| {
                if view.lanes.clear_selection() {
                    cx.notify();
                } else {
                    view.open_lane(None, cx);
                }
            }))
            .bg(palette.bg)
            .text_color(palette.fg)
            .text_size(px(TEXT_BASE))
            .child(self.render_title_bar(window, cx))
            .child(div().flex_1().min_h_0().w_full().child(content))
            .child(self.render_status_bar(cx))
    }
}

impl AppView {
    /// A view taller than the window, with its scroll bar.
    fn scrolling(&self, body: AnyElement) -> AnyElement {
        let scroll = &self.content_scroll;
        div()
            .relative()
            .size_full()
            .child(
                v_flex()
                    .id("content")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .px(px(CONTENT_PADDING_X))
                    .py(px(CONTENT_PADDING_Y))
                    .child(body),
            )
            .child(ScrollbarOverlay::new(scroll))
            .into_any_element()
    }
}

/// The name of a chart style.
pub fn chart_style_label(style: ChartStyle) -> String {
    match style {
        ChartStyle::Line => t!("charts.line"),
        ChartStyle::Bars => t!("charts.bars"),
        ChartStyle::Steps => t!("charts.steps"),
        ChartStyle::Dots => t!("charts.dots"),
    }
    .into_owned()
}

/// How often the processes are read, in seconds: with the charts, which only name the most active
/// ones, and without anything that shows them.
const PROCESSES_WITH_CHARTS: f64 = 2.0;
const PROCESSES_HIDDEN: f64 = 10.0;
