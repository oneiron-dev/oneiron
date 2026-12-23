//! The record of the compare (card T26, RP-11) against what each machine gives a row when it lands
//! it: two copies that hold the same travelling rows compare alike whatever their stamps are.

use super::tests::land;
use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_machine::{MachineClass, MachineId, MachinePart, MachineRecord, MachineStanding, Residence};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, Stamp};
use core_secret::{KeyHandle, Keystore};
use core_store::{Store, WriteHandle};
use core_vault::{ActBody, SignedAct, VaultId};

const P: Purpose = Purpose::new("test.replica_compare");
const NOTE: Name = Name::new("test.note");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn place() -> Place {
    Place::whole_world(id("world"))
}
/// The stamp a machine gives what it lands: its own commit, its own clock.
fn stamp_of(machine: &str, when: u64) -> Stamp {
    Stamp { who: id("owner"), when: Moment(when), basis: id(&format!("commit {when} on {machine}")), machine: id(machine) }
}
/// The Gate's two kinds of receipt as card T21 has them: the receipt of an act travels, the receipt
/// of an arrival stays on its machine. The compare reads that from the declarations handed in.
const RECEIPT: Name = Name::new("gate.receipt");
const RECEIPT_OF_ARRIVAL: Name = Name::new("gate.receipt_of_arrival");
fn kinds() -> Vec<KindDecl> {
    let mut k = core_rows::store::kinds();
    k.extend(core_vault::kinds());
    k.push(KindDecl::new(RECEIPT, RECEIPT, Shape::Table));
    k.push(KindDecl::new(RECEIPT_OF_ARRIVAL, RECEIPT_OF_ARRIVAL, Shape::Table).stays_on_one_machine("what arrived here is this machine's own record"));
    k
}

struct Copy {
    store: Store,
    wh: WriteHandle,
    machine: MachineId,
    key: KeyHandle,
}

/// One signed act, one note, and (on `with_receipt`) a receipt of an arrival, each landed under a
/// stamp of this machine's own.
fn copy(name: &str, ks: &mut Keystore, act: &SignedAct, with_receipt: bool) -> Copy {
    let (store, mut wh) = Store::open_in_memory();
    let first = Batch::new().put(core_rows::store::storage_id_draft(id(name), place()));
    land(&mut wh, first, &stamp_of(name, 1));
    let act_row = Draft {
        key: RowKey::by_id(core_vault::log::TABLE_ACT, act.id().0),
        kind: core_vault::log::KIND_SIGNED_ACT,
        place: place(),
        body: core_vault::log::act_row_body(act),
        readers: None,
    };
    land(&mut wh, Batch::new().put(act_row), &stamp_of(name, 2));
    let note = Draft::of(RowKey::new(NOTE, b"n".to_vec()), NOTE, place(), &"the same words".to_string());
    land(&mut wh, Batch::new().put(note), &stamp_of(name, 3));
    if with_receipt {
        let receipt = Draft::of(RowKey::new(RECEIPT_OF_ARRIVAL, b"arrival".to_vec()), RECEIPT_OF_ARRIVAL, place(), &1u8);
        land(&mut wh, Batch::new().put(receipt), &stamp_of(name, 4));
    }
    let key = ks.generate();
    Copy { store, wh, machine: MachineId::of(&[name.as_bytes()]), key }
}

fn signed_act(ks: &mut Keystore) -> SignedAct {
    let key = ks.generate();
    let body = ActBody { vault: Some(VaultId(id("vault"))), kind: Name::new("test.act"), payload: vec![1], signer: ks.public(&key).expect("held"), seq: 1, parents: vec![], at: Moment(5), actor: None };
    SignedAct::sign(body, ks, &key).expect("signed")
}

/// A roster is made on each machine from Scope's counted acts and the receive never takes one as a
/// row, so the point, the compare and the hand-over leave rosters out with no list handed in,
/// though Scope declares their kinds to travel: a copy is full without the home's roster rows.
#[test]
fn the_compare_leaves_out_the_rosters_each_machine_makes_from_counted_acts() {
    let mut ks = Keystore::in_memory();
    let (mut a, b, _) = two_in_step(&mut ks);
    let mut k = kinds();
    let rosters: Vec<_> = core_scope::kinds().into_iter().filter(|d| d.table == core_scope::TABLE_ROOM || d.table == core_scope::TABLE_THREAD).collect();
    assert_eq!(rosters.len(), 2);
    for (when, d) in rosters.into_iter().enumerate() {
        assert!(d.stays_on_one_machine.is_none(), "Scope declares its roster kinds to travel");
        k.push(KindDecl::new(d.kind.clone(), d.table.clone(), Shape::Table));
        let roster = Draft::of(RowKey::new(d.table, b"roster".to_vec()), d.kind, place(), &1u8);
        land(&mut a.wh, Batch::new().put(roster), &stamp_of("a", 4 + when as u64));
    }
    let point = point_at_home(&a.store.snapshot(), &k, a.machine, Moment(9));
    assert!(point.rows.keys().all(|key| !crate::receive::roster_made_here(&key.table)), "no roster row is in the home's point");
    compare_with_home(&b.store.snapshot(), &k, &point, b.machine, &ks, &b.key).expect("a copy is full without the home's rosters");
}

/// Two machines in step, both in the vault, `a` the home.
fn two_in_step(ks: &mut Keystore) -> (Copy, Copy, MachinePart) {
    let act = signed_act(ks);
    let (a, b) = (copy("a", ks, &act, false), copy("b", ks, &act, false));
    let mut machines = MachinePart::default();
    for c in [&a, &b] {
        machines.admit(MachineRecord { id: c.machine, key: ks.public(&c.key).expect("held"), class: MachineClass::Yours, residence: Residence(6), standing: MachineStanding::In });
    }
    machines.set_home(a.machine);
    (a, b, machines)
}

/// The second reader on card T26: the home signs only a record of its own point, its time
/// included, so an export's "full as of" names a time the home confirmed; and a pick while the home
/// is away stands only on the last compare the picked copy keeps, not on an older one still signed.
#[test]
fn the_home_signs_only_its_own_point_and_a_pick_stands_only_on_the_last_compare() {
    let mut ks = Keystore::in_memory();
    let (a, mut b, machines) = two_in_step(&mut ks);
    let k = kinds();
    let point = point_at_home(&a.store.snapshot(), &k, a.machine, Moment(9));
    let later = HomePoint { at: Moment(10), ..point.clone() };
    let other_time = compare_with_home(&b.store.snapshot(), &k, &later, b.machine, &ks, &b.key).expect("signed by b");
    assert_eq!(countersign_compare(&point, &other_time, &machines, &ks, &a.key).unwrap_err().word, words::COMPARE_NOT_SIGNED);
    let signed_at = |at: u64| {
        let p = point_at_home(&a.store.snapshot(), &k, a.machine, Moment(at));
        let s = compare_with_home(&b.store.snapshot(), &k, &p, b.machine, &ks, &b.key).expect("b holds it");
        countersign_compare(&p, &s, &machines, &ks, &a.key).expect("both sign")
    };
    let (older, last) = (signed_at(9), signed_at(11));
    for r in [&older, &last] {
        land(&mut b.wh, keep_compare(r), &stamp_of("b", 20));
    }
    let pick = |r: &CompareRecord| {
        let facts = HandOverOnCompare { kinds: &k, local: &[], machines: &machines, me: b.machine, to: b.machine, compare: r };
        pick_another(&b.store.snapshot(), &facts, a.machine, Moment(30), &ks, &b.key).map(|(record, _)| record)
    };
    assert_eq!(pick(&older).unwrap_err().word, words::COMPARE_NOT_SIGNED, "an older record, though both signed it");
    assert_eq!(pick(&last).expect("the last compare").compare, last.id());
}

/// The old mark path, kept while the Gate's present `hand_over_step` calls it (under the mark join-t26-gate;
/// the second reader on the baselines rp_8 and rp_9, whose condition moved to the compare): a mark
/// signed by another machine's key is refused, a copy that lacks a row the home holds is refused,
/// only the home hands over, and the home freezes once and refuses a second hand-over.
#[test]
fn the_old_mark_path_still_refuses_a_forged_mark_a_lacking_copy_and_a_second_hand_over() {
    let mut ks = Keystore::in_memory();
    let (mut a, mut b, machines) = two_in_step(&mut ks);
    let k = kinds();
    let mark = |b: &Copy, key: &KeyHandle| mark_full_copy(&b.store.snapshot(), &k, b.machine, &ks, key, Moment(9)).expect("marked");
    judge_full_copy(&a.store.snapshot(), &k, &machines, &mark(&b, &b.key)).expect("b holds what a holds");
    assert_eq!(judge_full_copy(&a.store.snapshot(), &k, &machines, &mark(&b, &a.key)).unwrap_err().word, words::MARK_NOT_SIGNED);
    let more = Draft::of(RowKey::new(NOTE, b"more".to_vec()), NOTE, place(), &"only on a".to_string());
    land(&mut a.wh, Batch::new().put(more.clone()), &stamp_of("a", 5));
    assert_eq!(judge_full_copy(&a.store.snapshot(), &k, &machines, &mark(&b, &b.key)).unwrap_err().word, words::NOT_A_FULL_COPY);
    land(&mut b.wh, Batch::new().put(more), &stamp_of("b", 5));
    let b_mark = mark(&b, &b.key);
    let file_key = core_secret::FileKey::generate();
    let from_b = HandOverFacts { kinds: &k, machines: &machines, me: b.machine, to: a.machine, mark: &b_mark };
    assert_eq!(hand_over(&b.store.snapshot(), &from_b, &file_key, &ks, &b.key, Moment(10)).unwrap_err().word, words::NOT_THE_HOME);
    let facts = HandOverFacts { kinds: &k, machines: &machines, me: a.machine, to: b.machine, mark: &b_mark };
    let handed = hand_over(&a.store.snapshot(), &facts, &file_key, &ks, &a.key, Moment(10)).expect("a hands over");
    land(&mut a.wh, handed.batch, &stamp_of("a", 10));
    assert!(!home_work_allowed(&a.store.snapshot(), &machines, a.machine), "frozen");
    assert_eq!(hand_over(&a.store.snapshot(), &facts, &file_key, &ks, &a.key, Moment(11)).unwrap_err().word, words::HANDOVER_STATE);
}

/// Card T26, "What full is": the level in force and the Grant's reach are read as they stand now,
/// handed in by the Gate. A record both signed while the copy's Grant reached the whole vault no
/// longer makes it full once the Grant is narrowed or the level capped.
#[test]
fn a_compare_signed_before_the_grant_narrowed_no_longer_makes_its_copy_full() {
    let mut ks = Keystore::in_memory();
    let (a, b, machines) = two_in_step(&mut ks);
    let k = kinds();
    let point = point_at_home(&a.store.snapshot(), &k, a.machine, Moment(9));
    let signed = compare_with_home(&b.store.snapshot(), &k, &point, b.machine, &ks, &b.key).expect("b holds it");
    let both = countersign_compare(&point, &signed, &machines, &ks, &a.key).expect("both sign");
    let (whole, narrowed) = (crate::Carriage::whole_vault(), crate::Carriage::at(&[place()]));
    let everything = crate::RESIDENCE_LEVELS.iter().find(|r| r.may_become_home).expect("a level keeps everything").level;
    let less = crate::RESIDENCE_LEVELS.iter().find(|r| !r.may_become_home).expect("a level keeps less").level;
    let judge = |level, carries: &crate::Carriage| judge_compare_as_held_now(&a.store.snapshot(), &machines, &both, level, carries).map_err(|r| r.word);
    assert_eq!(judge(everything, &whole), Ok(()));
    assert_eq!(judge(everything, &narrowed), Err(words::NOT_A_FULL_COPY), "the Grant was narrowed since");
    assert_eq!(judge(less, &whole), Err(words::NOT_A_FULL_COPY), "the level in force is capped now");
}

// Guards: a lesser copy taking the home role while the old home retires lacking its rows.
#[test]
fn only_a_full_copy_may_become_the_home_machine() {
    let mut ks = Keystore::in_memory();
    let (a, b, mut machines) = two_in_step(&mut ks);
    let k = kinds();
    let point = point_at_home(&a.store.snapshot(), &k, a.machine, Moment(9));
    let signed = compare_with_home(&b.store.snapshot(), &k, &point, b.machine, &ks, &b.key).expect("b holds it");
    let both = countersign_compare(&point, &signed, &machines, &ks, &a.key).expect("both sign");
    judge_compare(&a.store.snapshot(), &machines, &both).expect("a full copy is judged full");
    let thin = MachineRecord { residence: Residence(1), ..*machines.record(&b.machine).expect("b is in") };
    machines.admit(thin);
    assert_eq!(judge_compare(&a.store.snapshot(), &machines, &both).unwrap_err().word, words::NOT_A_FULL_COPY, "a level that may not become home is not a full copy");
}
