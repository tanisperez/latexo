//! "Who uses a file?": a dialog with the processes that have a file open, or something inside a
//! folder. The file comes from the system's dialog or is dropped on the window.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_sensors::control::{self, ControlError};
use latexo_sensors::files::{self, FileUse, FileUser};
use rust_i18n::t;
use telaio_ui::components::{
    ModalPlacement, framed_dialog, modal_body, modal_footer, modal_header,
};

use crate::theme::PaletteExt;
use crate::theme::metrics::{CONTROL_HEIGHT, FILE_USER_HEIGHT, TEXT_SM};

use super::root::AppView;
use super::widgets::{empty_line, palette_mono};

/// The width of the dialog.
const WIDTH: f32 = 540.0;
/// The rows that show without scrolling.
const ROWS_SHOWN: f32 = 8.0;
/// What a process gets to close its files before they are looked at again.
const AFTER_END: Duration = Duration::from_millis(400);

struct FileUsers {
    path: PathBuf,
    /// `None` while they are being looked for.
    users: Option<Vec<FileUser>>,
    scroll: ScrollHandle,
}

impl AppView {
    /// Asks for a file with the system's dialog and shows who uses it.
    pub(super) fn pick_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |view, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = view.update_in(cx, |_, window, cx| show_file_users(path, window, cx));
            }
        })
        .detach();
    }
}

/// Shows who uses `path`, a file or a folder.
pub(super) fn show_file_users(path: PathBuf, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let view = FileUsers {
            path,
            users: None,
            scroll: ScrollHandle::new(),
        };
        view.read(Duration::ZERO, cx);
        view
    });
    window.open_dialog(cx, move |dialog, window, _| {
        let view = view.clone();
        framed_dialog(
            dialog,
            WIDTH,
            None,
            ModalPlacement::DEFAULT,
            window,
            move |_, _| view.clone().into_any_element(),
        )
    });
}

impl FileUsers {
    fn read(&self, after: Duration, cx: &mut Context<Self>) {
        let path = self.path.clone();
        cx.spawn(async move |view, cx| {
            if !after.is_zero() {
                cx.background_executor().timer(after).await;
            }
            let users = cx
                .background_spawn(async move { files::users(&path) })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.users = Some(users);
                cx.notify();
            });
        })
        .detach();
    }

    fn end(&mut self, pid: u32, window: &mut Window, cx: &mut Context<Self>) {
        match control::end(&[pid]) {
            Err(ControlError::Denied) => {
                let text = t!("processes.end_denied").into_owned();
                window.push_notification(Notification::error(text), cx);
            }
            Ok(()) | Err(ControlError::NotFound) => {}
        }
        self.read(AFTER_END, cx);
    }

    fn row(&self, user: &FileUser, first: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let pid = user.pid;
        h_flex()
            .flex_none()
            .h(px(FILE_USER_HEIGHT))
            .gap(px(8.0))
            .items_center()
            .when(!first, |row| row.border_t_1().border_color(palette.border))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(user.name.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .font_family(palette_mono())
                    .text_size(px(TEXT_SM))
                    .text_color(palette.fg_muted)
                    .child(pid.to_string()),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .mr(px(4.0))
                    .text_size(px(TEXT_SM))
                    .text_color(palette.fg_muted)
                    .child(
                        match user.does {
                            FileUse::Writes => t!("files.writes"),
                            FileUse::Reads => t!("files.reads"),
                            FileUse::Runs => t!("files.runs"),
                            FileUse::Inside => t!("files.inside"),
                        }
                        .into_owned(),
                    ),
            )
            .child(
                Button::new(("file-user-end", pid as usize))
                    .label(t!("processes.end_confirm").into_owned())
                    .outline()
                    .h(px(CONTROL_HEIGHT))
                    .text_color(palette.danger)
                    .on_click(cx.listener(move |view, _, window, cx| view.end(pid, window, cx))),
            )
    }
}

impl Render for FileUsers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let icon = match self.path.is_dir() {
            true => IconName::Folder,
            false => IconName::File,
        };
        let rows = self.users.clone().unwrap_or_default();
        let message = match &self.users {
            None => Some(t!("common.reading")),
            Some(users) if users.is_empty() => Some(t!("files.nobody")),
            Some(_) => None,
        };
        let rows = rows
            .iter()
            .enumerate()
            .map(|(index, user)| self.row(user, index == 0, cx).into_any_element())
            .collect::<Vec<_>>();
        v_flex()
            .child(modal_header(t!("files.title").into_owned(), cx))
            .child(
                modal_body()
                    .child(
                        h_flex()
                            .gap(px(9.0))
                            .items_center()
                            .child(
                                Icon::new(icon)
                                    .with_size(px(15.0))
                                    .flex_none()
                                    .text_color(palette.fg_muted),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(palette_mono())
                                    .text_size(px(12.5))
                                    .child(short(&self.path)),
                            ),
                    )
                    .children(message.map(|text| empty_line(text, &palette)))
                    .child(
                        v_flex()
                            .id("file-users")
                            .max_h(px(FILE_USER_HEIGHT * ROWS_SHOWN))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(rows),
                    ),
            )
            .child(
                modal_footer(cx).justify_start().child(
                    div()
                        .text_size(px(TEXT_SM))
                        .text_color(palette.fg_muted)
                        .child(t!("files.drop").into_owned()),
                ),
            )
    }
}

/// A path with the home folder as `~`.
fn short(path: &Path) -> String {
    let home = std::env::home_dir();
    match home.and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}
