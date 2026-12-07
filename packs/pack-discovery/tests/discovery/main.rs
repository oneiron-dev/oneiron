//! The discovery pack in a real, rooted vault through the base host and the real Gate (`proofs-host`): the pack is
//! compiled into the build with no body (`Build::with_declaration`) and installed by the Owner with the core's own
//! verb. One test per sentence of the gate that can pass on the core as it is (the brief's section 6), named as the
//! sentence; the sentences that wait are NOT PASSED in `NOTES.md` with their needs. Two markers, each named for its need,
//! show what the core refuses today and turn the day the need lands; they pass no sentence.

use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
use core_gate::types::Receipt;
use core_grant::rows::{GrantRow, TABLE_GRANT};
use core_pack::{CatalogueRow, PackState};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{HolderKind, pack_holder};
use core_pack_api::rows::memory::{EntityId, Source, Stake};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActInput, ContentHash};
use pack_discovery::{PACK, declaration, files, kinds, predicates, watch_job};
use proofs_host::{Build, Machine, Vault, decode, done, refused};

/// The pack compiled into the build with no body: the set-up of every test (nothing by hand).
fn opened() -> Vault {
    Vault::open(Build::default().with_declaration(declaration()))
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

/// The pack's own row of the catalogue, with the stored row it was read from.
fn catalogue_row(vault: &mut Vault) -> (Row, CatalogueRow) {
    let key = core_pack::row_key(&PACK);
    let (_, row) = scan(vault).into_iter().find(|(at, _)| *at == key).expect("the pack has its catalogue row");
    let read = row.read::<CatalogueRow>().expect("a catalogue row in its stored form");
    (row, read)
}

/// The keys of every stored row of `table`.
fn keys_of(vault: &mut Vault, table: &Name) -> Vec<RowKey> {
    scan(vault).into_iter().filter(|(key, _)| &key.table == table).map(|(key, _)| key).collect()
}

/// No receipt names a name of the pack's, and none is an act of a pack (a pack with no body starts no act).
fn assert_nothing_of_the_pack(receipts: &[Receipt]) {
    for receipt in receipts {
        assert!(!receipt.verb.is_under(&PACK), "no act of a discovery name: {}", receipt.verb);
        assert_ne!(receipt.actor.kind, HolderKind::Pack, "no act of a pack's own: {}", receipt.verb);
    }
}

/// The sentence 6.1 without its job (the job waits for G22): the pack installs with no body; its two kinds and its six
/// files are in the catalogue at the pin in force, each file pinned by the hash and length of its bytes; the install
/// writes no row of the pack's kinds and arms nothing (no due row is added; the ticks after it run no act of a pack).
#[test]
fn the_pack_installs_with_no_body_two_kinds_and_six_files_are_in_the_catalogue_pinned_by_hash_the_install_writes_no_row_and_arms_nothing() {
    let mut vault = opened();
    let due_before = keys_of(&mut vault, &core_schedule::TABLE_DUE);
    let claims_before = keys_of(&mut vault, &core_pack_api::rows::memory::TABLE_CLAIM);
    let install = vault.install(&declaration());
    assert!(install.refused.is_empty(), "the install refused nothing: {:?}", install.refused);

    let (row, read) = catalogue_row(&mut vault);
    assert_eq!(read.state, PackState::Active, "the pack is active");
    let pin = read.pin_in_force().expect("a pin in force");
    assert_eq!(pin.hash, declaration().content_hash(), "the pin in force is the declaration's own hash");
    let pinned = read.declaration(&pin.hash).expect("the catalogue holds the pinned declaration");
    assert_eq!(pinned.body, core_pack_api::BodyForm::None);
    assert_eq!(pinned.kinds.iter().map(|k| k.name.clone()).collect::<Vec<_>>(), vec![kinds::ASSUMPTION, kinds::CALL]);
    let found = (row, read);
    for (path, bytes) in files::ALL {
        let file = core_pack::file_in_force(&PACK, Some(&found), path).expect("the file is in force at the pin");
        assert_eq!((file.pin.hash, file.file.hash, file.file.len), (pin.hash, ContentHash::of(bytes), bytes.len() as u64), "{path} is pinned by its bytes");
    }
    assert_eq!(pinned.files.len(), 6, "six files, no more");

    assert_eq!(keys_of(&mut vault, &core_schedule::TABLE_DUE), due_before, "the install armed nothing");
    assert_eq!(keys_of(&mut vault, &core_pack_api::rows::memory::TABLE_CLAIM), claims_before, "the install wrote no claim");
    assert!(scan(&mut vault).iter().all(|(_, row)| !row.kind.is_under(&PACK)), "no row of a kind of the pack's");
    let ticks = vault.tick_reports(4);
    assert!(ticks.iter().all(|t| t.refused.is_empty()), "a tick refuses nothing of a pack with no body");
    assert_nothing_of_the_pack(&install.receipts.into_iter().chain(ticks.into_iter().flat_map(|t| t.receipts)).collect::<Vec<_>>());
    assert_eq!(keys_of(&mut vault, &core_schedule::TABLE_DUE), due_before, "nor did the ticks after it");
}

/// The job half of the sentence 6.1, as it stands today: a build that compiles the pack WITH the watch declared does
/// not open; the build refuses a bodyless pack's job (`pack.nothing_runs_it`). The day G22 lands this test turns.
#[test]
fn todays_build_refuses_the_watch_of_a_bodyless_pack_need_g22() {
    let mut with_the_watch = declaration();
    with_the_watch.jobs = vec![watch_job()];
    let machine = Machine::new();
    let opening = proofs_host::Opening { compiled: vec![with_the_watch], ..machine.opening() };
    let refusal = match proofs_host::Host::open(opening) {
        Ok(_) => panic!("a bodyless pack with the watch declared opens: G22 has landed, declare the watch"),
        Err(refusal) => refusal,
    };
    assert_eq!(refusal.word, core_pack::words::NOTHING_RUNS_IT, "{refusal}");
}

/// The sentence 6.8, the half that is this pack's: its declaration reaches no effect of its own (no verb, no effect,
/// no outside request, no port, no key, no Grant asked); after its install through the base host the pack holds no
/// Grant, and no row the vault held before the install is gone after it and its ticks (it deletes nothing). The
/// half about the watch's spending (each search and model call behind its own verb's hold) waits for G22.
#[test]
fn the_declaration_reaches_no_effect_of_its_own_it_holds_nothing_and_deletes_nothing() {
    let d = declaration();
    assert!(d.verbs.is_empty() && d.effects.is_empty() && d.requests.shapes.is_empty(), "no verb, no effect, no request");
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.keys.is_empty() && d.risky_asked.is_empty(), "no port, no key, no risky ask");
    assert!(d.grant_asked.powers.is_empty() && d.agents.is_empty() && d.sealed_formats.is_empty(), "no Grant, no agent, no sealed format");
    let mut vault = opened();
    let before: Vec<RowKey> = scan(&mut vault).into_iter().map(|(key, _)| key).collect();
    vault.install(&declaration());
    vault.tick_reports(4);
    let after: Vec<RowKey> = scan(&mut vault).into_iter().map(|(key, _)| key).collect();
    // The log's head is no row of anyone's: in a rooted vault the install is the installer's own signed act (PK-7,
    // F17, row read-catalogue), so the head moves to it and the head it replaces is the one row of the log that goes.
    let gone: Vec<&RowKey> = before.iter().filter(|key| !after.contains(key) && key.table != core_vault::log::TABLE_HEAD).collect();
    assert_eq!(gone, Vec::<&RowKey>::new(), "the install deleted no row");
    let of_the_pack = pack_holder(&PACK);
    let grants: Vec<GrantRow> = vault.rows_of(&TABLE_GRANT);
    vault.reopen();
    assert!(!grants.is_empty(), "the vault's grants are read (the Owner's own stands)");
    assert!(grants.iter().all(|row| !matches!(row, GrantRow::Vault { grant, .. } if grant.holder == of_the_pack)), "the install gave the pack no Grant");
}

/// The close, reopen and tick every pack owes: after the install, a close and a reopen, the ticks owe nothing of this
/// pack (they refuse nothing and run no act of a pack), the pin in force is the same and no row was added by them.
#[test]
fn after_a_close_and_a_reopen_a_tick_owes_nothing_of_this_pack_and_the_pin_holds() {
    let mut vault = opened();
    vault.install(&declaration());
    let pin = catalogue_row(&mut vault).1.pin_in_force();
    vault.reopen();
    let ticks = vault.tick_reports(4);
    assert!(ticks.iter().all(|t| t.refused.is_empty()), "the ticks after the reopen refuse nothing");
    assert_nothing_of_the_pack(&ticks.into_iter().flat_map(|t| t.receipts).collect::<Vec<_>>());
    assert_eq!(catalogue_row(&mut vault).1.pin_in_force(), pin, "the same pin is in force after the reopen");
    assert!(scan(&mut vault).iter().all(|(_, row)| !row.kind.is_under(&PACK)), "still no row of a kind of the pack's");
}

/// A place of the vault's for the marker's rows.
fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("discovery.tests"), &[b"a project"]))
}

/// A claim at the project's place, through the core's own verb's input form.
fn claim(subject: EntityId, kind: Name, predicate: Name, value: &str, origin: &[u8], written_from: Vec<RowKey>) -> ActInput {
    let input = StateClaimInput {
        kind,
        subject,
        predicate,
        value: value.into(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Critical,
        level: level::PRIVATE,
        written_from,
        origin: origin.to_vec(),
    };
    ActInput { place: Some(project()), args: postcard::to_allocvec(&input).expect("plain data"), ..ActInput::default() }
}

/// The marker for CORE-WRITES-PACK-ROWS (passes no sentence; the sentences 6.3, 6.4 and 6.7 wait for it): what the core's
/// generic Memory verbs do today for a `discovery.assumption` claim that names an evidence row. The Owner writes an
/// evidence row (a claim of Memory's own kind) with the core's verb; the same verb REFUSES an assumption of this
/// pack's kind naming it, to the Owner too (`gate.row_of_a_packs_kind`), so no assumption stands; the Owner's erase of
/// the evidence row then leaves none of its words in any stored row. The day CORE-WRITES-PACK-ROWS lands this test
/// turns: the refusal is gone, and the sentence 6.3 is proved in its place.
#[test]
fn todays_core_refuses_an_assumption_of_the_packs_kind_and_erases_its_evidence_alone_need_core_writes_pack_rows() {
    let mut vault = opened();
    vault.install(&declaration());
    const WORDS: &str = "eleven of twelve shops paid a deposit";
    // The subject: a member's own entity (Memory's, under their id) stands for the project's; a claim needs one.
    let founder = EntityId(vault.let_in("a founder", None).person.0);
    let evidence = claim(founder, Name::new("memory.claim"), Name::new("discovery.tests_observed"), WORDS, b"the evidence", Vec::new());
    let evidence: RowKey = decode(&done(vault.owner_frame(STATE_CLAIM, evidence, project()), &STATE_CLAIM).0);
    assert!(!holding(&mut vault, WORDS.as_bytes()).is_empty(), "the evidence's words are stored before the erase");

    let assumption = claim(founder, kinds::ASSUMPTION, predicates::assumption::UNTESTED, "shops pay before they see the product", b"an assumption", vec![evidence.clone()]);
    let tried = refused(vault.owner_frame(STATE_CLAIM, assumption, project()));
    assert_eq!(tried.word.as_str(), "gate.row_of_a_packs_kind", "the core's verb writes no claim of the pack's kind: {tried}");
    assert!(scan(&mut vault).iter().all(|(_, row)| !row.kind.is_under(&PACK)), "no assumption stands");

    vault.erase(&evidence, project());
    assert_eq!(holding(&mut vault, WORDS.as_bytes()), Vec::<String>::new(), "the erase left none of the evidence's words");
}
