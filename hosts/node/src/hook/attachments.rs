//! THE FILES DROPPED INTO A TURN REACH ITS READER (row hook-start-fetches-turn-files): a turn a start shows whole (the
//! Owner's words, an answer to the person's asks, a recalled turn) may hold file parts (the read's `turn_files`). Each
//! part the reader is shown, of a kind an agent opens ([`fetched_kind`]) and of at most [`ATTACHMENT_BYTES_MAX`], is
//! read (`talk.read.turn_file`, in stretches of at most [`ATTACHMENT_PIECE_BYTES`], several in one request), checked
//! against its length and its hash, and written to the turn's own folder in the attachment directory ([`base_dir`]).
//! One line under the turn names each part: its name, its kind, its length and the file's absolute path, or why it was
//! not fetched. A start fetches at most [`ATTACHMENT_FILES_MAX`] files and [`ATTACHMENT_START_BYTES_MAX`] bytes; past
//! that a part is named, not fetched. A file already there with the right length and hash is not fetched again. No
//! failure here fails the start: it is the part's line.
use super::*;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path};

/// The directory a start writes the files of the turns it shows to, when set.
pub const ATTACHMENTS_DIR_VAR: &str = "ONEIRON_ATTACHMENTS_DIR";
/// The folder of the attachment directory inside a key folder, and inside a working directory's `.oneiron`.
pub const ATTACHMENTS: &str = "attachments";
/// The folder a working directory holds the attachment directory in.
const WORKSPACE_FOLDER: &str = ".oneiron";
/// The most bytes of one file a start fetches.
pub const ATTACHMENT_BYTES_MAX: u64 = 8 * 1024 * 1024;
/// The most files a start fetches.
pub const ATTACHMENT_FILES_MAX: usize = 16;
/// The most bytes a start fetches in all.
pub const ATTACHMENT_START_BYTES_MAX: u64 = 32 * 1024 * 1024;
/// The most bytes one `talk.read.turn_file` asks for: kept at 256 KiB to bound JSON integer-array RAM amplification (H-9).
pub const ATTACHMENT_PIECE_BYTES: u64 = 256 * 1024;
/// The most bytes the reads of one request at the door ask for together (H-9).
const REQUEST_BYTES: u64 = 256 * 1024;
/// The most bytes of a file's name on disk, its order and dash before it not counted.
const NAME_BYTES_MAX: usize = 96;
/// The hex digits of a turn's id that name its folder.
const TURN_FOLDER_DIGITS: usize = 12;
/// Explicit safe `text/*` media types fetched (excludes active content such as `text/html`, `text/javascript`, `text/x-shellscript`, L-2).
const FETCHED_TEXT_KINDS: [&str; 4] = [
    "text/plain",
    "text/markdown",
    "text/csv",
    "text/tab-separated-values",
];
/// Non-text media types fetched automatically.
const FETCHED_KINDS: [&str; 6] = [
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/gif",
    "application/pdf",
    "application/json",
];
const READ_FILE: &str = "talk.read.turn_file";

/// What the read gives of a part's file now (pack-talk `FileState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum FileSeen {
    Shown(FileFacts),
    Withheld,
    Erased,
    /// A state this host does not know.
    Unknown,
}

/// The facts of a part's file (pack-talk `FileFacts`), without its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FileFacts {
    pub(super) name: String,
    pub(super) media_type: String,
    pub(super) bytes: u64,
    /// The plain BLAKE3 hash of the bytes (`BlobHash`); none when the read gives it in a form not read here.
    pub(super) hash: Option<[u8; 32]>,
}

/// One file part of a turn, as its read names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FilePart {
    /// Its id, as `talk.read.turn_file` takes it.
    pub(super) part: Value,
    /// The turn's message it stands before.
    pub(super) order: u64,
    pub(super) file: FileSeen,
}

/// The file parts of the turns a start read, and the lines of those it looked at.
#[derive(Default)]
pub(super) struct Attachments {
    /// The parts of each turn read whole, by the turn's id, in the order the turn shows them.
    seen: BTreeMap<String, Vec<FilePart>>,
    /// The `[file]` lines of each turn whose parts were looked at, by the turn's id.
    lines: BTreeMap<String, Vec<String>>,
    /// The files this start fetched, and their bytes.
    fetched: usize,
    fetched_bytes: u64,
}

impl Attachments {
    /// Notes the parts that a read's `turn_files` names (absent: none).
    pub(super) fn record(&mut self, turn_files: Option<&Value>) {
        for (turn, parts) in parts_of(turn_files) {
            self.seen.insert(turn, parts);
        }
    }

    /// Whether a turn read whole holds at least one shown file part (withheld/erased-only turns do not wake, L-1).
    pub(super) fn holds(&self, turn: &str) -> bool {
        self.seen
            .get(turn)
            .is_some_and(|parts| parts.iter().any(|p| matches!(p.file, FileSeen::Shown(_))))
    }

    /// The `[file]` lines of every turn looked at, by the turn's id.
    pub(super) fn lines(&self) -> &BTreeMap<String, Vec<String>> {
        &self.lines
    }

    /// The `[file]` lines of one turn (its JSON); none when it holds no file or was not looked at.
    pub(super) fn lines_of(&self, turn: &Value) -> &[String] {
        files_of(&self.lines, turn)
    }
}

/// The `[file]` lines of `turn` (its JSON) in `lines`, by its id.
pub(super) fn files_of<'a>(lines: &'a BTreeMap<String, Vec<String>>, turn: &Value) -> &'a [String] {
    turn["turn"]
        .as_str()
        .and_then(|id| lines.get(id))
        .map_or(&[], Vec::as_slice)
}

/// The parts of each turn that a read's `turn_files` names, by the turn's id.
pub(super) fn parts_of(turn_files: Option<&Value>) -> BTreeMap<String, Vec<FilePart>> {
    let mut found = BTreeMap::new();
    for files in turn_files.and_then(Value::as_array).into_iter().flatten() {
        let Some(turn) = files["turn"].as_str() else {
            continue;
        };
        let parts = files["parts"].as_array().into_iter().flatten();
        let parts = parts.filter_map(|part| {
            Some(FilePart {
                part: part.get("part").filter(|p| !p.is_null())?.clone(),
                order: part["order"].as_u64().unwrap_or(0),
                file: file_seen(&part["file"]),
            })
        });
        found.insert(turn.to_owned(), parts.collect());
    }
    found
}

fn file_seen(file: &Value) -> FileSeen {
    match file {
        Value::String(word) if word == "Withheld" => FileSeen::Withheld,
        Value::String(word) if word == "Erased" => FileSeen::Erased,
        Value::Object(o) if o.contains_key("Withheld") => FileSeen::Withheld,
        Value::Object(o) if o.contains_key("Erased") => FileSeen::Erased,
        Value::Object(o) => match o.get("Shown") {
            Some(facts) => match (
                facts["name"].as_str(),
                facts["media_type"].as_str(),
                facts["bytes"].as_u64(),
            ) {
                (Some(name), Some(media_type), Some(bytes)) => FileSeen::Shown(FileFacts {
                    name: name.to_owned(),
                    media_type: media_type.to_owned(),
                    bytes,
                    hash: hash_of(&facts["hash"]),
                }),
                _ => FileSeen::Unknown,
            },
            None => FileSeen::Unknown,
        },
        _ => FileSeen::Unknown,
    }
}

/// A hash of 32 bytes as the door writes it: a list of 32 numbers, or 64 hex digits.
fn hash_of(hash: &Value) -> Option<[u8; 32]> {
    let bytes = match hash {
        Value::Array(items) => items
            .iter()
            .map(|b| b.as_u64().and_then(|b| u8::try_from(b).ok()))
            .collect::<Option<Vec<u8>>>()?,
        Value::String(hex) => core_base::hex::decode_vec(hex)?,
        _ => return None,
    };
    bytes.try_into().ok()
}

/// Whether a start fetches a file of this media type: explicit safe allowlist only (L-2).
pub(super) fn fetched_kind(media_type: &str) -> bool {
    let kind = media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    FETCHED_TEXT_KINDS.contains(&kind.as_str()) || FETCHED_KINDS.contains(&kind.as_str())
}

/// The name a file of the vault is written under: `[A-Za-z0-9._-]` kept and every other character made `-`, no
/// leading dot, at most [`NAME_BYTES_MAX`] bytes (its extension kept when it is cut), never empty, `.` or `..`.
pub(super) fn sanitized_name(name: &str) -> String {
    let mapped: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let mut kept = mapped.trim_start_matches('.').to_owned();
    if kept.len() > NAME_BYTES_MAX {
        let extension = kept
            .rfind('.')
            .map(|at| kept[at..].to_owned())
            .filter(|ext| ext.len() > 1 && ext.len() <= 16);
        kept = match extension {
            Some(ext) => format!("{}{ext}", &kept[..NAME_BYTES_MAX - ext.len()]),
            None => kept[..NAME_BYTES_MAX].to_owned(),
        };
    }
    if kept.is_empty() || kept == "." || kept == ".." {
        "file".to_owned()
    } else {
        kept
    }
}

/// The user this process runs as.
fn own_uid() -> u32 {
    // SAFETY: geteuid takes no arguments, has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

fn has_parent_dir(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::ParentDir))
}

fn check_own_dir(path: &Path, require_private: bool) -> io::Result<()> {
    let m = fs::symlink_metadata(path)?;
    if m.file_type().is_symlink() {
        return Err(io::Error::other(format!(
            "{} is a symbolic link",
            path.display()
        )));
    }
    if !m.is_dir() || m.uid() != own_uid() {
        return Err(io::Error::other(format!(
            "{} is not a directory of this user",
            path.display()
        )));
    }
    if require_private && (m.mode() & 0o077) != 0 {
        return Err(io::Error::other(format!(
            "{} is accessible to other users (mode {:04o})",
            path.display(),
            m.mode() & 0o777
        )));
    }
    Ok(())
}

/// Ensures `ONEIRON_ATTACHMENTS_DIR` exists as a real `0700` directory owned by this user with no symlink or `..`
/// traversal on any created component (H-8).
fn ensure_strict_root(root: &Path) -> io::Result<PathBuf> {
    if has_parent_dir(root) {
        return Err(io::Error::other(format!(
            "{} contains a parent-directory segment",
            root.display()
        )));
    }
    if fs::symlink_metadata(root).is_ok() {
        check_own_dir(root, true)?;
        return Ok(root.to_path_buf());
    }
    let mut missing = Vec::new();
    let mut cursor = root;
    while fs::symlink_metadata(cursor).is_err() {
        let name = cursor.file_name().ok_or_else(|| {
            io::Error::other(format!("{} has no existing ancestor", root.display()))
        })?;
        missing.push(name.to_os_string());
        cursor = cursor.parent().ok_or_else(|| {
            io::Error::other(format!("{} has no existing ancestor", root.display()))
        })?;
    }
    let ancestor_meta = fs::symlink_metadata(cursor)?;
    if ancestor_meta.file_type().is_symlink() || !ancestor_meta.is_dir() {
        return Err(io::Error::other(format!(
            "{} is not a real directory",
            cursor.display()
        )));
    }
    let mut at = cursor.to_path_buf();
    for part in missing.into_iter().rev() {
        let part_str = part.to_str().ok_or_else(|| {
            io::Error::other(format!("{} contains non-UTF-8 segment", root.display()))
        })?;
        at = own_dir_checked(&at, part_str, true)?;
    }
    Ok(at)
}

/// Writes `<dir>/.gitignore` containing `*` (0600, symlink-safe) so vault attachments inside workspaces are never
/// staged accidentally by `git add` (H-7).
fn write_gitignore(dir: &Path) {
    let path = dir.join(".gitignore");
    if fs::symlink_metadata(&path).is_ok() {
        return;
    }
    if let Ok(mut f) = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
    {
        let _ = f.write_all(b"*\n");
    }
}

/// Where a start keeps the files it fetches: an existing directory (`root`) and the folders under it that are this
/// start's own (`levels`, made private where they are not, never reached through a link).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Base {
    root: PathBuf,
    levels: Vec<&'static str>,
    strict_root: bool,
}

impl Base {
    /// The directory itself.
    pub(super) fn path(&self) -> PathBuf {
        self.levels
            .iter()
            .fold(self.root.clone(), |at, level| at.join(level))
    }

    /// The directory, made where it is not: enforces symlink, ownership, and `0700` checks on `ONEIRON_ATTACHMENTS_DIR`
    /// and every managed subdirectory (H-8), and places a `.gitignore` guard inside the attachments folder (H-7).
    fn made(&self) -> io::Result<PathBuf> {
        let mut at = if self.strict_root {
            ensure_strict_root(&self.root)?
        } else {
            check_own_dir(&self.root, false)?;
            self.root.clone()
        };
        for level in &self.levels {
            let require_private = *level != WORKSPACE_FOLDER;
            at = own_dir_checked(&at, level, require_private)?;
        }
        write_gitignore(&at);
        Ok(at)
    }
}

/// THE ATTACHMENT DIRECTORY: `ONEIRON_ATTACHMENTS_DIR` (`set`) when it is set; else `<cwd>/.oneiron/attachments` when
/// the hook's working directory (`cwd`: the hook input's `cwd`, else the process's) is an absolute non-symlink
/// directory owned by this user with no `..` segments and not `/`; else `<key folder>/attachments`; none without a key
/// folder.
pub(super) fn base_dir(
    set: Option<&std::ffi::OsStr>,
    cwd: Option<&Path>,
    folder: Option<&Path>,
) -> Option<Base> {
    if let Some(set) = set.filter(|s| !s.is_empty()) {
        if has_parent_dir(Path::new(set)) {
            return None;
        }
        let root = std::path::absolute(set).ok()?;
        if has_parent_dir(&root) {
            return None;
        }
        return Some(Base {
            root,
            levels: Vec::new(),
            strict_root: true,
        });
    }
    let workspace = cwd.filter(|cwd| {
        cwd.is_absolute()
            && cwd.parent().is_some()
            && !has_parent_dir(cwd)
            && fs::symlink_metadata(cwd)
                .is_ok_and(|m| !m.file_type().is_symlink() && m.is_dir() && m.uid() == own_uid())
    });
    if let Some(cwd) = workspace {
        let levels = vec![WORKSPACE_FOLDER, ATTACHMENTS];
        return Some(Base {
            root: cwd.to_path_buf(),
            levels,
            strict_root: false,
        });
    }
    let root = std::path::absolute(folder?).ok()?;
    if has_parent_dir(&root) {
        return None;
    }
    Some(Base {
        root,
        levels: vec![ATTACHMENTS],
        strict_root: false,
    })
}

/// The folder `parent/name`, made here (0700) when it is not there: a link there, what is not a directory of this
/// user, or (when `require_private`) a directory accessible to group/other is refused (H-8).
fn own_dir_checked(parent: &Path, name: &str, require_private: bool) -> io::Result<PathBuf> {
    let path = parent.join(name);
    match fs::symlink_metadata(&path) {
        Ok(_) => check_own_dir(&path, require_private)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
            check_own_dir(&path, require_private)?;
        }
        Err(e) => return Err(e),
    }
    Ok(path)
}

fn own_dir(parent: &Path, name: &str) -> io::Result<PathBuf> {
    own_dir_checked(parent, name, true)
}

/// Purges previously cached plaintext files for an erased or withheld part so revoked secrets never persist on disk
/// (H-7). Never creates directories or follows symlinks.
fn purge_cached_part(
    base: &Path,
    turn: &str,
    order: u64,
    place: usize,
    keep_names: &BTreeSet<String>,
) {
    let dir = base.join(turn_folder(turn));
    if check_own_dir(&dir, true).is_err() {
        return;
    }
    let prefix_a = format!("{order}-");
    let prefix_b = format!("{order}.{place}-");
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if !keep_names.contains(name_str)
                && (name_str.starts_with(&prefix_a) || name_str.starts_with(&prefix_b))
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    let _ = fs::remove_dir(&dir);
}

/// The folder of a turn's files: the first [`TURN_FOLDER_DIGITS`] hex digits of its id.
fn turn_folder(turn: &str) -> String {
    let digits: String = turn
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(TURN_FOLDER_DIGITS)
        .collect::<String>()
        .to_ascii_lowercase();
    if digits.is_empty() {
        "turn".to_owned()
    } else {
        digits
    }
}

/// The name of a part's file in its turn's folder: `<order>-<sanitized name>`; a second part of the same order and
/// name gets its place among the turn's parts after the order (`<order>.<place>-<name>`).
fn file_names(parts: &[FilePart]) -> Vec<String> {
    let mut taken = BTreeSet::new();
    parts
        .iter()
        .enumerate()
        .map(|(place, part)| {
            let name = match &part.file {
                FileSeen::Shown(facts) => sanitized_name(&facts.name),
                _ => "file".to_owned(),
            };
            let first = format!("{}-{name}", part.order);
            if taken.insert(first.clone()) {
                first
            } else {
                let again = format!("{}.{place}-{name}", part.order);
                taken.insert(again.clone());
                again
            }
        })
        .collect()
}

/// The line that names a part's file.
pub(super) fn file_line(facts: &FileFacts, said: &str) -> String {
    format!(
        "  [file] {} ({}, {} bytes): {said}",
        one_line(&facts.name, 200),
        one_line(&facts.media_type, 100),
        facts.bytes
    )
}

/// The line of a part whose file is not named to this reader.
fn unnamed_line(part: &Value, why: &str) -> String {
    let id = part
        .as_str()
        .map_or_else(|| part.to_string(), str::to_owned);
    view::line(format!(
        "  [file] part {}: not fetched, {why}",
        view::thing(id)
    ))
}

/// Whether the file at `path` is a private (0600), single-link (`nlink == 1`), user-owned plain file of `bytes` bytes
/// whose BLAKE3 hash matches `hash`. Fails closed when `hash` is absent (H-7 & H-8).
fn already_there(path: &Path, bytes: u64, hash: Option<&[u8; 32]>) -> bool {
    let Some(hash) = hash else {
        return false;
    };
    let Ok(m) = fs::symlink_metadata(path) else {
        return false;
    };
    if !m.file_type().is_file()
        || m.uid() != own_uid()
        || (m.mode() & 0o777) != 0o600
        || m.nlink() != 1
        || m.len() != bytes
    {
        return false;
    }
    fs::read(path).is_ok_and(|kept| &core_base::fingerprint::file_hash(&kept) == hash)
}

/// Why the bytes read are not the part's file, by its length and mandatory BLAKE3 hash; none when they match (H-7).
fn not_the_file(got: &[u8], facts: &FileFacts) -> Option<String> {
    if got.len() as u64 != facts.bytes {
        return Some(format!(
            "the door gave {} bytes, the part names {}",
            got.len(),
            facts.bytes
        ));
    }
    match &facts.hash {
        Some(hash) if &core_base::fingerprint::file_hash(got) != hash => {
            Some("the bytes the door gave do not hash to the part's hash".to_owned())
        }
        Some(_) => None,
        None => Some("the part names no hash".to_owned()),
    }
}

/// A file to fetch: its turn and part, where it goes, its facts, and what was read of it.
struct Wanted {
    turn: String,
    part: Value,
    path: PathBuf,
    facts: FileFacts,
    got: Vec<u8>,
    failed: Option<String>,
    line: Option<String>,
}

impl Wanted {
    /// Verifies and flushes the completed file to disk immediately, releasing `got` so peak RAM stays bounded to one
    /// file at a time rather than buffering all `ATTACHMENT_START_BYTES_MAX` bytes simultaneously (H-9).
    fn finish(&mut self) {
        if self.line.is_some() {
            return;
        }
        let kept = match &self.failed {
            Some(why) => Err(why.clone()),
            None => match not_the_file(&self.got, &self.facts) {
                Some(why) => Err(why),
                None => frame::replace(&self.path, &self.got).map_err(|e| {
                    format!("it could not be written to {}: {e}", self.path.display())
                }),
            },
        };
        self.got = Vec::new();
        self.line = Some(match kept {
            Ok(()) => file_line(&self.facts, &self.path.display().to_string()),
            Err(why) => file_line(&self.facts, &format!("not fetched, {why}")),
        });
    }

    /// Its line: already materialized by [`Self::finish`] during streaming fetch.
    fn kept_line(&self) -> String {
        if let Some(line) = &self.line {
            return line.clone();
        }
        let why = self
            .failed
            .clone()
            .unwrap_or_else(|| "the file was not finished".to_owned());
        file_line(&self.facts, &format!("not fetched, {why}"))
    }
}

/// A part's line as a start plans it: said already, or the line of the file it is to fetch (by its place).
enum Planned {
    Line(String),
    Fetch(usize),
}

/// The bytes of one read of a part, from its answer's output (`bytes`, a list of numbers).
fn read_bytes(read: &Value) -> Result<Vec<u8>, String> {
    if read["answer"] != "done" {
        return Err(format!(
            "{READ_FILE} answered {}",
            read["answer"].as_str().unwrap_or("nothing")
        ));
    }
    let bytes = read.pointer("/output/bytes").and_then(Value::as_array);
    let bytes = bytes.ok_or_else(|| format!("{READ_FILE} gave no bytes"))?;
    bytes
        .iter()
        .map(|b| b.as_u64().and_then(|b| u8::try_from(b).ok()))
        .collect::<Option<Vec<u8>>>()
        .ok_or_else(|| format!("{READ_FILE} gave bytes this host does not read"))
}

impl Hook {
    /// Notes the parts that the read `read` (a done call's result) names, for the turns it gives.
    pub(super) fn note_turn_files(&self, read: &Value) {
        let files = read
            .pointer("/output/turn_files")
            .or_else(|| read.get("turn_files"));
        self.attachments.borrow_mut().record(files);
    }

    /// FETCHES THE FILES OF THE TURNS SHOWN (row hook-start-fetches-turn-files): for each of `turns` (the turns of
    /// `room` a start shows) that holds file parts by its read and was not looked at yet, its `[file]` lines; the files
    /// to fetch are read in as few requests as their bytes allow. Nothing is said when none of them holds a file.
    pub(super) fn attach_files(&self, room: &str, turns: &[&Value]) {
        let mut todo: Vec<(String, Vec<FilePart>)> = Vec::new();
        {
            let at = self.attachments.borrow();
            for turn in turns {
                let Some(id) = turn["turn"].as_str() else {
                    continue;
                };
                if at.lines.contains_key(id) || todo.iter().any(|(t, _)| t == id) {
                    continue;
                }
                if let Some(parts) = at.seen.get(id).filter(|p| !p.is_empty()) {
                    todo.push((id.to_owned(), parts.clone()));
                }
            }
        }
        if todo.is_empty() {
            return;
        }
        let set = std::env::var_os(ATTACHMENTS_DIR_VAR);
        let process_cwd = std::env::current_dir().ok();
        let cwd = self.cwd.as_deref().or(process_cwd.as_deref());
        let base = base_dir(set.as_deref(), cwd, self.folder.as_deref())
            .ok_or_else(|| "this start has no directory to keep it in (no key folder)".to_owned())
            .and_then(|base| {
                base.made().map_err(|e| {
                    format!(
                        "the attachment directory {} is not made: {e}",
                        base.path().display()
                    )
                })
            });
        let mut wanted: Vec<Wanted> = Vec::new();
        let mut planned: Vec<(String, Vec<Planned>)> = Vec::new();
        let mut at = self.attachments.borrow_mut();
        for (turn, parts) in &todo {
            let names = file_names(parts);
            let keep_names: BTreeSet<String> = parts
                .iter()
                .zip(&names)
                .filter_map(|(part, name)| {
                    matches!(part.file, FileSeen::Shown(_)).then(|| name.clone())
                })
                .collect();
            let mut lines = Vec::new();
            for (place, (part, name)) in parts.iter().zip(names).enumerate() {
                let facts = match &part.file {
                    FileSeen::Shown(facts) => facts,
                    FileSeen::Withheld => {
                        if let Ok(base_dir) = base.as_ref() {
                            purge_cached_part(base_dir, turn, part.order, place, &keep_names);
                        }
                        lines.push(Planned::Line(unnamed_line(&part.part, "withheld")));
                        continue;
                    }
                    FileSeen::Erased => {
                        if let Ok(base_dir) = base.as_ref() {
                            purge_cached_part(base_dir, turn, part.order, place, &keep_names);
                        }
                        lines.push(Planned::Line(unnamed_line(&part.part, "erased")));
                        continue;
                    }
                    FileSeen::Unknown => {
                        let why = "its read names it in a form this host does not know";
                        lines.push(Planned::Line(unnamed_line(&part.part, why)));
                        continue;
                    }
                };
                let not =
                    |why: &str| Planned::Line(file_line(facts, &format!("not fetched, {why}")));
                if !fetched_kind(&facts.media_type) {
                    lines.push(not("a kind not fetched"));
                    continue;
                }
                if facts.bytes > ATTACHMENT_BYTES_MAX {
                    lines.push(not(&format!(
                        "too large (over {ATTACHMENT_BYTES_MAX} bytes)"
                    )));
                    continue;
                }
                if facts.hash.is_none() {
                    lines.push(not("the part names no hash"));
                    continue;
                }
                // Enforce the per-start budget BEFORE touching disk or creating turn folders (H-9).
                if at.fetched >= ATTACHMENT_FILES_MAX
                    || at.fetched_bytes.saturating_add(facts.bytes) > ATTACHMENT_START_BYTES_MAX
                {
                    lines.push(not(&format!(
                        "a start fetches at most {ATTACHMENT_FILES_MAX} files and {ATTACHMENT_START_BYTES_MAX} bytes"
                    )));
                    continue;
                }
                // Check an existing private turn folder for a cached hit before creating directories.
                if let Ok(base_dir) = base.as_ref() {
                    let existing_dir = base_dir.join(turn_folder(turn));
                    let cached = existing_dir.join(&name);
                    if check_own_dir(&existing_dir, true).is_ok()
                        && already_there(&cached, facts.bytes, facts.hash.as_ref())
                    {
                        at.fetched += 1;
                        at.fetched_bytes += facts.bytes;
                        lines.push(Planned::Line(file_line(
                            facts,
                            &cached.display().to_string(),
                        )));
                        continue;
                    }
                }
                let dir = base.as_ref().map_err(String::clone).and_then(|base| {
                    own_dir(base, &turn_folder(turn))
                        .map_err(|e| format!("the turn's folder is not made: {e}"))
                });
                let path = match dir {
                    Ok(dir) => dir.join(&name),
                    Err(why) => {
                        lines.push(not(&why));
                        continue;
                    }
                };
                at.fetched += 1;
                at.fetched_bytes += facts.bytes;
                lines.push(Planned::Fetch(wanted.len()));
                wanted.push(Wanted {
                    turn: turn.clone(),
                    part: part.part.clone(),
                    path,
                    facts: facts.clone(),
                    got: Vec::new(),
                    failed: None,
                    line: None,
                });
            }
            planned.push((turn.clone(), lines));
        }
        drop(at);
        self.fetch(room, &mut wanted);
        let mut at = self.attachments.borrow_mut();
        for (turn, lines) in planned {
            let lines = lines.into_iter().map(|line| match line {
                Planned::Line(line) => line,
                Planned::Fetch(n) => wanted[n].kept_line(),
            });
            at.lines.insert(turn, lines.collect());
        }
    }

    /// Reads the bytes of every file `wanted`, each in stretches of at most [`ATTACHMENT_PIECE_BYTES`], the reads of
    /// at most [`REQUEST_BYTES`] in one request at the door. A failure is the file's.
    fn fetch(&self, room: &str, wanted: &mut [Wanted]) {
        // (file, from, len) of every read, in order.
        let mut pieces: Vec<(usize, u64, u64)> = Vec::new();
        for (n, w) in wanted.iter().enumerate() {
            let mut from = 0;
            while from < w.facts.bytes {
                let len = ATTACHMENT_PIECE_BYTES.min(w.facts.bytes - from);
                pieces.push((n, from, len));
                from += len;
            }
            if w.facts.bytes == 0 {
                pieces.push((n, 0, 0));
            }
        }
        let mut rest = pieces.as_slice();
        while !rest.is_empty() {
            let mut asked = 0;
            let take = rest
                .iter()
                .take_while(|(_, _, len)| {
                    let fits = asked == 0 || asked + len <= REQUEST_BYTES;
                    asked += len;
                    fits
                })
                .count()
                .max(1);
            let (now, later) = rest.split_at(take);
            rest = later;
            let now: Vec<&(usize, u64, u64)> = now
                .iter()
                .filter(|(n, _, _)| wanted[*n].failed.is_none())
                .collect();
            if now.is_empty() {
                continue;
            }
            if Deadline::remaining().is_some_and(|left| left < Duration::from_secs(1)) {
                for (n, _, _) in &now {
                    wanted[*n].failed = Some("the start had no time left for it".into());
                }
                continue;
            }
            let args: Vec<String> = now
                .iter()
                .map(|(n, from, len)| {
                    json!({"room": room, "turn": wanted[*n].turn, "part": wanted[*n].part,
                        "from": from, "len": len})
                    .to_string()
                })
                .collect();
            let told = match self.told(args.len()) {
                Ok(told) => told,
                Err(e) => {
                    for (n, _, _) in &now {
                        wanted[*n].failed = Some(e.clone());
                    }
                    continue;
                }
            };
            let params: Vec<String> = args
                .iter()
                .zip(&told)
                .map(|(args, told)| self.params(READ_FILE, args, Some(told)))
                .collect();
            let answers = match door::ask_calls(&self.door, &params) {
                Ok(answers) => answers,
                Err(e) => {
                    for (n, _, _) in &now {
                        wanted[*n].failed = Some(format!("{READ_FILE}: {e}"));
                    }
                    continue;
                }
            };
            for ((((n, from, len), args), told), answer) in
                now.iter().zip(&args).zip(&told).zip(answers)
            {
                let w = &mut wanted[*n];
                if w.failed.is_some() {
                    continue;
                }
                let read = self
                    .answered(READ_FILE, args, told, answer)
                    .and_then(|read| {
                        let total = read.pointer("/output/total").and_then(Value::as_u64);
                        if total.is_some_and(|total| total != w.facts.bytes) {
                            return Err(format!(
                                "the door names {} bytes of the file, the part {}",
                                total.unwrap_or_default(),
                                w.facts.bytes
                            ));
                        }
                        read_bytes(&read)
                    });
                match read {
                    Ok(bytes) if bytes.len() as u64 == *len && w.got.len() as u64 == *from => {
                        w.got.extend_from_slice(&bytes);
                        if w.got.len() as u64 == w.facts.bytes {
                            w.finish();
                        }
                    }
                    Ok(bytes) => {
                        w.failed = Some(format!(
                            "the door gave {} bytes from byte {from}, {len} were asked",
                            bytes.len()
                        ));
                        w.finish();
                    }
                    Err(e) => {
                        w.failed = Some(e);
                        w.finish();
                    }
                }
            }
        }
        for w in wanted.iter_mut() {
            w.finish();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(name: &str, media_type: &str, bytes: u64) -> FileFacts {
        FileFacts {
            name: name.into(),
            media_type: media_type.into(),
            bytes,
            hash: None,
        }
    }

    #[test]
    fn a_name_keeps_plain_characters_and_never_climbs_or_hides() {
        assert_eq!(sanitized_name("heron.png"), "heron.png");
        assert_eq!(sanitized_name("the heron (2).png"), "the-heron--2-.png");
        assert_eq!(sanitized_name("../../etc/passwd"), "-..-etc-passwd");
        assert_eq!(sanitized_name("..."), "file");
        assert_eq!(sanitized_name("."), "file");
        assert_eq!(sanitized_name(".."), "file");
        assert_eq!(sanitized_name(""), "file");
        assert_eq!(sanitized_name(".hidden"), "hidden");
        assert_eq!(sanitized_name("a/b\\c\0d"), "a-b-c-d");
        assert_eq!(sanitized_name("潮.txt"), "-.txt");
        let long = format!("{}.png", "x".repeat(300));
        let cut = sanitized_name(&long);
        assert_eq!(cut.len(), 96);
        assert!(cut.ends_with(".png") && cut.starts_with("xxx"), "{cut}");
        let long = "y".repeat(300);
        assert_eq!(sanitized_name(&long), "y".repeat(96));
        for name in ["a b", "a/b", "../x", "$HOME", "\u{202e}gnp.exe"] {
            let made = sanitized_name(name);
            assert!(
                made.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
                "{made}"
            );
            assert!(!made.starts_with('.') && !made.is_empty(), "{made}");
        }
    }

    #[test]
    fn only_kinds_an_agent_opens_are_fetched() {
        for kind in [
            "image/png",
            "image/jpeg",
            "image/webp",
            "image/gif",
            "application/pdf",
            "application/json",
            "text/plain",
            "text/markdown; charset=utf-8",
            "Image/PNG",
        ] {
            assert!(fetched_kind(kind), "{kind}");
        }
        for kind in [
            "application/octet-stream",
            "application/zip",
            "video/mp4",
            "image/svg+xml",
            "text/",
            "text/html",
            "text/javascript",
            "text/x-shellscript",
            "",
            "application/x-sh",
        ] {
            assert!(!fetched_kind(kind), "{kind}");
        }
    }

    #[test]
    fn the_directory_is_the_variable_else_the_workspace_else_the_key_folder() {
        let root = tempfile::tempdir().unwrap();
        let (cwd, folder) = (root.path().join("work"), root.path().join("key"));
        fs::create_dir_all(&cwd).unwrap();
        fs::create_dir_all(&folder).unwrap();
        let path = |set: Option<&std::ffi::OsStr>, cwd: Option<&Path>, folder: Option<&Path>| {
            base_dir(set, cwd, folder).map(|base| base.path())
        };
        let set = root.path().join("chosen");
        assert_eq!(
            path(Some(set.as_os_str()), Some(&cwd), Some(&folder)),
            Some(set.clone())
        );
        // An empty variable is no variable.
        assert_eq!(
            path(Some("".as_ref()), Some(&cwd), Some(&folder)),
            Some(cwd.join(".oneiron/attachments"))
        );
        assert_eq!(
            path(None, Some(&cwd), Some(&folder)),
            Some(cwd.join(".oneiron/attachments"))
        );
        // `/`, a relative or missing directory, and one of another user fall to the key folder.
        let missing = root.path().join("missing");
        for not_a_workspace in [Path::new("/"), Path::new("work"), missing.as_path()] {
            assert_eq!(
                path(None, Some(not_a_workspace), Some(&folder)),
                Some(folder.join("attachments")),
                "{not_a_workspace:?}"
            );
        }
        if let Some(foreign) = [Path::new("/proc/1"), Path::new("/usr"), Path::new("/etc")]
            .into_iter()
            .find(|p| fs::metadata(p).is_ok_and(|m| m.uid() != own_uid()))
        {
            assert_eq!(
                path(None, Some(foreign), Some(&folder)),
                Some(folder.join("attachments"))
            );
        }
        assert_eq!(
            path(None, None, Some(&folder)),
            Some(folder.join("attachments"))
        );
        assert_eq!(path(None, Some(Path::new("/")), None), None);
    }

    #[test]
    fn the_directories_made_are_private_and_never_reached_through_a_link() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let cwd = root.path().join("work");
        fs::create_dir_all(&cwd).unwrap();
        let mode = |dir: &Path| fs::metadata(dir).unwrap().permissions().mode() & 0o777;
        let base = base_dir(None, Some(&cwd), None).unwrap().made().unwrap();
        assert_eq!(base, cwd.join(".oneiron/attachments"));
        for dir in [cwd.join(".oneiron"), base.clone()] {
            assert_eq!(mode(&dir), 0o700, "{dir:?}");
        }
        let turn = own_dir(&base, "0123456789ab").unwrap();
        assert_eq!(mode(&turn), 0o700);
        // A directory that stands already keeps its mode: the folder `.oneiron` of a home is the program's own.
        let home = root.path().join("home");
        fs::create_dir_all(home.join(".oneiron")).unwrap();
        fs::set_permissions(home.join(".oneiron"), fs::Permissions::from_mode(0o755)).unwrap();
        base_dir(None, Some(&home), None).unwrap().made().unwrap();
        assert_eq!(mode(&home.join(".oneiron")), 0o755);
        assert_eq!(mode(&home.join(".oneiron/attachments")), 0o700);
        // A link in the place of a level this start makes is refused, wherever it points.
        let elsewhere = root.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, base.join("linked")).unwrap();
        assert!(own_dir(&base, "linked").is_err());
        let other = root.path().join("other");
        fs::create_dir_all(&other).unwrap();
        std::os::unix::fs::symlink(&elsewhere, other.join(".oneiron")).unwrap();
        assert!(base_dir(None, Some(&other), None).unwrap().made().is_err());
        assert!(!elsewhere.join("attachments").exists());
        // A file in its place is no directory either.
        fs::write(base.join("plain"), b"x").unwrap();
        assert!(own_dir(&base, "plain").is_err());
        // The variable's own directory is made 0700 with its missing levels and guarded by `.gitignore`.
        let chosen = root.path().join("a/b/c");
        let made = base_dir(Some(chosen.as_os_str()), None, None)
            .unwrap()
            .made();
        assert_eq!(made.unwrap(), chosen);
        assert!(chosen.is_dir());
        assert_eq!(mode(&chosen), 0o700);
        assert_eq!(
            fs::read_to_string(chosen.join(".gitignore")).unwrap(),
            "*\n"
        );
        // H-8: symlinked or world-readable ONEIRON_ATTACHMENTS_DIR and `..` paths are refused.
        let linked_env = root.path().join("linked-env");
        std::os::unix::fs::symlink(&elsewhere, &linked_env).unwrap();
        assert!(
            base_dir(Some(linked_env.as_os_str()), None, None)
                .unwrap()
                .made()
                .is_err()
        );
        let wide_env = root.path().join("wide-env");
        fs::create_dir_all(&wide_env).unwrap();
        fs::set_permissions(&wide_env, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            base_dir(Some(wide_env.as_os_str()), None, None)
                .unwrap()
                .made()
                .is_err()
        );
        assert!(base_dir(Some(root.path().join("a/../b").as_os_str()), None, None).is_none());
        // H-8: symlinked cwd or cwd with `..` falls back to key folder.
        let linked_cwd = root.path().join("linked-cwd");
        std::os::unix::fs::symlink(&cwd, &linked_cwd).unwrap();
        let key_fb = root.path().join("key-fb");
        fs::create_dir_all(&key_fb).unwrap();
        assert_eq!(
            base_dir(None, Some(&linked_cwd), Some(&key_fb))
                .unwrap()
                .path(),
            key_fb.join("attachments")
        );
        // The key folder's.
        let key = root.path().join("key");
        fs::create_dir_all(&key).unwrap();
        let made = base_dir(None, None, Some(&key)).unwrap().made().unwrap();
        assert_eq!(
            (made.clone(), mode(&made)),
            (key.join("attachments"), 0o700)
        );
    }

    #[test]
    fn a_files_line_names_its_name_kind_length_and_path_or_why_not() {
        let f = facts("heron.png", "image/png", 23);
        assert_eq!(
            file_line(&f, "/w/.oneiron/attachments/0123456789ab/0-heron.png"),
            "  [file] heron.png (image/png, 23 bytes): /w/.oneiron/attachments/0123456789ab/0-heron.png"
        );
        assert_eq!(
            file_line(&f, "not fetched, too large (over 8388608 bytes)"),
            "  [file] heron.png (image/png, 23 bytes): not fetched, too large (over 8388608 bytes)"
        );
        let odd = facts("two\nlines", "text/plain", 0);
        assert_eq!(
            file_line(&odd, "x"),
            "  [file] two lines (text/plain, 0 bytes): x"
        );
    }

    #[test]
    fn two_parts_of_one_name_and_order_get_two_files() {
        let part = |order, name: &str| FilePart {
            part: json!(format!("p{name}{order}")),
            order,
            file: FileSeen::Shown(facts(name, "image/png", 1)),
        };
        let names = file_names(&[part(0, "a.png"), part(0, "a.png"), part(1, "a.png")]);
        assert_eq!(names, ["0-a.png", "0.1-a.png", "1-a.png"]);
        assert_eq!(turn_folder("ABCDEF0123456789ff"), "abcdef012345");
    }

    #[test]
    fn the_parts_of_a_read_are_its_turn_files() {
        let read = json!([{"turn": "t1", "parts": [
            {"part": "p1", "order": 1, "file": {"Shown": {"file": "f", "version": 1, "name": "a.png",
                "media_type": "image/png", "bytes": 3, "hash": vec![7u8; 32]}}},
            {"part": "p2", "order": 1, "file": "Withheld"},
            {"part": "p3", "order": 2, "file": "Erased"},
            {"part": "p4", "order": 2, "file": {"Mystery": {}}}
        ]}]);
        let parts = parts_of(Some(&read));
        let parts = &parts["t1"];
        assert_eq!(parts.len(), 4);
        assert_eq!(
            parts[0].file,
            FileSeen::Shown(FileFacts {
                name: "a.png".into(),
                media_type: "image/png".into(),
                bytes: 3,
                hash: Some([7; 32]),
            })
        );
        assert_eq!(
            [&parts[1].file, &parts[2].file, &parts[3].file],
            [&FileSeen::Withheld, &FileSeen::Erased, &FileSeen::Unknown]
        );
        assert!(parts_of(None).is_empty());
    }

    #[test]
    fn the_bytes_are_the_parts_by_length_and_hash() {
        use std::os::unix::fs::PermissionsExt;
        let mut f = facts("a.txt", "text/plain", 3);
        // H-7: missing hash fails closed in both `not_the_file` and `already_there`.
        assert!(not_the_file(b"abc", &f).is_some());
        assert!(not_the_file(b"ab", &f).is_some());
        f.hash = Some(core_base::fingerprint::file_hash(b"abc"));
        assert_eq!(not_the_file(b"abc", &f), None);
        assert!(not_the_file(b"abd", &f).is_some());
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("a.txt");
        fs::write(&path, b"abc").unwrap();
        // H-8: wide permissions (e.g. 0644) are rejected until mode is strictly 0600.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!already_there(&path, 3, f.hash.as_ref()));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(!already_there(&path, 3, None));
        assert!(already_there(&path, 3, f.hash.as_ref()));
        assert!(!already_there(&path, 4, f.hash.as_ref()));
        // H-8: hardlinked files (`nlink > 1`) are rejected.
        let hard = root.path().join("hard.txt");
        fs::hard_link(&path, &hard).unwrap();
        assert!(!already_there(&path, 3, f.hash.as_ref()));
        fs::remove_file(&hard).unwrap();
        assert!(already_there(&path, 3, f.hash.as_ref()));
        fs::write(&path, b"abd").unwrap();
        assert!(!already_there(&path, 3, f.hash.as_ref()));
        let link = root.path().join("link.txt");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(!already_there(&link, 3, f.hash.as_ref()));
        // H-7: purging erased/withheld cached parts removes plaintext files and empty turn folders.
        let base = root.path().join("att");
        fs::create_dir(&base).unwrap();
        let turn_dir = own_dir(&base, "0123456789ab").unwrap();
        let cached = turn_dir.join("1-secret.txt");
        fs::write(&cached, b"secret").unwrap();
        purge_cached_part(&base, "0123456789abcdef", 1, 0, &BTreeSet::new());
        assert!(!cached.exists());
        assert!(!turn_dir.exists());
    }
}
