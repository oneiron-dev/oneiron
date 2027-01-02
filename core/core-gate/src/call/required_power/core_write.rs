//! A direct call of one of the core's own writes whose caller holds no power for it: whether it parks a Check-in, by the
//! one table `core_gate_read::missing_power::CORE_WRITE_POLICIES`, and as whose act its yes runs.
//!
//! Only a live person or agent calling from its own host for itself is asked for; an Owner, a pack's body, a program, a
//! machine and a call for somebody else keep the refusal. A call that could never run (its input does not decode, what
//! it names is not there, the log would not count it) keeps the refusal too, so no ask is opened that no answer helps.

use super::{JudgePowerOutcome, PowerShortfall, person_stands};
use crate::call::{Flight, hands, held};
use crate::core_body::held_operands::{
    Operand, TARGET_ASKS, TARGET_POWER, held_operands_for, rows_shown,
};
use crate::core_body::part_a::setting as setting_verbs;
use crate::core_body::part_b::{grant as grant_verbs, machine as machine_verbs};
use crate::judge::{self, Power, ProvedActor};
use crate::types::{Origin, ReadState};
use core_base::register::{Name, Refusal};
use core_checkin::RiskCause;
use core_decls::grant::{Holder, Reach, powers};
use core_decls::setting::{SetBy, SettingPlace, Slot, SlotValue, Value, WriteMode};
use core_gate_read::missing_power::{CoreWritePolicy, core_write_policy, is_power_of_root_custody};
use core_gate_read::opening::{OpeningSource, normalize_reach};
use core_gate_read::setting_authority::SettingAuthority;
use core_grant::judge::is_owner_grant;
use core_pack::CORE;
use core_pack_api::{InputRead, PlaceFrom, VerbDecl};
use core_people::{PersonId, PersonKind};
use core_rows::scope::Place;
use std::collections::BTreeSet;

/// The missing power `refusal` names, as a hold when the table and the call allow one, else as the refusal it is.
pub(super) fn held_for_missing_power(
    read: &ReadState,
    f: &Flight,
    verb: &VerbDecl,
    input: &InputRead,
    refusal: Refusal,
) -> JudgePowerOutcome {
    let cause = asks_for_itself(read, f).and_then(|asker| hold_cause(read, f, verb, input, asker));
    match cause {
        Some(cause) => {
            JudgePowerOutcome::Shortfall(shortfall(read, f, verb, input, cause, refusal))
        }
        None => JudgePowerOutcome::Refused(refusal),
    }
}

/// The caller holds the verb's power, and the log still counts the act under an Owner's word alone: a key that only an
/// Owner, or a holder of the Owner's Grant that names it, changes; the mark of a key; a machine's place in the vault.
/// The act is asked of an Owner here instead of being refused after the judgement.
pub(super) fn held_though_the_power_stands(
    read: &ReadState,
    f: &Flight,
    verb: &VerbDecl,
    input: &InputRead,
    power: &Power,
) -> Option<PowerShortfall> {
    let needs_owner = |word: Name| {
        let why = format!("{} counts only as an Owner's own act", verb.name);
        Some(Refusal::new(word, why))
    };
    let refusal = if verb.name == setting_verbs::MOVE_MARK {
        needs_owner(core_setting::words::MARK_NEEDS_OWNER)
    } else if verb.name == machine_verbs::ANSWER || verb.name == machine_verbs::REMOVE {
        needs_owner(core_machine::words::NOT_AN_OWNER)
    } else if core_write_policy(&verb.name) == Some(CoreWritePolicy::SettingWrite)
        && !power.is_setting_proposal()
        && !power.is_proposal_grant()
    {
        let key = SettingWrite::of(&verb.name, &input.args)?.key;
        let risky = judge::mark_of_key(read, &key).ok()? == SetBy::Risky;
        risky
            .then(|| judge::may_change_key(read, &f.actor, power, &key).err())
            .flatten()
    } else {
        None
    }?;
    let asker = asks_for_itself(read, f)?;
    (hold_cause(read, f, verb, input, asker)? == RiskCause::OwnerCommits)
        .then(|| shortfall(read, f, verb, input, RiskCause::OwnerCommits, refusal))
}

/// Where the act is asked for and runs: a pack, a person, a machine, a Grant and a Setting of the vault's are the whole
/// vault's, from whatever place the caller works at (every fold judges them at the vault's reach), so the ask and the
/// power it may give are the vault's too. A verb that reads its place from its input keeps it, and a Setting of a
/// project keeps the place it was called at.
fn place_asked_at(verb: &VerbDecl, input: &InputRead) -> Place {
    let of_a_project = SettingWrite::of(&verb.name, &input.args)
        .is_some_and(|write| matches!(write.place, SettingPlace::Project(_)));
    if verb.place != PlaceFrom::Call || of_a_project {
        return input.place;
    }
    core_vault::log::log_place()
}

fn setting_reaches(
    read: &ReadState,
    f: &Flight,
    place: Place,
    write: &SettingWrite,
) -> BTreeSet<Name> {
    let Ok(mark) = judge::mark_of_key(read, &write.key) else {
        return BTreeSet::new();
    };
    if mark != SetBy::Risky {
        return BTreeSet::new();
    }
    let actor = core_setting::Actor::Person(f.actor.holder().id);
    let kin = core_setting::Kin::default();
    let cx = core_gate_read::judge::setting_proposal::setting_context(
        &read.folded,
        place,
        f.actor.holder().person_id(),
    );
    let Ok(class) = cx.classify_change_with_mode(
        &read.snapshot,
        &read.tables.keys,
        &actor,
        &kin,
        &write.key,
        write.place,
        write.value.as_ref(),
        write.mode,
    ) else {
        return BTreeSet::new();
    };
    core_checkin::setting_change_reaches(mark, class.direction)
}

fn shortfall(
    read: &ReadState,
    f: &Flight,
    verb: &VerbDecl,
    input: &InputRead,
    cause: RiskCause,
    refusal: Refusal,
) -> PowerShortfall {
    let place = place_asked_at(verb, input);
    let mut reaches: BTreeSet<Name> = verb.effects.iter().cloned().collect();
    let reach = match SettingWrite::of(&verb.name, &input.args) {
        Some(write) => {
            reaches.extend(setting_reaches(read, f, place, &write));
            // A Pin is the vault's word wherever its slot is, and is judged at the vault's reach (`judge`).
            if write.mode == WriteMode::Pin {
                Reach::Vault
            } else {
                Reach::At(place)
            }
        }
        None => Reach::At(place),
    };
    PowerShortfall {
        power: verb.power.clone(),
        cause,
        effective_place: place,
        reach,
        reaches,
        refusal,
        bound: rows_shown(read, &verb.name, &f.input),
    }
}

/// The live person or agent who calls this core write directly and for itself, and is no Owner.
fn asks_for_itself(read: &ReadState, f: &Flight) -> Option<PersonId> {
    if f.row.owner != CORE
        || f.went_on_before()
        || !matches!(f.origin, Origin::Host)
        || f.from_outer.by_pack.is_some()
        || f.from_outer.run_cut.is_some()
        || f.from_outer.frozen_run_bound.is_some()
    {
        return None;
    }
    let ProvedActor::Person(proved) = &f.actor else {
        return None;
    };
    let person = proved.person;
    let (people, grants) = (&read.folded.people, &read.folded.grant);
    let known = matches!(
        people.kind(&person),
        Some(PersonKind::Human | PersonKind::Agent)
    );
    let for_itself = f.for_whom.is_none_or(|who| who == Holder::person(person));
    (known
        && for_itself
        && person_stands(read, proved)
        && !core_grant::is_owner(person, grants, people))
    .then_some(person)
}

/// Whose act the yes to this call would run as, or `None` when the call is not held.
fn hold_cause(
    read: &ReadState,
    f: &Flight,
    verb: &VerbDecl,
    input: &InputRead,
    asker: PersonId,
) -> Option<RiskCause> {
    let policy = core_write_policy(&verb.name)?;
    // What the Owner is shown is read from the same frozen bytes the yes runs; a call with nothing to show is not held.
    let shown = held_operands_for(read, &verb.name, &f.input, Some(&f.actor))?;
    match policy {
        CoreWritePolicy::RunsAsRequester { .. } => {
            runs_once_as(read, f, verb, input, asker).then(|| {
                held::target_power(read, verb).map_or(RiskCause::RiskyPower, |power| power.cause)
            })
        }
        CoreWritePolicy::CommittedByOwner => (may_be_asked_of_an_owner(read, verb, input)
            && !hands_on_root_custody(&verb.name, &shown))
        .then_some(RiskCause::OwnerCommits),
        CoreWritePolicy::SettingWrite => setting_cause(read, f, verb, input, asker),
        CoreWritePolicy::ActPower | CoreWritePolicy::NeverHeld(_) => None,
    }
}

/// Whether every machine's fold would count the requester's own act under one single-use yes.
fn runs_once_as(
    read: &ReadState,
    f: &Flight,
    verb: &VerbDecl,
    input: &InputRead,
    asker: PersonId,
) -> bool {
    hands::opening::core_write_once_countable(
        read,
        &verb.name,
        &f.row.body,
        place_asked_at(verb, input),
        normalize_reach(Reach::At(place_asked_at(verb, input))),
        &f.input,
        asker,
        false,
        &OpeningSource::Direct,
        false,
        hands::opening::BatchOnceCheck::Precomputed(None),
    )
}

/// Whether the act would leave somebody, or a pack, with a power of root custody the ask shows: a yes to it would be the
/// act that is never asked for, with one step between. Taking such a Grant back is asked for like any other.
fn hands_on_root_custody(verb: &Name, shown: &[Operand]) -> bool {
    *verb != grant_verbs::TAKE_BACK
        && shown
            .iter()
            .filter(|(what, _)| *what == TARGET_POWER || *what == TARGET_ASKS)
            .any(|(_, power)| Name::parse(power).is_ok_and(|p| is_power_of_root_custody(&p)))
}

/// An Owner's own Grant is no agent's to ask away, the Owner's role is given by `grant.make_owner` alone, and no ask
/// offers a role whose row holds a power of root custody (a deputy's). The powers of a person's own keys, which a
/// member's row holds for themselves, are none of those.
fn may_be_asked_of_an_owner(read: &ReadState, verb: &VerbDecl, input: &InputRead) -> bool {
    let of_root_custody = |role: &Name| {
        *role == core_grant::roles::OWNER
            || read.folded.role_table().map_or(true, |table| {
                table.powers_of(role).is_some_and(|row| {
                    row.iter()
                        .any(|p| is_power_of_root_custody(p) && !powers::OWN_KEYS.contains(p))
                })
            })
    };
    if verb.name == grant_verbs::TAKE_BACK {
        return postcard::from_bytes::<grant_verbs::TakeBack>(&input.args)
            .ok()
            .and_then(|a| read.folded.grant.grant(&a.grant))
            .is_some_and(|(grant, state)| {
                state == core_grant::GrantState::Standing && !is_owner_grant(grant)
            });
    }
    if verb.name == grant_verbs::GIVE {
        return postcard::from_bytes::<grant_verbs::Give>(&input.args)
            .is_ok_and(|a| !a.role.as_ref().is_some_and(of_root_custody));
    }
    if verb.name == grant_verbs::GIVE_ROLE {
        return postcard::from_bytes::<grant_verbs::RoleArgs>(&input.args)
            .is_ok_and(|a| !of_root_custody(&a.role));
    }
    true
}

struct SettingWrite {
    key: Name,
    place: SettingPlace,
    value: Option<Value>,
    mode: WriteMode,
}

impl SettingWrite {
    fn of(verb: &Name, args: &[u8]) -> Option<SettingWrite> {
        let (key, place, value, mode) = if *verb == setting_verbs::SET {
            let (a, _, mode) = core_setting::decode_write_args::<SlotValue>(args).ok()?;
            (a.key, a.place, Some(a.value), mode)
        } else if *verb == setting_verbs::CLEAR {
            let (a, _, mode) = core_setting::decode_write_args::<Slot>(args).ok()?;
            (a.key, a.place, None, mode)
        } else {
            return None;
        };
        Some(SettingWrite {
            key,
            place,
            value,
            mode,
        })
    }
}

fn setting_cause(
    read: &ReadState,
    f: &Flight,
    verb: &VerbDecl,
    input: &InputRead,
    asker: PersonId,
) -> Option<RiskCause> {
    let write = SettingWrite::of(&verb.name, &input.args)?;
    // The role table says what every role of the vault holds: like `grant.set_power`, an Owner changes it himself.
    if write.key == core_grant::KEY_ROLE_TABLE {
        return None;
    }
    // A Limit an Owner set on this holder and key is his answer already.
    let limited = SettingAuthority::live(
        &read.folded,
        &read.tables.keys,
        &read.snapshot,
        read.times.authority,
    )
    .write_suppressed(
        Holder::person(asker),
        &core_setting::ACT_SET,
        &write.key,
        &write.place,
        Some(input.place),
        true,
        write.mode == WriteMode::Pin,
    );
    if limited {
        return None;
    }
    let mark = judge::mark_of_key(read, &write.key).ok()?;
    if mark == SetBy::Risky || write.mode == WriteMode::Pin {
        return Some(RiskCause::OwnerCommits);
    }
    runs_once_as(read, f, verb, input, asker).then_some(RiskCause::MissingPower)
}
