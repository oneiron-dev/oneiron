//! Security & visibility tests for indexed `notes.list` (`about = Some(target)`):
//! 1. Filtering by kind and place runs before visibility judgement and served-row recording, so
//!    `notes.list` never logs `memory.owner_access` and never taints served rows or `served_floor`
//!    with notes from other places or non-note entities in `memory.entity`.
//! 2. `PresenceState::Sealed` notes are excluded for both the Owner and the note's writer,
//!    matching the `read_rows` fallback (`notes.list` without `about`).
//! 3. `exclude_writer_only = Some(true)` restricts `Filter::kinds` to `[kinds::NOTE]` before
//!    visibility judgement and served-row recording, so locked `kinds::PRIVATE_NOTE` rows about
//!    `target` never log `memory.owner_access` or taint `RunMeasure.dependencies` /
//!    `TABLE_MEASUREMENT` `served` rows for either the Owner or the note's writer.

mod laboratory;

use core_gate::call::{Measurement, measurement_key};
use core_gate::core_body::part_a::memory::{
    OWNER_ACCESS, PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput, READ_ROW, REDACT,
    Redaction, SeenRow,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{OwnerAccess, Source, TABLE_ENTITY, TABLE_OWNER_ACCESS};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookDecl,
    HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, VerbSelector, Version,
};
use laboratory::*;
use pack_notes::forms::{CreateArgs, ListArgs, NoteSeen};
use pack_notes::{kinds, verbs};
use proofs_host::{Build, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

/// An After hook adding a note makes the Gate record `TABLE_MEASUREMENT` and `RunMeasure` for
/// read-only `notes.list` acts without touching the view itself.
struct MeasureList(Pin);

impl CompiledBody for MeasureList {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::AddNote("observed".into())])
    }
}

fn observer_pack() -> (Declaration, MeasureList) {
    let mut observer = Declaration::new(Name::new("notes_list_observer"), Version::new(1, 0, 0));
    observer.body = BodyForm::Compiled;
    observer.hooks = vec![HookDecl {
        name: Name::new("notes_list_observer.after"),
        at: HookAt::After(VerbSelector {
            verbs: vec![VerbPattern::Exact(verbs::LIST)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::AddNote],
    }];
    let pin = observer.pin();
    (observer, MeasureList(pin))
}

fn call_with_place<T: Serialize, O: DeserializeOwned>(
    n: &mut Notes,
    who: Who,
    verb: Name,
    args: &T,
    place: Place,
) -> O {
    let frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(args).expect("args encode"),
        ..ActInput::default()
    };
    let answer = n.v.call(who.map(|w| w.key), verb.clone(), frame, place);
    decode(&done(answer, &verb).0)
}

#[test]
fn notes_list_about_never_logs_owner_access_or_taints_served_from_other_places_or_kinds() {
    let (observer_decl, observer_body) = observer_pack();
    let mut n = Notes::beside(Build::default().with_pack(observer_decl, observer_body));
    n.v.never_ask_for_reversible_work();

    let root = core_vault::log::log_place();
    let project_a = n.v.start_project("Project A", root.world);
    let project_b = n.v.start_project("Project B", root.world);

    let writer_b = n.v.let_in("Writer B", Some(project_b));
    n.v.seat_on_project(project_b, writer_b.person);

    let target = id("shared-about-target");

    // Held/private note about `target` in Project B, written by a non-Owner writer.
    n.at = project_b;
    let private_note_b = n.write(
        Some(writer_b),
        &CreateArgs {
            about: vec![target],
            ..locked("diary", "B private", "private note in project B")
        },
    );

    // Non-note TABLE_ENTITY row about `target` in Project A.
    let other_entity_key: RowKey = call_with_place(
        &mut n,
        None,
        PUT_ENTITY,
        &PutEntityInput {
            kind: Name::new("memory.contact"),
            origin: b"other-entity-about-target".to_vec(),
            label: "Other Entity".into(),
            fields: BTreeMap::from([("about".into(), hex::encode(&target.to_stored()))]),
            level: level::PUBLIC,
            written_from: Vec::new(),
        },
        project_a,
    );
    assert_eq!(other_entity_key.table, TABLE_ENTITY);

    // Normal public note about `target` in Project A.
    n.at = project_a;
    let public_note_a = n.write(
        None,
        &CreateArgs {
            about: vec![target],
            ..note("research", "A public", "public note in project A")
        },
    );

    // Unrelated public note (NOT about `target`) in Project A to prove `notes.list` uses the
    // `ENTITY_BY_ABOUT` index rather than falling back to `read_rows`.
    let unrelated_note_a = n.write(
        None,
        &note(
            "research",
            "A unrelated",
            "unrelated public note in project A",
        ),
    );

    // Owner runs `notes.list` with `about: Some(target)` in Project A.
    let list_args = ListArgs {
        about: Some(target),
        ..ListArgs::default()
    };
    let (bytes, receipt) = done(
        n.v.owner_answer(verbs::LIST, &list_args, project_a),
        &verbs::LIST,
    );
    let listed: Vec<NoteSeen> = decode(&bytes);

    // (a) Only Project A's public note is returned.
    let listed_ids: Vec<Id> = listed.iter().map(|item| item.note).collect();
    assert_eq!(listed_ids, vec![public_note_a]);

    // (b) Zero `memory.owner_access` audit rows exist for Project B's private note.
    let access: Vec<OwnerAccess> = n.call(None, OWNER_ACCESS, &None::<RowKey>);
    assert!(
        access.iter().all(|rec| rec.row != key(private_note_b)) && access.is_empty(),
        "expected zero memory.owner_access audit rows, got {access:?}"
    );

    // (c) Inspect the read receipt's RunMeasure dependencies and TABLE_MEASUREMENT served rows.
    let run_measure =
        n.v.host()
            .gate()
            .measure_for_receipt(&receipt.id)
            .expect("run measure recorded for notes.list read receipt");
    assert!(
        run_measure
            .dependencies
            .iter()
            .any(|dep| dep.key == key(public_note_a)),
        "expected Project A's public note in receipt dependencies: {:?}",
        run_measure.dependencies
    );
    for dep in &run_measure.dependencies {
        assert!(
            dep.place.is_inside(&project_a),
            "receipt dependency {:?} at {:?} is outside Project A ({project_a:?})",
            dep.key,
            dep.place
        );
        assert_ne!(
            dep.key,
            key(private_note_b),
            "Project B's private note must not appear in receipt dependencies"
        );
        assert_ne!(
            dep.key, other_entity_key,
            "non-note entity must not appear in receipt dependencies"
        );
        assert_ne!(
            dep.key,
            key(unrelated_note_a),
            "unrelated note in Project A must not appear in receipt dependencies"
        );
    }

    let by_key: BTreeMap<RowKey, Row> = n.v.rows_and_reopen().into_iter().collect();
    assert!(
        by_key.keys().all(|k| k.table != TABLE_OWNER_ACCESS),
        "expected zero memory.owner_access rows in store"
    );

    let measured: Measurement = by_key
        .get(&measurement_key(&receipt.call))
        .expect("measurement row recorded for notes.list read receipt")
        .read()
        .expect("measurement decodes");
    assert!(
        measured.served.contains(&key(public_note_a)),
        "expected Project A's public note in served rows: {:?}",
        measured.served
    );
    assert!(
        !measured.served.contains(&key(private_note_b)),
        "Project B's private note must not be recorded as served: {:?}",
        measured.served
    );
    assert!(
        !measured.served.contains(&other_entity_key),
        "non-note entity in Project A must not be recorded as served: {:?}",
        measured.served
    );
    assert!(
        !measured.served.contains(&key(unrelated_note_a)),
        "unrelated note in Project A must not be recorded as served: {:?}",
        measured.served
    );
    for served_key in &measured.served {
        let row = by_key.get(served_key).expect("served row exists in store");
        assert!(
            row.place.is_inside(&project_a),
            "served row {served_key:?} at {:?} is outside Project A ({project_a:?})",
            row.place
        );
        assert_eq!(
            row.readers, None,
            "served row {served_key:?} must not carry held readers that taint served_floor"
        );
        if served_key.table == TABLE_ENTITY {
            assert!(
                row.kind == kinds::NOTE || row.kind == kinds::PRIVATE_NOTE,
                "served TABLE_ENTITY row {served_key:?} has non-note kind {}",
                row.kind
            );
        }
    }
}

#[test]
fn notes_list_about_excludes_sealed_notes_for_owner_and_writer() {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();

    let root = core_vault::log::log_place();
    let project_a = n.v.start_project("Project A", root.world);

    let writer = n.v.let_in("Writer", Some(project_a));
    n.v.seat_on_project(project_a, writer.person);

    let target = id("sealed-about-target");

    // Put a source record in Project A; redacting it seals derived notes (PresenceState::Sealed).
    let source_record: RowKey = call_with_place(
        &mut n,
        None,
        PUT_RECORD,
        &PutRecordInput {
            kind: Name::new("memory.record"),
            text: "source record to be redacted".into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PUBLIC,
            written_from: Vec::new(),
            origin: b"sealed-note-source".to_vec(),
            occurred: None,
        },
        project_a,
    );

    n.at = project_a;
    let shown_note = n.write(
        Some(writer),
        &CreateArgs {
            about: vec![target],
            ..note("research", "Shown", "visible note about target")
        },
    );
    let sealed_writer_note = n.write(
        Some(writer),
        &CreateArgs {
            about: vec![target],
            written_from: vec![source_record.clone()],
            ..note(
                "research",
                "Writer sealed",
                "writer note derived from source",
            )
        },
    );
    let sealed_owner_note = n.write(
        None,
        &CreateArgs {
            about: vec![target],
            written_from: vec![source_record.clone()],
            ..note("research", "Owner sealed", "owner note derived from source")
        },
    );

    let list_about = ListArgs {
        about: Some(target),
        ..ListArgs::default()
    };
    let list_all = ListArgs::default();

    // Sanity check before redaction: all three notes are listed.
    let before: Vec<Id> = n
        .call::<_, Vec<NoteSeen>>(None, verbs::LIST, &list_about)
        .into_iter()
        .map(|item| item.note)
        .collect();
    assert_eq!(before.len(), 3);

    // Redact the source record so both derived notes enter PresenceState::Sealed.
    let redact_frame = ActInput {
        place: Some(project_a),
        args: postcard::to_allocvec(&Redaction {
            key: source_record,
            text: "[redacted]".into(),
        })
        .expect("redaction encodes"),
        ..ActInput::default()
    };
    let redact_answer = n.v.call(None, REDACT, redact_frame, project_a);
    n.v.done_or_confirmed(redact_answer, &REDACT);

    // Confirm the derived notes are Sealed (still readable directly by Owner via memory.read_row).
    for sealed in [sealed_writer_note, sealed_owner_note] {
        let seen: Option<SeenRow> = n.call(None, READ_ROW, &key(sealed));
        assert!(
            seen.is_some(),
            "derived note {sealed:?} should remain Sealed (readable via memory.read_row)"
        );
    }

    // Both Owner and writer calling `notes.list` with `about: Some(target)` must exclude the
    // Sealed notes and agree with `notes.list` without `about` (the `read_rows` fallback).
    for (label, who) in [("owner", None), ("writer", Some(writer))] {
        let by_about: Vec<Id> = n
            .call::<_, Vec<NoteSeen>>(who, verbs::LIST, &list_about)
            .into_iter()
            .map(|item| item.note)
            .collect();
        let by_scan: Vec<Id> = n
            .call::<_, Vec<NoteSeen>>(who, verbs::LIST, &list_all)
            .into_iter()
            .map(|item| item.note)
            .collect();
        assert_eq!(
            by_about,
            vec![shown_note],
            "{label}: notes.list about=target must return only the shown note"
        );
        assert_eq!(
            by_about, by_scan,
            "{label}: notes.list about=target must agree with read_rows fallback"
        );
    }
}

#[test]
fn notes_list_about_exclude_writer_only_never_records_or_taints_private_notes() {
    let (observer_decl, observer_body) = observer_pack();
    let mut n = Notes::beside(Build::default().with_pack(observer_decl, observer_body));
    n.v.never_ask_for_reversible_work();

    let root = core_vault::log::log_place();
    let project_a = n.v.start_project("Project A", root.world);

    let writer_a = n.v.let_in("Writer A", Some(project_a));
    n.v.seat_on_project(project_a, writer_a.person);

    let target = id("exclude-writer-only-about-target");

    n.at = project_a;
    let public_note_a = n.write(
        None,
        &CreateArgs {
            about: vec![target],
            ..note("research", "A public", "public note about target")
        },
    );
    let unrelated_note_a = n.write(
        None,
        &note(
            "research",
            "A unrelated",
            "unrelated public note in project A",
        ),
    );
    let private_note_a = n.write(
        Some(writer_a),
        &CreateArgs {
            about: vec![target],
            ..locked("diary", "A private", "locked private note about target")
        },
    );

    let list_about_excl = ListArgs {
        about: Some(target),
        exclude_writer_only: Some(true),
        ..ListArgs::default()
    };
    let list_all_excl = ListArgs {
        exclude_writer_only: Some(true),
        ..ListArgs::default()
    };

    let mut receipts = Vec::new();
    for (label, who) in [("owner", None), ("writer_a", Some(writer_a))] {
        let answer = match who {
            Some(w) => {
                n.v.call_as(&w.key, verbs::LIST, &list_about_excl, project_a)
            }
            None => n.v.owner_answer(verbs::LIST, &list_about_excl, project_a),
        };
        let (bytes, receipt) = done(answer, &verbs::LIST);
        let listed: Vec<NoteSeen> = decode(&bytes);
        let listed_ids: Vec<Id> = listed.iter().map(|item| item.note).collect();
        assert_eq!(
            listed_ids,
            vec![public_note_a],
            "{label}: notes.list about=target exclude_writer_only must return only public_note_a"
        );

        let access: Vec<OwnerAccess> = n.call(None, OWNER_ACCESS, &None::<RowKey>);
        assert!(
            access.iter().all(|rec| rec.row != key(private_note_a)) && access.is_empty(),
            "{label}: expected zero memory.owner_access audit rows, got {access:?}"
        );

        let all_ids: Vec<Id> = n
            .call::<_, Vec<NoteSeen>>(who, verbs::LIST, &list_all_excl)
            .into_iter()
            .map(|item| item.note)
            .collect();
        assert!(
            all_ids.contains(&unrelated_note_a),
            "{label}: expected unrelated_note_a in about=None exclude_writer_only=true list"
        );
        let all_without_unrelated: Vec<Id> = all_ids
            .into_iter()
            .filter(|item| *item != unrelated_note_a)
            .collect();
        assert_eq!(
            listed_ids, all_without_unrelated,
            "{label}: about=target exclude_writer_only must match about=None minus unrelated_note_a"
        );

        let run_measure = n
            .v
            .host()
            .gate()
            .measure_for_receipt(&receipt.id)
            .unwrap_or_else(|| panic!("{label}: run measure recorded for notes.list read receipt"));
        assert!(
            run_measure
                .dependencies
                .iter()
                .any(|dep| dep.key == key(public_note_a)),
            "{label}: expected public_note_a in receipt dependencies: {:?}",
            run_measure.dependencies
        );
        for dep in &run_measure.dependencies {
            assert!(
                dep.place.is_inside(&project_a),
                "{label}: receipt dependency {:?} at {:?} is outside Project A ({project_a:?})",
                dep.key,
                dep.place
            );
            assert_ne!(
                dep.key,
                key(private_note_a),
                "{label}: excluded private_note_a must not appear in receipt dependencies"
            );
            assert_ne!(
                dep.key,
                key(unrelated_note_a),
                "{label}: unrelated_note_a must not appear in receipt dependencies"
            );
        }

        receipts.push((label, receipt));
    }

    let by_key: BTreeMap<RowKey, Row> = n.v.rows_and_reopen().into_iter().collect();
    let private_row = by_key
        .get(&key(private_note_a))
        .expect("private note row exists in store");
    assert_eq!(private_row.kind, kinds::PRIVATE_NOTE);
    assert!(
        private_row.readers.is_some(),
        "private_note_a must carry held readers"
    );
    assert!(
        by_key.keys().all(|k| k.table != TABLE_OWNER_ACCESS),
        "expected zero memory.owner_access rows in store"
    );

    for (label, receipt) in receipts {
        let measured: Measurement = by_key
            .get(&measurement_key(&receipt.call))
            .unwrap_or_else(|| panic!("{label}: measurement row recorded for notes.list receipt"))
            .read()
            .expect("measurement decodes");
        assert!(
            measured.served.contains(&key(public_note_a)),
            "{label}: expected public_note_a in served rows: {:?}",
            measured.served
        );
        assert!(
            !measured.served.contains(&key(private_note_a)),
            "{label}: excluded private_note_a must not be recorded as served: {:?}",
            measured.served
        );
        assert!(
            !measured.served.contains(&key(unrelated_note_a)),
            "{label}: unrelated_note_a must not be recorded as served: {:?}",
            measured.served
        );
        for served_key in &measured.served {
            let row = by_key.get(served_key).expect("served row exists in store");
            assert!(
                row.place.is_inside(&project_a),
                "{label}: served row {served_key:?} at {:?} is outside Project A ({project_a:?})",
                row.place
            );
            assert_eq!(
                row.readers, None,
                "{label}: served row {served_key:?} must not carry held readers (served_floor taint)"
            );
            if served_key.table == TABLE_ENTITY {
                assert_eq!(
                    row.kind,
                    kinds::NOTE,
                    "{label}: served TABLE_ENTITY row {served_key:?} must be kinds::NOTE, got {}",
                    row.kind
                );
            }
        }
    }
}
