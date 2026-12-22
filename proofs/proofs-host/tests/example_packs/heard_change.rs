//! A heard change (need G2), from a pack's seat: `labels` hears the notes pack's kind and labels each note once.

use super::labels::{self, HEARD, KIND_LABEL, Label, PLAIN};
use super::{home, vault_place};
use core_gate::types::{Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::{ActInput, HeardChange, HeardChanges, HeardHow};
use core_pack_api::decls::grant::{HolderKind, powers};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_grant::fold::TakeBack;
use core_grant::{GrantId, Reach};
use core_secret::KeyHandle;
use proofs_test_client::forms::{ArchiveArgs, ArchiveOutput, PutArgs, PutOutput};
use proofs_host::{Build, Vault, done, refused};

/// The build of these tests: the core, the notes pack and the pack that hears it.
pub fn build() -> Build {
    Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()).with_pack(labels::declaration(), labels::body())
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
    let put: PutOutput = vault.done_by(who, proofs_test_client::verbs::PUT, &PutArgs { text: text.to_string() }, home());
    record_key(RecordId(put.note))
}

/// The labels as they are stored, in the order the notes were heard: the key of each one's note, and the label.
/// The vault is closed for the scan and opened again.
pub fn labels_of(vault: &mut Vault) -> Vec<(Vec<u8>, Label)> {
    let mut labels: Vec<(Vec<u8>, Label)> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == KIND_LABEL).map(|(key, row)| (key.key, row.read_in_form::<Label>().expect("a label row reads as its form"))).collect();
    labels.sort_by(|a, b| a.1.cmp(&b.1));
    vault.reopen();
    labels
}

/// The acts of the entry that hears among these receipts. One run of a job leaves three receipts under the job's
/// name: the machine's two, for the try it opened and closed, and the pack's own act, which is the one counted.
pub fn own_acts(receipts: &[Receipt]) -> impl Iterator<Item = &Receipt> {
    receipts.iter().filter(|receipt| receipt.verb == HEARD && receipt.end == ReceiptEnd::Applied && receipt.actor.kind == HolderKind::Pack)
}

/// How many times the entry that hears was applied in these receipts.
pub fn heard_in(receipts: &[Receipt]) -> usize {
    own_acts(receipts).count()
}

fn keys(labels: &[(Vec<u8>, Label)]) -> Vec<Vec<u8>> {
    labels.iter().map(|(key, _)| key.clone()).collect()
}

fn switch(vault: &mut Vault, verb: Name) {
    done(vault.owner_answer(verb.clone(), &labels::PACK, vault_place()), &verb);
}

/// The home machine of two paired machines runs the entry that hears, once; the other machine does not run it.
/// What each machine then holds of the note and its label: the rows whose table is the pack's.
fn two_machines_label(note_reaches_the_second: bool) {
    let mut first = vault();
    let mut second = first.pair_a_second_machine();
    let note = put(&mut first, None, "buy seeds");
    // The second machine is given the note before the first has ticked: it could label it, and must not.
    first.exchange_with(&mut second);
    second.reopen();
    if note_reaches_the_second {
        let held = second.tables_holding(&note.key);
        assert!(held.iter().any(|table| table.starts_with("memory.record")), "the second machine holds the note: {held:?}");
        second.reopen();
    }
    let on_second = heard_in(&second.ticks(8));
    let on_first = heard_in(&first.ticks(8));
    first.exchange_with(&mut second);
    let again = heard_in(&second.ticks(8)) + heard_in(&first.ticks(8));
    assert_eq!((on_first, on_second, again), (1, 0, 0), "the vault's home machine labels, the other does not");
    let home_machine = first.this_machine().id;
    let labels_on = |vault: &mut Vault| -> Vec<_> { vault.stored_rows().into_iter().filter(|(key, _)| key.table == KIND_LABEL).map(|(key, row)| (key.key, row.stamp.machine)).collect() };
    assert_eq!(labels_on(&mut first), vec![(note.key.clone(), home_machine)], "one label, written on the home machine");
    let on_the_second = labels_on(&mut second);
    assert!(on_the_second.iter().all(|label| label == &(note.key.clone(), home_machine)), "the second machine wrote no label of its own: {on_the_second:?}");
    assert_eq!(on_the_second.len(), usize::from(note_reaches_the_second), "and it holds the first machine's label when it holds the note");
}

/// The stronger sentence: both machines HOLD the note, and one labels. In the set-up of this crate a note at a
/// world does not reach the second paired machine (the Gate's own rows about it do), so the second machine never
/// had a note it could have labelled.
#[test]
#[ignore = "a note at a world and its label do not reach the second paired machine of the set-up: line NEED-NOW U-2 for the lead"]
fn on_two_paired_machines_that_both_hold_the_note_one_labels_not_both() {
    two_machines_label(true);
}

/// A pack that hears is told what changes from the moment it is in force: nothing says whether it is also told of
/// the rows that were there before (a tagging pack installed into a vault that already holds records). It is not.
#[test]
#[ignore = "a pack that hears is told nothing of the rows written before it came into force, and a hearing job cannot ask for them: line NEED-NOW U-3 for the lead"]
fn notes_written_before_the_pack_was_installed_are_told_to_it_at_its_first_tick() {
    let mut vault = Vault::open(build());
    vault.install(&proofs_test_client::declaration());
    let notes: Vec<Vec<u8>> = (0..2).map(|n| put(&mut vault, None, &format!("an older note {n}")).key).collect();
    vault.install(&labels::declaration());
    vault.ticks(8);
    assert_eq!(keys(&labels_of(&mut vault)), notes, "the notes that were there before the pack are labelled");
}
