//! The default view: what a slot draws when it has no live version and its pack shipped no file. A ledger, a
//! dossier and a thread composed from what THIS act's view gives at the place of the call: the caller's own reads,
//! in steps. Every atom that shows a row carries a reference made here from the row as it was read.

use super::LensBody;
use crate::forms::{AtomRef, LensFile, LensRef, Locator, Slot};
use crate::keys;
use crate::wire::atom::{CollectionAtom, LedgerCell, LedgerRowAtom, LensAtom, LensNode, LensText, SectionAtom, ThreadEntryAtom};
use crate::wire::generated_ui::GeneratedLens;
use crate::wire::wire_ids::LensAtomId;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityBody, EntityId, RecordBody, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActContext, CoreCalls};

/// The first `max` bytes of a text, cut on a character boundary.
fn cut(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

impl LensBody {
    /// Every row of a table that Memory shows this act inside the place of the call, read in steps of
    /// `lens.default.read_step` keys: a longer list is read in more steps, it is not cut.
    fn shown_rows(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, table: &Name) -> Vec<(RowKey, Row)> {
        let step = self.number(cx, &keys::DEFAULT_READ_STEP).max(1);
        let (mut rows, mut from) = (Vec::new(), Vec::new());
        loop {
            let stretch = view.scan_range(table, &from, None, step);
            let Some((last, _)) = stretch.last() else { break };
            // The next step starts right after the last key of this one.
            from = [last.as_slice(), &[0]].concat();
            let whole = stretch.len() == step;
            for (key, _) in stretch {
                let key = RowKey::new(table.clone(), key);
                if let Some(row) = core.memory().read_row(view, &key).filter(|row| row.place.is_inside(&cx.place)) {
                    rows.push((key, row));
                }
            }
            if !whole {
                break;
            }
        }
        rows
    }

    /// The default view of a slot, for this viewer: the file, and the reference of every atom that shows a row.
    pub(super) fn default_view(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, slot: &Slot) -> Result<(LensFile, Vec<AtomRef>), Refusal> {
        let bounds = self.bounds(cx);
        let refused = |why: crate::Error| super::render::tree_refused(why);
        let text = |words: &str| LensText::new(cut(words, bounds.text_max)).map_err(refused);
        let (lines, line_bytes, excerpt) = (self.number(cx, &keys::DEFAULT_DOSSIER_LINES), self.number(cx, &keys::DEFAULT_DOSSIER_LINE_BYTES), self.number(cx, &keys::DEFAULT_EXCERPT_BYTES));
        let mut root = LensNode::new(LensAtomId::new("default-vault").map_err(refused)?, LensAtom::Sheet(CollectionAtom { title: text(&slot.view)?, rows: Vec::new() }));
        let mut refs = Vec::new();
        // An atom that shows a row is tied to it by a reference made as `lens.ref.make` makes one.
        let mut shows = |node: LensNode, row: &RowKey, root: &mut LensNode| {
            if let Some(pinned) = self.read_for_ref(cx, view, core, row).and_then(|read| super::refs::pin(row, &Locator::Whole, &read)) {
                refs.push(AtomRef { atom: node.id.as_str().to_string(), reference: LensRef { row: row.clone(), locator: Locator::Whole, pinned } });
            }
            root.children.push(node);
        };
        // The ledger: one row for each entity; the dossier: the first lines of each entity's document.
        for (index, (key, row)) in self.shown_rows(cx, view, core, &TABLE_ENTITY).into_iter().enumerate() {
            // A lens version is no content of the vault's: this pack's own kind is left out of the view.
            if row.kind == crate::kinds::LENS {
                continue;
            }
            let (Some(entity), Some(id)) = (row.read::<EntityBody>(), Id::from_stored(&key.key)) else { continue };
            let Some(document) = core.memory().read_document(view, EntityId(id)) else { continue };
            let cells = vec![LedgerCell { label: text("name")?, value: text(&entity.label)? }, LedgerCell { label: text("kind")?, value: text(entity.kind.as_str())? }];
            let ledger = LensNode::new(LensAtomId::new(format!("default-vault-ledger-{index}")).map_err(refused)?, LensAtom::LedgerRow(LedgerRowAtom { cells, status: None, seal: None }));
            shows(ledger, &key, &mut root);
            if !document.is_empty() {
                let section = SectionAtom { title: text(&entity.label)?, lines: document.lines().take(lines).map(|line| text(cut(line, line_bytes))).collect::<Result<_, _>>()? };
                let dossier = LensNode::new(LensAtomId::new(format!("default-vault-dossier-{index}")).map_err(refused)?, LensAtom::DossierSection(section));
                shows(dossier, &key, &mut root);
            }
        }
        // The thread: one entry for each record, with an excerpt of its text.
        for (index, (key, row)) in self.shown_rows(cx, view, core, &TABLE_RECORD).into_iter().enumerate() {
            let Some(record) = row.read::<RecordBody>() else { continue };
            let entry = ThreadEntryAtom { author: text(&record.writer.id.short())?, body: text(cut(&record.text, excerpt))?, timestamp: None, seal: None };
            let node = LensNode::new(LensAtomId::new(format!("default-vault-thread-{index}")).map_err(refused)?, LensAtom::ThreadEntry(entry));
            shows(node, &key, &mut root);
        }
        let tree = serde_json::to_string(&GeneratedLens::new(root).map_err(refused)?).map_err(super::render::tree_refused)?;
        Ok((LensFile { slot: slot.clone(), tree, reads: Vec::new(), actions: Vec::new(), intent: String::new() }, refs))
    }
}

#[cfg(test)]
mod tests {
    use super::cut;
    use proptest::prelude::*;

    proptest! {
        /// A display cut is the longest start of the text that fits the bytes and ends on a character boundary.
        #[test]
        fn a_cut_is_the_longest_start_of_a_text_within_its_bytes(text in "\\PC{0,40}", max in 0usize..64) {
            let start = cut(&text, max);
            prop_assert!(text.starts_with(start) && start.len() <= max);
            let next = text[start.len()..].chars().next();
            prop_assert!(next.is_none_or(|c| start.len() + c.len_utf8() > max), "one more character would not fit");
        }
    }
}
