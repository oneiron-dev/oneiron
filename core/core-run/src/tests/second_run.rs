//! The second run of the core wave: the stored form of every row, the index of open tries, the
//! Grant's value at the claim, a park the feed's page does not reach, the run tree, and the lengths
//! of time the Gate hands in at a close.

use super::*;
use core_rows::time::{Measured, NotMeasured};
use std::cell::RefCell;

/// A view that notes every row it is asked for by key and every table it is asked to scan.
pub(super) struct Counted<'a> {
    view: &'a Snapshot,
    got: RefCell<Vec<RowKey>>,
    scanned: RefCell<Vec<Name>>,
}

impl<'a> Counted<'a> {
    pub(super) fn new(view: &'a Snapshot) -> Counted<'a> {
        Counted { view, got: RefCell::new(Vec::new()), scanned: RefCell::new(Vec::new()) }
    }
    /// The keys of `table` that were read.
    pub(super) fn got(&self, table: Name) -> Vec<RowKey> {
        self.got.borrow().iter().filter(|k| k.table == table).cloned().collect()
    }
    pub(super) fn scanned(&self, table: Name) -> bool {
        self.scanned.borrow().contains(&table)
    }
}

impl View for Counted<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.got.borrow_mut().push(key.clone());
        self.view.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.scanned.borrow_mut().push(table.clone());
        self.view.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
}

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

/// Old-fix property RN12: Run indexes and paged views match the complete declared selection and order from one committed snapshot without decoding unrelated records.
#[test]
fn rn_12_a_restart_reads_the_open_tries_only_however_many_closed_tries_the_vault_holds() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot 1");
    for n in 0..20 {
        let t = a.running(new_work(&format!("done {n}"), effect()), 0);
        a.apply(end(&a.view(), &a.here(1), a.tr(t).reference(), &holder, EndHow::Done), 1);
    }
    let running = a.running(new_work("running", retaken()), 2);
    let waiting = a.enqueue(new_work("waiting", effect()), 2);
    let view = a.view();
    let open: BTreeSet<TryId> = open_tries(&view).iter().map(|tr| tr.id()).collect();
    assert_eq!(open, BTreeSet::from([running, waiting]), "a closed try left the index in the commit that closed it");
    let only_open = |counted: &Counted<'_>| {
        assert!(!counted.scanned(TABLE_TRY), "the table of tries is never scanned");
        assert!(counted.got(TABLE_TRY).iter().all(|k| *k == try_key(running) || *k == try_key(waiting)), "no closed try is read");
    };
    let counted = Counted::new(&view);
    assert_eq!(after_restart(&counted, &a.here(3), id("boot 2")).iter().map(|(t, _)| *t).collect::<Vec<_>>(), vec![running]);
    only_open(&counted);
    let counted = Counted::new(&view);
    assert_eq!(recover_after_restart(&counted, &a.here(3), id("boot 2")).len(), 1);
    only_open(&counted);
    let counted = Counted::new(&view);
    assert_eq!(stood_down(&counted, ma()), vec![]);
    only_open(&counted);
}

#[test]
fn rn_10_a_claim_under_a_grant_that_does_not_stand_is_refused_and_the_try_stays_ready() {
    let mut a = Bench::a();
    let t = a.enqueue(new_work("w", effect()), 0);
    let holder = worker(ma(), "boot 1");
    assert_eq!(word(claim_under_grant(&a.view(), &a.here(1), t, holder, LEASE, false, None)), words::GRANT_GONE);
    assert_eq!((a.tr(t).state(), ready(&a.view())), (TryState::Ready, vec![t]));
    a.apply(claim_under_grant(&a.view(), &a.here(2), t, holder, LEASE, true, None), 2);
    assert_eq!(a.tr(t).state(), TryState::Claimed);
}

#[test]
fn rn_8_a_park_the_page_of_the_feed_does_not_reach_is_not_woken_by_a_change_from_before_it() {
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    let (held, kind) = (RowKey::new(Name::new("gate.held"), b"h".to_vec()), Name::new("gate.held"));
    let entry = |seq: u64| FeedEntry { seq, key: held.clone(), kind: kind.clone(), deleted: false };
    let judged_on = a.view().seq();
    a.apply(park(&a.view(), &a.here(1), a.tr(t).reference(), WaitFor::Row(held.clone())), 1);
    // The page ends before the park; the view it is paired with holds the wait already.
    assert!(waking(&a.view(), &[entry(1), entry(judged_on)], Moment(2)).is_empty(), "the try parked knowing these");
    // A change after the commit the park was judged on is its release, also on a page without the park.
    assert_eq!(waking(&a.view(), &[entry(judged_on + 2)], Moment(2)), vec![(t, WaitFor::Row(held.clone()))]);
}

#[test]
fn rn_12_the_pages_of_a_run_tree_hold_every_child_of_the_root_once_in_order_and_no_other_roots() {
    let mut a = Bench::a();
    let (root, other) = (WorkId::of(&[b"root"]), WorkId::of(&[b"other"]));
    a.running(new_work("root", retaken()), 0);
    a.running(new_work("other", retaken()), 0);
    let mut made = Vec::new();
    for n in 0..7 {
        for (under, name) in [(root, "of root"), (other, "of other")] {
            let mut child = new_work(&format!("{name} {n}"), effect());
            child.root = Some(under);
            if under == root {
                made.push(child.work);
            }
            a.enqueue(child, 1);
        }
    }
    made.sort_by_key(|child| child.0.to_stored());
    let view = a.view();
    let (mut paged, mut after) = (Vec::new(), None);
    loop {
        let page = run_tree(&view, root, after, 3);
        assert_eq!(page.root.as_ref().map(|r| r.work()), Some(root));
        assert!(page.children.len() <= 3 && page.children.iter().all(|c| c.root() == Some(root)));
        paged.extend(page.children.iter().map(|c| c.work()));
        after = page.next_after;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(paged, made, "every child once, in the order of the ids");
    assert_eq!(children_of(&view, root, None, usize::MAX), made);
    // One page reads the root and the children of that page, and no other work.
    let counted = Counted::new(&view);
    let page = run_tree(&counted, root, None, 3);
    assert!(!counted.scanned(TABLE_WORK), "the table of work is never scanned");
    let read = counted.got(TABLE_WORK);
    assert_eq!(read.len(), 4, "the root and three children");
    assert!(read.iter().all(|k| *k == work_key(root) || page.children.iter().any(|c| *k == work_key(c.work()))));
    // A root this copy holds nothing of: an empty tree, not a refusal.
    assert_eq!(run_tree(&view, WorkId::of(&[b"nobody"]), None, 3), RunTree { root: None, children: vec![], next_after: None });
    assert!(kinds().iter().any(|k| k.name == KIND_CHILD && k.travels()), "the index travels with the child's row");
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
