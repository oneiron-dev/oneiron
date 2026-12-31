//! Ends of standing (card T2, "an end reaches every act it had not seen").
//!
//! A take-back, a give-up, a narrowing and a lapse of a Grant, the take-back or end of a pass, and
//! the take-back of a guest Grant or the end of a pact are ENDS: all they do is take standing away.
//! The Gate's fold proves each end on its own branch (its signature and its signer's standing in the
//! fold of the end's own ancestors alone) and then holds it whichever branch wins. Grant answers on
//! values: which standing an act of its kinds ends ([`ends_of`]), and whether a Grant stands for an
//! act given the proved ends held and the act's ancestors ([`stands_for`]).
//!
//! The one rule, in Grant's words: an act counts on a Grant only when the act that started the
//! Grant is among the act's ancestors and every proved end of it held here has the act among its
//! own ancestors. An end of a Grant also reaches, as a whole, a Grant given under it and a Grant of
//! the same powers to the same holder, when that give and the end had not seen each other: only a
//! new give that has the end among its ancestors starts the power again. The fold's voiding of the
//! gives of one moment is this rule ([`reaches_whole`]), read from the order the fold meets them in.

use crate::fold::{
    self, GrantPart, GuestTakeBack, Lapse, Narrow, PactEnd, PassEnd, PassTakeBack, TakeBack, act_kinds, overlaps,
};
use crate::pass::PassId;
use crate::types::*;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::Moment;
use core_secret::PublicKey;
use core_vault::{ActBody, ActId, Ancestry};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The standing one act takes away (the field card T2 asks of each kind of signed act).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ends {
    /// A take-back or a give-up: the whole Grant.
    Grant(GrantId),
    /// A narrowing: these powers of the Grant for acts at `at`, and lower maxima on lines.
    Powers { grant: GrantId, at: Reach, removes: BTreeSet<Name>, lower_maxima: BTreeMap<Id, u64> },
    /// The take-back or the end of a one-time pass.
    Pass(PassId),
    /// The take-back of one guest Grant.
    Guest { pact: PactId, grant: GrantId },
    /// The end of a pact: every guest Grant under it.
    Pact(PactId),
    /// A role power cell turned off (`RolePowerChange { member: false }`): ends that cell's power
    /// for concurrent acts it had not seen.
    RolePower { role: Name, power: Name, reach: Reach },
    /// A lapse (`grant.act.lapse`): the Grant ran out by time (ends the Grant itself, never
    /// reaches concurrent gives or `RolePowerChange` entries as a take-back).
    GrantLapse(GrantId),
    Membership(BindingId),
    Limit(Limit),
}

/// Which standing an act of one of Grant's kinds ends, or `None` when the act is no end (a give,
/// a widening, a use of a pass, a make). An unreadable payload ends nothing: it counts for nothing.
/// The seam says per KIND which standing a kind ends ([`crate::rule::GrantRule`]'s
/// `FoldRule::ends`); this says which Grant, pass, guest Grant or pact one act ends, read from its
/// payload. The two agree: `ends_of(kind, payload).map(|e| e.standing())` is the seam's answer, but for one
/// exception: a `grant.act.pact_end_v2` with the other Owner's proof gives `None`, because it ends the pact only
/// once the pact is read under terms signed by both that name its key ([`crate::pact::view`]).
pub fn ends_of(kind: &Name, payload: &[u8]) -> Option<Ends> {
    // Like a role cell edit, membership has no fixed direction by kind.
    if crate::circles::is_change(kind) {
        let set: ChangeSet = fold::decode(payload).ok()?;
        if set.kind() != *kind {
            return None;
        }
        return match set.change {
            Change::Leave(from) | Change::Move { from, .. } => Some(Ends::Membership(from.binding)),
            Change::Block(limit) => Some(Ends::Limit(limit)),
            _ => None,
        };
    }
    if *kind == act_kinds::ROLE_POWER_CHANGE {
        return fold::decode::<crate::act_power::RolePowerChange>(payload)
            .ok()
            .filter(|c| !c.member && c.cell().is_ok())
            .map(|c| Ends::RolePower {
                role: c.role,
                power: c.power,
                reach: c.reach,
            });
    }
    ENDING_KINDS.iter().find(|(k, ..)| k == kind).and_then(|(_, _, which)| which(payload))
}

/// The standing a kind of Grant's ends, by the kind alone (the seam's `FoldRule::ends`).
pub(crate) fn standing_ended_by(kind: &Name) -> Option<Name> {
    ENDING_KINDS.iter().find(|(k, ..)| k == kind).map(|(_, standing, _)| standing.clone())
}

/// THE ONE MAPPING of Grant's ending kinds: the kind, the standing it ends, and the reader of
/// which Grant, pass, guest Grant or pact one act of it ends.
const ENDING_KINDS: [(Name, Name, fn(&[u8]) -> Option<Ends>); 8] = {
    use crate::rule::standing;
    use act_kinds as k;
    [
        (k::TAKE_BACK, standing::GRANT, |p| fold::decode::<TakeBack>(p).ok().map(|t| Ends::Grant(t.grant))),
        (k::LAPSE, standing::GRANT, |p| {
            fold::decode::<Lapse>(p).ok().map(|l| Ends::GrantLapse(l.grant))
        }),
        (k::NARROW, standing::GRANT, |p| {
            fold::decode::<Narrow>(p).ok().map(|n| Ends::Powers { grant: n.grant, at: n.at, removes: n.removes, lower_maxima: n.lower_maxima })
        }),
        (k::PASS_TAKE_BACK, standing::PASS, |p| fold::decode::<PassTakeBack>(p).ok().map(|t| Ends::Pass(t.pass))),
        (k::PASS_END, standing::PASS, |p| fold::decode::<PassEnd>(p).ok().map(|e| Ends::Pass(e.pass))),
        (k::GUEST_TAKE_BACK, standing::GUEST, |p| fold::decode::<GuestTakeBack>(p).ok().map(|g| Ends::Guest { pact: g.pact, grant: g.grant })),
        (k::PACT_END, standing::PACT, |p| fold::decode::<PactEnd>(p).ok().map(|e| Ends::Pact(e.pact))),
        // Only this vault's Owner's end is proved by its fold alone; the other Owner's counts when the pact is read.
        (k::PACT_END_V2, standing::PACT, |p| fold::decode::<crate::pact::PactEndV2>(p).ok().filter(|e| e.proof.is_none()).map(|e| Ends::Pact(e.ending.pact))),
    ]
};

impl Ends {
    /// The standing this end takes away, by the name the seam gives it ([`crate::rule::standing`]).
    pub fn standing(&self) -> Name {
        use crate::rule::standing;
        match self {
            Ends::Grant(_)
            | Ends::GrantLapse(_)
            | Ends::Powers { .. }
            | Ends::RolePower { .. } => standing::GRANT,
            Ends::Pass(_) => standing::PASS,
            Ends::Guest { .. } => standing::GUEST,
            Ends::Pact(_) => standing::PACT,
            Ends::Membership(_) => standing::MEMBERSHIP,
            Ends::Limit(_) => standing::LIMIT,
        }
    }
}

/// An end the Gate's first pass has proved on its own branch, held whichever branch wins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvedEnd {
    pub act: ActId,
    pub ends: Ends,
}

/// How a Grant ended. The Gate's tick reads it: a Grant taken back or given up ends a reserved
/// job, a running job and an open socket at once; one that ran out by time ended on its clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndCause {
    /// Taken back by its giver, an Owner, or a holder of `grant.take_back`.
    TakenBack,
    /// Given up by its holder.
    GivenUp,
    /// Ran out by time: the lapse entry of one of the three kinds that carry an end.
    RanOut,
    /// Reached by the end of another Grant it had not seen: given under that Grant, or the same
    /// powers to the same holder, at the moment of the end (card T2).
    ReachedByEnd,
    /// Its holder was put out or left, by an act its give had not seen: it stays ended whatever
    /// comes later, and a person let back in holds only what is given after ([`crate::fold::holder_went_out`]).
    HolderWentOut,
}

/// The signed facts needed to show an end. Who the key speaks for is read at show time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndActMeta {
    pub at: Moment,
    pub signer: PublicKey,
    pub actor: Option<Id>,
}

impl From<&ActBody> for EndActMeta {
    fn from(body: &ActBody) -> Self {
        Self { at: body.at, signer: body.signer, actor: body.actor }
    }
}

/// The end of one Grant: the act that ended it (`None` on one machine with no root) and its cause.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    pub by: Option<ActId>,
    pub cause: EndCause,
    /// Absent on old checkpoints and when the fold had only an id, not a signed body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<EndActMeta>,
}

/// One act as the judgement meets it: its id, its parents, Vault's ancestry of the log held here,
/// and every end the Gate's first pass proved.
#[derive(Clone, Copy)]
pub struct ActAt<'a> {
    pub act: ActId,
    pub parents: &'a [ActId],
    pub ancestry: &'a Ancestry,
    pub ends: &'a [ProvedEnd],
}

impl ActAt<'_> {
    /// True when the end `end` does not reach this act: it had the act among its own ancestors, or
    /// it is the act itself (Vault's `Ancestry::reaches`: an end never reaches itself).
    fn seen_by(&self, end: &ActId) -> bool {
        !self.reaches_by(end)
    }
    /// True when the end `end` reaches this act: Vault's `Ancestry::reaches`, the one positive reading.
    pub(crate) fn reaches_by(&self, end: &ActId) -> bool {
        self.ancestry.reaches(end, &self.act)
    }
}

/// THE ONE RULE for a Grant other than the ended one: an end of `ended` reaches `other` as a whole
/// when `other`'s give and the end had not seen each other, and `other` was given under a Grant the
/// end reaches (`reached`) or gives the same powers to the same holder.
pub(crate) fn reaches_whole(
    ended: &Grant,
    reached: &BTreeSet<GrantId>,
    other: &Grant,
    end_saw_give: bool,
    give_saw_end: bool,
) -> bool {
    !end_saw_give
        && !give_saw_end
        && other.id != ended.id
        && (other.parent.is_some_and(|p| reached.contains(&p))
            || (other.holder == ended.holder && overlaps(other, &ended.role, &ended.powers)))
}

/// Every Grant an end of `ended` reaches as a whole, `ended` included, by [`reaches_whole`] down
/// the chain of gives. `end_saw` and `saw_end` tell, for a give act, whether the end had it among
/// its ancestors and whether it had the end among its own.
pub(crate) fn reached_by(
    part: &GrantPart,
    ended: GrantId,
    end_saw: impl Fn(&ActId) -> bool,
    saw_end: impl Fn(&ActId) -> bool,
) -> BTreeSet<GrantId> {
    let mut reached: BTreeSet<GrantId> = [ended].into();
    let Some(taken) = part.grants.get(&ended).map(|e| e.grant.clone()) else { return reached };
    loop {
        let more: Vec<GrantId> = part
            .grants
            .values()
            .filter(|e| !reached.contains(&e.grant.id))
            .filter(|e| {
                e.given_by.is_some_and(|y| reaches_whole(&taken, &reached, &e.grant, end_saw(&y), saw_end(&y)))
            })
            .map(|e| e.grant.id)
            .collect();
        if more.is_empty() {
            return reached;
        }
        reached.extend(more);
    }
}

/// "Does this Grant stand for this act, given the proved ends held and the act's ancestors"
/// (card T2). The act that started the Grant is among the act's ancestors; every end of it held
/// here (folded into the part, or handed in proved) has the act among its own ancestors; and no
/// proved end of another Grant reaches it as a whole.
pub fn stands_for(part: &GrantPart, grant: &GrantId, at: &ActAt<'_>) -> bool {
    let Some(e) = part.grants.get(grant) else { return false };
    if e.started_by.is_some_and(|start| !fold::saw(at.parents, at.ancestry, &start)) {
        return false;
    }
    if e.state == GrantState::Ended {
        // Ended with no act (one machine): no act after it counts. Ended by an act: only the
        // acts that end had seen.
        match e.ended_by {
            Some(by) if at.seen_by(&by) => {}
            _ => return false,
        }
    }
    for end in at.ends {
        let (ended, is_lapse) = match &end.ends {
            Ends::Grant(ended) => (ended, false),
            Ends::GrantLapse(ended) => (ended, true),
            _ => continue,
        };
        if ended == grant {
            if !at.seen_by(&end.act) {
                return false;
            }
            continue;
        }
        if is_lapse {
            continue;
        }
        let reached = reached_by(
            part,
            *ended,
            |y| at.ancestry.is_ancestor(y, &end.act),
            |y| at.ancestry.is_ancestor(&end.act, y),
        );
        if reached.contains(grant) {
            return false;
        }
    }
    true
}

/// The narrowings of a Grant that reach this act: each folded narrowing whose act had not seen
/// the act (or that has no act, on one machine), and each proved narrowing not folded yet that had
/// not seen it. A narrowing that saw the act came after it, knowing of it.
pub(crate) fn narrowings_for(part: &GrantPart, grant: &GrantId, at: &ActAt<'_>) -> Option<(Vec<Narrowing>, BTreeMap<Id, u64>)> {
    let e = part.grants.get(grant)?;
    let mut out: Vec<Narrowing> = e
        .grant
        .narrowings
        .iter()
        .enumerate()
        .filter(|(i, _)| e.narrowed_by.get(*i).copied().flatten().is_none_or(|by| !at.seen_by(&by)))
        .map(|(_, n)| n.clone())
        .collect();
    let mut lower = BTreeMap::new();
    for end in at.ends {
        let Ends::Powers { grant: g, at: reach, removes, lower_maxima } = &end.ends else { continue };
        if g != grant || at.seen_by(&end.act) || e.narrowed_by.contains(&Some(end.act)) {
            continue;
        }
        if !removes.is_empty() {
            out.push(Narrowing { at: *reach, removes: removes.clone() });
        }
        for (line, most) in lower_maxima {
            lower.entry(*line).and_modify(|m: &mut u64| *m = (*m).min(*most)).or_insert(*most);
        }
    }
    Some((out, lower))
}
