//! The default view: what a slot draws when it has no live version and its pack shipped no file. A ledger, a
//! dossier and a thread composed from what THIS act's view gives at the place of the call: the caller's own reads,
//! in steps. Every atom that shows a row carries a reference made here from the row as it was read.

use super::LensBody;
use super::refs::{Content, Read};
use crate::file::cut;
use crate::forms::{AtomRef, LensFile, LensRef, Locator, Slot};
use crate::keys;
use crate::wire::atom::{
    CollectionAtom, LedgerCell, LedgerRowAtom, LensAtom, LensNode, LensText, SectionAtom,
    ThreadEntryAtom,
};
use crate::wire::generated_ui::GeneratedLens;
use crate::wire::wire_ids::LensAtomId;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use core_pack_api::rows::memory::{TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, CoreCalls};

impl LensBody {
    /// Scan for keys in steps. Only a successful reference read supplies a row to draw.
    fn shown_rows<'a>(
        &'a self,
        cx: &'a ActContext,
        view: &'a dyn View,
        core: &'a dyn CoreCalls,
        table: &'a Name,
    ) -> impl Iterator<Item = (RowKey, Read)> + 'a {
        let step = self.number(cx, &keys::DEFAULT_READ_STEP).max(1);
        let mut from = Some(Vec::new());
        std::iter::from_fn(move || {
            let page = view.scan_range(table, &from.take()?, None, step);
            if page.len() == step {
                let mut next = page.last()?.0.clone();
                next.push(0);
                from = Some(next);
            }
            Some(page)
        })
        .flatten()
        .filter_map(move |(key, row)| {
            // This pack's own versions are not vault content for the default view.
            if row.kind == crate::kinds::LENS {
                return None;
            }
            let key = RowKey::new(table.clone(), key);
            let read = self.read_for_ref(cx, view, core, &key)?;
            Some((key, read))
        })
    }

    /// Return the built tree directly: the renderer needs no JSON round trip.
    pub(super) fn default_view(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        slot: &Slot,
    ) -> Result<(LensFile, GeneratedLens, Vec<AtomRef>), Refusal> {
        let bounds = self.bounds(cx);
        let refused = |why: crate::Error| super::render::tree_refused(why);
        let text = |words: &str| LensText::new(cut(words, bounds.text_max)).map_err(refused);
        let lines = self.number(cx, &keys::DEFAULT_DOSSIER_LINES);
        let line_bytes = self.number(cx, &keys::DEFAULT_DOSSIER_LINE_BYTES);
        let excerpt = self.number(cx, &keys::DEFAULT_EXCERPT_BYTES);
        let mut root = LensNode::new(
            LensAtomId::new("default-vault").map_err(refused)?,
            LensAtom::Sheet(CollectionAtom {
                title: text(&slot.view)?,
                rows: Vec::new(),
            }),
        );
        let mut refs = Vec::new();
        let mut shows = |node: LensNode, reference: LensRef| {
            refs.push(AtomRef {
                atom: node.id.as_str().to_string(),
                reference,
            });
            root.children.push(node);
        };
        // The ledger and dossier share the same read and pin.
        for (index, (key, read)) in self.shown_rows(cx, view, core, &TABLE_ENTITY).enumerate() {
            let Content::Document {
                label,
                text: document,
            } = &read.content
            else {
                continue;
            };
            let pinned = read.whole_pin(&key);
            let reference = LensRef {
                row: key,
                locator: Locator::Whole,
                pinned,
            };
            let cells = vec![
                LedgerCell {
                    label: text("name")?,
                    value: text(label)?,
                },
                LedgerCell {
                    label: text("kind")?,
                    value: text(read.kind.as_str())?,
                },
            ];
            let ledger = LensNode::new(
                LensAtomId::new(format!("default-vault-ledger-{index}")).map_err(refused)?,
                LensAtom::LedgerRow(LedgerRowAtom {
                    cells,
                    status: None,
                    seal: None,
                }),
            );
            shows(ledger, reference.clone());
            if !document.is_empty() {
                let section = SectionAtom {
                    title: text(label)?,
                    lines: document
                        .lines()
                        .take(lines)
                        .map(|line| text(cut(line, line_bytes)))
                        .collect::<Result<_, _>>()?,
                };
                let dossier = LensNode::new(
                    LensAtomId::new(format!("default-vault-dossier-{index}")).map_err(refused)?,
                    LensAtom::DossierSection(section),
                );
                shows(dossier, reference);
            }
        }
        let tables = [TABLE_RECORD, TABLE_CLAIM, TABLE_TURN, TABLE_MESSAGE];
        let entries = tables
            .iter()
            .flat_map(|table| self.shown_rows(cx, view, core, table));
        for (index, (key, read)) in entries.enumerate() {
            let Content::Entry {
                author,
                text: words,
            } = &read.content
            else {
                continue;
            };
            let entry = ThreadEntryAtom {
                author: text(&author.short())?,
                body: text(cut(words, excerpt))?,
                timestamp: None,
                seal: None,
            };
            let node = LensNode::new(
                LensAtomId::new(format!("default-vault-thread-{index}")).map_err(refused)?,
                LensAtom::ThreadEntry(entry),
            );
            let pinned = read.whole_pin(&key);
            shows(
                node,
                LensRef {
                    row: key,
                    locator: Locator::Whole,
                    pinned,
                },
            );
        }
        let lens = GeneratedLens::new(root).map_err(refused)?;
        let file = LensFile {
            slot: slot.clone(),
            tree: String::new(),
            reads: Vec::new(),
            actions: Vec::new(),
            intent: String::new(),
        };
        Ok((file, lens, refs))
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
