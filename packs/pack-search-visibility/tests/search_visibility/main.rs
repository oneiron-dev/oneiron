//! The pack `search-visibility` in a real, rooted vault through the base host, one test per sentence of its gate
//! (the pack brief `search-visibility`, section 6), each named as its sentence. The set-up is `proofs-host`'s.
//! A sentence that waits for a pack that has not landed (`web-access`, `skills`) or for the core (G14) is not
//! tested here: the pack's `NOTES.md` says NOT PASSED with the id.

mod skills_stand_in;

use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueAnswer, CatalogueListing};
use core_gate::tick::TickReport;
use core_pack::PackState;
use core_pack::catalogue::read_row;
use core_pack::{file_in_force, serve};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_search_visibility::{FILES, PACK, declaration};
use proofs_host::{Build, Vault, decode, done};
use skills_stand_in::{FILE_UNREADABLE, SAVE, SaveArgs, Saved, read_skill_file, skills_stand_in};
use std::collections::BTreeSet;

const TEST: Purpose = Purpose::new("search_visibility.real_vault_test");

fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// The project's place: no notion makes worlds, any id names one.
fn project() -> Place {
    Place::whole_world(Id::of(TEST, &[b"the owner's product"]))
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

/// No receipt of these ticks is an act of a pack: nothing was armed or ran as a pack's own.
fn no_act_of_a_pack(reports: &[TickReport]) {
    let acts: Vec<&Name> = reports.iter().flat_map(|r| &r.receipts).filter(|r| r.actor.kind == HolderKind::Pack).map(|r| &r.verb).collect();
    assert!(acts.is_empty(), "a pack's own act ran: {acts:?}");
}

/// Its files as the catalogue row in force pins them: each declared file is served for exactly its bytes, and
/// a file it does not declare is refused.
fn files_pinned_by_hash(vault: &mut Vault) {
    vault.close();
    let store = vault.machine.closed_store();
    let found = read_row(&store.snapshot(), &PACK).expect("the catalogue row reads");
    for (path, bytes) in FILES {
        let file = file_in_force(&PACK, found.as_ref(), path).expect("declared at the pin in force");
        assert!(serve(&file, Some(bytes)).is_ok(), "{path} is pinned by the hash of its bytes");
        assert!(serve(&file, Some(b"other bytes")).is_err(), "{path}: other bytes are not the pinned file");
    }
    assert!(file_in_force(&PACK, found.as_ref(), "skills/other/SKILL.md").is_err(), "an undeclared file is refused");
    drop(store);
    vault.reopen();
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
    assert_eq!(rows_of_this_pack(&mut vault), Vec::<String>::new(), "the install writes no row of the pack's");
}

/// Sentence 2, its first half as far as `skills` is not here: each skill file has the form `skills` publishes,
/// read by a stand-in of `skills` through the Gate, from the bytes the core pinned. The find, and the find after
/// a removal, wait for `skills` and for the core's G14 (NOT PASSED, `NOTES.md`).
#[test]
fn the_skills_have_the_form_skills_publishes_read_from_the_pinned_bytes() {
    let (stand_in, body) = skills_stand_in();
    let mut vault = Vault::open(Build::default().with_pack(stand_in.clone(), body));
    vault.install(&stand_in);
    install(&mut vault);
    files_pinned_by_hash(&mut vault);
    let skills: Vec<_> = FILES.iter().filter(|(path, _)| path.starts_with("skills/")).collect();
    assert_eq!(skills.len(), 4, "the four skills of CHOICE[SV-2]");
    for (path, bytes) in skills {
        let folder = path.trim_start_matches("skills/").trim_end_matches("/SKILL.md");
        assert_eq!(read_skill_file(std::str::from_utf8(bytes).unwrap()).as_deref(), Ok(folder), "{path}: its name is its folder's");
        let args = SaveArgs { file: String::from_utf8(bytes.to_vec()).unwrap(), files: Vec::new(), protected: false, shipped_by: Some(PACK) };
        let saved: Saved = vault.owner(SAVE, &args, project());
        let pinned = core_pack_api::ContentHash::of(bytes);
        assert_eq!(saved.hash, core_pack_api::base::hex::encode(&pinned.0), "{path}: the hash kept is the hash pinned");
        assert!(saved.wrote);
    }
    // The stand-in refuses what does not read: a key the form does not list.
    let broken = SaveArgs { file: "---\nname: x\ndescription: y\nsource: z\n---\ntext\n".into(), files: Vec::new(), protected: false, shipped_by: None };
    let refused = vault.owner_answer(SAVE, &broken, project());
    assert!(format!("{refused:?}").contains(FILE_UNREADABLE.as_str()), "{refused:?}");
}

/// Sentence 4, this pack's half: after a close, a reopen and a tick the pack is in force at the same pin with the
/// same files, and nothing of this pack ran in between. The kept page and the note wait for `web-access`.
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
