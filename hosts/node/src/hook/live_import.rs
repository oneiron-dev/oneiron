//! THE SEAT'S OWN SESSION GOES INTO THE VAULT (row seat-ingests-at-end-and-next-start). A hook's event names the log
//! its harness writes of the session. Each end hands that log over, every byte of it as it stands, through the door's
//! `import.session`, the import a folder of old sessions goes through; the room's turn names the session the vault
//! answers ([`TRANSCRIPT`]), and the log is handed again with that turn's room and id, so the session names the turn.
//! Neither waits on what the room shows of the last exchange, nor on whether the room takes it.
//!
//! THE MARK ([`SESSION_LOGS`]): a start binds where the log lies to its session in the key folder, and the mark holds
//! what the vault has not acknowledged: the log as it stands now, and the turns it is to be bound to. It never holds a
//! word of the log. What an end left owed (a door that did not answer, a vault that does not link the import yet), a
//! session killed before its end, one its harness left inside a turn for another ([`Mark::left`]), a line written after
//! the last end: the seat's next start takes each up, after its recall is given and within a [`share`] of its time. Any
//! other session that is inside a turn is left to its own end.
//!
//! WHERE THE LOG IS READ: on the machine it lies on. A kit whose hook runs through ssh carries the bytes on the
//! standard input (`session_log`, tools/m2/session_event.py) and keeps where they lie on its own side.
//!
//! WHOSE LOG IT IS is told by the rules the import of a folder has (program/import_folder.rs), so a session handed
//! over live and one found in its folder are one.
use super::resumed::{BoundAsk, OpenMark};
use super::{
    HARNESS, HarnessState, Hook, MACHINE, SESSION_FIELDS, harness_gone, harness_state_on, lineage,
    marked_harness, newest_room_args, one_line, open_file, over_ssh, session_named, session_of,
    stream, this_machine, whole_text,
};
use crate::door;
use core_base::fingerprint::file_hash;
use core_base::hex;
use core_base::register::Name;
use host_door_client::Deadline;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The verb a session's log goes through.
const SESSION_IMPORT: &str = "import.session";
/// The folder, in a key folder, with a mark for each session whose log this seat's hooks hand over.
pub const SESSION_LOGS: &str = "session-logs";
/// The first words of the line of a room's turn that names the session the vault keeps its log as.
pub const TRANSCRIPT: &str = "transcript: ";
/// The first words of the line an end says on the standard output when the vault acknowledged all that a kit carried
/// to it: the kit then lets go of its own mark. Said to no other caller.
pub const LOG_KEPT: &str = "session log kept: ";
/// The first words of the line an end says on the standard output when the vault acknowledged a resumable piece of a
/// carried log and expects the next byte offset: `session log next: <offset> <snapshot>`.
pub const LOG_NEXT: &str = "session log next: ";

/// The most bytes of a log that go whole in one call. A byte travels as a number, up to four characters, and the host
/// reads the line whole on its one loop.
const WHOLE: usize = 4 << 20;
/// The most bytes in one piece of a longer log, however long it is. The answer to the first says what the door has of
/// this version already, so a hook that is cut off costs the next one no more than that piece.
const PIECE: usize = 1 << 20;
/// How long a hook may keep its harness waiting when the vault says nothing of it.
const USUAL: Duration = Duration::from_millis(stream::DEFAULT_MS);
/// How many of the turns a session was bound to last its mark names, so that none is told twice.
const BOUND_KEPT: usize = 16;
/// How many starts in a row try a log again at once. After them a log that is refused, or that the door is too slow
/// for, waits longer each time, so that it does not hold up every start of the seat.
const TRIED_AT_ONCE: u32 = 3;
/// How many days a mark waits for a log that is not there once its harness is gone: a session that was given nothing to
/// do leaves none.
const WAITED_DAYS: u64 = 7;
/// The words of a call that met an import not in force: no other log would be taken either.
const NOT_IN_FORCE: [Name; 4] = [
    core_gate::words::NO_SUCH_VERB,
    core_gate::words::NOT_AVAILABLE_HERE,
    core_pack::words::NOT_INSTALLED,
    core_pack::words::ROUTE_HALTED,
];

/// A harness whose hooks name the log of their session, under its name at the import.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Harness {
    ClaudeCode,
    Codex,
    Antigravity,
}

/// Where a carried piece lies in the file version on the seat's machine.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CarriedPiece {
    snapshot: String,
    offset: usize,
    total: usize,
    /// First line (and sessionId line if different) of the file when `offset > 0`, so identity matches piece 0.
    head: Option<Vec<u8>>,
}

/// One file (whole or one resumable piece) carried on standard input by a far kit (`tools/m2/session_event.py`).
#[derive(Clone, Debug)]
struct CarriedFile {
    name: PathBuf,
    bytes: Vec<u8>,
    piece: Option<CarriedPiece>,
    helper: bool,
}

/// What a far kit carried on standard input for this hook call.
enum Carried {
    /// Start hook (`session_log: []`): the log lies with the seat; nothing carried now.
    MarkOnly,
    /// Long-log turn-first `Stop` (`session_log: {"deferred": true}`): the turn posts now, pieces follow.
    Deferred,
    /// One or more whole files (own first, then helpers), or one resumable piece (own or helper).
    Files(Vec<CarriedFile>),
}

/// Where a hook's event says the log is.
#[derive(Default)]
enum Lies {
    #[default]
    Unsaid,
    /// On this machine.
    Here(PathBuf),
    /// The event names none: where the harness keeps the log of a session it runs in the event's folder.
    Perhaps(PathBuf),
    /// On the seat's own machine, whose kit carried files or a deferred marker on stdin.
    WithTheSeat(Carried),
}

/// The log of a hook's session: what its event says of it, and, once the end has begun, what is owed.
#[derive(Default)]
pub(super) struct SessionLog {
    session: Option<String>,
    harness: Option<Harness>,
    /// The conversation this one is a helper of.
    root: Option<String>,
    lies: Lies,
    /// The event is a kit's hand-over of a log and says nothing else.
    alone: bool,
    /// A carried `session_log` field was structurally malformed or had invalid base64 / piece bounds.
    invalid: bool,
    work: RefCell<Option<Work>>,
}

impl SessionLog {
    /// What `event` says of its session's log. `session_log` is a kit's own word for it: a path on this machine that
    /// is read for the import alone, or the files / piece / deferred marker a kit carried from the seat's.
    pub(super) fn of(event: &Map<String, Value>) -> Self {
        let text = |key: &str| {
            let text = event.get(key)?.as_str()?;
            (!text.trim().is_empty()).then(|| text.to_owned())
        };
        let session = session_of(event).filter(|s| !s.trim().is_empty());
        let own = event.get("session_log").filter(|v| !v.is_null());
        let (carried_opt, own_path, invalid) = match parse_session_log_field(own) {
            Ok((carried_opt, own_path)) => (carried_opt, own_path, false),
            Err(()) => (None, None, true),
        };
        let path = own_path
            .or_else(|| text("transcript_path"))
            .or_else(|| text("transcriptPath"));
        let lies = match (carried_opt, path) {
            (Some(carried), _) => Lies::WithTheSeat(carried),
            (None, Some(path)) => Lies::Here(std::path::absolute(&path).unwrap_or(path.into())),
            (None, None) => text("hook_event_name")
                .and(session.as_deref())
                .and_then(|session| claude_log(text("cwd").as_deref(), session))
                .map_or(Lies::Unsaid, Lies::Perhaps),
        };
        let conversation = event.contains_key("transcriptPath") || text("conversationId").is_some();
        let harness = if conversation {
            Some(Harness::Antigravity)
        } else {
            in_codex().then_some(Harness::Codex)
        };
        let whose = |key: &String| {
            key == "session_log"
                || key == "rootConversationId"
                || SESSION_FIELDS.contains(&key.as_str())
        };
        Self {
            session,
            harness,
            root: text("rootConversationId"),
            lies,
            alone: !invalid && own.is_some() && event.keys().all(whose),
            invalid,
            work: RefCell::default(),
        }
    }

    /// Whether the event's carried `session_log` payload was malformed or incomplete.
    pub(super) fn invalid(&self) -> bool {
        self.invalid
    }

    /// The session's own whole log (carried name and raw bytes), when a far kit carried it whole.
    pub(super) fn carried_own(&self) -> Option<(&str, &[u8])> {
        let Lies::WithTheSeat(Carried::Files(files)) = &self.lies else {
            return None;
        };
        let file = files.first().filter(|f| f.piece.is_none() && !f.helper)?;
        Some((file.name.to_str()?, &file.bytes))
    }

    /// Copies `[from, until)` from the carried own whole log (before or after `begin`), so a far
    /// `died` end reads its bounded stretch from memory without touching disk.
    pub(super) fn carried_slice(&self, from: u64, until: u64) -> Option<Vec<u8>> {
        let slice = |files: &[CarriedFile]| -> Option<Vec<u8>> {
            let file = files.first().filter(|f| f.piece.is_none() && !f.helper)?;
            let from = usize::try_from(from).ok()?.min(file.bytes.len());
            let until = usize::try_from(until).ok()?.min(file.bytes.len()).max(from);
            Some(file.bytes[from..until].to_vec())
        };
        if let Lies::WithTheSeat(Carried::Files(files)) = &self.lies {
            return slice(files);
        }
        let work = self.work.borrow();
        if let Some(Carried::Files(files)) = work.as_ref().and_then(|w| w.carried.as_ref()) {
            return slice(files);
        }
        None
    }

    /// Whether the event is known to be for a non-Claude harness (Codex or Antigravity) whose own
    /// log is not Claude JSONL.
    pub(super) fn is_other_harness(&self) -> bool {
        self.harness.is_some()
    }

    /// The text of the session's own whole log, when a kit carried it here.
    pub(super) fn carried(&self) -> Option<String> {
        let (_, bytes) = self.carried_own()?;
        Some(String::from_utf8_lossy(bytes).into_owned())
    }

    /// Whether the event is a kit's hand-over of a log, by which no turn ends.
    pub(super) fn alone(&self) -> bool {
        self.alone
    }

    /// The end of `session` (its whole id, never cut to a line) begins: what it owes is marked before anything is
    /// told. `closing`: a start runs this end for a killed session; it hands nothing over, and only names the session
    /// and marks the turn, for that start does the rest.
    pub(super) fn begin(&mut self, hook: &Hook, session: Option<&str>, closing: bool) {
        if let Lies::Perhaps(path) = &self.lies {
            self.lies = found(path).map_or(Lies::Unsaid, Lies::Here);
        }
        let Some(session) = self.whose(session) else {
            return;
        };
        let folder = hook.folder.as_deref();
        // A start names the session it closes as its open mark does.
        let mark = if closing { Mark::named } else { Mark::read };
        let known = folder.and_then(|folder| mark(folder, &session));
        if known.is_none() && matches!(self.lies, Lies::Unsaid) {
            return;
        }
        let helper_only = matches!(
            &self.lies,
            Lies::WithTheSeat(Carried::Files(files)) if files.len() == 1 && files[0].helper
        );
        let mut mark = known.unwrap_or_default();
        if !closing && !helper_only {
            mark.bind(hook, self, &session, false);
            if let Some(open) = folder.and_then(|f| OpenMark::read(f, &mark.name())) {
                mark.link(&open);
            }
            if self.alone && !mark.owes() && mark.stands_as_sent() {
                return;
            }
            mark.owed = true;
            if let Some(folder) = folder {
                mark.write(folder);
            }
        } else if !closing && helper_only && mark.session.is_empty() {
            mark.bind(hook, self, &session, false);
        }
        *self.work.borrow_mut() = Some(Work {
            folder: folder.map(Path::to_owned),
            carried: match std::mem::take(&mut self.lies) {
                Lies::WithTheSeat(carried) => Some(carried),
                _ => None,
            },
            closing,
            ..Work::of(mark)
        });
    }

    /// The id the log's mark is kept under: the session's whole, else the log's own name.
    fn whose(&self, session: Option<&str>) -> Option<String> {
        let named = session.map(str::to_owned).or_else(|| self.session.clone());
        named
            .filter(|s| !s.trim().is_empty())
            .or_else(|| match &self.lies {
                Lies::Here(path) => Some(path.file_stem()?.to_str()?.to_owned()),
                _ => None,
            })
    }

    /// Hands the log over, within half of the time the end has left, so that a slow import never costs the room its
    /// turn.
    pub(super) fn deliver(&self, hook: &Hook) {
        if let Some(work) = self.work.borrow_mut().as_mut().filter(|w| !w.told) {
            let left = Deadline::remaining().unwrap_or(USUAL);
            let now = Instant::now();
            work.until = Some(now + left);
            let _half = Deadline::enter(now + left / 2);
            work.first(hook);
        }
    }

    /// `wrote`, the lines a turn ends with, and the line that names the session the vault keeps the log as.
    pub(super) fn named(&self, wrote: &str) -> String {
        let work = self.work.borrow();
        let graph = work.as_ref().and_then(|w| w.mark.graph.as_deref());
        graph.map_or_else(|| wrote.into(), |id| format!("{wrote}\n{TRANSCRIPT}{id}"))
    }

    /// `turn` of `room` is this session's: the session is to name it.
    pub(super) fn turn(&self, room: &str, turn: &str) {
        if let Some(work) = self.work.borrow_mut().as_mut() {
            work.mark.owe(room, turn);
            work.keep();
        }
    }

    /// The post of this end was told and not answered: whether a turn of its own stands in `room` is to be read there
    /// before anything is said of it. `digest` is the content-free BLAKE3 hash of the exact posted turn text, so
    /// reconcile links the turn even when `import.session` also failed before the post (leaving no `transcript:` line).
    pub(super) fn unsure(&self, room: &str, digest: Option<&str>) {
        if let Some(work) = self.work.borrow_mut().as_mut() {
            let entry = UnsureTurn {
                room: room.to_owned(),
                digest: digest.map(str::to_owned),
            };
            if !work.mark.unsure_turns.contains(&entry) {
                work.mark.unsure_turns.push(entry);
            }
            work.keep();
        }
    }

    /// The end is over for the room: the log is bound to the turns it owes, its helpers' logs follow, and what is not
    /// acknowledged stays marked for the seat's next start, with one line that says so.
    pub(super) fn settle(&self, hook: &Hook) {
        let Some(mut work) = self.work.borrow_mut().take().filter(|w| !w.closing) else {
            return;
        };
        // An end that had nothing to ask the room has not begun its time yet.
        let until = work.until.unwrap_or_else(|| Instant::now() + limit(hook));
        let _held = Deadline::enter(until);
        let outcome = match work.carried.take() {
            Some(Carried::Deferred) => {
                work.keep();
                Ok(Settled::Deferred)
            }
            Some(Carried::MarkOnly) => Err(Miss::NoLog("the seat's kit carried no log".into())),
            Some(Carried::Files(mut files)) if files.len() == 1 && files[0].piece.is_some() => {
                let file = files.remove(0);
                work.land_carried_piece(hook, file)
            }
            Some(Carried::Files(mut files)) if files.len() == 1 && files[0].helper => {
                let file = files.remove(0);
                work.land_carried_helper(hook, file)
            }
            carried => {
                work.carried = carried;
                if !work.told {
                    work.first(hook);
                }
                let is_carried = work.carried.is_some();
                work.miss
                    .take()
                    .map_or_else(|| work.finish(hook), Err)
                    .map(|()| {
                        if is_carried {
                            Settled::Kept
                        } else {
                            Settled::Local
                        }
                    })
            }
        };
        match outcome {
            Ok(Settled::Kept) => println!("{LOG_KEPT}{}", one_line(&work.mark.session, 400)),
            Ok(Settled::Next { offset, snapshot }) => println!("{LOG_NEXT}{offset} {snapshot}"),
            Ok(Settled::Local | Settled::Deferred) => {}
            Err(Miss::NoLog(_)) if !work.mark.named => {}
            Err(miss) => work.missed(&miss),
        }
    }
}

/// Content-free BLAKE3 digest of the exact turn text posted by `post_end`, matching `whole_text(turn)` on readback.
pub(super) fn turn_digest(parts: &[String]) -> String {
    turn_digest_str(&parts.concat())
}

fn turn_digest_str(whole: &str) -> String {
    hex::encode(&file_hash(whole.as_bytes()))
}

/// What a hook's `settle` produced on standard output.
enum Settled {
    Local,
    Deferred,
    Kept,
    Next { offset: usize, snapshot: String },
}

fn parse_session_log_field(own: Option<&Value>) -> Result<(Option<Carried>, Option<String>), ()> {
    match own {
        None => Ok((None, None)),
        Some(Value::String(s)) => Ok((None, (!s.trim().is_empty()).then(|| s.to_owned()))),
        Some(Value::Array(files)) if files.is_empty() => Ok((Some(Carried::MarkOnly), None)),
        Some(Value::Array(files)) => {
            let parsed: Vec<CarriedFile> =
                files.iter().map(carried).collect::<Option<_>>().ok_or(())?;
            if parsed.len() > 1 && parsed.iter().any(|f| f.piece.is_some() || f.helper) {
                return Err(());
            }
            Ok((Some(Carried::Files(parsed)), None))
        }
        Some(Value::Object(obj))
            if obj.len() == 1 && obj.get("deferred") == Some(&Value::Bool(true)) =>
        {
            Ok((Some(Carried::Deferred), None))
        }
        Some(_) => Err(()),
    }
}

/// One file (or resumable piece) of the log a kit carried:
/// `{"name": <end of path>, "base64": <bytes>, ["helper": true], ["snapshot": ..., "offset": ..., "total": ..., ["head": ...]]}`.
fn carried(file: &Value) -> Option<CarriedFile> {
    use base64::Engine;
    let obj = file.as_object()?;
    let name = obj.get("name")?.as_str().filter(|s| !s.is_empty())?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(obj.get("base64")?.as_str()?)
        .ok()?;
    let helper = match obj.get("helper") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return None,
    };
    let snap = obj.get("snapshot").filter(|v| !v.is_null());
    let off = obj.get("offset").filter(|v| !v.is_null());
    let tot = obj.get("total").filter(|v| !v.is_null());
    let head = obj.get("head").filter(|v| !v.is_null());
    let piece = match (snap, off, tot) {
        (None, None, None) => {
            if head.is_some() {
                return None;
            }
            None
        }
        (Some(snap), Some(off), Some(tot)) => {
            let snapshot = snap.as_str()?;
            if snapshot.is_empty()
                || snapshot.len() > 128
                || !snapshot
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return None;
            }
            let offset = usize::try_from(off.as_u64()?).ok()?;
            let total = usize::try_from(tot.as_u64()?).ok()?;
            if total == 0 || bytes.is_empty() || offset.checked_add(bytes.len())? > total {
                return None;
            }
            let head = match head {
                None => None,
                Some(v) => Some(
                    base64::engine::general_purpose::STANDARD
                        .decode(v.as_str()?)
                        .ok()?,
                ),
            };
            Some(CarriedPiece {
                snapshot: snapshot.to_owned(),
                offset,
                total,
                head,
            })
        }
        _ => return None,
    };
    Some(CarriedFile {
        name: name.into(),
        bytes,
        piece,
        helper,
    })
}

/// Whether the seat is Codex's, by the word its hooks are given.
fn in_codex() -> bool {
    std::env::var("ONEIRON_HARNESS").is_ok_and(|named| named == "codex")
}

/// Where Claude Code keeps the log of a session it runs in `cwd`: for an event that names the session and no log. In
/// whatever folder it went on, [`found`] finds it by its name. At the far end of an ssh it is on another machine.
fn claude_log(cwd: Option<&str>, session: &str) -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let named = Path::new(session).file_name() == Some(OsStr::new(session));
    if !named || in_codex() || over_ssh() {
        return None;
    }
    let home = set("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|home| Path::new(&home).join(".claude")))?;
    let folder: String = cwd
        .unwrap_or("-")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    Some(home.join(format!("projects/{folder}/{session}.jsonl")))
}

/// A start of `session` marks where its log lies, before anything is asked of the door: the session's whole id, for
/// [`recover`]. The turn of an opening of it that still stands marked is owed the link; and the log is owed too, when
/// that opening's ask was cut off by this one or its harness is gone.
pub(super) fn opening(hook: &Hook, input: &str, session: Option<&str>) -> Option<String> {
    let event = match serde_json::from_str::<Value>(input.trim()) {
        Ok(Value::Object(event)) => SessionLog::of(&event),
        _ => SessionLog::default(),
    };
    let session = event.whose(session)?;
    let folder = hook.folder.as_deref()?;
    let known = Mark::read(folder, &session);
    if known.is_some() || !matches!(event.lies, Lies::Unsaid) {
        let mut mark = known.unwrap_or_default();
        mark.bind(hook, &event, &session, true);
        if let Some((open, gone)) = standing(folder, &mark.name()) {
            mark.owed |= gone || matches!(open.asks, Some(BoundAsk::Named(_)));
            mark.link(&open);
        }
        mark.write(folder);
    }
    Some(session)
}

/// The open mark of the session the marks name `name`, and whether the harness that opened it is gone.
fn standing(folder: &Path, name: &str) -> Option<(OpenMark, bool)> {
    let file = open_file(folder, name);
    let text = fs::read_to_string(&file).ok()?;
    let gone = harness_gone(&text, seconds_since(&file)).is_some();
    Some((OpenMark::parse(&text)?, gone))
}

/// A start takes the open mark `open` of a killed session (hook.rs, `close_killed_starts`): what that session owes is
/// marked before it goes, and its log is handed over now if the door is quick, for the closing turn to name.
pub(super) fn killed(hook: &Hook, folder: &Path, open: &str) {
    let Some(open) = OpenMark::parse(open) else {
        return;
    };
    let Some(mut mark) = Mark::named(folder, &open.session) else {
        return;
    };
    mark.owed = true;
    mark.link(&open);
    mark.write(folder);
    if mark.log.is_some() {
        let _held = Deadline::enter(hook.started + share(limit(hook)));
        let link = mark.links.first().cloned();
        let mut work = Work::of(mark).in_folder(folder);
        // What does not go now goes after the recall, which says why when it does not.
        let _ = work.land(hook, link.as_ref());
    }
}

/// Whether `input` of a `hook start` came from a far kit (`session_log: []`).
pub(super) fn from_kit(input: &str) -> bool {
    matches!(
        serde_json::from_str::<Value>(input.trim()),
        Ok(Value::Object(event)) if matches!(SessionLog::of(&event).lies, Lies::WithTheSeat(_))
    )
}

/// A start whose recall is given takes up what the seat's sessions owe, the longest waiting first: `session`'s own
/// openings that had no end, the logs of killed sessions and of those its harness left, the ends the vault did not
/// acknowledge, and lines written after a last end. Any other session inside a turn is not touched. Each is told until
/// it is acknowledged: to import what stands already adds nothing.
pub(super) fn recover(hook: &Hook, session: Option<&str>, from_kit: bool) {
    let Some(folder) = hook.folder.as_deref() else {
        return;
    };
    // The recall's guard may already have dropped. Restore its absolute end before even
    // looking at the marks; recovery never gets a fresh wait to read the setting.
    let limit = hook.start_budget();
    let until = (hook.started + limit).min(Deadline::now() + share(limit));
    let _held = Deadline::enter(until);
    if Deadline::remaining() == Some(Duration::ZERO) {
        return;
    }
    // The harness that runs this start, as the start has just marked it.
    let runs = session
        .and_then(|own| Mark::read(folder, own))
        .map(|own| own.runs);
    let due: Vec<Mark> = Mark::all(folder)
        .into_iter()
        .take_while(|_| Deadline::remaining() != Some(Duration::ZERO))
        .filter_map(|mark| mark.due(folder, session, runs.as_deref(), from_kit))
        .collect();
    for mark in due {
        if Deadline::remaining() == Some(Duration::ZERO) {
            return;
        }
        let carried_unsure = mark.path().is_none() && mark.unsure_version.is_some();
        let mut work = Work::of(mark).in_folder(folder);
        let done = if carried_unsure {
            work.recover_unsure_carried(hook)
        } else {
            work.finish(hook)
        };
        match done {
            Ok(()) if !work.mark.owes() && Some(work.mark.session.as_str()) != session => {
                work.over(folder);
            }
            Ok(()) | Err(Miss::NoLog(_)) => {}
            Err(miss) => {
                work.missed(&miss);
                if !matches!(miss, Miss::This(_)) {
                    return;
                }
            }
        }
    }
}

/// How long a hook may keep its harness waiting: the seat's own setting, as a start and an end read it. More than a day
/// is a day, so that there is a moment at its end.
fn limit(hook: &Hook) -> Duration {
    if let Some(known) = hook.known_deadline.get() {
        return known;
    }
    let _held = Deadline::enter(Instant::now() + USUAL);
    let key = json!(stream::LIMIT).to_string();
    let read = tell(hook, hook.place.as_deref(), "setting.read", &key).ok();
    let set = stream::deadline_ms(read.as_ref().map(|done| &done["output"]));
    Duration::from_millis(set.min(86_400_000))
}

/// The part of a start's `limit` that goes to what is owed: from its own beginning, to the logs of killed sessions whose
/// turns it is about to close, so that the closing turn can name them; and again, once its recall is given, to all that
/// is left.
fn share(limit: Duration) -> Duration {
    limit * 3 / 10
}

/// Why the vault did not acknowledge a log.
#[derive(Debug, PartialEq, Eq)]
enum Miss {
    /// Its harness has written none yet.
    NoLog(String),
    /// This one was refused, or does not read.
    This(String),
    /// The vault links no such import, or not yet: it would take no other now.
    NotInForce(String),
    NoAnswer(String),
}

impl Miss {
    fn why(&self) -> &str {
        let (Miss::NoLog(why) | Miss::This(why) | Miss::NotInForce(why) | Miss::NoAnswer(why)) =
            self;
        why
    }

    /// One line on the standard error; none of a vault that does not link the import yet, for it fails no hook and
    /// every one of them would say it: the mark does, and whoever attaches the seat is told.
    fn say(&self, mark: &Mark, marked: bool) {
        if matches!(self, Miss::NotInForce(_)) {
            return;
        }
        let next = match (marked, mark.log.is_some()) {
            (true, true) => "it is marked for the seat's next start",
            (true, false) => "it is marked, for the seat's kit to hand over again",
            (false, _) => "the seat names no key folder to mark it in: `import` takes its folder",
        };
        eprintln!(
            "oneiron hook: the log of session {} and its links to the room are not all in the vault yet: {}; {next}",
            one_line(&mark.session, 200),
            one_line(self.why(), 400)
        );
    }
}

/// A turn of a room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Link {
    room: String,
    turn: String,
}

/// An unanswered post in `room`, optionally identified by the content-free BLAKE3 digest of its exact turn text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct UnsureTurn {
    room: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    digest: Option<String>,
}

/// A carried version whose last piece was told to the door with no answer yet: asked before
/// handing bytes again (A1) or at the seat's next start (A3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct UnsureVersion {
    harness: Harness,
    native: String,
    snapshot: String,
    total: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<Link>,
}

impl UnsureVersion {
    fn matches(&self, harness: Harness, native: &str, snapshot: &str, total: usize) -> bool {
        self.harness == harness
            && self.native == native
            && self.snapshot == snapshot
            && self.total == total
    }
}

/// A file as it stood when it was read: a line written since changes one or the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    bytes: u64,
    at: u64,
}

fn nanos(at: SystemTime) -> u64 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_nanos()).unwrap_or(u64::MAX)
}

impl Stamp {
    fn of(path: &Path) -> std::io::Result<Self> {
        let facts = fs::metadata(path)?;
        if !facts.is_file() {
            return Err(std::io::Error::other("it is no file"));
        }
        let at = facts.modified().map(nanos)?;
        Ok(Self {
            bytes: facts.len(),
            at,
        })
    }
}

/// THE MARK of a session's log in its seat's key folder. It has no field for a word of the log.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Mark {
    /// The session's whole id.
    session: String,
    /// When a hook of the session wrote it last, in nanoseconds since the epoch.
    at: u64,
    harness: Option<Harness>,
    root: Option<String>,
    /// Where the log lies on this machine; none when it lies on the seat's own, whose kit carries it.
    log: Option<String>,
    /// A hook's event named the log. One that no event named is looked for, and nothing is said when it is not there.
    named: bool,
    /// The place the seat's calls are told at.
    place: Option<String>,
    /// The machine and the harness's process, as an open mark names them.
    runs: String,
    /// The log as it stands, or a helper's, is not acknowledged.
    owed: bool,
    /// The turns the session does not name yet, and those it named last.
    links: Vec<Link>,
    bound: Vec<Link>,
    /// Legacy single-room field where a post of this session was told and not answered.
    unsure: Option<String>,
    /// Posts of this session that were told and not answered, with content-free turn digests.
    unsure_turns: Vec<UnsureTurn>,
    /// The log's own id of the session, the session as the vault names it, and the person it knows the seat as.
    native: Option<String>,
    graph: Option<String>,
    actor: Option<String>,
    /// Each file of the log as the vault acknowledged it.
    sent: BTreeMap<String, Stamp>,
    /// How many starts in a row the vault did not take it from, and when the last was.
    misses: u32,
    tried: u64,
    /// Why the vault did not take what is owed when it was last told.
    missed: Option<String>,
    /// Carried version whose last piece was told with no answer (never printed; cleared once kept).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unsure_version: Option<UnsureVersion>,
}

impl Mark {
    /// The file of a session's mark: its id in hex, as the other marks have it, or the digest of an id too long for a
    /// file's name.
    fn file(folder: &Path, session: &str) -> PathBuf {
        let mut name = hex::encode(session.as_bytes());
        if name.len() > 200 {
            name = hex::encode(&file_hash(session.as_bytes()));
        }
        folder.join(SESSION_LOGS).join(name)
    }

    fn read(folder: &Path, session: &str) -> Option<Self> {
        let mark = Self::parse(&Self::file(folder, session))?;
        (mark.session == session).then_some(mark)
    }

    /// The mark of the session the open marks name `name`, which cuts a long id.
    fn named(folder: &Path, name: &str) -> Option<Self> {
        let marks = || Self::all(folder).into_iter();
        Self::read(folder, name).or_else(|| marks().find(|mark| mark.name() == name))
    }

    fn parse(file: &Path) -> Option<Self> {
        let mark: Self = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
        (!mark.session.is_empty()).then_some(mark)
    }

    /// Every mark of the seat, the longest waiting first.
    fn all(folder: &Path) -> Vec<Self> {
        let files = fs::read_dir(folder.join(SESSION_LOGS));
        let mut marks: Vec<Self> = files
            .into_iter()
            .flatten()
            .flatten()
            .take_while(|_| Deadline::remaining() != Some(Duration::ZERO))
            .filter(|file| file.path().extension().is_none())
            .filter_map(|file| Self::parse(&file.path()))
            .collect();
        marks.sort_by_key(|mark| mark.at);
        marks
    }

    fn remove(&self, folder: &Path) {
        let _ = fs::remove_file(Self::file(folder, &self.session));
    }

    /// Writes the mark whole or not at all.
    fn write(&self, folder: &Path) {
        let file = Self::file(folder, &self.session);
        let staged = file.with_extension(format!("{}.part", std::process::id()));
        let written = fs::create_dir_all(folder.join(SESSION_LOGS))
            .and_then(|()| fs::write(&staged, json!(self).to_string()))
            .and_then(|()| fs::rename(&staged, &file));
        if let Err(e) = written {
            let _ = fs::remove_file(&staged);
            eprintln!(
                "oneiron hook: where the log of session {} lies is not marked: {e}",
                one_line(&self.session, 200)
            );
        }
    }

    /// The session as the open marks name it: one line of 200 characters at most.
    fn name(&self) -> String {
        session_named(Some(self.session.clone())).unwrap_or_default()
    }

    /// A hook of `session` says where its log lies, and which harness writes it.
    fn bind(&mut self, hook: &Hook, event: &SessionLog, session: &str, start: bool) {
        self.session = session.to_owned();
        self.at = nanos(SystemTime::now());
        self.harness = event.harness.or(self.harness);
        self.root = event.root.clone().or_else(|| self.root.take());
        self.named |= matches!(event.lies, Lies::Here(_) | Lies::WithTheSeat(_));
        match &event.lies {
            Lies::Unsaid => {}
            Lies::Perhaps(_) if self.log.is_some() => {}
            Lies::Here(path) | Lies::Perhaps(path) => {
                self.log = Some(path.to_string_lossy().into_owned());
            }
            Lies::WithTheSeat(_) => self.log = None,
        }
        self.place = hook.place.clone().or_else(|| self.place.take());
        if start || self.runs.is_empty() {
            let harness = marked_harness(&lineage());
            self.runs = format!("{MACHINE}{}\n{HARNESS}{harness}", this_machine());
        }
    }

    /// The turn an opening of the session opened is to be named.
    fn link(&mut self, open: &OpenMark) {
        if let (Some(room), Some(turn)) = (&open.room, &open.turn) {
            self.owe(room, turn);
        }
    }

    fn owe(&mut self, room: &str, turn: &str) {
        let link = Link {
            room: room.to_owned(),
            turn: turn.to_owned(),
        };
        if !turn.is_empty() && !self.links.contains(&link) && !self.bound.contains(&link) {
            self.links.push(link);
        }
    }

    fn has_unsure(&self) -> bool {
        self.unsure.is_some() || !self.unsure_turns.is_empty()
    }

    fn owes(&self) -> bool {
        self.owed || !self.links.is_empty() || self.has_unsure() || self.unsure_version.is_some()
    }

    /// How long ago a hook of the session wrote the mark, in seconds.
    fn age(&self) -> u64 {
        nanos(SystemTime::now()).saturating_sub(self.at) / 1_000_000_000
    }

    /// Whether the mark has waited past [`WAITED_DAYS`] without a hook of its session writing it.
    fn expired(&self) -> bool {
        self.age() > WAITED_DAYS * 86_400
    }

    /// State of the harness that ran the session, by the rule the open marks go by.
    fn harness_state(&self) -> HarnessState {
        let open = format!("{}\n{}\n{}\n", self.name(), self.at, self.runs);
        harness_state_on(&open, Some(self.age()), &this_machine())
    }

    /// Whether the harness that ran the session is confirmed gone on this machine.
    fn gone(&self) -> bool {
        matches!(self.harness_state(), HarnessState::Gone(_))
    }

    /// Whether the harness that ran the session is confirmed alive on this machine.
    fn lives(&self) -> bool {
        matches!(self.harness_state(), HarnessState::Lives)
    }

    /// The session's own log, where it lies on this machine now.
    fn path(&self) -> Option<PathBuf> {
        found(Path::new(self.log.as_deref()?))
    }

    /// Whether the file at `path` is as the vault acknowledged it.
    fn has(&self, path: &Path) -> bool {
        let sent = self.sent.get(&*path.to_string_lossy());
        sent.is_some() && Stamp::of(path).ok().as_ref() == sent
    }

    fn stands_as_sent(&self) -> bool {
        self.path().is_some_and(|path| self.has(&path))
    }

    /// The logs of the session's helpers that are not as the vault acknowledged them.
    fn helpers(&self) -> Vec<PathBuf> {
        let (Some(path), Some(native)) = (self.path(), &self.native) else {
            return Vec::new();
        };
        let mut logs = match self.harness {
            Some(Harness::Antigravity) => Vec::new(),
            Some(Harness::Codex) => codex_helpers(&path, native),
            _ => claude_helpers(&path, native),
        };
        logs.retain(|path| !self.has(path));
        logs
    }

    /// Whether the last starts' tries tell this one to leave the log alone for now.
    fn waits(&self) -> bool {
        let Some(over) = self.misses.checked_sub(TRIED_AT_ONCE) else {
            return false;
        };
        let since = nanos(SystemTime::now()).saturating_sub(self.tried) / 1_000_000_000;
        since < 60 << over.min(8)
    }

    /// Whether its harness, which still lives, has gone on from it to the session of a start that `runs` names the
    /// harness of. A process of Claude Code has one session at a time, and tells no hook that a turn was interrupted, nor
    /// that `/clear` ended the session: no end of it is to come. It may be taken up again, so its turn stays open, and
    /// once it is bound to that turn the rest of its log is its next hook's.
    fn left(&self, runs: Option<&str>) -> bool {
        let process = self.runs.lines().find_map(|l| l.strip_prefix(HARNESS));
        // `<pid>/<its start time>`; at the far end of an ssh, or when none was read, no process is named.
        process.is_some_and(|process| process.contains('/'))
            && runs == Some(self.runs.as_str())
            && self.harness.is_none_or(|h| h == Harness::ClaudeCode)
            && !self.links.is_empty()
    }

    /// This mark as a start of `session`, which the harness `runs` runs, is to take it up now; none when there is nothing
    /// to do, or it is not this start's to do.
    fn due(
        mut self,
        folder: &Path,
        session: Option<&str>,
        runs: Option<&str>,
        from_kit: bool,
    ) -> Option<Self> {
        let own = session == Some(self.session.as_str());
        if self.path().is_none() {
            // It lies with the seat, whose kit hands it over, or its harness wrote none.
            // Expiry and settled cleanup run BEFORE A3 and regardless of back-off (`waits()`).
            let closed = !open_file(folder, &self.name()).exists();
            let can_let_go = self.gone()
                || self.expired() && (self.log.is_none() || !self.lives())
                || closed && self.log.is_none() && !self.owes() && !self.lives();
            if !own && can_let_go && self.let_go(folder) {
                return None;
            }
            // A3: at a start with no kit, ask whether a carried version whose last piece had no answer landed.
            if !from_kit && self.unsure_version.is_some() && !self.waits() {
                return Some(self);
            }
            return None;
        }
        if !own && let Some((open, gone)) = standing(folder, &self.name()) {
            self.link(&open);
            // Inside a turn, its own end hands it over. Gone, its turn could not be closed; its log goes all the same.
            if !gone && !self.left(runs) {
                return None;
            }
            self.owed = true;
        }
        if self.waits() {
            return None;
        }
        if own {
            // The turn this start has opened, or goes on with, is its own end's.
            return (self.owed || self.has_unsure() || self.unsure_version.is_some())
                .then_some(self);
        }
        if !self.owes() {
            if !self.gone() && (self.lives() || !self.expired()) {
                return None;
            }
            if self.stands_as_sent() && self.helpers().is_empty() {
                self.remove(folder);
                return None;
            }
            // Never sent (its start did not reach the vault), or written on after its last end.
            self.owed = true;
        }
        Some(self)
    }

    /// No log of the session lies on this machine: its mark goes when no hook named one, or nothing is owed to the kit
    /// that carries it (and its turn is closed), and after [`WAITED_DAYS`] in any case. Returns `true` when removed.
    fn let_go(&self, folder: &Path) -> bool {
        let closed = !open_file(folder, &self.name()).exists();
        if !self.named || closed && self.log.is_none() && !self.owes() {
            self.remove(folder);
            true
        } else if self.expired() {
            self.remove(folder);
            eprintln!(
                "oneiron hook: the log of session {} did not come in {WAITED_DAYS} days: its mark is let go",
                one_line(&self.session, 200)
            );
            true
        } else {
            false
        }
    }
}

/// How many seconds ago the file at `path` changed.
fn seconds_since(path: &Path) -> Option<u64> {
    let changed = fs::metadata(path).and_then(|facts| facts.modified()).ok()?;
    let since = SystemTime::now().duration_since(changed).ok()?;
    Some(since.as_secs())
}

/// What one hook does of a session's mark.
#[derive(Default)]
struct Work {
    folder: Option<PathBuf>,
    mark: Mark,
    /// What a kit carried, when the log does not lie here.
    carried: Option<Carried>,
    /// The session's own log once it is read: what is bound to a turn is what was handed over before it.
    log: Option<Log>,
    closing: bool,
    /// The end has handed the log over, or tried to.
    told: bool,
    miss: Option<Miss>,
    /// When the end's time runs out.
    until: Option<Instant>,
}

impl Work {
    fn of(mark: Mark) -> Self {
        Self {
            mark,
            ..Self::default()
        }
    }

    fn in_folder(mut self, folder: &Path) -> Self {
        self.folder = Some(folder.to_owned());
        self
    }

    /// Writes the mark back, unless a hook of its own session has written it since.
    fn keep(&self) {
        if let Some(folder) = self.folder.as_deref().filter(|f| self.stands(f)) {
            self.mark.write(folder);
        }
    }

    fn stands(&self, folder: &Path) -> bool {
        Mark::read(folder, &self.mark.session).is_none_or(|now| now.at == self.mark.at)
    }

    /// What the vault did not acknowledge stays marked, with the reason.
    fn missed(&mut self, miss: &Miss) {
        self.mark.missed = Some(one_line(miss.why(), 400));
        self.keep();
        miss.say(&self.mark, self.folder.is_some());
    }

    /// Nothing is owed: a session whose turn is closed and whose harness is gone (or a carried/expired mark whose
    /// harness is not live here) needs its mark no more.
    fn over(&self, folder: &Path) {
        let closed = !open_file(folder, &self.mark.name()).exists();
        let done = self.mark.gone()
            || !self.mark.lives() && (self.mark.log.is_none() || self.mark.expired());
        if closed && done && self.stands(folder) {
            self.mark.remove(folder);
        }
    }

    /// The end's one try at the log before the room has its turn.
    fn first(&mut self, hook: &Hook) {
        self.told = true;
        if self.closing {
            return;
        }
        match &self.carried {
            Some(Carried::Deferred | Carried::MarkOnly) => return,
            Some(Carried::Files(files))
                if files.len() == 1 && (files[0].piece.is_some() || files[0].helper) =>
            {
                return;
            }
            _ => {}
        }
        self.miss = self.land(hook, None).err();
    }

    /// Hands the session's own log over, bound to `link` when there is one, and marks what the vault acknowledged.
    fn land(&mut self, hook: &Hook, link: Option<&Link>) -> Result<(), Miss> {
        let log = match self.log.take() {
            Some(log) => log,
            None => self.read()?,
        };
        let landed = hand(hook, &self.mark, &log, link);
        if let Ok((graph, actor)) = &landed {
            self.mark.native = Some(log.native.clone());
            self.mark.harness = Some(log.harness);
            self.mark.graph = Some(graph.clone());
            self.mark.actor = actor.clone().or_else(|| self.mark.actor.take());
            self.mark.owed = false;
            if let Some(stamp) = log.stamp {
                self.mark.sent.insert(log.name.clone(), stamp);
            }
            if let Some(link) = link {
                self.mark.links.retain(|owed| owed != link);
                self.mark.bound.push(link.clone());
                let old = self.mark.bound.len().saturating_sub(BOUND_KEPT);
                self.mark.bound.drain(..old);
            }
            self.keep();
        }
        self.log = Some(log);
        landed.map(|_| ())
    }

    /// The session's own log, as it stands now.
    fn read(&self) -> Result<Log, Miss> {
        if let Some(Carried::Files(files)) = &self.carried {
            let file = files
                .first()
                .ok_or_else(|| Miss::NoLog("the seat's kit carried no log".into()))?;
            return Log::of(&self.mark, &file.name, file.bytes.clone(), None);
        }
        let path = self.mark.path().ok_or_else(|| {
            let named = self.mark.log.as_deref().unwrap_or("that no hook named");
            Miss::NoLog(match over_ssh() {
                true => format!("the log {named} is not on this machine, and its kit carried none"),
                false => format!("the log {named} is not there"),
            })
        })?;
        Log::read(&self.mark, &path)
    }

    fn count_miss(&mut self, miss: &Miss) {
        if matches!(miss, Miss::This(_) | Miss::NoAnswer(_)) {
            self.mark.misses = self.mark.misses.saturating_add(1);
            self.mark.tried = nanos(SystemTime::now());
        }
    }

    /// All that is owed. What is not acknowledged stays owed, for a start.
    fn finish(&mut self, hook: &Hook) -> Result<(), Miss> {
        let done = self.all(hook);
        self.mark.owed = done.is_err();
        match &done {
            Ok(()) => {
                self.mark.unsure_version = None;
                self.mark.misses = 0;
                self.mark.missed = None;
            }
            Err(miss) => self.count_miss(miss),
        }
        self.keep();
        done
    }

    /// The log as it stands, the turns the session is to name, and its helpers' logs.
    fn all(&mut self, hook: &Hook) -> Result<(), Miss> {
        if self.mark.unsure_turns.iter().any(|u| u.digest.is_some()) {
            self.reconcile(hook)?;
        }
        let owed = self.mark.owed || self.mark.has_unsure() || self.mark.unsure_version.is_some();
        if owed && (self.carried.is_some() || !self.mark.stands_as_sent()) {
            let link = self.mark.links.first().cloned();
            self.land(hook, link.as_ref())?;
        }
        if self.mark.has_unsure() {
            self.reconcile(hook)?;
        }
        while let Some(link) = self.mark.links.first().cloned() {
            self.land(hook, Some(&link))?;
        }
        self.helpers(hook)
    }

    /// A post that was not answered may stand: the room's newest page says so, by the posted turn's content-free
    /// digest (which works even when `import.session` also failed before the post) and/or by `transcript: <graph>`.
    /// An entry without a match key stays pending until `graph` is known; nothing is posted a second time.
    fn reconcile(&mut self, hook: &Hook) -> Result<(), Miss> {
        if let Some(room) = self.mark.unsure.take() {
            let legacy = UnsureTurn { room, digest: None };
            if !self.mark.unsure_turns.contains(&legacy) {
                self.mark.unsure_turns.push(legacy);
            }
        }
        if self.mark.unsure_turns.is_empty() {
            return Ok(());
        }
        let graph = self.mark.graph.clone();
        let place = self.mark.place.clone().or_else(|| hook.place.clone());
        let mut pages: BTreeMap<String, Value> = BTreeMap::new();
        let entries = self.mark.unsure_turns.clone();
        let mut pending = Vec::new();
        let mut checked_any = false;
        for entry in entries {
            if entry.digest.is_none() && graph.is_none() {
                pending.push(entry);
                continue;
            }
            if !pages.contains_key(&entry.room) {
                let args = newest_room_args(&entry.room, &Value::Null, None);
                let page = tell(hook, place.as_deref(), "talk.read.room", &args)?;
                pages.insert(entry.room.clone(), page);
            }
            self.match_unsure_page(&entry, &pages[&entry.room], graph.as_deref());
            checked_any = true;
        }
        if checked_any {
            self.mark.unsure_turns = pending;
            self.keep();
        }
        Ok(())
    }

    fn match_unsure_page(&mut self, entry: &UnsureTurn, page: &Value, graph: Option<&str>) {
        let me = page.pointer("/receipt/actor/id");
        let turns = page.pointer("/output/turns").and_then(Value::as_array);
        let transcript_line = graph.map(|g| format!("{TRANSCRIPT}{g}"));
        let mut matched_digest = false;
        for turn in turns.into_iter().flatten() {
            if !me.is_none_or(|me| turn["row"]["author"] == *me) {
                continue;
            }
            let id = turn["turn"].as_str().unwrap_or_default();
            let whole = whole_text(turn);
            if transcript_line
                .as_deref()
                .is_some_and(|name| whole.lines().any(|line| line == name))
            {
                self.mark.owe(&entry.room, id);
            }
            if !matched_digest
                && entry
                    .digest
                    .as_deref()
                    .is_some_and(|digest| turn_digest_str(&whole) == digest)
            {
                let link = Link {
                    room: entry.room.clone(),
                    turn: id.to_owned(),
                };
                if !self.mark.bound.contains(&link) {
                    self.mark.owe(&entry.room, id);
                    matched_digest = true;
                }
            }
        }
    }

    /// A3: at a seat's start with no kit, asks whether a carried version whose last piece went
    /// unanswered already landed in the vault. Only `AskOutcome::Kept` clears the mark; any
    /// non-kept answer or door miss follows the same miss/back-off/stop rules as [`Work::finish`].
    fn recover_unsure_carried(&mut self, hook: &Hook) -> Result<(), Miss> {
        let Some(unsure) = self.mark.unsure_version.clone() else {
            return Ok(());
        };
        let place = self.mark.place.clone().or_else(|| hook.place.clone());
        let ask_link = unsure
            .link
            .clone()
            .filter(|l| self.mark.links.contains(l))
            .or_else(|| self.mark.links.first().cloned());
        let done = match ask_session(
            hook,
            place.as_deref(),
            unsure.harness,
            &unsure.native,
            &unsure.snapshot,
            unsure.total,
            ask_link.as_ref(),
        ) {
            Ok(AskOutcome::Kept { session, actor }) => {
                self.mark.unsure_version = None;
                self.finish_kept_links(hook, place.as_deref(), &unsure, (session, actor), ask_link)
            }
            Ok(AskOutcome::Next(offset)) => Err(Miss::This(format!(
                "{SESSION_IMPORT}: version not kept yet (next {offset})"
            ))),
            Ok(AskOutcome::Unknown) => Err(Miss::This(format!(
                "{SESSION_IMPORT}: ask answer not recognized"
            ))),
            Err(miss) => Err(miss),
        };
        if let Err(miss) = &done {
            self.count_miss(miss);
            self.keep();
        }
        done
    }

    /// Binds the kept version's first turn and asks for any further owed turns on the same version.
    /// Propagates every door miss so none is hidden; on `NoAnswer`/`NotInForce`, keeps
    /// `unsure_version` pointed at the remaining turn so a later start can ask again once the door
    /// or `import` is back.
    fn finish_kept_links(
        &mut self,
        hook: &Hook,
        place: Option<&str>,
        unsure: &UnsureVersion,
        landed: (String, Option<String>),
        ask_link: Option<Link>,
    ) -> Result<(), Miss> {
        let mut next =
            self.finish_carried_piece(hook, unsure.harness, &unsure.native, landed, ask_link)?;
        while let Some(more) = next {
            match ask_session(
                hook,
                place,
                unsure.harness,
                &unsure.native,
                &unsure.snapshot,
                unsure.total,
                Some(&more),
            ) {
                Ok(AskOutcome::Kept { session, actor }) => {
                    next = self.finish_carried_piece(
                        hook,
                        unsure.harness,
                        &unsure.native,
                        (session, actor),
                        Some(more),
                    )?;
                }
                Ok(AskOutcome::Next(_) | AskOutcome::Unknown) => break,
                Err(miss @ (Miss::NoAnswer(_) | Miss::NotInForce(_))) => {
                    self.mark.unsure_version = Some(UnsureVersion {
                        link: Some(more),
                        ..unsure.clone()
                    });
                    return Err(miss);
                }
                Err(miss) => return Err(miss),
            }
        }
        Ok(())
    }

    /// Asks the door whether `(harness, native, piece.snapshot, piece.total)` already landed with
    /// `*link` bound. Returns `Ok(Some(settled))` when the ask resolves this crossing (KEPT, or a
    /// NEXT offset outside this piece), or `Ok(None)` to proceed passing bytes from `*sub`.
    #[allow(clippy::too_many_arguments)]
    fn ask_before_piece(
        &mut self,
        hook: &Hook,
        place: Option<&str>,
        harness: Harness,
        native: &str,
        piece: &CarriedPiece,
        piece_len: usize,
        link: &mut Option<Link>,
        sub: &mut usize,
        helper: bool,
    ) -> Result<Option<Settled>, Miss> {
        loop {
            match ask_session(
                hook,
                place,
                harness,
                native,
                &piece.snapshot,
                piece.total,
                link.as_ref(),
            ) {
                Ok(AskOutcome::Kept { session, actor }) => {
                    if helper {
                        return Ok(Some(Settled::Kept));
                    }
                    self.mark.unsure_version = None;
                    let next_link = self.finish_carried_piece(
                        hook,
                        harness,
                        native,
                        (session, actor),
                        link.take(),
                    )?;
                    if next_link.is_none() {
                        return Ok(Some(Settled::Kept));
                    }
                    *link = next_link;
                }
                Ok(AskOutcome::Next(next)) => {
                    if !helper {
                        self.mark.unsure_version = None;
                        self.keep();
                    }
                    if next < piece.offset || next >= piece.offset + piece_len {
                        return Ok(Some(Settled::Next {
                            offset: next,
                            snapshot: piece.snapshot.clone(),
                        }));
                    }
                    *sub = next - piece.offset;
                    return Ok(None);
                }
                Err(miss @ Miss::NotInForce(_)) => return Err(miss),
                Ok(AskOutcome::Unknown)
                | Err(Miss::This(_) | Miss::NoAnswer(_) | Miss::NoLog(_)) => return Ok(None),
            }
        }
    }

    /// Hands one carried resumable piece over to `import.session`: `Settled::Next` until the door has the whole
    /// version. A call names one turn, so the piece that landed it is told again for each other turn that is owed.
    fn land_carried_piece(&mut self, hook: &Hook, file: CarriedFile) -> Result<Settled, Miss> {
        let piece = file.piece.expect("carried piece");
        let identity = piece.head.as_deref().unwrap_or(&file.bytes);
        let (harness, native, parent) =
            whose(&self.mark, &file.name, identity).map_err(Miss::This)?;
        let is_final = piece.offset + file.bytes.len() >= piece.total;
        if !file.helper && is_final && self.mark.unsure_turns.iter().any(|u| u.digest.is_some()) {
            self.reconcile(hook)?;
        }
        // With every piece, as in [`hand`]: a door that has the whole version already lands it at any of them.
        let mut link = if file.helper {
            None
        } else {
            self.mark.links.first().cloned()
        };
        let place = self.mark.place.clone().or_else(|| hook.place.clone());
        let project = project_of(place.as_deref());
        let mut sub = 0_usize;

        // A1: before passing on a piece of a version whose last piece was told with no answer,
        // ask the door first.
        let should_ask = !file.helper
            && self
                .mark
                .unsure_version
                .as_ref()
                .is_some_and(|u| u.matches(harness, &native, &piece.snapshot, piece.total));
        if should_ask
            && let Some(settled) = self.ask_before_piece(
                hook,
                place.as_deref(),
                harness,
                &native,
                &piece,
                file.bytes.len(),
                &mut link,
                &mut sub,
                false,
            )?
        {
            return Ok(settled);
        }

        while sub < file.bytes.len() {
            let end = file.bytes.len().min(sub + PIECE);
            let sub_offset = piece.offset + sub;
            let sub_is_final = sub_offset + (end - sub) >= piece.total;
            if !file.helper && sub_is_final {
                self.mark.unsure_version = Some(UnsureVersion {
                    harness,
                    native: native.clone(),
                    snapshot: piece.snapshot.clone(),
                    total: piece.total,
                    link: link.clone(),
                });
                self.keep();
            }
            let args = Args {
                harness,
                native: &native,
                parent: parent.as_deref(),
                bytes: &file.bytes[sub..end],
                piece: Some(Piece {
                    snapshot: &piece.snapshot,
                    offset: sub_offset,
                    total: piece.total,
                }),
                link: link.as_ref(),
                project: project.as_deref(),
                actor: self.mark.actor.as_deref(),
            };
            let args = serde_json::to_string(&args).expect("plain data");
            let done = match tell(hook, place.as_deref(), SESSION_IMPORT, &args) {
                Ok(done) => done,
                Err(Miss::This(ref why)) if sub_offset > 0 && why.contains("input_unreadable") => {
                    // A2: before telling a kit to rewind to byte 0, ask whether this version stands.
                    if !file.helper {
                        self.mark.unsure_version = None;
                        self.keep();
                    }
                    let mut rewind_sub = sub;
                    if let Some(settled) = self.ask_before_piece(
                        hook,
                        place.as_deref(),
                        harness,
                        &native,
                        &piece,
                        file.bytes.len(),
                        &mut link,
                        &mut rewind_sub,
                        file.helper,
                    )? {
                        return Ok(settled);
                    }
                    if rewind_sub < sub {
                        return Ok(Settled::Next {
                            offset: piece.offset + rewind_sub,
                            snapshot: piece.snapshot,
                        });
                    }
                    // Staged chunks on the door are behind this offset, as when it let them go once they landed for
                    // the turn before: rewind the kit to byte 0.
                    return Ok(Settled::Next {
                        offset: 0,
                        snapshot: piece.snapshot,
                    });
                }
                Err(miss) => {
                    if !file.helper && !matches!(miss, Miss::NoAnswer(_)) {
                        self.mark.unsure_version = None;
                        self.keep();
                    }
                    return Err(miss);
                }
            };
            if let Some(next) = done["output"]["next"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                && next < piece.total
            {
                if !file.helper && self.mark.unsure_version.is_some() {
                    self.mark.unsure_version = None;
                    self.keep();
                }
                if next >= piece.offset + file.bytes.len() || next < sub_offset {
                    if !file.helper {
                        self.mark.misses = 0;
                        self.mark.missed = None;
                        self.keep();
                    }
                    return Ok(Settled::Next {
                        offset: next,
                        snapshot: piece.snapshot,
                    });
                }
                if next > sub_offset {
                    sub = next - piece.offset;
                    continue;
                }
                return Err(Miss::This(format!(
                    "{SESSION_IMPORT}: the door stays at byte {next} of {}",
                    piece.total
                )));
            }
            let landed = landed_session(&done)?;
            if file.helper {
                return Ok(Settled::Kept);
            }
            self.mark.unsure_version = None;
            link = self.finish_carried_piece(hook, harness, &native, landed, link)?;
            if link.is_none() {
                return Ok(Settled::Kept);
            }
        }
        Err(Miss::This(format!(
            "{SESSION_IMPORT}: carried piece ended without confirmation"
        )))
    }

    /// Marks what the door acknowledged of a carried version, and `link` as bound when the call named it. Answers the
    /// next turn that is owed: a post left unsure may be found in the room only now that the session has its name.
    fn finish_carried_piece(
        &mut self,
        hook: &Hook,
        harness: Harness,
        native: &str,
        (graph, actor): (String, Option<String>),
        link: Option<Link>,
    ) -> Result<Option<Link>, Miss> {
        self.mark.native = Some(native.to_owned());
        self.mark.harness = Some(harness);
        self.mark.graph = Some(graph);
        self.mark.actor = actor.or_else(|| self.mark.actor.take());
        if let Some(link) = link {
            self.mark.links.retain(|owed| *owed != link);
            self.mark.bound.push(link);
            let old = self.mark.bound.len().saturating_sub(BOUND_KEPT);
            self.mark.bound.drain(..old);
        }
        if self.mark.has_unsure() {
            self.reconcile(hook)?;
        }
        let next = self.mark.links.first().cloned();
        self.mark.owed = next.is_some();
        self.mark.misses = 0;
        self.mark.missed = None;
        self.keep();
        Ok(next)
    }

    /// Hands one carried whole helper log over without altering the main session's mark or room links.
    fn land_carried_helper(&mut self, hook: &Hook, file: CarriedFile) -> Result<Settled, Miss> {
        let log = Log::of(&self.mark, &file.name, file.bytes, None)?;
        hand(hook, &self.mark, &log, None)?;
        Ok(Settled::Kept)
    }

    /// The logs of the session's helpers, which may have no hook of their own, each under its own name with the session
    /// that started it. One the vault has as it stands is not told again, and one it does not take leaves the others to
    /// go.
    fn helpers(&mut self, hook: &Hook) -> Result<(), Miss> {
        let mark = self.mark.clone();
        let carried = match self.carried.take() {
            Some(Carried::Files(files)) => files,
            _ => Vec::new(),
        };
        let carried = carried.into_iter().skip(1);
        let carried = carried.map(|file| Log::of(&mark, &file.name, file.bytes, None));
        let here = mark.helpers().into_iter();
        // One log in hand at a time.
        let logs = carried.chain(here.map(|path| Log::read(&mark, &path)));
        let mut missed = Ok(());
        for log in logs {
            let landed = log.and_then(|log| {
                hand(hook, &mark, &log, None)?;
                Ok((log.name, log.stamp))
            });
            match landed {
                Ok((name, stamp)) => {
                    let stamp = stamp.map(|stamp| (name, stamp));
                    self.mark.sent.extend(stamp);
                }
                Err(Miss::NoLog(_)) => {}
                Err(miss @ Miss::This(_)) => missed = Err(miss),
                Err(miss) => return Err(miss),
            }
        }
        missed
    }
}

/// A log as it is handed over: whose it is, and every byte of it.
struct Log {
    harness: Harness,
    /// The harness's own id of the session.
    native: String,
    /// The session a helper ran in, or the thread a fork was made from.
    parent: Option<String>,
    bytes: Vec<u8>,
    /// Its path here, and how it stood when it was read; no stamp for one a kit carried.
    name: String,
    stamp: Option<Stamp>,
}

impl Log {
    fn read(mark: &Mark, path: &Path) -> Result<Self, Miss> {
        let unread = |e| Miss::This(format!("the log {} does not read: {e}", path.display()));
        // The stamp first: a line written while the bytes are read shows as written after them.
        let stamp = Stamp::of(path).map_err(unread)?;
        let bytes = fs::read(path).map_err(unread)?;
        let stamp = Stamp {
            bytes: bytes.len() as u64,
            ..stamp
        };
        Self::of(mark, path, bytes, Some(stamp))
    }

    /// The log at `path` of the session `mark` is of, or of a helper of it.
    fn of(mark: &Mark, path: &Path, bytes: Vec<u8>, stamp: Option<Stamp>) -> Result<Self, Miss> {
        if bytes.is_empty() {
            let why = format!("the log {} holds nothing yet", path.display());
            return Err(Miss::NoLog(why));
        }
        let (harness, native, parent) = whose(mark, path, &bytes).map_err(Miss::This)?;
        Ok(Self {
            harness,
            native,
            parent,
            bytes,
            name: path.to_string_lossy().into_owned(),
            stamp,
        })
    }
}

/// Antigravity's folder of a conversation's logs, under the conversation's own.
const BRAIN_LOGS: &str = ".system_generated/logs";

/// The harness that wrote the log at `path`, its own id of the session, and the session it came from.
fn whose(
    mark: &Mark,
    path: &Path,
    bytes: &[u8],
) -> Result<(Harness, String, Option<String>), String> {
    let stem = path.file_stem().and_then(OsStr::to_str).unwrap_or_default();
    let folder = |up: usize| path.ancestors().nth(up)?.file_name()?.to_str();
    let brain = path.parent().is_some_and(|logs| logs.ends_with(BRAIN_LOGS));
    if brain || mark.harness == Some(Harness::Antigravity) {
        let native = brain.then(|| folder(3)).flatten().unwrap_or(&mark.session);
        let parent = mark.root.clone().filter(|root| root != native);
        return Ok((Harness::Antigravity, native.to_owned(), parent));
    }
    let rollout = stem.starts_with("rollout-");
    let thread = Thread::of(bytes, rollout);
    if rollout || thread.is_some() {
        let Some(thread) = thread else {
            return Ok((Harness::Codex, stem.to_owned(), None));
        };
        // Another session's rollout is not handed over for this one; a helper's says that this one spawned it.
        let known = [Some(&thread.id), thread.session.as_ref()].contains(&Some(&mark.session));
        if !known && thread.spawned_by.is_none() {
            return Err(format!(
                "the rollout {} is of the session {}",
                path.display(),
                one_line(&thread.id, 200)
            ));
        }
        let parent = thread.spawned_by.or(thread.forked_from);
        return Ok((Harness::Codex, thread.id, parent));
    }
    let harness = mark.harness.unwrap_or(Harness::ClaudeCode);
    if stem.starts_with("agent-") && harness == Harness::ClaudeCode {
        // Its session's folder holds `subagents/`; an older release kept it beside the session its lines name.
        let above = path
            .ancestors()
            .find(|folder| folder.ends_with("subagents"));
        let parent = above
            .and_then(|folder| folder.parent()?.file_name()?.to_str())
            .map(str::to_owned)
            .or_else(|| claude_session(bytes))
            .unwrap_or_else(|| mark.session.clone());
        return Ok((harness, stem.to_owned(), Some(parent)));
    }
    // The file is named after its session. A name that is no session's id, in an event that gives one, says nothing.
    let own = stem == mark.session || uuid(stem) || mark.session.is_empty();
    let own = own || claude_session(bytes).as_deref() == Some(stem);
    let native = if own { stem } else { &mark.session };
    Ok((harness, native.to_owned(), None))
}

fn uuid(text: &str) -> bool {
    let groups: Vec<usize> = text.split('-').map(str::len).collect();
    let hex = |c: char| c == '-' || c.is_ascii_hexdigit();
    groups == [8, 4, 4, 4, 12] && text.chars().all(hex)
}

/// The lines of a log that hold a record.
fn records(bytes: &[u8]) -> impl Iterator<Item = Value> {
    let lines = bytes.split(|b| *b == b'\n');
    lines.filter_map(|line| serde_json::from_slice(line).ok())
}

/// The text at `pointer` in a record, when it holds one.
fn text(record: &Value, pointer: &str) -> Option<String> {
    let text = record.pointer(pointer)?.as_str()?;
    (!text.is_empty()).then(|| text.to_owned())
}

/// The session a Claude Code log's lines say they are of.
fn claude_session(bytes: &[u8]) -> Option<String> {
    records(bytes).find_map(|line| text(&line, "/sessionId"))
}

/// What the first line of a Codex rollout says of its thread. No later line is asked: a fork goes on with a copy of its
/// parent's lines, the parent's own first line among them.
struct Thread {
    id: String,
    session: Option<String>,
    /// The thread that started it as a helper.
    spawned_by: Option<String>,
    forked_from: Option<String>,
}

impl Thread {
    /// `rollout`: the file is named as one, and an older release's first line is the record itself.
    fn of(bytes: &[u8], rollout: bool) -> Option<Self> {
        let first = bytes
            .split(|b| *b == b'\n')
            .find(|line| !line.trim_ascii().is_empty())?;
        let first: Value = serde_json::from_slice(first).ok()?;
        let meta = match first["type"].as_str() {
            Some("session_meta") => &first["payload"],
            None if rollout => &first,
            _ => return None,
        };
        let session = text(meta, "/session_id");
        Some(Self {
            id: text(meta, "/id").or_else(|| session.clone())?,
            session,
            spawned_by: text(meta, "/parent_thread_id")
                .or_else(|| text(meta, "/source/subagent/thread_spawn/parent_thread_id")),
            forked_from: text(meta, "/forked_from_id"),
        })
    }

    /// The thread of the rollout at `path`, of which no more than the first line is read.
    fn at(path: &Path) -> Option<Self> {
        let mut first = Vec::new();
        let file = BufReader::new(fs::File::open(path).ok()?);
        let read = file.take(WHOLE as u64).read_until(b'\n', &mut first);
        read.ok().and_then(|_| Self::of(&first, true))
    }
}

/// The log that was named `path`, where it lies now. Antigravity's whole log lies beside the one its hooks name; Claude
/// Code's lies under the folder its session went on in.
fn found(path: &Path) -> Option<PathBuf> {
    let folder = path.parent()?;
    if folder.ends_with(BRAIN_LOGS) {
        let whole = folder.join("transcript_full.jsonl");
        if whole.is_file() {
            return Some(whole);
        }
    }
    if path.is_file() {
        return Some(path.to_owned());
    }
    let projects = folder.parent().filter(|p| p.ends_with("projects"))?;
    let entries = fs::read_dir(projects).ok()?.flatten();
    entries
        .filter_map(|entry| Some(entry.path().join(path.file_name()?)))
        .find(|path| path.is_file())
}

/// The `.jsonl` files right in `folder` whose names begin with `prefix`, in their order. No link is followed.
fn logs_in(folder: &Path, prefix: &str) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut logs: Vec<PathBuf> = entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "jsonl"))
        .filter(|path| {
            path.file_name()
                .and_then(OsStr::to_str)
                .is_some_and(|name| name.starts_with(prefix))
        })
        .collect();
    logs.sort();
    logs
}

/// The folders right in `folder`, in their order. No link is followed.
fn folders_in(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut folders: Vec<PathBuf> = entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();
    folders.sort();
    folders
}

/// The logs of the helpers of the Claude Code session at `path`: under its own folder, or, of an older release, beside
/// it with lines that name it.
fn claude_helpers(path: &Path, native: &str) -> Vec<PathBuf> {
    let mut logs = Vec::new();
    let mut folders = vec![path.with_extension("").join("subagents")];
    while let Some(folder) = folders.pop() {
        logs.extend(logs_in(&folder, "agent-"));
        folders.extend(folders_in(&folder));
    }
    logs.sort();
    let beside = path
        .parent()
        .map(|p| logs_in(p, "agent-"))
        .unwrap_or_default();
    logs.extend(beside.into_iter().filter(|path| {
        let first = fs::File::open(path).ok().and_then(|file| {
            let mut line = Vec::new();
            let mut file = BufReader::new(file).take(WHOLE as u64);
            file.read_until(b'\n', &mut line).ok()?;
            claude_session(&line)
        });
        first.as_deref() == Some(native)
    }));
    logs
}

/// The rollouts of the threads the Codex session at `path` started, and of those they started: each names the thread
/// that spawned it. They lie by the day they began, so none is older than the session's own day.
fn codex_helpers(path: &Path, native: &str) -> Vec<PathBuf> {
    let Some(day) = path.parent() else {
        return Vec::new();
    };
    let numbers = |folder: &Path| {
        let name = folder.file_name().and_then(OsStr::to_str);
        name.is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()))
    };
    let mut days = vec![day.to_owned()];
    if day.ancestors().take(3).all(numbers)
        && let Some(root) = day.ancestors().nth(3)
    {
        let later = folders_in(root).into_iter().flat_map(|y| folders_in(&y));
        days = later.flat_map(|month| folders_in(&month)).collect();
        days.retain(|other| other.as_path() >= day);
    }
    let mut family = BTreeSet::from([native.to_owned()]);
    let rollouts = days.iter().flat_map(|day| logs_in(day, "rollout-"));
    rollouts
        .filter(|other| other != path)
        .filter(|other| {
            let Some(thread) = Thread::at(other) else {
                return false;
            };
            let ours = thread
                .spawned_by
                .is_some_and(|parent| family.contains(&parent));
            ours && family.insert(thread.id)
        })
        .collect()
}

/// The arguments of [`SESSION_IMPORT`]: a log's bytes, all of them or one piece, and what the seat knows of the work
/// by itself. What the log says is the vault's to read; who may read it is not the seat's to say.
#[derive(Serialize)]
struct Args<'a> {
    harness: Harness,
    native: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent: Option<&'a str>,
    bytes: &'a [u8],
    #[serde(flatten)]
    piece: Option<Piece<'a>>,
    #[serde(flatten)]
    link: Option<&'a Link>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    actor: Option<&'a str>,
}

/// Where a piece lies in the version of the log it was cut from.
#[derive(Clone, Copy, Serialize)]
struct Piece<'a> {
    snapshot: &'a str,
    offset: usize,
    total: usize,
}

/// The arguments of a carried-log ask on [`SESSION_IMPORT`]: the version's name and optional turn,
/// NO bytes (`bytes: []`) and NO `offset`.
#[derive(Serialize)]
struct AskArgs<'a> {
    harness: Harness,
    native: &'a str,
    bytes: &'a [u8],
    snapshot: &'a str,
    total: usize,
    #[serde(flatten)]
    link: Option<&'a Link>,
}

/// What the door answered to a carried-log ask: only `Kept` clears a mark or skips sending bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum AskOutcome {
    Kept {
        session: String,
        actor: Option<String>,
    },
    Next(usize),
    Unknown,
}

/// Parses a `done` door answer to a carried-log ask. Door misses (`NoAnswer`, `NotInForce`,
/// `This`) propagate as `Err(Miss)` so no caller loses them inside `AskOutcome::Unknown`.
fn parse_ask_answer(answer: Result<Value, Miss>, total: usize) -> Result<AskOutcome, Miss> {
    let done = answer?;
    let Some(obj) = done["output"].as_object() else {
        return Ok(AskOutcome::Unknown);
    };
    let has_session = obj.get("session").is_some_and(|v| !v.is_null());
    let has_added = obj.get("added").is_some_and(|v| !v.is_null());
    let has_next = obj.get("next").is_some_and(|v| !v.is_null());
    if has_next {
        if has_session || has_added {
            return Ok(AskOutcome::Unknown);
        }
        return Ok(obj
            .get("next")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n < total)
            .map_or(AskOutcome::Unknown, AskOutcome::Next));
    }
    if has_session && has_added {
        let session = obj
            .get("session")
            .and_then(Value::as_str)
            .map(|id| one_line(id, 400))
            .filter(|id| !id.is_empty());
        let added = obj.get("added").and_then(Value::as_u64);
        if let (Some(session), Some(0)) = (session, added) {
            return Ok(AskOutcome::Kept {
                session,
                actor: text(&done, "/receipt/actor/id"),
            });
        }
    }
    Ok(AskOutcome::Unknown)
}

fn ask_session(
    hook: &Hook,
    place: Option<&str>,
    harness: Harness,
    native: &str,
    snapshot: &str,
    total: usize,
    link: Option<&Link>,
) -> Result<AskOutcome, Miss> {
    let args = AskArgs {
        harness,
        native,
        bytes: &[],
        snapshot,
        total,
        link,
    };
    let args = serde_json::to_string(&args).expect("plain data");
    parse_ask_answer(tell(hook, place, SESSION_IMPORT, &args), total)
}

/// Sends `bytes`, in one call when they are no more than `whole`, else in pieces of at most `most` from where each
/// answer says to go on (past what an interrupted hook gave of this version already): the last answer. A door that goes
/// no further has not taken the log, whatever else its answer holds.
fn pieces<'a>(
    bytes: &'a [u8],
    (whole, most): (usize, usize),
    mut send: impl FnMut(&'a [u8], Option<Piece<'_>>) -> Result<Value, Miss>,
) -> Result<Value, Miss> {
    let total = bytes.len();
    if total <= whole {
        return send(bytes, None);
    }
    let snapshot = hex::encode(&file_hash(bytes));
    let mut offset = 0;
    loop {
        let piece = Piece {
            snapshot: &snapshot,
            offset,
            total,
        };
        let done = send(&bytes[offset..total.min(offset + most)], Some(piece))?;
        let next = done["output"]["next"].as_u64();
        match next.and_then(|next| usize::try_from(next).ok()) {
            Some(next) if next >= total => return Ok(done),
            Some(next) if next > offset => offset = next,
            Some(next) => {
                return Err(Miss::This(format!(
                    "{SESSION_IMPORT}: the door stays at byte {next} of {total}"
                )));
            }
            None => return Ok(done),
        }
    }
}

/// The one project `place` is in, when it is in one.
fn project_of(place: Option<&str>) -> Option<String> {
    let place: Value = serde_json::from_str(place?).ok()?;
    text(&place, "/project/One")
}

/// Hands `log` over at its session's own place: the session as the vault names it, and the person the vault took it
/// from.
fn hand(
    hook: &Hook,
    mark: &Mark,
    log: &Log,
    link: Option<&Link>,
) -> Result<(String, Option<String>), Miss> {
    let place = mark.place.as_deref().or(hook.place.as_deref());
    let project = project_of(place);
    let done = pieces(&log.bytes, (WHOLE, PIECE), |bytes, piece| {
        let args = Args {
            harness: log.harness,
            native: &log.native,
            parent: log.parent.as_deref(),
            bytes,
            piece,
            link,
            project: project.as_deref(),
            actor: mark.actor.as_deref(),
        };
        let args = serde_json::to_string(&args).expect("plain data");
        tell(hook, place, SESSION_IMPORT, &args)
    })?;
    landed_session(&done)
}

fn landed_session(done: &Value) -> Result<(String, Option<String>), Miss> {
    let session = match &done["output"]["session"] {
        Value::Null => String::new(),
        Value::String(id) => one_line(id, 400),
        id => id.to_string(),
    };
    if session.is_empty() || done["output"]["added"].as_u64().is_none() {
        let why = format!("{SESSION_IMPORT}: the door confirmed no session");
        return Err(Miss::This(why));
    }
    Ok((session, text(done, "/receipt/actor/id")))
}

/// One call at `place` as the seat: its result when it is done, else why it is not. The door's sentence is left out: it
/// may quote what was sent.
fn tell(hook: &Hook, place: Option<&str>, verb: &str, args: &str) -> Result<Value, Miss> {
    let request = hook.params_at(place, verb, args, None);
    let answer = match &hook.key {
        None => door::ask_raw(&hook.door, "call", &request),
        Some(key) => door::call_as(&hook.door, key, &request).map(|(answer, _)| answer),
    };
    let mut answer = answer.map_err(|e| Miss::NoAnswer(format!("{verb}: {e}")))?;
    match answer.pointer("/result/answer").and_then(Value::as_str) {
        Some("done") => return Ok(answer["result"].take()),
        Some("held") => return Err(Miss::This(format!("{verb} is held for an approval"))),
        _ => {}
    }
    let word = answer.pointer("/error/data/word").and_then(Value::as_str);
    let word = word
        .filter(|w| Name::parse(w).is_ok())
        .unwrap_or("no word given");
    let why = format!("{verb} is refused ({word})");
    if NOT_IN_FORCE.iter().any(|known| known.as_str() == word) {
        return Err(Miss::NotInForce(why));
    }
    Err(Miss::This(why))
}

#[cfg(test)]
mod tests;
