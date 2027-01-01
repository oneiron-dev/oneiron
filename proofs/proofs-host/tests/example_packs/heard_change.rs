//! A heard change (need G2), from a pack's seat: `labels` hears the notes pack's kind and labels each note once.

use super::home;
use super::labels::{self, HEARD, KIND_LABEL, Label};
use core_gate::types::{Receipt, ReceiptEnd};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::RowKey;
use core_secret::KeyHandle;
use proofs_host::{Build, Vault};
use proofs_test_client::forms::{PutArgs, PutOutput};

/// The build of these tests: the core, the notes pack and the pack that hears it.
fn build() -> Build {
    Build::default()
        .with_pack(
            proofs_test_client::declaration(),
            proofs_test_client::body(),
        )
        .with_pack(labels::declaration(), labels::body())
}

/// A rooted vault with both packs installed, each with the core's verb and one tick.
fn vault() -> Vault {
    let mut vault = Vault::open(build());
    vault.install(&proofs_test_client::declaration());
    vault.install(&labels::declaration());
    vault
}

/// A note written through the notes pack's verb, by the Owner (`None`) or a person: the key of its row.
pub fn put(vault: &mut Vault, who: Option<KeyHandle>, text: &str) -> RowKey {
    let put: PutOutput = vault.done_by(
        who,
        proofs_test_client::verbs::PUT,
        &PutArgs {
            text: text.to_string(),
        },
        home(),
    );
    record_key(RecordId(put.note))
}

// Opening and closing the job try also write receipts under HEARD.
fn heard_in(receipts: &[Receipt]) -> usize {
    receipts
        .iter()
        .filter(|r| {
            r.verb == HEARD && r.end == ReceiptEnd::Applied && r.actor.kind == HolderKind::Pack
        })
        .count()
}

#[test]
#[ignore = "a note at a world and its label do not reach the second paired machine of the set-up: line NEED-NOW U-2 for the lead"]
fn on_two_paired_machines_that_both_hold_the_note_one_labels_not_both() {
    let mut first = vault();
    let mut second = first.pair_a_second_machine();
    let note = put(&mut first, None, "buy seeds");
    // The second machine is given the note before the first has ticked: it could label it, and must not.
    first.exchange_with(&mut second);
    second.reopen();
    let held = second.tables_holding(&note.key);
    assert!(
        held.iter().any(|table| table.starts_with("memory.record")),
        "the second machine holds the note: {held:?}"
    );
    second.reopen();
    let on_second = heard_in(&second.ticks(8));
    let on_first = heard_in(&first.ticks(8));
    first.exchange_with(&mut second);
    let again = heard_in(&second.ticks(8)) + heard_in(&first.ticks(8));
    assert_eq!(
        (on_first, on_second, again),
        (1, 0, 0),
        "the vault's home machine labels, the other does not"
    );
    let home_machine = first.this_machine().id;
    let labels_on = |vault: &mut Vault| -> Vec<_> {
        vault
            .stored_rows()
            .into_iter()
            .filter(|(key, _)| key.table == KIND_LABEL)
            .map(|(key, row)| (key.key, row.stamp.machine))
            .collect()
    };
    assert_eq!(
        labels_on(&mut first),
        vec![(note.key.clone(), home_machine)],
        "one label, written on the home machine"
    );
    assert_eq!(
        labels_on(&mut second),
        vec![(note.key, home_machine)],
        "the second machine holds the home machine's label"
    );
}

#[test]
#[ignore = "a pack that hears is told nothing of the rows written before it came into force, and a hearing job cannot ask for them: line NEED-NOW U-3 for the lead"]
fn notes_written_before_the_pack_was_installed_are_told_to_it_at_its_first_tick() {
    let mut vault = Vault::open(build());
    vault.install(&proofs_test_client::declaration());
    let notes: Vec<Vec<u8>> = (0..2)
        .map(|n| put(&mut vault, None, &format!("an older note {n}")).key)
        .collect();
    vault.install(&labels::declaration());
    vault.ticks(8);
    let mut labels: Vec<_> = vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| key.table == KIND_LABEL)
        .map(|(key, row)| (row.read_in_form::<Label>().expect("label"), key.key))
        .collect();
    labels.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        labels.into_iter().map(|(_, key)| key).collect::<Vec<_>>(),
        notes
    );
}
