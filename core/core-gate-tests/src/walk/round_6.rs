//! Round 6 of the Gate, walked through the entries. Card T13, one answer to "is this the home":
//! before any pick the machine that made the vault is the home in force for `machine.read` and
//! for a line's issuer; with no home in force nobody is the home, and the tick's report says so
//! with a word. And the old-fix property GA26 (what receipts and kept answers hold after an erase).

use super::bench::*;
use super::item_05_memory::put;
use crate::laboratory::stated_record as record;
use crate::core_body::part_a::memory::EraseReport;
use crate::kinds::{TABLE_CALL, TABLE_RECEIPT, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, TABLE_RECEIPT_OF_ARRIVAL};
use core_rows::store::View;
use crate::tick::TickBudget;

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
