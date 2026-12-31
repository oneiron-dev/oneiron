//! Direct-self and proved-Owner standing and write-time GA-2 recheck for core `people.rename`,
//! `people.edit_aliases` and `people.set_own_face`.
//!
//! Only the exact core `people.rename` / `people.edit_aliases` / `people.set_own_face` entries
//! with their own powers and canonically encoded [`RenameArgs`] / [`EditAliasesArgs`] /
//! [`SetFaceArgs`] are admitted:
//! - Acting on oneself (`target == proved.person`) stands on `Basis::Itself` for any live
//!   direct [`ProvedActor::Person`] (human or agent) acting directly for themself.
//! - Acting on an agent bound as somebody's companion (People's `companion_of`) stands on
//!   `Basis::Itself` in the same way for the person behind it.
//! - Acting on anybody else requires one of two paths:
//!   - the Owner path: a live direct [`ProvedActor::Person`] proved at owner grade
//!     ([`super::proved_owner`]) holding a standing Owner Grant (`Basis::Owner`);
//!   - the granted path: a live direct [`ProvedActor::Person`] (human or agent) who is no Owner and holds
//!     [`RENAME_OTHERS`] (`people.rename_others`) by a standing Grant that is no proposal (an Owner gave it). No role
//!     holds it by default, so the self-service power of the three verbs never stands for it.
//!
//! Neither Grants of the verbs' own powers, carried actors, machines, packs, invitees,
//! mismatched `for_whom`, nor names/aliases can confer this authority, at call or at write.

use super::{Judged, Power, ProvedActor, proposal};
use crate::types::ReadState;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_decls::setting::Value;
use core_grant::{Allowed, Basis, HolderPerson, Reach, Under, Verdict};
use core_pack::CORE;
use core_pack_api::{InputRead, VerbDecl};
use core_people::PersonId;
use core_people::person::{
    EDIT_ALIASES, EditAliasesArgs, RENAME, RENAME_OTHERS, RenameArgs, SET_OWN_FACE, SetFaceArgs,
};
use core_scope::ParentChain;
use serde::{Serialize, de::DeserializeOwned};

/// True for the core person-identity verbs governed by the rename authority rule.
pub(super) fn is_rename_rule_verb(verb: &Name) -> bool {
    *verb == RENAME || *verb == EDIT_ALIASES || *verb == SET_OWN_FACE
}

/// Validated witness that one `people.rename` or `people.edit_aliases` call satisfies either
/// direct-self or direct proved-Owner standing. Constructible only through
/// [`RenameStanding::check`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RenameStanding {
    /// The caller changes themself, or the agent they are the person behind.
    DirectSelf(Holder),
    ProvedOwner(Holder),
    /// A person who is no Owner and holds [`RENAME_OTHERS`] by a Grant an Owner gave.
    Granted(Holder),
}

impl RenameStanding {
    fn check(
        read: &ReadState,
        verb: &VerbDecl,
        actor: &ProvedActor,
        for_whom: Option<Holder>,
        args: &[u8],
    ) -> Result<Self, Refusal> {
        if !is_rename_rule_verb(&verb.name)
            || !proposal::is_core_verb(read, verb, verb.name.clone())
        {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                format!("{} is only the core verb", verb.name),
            ));
        }
        let Some(holder) = proposal::direct_self_person(read, actor, for_whom) else {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                format!(
                    "{} is only for an in-vault person acting directly",
                    verb.name
                ),
            ));
        };
        let caller = holder
            .as_person()
            .expect("direct_self_person yields a person holder");
        let Some(target) = decode_target_person(&verb.name, args, caller) else {
            return Err(Refusal::new(
                super::words::INPUT_UNREADABLE,
                format!("{} input must decode canonically", verb.name),
            ));
        };
        let behind = read.folded.people.companion_of(&target);
        if target == caller || behind == Some(caller) {
            return Ok(Self::DirectSelf(holder));
        }
        if super::proved_owner(read, actor) {
            return Ok(Self::ProvedOwner(holder));
        }
        if !core_grant::is_owner(caller, &read.folded.grant, &read.folded.people) {
            return Ok(Self::Granted(holder));
        }
        Err(Refusal::new(
            core_grant::words::MISSING_POWER,
            "another person is renamed by a proved Owner or a holder of people.rename_others, an agent also by the person behind it",
        ))
    }
}

/// Judges power for one `people.rename` or `people.edit_aliases` call.
pub(super) fn judge_call(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    input: &InputRead,
) -> Result<Power, Refusal> {
    match RenameStanding::check(read, verb, actor, for_whom, &input.args)? {
        RenameStanding::DirectSelf(holder) => {
            super::own_grant_given_up(read, verb, holder, &input.place)
        }
        RenameStanding::ProvedOwner(holder) => {
            let power = super::judge_power(read, verb, actor, for_whom, &input.place)?;
            if !is_direct_owner_power(&power, holder, &verb.name) {
                return Err(Refusal::new(
                    core_grant::words::MISSING_POWER,
                    "changing another person's names requires the Owner's own standing Grant",
                ));
            }
            Ok(power)
        }
        RenameStanding::Granted(holder) => {
            let refused = || {
                Refusal::new(
                    core_grant::words::MISSING_POWER,
                    "changing another person's names needs people.rename_others: every Owner holds it, and an Owner may give it to anyone",
                )
            };
            let vault = core_vault::log::log_place();
            let mut power = super::judge_power_under(
                read,
                verb,
                &RENAME_OTHERS,
                Reach::Vault,
                actor,
                for_whom,
                &vault,
            )
            .map_err(|r| {
                if r.word == core_grant::words::PAUSED {
                    r
                } else {
                    refused()
                }
            })?;
            if !is_granted_power(&power, holder) {
                return Err(refused());
            }
            // Keep `input.place` on `Power.place` so GA-4 `effect_of(..., &power.place)` at hold
            // matches `effect_of(..., &judged.input.place)` on resume, while preserving vault reach,
            // vault chain, and vault role table on `power`.
            power.place = input.place;
            Ok(power)
        }
    }
}

/// Write-time GA-2 recheck for `people.rename` and `people.edit_aliases`: never falls back to
/// arbitrary Grants.
pub(super) fn recheck_at_write(
    read: &ReadState,
    judged: &Judged,
    role_table: &Value,
    chain: &ParentChain,
    ended: &dyn Fn(String) -> Refusal,
) -> Result<Allowed, Refusal> {
    let standing = RenameStanding::check(
        read,
        &judged.verb,
        &judged.actor,
        Some(judged.for_whom),
        &judged.input.args,
    )
    .map_err(|r| {
        ended(format!(
            "{} standing no longer holds at the write ({}): {}",
            judged.verb.name, r.word, r.why
        ))
    })?;
    match (standing, super::stands_on_its_holder(&judged.power)) {
        (RenameStanding::DirectSelf(holder), true) => super::recheck_direct_power(judged, holder)
            .ok_or_else(|| {
                ended(format!(
                    "the caller no longer stands directly for their own {} at the write",
                    judged.verb.name
                ))
            }),
        (RenameStanding::ProvedOwner(holder), false) => {
            if judged.owner != CORE
                || judged.power.place != judged.input.place
                || judged.power.reach != Reach::At(judged.power.place)
                || !is_direct_owner_power(&judged.power, holder, &judged.verb.name)
            {
                return Err(ended(
                    "the recorded Owner power does not match the call at the write".into(),
                ));
            }
            let verdict = super::judge_all_with_max_hops(
                read,
                &judged.power.asked,
                &judged.power.power,
                &judged.power.reach,
                role_table,
                chain,
            );
            let allowed = match verdict {
                Verdict::Yes(a) => a,
                Verdict::No(r) => {
                    return Err(ended(format!(
                        "the power was not live at the write ({}): {}",
                        r.word, r.why
                    )));
                }
            };
            super::not_paused(read, &allowed, chain).map_err(|r| {
                ended(format!(
                    "the power was not live at the write ({}): {}",
                    r.word, r.why
                ))
            })?;
            if !is_direct_owner_allowed(&allowed, holder) {
                return Err(ended(format!(
                    "the Owner standing Grant no longer stands for {} at the write",
                    judged.verb.name
                )));
            }
            Ok(allowed)
        }
        (RenameStanding::Granted(holder), false) => {
            let vault = core_vault::log::log_place();
            if judged.owner != CORE
                || judged.power.place != judged.input.place
                || judged.power.reach != Reach::Vault
                || !is_granted_power(&judged.power, holder)
            {
                return Err(ended(
                    "the recorded people.rename_others power does not match the call at the write"
                        .into(),
                ));
            }
            let vault_chain = ParentChain::alone(vault);
            let vault_role_table = super::role_table_in_force(read, &vault_chain).map_err(|r| {
                ended(format!(
                    "people.rename_others role table was not live at the write ({}): {}",
                    r.word, r.why
                ))
            })?;
            let verdict = super::judge_all_with_max_hops(
                read,
                &judged.power.asked,
                &RENAME_OTHERS,
                &Reach::Vault,
                &vault_role_table,
                &vault_chain,
            );
            let allowed = match verdict {
                Verdict::Yes(a) => a,
                Verdict::No(r) => {
                    return Err(ended(format!(
                        "people.rename_others was not live at the write ({}): {}",
                        r.word, r.why
                    )));
                }
            };
            super::not_paused(read, &allowed, &vault_chain).map_err(|r| {
                ended(format!(
                    "people.rename_others was not live at the write ({}): {}",
                    r.word, r.why
                ))
            })?;
            if !granted_allowed(&allowed, holder) {
                return Err(ended(
                    "people.rename_others no longer stands for the caller by a Grant at the write"
                        .into(),
                ));
            }
            Ok(allowed)
        }
        (RenameStanding::DirectSelf(_), false)
        | (RenameStanding::ProvedOwner(_), true)
        | (RenameStanding::Granted(_), true) => Err(ended(format!(
            "{} standing basis does not match the call at the write",
            judged.verb.name
        ))),
    }
}

fn is_direct_owner_allowed(allowed: &Allowed, holder: Holder) -> bool {
    matches!(
        allowed.under.as_slice(),
        [Under {
            holder: h,
            basis: Basis::Owner(_)
        }] if *h == holder
    )
}

/// The caller alone, on a standing Grant that is no Owner's (a Grant an Owner gave).
fn granted_allowed(allowed: &Allowed, holder: Holder) -> bool {
    matches!(
        allowed.under.as_slice(),
        [Under {
            holder: h,
            basis: Basis::Grant(_)
        }] if *h == holder
    )
}

/// A direct, non-proposal judgement of [`RENAME_OTHERS`] for the caller alone, on a Grant an Owner gave.
fn is_granted_power(power: &Power, holder: Holder) -> bool {
    power.on_the_way.is_none()
        && !power.is_proposal_grant()
        && power.power == RENAME_OTHERS
        && power.holders == [holder]
        && power.asked == [holder]
        && granted_allowed(&power.allowed, holder)
}

fn is_direct_owner_power(power: &Power, holder: Holder, expected_power: &Name) -> bool {
    power.on_the_way.is_none()
        && !power.is_proposal_grant()
        && power.power == *expected_power
        && power.holders == [holder]
        && power.asked == [holder]
        && is_direct_owner_allowed(&power.allowed, holder)
}

fn decode_target_person(verb: &Name, args: &[u8], caller: PersonId) -> Option<PersonId> {
    if *verb == RENAME {
        decode_canonical::<RenameArgs>(args).map(|a| a.person)
    } else if *verb == EDIT_ALIASES {
        decode_canonical::<EditAliasesArgs>(args).map(|a| a.person)
    } else if *verb == SET_OWN_FACE {
        decode_canonical::<SetFaceArgs>(args).map(|a| a.person.unwrap_or(caller))
    } else {
        None
    }
}

fn decode_canonical<T: Serialize + DeserializeOwned>(args: &[u8]) -> Option<T> {
    let (decoded, rest) = postcard::take_from_bytes::<T>(args).ok()?;
    if !rest.is_empty() {
        return None;
    }
    let canonical = postcard::to_allocvec(&decoded).ok()?;
    (canonical == args).then_some(decoded)
}
