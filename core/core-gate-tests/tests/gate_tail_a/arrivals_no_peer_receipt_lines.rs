//! Legacy arrival lines point at receipts that already describe themselves.
//! The sweep removes those lines in bounded pages, even across reopen.

use crate::laboratory::*;
use core_base::register::Name;
use core_gate::commit::ReceiptLine;
use core_gate::core_body::part_a::memory::READ_BY_KIND;
use core_gate::kinds::{
    KIND_RECEIPT_LINE_HERE, TABLE_HEARD, TABLE_RECEIPT, TABLE_RECEIPT_LINE,
    TABLE_RECEIPT_LINE_HERE, WORK_PEER_RECEIPT_LINES,
};
use core_gate::open::vault_place;
use core_gate::tick::TickBudget;
use core_gate::{Gate, ReceiptId};
use core_machine::MachineId;
use core_memory::index::INDEX_PREFIX;
use core_memory::shapes::KIND_RECORD;
use core_rows::memory::{OwnerAccess, OwnerAct, TABLE_ENTITY, TABLE_OWNER_ACCESS};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, Row, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const PAGE: usize = 4_096;
// This list is independent of the production filter.
const RECEIPTS: [Name; 6] = [
    Name::new("gate.receipt"),
    Name::new("gate.receipt_of_arrival"),
    Name::new("gate.receipt_line"),
    Name::new("gate.receipt_line_here"),
    Name::new("gate.receipt_signature"),
    Name::new("gate.receipt_place_opening"),
];

fn lines(gate: &Gate, table: &Name) -> Vec<ReceiptLine> {
    gate.store_snapshot()
        .scan(table, b"")
        .into_iter()
        .map(|(_, row)| row.read().unwrap())
        .collect()
}

fn names_a_receipt(line: &ReceiptLine) -> bool {
    RECEIPTS.contains(&line.key.table) || RECEIPTS.contains(&line.kind)
}

fn left_over(gate: &Gate) -> usize {
    lines(gate, &TABLE_RECEIPT_LINE_HERE)
        .into_iter()
        .filter(names_a_receipt)
        .count()
}

fn others(gate: &Gate) -> BTreeMap<RowKey, Row> {
    let is_left_over = |key: &RowKey, row: &Row| {
        key.table == TABLE_RECEIPT_LINE_HERE && names_a_receipt(&row.read().unwrap())
    };
    let rows = gate.store.snapshot();
    rows.raw_rows()
        .filter(|(key, row)| !is_left_over(key, row))
        .collect()
}

fn owes_the_compaction(lab: &Lab) -> bool {
    !lab.gate.store.markers(&WORK_PEER_RECEIPT_LINES).is_empty()
}

#[track_caller]
fn stays_at_rest(lab: &mut Lab) {
    let stood = (lab.gate.seq(), lab.pages());
    for _ in 0..3 {
        assert!(!lab.tick_ok().more);
        assert_eq!((lab.gate.seq(), lab.pages()), stood);
    }
}

struct Pair {
    lab: Lab,
    peer: Gate,
    owner: Device,
}

impl Pair {
    fn new() -> Pair {
        let hears = hears(Name::new("ear"), &[KIND_RECORD]);
        let mut lab = Lab::with_packs(vec![pack_of(hears, |_| Ok(Default::default()))]);
        let owner = lab.next_owner_device();
        let peer = lab.joined_peer();
        let mut pair = Pair { lab, peer, owner };
        pair.comes_in("the first");
        pair.lab.rest();
        pair
    }

    fn comes_in(&mut self, text: &str) -> RowKey {
        let ms = self.lab.next().recording.0;
        let record = keep_on(&mut self.peer, &self.owner, KIND_RECORD, text, ms);
        self.lab.exchange(&mut self.peer);
        record
    }

    // Simulate the six kinds of line written by older builds. Reopen to trigger discovery.
    fn with_lines(mut self, most: usize) -> Pair {
        let rows = self.lab.rows();
        let of_receipts = |(key, _): &(RowKey, Row)| RECEIPTS.contains(&key.table);
        let named: Vec<(RowKey, Row)> = rows.raw_rows().filter(of_receipts).collect();
        let tables: BTreeSet<&Name> = named.iter().map(|(key, _)| &key.table).collect();
        assert_eq!(tables.len(), RECEIPTS.len(), "rows of {tables:?}");
        let line = |n: usize| {
            let (key, row) = &named[n % named.len()];
            let receipt = id(&format!("arrival {}", n / named.len()));
            let own = id(&format!("line {n}")).to_stored();
            let at = [receipt.to_stored(), own].concat();
            let line = ReceiptLine {
                receipt: ReceiptId(receipt),
                key: key.clone(),
                kind: row.kind.clone(),
                read_class: None,
            };
            let at = RowKey::new(TABLE_RECEIPT_LINE_HERE, at);
            Draft::of(at, KIND_RECEIPT_LINE_HERE, row.place, &line)
        };
        for from in (0..most).step_by(3_000) {
            let some = (from..most.min(from + 3_000)).map(&line);
            self.lab.plant(some.fold(Batch::new(), Batch::put));
        }
        self.lab.rest();
        let lab = self.lab.reopen();
        assert_eq!(left_over(&lab.gate), most);
        Pair { lab, ..self }
    }
}

#[test]
fn an_arrival_names_every_row_that_came_in_but_those_of_a_receipt() {
    let mut pair = Pair::new();
    let there = pair.comes_in("written there");
    let here = pair.lab.keep(OWNER, KIND_RECORD, "here", vault_place());
    pair.lab.exchange(&mut pair.peer);
    let (home, peer) = (&pair.lab.gate, &pair.peer);
    for (gate, other, record) in [(peer, home, here), (home, peer, there)] {
        assert_eq!(left_over(gate), 0);
        let lines = lines(gate, &TABLE_RECEIPT_LINE_HERE);
        let named: BTreeSet<&RowKey> = lines.iter().map(|line| &line.key).collect();
        assert!(named.contains(&record), "a record that came in is named");
        let rows = gate.store.snapshot();
        let came_in = rows.raw_rows().filter(|(key, row)| {
            row.stamp.machine == other.machine() && !key.table.is_under(&INDEX_PREFIX)
        });
        let (receipts, others): (Vec<RowKey>, Vec<RowKey>) = came_in
            .map(|(key, _)| key)
            .partition(|key| RECEIPTS.contains(&key.table));
        let tables: BTreeSet<&Name> = receipts.iter().map(|key| &key.table).collect();
        assert_eq!(tables.len(), 4, "receipts came in: {tables:?}");
        let unnamed: Vec<_> = others.iter().filter(|key| !named.contains(*key)).collect();
        assert!(unnamed.is_empty(), "came in unnamed: {unnamed:?}");
    }

    let counts = |gate: &Gate| {
        let receipts = gate.store.snapshot().scan(&TABLE_RECEIPT, b"").len();
        (receipts, lines(gate, &TABLE_RECEIPT_LINE_HERE).len())
    };
    let (receipts, stood) = counts(&pair.peer);
    refused(pair.lab.call(OWNER, READ_BY_KIND, &()));
    pair.lab.exchange(&mut pair.peer);
    assert_eq!(counts(&pair.peer), (receipts + 1, stood));
}

#[test]
fn the_lines_that_stand_leave_a_page_a_tick_and_the_last_tick_compacts() {
    let mut lab = Pair::new().with_lines(9_000).lab;
    let (before, seq, image) = (others(&lab.gate), lab.gate.seq(), lab.pages());
    let (mut left, mut ticks) = (9_000, 0);
    while left > 0 {
        let more = lab.tick_ok().more;
        ticks += 1;
        let now = left_over(&lab.gate);
        let taken_out = left - now;
        assert!((1..=PAGE).contains(&taken_out), "{taken_out} in one tick");
        assert!(more || now == 0, "the host is told to tick again at once");
        assert!(now == 0 || lab.pages() == image, "none while a line stands");
        left = now;
    }
    assert!(ticks > 1);
    assert_ne!(lab.pages(), image, "the tick that took the last compacted");
    assert!(!owes_the_compaction(&lab));
    let commits = usize::try_from(lab.gate.seq() - seq).unwrap();
    assert_eq!(commits, ticks + 2, "one for each page, two at the end");
    let after = others(&lab.gate);
    let as_it_was = |(key, row): (&RowKey, &Row)| after.get(key) == Some(row);
    assert!(before.iter().all(as_it_was), "every other row is as it was");
    // A commit leaves its receipt's head and signature, and none of these named a row.
    assert_eq!(after.len(), before.len() + 2 * commits);
    let still = lines(&lab.gate, &TABLE_RECEIPT_LINE_HERE);
    assert!(still.iter().any(|line| line.kind == KIND_RECORD));
    stays_at_rest(&mut lab);
}

#[test]
fn a_vault_stopped_on_the_way_goes_on_after_the_next_open() {
    let mut lab = Pair::new().with_lines(5_000).lab;
    lab.tick_ok();
    let left = left_over(&lab.gate);
    assert!(0 < left && left < 5_000, "{left} left");
    let mut lab = lab.reopen();
    assert_eq!(left_over(&lab.gate), left);
    lab.rest();
    assert_eq!(left_over(&lab.gate), 0);
    assert!(!owes_the_compaction(&lab));

    lab.plant(Batch::new().owe(WORK_PEER_RECEIPT_LINES, Vec::new()));
    let mut lab = lab.reopen();
    let image = lab.pages();
    lab.tick_ok();
    assert_ne!(lab.pages(), image, "it compacted");
    assert!(!owes_the_compaction(&lab));
    stays_at_rest(&mut lab);
}

#[test]
fn a_record_that_comes_in_between_two_pages_is_named_and_told() {
    let mut pair = Pair::new().with_lines(5_000);
    let told = |lab: &Lab| lab.rows().scan(&TABLE_HEARD, b"").len();
    let before = told(&pair.lab);
    pair.lab.tick_ok();
    let left = left_over(&pair.lab.gate);
    assert!((1..5_000).contains(&left));
    let record = pair.comes_in("between two pages");
    assert_eq!(left_over(&pair.lab.gate), left, "its receipts are unnamed");
    pair.lab.rest();
    assert_eq!(left_over(&pair.lab.gate), 0);
    let lines = lines(&pair.lab.gate, &TABLE_RECEIPT_LINE_HERE);
    assert!(lines.iter().any(|line| line.key == record), "it is named");
    assert_eq!(told(&pair.lab), before + 1, "and told");
}

#[test]
fn a_line_that_waits_at_the_door_is_answered_first() {
    let mut lab = Pair::new().with_lines(100).lab;
    let door = Arc::new(AtomicBool::new(true));
    lab.gate.yield_to_door(Some(door.clone()));
    let seq = lab.gate.seq();
    for _ in 0..3 {
        assert!(lab.tick_ok().more, "the work is still owed");
    }
    assert_eq!((lab.gate.seq(), left_over(&lab.gate)), (seq, 100));
    door.store(false, Ordering::SeqCst);
    lab.tick_ok();
    assert_eq!(left_over(&lab.gate), 0);
}

#[test]
fn a_tick_takes_out_access_records_or_these_lines_and_not_both() {
    let mut pair = Pair::new();
    let at = Moment(pair.lab.clock);
    let records = (0..100).fold(Batch::new(), |batch, n| {
        let read = OwnerAccess {
            row: RowKey::by_id(TABLE_ENTITY, id(&format!("row {n}"))),
            act: OwnerAct::Read,
            at,
            call: id("a read"),
        };
        batch.and(core_memory::owner_access_step(&read, vault_place()))
    });
    pair.lab.plant(records);
    let mut lab = pair.with_lines(100).lab;
    let stand = |lab: &Lab| {
        let records = lab.rows().scan(&TABLE_OWNER_ACCESS, b"").len();
        (records, left_over(&lab.gate))
    };
    assert_eq!(stand(&lab), (100, 100));
    assert!(lab.tick_ok().more, "the lines are still to leave");
    assert_eq!(stand(&lab), (0, 100));
    lab.tick_ok();
    assert_eq!(stand(&lab), (0, 0));
    stays_at_rest(&mut lab);
}

#[test]
fn a_machine_that_is_behind_has_the_image_written_once_more_when_it_caught_up() {
    let mut lab = Pair::new().with_lines(100).lab;
    let caught_up = |lab: &mut Lab| {
        let (seq, now) = (lab.gate.seq(), lab.next().recording);
        let behind = MachineId(id("a machine that is behind"));
        lab.gate.hold_feed_for(behind, Some(seq), now);
    };
    let first = lab.pages();
    caught_up(&mut lab);
    lab.tick_ok();
    assert_eq!(left_over(&lab.gate), 0);
    let with_the_feed = lab.pages();
    assert_ne!(with_the_feed, first);
    assert!(owes_the_compaction(&lab));
    stays_at_rest(&mut lab);

    caught_up(&mut lab);
    lab.tick_ok();
    assert_ne!(lab.pages(), with_the_feed);
    assert!(!owes_the_compaction(&lab));
    stays_at_rest(&mut lab);
}

#[test]
fn the_lines_that_come_in_with_an_archive_leave_too() {
    let mut pair = Pair::new().with_lines(100);
    let mut copy = pair.lab.restored();
    assert_eq!(left_over(&copy), 100);
    let travel = lines(&copy, &TABLE_RECEIPT_LINE);
    assert!(travel.iter().any(|line| line.kind == KIND_RECORD));
    assert!(!travel.iter().any(names_a_receipt));
    let stay = lines(&copy, &TABLE_RECEIPT_LINE_HERE).into_iter();
    let real: Vec<ReceiptLine> = stay.filter(|line| !names_a_receipt(line)).collect();
    assert!(real.iter().any(|line| line.kind == KIND_RECORD));
    for _ in 0..3 {
        let report = copy.tick(pair.lab.next(), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    assert_eq!(left_over(&copy), 0);
    let still = lines(&copy, &TABLE_RECEIPT_LINE_HERE);
    assert!(real.iter().all(|line| still.contains(line)));
}
