//! The sentences of the pack's gate (NOTES.md, "The gate"). The pack has no body: it is installed with the core's
//! verb and one tick, nothing by hand, and every assertion reads the vault through the Gate or by a scan of every
//! stored row. What the skills write is an ordinary note of the pack `notes`; `notes` is installed where a test
//! needs one.

use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueAnswer, CatalogueListing, Nothing, VerbListed};
use core_grant::Reach;
use core_pack::catalogue::{CatalogueRow, row_key};
use core_pack::{PackState, verbs as pv};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActInput, ContentHash};
use proofs_test_client::forms::{FindArgs, ListArgs, NoteSeen, PutArgs, PutOutput};
use proofs_test_client::verbs::{FIND, LIST, PUT};
use pack_offer::{PACK, PACK_FILE, PACK_TEXT, SKILLS, declaration};
use proofs_host::{Build, Vault, decode, done, holds, refused_with_receipt};

/// The powers `PACK.md` tells the Owner to give an agent that uses the skills: the three verbs, then the sight.
const NAMED_IN_PACK_MD: [Name; 4] = [FIND, LIST, PUT, powers::READ];

/// What the skill `offer-brief-section` writes: an ordinary note. Its first word is found nowhere else in a vault.
const NOTE: &str = "Zinnober offer. For small studios instead of spreadsheets. Tier Studio, 40 EUR a month. Trial of 14 days, no payment method asked.";

fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// Where the notes of one product are kept in these tests: one world. A project's own place needs a project
/// started with a birth its Owner's device signed, which the test set-up cannot do yet (need OFFER-N2); a place
/// that names a project nobody started is refused by the Gate (`project.unknown_project`).
fn world_of_the_notes() -> Place {
    Place::whole_world(Id::of(Purpose::new("offer.gate_test"), &[b"the world of one product"]))
}

/// A vault that can run `notes`, with `notes` and this pack installed by the core's verb and one tick each.
fn vault_with_notes() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    vault.install(&declaration());
    vault
}

/// The core's install verb with NO tick after it: the catalogue's answer at the install's own commit.
fn install_without_a_tick(vault: &mut Vault) -> CatalogueAnswer {
    let frame = ActInput { args: declaration().encode(), ..ActInput::default() };
    decode(&done(vault.owner_frame(pv::INSTALL, frame, vault_place()), &pv::INSTALL).0)
}

/// The stored due rows and due index entries that name a job of `pack`. The vault is open again afterwards.
fn due_rows_of(vault: &mut Vault, pack: &str) -> Vec<String> {
    let name = format!("{pack}.");
    let due = |table: &Name| *table == core_schedule::TABLE_DUE || *table == core_schedule::TABLE_DUE_INDEX;
    let found = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| due(&key.table) && (holds(&key.key, name.as_bytes()) || holds(&row.body, name.as_bytes())))
        .map(|(key, row)| format!("{} ({})", key.table, row.kind))
        .collect();
    vault.reopen();
    found
}

/// Every stored row whose table, kind or key is under the pack's name. The vault is open again afterwards.
fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let under = |name: &str| name.starts_with("offer.") || name == "offer";
    let catalogue = row_key(&PACK);
    let found = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| *key != catalogue && (under(key.table.as_str()) || under(row.kind.as_str()) || key.key.starts_with(b"offer.")))
        .map(|(key, row)| format!("{} ({})", key.table, row.kind))
        .collect();
    vault.reopen();
    found
}

/// The pack's catalogue row, as stored.
fn catalogue_row(vault: &mut Vault) -> CatalogueRow {
    let key = row_key(&PACK);
    let (_, row) = vault.stored_rows().into_iter().find(|(k, _)| *k == key).expect("the pack's catalogue row is stored");
    row.read::<CatalogueRow>().expect("the catalogue row reads")
}

#[test]
fn the_pack_installs_with_no_body_writes_no_row_declares_no_verb_and_arms_nothing() {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    // The scan below can see an armed job: `notes` declares one, and its due row stands once it is in force.
    vault.install(&proofs_test_client::declaration());
    assert!(!due_rows_of(&mut vault, "notes").is_empty(), "the scan sees a due row by its job's name");
    let answer = install_without_a_tick(&mut vault);
    assert_eq!(answer.row.map(|r| r.state), Some(PackState::Active), "a pack with no body lands active, with no test run to wait for");
    // At the install's own commit, before the first tick: an arming a tick would use up still stands here.
    assert_eq!(due_rows_of(&mut vault, "offer"), Vec::<String>::new(), "the install armed nothing");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "the install wrote no row of this pack");
    let reports = [vec![vault.tick_after(100)], vault.tick_reports(3)].concat();
    let listing: CatalogueListing = vault.owner(pack_verbs::LIST_CATALOGUE, &Nothing, vault_place());
    let entry = listing.packs.iter().find(|p| p.name == PACK).expect("the pack is in the catalogue");
    assert_eq!(entry.pin_in_force.as_ref().map(|p| p.hash), Some(declaration().content_hash()));
    let verbs: Vec<VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &Nothing, vault_place());
    assert!(verbs.iter().any(|v| v.owner.as_str() == "core"), "the listing names the verbs in force");
    assert!(verbs.iter().all(|v| v.owner != PACK), "no verb of this pack is in force");
    assert!(reports.iter().flat_map(|r| &r.receipts).all(|r| !r.verb.as_str().starts_with("offer.")), "nothing of this pack ran");
    assert_eq!(due_rows_of(&mut vault, "offer"), Vec::<String>::new(), "nothing is armed after the ticks");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no row of this pack after the ticks");
}

#[test]
fn its_declared_files_are_in_the_catalogue_pinned_by_their_hashes() {
    let mut vault = Vault::open(Build::default());
    vault.install(&declaration());
    // The declaration the stored catalogue row holds under its pin in force, not the caller's own.
    let row = catalogue_row(&mut vault);
    let stored = row.declaration(&row.pin_in_force().expect("a pin in force").hash).expect("the pinned declaration is held");
    let files: Vec<(String, &[u8])> =
        std::iter::once((PACK_FILE.to_string(), PACK_TEXT)).chain(SKILLS.iter().map(|(name, bytes)| (format!("skills/{name}/SKILL.md"), *bytes))).collect();
    assert_eq!(stored.files.len(), files.len(), "PACK.md and the five skills, no other file");
    for (path, bytes) in files {
        let file = stored.files.iter().find(|f| f.path == path).unwrap_or_else(|| panic!("{path} is declared"));
        assert_eq!((file.hash, file.len), (ContentHash::of(bytes), bytes.len() as u64), "{path} is pinned by the hash and the length of its bytes");
    }
}

#[test]
fn an_install_asks_no_power() {
    let mut vault = Vault::open(Build::default());
    let answer = install_without_a_tick(&mut vault);
    vault.tick_after(100);
    assert!(answer.give_asked.is_empty(), "the pack asks no power for itself");
    assert!(vault.open_asks().is_empty(), "no ask is open after the install");
}

/// `PACK.md`, "What an agent that uses them needs": an agent given exactly the powers it names, at the place of
/// the notes, reads the note a skill needs; an agent given the three verbs without the sight is let through and
/// shown nothing.
#[test]
fn an_agent_given_the_grant_pack_md_names_reads_the_note_and_without_the_sight_it_reads_nothing() {
    let mut vault = vault_with_notes();
    let text = std::str::from_utf8(PACK_TEXT).expect("UTF-8");
    for power in &NAMED_IN_PACK_MD {
        assert!(text.contains(&format!("`{}`", power.as_str())), "PACK.md names {}", power.as_str());
    }
    let put: PutOutput = vault.owner(PUT, &PutArgs { text: NOTE.into() }, world_of_the_notes());
    let without_the_sight = vault.let_in_agent("agent-without-the-sight", None);
    vault.give(Holder::person(without_the_sight.person), None, &NAMED_IN_PACK_MD[..3], Reach::At(world_of_the_notes()));
    let shown: Vec<NoteSeen> = vault.done_by(Some(without_the_sight.key), LIST, &ListArgs::default(), world_of_the_notes());
    assert_eq!(shown, Vec::new(), "the verbs' powers alone let the read through and show no note");
    let with_the_grant = vault.let_in_agent("agent-with-the-grant", None);
    vault.give(Holder::person(with_the_grant.person), None, &NAMED_IN_PACK_MD, Reach::At(world_of_the_notes()));
    let shown: Vec<NoteSeen> = vault.done_by(Some(with_the_grant.key), LIST, &ListArgs::default(), world_of_the_notes());
    assert_eq!(shown.iter().map(|n| (n.note, n.text.as_str())).collect::<Vec<_>>(), [(put.note, NOTE)], "the Grant PACK.md names shows the note");
}

/// What holds of sentence 4 today: an ordinary note (`notes` has no kind for a brief; need OFFER-N1).
#[test]
fn after_a_close_a_reopen_and_a_tick_an_ordinary_note_reads_back_unchanged_and_nothing_of_this_pack_ran() {
    let mut vault = vault_with_notes();
    let put: PutOutput = vault.owner(PUT, &PutArgs { text: NOTE.into() }, world_of_the_notes());
    vault.close();
    vault.reopen();
    let reports = vault.tick_reports(3);
    let notes: Vec<NoteSeen> = vault.owner(LIST, &ListArgs::default(), world_of_the_notes());
    assert_eq!(notes.iter().map(|n| (n.note, n.text.as_str())).collect::<Vec<_>>(), [(put.note, NOTE)]);
    assert!(reports.iter().flat_map(|r| &r.receipts).all(|r| !r.verb.as_str().starts_with("offer.")), "nothing of this pack ran");
}

/// What holds of sentence 5 today, on an ordinary note: a member with no power at the place is refused by the
/// Gate, and the Owner's erase of the note leaves no stored row with its text.
#[test]
fn a_member_with_no_power_reads_no_note_and_an_erased_note_leaves_no_stored_row_with_its_text() {
    let mut vault = vault_with_notes();
    let put: PutOutput = vault.owner(PUT, &PutArgs { text: NOTE.into() }, world_of_the_notes());
    let member = vault.let_in("member-with-no-power", None);
    let (refusal, _) = refused_with_receipt(vault.call_as(&member.key, LIST, &ListArgs::default(), world_of_the_notes()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{}", refusal.why);
    let (refusal, _) = refused_with_receipt(vault.call_as(&member.key, FIND, &FindArgs { words: "Zinnober".into(), count: None }, world_of_the_notes()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{}", refusal.why);
    assert!(!vault.tables_holding(b"Zinnober").is_empty(), "the scan sees the note's words before the erase");
    vault.reopen();
    vault.erase(&record_key(RecordId(put.note)), world_of_the_notes());
    assert_eq!(vault.tables_holding(b"Zinnober"), Vec::<String>::new(), "no stored row holds the erased note's text");
}

/// Sentence 5, the part of this pack: once removed, it holds no row that remains; its catalogue row (the core's)
/// keeps its declaration.
#[test]
fn once_removed_this_pack_holds_no_row_that_remains() {
    let mut vault = Vault::open(Build::default());
    vault.install(&declaration());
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
    vault.install(&declaration());
    let row = catalogue_row(&mut vault);
    let d = row.declaration(&row.pin_in_force().expect("a pin").hash).expect("held");
    assert!(d.verbs.is_empty() && d.effects.is_empty() && d.requests.shapes.is_empty() && d.jobs.is_empty() && d.hooks.is_empty());
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.keys.is_empty() && d.grant_asked.powers.is_empty());
    assert!(d.kinds.is_empty() && d.sealed_formats.is_empty() && d.hears.is_empty());
}
