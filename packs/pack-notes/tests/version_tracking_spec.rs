//! Task tk1 conformance suite: after edits of a note's
//! document, `memory.read_row` and `memory.search` serve the entity with the version its head reads at now, as
//! `memory.read_document_at` with no `at` answers it, and `notes.list` and `notes.find` name the same version and pin.
//! The version is projected on the answer's copy, not on the stored row: the row keeps the version it was put with, a
//! cited pin still reads its own text, and a reader who is not given the document whole gets no version and no match.

#[path = "laboratory/mod.rs"]
mod laboratory;

use core_gate::core_body::part_a::memory::{
    self, DocumentAt, DocumentEditForm, DocumentEdited, DocumentReadForm, DocumentSeen,
    PutRecordInput, SearchHit, SearchQuery, SeenRow,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::document::{DocumentId, OpId, Version};
use core_pack_api::rows::memory::{EntityBody, EntityId, Source, TABLE_ENTITY};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Row, RowKey, View};
use laboratory::{Notes, Who, home, id, key, locked, named, note};
use pack_notes::forms::{
    Created, EditArgs, Edited, FindArgs, ListArgs, ListOrder, NoteFound, NoteSeen,
};
use pack_notes::verbs;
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
    let wrote: Edited = n.call(
        who,
        verbs::EDIT,
        &EditArgs {
            note,
            text: text.into(),
        },
    );
    assert_eq!(wrote.note, note, "ordinary unsealed note, not a fork");
    wrote
        .pin
        .expect("a local edit of the entire visible frontier")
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
    n.v.host()
        .gate()
        .store_snapshot()
        .get(&key(note))
        .expect("fixture entity")
}

fn assert_row(n: &mut Notes, row: &Row, expected: &Version) {
    assert!(row.readers.is_none());
    assert_eq!(version(row).as_ref(), Some(expected));
    // Exercise the actual host body decoder as well as positional decoding.
    let body =
        n.v.host()
            .forms()
            .open_body(&row.kind, &row.body)
            .expect("JSON body");
    assert_eq!(body["text_version"], json!(expected));
}

fn assert_note(seen: &NoteSeen, note: Id, expected: &Version) {
    assert_eq!(seen.key, key(note));
    assert_eq!(seen.version.as_ref(), Some(expected));
    assert_eq!(seen.pin, expected.pin());
}

fn check_notes(n: &mut Notes, who: Who, note: Id, expected: &Version) {
    for order in [None, Some(ListOrder::Edited)] {
        let args = ListArgs {
            order,
            ..ListArgs::default()
        };
        let list: Vec<NoteSeen> = n.call(who, verbs::LIST, &args);
        let item = list.iter().find(|s| s.note == note).expect("listed");
        assert_note(item, note, expected);
    }
    let found: Vec<NoteFound> = n.call(who, verbs::FIND, &find(TERM));
    let hit = found.iter().find(|s| s.note.note == note).expect("found");
    assert_note(&hit.note, note, expected);
}

fn check_memory(n: &mut Notes, who: Who, note: Id, word: &str, expected: &Version) {
    let hits: Vec<SearchHit> = n.call(who, memory::SEARCH, &query(word));
    let mut matches = hits.iter().filter(|s| s.key == key(note));
    let hit = matches.next().expect("hit by entity key");
    assert!(matches.next().is_none());
    let row: Option<SeenRow> = n.call(who, memory::READ_ROW, &key(note));
    let row = row.expect("visible entity");
    assert_eq!(row.key, key(note));
    assert_eq!(
        row.row, hit.row,
        "row and search must project the same answer"
    );
    assert_row(n, &row.row, expected);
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
fn sequential_edits_project_the_current_head_without_overwriting_the_entity() {
    let mut n = Notes::open();
    let (note, birth) = create(&mut n);
    let other: Created = n.call(
        None,
        verbs::CREATE,
        &laboratory::note("observation", "Another", "willow unchanged"),
    );
    let untouched = Version::of([other.pin.unwrap()]);
    let original = stored(&mut n, note);
    assert_eq!(version(&original), Some(Version::of([birth])));
    let mut previous = birth;
    for text in [FIRST, LAST] {
        let pin = edit(&mut n, None, note, text);
        assert_ne!(pin, previous);
        let live = read(&mut n, None, note, None);
        assert_eq!(live.text, text);
        assert_eq!(live.version, Version::of([pin]));
        assert_eq!(
            stored(&mut n, note),
            original,
            "an edit must not restamp the entity"
        );
        check_notes(&mut n, None, note, &live.version);
        check_memory(&mut n, None, note, TERM, &live.version);
        check_memory(&mut n, None, other.note, TERM, &untouched);
        previous = pin;
    }
    assert_eq!(edit(&mut n, None, note, LAST), previous, "no-op");
    n.v.reopen();
    check_memory(&mut n, None, note, "latest", &Version::of([previous]));
    assert_eq!(stored(&mut n, note), original);
}

#[test]
fn literal_pin_preserves_citations_and_does_not_change_the_next_head_read() {
    let mut n = Notes::open();
    let (note, birth) = create(&mut n);
    let middle = edit(&mut n, None, note, FIRST);
    let latest = edit(&mut n, None, note, LAST);
    for (pin, text) in [(birth, BIRTH), (middle, FIRST)] {
        let args: DocumentReadForm = serde_json::from_value(json!({
            "document": DocumentId::head(EntityId(note)), "at": pin.0.to_hex()
        }))
        .unwrap();
        let citation: Option<DocumentSeen> = n.call(None, memory::READ_DOCUMENT_AT, &args);
        let cited = citation.expect("a retained citation");
        assert_eq!(cited.text, text);
        assert_eq!(cited.version, Version::of([pin]));
        assert_eq!(cited.pin, Some(pin));
    }
    let absent = request(note, Some(Version::of([OpId(id("never written"))])));
    let miss: Option<DocumentSeen> = n.call(None, memory::READ_DOCUMENT_AT, &absent);
    assert!(
        miss.is_none(),
        "a missing citation never falls back to current"
    );
    let live = read(&mut n, None, note, None);
    assert_eq!(live.text, LAST);
    assert_eq!(live.pin, Some(latest));
    check_notes(&mut n, None, note, &live.version);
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
    let reader = who.expect("negative control must be a member, not the owner");
    let mut refusal = |target| {
        let args = request(target, None);
        proofs_host::refused(n.v.call_as(&reader.key, memory::READ_DOCUMENT_AT, &args, n.at))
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
fn owner_write<T: serde::Serialize, O: serde::de::DeserializeOwned>(
    n: &mut Notes,
    verb: Name,
    args: &T,
) -> O {
    let frame = core_pack_api::ActInput {
        place: Some(n.at),
        args: postcard::to_allocvec(args).unwrap(),
        ..Default::default()
    };
    let answer = n.v.owner_frame(verb.clone(), frame, n.at);
    proofs_host::decode(&proofs_host::done(answer, &verb).0)
}

#[test]
fn a_new_edit_from_an_inaccessible_source_invalidates_a_previously_good_pin() {
    let mut n = Notes::open();
    let reader = Some(n.member("Reader"));
    let (note, old) = create(&mut n);
    assert_eq!(read(&mut n, reader, note, None).pin, Some(old));
    check_memory(&mut n, reader, note, TERM, &Version::of([old]));
    let secret = "amaranth";
    let source: RowKey = owner_write(
        &mut n,
        memory::PUT_RECORD,
        &PutRecordInput {
            kind: Name::new("memory.record"),
            text: secret.into(),
            fields: Default::default(),
            source: Source::UserStated,
            level: level::SEALED,
            written_from: vec![],
            origin: b"tk1/source".to_vec(),
            occurred: None,
        },
    );
    let hidden: Option<SeenRow> = n.call(reader, memory::READ_ROW, &source);
    assert!(hidden.is_none(), "fixture must have an inaccessible source");
    let change = DocumentEditForm::replace(
        EntityId(note),
        format!("{TERM} {secret}"),
        Some(Version::of([old])),
        Source::UserStated,
        vec![source],
    );
    let _written: DocumentEdited = owner_write(&mut n, memory::EDIT_DOCUMENT, &change);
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
    let list: Vec<NoteSeen> = n.call(reader, verbs::LIST, &ListArgs::default());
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

// Host::gate() is read-only. Open the same compiled pack on a real in-memory Gate
// to drive the mutable, zero-write evaluator used by the WS door.
mod subscriptions {
    use super::*;
    use core_gate::Gate;
    use core_gate::call::{BoundKey, ReadDeps, SubscriptionEval};
    use core_gate::open::{OpenArgs, Start, StoreAt};
    use core_gate::types::{CallId, CallReq, Ports, Times};
    use core_pack_api::rows::scope::{Moment, Place};
    use proofs_host::{decode, done, frame};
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
        let args = postcard::to_allocvec(&note("observation", "State", BIRTH)).unwrap();
        let made: Created = decode(&write(&mut gate, 1_120, verbs::CREATE, args, home()));
        let call = CallId::of(&[b"tk1-owner"]);
        let proof = gate.present_signing_key(call, at(1_130)).unwrap();
        let owner = gate.bind_key(call, &proof, at(1_130)).unwrap();
        (gate, owner, made.note, made.pin.unwrap())
    }

    struct Watch {
        verb: Name,
        input: Vec<u8>,
        deps: ReadDeps,
        last: Option<Vec<u8>>,
    }

    impl Watch {
        fn new(verb: Name, args: impl serde::Serialize) -> Self {
            Self {
                verb,
                input: frame(postcard::to_allocvec(&args).unwrap()),
                deps: ReadDeps::default(),
                last: None,
            }
        }

        fn refresh(&mut self, gate: &mut Gate, owner: &BoundKey, ms: u64, note: Id, pin: OpId) {
            let seq = gate.seq();
            let eval =
                gate.eval_subscription_read(owner, &self.verb, self.input.clone(), home(), at(ms));
            assert_eq!(gate.seq(), seq, "a subscription read must never commit");
            let SubscriptionEval::Done {
                output,
                deps,
                partial: false,
            } = eval
            else {
                panic!(
                    "{} was not a complete subscribable read: {eval:?}",
                    self.verb
                );
            };
            let expected = Version::of([pin]);
            if self.verb == memory::READ_ROW {
                let row = decode::<Option<SeenRow>>(&output).unwrap();
                assert_eq!(row.key, key(note));
                assert_eq!(version(&row.row), Some(expected));
            } else if self.verb == memory::SEARCH {
                let hits: Vec<SearchHit> = decode(&output);
                let hit = hits.iter().find(|h| h.key == key(note)).unwrap();
                assert_eq!(version(&hit.row), Some(expected));
            } else if self.verb == verbs::LIST {
                let rows: Vec<NoteSeen> = decode(&output);
                assert_note(
                    rows.iter().find(|s| s.note == note).unwrap(),
                    note,
                    &expected,
                );
            } else {
                assert_eq!(self.verb, verbs::FIND);
                let hits: Vec<NoteFound> = decode(&output);
                let hit = hits.iter().find(|h| h.note.note == note).unwrap();
                assert_note(&hit.note, note, &expected);
            }
            assert_ne!(
                self.last.as_ref(),
                Some(&output),
                "{} would be deduplicated",
                self.verb
            );
            self.deps = deps;
            self.last = Some(output);
        }
    }

    #[test]
    fn document_edits_wake_all_four_reads_and_change_their_payloads() {
        let (mut gate, owner, note, birth) = fixture();
        let mut watches = [
            Watch::new(memory::READ_ROW, key(note)),
            Watch::new(memory::SEARCH, query(TERM)),
            Watch::new(verbs::LIST, ListArgs::default()),
            Watch::new(verbs::FIND, find(TERM)),
        ];
        for watch in &mut watches {
            watch.refresh(&mut gate, &owner, 1_140, note, birth);
        }
        for (ms, text) in [(1_150, FIRST), (1_170, LAST)] {
            let seq = gate.seq();
            let args = postcard::to_allocvec(&EditArgs {
                note,
                text: text.into(),
            })
            .unwrap();
            let wrote: Edited = decode(&write(&mut gate, ms, verbs::EDIT, args, home()));
            let pin = wrote.pin.unwrap();
            let feed = gate.feed_items_since(seq);
            assert!(
                !feed.iter().any(|f| f.entry.key == key(note)),
                "fixture rewrote the entity"
            );
            // Match the newly inserted op, not an incidental receipt, grant or index entry.
            let op = RowKey::new(
                Name::new("memory.document"),
                [note.to_stored().as_slice(), pin.0.to_stored().as_slice()].concat(),
            );
            let item = feed
                .iter()
                .find(|f| f.entry.key == op)
                .expect("new op in commit feed");
            for watch in &mut watches {
                assert!(
                    watch.deps.matches_item(item),
                    "{} missed the new op",
                    watch.verb
                );
                watch.refresh(&mut gate, &owner, ms + 1, note, pin);
            }
        }
        let seq = gate.seq();
        let archive = postcard::to_allocvec(&named(note)).unwrap();
        write(&mut gate, 1_200, verbs::ARCHIVE, archive, home());
        let feed = gate.feed_items_since(seq);
        for watch in watches {
            assert!(
                watch.deps.matches_any(&feed),
                "{} missed archive",
                watch.verb
            );
            let seq = gate.seq();
            let eval =
                gate.eval_subscription_read(&owner, &watch.verb, watch.input, home(), at(1_201));
            assert_eq!(gate.seq(), seq);
            let SubscriptionEval::Done {
                output,
                partial: false,
                ..
            } = eval
            else {
                panic!("{} must refresh on archive: {eval:?}", watch.verb);
            };
            if watch.verb == memory::READ_ROW {
                assert!(decode::<Option<SeenRow>>(&output).is_none());
            } else if watch.verb == memory::SEARCH {
                assert!(decode::<Vec<SearchHit>>(&output).is_empty());
            } else if watch.verb == verbs::LIST {
                assert!(decode::<Vec<NoteSeen>>(&output).is_empty());
            } else {
                assert!(decode::<Vec<NoteFound>>(&output).is_empty());
            }
        }
    }
}
