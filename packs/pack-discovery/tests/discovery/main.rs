//! The discovery pack in a real, rooted vault through the base host and the real Gate (`proofs-host`): the pack is
//! compiled into the build with no body (`Build::with_declaration`) and installed by the Owner with the core's own
//! verb. One test per sentence of the gate that can pass on the core as it is (the brief's section 6), named as the
//! sentence; the sentences that wait are NOT PASSED in `NOTES.md` with their needs. Two markers, each named for its need,
//! show what the core refuses today and turn the day the need lands; they pass no sentence.

use core_gate::core_body::part_a::memory::{StateClaimInput};
use core_gate::types::Receipt;
use core_pack::{CatalogueRow};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{HolderKind};
use core_pack_api::rows::memory::{EntityId, Source, Stake};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActInput};
use pack_discovery::{PACK, declaration};
use proofs_host::{Build, Vault};

/// The pack compiled into the build with no body: the set-up of every test (nothing by hand).
fn opened() -> Vault {
    Vault::open(Build::default().with_declaration(declaration()))
}

/// Every stored row, read from the closed store; the vault is opened again after the scan.
fn scan(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows
}

/// The tables (and kinds) of the stored rows that hold `bytes`; the vault is opened again after the scan.
fn holding(vault: &mut Vault, bytes: &[u8]) -> Vec<String> {
    let tables = vault.tables_holding(bytes);
    vault.reopen();
    tables
}

/// The pack's own row of the catalogue, with the stored row it was read from.
fn catalogue_row(vault: &mut Vault) -> (Row, CatalogueRow) {
    let key = core_pack::row_key(&PACK);
    let (_, row) = scan(vault).into_iter().find(|(at, _)| *at == key).expect("the pack has its catalogue row");
    let read = row.read::<CatalogueRow>().expect("a catalogue row in its stored form");
    (row, read)
}

/// No receipt names a name of the pack's, and none is an act of a pack (a pack with no body starts no act).
fn assert_nothing_of_the_pack(receipts: &[Receipt]) {
    for receipt in receipts {
        assert!(!receipt.verb.is_under(&PACK), "no act of a discovery name: {}", receipt.verb);
        assert_ne!(receipt.actor.kind, HolderKind::Pack, "no act of a pack's own: {}", receipt.verb);
    }
}

/// The close, reopen and tick every pack owes: after the install, a close and a reopen, the ticks owe nothing of this
/// pack (they refuse nothing and run no act of a pack), the pin in force is the same and no row was added by them.
#[test]
fn after_a_close_and_a_reopen_a_tick_owes_nothing_of_this_pack_and_the_pin_holds() {
    let mut vault = opened();
    vault.install(&declaration());
    let pin = catalogue_row(&mut vault).1.pin_in_force();
    vault.reopen();
    let ticks = vault.tick_reports(4);
    assert!(ticks.iter().all(|t| t.refused.is_empty()), "the ticks after the reopen refuse nothing");
    assert_nothing_of_the_pack(&ticks.into_iter().flat_map(|t| t.receipts).collect::<Vec<_>>());
    assert_eq!(catalogue_row(&mut vault).1.pin_in_force(), pin, "the same pin is in force after the reopen");
    assert!(scan(&mut vault).iter().all(|(_, row)| !row.kind.is_under(&PACK)), "still no row of a kind of the pack's");
}

/// A place of the vault's for the marker's rows.
fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("discovery.tests"), &[b"a project"]))
}

/// A claim at the project's place, through the core's own verb's input form.
fn claim(subject: EntityId, kind: Name, predicate: Name, value: &str, origin: &[u8], written_from: Vec<RowKey>) -> ActInput {
    let input = StateClaimInput {
        kind,
        subject,
        predicate,
        value: value.into(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Critical,
        level: level::PRIVATE,
        written_from,
        origin: origin.to_vec(),
    };
    ActInput { place: Some(project()), args: postcard::to_allocvec(&input).expect("plain data"), ..ActInput::default() }
}
