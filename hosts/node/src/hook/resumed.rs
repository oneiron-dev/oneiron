//! Resumed-session opening binding, interrupted-opening reconciliation, and whole-ask end matching
//! (row m3-resume-keeps-the-right-opening).

use super::{
    DOOR_SESSION, ENDED_WITHOUT_END_MARK, GIVEN_AT_DOOR, HARNESS, HOOK_SESSION, Handed, Hook,
    KEPT_BY, MACHINE, OPEN_TURNS, OPENED, POST_AGAIN, Part, READ_TURN, ROOM_LINE, ROOM_TURNS, TOOK,
    UNREAD, asks_digest, close_killed_starts, close_sessionless_in, closing_text, doors_taken,
    exchange, flat, harness_of, kept_by_live, lineage, mark_closed, mark_open, mark_opened,
    newest_room_args, one_line, open_file, open_in_room, opened_of, over_ssh, own_turn,
    pause_before, post_args, refusal_code, same_harness, server_gone, session_of, sessionless_mark,
    standing, text_of, this_machine, turn_args, unkept, view, whole_text, words_of,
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

/// Mark file line binding the actual posted turn ID of an open turn.
const TURN_LINE: &str = "turn ";
/// Mark file line binding the normalized whole-ask FNV-1a digest (never raw prompt text).
const ASKS_LINE: &str = "asks ";
/// Mark file line binding the place JSON of an open turn.
const PLACE_LINE: &str = "place ";

/// Whether a line in a mark file is bound metadata rather than a process lineage entry.
pub(super) fn is_mark_meta(line: &str) -> bool {
    line.starts_with(ROOM_LINE)
        || line.starts_with(TURN_LINE)
        || line.starts_with(ASKS_LINE)
        || line.starts_with(TOOK)
        || line.starts_with(PLACE_LINE)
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

    pub(super) fn contradicts_ask(&self, asked: &str) -> bool {
        let Self::Named(bound) = self else {
            return false;
        };
        AskDigest::of(asked) != *bound
    }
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
            }
        }
        Some(Self {
            session,
            place,
            room,
            turn,
            asks,
            took,
        })
    }

    pub(super) fn read(folder: &Path, session: &str) -> Option<Self> {
        let text = std::fs::read_to_string(open_file(folder, session)).ok()?;
        Self::parse(&text)
    }

    /// Reads the active open mark, falling back to `<mark>.<pid>.closing` during killed-start
    /// closing so the closing end binds the exact turn the killed session opened.
    fn read_for_end(folder: &Path, session: &str, killed: bool) -> Option<Self> {
        let file = open_file(folder, session);
        let text = std::fs::read_to_string(&file)
            .ok()
            .or_else(|| killed.then(|| closing_text(&file)).flatten())?;
        Self::parse(&text)
    }

    /// Returns the older ask digest when this mark bound a non-promptless ask that differs from
    /// `new_asked`.
    pub(super) fn interrupted_by(&self, new_asked: &str) -> Option<&AskDigest> {
        let Some(BoundAsk::Named(old)) = &self.asks else {
            return None;
        };
        (AskDigest::of(new_asked) != *old).then_some(old)
    }

    /// Whether `handed` in `room` matches this open mark and may consume it.
    pub(super) fn matches_end(&self, handed: &Handed, room: Option<&str>) -> bool {
        if is_killed_closing(handed) {
            return true;
        }
        if let (Some(mark_room), Some(end_room)) = (self.room.as_deref(), room)
            && mark_room != end_room
        {
            return false;
        }
        let Some(bound) = &self.asks else {
            return true;
        };
        match handed.asked.as_deref().map(flat).filter(|a| !a.is_empty()) {
            None => true,
            Some(asked) => !bound.contradicts_ask(&asked),
        }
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

/// Notice of an older opening reconciled as unkept/Incomplete, surfaced at the subsequent start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReconciledNotice {
    pub(super) room: String,
    pub(super) turn: String,
    pub(super) at: String,
    pub(super) why: String,
}

impl ReconciledNotice {
    pub(super) fn line(&self) -> String {
        view::line(format!(
            "- your turn {} in room {} (at {}) is NOT Complete: \
             its end is not kept ({}); what you did and said in it is not in the vault",
            view::thing(&*self.turn),
            view::room(&*self.room),
            self.at,
            one_line(&self.why, 400)
        ))
    }
}

enum ReconcileOutcome {
    Reconciled(ReconciledNotice),
    AlreadySettled,
    Deferred(String),
}

/// Whole-ask and mark-aware open-turn matcher used by `Hook::end`.
pub(super) struct EndMatcher<'a> {
    session: Option<&'a str>,
    asked: Option<&'a str>,
    took: &'a [String],
    killed_closing: bool,
    bound_turn: Option<String>,
    bound_asks: Option<AskDigest>,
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
        room: &str,
    ) -> Self {
        let killed_closing = is_killed_closing(handed);
        let mark = folder
            .zip(session)
            .and_then(|(f, s)| OpenMark::read_for_end(f, s, killed_closing))
            .filter(|m| m.room.as_deref().is_none_or(|r| r == room));
        let bound_asks = mark.as_ref().and_then(|m| match &m.asks {
            Some(BoundAsk::Named(digest)) => Some(digest.clone()),
            _ => None,
        });
        let bound_turn = mark
            .as_ref()
            .filter(|m| m.matches_end(handed, Some(room)))
            .and_then(|m| m.turn.clone());
        let interrupted_turns = folder
            .map(|f| pending_interrupted_turns(f, room))
            .unwrap_or_default();
        Self {
            session,
            asked,
            took,
            killed_closing,
            bound_turn,
            bound_asks,
            interrupted_turns,
            scan_saw_own: Cell::new(false),
        }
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
        if turn["end"] != "Incomplete" || turn["row"]["author"] != *person || unkept(turn).is_some()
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
        let check_asked = (!self.killed_closing).then_some(self.asked).flatten();
        let by_self = own_turn(self.session, check_asked, &whole);
        let by_took = self
            .took
            .iter()
            .any(|door| own_turn(Some(door), check_asked, &whole));
        if !(by_self || by_took) {
            return false;
        }
        if !self.killed_closing
            && open_ask.is_none()
            && let (Some(mine), Some(bound)) = (self.asked, self.bound_asks.as_ref())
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
/// interrupted openings, reconciles a same-session prior opening for a different ask, handles
/// promptless door adoption, and runs `Hook::start`.
pub(super) fn run_start(
    hook: &Hook,
    words: &str,
    count: usize,
    session: Option<&str>,
    epoch: Option<standing::Epoch>,
) -> ExitCode {
    if exchange::sensitive(words) || (!words_of(words).is_empty() && hook.place.is_none()) {
        return hook.start(words, count, session, None, epoch, &[]);
    }
    if let Some(folder) = &hook.folder
        && let Some(line) = close_killed_starts(hook, folder, session)
    {
        println!("{line}");
    }
    let mut reconciled = Vec::new();
    if let Some(folder) = &hook.folder {
        reconciled.extend(retry_interrupted(hook, folder));
        if let Some(s) = session
            && let Some(notice) = reconcile_prior_opening(hook, folder, s, words)
        {
            reconciled.push(notice);
        }
    }
    let door_gave = hook
        .folder
        .as_deref()
        .and_then(|folder| find_adoptable_door(folder, session, hook.room.as_deref()));
    let mark = session
        .map(str::to_string)
        .unwrap_or_else(|| sessionless_mark(words));
    if let (Some(folder), Some(door)) = (&hook.folder, door_gave) {
        adopt_door_mark(
            folder,
            &mark,
            &door,
            hook.place.as_deref(),
            hook.room.as_deref(),
            words,
        );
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
    hook.start(words, count, session, Some(&mark), epoch, &reconciled)
}

/// Orchestrates `hook end`: gates door-taken turns and mark removal on matching the active mark.
pub(super) fn run_end(hook: &Hook, handed: &Handed, session: Option<&str>) -> ExitCode {
    let took = hook
        .folder
        .as_deref()
        .filter(|folder| took_allowed_for_end(folder, session, handed, hook.room.as_deref()))
        .map(|folder| doors_taken(folder, session, handed.asked.as_deref()))
        .unwrap_or_default();
    let (ended, kept) = hook.end(handed, session, &took);
    if !kept {
        return ended;
    }
    match (&hook.folder, session) {
        (Some(folder), Some(session)) => {
            if should_close_mark(folder, session, handed, hook.room.as_deref()) {
                mark_closed(folder, session);
            }
        }
        (Some(folder), None) => {
            close_sessionless_in(folder, handed.asked.as_deref(), hook.room.as_deref());
        }
        _ => {}
    }
    ended
}

/// Posts the opening turn when one was prepared, and binds the open mark ONLY on successful
/// opening (or writes a bare mark when no room opening was intended).
pub(super) fn finish_opening(
    hook: &Hook,
    session: Option<&str>,
    mark: Option<&str>,
    room: Option<&str>,
    asked: &str,
    opening: &Option<(&str, Value, String)>,
    first: Option<Result<Value, String>>,
) {
    if let (Some((room, _, text)), Some(first)) = (opening, first) {
        let (posted, tries) = hook.post_after_head(room, first, |head| {
            post_args(room, head, &Value::Null, text, "Incomplete")
        });
        match posted {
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
                    bind_open_mark(folder, mark, hook.place.as_deref(), room, turn, asked);
                }
            }
        }
        return;
    }
    if room.is_none()
        && let (Some(folder), Some(mark)) = (hook.folder.as_deref(), mark)
        && !open_file(folder, mark).exists()
    {
        mark_open(folder, mark);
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
        if let Some(part) = parts
            .iter_mut()
            .find(|p| p.name == "your turns whose end is not kept")
        {
            part.lines = unkept_lines.len();
        }
    } else if let Some(first) = unkept_lines.first() {
        parts.push(Part::of(
            first,
            unkept_lines.len(),
            "your turns whose end is not kept".into(),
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
/// without an answer, etc.) directly onto the unread path while delegating normal events to
/// `Handed::event`.
pub(super) fn handed_from_event(event: serde_json::Map<String, Value>) -> Handed {
    if let Some(reason) = failure_event_reason(&event) {
        let explicit = json_str(&event, &["unread"]).map(|why| one_line(why, 600));
        let asked = ["asked", "prompt"]
            .iter()
            .find_map(|k| event.get(*k).and_then(Value::as_str))
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);
        return Handed {
            asked,
            session: session_of(&event),
            unread: explicit.or(Some(reason)),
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
pub(super) fn find_adoptable_door(
    folder: &Path,
    session: Option<&str>,
    room: Option<&str>,
) -> Option<String> {
    if session.is_some_and(|s| s.starts_with(DOOR_SESSION)) {
        return None;
    }
    let files = std::fs::read_dir(folder.join(OPEN_TURNS)).ok()?;
    let reach = DoorReach::here(room);
    // of equally new marks, the last read, as before
    files
        .flatten()
        .filter(|f| f.path().extension().is_none())
        .filter_map(|file| reach.adoptable(&file))
        .max_by_key(|(at, _)| *at)
        .map(|(_, door)| door)
}

/// A hook start that may adopt a door's start: its processes, whether it runs at the far end of an
/// ssh ([`over_ssh`]), the room it was told, and the moment it looks (to age a mark's beat).
struct DoorReach<'a> {
    mine: Vec<String>,
    far: bool,
    room: Option<&'a str>,
    now: SystemTime,
}

impl<'a> DoorReach<'a> {
    fn here(room: Option<&'a str>) -> Self {
        Self {
            mine: lineage(),
            far: over_ssh(),
            room,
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
            && server_gone(&text, beat_age(file, self.now)).is_none();
        adoptable.then(|| (at, theirs.to_string()))
    }

    /// ROOM ISOLATION: a mark that names a room is in reach only of a start told that room, and only
    /// when it names no other, whatever the kinship and the ssh; a mark of the old format, which
    /// names no room, by its server's kinship with this start's harness ([`same_harness`]) or at
    /// the far end of an ssh.
    fn reaches(&self, text: &str, server: &[&str]) -> bool {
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

/// How many seconds ago the mark `file` was last beaten (its time of change); none when not read.
fn beat_age(file: &std::fs::DirEntry, now: SystemTime) -> Option<u64> {
    let beaten = file.metadata().and_then(|m| m.modified()).ok()?;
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
    let harness = if session.starts_with(DOOR_SESSION) {
        String::new()
    } else {
        format!("{HARNESS}{}\n", harness_of(&processes))
    };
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
        if !extra.is_empty() {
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

pub(super) fn bind_open_mark(
    folder: &Path,
    mark: &str,
    place: Option<&str>,
    room: &str,
    turn: &str,
    asked: &str,
) {
    let mut extras = vec![format!("{ROOM_LINE}{room}")];
    if let Some(place) = compact_place(place) {
        extras.push(format!("{PLACE_LINE}{place}"));
    }
    if !turn.is_empty() {
        extras.push(format!("{TURN_LINE}{turn}"));
    }
    extras.push(format!("{ASKS_LINE}{}", BoundAsk::of(asked).digest_str()));
    write_open_mark(folder, mark, &extras);
}

pub(super) fn adopt_door_mark(
    folder: &Path,
    mark: &str,
    door: &str,
    fallback_place: Option<&str>,
    fallback_room: Option<&str>,
    asked: &str,
) {
    let door_mark = OpenMark::read(folder, door);
    let place = door_mark
        .as_ref()
        .and_then(|m| m.place.as_deref())
        .or(fallback_place);
    let room = door_mark
        .as_ref()
        .and_then(|m| m.room.as_deref())
        .or(fallback_room);
    let turn = door_mark.as_ref().and_then(|m| m.turn.as_deref());
    let mut extras = vec![format!("{TOOK}{door}")];
    if let Some(room) = room.filter(|r| !r.is_empty()) {
        extras.push(format!("{ROOM_LINE}{room}"));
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

fn took_allowed_for_end(
    folder: &Path,
    session: Option<&str>,
    handed: &Handed,
    room: Option<&str>,
) -> bool {
    let Some(session) = session else {
        return true;
    };
    match OpenMark::read(folder, session) {
        Some(mark) => mark.matches_end(handed, room),
        None => true,
    }
}

fn should_close_mark(folder: &Path, session: &str, handed: &Handed, room: Option<&str>) -> bool {
    let Some(mark) = OpenMark::read(folder, session) else {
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

fn pending_interrupted_turns(folder: &Path, room: &str) -> BTreeSet<String> {
    let Ok(entries) = std::fs::read_dir(folder.join(INTERRUPTED_TURNS)) else {
        return BTreeSet::new();
    };
    let mut turns = BTreeSet::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "part") {
            continue;
        }
        let record = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|val| InterruptedRecord::from_json(&val));
        if let Some(rec) = record
            && rec.room == room
        {
            turns.insert(rec.turn);
        }
    }
    turns
}

fn persist_interrupted(folder: &Path, record: &InterruptedRecord) -> Result<(), String> {
    let dir = folder.join(INTERRUPTED_TURNS);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{INTERRUPTED_TURNS}: {e}"))?;
    let file = interrupted_file(folder, &record.room, &record.turn);
    let staged = file.with_extension(format!("{}.part", std::process::id()));
    std::fs::write(&staged, record.to_json().to_string())
        .map_err(|e| format!("{INTERRUPTED_TURNS}: {e}"))?;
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
        return open_ask.is_none_or(|oa| AskDigest::of(&oa) == record.asks);
    }
    if open_session
        .as_deref()
        .is_some_and(|s| record.took.iter().any(|d| d == s))
    {
        return open_ask.is_none();
    }
    false
}

fn is_already_settled_read_error(error: &str) -> bool {
    refusal_code(error).is_some_and(|c| c == "talk.not_in_room" || c == "talk.turn_not_found")
}

fn is_already_complete_post_error(error: &str) -> bool {
    refusal_code(error) == Some("talk.link_refused") && error.contains("complete")
}

fn reconcile_record(hook: &Hook, record: &InterruptedRecord) -> ReconcileOutcome {
    let place = record.place.as_deref().or(hook.place.as_deref());
    if place.is_none() {
        return ReconcileOutcome::Deferred("no place given to reconcile interrupted turn".into());
    }
    let body = format!("{UNREAD}{}", record.why);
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
            || unkept(turn).is_some()
            || (!person.is_null() && turn["row"]["author"] != person)
            || !opened_by_record(turn, record)
        {
            return ReconcileOutcome::AlreadySettled;
        }
        match hook.post_at(
            place,
            &record.room,
            &turn_val,
            &turn_val,
            std::slice::from_ref(&body),
            "Incomplete",
        ) {
            Ok(_) => {
                return ReconcileOutcome::Reconciled(ReconciledNotice {
                    room: record.room.clone(),
                    turn: record.turn.clone(),
                    at: text_of(&turn["row"]["at"]),
                    why: record.why.clone(),
                });
            }
            Err(e) if is_already_complete_post_error(&e) => {
                return ReconcileOutcome::AlreadySettled;
            }
            Err(e) if refusal_code(&e) == Some("gate.stale") && attempt < POST_AGAIN => {
                pause_before(attempt);
            }
            Err(e) => return ReconcileOutcome::Deferred(e),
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
        let record = std::fs::read_to_string(&claimed)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|val| InterruptedRecord::from_json(&val));
        let Some(record) = record else {
            let _ = std::fs::remove_file(&claimed);
            continue;
        };
        match reconcile_record(hook, &record) {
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

fn reconcile_prior_opening(
    hook: &Hook,
    folder: &Path,
    session: &str,
    new_asked: &str,
) -> Option<ReconciledNotice> {
    if session.starts_with(DOOR_SESSION) || session.starts_with(HOOK_SESSION) {
        return None;
    }
    let old_mark = OpenMark::read(folder, session)?;
    let old_asks = old_mark.interrupted_by(new_asked)?.clone();
    let old_turn = old_mark.turn.filter(|t| !t.is_empty())?;
    let old_room = old_mark
        .room
        .or_else(|| hook.room.clone())
        .filter(|r| !r.is_empty())?;
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let record = InterruptedRecord {
        session: session.to_string(),
        place: old_mark.place.or_else(|| hook.place.clone()),
        room: old_room,
        turn: old_turn,
        asks: old_asks,
        took: old_mark.took,
        why: format!(
            "session {session} started a new ask before this turn ended (interrupted before hook end)"
        ),
        at,
    };
    match reconcile_record(hook, &record) {
        ReconcileOutcome::Reconciled(notice) => {
            mark_closed(folder, session);
            Some(notice)
        }
        ReconcileOutcome::AlreadySettled => {
            mark_closed(folder, session);
            None
        }
        ReconcileOutcome::Deferred(e) => {
            match persist_interrupted(folder, &record) {
                Ok(()) => mark_closed(folder, session),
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

    fn handed_end(session: Option<&str>, asked: Option<&str>, said: Option<&str>) -> Handed {
        let mut end = Handed {
            asked: asked.map(str::to_string),
            session: session.map(str::to_string),
            ..Handed::default()
        };
        if let Some(s) = said {
            end.work.text(s);
        }
        end
    }

    #[test]
    fn bound_ask_distinguishes_long_shared_prefix_and_promptless() {
        let prefix = "shared context sentence ".repeat(120);
        let ask_x = format!("{prefix}final instruction: audit ledger A.");
        let ask_y = format!("{prefix}final instruction: audit ledger B.");
        let bound_x = BoundAsk::of(&ask_x);
        assert!(matches!(bound_x, BoundAsk::Named(_)));
        assert!(!bound_x.contradicts_ask(&ask_x));
        assert!(bound_x.contradicts_ask(&ask_y));
        assert!(!same_session_and_ask("s", "s", Some(&ask_y), Some(&ask_x)));
        assert!(same_session_and_ask("s", "s", Some(&ask_x), Some(&ask_x)));

        let promptless = BoundAsk::of("   \n\t ");
        assert_eq!(promptless, BoundAsk::Promptless);
        assert!(!promptless.contradicts_ask(&ask_x));
        assert!(!promptless.contradicts_ask(&ask_y));
    }

    #[test]
    fn open_mark_binds_turn_and_digest_without_prompt_text_and_gates_consumption() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let secret_ask = "confidential prompt text alpha unique-sentinel-999";
        bind_open_mark(folder, "s1", None, "r1", "t-open-1", secret_ask);
        let raw = std::fs::read_to_string(open_file(folder, "s1")).unwrap();
        assert!(!raw.contains("confidential") && !raw.contains("unique-sentinel-999"));
        let parsed = OpenMark::parse(&raw).unwrap();
        assert_eq!(parsed.room.as_deref(), Some("r1"));
        assert_eq!(parsed.turn.as_deref(), Some("t-open-1"));
        assert_eq!(parsed.asks, Some(BoundAsk::of(secret_ask)));
        assert!(parsed.interrupted_by("different ask").is_some());
        assert!(parsed.interrupted_by(secret_ask).is_none());

        let wrong_end = handed_end(Some("s1"), Some("different ask"), Some("done"));
        assert!(!should_close_mark(folder, "s1", &wrong_end, Some("r1")));
        let right_end = handed_end(Some("s1"), Some(secret_ask), Some("done"));
        assert!(should_close_mark(folder, "s1", &right_end, Some("r1")));
        assert!(!should_close_mark(folder, "s1", &right_end, Some("r2")));
        let no_ask_end = handed_end(Some("s1"), None, Some("done"));
        assert!(should_close_mark(folder, "s1", &no_ask_end, Some("r1")));
        let killed_end = handed_end(
            Some("s1"),
            Some("the start of session s1 by its hook"),
            Some(&format!("{ENDED_WITHOUT_END_MARK}harness gone")),
        );
        assert!(should_close_mark(folder, "s1", &killed_end, Some("r1")));

        // Old-format mark (no asks line) is always consumed.
        mark_open(folder, "legacy");
        assert!(should_close_mark(folder, "legacy", &wrong_end, Some("r1")));
        // Promptless mark is always consumed.
        bind_open_mark(folder, "ss", None, "r1", "t-ss", "");
        assert!(should_close_mark(folder, "ss", &wrong_end, Some("r1")));
        assert!(
            OpenMark::read(folder, "ss")
                .unwrap()
                .interrupted_by("new ask")
                .is_none()
        );
    }

    #[test]
    fn door_adoption_binds_door_turn_room_and_hook_ask_digest() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let non_promptless = format!("{DOOR_SESSION}76-old");
        let door = format!("{DOOR_SESSION}77-abc");
        bind_open_mark(
            folder,
            &non_promptless,
            None,
            "r1",
            "t-door-0",
            "already bound",
        );
        bind_open_mark(folder, &door, None, "r1", "t-door-1", "");
        assert_eq!(
            find_adoptable_door(folder, Some("s1"), Some("r1")).as_deref(),
            Some(door.as_str())
        );
        adopt_door_mark(folder, "s1", &door, None, Some("r1"), "adopted hook task");
        assert!(!open_file(folder, &door).exists());
        let mark = OpenMark::read(folder, "s1").unwrap();
        assert_eq!(mark.room.as_deref(), Some("r1"));
        assert_eq!(mark.turn.as_deref(), Some("t-door-1"));
        assert_eq!(mark.took, vec![door]);
        assert_eq!(mark.asks, Some(BoundAsk::of("adopted hook task")));
    }

    /// Row hook-resume-one-door-chooser: the one chooser takes, of the door's marks in the room
    /// whose server lives, the newest promptless one; never one bound to a named ask, never one of
    /// another room (whatever the kinship: these marks' servers share this test's harness), never
    /// one whose server is gone (a pid no process has, or this process's pid with another start
    /// time); adopting it takes that mark alone and leaves every other mark as it was.
    #[test]
    fn the_one_door_chooser_takes_the_rooms_newest_live_promptless_door_alone() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let door = |n: &str| format!("{DOOR_SESSION}{n}");
        let (older, newer, named) = (door("80-older"), door("81-newer"), door("82-named"));
        let elsewhere = door("83-elsewhere");
        for (mark, room, turn, ask) in [
            (&older, "r1", "t-80", ""),
            (&newer, "r1", "t-81", ""),
            (&named, "r1", "t-82", "a named ask"),
            (&elsewhere, "r2", "t-83", ""),
        ] {
            bind_open_mark(folder, mark, None, room, turn, ask);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        // the newest marks of r1, of the old format (no machine line: their server is looked at
        // on any machine), whose servers are gone
        let (dead, reused) = (door("84-dead"), door("85-reused"));
        let me = std::process::id();
        for (mark, server) in [
            (&dead, "999999999/1".to_string()),
            (&reused, format!("{me}/1")),
        ] {
            let text = format!("{mark}\n{}\n1/1\n{server}\n{ROOM_LINE}r1\n", u128::MAX);
            std::fs::write(open_file(folder, mark), text).unwrap();
        }
        let choose =
            |session: &str, room: Option<&str>| find_adoptable_door(folder, Some(session), room);
        assert_eq!(choose("s1", Some("r1")).as_deref(), Some(newer.as_str()));
        assert_eq!(
            choose("s1", Some("r2")).as_deref(),
            Some(elsewhere.as_str())
        );
        assert_eq!(
            choose("s1", Some("r3")),
            None,
            "no door's turn stands open in r3"
        );
        assert_eq!(
            choose("s1", None),
            None,
            "a start told no room takes no room's turn"
        );
        assert_eq!(
            choose(&older, Some("r1")),
            None,
            "a door's own session adopts none"
        );
        let others = [&older, &named, &elsewhere, &dead, &reused];
        let read = |mark: &str| std::fs::read_to_string(open_file(folder, mark)).unwrap();
        let before: Vec<String> = others.iter().map(|m| read(m)).collect();
        adopt_door_mark(folder, "s1", &newer, None, Some("r1"), "adopted hook task");
        assert!(
            !open_file(folder, &newer).exists(),
            "the adopted mark is taken"
        );
        assert_eq!(
            OpenMark::read(folder, "s1").unwrap().took,
            vec![newer.clone()]
        );
        let after: Vec<String> = others.iter().map(|m| read(m)).collect();
        assert_eq!(after, before, "every other mark stays as it was");
        assert_eq!(choose("s2", Some("r1")).as_deref(), Some(older.as_str()));
    }

    #[test]
    fn end_matcher_binds_mark_turn_and_rejects_stale_and_interrupted_openings() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let me = json!("p1");
        let t_y = json!({
            "turn": "t-y",
            "end": "Incomplete",
            "row": {"author": "p1", "at": 20},
            "messages": [{"text": format!("{OPENED}: 0 lines\nsession: s\n{ASKED}ask Y")}]
        });
        let t_ss = json!({
            "turn": "t-ss",
            "end": "Incomplete",
            "row": {"author": "p1", "at": 10},
            "messages": [{"text": format!("{OPENED}: 0 lines\nsession: s\n{ASKED}")}]
        });

        // Bound mark on t-y rejects contradicting ask Z and never falls through to t-ss.
        bind_open_mark(folder, "s", None, "r1", "t-y", "ask Y");
        let turns = vec![t_y.clone(), t_ss.clone()];
        let end_z = handed_end(Some("s"), Some("ask Z"), Some("ans Z"));
        let matcher_z = EndMatcher::new(Some(folder), Some("s"), &end_z, Some("ask Z"), &[], "r1");
        assert!(matcher_z.pick_open(&turns, &me).is_none());

        let end_y = handed_end(Some("s"), Some("ask Y"), Some("ans Y"));
        let matcher_y = EndMatcher::new(Some(folder), Some("s"), &end_y, Some("ask Y"), &[], "r1");
        assert_eq!(
            matcher_y
                .pick_open(&turns, &me)
                .map(|t| t["turn"].as_str().unwrap()),
            Some("t-y")
        );

        // Even after t-y completes and mark is removed, dropped-start end Z must NOT hijack
        // the older stale promptless t-ss.
        mark_closed(folder, "s");
        let t_y_done = json!({
            "turn": "t-y",
            "end": "Complete",
            "row": {"author": "p1", "at": 20},
            "messages": [{"text": format!("{OPENED}: 0 lines\nsession: s\n{ASKED}ask Y")}]
        });
        let turns_after_done = vec![t_y_done, t_ss.clone()];
        let matcher_stale =
            EndMatcher::new(Some(folder), Some("s"), &end_z, Some("ask Z"), &[], "r1");
        assert!(matcher_stale.pick_open(&turns_after_done, &me).is_none());
        assert!(
            !turns_after_done
                .iter()
                .any(|t| matcher_stale.stops_scan(t, &me))
        );

        // Bound turn explicitly selects the bound opening even when an older competing turn
        // with the same ask exists, and refuses to fall through if the bound turn is settled.
        let t_old = json!({
            "turn": "t-old",
            "end": "Incomplete",
            "row": {"author": "p1", "at": 15},
            "messages": [{"text": format!("{OPENED}: 0 lines\nsession: s\n{ASKED}ask Y")}]
        });
        let t_bound = json!({
            "turn": "t-bound",
            "end": "Incomplete",
            "row": {"author": "p1", "at": 12},
            "messages": [{"text": format!("{OPENED}: 0 lines\nsession: s\n{ASKED}ask Y")}]
        });
        bind_open_mark(folder, "s", None, "r1", "t-bound", "ask Y");
        let competing = vec![t_old.clone(), t_bound];
        let matcher_bound =
            EndMatcher::new(Some(folder), Some("s"), &end_y, Some("ask Y"), &[], "r1");
        assert_eq!(
            matcher_bound
                .pick_open(&competing, &me)
                .map(|t| t["turn"].as_str().unwrap()),
            Some("t-bound")
        );

        // Pending interrupted turn in sessions-interrupted must never be completed by a late end.
        mark_closed(folder, "s");
        let record = InterruptedRecord {
            session: "s".into(),
            place: None,
            room: "r1".into(),
            turn: "t-old".into(),
            asks: AskDigest::of("ask Y"),
            took: vec![],
            why: "interrupted".into(),
            at: 99,
        };
        persist_interrupted(folder, &record).unwrap();
        let matcher_int =
            EndMatcher::new(Some(folder), Some("s"), &end_y, Some("ask Y"), &[], "r1");
        assert!(matcher_int.pick_open(&[t_old], &me).is_none());
    }

    #[test]
    fn failure_event_json_takes_unread_path_without_stop() {
        let stop_failure = Handed::of(
            &json!({
                "hook_event_name": "StopFailure",
                "session_id": "s1",
                "error": "rate_limit",
                "error_details": "429 too many requests",
                "last_assistant_message": "stale partial"
            })
            .to_string(),
        );
        assert_eq!(stop_failure.session.as_deref(), Some("s1"));
        assert!(stop_failure.work.spoken().is_empty());
        assert!(
            stop_failure
                .unread
                .as_deref()
                .is_some_and(|w| w.contains("StopFailure") && w.contains("rate_limit"))
        );
        assert!(stop_failure.whole().starts_with(UNREAD));

        let session_end = Handed::of(
            &json!({
                "hook_event_name": "SessionEnd",
                "session_id": "s1",
                "reason": "interrupted"
            })
            .to_string(),
        );
        assert!(session_end.work.spoken().is_empty());
        assert!(
            session_end
                .unread
                .as_deref()
                .is_some_and(|w| w.contains("SessionEnd") && w.contains("interrupted"))
        );
    }

    #[test]
    fn interrupted_record_round_trips_without_prompt_text() {
        let dir = tempfile::tempdir().unwrap();
        let record = InterruptedRecord {
            session: "s1".into(),
            place: Some(r#"{"world":"01aa"}"#.into()),
            room: "r1".into(),
            turn: "t1".into(),
            asks: AskDigest::of("secret prompt text"),
            took: vec![],
            why: "session s1 started a new ask before this turn ended".into(),
            at: 12345,
        };
        persist_interrupted(dir.path(), &record).unwrap();
        let raw = std::fs::read_to_string(interrupted_file(dir.path(), "r1", "t1")).unwrap();
        assert!(!raw.contains("secret prompt text"));
        let parsed = InterruptedRecord::from_json(&serde_json::from_str(&raw).unwrap()).unwrap();
        assert_eq!(parsed, record);
    }
}
