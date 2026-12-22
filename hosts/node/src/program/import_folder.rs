//! `<program> import <harness> <folder>`: the Owner's whole history with one harness, sent from where it lies. Each
//! session log goes through the door's `import.session`, the import a seat's own session goes through, as the bytes
//! the harness wrote. The folder is only read.
//!
//! This client keeps nothing between two runs. The door names each session and counts what it added, so the same
//! folder again adds zero, and a log that grew or was mended adds what is new in it. A log the door did not confirm is
//! told on the standard error by its path, never by what it holds, and the same command again takes it up.

use super::{bad, no_door};
use crate::door::{self, OwnKey};
use core_base::fingerprint::file_hash;
use core_base::hex;
use core_base::register::Name;
use core_pack_api::Declaration;
use serde::Serialize;
use serde::de::IgnoredAny;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// The verb one session log goes through.
const SESSION: &str = "import.session";

/// The pack that answers it, after the pack it lands the sessions in: the order they are installed in.
const PACKS: [&str; 2] = ["talk", IMPORT];
const IMPORT: &str = "import";

/// The words of a call that met a verb or a pack not in force, or in force under another declaration than the one the
/// host links.
const NOT_IN_FORCE: [Name; 4] = [
    core_gate::words::NO_SUCH_VERB,
    core_gate::words::NOT_AVAILABLE_HERE,
    core_pack::words::NOT_INSTALLED,
    core_pack::words::ROUTE_HALTED,
];

/// How long an install may take to come into force: the host's next turn, which other callers' lines may hold up.
const IN_FORCE_WITHIN: Duration = Duration::from_secs(5);

/// The most bytes of a log in one call. A byte travels as a number, up to four characters, and the host reads the
/// line whole on its one loop: a longer log goes in pieces, however long it is.
const PIECE: usize = 4 << 20;

/// Imports every session log of `harness` under `dir` and prints what the door confirmed as one line of JSON. The
/// calls are proved as `call` proves its own: by the key folder of `--as`, else of `ONEIRON_AS`, else unproved.
pub(super) fn main(as_folder: Option<&str>, harness: &str, dir: &str) -> ExitCode {
    let known = Harness::ALL.map(Harness::name);
    let Some(harness) = Harness::ALL.into_iter().find(|h| h.name() == harness) else {
        return bad(&format!("import takes one of {}", known.join(", ")));
    };
    let root = match fs::canonicalize(dir).and_then(|root| fs::read_dir(&root).map(|_| root)) {
        Ok(root) => root,
        Err(e) => return bad(&format!("import takes a folder it can read: {dir}: {e}")),
    };
    let folder = as_folder.map(str::to_string).or_else(|| {
        std::env::var(crate::hook::AS_VAR)
            .ok()
            .filter(|f| !f.trim().is_empty())
    });
    let key = match folder.map(|f| OwnKey::open(Path::new(&f))).transpose() {
        Ok(key) => key,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    let Some(at) = door::found_door() else {
        return no_door();
    };
    let mut door = Door {
        at,
        key,
        in_force: false,
    };
    let mut retry = Retry {
        dir: Path::new(dir),
        root: &root,
        any: false,
    };
    let logs = logs(harness, &root, &mut retry);
    let (mut added, mut sessions, mut stopped) = (0_u64, Vec::new(), false);
    for log in logs {
        if stopped {
            retry.due(&log.path, "not sent");
            continue;
        }
        let bytes = match fs::read(&log.path) {
            Ok(bytes) => bytes,
            Err(e) => {
                retry.due(&log.path, &format!("it does not read: {e}"));
                continue;
            }
        };
        if bytes.is_empty() {
            retry.note(&log.path, "it holds nothing yet");
            continue;
        }
        match door.land(harness, &log, &bytes) {
            Ok((session, new)) => {
                added += new;
                sessions.push(session);
                if ends_inside_a_line(&bytes) {
                    retry.note(&log.path, "its last line is not whole yet");
                }
            }
            Err(Miss::This(why)) => retry.due(&log.path, &why),
            Err(Miss::Every(why)) => {
                eprintln!("{why}");
                retry.due(&log.path, "not confirmed");
                stopped = true;
            }
        }
    }
    println!("{}", json!({"added": added, "sessions": sessions}));
    ExitCode::from(u8::from(retry.any))
}

/// The harnesses whose histories are read, each with its own layout.
#[derive(Clone, Copy)]
enum Harness {
    ClaudeCode,
    Codex,
    Antigravity,
    Cursor,
    Copilot,
}

impl Harness {
    const ALL: [Harness; 5] = [
        Harness::ClaudeCode,
        Harness::Codex,
        Harness::Antigravity,
        Harness::Cursor,
        Harness::Copilot,
    ];

    fn name(self) -> &'static str {
        match self {
            Harness::ClaudeCode => "claude-code",
            Harness::Codex => "codex",
            Harness::Antigravity => "antigravity",
            Harness::Cursor => "cursor",
            Harness::Copilot => "copilot",
        }
    }

    /// The folders it keeps its sessions under, the surest first. A tree that shows one holds other files beside it
    /// (a prompt history, a plugin's samples), so only what lies under it is taken. A folder of logs alone shows
    /// none and is taken whole.
    fn homes(self) -> &'static [&'static [&'static str]] {
        match self {
            Harness::ClaudeCode => &[&[".claude/projects"], &["projects"]],
            Harness::Cursor => &[&["agent-transcripts"]],
            Harness::Copilot => &[&["session-state", "transcripts"]],
            Harness::Codex | Harness::Antigravity => &[],
        }
    }

    /// The session log the file at `path` is; `None` when it is none of this harness's.
    fn log(self, root: &Path, path: PathBuf) -> Option<Log> {
        let stem = path.file_stem()?.to_str()?;
        let folder = |up: usize| path.ancestors().nth(up)?.file_name()?.to_str();
        let lies_in = |name: &str| folders(root, &path).any(|folder| folder.ends_with(name));
        // A helper's log lies under its session's folder: `<session>/subagents/`.
        let session = folders(root, &path)
            .find(|folder| folder.ends_with("subagents"))
            .and_then(|folder| folder.parent()?.file_name()?.to_str())
            .map(str::to_owned);
        let (native, parent) = match self {
            Harness::ClaudeCode if stem.starts_with("agent-") => {
                // An older release kept it beside its session, which each of its lines names.
                (stem.to_owned(), session.or_else(|| claude_session(&path)))
            }
            Harness::ClaudeCode
                if session.is_some()
                    || lies_in("tool-results")
                    || path.ends_with(".claude/history.jsonl") =>
            {
                return None;
            }
            Harness::ClaudeCode => (stem.to_owned(), None),
            Harness::Codex if !stem.starts_with("rollout-") => return None,
            Harness::Codex => codex_thread(&path).unwrap_or_else(|| (stem.to_owned(), None)),
            Harness::Antigravity => {
                let log = ".system_generated/logs/transcript_full.jsonl";
                (path.ends_with(log).then(|| folder(3))??.to_owned(), None)
            }
            Harness::Cursor => (stem.to_owned(), session),
            Harness::Copilot if stem == "events" => (folder(1)?.to_owned(), None),
            // Beside its events, a session's folder keeps files the session made.
            Harness::Copilot if lies_in("session-state") && folder(1) != Some("session-state") => {
                return None;
            }
            Harness::Copilot => (stem.to_owned(), None),
        };
        Some(Log {
            path,
            native,
            parent,
        })
    }
}

/// One session log.
struct Log {
    path: PathBuf,
    /// The harness's own id of the session.
    native: String,
    /// The session a helper ran in, or the thread a fork was made from.
    parent: Option<String>,
}

/// The folders `path` lies in, the nearest first, as far up as the named folder.
fn folders<'a>(root: &'a Path, path: &'a Path) -> impl Iterator<Item = &'a Path> {
    let above = path.ancestors().skip(1);
    above.take_while(move |folder| folder.starts_with(root))
}

/// The lines of a log that hold anything, read no further than they are asked for.
fn lines(path: &Path) -> impl Iterator<Item = Vec<u8>> {
    let file = File::open(path).map(BufReader::new);
    file.into_iter()
        .flat_map(|file| file.split(b'\n').map_while(Result::ok))
        .filter(|line| !line.trim_ascii().is_empty())
}

/// The session a Claude Code log's lines say they are of.
fn claude_session(path: &Path) -> Option<String> {
    lines(path)
        .filter_map(|line| serde_json::from_slice::<Value>(&line).ok())
        .find_map(|line| text(&line, "/sessionId"))
}

/// The thread a Codex rollout's first line says it is, and the one it was spawned or forked from. No later line is
/// asked: a fork goes on with a copy of its parent's lines, the parent's own first line among them.
fn codex_thread(path: &Path) -> Option<(String, Option<String>)> {
    let first: Value = serde_json::from_slice(&lines(path).next()?).ok()?;
    let meta = match first.get("type").and_then(Value::as_str) {
        Some("session_meta") => first.get("payload")?,
        Some(_) => return None,
        // An older release's first line is the record itself.
        None => &first,
    };
    let id = text(meta, "/id").or_else(|| text(meta, "/session_id"))?;
    let parent = text(meta, "/parent_thread_id")
        .or_else(|| text(meta, "/source/subagent/thread_spawn/parent_thread_id"))
        .or_else(|| text(meta, "/forked_from_id"));
    Some((id, parent))
}

/// The text at `pointer` in a record, when it holds one.
fn text(record: &Value, pointer: &str) -> Option<String> {
    let text = record.pointer(pointer)?.as_str()?;
    (!text.is_empty()).then(|| text.to_owned())
}

/// Whether a log ends inside a line, as one its session is still writing may.
fn ends_inside_a_line(bytes: &[u8]) -> bool {
    let last = bytes.rsplit(|b| *b == b'\n').next().unwrap_or_default();
    !last.is_empty() && serde_json::from_slice::<IgnoredAny>(last).is_err()
}

/// The session logs of `harness` under `root`, in the order they are sent.
fn logs(harness: Harness, root: &Path, retry: &mut Retry) -> Vec<Log> {
    let files = files(root, retry);
    let seen = files.len();
    let mut logs: Vec<Log> = files
        .into_iter()
        .filter_map(|path| harness.log(root, path))
        .collect();
    let under = |log: &Log, homes: &[&str]| {
        folders(root, &log.path).any(|folder| homes.iter().any(|home| folder.ends_with(home)))
    };
    let mut homes = harness.homes().iter();
    if let Some(homes) = homes.find(|homes| logs.iter().any(|log| under(log, homes))) {
        logs.retain(|log| under(log, homes));
    }
    if logs.is_empty() || logs.len() < seen {
        eprintln!(
            "host.import: {:?}: session logs of {}: {}; other .jsonl files, left alone: {}",
            retry.dir,
            harness.name(),
            logs.len(),
            seen - logs.len()
        );
    }
    mains_first(logs)
}

/// The `.jsonl` files under `root`, in the order of their paths. No link is followed: it leads out of the named
/// folder, or to a file the walk meets anyway.
fn files(root: &Path, retry: &mut Retry) -> Vec<PathBuf> {
    let is_log = |path: &Path| path.extension().is_some_and(|kind| kind == "jsonl");
    let (mut files, mut folders) = (Vec::new(), vec![root.to_path_buf()]);
    while let Some(folder) = folders.pop() {
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) => {
                retry.due(&folder, &format!("the folder does not list: {e}"));
                continue;
            }
        };
        for entry in entries {
            match entry.and_then(|entry| Ok((entry.path(), entry.file_type()?))) {
                Ok((path, kind)) if kind.is_dir() => folders.push(path),
                Ok((path, kind)) if kind.is_file() && is_log(&path) => files.push(path),
                Ok((path, kind)) if kind.is_symlink() && (path.is_dir() || is_log(&path)) => {
                    eprintln!(
                        "host.import: {:?} is a link, not followed",
                        retry.shown(&path)
                    );
                }
                Ok(_) => {}
                Err(e) => retry.due(&folder, &format!("an entry does not read: {e}")),
            }
        }
    }
    files.sort();
    files
}

/// The logs as they came, but each helper and fork after the session it came from.
fn mains_first(logs: Vec<Log>) -> Vec<Log> {
    let mut unsent = BTreeMap::<String, usize>::new();
    for log in &logs {
        *unsent.entry(log.native.clone()).or_default() += 1;
    }
    let mut waiting = BTreeMap::<String, Vec<Log>>::new();
    let mut ordered = Vec::with_capacity(logs.len());
    for log in logs {
        let mut ready = vec![log];
        while let Some(log) = ready.pop() {
            let main = log.parent.clone().filter(|main| *main != log.native);
            if let Some(main) = main.filter(|main| unsent.get(main).is_some_and(|n| *n > 0)) {
                waiting.entry(main).or_default().push(log);
                continue;
            }
            let left = unsent.entry(log.native.clone()).or_default();
            *left = left.saturating_sub(1);
            if *left == 0 {
                let helpers = waiting.remove(&log.native).unwrap_or_default();
                ready.extend(helpers.into_iter().rev());
            }
            ordered.push(log);
        }
    }
    // Logs that name each other have no first one.
    let mut rest: Vec<Log> = waiting.into_values().flatten().collect();
    rest.sort_by(|a, b| a.path.cmp(&b.path));
    ordered.extend(rest);
    ordered
}

/// What another run of the command would take up, told by its path as the Owner writes it.
struct Retry<'a> {
    dir: &'a Path,
    root: &'a Path,
    /// Something was not confirmed.
    any: bool,
}

impl Retry<'_> {
    fn shown(&self, path: &Path) -> PathBuf {
        self.dir.join(path.strip_prefix(self.root).unwrap_or(path))
    }

    /// The door confirmed nothing of what lies at `path`.
    fn due(&mut self, path: &Path, why: &str) {
        self.any = true;
        self.note(path, why);
    }

    /// What there was to confirm at `path` is confirmed; its session was still writing.
    fn note(&self, path: &Path, why: &str) {
        eprintln!("host.import_retry: {:?}: {why}", self.shown(path));
    }
}

/// Why the door confirmed no session for a log.
enum Miss {
    /// For this log alone.
    This(String),
    /// For every log after it too: the door is gone, or the import is not in force.
    Every(String),
}

/// The params of a call.
#[derive(Serialize)]
struct Call<'a> {
    verb: &'a str,
    args: &'a Args<'a>,
}

/// The arguments of `import.session`: a log's bytes, all of them or one piece.
#[derive(Serialize)]
struct Args<'a> {
    harness: &'a str,
    native: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent: Option<&'a str>,
    bytes: &'a [u8],
    #[serde(flatten)]
    piece: Option<Piece<'a>>,
}

/// Where a piece lies in the version of the log it was cut from.
#[derive(Serialize)]
struct Piece<'a> {
    snapshot: &'a str,
    offset: usize,
    total: usize,
}

/// The door, and the key that proves a call at it: the caller's own, else (on the Owner's side) this machine's.
struct Door {
    at: PathBuf,
    key: Option<OwnKey>,
    /// The import has answered in this run.
    in_force: bool,
}

impl Door {
    /// Sends one log: the session's id and how many of its messages are new, as the door's last answer gives them.
    fn land(&mut self, harness: Harness, log: &Log, bytes: &[u8]) -> Result<(Value, u64), Miss> {
        let snapshot = (bytes.len() > PIECE).then(|| hex::encode(&file_hash(bytes)));
        let mut offset = 0;
        loop {
            let mut output = self.session(&Args {
                harness: harness.name(),
                native: &log.native,
                parent: log.parent.as_deref(),
                bytes: &bytes[offset..bytes.len().min(offset + PIECE)],
                piece: snapshot.as_deref().map(|snapshot| Piece {
                    snapshot,
                    offset,
                    total: bytes.len(),
                }),
            })?;
            // The door says where to go on: past what an interrupted run gave it of this version already. An answer
            // that asks for more is never the last one, whatever else it holds.
            let next = output["next"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok());
            if let Some(next) = next.filter(|next| (offset + 1..bytes.len()).contains(next))
                && snapshot.is_some()
            {
                offset = next;
                continue;
            }
            return match output["added"].as_u64() {
                Some(added) if !output["session"].is_null() => {
                    Ok((output["session"].take(), added))
                }
                _ => Err(Miss::This("the door confirmed no session".into())),
            };
        }
    }

    /// One `import.session`, its output. When the run's first meets an import not in force, its packs are installed
    /// and the call is told again. No call is given a name: one made from the log would have the Gate answer the next
    /// run from this run's receipt, with this run's count.
    fn session(&mut self, args: &Args) -> Result<Value, Miss> {
        let not_in_force = |answer: &Result<Value, String>| {
            let word = answer.as_ref().err();
            word.is_some_and(|word| NOT_IN_FORCE.iter().any(|known| known.as_str() == word))
        };
        let params = serde_json::to_string(&Call {
            verb: SESSION,
            args,
        })
        .expect("plain data");
        let mut answer = self.call(&params)?;
        if !self.in_force && not_in_force(&answer) {
            self.install()?;
            let until = Instant::now() + IN_FORCE_WITHIN;
            answer = self.call(&params)?;
            while not_in_force(&answer) {
                if Instant::now() > until {
                    let why = format!("host.import: {SESSION} is not in force yet");
                    return Err(Miss::Every(why));
                }
                std::thread::sleep(Duration::from_millis(50));
                answer = self.call(&params)?;
            }
        }
        self.in_force = true;
        answer.map_err(|word| Miss::This(format!("refused: {word}")))
    }

    /// The Owner's `pack.install` of each linked pack of the import, as `install <pack>` does it. A pack in force in
    /// another version is left as it is: to take the linked one, which may ask for more, is an act of its own.
    fn install(&self) -> Result<(), Miss> {
        let linked = door::ask(&self.at, "linked", &json!({})).map_err(|e| self.unanswered(&e))?;
        let packs = linked.pointer("/result/packs").and_then(Value::as_array);
        let declared = |name: &str| {
            let pack = packs?.iter().find(|pack| pack["name"] == name)?;
            pack["declaration_raw"].as_str()
        };
        // Nothing is installed for a verb that would not come into force by it.
        if let Some(pack) = PACKS.into_iter().find(|pack| declared(pack).is_none()) {
            let why = format!("host.not_linked: this host links no pack {pack}");
            return Err(Miss::Every(why));
        }
        let import = declared(IMPORT)
            .and_then(hex::decode_vec_any_case)
            .and_then(|raw| Declaration::decode(&raw).ok());
        if import.is_some_and(|d| d.verbs.iter().all(|verb| verb.name.as_str() != SESSION)) {
            let why =
                format!("host.not_linked: the pack {IMPORT} this host links has no {SESSION}");
            return Err(Miss::Every(why));
        }
        let mut other = Vec::new();
        for pack in PACKS {
            let install = core_pack::verbs::INSTALL;
            let params = json!({"verb": install.as_str(), "args_raw": declared(pack)});
            match self.call(&params.to_string())? {
                Ok(_) => eprintln!("host.import: the pack {pack} is installed"),
                Err(word) if word == core_pack::words::ALREADY_INSTALLED.as_str() => {
                    other.push(format!(
                        "host.import: the pack {pack} is in force in another version: `accept-upgrade {pack}` takes the one this host links"
                    ));
                }
                Err(word) => {
                    return Err(Miss::Every(format!(
                        "host.import: the pack {pack} was not installed: {word}"
                    )));
                }
            }
        }
        if other.is_empty() {
            return Ok(());
        }
        Err(Miss::Every(other.join("\n")))
    }

    /// One call: its output when it is done, else the word it ended in. The door's sentence is left out, as it may
    /// quote what was sent.
    fn call(&self, params: &str) -> Result<Result<Value, String>, Miss> {
        let answer = match &self.key {
            Some(key) => door::call_as(&self.at, key, params).map(|(answer, _)| answer),
            None => door::ask_raw(&self.at, "call", params),
        };
        let mut answer = answer.map_err(|e| self.unanswered(&e))?;
        match answer.pointer("/result/answer").and_then(Value::as_str) {
            Some("done") => return Ok(Ok(answer["result"]["output"].take())),
            Some("held") => return Ok(Err("held for an approval".into())),
            _ => {}
        }
        let word = answer.pointer("/error/data/word").and_then(Value::as_str);
        let word = word.filter(|word| Name::parse(word).is_ok());
        Ok(Err(word.unwrap_or("the door gave no word").into()))
    }

    /// No answer came. The log may have landed all the same: the next run sends it again and is told what is new.
    fn unanswered(&self, e: &io::Error) -> Miss {
        match door::ask(&self.at, host_door_client::BEAT, &json!({})) {
            Ok(_) => Miss::This(format!("no answer came: {e}")),
            Err(_) => Miss::Every(format!("host.door: {e}")),
        }
    }
}
