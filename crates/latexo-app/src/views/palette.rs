//! The palette (`Ctrl+K`): the processes, the views, the lanes and the actions in one search. The
//! processes are the ones of the moment it opens, so the rows do not move while the user types.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::command::{CommandGroup, CommandItem};
use gpui_kit::component::*;
use gpui_kit::*;
use latexo_core::process::{ProcessQuery, ProcessView};
use latexo_sensors::files::KNOWS_FILE_USERS;
use rust_i18n::t;
use telaio_ui::components::command_palette::fuzzy::{Match, rank_labels};
use telaio_ui::components::{
    CommandPalette, PaletteHandles, highlighted, icon_leading, palette_list, palette_row,
};

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::nav::Screen;

use super::lanes::{lane_icon, lane_label};
use super::root::AppView;
use super::title_bar::screen_label;

/// The processes shown before typing, and the most that show after.
const BUSIEST: usize = 5;
const MAX_PROCESSES: usize = 20;

/// What a row does.
#[derive(Clone, Copy)]
enum Choice {
    Process(u32),
    Screen(Screen),
    Lane(Lane),
    Run(fn(&mut AppView, &mut Window, &mut Context<AppView>)),
}

/// A row: what it says, its icon, what it does and the words at its end.
struct Entry {
    icon: IconName,
    detail: Option<SharedString>,
    choice: Choice,
}

/// The rows of one kind, under a title, with the labels they are searched by.
struct Section {
    title: String,
    labels: Vec<String>,
    entries: Vec<Entry>,
    /// The most rows shown before typing and after.
    most: (usize, usize),
}

impl Section {
    fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            labels: Vec::new(),
            entries: Vec::new(),
            most: (usize::MAX, usize::MAX),
        }
    }

    fn add(&mut self, label: String, icon: IconName, detail: Option<String>, choice: Choice) {
        self.labels.push(label);
        self.entries.push(Entry {
            icon,
            detail: detail.map(SharedString::from),
            choice,
        });
    }

    fn ranked(&self, query: &str) -> Vec<Match> {
        let mut found = rank_labels(query, &self.labels);
        found.truncate(match query.is_empty() {
            true => self.most.0,
            false => self.most.1,
        });
        found
    }
}

/// The rows for what is typed, kept until it changes. The section with the best match goes first.
#[derive(Default)]
struct Ranked {
    query: Option<String>,
    sections: Vec<(usize, Vec<Match>)>,
}

impl Ranked {
    fn update(&mut self, query: String, sections: &[Section]) {
        if self.query.as_ref() == Some(&query) {
            return;
        }
        let ranked = sections.iter().map(|section| section.ranked(&query));
        self.sections = ranked
            .enumerate()
            // A section without rows would leave its title alone.
            .filter(|(_, found)| !found.is_empty())
            .collect();
        if !query.is_empty() {
            self.sections
                .sort_by_key(|(_, found)| std::cmp::Reverse(found.first().map(|m| m.score)));
        }
        self.query = Some(query);
    }
}

impl AppView {
    fn palette_sections(&self) -> Vec<Section> {
        let mut processes = Section::new(t!("nav.processes"));
        processes.most = (BUSIEST, MAX_PROCESSES);
        if let Some(sample) = self.monitor.latest.as_deref() {
            let query = ProcessQuery {
                view: ProcessView::List,
                ..ProcessQuery::default()
            };
            for row in query.rows(&sample.processes, self.logical_cores()) {
                let detail = format!("{}   {}", format::percent(row.cpu / 100.0, 1), row.pid);
                processes.add(
                    row.name,
                    IconName::AppWindow,
                    Some(detail),
                    Choice::Process(row.pid),
                );
            }
        }
        let mut places = Section::new(t!("palette.go"));
        for screen in Screen::ALL {
            let icon = match screen {
                Screen::Charts => IconName::ChartArea,
                Screen::Processes => IconName::List,
                Screen::Connections => IconName::Network,
                Screen::Alerts => IconName::TriangleAlert,
            };
            places.add(screen_label(screen), icon, None, Choice::Screen(screen));
        }
        for lane in self.shown_lanes(self.axis()) {
            let place = Some(t!("nav.charts").into_owned());
            places.add(lane_label(lane), lane_icon(lane), place, Choice::Lane(lane));
        }
        vec![processes, places, self.palette_actions()]
    }

    fn palette_actions(&self) -> Section {
        let mut actions = Section::new(t!("palette.actions"));
        let pause = match self.lanes.is_paused() {
            true => (t!("palette.resume"), IconName::Play),
            false => (t!("palette.pause"), IconName::Pause),
        };
        actions.add(
            pause.0.into_owned(),
            pause.1,
            None,
            Choice::Run(|view, _, cx| view.toggle_pause(cx)),
        );
        if KNOWS_FILE_USERS {
            actions.add(
                t!("files.who").into_owned(),
                IconName::FileSearch,
                None,
                Choice::Run(|view, window, cx| view.pick_file(window, cx)),
            );
        }
        let pill = match self.pill.is_some() {
            true => t!("palette.close_pill"),
            false => t!("palette.open_pill"),
        };
        actions.add(
            pill.into_owned(),
            IconName::RectangleHorizontal,
            None,
            Choice::Run(|view, window, cx| {
                let on = view.pill.is_none();
                view.set_floating_pill(on, window, cx);
            }),
        );
        actions.add(
            t!("settings.export").into_owned(),
            IconName::Download,
            None,
            Choice::Run(|view, window, cx| view.export_history(window, cx)),
        );
        actions.add(
            t!("nav.settings").into_owned(),
            IconName::Settings,
            Some("Ctrl+,".to_string()),
            Choice::Run(|view, window, cx| view.open_settings(None, window, cx)),
        );
        actions
    }

    pub(super) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        let sections: Rc<[Section]> = self.palette_sections().into();
        let ranked = Rc::new(RefCell::new(Ranked::default()));
        let view = cx.weak_entity();
        CommandPalette::new(t!("search.everything")).open(window, cx, move |handles, _, cx| {
            let mut ranked = ranked.borrow_mut();
            ranked.update(handles.query(cx).trim().to_string(), &sections);
            palette_rows(handles, &sections, &ranked.sections, view.clone(), cx)
        });
    }

    fn run_choice(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_window(window, cx);
        match choice {
            Choice::Process(pid) => self.show_process(pid, window, cx),
            Choice::Screen(screen) => {
                self.open_lane(None, cx);
                self.show(screen, cx);
            }
            Choice::Lane(lane) => {
                self.show(Screen::Charts, cx);
                self.open_lane(Some(lane), cx);
            }
            Choice::Run(run) => run(self, window, cx),
        }
    }
}

fn palette_rows(
    handles: &PaletteHandles,
    sections: &[Section],
    ranked: &[(usize, Vec<Match>)],
    view: WeakEntity<AppView>,
    cx: &App,
) -> AnyElement {
    let mut command = palette_list(handles, cx);
    let mut choices: Vec<Vec<Choice>> = Vec::with_capacity(ranked.len());
    for (section, found) in ranked {
        let section = &sections[*section];
        let mut group = CommandGroup::new().label(section.title.clone());
        for found in found {
            let entry = &section.entries[found.index];
            let label = section.labels[found.index].clone();
            let (icon, detail) = (entry.icon, entry.detail.clone());
            let positions = found.positions.clone();
            group = group.item(CommandItem::new().child(move |_, cx| {
                palette_row(
                    icon_leading(icon, cx),
                    highlighted(&label, &positions, cx),
                    detail.clone(),
                    cx,
                )
            }));
        }
        command = command.group(group);
        choices.push(
            found
                .iter()
                .map(|found| section.entries[found.index].choice)
                .collect(),
        );
    }
    command
        .on_confirm(move |index, window, cx| {
            let chosen = choices
                .get(index.section)
                .and_then(|rows| rows.get(index.row));
            let Some(choice) = chosen.copied() else {
                return;
            };
            window.close_dialog(cx);
            // Once the dialog is gone: a choice may open another one.
            let view = view.clone();
            window.defer(cx, move |window, cx| {
                let _ = view.update(cx, |view, cx| view.run_choice(choice, window, cx));
            });
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Choice, Ranked, Section};
    use crate::state::nav::Screen;
    use gpui_kit::assets::IconName;
    use pretty_assertions::assert_eq;

    fn section(labels: &[&str], most: (usize, usize)) -> Section {
        let mut section = Section::new("title");
        for label in labels {
            section.add(
                label.to_string(),
                IconName::Play,
                None,
                Choice::Screen(Screen::Charts),
            );
        }
        section.most = most;
        section
    }

    fn rows(query: &str) -> Vec<(usize, usize)> {
        let sections = [
            section(&["rustc", "settingsd", "firefox"], (2, 20)),
            section(&["Settings", "Pause"], (usize::MAX, usize::MAX)),
        ];
        let mut ranked = Ranked::default();
        ranked.update(query.to_string(), &sections);
        ranked
            .sections
            .iter()
            .flat_map(|(at, found)| found.iter().map(|found| (*at, found.index)))
            .collect()
    }

    #[test]
    fn before_typing_the_sections_keep_their_order() {
        assert_eq!(rows(""), [(0, 0), (0, 1), (1, 0), (1, 1)]);
    }

    #[test]
    fn the_best_section_goes_first_and_an_empty_one_is_left_out() {
        assert_eq!(rows("pause"), [(1, 1)]);
        assert_eq!(rows("firef"), [(0, 2)]);
        assert_eq!(rows("nothing like this"), []);
    }
}
