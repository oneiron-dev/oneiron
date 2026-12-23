//! The sentences of the pack's gate (brief, section 6; NOTES.md, "The gate") that hold on the core as it is, each
//! test named as its sentence or as the half of it that it proves, and one prototype that passes no sentence. The
//! `ads.result` rows are put by the core's own `memory.put_record` (a declared Record kind of a pack); the
//! `ads.creative` claim has no door yet (CORE-WRITES-PACK-ROWS). The pack has no body: it comes with the
//! build (`with_declaration`) and is installed with the core's verb and one tick, nothing by hand. Every assertion
//! reads the vault through the Gate or by a scan of every stored row.

use core_gate::core_body::part_a::memory::{KindSelection, PUT_RECORD, PutRecordInput, READ_BY_KIND, READ_ROW, SeenRow};
use core_pack::catalogue::{CatalogueRow, row_key};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{Source};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActInput, Declaration};
use pack_ads::forms::{result_fields};
use pack_ads::{PACK, declaration, kinds};
use pack_artifacts::forms::{Upload, Uploaded};
use core_gate::CallAnswer;
use proofs_host::{Build, Vault, decode, done, holds};
use std::collections::BTreeMap;

/// Another place: a reader let in there has a member's power there and none at the studio.
fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("ads.gate_test"), &[b"the world of another campaign"]))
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
    let input = PutRecordInput {
        kind: kinds::RESULT,
        text: String::new(),
        fields: fields_of(counted),
        source: Source::Observed,
        level: level::PRIVATE,
        written_from: vec![artifact.clone()],
        origin: counted.origin.to_vec(),
        occurred: None,
    };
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
