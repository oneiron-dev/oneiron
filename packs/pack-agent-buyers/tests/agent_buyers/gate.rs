//! The sentences of the pack's gate (the table in NOTES.md). The pack has no body: it is installed with the core's
//! verb and one tick, nothing by hand, and every assertion reads the vault through the Gate or by a scan of every
//! stored row. What an agent writes with the skills is a note of the `notes` pack (`// CHOICE[AB-1]`) at a project
//! the Owner started in the rooted vault; the brief's artifact waits for the pack `artifacts` (`// NAMES[artifacts]`).

use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueAnswer, CatalogueListing, Nothing, VerbListed};
use core_gate::kinds::{TABLE_CALL, TABLE_MEASUREMENT, TABLE_RECEIPT, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE};
use core_gate::tick::TickReport;
use core_gate::types::Receipt;
use core_gate::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack::catalogue::{CatalogueRow, TABLE_VERSION_HASH, row_key};
use core_pack::{PackState, verbs as pv};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::rows::memory::{RecordId, TABLE_RECORD, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActInput, Declaration};
use pack_agent_buyers::{PACK, SKILLS, declaration, skills};
use proofs_test_client::forms::{DigestArgs, FindArgs, ListArgs, NoteSeen, PutArgs};
use pack_skills::forms::{FindArgs as FindSkills, Origin, SaveArgs, Saved, SkillFound, SkillState};
use proofs_host::{Build, LetIn, Vault, decode, done, refused_with_receipt};
use std::collections::BTreeMap;

/// Words no other row of a test vault holds: the description an agent writes.
const DESCRIPTION: &str = "For agents: Quillmoor Ledger keeps a small studio's invoices. It costs 12 EUR a month per studio. \
     Call it at the address of its interface for agents; pay by the studio's own card.";

/// The tables of the core's own bookkeeping that the Owner's act of install writes beside the catalogue's row of
/// the pack, each with why: what every act of the Gate leaves, none of it a row of this pack or a word of its files.
/// Any other table in the install's writes fails sentence 1.
const BOOKKEEPING_OF_AN_ACT: [(Name, &str); 12] = [
    (TABLE_RECEIPT, "the receipt every act leaves: verb, actor, place, end and the keys it changed"),
    (TABLE_RECEIPT_LINE, "one line of that receipt for each row the act's commit put, at that row's place"),
    (TABLE_RECEIPT_LINE_HERE, "the lines of that receipt that stay on this machine"),
    (core_gate::commit::TABLE_RECEIPT_SIGNATURE, "the machine's signature of that receipt, Ed25519 + ML-DSA-87"),
    (core_gate::commit::TABLE_RECEIPT_PLACE_OPENING, "the salt of a place that signature commits to, kept at that place"),
    (TABLE_CALL, "the key of the call already made, so a repeat of it is answered and not run again"),
    (TABLE_MEASUREMENT, "what was observed of the act and is no part of what replays"),
    (core_grant::replay::TABLE_NONCE, "the nonce of the Owner's signed act, so the same signed call is not taken twice"),
    // PK-7 (F17, row read-catalogue): in a rooted vault the install is signed by its installer as Pack's install act,
    // naming the pin of the declaration, and appended to the vault's log like every signed act.
    (core_vault::log::TABLE_ACT, "the install's own signed act in the vault's log, naming the declaration's pin (PK-7)"),
    (core_vault::log::TABLE_HEAD, "the log's head, moved to that act"),
    (core_vault::log::TABLE_SIGNER_SEQ, "the installer's last sequence number, taken by that act"),
    (core_vault::log::TABLE_VERDICT, "the fold's verdict on that act on this machine"),
];

/// The vault's own place, where the core's install and listing verbs are called.
fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// The world the projects of these tests keep their rows in.
fn world() -> Id {
    Id::of(Purpose::new("agent_buyers.gate_test"), &[b"the studio's world"])
}

/// A vault with `notes` and this pack installed through the core's verb, and a project the Owner started there with
/// Project's verbs: the place the description is written at.
fn vault_with_notes_and_a_project() -> (Vault, Place) {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    vault.install(&declaration());
    let project = vault.start_project("the studio's product", world());
    (vault, project)
}

/// The Owner's call of the core's install verb with no tick: the catalogue's answer and the act's receipt. Only a
/// test that reads them calls it; every other test installs with `Vault::install`.
fn owner_installs(vault: &mut Vault, d: &Declaration) -> (CatalogueAnswer, Receipt) {
    let frame = ActInput { args: d.encode(), ..ActInput::default() };
    let (bytes, receipt) = done(vault.owner_frame(pv::INSTALL, frame, vault_place()), &pv::INSTALL);
    (decode(&bytes), receipt)
}

/// An agent, a member at the project by `notes`' preset, puts the description there. An agent's write waits for a
/// person's yes (the core's Check-in; the skills say to stop and tell the owner): the Owner answers the one open
/// ask through the core's own verb and the ticks resume the put. The record's key is read from the put's receipt,
/// so no read verb keeps an answer that holds the words. No receipt of the call or of the ticks in which the put ran
/// is of an act of this pack.
fn agent_writes_the_description(vault: &mut Vault, project: Place) -> (LetIn, RowKey) {
    let agent = vault.let_in_agent("an agent of the studio", Some(project));
    let answer = vault.call_as(&agent.key, proofs_test_client::verbs::PUT, &PutArgs { text: DESCRIPTION.into() }, project);
    let CallAnswer::Held { receipt, .. } = answer else { panic!("an agent's write waits for a person's yes: {answer:?}") };
    assert_eq!(receipt.verb, proofs_test_client::verbs::PUT);
    assert!(!of_this_pack(&receipt), "the agent's call is not an act of this pack");
    let receipts = vault.confirm_the_one_open_ask();
    assert!(!receipts.iter().any(of_this_pack), "no receipt of the ticks in which the put ran is of this pack");
    let put = receipts.iter().find(|r| r.verb == proofs_test_client::verbs::PUT && r.end == ReceiptEnd::Applied).expect("the put is applied once confirmed");
    let record = put.changed.iter().find(|k| k.table == TABLE_RECORD).expect("the put wrote one record").clone();
    (agent, record)
}

/// The Owner's whole read of the notes at a place.
fn notes_at(vault: &mut Vault, place: Place) -> Vec<NoteSeen> {
    vault.owner(proofs_test_client::verbs::LIST, &ListArgs::default(), place)
}

/// Every stored row whose table, kind or key is the pack's or under its name, its catalogue row apart.
fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let catalogue = row_key(&PACK);
    vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| *key != catalogue && (key.table.is_under(&PACK) || row.kind.is_under(&PACK) || key.key.starts_with(b"agent-buyers.")))
        .map(|(key, row)| format!("{} ({})", key.table, row.kind))
        .collect()
}

/// The keys whose stored row is new, changed or gone between two reads of every stored row.
fn changed_between(before: &[(RowKey, Row)], after: &[(RowKey, Row)]) -> Vec<RowKey> {
    let (before, after): (BTreeMap<_, _>, BTreeMap<_, _>) = (before.iter().cloned().collect(), after.iter().cloned().collect());
    let mut keys: Vec<RowKey> = after.iter().filter(|(k, row)| before.get(*k) != Some(*row)).map(|(k, _)| k.clone()).collect();
    keys.extend(before.keys().filter(|k| !after.contains_key(*k)).cloned());
    keys
}

/// The keys an Owner's act on this pack's catalogue row wrote, by the difference of every stored row and by its
/// receipt, that are neither that row, nor the core's row that keeps the first hash of a name and version
/// (`TABLE_VERSION_HASH`, written by every install), nor a table of `BOOKKEEPING_OF_AN_ACT`; and whether that row is among them.
fn written_beside_the_catalogue_row(before: &[(RowKey, Row)], after: &[(RowKey, Row)], receipt: &Receipt) -> (bool, Vec<RowKey>) {
    let allowed = |key: &RowKey| *key == row_key(&PACK) || key.table == TABLE_VERSION_HASH || BOOKKEEPING_OF_AN_ACT.iter().any(|(table, _)| key.table == *table);
    let written = changed_between(before, after);
    let catalogue_row = written.contains(&row_key(&PACK)) && receipt.changed.contains(&row_key(&PACK));
    (catalogue_row, written.iter().chain(&receipt.changed).filter(|k| !allowed(k)).cloned().collect())
}

/// The schedule's stored rows: every arm of a job, of the core or of a pack, is one of them.
fn schedule_rows(rows: &[(RowKey, Row)]) -> Vec<(RowKey, Row)> {
    rows.iter().filter(|(key, _)| key.table.is_under(&Name::new("schedule"))).cloned().collect()
}

/// The pack's catalogue row, as stored, with the row it was read from.
fn stored_catalogue(vault: &mut Vault) -> (Row, CatalogueRow) {
    let key = row_key(&PACK);
    let (_, row) = vault.stored_rows().into_iter().find(|(k, _)| *k == key).expect("the pack's catalogue row is stored");
    let catalogue = row.read::<CatalogueRow>().expect("the catalogue row reads");
    (row, catalogue)
}

/// The declaration in force, as the catalogue holds it.
fn pinned(vault: &mut Vault) -> Declaration {
    let (_, row) = stored_catalogue(vault);
    row.declaration(&row.pin_in_force().expect("a pin in force").hash).expect("the pinned declaration is held")
}

/// The key of the record a note of `notes` is.
fn record_key_of(note: &NoteSeen) -> RowKey {
    record_key(RecordId(note.note))
}

/// No receipt of these ticks is of an act of this pack: none whose verb is under the pack's name, and none whose
/// actor or whose person it was for is the pack's own holder.
fn nothing_of_this_pack_ran(reports: &[TickReport]) -> bool {
    !reports.iter().flat_map(|r| &r.receipts).any(of_this_pack)
}

/// A receipt is of an act of this pack when its verb is under the pack's name, or its actor or the one it was for
/// is the pack's own holder.
fn of_this_pack(receipt: &Receipt) -> bool {
    let pack = pack_holder(&PACK);
    receipt.verb.is_under(&PACK) || receipt.actor == pack || receipt.for_whom == pack
}

/// Sentence 1, first half (and the first of the four every pack owes: installed with no step by hand), AT THE
/// INSTALL before any tick: the install's receipt and the difference of every stored row before and after it hold
/// the catalogue's row of this pack and the core's bookkeeping of the act (`BOOKKEEPING_OF_AN_ACT`) and nothing else,
/// and the schedule's rows are as before. Then the listing, and after the ticks the same.
#[test]
fn the_pack_installs_with_no_body_writes_no_row_declares_no_verb_and_arms_nothing() {
    let mut vault = Vault::open(Build::default());
    let before = vault.stored_rows();
    vault.reopen();
    let (answer, receipt) = owner_installs(&mut vault, &declaration());
    assert_eq!(answer.row.map(|r| r.state), Some(PackState::Active), "a pack with no body lands active");
    let at_the_install = vault.stored_rows();
    let (catalogue_row, others) = written_beside_the_catalogue_row(&before, &at_the_install, &receipt);
    assert!(catalogue_row, "the install writes the catalogue's row of the pack");
    assert_eq!(others, Vec::<RowKey>::new(), "rows the install wrote beside the catalogue's row and the act's bookkeeping");
    assert_eq!(schedule_rows(&at_the_install), schedule_rows(&before), "the install arms nothing");
    vault.reopen();
    let listing: CatalogueListing = vault.owner(pack_verbs::LIST_CATALOGUE, &Nothing, vault_place());
    let entry = listing.packs.iter().find(|p| p.name == PACK).expect("the pack is in the catalogue");
    assert_eq!(entry.pin_in_force.as_ref().map(|p| p.hash), Some(declaration().content_hash()));
    let verbs: Vec<VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &Nothing, vault_place());
    assert!(verbs.iter().any(|v| v.owner.as_str() == "core"), "the listing names the verbs in force");
    assert!(verbs.iter().all(|v| v.owner != PACK), "no verb of this pack is in force");
    let reports = [vec![vault.tick_after(100)], vault.tick_reports(3)].concat();
    assert!(nothing_of_this_pack_ran(&reports), "nothing of this pack ran after the install");
    let after_the_ticks = vault.stored_rows();
    assert_eq!(schedule_rows(&after_the_ticks), schedule_rows(&before), "nothing was armed by the ticks either");
    vault.reopen();
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "the install wrote no row of this pack");
}

/// Sentence 1, second half: its files are in the catalogue, pinned by hash.
#[test]
fn its_declared_files_are_in_the_catalogue_pinned_by_their_hashes() {
    let mut vault = Vault::open(Build::default());
    vault.install(&declaration());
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

/// Sentence 1: an install asks no power.
#[test]
fn an_install_asks_no_power() {
    let mut vault = Vault::open(Build::default());
    let (answer, _) = owner_installs(&mut vault, &declaration());
    vault.tick_after(100);
    assert!(answer.give_asked.is_empty(), "the pack asks no power for itself");
    assert!(vault.open_asks().is_empty(), "no ask is open after the install");
}

/// The skills promise nothing the engine does not do, as far as this tree holds their packs: each names `grant.give`,
/// which is the core's verb in force; every other verb in its `allowed-tools` is a verb of `notes` in force, except
/// the read of the pack `web` (`web.fetch`, named by the readiness check alone), which is NOT in force here: it
/// waits for that pack (`// NAMES[web-access]`).
#[test]
fn the_notes_verbs_and_grant_give_the_skills_name_are_in_force_and_web_fetch_waits_for_the_pack_web() {
    let (mut vault, _) = vault_with_notes_and_a_project();
    let verbs: Vec<VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &Nothing, vault_place());
    let in_force = |name: &str| verbs.iter().find(|v| v.name.as_str() == name).map(|v| v.owner.as_str().to_owned());
    assert_eq!(in_force("grant.give").as_deref(), Some("core"));
    let mut waiting = Vec::new();
    for (skill, bytes) in SKILLS {
        let text = std::str::from_utf8(bytes).expect("UTF-8");
        assert!(text.contains("grant.give"), "{skill} names the core's verb the Owner gives the power with");
        let line = text.lines().find_map(|l| l.strip_prefix("allowed-tools: ")).expect("allowed-tools");
        let tools: Vec<String> = serde_json::from_str(line).expect("a JSON array on one line");
        for tool in tools {
            match in_force(&tool).as_deref() {
                Some("notes") => {}
                None => waiting.push((skill, tool)),
                Some(other) => panic!("{skill}: {tool} is a verb of {other}, not of notes"),
            }
        }
    }
    assert_eq!(waiting, vec![(skills::READINESS_CHECK, "web.fetch".to_owned())], "the one verb a skill names that is not in force: the pack web's read");
}

/// Sentence 3, what is proved while it waits for G14 and `artifacts`: an agent, a member at a started project by
/// `notes`' preset, writes one description as a note at the project's place; it is there with its writer and its
/// whole text, and not at another project of the same world; no receipt is of this pack, and the declaration in
/// force has no verb, port offered or outside request to publish or serve with.
#[test]
fn an_agent_writes_one_note_at_the_projects_place_and_this_pack_has_no_verb_port_or_request() {
    let (mut vault, project) = vault_with_notes_and_a_project();
    let another = vault.start_project("another product", world());
    let (agent, record) = agent_writes_the_description(&mut vault, project);
    let reports = vault.tick_reports(3);
    let at_project = notes_at(&mut vault, project);
    assert_eq!(at_project.len(), 1, "one description");
    assert_eq!((record_key_of(&at_project[0]), at_project[0].text.as_str(), at_project[0].writer), (record, DESCRIPTION, agent.person.0));
    assert!(notes_at(&mut vault, another).is_empty(), "the description stays at the project's place");
    assert!(nothing_of_this_pack_ran(&reports), "nothing of this pack ran");
    let d = pinned(&mut vault);
    assert!(d.verbs.is_empty() && d.ports_offered.is_empty() && d.requests.shapes.is_empty(), "the pack has nothing to publish or serve with");
}

/// Sentence 4, what is proved while it waits for `artifacts` (and the second of the four every pack owes): the
/// Owner's whole read of the notes at the project is the same before the close and after the reopen and the ticks,
/// and no receipt of those ticks is of this pack, by its verbs or as the actor.
#[test]
fn after_a_close_a_reopen_and_ticks_the_same_whole_read_of_the_note_and_no_act_of_this_pack() {
    let (mut vault, project) = vault_with_notes_and_a_project();
    let (_, record) = agent_writes_the_description(&mut vault, project);
    let before = notes_at(&mut vault, project);
    assert_eq!(before.iter().map(record_key_of).collect::<Vec<_>>(), vec![record], "the read before the close holds the note");
    vault.close();
    vault.reopen();
    let reports = vault.tick_reports(3);
    assert_eq!(notes_at(&mut vault, project), before, "the same whole read after the reopen and the ticks");
    assert!(nothing_of_this_pack_ran(&reports), "nothing of this pack ran");
}

/// Sentence 5, what is proved while it waits for AB-G1 (an erase of a whole project) and `artifacts`, and the third
/// and fourth of the four every pack owes: two projects in one world; a person let in with no place, whose one Grant
/// (the Owner's, at the project) names `notes`' writes and not its reads (her own put there is judged and, on the
/// Owner's yes, done), and a member of the other project, are refused every read of `notes` at the project (the
/// list, the find and the digest's read); the latter's list at her own project is empty; after the core's erase of
/// the description's row the exact record is not stored, the Owner's read is empty, and no stored row holds its words.
#[test]
fn one_with_a_grant_at_the_project_without_the_read_power_reads_no_note_and_after_its_erase_no_row_holds_it() {
    let (mut vault, project) = vault_with_notes_and_a_project();
    let other = vault.start_project("another product", world());
    let (_, record) = agent_writes_the_description(&mut vault, project);
    let writes_only = vault.let_in("a person whose Grant at the project names the writes alone", None);
    vault.give(Holder::person(writes_only.person), None, &[proofs_test_client::verbs::PUT, proofs_test_client::verbs::ARCHIVE], Reach::At(project));
    let her_note = PutArgs { text: "a member's own note".into() };
    let her_put = vault.call_as(&writes_only.key, proofs_test_client::verbs::PUT, &her_note, project);
    vault.done_or_confirmed(her_put, &proofs_test_client::verbs::PUT);
    let of_the_other = vault.let_in("a member of the other project", Some(other));
    let find = FindArgs { words: "Quillmoor".into(), count: None };
    for reader in [&writes_only, &of_the_other] {
        let reads = [
            (proofs_test_client::verbs::LIST, vault.call_as(&reader.key, proofs_test_client::verbs::LIST, &ListArgs::default(), project)),
            (proofs_test_client::verbs::FIND, vault.call_as(&reader.key, proofs_test_client::verbs::FIND, &find, project)),
            (proofs_test_client::verbs::DIGEST_READ, vault.call_as(&reader.key, proofs_test_client::verbs::DIGEST_READ, &DigestArgs {}, project)),
        ];
        for (verb, answer) in reads {
            let (refusal, _) = refused_with_receipt(answer);
            assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{}: {}", verb.as_str(), refusal.why);
        }
    }
    let theirs: Vec<NoteSeen> = vault.done_by(Some(of_the_other.key), proofs_test_client::verbs::LIST, &ListArgs::default(), other);
    assert!(theirs.is_empty(), "with the power at the other project, the description is not given");
    let words = b"Quillmoor Ledger";
    assert!(vault.stored_rows().iter().any(|(key, row)| *key == record && row.place == project), "the record is stored at the project");
    assert!(!vault.tables_holding(words).is_empty(), "the scan below can see the words");
    vault.reopen();
    vault.erase(&record, project);
    vault.ticks(8);
    let left: Vec<String> = notes_at(&mut vault, project).into_iter().map(|n| n.text).collect();
    assert_eq!(left, vec![her_note.text], "the Owner reads her note at the project and not the description");
    assert!(vault.stored_rows().iter().all(|(key, _)| *key != record), "the exact record is not stored");
    assert_eq!(vault.tables_holding(words), Vec::<String>::new(), "rows that still hold the erased description's words");
}

/// Sentence 2, what is proved while it waits for G14 and `skills`; sentence 5, the part of this pack: the Owner
/// removes it with the core's `pack.remove`, which writes its catalogue row and the act's bookkeeping and nothing
/// else; the catalogue then refuses its files `pack.not_installed` (served before, with the hash the catalogue row
/// pins); a note written while it was installed reads back the same after; and no row of the pack remains.
#[test]
fn removed_by_the_owner_its_files_are_refused_a_note_made_before_stays_and_no_row_of_it_remains() {
    let (mut vault, project) = vault_with_notes_and_a_project();
    agent_writes_the_description(&mut vault, project);
    let before = notes_at(&mut vault, project);
    assert_eq!(before.len(), 1, "the note written while the pack is installed");
    let (name, bytes) = SKILLS[0];
    let path = format!("skills/{name}/SKILL.md");
    let served = core_pack::file_in_force(&PACK, Some(&stored_catalogue(&mut vault)), &path).expect("served while installed");
    assert_eq!((served.file.hash, served.file.len), (core_pack_api::ContentHash::of(bytes), bytes.len() as u64));
    let before_the_removal = vault.stored_rows();
    vault.reopen();
    let (bytes, receipt) = done(vault.owner_answer(pv::REMOVE, &PACK, vault_place()), &pv::REMOVE);
    let removed: CatalogueAnswer = decode(&bytes);
    assert_eq!(removed.row.map(|r| r.state), Some(PackState::Removed));
    let (catalogue_row, others) = written_beside_the_catalogue_row(&before_the_removal, &vault.stored_rows(), &receipt);
    assert!(catalogue_row, "the removal writes the catalogue's row of the pack");
    assert_eq!(others, Vec::<RowKey>::new(), "rows the removal wrote or deleted beside the catalogue's row and the act's bookkeeping");
    vault.reopen();
    vault.tick_after(100);
    let refused = core_pack::file_in_force(&PACK, Some(&stored_catalogue(&mut vault)), &path).expect_err("refused once removed");
    assert_eq!(refused.word, core_pack::words::NOT_INSTALLED, "{}", refused.why);
    vault.reopen();
    assert_eq!(notes_at(&mut vault, project), before, "the note reads back the same after the removal");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new());
}

/// Sentence 2 through the real pack `skills` (`pack-skills`), as far as it carries it today. After the install its
/// find gives none of this pack's skills: the core hands no pack's declared file to another pack and this pack has no
/// body to hand the bytes to `skills.save` (G14, by the notes of `skills`). Each declared file, saved whole by the
/// Owner at the door, is one its reader takes: in use, under the hash the catalogue pins for that file, and given by
/// the find. Such a version is the Owner's (`Origin::Written`), not this pack's, so the find still gives it after the
/// Owner removes this pack: the half "gone from the find" waits for G14 as well.
#[test]
fn the_find_of_skills_gives_no_skill_of_this_pack_and_each_declared_file_saved_by_the_owner_is_in_use_under_its_pin() {
    let mut vault = Vault::open(Build::default().with_pack(pack_skills::declaration(), pack_skills::body()));
    vault.install(&pack_skills::declaration());
    vault.install(&declaration());
    vault.ticks(3);
    let place = Place::whole_world(world());
    let find = |words: &str| FindSkills { words: words.to_owned(), page: None, task_type: None, count: None };
    let pin = pinned(&mut vault);
    vault.reopen();
    for (name, _) in SKILLS {
        let found: Vec<SkillFound> = vault.owner(pack_skills::verbs::FIND, &find(name), place);
        assert_eq!(found.iter().map(|f| f.seen.name.as_str()).collect::<Vec<_>>(), Vec::<&str>::new(), "G14: the find gives no skill of this pack");
    }
    let mut saved_by_the_owner = Vec::new();
    for (name, bytes) in SKILLS {
        let file = std::str::from_utf8(bytes).expect("UTF-8").to_owned();
        let args = SaveArgs { file, files: Vec::new(), protected: false, shipped_by: Some(PACK) };
        let saved: Saved = vault.owner(pack_skills::verbs::SAVE, &args, place);
        let declared = pin.files.iter().find(|f| f.path == format!("skills/{name}/SKILL.md")).expect("declared");
        let hex: String = declared.hash.0.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!((saved.state, saved.hash.as_str()), (SkillState::InUse, hex.as_str()), "{name}: in use under the pinned hash");
        saved_by_the_owner.push((name, saved.skill));
    }
    let found_now = |vault: &mut Vault| -> Vec<(String, Origin)> {
        saved_by_the_owner
            .iter()
            .map(|(name, skill)| {
                let found: Vec<SkillFound> = vault.owner(pack_skills::verbs::FIND, &find(name), place);
                let hit = found.into_iter().find(|f| f.seen.skill == *skill).unwrap_or_else(|| panic!("{name} is found"));
                assert!(hit.line.starts_with(&format!("{name}: ")), "{name}: the find gives its own line: {}", hit.line);
                (hit.seen.name, hit.seen.origin)
            })
            .collect()
    };
    let before = found_now(&mut vault);
    assert!(before.iter().all(|(_, origin)| *origin == Origin::Written), "the Owner's save is no act of this pack: {before:?}");
    done(vault.owner_answer(pv::REMOVE, &PACK, vault_place()), &pv::REMOVE);
    vault.reopen();
    vault.ticks(3);
    assert_eq!(found_now(&mut vault), before, "after the removal the Owner's versions are found as before: \"gone from the find\" waits for G14");
}

/// Sentence 6: no payment is set up, offered or taken; no secret leaves; nothing is held or deleted. The
/// declaration in force has no verb, effect, request, port, job, hook, Setting, kind or Grant: no way to reach one.
#[test]
fn no_payment_is_set_up_offered_or_taken_and_the_pack_holds_and_deletes_nothing() {
    let mut vault = Vault::open(Build::default());
    vault.install(&declaration());
    let d = pinned(&mut vault);
    assert!(d.verbs.is_empty() && d.effects.is_empty() && d.requests.shapes.is_empty() && d.jobs.is_empty() && d.hooks.is_empty());
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.keys.is_empty() && d.grant_asked.powers.is_empty());
    assert!(d.kinds.is_empty() && d.sealed_formats.is_empty() && d.hears.is_empty() && d.work.is_empty());
}
