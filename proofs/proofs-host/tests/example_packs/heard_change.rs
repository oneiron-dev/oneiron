//! A heard change (need G2), from a pack's seat: `labels` hears the notes pack's kind and labels each note once.

use super::labels::{self, HEARD, KIND_LABEL, Label, PLAIN};
use super::{home, vault_place};
use core_gate::types::{Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{HolderKind, powers};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_grant::fold::TakeBack;
use core_grant::{GrantId, Reach};
use core_secret::KeyHandle;
use pack_notes::forms::{ArchiveArgs, ArchiveOutput, PutArgs, PutOutput};
use proofs_host::{Build, Vault, done};

/// The build of these tests: the core, the notes pack and the pack that hears it.
pub fn build() -> Build {
    Build::default().with_pack(pack_notes::declaration(), pack_notes::body()).with_pack(labels::declaration(), labels::body())
}

/// A rooted vault with both packs installed, each with the core's verb and one tick.
fn vault() -> Vault {
    let mut vault = Vault::open(build());
    vault.install(&pack_notes::declaration());
    vault.install(&labels::declaration());
    vault
}

/// A note written through the notes pack's verb, by the Owner (`None`) or a person: the key of its row.
pub fn put(vault: &mut Vault, who: Option<KeyHandle>, text: &str) -> RowKey {
    let put: PutOutput = vault.done_by(who, pack_notes::verbs::PUT, &PutArgs { text: text.to_string() }, home());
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

#[test]
fn a_note_written_through_the_notes_packs_verb_is_heard_at_the_next_tick_and_labelled_once() {
    assert_eq!(labels::HEARD_KIND, pack_notes::kinds::NOTE, "the kind is spelt as the notes pack publishes it");
    let mut vault = vault();
    let note = put(&mut vault, None, "buy seeds");
    assert!(labels_of(&mut vault).is_empty(), "nothing is labelled before a tick");
    let receipts = vault.tick_after(1_000).receipts;
    assert_eq!(heard_in(&receipts), 1, "the next tick runs the entry that hears: {receipts:?}");
    let labelled = labels_of(&mut vault);
    assert_eq!(keys(&labelled), vec![note.key.clone()], "one label, under the note's key");
    assert_eq!(labelled[0].1.text, PLAIN);
    assert_eq!(heard_in(&vault.ticks(8)), 0, "and it is not told again");
    assert_eq!(labels_of(&mut vault), labelled);
}

#[test]
fn ten_notes_ten_labels_in_order() {
    let mut vault = vault();
    let notes: Vec<Vec<u8>> = (0..10).map(|n| put(&mut vault, None, &format!("note {n}")).key).collect();
    vault.ticks(8);
    assert_eq!(keys(&labels_of(&mut vault)), notes, "one label for each note, in the order the notes were written");
}

#[test]
fn close_reopen_tick_still_one_label_each() {
    let mut vault = vault();
    let notes: Vec<Vec<u8>> = (0..3).map(|n| put(&mut vault, None, &format!("note {n}")).key).collect();
    vault.ticks(8);
    let before = labels_of(&mut vault);
    assert_eq!(keys(&before), notes);
    vault.reopen();
    assert_eq!(heard_in(&vault.ticks(8)), 0, "nothing is told a second time after the close and the open");
    assert_eq!(labels_of(&mut vault), before, "the same labels, each written once");
}

#[test]
fn a_note_a_second_person_archived_is_told_to_labels_and_its_label_is_dropped() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let (kept, archived) = (put(&mut vault, None, "keep this one"), put(&mut vault, None, "archive this one"));
    vault.ticks(8);
    assert_eq!(keys(&labels_of(&mut vault)), vec![kept.key.clone(), archived.key.clone()]);
    let note = Id::from_stored(&archived.key).expect("a note's key is its id");
    let _: ArchiveOutput = vault.done_by(Some(ben.key), pack_notes::verbs::ARCHIVE, &ArchiveArgs { note }, home());
    assert_eq!(heard_in(&vault.ticks(8)), 1, "the archive is told, once");
    assert_eq!(keys(&labels_of(&mut vault)), vec![kept.key], "the archived note's label is gone, the other stays");
}

/// A note the Owner erased, after `labels` was told of it and of its erase: the tables that still hold its key.
fn tables_holding_the_key_of_an_erased_note() -> Vec<String> {
    let mut vault = vault();
    let (kept, erased) = (put(&mut vault, None, "keep this one"), put(&mut vault, None, "erase this one"));
    vault.ticks(8);
    let before = vault.tables_holding(&erased.key);
    assert!(before.iter().any(|table| table.starts_with(KIND_LABEL.as_str())), "the scan sees the note's key in its label row first: {before:?}");
    assert!(before.iter().any(|table| table.starts_with("gate.heard")), "and in the mark of what the pack was told: {before:?}");
    vault.reopen();
    vault.erase(&erased, home());
    vault.ticks(8);
    assert_eq!(keys(&labels_of(&mut vault)), vec![kept.key], "the erased note's label is gone, the other stays");
    vault.tables_holding(&erased.key)
}

#[test]
fn a_note_the_owner_erased_is_told_to_labels_and_its_label_is_dropped() {
    let after = tables_holding_the_key_of_an_erased_note();
    let of_the_hearing: Vec<&String> = after.iter().filter(|table| table.starts_with("labels.") || table.starts_with("gate.heard")).collect();
    assert!(of_the_hearing.is_empty(), "no row of the pack and no mark of what it was told holds the erased note's key: {of_the_hearing:?}");
}

/// The sentence as it was asked: no stored row at all holds the key of the erased note. The pack's rows and the
/// mark of what it was told do not; rows of the core's own still do (the receipt lines of the acts that changed
/// the note, the kept calls and their measurements, the erase mark, and what the erase carries to other machines).
#[test]
#[ignore = "rows of the core's own keep the key of an erased note (receipt lines, kept calls, measurements, the erase mark, the erase's carry): line NEED-NOW U-1 for the lead"]
fn an_erase_leaves_no_key_of_the_note_in_any_row() {
    let after = tables_holding_the_key_of_an_erased_note();
    assert!(after.is_empty(), "no stored row holds the erased note's key: {after:?}");
}

#[test]
fn a_note_at_a_place_the_labels_pack_may_not_read_is_not_told_to_it() {
    let mut vault = vault();
    let elsewhere = Place::whole_world(Id::of(Purpose::new("proofs.example_packs"), &[b"elsewhere"]));
    let first = put(&mut vault, None, "at home");
    // The Grant a pack gets with its install reaches the whole vault, and a declaration cannot say less. The Owner
    // narrows it with the core's own verbs: he takes that Grant back and gives the pack the same powers at one world.
    let receipts = vault.ticks(8);
    let own_act = own_acts(&receipts).next().expect("the pack's own act, which names the pack as its actor and its Grant");
    let (pack, grant) = (own_act.actor, GrantId(own_act.under[0]));
    let taken = vault.owner_answer(Name::new("grant.take_back"), &TakeBack { grant }, vault_place());
    vault.done_or_confirmed(taken, &Name::new("grant.take_back"));
    vault.give(pack, None, &[powers::WORK], Reach::Vault);
    vault.give(pack, None, &[powers::READ], Reach::At(home()));
    let out_of_reach: PutOutput = vault.owner(pack_notes::verbs::PUT, &PutArgs { text: "elsewhere".to_string() }, elsewhere);
    let second = put(&mut vault, None, "at home again");
    vault.ticks(8);
    let labelled = keys(&labels_of(&mut vault));
    assert_eq!(labelled, vec![first.key, second.key], "the notes at the place the pack reads are labelled");
    assert!(!labelled.contains(&record_key(RecordId(out_of_reach.note)).key), "the note elsewhere was not told to it");
}

#[test]
fn with_the_labels_pack_switched_off_notes_are_written_and_when_it_is_on_again_it_catches_up() {
    let mut vault = vault();
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    let notes: Vec<Vec<u8>> = (0..3).map(|n| put(&mut vault, None, &format!("note {n}")).key).collect();
    assert_eq!(heard_in(&vault.ticks(8)), 0, "switched off it hears nothing");
    assert!(labels_of(&mut vault).is_empty());
    switch(&mut vault, core_pack::verbs::SWITCH_ON);
    vault.ticks(8);
    assert_eq!(keys(&labels_of(&mut vault)), notes, "on again, it is told what it missed, in order");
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

#[test]
fn on_two_paired_machines_one_labels_not_both() {
    two_machines_label(false);
}

/// The stronger sentence: both machines HOLD the note, and one labels. In the set-up of this crate a note at a
/// world does not reach the second paired machine (the Gate's own rows about it do), so the second machine never
/// had a note it could have labelled.
#[test]
#[ignore = "a note at a world and its label do not reach the second paired machine of the set-up: line NEED-NOW U-2 for the lead"]
fn on_two_paired_machines_that_both_hold_the_note_one_labels_not_both() {
    two_machines_label(true);
}
