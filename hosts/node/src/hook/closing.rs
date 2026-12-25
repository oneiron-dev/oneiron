//! A TURN THAT GAVE NO ANSWER IS KEPT WITH WHAT IT DID (row a-turn-with-no-words-cut-or-whose-harness-died-is-kept).
//! Three things that look alike from outside, each with a fixed line of its own:
//! - [`NO_WORDS`]: the turn ended and said nothing, as its adapter says (`no_words`). It is Complete, as any end is.
//! - [`CUT`]: its session asked again before it ended. The start that finds it open closes it.
//! - [`DIED`]: its harness ended without an answer, for the reason its adapter gives (`died`).
//!
//! The last two are not Complete, and no loss: the message that closes the turn keeps what the session wrote in it and
//! what was said until then, and the next start shows that ([`Closing`]). [`UNREAD`] stays beside them and means what it
//! meant: nobody could read how the turn ended.
use super::resumed::{AskDigest, OpenMark};
use super::turn_walk::{self, TranscriptScan};
use super::{
    ASKED, DONE, Handed, READ_TURN, SEAT_END, TRANSCRIPT, UNREAD, WROTE, exchange, flat_chars,
    one_line, shown_whole, turn_args, unkept, view,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The line of a turn that ended and said nothing, beside what it wrote.
pub const NO_WORDS: &str = "this turn ended with no words";
/// The first line of the message that closes a turn its own session's next ask cut.
pub const CUT: &str = "this turn was cut by the next ask of its session";
/// The line of a cut turn that names the cutting ask by its digest alone, never its words.
const CUT_BY: &str = "cut by ask: ";
/// The first words of the message that closes a turn whose harness ended without an answer: the reason follows.
pub const DIED: &str = "the harness of this turn ended without an answer: ";
/// The word an end says when it keeps a turn whose harness ended without an answer.
pub const HARNESS_DIED: &str = "hook.harness_died";
/// What the part of a start is called that shows the turns closed so.
pub(super) const UNFINISHED: &str = "your turns that did not finish";

/// How many of a turn's notes a start names, and how many characters it shows of what was said in it.
const WROTE_SHOWN: usize = 8;
const SAID_SHOWN: usize = 400;

/// Whether `text` begins as a message that closes a turn which gave no answer: no end goes on with such a turn. A start
/// reads a room by the first 60 characters of each message, and the fixed words stand within them.
pub fn closes(text: &str) -> bool {
    [UNREAD, CUT, DIED]
        .iter()
        .any(|words| text.starts_with(words))
}

/// Whether `turn` was closed so.
pub(super) fn closed(turn: &Value) -> bool {
    texts(turn).any(closes)
}

fn texts(turn: &Value) -> impl Iterator<Item = &str> {
    let messages = turn["messages"].as_array().into_iter().flatten();
    messages.filter_map(|message| message["text"].as_str())
}

/// How a turn was broken off: its end is known, and it is no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Broken {
    /// By the next ask of its session, identified by digest alone (never its words).
    Cut(Option<AskDigest>),
    /// By the end of its harness, for this reason.
    Died(String),
}

impl Broken {
    /// What the event of an adapter's end says of a harness that ended without an answer (`died`): why, or the code it
    /// ended with.
    pub(super) fn told(event: &Map<String, Value>) -> Option<Self> {
        let why = match event.get("died")? {
            Value::Null | Value::Bool(false) => return None,
            Value::Bool(true) => String::new(),
            Value::Number(code) => format!("exit code {code}"),
            Value::String(why) => one_line(why, 600),
            other => one_line(&other.to_string(), 600),
        };
        Some(Self::Died(match why.is_empty() {
            true => "no reason was given".into(),
            false => why,
        }))
    }

    /// The message that closes the turn: the fixed line first, then what was asked, where the turn does not hold it yet,
    /// and what was said.
    pub(super) fn message(&self, asked: Option<&str>, said: &str) -> String {
        let mut text = match self {
            Self::Cut(Some(by)) if !by.is_promptless() => {
                format!("{CUT}\n{CUT_BY}{}", by.as_str())
            }
            Self::Cut(_) => CUT.to_owned(),
            Self::Died(why) => format!("{DIED}{why}"),
        };
        for (first, words) in [(ASKED, asked.unwrap_or_default()), (DONE, said)] {
            if !words.trim().is_empty() {
                text.push_str(&format!("\n{first}{words}"));
            }
        }
        text
    }
}

/// The JSON keys a far kit's start uses beside `session_log: []` to say where its session's own
/// log stood before this ask (name under which its end carries the file, and byte length then).
/// Older programs never read these keys and ignore them cleanly.
pub(super) const FAR_LOG_NAME: &str = "session_log_name";
pub(super) const FAR_LOG_BYTES: &str = "session_log_bytes";
/// The JSON keys a far kit uses to carry a byte stretch `[offset, offset + bytes.len())` of its
/// session's own log on a long end or on a start while an earlier start has no end yet.
/// Older programs read `session_exchange` as base64 on end and ignore `session_exchange_offset`
/// (and ignore both on start).
pub(super) const FAR_EXCHANGE: &str = "session_exchange";
pub(super) const FAR_EXCHANGE_OFFSET: &str = "session_exchange_offset";

/// Byte range `[from, until)` inside a transcript, independent of whether the log lives on this
/// machine or on a far seat's machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LogRange {
    pub(super) from: u64,
    pub(super) until: u64,
}

impl LogRange {
    pub(super) fn new(from: u64, until: u64) -> Self {
        Self {
            from,
            until: until.max(from),
        }
    }
}

/// Where a transcript lives: a local path on this machine, or the carried name on a far seat's
/// machine. Making local vs far a distinct type guarantees a far log's name can never be passed
/// to `File::open` or `fs::metadata` on this machine, and can never match a local path.
#[derive(Debug, Clone, PartialEq, Eq)]
enum LogWhere {
    Local(String),
    Far(String),
}

/// A byte stretch `[offset, offset + bytes.len())` of a far transcript carried in memory on a
/// framed start or long-end event. Invariant: `name` is valid for [`Transcript::far`] and
/// `offset + bytes.len() == total`. Never touches this machine's filesystem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CarriedStretch {
    pub(super) name: String,
    pub(super) offset: u64,
    pub(super) bytes: Vec<u8>,
}

impl CarriedStretch {
    pub(super) fn from_event(o: &Map<String, Value>, bytes: Vec<u8>) -> Option<Self> {
        let name = o.get(FAR_LOG_NAME)?.as_str()?;
        let total = o.get(FAR_LOG_BYTES)?.as_u64()?;
        let offset = o.get(FAR_EXCHANGE_OFFSET)?.as_u64()?;
        Transcript::far(name, total)?;
        if offset.checked_add(bytes.len() as u64) != Some(total) {
            return None;
        }
        Some(Self {
            name: name.to_owned(),
            offset,
            bytes,
        })
    }

    pub(super) fn from_event_field(o: &Map<String, Value>) -> Option<Self> {
        use base64::Engine;
        let encoded = o.get(FAR_EXCHANGE)?.as_str()?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .ok()?;
        Self::from_event(o, bytes)
    }

    pub(super) fn total(&self) -> u64 {
        self.offset + self.bytes.len() as u64
    }

    pub(super) fn transcript(&self) -> Option<Transcript> {
        Transcript::far(&self.name, self.total())
    }

    pub(super) fn transcript_with_bytes(&self) -> Option<Transcript> {
        let mut t = Transcript::far(&self.name, self.total())?;
        t.carried = Some(self.clone());
        Some(t)
    }

    pub(super) fn slice(&self, range: LogRange) -> Option<&[u8]> {
        if range.from < self.offset || range.until > self.total() {
            return None;
        }
        let start = usize::try_from(range.from - self.offset).ok()?;
        let end = usize::try_from(range.until - self.offset).ok()?;
        self.bytes.get(start..end)
    }
}

/// The transcript an event names, and how long it was when the event came: no bytes, before its session wrote any.
#[derive(Debug, Clone)]
pub(super) struct Transcript {
    where_: LogWhere,
    bytes: u64,
    carried: Option<CarriedStretch>,
}

impl PartialEq for Transcript {
    fn eq(&self, other: &Self) -> bool {
        self.where_ == other.where_ && self.bytes == other.bytes
    }
}

impl Eq for Transcript {}

impl Transcript {
    pub(super) fn now(path: &str) -> Option<Self> {
        let path = std::path::absolute(path).ok()?;
        let bytes = fs::metadata(&path).map_or(0, |file| file.len());
        let path = path.into_os_string().into_string().ok()?;
        // It stands in one line of an open mark.
        (!path.contains(char::is_control)).then_some(Self {
            where_: LogWhere::Local(path),
            bytes,
            carried: None,
        })
    }

    /// A far transcript named only as its kit carries it, with its byte length. Never touches this
    /// machine's filesystem.
    pub(super) fn far(name: &str, bytes: u64) -> Option<Self> {
        (!name.trim().is_empty() && name.trim() == name && !name.contains(char::is_control)).then(
            || Self {
                where_: LogWhere::Far(name.to_owned()),
                bytes,
                carried: None,
            },
        )
    }

    /// The one a start's event names, when the start was given an event: a local `transcript_path`,
    /// or a far start's `session_log_name` + `session_log_bytes` (with any valid carried stretch).
    pub(super) fn of(input: &str) -> Option<Self> {
        let event: Value = serde_json::from_str(input.trim()).ok()?;
        if let Some(path) = event["transcript_path"].as_str() {
            return Self::now(path);
        }
        let name = event.get(FAR_LOG_NAME)?.as_str()?;
        let bytes = event.get(FAR_LOG_BYTES)?.as_u64()?;
        let mut transcript = Self::far(name, bytes)?;
        if let Some(stretch) = event
            .as_object()
            .and_then(CarriedStretch::from_event_field)
            .filter(|s| s.name == name && s.total() == bytes)
        {
            transcript.carried = Some(stretch);
        }
        Some(transcript)
    }

    /// Slices `[range.from, range.until)` from an in-memory carried stretch (never touches disk).
    pub(super) fn carried_slice(&self, range: LogRange) -> Option<&[u8]> {
        self.carried.as_ref()?.slice(range)
    }

    /// What an open mark's line says of it. Far lines carry `far ` before the byte length so an
    /// older program's `Transcript::marked` rejects them rather than reading the name as a local path.
    pub(super) fn line(&self) -> String {
        match &self.where_ {
            LogWhere::Local(path) => format!("{} {path}", self.bytes),
            LogWhere::Far(name) => format!("far {} {name}", self.bytes),
        }
    }

    /// Whether `self` and `other` name the same transcript (both local with equal paths, or both
    /// far with equal carried names).
    pub(super) fn same_log(&self, other: &Self) -> bool {
        self.where_ == other.where_
    }

    /// The filesystem path on this machine, or `None` for a far transcript.
    fn local_path(&self) -> Option<&str> {
        match &self.where_ {
            LogWhere::Local(path) => Some(path),
            LogWhere::Far(_) => None,
        }
    }

    /// Re-stats a local transcript on this machine; returns `None` for a far transcript without
    /// touching the filesystem.
    pub(super) fn refresh_local(&self) -> Option<Self> {
        Self::now(self.local_path()?)
    }

    /// The byte length of this transcript when recorded.
    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Updates the recorded byte length to match the exact bytes read from disk.
    pub(super) fn set_bytes(&mut self, bytes: u64) {
        self.bytes = bytes;
    }

    /// Builds a readable on-disk [`Stretch`] ONLY when this transcript lives on this machine.
    pub(super) fn local_stretch(&self, range: LogRange) -> Option<Stretch> {
        Some(Stretch::new(self.local_path()?, range.from, range.until))
    }

    /// Scans the transcript bytes up to `self.bytes` into a [`TranscriptScan`]. For a far
    /// transcript, scans only its in-memory carried stretch (never touching the filesystem).
    pub(super) fn scan(&self) -> Option<TranscriptScan> {
        match &self.where_ {
            LogWhere::Local(path) => {
                let whole = Stretch::new(path, 0, self.bytes).read()?;
                exchange::scan_transcript_bytes(&whole)
            }
            LogWhere::Far(_) => {
                let stretch = self.carried.as_ref()?;
                exchange::scan_transcript_bytes(&stretch.bytes)
                    .map(|scan| scan.from_offset(stretch.offset))
            }
        }
    }

    /// The one such a line is of.
    pub(super) fn marked(line: &str) -> Option<Self> {
        if let Some(rest) = line.strip_prefix("far ") {
            let (bytes, name) = rest.split_once(' ')?;
            let bytes = bytes.parse().ok()?;
            return Self::far(name, bytes);
        }
        let (bytes, path) = line.split_once(' ')?;
        let bytes = bytes.parse().ok()?;
        (!path.is_empty() && !path.contains(char::is_control)).then(|| Self {
            where_: LogWhere::Local(path.to_owned()),
            bytes,
            carried: None,
        })
    }

    /// Like [`Self::stretch`], also yielding [`CutMoment`]: delegates directly to the one walker
    /// (`turn_walk::walk_turn_inputs`). For a far transcript, slices only its in-memory carried
    /// stretch (never touching disk).
    pub(super) fn stretch_and_cut_at(
        &self,
        open: &OpenMark,
        next: Option<&AskDigest>,
    ) -> Option<CutStretch> {
        let scan = self.scan()?;
        let (range, cut_at) =
            turn_walk::walk_turn_inputs(open, self, &scan, next, None).into_cut_range()?;
        match &self.where_ {
            LogWhere::Local(_) => Some(CutStretch {
                stretch: Some(self.local_stretch(range)?),
                bytes: None,
                cut_at,
            }),
            LogWhere::Far(_) => Some(CutStretch {
                stretch: None,
                bytes: Some(self.carried.as_ref()?.slice(range)?.to_vec()),
                cut_at,
            }),
        }
    }
}

/// When a transcript says an open turn was cut: either no later ask row stood in the log yet, or
/// a boundary ask row stood in it and no note written after this millisecond (`0` when neither the
/// boundary row nor any earlier row of the open turn carried a timestamp) may be booked to the
/// turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CutMoment {
    NotInLog,
    At(u64),
}

/// The bounded transcript stretch of an open turn together with its [`CutMoment`].
pub(super) struct CutStretch {
    pub(super) stretch: Option<Stretch>,
    pub(super) bytes: Option<Vec<u8>>,
    pub(super) cut_at: CutMoment,
}

/// The bytes of a transcript between which one turn stands. It holds no word, so it may wait in the key folder for a
/// vault that is away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Stretch {
    path: String,
    from: u64,
    until: u64,
}

impl Stretch {
    fn new(path: &str, from: u64, until: u64) -> Self {
        Self {
            path: path.to_owned(),
            from,
            until: until.max(from),
        }
    }

    /// What an open mark's cut-log line says of it.
    pub(super) fn line(&self) -> String {
        format!("{} {} {}", self.from, self.until, self.path)
    }

    /// The stretch such a line names.
    pub(super) fn marked(line: &str) -> Option<Self> {
        let (from, rest) = line.split_once(' ')?;
        let (until, path) = rest.split_once(' ')?;
        let (from, until) = (from.parse().ok()?, until.parse().ok()?);
        (from <= until && !path.is_empty() && !path.contains(char::is_control)).then(|| Self {
            path: path.to_owned(),
            from,
            until,
        })
    }

    fn read(&self) -> Option<Vec<u8>> {
        let mut log = Vec::new();
        if self.from < self.until {
            let mut file = File::open(&self.path).ok()?;
            file.seek(SeekFrom::Start(self.from)).ok()?;
            let mut part = file.take(self.until - self.from);
            part.read_to_end(&mut log).ok()?;
        }
        Some(log)
    }
}

impl Handed {
    /// What closes a turn that the next ask of its session cut: `said` is already bounded by the
    /// one walker (`turn_walk::walk_turn_inputs`), and `by` is the cutting ask's digest alone.
    pub(super) fn cut(said: Option<&Stretch>, by: Option<AskDigest>) -> Self {
        let mut cut = Self {
            broken: Some(Broken::Cut(by)),
            ..Self::default()
        };
        if let Some(said) = said {
            cut.takes(said);
        }
        cut
    }

    /// Like [`Self::cut`], reading a far cut turn's already-bounded bytes from memory without
    /// touching this machine's filesystem.
    pub(super) fn cut_bytes(said: &[u8], by: Option<AskDigest>) -> Self {
        let mut cut = Self {
            broken: Some(Broken::Cut(by)),
            ..Self::default()
        };
        cut.lines_of_stretch(&String::from_utf8_lossy(said));
        cut
    }

    /// Of a harness that died, whose end names its transcript and gives no word: what was said
    /// stands in the part of it that is the open turn of `session`, as the one walker gives it.
    pub(super) fn said_until_it_died(&mut self, folder: Option<&Path>, session: Option<&str>) {
        if self.broken.is_none() {
            return;
        }
        let open = folder
            .zip(session)
            .and_then(|(folder, session)| OpenMark::read(folder, session))
            .filter(|open| open.matches_end(self, None));
        let said = self
            .transcript
            .as_ref()
            .filter(|_| self.work.spoken().is_empty())
            .zip(open.as_ref())
            .and_then(|(log, open)| {
                let scan = self.transcript_scan.as_ref()?;
                let (range, _) =
                    turn_walk::walk_turn_inputs(open, log, scan, None, self.asked.as_deref())
                        .into_cut_range()?;
                Some((log.local_stretch(range), range))
            });
        if let Some((local, range)) = said {
            if let Some(stretch) = local {
                self.takes(&stretch);
            } else if let Some(bytes) = self
                .transcript
                .as_ref()
                .and_then(|t| t.carried_slice(range))
                .map(<[u8]>::to_vec)
            {
                self.lines_of_stretch(&String::from_utf8_lossy(&bytes));
            } else if let Some(bytes) = self.log.carried_slice(range.from, range.until) {
                self.lines_of_stretch(&String::from_utf8_lossy(&bytes));
            }
        }
    }

    fn takes(&mut self, said: &Stretch) {
        if let Some(log) = said.read() {
            self.lines_of_stretch(&String::from_utf8_lossy(&log));
        }
    }
}

/// What the message that closed a turn holds of it, for a start to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Closing {
    /// How the turn ended, as a start says it.
    how: String,
    /// What its session wrote in it: the kind and the id of each.
    wrote: Vec<(String, String)>,
    /// The session the vault keeps its log as.
    log: Option<String>,
    said: String,
    /// The message was read to its end: what does not stand in it is kept nowhere.
    whole: bool,
}

/// Takes the last line of `text` away when it begins with `first`: what stands in it after that.
fn last_line<'t>(text: &mut &'t str, first: &str) -> Option<&'t str> {
    let all: &'t str = text;
    let (before, line) = all.rsplit_once('\n').unwrap_or(("", all));
    let rest = line.strip_prefix(first)?;
    *text = before;
    Some(rest)
}

impl Closing {
    /// Of a turn that was closed with no answer; none of any other. A turn read as headers alone tells how it ended.
    pub(super) fn of(turn: &Value) -> Option<Self> {
        let text: String = texts(turn).skip_while(|text| !closes(text)).collect();
        let (first, mut rest) = text.split_once('\n').unwrap_or((&text, ""));
        let unread = unkept(turn);
        let how = match (&unread, first.strip_prefix(DIED)) {
            (Some(why), _) => format!("its end is not kept ({})", one_line(why, 400)),
            (None, Some(why)) => format!(
                "its harness ended without an answer ({})",
                one_line(why, 400)
            ),
            (None, None) if first.starts_with(CUT) => {
                "it was cut by the next ask of its session".into()
            }
            (None, None) => return None,
        };
        // What an end writes last stands last.
        last_line(&mut rest, SEAT_END);
        let log = last_line(&mut rest, TRANSCRIPT).map(str::to_owned);
        let wrote = last_line(&mut rest, WROTE).unwrap_or_default();
        let wrote = wrote.split(", ").filter_map(|note| note.split_once(' '));
        let after = |text: &str| Some(text.split_once(&format!("\n{DONE}"))?.1.to_owned());
        let said = rest.strip_prefix(DONE).map(str::to_owned);
        let said = said.or_else(|| after(rest)).filter(|_| unread.is_none());
        Some(Self {
            how,
            wrote: wrote.map(|(kind, id)| (kind.into(), id.into())).collect(),
            log,
            said: said.unwrap_or_default(),
            whole: shown_whole(turn),
        })
    }

    /// What is kept of the turn, each part as a start names it.
    fn held(&self) -> Vec<String> {
        let mut held = Vec::new();
        if !self.wrote.is_empty() {
            let shown = self.wrote.iter().take(WROTE_SHOWN);
            let notes: Vec<_> = shown
                .map(|(kind, id)| format!("{kind} {}", view::thing(id)))
                .collect();
            let more = match self.wrote.len() - notes.len() {
                0 => String::new(),
                more => format!(" and {more} more"),
            };
            held.push(format!("what you wrote ({}{more})", notes.join(", ")));
        }
        if let Some(log) = &self.log {
            held.push(format!("the log of its session ({})", view::thing(log)));
        }
        if !self.said.trim().is_empty() {
            let said = one_line(&self.said, SAID_SHOWN);
            held.push(format!("what you said: {said}"));
        }
        held
    }

    /// The ONE line a start gives the person of `turn`, kept in `room` at `at`. That nothing of it is in the vault is said
    /// where nothing is, and nowhere else.
    pub(super) fn line(&self, room: &str, turn: &str, at: &str) -> String {
        let (named, held) = (view::thing(turn), self.held());
        let mut line = format!(
            "- your turn {named} in room {} (at {at}) is",
            view::room(room)
        );
        if held.is_empty() && self.whole {
            line.push_str(&format!(
                " NOT Complete: {}; what you did and said in it is not in the vault",
                self.how
            ));
            return view::line(line);
        }
        line.push_str(&format!(" kept NOT Complete: {}", self.how));
        if !held.is_empty() {
            line.push_str(&format!("; it holds {}", held.join(", and ")));
        }
        let all =
            self.whole && self.wrote.len() <= WROTE_SHOWN && flat_chars(&self.said) <= SAID_SHOWN;
        if !all {
            let read = format!("{READ_TURN} {}", turn_args(room, &json!(turn)));
            line.push_str(&format!("; read it whole: {}", view::call(read)));
        }
        view::line(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook::live_import::SessionLog;
    use crate::hook::resumed::{BoundAsk, OpenMark, is_mark_meta};
    use crate::hook::{session_of_input, standing, words_of_input};

    #[test]
    fn far_transcript_keys_and_mark_format_never_open_disk_and_older_programs_ignore_them() {
        let start = json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": "s-far",
            "prompt": "check the gauge",
            "session_log": [],
            FAR_LOG_NAME: "s-far.jsonl",
            FAR_LOG_BYTES: 128u64,
        });
        let raw = start.to_string();
        let parsed = Transcript::of(&raw).expect("far start keys parse");
        assert_eq!(parsed, Transcript::far("s-far.jsonl", 128).unwrap());
        assert_eq!(parsed.line(), "far 128 s-far.jsonl");
        assert_eq!(Transcript::marked(&parsed.line()), Some(parsed.clone()));

        // An older program reads `session_log`, `prompt`, `session_id`, `compact`/`goes_on` cleanly
        // and ignores the new keys; its `Transcript::marked` rejects `far ...` while `is_mark_meta`
        // still treats both `log far ...` and `went on log far ...` as metadata.
        let obj = start.as_object().unwrap();
        let sl = SessionLog::of(obj);
        assert!(!sl.invalid());
        assert_eq!(words_of_input(&raw), "check the gauge");
        assert_eq!(session_of_input(&raw).as_deref(), Some("s-far"));
        assert!(!standing::compact_event(&raw));
        assert!(!standing::goes_on_event(&raw));
        assert!(is_mark_meta(&format!("log {}", parsed.line())));
        assert!(is_mark_meta(&format!("went on log {}", parsed.line())));
        let line = parsed.line();
        let (first_word, _) = line.split_once(' ').unwrap();
        assert!(first_word.parse::<u64>().is_err());

        // Missing or malformed far keys yield None (unknown changes nothing).
        for bad in [
            json!({"session_id": "s", "session_log": []}),
            json!({"session_id": "s", "session_log": [], FAR_LOG_NAME: "s.jsonl"}),
            json!({"session_id": "s", "session_log": [], FAR_LOG_BYTES: 0}),
            json!({"session_id": "s", "session_log": [], FAR_LOG_NAME: "s.jsonl", FAR_LOG_BYTES: -1}),
            json!({"session_id": "s", "session_log": [], FAR_LOG_NAME: "s.jsonl", FAR_LOG_BYTES: "0"}),
            json!({"session_id": "s", "session_log": [], FAR_LOG_NAME: "", FAR_LOG_BYTES: 0}),
            json!({"session_id": "s", "session_log": [], FAR_LOG_NAME: "a\nb", FAR_LOG_BYTES: 0}),
        ] {
            assert!(Transcript::of(&bad.to_string()).is_none(), "{bad}");
        }

        // Even when a real file exists at the exact string held by a Far transcript, no disk I/O
        // helper ever opens or stats it.
        let dir = tempfile::tempdir().unwrap();
        let planted = dir.path().join("planted.jsonl");
        fs::write(
            &planted,
            json!({"type": "user", "message": {"content": "check the gauge"}}).to_string() + "\n",
        )
        .unwrap();
        let planted_str = planted.to_str().unwrap();
        let far_pointing_at_real_file = Transcript::far(planted_str, 1024).unwrap();
        let local_same_string = Transcript::now(planted_str).unwrap();
        assert!(!far_pointing_at_real_file.same_log(&local_same_string));
        assert!(far_pointing_at_real_file.refresh_local().is_none());
        assert!(far_pointing_at_real_file.scan().is_none());
        assert!(
            far_pointing_at_real_file
                .local_stretch(LogRange::new(0, 1024))
                .is_none()
        );
        let mark = OpenMark {
            session: "s-far".into(),
            place: None,
            room: Some("r1".into()),
            turn: Some("t1".into()),
            asks: Some(BoundAsk::of("check the gauge")),
            took: Vec::new(),
            log: Some(Transcript::far(planted_str, 0).unwrap()),
            cut: None,
            booked: std::collections::BTreeSet::new(),
            went_on: Vec::new(),
        };
        assert!(
            far_pointing_at_real_file
                .stretch_and_cut_at(&mark, None)
                .is_none()
        );
    }
}
