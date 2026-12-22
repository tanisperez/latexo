//! The updater's glue: telaio-app's `Updater` runs the checks, the downloads and the
//! installation; Latexo shows its button and its row in Settings.

use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_app::update::Updater;
use telaio_ui::components::NoticeButton;

use crate::state::update::SETUP;

use super::root::AppView;

impl AppView {
    /// The updater of this window, which repaints when it changes.
    pub(super) fn new_updater(check_updates: bool, cx: &mut Context<Self>) -> Entity<Updater> {
        let updater = cx.new(|cx| Updater::new(&SETUP, check_updates, cx));
        cx.observe(&updater, |_, _, cx| cx.notify()).detach();
        updater
    }

    /// Checks now, whatever the setting says, and reports it in a notification.
    pub(super) fn check_for_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.updater
            .update(cx, |updater, cx| updater.check_manually(window, cx));
    }

    /// The pending update, `None` while none was found.
    pub(super) fn render_update_button(&self, cx: &App) -> Option<NoticeButton> {
        telaio_app::update::title_bar_button(&self.updater, false, None, cx)
    }
}

impl AppView {
    /// The Updates row of Settings: the automatic check and a check now.
    pub(crate) fn update_rows(
        &self,
        palette: &crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui_kit::assets::IconName;
        use gpui_kit::component::switch::Switch;
        use gpui_kit::component::*;
        use telaio_ui::components::{SecondaryButton, switch_halo};

        let weak = cx.weak_entity();
        let toggle = switch_halo(
            "settings-check-updates-halo",
            Switch::new("settings-check-updates")
                .checked(self.settings.check_updates)
                .on_click({
                    let weak = weak.clone();
                    move |checked, window, cx| {
                        let on = *checked;
                        let _ = weak.update(cx, |view, cx| {
                            view.change(window, cx, |settings| settings.check_updates = on)
                        });
                    }
                }),
            palette,
        );
        let now = SecondaryButton::new("settings-check-updates-now", t!("update.check_now"))
            .icon(Icon::new(IconName::RefreshCw))
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |view, cx| view.check_for_updates(window, cx));
            });
        h_flex()
            .min_h(px(crate::theme::metrics::SETTINGS_ROW_HEIGHT))
            .py(px(6.0))
            .items_center()
            .gap(px(12.0))
            .border_t_1()
            .border_color(palette.border)
            .child(
                div()
                    .flex_1()
                    .text_size(px(crate::theme::metrics::TEXT_ROW))
                    .child(t!("update.check_at_startup").into_owned()),
            )
            .child(toggle)
            .child(now)
            .into_any_element()
    }
}
