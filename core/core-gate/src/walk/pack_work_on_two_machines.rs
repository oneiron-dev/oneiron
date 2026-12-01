//! Need G4 on two machines of one vault, walked through the entries: a piece of a pack's own work is run by ONE
//! machine. The pack and its body are those of `tick::pack_work_tests`; the two machines are the walk's own bench
//! (a second machine that holds the vault, paired through the Gate's entries).

use super::bench::*;
use super::item_04_machines::bench_b::*;
use crate::open::{Start, StoreAt};
use crate::tick::pack_work_tests::{GRIND, MillBody, flour, mill, queued, tries};
use crate::tick::TickBudget;
use crate::Gate;
use core_grant::Reach;
use core_machine::ResidenceLevel;
use core_run::{ClosedAs, EndHow};
use core_secret::Keystore;
use std::sync::Arc;

fn with_mill(a: &mut crate::open::OpenArgs) {
    a.compiled = vec![mill()];
    a.bodies = vec![Arc::new(MillBody)];
}

fn ticks(gate: &mut Gate, from: u64) {
    for n in 0..3 {
        gate.tick(at(from + n * 10), TickBudget::default());
    }
}

/// Two machines, one claims. The first machine's act enqueues the work, so it is the work's executor. The second
/// machine receives the work and its queued row and ticks: it calls nothing and makes no try. The first machine
/// runs the entry once; after the exchange both hold the one try with its end, and neither runs it again.
#[test]
fn g4_work_enqueued_on_one_machine_is_run_by_that_machine_alone() {
    let f = Folders::new();
    let mut a = opened(open_with(&f, Start::OwnersKey, at(1_000), with_mill));
    let folders = Folders::new();
    let ks = Keystore::open(&folders.keys()).expect("the joining machine's keystore");
    let mut join_args = args(StoreAt::Folder(folders.store()), ks, Start::Joining, at(2_900));
    with_mill(&mut join_args);
    let mut b = Joined { gate: opened(Gate::open(join_args)), folders };
    let answer = yours(&a);
    let m = pair_through_the_entries(&mut a, &mut b.gate, answer, Reach::Vault, 3_000);
    done(set_residence(&mut a, m, ResidenceLevel::FullCopy, 3_100));
    in_step(&mut a, &mut b.gate, 3_200);
    let me = owner(&a);
    done(call_raw(&mut a, me, "install mill", "pack.install", mill().encode(), vault_place(), at(3_300)));
    ticks(&mut a, 3_400);
    in_step(&mut a, &mut b.gate, 3_500);
    ticks(&mut b.gate, 3_600);

    done(call(&mut a, me, "order", "mill.order", &(GRIND.to_string(), "sack".to_string(), "plain".to_string()), home(), at(4_000)));
    in_step(&mut a, &mut b.gate, 4_100);
    assert_eq!(queued(&b.gate), 1, "the queued work reached the second machine with the work's row");
    ticks(&mut b.gate, 4_200);
    assert!(flour(&b.gate).is_empty(), "the second machine is not the executor: it called nothing");
    assert_eq!(tries(&b.gate, &GRIND, "sack").len(), 0, "and it made and claimed no try (a try stays on its machine)");

    ticks(&mut a, 4_300);
    assert_eq!((flour(&a).len(), queued(&a)), (1, 0), "the executor ran the entry once");
    assert_eq!(tries(&a, &GRIND, "sack"), [(1, Some(ClosedAs::Ended(EndHow::Done)))]);
    in_step(&mut a, &mut b.gate, 4_400);
    ticks(&mut b.gate, 4_500);
    ticks(&mut a, 4_600);
    assert_eq!((flour(&a).len(), flour(&b.gate).len(), queued(&b.gate)), (1, 1, 0), "one run, told to both; the queue is empty on both");
}
