//! Files copied to a host and back with macOS's own rsync, each at its own path
//! (specs/hosts.md §3).

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::process::{ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use super::ssh::LinkError;
use super::Host;

const RSYNC: &str = "/usr/bin/rsync";
/// A file of the list was gone, or could not be read.
const PARTIAL: [i32; 2] = [23, 24];
/// Folders, links, permissions and dates. Not the owner: git refuses a repository whose
/// files are not its account's.
const AS_IT_IS: &str = "-rlpt";
/// Only the files named on its input, folders whole.
const LISTED: [&str; 3] = [AS_IT_IS, "-0", "--files-from=-"];
const NEWER_ONLY: &str = "-u";
/// One line per file: its bytes, then its name.
const SIZES: &str = "--out-format=%l %n";
const TELLING: Duration = Duration::from_millis(100);

/// What came of a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    Whole,
    /// Some files were gone, or could not be read.
    InPart,
    GivenUp,
}

/// Hears the bytes sent so far; `false` gives the rest up.
type Telling<'a> = &'a dyn Fn(u64) -> bool;

/// What a copy towards this Mac changed here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Brought {
    pub files: Vec<PathBuf>,
    /// None was gone there, or could not be read.
    pub is_whole: bool,
}

/// Copies `files`, relative to `root` and folders whole, to the same place there.
pub fn send(host: &Host, root: &Path, files: &[PathBuf]) -> Result<(), LinkError> {
    send_twice(&[], (host, root), files, &|_| true).map(drop)
}

/// [`send`] but for what is newer there, `tell` hearing how far it is.
pub fn send_newer(
    (host, root): (&Host, &Path),
    files: &[PathBuf],
    tell: Telling,
) -> Result<Copied, LinkError> {
    send_twice(&[NEWER_ONLY], (host, root), files, tell)
}

/// Copies `files` the user gives, but for a repository's own: another session may work
/// in it there.
pub fn give(host: &Host, root: &Path, files: &[PathBuf]) -> Result<(), LinkError> {
    let options = [NEWER_ONLY, "--exclude=.git"];
    send_twice(&options, (host, root), files, &|_| true).map(drop)
}

/// One name gone since it was listed, and rsync copies none.
fn send_twice(
    options: &[&str],
    (host, root): (&Host, &Path),
    files: &[PathBuf],
    tell: Telling,
) -> Result<Copied, LinkError> {
    let once = || {
        let list = listed(files.iter().filter(|file| root.join(file).exists()));
        if list.is_empty() {
            return Ok(Copied::Whole);
        }
        let mut rsync = rsync(host);
        rsync.args(options).args(LISTED);
        rsync.args([content_of(root), content_there(host, root)]);
        run(rsync, list, tell).map(|(copied, _)| copied)
    };
    match once()? {
        Copied::InPart => once(),
        copied => Ok(copied),
    }
}

/// Copies `files` of the folder `here` to the folder `there`.
pub fn send_to(
    host: &Host,
    (here, there): (&Path, &Path),
    files: &BTreeSet<PathBuf>,
) -> Result<(), LinkError> {
    if files.is_empty() {
        return Ok(());
    }
    let mut rsync = rsync(host);
    rsync.args(LISTED);
    rsync.args([content_of(here), content_there(host, there)]);
    run(rsync, listed(files.iter()), &|_| true).map(drop)
}

/// The other way, `files` just listed there, but for what is newer here. The host names
/// them: none leads out of `root`, nor into its repository.
pub fn bring_newer(host: &Host, root: &Path, files: &[PathBuf]) -> Result<Brought, LinkError> {
    let files: Vec<_> = files.iter().filter(|file| is_inside(file)).collect();
    if files.is_empty() {
        return Ok(Brought {
            is_whole: true,
            ..Brought::default()
        });
    }
    let mut rsync = rsync(host);
    rsync.arg(NEWER_ONLY).args(LISTED);
    rsync.args([content_there(host, root), content_of(root)]);
    let (copied, files) = run(rsync, listed(files.into_iter()), &|_| true)?;
    Ok(Brought {
        files,
        is_whole: copied == Copied::Whole,
    })
}

/// Makes `paths`, relative to `root` and folders whole, there what they are here: what
/// a folder lost here goes there too, and nothing beside them is touched, nor `apart`,
/// nor who may open `root`.
pub fn mirror(
    (host, root): (&Host, &Path),
    paths: &BTreeSet<PathBuf>,
    apart: &[PathBuf],
) -> Result<(), LinkError> {
    let entries = paths.iter().filter_map(|path| path.iter().next());
    let entries: BTreeSet<_> = entries.map(|entry| root.join(entry)).collect();
    let mut rsync = rsync(host);
    rsync.args([AS_IT_IS, "--delete", "--exclude=.DS_Store"]);
    rsync.args(apart.iter().map(|path| excluded(path)));
    rsync.args(only(paths)).args(entries);
    rsync.arg(content_there(host, root));
    run(rsync, Vec::new(), &|_| true).map(drop)
}

/// The first rule a name matches decides: `paths` and the folders on the way to them,
/// then nothing else of those folders.
fn only(paths: &BTreeSet<PathBuf>) -> Vec<String> {
    let mut on_the_way = BTreeSet::new();
    for path in paths {
        let folders = path.ancestors().skip(1);
        let folders = folders.filter(|folder| !folder.as_os_str().is_empty());
        on_the_way.extend(folders.map(Path::to_owned));
    }
    let wanted = on_the_way.iter().chain(paths);
    let includes = wanted.map(|path| format!("--include=/{}", literal(path)));
    let folders = on_the_way.iter().rev();
    let excludes = folders.map(|folder| format!("--exclude=/{}/*", literal(folder)));
    includes.chain(excludes).collect()
}

fn is_inside(file: &Path) -> bool {
    let is_plain = |part| matches!(part, Component::Normal(_));
    file.components().all(is_plain) && !file.starts_with(".git")
}

fn excluded(path: &Path) -> String {
    format!("--exclude=/{}", literal(path))
}

fn literal(path: &Path) -> String {
    let mut pattern = String::new();
    for character in path.to_string_lossy().chars() {
        if matches!(character, '*' | '?' | '[' | '\\') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern
}

fn listed<'a>(files: impl Iterator<Item = &'a PathBuf>) -> Vec<u8> {
    let mut list = Vec::new();
    for file in files {
        list.extend(file.as_os_str().as_bytes());
        list.push(0);
    }
    list
}

fn rsync(host: &Host) -> Command {
    let mut rsync = Command::new(RSYNC);
    rsync.args(["-e", &host.ssh.transport(), SIZES]);
    rsync
}

/// The files copied besides: those that were not the same on the other side.
fn run(
    mut rsync: Command,
    list: Vec<u8>,
    tell: Telling,
) -> Result<(Copied, Vec<PathBuf>), LinkError> {
    let mut child = rsync
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let (Some(mut names), Some(output), Some(mut errors)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe).into());
    };
    std::thread::spawn(move || names.write_all(&list));
    let said = std::thread::spawn(move || {
        let mut said = String::new();
        let _ = errors.read_to_string(&mut said);
        said
    });
    let Some(files) = hear_all(&files_in(output), tell) else {
        let _ = child.kill();
        let _ = child.wait();
        return Ok((Copied::GivenUp, Vec::new()));
    };
    match child.wait()?.code() {
        Some(0) => Ok((Copied::Whole, files)),
        Some(code) if PARTIAL.contains(&code) => Ok((Copied::InPart, files)),
        _ => Err(LinkError::told(&said.join().unwrap_or_default())),
    }
}

/// Each file as it is copied, and its bytes.
fn files_in(output: ChildStdout) -> Receiver<(u64, PathBuf)> {
    let (files, heard) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            let (size, name) = line.split_once(' ').unwrap_or((&line, ""));
            let is_folder = name.is_empty() || name.ends_with('/');
            if !is_folder
                && files
                    .send((size.parse().unwrap_or(0), name.into()))
                    .is_err()
            {
                break;
            }
        }
    });
    heard
}

/// `None` when the copy is given up before its end.
fn hear_all(copied: &Receiver<(u64, PathBuf)>, tell: Telling) -> Option<Vec<PathBuf>> {
    let (mut sent, mut files) = (0, Vec::new());
    loop {
        match copied.recv_timeout(TELLING) {
            Ok(file) => {
                for (bytes, path) in std::iter::once(file).chain(copied.try_iter()) {
                    sent += bytes;
                    files.push(path);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Some(files),
        }
        if !tell(sent) {
            return None;
        }
    }
}

/// rsync copies what a folder holds when its path ends with a slash.
fn content_of(folder: impl AsRef<Path>) -> String {
    let folder = folder.as_ref().to_string_lossy();
    format!("{}/", folder.trim_end_matches('/'))
}

/// The same there, where a shell reads the path before rsync does.
fn content_there(host: &Host, folder: &Path) -> String {
    let mut path = String::new();
    for character in content_of(folder).chars() {
        let is_plain = character.is_alphanumeric() || "/._-".contains(character);
        if !is_plain {
            path.push('\\');
        }
        path.push(character);
    }
    host.ssh.at(Path::new(&path))
}
