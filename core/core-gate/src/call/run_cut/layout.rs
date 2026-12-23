//! The layout a dispatch child starts with: the context board's, as it stood when the child was
//! opened, bound to that child in the commit that opens it.
//!
//! The Gate keeps the seed in a row of its own, keyed by the child run, and never writes it again:
//! what the parent changes later reaches no child. It reads the parent's layout row as the board
//! would in the spawning act (that act's readers, inside the parent's cut) and copies the applied
//! layout and the applied views alone: no waiting edit, no frame, no pin, no count made from the
//! parent's rows. An edit made before the run that spawns was opened waits no more: that run was shown
//! it. Nothing here refuses: with no board, or no layout that can be read, the child opens all the same.

pub(super) mod view_seed;

use super::{ActiveCut, apply_sight, spawn};
use crate::judge::Judged;
use crate::kinds::{KIND_RUN_LAYOUT, TABLE_RUN_LAYOUT};
use crate::types::ReadState;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::setting::Value;
use core_pack_api::body::{AppliedView, ChildLayout, LayoutSeed, NextLayout, board_layout_key};
use core_rows::form;
use core_rows::memory::TABLE_ENTITY;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The pack whose layouts these are: the one pack that is told of a seed.
pub(crate) const BOARD_PACK: Name = Name::new("board");
const KEY_LAYOUT_DEFAULT: Name = Name::new("board.layout.default");

/// The seed of one dispatch child, as it is kept from the child's opening on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RunLayout {
    child: Id,
    /// The child's agent: the reader the seed is kept for.
    agent: Id,
    /// Where the child was opened: the seed is of this place alone.
    place: Place,
    /// Everyone whose own layout the seed was made from, the parents of the parent included.
    made_from: BTreeSet<Id>,
    seed: LayoutSeed,
    /// The applied views, as the parent's row held them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    views: Vec<AppliedView>,
}

// The stored form of a `board.layout` row (read-only Gate decoder, no dependency on the pack's
// crate). The strict reader takes no row with a part it does not know, so every part stands here;
// only what is applied is used. `packs/pack-context-board/tests/fork_layout.rs` holds the two forms equal.
#[derive(Serialize, Deserialize)]
struct LayoutRow {
    applied: Layout,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    staged: Vec<LayoutEdit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    staged_during: Option<RowKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    applied_by: Option<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    views: Vec<AppliedView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next: Option<NextLayout<Layout>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    earlier: Vec<NextLayout<Layout>>,
}

impl LayoutRow {
    /// The layout and the views a run opened at `opened` is shown, by the board's own rule (`LayoutRow::shown_to` in
    /// its pack): the last state made before it; what was made since, or in the run itself, waits. An act in no run
    /// finds the one in force.
    fn in_force(self, opened: Option<Moment>) -> (Layout, Vec<AppliedView>) {
        let now = (self.applied, self.views);
        let Some(opened) = opened else { return now };
        let made_before = |state: &NextLayout<Layout>| state.at < opened;
        // Nothing waits, and the last edit was made before: what it made is in force.
        if self.next.is_none() && self.earlier.last().is_none_or(made_before) {
            return now;
        }
        let first = (!self.earlier.is_empty()).then_some(0);
        let mut states = self.earlier;
        states.extend(self.next);
        match states.iter().rposition(made_before).or(first) {
            Some(at) => {
                let state = states.swap_remove(at);
                (state.layout, state.views)
            }
            None => now,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Layout {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    sections: BTreeMap<String, SectionLayout>,
}

#[derive(Serialize, Deserialize)]
struct SectionLayout {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    share_pct: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fold: Option<SectionFold>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    filter: Option<SectionFilter>,
}

#[derive(Serialize, Deserialize)]
struct SectionFold {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keep: Vec<RowKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    baseline: Option<FoldBaseline>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    section_baselines: BTreeMap<String, FoldBaseline>,
}

#[derive(Serialize, Deserialize)]
struct FoldBaseline {
    total: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    counts: BTreeMap<String, u64>,
}

#[derive(Serialize, Deserialize)]
struct SectionFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    who: Option<WhoFilter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    status: Vec<String>,
}

#[derive(Serialize, Deserialize)]
enum WhoFilter {
    Mine,
    Actor(Id),
    Class(ActorClass),
    Group(Id),
}

#[derive(Serialize, Deserialize)]
enum ActorClass {
    Human,
    Agent,
    System,
}

#[derive(Serialize, Deserialize)]
enum LayoutEdit {
    Share {
        section: String,
        percent: Option<u8>,
    },
    Fold {
        section: String,
        note: Option<String>,
        keep: Vec<RowKey>,
    },
    Unfold {
        section: String,
    },
    Filter {
        section: String,
        who: Option<WhoFilter>,
        status: Vec<String>,
    },
    Reset {
        section: String,
    },
}

impl Layout {
    /// The layout as a child may be handed it, in the stored form: a fold's counts were made from the
    /// rows its writer sees, and its note is the writer's own words, so neither is copied.
    fn seed(mut self) -> Option<LayoutSeed> {
        for section in self.sections.values_mut() {
            if let Some(fold) = &mut section.fold {
                fold.note = None;
                fold.baseline = None;
                fold.section_baselines.clear();
            }
        }
        form::encode(&self).ok().map(LayoutSeed::Applied)
    }
}

fn seed_key(child: Id) -> RowKey {
    RowKey::by_id(TABLE_RUN_LAYOUT, child)
}

/// The seed bound to the run of `cut` at `place`; `None` when that run is no dispatch child, or was
/// opened with no board or at another place.
fn bound(view: &dyn View, cut: &ActiveCut, place: &Place) -> Option<RunLayout> {
    cut.record.spawn.as_ref()?;
    let row = view.get(&seed_key(cut.record.run_id))?;
    let bound: RunLayout = row.read_in_form().ok()?;
    (bound.agent == cut.record.agent && bound.place == *place).then_some(bound)
}

/// The layout and the views of a reader, or of the run of its that is given, as the act finds them at its place; `None`:
/// it has set none, or they do not read.
fn made_by(
    read: &ReadState,
    judged: &Judged,
    parent: Option<&ActiveCut>,
    (reader, run): (Id, Option<Id>),
) -> Option<(Layout, Vec<AppliedView>)> {
    let view = apply_sight(judged.callers_view(read, Some(&BOARD_PACK)), parent);
    let row = view.get(&board_layout_key(reader, &judged.input.place, run))?;
    let row: LayoutRow = row.read_in_form().ok()?;
    Some(row.in_force(parent.map(|cut| cut.record.opened_at)))
}

/// The batch that binds its start layout to a child that is being opened: the applied layout, at the
/// child's place, of the run it is opened in when that is a dispatch child itself (its own choice,
/// else the seed it started with), and of the `starter` otherwise; with no such layout, the board's
/// default in force there. With no active board nothing is bound. For a fresh opening only: a repeated
/// spawn binds nothing again.
pub(crate) fn bind(
    read: &ReadState,
    judged: &Judged,
    parent: Option<&ActiveCut>,
    starter: Id,
    child: Id,
    agent: Id,
) -> Batch {
    if spawn::verify_active_pack(read, &BOARD_PACK).is_err() {
        return Batch::new();
    }
    let place = judged.input.place;
    let fork = parent.filter(|cut| cut.record.spawn.is_some());
    let (reader, run) = fork.map_or((starter, None), |cut| {
        (cut.record.agent, Some(cut.record.run_id))
    });
    let own = made_by(read, judged, parent, (reader, run));
    let (own, views) = own.map_or((None, Vec::new()), |(layout, views)| (layout.seed(), views));
    let handed = fork.and_then(|cut| bound(&read.snapshot, cut, &place));
    let mut made_from = handed
        .as_ref()
        .map(|handed| handed.made_from.clone())
        .unwrap_or_default();
    let views = match &handed {
        Some(handed) if own.is_none() => handed.views.clone(),
        _ => views,
    };
    if own.is_some() {
        made_from.insert(reader);
    }
    let seed = own
        .or(handed.map(|handed| handed.seed))
        .or_else(|| default_in_force(read, judged, agent).map(LayoutSeed::Default));
    let Some(seed) = seed else {
        return Batch::new();
    };
    let key = seed_key(child);
    let row = RunLayout {
        child,
        agent,
        place,
        made_from,
        seed,
        views,
    };
    match Draft::in_form(key.clone(), KIND_RUN_LAYOUT, place, &row) {
        Ok(draft) => Batch::new().expect(key, Expected::Absent).put(draft),
        Err(_) => Batch::new(),
    }
}

/// The Owner's default layout at the act's place, as a call of the board by `agent` would have it: a
/// field of the board's preset with the edits of it at the places around, under the name it had as a
/// Setting.
fn default_in_force(read: &ReadState, judged: &Judged, agent: Id) -> Option<Value> {
    let at = core_setting::ReadAt {
        chain: judged.power.chain.clone(),
        person: Some(agent),
        machine: Some(read.machine),
        ..core_setting::ReadAt::vault()
    };
    let keys = &read.tables.keys;
    let decided = core_setting::value_in_force(&read.snapshot, keys, &KEY_LAYOUT_DEFAULT, &at);
    Some(decided.ok()?.value)
}

/// What the board is told for an act made at `place` in the run of `cut`: the child, its agent, the
/// seed bound there, and what the child's opening changes of it. `None`: that run is no dispatch child.
pub(crate) fn told(view: &dyn View, cut: &ActiveCut, place: &Place) -> Option<ChildLayout> {
    cut.record.spawn.as_ref()?;
    let bound = bound(view, cut, place);
    let (seed, views) = bound.map_or((None, Vec::new()), |bound| (Some(bound.seed), bound.views));
    Some(ChildLayout {
        child: cut.record.run_id,
        agent: cut.record.agent,
        seed,
        views,
        context: view_seed::told(view, cut, place),
    })
}

/// The batch that takes the seeds which go with the rows a commit erases: a person or an agent takes
/// the seeds kept for them and the seeds made from their layout, as the board's own rows go with
/// their reader. A seed this build cannot read names nobody it can check, and goes too.
pub(crate) fn erased_with(view: &dyn View, erased: &[RowKey]) -> Batch {
    let gone: BTreeSet<Id> = erased
        .iter()
        .filter(|row| row.table == TABLE_ENTITY)
        .filter_map(|row| Id::from_stored(&row.key))
        .collect();
    if gone.is_empty() {
        return Batch::new();
    }
    view.scan(&TABLE_RUN_LAYOUT, &[])
        .into_iter()
        .filter(|(_, row)| {
            row.read_in_form::<RunLayout>().map_or(true, |seed| {
                gone.contains(&seed.agent) || !gone.is_disjoint(&seed.made_from)
            })
        })
        .fold(Batch::new(), |batch, (key, _)| {
            batch.delete(RowKey::new(TABLE_RUN_LAYOUT, key))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_child_has_the_layout_the_run_that_spawns_it_was_shown() {
        let layout = |share: u8| {
            let section = SectionLayout {
                share_pct: Some(share),
                fold: None,
                filter: None,
            };
            Layout {
                sections: BTreeMap::from([("tasks".to_owned(), section)]),
            }
        };
        let made = |at: u8| NextLayout {
            at: Moment(u64::from(at)),
            run: None,
            layout: layout(at),
            views: Vec::new(),
        };
        let share_for = |opened: Option<u64>, waits: bool| {
            let row = LayoutRow {
                applied: layout(99),
                staged: Vec::new(),
                staged_during: None,
                applied_by: None,
                views: Vec::new(),
                next: waits.then(|| made(30)),
                earlier: vec![made(1), made(10), made(20)],
            };
            let (shown, _) = row.in_force(opened.map(Moment));
            shown.sections["tasks"].share_pct
        };
        // In no run, one opened before every edit that is still known, two between, and one after them all.
        let opened = [None, Some(1), Some(15), Some(25), Some(35)];
        let waiting = opened.map(|opened| share_for(opened, true));
        assert_eq!(waiting, [Some(99), Some(1), Some(10), Some(20), Some(30)]);
        let applied = opened.map(|opened| share_for(opened, false));
        assert_eq!(applied, [Some(99), Some(1), Some(10), Some(99), Some(99)]);
    }
}
