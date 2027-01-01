//! The dreamer pack in a real, rooted vault through the base host and the real Gate (`proofs-host`): the pack is
//! compiled into the build with its one coded verb (`Build::with_pack`) and installed by the Owner with the core's own
//! verb. Each test is named for the part of a sentence of the gate it proves (the brief's section 6); the sentences
//! and halves that wait are NOT PASSED in `NOTES.md` with their needs. Two markers, each named for its need, show
//! what the core refuses today and turn the day the need lands; they pass no sentence.

use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput, STATE_CLAIM, StateClaimInput};
use core_gate::core_body::part_a::setting::{READ, SET, ValueInForce};
use core_gate::types::Receipt;
use core_pack::{CatalogueRow};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{HolderKind};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, Source, Stake};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActInput};
use pack_dreamer::{PACK, declaration, files, forms, jobs, keys, kinds, model, model_switch, note_fields, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

/// The pack compiled into the build with its body: the set-up of every test (nothing by hand).
fn opened() -> Vault {
    Vault::open(Build::default().with_pack(declaration(), pack_dreamer::body()))
}

/// Opened and installed by the Owner with the core's own verb.
fn vault() -> Vault {
    let mut vault = opened();
    vault.install(&declaration());
    vault
}

fn log_place() -> Place {
    core_vault::log::log_place()
}

/// A place of the vault's for content rows.
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("dreamer.tests"), &[b"home"]))
}

/// Every stored row, read from the closed store; the vault is opened again after the scan.
fn scan(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows
}

/// The pack's own row of the catalogue, with the stored row it was read from.
fn catalogue_row(vault: &mut Vault) -> (Row, CatalogueRow) {
    let key = core_pack::row_key(&PACK);
    let (_, row) = scan(vault).into_iter().find(|(at, _)| *at == key).expect("the pack has its catalogue row");
    let read = row.read::<CatalogueRow>().expect("a catalogue row in its stored form");
    (row, read)
}

/// No receipt names a name of the pack's, and none is an act of a pack (a pack with no body starts no act).
fn assert_nothing_of_the_pack(receipts: &[Receipt]) {
    for receipt in receipts {
        assert!(!receipt.verb.is_under(&PACK), "no act of a dreamer name: {}", receipt.verb);
        assert_ne!(receipt.actor.kind, HolderKind::Pack, "no act of a pack's own: {}", receipt.verb);
    }
}

fn owner_reads(vault: &mut Vault, key: &Name) -> ValueInForce {
    vault.owner(READ, key, log_place())
}

/// The job half of the sentence 6.1: a build that compiles the pack with its jobs and its agent opens, and the install
/// arms nothing. A job fires the moment it is armed, so the two wait for `dreamer.wakes.on`, which the Owner sets once
/// the Dreamer is admitted: until then no tick refuses a wake for want of anybody to wake.
#[test]
fn the_build_takes_the_dreamers_jobs_with_the_agent_and_no_wake_is_armed_before_the_owner_sets_the_switch() {
    let mut vault = vault();
    let declared: Vec<Name> = declaration().jobs.into_iter().map(|job| job.name).collect();
    assert_eq!(declared, [jobs::CONTINUOUS, jobs::SUGGEST]);
    assert_eq!(owner_reads(&mut vault, &keys::WAKES_ON).value, Value::Bool(false));
    let due = |vault: &mut Vault| {
        let rows = scan(vault).into_iter().filter(|(key, _)| key.table == core_schedule::TABLE_DUE);
        rows.filter_map(|(_, row)| core_schedule::DueRow::from_row(&row)).filter(|row| row.key().job.is_under(&PACK)).count()
    };
    assert_eq!(due(&mut vault), 0);
    assert!(vault.tick_after(8 * 24 * 60 * 60 * 1_000).receipts.iter().all(|receipt| !receipt.verb.is_under(&PACK)));
    vault.put_setting(keys::WAKES_ON, Value::Bool(true));
    vault.tick_reports(1);
    assert_eq!(due(&mut vault), 2);
}

/// NOT a part of the sentence 6.3 (that sentence needs a wake: G22, G30 and `dispatch.wake`). One of the four every
/// pack owes, the close, reopen and tick, shown on the declaration's keys: `dreamer.wake.wrap_after_ms` set to 1 by the Owner, and the model's switch
/// moved to its second position, hold across a close and a reopen; the ticks after the reopen owe nothing of this
/// pack; the pin in force is the same and every other key reads as before.
#[test]
fn the_declarations_keys_hold_across_a_close_and_a_reopen_and_a_tick_owes_nothing() {
    let mut vault = vault();
    assert_eq!(
        owner_reads(&mut vault, &keys::WAKE_WRAP_AFTER_MS).value,
        Value::Absent,
        "no wrap time before the set"
    );
    for (key, value) in [(keys::WAKE_WRAP_AFTER_MS, Value::Int(1)), (model_switch::KEY, Value::Name(model_switch::SECOND))] {
        let set = vault.set_signed(None, key, value);
        vault.done_or_confirmed(set, &SET);
    }
    let before: Vec<ValueInForce> = declaration().keys.iter().map(|key| owner_reads(&mut vault, &key.name)).collect();
    let pin = catalogue_row(&mut vault).1.pin_in_force();

    vault.reopen();
    let ticks = vault.tick_reports(4);
    assert!(ticks.iter().all(|t| t.refused.is_empty()), "the ticks after the reopen refuse nothing");
    assert_nothing_of_the_pack(&ticks.into_iter().flat_map(|t| t.receipts).collect::<Vec<_>>());
    assert_eq!(owner_reads(&mut vault, &keys::WAKE_WRAP_AFTER_MS).value, Value::Int(1), "the wrap time set to 1 holds after the reopen");
    let switched = owner_reads(&mut vault, &model_switch::KEY).value;
    assert_eq!(model::row_in_force(&switched).position, model_switch::SECOND, "the model's switch holds, and selects the second row of the table");
    let after: Vec<ValueInForce> = declaration().keys.iter().map(|key| owner_reads(&mut vault, &key.name)).collect();
    assert_eq!(after.iter().map(|r| (&r.value, r.mark)).collect::<Vec<_>>(), before.iter().map(|r| (&r.value, r.mark)).collect::<Vec<_>>(), "every key reads as before");
    assert_eq!(catalogue_row(&mut vault).1.pin_in_force(), pin, "the same pin is in force after the reopen");
}

// A note and a suggestion written as their writer owes them, through the core's Memory verbs. The writer is the
// Owner, not the Dreamer (the brought agent waits for G30; the writer of a pack's rows for CORE-WRITES-PACK-ROWS), so
// these prove the halves of the sentences 6 and 7 that the declared kinds and Memory's lineage carry, and no more.

/// The frame of one of Memory's own verbs: the verb reads its place from the input.
fn memory_frame_at<T: Serialize>(place: Place, args: &T) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

fn owner_memory_at<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, place: Place, verb: Name, args: &T) -> O {
    decode(&done(vault.owner_frame(verb.clone(), memory_frame_at(place, args), place), &verb).0)
}

/// A claim of Memory's own kind about `about`, stated by the Owner at `place`: a source a wake's rows are written
/// from. Its id is made from `origin`, never from its words.
fn claim_input(kind: Name, about: EntityId, predicate: Name, value: &str, origin: &[u8], written_from: Vec<RowKey>) -> StateClaimInput {
    StateClaimInput { kind, subject: about, predicate, value: value.into(), holds: Window::ALWAYS, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from, origin: origin.to_vec() }
}

fn owner_states_source(vault: &mut Vault, about: EntityId, (origin, value): (&[u8], &str), place: Place) -> RowKey {
    let claim = claim_input(Name::new("memory.claim"), about, Name::new("dreamer.tests_noted"), value, origin, Vec::new());
    owner_memory_at(vault, place, STATE_CLAIM, &claim)
}

/// Every file of the crate's folder, by its path from that folder, with its text (a file that is no text is skipped).
fn crate_files(folder: &std::path::Path, from: &std::path::Path, into: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(folder).expect("the crate's folder reads").map(|entry| entry.expect("an entry").path()) {
        if entry.is_dir() {
            crate_files(&entry, from, into);
        } else if let Ok(text) = std::fs::read_to_string(&entry) {
            into.push((entry.strip_prefix(from).expect("under the crate's folder").to_string_lossy().into_owned(), text));
        }
    }
}

/// The owner's word on the model: a grep of the crate finds each model's name in the one file of the table alone.
/// The names are read from the table itself, so this test's own text names none; the search is by each whole name
/// and by its family word (its leading letters), in any case, over every file of the crate's folder.
#[test]
fn a_grep_of_the_crate_finds_each_models_name_in_the_one_file_of_the_table_alone() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = Vec::new();
    crate_files(folder, folder, &mut all);
    assert!(all.iter().any(|(path, _)| path == "src/model.rs") && all.iter().any(|(path, _)| path == files::DREAMER) && all.iter().any(|(path, _)| path == "tests/dreamer/main.rs"), "the scan reads the crate: {} files", all.len());
    for row in &model::TABLE {
        let family: String = row.model.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_lowercase();
        assert!(family.len() >= 3, "the family word of a model's name is a word");
        for needle in [row.model.to_lowercase(), family] {
            let found: Vec<&str> = all.iter().filter(|(_, text)| text.to_lowercase().contains(&needle)).map(|(path, _)| path.as_str()).collect();
            assert_eq!(found, vec!["src/model.rs"], "the model of {} is named in the table's file alone", row.position);
        }
    }
}

// ---- The one coded pass, `dreamer.pass` (the model-call design, parts e and f) ----

/// A pass asked by `who` (the Owner when None) at `place`.
fn pass_by(vault: &mut Vault, who: Option<&LetIn>, rows: Vec<RowKey>, place: Place) -> core_gate::types::CallAnswer {
    let frame = ActInput { args: postcard::to_allocvec(&forms::PassAsked { rows }).expect("plain data"), ..ActInput::default() };
    vault.call(who.map(|w| w.key.clone()), verbs::PASS, frame, place)
}

/// Nothing of a pass stands: no row of the pack's kinds and no journalled request.
fn assert_nothing_written_or_journalled(vault: &mut Vault) {
    let stored = scan(vault);
    assert!(stored.iter().all(|(_, row)| !row.kind.is_under(&PACK)), "no row of the pack's kinds was written");
    assert!(stored.iter().all(|(key, _)| key.table.as_str() != "gate.intent"), "no request was journalled to leave");
}

/// A claim of Memory's own kind that is public: what a pass may take to any model.
fn owner_states_public(vault: &mut Vault, about: EntityId, origin: &[u8], value: &str) -> RowKey {
    let claim = claim_input(Name::new("memory.claim"), about, Name::new("dreamer.tests_noted"), value, origin, Vec::new());
    owner_memory_at(vault, home(), STATE_CLAIM, &StateClaimInput { level: level::PUBLIC, ..claim })
}

/// The refusals before the ask: no row, and a pass whose role binds no able offer (no model is installed), each
/// refuse with their word, write nothing and journal nothing. More rows than `dreamer.pass.rows_max` and more text
/// than `dreamer.pass.bytes_max` (each lowered by the Owner) are NOT refused: the pass reads them in pages and the
/// first page goes on to the model's binding. A private row among them refuses the pass at the fence, before any page.
#[test]
fn a_pass_refuses_no_row_and_a_model_not_bound_pages_more_rows_and_bytes_than_a_page_and_writes_nothing() {
    let mut vault = vault();
    let about = EntityId(vault.let_in("a person", None).person.0);
    let first = owner_states_public(&mut vault, about, b"source/bound-1", "godwit-first");
    let second = owner_states_public(&mut vault, about, b"source/bound-2", "godwit-second");
    let private = owner_states_source(&mut vault, about, (b"source/bound-3", "godwit-third"), home());
    assert_eq!(refused(pass_by(&mut vault, None, Vec::new(), home())).word, words::OVER_BOUND, "no row");
    let unbound = refused(pass_by(&mut vault, None, vec![first.clone(), second.clone()], home()));
    assert_eq!(unbound.word, words::MODEL_NOT_BOUND, "two shown rows within the bounds reach the model's binding: {unbound}");
    assert_eq!(refused(pass_by(&mut vault, None, vec![private.clone()], home())).word, words::ROUTE_NOT_PROVED);
    vault.put_setting(keys::PASS_ROWS_MAX, Value::Int(1));
    assert_eq!(refused(pass_by(&mut vault, None, vec![first.clone(), second.clone()], home())).word, words::MODEL_NOT_BOUND, "two rows over a page of one are paged, not refused");
    assert_eq!(refused(pass_by(&mut vault, None, vec![first.clone(), private], home())).word, words::ROUTE_NOT_PROVED, "judged whole, before the public page");
    vault.put_setting(keys::PASS_BYTES_MAX, Value::Int(4));
    assert_eq!(refused(pass_by(&mut vault, None, vec![first.clone()], home())).word, words::MODEL_NOT_BOUND, "a row's text over a page of four bytes is a page alone, not refused");
    assert_eq!(refused(pass_by(&mut vault, None, vec![first, second], home())).word, words::MODEL_NOT_BOUND, "two rows over a page of four bytes are paged, not refused");
    assert_nothing_written_or_journalled(&mut vault);
}

/// `dreamer.refused_places`: a pass at a world the Owner listed, by the beginning of its id, and a pass that reads a
/// row of it, are refused before the model's binding, also where every word is public. A list with an entry that is no
/// id refuses everywhere.
#[test]
fn a_pass_runs_nowhere_the_owner_refused_and_nowhere_at_all_while_the_list_cannot_be_read() {
    let mut vault = vault();
    let about = EntityId(vault.let_in("a person", None).person.0);
    let row = owner_states_public(&mut vault, about, b"source/place", "godwit-first");
    let mut word_with = |entries: Vec<Value>, place: Place| {
        vault.put_setting(keys::REFUSED_PLACES, Value::List(entries));
        refused(pass_by(&mut vault, None, vec![row.clone()], place)).word
    };
    let text = |text: &str| Value::Text(text.to_owned());
    let world = home().world.to_hex();
    let another = Id::of(Purpose::new("dreamer.tests"), &[b"another world"]).to_hex();
    assert_eq!(word_with(vec![text(&another)], home()), words::MODEL_NOT_BOUND);
    for entry in [&world, &world[..10], &world[2..14]] {
        assert_eq!(word_with(vec![text(&another), text(entry)], home()), words::PLACE_REFUSED, "{entry}");
    }
    for entry in [text("home"), text(""), Value::Int(1)] {
        assert_eq!(word_with(vec![entry], home()), words::PLACE_REFUSED);
    }
    assert_nothing_written_or_journalled(&mut vault);
}
