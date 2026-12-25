//! Finds the processes that use a file or something inside a folder, and the files a process
//! uses, in what `/proc` lists on Linux. Windows only tells it through calls that need `unsafe`, so there it is left
//! out ([`KNOWS_FILE_USERS`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Whether this platform tells which files each process uses.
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
    /// It is a library of the program. Only [`used_by`] looks for them.
    Library,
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

/// One file a process uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedFile {
    /// Where it is, or was.
    pub path: PathBuf,
    /// What the process does with it.
    pub does: FileUse,
    /// Its size in bytes, `None` for a folder or a device.
    pub size: Option<u64>,
    /// Whether it is not in its folder any more, though it still takes up space.
    pub deleted: bool,
}

/// The files the processes in `pids` use: the ones they have open, their program and its
/// libraries. The ones being written go first, then by path. `None` when Latexo may not look into
/// any of them. Never call it on the interface's thread.
pub fn used_by(pids: &[u32]) -> Option<Vec<UsedFile>> {
    let mut found: HashMap<PathBuf, UsedFile> = HashMap::new();
    let mut readable = false;
    for pid in pids {
        readable |= read_files(&Path::new("/proc").join(pid.to_string()), &mut found);
    }
    let mut files: Vec<UsedFile> = found.into_values().collect();
    files.sort_by(|a, b| (a.does, &a.path).cmp(&(b.does, &b.path)));
    readable.then_some(files)
}

/// Adds the files of the process of the folder `process`, `false` when it is private.
fn read_files(process: &Path, found: &mut HashMap<PathBuf, UsedFile>) -> bool {
    let Ok(open) = std::fs::read_dir(process.join("fd")) else {
        return false;
    };
    let mut refused = false;
    for file in open.flatten() {
        let target = match std::fs::read_link(file.path()) {
            Ok(target) => target,
            Err(error) => {
                refused |= error.kind() == std::io::ErrorKind::PermissionDenied;
                continue;
            }
        };
        // Sockets, pipes and the like have no path.
        if let Some((path, deleted)) = on_disk(&target.to_string_lossy()) {
            // Through the open file, it is there even if it was deleted.
            let data = std::fs::metadata(file.path()).ok();
            add(found, path, deleted, open_use(process, &file), || {
                data.filter(std::fs::Metadata::is_file).map(|d| d.len())
            });
        }
    }
    // Some processes of the user, as the one of systemd, list their files but keep where they are.
    if refused {
        return false;
    }
    let program = std::fs::read_link(process.join("exe")).ok();
    let maps = std::fs::read_to_string(process.join("maps")).unwrap_or_default();
    // A file is mapped in several parts, and only some of them hold code.
    let mut mapped: HashMap<&str, bool> = HashMap::new();
    for line in maps.lines() {
        if let Some((code, path)) = mapping(line) {
            *mapped.entry(path).or_default() |= code;
        }
    }
    for (target, code) in mapped {
        let does = match code {
            _ if program.as_deref() == Some(Path::new(target)) => FileUse::Runs,
            true => FileUse::Library,
            false => FileUse::Reads,
        };
        if let Some((path, deleted)) = on_disk(target) {
            add(found, path, deleted, does, || {
                let data = std::fs::metadata(path).ok().filter(|_| !deleted)?;
                data.is_file().then_some(data.len())
            });
        }
    }
    true
}

/// Adds a file, or what is done with it when it is already there and this is stronger.
fn add(
    found: &mut HashMap<PathBuf, UsedFile>,
    path: &str,
    deleted: bool,
    does: FileUse,
    size: impl FnOnce() -> Option<u64>,
) {
    match found.get_mut(Path::new(path)) {
        Some(file) => file.does = file.does.min(does),
        None => {
            let path = PathBuf::from(path);
            let file = UsedFile {
                path: path.clone(),
                does,
                size: size(),
                deleted,
            };
            found.insert(path, file);
        }
    }
}

/// Whether a line of `maps` holds code, and its file.
fn mapping(line: &str) -> Option<(bool, &str)> {
    // Five fields with single spaces, then the path, that may have spaces, padded.
    let mut fields = line.splitn(6, ' ');
    let code = fields.nth(1)?.contains('x');
    let path = fields.nth(3)?.trim_start();
    path.starts_with('/').then_some((code, path))
}

/// The path of a link of `/proc` and whether the file was deleted. `None` for what is not a file
/// someone would look for: shared memory and the devices every program opens.
fn on_disk(target: &str) -> Option<(&str, bool)> {
    const NOISE: [&str; 8] = [
        "/dev/null",
        "/dev/zero",
        "/dev/random",
        "/dev/urandom",
        "/dev/shm/",
        "/memfd:",
        "/dmabuf:",
        "/SYSV",
    ];
    if !target.starts_with('/') || NOISE.iter().any(|noise| target.starts_with(noise)) {
        return None;
    }
    Some(match target.strip_suffix(" (deleted)") {
        Some(path) => (path, true),
        None => (target, false),
    })
}

/// What an open file of a process is for.
fn open_use(process: &Path, file: &std::fs::DirEntry) -> FileUse {
    let info = process.join("fdinfo").join(file.file_name());
    match writes(&std::fs::read_to_string(info).unwrap_or_default()) {
        true => FileUse::Writes,
        false => FileUse::Reads,
    }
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
        .map(|file| open_use(process, &file))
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

    #[test]
    fn the_files_of_this_process_are_listed() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().canonicalize().unwrap();
        let (read, gone) = (folder.join("a file"), folder.join("gone"));
        std::fs::write(&read, "abc").unwrap();
        let reader = File::open(&read).unwrap();
        let writer = File::create(&gone).unwrap();
        std::fs::remove_file(&gone).unwrap();
        let files = used_by(&[std::process::id()]).unwrap();
        let find = |path: &Path| files.iter().find(|file| file.path == path).unwrap();
        assert_eq!(
            *find(&read),
            UsedFile {
                path: read.clone(),
                does: FileUse::Reads,
                size: Some(3),
                deleted: false,
            }
        );
        assert_eq!(find(&gone).does, FileUse::Writes);
        assert!(find(&gone).deleted);
        assert_eq!(find(&std::env::current_exe().unwrap()).does, FileUse::Runs);
        assert!(files.iter().any(|file| file.does == FileUse::Library));
        drop((reader, writer));
        // The first process belongs to root.
        assert!(used_by(&[1]).is_none() || std::fs::read_dir("/proc/1/fd").is_ok());
    }

    #[test]
    fn a_mapping_names_its_file() {
        let line = "7f1c-7f1d r-xp 00000000 00:1b 4242                       /usr/lib/a b.so";
        assert_eq!(mapping(line), Some((true, "/usr/lib/a b.so")));
        assert_eq!(mapping("7f1c-7f1d rw-p 00000000 00:00 0 "), None);
        assert_eq!(mapping("7f1c-7f1d rw-p 00000000 00:00 0    [heap]"), None);
        assert_eq!(on_disk("/tmp/x (deleted)"), Some(("/tmp/x", true)));
        assert_eq!(on_disk("/memfd:pulse (deleted)"), None);
        assert_eq!(on_disk("socket:[12]"), None);
    }
}
