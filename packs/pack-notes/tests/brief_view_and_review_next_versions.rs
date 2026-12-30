//! A note's stored entity and its document have separate versions, even on the same read.

mod laboratory;

use core_gate::types::{CallId, CallReq};
use core_pack_api::VerbMark;
use core_pack_api::document::Version;
use core_pack_api::rows::store::View;
use laboratory::{Notes, key, named, note};
use pack_notes::forms::{
    BriefView, EditArgs, Edited, KindSeen, NoteForReview, Nothing, RelayBriefView, ReviewNextArgs,
};
use pack_notes::note_kinds::Extraction;
use pack_notes::verbs;
use proofs_host::{decode, done, frame};
use serde_json::json;

#[test]
fn brief_view_returns_exact_row_version_and_preserves_brief_view_prefix_compat() {
    let mut n = Notes::open();
    let id = n.write(None, &note("observation", "Depth", "one metre"));
    let edit = EditArgs {
        note: id,
        text: "two metres".into(),
    };
    let edited: Edited = n.call(None, verbs::EDIT, &edit);
    let head = edited.pin.expect("a single edit");
    let stored = n.v.host().gate().store_snapshot().get(&key(id)).unwrap();
    let answer = n.v.owner_answer(verbs::BRIEF_VIEW, &named(id), n.at);
    let bytes = done(answer, &verbs::BRIEF_VIEW).0;
    let brief: RelayBriefView = decode(&bytes);
    assert_eq!(brief.row_version, Some(stored.version()));
    assert_eq!(brief.view.version, Some(Version::of([head])));
    assert_eq!(brief.view.note.pin, Some(head));
    let prefix: BriefView = decode(&bytes);
    assert_eq!(prefix.text, edit.text);
    assert_eq!(prefix.version, brief.view.version);

    let mut legacy = json!(brief);
    assert_eq!(legacy["row_version"], json!(stored.version()));
    legacy.as_object_mut().unwrap().remove("row_version");
    let older: RelayBriefView = serde_json::from_value(legacy).unwrap();
    assert_eq!(older.row_version, None);
    let previous = postcard::to_allocvec(&(&brief.view, &brief.relay, &brief.carry)).unwrap();
    assert_eq!(decode::<RelayBriefView>(&previous).row_version, None);

    n.status(None, verbs::ARCHIVE, id);
    let archived: RelayBriefView = n.call(None, verbs::ARCHIVED_VIEW, &named(id));
    assert_eq!(archived.row_version, Some(stored.version()));
}

#[test]
fn review_next_returns_version_pin_and_row_version_matching_brief_view_and_skips_never_extracted() {
    let mut n = Notes::open();
    let mut skip = note("observation", "Unshared", "not for review");
    skip.overrides.extraction = Some(Extraction::Never);
    let excluded = n.write(None, &skip);
    n.status(None, verbs::SEAL, excluded);
    let id = n.write(None, &note("observation", "Depth", "two metres"));
    let brief: RelayBriefView = n.call(None, verbs::BRIEF_VIEW, &named(id));
    let stored = n.v.host().gate().store_snapshot().get(&key(id)).unwrap();
    let next: Vec<NoteForReview> = n.call(None, verbs::REVIEW_NEXT, &ReviewNextArgs::default());
    let [item] = next.as_slice() else {
        panic!("only the extractable note belongs in review");
    };
    assert_eq!(item.note, id);
    assert_eq!(item.version, brief.view.version);
    assert_eq!(item.pin, brief.view.note.pin);
    assert_eq!(item.row_version, brief.row_version);
    assert_eq!(item.row_version, Some(stored.version()));
    let wire = json!(next);
    assert_eq!(wire[0]["version"], json!(brief.view.version.unwrap()));
    assert_eq!(wire[0]["pin"], json!(brief.view.note.pin.unwrap()));
    assert_eq!(wire[0]["row_version"], json!(stored.version()));

    // No single pin for a concurrent edit. Its empty slot must not eat the row
    // version or the next note when the array goes through postcard.
    let mut multi = item.clone();
    let second = core_pack_api::document::OpId(excluded);
    let frontier = Version::of([item.pin.unwrap(), second]);
    multi.pin = frontier.pin();
    multi.version = Some(frontier);
    assert!(json!(multi).get("pin").is_none());
    let bytes = postcard::to_allocvec(&[&multi, item][..]).unwrap();
    let decoded: Vec<NoteForReview> = decode(&bytes);
    assert_eq!(decoded[0].row_version, item.row_version);
    assert_eq!(decoded[1].pin, item.pin);
}

#[test]
fn brief_view_kinds_citations_and_review_next_are_marked_read_beside_while_archived_view_is_not() {
    let marks = pack_notes::declaration().verb_marks;
    for verb in [
        verbs::BRIEF_VIEW,
        verbs::KINDS,
        verbs::CITATIONS,
        verbs::REVIEW_NEXT,
    ] {
        assert!(marks.contains(&(verb, VerbMark::ReadBeside)));
    }
    assert!(!marks.iter().any(|(verb, _)| verb == &verbs::ARCHIVED_VIEW));

    let mut n = Notes::open();
    let reader = n.member("Bea");
    let id = n.write(None, &note("observation", "Depth", "two metres"));
    let requests = [
        (
            verbs::BRIEF_VIEW,
            postcard::to_allocvec(&named(id)).unwrap(),
        ),
        (verbs::KINDS, postcard::to_allocvec(&Nothing {}).unwrap()),
    ]
    .map(|(verb, args)| {
        let call = CallId::of(&[verb.as_str().as_bytes(), &args]);
        CallReq {
            call,
            verb,
            input: frame(args),
            presented: n.v.proof_of(call, &reader.key),
            for_whom: None,
            place: n.at,
        }
    });
    let answers = n.v.host().recall_reads(&requests, &|_, _| || {}).unwrap();
    let mut answers = answers.into_iter();
    let view: RelayBriefView = decode(&done(answers.next().unwrap(), &verbs::BRIEF_VIEW).0);
    let kinds: Vec<KindSeen> = decode(&done(answers.next().unwrap(), &verbs::KINDS).0);
    assert_eq!(view.view.note.note, id);
    assert!(kinds.iter().any(|kind| kind.kind == view.view.note.kind));
}

#[test]
fn parallel_recall_reads_match_gate_for_registered_custom_and_shipped_kinds() {
    use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
    use core_gate::types::Times;
    use core_pack_api::decls::grant::{Holder, Reach};
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::scope::Moment;
    use laboratory::kind;
    use pack_notes::forms::KindNamed;
    use pack_notes::note_kinds::Level;
    use pack_notes::{keys, kinds};
    use proofs_host::openings::plain;

    let mut n = Notes::open();
    let bea = n.member("Bea");
    n.v.give(
        Holder::person(bea.person),
        None,
        &[verbs::REVIEW_NEXT],
        Reach::At(n.at),
    );
    let memo = kind("memo", Level::Vault);
    let mut observation = kind("observation", Level::Relationship);
    observation.extraction = Extraction::Allowed;
    for args in [&memo, &observation] {
        let _: KindNamed = n.call(None, verbs::KIND_REGISTER, args);
    }
    // The unsealed memo needs its row to allow extraction. Observation ships at relationship.
    let registered: Vec<KindSeen> = n.call(None, verbs::KINDS, &Nothing {});
    for (name, key, value) in [
        ("memo", keys::KIND_EXTRACTION, "allowed"),
        ("observation", keys::KIND_LEVEL, "vault"),
    ] {
        let kind = registered.iter().find(|k| k.kind == name).unwrap();
        let set = RowSlotValue {
            at: RowSlot {
                key,
                kind: kinds::KIND,
                row: kind.key.clone().unwrap(),
                person: None,
            },
            value: Value::Text(value.into()),
        };
        let answer = n.v.owner_answer(SET_AT_ROW, &set, n.at);
        n.v.done_or_confirmed(answer, &SET_AT_ROW);
    }
    let ids = [
        n.write(None, &note("memo", "Width", "one metre")),
        n.write(None, &note("observation", "Depth", "two metres")),
    ];
    let mut calls = vec![
        (verbs::KINDS, plain(&Nothing {})),
        (verbs::REVIEW_NEXT, plain(&ReviewNextArgs::default())),
    ];
    for id in ids {
        calls.push((verbs::BRIEF_VIEW, plain(&named(id))));
        calls.push((verbs::CITATIONS, plain(&named(id))));
    }

    for (label, who) in [("Bea", Some(bea.key)), ("Owner", None)] {
        let now = Moment(n.v.now());
        let times = Times {
            recording: now,
            authority: now,
        };
        let requests: Vec<_> = calls
            .iter()
            .map(|(verb, input)| {
                let call = CallId::of(&[label.as_bytes(), verb.as_str().as_bytes(), &input.args]);
                let presented = match who {
                    Some(key) => n.v.proof_of(call, &key),
                    None => n.v.host().gate().present_signing_key(call, times).unwrap(),
                };
                CallReq {
                    call,
                    verb: verb.clone(),
                    input: input.encode(),
                    presented,
                    for_whom: None,
                    place: n.at,
                }
            })
            .collect();
        let answers = n.v.host().recall_reads(&requests, &|_, _| || {}).unwrap();
        assert_eq!(answers.len(), calls.len());
        let mut outputs = Vec::new();
        for ((verb, input), answer) in calls.iter().zip(answers) {
            let output = done(answer, verb).0;
            let single = n.v.call(who, verb.clone(), input.clone(), n.at);
            assert_eq!(output, done(single, verb).0, "{label}: {verb}");
            outputs.push(output);
        }
        let listed: Vec<KindSeen> = decode(&outputs[0]);
        for name in ["memo", "observation"] {
            let kind = listed.iter().find(|k| k.kind == name).unwrap();
            assert!(kind.key.is_some());
            assert_eq!(kind.level, Level::Vault);
            assert_eq!(kind.extraction, Extraction::Allowed);
        }
        let next: Vec<NoteForReview> = decode(&outputs[1]);
        assert_eq!(next.iter().map(|item| item.note).collect::<Vec<_>>(), ids);
        for (id, views) in ids.into_iter().zip(outputs[2..].chunks_exact(2)) {
            for output in views {
                let brief: RelayBriefView = decode(output);
                assert_eq!(brief.view.note.note, id);
            }
        }
    }
}
