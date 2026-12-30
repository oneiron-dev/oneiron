//! THE OWNER'S WORDS COME FIRST (row m3-opening-puts-owner-words-first): what the Owner said to a person in its room
//! since the person's last turn is the first content of its start.
//!
//! A word is owed until a turn whose opening showed it has ended. The room itself is the record: an opening names each
//! word it showed and, when it left any or did not read as far as the turn it follows, the moment from which words are
//! still owed. The key folder keeps only how far the room was read and which words are owed (ids and lengths, no text),
//! so a later start reads the pages written since and never the whole room again.
use super::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The block's first line.
const HEAD: &str = "Owner's words since your last turn:";
/// The groups of a Board's units: one word, and the line that stands for the words after the last one read.
pub(super) const WORD: &str = "word";
pub(super) const REST: &str = "words";
/// How an opening says it, first among what it recalled, so a header's first 60 characters tell it says anything.
const SHOWN: &str = "word ";
/// The folder, in a key folder, of what is owed in each room.
const ROOMS_OWNER_WORDS: &str = "rooms-owner-words";
/// Why a start under a deadline read no further.
const HALF_GONE: &str = "half of the time this start had is gone";
/// The bytes of a full piece of a long text (`talk.message.split_at` as it ships): the next message goes on with it.
const PIECE: usize = 1_048_576;

/// How a start's lines are measured as it prints them: by their characters, or by their bytes for a Board.
pub(super) type Size = fn(&mut view::Opening, &[String]) -> usize;

/// How a start reads its room: by the seat's own reads.
pub(super) trait Reads {
    /// A page of `rows` turns as headers after the turn `after`, in `order`.
    fn page(&self, after: &Value, rows: usize, order: &str) -> Result<Value, String>;
    /// The turns named, whole; one the reader is not shown is left out.
    fn whole(&self, turns: &[Value]) -> Result<Vec<Value>, String>;
    /// Whether a turn read whole holds file parts (a screenshot dropped with no words).
    fn holds_files(&self, _turn: &str) -> bool {
        false
    }
}

pub(super) struct AtDoor<'a> {
    pub hook: &'a Hook,
    pub room: &'a str,
}

impl Reads for AtDoor<'_> {
    fn page(&self, after: &Value, rows: usize, order: &str) -> Result<Value, String> {
        let args = format!(
            "{{\"room\":{},\"after\":{after},\"rows\":{rows},\"order\":\"{order}\",\"limit\":0}}",
            json!(self.room)
        );
        let page = self.hook.call("talk.read.room", &args)?;
        Ok(headed(page.get("output").cloned().unwrap_or(Value::Null)))
    }
    fn whole(&self, turns: &[Value]) -> Result<Vec<Value>, String> {
        self.hook.whole_turns(self.room, turns)
    }
    fn holds_files(&self, turn: &str) -> bool {
        self.hook.attachments.borrow().holds(turn)
    }
}

/// A room's pages, newest first: the newest as the start was given it, each older one read once, whoever walks back.
pub(super) struct Pages<'a> {
    newest: &'a Value,
    older: Vec<Value>,
    /// What the last older page was read after.
    asked: Value,
    room: &'a dyn Reads,
}

impl<'a> Pages<'a> {
    pub(super) fn new(newest: &'a Value, room: &'a dyn Reads) -> Self {
        Self {
            newest,
            older: Vec::new(),
            asked: Value::Null,
            room,
        }
    }

    /// The `n`th page from the newest; none past the room's first turn.
    pub(super) fn page(&mut self, n: usize) -> Result<Option<&Value>, String> {
        while self.older.len() < n {
            let after = self.last()["next_after"].clone();
            if after.is_null() {
                return Ok(None);
            }
            if after == self.asked {
                return Err(format!(
                    "talk.read.room gave the page before {after} again: the turns before it are not read"
                ));
            }
            let page = self.room.page(&after, ROOM_TURNS, "NewestFirst")?;
            self.asked = after;
            self.older.push(page);
        }
        Ok(Some(match n {
            0 => self.newest,
            n => &self.older[n - 1],
        }))
    }

    fn last(&self) -> &Value {
        self.older.last().unwrap_or(self.newest)
    }

    /// The turns read so far, newest first.
    fn turns(&self) -> impl Iterator<Item = &Value> {
        let pages = std::iter::once(self.newest).chain(&self.older);
        pages.flat_map(turns_of)
    }

    /// The Owner's words on the pages read so far, as the vault names them for this reader.
    fn words(&self) -> Vec<Word> {
        let pages = std::iter::once(self.newest).chain(&self.older);
        let turns: Vec<&Value> = self.turns().collect();
        words_among(&turns, pages.flat_map(sources_of), !self.waits())
    }

    /// Whether turns older than those read wait: then the turn before the oldest one read is not known.
    fn waits(&self) -> bool {
        !self.last()["next_after"].is_null()
    }

    /// `turn` and the turns it follows, of the same moment as it: what a start that read `turn` as the room's head
    /// had read of that moment. (A room is read by time, then id, so ids alone do not tell which was first.)
    fn line(&self, turn: &Value) -> Option<(u64, BTreeSet<String>)> {
        let find = |id: &Value| self.turns().find(|t| t["turn"] == *id);
        let at = Spot::of(find(turn)?)?.at;
        let mut line = BTreeSet::new();
        let mut next = turn;
        while let Some(t) = find(next).filter(|t| t["row"]["at"].as_u64() == Some(at)) {
            if !line.insert(text_of(&t["turn"])) {
                break;
            }
            next = &t["row"]["follows"];
        }
        Some((at, line))
    }
}

fn turns_of(page: &Value) -> impl Iterator<Item = &Value> {
    page["turns"].as_array().into_iter().flatten()
}

fn sources_of(page: &Value) -> impl Iterator<Item = (&str, bool)> {
    let named = page["word_sources"].as_array().into_iter().flatten();
    named.filter_map(|s| Some((s["turn"].as_str()?, s["relayed"] == true)))
}

/// The words that `sources` names among `turns`, newest first, each with the turn before it. So the last turn is told
/// of only where the room begins with it.
fn words_among<'a>(
    turns: &[&Value],
    sources: impl Iterator<Item = (&'a str, bool)>,
    from_the_first: bool,
) -> Vec<Word> {
    let sources: BTreeMap<&str, bool> = sources.collect();
    let told = turns.len() - usize::from(!from_the_first && !turns.is_empty());
    let word = |i: usize| {
        let spot = Spot::of(turns[i])?;
        let relayed = *sources.get(spot.turn.as_str())?;
        let before = turns.get(i + 1).map(|t| text_of(&t["turn"]));
        Some(Word::new(turns[i], spot, before, relayed))
    };
    (0..told).filter_map(word).collect()
}

/// A turn's place in its room.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Spot {
    at: u64,
    turn: String,
}

impl Spot {
    fn of(t: &Value) -> Option<Self> {
        Some(Self {
            at: t["row"]["at"].as_u64()?,
            turn: t["turn"].as_str()?.to_owned(),
        })
    }
}

/// A word that is owed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Word {
    spot: Spot,
    /// The turn before it as it was found, which a read in order goes on from; none: it is the room's first.
    before: Option<String>,
    bytes: u64,
    relayed: bool,
}

impl Word {
    fn new(t: &Value, spot: Spot, before: Option<String>, relayed: bool) -> Self {
        let messages = t["messages"].as_array().into_iter().flatten();
        let bytes = |m: &Value| {
            let whole = || m["text"].as_str().map_or(0, |text| text.len() as u64);
            m["bytes"].as_u64().unwrap_or_else(whole)
        };
        Self {
            spot,
            before,
            bytes: messages.map(bytes).sum(),
            relayed,
        }
    }

    /// The word as the start prints it: whose it is, then every message of it, line by line.
    fn lines(&self, t: &Value, room: &str) -> Vec<String> {
        let text = words_in(t);
        let how = if self.relayed {
            "relayed (not Owner-signed)"
        } else {
            "direct"
        };
        let mut lines = vec![view::line(format!(
            "- turn {} in room {}, by {}, {how}, at {}{} ({} lines):",
            view::thing(&*self.spot.turn),
            view::room(room),
            view::person(text_of(&t["row"]["author"])),
            self.spot.at,
            marks::of(t),
            text.lines().count()
        ))];
        lines.extend(text.lines().map(|line| format!("  | {line}")));
        lines
    }
}

/// A turn's messages in order, each from a line of its own but where a long text was cut into full pieces.
fn words_in(t: &Value) -> String {
    let (mut text, mut goes_on) = (String::new(), true);
    let messages = t["messages"].as_array().into_iter().flatten();
    for message in messages.filter_map(|m| m["text"].as_str()) {
        if !goes_on && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(message);
        // A cut stands between two characters, so a full piece can lack three bytes.
        goes_on = message.len() + 3 >= PIECE;
    }
    text
}

/// What the key folder keeps of one person's words in one room.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Kept {
    person: Value,
    /// The moment of the newest turn read, and the turns of that moment read: another of it is new. None: the room is
    /// read back.
    through: Option<u64>,
    edge: BTreeSet<String>,
    /// The turns on the pages read that had not ended: one that has ended since is as new, be it an opening of the
    /// person's or the Owner's word.
    open: BTreeSet<String>,
    /// The turns that came in late and were not looked at yet.
    late: BTreeSet<String>,
    words: Vec<Word>,
}

impl Kept {
    fn file(folder: &Path, room: &str) -> Option<PathBuf> {
        (!room.is_empty() && room.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| folder.join(ROOMS_OWNER_WORDS).join(room))
    }
    fn read(file: &Path, me: &Value) -> Option<Self> {
        let kept: Self = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        (kept.person == *me).then_some(kept)
    }
    /// Whether it is kept.
    fn save(&self, file: &Path) -> bool {
        let saved = serde_json::to_vec(self)
            .map_err(std::io::Error::from)
            .and_then(|bytes| frame::replace(file, &bytes));
        if let Err(e) = &saved {
            eprintln!("oneiron hook: the Owner's words still owed are not kept: {e}");
        }
        saved.is_ok()
    }
    fn is_new(&self, spot: &Spot) -> bool {
        let Spot { at, turn } = spot;
        self.through
            .is_none_or(|through| *at > through || *at == through && !self.edge.contains(turn))
            || self.open.contains(turn)
    }
    /// The room is read, by these `pages`, to its newest turn, of the moment `at`.
    fn goes_on_from(&mut self, at: u64, pages: &Pages) {
        if self.through.replace(at) != Some(at) {
            self.edge.clear();
        }
        let ids = |of: &dyn Fn(&Value) -> bool| -> BTreeSet<String> {
            let turns = pages.turns().filter(|t| of(t));
            turns.map(|t| text_of(&t["turn"])).collect()
        };
        self.edge.append(&mut ids(&|t| t["row"]["at"] == at));
        self.open = ids(&|t| t["end"] != "Complete");
    }
}

/// What an opening says of the words: those it showed, and the moment from which any other is owed.
#[derive(Default)]
struct Told {
    shown: BTreeSet<String>,
    from: Option<u64>,
}

impl Told {
    fn of(opening: &str) -> Self {
        let mut told = Self::default();
        for one in refs_of(opening).trim_end_matches(')').split(", ") {
            if let Some(at) = one.strip_prefix(WORDS_OWED) {
                told.from = Some(at.parse().unwrap_or(0));
            } else if let Some(turn) = one.strip_prefix(SHOWN) {
                told.shown.insert(turn.to_owned());
            }
        }
        told
    }
}

fn refs_of(opening: &str) -> &str {
    let first = opening.lines().next().unwrap_or_default();
    first.split_once(" (").map_or("", |(_, refs)| refs)
}

/// The opening `text` told again after a head this start never read: what was written from `read_to` on, the moment of
/// the newest turn it did read, is still owed.
pub(super) fn raced(text: &str, read_to: u64) -> String {
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    if Told::of(first).from.is_some() {
        return text.to_owned();
    }
    let first = match first.split_once(" (") {
        Some((count, refs)) => format!("{count} ({WORDS_OWED}{read_to}, {refs}"),
        None => format!("{first} ({WORDS_OWED}{read_to})"),
    };
    format!("{first}\n{rest}")
}

/// What each of `openings` says of the words. Only one whose header says it has any is read whole.
fn told<'t>(pages: &Pages, openings: impl Iterator<Item = &'t Value>) -> Result<Vec<Told>, String> {
    let first = |t: &Value| text_of(&t["messages"][0]["text"]);
    let ids: Vec<Value> = openings
        .filter(|t| refs_of(&first(t)).starts_with(SHOWN.trim_end()))
        .map(|t| t["turn"].clone())
        .collect();
    let whole = pages.room.whole(&ids)?;
    if whole.len() != ids.len() {
        return Err(format!("{READ_TURN}: an opening of yours is not given"));
    }
    Ok(whole.iter().map(|t| Told::of(&first(t))).collect())
}

/// What the newest ended opening had read, for a room that is read back: all the words that stood there were shown by
/// it or by one before it, but for those from the moment `from` on.
struct Cover {
    /// The turn it follows: the room's head as its start read it.
    follows: Value,
    read: Option<(u64, BTreeSet<String>)>,
    from: Option<u64>,
}

impl Cover {
    fn of(pages: &Pages, me: &Value) -> Result<Option<Self>, String> {
        let ended: Vec<&Value> = pages.turns().filter(|t| ended_opening(t, me)).collect();
        let Some(newest) = newest_of(pages, &ended) else {
            return Ok(None);
        };
        let says = told(pages, std::iter::once(newest))?;
        let follows = newest["row"]["follows"].clone();
        Ok(Some(Self {
            read: pages.line(&follows),
            from: says.first().and_then(|told| told.from),
            follows,
        }))
    }

    /// Whether no word older than the oldest turn read, of the moment `at`, can be owed.
    fn reached(&self, at: u64) -> bool {
        self.read.as_ref().is_some_and(|(read, _)| at < *read)
            && self.from.is_none_or(|from| at < from)
    }

    /// Whether the word stood in the room as that opening's start read it, and it left none from there on.
    fn stood(&self, word: &Word) -> bool {
        let Spot { at, turn } = &word.spot;
        self.from.is_none_or(|from| *at < from)
            && self
                .read
                .as_ref()
                .is_some_and(|(to, line)| at < to || at == to && line.contains(turn))
    }
}

/// Whether `t` is a turn of `me` that a start opened and that has ended: what its opening showed was seen.
pub(super) fn ended_opening(t: &Value, me: &Value) -> bool {
    t["row"]["author"] == *me && t["end"] == "Complete" && headed_kept_by_hooks(t)
}

/// The newest of the person's openings; of one moment, the one no other follows.
fn newest_of<'t>(pages: &Pages, all: &[&'t Value]) -> Option<&'t Value> {
    let first = *all.first()?;
    let same = || all.iter().filter(|t| t["row"]["at"] == first["row"]["at"]);
    let followed = |t: &Value| {
        same().filter(|o| o["turn"] != t["turn"]).any(|o| {
            let line = pages.line(&o["turn"]);
            line.is_some_and(|(_, line)| line.contains(&text_of(&t["turn"])))
        })
    };
    same().find(|t| !followed(t)).copied().or(Some(first))
}

/// The Owner's words a start owes its person, oldest first.
#[derive(Default)]
pub(super) struct Words {
    owed: Vec<Word>,
    /// The first of them read whole, in the same order.
    whole: Vec<Value>,
    /// The moment of the newest turn this start read; 0 in a room with none.
    pub read_to: u64,
    /// Words from this moment on may be owed that this start could not read of.
    unread_from: Option<u64>,
    /// The turns on the pages read, newest first, and whether the last of them is the room's first.
    spots: Vec<Spot>,
    from_the_first: bool,
    keep: Option<(PathBuf, Kept)>,
    /// What is owed could not be kept: the next start has to be told again of what came in.
    pub again: bool,
    /// The `[file]` lines of the turns read whole, by the turn's id ([`super::attachments`]).
    files: BTreeMap<String, Vec<String>>,
}

impl Words {
    /// What is owed to `me`: the words still kept as owed, those written since the room was last read and those that
    /// came in late, but for what an ended opening showed. A start that could not read all of it leaves what is kept
    /// of the room where it was: the next one goes on from there.
    pub(super) fn find(
        folder: Option<&Path>,
        room: &str,
        me: &Value,
        pages: &mut Pages,
        arrived: &Arrived,
        unread: &mut Vec<Unread>,
    ) -> Self {
        let newest = turns_of(pages.newest).next().and_then(Spot::of);
        let mut words = Self {
            read_to: newest.map_or(0, |spot| spot.at),
            ..Self::default()
        };
        // A host that names no sources is no host that says there are none.
        if me.is_null() || !pages.newest["word_sources"].is_array() {
            return words;
        }
        let file = folder.and_then(|folder| Kept::file(folder, room));
        let kept = file.as_deref().and_then(|file| Kept::read(file, me));
        let mut kept = kept.unwrap_or_default();
        if arrived.lost {
            kept.through = None;
        }
        let mut came_in = std::mem::take(&mut kept.late);
        came_in.extend(arrived.turns.iter().map(text_of));
        let mut failed = Vec::new();
        let mut cover = None;
        if let Err(e) = walk(pages, me, kept.through, &mut cover) {
            let edge = cover.as_ref().and_then(|cover: &Cover| {
                let read = cover.read.as_ref().map(|(at, _)| *at);
                cover.from.or(read)
            });
            words.unread_from = Some(kept.through.or(edge).unwrap_or(0));
            failed.push(Unread::of("the Owner's older words", &e));
        }
        let mut far = Apart::of(pages, &kept, &came_in);
        if let Err(e) = far.look(pages, me) {
            unread.push(Unread::of("the Owner's words that came in late", &e));
        }
        kept.late = far.rest;
        let mut had = far.shown;
        let (late, others): (Vec<_>, Vec<_>) = pages
            .words()
            .into_iter()
            .chain(far.words)
            .partition(|word| came_in.contains(&word.spot.turn));
        // Owed whatever stands around them: what was owed already, and what came in at a place read before.
        let owed = std::mem::take(&mut kept.words).into_iter();
        let by_place = |word: Word| (word.spot.clone(), word);
        let mut found: BTreeMap<_, _> = owed.chain(late).map(by_place).collect();
        let new = |word: &Word| {
            kept.is_new(&word.spot) && !cover.as_ref().is_some_and(|cover| cover.stood(word))
        };
        let new: Vec<Word> = others.into_iter().filter(new).collect();
        if !(found.is_empty() && new.is_empty()) {
            let counts = |t: &&Value| {
                ended_opening(t, me)
                    && Spot::of(t).is_some_and(|s| kept.is_new(&s) || came_in.contains(&s.turn))
            };
            match told(pages, pages.turns().filter(counts)) {
                Ok(said) => had.extend(said.into_iter().flat_map(|told| told.shown)),
                Err(e) => {
                    let what = "which of the Owner's words you have had";
                    failed.push(Unread::of(what, &e));
                }
            }
        }
        words.spots = pages.turns().filter_map(Spot::of).collect();
        words.from_the_first = !pages.waits();
        kept.person = me.clone();
        found.retain(|spot, _| !had.contains(&spot.turn));
        if let Some(file) = file.as_ref().filter(|_| !failed.is_empty()) {
            // The next start goes on from where this one did and finds all else again, but not what came in.
            kept.words = found.values().cloned().collect();
            words.again |= !kept.save(file);
        }
        let new = new
            .into_iter()
            .filter(|word| !had.contains(&word.spot.turn));
        found.extend(new.map(by_place));
        words.owed = found.into_values().collect();
        if failed.is_empty() {
            kept.goes_on_from(words.read_to, pages);
            words.keep = file.map(|file| (file, kept));
        }
        unread.append(&mut failed);
        words
    }

    /// The next of them to read whole, one start's measure at most: those read whole are measured as they are printed,
    /// and one not read yet by its own line and its bytes. None once those read take more than `most`.
    pub(super) fn next(&self, room: &str, most: usize, size: Size) -> Vec<Value> {
        let mut names = view::Opening::default();
        let mut used = 0;
        for word in self.said(room) {
            used += size(&mut names, &word);
        }
        let end = most.min(used + START_WHOLE);
        let fits = |word: &&Word| {
            let fits = used <= end;
            used += size(&mut names, &word.lines(&Value::Null, room)) + word.bytes as usize;
            fits
        };
        let next = self.owed[self.whole.len()..].iter().take_while(fits);
        next.map(|word| json!(word.spot.turn)).collect()
    }

    /// Takes the turns `asked`, the next of them, as they were read whole just now. One the reader is no longer shown,
    /// or shown neither a word nor a file of (`holds_files`), is owed no more.
    pub(super) fn take(
        &mut self,
        asked: &[Value],
        read: &[Value],
        holds_files: &dyn Fn(&str) -> bool,
    ) {
        let first = self.whole.len();
        let rest = self.owed.split_off(first + asked.len());
        for word in self.owed.split_off(first) {
            let turn = read.iter().find(|t| t["turn"] == *word.spot.turn);
            let shown = |t: &&Value| {
                !words_in(t).trim().is_empty() || t["turn"].as_str().is_some_and(holds_files)
            };
            if let Some(turn) = turn.filter(shown) {
                self.whole.push(turn.clone());
                self.owed.push(word);
            }
        }
        self.owed.extend(rest);
    }

    /// Reads whole what is left of the first `most` of them: a Board shows more than one read brings, and a text can
    /// have fewer characters than bytes. A start under a deadline keeps half of its time here too, and what it did not
    /// read stays owed.
    pub(super) fn read_on(
        &mut self,
        reads: &dyn Reads,
        room: &str,
        most: usize,
        size: Size,
    ) -> Result<(), String> {
        let had = Deadline::remaining();
        while !half_gone(had) {
            let next = self.next(room, most, size);
            if next.is_empty() {
                break;
            }
            self.take(&next, &reads.whole(&next)?, &|turn| reads.holds_files(turn));
        }
        Ok(())
    }

    /// Keeps what is owed, before any of it is printed.
    pub(super) fn keep(&mut self) {
        if let Some((file, mut kept)) = self.keep.take() {
            kept.words.clone_from(&self.owed);
            self.again |= !kept.save(&file);
        }
    }

    /// Whether any is owed.
    pub(super) fn any(&self) -> bool {
        !self.owed.is_empty()
    }

    /// Each of them that was read whole, as the start prints it.
    pub(super) fn said(&self, room: &str) -> Vec<Vec<String>> {
        let read = self.owed.iter().zip(&self.whole);
        read.map(|(word, turn)| self.lines_of(word, turn, room))
            .collect()
    }

    /// The turns of them read whole.
    pub(super) fn shown_turns(&self) -> &[Value] {
        &self.whole
    }

    /// The `[file]` lines of the turns read whole, by the turn's id: each stands under its word's lines.
    pub(super) fn attach(&mut self, files: BTreeMap<String, Vec<String>>) {
        self.files = files;
    }

    /// A word as the start prints it: its lines, and the lines of its files.
    fn lines_of(&self, word: &Word, turn: &Value, room: &str) -> Vec<String> {
        let mut lines = word.lines(turn, room);
        lines.extend_from_slice(super::attachments::files_of(&self.files, turn));
        lines
    }

    /// The block, its part in the start's map and how many of the words `said` it shows, in a start that shows `rest`
    /// characters besides: from the first on as many as leave the start within [`START_WHOLE`]. A start that not even
    /// one leaves there is long in any case: it shows as many as stand there alone, and at least one, however long.
    /// The words after them are named by their count, length and end, with the call that reads on.
    pub(super) fn block(
        &self,
        room: &str,
        said: Vec<Vec<String>>,
        rest: usize,
    ) -> Option<(Vec<String>, Part, usize)> {
        self.owed.first()?;
        let mut lines = vec![HEAD.to_owned()];
        let after = |shown| (shown < self.owed.len()).then(|| self.rest(shown, room).0);
        let most = |rest: usize| {
            let mut names = view::Opening::default();
            let mut used = rest + names.chars(&lines);
            let fits = |(shown, word): (usize, &Vec<String>)| {
                used += names.chars(word);
                let whole = used + names.clone().chars(after(shown + 1).as_slice());
                (whole <= START_WHOLE).then_some(shown + 1)
            };
            said.iter().enumerate().filter_map(fits).max()
        };
        let alone = || said.len().min(most(0).unwrap_or(1));
        let shown = most(rest).unwrap_or_else(alone);
        lines.extend(said.into_iter().take(shown).flatten());
        let mut name = "the Owner's words since your last turn".to_owned();
        if let Some(line) = after(shown) {
            lines.push(line);
            name.push_str(&format!(
                ", {shown} of {}: its last line reads on",
                self.owed.len()
            ));
        }
        let (verb, args) = match shown {
            0 => ("talk.read.room", self.args(room, 0, self.owed.len())),
            1 => (READ_TURN, turn_args(room, &json!(self.owed[0].spot.turn))),
            n => ("talk.read.room", self.args(room, 0, n)),
        };
        let part = Part::of(&lines[0], lines.len(), name, verb, &args, None);
        Some((lines, part, shown))
    }

    /// The block as units of a Board's frame, which shows them in this order and none after one that does not fit.
    pub(super) fn units(&self, room: &str) -> Vec<Unit> {
        let mut units = Vec::new();
        for (word, turn) in self.owed.iter().zip(&self.whole) {
            let mut lines = self.lines_of(word, turn, room);
            if units.is_empty() {
                lines.insert(0, HEAD.to_owned());
            }
            let args = turn_args(room, &json!(word.spot.turn));
            let read = format!("{READ_TURN} {args}");
            units.push(Unit::new(WORD, &word.spot.turn, &lines, read));
        }
        if self.whole.len() < self.owed.len() {
            let (line, call) = self.rest(self.whole.len(), room);
            let mut lines = vec![line];
            if units.is_empty() {
                lines.insert(0, HEAD.to_owned());
            }
            units.push(Unit::new(REST, "rest", &lines, call));
        }
        units
    }

    /// What the opening of a start that showed the first `shown` says of them, before all else it recalled.
    pub(super) fn refs(&self, shown: usize) -> Vec<String> {
        let left = self.owed.get(shown).map(|word| word.spot.at);
        let from = left.into_iter().chain(self.unread_from).min();
        let named = self.owed.iter().take(shown);
        let from = from.map(|at| format!("{WORDS_OWED}{at}")).into_iter();
        from.chain(named.map(|word| format!("{SHOWN}{}", word.spot.turn)))
            .collect()
    }

    /// The line that stands for the words after the first `shown`, and its call.
    fn rest(&self, shown: usize, room: &str) -> (String, String) {
        let left = &self.owed[shown..];
        let last = &left[left.len() - 1].spot;
        let args = self.args(room, shown, self.owed.len());
        let call = format!("talk.read.room {args}");
        let on = match self.rows(shown, last) {
            Some(_) => "",
            None => ", and on from its next_after to that turn",
        };
        let line = view::line(format!(
            "- still owed in room {}: {} more of the Owner's words, {} bytes in all, \
             from turn {} to turn {}; \
             read them in order, oldest first: {}{on}; \
             the next start after this turn ends shows the first of them",
            view::room(room),
            left.len(),
            left.iter().map(|word| word.bytes).sum::<u64>(),
            view::thing(&*left[0].spot.turn),
            view::thing(&*last.turn),
            view::call(&*call),
        ));
        (line, call)
    }

    /// The arguments of the read, in order, of the words from the `from`th up to the `to`th.
    fn args(&self, room: &str, from: usize, to: usize) -> String {
        let after = match from {
            0 => {
                let first = &self.owed[0];
                let mut read = self.spots.iter();
                let before = read.find(|spot| **spot < first.spot).map(|s| &s.turn);
                let found = first.before.as_ref().filter(|_| !self.from_the_first);
                json!(before.or(found))
            }
            n => json!(self.owed[n - 1].spot.turn),
        };
        let rows = self.rows(from, &self.owed[to - 1].spot);
        format!(
            "{{\"room\":{},\"after\":{after},\"rows\":{},\"order\":\"OldestFirst\"}}",
            json!(room),
            rows.unwrap_or(READ_ROOM_ROWS)
        )
    }

    /// How many turns of the room that read gives up to `last`; none when the pages read do not tell, or when they are
    /// more than one page gives.
    fn rows(&self, from: usize, last: &Spot) -> Option<usize> {
        let first = &self.owed[from.saturating_sub(1)].spot;
        // The turn it goes on from is read: the word before them, or the turn that now stands before the first word.
        let oldest = self.spots.last()?;
        let known = oldest < first || oldest == first && (from > 0 || self.from_the_first);
        let within = |spot: &&Spot| (*spot > first || from == 0 && *spot == first) && *spot <= last;
        // A word that came in after the page was read stands among its turns, uncounted.
        let on_a_page = |spot: &Spot| self.spots.binary_search_by(|s| spot.cmp(s)).is_ok();
        let mut owed = self.owed.iter().map(|word| &word.spot).filter(within);
        let rows = self.spots.iter().filter(within).count();
        (known && owed.all(on_a_page) && rows <= READ_ROOM_ROWS).then_some(rows)
    }
}

/// Reads back to where nothing older can be new: the moment the room was last read to (`through`), or with none kept
/// what the newest ended opening had read (`cover`), or the room's first turn. A start under a deadline keeps half of
/// the time it had left for what it has to do yet.
fn walk(
    pages: &mut Pages,
    me: &Value,
    through: Option<u64>,
    cover: &mut Option<Cover>,
) -> Result<(), String> {
    let had = Deadline::remaining();
    let mut n = 0;
    while pages.page(n)?.is_some() {
        n += 1;
        let Some(oldest) = pages.turns().last().and_then(Spot::of) else {
            continue;
        };
        if through.is_none() {
            match cover {
                None => *cover = Cover::of(pages, me)?,
                Some(cover) => cover.read = pages.line(&cover.follows),
            }
        }
        let read = |cover: &Cover| cover.reached(oldest.at);
        if through.map_or(cover.as_ref().is_some_and(read), |to| oldest.at < to) {
            break;
        }
        if n > pages.older.len() && pages.waits() && half_gone(had) {
            return Err(format!("talk.read.room: {HALF_GONE}"));
        }
    }
    Ok(())
}

/// Whether a start has less than half left of the time it `had`; never without a deadline.
fn half_gone(had: Option<Duration>) -> bool {
    let left = had.zip(Deadline::remaining());
    left.is_some_and(|(had, left)| left < had / 2)
}

/// The turns that came in from another machine at a place the pages read do not tell of, looked at by their own reads.
#[derive(Default)]
struct Apart {
    words: Vec<Word>,
    /// What the person's ended openings among them showed.
    shown: BTreeSet<String>,
    /// Those not looked at yet: they wait for the next start.
    rest: BTreeSet<String>,
}

impl Apart {
    /// Of the turns that `came_in`, those not on the pages. With them the oldest turn read, when it had not ended as
    /// the room was read before: the turn before it is not known.
    fn of(pages: &Pages, kept: &Kept, came_in: &BTreeSet<String>) -> Self {
        let mut known: Vec<String> = pages.turns().map(|t| text_of(&t["turn"])).collect();
        let oldest = known.pop_if(|_| pages.waits());
        let opened = oldest.filter(|turn| kept.through.is_some() && kept.open.contains(turn));
        let known: BTreeSet<String> = known.into_iter().collect();
        Self {
            rest: came_in.difference(&known).cloned().chain(opened).collect(),
            ..Self::default()
        }
    }

    /// Looks at them, a page's number at a time, while a start under a deadline has half of the time it had left. Each
    /// start gets on with them, however slow its reads are.
    fn look(&mut self, pages: &Pages, me: &Value) -> Result<(), String> {
        let had = Deadline::remaining();
        while !self.rest.is_empty() {
            let ids: Vec<Value> = self
                .rest
                .iter()
                .take(ROOM_TURNS)
                .map(|id| json!(id))
                .collect();
            let mut left = BTreeSet::new();
            for t in pages.room.whole(&ids)? {
                if ended_opening(&t, me) {
                    let told = Told::of(&text_of(&t["messages"][0]["text"]));
                    self.shown.extend(told.shown);
                } else if t["row"]["author"] != *me && t["end"] == "Complete" {
                    left.extend(Spot::of(&t));
                }
            }
            let may_be_a_word = |id: &Value| left.iter().any(|spot| spot.turn == *id);
            for id in ids.iter().filter(|id| !may_be_a_word(id)) {
                self.rest.remove(&text_of(id));
            }
            while let Some(first) = left.first().cloned() {
                // The page that begins with the first of them names it; those that came in with it may stand on it too.
                let before = pages.room.page(&json!(first.turn), 1, "NewestFirst")?;
                let before = turns_of(&before).next();
                let after = before.map_or(Value::Null, |t| t["turn"].clone());
                let page = pages.room.page(&after, left.len(), "OldestFirst")?;
                let mut turns: Vec<&Value> = turns_of(&page).collect();
                if turns.first().is_none_or(|t| t["turn"] != *first.turn) {
                    return Err(format!(
                        "talk.read.room: the turn {} does not stand after the one before it",
                        first.turn
                    ));
                }
                let on_it: BTreeSet<Spot> = turns.iter().filter_map(|t| Spot::of(t)).collect();
                turns.reverse();
                turns.extend(before);
                let named = words_among(&turns, sources_of(&page), before.is_none());
                let ours = named.into_iter().filter(|word| left.contains(&word.spot));
                self.words.extend(ours);
                for spot in left.intersection(&on_it) {
                    self.rest.remove(&spot.turn);
                }
                left.retain(|spot| !on_it.contains(spot));
                self.in_time(had)?;
            }
            self.in_time(had)?;
        }
        Ok(())
    }

    fn in_time(&self, had: Option<Duration>) -> Result<(), String> {
        if !self.rest.is_empty() && half_gone(had) {
            return Err(format!("talk.read.room: {HALF_GONE}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
