//! The one-time pass (step 3, 1.8, the second table): a signed proof that lets its holder do one
//! named thing once. "pass" is the plan's word for the docs' single-use slip; which word stays is
//! the plan page's Q10.
//!
//! One rule, two carriers. The moves are pure functions on a [`Pass`]; in a rooted vault the
//! fold applies them to signed acts ([`crate::fold_act`]); on one machine with no root (start C) a
//! pass is a row, and the functions below read the row and answer with a [`Batch`] that expects the
//! row exactly as read, so two spends of one pass at once leave one stale (OP-1; GA-6).

use crate::types::{Holder, Reach};
use crate::{PASS_LIFE, rows, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Expected, RowKey, View};
use serde::{Deserialize, Serialize};

core_base::typed_id!(
    /// The id of a one-time pass: the fingerprint of the act (or, with no root, the receipt) that
    /// made it.
    pub PassId, "grant.pass"
);

/// The states of a pass (step 3, 1.8). `None` is "no pass yet".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PassState {
    None,
    Live,
    Bound,
    Spent,
    TakenBack,
    Ended,
}

/// The moves of the pass's table, in its own words ("run out; or the fork that asked ends" is
/// one row, `RunOut`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PassMove {
    Make,
    Bind,
    Spend,
    TakeBack,
    RunOut,
}

/// Why a live pass ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PassEndReason {
    /// Its end passed on the admitting machine's clock.
    RanOut,
    /// The fork that asked ended ("Approve once ... ends with that fork", DEC-0006 `#model`).
    ForkEnded,
    /// The ask whose go it carries was withdrawn, replaced or let go: "the pass of that go is
    /// ended (1.8)" (step 3, 1.15, the row "withdraw"; CK-12). Only the pass of that ask ends so.
    AskClosed { ask: Id },
}

/// The id of the pass that carries an ask's go (step 3, 1.15: "approve once (on the asking fork's
/// pass, for this effect)"). The ask's id is the value the Gate keeps; the pass is found from it,
/// and a second pass for the same ask cannot be made, so "used once" is one fact: the pass's state
/// (second pass, item 7; checkin-13).
// TRIAL[grant-17]: Check-in keeps "used once" on the ask too (its Bound and Spent states, checkin-13); the tables put it on the pass, so the ask's two states must go or be read from the pass of the ask.
pub fn pass_of_ask(ask: Id) -> PassId {
    PassId::of(&[b"for an ask", &ask.to_stored()])
}

/// A one-time pass.
// PORTED FROM crates/oneiron/src/authority/slip.rs and crates/oneiron/src/authority/slip_state.rs (proof, holder, purpose and one spend; no 30-day renewal, GR13, OP-1 to OP-4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pass {
    pub id: PassId,
    pub holder: Holder,
    /// The one named thing: a power, at a reach, for one exact effect.
    pub power: Name,
    pub reach: Reach,
    /// The digest of the exact effect it was made for (the Gate makes it).
    pub effect: Id,
    /// The one machine that admits it: by default the one it was made on (OP-3).
    // CHOICE[C53]: each pass names its only machine; another machine passes the call on or refuses.
    pub machine: Id,
    /// A challenge's own lifetime, if it has one: a proof, not a quota (DESIGN.md 5 "Not limits").
    pub ends: Option<Moment>,
    /// The fork that asked, if the pass ends with it.
    pub fork: Option<Id>,
    pub state: PassState,
    /// The one act a bound pass is bound to.
    pub bound_to: Option<Id>,
}

impl Pass {
    /// A new live pass (the row "none | make").
    #[allow(clippy::too_many_arguments)]
    pub fn make(
        id: PassId,
        holder: Holder,
        power: Name,
        reach: Reach,
        effect: Id,
        machine: Id,
        ends: Option<Moment>,
        fork: Option<Id>,
    ) -> Result<Pass, Refusal> {
        let state = PASS_LIFE.go(PassState::None, PassMove::Make, PassState::Live)?;
        Ok(Pass { id, holder, power, reach, effect, machine, ends, fork, state, bound_to: None })
    }

    /// The pass of an answered ask ("the row none | make" for "approve once"): its id is
    /// [`pass_of_ask`].
    #[allow(clippy::too_many_arguments)]
    pub fn make_for_ask(
        ask: Id,
        holder: Holder,
        power: Name,
        reach: Reach,
        effect: Id,
        machine: Id,
        ends: Option<Moment>,
        fork: Option<Id>,
    ) -> Result<Pass, Refusal> {
        Pass::make(pass_of_ask(ask), holder, power, reach, effect, machine, ends, fork)
    }

    /// True when this pass carries the go of `ask`.
    pub fn carries(&self, ask: Id) -> bool {
        self.id == pass_of_ask(ask)
    }

    fn admitted_here(&self, machine: Id) -> Result<(), Refusal> {
        if machine != self.machine {
            return Err(Refusal::new(
                words::PASS_WRONG_MACHINE,
                "this pass is admitted only on the machine it names; pass the call on",
            ));
        }
        Ok(())
    }

    fn still_open(&self) -> Result<(), Refusal> {
        match self.state {
            PassState::Spent | PassState::TakenBack | PassState::Ended | PassState::None => Err(Refusal::new(
                words::PASS_NOT_LIVE,
                "this pass is spent, taken back or ended, and never lives again",
            )),
            PassState::Live | PassState::Bound => Ok(()),
        }
    }

    /// Binds a live pass to exactly one act, in the commit that journals the intent of an effect
    /// that leaves the Store (OP-4).
    pub fn bind(&self, act: Id, machine: Id) -> Result<Pass, Refusal> {
        self.still_open()?;
        self.admitted_here(machine)?;
        if self.state == PassState::Bound {
            return Err(Refusal::new(words::PASS_BOUND, "this pass is already bound to an act"));
        }
        let state = PASS_LIFE.go(self.state, PassMove::Bind, PassState::Bound)?;
        Ok(Pass { state, bound_to: Some(act), ..self.clone() })
    }

    /// Spends the pass, once. A bound pass is spent only by the act it is bound to (OP-1).
    pub fn spend(&self, act: Id, machine: Id) -> Result<Pass, Refusal> {
        self.still_open()?;
        self.admitted_here(machine)?;
        if self.state == PassState::Bound && self.bound_to != Some(act) {
            return Err(Refusal::new(words::PASS_BOUND_ELSEWHERE, "this pass is bound to another act"));
        }
        let state = PASS_LIFE.go(self.state, PassMove::Spend, PassState::Spent)?;
        Ok(Pass { state, bound_to: Some(act), ..self.clone() })
    }

    /// Takes back a live pass. A bound pass is not taken back: the effect may already have left,
    /// and only its outcome closes it (the row "bound | (no take-back and no end by time)").
    pub fn take_back(&self) -> Result<Pass, Refusal> {
        self.still_open()?;
        if self.state == PassState::Bound {
            return Err(Refusal::new(words::PASS_BOUND, "a bound pass is closed only by the outcome of its act"));
        }
        let state = PASS_LIFE.go(self.state, PassMove::TakeBack, PassState::TakenBack)?;
        Ok(Pass { state, ..self.clone() })
    }

    /// Ends a live pass that ran out, or whose fork ended. `now` is the admitting machine's own
    /// clock: an end is taken only when that clock is past it (GR-7, carried to passes by C32).
    // CHOICE[C32]: a pass's end is written like a Grant's lapse, so a clock set back cannot revive it.
    pub fn end(&self, reason: PassEndReason, now: Moment) -> Result<Pass, Refusal> {
        self.still_open()?;
        if self.state == PassState::Bound {
            return Err(Refusal::new(words::PASS_BOUND, "a bound pass has no end by time; only its outcome closes it"));
        }
        if reason == PassEndReason::RanOut && self.ends.is_none_or(|e| now < e) {
            return Err(Refusal::new(words::LAPSE_EARLY, "this pass has not run out on this machine's clock"));
        }
        if reason == PassEndReason::ForkEnded && self.fork.is_none() {
            return Err(Refusal::new(words::PASS_NOT_LIVE, "this pass names no fork that could end"));
        }
        if let PassEndReason::AskClosed { ask } = reason
            && !self.carries(ask)
        {
            return Err(Refusal::new(words::PASS_OF_ANOTHER_ASK, "this pass does not carry that ask's go"));
        }
        let state = PASS_LIFE.go(self.state, PassMove::RunOut, PassState::Ended)?;
        Ok(Pass { state, ..self.clone() })
    }
}

// --- On one machine with no root: a pass is a row (step 2, 4.5 start C; step 3, 1.8 "make": "in a
// vault with no root yet, a row"). Each move reads the row and answers with a batch. --------------

fn read_pass(view: &dyn View, id: PassId) -> Result<(RowKey, core_rows::store::Row, Pass), Refusal> {
    let key = RowKey::by_id(rows::TABLE_PASS, id.0);
    let row = view.get(&key).ok_or_else(|| Refusal::new(words::UNKNOWN_PASS, "no such pass"))?;
    let pass: Pass = rows::read_body(&row).ok_or_else(|| Refusal::new(words::ROW_UNREADABLE, "the pass's row cannot be read"))?;
    Ok((key, row, pass))
}

fn rewrite(key: RowKey, old: &core_rows::store::Row, pass: &Pass) -> Batch {
    Batch::new()
        .expect(key.clone(), Expected::Version(old.version()))
        .put(rows::draft(key, rows::KIND_PASS, old.place, pass))
}

/// Makes a pass as a row. A pass id that already has a row is refused: a pass that was spent,
/// taken back or ended never lives again, not even when the act that made it is replayed (OP-2).
pub fn make_pass(view: &dyn View, pass: &Pass, vault_place: &Place) -> Result<Batch, Refusal> {
    let key = RowKey::by_id(rows::TABLE_PASS, pass.id.0);
    if view.get(&key).is_some() {
        return Err(Refusal::new(words::PASS_EXISTS, "this pass was made before"));
    }
    if pass.state != PassState::Live {
        return Err(Refusal::new(words::PASS_NOT_LIVE, "a pass is made live"));
    }
    let place = rows::place_of(&pass.reach, vault_place);
    Ok(Batch::new().expect(key.clone(), Expected::Absent).put(rows::draft(key, rows::KIND_PASS, place, pass)))
}

/// Binds the pass row to one act (OP-4). The Gate joins this batch with the one that journals the
/// intent, so the bind and the admission are one transaction (OP-1).
pub fn bind_pass(view: &dyn View, id: PassId, act: Id, machine: Id) -> Result<Batch, Refusal> {
    let (key, row, pass) = read_pass(view, id)?;
    Ok(rewrite(key, &row, &pass.bind(act, machine)?))
}

/// Spends the pass row once (OP-1). The Gate joins this batch with the effect's own (inside the
/// Store) or with the outcome's (outside it).
pub fn spend_pass(view: &dyn View, id: PassId, act: Id, machine: Id) -> Result<Batch, Refusal> {
    let (key, row, pass) = read_pass(view, id)?;
    Ok(rewrite(key, &row, &pass.spend(act, machine)?))
}

pub fn take_back_pass(view: &dyn View, id: PassId) -> Result<Batch, Refusal> {
    let (key, row, pass) = read_pass(view, id)?;
    Ok(rewrite(key, &row, &pass.take_back()?))
}

pub fn end_pass(view: &dyn View, id: PassId, reason: PassEndReason, now: Moment) -> Result<Batch, Refusal> {
    let (key, row, pass) = read_pass(view, id)?;
    Ok(rewrite(key, &row, &pass.end(reason, now)?))
}

// --- The pass of an ask: the bind, the spend and the end take the ask's id (second pass, item 7) --

/// The pass row of an ask's go, if one was made.
pub fn pass_row_of_ask(view: &dyn View, ask: Id) -> Option<Pass> {
    view.get(&RowKey::by_id(rows::TABLE_PASS, pass_of_ask(ask).0)).and_then(|row| rows::read_body(&row))
}

/// Binds the pass of `ask` to one act, in the commit that journals the intent (OP-4). The Gate
/// binds this pass and nothing on the ask: the ask's go is bound when its pass is.
pub fn bind_pass_for_ask(view: &dyn View, ask: Id, act: Id, machine: Id) -> Result<Batch, Refusal> {
    bind_pass(view, pass_of_ask(ask), act, machine)
}

/// Spends the pass of `ask` once (OP-1), in the commit of the effect or of its outcome.
pub fn spend_pass_for_ask(view: &dyn View, ask: Id, act: Id, machine: Id) -> Result<Batch, Refusal> {
    spend_pass(view, pass_of_ask(ask), act, machine)
}

/// Ends the live pass of an ask that was withdrawn, replaced or let go (CK-12). A bound pass is not
/// ended: the effect may have left (`grant.pass_bound`), and Check-in's withdraw refuses it too.
pub fn end_pass_for_ask(view: &dyn View, ask: Id, now: Moment) -> Result<Batch, Refusal> {
    end_pass(view, pass_of_ask(ask), PassEndReason::AskClosed { ask }, now)
}
