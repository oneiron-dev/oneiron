//! What people and agents ask and suggest about a passage of a note, and where the note stands for a page that
//! watches it. The words of a request and of a suggestion stand in ONE row each, which goes with the note; every
//! other row written here holds ids and states alone.
//!
//! A change of a request or a suggestion writes the note's token in the same batch ([`Act::token_moved`]). Memory's
//! move expects every row it writes to stand as this act read it, so of two calls that settle the same thing at one
//! moment the second is refused, and a request is never answered after the archive or the seal that closed it.

use super::note::{Note, hangs_on, note_key};
use super::writes::{place_bytes, within_the_cap};
use super::{Act, by_rule, no_such_note, read, wrote};
use crate::collab_anchor::{
    StoredAnchor, canonicalize_version, capture_anchor, derive_context, require_complete_read, resolve_anchor,
};
use crate::forms::{
    AttachmentArgs, DocumentEdited, EditMode, EditRequestAnswerArgs, EditRequestApplyArgs, EditRequestArgs,
    EditRequestListArgs, EditRequestNamed, EditRequestSeen, EditRequestView, NoteAttachmentView, NoteHead, NoteNamed,
    NoteSuggestion, RequestPulse, RequestState, Status, SuggestArgs, SuggestionListArgs, SuggestionNamed,
    SuggestionPulse, SuggestionRejectArgs, SuggestionState, TextRange,
};
use crate::note_lifecycle::{EditAction, edit_action};
use crate::{keys, kinds, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::{DocumentId, DocumentRead, TextChange, Version};
use core_pack_api::rows::memory::{EntityId, Source, WriterClass, document_op_key};
use core_pack_api::rows::readers::Term;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeSet;

pub const MAX_INSERT_BYTES: usize = 65_536;
pub const MAX_INSTRUCTION_BYTES: usize = 8_192;
pub const MAX_REASON_BYTES: usize = 2_048;
pub const MAX_ANSWER_BYTES: usize = 8_192;
pub const MAX_ONCE_FOR_BYTES: usize = 256;
pub const MAX_OPEN_REQUESTS_PER_NOTE: u32 = 32;
/// The most characters `notes.edit_request.read` gives on each side of the passage.
const CONTEXT_CHARS: usize = 300;
/// The most suggestions, and the most requests, `notes.head.read` names.
const PULSES: usize = 64;

/// What makes a request one of its own: its note and place, who asked for whom, and their own word for it.
const EDIT_REQUEST: Purpose = Purpose::new("notes.edit_request");
/// What makes a delivery one of its own: its request.
const EDIT_DELIVERY: Purpose = Purpose::new("notes.edit_delivery");
/// What makes a suggestion one of its own: its note, its act.
const SUGGESTION: Purpose = Purpose::new("notes.suggestion");
/// The part of a note's token and of its witness, after the note's id.
const TOKEN: &str = "/collab_token";
pub(super) const WITNESS: &str = "/witness";
/// What a delivery row is for, as the pack that hears it asks.
const DELIVERS: &str = "notes.edit_request.deliver";

/// A request as it is stored. Its state is a word of its own, so a page can be told of it without its words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestRow {
    pub request: Id,
    pub note: Id,
    pub by: Id,
    pub for_whom: Id,
    pub addressed: Id,
    pub instruction: String,
    pub mode: EditMode,
    pub follows: Option<Id>,
    pub written: Moment,
    pub anchor: StoredAnchor,
    /// The token's `archived_gen` when it was asked: an open request of an earlier one is closed, also where who
    /// closed it was not given its row.
    pub asked_in_gen: u64,
    pub state: RequestState,
    pub settled_at: Option<Moment>,
    pub answer: Option<String>,
    pub suggestion: Option<Id>,
    pub applied_version: Option<Version>,
    pub applied_by: Option<Id>,
}

/// A suggestion as it is stored: `state` is never `Stale`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionRow {
    pub suggestion: Id,
    pub note: Id,
    pub by: Id,
    pub for_whom: Id,
    pub request: Option<Id>,
    pub written: Moment,
    pub anchor: StoredAnchor,
    pub insert: String,
    pub reason: Option<String>,
    pub state: SuggestionState,
    pub settled_by: Option<Id>,
    pub settled_at: Option<Moment>,
    pub accepted_version: Option<Version>,
    pub replaced_by: Option<Id>,
    pub reject_reason: Option<String>,
}

/// The note a request or a suggestion is on, and that alone; also the whole of a note's witness.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRow {
    pub note: Id,
}

/// A request on its way to its agent: ids alone, so the pack that hears it learns no word of the note.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryRow {
    pub contract: String,
    pub delivery_id: Id,
    pub request: Id,
    pub note: Id,
    pub sender: Id,
    pub recipient: Id,
}

/// What moved last among a note's requests and suggestions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenRow {
    pub revision: u64,
    /// How often the note's open requests were closed together: by an archive, a seal or an approval.
    pub archived_gen: u64,
    pub open_requests: u32,
    pub last_event_at: Moment,
    pub last_suggestion_id: Option<Id>,
    pub last_request_id: Option<Id>,
    pub last_edit_version: Option<Version>,
}

/// A row that hangs on a note under its own id, and is found by that id through an index row.
trait Hung: Serialize + DeserializeOwned {
    const KIND: Name;
    const INDEX: Name;
    const PREFIX: &'static str;
    fn id(&self) -> Id;
    fn note(&self) -> Id;
    fn anchor(&self) -> &StoredAnchor;
    /// The row as it stands beside the note's token.
    fn beside(self, _token: Option<&TokenRow>) -> Self {
        self
    }
}

impl Hung for RequestRow {
    const KIND: Name = kinds::EDIT_REQUEST;
    const INDEX: Name = kinds::EDIT_REQUEST_INDEX;
    const PREFIX: &'static str = "/request/";
    fn id(&self) -> Id {
        self.request
    }
    fn anchor(&self) -> &StoredAnchor {
        &self.anchor
    }
    fn beside(self, token: Option<&TokenRow>) -> RequestRow {
        let closed = self.state == RequestState::Open && token.is_some_and(|token| token.archived_gen != self.asked_in_gen);
        RequestRow { state: if closed { RequestState::Closed } else { self.state }, ..self }
    }
    fn note(&self) -> Id {
        self.note
    }
}

impl Hung for SuggestionRow {
    const KIND: Name = kinds::SUGGESTION;
    const INDEX: Name = kinds::SUGGESTION_INDEX;
    const PREFIX: &'static str = "/suggestion/";
    fn id(&self) -> Id {
        self.suggestion
    }
    fn anchor(&self) -> &StoredAnchor {
        &self.anchor
    }
    fn note(&self) -> Id {
        self.note
    }
}

fn not_allowed(why: &str) -> Refusal {
    Refusal::new(words::NOT_ALLOWED, why)
}

fn stale() -> Refusal {
    Refusal::new(words::SUGGESTION_STALE, "the words it is about changed since: nothing was written. Read the note and ask or suggest anew")
}

fn bounded(text: &str, most: usize, what: &str) -> Result<(), Refusal> {
    if text.len() > most {
        return Err(Refusal::new(words::TOO_LONG, format!("{what} has {} bytes; it holds at most {most}", text.len())));
    }
    Ok(())
}

fn said(text: &str, most: usize, what: &str) -> Result<(), Refusal> {
    if text.trim().is_empty() {
        return Err(by_rule(&format!("{what} is empty")));
    }
    bounded(text, most, what)
}

fn some_change(len: usize, insert: &str) -> Result<(), Refusal> {
    if len == 0 && insert.is_empty() {
        return Err(by_rule("the change takes nothing out and puts nothing in"));
    }
    bounded(insert, MAX_INSERT_BYTES, "the text to insert")
}

fn part_of<T: Hung>(id: Id) -> String {
    format!("{}{}", T::PREFIX, id.to_hex())
}

fn draft<T: Serialize>(key: RowKey, kind: Name, note: &Note, row: &T) -> Result<Draft, Refusal> {
    Draft::in_form(key, kind, note.row.place, row).map_err(|_| by_rule("the row does not encode"))
}

impl SuggestionRow {
    fn open(&self) -> Result<(), Refusal> {
        if self.state == SuggestionState::Open {
            return Ok(());
        }
        Err(Refusal::new(words::SUGGESTION_SETTLED, "the suggestion was settled before"))
    }

    fn settled(self, state: SuggestionState, act: &Act) -> SuggestionRow {
        SuggestionRow { state, settled_by: Some(act.cx.actor.id), settled_at: Some(act.cx.at), ..self }
    }

    /// The state a reader is told, and where the passage stands in the text as it is.
    fn as_read(&self, live: &DocumentRead) -> (SuggestionState, Option<TextRange>) {
        let now = resolve_anchor(live, &self.anchor);
        let gone = self.state == SuggestionState::Open && now.is_none();
        (if gone { SuggestionState::Stale } else { self.state }, now)
    }
}

impl RequestRow {
    fn open(&self) -> Result<(), Refusal> {
        if self.state == RequestState::Open {
            return Ok(());
        }
        Err(Refusal::new(words::REQUEST_SETTLED, "the request was settled before"))
    }

    fn settled(self, state: RequestState, act: &Act) -> RequestRow {
        RequestRow { state, settled_at: Some(act.cx.at), ..self }
    }

    fn seen(self, live: &DocumentRead) -> EditRequestSeen {
        EditRequestSeen {
            request: self.request,
            note: self.note,
            by: self.by,
            for_whom: self.for_whom,
            addressed: self.addressed,
            instruction: self.instruction,
            mode: self.mode,
            follows: self.follows,
            written: self.written,
            state: self.state,
            settled_at: self.settled_at,
            now: resolve_anchor(live, &self.anchor),
            at: self.anchor.at,
            before: self.anchor.before,
            answer: self.answer,
            suggestion: self.suggestion,
            applied_version: self.applied_version,
            applied_by: self.applied_by,
        }
    }
}

impl Act<'_> {
    /// A live note that the caller reads, and the one the caller acts for too. An archived one is named as archived
    /// only to a caller who could take it back.
    fn collab_note(&self, id: Id) -> Result<Note, Refusal> {
        let Ok(note) = self.note(id) else {
            return Err(self.archived_note(id).map_or_else(no_such_note, |_| {
                Refusal::new(words::ARCHIVED, format!("the note is archived: take it back with {} first", verbs::RESTORE))
            }));
        };
        if self.cx.for_whom != self.cx.actor {
            self.note_read_by(id, self.cx.for_whom.id)?;
        }
        Ok(note)
    }

    /// The Gate judges a power at the call's place: a change is made at the very place of its note.
    fn at_its_place(&self, note: &Note) -> Result<(), Refusal> {
        if note.row.place == self.cx.place {
            return Ok(());
        }
        Err(not_allowed("call it at the place the note itself stands at"))
    }

    fn unsealed(&self, note: &Note) -> Result<(), Refusal> {
        let (status, approval) = self.seal_info(note.id);
        if edit_action(status == Status::Sealed, approval.is_some()) == EditAction::InPlace {
            return Ok(());
        }
        Err(Refusal::new(words::SEALED, "the note is sealed: its text does not change, and nothing is asked or suggested of it"))
    }

    /// The whole text of a note as it stands, with the place of each character.
    fn live_head(&self, note: &Note) -> Result<DocumentRead, Refusal> {
        self.text_at(note, None)
    }

    fn text_at(&self, note: &Note, at: Option<&Version>) -> Result<DocumentRead, Refusal> {
        let document = DocumentId::head(EntityId(note.id));
        let text = self.core.memory().read_at(self.view, document, at).ok_or_else(no_such_note)?;
        require_complete_read(&text)?;
        Ok(text)
    }

    fn hung<T: Hung>(&self, note: &Note, id: Id) -> Option<T> {
        let row = self.view.get(&hangs_on(T::KIND, note.id, &part_of::<T>(id)))?;
        if row.place != note.row.place {
            return None;
        }
        let row = row.read_in_form::<T>().ok().filter(|row| row.id() == id && row.note() == note.id)?;
        Some(row.beside(self.token(note.id).as_ref()))
    }

    fn all<T: Hung>(&self, note: &Note) -> Vec<T> {
        let prefix = [note.id.to_stored().as_slice(), T::PREFIX.as_bytes()].concat();
        let token = self.token(note.id);
        self.view
            .scan(&T::KIND, &prefix)
            .into_iter()
            .filter(|(_, row)| row.place == note.row.place)
            .filter_map(|(_, row)| row.read_in_form::<T>().ok())
            .filter(|row| row.note() == note.id)
            .map(|row| row.beside(token.as_ref()))
            .collect()
    }

    /// A request or a suggestion by its id alone. The index names a note; the caller is told of it only when that
    /// note is one they read, so an id of a note out of reach answers as an id nobody gave out.
    fn standing<T: Hung>(&self, id: Id) -> Result<(Note, T), Refusal> {
        let index = self.view.get(&RowKey::by_id(T::INDEX, id)).ok_or_else(no_such_note)?;
        let named = index.read_in_form::<NoteRow>().map_err(|_| no_such_note())?;
        let note = self.collab_note(named.note)?;
        let row = self.hung::<T>(&note, id).filter(|_| index.place == note.row.place).ok_or_else(no_such_note)?;
        Ok((note, row))
    }

    /// The row holds a copy of its passage, so it is written from the note AND from each edit the passage came from:
    /// who is not given one of those edits is not given the copy, and an erase of the edit reaches it. The words a note
    /// was born with have no edit of their own; they are the note's.
    fn put_hung<T: Hung>(&self, note: &Note, row: &T) -> Result<Batch, Refusal> {
        let edits: BTreeSet<_> = row.anchor().runs.iter().map(|run| run.op).collect();
        let edits = edits.into_iter().map(|op| document_op_key(EntityId(note.id), op));
        let mut sources = vec![note_key(note.id)];
        sources.extend(edits.filter(|edit| self.view.get(edit).is_some()));
        let draft = draft(hangs_on(T::KIND, note.id, &part_of::<T>(row.id())), T::KIND, note, row)?;
        self.core.memory().put_table_row(self.view, self.kind(&T::KIND), &self.write_context(), draft, &sources)
    }

    /// A new one, with the index row that finds it.
    fn put_new<T: Hung>(&self, note: &Note, row: &T) -> Result<Batch, Refusal> {
        let key = RowKey::by_id(T::INDEX, row.id());
        Ok(self.put_hung(note, row)?.and(self.put_beside(note, key, T::INDEX, &NoteRow { note: note.id })?))
    }

    /// A row with a key of its own, written from the note as the rows that hang on it are.
    fn put_beside<T: Serialize>(&self, note: &Note, key: RowKey, kind: Name, row: &T) -> Result<Batch, Refusal> {
        let draft = draft(key, kind.clone(), note, row)?;
        self.core.memory().put_table_row(self.view, self.kind(&kind), &self.write_context(), draft, &[note_key(note.id)])
    }

    fn token(&self, note: Id) -> Option<TokenRow> {
        self.view.get(&hangs_on(kinds::COLLAB_TOKEN, note, TOKEN))?.read_in_form().ok()
    }

    fn token_after(&self, note: &Note, change: impl FnOnce(&mut TokenRow)) -> TokenRow {
        let mut token = self.token(note.id).unwrap_or(TokenRow {
            revision: 0,
            archived_gen: 0,
            open_requests: 0,
            last_event_at: self.cx.at,
            last_suggestion_id: None,
            last_request_id: None,
            last_edit_version: None,
        });
        token.revision = token.revision.saturating_add(1);
        token.last_event_at = self.cx.at;
        change(&mut token);
        token
    }

    /// The note's token, moved once: it goes into the batch of every change of a request or a suggestion.
    fn token_moved(&self, note: &Note, change: impl FnOnce(&mut TokenRow)) -> Result<Batch, Refusal> {
        self.put_on_note(kinds::COLLAB_TOKEN, note, TOKEN, &self.token_after(note, change))
    }

    fn open_requests(&self, note: &Note) -> Vec<RequestRow> {
        self.all::<RequestRow>(note).into_iter().filter(|row| row.state == RequestState::Open).collect()
    }

    /// For the batch that archives, seals or approves a note: its open requests close with it. One this caller is not
    /// given closes by the token's `archived_gen` alone.
    pub(super) fn close_open_requests_and_bump_token(&self, note: &Note) -> Result<Batch, Refusal> {
        let open = self.open_requests(note);
        let token = self.token_moved(note, |token| {
            token.open_requests = 0;
            token.archived_gen = token.archived_gen.saturating_add(1);
        });
        let mut batch = match token {
            Ok(batch) => batch,
            // A token kept from this caller takes nobody's right to archive or to seal the note: what stayed open
            // closes when the note is taken back, and no sealed note is changed.
            Err(_) if open.is_empty() && self.token(note.id).is_none() => return Ok(Batch::new()),
            Err(refusal) => return Err(refusal),
        };
        for request in open {
            batch = batch.and(self.put_hung(note, &request.settled(RequestState::Closed, self))?);
        }
        Ok(batch)
    }

    /// The same for a note that is archived as this act reads it, where Memory's move from the note is not made: one
    /// archived by the core's own verb kept its requests open. Nothing where none is.
    pub(super) fn close_left_open(&self, note: &Note) -> Result<Batch, Refusal> {
        let open = self.open_requests(note);
        if open.is_empty() && self.token(note.id).is_none_or(|token| token.open_requests == 0) {
            return Ok(Batch::new());
        }
        let token = self.token_after(note, |token| {
            token.open_requests = 0;
            token.archived_gen = token.archived_gen.saturating_add(1);
        });
        let key = hangs_on(kinds::COLLAB_TOKEN, note.id, TOKEN);
        let mut drafts = vec![draft(key, kinds::COLLAB_TOKEN, note, &token)?];
        for request in open {
            let key = hangs_on(kinds::EDIT_REQUEST, note.id, &part_of::<RequestRow>(request.request));
            drafts.push(draft(key, kinds::EDIT_REQUEST, note, &request.settled(RequestState::Closed, self))?);
        }
        let as_read = |key: &RowKey| self.view.get(key).map_or(Expected::Absent, |row| Expected::Version(row.version()));
        Ok(drafts.into_iter().fold(Batch::new(), |batch, draft| {
            let expected = as_read(&draft.key);
            batch.expect(draft.key.clone(), expected).put(draft)
        }))
    }

    /// Whether a row that an archive of this note writes again is kept from some readers of the note's place: such a
    /// note is archived in an act of its own, as the ones with a kept aged row are.
    pub(super) fn collab_is_held(&self, note: Id) -> bool {
        let held = |key: &RowKey| self.view.get(key).is_some_and(|row| row.readers.is_some());
        held(&hangs_on(kinds::COLLAB_TOKEN, note, TOKEN)) || {
            let prefix = [note.to_stored().as_slice(), RequestRow::PREFIX.as_bytes()].concat();
            self.view.scan(&kinds::EDIT_REQUEST, &prefix).iter().any(|(_, row)| row.readers.is_some())
        }
    }

    /// The row that stands while the note does, for the batch of its birth.
    pub(super) fn witness_in_batch(&self, note: Id, place: core_pack_api::rows::scope::Place, batch: &Batch) -> Result<Batch, Refusal> {
        let key = hangs_on(kinds::WITNESS, note, WITNESS);
        if self.view.get(&key).is_some() {
            return Ok(Batch::new());
        }
        let draft = Draft::in_form(key, kinds::WITNESS, place, &NoteRow { note }).map_err(|_| by_rule("the row does not encode"))?;
        self.core.memory().put_table_row_in_batch(
            self.view,
            self.kind(&kinds::WITNESS),
            &self.write_context(),
            draft,
            &[note_key(note)],
            batch,
        )
    }

    /// Whether these persons hold a power of this pack's own at the call's place.
    fn all_hold(&self, persons: &[Id], power: &Name) -> bool {
        persons.iter().all(|person| self.core.person_has_own_power(*person, power))
    }

    /// The person who calls and the one they call for. A pack's or a machine's own act is neither.
    fn persons(&self) -> Result<(Id, Id), Refusal> {
        let person = |holder: &core_pack_api::decls::grant::Holder| holder.person_id();
        person(&self.cx.actor).zip(person(&self.cx.for_whom)).ok_or_else(|| not_allowed("a person calls this, or an agent"))
    }

    /// The asked agent, acting for itself. Nobody answers for it, and it answers for nobody.
    fn is_the_asked(&self, request: &RequestRow) -> Result<(), Refusal> {
        if self.cx.actor.id == request.addressed && self.cx.for_whom == self.cx.actor {
            return Ok(());
        }
        Err(not_allowed("the request is for another agent"))
    }

    /// Whether a request about the note may be handed to `agent`: a live agent that reads the note and holds the
    /// power its answer needs.
    fn may_be_asked(&self, note: &Note, agent: Id, mode: EditMode) -> Result<(), Refusal> {
        let power = match mode {
            EditMode::Direct => verbs::EDIT,
            EditMode::Suggest => verbs::SUGGEST,
        };
        let reads = (note.row.stamp.who == agent || !self.try_writer_only(note)?)
            && note.row.readers.as_ref().is_none_or(|readers| {
                readers.terms().iter().all(|term| matches!(term, Term::Named(ids) if ids.contains(&agent)))
            });
        if reads && self.core.person_is_live_agent(agent) && self.all_hold(&[agent], &verbs::BRIEF_VIEW) && self.all_hold(&[agent], &power) {
            return Ok(());
        }
        Err(not_allowed(&format!("the one asked is no live agent that reads this note and holds {power} here")))
    }

    /// `insert` in place of `range` of the note's text as it stands, as this act's writer's own edit.
    fn change_text(&self, note: &Note, live: &DocumentRead, range: TextRange, insert: String) -> Result<(Version, Batch), Refusal> {
        let TextRange { offset, len } = range;
        let change = TextChange { from: live.cursor(offset), to: live.cursor(offset + len), insert };
        let mut text: String = live.text.chars().take(offset).collect();
        text.push_str(&change.insert);
        text.extend(live.text.chars().skip(offset + len));
        within_the_cap(self, &text)?;
        self.core.memory().edit(
            self.view,
            self.kind(&note.row.kind),
            &self.write_context(),
            DocumentId::head(EntityId(note.id)),
            &live.version,
            vec![change],
            self.edit_source(),
            &[],
        )
    }

    /// Whose words an edit of a note's text holds, by the class of its proved writer.
    pub(super) fn edit_source(&self) -> Source {
        match self.writer().class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        }
    }
}

fn edited(note: &Note, version: Version, batch: Batch) -> Result<Answer, Refusal> {
    wrote(&DocumentEdited { key: note_key(note.id), pin: version.pin(), version: Some(version), stale: false }, batch)
}

/// How many of a list are given: what was asked, up to the Setting's most.
fn listed_at_most(act: &Act, count: usize) -> Result<usize, Refusal> {
    if count == 0 {
        return Err(by_rule("a list of none was asked for: count is at least 1"));
    }
    Ok(count.min(act.setting_count(&keys::LIST_COUNT_MAX)))
}

/// `notes.edit_request`.
pub fn edit_request(act: &Act, args: EditRequestArgs) -> Result<Answer, Refusal> {
    said(&args.instruction, MAX_INSTRUCTION_BYTES, "the instruction")?;
    said(&args.once_for, MAX_ONCE_FOR_BYTES, "once_for")?;
    let at = canonicalize_version(&args.at)?;
    let (by, for_whom) = act.persons()?;
    let note = act.collab_note(args.note)?;
    act.at_its_place(&note)?;
    let request = Id::of(
        EDIT_REQUEST,
        &[
            &note.id.to_stored(),
            &place_bytes(&note.row.place),
            &by.to_stored(),
            &for_whom.to_stored(),
            args.once_for.as_bytes(),
        ],
    );
    let named = EditRequestNamed { request };
    // Asked before, whatever became of it: the same request answers its id, and the agent is woken once.
    if let Some(stands) = act.hung::<RequestRow>(&note, request) {
        let same = stands.anchor.at == at
            && (stands.anchor.offset, stands.anchor.len) == (args.offset, args.len)
            && (stands.addressed, stands.mode, stands.follows) == (args.addressed, args.mode, args.follows)
            && stands.instruction == args.instruction;
        if same {
            return wrote(&named, Batch::new());
        }
        return Err(Refusal::new(words::CONFLICT, "this once_for named another request on the note before: give a new one"));
    }
    act.unsealed(&note)?;
    let live = act.live_head(&note)?;
    if at != live.version {
        return Err(Refusal::new(words::ANCHOR_INVALID, "the note's text moved on from that version: read it again and name the passage there"));
    }
    let anchor = capture_anchor(&live, at, args.offset, args.len)?;
    act.may_be_asked(&note, args.addressed, args.mode)?;
    if args.mode == EditMode::Direct && !act.all_hold(&[by, for_whom], &verbs::EDIT) {
        return Err(not_allowed("a change is asked for by who could make it: ask for a suggestion"));
    }
    if args.follows.is_some_and(|id| act.hung::<SuggestionRow>(&note, id).is_none()) {
        return Err(by_rule("the request follows no suggestion on this note"));
    }
    // Counted by the rows: one that went with an edit it was written from waits no more.
    let open = u32::try_from(act.open_requests(&note).len()).unwrap_or(u32::MAX);
    if open >= MAX_OPEN_REQUESTS_PER_NOTE {
        return Err(by_rule(&format!("{MAX_OPEN_REQUESTS_PER_NOTE} requests on this note still wait for their agents")));
    }
    let row = RequestRow {
        request,
        note: note.id,
        by,
        for_whom,
        addressed: args.addressed,
        instruction: args.instruction,
        mode: args.mode,
        follows: args.follows,
        written: act.cx.at,
        anchor,
        asked_in_gen: act.token(note.id).map_or(0, |token| token.archived_gen),
        state: RequestState::Open,
        settled_at: None,
        answer: None,
        suggestion: None,
        applied_version: None,
        applied_by: None,
    };
    let delivery_id = Id::of(EDIT_DELIVERY, &[&request.to_stored()]);
    let delivery = DeliveryRow {
        contract: DELIVERS.to_owned(),
        delivery_id,
        request,
        note: note.id,
        sender: by,
        recipient: args.addressed,
    };
    let key = RowKey::new(kinds::EDIT_DELIVERY, [args.addressed.to_stored(), delivery_id.to_stored()].concat());
    let batch = act
        .put_new(&note, &row)?
        .and(act.put_beside(&note, key, kinds::EDIT_DELIVERY, &delivery)?)
        .and(act.token_moved(&note, |token| {
            token.open_requests = open + 1;
            token.last_request_id = Some(request);
        })?);
    wrote(&named, batch)
}

/// `notes.edit_request.read`.
pub fn edit_request_read(act: &Act, args: EditRequestNamed) -> Result<Answer, Refusal> {
    let (note, row) = act.standing::<RequestRow>(args.request)?;
    let live = act.live_head(&note)?;
    let request = row.seen(&live);
    let (selected_text, before_context, after_context) = match request.now {
        Some(now) => derive_context(&live.text, now.offset, now.len, CONTEXT_CHARS),
        None => (request.before.clone(), String::new(), String::new()),
    };
    read(&EditRequestView { request, selected_text, before_context, after_context })
}

/// `notes.edit_request.list`.
pub fn edit_request_list(act: &Act, args: EditRequestListArgs) -> Result<Answer, Refusal> {
    let most = listed_at_most(act, args.count)?;
    let note = act.collab_note(args.note)?;
    let live = act.live_head(&note)?;
    let mut rows = act.all::<RequestRow>(&note);
    rows.retain(|row| args.state.is_none_or(|state| row.state == state));
    rows.sort_by_key(|row| (Reverse(row.written), row.request));
    rows.truncate(most);
    read(&rows.into_iter().map(|row| row.seen(&live)).collect::<Vec<_>>())
}

/// A request that its agent settles: the row as it is then, with the note's token.
fn request_settled(act: &Act, note: &Note, row: &RequestRow, version: Option<Version>) -> Result<Batch, Refusal> {
    Ok(act.put_hung(note, row)?.and(act.token_moved(note, |token| {
        token.open_requests = token.open_requests.saturating_sub(1);
        token.last_request_id = Some(row.request);
        if version.is_some() {
            token.last_edit_version = version;
        }
    })?))
}

/// `notes.edit_request.answer`.
pub fn edit_request_answer(act: &Act, args: EditRequestAnswerArgs) -> Result<Answer, Refusal> {
    said(&args.words, MAX_ANSWER_BYTES, "the answer")?;
    let (note, row) = act.standing::<RequestRow>(args.request)?;
    act.is_the_asked(&row)?;
    act.at_its_place(&note)?;
    row.open()?;
    let row = RequestRow { answer: Some(args.words), ..row.settled(RequestState::Answered, act) };
    wrote(&EditRequestNamed { request: row.request }, request_settled(act, &note, &row, None)?)
}

/// `notes.edit_request.apply`: the change, the request and the token land together or not at all.
pub fn edit_request_apply(act: &Act, args: EditRequestApplyArgs) -> Result<Answer, Refusal> {
    let (note, row) = act.standing::<RequestRow>(args.request)?;
    act.is_the_asked(&row)?;
    act.at_its_place(&note)?;
    if row.mode != EditMode::Direct {
        return Err(not_allowed("the request asks for a suggestion, not for the change"));
    }
    row.open()?;
    some_change(row.anchor.len, &args.insert)?;
    // The change is the asker's wish: it is made only while the asker could still make it.
    if !act.all_hold(&[row.by, row.for_whom], &verbs::EDIT) {
        return Err(not_allowed("who asked for the change may no longer make it"));
    }
    act.unsealed(&note)?;
    let live = act.live_head(&note)?;
    let range = resolve_anchor(&live, &row.anchor).ok_or_else(stale)?;
    let (version, batch) = act.change_text(&note, &live, range, args.insert)?;
    let row = RequestRow {
        applied_version: Some(version.clone()),
        applied_by: Some(act.cx.actor.id),
        ..row.settled(RequestState::Applied, act)
    };
    let batch = batch.and(request_settled(act, &note, &row, Some(version.clone()))?);
    edited(&note, version, batch)
}

/// The open request a new suggestion answers, where it is the caller's to answer with one.
fn request_answered(act: &Act, note: &Note, id: Id) -> Result<RequestRow, Refusal> {
    let request = act.hung::<RequestRow>(note, id).ok_or_else(no_such_note)?;
    act.is_the_asked(&request)?;
    if request.mode != EditMode::Suggest {
        return Err(not_allowed("the request asks for the change itself, not for a suggestion"));
    }
    request.open()?;
    Ok(request)
}

/// The text a suggestion was written against: the text as it stands, or the one its request was asked about.
fn suggested_on(act: &Act, note: &Note, at: &Version, request: Option<&RequestRow>) -> Result<DocumentRead, Refusal> {
    let live = act.live_head(note)?;
    if live.version == *at {
        return Ok(live);
    }
    let invalid = || Refusal::new(words::ANCHOR_INVALID, "a suggestion is made on the note's text as it stands, or on the version of the request it answers");
    let asked = &request.filter(|request| request.anchor.at == *at).ok_or_else(invalid)?.anchor;
    let base = act.text_at(note, Some(at)).map_err(|_| invalid())?;
    if capture_anchor(&base, at.clone(), asked.offset, asked.len)? != *asked {
        return Err(invalid());
    }
    Ok(base)
}

/// `notes.suggest`.
pub fn suggest(act: &Act, args: SuggestArgs) -> Result<Answer, Refusal> {
    some_change(args.remove, &args.insert)?;
    if let Some(reason) = &args.reason {
        bounded(reason, MAX_REASON_BYTES, "the reason")?;
    }
    let at = canonicalize_version(&args.at)?;
    let (by, for_whom) = act.persons()?;
    let note = act.collab_note(args.entity)?;
    act.at_its_place(&note)?;
    act.unsealed(&note)?;
    let request = args.request.map(|id| request_answered(act, &note, id)).transpose()?;
    let replaced = match args.replaces {
        None => None,
        Some(id) => {
            let old = act.hung::<SuggestionRow>(&note, id).ok_or_else(no_such_note)?;
            if old.by != by {
                return Err(not_allowed("only its own writer replaces a suggestion"));
            }
            old.open()?;
            Some(old)
        }
    };
    let base = suggested_on(act, &note, &at, request.as_ref())?;
    let row = SuggestionRow {
        suggestion: Id::of(SUGGESTION, &[&note.id.to_stored(), &act.cx.act.to_stored()]),
        note: note.id,
        by,
        for_whom,
        request: args.request,
        written: act.cx.at,
        anchor: capture_anchor(&base, at, args.offset, args.remove)?,
        insert: args.insert,
        reason: args.reason,
        state: SuggestionState::Open,
        settled_by: None,
        settled_at: None,
        accepted_version: None,
        replaced_by: None,
        reject_reason: None,
    };
    let mut batch = act.put_new(&note, &row)?;
    if let Some(old) = replaced {
        let old = SuggestionRow { replaced_by: Some(row.suggestion), ..old.settled(SuggestionState::Replaced, act) };
        batch = batch.and(act.put_hung(&note, &old)?);
    }
    if let Some(request) = request {
        let request = RequestRow { suggestion: Some(row.suggestion), ..request.settled(RequestState::Suggested, act) };
        batch = batch.and(act.put_hung(&note, &request)?);
    }
    let batch = batch.and(act.token_moved(&note, |token| {
        token.last_suggestion_id = Some(row.suggestion);
        if let Some(request) = row.request {
            token.open_requests = token.open_requests.saturating_sub(1);
            token.last_request_id = Some(request);
        }
    })?);
    wrote(&SuggestionNamed { suggestion: row.suggestion }, batch)
}

/// `notes.suggestion.list`.
pub fn suggestion_list(act: &Act, args: SuggestionListArgs) -> Result<Answer, Refusal> {
    let most = listed_at_most(act, args.count)?;
    let note = act.collab_note(args.note)?;
    let live = act.live_head(&note)?;
    let mut rows = act.all::<SuggestionRow>(&note);
    rows.sort_by_key(|row| (Reverse(row.written), row.suggestion));
    let listed = rows.into_iter().filter_map(|row| {
        let (state, now) = row.as_read(&live);
        args.state.is_none_or(|asked| asked == state).then_some(NoteSuggestion {
            suggestion: row.suggestion,
            note: row.note,
            by: row.by,
            request: row.request,
            written: row.written,
            state,
            at: row.anchor.at,
            now,
            before: row.anchor.before,
            insert: row.insert,
            reason: row.reason,
            settled_by: row.settled_by,
        })
    });
    read(&listed.take(most).collect::<Vec<_>>())
}

/// A suggestion that is settled: the row as it is then, with the note's token.
fn suggestion_settled(act: &Act, note: &Note, row: &SuggestionRow) -> Result<Batch, Refusal> {
    Ok(act.put_hung(note, row)?.and(act.token_moved(note, |token| {
        token.last_suggestion_id = Some(row.suggestion);
        if row.accepted_version.is_some() {
            token.last_edit_version = row.accepted_version.clone();
        }
    })?))
}

/// `notes.suggestion.accept`: the change, the suggestion and the token land together or not at all. The edit is the
/// accepter's; the suggestion's row keeps whose words they are.
pub fn suggestion_accept(act: &Act, args: SuggestionNamed) -> Result<Answer, Refusal> {
    let (note, row) = act.standing::<SuggestionRow>(args.suggestion)?;
    act.at_its_place(&note)?;
    row.open()?;
    act.unsealed(&note)?;
    let live = act.live_head(&note)?;
    let range = resolve_anchor(&live, &row.anchor).ok_or_else(stale)?;
    let (version, batch) = act.change_text(&note, &live, range, row.insert.clone())?;
    let row = SuggestionRow { accepted_version: Some(version.clone()), ..row.settled(SuggestionState::Accepted, act) };
    let batch = batch.and(suggestion_settled(act, &note, &row)?);
    edited(&note, version, batch)
}

fn let_go(act: &Act, note: &Note, row: SuggestionRow, reason: Option<String>) -> Result<Answer, Refusal> {
    act.at_its_place(note)?;
    row.open()?;
    let row = SuggestionRow { reject_reason: reason, ..row.settled(SuggestionState::Rejected, act) };
    wrote(&SuggestionNamed { suggestion: row.suggestion }, suggestion_settled(act, note, &row)?)
}

/// `notes.suggestion.reject`. One whose words are gone is let go as any other.
pub fn suggestion_reject(act: &Act, args: SuggestionRejectArgs) -> Result<Answer, Refusal> {
    if let Some(reason) = &args.reason {
        bounded(reason, MAX_REASON_BYTES, "the reason")?;
    }
    let (note, row) = act.standing::<SuggestionRow>(args.suggestion)?;
    let_go(act, &note, row, args.reason)
}

/// `notes.suggestion.withdraw`: for its writer alone.
pub fn suggestion_withdraw(act: &Act, args: SuggestionNamed) -> Result<Answer, Refusal> {
    let (note, row) = act.standing::<SuggestionRow>(args.suggestion)?;
    if row.by != act.cx.actor.id {
        return Err(not_allowed("only its own writer takes a suggestion back"));
    }
    let_go(act, &note, row, None)
}

/// `notes.head.read`. Every row it names is read by this act, so a page that holds it is told of each later change.
pub fn head_read(act: &Act, args: NoteNamed) -> Result<Answer, Refusal> {
    let note = act.collab_note(args.note)?;
    let live = act.live_head(&note)?;
    let seen = act.with_edited(note.seen(Status::Active, None, false));
    let token = act.token(note.id);
    let mut suggestions = act.all::<SuggestionRow>(&note);
    suggestions.sort_by_key(|row| (Reverse(row.settled_at.unwrap_or(row.written)), row.suggestion));
    let suggestions = suggestions.iter().take(PULSES).map(|row| SuggestionPulse {
        suggestion_id: row.suggestion,
        state: row.as_read(&live).0,
        by: row.by,
        at: row.settled_at.unwrap_or(row.written),
    });
    let mut requests = act.all::<RequestRow>(&note);
    requests.sort_by_key(|row| (Reverse(row.settled_at.unwrap_or(row.written)), row.request));
    let requests = requests.iter().take(PULSES).map(|row| RequestPulse {
        request_id: row.request,
        state: row.state,
        addressed: row.addressed,
        mode: row.mode,
        at: row.settled_at.unwrap_or(row.written),
    });
    read(&NoteHead {
        note: note.id,
        pin: live.version.pin(),
        editor: seen.editor,
        edited: seen.edited,
        revision: token.as_ref().map_or(0, |token| token.revision),
        last_suggestion_id: token.as_ref().and_then(|token| token.last_suggestion_id),
        last_request_id: token.as_ref().and_then(|token| token.last_request_id),
        last_edit_version: token.and_then(|token| token.last_edit_version),
        suggestions: suggestions.collect(),
        requests: requests.collect(),
        version: live.version,
    })
}

/// `notes.attachment.view`.
pub fn attachment_view(act: &Act, args: AttachmentArgs) -> Result<Answer, Refusal> {
    let note = act.collab_note(args.note)?;
    let held = note.row.readers.is_some() || act.try_writer_only(&note)?;
    // A version with no head is the note's only while nobody wrote a word of it.
    let stands_at = |pin: &Version| {
        act.text_at(&note, Some(pin).filter(|pin| !pin.heads.is_empty())).is_ok_and(|text| text.version == *pin)
    };
    let pin_valid = args.pin.is_none_or(|pin| canonicalize_version(&pin).is_ok_and(|pin| stands_at(&pin)));
    read(&NoteAttachmentView {
        note: note.id,
        kind: note.kind().to_owned(),
        place: note.row.place,
        shared_at_place: !held && note.row.place == act.cx.place,
        pin_valid,
        witness_key: hangs_on(kinds::WITNESS, note.id, WITNESS),
        title: note.body.label,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_request_of_an_earlier_archive_is_closed_and_a_settled_one_stays_as_it_was() {
        let who = Id::of(EDIT_REQUEST, &[b"who"]);
        let anchor = StoredAnchor {
            at: Version::default(), offset: 0, len: 0, runs: Vec::new(), left: None, right: None, before: String::new(),
        };
        let row = |state| RequestRow {
            request: who, note: who, by: who, for_whom: who, addressed: who, instruction: String::new(), mode: EditMode::Suggest,
            follows: None, written: Moment(1), anchor: anchor.clone(), asked_in_gen: 1, state, settled_at: None, answer: None,
            suggestion: None, applied_version: None, applied_by: None,
        };
        let token = |archived_gen| TokenRow {
            revision: 1, archived_gen, open_requests: 0, last_event_at: Moment(1), last_suggestion_id: None, last_request_id: None,
            last_edit_version: None,
        };
        let state = |state, token: Option<TokenRow>| row(state).beside(token.as_ref()).state;
        assert_eq!(state(RequestState::Open, Some(token(1))), RequestState::Open);
        assert_eq!(state(RequestState::Open, Some(token(2))), RequestState::Closed);
        assert_eq!(state(RequestState::Open, None), RequestState::Open);
        assert_eq!(state(RequestState::Applied, Some(token(2))), RequestState::Applied);
    }
}
