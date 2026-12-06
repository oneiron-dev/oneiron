//! The pack `search-visibility` in a real, rooted vault through the base host, one test per sentence of its gate
//! (the table in the pack's `NOTES.md`), each named as what it proves. The set-up is `proofs-host`'s. A sentence
//! that waits for a pack that has not landed (`web`, `skills`) or for the core (G14) is not tested here: `NOTES.md`
//! says NOT PASSED with the id.

use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueAnswer, CatalogueListing};
use core_gate::tick::TickReport;
use core_pack::PackState;
use core_pack::catalogue::read_row;
use core_pack::{file_in_force, serve};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_search_visibility::{FILES, PACK, declaration};
use proofs_host::{Build, Vault, decode, done};
use std::collections::BTreeSet;

fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// The Owner installs the pack with the core's verb and one tick; the install's answer.
fn install(vault: &mut Vault) -> CatalogueAnswer {
    let frame = ActInput { args: declaration().encode(), ..ActInput::default() };
    let answer = decode(&done(vault.owner_frame(core_pack::verbs::INSTALL, frame, vault_place()), &core_pack::verbs::INSTALL).0);
    vault.tick_after(100);
    answer
}

/// Every stored row's key.
fn row_keys(vault: &mut Vault) -> BTreeSet<RowKey> {
    let keys = vault.stored_rows().into_iter().map(|(key, _)| key).collect();
    vault.reopen();
    keys
}

/// A row is of this pack when its table or its kind is named under the pack.
fn rows_of_this_pack(vault: &mut Vault) -> Vec<String> {
    let under = |name: &Name| name.as_str().starts_with(PACK.as_str());
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| under(&key.table) || under(&row.kind)).map(|(key, _)| key.table.to_string()).collect();
    vault.reopen();
    rows
}

/// No receipt of these ticks is an act of a pack: nothing ran as a pack's own in the ticks run.
fn no_act_of_a_pack(reports: &[TickReport]) {
    let acts: Vec<&Name> = reports.iter().flat_map(|r| &r.receipts).filter(|r| r.actor.kind == HolderKind::Pack).map(|r| &r.verb).collect();
    assert!(acts.is_empty(), "a pack's own act ran: {acts:?}");
}

/// What the catalogue answers for each declared file, from the catalogue row as it is stored now.
fn files_in_force(vault: &mut Vault) -> Vec<(&'static [u8], Result<core_pack::PackFile, core_pack_api::base::register::Refusal>)> {
    vault.close();
    let store = vault.machine.closed_store();
    let found = read_row(&store.snapshot(), &PACK).expect("the catalogue row reads");
    let files = FILES.iter().map(|(path, bytes)| (*bytes, file_in_force(&PACK, found.as_ref(), path))).collect();
    assert!(file_in_force(&PACK, found.as_ref(), "skills/other/SKILL.md").is_err(), "an undeclared file is refused");
    drop(store);
    vault.reopen();
    files
}

/// Its files as the catalogue row in force pins them: the length and hash of each declared file are the crate's
/// bytes', so those bytes are served and other bytes are not.
fn files_pinned_by_hash(vault: &mut Vault) {
    for (bytes, file) in files_in_force(vault) {
        let file = file.expect("declared at the pin in force");
        assert!(serve(&file, Some(bytes)).is_ok(), "{} is pinned by the hash of its bytes", file.file.path);
        assert!(serve(&file, Some(b"other bytes")).is_err(), "{}: other bytes are not the pinned file", file.file.path);
    }
}

/// Sentence 1, and "an install asks no power".
#[test]
fn the_pack_installs_with_no_body_its_files_pinned_by_hash_writing_no_row_declaring_no_verb_arming_nothing() {
    let mut vault = Vault::open(Build::default());
    let before = row_keys(&mut vault);
    let installed = install(&mut vault);
    assert!(installed.give_asked.is_empty(), "the install asks no power: {:?}", installed.give_asked);
    assert!(vault.open_asks().is_empty(), "the install leaves nothing for the Owner to answer");

    let listing: CatalogueListing = vault.owner(pack_verbs::LIST_CATALOGUE, &pack_verbs::Nothing, vault_place());
    let entry = listing.packs.iter().find(|p| p.name == PACK).expect("the pack is in the catalogue");
    assert_eq!(entry.state, PackState::Active, "a pack with no body lands active, with no test run");
    assert_eq!(entry.pin_in_force.as_ref().map(|pin| pin.hash), Some(declaration().content_hash()));
    files_pinned_by_hash(&mut vault);

    let verbs: Vec<pack_verbs::VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &pack_verbs::Nothing, vault_place());
    assert!(verbs.iter().all(|v| v.owner != PACK), "the pack declares no verb");
    no_act_of_a_pack(&vault.tick_reports(3));

    let written: Vec<RowKey> = row_keys(&mut vault).difference(&before).cloned().collect();
    assert!(written.iter().any(|key| key.table == core_pack::catalogue::TABLE_CATALOGUE), "the scan sees the catalogue row");
    let armed: Vec<&RowKey> = written.iter().filter(|key| key.table == core_schedule::TABLE_DUE || key.table == core_schedule::TABLE_DUE_INDEX).collect();
    assert!(armed.is_empty(), "the install arms nothing: no due row is stored: {armed:?}");
    assert_eq!(rows_of_this_pack(&mut vault), Vec::<String>::new(), "the install writes no row of the pack's");
}

/// Sentences 2 and 5, the half the core has today: once the Owner removes the pack, the catalogue serves none of
/// its files (`pack.not_installed`) and no row of the pack remains. The find of `skills` waits (G14, `NOTES.md`).
#[test]
fn after_the_owner_removes_the_pack_its_files_are_refused_not_installed_and_no_row_of_it_remains() {
    let mut vault = Vault::open(Build::default());
    install(&mut vault);
    let removed: CatalogueAnswer = vault.owner(core_pack::verbs::REMOVE, &PACK, vault_place());
    assert_eq!(removed.row.as_ref().map(|row| row.state), Some(PackState::Removed));
    vault.tick_after(100);
    for (_, file) in files_in_force(&mut vault) {
        let refusal = file.expect_err("a removed pack's file is not served");
        assert_eq!(refusal.word, core_pack::words::NOT_INSTALLED, "{refusal:?}");
    }
    assert_eq!(rows_of_this_pack(&mut vault), Vec::<String>::new(), "no row of the pack remains");
}

/// Sentence 4, this pack's half: after a close, a reopen and a tick the pack is in force at the same pin with the
/// same files, and nothing of this pack ran in between. The kept page and the note wait for the pack `web`.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_pin_and_files_are_the_same_and_nothing_of_this_pack_ran() {
    let mut vault = Vault::open(Build::default());
    install(&mut vault);
    let pin = |vault: &mut Vault| {
        let listing: CatalogueListing = vault.owner(pack_verbs::LIST_CATALOGUE, &pack_verbs::Nothing, vault_place());
        listing.packs.into_iter().find(|p| p.name == PACK).and_then(|p| p.pin_in_force)
    };
    let first = pin(&mut vault).expect("in force");
    vault.close();
    vault.reopen();
    no_act_of_a_pack(&vault.tick_reports(2));
    assert_eq!(pin(&mut vault), Some(first), "the same pin after the reopen");
    files_pinned_by_hash(&mut vault);
    assert_eq!(rows_of_this_pack(&mut vault), Vec::<String>::new(), "the pack holds no row");
}
