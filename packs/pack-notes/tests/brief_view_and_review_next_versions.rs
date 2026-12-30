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
