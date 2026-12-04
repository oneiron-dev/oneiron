//! The sentences of the pack's gate (brief, section 6; NOTES.md, "The gate") that hold on the core as it is, each
//! test named as its sentence or as the half of it that it proves, and one prototype that passes no sentence. The
//! `ads.result` rows are put by the core's own `memory.put_record` (a declared Record kind of a pack); the
//! `ads.creative` claim has no door yet (CORE-WRITES-PACK-ROWS). The pack has no body: it comes with the
//! build (`with_declaration`) and is installed with the core's verb and one tick, nothing by hand. Every assertion
//! reads the vault through the Gate or by a scan of every stored row.

use core_gate::core_body::part_a::memory::{KindSelection, PUT_RECORD, PutRecordInput, READ_BY_KIND, READ_ROW, STATE_CLAIM, SeenRow, StateClaimInput};
use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueAnswer, CatalogueListing, Nothing, VerbListed};
use core_pack::catalogue::{CatalogueRow, row_key};
use core_pack::{PackState, verbs as pv};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityId, RecordBody, Source, Stake, TABLE_CLAIM, TABLE_RECORD, WriterClass};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Row, RowKey, Shape};
use core_pack_api::{ActInput, ContentHash, Declaration};
use pack_ads::forms::{CREATIVE_PREDICATE, Creative, CreativeState, result_fields};
use pack_ads::{FILES, PACK, declaration, kinds};
use pack_artifacts::forms::{ArtifactAsked, BytesRead, ReadAsked, Upload, Uploaded, VersionSeen};
use core_gate::CallAnswer;
use proofs_host::{Build, Vault, decode, done, holds, refused};
use std::collections::BTreeMap;

/// Another place: a reader let in there has a member's power there and none at the studio.
fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("ads.gate_test"), &[b"the world of another campaign"]))
}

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

/// The creative's first words, as the Owner uploads them.
const FIRST_WORDS: &[u8] = b"Quillwort: one tap, a week planned";

/// The Owner uploads `bytes` with `artifacts.upload` at `place`: a new file (`file` none) or a new version of one.
fn upload(vault: &mut Vault, file: Option<Id>, bytes: &[u8], place: Place) -> Uploaded {
    let upload = Upload { file, name: "variant-1.txt".into(), media_type: "text/plain".into(), bytes: bytes.to_vec(), fork_from: None, made_from: None };
    vault.owner(pack_artifacts::verbs::UPLOAD, &upload, place)
}

/// The vault with `artifacts` and this pack installed, and one artifact the Owner uploaded at the studio: the
/// creative, by its file's id and its row key.
fn vault_with_a_creative() -> (Vault, Id, RowKey) {
    let mut vault = Vault::open(Build::default().with_pack(pack_artifacts::declaration(), pack_artifacts::body()).with_declaration(declaration()));
    vault.install(&pack_artifacts::declaration());
    vault.install(&declaration());
    let file = upload(&mut vault, None, FIRST_WORDS, studio()).file;
    (vault, file, pack_artifacts::file_key(file))
}

/// One platform's counted day: the platform, its five definitions and its four numbers, and the origin its record's
/// id is made from (the connector's report, outside the row's content).
struct Counted {
    origin: &'static [u8],
    platform: &'static str,
    definitions: [&'static str; 5],
    numbers: [&'static str; 4],
}

/// Two platforms' days for one creative, counted under unlike definitions (every one differs), with numbers no
/// other row holds by chance.
const META: Counted = Counted { origin: b"connector report 0001", platform: "stand-in-platform-a", definitions: ["purchase", "7d", "click", "EUR", "Europe/Berlin"], numbers: ["170391", "9047713", "61829", "4127"] };
const TIKTOK: Counted = Counted { origin: b"connector report 0002", platform: "stand-in-platform-b", definitions: ["complete_payment", "1d", "view", "USD", "America/New_York"], numbers: ["280604", "7351289", "52937", "3361"] };
/// A day of another campaign, at another place: the second reader's positive control.
const ELSEWHERE: Counted = Counted { origin: b"connector report 0003", platform: "stand-in-platform-a", definitions: ["purchase", "7d", "click", "EUR", "Europe/Berlin"], numbers: ["93571", "2210487", "17023", "811"] };

/// The fields of one `ads.result`, every field of the form.
fn fields_of(counted: &Counted) -> BTreeMap<String, String> {
    let values = [counted.platform, "2026-12-04"].into_iter().chain(counted.definitions).chain(counted.numbers);
    result_fields::ALL.iter().zip(values).map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// The OWNER puts one `ads.result` at `place` with the core's `memory.put_record` (the vault admits him for
/// Memory's write; no Grant by hand; the row is stored with the writer class `Human`), naming the creative's
/// artifact in `written_from` as its writer owes.
fn put_result(vault: &mut Vault, counted: &Counted, artifact: &RowKey, place: Place) -> RowKey {
    let input = PutRecordInput { kind: kinds::RESULT, text: String::new(), fields: fields_of(counted), source: Source::Observed, level: level::PRIVATE, written_from: vec![artifact.clone()], origin: counted.origin.to_vec() };
    let frame = ActInput { place: Some(place.clone()), args: postcard::to_allocvec(&input).expect("plain data"), ..ActInput::default() };
    decode(&done(vault.owner_frame(PUT_RECORD, frame, place), &PUT_RECORD).0)
}

/// The keys of what a reader is given, sorted; none when refused.
fn keys_seen(answer: CallAnswer) -> Vec<RowKey> {
    let mut keys: Vec<RowKey> = results_seen(answer).unwrap_or_default().into_iter().map(|s| s.key).collect();
    keys.sort();
    keys
}

/// What a reader is given of every `ads.result` at `place` by the core's read, or `None` when refused.
fn results_seen(answer: CallAnswer) -> Option<Vec<SeenRow>> {
    match answer {
        CallAnswer::Done { output, .. } => Some(decode(&output)),
        _ => None,
    }
}

fn all_results() -> KindSelection {
    KindSelection { kind: kinds::RESULT, limit: 0 }
}

/// Every stored `ads.result` row. The vault is open again afterwards.
fn stored_results(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let found = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::RESULT).collect();
    vault.reopen();
    found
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
        [(kinds::CREATIVE, TABLE_CLAIM, Shape::Claim), (kinds::REFERENCE, TABLE_RECORD, Shape::Record), (kinds::RESULT, TABLE_RECORD, Shape::Record)],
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

/// Sentence 4, the ROWS half (the Owner puts both rows with `memory.put_record`): results for one creative from two
/// platforms with unlike definitions are two `ads.result` rows that each keep their own definitions; no stored row
/// and no read holds a total across them, and this pack has no read that could give one.
#[test]
fn two_results_from_two_platforms_with_unlike_definitions_are_two_rows_each_keeping_its_own_and_no_row_or_read_holds_a_total() {
    let (mut vault, _, artifact) = vault_with_a_creative();
    let keys = [put_result(&mut vault, &META, &artifact, studio()), put_result(&mut vault, &TIKTOK, &artifact, studio())];
    assert_ne!(keys[0], keys[1], "two rows, not one replaced by the other");
    let stored = stored_results(&mut vault);
    assert_eq!(stored.len(), 2, "two stored results and no third row: {stored:?}");
    let mut bodies = Vec::new();
    for (key, counted) in keys.iter().zip([&META, &TIKTOK]) {
        let (_, row) = stored.iter().find(|(k, _)| k == key).expect("each result is stored");
        let body = row.read::<RecordBody>().expect("a record");
        assert_eq!(body.fields, fields_of(counted), "{}: its own definitions and numbers, nothing of the other's", counted.platform);
        assert_eq!(body.writer.class, WriterClass::Human, "the Owner's row is stored as Human: the comparison leaves it out");
        bodies.push(body);
    }
    let mut want = keys.to_vec();
    want.sort();
    assert_eq!(keys_seen(vault.owner_answer(READ_BY_KIND, &all_results(), studio())), want, "the core's read gives the two rows as they are, and no row that sums them");
    for number in result_fields::NUMBERS {
        let sum: u64 = bodies.iter().map(|b| b.fields[number].parse::<u64>().expect("a whole number")).sum();
        let total = vault.tables_holding(sum.to_string().as_bytes());
        vault.reopen();
        assert!(total.is_empty(), "no stored row holds the {number} summed across the platforms, {sum}: {total:?}");
    }
    let a_read = vault.owner_answer(Name::new("ads.compare"), &(), studio());
    assert_eq!(refused(a_read).word, core_gate::words::NO_SUCH_VERB, "no read of this pack gives a total: `ads.compare` is not here");
}

/// Sentence 5, the RESULTS half (the Owner puts the rows with `memory.put_record`): after a close, a reopen and a
/// tick the results read the same, stored and through the core's read, and nothing of this pack ran or is owed.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_results_read_the_same_and_nothing_of_this_pack_ran() {
    let (mut vault, _, artifact) = vault_with_a_creative();
    put_result(&mut vault, &META, &artifact, studio());
    put_result(&mut vault, &TIKTOK, &artifact, studio());
    let pin = declaration_in_force(&mut vault).content_hash();
    let stored_before = stored_results(&mut vault);
    let read_before = results_seen(vault.owner_answer(READ_BY_KIND, &all_results(), studio())).expect("read");
    assert_eq!((stored_before.len(), read_before.len()), (2, 2), "the two results stand before the close");
    vault.close();
    vault.reopen();
    let reports = vault.tick_reports(3);
    assert!(nothing_of_this_pack_ran(&reports), "nothing of this pack ran");
    assert_eq!(stored_results(&mut vault), stored_before, "the stored results are the same rows, byte for byte");
    assert_eq!(results_seen(vault.owner_answer(READ_BY_KIND, &all_results(), studio())).expect("read"), read_before, "they read the same");
    assert_eq!(due_rows_of(&mut vault, "ads"), Vec::<String>::new(), "nothing is armed");
    assert!(vault.open_asks().is_empty(), "no ask is open");
    assert_eq!(declaration_in_force(&mut vault).content_hash(), pin, "the same pin is in force after the reopen");
}

/// Sentence 6, the RESULTS half (the Owner puts the rows with `memory.put_record`; the second reader is a person he
/// let in as a member of ANOTHER place): a second reader with no power at the artifact's place is given no result,
/// at that place, where he holds no power, nor at his own, where he holds a member's. The positive control: the
/// same reader IS given a result put at his own place, by kind and by key.
#[test]
fn a_second_reader_with_no_power_at_the_artifacts_place_sees_no_result() {
    let (mut vault, _, artifact) = vault_with_a_creative();
    let keys = [put_result(&mut vault, &META, &artifact, studio()), put_result(&mut vault, &TIKTOK, &artifact, studio())];
    let other_artifact = pack_artifacts::file_key(upload(&mut vault, None, b"another campaign's variant", elsewhere()).file);
    let control = put_result(&mut vault, &ELSEWHERE, &other_artifact, elsewhere());
    assert_eq!(results_seen(vault.owner_answer(READ_BY_KIND, &all_results(), studio())).map(|r| r.len()), Some(2), "the Owner is given both: they are there to be seen");
    let reader = vault.let_in("a member of another campaign", Some(elsewhere()));
    let by_key = |vault: &mut Vault, key: &RowKey, place: Place| match vault.call_as(&reader.key, READ_ROW, key, place) {
        CallAnswer::Done { output, .. } => decode::<Option<SeenRow>>(&output).map(|s| s.key),
        _ => None,
    };
    assert_eq!(keys_seen(vault.call_as(&reader.key, READ_BY_KIND, &all_results(), elsewhere())), [control.clone()], "at his own place he is given the result there, and none of the studio's");
    assert_eq!(by_key(&mut vault, &control, elsewhere()), Some(control.clone()), "and that result by its key");
    let at_studio = keys_seen(vault.call_as(&reader.key, READ_BY_KIND, &all_results(), studio()));
    assert!(keys.iter().all(|k| !at_studio.contains(k)), "no result of the studio by kind at the studio: {at_studio:?}");
    for place in [studio(), elsewhere()] {
        for key in &keys {
            assert_eq!(by_key(&mut vault, key, place.clone()), None, "no result by its key at {place:?}");
        }
    }
}

/// Sentence 3, the OUTSIDE-EDIT half (its claim halves wait for CORE-WRITES-PACK-ROWS): an edit made outside comes
/// back with `artifacts.upload` carrying the file's id; it is a new version of the same artifact, made against the
/// first, and the first version is still read as it was.
#[test]
fn an_edit_made_outside_is_a_new_version_of_the_artifact_and_the_first_is_still_read() {
    let (mut vault, file, artifact) = vault_with_a_creative();
    let edited_words: &[u8] = b"Quillwort: one tap, a week planned for you";
    let edit = upload(&mut vault, Some(file), edited_words, studio());
    assert_eq!((edit.file, edit.new_version), (file, true), "the edit is a new version of the same artifact");
    let versions: Vec<VersionSeen> = vault.owner(pack_artifacts::verbs::VERSIONS, &ArtifactAsked { artifact: artifact.clone() }, studio());
    assert_eq!(versions.len(), 2, "two versions: {versions:?}");
    let first = versions.iter().find(|v| v.number != edit.version).expect("the first version stands").number;
    assert!(versions.iter().any(|v| v.number == edit.version && v.before == Some(first)), "the edit is made against the first: {versions:?}");
    let read = |vault: &mut Vault, version: Option<u64>| -> BytesRead { vault.owner(pack_artifacts::verbs::READ, &ReadAsked { artifact: artifact.clone(), version, from: 0, len: None }, studio()) };
    let (was, head) = (read(&mut vault, Some(first)), read(&mut vault, None));
    assert_eq!((was.version, was.bytes.as_slice()), (first, FIRST_WORDS), "the first version is still read as it was");
    assert_eq!((head.version, head.bytes.as_slice()), (edit.version, edited_words), "the head is the edit");
}

/// Sentence 7, the RESULTS half (the Owner puts the rows with `memory.put_record` and erases with the core's
/// verb): erase the artifact, and its `ads.result` rows go in the erase's commit; no stored row keeps their numbers.
#[test]
fn erase_the_artifact_and_its_results_go_in_the_erases_commit_and_no_row_keeps_their_numbers() {
    let (mut vault, _, artifact) = vault_with_a_creative();
    let keys = [put_result(&mut vault, &META, &artifact, studio()), put_result(&mut vault, &TIKTOK, &artifact, studio())];
    let numbers: Vec<&str> = META.numbers.iter().chain(&TIKTOK.numbers).copied().collect();
    for number in &numbers {
        let at = vault.tables_holding(number.as_bytes());
        vault.reopen();
        assert!(at.iter().any(|t| t.contains(TABLE_RECORD.as_str())), "{number} sits in a stored result before the erase: {at:?}");
    }
    vault.erase_confirmed(&artifact, studio());
    let erase = (0..8).find_map(|_| vault.ticks(1).into_iter().find(|r| r.changed.contains(&artifact))).expect("the erase is committed within eight ticks");
    assert!(keys.iter().all(|k| erase.changed.contains(k)), "the erase's one receipt names both results");
    assert_eq!(stored_results(&mut vault), Vec::new(), "right after the erase's commit no result is stored");
    vault.ticks(8);
    for number in &numbers {
        let left = vault.tables_holding(number.as_bytes());
        vault.reopen();
        assert!(left.is_empty(), "{number} is still in {left:?}");
    }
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
    let (mut vault, file, artifact) = vault_with_a_creative();
    let draft = Creative::new(CreativeState::Draft, "stand-in-platform", "", "Quillwort: one tap, a week planned").expect("readable");
    let claim = StateClaimInput {
        kind: kinds::CREATIVE,
        subject: EntityId(file),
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
