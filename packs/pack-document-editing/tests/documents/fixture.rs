//! Shared Gate setup, also used to seed legacy generations in the unit suite.

#[path = "pages.rs"]
pub mod pages;

use crate::{body, declaration, forms::*, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::document::{DocumentId, Version};
use core_pack_api::layout::DocumentCut;
use core_pack_api::rows::memory::EntityId;
pub use pages::home;
use proofs_host::Vault;

pub fn vault() -> Vault {
    pages::install(pages::build().with_pack(declaration(), body()))
}

pub fn id(bytes: &[u8]) -> Id {
    Id::of(Purpose::new("documents.bundle_test"), &[bytes])
}

pub fn read(v: &mut Vault, document: DocumentId) -> TextSeen {
    read_at(v, document, None)
}

pub fn read_at(v: &mut Vault, document: DocumentId, at: Option<Version>) -> TextSeen {
    let args = ReadArgs::Text { document, at };
    let DocumentSeen::Text(text) = v.owner(verbs::READ, &args, home()) else {
        panic!("text")
    };
    text
}

pub fn unchanged(entity: EntityId, name: &str) -> BundleEntryV1 {
    BundleEntryV1 {
        entity,
        expected_head: None,
        path_bytes: name.as_bytes().to_vec(),
        mode: FileMode::File,
        file_id: id(name.as_bytes()),
        previous_path_bytes: None,
        payload: BundlePayloadV1::TextLayout {
            text: None,
            layout: vec![],
        },
    }
}

pub fn entry(v: &mut Vault, name: &str, text: &str) -> BundleEntryV1 {
    let page = pages::write(v, pages::PAGE, name, text);
    let cut = DocumentCut {
        text: read(v, page).version,
        layout: None,
    };
    BundleEntryV1 {
        expected_head: Some(cut),
        ..unchanged(page.entity, name)
    }
}

pub fn request(entries: Vec<BundleEntryV1>) -> StageBundleV1 {
    StageBundleV1 {
        schema_version: 1,
        request_id: id(b"request"),
        change_id: id(b"native"),
        parents: vec![id(b"parent")],
        predecessors: vec![],
        entries,
        fork_accepts: vec![],
        checkpoint_unverified: false,
        policy: None,
    }
}
