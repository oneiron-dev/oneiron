//! The writes on a note: its birth, its seal, its archive, its citations and the Dreamer's review. Each answers
//! ids, counts and states, never words: the Gate keeps a write's answer.

use super::hooks::SEALED_HEAD;
use super::jobs::AgedRow;
use super::note::{Note, ROW_KINDS, field, fields_of, hangs_on, note_key, row_kind};
use super::{Act, by_rule, no_such_note, wrote};
use crate::forms::{CiteArgs, Cited, ClaimNamed, CreateArgs, Created, NoteNamed, NoteState, ReviewArgs, Status, UnciteArgs, Verdict};
use crate::forms::{DiaryReadsCleared, EditArgs, Edited};
use crate::dreamer_note_text::dreamer_note_text;
use crate::note_edit::changed_span;
use crate::note_kinds::{
    Level, NoteOverrides, check_overrides, note_defaults,
};
use crate::note_lifecycle::{
    EditAction, archive_or_restore_allowed, edit_action, seal_allowed,
};
use crate::note_write_floor::check_note_birth;
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::{DocumentId, OpId, TextChange, TextCursor, Version};
use core_pack_api::rows::memory::{ClaimId, EntityId, NewEntity, TABLE_ENTITY, WriterClass, claim_key, entity_id};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use core_pack_api::Answer;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The most tags, targets, sources or cited claims one call names, and the most bytes of a title or a tag: ceilings
/// that keep the process alive, set high; no policy. A note's text has no ceiling here (`notes.note.max_bytes`).
pub const NAMED_AT_MOST: usize = 4096;
pub const TITLE_BYTES_AT_MOST: usize = 65_536;

fn within(count: usize, what: &str) -> Result<(), Refusal> {
    if count > NAMED_AT_MOST {
        return Err(by_rule(&format!("one call names at most {NAMED_AT_MOST} {what}")));
    }
    Ok(())
}

/// The bytes of a text a call would write on a note, where `notes.note.max_bytes` in force lets it.
fn within_the_cap(act: &Act, text: &str) -> Result<u64, Refusal> {
    let bytes = text.len() as u64;
    let cap = act.setting_int(&keys::NOTE_MAX_BYTES).unwrap_or(i64::MAX);
    if i64::try_from(bytes).map_or(true, |bytes| bytes > cap) {
        let key = keys::NOTE_MAX_BYTES;
        let why = format!("the note has {bytes} bytes; {key} in force is {cap}");
        return Err(Refusal::new(words::TOO_LONG, why));
    }
    Ok(bytes)
}

/// What makes a citation one of its own: its note, its act.
const CITATION: Purpose = Purpose::new("notes.citation");

/// The seal of a note: the version of its head when it was sealed, where the core's text door gave one, and when.
/// A granted seal (`notes.approve`) also names who approved it, and if an approved fork later replaces this note,
/// `superseded_by` names that successor so this note is never restored alongside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealRow {
    pub version: Option<Version>,
    pub at: Moment,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_by: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<Id>,
}

/// A citation: the passage between two cursors of the note's document at a version, and the claims cited there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitationRow {
    pub version: Version,
    pub from: TextCursor,
    pub to: TextCursor,
    pub claims: Vec<ClaimNamed>,
    /// The version (the row's) of each cited claim when it was cited: a claim that moved since is stale.
    pub cited_at: Vec<Id>,
}

/// Keys in `notes.read_record` cleared by a note's writer when the row itself could not be deleted
/// outright (an open recorded at a wider place than the clear, or a legacy `notes.review.next` row).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClearedReadsRow {
    pub keys: Vec<Vec<u8>>,
}

/// The Dreamer's verdict on a note at one text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewRow {
    pub text_read: Id,
    pub verdict: u8,
    pub importance: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
}

pub fn verdict_number(verdict: Verdict) -> u8 {
    match verdict {
        Verdict::Promote => 0,
        Verdict::Extract => 1,
        Verdict::Skip => 2,
    }
}

/// A place as a part of an origin: its stored form, which ends where it ends (each field has one length or says it).
pub(super) fn place_bytes(place: &core_pack_api::rows::scope::Place) -> Vec<u8> {
    postcard::to_allocvec(place).unwrap_or_default()
}

pub(super) struct NoteWrite {
    pub origin: Vec<u8>,
    pub place: Place,
    pub title: String,
    pub text: String,
    pub fields: BTreeMap<String, String>,
    pub source: Source,
    pub written_from: Vec<RowKey>,
}

impl Act<'_> {
    // The row kind fixes who may read the note for its lifetime, even after a kind setting changes.
    pub(super) fn put_note(&self, stored_as: &Name, write: NoteWrite) -> Result<(Id, Batch), Refusal> {
        let new = NewEntity {
            origin: write.origin,
            place: write.place,
            label: write.title,
            fields: write.fields,
            level: level::PRIVATE,
            document: Some(write.text),
            source: write.source,
            written_from: write.written_from,
        };
        let (EntityId(note), batch) = self.core.memory().put_entity(
            self.view,
            self.kind(stored_as),
            &self.write_context(),
            new,
        )?;
        Ok((note, batch))
    }

    fn written_pin(&self, note: Id, batch: &Batch) -> Option<OpId> {
        self.core.memory().version_written(self.view, batch, EntityId(note))?.pin()
    }

    /// The origin of a note: the caller's own name for it, kept apart per caller and per place (a note is placed:
    /// the same name at another place is another note, never a put on the first place's), or the act.
    pub fn origin_of(&self, named: Option<&[u8]>) -> Vec<u8> {
        match named {
            Some(origin) => [b"named/".as_slice(), &self.cx.actor.id.to_stored(), &place_bytes(&self.cx.place), origin].concat(),
            None => [b"act/".as_slice(), &self.cx.act.to_stored()].concat(),
        }
    }

    /// A row that hangs on a note, written by Memory's move from the note: its readers are the note's.
    pub fn put_on_note<T: Serialize>(&self, kind: Name, note: &Note, part: &str, row: &T) -> Result<Batch, Refusal> {
        let draft = Draft::in_form(hangs_on(kind.clone(), note.id, part), kind.clone(), note.row.place, row).map_err(|_| by_rule("the row does not encode"))?;
        self.core.memory().put_table_row(
            self.view,
            self.kind(&kind),
            &self.write_context(),
            draft,
            &[note_key(note.id)],
        )
    }
}

const MAX_LISTED_KINDS: usize = 32;

fn unknown_kind(act: &Act, kind: &str) -> Refusal {
    let mut names: Vec<_> = act.kind_names()
        .filter(|kind| act.kind_in_force(kind, &act.cx.place).is_some())
        .collect();
    names.sort();
    let (listed, rest) = names.split_at(names.len().min(MAX_LISTED_KINDS));
    let mut why = format!("no kind of note {kind:?} is in force here");
    if !listed.is_empty() {
        why.push_str(". In force: ");
        why.push_str(&listed.join(", "));
    }
    if !rest.is_empty() {
        why.push_str(&format!(", and {} more", rest.len()));
    }
    why.push_str(" (notes.kind.list gives each with its defaults). ");
    why.push_str(match act.writer().class {
        WriterClass::Human => "Register a new kind with notes.kind.register.",
        _ => "A new kind is registered by a person, or by a pack under its own name.",
    });
    Refusal::new(words::KIND_UNKNOWN, why)
}

/// `notes.create`. It asks no model and waits for none (NOTE-I1): only an agent's own note can have a shortest length
/// (`notes.auto.min_chars`, not set by default), and only here, at its birth.
pub fn create(act: &Act, args: CreateArgs) -> Result<Answer, Refusal> {
    within(args.tags.len(), "tags")?;
    within(args.about.len(), "targets")?;
    within(args.written_from.len(), "sources")?;
    if args.title.len() > TITLE_BYTES_AT_MOST || args.tags.iter().any(|tag| tag.len() > TITLE_BYTES_AT_MOST) || args.origin.as_ref().is_some_and(|origin| origin.len() > TITLE_BYTES_AT_MOST) {
        return Err(by_rule(&format!("a title, a tag and an origin hold at most {TITLE_BYTES_AT_MOST} bytes each")));
    }
    let kind = act
        .kind_in_force(&args.kind, &act.cx.place)
        .ok_or_else(|| unknown_kind(act, &args.kind))?;
    let overrides: NoteOverrides = args.overrides.into();
    check_overrides(&overrides).map_err(|_| by_rule("days are named exactly with an archive_after_days override, and are positive"))?;
    let in_force = note_defaults(kind, &overrides);
    let bytes = within_the_cap(act, &args.text)?;
    let min_chars = act
        .setting_int(&keys::AUTO_MIN_CHARS)
        .map_or(0, |n| u64::try_from(n).unwrap_or(0));
    let by_agent = act.writer().class == WriterClass::Agent;
    check_note_birth(by_agent, Some(&in_force), min_chars, &args.text).map_err(|_| Refusal::new(words::TOO_SHORT, format!("an agent's own note holds at least {min_chars} characters at its birth ({})", keys::AUTO_MIN_CHARS)))?;
    // A note of this pack named as a source is one this reader is given by this pack's own reads: another writer's
    // locked note is no source (FIX 9953). Every other source is Memory's to judge.
    for source in args.written_from.iter().filter(|source| source.table == TABLE_ENTITY) {
        let is_a_note = act.core
            .memory()
            .read_row(act.view, source)
            .is_some_and(|row| ROW_KINDS.contains(&row.kind));
        if is_a_note && Id::from_stored(&source.key).is_none_or(|note| act.note(note).is_err()) {
            return Err(no_such_note());
        }
    }
    let origin = act.origin_of(args.origin.as_deref());
    // The same origin is the same note: a landing that runs again answers the note that stands and writes nothing.
    // The origin names it under either kind of row (its level in force may have moved since its birth).
    if args.origin.is_some() {
        for stored_as in &ROW_KINDS {
            let EntityId(stands) = entity_id(stored_as, &origin);
            if let Ok(note) = act.note_whoever_wrote_it(stands) {
                let head = DocumentId::head(EntityId(note.id));
                let read = act.core
                    .memory()
                    .read_at(act.view, head, None)
                    .ok_or_else(no_such_note)?;
                let bytes = read.text.len() as u64;
                let pin = read.version.pin();
                return wrote(&Created { note: note.id, bytes, pin }, Batch::new());
            }
            act.not_archived(stands)?;
        }
    }
    let stored_as = row_kind(in_force.level == Level::WriterOnly);
    let write = NoteWrite {
        origin,
        place: act.cx.place,
        title: args.title,
        text: args.text,
        fields: fields_of(&args.kind, &args.tags, &args.about, &overrides, None),
        source: source_at_birth(act.writer().class, args.source),
        written_from: args.written_from,
    };
    let (note, batch) = act.put_note(&stored_as, write)?;
    let pin = act.written_pin(note, &batch);
    wrote(&Created { note, bytes, pin }, batch)
}

/// The label a note's first text is written under. A label the caller names stands as given, `Observed` among them:
/// Memory judges whether it fits its writer. Where none is named the label is the proved writer's own statement (a
/// form is not told who writes, the body is): a person's `UserStated`, an agent's `Generated`, the labels [`edit`]
/// writes for the same two, so that a reader who proves who said a note's words
/// (`MemoryCalls::document_authorship`) can. Any other writer's is `Observed`.
fn source_at_birth(writer: WriterClass, given: Option<Source>) -> Source {
    match given {
        Some(explicit) => explicit,
        None => match writer {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            WriterClass::Outside | WriterClass::Core | WriterClass::Machine => Source::Observed,
        },
    }
}

/// `notes.edit`: a note's whole text, written anew as one change of its document. What the old text and the new share
/// at their two ends keeps its characters, so a citation there stays on its words. The entity's row is not written, so
/// its title, kind, tags and writer stay, and the earlier text stays readable at its pin. It reaches the notes this
/// caller reads by name (a writer-only note is its writer's alone) and, as every edit, no sealed head.
pub fn edit(act: &Act, args: EditArgs) -> Result<Answer, Refusal> {
    let Ok(note) = act.note(args.note) else {
        let (archived, restore) = (act.archived_note(args.note), verbs::RESTORE);
        let why = format!("the note is archived: take it back with {restore} to edit it");
        return Err(archived.map_or_else(no_such_note, |_| Refusal::new(words::ARCHIVED, why)));
    };
    let (status, approval) = act.seal_info(note.id);
    let action = edit_action(status == Status::Sealed, approval.is_some());
    if action == EditAction::RefuseSealed {
        return Err(Refusal::new(words::SEALED, SEALED_HEAD));
    }
    let bytes = within_the_cap(act, &args.text)?;
    let head = DocumentId::head(EntityId(note.id));
    let read = act.core.memory().read_at(act.view, head, None).ok_or_else(no_such_note)?;
    let Some((from, to, insert)) = changed_span(&read.text, &args.text) else {
        return wrote(&Edited { note: note.id, bytes, pin: read.version.pin() }, Batch::new());
    };
    let source = match act.writer().class {
        WriterClass::Human => Source::UserStated,
        WriterClass::Agent => Source::Generated,
        _ => Source::ToolOutput,
    };
    if action == EditAction::ForkDraft {
        // Approval replaces the parent later. Until then keep its head and its readers intact.
        let mut fields = note.copied_fields(None);
        fields.insert(field::FORK_OF.to_owned(), note.id.to_hex());
        let write = NoteWrite {
            origin: act.origin_of(None),
            place: note.row.place,
            title: note.body.label,
            text: args.text,
            fields,
            source,
            written_from: act.core.memory().sources_of(act.view, &note_key(note.id))
                .map_or_else(Vec::new, |s| s.shown),
        };
        let (fork, batch) = act.put_note(&note.row.kind, write)?;
        let pin = act.written_pin(fork, &batch);
        return wrote(&Edited { note: fork, bytes, pin }, batch);
    }
    let change = TextChange {
        from: read.cursor(from),
        to: read.cursor(to),
        insert: insert.to_owned(),
    };
    let (version, batch) = act.core.memory().edit(
        act.view,
        act.kind(&note.row.kind),
        &act.write_context(),
        head,
        &read.version,
        vec![change],
        source,
        &[],
    )?;
    wrote(&Edited { note: note.id, bytes, pin: version.pin() }, batch)
}

/// `notes.seal`: the head and its version are frozen once (FIX 2401): sealing a sealed note keeps the first seal.
/// Notes of a kind whose `notes.kind.seal` in force is `granted` are refused here and name `notes.approve`.
pub fn seal(act: &Act, args: NoteNamed) -> Result<Answer, Refusal> {
    let note = act.note(args.note)?;
    if !seal_allowed(act.kind_defaults_of(&note)?.seal) {
        return Err(Refusal::new(
            words::APPROVAL_REQUIRED,
            format!("notes of kind {:?} need a granted seal: call {}", note.kind(), verbs::APPROVE),
        ));
    }
    let state = NoteState { note: note.id, status: Status::Sealed };
    if act.sealed(note.id) {
        return wrote(&state, Batch::new());
    }
    let version = act.core
        .memory()
        .read_at(act.view, DocumentId::head(EntityId(note.id)), None)
        .map(|read| read.version);
    let row = SealRow {
        version,
        at: act.cx.at,
        approved_by: None,
        superseded_by: None,
    };
    wrote(&state, act.put_on_note(kinds::SEAL, &note, "/seal", &row)?)
}

/// `notes.approve`: sets a note's granted seal (held by the vault's Owner and whoever a Grant names for it at
/// the note's place). When the note is a draft fork of an approved note, approving it supersedes and archives
/// the current approved note of that lineage in the same batch so one note never has two approved texts.
pub fn approve(act: &Act, args: NoteNamed) -> Result<Answer, Refusal> {
    let note = act.note(args.note)?;
    let state = NoteState { note: note.id, status: Status::Sealed };
    if act.approval(note.id).is_some() {
        return wrote(&state, Batch::new());
    }
    let version = act
        .seal_row(note.id)
        .and_then(|s| s.version)
        .or_else(|| {
            let head = DocumentId::head(EntityId(note.id));
            act.core.memory().read_at(act.view, head, None).map(|read| read.version)
        });
    let approved_by = act
        .core
        .settled_by()
        .into_iter()
        .next()
        .unwrap_or(act.cx.actor.id);
    let seal = SealRow {
        version,
        at: act.cx.at,
        approved_by: Some(approved_by),
        superseded_by: None,
    };
    let mut batch = act.put_on_note(kinds::SEAL, &note, "/seal", &seal)?;
    if let Some(parent) = note.fork_of() {
        batch = supersede(act, batch, parent, note.id)?;
    }
    wrote(&state, batch)
}

// Sibling drafts may race. Replace the current approved descendant of the fork's parent.
fn supersede(act: &Act, mut batch: Batch, mut parent: Id, successor: Id) -> Result<Batch, Refusal> {
    let mut seen = BTreeSet::new();
    while seen.insert(parent) && seen.len() <= 1024 {
        match act.seal_row(parent).and_then(|row| row.superseded_by) {
            Some(next) if next != successor => parent = next,
            _ => break,
        }
    }
    if parent == successor {
        return Ok(batch);
    }
    let replacement = || act.seal_row(parent).map(|seal| SealRow {
        superseded_by: Some(successor),
        ..seal
    });
    if let Ok(prev) = act.note_whoever_wrote_it(parent) {
        if let Some(seal) = replacement() {
            batch = batch.and(act.put_on_note(kinds::SEAL, &prev, "/seal", &seal)?);
        }
        batch = batch.and(act.core.memory().archive(
            act.view,
            &act.write_context(),
            &note_key(parent),
        )?);
    } else if let Some(prev) = act.archived_note(parent)
        && let Some(seal) = replacement()
    {
        let key = hangs_on(kinds::SEAL, parent, "/seal");
        let draft = Draft::in_form(key, kinds::SEAL, prev.row.place, &seal)
            .map_err(|_| by_rule("the seal row does not encode"))?;
        batch = batch.put(draft);
    }
    Ok(batch)
}

/// `notes.archive`: Memory's archive mark. The note is out of the lists and the search, and stays.
/// Archiving an approved note requires `notes.approve` at its place; a draft or writer-sealed note passes as today.
pub fn archive(act: &Act, args: NoteNamed) -> Result<Answer, Refusal> {
    let note = act.note(args.note)?;
    if !archive_or_restore_allowed(act.approval(note.id).is_some(), act.can_approve()) {
        return Err(Refusal::new(
            words::APPROVAL_REQUIRED,
            format!(
                "only a holder of {} at the note's place may archive an approved note",
                verbs::APPROVE
            ),
        ));
    }
    wrote(
        &NoteState { note: note.id, status: Status::Archived },
        act.core.memory().archive(act.view, &act.write_context(), &note_key(note.id))?,
    )
}

/// `notes.restore`: the archive mark goes. One answer where no archived note of that id is the caller's to read.
/// Restoring an approved note requires `notes.approve` at its place; a superseded approved note cannot be restored.
pub fn restore(act: &Act, args: NoteNamed) -> Result<Answer, Refusal> {
    let key = note_key(args.note);
    let row = act.core.memory().read_archived_row(act.view, &key).ok_or_else(no_such_note)?;
    let note = act.note_from(&key, row).ok_or_else(no_such_note)?;
    if act.writer_only(&note) && note.row.stamp.who != act.cx.actor.id {
        return Err(no_such_note());
    }
    if let Some(seal) = act.seal_row(note.id) {
        if seal.superseded_by.is_some() {
            return Err(by_rule(
                "this approved note was replaced by a newer approved fork and cannot be restored",
            ));
        }
        if !archive_or_restore_allowed(seal.approved_by.is_some(), act.can_approve()) {
            return Err(Refusal::new(
                words::APPROVAL_REQUIRED,
                format!(
                    "only a holder of {} at the note's place may restore an approved note",
                    verbs::APPROVE
                ),
            ));
        }
    }
    let mut batch = act.core.memory().restore(act.view, &act.write_context(), &key)?;
    // A note the job archived: its time counts from this restore, so the next run does not archive it at once.
    if let Some(aged) = act.view.get(&hangs_on(kinds::AGED, note.id, "/aged")).and_then(|row| row.read_in_form::<AgedRow>().ok()) {
        batch = batch.put(act.aged_draft(&note, &AgedRow { restored_at: Some(act.cx.at), proposed_at: None, proposed_days: None, ..aged })?);
    }
    wrote(&NoteState { note: note.id, status: act.status(note.id) }, batch)
}

/// `notes.cite`: a citation at an anchor of the core's. The cursors must be places of the note's document at the
/// version named, and each claim one the caller is shown.
pub fn cite(act: &Act, args: CiteArgs) -> Result<Answer, Refusal> {
    within(args.claims.len(), "cited claims")?;
    let note = act.note(args.note)?;
    // The core's text door: a read of the document at the version the caller pinned.
    let read = act.core
        .memory()
        .read_at(act.view, DocumentId::head(EntityId(note.id)), Some(&args.version))
        .ok_or_else(|| by_rule("the note's document gives no read at that version"))?;
    let (Some(from), Some(to)) = (read.offset(&args.from), read.offset(&args.to)) else { return Err(by_rule("a cursor is no place of the note's document at that version")) };
    if from > to || args.claims.is_empty() {
        return Err(by_rule("a citation names a passage from its start to its end, and at least one claim"));
    }
    let mut cited_at = Vec::with_capacity(args.claims.len());
    for claim in &args.claims {
        let row = act.core
            .memory()
            .read_row(act.view, &claim_key(EntityId(claim.subject), ClaimId(claim.claim)))
            .ok_or_else(|| by_rule("a cited claim is not shown at this place"))?;
        cited_at.push(row.version());
    }
    let citation = Id::of(CITATION, &[&note.id.to_stored(), &act.cx.act.to_stored()]);
    let row = CitationRow { version: args.version, from: args.from, to: args.to, claims: args.claims, cited_at };
    let part = format!("/cite/{}", citation.to_hex());
    wrote(&Cited { note: note.id, citation }, act.put_on_note(kinds::CITATION, &note, &part, &row)?)
}

/// `notes.uncite`: the citation's row goes.
pub fn uncite(act: &Act, args: UnciteArgs) -> Result<Answer, Refusal> {
    let note = act.note(args.note)?;
    let key = hangs_on(kinds::CITATION, note.id, &format!("/cite/{}", args.citation.to_hex()));
    act.view.get(&key).ok_or_else(|| by_rule("the note has no such citation"))?;
    wrote(&NoteNamed { note: note.id }, Batch::new().delete(key))
}

/// `notes.review.record`: the Dreamer's verdict on one note at the text it read. A newer review replaces it.
pub fn review_record(act: &Act, args: ReviewArgs) -> Result<Answer, Refusal> {
    let note = act.note_whoever_wrote_it(args.note)?;
    // A review is of a text `notes.review.next` gave: a note whose extraction in force keeps the Dreamer out
    // (a diary; a pad or a handoff before its seal) takes none, from a holder of the power either.
    let text = act.text_of(note.id)?;
    let Some(read) = dreamer_note_text(&text, act.defaults_of(&note).extraction, act.sealed(note.id), note.is_pad()) else {
        return Err(by_rule("the note's extraction in force keeps the Dreamer out: it takes no review"));
    };
    // A review is bound to the text `notes.review.next` gives for the note as it stands, computed again here: a
    // review of a text nobody was given, or of a text the note no longer has, is refused, and the note is asked again.
    if args.text_read != super::reads::text_read_of(&read) {
        return Err(by_rule("the review names another text than notes.review.next gives for this note as it stands: ask for the note again"));
    }
    let row = ReviewRow { text_read: args.text_read, verdict: verdict_number(args.verdict), importance: args.importance, topic: args.topic };
    wrote(&NoteNamed { note: note.id }, act.put_on_note(kinds::REVIEW, &note, "/review", &row)?)
}

/// `notes.diary.clear_reads`: clears the recorded opens of one note, for its writer alone. Every
/// `notes.read_record` row of this note inside the call's place is deleted outright; any record of
/// this note that cannot be deleted here (an open recorded at a wider place than the clear, or an
/// older version's shared `notes.review.next` row) is marked cleared on the note itself so
/// `notes.diary.reads` no longer returns it, leaving every other note's records and every
/// `notes.archived.view` row untouched.
pub fn diary_clear_reads(act: &Act, args: NoteNamed) -> Result<Answer, Refusal> {
    let note = act.note(args.note)?;
    let writer = note.row.stamp.who;
    if writer != act.cx.actor.id {
        return Err(no_such_note());
    }
    let handed_from = act.review_handed_from(&note);
    let mut cleared_keys = act.cleared_read_keys(note.id);
    let mut to_delete = Vec::new();
    let mut cleared: u64 = 0;
    let mut marked_more = false;
    for (key, row) in super::reads::read_records_for_note(act.view, note.id) {
        if cleared_keys.contains(&key) {
            continue;
        }
        let seen = super::reads::record_for_the_writer(note.id, writer, handed_from, &row);
        if seen.is_none() {
            continue;
        }
        cleared += 1;
        let own_row = super::reads::recorded_read(&row)
            .is_some_and(|(read_note, reason, _)| read_note == note.id && reason.is_some());
        if own_row && row.place.is_inside(&act.cx.place) {
            to_delete.push(RowKey::new(kinds::READ_RECORD, key));
        } else {
            cleared_keys.insert(key);
            marked_more = true;
        }
    }
    let mut batch = if marked_more {
        let row = ClearedReadsRow {
            keys: cleared_keys.into_iter().collect(),
        };
        act.put_on_note(kinds::READS_CLEARED, &note, "/reads_cleared", &row)?
    } else {
        Batch::new()
    };
    for key in to_delete {
        batch = batch.delete(key);
    }
    let answer = DiaryReadsCleared {
        note: note.id,
        cleared,
    };
    wrote(&answer, batch)
}

#[cfg(test)]
mod source_at_birth_tests {
    use super::*;

    #[test]
    fn a_label_left_out_is_the_writers_own_and_a_named_one_stands() {
        let writers = [
            (WriterClass::Human, Source::UserStated),
            (WriterClass::Agent, Source::Generated),
            (WriterClass::Outside, Source::Observed),
        ];
        for (writer, own) in writers {
            assert_eq!(source_at_birth(writer, None), own, "{writer:?}");
            for named in [
                Source::Observed,
                Source::UserStated,
                Source::Generated,
                Source::Inferred,
                Source::Imported,
                Source::ToolOutput,
            ] {
                assert_eq!(source_at_birth(writer, Some(named)), named, "{writer:?}");
            }
        }
    }
}
