//! Item 8 of "What a bare node can do": "Read, list and change every Setting. Keep what is due,
//! fire it once on one machine."

use super::bench::*;
use crate::Gate;
use crate::core_body::part_a::schedule::DueShown;
use crate::core_body::part_a::setting::{Nothing, SlotValue, ValueInForce};
use crate::tick::TickBudget;
use core_decls::setting::PlaceKind;
use core_setting::SettingPlace;

fn list(gate: &mut Gate, name: &str) -> Vec<ValueInForce> {
    let me = owner(gate);
    done_as(call(gate, me, name, "setting.list", &Nothing, vault_place(), at(6_000)))
}

/// The slot of a key for the Owner of a vault of start A: the first place kind the key allows.
fn slot_for(gate: &Gate, kinds: &[PlaceKind]) -> (SettingPlace, core_rows::scope::Place) {
    match kinds.first() {
        Some(PlaceKind::Machine) => (SettingPlace::Machine(gate.machine), vault_place()),
        Some(PlaceKind::Person) => (SettingPlace::Person(first_person(gate).0), vault_place()),
        Some(PlaceKind::Project) => {
            let root = core_project::read::root_project(&gate.store.snapshot()).expect("the root project");
            let place = core_project::read::read_in_force(&gate.store.snapshot(), root).expect("in force").place;
            (SettingPlace::Project(root.0), place)
        }
        _ => (SettingPlace::Vault, vault_place()),
    }
}

/// 8.1 Read and 8.2 list every Setting: the list names every key of the tables, each with its
/// value in force; a read of one key gives the same value.
#[test]
fn item_8_every_setting_is_read_and_listed() {
    let mut gate = start_a(&Folders::new());
    let me = owner(&gate);
    let all = list(&mut gate, "list");
    let mut names: Vec<String> = all.iter().map(|v| v.key.as_str().to_string()).collect();
    names.sort();
    let mut want: Vec<String> = gate.tables.keys.iter().map(|k| k.name.as_str().to_string()).collect();
    want.sort();
    assert_eq!(names, want, "every key of the tables");
    for v in &all {
        let one: ValueInForce = done_as(call(&mut gate, me, &format!("read {}", v.key), "setting.read", &v.key, vault_place(), at(6_100)));
        assert_eq!(one.value, v.value, "{}", v.key);
    }
}

/// 8.3 Change every Setting: each key is set at a slot it allows to a value it accepts (its
/// strictest, or its default when that is in force already), and is read back changed.
#[test]
fn item_8_every_setting_is_changed() {
    let mut gate = start_a(&Folders::new());
    let me = owner(&gate);
    let all = list(&mut gate, "list");
    let mut refused_keys = Vec::new();
    for (n, v) in all.iter().enumerate() {
        let decl = gate.tables.keys.get(&v.key).expect("a declared key").clone();
        // The encryption policy has no value "set to the strictest": an act states the whole policy at the next
        // revision, and Secret's supplied check refuses every other (the encryption switch's join line C1).
        let value = if v.key == core_secret::policy::KEY_CRYPTO_POLICY {
            super::crypto_policy::next_revision(&core_secret::policy::Policy::default_of_the_build()).to_value()
        } else if v.key == core_machine::KEY_RESIDENCE {
            // The home keeps everything (RP-8): the slot is A's, the machine that made the vault and the home with no
            // pick, so the level it accepts is a full copy; a lower one is refused below.
            core_machine::ResidenceLevel::FullCopy.value()
        } else if decl.strictest != v.value {
            decl.strictest.clone()
        } else {
            decl.default.clone()
        };
        let (slot, place) = slot_for(&gate, &decl.places);
        let set = SlotValue { key: v.key.clone(), place: slot, value: value.clone() };
        match call(&mut gate, me, &format!("set {}", v.key), "setting.set", &set, place, at(6_200 + n as u64)) {
            crate::CallAnswer::Done { .. } => {
                let now: ValueInForce = done_as(call(&mut gate, me, &format!("read {} again", v.key), "setting.read", &v.key, place, at(6_300 + n as u64)));
                assert_eq!(now.value, value, "{} reads as set", v.key);
            }
            other => refused_keys.push((v.key.clone(), refused(other).0.word)),
        }
    }
    assert!(refused_keys.is_empty(), "every key changes: {refused_keys:?}");
    // The initial home is the home: with no pick, a lower level at A's slot is refused as at a picked home.
    let lower = SlotValue { key: core_machine::KEY_RESIDENCE, place: SettingPlace::Machine(gate.machine), value: core_machine::ResidenceLevel::Thin.value() };
    let word = refused(call(&mut gate, me, "lower the home", "setting.set", &lower, vault_place(), at(7_000))).0.word;
    assert_eq!(word, core_machine::words::HOME_KEEPS_EVERYTHING);
}

/// 8.4 Keep what is due, 8.5 fire it once: an ask (a machine's write held, as in item 6) arms the
/// wait of its first rung; `schedule.read_due` shows it once due; one `tick` fires it, and the
/// next `tick` does not fire it again.
#[test]
fn item_8_what_is_due_is_kept_and_fired_once() {
    let (mut gate, _b, _j) = super::item_06_judgement::a_with_a_held_write_of_b();
    let me = owner(&gate);
    let later = at(1_000_000_000);
    let due: Vec<DueShown> = done_as(call(&mut gate, me, "due", "schedule.read_due", &Nothing, vault_place(), later));
    assert!(!due.is_empty(), "the ask's wait is due");
    let first = gate.tick(later, TickBudget::default());
    assert!(first.refused.is_empty(), "{:?}", first.refused);
    // One firing is several commits (claim, start, the move, end, the answer to the Schedule).
    assert!(first.receipts.iter().any(|r| r.verb.as_str() == "checkin.rung_wait"), "the tick fired what was due");
    let again: Vec<DueShown> = done_as(call(&mut gate, me, "due again", "schedule.read_due", &Nothing, vault_place(), at(1_000_000_001)));
    assert!(again.iter().all(|d| !due.iter().any(|x| x.job == d.job && x.subject == d.subject)), "the same row is not due again: {again:?}");
    let second = gate.tick(at(1_000_000_002), TickBudget::default());
    assert!(second.receipts.iter().all(|r| r.verb.as_str() != "checkin.rung_wait"), "fired once: {:?}", second.receipts);
}

/// 8.6 "fire it once on one machine", with two machines that both hold the vault (`bench_b`):
///
/// - a job that may run anywhere: an ask's rung wait, armed on the machine whose Gate opened the
///   ask (A; Check-in's jobs run on every machine that arms them, and a due row "never leaves the
///   install that runs the job", step 3, 1.12): A and B both tick past it, with an exchange
///   between; exactly one of the two claims it, once;
/// - a job wanted once in the vault (`walkdue.round`, `on_the_home_machine`, C12): installed on A,
///   the home, its catalogue row in step on B; both tick at each occurrence, with an exchange
///   between: it fires on A once per occurrence and never on B.
#[test]
fn item_8_a_due_row_fires_once_on_one_machine_of_two() {
    use super::item_04_machines::bench_b::*;
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_with_walkdue(&f);
    // The ask: B, a machine, writes at the home world under a Grant of work; a machine has no
    // role, so its write waits for the Owner's answer on A.
    let me = owner(&a);
    let work = core_grant::fold::Give {
        holder: core_decls::grant::Holder::machine(m.0),
        role: None,
        powers: [core_decls::grant::powers::WORK].into_iter().collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(&mut a, me, "give B work", "grant.give", &work, vault_place(), at(3_300)));
    let key = b.gate.signing_key.expect("B's own key, made when it answered the pairing");
    let input = crate::core_body::part_a::memory::PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: "seen by the machine".into(),
        fields: Default::default(),
        source: core_rows::memory::Source::ToolOutput,
        level: core_rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: b"b writes for item 8".to_vec(),
    };
    held(call_signed(&mut a, &b.gate.keystore, &key, "b writes", "memory.put_record", &input, home(), at(3_400)));
    install_walkdue(&mut a, 3_500);
    in_step(&mut a, &mut b.gate, 3_600);
    assert!(core_pack::read_catalogue(&b.gate.store.snapshot()).0.iter().any(|r| r.choice.pin.name == walkdue::PACK), "B holds the pack's catalogue row");

    let rung = core_base::register::Name::new("checkin.rung_wait");
    let (mut rungs, mut rounds_a, mut rounds_b) = (0, 0, 0);
    for n in 0..3u64 {
        let t = 1_000_000_000 + n * walkdue::PERIOD_MS;
        let ra = a.tick(at(t), TickBudget::default());
        in_step(&mut a, &mut b.gate, t + 10);
        let rb = b.gate.tick(at(t + 20), TickBudget::default());
        in_step(&mut a, &mut b.gate, t + 30);
        assert!(ra.refused.is_empty() && rb.refused.is_empty(), "{:?} {:?}", ra.refused, rb.refused);
        rungs += usize::from(ra.receipts.iter().any(|r| r.verb == rung)) + usize::from(rb.receipts.iter().any(|r| r.verb == rung));
        assert!(!rb.receipts.iter().any(|r| r.verb == rung), "the rung's wait is A's row: B never claims it");
        rounds_a += fired(&ra, &walkdue::ROUND);
        rounds_b += fired(&rb, &walkdue::ROUND);
    }
    assert_eq!(rungs, 1, "the ask's wait fired once, on one machine");
    assert_eq!((rounds_a, rounds_b), (3, 0), "the job wanted once in the vault fired once per occurrence, on the home only");
}

/// 8.6, the job wanted once in the vault after the home machine changes: the Owner picks B as the
/// home after A fired the job; at the next occurrences it fires on B, once each, and not on A.
///
/// WHAT HAPPENS: since join B the arriving pick arms the job on B (`receive` -> `open::arm_jobs_here`,
/// TRIAL[gate-jb-7]: before, it fired on no machine until B was opened again), and A's claim is
/// refused (`run.home_machine_only`). B's first firing runs its act, and its last commit, the
/// answer to the Schedule, is refused `gate.stale` "the row `gate.receipt` is no longer as
/// expected": the due row stays started and the job never fires on B again. A receipt's id is
/// made of its call, its end and THIS machine's commit number (`commit/receipt.rs` `receipt_id`),
/// a core commit's call of its verb, its subject and the commit number (`tick.rs` `land`; the
/// answer's subject is the due row's key, which every machine shares), and receipts travel
/// (`kinds.rs`: `gate.receipt` is a kind that travels): A's receipt of its own answer to the same
/// due row, at the same commit number, arrived on B first. The test after this one, where A never
/// fired, runs on B at every occurrence.
/// WHERE: `commit/receipt.rs` `receipt_id` (no machine in it) x `tick.rs` `land` (no machine in
/// a core commit's call) x `kinds.rs` (receipts travel).
/// WHOSE: JOIN of the commit door (G5), `tick` and the lead's kinds: TRIAL[gate-jb-8].
#[test]
fn item_8_a_job_wanted_once_follows_the_home_machine() {
    use super::item_04_machines::bench_b::*;
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_with_walkdue(&f);
    install_walkdue(&mut a, 3_500);
    in_step(&mut a, &mut b.gate, 3_600);
    let first = a.tick(at(1_000_000_000), TickBudget::default());
    assert_eq!(fired(&first, &walkdue::ROUND), 1, "on A, the home");
    done(pick_home(&mut a, m, 1_000_000_100));
    in_step(&mut a, &mut b.gate, 1_000_000_200);
    let (mut on_a, mut on_b) = (0, 0);
    for n in 1..3u64 {
        let t = 1_000_000_000 + n * walkdue::PERIOD_MS;
        on_a += fired(&a.tick(at(t), TickBudget::default()), &walkdue::ROUND);
        in_step(&mut a, &mut b.gate, t + 10);
        let rb = b.gate.tick(at(t + 20), TickBudget::default());
        assert!(rb.refused.is_empty(), "{:?}", rb.refused);
        on_b += fired(&rb, &walkdue::ROUND);
        in_step(&mut a, &mut b.gate, t + 30);
    }
    assert_eq!((on_a, on_b), (0, 2), "on B, the new home, once per occurrence");
}

/// The arming mended in join B (TRIAL[gate-jb-7]): the Owner picks B as the home before the job
/// wanted once in the vault ever fired; the pick arrives on B through `receive`, which arms the job
/// there, and it fires on B at each occurrence and never on A.
#[test]
fn a_job_wanted_once_is_armed_on_the_machine_an_arriving_pick_makes_the_home() {
    use super::item_04_machines::bench_b::*;
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_with_walkdue(&f);
    install_walkdue(&mut a, 3_500);
    in_step(&mut a, &mut b.gate, 3_600);
    done(pick_home(&mut a, m, 3_700));
    in_step(&mut a, &mut b.gate, 3_800);
    let (mut on_a, mut on_b) = (0, 0);
    for n in 1..4u64 {
        let t = 1_000_000_000 + n * walkdue::PERIOD_MS;
        on_a += fired(&a.tick(at(t), TickBudget::default()), &walkdue::ROUND);
        in_step(&mut a, &mut b.gate, t + 10);
        let rb = b.gate.tick(at(t + 20), TickBudget::default());
        assert!(rb.refused.is_empty(), "{:?}", rb.refused);
        on_b += fired(&rb, &walkdue::ROUND);
        in_step(&mut a, &mut b.gate, t + 30);
    }
    assert_eq!((on_a, on_b), (0, 3), "on B, the home, once per occurrence");
}
