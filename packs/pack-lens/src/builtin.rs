//! The lens files this pack ships, and the default view.
//!
//! // CHOICE[built-in-views]: the built-in views ship here, each as one lens file: a tree of atoms and the read verbs
//! // it names. None hides a decision.

use crate::PACK;
use crate::forms::{LensFile, Slot};
use core_pack_api::rows::store::BlobHash;
use std::sync::{Arc, LazyLock};

/// The views this pack ships a file for, by the view's name in the slot `(lens, <view>)`.
pub const VIEW_ABOUT: &str = "about";

/// A shipped lens file: the JSON text of a [`LensFile`], as it stands in the pack's folder and in its declaration.
pub struct ShippedFile {
    /// The view of the slot `(lens, <view>)` the file is for.
    pub view: &'static str,
    /// The file's path in the pack, as the declaration lists it.
    pub path: &'static str,
    pub bytes: &'static [u8],
}

/// Every lens file this pack ships. The declaration lists each by its path and the hash of these bytes, and a slot
/// with no live version draws these bytes: no tree is built in code.
pub const SHIPPED: &[ShippedFile] = &[ShippedFile { view: VIEW_ABOUT, path: "views/about.lens.json", bytes: include_bytes!("../views/about.lens.json") }];

static PARSED_SHIPPED: LazyLock<Vec<Option<(Arc<LensFile>, BlobHash)>>> = LazyLock::new(|| {
    SHIPPED
        .iter()
        .map(|file| {
            serde_json::from_slice::<LensFile>(file.bytes)
                .ok()
                .map(|parsed| (Arc::new(parsed), BlobHash::of(file.bytes)))
        })
        .collect()
});

/// Cached parsed shipped file and its content digest for `slot` (zero JSON re-parsing or cloning per render).
pub(crate) fn shipped_arc(slot: &Slot) -> Option<(Arc<LensFile>, BlobHash)> {
    if slot.pack != PACK {
        return None;
    }
    let idx = SHIPPED.iter().position(|file| slot.view == file.view)?;
    PARSED_SHIPPED[idx]
        .as_ref()
        .filter(|(read, _)| &read.slot == slot)
        .map(|(read, hash)| (Arc::clone(read), *hash))
}

/// The file this pack shipped for a slot of its own, read as it stands. A file another pack shipped is read by its
/// kind, which the core does not give a pack yet: such a slot has no shipped file here and draws the default view.
// NAMES[hubs]: a pack's lens file is a file its declaration lists, read by this pack by its kind (need G14).
#[allow(dead_code)]
pub(crate) fn shipped(slot: &Slot) -> Option<LensFile> {
    shipped_arc(slot).map(|(file, _)| (*file).clone())
}
