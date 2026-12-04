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

#[test]
fn a_note_written_through_the_notes_packs_verb_is_heard_at_the_next_tick_and_labelled_once() {
    assert_eq!(labels::HEARD_KIND, proofs_test_client::kinds::NOTE, "the kind is spelt as the notes pack publishes it");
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
    let _: ArchiveOutput = vault.done_by(Some(ben.key), proofs_test_client::verbs::ARCHIVE, &ArchiveArgs { note }, home());
    assert_eq!(heard_in(&vault.ticks(8)), 1, "the archive is told, once");
    assert_eq!(keys(&labels_of(&mut vault)), vec![kept.key], "the archived note's label is gone, the other stays");
}

/// The sentence as the lead ruled it for a pack's builder: an erase leaves no CONTENT anywhere and no row and no
/// mark of the PACK'S (its label, the mark of what it was told). The core's own rows about acts (receipt lines,
/// kept calls, measurements) and the erase's own mark and carry keep the erased row's id: an id is a fingerprint
/// of where a thing came from, never of its content, and the erase names what it erased on every machine.
#[test]
fn a_note_the_owner_erased_is_told_to_labels_and_leaves_no_content_and_no_row_or_mark_of_the_packs() {
    const WORDS: &[u8] = b"sunflower seeds for the south wall";
    let mut vault = vault();
    let (kept, erased) = (put(&mut vault, None, "keep this one"), put(&mut vault, None, std::str::from_utf8(WORDS).expect("plain words")));
    vault.ticks(8);
    // The scan sees what it looks for before the erase: the words in the record, the id in the pack's row. The mark
    // of what the pack was told holds a fingerprint of the note's table and key, never the key itself.
    let (words_before, id_before) = (vault.tables_holding(WORDS), vault.tables_holding(&erased.key));
    assert!(words_before.iter().any(|table| table.starts_with("memory.record")), "the words sit in the note's record: {words_before:?}");
    let of_the_pack = |tables: &[String]| -> Vec<String> { tables.iter().filter(|table| table.starts_with("labels.") || table.starts_with("gate.heard")).cloned().collect() };
    let of_the_pack_before = of_the_pack(&id_before);
    assert!(of_the_pack_before.len() == 1 && of_the_pack_before[0].starts_with("labels."), "the note's id sits in the pack's label row and in no mark: {id_before:?}");
    vault.reopen();
    vault.erase(&erased, home());
    vault.ticks(8);
    assert_eq!(keys(&labels_of(&mut vault)), vec![kept.key], "the erased note's label is gone, the other stays");
    let (words_after, id_after) = (vault.tables_holding(WORDS), vault.tables_holding(&erased.key));
    assert!(words_after.is_empty(), "no stored row holds the note's words: {words_after:?}");
    assert!(of_the_pack(&id_after).is_empty(), "no row of the pack and no mark of what it was told holds the note's id: {id_after:?}");
    // What still holds the id is the core's own: rows about acts, the erase's mark and carry, and Replica's mark of
    // the delete of the pack's label row (the pack keyed that row by the note's id; the mark makes the delete travel
    // and keeps a late copy of the label from coming back on another machine).
    // The vault's activity log keeps the erase's entry with the erased row's key, never its words (ruling ERASE-WAIT).
    let core_tables = ["checkin.activity", "gate.call", "gate.measurement", "gate.receipt_line", "gate.receipt_line_here", "memory.mark", "replica.delete_mark", "replica.erase_carry", "replica.erase_confirmation"];
    assert!(id_after.iter().all(|table| core_tables.iter().any(|core| table.starts_with(&format!("{core} ")))), "{id_after:?}");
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
    let out_of_reach: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: "elsewhere".to_string() }, elsewhere);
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

#[test]
fn seventy_notes_are_more_than_one_stretch_and_every_one_is_labelled_in_order() {
    let mut vault = vault();
    let notes: Vec<Vec<u8>> = (0..70).map(|n| put(&mut vault, None, &format!("note {n}")).key).collect();
    assert!(heard_in(&vault.ticks(8)) > 1, "seventy notes do not fit one stretch");
    assert_eq!(keys(&labels_of(&mut vault)), notes, "every note is labelled once, in order, across the stretches");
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

#[test]
fn a_members_note_is_heard_and_labelled() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let note = put(&mut vault, Some(ben.key), "ben's note");
    vault.ticks(8);
    assert_eq!(keys(&labels_of(&mut vault)), vec![note.key]);
}

/// The door of the entry that hears: only the core makes its input. A person, the Owner too, who calls it by its
/// name with a stretch of his own making ("this note was erased") is refused, and the label stays.
#[test]
fn the_entry_that_hears_is_no_verb_a_person_can_call_with_a_stretch_of_his_own_making() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let note = put(&mut vault, None, "buy seeds");
    vault.ticks(8);
    let forged = HeardChanges { changes: vec![HeardChange { key: note.clone(), kind: labels::HEARD_KIND, how: HeardHow::Erased }], more: false };
    for who in [Some(ben.key), None] {
        let refusal = refused(vault.call(who, HEARD, ActInput { args: postcard::to_allocvec(&forged).expect("plain data"), ..ActInput::default() }, home()));
        assert_eq!(refusal.word.as_str(), "gate.no_such_verb", "{refusal}");
    }
    vault.ticks(8);
    assert_eq!(keys(&labels_of(&mut vault)), vec![note.key], "the label was not dropped on a caller's word");
}
