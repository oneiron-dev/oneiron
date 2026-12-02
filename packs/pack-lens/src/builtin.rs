//! The lens files this pack ships, and the default view.
//!
//! // CHOICE[built-in-views]: the built-in views ship here, each as one lens file: a tree of atoms and the read verbs
//! // it names. None hides a decision.

use crate::PACK;
use crate::forms::{LensFile, Slot};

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

/// The file this pack shipped for a slot of its own, read as it stands. A file another pack shipped is read by its
/// kind, which the core does not give a pack yet: such a slot has no shipped file here and draws the default view.
// NAMES[hubs]: a pack's lens file is a file its declaration lists, read by this pack by its kind (need G14).
pub(crate) fn shipped(slot: &Slot) -> Option<LensFile> {
    let file = SHIPPED.iter().find(|file| slot.pack == PACK && slot.view == file.view)?;
    // A shipped file that does not read, or is for another slot than its entry says, is not drawn as this slot's.
    serde_json::from_slice::<LensFile>(file.bytes).ok().filter(|read| &read.slot == slot)
}
