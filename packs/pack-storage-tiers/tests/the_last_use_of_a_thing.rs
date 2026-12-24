//! The last use of a thing (objective 52, row `the-last-use-of-a-thing-is-fed-by-the-acts-that-open-it`): the entry
//! that fills the core's port `store.tier_of` is `storage.tier_for_the_core`, and `storage.where` is not offered; an
//! act that is handed a thing uses it, and the core keeps that use through a close and an open; the Store's own reads,
//! a search that did not return a thing and a walk that only read its row leave its last use as it was; an erased thing
//! has none.

use core_gate::core_body::part_a::memory::{READ_ROW, SEARCH, SearchHit, SearchQuery, SeenRow};
use core_gate::tables::keys::COMPACTION_THRESHOLD_BYTES;
use core_gate::tier_of::use_key;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::tier_of::{ASKED, Asked, PAGE, PORT, Space, Spot, TOLD};
use pack_storage_tiers::tiers::{Tiers, WARM};
use proofs_host::linking_pack::{WALK, link, linking, node};
use proofs_host::tier_of::{DAY_MS, Recorder, stand_in};
use proofs_host::{Build, Vault, log_place, refused};

/// Words no other row of these vaults holds.
const WORDS: &str = "quorvath mindlewick sarrowfen";

fn in_world(name: &str) -> Place {
    Place::whole_world(Id::of(
        Purpose::new("storage.test_world"),
        &[name.as_bytes()],
    ))
}

/// The Owner's act that is handed the row of `thing`.
fn read(v: &mut Vault, thing: &RowKey, place: Place) {
    let seen: Option<SeenRow> = v.owner(READ_ROW, thing, place);
    assert_eq!(seen.map(|seen| seen.key).as_ref(), Some(thing));
}

/// The names of the files of rows the closed vault's journal names (a compaction writes one).
fn files_of_rows(v: &mut Vault) -> Vec<String> {
    v.close();
    let listed = v.machine.unpacked().listed.into_iter();
    let of_rows = listed.filter(|file| !file.made_from_rows && !file.of_words);
    let names = of_rows.map(|file| file.name).collect();
    v.reopen();
    names
}

#[test]
fn the_port_is_filled_by_storage_tier_for_the_core_and_storage_where_is_not_offered() {
    let (entry, report) = (
        Name::new("storage.tier_for_the_core"),
        Name::new("storage.where"),
    );
    let (code_mode, storage) = (
        pack_code_mode::declaration(),
        pack_storage_tiers::declaration(),
    );
    let fills = |verb: &&core_pack_api::VerbDecl| {
        verb.fills
            .as_ref()
            .is_some_and(|line| (&line.port, &line.operation) == (&PORT, &PAGE))
    };
    let filling: Vec<_> = storage.verbs.iter().filter(fills).collect();
    let [filler] = filling.as_slice() else {
        panic!("one entry fills the port: {filling:?}");
    };
    assert_eq!(
        (&filler.name, &filler.input, &filler.output),
        (&entry, &ASKED, &TOLD)
    );
    assert!(storage.verbs.iter().all(|verb| verb.name != report));

    let build = Build::default()
        .with_pack(code_mode.clone(), pack_code_mode::body())
        .with_pack(storage.clone(), pack_storage_tiers::body())
        .with_javascript(100_000_000);
    let mut v = Vault::open(build);
    v.install(&code_mode);
    v.install(&storage);
    v.never_ask_for_reversible_work();
    // The core asks the entry: a large file unused for 200 days is told cool by the shipped policy.
    let film = stand_in(
        "notes.file",
        "film",
        8 << 20,
        200,
        Tiers::shipped().pairs(WARM, false),
        in_world("home"),
    );
    let space = |spot, size| Space {
        spot,
        size,
        fill: 1 << 20,
    };
    let page = Asked {
        things: vec![core_pack_api::tier_of::Thing { file: true, ..film }],
        spaces: vec![space(Spot::Memory, 1 << 30), space(Spot::Folder, 1 << 40)],
    };
    let mut mover = Recorder::default();
    assert_eq!(v.ask_tier_of(&page, &mut mover), Ok(1), "{mover:?}");
    // Nobody calls either name: the entry is the core's alone, and the report is no verb of the vault.
    let by_name = refused(v.owner_answer(entry.clone(), &page, log_place()));
    assert_eq!(by_name.word, core_gate::words::NO_SUCH_VERB);
    assert!(by_name.why.contains("only the core calls"), "{by_name:?}");
    let asked = refused(v.owner_answer(report.clone(), &page, log_place()));
    assert_eq!(asked.word, core_gate::words::NO_SUCH_VERB);
    assert!(asked.why.contains("no verb storage.where"), "{asked:?}");
}

#[test]
fn an_acts_read_is_kept_as_last_use_through_a_close_and_an_open() {
    let mut v = Vault::open(Build::default());
    let home = in_world("home");
    let thing = v.keep_record(WORDS, home);
    let written = Moment(v.now());
    assert_eq!(
        v.last_use_of(&thing),
        Some(written),
        "the act that wrote it"
    );

    v.machine.later(2 * DAY_MS);
    read(&mut v, &thing, home);
    let opened = Moment(v.now());
    assert_eq!(
        v.last_use_of(&thing),
        Some(opened),
        "the act that was handed it"
    );

    v.machine.later(DAY_MS);
    v.reopen();
    assert_eq!(
        v.last_use_of(&thing),
        Some(opened),
        "after a close and an open"
    );
}

#[test]
fn the_stores_own_reads_and_a_search_that_did_not_return_it_leave_last_use_as_it_was() {
    let mut v = Vault::open(Build::default());
    let home = in_world("home");
    let thing = v.keep_record(WORDS, home);
    v.machine.later(2 * DAY_MS);
    read(&mut v, &thing, home);
    let opened = v.last_use_of(&thing);
    assert_eq!(opened, Some(Moment(v.now())));

    // An open reads the rows of the folder; a compaction reads them to write a file of rows.
    v.machine.later(2 * DAY_MS);
    let before = files_of_rows(&mut v);
    assert_eq!(v.last_use_of(&thing), opened, "an open");
    v.put_setting(COMPACTION_THRESHOLD_BYTES, Value::Int(1));
    v.ticks(8);
    let after = files_of_rows(&mut v);
    assert!(
        after.iter().any(|file| !before.contains(file)),
        "a compaction wrote a file of rows: {before:?}, then {after:?}"
    );
    assert_eq!(v.last_use_of(&thing), opened, "a compaction");

    // A search its words find, held to another World: it is not returned.
    let query = SearchQuery {
        words: Some(WORDS.to_owned()),
        vector: None,
        tables: Vec::new(),
        limit: 10,
        inside: vec![in_world("away")],
    };
    let hits: Vec<SearchHit> = v.owner(SEARCH, &query, home);
    assert!(hits.is_empty(), "{hits:?}");
    v.reopen();
    assert_eq!(
        v.last_use_of(&thing),
        opened,
        "a search that did not return it"
    );
}

/// Here the row IS read: a walk stands on it and hands its id and weight alone, and a search reads each hit back before
/// it returns it whole.
#[test]
fn a_row_a_search_read_and_did_not_return_is_no_use() {
    let (links, body) = linking();
    let mut v = Vault::open(Build::default().with_pack(links.clone(), body));
    v.install(&links);
    let home = in_world("home");
    let start = node(&mut v, "start", "where the walk begins", home);
    let thing = node(&mut v, "thing", WORDS, home);
    link(&mut v, &start, &thing, home);
    let written = v.last_use_of(&thing);
    assert!(written.is_some(), "the act that wrote it");

    v.machine.later(2 * DAY_MS);
    let id = |node: &RowKey| Id::from_stored(&node.key).expect("a node's key is its id");
    let reached: Vec<(Id, f32)> = v.owner(WALK, &EntityId(id(&start)), home);
    assert!(
        reached.iter().any(|(node, _)| *node == id(&thing)),
        "the walk stood on it: {reached:?}"
    );
    assert_eq!(
        v.last_use_of(&thing),
        written,
        "a walk that read it and did not return it"
    );

    let query = SearchQuery {
        words: Some(WORDS.to_owned()),
        vector: None,
        tables: Vec::new(),
        limit: 10,
        inside: Vec::new(),
    };
    let hits: Vec<SearchHit> = v.owner(SEARCH, &query, home);
    assert!(hits.iter().any(|hit| hit.key == thing), "{hits:?}");
    assert_eq!(
        v.last_use_of(&thing),
        Some(Moment(v.now())),
        "a search that read it and returned it"
    );
}

#[test]
fn an_erased_thing_has_no_last_use() {
    let mut v = Vault::open(Build::default());
    let home = in_world("home");
    let thing = v.keep_record(WORDS, home);
    v.machine.later(2 * DAY_MS);
    read(&mut v, &thing, home);
    v.reopen();
    let row = use_key(&thing);
    let kept = |v: &mut Vault| v.host().gate().store_snapshot().get(&row).is_some();
    assert!(kept(&mut v), "its last use is a row of the Store");

    // A use that waits, then the erase.
    v.machine.later(2 * DAY_MS);
    read(&mut v, &thing, home);
    v.erase(&thing, home);
    assert_eq!(v.last_use_of(&thing), None);
    assert!(!kept(&mut v), "the row of its last use went with it");
    let stored = v.stored_rows();
    assert!(stored.iter().all(|(key, _)| key != &row));
    v.reopen();
    assert_eq!(v.last_use_of(&thing), None);
}
