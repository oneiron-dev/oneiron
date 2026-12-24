//! Direct-self and proved-Owner standing and write-time GA-2 recheck for core `people.rename`.
//!
//! Only the exact core `people.rename` entry with its own power and a canonically encoded
//! [`RenameArgs`] is admitted:
//! - Renaming oneself (`args.person == proved.person`) stands on `Basis::Itself` for any live
//!   direct [`ProvedActor::Person`] (human or agent) acting directly for themself, matching
//!   `people.set_own_face`.
//! - Renaming an agent bound as somebody's companion (People's `companion_of`) stands on
//!   `Basis::Itself` in the same way for the person behind it.
//! - Renaming anybody else requires the real Owner path:
//!   a live direct [`ProvedActor::Person`] proved at owner grade ([`super::proved_owner`])
//!   holding a standing Owner Grant (`Basis::Owner`).
//!
//! Neither arbitrary `people.rename` Grants, carried actors, machines, packs, invitees,
//! mismatched `for_whom`, nor names/aliases can confer rename authority, at call or at write.

use super::{Judged, Power, ProvedActor, proposal};
use crate::types::ReadState;
use core_base::register::Refusal;
use core_decls::grant::Holder;
use core_decls::setting::Value;
use core_grant::{Allowed, Basis, HolderPerson, Reach, Under, Verdict, judge_all};
use core_pack::CORE;
use core_pack_api::{InputRead, VerbDecl};
use core_people::person::{RENAME, RenameArgs};
use core_scope::ParentChain;

/// Validated witness that one `people.rename` call satisfies either direct-self or direct
/// proved-Owner standing. Constructible only through [`RenameStanding::check`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RenameStanding {
    /// The caller renames themself, or the agent they are the person behind.
    DirectSelf(Holder),
    ProvedOwner(Holder),
}

impl RenameStanding {
    fn check(
        read: &ReadState,
        verb: &VerbDecl,
        actor: &ProvedActor,
        for_whom: Option<Holder>,
        args: &[u8],
    ) -> Result<Self, Refusal> {
        if !proposal::is_core_verb(read, verb, RENAME) {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                "people.rename is only the core rename verb",
            ));
        }
        let Some(holder) = proposal::direct_self_person(read, actor, for_whom) else {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                "people.rename is only for an in-vault person acting directly",
            ));
        };
        let Some(decoded) = decode_rename_args(args) else {
            return Err(Refusal::new(
                super::words::INPUT_UNREADABLE,
                "people.rename input must decode canonically as RenameArgs",
            ));
        };
        let caller = holder
            .as_person()
            .expect("direct_self_person yields a person holder");
        let behind = read.folded.people.companion_of(&decoded.person);
        if decoded.person == caller || behind == Some(caller) {
            return Ok(Self::DirectSelf(holder));
        }
        if super::proved_owner(read, actor) {
            return Ok(Self::ProvedOwner(holder));
        }
        Err(Refusal::new(
            core_grant::words::MISSING_POWER,
            "another person is renamed by a proved Owner, an agent also by the person behind it",
        ))
    }
}

/// Judges power for one `people.rename` call.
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
            if !is_direct_owner_power(&power, holder) {
                return Err(Refusal::new(
                    core_grant::words::MISSING_POWER,
                    "renaming another person requires the Owner's own standing Grant",
                ));
            }
            Ok(power)
        }
    }
}

/// Write-time GA-2 recheck for `people.rename`: never falls back to arbitrary Grants.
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
            "people.rename standing no longer holds at the write ({}): {}",
            r.word, r.why
        ))
    })?;
    match (standing, super::stands_on_its_holder(&judged.power)) {
        (RenameStanding::DirectSelf(holder), true) => super::recheck_direct_power(judged, holder)
            .ok_or_else(|| {
                ended(
                    "the caller no longer stands directly for their own rename at the write".into(),
                )
            }),
        (RenameStanding::ProvedOwner(holder), false) => {
            if judged.owner != CORE
                || judged.power.place != judged.input.place
                || judged.power.reach != Reach::At(judged.power.place)
                || !is_direct_owner_power(&judged.power, holder)
            {
                return Err(ended(
                    "the recorded Owner rename power does not match the call at the write".into(),
                ));
            }
            let verdict = judge_all(
                &judged.power.asked,
                &judged.power.power,
                &judged.power.reach,
                &read.folded.grant,
                role_table,
                &read.folded.people,
                chain,
                read.times.authority,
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
                return Err(ended(
                    "the Owner standing Grant no longer stands for people.rename at the write"
                        .into(),
                ));
            }
            Ok(allowed)
        }
        (RenameStanding::DirectSelf(_), false) | (RenameStanding::ProvedOwner(_), true) => Err(
            ended("people.rename standing basis does not match the call at the write".into()),
        ),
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

fn is_direct_owner_power(power: &Power, holder: Holder) -> bool {
    power.on_the_way.is_none()
        && !power.is_proposal_grant()
        && power.power == RENAME
        && power.holders == [holder]
        && power.asked == [holder]
        && is_direct_owner_allowed(&power.allowed, holder)
}

fn decode_rename_args(args: &[u8]) -> Option<RenameArgs> {
    let (decoded, rest) = postcard::take_from_bytes::<RenameArgs>(args).ok()?;
    if !rest.is_empty() {
        return None;
    }
    let canonical = postcard::to_allocvec(&decoded).ok()?;
    (canonical == args).then_some(decoded)
}
