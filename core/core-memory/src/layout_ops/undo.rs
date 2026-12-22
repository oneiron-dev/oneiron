//! A change of a document line taken back (row document-fork-keeps-the-tree): new operations that make the line read
//! as it did before the change, made on the version after it.
//!
//! No version is reset and no operation is unmade, so whatever was written beside the change or after it stays. A child
//! that was taken out is out for good; its content comes back as a new child, under a fresh id, and a character that
//! was deleted comes back as a new one. Every operation made here is written from the operations that first wrote what
//! it restores, so an erase of one of those takes the copy with it.

use super::block_text::BlockText;
use super::cut::{Made, Making, cut_after, written};
use super::line::Lines;
use super::{FoldedLayout, Folding, declared, layout_op_key};
use crate::EntityId;
use crate::belief::source_fits_writer;
use crate::lineage::lineage_for;
use crate::moves::document_entity;
use crate::shapes::{Source, WriteContext};
use crate::text_ops::{Loaded, missing, ops_for, rows_of_ops, scanned_once};
use core_base::register::{Name, Refusal};
use core_rows::document::{CharId, CharSpan, DocumentId, DocumentRead, OpId, TextChange, Version};
use core_rows::layout::{CellValue, ChildPlace, ContainerId, DocumentCut, LayoutChange};
use core_rows::store::{Batch, KindDecl, RowKey, View};
use core_rows::text_diff::{ChangedRun, changed_runs, smallest_change};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The operations whose content a move brings back: what its rows are written from.
#[derive(Default)]
struct Restored {
    text: BTreeSet<OpId>,
    layout: BTreeSet<OpId>,
}

impl Restored {
    fn rows(&self, view: &dyn View, entity: EntityId) -> Vec<RowKey> {
        let text = rows_of_ops(view, entity, &self.text).into_iter();
        let layout = self.layout.iter().map(|op| layout_op_key(entity, *op));
        text.chain(layout).collect()
    }
}

/// Takes back what changed `document` between the cuts `before` and `after` (see `MemoryCalls::take_back`), in one batch
/// with one rewrite of the entity's index entry. A cut that names no layout takes back the text alone.
#[allow(clippy::too_many_arguments)]
pub fn take_back(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    document: DocumentId,
    before: &DocumentCut,
    after: &DocumentCut,
    source: Source,
) -> Result<(DocumentCut, Batch), Refusal> {
    source_fits_writer(cx.writer.class, source)?;
    let entity = document.entity;
    let (row, body) = document_entity(view, kind, entity)?;
    let view = &scanned_once(view, entity);
    let text = Loaded::of(view, entity);
    let at = |at| {
        text.read_on_line(view, document, Some(at))
            .ok_or_else(missing)
    };
    let (then, now) = (at(&before.text)?, at(&after.text)?);
    let mut restored = Restored::default();
    let changes = text_back(&then, &now, &mut restored.text);
    let folded = text.folded_for(view, document, &after.text, &changes)?;
    let mut made = Made {
        text: ops_for(document, &after.text, &folded, &changes, cx, source)?,
        layout: Vec::new(),
    };
    let mut lines = None;
    if let (Some(was), Some(is)) = (&before.layout, &after.layout) {
        let here: &Lines = lines.insert(Lines::of(view, entity, declared(kind)?)?);
        let start = here.start(document, is).ok_or_else(missing)?;
        // The text as it will read once the changes above are written: what a mark is put back over.
        let last = made.text.last().map(|(id, _)| Version::of([*id]));
        let words = text.read_written(&made.text, last.as_ref().unwrap_or(&after.text));
        let words = words.ok_or_else(missing)?;
        let mut back = Back {
            then: State::of(here, document, was, &then)?,
            now: State::of(here, document, is, &now)?,
            making: Making::new(here, cx, source, document, start),
            lines: here,
            restored: &mut restored,
        };
        back.containers(ContainerId::root(entity))?;
        back.marks(&then, &words);
        made.join(back.making.finish(is).1);
    }
    let lineage = lineage_for(view, &restored.rows(view, entity))?;
    let (of, lines) = ((&row, &body), lines.as_ref());
    let batch = written(view, kind, cx, entity, of, lines, &made, &lineage);
    let cut = cut_after(view, document, &text, lines, &made)?;
    Ok((cut, batch))
}

/// The changes that make the text `now` read as `then` did, each between cursors of `now`; the operations that wrote
/// the characters put back join `restored`. A character both hold stays the one it is.
fn text_back(
    then: &DocumentRead,
    now: &DocumentRead,
    restored: &mut BTreeSet<OpId>,
) -> Vec<TextChange> {
    let chars: Vec<char> = then.text.chars().collect();
    let back = |run: ChangedRun| {
        let (from, to) = run.text;
        restored.extend(then.places[from..to].iter().map(|place| place.op));
        TextChange {
            from: now.cursor(run.base.0),
            to: now.cursor(run.base.1),
            insert: chars[from..to].iter().collect(),
        }
    };
    let runs = runs_between(&now.places, &then.places).unwrap_or_else(|| {
        // The characters both hold stand in another order (an edit of the old door arrived between the two): the texts
        // themselves are compared.
        let runs = changed_runs(&now.text, &then.text);
        runs.unwrap_or_else(|| {
            let (from, to, insert) = smallest_change(&now.text, &then.text);
            let text = (from, from + insert.chars().count());
            vec![ChangedRun {
                base: (from, to),
                text,
            }]
        })
    });
    runs.into_iter().map(back).collect()
}

/// The runs of places that differ between `base` and `text`, a place both hold being the same character. `None` where
/// the places both hold are not in one order.
fn runs_between(base: &[CharId], text: &[CharId]) -> Option<Vec<ChangedRun>> {
    let of_base: BTreeSet<&CharId> = base.iter().collect();
    let both: BTreeSet<&CharId> = text
        .iter()
        .filter(|place| of_base.contains(place))
        .collect();
    let until = |places: &[CharId], from: usize| {
        let next = places[from..].iter().position(|place| both.contains(place));
        next.map_or(places.len(), |next| from + next)
    };
    let (mut runs, mut b, mut t) = (Vec::new(), 0, 0);
    loop {
        let (to_b, to_t) = (until(base, b), until(text, t));
        if b < to_b || t < to_t {
            runs.push(ChangedRun {
                base: (b, to_b),
                text: (t, to_t),
            });
        }
        match (base.get(to_b), text.get(to_t)) {
            (None, None) => return Some(runs),
            (one, other) if one == other => (b, t) = (to_b + 1, to_t + 1),
            _ => return None,
        }
    }
}

/// The layout at one version: what stands in it, and which operation set what.
struct State<'a> {
    read: FoldedLayout,
    folding: Folding<'a>,
}

impl<'a> State<'a> {
    fn of(
        lines: &'a Lines,
        document: DocumentId,
        at: &Version,
        text: &DocumentRead,
    ) -> Result<State<'a>, Refusal> {
        let held = lines.held(document, at).ok_or_else(missing)?;
        let folding = lines.state(&held).ok_or_else(missing)?;
        let read = folding.read_out(ContainerId::root(document.entity), Some(text));
        Ok(State { read, folding })
    }

    /// The cells of `map` as it stands; none where it does not.
    fn cells(&self, map: ContainerId) -> BTreeMap<String, CellValue> {
        let read = self.read.containers.get(&map);
        read.map(|read| read.cells.clone()).unwrap_or_default()
    }

    /// The children of `parent` as it stands, in order; none where it does not.
    fn children(&self, parent: ContainerId) -> Vec<ContainerId> {
        let read = self.read.containers.get(&parent);
        read.map(|read| read.children.clone()).unwrap_or_default()
    }

    /// The text of `block` as it stands; empty where it has none.
    fn text(&self, lines: &Lines, block: ContainerId) -> Result<BlockText, Refusal> {
        let edits = self.read.texts.get(&block).cloned().unwrap_or_default();
        let text = lines.block_text(&edits, &BTreeSet::new());
        text.ok_or_else(missing)
    }
}

/// A layout on its way back: from as it is `now` to as it was `then`.
struct Back<'a, 'r> {
    lines: &'a Lines,
    then: State<'a>,
    now: State<'a>,
    making: Making<'a>,
    restored: &'r mut Restored,
}

impl Back<'_, '_> {
    /// Every container as it was, from the root down, each parent in its place before its children: its cells, its
    /// text, and its children in their order. What stood in no container then is taken out last, once everything that
    /// is to stay was moved out of it.
    fn containers(&mut self, root: ContainerId) -> Result<(), Refusal> {
        let mut stand: BTreeSet<ContainerId> = BTreeSet::new();
        // Each container as it was, beside the one that stands for it from now on.
        let mut todo = VecDeque::from([(root, root)]);
        while let Some((was, is)) = todo.pop_front() {
            stand.insert(is);
            self.cells(was, is);
            self.text(was, is)?;
            let maps = self.then.cells(was).into_iter();
            let maps = maps.filter(|(_, value)| *value == CellValue::Map);
            let named = |name: &str| (ContainerId::named(was, name), ContainerId::named(is, name));
            todo.extend(maps.map(|(name, _)| named(&name)));
            todo.extend(self.children(was, is));
        }
        let mut out = Vec::new();
        for (child, (_, parent)) in &self.now.folding.children {
            let stood = self.now.read.containers.contains_key(child) && !stand.contains(child);
            if stood && stand.contains(parent) {
                out.push(*child);
            }
        }
        for child in out {
            self.making.step(LayoutChange::Remove { child });
        }
        Ok(())
    }

    /// The cells of `is` set as those of `was` were, and those `was` did not hold cleared.
    fn cells(&mut self, was: ContainerId, is: ContainerId) {
        let (then, now) = (self.then.cells(was), self.now.cells(is));
        let gone = now.keys().filter(|name| !then.contains_key(*name));
        let gone = gone.map(|name| (name, None));
        let back = then
            .iter()
            .filter(|(name, value)| now.get(*name) != Some(*value));
        for (name, value) in gone.chain(back.map(|(name, value)| (name, Some(value)))) {
            if value.is_some() {
                let set = self
                    .then
                    .folding
                    .maps
                    .get(&was)
                    .and_then(|cells| cells.get(name));
                self.restored.layout.extend(set.map(|(op, _)| *op));
            }
            let (map, name, value) = (is, name.clone(), value.cloned());
            self.making.step(LayoutChange::Set { map, name, value });
        }
    }

    /// The text of `is` made to read as that of `was` did.
    fn text(&mut self, was: ContainerId, is: ContainerId) -> Result<(), Refusal> {
        let edits = |state: &State<'_>, block: &ContainerId| state.read.texts.get(block).cloned();
        if was == is && edits(&self.then, &was) == edits(&self.now, &is) {
            return Ok(());
        }
        let then = self.then.text(self.lines, was)?.into_read();
        let text = self.now.text(self.lines, is)?;
        let now = text.clone().into_read();
        let changes = text_back(&then, &now, &mut self.restored.text);
        self.making.write_block(is, &text, &changes)
    }

    /// The children of `is` as those of `was` were, in their order, each beside the one it was: one that still stands
    /// is kept where it is or moved, one that was taken out is put in again under a fresh id.
    fn children(&mut self, was: ContainerId, is: ContainerId) -> Vec<(ContainerId, ContainerId)> {
        let then = self.then.children(was);
        let now = self.now.children(is);
        let place_now: BTreeMap<&ContainerId, usize> = now
            .iter()
            .enumerate()
            .map(|(n, child)| (child, n))
            .collect();
        let places = then.iter().map(|child| place_now.get(child).copied());
        let kept = longest_in_order(&places.collect::<Vec<_>>());
        let (mut out, mut after) = (Vec::new(), None);
        for (n, child) in then.into_iter().enumerate() {
            let slot = self.now.read.slots.get(&child).copied();
            let (stands, slot) = match slot {
                Some(slot) if kept.contains(&n) => (child, slot),
                standing => {
                    self.restored
                        .layout
                        .extend(self.then.read.slots.get(&child));
                    let at = ChildPlace { parent: is, after };
                    let change = match standing {
                        Some(_) => LayoutChange::Move { child, at },
                        None => LayoutChange::Insert { at },
                    };
                    let slot = self.making.step(change);
                    let stands = standing.map_or(ContainerId::made_by(slot), |_| child);
                    (stands, slot)
                }
            };
            after = Some(slot);
            out.push((child, stands));
        }
        out
    }

    /// The marks of the text `then` put back over the text `words` it reads as again, character by character: one that
    /// was put back bears none yet.
    fn marks(&mut self, then: &DocumentRead, words: &DocumentRead) {
        let mut changes: BTreeMap<(Name, Option<String>), Vec<CharSpan>> = BTreeMap::new();
        for (was, is) in then.places.iter().zip(&words.places) {
            let (then, now) = (
                self.then.folding.marks_of(was),
                self.now.folding.marks_of(is),
            );
            let mut over = |mark: &Name, value: Option<&String>| {
                let spans = changes.entry((mark.clone(), value.cloned())).or_default();
                match spans.last_mut() {
                    Some(span) if span.op == is.op && span.to == is.index => span.to += 1,
                    _ => spans.push(CharSpan {
                        op: is.op,
                        from: is.index,
                        to: is.index + 1,
                    }),
                }
            };
            for (mark, (value, by)) in &then {
                if now.get(mark).is_none_or(|(now, _)| now != value) {
                    self.restored.layout.insert(*by);
                    over(*mark, Some(*value));
                }
            }
            for mark in now.keys().filter(|mark| !then.contains_key(*mark)) {
                over(*mark, None);
            }
        }
        for ((mark, value), chars) in changes {
            self.making.step(LayoutChange::Mark { chars, mark, value });
        }
    }
}

/// Which of `places` (`None`: no place) stay where they are so that the fewest move: the indexes of one longest run
/// of them whose places rise.
fn longest_in_order(places: &[Option<usize>]) -> BTreeSet<usize> {
    // `ends[n]`: the index at which the rising run of n + 1 places with the lowest last place ends.
    let (mut ends, mut before): (Vec<usize>, Vec<Option<usize>>) = (Vec::new(), Vec::new());
    for (n, place) in places.iter().enumerate() {
        let Some(place) = place else {
            before.push(None);
            continue;
        };
        let length = ends.partition_point(|end: &usize| places[*end] < Some(*place));
        before.push(length.checked_sub(1).map(|run| ends[run]));
        match ends.get_mut(length) {
            Some(end) => *end = n,
            None => ends.push(n),
        }
    }
    let mut at = ends.last().copied();
    let mut kept = BTreeSet::new();
    while let Some(n) = at {
        kept.insert(n);
        at = before[n];
    }
    kept
}
