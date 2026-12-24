// PORTED FROM crates/oneiron/src/check_in/chain.rs @ fc850abbb26
//! The ladder: who is asked, in what order (ARCH-0082 `#ladder-title`), from values the Gate hands
//! in: a spawned agent's proved parent (Run), the project's seats (Project), who pays (Line), the
//! holders of the power (Grant), the Owners (Grant with People).
//!
//! "One rule covers every rung: a holder may answer only what it could do itself without asking.
//! If its own check_in for the same act says ask, the ask passes up." So each person on a rung is
//! judged with the same composition as the asker ([`may_answer`]); a rung left with nobody is
//! skipped at once, and the skip is kept on the ask for its receipt.

use core_grant::HolderPerson;
use crate::act::{Act, Actor};
use crate::decide::AskTo;
use crate::mode::{Mode, ModeRows, RoleDefaults, mode_in_force_by_row_or_role};
use core_base::fingerprint::Id;
use core_grant::{GrantPart, GrantState, Reach, RoleTable, is_owner, judge_with};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_project::Seats;
use core_base::register::Name;
use core_run::SpawnParent;
use core_rows::scope::Moment;
use core_scope::ParentChain;
use core_decls::setting::Value;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The kind of a rung, in the ladder's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RungKind {
    /// Rung 2: the parent of a spawned child, the person behind a companion, the binder of an
    /// org's companion.
    Grantor,
    /// For an ask about money: the payer Line says must be asked (step 3, 1.15 row "open"). The
    /// payer's own answer is a rung of its own, the first: only the payer answers it, no wait runs
    /// out on it, and it is never left out because the payer lacks the act's power.
    Payer,
    /// The project's lead, then its board (step 2, 4.3: Check-in reads "Project (lead, board)").
    // TRIAL[checkin-4]: the page's ladder names no project seat; built as two rungs after the grantor, before the holders of the power.
    Lead,
    Board,
    /// Rung 3: the holders of the power, all at once; the first valid answer lands.
    Holders,
    /// Rung 4: the Owner role, where the chain ends, person or agent.
    Owners,
    /// A person's own data: that person only (CK-9).
    DataOwner,
    /// An agent's widening of a world: the people it affects.
    Affected,
    /// The other Owners, who may object inside a veto window.
    OtherOwners,
}

/// One rung: who is asked on it, and how long it waits before the ask climbs. `None`: no wait
/// runs out on it (a person's own data; the people a widening affects; a window's objectors).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rung {
    pub kind: RungKind,
    pub people: Vec<PersonId>,
    pub waits_ms: Option<u64>,
}

/// What the Gate knows of a person who may be asked, looked up at opening and again inside the
/// write of an answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub actor: Actor,
    /// Grant's verdict on the act's power for this person, as a yes or no.
    pub holds_power: bool,
}

/// The payer Line says must be asked, if any (`line.payer_must_be_asked`): the payer's rung of the ladder.
pub fn payer_to_ask(verdict: &core_line::PayerVerdict) -> Option<PersonId> {
    match verdict {
        core_line::PayerVerdict::AskPayer { payer } => Some(PersonId(*payer)),
        core_line::PayerVerdict::OwnLine { .. } | core_line::PayerVerdict::Granted { .. } => None,
    }
}

/// The values the ladder is made from.
pub struct LadderValues<'a> {
    /// A spawned agent's proved parent, as its run keeps it.
    pub spawn_parent: Option<SpawnParent>,
    /// The person behind a companion, or the binder of an org's companion.
    pub companion_of: Option<PersonId>,
    pub seats: Option<&'a Seats>,
    /// For an act that spends from another payer's line: the payer Line names to ask
    /// (`core_line::PayerVerdict::AskPayer`, from the proved caller and the payers' permission), before
    /// any hold exists. The payer's own answer is the first rung and nobody else answers it; the
    /// answer is for the exact pending hold, which the act's effect binds (CK-4).
    pub pays: Option<PersonId>,
    /// The holders of the act's power ([`holders_of_power`]).
    pub holders: Vec<PersonId>,
    /// The Owners in id order (`core_grant::owners`).
    pub owners: Vec<PersonId>,
    /// For an agent's widening of a world: the people it affects (the settings holders).
    pub affected: Vec<PersonId>,
    /// The facts of every person named above.
    // TRIAL[checkin-16]: Seats, SpawnParent, HoldSummary and the Owners carry ids only; "could do it itself without asking" needs each one's kind, role and power, so the Gate must judge every person named and hand the facts in.
    pub candidates: &'a BTreeMap<PersonId, Candidate>,
}

/// The ladder of one ask, fixed at opening.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ladder {
    pub rungs: Vec<Rung>,
    /// Rungs left out because nobody on them could answer without asking themselves.
    pub skipped: Vec<RungKind>,
}

/// "A holder may answer only what it could do itself without asking": the person holds the power
/// and its own mode for the same act is NeverAsk; an Owner is where the chain ends and may answer.
/// By a row or by its role: that a person with neither is not asked about their own reversible work
/// makes them no answerer of another's ask, and puts no rung before the Owners'.
pub fn may_answer(candidate: &Candidate, act: &Act, rows: &ModeRows, defaults: &RoleDefaults, chain: &ParentChain) -> bool {
    if candidate.actor.is_owner {
        return true;
    }
    candidate.holds_power && mode_in_force_by_row_or_role(rows, defaults, act, &candidate.actor, chain).mode == Mode::NeverAsk
}

/// Builds the ladder for an ask going `to`, every rung waiting `rung_wait_ms`. Nobody in `never`
/// (the asker, its lineage and its forks, CK-2) is ever on it, and nobody is on two rungs; the
/// exceptions are the actor of an [`AskTo::OwnProof`], whose own confirm is the proof, and the payer
/// Line names, whose rung is always there (a payer in `never` is refused at the answer, so such an
/// ask waits and nobody else answers for the payer).
#[allow(clippy::too_many_arguments)]
pub fn ladder(
    to: AskTo,
    values: &LadderValues<'_>,
    act: &Act,
    never: &BTreeSet<Id>,
    rows: &ModeRows,
    defaults: &RoleDefaults,
    chain: &ParentChain,
    rung_wait_ms: u64,
) -> Ladder {
    ladder_with_waits(to, values, act, never, rows, defaults, chain, RungWaits { person_ms: rung_wait_ms, agent_ms: Some(rung_wait_ms) })
}

/// The waits of the rungs: a person rung's (`checkin.rung_wait_ms`) and an agent rung's
/// (`checkin.agent_rung_wait_ms`). A rung on which everyone is an agent is an agent rung; a rung
/// with a human on it is a person rung. `agent_ms: None` builds agent rungs on which no wait runs
/// out; the waits in force are [`RungWaits::in_force`], which never leaves an agent rung without
/// one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RungWaits {
    pub person_ms: u64,
    pub agent_ms: Option<u64>,
}

impl RungWaits {
    /// The waits from the Settings in force: a person rung waits `person_ms`
    /// (`checkin.rung_wait_ms`), and an agent rung the length `agent_rung_wait` sets
    /// (`checkin.agent_rung_wait_ms`, [`crate::agent_rung_wait_of`]) or, where that key is not set,
    /// as a person rung does. Design's ruling of 24 Dec (2b): ARCH-0082 R2's "No wait is ruled for
    /// an agent rung" is a gap, not a "never": an ask among agents climbs to the Owners. Silence is
    /// never a yes: a climb grants nothing.
    pub fn in_force(person_ms: u64, agent_rung_wait: &Value) -> RungWaits {
        let agent_ms = crate::agent_rung_wait_of(agent_rung_wait).unwrap_or(person_ms);
        RungWaits { person_ms, agent_ms: Some(agent_ms) }
    }
}

/// [`ladder`] with an agent rung's wait apart from a person rung's (checkin-17).
#[allow(clippy::too_many_arguments)]
pub fn ladder_with_waits(
    to: AskTo,
    values: &LadderValues<'_>,
    act: &Act,
    never: &BTreeSet<Id>,
    rows: &ModeRows,
    defaults: &RoleDefaults,
    chain: &ParentChain,
    waits: RungWaits,
) -> Ladder {
    let allowed = |p: &PersonId| !never.contains(&p.0);
    let mut out = Ladder { rungs: Vec::new(), skipped: Vec::new() };
    match to {
        AskTo::OwnProof(actor) => {
            // The actor's own confirm, with no wait that runs out ("C rows wait as long as it
            // takes", ARCH-0082 `#human-owner-deputy`); then the other Owners, told at once, who
            // may object inside a veto window and never answer.
            out.rungs.push(Rung { kind: RungKind::Owners, people: vec![actor], waits_ms: None });
            let others: Vec<PersonId> = dedup(values.owners.iter().copied().filter(|p| *p != actor && allowed(p)));
            if !others.is_empty() {
                out.rungs.push(Rung { kind: RungKind::OtherOwners, people: others, waits_ms: None });
            }
            return out;
        }
        AskTo::OwnData(about) => {
            if allowed(&about) {
                out.rungs.push(Rung { kind: RungKind::DataOwner, people: vec![about], waits_ms: None });
            }
            return out;
        }
        AskTo::Affected => {
            let people: Vec<PersonId> = dedup(values.affected.iter().copied().filter(allowed));
            if people.is_empty() {
                out.skipped.push(RungKind::Affected);
            } else {
                out.rungs.push(Rung { kind: RungKind::Affected, people, waits_ms: None });
            }
            return out;
        }
        AskTo::OtherOwners => {
            let people: Vec<PersonId> = dedup(values.owners.iter().copied().filter(allowed));
            out.rungs.push(Rung { kind: RungKind::OtherOwners, people, waits_ms: None });
            return out;
        }
        AskTo::Payer(payer) => {
            out.rungs.push(payers_rung(payer));
            return out;
        }
        AskTo::Ladder => {}
    }
    // The payer's own answer comes first and is asked of the payer alone: neither the payer's mode
    // nor the act's power is looked at (the answer is about the payer's line, not about the act),
    // so the rung is never skipped. The payer may stand on a later rung as well, in another role.
    out.rungs.extend(values.pays.map(payers_rung));
    let grantor: Vec<PersonId> =
        values.spawn_parent.map(|s| PersonId(s.parent)).into_iter().chain(values.companion_of).collect();
    let lead: Vec<PersonId> = values.seats.and_then(|s| s.lead).into_iter().collect();
    let board: Vec<PersonId> = values.seats.map(|s| s.board.clone()).unwrap_or_default();
    let plan: [(RungKind, Vec<PersonId>); 5] = [
        (RungKind::Grantor, grantor),
        (RungKind::Lead, lead),
        (RungKind::Board, board),
        (RungKind::Holders, values.holders.clone()),
        (RungKind::Owners, values.owners.clone()),
    ];
    let mut seen: BTreeSet<PersonId> = BTreeSet::new();
    for (kind, named) in plan {
        if named.is_empty() {
            continue;
        }
        let people: Vec<PersonId> = dedup(named.into_iter().filter(|p| {
            allowed(p)
                && !seen.contains(p)
                && values.candidates.get(p).is_some_and(|c| may_answer(c, act, rows, defaults, chain))
        }));
        if people.is_empty() {
            out.skipped.push(kind);
            continue;
        }
        seen.extend(people.iter().copied());
        // An agent rung waits `waits.agent_ms`: in force, the person rung's wait where
        // `checkin.agent_rung_wait_ms` is not set (Design's ruling of 24 Dec, 2b;
        // `RungWaits::in_force`).
        let agents_only = people.iter().all(|p| values.candidates.get(p).is_some_and(|c| c.actor.kind == PersonKind::Agent));
        let waits_ms = if agents_only { waits.agent_ms } else { Some(waits.person_ms) };
        out.rungs.push(Rung { kind, people, waits_ms });
    }
    out
}

/// The payer's own rung: the payer alone, and no wait that runs out (silence never climbs past it).
// TRIAL[checkin-5]: a hold's payer is a plain Id (a person, an org, another vault?); read here as a person of this vault.
fn payers_rung(payer: PersonId) -> Rung {
    Rung { kind: RungKind::Payer, people: vec![payer], waits_ms: None }
}

fn dedup(people: impl IntoIterator<Item = PersonId>) -> Vec<PersonId> {
    let mut seen = BTreeSet::new();
    people.into_iter().filter(|p| seen.insert(*p)).collect()
}

/// The people who hold `power` at `at` now, other than the Owners (who are their own rung), from
/// Grant's part: each standing person holder judged by Grant's one judgement.
// TRIAL[checkin-8]: the page asks "the next holders up the grant chain"; built as every holder of the power at the place, since a chain of givers names who gave, not who holds.
#[allow(clippy::too_many_arguments)]
pub fn holders_of_power(
    part: &GrantPart,
    power: &Name,
    at: &Reach,
    role_table: &Value,
    people: &PeoplePart,
    chain: &ParentChain,
    now: Moment,
) -> Vec<PersonId> {
    let table = RoleTable::read(role_table);
    let mut out: BTreeSet<PersonId> = BTreeSet::new();
    for (grant, state) in part.all() {
        if state != GrantState::Standing {
            continue;
        }
        let Some(person) = grant.holder.as_person() else { continue };
        if out.contains(&person) || is_owner(person, part, people) {
            continue;
        }
        if judge_with(&grant.holder, power, at, part, table.as_ref(), people, chain, now).is_yes() {
            out.insert(person);
        }
    }
    out.into_iter().collect()
}
