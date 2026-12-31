//! The key of the configuration clippy lints a worktree with (row p0-clippy-toml-and-message-format-cache-isolation).
//! Cargo lints a crate again when the `clippy.toml` it was linted with changes. That it was linted with none it does
//! not keep, so a first one makes no crate stale, and a warmed target folder passes what a new one refuses. The key
//! says what stands there, an absent file too. By it the port (`super`) names the folder that a run of clippy compiles
//! into, and what a kept job's step was started on.
//!
//! It is made of the bytes of the `Cargo.toml` at the worktree's root, and of `clippy.toml` and `.clippy.toml` in the
//! root, in every member of its workspace, in the folder that `CLIPPY_CONF_DIR` names, and in each folder between one
//! of these and the root, since clippy looks upward from the package it lints. The members are those of Cargo 1.96: the
//! folders that `members` names or stands for, but for those in a folder that `exclude` names. A pattern in `exclude`
//! takes out nothing, and a folder there does not take out what `members` names in so many words. Not looked for: a
//! package that joins the workspace as a path dependency and under no name, and a configuration above the worktree.
//!
//! What stands there and is not read is an error and never absent: a link that leads out of the worktree, nowhere, or
//! to a folder hidden from a seat; what is no file; what the system does not give. So is a manifest that is not
//! understood here: a member's path with `..`, `**`, `[` or `\` in it, and a workspace that is written as one value.

use core_base::hex;
use ring::digest::{Context, SHA256, digest};
use rustix::fs::{CWD, Mode, OFlags, openat};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

/// The files clippy reads its configuration from, in each folder it looks in.
const NAMES: [&str; 2] = ["clippy.toml", ".clippy.toml"];
const CONF_DIR: &str = "CLIPPY_CONF_DIR";
const ABSENT: &str = "absent";

/// The vault waits while the key is made, and a seat may have written the worktree, so there is an end to it: the bytes
/// of all the files together, and how often it looks at a file or a folder.
const MOST_BYTES: u64 = 4 << 20;
const MOST_LOOKS: u32 = 50_000;

const FOLDER: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
/// It does not wait for a pipe's other end.
const FILE: OFlags = OFlags::RDONLY
    .union(OFlags::NONBLOCK)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

/// The key of `worktree`, sixteen hex digits; none: its root holds no `Cargo.toml` and no configuration of clippy's.
/// `env` is what the run is asked with, for its `CLIPPY_CONF_DIR`. Nothing in a folder of `hidden` is read. The error
/// says what was not read, and why.
pub(super) fn clippy_config_fingerprint(
    worktree: &Path,
    hidden: &[PathBuf],
    env: &[(String, String)],
) -> Result<Option<String>, String> {
    let mut tree = Tree {
        root: worktree.into(),
        hidden,
        at: worktree.into(),
        bytes: MOST_BYTES,
        looks: MOST_LOOKS,
        found: BTreeMap::new(),
    };
    let key = tree.key(env);
    key.map_err(|e| format!("clippy's configuration is not read at {:?}: {e}", tree.at))
}

struct Tree<'a> {
    root: PathBuf,
    hidden: &'a [PathBuf],
    /// What it looks at now: an error is about this.
    at: PathBuf,
    /// How many bytes it still reads, and how often it still looks.
    bytes: u64,
    looks: u32,
    /// What stands at each place that counts, by its real path in the worktree.
    found: BTreeMap<PathBuf, String>,
}

impl Tree<'_> {
    fn key(&mut self, env: &[(String, String)]) -> io::Result<Option<String>> {
        self.root = self.root.canonicalize()?;
        let manifest = self.read(Path::new("Cargo.toml"))?;
        self.configs(Path::new(""))?;
        if self.found.values().all(|found| found == ABSENT) {
            return Ok(None);
        }
        let mut folders = match manifest {
            Some(manifest) => self.members(&manifest)?,
            None => BTreeSet::new(),
        };
        for (_, dir) in env.iter().filter(|(name, _)| name == CONF_DIR) {
            let folder = self.folder(Path::new(dir))?;
            let folder = folder.ok_or(ErrorKind::NotFound)?;
            // It says more than the files do when it leads from one member to another.
            let said = folder.to_string_lossy().into_owned();
            self.found.insert(CONF_DIR.into(), said);
            folders.insert(folder);
        }
        let above = folders.iter().flat_map(|folder| folder.ancestors());
        for folder in above.collect::<BTreeSet<_>>() {
            self.configs(folder)?;
        }
        let mut key = Context::new(&SHA256);
        key.update(b"clippy-config-v1\0");
        for (at, found) in &self.found {
            key.update(at.as_os_str().as_encoded_bytes());
            key.update(b"\0");
            key.update(found.as_bytes());
            key.update(b"\0");
        }
        Ok(Some(hex::encode(&key.finish().as_ref()[..8])))
    }

    /// The folders of the members that a manifest gives its workspace.
    fn members(&mut self, manifest: &[u8]) -> io::Result<BTreeSet<PathBuf>> {
        self.at = "Cargo.toml".into();
        let text = std::str::from_utf8(manifest).ok();
        let workspace = text.and_then(Workspace::read);
        let workspace = workspace.ok_or_else(|| io::Error::other("it is not understood"))?;
        let mut folders = BTreeSet::new();
        for pattern in &workspace.members {
            for at in self.matching(pattern)? {
                let path = self.root.join(&at);
                let lies_in = |names: &[&str]| {
                    let mut named = names.iter().map(|name| self.root.join(name));
                    named.any(|named| path.starts_with(named))
                };
                if !lies_in(&workspace.exclude) || lies_in(&workspace.members) {
                    folders.extend(self.folder(&at)?);
                }
            }
        }
        Ok(folders)
    }

    /// The paths in the worktree that a member's `pattern` stands for; no folder need stand there.
    fn matching(&mut self, pattern: &str) -> io::Result<Vec<PathBuf>> {
        let mut paths = vec![PathBuf::new()];
        for part in Path::new(pattern).components() {
            self.at = pattern.into();
            let part = match part {
                Component::CurDir => continue,
                Component::Normal(part) => part.to_string_lossy(),
                _ => return Err(not_there()),
            };
            if part.contains("**") || part.contains(['[', '\\']) {
                return Err(io::Error::other("such a pattern is not understood"));
            }
            if !part.contains(['*', '?']) {
                for path in &mut paths {
                    path.push(&*part);
                }
                continue;
            }
            let mut matched = Vec::new();
            for path in paths {
                let names = self.names(&path)?;
                let names = names.iter();
                let meant = names.filter(|name| stands_for(&part, &name.to_string_lossy()));
                matched.extend(meant.map(|name| path.join(name)));
            }
            paths = matched;
        }
        Ok(paths)
    }

    /// The names in the folder `at`; none: no folder stands there.
    fn names(&mut self, at: &Path) -> io::Result<Vec<OsString>> {
        let mut names = Vec::new();
        if let Some(folder) = self.folder(at)? {
            for entry in self.root.join(folder).read_dir()? {
                self.look(at)?;
                names.push(entry?.file_name());
            }
        }
        Ok(names)
    }

    /// The real path of the folder `at`; none: no folder stands there.
    fn folder(&mut self, at: &Path) -> io::Result<Option<PathBuf>> {
        self.look(at)?;
        let real = self.real(at)?;
        Ok(real.filter(|real| self.root.join(real).is_dir()))
    }

    /// Keeps what stands in `folder` of clippy's configuration.
    fn configs(&mut self, folder: &Path) -> io::Result<()> {
        for name in NAMES {
            self.read(&folder.join(name))?;
        }
        Ok(())
    }

    /// Reads the file `at` and keeps its hash, or that nothing stands there.
    fn read(&mut self, at: &Path) -> io::Result<Option<Vec<u8>>> {
        let bytes = self.bytes(at)?;
        let found = match &bytes {
            Some(bytes) => format!("present({})", hex::encode(digest(&SHA256, bytes).as_ref())),
            None => ABSENT.into(),
        };
        self.found.insert(at.into(), found);
        Ok(bytes)
    }

    /// The bytes of the file `at`, opened by its real path, no part of which may have become a link since.
    fn bytes(&mut self, at: &Path) -> io::Result<Option<Vec<u8>>> {
        self.look(at)?;
        let Some(real) = self.real(at)? else {
            return Ok(None);
        };
        let mut opened = openat(CWD, &self.root, FOLDER, Mode::empty())?;
        let mut parts = real.components().peekable();
        while let Some(part) = parts.next() {
            let how = if parts.peek().is_some() { FOLDER } else { FILE };
            opened = openat(&opened, part.as_os_str(), how, Mode::empty())?;
        }
        let file = File::from(opened);
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("it is no file"));
        }
        let mut bytes = Vec::new();
        file.take(self.bytes + 1).read_to_end(&mut bytes)?;
        let left = self.bytes.checked_sub(bytes.len() as u64);
        self.bytes = left.ok_or_else(too_much)?;
        Ok(Some(bytes))
    }

    /// Where `at` leads, its links followed, as a path in the worktree; none: nothing stands there. A link that leads
    /// nowhere is the same error as one that leads out, so that none tells what stands out there.
    fn real(&self, at: &Path) -> io::Result<Option<PathBuf>> {
        let e = match self.root.join(at).canonicalize() {
            Ok(real) => {
                let hidden = self.hidden.iter().any(|hidden| real.starts_with(hidden));
                let inside = real.strip_prefix(&self.root).ok().filter(|_| !hidden);
                return inside.map(|at| Some(at.into())).ok_or_else(not_there);
            }
            Err(e) => e,
        };
        let mut parts = at.ancestors().map(|part| self.root.join(part));
        if parts.any(|part| part.is_symlink()) {
            return Err(not_there());
        }
        match e.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory => Ok(None),
            _ => Err(e),
        }
    }

    fn look(&mut self, at: &Path) -> io::Result<()> {
        self.at = at.into();
        let left = self.looks.checked_sub(1);
        self.looks = left.ok_or_else(too_much)?;
        Ok(())
    }
}

fn not_there() -> io::Error {
    io::Error::other("no run reads there")
}

fn too_much() -> io::Error {
    io::Error::other("there is more of it than the vault waits for")
}

/// Whether `pattern` stands for `name`: a `*` in it for any text, a `?` for one character.
fn stands_for(pattern: &str, name: &str) -> bool {
    let name: Vec<char> = name.chars().collect();
    // Where in the name the pattern may stand, as far as it is read.
    let mut at = vec![0];
    for part in pattern.chars() {
        let Some(first) = at.first().copied() else {
            return false;
        };
        if part == '*' {
            at = (first..=name.len()).collect();
        } else {
            at.retain(|at| name.get(*at).is_some_and(|c| part == '?' || part == *c));
            at.iter_mut().for_each(|at| *at += 1);
        }
    }
    at.contains(&name.len())
}

/// What a manifest says of its workspace, each string as it stands between its quotes.
#[derive(Default)]
struct Workspace<'a> {
    members: Vec<&'a str>,
    exclude: Vec<&'a str>,
}

impl<'a> Workspace<'a> {
    /// None: the manifest is not understood.
    fn read(manifest: &'a str) -> Option<Workspace<'a>> {
        let mut read = Workspace::default();
        let mut table = Vec::new();
        for Statement { name, value } in statements(manifest)? {
            let Some(value) = value else {
                if !name.is_empty() {
                    table = name;
                }
                continue;
            };
            let name = [table.as_slice(), name.as_slice()].concat();
            match name.as_slice() {
                ["workspace", "members"] => read.members = value,
                ["workspace", "exclude"] => read.exclude = value,
                ["workspace"] => return None,
                // It may be one of these in other letters.
                name if name.iter().any(|part| part.contains('\\')) => return None,
                _ => {}
            }
        }
        Some(read)
    }
}

/// A statement of a TOML text by the words in it, a string being one: a table's name, or a key and what it is given.
#[derive(Default)]
struct Statement<'a> {
    name: Vec<&'a str>,
    value: Option<Vec<&'a str>>,
}

/// The statements of a TOML text in their order; one without a name is a line that says nothing. None: a string has no
/// end.
fn statements(text: &str) -> Option<Vec<Statement<'_>>> {
    let mut statements = vec![Statement::default()];
    // How many brackets are open: the end of a line ends no statement in one.
    let mut open = 0_usize;
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let mut len = first.len_utf8();
        let statement = statements.last_mut()?;
        match first {
            '\n' if open == 0 => statements.push(Statement::default()),
            '=' if open == 0 => statement.value = Some(Vec::new()),
            '[' | '{' => open += 1,
            ']' | '}' => open = open.saturating_sub(1),
            '#' => len = rest.find('\n').unwrap_or(rest.len()),
            ' ' | '\t' | '\r' | '\n' | '=' | ',' | '.' => {}
            _ => {
                let (word, end) = word_of(rest)?;
                let words = statement.value.as_mut();
                words.unwrap_or(&mut statement.name).push(word);
                len = end;
            }
        }
        rest = &rest[len..];
    }
    Some(statements)
}

/// The word that `text` begins with, a string without its quotes, and where the text goes on behind it.
fn word_of(text: &str) -> Option<(&str, usize)> {
    let mut quotes = ["\"\"\"", "'''", "\"", "'"].into_iter();
    let Some(quotes) = quotes.find(|quotes| text.starts_with(*quotes)) else {
        let ends = [
            ' ', '\t', '\r', '\n', '=', ',', '.', '#', '[', ']', '{', '}',
        ];
        let end = text.find(ends).unwrap_or(text.len());
        return Some((&text[..end], end));
    };
    let body = &text[quotes.len()..];
    let mut chars = body.char_indices();
    while let Some((at, c)) = chars.next() {
        if c == '\\' && quotes.starts_with('"') {
            chars.next();
        } else if let Some(behind) = body[at..].strip_prefix(quotes) {
            // Quotes behind the three that end a string are its own.
            let own = behind.len() - behind.trim_start_matches(&quotes[..1]).len();
            let end = at + own;
            return Some((&body[..end], end + 2 * quotes.len()));
        }
    }
    None
}
