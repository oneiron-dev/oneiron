//! A restored home has issued rc3, but its peer has rc4 and rc5. Numbers that
//! arrive before their high water must block reuse without making a tick spin.

use crate::laboratory::model_ids::{self, LONG, NUMBER, OWED, SHORT, numbers};
use crate::laboratory::{
    Lab, OWNER, Rooting, at, copy_folder, done, done_as, encode, entity_of, frame_on, key_proof,
    open_in, stated_record,
};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate::core_body::part_a::memory::PUT_RECORD;
use core_gate::core_body::part_b::machine::{
    REDEEM, ResidenceArgs, SET_RESIDENCE, SHOW_LINK, ShowLinkArgs,
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::receive::exchange_until_quiet;
use core_gate::tick::{CoreCommit, TickBudget, land};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports};
use core_grant::Reach;
use core_machine::pairing::LinkAnswer;
use core_machine::{MachineClass, MachineId, ResidenceLevel};
use core_memory::shapes::KIND_RECORD;
use core_replica::Unit;
use core_rows::scope::Place;
use core_rows::store::{RowKey, View};
use core_secret::Keystore;
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs;
use tempfile::TempDir;

const KEPT: u64 = 8;

fn world(n: u64) -> Place {
    let purpose = Purpose::new("test.gate.fix_hold");
    Place::whole_world(Id::of(purpose, &[b"a world", &n.to_le_bytes()]))
}

fn one_world(_: u64) -> Place {
    world(0)
}

fn open(dir: &TempDir, ms: u64) -> Gate {
    open_in(dir, Rooting::Rooted, &[], &[], Ports::default(), at(ms))
}

// The peer signs nothing here. The Owner proves the call on either machine with the same home key.
fn call(
    gate: &mut Gate,
    home: Option<&Gate>,
    verb: Name,
    args: &impl Serialize,
    place: Place,
    ms: u64,
) -> CallAnswer {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let owner = home.unwrap_or(gate);
    let presented = key_proof(
        &owner.keystore,
        &owner.signing_key.unwrap(),
        gate,
        call,
        at(ms),
    );
    let input = frame_on(gate, &verb, encode(args), place);
    gate.call(
        CallReq {
            call,
            verb,
            input,
            presented,
            for_whom: None,
            place,
        },
        at(ms),
    )
}

fn pair(home: &mut Gate) -> Gate {
    let mut peer = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1001))
        .start(Start::Joining)
        .first_person("Ann")
        .open()
        .unwrap();
    let link = ShowLinkArgs {
        reach: Reach::Vault,
        answer: Some(LinkAnswer {
            owner: home.first_person().unwrap(),
            class: MachineClass::Yours,
        }),
        temporary: None,
    };
    let offer = done_as(call(home, None, SHOW_LINK, &link, vault_place(), 1100));
    let reply = peer.answer_pairing(&offer, at(1101)).unwrap();
    let machine = done_as(call(home, None, REDEEM, &reply, vault_place(), 1102));
    let residence = ResidenceArgs {
        machine,
        level: ResidenceLevel::FullCopy,
    };
    done(call(
        home,
        None,
        SET_RESIDENCE,
        &residence,
        vault_place(),
        1103,
    ));
    peer
}

fn in_step(home: &mut Gate, peer: &mut Gate, ms: u64) {
    let exchange = exchange_until_quiet(home, peer, at(ms), 8);
    for (here, there) in exchange.reports {
        assert!(here.refused.is_empty(), "{:?}", here.refused);
        assert!(there.refused.is_empty(), "{:?}", there.refused);
    }
    assert!(exchange.quiet);
}

fn record_of(ms: u64) -> (Vec<u8>, RowKey) {
    let origin = format!("a record of {ms}").into_bytes();
    let id = core_memory::record_id(&KIND_RECORD, &origin);
    (origin, core_rows::memory::record_key(id))
}

fn keep(gate: &mut Gate, owner: Option<&Gate>, place: Place, ms: u64) -> RowKey {
    let (origin, expected) = record_of(ms);
    let input = stated_record("kept", origin);
    let landed: RowKey = done_as(call(gate, owner, PUT_RECORD, &input, place, ms));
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

fn rest(home: &mut Gate, ms: u64, steps: usize) {
    for t in ms..ms + 400 {
        let before = home.seq();
        let report = home.tick(at(t), TickBudget { max_steps: steps });
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        if home.seq() == before {
            assert!(!report.more, "a tick with nothing to give asks for another");
            return;
        }
    }
    panic!("the home never comes to rest");
}

fn tick(home: &mut Gate, ms: u64) {
    let report = home.tick(at(ms), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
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
    folders: TempDir,
    that_day: TempDir,
    home: Gate,
    peer: Gate,
    kept: Vec<RowKey>,
}

fn put_back(known: Known, place: fn(u64) -> Place) -> PutBack {
    let folders = TempDir::new().unwrap();
    let mut home = open(&folders, 1000);
    let mut peer = pair(&mut home);
    home.state_this_machines_keys(at(1_200)).unwrap();
    if known == Known::ByMarkers {
        rest(&mut home, 1_210, 256);
    }
    in_step(&mut home, &mut peer, 1_650);
    let kept = (0..KEPT)
        .map(|n| keep(&mut peer, Some(&home), place(n), 1_700 + n))
        .collect();
    in_step(&mut home, &mut peer, 1_750);
    if known == Known::ByThePass {
        let markers = home.store.markers(&OWED).into_iter();
        let none = CoreCommit::new(&home, OWED, b"an old vault");
        land(&mut home, markers.fold(none, CoreCommit::clear), at(1_800)).unwrap();
    }
    give_up_to(&mut home, 3, 2_000);
    drop(home);
    let that_day = TempDir::new().unwrap();
    copy_folder(&folders.path().join("vault"), that_day.path());

    let mut home = open(&folders, 3_000);
    give_up_to(&mut home, 5, 3_100);
    in_step(&mut home, &mut peer, 3_900);
    assert_eq!(numbers(&home), numbers(&peer), "the peer took all of it");
    let f = PutBack {
        known,
        folders,
        that_day,
        home,
        peer,
        kept,
    };
    f.again()
}

fn give_up_to(home: &mut Gate, last: u64, ms: u64) {
    let mut ticks = ms..ms + 700;
    while high_water(home, "rc") < last {
        let t = ticks.next().expect("the numbers are given");
        let report = home.tick(at(t), TickBudget { max_steps: 1 });
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
}

impl PutBack {
    fn again(self) -> PutBack {
        drop(self.home);
        let store = self.folders.path().join("vault");
        fs::remove_dir_all(&store).unwrap();
        fs::create_dir(&store).unwrap();
        copy_folder(self.that_day.path(), &store);
        let home = open(&self.folders, 4_000);
        assert_eq!(
            (high_water(&home, "rc"), high_water(&self.peer, "rc")),
            (3, 5)
        );
        assert_eq!(pass_is_through(&home), self.known == Known::ByMarkers);
        PutBack { home, ..self }
    }

    fn restart(self, ms: u64) -> PutBack {
        drop(self.home);
        let home = open(&self.folders, ms);
        PutBack { home, ..self }
    }

    fn take(&mut self, part: impl Fn(Option<&RowKey>) -> bool, ms: u64) {
        let home = MachineId(self.home.machine());
        let mut plan = self.peer.outgoing(home, at(ms), None, None).unwrap();
        let mut units = Vec::new();
        while !plan.finished() {
            let next = plan.next_part(&self.peer, at(ms), 64).unwrap();
            units.extend(next.into_iter().filter(
                |unit| match core_replica::decode(unit).unwrap() {
                    Unit::Row(row) => part(Some(&row.key)),
                    _ => part(None),
                },
            ));
        }
        let report = self
            .home
            .receive(MachineId(self.peer.machine()), units, at(ms));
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

fn the_debt_waits_for_the_high_water(known: Known) {
    let mut f = put_back(known, one_world);
    let mut rows = f.waiting();
    assert_eq!(rows.len(), 3);
    let markers = if known == Known::ByMarkers { 3 } else { 0 };
    let marked = owed(&f.home);
    assert_eq!(
        rows.iter().filter(|key| marked.contains(key)).count(),
        markers
    );

    f.take(up_to_the_tokens, 5_000);
    rows.push(keep(&mut f.home, None, world(0), 5_100));
    let of_records = |gate: &Gate| {
        let mut rows = numbers(gate);
        rows.retain(|key, _| key.table != SHORT && key.key.starts_with(b"rc"));
        rows
    };
    let before = of_records(&f.home);
    let given = of_records(&f.peer);
    for word in ["rc4", "rc5"] {
        let key = RowKey::new(LONG, word);
        assert_eq!(before[&key], given[&key], "{word} came back");
    }
    assert_eq!(high_water(&f.home, "rc"), 3, "its high water did not");

    tick(&mut f.home, 5_200);
    assert_owes(&f.home, &rows, "after the tick that could give none");
    rest(&mut f.home, 5_300, 1);
    assert_owes(&f.home, &rows, "after the ticks that had nothing to do");
    let mut f = f.restart(6_000);
    tick(&mut f.home, 6_100);
    assert_owes(&f.home, &rows, "after a restart");
    assert_eq!(of_records(&f.home), before, "no number was given or lost");

    f.take(|key| is_high_water(key, "rc"), 6_200);
    tick(&mut f.home, 6_300);
    assert_eq!(numbers_of(&f.home, &rows), from(6, rows.len()));

    in_step(&mut f.home, &mut f.peer, 6_400);
    rest(&mut f.home, 6_500, 256);
    assert!(owed(&f.home).is_empty(), "every debt is paid");
    in_step(&mut f.home, &mut f.peer, 6_900);
    assert_eq!(numbers(&f.home), numbers(&f.peer));
    rows.extend(f.kept.iter().cloned());
    let all: Vec<RowKey> = BTreeSet::from_iter(rows).into_iter().collect();
    assert_eq!(numbers_of(&f.peer, &all), from(1, all.len()));
}

#[test]
fn a_marked_row_waits_for_the_high_water_and_is_numbered_past_it() {
    the_debt_waits_for_the_high_water(Known::ByMarkers);
}

#[test]
fn an_older_row_waits_for_the_high_water_and_is_numbered_past_it() {
    the_debt_waits_for_the_high_water(Known::ByThePass);
}

fn a_row_that_lacks_one_number_is_owed(known: Known, steps: usize) {
    let mut f = put_back(known, world);
    let mut rows = f.waiting();
    f.take(|key| !is_high_water(key, "rc"), 5_000);
    rows.push(keep(&mut f.home, None, world(KEPT), 5_100));
    if steps == 1 {
        rest(&mut f.home, 5_200, steps);
    } else {
        tick(&mut f.home, 5_200);
    }
    let view = f.home.store_snapshot();
    for n in 0..=KEPT {
        assert!(Gate::model_id(&view, world(n).world).is_some(), "world {n}");
        assert!(Gate::model_place(&view, world(n)).is_some(), "place {n}");
    }
    assert_owes(&f.home, &rows, "the record itself has no number");

    f.take(|key| is_high_water(key, "rc"), 6_000);
    tick(&mut f.home, 6_100);
    assert_eq!(numbers_of(&f.home, &rows), from(6, rows.len()));
    assert!(owed(&f.home).is_empty(), "every debt is paid");
    in_step(&mut f.home, &mut f.peer, 6_200);
    assert_eq!(numbers(&f.home), numbers(&f.peer));
}

#[test]
fn a_marker_stands_while_one_of_the_things_its_row_names_has_no_number() {
    a_row_that_lacks_one_number_is_owed(Known::ByMarkers, 256);
    a_row_that_lacks_one_number_is_owed(Known::ByMarkers, 1);
}

#[test]
fn the_pass_keeps_a_row_it_could_number_in_part_and_goes_on_to_the_others() {
    a_row_that_lacks_one_number_is_owed(Known::ByThePass, 256);
    a_row_that_lacks_one_number_is_owed(Known::ByThePass, 1);
}

fn a_row_is_owed_until_its_last_number(known: Known) {
    let mut f = put_back(known, world);
    let mut rows = f.waiting();
    f.take(up_to_the_tokens, 5_000);
    rows.push(keep(&mut f.home, None, world(KEPT), 5_100));
    for (ms, prefix) in [(5_200, "sp"), (5_600, "wd"), (6_000, "rc")] {
        tick(&mut f.home, ms);
        assert_owes(&f.home, &rows, prefix);
        let had = high_water(&f.home, prefix);
        f.take(|key| is_high_water(key, prefix), ms + 100);
        let came = high_water(&f.home, prefix);
        assert!(came > had, "the high water of {prefix} was missing");
        tick(&mut f.home, ms + 200);
        assert!(high_water(&f.home, prefix) > came, "{prefix} goes on");
    }
    assert_eq!(numbers_of(&f.home, &rows), from(6, rows.len()));
    let owed = owed(&f.home);
    assert!(rows.iter().all(|key| !owed.contains(key)), "it is paid");
}

#[test]
fn a_marker_goes_with_the_last_number_of_its_row() {
    a_row_is_owed_until_its_last_number(Known::ByMarkers);
}

#[test]
fn an_older_row_is_owed_until_its_last_number() {
    a_row_is_owed_until_its_last_number(Known::ByThePass);
}

#[test]
fn a_world_that_lost_its_number_holds_up_no_record_in_it() {
    let mut f = put_back(Known::ByMarkers, world);
    let lost = world(KEPT);
    let of_world = |gate: &Gate| Gate::model_id(&gate.store_snapshot(), lost.world);
    // Force the restored home to allocate a number already in use on the peer.
    let next = owed(&f.home).into_iter().next().unwrap();
    let ms = (5_000..5_100).find(|ms| record_of(*ms).1 < next).unwrap();
    keep(&mut f.home, None, lost, ms);
    rest(&mut f.home, 5_100, 256);
    assert!(of_world(&f.home).is_some());
    in_step(&mut f.home, &mut f.peer, 5_600);
    assert_eq!(of_world(&f.home), None, "it was given twice");
    let later = keep(&mut f.home, None, lost, 5_700);
    rest(&mut f.home, 5_800, 256);
    assert!(number(&f.home, &later).is_some());
}

fn every_split_ends_with_every_number(known: Known) {
    let mut f = put_back(known, one_world);
    let (there, here) = (numbers(&f.peer), numbers(&f.home));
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
        f.take(|key| key.is_none_or(of_first), 5_000);
        tick(&mut f.home, 5_100);
        f = f.restart(5_200);
        tick(&mut f.home, 5_300);
        f.take(|key| key.is_some_and(|key| !of_first(key)), 5_400);
        tick(&mut f.home, 5_500);
        assert!(numbers_of(&f.home, &f.kept).is_some(), "{split:b}");
        for key in &f.kept {
            let had = number(&f.peer, key);
            let has = number(&f.home, key);
            assert!(
                had.is_none() || has == had,
                "{split:b}: {has:?} for {had:?}"
            );
        }
        assert!(owed(&f.home).is_empty(), "{split:b}");
    }
    assert_eq!(checked, 24);
}

#[test]
fn however_the_numbers_come_back_in_two_parts_every_marked_row_has_its_own() {
    every_split_ends_with_every_number(Known::ByMarkers);
}

#[test]
fn however_the_numbers_come_back_in_two_parts_every_older_row_has_its_own() {
    every_split_ends_with_every_number(Known::ByThePass);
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
