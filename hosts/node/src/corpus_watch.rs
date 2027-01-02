//! A folder of this machine mirrored into a corpus collection of the vault: the host's half of
//! `import.folder.delta`.
//!
//! The vault never reads a folder. This module does: it scans the folder by its files' size and time, hashes the
//! ones that changed (SHA-256), and hands the vault a delta that names each file by its path INSIDE the folder.
//! Where the folder is on the machine stays here: no delta, and no line of the state this module keeps, holds a
//! path of the machine.
//!
//! It stands in for two programs that ran outside the vault and wrote into it through the door, page by page:
//! the memory mirror and the delta ingest. Their tables (kinds, tags, projects, what is not cut into chunks, the
//! rolling drafts) are the import pack's two rule sets (`pack_source_import::route`); what they knew of the machine
//! is a [`Profile`] here: which files, how long a file must be quiet, how often the folder is read whole, and the one
//! thing only a host sees, the links between pages of a folder (a hub page's links name the hub its pages hang under).
//!
//! One [`tick`] is one scan and the deltas it makes. It runs under a lock (one watcher for each state file), does
//! nothing while its off file stands, and in a dry run says what it would send and sends nothing. The state is
//! written whole to a file beside it and moved into place, after each delta the vault took: a stop between two
//! deltas loses nothing and sends nothing twice.

mod cli;

pub use cli::command;

use core_base::fingerprint::Id;
use core_rows::scope::Place;
use pack_source_import::forms::{
    Adapter, Attach, FolderDelta, FolderItem, Format, Ran, RoutePreset, SourceRoute,
};
use pack_source_import::normalized::sha256;
use pack_source_import::note_markdown::{frontmatter, split_frontmatter};
use pack_source_import::route::{self, Routed};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A ceiling in code on the files of one folder and on the folders a scan goes down.
pub const FILES_CEILING: usize = 1 << 16;
pub const DEPTH_CEILING: usize = 16;
/// The most bytes of files one delta carries: a folder read for the first time goes in as several.
pub const DELTA_BYTES: usize = 4 << 20;
/// The most files one delta names.
pub const DELTA_FILES: usize = 256;
/// The version of the state file's form.
pub const STATE_VERSION: u32 = 1;

/// What this machine knows of one kind of folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// The name of the profile: in the unit's name and the state's.
    pub name: &'static str,
    /// The rule set the source is attached with; `None` attaches it with no rules (a missing page is archived).
    pub preset: Option<RoutePreset>,
    /// The ends of the names of the files that are read, lower case, without the dot.
    pub extensions: &'static [&'static str],
    /// Go down into the folder's folders.
    pub recursive: bool,
    /// A file written less than this long ago is left for the next tick: its writer may not be done.
    pub debounce: Duration,
    /// How often the folder is looked at for a change (its files' sizes and times: no file is read).
    pub poll: Duration,
    /// How often every file is hashed again, whatever its size and time say.
    pub cadence: Duration,
    /// Only files written at or after this moment (UNIX milliseconds) are of the folder's collection.
    pub written_since_ms: Option<i64>,
    /// Read each page's links to the pages beside it, and tag a page `hub:<page>` by the first hub or index page
    /// that links it.
    pub hub_links: bool,
    /// A file longer than this is passed over (and counted).
    pub file_bytes: u64,
}

/// The memory mirror's folder: `*.md` pages with front matter, a hub page's links, a page that leaves stays
/// readable (the rule set's `Keep`). The folder is read whole every 15 minutes and looked at for a change between.
#[must_use]
pub fn memory_mirror() -> Profile {
    Profile {
        name: "memory-mirror",
        preset: Some(RoutePreset::MemoryMirror),
        extensions: &["md"],
        recursive: false,
        debounce: Duration::from_secs(2),
        poll: Duration::from_secs(5),
        cadence: Duration::from_secs(15 * 60),
        written_since_ms: None,
        hub_links: true,
        file_bytes: 8 << 20,
    }
}

/// The moment the delta ingest's folder was last taken in whole by hand: `2026-12-27T17:35:00Z`. Older files are
/// in the vault already, under other sources.
pub const DELTA_WRITTEN_SINCE_MS: i64 = 1_798_392_900_000;

/// The delta ingest's folder: `.md`, `.txt` and `.json` files written since the cut-over, the rolling drafts of a
/// brief's hits as one page, routed by the rule set. Looked at every 5 seconds, read whole every 60.
#[must_use]
pub fn delta_ingest() -> Profile {
    Profile {
        name: "delta-ingest",
        preset: Some(RoutePreset::DeltaIngest),
        extensions: &["md", "txt", "json"],
        recursive: false,
        debounce: Duration::from_secs(2),
        poll: Duration::from_secs(5),
        cadence: Duration::from_secs(60),
        written_since_ms: Some(DELTA_WRITTEN_SINCE_MS),
        hub_links: false,
        file_bytes: 32 << 20,
    }
}

/// The two shipped profiles, by name.
#[must_use]
pub fn profile(name: &str) -> Option<Profile> {
    [memory_mirror(), delta_ingest()]
        .into_iter()
        .find(|profile| profile.name == name)
}

/// `import.source.attach` for a folder of this profile: the adapter a host's deltas feed, standing, with the
/// profile's rule set.
#[must_use]
pub fn attach_args(profile: &Profile) -> Attach {
    Attach {
        adapter: match profile.preset {
            Some(preset) => Adapter::Routed {
                format: Format::FolderDelta,
                route: SourceRoute {
                    preset: Some(preset),
                    ..SourceRoute::default()
                },
            },
            None => Adapter::Shipped(Format::FolderDelta),
        },
        standing: true,
    }
}

/// One watcher: a folder, the source it feeds, and the files it keeps beside its work.
#[derive(Clone, Debug)]
pub struct Watch {
    pub profile: Profile,
    /// The folder. Never sent, never kept in the state.
    pub root: PathBuf,
    /// The source in the vault the deltas feed.
    pub source: Id,
    /// Where the state is kept (a JSON file; its lock is the same name with `.lock`).
    pub state: PathBuf,
    /// While this file stands, a tick does nothing.
    pub off_file: PathBuf,
    /// Say what would be sent; send nothing, keep nothing.
    pub dry_run: bool,
}

/// Where the deltas go. The vault answers a delta with what it did.
pub trait Sink {
    /// # Errors
    /// The vault's refusal, or the failure of the path to it, as text.
    fn send(&mut self, delta: &FolderDelta) -> Result<Ran, String>;
}

impl<F: FnMut(&FolderDelta) -> Result<Ran, String>> Sink for F {
    fn send(&mut self, delta: &FolderDelta) -> Result<Ran, String> {
        self(delta)
    }
}

/// A sink that calls the vault's own program: `<program> [--as <key folder>] call import.folder.delta
/// --args-stdin --place <place>`, the door named in `ONEIRON_DOOR`. The delta goes in on standard input and is
/// no argument of the command: no word of a file is in the machine's list of processes.
#[derive(Clone, Debug)]
pub struct ProgramSink {
    pub program: PathBuf,
    pub door: PathBuf,
    /// The key folder of the seat that attached the source; `None` calls as the machine's Owner door does.
    pub as_key: Option<PathBuf>,
    pub place: Place,
}

impl ProgramSink {
    /// `verb` called with the arguments `args` (JSON) at the sink's place: its output, or why there is none.
    fn call(&self, verb: &str, args: Vec<u8>) -> Result<serde_json::Value, String> {
        use std::process::{Command, Stdio};
        let place = serde_json::to_string(&self.place).map_err(|e| e.to_string())?;
        let mut command = Command::new(&self.program);
        command.env_clear().env("ONEIRON_DOOR", &self.door);
        if let Some(path) = std::env::var_os("PATH") {
            command.env("PATH", path);
        }
        if let Some(key) = &self.as_key {
            command.arg("--as").arg(key);
        }
        command
            .args(["call", verb, "--args-stdin", "--place", &place])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|e| format!("the program did not start: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("the program took no input")?;
        // Written from a thread of its own: a program that answers before it has read everything never blocks us.
        let writer = std::thread::spawn(move || stdin.write_all(&args));
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        let _ = writer.join();
        let mut said: serde_json::Value =
            serde_json::from_slice(&output.stdout).unwrap_or_default();
        if !output.status.success() || said.get("answer").and_then(|a| a.as_str()) != Some("done") {
            // The vault's word alone: its sentence may say what it read.
            let word = said
                .pointer("/data/word")
                .or_else(|| said.get("answer"))
                .and_then(|word| word.as_str())
                .unwrap_or("no answer");
            return Err(format!("{verb} was not done ({word})"));
        }
        Ok(said["output"].take())
    }
}

impl Sink for ProgramSink {
    fn send(&mut self, delta: &FolderDelta) -> Result<Ran, String> {
        let args = serde_json::to_vec(delta).map_err(|e| e.to_string())?;
        let output = self.call("import.folder.delta", args)?;
        serde_json::from_value(output).map_err(|e| e.to_string())
    }
}

/// What the watcher keeps of one file it has sent: enough to see a change without reading the file, and the hash
/// the vault holds it under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub len: u64,
    pub mtime_ms: i64,
    /// The SHA-256 of the file, in hex.
    pub sha256: String,
    /// The tags the host made for it (`hub:<page>`), as last sent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// The page is a hub or the index, and these are the pages it links (ids inside the folder).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<String>>,
    /// False while the vault has not taken this version: a lower draft of a rolling page, seen and not sent.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub sent: bool,
}

fn yes() -> bool {
    true
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_true(value: &bool) -> bool {
    *value
}

/// The watcher's state: the files of the folder as the vault was last told of them, by their id inside the
/// folder. No path of the machine.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    /// The source the state is of, in hex: a state is never used for another source.
    pub source: String,
    pub files: BTreeMap<String, Kept>,
    /// When every file was last hashed (UNIX milliseconds).
    #[serde(default)]
    pub verified_ms: i64,
}

impl State {
    /// The state kept at `path` for `source`; an empty one where there is none, it does not read, or it is of
    /// another source (then everything is sent again, and the vault knows what it holds).
    #[must_use]
    pub fn load(path: &Path, source: Id) -> State {
        let fresh = || State {
            version: STATE_VERSION,
            source: source.to_hex(),
            ..State::default()
        };
        let read = fs::read(path).ok();
        let state = read.and_then(|bytes| serde_json::from_slice::<State>(&bytes).ok());
        match state {
            Some(state) if state.version == STATE_VERSION && state.source == source.to_hex() => {
                state
            }
            _ => fresh(),
        }
    }

    /// The state written whole beside `path` and moved into place: a reader sees the old one or the new one.
    ///
    /// # Errors
    /// The folder of the state cannot be written.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        if let Some(folder) = path
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty())
        {
            fs::create_dir_all(folder)?;
        }
        let beside = beside(path, "tmp");
        let mut file = File::create(&beside)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&beside, path)
    }
}

fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(end);
    path.with_file_name(name)
}

/// One file a scan found: its id inside the folder, its size and its time. The path is the scan's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub len: u64,
    pub mtime_ms: i64,
    path: PathBuf,
}

/// What one scan of the folder found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    pub files: BTreeMap<String, Found>,
    /// False when a part of the folder could not be read: a delta made from it names NOTHING gone.
    pub complete: bool,
    /// Files passed over: too long, a name that is no text, a link, a hidden file.
    pub passed_over: usize,
}

fn mtime_ms(meta: &fs::Metadata) -> i64 {
    let at = meta.modified().unwrap_or(UNIX_EPOCH);
    match at.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_millis()).unwrap_or(i64::MAX),
        Err(before) => -i64::try_from(before.duration().as_millis()).unwrap_or(i64::MAX),
    }
}

/// The files of the folder that are of the profile, by their size and time. No file is opened. A link is never
/// followed (it could lead out of the folder), and a name with a `\` or a control character is passed over.
#[must_use]
pub fn scan(root: &Path, profile: &Profile) -> Scan {
    let mut scan = Scan {
        complete: true,
        ..Scan::default()
    };
    let mut folders = vec![(root.to_path_buf(), String::new(), 0usize)];
    while let Some((folder, prefix, depth)) = folders.pop() {
        let Ok(entries) = fs::read_dir(&folder) else {
            scan.complete = false;
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                scan.complete = false;
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                scan.complete = false;
                continue;
            };
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                scan.passed_over += 1;
                continue;
            };
            if name.starts_with('.') || kind.is_symlink() {
                scan.passed_over += usize::from(kind.is_symlink());
                continue;
            }
            let id = format!("{prefix}{name}");
            if kind.is_dir() {
                if profile.recursive && depth + 1 < DEPTH_CEILING {
                    folders.push((entry.path(), format!("{id}/"), depth + 1));
                }
                continue;
            }
            let end = name
                .rsplit_once('.')
                .map_or("", |(_, end)| end)
                .to_ascii_lowercase();
            if !kind.is_file() || !profile.extensions.contains(&end.as_str()) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                scan.complete = false;
                continue;
            };
            let mtime_ms = mtime_ms(&meta);
            if profile
                .written_since_ms
                .is_some_and(|since| mtime_ms < since)
            {
                continue;
            }
            if meta.len() > profile.file_bytes || route::not_a_relative_id(&id).is_some() {
                scan.passed_over += 1;
                continue;
            }
            if scan.files.len() >= FILES_CEILING {
                // More files than one watcher carries: what is not seen is not called gone.
                scan.complete = false;
                continue;
            }
            scan.files.insert(
                id,
                Found {
                    len: meta.len(),
                    mtime_ms,
                    path: entry.path(),
                },
            );
        }
    }
    scan
}

/// The pages a page links with a Markdown link to a `.md` file (`](page.md)`, `](page.md#part)`): the mirror's
/// own reading. A target with a blank in it, or that is an address, is no page of the folder.
#[must_use]
pub fn page_links(text: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("](") {
        rest = &rest[at + 2..];
        let Some(end) = rest.find(')') else { break };
        let target = rest[..end].split('#').next().unwrap_or("");
        if target.ends_with(".md")
            && !target.contains(char::is_whitespace)
            && !target.contains("://")
            && !links.iter().any(|link| link == target)
        {
            links.push(target.to_owned());
        }
        rest = &rest[end..];
    }
    links
}

/// A link of the page `from`, as the id of the page it names inside the folder. `None` for one that leaves it.
fn linked_id(from: &str, target: &str) -> Option<String> {
    let folder = from.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The hub each page hangs under: the first hub or index page, in the order of their ids, that links it. A hub
/// is not hung under itself.
fn hubs_of(files: &BTreeMap<String, Kept>) -> BTreeMap<String, String> {
    let mut under = BTreeMap::new();
    for (hub, kept) in files {
        for target in kept.links.iter().flatten() {
            if let Some(page) =
                linked_id(hub, target).filter(|page| page != hub && files.contains_key(page))
            {
                under
                    .entry(page)
                    .or_insert_with(|| route::file_stem(hub).to_owned());
            }
        }
    }
    under
}

/// What a tick made of one scan: the deltas to send, in order, and the state once the vault took them all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub deltas: Vec<FolderDelta>,
    /// The state after each delta of `deltas`, and after none where there is none to send.
    pub states: Vec<State>,
    /// Files written too lately: the next tick reads them.
    pub waiting: usize,
    /// Files that could not be read: the scan is not complete for them, and nothing is named gone.
    pub unread: usize,
}

fn kept_of(found: &Found, bytes: &[u8], profile: &Profile, id: &str) -> Kept {
    // A hub's links are read by the host, which alone sees the folder whole. What kind a page is, is the rule
    // set's to say: the same table the vault routes by.
    let links = profile.hub_links.then(|| {
        let text = String::from_utf8_lossy(bytes);
        let (yaml, body) = split_frontmatter(&text);
        let stated = yaml.and_then(frontmatter).and_then(|front| front.label);
        let kind = route::memory_mirror()
            .route(&Routed {
                own_id: id,
                text: "",
                stated_type: stated.as_deref(),
                tags: &[],
            })
            .kind;
        matches!(kind.as_deref(), Some("hub" | "index")).then(|| page_links(body))
    });
    Kept {
        len: found.len,
        mtime_ms: found.mtime_ms,
        sha256: core_base::hex::encode(&sha256(bytes)),
        tags: Vec::new(),
        links: links.flatten(),
        sent: true,
    }
}

/// The deltas one scan makes, with the state before it. `verify` hashes every file again, whatever its size and
/// time say. `read` reads a file of the scan (the watcher's: the file; a proof's: what it likes).
pub fn plan(
    watch: &Watch,
    scan: &Scan,
    state: &State,
    now_ms: i64,
    verify: bool,
    read: &dyn Fn(&Path) -> io::Result<Vec<u8>>,
) -> Plan {
    let profile = &watch.profile;
    let debounce = i64::try_from(profile.debounce.as_millis()).unwrap_or(i64::MAX);
    let mut plan = Plan::default();
    let mut next = state.clone();
    let mut bytes_of: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut complete = scan.complete;
    // First what each file is now: a file whose size and time stand is not read.
    for (id, found) in &scan.files {
        let before = state.files.get(id);
        let same =
            before.is_some_and(|kept| kept.len == found.len && kept.mtime_ms == found.mtime_ms);
        if same && !verify {
            continue;
        }
        // (A time ahead of this machine's clock says nothing of when the file was written: it is read.)
        if !same && (0..debounce).contains(&now_ms.saturating_sub(found.mtime_ms)) {
            plan.waiting += 1;
            // The file's last state stands until it is quiet (a new file is not yet of the folder).
            continue;
        }
        let Ok(bytes) = read(&found.path) else {
            plan.unread += 1;
            complete = false;
            continue;
        };
        let mut kept = kept_of(found, &bytes, profile, id);
        if let Some(before) = before {
            kept.tags.clone_from(&before.tags);
            kept.sent = before.sent && before.sha256 == kept.sha256;
        } else {
            kept.sent = false;
        }
        if !kept.sent {
            bytes_of.insert(id.clone(), bytes);
        }
        next.files.insert(id.clone(), kept);
    }
    // A file the scan no longer found is gone, when the scan saw the whole folder.
    let gone: Vec<String> = state
        .files
        .keys()
        .filter(|id| !scan.files.contains_key(*id))
        .cloned()
        .collect();
    if complete {
        for id in &gone {
            next.files.remove(id);
        }
    }
    // The hub each page hangs under, from the links as they are now: a page whose hub changed is sent again.
    let under = if profile.hub_links {
        hubs_of(&next.files)
    } else {
        BTreeMap::new()
    };
    let ids: Vec<String> = next.files.keys().cloned().collect();
    for id in &ids {
        let tags: Vec<String> = under
            .get(id)
            .map(|hub| format!("hub:{hub}"))
            .into_iter()
            .collect();
        let kept = next.files.get_mut(id).expect("an id of the map");
        if kept.tags != tags {
            kept.tags = tags;
            kept.sent = false;
        }
    }
    // Of the rolling drafts of one page, only the highest in the folder is sent: the vault keeps that one.
    let drafts = profile
        .preset
        .map(|preset| route::preset(preset).drafts)
        .unwrap_or_default();
    let mut highest: BTreeMap<String, (u32, String)> = BTreeMap::new();
    for id in next.files.keys() {
        if let Some((family, number)) = route::draft_of(&drafts, id) {
            let top = highest.entry(family).or_insert((number, id.clone()));
            if number > top.0 {
                *top = (number, id.clone());
            }
        }
    }
    // The draft the vault holds left the folder: the highest one left is sent with the word that it is gone, and
    // takes its place.
    if complete {
        for id in &gone {
            let Some((family, number)) = route::draft_of(&drafts, id) else {
                continue;
            };
            if let Some((top, top_id)) = highest.get(&family) {
                if number > *top {
                    if let Some(kept) = next.files.get_mut(top_id) {
                        kept.sent = false;
                    }
                }
            }
        }
    }
    let lower: BTreeSet<&String> = next
        .files
        .keys()
        .filter(|id| {
            route::draft_of(&drafts, id)
                .is_some_and(|(family, _)| highest.get(&family).is_some_and(|top| &top.1 != *id))
        })
        .collect();
    let to_send: Vec<String> = next
        .files
        .iter()
        .filter(|(id, kept)| !kept.sent && !lower.contains(id))
        .map(|(id, _)| id.clone())
        .collect();
    // The deltas: the files in the order of their ids, cut by count and by bytes; what is gone rides in the last,
    // but for a draft whose page is sent: that rides WITH the page's draft. A replacement that went ahead of the word
    // that the standing draft is gone is a lower draft the vault passes over, and the word alone then takes the page.
    // A name that is gone stays in the state until the state after the delta that says so: a stop before that delta
    // leaves it to be said again.
    let mut items: Vec<FolderItem> = Vec::new();
    let mut sending = state.clone();
    let mut unsaid = if complete { gone } else { Vec::new() };
    let mut deleted: Vec<String> = Vec::new();
    let family = |id: &str| route::draft_of(&drafts, id).map(|(family, _)| family);
    let mut weight = 0usize;
    let close =
        |items: &mut Vec<FolderItem>, deleted: Vec<String>, sending: &State, plan: &mut Plan| {
            plan.deltas.push(FolderDelta {
                source: watch.source,
                items: std::mem::take(items),
                deleted,
                complete,
            });
            plan.states.push(sending.clone());
        };
    // What was only looked at (a time that moved over the same bytes, a lower draft) is kept with the first state.
    for (id, kept) in &next.files {
        if kept.sent || lower.contains(id) {
            sending.files.insert(id.clone(), kept.clone());
        }
    }
    for id in to_send {
        let kept = next.files[&id].clone();
        let bytes = match bytes_of.remove(&id) {
            Some(bytes) => bytes,
            // Sent again for its tags or as the draft that stands now: its bytes are read for the delta.
            None => match scan.files.get(&id).map(|found| read(&found.path)) {
                Some(Ok(bytes)) if core_base::hex::encode(&sha256(&bytes)) == kept.sha256 => bytes,
                _ => {
                    plan.unread += 1;
                    // Its page's drafts that are gone are not said gone without it: the next tick says both.
                    if let Some(page) = family(&id) {
                        unsaid.retain(|gone| family(gone).as_ref() != Some(&page));
                    }
                    continue;
                }
            },
        };
        if !items.is_empty() && (items.len() >= DELTA_FILES || weight + bytes.len() > DELTA_BYTES) {
            close(
                &mut items,
                std::mem::take(&mut deleted),
                &sending,
                &mut plan,
            );
            weight = 0;
        }
        weight += bytes.len();
        let mut sha = [0u8; 32];
        sha.copy_from_slice(&sha256(&bytes));
        items.push(FolderItem {
            id: id.clone(),
            sha256: sha,
            bytes,
            mtime_ms: kept.mtime_ms,
            tags: kept.tags.clone(),
        });
        if let Some(page) = family(&id) {
            let (with_it, rest) = unsaid
                .into_iter()
                .partition(|gone| family(gone).as_ref() == Some(&page));
            unsaid = rest;
            for gone in &with_it {
                sending.files.remove(gone);
            }
            deleted.extend::<Vec<String>>(with_it);
        }
        sending.files.insert(id, Kept { sent: true, ..kept });
    }
    for gone in &unsaid {
        sending.files.remove(gone);
    }
    deleted.append(&mut unsaid);
    if verify && complete && plan.unread == 0 {
        sending.verified_ms = now_ms;
    }
    if !items.is_empty() || !deleted.is_empty() {
        close(&mut items, deleted, &sending, &mut plan);
    } else if sending != *state {
        plan.states.push(sending);
    }
    plan
}

/// What one tick did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticked {
    /// The off file stands: nothing was read.
    pub off: bool,
    /// Another watcher holds the lock of this state: nothing was read.
    pub busy: bool,
    pub deltas: usize,
    pub files_sent: usize,
    pub gone_sent: usize,
    pub landed: u32,
    pub superseded: u32,
    pub retracted: u32,
    pub known: u32,
    pub left_out: u32,
    pub waiting: usize,
    pub unread: usize,
    pub complete: bool,
    /// A delta the vault did not take: the ones before it stand, and the next tick sends the rest.
    pub refused: Option<String>,
}

/// One tick: the folder scanned, and the deltas it makes sent in order, the state written after each one the
/// vault took.
///
/// # Errors
/// The state or its lock cannot be written.
pub fn tick(watch: &Watch, sink: &mut dyn Sink, now_ms: i64) -> io::Result<Ticked> {
    let mut ticked = Ticked::default();
    if watch.off_file.exists() {
        ticked.off = true;
        return Ok(ticked);
    }
    if let Some(folder) = watch
        .state
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        fs::create_dir_all(folder)?;
    }
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(beside(&watch.state, "lock"))?;
    if lock.try_lock().is_err() {
        ticked.busy = true;
        return Ok(ticked);
    }
    let _held = Held(lock);
    let state = State::load(&watch.state, watch.source);
    let cadence = i64::try_from(watch.profile.cadence.as_millis()).unwrap_or(i64::MAX);
    let verify = now_ms.saturating_sub(state.verified_ms) >= cadence;
    let scan = scan(&watch.root, &watch.profile);
    let plan = plan(watch, &scan, &state, now_ms, verify, &|path| {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(watch.profile.file_bytes + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > watch.profile.file_bytes {
            return Err(io::Error::other("the file grew past its bound"));
        }
        Ok(bytes)
    });
    ticked.complete = scan.complete && plan.unread == 0;
    (ticked.waiting, ticked.unread) = (plan.waiting, plan.unread);
    for (n, delta) in plan.deltas.iter().enumerate() {
        ticked.deltas += 1;
        ticked.files_sent += delta.items.len();
        ticked.gone_sent += delta.deleted.len();
        if watch.dry_run {
            continue;
        }
        match sink.send(delta) {
            Ok(ran) => {
                ticked.landed += ran.counts.landed;
                ticked.superseded += ran.counts.superseded;
                ticked.retracted += ran.counts.retracted;
                ticked.known += ran.counts.known;
                ticked.left_out += ran.counts.left_out;
                plan.states[n].save(&watch.state)?;
            }
            Err(why) => {
                ticked.refused = Some(why);
                return Ok(ticked);
            }
        }
    }
    // A tick that sent nothing may still have learned a file's new time, or verified the folder.
    if !watch.dry_run && plan.deltas.is_empty() {
        if let Some(last) = plan.states.last() {
            last.save(&watch.state)?;
        }
    }
    Ok(ticked)
}

/// The lock of a state, let go by any end of its tick. Unlocked, not only closed: a child this process starts
/// meanwhile holds a copy of the handle for a moment, and the next tick would find the lock taken.
struct Held(File);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// The watcher's loop: a tick, then the profile's poll, until `stop` is set. `each` is told what every tick did.
///
/// # Errors
/// The state or its lock cannot be written.
pub fn run(
    watch: &Watch,
    sink: &mut dyn Sink,
    stop: &AtomicBool,
    each: &mut dyn FnMut(&Ticked),
) -> io::Result<()> {
    while !stop.load(Ordering::Relaxed) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
            });
        each(&tick(watch, sink, now)?);
        let mut left = watch.profile.poll;
        while !left.is_zero() && !stop.load(Ordering::Relaxed) {
            let step = left.min(Duration::from_millis(200));
            std::thread::sleep(step);
            left -= step;
        }
    }
    Ok(())
}

/// The unit that runs a watcher under systemd. `conflicts` are the units it never runs beside: those of a program
/// that feeds the same folder, named by the caller. `exec` is the command that runs [`run`] for this watch; the
/// off file stops the unit from starting and each tick from reading. The unit names the command, the off file and
/// those units, nothing else of the machine. Refused for an off file whose path no line of a unit can hold.
pub fn systemd_unit(watch: &Watch, exec: &[String], conflicts: &[&str]) -> Result<String, String> {
    // A condition is read raw to the end of its line: quotes and escapes would be letters of the path, `%` alone is
    // systemd's own there.
    let off = watch.off_file.display().to_string();
    if off.chars().any(char::is_control) || off.ends_with('\\') || off.trim() != off {
        return Err(format!("no unit can name this off file: {off:?}"));
    }
    let quoted = |text: &str| {
        if !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_./=:@".contains(c))
        {
            text.to_owned()
        } else {
            let mut out = String::from("\"");
            for c in text.chars() {
                match c {
                    '\\' | '"' => out.extend(['\\', c]),
                    // `%` and `$` are systemd's own in a command line: doubled, each is itself.
                    '%' | '$' => out.extend([c, c]),
                    // A raw line break would end the setting in the middle of its word.
                    c if c.is_ascii_control() => out.push_str(&format!("\\x{:02x}", c as u32)),
                    c => out.push(c),
                }
            }
            out.push('"');
            out
        }
    };
    let conflicts = if conflicts.is_empty() {
        String::new()
    } else {
        format!("Conflicts={}\n", conflicts.join(" "))
    };
    Ok(format!(
        "[Unit]\n\
         Description=Oneiron corpus watch ({name}): a folder mirrored into the vault by folder deltas\n\
         {conflicts}\
         ConditionPathExists=!{off}\n\
         \n\
         [Service]\n\
         Type=simple\n\
         ExecStart={exec}\n\
         Restart=on-failure\n\
         RestartSec=15\n\
         NoNewPrivileges=yes\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        name = watch.profile.name,
        off = off.replace('%', "%%"),
        exec = exec
            .iter()
            .map(|part| quoted(part))
            .collect::<Vec<_>>()
            .join(" "),
    ))
}

/// The units a shipped profile's own unit conflicts with: none. Which units feed a folder on a machine is that
/// machine's to say, so a caller that stands in for one names it to [`systemd_unit`].
#[must_use]
pub fn replaced_units(_profile: &Profile) -> &'static [&'static str] {
    &[]
}

#[cfg(test)]
mod tests {
    use super::*;
    use pack_source_import::forms::{Counts, NotLanded, RetractMode};
    use std::sync::atomic::AtomicU32;

    static FOLDERS: AtomicU32 = AtomicU32::new(0);

    /// A folder of this proof's own, gone when the proof ends.
    struct Desk(PathBuf);

    impl Desk {
        fn new() -> Desk {
            let n = FOLDERS.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("corpus-watch-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(path.join("folder")).unwrap();
            Desk(path)
        }

        fn watch(&self, profile: Profile) -> Watch {
            Watch {
                profile,
                root: self.0.join("folder"),
                source: Id::of(
                    core_base::fingerprint::Purpose::new("corpus_watch.tests"),
                    &[b"source"],
                ),
                state: self.0.join("state/watch.json"),
                off_file: self.0.join("off"),
                dry_run: false,
            }
        }

        /// A file of the folder, written `age_s` seconds before `NOW`.
        fn write(&self, id: &str, text: &str, age_s: u64) {
            let path = self.0.join("folder").join(id);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            let at = UNIX_EPOCH + Duration::from_millis(NOW as u64) - Duration::from_secs(age_s);
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(at)
                .unwrap();
        }

        fn remove(&self, id: &str) {
            fs::remove_file(self.0.join("folder").join(id)).unwrap();
        }
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// After the delta ingest's cut-over, so that its profile reads the proof's files.
    const NOW: i64 = DELTA_WRITTEN_SINCE_MS + 86_400_000;

    /// A vault that takes every delta and keeps it.
    #[derive(Default)]
    struct Taken(Vec<FolderDelta>);

    impl Sink for Taken {
        fn send(&mut self, delta: &FolderDelta) -> Result<Ran, String> {
            self.0.push(delta.clone());
            Ok(Ran {
                batch: delta.source,
                source: delta.source,
                counts: Counts {
                    seen: delta.items.len() as u32,
                    landed: delta.items.len() as u32,
                    retracted: delta.deleted.len() as u32,
                    ..Counts::default()
                },
                left_out: Vec::new(),
                complete: delta.complete,
                upload_kept: false,
                not_landed: NotLanded::default(),
                upload_erased_with: 0,
                upload_lost: false,
                grown: 0,
            })
        }
    }

    fn ids(delta: &FolderDelta) -> Vec<&str> {
        delta.items.iter().map(|item| item.id.as_str()).collect()
    }

    fn plain() -> Profile {
        Profile {
            name: "plain",
            preset: None,
            hub_links: false,
            ..memory_mirror()
        }
    }

    #[test]
    fn a_folder_is_sent_once_then_only_what_changed_and_what_is_gone() {
        let desk = Desk::new();
        let watch = desk.watch(plain());
        desk.write(
            "alder.md",
            "# Alder\n\nThe alder leans over the weir.\n",
            60,
        );
        desk.write(
            "birch.md",
            "# Birch\n\nThe birch was felled in March.\n",
            60,
        );
        desk.write("notes.txt", "not a page of this profile", 60);
        desk.write(".hidden.md", "a hidden file", 60);
        let mut vault = Taken::default();

        // Add: both pages, whole, each under its id inside the folder and its SHA-256.
        let first = tick(&watch, &mut vault, NOW).unwrap();
        assert_eq!(
            (
                first.deltas,
                first.files_sent,
                first.gone_sent,
                first.landed
            ),
            (1, 2, 0, 2)
        );
        assert!(first.complete);
        assert_eq!(ids(&vault.0[0]), ["alder.md", "birch.md"]);
        assert!(vault.0[0].complete && vault.0[0].deleted.is_empty());
        let alder = &vault.0[0].items[0];
        assert_eq!(
            alder.sha256,
            sha256(b"# Alder\n\nThe alder leans over the weir.\n")
        );
        assert_eq!(alder.bytes, b"# Alder\n\nThe alder leans over the weir.\n");

        // Unchanged: nothing is read and nothing is sent, on the next tick and after a restart (the state is a file).
        let second = tick(&watch, &mut vault, NOW + 1_000).unwrap();
        assert_eq!((second.deltas, second.files_sent), (0, 0));
        assert_eq!(vault.0.len(), 1);
        // A file touched with the same bytes is looked at and not sent.
        desk.write(
            "birch.md",
            "# Birch\n\nThe birch was felled in March.\n",
            30,
        );
        assert_eq!(tick(&watch, &mut vault, NOW + 2_000).unwrap().deltas, 0);

        // Edit: the one page that changed (the vault supersedes it).
        desk.write("alder.md", "# Alder\n\nThe alder fell into the weir.\n", 20);
        let third = tick(&watch, &mut vault, NOW + 3_000).unwrap();
        assert_eq!((third.deltas, third.files_sent), (1, 1));
        assert_eq!(ids(&vault.0[1]), ["alder.md"]);

        // Delete: the id alone, in a complete delta (what the vault does with it is the source's way: see below).
        desk.remove("birch.md");
        let fourth = tick(&watch, &mut vault, NOW + 4_000).unwrap();
        assert_eq!(
            (fourth.files_sent, fourth.gone_sent, fourth.retracted),
            (0, 1, 1)
        );
        assert_eq!(vault.0[2].deleted, ["birch.md"]);
        assert!(vault.0[2].complete && vault.0[2].items.is_empty());
        assert_eq!(
            tick(&watch, &mut vault, NOW + 5_000).unwrap().deltas,
            0,
            "gone is said once"
        );

        // Every file is hashed again at the profile's cadence: an edit that kept the size and the time is found.
        let path = desk.0.join("folder/alder.md");
        let at = fs::metadata(&path).unwrap().modified().unwrap();
        fs::write(&path, "# Alder\n\nThe alder FELL into the weir.\n").unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(at)
            .unwrap();
        assert_eq!(
            tick(&watch, &mut vault, NOW + 6_000).unwrap().deltas,
            0,
            "not seen by size and time"
        );
        let later = NOW + 6_000 + i64::try_from(watch.profile.cadence.as_millis()).unwrap();
        assert_eq!(tick(&watch, &mut vault, later).unwrap().files_sent, 1);
    }

    #[test]
    fn what_a_missing_page_does_is_the_sources_way_keep_for_the_mirrors_and_archive_without_a_rule_set()
     {
        // The watcher says a page is gone the same way for every folder. The source it attached decides: the two
        // mirrors' rule sets keep the page readable, a folder with no rule set has it archived.
        for (profile, mode) in [
            (memory_mirror(), Some(RetractMode::Keep)),
            (delta_ingest(), Some(RetractMode::Keep)),
            (plain(), None),
        ] {
            let attach = attach_args(&profile);
            let preset = match attach.adapter {
                Adapter::Routed {
                    format: Format::FolderDelta,
                    route,
                } => route.preset,
                Adapter::Shipped(Format::FolderDelta) => None,
                other => panic!("a watched folder is attached as a folder of deltas: {other:?}"),
            };
            assert!(
                attach.standing,
                "a source that is not standing retracts nothing"
            );
            assert_eq!(preset, profile.preset);
            assert_eq!(
                preset.map(|preset| route::preset(preset).retract_mode),
                mode,
                "{}",
                profile.name
            );
        }
        assert_eq!(RetractMode::default(), RetractMode::Archive);
        assert_eq!(profile("memory-mirror"), Some(memory_mirror()));
        assert_eq!(profile("delta-ingest"), Some(delta_ingest()));
        assert_eq!(profile("other"), None);
    }

    #[test]
    fn a_file_still_being_written_waits_and_a_folder_not_read_whole_names_nothing_gone() {
        let desk = Desk::new();
        let watch = desk.watch(plain());
        desk.write("alder.md", "# Alder\n", 60);
        desk.write("fresh.md", "# Fresh\n", 0);
        let mut vault = Taken::default();
        let first = tick(&watch, &mut vault, NOW).unwrap();
        assert_eq!(
            (first.files_sent, first.waiting),
            (1, 1),
            "a file written this second waits"
        );
        let second = tick(&watch, &mut vault, NOW + 10_000).unwrap();
        assert_eq!((second.files_sent, second.waiting), (1, 0));
        assert_eq!(ids(&vault.0[1]), ["fresh.md"]);

        // A file that cannot be read: the scan is not whole, so the page that left is NOT named gone.
        desk.remove("alder.md");
        desk.write("torn.md", "# Torn\n", 60);
        let state = State::load(&watch.state, watch.source);
        let scanned = scan(&watch.root, &watch.profile);
        let unreadable = plan(&watch, &scanned, &state, NOW + 20_000, false, &|_| {
            Err(io::Error::other("torn"))
        });
        assert_eq!(unreadable.unread, 1);
        assert!(
            unreadable.deltas.is_empty(),
            "nothing to send, and nothing named gone: {:?}",
            unreadable.deltas
        );
        assert!(
            unreadable
                .states
                .iter()
                .all(|state| state.files.contains_key("alder.md"))
        );
        // A folder that cannot be listed is not an empty folder.
        let nowhere = Watch {
            root: desk.0.join("no-such-folder"),
            ..watch.clone()
        };
        let missing = scan(&nowhere.root, &nowhere.profile);
        assert!(!missing.complete && missing.files.is_empty());
        let none = plan(&nowhere, &missing, &state, NOW + 20_000, false, &|path| {
            fs::read(path)
        });
        assert!(
            none.deltas.is_empty(),
            "a folder that is not there retracts nothing"
        );
        // Read whole again, the page is named gone.
        let third = tick(&watch, &mut vault, NOW + 30_000).unwrap();
        assert_eq!((third.files_sent, third.gone_sent), (1, 1));
    }

    #[test]
    fn of_the_rolling_drafts_of_a_page_the_highest_in_the_folder_is_sent() {
        let desk = Desk::new();
        let watch = desk.watch(delta_ingest());
        for n in [1, 3] {
            desk.write(
                &format!("research-brief-benchmark-hits-DRAFT-00{n}.md"),
                &format!("# Benchmark hits\n\nDraft {n}.\n"),
                60,
            );
        }
        desk.write("S042-proof-search-report-v1.md", "# Proof search\n", 60);
        desk.write("B-20261201-RECORD.json", "{\"stage\":\"seed\"}", 60);
        desk.write("old-study.md", "# Before the cut-over\n", 40 * 86_400);
        let mut vault = Taken::default();
        let first = tick(&watch, &mut vault, NOW).unwrap();
        assert_eq!(first.files_sent, 3);
        assert_eq!(
            ids(&vault.0[0]),
            [
                "B-20261201-RECORD.json",
                "S042-proof-search-report-v1.md",
                "research-brief-benchmark-hits-DRAFT-003.md"
            ],
            "the higher draft alone, and no file from before the cut-over"
        );
        // A lower draft that arrives later is seen and not sent; a higher one is sent (it supersedes in the vault).
        desk.write(
            "research-brief-benchmark-hits-DRAFT-002.md",
            "# Benchmark hits\n\nDraft 2.\n",
            30,
        );
        assert_eq!(tick(&watch, &mut vault, NOW + 1_000).unwrap().deltas, 0);
        desk.write(
            "research-brief-benchmark-hits-DRAFT-004.md",
            "# Benchmark hits\n\nDraft 4.\n",
            20,
        );
        assert_eq!(tick(&watch, &mut vault, NOW + 2_000).unwrap().files_sent, 1);
        assert_eq!(
            ids(&vault.0[1]),
            ["research-brief-benchmark-hits-DRAFT-004.md"]
        );
        // The draft that stands leaves the folder: it is named gone, and the highest left is sent with it.
        desk.remove("research-brief-benchmark-hits-DRAFT-004.md");
        let fell = tick(&watch, &mut vault, NOW + 3_000).unwrap();
        assert_eq!((fell.files_sent, fell.gone_sent), (1, 1));
        assert_eq!(
            ids(&vault.0[2]),
            ["research-brief-benchmark-hits-DRAFT-003.md"]
        );
        assert_eq!(
            vault.0[2].deleted,
            ["research-brief-benchmark-hits-DRAFT-004.md"]
        );
    }

    #[test]
    fn a_page_is_tagged_by_the_hub_that_links_it_and_sent_again_when_its_hub_changes() {
        let desk = Desk::new();
        let watch = desk.watch(memory_mirror());
        desk.write(
            "MEMORY.md",
            "# Index\n\n- [Hardware](hardware.md)\n- [Lost](not-there.md)\n",
            60,
        );
        desk.write(
            "hardware.md",
            concat!(
                "---\ntype: hub\n---\n",
                "- [Rack fans](rack-fans.md#curve)\n- [web](https://example.com/a.md)\n",
            ),
            60,
        );
        desk.write(
            "cooling.md",
            "---\ntype: hub\n---\nNothing linked yet.\n",
            60,
        );
        desk.write(
            "rack-fans.md",
            "---\ntype: fact\n---\nForty percent. See [hub](hardware.md).\n",
            60,
        );
        let mut vault = Taken::default();
        tick(&watch, &mut vault, NOW).unwrap();
        let tags: BTreeMap<&str, &[String]> = vault.0[0]
            .items
            .iter()
            .map(|item| (item.id.as_str(), item.tags.as_slice()))
            .collect();
        assert_eq!(
            tags["rack-fans.md"],
            ["hub:hardware"],
            "the hub that links it"
        );
        assert_eq!(
            tags["hardware.md"],
            ["hub:MEMORY"],
            "the index links the hub"
        );
        assert!(tags["MEMORY.md"].is_empty() && tags["cooling.md"].is_empty());
        assert_eq!(
            page_links("[a](one.md) [b](two.md#x) [c](three.txt) [d](sp ace.md) [e](one.md)"),
            ["one.md", "two.md"]
        );

        // Another hub, earlier in the order of ids, takes the page: the page is sent again, its bytes unchanged.
        desk.write(
            "cooling.md",
            "---\ntype: hub\n---\n- [Rack fans](rack-fans.md)\n",
            30,
        );
        let moved = tick(&watch, &mut vault, NOW + 1_000).unwrap();
        assert_eq!(moved.files_sent, 2);
        let again: BTreeMap<&str, &[String]> = vault.0[1]
            .items
            .iter()
            .map(|item| (item.id.as_str(), item.tags.as_slice()))
            .collect();
        assert_eq!(again["rack-fans.md"], ["hub:cooling"]);
        assert!(again.contains_key("cooling.md"));
        assert_eq!(tick(&watch, &mut vault, NOW + 2_000).unwrap().deltas, 0);
    }

    #[test]
    fn no_delta_and_no_line_of_the_state_holds_a_path_of_the_machine() {
        let desk = Desk::new();
        let watch = Watch {
            profile: Profile {
                recursive: true,
                ..plain()
            },
            ..desk.watch(plain())
        };
        desk.write("alder.md", "# Alder\n", 60);
        desk.write("deep/er/birch.md", "# Birch\n", 60);
        std::os::unix::fs::symlink("/etc/hostname", watch.root.join("link.md")).unwrap();
        std::os::unix::fs::symlink("/etc", watch.root.join("linked-folder")).unwrap();
        let mut vault = Taken::default();
        let ticked = tick(&watch, &mut vault, NOW).unwrap();
        assert_eq!(
            ticked.files_sent, 2,
            "a link is never followed out of the folder"
        );
        let root = watch.root.display().to_string();
        let home = desk.0.display().to_string();
        for delta in &vault.0 {
            assert_eq!(ids(delta), ["alder.md", "deep/er/birch.md"]);
            for id in ids(delta) {
                assert_eq!(route::not_a_relative_id(id), None);
                assert!(!Path::new(id).is_absolute());
            }
            let sent = serde_json::to_string(delta).unwrap();
            assert!(!sent.contains(&root) && !sent.contains(&home) && !sent.contains("/tmp"));
        }
        let kept = fs::read_to_string(&watch.state).unwrap();
        assert!(
            !kept.contains(&root) && !kept.contains(&home) && !kept.contains("/tmp"),
            "{kept}"
        );
        assert!(kept.contains("\"deep/er/birch.md\""));
        // The unit names its command (the caller's) and the off file, and not the folder.
        let unit = systemd_unit(
            &watch,
            &["/usr/bin/oneiron".to_owned(), "corpus watch".to_owned()],
            &["legacy-mirror.service", "legacy-mirror.timer"],
        )
        .unwrap();
        assert!(unit.contains("ExecStart=/usr/bin/oneiron \"corpus watch\"\n"));
        assert!(unit.contains("\nConflicts=legacy-mirror.service legacy-mirror.timer\n"));
        assert!(unit.contains(&format!(
            "ConditionPathExists=!{}\n",
            watch.off_file.display()
        )));
        assert!(unit.contains("Restart=on-failure\n") && !unit.contains(&root));
        // A shipped profile names no unit of a machine, so its unit has no such line.
        for profile in [memory_mirror(), delta_ingest()] {
            let alone = systemd_unit(
                &watch,
                &["/usr/bin/oneiron".to_owned()],
                replaced_units(&profile),
            )
            .unwrap();
            assert!(!alone.contains("Conflicts="), "{alone}");
        }
    }

    #[test]
    fn every_word_of_a_unit_stays_on_its_own_line() {
        let desk = Desk::new();
        let mut watch = desk.watch(plain());
        watch.off_file = "/srv/a folder/100% off".into();
        let place = "{\n\t\"world\": \"$w\",\r\n \"path\": \"a\\b\"\n}".to_owned();
        let unit = systemd_unit(
            &watch,
            &["/bin/true".to_owned(), "--place".to_owned(), place],
            &[],
        )
        .unwrap();
        assert!(
            unit.contains("\nConditionPathExists=!/srv/a folder/100%% off\n"),
            "{unit}"
        );
        let exec = concat!(
            r#"ExecStart=/bin/true --place "{\x0a\x09\"world\": \"$$w\","#,
            r#"\x0d\x0a \"path\": \"a\\b\"\x0a}""#,
        );
        assert!(unit.lines().any(|line| line == exec), "{unit}");
        // systemd's own reading of it, where this machine has systemd. Its runtime folder is the desk: the one of a
        // session (/run/user/<uid>) is not on every machine, and without one it ends before it reads the unit.
        let file = desk.0.join("corpus-watch-proof.service");
        fs::write(&file, &unit).unwrap();
        let verified = std::process::Command::new("systemd-analyze")
            .args(["--user", "verify"])
            .arg(&file)
            .env("XDG_RUNTIME_DIR", &desk.0)
            .output();
        if let Ok(out) = verified {
            let said = String::from_utf8_lossy(&out.stderr).into_owned();
            assert!(
                out.status.success() && !said.contains("corpus-watch-proof.service:"),
                "{said}"
            );
        }
        for bad in ["/srv/off\nExecStart=/bin/false", "/srv/off\\", "/srv/off "] {
            watch.off_file = bad.into();
            assert!(
                systemd_unit(&watch, &["/bin/true".to_owned()], &[]).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn the_off_file_a_dry_run_and_a_second_watcher_send_nothing_and_a_refused_delta_is_sent_again()
    {
        let desk = Desk::new();
        let watch = desk.watch(plain());
        desk.write("alder.md", "# Alder\n", 60);
        let mut vault = Taken::default();

        fs::write(&watch.off_file, "").unwrap();
        let off = tick(&watch, &mut vault, NOW).unwrap();
        assert!(off.off && vault.0.is_empty() && !watch.state.exists());
        fs::remove_file(&watch.off_file).unwrap();

        let dry = Watch {
            dry_run: true,
            ..watch.clone()
        };
        let would = tick(&dry, &mut vault, NOW).unwrap();
        assert_eq!((would.deltas, would.files_sent), (1, 1));
        assert!(
            vault.0.is_empty() && !watch.state.exists(),
            "a dry run sends nothing and keeps nothing"
        );

        // One watcher for each state: while the lock is held, a tick reads nothing.
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(beside(&watch.state, "lock"))
            .unwrap();
        lock.lock().unwrap();
        assert!(tick(&watch, &mut vault, NOW).unwrap().busy && vault.0.is_empty());
        lock.unlock().unwrap();

        // A delta the vault does not take leaves the state as it was: the same file is sent on the next tick.
        let mut refusing =
            |_: &FolderDelta| Err::<Ran, String>("import.not_the_importers".to_owned());
        let refused = tick(&watch, &mut refusing, NOW).unwrap();
        assert_eq!(refused.refused.as_deref(), Some("import.not_the_importers"));
        assert!(State::load(&watch.state, watch.source).files.is_empty());
        assert_eq!(tick(&watch, &mut vault, NOW).unwrap().files_sent, 1);
        // A state of another source is not used: everything is sent again to the new one.
        let other = Watch {
            source: Id::of(
                core_base::fingerprint::Purpose::new("corpus_watch.tests"),
                &[b"another"],
            ),
            ..watch.clone()
        };
        assert_eq!(tick(&other, &mut vault, NOW).unwrap().files_sent, 1);
        assert_eq!(vault.0[1].source, other.source);
    }

    #[test]
    fn a_folder_read_for_the_first_time_goes_in_as_several_deltas_and_the_state_follows_each() {
        let desk = Desk::new();
        let watch = desk.watch(plain());
        let page = "word ".repeat(DELTA_BYTES / 5 / 2);
        for n in 0..5 {
            desk.write(
                &format!("page-{n}.md"),
                &format!("# Page {n}\n\n{page}"),
                60,
            );
        }
        // The vault takes the first delta and refuses the second: the first one's files are kept as sent.
        let mut taken = Vec::new();
        let mut once = |delta: &FolderDelta| {
            if taken.is_empty() {
                taken.push(delta.clone());
                Taken::default().send(delta)
            } else {
                Err("gate.busy".to_owned())
            }
        };
        let first = tick(&watch, &mut once, NOW).unwrap();
        assert!(first.refused.is_some() && first.deltas == 2);
        let sent: Vec<String> = taken[0].items.iter().map(|item| item.id.clone()).collect();
        assert!(!sent.is_empty() && sent.len() < 5);
        assert!(
            taken[0]
                .items
                .iter()
                .map(|item| item.bytes.len())
                .sum::<usize>()
                <= DELTA_BYTES
        );
        let kept = State::load(&watch.state, watch.source);
        assert_eq!(kept.files.keys().cloned().collect::<Vec<_>>(), sent);
        // The next tick sends the rest, and only the rest.
        let mut vault = Taken::default();
        let second = tick(&watch, &mut vault, NOW + 1_000).unwrap();
        assert_eq!(second.files_sent, 5 - sent.len());
        assert!(
            vault
                .0
                .iter()
                .flat_map(|delta| ids(delta))
                .all(|id| !sent.iter().any(|s| s == id))
        );
        assert_eq!(tick(&watch, &mut vault, NOW + 2_000).unwrap().deltas, 0);
    }

    /// A vault that takes `takes` deltas and then is busy.
    fn busy_after(
        takes: usize,
        taken: &mut Vec<FolderDelta>,
    ) -> impl FnMut(&FolderDelta) -> Result<Ran, String> + '_ {
        move |delta| {
            if taken.len() == takes {
                return Err("gate.busy".to_owned());
            }
            taken.push(delta.clone());
            Taken::default().send(delta)
        }
    }

    #[test]
    fn a_page_that_is_gone_is_still_said_gone_when_a_split_update_stopped_before_its_delta() {
        let desk = Desk::new();
        let watch = desk.watch(plain());
        desk.write("gone.md", "# Gone\n", 60);
        tick(&watch, &mut Taken::default(), NOW).unwrap();
        desk.remove("gone.md");
        let page = "word ".repeat(DELTA_BYTES / 5 / 2);
        for n in 0..3 {
            desk.write(&format!("page-{n}.md"), &format!("# {n}\n\n{page}"), 60);
        }
        let mut taken = Vec::new();
        let first = tick(&watch, &mut busy_after(1, &mut taken), NOW + 1_000).unwrap();
        assert!(first.refused.is_some() && taken.len() == 1 && taken[0].deleted.is_empty());
        let kept = State::load(&watch.state, watch.source);
        assert!(
            kept.files.contains_key("gone.md"),
            "the vault was not told yet"
        );
        // A new process, from the state on the disk: the rest, and the page that is gone, once.
        let mut vault = Taken::default();
        tick(&watch, &mut vault, NOW + 2_000).unwrap();
        let said: Vec<&String> = vault.0.iter().flat_map(|delta| &delta.deleted).collect();
        assert_eq!(said, ["gone.md"]);
        assert!(
            !State::load(&watch.state, watch.source)
                .files
                .contains_key("gone.md")
        );
        assert_eq!(tick(&watch, &mut vault, NOW + 3_000).unwrap().deltas, 0);
    }

    #[test]
    fn a_draft_that_takes_the_place_of_one_that_is_gone_rides_in_one_delta_with_that_word() {
        let desk = Desk::new();
        let watch = desk.watch(delta_ingest());
        let draft = |n: u32| format!("research-brief-benchmark-hits-DRAFT-00{n}.md");
        desk.write(&draft(3), "# Brief\n\nDraft 3.\n", 60);
        desk.write(&draft(4), "# Brief\n\nDraft 4.\n", 60);
        desk.write("old.md", "# Old\n", 60);
        tick(&watch, &mut Taken::default(), NOW).unwrap();
        // The standing draft and a page leave, and enough comes in for several deltas after the draft's.
        desk.remove(&draft(4));
        desk.remove("old.md");
        let page = "word ".repeat(DELTA_BYTES / 5 / 2);
        for n in 0..3 {
            desk.write(&format!("x-page-{n}.md"), &format!("# {n}\n\n{page}"), 60);
        }
        let mut taken = Vec::new();
        let first = tick(&watch, &mut busy_after(1, &mut taken), NOW + 1_000).unwrap();
        assert!(first.refused.is_some());
        assert!(ids(&taken[0]).contains(&draft(3).as_str()));
        assert_eq!(
            taken[0].deleted,
            [draft(4)],
            "the two in one delta, and no other page"
        );
        let kept = State::load(&watch.state, watch.source).files;
        assert!(!kept.contains_key(&draft(4)) && kept.contains_key("old.md"));
        // The rest says the other page gone, and nothing of the draft again.
        let mut vault = Taken::default();
        tick(&watch, &mut vault, NOW + 2_000).unwrap();
        assert!(
            vault
                .0
                .iter()
                .all(|delta| !ids(delta).contains(&draft(3).as_str()))
        );
        let said: Vec<&String> = vault.0.iter().flat_map(|delta| &delta.deleted).collect();
        assert_eq!(said, ["old.md"]);
        assert_eq!(tick(&watch, &mut vault, NOW + 3_000).unwrap().deltas, 0);
    }
}
