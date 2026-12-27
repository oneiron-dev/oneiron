//! The ONE judgement (DESIGN.md 3.6: "checked live at every act by one rule"), over the folded
//! state, with the values the Gate hands down: the role table, People's part, the chain of
//! parents, and the moment. "A missing power is a missing verb" (ARCH-0082 `#powers-title`).

use crate::ends::{ActAt, narrowings_for, stands_for};
use crate::fold::{GrantPart, saw};
use crate::role_table::{RoleTable, roles};
use crate::types::*;
use crate::words;
use core_base::fingerprint::Id;
use core_people::{PeoplePart, PersonId, PersonKind};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_scope::ParentChain;
use core_decls::setting::Value;
use core_vault::{ActId, Ancestry};
use std::borrow::Cow;
use std::collections::BTreeMap;

pub(crate) mod owner_access;
pub use core_decls::grant::{OwnerAccess, owner_open_key};
pub use owner_access::{OwnerAccessAtIn, OwnerAccessIn, owner_access, owner_access_at};

/// The act a judgement is made for, by its parents, with the ancestry of the log this machine
/// holds: the judgement then sees the Grants as they stood at those parents (VA-11).
#[derive(Clone, Copy)]
pub(crate) struct AtParents<'a> {
    pub(crate) parents: &'a [ActId],
    pub(crate) ancestry: &'a Ancestry,
    /// With the act itself and the proved ends: the judgement of card T2 ([`stands_for`]).
    pub(crate) act: Option<ActAt<'a>>,
}

impl<'a> AtParents<'a> {
    pub(crate) fn of_act(act: &ActAt<'a>) -> AtParents<'a> {
        AtParents { parents: act.parents, ancestry: act.ancestry, act: Some(*act) }
    }
}

/// The Grants of a holder the judgement looks at: the standing ones; for an act judged with the
/// proved ends (card T2), also an ended one, which still counts for the acts its end had seen.
pub(crate) fn candidates<'p>(part: &'p GrantPart, holder: &Holder, at: Option<AtParents<'_>>) -> Vec<&'p Grant> {
    match at.and_then(|a| a.act) {
        Some(_) => part.all_of(holder),
        None => part.standing_of(holder),
    }
}

/// On what a yes stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basis {
    /// The actor is an Owner, and an Owner holds every power by structure; the id is its Owner's Grant.
    Owner(GrantId),
    /// A standing Grant that gives the power here.
    Grant(GrantId),
    /// The person the data is about, acting on it.
    Itself,
    /// A person's own yes over their own data, given to the actor.
    OwnData(GrantId),
}

impl Basis {
    /// The Grant this yes cites, if it cites one.
    pub fn grant(&self) -> Option<GrantId> {
        match self {
            Basis::Owner(g) | Basis::Grant(g) | Basis::OwnData(g) => Some(*g),
            Basis::Itself => None,
        }
    }
}

/// One holder's part of a yes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Under {
    pub holder: Holder,
    pub basis: Basis,
}

/// A yes: under which Grants, and the strictest maximum on each line those Grants carry. Line
/// reads the maxima; Grant does not count against them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allowed {
    pub under: Vec<Under>,
    pub line_maxima: BTreeMap<Id, u64>,
}

/// The answer of the judgement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Yes(Allowed),
    No(Refusal),
}

impl Allowed {
    /// This yes together with `other`, for an act that stands on both (a filler's entry with the
    /// holders on the way before it): every Grant of either is cited once, this yes's first, and on
    /// each line the lowest maximum holds. It can NOT widen: no maximum rises, a line that either
    /// yes limits stays limited, and no Grant is cited that neither yes stands under.
    pub fn merged_with(mut self, other: Allowed) -> Allowed {
        for under in other.under {
            if !self.under.contains(&under) {
                self.under.push(under);
            }
        }
        crate::fold::merge_min(&mut self.line_maxima, other.line_maxima);
        self
    }
    /// Who GAVE the Grant that sets each line's maximum here (the Line join): the giver of the Grant
    /// under this yes whose maximum on the line is the strictest. The Gate builds the payer's
    /// permission (`core_line::PayerPermission`) for the proved caller from it.
    pub fn line_givers(&self, part: &GrantPart) -> BTreeMap<Id, Giver> {
        let mut out = BTreeMap::new();
        for (line, most) in &self.line_maxima {
            let giver = self
                .under
                .iter()
                .filter_map(|u| u.basis.grant())
                .filter_map(|id| part.grant(&id).map(|(g, _)| g))
                .find(|g| g.line_maxima.get(line) == Some(most))
                // A maximum lowered by a proved end not folded yet differs from the folded
                // number: the Grant under this yes that names the line set it.
                .or_else(|| {
                    self.under.iter().filter_map(|u| u.basis.grant()).filter_map(|id| part.grant(&id).map(|(g, _)| g)).find(|g| g.line_maxima.contains_key(line))
                })
                .map(|g| g.giver);
            if let Some(giver) = giver {
                out.insert(*line, giver);
            }
        }
        out
    }
}

impl Allowed {
    /// [`Allowed::line_givers`] for a yes of [`judge_act`]: a line that a proved narrowing not
    /// folded yet ADDED to a Grant under this yes is on no stored Grant; its maximum is that
    /// Grant's, and the payer's permission traces to that Grant's giver, as it will once the
    /// narrowing is folded.
    pub fn line_givers_at(&self, part: &GrantPart, act: &ActAt<'_>) -> BTreeMap<Id, Giver> {
        let mut out = self.line_givers(part);
        let under: Vec<GrantId> = self.under.iter().filter_map(|u| u.basis.grant()).collect();
        for end in act.ends {
            let crate::ends::Ends::Powers { grant, lower_maxima, .. } = &end.ends else { continue };
            let Some((g, _)) = part.grant(grant).filter(|_| under.contains(grant)) else { continue };
            for line in lower_maxima.keys().filter(|line| self.line_maxima.contains_key(line)) {
                out.entry(*line).or_insert(g.giver);
            }
        }
        out
    }
}

impl Verdict {
    pub fn is_yes(&self) -> bool {
        matches!(self, Verdict::Yes(_))
    }
    pub fn into_result(self) -> Result<Allowed, Refusal> {
        match self {
            Verdict::Yes(a) => Ok(a),
            Verdict::No(r) => Err(r),
        }
    }
}

/// True for the one role the core fixes by structure: a person who holds the whole vault, with no end.
pub fn is_owner_grant(g: &Grant) -> bool {
    g.role.as_ref() == Some(&roles::OWNER)
        && g.reach == Reach::Vault
        && g.kind == GrantKind::Ordinary
        && g.holder.kind == HolderKind::Person
}

/// The standing Owner's Grant of a person who is in, if they have one.
pub(crate) fn owner_grant_of(person: PersonId, part: &GrantPart, people: &PeoplePart) -> Option<GrantId> {
    owner_grant_at(person, part, people, None)
}

/// [`owner_grant_of`], and with `at` only an Owner's Grant that stood at the act's parents.
pub(crate) fn owner_grant_at(person: PersonId, part: &GrantPart, people: &PeoplePart, at: Option<AtParents<'_>>) -> Option<GrantId> {
    if !people.is_in(&person) {
        return None;
    }
    candidates(part, &Holder::person(person), at)
        .into_iter()
        .find(|g| {
            is_owner_grant(g)
                && at.is_none_or(|a| match &a.act {
                    Some(act) => stands_for(part, &g.id, act),
                    None => part.stood_at(&g.id, a.parents, a.ancestry),
                })
        })
        .map(|g| g.id)
}

/// The Grant as the judgement sees it. With no `at`, as folded so far. With `at`, only a Grant
/// that stood at the act's parents, and as the act knew it: a widening the act did not know of
/// does not count for it ("a grant authorizes only its own causal descendants", ARCH-0040
/// `#vault-authority`), while every narrowing and every lowered maximum does, known or not
/// ("revocations project onto concurrent history", the same anchor; GR-3).
pub(crate) fn version_of<'p>(part: &'p GrantPart, id: &GrantId, at: Option<AtParents<'_>>) -> Option<Cow<'p, Grant>> {
    let Some(e) = part.grants.get(id) else {
        return at.is_none().then(|| part.house_room_grants.get(id)).flatten().map(Cow::Borrowed);
    };
    if let Some(act) = at.and_then(|a| a.act) {
        // Card T2: the Grant as it stood for this act, with every narrowing that had not seen it.
        if !stands_for(part, id, &act) {
            return None;
        }
        let (narrowings, lower) = narrowings_for(part, id, &act)?;
        let mut known = version_of_widenings(e, act.parents, act.ancestry).into_owned();
        // A lowering folded already reaches only the acts it had not seen.
        let reaches = |by: &Option<ActId>| by.is_none_or(|b| act.reaches_by(&b));
        let unseen = e.widenings.iter().rev().take_while(|(w, _)| !saw(act.parents, act.ancestry, w)).count();
        if e.widenings.iter().all(|(w, _)| saw(act.parents, act.ancestry, w)) {
            known.line_maxima = e.maxima_with(reaches);
            known.narrowings = narrowings;
        } else {
            // The act is judged under the Grant before the first widening it had not seen: that
            // version's lowerings reach it by the same rule, and each later version only lowers.
            let first = e.widenings.len() - unseen;
            if let Some((lowered, given)) = e.lowered_before.get(first).filter(|(l, _)| unseen > 0 && !l.is_empty()) {
                let mut most = crate::fold::maxima_of(given, lowered, reaches);
                for later in e.widenings[first + 1..].iter().map(|(_, g)| g).chain(std::iter::once(&e.grant)) {
                    crate::fold::merge_min(&mut most, later.line_maxima.clone());
                }
                known.line_maxima = most;
            }
            // Every narrowing of the versions the act is judged under stays (kept by
            // `version_of_widenings`); the proved ones not folded yet are added.
            known.narrowings.extend(narrowings);
        }
        for (line, most) in lower {
            known.line_maxima.entry(line).and_modify(|m| *m = (*m).min(most)).or_insert(most);
        }
        return Some(Cow::Owned(known));
    }
    if e.state != GrantState::Standing {
        return None;
    }
    let Some(a) = at else { return Some(Cow::Borrowed(&e.grant)) };
    if !e.stood_at(a.parents, a.ancestry) {
        return None;
    }
    Some(version_of_widenings(e, a.parents, a.ancestry))
}

/// The Grant as an act with these parents knew it: a widening it had not seen does not count.
fn version_of_widenings<'p>(e: &'p crate::fold::Entry, parents: &[ActId], ancestry: &Ancestry) -> Cow<'p, Grant> {
    let a = AtParents { parents, ancestry, act: None };
    let unknown = e.widenings.iter().rev().take_while(|(act, _)| !saw(a.parents, a.ancestry, act)).count();
    if unknown == 0 {
        return Cow::Borrowed(&e.grant);
    }
    let first = e.widenings.len() - unknown;
    let mut known = e.widenings[first].1.clone();
    for later in e.widenings[first + 1..].iter().map(|(_, g)| g).chain(std::iter::once(&e.grant)) {
        known.narrowings.extend(later.narrowings.iter().cloned());
        for (line, most) in &later.line_maxima {
            known.line_maxima.entry(*line).and_modify(|m| *m = (*m).min(*most)).or_insert(*most);
        }
    }
    Cow::Owned(known)
}

/// The power by which a Grant names one Setting key (card T15): `setting.key.<key>`. A risky key is
/// changed only by the Owner or under a Grant of the Owner's that names it; a Grant names it by
/// holding this power. `Allowed` says it as any power: judged for `setting_key_power(key)`, the yes
/// is under the Grant that names the key. Who gave that Grant is a further question:
/// [`owner_grants_naming`] answers it. `None` when the key's name is too long to carry the prefix
/// as a name: no Grant names such a key, and only an Owner changes it if it is risky.
pub fn setting_key_power(key: &Name) -> Option<Name> {
    Name::parse(&format!("{SETTING_KEY_PREFIX}.{key}")).ok()
}

const SETTING_KEY_PREFIX: &str = "setting.key";

/// The Setting keys a Grant names, in name order.
pub fn setting_keys_named(grant: &Grant) -> Vec<Name> {
    let prefix = Name::new(SETTING_KEY_PREFIX);
    grant
        .powers
        .iter()
        .filter(|p| p.is_under(&prefix) && *p != &prefix)
        .filter_map(|p| Name::parse(&p.as_str()[SETTING_KEY_PREFIX.len() + 1..]).ok())
        .collect()
}

/// Every standing Grant GIVEN BY AN OWNER that `holder` holds at `at` now, with the Setting keys
/// each names (Setting's `OwnerGrant`). Every candidate is tested, not the first Grant that gives
/// a power. The giver is an Owner live: the vault's first Owner, or a person who is an Owner now.
/// A Grant whose naming is narrowed away at `at`, that ran out by `now`, or whose holder is out,
/// names nothing here.
pub fn owner_grants_naming_keys(
    holder: &Holder,
    at: &Reach,
    part: &GrantPart,
    people: &PeoplePart,
    chain: &ParentChain,
    now: Moment,
) -> Vec<(GrantId, Vec<Name>)> {
    if holder.as_person().is_some_and(|p| !people.is_in(&p)) {
        return Vec::new();
    }
    part.standing_of(holder)
        .into_iter()
        .filter(|g| !g.kind.is_proposal())
        .filter(|g| match g.giver {
            Giver::Root => true,
            Giver::Person(p) => is_owner(p, part, people),
            Giver::Build { .. } => false,
        })
        .filter(|g| g.kind.ends().is_none_or(|ends| now < ends) && g.reach.reaches(at, chain))
        .filter_map(|g| {
            let keys: Vec<Name> = setting_keys_named(g)
                .into_iter()
                .filter(|k| {
                    setting_key_power(k).is_some_and(|power| {
                        !part.suppressed(*holder, &power, at, chain, now, None)
                            && !g
                                .narrowings
                                .iter()
                                .any(|n| n.removes.contains(&power) && n.at.reaches(at, chain))
                    })
                })
                .collect();
            (!keys.is_empty()).then_some((g.id, keys))
        })
        .collect()
}

/// "Which standing Grants given by an Owner name this key for this holder" (card T15), in id order.
pub fn owner_grants_naming(
    holder: &Holder,
    key: &Name,
    at: &Reach,
    part: &GrantPart,
    people: &PeoplePart,
    chain: &ParentChain,
    now: Moment,
) -> Vec<GrantId> {
    owner_grants_naming_keys(holder, at, part, people, chain, now)
        .into_iter()
        .filter(|(_, keys)| keys.contains(key))
        .map(|(id, _)| id)
        .collect()
}

/// "Is this an owner's proof" (step 2, choice 17), answered by Grant with People: the person is in
/// and holds a standing Owner's Grant. How the person was proved is People's.
// CHOICE[C24]: Grant and People, not Vault, decide whether a proof is an Owner's.
pub fn is_owner(person: PersonId, part: &GrantPart, people: &PeoplePart) -> bool {
    owner_grant_of(person, part, people).is_some()
}

/// The Owners who are in, in id order.
pub fn owners(part: &GrantPart, people: &PeoplePart) -> Vec<PersonId> {
    let mut out: Vec<PersonId> = part
        .all()
        .filter(|(g, s)| *s == GrantState::Standing && is_owner_grant(g))
        .filter_map(|(g, _)| g.holder.as_person())
        .filter(|p| people.is_in(p))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The @owners selector comes from standing Owner Grants, not a circle binding. A Limit
/// can take a seat out of service without destroying its Grant or preventing later release.
pub fn available_owners(part: &GrantPart, people: &PeoplePart, now: Moment) -> Vec<PersonId> {
    owners(part, people)
        .into_iter()
        .filter(|p| {
            !part.suppressed(
                Holder::person(*p),
                &core_decls::grant::powers::GIVE,
                &Reach::Vault,
                &ParentChain::default(),
                now,
                None,
            )
        })
        .collect()
}

pub fn governor_live(
    part: &GrantPart,
    person: PersonId,
    key: &Name,
    area: Place,
    chain: &ParentChain,
    now: Moment,
    at: Option<&ActAt<'_>>,
) -> bool {
    setting_key_power(key).is_some_and(|power| {
        !part.suppressed(
            Holder::person(person),
            &power,
            &Reach::At(area),
            chain,
            now,
            at.map(AtParents::of_act),
        )
    })
}

#[allow(clippy::too_many_arguments)]
pub fn suppressed_at(
    part: &GrantPart,
    subject: Holder,
    power: &Name,
    reach: &Reach,
    chain: &ParentChain,
    now: Moment,
    at: Option<&ActAt<'_>>,
) -> bool {
    part.suppressed(subject, power, reach, chain, now, at.map(AtParents::of_act))
}

/// One budget and one visited set per positive path. Walking iteratively keeps
/// even an intentionally large Setting independent of the thread's stack.
pub(crate) struct Walk {
    remaining: usize,
    visited: std::collections::BTreeSet<GrantId>,
}

impl Walk {
    pub(crate) fn new(part: &GrantPart) -> Self {
        Self {
            remaining: part.policy.max_hops,
            visited: Default::default(),
        }
    }
    pub(crate) fn step(&mut self, id: GrantId) -> bool {
        if self.remaining == 0 || !self.visited.insert(id) {
            return false;
        }
        self.remaining -= 1;
        true
    }
}

impl GrantPart {
    pub(crate) fn bound_parent(&self, id: GrantId) -> Option<GrantId> {
        match self.circles.direct.get(&id)?.regime {
            Regime::Independent => None,
            Regime::Bound { sponsor_basis } => Some(sponsor_basis),
        }
    }
}

/// Historical parents and the shipped role defaults of a registered act
/// power must follow every sponsor, not only the first grant in the chain.
pub(crate) struct GrantContext<'a> {
    pub(crate) at: Option<AtParents<'a>>,
    pub(crate) defaults: Option<&'a std::collections::BTreeSet<Name>>,
}

/// Whether one Grant gives `power` at `at` now, and with which line maxima. A role grant whose
/// table cannot be read gives nothing and says why.
#[allow(clippy::too_many_arguments)]
pub(crate) fn grant_gives(
    part: &GrantPart,
    id: GrantId,
    power: &Name,
    at: &Reach,
    table: Result<&RoleTable, &Refusal>,
    people: &PeoplePart,
    chain: &ParentChain,
    now: Moment,
    passing_on: bool,
    depth: u8,
    context: Option<GrantContext<'_>>,
) -> Result<Option<(bool, BTreeMap<Id, u64>)>, Refusal> {
    let at_parents = context.as_ref().and_then(|cx| cx.at);
    let defaults = context.and_then(|cx| cx.defaults);
    let mut walk = Walk::new(part);
    let mut id = id;
    let mut maxima = BTreeMap::new();
    // The caller already proved membership for this particular clause.
    if let Some(clause) = part.circles.clauses.get(&id) {
        let Regime::Bound { sponsor_basis } = clause.give.regime else {
            return Ok(None);
        };
        if !clause.give.reach.reaches(at, chain)
            || !clause.give.powers.contains(power)
            || passing_on
            || !walk.step(id)
        {
            return Ok(None);
        }
        id = sponsor_basis;
    }
    for _ in 0..depth {
        let Some(left) = walk.remaining.checked_sub(1) else {
            return Ok(None);
        };
        walk.remaining = left;
    }
    loop {
        let Some(g) = version_of(part, &id, at_parents) else {
            return Ok(None);
        };
        if let Some(p) = g.holder.as_person()
            && !people.is_in(&p)
        {
            return Ok(None);
        }
        if (depth != 0 || !walk.visited.is_empty())
            && part.suppressed(g.holder, power, at, chain, now, at_parents)
        {
            return Ok(None);
        }
        // GR-7 with VA-11: an end by time is taken when this machine's own clock is past it.
        if g.kind.ends().is_some_and(|ends| now >= ends) {
            return Ok(None);
        }
        if passing_on && walk.visited.is_empty() && !g.kind.may_pass_on() {
            return Ok(None);
        }
        if !g.reach.reaches(at, chain) {
            return Ok(None);
        }
        // Narrowing along the chain: a narrowing at any ancestor of the place applies; the strictest wins.
        if g.narrowings
            .iter()
            .any(|n| n.removes.contains(power) && n.at.reaches(at, chain))
        {
            return Ok(None);
        }
        let named = is_owner_grant(&g)
            || g.powers.contains(power)
            || match &g.role {
                None => false,
                Some(r) if crate::act_power::verb_of_act_power(power).is_some() => {
                    part.role_power_allows_at(r, power, at, chain, table, at_parents, defaults)?
                }
                Some(r) => table
                    .map_err(Clone::clone)?
                    .powers_of(r)
                    .is_some_and(|s| s.contains(power)),
            };
        if !named {
            return Ok(None);
        }
        crate::fold::merge_min(&mut maxima, g.line_maxima.clone());
        let parent = if g.kind.is_delegate() {
            let Some(parent) = g.parent else {
                return Ok(None);
            };
            Some(parent)
        } else {
            part.bound_parent(g.id)
        };
        let Some(parent) = parent else {
            let result = Some((g.kind.is_proposal(), maxima));
            return Ok(if walk.visited.is_empty() && depth == 0 {
                result
            } else {
                result.filter(|(is_proposal, _)| !*is_proposal)
            });
        };
        if !walk.step(id) || g.kind.is_proposal() {
            return Ok(None);
        }
        id = parent;
    }
}

/// Whether `actor` holds `power` at `at` now, and under which Grant. `passing_on` asks for a Grant
/// that lets its holder give (the give's rule), which only an ordinary Grant or an Owner does.
#[allow(clippy::too_many_arguments)]
pub(crate) fn holds(
    actor: &Holder,
    power: &Name,
    at: &Reach,
    part: &GrantPart,
    table: Result<&RoleTable, &Refusal>,
    people: &PeoplePart,
    chain: &ParentChain,
    now: Moment,
    passing_on: bool,
) -> Result<(Basis, BTreeMap<Id, u64>), Refusal> {
    holds_at(actor, power, at, part, table, people, chain, now, passing_on, None)
}

/// [`holds`], at an act's parents when `at_parents` is given.
#[allow(clippy::too_many_arguments)]
pub(crate) fn holds_at(
    actor: &Holder,
    power: &Name,
    at: &Reach,
    part: &GrantPart,
    table: Result<&RoleTable, &Refusal>,
    people: &PeoplePart,
    chain: &ParentChain,
    now: Moment,
    passing_on: bool,
    at_parents: Option<AtParents<'_>>,
) -> Result<(Basis, BTreeMap<Id, u64>), Refusal> {
    let positive = positive_path(
        actor, power, at, part, table, people, chain, now, passing_on, at_parents,
    )?;
    if part.suppressed(*actor, power, at, chain, now, at_parents) {
        return Err(Refusal::new(
            words::MISSING_POWER,
            "a principal restriction applies here",
        ));
    }
    Ok(positive)
}

#[allow(clippy::too_many_arguments)]
fn positive_path(
    actor: &Holder,
    power: &Name,
    at: &Reach,
    part: &GrantPart,
    table: Result<&RoleTable, &Refusal>,
    people: &PeoplePart,
    chain: &ParentChain,
    now: Moment,
    passing_on: bool,
    at_parents: Option<AtParents<'_>>,
) -> Result<(Basis, BTreeMap<Id, u64>), Refusal> {
    if let Some(p) = actor.as_person() {
        if !people.is_in(&p) && (people.standing(&p).is_some() || passing_on) {
            return Err(Refusal::new(words::NOT_STANDING, "the actor is not in the vault"));
        }
        if let Some(owner) = owner_grant_at(p, part, people, at_parents) {
            return Ok((Basis::Owner(owner), BTreeMap::new()));
        }
    }
    let mut proposal = None;
    let mut unreadable = None;
    let history = || at_parents.map(|at| GrantContext { at: Some(at), defaults: None });
    for g in candidates(part, actor, at_parents) {
        match grant_gives(
            part, g.id, power, at, table, people, chain, now, passing_on, 0, history(),
        ) {
            Ok(Some((false, maxima))) => return Ok((Basis::Grant(g.id), maxima)),
            Ok(Some((true, maxima))) => {
                proposal.get_or_insert((Basis::Grant(g.id), maxima));
            }
            Ok(None) => {}
            Err(r) => unreadable = Some(r),
        }
    }
    if !passing_on
        && actor
            .as_person()
            .is_none_or(|p| people.standing(&p).is_none() || people.is_in(&p))
    {
        for clause in part.conditional(*actor, true, power, now, at_parents) {
            if let Some((false, maxima)) = grant_gives(
                part, clause.id, power, at, table, people, chain, now, false, 0, history(),
            )? {
                return Ok((Basis::Grant(clause.id), maxima));
            }
        }
    }
    if actor.as_person().is_some_and(|p| !people.is_in(&p)) {
        return Err(Refusal::new(
            words::NOT_STANDING,
            "the actor is not in the vault",
        ));
    }
    if let Some(found) = proposal {
        return Ok(found);
    }
    Err(unreadable.unwrap_or_else(|| {
        Refusal::new(words::MISSING_POWER, format!("no standing Grant gives {power} here: a missing power is a missing verb"))
    }))
}

/// An unverified caller has no direct or member paths. The Gate may ask for
/// the unverified fallback only; a name supplied by that caller proves nothing.
#[allow(clippy::too_many_arguments)]
pub fn judge_unverified(
    principal: Holder,
    power: &Name,
    at: &Reach,
    part: &GrantPart,
    table: Result<&RoleTable, &Refusal>,
    people: &PeoplePart,
    chain: &ParentChain,
    now: Moment,
) -> Verdict {
    for c in part.conditional(principal, false, power, now, None) {
        if let Ok(Some((false, line_maxima))) = grant_gives(
            part, c.id, power, at, table, people, chain, now, false, 0, None,
        ) && !part.suppressed(principal, power, at, chain, now, None)
        {
            return Verdict::Yes(Allowed {
                under: vec![Under {
                    holder: principal,
                    basis: Basis::Grant(c.id),
                }],
                line_maxima,
            });
        }
    }
    Verdict::No(Refusal::new(
        words::MISSING_POWER,
        "no unverified fallback power here",
    ))
}

/// THE judgement: may `actor` use `power` at `at` now? Yes under which Grant, or a refusal with a
/// declared word. Checked live at every act (GA-2), against the folded state handed in (GR-1).
///
/// `role_table` is the value of [`crate::KEY_ROLE_TABLE`] in force; when it cannot be read, a Grant
/// of a role gives nothing (never everything), and an Owner still holds every power, so an
/// unreadable table never shuts the Owner out.
// TRIAL[grant-9]: GR-8 needs the machine of the act and its naming, which are Machine's; this judgement is not handed them, and `judge_on_machine` (second pass) is the one that is.
#[allow(clippy::too_many_arguments)]
pub fn judge(
    actor: &Holder,
    power: &Name,
    at: &Reach,
    part: &GrantPart,
    role_table: &Value,
    people: &PeoplePart,
    parents: &ParentChain,
    now: Moment,
) -> Verdict {
    let table = RoleTable::read(role_table);
    judge_with(actor, power, at, part, table.as_ref(), people, parents, now)
}

/// [`judge`] with the role table already read, for a Gate that keeps one [`RoleTable`] per value in
/// force instead of reading the `Value` on every act.
#[allow(clippy::too_many_arguments)]
pub fn judge_with(
    actor: &Holder,
    power: &Name,
    at: &Reach,
    part: &GrantPart,
    table: Result<&RoleTable, &Refusal>,
    people: &PeoplePart,
    parents: &ParentChain,
    now: Moment,
) -> Verdict {
    match holds(actor, power, at, part, table, people, parents, now, false) {
        Ok((basis, line_maxima)) => Verdict::Yes(Allowed { under: vec![Under { holder: *actor, basis }], line_maxima }),
        Err(r) => Verdict::No(r),
    }
}

/// [`judge_with`] for the fold's use: the judgement of an act by the Grants as they stood at its
/// parents (step 2, 3.3: "People, Machine and Grant say what standing the signer had in the state
/// as it stood at the act's parents"; gate-g4-6). A Grant counts only when the act that started it
/// is among the act's ancestors and no end of it is held here (as Machine's `stood_at`); a widening
/// the act did not know of does not count for it, every narrowing does. An Owner's Grant counts
/// on the same terms. `chain` is the chain of parents of the act's place; `parents` are the act's
/// own parents in the log; `ancestry` is Vault's, of the log this machine holds.
#[allow(clippy::too_many_arguments)]
pub fn judge_at(
    actor: &Holder,
    power: &Name,
    at: &Reach,
    part: &GrantPart,
    table: Result<&RoleTable, &Refusal>,
    people: &PeoplePart,
    chain: &ParentChain,
    now: Moment,
    parents: &[ActId],
    ancestry: &Ancestry,
) -> Verdict {
    let at_parents = Some(AtParents { parents, ancestry, act: None });
    match holds_at(actor, power, at, part, table, people, chain, now, false, at_parents) {
        Ok((basis, line_maxima)) => Verdict::Yes(Allowed { under: vec![Under { holder: *actor, basis }], line_maxima }),
        Err(r) => Verdict::No(r),
    }
}

/// The judgement of deferred work (GR15): `actor` may use `power` at `at` now under EXACTLY the
/// Grant its work was admitted under, and under no other Grant it holds. The Grant must be the
/// actor's and stand now (a take-back ends the work's power at once); an Owner's Grant still holds
/// every power. A child with no Grant of its own runs under its parent's ([`admitted_grant`]).
// PORTED FROM crates/oneiron/src/task_authority/mod.rs (the exact admitted Grant of deferred work; its facts are the Grant's id, kept by the work).
#[allow(clippy::too_many_arguments)]
pub fn judge_under(
    admitted: GrantId,
    actor: &Holder,
    power: &Name,
    at: &Reach,
    part: &GrantPart,
    table: Result<&RoleTable, &Refusal>,
    people: &PeoplePart,
    chain: &ParentChain,
    now: Moment,
) -> Verdict {
    let refused = || Verdict::No(Refusal::new(words::MISSING_POWER, format!("the Grant this work was admitted under does not give {power} here now")));
    let not_standing = || {
        Verdict::No(Refusal::new(
            words::NOT_STANDING,
            "the actor is not in the vault",
        ))
    };
    let verified = actor.as_person().is_none_or(|p| people.is_in(&p));
    if actor
        .as_person()
        .is_some_and(|p| !people.is_in(&p) && people.standing(&p).is_some())
    {
        return not_standing();
    }
    if part.suppressed(*actor, power, at, chain, now, None) {
        return refused();
    }
    if part.circles.clauses.contains_key(&admitted) {
        if !part
            .conditional(*actor, verified, power, now, None)
            .any(|c| c.id == admitted)
        {
            return refused();
        }
        return match grant_gives(
            part, admitted, power, at, table, people, chain, now, false, 0, None,
        ) {
            Ok(Some((false, line_maxima))) => Verdict::Yes(Allowed {
                under: vec![Under {
                    holder: *actor,
                    basis: Basis::Grant(admitted),
                }],
                line_maxima,
            }),
            _ => refused(),
        };
    }
    if !verified {
        return not_standing();
    }
    let Some((g, _)) = part.grant(&admitted) else { return refused() };
    if g.holder != *actor || !part.standing_of(actor).iter().any(|s| s.id == admitted) {
        return refused();
    }
    if is_owner_grant(g) {
        return Verdict::Yes(Allowed { under: vec![Under { holder: *actor, basis: Basis::Owner(admitted) }], line_maxima: BTreeMap::new() });
    }
    match grant_gives(part, admitted, power, at, table, people, chain, now, false, 0, None) {
        Ok(Some((_, line_maxima))) => Verdict::Yes(Allowed {
            under: vec![Under {
                holder: *actor,
                basis: Basis::Grant(admitted),
            }],
            line_maxima,
        }),
        Ok(None) => refused(),
        Err(r) => Verdict::No(r),
    }
}

/// The Grants a piece of deferred work was bound to, oldest first; it runs under the last (GR15,
/// GR16). Run keeps the value with the work and writes a rebinding in the commit that admits it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkBinding {
    pub holder: Holder,
    pub grants: Vec<GrantId>,
}

impl WorkBinding {
    /// Work admitted under one Grant of its holder.
    pub fn new(holder: Holder, admitted: GrantId) -> WorkBinding {
        WorkBinding { holder, grants: vec![admitted] }
    }
    /// The Grant the work runs under now, for [`judge_under`].
    pub fn current(&self) -> GrantId {
        *self.grants.last().expect("a binding holds the Grant it was admitted under")
    }
    /// GR16: only the work's own holder, waking, rebinds it, and only to a Grant of its own that
    /// stands now; the earlier bindings are kept. A rebinding to the Grant it runs under writes
    /// nothing new.
    ///
    /// This takes no clock and no People state: it cannot tell a successor that ran out by the
    /// machine's own clock, or whose holder is out of the vault.
    pub fn rebind(&self, by: &Holder, successor: GrantId, part: &GrantPart) -> Result<WorkBinding, Refusal> {
        if *by != self.holder {
            return Err(Refusal::new(words::NOT_THE_WORKS_HOLDER, "only the holder of deferred work rebinds it"));
        }
        if !part.standing_of(by).iter().any(|g| g.id == successor) {
            return Err(Refusal::new(words::NOT_STANDING, "the work is rebound only to a Grant of its holder that stands now"));
        }
        let mut next = self.clone();
        if self.current() != successor {
            next.grants.push(successor);
        }
        Ok(next)
    }
}

/// The Grant a piece of deferred work runs under: its own, else its parent's (GR15).
pub fn admitted_grant(own: Option<GrantId>, parent: GrantId) -> GrantId {
    own.unwrap_or(parent)
}

/// The judgement of one act with every end the Gate's first pass proved (card T2): the Grants as
/// they stood for this act, read by [`stands_for`]. A Grant counts only when the act that started
/// it is among the act's ancestors and every proved end of it held here has the act among its own
/// ancestors; a narrowing reaches the acts it had not seen. It gives the same answer whichever of
/// the act and an end of its moment the fold met first.
// PORTED FROM crates/oneiron/src/authority/act_standing.rs (an act judged on the standing it had, at its parents; now with the ends held).
#[allow(clippy::too_many_arguments)]
pub fn judge_act(
    actor: &Holder,
    power: &Name,
    at: &Reach,
    part: &GrantPart,
    table: Result<&RoleTable, &Refusal>,
    people: &PeoplePart,
    chain: &ParentChain,
    now: Moment,
    act: &ActAt<'_>,
) -> Verdict {
    match holds_at(actor, power, at, part, table, people, chain, now, false, Some(AtParents::of_act(act))) {
        Ok((basis, line_maxima)) => Verdict::Yes(Allowed { under: vec![Under { holder: *actor, basis }], line_maxima }),
        Err(r) => Verdict::No(r),
    }
}

/// [`judge_with`] for an act that runs on a machine: GR-8, "An agent's Grant counts on a machine
/// only where that machine is named for the agent" (step 3, 1.8; ARCH-0093 1.6). `reach` is
/// Machine's answer for this actor on this machine (`core_machine::naming::agent_reach`), handed as
/// a plain value. For an agent whose reach there is [`AgentReach::Proposes`], a yes becomes
/// `grant.machine_not_named`: the Gate holds its write as a proposal for a holder to tap. A
/// refusal for a missing power stays that refusal. An actor that is no agent is judged as by
/// [`judge_with`] whatever `reach` says.
// PORTED FROM crates/oneiron/src/authority/agent_grant_bound.rs and crates/oneiron/src/authority/agent_grant_act.rs (an agent's Grant is an ordinary Grant, counted on a machine named for the agent, GR15).
#[allow(clippy::too_many_arguments)]
pub fn judge_on_machine(
    actor: &Holder,
    power: &Name,
    at: &Reach,
    part: &GrantPart,
    table: Result<&RoleTable, &Refusal>,
    people: &PeoplePart,
    chain: &ParentChain,
    now: Moment,
    reach: AgentReach,
) -> Verdict {
    let verdict = judge_with(actor, power, at, part, table, people, chain, now);
    let is_agent = actor.as_person().is_some_and(|p| people.kind(&p) == Some(PersonKind::Agent));
    match verdict {
        Verdict::Yes(_) if is_agent && reach == AgentReach::Proposes => Verdict::No(Refusal::new(
            words::MACHINE_NOT_NAMED,
            "this machine is not named for the agent: its writes wait as proposals, and a holder taps",
        )),
        other => other,
    }
}

/// The judgement under several holders at once, taking the strictest: an act for a caller by a
/// pack runs under the stricter of the caller's Grant and the pack's own, and an inner call under
/// every Grant on the way (DESIGN.md 4.3; step 2, 4.4 item 3). Yes only when every holder says yes;
/// on each line the lowest maximum.
#[allow(clippy::too_many_arguments)]
pub fn judge_all(
    actors: &[Holder],
    power: &Name,
    at: &Reach,
    part: &GrantPart,
    role_table: &Value,
    people: &PeoplePart,
    parents: &ParentChain,
    now: Moment,
) -> Verdict {
    judge_all_with(actors, power, at, part, RoleTable::read(role_table).as_ref(), people, parents, now)
}

/// [`judge_all`] with the role table already read: for a caller that judges many powers for the same holders at the
/// same place (the list of verbs, each verb's power), reading the table in force once and not once a power.
#[allow(clippy::too_many_arguments)]
pub fn judge_all_with(
    actors: &[Holder],
    power: &Name,
    at: &Reach,
    part: &GrantPart,
    table: Result<&RoleTable, &Refusal>,
    people: &PeoplePart,
    parents: &ParentChain,
    now: Moment,
) -> Verdict {
    if actors.is_empty() {
        return Verdict::No(Refusal::new(words::MISSING_POWER, "no holder to judge under"));
    }
    let mut all = Allowed { under: Vec::new(), line_maxima: BTreeMap::new() };
    for actor in actors {
        match judge_with(actor, power, at, part, table, people, parents, now) {
            Verdict::No(r) => return Verdict::No(r),
            Verdict::Yes(a) => {
                all.under.extend(a.under);
                for (line, most) in a.line_maxima {
                    all.line_maxima.entry(line).and_modify(|m| *m = (*m).min(most)).or_insert(most);
                }
            }
        }
    }
    Verdict::Yes(all)
}

/// The judgement for an act on a person's own data: only that person answers (ARCH-0082 "A
/// person's own data: that person"). Yes for the person themselves, or under a yes they gave;
/// no Owner, role or ladder climbs past them. The Gate calls this instead of [`judge`] when the act
/// touches data that is about `about`.
pub fn judge_own_data(
    actor: &Holder,
    power: &Name,
    about: PersonId,
    at: &Reach,
    part: &GrantPart,
    people: &PeoplePart,
    parents: &ParentChain,
) -> Verdict {
    if !people.is_in(&about) {
        return Verdict::No(Refusal::new(words::NOT_STANDING, "the person the data is about is not in the vault"));
    }
    if *actor == Holder::person(about) {
        return Verdict::Yes(Allowed { under: vec![Under { holder: *actor, basis: Basis::Itself }], line_maxima: BTreeMap::new() });
    }
    if let Some(p) = actor.as_person()
        && !people.is_in(&p)
    {
        return Verdict::No(Refusal::new(words::NOT_STANDING, "the actor is not in the vault"));
    }
    let found = part.own_data.values().find(|(g, s)| {
        *s == GrantState::Standing
            && g.about == about
            && g.holder == *actor
            && g.powers.contains(power)
            && g.reach.reaches(at, parents)
    });
    match found {
        Some((g, _)) => {
            Verdict::Yes(Allowed { under: vec![Under { holder: *actor, basis: Basis::OwnData(g.id) }], line_maxima: BTreeMap::new() })
        }
        None => Verdict::No(Refusal::new(words::OWN_DATA_NOT_THEIRS, "only the person this data is about says yes to it")),
    }
}

/// The judgement of a guest of another vault, inside one pact's namespace: the guest Grant that
/// gives it, or a refusal. A guest is not a holder of the vault's Grants: this reads only the
/// pact, never the vault's Grants, and gives no more than reading or proposing back.
pub fn judge_guest(pact: PactId, guest: Id, power: GuestPower, place: &Place, part: &GrantPart) -> Result<GrantId, Refusal> {
    let p = part
        .pact(&pact)
        .filter(|p| p.standing)
        .ok_or_else(|| Refusal::new(words::PACT_NOT_STANDING, "no standing pact"))?;
    if !crate::pact::lets_guest(p, power, place) {
        return Err(Refusal::new(words::GUEST_NEVER_WIDENS, "the pact's terms in force do not show this here"));
    }
    p.guests
        .values()
        .find(|g| g.state == GrantState::Standing && g.guest == guest && g.powers.contains(&power) && place.is_inside(&g.place))
        .map(|g| g.id)
        .ok_or_else(|| Refusal::new(words::GUEST_NEVER_WIDENS, "the guest Grant does not give this here"))
}
