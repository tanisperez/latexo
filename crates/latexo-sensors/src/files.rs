//! Finds the processes that use a file or something inside a folder, in the open files `/proc`
//! lists on Linux. Windows only tells it through calls that need `unsafe`, so there it is left
//! out ([`KNOWS_FILE_USERS`]).

use std::path::Path;

/// Whether this platform tells which processes use a file.
pub const KNOWS_FILE_USERS: bool = cfg!(target_os = "linux");

/// What a process does with a file, the strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileUse {
    /// It has it open to write.
    Writes,
    /// It has it open to read.
    Reads,
    /// It is the program it runs.
    Runs,
    /// It works inside the folder.
    Inside,
}

/// One process that uses a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileUser {
    /// Its process id.
    pub pid: u32,
    /// Its name.
    pub name: String,
    /// What it does with it.
    pub does: FileUse,
}

/// The processes that use `path`, or something inside it when it is a folder, by name. Only the
/// ones Latexo may look into: the user's own, unless it runs as root. It reads the open files of
/// every process: never call it on the interface's thread.
pub fn users(path: &Path) -> Vec<FileUser> {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    users_in(Path::new("/proc"), &path)
}

fn users_in(proc: &Path, path: &Path) -> Vec<FileUser> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(proc).into_iter().flatten().flatten() {
        let process = entry.path();
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
            continue;
        };
        if let Some(does) = use_of(&process, path) {
            let name = std::fs::read_to_string(process.join("comm")).unwrap_or_default();
            found.push(FileUser {
                pid,
                name: name.trim().to_string(),
                does,
            });
        }
    }
    found.sort_by(|a, b| (&a.name, a.pid).cmp(&(&b.name, b.pid)));
    found
}

/// What the process of the folder `process` does with `path`, `None` when it does not use it.
fn use_of(process: &Path, path: &Path) -> Option<FileUse> {
    let uses = |link: &Path| std::fs::read_link(link).is_ok_and(|file| file.starts_with(path));
    let files = std::fs::read_dir(process.join("fd"));
    let open = files.into_iter().flatten().flatten();
    open.filter(|file| uses(&file.path()))
        .map(|file| {
            let info = process.join("fdinfo").join(file.file_name());
            match writes(&std::fs::read_to_string(info).unwrap_or_default()) {
                true => FileUse::Writes,
                false => FileUse::Reads,
            }
        })
        .min()
        .or_else(|| uses(&process.join("exe")).then_some(FileUse::Runs))
        .or_else(|| uses(&process.join("cwd")).then_some(FileUse::Inside))
}

/// Whether the `flags` of a `fdinfo` file, in octal, let it write.
fn writes(info: &str) -> bool {
    /// `O_WRONLY | O_RDWR`.
    const WRITE: u32 = 0b11;
    info.lines()
        .find_map(|line| u32::from_str_radix(line.strip_prefix("flags:")?.trim(), 8).ok())
        .is_some_and(|flags| flags & WRITE != 0)
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::fs::File;

    #[test]
    fn a_file_open_here_is_used_by_this_process() {
        let folder = std::env::temp_dir().join(format!("latexo-files-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (read, written) = (folder.join("read"), folder.join("written"));
        std::fs::write(&read, "a").unwrap();
        let reader = File::open(&read).unwrap();
        let writer = File::create(&written).unwrap();
        let mine = |path: &Path| {
            let found = users(path);
            let mine = found.into_iter().find(|u| u.pid == std::process::id());
            mine.map(|user| user.does)
        };
        assert_eq!(mine(&read), Some(FileUse::Reads));
        assert_eq!(mine(&written), Some(FileUse::Writes));
        assert_eq!(mine(&folder), Some(FileUse::Writes));
        assert_eq!(mine(&std::env::current_exe().unwrap()), Some(FileUse::Runs));
        drop((reader, writer));
        assert_eq!(mine(&folder), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
