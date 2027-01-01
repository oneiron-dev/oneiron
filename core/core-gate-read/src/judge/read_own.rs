//! Direct-self and own-program standing and write-time GA-2 recheck for core `people.read_own`.
//!
//! Only the exact core `people.read_own` entry (`Access::Read`, `power == powers::READ`) is
//! admitted under `Basis::Itself` with no Grant asked:
//! - A live direct [`ProvedActor::Person`] (human or agent) acting directly for themself at
//!   [`Origin::Host`] (any place, including the vault's place when no place is named).
//! - A live person (human or agent) calling `people.read_own` from their own caller program
//!   (`Origin::Nested { fills: None, in_fill: 0, carried: None, .. }` with sole holder
//!   `[Holder::person(p)]` and `for_whom` none or `Holder::person(p)`).
//!
//! Never admitted here:
//! - A carried session forward (`Origin::Nested { carried: Some(_), .. }`): stays on its ordinary
//!   Grant path unchanged.
//! - A machine key, a pack, a key speaking for nobody, an invitee, a put-out person, a call
//!   through a pack (`call_verb`), a port fill, or mismatched `for_whom`.

use super::{Judged, Power, ProvedActor, direct_self_person, registered_core_verb, sole_caller};
use crate::types::{Origin, ReadState};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, powers};
use core_grant::Allowed;
use core_pack_api::{Access, VerbDecl};
use core_rows::scope::Place;

/// Core verb name for reading the caller's own proved person id.
pub(super) const READ_OWN: Name = Name::new("people.read_own");

/// Validated witness that one `people.read_own` call qualifies for `Basis::Itself` standing.
/// Constructible only through [`ReadOwnStanding::check`], making it impossible to admit any other
/// verb, carried session, pack, machine, invitee, or mismatched `for_whom`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ReadOwnStanding {
    holder: Holder,
    program: bool,
}

impl ReadOwnStanding {
    fn check(
        read: &ReadState,
        verb: &VerbDecl,
        actor: &ProvedActor,
        origin: Option<&Origin>,
        for_whom: Option<Holder>,
    ) -> Option<Self> {
        if !is_core_read_own(read, verb) {
            return None;
        }
        if let Some(person) = direct_self_person(read, actor, for_whom) {
            return matches!(origin, None | Some(Origin::Host)).then_some(Self {
                holder: Holder::person(person),
                program: false,
            });
        }
        let Some(Origin::Nested {
            fills: None,
            in_fill: 0,
            carried: None,
            ..
        }) = origin
        else {
            return None;
        };
        let holder = program_self_person(read, actor, for_whom)?;
        Some(Self {
            holder,
            program: true,
        })
    }
}

/// Judges `Basis::Itself` power for a qualifying core `people.read_own` call. Returns `None` for
/// every other verb and for every caller that must stay on the ordinary Grant path (machines,
/// packs, carried sessions, mismatched `for_whom`).
pub(super) fn judge_call(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    origin: Option<&Origin>,
    for_whom: Option<Holder>,
    place: &Place,
) -> Option<Result<Power, Refusal>> {
    let standing = ReadOwnStanding::check(read, verb, actor, origin, for_whom)?;
    Some(
        super::holder_itself_power(read, verb, standing.holder, place).map(|mut power| {
            power.read_own = Some(standing);
            power
        }),
    )
}

/// Write-time GA-2 recheck for a `people.read_own` call whose power stood on `Basis::Itself`.
pub(super) fn recheck_at_write(read: &ReadState, judged: &Judged) -> Option<Allowed> {
    let standing = judged.power.read_own?;
    if !is_core_read_own(read, &judged.verb) {
        return None;
    }
    let live_holder = if standing.program {
        program_self_person(read, &judged.actor, Some(judged.for_whom))?
    } else {
        Holder::person(direct_self_person(
            read,
            &judged.actor,
            Some(judged.for_whom),
        )?)
    };
    if live_holder != standing.holder {
        return None;
    }
    super::recheck_direct_power(judged, live_holder)
}

fn is_core_read_own(read: &ReadState, verb: &VerbDecl) -> bool {
    verb.name == READ_OWN
        && matches!(verb.access, Access::Read)
        && registered_core_verb(read, verb, &powers::READ)
}

fn program_self_person(
    read: &ReadState,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
) -> Option<Holder> {
    let ProvedActor::Carried { first, chain, .. } = actor else {
        return None;
    };
    if chain.as_slice() != [*first] {
        return None;
    }
    sole_caller(read, actor, for_whom).map(Holder::person)
}
