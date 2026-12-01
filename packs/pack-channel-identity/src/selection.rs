// PORTED FROM crates/oneiron/src/channel_identity_selection/selection_resolution.rs @ fc850abbb26
// (with thread_mask.rs, and the rule rows' `validate`, `applies_to`, `precedence` and scope ladder of
// crates/oneiron-verb-wire/src/channel_identity_selection/ and crates/oneiron-authority/src/channel_selection_vocabulary.rs)
//! Which address speaks here.
//!
//! The thread's passport wins. Else the enabled rule of the highest precedence for the relationship picks a face
//! or a pinned address: the nearest scope (relationship, brief, space, world, vault), then the priority, then
//! the newest, then the smallest id. Then the active candidate of that face, the smallest id first. When none
//! fits the answer is `identity.none_fits`, and no other face is offered (FIX 1158).
//!
//! The rule rows are the value of the Setting `identity.select.rules`: its own revision counter, its classes of
//! writer and its rows' `agent_amendable` flags are not carried (the brief's ruling (a)); a stale change is
//! refused by Setting.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// The longest rule id, brief or space name, or thread key a selection reads.
pub const MAX_SELECTION_TOKEN_BYTES: usize = 128;
/// Ceiling in code on the rule rows of one selection (keeps the process alive; no policy).
pub const MAX_SELECTION_RULES: usize = 10_000;
/// Ceiling in code on the candidate addresses of one selection.
pub const MAX_SELECTION_CANDIDATES: usize = 10_000;
/// Ceiling in code on the scopes a selection is asked at.
pub const MAX_SELECTION_SCOPES: usize = 1_000;

/// What a thread is about, which the rules are kept by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Relationship {
    WorkDeal,
    SchedulingLogistics,
    CampaignOutreach,
    TransactionalSystem,
    PersonalFriends,
    GroupSpace,
}

/// The face an address wears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Face {
    /// The owner's own account.
    OwnerAccount,
    /// The agent's own named address.
    AgentNamedAddress,
    /// An address on a side domain.
    SideDomainAddress,
    /// The house's address.
    HouseIdentity,
    /// The companion's address.
    CompanionIdentity,
    /// A named participant in a group.
    NamedGroupParticipant,
}

/// Where a rule applies, from the farthest to the nearest.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RuleScope<I> {
    Vault,
    World(I),
    Space(String),
    Brief(String),
    Relationship(I),
}

impl<I> RuleScope<I> {
    /// How near the scope is: the vault 0, a world 1, a space 2, a brief 3, a relationship 4.
    #[must_use]
    pub const fn nearness(&self) -> u8 {
        match self {
            Self::Vault => 0,
            Self::World(_) => 1,
            Self::Space(_) => 2,
            Self::Brief(_) => 3,
            Self::Relationship(_) => 4,
        }
    }

    fn check(&self) -> Result<(), SelectionRefusal> {
        match self {
            Self::Space(name) | Self::Brief(name) if !is_selection_token(name) => Err(SelectionRefusal::ScopeOutOfForm),
            _ => Ok(()),
        }
    }
}

/// One rule row of `identity.select.rules`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionRule<I> {
    pub id: String,
    pub relationship: Relationship,
    pub scope: RuleScope<I>,
    pub face: Face,
    /// An address the rule names; it must wear the rule's face.
    pub pinned_address: Option<I>,
    pub priority: i32,
    pub enabled: bool,
    pub updated_at: u64,
}

impl<I: Ord> SelectionRule<I> {
    fn applies_to(&self, relationship: Relationship, scopes: &BTreeSet<&RuleScope<I>>) -> bool {
        self.enabled
            && self.relationship == relationship
            && (matches!(self.scope, RuleScope::Vault) || scopes.contains(&self.scope))
    }

    fn precedence(&self) -> (u8, i32, u64, std::cmp::Reverse<&str>) {
        (self.scope.nearness(), self.priority, self.updated_at, std::cmp::Reverse(self.id.as_str()))
    }
}

/// An address that could speak, as the spine read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate<I> {
    pub address: I,
    pub face: Face,
    pub active: bool,
}

/// The thread's passport, as the spine read it: the address it pins, and the mask worn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadPin<I> {
    pub thread: String,
    pub address: I,
    pub facet: Option<I>,
}

/// What speaks here, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selected<I> {
    pub address: I,
    pub facet: Option<I>,
    pub face: Face,
    /// The rule that chose it; none when the thread's passport did.
    pub rule: Option<String>,
}

/// Why nothing is selected, or the rule rows are out of form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionRefusal {
    RuleOutOfForm,
    ScopeOutOfForm,
    DuplicateRuleId,
    /// Two enabled vault rows for one relationship.
    TwoVaultRulesForOneRelationship,
    DuplicateCandidate,
    ThreadPinOutOfForm,
    NoRuleForRelationship,
    NoCandidateForFace,
    PinnedAddressMissing,
    PinnedAddressInactive,
    PinnedAddressOtherFace,
    OverRuleCeiling,
    OverCandidateCeiling,
    OverScopeCeiling,
}

impl SelectionRefusal {
    /// The word the refusal is told by: every "nothing fits" case is `identity.none_fits`.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::NoRuleForRelationship
            | Self::NoCandidateForFace
            | Self::PinnedAddressMissing
            | Self::PinnedAddressInactive
            | Self::PinnedAddressOtherFace => "identity.none_fits",
            Self::RuleOutOfForm => "identity.rule_out_of_form",
            Self::ScopeOutOfForm => "identity.scope_out_of_form",
            Self::DuplicateRuleId => "identity.duplicate_rule_id",
            Self::TwoVaultRulesForOneRelationship => "identity.two_vault_rules_for_one_relationship",
            Self::DuplicateCandidate => "identity.duplicate_candidate",
            Self::ThreadPinOutOfForm => "identity.thread_pin_out_of_form",
            Self::OverRuleCeiling => "identity.over_10000_rules",
            Self::OverCandidateCeiling => "identity.over_10000_candidates",
            Self::OverScopeCeiling => "identity.over_1000_scopes",
        }
    }
}

/// A rule id, brief, space or thread key: non-empty, at most 128 bytes of ASCII letters, digits and `._-:`.
#[must_use]
pub fn is_selection_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_SELECTION_TOKEN_BYTES
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b':'))
}

/// The six rows the vault starts with: the default of `identity.select.rules`.
#[must_use]
pub fn default_rules<I>() -> Vec<SelectionRule<I>> {
    [
        ("builtin.work_deal", Relationship::WorkDeal, Face::OwnerAccount),
        ("builtin.scheduling_logistics", Relationship::SchedulingLogistics, Face::AgentNamedAddress),
        ("builtin.campaign_outreach", Relationship::CampaignOutreach, Face::SideDomainAddress),
        ("builtin.transactional_system", Relationship::TransactionalSystem, Face::HouseIdentity),
        ("builtin.personal_friends", Relationship::PersonalFriends, Face::CompanionIdentity),
        ("builtin.group_space", Relationship::GroupSpace, Face::NamedGroupParticipant),
    ]
    .into_iter()
    .map(|(id, relationship, face)| SelectionRule {
        id: id.to_owned(),
        relationship,
        scope: RuleScope::Vault,
        face,
        pinned_address: None,
        priority: 0,
        enabled: true,
        updated_at: 0,
    })
    .collect()
}

/// The rules a selection runs on: the six default rows, each replaced by a set row of the same id, and the
/// other set rows after them; then checked whole.
///
/// # Errors
/// [`SelectionRefusal::OverRuleCeiling`], [`SelectionRefusal::RuleOutOfForm`], [`SelectionRefusal::ScopeOutOfForm`],
/// [`SelectionRefusal::DuplicateRuleId`], [`SelectionRefusal::TwoVaultRulesForOneRelationship`].
pub fn compile_rules<I: Clone + Ord>(set: &[SelectionRule<I>]) -> Result<Vec<SelectionRule<I>>, SelectionRefusal> {
    if set.len() > MAX_SELECTION_RULES {
        return Err(SelectionRefusal::OverRuleCeiling);
    }
    check_rules(set)?;
    let mut rules = default_rules();
    let mut seats: BTreeMap<String, usize> = rules.iter().enumerate().map(|(index, rule)| (rule.id.clone(), index)).collect();
    for row in set {
        match seats.get(&row.id) {
            Some(&index) => rules[index] = row.clone(),
            None => {
                seats.insert(row.id.clone(), rules.len());
                rules.push(row.clone());
            }
        }
    }
    check_rules(&rules)?;
    Ok(rules)
}

fn check_rules<I: Ord>(rules: &[SelectionRule<I>]) -> Result<(), SelectionRefusal> {
    let mut ids = BTreeSet::new();
    let mut vault_rows = BTreeSet::new();
    for rule in rules {
        if !is_selection_token(&rule.id) {
            return Err(SelectionRefusal::RuleOutOfForm);
        }
        rule.scope.check()?;
        if !ids.insert(rule.id.as_str()) {
            return Err(SelectionRefusal::DuplicateRuleId);
        }
    }
    for rule in rules.iter().filter(|rule| rule.enabled && matches!(rule.scope, RuleScope::Vault)) {
        if !vault_rows.insert(rule.relationship) {
            return Err(SelectionRefusal::TwoVaultRulesForOneRelationship);
        }
    }
    Ok(())
}

/// Which address speaks for `relationship` at `scopes`, from compiled `rules` (see [`compile_rules`]), the
/// `candidates` and the thread's passport, when it has one.
///
/// # Errors
/// A [`SelectionRefusal`]; every case where nothing fits is told as `identity.none_fits`.
pub fn select_address<I: Copy + Ord>(
    rules: &[SelectionRule<I>],
    relationship: Relationship,
    scopes: &[RuleScope<I>],
    candidates: &[Candidate<I>],
    thread_pin: Option<&ThreadPin<I>>,
) -> Result<Selected<I>, SelectionRefusal> {
    if candidates.len() > MAX_SELECTION_CANDIDATES {
        return Err(SelectionRefusal::OverCandidateCeiling);
    }
    if scopes.len() > MAX_SELECTION_SCOPES {
        return Err(SelectionRefusal::OverScopeCeiling);
    }
    if rules.len() > MAX_SELECTION_RULES {
        return Err(SelectionRefusal::OverRuleCeiling);
    }
    let mut seen = BTreeSet::new();
    if !candidates.iter().all(|candidate| seen.insert(candidate.address)) {
        return Err(SelectionRefusal::DuplicateCandidate);
    }
    for scope in scopes {
        scope.check()?;
    }
    if let Some(pin) = thread_pin {
        if !is_selection_token(&pin.thread) {
            return Err(SelectionRefusal::ThreadPinOutOfForm);
        }
        let candidate = active_candidate(pin.address, candidates)?;
        return Ok(Selected { address: candidate.address, facet: pin.facet, face: candidate.face, rule: None });
    }
    let scopes: BTreeSet<&RuleScope<I>> = scopes.iter().collect();
    let winner = rules
        .iter()
        .filter(|rule| rule.applies_to(relationship, &scopes))
        .max_by(|a, b| a.precedence().cmp(&b.precedence()))
        .ok_or(SelectionRefusal::NoRuleForRelationship)?;
    let chosen = match winner.pinned_address {
        Some(pinned) => {
            let candidate = active_candidate(pinned, candidates)?;
            if candidate.face != winner.face {
                return Err(SelectionRefusal::PinnedAddressOtherFace);
            }
            candidate
        }
        None => candidates
            .iter()
            .filter(|candidate| candidate.active && candidate.face == winner.face)
            .min_by_key(|candidate| candidate.address)
            .ok_or(SelectionRefusal::NoCandidateForFace)?,
    };
    Ok(Selected { address: chosen.address, facet: None, face: chosen.face, rule: Some(winner.id.clone()) })
}

fn active_candidate<I: Copy + Ord>(address: I, candidates: &[Candidate<I>]) -> Result<&Candidate<I>, SelectionRefusal> {
    let candidate = candidates
        .iter()
        .find(|candidate| candidate.address == address)
        .ok_or(SelectionRefusal::PinnedAddressMissing)?;
    if candidate.active { Ok(candidate) } else { Err(SelectionRefusal::PinnedAddressInactive) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: &str, scope: RuleScope<u8>, face: Face, priority: i32, updated_at: u64) -> SelectionRule<u8> {
        SelectionRule {
            id: id.to_owned(),
            relationship: Relationship::WorkDeal,
            scope,
            face,
            pinned_address: None,
            priority,
            enabled: true,
            updated_at,
        }
    }

    fn candidate(address: u8, face: Face, active: bool) -> Candidate<u8> {
        Candidate { address, face, active }
    }

    fn select(rules: &[SelectionRule<u8>], scopes: &[RuleScope<u8>], candidates: &[Candidate<u8>]) -> Result<Selected<u8>, SelectionRefusal> {
        select_address(&compile_rules(rules).unwrap(), Relationship::WorkDeal, scopes, candidates, None)
    }

    #[test]
    fn the_default_rule_picks_the_active_candidate_of_its_face_smallest_first() {
        let candidates = [
            candidate(7, Face::OwnerAccount, true),
            candidate(3, Face::OwnerAccount, true),
            candidate(1, Face::OwnerAccount, false),
            candidate(2, Face::HouseIdentity, true),
        ];
        let selected = select(&[], &[], &candidates).unwrap();
        assert_eq!((selected.address, selected.rule.as_deref()), (3, Some("builtin.work_deal")));
    }

    #[test]
    fn no_fall_to_another_face() {
        // FIX 1158: the face's only address is inactive; a live address of another face is not offered.
        let candidates = [candidate(1, Face::OwnerAccount, false), candidate(2, Face::AgentNamedAddress, true)];
        let refusal = select(&[], &[], &candidates).unwrap_err();
        assert_eq!((refusal, refusal.word()), (SelectionRefusal::NoCandidateForFace, "identity.none_fits"));
        let pinned = SelectionRule { pinned_address: Some(2), ..rule("r.pin", RuleScope::Brief("b1".into()), Face::OwnerAccount, 0, 0) };
        let scopes = [RuleScope::Brief("b1".to_owned())];
        assert_eq!(select(&[pinned.clone()], &scopes, &candidates), Err(SelectionRefusal::PinnedAddressOtherFace));
        let missing = SelectionRule { pinned_address: Some(9), ..pinned.clone() };
        assert_eq!(select(&[missing], &scopes, &candidates), Err(SelectionRefusal::PinnedAddressMissing));
        let inactive = SelectionRule { pinned_address: Some(1), ..pinned };
        assert_eq!(select(&[inactive], &scopes, &candidates), Err(SelectionRefusal::PinnedAddressInactive));
    }

    #[test]
    fn the_nearest_scope_wins_then_priority_then_newest_then_smallest_id() {
        let candidates = [
            candidate(1, Face::OwnerAccount, true),
            candidate(2, Face::HouseIdentity, true),
            candidate(3, Face::CompanionIdentity, true),
            candidate(4, Face::SideDomainAddress, true),
        ];
        let scopes = [RuleScope::World(5), RuleScope::Relationship(6)];
        let world = rule("r.world", RuleScope::World(5), Face::HouseIdentity, 100, 0);
        let near = rule("r.near", RuleScope::Relationship(6), Face::CompanionIdentity, 0, 0);
        assert_eq!(select(&[world.clone(), near.clone()], &scopes, &candidates).unwrap().address, 3);
        // A rule at a scope the call is not at does not apply.
        let elsewhere = rule("r.elsewhere", RuleScope::Relationship(8), Face::SideDomainAddress, 0, 0);
        assert_eq!(select(&[world.clone(), elsewhere], &scopes, &candidates).unwrap().address, 2);
        // Same scope: priority, then the newest, then the smallest id.
        let high = rule("r.b", RuleScope::World(5), Face::SideDomainAddress, 101, 0);
        assert_eq!(select(&[world.clone(), high], &scopes, &candidates).unwrap().address, 4);
        let newer = rule("r.b", RuleScope::World(5), Face::SideDomainAddress, 100, 1);
        assert_eq!(select(&[world.clone(), newer], &scopes, &candidates).unwrap().address, 4);
        let same = rule("r.a", RuleScope::World(5), Face::SideDomainAddress, 100, 0);
        assert_eq!(select(&[world, same], &scopes, &candidates).unwrap().address, 4);
        // A disabled rule never applies.
        let off = SelectionRule { enabled: false, ..near };
        assert_eq!(select(&[off], &scopes, &candidates).unwrap().address, 1);
    }

    #[test]
    fn the_threads_passport_wins_over_every_rule() {
        let candidates = [candidate(1, Face::OwnerAccount, true), candidate(2, Face::HouseIdentity, true)];
        let pin = ThreadPin { thread: "thread-1".to_owned(), address: 2, facet: Some(9) };
        let rules = compile_rules::<u8>(&[]).unwrap();
        let selected = select_address(&rules, Relationship::WorkDeal, &[], &candidates, Some(&pin)).unwrap();
        assert_eq!((selected.address, selected.facet, selected.rule), (2, Some(9), None));
        let gone = ThreadPin { address: 3, ..pin.clone() };
        assert_eq!(select_address(&rules, Relationship::WorkDeal, &[], &candidates, Some(&gone)), Err(SelectionRefusal::PinnedAddressMissing));
        let bad = ThreadPin { thread: "a thread".to_owned(), ..pin };
        assert_eq!(select_address(&rules, Relationship::WorkDeal, &[], &candidates, Some(&bad)), Err(SelectionRefusal::ThreadPinOutOfForm));
    }

    #[test]
    fn the_rule_rows_are_checked_whole() {
        let default_replaced = rule("builtin.work_deal", RuleScope::Vault, Face::HouseIdentity, 0, 1);
        let compiled = compile_rules(&[default_replaced]).unwrap();
        assert_eq!(compiled.len(), 6);
        assert_eq!(compiled[0].face, Face::HouseIdentity);
        let second_vault_row = rule("r.vault", RuleScope::Vault, Face::HouseIdentity, 0, 0);
        assert_eq!(compile_rules(&[second_vault_row]), Err(SelectionRefusal::TwoVaultRulesForOneRelationship));
        let dup = rule("r.x", RuleScope::World(1), Face::HouseIdentity, 0, 0);
        assert_eq!(compile_rules(&[dup.clone(), dup]), Err(SelectionRefusal::DuplicateRuleId));
        assert_eq!(compile_rules(&[rule("r x", RuleScope::World(1), Face::HouseIdentity, 0, 0)]), Err(SelectionRefusal::RuleOutOfForm));
        assert_eq!(compile_rules(&[rule("r.y", RuleScope::Space(String::new()), Face::HouseIdentity, 0, 0)]), Err(SelectionRefusal::ScopeOutOfForm));
        let candidates = [candidate(1, Face::OwnerAccount, true), candidate(1, Face::HouseIdentity, true)];
        assert_eq!(select(&[], &[], &candidates), Err(SelectionRefusal::DuplicateCandidate));
    }
}
