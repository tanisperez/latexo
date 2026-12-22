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
use latexo_sensors::control::Details;
use latexo_sensors::files::KNOWS_FILE_USERS;
use rust_i18n::t;
use telaio_ui::components::ScrollbarOverlay;

use crate::state::monitor::{AlertEvent, Monitor};
use crate::state::nav::Screen;
use crate::state::needs::needs;
use crate::state::sampling::{Message, Sampling};
use crate::state::settings::{Settings, ThemeChoice, save_settings};
use crate::theme::PaletteExt;
use crate::theme::metrics::{CONTENT_PADDING_X, CONTENT_PADDING_Y, TEXT_BASE};

use super::connections::ConnectionsState;
use super::lanes::LanesState;
use super::processes::{ProcessRows, Selected};
use super::settings::SettingsPage;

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
    /// The rows of the process table.
    pub(super) table: ProcessRows,
    /// The selected process or application.
    pub(super) selected: Option<Selected>,
    /// What the list does not know about it.
    pub(super) details: Option<Details>,
    /// The programs that do not answer, and when they were asked for.
    pub(super) frozen: Vec<u32>,
    pub(super) frozen_read: Option<Instant>,
    /// The search box of the process table.
    pub search: Entity<InputState>,
    /// The Connections view.
    pub(super) connections: ConnectionsState,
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
    /// The Settings modal, while it is open.
    pub(super) settings_page: SettingsPage,
    /// The samples since the last frame: a window out of sight is not asked for any.
    undrawn: u32,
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
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("search.processes")));
        let subscription =
            cx.subscribe_in(
                &search,
                window,
                |view, input, event, window, cx| match event {
                    InputEvent::Change => {
                        view.query.search = input.read(cx).value().to_string();
                        view.refresh_rows();
                        cx.notify();
                    }
                    // On to the rows, with the arrows.
                    InputEvent::PressEnter { .. } => {
                        view.focus_window(window, cx);
                        view.move_selection(0, cx);
                    }
                    _ => {}
                },
            );
        let ports = cx.new(|cx| InputState::new(window, cx).placeholder(t!("search.connections")));
        let ports_subscription = cx.subscribe(&ports, |view, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                view.change_connections(cx, |query| query.search = text);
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
            table: ProcessRows::default(),
            selected: None,
            details: None,
            frozen: Vec::new(),
            frozen_read: None,
            search,
            connections: ConnectionsState::new(ports),
            process_scroll: UniformListScrollHandle::new(),
            updater,
            pill: None,
            tray: None,
            flyout: None,
            settings_page: SettingsPage::default(),
            undrawn: 0,
            content_scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            sampling,
            _samples: Task::ready(()),
            _subscriptions: vec![subscription, ports_subscription],
        };
        view.open_lane(crate::state::nav::startup_lane(), cx);
        view.read_connections(cx);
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
        if let Some(category) = crate::state::nav::startup_settings() {
            // The dialogs belong to the window's root, which exists after this view does.
            cx.on_next_frame(window, move |view, window, cx| {
                view.open_settings(Some(category), window, cx)
            });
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

    /// How often the machine has to be read: less while no chart is in sight.
    fn update_interval(&self) {
        let interval = self.settings.interval.secs();
        let watched = self.undrawn < HIDDEN_AFTER || self.pill.is_some() || self.flyout.is_some();
        self.sampling
            .set_interval(match watched || !self.settings.slow_when_hidden {
                true => interval,
                false => interval.max(HIDDEN_INTERVAL),
            });
    }

    fn push_sample(&mut self, sample: Sample, window: &mut Window, cx: &mut Context<Self>) {
        self.undrawn = self.undrawn.saturating_add(1);
        self.update_interval();
        let processes_read = sample.processes_read;
        let fired = self.monitor.push(sample, &self.settings.alerts);
        if processes_read {
            self.apply_priorities(cx);
            if self.screen == Screen::Processes {
                self.check_frozen(cx);
                self.refresh_rows();
            }
        }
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
                if self.settings.system_notifications && !window.is_window_active() {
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
        self.update_interval();
        if let Some(lane) = self.lanes.open()
            && self.settings.hidden_lanes.contains(&lane)
        {
            self.open_lane(None, cx);
        }
        self.update_wants();
        telaio_app::logging::set_level(self.settings.log_level.to_filter());
        let language = crate::state::locale::resolve(self.settings.language);
        crate::state::locale::apply(language);
        self.search.update(cx, |search, cx| {
            search.set_placeholder(t!("search.processes"), window, cx)
        });
        self.connections.search.update(cx, |search, cx| {
            search.set_placeholder(t!("search.connections"), window, cx)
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
            if screen == Screen::Processes {
                self.refresh_rows();
            }
            self.leave_charts();
            self.read_connections(cx);
            self.update_wants();
            self.content_scroll.set_offset(point(px(0.0), px(0.0)));
            cx.notify();
        }
    }

    /// Tells the sampling thread what the view shown needs.
    pub(super) fn update_wants(&self) {
        self.sampling
            .set_wants(needs(&self.settings, self.screen, self.lanes.open()));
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
        self.undrawn = 0;
        self.update_interval();
        let palette = cx.palette();
        let content = match self.screen {
            Screen::Charts => self.render_charts(window, cx),
            Screen::Processes => self.render_processes(cx),
            Screen::Connections => self.render_connections(window, cx),
            Screen::Alerts => self.scrolling(self.render_alerts(&palette, cx)),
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
                    let search = match view.screen {
                        Screen::Connections => &view.connections.search,
                        _ => {
                            view.show(Screen::Processes, cx);
                            &view.search
                        }
                    };
                    search
                        .clone()
                        .update(cx, |search, cx| search.focus(window, cx));
                }),
            )
            .on_action(
                cx.listener(|view, _: &crate::actions::EndProcess, window, cx| {
                    view.confirm_end(window, cx);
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
                cx.listener(|view, _: &crate::actions::OpenSettings, window, cx| {
                    view.open_settings(None, window, cx);
                }),
            )
            .on_action(cx.listener(|view, _: &crate::actions::Back, _, cx| {
                if view.screen == Screen::Processes {
                    view.selected = None;
                    cx.notify();
                } else if view.screen == Screen::Connections {
                    view.deselect_connection(cx);
                } else if view.lanes.clear_selection() {
                    cx.notify();
                } else {
                    view.open_lane(None, cx);
                }
            }))
            // A file dropped anywhere shows who uses it.
            .when(KNOWS_FILE_USERS, |root| {
                root.on_drop(|paths: &ExternalPaths, window, cx| {
                    if let Some(path) = paths.paths().first() {
                        super::file_users::show_file_users(path.clone(), window, cx);
                    }
                })
            })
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

/// The samples in a row without a frame after which the window is out of sight.
const HIDDEN_AFTER: u32 = 3;
/// The least time between two samples then, in seconds.
const HIDDEN_INTERVAL: f64 = 5.0;
