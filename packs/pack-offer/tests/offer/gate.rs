//! The sentences of the gate (brief offer.md section 6). The pack has no body: it is installed with the core's
//! verb and one tick, nothing by hand, and every assertion reads the vault through the Gate or by a scan of every
//! stored row.

use super::skills_stand_in::{self as skills, SaveArgs, Saved, SkillState};
use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueAnswer, CatalogueListing, Nothing, VerbListed};
use core_gate::tick::TickReport;
use core_pack::catalogue::{CatalogueRow, row_key};
use core_pack::{PackState, verbs as pv};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActInput, Declaration};
use pack_notes::forms::{ListArgs, NoteSeen, PutArgs, PutOutput};
use pack_offer::{PACK, SKILLS, declaration};
use proofs_host::{Build, Vault, decode, done, refused_with_receipt};

fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// A project's place for the brief.
fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("offer.gate_test"), &[b"a project"]))
}

/// The core's install verb and one tick, reading the catalogue's answer.
fn install(vault: &mut Vault, d: &Declaration) -> (CatalogueAnswer, TickReport) {
    let frame = ActInput { args: d.encode(), ..ActInput::default() };
    let answer: CatalogueAnswer = decode(&done(vault.owner_frame(pv::INSTALL, frame, vault_place()), &pv::INSTALL).0);
    (answer, vault.tick_after(100))
}

/// Every stored row whose table, kind or key is under the pack's name.
fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let under = |name: &str| name.starts_with("offer.") || name == "offer";
    let catalogue = row_key(&PACK);
    vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| *key != catalogue && (under(key.table.as_str()) || under(row.kind.as_str()) || key.key.starts_with(b"offer.")))
        .map(|(key, row)| format!("{} ({})", key.table, row.kind))
        .collect()
}

/// The pack's catalogue row, as stored.
fn catalogue_row(vault: &mut Vault) -> CatalogueRow {
    let key = row_key(&PACK);
    let (_, row) = vault.stored_rows().into_iter().find(|(k, _)| *k == key).expect("the pack's catalogue row is stored");
    row.read::<CatalogueRow>().expect("the catalogue row reads")
}

#[test]
fn the_pack_installs_with_no_body_writes_no_row_declares_no_verb_and_arms_nothing() {
    let mut vault = Vault::open(Build::default());
    let (answer, report) = install(&mut vault, &declaration());
    assert_eq!(answer.row.map(|r| r.state), Some(PackState::Active), "a pack with no body lands active, with no test run to wait for");
    let listing: CatalogueListing = vault.owner(pack_verbs::LIST_CATALOGUE, &Nothing, vault_place());
    let entry = listing.packs.iter().find(|p| p.name == PACK).expect("the pack is in the catalogue");
    assert_eq!(entry.pin_in_force.as_ref().map(|p| p.hash), Some(declaration().content_hash()));
    let verbs: Vec<VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &Nothing, vault_place());
    assert!(verbs.iter().any(|v| v.owner.as_str() == "core"), "the listing names the verbs in force");
    assert!(verbs.iter().all(|v| v.owner != PACK), "no verb of this pack is in force");
    let reports = [vec![report], vault.tick_reports(3)].concat();
    assert!(reports.iter().flat_map(|r| &r.receipts).all(|r| !r.verb.as_str().starts_with("offer.")), "nothing of this pack ran");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "the install wrote no row of this pack");
}

#[test]
fn its_declared_files_are_in_the_catalogue_pinned_by_their_hashes() {
    let mut vault = Vault::open(Build::default());
    install(&mut vault, &declaration());
    let row = catalogue_row(&mut vault);
    let pin = row.pin_in_force().expect("a pin in force");
    let pinned = row.declaration(&pin.hash).expect("the pinned declaration is held");
    let paths: Vec<&str> = pinned.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths.len(), 1 + SKILLS.len());
    assert!(paths.contains(&"PACK.md"));
    for (name, bytes) in SKILLS {
        let path = format!("skills/{name}/SKILL.md");
        let file = pinned.files.iter().find(|f| f.path == path).unwrap_or_else(|| panic!("{path} is declared"));
        assert_eq!((file.hash, file.len), (core_pack_api::ContentHash::of(bytes), bytes.len() as u64), "{path} is pinned by the hash of its bytes");
    }
}

#[test]
fn an_install_asks_no_power() {
    let mut vault = Vault::open(Build::default());
    let (answer, _) = install(&mut vault, &declaration());
    assert!(answer.give_asked.is_empty(), "the pack asks no power for itself");
    assert!(vault.open_asks().is_empty(), "no ask is open after the install");
}

/// Sentence 2, the part that holds without `skills`: each file has the form `skills` publishes, read by a stand-in
/// of `skills` that reads as its names file says, and the hash it records is the hash the core pinned. The find
/// of `skills`, and the files gone from it after a remove, need the core's G14: NOT PASSED.
#[test]
fn each_skill_file_has_the_form_skills_publishes() {
    let mut vault = Vault::open(Build::default().with_pack(skills::declaration(), skills::body()));
    vault.install(&skills::declaration());
    install(&mut vault, &declaration());
    let pinned = catalogue_row(&mut vault);
    let pinned = pinned.declaration(&pinned.pin_in_force().expect("a pin").hash).expect("held");
    vault.reopen();
    let save = |file: &[u8]| SaveArgs { file: String::from_utf8(file.to_vec()).expect("UTF-8"), files: Vec::new(), protected: false, shipped_by: None };
    // The stand-in bites: a key named twice is refused, so a pass below is a read, not a nod.
    let twice = b"---\nname: x\nname: x\ndescription: y\n---\ntext\n";
    let (refusal, _) = refused_with_receipt(vault.owner_answer(skills::SAVE, &save(twice), project()));
    assert_eq!(refusal.word, skills::FILE_UNREADABLE);
    for (name, bytes) in SKILLS {
        let saved: Saved = vault.owner(skills::SAVE, &save(bytes), project());
        let file = pinned.files.iter().find(|f| f.path == format!("skills/{name}/SKILL.md")).expect("declared");
        let pinned_hex: String = file.hash.0.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!((saved.hash, saved.state, saved.wrote), (pinned_hex, SkillState::InUse, true), "{name}");
        assert_eq!(skills::read_skill_file(std::str::from_utf8(bytes).expect("UTF-8")).ok().as_deref(), Some(name), "the field name is the folder's name");
    }
}

/// Sentence 4, on the `notes` pack as it stands (its kind `notes.note`; it has no kind `brief` yet).
#[test]
fn after_a_close_a_reopen_and_a_tick_the_brief_reads_back_unchanged_and_nothing_of_this_pack_ran() {
    let mut vault = Vault::open(Build::default().with_pack(pack_notes::declaration(), pack_notes::body()));
    vault.install(&pack_notes::declaration());
    install(&mut vault, &declaration());
    let brief = "Offer\nFor small studios instead of spreadsheets. Tier Studio, 40 EUR a month. Trial of 14 days, no payment method asked.";
    let put: PutOutput = vault.owner(pack_notes::verbs::PUT, &PutArgs { text: brief.into() }, project());
    vault.close();
    vault.reopen();
    let reports = vault.tick_reports(3);
    let notes: Vec<NoteSeen> = vault.owner(pack_notes::verbs::LIST, &ListArgs::default(), project());
    let read = notes.iter().find(|n| n.note == put.note).expect("the brief is listed");
    assert_eq!(read.text, brief);
    assert!(reports.iter().flat_map(|r| &r.receipts).all(|r| !r.verb.as_str().starts_with("offer.")), "nothing of this pack ran");
}

/// Sentence 5, the part of this pack: once removed, it holds no row that remains; its catalogue row (the core's)
/// keeps its declaration. The member's read and the erase of the brief are `notes`' and wait for its kind `brief`.
#[test]
fn once_removed_this_pack_holds_no_row_that_remains() {
    let mut vault = Vault::open(Build::default());
    install(&mut vault, &declaration());
    let removed: CatalogueAnswer = decode(&done(vault.owner_answer(pv::REMOVE, &PACK, vault_place()), &pv::REMOVE).0);
    assert_eq!(removed.row.map(|r| r.state), Some(PackState::Removed));
    vault.tick_after(100);
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new());
    assert_eq!(catalogue_row(&mut vault).state, PackState::Removed, "the scan saw the pack's catalogue row");
}

/// Sentence 6: no payment is set up, changed or taken; no secret leaves; nothing is deleted. The declaration in
/// force has no verb, effect, request, port, job, hook, Setting or Grant: there is no way for it to reach one.
#[test]
fn no_payment_is_set_up_changed_or_taken_by_this_pack_and_it_deletes_nothing() {
    let mut vault = Vault::open(Build::default());
    install(&mut vault, &declaration());
    let row = catalogue_row(&mut vault);
    let d = row.declaration(&row.pin_in_force().expect("a pin").hash).expect("held");
    assert!(d.verbs.is_empty() && d.effects.is_empty() && d.requests.shapes.is_empty() && d.jobs.is_empty() && d.hooks.is_empty());
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.keys.is_empty() && d.grant_asked.powers.is_empty());
    assert!(d.kinds.is_empty() && d.sealed_formats.is_empty() && d.hears.is_empty());
}
