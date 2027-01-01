//! A restored home has issued rc3, but its peer has rc4 and rc5. Numbers that
//! arrive before their high water must block reuse without making a tick spin.

use crate::laboratory::model_ids::{self, LONG, NUMBER, OWED, SHORT, in_step, numbers};
use crate::laboratory::{Lab, OWNER, done_as, entity_of, stated_record};
use core_base::fingerprint::{Id, Purpose};
use core_gate::Gate;
use core_gate::core_body::part_a::memory::PUT_RECORD;
use core_gate::open::vault_place;
use core_gate::tick::{CoreCommit, TickBudget, land};
use core_machine::MachineId;
use core_memory::shapes::KIND_RECORD;
use core_replica::Unit;
use core_rows::scope::Place;
use core_rows::store::{RowKey, View};
use std::collections::BTreeSet;
use tempfile::TempDir;

const KEPT: u64 = 8;

fn world(n: u64) -> Place {
    let purpose = Purpose::new("test.gate.fix_hold");
    Place::whole_world(Id::of(purpose, &[b"a world", &n.to_le_bytes()]))
}

fn one_world(_: u64) -> Place {
    world(0)
}

fn record_of(seed: u64) -> (Vec<u8>, RowKey) {
    let origin = format!("a record of {seed}").into_bytes();
    let id = core_memory::record_id(&KIND_RECORD, &origin);
    (origin, core_rows::memory::record_key(id))
}

fn keep(home: &mut Lab, peer: Option<&mut Gate>, place: Place, seed: u64) -> RowKey {
    let (origin, expected) = record_of(seed);
    let input = stated_record("kept", origin);
    let landed: RowKey = match peer {
        Some(peer) => done_as(home.call_on_peer_at(peer, OWNER, PUT_RECORD, &input, place)),
        None => home.read_at(OWNER, PUT_RECORD, &input, place),
    };
    assert_eq!(landed, expected);
    landed
}

fn number(gate: &Gate, key: &RowKey) -> Option<String> {
    let (_, id) = Gate::model_subject(&gate.tables, &KIND_RECORD, key).unwrap();
    model_ids::number(gate, id)
}

fn high_water(gate: &Gate, prefix: &str) -> u64 {
    let row = gate.store_snapshot().get(&RowKey::new(NUMBER, prefix));
    row.map_or(0, |row| row.read_in_form().unwrap())
}

fn pass_is_through(gate: &Gate) -> bool {
    let key = RowKey::new(core_gate::kinds::TABLE_LOCAL, b"numbers_of_older_rows");
    let kept = gate.store_snapshot().get(&key);
    kept.is_some_and(|row| row.field_in_form::<bool>("whole").unwrap())
}

fn owed(gate: &Gate) -> BTreeSet<RowKey> {
    model_ids::owed(gate).collect()
}

fn rest(home: &mut Lab, steps: usize) {
    for _ in 0..400 {
        let before = home.gate.seq();
        let now = home.next();
        let report = home.gate.tick(now, TickBudget { max_steps: steps });
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        if home.gate.seq() == before {
            assert!(!report.more, "a tick with nothing to give asks for another");
            return;
        }
    }
    panic!("the home never comes to rest");
}

fn tick(home: &mut Lab) {
    let report = home.tick_ok();
    assert!(!report.more, "nothing is left that a tick could do");
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Known {
    // The pass over old rows finished before these records arrived.
    ByMarkers,
    // No marker survives, as in a vault predating numbering.
    ByThePass,
}

struct PutBack {
    known: Known,
    that_day: TempDir,
    home: Lab,
    peer: Gate,
    kept: Vec<RowKey>,
}

fn put_back(known: Known, place: fn(u64) -> Place) -> PutBack {
    let (mut home, mut peer) = model_ids::home_and_computer();
    let now = home.next();
    home.gate.state_this_machines_keys(now).unwrap();
    if known == Known::ByMarkers {
        rest(&mut home, 256);
    }
    in_step(&mut home, &mut peer);
    let kept = (0..KEPT)
        .map(|n| keep(&mut home, Some(&mut peer), place(n), 1_700 + n))
        .collect();
    in_step(&mut home, &mut peer);
    if known == Known::ByThePass {
        let now = home.next();
        let markers = home.gate.store.markers(&OWED).into_iter();
        let none = CoreCommit::new(&home.gate, OWED, b"an old vault");
        land(&mut home.gate, markers.fold(none, CoreCommit::clear), now).unwrap();
    }
    give_up_to(&mut home, 3);
    let (mut home, that_day) = model_ids::save_home(home);
    give_up_to(&mut home, 5);
    in_step(&mut home, &mut peer);
    assert_eq!(
        numbers(&home.gate),
        numbers(&peer),
        "the peer took all of it"
    );
    let f = PutBack {
        known,
        that_day,
        home,
        peer,
        kept,
    };
    f.again()
}

fn give_up_to(home: &mut Lab, last: u64) {
    let mut ticks = 0..700;
    while high_water(&home.gate, "rc") < last {
        ticks.next().expect("the numbers are given");
        let now = home.next();
        let report = home.gate.tick(now, TickBudget { max_steps: 1 });
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
}

impl PutBack {
    fn again(mut self) -> PutBack {
        self.home = model_ids::restore_home(self.home, &self.that_day);
        assert_eq!(
            (
                high_water(&self.home.gate, "rc"),
                high_water(&self.peer, "rc")
            ),
            (3, 5)
        );
        assert_eq!(
            pass_is_through(&self.home.gate),
            self.known == Known::ByMarkers
        );
        self
    }

    fn take(&mut self, part: impl Fn(Option<&RowKey>) -> bool) {
        let now = self.home.next();
        let home = self.home.machine();
        let mut plan = self.peer.outgoing(home, now, None, None).unwrap();
        let mut units = Vec::new();
        while !plan.finished() {
            let next = plan.next_part(&self.peer, now, 64).unwrap();
            units.extend(next.into_iter().filter(
                |unit| match core_replica::decode(unit).unwrap() {
                    Unit::Row(row) => part(Some(&row.key)),
                    _ => part(None),
                },
            ));
        }
        let report = self
            .home
            .gate
            .receive(MachineId(self.peer.machine()), units, now);
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn waiting(&self) -> Vec<RowKey> {
        let kept = self.kept.iter();
        let none = |key: &&RowKey| number(&self.peer, key).is_none();
        kept.filter(none).cloned().collect()
    }
}

fn up_to_the_tokens(key: Option<&RowKey>) -> bool {
    key.is_none_or(|key| ![NUMBER, SHORT].contains(&key.table))
}

fn is_high_water(key: Option<&RowKey>, prefix: &str) -> bool {
    key.is_some_and(|key| *key == RowKey::new(NUMBER, prefix))
}

fn numbers_of(gate: &Gate, rows: &[RowKey]) -> Option<BTreeSet<String>> {
    let words: Option<BTreeSet<String>> = rows.iter().map(|key| number(gate, key)).collect();
    words.filter(|words| words.len() == rows.len())
}

fn from(from: usize, n: usize) -> Option<BTreeSet<String>> {
    Some((from..from + n).map(|n| format!("rc{n}")).collect())
}

fn assert_owes(gate: &Gate, rows: &[RowKey], when: &str) {
    let owed = owed(gate);
    assert!(rows.iter().all(|key| owed.contains(key)), "{when}");
    assert!(rows.iter().all(|key| number(gate, key).is_none()), "{when}");
}

#[test]
fn the_debt_waits_for_the_high_water() {
    for known in [Known::ByMarkers, Known::ByThePass] {
        let mut f = put_back(known, one_world);
        let mut rows = f.waiting();
        assert_eq!(rows.len(), 3);
        let markers = if known == Known::ByMarkers { 3 } else { 0 };
        let marked = owed(&f.home.gate);
        assert_eq!(
            rows.iter().filter(|key| marked.contains(key)).count(),
            markers
        );

        f.take(up_to_the_tokens);
        rows.push(keep(&mut f.home, None, world(0), 5_100));
        let of_records = |gate: &Gate| {
            let mut rows = numbers(gate);
            rows.retain(|key, _| key.table != SHORT && key.key.starts_with(b"rc"));
            rows
        };
        let before = of_records(&f.home.gate);
        let given = of_records(&f.peer);
        for word in ["rc4", "rc5"] {
            let key = RowKey::new(LONG, word);
            assert_eq!(before[&key], given[&key], "{word} came back");
        }
        assert_eq!(high_water(&f.home.gate, "rc"), 3, "its high water did not");

        tick(&mut f.home);
        assert_owes(&f.home.gate, &rows, "after the tick that could give none");
        rest(&mut f.home, 1);
        assert_owes(
            &f.home.gate,
            &rows,
            "after the ticks that had nothing to do",
        );
        f.home = f.home.reopen();
        tick(&mut f.home);
        assert_owes(&f.home.gate, &rows, "after a restart");
        assert_eq!(
            of_records(&f.home.gate),
            before,
            "no number was given or lost"
        );

        f.take(|key| is_high_water(key, "rc"));
        tick(&mut f.home);
        assert_eq!(numbers_of(&f.home.gate, &rows), from(6, rows.len()));

        in_step(&mut f.home, &mut f.peer);
        rest(&mut f.home, 256);
        assert!(owed(&f.home.gate).is_empty(), "every debt is paid");
        in_step(&mut f.home, &mut f.peer);
        assert_eq!(numbers(&f.home.gate), numbers(&f.peer));
        rows.extend(f.kept.iter().cloned());
        let all: Vec<RowKey> = BTreeSet::from_iter(rows).into_iter().collect();
        assert_eq!(numbers_of(&f.peer, &all), from(1, all.len()));
    }
}

#[test]
fn a_row_that_lacks_one_number_is_owed() {
    for known in [Known::ByMarkers, Known::ByThePass] {
        for steps in [256, 1] {
            let mut f = put_back(known, world);
            let mut rows = f.waiting();
            f.take(|key| !is_high_water(key, "rc"));
            rows.push(keep(&mut f.home, None, world(KEPT), 5_100));
            if steps == 1 {
                rest(&mut f.home, steps);
            } else {
                tick(&mut f.home);
            }
            let view = f.home.rows();
            for n in 0..=KEPT {
                assert!(Gate::model_id(&view, world(n).world).is_some(), "world {n}");
                assert!(Gate::model_place(&view, world(n)).is_some(), "place {n}");
            }
            assert_owes(&f.home.gate, &rows, "the record itself has no number");

            f.take(|key| is_high_water(key, "rc"));
            tick(&mut f.home);
            assert_eq!(numbers_of(&f.home.gate, &rows), from(6, rows.len()));
            assert!(owed(&f.home.gate).is_empty(), "every debt is paid");
            in_step(&mut f.home, &mut f.peer);
            assert_eq!(numbers(&f.home.gate), numbers(&f.peer));
        }
    }
}

#[test]
fn a_row_is_owed_until_its_last_number() {
    for known in [Known::ByMarkers, Known::ByThePass] {
        let mut f = put_back(known, world);
        let mut rows = f.waiting();
        f.take(up_to_the_tokens);
        rows.push(keep(&mut f.home, None, world(KEPT), 5_100));
        for prefix in ["sp", "wd", "rc"] {
            tick(&mut f.home);
            assert_owes(&f.home.gate, &rows, prefix);
            let had = high_water(&f.home.gate, prefix);
            f.take(|key| is_high_water(key, prefix));
            let came = high_water(&f.home.gate, prefix);
            assert!(came > had, "the high water of {prefix} was missing");
            tick(&mut f.home);
            assert!(high_water(&f.home.gate, prefix) > came, "{prefix} goes on");
        }
        assert_eq!(numbers_of(&f.home.gate, &rows), from(6, rows.len()));
        let owed = owed(&f.home.gate);
        assert!(rows.iter().all(|key| !owed.contains(key)), "it is paid");
    }
}

#[test]
fn a_world_that_lost_its_number_holds_up_no_record_in_it() {
    let mut f = put_back(Known::ByMarkers, world);
    let lost = world(KEPT);
    let of_world = |gate: &Gate| Gate::model_id(&gate.store_snapshot(), lost.world);
    // Force the restored home to allocate a number already in use on the peer.
    let next = owed(&f.home.gate).into_iter().next().unwrap();
    let seed = (5_000..5_100)
        .find(|seed| record_of(*seed).1 < next)
        .unwrap();
    keep(&mut f.home, None, lost, seed);
    rest(&mut f.home, 256);
    assert!(of_world(&f.home.gate).is_some());
    in_step(&mut f.home, &mut f.peer);
    assert_eq!(of_world(&f.home.gate), None, "it was given twice");
    let later = keep(&mut f.home, None, lost, 5_700);
    rest(&mut f.home, 256);
    assert!(number(&f.home.gate, &later).is_some());
}

#[test]
fn every_split_ends_with_every_number() {
    for known in [Known::ByMarkers, Known::ByThePass] {
        let mut f = put_back(known, one_world);
        let (there, here) = (numbers(&f.peer), numbers(&f.home.gate));
        let missing = there.iter().filter(|(key, row)| here.get(key) != Some(row));
        let missing: Vec<RowKey> = missing.map(|(key, _)| key.clone()).collect();
        assert_eq!(missing.len(), 5);
        let tells = [RowKey::new(LONG, "rc4"), RowKey::new(NUMBER, "rc")];
        // With neither rc4 nor the high water, the first part cannot reveal the rollback.
        // The separate model_id_exchange walk covers that collision.
        assert!(tells.iter().all(|key| missing.contains(key)));
        let mut checked = 0;
        for split in 0..1u32 << missing.len() {
            let of_first = |key: &RowKey| match missing.iter().position(|m| m == key) {
                Some(n) => split >> n & 1 == 1,
                None => true,
            };
            if !tells.iter().any(of_first) {
                continue;
            }
            checked += 1;
            f = f.again();
            f.take(|key| key.is_none_or(of_first));
            tick(&mut f.home);
            f.home = f.home.reopen();
            tick(&mut f.home);
            f.take(|key| key.is_some_and(|key| !of_first(key)));
            tick(&mut f.home);
            assert!(numbers_of(&f.home.gate, &f.kept).is_some(), "{split:b}");
            for key in &f.kept {
                let had = number(&f.peer, key);
                let has = number(&f.home.gate, key);
                assert!(
                    had.is_none() || has == had,
                    "{split:b}: {has:?} for {had:?}"
                );
            }
            assert!(owed(&f.home.gate).is_empty(), "{split:b}");
        }
        assert_eq!(checked, 24);
    }
}

#[test]
fn hard_erase_purges_model_short_and_long_mappings_without_reusing_number() {
    use core_gate::core_body::part_a::memory::ERASE;
    use core_memory::KIND_CONTACT;

    let mut lab = Lab::rooted();
    let first = lab.keep_entity(OWNER, KIND_CONTACT, "first", vault_place());
    let id = entity_of(&first).0;
    let before = lab.rows();
    assert_eq!(Gate::model_id(&before, id).as_deref(), Some("en1"));
    assert_eq!(Gate::resolve_model_id(&before, "en1"), Some(id));
    let (short, _) = before
        .scan(&SHORT, b"")
        .into_iter()
        .find(|(_, row)| row.read_in_form::<String>().unwrap() == "en1")
        .unwrap();

    lab.owner(ERASE, &first);
    lab.rest();
    let after = lab.rows();
    assert!(after.get(&first).is_none());
    assert!(after.get(&RowKey::new(LONG, "en1")).is_none());
    assert!(after.get(&RowKey::new(SHORT, short)).is_none());
    assert_eq!(Gate::resolve_model_id(&after, "en1"), None);
    assert_eq!(Gate::model_id(&after, id), None);
    assert_eq!(high_water(&lab.gate, "en"), 1);

    let second = lab.keep_entity(OWNER, KIND_CONTACT, "second", vault_place());
    let next = entity_of(&second).0;
    assert_eq!(Gate::model_id(&lab.rows(), next).as_deref(), Some("en2"));
    assert_eq!(Gate::resolve_model_id(&lab.rows(), "en2"), Some(next));
    assert_eq!(Gate::resolve_model_id(&lab.rows(), "en1"), None);
}
