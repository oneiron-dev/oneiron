//! A short number names one thing of a vault for good, and it is read both ways from the vault's rows alone
//! (row vault-ids-bind-a-number-once).

use core_base::{Id, Purpose, register::Name};
use core_gate::Gate;
use core_gate::folded::Folded;
use core_gate::kinds::model_numbers::LONG_BY_NAMED;
use core_gate::tables::{build_tables, core_decl};
use core_gate::types::{ReadState, Times};
use core_gate::verbs::VerbTable;
use core_gate::view::{BodyOf, NarrowedView, Reader};
use core_memory::{
    EntityBody, EntityId, TABLE_ENTITY, WayIn, WriteContext, Writer, WriterClass, admit_way_in,
    entity_id, entity_key, erase_begin, purge, put_entity, read_row,
};
use core_pack_api::{BodyForm, Declaration, Version};
use core_replica::copies::{
    ImageForm, KeyCustody, RestoreFacts, land_into_empty, restore_over_live, seal_image,
};
use core_replica::{CopyState, MergeRule, Merged, merge_rows, rule_for};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{
    Batch, Change, Draft, Expected, KindDecl, Row, RowIndex, RowKey, Shape, Stamp, View, Want,
    WholeView, storage_id_draft, words,
};
use core_schedule::NO_ZONE;
use core_secret::FileKey;
use core_store::{Snapshot, Store, WriteHandle};
use core_vault::log::log_place;
use proofs_harness::proptest::prelude::*;
use proofs_harness::{claim, join, two_copies, used_once};
use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU64;
use std::sync::Arc;

const NUMBER: Name = Name::new("gate.model_number");
const LONG: Name = Name::new("gate.model_long");
const SHORT: Name = Name::new("gate.model_short");

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test.gate.model_numbers"), &[tag.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("world"))
}

fn stamp(when: u64) -> Stamp {
    Stamp {
        who: id("owner"),
        when: Moment(when),
        basis: id("act"),
        machine: id("machine"),
    }
}

/// One vault's rows, with the index the Gate has the Store keep.
struct Vault {
    store: Store,
    writer: WriteHandle,
}

impl Vault {
    fn over((store, mut writer): (Store, WriteHandle)) -> Vault {
        writer.keep_index(LONG_BY_NAMED);
        Vault { store, writer }
    }

    fn new() -> Vault {
        Vault::over(Store::open_in_memory())
    }

    fn now(&self) -> Snapshot {
        self.store.snapshot()
    }

    /// Lands a batch whole, or tells the word it is refused with.
    fn land(&mut self, batch: Batch) -> Result<(), Name> {
        let landed = self.writer.apply(Change::from_batch(batch, &stamp(1)));
        landed.map(|_| ()).map_err(|refused| refused.word)
    }

    /// Lands the batch that numbers `thing` and reads its token back.
    fn number(&mut self, prefix: &str, thing: Id) -> String {
        let batch = Gate::number_subject(&self.now(), prefix, thing, home());
        self.land(batch.expect("a number is proposed")).unwrap();
        Gate::model_id(&self.now(), thing).expect("the thing has its token")
    }
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.now().raw_rows()).finish()
    }
}

/// Rows in memory, in no store and with no index.
#[derive(Clone, Debug, Default, PartialEq)]
struct Rows(BTreeMap<RowKey, Row>);

impl View for Rows {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let under = |key: &RowKey| key.table == *table && key.key.starts_with(prefix);
        let rows = self.0.iter().filter(|(key, _)| under(key));
        rows.map(|(key, row)| (key.key.clone(), row.clone()))
            .collect()
    }
    fn seq(&self) -> u64 {
        0
    }
}

impl Rows {
    fn put(&mut self, draft: Draft, stamp: &Stamp) {
        let (key, row) = draft.stamped(stamp);
        self.0.insert(key, row);
    }

    /// The key of the row that holds `word` as the token of a thing or a place.
    fn short(&self, word: &str) -> Option<RowKey> {
        let holds = |row: &Row| row.read_in_form::<String>().is_ok_and(|held| held == word);
        let mut rows = self.0.iter().filter(|(key, _)| key.table == SHORT);
        rows.find(|(_, row)| holds(row)).map(|(key, _)| key.clone())
    }

    fn has_long(&self, word: &str) -> bool {
        self.0.contains_key(&RowKey::new(LONG, word))
    }
}

const LABEL: &str = "a name to forget";

fn by_the_owner() -> WriteContext {
    let writer = Writer {
        id: id("owner"),
        class: WriterClass::Human,
    };
    let at = Moment(1);
    WriteContext { writer, at }
}

/// Makes a note of Memory's, labelled [`LABEL`].
fn note(vault: &mut Vault, origin: &str) -> EntityId {
    let kind = Name::new("test.note");
    let kind = KindDecl::new(kind, TABLE_ENTITY, Shape::Entity { document: None });
    let note = entity_id(&kind.name, origin.as_bytes());
    let body = EntityBody::new(kind.name.clone(), LABEL);
    let cx = by_the_owner();
    let batch = put_entity(&vault.now(), &kind, &cx, note, home(), &body, &[]);
    vault.land(batch.unwrap()).unwrap();
    note
}

fn is_ours(key: &RowKey) -> bool {
    [NUMBER, LONG, SHORT].contains(&key.table)
}

fn drafts(batch: &Batch) -> Vec<Draft> {
    let draft = |want: &Want| match want {
        Want::Put(draft) => draft.clone(),
        other => panic!("numbering only puts rows, not {other:?}"),
    };
    batch.wants.iter().map(draft).collect()
}

/// The token a batch gives out.
fn given(batch: &Batch) -> String {
    let drafts = drafts(batch);
    let long = drafts.iter().find(|draft| draft.key.table == LONG);
    String::from_utf8(long.expect("a token's row").key.key.clone()).unwrap()
}

#[test]
fn one_vault_goes_on_after_its_rows_are_opened_again() {
    let folder = tempfile::tempdir().unwrap();
    let key = Arc::new(FileKey::generate());
    let open = || Vault::over(Store::open(folder.path(), key.clone(), "model numbers").unwrap());
    let (note, turn, other) = (id("a note"), id("a turn"), id("another note"));
    let again = |vault: &Vault| Gate::number_subject(&vault.now(), "no", note, home());
    {
        let mut vault = open();
        assert_eq!(vault.number("no", note), "no1");
        assert_eq!(again(&vault), Some(Batch::new()));
    }
    {
        let mut vault = open();
        assert_eq!(again(&vault), Some(Batch::new()));
        assert_eq!(vault.number("tn", turn), "tn1");
        assert_eq!(vault.number("no", other), "no2");
    }
    let view = open().now();
    for (word, thing) in [("no1", note), ("tn1", turn), ("no2", other)] {
        assert_eq!(Gate::resolve_model_id(&view, word), Some(thing));
        assert_eq!(Gate::model_id(&view, thing).as_deref(), Some(word));
    }

    // Three pairs and two high waters, each of a kind the checked declaration has in that table, and each travels.
    let declared = core_decl().unwrap().kinds;
    let rows = view.every_row();
    assert_eq!(rows.len(), 8);
    for (key, row) in rows {
        assert!(is_ours(&key));
        let kind = declared.iter().find(|kind| kind.name == row.kind);
        let kind = kind.expect("a declared kind");
        assert_eq!(kind.table, key.table);
        assert!(kind.travels());
    }
}

#[test]
fn a_batch_expects_every_row_it_writes() {
    let mut vault = Vault::new();
    let high = RowKey::new(NUMBER, "no");
    for (thing, word) in [(id("a"), "no1"), (id("b"), "no2")] {
        let view = vault.now();
        let batch = Gate::number_subject(&view, "no", thing, home()).unwrap();
        assert_eq!(given(&batch), word);
        assert!(batch.uses.is_empty());
        // The pair sits where its thing does; the high water outlives any place of the vault.
        for draft in drafts(&batch) {
            let is_high = draft.key == high;
            let place = if is_high { log_place() } else { home() };
            assert_eq!(draft.place, place);
        }
        let mut written: Vec<RowKey> = drafts(&batch).into_iter().map(|draft| draft.key).collect();
        let mut expected: Vec<RowKey> = Vec::new();
        for one in &batch.expects {
            let held = view.get(&high).filter(|_| one.key == high);
            let as_held = held.map_or(Expected::Absent, |row| Expected::Version(row.version()));
            assert_eq!(one.is, as_held);
            expected.push(one.key.clone());
        }
        written.sort();
        expected.sort();
        assert_eq!(written.len(), 3);
        assert_eq!(written, expected);
        vault.land(batch).unwrap();
    }
}

#[test]
fn a_stale_batch_lands_nothing_and_the_next_number_is_free() {
    let mut vault = Vault::new();
    let (first, late) = (id("first"), id("late"));
    let plan = |vault: &Vault, thing| Gate::number_subject(&vault.now(), "no", thing, home());
    let same = plan(&vault, first).unwrap();
    let (first_batch, late_batch) = (plan(&vault, first).unwrap(), plan(&vault, late).unwrap());
    vault.land(first_batch).unwrap();
    let before = vault.now().every_row();
    assert_eq!(vault.land(late_batch), Err(words::STALE));
    assert_eq!(vault.land(same), Err(words::STALE));
    assert_eq!(vault.now().every_row(), before);
    assert_eq!(Gate::model_id(&vault.now(), late), None);
    assert_eq!(vault.number("no", late), "no2");
    assert_eq!(plan(&vault, first), Some(Batch::new()));
}

#[test]
fn a_place_is_numbered_by_all_four_axes() {
    let folder = tempfile::tempdir().unwrap();
    let key = Arc::new(FileKey::generate());
    let open = || Vault::over(Store::open(folder.path(), key.clone(), "model numbers").unwrap());
    let (whole, one) = (home(), Axis::One(id("axis")));
    let places = [
        whole,
        Place {
            facet: one,
            ..whole
        },
        Place {
            relationship: one,
            ..whole
        },
        Place {
            project: one,
            ..whole
        },
        Place {
            facet: one,
            project: one,
            ..whole
        },
        Place::whole_world(id("another world")),
    ];
    {
        let mut vault = open();
        for place in places {
            let batch = Gate::number_place(&vault.now(), place).unwrap();
            vault.land(batch).unwrap();
        }
    }
    let mut vault = open();
    // The world's own id is a thing like any other, and no place.
    assert_eq!(Gate::model_id(&vault.now(), whole.world), None);
    assert_eq!(vault.number("no", whole.world), "no1");
    let view = vault.now();
    for (at, place) in places.into_iter().enumerate() {
        let word = format!("sp{}", at + 1);
        assert_eq!(Gate::number_place(&view, place), Some(Batch::new()));
        assert_eq!(Gate::model_place(&view, place).as_ref(), Some(&word));
        assert_eq!(Gate::resolve_model_place(&view, &word), Some(place));
        assert_eq!(Gate::resolve_model_id(&view, &word), None);
    }
    assert_eq!(Gate::resolve_model_place(&view, "no1"), None);
    let never = Place {
        facet: one,
        relationship: one,
        ..whole
    };
    assert_eq!(Gate::model_place(&view, never), None);
    let as_place = Gate::number_subject(&view, "sp", id("a thing"), whole);
    assert_eq!(as_place, None);
}

#[test]
fn a_token_has_one_spelling() {
    let mut vault = Vault::new();
    assert_eq!(vault.number("no", id("a")), "no1");
    let view = vault.now();
    let full = id("a").to_string();
    let others = [
        "",
        "n",
        "no",
        "1",
        "no0",
        "no01",
        "no+1",
        "no-1",
        "no 1",
        " no1",
        "no1 ",
        "no1\n",
        "no1.0",
        "NO1",
        "No1",
        "nо1",  // a Cyrillic о
        "no１", // a full-width 1
        "no18446744073709551616",
        "no18446744073709551617",
        full.as_str(),
    ];
    for word in others {
        assert_eq!(Gate::resolve_model_id(&view, word), None, "{word:?}");
        assert_eq!(Gate::resolve_model_place(&view, word), None, "{word:?}");
    }
    for prefix in ["", "No", "n1", "no1", "no ", "n-o", "né"] {
        let plan = Gate::number_subject(&view, prefix, id("b"), home());
        assert_eq!(plan, None, "{prefix:?}");
    }
}

/// Rows come to another copy in any order, so every part of them is read here: a token names its own thing or none,
/// and a thing that has half of its pair is given no second number.
#[test]
fn no_part_of_the_rows_names_another_thing() {
    let mut vault = Vault::new();
    let named = [("no1", id("a")), ("tn1", id("b")), ("no2", id("c"))];
    for (word, thing) in named {
        assert_eq!(vault.number(&word[..2], thing), word);
    }
    let whole = vault.now().every_row();
    assert_eq!(whole.len(), 8);
    for part in 0..1_u32 << whole.len() {
        let came = whole
            .iter()
            .enumerate()
            .filter(|(at, _)| part >> at & 1 == 1);
        let here = Rows(came.map(|(_, row)| row.clone()).collect());
        for (word, thing) in named {
            let (long, short) = (here.has_long(word), here.short(word).is_some());
            let stands = long && short;
            assert_eq!(Gate::resolve_model_id(&here, word), stands.then_some(thing));
            assert_eq!(
                Gate::model_id(&here, thing).as_deref(),
                stands.then_some(word)
            );
            if long || short {
                let plan = Gate::number_subject(&here, &word[..2], thing, home());
                assert_eq!(plan, stands.then(Batch::new));
            }
        }
        let next = Gate::number_subject(&here, "no", id("new"), home());
        let has_high = here.0.contains_key(&RowKey::new(NUMBER, "no"));
        let expected = match (has_high, here.has_long("no1") || here.has_long("no2")) {
            (true, _) => Some("no3"),
            (false, true) => None,
            (false, false) => Some("no1"),
        };
        assert_eq!(next.as_ref().map(given).as_deref(), expected);
    }
}

#[test]
fn a_row_that_does_not_fit_gives_no_name_and_no_number() {
    let mut vault = Vault::new();
    let (a, new) = (id("a"), id("new"));
    vault.number("no", a);
    vault.number("no", id("b"));
    let whole = Rows(vault.now().every_row().into_iter().collect());
    let plan = |rows: &Rows, prefix, thing| Gate::number_subject(rows, prefix, thing, home());
    let (long, high) = (RowKey::new(LONG, "no1"), RowKey::new(NUMBER, "no"));
    let (short, other) = (whole.short("no1").unwrap(), whole.short("no2").unwrap());

    // `key` holds a row of another kind, or a body that does not read.
    let spoil = |key: &RowKey| {
        let (mut of_another_kind, mut unread) = (whole.clone(), whole.clone());
        of_another_kind.0.get_mut(key).unwrap().kind = Name::new("gate.receipt");
        unread.0.get_mut(key).unwrap().body = vec![];
        [of_another_kind, unread]
    };
    let mut crossed = whole.clone();
    crossed.0.insert(short.clone(), whole.0[&other].clone());
    crossed.0.insert(other, whole.0[&short].clone());
    for rows in [spoil(&long), spoil(&short)]
        .concat()
        .iter()
        .chain([&crossed])
    {
        assert_eq!(Gate::resolve_model_id(rows, "no1"), None);
        assert_eq!(Gate::model_id(rows, a), None);
        assert_eq!(plan(rows, "no", a), None);
    }

    // A whole pair under a second spelling of a token, or under the places' prefix, is no pair of a thing.
    for word in ["no01", "no", "sp1"] {
        let mut planted = whole.clone();
        let named_a = whole.0[&long].clone();
        planted.0.insert(RowKey::new(LONG, word), named_a);
        let token = Draft::in_form(short.clone(), SHORT, home(), &word.to_string());
        planted.put(token.unwrap(), &stamp(2));
        assert_eq!(Gate::resolve_model_id(&planted, word), None);
        assert_eq!(Gate::resolve_model_place(&planted, word), None);
        assert_eq!(Gate::model_id(&planted, a), None);
        assert_eq!(plan(&planted, "no", a), None);
    }

    // A high water that does not read, or is behind a number that was given.
    let mut behind = whole.clone();
    let first = Draft::in_form(high.clone(), NUMBER, home(), &NonZeroU64::MIN);
    behind.put(first.unwrap(), &stamp(2));
    for rows in spoil(&high).iter().chain([&behind]) {
        assert_eq!(plan(rows, "no", new), None);
        assert_eq!(Gate::resolve_model_id(rows, "no1"), Some(a));
    }

    // One thing has one token, whatever prefix it is offered under.
    assert_eq!(plan(&whole, "tn", a), None);
}

/// A view of one row at a time and of the kept index: a table read whole ends the test.
struct Flat(Snapshot);

impl View for Flat {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key)
    }
    fn scan(&self, table: &Name, _prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        panic!("{table} is read whole");
    }
    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        assert_eq!(limit, 1);
        self.0.scan_range(table, from, to, limit)
    }
    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        self.0.indexed(index, key)
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

#[test]
fn a_number_is_given_without_reading_a_table_whole() {
    let mut vault = Vault::new();
    let (a, b) = (id("a"), id("b"));
    let plan = |vault: &Vault, thing| Gate::number_subject(&Flat(vault.now()), "no", thing, home());
    for thing in [a, b] {
        let batch = plan(&vault, thing).unwrap();
        vault.land(batch).unwrap();
        assert_eq!(plan(&vault, thing), Some(Batch::new()));
    }
    // The half that is left of a pair is found by the index too.
    let rows = Rows(vault.now().every_row().into_iter().collect());
    let short = rows.short("no1").unwrap();
    vault.land(Batch::new().delete(short)).unwrap();
    assert_eq!(plan(&vault, a), None);
    assert_eq!(Gate::resolve_model_id(&Flat(vault.now()), "no1"), None);
    assert_eq!(given(&plan(&vault, id("c")).unwrap()), "no3");
}

#[test]
fn an_erase_leaves_the_number_taken_and_no_word_of_the_thing() {
    let cx = by_the_owner();
    let mut vault = Vault::new();
    let first = note(&mut vault, "first");
    let key = entity_key(first);
    assert_eq!(vault.number("no", first.0), "no1");
    let (_, begun) = erase_begin(&vault.now(), &cx, &key).unwrap();
    vault.land(begun).unwrap();
    let gone = purge(&vault.now(), &cx, &key).unwrap();
    vault.land(gone).unwrap();

    let view = vault.now();
    assert_eq!(view.get(&key), None);
    let rows: Vec<_> = view.raw_rows().filter(|(key, _)| is_ours(key)).collect();
    assert_eq!(rows.len(), 3);
    for (key, row) in rows {
        let stored = [key.key.clone(), row.to_stored()].concat();
        let label = LABEL.as_bytes();
        assert!(!stored.windows(label.len()).any(|bytes| bytes == label));
        // Every other copy takes the whole pair in, so the number is taken there too.
        admit_way_in(&view, key, WayIn::Arrival).unwrap();
        admit_way_in(&view, key, WayIn::RestoreFromBackup).unwrap();
    }
    let second = note(&mut vault, "second");
    assert_eq!(vault.number("no", second.0), "no2");
}

#[test]
fn a_backup_never_brings_a_number_back() {
    let kinds = core_decl().unwrap().kinds;
    let key = FileKey::generate();
    let custody = KeyCustody::default();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &custody,
        now: Moment(9),
        by: id("owner"),
        zones: &NO_ZONE,
    };
    let named = |tag| {
        let mut vault = Vault::new();
        let copy = storage_id_draft(id(tag), home());
        vault.land(Batch::new().put(copy)).unwrap();
        vault
    };
    let (a, b) = (id("a"), id("b"));
    let mut vault = named("one copy");
    assert_eq!(vault.number("no", a), "no1");
    let image = seal_image(
        &vault.now(),
        ImageForm::Backup,
        &kinds,
        &key,
        None,
        Moment(5),
    );
    let image = image.unwrap();
    assert_eq!(vault.number("no", b), "no2");

    // Over the live vault: what was given since the image stays given.
    let restored = restore_over_live(&vault.now(), &image, &key, &facts).unwrap();
    vault.writer.apply(restored.into_change(&stamp(9))).unwrap();
    for (word, thing) in [("no1", a), ("no2", b)] {
        assert_eq!(Gate::resolve_model_id(&vault.now(), word), Some(thing));
    }
    assert_eq!(vault.number("no", id("c")), "no3");

    // Into an empty place: the vault goes on from the image.
    let mut landed = named("another copy");
    let image = land_into_empty(&landed.now(), &image, &key, &facts).unwrap();
    landed.writer.apply(image.into_change(&stamp(9))).unwrap();
    assert_eq!(Gate::resolve_model_id(&landed.now(), "no1"), Some(a));
    assert_eq!(landed.number("no", b), "no2");
}

#[test]
fn the_last_number_is_given_and_none_after_it() {
    let mut vault = Vault::new();
    let last_but_one = NonZeroU64::new(u64::MAX - 1).unwrap();
    let high = Draft::in_form(RowKey::new(NUMBER, "no"), NUMBER, home(), &last_but_one);
    vault.land(Batch::new().put(high.unwrap())).unwrap();
    let last = id("the last");
    assert_eq!(vault.number("no", last), "no18446744073709551615");
    let view = vault.now();
    assert_eq!(Gate::number_subject(&view, "no", id("b"), home()), None);
    let again = Gate::number_subject(&view, "no", last, home());
    assert_eq!(again, Some(Batch::new()));
    assert_eq!(vault.number("tn", id("b")), "tn1");
}

/// The Owner's own read by key, and the view of a pack that lists the three kinds in what it hears.
#[test]
fn no_general_read_gives_the_rows() {
    let mut pack = Declaration::new(Name::new("curious"), Version::new(1, 0, 0));
    let own = Name::new("curious.row");
    pack.body = BodyForm::Compiled;
    pack.kinds = vec![KindDecl::new(own.clone(), own.clone(), Shape::Table)];
    pack.hears = vec![NUMBER, LONG, SHORT];
    let name = pack.name.clone();
    let mut vault = Vault::new();
    let tables = build_tables(&core_decl().unwrap(), &[pack], &vault.now()).unwrap();
    vault.writer.set_kinds(&tables.kinds).unwrap();
    let own_row = RowKey::new(own.clone(), "one");
    let draft = Draft::new(own_row.clone(), own, home(), b"its own".to_vec());
    vault.land(Batch::new().put(draft)).unwrap();
    let thing = note(&mut vault, "a note");
    vault.number("no", thing.0);
    let place = Gate::number_place(&vault.now(), home()).unwrap();
    vault.land(place).unwrap();

    let view = vault.now();
    let read = ReadState {
        snapshot: view.clone(),
        folded: Folded::empty(),
        tables: Arc::new(tables),
        verbs: Arc::new(VerbTable::default()),
        copy: CopyState {
            storage: id("copy"),
            joined: true,
        },
        machine: id("machine"),
        times: Times {
            recording: Moment(9),
            authority: Moment(9),
        },
    };
    let owner = Reader::Everything {
        reader: id("owner"),
        at: Moment(9),
    };
    let rows = view.every_row();
    let worlds = rows.iter().map(|(_, row)| row.place.world).collect();
    let scope = owner.value_over(&worlds);
    let to_the_pack = NarrowedView::new(&read, BodyOf::Pack(name), owner, Vec::new());
    // Each read does give what is there to be read.
    assert!(read_row(&view, &scope, &entity_key(thing)).is_some());
    assert!(to_the_pack.get(&own_row).is_some());

    let ours: Vec<_> = rows.iter().filter(|(key, _)| is_ours(key)).collect();
    assert_eq!(ours.len(), 6);
    for (key, row) in ours {
        assert_eq!(read_row(&view, &scope, key), None);
        assert_eq!(to_the_pack.get(key), None);
        assert!(to_the_pack.scan(&key.table, b"").is_empty());
        assert!(to_the_pack.scan_range(&key.table, b"", None, 9).is_empty());
        for filed in (LONG_BY_NAMED.keys)(row) {
            let found = to_the_pack.indexed(&LONG_BY_NAMED, &filed);
            assert!(found.is_none_or(|rows| rows.is_empty()));
        }
    }
}

/// Two machines that both number things before they hear of each other. The tick has one machine do it; if two did,
/// no token would name one thing on one of them and another on the other.
struct Machine {
    rows: Rows,
    name: Id,
    clock: u64,
}

impl two_copies::Apart for Machine {
    type Copy = Machine;
    type Move = (bool, u8);
    type Sent = Rows;
    type Shown = Rows;

    fn start() -> (Machine, Machine) {
        let machine = |tag| Machine {
            rows: Rows::default(),
            name: id(tag),
            clock: 0,
        };
        (machine("one"), machine("two"))
    }

    fn moves() -> BoxedStrategy<(bool, u8)> {
        (any::<bool>(), 0..6_u8).boxed()
    }

    fn make(copy: &mut Machine, (note, thing): &(bool, u8)) {
        let prefix = if *note { "no" } else { "tn" };
        copy.clock += 1;
        let stamp = Stamp {
            machine: copy.name,
            ..stamp(copy.clock)
        };
        let batch = Gate::number_subject(&copy.rows, prefix, id(&thing.to_string()), home());
        for draft in batch.iter().flat_map(drafts) {
            copy.rows.put(draft, &stamp);
        }
    }

    fn send(copy: &Machine) -> Rows {
        copy.rows.clone()
    }

    fn receive(copy: &mut Machine, sent: &Rows) {
        let kinds = core_gate::kinds::kinds();
        for (key, arriving) in &sent.0 {
            let Some(held) = copy.rows.get(key) else {
                copy.rows.0.insert(key.clone(), arriving.clone());
                continue;
            };
            let kind = kinds.iter().find(|kind| kind.name == arriving.kind);
            let rule = rule_for(kind, &key.table, MergeRule::LaterStamp);
            match merge_rows(rule, key, &held, arriving).unwrap() {
                Merged::Keep => {}
                Merged::Take(row) => drop(copy.rows.0.insert(key.clone(), row)),
                Merged::SetAside { .. } => panic!("a row of a plain table is not set aside"),
            }
        }
    }

    fn shown(copy: &Machine) -> Rows {
        copy.rows.clone()
    }

    fn rules(copy: &Machine) -> Result<(), String> {
        for thing in (0..6_u8).map(|thing| id(&thing.to_string())) {
            let Some(word) = Gate::model_id(&copy.rows, thing) else {
                continue;
            };
            let named = Gate::resolve_model_id(&copy.rows, &word);
            claim(named == Some(thing), "a token names what has it")?;
        }
        for (word, _) in copy.rows.scan(&LONG, b"") {
            let word = String::from_utf8(word).unwrap();
            let Some(thing) = Gate::resolve_model_id(&copy.rows, &word) else {
                continue;
            };
            let has = Gate::model_id(&copy.rows, thing);
            claim(has == Some(word), "what a token names has that token")?;
        }
        Ok(())
    }
}

join!(h2_two_machines_that_number_apart_agree_when_they_meet: two_copies::converge::<Machine>());

/// The number `no1`, planned for many things from one state: the batches land in any order, and again.
struct FirstNumber;

impl used_once::UsedOnce for FirstNumber {
    type Held = Vault;
    type Taker = u8;
    type Outcome = String;

    fn fresh() -> Vault {
        Vault::new()
    }

    fn takers() -> BoxedStrategy<u8> {
        (0..6_u8).boxed()
    }

    fn take(held: &mut Vault, taker: &u8) -> Option<String> {
        let thing = id(&taker.to_string());
        let batch = Gate::number_subject(&Rows::default(), "no", thing, home()).unwrap();
        let before = held.now().every_row();
        if let Err(word) = held.land(batch) {
            assert_eq!(word, words::STALE);
            assert_eq!(held.now().every_row(), before);
        }
        Gate::model_id(&held.now(), thing)
    }
}

join!(h3_one_thing_gets_the_first_number: used_once::at_most_one::<FirstNumber>());
