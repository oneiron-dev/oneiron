use crate::Gate;
use crate::g1::{at, call, done, quiet_tick, with_packs};
use crate::laboratory::{declared, hears, pack_of, table, world, writes};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::{Answer, HeardChanges};
use core_rows::store::{Batch, Draft, RowKey, View};
use std::sync::Arc;

mod mend;

const EAR: Name = Name::new("ear");
const NOTE: Name = Name::new("ear.note");
const LOG: Name = Name::new("ear.log");
const WRITE: Name = Name::new("ear.write");
const DESK: Name = Name::new("desk");
const SLIP: Name = Name::new("desk.slip");
const FILE: Name = Name::new("desk.file");

fn installed(dir: &tempfile::TempDir) -> Gate {
    let mut desk = declared(DESK, &[]);
    desk.kinds.push(table(&SLIP));
    desk.verbs.push(writes(&DESK, &FILE));
    let desk = pack_of(desk, |run| {
        let text: String = run.args();
        Ok(run.put(&SLIP, &text))
    });

    let mut ear = hears(EAR, &[NOTE, SLIP]);
    ear.kinds = vec![table(&NOTE), table(&LOG)];
    ear.verbs.push(writes(&EAR, &WRITE));
    let ear = pack_of(ear, |run| {
        let row = if *run.verb == WRITE {
            let text: String = run.args();
            let key = RowKey::new(NOTE, text.as_bytes().to_vec());
            Draft::of(key, NOTE, run.cx.place, &text)
        } else {
            let changes = HeardChanges::read(run.input)?.changes;
            let mut lines = Vec::new();
            for change in changes {
                let state = if run.view.get(&change.key).is_some() {
                    "readable"
                } else {
                    "gone"
                };
                let key = String::from_utf8(change.key.key).unwrap();
                lines.push(format!("{:?} {} {key} {state}", change.how, change.kind));
            }
            let index = run.view.scan(&LOG, b"").len();
            let key = RowKey::new(LOG, index.to_be_bytes().to_vec());
            Draft::of(key, LOG, run.cx.place, &lines)
        };
        Ok(Answer {
            batch: Batch::new().put(row),
            ..Answer::default()
        })
    });
    let mut gate = with_packs(dir, &[desk, ear]);
    quiet_tick(&mut gate, 1_160);
    assert!(log(&gate).is_empty());
    gate
}

fn note(gate: &mut Gate, verb: &Name, text: &str, ms: u64) {
    done(call(gate, text, verb.as_str(), &text, world("ear"), at(ms)));
}

fn log(gate: &Gate) -> Vec<Vec<String>> {
    gate.store
        .snapshot()
        .scan(&LOG, b"")
        .into_iter()
        .map(|(_, row)| row.read().unwrap())
        .collect()
}

#[test]
fn a_row_the_pack_may_not_read_is_not_told() {
    let dir = tempfile::tempdir().unwrap();
    let mut gate = installed(&dir);
    note(&mut gate, &FILE, "hidden from ear", 2_000);
    assert_eq!(gate.store.snapshot().scan(&SLIP, b"").len(), 1);
    quiet_tick(&mut gate, 2_100);
    quiet_tick(&mut gate, 2_200);
    assert!(log(&gate).is_empty());
    note(&mut gate, &WRITE, "visible", 2_300);
    quiet_tick(&mut gate, 2_400);
    assert_eq!(log(&gate), [vec!["Written ear.note visible readable"]]);
}

#[test]
fn two_changes_heard_at_one_moment_are_both_told() {
    let dir = tempfile::tempdir().unwrap();
    let mut gate = installed(&dir);
    for text in ["one", "two"] {
        note(&mut gate, &WRITE, text, 2_000);
        quiet_tick(&mut gate, 2_000);
    }
    quiet_tick(&mut gate, 2_001);
    assert_eq!(
        log(&gate),
        ["one", "two"].map(|text| vec![format!("Written ear.note {text} readable")])
    );
}

// Loss: a change heard on the home waits for the end of a hand-over, though only a machine that arms nothing rests.
#[test]
fn the_home_arms_what_hears_beside_a_hand_over_as_well() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    gate.slice_what_is_due(Some(std::time::Duration::from_secs(5)));
    for (n, text) in ["one", "two"].into_iter().enumerate() {
        let ms = 2_000 + 100 * n as u64;
        note(&mut gate, &WRITE, text, ms);
        quiet_tick(&mut gate, ms + 10);
    }
    assert_eq!(
        log(&gate),
        ["one", "two"].map(|text| vec![format!("Written ear.note {text} readable")])
    );
}

/// Another machine is in the vault and is its home.
fn another_is_the_home(gate: &mut Gate) {
    let machines = &mut Arc::make_mut(&mut gate.folded).machine;
    let this = machines
        .first_machine()
        .expect("this machine made the vault");
    let mut other = machines.record(&this).expect("and is in it").clone();
    other.id = core_machine::MachineId(Id::of(
        Purpose::new("test.gate.hear"),
        &[b"another machine"],
    ));
    let home = other.id;
    machines.admit(other);
    machines.set_home(home);
}

// Loss: a machine that is not the home writes a commit for each pack that hears between every two lots, or keeps its
// cursors back for good.
#[test]
fn a_machine_that_is_not_the_home_rests_its_cursors_beside_a_hand_over() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    another_is_the_home(&mut gate);
    let place = |gate: &Gate| {
        gate.store
            .cursor(b"gate.hears.ear")
            .expect("ear has a place")
            .through
    };
    let slip = |gate: &mut Gate, ms: u64| {
        note(gate, &FILE, &format!("a slip {ms}"), ms);
    };
    let ran = std::time::Instant::now();
    quiet_tick(&mut gate, 1_900);
    let before = place(&gate);
    slip(&mut gate, 2_000);
    gate.slice_what_is_due(Some(std::time::Duration::from_secs(5)));
    quiet_tick(&mut gate, 2_010);
    // On a box too busy for the three steps above the rest is over by now.
    if ran.elapsed() < std::time::Duration::from_millis(250) {
        assert_eq!(place(&gate), before, "the cursor rests");
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
    quiet_tick(&mut gate, 2_020);
    let rested = place(&gate);
    assert!(
        rested > before,
        "and moves after its rest, the hand-over still under way"
    );
    slip(&mut gate, 2_030);
    gate.slice_what_is_due(None);
    quiet_tick(&mut gate, 2_040);
    assert!(
        place(&gate) > rested,
        "and at once when the hand-over is over"
    );
}

// Loss: a long feed that came in one hand-over is passed in a commit for each short page.
#[test]
fn a_machine_that_is_not_the_home_passes_a_long_feed_in_few_commits() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let passed = |gate: &mut Gate, ms: u64| {
        let from = gate.seq();
        quiet_tick(gate, ms);
        (
            gate.seq() - from,
            gate.store
                .cursor(b"gate.hears.ear")
                .expect("ear has a place")
                .through,
        )
    };
    quiet_tick(&mut gate, 1_900);
    another_is_the_home(&mut gate);
    for n in 0..300 {
        let ms = 2_000 + n;
        note(&mut gate, &FILE, &format!("a slip {ms}"), ms);
    }
    let newest = gate.seq();
    let (commits, place) = passed(&mut gate, 3_000);
    assert!(
        place >= newest,
        "the whole feed is passed: {place} of {newest}"
    );
    assert!(commits <= 6, "{commits} commits");
}
