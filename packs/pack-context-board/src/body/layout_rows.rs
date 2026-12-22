//! The layout's rows: one agent's layout at a place, and the edits that wait for the next turn.

use super::{Call, kept, unreadable};
use crate::forms::{LayoutEdit, LayoutEdits, LayoutStaged};
use crate::layout::{FoldCounts, Layout, SectionFold, SectionLayout};
use core_pack_api::decls::setting::Value;
use crate::{keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::body::{ChildLayout, LayoutSeed, board_layout_key};
use core_pack_api::rows::form;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The most edits one call stages, and the most that wait: ceilings in code.
pub const EDITS_PER_CALL_MAX: usize = 64;
pub const EDITS_STAGED_MAX: usize = 256;

/// The stored form of a `board.layout` row. It holds keys, shares and state tokens, and no word of content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LayoutRow {
    pub applied: Layout,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub staged: Vec<LayoutEdit>,
    /// The turn of the reader's last kept frame when the first waiting edit was staged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged_during: Option<RowKey>,
    /// The frame whose build last made waiting edits the layout in force: a drop of that frame takes them back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_by: Option<Id>,
}

/// The layout row the call works on, at the call's place: of the one the call is for, or of the dispatch child it
/// is made in. Keyed by its reader, the row goes with the erase of that person or agent.
fn key(call: &Call<'_>) -> RowKey {
    key_at(call, &call.cx.place, call.child_run())
}

/// The layout row at `place` of the dispatch child `child`; without one, of the one the call is for. A child's
/// row is its agent's, whoever the call is for: the seat that reads the board for the child acts as a pack.
fn key_at(call: &Call<'_>, place: &Place, child: Option<Id>) -> RowKey {
    let own = call.child.as_ref().filter(|own| Some(own.child) == child);
    let reader = own.map_or(call.cx.for_whom.id, |own| own.agent);
    board_layout_key(reader, place, child)
}

/// The stored row at `key`, when one is there that this build reads.
fn stored(call: &Call<'_>, key: &RowKey) -> Option<LayoutRow> {
    call.own_row(key).and_then(|row| row.read_in_form::<LayoutRow>().ok())
}

/// The reader's own layout row; `None`: the reader has set no layout, and renders under the Owner's default. A
/// dispatch child always has one: until an edit of its own is stored, the layout it starts with, stored nowhere.
pub(crate) fn row(call: &Call<'_>) -> Option<LayoutRow> {
    let Some(child) = &call.child else { return stored(call, &key(call)) };
    let (key, seed) = started_from(call, child).fork_seed(child.agent, call.cx.place, child.child);
    let first = || LayoutRow { applied: seed.kept_rows_seen_by(call.view), ..LayoutRow::default() };
    Some(stored(call, &key).unwrap_or_else(first))
}

/// The layout bound to `child` when it was opened; the Owner's default in force when none is bound at this place.
fn started_from(call: &Call<'_>, child: &ChildLayout) -> Layout {
    let bound = child.seed.as_ref().and_then(|seed| match seed {
        LayoutSeed::Applied(stored) => form::decode::<Layout>(stored).ok(),
        LayoutSeed::Default(value) => Some(of_setting(Some(value))),
    });
    bound.unwrap_or_else(|| of_setting(call.cx.settings.get(&keys::LAYOUT_DEFAULT)))
}

/// A layout as a Setting holds it (`board.layout.default`, `board.layout.override`): a Map from a section key to
/// a Map with `share` (percent) and `folded`. A value that breaks a rule of the layout reads as no layout.
pub(crate) fn of_setting(value: Option<&Value>) -> Layout {
    let mut layout = Layout::default();
    for (key, section) in value.and_then(Value::as_map).into_iter().flatten() {
        let Some(section) = section.as_map() else { continue };
        let share_pct = section.get("share").and_then(Value::as_int).map(|share| share.clamp(0, 255) as u8);
        let fold = section.get("folded").and_then(Value::as_bool).unwrap_or(false).then(SectionFold::default);
        if share_pct.is_some() || fold.is_some() {
            layout.sections.insert(key.clone(), SectionLayout { share_pct, fold, filter: None });
        }
    }
    if layout.validate().is_ok() { layout } else { Layout::default() }
}

/// The layout a frame renders under: the Owner's override laid, section by section, over the reader's own layout
/// (or over the Owner's default when the reader has set none).
pub(crate) fn rendered_under(own: Layout, laid_over: &Layout) -> Layout {
    let mut layout = own;
    layout.sections.extend(laid_over.sections.iter().map(|(key, section)| (key.clone(), section.clone())));
    layout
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
    let mut row = row(call).unwrap_or_default();
    if edits.edits.len() > EDITS_PER_CALL_MAX || row.staged.len() + edits.edits.len() > EDITS_STAGED_MAX {
        return Err(refused("more edits than one call stages (64) or than may wait (256)"));
    }
    // A fold's note is the agent's own words, and no erase reaches a layout row yet: it is not kept.
    if edits.edits.iter().any(|edit| matches!(edit, LayoutEdit::Fold { note: Some(_), .. })) {
        return Err(refused("a fold's note is not kept yet: name the fold without a note"));
    }
    if row.staged.is_empty() {
        row.staged_during = kept::last_turn(call);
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

/// The batch that makes the applied edits the layout in force, by the build of `frame`; a fold that just applied
/// keeps the counts the build saw as its baseline.
pub(crate) fn applied(call: &Call<'_>, layout: Layout, seen: &BTreeMap<String, FoldCounts>, frame: Id) -> Result<Batch, Refusal> {
    put(call, &LayoutRow { applied: layout.with_fold_baselines(seen), staged: Vec::new(), staged_during: None, applied_by: Some(frame) })
}

/// The batch that takes back what the build of `frame` applied at `place` (the frame row's own place, which is the
/// call's or inside it), to the layout of `child` when the frame was built in one: the layout row as it stood
/// before that build, with the edits staged since waiting after its own. Nothing when a later build applied edits:
/// the layout in force is then that later build's.
pub(crate) fn taken_back(
    call: &Call<'_>,
    frame: Id,
    mut before: LayoutRow,
    place: Place,
    child: Option<Id>,
) -> Result<Batch, Refusal> {
    let key = key_at(call, &place, child);
    match stored(call, &key) {
        Some(now) if now.applied_by == Some(frame) => {
            before.staged.extend(now.staged);
            Ok(Batch::new().put(Draft::in_form(key, kinds::LAYOUT, place, &before).map_err(|_| unreadable("the layout row"))?))
        }
        _ => Ok(Batch::new()),
    }
}
