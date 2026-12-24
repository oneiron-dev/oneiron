//! A TURN THAT GAVE NO ANSWER IS KEPT WITH WHAT IT DID (row a-turn-with-no-words-cut-or-whose-harness-died-is-kept).
//! Three things that look alike from outside, each with a fixed line of its own:
//! - [`NO_WORDS`]: the turn ended and said nothing, as its adapter says (`no_words`). It is Complete, as any end is.
//! - [`CUT`]: its session asked again before it ended. The start that finds it open closes it.
//! - [`DIED`]: its harness ended without an answer, for the reason its adapter gives (`died`).
//!
//! The last two are not Complete, and no loss: the message that closes the turn keeps what the session wrote in it and
//! what was said until then, and the next start shows that ([`Closing`]). [`UNREAD`] stays beside them and means what it
//! meant: nobody could read how the turn ended.
use super::resumed::{AskDigest, BoundAsk, OpenMark, consume_went_on};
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

/// The transcript an event names, and how long it was when the event came: no bytes, before its session wrote any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Transcript {
    path: String,
    bytes: u64,
}

impl Transcript {
    pub(super) fn now(path: &str) -> Option<Self> {
        let path = std::path::absolute(path).ok()?;
        let bytes = fs::metadata(&path).map_or(0, |file| file.len());
        let path = path.into_os_string().into_string().ok()?;
        // It stands in one line of an open mark.
        (!path.contains(char::is_control)).then_some(Self { path, bytes })
    }

    /// The one a start's event names, when the start was given an event.
    pub(super) fn of(input: &str) -> Option<Self> {
        let event: Value = serde_json::from_str(input.trim()).ok()?;
        Self::now(event["transcript_path"].as_str()?)
    }

    /// What an open mark's line says of it.
    pub(super) fn line(&self) -> String {
        format!("{} {}", self.bytes, self.path)
    }

    /// The path of this transcript.
    pub(super) fn path(&self) -> &str {
        &self.path
    }

    /// The byte length of this transcript when recorded.
    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The one such a line is of.
    pub(super) fn marked(line: &str) -> Option<Self> {
        let (bytes, path) = line.split_once(' ')?;
        let bytes = bytes.parse().ok()?;
        Some(Self {
            path: path.to_owned(),
            bytes,
        })
    }

    /// The part of it that is the turn `open` marks: from where it ended when that turn was opened
    /// (past its own opening ask row, when present), else after the last row that asks that turn's
    /// words; past its own `--goes-on` continuation rows (`open.went_on`); until the first user row
    /// of any later ask (or `next`), or now when none stands in it yet. None where nothing tells
    /// its beginning: an earlier turn's words are never taken for this one's. Accepts only `next`'s
    /// digest, never raw prompt words.
    pub(super) fn stretch(&self, open: &OpenMark, next: Option<&AskDigest>) -> Option<Stretch> {
        self.stretch_and_cut_at(open, next).map(|cut| cut.stretch)
    }

    /// Like [`Self::stretch`], also yielding [`CutMoment`]: [`CutMoment::At`] when a boundary user
    /// ask row was found (strictly before that row's timestamp, else the last timestamped row of
    /// the open turn before it, else `0` to fail closed), or [`CutMoment::NotInLog`] when no
    /// boundary row stood in the transcript.
    pub(super) fn stretch_and_cut_at(
        &self,
        open: &OpenMark,
        next: Option<&AskDigest>,
    ) -> Option<CutStretch> {
        let own = match &open.asks {
            Some(BoundAsk::Named(own)) => Some(own),
            _ => None,
        };
        let was = open.log.as_ref();
        let opened = was
            .filter(|was| was.path == self.path && was.bytes <= self.bytes)
            .map(|was| was.bytes);
        // Without an opening byte offset, repeating the same ask words cannot be told apart.
        if opened.is_none() && own.is_some() && own == next {
            return None;
        }
        let rest = Stretch {
            path: self.path.clone(),
            from: opened.unwrap_or(0),
            until: self.bytes,
        };
        let log = rest.read()?;
        let limit = rest.from + log.len() as u64;
        let (mut from, mut saw_own_ask, mut saw_work, mut last_own_ts) = match opened {
            Some(at) => (at, false, false, None),
            None => {
                let (found, found_ts) = find_own_ask_end(&log, limit, own?, &open.went_on)?;
                (found, true, true, found_ts)
            }
        };
        let mut pos = from;
        let offset = (from - rest.from) as usize;
        let mut until = limit;
        let mut cut_at = CutMoment::NotInLog;
        let mut remaining_went_on = open.went_on.as_slice();
        for row in log[offset..].split_inclusive(|byte| *byte == b'\n') {
            let end = pos + row.len() as u64;
            let row_ts = exchange::row_timestamp_ms(row);
            if let Some(asked) = exchange::asks(row) {
                let digest = AskDigest::of(&asked);
                let is_own_opening = !saw_own_ask
                    && !saw_work
                    && match own {
                        Some(own) => digest == *own,
                        None => next != Some(&digest),
                    };
                if is_own_opening {
                    from = end;
                    saw_own_ask = true;
                    if row_ts.is_some() {
                        last_own_ts = row_ts;
                    }
                } else if consume_went_on(&mut remaining_went_on, &digest, next) {
                    saw_own_ask = true;
                    if row_ts.is_some() {
                        last_own_ts = row_ts;
                    }
                } else {
                    until = pos;
                    cut_at = CutMoment::At(
                        row_ts
                            .map(|ms| ms.saturating_sub(1))
                            .or(last_own_ts)
                            .unwrap_or(0),
                    );
                    break;
                }
            } else if exchange::is_work(row) {
                saw_work = true;
                if row_ts.is_some() {
                    last_own_ts = row_ts;
                }
            }
            pos = end;
        }
        Some(CutStretch {
            stretch: Stretch {
                path: rest.path,
                from,
                until,
            },
            cut_at,
        })
    }
}

/// Finds the end byte offset (and timestamp, if present) of the turn's own opening ask row when
/// `start` omitted `transcript_path`, skipping any later `--goes-on` rows with the same digest.
fn find_own_ask_end(
    log: &[u8],
    limit: u64,
    own: &AskDigest,
    went_on: &[BoundAsk],
) -> Option<(u64, Option<u64>)> {
    let mut skip = went_on
        .iter()
        .filter(|ask| matches!(ask, BoundAsk::Named(d) if d == own))
        .count();
    let mut end = limit;
    for row in log.split_inclusive(|byte| *byte == b'\n').rev() {
        let start = end - row.len() as u64;
        if exchange::asks(row).is_some_and(|asked| AskDigest::of(&asked) == *own) {
            if skip == 0 {
                return Some((end, exchange::row_timestamp_ms(row)));
            }
            skip -= 1;
        }
        end = start;
    }
    None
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
    pub(super) stretch: Stretch,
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
    /// What closes a turn that the next ask of its session cut, `said` its part of the transcript
    /// and `by` the cutting ask's digest alone (never its words).
    pub(super) fn cut(said: Option<&Stretch>, by: Option<AskDigest>) -> Self {
        Self::cut_went_on(said, by, &[])
    }

    /// [`Self::cut`] for a turn whose session went on in new processes (`went_on`): continuation
    /// ask rows whose digests are in `went_on` belong to this turn, not a later one.
    pub(super) fn cut_went_on(
        said: Option<&Stretch>,
        by: Option<AskDigest>,
        went_on: &[BoundAsk],
    ) -> Self {
        let mut cut = Self {
            broken: Some(Broken::Cut(by)),
            ..Self::default()
        };
        if let Some(said) = said {
            cut.takes(said, went_on);
        }
        cut
    }

    /// Of a harness that died, whose end names its transcript and gives no word: what was said stands in the part of it
    /// that is the open turn of `session`.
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
            .and_then(|(log, open)| log.stretch(open, None));
        if let (Some(said), Some(open)) = (said, open) {
            self.takes(&said, &open.went_on);
        }
    }

    fn takes(&mut self, said: &Stretch, went_on: &[BoundAsk]) {
        if let Some(log) = said.read() {
            self.lines_allowing(&String::from_utf8_lossy(&log), went_on);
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
