//! The layout's rows: one agent's layout at a place, and the edits that wait for the next turn.

use super::{Call, kept, legacy_shape, unreadable, view};
use crate::forms::{LayoutCall, LayoutEdit, LayoutStaged};
use crate::layout::{FoldCounts, Layout, SectionFold, SectionLayout};
use core_pack_api::decls::setting::Value;
use crate::{keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::body::{
    AppliedView, ChildLayout, LayoutSeed, NextLayout, board_layout_key,
};
use core_pack_api::rows::form;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The most edits one call stages, and the most that wait: ceilings in code.
pub const EDITS_PER_CALL_MAX: usize = 64;
pub const EDITS_STAGED_MAX: usize = 256;

/// The most states of the past a row keeps for the turns that are still open: a ceiling in code. Past it the oldest go,
/// and a turn older than those that are left goes on with the oldest of them.
const EARLIER_MAX: usize = 8;

/// The stored form of a `board.layout` row. It holds keys, shares and state tokens, and the views of the reader's own
/// with their words: a row that takes in a view opened from other rows names those as its sources ([`put_from`]).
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
    /// The reader's own views as they are applied.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<AppliedView>,
    /// What the waiting edits make, where one is of a view or was made in an agent run: a run only peeks, so it is told
    /// here what its next turn is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<NextLayout<Layout>>,
    /// What stood before the last edit, the oldest first and each with the moment it was made: a turn opened since then
    /// goes on with it, whatever is edited while it runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<NextLayout<Layout>>,
}

impl LayoutRow {
    /// Puts what waits, when something does, with what stood before.
    fn pass_on(&mut self) {
        let Some(next) = self.next.take() else {
            return;
        };
        if self.earlier.is_empty() {
            self.earlier.push(NextLayout {
                at: Moment(0),
                run: None,
                layout: self.applied.clone(),
                views: self.views.clone(),
            });
        }
        self.earlier.push(next);
        let over = self.earlier.len().saturating_sub(EARLIER_MAX);
        self.earlier.drain(..over);
    }

    /// From now on `next` waits.
    fn wait_with(&mut self, next: NextLayout<Layout>) {
        self.pass_on();
        self.next = Some(next);
    }

    /// What a turn opened at `opened` is shown, from its first request to its last: the last state made before it.
    /// `None`: the one in force.
    fn shown_to(&self, opened: Moment) -> Option<&NextLayout<Layout>> {
        let made_before = |state: &NextLayout<Layout>| state.at < opened;
        if self.next.is_none() && self.earlier.last().is_none_or(made_before) {
            return None;
        }
        let mut states = self.earlier.iter().chain(&self.next).rev();
        let found = states.find(|state| made_before(state));
        found.or(self.earlier.first())
    }
}

/// What of a reader's layout row one frame is drawn from.
pub(crate) struct InForce {
    /// The reader's own layout as the row holds it.
    pub own: Layout,
    /// The same, or `None` for a reader who has set none and is shown the Owner's default.
    pub layout: Option<Layout>,
    pub views: Vec<AppliedView>,
    /// This build makes the edits that waited the ones in force.
    pub applies: bool,
    /// What stood before them, for the turns that are open.
    earlier: Vec<NextLayout<Layout>>,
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

/// Only use a personal layout to render a frame if all readers see its inputs.
/// Leave edits waiting when it is withheld; editing and undo still read the
/// actual row. A dispatch child's bound seed is not a personal default.
pub(crate) fn for_frame(call: &Call<'_>) -> Option<LayoutRow> {
    if call.child.is_some() {
        return row(call);
    }
    let row = call.view.get_for_display(&key(call))?;
    if !row.place.is_inside(&call.cx.place) {
        return None;
    }
    row.read_in_form().ok()
}

/// The reader's own layout row; `None`: the reader has set no layout, and renders under the Owner's default. A
/// dispatch child always has one: until an edit of its own is stored, the layout it starts with, stored nowhere.
fn row(call: &Call<'_>) -> Option<LayoutRow> {
    let Some(child) = &call.child else { return stored(call, &key(call)) };
    let (key, seed) = started_from(call, child).fork_seed(child.agent, call.cx.place, child.child);
    let views = child_views(&call.child);
    let first = || LayoutRow {
        applied: seed.kept_rows_seen_by(call.view),
        views,
        ..LayoutRow::default()
    };
    Some(stored(call, &key).unwrap_or_else(first))
}

/// The views a dispatch child has from the one that opened it.
fn child_views(child: &Option<ChildLayout>) -> Vec<AppliedView> {
    let views = child.iter().flat_map(|child| child.views.iter().cloned());
    views.collect()
}

/// The layout bound to `child` when it was opened; the Owner's default in force when none is bound at this place.
fn started_from(call: &Call<'_>, child: &ChildLayout) -> Layout {
    let bound = child.seed.as_ref().and_then(|seed| match seed {
        LayoutSeed::Applied(stored) => form::decode::<Layout>(stored).ok(),
        LayoutSeed::Default(value) => Some(of_setting(Some(value))),
    });
    bound.unwrap_or_else(|| of_setting(Some(&legacy_shape::in_force(call.core, &keys::LAYOUT_DEFAULT))))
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

fn drafted(call: &Call<'_>, row: &LayoutRow) -> Result<Draft, Refusal> {
    let draft = Draft::in_form(key(call), kinds::LAYOUT, call.cx.place, row);
    draft.map_err(|_| unreadable("the layout row"))
}

fn put(call: &Call<'_>, row: &LayoutRow) -> Result<Batch, Refusal> {
    Ok(Batch::new().put(drafted(call, row)?))
}

/// [`put`] of a row that takes in a view opened from `sources`: it names them, so an erase of one takes the row with the
/// view. A later put leaves them as they stand.
fn put_from(call: &Call<'_>, row: &LayoutRow, sources: &[RowKey]) -> Result<Batch, Refusal> {
    if sources.is_empty() {
        return put(call, row);
    }
    let (kind, draft) = (call.kind(&kinds::LAYOUT), drafted(call, row)?);
    call.core.memory().put_table_row(call.view, kind, &call.writer(), draft, sources)
}

/// The row as an act of the agent run `run` finds it. What waited since an earlier run is in force: the turn of `run`
/// was opened after it was asked for, and was shown it.
fn settled(mut row: LayoutRow, run: Option<Id>) -> LayoutRow {
    let earlier =
        |next: &NextLayout<Layout>| next.run.is_some() && run.is_some() && next.run != run;
    if row.next.as_ref().is_some_and(earlier)
        && let Ok(applied) = with_staged(&row)
    {
        row.pass_on();
        let earlier = row.earlier;
        let views = earlier.last().map_or(row.views, |last| last.views.clone());
        return LayoutRow { applied, views, earlier, ..LayoutRow::default() };
    }
    row
}

/// `board.layout.set`: the edits wait; nothing of the layout or of a view in force changes.
pub(crate) fn stage(call: &Call<'_>, asked: LayoutCall) -> Result<(LayoutStaged, Batch), Refusal> {
    let run = call.core.agent_run().map(|run| run.id);
    let mut row = settled(row(call).unwrap_or_default(), run);
    let edits = asked.plain;
    if edits.edits.len() > EDITS_PER_CALL_MAX || row.staged.len() + edits.edits.len() > EDITS_STAGED_MAX {
        return Err(refused("more edits than one call stages (64) or than may wait (256)"));
    }
    // A fold's note is the agent's own words: it is not kept yet.
    if edits.edits.iter().any(|edit| matches!(edit, LayoutEdit::Fold { note: Some(_), .. })) {
        return Err(refused("a fold's note is not kept yet: name the fold without a note"));
    }
    if row.staged.is_empty() && row.next.is_none() {
        row.staged_during = kept::last_turn(call);
    }
    row.staged.extend(edits.edits);
    let layout = with_staged(&row)?;
    let (mut batch, mut opened_from) = (Batch::new(), Vec::new());
    if asked.view.is_some() || run.is_some() || row.next.is_some() {
        let next = row.next.as_ref().map(|next| &next.views);
        let mut views = next.unwrap_or(&row.views).clone();
        if let Some(edits) = &asked.view {
            let (staged, from, written) = view::staged(call, &views, edits)?;
            views.retain(|view| view.kind != staged.kind);
            views.push(staged);
            (batch, opened_from) = (written, from);
        }
        let at = call.cx.at;
        row.wait_with(NextLayout { at, run, layout, views });
        // An erased view leaves the row with the next edit.
        let of_before = row.earlier.iter_mut().map(|state| &mut state.views);
        for views in of_before.chain([&mut row.views]) {
            views.retain(|own| view::stands(call, own));
        }
    }
    let of_views = row.next.iter().flat_map(|next| &next.views);
    let of_views = of_views.map(|next| view::waiting(call, &row.views, next));
    let of_views = of_views.sum::<Result<usize, Refusal>>()?;
    let staged = u32::try_from(row.staged.len() + of_views).unwrap_or(u32::MAX);
    Ok((LayoutStaged { staged }, batch.and(put_from(call, &row, &opened_from)?)))
}

/// What of the reader's row a frame is drawn from. A keeping build is shown the waiting edits, and applies them, at the
/// first build of a turn other than the one they were staged in. A peek applies none; the one a model call is made with
/// names when its turn was `opened`, and is shown those that were made before.
pub(crate) fn in_force(row: Option<&LayoutRow>, keeps: bool, turn: &Option<RowKey>, opened: Option<Moment>) -> InForce {
    let Some(row) = row else {
        return InForce {
            own: Layout::default(),
            layout: None,
            views: Vec::new(),
            applies: false,
            earlier: Vec::new(),
        };
    };
    let waits = !row.staged.is_empty() || row.next.is_some();
    let their_turn = keeps && waits && (turn.is_none() || turn != &row.staged_during);
    let applied = their_turn.then(|| with_staged(row).ok()).flatten();
    let applies = applied.is_some();
    let opened = opened.filter(|_| !keeps);
    let shown = opened.and_then(|opened| row.shown_to(opened));
    let (own, views) = match (applied, shown) {
        (Some(layout), _) => {
            let next = row.next.as_ref().map(|next| &next.views);
            (layout, next.unwrap_or(&row.views))
        }
        (None, Some(state)) => (state.layout.clone(), &state.views),
        (None, None) => (row.applied.clone(), &row.views),
    };
    // A row that was only ever written for a view holds no layout of the reader's own.
    let of_a_view = row.staged.is_empty() && (!row.views.is_empty() || row.next.is_some());
    let layout = (!of_a_view || !own.sections.is_empty()).then(|| own.clone());
    let mut past = row.clone();
    past.pass_on();
    InForce { own, layout, views: views.clone(), applies, earlier: past.earlier }
}

/// The batch that makes the applied edits the layout in force, by the build of `frame`; a fold that just applied
/// keeps the counts the build saw as its baseline.
pub(crate) fn applied(call: &Call<'_>, now: InForce, seen: &BTreeMap<String, FoldCounts>, frame: Id) -> Result<Batch, Refusal> {
    let InForce { own, views, earlier, .. } = now;
    let applied = own.with_fold_baselines(seen);
    put(call, &LayoutRow { applied, applied_by: Some(frame), views, earlier, ..LayoutRow::default() })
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
            if now.next.is_some() {
                (before.next, before.earlier) = (now.next, now.earlier);
            }
            let layout = with_staged(&before).unwrap_or_else(|_| before.applied.clone());
            if let Some(next) = &mut before.next {
                next.layout = layout;
            }
            Ok(Batch::new().put(Draft::in_form(key, kinds::LAYOUT, place, &before).map_err(|_| unreadable("the layout row"))?))
        }
        _ => Ok(Batch::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    const TRIAL_RUN: Purpose = Purpose::new("board.trial.run");

    /// What befalls a reader's layout: a run of theirs opens, or an edit is made in one of the runs or by hand.
    #[derive(Clone, Copy, Debug)]
    enum Event {
        Opens,
        Edit { by: Option<usize> },
    }

    fn event() -> impl Strategy<Value = Event> {
        let edit = proptest::option::of(0..3_usize).prop_map(|by| Event::Edit { by });
        prop_oneof![Just(Event::Opens), edit]
    }

    proptest! {
        /// A turn is shown one layout from its first request to its last, whoever edits it meanwhile, and that one is
        /// what every edit before it made.
        #[test]
        fn a_turn_goes_on_with_what_it_was_first_shown(
            events in proptest::collection::vec(event(), 1..EARLIER_MAX),
        ) {
            let shown = |row: &LayoutRow, opened: Moment| {
                in_force(Some(row), false, &None, Some(opened)).own
            };
            let mut row = LayoutRow::default();
            let mut runs: Vec<(Moment, Layout)> = Vec::new();
            for (number, event) in (1_u8..).zip(events) {
                let at = Moment(u64::from(number));
                match event {
                    Event::Opens => {
                        let first = shown(&row, at);
                        prop_assert_eq!(&first, &with_staged(&row).expect("sound edits"));
                        runs.push((at, first));
                    }
                    Event::Edit { by } => {
                        let by = by.filter(|by| *by < runs.len());
                        let id = |by: usize| Id::of(TRIAL_RUN, &[&by.to_be_bytes()]);
                        let run = by.map(id);
                        row = settled(row, run);
                        row.staged.push(LayoutEdit::Share {
                            section: "tasks".into(),
                            percent: Some(number),
                        });
                        let (layout, views) = (with_staged(&row).expect("sound edits"), Vec::new());
                        row.wait_with(NextLayout { at, run, layout, views });
                    }
                }
                for (opened, first) in &runs {
                    prop_assert_eq!(&shown(&row, *opened), first);
                }
            }
        }
    }
}
