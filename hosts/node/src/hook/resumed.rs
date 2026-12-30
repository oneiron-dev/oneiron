//! Resumed-session opening binding, interrupted-opening reconciliation, and whole-ask end matching
//! (row m3-resume-keeps-the-right-opening).

use super::closing::{self, Broken, Closing, CutMoment, Stretch, Transcript};
use super::live_import::SessionLog;
use super::turn_walk::{self, PlacedWalk, TurnWalk};
use super::{
    DOOR_SESSION, ENDED_WITHOUT_END_MARK, GIVEN_AT_DOOR, HARNESS, HOOK_SESSION, Handed, Hook,
    KEPT_BY, MACHINE, NOT_KEPT_WHOLE, OPEN_TURNS, OPENED, POST_AGAIN, Part, READ_TURN, ROOM_LINE,
    ROOM_TURNS, THREAD_VAR, TOOK, UNREAD, asks_digest, close_killed_starts, close_sessionless_in,
    closing_text, current_seat, doors_taken, exchange, flat, harness_gone, harness_lines,
    is_harness_line, keep_mark, kept_by_live, lineage, mark_closed, mark_line, mark_open,
    mark_opened, marked_harness, newest_room_args, one_line, open_file, open_in_room, opened_of,
    over_ssh, own_turn, owner_words, pause_before, refusal_code, result_of, same_harness,
    same_machine, server_gone, session_file, session_named, session_of, sessionless_mark,
    sessionless_marks, standing, text_of, this_machine, turn_args, utc_text, view, whole_text,
    words_of,
};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

/// The folder inside a seat's key folder where interruption evidence is persisted when the host
/// cannot be reached while reconciling an interrupted earlier opening.
pub const INTERRUPTED_TURNS: &str = "sessions-interrupted";

/// Mark file line binding the thread anchor of an open turn written in a thread.
const THREAD_LINE: &str = "thread ";
/// Mark file line binding the actual posted turn ID of an open turn.
const TURN_LINE: &str = "turn ";
/// Mark file line binding the normalized whole-ask FNV-1a digest (never raw prompt text).
const ASKS_LINE: &str = "asks ";
/// Mark file line binding the place JSON of an open turn.
const PLACE_LINE: &str = "place ";
/// Mark file line that names the transcript of an open turn's start and how long it was then: the turn begins there.
const LOG_LINE: &str = "log ";
/// Mark file line recording when another ask cut this open turn (epoch ms) and that ask's digest alone.
const CUT_LINE: &str = "cut ";
/// Mark file line recording the transcript stretch of this open turn up to its recorded cut.
const CUT_LOG_LINE: &str = "cut-log ";
/// Mark file line naming a note ID already booked by another turn of this session while this mark stood.
const BOOKED_LINE: &str = "booked ";
/// Mark file line of a start that went on with the open turn in a new process: the digest of what it was asked.
const WENT_ON: &str = "went on ";
/// Mark file line recording where the transcript stood when the preceding `went on ` start ran.
/// Shares the `went on ` prefix so older programs classify it as metadata (`is_mark_meta`) and
/// ignore it cleanly while keeping the preceding `went on <digest>` line.
const WENT_ON_LOG: &str = "went on log ";

/// The fields of an interruption record beside its own: the transcript stretch until the cut, the
/// cutting ask's digest alone, notes already booked by later turns, and whether an empty promptless
/// opening must still be closed.
const SAID: &str = "said";
const CUT_BY: &str = "cut_by";
const BOOKED: &str = "booked";
const WENT_ON_FIELD: &str = "went_on";
const CLOSE_EMPTY: &str = "close_empty";

/// The thread a mark's text says its start opened its turn in ([`THREAD_LINE`]), trimmed.
pub(super) fn mark_thread(text: &str) -> Option<&str> {
    text.lines()
        .find_map(|l| l.trim().strip_prefix(THREAD_LINE))
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

pub(super) fn thread_matches(mark_thread: Option<&str>, end_thread: Option<&str>) -> bool {
    match end_thread {
        Some(want) => mark_thread == Some(want),
        None => true,
    }
}

fn read_mark_text_for_end(folder: &Path, session: &str, killed: bool) -> Option<String> {
    let file = open_file(folder, session);
    std::fs::read_to_string(&file)
        .ok()
        .or_else(|| killed.then(|| closing_text(&file)).flatten())
}

/// Whether a line in a mark file is bound metadata rather than a process lineage entry.
pub(super) fn is_mark_meta(line: &str) -> bool {
    line.starts_with(ROOM_LINE)
        || line.starts_with(THREAD_LINE)
        || line.starts_with(TURN_LINE)
        || line.starts_with(ASKS_LINE)
        || line.starts_with(TOOK)
        || line.starts_with(PLACE_LINE)
        || line.starts_with(LOG_LINE)
        || line.starts_with(CUT_LINE)
        || line.starts_with(CUT_LOG_LINE)
        || line.starts_with(BOOKED_LINE)
        || line.starts_with(WENT_ON)
        || is_harness_line(line)
}

/// Normalized whole-ask FNV-1a 64-bit digest (16 hex chars); carries no prompt text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AskDigest(String);

impl AskDigest {
    pub(super) fn of(asked: &str) -> Self {
        Self(asks_digest(asked))
    }

    pub(super) fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let valid = trimmed.len() == 16 && trimmed.bytes().all(|b| b.is_ascii_hexdigit());
        valid.then(|| Self(trimmed.to_ascii_lowercase()))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }

    pub(super) fn is_promptless(&self) -> bool {
        self.0 == asks_digest("")
    }
}

/// Ask bound in a seat's open mark: either promptless (`SessionStart` / door start) or a named ask
/// digest. The type prevents prompt text from being stored in mark or interruption records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum BoundAsk {
    Promptless,
    Named(AskDigest),
}

impl BoundAsk {
    pub(super) fn of(asked: &str) -> Self {
        let digest = AskDigest::of(asked);
        if digest.is_promptless() {
            Self::Promptless
        } else {
            Self::Named(digest)
        }
    }

    pub(super) fn parse(raw: &str) -> Option<Self> {
        let digest = AskDigest::parse(raw)?;
        Some(if digest.is_promptless() {
            Self::Promptless
        } else {
            Self::Named(digest)
        })
    }

    pub(super) fn digest_str(&self) -> String {
        match self {
            Self::Promptless => asks_digest(""),
            Self::Named(digest) => digest.as_str().to_string(),
        }
    }
}

/// One continuation start (`--goes-on`) recorded on an open mark: its bound ask digest and, when
/// that start named a transcript, the transcript place where it went on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WentOn {
    pub(super) ask: BoundAsk,
    pub(super) log: Option<Transcript>,
}

/// Content-free record of a cut recorded on an open mark when an end of another ask found it
/// standing: holds the cut moment (epoch ms), the cutting ask's digest alone (never its words),
/// and the transcript stretch up to where that ask began, when readable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RecordedCut {
    pub(super) at: u64,
    pub(super) by: AskDigest,
    pub(super) said: Option<Stretch>,
}

/// How an arriving `hook end` relates to a standing open mark (Design's A, B, C):
/// the single decision type shared by matching, mark closing, and cut recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EndTie {
    /// The end completes or closes this open turn.
    CompletesOpen,
    /// With a transcript place, the end's ask is a later input this turn did not take in (its
    /// start was dropped): cut the open turn where that input stands, and keep the end as its own.
    CutsOpen,
    /// Not tied to this open turn, and changes nothing on it (neither completes nor cuts it).
    OwnTurnOnly,
}

/// Parsed fields of a seat's open-session mark file (`sessions-open/<hex(session)>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OpenMark {
    pub(super) session: String,
    pub(super) place: Option<String>,
    pub(super) room: Option<String>,
    pub(super) turn: Option<String>,
    pub(super) asks: Option<BoundAsk>,
    pub(super) took: Vec<String>,
    pub(super) log: Option<Transcript>,
    pub(super) cut: Option<RecordedCut>,
    pub(super) booked: BTreeSet<String>,
    /// Each start that went on with the turn in a new process (ask digest and optional log place),
    /// the first of them first.
    pub(super) went_on: Vec<WentOn>,
}

impl OpenMark {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines().map(str::trim);
        let session = lines.next().filter(|s| !s.is_empty())?.to_string();
        let mut place = None;
        let mut room = None;
        let mut turn = None;
        let mut asks = None;
        let mut took = Vec::new();
        let mut log = None;
        let mut cut_at: Option<(u64, AskDigest)> = None;
        let mut cut_said: Option<Stretch> = None;
        let mut booked = BTreeSet::new();
        let mut went_on: Vec<WentOn> = Vec::new();
        for line in lines {
            if let Some(v) = line.strip_prefix(PLACE_LINE).filter(|v| !v.is_empty()) {
                place = Some(v.to_string());
            } else if let Some(v) = line.strip_prefix(ROOM_LINE).filter(|v| !v.is_empty()) {
                room = Some(v.to_string());
            } else if let Some(v) = line.strip_prefix(TURN_LINE).filter(|v| !v.is_empty()) {
                turn = Some(v.to_string());
            } else if let Some(v) = line.strip_prefix(ASKS_LINE) {
                asks = BoundAsk::parse(v);
            } else if let Some(v) = line.strip_prefix(TOOK).filter(|v| !v.is_empty()) {
                took.push(v.to_string());
            } else if let Some(v) = line.strip_prefix(LOG_LINE) {
                log = Transcript::marked(v);
            } else if let Some(v) = line.strip_prefix(CUT_LINE) {
                if cut_at.is_none()
                    && let Some((at, digest)) = v.split_once(' ')
                    && let (Ok(at), Some(by)) = (at.parse::<u64>(), AskDigest::parse(digest))
                {
                    cut_at = Some((at, by));
                }
            } else if let Some(v) = line.strip_prefix(CUT_LOG_LINE) {
                if cut_said.is_none() {
                    cut_said = Stretch::marked(v);
                }
            } else if let Some(v) = line.strip_prefix(BOOKED_LINE).filter(|v| !v.is_empty()) {
                booked.insert(v.to_string());
            } else if let Some(v) = line.strip_prefix(WENT_ON_LOG) {
                if let Some(last) = went_on.last_mut().filter(|w| w.log.is_none()) {
                    last.log = Transcript::marked(v);
                }
            } else if let Some(v) = line.strip_prefix(WENT_ON) {
                if let Some(ask) = BoundAsk::parse(v) {
                    went_on.push(WentOn { ask, log: None });
                }
            }
        }
        let cut = cut_at.map(|(at, by)| RecordedCut {
            at,
            by,
            said: cut_said,
        });
        Some(Self {
            session,
            place,
            room,
            turn,
            asks,
            took,
            log,
            cut,
            booked,
            went_on,
        })
    }

    pub(super) fn read(folder: &Path, session: &str) -> Option<Self> {
        let text = std::fs::read_to_string(open_file(folder, session)).ok()?;
        Self::parse(&text)
    }

    /// Returns the older ask digest when this mark bound a non-promptless ask that differs from
    /// `new_asked`.
    #[cfg(test)]
    pub(super) fn interrupted_by(&self, new_asked: &str) -> Option<&AskDigest> {
        let Some(BoundAsk::Named(old)) = &self.asks else {
            return None;
        };
        (AskDigest::of(new_asked) != *old).then_some(old)
    }

    /// Where this turn begins in `log`, when its start named that same transcript and `log` is
    /// not shorter than it was then.
    pub(super) fn begins_in(&self, log: &Transcript) -> Option<u64> {
        let was = self.log.as_ref()?;
        (was.same_log(log) && was.bytes() <= log.bytes()).then_some(was.bytes())
    }

    /// Decides how `handed` in `room` ties to this open mark (Design's A, B, C):
    /// - A recorded cut wins over everything (`OwnTurnOnly`).
    /// - Killed-start closing closes the killed mark (`CompletesOpen`).
    /// - Different room is never tied (`OwnTurnOnly`).
    /// - Whenever the log was read (regardless of `unread`, `SessionEnd`, or failure events), asks
    ///   the one walker (`turn_walk::walk_turn_inputs`).
    /// - Without a readable log, uses Rule C (`turn_walk::words_allow_plain`).
    pub(super) fn tie(&self, handed: &Handed, room: Option<&str>) -> EndTie {
        if self.cut.is_some() {
            return EndTie::OwnTurnOnly;
        }
        if is_killed_closing(handed) {
            return EndTie::CompletesOpen;
        }
        if let (Some(mark_room), Some(end_room)) = (self.room.as_deref(), room)
            && mark_room != end_room
        {
            return EndTie::OwnTurnOnly;
        }
        if let (Some(log), Some(scan)) =
            (handed.transcript.as_ref(), handed.transcript_scan.as_ref())
        {
            return turn_walk::walk_turn_inputs(self, log, scan, None, handed.asked.as_deref())
                .end_tie(self, handed);
        }
        if turn_walk::words_allow_plain(self, handed) {
            EndTie::CompletesOpen
        } else {
            EndTie::OwnTurnOnly
        }
    }

    /// Whether `handed` in `room` matches this open mark and may consume it.
    pub(super) fn matches_end(&self, handed: &Handed, room: Option<&str>) -> bool {
        self.tie(handed, room) == EndTie::CompletesOpen
    }
}

/// Content-free record of an interrupted opening persisted in `sessions-interrupted` when the host
/// cannot be reached while reconciling. Stores no prompt text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InterruptedRecord {
    pub(super) session: String,
    pub(super) place: Option<String>,
    pub(super) room: String,
    pub(super) turn: String,
    pub(super) asks: AskDigest,
    pub(super) took: Vec<String>,
    pub(super) why: String,
    pub(super) at: u64,
}

impl InterruptedRecord {
    fn to_json(&self) -> Value {
        json!({
            "session": self.session,
            "place": self.place,
            "room": self.room,
            "turn": self.turn,
            "asks": self.asks.as_str(),
            "took": self.took,
            "why": self.why,
            "at": self.at,
        })
    }

    /// The moment of the cut in milliseconds: what is written after it is of a later turn. A record
    /// that an older host left holds the second alone, a number no such moment is as small as.
    fn until(&self) -> u64 {
        const LEAST: u64 = 100_000_000_000;
        if self.at == 0 {
            0
        } else if self.at < LEAST {
            self.at.saturating_add(1).saturating_mul(1_000)
        } else {
            self.at
        }
    }

    fn from_json(value: &Value) -> Option<Self> {
        let session = value["session"].as_str()?.trim();
        let place = value["place"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let room = value["room"].as_str()?.trim();
        let turn = value["turn"].as_str()?.trim();
        let asks = AskDigest::parse(value["asks"].as_str()?)?;
        let why = value["why"].as_str()?.trim();
        if session.is_empty() || room.is_empty() || turn.is_empty() || why.is_empty() {
            return None;
        }
        let took = value["took"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        let at = value["at"].as_u64().unwrap_or(0);
        Some(Self {
            session: session.to_string(),
            place,
            room: room.to_string(),
            turn: turn.to_string(),
            asks,
            took,
            why: why.to_string(),
            at,
        })
    }
}

/// Notice of an older opening closed as cut/Incomplete, surfaced at the subsequent start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReconciledNotice {
    pub(super) room: String,
    pub(super) turn: String,
    pub(super) at: String,
    pub(super) closing: Closing,
}

impl ReconciledNotice {
    pub(super) fn line(&self) -> String {
        self.closing.line(&self.room, &self.turn, &self.at)
    }
}

enum ReconcileOutcome {
    Reconciled(ReconciledNotice),
    AlreadySettled,
    Deferred(String),
}

/// The room (and optional thread) an [`EndMatcher`] targets.
pub(super) struct MatchScope<'a> {
    room: &'a str,
    thread: Option<&'a str>,
}

impl<'a> From<&'a str> for MatchScope<'a> {
    fn from(room: &'a str) -> Self {
        Self { room, thread: None }
    }
}

impl<'a> From<(&'a str, Option<&'a str>)> for MatchScope<'a> {
    fn from((room, thread): (&'a str, Option<&'a str>)) -> Self {
        Self { room, thread }
    }
}

/// Whole-ask and mark-aware open-turn matcher used by `Hook::end`.
pub(super) struct EndMatcher<'a> {
    session: Option<&'a str>,
    asked: Option<&'a str>,
    asked_image: bool,
    took: &'a [String],
    killed_closing: bool,
    mark_rejects: bool,
    bound_turn: Option<String>,
    bound_thread: Option<String>,
    target_thread: Option<String>,
    /// Whether the end knows where its turn stands: by the thread it was told, or by its start's own
    /// mark (in a thread, or on the trunk). An open turn anywhere else is then not its own. An end
    /// that knows of neither has its open turn wherever that stands.
    placed: bool,
    bound_asks: Option<AskDigest>,
    booked: BTreeSet<String>,
    may_book_without_turn: bool,
    interrupted_turns: BTreeSet<String>,
    scan_saw_own: Cell<bool>,
}

impl<'a> EndMatcher<'a> {
    pub(super) fn new(
        folder: Option<&Path>,
        session: Option<&'a str>,
        handed: &Handed,
        asked: Option<&'a str>,
        took: &'a [String],
        scope: impl Into<MatchScope<'a>>,
    ) -> Self {
        let MatchScope { room, thread } = scope.into();
        let killed_closing = is_killed_closing(handed);
        let mark_text = match session {
            Some(session) => {
                folder.and_then(|f| read_mark_text_for_end(f, session, killed_closing))
            }
            // A start that named no session is known by its ask: the newest mark of it that holds a
            // turn open here.
            None => folder
                .zip(sessionless_asked(handed))
                .and_then(|(f, asked)| {
                    sessionless_marks(f, Some(&asks_digest(asked)), Some(room), thread)
                        .iter()
                        .filter_map(|mark| read_mark_text_for_end(f, mark, false))
                        .find(|text| open_in_room(text, room))
                }),
        };
        let mark_entry = mark_text
            .and_then(|text| {
                let mt = mark_thread(&text).map(str::to_owned);
                OpenMark::parse(&text).map(|m| (m, mt))
            })
            .filter(|(m, mt)| {
                m.room.as_deref().is_none_or(|r| r == room) && thread_matches(mt.as_deref(), thread)
            });
        let (mark, mark_thread) = match mark_entry {
            Some((m, mt)) => (Some(m), mt),
            None => (None, None),
        };
        let bound_asks = mark.as_ref().and_then(|m| match &m.asks {
            Some(BoundAsk::Named(digest)) => Some(digest.clone()),
            _ => None,
        });
        // The mark of a start that named no session was found by the end's own ask.
        let tie = mark.as_ref().map(|m| match session {
            Some(_) => m.tie(handed, Some(room)),
            None => EndTie::CompletesOpen,
        });
        let own = mark.as_ref().filter(|_| tie == Some(EndTie::CompletesOpen));
        let placed = thread.is_some() || own.is_some();
        let bound_turn = own.and_then(|m| m.turn.clone());
        let bound_thread = own.and(mark_thread);
        let target_thread = thread.map(str::to_owned).or_else(|| bound_thread.clone());
        let booked = mark.as_ref().map(|m| m.booked.clone()).unwrap_or_default();
        // Empty/whitespace text is no text, and the opening of a turn that went on holds its first
        // ask alone, so a later one is not held against it.
        let asked = asked
            .filter(|a| !a.trim().is_empty())
            .filter(|_| own.is_none_or(|m| m.went_on.is_empty()));
        let mut interrupted_turns = folder
            .map(|f| pending_interrupted_turns(f, room))
            .unwrap_or_default();
        // When a standing open mark in this room rejects this end (recorded cut, earlier/later
        // transcript place, or contradicting words), never fall through to complete any open turn
        // in the room by words.
        let mark_rejects = tie.is_some_and(|t| t != EndTie::CompletesOpen);
        let may_book_without_turn =
            turn_walk::may_book_without_turn(mark.as_ref(), handed, Some(room));
        if let Some(turn) = mark
            .as_ref()
            .filter(|m| m.cut.is_some())
            .and_then(|m| m.turn.as_ref())
        {
            interrupted_turns.insert(turn.clone());
        }
        Self {
            session,
            asked,
            asked_image: handed.asked_image,
            took,
            killed_closing,
            mark_rejects,
            bound_turn,
            bound_thread,
            target_thread,
            placed,
            bound_asks,
            booked,
            may_book_without_turn,
            interrupted_turns,
            scan_saw_own: Cell::new(false),
        }
    }

    pub(super) fn bound_thread(&self) -> Option<&str> {
        self.bound_thread.as_deref()
    }

    pub(super) fn booked(&self) -> &BTreeSet<String> {
        &self.booked
    }

    pub(super) fn may_book_without_turn(&self) -> bool {
        self.may_book_without_turn
    }

    /// Page-scan stopping predicate for `Hook::room_turns` (called newest-first).
    /// Only stops early when an actual open match is found; when no match exists (or a bound turn
    /// is already settled), allows scanning the full room so `wrote_without_turn` sees all turns.
    pub(super) fn stops_scan(&self, turn: &Value, person: &Value) -> bool {
        if let Some(tid) = self.bound_turn.as_deref() {
            return turn["turn"].as_str() == Some(tid) && self.matches_turn(turn, person);
        }
        if self.matches_turn(turn, person) {
            return !(self.scan_saw_own.get() && is_promptless_opening(turn));
        }
        if self.is_own_opening(turn, person) {
            self.scan_saw_own.set(true);
        }
        false
    }

    /// Selects the exact matching open turn:
    /// - When the active mark matches this end and binds a turn ID, selects ONLY that bound turn
    ///   (never falling through to an older turn if the bound turn is settled or contradicts).
    /// - Otherwise selects the newest matching open turn, refusing to fall through past any newer
    ///   own-session opening (Complete, unkept, or contradicting) to a stale promptless opening.
    pub(super) fn pick_open<'t>(&self, turns: &'t [Value], person: &Value) -> Option<&'t Value> {
        if let Some(tid) = self.bound_turn.as_deref() {
            return turns
                .iter()
                .find(|t| t["turn"].as_str() == Some(tid))
                .filter(|t| self.matches_turn(t, person));
        }
        let mut saw_newer_own = false;
        for turn in turns {
            if self.matches_turn(turn, person) {
                if saw_newer_own && is_promptless_opening(turn) {
                    continue;
                }
                return Some(turn);
            }
            if self.is_own_opening(turn, person) {
                saw_newer_own = true;
            }
        }
        None
    }

    fn matches_turn(&self, turn: &Value, person: &Value) -> bool {
        if self.mark_rejects
            || turn["end"] != "Incomplete"
            || turn["row"]["author"] != *person
            || (self.placed && turn["row"]["thread"].as_str() != self.target_thread.as_deref())
            || closing::closed(turn)
        {
            return false;
        }
        if turn["turn"]
            .as_str()
            .is_some_and(|id| self.interrupted_turns.contains(id))
        {
            return false;
        }
        let whole = whole_text(turn);
        if !whole.starts_with(OPENED) {
            return false;
        }
        let (_, open_ask) = opened_of(&whole);
        let open_ask = open_ask.filter(|a| !a.is_empty());
        let asked = self.asked.filter(|a| !a.trim().is_empty());
        let check_asked = (!self.killed_closing).then_some(asked).flatten();
        let by_self = own_turn(self.session, check_asked, &whole);
        let by_took = self
            .took
            .iter()
            .any(|door| own_turn(Some(door), check_asked, &whole));
        if !(by_self || by_took) {
            return false;
        }
        if !self.killed_closing
            && self.asked_image
            && asked.is_none()
            && (open_ask.is_some() || self.bound_asks.is_some())
            && self.bound_turn.is_none()
        {
            return false;
        }
        if !self.killed_closing
            && open_ask.is_none()
            && let (Some(mine), Some(bound)) = (asked, self.bound_asks.as_ref())
            && AskDigest::of(mine) != *bound
        {
            return false;
        }
        true
    }

    fn is_own_opening(&self, turn: &Value, person: &Value) -> bool {
        if turn["row"]["author"] != *person {
            return false;
        }
        let whole = whole_text(turn);
        if !whole.starts_with(OPENED) {
            return false;
        }
        let (open_session, _) = opened_of(&whole);
        match (self.session, open_session.as_deref()) {
            (Some(mine), Some(theirs)) => mine == theirs || self.took.iter().any(|d| d == theirs),
            _ => false,
        }
    }
}

/// Orchestrates `hook start`: validates early-exit guards, closes killed starts, retries pending
/// interrupted openings, closes the turn its session left open (`transcript`, the one the start's
/// event names, holds what was said in it), and opens the start's own. One whose session `goes_on`
/// with its open turn closes none and opens none.
pub(super) fn run_start(
    hook: &Hook,
    words: &str,
    count: usize,
    session: Option<&str>,
    epoch: Option<standing::Epoch>,
    transcript: Option<&Transcript>,
    goes_on: bool,
) -> ExitCode {
    let went_on = goes_on && go_on(hook, words, session, transcript);
    if exchange::sensitive(words) {
        if !went_on && let (Some(folder), Some(s)) = (&hook.folder, session) {
            let next = AskDigest::of(words);
            reconcile_prior_opening(hook, folder, s, &next, transcript, true);
        }
        return hook.start(words, count, session, None, epoch, &[]);
    }
    if ((!words_of(words).is_empty() || hook.placing.is_explicit()) && hook.place.is_none())
        || (hook.placing.is_explicit() && hook.room.is_none())
    {
        return hook.start(words, count, session, None, epoch, &[]);
    }
    if went_on {
        return open_turn(hook, words, count, session, epoch, &[], true);
    }
    if let Some(folder) = &hook.folder
        && let Some(line) = close_killed_starts(hook, folder, session)
    {
        println!("{line}");
    }
    let next = AskDigest::of(words);
    let mut reconciled = Vec::new();
    if let Some(folder) = &hook.folder {
        reconciled.extend(retry_interrupted(hook, folder));
        if let Some(s) = session
            && let Some(notice) = reconcile_prior_opening(hook, folder, s, &next, transcript, false)
        {
            reconciled.push(notice);
        }
    }
    let marked = || OpenMark::read(hook.folder.as_deref()?, session?);
    let before = marked();
    let opened = open_turn(hook, words, count, session, epoch, &reconciled, false);
    if let (Some(folder), Some(session), Some(log)) = (&hook.folder, session, transcript)
        && marked() != before
    {
        mark_line(folder, session, &format!("{LOG_LINE}{}", log.line()));
    }
    opened
}

/// A SESSION GOES ON IN A NEW PROCESS (row a-session-that-goes-on-in-a-new-process-keeps-its-one-turn): the turn that
/// `session` holds open is bound to the process of this start ([`bind_anew`]). Whether there was such a turn: one the
/// vault says has ended is none.
fn go_on(hook: &Hook, words: &str, session: Option<&str>, transcript: Option<&Transcript>) -> bool {
    let Some((folder, session)) = hook.folder.as_deref().zip(session) else {
        return false;
    };
    let text = std::fs::read_to_string(open_file(folder, session)).unwrap_or_default();
    if let Some(thread) = hook.placing.thread()
        && mark_thread(&text) != Some(thread)
    {
        return false;
    }
    let open = OpenMark::parse(&text).filter(|open| {
        let place = open.place.as_deref().or(hook.place.as_deref());
        stands_open(open, |args| hook.call_at(place, READ_TURN, args))
    });
    if open.is_none() {
        return false;
    }
    // Private words leave no digest either.
    let asked = if exchange::sensitive(words) {
        ""
    } else {
        words
    };
    bind_anew(folder, session, &text, asked, transcript);
    true
}

/// THE DOOR GOES ON WITH THE SESSION IT IS TOLD (row a-session-that-goes-on-in-a-new-process-keeps-its-one-turn): what
/// [`go_on`] does for a start, where a harness that resumes fires no start hook. Its launcher tells the MCP server the
/// session by a word of the command line, and the server asks here, with the `room` it is told and its calls at the door
/// (`ask`). The session's open turn is taken when it is the same person's and in that room, and when the harness that
/// held it ran on this machine and is gone, or is the one this server runs under. Else the ONE line that says why not.
/// A server that is told no session takes none: the turn of a harness that died is another's to close.
pub fn go_on_at_door(
    folder: Option<&Path>,
    session: &str,
    room: Option<&str>,
    ask: impl Fn(&str) -> std::io::Result<Value>,
) -> Result<(), String> {
    let session = session_named(Some(session.to_string())).unwrap_or_default();
    let not = |why: &str| {
        let door = "the door does not go on with session";
        Err(format!("{door} {session} (--goes-on): {why}"))
    };
    let Some(folder) = folder else {
        return not("this server has no key folder, where an open turn is marked");
    };
    let file = open_file(folder, &session);
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let Some(open) = OpenMark::parse(&text).filter(|open| open.turn.is_some()) else {
        return not("this seat has no open turn of it");
    };
    if !room.is_some_and(|room| open_in_room(&text, room)) {
        return not("its open turn is in another room than this server is told");
    }
    let env_thread = std::env::var(THREAD_VAR)
        .ok()
        .map(|t| t.trim().trim_matches('"').to_string())
        .filter(|t| !t.is_empty());
    if let Some(thread) = env_thread.as_deref()
        && mark_thread(&text) != Some(thread)
    {
        return not("its open turn is in another thread than this server is told");
    }
    let mine = lineage();
    if !ran_here(&text, &mine) {
        return not("the harness that holds its turn ran on another machine");
    }
    // A server beside this one that lives holds the turn, though one harness started both.
    let held = mark_field(&text, HARNESS);
    let own = !kept_by_live(&text) && mine.iter().any(|process| process == held);
    let beaten = beat_age(std::fs::metadata(&file), SystemTime::now());
    if !own && harness_gone(&text, beaten).is_none() {
        return not(&format!(
            "nothing here tells that the harness that holds its turn ({held}) is gone"
        ));
    }
    let read = |args: &str| {
        let place = open.place.as_ref().map(|at| format!(",\"place\":{at}"));
        let place = place.unwrap_or_default();
        let request = format!("{{\"verb\":\"{READ_TURN}\"{place},\"args\":{args}}}");
        let answer = ask(&request).map_err(|e| format!("{READ_TURN}: {e}"))?;
        result_of(READ_TURN, &answer)
    };
    if !stands_open(&open, read) {
        return not("its turn has ended, or is not this person's");
    }
    bind_anew(folder, &session, &text, "", None);
    keep_mark(folder, &session, &mine);
    Ok(())
}

/// What the line of the mark `text` that begins with `starts` names; `-` when there is none.
fn mark_field<'a>(text: &'a str, starts: &str) -> &'a str {
    let mut lines = text.lines().map(str::trim);
    let named = lines.find_map(|line| line.strip_prefix(starts));
    named.unwrap_or("-")
}

/// Whether the harness that the mark `text` names ran where that of this process (`mine`, its lineage) runs: on this
/// machine, and in the SSH form at the same client.
fn ran_here(text: &str, mine: &[String]) -> bool {
    let (here, harness) = (this_machine(), marked_harness(mine));
    let [(theirs, their_boot), (ours, our_boot)] = [mark_field(text, MACHINE), &here]
        .map(|machine| machine.split_once(' ').unwrap_or((machine, "-")));
    let [their_client, our_client] = [mark_field(text, HARNESS), &harness]
        .map(|harness| harness.strip_prefix("far ")?.split(' ').next());
    same_machine(theirs, their_boot, ours, our_boot) && their_client == our_client
}

/// The mark `text` of `session` is bound to this process, as [`adopt_door_mark`] binds a door's: it names this process
/// and those above it, so the new harness's door finds the turn there and nobody takes the session for gone; it keeps
/// what it held (the room, the FIRST ask, where the transcript began), and what this process was `asked` beside it.
fn bind_anew(
    folder: &Path,
    session: &str,
    text: &str,
    asked: &str,
    transcript: Option<&Transcript>,
) {
    let mut added = vec![format!("{WENT_ON}{}", BoundAsk::of(asked).digest_str())];
    if let Some(log) = transcript {
        added.push(format!("{WENT_ON_LOG}{}", log.line()));
    }
    let kept = text
        .lines()
        .map(str::trim)
        .filter(|line| is_mark_meta(line));
    let bound: Vec<String> = kept.map(str::to_owned).chain(added).collect();
    write_open_mark(folder, session, &bound);
}

/// Whether the turn of the mark `open` stands open in the vault, as `read` gives it. A vault that does not answer says
/// nothing against the mark.
fn stands_open(open: &OpenMark, read: impl FnOnce(&str) -> Result<Value, String>) -> bool {
    if open.cut.is_some() {
        return false;
    }
    let (Some(room), Some(turn)) = (&open.room, &open.turn) else {
        return false;
    };
    match read(&turn_args(room, &json!(turn))) {
        Ok(read) => is_open_of_reader(&read),
        Err(e) => !is_already_settled_read_error(&e),
    }
}

/// Whether the turn that was `read` is open, and the reader's own.
fn is_open_of_reader(read: &Value) -> bool {
    let turn = &read["output"]["turn"];
    let open = turn["end"] == "Incomplete" && !closing::closed(turn);
    open && turn["row"]["author"] == read["receipt"]["actor"]["id"]
}

/// The opening of a start: handles promptless door adoption, and runs `Hook::start`. A start that `went_on` with its
/// session's open turn opens none.
fn open_turn(
    hook: &Hook,
    words: &str,
    count: usize,
    session: Option<&str>,
    epoch: Option<standing::Epoch>,
    reconciled: &[ReconciledNotice],
    went_on: bool,
) -> ExitCode {
    let door_gave = hook.folder.as_deref().and_then(|folder| {
        find_adoptable_door_in(folder, session, hook.room.as_deref(), hook.placing.thread())
    });
    let mark = session
        .map(str::to_string)
        .unwrap_or_else(|| sessionless_mark(words));
    if let (Some(folder), Some(door)) = (&hook.folder, door_gave) {
        if went_on {
            // It has its turn, and takes of the door's start what is written under it.
            mark_line(folder, &mark, &format!("{TOOK}{door}"));
            mark_closed(folder, &door);
        } else {
            adopt_door_mark_in(
                folder,
                &mark,
                &door,
                hook.place.as_deref(),
                hook.room.as_deref(),
                hook.placing.thread(),
                words,
            );
        }
        let lines: Vec<_> = reconciled.iter().map(ReconciledNotice::line).collect();
        hook.read_names(lines.iter().map(String::as_str));
        let mut names = view::Opening::default();
        for line in lines {
            println!("{}", names.line(&line));
        }
        hook.say_last_end();
        println!(
            "{GIVEN_AT_DOOR}{door}): the hook gives it no second time; the next start gives its own"
        );
        return ExitCode::SUCCESS;
    }
    let mark = (!went_on).then_some(&*mark);
    hook.start(words, count, session, mark, epoch, reconciled)
}

/// What an end was asked, by which one that names no session finds its start's mark: no words for an
/// image alone.
fn sessionless_asked(handed: &Handed) -> Option<&str> {
    handed.asked.as_deref().or(handed.asked_image.then_some(""))
}

/// Orchestrates `hook end`: gates door-taken turns and mark removal on matching the active mark.
/// When an end of another ask of the same session finds that session's open mark standing, records
/// the cut on the mark (by digest alone, at where that ask began, together with notes booked by
/// this end) so the open turn holds nothing of the later ask when closed.
pub(super) fn run_end(hook: &Hook, handed: &Handed, session: Option<&str>) -> ExitCode {
    let asked = sessionless_asked(handed);
    let thread = hook.placing.thread();
    let took = hook
        .folder
        .as_deref()
        .filter(|folder| {
            took_allowed_for_end_in(folder, session, handed, hook.room.as_deref(), thread)
        })
        .map(|folder| doors_taken(folder, session, asked))
        .unwrap_or_default();
    // Record a Rule-A cut on the open mark before `end_recording` posts this dropped-start end so
    // `wrote_without_turn` (via `interrupted_until`) leaves notes written before this ask began to
    // the cut turn rather than booking them onto the new turn.
    let cut_open = hook.room.is_some()
        && hook.place.is_some()
        && hook
            .folder
            .as_deref()
            .zip(session)
            .is_some_and(|(folder, session)| {
                record_cut_before_end(folder, session, handed, hook.room.as_deref(), thread)
            });
    let (ended, kept, booked) = hook.end_recording(handed, session, &took);
    match (&hook.folder, session) {
        (Some(folder), Some(session)) => {
            if kept && should_close_mark_in(folder, session, handed, hook.room.as_deref(), thread) {
                mark_closed(folder, session);
            } else if !booked.is_empty()
                && (cut_open || OpenMark::read(folder, session).is_some_and(|m| m.cut.is_some()))
            {
                record_booked_on_mark(folder, session, &booked);
            }
        }
        (Some(folder), None) if kept => {
            close_sessionless_in(folder, asked, hook.room.as_deref(), thread);
        }
        _ => {}
    }
    ended
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn record_cut_lines(
    folder: &Path,
    session: &str,
    at: u64,
    cut_by: &AskDigest,
    said: Option<&Stretch>,
) {
    mark_line(
        folder,
        session,
        &format!("{CUT_LINE}{at} {}", cut_by.as_str()),
    );
    if let Some(said) = said {
        mark_line(folder, session, &format!("{CUT_LOG_LINE}{}", said.line()));
    }
}

/// Records the cut on `session`'s standing open mark ONLY when the one walker
/// (`turn_walk::walk_turn_inputs`) judges that a later non-own input stands in the log after the
/// open turn's place. Uses the cutting ask row's digest, timestamp, and stretch directly from that
/// one walk. Under Rule C, Rule B refusal, or a late end before the place, changes nothing.
fn record_cut_before_end(
    folder: &Path,
    session: &str,
    handed: &Handed,
    room: Option<&str>,
    thread: Option<&str>,
) -> bool {
    if session.starts_with(DOOR_SESSION) || session.starts_with(HOOK_SESSION) {
        return false;
    }
    if is_killed_closing(handed) {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(open_file(folder, session)) else {
        return false;
    };
    if !thread_matches(mark_thread(&text), thread) {
        return false;
    }
    let Some(mark) = OpenMark::parse(&text) else {
        return false;
    };
    if mark.cut.is_some() {
        return false;
    }
    if let (Some(mark_room), Some(end_room)) = (mark.room.as_deref(), room)
        && mark_room != end_room
    {
        return false;
    }
    let (Some(log), Some(scan)) = (handed.transcript.as_ref(), handed.transcript_scan.as_ref())
    else {
        return false;
    };
    let TurnWalk::ByPlace(PlacedWalk::AtPlace {
        contradicted_at,
        cut: Some(cut),
        range,
        ..
    }) = turn_walk::walk_turn_inputs(&mark, log, scan, None, handed.asked.as_deref())
    else {
        return false;
    };
    // The cut of the open turn is where the later ask BEGAN (from its transcript row's timestamp,
    // or the last timestamped row of the open turn before it), never where it ended; without a
    // timestamp, record 0 (fail-closed) so no note written after it can ever be booked onto the cut
    // turn.
    let at = match contradicted_at.unwrap_or(cut.at) {
        CutMoment::At(ms) => ms,
        CutMoment::NotInLog => 0,
    };
    let said = log.local_stretch(range);
    record_cut_lines(folder, session, at, &cut.by, said.as_ref());
    true
}

fn record_booked_on_mark(folder: &Path, session: &str, booked: &[String]) {
    for note in booked {
        if !note.contains(char::is_control) {
            mark_line(folder, session, &format!("{BOOKED_LINE}{note}"));
        }
    }
}

/// Posts the opening turn when one was prepared, and binds the open mark ONLY on successful
/// opening (or writes a bare mark when no room opening was intended).
#[allow(clippy::too_many_arguments)]
pub(super) fn finish_opening(
    hook: &Hook,
    session: Option<&str>,
    mark: Option<&str>,
    room: Option<&str>,
    asked: &str,
    opening: &Option<(&str, Value, String)>,
    read_to: u64,
    first: Option<Result<Value, String>>,
) -> Result<(), String> {
    if let (Some((room, _, text)), Some(first)) = (opening, first) {
        let again = owner_words::raced(text, read_to);
        let (posted, tries) = hook.post_after_head_on(room, hook.retry_line(), first, |head| {
            hook.new_post_args(room, head, &again, "Incomplete")
        });
        match posted {
            Err(e) if hook.placing.is_explicit() => return Err(e),
            Err(e) => eprintln!(
                "oneiron hook: the turn is not opened in the room: {e} (told {tries} times)"
            ),
            Ok(posted) => {
                if let (Some(folder), Some(session)) = (hook.folder.as_deref(), session) {
                    mark_opened(folder, session, room);
                }
                if let (Some(folder), Some(mark)) = (hook.folder.as_deref(), mark) {
                    let turn = posted
                        .pointer("/output/turn")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    bind_open_mark_in(
                        folder,
                        mark,
                        hook.place.as_deref(),
                        room,
                        hook.placing.thread(),
                        turn,
                        asked,
                    );
                }
            }
        }
        return Ok(());
    }
    if room.is_none()
        && let (Some(folder), Some(mark)) = (hook.folder.as_deref(), mark)
        && !open_file(folder, mark).exists()
    {
        mark_open(folder, mark);
    }
    Ok(())
}

/// THE TURN ANOTHER SESSION HOLDS OPEN (row a-resident-answers-in-its-room-while-its-fork-works-a-task): a turn that
/// another session of this key opened in another room and has not ended, as its mark names it.
pub(super) struct OpenElsewhere {
    /// The start's own name for the read of it: the verb, then the session that opened it, whose end alone closes it.
    pub(super) label: String,
    pub(super) place: Option<String>,
    pub(super) room: String,
    pub(super) turn: String,
}

/// The turn that the mark `text` holds open in another room than `room`, that of a start. The mark of a start that
/// named no session says of nobody that it is another's, so it is passed over.
pub(super) fn held_elsewhere(text: &str, room: Option<&str>) -> Option<OpenElsewhere> {
    if room.is_some_and(|room| open_in_room(text, room)) {
        return None;
    }
    let mark = OpenMark::parse(text).filter(|mark| !mark.session.starts_with(HOOK_SESSION))?;
    let turn = mark.turn?;
    Some(OpenElsewhere {
        label: format!("{READ_TURN} {}", mark.session),
        place: mark.place,
        room: mark.room?,
        turn,
    })
}

/// The turns that other sessions of the key of `folder` hold open in other rooms than `room`, that of the start of
/// `session`, the oldest first ([`held_elsewhere`]). The turn that its own mark names is its own, though a door's start
/// opened it ([`adopt_door_mark`]).
pub(super) fn open_elsewhere(
    folder: &Path,
    session: Option<&str>,
    room: Option<&str>,
) -> Vec<OpenElsewhere> {
    let own = session.and_then(|session| OpenMark::read(folder, session)?.turn);
    let files = std::fs::read_dir(folder.join(OPEN_TURNS));
    let mut open: Vec<(u128, OpenElsewhere)> = files
        .into_iter()
        .flatten()
        .flatten()
        .filter(|file| file.path().extension().is_none())
        .filter_map(|file| {
            let text = std::fs::read_to_string(file.path()).ok()?;
            let at = text.lines().nth(1)?.trim().parse().ok()?;
            Some((at, held_elsewhere(&text, room)?))
        })
        .filter(|(_, open)| Some(&open.turn) != own.as_ref())
        .collect();
    open.sort_by_key(|(at, _)| *at);
    open.into_iter().map(|(_, open)| open).collect()
}

impl OpenElsewhere {
    pub(super) fn args(&self) -> String {
        turn_args(&self.room, &json!(self.turn))
    }

    /// Its ONE line, of the turn as the vault gives it now (`read`): its session, by whose end it can be closed, its
    /// room, since when and what it was asked. None for a turn that has ended, one that was closed with no answer (it has
    /// a line of its own) and one of another person.
    pub(super) fn line(&self, read: &Value) -> Option<String> {
        let turn = &read["output"]["turn"];
        let at = turn["row"]["at"]
            .as_u64()
            .filter(|_| is_open_of_reader(read))?;
        let (_, asked) = opened_of(&whole_text(turn));
        let asked = match asked.filter(|asked| !asked.is_empty()) {
            Some(asked) => format!("asked: {}", one_line(&asked, 400)),
            None => "nothing asked yet".to_string(),
        };
        let session = self.label.split_once(' ').map_or("", |(_, named)| named);
        Some(view::line(format!(
            "- another session of yours ({session}) has its turn open in room {} since {}, {asked}",
            view::room(&*self.room),
            utc_text(at / 1_000)
        )))
    }
}

impl Hook {
    /// A DEAD SESSION'S TURN IS CLOSED WHERE IT STANDS (row a-session-that-goes-on-in-a-new-process-keeps-its-one-turn):
    /// whoever ends a session whose harness died knows that session, as a start names it ([`OpenElsewhere`]), and may
    /// be told another room than the one where it has its turn open. The end is kept in that one.
    pub(super) fn goes_where_it_died(&mut self, handed: &Handed, session: Option<&str>) {
        let folder = self.folder.as_deref();
        let explicit_thread = self.placing.thread().map(str::to_owned);
        let open = folder
            .zip(session)
            .filter(|_| matches!(handed.broken, Some(Broken::Died(_))))
            .and_then(|(folder, session)| std::fs::read_to_string(open_file(folder, session)).ok())
            .and_then(|text| {
                let mt = mark_thread(&text).map(str::to_owned);
                OpenMark::parse(&text).map(|open| (open, mt))
            })
            .filter(|(open, mt)| {
                thread_matches(mt.as_deref(), explicit_thread.as_deref())
                    && open.matches_end(handed, None)
            });
        if let Some((
            OpenMark {
                room: Some(room),
                place,
                ..
            },
            mt,
        )) = open
        {
            self.room = Some(room);
            self.place = place.or_else(|| self.place.take());
            if self.placing.thread.is_none() {
                self.placing.thread = mt;
            }
        }
    }
}

/// Ensures notices for turns reconciled during this start appear once in `unkept_lines` even when
/// a newer Complete turn exists in the room or the current start targets another room.
pub(super) fn merge_reconciled(
    reconciled: &[ReconciledNotice],
    room: Option<&str>,
    unkept_lines: &mut Vec<String>,
    recalled: &mut Vec<String>,
    parts: &mut Vec<Part>,
) {
    let had_unkept = !unkept_lines.is_empty();
    let mut added = 0usize;
    for notice in reconciled {
        let prefix = format!("- your turn {} ", notice.turn);
        if unkept_lines.iter().any(|l| l.starts_with(&prefix)) {
            continue;
        }
        let tag = format!("turn {}", notice.turn);
        if !recalled.contains(&tag) {
            recalled.push(tag);
        }
        unkept_lines.push(notice.line());
        added += 1;
    }
    if added == 0 {
        return;
    }
    let Some(part_room) = room.or_else(|| reconciled.first().map(|n| n.room.as_str())) else {
        return;
    };
    if had_unkept {
        if let Some(part) = parts.iter_mut().find(|p| p.name == closing::UNFINISHED) {
            part.lines = unkept_lines.len();
        }
    } else if let Some(first) = unkept_lines.first() {
        parts.push(Part::of(
            first,
            unkept_lines.len(),
            closing::UNFINISHED.into(),
            "talk.read.room",
            &newest_room_args(part_room, &Value::Null, Some(ROOM_TURNS)),
            None,
        ));
    }
}

/// Session-and-whole-ask check used by `own_turn`.
pub(super) fn same_session_and_ask(
    mine: &str,
    theirs: &str,
    end_asked: Option<&str>,
    open_asked: Option<&str>,
) -> bool {
    if mine != theirs {
        return false;
    }
    match (
        end_asked.map(flat).filter(|a| !a.is_empty()),
        open_asked.map(flat).filter(|a| !a.is_empty()),
    ) {
        (Some(ea), Some(oa)) => ea == oa,
        _ => true,
    }
}

/// Selects sessionless marks to close at `hook end`: never closes marks of a different ask when an
/// ask was supplied.
pub(super) fn closing_sessionless_marks<'a>(
    marks: &'a [(String, u128, Vec<String>)],
    digest: Option<&str>,
    mine: &[String],
    ours: &[&str],
) -> Vec<&'a String> {
    let Some(digest) = digest else {
        return marks
            .iter()
            .filter(|(_, _, started)| same_harness(mine, started) || same_harness(started, mine))
            .map(|(s, _, _)| s)
            .collect();
    };
    let of_asks: Vec<&(String, u128, Vec<String>)> = marks
        .iter()
        .filter(|(s, _, _)| s.starts_with(digest))
        .collect();
    if of_asks.is_empty() {
        return Vec::new();
    }
    let near: Vec<&String> = of_asks
        .iter()
        .filter(|(_, _, started)| {
            started
                .iter()
                .skip(1)
                .take(2)
                .any(|p| ours.contains(&p.as_str()))
        })
        .map(|(s, _, _)| s)
        .collect();
    if near.is_empty() {
        of_asks
            .iter()
            .max_by_key(|(_, at, _)| *at)
            .map(|(s, _, _)| s)
            .into_iter()
            .collect()
    } else {
        near
    }
}

/// Parses a JSON `hook end` payload, routing known failure events (`StopFailure`, `SessionEnd`
/// without an answer, etc.) directly onto the unread path while delegating normal events, and those
/// whose adapter says itself how the turn ended, to `Handed::event`.
pub(super) fn handed_from_event(event: serde_json::Map<String, Value>) -> Handed {
    let died = Broken::told(&event).is_some();
    if let Some(reason) = failure_event_reason(&event).filter(|_| !died) {
        let log = SessionLog::of(&event);
        if log.invalid() {
            return Handed::rejected("the carried session log is incomplete or malformed");
        }
        let explicit = json_str(&event, &["unread"]).map(|why| one_line(why, 600));
        let asked = ["asked", "prompt"]
            .iter()
            .find_map(|k| event.get(*k).and_then(Value::as_str))
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);
        let transcript_path = event.get("transcript_path").and_then(Value::as_str);
        let (mut transcript, transcript_scan) = match transcript_path {
            Some(path) => (Transcript::now(path), exchange::scan_transcript_file(path)),
            None if !log.is_other_harness() => match log.carried_own() {
                Some((name, bytes)) => (
                    Transcript::far(name, bytes.len() as u64),
                    exchange::scan_transcript_bytes(bytes),
                ),
                None => match closing::CarriedStretch::from_event_field(&event) {
                    Some(stretch) => (
                        stretch.transcript(),
                        exchange::scan_transcript_bytes(&stretch.bytes)
                            .map(|scan| scan.from_offset(stretch.offset)),
                    ),
                    None => (None, None),
                },
            },
            None => (None, None),
        };
        if let (Some(t), Some(scan)) = (transcript.as_mut(), transcript_scan.as_ref()) {
            t.set_bytes(scan.bytes);
        }
        return Handed {
            asked,
            session: session_of(&event),
            unread: explicit.or(Some(reason)),
            transcript,
            transcript_scan,
            log,
            ..Handed::default()
        };
    }
    let session_end = session_end_reason(&event);
    let has_answer_field = [
        "said",
        "response",
        "last_assistant_message",
        "exchange_parts",
    ]
    .iter()
    .any(|k| event.get(*k).is_some_and(|v| !v.is_null()));
    let mut end = Handed::event(event);
    if end.unread.is_none()
        && !end.no_words
        && !died
        && !has_answer_field
        && end.work.spoken().is_empty()
        && let Some(why) = session_end
    {
        end.unread = Some(why);
    }
    end
}

pub(super) fn is_killed_closing(handed: &Handed) -> bool {
    handed.work.spoken().starts_with(ENDED_WITHOUT_END_MARK)
        || handed.plain.starts_with(ENDED_WITHOUT_END_MARK)
}

fn is_promptless_opening(turn: &Value) -> bool {
    let whole = whole_text(turn);
    opened_of(&whole).1.is_none_or(|a| a.is_empty())
}

/// THE ONE DOOR CHOOSER (row hook-resume-one-door-chooser): the door's own start whose turn a hook
/// start of `session`, told `room`, adopts as its session's ([`adopt_door_mark`]): of the door's
/// open marks ([`DOOR_SESSION`]) it may adopt ([`DoorReach::adoptable`]), the newest; none for a
/// door's own session, and none when there is none. `run_start` and the hook's tests choose by this
/// one function. Its rules are those of rows m3-hooked-seat-gets-one-start (one start, the other
/// way) and m3-door-start-joins-the-seats-open-turn (the join key is the room).
#[cfg(test)]
pub(super) fn find_adoptable_door(
    folder: &Path,
    session: Option<&str>,
    room: Option<&str>,
) -> Option<String> {
    find_adoptable_door_in(folder, session, room, None)
}

pub(super) fn find_adoptable_door_in(
    folder: &Path,
    session: Option<&str>,
    room: Option<&str>,
    thread: Option<&str>,
) -> Option<String> {
    if session.is_some_and(|s| s.starts_with(DOOR_SESSION)) {
        return None;
    }
    let files = std::fs::read_dir(folder.join(OPEN_TURNS)).ok()?;
    let reach = DoorReach::here(room, thread);
    // of equally new marks, the last read, as before
    files
        .flatten()
        .filter(|f| f.path().extension().is_none())
        .filter_map(|file| reach.adoptable(&file))
        .max_by_key(|(at, _)| *at)
        .map(|(_, door)| door)
}

/// A hook start that may adopt a door's start: its processes, whether it runs at the far end of an
/// ssh ([`over_ssh`]), the room and thread it was told, and the moment it looks (to age a mark's beat).
struct DoorReach<'a> {
    mine: Vec<String>,
    far: bool,
    room: Option<&'a str>,
    thread: Option<&'a str>,
    now: SystemTime,
}

impl<'a> DoorReach<'a> {
    fn here(room: Option<&'a str>, thread: Option<&'a str>) -> Self {
        Self {
            mine: lineage(),
            far: over_ssh(),
            room,
            thread,
            now: SystemTime::now(),
        }
    }

    /// The moment and the session of the door's mark `file` when this start may adopt it: the mark
    /// binds no named ask (it is promptless, or of the old format with no asks line), it is in this
    /// start's reach ([`Self::reaches`]), and its server is not gone ([`server_gone`]: on this
    /// machine its process ended or its pid names a process started at another time, or the
    /// machine started again; on another machine, its beat is older than the bound).
    fn adoptable(&self, file: &std::fs::DirEntry) -> Option<(u128, String)> {
        let text = std::fs::read_to_string(file.path()).ok()?;
        let mut lines = text.lines().map(str::trim);
        let theirs = lines.next().filter(|s| s.starts_with(DOOR_SESSION))?;
        let at = lines
            .next()
            .and_then(|l| l.parse::<u128>().ok())
            .unwrap_or(0);
        // after the door's hook start: the server that ran it, then the server's ancestors
        let server: Vec<&str> = lines.skip(1).collect();
        let promptless = OpenMark::parse(&text)
            .and_then(|m| m.asks)
            .is_none_or(|b| matches!(b, BoundAsk::Promptless));
        let adoptable = promptless
            && self.reaches(&text, &server)
            && server_gone(&text, beat_age(file.metadata(), self.now)).is_none();
        adoptable.then(|| (at, theirs.to_string()))
    }

    /// ROOM ISOLATION: a mark that names a room is in reach only of a start told that room, and only
    /// when it names no other, whatever the kinship and the ssh; a mark of the old format, which
    /// names no room, by its server's kinship with this start's harness ([`same_harness`]) or at
    /// the far end of an ssh.
    fn reaches(&self, text: &str, server: &[&str]) -> bool {
        if mark_thread(text) != self.thread {
            return false;
        }
        let mut named = text
            .lines()
            .filter_map(|l| l.trim().strip_prefix(ROOM_LINE));
        match (named.next(), self.room) {
            (None, _) => self.far || same_harness(server, &self.mine),
            (Some(first), Some(room)) => open_in_room(text, room) && named.all(|r| r == first),
            (Some(_), None) => false,
        }
    }
}

/// How many seconds ago the mark that `file` is about was last beaten (its time of change); none when not read.
fn beat_age(file: std::io::Result<std::fs::Metadata>, now: SystemTime) -> Option<u64> {
    let beaten = file.and_then(|m| m.modified()).ok()?;
    now.duration_since(beaten).ok().map(|d| d.as_secs())
}

fn live_kept_by_lines(file: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    text.lines()
        .map(str::trim)
        .filter(|l| l.starts_with(KEPT_BY) && kept_by_live(l))
        .map(str::to_string)
        .collect()
}

fn write_open_mark(folder: &Path, session: &str, extras: &[String]) {
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let _ = std::fs::create_dir_all(folder.join(OPEN_TURNS));
    let file = open_file(folder, session);
    let preserved_kept = live_kept_by_lines(&file);
    let staged = file.with_extension(format!("{}.part", std::process::id()));
    let processes = lineage();
    let harness = harness_lines(session, &processes);
    let mut made = format!(
        "{session}\n{at}\n{}\n{MACHINE}{}\n{harness}",
        processes.join("\n"),
        this_machine()
    );
    for kept in preserved_kept {
        made.push_str(&kept);
        made.push('\n');
    }
    for extra in extras {
        // what names the harness and the scope is this process's, written above
        if !extra.is_empty() && !is_harness_line(extra) {
            made.push_str(extra);
            made.push('\n');
        }
    }
    if std::fs::write(&staged, made).is_ok() && std::fs::rename(&staged, &file).is_err() {
        let _ = std::fs::remove_file(&staged);
    }
}

fn compact_place(place: Option<&str>) -> Option<String> {
    let raw = place?.trim();
    if raw.is_empty() {
        return None;
    }
    serde_json::from_str::<Value>(raw)
        .ok()
        .map(|v| v.to_string())
        .or_else(|| (!raw.contains('\n') && !raw.contains('\r')).then(|| raw.to_string()))
}

#[cfg(test)]
pub(super) fn bind_open_mark(
    folder: &Path,
    mark: &str,
    place: Option<&str>,
    room: &str,
    turn: &str,
    asked: &str,
) {
    bind_open_mark_in(folder, mark, place, room, None, turn, asked);
}

pub(super) fn bind_open_mark_in(
    folder: &Path,
    mark: &str,
    place: Option<&str>,
    room: &str,
    thread: Option<&str>,
    turn: &str,
    asked: &str,
) {
    let mut extras = vec![format!("{ROOM_LINE}{room}")];
    if let Some(thread) = thread.filter(|t| !t.is_empty()) {
        extras.push(format!("{THREAD_LINE}{thread}"));
    }
    if let Some(place) = compact_place(place) {
        extras.push(format!("{PLACE_LINE}{place}"));
    }
    if !turn.is_empty() {
        extras.push(format!("{TURN_LINE}{turn}"));
    }
    extras.push(format!("{ASKS_LINE}{}", BoundAsk::of(asked).digest_str()));
    write_open_mark(folder, mark, &extras);
}

#[cfg(test)]
pub(super) fn adopt_door_mark(
    folder: &Path,
    mark: &str,
    door: &str,
    fallback_place: Option<&str>,
    fallback_room: Option<&str>,
    asked: &str,
) {
    adopt_door_mark_in(
        folder,
        mark,
        door,
        fallback_place,
        fallback_room,
        None,
        asked,
    );
}

pub(super) fn adopt_door_mark_in(
    folder: &Path,
    mark: &str,
    door: &str,
    fallback_place: Option<&str>,
    fallback_room: Option<&str>,
    fallback_thread: Option<&str>,
    asked: &str,
) {
    let door_text = std::fs::read_to_string(open_file(folder, door)).ok();
    let door_mark = door_text.as_deref().and_then(OpenMark::parse);
    let place = door_mark
        .as_ref()
        .and_then(|m| m.place.as_deref())
        .or(fallback_place);
    let room = door_mark
        .as_ref()
        .and_then(|m| m.room.as_deref())
        .or(fallback_room);
    let thread = door_text
        .as_deref()
        .and_then(mark_thread)
        .or(fallback_thread);
    let turn = door_mark.as_ref().and_then(|m| m.turn.as_deref());
    let mut extras = vec![format!("{TOOK}{door}")];
    if let Some(room) = room.filter(|r| !r.is_empty()) {
        extras.push(format!("{ROOM_LINE}{room}"));
    }
    if let Some(thread) = thread.filter(|t| !t.is_empty()) {
        extras.push(format!("{THREAD_LINE}{thread}"));
    }
    if let Some(place) = compact_place(place) {
        extras.push(format!("{PLACE_LINE}{place}"));
    }
    if let Some(turn) = turn.filter(|t| !t.is_empty()) {
        extras.push(format!("{TURN_LINE}{turn}"));
    }
    extras.push(format!("{ASKS_LINE}{}", BoundAsk::of(asked).digest_str()));
    write_open_mark(folder, mark, &extras);
    mark_closed(folder, door);
}

fn took_allowed_for_end_in(
    folder: &Path,
    session: Option<&str>,
    handed: &Handed,
    room: Option<&str>,
    thread: Option<&str>,
) -> bool {
    let Some(session) = session else {
        return true;
    };
    let Ok(text) = std::fs::read_to_string(open_file(folder, session)) else {
        return true;
    };
    if !thread_matches(mark_thread(&text), thread) {
        return false;
    }
    match OpenMark::parse(&text) {
        Some(mark) => mark.matches_end(handed, room),
        None => true,
    }
}

#[cfg(test)]
fn should_close_mark(folder: &Path, session: &str, handed: &Handed, room: Option<&str>) -> bool {
    should_close_mark_in(folder, session, handed, room, None)
}

fn should_close_mark_in(
    folder: &Path,
    session: &str,
    handed: &Handed,
    room: Option<&str>,
    thread: Option<&str>,
) -> bool {
    let Ok(text) = std::fs::read_to_string(open_file(folder, session)) else {
        return false;
    };
    if !thread_matches(mark_thread(&text), thread) {
        return false;
    }
    let Some(mark) = OpenMark::parse(&text) else {
        return false;
    };
    mark.matches_end(handed, room)
}

fn interrupted_file(folder: &Path, room: &str, turn: &str) -> PathBuf {
    let turn_part =
        if !turn.is_empty() && turn.len() <= 128 && turn.bytes().all(|b| b.is_ascii_hexdigit()) {
            turn.to_string()
        } else {
            asks_digest(turn)
        };
    let name = format!("{}-{turn_part}", asks_digest(room));
    folder.join(INTERRUPTED_TURNS).join(name)
}

/// The interrupted openings that wait in the key folder.
fn pending_interrupted(folder: &Path) -> Vec<InterruptedRecord> {
    let Ok(entries) = std::fs::read_dir(folder.join(INTERRUPTED_TURNS)) else {
        return Vec::new();
    };
    let files = entries.flatten().map(|entry| entry.path());
    files
        .filter(|path| path.extension().is_none_or(|e| e != "part"))
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .filter_map(|text| serde_json::from_str::<Value>(&text).ok())
        .filter_map(|record| InterruptedRecord::from_json(&record))
        .collect()
}

fn pending_interrupted_turns(folder: &Path, room: &str) -> BTreeSet<String> {
    let pending = pending_interrupted(folder).into_iter();
    let here = pending.filter(|record| record.room == room);
    here.map(|record| record.turn).collect()
}

/// Until when (milliseconds) what `session` wrote is of an interrupted opening that waits in the key
/// folder: the message that closes that turn names it, and no other turn does.
pub(super) fn interrupted_until(folder: &Path, session: Option<&str>) -> Option<u64> {
    let pending = pending_interrupted(folder).into_iter();
    let own = pending
        .filter(|record| Some(record.session.as_str()) == session)
        .map(|record| record.until());
    let open_cut = session
        .and_then(|s| OpenMark::read(folder, s))
        .and_then(|mark| mark.cut)
        .map(|cut| cut.at)
        .filter(|&at| at > 0);
    own.chain(open_cut).max()
}

#[cfg(test)]
fn persist_interrupted(folder: &Path, record: &InterruptedRecord) -> Result<(), String> {
    persist_cut(folder, record, None, None, &BTreeSet::new(), &[], false)
}

/// Keeps `record` for a later start, with where the transcript holds what was said until the cut,
/// the cutting ask's digest alone, any note IDs already booked by a later turn, and any `--goes-on`
/// continuation digests of this turn.
fn persist_cut(
    folder: &Path,
    record: &InterruptedRecord,
    said: Option<&Stretch>,
    cut_by: Option<&AskDigest>,
    booked: &BTreeSet<String>,
    went_on: &[WentOn],
    close_empty: bool,
) -> Result<(), String> {
    let dir = folder.join(INTERRUPTED_TURNS);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{INTERRUPTED_TURNS}: {e}"))?;
    let file = interrupted_file(folder, &record.room, &record.turn);
    let staged = file.with_extension(format!("{}.part", std::process::id()));
    let mut kept = record.to_json();
    kept[SAID] = json!(said);
    if let Some(by) = cut_by {
        kept[CUT_BY] = json!(by.as_str());
    }
    if !booked.is_empty() {
        kept[BOOKED] = json!(booked);
    }
    if !went_on.is_empty() {
        let digests: Vec<String> = went_on.iter().map(|w| w.ask.digest_str()).collect();
        kept[WENT_ON_FIELD] = json!(digests);
    }
    if close_empty {
        kept[CLOSE_EMPTY] = json!(true);
    }
    std::fs::write(&staged, kept.to_string()).map_err(|e| format!("{INTERRUPTED_TURNS}: {e}"))?;
    if let Err(e) = std::fs::rename(&staged, &file) {
        let _ = std::fs::remove_file(&staged);
        return Err(format!("{INTERRUPTED_TURNS}: {e}"));
    }
    Ok(())
}

fn opened_by_record(turn: &Value, record: &InterruptedRecord) -> bool {
    let whole = whole_text(turn);
    if !whole.starts_with(OPENED) {
        return false;
    }
    let (open_session, open_ask) = opened_of(&whole);
    let open_ask = open_ask.filter(|a| !a.is_empty());
    if open_session.as_deref() == Some(record.session.as_str()) {
        return open_ask
            .is_none_or(|oa| record.asks.is_promptless() || AskDigest::of(&oa) == record.asks);
    }
    if open_session
        .as_deref()
        .is_some_and(|s| record.took.iter().any(|d| d == s))
    {
        return open_ask.is_none();
    }
    false
}

pub(super) fn is_already_settled_read_error(error: &str) -> bool {
    refusal_code(error).is_some_and(|c| c == "talk.not_in_room" || c == "talk.turn_not_found")
}

fn is_already_complete_post_error(error: &str) -> bool {
    refusal_code(error) == Some("talk.link_refused") && error.contains("complete")
}

/// Closes the turn of `record` as `cut` tells it, with what its session wrote in it `until` then. A
/// closing that holds private material, or that the door refuses for what it holds, is the one fixed
/// line of every refused end ([`NOT_KEPT_WHOLE`]).
fn reconcile_record(
    hook: &Hook,
    record: &InterruptedRecord,
    cut: &Handed,
    until: u64,
    excluded: &BTreeSet<String>,
    close_empty_promptless: bool,
) -> ReconcileOutcome {
    let place = record.place.as_deref().or(hook.place.as_deref());
    if place.is_none() {
        return ReconcileOutcome::Deferred("no place given to reconcile interrupted turn".into());
    }
    let mut refused = cut.restricted();
    let turn_val = json!(record.turn);
    for attempt in 1..=POST_AGAIN {
        let read = match hook.call_at(place, READ_TURN, &turn_args(&record.room, &turn_val)) {
            Ok(read) => read,
            Err(e) if is_already_settled_read_error(&e) => return ReconcileOutcome::AlreadySettled,
            Err(e) => return ReconcileOutcome::Deferred(e),
        };
        let person = read
            .pointer("/receipt/actor/id")
            .cloned()
            .unwrap_or(Value::Null);
        let Some(turn) = read.pointer("/output/turn").filter(|t| !t.is_null()) else {
            return ReconcileOutcome::AlreadySettled;
        };
        if turn["end"] != "Incomplete"
            || closing::closed(turn)
            || (!person.is_null() && turn["row"]["author"] != person)
            || !opened_by_record(turn, record)
        {
            return ReconcileOutcome::AlreadySettled;
        }
        let wrote =
            match hook.wrote_until(place, turn, until, &record.session, &record.took, excluded) {
                Ok(wrote) => wrote,
                Err(e) => return ReconcileOutcome::Deferred(e),
            };
        if !close_empty_promptless
            && record.asks.is_promptless()
            && wrote.is_empty()
            && cut.work.spoken().is_empty()
        {
            return ReconcileOutcome::AlreadySettled;
        }
        let texts = if refused {
            vec![format!("{UNREAD}{NOT_KEPT_WHOLE}")]
        } else {
            cut.recording(Some(&whole_text(turn)), &wrote, &current_seat())
        };
        match hook.post_at(
            place,
            &record.room,
            turn["row"]["thread"].as_str(),
            &turn_val,
            &turn_val,
            &texts,
            "Incomplete",
        ) {
            Ok(_) => {
                let texts = texts.iter().map(|text| json!({"text": text}));
                let closed = json!({"messages": texts.collect::<Vec<_>>()});
                let notice = Closing::of(&closed).map(|closing| ReconciledNotice {
                    room: record.room.clone(),
                    turn: record.turn.clone(),
                    at: text_of(&turn["row"]["at"]),
                    closing,
                });
                return notice.map_or(
                    ReconcileOutcome::AlreadySettled,
                    ReconcileOutcome::Reconciled,
                );
            }
            Err(e) if is_already_complete_post_error(&e) => {
                return ReconcileOutcome::AlreadySettled;
            }
            Err(e) if attempt == POST_AGAIN => return ReconcileOutcome::Deferred(e),
            Err(e) => match refusal_code(&e) {
                Some("gate.stale") => pause_before(attempt),
                Some(code) if !refused && !code.starts_with("host.") => refused = true,
                _ => return ReconcileOutcome::Deferred(e),
            },
        }
    }
    ReconcileOutcome::Deferred("talk.turn.post: gate.stale after retries".into())
}

fn retry_interrupted(hook: &Hook, folder: &Path) -> Vec<ReconciledNotice> {
    let Ok(entries) = std::fs::read_dir(folder.join(INTERRUPTED_TURNS)) else {
        return Vec::new();
    };
    let mut notices = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some() {
            continue;
        }
        let claimed = path.with_extension(format!("{}.retrying", std::process::id()));
        if std::fs::rename(&path, &claimed).is_err() {
            continue;
        }
        let kept = std::fs::read_to_string(&claimed)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .unwrap_or_default();
        let Some(record) = InterruptedRecord::from_json(&kept) else {
            let _ = std::fs::remove_file(&claimed);
            continue;
        };
        let said = serde_json::from_value::<Stretch>(kept[SAID].clone()).ok();
        let cut_by = kept[CUT_BY].as_str().and_then(AskDigest::parse);
        let booked: BTreeSet<String> = kept[BOOKED]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let close_empty = kept[CLOSE_EMPTY].as_bool().unwrap_or(false);
        match reconcile_record(
            hook,
            &record,
            &Handed::cut(said.as_ref(), cut_by),
            record.until(),
            &booked,
            close_empty,
        ) {
            ReconcileOutcome::Reconciled(notice) => {
                let _ = std::fs::remove_file(&claimed);
                notices.push(notice);
            }
            ReconcileOutcome::AlreadySettled => {
                let _ = std::fs::remove_file(&claimed);
            }
            ReconcileOutcome::Deferred(e) => {
                let _ = std::fs::rename(&claimed, &path);
                eprintln!(
                    "oneiron hook: interrupted turn {} not reconciled yet \
                     (kept in {INTERRUPTED_TURNS} for retry): {e}",
                    record.turn
                );
            }
        }
    }
    notices
}

/// Closes the turn `session` left open when a new ask (identified by `new_asked` digest alone,
/// never its raw words) arrives, or at an earlier recorded cut on its mark. An opening that asked
/// nothing is a turn once something was done in it (or when `close_empty_promptless` is set for a
/// private ask that does not open a replacement turn): else it is left as it is.
fn reconcile_prior_opening(
    hook: &Hook,
    folder: &Path,
    session: &str,
    new_asked: &AskDigest,
    transcript: Option<&Transcript>,
    close_empty_promptless: bool,
) -> Option<ReconciledNotice> {
    if session.starts_with(DOOR_SESSION) || session.starts_with(HOOK_SESSION) {
        return None;
    }
    let old_mark = OpenMark::read(folder, session)?;
    let (cut_by, recorded_at, recorded_said) = match &old_mark.cut {
        Some(recorded) => (
            recorded.by.clone(),
            Some(recorded.at),
            recorded.said.clone(),
        ),
        None => (new_asked.clone(), None, None),
    };
    let fallback_log = transcript
        .is_none()
        .then(|| old_mark.log.as_ref().and_then(Transcript::refresh_local))
        .flatten();
    let log = transcript.or(fallback_log.as_ref());
    let need_log = recorded_said.is_none() || recorded_at == Some(0);
    let cut_stretch = need_log
        .then(|| log.and_then(|log| log.stretch_and_cut_at(&old_mark, Some(&cut_by))))
        .flatten();
    let said = recorded_said.or_else(|| cut_stretch.as_ref().and_then(|c| c.stretch.clone()));
    let cut = match (
        said.as_ref(),
        cut_stretch.as_ref().and_then(|c| c.bytes.as_deref()),
    ) {
        (Some(stretch), _) => Handed::cut(Some(stretch), Some(cut_by.clone())),
        (None, Some(bytes)) => Handed::cut_bytes(bytes, Some(cut_by.clone())),
        (None, None) => Handed::cut(None, Some(cut_by.clone())),
    };
    let old_asks = match old_mark.asks {
        Some(BoundAsk::Named(asks)) => asks,
        _ => AskDigest::of(""),
    };
    let close_empty = close_empty_promptless || old_mark.cut.is_some();
    let wrote = std::fs::read_to_string(session_file(folder, session));
    if !close_empty
        && old_asks.is_promptless()
        && cut.work.spoken().is_empty()
        && !wrote.is_ok_and(|notes| !notes.trim().is_empty())
    {
        return None;
    }
    let old_turn = old_mark.turn.filter(|t| !t.is_empty())?;
    let old_room = old_mark
        .room
        .or_else(|| hook.room.clone())
        .filter(|r| !r.is_empty())?;
    let resolved_at = match (recorded_at, cut_stretch.as_ref().map(|c| c.cut_at)) {
        (Some(0) | None, Some(CutMoment::At(ms))) => Some(ms),
        (Some(0), _) => Some(0),
        (Some(ms), _) => Some(ms),
        (None, _) => None,
    };
    let at = resolved_at.unwrap_or_else(now_millis);
    let until = resolved_at.unwrap_or(u64::MAX);
    let record = InterruptedRecord {
        session: session.to_string(),
        place: old_mark.place.or_else(|| hook.place.clone()),
        room: old_room,
        turn: old_turn,
        asks: old_asks,
        took: old_mark.took,
        why: closing::CUT.into(),
        at,
    };
    match reconcile_record(hook, &record, &cut, until, &old_mark.booked, close_empty) {
        ReconcileOutcome::Reconciled(notice) => {
            mark_closed(folder, session);
            Some(notice)
        }
        ReconcileOutcome::AlreadySettled => {
            mark_closed(folder, session);
            None
        }
        // An opening that asked nothing stays as it is: the end of its session's ask takes it up.
        ReconcileOutcome::Deferred(_) if !close_empty && record.asks.is_promptless() => None,
        ReconcileOutcome::Deferred(e) => {
            match persist_cut(
                folder,
                &record,
                said.as_ref(),
                Some(&cut_by),
                &old_mark.booked,
                &old_mark.went_on,
                close_empty,
            ) {
                Ok(()) => {
                    mark_closed(folder, session);
                }
                Err(pe) => eprintln!("oneiron hook: failed to persist {INTERRUPTED_TURNS}: {pe}"),
            }
            eprintln!(
                "oneiron hook: interrupted turn {} not reconciled yet \
                 (kept in {INTERRUPTED_TURNS} for retry): {e}",
                record.turn
            );
            None
        }
    }
}

fn json_str<'a>(o: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| o.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn is_failure_event_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "failure",
        "failed",
        "error",
        "interrupted",
        "interrupt",
        "killed",
        "aborted",
        "crashed",
        "cancelled",
        "canceled",
    ]
    .iter()
    .any(|suffix| lower.ends_with(suffix))
}

fn failure_event_reason(o: &serde_json::Map<String, Value>) -> Option<String> {
    let event = json_str(o, &["hook_event_name", "event"]);
    let err = json_str(o, &["error", "failure"]);
    let details = json_str(o, &["error_details", "reason", "message"]);
    if let Some(ev) = event.filter(|e| is_failure_event_name(e)) {
        let detail = match (err, details) {
            (Some(e), Some(d)) if d != e => format!("{e} ({d})"),
            (Some(e), _) => e.to_string(),
            (None, Some(d)) => d.to_string(),
            (None, None) => "turn ended by failure event without a kept answer".to_string(),
        };
        return Some(one_line(&format!("{ev}: {detail}"), 600));
    }
    let has_answer = [
        "said",
        "response",
        "last_assistant_message",
        "transcript_path",
        "exchange_parts",
    ]
    .iter()
    .any(|k| o.get(*k).is_some_and(|v| !v.is_null()));
    if !has_answer && let Some(e) = err {
        let detail = match details {
            Some(d) if d != e => format!("{e} ({d})"),
            _ => e.to_string(),
        };
        return Some(one_line(&format!("failure event: {detail}"), 600));
    }
    None
}

fn session_end_reason(o: &serde_json::Map<String, Value>) -> Option<String> {
    let event = json_str(o, &["hook_event_name", "event"])?;
    if !event.eq_ignore_ascii_case("SessionEnd") && !event.eq_ignore_ascii_case("session_end") {
        return None;
    }
    let detail = json_str(o, &["reason", "error", "message"])
        .unwrap_or("session ended without a Stop answer");
    Some(one_line(&format!("{event}: {detail}"), 600))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook::ASKED;

    fn end_of(asked: Option<&str>, said: &str) -> Handed {
        let mut end = Handed {
            asked: asked.map(str::to_owned),
            session: Some("s".into()),
            ..Handed::default()
        };
        end.work.text(said);
        end
    }

    fn file_of(folder: &Path, mark: &str) -> String {
        std::fs::read_to_string(open_file(folder, mark)).unwrap()
    }

    /// A mark is bound to its turn, its room and the whole of its ask, of which it keeps no word: only the end of that ask
    /// in that room takes it away, or one that names no ask or was killed. A mark with no ask is anybody's.
    #[test]
    fn open_mark_binds_turn_and_digest_without_prompt_text_and_gates_consumption() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let ask = "a confidential sentence ".repeat(120) + "audit ledger A.";
        let other = ask.replace("ledger A", "ledger B");
        bind_open_mark(folder, "s", None, "r1", "t1", &ask);
        assert!(!file_of(folder, "s").contains("confidential"));
        let mark = OpenMark::read(folder, "s").unwrap();
        assert_eq!(
            (mark.room.as_deref(), mark.turn.as_deref()),
            (Some("r1"), Some("t1"))
        );
        assert!(mark.interrupted_by(&other).is_some() && mark.interrupted_by(&ask).is_none());
        let killed = format!("{ENDED_WITHOUT_END_MARK}harness gone");
        for (asked, said, room, closes) in [
            (Some(ask.as_str()), "done", "r1", true),
            (Some(&other), "done", "r1", false),
            (Some(&ask), "done", "r2", false),
            (None, "done", "r1", true),
            (
                Some("the start of session s by its hook"),
                &killed,
                "r1",
                true,
            ),
        ] {
            assert_eq!(
                should_close_mark(folder, "s", &end_of(asked, said), Some(room)),
                closes
            );
        }
        mark_open(folder, "old form");
        bind_open_mark(folder, "no ask", None, "r1", "t2", " \n");
        for mark in ["old form", "no ask"] {
            assert!(should_close_mark(
                folder,
                mark,
                &end_of(Some(&other), "done"),
                Some("r1")
            ));
            assert!(
                OpenMark::read(folder, mark)
                    .unwrap()
                    .interrupted_by(&ask)
                    .is_none()
            );
        }
    }

    /// A start is told, the oldest first, of the turns that other named sessions of its key hold open in other rooms, and
    /// of no other: one in its own room, its own, one whose start named no session or opened no turn, and one that has
    /// ended since, was not kept or is another person's.
    #[test]
    fn a_start_is_told_of_the_turns_other_sessions_hold_open() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let nameless = sessionless_mark("an ask");
        for (mark, room, turn) in [
            ("main", "r1", "t1"),
            ("fork", "r2", "t2"),
            (&nameless, "r2", "t3"),
            ("later", "r3", "t4"),
            ("beside", "r1", "t5"),
        ] {
            bind_open_mark(folder, mark, Some(r#"{"world": 1}"#), room, turn, "an ask");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        mark_open(folder, "no turn");
        let told = |session, room| {
            let open = open_elsewhere(folder, session, room).into_iter();
            open.map(|open| open.turn).collect::<Vec<_>>()
        };
        assert_eq!(told(Some("main"), Some("r1")), ["t2", "t4"]);
        assert_eq!(told(None, None), ["t1", "t2", "t4", "t5"]);
        let door = format!("{DOOR_SESSION}1-1");
        bind_open_mark(folder, &door, None, "r1", "t1", "");
        assert_eq!(told(Some("main"), None), ["t2", "t4", "t5"]);

        let open = open_elsewhere(folder, Some("main"), Some("r1")).remove(0);
        assert_eq!(open.place.as_deref(), Some(r#"{"world":1}"#));
        let read = |end: &str, by: &str, asked: &str, more: &str| {
            let opening = format!("{OPENED}: 0 lines\nsession: fork\n{ASKED}{asked}");
            let turn = json!({"end": end, "row": {"author": by, "at": 1_766_556_000_000_u64},
                "messages": [{"text": opening}, {"text": more}]});
            json!({"output": {"turn": turn}, "receipt": {"actor": {"id": "p1"}}})
        };
        let begun = "- another session of yours (fork) has its turn open in room r2 \
                     since 2025-12-24T06:00:00Z";
        for (asked, said) in [
            ("mend\nthe  lock", "asked: mend the lock"),
            ("", "nothing asked yet"),
        ] {
            let line = open.line(&read("Incomplete", "p1", asked, ""));
            assert_eq!(line, Some(format!("{begun}, {said}")));
        }
        let lost = format!("{UNREAD}cut");
        for (end, by, more) in [
            ("Complete", "p1", ""),
            ("Incomplete", "p2", ""),
            ("Incomplete", "p1", &lost),
        ] {
            assert_eq!(open.line(&read(end, by, "an ask", more)), None);
        }
    }

    /// A turn that the next ask cut, or whose harness died, is closed: no start is told of it as open.
    #[test]
    fn a_turn_closed_with_no_answer_is_told_to_no_other_session_as_open() {
        let open = OpenElsewhere {
            label: "t2".into(),
            place: None,
            room: "r2".into(),
            turn: "t2".into(),
        };
        let told = |last: &str| {
            let opening = format!("{OPENED}: 0 lines\nsession: fork\n{ASKED}an ask");
            let turn = json!({"end": "Incomplete", "row": {"author": "p1", "at": 1},
                "messages": [{"text": opening}, {"text": last}]});
            open.line(&json!({"output": {"turn": turn}, "receipt": {"actor": {"id": "p1"}}}))
        };
        assert!(told("still at it").is_some());
        for last in [closing::CUT, &format!("{}killed", closing::DIED)] {
            assert_eq!(told(last), None);
        }
    }

    /// Of the door's marks, a start takes the newest one of its room that holds no ask and whose server lives, and leaves
    /// every other as it was.
    #[test]
    fn the_one_door_chooser_takes_the_rooms_newest_live_promptless_door_alone() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let doors = [
            "80-older",
            "81-newer",
            "82-named",
            "83-elsewhere",
            "84-dead",
            "85-reused",
        ];
        let doors = doors.map(|door| format!("{DOOR_SESSION}{door}"));
        let [older, newer, named, elsewhere, dead, reused] = &doors;
        for (mark, room, ask) in [
            (older, "r1", ""),
            (newer, "r1", ""),
            (named, "r1", "an ask"),
            (elsewhere, "r2", ""),
        ] {
            bind_open_mark(folder, mark, None, room, "t", ask);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        // The newest of all, but their servers are gone: no process has the one's number, and the other's is this
        // process's with another start time.
        for (mark, server) in [(dead, 999_999_999), (reused, std::process::id())] {
            let text = format!("{mark}\n{}\n1/1\n{server}/1\n{ROOM_LINE}r1\n", u128::MAX);
            std::fs::write(open_file(folder, mark), text).unwrap();
        }
        let chosen = |session: &str, room| find_adoptable_door(folder, Some(session), room);
        for (session, room, door) in [
            ("s1", Some("r1"), Some(newer)),
            ("s1", Some("r2"), Some(elsewhere)),
            ("s1", Some("r3"), None),
            ("s1", None, None),
            (older, Some("r1"), None),
        ] {
            assert_eq!(chosen(session, room).as_ref(), door, "{session} {room:?}");
        }
        let others = || [older, named, elsewhere, dead, reused].map(|mark| file_of(folder, mark));
        let before = others();
        adopt_door_mark(folder, "s1", newer, None, Some("r1"), "adopted hook task");
        assert!(!open_file(folder, newer).exists() && others() == before);
        assert_eq!(OpenMark::read(folder, "s1").unwrap().took, [newer.clone()]);
        assert_eq!(chosen("s2", Some("r1")).as_ref(), Some(older));
    }

    /// An end takes the turn its mark names and no other, not even an older one of the same ask; one whose ask the mark does
    /// not hold takes none, and one that was interrupted is never completed.
    #[test]
    fn end_matcher_binds_mark_turn_and_rejects_stale_and_interrupted_openings() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let turn = |id: &str, end: &str, ask: &str| {
            json!({"turn": id, "end": end, "row": {"author": "p1", "at": 20},
                "messages": [{"text": format!("{OPENED}: 0 lines\nsession: s\n{ASKED}{ask}")}]})
        };
        let open = "Incomplete";
        let (stale, first, second) = (
            turn("stale", open, ""),
            turn("first", open, "ask Y"),
            turn("second", open, "ask Y"),
        );
        let ended = turn("first", "Complete", "ask Y");
        let record = InterruptedRecord {
            session: "s".into(),
            place: Some(r#"{"world":"01aa"}"#.into()),
            room: "r1".into(),
            turn: "first".into(),
            asks: AskDigest::of("ask Y"),
            took: vec![],
            why: "a new ask".into(),
            at: 99,
        };
        for (mark, turns, asked, interrupted, picks) in [
            (
                Some("first"),
                [&first, &stale],
                "ask Y",
                false,
                Some("first"),
            ),
            (Some("first"), [&first, &stale], "ask Z", false, None),
            (None, [&ended, &stale], "ask Z", false, None),
            (
                Some("second"),
                [&first, &second],
                "ask Y",
                false,
                Some("second"),
            ),
            (None, [&first, &first], "ask Y", true, None),
        ] {
            mark_closed(folder, "s");
            if let Some(turn) = mark {
                bind_open_mark(folder, "s", None, "r1", turn, "ask Y");
            }
            if interrupted {
                persist_interrupted(folder, &record).unwrap();
            }
            let end = end_of(Some(asked), "an answer");
            let matcher = EndMatcher::new(Some(folder), Some("s"), &end, Some(asked), &[], "r1");
            let turns = turns.map(Value::clone);
            let picked = matcher.pick_open(&turns, &json!("p1"));
            assert_eq!(
                picked.map(|turn| turn["turn"].as_str().unwrap()),
                picks,
                "{mark:?} {asked}"
            );
        }
        let kept = std::fs::read_to_string(interrupted_file(folder, "r1", "first")).unwrap();
        let read = InterruptedRecord::from_json(&serde_json::from_str(&kept).unwrap());
        assert!(read == Some(record) && !kept.contains("ask Y"));
    }

    /// Of the starts that named no session and asked the same in two threads, an end told a thread has that thread's
    /// mark, for its turn and to take away, and no other; one told none has the newest, with the thread it names.
    #[test]
    fn an_end_of_no_session_has_the_mark_of_its_own_thread() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let ask = "oil the hinge";
        let marks = ["p1", "p2"].map(|thread| {
            let mark = sessionless_mark(ask);
            let turn = format!("in {thread}");
            bind_open_mark_in(folder, &mark, None, "r1", Some(thread), &turn, ask);
            mark
        });
        let end = end_of(Some(ask), "oiled");
        let has = |room, thread| {
            let scope = (room, thread);
            let matcher = EndMatcher::new(Some(folder), None, &end, Some(ask), &[], scope);
            (matcher.bound_thread, matcher.bound_turn)
        };
        let of = |thread: &str| (Some(thread.to_owned()), Some(format!("in {thread}")));
        assert_eq!(has("r1", Some("p1")), of("p1"));
        assert_eq!(has("r1", None), of("p2"));
        assert_eq!(has("r1", Some("p3")), (None, None));
        assert_eq!(has("r2", None), (None, None));
        for (thread, left) in [("p3", [true, true]), ("p1", [false, true])] {
            close_sessionless_in(folder, Some(ask), Some("r1"), Some(thread));
            let open = marks
                .each_ref()
                .map(|mark| open_file(folder, mark).exists());
            assert_eq!(open, left, "{thread}");
        }
    }

    // Guards against an end in another room closing an adopted mark and losing its opening.
    #[test]
    fn an_adopted_door_mark_binds_the_room_of_the_door_turn_it_adopts() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let door = format!("{DOOR_SESSION}77-abc");
        bind_open_mark(folder, &door, None, "r1", "t-door-1", "");
        adopt_door_mark(folder, "s1", &door, None, Some("r2"), "adopted hook task");
        let mark = OpenMark::read(folder, "s1").unwrap();
        assert_eq!(mark.room.as_deref(), Some("r1"));
        assert_eq!(mark.took, vec![door]);
    }

    /// The event of a harness that failed or was interrupted is an end that could not be read, whatever was half said.
    #[test]
    fn failure_event_json_takes_unread_path_without_stop() {
        for (event, why) in [
            (
                json!({"hook_event_name": "StopFailure", "error": "rate_limit", "last_assistant_message": "half"}),
                "rate_limit",
            ),
            (
                json!({"hook_event_name": "SessionEnd", "reason": "interrupted"}),
                "interrupted",
            ),
        ] {
            let end = Handed::of(&event.to_string());
            let unread = end.unread.clone().unwrap();
            assert!(
                unread.contains(event["hook_event_name"].as_str().unwrap()) && unread.contains(why)
            );
            assert!(end.work.spoken().is_empty() && end.whole().starts_with(UNREAD));
        }
    }

    proptest::proptest! {
        /// Property law for `OpenMark::tie` (Design's A, B, C):
        /// - A recorded cut always yields `OwnTurnOnly`.
        /// - With a valid place (same path, `end_bytes >= start_bytes`, readable inputs):
        ///   - All inputs before `begins` -> `OwnTurnOnly` even on equal words.
        ///   - First input at/after `begins` is the last -> `CompletesOpen` iff words do not
        ///     contradict, else `OwnTurnOnly` (Rule B, never `CutsOpen`).
        ///   - Extra later inputs beyond `went_on` -> `CutsOpen` even on equal words.
        /// - With no place (shorter transcript, other path, missing log, or `unread`) ->
        ///   never `CutsOpen`; `CompletesOpen` iff uncut, same room, and words do not contradict.
        #[test]
        fn end_tie_obeys_place_order_and_no_place_never_cuts(
            begins in 0u64..400u64,
            before_count in 0usize..3usize,
            after_count in 0usize..4usize,
            went_on_count in 0usize..3usize,
            same_words in proptest::bool::ANY,
            mark_cut in proptest::bool::ANY,
            same_path in proptest::bool::ANY,
            shorter in proptest::bool::ANY,
            has_log in proptest::bool::ANY,
        ) {
            let open_ask = "go on";
            let other_ask = "paint the fence";
            let end_ask = if same_words { open_ask } else { other_ask };
            let mark_path = "/tmp/proptest-a.jsonl";
            let end_path = if same_path { mark_path } else { "/tmp/proptest-b.jsonl" };

            let mut inputs = Vec::new();
            for i in 0..before_count {
                if begins == 0 {
                    break;
                }
                let row = (i as u64).min(begins - 1);
                inputs.push(turn_walk::TranscriptInput {
                    row,
                    end: row + 1,
                    asked: Some(end_ask.into()),
                    image_only: false,
                    timestamp_ms: None,
                });
            }
            for i in 0..after_count {
                let row = begins + (i as u64) * 20;
                inputs.push(turn_walk::TranscriptInput {
                    row,
                    end: row + 10,
                    asked: Some(end_ask.into()),
                    image_only: false,
                    timestamp_ms: None,
                });
            }
            let max_end_bytes = inputs.last().map_or(begins, |inp| inp.row + 10).max(begins);
            let end_bytes = if shorter && begins > 0 {
                begins - 1
            } else {
                max_end_bytes
            };

            let mark = OpenMark {
                session: "s".into(),
                place: None,
                room: Some("r1".into()),
                turn: Some("t1".into()),
                asks: Some(BoundAsk::of(open_ask)),
                took: Vec::new(),
                log: has_log.then(|| Transcript::marked(&format!("{begins} {mark_path}")).unwrap()),
                cut: mark_cut.then(|| RecordedCut {
                    at: 1,
                    by: AskDigest::of(other_ask),
                    said: None,
                }),
                booked: BTreeSet::new(),
                went_on: (0..went_on_count)
                    .map(|_| WentOn {
                        ask: BoundAsk::of(open_ask),
                        log: None,
                    })
                    .collect(),
            };
            let handed = Handed {
                asked: Some(end_ask.into()),
                session: Some("s".into()),
                transcript: has_log
                    .then(|| Transcript::marked(&format!("{end_bytes} {end_path}")).unwrap()),
                transcript_scan: has_log.then(|| turn_walk::TranscriptScan {
                    from: 0,
                    bytes: end_bytes,
                    inputs: inputs.clone(),
                    work_rows: Vec::new(),
                }),
                ..Handed::default()
            };

            let tie = mark.tie(&handed, Some("r1"));
            if mark_cut {
                proptest::prop_assert_eq!(tie, EndTie::OwnTurnOnly);
                return Ok(());
            }
            let with_place = has_log && same_path && end_bytes >= begins && !inputs.is_empty();
            if !with_place {
                proptest::prop_assert_ne!(tie, EndTie::CutsOpen);
                let expected = if same_words {
                    EndTie::CompletesOpen
                } else {
                    EndTie::OwnTurnOnly
                };
                proptest::prop_assert_eq!(tie, expected);
            } else if after_count == 0 {
                // Every input stands before `begins`: late end, even when words equal!
                proptest::prop_assert_eq!(tie, EndTie::OwnTurnOnly);
            } else if after_count == 1 {
                let expected = if same_words {
                    EndTie::CompletesOpen
                } else {
                    EndTie::OwnTurnOnly
                };
                proptest::prop_assert_eq!(tie, expected);
            } else {
                // after_count > 1: inputs[first+1..=last] must each match `went_on` (all "go on").
                let taken_in = same_words && (after_count - 1) <= went_on_count;
                let expected = if taken_in {
                    EndTie::CompletesOpen
                } else {
                    EndTie::CutsOpen
                };
                proptest::prop_assert_eq!(tie, expected);
            }
        }
    }
}
