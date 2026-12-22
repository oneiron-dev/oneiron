//! For every row of every receipt that came in from another machine, a machine wrote a line of its own that named it
//! (`gate.receipt_line_here`): rows for good, for each act of the other machine, that say nothing the receipt does not.
//! No arrival names a row of a receipt any more, and the lines that stand leave the store on the tick, a page a tick;
//! the tick that takes the last of them compacts it.

mod laboratory;
use core_base::register::Name;
use core_gate::commit::ReceiptLine;
use core_gate::core_body::part_a::memory::{KindSelection, READ_BY_KIND};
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
use laboratory::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// No tick takes out more lines than this.
const PAGE: usize = 4_096;
/// The tables of the Gate's own receipts, written out: the list the Gate goes by is what is proved here. A kind has
/// the name of its table.
const RECEIPTS: [Name; 6] = [
    Name::new("gate.receipt"),
    Name::new("gate.receipt_of_arrival"),
    Name::new("gate.receipt_line"),
    Name::new("gate.receipt_line_here"),
    Name::new("gate.receipt_signature"),
    Name::new("gate.receipt_place_opening"),
];

fn lines(gate: &Gate, table: &Name) -> Vec<ReceiptLine> {
    let lines = gate.store.snapshot().scan(table, b"").into_iter();
    lines.map(|(_, row)| row.read().unwrap()).collect()
}

fn names_a_receipt(line: &ReceiptLine) -> bool {
    RECEIPTS.contains(&line.key.table) || RECEIPTS.contains(&line.kind)
}

/// How many of the lines that stay on this machine name a row of a receipt.
fn left_over(gate: &Gate) -> usize {
    let lines = lines(gate, &TABLE_RECEIPT_LINE_HERE);
    lines.iter().filter(|line| names_a_receipt(line)).count()
}

/// Every row but those lines.
fn others(gate: &Gate) -> BTreeMap<RowKey, Row> {
    let is_left_over = |key: &RowKey, row: &Row| {
        key.table == TABLE_RECEIPT_LINE_HERE && names_a_receipt(&row.read().unwrap())
    };
    let rows = gate.store.snapshot();
    let others = rows.raw_rows().filter(|(key, row)| !is_left_over(key, row));
    others.map(|(k, row)| (k.clone(), row.clone())).collect()
}

fn owes_the_compaction(lab: &Lab) -> bool {
    !lab.gate.store.markers(&WORK_PEER_RECEIPT_LINES).is_empty()
}

/// Nothing is left to do: further ticks write no commit and no image.
#[track_caller]
fn stays_at_rest(lab: &mut Lab) {
    let stood = (lab.gate.seq(), lab.image());
    for _ in 0..3 {
        assert!(!lab.tick().more);
        assert_eq!((lab.gate.seq(), lab.image()), stood);
    }
}

/// A vault with a pack that hears of each record, and a second machine that holds all of it, with a device of the
/// Owner's beside it.
struct Pair {
    lab: Lab,
    peer: Gate,
    owner: Device,
}

impl Pair {
    /// At rest after a record of the second machine's came in.
    fn new() -> Pair {
        let hears = hears(Name::new("ear"), &[KIND_RECORD]);
        let mut lab = Lab::with_packs(vec![pack_of(hears, |_| Ok(Default::default()))]);
        let owner = lab.next_owner_device();
        let mut peer = lab.pair_in_full();
        lab.exchange(&mut peer);
        let mut pair = Pair { lab, peer, owner };
        pair.comes_in("the first");
        pair.lab.rest();
        pair
    }

    /// The Owner keeps a record on the second machine, and it comes in: its key.
    fn comes_in(&mut self, text: &str) -> RowKey {
        let ms = self.lab.next().recording.0;
        let record = keep_on(&mut self.peer, &self.owner, KIND_RECORD, text, ms);
        self.lab.exchange(&mut self.peer);
        record
    }

    /// With so many lines as the builds before this one wrote them, each of the receipt of an arrival and for a row of
    /// a receipt the vault holds, of all six tables. Opened again: lines are looked for once after an open.
    fn with_lines(mut self, most: usize) -> Pair {
        let rows = self.lab.rows();
        let of_receipts = |(key, _): &(&RowKey, &Row)| RECEIPTS.contains(&key.table);
        let named: Vec<(&RowKey, &Row)> = rows.raw_rows().filter(of_receipts).collect();
        let tables: BTreeSet<&Name> = named.iter().map(|(key, _)| &key.table).collect();
        assert_eq!(tables.len(), RECEIPTS.len(), "rows of {tables:?}");
        let line = |n: usize| {
            let (key, row) = named[n % named.len()];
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

/// Each of the two machines takes in what the other wrote. The lines of its arrivals name every row that came in but
/// those of the other's receipts, and a read, which leaves its receipt and nothing else, comes in without a line.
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
        let (receipts, others): (Vec<&RowKey>, Vec<&RowKey>) = came_in
            .map(|(key, _)| key)
            .partition(|key| RECEIPTS.contains(&key.table));
        let tables: BTreeSet<&Name> = receipts.iter().map(|key| &key.table).collect();
        assert_eq!(tables.len(), 4, "receipts came in: {tables:?}");
        let unnamed: Vec<_> = others.iter().filter(|key| !named.contains(**key)).collect();
        assert!(unnamed.is_empty(), "came in unnamed: {unnamed:?}");
    }

    let counts = |gate: &Gate| {
        let receipts = gate.store.snapshot().scan(&TABLE_RECEIPT, b"").len();
        (receipts, lines(gate, &TABLE_RECEIPT_LINE_HERE).len())
    };
    let (receipts, stood) = counts(&pair.peer);
    let one = KindSelection {
        kind: KIND_RECORD,
        limit: 1,
    };
    done(pair.lab.call(OWNER, READ_BY_KIND, &one));
    pair.lab.exchange(&mut pair.peer);
    assert_eq!(counts(&pair.peer), (receipts + 1, stood));
}

/// The lines leave a page a tick, each page in one commit though two read the feed, and the tick that takes the last
/// one compacts the store. Every other row stands as it was, the lines of the rows that came in and the receipts the
/// lines named among them.
#[test]
fn the_lines_that_stand_leave_a_page_a_tick_and_the_last_tick_compacts() {
    let Pair { mut lab, .. } = Pair::new().with_lines(9_000);
    let (before, seq, image) = (others(&lab.gate), lab.gate.seq(), lab.image());
    let (mut left, mut ticks) = (9_000, 0);
    while left > 0 {
        let more = lab.tick().more;
        ticks += 1;
        let now = left_over(&lab.gate);
        let taken_out = left - now;
        assert!((1..=PAGE).contains(&taken_out), "{taken_out} in one tick");
        assert!(more || now == 0, "the host is told to tick again at once");
        assert!(now == 0 || lab.image() == image, "none while a line stands");
        left = now;
    }
    assert!(ticks > 1);
    assert_ne!(lab.image(), image, "the tick that took the last compacted");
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

/// A stop loses no line and no work: the next open goes on with what is left, and one that comes between the last line
/// and the compaction behind it leaves that compaction to the next open.
#[test]
fn a_vault_stopped_on_the_way_goes_on_after_the_next_open() {
    let Pair { mut lab, .. } = Pair::new().with_lines(5_000);
    lab.tick();
    let left = left_over(&lab.gate);
    assert!(0 < left && left < 5_000, "{left} left");
    let mut lab = lab.reopen();
    assert_eq!(left_over(&lab.gate), left);
    lab.rest();
    assert_eq!(left_over(&lab.gate), 0);
    assert!(!owes_the_compaction(&lab));

    lab.plant(Batch::new().owe(WORK_PEER_RECEIPT_LINES, Vec::new()));
    let mut lab = lab.reopen();
    let image = lab.image();
    lab.tick();
    assert_ne!(lab.image(), image, "it compacted");
    assert!(!owes_the_compaction(&lab));
    stays_at_rest(&mut lab);
}

/// The second machine goes on while the lines leave. The commits of the pages move the place of the pack that hears
/// along in the feed, and it is told all the same of a record that comes in between two of them.
#[test]
fn a_record_that_comes_in_between_two_pages_is_named_and_told() {
    let mut pair = Pair::new().with_lines(5_000);
    let told = |lab: &Lab| lab.rows().scan(&TABLE_HEARD, b"").len();
    let before = told(&pair.lab);
    pair.lab.tick();
    let left = left_over(&pair.lab.gate);
    let record = pair.comes_in("between two pages");
    assert_eq!(left_over(&pair.lab.gate), left, "its receipts are unnamed");
    assert_ne!(left, 0, "a page is still to leave");
    pair.lab.rest();
    assert_eq!(left_over(&pair.lab.gate), 0);
    let lines = lines(&pair.lab.gate, &TABLE_RECEIPT_LINE_HERE);
    assert!(lines.iter().any(|line| line.key == record), "it is named");
    assert_eq!(told(&pair.lab), before + 1, "and told");
}

/// No call waits for a page: while a line waits at the door, none leaves.
#[test]
fn a_line_that_waits_at_the_door_is_answered_first() {
    let Pair { mut lab, .. } = Pair::new().with_lines(100);
    let door = Arc::new(AtomicBool::new(true));
    lab.gate.yield_to_door(Some(door.clone()));
    let seq = lab.gate.seq();
    for _ in 0..3 {
        assert!(lab.tick().more, "the work is still owed");
    }
    assert_eq!((lab.gate.seq(), left_over(&lab.gate)), (seq, 100));
    door.store(false, Ordering::SeqCst);
    lab.tick();
    assert_eq!(left_over(&lab.gate), 0);
}

/// The access records of the Owner's reads leave in the same way (`standing_access_rows_cleanup`). A tick takes out a
/// page of one of the two: a reader of the feed would pass a second page by a commit of its own.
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
    let Pair { mut lab, .. } = pair.with_lines(100);
    let stand = |lab: &Lab| {
        let records = lab.rows().scan(&TABLE_OWNER_ACCESS, b"").len();
        (records, left_over(&lab.gate))
    };
    assert_eq!(stand(&lab), (100, 100));
    assert!(lab.tick().more, "the lines are still to leave");
    assert_eq!(stand(&lab), (0, 100));
    lab.tick();
    assert_eq!(stand(&lab), (0, 0));
    stays_at_rest(&mut lab);
}

/// A paired machine that is behind holds the feed, which names every line that left. The image is written at once all
/// the same, with that feed in it, and once more when the machine caught up: not at the ticks between, and not after.
#[test]
fn a_machine_that_is_behind_has_the_image_written_once_more_when_it_caught_up() {
    let Pair { mut lab, .. } = Pair::new().with_lines(100);
    let caught_up = |lab: &mut Lab| {
        let (seq, now) = (lab.gate.seq(), lab.next().recording);
        let behind = MachineId(id("a machine that is behind"));
        lab.gate.hold_feed_for(behind, Some(seq), now);
    };
    let first = lab.image();
    caught_up(&mut lab);
    lab.tick();
    assert_eq!(left_over(&lab.gate), 0);
    let with_the_feed = lab.image();
    assert_ne!(with_the_feed, first);
    assert!(owes_the_compaction(&lab));
    stays_at_rest(&mut lab);

    caught_up(&mut lab);
    lab.tick();
    assert_ne!(lab.image(), with_the_feed);
    assert!(!owes_the_compaction(&lab));
    stays_at_rest(&mut lab);
}

/// The Owner's archive carries the lines that stand, and they leave the copy it is brought into as well. The act that
/// brings it in, which is no arrival, names no row of the receipts it brings either.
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
        copy.tick(pair.lab.next(), TickBudget::default());
    }
    assert_eq!(left_over(&copy), 0);
    let still = lines(&copy, &TABLE_RECEIPT_LINE_HERE);
    assert!(real.iter().all(|line| still.contains(line)));
}
