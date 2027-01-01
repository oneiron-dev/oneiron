#[path = "common/vault.rs"]
mod vault;

use core_gate::core_body::part_a::memory::{READ_ROW, SEARCH, SearchHit, SearchQuery, SeenRow};
use core_gate::tables::keys::COMPACTION_THRESHOLD_BYTES;
use core_gate::tier_of::use_key;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::tier_of::{ASKED, Asked, PAGE, PORT, TOLD, Thing};
use pack_storage_tiers::tiers::{Tiers, WARM};
use proofs_host::linking_pack::{WALK, link, linking, node};
use proofs_host::tier_of::{DAY_MS, Recorder, stand_in};
use proofs_host::{Build, Vault, log_place, refused};

const WORDS: &str = "quorvath mindlewick sarrowfen";

fn in_world(name: &str) -> Place {
    Place::whole_world(Id::of(
        Purpose::new("storage.test_world"),
        &[name.as_bytes()],
    ))
}

fn read(v: &mut Vault, thing: &RowKey, place: Place) {
    let seen: Option<SeenRow> = v.owner(READ_ROW, thing, place);
    assert_eq!(seen.map(|seen| seen.key).as_ref(), Some(thing));
}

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
    let storage = pack_storage_tiers::declaration();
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

    let mut v = vault::storage(Build::default());
    v.never_ask_for_reversible_work();
    let pairs = Tiers::shipped().pairs(WARM, false);
    let film = stand_in("notes.file", "film", 8 << 20, 200, pairs, in_world("home"));
    let page = Asked {
        things: vec![Thing { file: true, ..film }],
        ..Asked::default()
    };
    let mut mover = Recorder::default();
    assert_eq!(v.ask_tier_of(&page, &mut mover), Ok(1), "{mover:?}");
    for (name, why) in [
        (entry, "only the core calls"),
        (report, "no verb storage.where"),
    ] {
        let err = refused(v.owner_answer(name, &page, log_place()));
        assert_eq!(err.word, core_gate::words::NO_SUCH_VERB);
        assert!(err.why.contains(why), "{err:?}");
    }
}

fn opened() -> (Vault, RowKey, Place, Moment) {
    let mut v = Vault::open(Build::default());
    let home = in_world("home");
    let key = v.keep_record(WORDS, home);
    let written = Moment(v.now());
    assert_eq!(v.last_use_of(&key), Some(written));
    v.machine.later(2 * DAY_MS);
    read(&mut v, &key, home);
    let at = Moment(v.now());
    assert_eq!(v.last_use_of(&key), Some(at));
    (v, key, home, at)
}

fn search(v: &mut Vault, at: Place, inside: Vec<Place>) -> Vec<SearchHit> {
    let query = SearchQuery {
        words: Some(WORDS.to_owned()),
        vector: None,
        tables: Vec::new(),
        limit: 10,
        inside,
    };
    v.owner(SEARCH, &query, at)
}

#[test]
fn an_acts_read_is_kept_as_last_use_through_a_close_and_an_open() {
    let (mut v, key, _, at) = opened();
    v.machine.later(DAY_MS);
    v.reopen();
    assert_eq!(v.last_use_of(&key), Some(at));
}

#[test]
fn the_stores_own_reads_and_a_search_that_did_not_return_it_leave_last_use_as_it_was() {
    let (mut v, thing, home, at) = opened();
    let opened = Some(at);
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

    assert!(search(&mut v, home, vec![in_world("away")]).is_empty());
    v.reopen();
    assert_eq!(v.last_use_of(&thing), opened);
}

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
    assert_eq!(v.last_use_of(&thing), written);

    let hits = search(&mut v, home, vec![]);
    assert!(hits.iter().any(|hit| hit.key == thing), "{hits:?}");
    assert_eq!(v.last_use_of(&thing), Some(Moment(v.now())));
}

#[test]
fn an_erased_thing_has_no_last_use() {
    let (mut v, thing, home, _) = opened();
    v.reopen();
    let row = use_key(&thing);
    let kept = |v: &mut Vault| v.host().gate().store_snapshot().get(&row).is_some();
    assert!(kept(&mut v), "its last use is a row of the Store");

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
