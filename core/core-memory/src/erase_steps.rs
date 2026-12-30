//! The erase's life to its end on one machine, as values for the Gate's `tick` (third pass;
//! G7-tick: "as built, an erase never completes": nothing drained `memory.erase.sweep` and
//! `memory.erase.carry`). One function per marker says what the tick must do with it, so the tick
//! needs no knowledge of Memory's inside: it commits [`EraseStep::batch`] once
//! [`EraseStep::needs`] is met, clears the marker in the same commit when [`EraseStep::done`],
//! hands [`EraseStep::retire`] to Secret, and has Replica confirm when
//! [`EraseStep::confirm_here`].
//!
//! | Marker | Written by | Step |
//! |---|---|---|
//! | `memory.erase.purge` | `erase_begin` | [`purge_step`] |
//! | `memory.erase.sweep` | `purge` | [`sweep_step`]: moves the stage to "complete on this machine" |
//! | `memory.erase.sweep_arrived` | `erase_arrived` | [`sweep_step`]: moves no stage |
//! | `memory.erase.carry` | `purge` | [`carry_step`], with Replica's and Machine's facts |
//!
//! And [`erase_progress`]: the report an erase owes the owner (DESIGN.md, "What a bare node can
//! do", item 5: "reported complete only when every machine that held the bytes has confirmed").

use crate::keys::row_of_erase_marker;
use crate::life::PresenceState;
use crate::life::PresenceState as PS;
use crate::marks::{erase_case, mark_row, presence, swept_draft, swept_here, swept_key, swept_record};
use crate::moves::{close_erase_case, confirm_erase, purge, sweep_done};
use crate::shapes::WriteContext;
use crate::words;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_rows::store::{Batch, Expected, Marker, RowKey, View};
use std::collections::BTreeSet;

/// What must be true on this machine before a step's batch is committed, or why there is nothing
/// to commit yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    /// Nothing: commit the batch now.
    Nothing,
    /// The Store must have scrubbed its old carriers through this commit number (card T11: the
    /// journal compacted, unused blob files removed, the second engine's file copied anew), so
    /// that nothing it wrote before the purge is kept on this machine. The Gate scrubs, then asks
    /// [`sweep_step_scrubbed`] with what the scrub left, and commits that batch.
    // TRIAL[memory-19]: Memory names no carrier itself; which carriers there are and what a scrub reaches is the Store's (`old_carriers`, `scrub`), handed in as names.
    StoreImageThrough(u64),
    /// Nothing to commit yet: the purge comes first (its own marker drains it).
    Purge,
    /// Nothing to commit yet: this machine's sweep comes first (its own marker drains it).
    Sweep,
    /// Nothing to commit yet: the mark of the row the erase was asked for has not arrived here.
    AskedRowsMark,
    /// Nothing to commit yet: more confirmations of the machines that held the bytes must come in
    /// (Replica carries the erase on and keeps them), or the machines that never confirm must be
    /// removed (Machine).
    Confirmations,
}

/// What the Gate's `tick` does with one marker of an erase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EraseStep {
    /// What to commit once [`EraseStep::needs`] is met. A batch refused as stale is built again
    /// at a later tick.
    pub batch: Batch,
    /// The marker's work ends with this batch: clear the marker in the same commit.
    pub done: bool,
    pub needs: Needs,
    /// The rows whose keys must be retired (Secret) once the commit lands.
    pub retire: Vec<RowKey>,
    /// After the commit, this machine confirms the erase of the bytes it held (Replica's
    /// `confirm_here`): its own sweep is done.
    pub confirm_here: bool,
}

impl EraseStep {
    /// Apply exact rank-1 unlearning for every row retired by this erase step
    /// (`self.retire`) to an in-memory `PartitionedPhysicsIndex`.
    pub fn apply_physics_erase(&self, index: &mut crate::index::PartitionedPhysicsIndex) -> usize {
        index.erase_exact_rows(&self.retire)
    }

    fn now(batch: Batch, done: bool) -> EraseStep {
        EraseStep { batch, done, needs: Needs::Nothing, retire: Vec::new(), confirm_here: false }
    }
    fn waits(needs: Needs) -> EraseStep {
        EraseStep { batch: Batch::new(), done: false, needs, retire: Vec::new(), confirm_here: false }
    }
}

/// What Replica and Machine know of the machines that held the erased bytes, handed to
/// [`carry_step`] (values, not handles: step 2, 4.1 rule 2).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HolderFacts {
    /// Every machine that held the bytes, this one included (Replica's carrier record,
    /// `core_replica::erase_progress(..).holders`). Empty: not known yet.
    pub held_by: BTreeSet<Id>,
    /// The machines whose confirmation Replica holds (`core_replica::confirmations`).
    pub confirmed: BTreeSet<Id>,
    /// The machines removed from the vault (Machine).
    pub removed: BTreeSet<Id>,
}

fn no_erase() -> Refusal {
    Refusal::new(words::NO_SUCH_ERASE, "the marker names no erase this step drains")
}

fn asked_of(marker: &Marker, works: &[core_base::register::Name]) -> Result<RowKey, Refusal> {
    if !works.contains(&marker.work) {
        return Err(no_erase());
    }
    row_of_erase_marker(&marker.key).ok_or_else(no_erase)
}

/// `memory.erase.purge`: the purge, tried again at every tick until it lands (ME-12). Clears the
/// marker in the purge's own commit; the keys of every row the erase reached are retired after it
/// (table 1.5: "The keys of kept copies are retired"). A purge that already landed is done.
// CHOICE[C36]: an owed purge is tried again at open and at tick until it lands; the Gate drains the marker.
pub fn purge_step(view: &dyn View, cx: &WriteContext, marker: &Marker) -> Result<EraseStep, Refusal> {
    let asked = asked_of(marker, &[words::WORK_ERASE_PURGE])?;
    let (stage, case) = erase_case(view, &asked).ok_or_else(no_erase)?;
    if stage != PS::EraseBegun {
        return Ok(EraseStep::now(Batch::new(), true));
    }
    let mut step = EraseStep::now(purge(view, cx, &asked)?, true);
    step.retire = case.reach;
    Ok(step)
}

/// `memory.erase.sweep` (owed by the purge where the erase was asked) and
/// `memory.erase.sweep_arrived` (owed by `crate::erase_arrived` where it arrived): the sweep of
/// this machine's old carriers. The batch records the sweep here (a row that stays on this
/// machine) and, for `memory.erase.sweep` at the stage "erased, sweep owed", moves the erase to
/// "complete on this machine" (`crate::sweep_done`; table 1.5). It is committed once the Store
/// holds an image through this view's last commit, which holds the purge or the arrival; then this
/// machine confirms. A sweep already recorded here is done.
// TRIAL[memory-20]: the stage "complete on this machine" sits on the asked row's mark, which travels and merges by the further stage; so it moves only by the sweep of the machine that purged, and each machine's own sweep is a local row.
// TRIAL[join-T11]: stays until the Gate's sweep calls the Store's scrub and `sweep_step_scrubbed`; a sweep recorded through here says nothing of what the scrub left.
pub fn sweep_step(view: &dyn View, cx: &WriteContext, marker: &Marker) -> Result<EraseStep, Refusal> {
    sweep_step_scrubbed(view, cx, marker, &[])
}

/// [`sweep_step`] after the Store's scrub: `left` names what the scrub could not reach on this
/// machine, and is written into the record of the sweep, from which the erase's report reads it
/// ([`EraseProgress::left`]). With this commit the erase is ERASED HERE (card T11's second state);
/// this machine confirms after it, never in the commit in which the erase arrived (ME-6).
pub fn sweep_step_scrubbed(view: &dyn View, cx: &WriteContext, marker: &Marker, left: &[String]) -> Result<EraseStep, Refusal> {
    let asked = asked_of(marker, &[words::WORK_ERASE_SWEEP, words::WORK_ERASE_SWEEP_ARRIVED])?;
    if swept_here(view, &asked) {
        return Ok(EraseStep::now(Batch::new(), true));
    }
    let Some(mark) = mark_row(view, &asked) else {
        return if marker.work == words::WORK_ERASE_SWEEP_ARRIVED { Ok(EraseStep::waits(Needs::AskedRowsMark)) } else { Err(no_erase()) };
    };
    if !presence(view, &asked).is_some_and(PS::is_erase) {
        return Err(no_erase());
    }
    let mut batch = Batch::new().expect(swept_key(&asked), Expected::Absent).put(swept_draft(&asked, mark.place.world, cx.at, left));
    if marker.work == words::WORK_ERASE_SWEEP {
        match erase_case(view, &asked).map(|(stage, _)| stage) {
            Some(PS::EraseBegun) => return Ok(EraseStep::waits(Needs::Purge)),
            Some(PS::ErasedSweepOwed) => batch = batch.and(sweep_done(view, cx, &asked)?),
            _ => {}
        }
    }
    Ok(EraseStep { batch, done: true, needs: Needs::StoreImageThrough(view.seq()), retire: Vec::new(), confirm_here: true })
}

/// `memory.erase.carry`: what Memory folds of what Replica carries. Replica's own work on this
/// marker (`core_replica::carry_erase`: the marks sent to every machine that held the bytes) is
/// beside it. Each step folds ONE confirmation that Replica holds into the case (one machine per
/// commit, so two never write over each other, TRIAL[memory-10]), or closes the case when every
/// machine that has not confirmed was removed. The marker is cleared in the commit that makes the
/// erase complete in the vault or closes it (ME-6): never before every machine that held the bytes
/// has confirmed, and never while who held them is unknown.
// CHOICE[C18]: the erase is reported complete only after every machine that held the bytes confirmed.
pub fn carry_step(view: &dyn View, cx: &WriteContext, marker: &Marker, facts: &HolderFacts) -> Result<EraseStep, Refusal> {
    let asked = asked_of(marker, &[words::WORK_ERASE_CARRY])?;
    let (stage, case) = erase_case(view, &asked).ok_or_else(no_erase)?;
    match stage {
        PS::EraseBegun => return Ok(EraseStep::waits(Needs::Purge)),
        PS::ErasedSweepOwed => return Ok(EraseStep::waits(Needs::Sweep)),
        PS::ErasedCompleteInVault | PS::ErasedClosedWithRemovedMachine => return Ok(EraseStep::now(Batch::new(), true)),
        _ => {}
    }
    if facts.held_by.is_empty() {
        return Ok(EraseStep::waits(Needs::Confirmations));
    }
    if let Some(m) = facts.confirmed.iter().find(|m| !case.confirmed.contains(m)) {
        let mut now = case.confirmed.clone();
        now.insert(*m);
        let complete = facts.held_by.is_subset(&now);
        return Ok(EraseStep::now(confirm_erase(view, cx, &asked, *m, &facts.held_by)?, complete));
    }
    let missing: BTreeSet<Id> = facts.held_by.difference(&case.confirmed).copied().collect();
    if missing.is_empty() {
        // Every holder confirmed, but the case was folded before the list was whole: one more fold
        // makes it complete.
        let m = *facts.held_by.iter().next().expect("held_by is not empty: checked above");
        return Ok(EraseStep::now(confirm_erase(view, cx, &asked, m, &facts.held_by)?, true));
    }
    if missing.is_subset(&facts.removed) {
        return Ok(EraseStep::now(close_erase_case(view, cx, &asked, &facts.held_by, &facts.removed)?, true));
    }
    Ok(EraseStep::waits(Needs::Confirmations))
}

/// The three states of an erase (card T11; design chapter 8, Memory's line), in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Erased {
    /// Taken: gone from every read on this machine, in one commit.
    Taken,
    /// Erased here: this machine scrubbed its own store; the keys of its kept copies are retired.
    Here,
    /// Erased in the vault, which is "complete": every holder frozen at the start says erased
    /// here, or was removed.
    InVault,
}

/// How far the erase asked of one row has come, as this machine knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EraseProgress {
    /// The row the erase was asked for.
    pub asked: RowKey,
    /// Where the erase stands (table 1.5), as the asked row's mark says.
    pub stage: PresenceState,
    /// Every row the erase reached where it was asked (the case's reach).
    pub reach: Vec<RowKey>,
    /// Which of the three states the erase has reached, as this machine knows; `None` while an
    /// erase begun in two commits waits for its purge.
    pub state: Option<Erased>,
    /// What this machine's scrub could not reach, by name (no content): the report says it.
    pub left: Vec<String>,
    /// The bytes are gone from the live vault where the erase was asked (the purge landed).
    pub purged: bool,
    /// This machine swept its own old carriers ([`sweep_step`]).
    pub swept_here: bool,
    /// The machines whose confirmation is folded into the case.
    pub confirmed: BTreeSet<Id>,
    /// The machines that never confirmed and were removed (a closed case names them).
    pub never_confirmed: BTreeSet<Id>,
    /// Complete in the vault, or closed with the removed machines named: only when every machine
    /// that held the bytes has confirmed or was removed (ME-6).
    pub complete: bool,
}

/// The report an erase owes the owner, read on this machine. `None` when no erase was taken here
/// for this row (no mark of it with its case stands here); `Some` means the erase was taken.
pub fn erase_progress(view: &dyn View, asked: &RowKey) -> Option<EraseProgress> {
    let (stage, case) = erase_case(view, asked)?;
    let swept = swept_record(view, asked);
    let complete = matches!(stage, PS::ErasedCompleteInVault | PS::ErasedClosedWithRemovedMachine);
    let state = if complete {
        Some(Erased::InVault)
    } else if swept.is_some() {
        Some(Erased::Here)
    } else {
        (stage != PS::EraseBegun).then_some(Erased::Taken)
    };
    Some(EraseProgress {
        asked: asked.clone(),
        stage,
        state,
        left: swept.map(|s| s.left).unwrap_or_default(),
        reach: case.reach,
        purged: stage != PS::EraseBegun,
        swept_here: swept_here(view, asked),
        confirmed: case.confirmed,
        never_confirmed: case.never_confirmed,
        complete,
    })
}
