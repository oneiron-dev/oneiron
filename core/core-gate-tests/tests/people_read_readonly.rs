//! Read-only invariant of `people.read` through a real rooted `Gate`
//! (`StoreAt::Folder`), both before and after `people.put_out`:
//! - All stored `people.person` rows in `memory.entity` (not only keys in
//!   `everyone_in()`) remain byte-for-byte identical across `people.read`.
//! - Every row in `memory.entity` and every non-`gate.*` row in the store
//!   remains byte-for-byte identical across `people.read`.
//! - `gate.folded.people` and `everyone_in()` are unchanged, `view.seq()`
//!   does not go backwards, and the receipt records no signed acts and no
//!   non-`gate.*` row changes.
//! - Invoking `people.read`'s core body directly produces an empty `Batch`
//!   and no signed `ActDraft`s.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::Holder;
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, CoreAnswer, CoreFacts, Gate, Ports, Receipt, Times};
use core_gate_bodies::core_body::{all as core_verbs, part_b::people};
use core_memory::TABLE_ENTITY;
use core_pack_api::{ActContext, ActInput, PlaceFrom};
use core_people::acts::PutOutHow;
use core_people::person::{KIND_PERSON, PersonRow, read_person};
use core_people::{PeoplePart, PersonId, PersonKind, Standing};
use core_rows::scope::{Moment, ScopeValue};
use core_rows::store::{RowKey, View};
use core_secret::Keystore;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

const GATE_PREFIX: Name = Name::new("gate");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn open_folder_gate(dir: &Path, ms: u64) -> Gate {
    let store_path = dir.join("vault");
    let keys_path = dir.join("keys");
    Gate::open(OpenArgs {
        store: StoreAt::Folder(store_path),
        keystore: Keystore::open(&keys_path).unwrap(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Alice Owner".into(),
        times: at(ms),
    })
    .unwrap()
}

/// The first Owner's call at the vault's own place.
fn owner(gate: &mut Gate, name: &str, verb: Name, args: &impl Serialize, ms: u64) -> CallAnswer {
    let (id, t, place) = (
        CallId::of(&[name.as_bytes(), &ms.to_le_bytes()]),
        at(ms),
        vault_place(),
    );
    let from = gate.tables.verbs.get(&verb).unwrap().decl.place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let presented = gate.present_signing_key(id, t).unwrap();
    let req = CallReq {
        call: id,
        verb,
        input,
        presented,
        for_whom: None,
        place,
    };
    gate.call(req, t)
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("expected CallAnswer::Done, got {other:?}"),
    }
}

/// Invite a second human by link and accept on their own device's proof.
fn let_in(gate: &mut Gate, label: &str, ms: u64) -> PersonId {
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let name = format!("invite {label}");
    let (out, _) = done(owner(gate, &name, people::INVITE, &invite, ms));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: people::Invited = postcard::from_bytes(&handed.answer).unwrap();
    let secret = handed.value.as_slice().try_into().unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let joined = accept_on_own_proof(
        gate,
        &keys,
        &key,
        invited.invitation,
        secret,
        "accept",
        vault_place(),
        at(ms + 1),
    );
    done(joined.unwrap());
    invited.person
}

struct VaultSnapshot {
    person_rows: BTreeMap<Vec<u8>, Vec<u8>>,
    entity_rows: BTreeMap<Vec<u8>, Vec<u8>>,
    non_gate_rows: BTreeMap<RowKey, Vec<u8>>,
    everyone_in: Vec<PersonId>,
    folded_people: PeoplePart,
    seq: u64,
}

/// Full scan of every stored `people.person` row in `memory.entity`
/// (`core_memory::TABLE_ENTITY`), plus all `memory.entity` rows, all
/// non-`gate.*` rows, `everyone_in()`, and `view.seq()`.
fn capture_state(gate: &Gate) -> VaultSnapshot {
    let view = gate.store.snapshot();
    let mut person_rows = BTreeMap::new();
    let mut entity_rows = BTreeMap::new();
    for (key, row) in view.scan(&TABLE_ENTITY, b"") {
        let stored = row.to_stored();
        if row.kind == KIND_PERSON {
            person_rows.insert(key.clone(), stored.clone());
        }
        entity_rows.insert(key, stored);
    }
    let non_gate_rows = view
        .raw_rows()
        .filter(|(key, _)| !key.table.is_under(&GATE_PREFIX))
        .map(|(key, row)| (key.clone(), row.to_stored()))
        .collect();
    VaultSnapshot {
        person_rows,
        entity_rows,
        non_gate_rows,
        everyone_in: gate.folded.people.everyone_in(),
        folded_people: gate.folded.people.clone(),
        seq: view.seq(),
    }
}

fn call_people_read(gate: &mut Gate, call_name: &str, ms: u64) -> (people::WhoIsIn, Receipt) {
    let (out, receipt) = done(owner(gate, call_name, people::READ, &(), ms));
    assert!(
        receipt.acts.is_empty(),
        "people.read must append no signed acts ({call_name})"
    );
    let non_gate_changed: Vec<&RowKey> = receipt
        .changed
        .iter()
        .filter(|key| !key.table.is_under(&GATE_PREFIX))
        .collect();
    assert!(
        non_gate_changed.is_empty(),
        "people.read must change no non-gate row ({call_name}): {non_gate_changed:?}"
    );
    let who = postcard::from_bytes(&out).unwrap();
    (who, receipt)
}

fn run_people_read_body(gate: &Gate, actor: PersonId, ms: u64) -> CoreAnswer {
    let verb = core_verbs()
        .into_iter()
        .find(|v| v.decl.name == people::READ)
        .expect("people.read core verb must be registered");
    assert!(!verb.decl.is_write(), "people.read must be a read verb");
    let times = at(ms);
    let view = gate.store.snapshot();
    let holder = Holder::person(actor);
    let cx = ActContext {
        actor: holder,
        for_whom: holder,
        place: vault_place(),
        settings: Default::default(),
        at: times.recording,
        act: Id::of(
            Purpose::new("test.people_read_readonly"),
            &[&ms.to_le_bytes()],
        ),
        scope: ScopeValue::nothing(actor.0, times.authority),
    };
    let input = ActInput {
        place: (verb.decl.place == PlaceFrom::Input).then_some(vault_place()),
        args: postcard::to_allocvec(&()).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let facts = CoreFacts {
        folded: &gate.folded,
        tables: &gate.tables,
        machine: gate.machine,
        copy: gate.copy,
        times,
        signer: None,
        large_bytes_of: &|key| view.blobs_of_row(key),
        called_by: None,
        parent_fields: &[],
        children_in_vault: &|key, field| core_memory::children_of(&view, key, field),
        owner_access_of: &|| core_decls::grant::OwnerAccess::Closed,
    };
    (verb.run)(&cx, &view, &input, &facts).expect("direct people.read body must succeed")
}

fn assert_direct_body_readonly(
    gate: &Gate,
    actor: PersonId,
    ms: u64,
    expected: &[(PersonId, PersonKind, &str)],
) {
    let answer = run_people_read_body(gate, actor, ms);
    assert!(
        answer.batch.is_empty(),
        "direct people.read body must return an empty batch"
    );
    assert!(
        answer.acts.is_empty(),
        "direct people.read body must return no signed acts"
    );
    let who: people::WhoIsIn = postcard::from_bytes(&answer.output).unwrap();
    assert_labels(&who, expected);
}

fn assert_labels(who: &people::WhoIsIn, expected: &[(PersonId, PersonKind, &str)]) {
    assert_eq!(who.people.len(), expected.len());
    let people_ids: Vec<PersonId> = who.people.iter().map(|(p, _)| *p).collect();
    let label_ids: Vec<PersonId> = who.labels.iter().map(|(p, _)| *p).collect();
    assert_eq!(
        label_ids, people_ids,
        "who.labels must match who.people in exact order"
    );
    for (person, kind, label) in expected {
        assert!(
            who.people.contains(&(*person, *kind)),
            "expected person missing from who.people: {who:?}"
        );
        let found = who.labels.iter().find(|(p, _)| p == person);
        assert_eq!(found.map(|(_, l)| l.as_str()), Some(*label));
    }
}

fn assert_readonly_unchanged(before: &VaultSnapshot, after: &VaultSnapshot, phase: &str) {
    assert_eq!(
        after.person_rows, before.person_rows,
        "stored people.person rows in memory.entity changed ({phase})"
    );
    assert_eq!(
        after.entity_rows, before.entity_rows,
        "stored rows in memory.entity changed ({phase})"
    );
    assert_eq!(
        after.non_gate_rows, before.non_gate_rows,
        "stored non-gate rows changed ({phase})"
    );
    assert_eq!(
        after.everyone_in, before.everyone_in,
        "gate.folded.people.everyone_in() changed ({phase})"
    );
    assert_eq!(
        after.folded_people, before.folded_people,
        "gate.folded.people changed ({phase})"
    );
    assert!(
        after.seq >= before.seq,
        "view.seq() went backwards ({phase}): {} < {}",
        after.seq,
        before.seq
    );
}

fn assert_person_row(gate: &Gate, person: &PersonId, expected: &PersonRow, context: &str) {
    let view = gate.store.snapshot();
    let row = read_person(&view, person).expect("person row must remain stored");
    assert_eq!(&row, expected, "stored PersonRow changed ({context})");
}

#[test]
fn people_read_is_strictly_readonly_before_and_after_put_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut gate = open_folder_gate(dir.path(), 1_000);
    assert!(gate.folded.rooted, "test vault must be rooted");

    let first = gate.folded.people.first_person().unwrap();
    let second = let_in(&mut gate, "Bob Member", 1_100);
    let both = [
        (first, PersonKind::Human, "Alice Owner"),
        (second, PersonKind::Human, "Bob Member"),
    ];

    // Phase 1: Whole-vault read-only check BEFORE people.put_out.
    let before = capture_state(&gate);
    assert_eq!(before.person_rows.len(), 2);
    assert_eq!(before.everyone_in.len(), 2);
    assert_direct_body_readonly(&gate, first, 1_190, &both);

    let (who_before, _) = call_people_read(&mut gate, "people read before put_out", 1_200);
    assert_labels(&who_before, &both);

    let after = capture_state(&gate);
    assert_readonly_unchanged(&before, &after, "before put_out");
    assert_direct_body_readonly(&gate, first, 1_210, &both);

    // Phase 2: Whole-vault read-only check AFTER people.put_out.
    let put_out = people::PutOutArgs {
        person: second,
        how: PutOutHow::Remove,
    };
    done(owner(
        &mut gate,
        "put out second",
        people::PUT_OUT,
        &put_out,
        1_300,
    ));

    let only_first = [(first, PersonKind::Human, "Alice Owner")];
    let before_out = capture_state(&gate);
    assert_eq!(
        before_out.person_rows.len(),
        2,
        "put-out person row stays in memory.entity and is covered by the full scan"
    );
    assert_eq!(before_out.everyone_in, vec![first]);

    let pre_out_view = gate.store.snapshot();
    let remaining_before = read_person(&pre_out_view, &first).unwrap();
    let removed_before = read_person(&pre_out_view, &second).unwrap();
    assert_eq!(remaining_before.label, "Alice Owner");
    assert_eq!(remaining_before.standing, Standing::In);
    assert_eq!(removed_before.label, "Bob Member");
    assert_eq!(removed_before.standing, Standing::Out);
    assert_direct_body_readonly(&gate, first, 1_390, &only_first);

    let (who_after_out, _) = call_people_read(&mut gate, "people read after put_out", 1_400);
    assert_labels(&who_after_out, &only_first);
    assert!(!who_after_out.people.iter().any(|(p, _)| *p == second));
    assert!(!who_after_out.labels.iter().any(|(p, _)| *p == second));

    let after_out = capture_state(&gate);
    assert_readonly_unchanged(&before_out, &after_out, "after put_out");
    assert_person_row(&gate, &first, &remaining_before, "remaining after put_out");
    assert_person_row(&gate, &second, &removed_before, "removed after put_out");
    assert_direct_body_readonly(&gate, first, 1_410, &only_first);

    // Phase 3: Reopen persisted StoreAt::Folder vault and verify read-only persistence.
    drop(gate);
    let mut reopened = open_folder_gate(dir.path(), 2_000);
    assert!(reopened.folded.rooted, "reopened vault remains rooted");
    let reopened_before = capture_state(&reopened);
    assert_eq!(
        reopened_before.person_rows, before_out.person_rows,
        "persisted folder people.person rows must remain byte-for-byte identical"
    );

    let (who_reopened, _) = call_people_read(&mut reopened, "people read after reopen", 2_100);
    assert_labels(&who_reopened, &only_first);
    assert!(!who_reopened.people.iter().any(|(p, _)| *p == second));
    assert!(!who_reopened.labels.iter().any(|(p, _)| *p == second));

    let reopened_after = capture_state(&reopened);
    assert_readonly_unchanged(&reopened_before, &reopened_after, "after reopen");
    assert_person_row(
        &reopened,
        &first,
        &remaining_before,
        "remaining after reopen",
    );
    assert_direct_body_readonly(&reopened, first, 2_110, &only_first);
}
