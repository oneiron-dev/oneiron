//! The policy in force for a note, against the real pack `notes`: its kinds, its Settings and its seal.

use super::dreamer::REPLY;
use super::gate::{home, owed_rows, page, pin};
use super::model::{self, Route, WORDS, candidates, unread};
use core_gate::core_body::part_a::memory::{DocumentEdited, EDIT_DOCUMENT, EditDocumentInput, PUT_RECORD};
use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, Source, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_claim_extraction::forms::{OwedState, SourceAt, UnreadWhy};
use pack_notes::forms::{CreateArgs, Created, EditArgs, Edited, KindArgs, KindNamed, NoteNamed, NoteState, Overrides};
use pack_notes::note_kinds::{Extraction, Level, Retention};
use pack_notes::verbs;
use proofs_host::{Build, Vault};
use serde::Serialize;
use serde::de::DeserializeOwned;

const POLICY: UnreadWhy = UnreadWhy::ExcludedByNotePolicy;

fn open() -> Vault {
    let build = Build::default().with_pack(pack_notes::declaration(), pack_notes::body());
    model::open(build, &[Route::Local], REPLY, pack_model_routing::body(), pack_claim_extraction::body())
}

fn call<O: DeserializeOwned>(v: &mut Vault, verb: Name, args: &impl Serialize) -> O {
    v.owner(verb, args, home())
}

fn write(v: &mut Vault, kind: &str, title: &str, text: &str, extraction: Option<Extraction>) -> (Id, RowKey) {
    let args = CreateArgs {
        kind: kind.into(),
        title: title.into(),
        text: text.into(),
        tags: vec![],
        about: vec![],
        overrides: Overrides { extraction, ..Overrides::default() },
        source: Some(Source::UserStated),
        written_from: vec![],
        origin: None,
    };
    let made: Created = call(v, verbs::CREATE, &args);
    (made.note, RowKey::by_id(TABLE_ENTITY, made.note))
}

/// Seal it: a note of conduct by its approval, any other by the plain seal.
fn seal(v: &mut Vault, kind: &str, note: Id) {
    let verb = if kind == "conduct" { verbs::APPROVE } else { verbs::SEAL };
    let _: NoteState = call(v, verb, &NoteNamed { note });
}

/// Nothing is owed for the note, and a read of it by name answers why.
#[track_caller]
fn kept_out(v: &mut Vault, key: &RowKey) -> SourceAt {
    v.ticks(4);
    assert!(page(v, home()).spans.is_empty(), "{:?}", page(v, home()));
    assert_eq!(owed_rows(v), 0);
    let source = pin(v, key.clone());
    unread(v, source.clone(), POLICY);
    source
}

/// The note is the one thing owed, and the model's reply over it gives one candidate.
#[track_caller]
fn read(v: &mut Vault, key: &RowKey) -> SourceAt {
    v.ticks(4);
    let spans = page(v, home()).spans;
    let [owed] = spans.as_slice() else { panic!("{spans:?}") };
    assert_eq!((&owed.source.key, owed.state), (key, OwedState::Owed));
    let source = owed.source.clone();
    let found = candidates(v, vec![source.clone()]);
    assert_eq!((found.candidates.len(), found.unread.len()), (1, 0), "{found:?}");
    assert_eq!(found.candidates[0].source, source);
    source
}

#[test]
fn an_observation_is_read_as_it_is_written() {
    let mut v = open();
    let (_, key) = write(&mut v, "observation", "Marsh log", WORDS, None);
    read(&mut v, &key);
}

#[test]
fn a_kind_read_after_its_seal_waits_for_the_seal_and_the_seal_alone_makes_it_owed() {
    for kind in ["research", "handoff", "reflection", "conduct"] {
        let mut v = open();
        let (note, key) = write(&mut v, kind, "Marsh log", WORDS, None);
        let before = kept_out(&mut v, &key);
        seal(&mut v, kind, note);
        // The seal is a row of its own: the note's row, and with it the pin, is the one from before.
        assert_eq!(read(&mut v, &key), before, "{kind}");
    }
}

#[test]
fn a_sealed_pads_scratch_lines_never_reach_the_model_and_the_quote_still_indexes_the_stored_text() {
    let mut v = open();
    let text = format!("[scratch] zz-scratch-zz\n{WORDS}\n[pin scratch] zz-pinned-zz");
    let (note, key) = write(&mut v, "scratchpad", "Pad", &text, None);
    kept_out(&mut v, &key);
    seal(&mut v, "scratchpad", note);
    let source = read(&mut v, &key);
    let found = candidates(&mut v, vec![source]);
    let span = &found.candidates[0].quote;
    assert_eq!(&text[span.start as usize..span.end as usize], "Ingrid moved the heron survey");
}

#[test]
fn a_diary_and_a_note_switched_off_are_never_read_sealed_or_not() {
    for (kind, set) in [
        ("diary", None),
        ("observation", Some(Extraction::Disabled)),
        ("observation", Some(Extraction::PrivateOnly)),
        ("research", Some(Extraction::Disabled)),
    ] {
        let mut v = open();
        let (note, key) = write(&mut v, kind, "Marsh log", WORDS, set);
        kept_out(&mut v, &key);
        seal(&mut v, kind, note);
        kept_out(&mut v, &key);
    }
}

#[test]
fn a_registered_kind_follows_its_row_then_the_setting_at_it() {
    let mut v = open();
    let args = KindArgs {
        kind: "field-log".into(),
        name: "Field log".into(),
        extraction: Extraction::AfterSeal,
        level: Level::Vault,
        retention: Retention::Durable,
        archive_after_days: None,
    };
    let _: KindNamed = call(&mut v, verbs::KIND_REGISTER, &args);
    let (_, key) = write(&mut v, "field-log", "Marsh log", WORDS, None);
    kept_out(&mut v, &key);
    let rows = v.rows_and_reopen();
    let (row, _) = rows.iter().find(|(key, _)| key.table == pack_notes::kinds::KIND).unwrap();
    let set = |v: &mut Vault, word: &str| {
        let at = RowSlot {
            key: Name::new("notes.kind.extraction"),
            kind: pack_notes::kinds::KIND,
            row: row.clone(),
            person: None,
        };
        let value = Value::Text(word.into());
        let answer: CallAnswer = v.owner_answer(SET_AT_ROW, &RowSlotValue { at, value }, home());
        v.done_or_confirmed(answer, &SET_AT_ROW);
    };
    set(&mut v, "allowed");
    let source = pin(&mut v, key.clone());
    assert_eq!(candidates(&mut v, vec![source.clone()]).candidates.len(), 1);
    set(&mut v, "disabled");
    unread(&mut v, source.clone(), POLICY);
    // The word for "as the kind says": back to the row's own default.
    set(&mut v, "kind");
    unread(&mut v, source, POLICY);
}

/// Two pins, two meanings: a source is pinned by its ROW's version, which an edit of the document alone leaves as it
/// was, so the row's version answers `SourceMoved` only once the row itself moved.
#[test]
fn a_source_is_pinned_by_the_row_and_not_by_the_document() {
    let mut v = open();
    let (note, key) = write(&mut v, "observation", "Marsh log", WORDS, None);
    let first = read(&mut v, &key);
    let edit = EditDocumentInput {
        entity: EntityId(note),
        offset: WORDS.len(),
        remove: 0,
        insert: " Then it rained.".into(),
        source: Source::UserStated,
        written_from: vec![],
    };
    let edited: DocumentEdited = v.owner_at(EDIT_DOCUMENT, &edit, home());
    let pinned = edited.version.unwrap().pin().unwrap();
    assert_eq!(pin(&mut v, key.clone()), first, "the document moved and the row did not");
    assert_eq!(candidates(&mut v, vec![first.clone()]).candidates.len(), 1);
    // The document's own pin is no row version: given as one, it names a source that is not there.
    unread(&mut v, SourceAt { key: key.clone(), version: pinned.0 }, UnreadWhy::SourceMoved);
    let _: Edited = call(&mut v, verbs::EDIT, &EditArgs { note, text: WORDS.into() });
}

/// A Record of `notes.note` with no fact at all is a note from before notes had a kind or a policy (`gate.rs` writes
/// those): read. One that carries facts is judged by them like an entity.
#[test]
fn a_record_note_is_judged_by_the_facts_it_carries() {
    let mut v = model::open(model::records(), &[Route::Local], REPLY, pack_model_routing::body(), pack_claim_extraction::body());
    let mut put = |case: u8, fields: &[(&str, &str)]| {
        let mut args = super::memory::record_input("", WORDS);
        args.kind = proofs_test_client::kinds::NOTE;
        args.origin = format!("case/{case}").into_bytes();
        args.fields = fields.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        let key: RowKey = v.owner_at(PUT_RECORD, &args, home());
        let source = pin(&mut v, key);
        candidates(&mut v, vec![source]).unread.first().map(|unread| unread.why)
    };
    assert_eq!(put(0, &[]), None);
    assert_eq!(put(1, &[("kind", "observation")]), None);
    assert_eq!(put(2, &[("kind", "diary")]), Some(POLICY));
    assert_eq!(put(3, &[("kind", "research")]), Some(POLICY));
    assert_eq!(put(4, &[("kind", "observation"), ("extraction", "never")]), Some(POLICY));
    assert_eq!(put(5, &[("kind", "observation"), ("extraction", "enabled")]), Some(POLICY));
}
