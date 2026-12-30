//! End-to-end tests through `proofs_host::Vault` for `Subject::Named` resolution in
//! `consolidate.settle`.

use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput};
use core_memory::contact::KIND_CONTACT;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::memory::{
    EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass, claim_of_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{DocumentForm, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_memory_consolidation::forms::{
    ByteSpan, Candidate, Cited, ItemOutcome, MadeFrom, RefusedWhy, SettleAsked, Settled, SourceAt,
    Speaker, Subject,
};
use pack_memory_consolidation::{body, declaration, verbs};
use proofs_host::{Build, Vault, decode, done};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const TEST_PURPOSE: Purpose = Purpose::new("consolidate.named.test");
const NOTES_NOTE: Name = Name::new("notes.note");
const NOTES_PUT: Name = Name::new("notes.put");

fn home() -> Place {
    Place::whole_world(Id::of(TEST_PURPOSE, &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST_PURPOSE, &[b"elsewhere"]))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PutNote {
    origin: Vec<u8>,
    label: String,
    text: String,
}

struct EntityNotes(Declaration);

fn entity_notes_pack() -> (Declaration, EntityNotes) {
    let mut d = Declaration::new(Name::new("notes"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(
        NOTES_NOTE,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )];
    d.effects = vec![EffectDecl {
        name: Name::new("notes.rows"),
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        NOTES_PUT,
        Name::new("notes.form.put"),
        Name::new("notes.form.put_out"),
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[Name::new("notes.rows")],
    )];
    d.grant_asked.powers = [NOTES_PUT].into_iter().collect();
    (d.clone(), EntityNotes(d))
}

impl CompiledBody for EntityNotes {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name != &NOTES_PUT {
            return Err(Refusal::new(Name::new("notes.unknown"), "unknown verb"));
        }
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(Name::new("notes.bad_input"), "bad frame"))?;
        let args: PutNote = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(Name::new("notes.bad_input"), "bad args"))?;
        let wcx = WriteContext {
            writer: core.memory().writer().unwrap_or(Writer {
                id: cx.actor.id,
                class: WriterClass::Outside,
            }),
            at: cx.at,
        };
        let new = NewEntity {
            origin: args.origin,
            place: cx.place,
            label: args.label,
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            document: Some(args.text),
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let (id, batch) = core
            .memory()
            .put_entity(view, &self.0.kinds[0], &wcx, new)?;
        let key = RowKey::by_id(TABLE_ENTITY, id.0);
        Ok(Answer {
            output: postcard::to_allocvec(&key).expect("plain"),
            batch,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn vault() -> Vault {
    let (notes_decl, notes_body) = entity_notes_pack();
    let build = Build::default()
        .with_pack(notes_decl.clone(), notes_body)
        .with_pack(declaration(), body());
    let mut v = Vault::open(build);
    v.install(&notes_decl);
    v.install(&declaration());
    v
}

fn contact(v: &mut Vault, origin: &str, label: &str, place: Place) -> EntityId {
    let input = PutEntityInput {
        kind: KIND_CONTACT,
        origin: origin.as_bytes().to_vec(),
        label: label.into(),
        fields: BTreeMap::new(),
        level: level::PRIVATE,
        written_from: Vec::new(),
    };
    let frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&input).expect("plain"),
        ..ActInput::default()
    };
    let key: RowKey = decode(&done(v.call(None, PUT_ENTITY, frame, place), &PUT_ENTITY).0);
    EntityId(Id::from_stored(&key.key).expect("entity id"))
}

fn note_entity(v: &mut Vault, origin: &str, label: &str, text: &str, place: Place) -> RowKey {
    let key: RowKey = v.owner(
        NOTES_PUT,
        &PutNote {
            origin: origin.as_bytes().to_vec(),
            label: label.into(),
            text: text.into(),
        },
        place,
    );
    assert_eq!(key.table, TABLE_ENTITY);
    key
}

fn row_of(v: &mut Vault, key: &RowKey) -> Row {
    v.rows_and_reopen()
        .into_iter()
        .find(|(k, _)| k == key)
        .expect("row exists")
        .1
}

#[allow(clippy::too_many_arguments)]
fn named_candidate(
    v: &mut Vault,
    place: Place,
    source: &RowKey,
    text: &str,
    kind: &str,
    name: &str,
    predicate: &str,
    value: &str,
) -> Candidate {
    let at = SourceAt {
        key: source.clone(),
        version: row_of(v, source).version(),
    };
    let span = ByteSpan {
        start: 0,
        end: text.len() as u32,
    };
    Candidate {
        source: at.clone(),
        place,
        text_row: source.clone(),
        passage: span,
        quote: span,
        whitespace_folded: false,
        subject: Subject::Named {
            kind: kind.into(),
            name: name.into(),
        },
        predicate: predicate.into(),
        value: value.into(),
        confidence: 900,
        speaker: Speaker::Person,
        imported: false,
        made_from: MadeFrom::Model,
        hints: Vec::new(),
        evidence: vec![Cited {
            text: at,
            quote: span,
            whitespace_folded: false,
        }],
        witnesses: Vec::new(),
    }
}

#[test]
fn settle_resolves_named_subject_to_matching_or_source_entity() {
    let mut v = vault();

    // 1. Unique case-folded (kind, name) match at cx.place binds the matching entity.
    let ingrid = contact(&mut v, "ingrid-1", "Ingrid", home());
    let rec_text = "Ingrid moved the heron survey to Tuesday.";
    let rec = v.keep_record(rec_text, home());
    let c_matched = named_candidate(
        &mut v,
        home(),
        &rec,
        rec_text,
        "person",
        "ingrid",
        "fact.moved",
        "the heron survey",
    );

    // 2. When no entity matches (kind, name) at cx.place, fall back to a shown TABLE_ENTITY source.
    let note_text = "Astrid scheduled the marsh inspection for Wednesday.";
    let note_key = note_entity(&mut v, "field-log-1", "Field Log", note_text, home());
    let note_id = EntityId(Id::from_stored(&note_key.key).expect("note entity id"));
    let c_fallback = named_candidate(
        &mut v,
        home(),
        &note_key,
        note_text,
        "person",
        "Astrid",
        "fact.scheduled",
        "marsh inspection",
    );

    // 3. When BOTH a unique matching entity and a TABLE_ENTITY source exist, matching entity wins.
    let note2_text = "Ingrid confirmed the boat booking.";
    let note2_key = note_entity(&mut v, "field-log-2", "Boat Log", note2_text, home());
    let c_prefers_match = named_candidate(
        &mut v,
        home(),
        &note2_key,
        note2_text,
        "person",
        "INGRID",
        "fact.confirmed",
        "boat booking",
    );

    let settled: Settled = v.owner(
        verbs::SETTLE,
        &SettleAsked {
            candidates: vec![c_matched, c_fallback, c_prefers_match],
        },
        home(),
    );
    assert_eq!(settled.items.len(), 3, "{settled:?}");

    let claim0 = match &settled.items[0].outcome {
        ItemOutcome::NewClaim { claim } => claim,
        other => panic!("expected matched entity claim, got {other:?}"),
    };
    assert_eq!(claim_of_key(claim0).expect("claim key").0, ingrid);

    let claim1 = match &settled.items[1].outcome {
        ItemOutcome::NewClaim { claim } => claim,
        other => panic!("expected source entity fallback claim, got {other:?}"),
    };
    assert_eq!(claim_of_key(claim1).expect("claim key").0, note_id);

    let claim2 = match &settled.items[2].outcome {
        ItemOutcome::NewClaim { claim } => claim,
        other => panic!("expected unique matching entity over source entity, got {other:?}"),
    };
    assert_eq!(claim_of_key(claim2).expect("claim key").0, ingrid);
}

#[test]
fn settle_still_refuses_named_subject_when_no_entity_exists_at_place() {
    let mut v = vault();

    // Entity with the same name exists only at another place: place isolation must hold.
    let _other_place_maren = contact(&mut v, "maren-elsewhere", "Maren", elsewhere());

    // Two matching entities at cx.place make the name ambiguous (not unique).
    let _soren_a = contact(&mut v, "soren-a", "Soren", home());
    let _soren_b = contact(&mut v, "soren-b", "Soren", home());

    let rec_none_text = "Maren prefers dark roast coffee.";
    let rec_none = v.keep_record(rec_none_text, home());
    let c_none = named_candidate(
        &mut v,
        home(),
        &rec_none,
        rec_none_text,
        "person",
        "Maren",
        "fact.prefers",
        "dark roast coffee",
    );

    let rec_ambig_text = "Soren lives in Bergen.";
    let rec_ambig = v.keep_record(rec_ambig_text, home());
    let c_ambig = named_candidate(
        &mut v,
        home(),
        &rec_ambig,
        rec_ambig_text,
        "person",
        "soren",
        "fact.lives_in",
        "Bergen",
    );

    let settled: Settled = v.owner(
        verbs::SETTLE,
        &SettleAsked {
            candidates: vec![c_none, c_ambig],
        },
        home(),
    );
    assert_eq!(settled.items.len(), 2, "{settled:?}");
    assert_eq!(
        settled.items[0].outcome,
        ItemOutcome::Refused {
            why: RefusedWhy::SubjectNotAnEntity
        },
        "no matching entity at cx.place and TABLE_RECORD source must refuse SubjectNotAnEntity"
    );
    assert_eq!(
        settled.items[1].outcome,
        ItemOutcome::Refused {
            why: RefusedWhy::SubjectNotAnEntity
        },
        "ambiguous (non-unique) named entity with TABLE_RECORD source must refuse SubjectNotAnEntity"
    );
}
