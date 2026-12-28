//! The list under the search box of the processes: see [`crate::state::suggestions`].

use gpui_kit::component::input::{Enter, Escape, IndentInline, MoveDown, MoveUp};
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::search::Field;
use rust_i18n::t;

use crate::state::locale::plural;
use crate::state::nav::Screen;
use crate::state::suggestions::{Suggestion, accept, field_name, suggest};
use crate::theme::PaletteExt;
use crate::theme::metrics::{
    RADIUS_SM, SEARCH_HEIGHT, SUGGESTION_NAME_WIDTH, SUGGESTION_ROW_HEIGHT, SUGGESTIONS_WIDTH,
    TEXT_ROW, TEXT_SM,
};

use super::root::AppView;
use super::widgets::palette_mono;

/// What the list remembers.
#[derive(Default)]
pub struct SuggestionsState {
    /// Closed with `Escape` or `Enter`, until something is written.
    closed: bool,
    /// The one chosen with the arrows.
    chosen: Option<usize>,
}

impl AppView {
    /// The text of the search changed, or the box got the keyboard.
    pub(super) fn restart_suggestions(&mut self) {
        self.suggestions = SuggestionsState::default();
    }

    /// What is offered now: nothing while the box does not have the keyboard.
    fn suggested(&self, window: &Window, cx: &App) -> Vec<Suggestion> {
        let search = self.search.read(cx);
        let writing = search.focus_handle(cx).is_focused(window);
        if self.screen != Screen::Processes || self.suggestions.closed || !writing {
            return Vec::new();
        }
        let processes = self.monitor.latest.as_ref().map(|s| &s.processes[..]);
        suggest(&search.value(), processes.unwrap_or_default())
    }

    fn accept_suggestion(
        &mut self,
        suggestion: &Suggestion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search.update(cx, |search, cx| {
            let text = accept(&search.value(), suggestion);
            search.replace_all(text, window, cx);
        });
    }

    fn move_suggestion(&mut self, step: isize, window: &Window, cx: &mut Context<Self>) {
        let count = self.suggested(window, cx).len();
        if count == 0 {
            return;
        }
        let current = self.suggestions.chosen;
        self.suggestions.chosen = match (current, step > 0) {
            (None, true) => Some(0),
            (None, false) | (Some(0), false) => None,
            (Some(at), true) => Some((at + 1).min(count - 1)),
            (Some(at), false) => Some(at - 1),
        };
        cx.stop_propagation();
        cx.notify();
    }

    /// Adds the list and its keys to the search box.
    pub(super) fn with_suggestions<E>(
        &self,
        search: E,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> E
    where
        E: InteractiveElement + ParentElement + Styled,
    {
        let offered = self.suggested(window, cx);
        // Captured, so they get here before the box itself handles them.
        let mut search = search
            .relative()
            .capture_action(cx.listener(|view, _: &MoveDown, window, cx| {
                view.move_suggestion(1, window, cx);
            }))
            .capture_action(cx.listener(|view, _: &MoveUp, window, cx| {
                view.move_suggestion(-1, window, cx);
            }))
            .capture_action(cx.listener(|view, _: &IndentInline, window, cx| {
                let offered = view.suggested(window, cx);
                let chosen = view.suggestions.chosen.unwrap_or(0);
                if let Some(suggestion) = offered.get(chosen) {
                    view.accept_suggestion(suggestion, window, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|view, _: &Enter, window, cx| {
                let offered = view.suggested(window, cx);
                let chosen = view.suggestions.chosen.and_then(|at| offered.get(at));
                match chosen {
                    Some(suggestion) => {
                        view.accept_suggestion(suggestion, window, cx);
                        cx.stop_propagation();
                    }
                    None => view.suggestions.closed = true,
                }
            }))
            .capture_action(cx.listener(|view, _: &Escape, window, cx| {
                if !view.suggested(window, cx).is_empty() {
                    view.suggestions.closed = true;
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        if !offered.is_empty() {
            search.extend([self.suggestion_list(&offered, cx)]);
        }
        search
    }

    fn suggestion_list(&self, offered: &[Suggestion], cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette();
        let title = match offered.first() {
            Some(Suggestion::User(..)) => t!("search.users"),
            _ => t!("search.fields"),
        };
        let line = |text: String| {
            div()
                .px(px(9.0))
                .py(px(6.0))
                .text_size(px(TEXT_SM))
                .text_color(palette.fg_muted)
                .child(text)
        };
        let rows = offered.iter().enumerate().map(|(at, suggestion)| {
            let (hover, pressed) = (palette.hover, palette.pressed);
            let (name, about, end) = match suggestion {
                Suggestion::Field(field) => {
                    let name = field_name(*field);
                    let (about, example) = match field {
                        Field::Command => (t!("search.about_command"), "vite"),
                        Field::User => (t!("search.about_user"), "root"),
                        Field::Path => (t!("search.about_path"), example_path()),
                        Field::Pid => (t!("search.about_pid"), "3311"),
                    };
                    let example = format!("{name}:{example}");
                    (format!("{name}:"), Some(about.into_owned()), example)
                }
                Suggestion::User(user, count) => {
                    (user.clone(), None, plural("panel.processes", *count))
                }
            };
            let accepted = suggestion.clone();
            h_flex()
                .id(("suggestion", at))
                .h(px(SUGGESTION_ROW_HEIGHT))
                .px(px(9.0))
                .gap(px(10.0))
                .items_center()
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .when(self.suggestions.chosen == Some(at), |row| row.bg(hover))
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .text_size(px(TEXT_ROW))
                .child(
                    div()
                        .flex_none()
                        .min_w(px(SUGGESTION_NAME_WIDTH))
                        .font_family(palette_mono())
                        .text_color(palette.accent_text)
                        .child(name),
                )
                .child(div().flex_1().min_w_0().truncate().children(about))
                .child(
                    div()
                        .flex_none()
                        .font_family(palette_mono())
                        .text_size(px(TEXT_SM))
                        .text_color(palette.fg_muted)
                        .child(end),
                )
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.accept_suggestion(&accepted, window, cx);
                }))
        });
        let list = v_flex()
            .occlude()
            .w(px(SUGGESTIONS_WIDTH))
            .popover_style(cx)
            // The keyboard stays in the box.
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .p(px(5.0))
            .child(line(title.into_owned()))
            .children(rows)
            .child(
                div()
                    .mt(px(5.0))
                    .border_t_1()
                    .border_color(palette.border)
                    .child(line(t!("search.both").into_owned())),
            );
        deferred(
            div()
                .absolute()
                .top(px(SEARCH_HEIGHT + 4.0))
                .left_0()
                .w_full()
                .flex()
                .justify_center()
                .child(div().flex_none().child(list)),
        )
        .with_priority(1)
        .into_any_element()
    }
}

fn example_path() -> &'static str {
    match cfg!(windows) {
        true => "System32",
        false => "/opt",
    }
}
