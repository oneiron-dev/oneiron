//! The notes pack in a real vault (DESIGN.md 4.3 item 16: "A real vault in a temporary folder for
//! its tests, through the same Gate, with the core and itself and nothing else").
//!
//! A host's test. It sees the pack (`declaration()`, `body()`, its names and forms) and the Gate
//! only through the base host (`open`, `call`, `tick`, a caller's proof), and every row it writes
//! goes through a verb. Each sentence of the brief is a test of its own, in a vault of its own
//! (start A, a store folder and a keystore folder in a temporary directory). The machine, the
//! Owner's calls, the ticks, the second person and the scan of the stored rows are `proofs-host`'s.
//! The steps the host had to take between the install and the first call are in `NOTES.md`, part
//! "In a real vault".

use core_grant::HolderPerson;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_gate::core_body::part_a::memory::{self as memory_verbs, SearchHit, SearchQuery};
use core_gate::core_body::part_a::pack::{CatalogueAnswer};
use core_gate::{CallAnswer, Gate, Receipt, ReceiptEnd};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::RecordId;
use core_pack_api::{ActInput, PlaceFrom};
use core_pack::PackState;
use core_people::PersonId;
use core_pack_api::base::register::{Name};
use core_pack_api::rows::scope::Place;
use core_secret::KeyHandle;
use proofs_test_client::forms::{ArchiveArgs, ArchiveOutput, FindArgs, ListArgs, NoteFound, NoteSeen, PutArgs, PutOutput};
use proofs_test_client::{PACK, body, declaration, kinds, verbs};
use proofs_host::{Build, Vault, decode, done, refused_with_receipt};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("notes.real_vault_test");

/// The note most tests put.
const SEEDS: &str = "buy seeds for the tomatoes";

/// A world of the vault for content. No notion makes worlds (gate-g6-4); any id names one.
fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// The place of the vault's own rows, where the walk calls the core's people, grant, pack and
/// check-in verbs.
fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// The output of a call that must be done, read as its form.
fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the act was not applied: {other:?}"),
    }
}

/// Where a verb of the core reads its place from: Pack's install verbs from their declaration
/// (`core_pack::declaration_part`), the others as `core_gate::core_body` declares them (a host
/// learns it from the code: no verb lists it; TRIAL[gate-j1-13]).
fn place_from(verb: &Name) -> PlaceFrom {
    if let Some(v) = core_pack::declaration_part().verbs.into_iter().find(|v| &v.name == verb) {
        return v.place;
    }
    if [memory_verbs::ERASE, memory_verbs::PUT_RECORD, memory_verbs::ARCHIVE, memory_verbs::DELETE].contains(verb) {
        PlaceFrom::Input
    } else {
        PlaceFrom::Call
    }
}

/// One host on one machine: a vault of start A in a temporary folder, its build the core and the
/// notes pack and nothing else (`proofs_host::Vault`), and the Owner's id once the install told it.
/// Who calls is `None` for the Owner, or the key of a person on a device of their own.
struct Host {
    vault: Vault,
    owner: Option<PersonId>,
}

impl Host {
    /// `open` on an empty folder: the first commit and the rooting commit of start A.
    fn open() -> Host {
        Host { vault: Vault::open(Build::default().with_pack(declaration(), body())), owner: None }
    }

    fn gate(&mut self) -> &Gate {
        self.vault.host().gate()
    }

    fn now(&self) -> u64 {
        self.vault.now()
    }

    /// One call: `args` inside the frame, the place in the frame only for a verb that reads it
    /// from the input.
    fn call_bytes(&mut self, who: Option<KeyHandle>, verb: &Name, args: Vec<u8>, place: Place) -> CallAnswer {
        let from = place_from(verb);
        self.vault.call(who, verb.clone(), ActInput { place: (from == PlaceFrom::Input).then_some(place), args, ..ActInput::default() }, place)
    }

    fn call<T: Serialize>(&mut self, who: Option<KeyHandle>, verb: &Name, form: &T, place: Place) -> CallAnswer {
        self.call_bytes(who, verb, postcard::to_allocvec(form).expect("a test's form encodes"), place)
    }

    // -----------------------------------------------------------------------------------------
    // The core's verbs, as the host calls them
    // -----------------------------------------------------------------------------------------

    /// `pack.install` with the pack's declaration; the Owner's person id kept from its receipt.
    fn install(&mut self) -> CatalogueAnswer {
        let (output, receipt) = done(self.call_bytes(None, &core_pack::verbs::INSTALL, declaration().encode(), vault_place()), &core_pack::verbs::INSTALL);
        self.owner = receipt.actor.as_person();
        decode(&output)
    }

    fn by_name(&mut self, verb: &Name) -> CallAnswer {
        self.call(None, verb, &PACK, vault_place())
    }

    /// What the host does between the install and the first call of the pack's verbs: nothing. The Owner's hold of
    /// code is off by default, so code an install brings is in force at once and its answer warns that its own tests
    /// have not passed yet; a lift of the hold afterwards finds nothing held and writes nothing.
    fn install_and_make_active(&mut self) {
        let installed = self.install();
        assert_eq!(installed.row.map(|r| r.state), Some(PackState::Active), "code an install brings runs at once");
        assert_eq!(installed.warnings, vec![core_pack_api::decls::pack::warnings::CODE_NOT_TESTED_YET]);
        let lifted: CatalogueAnswer = done_as(self.by_name(&core_pack::verbs::LIFT_HOLD));
        assert_eq!(lifted.warnings, vec![core_pack_api::decls::pack::warnings::NOTHING_WAS_HELD]);
    }

    fn put(&mut self, who: Option<KeyHandle>, text: &str) -> (PutOutput, Receipt) {
        self.put_at(who, home(), text)
    }

    fn put_at(&mut self, who: Option<KeyHandle>, place: Place, text: &str) -> (PutOutput, Receipt) {
        let (output, receipt) = done(self.call(who, &verbs::PUT, &PutArgs { text: text.into() }, place), &verbs::PUT);
        (decode(&output), receipt)
    }

    fn list(&mut self, who: Option<KeyHandle>, count: Option<u32>) -> Vec<NoteSeen> {
        done_as(self.call(who, &verbs::LIST, &ListArgs { count }, home()))
    }

    fn find(&mut self, who: Option<KeyHandle>, words: &str) -> Vec<NoteFound> {
        done_as(self.call(who, &verbs::FIND, &FindArgs { words: words.into(), count: None }, home()))
    }

    /// The core's own plain search, as the Owner.
    fn core_search(&mut self, words: &str) -> Vec<SearchHit> {
        let query = SearchQuery {
            words: Some(words.into()),
            vector: None,
            tables: vec![core_pack_api::rows::memory::TABLE_RECORD],
            limit: 0,
            inside: Vec::new(),
        };
        done_as(self.call(None, &memory_verbs::SEARCH, &query, home()))
    }

    /// A second person let in by the Owner the real way, with a key on their own device and no Grant.
    fn let_in(&mut self, label: &str) -> (PersonId, KeyHandle) {
        let let_in = self.vault.let_in(label, None);
        (let_in.person, let_in.key)
    }
}

fn texts(seen: &[NoteSeen]) -> Vec<&str> {
    seen.iter().map(|n| n.text.as_str()).collect()
}

// ---------------------------------------------------------------------------------------------
// Before the install, and the install
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// As the Owner: put, list, find, the receipt, the hook
// ---------------------------------------------------------------------------------------------

/// WHAT: DESIGN.md 4.3 item 5: "It searches through the core's indexes and ranks what the core
/// hands it"; item 4: a count or a score is narrowed as a row is (A19).
/// WHAT HAPPENED: `notes.note.find` answers no hit. The body searches with
/// `core_memory::narrowed::plain_search` over the index rows its view gives, and the Gate's view
/// gives a pack's body no row of a table under `memory.index`, so there is no posting to read. The
/// same with the stand-in scope the body had before (notes-2): `core_memory::plain_search` reads
/// the index through the same view. The note's index entries ARE in the store (the core's own
/// search finds the note: `the_cores_own_search_finds_the_note_with_the_packs_body_switched_off`).
/// WHERE: `crates/gate/src/view.rs` `NarrowedView::memory_admits` (its last `false`: "The index's
/// rows are never given to a pack's body", TRIAL[gate-g3-27]) x `crates/memory/src/narrowed.rs`
/// `plain_search` (TRIAL[memory-21]).
/// KIND: JOIN. Mend (Memory's notes, third pass, item 6): one arm in `memory_admits` for a table
/// under `memory.index`: `core_memory::index::entry_admitted(&scope, key, row)` for every reader.
/// MENDED (J7-C): the view gives index rows by `core_memory::index::entry_admitted`.
#[test]
fn as_the_owner_put_then_find_gives_the_note_back() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (put, _) = h.put(None, SEEDS);
    let found = h.find(None, "tomatoes");
    assert_eq!(found.iter().map(|f| f.note.note).collect::<Vec<_>>(), [put.note], "find gives the note");
    assert!(found[0].score > 0.0);
}

/// WHAT: DESIGN.md 4.2 item 1 and 4.3 item 5: a pack keeps rows of Memory's shape with what the
/// core indexes of them; 4.3 item 4: it reads through a view narrowed to what the caller may see.
/// WHAT HAPPENED: the second `notes.note.put` at one place is refused `gate.stale` ("the row
/// `memory.index.words.count` is no longer as expected"), and again on every new call. Memory's
/// `put_record` writes the shared word count of the note's partition (table, place, level) and
/// expects it as it read it; the Gate's view withholds every index row from a pack's body, so the
/// body reads the count as absent and expects it absent; after the first note it is there.
/// WHERE: `crates/gate/src/view.rs` `NarrowedView::memory_admits` (index rows never given,
/// TRIAL[gate-g3-27]) x `core_memory::put_record` (`crates/memory/src/index/upkeep.rs`, the
/// shared count read through the view it is handed); refused at the write, `crates/gate/src/call.rs`
/// `write` (`gate.stale`). The pack's own bench (`src/tests.rs`) hands a plain snapshot and never
/// meets it.
/// KIND: JOIN, with a point of the design behind it: memory-21's mend gives a count row only where
/// the reader sees its whole partition, so a writer who may not see every row of its partition
/// still cannot keep the shared count. Who updates a shared count for a body is not said.
/// MENDED (J7-C): the view gives the count to a reader who sees its whole partition (the Owner
/// here), so the upkeep expects the count it writes over. What stays: a writer who sees the
/// partition only through a window is still refused (TRIAL[gate-j7c-1]).
// TRIAL[notes-21]: mended for a writer who sees the partition whole (gate-j7c-1); a writer with a windowed sight of it keeps one note per place and level.
#[test]
fn a_second_note_at_the_same_place_lands() {
    let mut h = Host::open();
    h.install_and_make_active();
    h.put(None, "first");
    h.put(None, "second");
    assert_eq!(texts(&h.list(None, None)), ["second", "first"]);
}

/// WHAT: DESIGN.md 4.2 item 2 (a verb says how it is undone: `put` is undone by
/// `notes.note.archive`) and 4.4 ("Destroy a row except through the core's archive, delete and
/// erase"): the body archives through Memory's own move.
/// WHAT HAPPENED: `notes.note.archive` is refused `gate.not_your_table` ("the pack notes writes only
/// kinds it declared; memory.archive_mark is core's"). Memory's `archive` answers a row of Memory's
/// own kind `memory.archive_mark`; the Gate lets a pack's batch hold Memory's side rows only for a
/// lineage and index entries beside a row of the pack's own. So the declared undo of `put` never runs.
/// WHERE: `crates/gate/src/commit/check.rs` `check_put` (TRIAL[gate-g5-12]) x `core_memory::archive`.
/// KIND: JOIN. The pack's first pass predicted it: a `Batch` does not say which move made a row.
/// MENDED (J7-C): the check lets through the archive mark and the index upkeep Memory's archive
/// makes for a row in a table of the pack's kinds; the row's own kind is not read (gate-j7c-2).
// TRIAL[notes-17]: mended at the check by Memory's keys (gate-j7c-2); the archived row's kind is told only once call.rs hands the check the store.
#[test]
fn archive_the_declared_undo_of_put_takes_the_note_out_of_list() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (put, _) = h.put(None, SEEDS);
    let archived: ArchiveOutput = done_as(h.call(None, &verbs::ARCHIVE, &ArchiveArgs { note: put.note }, home()));
    assert_eq!(archived.note, put.note);
    assert!(h.list(None, None).is_empty(), "an archived note is not listed");
}

// ---------------------------------------------------------------------------------------------
// A person without the power
// ---------------------------------------------------------------------------------------------

/// A second person, Ben, let in by the Owner with a key on his own device and given no Grant.
/// Unlike the walk, the second actor here is a person, not a machine: in start A the Owner can
/// invite, accept for him and enrol his key (NOTES-J1, "Can a second person live in a vault").
#[test]
fn a_call_by_a_person_without_the_power_is_refused_with_grants_word() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (ben, key) = h.let_in("Ben");
    let seq = h.gate().seq();
    let (refusal, receipt) = refused_with_receipt(h.call(Some(key), &verbs::PUT, &PutArgs { text: "ben's note".into() }, home()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{}", refusal.why);
    let receipt = receipt.expect("a refusal after the proof leaves its receipt");
    assert_eq!((receipt.actor, receipt.end, receipt.verb.clone()), (Holder::person(ben), ReceiptEnd::Refused, verbs::PUT));
    assert_eq!(h.gate().seq(), seq + 1, "one commit: the refusal's receipt alone");
    assert!(h.list(None, None).is_empty(), "no note was written");
    let (refusal, _) = refused_with_receipt(h.call(Some(key), &verbs::LIST, &ListArgs::default(), home()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "a read needs its power too");
}

// ---------------------------------------------------------------------------------------------
// The Setting, the job
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Switched off, erased, removed
// ---------------------------------------------------------------------------------------------

#[test]
fn the_cores_own_search_finds_the_note_with_the_packs_body_switched_off() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (put, _) = h.put(None, SEEDS);
    done(h.by_name(&core_pack::verbs::SWITCH_OFF), &core_pack::verbs::SWITCH_OFF);
    let hits = h.core_search("tomatoes");
    assert_eq!(hits.iter().map(|hit| hit.key.clone()).collect::<Vec<_>>(), [core_pack_api::rows::memory::record_key(RecordId(put.note))]);
    assert_eq!(hits[0].row.kind, kinds::NOTE);
    assert!(hits[0].score > 0.0);
}
