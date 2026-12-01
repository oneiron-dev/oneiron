//! Round 6 of the Gate, walked through the entries. Card T13, one answer to "is this the home":
//! before any pick the machine that made the vault is the home in force for `machine.read` and
//! for a line's issuer; with no home in force nobody is the home, and the tick's report says so
//! with a word. And the old-fix property GA26 (what receipts and kept answers hold after an erase).

use super::bench::*;
use super::item_04_machines::bench_b::*;
use super::item_05_memory::{put, record};
use crate::core_body::part_a::memory::EraseReport;
use crate::kinds::{TABLE_CALL, TABLE_RECEIPT, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, TABLE_RECEIPT_OF_ARRIVAL};
use core_rows::store::View;
use crate::tick::TickBudget;
use crate::core_body::part_a::setting::SlotValue;
use crate::core_body::part_b::line::LineSeen;
use crate::core_body::part_b::machine::MachineArgs;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;

/// Before any `machine.pick_home` the machine that made the vault is the home in force:
/// `machine.read` shows it, and `line.open` with no issuer named takes it as the issuer (step 3,
/// 1.11: "the home unless the owner names another machine") instead of refusing `line.no_issuer`.
#[test]
fn t13_before_any_pick_a_line_opens_with_the_machine_that_made_the_vault_as_its_issuer() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    let here = MachineId(gate.machine);
    assert_eq!(gate.folded.machine.home(), None, "no pick was made");
    let seen = machines_seen(&mut gate, 1_100);
    assert!(seen.iter().any(|s| s.machine == here && s.home), "machine.read shows the home in force: {seen:?}");
    let unit = Unit::new(UnitClass::Credit, core_base::register::Name::new("test.credit"));
    let spec = LineSpec { payer: first_person(&gate).0, unit, place: home(), issuer: None };
    let line: LineId = done_as(call(&mut gate, me, "line", "line.open", &spec, vault_place(), at(1_200)));
    let read: LineSeen = done_as(call(&mut gate, me, "read line", "line.read", &line, vault_place(), at(1_210)));
    assert_eq!(read.line.issuer, here, "the machine that made the vault is the line's issuer");
}

/// With no home in force (the pick names a machine that is out, and the machine that made the
/// vault is out) NOBODY is the home until a pick names one: the job wanted once in the vault
/// fires on no machine, and each tick's report says so with `gate.no_home_in_force`.
#[test]
fn t13_with_no_home_in_force_no_machine_fires_a_job_wanted_once_and_the_tick_says_so() {
    let f = Folders::new();
    let (mut a, mut b, _m) = two_machines_with_walkdue(&f);
    install_walkdue(&mut a, 3_500);
    in_step(&mut a, &mut b.gate, 3_600);
    let first = a.tick(at(1_000_000_000), TickBudget::default());
    assert_eq!(fired(&first, &walkdue::ROUND), 1, "on A, the home");
    in_step(&mut a, &mut b.gate, 1_000_000_010);
    // The Owner removes A, the machine that made the vault and the pick. No compare has proved B
    // a full copy here, so the Owner relaxes Machine's risky Setting first.
    let me = owner(&a);
    let made_the_vault = MachineId(a.machine);
    let relaxed = SlotValue {
        key: core_machine::settings::KEY_REMOVE_LAST_FULL_COPY,
        place: core_setting::SettingPlace::Vault,
        value: core_decls::setting::Value::Bool(true),
    };
    done(call(&mut a, me, "relax", "setting.set", &relaxed, vault_place(), at(1_000_000_050)));
    done(call(&mut a, me, "remove a", "machine.remove", &MachineArgs { machine: made_the_vault }, vault_place(), at(1_000_000_100)));
    // The removal travels; the rows a removed machine still offers are refused, which is not this test's matter.
    crate::receive::exchange_until_quiet(&mut a, &mut b.gate, at(1_000_000_200), 8);
    assert!(!b.gate.folded.machine.is_in(&made_the_vault), "B knows that A is out");
    assert_eq!(b.gate.folded.machine.effective_home(), None, "no home is in force");
    assert!(machines_seen(&mut a, 1_000_000_300).iter().all(|s| !s.home), "machine.read shows no home");
    let mut said = 0;
    for n in 1..3u64 {
        let t = 1_000_000_000 + n * walkdue::PERIOD_MS;
        let rb = b.gate.tick(at(t), TickBudget::default());
        assert_eq!(fired(&rb, &walkdue::ROUND), 0, "B is not the home: nobody is");
        said += rb.refused.iter().filter(|r| r.word == crate::tick::words::NO_HOME_IN_FORCE).count();
    }
    assert_eq!(said, 2, "each tick's report says that the job waits for a pick of the home");
}

/// Old-fix property GA26, as the new core holds it: after an erase that is complete in the vault,
/// no receipt (head or line, of this machine or of an arrival) and no kept answer of a call (the
/// replay record) holds the erased words, while every receipt made before the erase is still
/// there with its verb, its actor and its moment, and the receipt of the write still names the
/// row it changed (the unrelated audit facts).
///
/// The control, before the erase: the scan finds the words in the record's own table (so it would
/// find them in a row of the Gate's), the answer of a read of the record holds them, and the Gate's
/// tables hold none although the calls of the write and of the read are done. That is how the new
/// core holds GA26: a read keeps no answer, and a writing verb of the core answers a key.
// TRIAL[gate-g7-ga26-kept-answer]: no step of an erase scrubs `gate.call`; GA26 rests on what the verbs answer (a read keeps no answer, a writing verb of the core answers a key). A pack's writing verb that answered with a record's words would keep them after the erase, and no verb in the tree does so, so the control cannot put the words into a kept answer.
#[test]
fn ga26_after_an_erase_no_receipt_and_no_kept_answer_holds_the_erased_words_and_the_receipts_stay() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let words = "the heron nests by the marsh";
    let holds = |bytes: &[u8]| bytes.windows(words.len()).any(|w| w == words.as_bytes());
    let rows_holding = |gate: &crate::Gate, table: &core_base::register::Name| gate.store.snapshot().scan(table, b"").iter().filter(|(_, row)| holds(&row.body)).count();
    let gates_tables = [TABLE_RECEIPT, TABLE_RECEIPT_OF_ARRIVAL, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, TABLE_CALL];
    let rec = put(&mut gate, "record", &record(words, "heron"), home(), at(4_000));
    let me = owner(&gate);
    let (read_answer, _) = done(call(&mut gate, me, "read before the erase", "memory.read_row", &rec, home(), at(4_500)));
    assert!(holds(&read_answer), "the control: the answer of a read of the record holds the words");
    assert_eq!(rows_holding(&gate, &core_rows::memory::TABLE_RECORD), 1, "the control: the scan finds the words in the row that holds them");
    assert!(!gate.store.snapshot().scan(&TABLE_CALL, b"").is_empty(), "the control: the key of the write's call is kept");
    for table in &gates_tables {
        assert_eq!(rows_holding(&gate, table), 0, "before the erase no row of {table} holds the words: the read's answer is not kept, the write's is a key");
    }
    let before = receipts(&gate);
    let wrote = before.iter().find(|r| r.changed.contains(&rec)).expect("the receipt of the write").id;
    gate.tick(at(5_050), TickBudget::default());
    let (held_id, _) = held(call(&mut gate, me, "erase", "memory.erase", &rec, home(), at(5_100)));
    confirm_own(&mut gate, me, "his own confirm", &held_id, at(5_200));
    tick_quiet(&mut gate, 6_000, 8);
    let report: Option<EraseReport> = done_as(call(&mut gate, me, "report", "memory.read_erase", &rec, home(), at(7_000)));
    assert!(report.expect("a case").complete_in_vault);
    assert_eq!(rows_holding(&gate, &core_rows::memory::TABLE_RECORD), 0, "the same scan finds the words no longer where it found them: the erase took them");
    for table in &gates_tables {
        assert_eq!(rows_holding(&gate, table), 0, "no row of {table} holds the erased words");
    }
    let after = receipts(&gate);
    for b in &before {
        assert!(after.iter().any(|a| a.id == b.id && a.verb == b.verb && a.actor == b.actor && a.at == b.at), "the receipt of {} is still there", b.verb);
    }
    assert!(after.iter().any(|a| a.id == wrote && a.changed.contains(&rec)), "and the receipt of the write still names the row it changed");
}
