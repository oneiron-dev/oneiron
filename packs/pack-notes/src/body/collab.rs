//! What people and agents ask and suggest about a passage of a note, and where the note stands for a page that
//! watches it. The words of a request and of a suggestion stand in ONE row each, which goes with the note; every
//! other row written here holds ids and states alone.
//!
//! A change of a request or a suggestion writes the note's token in the same batch ([`Act::token_moved`]). Memory's
//! move expects every row it writes to stand as this act read it, so of two calls that settle the same thing at one
//! moment the second is refused, and a request is never answered after the archive or the seal that closed it.
//!
//! The token also names every open request and suggestion and the ones that moved last, so no call reads a note's whole
//! history: an archive reads the open requests, a watching page the last moved, and a list the named ones, each by its key.

use super::note::{Note, hangs_on, note_key};
use super::writes::{place_bytes, within_the_cap};
use super::{Act, by_rule, no_such_note, read, wrote};
use crate::collab_anchor::{
    StoredAnchor, canonicalize_version, capture_anchor, derive_context, require_complete_read,
    resolve_anchor,
};
use crate::forms::{
    AttachmentArgs, DocumentEdited, EditMode, EditRequestAnswerArgs, EditRequestApplyArgs,
    EditRequestArgs, EditRequestListArgs, EditRequestNamed, EditRequestSeen, EditRequestView,
    NoteAttachmentView, NoteHead, NoteNamed, NoteSuggestion, RequestPulse, RequestState, Status,
    SuggestArgs, SuggestionListArgs, SuggestionNamed, SuggestionPulse, SuggestionRejectArgs,
    SuggestionState, TextRange,
};
use crate::note_lifecycle::{EditAction, edit_action};
use crate::{keys, kinds, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::{DocumentId, DocumentOp, DocumentRead, TextChange, Version};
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
pub const MAX_OPEN_REQUESTS_PER_NOTE: usize = 32;
/// An open suggestion whose words are gone (`Stale`) is one of them until somebody settles it.
pub const MAX_OPEN_SUGGESTIONS_PER_NOTE: usize = 64;
/// The most characters `notes.edit_request.read` gives on each side of the passage.
const CONTEXT_CHARS: usize = 300;
/// The most suggestions, and the most requests, a token keeps as the last moved and `notes.head.read` names.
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
    /// The requests that wait for their agents, at most [`MAX_OPEN_REQUESTS_PER_NOTE`].
    pub open_request_ids: Vec<Id>,
    /// The suggestions nobody settled, at most [`MAX_OPEN_SUGGESTIONS_PER_NOTE`].
    pub open_suggestion_ids: Vec<Id>,
    /// The requests, and the suggestions, that were made or settled last, the newest first, at most [`PULSES`] of each.
    pub recent_requests: Vec<Id>,
    pub recent_suggestions: Vec<Id>,
    pub last_event_at: Moment,
    pub last_suggestion_id: Option<Id>,
    pub last_request_id: Option<Id>,
    pub last_edit_version: Option<Version>,
}

/// Puts `id` first among the ones that moved last.
fn moved_last(recent: &mut Vec<Id>, id: Id) {
    recent.retain(|old| *old != id);
    recent.insert(0, id);
    recent.truncate(PULSES);
}

impl TokenRow {
    fn new(at: Moment) -> TokenRow {
        TokenRow {
            revision: 0,
            archived_gen: 0,
            open_request_ids: Vec::new(),
            open_suggestion_ids: Vec::new(),
            recent_requests: Vec::new(),
            recent_suggestions: Vec::new(),
            last_event_at: at,
            last_suggestion_id: None,
            last_request_id: None,
            last_edit_version: None,
        }
    }

    fn request_opened(&mut self, id: Id) {
        self.open_request_ids.push(id);
        self.last_request_id = Some(id);
        moved_last(&mut self.recent_requests, id);
    }

    fn request_settled(&mut self, id: Id) {
        self.open_request_ids.retain(|open| *open != id);
        self.last_request_id = Some(id);
        moved_last(&mut self.recent_requests, id);
    }

    fn suggestion_opened(&mut self, id: Id) {
        self.open_suggestion_ids.push(id);
        self.last_suggestion_id = Some(id);
        moved_last(&mut self.recent_suggestions, id);
    }

    fn suggestion_settled(&mut self, id: Id) {
        self.open_suggestion_ids.retain(|open| *open != id);
        self.last_suggestion_id = Some(id);
        moved_last(&mut self.recent_suggestions, id);
    }

    /// Every open request closes, also one whose row the caller is not given.
    fn all_closed(&mut self) {
        for id in std::mem::take(&mut self.open_request_ids) {
            moved_last(&mut self.recent_requests, id);
        }
        self.archived_gen = self.archived_gen.saturating_add(1);
    }
}

/// A row that hangs on a note under its own id, and is found by that id through an index row.
trait Hung: Serialize + DeserializeOwned {
    const KIND: Name;
    const INDEX: Name;
    const PREFIX: &'static str;
    fn id(&self) -> Id;
    fn note(&self) -> Id;
    fn anchor(&self) -> &StoredAnchor;
    fn written(&self) -> Moment;
    /// The ones a note's token names: every open one and the last that moved. A list is made of these.
    fn named_by(token: &TokenRow) -> Vec<Id>;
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
    fn written(&self) -> Moment {
        self.written
    }
    fn named_by(token: &TokenRow) -> Vec<Id> {
        [&token.open_request_ids[..], &token.recent_requests].concat()
    }
    fn beside(self, token: Option<&TokenRow>) -> RequestRow {
        let closed = self.state == RequestState::Open
            && token.is_some_and(|token| token.archived_gen != self.asked_in_gen);
        RequestRow {
            state: if closed {
                RequestState::Closed
            } else {
                self.state
            },
            ..self
        }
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
    fn written(&self) -> Moment {
        self.written
    }
    fn named_by(token: &TokenRow) -> Vec<Id> {
        [&token.open_suggestion_ids[..], &token.recent_suggestions].concat()
    }
    fn note(&self) -> Id {
        self.note
    }
}

/// A live note at the call's own place that the caller and the one they call for are given whole: what every act on
/// its requests and suggestions stands on, a retry and a read too.
struct AtHand {
    note: Note,
    live: DocumentRead,
    token: Option<TokenRow>,
}

fn not_allowed(why: &str) -> Refusal {
    Refusal::new(words::NOT_ALLOWED, why)
}

fn stale() -> Refusal {
    Refusal::new(
        words::SUGGESTION_STALE,
        "the words it is about changed since: nothing was written. Read the note and ask or suggest anew",
    )
}

fn bounded(text: &str, most: usize, what: &str) -> Result<(), Refusal> {
    if text.len() > most {
        return Err(Refusal::new(
            words::TOO_LONG,
            format!("{what} has {} bytes; it holds at most {most}", text.len()),
        ));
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

fn hung_key<T: Hung>(note: Id, id: Id) -> RowKey {
    hangs_on(T::KIND, note, &format!("{}{}", T::PREFIX, id.to_hex()))
}

fn draft<T: Serialize>(key: RowKey, kind: Name, note: &Note, row: &T) -> Result<Draft, Refusal> {
    Draft::in_form(key, kind, note.row.place, row).map_err(|_| by_rule("the row does not encode"))
}

impl SuggestionRow {
    fn open(&self) -> Result<(), Refusal> {
        if self.state == SuggestionState::Open {
            return Ok(());
        }
        Err(Refusal::new(
            words::SUGGESTION_SETTLED,
            "the suggestion was settled before",
        ))
    }

    fn settled(self, state: SuggestionState, act: &Act) -> SuggestionRow {
        SuggestionRow {
            state,
            settled_by: Some(act.cx.actor.id),
            settled_at: Some(act.cx.at),
            ..self
        }
    }

    /// The state a reader is told, and where the passage stands in the text as it is.
    fn as_read(&self, live: &DocumentRead) -> (SuggestionState, Option<TextRange>) {
        let now = resolve_anchor(live, &self.anchor);
        let gone = self.state == SuggestionState::Open && now.is_none();
        (
            if gone {
                SuggestionState::Stale
            } else {
                self.state
            },
            now,
        )
    }
}

impl RequestRow {
    fn open(&self) -> Result<(), Refusal> {
        if self.state == RequestState::Open {
            return Ok(());
        }
        Err(Refusal::new(
            words::REQUEST_SETTLED,
            "the request was settled before",
        ))
    }

    fn settled(self, state: RequestState, act: &Act) -> RequestRow {
        RequestRow {
            state,
            settled_at: Some(act.cx.at),
            ..self
        }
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
            offset: self.anchor.offset,
            len: self.anchor.len,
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
                Refusal::new(
                    words::ARCHIVED,
                    format!(
                        "the note is archived: take it back with {} first",
                        verbs::RESTORE
                    ),
                )
            }));
        };
        if self.cx.for_whom != self.cx.actor {
            self.note_read_by(id, self.cx.for_whom.id)?;
        }
        Ok(note)
    }

    fn at_hand(&self, id: Id) -> Result<AtHand, Refusal> {
        let note = self.collab_note(id)?;
        self.at_its_place(&note)?;
        let live = self.live_head(&note)?;
        let token = self.token(note.id)?;
        Ok(AtHand { note, live, token })
    }

    /// The Gate judges a power at the call's place: a request and a suggestion are asked of at the very place of their
    /// note.
    fn at_its_place(&self, note: &Note) -> Result<(), Refusal> {
        if note.row.place == self.cx.place {
            return Ok(());
        }
        Err(not_allowed(
            "call it at the place the note itself stands at",
        ))
    }

    fn unsealed(&self, note: &Note) -> Result<(), Refusal> {
        let (status, approval) = self.seal_info(note.id);
        if edit_action(status == Status::Sealed, approval.is_some()) == EditAction::InPlace {
            return Ok(());
        }
        Err(Refusal::new(
            words::SEALED,
            "the note is sealed: its text does not change, and nothing is asked or suggested of it",
        ))
    }

    /// The whole text of a note as it stands, with the place of each character.
    fn live_head(&self, note: &Note) -> Result<DocumentRead, Refusal> {
        self.text_at(note, None)
    }

    fn text_at(&self, note: &Note, at: Option<&Version>) -> Result<DocumentRead, Refusal> {
        let document = DocumentId::head(EntityId(note.id));
        let text = self
            .core
            .memory()
            .read_at(self.view, document, at)
            .ok_or_else(no_such_note)?;
        require_complete_read(&text)?;
        Ok(text)
    }

    /// Whether every head of `pin` is an edit that the text at `live` was made on: a version of the note's own head line,
    /// and not one of a fork that was never brought into it. An edit names its cause, so the way goes back from `live`.
    fn is_of_its_line(&self, note: &Note, live: &Version, pin: &Version) -> bool {
        let mut looked_for: BTreeSet<_> = pin.heads.iter().copied().collect();
        let mut seen = BTreeSet::new();
        let mut next = live.heads.clone();
        while !looked_for.is_empty() {
            let Some(edit) = next.pop() else {
                return false;
            };
            if !seen.insert(edit) {
                continue;
            }
            looked_for.remove(&edit);
            // The words a note was born with have no row of an operation: nothing stands before them.
            if let Some(row) = self.view.get(&document_op_key(EntityId(note.id), edit))
                && let Ok((edit, _)) = postcard::take_from_bytes::<DocumentOp>(&row.body)
            {
                next.extend(edit.cause.heads);
            }
        }
        true
    }

    fn hung<T: Hung>(&self, note: &Note, token: Option<&TokenRow>, id: Id) -> Option<T> {
        let row = self.view.get(&hung_key::<T>(note.id, id))?;
        if row.place != note.row.place || row.kind != T::KIND {
            return None;
        }
        let row = row.read_in_form::<T>().ok()?;
        (row.note() == note.id && row.id() == id).then(|| row.beside(token))
    }

    /// The ids of these that still stand. One that went with an edit it was written from waits no more; one kept from
    /// this caller still does.
    fn still_there<T: Hung>(&self, note: &Note, ids: &[Id]) -> Vec<Id> {
        let stands = |id: &&Id| {
            let key = hung_key::<T>(note.id, **id);
            self.view.get(&key).is_some() || self.view.callers_value(&key).is_some()
        };
        ids.iter().filter(stands).copied().collect()
    }

    fn all_named<T: Hung>(&self, note: &Note, token: Option<&TokenRow>, ids: &[Id]) -> Vec<T> {
        ids.iter()
            .filter_map(|id| self.hung(note, token, *id))
            .collect()
    }

    /// The rows a list is made of, the newest first: the ones the token names, each read by its key. An open one is never
    /// left out, and no table is scanned, so neither a long history nor rows kept from the caller make a list longer work.
    fn listed<T: Hung>(&self, note: &Note, token: Option<&TokenRow>) -> Vec<T> {
        let named: BTreeSet<Id> = token
            .map(T::named_by)
            .unwrap_or_default()
            .into_iter()
            .collect();
        let mut rows: Vec<T> = named
            .iter()
            .filter_map(|id| self.hung(note, token, *id))
            .collect();
        rows.sort_by_key(|row| (Reverse(row.written()), row.id()));
        rows
    }

    /// A request or a suggestion by its id alone. The index names a note; the caller is told of it only when that
    /// note is one they read, so an id of a note out of reach answers as an id nobody gave out.
    fn standing<T: Hung>(&self, id: Id) -> Result<(AtHand, T), Refusal> {
        let index = self
            .view
            .get(&RowKey::by_id(T::INDEX, id))
            .filter(|row| row.kind == T::INDEX)
            .ok_or_else(no_such_note)?;
        let named = index
            .read_in_form::<NoteRow>()
            .map_err(|_| no_such_note())?;
        let at = self.at_hand(named.note)?;
        let row = self
            .hung::<T>(&at.note, at.token.as_ref(), id)
            .filter(|_| index.place == at.note.row.place)
            .ok_or_else(no_such_note)?;
        Ok((at, row))
    }

    /// The row holds a copy of its passage, so it is written from the note AND from each edit the passage came from:
    /// who is not given one of those edits is not given the copy, and an erase of the edit reaches it. The words a note
    /// was born with have no edit of their own; they are the note's.
    fn put_hung<T: Hung>(&self, note: &Note, row: &T) -> Result<Batch, Refusal> {
        let edits: BTreeSet<_> = row.anchor().runs.iter().map(|run| run.op).collect();
        let edits = edits
            .into_iter()
            .map(|op| document_op_key(EntityId(note.id), op));
        let mut sources = vec![note_key(note.id)];
        sources.extend(edits.filter(|edit| self.view.get(edit).is_some()));
        let draft = draft(hung_key::<T>(note.id, row.id()), T::KIND, note, row)?;
        self.core.memory().put_table_row(
            self.view,
            self.kind(&T::KIND),
            &self.write_context(),
            draft,
            &sources,
        )
    }

    /// A new one, with the index row that finds it.
    fn put_new<T: Hung>(&self, note: &Note, row: &T) -> Result<Batch, Refusal> {
        let key = RowKey::by_id(T::INDEX, row.id());
        Ok(self.put_hung(note, row)?.and(self.put_beside(
            note,
            key,
            T::INDEX,
            &NoteRow { note: note.id },
        )?))
    }

    /// A row with a key of its own, written from the note as the rows that hang on it are.
    fn put_beside<T: Serialize>(
        &self,
        note: &Note,
        key: RowKey,
        kind: Name,
        row: &T,
    ) -> Result<Batch, Refusal> {
        let draft = draft(key, kind.clone(), note, row)?;
        self.core.memory().put_table_row(
            self.view,
            self.kind(&kind),
            &self.write_context(),
            draft,
            &[note_key(note.id)],
        )
    }

    /// The note's token; `None` only where none stands. One that stands and is kept from this caller, or does not read,
    /// is refused and never taken for none: what it says is closed would be told as open.
    fn token(&self, note: Id) -> Result<Option<TokenRow>, Refusal> {
        let key = hangs_on(kinds::COLLAB_TOKEN, note, TOKEN);
        let kept = || {
            by_rule(
                "where the requests and suggestions of this note stand is not shown here: nothing was done",
            )
        };
        match self.view.get(&key) {
            Some(row) if row.kind == kinds::COLLAB_TOKEN => {
                row.read_in_form().map(Some).map_err(|_| kept())
            }
            Some(_) => Err(kept()),
            None if self.view.callers_value(&key).is_some() => Err(kept()),
            None => Ok(None),
        }
    }

    fn token_after(
        &self,
        token: Option<&TokenRow>,
        change: impl FnOnce(&mut TokenRow),
    ) -> TokenRow {
        let mut token = token.cloned().unwrap_or_else(|| TokenRow::new(self.cx.at));
        token.revision = token.revision.saturating_add(1);
        token.last_event_at = self.cx.at;
        change(&mut token);
        token
    }

    /// The note's token, moved once: it goes into the batch of every change of a request or a suggestion.
    fn token_moved(
        &self,
        at: &AtHand,
        change: impl FnOnce(&mut TokenRow),
    ) -> Result<Batch, Refusal> {
        self.put_on_note(
            kinds::COLLAB_TOKEN,
            &at.note,
            TOKEN,
            &self.token_after(at.token.as_ref(), change),
        )
    }

    /// The open requests the caller is given, by the token's own list of them.
    fn open_requests(&self, note: &Note, token: Option<&TokenRow>) -> Vec<RequestRow> {
        let open = token.map_or(&[][..], |token| &token.open_request_ids);
        self.all_named::<RequestRow>(note, token, open)
            .into_iter()
            .filter(|row| row.state == RequestState::Open)
            .collect()
    }

    /// For the batch that archives, seals or approves a note: its open requests close with it. One this caller is not
    /// given closes by the token's `archived_gen` alone; where the token itself does not move, neither does the note.
    pub(super) fn close_open_requests_and_bump_token(&self, note: &Note) -> Result<Batch, Refusal> {
        let token = self.token(note.id)?;
        let moved = self.token_after(token.as_ref(), TokenRow::all_closed);
        let mut batch = self.put_on_note(kinds::COLLAB_TOKEN, note, TOKEN, &moved)?;
        for request in self.open_requests(note, token.as_ref()) {
            batch = batch.and(self.put_hung(note, &request.settled(RequestState::Closed, self))?);
        }
        Ok(batch)
    }

    /// The same for a note that is archived as this act reads it, where Memory's move from the note is not made: one
    /// archived by the core's own verb kept its requests open. Where none is, the token stays as it is; where there is
    /// no token, the batch says so, and is refused if one stands.
    pub(super) fn close_left_open(&self, note: &Note) -> Result<Batch, Refusal> {
        let key = hangs_on(kinds::COLLAB_TOKEN, note.id, TOKEN);
        let Some(token) = self.token(note.id)? else {
            return Ok(Batch::new().expect(key, Expected::Absent));
        };
        if token.open_request_ids.is_empty() {
            return Ok(Batch::new());
        }
        let moved = self.token_after(Some(&token), TokenRow::all_closed);
        let mut drafts = vec![draft(key, kinds::COLLAB_TOKEN, note, &moved)?];
        for request in self.open_requests(note, Some(&token)) {
            let key = hung_key::<RequestRow>(note.id, request.request);
            drafts.push(draft(
                key,
                kinds::EDIT_REQUEST,
                note,
                &request.settled(RequestState::Closed, self),
            )?);
        }
        let as_read = |key: &RowKey| {
            self.view
                .get(key)
                .map_or(Expected::Absent, |row| Expected::Version(row.version()))
        };
        Ok(drafts.into_iter().fold(Batch::new(), |batch, draft| {
            let expected = as_read(&draft.key);
            batch.expect(draft.key.clone(), expected).put(draft)
        }))
    }

    /// Whether a row that an archive of this note writes again is kept from some readers of the note's place: such a
    /// note is archived in an act of its own, as the ones with a kept aged row are. So is one whose token is kept from
    /// this act: its archive is refused, and stops no other note's.
    pub(super) fn collab_is_held(&self, note: Id) -> bool {
        let Ok(token) = self.token(note) else {
            return true;
        };
        let held = |key: &RowKey| self.view.get(key).is_some_and(|row| row.readers.is_some());
        held(&hangs_on(kinds::COLLAB_TOKEN, note, TOKEN))
            || token.is_some_and(|token| {
                token
                    .open_request_ids
                    .iter()
                    .any(|id| held(&hung_key::<RequestRow>(note, *id)))
            })
    }

    /// The row that stands while the note does, for the batch of its birth.
    pub(super) fn witness_in_batch(
        &self,
        note: Id,
        place: core_pack_api::rows::scope::Place,
        batch: &Batch,
    ) -> Result<Batch, Refusal> {
        let key = hangs_on(kinds::WITNESS, note, WITNESS);
        if self.view.get(&key).is_some() {
            return Ok(Batch::new());
        }
        let draft = Draft::in_form(key, kinds::WITNESS, place, &NoteRow { note })
            .map_err(|_| by_rule("the row does not encode"))?;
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
        persons
            .iter()
            .all(|person| self.core.person_has_own_power(*person, power))
    }

    /// The person who calls and the one they call for. A pack's or a machine's own act is neither.
    fn persons(&self) -> Result<(Id, Id), Refusal> {
        let person = |holder: &core_pack_api::decls::grant::Holder| holder.person_id();
        person(&self.cx.actor)
            .zip(person(&self.cx.for_whom))
            .ok_or_else(|| not_allowed("a person calls this, or an agent"))
    }

    /// The asked agent, acting for itself. Nobody answers for it, and it answers for nobody.
    fn is_the_asked(&self, request: &RequestRow) -> Result<(), Refusal> {
        if self.cx.actor.id == request.addressed && self.cx.for_whom == self.cx.actor {
            return Ok(());
        }
        Err(not_allowed("the request is for another agent"))
    }

    /// Whether `person` is given the note and holds the power to read it here.
    fn reads_it(&self, note: &Note, person: Id) -> Result<bool, Refusal> {
        let given = (note.row.stamp.who == person || !self.try_writer_only(note)?)
            && note.row.readers.as_ref().is_none_or(|readers| {
                readers
                    .terms()
                    .iter()
                    .all(|term| matches!(term, Term::Named(ids) if ids.contains(&person)))
            });
        Ok(given && self.all_hold(&[person], &verbs::BRIEF_VIEW))
    }

    /// Whether a request about the note may be handed to `agent`: a live agent that reads the note and holds the
    /// power its answer needs.
    fn may_be_asked(&self, note: &Note, agent: Id, mode: EditMode) -> Result<(), Refusal> {
        let power = match mode {
            EditMode::Direct => verbs::EDIT,
            EditMode::Suggest => verbs::SUGGEST,
        };
        if self.core.person_is_live_agent(agent)
            && self.reads_it(note, agent)?
            && self.all_hold(&[agent], &power)
        {
            return Ok(());
        }
        Err(not_allowed(&format!(
            "the one asked is no live agent that reads this note and holds {power} here"
        )))
    }

    /// Whether these two may ask for the work as they stand now: both read the note, and who asks for the change itself
    /// could make it.
    fn may_ask(&self, note: &Note, askers: [Id; 2], mode: EditMode) -> Result<(), Refusal> {
        for asker in askers {
            if !self.reads_it(note, asker)? {
                return Err(not_allowed("who asks reads the note no more"));
            }
        }
        if mode == EditMode::Direct && !self.all_hold(&askers, &verbs::EDIT) {
            return Err(not_allowed(
                "a change is asked for by who could make it: ask for a suggestion",
            ));
        }
        Ok(())
    }

    /// `insert` in place of `range` of the note's text as it stands, as this act's writer's own edit.
    fn change_text(
        &self,
        note: &Note,
        live: &DocumentRead,
        range: TextRange,
        insert: String,
    ) -> Result<(Version, Batch), Refusal> {
        let TextRange { offset, len } = range;
        let change = TextChange {
            from: live.cursor(offset),
            to: live.cursor(offset + len),
            insert,
        };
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
    wrote(
        &DocumentEdited {
            key: note_key(note.id),
            pin: version.pin(),
            version: Some(version),
            stale: false,
        },
        batch,
    )
}

/// How many of a list are given: what was asked, up to the Setting's most.
fn listed_at_most(act: &Act, count: usize) -> Result<usize, Refusal> {
    if count == 0 {
        return Err(by_rule("a list of none was asked for: count is at least 1"));
    }
    Ok(count.min(act.setting_count(&keys::LIST_COUNT_MAX)))
}

/// The part of a list, in its order, that comes after the one named: at most `most`. One that the list does not hold (any
/// more) has nothing after it, so who asks page after page always comes to an end.
fn page<T>(
    listed: impl IntoIterator<Item = T>,
    id: impl Fn(&T) -> Id,
    after: Option<Id>,
    most: usize,
) -> Vec<T> {
    let mut listed = listed.into_iter();
    if after.is_some_and(|after| !listed.any(|one| id(&one) == after)) {
        return Vec::new();
    }
    listed.take(most).collect()
}

/// `notes.edit_request`.
pub fn edit_request(act: &Act, args: EditRequestArgs) -> Result<Answer, Refusal> {
    said(&args.instruction, MAX_INSTRUCTION_BYTES, "the instruction")?;
    said(&args.once_for, MAX_ONCE_FOR_BYTES, "once_for")?;
    let at = canonicalize_version(&args.at)?;
    let (by, for_whom) = act.persons()?;
    if args.addressed == by {
        return Err(not_allowed(
            "nobody asks themself: make the change, or suggest it",
        ));
    }
    let desk = act.at_hand(args.note)?;
    let AtHand { note, live, token } = &desk;
    // Asked of a retry too: an id, or that one stands, is told only to who could ask now, of an agent who could answer.
    act.may_ask(note, [by, for_whom], args.mode)?;
    act.may_be_asked(note, args.addressed, args.mode)?;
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
    if let Some(stands) = act.hung::<RequestRow>(note, token.as_ref(), request) {
        let same = stands.anchor.at == at
            && (stands.anchor.offset, stands.anchor.len) == (args.offset, args.len)
            && (stands.addressed, stands.mode, stands.follows)
                == (args.addressed, args.mode, args.follows)
            && stands.instruction == args.instruction;
        if same {
            return wrote(&named, Batch::new());
        }
        return Err(Refusal::new(
            words::CONFLICT,
            "this once_for named another request on the note before: give a new one",
        ));
    }
    act.unsealed(note)?;
    if at != live.version {
        return Err(Refusal::new(
            words::ANCHOR_INVALID,
            "the note's text moved on from that version: read it again and name the passage there",
        ));
    }
    let anchor = capture_anchor(live, at, args.offset, args.len)?;
    if args.follows.is_some_and(|id| {
        act.hung::<SuggestionRow>(note, token.as_ref(), id)
            .is_none()
    }) {
        return Err(by_rule("the request follows no suggestion on this note"));
    }
    let open = token
        .as_ref()
        .map_or(&[][..], |token| &token.open_request_ids);
    let open = act.still_there::<RequestRow>(note, open);
    if open.len() >= MAX_OPEN_REQUESTS_PER_NOTE {
        return Err(by_rule(&format!(
            "{MAX_OPEN_REQUESTS_PER_NOTE} requests on this note still wait for their agents"
        )));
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
        asked_in_gen: token.as_ref().map_or(0, |token| token.archived_gen),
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
    let key = RowKey::new(
        kinds::EDIT_DELIVERY,
        [args.addressed.to_stored(), delivery_id.to_stored()].concat(),
    );
    let batch = act
        .put_new(note, &row)?
        .and(act.put_beside(note, key, kinds::EDIT_DELIVERY, &delivery)?)
        .and(act.token_moved(&desk, |token| {
            token.open_request_ids = open;
            token.request_opened(request);
        })?);
    wrote(&named, batch)
}

/// `notes.edit_request.read`.
pub fn edit_request_read(act: &Act, args: EditRequestNamed) -> Result<Answer, Refusal> {
    let (AtHand { live, .. }, row) = act.standing::<RequestRow>(args.request)?;
    let request = row.seen(&live);
    let (selected_text, before_context, after_context) = match request.now {
        Some(now) => derive_context(&live.text, now.offset, now.len, CONTEXT_CHARS),
        None => (request.before.clone(), String::new(), String::new()),
    };
    read(&EditRequestView {
        request,
        selected_text,
        before_context,
        after_context,
    })
}

/// `notes.edit_request.list`.
pub fn edit_request_list(act: &Act, args: EditRequestListArgs) -> Result<Answer, Refusal> {
    let most = listed_at_most(act, args.count)?;
    let AtHand { note, live, token } = act.at_hand(args.note)?;
    let mut rows = act.listed::<RequestRow>(&note, token.as_ref());
    rows.retain(|row| args.state.is_none_or(|state| row.state == state));
    let rows = page(rows, |row| row.request, args.after, most);
    read(
        &rows
            .into_iter()
            .map(|row| row.seen(&live))
            .collect::<Vec<_>>(),
    )
}

/// A request that its agent settles: the row as it is then, with the note's token.
fn request_settled(
    act: &Act,
    at: &AtHand,
    row: &RequestRow,
    version: Option<Version>,
) -> Result<Batch, Refusal> {
    Ok(act
        .put_hung(&at.note, row)?
        .and(act.token_moved(at, |token| {
            token.request_settled(row.request);
            if version.is_some() {
                token.last_edit_version = version;
            }
        })?))
}

/// `notes.edit_request.answer`.
pub fn edit_request_answer(act: &Act, args: EditRequestAnswerArgs) -> Result<Answer, Refusal> {
    said(&args.words, MAX_ANSWER_BYTES, "the answer")?;
    let (at, row) = act.standing::<RequestRow>(args.request)?;
    act.is_the_asked(&row)?;
    // A seal closes what was open: asked again here, so no request it left is answered.
    act.unsealed(&at.note)?;
    row.open()?;
    let row = RequestRow {
        answer: Some(args.words),
        ..row.settled(RequestState::Answered, act)
    };
    wrote(
        &EditRequestNamed {
            request: row.request,
        },
        request_settled(act, &at, &row, None)?,
    )
}

/// `notes.edit_request.apply`: the change, the request and the token land together or not at all.
pub fn edit_request_apply(act: &Act, args: EditRequestApplyArgs) -> Result<Answer, Refusal> {
    let (at, row) = act.standing::<RequestRow>(args.request)?;
    act.is_the_asked(&row)?;
    if row.mode != EditMode::Direct {
        return Err(not_allowed(
            "the request asks for a suggestion, not for the change",
        ));
    }
    row.open()?;
    some_change(row.anchor.len, &args.insert)?;
    // The change is the asker's wish: it is made only while the asker could still make it.
    act.may_ask(&at.note, [row.by, row.for_whom], EditMode::Direct)?;
    act.unsealed(&at.note)?;
    let range = resolve_anchor(&at.live, &row.anchor).ok_or_else(stale)?;
    let (version, batch) = act.change_text(&at.note, &at.live, range, args.insert)?;
    let row = RequestRow {
        applied_version: Some(version.clone()),
        applied_by: Some(act.cx.actor.id),
        ..row.settled(RequestState::Applied, act)
    };
    let batch = batch.and(request_settled(act, &at, &row, Some(version.clone()))?);
    edited(&at.note, version, batch)
}

/// The open request a new suggestion answers, where it is the caller's to answer with one.
fn request_answered(act: &Act, at: &AtHand, id: Id) -> Result<RequestRow, Refusal> {
    let request = act
        .hung::<RequestRow>(&at.note, at.token.as_ref(), id)
        .ok_or_else(no_such_note)?;
    act.is_the_asked(&request)?;
    if request.mode != EditMode::Suggest {
        return Err(not_allowed(
            "the request asks for the change itself, not for a suggestion",
        ));
    }
    request.open()?;
    Ok(request)
}

/// The passage a suggestion is about, `offset..offset + len` at the version `at`. One that answers a request is about the
/// request's own passage, named as it was asked about or as it stands now, and about no other.
fn passage_of(
    live: &DocumentRead,
    at: Version,
    (offset, len): (usize, usize),
    request: Option<&RequestRow>,
) -> Result<StoredAnchor, Refusal> {
    let invalid = |why| Err(Refusal::new(words::ANCHOR_INVALID, why));
    if let Some(asked) = request.map(|request| &request.anchor) {
        let now = resolve_anchor(live, asked).ok_or_else(stale)?;
        if at == asked.at && (offset, len) == (asked.offset, asked.len) {
            return Ok(asked.clone());
        }
        if at != live.version || (offset, len) != (now.offset, now.len) {
            return invalid("the suggestion is about another passage than the request it answers");
        }
    } else if at != live.version {
        return invalid(
            "a suggestion is made on the note's text as it stands, or on the version of the request it answers",
        );
    }
    capture_anchor(live, at, offset, len)
}

/// `notes.suggest`.
pub fn suggest(act: &Act, args: SuggestArgs) -> Result<Answer, Refusal> {
    some_change(args.remove, &args.insert)?;
    if let Some(reason) = &args.reason {
        bounded(reason, MAX_REASON_BYTES, "the reason")?;
    }
    let at = canonicalize_version(&args.at)?;
    let (by, for_whom) = act.persons()?;
    let desk = act.at_hand(args.entity)?;
    let AtHand { note, live, token } = &desk;
    act.unsealed(note)?;
    let request = args
        .request
        .map(|id| request_answered(act, &desk, id))
        .transpose()?;
    let replaced = match args.replaces {
        None => None,
        Some(id) => {
            let old = act
                .hung::<SuggestionRow>(note, token.as_ref(), id)
                .ok_or_else(no_such_note)?;
            if old.by != by {
                return Err(not_allowed("only its own writer replaces a suggestion"));
            }
            old.open()?;
            Some(old)
        }
    };
    let anchor = passage_of(live, at, (args.offset, args.remove), request.as_ref())?;
    let open = token
        .as_ref()
        .map_or(&[][..], |token| &token.open_suggestion_ids);
    let open = act.still_there::<SuggestionRow>(note, open);
    // One that takes the place of another adds none.
    if replaced.is_none() && open.len() >= MAX_OPEN_SUGGESTIONS_PER_NOTE {
        return Err(by_rule(&format!(
            "{MAX_OPEN_SUGGESTIONS_PER_NOTE} suggestions on this note still wait to be settled"
        )));
    }
    let row = SuggestionRow {
        suggestion: Id::of(SUGGESTION, &[&note.id.to_stored(), &act.cx.act.to_stored()]),
        note: note.id,
        by,
        for_whom,
        request: args.request,
        written: act.cx.at,
        anchor,
        insert: args.insert,
        reason: args.reason,
        state: SuggestionState::Open,
        settled_by: None,
        settled_at: None,
        accepted_version: None,
        replaced_by: None,
        reject_reason: None,
    };
    let mut batch = act.put_new(note, &row)?;
    let replaced_id = replaced.as_ref().map(|old| old.suggestion);
    if let Some(old) = replaced {
        let old = SuggestionRow {
            replaced_by: Some(row.suggestion),
            ..old.settled(SuggestionState::Replaced, act)
        };
        batch = batch.and(act.put_hung(note, &old)?);
    }
    if let Some(request) = request {
        let request = RequestRow {
            suggestion: Some(row.suggestion),
            ..request.settled(RequestState::Suggested, act)
        };
        batch = batch.and(act.put_hung(note, &request)?);
    }
    let batch = batch.and(act.token_moved(&desk, |token| {
        token.open_suggestion_ids = open;
        if let Some(old) = replaced_id {
            token.suggestion_settled(old);
        }
        token.suggestion_opened(row.suggestion);
        if let Some(request) = row.request {
            token.request_settled(request);
        }
    })?);
    wrote(
        &SuggestionNamed {
            suggestion: row.suggestion,
        },
        batch,
    )
}

/// `notes.suggestion.list`.
pub fn suggestion_list(act: &Act, args: SuggestionListArgs) -> Result<Answer, Refusal> {
    let most = listed_at_most(act, args.count)?;
    let AtHand { note, live, token } = act.at_hand(args.note)?;
    let listed = act
        .listed::<SuggestionRow>(&note, token.as_ref())
        .into_iter()
        .filter_map(|row| {
            let (state, now) = row.as_read(&live);
            args.state
                .is_none_or(|asked| asked == state)
                .then_some(NoteSuggestion {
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
    read(&page(listed, |row| row.suggestion, args.after, most))
}

/// A suggestion that is settled: the row as it is then, with the note's token.
fn suggestion_settled(act: &Act, at: &AtHand, row: &SuggestionRow) -> Result<Batch, Refusal> {
    Ok(act
        .put_hung(&at.note, row)?
        .and(act.token_moved(at, |token| {
            token.suggestion_settled(row.suggestion);
            if row.accepted_version.is_some() {
                token.last_edit_version = row.accepted_version.clone();
            }
        })?))
}

/// `notes.suggestion.accept`: the change, the suggestion and the token land together or not at all. The edit is the
/// accepter's; the suggestion's row keeps whose words they are.
pub fn suggestion_accept(act: &Act, args: SuggestionNamed) -> Result<Answer, Refusal> {
    let (at, row) = act.standing::<SuggestionRow>(args.suggestion)?;
    row.open()?;
    act.unsealed(&at.note)?;
    let range = resolve_anchor(&at.live, &row.anchor).ok_or_else(stale)?;
    let (version, batch) = act.change_text(&at.note, &at.live, range, row.insert.clone())?;
    let row = SuggestionRow {
        accepted_version: Some(version.clone()),
        ..row.settled(SuggestionState::Accepted, act)
    };
    let batch = batch.and(suggestion_settled(act, &at, &row)?);
    edited(&at.note, version, batch)
}

fn let_go(
    act: &Act,
    at: &AtHand,
    row: SuggestionRow,
    reason: Option<String>,
) -> Result<Answer, Refusal> {
    row.open()?;
    let row = SuggestionRow {
        reject_reason: reason,
        ..row.settled(SuggestionState::Rejected, act)
    };
    wrote(
        &SuggestionNamed {
            suggestion: row.suggestion,
        },
        suggestion_settled(act, at, &row)?,
    )
}

/// `notes.suggestion.reject`. One whose words are gone is let go as any other.
pub fn suggestion_reject(act: &Act, args: SuggestionRejectArgs) -> Result<Answer, Refusal> {
    if let Some(reason) = &args.reason {
        bounded(reason, MAX_REASON_BYTES, "the reason")?;
    }
    let (at, row) = act.standing::<SuggestionRow>(args.suggestion)?;
    let_go(act, &at, row, args.reason)
}

/// `notes.suggestion.withdraw`: for its writer alone.
pub fn suggestion_withdraw(act: &Act, args: SuggestionNamed) -> Result<Answer, Refusal> {
    let (at, row) = act.standing::<SuggestionRow>(args.suggestion)?;
    if row.by != act.cx.actor.id {
        return Err(not_allowed("only its own writer takes a suggestion back"));
    }
    let_go(act, &at, row, None)
}

/// `notes.head.read`. Every row it names is read by this act, so a page that holds it is told of each later change; the
/// token names them, so a long history costs no more than a short one.
pub fn head_read(act: &Act, args: NoteNamed) -> Result<Answer, Refusal> {
    let AtHand { note, live, token } = act.at_hand(args.note)?;
    let seen = act.with_edited(note.seen(Status::Active, None, false));
    let token = token.as_ref();
    let recent = token.map_or(&[][..], |token| &token.recent_suggestions);
    let mut suggestions = act.all_named::<SuggestionRow>(&note, token, recent);
    suggestions.sort_by_key(|row| Reverse(row.settled_at.unwrap_or(row.written)));
    let suggestions = suggestions.iter().map(|row| SuggestionPulse {
        suggestion_id: row.suggestion,
        state: row.as_read(&live).0,
        by: row.by,
        at: row.settled_at.unwrap_or(row.written),
    });
    let recent = token.map_or(&[][..], |token| &token.recent_requests);
    let mut requests = act.all_named::<RequestRow>(&note, token, recent);
    requests.sort_by_key(|row| Reverse(row.settled_at.unwrap_or(row.written)));
    let requests = requests.iter().map(|row| RequestPulse {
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
        revision: token.map_or(0, |token| token.revision),
        last_suggestion_id: token.and_then(|token| token.last_suggestion_id),
        last_request_id: token.and_then(|token| token.last_request_id),
        last_edit_version: token.and_then(|token| token.last_edit_version.clone()),
        suggestions: suggestions.collect(),
        requests: requests.collect(),
        version: live.version,
    })
}

/// `notes.attachment.view`. The note is shown to who is given its text whole, and with a version named, only where that
/// is one of its own line: to everybody else nothing of it is said, so nothing here stands on what is not yet proved.
pub fn attachment_view(act: &Act, args: AttachmentArgs) -> Result<Answer, Refusal> {
    let note = act.collab_note(args.note)?;
    let live = act.live_head(&note)?;
    if let Some(pin) = args.pin {
        let invalid = || {
            Refusal::new(
                words::ANCHOR_INVALID,
                "the version named is none of this note's",
            )
        };
        let pin = canonicalize_version(&pin)?;
        if pin.heads.is_empty() || !act.is_of_its_line(&note, &live.version, &pin) {
            return Err(invalid());
        }
        act.text_at(&note, Some(&pin)).map_err(|_| invalid())?;
    }
    let held = note.row.readers.is_some() || act.try_writer_only(&note)?;
    read(&NoteAttachmentView {
        note: note.id,
        kind: note.kind().to_owned(),
        place: note.row.place,
        shared_at_place: !held && note.row.place == act.cx.place,
        pin_valid: true,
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
            at: Version::default(),
            offset: 0,
            len: 0,
            runs: Vec::new(),
            left: None,
            right: None,
            before: String::new(),
        };
        let row = |state| RequestRow {
            request: who,
            note: who,
            by: who,
            for_whom: who,
            addressed: who,
            instruction: String::new(),
            mode: EditMode::Suggest,
            follows: None,
            written: Moment(1),
            anchor: anchor.clone(),
            asked_in_gen: 1,
            state,
            settled_at: None,
            answer: None,
            suggestion: None,
            applied_version: None,
            applied_by: None,
        };
        let token = |archived_gen| TokenRow {
            archived_gen,
            ..TokenRow::new(Moment(1))
        };
        let state = |state, token: Option<TokenRow>| row(state).beside(token.as_ref()).state;
        assert_eq!(
            state(RequestState::Open, Some(token(1))),
            RequestState::Open
        );
        assert_eq!(
            state(RequestState::Open, Some(token(2))),
            RequestState::Closed
        );
        assert_eq!(state(RequestState::Open, None), RequestState::Open);
        assert_eq!(
            state(RequestState::Applied, Some(token(2))),
            RequestState::Applied
        );
    }

    #[test]
    fn a_token_names_each_open_one_and_the_last_that_moved_and_grows_no_longer() {
        let id = |n: usize| Id::of(EDIT_REQUEST, &[&n.to_le_bytes()]);
        let mut token = TokenRow::new(Moment(1));
        for n in 0..1_000 {
            token.request_opened(id(n));
            token.suggestion_opened(id(n));
            if n != 7 {
                token.request_settled(id(n));
                token.suggestion_settled(id(n));
            }
        }
        assert_eq!(
            (&token.open_request_ids[..], &token.open_suggestion_ids[..]),
            (&[id(7)][..], &[id(7)][..])
        );
        assert_eq!(
            (token.recent_requests.len(), token.recent_suggestions.len()),
            (PULSES, PULSES)
        );
        assert_eq!(
            (token.recent_requests[0], token.recent_suggestions[1]),
            (id(999), id(998))
        );
        assert!(RequestRow::named_by(&token).contains(&id(7)));
        assert!(SuggestionRow::named_by(&token).contains(&id(7)));
        token.all_closed();
        assert_eq!(token.open_suggestion_ids, [id(7)]);
        assert_eq!(
            (
                token.recent_requests[0],
                token.open_request_ids.len(),
                token.archived_gen
            ),
            (id(7), 0, 1)
        );
        assert_eq!(token.recent_requests.len(), PULSES);
    }
}
