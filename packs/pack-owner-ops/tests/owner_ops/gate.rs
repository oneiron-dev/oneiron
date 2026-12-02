//! The sentences of the gate (the brief's section 6), one test each where the core as it stands can prove it.
//! Sentences 2, 3 and 4 wait for G14 (a file of one pack read by another) and G30 (a pack brings its agent): no
//! test stands for them (NOTES.md).

use super::skills_stand_in::{self as stand_in, FILE_UNREADABLE, SAVE, SaveArgs, Saved, SkillState};
use super::{entry, files_on_disk, install_answer, pinned_declaration, vault_place};
use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueAnswer, VerbListed};
use core_pack::PackState;
use pack_owner_ops::{PACK, declaration, skills};
use proofs_host::{Build, Vault, refused};

/// Sentence 1. The pack installs with no body: its files are in the catalogue, pinned by hash; the install writes
/// no row, declares no verb, asks for no power and arms nothing.
#[test]
fn the_pack_installs_with_no_body_its_files_pinned_by_hash_and_it_writes_no_row_declares_no_verb_asks_no_power_arms_nothing() {
    let mut vault = Vault::open(Build::default());
    let (installed, receipt) = install_answer(&mut vault);
    assert_eq!(installed.row.as_ref().map(|row| row.state), Some(PackState::Active), "in force at once: no code, no candidate");
    assert!(installed.give_asked.is_empty(), "the install asks for no power: {:?}", installed.give_asked);
    assert!(!receipt.changed.is_empty(), "the install's receipt names what it put");
    assert!(receipt.changed.iter().all(|key| !key.table.is_under(&PACK)), "no row of the pack's: {:?}", receipt.changed);
    let after = vault.ticks(4);
    assert!(after.iter().all(|r| !r.verb.is_under(&PACK)), "nothing of the pack runs or is armed: {after:?}");
    assert!(vault.open_asks().is_empty(), "no ask of the Owner is opened");
    let verbs: Vec<VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &pack_verbs::Nothing, vault_place());
    assert!(!verbs.is_empty() && verbs.iter().all(|verb| verb.owner != PACK), "the core's verbs are listed and none is the pack's");
    let in_force = entry(&mut vault);
    assert_eq!(in_force.pin_in_force.map(|pin| pin.hash), Some(declaration().content_hash()), "pinned by the declaration's hash");
    let pinned = pinned_declaration(&mut vault);
    assert_eq!(pinned.files, files_on_disk(), "each declared file is pinned by the hash of its bytes in the crate");
    assert_eq!(pinned.files.len(), 1 + skills::ALL.len(), "PACK.md and one file per skill");
    let own_rows: Vec<String> = vault.stored_rows().into_iter().filter(|(key, row)| key.table.is_under(&PACK) || row.kind.is_under(&PACK)).map(|(key, _)| key.table.to_string()).collect();
    assert!(own_rows.is_empty(), "no stored row is the pack's: {own_rows:?}");
}

/// Sentence 2, first half (its second half waits for G14). Each skill file has the form `skills` publishes: the
/// stand-in for `skills` reads it and saves it, and the hash it records is the hash the core pinned for the file.
#[test]
fn each_skill_file_has_the_form_skills_publishes_and_the_hash_it_records_is_the_one_the_catalogue_pins() {
    let mut vault = Vault::open(Build::default().with_pack(stand_in::declaration(), stand_in::body()));
    vault.install(&stand_in::declaration());
    vault.install(&declaration());
    let pinned = pinned_declaration(&mut vault);
    vault.reopen();
    let save = |file: &str| SaveArgs { file: file.to_string(), files: Vec::new(), protected: false, shipped_by: Some(PACK) };
    for (name, path, bytes) in skills::ALL {
        let text = std::str::from_utf8(bytes).expect("a skill file is UTF-8");
        let fields = stand_in::read_skill_file(text).unwrap_or_else(|refusal| panic!("{path}: {}", refusal.why));
        assert_eq!(fields.iter().find(|(key, _)| key == "name").map(|(_, value)| value.as_str()), Some(name), "{path}: its name is its folder's");
        let saved: Saved = vault.owner(SAVE, &save(text), vault_place());
        let pin = pinned.files.iter().find(|file| file.path == path).expect("the file is declared");
        assert_eq!((saved.hash, saved.state, saved.wrote), (stand_in::hex(&pin.hash), SkillState::InUse, true), "{path}");
    }
    // The reader reads: a file with a key named twice is refused, so the files above passed for their form.
    let twice = String::from_utf8(skills::DELEGATION.2.to_vec()).unwrap().replacen("---\nname:", "---\nname: twice\nname:", 1);
    assert_eq!(refused(vault.owner_answer(SAVE, &save(&twice), vault_place())).word, FILE_UNREADABLE);
}

/// Sentence 5, the pack's half (the note and the Grant wait for G14 and G30). After a close, a reopen and a tick
/// the pack reads back unchanged, and nothing of this pack ran in between.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_pack_reads_back_unchanged_and_nothing_of_it_ran() {
    let mut vault = Vault::open(Build::default());
    vault.install(&declaration());
    let before = entry(&mut vault);
    vault.close();
    vault.reopen();
    let receipts = vault.ticks(4);
    assert!(receipts.iter().all(|r| !r.verb.is_under(&PACK)), "nothing of the pack ran: {receipts:?}");
    assert_eq!(entry(&mut vault), before, "the catalogue entry reads back unchanged");
    assert_eq!(pinned_declaration(&mut vault), declaration(), "the pinned declaration reads back unchanged");
}

/// Sentence 6, the pack's half (the note and its erase wait for G14 and G30): this pack holds no row that remains,
/// before its removal or after it.
#[test]
fn this_pack_holds_no_row_that_remains_after_its_removal() {
    let mut vault = Vault::open(Build::default());
    vault.install(&declaration());
    let removed: CatalogueAnswer = vault.owner(core_pack::verbs::REMOVE, &PACK, vault_place());
    assert_eq!(removed.row.map(|row| row.state), Some(PackState::Removed));
    vault.ticks(4);
    let own_rows: Vec<String> = vault.stored_rows().into_iter().filter(|(key, row)| key.table.is_under(&PACK) || row.kind.is_under(&PACK)).map(|(key, _)| key.table.to_string()).collect();
    assert!(own_rows.is_empty(), "no stored row is the pack's: {own_rows:?}");
}

/// Sentence 7, the pack's half. No skill of this pack can remove an Owner, take a Grant back, move money or let a
/// secret leave: the declaration in force reaches nothing (no verb, hook, job, effect, port, request, Grant or
/// trust asked), and no skill file names a tool it needs. It only proposes.
#[test]
fn no_skill_of_this_pack_can_remove_an_owner_take_a_grant_back_or_move_money_it_only_proposes() {
    let mut vault = Vault::open(Build::default());
    vault.install(&declaration());
    let d = pinned_declaration(&mut vault);
    assert!(d.verbs.is_empty() && d.hooks.is_empty() && d.jobs.is_empty() && d.effects.is_empty(), "nothing runs");
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.requests == Default::default(), "nothing leaves");
    assert!(d.grant_asked.powers.is_empty() && d.trust_asked.setting_classes.is_empty() && d.words.role_presets.is_empty(), "no power asked or given");
    assert!(d.keys.is_empty() && d.kinds.is_empty() && d.hears.is_empty(), "no Setting, no row, nothing heard");
    for (_, path, bytes) in skills::ALL {
        let fields = stand_in::read_skill_file(std::str::from_utf8(bytes).unwrap()).expect("reads");
        assert!(fields.iter().all(|(key, _)| key != "allowed-tools" && !key.starts_with("requires-")), "{path} names no tool");
    }
}
