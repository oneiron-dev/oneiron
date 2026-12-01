//! Need G2 on two machines of one vault, walked through the entries: the machine that is the home runs the entry
//! that hears, the other does not, and when the home moves and the first machine is removed the other goes on
//! from what was told. The packs and their bodies are those of `tick::hear_tests`; the two machines are the
//! walk's own bench (a second machine that holds the vault, paired through the Gate's entries).

use super::bench::*;
use super::item_04_machines::bench_b::*;
use crate::core_body::part_a::setting::SlotValue;
use crate::core_body::part_b::machine::MachineArgs;
use crate::open::{Start, StoreAt};
use crate::tick::TickBudget;
use crate::tick::hear_tests::{DeskBody, EarBody, desk, ear, log};
use crate::Gate;
use core_base::register::Name;
use core_grant::Reach;
use core_machine::{MachineId, ResidenceLevel};
use core_secret::Keystore;
use std::sync::Arc;

fn with_ear(a: &mut crate::open::OpenArgs) {
    a.compiled = vec![ear(), desk()];
    a.bodies = vec![Arc::new(EarBody), Arc::new(DeskBody)];
}

fn ticks(gate: &mut Gate, from: u64) {
    for n in 0..3 {
        gate.tick(at(from + n * 10), TickBudget::default());
    }
}

#[test]
fn g2_one_machine_runs_the_entry_and_after_it_is_removed_the_other_goes_on_from_what_was_told() {
    let f = Folders::new();
    let mut a = opened(open_with(&f, Start::OwnersKey, at(1_000), with_ear));
    let folders = Folders::new();
    let ks = Keystore::open(&folders.keys()).expect("the joining machine's keystore");
    let mut join_args = args(StoreAt::Folder(folders.store()), ks, Start::Joining, at(2_900));
    with_ear(&mut join_args);
    let mut b = Joined { gate: opened(Gate::open(join_args)), folders };
    let answer = yours(&a);
    let m = pair_through_the_entries(&mut a, &mut b.gate, answer, Reach::Vault, 3_000);
    done(set_residence(&mut a, m, ResidenceLevel::FullCopy, 3_100));
    let made_the_vault = MachineId(a.machine);
    done(pick_home(&mut a, made_the_vault, 3_150));
    in_step(&mut a, &mut b.gate, 3_200);

    // The Owner installs both packs on A; the tick's own test run brings them into force; B takes it all in.
    let me = owner(&a);
    done(call_raw(&mut a, me, "install desk", "pack.install", desk().encode(), vault_place(), at(3_300)));
    done(call_raw(&mut a, me, "install ear", "pack.install", ear().encode(), vault_place(), at(3_301)));
    ticks(&mut a, 3_400);
    in_step(&mut a, &mut b.gate, 3_500);
    ticks(&mut b.gate, 3_600);

    // The entry is no verb to a machine of the vault either: B's own key signs a call of it on A.
    let machines_key = b.gate.signing_key.expect("B keeps the key it made at the pairing");
    let by_a_machine = call_signed(&mut a, &b.gate.keystore, &machines_key, "by a machine", "ear.heard", &core_pack_api::HeardChanges::default(), home(), at(3_900));
    assert!(matches!(&by_a_machine, crate::CallAnswer::Refused { refusal, .. } if refusal.word == crate::words::NO_SUCH_VERB), "{by_a_machine:?}");

    // A change on A: A, the home, runs the entry. B is handed the row, the line and the told mark, and runs nothing.
    done(call(&mut a, me, "first", "ear.write", &"first".to_string(), home(), at(4_000)));
    ticks(&mut a, 4_100);
    assert_eq!(log(&a), [["Written ear.note first readable".to_string()]], "A, the home, ran the entry");
    in_step(&mut a, &mut b.gate, 4_200);
    ticks(&mut b.gate, 4_300);
    assert_eq!(log(&b.gate), log(&a), "B holds A's line and ran no entry of its own");

    // A second change that A never tells: A does not tick again. The home moves to B and A is removed.
    done(call(&mut a, me, "second", "ear.write", &"second".to_string(), home(), at(5_000)));
    done(pick_home(&mut a, m, 5_100));
    in_step(&mut a, &mut b.gate, 5_200);
    let relaxed = SlotValue { key: core_machine::settings::KEY_REMOVE_LAST_FULL_COPY, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Bool(true) };
    done(call(&mut a, me, "relax", "setting.set", &relaxed, vault_place(), at(5_300)));
    done(call(&mut a, me, "remove a", "machine.remove", &MachineArgs { machine: made_the_vault }, vault_place(), at(5_400)));
    crate::receive::exchange_until_quiet(&mut a, &mut b.gate, at(5_500), 8);
    assert!(!b.gate.folded.machine.is_in(&made_the_vault), "B knows that A is out");
    ticks(&mut b.gate, 5_600);
    ticks(&mut b.gate, 5_700);
    let heard = log(&b.gate);
    assert_eq!(heard[1..], [["Written ear.note second readable".to_string()]], "B went on: the first change is not told again, the second is told once: {heard:?}");
}

/// A machine that first ticks AFTER a change the home never told does not pass that change. A writes "first" and
/// tells it; A writes "second" and does not tick again. Only then is B handed everything and ticks for the first
/// time: its reader starts before the commit that brought the pack to it, the told mark passes "first", and
/// "second" waits. When the home moves to B and A is removed, B tells "second" once.
#[test]
fn g2_a_machine_that_first_ticks_after_an_untold_change_tells_it_when_the_home_moves() {
    let f = Folders::new();
    let mut a = opened(open_with(&f, Start::OwnersKey, at(1_000), with_ear));
    let folders = Folders::new();
    let ks = Keystore::open(&folders.keys()).expect("the joining machine's keystore");
    let mut join_args = args(StoreAt::Folder(folders.store()), ks, Start::Joining, at(2_900));
    with_ear(&mut join_args);
    let mut b = Joined { gate: opened(Gate::open(join_args)), folders };
    let answer = yours(&a);
    let m = pair_through_the_entries(&mut a, &mut b.gate, answer, Reach::Vault, 3_000);
    done(set_residence(&mut a, m, ResidenceLevel::FullCopy, 3_100));
    let made_the_vault = MachineId(a.machine);
    done(pick_home(&mut a, made_the_vault, 3_150));
    in_step(&mut a, &mut b.gate, 3_200);

    let me = owner(&a);
    done(call_raw(&mut a, me, "install desk", "pack.install", desk().encode(), vault_place(), at(3_300)));
    done(call_raw(&mut a, me, "install ear", "pack.install", ear().encode(), vault_place(), at(3_301)));
    ticks(&mut a, 3_400);
    done(call(&mut a, me, "first", "ear.write", &"first".to_string(), home(), at(4_000)));
    ticks(&mut a, 4_100);
    assert_eq!(log(&a), [["Written ear.note first readable".to_string()]], "A, the home, told the first change");
    done(call(&mut a, me, "second", "ear.write", &"second".to_string(), home(), at(5_000)));

    // B is handed the packs, both notes and the one told mark in one step, and only now ticks for the first time.
    in_step(&mut a, &mut b.gate, 5_050);
    ticks(&mut b.gate, 5_060);
    assert_eq!(log(&b.gate), log(&a), "B, not the home, ran no entry");

    done(pick_home(&mut a, m, 5_100));
    in_step(&mut a, &mut b.gate, 5_200);
    let relaxed = SlotValue { key: core_machine::settings::KEY_REMOVE_LAST_FULL_COPY, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Bool(true) };
    done(call(&mut a, me, "relax", "setting.set", &relaxed, vault_place(), at(5_300)));
    done(call(&mut a, me, "remove a", "machine.remove", &MachineArgs { machine: made_the_vault }, vault_place(), at(5_400)));
    crate::receive::exchange_until_quiet(&mut a, &mut b.gate, at(5_500), 8);
    assert!(!b.gate.folded.machine.is_in(&made_the_vault), "B knows that A is out");
    ticks(&mut b.gate, 5_600);
    ticks(&mut b.gate, 5_700);
    let heard = log(&b.gate);
    assert_eq!(heard[1..], [["Written ear.note second readable".to_string()]], "the change that waited untold at B's first tick is told once: {heard:?}");
}

fn memo(origin: &str) -> crate::core_body::part_a::memory::PutRecordInput {
    crate::core_body::part_a::memory::PutRecordInput { kind: Name::new("desk.memo"), text: format!("the memo {origin}"), fields: Default::default(), source: core_rows::memory::Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: origin.as_bytes().to_vec() }
}

fn memo_key(origin: &str) -> core_rows::store::RowKey {
    core_rows::store::RowKey::by_id(core_rows::memory::TABLE_RECORD, core_memory::record_id(&Name::new("desk.memo"), origin.as_bytes()).0)
}

fn told_marks(gate: &Gate) -> usize {
    core_rows::store::View::scan(&gate.store.snapshot(), &crate::kinds::TABLE_HEARD, b"").len()
}

/// The ERASE of a row takes its told marks with it when no stretch will: the pack is told of a memo and is then
/// switched off; the Owner erases the memo. No mark of the erased row is left for the pack that hears nothing.
#[test]
fn g2_the_erase_of_a_row_takes_the_told_mark_of_a_pack_that_is_off() {
    let f = Folders::new();
    let mut a = opened(open_with(&f, Start::OwnersKey, at(1_000), with_ear));
    let me = owner(&a);
    done(call_raw(&mut a, me, "install desk", "pack.install", desk().encode(), vault_place(), at(3_300)));
    done(call_raw(&mut a, me, "install ear", "pack.install", ear().encode(), vault_place(), at(3_301)));
    ticks(&mut a, 3_400);
    done(call(&mut a, me, "a memo", "memory.put_record", &memo("m"), home(), at(3_500)));
    ticks(&mut a, 3_600);
    assert_eq!((log(&a).len(), told_marks(&a)), (1, 1), "the pack was told of the memo");
    done(call(&mut a, me, "off", "pack.switch_off", &Name::new("ear"), vault_place(), at(3_700)));
    tick_quiet(&mut a, 4_050, 8);
    let (held_id, _) = held(call(&mut a, me, "erase", "memory.erase", &memo_key("m"), home(), at(4_100)));
    confirm_own(&mut a, me, "his own confirm", &held_id, at(4_200));
    tick_quiet(&mut a, 4_300, 8);
    assert!(core_rows::store::View::get(&a.store.snapshot(), &memo_key("m")).is_none(), "the memo is erased");
    assert_eq!(told_marks(&a), 0, "the told mark of the erased row outlived the erase");
}

/// The other side of the erase: a pack that is ACTIVE and hears keeps its told mark until its next stretch tells it
/// that the row went, and that stretch's commit takes the mark. After it no told mark is left, and no row of the
/// Gate's marks or of the pack's own tables holds the erased row's key.
#[test]
fn g2_an_active_pack_is_told_of_the_erase_once_and_its_mark_leaves_with_that_stretch() {
    let f = Folders::new();
    let mut a = opened(open_with(&f, Start::OwnersKey, at(1_000), with_ear));
    let me = owner(&a);
    done(call_raw(&mut a, me, "install desk", "pack.install", desk().encode(), vault_place(), at(3_300)));
    done(call_raw(&mut a, me, "install ear", "pack.install", ear().encode(), vault_place(), at(3_301)));
    ticks(&mut a, 3_400);
    done(call(&mut a, me, "a memo", "memory.put_record", &memo("m"), home(), at(3_500)));
    ticks(&mut a, 3_600);
    tick_quiet(&mut a, 4_050, 8);
    let (held_id, _) = held(call(&mut a, me, "erase", "memory.erase", &memo_key("m"), home(), at(4_100)));
    confirm_own(&mut a, me, "his own confirm", &held_id, at(4_200));
    tick_quiet(&mut a, 4_300, 8);
    ticks(&mut a, 4_400);
    let heard: Vec<String> = log(&a).into_iter().flatten().collect();
    assert_eq!(heard, ["Written desk.memo a record readable", "Erased desk.memo a record gone"], "told of the erase once");
    assert_eq!(told_marks(&a), 0, "the mark left with the stretch that told the erase");
    let key = memo_key("m").key;
    let snapshot = a.store.snapshot();
    let holding: Vec<Name> = core_rows::store::WholeView::raw_rows(&snapshot)
        .filter(|(at, row)| (at.table == crate::kinds::TABLE_HEARD || at.table.is_under(&Name::new("ear"))) && (at.key.windows(key.len()).any(|part| part == key) || row.body.windows(key.len()).any(|part| part == key)))
        .map(|(at, _)| at.table.clone())
        .collect();
    assert!(holding.is_empty(), "a row of the told marks or of the pack holds the erased row's key: {holding:?}");
}

/// An archive is told once in the vault: A, the home, tells the pack that a memo was archived. The home moves to B
/// and A is removed. B's feed holds the same archive mark; the told mark says it was told, and B tells nothing again.
#[test]
fn g2_an_archive_the_home_told_is_not_told_again_when_the_home_moves() {
    let f = Folders::new();
    let mut a = opened(open_with(&f, Start::OwnersKey, at(1_000), with_ear));
    let folders = Folders::new();
    let ks = Keystore::open(&folders.keys()).expect("the joining machine's keystore");
    let mut join_args = args(StoreAt::Folder(folders.store()), ks, Start::Joining, at(2_900));
    with_ear(&mut join_args);
    let mut b = Joined { gate: opened(Gate::open(join_args)), folders };
    let answer = yours(&a);
    let m = pair_through_the_entries(&mut a, &mut b.gate, answer, Reach::Vault, 3_000);
    done(set_residence(&mut a, m, ResidenceLevel::FullCopy, 3_100));
    let made_the_vault = MachineId(a.machine);
    done(pick_home(&mut a, made_the_vault, 3_150));
    in_step(&mut a, &mut b.gate, 3_200);
    let me = owner(&a);
    done(call_raw(&mut a, me, "install desk", "pack.install", desk().encode(), vault_place(), at(3_300)));
    done(call_raw(&mut a, me, "install ear", "pack.install", ear().encode(), vault_place(), at(3_301)));
    ticks(&mut a, 3_400);
    in_step(&mut a, &mut b.gate, 3_500);
    ticks(&mut b.gate, 3_600);

    done(call(&mut a, me, "a memo", "memory.put_record", &memo("m"), home(), at(4_000)));
    ticks(&mut a, 4_100);
    done(call(&mut a, me, "archive the memo", "memory.archive", &memo_key("m"), home(), at(4_200)));
    ticks(&mut a, 4_300);
    let told_on_a = log(&a);
    assert_eq!(told_on_a.len(), 2, "A told the memo and its archive: {told_on_a:?}");

    done(pick_home(&mut a, m, 5_100));
    in_step(&mut a, &mut b.gate, 5_200);
    let relaxed = SlotValue { key: core_machine::settings::KEY_REMOVE_LAST_FULL_COPY, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Bool(true) };
    done(call(&mut a, me, "relax", "setting.set", &relaxed, vault_place(), at(5_300)));
    done(call(&mut a, me, "remove a", "machine.remove", &MachineArgs { machine: made_the_vault }, vault_place(), at(5_400)));
    crate::receive::exchange_until_quiet(&mut a, &mut b.gate, at(5_500), 8);
    ticks(&mut b.gate, 5_600);
    ticks(&mut b.gate, 5_700);
    assert_eq!(log(&b.gate), told_on_a, "B, now the home, told the archive a second time");
}
