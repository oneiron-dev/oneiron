//! A commit sends the other machine only the rows it changed (row m3-replica-sends-only-what-changed; its check is
//! tools/m3/replica_sends_changes.sh, which runs this test and reads its lines). Two hosts of one throwaway vault on
//! two temporary folders of one machine, joined by the path in memory and moved by their own loops (`Host::run`).
//!   stages   the vault is filled with records in stages (0, 200, 2000): at each, three commits, each with the rows
//!            the hand-over after it passed over and the time of the call and of the turn that hands it over, beside
//!            the whole vault's pass (kept callable) for the same machine;
//!   equal    after commits with the second machine away and back, two commits close together, a change of its
//!            wants and a restart of each side, the second machine holds every row the full pass would send it, and
//!            the records of the first;
//!   pruned   a feed pruned past the commit the second machine applied falls back to the whole vault, and says so.

use super::{Two, turns, write_record};
use core_gate::open::Start;
use core_gate::receive::Pass;
use core_gate::types::Times;
use core_machine::{MachineId, ResidenceLevel};
use core_replica::Unit;
use core_rows::memory::TABLE_RECORD;
use core_rows::scope::Moment;
use core_rows::store::{Row, RowKey};
use core_gate::core_body::part_b::machine::ResidenceArgs;
use host_node::outside::SharedPath;
use host_node::{Opening, Turn};
use proofs_host::owner_call;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

pub(super) fn times(two: &Two) -> Times {
    Times { recording: Moment(two.a.now()), authority: Moment(two.a.now()) }
}

/// The hand-overs of the first machine to `b` in these turns.
pub(super) fn passes_to(turns: &[Turn], b: MachineId) -> Vec<Pass> {
    turns.iter().flat_map(|turn| &turn.passes).filter(|(to, _)| *to == b).map(|(_, pass)| pass.clone()).collect()
}

/// Rounds until the first machine hands `b` nothing new: the passes it made on the way.
fn settle(two: &mut Two, rounds: usize) -> Vec<Pass> {
    let b = two.b_id();
    let mut passes = Vec::new();
    for _ in 0..rounds {
        two.a.later(10);
        let at_a = turns(&mut two.owners, 1);
        passes.extend(passes_to(&at_a, b));
        let at_b = turns(&mut two.joining, 1);
        let refused: Vec<_> = at_a.iter().chain(&at_b).flat_map(|turn| &turn.received).flat_map(|(_, report)| &report.refused).collect();
        assert!(refused.is_empty(), "nothing either machine hands the other is refused: {refused:?}");
    }
    passes
}

pub(super) fn said(passes: &[Pass]) -> String {
    let full: Vec<String> = passes.iter().filter_map(|p| if let Pass::Full { why, looked } = p { Some(format!("whole vault ({looked} rows): {why}")) } else { None }).collect();
    let changes: Vec<usize> = passes.iter().filter_map(|p| if let Pass::Changes { looked, .. } = p { Some(*looked) } else { None }).collect();
    format!("{} hand-overs of changes only (rows passed over {:?}); {}", changes.len(), changes, if full.is_empty() { "no whole-vault pass".to_string() } else { full.join("; ") })
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

/// One stage: three commits on the first machine, each handed over by the turn after it.
fn stage(two: &mut Two, records: usize, written: &mut usize) -> (usize, usize) {
    let b = two.b_id();
    while *written < records {
        two.a.later(1);
        write_record(&mut two.owners, &format!("fill record {written}"));
        *written += 1;
    }
    settle(two, 6);
    let t = Instant::now();
    let full = two.owners.gate().units_since(b, times(two), None);
    let full_ms = ms(t);
    let rows = full.pass.looked();
    let mut looked = Vec::new();
    let mut calls = Vec::new();
    let mut handed = Vec::new();
    for i in 0..3 {
        two.a.later(10);
        let t = Instant::now();
        write_record(&mut two.owners, &format!("stage {records} commit {i}"));
        let call = ms(t);
        let t = Instant::now();
        let after = turns(&mut two.owners, 1);
        let turn = ms(t);
        let passes = passes_to(&after, b);
        assert_eq!(passes.len(), 1, "the turn after the commit hands the second machine its units once: {passes:?}");
        assert!(matches!(passes[0], Pass::Changes { .. }), "stage {records}: the hand-over after a commit is the changes only: {:?}", passes[0]);
        looked.push(passes[0].looked());
        calls.push(format!("{call:.1}"));
        handed.push(format!("{turn:.1}"));
        settle(two, 3);
    }
    let most = *looked.iter().max().expect("three commits");
    println!(
        "stage {records} records: the vault holds {rows} rows; a commit passes over {looked:?} rows; a call takes {} ms and the turn that hands it over {} ms; the whole vault's pass (kept for the compare) passes over {rows} rows in {full_ms:.1} ms",
        calls.join(", "),
        handed.join(", ")
    );
    (most, rows)
}

/// The second machine holds every row, catalogue row, mark and act the first machine's whole pass would send it now,
/// each as sent, and every record of the first machine. Gives the number of units compared.
pub(super) fn b_equals_the_full_pass(two: Two) -> usize {
    let b = two.b_id();
    let units: Vec<Unit> = two.owners.gate().units_for(b, times(&two)).iter().map(|bytes| core_replica::decode(bytes).expect("a unit decodes")).collect();
    let (owners, joining) = (two.owners, two.joining);
    owners.close();
    joining.close();
    let rows_a: BTreeMap<RowKey, Row> = two.a.stored_rows().into_iter().collect();
    let rows_b: BTreeMap<RowKey, Row> = two.b.stored_rows().into_iter().collect();
    let acts_b: BTreeSet<_> = rows_b.iter().filter(|(k, _)| k.table == core_vault::log::TABLE_ACT).filter_map(|(_, row)| core_vault::log::read_act(row)).map(|a| a.id()).collect();
    let mut compared = 0;
    for unit in &units {
        compared += 1;
        match unit {
            Unit::Row(c) => {
                assert_eq!(rows_b.get(&c.key), Some(&c.row), "the second machine holds the row {:?} as the full pass sends it", c.key);
                for (key, row) in &c.with {
                    if key.table == core_rows::memory::TABLE_HOLDERS {
                        assert_eq!(rows_b.get(key).map(|r| &r.body), Some(&row.body), "the second machine holds the holders list {key:?} as sent");
                    }
                }
            }
            Unit::Catalogue(c) => assert_eq!(rows_b.get(&c.key), Some(&c.row), "the catalogue row {:?}", c.key),
            Unit::DeleteMark(m) | Unit::EraseMark(m) => assert!(rows_b.contains_key(&m.key), "the mark {:?}", m.key),
            Unit::Act(a) => assert!(acts_b.contains(&a.id()), "the act {:?}", a.id()),
        }
    }
    let records_a: Vec<_> = rows_a.iter().filter(|(k, _)| k.table == TABLE_RECORD).collect();
    let records_b: Vec<_> = rows_b.iter().filter(|(k, _)| k.table == TABLE_RECORD).collect();
    assert_eq!(records_a, records_b, "the second machine holds the records of the first, each as it is there");
    assert!(!records_a.is_empty());
    compared
}

fn set_level(two: &mut Two, level: ResidenceLevel) {
    let args = ResidenceArgs { machine: two.b_id(), level };
    owner_call(&mut two.owners, &format!("b's level {level:?} at {}", two.a.now()), "machine.set_residence", &args);
}

#[test]
fn a_commit_sends_the_other_machine_only_the_rows_it_changed() {
    let stages: Vec<usize> = std::env::var("M3_STAGES").ok().map(|s| s.split(',').filter_map(|n| n.trim().parse().ok()).collect()).unwrap_or(vec![0, 200, 2000]);
    let mut two = Two::paired(|opening| opening);
    two.rounds(4);
    two.give_b_a_full_copy();
    let first = settle(&mut two, 4);
    println!("full copy for the second machine: {}", said(&first));
    assert!(first.iter().any(|p| matches!(p, Pass::Full { why, .. } if why.contains("wants changed"))), "the change of its level is a whole pass: {first:?}");

    let mut written = 0;
    let mut seen = Vec::new();
    for records in &stages {
        seen.push(stage(&mut two, *records, &mut written));
    }
    let (first_most, _) = seen[0];
    let (last_most, last_rows) = *seen.last().expect("a stage");
    assert!(last_most <= first_most + 8, "the rows a commit passes over do not grow with the vault: {seen:?}");
    assert!(last_most * 10 < last_rows || stages.last() == Some(&0), "a commit passes over far fewer rows than the vault holds: {seen:?}");
    println!("stages: rows passed over per commit (most of three) {:?} against the vault's rows {:?}", seen.iter().map(|s| s.0).collect::<Vec<_>>(), seen.iter().map(|s| s.1).collect::<Vec<_>>());

    // Away and back.
    two.line.wire().down = true;
    for i in 0..4 {
        two.a.later(10);
        write_record(&mut two.owners, &format!("written while the second machine was away {i}"));
        turns(&mut two.owners, 1);
    }
    two.line.wire().down = false;
    two.a.later(61_000);
    let back = settle(&mut two, 5);
    println!("away and back: {}", said(&back));
    assert!(back.iter().all(|p| matches!(p, Pass::Changes { .. })), "a peer away and back is handed what changed: {back:?}");

    // Two commits close together: the second before the second machine's word for the first is in.
    two.a.later(10);
    write_record(&mut two.owners, "close together 1");
    let mut close = passes_to(&turns(&mut two.owners, 1), two.b_id());
    two.a.later(1);
    write_record(&mut two.owners, "close together 2");
    close.extend(passes_to(&turns(&mut two.owners, 1), two.b_id()));
    close.extend(settle(&mut two, 4));
    println!("two commits close together: {}", said(&close));
    assert!(close.iter().all(|p| matches!(p, Pass::Changes { .. })));

    // Its wants change: a shallow copy is not sent records; back at a full copy, it is passed over in full once.
    set_level(&mut two, ResidenceLevel::Shallow);
    for i in 0..3 {
        two.a.later(10);
        write_record(&mut two.owners, &format!("written while the second machine was shallow {i}"));
    }
    let shallow = settle(&mut two, 4);
    set_level(&mut two, ResidenceLevel::FullCopy);
    let full_again = settle(&mut two, 4);
    println!("wants changed (shallow, then a full copy again): {}; {}", said(&shallow), said(&full_again));
    assert!(full_again.iter().any(|p| matches!(p, Pass::Full { why, .. } if why.contains("wants changed"))), "{full_again:?}");

    // A restart of the first machine: a peer new to this open is passed over in full once, then changes only.
    let path = SharedPath::new(two.line.clone());
    two.owners.close();
    two.owners = proofs_host::open(Opening { path: path.clone(), ..two.a.opening() });
    two.owners.meet(two.b_id());
    two.a.later(10);
    write_record(&mut two.owners, "written after the first machine opened again");
    let restart_a = settle(&mut two, 5);
    println!("a restart of the first machine: {}", said(&restart_a));
    assert!(matches!(restart_a.first(), Some(Pass::Full { why, .. }) if why.contains("new to this open")), "{restart_a:?}");
    assert!(restart_a.iter().skip(1).all(|p| matches!(p, Pass::Changes { .. })), "{restart_a:?}");

    // A restart of the second machine: it holds what it applied; changes only.
    two.joining.close();
    two.joining = proofs_host::open(Opening { path, start: Start::Joining, ..two.b.opening() });
    two.a.later(10);
    write_record(&mut two.owners, "written after the second machine opened again");
    let restart_b = settle(&mut two, 5);
    println!("a restart of the second machine: {}", said(&restart_b));
    assert!(restart_b.iter().all(|p| matches!(p, Pass::Changes { .. })), "{restart_b:?}");

    // The feed pruned past the commit the second machine applied: away for longer than the feed is kept.
    two.line.wire().down = true;
    two.a.later(10);
    write_record(&mut two.owners, "written before the feed was pruned past the second machine");
    let unapplied = two.owners.gate().seq();
    turns(&mut two.owners, 1);
    two.a.later(8 * 24 * 60 * 60 * 1000);
    // The feed's other readers read it a page a tick: it is pruned once they are past that commit too.
    let mut ticks = 0;
    while two.owners.gate().feed_pruned_through() < unapplied && ticks < 2_000 {
        two.a.later(1_000);
        turns(&mut two.owners, 1);
        ticks += 1;
    }
    assert!(two.owners.gate().feed_pruned_through() >= unapplied, "the feed is pruned past a commit the second machine never applied");
    two.line.wire().down = false;
    two.a.later(61_000);
    let pruned = settle(&mut two, 5);
    println!("pruned: {}", said(&pruned));
    assert!(pruned.iter().any(|p| matches!(p, Pass::Full { why, .. } if why.contains("feed no longer keeps"))), "a feed pruned past the peer falls back to the whole vault: {pruned:?}");
    println!("pruned: the feed was pruned past the commit the second machine applied (through {}, after {ticks} more turns): the whole vault was passed over, and it said so", unapplied);

    let compared = b_equals_the_full_pass(two);
    println!("equal: the second machine holds all {compared} units the full pass sends it, and every record of the first machine");
}
