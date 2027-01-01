//! Older vaults keep a record and a receipt line for each owner read.
//! Compaction must wait until the last page of both tables is clean.

use crate::laboratory::*;
use core_gate::commit::ReceiptLine;
use core_gate::kinds::{TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE};
use core_gate::open::vault_place;
use core_rows::memory::{OwnerAccess, OwnerAct, TABLE_OWNER_ACCESS};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Row, RowKey};
use std::collections::BTreeMap;

const PAGE: usize = 4_096;
const RECORDS: usize = 5_000;

fn is_left_over(key: &RowKey, row: &Row) -> bool {
    let line = [TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE].contains(&key.table);
    key.table == TABLE_OWNER_ACCESS
        || line && row.read::<ReceiptLine>().unwrap().key.table == TABLE_OWNER_ACCESS
}

fn obsolete(lab: &Lab) -> usize {
    lab.rows()
        .raw_rows()
        .filter(|(key, row)| is_left_over(key, row))
        .count()
}

fn retained(lab: &Lab) -> BTreeMap<RowKey, Row> {
    lab.rows()
        .raw_rows()
        .filter(|(key, row)| !is_left_over(key, row))
        .collect()
}

fn lived_in() -> Lab {
    let mut lab = Lab::rooted();
    lab.tick_ok();
    for day in 0..5 {
        let mut batch = Batch::new();
        for n in 0..RECORDS / 5 {
            let read = OwnerAccess {
                row: RowKey::by_id(core_rows::memory::TABLE_ENTITY, id(&format!("row {n}"))),
                act: OwnerAct::Read,
                at: Moment(lab.clock),
                call: id(&format!("read {day}")),
            };
            batch = batch.and(core_memory::owner_access_step(&read, vault_place()));
        }
        lab.plant(batch);
    }
    lab
}

#[test]
fn fifty_thousand_records_and_their_lines_leave_a_page_a_tick_and_the_last_tick_compacts() {
    let mut lab = lived_in();
    let stood = obsolete(&lab);
    let others = retained(&lab);
    assert_eq!(stood, 2 * RECORDS, "a record and a line for each");
    lab = lab.reopen();
    let (mut left, mut ticks, before) = (stood, 0, lab.pages());
    while left > 0 {
        if ticks == 1 {
            lab = lab.reopen();
            assert_eq!(obsolete(&lab), left);
        }
        let more = lab.tick_ok().more;
        ticks += 1;
        let now = obsolete(&lab);
        assert!(left - now <= PAGE, "{} rows in one tick", left - now);
        assert!(more || now == 0, "the host is told to tick again at once");
        assert!(now == 0 || lab.pages() == before, "none while a row stands");
        left = now;
        assert!(ticks < 20);
    }
    assert!(ticks > 1);
    let after = lab.pages();
    assert_ne!(after, before, "the tick that took the last row compacted");
    let still = retained(&lab);
    let as_it_was = |(key, row): (&RowKey, &Row)| still.get(key) == Some(row);
    assert!(others.iter().all(as_it_was), "every other row is as it was");
    lab.rest();
    let (seq, rest) = (lab.gate.seq(), lab.pages());
    lab.tick_ok();
    assert_eq!((lab.gate.seq(), lab.pages()), (seq, rest));
}
