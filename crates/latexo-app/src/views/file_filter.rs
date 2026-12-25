//! The filter by file of the Processes view: only the processes that use a file, or something
//! inside a folder, and what each one does with it. The file comes from the system's dialog or is
//! dropped on the window.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::process::{ProcessView, Row};
use latexo_sensors::files::{self, FileUse};
use rust_i18n::t;

use crate::state::format;
use crate::state::nav::Screen;
use crate::theme::metrics::{
    FILTER_MAX_WIDTH, RADIUS_LG, RADIUS_MD, RADIUS_SM, ROW_PADDING, TEXT_ROW, TEXT_SM,
};
use crate::theme::{Palette, PaletteExt};

use super::root::AppView;
use super::widgets::palette_mono;

/// How often the users of the file are looked for while the table shows.
const READ_EVERY: Duration = Duration::from_millis(1800);

/// The most characters of the path in the bar over the table.
const FILTER_PATH: usize = 40;
/// And in the notice while it is dragged.
const NOTICE_PATH: usize = 80;

/// The file the table is filtered by.
pub struct FileFilter {
    path: PathBuf,
    /// Whether it is a folder.
    pub folder: bool,
    /// What each process does with it, `None` while they are looked for.
    pub users: Option<HashMap<u32, FileUse>>,
    /// How the processes were arranged before.
    view: ProcessView,
    read_at: Instant,
    reading: Option<Task<()>>,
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
                let _ = view.update(cx, |view, cx| view.filter_by_file(path, cx));
            }
        })
        .detach();
    }

    /// Leaves only the processes that use `path`, a file or a folder.
    pub(super) fn filter_by_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let view = match &self.file_filter {
            Some(filter) => filter.view,
            None => self.query.view,
        };
        self.file_filter = Some(FileFilter {
            folder: path.is_dir(),
            path,
            users: None,
            view,
            read_at: Instant::now(),
            reading: None,
        });
        self.query.view = ProcessView::List;
        self.query.only = Some(Default::default());
        self.show(Screen::Processes, cx);
        self.refresh_rows();
        self.look_for_users(cx);
        cx.notify();
    }

    /// Shows every process again, as they were.
    pub(super) fn clear_file_filter(&mut self, cx: &mut Context<Self>) {
        if let Some(filter) = self.file_filter.take() {
            self.query.view = filter.view;
            self.query.only = None;
            self.refresh_rows();
            cx.notify();
        }
    }

    /// Looks for the users of the file again, if it is time to.
    pub(super) fn refresh_file_users(&mut self, cx: &mut Context<Self>) {
        let due = |filter: &FileFilter| filter.read_at.elapsed() >= READ_EVERY;
        if self.file_filter.as_ref().is_some_and(due) {
            self.look_for_users(cx);
        }
    }

    fn look_for_users(&mut self, cx: &mut Context<Self>) {
        let Some(filter) = &mut self.file_filter else {
            return;
        };
        if filter.reading.is_some() {
            return;
        }
        filter.read_at = Instant::now();
        let path = filter.path.clone();
        let read = cx.background_spawn(async move { files::users(&path) });
        // Another file drops the task with its filter.
        filter.reading = Some(cx.spawn(async move |view, cx| {
            let users = read.await;
            let _ = view.update(cx, |view, cx| {
                if let Some(filter) = &mut view.file_filter {
                    filter.reading = None;
                    view.query.only = Some(users.iter().map(|user| user.pid).collect());
                    filter.users = Some(users.iter().map(|user| (user.pid, user.does)).collect());
                    view.refresh_rows();
                    cx.notify();
                }
            });
        }));
    }

    /// What a row does with the file, in a word.
    pub(super) fn file_use(&self, row: &Row) -> Option<String> {
        let users = self.file_filter.as_ref()?.users.as_ref()?;
        let does = row.members.iter().filter_map(|pid| users.get(pid)).min()?;
        Some(
            match does {
                FileUse::Writes => t!("files.writes"),
                FileUse::Reads | FileUse::Library => t!("files.reads"),
                FileUse::Runs => t!("files.runs"),
                FileUse::Inside => t!("files.inside"),
            }
            .into_owned(),
        )
    }

    /// The filter in the bar over the table, with the button that takes it away.
    pub(super) fn file_chip(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let filter = self.file_filter.as_ref()?;
        let (hover, pressed) = (palette.hover, palette.pressed);
        Some(
            h_flex()
                .min_w_0()
                .max_w(px(FILTER_MAX_WIDTH))
                .h(px(28.0))
                .pl(px(10.0))
                .pr(px(3.0))
                .gap(px(7.0))
                .items_center()
                .rounded(px(RADIUS_MD))
                .bg(palette.accent_subtle)
                .text_color(palette.accent_text)
                .child(file_icon(filter.folder).with_size(px(14.0)).flex_none())
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::MEDIUM)
                        .child(t!("files.used_by").into_owned()),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(palette_mono())
                        .text_size(px(TEXT_SM))
                        .child(format::short_path(&filter.path, FILTER_PATH)),
                )
                .child(
                    div()
                        .id("file-filter-clear")
                        .flex_none()
                        .size(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(RADIUS_SM))
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .active(move |style| style.bg(pressed))
                        .child(Icon::new(IconName::X).with_size(px(12.0)))
                        .on_click(cx.listener(|view, _, _, cx| view.clear_file_filter(cx))),
                ),
        )
    }

    /// Says what dropping a file does, while one is dragged over the window.
    pub(super) fn drop_notice(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let path = self.dropping.as_ref().filter(|_| cx.has_active_drag())?;
        let palette = cx.palette();
        Some(
            div()
                .absolute()
                .inset_0()
                .p(px(ROW_PADDING))
                .bg(palette.scrim)
                .child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(RADIUS_LG))
                        .border_2()
                        .border_dashed()
                        .border_color(palette.accent)
                        .child(
                            v_flex()
                                .max_w(relative(0.8))
                                .items_center()
                                .gap(px(8.0))
                                .px(px(34.0))
                                .py(px(22.0))
                                .rounded(px(RADIUS_LG))
                                .bg(palette.modal)
                                .border_1()
                                .border_color(palette.border_strong)
                                .child(
                                    Icon::new(IconName::FileSearch)
                                        .with_size(px(34.0))
                                        .text_color(palette.accent_text),
                                )
                                .child(
                                    div()
                                        .text_size(px(17.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(t!("files.drop").into_owned()),
                                )
                                .child(
                                    div()
                                        .max_w_full()
                                        .truncate()
                                        .font_family(palette_mono())
                                        .text_size(px(TEXT_ROW))
                                        .text_color(palette.fg_muted)
                                        .child(format::short_path(path, NOTICE_PATH)),
                                ),
                        ),
                ),
        )
    }

    /// Remembers the file dragged over the window.
    pub(super) fn drag_file(&mut self, path: Option<&Path>, cx: &mut Context<Self>) {
        if self.dropping.as_deref() != path {
            self.dropping = path.map(Path::to_path_buf);
            cx.notify();
        }
    }
}

fn file_icon(folder: bool) -> Icon {
    Icon::new(match folder {
        true => IconName::Folder,
        false => IconName::File,
    })
}
