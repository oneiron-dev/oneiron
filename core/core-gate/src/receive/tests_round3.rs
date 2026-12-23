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

// Guards against rows resurrecting in a vault the owner deleted.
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

// Guards against a deleted vault leaking its rows to a peer asking what it owes.
#[test]
fn a_deleted_vault_sends_nothing_on_units_owed() {
    let mut f = fixture(true, Reach::Vault);
    put_note(&mut f.a, &f.o, "n1", "w1", "from A", 50);
    assert!(!f.a.units_owed(me(&f.b), t(52), None, None).units.is_empty(), "A owes B rows while its vault serves");
    let end = VaultEnd { act: EndAct::Delete, state: EndState::Deleted, wait_ends: Moment(0), objections: BTreeSet::new() };
    let row = Draft::in_form(RowKey::new(TABLE_END, b"vault".to_vec()), KIND_END, core_vault::log::log_place(), &end).expect("the end row has a stored form");
    write(&mut f.a, &f.o, "the vault is deleted here", Batch::new().put(row), 55);
    assert!(f.a.units_owed(me(&f.b), t(60), None, None).units.is_empty(), "a deleted vault sends nothing on units_owed");
}

// Guards against a forged roster arriving beside a row being taken as this machine's own.
#[test]
fn a_roster_row_arriving_beside_another_row_is_never_taken() {
    let mut f = fixture(true, Reach::Vault);
    let note = put_note(&mut f.a, &f.o, "n1", "w1", "from A", 50);
    let note_row = raw(&f.a, &note).expect("A holds its note");
    let key = RowKey::new(send::ROSTER_TABLES[0].clone(), b"a roster".to_vec());
    let roster = Row { kind: Name::new("scope.room_roster"), body: vec![1, 2, 3], ..note_row.clone() };
    let beside = Unit::Row(CarriedRow::new(note.clone(), note_row.clone(), MergeRule::LaterStamp, vec![(key.clone(), roster)]));
    let report = f.b.receive(me(&f.a), vec![core_replica::encode(&beside)], t(60));
    assert_eq!(report.taken, 0, "nothing of a unit that carries a roster row beside a row is taken");
    assert_eq!(report.refused.iter().map(|r| r.word.clone()).collect::<Vec<_>>(), vec![core_replica::words::LOCAL_AUTHORITY]);
    assert!(raw(&f.b, &key).is_none() && raw(&f.b, &note).is_none(), "no row of the unit landed");
}
