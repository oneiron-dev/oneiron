//! The sentences of the gate (brief agent-buyers.md section 6). The pack has no body: it is installed with the
//! core's verb and one tick, nothing by hand, and every assertion reads the vault through the Gate or by a scan of
//! every stored row. What an agent writes with the skills is a note of the `notes` pack (`// CHOICE[AB-1]`).

use super::skills_stand_in::{self as skills, SaveArgs, Saved, SkillState};
use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueAnswer, CatalogueListing, Nothing, VerbListed};
use core_gate::tick::TickReport;
use core_pack::catalogue::{CatalogueRow, row_key};
use core_pack::{PackState, verbs as pv};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_gate::{CallAnswer, ReceiptEnd};
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, Declaration};
use pack_agent_buyers::{PACK, SKILLS, declaration};
use pack_notes::forms::{ListArgs, NoteSeen, PutArgs};
use proofs_host::{Build, LetIn, Vault, decode, done, refused_with_receipt};

/// Words no other row of a test vault holds: the description an agent writes.
const DESCRIPTION: &str = "For agents: Quillmoor Ledger keeps a small studio's invoices. It costs 12 EUR a month per studio. \
     Call it at the address of its interface for agents; pay by the studio's own card.";

fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// The project's place, where the description is written.
fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("agent_buyers.gate_test"), &[b"a project"]))
}

/// Another project's place.
fn another_project() -> Place {
    Place::whole_world(Id::of(Purpose::new("agent_buyers.gate_test"), &[b"another project"]))
}

/// The core's install verb and one tick, reading the catalogue's answer.
fn install(vault: &mut Vault, d: &Declaration) -> (CatalogueAnswer, TickReport) {
    let frame = ActInput { args: d.encode(), ..ActInput::default() };
    let answer: CatalogueAnswer = decode(&done(vault.owner_frame(pv::INSTALL, frame, vault_place()), &pv::INSTALL).0);
    (answer, vault.tick_after(100))
}

/// A vault with `notes` and this pack installed through the core's verb.
fn vault_with_notes() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(pack_notes::declaration(), pack_notes::body()));
    vault.install(&pack_notes::declaration());
    install(&mut vault, &declaration());
    vault
}

/// An agent, a member at the project by `notes`' preset, puts the description there. An agent's write waits for a
/// person's yes (the core's Check-in; the skills say to stop and tell the owner): the Owner answers the one open
/// ask through the core's own verb and the ticks resume the put. The record's key is read from the put's receipt,
/// so no read verb keeps an answer that holds the words.
fn agent_writes_the_description(vault: &mut Vault) -> (LetIn, RowKey) {
    let agent = vault.let_in_agent("an agent of the studio", Some(project()));
    let answer = vault.call_as(&agent.key, pack_notes::verbs::PUT, &PutArgs { text: DESCRIPTION.into() }, project());
    let CallAnswer::Held { receipt, .. } = answer else { panic!("an agent's write waits for a person's yes: {answer:?}") };
    assert_eq!(receipt.verb, pack_notes::verbs::PUT);
    let receipts = vault.confirm_the_one_open_ask();
    let put = receipts.iter().find(|r| r.verb == pack_notes::verbs::PUT && r.end == ReceiptEnd::Applied).expect("the put is applied once confirmed");
    let record = put.changed.iter().find(|k| k.table == TABLE_RECORD).expect("the put wrote one record").clone();
    (agent, record)
}

/// Every stored row whose table, kind or key is under the pack's name, its catalogue row apart.
fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let under = |name: &str| name.starts_with("agent-buyers.") || name == "agent-buyers";
    let catalogue = row_key(&PACK);
    vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| *key != catalogue && (under(key.table.as_str()) || under(row.kind.as_str()) || key.key.starts_with(b"agent-buyers.")))
        .map(|(key, row)| format!("{} ({})", key.table, row.kind))
        .collect()
}

/// The pack's catalogue row, as stored.
fn catalogue_row(vault: &mut Vault) -> CatalogueRow {
    let key = row_key(&PACK);
    let (_, row) = vault.stored_rows().into_iter().find(|(k, _)| *k == key).expect("the pack's catalogue row is stored");
    row.read::<CatalogueRow>().expect("the catalogue row reads")
}

/// The declaration in force, as the catalogue holds it.
fn pinned(vault: &mut Vault) -> Declaration {
    let row = catalogue_row(vault);
    row.declaration(&row.pin_in_force().expect("a pin in force").hash).expect("the pinned declaration is held")
}

/// The key of the record a note of `notes` is.
fn record_key_of(note: &NoteSeen) -> RowKey {
    core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(note.note))
}

fn nothing_of_this_pack_ran(reports: &[TickReport]) -> bool {
    reports.iter().flat_map(|r| &r.receipts).all(|r| !r.verb.as_str().starts_with("agent-buyers."))
}

/// Sentence 1, first half (and the first of the four every pack owes: installed with no step by hand).
#[test]
fn the_pack_installs_with_no_body_writes_no_row_declares_no_verb_and_arms_nothing() {
    let mut vault = Vault::open(Build::default());
    let (answer, report) = install(&mut vault, &declaration());
    assert_eq!(answer.row.map(|r| r.state), Some(PackState::Active), "a pack with no body lands active");
    let listing: CatalogueListing = vault.owner(pack_verbs::LIST_CATALOGUE, &Nothing, vault_place());
    let entry = listing.packs.iter().find(|p| p.name == PACK).expect("the pack is in the catalogue");
    assert_eq!(entry.pin_in_force.as_ref().map(|p| p.hash), Some(declaration().content_hash()));
    let verbs: Vec<VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &Nothing, vault_place());
    assert!(verbs.iter().any(|v| v.owner.as_str() == "core"), "the listing names the verbs in force");
    assert!(verbs.iter().all(|v| v.owner != PACK), "no verb of this pack is in force");
    let reports = [vec![report], vault.tick_reports(3)].concat();
    assert!(nothing_of_this_pack_ran(&reports), "nothing of this pack ran or was armed");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "the install wrote no row of this pack");
}

/// Sentence 1, second half: its files are in the catalogue, pinned by hash.
#[test]
fn its_declared_files_are_in_the_catalogue_pinned_by_their_hashes() {
    let mut vault = Vault::open(Build::default());
    install(&mut vault, &declaration());
    let pinned = pinned(&mut vault);
    let paths: Vec<&str> = pinned.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths.len(), 1 + SKILLS.len());
    let pack_md = pinned.files.iter().find(|f| f.path == "PACK.md").expect("PACK.md is declared");
    assert_eq!(pack_md.hash, core_pack_api::ContentHash::of(pack_agent_buyers::PACK_TEXT));
    for (name, bytes) in SKILLS {
        let path = format!("skills/{name}/SKILL.md");
        let file = pinned.files.iter().find(|f| f.path == path).unwrap_or_else(|| panic!("{path} is declared"));
        assert_eq!((file.hash, file.len), (core_pack_api::ContentHash::of(bytes), bytes.len() as u64), "{path} is pinned by the hash of its bytes");
    }
}

/// The lead's line: an install asks no power.
#[test]
fn an_install_asks_no_power() {
    let mut vault = Vault::open(Build::default());
    let (answer, _) = install(&mut vault, &declaration());
    assert!(answer.give_asked.is_empty(), "the pack asks no power for itself");
    assert!(vault.open_asks().is_empty(), "no ask is open after the install");
}

/// Sentence 2, the part that holds without `skills`: each file has the form `skills` publishes, read by a stand-in
/// of `skills` that reads as its names file says, and the hash it records is the hash the core pinned. The find of
/// `skills`, and the skills gone from it after a remove, need the core's G14: NOT PASSED.
#[test]
fn each_skill_file_has_the_form_skills_publishes() {
    let mut vault = Vault::open(Build::default().with_pack(skills::declaration(), skills::body()));
    vault.install(&skills::declaration());
    install(&mut vault, &declaration());
    let pinned = pinned(&mut vault);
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

/// The lead's line, a skill promises nothing the engine does not do: every verb a skill names in `allowed-tools`
/// is in force once its pack is installed, and the core's verb through which the Owner gives the power,
/// `grant.give`, which every skill names, is the core's.
#[test]
fn every_verb_a_skill_names_is_in_force_once_its_pack_is_installed() {
    let mut vault = vault_with_notes();
    let verbs: Vec<VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &Nothing, vault_place());
    let in_force = |name: &str, owner: &str| verbs.iter().any(|v| v.name.as_str() == name && v.owner.as_str() == owner);
    assert!(in_force("grant.give", "core"));
    for (name, bytes) in SKILLS {
        let text = std::str::from_utf8(bytes).expect("UTF-8");
        assert!(text.contains("grant.give"), "{name} names the core's verb the Owner gives the power with");
        let line = text.lines().find_map(|l| l.strip_prefix("allowed-tools: ")).expect("allowed-tools");
        let tools: Vec<String> = serde_json::from_str(line).expect("a JSON array on one line");
        for tool in tools {
            // NAMES[web-access]: `web.fetch` is the read of `web-access`'s names file; that pack has not landed.
            if tool != "web.fetch" {
                assert!(in_force(&tool, "notes"), "{name}: {tool} is a verb of notes in force");
            }
        }
    }
}

/// Sentence 3, the part that holds without G14 (the skills in the agent's hand): an agent, a member at the project
/// by `notes`' preset, writes one description as a note at the project's place; it is there and not at another
/// place, and nothing of this pack ran, published or served.
#[test]
fn an_agent_writes_one_description_at_the_projects_place_and_this_pack_publishes_or_serves_nothing() {
    let mut vault = vault_with_notes();
    let (agent, record) = agent_writes_the_description(&mut vault);
    let reports = vault.tick_reports(3);
    let at_project: Vec<NoteSeen> = vault.owner(pack_notes::verbs::LIST, &ListArgs::default(), project());
    assert_eq!(at_project.len(), 1, "one description");
    assert_eq!((record_key_of(&at_project[0]), at_project[0].text.as_str(), at_project[0].writer), (record, DESCRIPTION, agent.person.0));
    let elsewhere: Vec<NoteSeen> = vault.owner(pack_notes::verbs::LIST, &ListArgs::default(), another_project());
    assert!(elsewhere.is_empty(), "the description stays at the project's place");
    assert!(nothing_of_this_pack_ran(&reports), "nothing of this pack ran");
    let d = pinned(&mut vault);
    assert!(d.verbs.is_empty() && d.ports_offered.is_empty() && d.requests.shapes.is_empty(), "the pack has nothing to publish or serve with");
}

/// Sentence 4 (and the second of the four every pack owes): after a close, a reopen and a tick the description
/// reads back unchanged; nothing of this pack ran in between.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_description_reads_back_unchanged_and_nothing_of_this_pack_ran() {
    let mut vault = vault_with_notes();
    let (_, record) = agent_writes_the_description(&mut vault);
    vault.close();
    vault.reopen();
    let reports = vault.tick_reports(3);
    let notes: Vec<NoteSeen> = vault.owner(pack_notes::verbs::LIST, &ListArgs::default(), project());
    let read = notes.iter().find(|n| record_key_of(n) == record).expect("the description is listed");
    assert_eq!(read.text, DESCRIPTION);
    assert!(nothing_of_this_pack_ran(&reports), "nothing of this pack ran");
}

/// Sentence 5 (and the third and fourth of the four every pack owes): a person with no power at the project, and
/// a member of another project, read no description there; after the core's erase of the description no stored
/// row holds its words. The erase of a whole project and the description as an artifact wait (NOTES.md).
#[test]
fn a_member_with_no_power_at_the_project_reads_no_description_and_after_its_erase_no_row_holds_it() {
    let mut vault = vault_with_notes();
    let (_, record) = agent_writes_the_description(&mut vault);
    let no_grant = vault.let_in("a guest with no grant", None);
    let elsewhere = vault.let_in("a member of another project", Some(another_project()));
    for reader in [no_grant, elsewhere] {
        let (refusal, _) = refused_with_receipt(vault.call_as(&reader.key, pack_notes::verbs::LIST, &ListArgs::default(), project()));
        assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{}", refusal.why);
    }
    let theirs: Vec<NoteSeen> = vault.done_by(Some(elsewhere.key), pack_notes::verbs::LIST, &ListArgs::default(), another_project());
    assert!(theirs.is_empty(), "with the power at another place, the description is not given");
    let words = b"Quillmoor Ledger";
    assert!(!vault.tables_holding(words).is_empty(), "the scan below can see the words");
    vault.reopen();
    vault.erase(&record, project());
    assert_eq!(vault.tables_holding(words), Vec::<String>::new(), "rows that still hold the erased description's words");
}

/// Sentence 5, the part of this pack: once removed, it holds no row that remains; its catalogue row (the core's)
/// keeps its declaration.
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

/// Sentence 6: no payment is set up, offered or taken; no secret leaves; nothing is held or deleted. The
/// declaration in force has no verb, effect, request, port, job, hook, Setting, kind or Grant: no way to reach one.
#[test]
fn no_payment_is_set_up_offered_or_taken_and_the_pack_holds_and_deletes_nothing() {
    let mut vault = Vault::open(Build::default());
    install(&mut vault, &declaration());
    let d = pinned(&mut vault);
    assert!(d.verbs.is_empty() && d.effects.is_empty() && d.requests.shapes.is_empty() && d.jobs.is_empty() && d.hooks.is_empty());
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.keys.is_empty() && d.grant_asked.powers.is_empty());
    assert!(d.kinds.is_empty() && d.sealed_formats.is_empty() && d.hears.is_empty() && d.work.is_empty());
}
