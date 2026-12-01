//! The lens files this pack ships, and the default view.
//!
//! // CHOICE[built-in-views]: the built-in views ship here, each as one lens file: a tree of atoms and the read verbs
//! // it names. None hides a decision.

use crate::forms::{LensFile, Slot};
use crate::wire::atom::{LensAtom, LensNode, LensText, SectionAtom};
use crate::wire::generated_ui::GeneratedLens;
use crate::wire::wire_ids::LensAtomId;
use crate::{PACK, Result};

/// The views this pack ships a file for, by the view's name in the slot `(lens, <view>)`.
pub const VIEW_ABOUT: &str = "about";

fn text(value: &str) -> Result<LensText> {
    LensText::new(value)
}

/// A file of one section: a title and its lines. It names no read.
fn section_file(slot: &Slot, title: &str, lines: &[&str], intent: &str) -> Result<LensFile> {
    let section = SectionAtom { title: text(title)?, lines: lines.iter().map(|line| text(line)).collect::<Result<_>>()? };
    let root = LensNode::with_fallback_text(LensAtomId::new("root")?, LensAtom::DossierSection(section), text(title)?);
    let tree = serde_json::to_string(&GeneratedLens::new(root)?).expect("a tree is plain data");
    Ok(LensFile { slot: slot.clone(), tree, reads: Vec::new(), actions: Vec::new(), intent: intent.to_string() })
}

/// The file this pack shipped for a slot of its own. A file another pack shipped is read by its kind, which the
/// core does not give a pack yet: such a slot has no shipped file here and draws the default view.
// NAMES[hubs]: a pack's lens file is a file its declaration lists, read by this pack by its kind (need G14).
pub(crate) fn shipped(slot: &Slot) -> Option<LensFile> {
    if slot.pack != PACK {
        return None;
    }
    match slot.view.as_str() {
        VIEW_ABOUT => section_file(slot, "Views", &["A view is a tree of atoms and the reads it names.", "Every row it shows is read as its viewer."], "say what a view is").ok(),
        _ => None,
    }
}

/// The default view of a slot with no version and no shipped file: one section that names the slot.
pub(crate) fn default_view(slot: &Slot) -> LensFile {
    let title = format!("{}", slot.view);
    section_file(slot, "View", &[], "the default view")
        .map(|file| LensFile { intent: format!("the default view of {title}"), ..file })
        .unwrap_or_else(|_| LensFile { slot: slot.clone(), tree: String::new(), reads: Vec::new(), actions: Vec::new(), intent: String::new() })
}
