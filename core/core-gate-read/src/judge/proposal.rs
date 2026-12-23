//! Request-only holder-itself standing and write-time recheck for core `checkin.request_opening`.
//!
//! Only the exact core `checkin.request_opening` entry with its own power, a canonically encoded
//! [`OpeningRequest`], a registered Owner-access Setting key `K` in the joined table, and a live
//! direct [`ProvedActor::Person`] (human or agent) acting for itself receives `Basis::Itself`
//! standing. This is not a Grant of `checkin.request_opening` (`powers_at` and `judge_power`
//! continue reporting Grants only).

use super::{Judged, ProvedActor, holders_of, mark_of_key};
use crate::opening::{OpeningRequest, REQUEST_OPENING};
use crate::types::ReadState;
use core_base::register::Name;
use core_decls::grant::{Holder, owner_open_key};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, Value, ValueType};
use core_grant::Allowed;
use core_pack::CORE;
use core_pack_api::VerbDecl;
use core_people::{PersonKind, ProofKind};

/// Validated witness that one call satisfies every opening-proposal standing precondition.
/// Constructible only through [`OpeningProposalStanding::check`], binding the single direct
/// beneficiary strictly to the proved [`ProvedActor::Person`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OpeningProposalStanding {
    holder: Holder,
}

impl OpeningProposalStanding {
    pub(super) fn holder(self) -> Holder {
        self.holder
    }

    /// Validates all non-place standing facts for a `checkin.request_opening` call.
    ///
    /// Place and role-table validity are checked by the caller via `parent_chain_of` and
    /// `role_table_in_force`.
    pub(super) fn check(
        read: &ReadState,
        verb: &VerbDecl,
        actor: &ProvedActor,
        for_whom: Option<Holder>,
        args: &[u8],
    ) -> Option<Self> {
        if !is_core_verb(read, verb, REQUEST_OPENING) {
            return None;
        }
        let holder = direct_self_person(read, actor, for_whom)?;
        let request = decode_opening_request(args)?;
        if !is_registered_owner_access_key(read, &request.key) {
            return None;
        }
        Some(Self { holder })
    }
}

/// Returns the single direct person holder when this call qualifies for opening-proposal
/// holder-itself admission.
pub(super) fn standing_holder(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    args: &[u8],
) -> Option<Holder> {
    OpeningProposalStanding::check(read, verb, actor, for_whom, args)
        .map(OpeningProposalStanding::holder)
}

/// Write-time GA-2 recheck for a [`Judged`] act whose power stands on `Basis::Itself` for core
/// `checkin.request_opening`. Revalidates every standing fact against `read` and rejects any
/// mismatched `Judged` or `Power` fields.
pub(super) fn recheck_at_write(read: &ReadState, judged: &Judged) -> Option<Allowed> {
    let standing = OpeningProposalStanding::check(
        read,
        &judged.verb,
        &judged.actor,
        Some(judged.for_whom),
        &judged.input.args,
    )?;
    super::recheck_direct_power(judged, standing.holder())
}

/// A direct call must match both registrations of the core verb and use its own power.
pub(super) fn is_core_verb(read: &ReadState, verb: &VerbDecl, name: Name) -> bool {
    if verb.name != name || verb.power != name {
        return false;
    }
    let in_verbs = read
        .verbs
        .get(&verb.name)
        .is_some_and(|row| row.owner == CORE && row.entry.decl == *verb);
    let in_tables = read
        .tables
        .verbs
        .declared(&verb.name)
        .is_some_and(|d| d.owner == CORE && d.what.decl == *verb);
    in_verbs && in_tables
}

pub(super) fn direct_self_person(
    read: &ReadState,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
) -> Option<Holder> {
    let ProvedActor::Person(proved) = actor else {
        return None;
    };
    let people = &read.folded.people;
    if !people.is_in(&proved.person) {
        return None;
    }
    if !matches!(
        people.kind(&proved.person),
        Some(PersonKind::Human | PersonKind::Agent)
    ) {
        return None;
    }
    if let ProofKind::Key { key, .. } = proved.kind
        && people.person_of_key(&key) != Some(proved.person)
    {
        return None;
    }
    let holder = Holder::person(proved.person);
    if for_whom.is_some_and(|target| target != holder) {
        return None;
    }
    (holders_of(actor, for_whom) == [holder]).then_some(holder)
}

fn decode_opening_request(args: &[u8]) -> Option<OpeningRequest> {
    let (request, rest) = postcard::take_from_bytes::<OpeningRequest>(args).ok()?;
    if !rest.is_empty() {
        return None;
    }
    let canonical = postcard::to_allocvec(&request).ok()?;
    (canonical == args).then_some(request)
}

/// Resolves either a registered exact act power (`x.power.y`) or a historical `x.owner_open.y`
/// request spelling to its active [`core_grant::ActPowerDescriptor`].
pub fn resolve_requested_act_power(
    read: &ReadState,
    key: &Name,
) -> Option<core_grant::ActPowerDescriptor> {
    if let Some(desc) = read
        .folded
        .active_act_power_descriptors(&read.tables)
        .find(|d| d.branch_power() == key)
    {
        return Some(desc);
    }
    if is_owner_open_key_name(key) {
        if let Some(desc) = read
            .folded
            .active_act_power_descriptors(&read.tables)
            .find(|d| d.legacy_key() == Some(key))
        {
            if let Some(decl) = read.tables.keys.get(key)
                && (!is_valid_owner_open_decl(decl)
                    || mark_of_key(read, key).ok() != Some(SetBy::Risky))
            {
                return None;
            }
            return Some(desc);
        }
    }
    None
}

pub fn is_registered_owner_access_key(read: &ReadState, key: &Name) -> bool {
    resolve_requested_act_power(read, key).is_some()
}

fn is_owner_open_key_name(key: &Name) -> bool {
    let Some((first, after)) = key.as_str().split_once('.') else {
        return false;
    };
    let Some(rest) = after.strip_prefix("owner_open.") else {
        return false;
    };
    !first.is_empty()
        && !rest.is_empty()
        && owner_open_key(&format!("{first}.{rest}")).as_ref() == Some(key)
}

fn is_valid_owner_open_decl(decl: &KeyDecl) -> bool {
    decl.value_type == ValueType::Bool
        && decl.default == Value::Bool(false)
        && decl.strictest == Value::Bool(false)
        && decl.rule == CompareRule::FalseIsStricter
        && decl.set_by == SetBy::Risky
        && decl.places == [PlaceKind::Vault]
}
