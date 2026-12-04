//! The sentences of the pack's gate (brief, section 6; NOTES.md, "The gate") that hold on the core as it is, each
//! test named as its sentence, and one prototype that passes no sentence. The pack has no body: it comes with the
//! build (`with_declaration`) and is installed with the core's verb and one tick, nothing by hand. Every assertion
//! reads the vault through the Gate or by a scan of every stored row.

use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueAnswer, CatalogueListing, Nothing, VerbListed};
use core_pack::catalogue::{CatalogueRow, row_key};
use core_pack::{PackState, verbs as pv};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityId, Source, Stake, TABLE_CLAIM};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::Shape;
use core_pack_api::{ActInput, ContentHash, Declaration};
use pack_ads::forms::{CREATIVE_PREDICATE, Creative, CreativeState, result_fields};
use pack_ads::{FILES, PACK, declaration, kinds};
use pack_artifacts::forms::{Upload, Uploaded};
use proofs_host::{Build, Vault, decode, done, holds, refused};

fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// The world the creatives of these tests are made in.
fn studio() -> Place {
    Place::whole_world(Id::of(Purpose::new("ads.gate_test"), &[b"the world of one campaign"]))
}

/// The pack compiled into the build with no body, as the core takes a bodyless pack, and installed by the core's
/// verb and one tick.
fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_declaration(declaration()));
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

/// Every stored row of a kind or table of this pack, or keyed under its name, but its catalogue row (the core's).
/// The vault is open again afterwards.
fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let under = |name: &str| name.starts_with("ads.") || name == "ads";
    let catalogue = row_key(&PACK);
    let found = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| *key != catalogue && (under(key.table.as_str()) || under(row.kind.as_str()) || key.key.starts_with(b"ads.")))
        .map(|(key, row)| format!("{} ({})", key.table, row.kind))
        .collect();
    vault.reopen();
    found
}

/// The declaration the stored catalogue row holds under its pin in force, not the caller's own. The vault is open
/// again afterwards.
fn declaration_in_force(vault: &mut Vault) -> Declaration {
    let key = row_key(&PACK);
    let (_, row) = vault.stored_rows().into_iter().find(|(k, _)| *k == key).expect("the pack's catalogue row is stored");
    vault.reopen();
    let row = row.read::<CatalogueRow>().expect("the catalogue row reads");
    row.declaration(&row.pin_in_force().expect("a pin in force").hash).expect("the pinned declaration is held")
}

/// What nothing of this pack ran looks like in the receipts of some ticks.
fn nothing_of_this_pack_ran(reports: &[core_gate::tick::TickReport]) -> bool {
    reports.iter().flat_map(|r| &r.receipts).all(|r| !r.verb.as_str().starts_with("ads."))
}

/// Sentence 1: the pack installs with no body; its three kinds and its files are in the catalogue, pinned by hash,
/// and the install writes no row and arms no job.
#[test]
fn the_pack_installs_with_no_body_its_kinds_and_files_in_the_catalogue_pinned_by_hash_and_writes_no_row_and_arms_no_job() {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()).with_declaration(declaration()));
    // The scan below can see an armed job: `notes` declares one, and its due row stands once it is in force.
    vault.install(&proofs_test_client::declaration());
    assert!(!due_rows_of(&mut vault, "notes").is_empty(), "the scan sees a due row by its job's name");
    let answer = install_without_a_tick(&mut vault);
    assert_eq!(answer.row.map(|r| r.state), Some(PackState::Active), "a pack with no body lands active, with no test run to wait for");
    assert!(answer.give_asked.is_empty(), "the install asks no power for the pack");
    // At the install's own commit, before the first tick: an arming a tick would use up still stands here.
    assert_eq!(due_rows_of(&mut vault, "ads"), Vec::<String>::new(), "the install armed nothing");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "the install wrote no row of this pack");
    let reports = [vec![vault.tick_after(100)], vault.tick_reports(3)].concat();
    let listing: CatalogueListing = vault.owner(pack_verbs::LIST_CATALOGUE, &Nothing, vault_place());
    let entry = listing.packs.iter().find(|p| p.name == PACK).expect("the pack is in the catalogue");
    assert_eq!(entry.pin_in_force.as_ref().map(|p| p.hash), Some(declaration().content_hash()), "pinned by the hash of this declaration");
    let stored = declaration_in_force(&mut vault);
    // The stored declaration keeps its kinds sorted by name.
    let kinds_in_force: Vec<(Name, Name, Shape)> = stored.kinds.iter().map(|k| (k.name.clone(), k.table.clone(), k.shape)).collect();
    assert_eq!(
        kinds_in_force,
        [(kinds::CREATIVE, TABLE_CLAIM, Shape::Claim), (kinds::REFERENCE, Name::new("memory.record"), Shape::Record), (kinds::RESULT, Name::new("memory.record"), Shape::Record)],
        "the three kinds, in Memory's tables, in their shapes"
    );
    assert_eq!(stored.files.len(), FILES.len(), "PACK.md, the rules, the definitions and the five skills, no other file");
    for (path, bytes) in FILES {
        let file = stored.files.iter().find(|f| f.path == path).unwrap_or_else(|| panic!("{path} is declared"));
        assert_eq!((file.hash, file.len), (ContentHash::of(bytes), bytes.len() as u64), "{path} is pinned by the hash and the length of its bytes");
    }
    let verbs: Vec<VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &Nothing, vault_place());
    assert!(verbs.iter().any(|v| v.owner.as_str() == "core"), "the listing names the verbs in force");
    assert!(verbs.iter().all(|v| v.owner != PACK), "no verb of this pack is in force");
    assert!(nothing_of_this_pack_ran(&reports), "nothing of this pack ran");
    assert_eq!(due_rows_of(&mut vault, "ads"), Vec::<String>::new(), "nothing is armed after the ticks");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no row of this pack after the ticks");
}

/// Sentence 4, the part the DECLARATION proves (the rows wait for CORE-WRITES-PACK-ROWS and G139): each
/// `ads.result` keeps its own definitions, and no kind, field or read of this pack holds a total across platforms.
#[test]
fn each_result_keeps_its_own_definitions_and_no_kind_field_or_read_of_this_pack_holds_a_total() {
    let mut vault = vault();
    let stored = declaration_in_force(&mut vault);
    let result = stored.kinds.iter().find(|k| k.name == kinds::RESULT).expect("ads.result is in force");
    assert_eq!(result.shape, Shape::Record, "a result is a record: each one its own row, never replaced by a sum");
    let definitions = FILES.iter().find(|(path, _)| *path == "definitions/kinds.md").map(|(_, b)| std::str::from_utf8(b).expect("UTF-8")).expect("the definitions file");
    let pinned = stored.files.iter().find(|f| f.path == "definitions/kinds.md").expect("pinned");
    assert_eq!(pinned.hash, ContentHash::of(definitions.as_bytes()), "the text read here is the pinned one");
    for field in result_fields::DEFINITIONS {
        assert!(definitions.contains(&format!("`{field}`")), "the pinned definitions name {field} as a field each result keeps");
    }
    assert!(definitions.contains("No field of this kind holds a total, and no row of this pack holds one."));
    let every_field = result_fields::ALL.iter().chain(&pack_ads::forms::reference_fields::ALL).chain(&pack_ads::forms::creative_fields::ALL);
    assert!(every_field.clone().all(|f| !f.contains("total") && !f.contains("sum")), "no field holds a total");
    assert!(stored.kinds.iter().all(|k| !k.name.as_str().contains("total")), "no kind holds a total");
    assert!(stored.verbs.is_empty(), "no read of this pack is declared");
    let verbs: Vec<VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &Nothing, vault_place());
    assert!(verbs.iter().all(|v| v.owner != PACK), "and none is in force: nothing of this pack can answer a total");
    let a_read = vault.owner_answer(Name::new("ads.compare"), &(), studio());
    assert_eq!(refused(a_read).word, core_gate::words::NO_SUCH_VERB, "the later read `ads.compare` is not here");
}

/// Sentence 5, the pack's own part (the rows wait for CORE-WRITES-PACK-ROWS): after a close, a reopen and a tick
/// nothing of this pack ran and nothing is owed: no job armed, no work queued, no ask open, no row of its own.
#[test]
fn after_a_close_a_reopen_and_a_tick_nothing_of_this_pack_ran_and_nothing_is_owed() {
    let mut vault = vault();
    let before = declaration_in_force(&mut vault).content_hash();
    vault.close();
    vault.reopen();
    let reports = vault.tick_reports(3);
    assert!(nothing_of_this_pack_ran(&reports), "nothing of this pack ran");
    assert_eq!(due_rows_of(&mut vault, "ads"), Vec::<String>::new(), "nothing is armed");
    assert!(vault.open_asks().is_empty(), "no ask is open");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no row of this pack: nothing is owed");
    assert_eq!(declaration_in_force(&mut vault).content_hash(), before, "the same pin is in force after the reopen");
    let listing: CatalogueListing = vault.owner(pack_verbs::LIST_CATALOGUE, &Nothing, vault_place());
    assert_eq!(listing.packs.iter().find(|p| p.name == PACK).map(|p| p.state), Some(PackState::Active));
}

/// Sentence 8: the losses. Money leaving: the declaration reaches no effect, so nothing is published and nothing
/// is spent by this pack (ADS-I3). A secret leaving, data with no copy and the owner locked out are not reached:
/// the declaration in force has no verb, effect, request, port, job, hook, Setting, sealed format or Grant.
#[test]
fn no_effect_is_reached_so_nothing_is_published_or_spent_and_no_other_loss_is_reached() {
    let mut vault = vault();
    let d = declaration_in_force(&mut vault);
    assert!(d.effects.is_empty(), "no effect is reached: nothing is published and nothing is spent");
    assert!(d.verbs.is_empty() && d.requests.shapes.is_empty() && d.ports_offered.is_empty() && d.ports_filled.is_empty(), "no verb and no way out");
    assert!(d.jobs.is_empty() && d.hooks.is_empty() && d.work.is_empty() && d.hears.is_empty(), "nothing starts it");
    assert!(d.keys.is_empty() && d.sealed_formats.is_empty() && d.grant_asked.powers.is_empty(), "no key (none risky), no secret, no power");
    let a_publish = vault.owner_answer(Name::new("ads.publish"), &(), studio());
    assert_eq!(refused(a_publish).word, core_gate::words::NO_SUCH_VERB, "a publish of this pack's name is no verb");
}

/// PROTOTYPE, passes no sentence (sentence 3 waits for CORE-WRITES-PACK-ROWS): what the core's generic Memory verb
/// does TODAY for an `ads.creative` claim on an artifact the Owner wrote. The Owner uploads a file with
/// `artifacts.upload`, then states the draft claim through `memory.state_claim` naming the file as its source: the
/// Gate refuses it (`gate.row_of_a_packs_kind`, CLAIM-KIND-DOOR: a pack's Claim kind is that pack's to state, and a
/// pack with no body has no act), and no row of the kind stands.
#[test]
fn prototype_the_cores_memory_verb_refuses_an_owners_ads_creative_claim_on_his_artifact_today() {
    let mut vault = Vault::open(Build::default().with_pack(pack_artifacts::declaration(), pack_artifacts::body()).with_declaration(declaration()));
    vault.install(&pack_artifacts::declaration());
    vault.install(&declaration());
    let upload = Upload { file: None, name: "variant-1.txt".into(), media_type: "text/plain".into(), bytes: b"Quillwort: one tap, a week planned".to_vec(), fork_from: None, made_from: None };
    let uploaded: Uploaded = vault.owner(pack_artifacts::verbs::UPLOAD, &upload, studio());
    let artifact = pack_artifacts::file_key(uploaded.file);
    let draft = Creative { state: CreativeState::Draft, platform: "stand-in-platform".into(), brief: String::new(), hook: "Quillwort: one tap, a week planned".into() };
    let claim = StateClaimInput {
        kind: kinds::CREATIVE,
        subject: EntityId(uploaded.file),
        predicate: Name::new(CREATIVE_PREDICATE),
        value: draft.to_value(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: vec![artifact.clone()],
        origin: b"variant 1 of the run".to_vec(),
    };
    let frame = ActInput { place: Some(studio()), args: postcard::to_allocvec(&claim).expect("plain data"), ..ActInput::default() };
    let stated = refused(vault.owner_frame(STATE_CLAIM, frame, studio()));
    assert_eq!(stated.word.as_str(), "gate.row_of_a_packs_kind", "today: {stated}");
    let stored = vault.stored_rows();
    vault.reopen();
    assert!(stored.iter().any(|(key, _)| *key == artifact), "the artifact the claim was about stands");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no ads.creative claim stands");
}
