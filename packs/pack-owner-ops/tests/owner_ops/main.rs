//! owner-ops in a real, rooted vault through the base host: one test per sentence of its gate, or per half of one,
//! that the core as it stands can prove, named as what it proves.

mod gate;
mod skill_words;

use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueAnswer, CatalogueEntry, CatalogueListing};
use core_pack::CatalogueRow;
use core_pack_api::{ActInput, ContentHash, Declaration, FileDecl};
use core_pack_api::rows::scope::Place;
use pack_owner_ops::{PACK, PACK_FILE, declaration, skills};
use proofs_host::{Vault, decode, done};

fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// The Owner installs the pack with the core's verb: the catalogue's answer to the install.
fn install_answer(vault: &mut Vault) -> (CatalogueAnswer, core_gate::Receipt) {
    let frame = ActInput { args: declaration().encode(), ..ActInput::default() };
    let (out, receipt) = done(vault.owner_frame(core_pack::verbs::INSTALL, frame, vault_place()), &core_pack::verbs::INSTALL);
    (decode(&out), receipt)
}

/// The pack's entry in the catalogue, as the Owner is told it.
fn entry(vault: &mut Vault) -> CatalogueEntry {
    let listing: CatalogueListing = vault.owner(pack_verbs::LIST_CATALOGUE, &pack_verbs::Nothing, vault_place());
    listing.packs.into_iter().find(|entry| entry.name == PACK).expect("the pack is in the catalogue")
}

/// The declaration the catalogue holds for the pin in force, read from the stored row.
fn pinned_declaration(vault: &mut Vault) -> Declaration {
    let rows: Vec<CatalogueRow> = vault.rows_of(&core_pack::TABLE_CATALOGUE);
    let row = rows.into_iter().find(|row| row.name() == &PACK).expect("the catalogue row of the pack");
    let pin = row.pin_in_force().expect("a pin in force");
    row.declaration(&pin.hash).expect("the pinned declaration reads")
}

/// Every file the pack declares, hashed from the bytes as they sit in the crate's folder (read here, not taken
/// from the declaration), in path order.
fn files_on_disk() -> Vec<FileDecl> {
    let paths = std::iter::once(PACK_FILE.0).chain(skills::ALL.iter().map(|(_, path, _)| *path));
    let mut files: Vec<FileDecl> = paths
        .map(|path| {
            let bytes = std::fs::read(format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))).expect("the declared file is in the crate");
            FileDecl { path: path.to_string(), hash: ContentHash::of(&bytes), len: bytes.len() as u64 }
        })
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files
}

/// The tables of the stored rows that are this pack's: a table under its name, or a row of a kind under its name.
/// The scan reads the closed store; the vault is open again after it.
fn own_rows(vault: &mut Vault) -> Vec<String> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(key, row)| key.table.is_under(&PACK) || row.kind.is_under(&PACK)).map(|(key, _)| key.table.to_string()).collect()
}
