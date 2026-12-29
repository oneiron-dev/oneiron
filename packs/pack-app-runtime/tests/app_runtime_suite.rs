//! Real Gate calls. The laboratory's linking pack supplies both public and held artifacts.

use core_gate::commit::{StoredReceiptProof, TABLE_RECEIPT_SIGNATURE, decode_stored_receipt_proof};
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::types::Receipt;
use core_memory::lineage::{Lineage, lineage_key};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_app_runtime::forms::*;
use pack_app_runtime::{body, declaration, keys, kinds, row_key, verbs::*, words};
use proofs_host::linking_pack::{held_node, linking, node};
use proofs_host::{Build, Vault, decode, done, refused};

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("app.tests"), &[b"home"]))
}

fn contacts() -> (Vault, RowKey) {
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
    let reply: Reply<()> = v.owner(SCHEMA_PUT, &schema, place());
    assert_eq!(reply.status, QueryStatus::Complete);
    (v, artifact)
}

fn put(artifact: &RowKey, id: &str, age: u32) -> RowPut {
    RowPut {
        artifact: artifact.clone(),
        collection: "people".into(),
        row_id: id.into(),
        doc_json: format!(r#"{{"email":"{id}@example.org","age":{age}}}"#),
        expect_rev: None,
        audience: None,
        caller_key: None,
        read_sources: vec![],
    }
}

fn get(artifact: &RowKey, id: &str) -> RowGet {
    RowGet {
        artifact: artifact.clone(),
        collection: "people".into(),
        row_id: id.into(),
    }
}

fn query(artifact: &RowKey, age: &str) -> RowQuery {
    RowQuery {
        artifact: artifact.clone(),
        collection: "people".into(),
        index: Some("age".into()),
        eq_value: Some(age.into()),
        limit: None,
        resume_cursor: None,
    }
}

fn op(artifact: &RowKey, id: &str, age: u32) -> Mutation {
    let row = put(artifact, id, age);
    Mutation::Put {
        collection: row.collection,
        row_id: row.row_id,
        doc_json: row.doc_json,
        expect_rev: Some(0),
        audience: None,
        caller_key: Some(id.into()),
    }
}

#[test]
fn schema_crud_unique_index_and_cas_conflict() {
    let mut names = core_pack_api::FormNames::default();
    pack_app_runtime::forms(&mut names);
    names.against(&declaration()).unwrap();
    let (mut v, artifact) = contacts();
    let schema: Reply<Option<SchemaInfo>> = v.owner(
        SCHEMA_GET,
        &SchemaGet {
            artifact: artifact.clone(),
        },
        place(),
    );
    let info = schema.value.unwrap();
    assert_eq!(info.collections.len(), 2);
    assert_eq!(info.commit_window_ms, 250);
    let mut row = put(&artifact, "a", 33);
    let bad = RowPut {
        doc_json: r#"{"email":"a@example.org","age":"33"}"#.into(),
        ..row.clone()
    };
    assert_eq!(
        refused(v.owner_answer(ROW_PUT, &bad, place())).word,
        words::SCHEMA_VIOLATION
    );
    let duplicate = RowPut {
        doc_json: r#"{"email":"a@example.org","age":8,"age":33}"#.into(),
        ..row.clone()
    };
    assert_eq!(
        refused(v.owner_answer(ROW_PUT, &duplicate, place())).word,
        words::SCHEMA_VIOLATION
    );
    row.caller_key = Some("first".into());
    row.expect_rev = Some(0);
    let applied: Reply<Vec<Applied>> = v.owner(ROW_PUT, &row, place());
    let retry: Reply<Vec<Applied>> = v.owner(ROW_PUT, &row, place());
    assert_eq!(retry.value, applied.value);
    let clash = RowPut {
        row_id: "b".into(),
        caller_key: None,
        ..row.clone()
    };
    assert_eq!(
        refused(v.owner_answer(ROW_PUT, &clash, place())).word,
        words::UNIQUE_CONFLICT
    );
    let mut update = put(&artifact, "a", 34);
    update.expect_rev = Some(0);
    assert_eq!(
        refused(v.owner_answer(ROW_PUT, &update, place())).word,
        words::ROW_CONFLICT
    );
    update.expect_rev = Some(1);
    let updated: Reply<Vec<Applied>> = v.owner(ROW_PUT, &update, place());
    assert_eq!(updated.value[0].rev, 2);
    let old: Reply<Vec<AppRow>> = v.owner(ROW_QUERY, &query(&artifact, "33"), place());
    assert!(old.value.is_empty());
    let current: Reply<Vec<AppRow>> = v.owner(ROW_QUERY, &query(&artifact, "34"), place());
    let got: Reply<Option<AppRow>> = v.owner(ROW_GET, &get(&artifact, "a"), place());
    assert_eq!(current.value, vec![got.value.unwrap()]);
    assert_eq!(
        current.value[0].state,
        RowState::Live {
            doc_json: update.doc_json
        }
    );
}

#[test]
fn group_commit_batch_writes_one_receipt_with_per_intent_undo() {
    let (mut v, artifact) = contacts();
    let original = put(&artifact, "old", 7);
    let _: Reply<Vec<Applied>> = v.owner(ROW_PUT, &original, place());
    let mut group = RowBatch {
        artifact: artifact.clone(),
        operations: vec![
            op(&artifact, "a", 8),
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
    v.put_setting(keys::COMMIT_WINDOW_MS, Value::Int(50));
    let (output, receipt) = done(v.owner_answer(ROW_BATCH, &group, place()), &ROW_BATCH);
    let applied: Reply<Vec<Applied>> = decode(&output);
    assert_eq!(applied.value.len(), 2);
    let rows = v.rows_and_reopen();
    assert_eq!(
        rows.iter()
            .filter(|(key, row)| key.table == TABLE_RECEIPT
                && row.read_in_form::<Receipt>().unwrap().verb == ROW_BATCH)
            .count(),
        1
    );
    let signature = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0);
    let signed = rows.iter().find(|(key, _)| *key == signature).unwrap();
    match decode_stored_receipt_proof(&signed.1.body).unwrap() {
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
    let retry: Reply<Vec<Applied>> = v.owner(ROW_BATCH, &group, place());
    assert_eq!(retry.value, applied.value);
    let undo = |i: usize| IntentUndo {
        artifact: artifact.clone(),
        intent_id: applied.value[i].intent_id,
    };
    let _: Reply<Vec<Applied>> = v.owner(INTENT_UNDO, &undo(1), place());
    let restored: Reply<Option<AppRow>> = v.owner(ROW_GET, &get(&artifact, "old"), place());
    let restored = restored.value.unwrap();
    assert_eq!(restored.rev, 3);
    assert_eq!(
        restored.state,
        RowState::Live {
            doc_json: original.doc_json
        }
    );
    let _: Reply<Vec<Applied>> = v.owner(ROW_PUT, &put(&artifact, "a", 9), place());
    assert_eq!(
        refused(v.owner_answer(INTENT_UNDO, &undo(0), place())).word,
        words::UNDO_CONFLICT
    );
    group.window_ms = Some(51);
    assert_eq!(
        refused(v.owner_answer(ROW_BATCH, &group, place())).word,
        words::SCHEMA_VIOLATION
    );
    group.window_ms = None;
    let mut clash = op(&artifact, "c", 7);
    if let Mutation::Put { doc_json, .. } = &mut clash {
        *doc_json = put(&artifact, "b", 7).doc_json;
    }
    group.operations = vec![op(&artifact, "b", 6), clash];
    assert_eq!(
        refused(v.owner_answer(ROW_BATCH, &group, place())).word,
        words::UNIQUE_CONFLICT
    );
    let rolled_back: Reply<Option<AppRow>> = v.owner(ROW_GET, &get(&artifact, "b"), place());
    assert!(rolled_back.value.is_none());
}

#[test]
fn per_row_audience_and_read_taint_barrier_prevent_laundering() {
    let (mut v, artifact) = contacts();
    let member = v.let_in("reader", Some(place()));
    let owner = v.owner_person().0;
    let only = RowAudience::WriterOnly { writer: owner };
    let mut private = put(&artifact, "personal", 12);
    private.audience = Some(only.clone());
    let written: Reply<Vec<Applied>> = v.owner(ROW_PUT, &private, place());
    let source = written.value[0].key.clone();
    let mut named = put(&artifact, "shared", 12);
    named.audience = Some(RowAudience::Named {
        readers: vec![member.person.0],
    });
    let _: Reply<Vec<Applied>> = v.owner(ROW_PUT, &named, place());
    let hidden: Reply<Option<AppRow>> = v.done_by(
        Some(member.key),
        ROW_GET,
        &get(&artifact, "personal"),
        place(),
    );
    assert!(hidden.value.is_none());
    let page: Reply<Vec<AppRow>> = v.done_by(
        Some(member.key),
        ROW_QUERY,
        &query(&artifact, "12"),
        place(),
    );
    assert_eq!(
        page.value
            .iter()
            .map(|r| r.row_id.as_str())
            .collect::<Vec<_>>(),
        ["shared"]
    );
    let all: Reply<Vec<AppRow>> = v.owner(ROW_QUERY, &query(&artifact, "12"), place());
    assert_eq!(all.value.len(), 2);
    let mut copy = put(&artifact, "copy", 14);
    copy.read_sources.push(source.clone());
    assert_eq!(
        refused(v.owner_answer(ROW_PUT, &copy, place())).word,
        words::READ_TAINT_WIDENING
    );
    let batch = RowBatch {
        artifact: artifact.clone(),
        operations: vec![op(&artifact, "copy", 14)],
        read_sources: vec![source.clone()],
        window_ms: None,
    };
    assert_eq!(
        refused(v.owner_answer(ROW_BATCH, &batch, place())).word,
        words::READ_TAINT_WIDENING
    );
    copy.audience = Some(only);
    let result: Reply<Vec<Applied>> = v.owner(ROW_PUT, &copy, place());
    let lineage = lineage_key(&result.value[0].key);
    let rows = v.rows_and_reopen();
    let from = rows
        .iter()
        .find(|(key, _)| *key == lineage)
        .unwrap()
        .1
        .read::<Lineage>()
        .unwrap();
    assert_eq!(from.written_from, [artifact.clone(), source].into());
    let held = held_node(&mut v, "held", "Only the holder", place());
    let unseen = SchemaGet {
        artifact: held.clone(),
    };
    assert_eq!(
        refused(v.call_as(&member.key, SCHEMA_GET, &unseen, place())).word,
        words::NOT_SHOWN
    );
    copy.audience = None;
    copy.row_id = "new".into();
    copy.read_sources = vec![held];
    assert_eq!(
        refused(v.call_as(&member.key, ROW_PUT, &copy, place())).word,
        words::NOT_SHOWN
    );
}

#[test]
fn traveling_delete_tombstone_prevents_resurrection_and_clears_indexes() {
    let (mut v, artifact) = contacts();
    let mut peer = v.pair_a_second_machine();
    v.give_a_full_copy(&mut peer);
    let initial = put(&artifact, "a", 17);
    let _: Reply<Vec<Applied>> = v.owner(ROW_PUT, &initial, place());
    v.exchange_with(&mut peer);
    let key = row_key(&artifact, "people", "a");
    let peer_row = |peer: &mut Vault| {
        peer.rows_and_reopen()
            .into_iter()
            .find(|(k, _)| *k == key)
            .unwrap()
            .1
            .read_in_form::<AppRow>()
            .unwrap()
    };
    assert_eq!(peer_row(&mut peer).rev, 1);
    let deletion = RowDelete {
        artifact: artifact.clone(),
        collection: "people".into(),
        row_id: "a".into(),
        expect_rev: Some(1),
    };
    let _: Reply<Vec<Applied>> = v.owner(ROW_DELETE, &deletion, place());
    v.exchange_with(&mut peer);
    let tombstone = peer_row(&mut peer);
    assert_eq!(tombstone.state, RowState::Deleted);
    assert_eq!(tombstone.rev, 2);
    v.exchange_with(&mut peer);
    let missing: Reply<Option<AppRow>> = v.owner(ROW_GET, &get(&artifact, "a"), place());
    assert!(missing.value.is_none());
    let by_age: Reply<Vec<AppRow>> = v.owner(ROW_QUERY, &query(&artifact, "17"), place());
    assert!(by_age.value.is_empty());
    let moved = RowPut {
        row_id: "b".into(),
        ..initial
    };
    let _: Reply<Vec<Applied>> = v.owner(ROW_PUT, &moved, place());
    let reused: Reply<Vec<AppRow>> = v.owner(ROW_QUERY, &query(&artifact, "17"), place());
    assert_eq!(reused.value.len(), 1);
    assert_eq!(reused.value[0].row_id, "b");
}

#[test]
fn query_over_fuel_returns_explicit_paused_status_never_truncates() {
    let (mut v, artifact) = contacts();
    for id in ["a", "b", "c"] {
        let _: Reply<Vec<Applied>> = v.owner(ROW_PUT, &put(&artifact, id, 25), place());
    }
    v.put_setting(keys::FUEL, Value::Int(2));
    let paused: Reply<Vec<Applied>> = v.owner(ROW_PUT, &put(&artifact, "d", 25), place());
    assert!(matches!(paused.status, QueryStatus::PausedOverFuel { .. }));
    let mut q = query(&artifact, "25");
    let mut found = std::collections::BTreeSet::new();
    for i in 0..3 {
        let page: Reply<Vec<AppRow>> = v.owner(ROW_QUERY, &q, place());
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
    let (mut v, artifact) = contacts();
    let member = v.let_in("observer", Some(place()));
    let push = StreamPush {
        artifact: artifact.clone(),
        stream: "drafts".into(),
        items_json: vec!["1".into(), "2".into(), "3".into()],
    };
    let (answer, receipt) = done(v.owner_answer(STREAM_PUSH, &push, place()), &STREAM_PUSH);
    assert_eq!(decode::<Reply<u64>>(&answer).value, 3);
    let rows = v.rows_and_reopen();
    assert!(
        rows.iter()
            .any(|(key, _)| *key == RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0))
    );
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
