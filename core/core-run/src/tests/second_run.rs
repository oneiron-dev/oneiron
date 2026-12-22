//! The second run of the core wave: the stored form of every row, the index of open tries, the
//! Grant's value at the claim, a park the feed's page does not reach, the run tree, and the lengths
//! of time the Gate hands in at a close.

use super::*;
use core_rows::time::{Measured, NotMeasured};

#[test]
fn every_row_of_the_run_is_written_in_the_stored_form_and_read_by_its_one_reader() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot 1");
    let mut new = new_work("root", retaken());
    let (root, agent) = (new.work, id("agent"));
    new.parent = Some(SpawnParent { agent, parent: id("person"), work: root });
    let t = a.running(new, 0);
    a.apply(renew(&a.view(), &a.here(1), a.tr(t).reference(), &holder, LEASE), 1);
    a.apply(own_row(&a.view(), &a.here(2), a.tr(t).reference(), RowKey::new(Name::new("pack.pad"), b"p".to_vec())), 2);
    let shown = Served { key: RowKey::new(Name::new("memory.row"), b"m".to_vec()), version: id("v1"), place: place(), part: None };
    a.apply(record_served(&a.view(), &a.here(3), a.tr(t).reference(), &[shown]), 3);
    let mut child = new_work("child", effect());
    child.root = Some(root);
    a.enqueue(child, 4);
    a.apply(park(&a.view(), &a.here(5), a.tr(t).reference(), WaitFor::Kind(Name::new("gate.held"))), 5);
    let view = a.view();
    let tables = [
        TABLE_WORK, TABLE_TRY, TABLE_JOURNAL, TABLE_READY, TABLE_WAIT, TABLE_WAIT_INDEX, TABLE_SERVED, TABLE_SPAWN,
        TABLE_OWNED, TABLE_OPEN_TRY, TABLE_CHILD,
    ];
    for table in tables {
        let rows = view.scan(&table, &[]);
        assert!(!rows.is_empty(), "{table} holds a row of this run");
        for (_, row) in rows {
            assert_eq!(row.body.first(), Some(&core_rows::form::FORM_V1), "{table} is written in the stored form");
        }
    }
    assert_eq!(read_work(&view, root).map(|w| w.tries()), Some(1));
    assert_eq!(read_try(&view, t).map(|tr| tr.state()), Some(TryState::Parked));
    assert_eq!(renewals(&view, t).len(), 1);
    assert_eq!(ready(&view).len(), 1);
    assert_eq!(read_wait(&view, t).map(|w| w.used), Some(false));
    assert_eq!(read_spawn_parent(&view, agent).map(|p| p.parent), Some(id("person")));
    assert_eq!((owned_rows(&view, t).len(), served(&view, t).len()), (1, 1));
    assert_eq!((open_tries(&view).len(), children_of(&view, root, None, 9).len()), (2, 1));
}

#[test]
fn how_long_a_try_took_and_waited_is_handed_in_at_its_close_and_kept_as_handed() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot 1");
    let t = a.running(new_work("w", effect()), 0);
    assert_eq!((a.tr(t).took(), a.tr(t).waited()), (None, None));
    let not_a_close = renew(&a.view(), &a.here(1), a.tr(t).reference(), &holder, LEASE).unwrap();
    assert_eq!(word(close_timed(t, Measured::Micros(1), Measured::Micros(1), not_a_close)), words::NOT_A_CLOSE);
    let closing = end(&a.view(), &a.here(90), a.tr(t).reference(), &holder, EndHow::Done).unwrap();
    let not_measured = Measured::NotMeasured(NotMeasured::SpannedARestart);
    a.apply(close_timed(t, Measured::Micros(3_000), not_measured, closing), 90);
    // As handed: 3 ms, not the 90 ms between the moments on its rows; and "not measured" keeps its reason.
    assert_eq!((a.tr(t).took(), a.tr(t).waited()), (Some(Measured::Micros(3_000)), Some(not_measured)));
    assert_eq!(a.tr(t).closed_as(), Some(&ClosedAs::Ended(EndHow::Done)));
}
