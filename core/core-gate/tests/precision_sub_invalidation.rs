//! Subscription decisions on the feed items of real commits, before WebSocket output deduplication.
use core_base::register::Name;
use core_decls::grant::{Holder, powers};
use core_gate::call::{BoundKey, ReadDeps, SubscriptionEval};
use core_gate::core_body::part_a::memory::{KindSelection, OWNER_ACCESS, READ_BY_KIND};
use core_gate::{CallId, Gate, Times};
use core_memory::shapes::KIND_RECORD;
use core_people::person::KIND_PERSON;
use core_rows::memory::{KIND_PROJECT, OwnerAccess, OwnerAct, Source, TABLE_ENTITY};
use core_rows::store::{Change, RowKey, View};
use proofs_host::openings::plain;
use proofs_host::{Build, Reach, Vault, log_place};

fn by_kind(gate: &mut Gate, key: &BoundKey, times: Times, kind: Name) -> SubscriptionEval {
    let args = plain(&KindSelection { kind, limit: 0 });
    gate.eval_subscription_read(key, &READ_BY_KIND, args.encode(), log_place(), times)
}

fn deps(answer: SubscriptionEval) -> ReadDeps {
    let SubscriptionEval::Done { deps, .. } = answer else {
        panic!("subscription must succeed: {answer:?}");
    };
    deps
}

#[test]
fn note_write_does_not_invalidate_project_or_person_read_by_kind_subscription() {
    let build = Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_notes::declaration());
    vault.install(&pack_tasks::declaration());
    let reads = vault.with_subscriber(None, |gate, key, times| {
        [
            deps(by_kind(gate, key, times, KIND_PROJECT)),
            deps(by_kind(gate, key, times, KIND_PERSON)),
            deps(gate.eval_subscription_read(
                key,
                &pack_tasks::verbs::LIST,
                plain(&pack_tasks::forms::ListArgs::default()).encode(),
                log_place(),
                times,
            )),
        ]
    });
    let before = vault.host().gate().seq();
    let note: pack_notes::forms::Created = vault.owner(
        pack_notes::verbs::CREATE,
        &pack_notes::forms::CreateArgs {
            kind: "scratchpad".into(),
            title: "Shopping".into(),
            text: "Buy seeds".into(),
            tags: Vec::new(),
            about: Vec::new(),
            overrides: Default::default(),
            source: Source::UserStated,
            written_from: Vec::new(),
            origin: None,
        },
        log_place(),
    );
    let items = vault.host().gate().feed_items_since(before);
    let write = items
        .iter()
        .find(|item| item.entry.key == RowKey::by_id(TABLE_ENTITY, note.note))
        .expect("note entity committed");
    assert_eq!(write.entry.kind, pack_notes::kinds::NOTE);
    for read in reads {
        assert!(!read.matches_item(write), "{read:?}");
    }
}

#[test]
fn project_write_does_invalidate_project_read_by_kind_subscription() {
    let mut vault = Vault::open(Build::default());
    let projects = vault.with_subscriber(None, |gate, key, times| {
        deps(by_kind(gate, key, times, KIND_PROJECT))
    });
    let before = vault.host().gate().seq();
    vault.start_project("Garden", proofs_host::seats::id("garden"));
    // Check the new entity itself, not a structural row written by project.start.
    let items = vault.host().gate().feed_items_since(before);
    let project = items
        .iter()
        .find(|item| item.entry.kind == KIND_PROJECT && !item.entry.deleted)
        .expect("new project entity");
    assert!(projects.matches_item(project), "{projects:?}");
}

#[test]
fn owner_access_audit_commit_does_not_invalidate_unrelated_subscriptions() {
    let mut vault = Vault::open(Build::default());
    let row = vault.keep_record("Private", log_place());
    let (records, log) = vault.with_subscriber(None, |gate, key, times| {
        let log = gate.eval_subscription_read(
            key,
            &OWNER_ACCESS,
            plain(&None::<RowKey>).encode(),
            log_place(),
            times,
        );
        (deps(by_kind(gate, key, times, KIND_RECORD)), deps(log))
    });
    // Current reads no longer write audits. Commit the legacy batch on the closed vault.
    vault.close();
    let (store, mut writer) = vault.machine.closed_store_with_writer();
    let snapshot = store.snapshot();
    let stamp = snapshot.get(&row).unwrap().stamp;
    let audit = OwnerAccess {
        row,
        act: OwnerAct::Read,
        at: stamp.when,
        call: CallId::of(&[b"legacy read"]).0,
    };
    let batch = core_memory::owner_access_step(&audit, log_place());
    writer.apply(Change::from_batch(batch, &stamp)).unwrap();
    let items = store.feed_items_since(snapshot.seq());
    assert!(
        log.matches_any(&items),
        "the audit log still sees its own rows"
    );
    assert!(!records.matches_any(&items), "{records:?}");
}

#[test]
fn grant_revocation_still_invalidates_every_affected_subscription_immediately() {
    let mut vault = Vault::open(Build::default());
    let reader = vault.let_in("Reader", None);
    let grant = vault.grant(
        Holder::person(reader.person),
        None,
        &[powers::READ],
        Reach::Vault,
    );
    let evaluate = |vault: &mut Vault| {
        vault.with_subscriber(Some(&reader.key), |gate, key, times| {
            [KIND_PROJECT, KIND_PERSON].map(|kind| by_kind(gate, key, times, kind))
        })
    };
    let reads = evaluate(&mut vault).map(deps);
    let before = vault.host().gate().seq();
    vault.take_back(grant);
    let items = vault.host().gate().feed_items_since(before);
    let change = items
        .iter()
        .find(|item| item.entry.key.table == core_grant::rows::TABLE_GRANT)
        .expect("revocation updated grant.grant");
    for read in reads {
        assert!(read.matches_item(change), "{read:?}");
    }
    for answer in evaluate(&mut vault) {
        assert!(
            matches!(answer, SubscriptionEval::Refused { .. }),
            "{answer:?}"
        );
    }
}
