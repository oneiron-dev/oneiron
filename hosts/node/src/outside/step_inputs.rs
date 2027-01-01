//! What the inputs of a build cache step hold now (row a-residents-long-command-runs-as-a-kept-job-its-end-wakes-it): each a
//! file or a folder of a run's worktree, written down whole and hashed. An unchanged input gives the digest it gave
//! before; one changed byte, name or right to run gives another.
//!
//! What is written down of a folder is every entry beneath it, by name in order, but git's own (`.git`): those change
//! while nothing of the tree does. A link inside it is written down as where it leads and never followed, so what lies
//! behind it is not looked at; an input that is itself a link, or is reached through one, is refused.

use ring::digest::{Context, SHA256};
use rustix::fs::{CWD, Dir, FileType, Mode, OFlags, fstat, openat, readlinkat};
use rustix::io::Errno;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::path::{Component, Path, PathBuf};

/// The vault waits while a step's inputs are read, so there is an end to them: the bytes and the entries of all of them
/// together, and how deep a folder goes.
const MOST_BYTES: u64 = 256 << 20;
const MOST_ENTRIES: u32 = 50_000;
const DEEPEST: usize = 64;

const FOLDER: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

/// The SHA-256 and the length of what is written down of each input, a path in `worktree`; or why one is not read.
/// Nothing in or around a folder of `hidden` is read.
pub(super) fn digests(
    worktree: &Path,
    inputs: &[String],
    hidden: &[PathBuf],
) -> Result<Vec<([u8; 32], u64)>, String> {
    let mut left = (MOST_BYTES, MOST_ENTRIES);
    let mut read = |input: &String| -> io::Result<([u8; 32], u64)> {
        let root = std::fs::canonicalize(worktree)?;
        let mut parts = parts_of(input).ok_or_else(|| other("it is no path in the worktree"))?;
        let at = root.join(input).components().collect::<PathBuf>();
        if hidden
            .iter()
            .any(|h| at.starts_with(h) || h.starts_with(&at))
        {
            return Err(other("no run reads there"));
        }
        let name = parts.pop().unwrap_or_else(|| c".".to_owned());
        let mut folder = openat(CWD, &root, FOLDER, Mode::empty())?;
        for part in parts {
            folder = openat(&folder, &part, FOLDER, Mode::empty())?;
        }
        let mut written = Written {
            to: Context::new(&SHA256),
            len: 0,
            left,
        };
        written.entry(&folder, &name, b"", 0)?;
        left = written.left;
        let hash = written.to.finish();
        Ok((hash.as_ref().try_into().expect("32 bytes"), written.len))
    };
    inputs
        .iter()
        .map(|input| {
            read(input).map_err(|e| format!("the input {input:?} of the step is not read: {e}"))
        })
        .collect()
}

/// The names a path in the worktree goes through; none for one that leaves it.
fn parts_of(input: &str) -> Option<Vec<CString>> {
    let mut parts = Vec::new();
    for part in Path::new(input).components() {
        match part {
            Component::Normal(name) => parts.push(CString::new(name.as_encoded_bytes()).ok()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!input.is_empty()).then_some(parts)
}

fn other(why: &str) -> io::Error {
    io::Error::other(why.to_owned())
}

struct Written {
    to: Context,
    len: u64,
    /// The bytes and the entries that may still be read.
    left: (u64, u32),
}

impl Written {
    /// One entry: its kind, its path in the input and what it holds, each after its length.
    fn write(&mut self, kind: u8, path: &[u8], holds: &[u8]) {
        for part in [&[kind], path, holds] {
            let len = part.len() as u64;
            self.to.update(&len.to_le_bytes());
            self.to.update(part);
            self.len += 8 + len;
        }
    }

    fn entry(&mut self, dir: &OwnedFd, name: &CStr, path: &[u8], deep: usize) -> io::Result<()> {
        let most = || other("the inputs of a step are too many for the door to wait for");
        self.left.1 = self.left.1.checked_sub(1).ok_or_else(most)?;
        let how = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let open = match openat(dir, name, how, Mode::empty()) {
            Err(Errno::LOOP) if deep > 0 => {
                let to = readlinkat(dir, name, Vec::new())?;
                self.write(b'l', path, to.as_bytes());
                return Ok(());
            }
            open => open?,
        };
        let stat = fstat(&open)?;
        match FileType::from_raw_mode(stat.st_mode as _) {
            FileType::RegularFile => {
                let (mut file, mut of) = (File::from(open), Context::new(&SHA256));
                let mut piece = vec![0; 1 << 16];
                loop {
                    let n = file.read(&mut piece)?;
                    if n == 0 {
                        break;
                    }
                    self.left.0 = self.left.0.checked_sub(n as u64).ok_or_else(most)?;
                    of.update(&piece[..n]);
                }
                let kind = if stat.st_mode & 0o111 == 0 {
                    b'f'
                } else {
                    b'x'
                };
                self.write(kind, path, of.finish().as_ref());
            }
            FileType::Directory if deep < DEEPEST => {
                self.write(b'd', path, b"");
                let mut names = Vec::new();
                for entry in Dir::read_from(&open)? {
                    let entry = entry?;
                    let name = entry.file_name();
                    if name != c"." && name != c".." && name != c".git" {
                        names.push(name.to_owned());
                    }
                    if names.len() > self.left.1 as usize {
                        return Err(most());
                    }
                }
                names.sort();
                for name in names {
                    let below = [path, b"/", name.to_bytes()].concat();
                    self.entry(&open, &name, &below, deep + 1)?;
                }
            }
            FileType::Directory => return Err(other("its folders go too deep")),
            // A socket, a pipe or a device: what comes out of it is no part of the tree.
            _ => self.write(b'o', path, b""),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::digests;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Path;

    fn src(tree: &Path) -> [u8; 32] {
        digests(tree, &["src".into()], &[]).expect("it is read")[0].0
    }

    /// Bytes, a name, the right to run and where a link leads are what an input holds; git's own files and what lies
    /// beside the input are none of it.
    #[test]
    fn an_input_changes_its_digest_and_nothing_else_does() {
        let home = tempfile::tempdir().unwrap();
        let tree = home.path();
        let [word, words, link] = ["word", "words", "link"].map(|name| tree.join("src").join(name));
        fs::create_dir_all(tree.join("src/.git")).unwrap();
        fs::write(&word, "walnut").unwrap();
        symlink("word", &link).unwrap();
        let mut seen = vec![src(tree)];
        fs::write(tree.join("src/.git/index"), "git's own").unwrap();
        fs::write(tree.join("beside"), "no input").unwrap();
        assert_eq!(src(tree), seen[0]);
        let changes: [&dyn Fn() -> std::io::Result<()>; 4] = [
            &|| fs::write(&word, "walnuT"),
            &|| fs::rename(&word, &words),
            &|| fs::set_permissions(&words, Permissions::from_mode(0o755)),
            &|| fs::remove_file(&link).and_then(|()| symlink("words", &link)),
        ];
        for change in changes {
            change().unwrap();
            let after = src(tree);
            assert!(!seen.contains(&after), "change {}", seen.len());
            seen.push(after);
        }
    }

    #[test]
    fn an_input_outside_the_worktree_behind_a_link_or_hidden_from_runs_is_not_read() {
        let home = tempfile::tempdir().unwrap();
        let (tree, beyond) = (home.path().join("tree"), home.path().join("beyond"));
        for folder in [tree.join("src"), tree.join("kept/keys"), beyond.clone()] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(beyond.join("word"), "hazel").unwrap();
        symlink(&beyond, tree.join("way")).unwrap();
        let hidden = [fs::canonicalize(tree.join("kept/keys")).unwrap()];
        let read = |input: &str| digests(&tree, &[input.into()], &hidden);
        assert!(read("src").is_ok() && read("./src/").is_ok());
        let whole = beyond.display().to_string();
        for input in [
            "../beyond",
            &whole,
            "way",
            "way/word",
            "kept",
            "kept/keys",
            ".",
            "gone",
            "",
        ] {
            assert!(read(input).is_err(), "{input:?} was read");
        }
    }
}

use crate::outside::job_journal::volume::{DirtyDelta, LayStats, WorkspaceInputs};
use core_store::{BlobHash, MaterializationLeaseV1, MaterializedFile};
use pack_sandbox_runner::proposal_receiver::{LayMode, PlacementFailure, WorkspaceCapabilities};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, FileTimes, OpenOptions, Permissions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::time::{Duration, UNIX_EPOCH};

type Ledger = BTreeMap<String, MaterializedFile>;

/// Inputs are file names below the mount, never host paths. Also reject a file
/// being named as an ancestor of another file, before anything hits the disk.
fn checked(path: &str) -> io::Result<()> {
    let full = format!("/mnt/workspace/{path}");
    pack_sandbox_runner::guest_path::parse_guest_path(&full).map_err(other)?;
    if path.split('/').count() > DEEPEST {
        return Err(other("workspace path too deep"));
    }
    Ok(())
}

fn directory(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Ok(m) if m.is_dir() => Ok(()),
        Ok(_) => Err(other("workspace directory replaced")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(path)?;
            File::open(path.parent().unwrap())?.sync_all()
        }
        Err(e) => Err(e),
    }
}

pub(super) fn layout(slot: &Path) -> io::Result<()> {
    directory(slot)?;
    for name in [
        "seed",
        "run",
        "run/src",
        "run/scratch",
        "run/home",
        "run/config",
        "run/cache",
        "run/target",
    ] {
        directory(&slot.join(name))?;
    }
    Ok(())
}

fn stamp(m: &fs::Metadata) -> io::Result<u64> {
    let time = m
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?;
    u64::try_from(time.as_nanos()).map_err(io::Error::other)
}

/// Called only with the slot exclusively held and its guest stopped. No links,
/// aliases, devices or unlisted files may hide in an inventory, including .git.
#[derive(Default)]
pub(super) struct Inventory {
    files: BTreeMap<String, (BlobHash, u64)>,
    directories: BTreeSet<String>,
}

impl Inventory {
    fn walk(&mut self, root: &Path, at: &str) -> io::Result<()> {
        let here = if at.is_empty() {
            root.to_path_buf()
        } else {
            root.join(at)
        };
        if !here.symlink_metadata()?.is_dir() {
            return Err(other("workspace root replaced"));
        }
        for entry in fs::read_dir(here)? {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| other("non-text workspace path"))?;
            let path = if at.is_empty() {
                name
            } else {
                format!("{at}/{name}")
            };
            checked(&path)?;
            let m = entry.path().symlink_metadata()?;
            if m.is_dir() {
                self.directories.insert(path.clone());
                self.walk(root, &path)?;
            } else if m.is_file() && m.nlink() == 1 {
                let bytes = fs::read(entry.path())?;
                self.files.insert(path, (BlobHash::of(&bytes), stamp(&m)?));
            } else {
                return Err(other("non-private workspace file"));
            }
        }
        Ok(())
    }

    pub(super) fn scan(slot: &Path) -> io::Result<Self> {
        let mut seen = Self::default();
        if !slot.join("run").symlink_metadata()?.is_dir() {
            return Err(other("workspace run replaced"));
        }
        seen.walk(&slot.join("run/src"), "")?;
        Ok(seen)
    }

    pub(super) fn matches(&self, ledger: &Ledger) -> bool {
        self.files.len() == ledger.len()
            && ledger
                .iter()
                .all(|(name, f)| self.files.get(name) == Some(&(f.hash, f.mtime_ns)))
    }

    pub(super) fn dirty(&self, lease: &MaterializationLeaseV1) -> io::Result<DirtyDelta> {
        let mut delta = DirtyDelta::new();
        let src = lease.root().join("run/src");
        for (path, (hash, _)) in &self.files {
            if lease.ledger.get(path).is_none_or(|f| f.hash != *hash) {
                let bytes = fs::read(src.join(path))?;
                if BlobHash::of(&bytes) != *hash {
                    return Err(other("workspace changed during checkpoint"));
                }
                delta.insert(path.clone(), Some(bytes));
            }
        }
        for name in lease.ledger.keys().filter(|n| !self.files.contains_key(*n)) {
            delta.insert(name.clone(), None);
        }
        Ok(delta)
    }

    pub(super) fn target(&self, inputs: &WorkspaceInputs<'_>, floor: u64) -> io::Result<Ledger> {
        let mut ledger = Ledger::new();
        for (name, (source, bytes)) in inputs {
            checked(name)?;
            if Path::new(name)
                .ancestors()
                .skip(1)
                .any(|a| ledger.contains_key(a.to_str().unwrap()))
            {
                return Err(other("file is also a directory"));
            }
            let hash = BlobHash::of(bytes);
            let mtime_ns = match self.files.get(name) {
                Some((old, t)) if *old == hash => *t,
                Some((_, t)) => floor.max(t.saturating_add(1)),
                None => floor,
            };
            ledger.insert(
                name.clone(),
                MaterializedFile {
                    source: source.clone(),
                    hash,
                    mtime_ns,
                },
            );
        }
        Ok(ledger)
    }
}

/// Content addressed objects are private to this slot and outside the guest mount.
/// Publish them by rename. Even a failed write never exposes a partial object.
pub(super) fn seed(lease: &MaterializationLeaseV1, inputs: &WorkspaceInputs<'_>) -> io::Result<()> {
    let seed = lease.root().join("seed");
    let tmp = seed.join("incoming");
    for (name, file) in &lease.ledger {
        let object = seed.join(file.hash.to_hex());
        if object.try_exists()? && BlobHash::of(&fs::read(&object)?) == file.hash {
            continue;
        }
        if tmp.try_exists()? {
            fs::remove_file(&tmp)?;
        }
        let mut f = File::create_new(&tmp)?;
        f.write_all(inputs[name].1)?;
        f.set_permissions(Permissions::from_mode(0o400))?;
        f.sync_all()?;
        fs::rename(&tmp, object)?;
    }
    File::open(seed)?.sync_all()
}

#[cfg(target_os = "linux")]
fn clone_file(to: &File, from: &File) -> io::Result<()> {
    Ok(rustix::fs::ioctl_ficlone(to, from)?)
}

#[cfg(not(target_os = "linux"))]
fn clone_file(_: &File, _: &File) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub(super) fn probe_reflink(slot: &Path) -> io::Result<bool> {
    let src = slot.join("probe.source");
    let dst = slot.join("probe.clone");
    fs::write(&src, b"workspace clone probe")?;
    let cloned = clone_file(&File::create(&dst)?, &File::open(&src)?);
    fs::remove_file(src)?;
    fs::remove_file(dst)?;
    match cloned {
        Err(e) if e.kind() == io::ErrorKind::StorageFull => Err(e),
        result => Ok(result.is_ok()),
    }
}

fn copy_file(
    seed: &Path,
    to: &Path,
    file: &MaterializedFile,
    cap: &mut WorkspaceCapabilities,
    stats: &mut LayStats,
) -> io::Result<()> {
    let mut from = File::open(seed.join(file.hash.to_hex()))?;
    let mut out = OpenOptions::new().create_new(true).write(true).open(to)?;
    let cloned = if cap.lay_mode == LayMode::ReflinkElseDelta {
        match clone_file(&out, &from) {
            Ok(()) => true,
            Err(e) if e.kind() == io::ErrorKind::StorageFull => return Err(e),
            Err(_) => {
                cap.fallback = Some(PlacementFailure::ReflinkUnavailable);
                cap.lay_mode = LayMode::StreamCopy;
                out.set_len(0)?;
                false
            }
        }
    } else {
        false
    };
    if cloned {
        stats.files_cloned += 1;
    } else {
        stats.bytes_copied += io::copy(&mut from, &mut out)?;
    }
    let mtime = UNIX_EPOCH + Duration::from_nanos(file.mtime_ns);
    out.set_times(FileTimes::new().set_modified(mtime))?;
    out.sync_all()?;
    if BlobHash::of(&fs::read(to)?) != file.hash || stamp(&out.metadata()?)? != file.mtime_ns {
        return Err(other("materialization hash or timestamp mismatch"));
    }
    stats.files_written += 1;
    Ok(())
}

/// Replay uses the durable ledger, not a comparison of lengths or the old generation.
/// Overlay is an eager file overlay: stage the sparse upper layer first, then merge
/// its entries and whiteouts. Stream mode needs room for just one replacement.
pub(super) fn apply(
    lease: &MaterializationLeaseV1,
    seen: &Inventory,
    cap: &mut WorkspaceCapabilities,
) -> io::Result<LayStats> {
    let root = lease.root();
    let src = root.join("run/src");
    let seed = root.join("seed");
    let upper = root.join("upper");
    if upper.try_exists()? {
        fs::remove_dir_all(&upper)?;
    }
    directory(&upper)?;
    let mut stats = LayStats::default();
    let mut writes = Vec::new();
    let mut dirs = BTreeSet::new();
    for (name, file) in &lease.ledger {
        checked(name)?;
        for parent in Path::new(name).ancestors().skip(1) {
            dirs.insert(parent);
        }
        if seen.files.get(name) == Some(&(file.hash, file.mtime_ns)) {
            stats.files_preserved += 1;
        } else {
            if cap.lay_mode == LayMode::Overlay {
                let path = upper.join(name);
                fs::create_dir_all(path.parent().unwrap())?;
                copy_file(&seed, &path, file, cap, &mut stats)?;
            }
            writes.push((name, file));
        }
    }
    for path in seen.files.keys().filter(|n| !lease.ledger.contains_key(*n)) {
        fs::remove_file(src.join(path))?;
        stats.files_removed += 1;
    }
    for dir in seen.directories.iter().rev() {
        if !dirs.contains(Path::new(dir)) {
            fs::remove_dir(src.join(dir))?;
        }
    }
    for dir in &dirs {
        directory(&src.join(dir))?;
    }
    for (name, file) in writes {
        let tmp = if cap.lay_mode == LayMode::Overlay {
            upper.join(name)
        } else {
            let tmp = upper.join("incoming");
            copy_file(&seed, &tmp, file, cap, &mut stats)?;
            tmp
        };
        fs::rename(tmp, src.join(name))?;
    }
    for dir in dirs.iter().rev() {
        File::open(src.join(dir))?.sync_all()?;
    }
    File::open(&src)?.sync_all()?;
    fs::remove_dir_all(upper)?;
    if !Inventory::scan(&root)?.matches(&lease.ledger) {
        return Err(other("incomplete workspace inventory"));
    }
    Ok(stats)
}
