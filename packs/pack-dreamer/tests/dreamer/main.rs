//! The dreamer pack in a real, rooted vault through the base host and the real Gate (`proofs-host`): the pack is
//! compiled into the build with its one coded verb (`Build::with_pack`) and installed by the Owner with the core's own
//! verb. Each test is named for the part of a sentence of the gate it proves (the brief's section 6); the sentences
//! and halves that wait are NOT PASSED in `NOTES.md` with their needs. Two markers, each named for its need, show
//! what the core refuses today and turn the day the need lands; they pass no sentence.

use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput, READ_DOCUMENT, READ_ROW, STATE_CLAIM, SeenRow, StateClaimInput};
use core_gate::core_body::part_a::setting::{READ, SET, ValueInForce};
use core_gate::types::Receipt;
use core_grant::Reach;
use core_grant::rows::{GrantRow, TABLE_GRANT};
use core_memory::shapes::TABLE_DOCUMENT;
use core_pack::{CatalogueRow, PackState};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, HolderKind, pack_holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityBody, EntityId, Source, Stake, TABLE_ENTITY};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActInput, BodyForm, ContentHash};
use pack_dreamer::{PACK, declaration, files, findings, forms, jobs_when_a_job_names_its_verb, keys, kinds, model, model_switch, note_fields, suggestion_fields, verbs, words};
use proofs_host::{Build, LetIn, Machine, Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

mod pass;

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

/// Another place of the vault's, which a member given a reach at `home` does not reach.
fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("dreamer.tests"), &[b"elsewhere"]))
}

/// Every stored row, read from the closed store; the vault is opened again after the scan.
fn scan(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows
}

/// The tables (and kinds) of the stored rows that hold `bytes`; the vault is opened again after the scan.
fn holding(vault: &mut Vault, bytes: &[u8]) -> Vec<String> {
    let tables = vault.tables_holding(bytes);
    vault.reopen();
    tables
}

/// The keys of every stored row of which `pick` takes the table or the kind.
fn keys_where(vault: &mut Vault, pick: impl Fn(&Name) -> bool) -> Vec<RowKey> {
    scan(vault).into_iter().filter(|(key, row)| pick(&key.table) || pick(&row.kind)).map(|(key, _)| key).collect()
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

/// The sentence 6.1, its install half (the roster and the first firing wait for G30, G22 and `dispatch.wake`): the
/// pack installs with no body; its three kinds and its fourteen files are in the catalogue at the pin in force, each
/// file pinned by the hash and length of its bytes; every key is in force at its default with the NORMAL mark, the
/// model's switch at its first position; the install writes no row of the pack's kinds, arms nothing, adds nobody to
/// the vault's people and gives the pack no Grant; no name of the pack is a verb; the ticks after it run no act of a
/// pack and delete no row.
#[test]
fn the_pack_installs_with_no_body_its_kinds_keys_and_files_are_in_force_pinned_by_hash_nothing_is_written_or_armed_and_no_agent_is_there_yet() {
    let mut vault = opened();
    let of_people = |table: &Name| table.as_str().starts_with("people.");
    let (due_before, people_before) = (keys_where(&mut vault, |t| *t == core_schedule::TABLE_DUE), keys_where(&mut vault, of_people));
    assert!(!people_before.is_empty(), "the scan sees the vault's people (the Owner's own row) before the install");
    let rows_before: Vec<RowKey> = scan(&mut vault).into_iter().map(|(key, _)| key).collect();
    let install = vault.install(&declaration());
    assert!(install.refused.is_empty(), "the install refused nothing: {:?}", install.refused);

    let (row, read) = catalogue_row(&mut vault);
    assert_eq!(read.state, PackState::Active, "the pack is active");
    let pin = read.pin_in_force().expect("a pin in force");
    assert_eq!(pin.hash, declaration().content_hash(), "the pin in force is the declaration's own hash");
    let pinned = read.declaration(&pin.hash).expect("the catalogue holds the pinned declaration");
    assert_eq!(pinned.body, BodyForm::Compiled);
    assert_eq!(pinned.kinds.iter().map(|k| k.name.clone()).collect::<std::collections::BTreeSet<_>>(), [kinds::NOTE, kinds::FINDING, kinds::SUGGESTION].into(), "three kinds");
    assert!(pinned.jobs.is_empty() && pinned.agents.is_empty(), "no job, no agent");
    assert_eq!(pinned.verbs.iter().map(|v| v.name.clone()).collect::<Vec<_>>(), vec![verbs::PASS], "one verb: the pass");
    assert!(pinned.grant_asked.powers.iter().all(|p| p.as_str().starts_with("model.") || [verbs::PASS, powers::READ].contains(p)), "the Grant asked is model-routing's calls, and the pass with Memory's read for its pages");
    let found = (row, read);
    let table = model::table_text();
    let pass = pack_dreamer::body::PASS_TEXT;
    for (path, bytes) in files::ALL.into_iter().chain([(model::FILE, table.as_bytes()), (files::PASS, pass.as_bytes())]) {
        let file = core_pack::file_in_force(&PACK, Some(&found), path).expect("the file is in force at the pin");
        assert_eq!((file.pin.hash, file.file.hash, file.file.len), (pin.hash, ContentHash::of(bytes), bytes.len() as u64), "{path} is pinned by its bytes");
    }
    assert_eq!(pinned.files.len(), 15, "fifteen files, no more");

    for key in &declaration().keys {
        let in_force = owner_reads(&mut vault, &key.name);
        assert_eq!(in_force.value, key.default, "{} is in force at its default", key.name);
        assert_eq!(in_force.mark.map(|m| m.is_normal()), Some(true), "{} is NORMAL", key.name);
    }
    assert_eq!(owner_reads(&mut vault, &model_switch::KEY).value, Value::Name(model_switch::FIRST), "the model's switch stands at its first position");
    assert_eq!(declaration().keys.len(), 24);

    for name in declaration().kinds.iter().map(|k| k.name.clone()).chain(jobs_when_a_job_names_its_verb().0.into_iter().map(|j| j.name)).chain([keys::WAKE_WRAP_AFTER_MS, pack_dreamer::agent::DREAMER]) {
        let called = vault.owner_answer(name.clone(), &(), log_place());
        assert_eq!(refused(called).word, core_gate::words::NO_SUCH_VERB, "{name} is no verb");
    }
    let ticks = vault.tick_reports(4);
    assert!(ticks.iter().all(|t| t.refused.is_empty()), "a tick refuses nothing of a pack with no body");
    assert_nothing_of_the_pack(&install.receipts.into_iter().chain(ticks.into_iter().flat_map(|t| t.receipts)).collect::<Vec<_>>());

    assert_eq!(keys_where(&mut vault, |t| *t == core_schedule::TABLE_DUE), due_before, "nothing is armed");
    assert_eq!(keys_where(&mut vault, of_people), people_before, "nobody was added to the vault's people: no agent is there yet");
    let rows_after = scan(&mut vault);
    assert!(rows_after.iter().all(|(_, row)| !row.kind.is_under(&PACK)), "no row of a kind of the pack's");
    // The log's head moves with the acts the install makes (the Grant the pack asks is one): a tip, no content.
    let gone: Vec<&RowKey> = rows_before.iter().filter(|key| key.table != core_vault::log::TABLE_HEAD && !rows_after.iter().any(|(at, _)| at == *key)).collect();
    assert_eq!(gone, Vec::<&RowKey>::new(), "the install and its ticks deleted no row");
    let grants: Vec<GrantRow> = vault.rows_of(&TABLE_GRANT);
    vault.reopen();
    assert!(!grants.is_empty(), "the vault's grants are read (the Owner's own stands)");
    let of_the_pack = |row: &GrantRow| matches!(row, GrantRow::Vault { grant, .. } if grant.holder == pack_holder(&PACK) && grant.powers.iter().any(|p| !p.as_str().starts_with("model.") && ![verbs::PASS, powers::READ].contains(p)));
    assert!(!grants.iter().any(of_the_pack), "the install gave the pack no power but model-routing's calls, and the pass with Memory's read for its pages");
}

/// The job half of the sentence 6.1, as it stands today: a build that compiles the pack WITH its ten jobs and their
/// keys declared does not open; the build refuses a bodyless pack's job (`pack.nothing_runs_it`). The day G22 lands
/// this test turns, and the jobs are declared.
#[test]
fn todays_build_refuses_the_dreamers_jobs_for_the_agent_the_pack_does_not_bring_need_g30() {
    let mut with_the_jobs = declaration();
    let (ready, their_keys) = jobs_when_a_job_names_its_verb();
    assert_eq!(ready.len(), 10);
    with_the_jobs.jobs = ready;
    with_the_jobs.keys.extend(their_keys);
    let machine = Machine::new();
    let body: std::sync::Arc<dyn core_pack_api::CompiledBody + Send + Sync> = std::sync::Arc::new(pack_dreamer::Dreamer::of(with_the_jobs.clone()));
    let opening = proofs_host::Opening { compiled: vec![with_the_jobs], bodies: vec![body], ..machine.opening() };
    let refusal = match proofs_host::Host::open(opening) {
        Ok(_) => panic!("the Dreamer's jobs open with no agent brought: G30 has landed, bring the agent and declare the jobs"),
        Err(refusal) => refusal,
    };
    assert_eq!(refusal.word, core_pack::words::JOB_CALL, "{refusal}");
    assert!(refusal.to_string().contains("dreamer.dreamer"), "refused for the Dreamer, whom the pack does not bring: {refusal}");
}

/// The landed form's stored value of `dreamer.model` is carried over: the positions keep their names, so the value
/// 0.1.0 and 0.2.0 stored (`dreamer.model.second`) selects, in a fresh vault of 0.3.0, the second row as the table
/// now gives it, with the one extraction prompt.
#[test]
fn a_stored_value_of_the_switch_of_the_landed_form_selects_the_same_position_in_a_fresh_vault_of_the_new_version() {
    assert_eq!(pack_dreamer::VERSION, core_pack_api::Version::new(0, 5, 0));
    let mut vault = vault();
    let landed_form = Value::Name(Name::new("dreamer.model.second"));
    let set = vault.set_signed(None, model_switch::KEY, landed_form);
    vault.done_or_confirmed(set, &SET);
    let row = model::row_in_force(&owner_reads(&mut vault, &model_switch::KEY).value);
    assert_eq!((row.position.clone(), row.schema_held, row.schema_held_through, row.requests_in_flight), (model_switch::SECOND, true, "answer_schema", Some(1)));
    assert_eq!(row.extraction_prompt, files::EXTRACTION_PROMPT, "the second position asks with the one prompt");
    let (_, catalogue) = catalogue_row(&mut vault);
    assert_eq!(catalogue.pin_in_force(), Some(declaration().pin()), "the fresh vault runs the new version's declaration");
}

/// CODEH-N4, NOT PASSED: no step of the Gate accepts an upgrade yet. This marker pins today's answers to 0.3.0 over
/// the landed 0.2.0: the install is refused `pack.already_installed`; `pack.upgrade` is done (a candidate stands
/// beside the pin), but after the ticks the pin in force is still 0.2.0's, and the switch's stored value stands.
/// When the pin moves, this fails: prove the carry-over across the upgrade (the switch selects the new row).
#[test]
fn the_install_over_the_landed_version_is_not_passed_codeh_n4() {
    let mut landed = declaration();
    landed.version = core_pack_api::Version::new(0, 2, 0);
    let mut vault = Vault::open(Build::default().with_pack(landed.clone(), pack_dreamer::Dreamer::of(landed.clone())));
    vault.install(&landed);
    let installed_again = vault.call(None, core_pack::verbs::INSTALL, ActInput { args: declaration().encode(), ..ActInput::default() }, log_place());
    assert_eq!(refused(installed_again).word, core_pack::words::ALREADY_INSTALLED, "another version goes by pack.upgrade");
    let set = vault.set_signed(None, model_switch::KEY, Value::Name(model_switch::SECOND));
    vault.done_or_confirmed(set, &SET);
    let upgraded = vault.call(None, core_pack::verbs::UPGRADE, ActInput { args: declaration().encode(), ..ActInput::default() }, log_place());
    done(upgraded, &core_pack::verbs::UPGRADE);
    vault.ticks(6);
    let pin = catalogue_row(&mut vault).1.pin_in_force();
    assert_eq!(pin, Some(landed.pin()), "CODEH-N4: the pin stays on 0.2.0 after the upgrade and the ticks");
    assert_ne!(pin, Some(declaration().pin()));
    assert_eq!(owner_reads(&mut vault, &model_switch::KEY).value, Value::Name(model_switch::SECOND), "the stored value of the switch stands");
}

/// NOT a part of the sentence 6.3 (that sentence needs a wake: G22, G30 and `dispatch.wake`). One of the four every
/// pack owes, the close, reopen and tick, shown on the declaration's keys: `dreamer.wake.wrap_after_ms` set to 1 by the Owner, and the model's switch
/// moved to its second position, hold across a close and a reopen; the ticks after the reopen owe nothing of this
/// pack; the pin in force is the same and every other key reads as before.
#[test]
fn the_declarations_keys_hold_across_a_close_and_a_reopen_and_a_tick_owes_nothing() {
    let mut vault = vault();
    assert_eq!(owner_reads(&mut vault, &keys::WAKE_WRAP_AFTER_MS).value, Value::Int(180_000), "the default before the set");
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

/// A `dreamer.note` as its writer owes it, at `home`: the entity with its fields, then the lines as its document, a
/// derived text; both acts name `sources` in `written_from`. The lines hold `words`.
fn owner_writes_note(vault: &mut Vault, origin: &[u8], words: &str, sources: Vec<RowKey>) -> (RowKey, EntityId) {
    owner_writes_note_at(vault, home(), origin, words, sources)
}

/// [`owner_writes_note`] at `place`.
fn owner_writes_note_at(vault: &mut Vault, place: Place, origin: &[u8], words: &str, sources: Vec<RowKey>) -> (RowKey, EntityId) {
    let fields: BTreeMap<String, String> = [(note_fields::JOB.to_string(), "dreamer.continuous".to_string()), (note_fields::RECEIPTS.to_string(), format!("{words}-receipt"))].into();
    let put = PutEntityInput { kind: kinds::NOTE, origin: origin.to_vec(), label: "a wake's note".into(), fields, level: level::PRIVATE, written_from: sources.clone() };
    let note: RowKey = owner_memory_at(vault, place, PUT_ENTITY, &put);
    let entity = EntityId(Id::from_stored(&note.key).expect("an entity's key is its id"));
    let edit = EditDocumentInput { entity, offset: 0, remove: 0, insert: format!("{words}-line of what the wake did"), source: Source::Inferred, written_from: sources };
    let edited: RowKey = owner_memory_at(vault, place, EDIT_DOCUMENT, &edit);
    assert_eq!(edited, note, "the edit is of the same row");
    (note, entity)
}

/// A `dreamer.suggestion` as its writer owes it, at `home`: an entity with no document that names `sources`.
fn owner_writes_suggestion(vault: &mut Vault, origin: &[u8], words: &str, sources: Vec<RowKey>) -> RowKey {
    let fields: BTreeMap<String, String> = [
        (suggestion_fields::WHAT.to_string(), format!("{words}-what")),
        (suggestion_fields::WHY.to_string(), format!("{words}-why")),
        (suggestion_fields::ACT.to_string(), "channels.send".to_string()),
        (suggestion_fields::STATE.to_string(), suggestion_fields::states::OPEN.to_string()),
    ]
    .into();
    let put = PutEntityInput { kind: kinds::SUGGESTION, origin: origin.to_vec(), label: "a suggestion".into(), fields, level: level::PRIVATE, written_from: sources };
    owner_memory_at(vault, home(), PUT_ENTITY, &put)
}

fn owner_sees(vault: &mut Vault, key: &RowKey) -> Option<SeenRow> {
    vault.owner(READ_ROW, key, home())
}

fn member_sees(vault: &mut Vault, member: &LetIn, key: &RowKey) -> Option<SeenRow> {
    decode(&done(vault.call_signed(&member.key, READ_ROW, key, home()), &READ_ROW).0)
}

/// The four distinctive words a note and a suggestion written with `words` store.
fn stored_words(words: &str) -> [String; 4] {
    [format!("{words}-receipt"), format!("{words}-line"), format!("{words}-what"), format!("{words}-why")]
}

/// The sentence 6.7, its seal half, for the two kinds the core's Memory verb writes today (a note and a suggestion;
/// the writer is the Owner, not the Dreamer: CORE-WRITES-PACK-ROWS and G30; the finding is the marker below; the
/// board half waits for a body or G175): a note and a suggestion name the claim they were written from; before the
/// erase their words sit in stored rows, the note's lines in its document's row; the Owner erases the claim; the
/// note, its document and the suggestion then read as nothing to the Owner and to a member who holds `memory.read`
/// at their place, and no stored row holds a word of them, the search index included. The pack has no body: the
/// erase reaches everything with nothing of the pack's running.
#[test]
fn an_erase_of_a_source_takes_the_note_and_the_suggestion_written_from_it_and_leaves_no_word_of_them() {
    let mut vault = vault();
    let (about, reader) = (vault.let_in("a person", None), vault.let_in("a reader", None));
    vault.give(Holder::person(reader.person), None, &[powers::READ], Reach::At(home()));
    let source = owner_states_source(&mut vault, EntityId(about.person.0), (b"source/1", "plover-source"), home());
    let (note, entity) = owner_writes_note(&mut vault, b"note/1", "plover", vec![source.clone()]);
    let suggestion = owner_writes_suggestion(&mut vault, b"suggestion/1", "plover", vec![source.clone()]);
    let read: EntityBody = owner_sees(&mut vault, &note).expect("the Owner reads the note").row.read().expect("an entity");
    assert_eq!((read.kind.clone(), read.fields.get(note_fields::JOB).map(String::as_str)), (kinds::NOTE, Some("dreamer.continuous")));
    let lines: Option<String> = vault.owner(READ_DOCUMENT, &entity, home());
    assert_eq!(lines.as_deref(), Some("plover-line of what the wake did"), "the lines are the note's document");
    assert!(owner_sees(&mut vault, &suggestion).is_some() && member_sees(&mut vault, &reader, &note).is_some() && member_sees(&mut vault, &reader, &suggestion).is_some(), "both read both before the erase");
    for word in stored_words("plover") {
        assert!(!holding(&mut vault, word.as_bytes()).is_empty(), "{word} sits in a stored row before the erase");
    }
    assert!(holding(&mut vault, b"plover-line").iter().any(|table| table.starts_with(&format!("{TABLE_DOCUMENT} "))), "the lines sit in the document's row");
    assert!(holding(&mut vault, b"plover-what").iter().all(|table| table.starts_with(&format!("{TABLE_ENTITY} "))), "the suggestion's words sit in its entity row alone");

    vault.erase(&source, home());
    for key in [&note, &suggestion] {
        assert!(owner_sees(&mut vault, key).is_none(), "the Owner reads nothing at {key:?}");
        assert!(member_sees(&mut vault, &reader, key).is_none(), "nor a member who holds memory.read at its place");
    }
    let lines: Option<String> = vault.owner(READ_DOCUMENT, &entity, home());
    assert_eq!(lines, None, "nor the note's lines");
    for word in stored_words("plover").into_iter().chain(["plover-source".to_string()]) {
        assert_eq!(holding(&mut vault, word.as_bytes()), Vec::<String>::new(), "no stored row holds {word}");
    }
}

/// The sentence 6.6, its first half, for the two kinds the core's Memory verb writes today (the finding is the marker
/// below; the resident's stamp and the diary wait for G30 and G34): a member who holds `memory.read` at the place
/// reads a note and a suggestion whose every source they are shown, and NEITHER a note NOR a suggestion one of whose
/// sources stands where they do not reach, nor that note's lines; in another place, with the power there, they read
/// none of them; a person without the power is refused at the same place.
#[test]
fn a_second_reader_who_is_not_shown_a_source_reads_neither_the_note_nor_the_suggestion_written_from_it() {
    let mut vault = vault();
    let about = EntityId(vault.let_in("a person", None).person.0);
    let (reader, without, other_place) = (vault.let_in("a reader", None), vault.let_in("a person without the power", None), vault.let_in("a reader of another place", None));
    vault.give(Holder::person(reader.person), None, &[powers::READ], Reach::At(home()));
    vault.give(Holder::person(other_place.person), None, &[powers::READ], Reach::At(elsewhere()));
    let shown = owner_states_source(&mut vault, about, (b"source/shown", "wren-shown"), home());
    let hidden = owner_states_source(&mut vault, about, (b"source/hidden", "wren-hidden"), elsewhere());
    let (open_note, _) = owner_writes_note(&mut vault, b"note/open", "wren", vec![shown.clone()]);
    let open_suggestion = owner_writes_suggestion(&mut vault, b"suggestion/open", "wren", vec![shown.clone()]);
    let (narrowed_note, narrowed_entity) = owner_writes_note(&mut vault, b"note/narrowed", "finch", vec![shown.clone(), hidden.clone()]);
    let narrowed_suggestion = owner_writes_suggestion(&mut vault, b"suggestion/narrowed", "finch", vec![shown, hidden]);

    for key in [&open_note, &open_suggestion] {
        assert!(member_sees(&mut vault, &reader, key).is_some(), "every source shown: the member reads it");
    }
    let stored = scan(&mut vault);
    for key in [&narrowed_note, &narrowed_suggestion] {
        assert!(stored.iter().any(|(at, row)| at == key && !row.body.is_empty()), "the row stands in the store: what follows is not shown, not gone");
        assert!(member_sees(&mut vault, &reader, key).is_none(), "one source not shown: the member reads nothing");
    }
    let lines: Option<String> = decode(&done(vault.call_signed(&reader.key, READ_DOCUMENT, &narrowed_entity, home()), &READ_DOCUMENT).0);
    assert_eq!(lines, None, "nor the narrowed note's lines");
    for key in [&open_note, &open_suggestion, &narrowed_note, &narrowed_suggestion] {
        let from_elsewhere: Option<SeenRow> = decode(&done(vault.call_signed(&other_place.key, READ_ROW, key, elsewhere()), &READ_ROW).0);
        assert!(from_elsewhere.is_none(), "with the power in another place, nothing of {key:?}");
        let refusal = refused(vault.call_signed(&without.key, READ_ROW, key, home()));
        assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "without the power, no read at all");
    }
}

/// What the writer's rule "one row for each world" rests on (the Dreamer's definition, rules 11 and 13): on the core
/// as it stands a row that names sources of TWO WORLDS is read by no one, the Owner included: not in either world
/// and not at the vault's own place, wherever it was written; a row that names sources of two projects of ONE world
/// is read, at the world's place and at a project's. So a wake writes one note, one finding, one suggestion for each
/// world it worked in, each from that world's rows alone, and links a receipt by its id in a field, never as a
/// source. The day the core shows a row of two worlds to a reader of both this test turns, and the rule may widen.
#[test]
fn a_note_that_names_sources_of_two_worlds_is_read_by_no_one_the_owner_included_and_one_of_two_projects_of_one_world_is_read() {
    let mut vault = vault();
    let about = EntityId(vault.let_in("a person", None).person.0);
    let here = owner_states_source(&mut vault, about, (b"source/here", "stilt-here"), home());
    let there = owner_states_source(&mut vault, about, (b"source/there", "stilt-there"), elsewhere());
    let sees = |vault: &mut Vault, key: &RowKey, place: Place| -> bool { vault.owner::<_, Option<SeenRow>>(READ_ROW, key, place).is_some() };
    let (of_one_world, _) = owner_writes_note_at(&mut vault, home(), b"note/one-world", "stilt", vec![here.clone()]);
    assert!(sees(&mut vault, &of_one_world, home()), "a note from one world's rows is read in that world");
    for (written_at, origin) in [(home(), &b"note/two-worlds/home"[..]), (log_place(), &b"note/two-worlds/vault"[..])] {
        let (of_two_worlds, _) = owner_writes_note_at(&mut vault, written_at, origin, "avocet", vec![here.clone(), there.clone()]);
        let shown = [home(), elsewhere(), log_place()].map(|place| sees(&mut vault, &of_two_worlds, place));
        assert_eq!(shown, [false, false, false], "a note of two worlds' rows is shown to the Owner nowhere");
    }
    assert!(!holding(&mut vault, b"avocet-line").is_empty(), "the unread notes stand in the store: not shown, not gone");

    let (first, second) = (vault.start_project("a first project", home().world), vault.start_project("a second project", home().world));
    let in_first = owner_states_source(&mut vault, about, (b"source/first", "egret-first"), first);
    let in_second = owner_states_source(&mut vault, about, (b"source/second", "egret-second"), second);
    let (of_two_projects, _) = owner_writes_note_at(&mut vault, home(), b"note/two-projects", "egret", vec![in_first, in_second]);
    assert!(sees(&mut vault, &of_two_projects, home()) && sees(&mut vault, &of_two_projects, first), "a note of two projects of one world is read in that world");
}

/// The marker for CORE-WRITES-PACK-ROWS (passes no sentence; the finding's halves of the sentences 6.2, 6.6 and 6.7
/// wait for it): the core's claim verb REFUSES a `dreamer.finding` that names its source, to the Owner too
/// (`gate.row_of_a_packs_kind`), and this pack has no body to state one, so no finding stands; the Owner's erase of
/// the source then leaves none of its words. The day CORE-WRITES-PACK-ROWS lands this test turns: the refusal is
/// gone, and the finding joins the two tests above. WHILE THE REFUSAL STANDS THE AGENT IS NOT WIRED: the Grant kept
/// ready for the Dreamer holds `memory.write`, which only words narrow until the core narrows a write power to a
/// kind, so `declaration()` brings no agent (and asks no Grant) as long as this marker passes, whatever G30 does.
#[test]
fn todays_core_refuses_a_finding_of_the_packs_kind_to_the_owner_too_need_core_writes_pack_rows() {
    let mut vault = vault();
    let about = EntityId(vault.let_in("a person", None).person.0);
    let source = owner_states_source(&mut vault, about, (b"source/finding", "dunlin-source"), home());
    assert!(!holding(&mut vault, b"dunlin-source").is_empty(), "the source's words are stored before the erase");
    let finding = claim_input(kinds::FINDING, about, findings::CHANGE, "dunlin-finding", b"finding/1", vec![source.clone()]);
    let tried = refused(vault.owner_frame(STATE_CLAIM, memory_frame_at(home(), &StateClaimInput { source: Source::Inferred, ..finding }), home()));
    assert_eq!(tried.word.as_str(), "gate.row_of_a_packs_kind", "the core's verb writes no claim of the pack's kind: {tried}");
    let declared = declaration();
    assert!(declared.agents.is_empty() && !declared.grant_asked.powers.iter().any(|p| p.as_str().starts_with("memory.") && *p != powers::READ), "the Dreamer is wired only when BOTH needs stand: the core does not yet narrow a write power to a kind, so no agent is brought and no power of Memory's but its read asked");
    assert!(scan(&mut vault).iter().all(|(_, row)| !row.kind.is_under(&PACK)), "no finding stands");
    assert_eq!(holding(&mut vault, b"dunlin-finding"), Vec::<String>::new(), "and none of its words was kept");
    vault.erase(&source, home());
    assert_eq!(holding(&mut vault, b"dunlin-source"), Vec::<String>::new(), "the erase left none of the source's words");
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

/// T12: a pass handed a row its caller is not shown refuses, with the one answer it gives for a row that is not
/// there, before any model is asked; nothing is written and nothing is journalled to leave. A member given the
/// pass's power by a Grant (the design's answer 4 A) and the read at `home` is refused for a row of `elsewhere`, for
/// a key that names no row, and for a mix of a shown row and a hidden one.
#[test]
fn a_pass_handed_a_row_its_caller_is_not_shown_refuses_and_nothing_leaves() {
    let mut vault = vault();
    let about = EntityId(vault.let_in("a person", None).person.0);
    let member = vault.let_in("a member", None);
    vault.give(Holder::person(member.person), None, &[powers::READ, verbs::PASS], Reach::At(home()));
    // The Owner's own row: a member's reversible work is not held for a yes (the refusal comes from the run).
    vault.never_ask_for_reversible_work();
    let shown = owner_states_source(&mut vault, about, (b"source/pass-shown", "plover-shown"), home());
    let hidden = owner_states_source(&mut vault, about, (b"source/pass-hidden", "plover-hidden"), elsewhere());
    let not_there = RowKey::by_id(TABLE_ENTITY, Id::of(Purpose::new("dreamer.tests"), &[b"no such row"]));
    let alone = refused(pass_by(&mut vault, Some(&member), vec![shown.clone()], home()));
    assert_eq!(alone.word, words::MODEL_NOT_BOUND, "the shown row alone is read, and the pass goes on to the model: {alone}");
    for rows in [vec![hidden.clone()], vec![not_there], vec![shown, hidden]] {
        let refusal = refused(pass_by(&mut vault, Some(&member), rows.clone(), home()));
        assert_eq!(refusal.word, words::SOURCE_NOT_SHOWN, "one answer for a row not there and a row not shown: {refusal}");
        assert!(!refusal.to_string().contains("plover-hidden"), "the refusal holds no word of the hidden row");
    }
    assert_nothing_written_or_journalled(&mut vault);
}

/// The refusals before the ask: no row, and a pass whose role binds no able offer (no model is installed), each
/// refuse with their word, write nothing and journal nothing. More rows than `dreamer.pass.rows_max` and more text
/// than `dreamer.pass.bytes_max` (each lowered by the Owner) are NOT refused: the pass reads them in pages and the
/// first page goes on to the model's binding.
#[test]
fn a_pass_refuses_no_row_and_a_model_not_bound_pages_more_rows_and_bytes_than_a_page_and_writes_nothing() {
    let mut vault = vault();
    let about = EntityId(vault.let_in("a person", None).person.0);
    let first = owner_states_source(&mut vault, about, (b"source/bound-1", "godwit-first"), home());
    let second = owner_states_source(&mut vault, about, (b"source/bound-2", "godwit-second"), home());
    assert_eq!(refused(pass_by(&mut vault, None, Vec::new(), home())).word, words::OVER_BOUND, "no row");
    let unbound = refused(pass_by(&mut vault, None, vec![first.clone(), second.clone()], home()));
    assert_eq!(unbound.word, words::MODEL_NOT_BOUND, "two shown rows within the bounds reach the model's binding: {unbound}");
    let set = vault.set_signed(None, keys::PASS_ROWS_MAX, Value::Int(1));
    vault.done_or_confirmed(set, &SET);
    assert_eq!(refused(pass_by(&mut vault, None, vec![first.clone(), second.clone()], home())).word, words::MODEL_NOT_BOUND, "two rows over a page of one are paged, not refused");
    let set = vault.set_signed(None, keys::PASS_BYTES_MAX, Value::Int(4));
    vault.done_or_confirmed(set, &SET);
    assert_eq!(refused(pass_by(&mut vault, None, vec![first.clone()], home())).word, words::MODEL_NOT_BOUND, "a row's text over a page of four bytes is a page alone, not refused");
    assert_eq!(refused(pass_by(&mut vault, None, vec![first, second], home())).word, words::MODEL_NOT_BOUND, "two rows over a page of four bytes are paged, not refused");
    assert_nothing_written_or_journalled(&mut vault);
}
