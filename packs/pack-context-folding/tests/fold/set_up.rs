//! The set-up of the pack's tests: a vault with context folding, the context board and the notes pack, whose notes
//! stand for the turns of a log (waits for the pack talk).

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use pack_context_folding::forms::{FoldKind, FoldList, ListArgs, MarkArgs, Marked};
use pack_context_folding::verbs;
use core_pack_api::Declaration;
use proofs_host::{Build, Vault};

const TEST: Purpose = Purpose::new("fold.real_vault_test");

/// A world of the vault for content.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// A second world.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// The tests' one run.
pub fn run() -> Id {
    Id::of(TEST, &[b"run"])
}

/// A rooted vault with context folding, the board and the notes pack, each installed with the core's verb.
pub fn vault() -> Vault {
    vault_with(|build| build, &[])
}

/// The same vault with more packs (`add` puts them in the build; `first` are installed before the three).
pub fn vault_with(add: impl FnOnce(Build) -> Build, first: &[Declaration]) -> Vault {
    let build = add(Build::default()
        .with_pack(pack_context_board::declaration(), pack_context_board::body())
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
        .with_pack(pack_context_folding::declaration(), pack_context_folding::body()));
    let mut vault = Vault::open(build);
    for declaration in first.iter().cloned().chain([pack_context_board::declaration(), proofs_test_client::declaration(), pack_context_folding::declaration()]) {
        vault.install(&declaration);
    }
    vault
}

/// The Owner writes one turn of the log at `place`, PUBLIC (a span of PUBLIC turns is the one a fold hands its writer
/// until the one leave judge lands); its key.
pub fn turn(vault: &mut Vault, text: &str, place: Place) -> RowKey {
    turn_at(vault, text, place, level::PUBLIC)
}

/// The Owner writes one turn of the log at `place` and at the band `band` (a record of the notes pack's kind, put with
/// the core's `memory.put_record`); its key.
pub fn turn_at(vault: &mut Vault, text: &str, place: Place, band: u8) -> RowKey {
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    let input = PutRecordInput { kind: proofs_test_client::kinds::NOTE, text: text.to_string(), fields: Default::default(), source: Source::UserStated, level: band, written_from: Vec::new(), origin: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(place), args: postcard::to_allocvec(&input).expect("encodes"), ..core_pack_api::ActInput::default() };
    proofs_host::decode(&proofs_host::done(vault.owner_frame(PUT_RECORD, frame, place), &PUT_RECORD).0)
}

/// A log of `texts.len()` turns at `place`.
pub fn log(vault: &mut Vault, texts: &[&str], place: Place) -> Vec<RowKey> {
    texts.iter().map(|text| turn(vault, text, place)).collect()
}

pub fn mark(turns: &[RowKey], from: u64, through: u64, kind: Option<FoldKind>, note: &str, step: u64) -> MarkArgs {
    MarkArgs { run: run(), turns: turns.to_vec(), from, through, kind, note: Some(note.to_string()), step }
}

/// The Owner marks a span of the run's log.
pub fn marked(vault: &mut Vault, args: &MarkArgs, place: Place) -> Marked {
    vault.owner(verbs::MARK, args, place)
}

/// The run's folds as the Owner reads them.
pub fn list(vault: &mut Vault, place: Place) -> FoldList {
    vault.owner(verbs::LIST, &ListArgs { run: run() }, place)
}

/// How many rows the Store holds in one table (a scan of every stored row after a close; the vault is opened again).
pub fn rows_in(vault: &mut Vault, table: &Name) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).count();
    vault.reopen();
    rows
}

/// Memory's lineage rows that stand (each names the rows a row was written from; keys only).
pub fn lineage_rows(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == core_pack_api::rows::memory::KIND_LINEAGE && !row.body.is_empty()).count();
    vault.reopen();
    rows
}

/// The run's asks to fold left: each ask's flight row of `fold.run_state` (the run's count of epochs is apart).
pub fn asks_left(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_context_folding::kinds::RUN_STATE && !key.key.starts_with(b"epochs/")).count();
    vault.reopen();
    rows
}

/// The asks left with every row of `fold.pending` (the asks' notes, the marks): none once every ask is answered.
pub fn asks_and_notes_left(vault: &mut Vault) -> usize {
    asks_left(vault) + rows_in(vault, &pack_context_folding::kinds::PENDING)
}

/// The tables, each with its kind, whose stored rows hold `value`; the vault is opened again.
pub fn holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let tables = vault.tables_holding(value);
    vault.reopen();
    tables
}

/// The stored bytes of every row of the log, to compare before and after.
pub fn log_bytes(vault: &mut Vault, turns: &[RowKey]) -> Vec<Vec<u8>> {
    let rows = vault.stored_rows();
    vault.reopen();
    turns.iter().map(|turn| rows.iter().find(|(key, _)| key == turn).map(|(_, row)| row.to_stored()).expect("the turn is stored")).collect()
}

/// The pack switched off with the core's verb.
pub fn switch_the_pack_off(vault: &mut Vault) {
    let off = vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_context_folding::PACK, core_vault::log::log_place());
    proofs_host::done(off, &core_pack::verbs::SWITCH_OFF);
}

#[test]
fn the_declaration_installs_beside_the_board_and_its_jobs_fire_with_no_refusal() {
    let mut vault = vault();
    vault.ticks(2);
}
