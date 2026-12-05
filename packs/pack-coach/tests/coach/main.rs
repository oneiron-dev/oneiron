//! The Coach pack in a real, rooted vault through the base host and the real Gate (`proofs-host`): the pack is
//! compiled into the build with no body (`Build::with_declaration`) and installed by the Owner with the core's own
//! verb. One test per sentence of the gate, or per key part of one, that can pass on the core as it is (the brief's
//! section 6), named as the sentence; the sentences that wait are NOT PASSED in `NOTES.md` with their needs, and have
//! no test here. No agent is made by hand and no Grant is given to an agent: there is no Coach in the vault yet (G30).
//! A note is written by the OWNER through the core's Memory verbs, as the Coach's definition says the Coach writes it
//! (the halves of 6.7 and 6.8 that pass on the core as it is; the Coach as the writer waits: CORE-WRITES-PACK-ROWS).

mod job_calls;

use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput, READ_DOCUMENT, READ_ROW, STATE_CLAIM, SeenRow, StateClaimInput};
use core_gate::core_body::part_a::setting::{READ, SET, ValueInForce};
use core_gate::types::{CallAnswer, Receipt};
use core_grant::Reach;
use core_memory::shapes::TABLE_DOCUMENT;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, HolderKind, powers};
use core_pack_api::decls::people::PersonId;
use core_pack_api::decls::schedule::{Late, LapseAfter, Trigger};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, Source, Stake, TABLE_ENTITY};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ContentHash, Declaration};
use pack_coach::declaration::{FILES, jobs_waiting_for_g30};
use pack_coach::{JOBS, PACK, declaration, fields, jobs, keys, kinds, verbs, when_empty};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;

const DAY_MS: u64 = 86_400_000;

/// The pack compiled into the build with no body and installed by the Owner: nothing by hand.
fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_declaration(declaration()));
    let install = vault.install(&declaration());
    assert!(install.refused.is_empty(), "the install refused nothing: {:?}", install.refused);
    vault
}

fn log_place() -> Place {
    core_vault::log::log_place()
}

/// The Owner's read of a key in force.
fn in_force(vault: &mut Vault, key: &Name) -> ValueInForce {
    vault.owner(READ, key, log_place())
}

fn name(value: &'static str) -> Value {
    Value::Name(Name::new(value))
}

fn every(period_ms: u64) -> Value {
    Trigger::Every { period_ms, first: None }.to_value()
}

/// The catalogue row of the pack, as stored (read after a close; the vault is opened again).
fn catalogue_row(vault: &mut Vault) -> (core_pack_api::rows::store::Row, core_pack::catalogue::CatalogueRow) {
    let rows = vault.stored_rows();
    vault.reopen();
    let row = rows.into_iter().find(|(key, _)| *key == core_pack::catalogue::row_key(&PACK)).map(|(_, row)| row).expect("the pack has its catalogue row");
    let read = core_pack::catalogue::read_body(&row.body).expect("the catalogue row reads");
    (row, read)
}

/// No receipt names a name of the pack's, and none is an act of a pack (the Coach pack has no act to start).
fn assert_nothing_of_the_pack(receipts: &[Receipt]) {
    for receipt in receipts {
        assert!(!receipt.verb.as_str().starts_with("coach."), "no act of a coach name: {}", receipt.verb);
        assert_ne!(receipt.actor.kind, HolderKind::Pack, "no act of a pack's own: {}", receipt.verb);
    }
}

/// THE INSTALL WITH NO BODY (the lead's line; the first half of the brief's 6.1 that the core can carry): the kind,
/// the 23 keys and the 16 files are in the catalogue at the pin in force, the declaration's hash, each file by the hash
/// of its bytes; every key is in force at its default with its declared mark; no row of the pack's is written and
/// nothing is armed: a tick runs nothing of it, and no name of its jobs is a verb. NO AGENT IS THERE YET: the
/// declaration in force brings none (G30), and this test makes none by hand.
#[test]
fn the_pack_is_installed_with_no_body_its_kind_keys_and_files_are_in_the_catalogue_pinned_by_hash_and_no_row_is_written_and_nothing_is_armed() {
    let mut vault = vault();
    let (found, row) = catalogue_row(&mut vault);
    let pin = row.pin_in_force().expect("a pin in force");
    assert_eq!(pin.hash, declaration().content_hash(), "the pin in force is the declaration's hash");
    let in_catalogue: Declaration = row.declaration(&pin.hash).expect("the declaration of the pin in force");
    assert_eq!(in_catalogue.content_hash(), declaration().content_hash(), "the catalogue holds the declaration of the build");
    assert_eq!(in_catalogue.kinds.iter().map(|k| k.name.clone()).collect::<Vec<_>>(), vec![kinds::NOTE]);
    assert!(in_catalogue.agents.is_empty() && in_catalogue.jobs.is_empty() && in_catalogue.grant_asked.powers.is_empty(), "no agent, no job, no Grant asked: they wait for G30 and DREAM-WAKE-CAUSE");
    for (path, bytes) in FILES {
        let file = core_pack::files::file_in_force(&PACK, Some(&(found.clone(), row.clone())), path).expect("each file is in force");
        assert_eq!((file.file.hash, file.file.len, &file.pin), (ContentHash::of(bytes), bytes.len() as u64, &pin), "{path} is pinned by the hash of its bytes");
    }
    let unknown = core_pack::files::file_in_force(&PACK, Some(&(found, row)), "recipes/not-a-recipe.md");
    assert_eq!(unknown.map(|_| ()).map_err(|r| r.word), Err(core_pack::words::FILE_NOT_DECLARED), "a path the pin does not declare is no file");

    for key in &declaration().keys {
        let read = in_force(&mut vault, &key.name);
        assert_eq!(read.value, key.default, "{} is in force at its default", key.name);
        assert_eq!(read.mark.map(|m| m.is_normal()), Some(key.name != keys::LINE_WHEN_EMPTY), "{} carries its declared mark", key.name);
    }

    for job in &JOBS {
        assert_eq!(refused(vault.owner_answer(job.name.clone(), &(), log_place())).word, core_gate::words::NO_SUCH_VERB, "{} is no verb", job.name);
    }
    let ticks = vault.tick_reports(4);
    assert!(ticks.iter().all(|t| t.refused.is_empty()), "a tick refuses nothing of a pack with no body");
    assert_nothing_of_the_pack(&ticks.into_iter().flat_map(|t| t.receipts).collect::<Vec<_>>());
    for (key, row) in vault.stored_rows() {
        assert_ne!(row.kind, kinds::NOTE, "no note is written");
        assert!(!key.table.as_str().starts_with("coach."), "no table of the pack's: {}", key.table);
    }
    vault.reopen();
    // A name as a stored row holds it (postcard: its length, then its bytes). A key's name is held (by its default and
    // the catalogue: the look is not blind); no job's name is held by any row: nothing of the Coach is armed or due.
    let mut held_by = |name: &Name| {
        let tables = vault.tables_holding(&postcard::to_allocvec(name).expect("a name encodes"));
        vault.reopen();
        tables
    };
    assert!(!held_by(&keys::ISSUES_EVERY).is_empty(), "a key's name is found where it is stored");
    for job in &JOBS {
        assert_eq!(held_by(&job.name), Vec::<String>::new(), "no row holds the job {}", job.name);
        assert_eq!(held_by(&job.on), Vec::<String>::new(), "no row holds the switch {}: it is declared with the jobs (G30, DREAM-WAKE-CAUSE)", job.on);
    }
}

/// THE JOBS AS THEY WILL SHIP, waiting for G30, DREAM-WAKE-CAUSE and DREAM-JOB-WAKE-FORM (not a sentence passed): each of the eight in
/// J4's form, under `dispatch.wake`'s own power and NOT paid (the verb spends nothing), switched by its own Bool key
/// (four ship off), `coach.tune` lapsing after ONE PERIOD OF ITS CADENCE (no longer a fixed day), its call naming the
/// agent the pack brings. The install's rule holds the call to that agent: without it, `pack.job_call`.
#[test]
fn the_coachs_jobs_wait_for_g30_in_j4s_form_and_their_call_names_the_agent_the_pack_brings() {
    let waiting = jobs_waiting_for_g30(declaration());
    assert_eq!(waiting.jobs.len(), 8);
    assert!(waiting.jobs.iter().all(|j| j.power == Some(verbs::DISPATCH_WAKE) && !j.paid && j.verb_called() == &verbs::DISPATCH_WAKE), "every job calls dispatch.wake under its power, unpaid");
    for (job, decl) in JOBS.iter().zip(&waiting.jobs) {
        let lapse = if job.name == jobs::TUNE { Late::Lapse(LapseAfter::Cadence) } else { Late::Run };
        assert_eq!((&decl.late, decl.switch.as_ref()), (&lapse, Some(&job.on)), "{}: its lapse and its switch", job.name);
        let switch = waiting.keys.iter().find(|k| k.name == job.on).expect("each job's switch is declared with it");
        let off = [jobs::AUDITS, jobs::DISTILL, jobs::JUDGMENTS, jobs::TUNE].contains(&job.name);
        assert_eq!(switch.default, Value::Bool(!off), "{} ships {}", job.on, if off { "off" } else { "on" });
    }
    assert_eq!(core_pack::validate(&waiting), Ok(()));
    let without_the_agent = Declaration { agents: Vec::new(), ..waiting };
    assert_eq!(core_pack::validate(&without_the_agent).map_err(|r| r.word), Err(core_pack::words::JOB_CALL), "a call names only an agent the pack brings");
}

/// THE INSTALL OVER THE LANDED VERSION IS NOT PASSED (CODEH-N4: no step of the Gate accepts an upgrade yet). The
/// marker: the landed 0.1.0 installed, the Owner's install of this 0.1.1 over it brings nothing into force; the pin
/// in force stays the landed one. A fresh vault of 0.1.1 is what every other door of this binary opens.
#[test]
fn codeh_n4_the_install_over_the_landed_version_brings_nothing_of_the_new_one_into_force() {
    let landed = Declaration { version: core_pack_api::Version::new(0, 1, 0), ..declaration() };
    let mut vault = Vault::open(Build::default().with_declaration(declaration()));
    let _ = vault.install(&landed);
    let installed_at = catalogue_row(&mut vault).1.pin_in_force().map(|p| p.hash);
    assert_eq!(installed_at, Some(landed.content_hash()), "the landed version is in force");
    let over = vault.owner_frame(core_pack::verbs::INSTALL, ActInput { args: declaration().encode(), ..ActInput::default() }, log_place());
    assert_eq!(refused(over).word, core_pack::words::ALREADY_INSTALLED, "an install over the landed version is refused");
    vault.tick_after(100);
    assert_eq!(catalogue_row(&mut vault).1.pin_in_force().map(|p| p.hash), Some(landed.content_hash()), "the pin in force stays the landed one (CODEH-N4)");
}

/// A member given the ordinary Grant for Settings (`setting.set`, reach the vault) by the Owner, and the Owner's row
/// that lets reversible work go unasked: the set-up of a person who may change Settings at all (the core's own proof
/// of G194).
fn a_member_who_may_set(vault: &mut Vault) -> LetIn {
    let member = vault.let_in("a member", None);
    vault.give(Holder::person(member.person), None, &[SET], Reach::Vault);
    vault.never_ask_for_reversible_work();
    member
}

/// 6.6 and 6.9, THE KEY PART: a holder of the ordinary Grant for Settings sets a NORMAL key of the Coach (a cadence)
/// and it lands with a receipt of `setting.set`; the RISKY `coach.line.when_empty` is refused to them with
/// `setting.risky_needs_owner` and stays `wait`; the Owner sets it. (That the COACH is refused it waits for the
/// Coach, G30, and for its Grant over `engine.controls`, G142.)
#[test]
fn a_risky_key_of_the_coach_is_refused_to_a_holder_of_the_ordinary_grant_with_setting_risky_needs_owner_and_set_by_the_owner() {
    let mut vault = vault();
    let member = a_member_who_may_set(&mut vault);
    let cadence = vault.set_signed(Some(member.key), keys::AUDITS_EVERY, every(2 * DAY_MS));
    assert!(matches!(&cadence, CallAnswer::Done { receipt, .. } if receipt.verb == SET), "a normal key lands with its receipt: {cadence:?}");
    assert_eq!(in_force(&mut vault, &keys::AUDITS_EVERY).value, every(2 * DAY_MS));
    let tried = vault.set_signed(Some(member.key), keys::LINE_WHEN_EMPTY, name(when_empty::OVERDRAW));
    assert_eq!(refused(tried).word, core_setting::words::RISKY_NEEDS_OWNER);
    assert_eq!(in_force(&mut vault, &keys::LINE_WHEN_EMPTY).value, name(when_empty::WAIT), "the member's try changed nothing");
    let set = vault.set_signed(None, keys::LINE_WHEN_EMPTY, name(when_empty::LOCAL_MODEL));
    vault.done_or_confirmed(set, &SET);
    assert_eq!(in_force(&mut vault, &keys::LINE_WHEN_EMPTY).value, name(when_empty::LOCAL_MODEL), "the Owner sets it");
}

/// 6.9, THE KEY PART: `coach.line.when_empty` is RISKY and at `wait` from the install, and holds across a close and
/// a reopen; a value the Owner sets holds across a reopen too, and so does his move back to `wait`. (That a due wake
/// then waits and no model is called waits for G22 and the payer.)
#[test]
fn coach_line_when_empty_at_wait_holds_across_a_reopen() {
    let mut vault = vault();
    vault.reopen();
    let read = in_force(&mut vault, &keys::LINE_WHEN_EMPTY);
    assert_eq!((read.value, read.mark.map(|m| m.is_normal())), (name(when_empty::WAIT), Some(false)), "wait, RISKY, after a reopen");
    for value in [when_empty::LOCAL_MODEL, when_empty::WAIT] {
        let set = vault.set_signed(None, keys::LINE_WHEN_EMPTY, name(value));
        vault.done_or_confirmed(set, &SET);
        vault.reopen();
        assert_eq!(in_force(&mut vault, &keys::LINE_WHEN_EMPTY).value, name(value), "{value} holds across a reopen");
    }
}

/// 6.3, THE KEY PART: the cadence keys and the switches hold across a close and a reopen (two cadences changed, one
/// job switched off, the rest at their defaults), and a tick after the reopen owes nothing of this pack. (That a late
/// job runs once and counts on from now waits for G22.)
#[test]
fn the_cadence_keys_hold_across_a_close_and_a_reopen_and_a_tick_owes_nothing_of_this_pack() {
    let mut vault = vault();
    for (key, value) in [(keys::ISSUES_EVERY, every(DAY_MS / 2)), (keys::TUNE_EVERY, every(7 * DAY_MS)), (keys::TUNE_BATCH, Value::Int(64))] {
        let set = vault.set_signed(None, key, value);
        vault.done_or_confirmed(set, &SET);
    }
    vault.reopen();
    assert_eq!(in_force(&mut vault, &keys::ISSUES_EVERY).value, every(DAY_MS / 2));
    assert_eq!(in_force(&mut vault, &keys::TUNE_EVERY).value, every(7 * DAY_MS));
    assert_eq!(in_force(&mut vault, &keys::TUNE_BATCH).value, Value::Int(64), "a number a recipe reads");
    assert_eq!(in_force(&mut vault, &keys::AUDITS_EVERY).value, every(DAY_MS), "a cadence nobody set keeps its default");
    let ticks = vault.tick_reports(4);
    assert!(ticks.iter().all(|t| t.refused.is_empty()));
    assert_nothing_of_the_pack(&ticks.into_iter().flat_map(|t| t.receipts).collect::<Vec<_>>());
}

/// THE SECOND READER WHO MUST NOT (the four every pack owes): a member let in with no Grant for Settings changes no
/// key of the Coach, a normal one included, and the value in force stays the default.
#[test]
fn a_member_without_the_grant_for_settings_changes_no_key_of_the_coach() {
    let mut vault = vault();
    let member = vault.let_in("a member", None);
    let tried = vault.set_signed(Some(member.key), keys::IMPROVE_MIN_OUTCOMES, Value::Int(1));
    assert_eq!(refused(tried).word, core_grant::words::MISSING_POWER, "a member with no power for Settings is refused");
    assert_eq!(in_force(&mut vault, &keys::IMPROVE_MIN_OUTCOMES).value, Value::Int(5));
}

// ---------------------------------------------------------------------------------------------
// A note written as the Coach owes it, by the Owner through the core's Memory verbs (6.7 and 6.8, their halves)
// ---------------------------------------------------------------------------------------------

/// A place of the vault's for content rows.
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("coach.tests"), &[b"home"]))
}

/// Another place of the vault's, which a member given a reach at `home` does not reach.
fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("coach.tests"), &[b"elsewhere"]))
}

/// One of Memory's own verbs, called by the Owner at `place` (the verb reads its place from the input).
fn owner_memory<T: Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, place: Place, verb: Name, args: &T) -> O {
    let input = ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
    decode(&done(vault.owner_frame(verb.clone(), input, place), &verb).0)
}

/// The Owner states one claim about `about` at `place` with the core's own verb: a row a note is written from (as a
/// wake's note cites the rows its lines speak of). Its id is made from `origin`.
fn owner_states_claim(vault: &mut Vault, about: PersonId, origin: &[u8], place: Place) -> RowKey {
    let claim = StateClaimInput {
        kind: Name::new("memory.claim"),
        subject: EntityId(about.0),
        predicate: Name::new("coach.tests_noted"),
        value: "a row a wake read".into(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.to_vec(),
    };
    owner_memory(vault, place, STATE_CLAIM, &claim)
}

/// A `coach.note` as the definition says a wake writes it: its six fields with `memory.put_entity`, then its plain
/// lines as its document with `memory.edit_document` (a DERIVED text), both citing `sources` in `written_from`. The
/// run's id is `run` (hex); the one line holds `line`.
fn owner_writes_note(vault: &mut Vault, place: Place, origin: &[u8], (run, line): (&str, &str), sources: Vec<RowKey>) -> (RowKey, EntityId) {
    let fields = [
        (fields::JOB, "coach.issues"),
        (fields::OCCURRENCE, "1700000000000"),
        (fields::RECIPE, pack_coach::files::ISSUES),
        (fields::RECIPE_HASH, "00"),
        (fields::RUN, run),
        (fields::END, fields::ends::WRAPPED),
    ];
    let put = PutEntityInput {
        kind: kinds::NOTE,
        origin: origin.to_vec(),
        label: "a wake of the Coach".into(),
        fields: fields.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        level: level::PRIVATE,
        written_from: sources.clone(),
    };
    let note: RowKey = owner_memory(vault, place, PUT_ENTITY, &put);
    let entity = EntityId(Id::from_stored(&note.key).expect("an entity's key is its id"));
    let edit = EditDocumentInput { entity, offset: 0, remove: 0, insert: format!("{line}: filed one finding, receipt cited"), source: Source::Inferred, written_from: sources };
    let edited: RowKey = owner_memory(vault, place, EDIT_DOCUMENT, &edit);
    assert_eq!(edited, note, "the lines are the same note's document");
    (note, entity)
}

/// What a member, signed by their own device, is shown of a row at `home` through Memory's own read, and of its
/// document.
fn member_sees(vault: &mut Vault, member: &LetIn, (note, entity): &(RowKey, EntityId), at: Place) -> (Option<SeenRow>, Option<String>) {
    let row = decode(&done(vault.call_signed(&member.key, READ_ROW, note, at), &READ_ROW).0);
    let document = decode(&done(vault.call_signed(&member.key, READ_DOCUMENT, entity, at), &READ_DOCUMENT).0);
    (row, document)
}

fn owner_sees(vault: &mut Vault, (note, entity): &(RowKey, EntityId)) -> (Option<SeenRow>, Option<String>) {
    (vault.owner(READ_ROW, note, home()), vault.owner(READ_DOCUMENT, entity, home()))
}

/// The tables whose stored rows hold `bytes` (the scan of every stored row; the vault is opened again after it).
fn tables_holding(vault: &mut Vault, bytes: &str) -> Vec<String> {
    let tables = vault.tables_holding(bytes.as_bytes());
    vault.reopen();
    tables
}

/// 6.7, THE HALF THAT PASSES ON THE CORE AS IT IS (the writer is the Owner; "the Coach is the writer" and "the Coach
/// reads nothing in a member's private vault" wait: CORE-WRITES-PACK-ROWS, G30): a note names in `written_from` the
/// rows it speaks of. Two notes at one place, one citing a row at that place, the other also a row at another place;
/// both are stored (the scan finds their lines). One member, tried at that place twice: WITHOUT the power to read he
/// is refused (`grant.missing_power`); WITH `memory.read` there he reads the note whose every source he is shown, and
/// NO note, nor its lines, one of whose sources the read at that place does not show (the Owner neither: a read shows
/// what its place shows).
#[test]
fn a_reader_who_is_not_shown_one_of_a_notes_sources_reads_no_note() {
    let mut vault = vault();
    let (about, reader) = (vault.let_in("a person", None), vault.let_in("a reader", None));
    let shown = owner_states_claim(&mut vault, about.person, b"claim/shown", home());
    let hidden = owner_states_claim(&mut vault, about.person, b"claim/hidden", elsewhere());
    let open = owner_writes_note(&mut vault, home(), b"note/every-source-shown", ("0a0b0c0d", "wren-line"), vec![shown.clone()]);
    let narrowed = owner_writes_note(&mut vault, home(), b"note/one-source-elsewhere", ("0e0f1011", "finch-line"), vec![shown, hidden]);
    for line in ["wren-line", "finch-line"] {
        let tables = tables_holding(&mut vault, line);
        assert!(tables.iter().any(|t| t.starts_with(&format!("{TABLE_DOCUMENT} "))), "{line} is stored: the look is not blind: {tables:?}");
    }

    let refusal = refused(vault.call_signed(&reader.key, READ_ROW, &narrowed.0, home()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "without the power, no read at all");

    vault.give(Holder::person(reader.person), None, &[powers::READ], Reach::At(home()));
    let (row, document) = member_sees(&mut vault, &reader, &open, home());
    assert!(row.is_some() && document.is_some_and(|d| d.contains("wren-line")), "every source shown: he reads the note and its lines");
    let (row, document) = member_sees(&mut vault, &reader, &narrowed, home());
    assert!(row.is_none() && document.is_none(), "one source not shown: he reads no note and no line");
    let (row, document) = owner_sees(&mut vault, &narrowed);
    assert!(row.is_none() && document.is_none(), "nor the Owner, by a read at the place that does not show the source");
    assert!(owner_sees(&mut vault, &open).0.is_some(), "the Owner reads the note whose source the place shows");
}

/// 6.7, ITS POSITIVE CONTROL (the reading of coach-2): the note is not hidden from everyone. A note in a room (a
/// project the Owner starts in `home`'s world) cites a row in that room and a row of the room's whole world. A reader
/// whose reach covers both places (the world) reads the note and its lines there; a reader whose reach is the room
/// alone reads a note of the room citing the room alone, but not the note citing the world's row, which he may not
/// read, though that note sits in his room.
#[test]
fn a_reader_who_may_read_every_source_reads_the_note_and_one_who_may_not_read_one_does_not() {
    let mut vault = vault();
    let room = vault.start_project("a room", home().world);
    let (about, wide, narrow) = (vault.let_in("a person", None), vault.let_in("a wide reader", None), vault.let_in("a room reader", None));
    let in_the_room = owner_states_claim(&mut vault, about.person, b"claim/in-the-room", room);
    let in_the_world = owner_states_claim(&mut vault, about.person, b"claim/in-the-world", home());
    let note = owner_writes_note(&mut vault, room, b"note/two-places", ("12131415", "heron-line"), vec![in_the_room.clone(), in_the_world]);
    let room_only = owner_writes_note(&mut vault, room, b"note/the-room-alone", ("16171819", "teal-line"), vec![in_the_room]);
    vault.give(Holder::person(wide.person), None, &[powers::READ], Reach::At(home()));
    vault.give(Holder::person(narrow.person), None, &[powers::READ], Reach::At(room));

    let (row, document) = member_sees(&mut vault, &wide, &note, home());
    assert!(row.is_some() && document.is_some_and(|d| d.contains("heron-line")), "a reach over both places reads the note and its lines");
    let (row, document) = member_sees(&mut vault, &narrow, &room_only, room);
    assert!(row.is_some() && document.is_some_and(|d| d.contains("teal-line")), "the room's reader reads a note of his room whose sources he may read");
    let (row, document) = member_sees(&mut vault, &narrow, &note, room);
    assert!(row.is_none() && document.is_none(), "one source he may not read: no note and no line");
}

/// 6.8, THE HALF THAT PASSES ON THE CORE AS IT IS (the writer is the Owner; "the Coach is the writer" waits:
/// CORE-WRITES-PACK-ROWS, G30): a note names the row its line speaks of; first, where its words sit (the run's id in
/// the note's entity row, its line in its document's row); the Owner erases that row; then the note reads as nothing
/// to the Owner and to a member who read it before, its lines too, and NO stored row holds a word of it.
#[test]
fn an_erase_of_a_row_a_note_cites_reaches_the_note_and_no_stored_row_holds_a_word_of_it() {
    let mut vault = vault();
    let (about, reader) = (vault.let_in("a person", None), vault.let_in("a reader", None));
    vault.give(Holder::person(reader.person), None, &[powers::READ], Reach::At(home()));
    let claim = owner_states_claim(&mut vault, about.person, b"claim/erased", home());
    let (run, line) = ("5eab1e0f9b1d", "plover-line");
    let note = owner_writes_note(&mut vault, home(), b"note/erased-with-its-source", (run, line), vec![claim.clone()]);
    assert!(owner_sees(&mut vault, &note).0.is_some() && member_sees(&mut vault, &reader, &note, home()).0.is_some(), "both read it before the erase");
    for (word, table) in [(run, TABLE_ENTITY), (line, TABLE_DOCUMENT)] {
        let tables = tables_holding(&mut vault, word);
        assert!(tables.iter().any(|t| t.starts_with(&format!("{table} "))), "{word} sits in {table} before the erase: {tables:?}");
    }

    vault.erase(&claim, home());
    let (row, document) = owner_sees(&mut vault, &note);
    assert!(row.is_none() && document.is_none(), "the Owner reads no note and no line");
    let (row, document) = member_sees(&mut vault, &reader, &note, home());
    assert!(row.is_none() && document.is_none(), "nor the member who read it");
    for word in [run, line] {
        assert_eq!(tables_holding(&mut vault, word), Vec::<String>::new(), "no stored row holds {word}");
    }
}
