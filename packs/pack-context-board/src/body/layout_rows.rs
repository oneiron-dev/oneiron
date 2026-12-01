//! The layout's rows: one agent's layout at a place, and the edits that wait for the next turn.

use super::{Call, kept, unreadable};
use crate::forms::{LayoutEdit, LayoutEdits, LayoutStaged};
use crate::layout::{FoldCounts, Layout};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The most edits one call stages, and the most that wait: ceilings in code.
pub const EDITS_PER_CALL_MAX: usize = 64;
pub const EDITS_STAGED_MAX: usize = 256;

const PURPOSE_LAYOUT: Purpose = Purpose::new("board.layout");

/// The stored form of a `board.layout` row. It holds keys, shares and state tokens, and no word of content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LayoutRow {
    pub applied: Layout,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub staged: Vec<LayoutEdit>,
    /// The turn of the reader's last kept frame when the first waiting edit was staged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged_during: Option<RowKey>,
}

/// The layout row of the one the call is for, at the call's place.
fn key(call: &Call<'_>) -> RowKey {
    let place = postcard::to_allocvec(&call.cx.place).expect("plain data");
    RowKey::by_id(kinds::LAYOUT, Id::of(PURPOSE_LAYOUT, &[&call.cx.for_whom.id.to_stored(), &place]))
}

pub(crate) fn row(call: &Call<'_>) -> LayoutRow {
    call.own_row(&key(call)).and_then(|row| row.read_in_form::<LayoutRow>().ok()).unwrap_or_default()
}

fn refused(why: impl std::fmt::Debug) -> Refusal {
    Refusal::new(words::LAYOUT_REFUSED, format!("the layout breaks a rule: {why:?}"))
}

/// The layout with every waiting edit applied, checked whole.
fn with_staged(row: &LayoutRow) -> Result<Layout, Refusal> {
    let layout = row.staged.iter().fold(row.applied.clone(), Layout::with_edit);
    layout.validate().map_err(refused)?;
    Ok(layout)
}

fn put(call: &Call<'_>, row: &LayoutRow) -> Result<Batch, Refusal> {
    Ok(Batch::new().put(Draft::in_form(key(call), kinds::LAYOUT, call.cx.place, row).map_err(|_| unreadable("the layout row"))?))
}

/// `board.layout.set`: the edits wait; nothing of the layout in force changes.
pub(crate) fn stage(call: &Call<'_>, edits: LayoutEdits) -> Result<(LayoutStaged, Batch), Refusal> {
    let mut row = row(call);
    if edits.edits.len() > EDITS_PER_CALL_MAX || row.staged.len() + edits.edits.len() > EDITS_STAGED_MAX {
        return Err(refused("more edits than one call stages (64) or than may wait (256)"));
    }
    // A fold's note is the agent's own words, and no erase reaches a layout row yet: it is not kept.
    if edits.edits.iter().any(|edit| matches!(edit, LayoutEdit::Fold { note: Some(_), .. })) {
        return Err(refused("a fold's note is not kept yet: name the fold without a note"));
    }
    if row.staged.is_empty() {
        row.staged_during = kept::last_turn_of(call, call.cx.for_whom.id);
    }
    row.staged.extend(edits.edits);
    with_staged(&row)?;
    Ok((LayoutStaged { staged: row.staged.len() as u32 }, put(call, &row)?))
}

/// The layout a build renders under, and whether the waiting edits apply in it: a keeping build applies them at
/// the first build of a turn other than the one they were staged in; a peek applies none.
pub(crate) fn in_force(row: &LayoutRow, keeps: bool, turn: &Option<RowKey>) -> (Layout, bool) {
    let applies = keeps && !row.staged.is_empty() && (turn.is_none() || turn != &row.staged_during);
    match applies.then(|| with_staged(row).ok()).flatten() {
        Some(layout) => (layout, true),
        None => (row.applied.clone(), false),
    }
}

/// The batch that makes the applied edits the layout in force, with the baselines of the folds that just applied.
pub(crate) fn applied(call: &Call<'_>, before: &LayoutRow, layout: Layout, seen: &BTreeMap<String, FoldCounts>) -> Result<Batch, Refusal> {
    let newly_folded: Vec<String> = layout.sections.iter().filter(|(key, section)| section.fold.is_some() && before.applied.fold(key).is_none()).map(|(key, _)| key.clone()).collect();
    put(call, &LayoutRow { applied: layout.with_baselines(&newly_folded, seen), staged: Vec::new(), staged_during: None })
}
