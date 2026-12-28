//! The process list: one [`ProcessInfo`] per process, and the rows of the Processes view
//! ([`ProcessQuery::rows`]): grouped by application, as a tree or one by one, sorted, filtered and
//! searched.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::search::{Fragment, Search};
use crate::traffic::Rate;

/// One running process.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProcessInfo {
    /// Process id.
    pub pid: u32,
    /// Parent process id.
    pub parent: Option<u32>,
    /// The executable name: `firefox`, `chrome.exe`.
    pub name: String,
    /// The owner's user name, `None` when it cannot be read.
    pub user: Option<String>,
    /// CPU in percent of one logical processor, so a busy process with four threads can show
    /// 400 %.
    pub cpu_percent: f32,
    /// Resident memory in bytes.
    pub memory: u64,
    /// Bytes read per second over the last interval.
    pub disk_read_per_sec: f64,
    /// Bytes written per second over the last interval.
    pub disk_write_per_sec: f64,
    /// Its busy share of the graphics card, 0 to 1, when the driver reports it.
    pub gpu: Option<f32>,
    /// Owned by the user running Latexo, so an app rather than a system process.
    pub own: bool,
    /// When it started, in Unix seconds. With the PID, it names one process for good.
    pub started: u64,
    /// Stopped by a signal, until it is told to go on.
    pub paused: bool,
    /// What it was opened with, `None` when it cannot be read. It may hold passwords: it must
    /// never reach the log.
    pub command: Option<Arc<str>>,
    /// The file of the program, `None` when it cannot be read.
    pub path: Option<Arc<str>>,
    /// Its memory moved to the disk, in bytes. Read only when it is asked for.
    pub swap: Option<u64>,
    /// How many threads it has. Read only when it is asked for.
    pub threads: Option<u32>,
    /// What it receives and sends, `None` when the system does not tell.
    pub network: Option<Rate>,
}

impl ProcessInfo {
    /// Disk throughput, read and write together.
    pub fn disk_per_sec(&self) -> f64 {
        self.disk_read_per_sec + self.disk_write_per_sec
    }
}

/// The columns of the process table, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProcessColumn {
    /// The name.
    Name,
    /// The process id.
    Pid,
    /// CPU usage, the default.
    #[default]
    Cpu,
    /// Resident memory.
    Memory,
    /// Memory moved to the disk.
    Swap,
    /// Disk throughput.
    Disk,
    /// Network throughput.
    Network,
    /// The share of the graphics card.
    Gpu,
    /// How many threads it has.
    Threads,
    /// How long it has been open.
    Open,
    /// The owner.
    User,
    /// What it was opened with.
    Command,
}

impl ProcessColumn {
    /// Whether a first click sorts ascending: text columns read A to Z, numbers biggest first.
    pub fn ascending_first(self) -> bool {
        matches!(
            self,
            ProcessColumn::Name | ProcessColumn::User | ProcessColumn::Pid | ProcessColumn::Command
        )
    }
}

/// How the processes are arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProcessView {
    /// One row per application, with everything it started added up.
    #[default]
    Apps,
    /// Each process under the one that started it.
    Tree,
    /// One row per process.
    List,
}

impl ProcessView {
    /// Every view, in the order of the selector.
    pub const ALL: [ProcessView; 3] = [ProcessView::Apps, ProcessView::Tree, ProcessView::List];
}

/// One row of the table: a process, or an application with all of its own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    /// The process, or the oldest one of the application.
    pub pid: u32,
    /// Its name.
    pub name: String,
    /// Its owner.
    pub user: Option<String>,
    /// Whether that is the user running Latexo.
    pub own: bool,
    /// How deep it hangs from another row.
    pub depth: usize,
    /// Whether other rows hang from it, and whether they show.
    pub children: bool,
    /// Whether the rows under it show.
    pub open: bool,
    /// Whether it stands for an application, with the processes of [`Row::members`] added up.
    pub app: bool,
    /// The processes it stands for, `pid` first.
    pub members: Vec<u32>,
    /// CPU, in percent of the whole machine.
    pub cpu: f32,
    /// Resident memory in bytes.
    pub memory: u64,
    /// Disk throughput, bytes per second.
    pub disk: f64,
    /// Share of the graphics card, 0 to 1.
    pub gpu: Option<f32>,
    /// When it started, in Unix seconds.
    pub started: u64,
    /// Whether every process of it is stopped.
    pub paused: bool,
    /// What the process, or the oldest one of the application, was opened with.
    pub command: Option<Arc<str>>,
    /// Memory moved to the disk, in bytes.
    pub swap: Option<u64>,
    /// How many threads it has.
    pub threads: Option<u32>,
    /// What it receives and sends.
    pub network: Option<Rate>,
    /// What tells it from the others of its name, while searching.
    pub fragment: Option<Fragment>,
}

impl Row {
    fn new(process: &ProcessInfo, threads: f32) -> Self {
        Self {
            pid: process.pid,
            name: process.name.clone(),
            user: process.user.clone(),
            own: process.own,
            members: vec![process.pid],
            cpu: process.cpu_percent / threads,
            memory: process.memory,
            disk: process.disk_per_sec(),
            gpu: process.gpu,
            started: process.started,
            paused: process.paused,
            command: process.command.clone(),
            swap: process.swap,
            threads: process.threads,
            network: process.network,
            ..Self::default()
        }
    }

    /// Whether the system told nothing but its name: Windows keeps its own processes to the
    /// administrator. Their zeros are not readings.
    pub fn unread(&self) -> bool {
        self.user.is_none() && self.memory == 0
    }

    fn add(&mut self, process: &ProcessInfo, threads: f32) {
        self.members.push(process.pid);
        self.cpu += process.cpu_percent / threads;
        self.memory += process.memory;
        self.disk += process.disk_per_sec();
        self.gpu = added(self.gpu, process.gpu);
        self.swap = added(self.swap, process.swap);
        self.threads = added(self.threads, process.threads);
        self.network = added(self.network, process.network);
        self.paused &= process.paused;
    }
}

/// Two readings together, or the only one there is.
fn added<T: std::ops::Add<Output = T>>(a: Option<T>, b: Option<T>) -> Option<T> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a + b),
        (a, b) => a.or(b),
    }
}

/// How the table is arranged, sorted, filtered and searched.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProcessQuery {
    /// The arrangement.
    pub view: ProcessView,
    /// The sorted column.
    pub column: ProcessColumn,
    /// Ascending order.
    pub ascending: bool,
    /// Leave out the processes of other users: the system and its services.
    pub hide_system: bool,
    /// The search text, see [`Search`].
    pub search: String,
    /// Only these processes, by PID: the ones that use a file.
    pub only: Option<HashSet<u32>>,
    /// The rows opened (applications) or closed (tree) by the user, by PID.
    pub toggled: HashSet<u32>,
}

impl ProcessQuery {
    /// The query after a click on a column header: the same column flips the order, another one
    /// starts in its natural order.
    pub fn clicked(&mut self, column: ProcessColumn) {
        if self.column == column {
            self.ascending = !self.ascending;
        } else {
            self.column = column;
            self.ascending = column.ascending_first();
        }
    }

    /// Opens or closes a row.
    pub fn toggle(&mut self, pid: u32) {
        if !self.toggled.remove(&pid) {
            self.toggled.insert(pid);
        }
    }

    /// The rows of the table on a machine with `threads` logical processors. A search shows the
    /// processes it finds one by one.
    pub fn rows(&self, processes: &[ProcessInfo], threads: usize) -> Vec<Row> {
        let threads = threads.max(1) as f32;
        let search = Search::parse(&self.search);
        let wanted = |pid| self.only.as_ref().is_none_or(|only| only.contains(&pid));
        let seen: Vec<&ProcessInfo> = processes
            .iter()
            .filter(|process| process.own || !self.hide_system)
            .filter(|process| wanted(process.pid) && search.finds(process))
            .collect();
        if self.view == ProcessView::List || !search.is_empty() {
            let rows = seen.iter().map(|process| Row {
                fragment: search.fragment(process),
                ..Row::new(process, threads)
            });
            return self.sorted(rows.collect());
        }
        match self.view {
            ProcessView::Tree => self.tree_rows(&seen, threads),
            _ => self.app_rows(&seen, threads),
        }
    }

    fn sorted(&self, mut rows: Vec<Row>) -> Vec<Row> {
        rows.sort_by(|a, b| {
            let order = compare(self.column, a, b);
            let order = match self.ascending {
                true => order,
                false => order.reverse(),
            };
            order.then(a.pid.cmp(&b.pid))
        });
        rows
    }

    fn app_rows(&self, seen: &[&ProcessInfo], threads: f32) -> Vec<Row> {
        let mut apps: Vec<Vec<&ProcessInfo>> = Vec::new();
        let mut places: HashMap<(&str, Option<&str>), usize> = HashMap::new();
        let by_pid: HashMap<u32, &ProcessInfo> = seen.iter().map(|p| (p.pid, *p)).collect();
        for process in seen {
            let root = app_of(process, &by_pid);
            let place = *places
                .entry((&root.name, root.user.as_deref()))
                .or_insert_with(|| {
                    apps.push(Vec::new());
                    apps.len() - 1
                });
            // The oldest process that is an application by itself speaks for it.
            let app = &mut apps[place];
            app.push(process);
            let first = app[0];
            let is_root = |p: &ProcessInfo| p.pid == app_of(p, &by_pid).pid;
            let last = app.len() - 1;
            if is_root(process)
                && (!is_root(first) || (process.started, process.pid) < (first.started, first.pid))
            {
                app.swap(0, last);
            }
        }
        let rows = apps.iter().map(|app| {
            let mut row = Row::new(app[0], threads);
            for process in &app[1..] {
                row.add(process, threads);
            }
            row.app = true;
            row.children = app.len() > 1;
            row.open = row.children && self.toggled.contains(&row.pid);
            row
        });
        let mut out = Vec::new();
        for row in self.sorted(rows.collect()) {
            let members = match row.open {
                true => row.members.clone(),
                false => Vec::new(),
            };
            out.push(row);
            let members = members
                .iter()
                .filter_map(|pid| Some(Row::new(by_pid.get(pid)?, threads)));
            let members = self.sorted(members.collect());
            out.extend(members.into_iter().map(|row| Row { depth: 1, ..row }));
        }
        out
    }

    fn tree_rows(&self, seen: &[&ProcessInfo], threads: f32) -> Vec<Row> {
        let pids: HashSet<u32> = seen.iter().map(|process| process.pid).collect();
        let mut children: HashMap<Option<u32>, Vec<Row>> = HashMap::new();
        for process in seen {
            let parent = process
                .parent
                .filter(|parent| *parent != process.pid && pids.contains(parent));
            children
                .entry(parent)
                .or_default()
                .push(Row::new(process, threads));
        }
        let mut out = Vec::new();
        // The rows still to show, the next one last.
        let mut pending = self.sorted(children.remove(&None).unwrap_or_default());
        pending.reverse();
        while let Some(mut row) = pending.pop() {
            let under = children.remove(&Some(row.pid)).unwrap_or_default();
            row.children = !under.is_empty();
            row.open = row.children && !self.toggled.contains(&row.pid);
            if row.open {
                let depth = row.depth + 1;
                let under = self.sorted(under).into_iter().rev();
                pending.extend(under.map(|child| Row { depth, ..child }));
            }
            out.push(row);
        }
        out
    }
}

/// The programs that start others without being part of them: what they start is an application of
/// its own.
const LAUNCHERS: [&str; 32] = [
    "systemd",
    "init",
    "login",
    "sshd",
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "nu",
    "tmux",
    "tmux: server",
    "screen",
    "plasmashell",
    "plasma_session",
    "kwin_wayland",
    "kwin_x11",
    "krunner",
    "gnome-shell",
    "gnome-session-binary",
    "sway",
    "Hyprland",
    "explorer.exe",
    "services.exe",
    "svchost.exe",
    "winlogon.exe",
    "wininit.exe",
    "userinit.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "pwsh",
];

/// The process at the top of the application `process` is part of.
pub fn app_of<'a>(
    process: &'a ProcessInfo,
    by_pid: &HashMap<u32, &'a ProcessInfo>,
) -> &'a ProcessInfo {
    let mut app = process;
    // A chain of parents is short; the limit is for a broken one that turns in circles.
    for _ in 0..64 {
        let parent = app.parent.and_then(|parent| by_pid.get(&parent).copied());
        match parent {
            // The threads of the kernel and the processes the system started.
            Some(parent) if parent.pid <= 2 => break,
            Some(parent) if parent.name != app.name && is_launcher(&parent.name) => break,
            // Another user's: a service, or a program started as root.
            Some(parent) if parent.user != app.user => break,
            Some(parent) => app = parent,
            None => break,
        }
    }
    app
}

/// The programs that read commands: what hangs from them works in a terminal.
const SHELLS: [&str; 10] = [
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "nu",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "pwsh",
];

/// Whether a process is a shell.
pub fn is_shell(process: &ProcessInfo) -> bool {
    SHELLS.contains(&process.name.as_str())
}

/// Whether a process is a shell or was opened from one.
pub fn in_a_shell(process: &ProcessInfo, by_pid: &HashMap<u32, &ProcessInfo>) -> bool {
    let parent = |process: &&ProcessInfo| process.parent.and_then(|pid| by_pid.get(&pid).copied());
    // The same limit as in `app_of`.
    std::iter::successors(Some(process), parent)
        .take(64)
        .any(is_shell)
}

fn is_launcher(name: &str) -> bool {
    LAUNCHERS.contains(&name)
}

fn compare(column: ProcessColumn, a: &Row, b: &Row) -> Ordering {
    match column {
        ProcessColumn::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        ProcessColumn::Pid => a.pid.cmp(&b.pid),
        ProcessColumn::User => a.user.cmp(&b.user),
        ProcessColumn::Cpu => a.cpu.total_cmp(&b.cpu),
        ProcessColumn::Memory => a.memory.cmp(&b.memory),
        ProcessColumn::Disk => a.disk.total_cmp(&b.disk),
        ProcessColumn::Swap => a.swap.cmp(&b.swap),
        ProcessColumn::Network => rate(a).total_cmp(&rate(b)),
        ProcessColumn::Threads => a.threads.cmp(&b.threads),
        // The longest open is the one that started first.
        ProcessColumn::Open => b.started.cmp(&a.started),
        ProcessColumn::Command => a.command.cmp(&b.command),
        ProcessColumn::Gpu => a.gpu.unwrap_or(-1.0).total_cmp(&b.gpu.unwrap_or(-1.0)),
    }
}

/// What a row receives and sends together, less than nothing when it is not known.
fn rate(row: &Row) -> f64 {
    row.network.map_or(-1.0, |rate| rate.total())
}

/// The PIDs of `root` and every descendant, `root` first, for "end the process tree".
pub fn tree(processes: &[ProcessInfo], root: u32) -> Vec<u32> {
    let mut found = vec![root];
    let mut index = 0;
    while index < found.len() {
        let parent = found[index];
        for process in processes {
            if process.parent == Some(parent) && !found.contains(&process.pid) {
                found.push(process.pid);
            }
        }
        index += 1;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn process(pid: u32, parent: u32, name: &str, cpu: f32) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent: Some(parent),
            name: name.to_string(),
            cpu_percent: cpu,
            memory: u64::from(pid) * 10,
            own: true,
            started: u64::from(pid),
            ..ProcessInfo::default()
        }
    }

    fn names(rows: &[Row]) -> Vec<(&str, usize)> {
        rows.iter()
            .map(|row| (row.name.as_str(), row.depth))
            .collect()
    }

    fn list(search: &str) -> ProcessQuery {
        ProcessQuery {
            view: ProcessView::List,
            search: search.into(),
            ..ProcessQuery::default()
        }
    }

    #[test]
    fn a_list_sorts_by_the_share_of_the_whole_machine() {
        let processes = [
            process(10, 1, "a", 5.0),
            process(20, 1, "b", 50.0),
            process(30, 1, "c", 20.0),
        ];
        let rows = list("").rows(&processes, 4);
        assert_eq!(names(&rows), [("b", 0), ("c", 0), ("a", 0)]);
        assert_eq!(rows[0].cpu, 12.5);
    }

    #[test]
    fn clicking_a_header_flips_or_starts_in_its_natural_order() {
        let mut query = ProcessQuery::default();
        query.clicked(ProcessColumn::Cpu);
        assert!(query.ascending);
        query.clicked(ProcessColumn::Name);
        assert_eq!((query.column, query.ascending), (ProcessColumn::Name, true));
        query.clicked(ProcessColumn::Memory);
        assert!(!query.ascending);
    }

    #[test]
    fn a_search_finds_names_and_pids_in_any_view() {
        let processes = [
            process(410, 1, "Firefox", 0.0),
            process(4100, 410, "Web Content", 0.0),
            process(7, 1, "code", 0.0),
        ];
        assert_eq!(names(&list("fire").rows(&processes, 1)), [("Firefox", 0)]);
        assert_eq!(list("41").rows(&processes, 1).len(), 2);
        let query = ProcessQuery {
            view: ProcessView::Apps,
            ..list("web")
        };
        assert_eq!(names(&query.rows(&processes, 1)), [("Web Content", 0)]);
    }

    #[test]
    fn an_application_adds_up_only_what_is_known() {
        let mut processes = [process(10, 1, "app", 0.0), process(11, 10, "app", 0.0)];
        processes[0].swap = Some(5);
        processes[1].swap = Some(7);
        processes[1].network = Some(Rate {
            received: 3.0,
            sent: 1.0,
        });
        let row = &ProcessQuery::default().rows(&processes, 1)[0];
        assert_eq!((row.swap, row.threads), (Some(12), None));
        assert_eq!(row.network.map(|rate| rate.total()), Some(4.0));
    }

    #[test]
    fn the_new_columns_sort_the_biggest_first() {
        let mut processes = [process(10, 1, "old", 0.0), process(20, 1, "new", 0.0)];
        processes[1].threads = Some(4);
        processes[1].network = Some(Rate::default());
        let first = |column| {
            let mut query = list("");
            query.clicked(column);
            query.rows(&processes, 1)[0].name.clone()
        };
        assert_eq!(first(ProcessColumn::Open), "old");
        assert_eq!(first(ProcessColumn::Threads), "new");
        assert_eq!(first(ProcessColumn::Network), "new");
    }

    #[test]
    fn only_the_wanted_processes_show_in_any_view() {
        let processes = [
            process(10, 1, "app", 0.0),
            process(11, 10, "helper", 0.0),
            process(20, 1, "other", 0.0),
        ];
        let mut query = ProcessQuery {
            only: Some(HashSet::from([11, 99])),
            ..ProcessQuery::default()
        };
        for view in ProcessView::ALL {
            query.view = view;
            assert_eq!(names(&query.rows(&processes, 1)), [("helper", 0)]);
        }
        query.only = Some(HashSet::new());
        assert!(query.rows(&processes, 1).is_empty());
    }

    #[test]
    fn the_system_can_be_hidden() {
        let mut processes = [process(10, 1, "mine", 0.0), process(20, 1, "root", 0.0)];
        processes[1].own = false;
        let query = ProcessQuery {
            hide_system: true,
            ..ProcessQuery::default()
        };
        assert_eq!(names(&query.rows(&processes, 1)), [("mine", 0)]);
    }

    #[test]
    fn an_application_adds_up_what_it_started_but_not_what_a_shell_did() {
        let processes = [
            process(10, 1, "terminal", 1.0),
            process(11, 10, "zsh", 1.0),
            process(12, 11, "cargo", 10.0),
            process(13, 12, "rustc", 90.0),
            process(20, 1, "chrome", 5.0),
            process(21, 20, "chrome", 5.0),
            // The same program opened again.
            process(30, 1, "chrome", 5.0),
        ];
        let mut query = ProcessQuery::default();
        let rows = query.rows(&processes, 1);
        assert_eq!(names(&rows), [("cargo", 0), ("chrome", 0), ("terminal", 0)]);
        assert_eq!(rows[0].cpu, 100.0);
        assert_eq!(rows[1].members, [20, 21, 30]);
        assert!(rows[1].children && !rows[1].open);

        query.toggle(12);
        let rows = query.rows(&processes, 1);
        assert_eq!(
            names(&rows)[..3],
            [("cargo", 0), ("rustc", 1), ("cargo", 1)]
        );
        assert_eq!(rows[2].cpu, 10.0);
    }

    #[test]
    fn the_oldest_process_speaks_for_its_application() {
        let mut processes = [process(50, 1, "app", 0.0), process(60, 1, "app", 0.0)];
        processes[1].started = 5;
        let rows = ProcessQuery::default().rows(&processes, 1);
        assert_eq!(rows[0].members, [60, 50]);
    }

    #[test]
    fn a_tree_hangs_each_process_from_its_parent_until_it_is_closed() {
        let processes = [
            process(10, 1, "root", 0.0),
            process(11, 10, "small", 1.0),
            process(12, 10, "big", 9.0),
            process(13, 12, "leaf", 0.0),
        ];
        let mut query = ProcessQuery {
            view: ProcessView::Tree,
            ..ProcessQuery::default()
        };
        let rows = query.rows(&processes, 1);
        assert_eq!(
            names(&rows),
            [("root", 0), ("big", 1), ("leaf", 2), ("small", 1)]
        );
        query.toggle(12);
        let rows = query.rows(&processes, 1);
        assert_eq!(names(&rows), [("root", 0), ("big", 1), ("small", 1)]);
        assert!(rows[1].children);
    }

    #[test]
    fn the_tree_holds_every_descendant() {
        let processes = [
            process(10, 1, "root", 0.0),
            process(11, 10, "child", 0.0),
            process(12, 11, "grandchild", 0.0),
            process(20, 1, "other", 0.0),
        ];
        assert_eq!(tree(&processes, 10), vec![10, 11, 12]);
        assert_eq!(tree(&processes, 20), vec![20]);
    }

    #[test]
    fn a_process_with_only_a_name_is_unread() {
        let hidden = ProcessInfo {
            memory: 0,
            ..process(10, 1, "lsass.exe", 0.0)
        };
        assert!(Row::new(&hidden, 1.0).unread());
        // A thread of the kernel of Linux has no memory, but it has an owner.
        let kernel = ProcessInfo {
            user: Some("root".to_string()),
            ..hidden
        };
        assert!(!Row::new(&kernel, 1.0).unread());
        assert!(!Row::new(&process(10, 1, "app", 0.0), 1.0).unread());
    }
}
