//! The floating pill: a small window always above the others with the processor, the memory, the
//! graphics card, the temperature and the energy, each with its last 5 minutes. On Wayland it is a layer shell surface anchored
//! at the top of the screen, which KDE, sway and Hyprland keep above every window (GNOME has no
//! layer shell, so it cannot open there); on Windows and X11 it is a pop-up window, always on
//! top, that the mouse drags. A double click brings the main window to the front.

use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

use crate::state::lane::Lane;
use crate::theme::metrics::{PILL_HEIGHT, TEXT_AXIS, TEXT_ROW, TITLE_LOGO_SIZE};
use crate::theme::{Palette, PaletteExt};

/// The lanes it shows, of the ones of the charts.
const LANES: [Lane; 5] = [
    Lane::Cpu,
    Lane::Memory,
    Lane::Gpu,
    Lane::Temperature,
    Lane::Energy,
];
/// The width of a lane, of its words, and of the logo and the empty end.
const ITEM_WIDTH: f32 = 121.0;
const WORDS_WIDTH: f32 = 62.0;
const LOGO_WIDTH: f32 = 42.0;
const END_WIDTH: f32 = 13.0;

/// The width of a pill with `items` lanes.
pub fn pill_width(items: usize) -> f32 {
    LOGO_WIDTH + items as f32 * ITEM_WIDTH + END_WIDTH
}

use super::chart::Plot;
use super::lanes::lane_label;
use super::logo::logo;
use super::root::AppView;

/// The pill's view: it reads the main view's monitor and redraws when it changes.
pub struct PillView {
    app: Entity<AppView>,
    main: AnyWindowHandle,
    _observe: Subscription,
    shown_items: usize,
    /// Round ends and its own border: only on a layer shell surface. A pop-up window on Windows
    /// gets a square border from the system, so the pill fills it square.
    rounded: bool,
}

impl PillView {
    fn new(
        app: Entity<AppView>,
        main: AnyWindowHandle,
        rounded: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = cx.observe(&app, |_, _, cx| cx.notify());
        Self {
            app,
            main,
            _observe: observe,
            shown_items: 0,
            rounded,
        }
    }

    /// The lanes the pill shows and their values.
    fn lanes(view: &AppView) -> Vec<(Lane, String)> {
        let mut values = view.lane_values();
        values.retain(|(lane, _)| LANES.contains(lane));
        values
    }
}

impl Render for PillView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let view = self.app.read(cx);
        let items = Self::lanes(view);
        let count = items.len();
        let width = ITEM_WIDTH - WORDS_WIDTH;
        let items: Vec<_> = items
            .into_iter()
            .map(|(lane, value)| {
                pill_item(
                    lane,
                    value,
                    view.small_plot(lane, width, &palette),
                    &palette,
                )
            })
            .collect();
        // An item that appears or goes (the GPU, the power) resizes the window to fit.
        if count > 0 && count != self.shown_items {
            self.shown_items = count;
            window.resize(size(px(pill_width(count)), px(PILL_HEIGHT)));
        }
        let main = self.main;
        h_flex()
            .id("pill")
            .size_full()
            .bg(palette.overlay)
            .overflow_hidden()
            .when(self.rounded, |pill| {
                pill.rounded(px(PILL_HEIGHT / 2.0))
                    .border_1()
                    .border_color(palette.border_strong)
            })
            .text_color(palette.fg)
            // The handle that drags a pop-up on Windows, where the system moves a window by the
            // areas it hit tests as a caption.
            .child(
                div()
                    .w(px(LOGO_WIDTH))
                    .h_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Drag)
                    .child(logo(TITLE_LOGO_SIZE)),
            )
            .children(items)
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                if event.click_count >= 2 {
                    let _ = main.update(cx, |_, window, _| window.activate_window());
                } else {
                    // A pop-up window moves with the mouse; a layer shell surface stays anchored.
                    window.start_window_move();
                }
            })
    }
}

/// A lane of the pill: its name over its value, and its last minutes.
fn pill_item(lane: Lane, value: String, chart: Plot, palette: &Palette) -> impl IntoElement {
    let name = match lane {
        Lane::Temperature => t!("pill.temperature").into_owned(),
        lane => lane_label(lane),
    };
    h_flex()
        .w(px(ITEM_WIDTH))
        .h_full()
        .flex_none()
        .border_l_1()
        .border_color(palette.border)
        .child(
            v_flex()
                .w(px(WORDS_WIDTH))
                .flex_none()
                .pl(px(9.0))
                .whitespace_nowrap()
                .child(
                    div()
                        .text_size(px(TEXT_AXIS))
                        .line_height(relative(1.25))
                        .text_color(palette.fg_muted)
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(TEXT_ROW))
                        .line_height(relative(1.25))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .py(px(4.0))
                .pr(px(6.0))
                .child(chart),
        )
}

impl AppView {
    /// Opens or closes the floating pill. It opens after the current update (its first frame
    /// reads this view); when the desktop cannot show it, the setting goes back off with a
    /// notification.
    pub(crate) fn set_pill(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !on {
            if let Some(pill) = self.pill.take() {
                let _ = pill.update(cx, |_, window, _| window.remove_window());
                log::info!("floating pill closed");
            }
            return;
        }
        if self.pill.is_some() {
            return;
        }
        let app = cx.entity();
        let main = window.window_handle();
        // Three before the first sample.
        let items = match PillView::lanes(self).len() {
            0 => 3,
            count => count,
        };
        let options = pill_options(items, cx);
        let theme = self.settings.theme;
        let rounded = is_layer_shell(&options.kind);
        cx.spawn_in(window, async move |view, cx| {
            let opened = cx.update(|_, cx| {
                cx.open_window(options, move |window, cx| {
                    telaio_ui::ThemeChoice::from(theme).apply(Some(window), cx);
                    cx.new(|cx| PillView::new(app, main, rounded, cx))
                })
            });
            let opened = match opened {
                Ok(task) => task.await,
                Err(error) => Err(error),
            };
            let _ = view.update_in(cx, |view, window, cx| match opened {
                Ok(handle) => {
                    log::info!("floating pill opened");
                    view.pill = Some(handle.into());
                }
                Err(error) => {
                    log::warn!("could not open the floating pill: {error}");
                    window.push_notification(
                        gpui_kit::component::notification::Notification::error(
                            t!("settings.pill_failed", error = error.to_string()).into_owned(),
                        ),
                        cx,
                    );
                    view.change(window, cx, |settings| settings.floating_pill = false);
                }
            });
        })
        .detach();
    }

    /// Closes the pill and the tray flyout with the main window.
    pub fn close_pill(&mut self, cx: &mut App) {
        for window in [self.pill.take(), self.flyout.take()].into_iter().flatten() {
            let _ = window.update(cx, |_, window, _| window.remove_window());
        }
    }
}

/// Where and how the pill opens: a layer shell surface on Wayland, a pop-up at the top center of
/// the primary display elsewhere.
fn pill_options(items: usize, cx: &App) -> WindowOptions {
    let size = size(px(pill_width(items)), px(PILL_HEIGHT));
    let origin = cx
        .primary_display()
        .map(|display| {
            let area = display.visible_bounds();
            point(
                area.origin.x + (area.size.width - size.width) / 2.0,
                area.origin.y + px(12.0),
            )
        })
        .unwrap_or_else(|| point(px(0.0), px(0.0)));
    WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, size))),
        focus: false,
        show: true,
        kind: pill_kind(cx),
        is_movable: true,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some(format!("{}.pill", latexo_cli::IDENTITY.app_id)),
        ..WindowOptions::default()
    }
}

#[cfg(target_os = "linux")]
fn pill_kind(cx: &App) -> WindowKind {
    use gpui_kit::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
    if cx.compositor_name() == "Wayland" {
        WindowKind::LayerShell(LayerShellOptions {
            namespace: "latexo-pill".to_string(),
            layer: Layer::Overlay,
            anchor: Anchor::TOP,
            exclusive_zone: None,
            exclusive_edge: None,
            margin: Some((px(8.0), px(0.0), px(0.0), px(0.0))),
            keyboard_interactivity: KeyboardInteractivity::None,
        })
    } else {
        WindowKind::PopUp
    }
}

#[cfg(target_os = "linux")]
fn is_layer_shell(kind: &WindowKind) -> bool {
    matches!(kind, WindowKind::LayerShell(_))
}

#[cfg(not(target_os = "linux"))]
fn is_layer_shell(_kind: &WindowKind) -> bool {
    false
}

#[cfg(not(target_os = "linux"))]
fn pill_kind(_cx: &App) -> WindowKind {
    WindowKind::PopUp
}
