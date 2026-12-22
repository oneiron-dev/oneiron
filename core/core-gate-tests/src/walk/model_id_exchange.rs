//! The short numbers a model writes in place of full ids, on two machines of one vault (row
//! home-issues-vault-ids-at-tick): the machine that made the vault gives each number at its tick, the rows it stands
//! in travel as any row does, and no other machine gives one, whatever it holds, until the home is handed to it.
//!
//! Both Gates are of this process, set up through the Gate's entries (`bench_b`). A test of what a peer may not do
//! hands the Gate the rows such a peer would send.

use super::bench::*;
use super::hand_over_under_the_policy::{compared, hand_over};
use super::item_04_machines::bench_b::*;
use super::readers_on_two_machines::{held_contact, put_held, three_terms};
use crate::Gate;
use crate::core_body::part_a::memory::PutRecordInput;
use crate::core_body::part_b::replica::OpenedByThisMachine;
use crate::open::Start;
use crate::receive::exchange;
use crate::tick::{CoreCommit, TickBudget, land};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_grant::Reach;
use core_machine::{MachineId, ResidenceLevel};
use core_replica::copies::rows::handovers;
use core_replica::copies::{HomeState, KeyCustody, RestoreFacts, SavedImage, adopt};
use core_replica::{CarriedRow, Unit};
use core_rows::scope::Moment;
use core_rows::store::{KindDecl, Row, RowKey, View};
use core_secret::KeyHandle;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::num::NonZeroU64;
use std::path::Path;

const NUMBER: Name = Name::new("gate.model_number");
const LONG: Name = Name::new("gate.model_long");
const SHORT: Name = Name::new("gate.model_short");
/// The work a commit owes for the rows it puts.
const OWED: Name = Name::new("gate.model_ids");

/// The number `id` has on this machine. The same snapshot resolves it back.
fn number(gate: &Gate, id: Id) -> Option<String> {
    let view = gate.store_snapshot();
    let word = Gate::model_id(&view, id)?;
    assert_eq!(Gate::resolve_model_id(&view, &word), Some(id), "{word}");
    Some(word)
}

/// True for `prefix` and a positive number in plain ASCII decimal.
fn is_canonical(word: &str, prefix: &str) -> bool {
    let number = word.strip_prefix(prefix).unwrap_or_default();
    number.bytes().all(|b| b.is_ascii_digit()) && !number.is_empty() && !number.starts_with('0')
}

/// The thing the row at `key` is.
fn thing(gate: &Gate, key: &RowKey) -> Id {
    let row = gate.store_snapshot().get(key).expect("the row is here");
    let subject = Gate::model_subject(&row.kind, key);
    subject.expect("a thing a model cites").1
}

/// The row of `table` at `key` on this machine.
fn row_at(gate: &Gate, table: Name, key: &str) -> Row {
    let row = gate.store_snapshot().get(&RowKey::new(table, key));
    row.expect("the row is here")
}

/// The rows of the numbers on this machine, byte by byte.
fn rows_of_numbers(gate: &Gate) -> BTreeMap<RowKey, Vec<u8>> {
    let view = gate.store_snapshot();
    let rows = [NUMBER, LONG, SHORT].into_iter().flat_map(|table| {
        let rows = view.scan(&table, b"").into_iter();
        rows.map(move |(key, row)| (RowKey::new(table.clone(), key), row.to_stored()))
    });
    rows.collect()
}

/// Every thing and every whole place a stored row of this machine is or stands at has its number, and the numbers of
/// each prefix run from 1 to its high water, each naming one thing.
fn assert_numbered_once(gate: &Gate) {
    let view = gate.store_snapshot();
    for (key, row) in view.raw_rows() {
        if let Some((prefix, id)) = Gate::model_subject(&row.kind, key) {
            let word = number(gate, id).unwrap_or_else(|| panic!("{key:?} has no number"));
            assert!(is_canonical(&word, prefix), "{word} for {prefix}");
        }
    }
    let mut given = 0;
    for (prefix, row) in view.scan(&NUMBER, b"") {
        let prefix = String::from_utf8(prefix).expect("a prefix");
        let high: NonZeroU64 = row.read_in_form().expect("a high water");
        for n in 1..=high.get() {
            let word = format!("{prefix}{n}");
            let thing = Gate::resolve_model_id(&view, &word).is_some();
            let place = Gate::resolve_model_place(&view, &word).is_some();
            assert!(thing != place, "{word} names one thing or one place");
        }
        given += high.get() as usize;
    }
    assert_eq!(view.scan(&LONG, b"").len(), given, "no number was skipped");
    assert_eq!(
        view.scan(&SHORT, b"").len(),
        given,
        "nothing has two numbers"
    );
}

/// Ticks a machine until it rests, as a host does.
fn rest(gate: &mut Gate, from: u64, budget: TickBudget) {
    for t in from..from + 400 {
        let report = gate.tick(at(t), budget);
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        if !report.more && !gate.owes_work() {
            return;
        }
    }
    panic!("the machine never comes to rest");
}

fn steps(max_steps: usize) -> TickBudget {
    TickBudget { max_steps }
}

/// The record `keep_record` keeps on A at `t`, kept on the peer by the Owner's own key.
fn keep_on_peer(a: &Gate, b: &mut Gate, text: &str, t: u64) -> RowKey {
    let origin = format!("walk record {t}").into_bytes();
    let input = PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: BTreeMap::new(),
        source: core_rows::memory::Source::UserStated,
        level: core_rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.clone(),
    };
    let key = a.signing_key.expect("the Owner's key is A's");
    let (name, verb) = (format!("peer record {t}"), "memory.put_record");
    done(call_signed(
        b,
        &a.keystore,
        &key,
        &name,
        verb,
        &input,
        home(),
        at(t),
    ));
    core_rows::memory::record_key(core_memory::record_id(
        &core_memory::shapes::KIND_RECORD,
        &origin,
    ))
}

/// What must hold: the founding person gets a `pr` number at the home's tick, and it is read back. A record written on
/// the peer keeps its full id through the peer's ticks and through the exchange; the home's tick numbers it; when that
/// has travelled back, both machines read the same number for it.
#[test]
fn the_home_gives_the_number_at_its_tick_and_the_peer_has_it_after_the_exchange() {
    let f = Folders::new();
    let (mut a, mut b, _) = two_machines_in_step(&f);
    let ann = first_person(&a).0;
    assert_eq!(number(&a, ann), None, "nobody ticked yet");
    rest(&mut a, 4_000, TickBudget::default());
    let word = number(&a, ann).expect("the founding person has a number");
    assert!(is_canonical(&word, "pr"), "{word}");
    assert_eq!(number(&b.gate, ann), None, "it has not travelled yet");

    let key = keep_on_peer(&a, &mut b.gate, "written on the peer", 4_100);
    let id = thing(&b.gate, &key);
    rest(&mut b.gate, 4_200, TickBudget::default());
    assert_eq!(number(&b.gate, id), None, "the peer gives no number");
    in_step(&mut a, &mut b.gate, 4_300);
    assert_eq!(number(&b.gate, ann), Some(word), "the person's number came");
    assert_eq!(number(&a, id), None, "an exchange gives none");
    rest(&mut a, 4_400, TickBudget::default());
    let given = number(&a, id).expect("the home gave it at its tick");
    assert!(is_canonical(&given, "rc"), "{given}");
    assert_eq!(number(&b.gate, id), None, "it has not come back yet");
    in_step(&mut a, &mut b.gate, 4_500);
    assert_eq!(number(&b.gate, id), Some(given), "the same number on both");
    assert_eq!(rows_of_numbers(&a), rows_of_numbers(&b.gate));
    assert_numbered_once(&a);
}

/// Puts made on both machines at the same moments, some of them of the same record, and puts between ticks too short
/// to number them all: each record has one number in the end, none is skipped, and both machines read the same ones.
#[test]
fn puts_on_both_machines_and_between_short_ticks_get_one_number_each() {
    let f = Folders::new();
    let (mut a, mut b, _) = two_machines_in_step(&f);
    let mut kept = BTreeSet::new();
    for t in [4_000, 4_020, 4_040] {
        kept.insert(keep_record(&mut a, "kept on both", t));
        kept.insert(keep_on_peer(&a, &mut b.gate, "kept on both", t));
        kept.insert(keep_on_peer(&a, &mut b.gate, "kept on the peer", t + 1));
        a.tick(at(t + 2), steps(2));
        exchange(&mut a, &mut b.gate, at(t + 3));
        kept.insert(keep_record(&mut a, "kept on the home", t + 4));
        a.tick(at(t + 5), steps(3));
    }
    assert_eq!(
        kept.len(),
        9,
        "the record kept on both machines is one record"
    );
    in_step(&mut a, &mut b.gate, 4_100);
    rest(&mut a, 4_200, steps(3));
    in_step(&mut a, &mut b.gate, 4_800);
    assert_numbered_once(&a);
    let on = |gate: &Gate| -> BTreeSet<String> {
        let words = kept.iter().map(|key| number(gate, thing(gate, key)));
        words.map(|word| word.expect("numbered")).collect()
    };
    assert_eq!(on(&a).len(), kept.len(), "each has its own");
    assert_eq!(on(&a), on(&b.gate));
    assert_eq!(rows_of_numbers(&a), rows_of_numbers(&b.gate));
}

/// The same work again changes nothing: a tick with nothing new commits nothing, and units a peer has taken already,
/// or units of an older state, leave its numbers and high waters as they are.
#[test]
fn a_second_tick_and_units_sent_again_change_no_number() {
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_in_step(&f);
    let here = MachineId(a.machine);
    rest(&mut a, 4_000, TickBudget::default());
    let older = a.units_for(m, at(4_100));
    b.gate.receive(here, older.clone(), at(4_110));
    keep_record(&mut a, "after the first units", 4_200);
    rest(&mut a, 4_210, TickBudget::default());
    in_step(&mut a, &mut b.gate, 4_300);
    let numbers = rows_of_numbers(&a);
    assert_eq!(rows_of_numbers(&b.gate), numbers);

    let again = b.gate.receive(here, older, at(4_400));
    assert_eq!(
        (again.taken, again.refused.len()),
        (0, 0),
        "an older state is nothing new"
    );
    let same = b.gate.receive(here, a.units_for(m, at(4_500)), at(4_510));
    assert_eq!((same.taken, same.refused.len()), (0, 0));
    assert_eq!(rows_of_numbers(&b.gate), numbers);

    rest(&mut a, 4_600, TickBudget::default());
    let commits = a.store_snapshot().seq();
    let report = a.tick(at(4_700), TickBudget::default());
    assert_eq!((report.more, report.drained), (false, 0));
    assert_eq!(
        a.store_snapshot().seq(),
        commits,
        "a tick with nothing new commits nothing"
    );
    assert_eq!(rows_of_numbers(&a), numbers);
}

/// The markers of the numbers taken away, as in a vault that was written before there were any.
fn as_an_old_vault(gate: &mut Gate, t: u64) {
    let clear = CoreCommit::new(gate, OWED, b"an old vault");
    let owed = gate.store.markers(&OWED);
    assert!(!owed.is_empty(), "the vault owes numbers");
    let clear = owed.into_iter().fold(clear, CoreCommit::clear);
    land(gate, clear, at(t)).unwrap_or_else(|r| panic!("the markers are cleared: {r}"));
    assert!(rows_of_numbers(gate).is_empty(), "no number was given yet");
}

/// An old vault, whose rows no marker names, is numbered by one pass. The pass goes on where it was when the process
/// ends in the middle of it, gives no number twice, and does not begin again once it is through.
#[test]
fn an_old_vault_is_numbered_by_one_pass_that_a_restart_does_not_begin_again() {
    let f = Folders::new();
    let mut a = start_a(&f);
    let kept: Vec<RowKey> = (0..6)
        .map(|n| keep_record(&mut a, "kept long ago", 2_000 + n))
        .collect();
    as_an_old_vault(&mut a, 2_100);
    let mut t = 3_000;
    let mut had = 0;
    let mut more = true;
    while more {
        assert!(t < 9_000, "the pass comes to its end");
        more = a.tick(at(t), steps(5)).more;
        let has = rows_of_numbers(&a);
        assert!(has.len() >= had, "no number is taken back");
        had = has.len();
        drop(a);
        a = opened(open_in(&f, Start::OwnersKey, at(t + 10)));
        assert_eq!(
            rows_of_numbers(&a),
            has,
            "what was given stands after the restart"
        );
        t += 100;
    }
    assert!(t > 3_300, "it took more than one process");
    assert!(kept.iter().all(|key| number(&a, thing(&a, key)).is_some()));
    assert_numbered_once(&a);

    // The pass is through: a row kept now is numbered by its marker, and nothing is looked through again.
    let commits = a.store_snapshot().seq();
    a.tick(at(9_000), TickBudget::default());
    a.tick(at(9_001), TickBudget::default());
    assert!(
        a.store_snapshot().seq() <= commits + 1,
        "a vault at rest is left alone"
    );
    let key = keep_record(&mut a, "kept today", 9_100);
    rest(&mut a, 9_200, TickBudget::default());
    assert!(number(&a, thing(&a, &key)).is_some());
    assert_numbered_once(&a);
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("the folder of the copy");
    for entry in fs::read_dir(from).expect("a folder of the store") {
        let entry = entry.expect("an entry of the store");
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        if from.is_dir() {
            copy_folder(&from, &to);
        } else {
            fs::copy(from, to).expect("a file of the store is copied");
        }
    }
}

/// A store folder as it stood once, to put back later. The machine and its keys stay what they are.
struct OlderState(Folders);

impl OlderState {
    fn of(f: &Folders) -> OlderState {
        let kept = Folders::new();
        copy_folder(&f.store(), &kept.store());
        OlderState(kept)
    }

    fn put_back(&self, f: &Folders, t: u64) -> Gate {
        fs::remove_dir_all(f.store()).expect("the store is taken away");
        copy_folder(&self.0.store(), &f.store());
        opened(open_in(f, Start::OwnersKey, at(t)))
    }
}

/// The home gives a number and the peer takes it; then the home's store is put back to the state before. Gives the
/// home, the peer, the record and the number it had.
fn a_home_put_back(f: &Folders) -> (Gate, Joined, Id, String) {
    let (mut a, mut b, _) = two_machines_in_step(f);
    a.state_this_machines_keys(at(3_900))
        .unwrap_or_else(|r| panic!("A states its keys: {r}"));
    rest(&mut a, 4_000, TickBudget::default());
    in_step(&mut a, &mut b.gate, 4_100);
    drop(a);
    let older = OlderState::of(f);
    let mut a = opened(open_in(f, Start::OwnersKey, at(4_200)));
    let key = keep_record(&mut a, "kept after the older state", 4_300);
    let id = thing(&a, &key);
    rest(&mut a, 4_400, TickBudget::default());
    in_step(&mut a, &mut b.gate, 4_500);
    let given = number(&a, id).expect("the home gave it");
    drop(a);
    let a = older.put_back(f, 5_000);
    assert_eq!(number(&a, id), None, "the older state knows nothing of it");
    (a, b, id, given)
}

/// A home whose store was put back takes its own numbers back from the peer, by its own signature on them, and goes on
/// above them.
#[test]
fn a_home_put_back_to_an_older_state_takes_its_numbers_back_from_the_peer() {
    let f = Folders::new();
    let (mut a, mut b, id, given) = a_home_put_back(&f);
    let numbers = rows_of_numbers(&b.gate);
    in_step(&mut a, &mut b.gate, 5_100);
    assert_eq!(rows_of_numbers(&a), numbers, "all of them came back");
    let next = keep_record(&mut a, "kept after the store was put back", 5_200);
    rest(&mut a, 5_300, TickBudget::default());
    in_step(&mut a, &mut b.gate, 5_400);
    assert_eq!(number(&a, id), Some(given), "it stands");
    assert!(number(&a, thing(&a, &next)).is_some());
    assert_numbered_once(&a);
    assert_eq!(rows_of_numbers(&a), rows_of_numbers(&b.gate));
}

/// Put back, and ticked before it meets the peer, the home gives the same number a second time, to another record. When
/// they meet the number names on both machines what it named first; the other record is read by its full id on both;
/// the next number is a new one, and the copies are equal, so the home can still be handed over.
#[test]
fn a_number_given_twice_by_a_home_put_back_names_on_both_what_it_named_first() {
    let f = Folders::new();
    let (mut a, mut b, id, given) = a_home_put_back(&f);
    let second = keep_record(&mut a, "kept before the two meet", 5_100);
    let other = thing(&a, &second);
    rest(&mut a, 5_200, TickBudget::default());
    assert_eq!(
        number(&a, other).as_ref(),
        Some(&given),
        "the home cannot know yet"
    );
    in_step(&mut a, &mut b.gate, 5_300);
    let next = keep_record(&mut a, "kept after they met", 5_400);
    rest(&mut a, 5_500, TickBudget::default());
    in_step(&mut a, &mut b.gate, 5_600);
    for gate in [&a, &b.gate] {
        assert_eq!(
            number(gate, id).as_ref(),
            Some(&given),
            "what it named first"
        );
        assert_eq!(number(gate, other), None, "read by its full id");
        assert!(number(gate, thing(gate, &next)).is_some_and(|word| word != given));
    }
    assert_eq!(rows_of_numbers(&a), rows_of_numbers(&b.gate));
    let point = a.home_point(at(5_700));
    assert!(
        b.gate.compare_with_home(&point).is_ok(),
        "the copies are equal"
    );
}

/// `row`, as the unit that carries it to another machine.
fn unit(key: &RowKey, row: &Row) -> Vec<u8> {
    let rule = core_replica::MergeRule::LaterStamp;
    core_replica::encode(&Unit::Row(CarriedRow::new(
        key.clone(),
        row.clone(),
        rule,
        Vec::new(),
    )))
}

/// A number a peer gave by itself counts nowhere, though it is a whole pair with a high water; nor does one it sends
/// under the home's name. The home gives its own, and the peer's gives way to it.
#[test]
fn a_number_the_home_did_not_give_counts_nowhere() {
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_in_step(&f);
    rest(&mut a, 4_000, TickBudget::default());
    in_step(&mut a, &mut b.gate, 4_100);
    let key = keep_on_peer(&a, &mut b.gate, "kept on the peer", 4_200);
    let id = thing(&b.gate, &key);
    let own = Gate::number_subject(&b.gate.store_snapshot(), "rc", id, home());
    let own = CoreCommit::new(&b.gate, OWED, b"by itself").batch(own.expect("a whole numbering"));
    land(&mut b.gate, own, at(4_210)).unwrap_or_else(|r| panic!("the peer's store takes it: {r}"));
    let by_the_peer = number(&b.gate, id).expect("a pair stands on the peer");

    // Meanwhile the home gives the same number to a record of its own.
    let other = keep_record(&mut a, "kept on the home", 4_300);
    rest(&mut a, 4_310, TickBudget::default());
    let numbers = rows_of_numbers(&a);
    assert_eq!(number(&a, thing(&a, &other)).as_ref(), Some(&by_the_peer));
    let report = a.receive(
        m,
        b.gate.units_for(MachineId(a.machine), at(4_400)),
        at(4_400),
    );
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(
        rows_of_numbers(&a),
        numbers,
        "the peer's own number is passed over"
    );

    // The peer's rows again, now under the stamp of a numbering the home did make.
    let stamp = row_at(&a, LONG, &by_the_peer).stamp;
    let forged = |table: Name, key: &str, row: Row| {
        let row = Row {
            stamp: stamp.clone(),
            ..row
        };
        unit(&RowKey::new(table, key), &row)
    };
    let units = vec![
        forged(LONG, "rc900", row_at(&b.gate, LONG, &by_the_peer)),
        forged(NUMBER, "th", row_at(&b.gate, NUMBER, "rc")),
    ];
    let report = a.receive(m, units, at(4_500));
    assert_eq!(
        (report.taken, report.refused.len()),
        (0, 0),
        "the home signed neither"
    );
    assert_eq!(rows_of_numbers(&a), numbers);

    in_step(&mut a, &mut b.gate, 4_600);
    rest(&mut a, 4_700, TickBudget::default());
    in_step(&mut a, &mut b.gate, 4_800);
    let given = number(&a, id).expect("the home gave its own");
    assert_ne!(given, by_the_peer);
    assert_eq!(number(&b.gate, id), Some(given), "the peer's own gave way");
    assert_eq!(rows_of_numbers(&a), rows_of_numbers(&b.gate));
    assert_numbered_once(&a);
}

/// The two rows of the pair of `word` on this machine: the one the word finds, and the one the thing finds.
fn pair_of(gate: &Gate, word: &str) -> [(RowKey, Row); 2] {
    let shorts = gate.store_snapshot().scan(&SHORT, b"").into_iter();
    let of_word = |row: &Row| row.read_in_form::<String>().is_ok_and(|held| held == word);
    let mut shorts = shorts.filter(|(_, row)| of_word(row));
    let (key, short) = shorts.next().expect("the thing's row");
    let long = (RowKey::new(LONG, word), row_at(gate, LONG, word));
    [long, (RowKey::new(SHORT, key), short)]
}

/// Half of a pair names nothing, whichever half came first, until the other is there too.
#[test]
fn half_of_a_pair_names_nothing_until_the_other_half_comes() {
    let f = Folders::new();
    let (mut a, mut b, _) = two_machines_in_step(&f);
    let here = MachineId(a.machine);
    let key = keep_record(&mut a, "kept on the home", 4_000);
    rest(&mut a, 4_010, TickBudget::default());
    let things = [first_person(&a).0, thing(&a, &key)];
    for (n, id) in things.into_iter().enumerate() {
        let word = number(&a, id).expect("numbered");
        let mut halves = pair_of(&a, &word);
        if n == 1 {
            halves.reverse();
        }
        let [first, second] = halves.map(|(key, row)| vec![unit(&key, &row)]);
        let report = b.gate.receive(here, first, at(4_100));
        assert_eq!((report.taken, report.refused.len()), (1, 0));
        let view = b.gate.store_snapshot();
        assert_eq!(Gate::model_id(&view, id), None, "half of a pair");
        assert_eq!(Gate::resolve_model_id(&view, &word), None, "half of a pair");
        let report = b.gate.receive(here, second, at(4_200));
        assert_eq!((report.taken, report.refused.len()), (1, 0));
        assert_eq!(number(&b.gate, id), Some(word), "both halves");
    }
}

fn erase(gate: &mut Gate, key: &RowKey, t: u64) {
    let me = owner(gate);
    let asked = call(
        gate,
        me,
        &format!("erase {t}"),
        "memory.erase",
        key,
        home(),
        at(t),
    );
    let (held_id, _) = held(asked);
    confirm_own(gate, me, &format!("confirm {t}"), &held_id, at(t + 1));
    assert!(
        gate.store_snapshot().get(key).is_none(),
        "the row is erased"
    );
}

/// A record that is erased leaves its number taken: nothing else is given it. A record erased before any tick gets
/// none, and its marker goes.
#[test]
fn an_erased_record_leaves_its_number_taken_and_one_erased_before_the_tick_gets_none() {
    let f = Folders::new();
    let mut a = start_a(&f);
    let key = keep_record(&mut a, "to be erased", 2_000);
    let id = thing(&a, &key);
    rest(&mut a, 2_100, TickBudget::default());
    let given = number(&a, id).expect("numbered");
    erase(&mut a, &key, 2_200);
    let unseen = keep_record(&mut a, "to be erased at once", 2_300);
    let gone = thing(&a, &unseen);
    erase(&mut a, &unseen, 2_400);
    let next = keep_record(&mut a, "kept later", 2_500);
    rest(&mut a, 2_600, TickBudget::default());
    assert_eq!(
        number(&a, id),
        Some(given.clone()),
        "the number stays taken"
    );
    assert_ne!(number(&a, thing(&a, &next)).expect("numbered"), given);
    assert_eq!(number(&a, gone), None, "a row that is gone is owed nothing");
    assert!(a.store.markers(&OWED).is_empty());
    assert_numbered_once(&a);
}

/// The peer holds rows with no number and owes nothing for them: its ticks commit nothing and ask for no other tick,
/// before the exchange and after it, though the home never ticks.
#[test]
fn a_peer_with_unnumbered_rows_has_nothing_to_do_at_its_ticks() {
    let f = Folders::new();
    let (mut a, mut b, _) = two_machines_in_step(&f);
    for t in [4_000, 5_000] {
        let key = keep_on_peer(&a, &mut b.gate, "kept on the peer", t);
        keep_record(&mut a, "kept on the home", t + 1);
        in_step(&mut a, &mut b.gate, t + 10);
        rest(&mut b.gate, t + 100, TickBudget::default());
        let commits = b.gate.store_snapshot().seq();
        let report = b.gate.tick(at(t + 200), TickBudget::default());
        assert_eq!(
            (report.more, report.drained, report.receipts.len()),
            (false, 0, 0)
        );
        assert_eq!(b.gate.store_snapshot().seq(), commits, "no commit");
        assert!(!b.gate.owes_work() && b.gate.store.markers(&OWED).is_empty());
        assert_eq!(
            number(&b.gate, thing(&b.gate, &key)),
            None,
            "it is read by its full id"
        );
        assert!(!a.store.markers(&OWED).is_empty(), "the home owes them");
    }
}

/// B opens the image that A sealed for it and takes the home, one commit for each step.
fn take_home(b: &mut Gate, by: Id, m: MachineId, sealed: &[u8], t: u64) {
    let image = SavedImage::from_bytes(sealed).expect("the image for B");
    let view = b.store.snapshot();
    let mut offers = handovers(&view).into_iter();
    let offer = offers
        .find(|offer| offer.image == Some(image.content))
        .expect("the offer is here");
    let policy = b.read_state(at(t)).crypto_policy();
    let kinds: Vec<KindDecl> = b.tables.kinds.iter().map(|d| d.what.clone()).collect();
    let custody = KeyCustody::default();
    let zones = &core_schedule::NO_ZONE;
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &custody,
        now: Moment(t),
        by,
        zones,
    };
    let (keystore, machines) = (&b.keystore, &b.folded.machine);
    let opener = OpenedByThisMachine {
        keystore,
        policy: &policy,
        machines,
        this: m,
    };
    let key = KeyHandle(machines.record(&m).expect("B's record").key.id());
    let taken = adopt(
        &view, &offer, &image, &opener, &facts, machines, m, keystore, &key,
    );
    let (record, restored) = taken.unwrap_or_else(|r| panic!("B takes the home: {r}"));
    assert_eq!(record.state, HomeState::HomeIsB);
    for (n, (_, batch)) in restored.steps.into_iter().enumerate() {
        let step = CoreCommit::new(b, Name::new("walk.takes_the_home"), &[n as u8]).batch(batch);
        land(b, step, at(t)).unwrap_or_else(|r| panic!("step {n} lands: {r}"));
    }
}

/// Two machines in step, B's keys stated, A the picked home, and every number A owed given and taken by B.
fn ready_to_hand_over(f: &Folders) -> (Gate, Joined, MachineId) {
    let (mut a, mut b, m) = two_machines_in_step(f);
    let stated = b.gate.state_this_machines_keys(at(4_000));
    stated.unwrap_or_else(|r| panic!("B states its keys: {r}"));
    let here = MachineId(a.machine);
    done(pick_home(&mut a, here, 4_010));
    in_step(&mut a, &mut b.gate, 4_020);
    rest(&mut a, 4_100, TickBudget::default());
    in_step(&mut a, &mut b.gate, 4_200);
    (a, b, m)
}

/// The Owner hands the home over on the compare both machines signed. Gives the image sealed for B.
fn offer(a: &mut Gate, b: &mut Gate, m: MachineId, t: u64) -> Vec<u8> {
    let args = compared(a, b, m, t);
    let (sealed, _) = done(hand_over(a, &format!("hand over {t}"), &args, t + 1));
    sealed
}

/// A home that is only picked moves no number, and neither does a hand-over that is offered and not taken: the old
/// home froze, the next has not begun, and both read full ids. A peer that lacks a number cannot sign for it.
#[test]
fn a_pick_and_an_offer_that_is_not_taken_move_no_number() {
    let f = Folders::new();
    let (mut a, mut b, m) = ready_to_hand_over(&f);
    let here = MachineId(a.machine);
    done(pick_home(&mut a, m, 4_300));
    let first = keep_on_peer(&a, &mut b.gate, "the home is only picked", 4_310);
    in_step(&mut a, &mut b.gate, 4_320);
    let numbers = rows_of_numbers(&a);
    rest(&mut b.gate, 4_330, TickBudget::default());
    assert_eq!(
        rows_of_numbers(&b.gate),
        numbers,
        "a pick gives B no number to give"
    );
    rest(&mut a, 4_400, TickBudget::default());
    assert!(
        number(&a, thing(&a, &first)).is_some(),
        "the machine that made the vault gives it"
    );
    done(pick_home(&mut a, here, 4_500));
    let point = a.home_point(at(4_510));
    assert!(
        b.gate.compare_with_home(&point).is_err(),
        "B lacks the numbers A gave"
    );
    in_step(&mut a, &mut b.gate, 4_600);

    offer(&mut a, &mut b.gate, m, 4_700);
    let on_a = keep_record(&mut a, "while it is offered", 4_710);
    let on_b = keep_on_peer(&a, &mut b.gate, "while it is offered", 4_711);
    let numbers = rows_of_numbers(&a);
    for t in [4_800, 4_900] {
        rest(&mut a, t, TickBudget::default());
        rest(&mut b.gate, t, TickBudget::default());
        in_step(&mut a, &mut b.gate, t + 50);
        assert_eq!(rows_of_numbers(&a), numbers, "A froze");
        assert_eq!(
            rows_of_numbers(&b.gate),
            numbers,
            "B has not taken the home"
        );
    }
    for key in [&on_a, &on_b] {
        assert_eq!(number(&a, thing(&a, key)), None, "read by its full id");
    }
}

/// The hand-over that B took moves the numbers: B goes on above the last one A gave, also for the rows of the time in
/// between, and A stops for good. Put back to the state before, A gives numbers by itself again; they count nowhere,
/// and when the two meet A takes B's.
#[test]
fn a_hand_over_that_was_taken_moves_the_numbers_and_the_old_home_put_back_takes_none_of_them_back()
{
    let f = Folders::new();
    let (a, mut b, m) = ready_to_hand_over(&f);
    drop(a);
    let older = OlderState::of(&f);
    let mut a = opened(open_in(&f, Start::OwnersKey, at(4_300)));
    let numbers = rows_of_numbers(&a);
    let sealed = offer(&mut a, &mut b.gate, m, 4_400);
    let between = keep_record(&mut a, "while it is offered", 4_410);
    in_step(&mut a, &mut b.gate, 4_420);
    let by = first_person(&a).0;
    take_home(&mut b.gate, by, m, &sealed, 4_500);
    rest(&mut b.gate, 4_600, TickBudget::default());
    let id = thing(&b.gate, &between);
    let given = number(&b.gate, id).expect("B gives them now");
    let now = rows_of_numbers(&b.gate);
    assert!(
        numbers.keys().all(|key| now.contains_key(key)),
        "what A gave stands"
    );
    assert!(
        numbers
            .iter()
            .all(|(key, row)| key.table == NUMBER || now[key] == *row)
    );
    assert_numbered_once(&b.gate);
    in_step(&mut a, &mut b.gate, 4_700);
    let last = keep_record(&mut a, "after it was taken", 4_800);
    rest(&mut a, 4_810, TickBudget::default());
    assert_eq!(rows_of_numbers(&a), now, "A has B's numbers and gives none");
    drop(a);

    let mut a = older.put_back(&f, 5_000);
    let alone = keep_record(&mut a, "by the old home alone", 5_100);
    rest(&mut a, 5_200, TickBudget::default());
    assert_eq!(
        number(&a, thing(&a, &alone)).as_ref(),
        Some(&given),
        "it knows of no hand-over"
    );
    in_step(&mut a, &mut b.gate, 5_300);
    assert_eq!(rows_of_numbers(&b.gate), now, "B takes none of them");
    assert_eq!(number(&a, id).as_ref(), Some(&given), "A takes B's");
    assert_eq!(number(&a, thing(&a, &alone)), None, "read by its full id");
    rest(&mut b.gate, 5_400, TickBudget::default());
    in_step(&mut a, &mut b.gate, 5_500);
    assert_eq!(number(&a, id), Some(given));
    assert!(number(&a, thing(&a, &alone)).is_some_and(|word| Some(word) != number(&a, id)));
    assert_eq!(
        a.store_snapshot().get(&last),
        None,
        "that row went with the store that was replaced"
    );
    assert_eq!(rows_of_numbers(&a), rows_of_numbers(&b.gate));
    assert_numbered_once(&b.gate);
}

/// A copy brought back from the vault's archive is another machine: it reads the numbers that came with the rows, and
/// gives none.
#[test]
fn a_copy_brought_back_from_an_archive_reads_the_numbers_and_gives_none() {
    let f = Folders::new();
    let mut a = start_a(&f);
    let key = keep_record(&mut a, "in the archive", 2_000);
    rest(&mut a, 2_100, TickBudget::default());
    let unnumbered = keep_record(&mut a, "in the archive with no number yet", 2_200);
    let me = owner(&a);
    let files = done_as(call(
        &mut a,
        me,
        "export",
        "replica.export",
        &(),
        vault_place(),
        at(3_000),
    ));
    let g = Folders::new();
    let mut c = opened(open_in(&g, Start::Joining, at(4_000)));
    let act = crate::CallId::of(&[b"bring the archive in"]);
    let key_of_the_owner = a.signing_key.expect("the Owner's key");
    let challenge = c.challenge_for(act, at(4_100)).message();
    let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
    let signed = a.keystore.sign(&key_of_the_owner, purpose, &challenge);
    let presented = core_people::Presented::Key {
        key: a
            .keystore
            .public(&key_of_the_owner)
            .expect("the Owner's key"),
        signature: signed.expect("it signs"),
    };
    let brought = c.bring_in_archive(files, act, &presented, at(4_100));
    brought.unwrap_or_else(|r| panic!("the archive comes in: {r}"));
    rest(&mut c, 4_200, TickBudget::default());
    assert_eq!(rows_of_numbers(&c), rows_of_numbers(&a));
    assert_eq!(number(&c, thing(&c, &key)), number(&a, thing(&a, &key)));
    assert_eq!(
        number(&c, thing(&c, &unnumbered)),
        None,
        "the copy gives none"
    );
    assert!(c.store.markers(&OWED).is_empty(), "and owes none");
}

/// The pair of a row that only some may read is read by the same: its rows carry the row's readers. The high water
/// says nothing of the row and stays open.
#[test]
fn the_pair_of_a_row_with_readers_has_the_same_readers() {
    let f = Folders::new();
    let mut a = start_a(&f);
    let (key, draft) = held_contact();
    put_held(&mut a, draft, 2_000);
    rest(&mut a, 2_100, TickBudget::default());
    let word = number(&a, thing(&a, &key)).expect("numbered");
    assert!(is_canonical(&word, "en"), "{word}");
    for (key, row) in pair_of(&a, &word) {
        assert_eq!(row.readers, Some(three_terms()), "{key:?}");
        assert_eq!(row.place, home());
    }
    assert_eq!(row_at(&a, NUMBER, "en").readers, None);
}

/// A machine that never meets the home takes its numbers from another peer, by the home's signature on the commit
/// that gave them, and only once it knows the home's keys. What the peer alters on the way counts nowhere.
#[test]
fn a_number_passed_on_by_another_peer_counts_by_the_homes_signature() {
    let f = Folders::new();
    let (mut a, mut b, _) = two_machines_in_step(&f);
    let mut c = joining_copy(at(3_300));
    let answer = yours(&a);
    let third = pair_through_the_entries(&mut a, &mut c.gate, answer, Reach::Vault, 3_400);
    done(set_residence(
        &mut a,
        third,
        ResidenceLevel::FullCopy,
        3_500,
    ));
    in_step(&mut a, &mut b.gate, 3_600);
    in_step(&mut a, &mut c.gate, 3_700);

    // The home is out of C's reach from here on.
    let ann = first_person(&a).0;
    rest(&mut a, 4_000, TickBudget::default());
    in_step(&mut a, &mut b.gate, 4_100);
    in_step(&mut b.gate, &mut c.gate, 4_200);
    assert!(
        rows_of_numbers(&c.gate).is_empty(),
        "C knows no key of the home's receipts yet"
    );
    a.state_this_machines_keys(at(4_300))
        .unwrap_or_else(|r| panic!("A states its keys: {r}"));
    in_step(&mut a, &mut b.gate, 4_400);
    let word = number(&b.gate, ann).expect("numbered");
    let [(long, row), _] = pair_of(&b.gate, &word);
    let altered = unit(&RowKey::new(LONG, "pr900"), &row);
    let peer = MachineId(b.gate.machine);
    let report = c.gate.receive(peer, vec![altered], at(4_450));
    assert_eq!(
        (report.taken, report.refused.len()),
        (0, 0),
        "no commit of the home's gave it"
    );
    in_step(&mut b.gate, &mut c.gate, 4_500);
    assert_eq!(number(&c.gate, ann), Some(word));
    assert!(
        c.gate
            .store_snapshot()
            .get(&long)
            .is_some_and(|held| held == row),
        "row for row"
    );
    assert_eq!(rows_of_numbers(&c.gate), rows_of_numbers(&a));
}
