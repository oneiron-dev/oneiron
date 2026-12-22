//! A vault from before the Owner's reads stopped being recorded holds a record, and a line of a receipt that names it,
//! for every held row each of those reads gave. Its ticks let them go, a page a tick, and the tick that takes the last
//! one compacts the store, whose size is what this is about.

mod laboratory;
use core_gate::commit::ReceiptLine;
use core_gate::kinds::{TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE};
use core_gate::open::vault_place;
use core_rows::memory::{OwnerAccess, OwnerAct, TABLE_OWNER_ACCESS};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Row, RowKey};
use laboratory::*;
use std::collections::BTreeMap;

/// No tick takes out more rows than this.
const PAGE: usize = 4_096;
const RECORDS: usize = 5_000;

fn is_left_over(key: &RowKey, row: &Row) -> bool {
    let line = [TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE].contains(&key.table);
    key.table == TABLE_OWNER_ACCESS
        || line && row.read::<ReceiptLine>().unwrap().key.table == TABLE_OWNER_ACCESS
}

/// How many rows are left over, and every other row.
fn rows(lab: &Lab) -> (usize, BTreeMap<RowKey, Row>) {
    let rows = lab.rows();
    let all = rows.raw_rows().map(|(key, row)| (key.clone(), row.clone()));
    let (left, others): (Vec<_>, BTreeMap<_, _>) = all.fold(
        (Vec::new(), BTreeMap::new()),
        |(mut left, mut others), (key, row)| {
            match is_left_over(&key, &row) {
                true => left.push(key),
                false => drop(others.insert(key, row)),
            }
            (left, others)
        },
    );
    (left.len(), others)
}

/// The one image file of the store, once there is one: each image has another name.
fn image(lab: &Lab) -> Option<String> {
    let files = std::fs::read_dir(lab.store_folder()).unwrap();
    let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
    let images: Vec<_> = names.filter(|n| n.starts_with("oneiron.image.")).collect();
    assert!(images.len() <= 1);
    images.into_iter().next()
}

fn lived_in() -> Lab {
    let mut lab = Lab::rooted();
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
    let (stood, others) = rows(&lab);
    assert_eq!(stood, 2 * RECORDS, "a record and a line for each");
    lab = lab.reopen();
    let (mut left, mut ticks, before) = (stood, 0, image(&lab));
    while left > 0 {
        // Stopped halfway, the next open goes on with what is left.
        if ticks == 1 {
            lab = lab.reopen();
        }
        let more = lab.tick().more;
        ticks += 1;
        let now = rows(&lab).0;
        assert!(left - now <= PAGE, "{} rows in one tick", left - now);
        assert!(more || now == 0, "the host is told to tick again at once");
        assert!(now == 0 || image(&lab) == before, "none while a row stands");
        left = now;
        assert!(ticks < 20);
    }
    assert!(ticks > 1);
    let after = image(&lab);
    assert_ne!(after, before, "the tick that took the last row compacted");
    let still = rows(&lab).1;
    let as_it_was = |(key, row): (&RowKey, &Row)| still.get(key) == Some(row);
    assert!(others.iter().all(as_it_was), "every other row is as it was");
    // At rest a tick writes nothing.
    while lab.tick().more {}
    let (seq, rest) = (lab.gate.seq(), image(&lab));
    lab.tick();
    assert_eq!((lab.gate.seq(), image(&lab)), (seq, rest));
}
