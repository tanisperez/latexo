//! The tray icon, which draws the processor (`views/tray_icon.rs`), with its menu: Open Latexo, the
//! floating pill and Quit. A click on the icon opens the flyout (`views/flyout.rs`). On Linux it is
//! a StatusNotifierItem over D-Bus (`ksni`, on the zbus gpui already builds; KDE and most desktops show it, GNOME needs its AppIndicator extension), on
//! Windows a notification area icon (`tray-icon`). Both send what the user picks through a
//! channel the window waits on, so the tray does no work while nobody touches it.

use std::time::{Duration, Instant};

use gpui_kit::*;
use latexo_core::SeriesKey;
use rust_i18n::t;

use super::root::AppView;
use super::tray_icon::{BARS, Mood, TrayPicture};

/// The least time between two pictures of the icon: each one is a message to the desktop.
const PICTURE_EVERY: Duration = Duration::from_secs(2);

/// What the user picked in the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    /// Bring the window to the front.
    Open,
    /// Open or close the flyout (a click on the icon).
    Flyout,
    /// Turn the floating pill on or off.
    TogglePill,
    /// Quit Latexo.
    Quit,
}

/// The menu labels, in the language of the moment.
#[derive(Debug, Clone)]
struct Labels {
    open: String,
    pill: String,
    quit: String,
}

impl Labels {
    fn now() -> Self {
        Self {
            open: t!("tray.open").into_owned(),
            pill: t!("settings.floating_pill").into_owned(),
            quit: t!("tray.quit").into_owned(),
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use ksni::blocking::{Handle, TrayMethods};
    use ksni::menu::{CheckmarkItem, StandardItem};
    use ksni::{Icon, MenuItem, Tray};

    use super::super::tray_icon::{SIZE, TrayPicture};
    use super::{Labels, TrayCommand};

    struct LatexoTray {
        sender: async_channel::Sender<TrayCommand>,
        labels: Labels,
        pill: bool,
        picture: TrayPicture,
    }

    impl LatexoTray {
        fn send(&self, command: TrayCommand) {
            let _ = self.sender.try_send(command);
        }
    }

    impl Tray for LatexoTray {
        fn id(&self) -> String {
            latexo_cli::IDENTITY.app_id.to_string()
        }

        fn title(&self) -> String {
            "Latexo".to_string()
        }

        fn icon_pixmap(&self) -> Vec<Icon> {
            // ksni wants ARGB in network byte order.
            let pixels = self.picture.rgba();
            let data = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|[r, g, b, a]| [*a, *r, *g, *b])
                .collect();
            vec![Icon {
                width: SIZE as i32,
                height: SIZE as i32,
                data,
            }]
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            self.send(TrayCommand::Flyout);
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            vec![
                StandardItem {
                    label: self.labels.open.clone(),
                    activate: Box::new(|tray: &mut Self| tray.send(TrayCommand::Open)),
                    ..Default::default()
                }
                .into(),
                CheckmarkItem {
                    label: self.labels.pill.clone(),
                    checked: self.pill,
                    activate: Box::new(|tray: &mut Self| tray.send(TrayCommand::TogglePill)),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: self.labels.quit.clone(),
                    activate: Box::new(|tray: &mut Self| tray.send(TrayCommand::Quit)),
                    ..Default::default()
                }
                .into(),
            ]
        }
    }

    /// The running tray icon.
    pub struct TrayIcon {
        handle: Handle<LatexoTray>,
    }

    impl TrayIcon {
        pub fn new(sender: async_channel::Sender<TrayCommand>, pill: bool) -> Result<Self, String> {
            let tray = LatexoTray {
                sender,
                labels: Labels::now(),
                pill,
                picture: TrayPicture::default(),
            };
            tray.spawn()
                .map(|handle| Self { handle })
                .map_err(|error| error.to_string())
        }

        pub fn sync(&self, pill: bool) {
            let labels = Labels::now();
            self.handle.update(|tray| {
                tray.pill = pill;
                tray.labels = labels;
            });
        }

        pub fn draw(&self, picture: TrayPicture) {
            self.handle.update(|tray| tray.picture = picture);
        }
    }

    impl Drop for TrayIcon {
        fn drop(&mut self) {
            let _ = self.handle.shutdown();
        }
    }
}

#[cfg(windows)]
mod platform {
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    use super::super::tray_icon::{SIZE, TrayPicture};
    use super::{Labels, TrayCommand};

    /// The running tray icon. It lives on the main thread, whose message loop drives it.
    pub struct TrayIcon {
        tray: tray_icon::TrayIcon,
        open: MenuItem,
        pill: CheckMenuItem,
        quit: MenuItem,
    }

    impl TrayIcon {
        pub fn new(
            sender: async_channel::Sender<TrayCommand>,
            pill_on: bool,
        ) -> Result<Self, String> {
            let labels = Labels::now();
            let open = MenuItem::new(&labels.open, true, None);
            let pill = CheckMenuItem::new(&labels.pill, true, pill_on, None);
            let quit = MenuItem::new(&labels.quit, true, None);
            let menu = Menu::new();
            menu.append_items(&[&open, &pill, &PredefinedMenuItem::separator(), &quit])
                .map_err(|error| error.to_string())?;
            let icon = icon(TrayPicture::default())?;
            let tray = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .with_tooltip("Latexo")
                .with_icon(icon)
                .build()
                .map_err(|error| error.to_string())?;
            let (open_id, pill_id, quit_id) =
                (open.id().clone(), pill.id().clone(), quit.id().clone());
            let menu_sender = sender.clone();
            MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                let command = if event.id == open_id {
                    TrayCommand::Open
                } else if event.id == pill_id {
                    TrayCommand::TogglePill
                } else if event.id == quit_id {
                    TrayCommand::Quit
                } else {
                    return;
                };
                let _ = menu_sender.try_send(command);
            }));
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    let _ = sender.try_send(TrayCommand::Flyout);
                }
            }));
            Ok(Self {
                tray,
                open,
                pill,
                quit,
            })
        }

        pub fn sync(&self, pill: bool) {
            let labels = Labels::now();
            self.open.set_text(&labels.open);
            self.pill.set_text(&labels.pill);
            self.pill.set_checked(pill);
            self.quit.set_text(&labels.quit);
        }

        pub fn draw(&self, picture: TrayPicture) {
            let drawn = icon(picture)
                .and_then(|icon| self.tray.set_icon(Some(icon)).map_err(|e| e.to_string()));
            if let Err(error) = drawn {
                log::debug!("could not draw the tray icon: {error}");
            }
        }
    }

    fn icon(picture: TrayPicture) -> Result<Icon, String> {
        Icon::from_rgba(picture.rgba(), SIZE as u32, SIZE as u32).map_err(|e| e.to_string())
    }
}

pub use platform::TrayIcon;

impl AppView {
    /// Shows or hides the tray icon, and starts the task that follows its menu.
    pub(crate) fn set_tray(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !on {
            if self.tray.take().is_some() {
                log::info!("tray icon removed");
            }
            return;
        }
        if self.tray.is_some() {
            return;
        }
        let (sender, receiver) = async_channel::bounded(8);
        match TrayIcon::new(sender, self.settings.floating_pill) {
            Ok(tray) => {
                log::info!("tray icon shown");
                self.tray_drawn = Default::default();
                self.tray = Some(tray);
            }
            Err(error) => {
                log::warn!("could not show the tray icon: {error}");
                return;
            }
        }
        cx.spawn_in(window, async move |view, cx| {
            while let Ok(command) = receiver.recv().await {
                let handled = view.update_in(cx, |view, window, cx| match command {
                    TrayCommand::Open => window.activate_window(),
                    TrayCommand::Flyout => view.toggle_flyout(window, cx),
                    TrayCommand::TogglePill => {
                        let on = view.pill.is_none();
                        view.set_floating_pill(on, window, cx);
                    }
                    // Closing the main window saves everything (its size included) and quits.
                    TrayCommand::Quit => window.remove_window(),
                });
                if handled.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Draws the last readings on the tray icon, when they changed enough to be seen.
    pub(super) fn draw_tray(&mut self) {
        let Some(tray) = &self.tray else {
            return;
        };
        let (last, at) = self.tray_drawn;
        if at.is_some_and(|at| at.elapsed() < PICTURE_EVERY) {
            return;
        }
        let history = &self.monitor.history;
        let mut readings = [0.0; BARS];
        for (back, reading) in readings.iter_mut().rev().enumerate() {
            let index = history.len().checked_sub(back + 1);
            let value = index.and_then(|index| history.at(&SeriesKey::CpuUsage, index));
            *reading = value.unwrap_or(0.0);
        }
        let mood = if self.lanes.is_paused() {
            Mood::Paused
        } else if self.ongoing_alert().is_some() {
            Mood::Warning
        } else {
            Mood::Calm
        };
        let picture = TrayPicture::new(readings, mood);
        if picture != last {
            tray.draw(picture);
            self.tray_drawn = (picture, Some(Instant::now()));
        }
    }

    /// Brings the tray menu up to date: the pill's check and the language.
    pub(crate) fn sync_tray(&self) {
        if let Some(tray) = &self.tray {
            tray.sync(self.settings.floating_pill);
        }
    }
}
