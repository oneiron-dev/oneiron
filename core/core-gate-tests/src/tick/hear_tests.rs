use crate::Gate;
use crate::g1::{at, call, done, quiet_tick, with_packs};
use crate::laboratory::{declared, hears, pack_of, table, world, writes};
use core_base::register::Name;
use core_pack_api::{Answer, HeardChanges};
use core_rows::store::{Batch, Draft, RowKey, View};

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
