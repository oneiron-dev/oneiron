//! Any persisted residue of an ordinary read, including a deferred commit,
//! would disclose that read after a restart.
use super::line_of_calls::{by_owner, owner_input, put, read, vault, verify_write};
use super::*;
use crate::commit::{
    Said, TABLE_RECEIPT_PLACE_OPENING, TABLE_RECEIPT_SIGNATURE, commit_at, commit_plain_read_at,
    read_receipt,
};
use crate::core_body::part_a::memory::READ_ROW;
use crate::core_body::part_a::pack::CatalogueAnswer;
use crate::effect::{IntentKey, ReadLeft};
use crate::kinds::{TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, TABLE_RUN_MEASURE};
use crate::open::plan_of;
use core_pack_api::declaration::{
    InstallConsent, InstallPreview, InstallScreen, ReplaceTarget, SwitchOffAsk,
};
use core_setting::Value;
use std::path::{Path, PathBuf};

/// Every table a receipt may have a row in, and the one of its measurement.
const OF_A_RECEIPT: [Name; 6] = [
    TABLE_RECEIPT,
    TABLE_RECEIPT_LINE,
    TABLE_RECEIPT_LINE_HERE,
    TABLE_RECEIPT_SIGNATURE,
    TABLE_RECEIPT_PLACE_OPENING,
    TABLE_RUN_MEASURE,
];

fn files_in(dir: &Path, found: &mut BTreeMap<PathBuf, (usize, Id)>) {
    for entry in std::fs::read_dir(dir).expect("a folder") {
        let path = entry.expect("an entry of the folder").path();
        if path.is_dir() {
            files_in(&path, found);
        } else {
            let bytes = std::fs::read(&path).expect("a file");
            found.insert(path, (bytes.len(), Id::of(P, &[&bytes])));
        }
    }
}

/// What a commit would move: the files of the store, the last commit published and the last on the disk, and the
/// count of rows in each table of a receipt.
type Kept = (BTreeMap<PathBuf, (usize, Id)>, u64, u64, Vec<usize>);

fn kept(gate: &Gate, dir: &Path) -> Kept {
    let mut files = BTreeMap::new();
    files_in(&dir.join("vault"), &mut files);
    let view = gate.store.snapshot();
    let rows = OF_A_RECEIPT
        .iter()
        .map(|table| view.scan(table, b"").len())
        .collect();
    (files, gate.seq(), gate.durable_seq(), rows)
}

#[test]
fn two_hundred_plain_reads_leave_no_byte_and_no_receipt_and_give_their_exact_answers() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut gate = vault(dir.path());
    let texts = [
        "the heron nests by the marsh",
        "the boat is tarred in May",
        "the gate key hangs left",
    ];
    let records = texts
        .into_iter()
        .zip(2_000..)
        .map(|(text, ms)| (put(&mut gate, text, ms).0, text))
        .collect::<Vec<_>>();
    let before = kept(&gate, dir.path());
    assert!(
        before.3[0] > 0 && before.3[3] > 0,
        "the writes left receipts and signatures: {:?}",
        before.3
    );

    for ((key, text), ms) in records.iter().cycle().take(200).zip(3_000..) {
        assert_eq!(read(&mut gate, key, ms), *text);
    }
    assert_eq!(kept(&gate, dir.path()), before, "nothing is left of them");
    assert_eq!(gate.reads_due_in(), None, "no commit waits for the disk");
    assert!(
        receipts(&gate).iter().all(|kept| kept.verb != READ_ROW),
        "no receipt in the vault names a read"
    );
}

#[test]
fn a_write_after_a_plain_read_leaves_its_receipt_and_the_machines_dual_signature() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut gate = vault(dir.path());
    let read = crate::core_body::part_b::vault::READ;
    done(by_owner(&mut gate, "a read", read, &(), at(2_000)));
    let before = gate.seq();
    let (key, receipt) = put(&mut gate, "the tide table hangs in the shed", 2_100);
    assert_eq!(
        (gate.seq(), gate.durable_seq()),
        (before + 1, before + 1),
        "one commit, on the disk at its answer"
    );
    verify_write(&gate, &key, &receipt);
}

#[test]
fn a_plain_read_whose_pin_no_longer_holds_is_refused_and_leaves_nothing() {
    let mut gate = bench();
    let pinned = core_rows::store::storage_id_draft(id("copy"), world()).key;
    let before = (gate.seq(), receipts(&gate).len());
    let mut read = |is: Expected| {
        let plan = plan_of(
            CallId::of(&[b"a pinned read"]),
            NOTES_LIST,
            Holder::person(ann()),
            Origin::Host,
            ReceiptEnd::Applied,
            Batch::new().expect(pinned.clone(), is),
        );
        commit_plain_read_at(&mut gate, plan, at(30), Said::default())
    };
    let stale = read(Expected::Absent).expect_err("the pinned row is there");
    assert_eq!(stale.word, crate::words::STALE);
    let answered = read(Expected::Present).expect("the pin holds");
    assert_eq!(answered.committed.seq, before.0);
    assert_eq!((gate.seq(), receipts(&gate).len()), before);
}

/// A read whose request left the vault keeps its receipt, though its own commit would hold the receipt alone. The
/// record that it left counts by its key: this one's body, which names no request, does not read back.
#[test]
fn a_read_that_left_the_vault_keeps_its_receipt() {
    let mut gate = bench();
    let call = CallId::of(&[b"a read outside"]);
    let ends = |end, batch| {
        let by = Holder::person(ann());
        plan_of(call, NOTES_LIST, by, Origin::Host, end, batch)
    };
    let left = ReadLeft {
        key: IntentKey { call, number: 0 },
        verb: NOTES_LIST,
        port: Name::new("notes.port"),
        operation: Name::new("notes.port.look"),
        written: Moment(20),
        request: None,
    };
    let leaves = ends(ReceiptEnd::ReadLeft, Batch::new().put(left.draft(world())));
    commit_at(&mut gate, leaves, at(20)).expect("that it leaves is recorded");

    let read = ends(ReceiptEnd::Applied, Batch::new());
    let read = commit_plain_read_at(&mut gate, read, at(30), Said::default()).expect("it ends");
    let kept = read_receipt(&gate.store.snapshot(), &read.receipt.id);
    assert_eq!(kept.map(|kept| kept.end), Some(ReceiptEnd::Applied));
}

/// A source may be supplied by any provider. Both its resolved bytes and the current
/// ref are part of consent, not just the hash in the manifest.
#[test]
fn moving_a_ref_invalidates_the_entire_install_even_with_the_same_manifest() {
    use core_pack_api::declaration::{BundleMember, PackageRow, ResolvedMember};
    use core_rows::store::BlobHash;
    let mut gate = bench();
    let guard = core_checkin::GuardedEffect::Erase.switch_key().unwrap();
    let mut decl = Declaration::new(Name::new("shelf"), Version::new(1, 0, 0));
    decl.switches_off.push(SwitchOffAsk {
        target: guard.clone(),
        purpose: "preview cleanup".into(),
    });
    let hash = BlobHash::of(&decl.encode());
    let key = RowKey::new(NOTE, hash.to_hex().into_bytes());
    let reference = RowKey::new(NOTE, b"stable".to_vec());
    let package = PackageRow {
        kind: NOTE,
        taker: NOTES,
        blob: hash,
        bytes_len: decl.encode().len() as u64,
        files: 1,
        hub: id("shelf"),
        ref_string: "stable".into(),
        expected: None,
        resolved: Some(ResolvedMember {
            member: BundleMember {
                repo: Some("heron/shelf".into()),
                reference: "stable".into(),
                commit: "a".repeat(40),
                subdirectory: None,
                member_path: "pack".into(),
                integrity: None,
            },
            reference: reference.clone(),
            content_hash: hash.to_hex(),
            member_hash: decl.content_hash(),
        }),
    };
    let fetch = |name: &str, revision: &str| {
        let batch = Batch::new().put(Draft::of(reference.clone(), NOTE, world(), &revision));
        plan_of(
            CallId::of(&[name.as_bytes()]),
            NOTES_WRITE,
            Holder::person(ann()),
            Origin::Host,
            ReceiptEnd::Applied,
            batch,
        )
    };
    let mut first = fetch("fetch", "one");
    first.batch = first
        .batch
        .put(Draft::in_form(key.clone(), NOTE, world(), &package).unwrap());
    commit_at(&mut gate, first, at(20)).unwrap();
    let preview = InstallPreview {
        declaration: decl.encode(),
        package: Some(key),
        rollback: None,
        receipt_requested: false,
    };
    let frame = |args| {
        ActInput {
            args,
            ..ActInput::default()
        }
        .encode()
    };
    let ask = req(
        "review",
        core_pack_api::AGENTS_BROUGHT,
        frame(core_rows::form::encode(&preview).unwrap()),
        None,
    );
    let screen: InstallScreen = postcard::from_bytes(&done(gate.call(ask, at(30))).0).unwrap();
    let yes = InstallConsent {
        preview,
        approved: screen.approval(),
    };
    commit_at(&mut gate, fetch("move", "two"), at(40)).unwrap();
    let install = req(
        "yes",
        core_pack::verbs::INSTALL,
        frame(core_rows::form::encode(&yes).unwrap()),
        None,
    );
    let (why, receipt) = refused(gate.call(install, at(50)));
    assert_eq!(why.word, crate::words::STALE);
    assert!(receipt.unwrap().changed.is_empty());
    let view = gate.store.snapshot();
    assert!(core_pack::read_row(&view, &decl.name).unwrap().is_none());
    let value = core_setting::value_in_force(
        &view,
        &gate.tables.keys,
        &guard,
        &core_setting::ReadAt::vault(),
    )
    .unwrap();
    assert_eq!(value.value, core_setting::Value::Bool(true));
}

fn guard() -> Name {
    core_checkin::GuardedEffect::Erase.switch_key().unwrap()
}

const POLICY: Name = core_decls::pack::keys::ASK_ON_EVERY_UPGRADE;

fn overrides() -> Declaration {
    let mut decl = Declaration::new(Name::new("overrides"), Version::new(1, 0, 0));
    decl.replaces.push(ReplaceTarget {
        target: POLICY,
        purpose: "review each upgrade".into(),
        compatibility: Value::Bool(false),
        value: Value::Bool(true),
    });
    decl.switches_off.push(SwitchOffAsk {
        target: guard(),
        purpose: "cleanup".into(),
    });
    decl
}

fn assert_override(gate: &Gate, active: bool) {
    let view = gate.store.snapshot();
    for (key, expected) in [(guard(), !active), (POLICY, active)] {
        let read = core_setting::value_in_force(
            &view,
            &gate.tables.keys,
            &key,
            &core_setting::ReadAt::vault(),
        )
        .unwrap();
        assert_eq!(read.value, Value::Bool(expected), "{key}");
    }
}

fn install(gate: &mut Gate, tag: &str, args: Vec<u8>, ms: u64) -> CallAnswer {
    owner_input(
        gate,
        tag,
        core_pack::verbs::INSTALL,
        ActInput {
            args,
            ..ActInput::default()
        },
        at(ms),
    )
}

fn review(gate: &mut Gate, decl: &Declaration, rollback: Option<Id>, ms: u64) -> Vec<u8> {
    let preview = InstallPreview {
        declaration: decl.encode(),
        package: None,
        rollback,
        receipt_requested: rollback.is_none(),
    };
    let args = core_rows::form::encode(&preview).unwrap();
    let (out, _) = done(owner_input(
        gate,
        &format!("review {ms}"),
        core_pack_api::AGENTS_BROUGHT,
        ActInput {
            args,
            ..ActInput::default()
        },
        at(ms),
    ));
    let screen: InstallScreen = postcard::from_bytes(&out).unwrap();
    assert_eq!(screen.impact.as_ref().unwrap().settings.len(), 2);
    core_rows::form::encode(&InstallConsent {
        preview,
        approved: screen.approval(),
    })
    .unwrap()
}

fn reverse(
    gate: &mut Gate,
    decl: &Declaration,
    receipt: &Receipt,
    ms: u64,
) -> (Option<PackState>, Receipt) {
    let consent = review(gate, decl, Some(receipt.id.0), ms);
    let (out, receipt) = done(install(gate, "reverse", consent, ms + 100));
    let answer: CatalogueAnswer = postcard::from_bytes(&out).unwrap();
    let selection = answer.selection.unwrap();
    assert!(!selection.receipt_requested && selection.receipt.is_none());
    assert_eq!(selection.changed.len(), 2);
    assert!(!receipt.changed.is_empty());
    assert_override(gate, false);
    (answer.row.map(|r| r.state), receipt)
}

#[test]
fn an_override_is_a_signed_setting_not_a_manifest_grant_and_restores_the_previous_slot_after_restart()
 {
    use crate::core_body::part_a::setting;
    use core_setting::SettingPlace;
    let dir = tempfile::tempdir().unwrap();
    let mut gate = vault(dir.path());
    assert_override(&gate, false);
    let guard = guard();
    let decl = overrides();
    refused(install(&mut gate, "manifest", decl.encode(), 2000));
    let stale = review(&mut gate, &decl, None, 2100);
    let prior = setting::SlotValue {
        key: guard.clone(),
        place: SettingPlace::Vault,
        value: Value::Bool(true),
    };
    done(by_owner(
        &mut gate,
        "explicit",
        setting::SET,
        &prior,
        at(2200),
    ));
    refused(install(&mut gate, "stale", stale, 2300));
    assert!(
        core_pack::read_row(&gate.store.snapshot(), &decl.name)
            .unwrap()
            .is_none()
    );
    assert_override(&gate, false);
    let consent = review(&mut gate, &decl, None, 2400);
    let (output, receipt) = done(install(&mut gate, "approve", consent, 2500));
    let answer: CatalogueAnswer = postcard::from_bytes(&output).unwrap();
    assert!(answer.selection.unwrap().receipt.is_some());
    assert_eq!(receipt.acts.len(), 3);
    drop(gate);
    let mut gate = vault(dir.path());
    assert_override(&gate, true);
    reverse(&mut gate, &decl, &receipt, 3100);
    assert!(
        gate.store
            .snapshot()
            .get(&core_setting::value_row_key(&guard, &SettingPlace::Vault))
            .is_some()
    );
}

#[test]
fn rollback_of_removed_pack_in_rooted_vault_leaves_pack_removed_and_emits_no_install_act() {
    let dir = tempfile::tempdir().unwrap();
    let mut gate = vault(dir.path());
    assert_override(&gate, false);
    let mut decl = overrides();
    decl.body = BodyForm::Compiled;
    decl.grant_asked.powers.insert(Name::new("memory.read"));
    let job = core_decls::schedule::JobDecl::new(
        Name::new("overrides.tidy"),
        core_decls::schedule::When::Every { period_ms: 1_000 },
    );
    decl.jobs.push(job.clone());
    let due_key = core_schedule::DueKey::new(job.name.clone(), None);
    let due = due_key.row_key();
    let pack_holder = crate::judge::pack_holder(&decl.name);

    let consent = review(&mut gate, &decl, None, 2100);
    let (held, _) = held_of(install(&mut gate, "approve", consent, 2200));
    let (held_row, _) = read_held(&gate.store.snapshot(), &held).expect("the install is held");
    done(by_owner(
        &mut gate,
        "confirm install",
        Name::new("checkin.answer"),
        &AnswerArgs {
            ask: held_row.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::ConfirmByHand,
            effect: held_row.effect,
        },
        at(2220),
    ));
    let (output, install_receipt) = done(resume_held(&mut gate, held, at(2240)));
    let installed: CatalogueAnswer = postcard::from_bytes(&output).unwrap();
    assert_eq!(installed.row.map(|r| r.state), Some(PackState::Active));
    assert_override(&gate, true);
    assert!(!gate.folded.grant.standing_of(&pack_holder).is_empty());
    assert!(gate.store.snapshot().get(&due).is_some());

    done(by_owner(
        &mut gate,
        "remove",
        core_pack::verbs::REMOVE,
        &decl.name,
        at(2300),
    ));
    let (removed_stored, removed_row) = core_pack::read_row(&gate.store.snapshot(), &decl.name)
        .unwrap()
        .expect("removed pack keeps its catalogue row");
    assert_eq!(removed_row.state, PackState::Removed);
    let removed_version = removed_stored.version();
    assert_override(&gate, true);
    assert!(gate.folded.grant.standing_of(&pack_holder).is_empty());

    // Disarm the removed pack's job and drain upkeep markers so tables no longer include the pack.
    let disarm =
        core_schedule::disarm(&gate.store.snapshot(), &due_key, at(2350).recording).unwrap();
    commit_at(
        &mut gate,
        plan_of(
            CallId::of(&[b"disarm removed job"]),
            core_pack::verbs::REMOVE,
            Holder::person(ann()),
            Origin::Host,
            ReceiptEnd::Applied,
            disarm,
        ),
        at(2350),
    )
    .unwrap();
    gate.tick(at(2400), crate::tick::TickBudget::default());
    assert!(gate.store.snapshot().get(&due).is_none());
    assert!(
        gate.store
            .markers(&core_pack::WORK_REBUILD_VERB_TABLE)
            .is_empty()
    );

    let (state, rollback_receipt) = reverse(&mut gate, &decl, &install_receipt, 2500);
    assert_eq!(state, Some(PackState::Removed));
    let snap = gate.store.snapshot();
    let assert_removed = |gate: &Gate| {
        let view = gate.store.snapshot();
        let (stored, row) = core_pack::read_row(&view, &decl.name)
            .unwrap()
            .expect("removed pack stays in catalogue");
        assert_eq!(row.state, PackState::Removed);
        assert_eq!(stored.version(), removed_version);
        assert!(gate.folded.grant.standing_of(&pack_holder).is_empty());
        assert!(view.get(&due).is_none());
        assert_override(gate, false);
    };
    assert_removed(&gate);
    assert!(
        gate.store
            .markers(&core_pack::WORK_REBUILD_VERB_TABLE)
            .is_empty()
    );
    assert_eq!(rollback_receipt.acts.len(), 2);
    for act_id in &rollback_receipt.acts {
        let act = core_vault::log::act(&snap, act_id).expect("rollback act in log");
        assert_eq!(act.body.kind, core_setting::ACT_SET);
        assert_ne!(act.body.kind, core_pack::ACT_INSTALL);
        assert_ne!(act.body.kind, core_grant::act_kinds::GIVE);
    }

    drop(gate);
    let gate = vault(dir.path());
    assert_removed(&gate);
}
