//! The hold of code until its own tests pass, as the Owner's Setting (PK-2, PK-3), and CF-13 at install: one name and
//! version stand for one hash.
use super::{BodyHere, Here, PackState, Verdict, WORK_REBUILD_VERB_TABLE, WORK_TEST_RUN, accept_upgrade_given, carry_give, here, install, install_given, lift_hold, read_row, record_verdict, upgrade};
use crate::declaration::{Declaration, Version};
use crate::tests::{apply, installer, mail, notes, place, refused_with, store_with_core};
use crate::{declaration_part, setting_keys, words};
use core_base::register::Name;
use core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS;
use core_decls::setting::{CompareRule, SetBy, Value};
use core_rows::store::{Batch, Want};

fn owed(batch: &Batch) -> Vec<Name> {
    batch.wants.iter().filter_map(|w| match w { Want::Owe { work, .. } => Some(work.clone()), _ => None }).collect()
}

/// The hold is ONE Setting of Pack's, the Owner's (risky), off by default, and an unreadable value reads on.
#[test]
fn the_hold_of_code_is_one_risky_setting_off_by_default_in_packs_part_of_the_core() {
    let keys = setting_keys();
    assert_eq!(keys.len(), 1);
    let key = &keys[0];
    assert_eq!((&key.name, &key.default, &key.strictest), (&HOLD_CODE_UNTIL_ITS_TESTS_PASS, &Value::Bool(false), &Value::Bool(true)));
    assert_eq!((key.rule, key.set_by), (CompareRule::TrueIsStricter, SetBy::Risky));
    assert!(declaration_part().keys.contains(key), "the core's own declaration declares it, through Pack's part");
}

/// The hold off: code comes into force at once, its test run is still owed, and the table of verbs is built again.
#[test]
fn with_the_hold_off_code_lands_active_at_once_and_its_test_run_is_still_owed() {
    let (store, _w) = store_with_core();
    let m = mail(Version::new(1, 0, 0));
    let (row, batch) = install_given(&store.snapshot(), &m, false, place()).expect("installs");
    assert_eq!(row.state, PackState::Active, "code runs at once");
    assert_eq!(owed(&batch), vec![WORK_REBUILD_VERB_TABLE, WORK_TEST_RUN]);
    assert_eq!(here(&row, &[BodyHere { name: m.name.clone(), version: m.version, hash: m.content_hash() }]), Here::Active);
}

/// The hold on: today's rule, code waits as a candidate for its test (PK-2); `install` is the move with the hold on.
#[test]
fn with_the_hold_on_code_lands_as_a_candidate_and_install_is_the_move_with_the_hold_on() {
    let (store, _w) = store_with_core();
    let m = mail(Version::new(1, 0, 0));
    let held = install_given(&store.snapshot(), &m, true, place()).expect("installs");
    assert_eq!(held.0.state, PackState::Candidate);
    assert_eq!(install(&store.snapshot(), &m, place()).expect("installs"), held);
}

/// The design's line: an install or a pack with no code never waits for a test, whatever the hold says.
#[test]
fn a_pack_with_no_code_never_waits_for_a_test_whether_the_hold_is_on_or_off() {
    let (store, _w) = store_with_core();
    for hold in [true, false] {
        let (row, batch) = install_given(&store.snapshot(), &notes(), hold, place()).expect("installs");
        assert_eq!(row.state, PackState::Active);
        assert!(!owed(&batch).contains(&WORK_TEST_RUN), "no test run is owed for a pack with no code");
    }
}

/// The verdict of the test run on code already in force is recorded and read as on a candidate (PK-2); a failed one
/// switches nothing off, and the pack keeps what its install gave it. A verdict on another hash is refused.
#[test]
fn a_verdict_on_code_in_force_is_recorded_and_a_failed_one_switches_nothing_off() {
    let (store, mut w) = store_with_core();
    let m = mail(Version::new(1, 0, 0));
    let (_, batch) = install_given(&store.snapshot(), &m, false, place()).unwrap();
    apply(&mut w, carry_give(batch, &m, installer(), true));
    let other = Verdict { hash: notes().content_hash(), passed: false };
    refused_with(record_verdict(&store.snapshot(), &m.name, other, place()), words::VERDICT_FOR_OTHER_HASH);
    let failed = Verdict { hash: m.content_hash(), passed: false };
    let batch = record_verdict(&store.snapshot(), &m.name, failed, place()).expect("the verdict is recorded");
    assert!(!owed(&batch).contains(&WORK_REBUILD_VERB_TABLE), "nothing in force changes");
    apply(&mut w, batch);
    let (_, row) = read_row(&store.snapshot(), &m.name).unwrap().unwrap();
    assert_eq!((row.state, row.verdict), (PackState::Active, Some(failed)));
    assert!(row.gives.contains_key(&m.content_hash()), "the give its install carried stays");
    let passed = Verdict { passed: true, ..failed };
    apply(&mut w, record_verdict(&store.snapshot(), &m.name, passed, place()).unwrap());
    assert_eq!(read_row(&store.snapshot(), &m.name).unwrap().unwrap().1.verdict, Some(passed));
}

/// With an upgrade waiting beside it, the verdict of the hash IN FORCE is recorded on the row (the test run owed since
/// the install with the hold off), and the upgrade's own verdict stays unjudged.
#[test]
fn the_verdict_of_code_in_force_is_recorded_while_an_upgrade_waits() {
    let (store, mut w) = store_with_core();
    let m1 = mail(Version::new(1, 0, 0));
    apply(&mut w, install_given(&store.snapshot(), &m1, false, place()).unwrap().1);
    apply(&mut w, upgrade(&store.snapshot(), &mail(Version::new(1, 1, 0)), place()).unwrap().1);
    let passed = Verdict { hash: m1.content_hash(), passed: true };
    apply(&mut w, record_verdict(&store.snapshot(), &m1.name, passed, place()).expect("the verdict of the code in force is recorded"));
    let row = read_row(&store.snapshot(), &m1.name).unwrap().unwrap().1;
    assert_eq!((row.state, row.verdict, row.upgrade.and_then(|u| u.verdict)), (PackState::Active, Some(passed), None));
}

/// `pack.lift_hold` on a pack nothing holds writes nothing and is not refused; a pack not installed is still refused.
#[test]
fn lifting_the_hold_of_a_pack_nothing_holds_writes_nothing() {
    let (store, mut w) = store_with_core();
    apply(&mut w, install_given(&store.snapshot(), &notes(), false, place()).unwrap().1);
    apply(&mut w, install_given(&store.snapshot(), &mail(Version::new(1, 0, 0)), false, place()).unwrap().1);
    for pack in [notes().name, Name::new("mail")] {
        assert_eq!(lift_hold(&store.snapshot(), &pack, place()).expect("not refused"), Batch::new(), "{pack}");
    }
    refused_with(lift_hold(&store.snapshot(), &Name::new("absent"), place()), words::NOT_INSTALLED);
}

/// A removed pack is not installed: `pack.lift_hold` on it is refused as on a pack never installed.
#[test]
fn lifting_the_hold_of_a_removed_pack_is_refused_as_not_installed() {
    let (store, mut w) = store_with_core();
    apply(&mut w, install_given(&store.snapshot(), &notes(), false, place()).unwrap().1);
    apply(&mut w, super::remove(&store.snapshot(), &notes().name, place()).unwrap());
    refused_with(lift_hold(&store.snapshot(), &notes().name, place()), words::NOT_INSTALLED);
}

/// CF-13: one name and version stand for one hash in a vault. Another hash under an installed or a removed pack's
/// name and version is refused; another version goes by `pack.upgrade`, as before; the same hash is a replay.
#[test]
fn cf_13_a_second_install_of_the_same_name_and_version_with_another_hash_is_refused() {
    let (store, mut w) = store_with_core();
    let first = mail(Version::new(1, 0, 0));
    apply(&mut w, install_given(&store.snapshot(), &first, false, place()).unwrap().1);
    let mut changed: Declaration = first.clone();
    changed.words.receipt_words.push(Name::new("mail.changed"));
    let refused = refused_with(install_given(&store.snapshot(), &changed, false, place()), words::ALREADY_INSTALLED);
    assert!(refused.why.contains("installs under a new version"), "{}", refused.why);
    let newer = mail(Version::new(1, 1, 0));
    let refused = refused_with(install_given(&store.snapshot(), &newer, false, place()), words::ALREADY_INSTALLED);
    assert!(refused.why.contains("pack.upgrade"), "{}", refused.why);
    assert!(upgrade(&store.snapshot(), &newer, place()).is_ok(), "the upgrade goes as before");
    assert_eq!(install_given(&store.snapshot(), &first, false, place()).unwrap().1, Batch::new(), "a replay writes nothing");

    // Removed, the pack's name and version still stand for its hash; the same hash comes back.
    let notes_v1 = notes();
    apply(&mut w, install_given(&store.snapshot(), &notes_v1, false, place()).unwrap().1);
    apply(&mut w, super::remove(&store.snapshot(), &notes_v1.name, place()).unwrap());
    let mut other = notes_v1.clone();
    other.words.receipt_words.push(Name::new("notes.changed"));
    refused_with(install_given(&store.snapshot(), &other, false, place()), words::ALREADY_INSTALLED);
    assert_eq!(install_given(&store.snapshot(), &notes_v1, false, place()).unwrap().0.state, PackState::Active);
}

/// CF-13 through two removals: the check reads every hash the name and version ever stood for in the row (the pins it
/// saw, the upgrade beside it, the declarations it holds), not the pin alone. 1.0.0 A, removed, 1.0.1 C, removed: 1.0.0
/// B is refused, and A comes back.
#[test]
fn cf_13_a_name_and_version_keep_their_hash_through_two_removals() {
    let (store, mut w) = store_with_core();
    let a = mail(Version::new(1, 0, 0));
    let c = mail(Version::new(1, 0, 1));
    for d in [&a, &c] {
        apply(&mut w, install_given(&store.snapshot(), d, false, place()).unwrap().1);
        apply(&mut w, super::remove(&store.snapshot(), &d.name, place()).unwrap());
    }
    let mut b = a.clone();
    b.words.receipt_words.push(Name::new("mail.changed"));
    refused_with(install_given(&store.snapshot(), &b, false, place()), words::ALREADY_INSTALLED);
    assert_eq!(install_given(&store.snapshot(), &a, false, place()).unwrap().0.state, PackState::Active, "the same hash comes back");
}

/// An upgrade that brings code follows the same Setting: with the hold off it needs no verdict to be accepted; with
/// it on it waits beside the pin for a passing one, as before (PK-2, PK-6).
#[test]
fn an_upgrade_that_brings_code_needs_a_passing_verdict_only_with_the_hold_on() {
    let (store, mut w) = store_with_core();
    let m1 = mail(Version::new(1, 0, 0));
    apply(&mut w, install_given(&store.snapshot(), &m1, false, place()).unwrap().1);
    let m2 = mail(Version::new(1, 1, 0));
    let (wider, batch) = upgrade(&store.snapshot(), &m2, place()).unwrap();
    assert!(wider.is_empty());
    assert_eq!(owed(&batch), vec![WORK_TEST_RUN], "its test run is owed either way");
    apply(&mut w, batch);
    refused_with(accept_upgrade_given(&store.snapshot(), &m1.name, false, true, place()), words::UPGRADE_WAITS);
    apply(&mut w, accept_upgrade_given(&store.snapshot(), &m1.name, false, false, place()).expect("accepted with the hold off"));
    assert_eq!(read_row(&store.snapshot(), &m1.name).unwrap().unwrap().1.pin_in_force(), Some(m2.pin()));
}
