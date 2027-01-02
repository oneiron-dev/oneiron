//! Request-only holder-itself standing and write-time recheck for core `checkin.request_opening`.
//!
//! Only the exact core `checkin.request_opening` entry with its own power, a canonically encoded
//! [`OpeningRequest`] that names a registered act power (or its old Setting key spelling) or a core write an Owner may
//! give for good (`missing_power::is_standing_core_power`), and a live
//! direct [`ProvedActor::Person`] (human or agent) acting for itself receives `Basis::Itself`
//! standing. This is not a Grant of `checkin.request_opening` (`powers_at` and `judge_power`
//! continue reporting Grants only).

use super::{
    Judged, ProvedActor, decode_canonical, direct_self_person, mark_of_key, registered_core_verb,
};
use crate::opening::{OpeningRequest, REQUEST_OPENING};
use crate::types::ReadState;
use core_base::register::Name;
use core_decls::grant::{Holder, owner_open_key};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, Value, ValueType};
use core_grant::Allowed;
use core_pack_api::VerbDecl;

/// The caller checks the place and role table separately.
pub(super) fn opening_holder(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    args: &[u8],
) -> Option<Holder> {
    if verb.name != REQUEST_OPENING || !registered_core_verb(read, verb, &REQUEST_OPENING) {
        return None;
    }
    let person = direct_self_person(read, actor, for_whom)?;
    let request: OpeningRequest = decode_canonical(args)?;
    (is_registered_owner_access_key(read, &request.key)
        || crate::missing_power::is_standing_core_power(read, &request.key))
    .then_some(Holder::person(person))
}

pub(super) fn recheck_at_write(read: &ReadState, judged: &Judged) -> Option<Allowed> {
    let holder = opening_holder(
        read,
        &judged.verb,
        &judged.actor,
        Some(judged.for_whom),
        &judged.input.args,
    )?;
    super::recheck_direct_power(judged, holder)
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
    if !is_owner_open_key_name(key) {
        return None;
    }
    let desc = read
        .folded
        .active_act_power_descriptors(&read.tables)
        .find(|d| d.legacy_key() == Some(key))?;
    if let Some(decl) = read.tables.keys.get(key)
        && (!is_valid_owner_open_decl(decl) || mark_of_key(read, key).ok() != Some(SetBy::Risky))
    {
        return None;
    }
    Some(desc)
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
