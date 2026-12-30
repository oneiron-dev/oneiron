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
use crate::forms::{BriefView, CitationView, DiaryRead, DiaryReadArgs, FindArgs, ListArgs, ListOrder, NoteForReview, NoteFound, NoteNamed, NoteSeen, ReadMode, ReadRecord, ReviewNextArgs, Status};
use crate::leans_on::START_BOOKKEEPING_TAGS;
use crate::note_kinds::{Extraction, Level};
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::{ClaimBody, ClaimId, EntityId, Filter, Newest, Query, TABLE_ENTITY, claim_key};
use core_pack_api::rows::scope::{Axis, Moment, Place, Window};
use core_pack_api::rows::store::{Row, RowIndex, View};
use core_pack_api::{ActInput, Answer, InnerCall, ReadLogged};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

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

fn cut<T>(mut rows: Vec<T>, count: Option<u32>) -> Vec<T> {
    if let Some(count) = count {
        rows.truncate(count as usize);
    }
    rows
}

impl Act<'_> {
    /// Row hole-list-by-edit: `seen` with the moment of its newest version (the newest row of its text, never before
    /// its own row's moment) and (row turn-names-plan) who stamped it: one scan of the note's document rows, no fold.
    fn with_edited(&self, mut seen: NoteSeen) -> NoteSeen {
        if let Some((at, who)) = self.core.memory().document_edited(self.view, EntityId(seen.note))
        {
            if at >= seen.edited {
                (seen.edited, seen.editor) = (at, who);
            }
        }
        seen
    }

    /// `seen` with the version its text stands at now and that version's one pin: uses the fold-free
    /// `head_edited` door instead of folding document text and discarding it.
    fn with_version(&self, mut seen: NoteSeen) -> NoteSeen {
        let (version, _) = self.core.memory().head_edited(self.view, EntityId(seen.note));
        seen.pin = version.as_ref().and_then(|version| version.pin());
        seen.version = version;
        seen
    }

    /// `seen` as [`Self::with_edited`] and then [`Self::with_version`] give it, by ONE read of its head (q111 of row
    /// m3-notes-reads-flat-in-old-vault: a note a list or a find gives costs one read of its document, not two).
    fn with_edited_and_version(&self, mut seen: NoteSeen) -> NoteSeen {
        let (version, edited) = self.core.memory().head_edited(self.view, EntityId(seen.note));
        if let Some((at, who)) = edited {
            if at >= seen.edited {
                (seen.edited, seen.editor) = (at, who);
            }
        }
        seen.pin = version.as_ref().and_then(|version| version.pin());
        seen.version = version;
        seen
    }
}

/// Whether a list that asks for `asked` gives a note of these `tags`: a note with that tag, or any where none is
/// asked for. A note the Engine keeps of its own starts is given only where the tag asked for is one of theirs.
fn tags_are_listed(tags: &[String], asked: Option<&str>) -> bool {
    let of_the_starts = |tag: &str| START_BOOKKEEPING_TAGS.contains(&tag);
    match asked {
        Some(asked) if !tags.iter().any(|tag| tag == asked) => false,
        Some(asked) if of_the_starts(asked) => true,
        _ => !tags.iter().any(|tag| of_the_starts(tag)),
    }
}

/// `notes.list`: newest first by first version or (`order: edited`) by newest version.
/// The notes the Engine keeps of its own starts are left out before the cut at `count`,
/// unless `tag` asks for them.
/// Without `since` or `about`, a list of one indexed tag walks that tag alone, even without
/// a count. A bounded untagged list walks the order of the kind or of the whole place.
/// With `since` alone, the walk stops at the first note edited before that moment.
/// The answer of `project.read_parent_chain`: `ParentChain { ancestors: Vec<(distance, Place)> }`.
#[derive(serde::Deserialize)]
struct ParentChainRead {
    ancestors: Vec<(u32, Place)>,
}

fn ancestor_project_places(act: &Act) -> Vec<Place> {
    let Axis::One(project) = act.cx.place.project else {
        return Vec::new();
    };
    let frame = ActInput {
        args: postcard::to_allocvec(&project).expect("an id encodes"),
        ..ActInput::default()
    };
    match act.core.call_verb(&crate::leans_on::PROJECT_READ_PARENT_CHAIN, &frame.encode()) {
        InnerCall::Done(output) => postcard::from_bytes::<ParentChainRead>(&output)
            .map(|chain| chain.ancestors.into_iter().map(|(_, place)| place).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The count a list is cut at (good defaults B9): the one asked for, never past `notes.list.count_max`; none asked,
/// `notes.list.count_default`, or the most where `since` bounds the list by time already. Never `None`: no one call
/// reads and answers every note of a vault.
fn bounded_count(act: &Act, args: &ListArgs) -> u32 {
    let most = act.setting_count(&keys::LIST_COUNT_MAX);
    let asked = match (args.count, args.since) {
        (Some(count), _) => count as usize,
        (None, Some(_)) => most,
        (None, None) => act.setting_count(&keys::LIST_COUNT_DEFAULT),
    };
    u32::try_from(asked.min(most)).unwrap_or(u32::MAX)
}

pub fn list(act: &Act, args: ListArgs) -> Result<Answer, Refusal> {
    let bounded = bounded_count(act, &args);
    let order = args.order.unwrap_or_default();
    // The chain of projects above the call's place, read once (an inner call) where the list reaches above it.
    let ancestors = args.include_above.then(|| ancestor_project_places(act));
    // Memory's order is filed again for a restored or arrived note at the tick after its commit: a list with a count
    // or of one indexed tag walks the order (including with `include_above`, which walks the world order and passes
    // over entries of other places). A list with neither reads its place's notes, which the store's index by kind gives
    // (`core_memory::read::ENTITY_BY_KIND`).
    let walked = args.about.is_none()
        && args.tag.as_deref().is_none_or(tag_is_a_facet)
        && (args.count.is_some() || args.tag.is_some());
    let by_order = match (&ancestors, args.since) {
        // Job oneiron-engine-perf-build-opus-20261229: a list that reaches above its place walks the order of the whole
        // world, passing over the entries of other places, instead of reading and judging every note of the world.
        (Some(ancestors), None) if walked => {
            listed_in_order(act, &args, order, bounded as usize, Some(ancestors))?
        }
        (Some(_), _) => None,
        (None, Some(since)) if args.tag.is_none() && args.about.is_none() => {
            listed_since(act, &args, since, Some(bounded as usize))?
        }
        // A list with a count (B9: never past `notes.list.count_max`) walks the order to its cut: the notes of the
        // caller's two facets merged, read one by one until no later one can be in.
        (None, None) if walked => {
            match listed_in_order(act, &args, order, bounded as usize, None)? {
                Some(seen) => Some(seen),
                None => listed_by_order(act, &args, order, Some(bounded as usize))?,
            }
        }
        // A list of what is about one thing reads the notes that name it (job oneiron-engine-perf-build-opus-20261229).
        (None, None) => match args.about {
            Some(about) => listed_about(act, &args, order, about)?,
            None => None,
        },
        _ => None,
    };
    let mut seen: Vec<NoteSeen> = match by_order {
        Some(seen) => seen,
        None if args.include_above => {
            let ancestors = ancestors.unwrap_or_default();
            let kinds = if args.exclude_writer_only == Some(true) {
                vec![kinds::NOTE]
            } else {
                ROW_KINDS.to_vec()
            };
            let filter = Filter {
                kinds,
                inside: Some(Place::whole_world(act.cx.place.world)),
                written: Window::ALWAYS,
            };
            let notes = act.core
                .memory()
                .read_rows(act.view, &TABLE_ENTITY, &filter, 0)
                .into_iter()
                .filter_map(|seen| act.note_at_or_above(&seen.key, seen.row, &ancestors));
            noted(act, &args, notes, order)?
        }
        None => {
            let kinds = if args.exclude_writer_only == Some(true) {
                vec![kinds::NOTE]
            } else {
                ROW_KINDS.to_vec()
            };
            let filter = Filter { kinds, inside: Some(act.cx.place), written: Window::ALWAYS };
            let notes = act.core
                .memory()
                .read_rows(act.view, &TABLE_ENTITY, &filter, 0)
                .into_iter()
                .filter_map(|seen| act.note_from(&seen.key, seen.row));
            noted(act, &args, notes, order)?
        }
    };
    sort_listed(&mut seen, order);
    let both = order == ListOrder::Written && args.since.is_none();
    // B9: the cut is never past the bound, and only the notes it keeps have their heads read.
    let seen: Vec<NoteSeen> = cut(seen, Some(bounded)).into_iter().map(|seen| if both { act.with_edited_and_version(seen) } else { act.with_version(seen) }).collect();
    read(&seen)
}

/// The notes of `notes` this list gives, as seen (the moment of the newest version only where the order needs it
/// before the cut).
fn noted(
    act: &Act,
    args: &ListArgs,
    notes: impl Iterator<Item = Note>,
    order: ListOrder,
) -> Result<Vec<NoteSeen>, Refusal> {
    notes
        .filter_map(|note| noted_one(act, args, note, order).transpose())
        .collect()
}

/// One note of [`noted`]: given by this list, as seen, or `None`.
fn noted_one(
    act: &Act,
    args: &ListArgs,
    note: Note,
    order: ListOrder,
) -> Result<Option<NoteSeen>, Refusal> {
    noted_one_with_edited(act, args, note, order, None)
}

/// [`noted_one`] reusing an already-fetched `document_edited` result when `pre_edited` is `Some`.
fn noted_one_with_edited(
    act: &Act,
    args: &ListArgs,
    note: Note,
    order: ListOrder,
    pre_edited: Option<Option<(Moment, Id)>>,
) -> Result<Option<NoteSeen>, Refusal> {
    // The kind first: it is the note's own field, and the reader's cut reads the kind's defaults.
    if args.kind.as_deref().is_some_and(|kind| note.kind() != kind) {
        return Ok(None);
    }
    let level = act.try_level_of(&note)?;
    if (args.exclude_writer_only == Some(true) && level == Level::WriterOnly)
        || !act.level_admits_reader(level, &note, args.kind.as_deref())
        || !tags_are_listed(&note.tags(), args.tag.as_deref())
        || args.about.is_some_and(|about| !note.about().contains(&about))
    {
        return Ok(None);
    }
    let (status, approval) = act.seal_info(note.id);
    if args.approved_only && approval.is_none() {
        return Ok(None);
    }
    let mut seen = note.seen(status, approval, level == Level::WriterOnly);
    if order == ListOrder::Edited || args.since.is_some() {
        match pre_edited {
            Some(Some((at, who))) => {
                if at >= seen.edited {
                    (seen.edited, seen.editor) = (at, who);
                }
            }
            Some(None) => {}
            None => seen = act.with_edited(seen),
        }
    }
    Ok(args.since.is_none_or(|since| seen.edited >= since).then_some(seen))
}

/// The notes inside the call's place whose `about` names `about`, as [`noted`] gives them (before the list's sort and
/// cut), read from Memory's index of the entities by what they are about (`MemoryCalls::read_entities_about`): filtered
/// to this pack's note kinds inside the call's place before visibility judgement and served-row recording, and checked
/// identically to `read_rows`. `None`: the view keeps no such index, and the list reads every note of its place.
fn listed_about(
    act: &Act,
    args: &ListArgs,
    order: ListOrder,
    about: Id,
) -> Result<Option<Vec<NoteSeen>>, Refusal> {
    let kinds = if args.exclude_writer_only == Some(true) {
        vec![kinds::NOTE]
    } else {
        ROW_KINDS.to_vec()
    };
    let filter = Filter {
        kinds,
        inside: Some(act.cx.place),
        written: Window::ALWAYS,
    };
    let Some(rows) = act.core.memory().read_entities_about(act.view, about, &filter, 0) else {
        return Ok(None);
    };
    let notes = rows
        .into_iter()
        .filter_map(|seen| act.note_from(&seen.key, seen.row));
    Ok(Some(noted(act, args, notes, order)?))
}

/// One facet's walk of Memory's order for [`listed_in_order`]: its next entries, and where its next page starts.
struct FacetWalk {
    at: Newest,
    after: Option<Vec<u8>>,
    page: std::collections::VecDeque<core_pack_api::rows::memory::NewestEntry>,
    ended: bool,
}

/// How many entries one facet's page of [`listed_in_order`] asks for.
const WALK_PAGE: usize = 64;

/// The facets of Memory's order a list walks: its tag's, else its kind's, else (job
/// oneiron-engine-perf-build-opus-20261229) the two that hold every note this caller may be listed: every public note
/// (`notes.note`, the facet of its row kind) and the caller's own notes for their writer alone (`notes.private_note`
/// filed by writer: such a note is listed to its writer only, [`Act::try_level_of`]), instead of the facet of every entity
/// row of the place, which holds the other writers' locked notes, the tasks, the people and the projects too.
fn walked_facets(act: &Act, args: &ListArgs) -> Vec<String> {
    match (args.tag.as_deref(), args.kind.as_deref()) {
        (Some(tag), _) => vec![format!("\u{2}{tag}")],
        (None, Some(kind)) => vec![kind.to_string()],
        (None, None) if args.exclude_writer_only == Some(true) => {
            vec![format!("\u{1}{}", kinds::NOTE)]
        }
        (None, None) => vec![
            format!("\u{1}{}", kinds::NOTE),
            format!("\u{3}{}\u{3}{}", kinds::PRIVATE_NOTE, act.cx.actor.id.to_hex()),
        ],
    }
}

/// The moment an entry stands at in the order, from its position (`u64::MAX - moment`, big-endian, first).
fn moment_of_position(position: &[u8]) -> Option<Moment> {
    let bytes: [u8; 8] = position.get(..8)?.try_into().ok()?;
    Some(Moment(u64::MAX - u64::from_be_bytes(bytes)))
}

/// The notes a bounded list gives (before its sort and cut), read from Memory's order by positions (job
/// oneiron-engine-perf-build-opus-20261229): the facets of [`walked_facets`] merged into the one order of the place,
/// newest first, each note judged as [`noted`] judges it, until the list holds `count` notes and the next entry stands
/// before the `count`-th newest of them. Every later note stands no later in the order, and the moment a list sorts by
/// is never past a note's moment in the order (the newest version a reader is given is one of the document's rows,
/// else the note's own row): so the sort and cut of these give the same notes as the sort and cut of every note. With
/// `above` (the projects over the call's place), the walk is of the whole world, an entry at no place
/// `place_at_or_above` reaches passed over before its row is read. `None`: Memory gives no positions.
fn listed_in_order(
    act: &Act,
    args: &ListArgs,
    order: ListOrder,
    count: usize,
    above: Option<&[Place]>,
) -> Result<Option<Vec<NoteSeen>>, Refusal> {
    if count == 0 {
        return Ok(Some(Vec::new()));
    }
    let edited = order == ListOrder::Edited;
    let place = if above.is_some() { Place::whole_world(act.cx.place.world) } else { act.cx.place };
    let place_admits = |at: &Place| above.is_none_or(|ancestors| crate::note_lifecycle::place_at_or_above(&act.cx.place, at, ancestors));
    let mut walks: Vec<FacetWalk> = walked_facets(act, args)
        .into_iter()
        .map(|facet| FacetWalk { at: Newest { place, facet, edited }, after: None, page: Default::default(), ended: false })
        .collect();
    let mut seen: Vec<NoteSeen> = Vec::new();
    let mut taken: std::collections::BTreeSet<Id> = std::collections::BTreeSet::new();
    let moment_of = |seen: &NoteSeen| if edited { seen.edited } else { seen.written };
    let mut top_moments: BinaryHeap<Reverse<Moment>> = BinaryHeap::with_capacity(count.min(1024));
    loop {
        for walk in walks.iter_mut().filter(|walk| walk.page.is_empty() && !walk.ended) {
            let Some((page, next)) = act.core.memory().newest_entries(
                act.view,
                &walk.at,
                walk.after.as_deref(),
                WALK_PAGE,
                &place_admits,
            ) else {
                return Ok(None);
            };
            walk.page.extend(page);
            match next {
                Some(next) => walk.after = Some(next),
                None => walk.ended = true,
            }
        }
        let Some(walk) = walks.iter_mut().filter(|walk| !walk.page.is_empty()).min_by(|a, b| a.page[0].position.cmp(&b.page[0].position)) else {
            if walks.iter().all(|walk| walk.ended) {
                break;
            }
            continue;
        };
        if count > 0 && top_moments.len() >= count {
            let last_in = top_moments.peek().expect("non-empty top_moments").0;
            if moment_of_position(&walk.page[0].position).is_some_and(|next| next < last_in) {
                break;
            }
        }
        let Some(entry) = walk.page.pop_front() else { continue };
        let row = entry.seen;
        let note = match above {
            Some(ancestors) => act.note_at_or_above(&row.key, row.row, ancestors),
            None => act.note_from(&row.key, row.row),
        };
        let Some(note) = note.filter(|note| taken.insert(note.id)) else { continue };
        if let Some(listed) = noted_one(act, args, note, order)? {
            if count > 0 {
                let m = moment_of(&listed);
                if top_moments.len() < count {
                    top_moments.push(Reverse(m));
                } else if let Some(mut smallest) = top_moments.peek_mut()
                    && m > smallest.0
                {
                    *smallest = Reverse(m);
                }
            }
            seen.push(listed);
        }
    }
    Ok(Some(seen))
}

fn sort_listed(seen: &mut [NoteSeen], order: ListOrder) {
    match order {
        ListOrder::Written => seen.sort_by(|a, b| b.written.cmp(&a.written).then_with(|| a.note.cmp(&b.note))),
        ListOrder::Edited => seen.sort_by(|a, b| b.edited.cmp(&a.edited).then_with(|| b.written.cmp(&a.written)).then_with(|| a.note.cmp(&b.note))),
    }
}

/// Whether Memory's order files the notes of `tag` under a facet of their own (row m3-notes-reads-flat-in-old-vault):
/// a tag as a note keeps it, one line with no NUL.
fn tag_is_a_facet(tag: &str) -> bool {
    !tag.is_empty() && !tag.contains(['\n', '\r', '\0'])
}

/// Read up to `count` visible notes, or exhaust the facet when unbounded. Memory includes
/// writer-only notes in the order but reads them back through the caller's view. `None`
/// means Memory keeps no order, so the caller must read the table instead.
fn listed_by_order(
    act: &Act,
    args: &ListArgs,
    order: ListOrder,
    count: Option<usize>,
) -> Result<Option<Vec<NoteSeen>>, Refusal> {
    let facet = match args.tag.as_deref() {
        Some(tag) => format!("\u{2}{tag}"),
        None => args.kind.clone().unwrap_or_default(),
    };
    let at = Newest { place: act.cx.place, facet, edited: order == ListOrder::Edited };
    let page = count.unwrap_or(64).clamp(1, 64);
    let mut seen: Vec<NoteSeen> = Vec::new();
    let mut after: Option<Vec<u8>> = None;
    while count.is_none_or(|limit| seen.len() < limit) {
        let Some((rows, next)) = act.core.memory().newest(act.view, &at, after.as_deref(), page)
        else {
            return Ok(None);
        };
        let notes = rows.into_iter().filter_map(|row| act.note_from(&row.key, row.row));
        seen.extend(noted(act, args, notes, order)?);
        match next {
            Some(next) => after = Some(next),
            None => break,
        }
    }
    Ok(Some(seen))
}

/// Row t29-turn-end-notes-since-start: the notes of the list whose newest version was stamped at or after `since`,
/// read from Memory's order of the place's notes by newest version (of each kind of note row), newest first, up to
/// and with the first note older than `since`: every note after it is older too. `None` where this Memory keeps no
/// order.
/// A list in the order of the newest version (`order: edited`) stops each row kind's walk at `count` notes of it (B9):
/// the cut keeps the `count` newest of all kinds, and those are among the `count` newest of each kind. A list in the
/// order of first versions walks every note since, as the cut by first version needs.
fn listed_since(
    act: &Act,
    args: &ListArgs,
    since: Moment,
    count: Option<usize>,
) -> Result<Option<Vec<NoteSeen>>, Refusal> {
    let enough = count.filter(|_| args.order.unwrap_or_default() == ListOrder::Edited);
    let mut seen: Vec<NoteSeen> = Vec::new();
    let mut taken: HashSet<Id> = HashSet::new();
    for row_kind in ROW_KINDS {
        if args.exclude_writer_only == Some(true) && row_kind == kinds::PRIVATE_NOTE {
            continue;
        }
        let at = Newest { place: act.cx.place, facet: format!("\u{1}{row_kind}"), edited: true };
        let mut after: Option<Vec<u8>> = None;
        let before = seen.len();
        'pages: loop {
            if enough.is_some_and(|enough| seen.len() - before >= enough) {
                break 'pages;
            }
            let Some((rows, next)) = act.core.memory().newest(act.view, &at, after.as_deref(), 16)
            else {
                return Ok(None);
            };
            for row in rows {
                let Some(note) = act.note_from(&row.key, row.row) else { continue };
                // Its moment in the order, whoever reads it: the first older than `since` ends the read.
                let edited = act.core.memory().document_edited(act.view, EntityId(note.id));
                let eff_edited =
                    edited.map_or(note.row.stamp.when, |(at, _)| at.max(note.row.stamp.when));
                if eff_edited < since {
                    break 'pages;
                }
                if taken.insert(note.id)
                    && let Some(listed) =
                        noted_one_with_edited(act, args, note, ListOrder::Edited, Some(edited))?
                {
                    seen.push(listed);
                }
            }
            match next {
                Some(next) => after = Some(next),
                None => break,
            }
        }
    }
    Ok(Some(seen))
}

/// `notes.find`: the core's plain search over the index rows the view gives, narrowed before any score; the body
/// keeps the hits that are notes inside the call's place and ranks only those: by score, then the newest first.
/// Row hole-list-index: a find cut at a count reads the search's hits best first and stops at the first hit that
/// scores below the count-th best note it kept (every hit after it scores no higher, so the answer is the one a read
/// of every hit gives): it reads the rows that decide the answer, not every hit's.
pub fn find(act: &Act, args: FindArgs) -> Result<Answer, Refusal> {
    // A note put for its writer alone has no entry in the shared index (the core writes none of a row only its
    // holders read): the body matches the words itself, over the notes of that kind the view gives this reader.
    let asked = words_of(&args.words);
    let mut held: Vec<NoteFound> = Vec::new();
    let mut matched: HashSet<&str> = HashSet::with_capacity(asked.len());
    let mut word_buf = String::new();
    for note in held_notes(act).into_iter().filter_map(|seen| act.note_from(&seen.key, seen.row)) {
        if asked.is_empty()
            || !act.for_this_reader(&note, args.kind.as_deref())?
            || args.kind.as_deref().is_some_and(|kind| note.kind() != kind)
        {
            continue;
        }
        matched.clear();
        match_words(&note.body.label, &asked, &mut matched, &mut word_buf);
        for tag in note.tags() {
            match_words(&tag, &asked, &mut matched, &mut word_buf);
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
        Some(count) if count > 0 => found_first(act, &args, count as usize, &held)?,
        _ => {
            let mut all = found_by_search(act, &args, 0)?;
            all.extend(held);
            all
        }
    };
    sort_found(&mut found);
    let found: Vec<NoteFound> = cut(found, args.count)
        .into_iter()
        .map(|found| as_given(act, &args.words, found))
        .collect();
    read(&found)
}

/// A found note as the answer gives it, once it made the cut: with the version its text stands at, as a list gives
/// it, and with its excerpt, for which its text is read: the version and the text by ONE read of its head.
fn as_given(act: &Act, words: &str, found: NoteFound) -> NoteFound {
    let mut note = act.with_edited(found.note);
    let head = DocumentId::head(EntityId(note.note));
    let read = act.core.memory().read_at(act.view, head, None);
    note.pin = read.as_ref().and_then(|read| read.version.pin());
    let (version, text) = read.map(|read| (read.version, read.text)).unzip();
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

/// The notes of every hit of the search that this find keeps (`limit` 0: every hit).
fn found_by_search(act: &Act, args: &FindArgs, limit: usize) -> Result<Vec<NoteFound>, Refusal> {
    let query = Query { words: Some(args.words.clone()), tables: vec![TABLE_ENTITY], limit, ..Query::default() };
    act.core
        .memory()
        .plain_search(act.view, &query)
        .into_iter()
        .filter_map(|found| found_note(act, args, found).transpose())
        .collect()
}

/// The found notes of a find cut at `count`, `held` among them: the hits are read best first, and the read stops at
/// the first hit that scores below the `count`-th best note kept so far (it and every hit after it would be cut).
/// Row hook-start-flat-with-notes: the search gives hits of one score the newest first, the order this find ranks
/// them in, so the read also stops once `count` notes of the search are kept: a hit after them, of the same score
/// or lower, ranks after `count` notes and is cut. A find reads the hits that make its cut, not every hit that ties
/// with the last of them (a word that stands in many notes of one length gave as many ties as notes).
fn found_first(
    act: &Act,
    args: &FindArgs,
    count: usize,
    held: &[NoteFound],
) -> Result<Vec<NoteFound>, Refusal> {
    let query = Query { words: Some(args.words.clone()), tables: vec![TABLE_ENTITY], ..Query::default() };
    let mut found: Vec<NoteFound> = held.to_vec();
    // The scores of the notes kept, best first.
    let mut scores: Vec<f32> = held.iter().map(|found| found.score).collect();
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

/// The writer-only notes inside the call's place that the view gives: from Memory's order of them by time where it
/// keeps one (row hole-list-index: the notes of that kind alone are read; row m3-notes-find-flat-in-old-vault: of
/// that kind, the ones this act's caller wrote, `core_memory::index::facet_of_writer`, the only ones a find keeps of
/// a note for its writer alone), else by a read of every note. Each row is still read back through the act's view,
/// so the holders term judges it as before.
fn held_notes(act: &Act) -> Vec<core_pack_api::rows::memory::Seen> {
    let at = Newest { place: act.cx.place, facet: format!("\u{3}{}\u{3}{}", kinds::PRIVATE_NOTE, act.cx.actor.id.to_hex()), edited: false };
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
    let note = act.with_edited_and_version(note.seen(status, approval, writer_only));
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
