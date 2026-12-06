//! The third round of the Gate, `receive`: a vault that serves nothing takes nothing in; a roster is never taken
//! from a row that arrives, and is not sent.

use super::tests::*;
use super::*;
use core_base::register::Name;
use core_grant::Reach;
use core_replica::{CarriedRow, MergeRule};
use core_rows::scope::Moment;
use core_rows::store::{Row, RowKey};
use core_vault::end::{EndAct, KIND_END, TABLE_END, VaultEnd};
use core_vault::life::EndState;

/// VA-4, the door of `receive`: a deleted vault serves nothing, so what a peer sends it is refused with Vault's
/// word before a unit is read, and no row lands.
#[test]
fn va_4_a_deleted_vault_takes_nothing_in() {
    let mut f = fixture(true, Reach::Vault);
    let note = put_note(&mut f.a, &f.o, "n1", "w1", "from A", 50);
    let end = VaultEnd { act: EndAct::Delete, state: EndState::Deleted, wait_ends: Moment(0), objections: BTreeSet::new() };
    let row = Draft::in_form(RowKey::new(TABLE_END, b"vault".to_vec()), KIND_END, core_vault::log::log_place(), &end).expect("the end row has a stored form");
    write(&mut f.b, &f.o, "the vault is deleted here", Batch::new().put(row), 55);
    let units = f.a.units_for(me(&f.b), t(60));
    assert!(!units.is_empty(), "A has rows for B");
    let report = f.b.receive(me(&f.a), units, t(61));
    assert_eq!((report.taken, report.known, report.receipts.len()), (0, 0, 0), "nothing is taken and no commit is made");
    assert_eq!(report.refused.iter().map(|r| r.word.clone()).collect::<Vec<_>>(), vec![core_vault::words::DELETED]);
    assert!(raw(&f.b, &note).is_none(), "the row did not land");
}

/// VA-4, the two other doors of this file: a deleted vault sends no unit to a peer and does not write what this
/// machine follows.
#[test]
fn va_4_a_deleted_vault_sends_nothing_and_does_not_say_what_it_follows() {
    let mut f = fixture(true, Reach::Vault);
    put_note(&mut f.a, &f.o, "n1", "w1", "from A", 50);
    assert!(!f.a.units_for(me(&f.b), t(52)).is_empty(), "A has rows for B while its vault serves");
    let end = VaultEnd { act: EndAct::Delete, state: EndState::Deleted, wait_ends: Moment(0), objections: BTreeSet::new() };
    let row = Draft::in_form(RowKey::new(TABLE_END, b"vault".to_vec()), KIND_END, core_vault::log::log_place(), &end).expect("the end row has a stored form");
    write(&mut f.a, &f.o, "the vault is deleted here", Batch::new().put(row), 55);
    assert!(f.a.units_for(me(&f.b), t(60)).is_empty(), "a deleted vault sends nothing");
    let seq = f.a.seq();
    let follows = crate::core_body::part_b::replica::SayFollowsArgs { worlds: BTreeSet::new(), since: None, opened: BTreeSet::new() };
    assert_eq!(f.a.say_follows(follows, t(61)).map_err(|r| r.word), Err(core_vault::words::DELETED));
    assert_eq!(f.a.seq(), seq, "nothing was committed");
}

/// A roster (a room's, a private thread's) is made on every machine from counted acts. A row of one that arrives
/// is refused as the unit's own row and as a row that lands with another, nothing of the unit lands, and a
/// roster row this machine holds is not among what it sends.
#[test]
fn a_roster_row_is_never_taken_from_a_unit_that_arrives_and_is_not_sent() {
    let mut f = fixture(true, Reach::Vault);
    let note = put_note(&mut f.a, &f.o, "n1", "w1", "from A", 50);
    let note_row = raw(&f.a, &note).expect("A holds its note");
    let kind = Name::new("scope.room_roster");
    for table in send::ROSTER_TABLES {
        let key = RowKey::new(table.clone(), b"a roster".to_vec());
        let roster = Row { kind: kind.clone(), body: vec![1, 2, 3], ..note_row.clone() };
        let alone = Unit::Row(CarriedRow::new(key.clone(), roster.clone(), MergeRule::LaterStamp, Vec::new()));
        let beside = Unit::Row(CarriedRow::new(note.clone(), note_row.clone(), MergeRule::LaterStamp, vec![(key.clone(), roster)]));
        for unit in [alone, beside] {
            let report = f.b.receive(me(&f.a), vec![core_replica::encode(&unit)], t(60));
            assert_eq!(report.taken, 0, "nothing of a unit that carries a row of {table} is taken");
            assert_eq!(report.refused.iter().map(|r| r.word.clone()).collect::<Vec<_>>(), vec![core_replica::words::LOCAL_AUTHORITY]);
            assert!(raw(&f.b, &key).is_none() && raw(&f.b, &note).is_none(), "no row of the unit landed");
        }
        // A roster row this machine holds stays here.
        write(&mut f.a, &f.o, &format!("a roster row of {table}"), Batch::new().put(Draft::of(key.clone(), kind.clone(), world("w1"), &"a roster".to_string())), 70);
        assert!(raw(&f.a, &key).is_some());
        assert!(!decoded(&f.a.units_for(me(&f.b), t(71))).iter().any(send::carries_a_roster_row), "no row of {table} is sent");
    }
}

/// The door of an arriving vector: the landing of a vector row from another machine owes Memory's vector work
/// for that row, so the fill links the node of the vector that arrived; a row of another table owes none, and
/// a vector that lands as this machine already holds it owes none.
#[test]
fn a_vector_row_that_arrives_owes_memorys_vector_work_and_no_other_row_does() {
    let f = fixture(true, Reach::Vault);
    let view = f.b.store.snapshot();
    let stamp = core_rows::store::Stamp { who: f.a.machine, when: Moment(50), basis: f.a.machine, machine: f.a.machine };
    let row = |table: Name, body: &[u8]| (RowKey::new(table, b"a row".to_vec()), Row { kind: Name::new("memory.record"), place: core_vault::log::log_place(), stamp, body: body.to_vec(), readers: None });
    let put = |(key, row): (RowKey, Row)| Op::Put { key, row };
    let owed = |batch: &Batch| batch.wants.iter().filter_map(|w| match w { Want::Owe { work, key } => Some((work.clone(), key.clone())), _ => None }).collect::<Vec<_>>();

    let vector = row(index::TABLE_VECTOR, b"a vector of another space");
    let upkeep = vector_upkeep(&view, &[put(vector.clone())], &Batch::new());
    assert_eq!(owed(&upkeep), vec![(index::WORK_VECTOR, b"a row".to_vec())], "the vector work is owed for the row");
    assert!(vector_upkeep(&view, &[put(row(core_rows::memory::TABLE_RECORD, b"a record"))], &Batch::new()).wants.is_empty(), "a record owes none");

    // The same vector, held already: its landing changes nothing and owes nothing.
    let mut held = crate::open::overlay::Overlay::new(&view);
    held.take_in(Batch::new().put(Draft::new(vector.0.clone(), vector.1.kind.clone(), vector.1.place, vector.1.body.clone())));
    assert!(vector_upkeep(&held, &[put(vector.clone())], &Batch::new()).wants.is_empty(), "a vector held as it arrives owes none");

    // A vector of another space, held for the row: its node leaves that space's graph in the batch of the landing.
    let space = index::unnamed_space();
    let of = index::IndexedRow { row: RowKey::new(core_rows::memory::TABLE_RECORD, b"a row".to_vec()), place: vector.1.place, written: Moment(40), level: 0, sources: Vec::new() };
    let entry = index::VectorEntry { of, vector: vec![1.0], text: f.a.machine, space };
    let mut other = crate::open::overlay::Overlay::new(&view);
    other.take_in(Batch::new().put(core_memory::stored::draft(vector.0.clone(), index::TABLE_VECTOR, vector.1.place, &entry)));
    let upkeep = vector_upkeep(&other, &[put(vector)], &Batch::new());
    assert!(upkeep.wants.contains(&Want::Delete(index::node_key(&space, b"a row"))), "the held vector's node leaves the graph of its space");
    assert_eq!(owed(&upkeep), vec![(index::WORK_VECTOR, b"a row".to_vec())], "and the vector work is owed, so the fill links the node that arrived");
}

/// q20, the first hole the trial vault showed: a joined pair that nobody writes to commits nothing. A row written on
/// A travels and is read on B; then each machine ticks and the two exchange, round after round, with no writer. The
/// tick's readers of the feed do not move their cursors by a commit of their own over a page of the Gate's own
/// receipts (an arrival's receipt included): that commit's receipt travels, the other machine takes it in, and its
/// reader passes that arrival the same way, for ever (7 commits a second on each machine of the trial vault).
#[test]
fn a_joined_pair_with_no_writer_comes_to_rest() {
    let mut f = fixture(true, Reach::Vault);
    let key = put_note(&mut f.a, &f.o, "n1", "w1", "from A", 50);
    let budget = crate::tick::TickBudget::default();
    let mut seqs = Vec::new();
    for round in 0..16u64 {
        let at = t(60 + round);
        f.a.tick(at, budget);
        f.b.tick(at, budget);
        exchange(&mut f.a, &mut f.b, at);
        seqs.push((f.a.seq(), f.b.seq()));
    }
    assert!(raw(&f.b, &key).is_some(), "the pair carries: A's row is on B");
    assert!(seqs[8..].windows(2).all(|w| w[0] == w[1]), "with no writer the pair comes to rest; (A, B) commit numbers by round: {seqs:?}");
}
