use crate::declaration;
use crate::verbs;

/// The pack asks for itself no power that selects: an adoption is always an act the Gate judged for its caller.
#[test]
fn the_pack_asks_for_itself_no_power_that_selects() {
    let asked = declaration().grant_asked.powers;
    assert!(!asked.contains(&verbs::SELECT) && !asked.contains(&verbs::REGEN_AND_ADOPT), "no entry of the pack selects: {asked:?}");
}

use crate::compare::{compare, decide};
use crate::forms::{ActionDecl, AtomCount, Checked, Comparison, ReadDecl, ReadRole, RegenPhase};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use proptest::prelude::*;

fn read(handle: u8, filter: u8) -> ReadDecl {
    ReadDecl { handle: format!("h{handle}"), role: ReadRole::EntitySet, verb: Name::new("notes.note.find"), args: vec![filter], place_in_frame: false }
}

fn action(command: u8, verb: &'static str) -> ActionDecl {
    ActionDecl { command: format!("c{command}"), verb: Name::new(verb), input: Vec::new() }
}

fn checked(layout: u8, reads: &[ReadDecl], kit: u16) -> Checked {
    acting(layout, reads, &[], kit)
}

/// A checked version as lens' names define it: the fingerprint over the reads and the actions, each sorted, the
/// structure over the layout.
fn acting(layout: u8, reads: &[ReadDecl], actions: &[ActionDecl], kit: u16) -> Checked {
    let (mut reads, mut actions) = (reads.to_vec(), actions.to_vec());
    reads.sort();
    reads.dedup();
    actions.sort();
    let bytes = postcard::to_allocvec(&reads).expect("plain data");
    let fingerprint = Id::of(Purpose::new("lensadopt.test"), &[&bytes, &postcard::to_allocvec(&actions).expect("plain data")]);
    let structure = Id::of(Purpose::new("lensadopt.test"), &[&[layout], &bytes]);
    let referenced = reads.iter().map(|r| r.handle.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    let atoms = vec![AtomCount { primitive: "list".into(), count: 1 }];
    Checked { fingerprint, structure, reads, referenced, atoms, kit_version: kit, apps_contract_version: 1, current_kit_version: CURRENT.0, current_apps_contract_version: CURRENT.1 }
}

/// The pair of the installed lens in these tests: `lens.check` answers it beside each file's own pair.
const CURRENT: (u16, u16) = (3, 1);

fn reads() -> impl Strategy<Value = Vec<ReadDecl>> {
    prop::collection::vec((0u8..4, 0u8..3).prop_map(|(h, f)| read(h, f)), 0..5)
}

proptest! {
    /// The same reads and another layout: layout only; the same layout too: the same.
    #[test]
    fn the_same_reads_are_layout_only_or_the_same(r in reads(), a in 0u8..3, b in 0u8..3) {
        let expected = if a == b { Comparison::Same } else { Comparison::LayoutOnly };
        prop_assert_eq!(compare((&[], &checked(a, &r, 3)), (&[], &checked(b, &r, 3))), Ok(expected));
    }

    /// The same reads behind another action: an outcome of its own that names the actions added and taken away,
    /// whatever the layout; never layout only, never a changed read, never a roll back.
    #[test]
    fn the_same_reads_and_other_actions_are_never_layout_only_and_never_a_changed_read(r in reads(), a in 0u8..3, b in 0u8..3, verb in 0usize..2) {
        let (old, new) = ([action(1, "notes.note.archive")], [action(1, ["notes.note.erase", "notes.note.pin"][verb]), action(2, "notes.note.archive")]);
        let compared = compare((&old, &acting(a, &r, &old, 3)), (&new, &acting(b, &r, &new, 3)));
        prop_assert_eq!(compared, Ok(Comparison::ActionsChanged { added: new.to_vec(), removed: old.to_vec() }));
    }

    /// Other reads: the added and the removed are the two set differences, and adopting them gives the new set.
    #[test]
    fn other_reads_name_exactly_what_was_added_and_removed(r1 in reads(), r2 in reads(), a in 0u8..3, b in 0u8..3) {
        let (from, to) = (checked(a, &r1, 3), checked(b, &r2, 3));
        match compare((&[], &from), (&[], &to)) {
            Ok(Comparison::ReadsChanged { added, removed }) => {
                prop_assert!(from.reads != to.reads);
                let mut after: Vec<ReadDecl> = from.reads.iter().filter(|r| !removed.contains(r)).cloned().chain(added.clone()).collect();
                after.sort();
                prop_assert_eq!(after, to.reads.clone());
                prop_assert!(added.iter().all(|r| !from.reads.contains(r)) && removed.iter().all(|r| !to.reads.contains(r)));
            }
            Ok(_) => prop_assert_eq!(&from.reads, &to.reads),
            Err(phase) => prop_assert!(false, "comparable versions refused at {:?}", phase),
        }
    }

    /// TURNED ROUND in the third mend run (it asserted that two pairs are never compared): a last good version of an
    /// OLDER kit or apps contract is compared with a candidate of the installed pair by its reads and its actions.
    /// The same reads and actions are layout only (or the same), other reads a changed read: the pair alone is no
    /// roll back, so after an upgrade a regeneration moves the slot to the new pair.
    #[test]
    fn a_last_good_version_of_an_older_pair_is_compared_by_its_reads_and_actions(r1 in reads(), r2 in reads(), a in 0u8..3, b in 0u8..3, older in 0u16..3, contract in 0u16..2) {
        let last_good = Checked { apps_contract_version: contract, ..checked(a, &r1, older) };
        let same = decide(Some((&[], &last_good)), (&[], &checked(b, &r1, CURRENT.0)));
        prop_assert_eq!(same, Ok(if a == b { Comparison::Same } else { Comparison::LayoutOnly }));
        let other = decide(Some((&[], &last_good)), (&[], &checked(b, &r2, CURRENT.0)));
        prop_assert!(matches!(other, Ok(Comparison::ReadsChanged { .. })) == (last_good.reads != checked(b, &r2, CURRENT.0).reads), "{:?}", other);
    }

    /// A candidate of another kit OR another apps contract than the INSTALLED lens's is rolled back at `Validate`,
    /// before any comparison, whatever the last good version's pair (the old "regenerated lens version does not
    /// match requested target"; the old target is `LensVersionStamp::current()`). TURNED ROUND: it held the
    /// candidate to the last good version's pair.
    #[test]
    fn a_candidate_of_another_kit_or_contract_than_the_installed_lens_rolls_back_at_validate(r in reads(), kit in 4u16..9, contract in 2u16..9, older in 0u16..4) {
        prop_assert_eq!(decide(Some((&[], &checked(0, &r, older))), (&[], &checked(1, &r, kit))), Err(RegenPhase::Validate));
        let other_contract = Checked { apps_contract_version: contract, ..checked(1, &r, CURRENT.0) };
        prop_assert_eq!(decide(Some((&[], &checked(0, &r, older))), (&[], &other_contract)), Err(RegenPhase::Validate));
        prop_assert_eq!(decide(None, (&[], &other_contract)), Err(RegenPhase::Validate));
    }
}

#[test]
fn one_fingerprint_over_two_sets_of_reads_is_no_comparison() {
    let (from, mut to) = (checked(0, &[read(1, 1)], 3), checked(0, &[read(2, 1)], 3));
    to.fingerprint = from.fingerprint;
    assert_eq!(compare((&[], &from), (&[], &to)), Err(RegenPhase::BehaviorDiff));
}

/// The fingerprint holds the actions: one fingerprint over the same reads and two other sets of actions is no
/// comparison (a `lens` that fingerprints otherwise than this pack reads its names).
#[test]
fn one_fingerprint_over_two_sets_of_actions_is_no_comparison() {
    let same = checked(0, &[read(1, 1)], 3);
    assert_eq!(compare((&[], &same), (&[action(1, "notes.note.archive")], &same)), Err(RegenPhase::BehaviorDiff));
}

#[test]
fn a_first_version_reads_all_it_reads_as_added() {
    let to = checked(0, &[read(1, 1), read(2, 2)], 3);
    assert_eq!(decide(None, (&[], &to)), Ok(Comparison::ReadsChanged { added: to.reads.clone(), removed: Vec::new() }));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 bb7f6fd79ab3fbaf0cbaa44c4bb62b4a589209917d67b81e5719868c2da60488");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
