//! The tray flyout: a small window over the tray with the lanes of the charts over the last
//! 5 minutes and what the alert that holds says. A click on the tray icon opens and closes it; it
//! also closes when it loses the focus.

use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_ui::components::SecondaryButton;

use crate::state::lane::Lane;
use crate::theme::metrics::{TEXT_BASE, TEXT_SM, TITLE_LOGO_SIZE};
use crate::theme::{LatexoColors, Palette, PaletteExt};

use super::chart::Plot;
use super::lanes::{lane_icon, lane_label};
use super::logo::logo;
use super::root::AppView;

/// The flyout's size.
const WIDTH: f32 = 360.0;
const HEADER_HEIGHT: f32 = 40.0;
const ROW_HEIGHT: f32 = 49.0;
const FOOTER_HEIGHT: f32 = 46.0;
/// The column with the name and the value of each lane.
const NAME_WIDTH: f32 = 138.0;
/// Its distance from the screen corner.
const MARGIN: f32 = 12.0;
/// The flyout's view: it reads the main view's monitor and redraws when it changes.
pub struct FlyoutView {
    app: Entity<AppView>,
    main: AnyWindowHandle,
    /// The lanes the window has room for.
    lanes: usize,
    _subscriptions: Vec<Subscription>,
}

impl FlyoutView {
    fn new(
        app: Entity<AppView>,
        main: AnyWindowHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = cx.observe(&app, |_, _, cx| cx.notify());
        // Closes when the user clicks elsewhere.
        let app_for_close = app.clone();
        let activation = cx.observe_window_activation(window, move |_, window, cx| {
            if !window.is_window_active() {
                app_for_close.update(cx, |view, _| view.flyout = None);
                window.remove_window();
            }
        });
        let lanes = app.read(cx).lane_values().len();
        Self {
            app,
            main,
            lanes,
            _subscriptions: vec![observe, activation],
        }
    }
}

impl Render for FlyoutView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let view = self.app.read(cx);
        // What the yellow icon warns about.
        let alert = view.ongoing_alert().map(|event| view.alert_text(event));
        let rows: Vec<_> = view
            .lane_values()
            .into_iter()
            .map(|(lane, value)| {
                let chart = view.small_plot(lane, WIDTH - NAME_WIDTH, &palette);
                flyout_row(lane, value, chart, &palette)
            })
            .collect();
        // A lane that appears (the graphics card is found a moment later) makes it taller.
        if rows.len() != self.lanes {
            self.lanes = rows.len();
            window.resize(flyout_size(self.lanes));
        }
        let main = self.main;
        let app = self.app.clone();
        v_flex()
            .size_full()
            .bg(palette.overlay)
            .border_1()
            .border_color(palette.border_strong)
            .text_color(palette.fg)
            .text_size(px(TEXT_BASE))
            .child(
                h_flex()
                    .h(px(HEADER_HEIGHT))
                    .flex_none()
                    .px(px(12.0))
                    .gap(px(9.0))
                    .items_center()
                    .border_b_1()
                    .border_color(palette.border)
                    .child(logo(TITLE_LOGO_SIZE))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Latexo"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_right()
                            .text_size(px(TEXT_SM))
                            .text_color(match alert {
                                Some(_) => palette.warning,
                                None => palette.fg_muted,
                            })
                            .child(alert.unwrap_or_else(|| t!("tray.last_minutes").into_owned())),
                    ),
            )
            .child(v_flex().flex_1().min_h_0().children(rows))
            .child(
                h_flex()
                    .h(px(FOOTER_HEIGHT))
                    .flex_none()
                    .px(px(10.0))
                    .gap(px(8.0))
                    .items_center()
                    .bg(palette.modal_footer)
                    .child(
                        div().flex_1().child(
                            SecondaryButton::new("flyout-open", t!("tray.open"))
                                .full_width()
                                .on_click(move |_, window, cx| {
                                    let _ =
                                        main.update(cx, |_, window, _| window.activate_window());
                                    window.remove_window();
                                }),
                        ),
                    )
                    .child(
                        SecondaryButton::new("flyout-pill", t!("status.pill")).on_click(
                            move |_, window, cx| {
                                let app = app.clone();
                                let _ = main.update(cx, move |_, main_window, cx| {
                                    app.update(cx, |view, cx| {
                                        let on = view.pill.is_none();
                                        view.set_floating_pill(on, main_window, cx);
                                    });
                                });
                                window.remove_window();
                            },
                        ),
                    ),
            )
    }
}

/// A lane as a row: its name, its value and its last minutes.
fn flyout_row(lane: Lane, value: String, chart: Plot, palette: &Palette) -> impl IntoElement {
    h_flex()
        .flex_1()
        .min_h_0()
        .border_b_1()
        .border_color(palette.border)
        .child(
            v_flex()
                .w(px(NAME_WIDTH))
                .h_full()
                .flex_none()
                .px(px(12.0))
                .justify_center()
                .border_r_1()
                .border_color(palette.border)
                .child(
                    h_flex()
                        .gap(px(6.0))
                        .items_center()
                        .text_size(px(TEXT_SM))
                        .text_color(palette.fg_muted)
                        .child(
                            Icon::new(lane_icon(lane))
                                .with_size(px(12.0))
                                .text_color(palette.lane(lane)),
                        )
                        .child(lane_label(lane)),
                )
                .child(
                    div()
                        .text_size(px(14.0))
                        .line_height(relative(1.25))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(value),
                ),
        )
        .child(div().flex_1().min_w_0().h_full().child(chart))
}

impl AppView {
    /// Opens the flyout, or closes it when it is open.
    pub(crate) fn toggle_flyout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A flyout closed by its own buttons leaves a handle to a window that is gone: then
        // this click opens a new one.
        if let Some(flyout) = self.flyout.take()
            && flyout
                .update(cx, |_, window, _| window.remove_window())
                .is_ok()
        {
            return;
        }
        let app = cx.entity();
        let main = window.window_handle();
        let options = flyout_options(self.lane_values().len(), cx);
        let theme = self.settings.theme;
        cx.spawn_in(window, async move |view, cx| {
            let opened = cx.update(|_, cx| {
                cx.open_window(options, move |window, cx| {
                    telaio_ui::ThemeChoice::from(theme).apply(Some(window), cx);
                    let flyout = cx.new(|cx| FlyoutView::new(app, main, window, cx));
                    cx.new(|cx| gpui_kit::component::Root::new(flyout, window, cx))
                })
            });
            let opened = match opened {
                Ok(task) => task.await,
                Err(error) => Err(error),
            };
            match opened {
                Ok(handle) => {
                    let _ = view.update(cx, |view, _| view.flyout = Some(handle.into()));
                }
                Err(error) => {
                    log::warn!("could not open the tray flyout: {error}");
                }
            }
        })
        .detach();
    }
}

fn flyout_size(lanes: usize) -> Size<Pixels> {
    let rows = lanes.max(1) as f32 * ROW_HEIGHT;
    // The two is the border.
    size(px(WIDTH), px(HEADER_HEIGHT + rows + FOOTER_HEIGHT + 2.0))
}

/// The flyout at the bottom right corner of the primary display, over the tray: a layer shell
/// surface on Wayland, a pop-up elsewhere.
fn flyout_options(lanes: usize, cx: &App) -> WindowOptions {
    let size = flyout_size(lanes);
    let origin = cx
        .primary_display()
        .map(|display| {
            let area = display.visible_bounds();
            point(
                area.origin.x + area.size.width - size.width - px(MARGIN),
                area.origin.y + area.size.height - size.height - px(MARGIN),
            )
        })
        .unwrap_or_else(|| point(px(0.0), px(0.0)));
    WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, size))),
        focus: true,
        show: true,
        kind: flyout_kind(cx),
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        app_id: Some(format!("{}.flyout", latexo_cli::IDENTITY.app_id)),
        ..WindowOptions::default()
    }
}

#[cfg(target_os = "linux")]
fn flyout_kind(cx: &App) -> WindowKind {
    use gpui_kit::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
    if cx.compositor_name() == "Wayland" {
        WindowKind::LayerShell(LayerShellOptions {
            namespace: "latexo-flyout".to_string(),
            layer: Layer::Overlay,
            anchor: Anchor::BOTTOM | Anchor::RIGHT,
            exclusive_zone: None,
            exclusive_edge: None,
            margin: Some((px(0.0), px(MARGIN), px(MARGIN), px(0.0))),
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
        })
    } else {
        WindowKind::PopUp
    }
}

#[cfg(not(target_os = "linux"))]
fn flyout_kind(_cx: &App) -> WindowKind {
    WindowKind::PopUp
}
