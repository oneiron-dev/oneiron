//! Real Gate calls. The laboratory's linking pack supplies both public and held artifacts.

use core_gate::commit::{StoredReceiptProof, TABLE_RECEIPT_SIGNATURE, decode_stored_receipt_proof};
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::types::Receipt;
use core_memory::lineage::{Lineage, lineage_key};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use pack_app_runtime::forms::*;
use pack_app_runtime::{body, declaration, keys, kinds, row_key, verbs::*, words};
use proofs_host::linking_pack::{held_node, linking, node};
use proofs_host::{Build, Vault, decode, done, refused};
use serde::{Serialize, de::DeserializeOwned};

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("app.tests"), &[b"home"]))
}

struct Book {
    v: Vault,
    artifact: RowKey,
}

fn contacts() -> Book {
    let (links, link_body) = linking();
    let build = Build::default()
        .with_pack(links.clone(), link_body)
        .with_pack(declaration(), body());
    let mut v = Vault::open(build);
    v.install(&links);
    v.install(&declaration());
    let artifact = node(&mut v, "address book", "Contacts", place());
    let contacts = CollectionDecl {
        name: "people".into(),
        fields: [
            ("email".into(), FieldType::String),
            ("age".into(), FieldType::Int),
        ]
        .into(),
        indexed: vec!["age".into()],
        unique: vec!["email".into()],
        default_audience: AudienceMode::ArtifactViewers,
    };
    let private = CollectionDecl {
        name: "drafts".into(),
        default_audience: AudienceMode::WriterOnly,
        ..contacts.clone()
    };
    let schema = SchemaPut {
        artifact: artifact.clone(),
        collections: vec![contacts, private],
    };
    let mut book = Book { v, artifact };
    book.complete::<()>(SCHEMA_PUT, &schema);
    book
}

fn stored(rows: &[(RowKey, Row)], key: RowKey) -> &Row {
    &rows.iter().find(|(k, _)| *k == key).unwrap().1
}

impl Book {
    fn complete<T: DeserializeOwned>(&mut self, verb: Name, args: &impl Serialize) -> T {
        let reply: Reply<T> = self.v.owner(verb, args, place());
        assert_eq!(reply.status, QueryStatus::Complete);
        reply.value
    }

    fn apply(&mut self, verb: Name, args: &impl Serialize) -> Applied {
        let [result]: [Applied; 1] = self
            .complete::<Vec<Applied>>(verb, args)
            .try_into()
            .unwrap();
        result
    }

    fn rejects(&mut self, verb: Name, args: &impl Serialize, word: Name) {
        assert_eq!(refused(self.v.owner_answer(verb, args, place())).word, word);
    }

    fn load(&mut self, id: &str) -> Option<AppRow> {
        self.complete(ROW_GET, &self.get(id))
    }

    fn by_age(&mut self, age: &str) -> Vec<AppRow> {
        self.complete(ROW_QUERY, &self.query(age))
    }

    fn put(&self, id: &str, age: u32) -> RowPut {
        RowPut {
            artifact: self.artifact.clone(),
            collection: "people".into(),
            row_id: id.into(),
            doc_json: format!(r#"{{"email":"{id}@example.org","age":{age}}}"#),
            expect_rev: None,
            audience: None,
            caller_key: None,
            read_sources: vec![],
        }
    }

    fn get(&self, id: &str) -> RowGet {
        RowGet {
            artifact: self.artifact.clone(),
            collection: "people".into(),
            row_id: id.into(),
        }
    }

    fn query(&self, age: &str) -> RowQuery {
        RowQuery {
            artifact: self.artifact.clone(),
            collection: "people".into(),
            index: Some("age".into()),
            eq_value: Some(age.into()),
            limit: None,
            resume_cursor: None,
        }
    }
}

fn op(row: RowPut) -> Mutation {
    Mutation::Put {
        collection: row.collection,
        row_id: row.row_id.clone(),
        doc_json: row.doc_json,
        expect_rev: Some(0),
        audience: row.audience,
        caller_key: Some(row.row_id),
    }
}

#[test]
fn schema_crud_unique_index_and_cas_conflict() {
    let mut names = core_pack_api::FormNames::default();
    pack_app_runtime::forms(&mut names);
    names.against(&declaration()).unwrap();
    let mut book = contacts();
    let schema = SchemaGet {
        artifact: book.artifact.clone(),
    };
    let info = book
        .complete::<Option<SchemaInfo>>(SCHEMA_GET, &schema)
        .unwrap();
    assert_eq!(info.collections.len(), 2);
    assert_eq!(info.commit_window_ms, 250);
    let mut row = book.put("a", 33);
    for bad in [
        r#"{"email":"a@example.org","age":"33"}"#,
        r#"{"email":"a@example.org","age":8,"age":33}"#,
    ] {
        let malformed = RowPut {
            doc_json: bad.into(),
            ..row.clone()
        };
        book.rejects(ROW_PUT, &malformed, words::SCHEMA_VIOLATION);
    }
    row.caller_key = Some("first".into());
    row.expect_rev = Some(0);
    let applied = book.apply(ROW_PUT, &row);
    assert_eq!(book.apply(ROW_PUT, &row), applied);
    row.row_id = "b".into();
    row.caller_key = None;
    book.rejects(ROW_PUT, &row, words::UNIQUE_CONFLICT);

    let mut update = book.put("a", 34);
    update.expect_rev = Some(0);
    book.rejects(ROW_PUT, &update, words::ROW_CONFLICT);
    update.expect_rev = Some(1);
    assert_eq!(book.apply(ROW_PUT, &update).rev, 2);
    assert!(book.by_age("33").is_empty());
    let got = book.load("a").unwrap();
    assert_eq!(
        got.state,
        RowState::Live {
            doc_json: update.doc_json
        }
    );
    assert_eq!(book.by_age("34"), [got]);
}

#[test]
fn group_commit_batch_writes_one_receipt_with_per_intent_undo() {
    let mut book = contacts();
    let original = book.put("old", 7);
    book.apply(ROW_PUT, &original);
    let mut group = RowBatch {
        artifact: book.artifact.clone(),
        operations: vec![
            op(book.put("a", 8)),
            Mutation::Delete {
                collection: "people".into(),
                row_id: "old".into(),
                expect_rev: Some(1),
                caller_key: Some("remove".into()),
            },
        ],
        read_sources: vec![],
        window_ms: Some(50),
    };
    book.v.put_setting(keys::COMMIT_WINDOW_MS, Value::Int(50));
    let (output, receipt) = done(book.v.owner_answer(ROW_BATCH, &group, place()), &ROW_BATCH);
    let reply: Reply<Vec<Applied>> = decode(&output);
    assert_eq!(reply.status, QueryStatus::Complete);
    let applied = reply.value;
    assert_eq!(applied.len(), 2);
    let rows = book.v.rows_and_reopen();
    assert_eq!(
        rows.iter()
            .filter(|(key, row)| key.table == TABLE_RECEIPT
                && row.read_in_form::<Receipt>().unwrap().verb == ROW_BATCH)
            .count(),
        1
    );
    let signature = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0);
    match decode_stored_receipt_proof(&stored(&rows, signature).body).unwrap() {
        StoredReceiptProof::DirectV1(sig) => assert!(
            sig.parts_named()
                .contains(&core_secret::SignaturePart::Lattice)
        ),
        StoredReceiptProof::GroupBatchV2(proof) => assert_eq!(
            proof.batch.head.suite,
            core_secret::DualSuite::Ed25519MlDsa87
        ),
    }
    for table in [kinds::INTENT, kinds::CHANGE, kinds::ROW] {
        assert_eq!(
            rows.iter()
                .filter(|(key, r)| key.table == table && r.stamp.basis == receipt.id.0)
                .count(),
            2
        );
    }
    assert_eq!(book.complete::<Vec<Applied>>(ROW_BATCH, &group), applied);
    let artifact = book.artifact.clone();
    let undo = |i: usize| IntentUndo {
        artifact: artifact.clone(),
        intent_id: applied[i].intent_id,
    };
    book.apply(INTENT_UNDO, &undo(1));
    let restored = book.load("old").unwrap();
    assert_eq!(restored.rev, 3);
    assert_eq!(
        restored.state,
        RowState::Live {
            doc_json: original.doc_json
        }
    );
    book.apply(ROW_PUT, &book.put("a", 9));
    book.rejects(INTENT_UNDO, &undo(0), words::UNDO_CONFLICT);
    group.window_ms = Some(51);
    book.rejects(ROW_BATCH, &group, words::SCHEMA_VIOLATION);
    group.window_ms = None;
    let mut clash = book.put("b", 7);
    clash.row_id = "c".into();
    group.operations = vec![op(book.put("b", 6)), op(clash)];
    book.rejects(ROW_BATCH, &group, words::UNIQUE_CONFLICT);
    assert!(book.load("b").is_none());
}

#[test]
fn per_row_audience_and_read_taint_barrier_prevent_laundering() {
    let mut book = contacts();
    let member = book.v.let_in("reader", Some(place()));
    let only = RowAudience::WriterOnly {
        writer: book.v.owner_person().0,
    };
    let mut private = book.put("personal", 12);
    private.audience = Some(only.clone());
    let source = book.apply(ROW_PUT, &private).key;
    let mut named = book.put("shared", 12);
    named.audience = Some(RowAudience::Named {
        readers: vec![member.person.0],
    });
    book.apply(ROW_PUT, &named);
    let hidden: Reply<Option<AppRow>> =
        book.v
            .done_by(Some(member.key), ROW_GET, &book.get("personal"), place());
    assert!(hidden.value.is_none());
    let page: Reply<Vec<AppRow>> =
        book.v
            .done_by(Some(member.key), ROW_QUERY, &book.query("12"), place());
    assert_eq!(page.value.len(), 1);
    assert_eq!(page.value[0].row_id, "shared");
    assert_eq!(book.by_age("12").len(), 2);

    let mut copy = book.put("copy", 14);
    copy.read_sources.push(source.clone());
    book.rejects(ROW_PUT, &copy, words::READ_TAINT_WIDENING);
    let batch = RowBatch {
        artifact: book.artifact.clone(),
        operations: vec![op(book.put("copy", 14))],
        read_sources: vec![source.clone()],
        window_ms: None,
    };
    book.rejects(ROW_BATCH, &batch, words::READ_TAINT_WIDENING);
    copy.audience = Some(only);
    let lineage = lineage_key(&book.apply(ROW_PUT, &copy).key);
    let rows = book.v.rows_and_reopen();
    let from = stored(&rows, lineage).read::<Lineage>().unwrap();
    assert_eq!(from.written_from, [book.artifact, source].into());

    let held = held_node(&mut book.v, "held", "Only the holder", place());
    let unseen = SchemaGet {
        artifact: held.clone(),
    };
    assert_eq!(
        refused(book.v.call_as(&member.key, SCHEMA_GET, &unseen, place())).word,
        words::NOT_SHOWN
    );
    copy.audience = None;
    copy.row_id = "new".into();
    copy.read_sources = vec![held];
    assert_eq!(
        refused(book.v.call_as(&member.key, ROW_PUT, &copy, place())).word,
        words::NOT_SHOWN
    );
}

#[test]
fn traveling_delete_tombstone_prevents_resurrection_and_clears_indexes() {
    let mut book = contacts();
    let mut peer = book.v.pair_a_second_machine();
    book.v.give_a_full_copy(&mut peer);
    let mut initial = book.put("a", 17);
    book.apply(ROW_PUT, &initial);
    let key = row_key(&book.artifact, "people", "a");
    let mut sync = |v: &mut Vault| {
        v.exchange_with(&mut peer);
        stored(&peer.rows_and_reopen(), key.clone())
            .read_in_form::<AppRow>()
            .unwrap()
    };
    assert_eq!(sync(&mut book.v).rev, 1);
    let deletion = RowDelete {
        artifact: book.artifact.clone(),
        collection: "people".into(),
        row_id: "a".into(),
        expect_rev: Some(1),
    };
    book.apply(ROW_DELETE, &deletion);
    let tombstone = sync(&mut book.v);
    assert_eq!(tombstone.state, RowState::Deleted);
    assert_eq!(tombstone.rev, 2);
    book.v.exchange_with(&mut peer);
    assert!(book.load("a").is_none());
    assert!(book.by_age("17").is_empty());
    initial.row_id = "b".into();
    book.apply(ROW_PUT, &initial);
    let reused = book.by_age("17");
    assert_eq!(reused.len(), 1);
    assert_eq!(reused[0].row_id, "b");
}

#[test]
fn query_over_fuel_returns_explicit_paused_status_never_truncates() {
    let mut book = contacts();
    for id in ["a", "b", "c"] {
        book.apply(ROW_PUT, &book.put(id, 25));
    }
    let mut q = book.query("25");
    book.v.put_setting(keys::FUEL, Value::Int(1));
    let empty: Reply<Vec<AppRow>> = book.v.owner(ROW_QUERY, &q, place());
    assert!(empty.value.is_empty());
    assert_eq!(
        empty.status,
        QueryStatus::PausedOverFuel {
            fuel_used: 1,
            resume_cursor: vec![]
        }
    );
    book.v.put_setting(keys::FUEL, Value::Int(2));
    let paused: Reply<Vec<Applied>> = book.v.owner(ROW_PUT, &book.put("d", 25), place());
    assert!(matches!(paused.status, QueryStatus::PausedOverFuel { .. }));
    let mut found = std::collections::BTreeSet::new();
    for i in 0..3 {
        let page: Reply<Vec<AppRow>> = book.v.owner(ROW_QUERY, &q, place());
        assert_eq!(page.value.len(), 1);
        assert!(found.insert(page.value[0].row_id.clone()));
        match page.status {
            QueryStatus::PausedOverFuel {
                fuel_used,
                resume_cursor,
            } => {
                assert!(i < 2 && !resume_cursor.is_empty());
                assert_eq!(fuel_used, 2);
                q.resume_cursor = Some(resume_cursor);
            }
            QueryStatus::Complete => assert_eq!(i, 2),
        }
    }
    assert_eq!(found, ["a".into(), "b".into(), "c".into()].into());
}

#[test]
fn stream_push_signs_once_and_reads_only_the_audience_after_the_cursor() {
    let Book { mut v, artifact } = contacts();
    let member = v.let_in("observer", Some(place()));
    let push = StreamPush {
        artifact: artifact.clone(),
        stream: "drafts".into(),
        items_json: vec!["1".into(), "2".into(), "3".into()],
    };
    let (answer, receipt) = done(v.owner_answer(STREAM_PUSH, &push, place()), &STREAM_PUSH);
    assert_eq!(decode::<Reply<u64>>(&answer).value, 3);
    let rows = v.rows_and_reopen();
    stored(&rows, RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0));
    let items = rows
        .iter()
        .filter(|(key, _)| key.table == kinds::STREAM)
        .filter_map(|(_, r)| r.read_in_form::<StreamItem>().ok().map(|_| r.stamp.basis))
        .collect::<Vec<_>>();
    assert_eq!(items, vec![receipt.id.0; 3]);
    let read = StreamRead {
        artifact,
        stream: push.stream,
        after_seq: Some(1),
        limit: Some(1),
    };
    let page: Reply<Vec<StreamItem>> = v.owner(STREAM_READ, &read, place());
    assert_eq!(page.value.len(), 1);
    assert_eq!(page.value[0].item_json, "2");
    let hidden: Reply<Vec<StreamItem>> = v.done_by(Some(member.key), STREAM_READ, &read, place());
    assert!(hidden.value.is_empty());
}
