//! The icon of each process, looked up once: its own, the one of its application, or a sign that
//! says it works in a terminal or belongs to the system.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::{RenderImage, SvgRenderer, Task};
use latexo_core::process::{ProcessInfo, app_of, in_a_shell, is_shell};
use telaio_app::program_icons::{Program, ProgramIcons};

/// What goes before the name of a process.
#[derive(Debug, Clone)]
pub enum ProcessIcon {
    /// The icon of its application.
    Picture(Arc<RenderImage>),
    /// It works in a terminal.
    Terminal,
    /// It works by itself.
    Service,
}

/// A process whose icon is not known yet.
pub struct Unknown {
    pid: u32,
    started: u64,
    name: String,
    /// Where its icon is looked for, in order.
    programs: Vec<Program>,
    /// What it gets when nobody has one.
    otherwise: ProcessIcon,
}

/// The icon that was found for a process.
pub struct Found {
    pid: u32,
    started: u64,
    name: String,
    icon: ProcessIcon,
}

/// The icons of the processes that are open.
#[derive(Default)]
pub struct Icons {
    /// Reads the files. `None` until the first processes are known.
    pub source: Option<Arc<ProgramIcons>>,
    /// The search in progress, one at a time.
    pub looking: Option<Task<()>>,
    /// The icons by PID, with when the process started: a PID is used again.
    by_pid: HashMap<u32, (u64, ProcessIcon)>,
    /// The same by name, for the programs that already ended.
    by_name: HashMap<String, ProcessIcon>,
}

impl Icons {
    /// The icon of a process, `None` while it is looked up.
    pub fn of(&self, pid: u32) -> Option<&ProcessIcon> {
        self.by_pid.get(&pid).map(|(_, icon)| icon)
    }

    /// The icon of a program, by its name.
    pub fn named(&self, name: &str) -> Option<&ProcessIcon> {
        self.by_name.get(name)
    }

    /// Forgets everything when the icons have to be of another size.
    pub fn resize(&mut self, pixels: u32) {
        if self
            .source
            .as_ref()
            .is_some_and(|source| source.pixels() != pixels)
        {
            *self = Self::default();
        }
    }

    /// The processes that are new, after forgetting the ones that ended.
    pub fn unknown(&mut self, processes: &[ProcessInfo]) -> Vec<Unknown> {
        let open: HashSet<(u32, u64)> = processes.iter().map(|p| (p.pid, p.started)).collect();
        self.by_pid
            .retain(|pid, (started, _)| open.contains(&(*pid, *started)));
        if self.by_pid.len() == open.len() {
            return Vec::new();
        }
        let by_pid: HashMap<u32, &ProcessInfo> = processes.iter().map(|p| (p.pid, p)).collect();
        processes
            .iter()
            .filter(|process| !self.by_pid.contains_key(&process.pid))
            .map(|process| Unknown::new(process, &by_pid))
            .collect()
    }

    /// Keeps what a search found.
    pub fn keep(&mut self, found: Vec<Found>) {
        for found in found {
            // Two programs may share a name: the one with a picture says more.
            let known = self.by_name.get(&found.name);
            if !matches!(known, Some(ProcessIcon::Picture(_))) {
                self.by_name.insert(found.name, found.icon.clone());
            }
            self.by_pid.insert(found.pid, (found.started, found.icon));
        }
    }
}

impl Unknown {
    fn new(process: &ProcessInfo, by_pid: &HashMap<u32, &ProcessInfo>) -> Self {
        let app = app_of(process, by_pid);
        let mut programs = vec![program(process)];
        // A shell inside a terminal is not the terminal.
        if app.pid != process.pid && !is_shell(process) {
            programs.push(program(app));
        }
        Self {
            pid: process.pid,
            started: process.started,
            name: process.name.clone(),
            programs,
            otherwise: match in_a_shell(process, by_pid) {
                true => ProcessIcon::Terminal,
                false => ProcessIcon::Service,
            },
        }
    }
}

fn program(process: &ProcessInfo) -> Program {
    Program {
        name: process.name.clone(),
        path: process.path.clone(),
        command: process.command.clone(),
    }
}

/// Looks up the icons, reading the installed applications the first time. It reads files: never on
/// the thread of the window.
pub fn look_up(
    source: Option<Arc<ProgramIcons>>,
    renderer: SvgRenderer,
    pixels: u32,
    unknown: Vec<Unknown>,
) -> (Arc<ProgramIcons>, Vec<Found>) {
    let source = source.unwrap_or_else(|| Arc::new(ProgramIcons::load(renderer, pixels)));
    let found = unknown
        .into_iter()
        .map(|process| Found {
            icon: process
                .programs
                .iter()
                .find_map(|program| source.find(program))
                .map_or(process.otherwise, ProcessIcon::Picture),
            pid: process.pid,
            started: process.started,
            name: process.name,
        })
        .collect();
    (source, found)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::{Found, Icons, ProcessIcon, ProcessInfo, Unknown};

    fn process(pid: u32, parent: u32, name: &str) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent: Some(parent),
            name: name.into(),
            started: 100,
            ..ProcessInfo::default()
        }
    }

    fn summary(unknown: &Unknown) -> (Vec<&str>, bool) {
        (
            unknown.programs.iter().map(|p| p.name.as_str()).collect(),
            matches!(unknown.otherwise, ProcessIcon::Terminal),
        )
    }

    #[test]
    fn a_process_takes_the_icon_of_its_application_and_a_shell_does_not() {
        let processes = [
            process(10, 1, "brave"),
            process(11, 10, "crash_handler"),
            process(20, 1, "tterm"),
            process(21, 20, "zsh"),
            process(22, 21, "cargo"),
            process(23, 22, "rustc"),
            process(30, 1, "pipewire"),
        ];
        let unknown = Icons::default().unknown(&processes);
        assert_eq!(
            unknown.iter().map(summary).collect::<Vec<_>>(),
            [
                (vec!["brave"], false),
                (vec!["crash_handler", "brave"], false),
                (vec!["tterm"], false),
                (vec!["zsh"], true),
                (vec!["cargo"], true),
                (vec!["rustc", "cargo"], true),
                (vec!["pipewire"], false),
            ]
        );
    }

    #[test]
    fn a_process_is_looked_up_once() {
        let mut icons = Icons::default();
        let mut processes = vec![process(10, 1, "a"), process(11, 1, "b")];
        let found = |pid, name: &str| Found {
            pid,
            started: 100,
            name: name.into(),
            icon: ProcessIcon::Service,
        };
        assert_eq!(icons.unknown(&processes).len(), 2);
        icons.keep(vec![found(10, "a"), found(11, "b")]);
        assert_eq!(icons.unknown(&processes).len(), 0);
        // The PID of one that ended is used again.
        processes[1] = ProcessInfo {
            started: 200,
            ..process(11, 1, "c")
        };
        let unknown = icons.unknown(&processes);
        assert_eq!(unknown.iter().map(|u| u.pid).collect::<Vec<_>>(), [11]);
        assert!(icons.of(11).is_none());
        assert!(icons.named("b").is_some());
    }
}
