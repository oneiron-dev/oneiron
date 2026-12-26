//! The home never drops a number it owes (row home-issues-vault-ids-fix-hold).
//!
//! Its store is put back to the day it had given `rc3`. It had gone on to `rc5`, and the peer took all of it. What the
//! home gave since comes back in parts, as a hand-over of many parts goes: the tokens of `gate.model_long` first, their
//! high water in `gate.model_number` later. Until that is here the next number of `rc` cannot be told. The tick then
//! gives none, commits nothing for it and asks for no other tick, and the debt stands in the store: in the marker of
//! the row, or in the one that the pass over the older rows leaves for a row no marker names. The first tick after the
//! high water came pays it.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate::core_body::part_a::memory::PutRecordInput;
use core_gate::core_body::part_b::machine::{
    REDEEM, ResidenceArgs, SET_RESIDENCE, SHOW_LINK, ShowLinkArgs,
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::receive::exchange_until_quiet;
use core_gate::tick::{CoreCommit, TickBudget, land};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
use core_grant::Reach;
use core_machine::pairing::LinkAnswer;
use core_machine::{MachineClass, MachineId, ResidenceLevel};
use core_memory::index::decode_row_key;
use core_memory::shapes::KIND_RECORD;
use core_pack_api::{ActInput, PlaceFrom};
use core_people::proof::{PURPOSE_CALLER_PROOF, Presented};
use core_replica::Unit;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Row, RowKey, View};
use core_secret::{Keystore, PurposeSigner};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use tempfile::TempDir;

const LONG: Name = Name::new("gate.model_long");
const NUMBER: Name = Name::new("gate.model_number");
const SHORT: Name = Name::new("gate.model_short");
/// The work a commit owes for a row that names something with no number.
const OWED: Name = Name::new("gate.model_ids");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn world(n: u64) -> Place {
    let purpose = Purpose::new("test.gate.fix_hold");
    Place::whole_world(Id::of(purpose, &[b"a world", &n.to_le_bytes()]))
}

/// The one world of the vaults whose records differ in nothing but themselves.
fn one_world(_: u64) -> Place {
    world(0)
}

/// The folders of the home: its store and its keys.
struct Folders(TempDir);

impl Folders {
    fn store(&self) -> std::path::PathBuf {
        self.0.path().join("vault")
    }

    fn open(&self, start: Start, ms: u64) -> Gate {
        let keystore = Keystore::open(&self.0.path().join("keys")).unwrap();
        open(StoreAt::Folder(self.store()), keystore, start, ms)
    }
}

fn open(store: StoreAt, keystore: Keystore, start: Start, ms: u64) -> Gate {
    let args = OpenArgs {
        store,
        keystore,
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start,
        first_person: "Ann".into(),
        times: at(ms),
    };
    Gate::open(args).unwrap()
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        if from.is_dir() {
            copy_folder(&from, &to);
        } else {
            fs::copy(from, to).unwrap();
        }
    }
}

/// The Owner's key, which the home keeps, lent to prove him on either machine.
fn owners_key(home: &Gate) -> PurposeSigner {
    let key = home.signing_key.unwrap();
    let lent = home.keystore.signer_for(&key, PURPOSE_CALLER_PROOF);
    lent.unwrap()
}

/// The Owner calls `verb` on the home, and it is done.
fn call(home: &mut Gate, verb: Name, args: &impl Serialize, place: Place, ms: u64) -> Vec<u8> {
    let owner = owners_key(home);
    call_by(&owner, home, verb, args, place, ms)
}

/// The same on either machine, by his key.
fn call_by(
    owner: &PurposeSigner,
    gate: &mut Gate,
    verb: Name,
    args: &impl Serialize,
    place: Place,
    ms: u64,
) -> Vec<u8> {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let challenge = gate.challenge_for(call, at(ms)).message();
    let from = gate.tables.verbs.get(&verb).unwrap().decl.place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    };
    let req = CallReq {
        call,
        verb,
        input: input.encode(),
        presented: Presented::Key {
            key: owner.public(),
            signature: owner.sign(&challenge),
        },
        for_whom: None,
        place,
    };
    match gate.call(req, at(ms)) {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected done, got {other:?}"),
    }
}

/// The peer joins the vault and holds a full copy of it.
fn pair(home: &mut Gate, peer: &mut Gate, ms: u64) {
    let link = ShowLinkArgs {
        reach: Reach::Vault,
        answer: Some(LinkAnswer {
            owner: home.first_person().unwrap(),
            class: MachineClass::Yours,
        }),
        temporary: None,
    };
    let offer = call(home, SHOW_LINK, &link, vault_place(), ms);
    let offer = postcard::from_bytes(&offer).unwrap();
    let reply = peer.answer_pairing(&offer, at(ms + 1)).unwrap();
    let machine = call(home, REDEEM, &reply, vault_place(), ms + 2);
    let residence = ResidenceArgs {
        machine: postcard::from_bytes(&machine).unwrap(),
        level: ResidenceLevel::FullCopy,
    };
    call(home, SET_RESIDENCE, &residence, vault_place(), ms + 3);
}

fn in_step(home: &mut Gate, peer: &mut Gate, ms: u64) {
    let done = exchange_until_quiet(home, peer, at(ms), 8);
    for (at_home, at_peer) in &done.reports {
        assert!(at_home.refused.is_empty(), "{:?}", at_home.refused);
        assert!(at_peer.refused.is_empty(), "{:?}", at_peer.refused);
    }
    assert!(done.quiet, "the two come to rest");
}

/// The origin of the record kept at the moment `ms`, and the key it has by it.
fn record_of(ms: u64) -> (Vec<u8>, RowKey) {
    let origin = format!("a record of {ms}").into_bytes();
    let id = core_memory::record_id(&KIND_RECORD, &origin);
    (origin, core_rows::memory::record_key(id))
}

/// A record the Owner keeps at `place` on the home.
fn keep(home: &mut Gate, place: Place, ms: u64) -> RowKey {
    let owner = owners_key(home);
    keep_by(&owner, home, place, ms)
}

/// The same on either machine, by his key.
fn keep_by(owner: &PurposeSigner, gate: &mut Gate, place: Place, ms: u64) -> RowKey {
    let (origin, key) = record_of(ms);
    let input = PutRecordInput {
        kind: KIND_RECORD,
        text: "kept".into(),
        fields: BTreeMap::new(),
        source: core_rows::memory::Source::UserStated,
        level: core_rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin,
        occurred: None,
    };
    let verb = Name::new("memory.put_record");
    call_by(owner, gate, verb, &input, place, ms);
    key
}

/// The number of the record at `key`, read back to the record by the same snapshot.
fn number(gate: &Gate, key: &RowKey) -> Option<String> {
    let view = gate.store_snapshot();
    let (_, id) = Gate::model_subject(&gate.tables, &KIND_RECORD, key).unwrap();
    let word = Gate::model_id(&view, id)?;
    assert_eq!(Gate::resolve_model_id(&view, &word), Some(id), "{word}");
    Some(word)
}

fn high_water(gate: &Gate, prefix: &str) -> u64 {
    let row = gate.store_snapshot().get(&RowKey::new(NUMBER, prefix));
    row.map_or(0, |row| row.read_in_form().unwrap())
}

/// The rows of the numbers on this machine.
fn numbers(gate: &Gate) -> BTreeMap<RowKey, Row> {
    let view = gate.store_snapshot();
    let rows = [LONG, NUMBER, SHORT].into_iter().flat_map(|table| {
        let rows = view.scan(&table, b"").into_iter();
        rows.map(move |(key, row)| (RowKey::new(table.clone(), key), row))
    });
    rows.collect()
}

/// What the home keeps of its pass over the older rows.
#[derive(Serialize, Deserialize)]
struct Older {
    term: Id,
    through: Option<RowKey>,
    whole: bool,
}

/// True when the pass over the older rows went past all of them: from then on it meets none.
fn pass_is_through(gate: &Gate) -> bool {
    let key = RowKey::new(core_gate::kinds::TABLE_LOCAL, b"numbers_of_older_rows");
    let kept = gate.store_snapshot().get(&key);
    kept.is_some_and(|row| row.read_in_form::<Older>().unwrap().whole)
}

/// The rows whose numbers this machine owes, by their markers.
fn owed(gate: &Gate) -> BTreeSet<RowKey> {
    let markers = gate.store.markers(&OWED).into_iter();
    markers
        .map(|marker| decode_row_key(&marker.key).unwrap())
        .collect()
}

/// Ticks of `steps` steps until one commits nothing. None is refused, the last asks for no other, and they are few.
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

/// One tick that ends by itself, with no other asked for.
fn tick(home: &mut Gate, ms: u64) {
    let report = home.tick(at(ms), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(!report.more, "nothing is left that a tick could do");
}

/// How the home knows of the rows it owes numbers for: by one of its two ways alone, so that neither covers for the
/// other.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Known {
    /// By the markers of the commits that put them. Its pass over the older rows was through before.
    ByMarkers,
    /// By that pass, as in a vault that was written before there were numbers. No marker names them.
    ByThePass,
}

/// The home put back to the day it had given `rc3`, and the peer that holds all it gave up to `rc5`.
struct PutBack {
    known: Known,
    folders: Folders,
    /// The home's store as it stood that day.
    that_day: TempDir,
    home: Gate,
    peer: Gate,
    /// The records kept before that day.
    kept: Vec<RowKey>,
}

/// Records kept, the `n`th at `place(n)`.
const KEPT: u64 = 8;

/// The records are kept on the peer and handed to the home. A row the home puts itself has its numbers from the commit
/// that puts it; one that arrives is owed them, and the ticks give them one at a time.
fn put_back(known: Known, place: fn(u64) -> Place) -> PutBack {
    let folders = Folders(TempDir::new().unwrap());
    let mut home = folders.open(Start::OwnersKey, 1_000);
    let keys = Keystore::in_memory();
    let mut peer = open(StoreAt::InMemory, keys, Start::Joining, 1_001);
    pair(&mut home, &mut peer, 1_100);
    home.state_this_machines_keys(at(1_200)).unwrap();
    if known == Known::ByMarkers {
        rest(&mut home, 1_210, 256);
    }
    in_step(&mut home, &mut peer, 1_650);
    let owner = owners_key(&home);
    let kept = (0..KEPT)
        .map(|n| keep_by(&owner, &mut peer, place(n), 1_700 + n))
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
    copy_folder(&folders.store(), that_day.path());

    let mut home = folders.open(Start::OwnersKey, 3_000);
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

/// Ticks of one step until the home gave the number `rc<last>`, and not one step more.
fn give_up_to(home: &mut Gate, last: u64, ms: u64) {
    let mut ticks = ms..ms + 700;
    while high_water(home, "rc") < last {
        let t = ticks.next().expect("the numbers are given");
        home.tick(at(t), TickBudget { max_steps: 1 });
    }
}

impl PutBack {
    /// The home's store as it stood that day, whatever became of it since.
    fn again(self) -> PutBack {
        drop(self.home);
        let store = self.folders.store();
        fs::remove_dir_all(&store).unwrap();
        copy_folder(self.that_day.path(), &store);
        let home = self.folders.open(Start::OwnersKey, 4_000);
        assert_eq!(
            (high_water(&home, "rc"), high_water(&self.peer, "rc")),
            (3, 5)
        );
        assert_eq!(pass_is_through(&home), self.known == Known::ByMarkers);
        PutBack { home, ..self }
    }

    fn restart(self, ms: u64) -> PutBack {
        drop(self.home);
        let home = self.folders.open(Start::OwnersKey, ms);
        PutBack { home, ..self }
    }

    /// What the peer hands the home, in the order of its hand-over, and the key of each row in it.
    fn handed(&self, ms: u64) -> Vec<(Option<RowKey>, Vec<u8>)> {
        let home = MachineId(self.home.machine());
        let mut plan = self.peer.outgoing(home, at(ms), None, None).unwrap();
        let mut units = Vec::new();
        while !plan.finished() {
            units.extend(plan.next_part(&self.peer, at(ms), 64).unwrap());
        }
        let key_of = |unit: &[u8]| match core_replica::decode(unit).unwrap() {
            Unit::Row(carried) => Some(carried.key),
            _ => None,
        };
        units
            .into_iter()
            .map(|unit| (key_of(&unit), unit))
            .collect()
    }

    /// The home takes a part of the hand-over.
    fn take(&mut self, part: impl Fn(Option<&RowKey>) -> bool, ms: u64) {
        let units = self.handed(ms).into_iter();
        let units = units.filter(|(key, _)| part(key.as_ref()));
        let units = units.map(|(_, unit)| unit).collect();
        let peer = MachineId(self.peer.machine());
        let report = self.home.receive(peer, units, at(ms));
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    /// The records of that day with no number from the time the home went on: they wait for one above `rc5`.
    fn waiting(&self) -> Vec<RowKey> {
        let kept = self.kept.iter();
        let none = |key: &&RowKey| number(&self.peer, key).is_none();
        kept.filter(none).cloned().collect()
    }
}

/// The part of the hand-over up to its cut: all but the high waters and what follows them.
fn up_to_the_tokens(key: Option<&RowKey>) -> bool {
    key.is_none_or(|key| ![NUMBER, SHORT].contains(&key.table))
}

fn is_high_water(key: Option<&RowKey>, prefix: &str) -> bool {
    key.is_some_and(|key| *key == RowKey::new(NUMBER, prefix))
}

/// The numbers of `rows` on `gate`, each its own: `None` while one of them has none.
fn numbers_of(gate: &Gate, rows: &[RowKey]) -> Option<BTreeSet<String>> {
    let words: Option<BTreeSet<String>> = rows.iter().map(|key| number(gate, key)).collect();
    words.filter(|words| words.len() == rows.len())
}

/// The numbers `rc<from>` and on, `n` of them.
fn from(from: usize, n: usize) -> Option<BTreeSet<String>> {
    Some((from..from + n).map(|n| format!("rc{n}")).collect())
}

fn assert_owes(gate: &Gate, rows: &[RowKey], when: &str) {
    let owed = owed(gate);
    assert!(rows.iter().all(|key| owed.contains(key)), "{when}");
    assert!(rows.iter().all(|key| number(gate, key).is_none()), "{when}");
}

/// The tokens came and their high water did not. The tick gives no number and overwrites none, and it ends; the debt
/// stands, also after a restart. The tick after the high water came gives every row that waits one of its own, past
/// the last that was given, and the peer takes them.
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
    rows.push(keep(&mut f.home, world(0), 5_100));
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

/// Each row names a record, a world and a place of its own. The record's number cannot be told yet, the other two can:
/// they are given in one tick for every row, also for those behind one that waits, and the debt of each row stands
/// for the number it still lacks.
fn a_row_that_lacks_one_number_is_owed(known: Known, steps: usize) {
    let mut f = put_back(known, world);
    let mut rows = f.waiting();
    f.take(|key| !is_high_water(key, "rc"), 5_000);
    rows.push(keep(&mut f.home, world(KEPT), 5_100));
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

/// None of the three things a row names can be numbered at first. Their high waters come one at a time, and the
/// marker goes with the last of them.
fn a_row_is_owed_until_its_last_number(known: Known) {
    let mut f = put_back(known, world);
    let mut rows = f.waiting();
    f.take(up_to_the_tokens, 5_000);
    rows.push(keep(&mut f.home, world(KEPT), 5_100));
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

/// A world the home numbered before it met the peer loses that number, for it was another world's first. No number
/// will ever be given for it. The records kept there have their own all the same, and the tick comes to rest.
#[test]
fn a_world_that_lost_its_number_holds_up_no_record_in_it() {
    let mut f = put_back(Known::ByMarkers, world);
    let lost = world(KEPT);
    let of_world = |gate: &Gate| Gate::model_id(&gate.store_snapshot(), lost.world);
    // Its first record comes before all that wait, so it takes the number that the world of the next one had.
    let next = owed(&f.home).into_iter().next().unwrap();
    let ms = (5_000..5_100).find(|ms| record_of(*ms).1 < next).unwrap();
    keep(&mut f.home, lost, ms);
    rest(&mut f.home, 5_100, 256);
    assert!(of_world(&f.home).is_some());
    in_step(&mut f.home, &mut f.peer, 5_600);
    assert_eq!(of_world(&f.home), None, "it was given twice");
    let later = keep(&mut f.home, lost, 5_700);
    rest(&mut f.home, 5_800, 256);
    assert!(number(&f.home, &later).is_some());
}

/// Five rows of the numbers are missing on the home: the pairs of `rc4` and `rc5` and the high water. They come in two
/// parts, split in every way there is, with ticks and a restart in between. In the end every record has a number of its
/// own, the two of the lost days the one they had, and nothing is owed.
///
/// Left out are the splits whose first part holds neither the high water nor the row that `rc4` is taken by: there
/// the home cannot know that it gave more, and what becomes of a number given twice is told by the walk
/// (`model_id_exchange`).
fn every_split_ends_with_every_number(known: Known) {
    let mut f = put_back(known, one_world);
    let (there, here) = (numbers(&f.peer), numbers(&f.home));
    let missing = there.iter().filter(|(key, row)| here.get(key) != Some(row));
    let missing: Vec<RowKey> = missing.map(|(key, _)| key.clone()).collect();
    assert_eq!(missing.len(), 5);
    let tells = [RowKey::new(LONG, "rc4"), RowKey::new(NUMBER, "rc")];
    for split in 0..1u32 << missing.len() {
        let of_first = |key: &RowKey| match missing.iter().position(|m| m == key) {
            Some(n) => split >> n & 1 == 1,
            None => true,
        };
        if !tells.iter().any(of_first) {
            continue;
        }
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
    use laboratory::{Lab, OWNER, entity_of};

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
