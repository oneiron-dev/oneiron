//! The reads: the view narrows to the reader, so a room's read, an archived read and a source's read are
//! `notes.list`, `notes.find` and `notes.brief.view` at a place, not doors of their own. A note with no usable
//! placement matches no selection.

use super::note::{Note, ROW_KINDS, hangs_on, note_and_part, note_key};
use super::writes::{CitationRow, ClearedReadsRow, ReviewRow};
use super::{Act, by_rule, no_such_note, read};
use crate::brief_citation::{CitedClaimNow, citation_shown};
use crate::diary_read_reason::diary_read_reason;
use crate::dreamer_note_text::{DreamerReadMode, dreamer_note_text, note_parts};
use crate::find_excerpt::{excerpt_among, excerpt_around, excerpt_from_the_start};
use crate::forms::{BriefView, CitationView, DiaryRead, DiaryReadArgs, FindArgs, NoteForReview, NoteFound, NoteNamed, NoteSeen, ReadMode, ReadRecord, ReviewNextArgs, Status};
use crate::note_kinds::{Extraction, Level};
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::{ClaimBody, ClaimId, EntityId, Filter, Newest, Query, TABLE_ENTITY, claim_key};
use core_pack_api::rows::scope::{Moment, Window};
use core_pack_api::rows::store::{Row, RowIndex, RowKey, View};
use core_pack_api::{ActInput, Answer, InnerCall, ReadLogged};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

mod listing;
pub use listing::list;

const WALK_PAGE: usize = 64;

/// The text of a note as the Dreamer read it, with the mode's name: what a review is bound to.
const TEXT_READ: Purpose = Purpose::new("notes.text_read");

impl Act<'_> {
    /// Whether a list or a search gives the note to this reader: a locked note to its writer alone; a note
    /// that is read only when asked for by name (`explicit_only`) only when its kind is named.
    fn for_this_reader(&self, note: &Note, kind_named: Option<&str>) -> Result<bool, Refusal> {
        Ok(self.level_admits_reader(self.try_level_of(note)?, note, kind_named))
    }

    fn level_admits_reader(&self, level: Level, note: &Note, kind_named: Option<&str>) -> bool {
        match level {
            Level::WriterOnly => note.row.stamp.who == self.cx.actor.id,
            Level::ExplicitOnly => kind_named == Some(note.kind()),
            Level::Relationship | Level::Vault => true,
        }
    }

    /// The whole text of a note as this act's view gives it. A note whose document is not here yet, or holds an
    /// edit this reader is not shown, has no text to read: the read answers a note that is not there, never an
    /// empty text, and no record is left of it.
    pub(super) fn text_of(&self, note: Id) -> Result<String, Refusal> {
        self.core.memory().read_document(self.view, EntityId(note)).ok_or_else(no_such_note)
    }

    /// An ARCHIVED note by its id, where this reader is given it: Memory's archived row inside the call's place,
    /// cut as a read by name is (a writer-only note to its writer alone).
    pub(super) fn archived_note(&self, id: Id) -> Option<Note> {
        self.archived_note_as(id, true)
    }

    /// The same, `by_name` or as a LIST gives it: in a list a writer-only note is its writer's alone, and a note
    /// read only when asked for by name (`explicit_only`) is nobody's.
    pub(super) fn archived_note_as(&self, id: Id, by_name: bool) -> Option<Note> {
        self.try_archived_note_as(id, by_name).unwrap_or(None)
    }

    fn try_archived_note_as(&self, id: Id, by_name: bool) -> Result<Option<Note>, Refusal> {
        let key = note_key(id);
        let Some(note) = self
            .core
            .memory()
            .read_archived_row(self.view, &key)
            .and_then(|row| self.note_from(&key, row))
        else {
            return Ok(None);
        };
        let shown = self.for_this_reader(&note, by_name.then(|| note.kind()))?;
        Ok(shown.then_some(note))
    }

    /// A new text must not land under an archived note: a write that would put a note at `id` is refused while
    /// Memory holds an archived row there (the row is not among the rows a plain read gives, so a put would land).
    pub(super) fn not_archived(&self, id: Id) -> Result<(), Refusal> {
        match self.core.memory().read_archived_row(self.view, &note_key(id)) {
            // The refusal names the note: a caller who holds only an origin or a run can take it back.
            Some(_) => Err(Refusal::new(
                words::ARCHIVED,
                format!(
                    "the note {} at this origin is archived: take it back with {} before a new text is written under it",
                    id.to_hex(),
                    verbs::RESTORE
                ),
            )),
            None => Ok(()),
        }
    }
}

/// The id a review is bound to: the mode's name and the text, as the Dreamer is given them.
pub(super) fn text_read_of(read: &crate::dreamer_note_text::DreamerNoteText) -> Id {
    Id::of(TEXT_READ, &[read.mode.as_str().as_bytes(), read.text.as_bytes()])
}

/// One row of `notes.read_record` as the Gate wrote it: the note it was a read of, and the record. The two
/// recorded reads of this pack that name a note are the open of a locked one and `notes.archived.view`; a row of
/// neither reads as none. The reason is the open's (empty: none was stated); an archived view has none.
/// Before the record was a Setting's, `notes.diary.read` was itself recorded, at every call: such a row still reads.
pub(super) fn recorded_read(row: &Row) -> Option<(Id, Option<String>, ReadLogged)> {
    let logged = ReadLogged::read(row)?;
    let is_open = [verbs::LOCKED_ACCESS_RECORD, verbs::DIARY_READ].contains(&logged.verb);
    let (note, reason) = if is_open {
        let asked = postcard::from_bytes::<DiaryReadArgs>(&logged.asked).ok()?;
        (asked.note, Some(asked.reason))
    } else if logged.verb == verbs::ARCHIVED_VIEW {
        (postcard::from_bytes::<NoteNamed>(&logged.asked).ok()?.note, None)
    } else {
        return None;
    };
    Some((note, reason, logged))
}

/// The recorded reads a review of the archive counts: the latest read of each note, and the latest record that
/// names no note this pack can read (a row that does not decode, a verb or a form of a later issue). Such a record
/// COUNTS as a read of every note: the review proposes no deletion on a record it cannot read.
/// Index of `notes.read_record` by the note id each row records, plus buckets for legacy
/// `notes.review.next` rows and unreadable rows.
pub(crate) const READ_RECORD_BY_NOTE: RowIndex = RowIndex {
    name: Name::new("notes.read_record_by_note"),
    table: kinds::READ_RECORD,
    keys: read_record_note_keys,
};

pub(super) const READ_RECORD_REVIEW_NEXT: &[u8] = b"review_next";
pub(super) const READ_RECORD_UNKEYED: &[u8] = b"unkeyed";

fn read_record_note_keys(row: &Row) -> std::collections::BTreeSet<Vec<u8>> {
    if let Some((note, _, _)) = recorded_read(row) {
        return std::collections::BTreeSet::from([note.to_stored().to_vec()]);
    }
    if ReadLogged::read(row).is_some_and(|logged| logged.verb == verbs::REVIEW_NEXT) {
        return std::collections::BTreeSet::from([READ_RECORD_REVIEW_NEXT.to_vec()]);
    }
    std::collections::BTreeSet::from([READ_RECORD_UNKEYED.to_vec()])
}

/// Reads every row filed under `filed` in `index`, or `None` when the view carries no such index.
pub(super) fn indexed_rows(view: &dyn View, index: &RowIndex, filed: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
    let end = [filed, &[0]].concat();
    let mut next = Vec::new();
    let mut out = Vec::new();
    loop {
        let lot = view.indexed_entries(index, (filed, &next), Some(&end), WALK_PAGE)?;
        let ended = lot.len() < WALK_PAGE;
        if let Some((_, last, _)) = lot.last() {
            next = [last.as_slice(), &[0]].concat();
        }
        out.extend(lot.into_iter().map(|(_, key, row)| (key, row)));
        if ended {
            break;
        }
    }
    Some(out)
}

/// The `notes.read_record` rows relevant to `note` (its own recorded opens plus any legacy
/// `notes.review.next` rows), read through [`READ_RECORD_BY_NOTE`] when available.
pub(super) fn read_records_for_note(view: &dyn View, note: Id) -> Vec<(Vec<u8>, Row)> {
    let Some(mut rows) = indexed_rows(view, &READ_RECORD_BY_NOTE, &note.to_stored()) else {
        return view.scan(&kinds::READ_RECORD, b"");
    };
    if let Some(reviews) = indexed_rows(view, &READ_RECORD_BY_NOTE, READ_RECORD_REVIEW_NEXT) {
        rows.extend(reviews);
    }
    rows
}

#[derive(Clone, Default)]
pub(crate) struct RecordedReads {
    latest: std::collections::BTreeMap<Id, Moment>,
    of_no_note_read: Option<Moment>,
}

impl RecordedReads {
    /// One row of `notes.read_record` more.
    pub(crate) fn count(&mut self, row: &Row) {
        // A review (`notes.review.next`) was recorded at every call before the record was a Setting's. Such a row names no
        // note, but Memory's plain read gives a review live notes alone: it is a read of no archived note, never of every.
        if ReadLogged::read(row).is_some_and(|logged| logged.verb == verbs::REVIEW_NEXT) {
            return;
        }
        match recorded_read(row) {
            Some((note, _, logged)) => {
                let at = self.latest.entry(note).or_insert(logged.at);
                *at = (*at).max(logged.at);
            }
            None => self.of_no_note_read = self.of_no_note_read.max(Some(ReadLogged::read(row).map_or(row.stamp.when, |logged| logged.at))),
        }
    }

    /// Whether `note` was read at or after `archived_at`: a read in the same millisecond as the archive counts.
    pub(crate) fn read_since(&self, note: Id, archived_at: Moment) -> bool {
        self.latest.get(&note).copied().max(self.of_no_note_read).is_some_and(|at| at >= archived_at)
    }
}

impl Act<'_> {
    /// The latest recorded read of each note in the rows this act is shown: built with ONE scan of the table.
    pub(super) fn latest_recorded_reads(&self) -> RecordedReads {
        let mut reads = RecordedReads::default();
        for (_, row) in self.view.scan(&kinds::READ_RECORD, b"") {
            reads.count(&row);
        }
        reads
    }
}

/// The words of a text, in lower case, once each: what `notes.find` matches in a note that no shared index holds.
fn words_of(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase).collect()
}

fn match_words<'a>(
    text: &str,
    asked: &'a HashSet<String>,
    matched: &mut HashSet<&'a str>,
    word_buf: &mut String,
) {
    if matched.len() == asked.len() {
        return;
    }
    for raw in text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        word_buf.clear();
        if raw.is_ascii() {
            word_buf.push_str(raw);
            word_buf.make_ascii_lowercase();
        } else if raw.contains('Σ') {
            // Final sigma depends on the surrounding letters, not just this character.
            word_buf.push_str(&raw.to_lowercase());
        } else {
            for ch in raw.chars() {
                for lc in ch.to_lowercase() {
                    word_buf.push(lc);
                }
            }
        }
        if let Some(found) = asked.get(word_buf.as_str()) {
            matched.insert(found.as_str());
            if matched.len() == asked.len() {
                return;
            }
        }
    }
}

impl NoteSeen {
    // A document row supersedes the entity stamp even on an equal millisecond.
    fn record_edit(&mut self, edit: Option<(Moment, Id)>) {
        if let Some((at, who)) = edit && at >= self.edited {
            (self.edited, self.editor) = (at, who);
        }
    }
}

impl Act<'_> {
    pub(super) fn with_edited(&self, mut seen: NoteSeen) -> NoteSeen {
        seen.record_edit(self.core.memory().document_edited(self.view, EntityId(seen.note)));
        seen
    }

    fn read_head(&self, seen: &mut NoteSeen) {
        let (version, edited) = self.core.memory().head_edited(self.view, EntityId(seen.note));
        seen.record_edit(edited);
        seen.pin = version.as_ref().and_then(|version| version.pin());
        seen.version = version;
    }
}

fn writer_facet(act: &Act) -> String {
    format!("\u{3}{}\u{3}{}", kinds::PRIVATE_NOTE, act.cx.actor.id.to_hex())
}

pub fn find(act: &Act, args: FindArgs) -> Result<Answer, Refusal> {
    // A note put for its writer alone has no entry in the shared index (the core writes none of a row only its
    // holders read): the body matches the words itself, over the notes of that kind the view gives this reader.
    if args.count == Some(0) {
        return read(&Vec::<NoteFound>::new());
    }
    let asked = words_of(&args.words);
    let mut held: Vec<NoteFound> = Vec::new();
    let mut matched: HashSet<&str> = HashSet::with_capacity(asked.len());
    let mut word_buf = String::new();
    for note in held_notes_naming(act, &asked) {
        if !act.for_this_reader(&note, args.kind.as_deref())?
            || args.kind.as_deref().is_some_and(|kind| note.kind() != kind)
        {
            continue;
        }
        matched.clear();
        match_words(&note.body.label, &asked, &mut matched, &mut word_buf);
        for tag in note.tag_names() {
            match_words(tag, &asked, &mut matched, &mut word_buf);
        }
        if matched.len() < asked.len()
            && let Ok(doc_text) = act.text_of(note.id)
        {
            match_words(&doc_text, &asked, &mut matched, &mut word_buf);
        }
        let hits = matched.len();
        if hits > 0 {
            let (status, approval) = act.seal_info(note.id);
            held.push(NoteFound {
                note: note.seen(status, approval, act.try_writer_only(&note)?),
                score: hits as f32 / asked.len() as f32,
                excerpt: String::new(),
            });
        }
    }
    let mut found = match args.count {
        Some(count) if count > 0 => found_first(act, &args, count as usize, held)?,
        _ => {
            let mut all = found_by_search(act, &args)?;
            all.extend(held);
            all
        }
    };
    sort_found(&mut found);
    if let Some(count) = args.count {
        found.truncate(count as usize);
    }
    let found: Vec<NoteFound> = found
        .into_iter()
        .map(|found| as_given(act, &args.words, found))
        .collect();
    read(&found)
}

/// A found note as the answer gives it, once it made the cut: with the version its text stands at, as a list gives
/// it, and with its excerpt, for which its text is read: the version and the text by ONE read of its head.
fn as_given(act: &Act, words: &str, found: NoteFound) -> NoteFound {
    let mut note = found.note;
    let (read, edited) = act.core.memory().head_text_edited(act.view, EntityId(note.note));
    note.record_edit(edited);
    let (version, text) = read.unzip();
    note.pin = version.as_ref().and_then(|version| version.pin());
    note.version = version;
    let text = text.unwrap_or_default();
    let excerpt = excerpt_of(&note, &text, words);
    NoteFound {
        note,
        score: found.score,
        excerpt,
    }
}

/// The excerpt of a hit: around the words asked for in its text, else in its title, else in its tags (a word itself
/// in any of them before another form of one), else the kind it was found by. The index also files a note under facts
/// it does not show, and a word under more forms than `find_excerpt` knows: of such a hit, the start of its text.
fn excerpt_of(note: &NoteSeen, text: &str, words: &str) -> String {
    let tags = note.tags.join("\n");
    let excerpt = excerpt_among(&[text, &note.title, &tags], words)
        .or_else(|| excerpt_around(&note.kind, words))
        .unwrap_or_else(|| excerpt_from_the_start(text));
    excerpt.to_owned()
}

fn sort_found(found: &mut [NoteFound]) {
    found.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| b.note.written.cmp(&a.note.written)).then_with(|| a.note.note.cmp(&b.note.note)));
}

/// The note this find keeps of one hit of the search, if it keeps it.
fn found_note(
    act: &Act,
    args: &FindArgs,
    found: core_pack_api::rows::memory::Found,
) -> Result<Option<NoteFound>, Refusal> {
    let score = found.hit.score;
    let Some(note) = act.note_from(&found.hit.row, found.row) else {
        return Ok(None);
    };
    if args.kind.as_deref().is_some_and(|kind| note.kind() != kind) {
        return Ok(None);
    }
    let level = act.try_level_of(&note)?;
    if !act.level_admits_reader(level, &note, args.kind.as_deref()) {
        return Ok(None);
    }
    let (status, approval) = act.seal_info(note.id);
    let note = note.seen(status, approval, level == Level::WriterOnly);
    Ok(Some(NoteFound {
        note,
        score,
        excerpt: String::new(),
    }))
}

fn found_by_search(act: &Act, args: &FindArgs) -> Result<Vec<NoteFound>, Refusal> {
    let query = Query { words: Some(args.words.clone()), tables: vec![TABLE_ENTITY], limit: 0, ..Query::default() };
    act.core
        .memory()
        .plain_search(act.view, &query)
        .into_iter()
        .filter_map(|found| found_note(act, args, found).transpose())
        .collect()
}

// Search yields score then newest first. Even if scores tie we need at most count
// accepted public hits, but a higher scoring writer-only match can end the walk earlier.
fn found_first(
    act: &Act,
    args: &FindArgs,
    count: usize,
    mut found: Vec<NoteFound>,
) -> Result<Vec<NoteFound>, Refusal> {
    let query = Query { words: Some(args.words.clone()), tables: vec![TABLE_ENTITY], ..Query::default() };
    let mut scores: Vec<f32> = found.iter().map(|found| found.score).collect();
    scores.sort_by(|a, b| b.total_cmp(a));
    let mut searched = 0usize;
    let mut refusal = None;
    act.core.memory().search_each(act.view, &query, &mut |hit| {
        if scores.get(count - 1).is_some_and(|kth| *kth > hit.hit.score) {
            return false;
        }
        match found_note(act, args, hit) {
            Ok(Some(note)) => {
                let at = scores.partition_point(|s| s.total_cmp(&note.score).is_gt());
                scores.insert(at, note.score);
                found.push(note);
                searched += 1;
            }
            Ok(None) => {}
            Err(r) => {
                refusal = Some(r);
                return false;
            }
        }
        searched < count
    });
    refusal.map_or(Ok(found), Err)
}

/// The mark of a word in [`HeldWords`]: two words may share one, so a mark found only says which note to read.
fn mark_of(word: &str) -> u32 {
    let mut hasher = DefaultHasher::new();
    word.hash(&mut hasher);
    hasher.finish() as u32
}

/// The key of a held note and the marks of the words of its title, its tags and its text. No word of it is kept.
type HeldWords = (Vec<u8>, Vec<u32>);

/// The held notes that may hold a word asked for, each read now through the act's view. Which those are is
/// told by the marks of every held note's words, a sum the view keeps for this reader until a table it was read from
/// changes ([`View::kept`]). What the sum gives is no answer: [`find`] matches the words of each note it names.
fn held_notes_naming(act: &Act, asked: &HashSet<String>) -> Vec<Note> {
    if asked.is_empty() {
        return Vec::new();
    }
    let memory = act.core.memory();
    let what = postcard::to_allocvec(&("notes.held_words.v1", act.cx.actor.id, act.cx.place))
        .expect("a name, an id and a place are plain data");
    let marks = act.view.kept(&what).unwrap_or_else(|| {
        let marks: Vec<HeldWords> = held_notes(act)
            .into_iter()
            .filter_map(|seen| {
                let note = act.note_from(&seen.key, seen.row)?;
                let mut text = act.text_of(note.id).unwrap_or_default();
                for more in std::iter::once(note.body.label.as_str()).chain(note.tag_names()) {
                    text.push('\n');
                    text.push_str(more);
                }
                let mut marks: Vec<u32> =
                    words_of(&text).iter().map(|word| mark_of(word)).collect();
                marks.sort_unstable();
                Some((seen.key.key, marks))
            })
            .collect();
        let marks = postcard::to_allocvec(&marks).expect("keys and numbers are plain data");
        act.view.keep(&what, &marks);
        marks
    });
    let held: Vec<HeldWords> = postcard::from_bytes(&marks).expect("the marks were encoded here");
    let asked: Vec<u32> = asked.iter().map(|word| mark_of(word)).collect();
    held.into_iter()
        .filter(|(_, marks)| asked.iter().any(|mark| marks.binary_search(mark).is_ok()))
        .filter_map(|(key, _)| {
            let key = RowKey::new(TABLE_ENTITY, key);
            act.note_from(&key, memory.read_row(act.view, &key)?)
        })
        .collect()
}

// The writer facet only narrows the search. The reader's view still judges each row.
fn held_notes(act: &Act) -> Vec<core_pack_api::rows::memory::Seen> {
    let at = Newest { place: act.cx.place, facet: writer_facet(act), edited: false };
    let mut rows = Vec::new();
    let mut after: Option<Vec<u8>> = None;
    loop {
        let Some((page, next)) = act.core.memory().newest(act.view, &at, after.as_deref(), 256)
        else {
            let held = Filter { kinds: vec![kinds::PRIVATE_NOTE], inside: Some(act.cx.place), written: Window::ALWAYS };
            return act.core.memory().read_rows(act.view, &TABLE_ENTITY, &held, 0);
        };
        rows.extend(page.into_iter().filter(|seen| seen.row.kind == kinds::PRIVATE_NOTE));
        match next {
            Some(next) => after = Some(next),
            None => return rows,
        }
    }
}

/// `notes.brief.view`: the text with each citation resolved NOW, through the reader's view (NOTE-I5, NOTE-I6): how
/// sure, stale or not, hidden or not. A reader with a narrower view sees a cited passage hidden, and a hidden
/// citation names nothing of its claims. An ARCHIVED note is not served here: the answer names the one read that
/// serves it and is recorded (FIX 2419), so no door gives an archived note's words without a trace.
pub fn brief_view(act: &Act, args: NoteNamed) -> Result<Answer, Refusal> {
    match act.note(args.note) {
        Ok(note) => view_of(act, note, None),
        Err(r) if r.word != words::NO_SUCH_NOTE => Err(r),
        Err(r) if act.try_archived_note_as(args.note, true)?.is_none() => Err(r),
        Err(_) => Err(Refusal::new(words::ARCHIVED, format!("the note is archived: read it with {}, the read that is recorded", verbs::ARCHIVED_VIEW))),
    }
}

/// `notes.archived.view`: the same view of an ARCHIVED note, by its id. The Gate leaves one row of
/// `notes.read_record` per answered call; `notes.tombstone.review` proposes no note read since its archive. A live
/// note is refused here, so no read of a live note is recorded.
pub fn archived_view(act: &Act, args: NoteNamed) -> Result<Answer, Refusal> {
    if act.note(args.note).is_ok() {
        return Err(by_rule(&format!("the note is not archived: read it with {}", verbs::BRIEF_VIEW)));
    }
    let note = act.archived_note(args.note).ok_or_else(no_such_note)?;
    let mut answer = view_of(act, note, Some(Status::Archived))?;
    answer.logged_from = vec![note_key(args.note)];
    Ok(answer)
}

// Resolve each claim once through this reader's view, including misses. Different
// citations of the same claim can have different recorded versions.
fn claims_now(
    act: &Act,
    cache: &mut HashMap<(Id, Id), Option<(ClaimBody, Id)>>,
    stored: &CitationRow,
    anchor_mapped: bool,
) -> Option<CitedClaimNow> {
    let mut active = true;
    let mut source_moved = false;
    for (claim, cited_at) in stored.claims.iter().zip(&stored.cited_at) {
        let pair = (claim.subject, claim.claim);
        let cached = cache.entry(pair).or_insert_with(|| {
            let key = claim_key(EntityId(claim.subject), ClaimId(claim.claim));
            let row = act.core.memory().read_row(act.view, &key)?;
            Some((row.read::<ClaimBody>()?, row.version()))
        });
        let (body, version) = cached.as_ref()?;
        active &= body.believed_at(act.cx.at);
        source_moved |= version != cited_at;
    }
    Some(CitedClaimNow {
        active,
        // Memory records belief and approval, not claim sureness (NOTE-N10).
        confidence: None,
        source_moved,
        anchor_mapped,
    })
}

fn view_of(act: &Act, note: Note, status: Option<Status>) -> Result<Answer, Refusal> {
    let head = DocumentId::head(EntityId(note.id));
    let at = act.core.memory().read_at(act.view, head, None);
    let mut claims = HashMap::new();
    let prefix = hangs_on(kinds::CITATION, note.id, "/cite/");
    let rows = act.view.scan(&kinds::CITATION, &prefix.key);
    let citations = rows
        .into_iter()
        .filter_map(|(key, row)| {
            let stored = row.read_in_form::<CitationRow>().ok()?;
            let suffix = note_and_part(&key)?.1.strip_prefix(b"/cite/")?;
            let citation = super::note::id_of_hex(std::str::from_utf8(suffix).ok()?)?;
            let span = at.as_ref().and_then(|read| {
                let from = u32::try_from(read.offset(&stored.from)?).ok()?;
                let to = u32::try_from(read.offset(&stored.to)?).ok()?;
                Some((from, to))
            });
            let shown = citation_shown(claims_now(act, &mut claims, &stored, span.is_some()));
            Some(CitationView {
                citation,
                span: span.filter(|_| !shown.hidden),
                hidden: shown.hidden,
                stale: shown.stale,
                drifted: shown.drifted,
                confidence: shown
                    .confidence
                    .map(|sure| (sure.clamp(0.0, 1.0) * 1000.0) as u16),
                claims: if shown.hidden {
                    Vec::new()
                } else {
                    stored.claims
                },
            })
        })
        .collect();
    let (text, version) = match (at, status) {
        (Some(read), _) => (read.text, Some(read.version)),
        (None, Some(_)) => {
            let text = act
                .core
                .memory()
                .read_archived_document(act.view, EntityId(note.id))
                .ok_or_else(no_such_note)?;
            (text, None)
        }
        (None, None) => (act.text_of(note.id)?, None),
    };
    let (seal_status, approval) = act.seal_info(note.id);
    let carry = super::carry_fields::for_author(act, &note, seal_status == Status::Sealed)?;
    // Both live and archived reads already exclude other readers of writer-only notes.
    let writer_only = carry
        .as_ref()
        .is_some_and(|c| c.in_force.level == Level::WriterOnly);
    let status = status.unwrap_or(seal_status);
    let seen = NoteSeen {
        pin: version.as_ref().and_then(|version| version.pin()),
        version: version.clone(),
        ..act.with_edited(note.seen(status, approval, writer_only))
    };
    read(&crate::forms::RelayBriefView {
        relay: super::relay::evidence(act, seen.note),
        carry,
        view: BriefView {
            note: seen,
            text,
            version,
            citations,
        },
        row_version: Some(note.row.version()),
    })
}

impl Act<'_> {
    /// Leaves the ONE record of this open of `note` where the log is on (`notes.locked_access_log`,
    /// at the note's own row, else at the vault): a locked note, opened by another than its writer.
    /// Every other open leaves none. No body writes in a read: the record is the Gate's own row of
    /// a recorded read, which this one calls. Where the log is on and the record cannot be left,
    /// the open is refused: no text is given past a log that is on.
    fn record_locked_access(&self, note: &Note, reason: String) -> Result<(), Refusal> {
        if !self.try_opens_anothers_lock(note)? {
            return Ok(());
        }
        // A parallel reader cannot resolve a note's logging policy or leave a record.
        // It must withhold the locked note rather than assume logging is off.
        let set = self.core.setting_at_row(
            &keys::LOCKED_ACCESS_LOG,
            &note.row.kind,
            &note_key(note.id),
            None,
        );
        match set {
            Err(e) if e.word == core_pack_api::words::NO_SETTING_AT_ROW => return Err(e),
            Ok(on) if on.as_bool() == Some(true) => {}
            _ => return Ok(()),
        }
        let asked = DiaryReadArgs {
            note: note.id,
            reason,
        };
        let args = postcard::to_allocvec(&asked)
            .expect("an id and a line of text are plain data");
        let input = ActInput {
            args,
            ..ActInput::default()
        }
        .encode();
        match self.core.call_verb(&verbs::LOCKED_ACCESS_RECORD, &input) {
            // An act that runs again finds the record of its first run: one open, one record.
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(()),
            InnerCall::Refused(refusal) => Err(refusal),
            InnerCall::Held(_) => Err(by_rule("the record of this open waits for a yes")),
        }
    }

    /// The moment from which an older version's `notes.review.next` row counts as a read of `note`
    /// by another than its writer: the note's seal, where it is locked and the Dreamer may read it.
    fn try_review_handed_from(&self, note: &Note) -> Result<Option<Moment>, Refusal> {
        let reviewed = match self.try_defaults_of(note)?.extraction {
            Extraction::Allowed | Extraction::AfterSeal => self.try_writer_only(note)?,
            Extraction::PrivateOnly | Extraction::Disabled => false,
        };
        let seal = self
            .view
            .get(&hangs_on(kinds::SEAL, note.id, "/seal"))
            .filter(|_| reviewed);
        Ok(seal.map(|seal| seal.stamp.when))
    }

    /// The clear-reads write leaves legacy records alone if their scope is unknown.
    pub(super) fn review_handed_from(&self, note: &Note) -> Option<Moment> {
        self.try_review_handed_from(note).unwrap_or(None)
    }

    /// Keys in `notes.read_record` that the writer cleared for `note` when a row could not be
    /// deleted outright (a cross-place open or an older version's shared `notes.review.next` row).
    pub(super) fn cleared_read_keys(&self, note: Id) -> std::collections::BTreeSet<Vec<u8>> {
        self.view
            .get(&hangs_on(kinds::READS_CLEARED, note, "/reads_cleared"))
            .and_then(|row| row.read_in_form::<ClearedReadsRow>().ok())
            .map(|row| row.keys.into_iter().collect())
            .unwrap_or_default()
    }
}

/// `notes.diary.read`: one note, whole, of whoever wrote it, where this act's view gives its row; a locked note's row
/// is given to its writer and to the vault's Owner alone. The Owner is refused nothing and owes no reason (NOTE-I4).
/// A record of it is left only where `notes.locked_access_log` is on ([`Act::record_locked_access`]).
pub fn diary_read(act: &Act, args: DiaryReadArgs) -> Result<Answer, Refusal> {
    let note = act.note_whoever_wrote_it(args.note)?;
    let text = act.text_of(note.id)?;
    act.record_locked_access(&note, diary_read_reason(&args.reason))?;
    let (status, approval) = act.seal_info(note.id);
    let writer_only = act.try_writer_only(&note)?;
    let mut note = note.seen(status, approval, writer_only);
    act.read_head(&mut note);
    read(&DiaryRead { note, text })
}

/// `notes.locked_access.record`: the Gate leaves the row of it, in its own commit. It answers this
/// pack's own body and nobody else, so no caller makes up a record of an open; it reads no row and
/// gives nothing of the note.
pub fn locked_access_record(act: &Act, args: DiaryReadArgs) -> Result<Answer, Refusal> {
    if act.core.calling_pack().as_ref() != Some(&crate::PACK) {
        return Err(super::no_such_entry(&verbs::LOCKED_ACCESS_RECORD));
    }
    let note = act.note_whoever_wrote_it(args.note)?;
    let mut answer = read(&NoteNamed { note: note.id })?;
    answer.logged_from = vec![note_key(note.id)];
    Ok(answer)
}

/// What one row of `notes.read_record` tells the writer of `note`: who opened it, when, with which reason. A review's
/// own row, from before the record was a Setting's, names no note: it counts as a read of a locked note by another from
/// `handed_from` on, the note's seal, the first moment `notes.review.next` handed its text to anyone but its writer.
pub(crate) fn record_for_the_writer(note: Id, writer: Id, handed_from: Option<Moment>, row: &Row) -> Option<ReadRecord> {
    let logged = ReadLogged::read(row)?;
    let (reader, at) = (logged.actor.id, logged.at);
    if logged.verb == verbs::REVIEW_NEXT {
        let handed = handed_from.is_some_and(|from| at >= from) && reader != writer;
        let reason = verbs::REVIEW_NEXT.as_str().to_owned();
        return handed.then_some(ReadRecord { note, reader, at, reason });
    }
    let (_, reason, _) = recorded_read(row).filter(|(read_note, ..)| *read_note == note)?;
    let reason = diary_read_reason(&reason?);
    Some(ReadRecord { note, reader, at, reason })
}

/// `notes.diary.reads`: the recorded opens of one locked note, for its writer: who opened it, when, with which reason.
/// None is added while `notes.locked_access_log` is off, and what was recorded before stays until cleared.
pub fn diary_reads(act: &Act, args: NoteNamed) -> Result<Answer, Refusal> {
    let note = act.note(args.note)?;
    let writer = note.row.stamp.who;
    if writer != act.cx.actor.id {
        return Err(no_such_note());
    }
    // COST: one scan of every recorded read of the vault per call. The Gate keys a logged row by the act, so no
    // prefix names the note: need NOTE-N5 asks for the row keyed under the note it is a read of.
    let handed_from = act.try_review_handed_from(&note)?;
    let cleared = act.cleared_read_keys(note.id);
    let rows = read_records_for_note(act.view, note.id).into_iter();
    let mut records: Vec<ReadRecord> = rows
        .filter(|(key, _)| !cleared.contains(key))
        .filter_map(|(_, row)| record_for_the_writer(note.id, writer, handed_from, &row))
        .collect();
    records.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.reader.cmp(&b.reader)));
    read(&records)
}

/// `notes.review.next`: for the Dreamer. A note whose extraction in force keeps the Dreamer out is not read; a
/// scratch line of a sealed pad is blank and a keep line is always named; a note reviewed at its text is not given again.
/// A locked note is handed to anyone but its writer only after its seal, and that is an open of it: where the log is on
/// (`notes.locked_access_log`) it is handed out with its record, named by this verb, or not at all.
pub fn review_next(act: &Act, args: ReviewNextArgs) -> Result<Answer, Refusal> {
    let filter = Filter { kinds: ROW_KINDS.to_vec(), inside: Some(act.cx.place), written: Window::ALWAYS };
    let cap = act.setting_int(&keys::NOTE_MAX_BYTES).and_then(|cap| usize::try_from(cap).ok());
    let mut notes: Vec<Note> = act.core
        .memory()
        .read_rows(act.view, &TABLE_ENTITY, &filter, 0)
        .into_iter()
        .filter_map(|seen| act.note_from(&seen.key, seen.row))
        .collect();
    notes.sort_by(|a, b| a.row.stamp.when.cmp(&b.row.stamp.when).then_with(|| a.id.cmp(&b.id)));
    let mut next = Vec::new();
    for note in notes {
        if args.count.is_some_and(|count| next.len() >= count as usize) {
            break;
        }
        let sealed = act.sealed(note.id);
        if !sealed && act.try_opens_anothers_lock(&note)? {
            continue;
        }
        let extraction = act.try_defaults_of(&note)?.extraction;
        if matches!(extraction, Extraction::Never | Extraction::PrivateOnly)
            || (extraction == Extraction::AfterSeal && !sealed)
        {
            continue;
        }
        let head = DocumentId::head(EntityId(note.id));
        let Some(doc) = act.core.memory().read_at(act.view, head, None) else {
            continue;
        };
        let Some(read) = dreamer_note_text(&doc.text, extraction, sealed, note.is_pad()) else {
            continue;
        };
        let text_read = text_read_of(&read);
        let reviewed = act
            .view
            .get(&hangs_on(kinds::REVIEW, note.id, "/review"))
            .and_then(|row| row.read_in_form::<ReviewRow>().ok());
        if reviewed.is_some_and(|review| review.text_read == text_read) {
            continue;
        }
        let review_verb = verbs::REVIEW_NEXT.as_str().to_owned();
        if let Err(r) = act.record_locked_access(&note, review_verb) {
            if r.word == core_pack_api::words::NO_SETTING_AT_ROW {
                return Err(r);
            }
            continue;
        }
        let mode = match read.mode {
            DreamerReadMode::Allowed => ReadMode::Allowed,
            DreamerReadMode::Sealed => ReadMode::Sealed,
            DreamerReadMode::SealedPad => ReadMode::SealedPad,
        };
        let parts = match cap {
            Some(cap) => note_parts(&read.text, cap)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            None => vec![read.text],
        };
        next.push(NoteForReview {
            note: note.id,
            kind: note.kind().to_owned(),
            title: note.body.label,
            mode,
            parts,
            keep: read
                .keep
                .iter()
                .map(|range| (range.start as u64, range.end as u64))
                .collect(),
            text_read,
            key: note_key(note.id),
            pin: doc.version.pin(),
            version: Some(doc.version),
            row_version: Some(note.row.version()),
        });
    }
    read(&next)
}
