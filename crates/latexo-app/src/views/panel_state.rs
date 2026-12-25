//! What the panel of the selected process knows and when it is read. The part in sight is read every
//! two seconds and the others only now and then, for the numbers of their tabs. It goes with the
//! samples, so it slows down with them while the window is out of sight.

use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::input::InputState;
use gpui_kit::*;
use latexo_core::connections::Connection;
use latexo_core::threads::{ThreadReading, Threads};
use latexo_sensors::control::{self, Details};
use latexo_sensors::files::{self, KNOWS_FILE_USERS, UsedFile};
use latexo_sensors::threads::KNOWS_THREADS;
use latexo_sensors::{connections, threads};
use rust_i18n::t;

use crate::state::nav::Screen;

use super::root::AppView;

/// How often the part in sight is read. A little less than two samples of a second.
const READ_EVERY: Duration = Duration::from_millis(1800);
/// How often everything is. On Windows the connections start a program each time.
const READ_ALL_EVERY: Duration = Duration::from_secs(if cfg!(windows) { 30 } else { 10 });

/// The parts of the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanelTab {
    /// What it is and its last minute.
    #[default]
    Summary,
    /// The files it uses.
    Files,
    /// Its connections.
    Connections,
    /// Its threads.
    Threads,
    /// The environment it opened with.
    Environment,
}

impl PanelTab {
    /// The parts this platform can tell, in order.
    pub fn all() -> impl Iterator<Item = PanelTab> {
        [
            PanelTab::Summary,
            PanelTab::Files,
            PanelTab::Connections,
            PanelTab::Threads,
            PanelTab::Environment,
        ]
        .into_iter()
        .filter(|tab| match tab {
            PanelTab::Files => KNOWS_FILE_USERS,
            PanelTab::Threads => KNOWS_THREADS,
            _ => true,
        })
    }

    /// Its name.
    pub fn label(self) -> String {
        match self {
            PanelTab::Summary => t!("panel.summary"),
            PanelTab::Files => t!("panel.files"),
            PanelTab::Connections => t!("nav.connections"),
            PanelTab::Threads => t!("panel.threads"),
            PanelTab::Environment => t!("panel.environment"),
        }
        .into_owned()
    }

    /// What its search box says.
    pub fn search(self) -> String {
        match self {
            PanelTab::Summary => return String::new(),
            PanelTab::Files => t!("panel.search_files"),
            PanelTab::Connections => t!("panel.search_connections"),
            PanelTab::Threads => t!("panel.search_threads"),
            PanelTab::Environment => t!("panel.search_environment"),
        }
        .into_owned()
    }
}

/// Something of the process that may not be there yet, or be private.
#[derive(Debug, Clone, Default)]
pub enum Known<T> {
    /// It has not been read.
    #[default]
    Unread,
    /// Only the administrator can read it.
    Private,
    /// As it was read.
    Read(T),
}

impl<T> Known<T> {
    fn from(read: Option<T>) -> Self {
        read.map_or(Known::Private, Known::Read)
    }

    /// What was read.
    pub fn get(&self) -> Option<&T> {
        match self {
            Known::Read(value) => Some(value),
            _ => None,
        }
    }
}

/// The panel of the selected process.
pub struct PanelState {
    /// The part in sight.
    pub tab: PanelTab,
    /// The search box of the part in sight.
    pub search: Entity<InputState>,
    /// Whether its height is being changed.
    pub resizing: bool,
    /// What the list does not know about the process.
    pub details: Option<Details>,
    /// Its files.
    pub files: Known<Rc<Vec<UsedFile>>>,
    /// Its connections.
    pub connections: Known<Rc<Vec<Connection>>>,
    /// Its threads.
    pub threads: Known<Rc<Threads>>,
    /// Its environment, only while it shows.
    pub environment: Known<Rc<Vec<(String, String)>>>,
    /// The secrets of the environment shown on purpose, by name.
    pub revealed: HashSet<String>,
    /// The scroll of the table in sight.
    pub scroll: UniformListScrollHandle,
    opened: Instant,
    read_at: Option<Instant>,
    read_all_at: Option<Instant>,
    reading: Option<Task<()>>,
}

/// What has been read at once.
struct Reading {
    time: Instant,
    details: Option<Details>,
    files: Option<Option<Vec<UsedFile>>>,
    connections: Option<Vec<Connection>>,
    threads: Option<Vec<ThreadReading>>,
    environment: Option<Option<Vec<(String, String)>>>,
}

impl Reading {
    /// Reads `tab` of some processes, or everything but the environment too when it is `all`.
    fn new(pids: &[u32], tab: PanelTab, all: bool) -> Self {
        let wants = |wanted: PanelTab| all || tab == wanted;
        // The connections need the service.
        let details = (wants(PanelTab::Summary) || wants(PanelTab::Connections))
            .then(|| control::details(pids))
            .flatten();
        let service = details.as_ref().and_then(|d| d.service.as_deref());
        let connections = wants(PanelTab::Connections).then(|| {
            let mut read = connections::read();
            read.retain(|connection| match (connection.pid, &connection.service) {
                (Some(pid), _) => pids.contains(&pid),
                (None, owner) => owner.is_some() && owner.as_deref() == service,
            });
            read
        });
        Self {
            files: (KNOWS_FILE_USERS && wants(PanelTab::Files)).then(|| files::used_by(pids)),
            connections,
            environment: (tab == PanelTab::Environment)
                .then(|| pids.first().and_then(|pid| control::environment(*pid))),
            details,
            time: Instant::now(),
            threads: (KNOWS_THREADS && wants(PanelTab::Threads)).then(|| threads::read(pids)),
        }
    }
}

impl PanelState {
    /// Nothing read yet.
    pub fn new(search: Entity<InputState>) -> Self {
        Self {
            tab: PanelTab::default(),
            search,
            resizing: false,
            details: None,
            files: Known::Unread,
            connections: Known::Unread,
            threads: Known::Unread,
            environment: Known::Unread,
            revealed: HashSet::new(),
            scroll: UniformListScrollHandle::new(),
            opened: Instant::now(),
            read_at: None,
            read_all_at: None,
            reading: None,
        }
    }

    /// Forgets the process, for another one or none. The tab and the search stay.
    pub fn clear(&mut self) {
        *self = Self {
            tab: self.tab,
            resizing: self.resizing,
            ..Self::new(self.search.clone())
        };
    }

    /// Keeps what was read, `true` when something shows for the first time.
    fn take(&mut self, reading: Reading, processors: usize) -> bool {
        let mut first = false;
        if let Some(details) = reading.details {
            first |= self.details.is_none();
            self.details = Some(details);
        }
        if let Some(files) = reading.files {
            first |= matches!(self.files, Known::Unread);
            self.files = Known::from(files.map(Rc::new));
        }
        if let Some(connections) = reading.connections {
            first |= matches!(self.connections, Known::Unread);
            self.connections = Known::Read(Rc::new(connections));
        }
        if let Some(read) = reading.threads {
            let time = reading.time.duration_since(self.opened).as_secs_f64();
            let mut threads = self.threads.get().cloned().unwrap_or_default();
            first |= !threads.measured();
            Rc::make_mut(&mut threads).push(time, read, processors);
            self.threads = Known::Read(threads);
        }
        if let Some(environment) = reading.environment {
            first |= matches!(self.environment, Known::Unread);
            self.environment = Known::from(environment.map(Rc::new));
        }
        first
    }

    /// Whether what a thread takes is still to be known: that needs a second reading soon.
    fn waits_for_threads(&self) -> bool {
        self.tab == PanelTab::Threads && !self.threads.get().is_some_and(|t| t.measured())
    }
}

impl AppView {
    /// Shows another part of the panel.
    pub(super) fn show_tab(&mut self, tab: PanelTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel.tab == tab {
            return;
        }
        self.panel.tab = tab;
        self.panel.scroll = UniformListScrollHandle::new();
        // Out of sight, the environment and its secrets are forgotten.
        self.panel.environment = Known::Unread;
        self.panel.revealed.clear();
        self.panel.search.update(cx, |search, cx| {
            search.set_value("", window, cx);
            search.set_placeholder(tab.search(), window, cx);
        });
        self.panel.reading = None;
        self.panel.read_at = None;
        self.read_panel(cx);
        cx.notify();
    }

    /// Reads the panel again, whole: another process was chosen or something was done to it.
    pub(super) fn reread_panel(&mut self, cx: &mut Context<Self>) {
        self.panel.reading = None;
        self.panel.read_at = None;
        self.panel.read_all_at = None;
        self.read_panel(cx);
    }

    /// Reads the panel if it is time to.
    pub(super) fn read_panel(&mut self, cx: &mut Context<Self>) {
        let due = |at: Option<Instant>, every| at.is_none_or(|at| at.elapsed() >= every);
        if self.panel.reading.is_some()
            || self.screen != Screen::Processes
            || !(due(self.panel.read_at, READ_EVERY) || self.panel.waits_for_threads())
        {
            return;
        }
        let Some(row) = self.selected_row() else {
            return;
        };
        let all = due(self.panel.read_all_at, READ_ALL_EVERY);
        let now = Instant::now();
        self.panel.read_at = Some(now);
        if all {
            self.panel.read_all_at = Some(now);
        }
        let (tab, processors) = (self.panel.tab, self.logical_cores());
        let read = cx.background_spawn(async move { Reading::new(&row.members, tab, all) });
        // Choosing something else drops the task, so what arrives is of the process shown.
        self.panel.reading = Some(cx.spawn(async move |view, cx| {
            let reading = read.await;
            let _ = view.update(cx, |view, cx| {
                view.panel.reading = None;
                // The rest is drawn with the next sample.
                if view.panel.take(reading, processors) {
                    cx.notify();
                }
            });
        }));
    }
}
