//! Membership is a condition on Grants, not a second decision about a verb.
//! Keep immutable starts and monotone ends: order of arrival is not causality.
use crate::access::{Policy, Visibility};
use crate::fold::{self, Decided, History, act_kinds as k, authority, owning, refuse, signer};
use crate::judge::{AtParents, grant_gives, is_owner_grant};
use crate::types::*;
use crate::{Ends, GrantPart, RoleTable, owners, powers, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_people::{PeoplePart, PersonId};
use core_rows::scope::Moment;
use core_scope::ParentChain;
use core_vault::ActId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const STARTER: Purpose = Purpose::new("grant.starter");
pub const REVISION: Purpose = Purpose::new("grant.revision");
pub const OWNERS: &str = "@owners";

/// Stable built-in slots within this vault. Their display labels may change.
pub fn starter(slot: &str) -> CircleRef {
    CircleRef(Id::of(STARTER, &[slot.as_bytes()]))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CircleBook {
    pub definitions: BTreeMap<CircleRef, Circle>,
    #[serde(default)]
    pub restrictive_since: BTreeMap<CircleRef, Moment>,
    pub clauses: BTreeMap<GrantId, Clause>,
    pub direct: BTreeMap<GrantId, GiveV2>,
    pub bindings: BTreeMap<BindingId, Binding>,
    pub limits: BTreeMap<Id, IssuedLimit>,
    pub deltas: BTreeMap<Id, MaterializedDelta>,
}

impl CircleBook {
    pub fn seed(&mut self, root: GrantId) {
        use powers::{ARCHIVE, DELETE_OWN, READ, SHARE_OWN, WORK};
        let defaults: [(&str, &[Name]); 7] = [
            ("inner", &[READ, WORK, SHARE_OWN, DELETE_OWN, ARCHIVE]),
            ("family", &[READ, WORK, SHARE_OWN]),
            ("work", &[READ, WORK, DELETE_OWN]),
            ("collaborators", &[READ, WORK]),
            ("guests", &[READ]),
            ("sandboxed", &[]),
            ("stranger", &[]),
        ];
        for (slot, powers) in defaults {
            let circle = starter(slot);
            self.definitions.insert(
                circle,
                Circle {
                    id: circle,
                    label: slot.into(),
                    reach: Reach::Vault,
                    membership_envelope: [READ, WORK, SHARE_OWN, DELETE_OWN, ARCHIVE].into(),
                    restrictions: BTreeSet::new(),
                    obligations: BTreeSet::new(),
                },
            );
            if powers.is_empty() {
                continue;
            }
            let id = GrantId::of(&[b"starter", &root.0.to_stored(), &circle.0.to_stored()]);
            self.clauses.insert(
                id,
                Clause {
                    id,
                    give: GiveV2 {
                        target: GrantTarget::Conditional(circle),
                        powers: powers.iter().cloned().collect(),
                        reach: Reach::Vault,
                        regime: Regime::Bound {
                            sponsor_basis: root,
                        },
                        authored_under: root,
                        parents: BTreeSet::new(),
                        change_set_id: root.0,
                        kind: GrantKind::Ordinary,
                    },
                    giver: Giver::Root,
                    start: None,
                    revocations: BTreeSet::new(),
                },
            );
        }
    }

    pub fn retain_known(&mut self, known: &BTreeSet<ActId>) {
        let saw = |id: &Id| known.contains(&ActId(*id));
        self.clauses.retain(|_, c| {
            c.revocations.retain(saw);
            c.start.as_ref().is_none_or(saw)
        });
        self.bindings.retain(|_, b| {
            b.ends.retain(saw);
            b.releases.retain(saw);
            for acks in b.confirmations.values_mut() {
                acks.retain(saw);
            }
            b.state = b.state_at(&self.definitions, &self.restrictive_since, Moment(0), None);
            saw(&b.add)
        });
        self.limits.retain(|id, l| {
            l.releases.retain(saw);
            saw(id)
        });
    }

    pub fn end_subject(&mut self, subject: Holder, by: Option<ActId>) {
        for b in self
            .bindings
            .values_mut()
            .filter(|b| b.member.subject == subject)
        {
            let end = by.map_or(b.add, |a| a.0);
            b.ends.insert(end);
            if !self
                .definitions
                .get(&b.member.circle)
                .is_some_and(Circle::restrictive)
            {
                b.releases.insert(end);
            }
            b.state = b.state_at(&self.definitions, &self.restrictive_since, Moment(0), None);
            for delta in self.deltas.values_mut() {
                delta.via.remove(&b.id);
            }
        }
    }

    /// Confirmation is scoped to a circle and only to pairs actually seen by
    /// the author. An unrelated edit, a denial or an unproved parent cannot do it.
    fn confirm(&mut self, circle: CircleRef, d: &Decided) {
        for b in self
            .bindings
            .values_mut()
            .filter(|b| b.member.circle == circle)
        {
            if !d.history.knows(&ActId(b.add)) {
                continue;
            }
            for c in self.clauses.values() {
                if c.give.target == GrantTarget::Conditional(circle)
                    && let Some(start) = c.start
                    && d.history.knows(&ActId(start))
                    && !b.parents.contains(&start)
                    && !c.give.parents.contains(&b.add)
                {
                    b.confirmations.entry(c.id).or_default().insert(d.seed);
                }
            }
        }
    }
}

fn seen(at: Option<AtParents<'_>>, id: &Id) -> bool {
    at.is_none_or(|a| fold::saw(a.parents, a.ancestry, &ActId(*id)))
}

fn reaches(at: Option<AtParents<'_>>, end: &Id) -> bool {
    at.and_then(|a| a.act)
        .is_none_or(|a| a.reaches_by(&ActId(*end)))
}

impl Binding {
    fn state_at(
        &self,
        circles: &BTreeMap<CircleRef, Circle>,
        restrictive_since: &BTreeMap<CircleRef, Moment>,
        now: Moment,
        at: Option<AtParents<'_>>,
    ) -> BindingState {
        let expired = self.member.expires.is_some_and(|end| end <= now);
        let proved = at.and_then(|a| a.act).is_some_and(|act| {
            act.ends.iter().any(|end| {
                matches!(end.ends, Ends::Membership(id) if id == self.id)
                    && act.reaches_by(&end.act)
            })
        });
        if !expired && !proved && !self.ends.iter().any(|end| reaches(at, end)) {
            return BindingState::Active;
        }
        let expired_before_restriction = expired
            && self.member.expires.is_some_and(|exp| {
                restrictive_since
                    .get(&self.member.circle)
                    .is_some_and(|since| exp <= *since)
            });
        if circles
            .get(&self.member.circle)
            .is_some_and(Circle::restrictive)
            && !(expired && self.member.timed_release)
            && !expired_before_restriction
            && !self.releases.iter().any(|end| seen(at, end))
        {
            BindingState::RestrictionsOnly
        } else {
            BindingState::Ended
        }
    }

    fn admits(&self, c: &Clause, at: Option<AtParents<'_>>) -> bool {
        self.member
            .pin
            .as_ref()
            .is_none_or(|ids| ids.contains(&c.id))
            && (c.start.is_none_or(|start| self.parents.contains(&start))
                || c.give.parents.contains(&self.add)
                || self
                    .confirmations
                    .get(&c.id)
                    .is_some_and(|acks| acks.iter().any(|a| seen(at, a))))
    }
}

impl IssuedLimit {
    pub fn active(&self, now: Moment) -> bool {
        self.releases.is_empty() && self.limit.expires.is_none_or(|end| now < end)
    }
}

impl GrantPart {
    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    pub fn resolve_policy(&mut self, policy: Policy) {
        self.policy = policy;
    }

    pub fn circles(&self) -> impl Iterator<Item = &Circle> {
        self.circles.definitions.values()
    }

    pub fn template(&self, circle: CircleRef) -> impl Iterator<Item = &Clause> {
        self.circles.clauses.values().filter(move |c| {
            c.give.target == GrantTarget::Conditional(circle) && c.revocations.is_empty()
        })
    }

    pub fn binding(&self, id: BindingId) -> Option<&Binding> {
        self.circles.bindings.get(&id)
    }

    pub fn binding_state(&self, id: BindingId, now: Moment) -> Option<BindingState> {
        Some(self.binding(id)?.state_at(
            &self.circles.definitions,
            &self.circles.restrictive_since,
            now,
            None,
        ))
    }

    pub fn limits(&self, subject: Holder) -> impl Iterator<Item = &IssuedLimit> {
        self.circles
            .limits
            .values()
            .filter(move |l| l.limit.subject == subject)
    }

    /// Even before a lapse is recorded, an expired binding is not a live source.
    pub fn delta(&self, id: Id, now: Moment) -> Option<MaterializedDelta> {
        let mut delta = self.circles.deltas.get(&id)?.clone();
        delta
            .via
            .retain(|b| self.binding_state(*b, now) == Some(BindingState::Active));
        Some(delta)
    }

    pub fn owner_selector(
        &self,
        people: &PeoplePart,
    ) -> BTreeMap<PersonId, Vec<core_secret::PublicKey>> {
        owners(self, people)
            .into_iter()
            .map(|p| (p, people.owner_keys_of(&p)))
            .collect()
    }

    pub fn badges(&self, reader: Holder, subject: Holder, now: Moment) -> Vec<&Circle> {
        let visible = |circle: &&Circle| {
            let visibility = self
                .policy
                .visibility
                .get(&circle.id)
                .unwrap_or(&self.policy.default_visibility);
            let member = |who| {
                self.circles.bindings.values().any(|b| {
                    b.member.subject == who
                        && b.member.circle == circle.id
                        && self.binding_state(b.id, now) == Some(BindingState::Active)
                })
            };
            member(subject)
                && match visibility {
                    Visibility::Private => false,
                    Visibility::SelfBadge => reader == subject,
                    Visibility::MemberList => member(reader),
                }
        };
        self.circles().filter(visible).collect()
    }

    pub(crate) fn suppressed(
        &self,
        subject: Holder,
        power: &Name,
        reach: &Reach,
        chain: &ParentChain,
        now: Moment,
        at: Option<AtParents<'_>>,
    ) -> bool {
        if at.and_then(|a| a.act).is_some_and(|act| {
            act.ends.iter().any(|end| {
                let Ends::Limit(limit) = &end.ends else {
                    return false;
                };
                limit.subject == subject
                    && limit.reach.reaches(reach, chain)
                    && limit.expires.is_none_or(|until| now < until)
                    && act.reaches_by(&end.act)
                    && !self.circles.limits.contains_key(&end.act.0)
                    && match &limit.kind {
                        LimitKind::Deny => true,
                        LimitKind::Restrict { removes } => removes.contains(power),
                    }
            })
        }) {
            return true;
        }
        self.limits(subject).any(|l| {
            l.limit.reach.reaches(reach, chain)
                && l.limit.expires.is_none_or(|end| now < end)
                && !l.releases.iter().any(|release| seen(at, release))
                && reaches(at, &l.id)
                && (l.owner_basis || !self.standing_of(&subject).into_iter().any(is_owner_grant))
                && match &l.limit.kind {
                    LimitKind::Deny => true,
                    LimitKind::Restrict { removes } => removes.contains(power),
                }
        }) || self.circles.bindings.values().any(|b| {
            b.member.subject == subject
                && seen(at, &b.add)
                && self
                    .circles
                    .definitions
                    .get(&b.member.circle)
                    .is_some_and(|c| {
                        c.restrictions.contains(power)
                            && c.reach.reaches(reach, chain)
                            && b.state_at(
                                &self.circles.definitions,
                                &self.circles.restrictive_since,
                                now,
                                at,
                            ) != BindingState::Ended
                    })
        })
    }

    pub(crate) fn conditional<'a>(
        &'a self,
        subject: Holder,
        verified: bool,
        power: &'a Name,
        now: Moment,
        at: Option<AtParents<'a>>,
    ) -> impl Iterator<Item = &'a Clause> {
        let bindings = self.circles.bindings.values().filter(move |b| {
            b.member.subject == subject
                && seen(at, &b.add)
                && b.state_at(
                    &self.circles.definitions,
                    &self.circles.restrictive_since,
                    now,
                    at,
                ) == BindingState::Active
        });
        let fallback = if !verified {
            self.policy.fallback.unverified
        } else if bindings.clone().next().is_none() {
            self.policy.fallback.unclassified
        } else {
            None
        };
        self.circles.clauses.values().filter(move |c| {
            let GrantTarget::Conditional(circle) = c.give.target else {
                return false;
            };
            c.give.powers.contains(power)
                && c.start.as_ref().is_none_or(|s| seen(at, s))
                && !c.revocations.iter().any(|e| reaches(at, e))
                && !at.and_then(|a| a.act).is_some_and(|a| {
                    a.ends.iter().any(|e| {
                        matches!(e.ends, Ends::Grant(id) if id == c.id) && a.reaches_by(&e.act)
                    })
                })
                && self
                    .circles
                    .definitions
                    .get(&circle)
                    .is_some_and(|d| d.membership_envelope.contains(power))
                && (fallback == Some(circle)
                    || verified
                        && bindings
                            .clone()
                            .any(|b| b.member.circle == circle && b.admits(c, at)))
        })
    }
}

// The act's own branch supplies the proof. Nothing below trusts a client-supplied
// owner flag, cached preview, or list of supposedly seen acts.
struct Proof<'a> {
    auth: &'a GrantPart,
    people: &'a PeoplePart,
    table: Result<&'a RoleTable, &'a Refusal>,
    chain: &'a ParentChain,
    d: &'a Decided<'a>,
    by: PersonId,
    basis: Option<GrantId>,
}

fn denied(why: &str) -> Refusal {
    refuse(words::GIVER_LACKS_POWER, why)
}

impl Proof<'_> {
    fn permits(&self, power: &Name, reach: &Reach) -> bool {
        let Some(id) = self.basis else { return false };
        let holder = Holder::person(self.by);
        self.auth
            .grant(&id)
            .is_some_and(|(g, _)| g.holder == holder)
            && !self
                .auth
                .suppressed(holder, power, reach, self.chain, self.d.at, None)
            && matches!(
                grant_gives(
                    self.auth,
                    id,
                    power,
                    reach,
                    self.table,
                    self.people,
                    self.chain,
                    self.d.at,
                    true,
                    0,
                    None
                ),
                Ok(Some((false, _)))
            )
    }

    fn owner(&self) -> bool {
        self.d.owning
            && self.permits(&powers::GIVE, &Reach::Vault)
            && self
                .basis
                .and_then(|id| self.auth.grant(&id))
                .is_some_and(|(g, _)| is_owner_grant(g))
    }

    fn require_owner(&self) -> Result<(), Refusal> {
        if self.owner() {
            return Ok(());
        }
        Err(refuse(
            words::OWNER_ONLY,
            "this change needs an Owner basis and an owning proof",
        ))
    }

    fn manager(&self, circle: CircleRef) -> Result<&Circle, Refusal> {
        let c = self
            .auth
            .circles
            .definitions
            .get(&circle)
            .ok_or_else(|| denied("binding needs membership authority here"))?;
        if !self.permits(&powers::ASSIGN_ROLE, &c.reach) {
            return Err(denied("binding needs membership authority here"));
        }
        Ok(c)
    }

    fn limit(&self, limit: Limit, change_set_id: Id) -> Result<IssuedLimit, Refusal> {
        if !self.permits(&powers::TAKE_BACK, &limit.reach) {
            return Err(denied("a Limit needs take-back authority here"));
        }
        if limit.expires.is_some_and(|end| end <= self.d.at) {
            return Err(refuse(
                words::END_NOT_ALLOWED,
                "the Limit would already have expired",
            ));
        }
        let owners = owners(self.auth, self.people);
        if limit
            .subject
            .as_person()
            .is_some_and(|p| owners.contains(&p))
        {
            self.require_owner()?;
            if self.auth.policy.last_owner_lockout
                && limit.reach == Reach::Vault
                && owners.into_iter().all(|p| {
                    let other = Holder::person(p);
                    other == limit.subject
                        || self.auth.suppressed(
                            other,
                            &powers::GIVE,
                            &Reach::Vault,
                            self.chain,
                            self.d.at,
                            None,
                        )
                })
            {
                return Err(refuse(
                    words::LAST_OWNER,
                    "grant.last_owner_lockout protects the last Owner",
                ));
            }
        }
        Ok(IssuedLimit {
            id: self.d.seed,
            issuer: self.by,
            owner_basis: self.owner(),
            authored_under: self.basis.ok_or_else(|| denied("no Limit basis"))?,
            change_set_id,
            limit,
            releases: BTreeSet::new(),
        })
    }

    fn bind(
        &self,
        book: &mut CircleBook,
        member: Membership,
        preview: &mut Preview,
    ) -> Result<(), Refusal> {
        let circle = self.manager(member.circle)?;
        if member.expires.is_some_and(|end| end <= self.d.at) {
            return Err(refuse(
                words::END_NOT_ALLOWED,
                "membership end is not in the future",
            ));
        }
        if member.timed_release || circle.restrictive() {
            self.require_owner()?;
        }
        if member.subject == Holder::person(self.by) && !self.owner() {
            return Err(refuse(
                words::OWN_WIDENING,
                "a manager cannot add themselves",
            ));
        }
        if let Some(pin) = &member.pin
            && !pin
                .iter()
                .all(|id| self.auth.template(member.circle).any(|c| c.id == *id))
        {
            return Err(denied(
                "a pin can only name standing clauses of this circle",
            ));
        }
        let id = BindingId::of(&[&self.d.seed.to_stored()]);
        let parents = self
            .auth
            .template(member.circle)
            .filter_map(|c| c.start)
            .collect();
        let subject = member.subject;
        let circle = member.circle;
        book.confirm(circle, self.d);
        book.bindings.insert(
            id,
            Binding {
                id,
                member,
                state: BindingState::Active,
                change_set_id: preview.change_set_id,
                add: self.d.seed,
                parents,
                confirmations: BTreeMap::new(),
                ends: BTreeSet::new(),
                releases: BTreeSet::new(),
            },
        );
        let unseen_outs = fold::put_outs_unseen(&subject, self.people, self.d);
        if !unseen_outs.is_empty() {
            let restrictive = self
                .auth
                .circles
                .definitions
                .get(&circle)
                .is_some_and(Circle::restrictive);
            if let Some(b) = book.bindings.get_mut(&id) {
                for out in unseen_outs {
                    b.ends.insert(out.0);
                    if !restrictive {
                        b.releases.insert(out.0);
                    }
                }
                b.state = b.state_at(&book.definitions, &book.restrictive_since, Moment(0), None);
            }
            for delta in book.deltas.values_mut() {
                delta.via.remove(&id);
            }
        }
        preview.impacts.push(Impact::Positive {
            subject,
            circle,
            added: true,
        });
        if book.definitions[&circle].restrictive() {
            preview.impacts.push(Impact::Restrictive {
                subject,
                retained: true,
            });
        }
        Ok(())
    }

    fn end(
        &self,
        book: &mut CircleBook,
        end: EndMembership,
        preview: &mut Preview,
    ) -> Result<Holder, Refusal> {
        let prior = self
            .auth
            .binding(end.binding)
            .ok_or_else(|| denied("binding needs membership authority here"))?;
        let member = &prior.member;
        let subject = member.subject;
        let circle = member.circle;
        let expired = member.expires.is_some_and(|t| t <= self.d.at);
        if subject != Holder::person(self.by) {
            self.manager(circle)?;
        }
        if !end.keep.is_empty() {
            self.require_owner()?;
        }
        let b = book
            .bindings
            .get_mut(&end.binding)
            .ok_or_else(|| denied("binding needs membership authority here"))?;
        b.ends.insert(self.d.seed);
        if self.owner()
            || expired && member.timed_release
            || !self
                .auth
                .circles
                .definitions
                .get(&circle)
                .is_some_and(Circle::restrictive)
        {
            b.releases.insert(self.d.seed);
        }
        b.state = b.state_at(&book.definitions, &book.restrictive_since, self.d.at, None);
        preview.impacts.push(Impact::Positive {
            subject,
            circle,
            added: false,
        });
        if book.definitions[&circle].restrictive() {
            preview.impacts.push(Impact::Restrictive {
                subject,
                retained: b.state == BindingState::RestrictionsOnly,
            });
        }
        for delta in book.deltas.values_mut() {
            if delta.via.remove(&end.binding) {
                delta.kept |= end.keep.contains(&delta.id);
                preview.impacts.push(Impact::Delta {
                    id: delta.id,
                    standing: delta.standing(),
                    kept: delta.kept,
                });
            }
        }
        Ok(subject)
    }
}

pub(crate) fn give_v2(
    part: &mut GrantPart,
    mut give: GiveV2,
    d: &Decided,
    people: &PeoplePart,
    table: Result<&RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Result<(), Refusal> {
    let by = signer(d)?;
    let auth = authority(part, d);
    let proof = Proof {
        auth: &auth,
        people,
        table,
        chain,
        d,
        by,
        basis: Some(give.authored_under),
    };
    if give.powers.is_empty()
        || !proof.permits(&powers::GIVE, &give.reach)
        || !give
            .powers
            .iter()
            .all(|power| proof.permits(power, &give.reach))
    {
        return Err(denied(
            "the cited Grant must authorize the give and everything given",
        ));
    }
    if give.powers.contains(&powers::SIGN_PEOPLE_IN) {
        owning(d)?;
    }
    if let Regime::Bound { sponsor_basis } = give.regime
        && sponsor_basis != give.authored_under
    {
        return Err(denied("the sponsor must be the basis proved by the giver"));
    }
    if give.parents.iter().any(|p| !d.history.knows(&ActId(*p))) {
        return Err(denied("a causal parent is not in the signed history"));
    }
    let id = GrantId::of(&[&d.seed.to_stored()]);
    match give.target {
        GrantTarget::Direct(holder) => {
            drop(auth);
            let ordinary =
                fold::Give::new(holder, None, give.powers.clone(), give.reach, give.kind);
            fold::give(part, ordinary, d, people, table, chain)?;
            part.circles.direct.insert(id, give);
        }
        GrantTarget::Conditional(circle) => {
            let definition = auth
                .circles
                .definitions
                .get(&circle)
                .ok_or_else(|| denied("unknown circle"))?;
            if !matches!(give.regime, Regime::Bound { .. })
                || !give.powers.is_subset(&definition.membership_envelope)
                || !definition.reach.reaches(&give.reach, chain)
            {
                return Err(denied(
                    "conditional Grants must be Bound and within the membership envelope",
                ));
            }
            give.parents.extend(
                auth.circles
                    .bindings
                    .values()
                    .filter(|b| b.member.circle == circle)
                    .map(|b| b.add),
            );
            drop(auth);
            part.circles.confirm(circle, d);
            part.circles.clauses.insert(
                id,
                Clause {
                    id,
                    give,
                    giver: Giver::Person(by),
                    start: Some(d.seed),
                    revocations: BTreeSet::new(),
                },
            );
        }
    }
    Ok(())
}

pub(crate) fn revoke(
    part: &mut GrantPart,
    id: GrantId,
    d: &Decided,
    meta: Option<crate::EndActMeta>,
    people: &PeoplePart,
    table: Result<&RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Result<(), Refusal> {
    let auth = authority(part, d);
    let by = signer(d)?;
    let c = auth
        .circles
        .clauses
        .get(&id)
        .ok_or_else(|| denied("clause not seen"))?;
    if c.giver != Giver::Person(by) {
        crate::judge::holds(
            &Holder::person(by),
            &powers::TAKE_BACK,
            &c.give.reach,
            &auth,
            table,
            people,
            chain,
            d.at,
            true,
        )?;
    } else if auth.suppressed(
        Holder::person(by),
        &powers::TAKE_BACK,
        &c.give.reach,
        chain,
        d.at,
        None,
    ) {
        return Err(refuse(
            words::NOT_YOURS_TO_TAKE_BACK,
            "a principal restriction suppresses take-back here",
        ));
    }
    drop(auth);
    if let Some(c) = part.circles.clauses.get_mut(&id) {
        c.revocations.insert(d.seed);
        part.remember_end(d.act_id, meta);
    }
    Ok(())
}

impl ChangeSet {
    pub fn kind(&self) -> Name {
        match self.change {
            Change::Circle(_) => k::CIRCLE,
            Change::Bind(_) | Change::Leave(_) | Change::Confirm(_) => k::BINDING,
            Change::Block(_) => k::LIMIT,
            Change::Move { .. } => k::MOVE,
            Change::ReleaseLimit(_) | Change::ReleaseRestrictions(_) => k::RELEASE,
            Change::Materialize(_) => k::DELTA,
        }
    }

    pub fn reach(&self) -> Reach {
        match &self.change {
            Change::Circle(c) => c.reach,
            Change::Block(l) => l.reach,
            _ => Reach::Vault,
        }
    }
}

pub fn is_change(kind: &Name) -> bool {
    [
        k::CIRCLE,
        k::BINDING,
        k::LIMIT,
        k::MOVE,
        k::RELEASE,
        k::DELTA,
    ]
    .contains(kind)
}

pub(crate) fn apply(
    part: &mut GrantPart,
    set: ChangeSet,
    d: &Decided,
    people: &PeoplePart,
    table: Result<&RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Result<Preview, Refusal> {
    let auth = authority(part, d).into_owned();
    let proof = Proof {
        auth: &auth,
        people,
        table,
        chain,
        d,
        by: signer(d)?,
        basis: set.authored_under,
    };
    let book = &mut part.circles;
    let mut preview = Preview {
        change_set_id: set.change_set_id,
        impacts: Vec::new(),
    };
    match set.change {
        Change::Circle(circle) => {
            proof.require_owner()?;
            if circle.label == OWNERS || circle.id == starter(OWNERS) {
                return Err(denied("@owners is computed, never a writable roster"));
            }
            let was_restrictive = book
                .definitions
                .get(&circle.id)
                .is_some_and(Circle::restrictive);
            if let Some(old) = book.definitions.get(&circle.id)
                && old.reach != circle.reach
            {
                return Err(denied("circle scope cannot be moved"));
            }
            if circle.restrictive() {
                if !was_restrictive {
                    book.restrictive_since.insert(circle.id, d.at);
                }
            } else {
                book.restrictive_since.remove(&circle.id);
            }
            book.confirm(circle.id, d);
            book.definitions.insert(circle.id, circle);
        }
        Change::Bind(m) => proof.bind(book, m, &mut preview)?,
        Change::Confirm(id) => {
            let b = auth
                .binding(id)
                .ok_or_else(|| denied("binding needs membership authority here"))?;
            proof.manager(b.member.circle)?;
            book.confirm(b.member.circle, d);
        }
        Change::Leave(end) => {
            proof.end(book, end, &mut preview)?;
        }
        Change::Move { from, to } => {
            if proof.end(book, from, &mut preview)? != to.subject {
                return Err(denied("a move cannot change the subject"));
            }
            proof.bind(book, to, &mut preview)?;
        }
        Change::Block(limit) => {
            let subject = limit.subject;
            book.limits
                .insert(d.seed, proof.limit(limit, set.change_set_id)?);
            preview.impacts.push(Impact::Restrictive {
                subject,
                retained: true,
            });
        }
        Change::ReleaseLimit(id) => {
            proof.require_owner()?;
            let old = auth
                .circles
                .limits
                .get(&id)
                .ok_or_else(|| denied("no such Limit"))?;
            if let Some(l) = book.limits.get_mut(&id) {
                l.releases.insert(d.seed);
            }
            preview.impacts.push(Impact::Restrictive {
                subject: old.limit.subject,
                retained: false,
            });
        }
        Change::ReleaseRestrictions(id) => {
            proof.require_owner()?;
            let old = auth.binding(id).ok_or_else(|| denied("no membership"))?;
            if auth.binding_state(id, d.at) != Some(BindingState::RestrictionsOnly) {
                return Err(denied("no retained restrictions"));
            }
            let b = book
                .bindings
                .get_mut(&id)
                .ok_or_else(|| denied("no membership"))?;
            b.ends.insert(d.seed);
            b.releases.insert(d.seed);
            b.state = BindingState::Ended;
            preview.impacts.push(Impact::Restrictive {
                subject: old.member.subject,
                retained: false,
            });
        }
        Change::Materialize(mut delta) => {
            proof.require_owner()?;
            if !delta.standing()
                || book.deltas.contains_key(&delta.id)
                || delta
                    .via
                    .iter()
                    .any(|id| auth.binding_state(*id, d.at) != Some(BindingState::Active))
            {
                return Err(denied(
                    "a new delta needs live sources or an explicit exception",
                ));
            }
            delta.via.retain(|id| {
                book.bindings
                    .get(id)
                    .is_some_and(|b| b.state == BindingState::Active)
            });
            book.deltas.insert(delta.id, delta);
        }
    }
    Ok(preview)
}

impl GrantPart {
    /// Run exactly the commit transition on a copy. A preview is not a permit;
    /// the fold repeats all authority checks against the signed act's parents.
    pub fn preview(
        &self,
        set: ChangeSet,
        by: PersonId,
        now: Moment,
        people: &PeoplePart,
        table: Result<&RoleTable, &Refusal>,
        chain: &ParentChain,
    ) -> Result<Preview, Refusal> {
        let d = Decided {
            signer: Some(by),
            unsigned: None,
            seed: set.change_set_id,
            act_id: None,
            at: now,
            history: History::Linear,
            root_holder: None,
            owning: true,
        };
        apply(&mut self.clone(), set, &d, people, table, chain)
    }
}

/// A negative lookup has a revision too: hash the empty slice, not a log
/// frontier. A caller can pin each consulted subject/circle pair separately.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pins {
    pub subject: Id,
    pub membership: Id,
    pub clause_heads: BTreeMap<GrantId, Id>,
    pub circle: Id,
    pub limits: Id,
}

#[derive(Debug)]
pub struct Effective<'a> {
    pub direct: Vec<&'a Grant>,
    pub bindings: Vec<(&'a Binding, BindingState)>,
    pub clauses: Vec<&'a Clause>,
    pub limits: Vec<&'a IssuedLimit>,
    pub pins: Pins,
}

fn revision(data: impl Serialize) -> Id {
    Id::of(REVISION, &[&fold::payload(&data)])
}

impl GrantPart {
    fn path_revision(&self, mut id: GrantId, now: Moment) -> Id {
        let mut path = Vec::new();
        let mut walk = crate::judge::Walk::new(self);
        while let Some((g, state)) = self.grant(&id) {
            let limits: Vec<_> = self
                .limits(g.holder)
                .map(|l| (l.id, l.active(now)))
                .collect();
            path.push((
                g,
                state,
                g.kind.ends().is_some_and(|end| end <= now),
                limits,
            ));
            if !walk.step(id) {
                break;
            }
            let Some(parent) = self
                .bound_parent(g.id)
                .or(g.parent.filter(|_| g.kind.is_delegate()))
            else {
                break;
            };
            id = parent;
        }
        revision(path)
    }

    pub fn effective(&self, subject: Holder, circle: CircleRef, now: Moment) -> Effective<'_> {
        let bindings: Vec<_> = self
            .circles
            .bindings
            .values()
            .filter(|b| b.member.subject == subject && b.member.circle == circle)
            .map(|b| {
                (
                    b,
                    b.state_at(
                        &self.circles.definitions,
                        &self.circles.restrictive_since,
                        now,
                        None,
                    ),
                )
            })
            .collect();
        let limits: Vec<_> = self.limits(subject).collect();
        let direct: Vec<_> = self
            .all_of(&subject)
            .into_iter()
            .map(|g| self.path_revision(g.id, now))
            .collect();
        let clause_heads: BTreeMap<_, _> = self
            .circles
            .clauses
            .values()
            .filter(|c| c.give.target == GrantTarget::Conditional(circle))
            .map(|c| {
                (
                    c.id,
                    revision((c, self.path_revision(c.give.authored_under, now))),
                )
            })
            .collect();
        let pins = Pins {
            subject: revision((subject, direct, self.policy.max_hops, self.policy.fallback)),
            membership: revision((subject, circle, &bindings)),
            circle: revision((circle, self.circles.definitions.get(&circle), &clause_heads)),
            clause_heads,
            limits: revision((
                subject,
                limits
                    .iter()
                    .map(|l| (l, l.active(now)))
                    .collect::<Vec<_>>(),
            )),
        };
        Effective {
            direct: self
                .standing_of(&subject)
                .into_iter()
                .filter(|g| g.kind.ends().is_none_or(|end| now < end))
                .collect(),
            bindings,
            clauses: self.template(circle).collect(),
            limits: limits.into_iter().filter(|l| l.active(now)).collect(),
            pins,
        }
    }
}
