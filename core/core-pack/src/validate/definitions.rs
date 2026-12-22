//! What a declaration says of its definitions (`Declaration::definitions`): each is kept as a kind
//! of the pack's own whose document is a tree, and names no file the pack does not declare.

use super::{Seen, own_prefixes, under_own};
use crate::declaration::Declaration;
use crate::words;
use core_base::register::{Name, Refusal};
use core_rows::layout::DocumentLayout;
use core_rows::store::{DocumentForm, Shape};
use std::collections::BTreeSet;

/// Checks every definition of one declaration. A definition that reads no block kind yet is one:
/// nothing can be put in it.
pub(super) fn check(decl: &Declaration, seen: &mut Seen<'_>) -> Result<(), Refusal> {
    let (pack, prefixes) = (&decl.name, own_prefixes(decl));
    let own = |sort: &str, name: &Name| {
        if under_own(&prefixes, name) {
            return Ok(());
        }
        let why = format!("the pack {pack} declares the {sort} {name}, not under its own name");
        Err(Refusal::new(words::NOT_UNDER_OWN_NAME, why))
    };
    let declared = |path: &str| {
        if decl.files.iter().any(|file| file.path == path) {
            return Ok(());
        }
        let why = format!("the pack {pack} names the file {path:?} and does not declare it");
        Err(Refusal::new(words::FILE_NOT_DECLARED, why))
    };
    for definition in &decl.definitions {
        let name = &definition.kind;
        own("definition", name)?;
        seen.once("definition", name)?;
        let Some(kind) = decl.kinds.iter().find(|kind| kind.name == *name) else {
            let why =
                format!("the pack {pack} keeps definitions as {name} and declares no such kind");
            return Err(Refusal::new(words::UNKNOWN_REFERENCE, why));
        };
        let text = Shape::Entity {
            document: Some(DocumentForm::Text),
        };
        if kind.shape != text || kind.document_layout != Some(DocumentLayout::Tree) {
            let why = format!("definitions are kept as {name}, no text entity laid out as a tree");
            return Err(Refusal::new(words::DOCUMENT_LAYOUT_UNFIT, why));
        }
        let mut blocks = BTreeSet::new();
        if let Some(twice) = definition
            .blocks
            .iter()
            .find(|block| !blocks.insert(**block))
        {
            return Err(seen.twice(&format!("block kind {twice:?} of the definition {name}")));
        }
        let mut presets = BTreeSet::new();
        for path in &definition.presets {
            if !presets.insert(path) {
                return Err(seen.twice(&format!("preset {path:?} of the definition {name}")));
            }
            declared(path)?;
        }
        for policy in &definition.policy {
            own("policy", &policy.name)?;
            seen.once("policy", &policy.name)?;
            declared(&policy.file)?;
        }
    }
    Ok(())
}
