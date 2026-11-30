//! A parked try across a reopen of the process: what a held act that resumes stands on. And the
//! line of tries a try goes on from.

use super::*;

/// Old-fix property RN14: Run notifications follow committed changes, and missed wakes or restarts cannot strand durable work.
#[test]
fn rn_9_a_parked_try_woken_after_a_reopen_goes_on_as_the_same_try_and_is_not_taken_for_an_earlier_boots() {
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    let held = RowKey::new(Name::new("gate.held"), b"one outside answer".to_vec());
    let change = || [feed(held.clone(), Name::new("gate.held"))];
    a.apply(park(&a.view(), &a.here(5), a.tr(t).reference(), WaitFor::Row(held.clone())), 5);
    let parked = a.tr(t);
    // The process opens again as boot 2. A parked try needs no worker: recovery leaves it.
    assert!(recover_after_restart(&a.view(), &a.here(10), id("boot 2")).is_empty());
    // The answer arrives: the wait wakes its try, and the worker of this process goes on with it.
    let woken = waking(&a.view(), &change(), Moment(10));
    assert_eq!(woken, vec![(t, WaitFor::Row(held.clone()))]);
    let second = worker(ma(), "boot 2");
    assert_eq!(word(wake_held_by(&a.view(), &a.here(10), t, &woken[0].1, LEASE, worker(mb(), "boot 2"))), words::NOT_THE_EXECUTOR);
    a.apply(wake_held_by(&a.view(), &a.here(10), t, &woken[0].1, LEASE, second), 10);
    let resumed = a.tr(t);
    assert_eq!((resumed.id(), resumed.number(), resumed.record()), (parked.id(), parked.number(), parked.record()), "the same act");
    assert_eq!((resumed.state(), resumed.holder(), resumed.started()), (TryState::Running, Some(second), true));
    // Once: the same change wakes nothing more, and a second wake is refused.
    assert!(waking(&a.view(), &change(), Moment(11)).is_empty());
    assert_eq!(word(wake_held_by(&a.view(), &a.here(11), t, &woken[0].1, LEASE, second)), words::NOT_ITS_SIGNAL);
    // The process that woke it does not find it as an earlier boot's try at its next tick.
    assert!(after_restart(&a.view(), &a.here(11), id("boot 2")).is_empty());
    assert!(recover_after_restart(&a.view(), &a.here(11), id("boot 2")).is_empty());
    a.apply(end(&a.view(), &a.here(12), resumed.reference(), &second, EndHow::Done), 12);
    assert_eq!(a.tr(t).closed_as(), Some(&ClosedAs::Ended(EndHow::Done)));
    // A boot after that one still finds a try it did not wake: a third boot is not the second.
    let u = a.running(new_work("u", effect()), 20);
    a.apply(park(&a.view(), &a.here(21), a.tr(u).reference(), WaitFor::Row(held.clone())), 21);
    a.apply(wake_held_by(&a.view(), &a.here(22), u, &WaitFor::Row(held.clone()), LEASE, second), 22);
    assert_eq!(after_restart(&a.view(), &a.here(23), id("boot 3")).len(), 1, "started, no end, an earlier boot: not started again (RN-9)");
}

/// Old-fix property RN13: Run lineage walks visit each relevant try once in the declared order and preserve its links, without a depth cap or recursive stack growth.
#[test]
fn rn_7_the_line_of_tries_is_walked_once_each_in_the_order_of_its_links_however_long_it_is() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot 1");
    let mut latest = a.enqueue(new_work("w", effect()), 0);
    let mut made = vec![latest];
    for _ in 0..400 {
        a.claim(latest, holder, 1);
        let (next, batch) = give_back(&a.view(), &a.here(1), a.tr(latest).reference(), &holder).unwrap();
        a.apply(Ok(batch), 1);
        latest = next.expect("a given back try is followed by the next");
        made.push(latest);
    }
    let line = line_of_tries(&a.view(), latest);
    made.reverse();
    assert_eq!(line.iter().map(|tr| tr.id()).collect::<Vec<_>>(), made, "each try once, nearest first");
    assert!(line.windows(2).all(|pair| pair[0].goes_on_from() == Some(pair[1].id())), "the links are the rows' own");
    assert_eq!(line.last().map(|tr| (tr.number(), tr.goes_on_from())), Some((1, None)));
    assert_eq!(line_of_tries(&a.view(), TryId::of(&[b"no such try"])), vec![]);
}
