//! Regression test: `replica.export_with_secrets` obeys `secret.archive_carries_values`.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::Holder;
use core_decls::setting::{CompareRule, KeyDecl, SlotValue, Value};
use core_gate::commit::commit_at;
use core_gate::core_body::part_b::replica::{FILE_SEALED_VALUES, FILE_VALUES_KEY};
use core_gate::core_body::part_b::secret::{PutArgs, PutDone, custody_record_of};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{
    ActHeader, CallAnswer, CallId, CallReq, CommitPlan, Gate, Origin, Ports, Receipt, ReceiptEnd,
    Times,
};
use core_pack_api::{ActInput, PlaceFrom};
use core_replica::copies::rows::TABLE_ARCHIVE_TAKEN;
use core_replica::copies::{VaultArchive, verify_archive};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::custody::{SealedValues, TABLE_CUSTODY};
use core_secret::settings::KEY_ARCHIVE_CARRIES_VALUES;
use core_secret::words::ARCHIVE_VALUES_OFF;
use core_secret::{CustodyRecord, Keystore, SecretId};
use core_setting::{KIND_VALUE, KeyTable, SettingPlace, value_row_key};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn id(tag: &str) -> Id {
    Id::of(
        Purpose::new("test.gate.export_with_secrets_setting"),
        &[tag.as_bytes()],
    )
}

fn open_with_secret() -> (tempfile::TempDir, Gate, SecretId) {
    let dir = tempfile::tempdir().expect("tempdir");
    let keystore = Keystore::open(&dir.path().join("keys")).expect("keystore opens");
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore,
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Founder".to_string(),
        times: at(1_000),
    })
    .expect("vault opens");
    let put = PutArgs {
        bindings: vec![Binding {
            account: id("service-account"),
            destination: Destination {
                host: "api.example".into(),
                subdomains: false,
            },
            purpose: Name::new("secret.test_purpose"),
        }],
        placement: Placement::BearerHeader,
        paid: false,
        value: b"kept-token-value".to_vec(),
    };
    let (out, receipt) = expect_done(call_owner(
        &mut gate,
        "put-secret",
        "secret.put",
        &put,
        at(1_100),
    ));
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    let kept: PutDone = postcard::from_bytes(&out).expect("PutDone decodes");
    (dir, gate, kept.secret)
}

fn call_owner<T: Serialize>(
    gate: &mut Gate,
    label: &str,
    verb: &str,
    form: &T,
    t: Times,
) -> CallAnswer {
    let verb_name = Name::parse(verb).expect("valid verb name");
    let place = vault_place();
    let from_input = gate
        .tables
        .verbs
        .get(&verb_name)
        .is_some_and(|e| e.decl.place == PlaceFrom::Input);
    let input = ActInput {
        place: from_input.then_some(place),
        args: postcard::to_allocvec(form).expect("args encode"),
        ..ActInput::default()
    }
    .encode();
    let call = CallId::of(&[label.as_bytes()]);
    let presented = gate
        .present_signing_key(call, t)
        .expect("machine signs for owner");
    gate.call(
        CallReq {
            call,
            verb: verb_name,
            input,
            presented,
            for_whom: None,
            place,
        },
        t,
    )
}

fn expect_done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("expected CallAnswer::Done, got {other:?}"),
    }
}

fn custody_state(gate: &Gate, secret: SecretId) -> (CustodyRecord, Id) {
    let snap = gate.store.snapshot();
    let row = snap
        .get(&RowKey::by_id(TABLE_CUSTODY, secret.0))
        .expect("custody row exists");
    let record = custody_record_of(&row).expect("custody record decodes");
    (record, row.version())
}

fn archive_taken_count(gate: &Gate) -> usize {
    gate.store.snapshot().scan(&TABLE_ARCHIVE_TAKEN, b"").len()
}

fn assert_export_with_values_ok(
    gate: &mut Gate,
    label: &str,
    secret: SecretId,
    t: Times,
    expected_reveals: u32,
) {
    let archives_before = archive_taken_count(gate);
    let (output, receipt) = expect_done(call_owner(
        gate,
        label,
        "replica.export_with_secrets",
        &(),
        t,
    ));
    assert_eq!(receipt.end, ReceiptEnd::Applied);

    let mut files: BTreeMap<String, Vec<u8>> =
        postcard::from_bytes(&output).expect("archive files decode");
    let sealed_bytes = files
        .remove(FILE_SEALED_VALUES)
        .expect("secrets.sealed present");
    let sealed = SealedValues::from_bytes(&sealed_bytes).expect("SealedValues decodes");
    let key_bytes = files.remove(FILE_VALUES_KEY).expect("secrets.key present");
    assert_eq!(key_bytes.len(), 32, "secrets.key must be 32 bytes");

    let archive = VaultArchive::from_files(files);
    verify_archive(&archive).expect("archive verifies without the two secret files");
    assert_eq!(
        Some(sealed.archive()),
        archive.id(),
        "sealed values bound to archive id"
    );
    assert_eq!(sealed.count(), 1, "one kept secret sealed");

    let (record, _) = custody_state(gate, secret);
    assert_eq!(record.reveals, expected_reveals, "reveal count incremented");
    assert_eq!(archive_taken_count(gate), archives_before + 1);
}

fn assert_export_with_values_refused(gate: &mut Gate, label: &str, secret: SecretId, t: Times) {
    let (before_record, before_version) = custody_state(gate, secret);
    let archives_before = archive_taken_count(gate);

    let answer = call_owner(gate, label, "replica.export_with_secrets", &(), t);
    let (refusal, receipt) = match answer {
        CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
        other => panic!("expected CallAnswer::Refused, got {other:?}"),
    };
    assert_eq!(
        refusal.word, ARCHIVE_VALUES_OFF,
        "unexpected refusal word: {refusal}"
    );
    assert!(
        refusal.why.contains(KEY_ARCHIVE_CARRIES_VALUES.as_str()),
        "refusal why must name {}: {}",
        KEY_ARCHIVE_CARRIES_VALUES,
        refusal.why
    );
    if let Some(r) = receipt {
        assert_eq!(r.end, ReceiptEnd::Refused);
        assert!(
            r.changed
                .iter()
                .all(|k| k.table != TABLE_CUSTODY && k.table != TABLE_ARCHIVE_TAKEN),
            "refused call must not change custody or archive tables: {:?}",
            r.changed
        );
    }

    let (after_record, after_version) = custody_state(gate, secret);
    assert_eq!(
        after_record.reveals, before_record.reveals,
        "reveal count must not change on refusal"
    );
    assert_eq!(
        after_version, before_version,
        "custody row version must not change on refusal"
    );
    assert_eq!(
        archive_taken_count(gate),
        archives_before,
        "no archive_taken row may be written on refusal"
    );
}

fn rebuild_tables_with_key(
    tables: &core_pack::Tables,
    replacement: Option<KeyDecl>,
) -> Arc<core_pack::Tables> {
    let mut decls = Vec::new();
    let mut supplied = Vec::new();
    let mut seen_rules = BTreeSet::new();
    for decl in tables.keys.iter() {
        let owner = tables.keys.owner_of(&decl.name).expect("key owner").clone();
        if decl.name == KEY_ARCHIVE_CARRIES_VALUES {
            if let Some(ref rep) = replacement {
                decls.push((owner, rep.clone()));
            }
            continue;
        }
        if let (Some(rule_name), Some(rule)) =
            (&decl.supplied_rule, tables.keys.supplied(&decl.name))
            && seen_rules.insert(rule_name.clone())
        {
            supplied.push((owner.clone(), rule_name.clone(), *rule));
        }
        decls.push((owner, decl.clone()));
    }
    let mut next = tables.clone();
    next.keys = KeyTable::build_with(decls, supplied).expect("rebuild KeyTable");
    Arc::new(next)
}

#[test]
fn export_with_secrets_obeys_archive_carries_values() {
    // 1. Control: absent (default true) and explicitly true at the vault.
    let (_dir, mut gate, secret) = open_with_secret();
    let vault_setting_key = value_row_key(&KEY_ARCHIVE_CARRIES_VALUES, &SettingPlace::Vault);
    assert!(
        gate.store.snapshot().get(&vault_setting_key).is_none(),
        "setting row starts absent"
    );
    assert_eq!(custody_state(&gate, secret).0.reveals, 0);

    assert_export_with_values_ok(&mut gate, "export-default", secret, at(2_000), 1);

    let set_true = SlotValue {
        key: KEY_ARCHIVE_CARRIES_VALUES,
        place: SettingPlace::Vault,
        value: Value::Bool(true),
    };
    let (_, receipt) = expect_done(call_owner(
        &mut gate,
        "set-true",
        "setting.set",
        &set_true,
        at(2_100),
    ));
    assert_eq!(receipt.end, ReceiptEnd::Applied);

    assert_export_with_values_ok(&mut gate, "export-explicit-true", secret, at(2_200), 2);

    // 2. Switch set false at the vault: export_with_secrets is refused; plain export still works.
    let set_false = SlotValue {
        key: KEY_ARCHIVE_CARRIES_VALUES,
        place: SettingPlace::Vault,
        value: Value::Bool(false),
    };
    let (_, receipt) = expect_done(call_owner(
        &mut gate,
        "set-false",
        "setting.set",
        &set_false,
        at(2_300),
    ));
    assert_eq!(receipt.end, ReceiptEnd::Applied);

    assert_export_with_values_refused(&mut gate, "export-when-false", secret, at(2_400));

    let archives_before_plain = archive_taken_count(&gate);
    let (plain_output, plain_receipt) = expect_done(call_owner(
        &mut gate,
        "plain-export",
        "replica.export",
        &(),
        at(2_500),
    ));
    assert_eq!(plain_receipt.end, ReceiptEnd::Applied);
    let plain_files: BTreeMap<String, Vec<u8>> =
        postcard::from_bytes(&plain_output).expect("plain archive files decode");
    assert!(
        !plain_files.contains_key(FILE_SEALED_VALUES),
        "plain export must not carry secrets.sealed"
    );
    assert!(
        !plain_files.contains_key(FILE_VALUES_KEY),
        "plain export must not carry secrets.key"
    );
    verify_archive(&VaultArchive::from_files(plain_files)).expect("plain archive verifies");
    assert_eq!(
        custody_state(&gate, secret).0.reveals,
        2,
        "plain export counts no reveal"
    );
    assert_eq!(archive_taken_count(&gate), archives_before_plain + 1);

    // 3a. Unreadable setting row in the store reads as strictest (false).
    {
        let (_dir_corrupt, mut corrupt_gate, corrupt_secret) = open_with_secret();
        let owner = corrupt_gate
            .folded
            .people
            .first_person()
            .expect("first person exists");
        let row_key = value_row_key(&KEY_ARCHIVE_CARRIES_VALUES, &SettingPlace::Vault);
        let batch = Batch::new()
            .expect(row_key.clone(), Expected::Absent)
            .put(Draft::new(
                row_key,
                KIND_VALUE,
                vault_place(),
                vec![0xff, 0xff, 0xff],
            ));
        let plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"corrupt-archive-setting-row"]),
                verb: Name::new("setting.set"),
                actor: Holder::person(owner),
                for_whom: Holder::person(owner),
                place: vault_place(),
                under: Vec::new(),
                origin: Origin::Host,
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit_at(&mut corrupt_gate, plan, at(3_000)).expect("corrupted row commits");

        assert_export_with_values_refused(
            &mut corrupt_gate,
            "export-corrupt-row",
            corrupt_secret,
            at(3_100),
        );
    }

    // 3b. Missing key declaration in tables.keys reads as strictest (false).
    {
        let (_dir_missing, mut missing_gate, missing_secret) = open_with_secret();
        missing_gate.tables = rebuild_tables_with_key(&missing_gate.tables, None);
        assert_export_with_values_refused(
            &mut missing_gate,
            "export-missing-key",
            missing_secret,
            at(4_000),
        );
    }

    // 3c. Non-Bool key declaration in tables.keys reads as strictest (false).
    {
        let (_dir_non_bool, mut non_bool_gate, non_bool_secret) = open_with_secret();
        let non_bool_decl = KeyDecl::new(
            KEY_ARCHIVE_CARRIES_VALUES,
            Value::Text("true".into()),
            Value::Text("true".into()),
            CompareRule::NotComparable,
        );
        non_bool_gate.tables = rebuild_tables_with_key(&non_bool_gate.tables, Some(non_bool_decl));
        assert_export_with_values_refused(
            &mut non_bool_gate,
            "export-non-bool-key",
            non_bool_secret,
            at(5_000),
        );
    }
}
