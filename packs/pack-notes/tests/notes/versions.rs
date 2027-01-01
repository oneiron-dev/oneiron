//! Reads project the document frontier beside the stable version of the stored entity.
use super::laboratory::*;
use core_gate::core_body::part_a::memory::{
    self, DocumentAt, DocumentEditForm, DocumentEdited, DocumentReadForm, DocumentSeen, SearchHit,
    SearchQuery, SeenRow,
};
use core_gate::types::{CallId, CallReq, Times};
use core_pack_api::VerbMark;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::document::{DocumentId, OpId, Version};
use core_pack_api::rows::memory::{EntityBody, EntityId, Source, TABLE_ENTITY};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Row, RowKey, View};
use pack_notes::forms::*;
use pack_notes::note_kinds::{Extraction, Level};
use pack_notes::{keys, verbs};
use proofs_host::{decode, done, models::encode, openings::plain};
use serde_json::json;

// This word survives every edit. A changed match set must not be necessary for a refresh.
const TERM: &str = "willow";
const BIRTH: &str = "willow before";
const FIRST: &str = "willow middle";
const LAST: &str = "willow latest";

fn query(word: &str) -> SearchQuery {
    SearchQuery {
        words: Some(word.into()),
        vector: None,
        tables: vec![TABLE_ENTITY],
        limit: 0,
        inside: vec![],
    }
}

fn find(word: &str) -> FindArgs {
    FindArgs {
        words: word.into(),
        kind: None,
        count: None,
    }
}

fn create(n: &mut Notes) -> (Id, OpId) {
    let made: Created = n.call(None, verbs::CREATE, &note("observation", "State", BIRTH));
    (made.note, made.pin.expect("one birth operation"))
}

fn edit(n: &mut Notes, who: Who, note: Id, text: &str) -> OpId {
    let args = EditArgs {
        note,
        text: text.into(),
    };
    let wrote: Edited = n.call(who, verbs::EDIT, &args);
    assert_eq!(wrote.note, note);
    wrote.pin.unwrap()
}

fn request(note: Id, at: Option<Version>) -> DocumentAt {
    DocumentAt {
        document: DocumentId::head(EntityId(note)),
        at,
    }
}

fn read(n: &mut Notes, who: Who, note: Id, at: Option<Version>) -> DocumentSeen {
    let seen: Option<DocumentSeen> = n.call(who, memory::READ_DOCUMENT_AT, &request(note, at));
    let seen = seen.expect("complete accessible document");
    assert!(seen.waiting.is_empty() && seen.skipped.is_empty());
    assert_eq!(seen.pin, seen.version.pin());
    seen
}

fn version(row: &Row) -> Option<Version> {
    row.read::<EntityBody>()
        .expect("typed entity body")
        .text_version
}

fn stored(n: &mut Notes, note: Id) -> Row {
    n.v.host().gate().store_snapshot().get(&key(note)).unwrap()
}

fn check_memory(n: &mut Notes, who: Who, note: Id, word: &str, expected: &Version) {
    let row: Option<SeenRow> = n.call(who, memory::READ_ROW, &key(note));
    let row = row.unwrap();
    assert_eq!(row.key, key(note));
    let hits: Vec<SearchHit> = n.call(who, memory::SEARCH, &query(word));
    let matches: Vec<_> = hits
        .into_iter()
        .filter(|h| h.key == row.key)
        .map(|h| h.row)
        .collect();
    assert_eq!(matches, std::slice::from_ref(&row.row));
    assert!(row.row.readers.is_none());
    assert_eq!(version(&row.row).as_ref(), Some(expected));
    let body =
        n.v.host()
            .forms()
            .open_body(&row.row.kind, &row.row.body)
            .unwrap();
    assert_eq!(body["text_version"], json!(expected));
}

fn check_notes(n: &mut Notes, who: Who, note: Id, expected: &Version) {
    let found: Vec<NoteFound> = n.call(who, verbs::FIND, &find(TERM));
    let mut views = vec![found.into_iter().map(|f| f.note).collect::<Vec<_>>()];
    for order in [None, Some(ListOrder::Edited)] {
        views.push(n.list(
            who,
            &ListArgs {
                order,
                ..Default::default()
            },
        ));
    }
    for rows in views {
        let item = rows.into_iter().find(|s| s.note == note).unwrap();
        assert_eq!(item.key, key(note));
        assert_eq!(item.version.as_ref(), Some(expected));
        assert_eq!(item.pin, expected.pin());
    }
}
#[test]
fn a_pin_is_only_a_singleton_frontier() {
    let a = OpId(id("left"));
    let b = OpId(id("right"));
    let both = Version::of([b, a, b]);
    assert_eq!(both, Version::of([a, b]));
    assert_eq!(both.heads.len(), 2);
    assert_eq!(both.pin(), None);
    assert_eq!(Version::default().pin(), None);
    assert_eq!(Version::of([a, a]).pin(), Some(a));
    let from_pin: Version = serde_json::from_value(json!(a.0.to_hex())).unwrap();
    assert_eq!(from_pin, Version::of([a]));
}

#[test]
fn edits_update_reads_and_preserve_the_entity_and_pinned_citations() {
    let mut n = Notes::open();
    let (id, birth) = create(&mut n);
    let original = stored(&mut n, id);
    assert_eq!(version(&original), Some(Version::of([birth])));
    let other: Created = n.call(
        None,
        verbs::CREATE,
        &note("observation", "Another", "willow unchanged"),
    );
    let untouched = Version::of([other.pin.unwrap()]);
    let mut previous = birth;
    let [middle, latest] = [FIRST, LAST].map(|text| {
        let pin = edit(&mut n, None, id, text);
        assert_ne!(pin, previous);
        previous = pin;
        let current = read(&mut n, None, id, None);
        assert_eq!(current.text, text);
        assert_eq!(current.version, Version::of([pin]));
        assert_eq!(stored(&mut n, id), original);
        check_notes(&mut n, None, id, &current.version);
        check_memory(&mut n, None, id, TERM, &current.version);
        check_memory(&mut n, None, other.note, TERM, &untouched);
        pin
    });
    assert_eq!(edit(&mut n, None, id, LAST), latest, "no-op");
    n.v.reopen();
    check_memory(&mut n, None, id, "latest", &Version::of([latest]));
    assert_eq!(stored(&mut n, id), original);
    for (pin, text) in [(birth, BIRTH), (middle, FIRST)] {
        let args: DocumentReadForm = serde_json::from_value(json!({
            "document":DocumentId::head(EntityId(id)), "at":pin.0.to_hex()
        }))
        .unwrap();
        let seen: Option<DocumentSeen> = n.call(None, memory::READ_DOCUMENT_AT, &args);
        let seen = seen.unwrap();
        assert_eq!(seen.text, text);
        assert_eq!(seen.version, Version::of([pin]));
        assert_eq!(seen.pin, Some(pin));
    }
    let missing = request(
        id,
        Some(Version::of([OpId(super::laboratory::id("never written"))])),
    );
    let miss: Option<DocumentSeen> = n.call(None, memory::READ_DOCUMENT_AT, &missing);
    assert!(miss.is_none());
    let live = read(&mut n, None, id, None);
    assert_eq!(live.text, LAST);
    assert_eq!(live.pin, Some(latest));
    check_notes(&mut n, None, id, &live.version);
}
#[test]
fn concurrent_notes_edits_keep_both_heads_until_a_causally_later_edit() {
    let mut a = Notes::open();
    let writer = Some(a.member("Robin"));
    let (note, birth) = create(&mut a);
    let mut b = Notes {
        v: a.v.pair_a_second_machine(),
        at: home(),
    };
    a.v.give_a_full_copy(&mut b.v);
    // The paired machine's default signer isn't the owner; use a real member device.
    assert_eq!(read(&mut b, writer, note, None).pin, Some(birth));
    let left = edit(&mut a, None, note, "north willow before");
    assert_eq!(read(&mut b, writer, note, None).pin, Some(birth));
    let right = edit(&mut b, writer, note, "willow before south");
    assert_eq!(read(&mut a, None, note, None).pin, Some(left));
    assert_ne!(left, right);
    a.v.exchange_with(&mut b.v);
    let joined = Version::of([left, right]);
    for (n, who) in [(&mut a, None), (&mut b, writer)] {
        let live = read(n, who, note, None);
        assert_eq!(live.text, "north willow before south");
        assert_eq!(live.version, joined);
        assert_eq!(live.pin, None);
        assert_eq!(
            read(n, who, note, Some(Version::of([right]))).text,
            "willow before south"
        );
        assert_eq!(
            read(n, who, note, Some(Version::of([left]))).text,
            "north willow before"
        );
        check_notes(n, who, note, &joined);
        check_memory(n, who, note, TERM, &joined);
    }
    let next = edit(&mut a, None, note, LAST);
    a.v.exchange_with(&mut b.v);
    let live = read(&mut b, writer, note, None);
    assert_eq!(live.pin, Some(next));
    assert_eq!(live.text, LAST);
    assert_eq!(
        read(&mut b, writer, note, Some(joined)).text,
        "north willow before south"
    );
    check_memory(&mut b, writer, note, TERM, &live.version);
}

fn denied(n: &mut Notes, who: Who, note: Id, pin: OpId) {
    let mut refusal = |target| {
        let args = request(target, None);
        proofs_host::refused(n.answer(who, memory::READ_DOCUMENT_AT, &args))
    };
    let absent = refusal(id("absent"));
    assert_eq!(absent.word, Name::new("memory.not_shown"));
    assert_eq!(
        refusal(note),
        absent,
        "same word AND explanation; no hidden text"
    );
    let pinned: Option<DocumentSeen> = n.call(
        who,
        memory::READ_DOCUMENT_AT,
        &request(note, Some(Version::of([pin]))),
    );
    assert!(pinned.is_none(), "a citation grants no read");
}

#[test]
fn a_locked_source_is_absent_across_read_surfaces_for_another_member() {
    let mut n = Notes::open();
    let alice = Some(n.member("Alice"));
    let bob = Some(n.member("Bob"));
    let secret = "hyacinth";
    let source: Created = n.call(alice, verbs::CREATE, &locked("diary", "Private", secret));
    let note = source.note;
    let pin = edit(&mut n, alice, note, "hyacinth revised");
    assert_eq!(read(&mut n, alice, note, None).pin, Some(pin));
    denied(&mut n, bob, note, source.pin.unwrap());
    let row: Option<SeenRow> = n.call(bob, memory::READ_ROW, &key(note));
    assert!(row.is_none());
    let hits: Vec<SearchHit> = n.call(bob, memory::SEARCH, &query(secret));
    assert!(hits.is_empty());
    assert!(n.found(bob, secret).is_empty());
    assert!(!n.listed(bob).contains(&note));
}

// Unlike notes.edit, these two Memory writes use PlaceFrom::Input.
#[test]
fn a_new_edit_from_an_inaccessible_source_invalidates_a_previously_good_pin() {
    let mut n = Notes::open();
    let reader = Some(n.member("Reader"));
    let (note, old) = create(&mut n);
    assert_eq!(read(&mut n, reader, note, None).pin, Some(old));
    check_memory(&mut n, reader, note, TERM, &Version::of([old]));
    let secret = "amaranth";
    let source = n.source(secret, level::SEALED, b"tk1/source");
    let hidden: Option<SeenRow> = n.call(reader, memory::READ_ROW, &source);
    assert!(hidden.is_none(), "fixture must have an inaccessible source");
    let change = DocumentEditForm::replace(
        EntityId(note),
        format!("{TERM} {secret}"),
        Some(Version::of([old])),
        Source::UserStated,
        vec![source],
    );
    let _written: DocumentEdited = n.v.owner_at(memory::EDIT_DOCUMENT, &change, n.at);
    let current = read(&mut n, None, note, None);
    assert!(current.text.contains(secret));
    assert_ne!(current.pin, Some(old));
    denied(&mut n, reader, note, old);
    let row: Option<SeenRow> = n.call(reader, memory::READ_ROW, &key(note));
    if let Some(row) = row {
        assert_eq!(
            version(&row.row),
            None,
            "no fallback to the still-stored birth pin"
        );
    }
    let list = n.list(reader, &ListArgs::default());
    for seen in list.iter().filter(|s| s.note == note) {
        assert!(seen.version.is_none() && seen.pin.is_none());
    }
    for word in [secret, TERM] {
        let hits: Vec<SearchHit> = n.call(reader, memory::SEARCH, &query(word));
        assert!(!hits.iter().any(|h| h.key == key(note)), "no derived match");
        let found: Vec<NoteFound> = n.call(reader, verbs::FIND, &find(word));
        assert!(
            !found
                .iter()
                .any(|h| h.note.note == note || h.excerpt.contains(secret))
        );
    }
}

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
    let stored = stored(&mut n, id);
    let answer = n.answer(None, verbs::BRIEF_VIEW, &named(id));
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
    let previous = encode(&(&brief.view, &brief.relay, &brief.carry));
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
    let stored = stored(&mut n, id);
    let next = n.for_review();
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
    let bea = n.member("Bea");
    let depth = n.write(None, &note("observation", "Depth", "two metres"));
    let reads = [
        (verbs::BRIEF_VIEW, plain(&named(depth))),
        (verbs::KINDS, plain(&Nothing {})),
    ];
    let outputs = compare_reads(&mut n, Some(bea), &reads);
    let view: RelayBriefView = decode(&outputs[0]);
    let kinds: Vec<KindSeen> = decode(&outputs[1]);
    assert_eq!(view.view.note.note, depth);
    assert!(kinds.iter().any(|kind| kind.kind == view.view.note.kind));
}

fn compare_reads(
    n: &mut Notes,
    who: Who,
    calls: &[(Name, core_pack_api::ActInput)],
) -> Vec<Vec<u8>> {
    let now = Moment(n.v.now());
    let times = Times {
        recording: now,
        authority: now,
    };
    let requests: Vec<_> = calls
        .iter()
        .map(|(verb, input)| {
            let call = CallId::of(&[&now.0.to_be_bytes(), verb.as_str().as_bytes(), &input.args]);
            let presented = match who {
                Some(reader) => n.v.proof_of(call, &reader.key),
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
    calls
        .iter()
        .zip(answers)
        .map(|((verb, input), answer)| {
            let output = done(answer, verb).0;
            let single =
                n.v.call(who.map(|w| w.key), verb.clone(), input.clone(), n.at);
            assert_eq!(output, done(single, verb).0, "{who:?} {verb}");
            output
        })
        .collect()
}

#[test]
fn parallel_recall_reads_match_gate_for_registered_custom_and_shipped_kinds() {
    let mut n = Notes::open();
    let bea = n.member("Bea");
    n.grant(bea, &[verbs::REVIEW_NEXT]);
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
        super::kinds::set(
            &mut n,
            kind.key.as_ref().unwrap(),
            key,
            Value::Text(value.into()),
        );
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

    for who in [Some(bea), None] {
        let outputs = compare_reads(&mut n, who, &calls);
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

// Host::gate() is read-only. Open the same compiled pack on a real in-memory Gate
// to drive the mutable, zero-write evaluator used by the WS door.
mod subscriptions {
    use super::*;
    use core_gate::Gate;
    use core_gate::call::{BoundKey, ReadDeps, SubscriptionEval};
    use core_gate::open::{OpenArgs, Start, StoreAt};
    use core_gate::types::Ports;
    use core_pack_api::rows::scope::Place;
    use proofs_host::frame;
    use std::sync::Arc;

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn write(gate: &mut Gate, ms: u64, verb: Name, args: Vec<u8>, place: Place) -> Vec<u8> {
        let call = CallId::of(&[b"tk1", &ms.to_be_bytes()]);
        let req = CallReq {
            call,
            verb: verb.clone(),
            input: frame(args),
            place,
            for_whom: None,
            presented: gate.present_signing_key(call, at(ms)).unwrap(),
        };
        done(gate.call(req, at(ms)), &verb).0
    }

    fn fixture() -> (Gate, BoundKey, Id, OpId) {
        let decl = pack_notes::declaration();
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Default::default(),
            compiled: vec![decl.clone()],
            bodies: vec![Arc::new(pack_notes::body())],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Robin".into(),
            times: at(1_000),
        })
        .unwrap();
        write(
            &mut gate,
            1_010,
            core_pack::verbs::INSTALL,
            decl.encode(),
            core_vault::log::log_place(),
        );
        let report = gate.tick(at(1_110), Default::default());
        assert!(
            report.refused.is_empty(),
            "pack activation: {:?}",
            report.refused
        );
        let args = encode(&note("observation", "State", BIRTH));
        let made: Created = decode(&write(&mut gate, 1_120, verbs::CREATE, args, home()));
        let call = CallId::of(&[b"tk1-owner"]);
        let proof = gate.present_signing_key(call, at(1_130)).unwrap();
        let owner = gate.bind_key(call, &proof, at(1_130)).unwrap();
        (gate, owner, made.note, made.pin.unwrap())
    }

    fn projection(verb: &Name, bytes: &[u8]) -> Vec<(RowKey, Option<Version>)> {
        if *verb == memory::READ_ROW {
            return decode::<Option<SeenRow>>(bytes)
                .into_iter()
                .map(|r| (r.key, version(&r.row)))
                .collect();
        }
        if *verb == memory::SEARCH {
            return decode::<Vec<SearchHit>>(bytes)
                .into_iter()
                .map(|r| (r.key, version(&r.row)))
                .collect();
        }
        let rows: Vec<NoteSeen> = if *verb == verbs::LIST {
            decode(bytes)
        } else {
            assert_eq!(*verb, verbs::FIND);
            decode::<Vec<NoteFound>>(bytes)
                .into_iter()
                .map(|h| h.note)
                .collect()
        };
        rows.into_iter()
            .map(|r| {
                assert_eq!(r.key, key(r.note));
                assert_eq!(r.pin, r.version.as_ref().and_then(Version::pin));
                (r.key, r.version)
            })
            .collect()
    }

    #[test]
    fn document_edits_wake_all_four_reads_and_change_their_payloads() {
        let (mut gate, owner, note, birth) = fixture();
        let mut watches = [
            (memory::READ_ROW, encode(&key(note))),
            (memory::SEARCH, encode(&query(TERM))),
            (verbs::LIST, encode(&ListArgs::default())),
            (verbs::FIND, encode(&find(TERM))),
        ]
        .map(|(verb, args)| (verb, frame(args), ReadDeps::default(), None));
        let mut refresh = |gate: &mut Gate, ms, pin: Option<OpId>, change: Option<_>| {
            let expected: Vec<_> = pin
                .into_iter()
                .map(|p| (key(note), Some(Version::of([p]))))
                .collect();
            for (verb, input, deps, last) in &mut watches {
                if let Some(before) = change {
                    let feed = gate.feed_items_since(before);
                    if let Some(pin) = pin {
                        assert!(feed.iter().all(|f| f.entry.key != key(note)));
                        let op = RowKey::new(
                            Name::new("memory.document"),
                            [note.to_stored(), pin.0.to_stored()].concat(),
                        );
                        let item = feed.iter().find(|f| f.entry.key == op).unwrap();
                        assert!(deps.matches_item(item), "{verb} missed edit");
                    } else {
                        assert!(deps.matches_any(&feed), "{verb} missed archive");
                    }
                }
                let seq = gate.seq();
                let eval = gate.eval_subscription_read(&owner, verb, input.clone(), home(), at(ms));
                assert_eq!(gate.seq(), seq, "subscriptions never commit");
                let SubscriptionEval::Done {
                    output,
                    partial: false,
                    deps: next,
                } = eval
                else {
                    panic!("{verb} incomplete read: {eval:?}");
                };
                assert_eq!(projection(verb, &output), expected, "{verb}");
                assert_ne!(last.as_ref(), Some(&output), "{verb} would deduplicate");
                *last = Some(output);
                *deps = next;
            }
        };
        refresh(&mut gate, 1140, Some(birth), None);
        for (ms, text) in [(1150, FIRST), (1170, LAST)] {
            let seq = gate.seq();
            let args = encode(&EditArgs {
                note,
                text: text.into(),
            });
            let wrote: Edited = decode(&write(&mut gate, ms, verbs::EDIT, args, home()));
            refresh(&mut gate, ms + 1, Some(wrote.pin.unwrap()), Some(seq));
        }
        let seq = gate.seq();
        write(
            &mut gate,
            1200,
            verbs::ARCHIVE,
            encode(&named(note)),
            home(),
        );
        refresh(&mut gate, 1201, None, Some(seq));
    }
}
