//! The documents pack in a real, rooted vault through the base host: what of its gate (the brief, section 6) holds
//! today. The entity with a text document is another pack's: a small test pack (`pages`) owns it here.

mod mend;
mod pages;
mod text_door;

// Register the Gate tests under their exact names in the documents test target.
include!("gate.rs");

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::Place;
use pack_document_editing::{body, declaration};
use proofs_host::{Build, Vault};

const TEST: Purpose = Purpose::new("documents.real_vault_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// A rooted vault with the test pack that owns pages and this pack, both installed by the core's verb.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(pages::declaration(), pages::body()).with_pack(declaration(), body()));
    vault.install(&pages::declaration());
    vault.install(&declaration());
    vault
}

/// A page with its first text, written by the Owner through the owning pack's verb; its kind admits the documents
/// pack's writers.
pub fn page(vault: &mut Vault, name: &str, text: &str) -> DocumentId {
    let id: Id = vault.owner(pages::WRITE, &pages::PageArgs { name: name.into(), text: text.into(), closed: false, sources: Vec::new() }, home());
    DocumentId::head(EntityId(id))
}

/// A page whose first text is written from `sources` (its create cites them), as the page's own pack makes one.
pub fn page_from(vault: &mut Vault, name: &str, text: &str, sources: Vec<core_pack_api::rows::store::RowKey>) -> DocumentId {
    let id: Id = vault.owner(pages::WRITE, &pages::PageArgs { name: name.into(), text: text.into(), closed: false, sources }, home());
    DocumentId::head(EntityId(id))
}

/// A page of the kind that admits no writer of the documents pack's.
pub fn closed_page(vault: &mut Vault, name: &str, text: &str) -> DocumentId {
    let id: Id = vault.owner(pages::WRITE, &pages::PageArgs { name: name.into(), text: text.into(), closed: true, sources: Vec::new() }, home());
    DocumentId::head(EntityId(id))
}
