//! Single unified pre-effect power decision for all calls with a registered act power (`x.power.y`),
//! replacing live `owner_open` Setting keys, `SettingOpen`, body probes (`before_wait`), and
//! closed-write denial transport (`closed_write`, `Tracker`, `BoundRun`).
//!
//! Pipeline:
//! 1. After authenticating and decoding the input frame, select the operation's [`PowerRequirement`]
//!    using the declaration alone for unconditional acts or a strictly read-only pure selector
//!    sharing the family's argument/row predicate for conditional acts.
//! 2. Query `Folded::act_power_at` for `x.power.y` (which suffices for entry without requiring a
//!    separate ordinary `verb.power`). Preserve masked reads and lesser fallbacks (`OptionalActPower`)
//!    with no ask when the ordinary power stands.
//! 3. On a real missing-power shortfall, route direct self-person calls directly into
//!    `held::power::hold_for_power` (and sole-Owner caller-program calls into
//!    `nested::opening::try_hold_program_power`) without probing any body.
//! 4. Carry only the single chosen [`GrantBasis`] (`Owner`, `Role`, `Explicit`, `LegacyOpening`,
//!    `Once`, or `None`) into bodies; re-judge and pin both Grants and selection row versions at
//!    commit, kept-answer read, and receipt read-back.

use super::{Flight, held, nested, opening, run_cut};
use crate::Gate;
use crate::commit::{self, KeptCall};
use crate::judge::{self, ActPowerJudgedRoute, Judged, Power, ProvedActor};
use crate::types::{CallAnswer, CoreFacts, Origin, ReadState, Receipt, ReceiptEnd, Times};
use crate::verbs::VerbBody;
use crate::view::{BodyOf, NarrowedView};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::RiskCause;
use core_decls::grant::{
    GrantBasis, GrantId, Holder, HolderKind, Reach, owner_open_key, owner_open_setting_basis,
};
use core_decls::setting::{SetBy, Value, ValueType};
use core_gate_read::fold::grant_basis_of_source;
use core_gate_read::opening::{OpeningSource, REQUEST_OPENING, normalize_reach};
use core_grant::judge::{is_owner_grant, setting_key_power};
use core_grant::{
    ActPowerContext, ActPowerDescriptor, ActPowerJudgement, ActPowerQuery, ActPowerRoute, Allowed,
};
use core_pack::CORE;
use core_pack_api::{
    Access, ActContext, ActInput, AnswerNotAtHand, CoreCalls, InputRead, PowerRequirement,
    PowerSelect, VerbDecl,
};
use core_people::ProofKind;
use core_rows::memory::{Filter, MemoryCalls, Seen, SourcesSeen, Writer};
use core_rows::scope::{Place, ScopeValue};
use core_rows::store::{Batch, Expected, Row, RowKey, View};
use core_scope::ParentChain;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// A verified missing-power shortfall on a registered act power, ready to enter `hold_for_power`
/// (or sole-Owner program confirmation) with zero body execution.
#[derive(Clone, Debug)]
pub(crate) struct PowerShortfall {
    pub(crate) descriptor: ActPowerDescriptor,
    pub(crate) effective_place: Place,
    pub(crate) reach: Reach,
    pub(crate) refusal: Refusal,
    pub(crate) bound: Vec<(RowKey, Id)>,
}

/// Outcome of judging a flight's power requirement.
impl From<Refusal> for JudgePowerOutcome {
    fn from(r: Refusal) -> Self {
        Self::Refused(r)
    }
}

#[allow(clippy::large_enum_variant)]
pub(crate) enum JudgePowerOutcome {
    Power(Power),
    Shortfall(PowerShortfall),
    Refused(Refusal),
}

/// Selects and judges the required power for `f` on `read` BEFORE running any body or creating any
/// effect, returning a ready [`Power`] (carrying its single chosen [`GrantBasis`] and any bound
/// selection row versions), a [`PowerShortfall`] for `hold_for_power`, or a refusal.
pub(crate) fn judge_power_for_flight(
    gate: &dyn super::Authority,
    read: &ReadState,
    f: &Flight,
    verb: &VerbDecl,
    input: &InputRead,
    active_cut: Option<&run_cut::ActiveCut>,
) -> JudgePowerOutcome {
    let Some(desc) = read.folded.act_power_descriptor(&read.tables, &verb.name) else {
        return judge_ordinary_verb(read, f, verb, input, active_cut);
    };

    let holders = judge::holders_of(&f.actor, f.for_whom);
    if holders
        .iter()
        .any(|h| !core_machine::pairing::holder_stands(&read.folded.machine, h))
    {
        return JudgePowerOutcome::Refused(Refusal::new(
            core_grant::words::NOT_STANDING,
            "a machine on the way is not in the vault",
        ));
    }
    let chain = match judge::parent_chain_of(read, &input.place) {
        Ok(c) => c,
        Err(r) => return JudgePowerOutcome::Refused(r),
    };
    let role_table = match judge::role_table_in_force(read, &chain) {
        Ok(rt) => rt,
        Err(r) => return JudgePowerOutcome::Refused(r),
    };
    let for_whom = f.for_whom.unwrap_or_else(|| f.actor.holder());
    let person = Some(for_whom)
        .filter(|h| h.kind == HolderKind::Person)
        .map(|h| h.id);
    let settings = match judge::settings_in_force(read, &f.row.owner, &chain, person) {
        Ok(s) => s,
        Err(r) => return JudgePowerOutcome::Refused(r),
    };
    let outer_audience = match &f.origin {
        Origin::Nested { audience, .. } => {
            judge::readers_of(read, audience, &role_table, gate.public_places())
        }
        _ => Vec::new(),
    };
    let readers: Vec<_> = holders
        .iter()
        .map(|h| judge::scope_of(read, h, &role_table))
        .chain(outer_audience)
        .collect();
    let body_of = if f.row.owner == CORE {
        BodyOf::Core
    } else {
        BodyOf::Pack(f.row.owner.clone())
    };
    let view = make_selector_view(
        read,
        body_of,
        &f.actor,
        &holders,
        readers,
        input.place,
        active_cut,
    );
    let scope = judge::scope_now(read, &for_whom, &input.place)
        .unwrap_or_else(|| ScopeValue::nothing(for_whom.id, read.times.recording));
    let cx = ActContext {
        actor: f.actor.holder(),
        for_whom,
        place: input.place,
        settings,
        at: read.times.recording,
        act: f.call.0,
        scope,
    };

    let requirement = match &f.row.body {
        VerbBody::Core(_) => select_core_power(gate, read, f, &cx, &view, verb),
        VerbBody::Pack(body) => {
            let pick = PurePowerSelect {
                read,
                f,
                chain: &chain,
                role_table: &role_table,
                active_cut,
                person,
                memory: view.memory(),
            };
            body.select_power(&verb.name, &cx, &view, &f.input, &pick)
        }
        VerbBody::Sandboxed { .. } | VerbBody::NotHere => Ok(PowerRequirement::act_power()),
    };

    let requirement = match requirement {
        Ok(req) => req,
        Err(r) => return JudgePowerOutcome::Refused(r),
    };

    let effective_chain_and_table =
        |effective_reach: &Reach| -> Result<(ParentChain, Value), Refusal> {
            let effective_chain = match effective_reach {
                Reach::Vault => ParentChain::default(),
                Reach::At(p) if *p == input.place => chain.clone(),
                Reach::At(p) => judge::parent_chain_of(read, p)?,
            };
            let effective_role_table = if effective_chain == chain {
                role_table.clone()
            } else {
                judge::role_table_in_force(read, &effective_chain)?
            };
            Ok((effective_chain, effective_role_table))
        };

    match requirement {
        PowerRequirement::ActPower {
            reach,
            bound,
            named_readers_setting,
        } => {
            let effective_reach = reach.unwrap_or(Reach::At(input.place));
            let (effective_chain, effective_role_table) =
                match effective_chain_and_table(&effective_reach) {
                    Ok(pair) => pair,
                    Err(r) => return JudgePowerOutcome::Refused(r),
                };
            match eval_act_power(
                read,
                f,
                &desc,
                &holders,
                &input.place,
                &effective_reach,
                &effective_chain,
                &effective_role_table,
                active_cut,
                bound.clone(),
            ) {
                Ok(power) => JudgePowerOutcome::Power(power),
                Err(r) if r.word == core_grant::words::MISSING_POWER => {
                    // Check verified `ApproveOnce` resume basis first.
                    if let Some((held_row, _)) = &f.resumed {
                        match held::power::resumed_once_power(read, f, held_row, verb, input) {
                            Ok(Some(mut once_power))
                                if once_power.power == *desc.branch_power() =>
                            {
                                once_power.bound_selection = bound;
                                return JudgePowerOutcome::Power(once_power);
                            }
                            Ok(_) => {}
                            Err(err) => return JudgePowerOutcome::Refused(err),
                        }
                    }
                    // Preserve legacy named-reader Setting evidence when a pack's read verb
                    // names its own risky text reader-list Setting key.
                    if let Some(setting_key) = named_readers_setting.as_ref()
                        && let Some(power) = named_readers_setting_power(
                            read,
                            f,
                            verb,
                            &desc,
                            setting_key,
                            &holders,
                            &input.place,
                            &effective_reach,
                            &effective_chain,
                            &effective_role_table,
                            bound.clone(),
                        )
                    {
                        return JudgePowerOutcome::Power(power);
                    }
                    JudgePowerOutcome::Shortfall(PowerShortfall {
                        descriptor: desc,
                        effective_place: input.place,
                        reach: effective_reach,
                        refusal: r,
                        bound,
                    })
                }
                Err(r) => JudgePowerOutcome::Refused(r),
            }
        }
        PowerRequirement::OptionalActPower { bound } => {
            let effective_reach = if core_verb_requires_vault_reach(&verb.name, &f.row.owner) {
                Reach::Vault
            } else {
                Reach::At(input.place)
            };
            let (effective_chain, effective_role_table) =
                match effective_chain_and_table(&effective_reach) {
                    Ok(pair) => pair,
                    Err(r) => return JudgePowerOutcome::Refused(r),
                };
            if let Ok(power) = eval_act_power(
                read,
                f,
                &desc,
                &holders,
                &input.place,
                &effective_reach,
                &effective_chain,
                &effective_role_table,
                active_cut,
                bound.clone(),
            ) {
                return JudgePowerOutcome::Power(power);
            }
            // Fall back to ordinary verb power for the masked/lesser operation (NO ask!).
            match judge::judge_power_of_call_at(read, verb, &f.actor, &f.origin, f.for_whom, input)
            {
                Ok(mut power) => {
                    power.grant_basis = GrantBasis::None;
                    power.bound_selection = bound;
                    JudgePowerOutcome::Power(power)
                }
                Err(r) if r.word == core_grant::words::MISSING_POWER => {
                    if let Some((held_row, _)) = &f.resumed {
                        match held::power::resumed_once_power(read, f, held_row, verb, input) {
                            Ok(Some(mut once_power))
                                if once_power.power == *desc.branch_power()
                                    || once_power.power == verb.power =>
                            {
                                if once_power.power != *desc.branch_power() {
                                    once_power.grant_basis = GrantBasis::None;
                                }
                                once_power.bound_selection = bound;
                                return JudgePowerOutcome::Power(once_power);
                            }
                            Ok(_) => {}
                            Err(err) => return JudgePowerOutcome::Refused(err),
                        }
                    }
                    JudgePowerOutcome::Refused(r)
                }
                Err(r) => JudgePowerOutcome::Refused(r),
            }
        }
        PowerRequirement::Ordinary { bound } => {
            match judge::judge_power_of_call_at(read, verb, &f.actor, &f.origin, f.for_whom, input)
            {
                Ok(mut power) => {
                    power.grant_basis = direct_owner_basis(read, f, &power.holders);
                    power.bound_selection = bound;
                    JudgePowerOutcome::Power(power)
                }
                Err(r) if r.word == core_grant::words::MISSING_POWER => {
                    // Holding the verb's registered act power (`x.power.y`) also suffices for
                    // entry to that verb even on its ordinary branch (never requires a separate
                    // ordinary power grant first).
                    let effective_reach = Reach::At(input.place);
                    if let Ok(power) = eval_act_power(
                        read,
                        f,
                        &desc,
                        &holders,
                        &input.place,
                        &effective_reach,
                        &chain,
                        &role_table,
                        active_cut,
                        bound.clone(),
                    ) {
                        return JudgePowerOutcome::Power(power);
                    }
                    if let Some((held_row, _)) = &f.resumed {
                        match held::power::resumed_once_power(read, f, held_row, verb, input) {
                            Ok(Some(mut once_power))
                                if once_power.power == *desc.branch_power()
                                    || once_power.power == verb.power =>
                            {
                                if once_power.power != *desc.branch_power() {
                                    once_power.grant_basis = GrantBasis::None;
                                }
                                once_power.bound_selection = bound;
                                return JudgePowerOutcome::Power(once_power);
                            }
                            Ok(_) => {}
                            Err(err) => return JudgePowerOutcome::Refused(err),
                        }
                    }
                    JudgePowerOutcome::Refused(r)
                }
                Err(r) => JudgePowerOutcome::Refused(r),
            }
        }
    }
}

/// Ordinary verb (no active `ActPowerDescriptor`): preserves existing `judge_power_of_call` and
/// sets `GrantBasis::Owner` for a live direct Owner acting for self, or evaluates the waiting
/// outer verb's act power for a resumed held inner continuation (e.g. `train.pin_dispatch`).
fn judge_ordinary_verb(
    read: &ReadState,
    f: &Flight,
    verb: &VerbDecl,
    input: &InputRead,
    active_cut: Option<&run_cut::ActiveCut>,
) -> JudgePowerOutcome {
    let mut power =
        match judge::judge_power_of_call_at(read, verb, &f.actor, &f.origin, f.for_whom, input) {
            Ok(power) => power,
            Err(r) if r.word == core_grant::words::MISSING_POWER => {
                if let Some((held_row, _)) = &f.resumed {
                    match held::power::resumed_once_power(read, f, held_row, verb, input) {
                        Ok(Some(once_power)) => return JudgePowerOutcome::Power(once_power),
                        Ok(None) => return JudgePowerOutcome::Refused(r),
                        Err(err) => return JudgePowerOutcome::Refused(err),
                    }
                }
                return JudgePowerOutcome::Refused(r);
            }
            Err(r) => return JudgePowerOutcome::Refused(r),
        };
    if let Some((basis, pin)) = resumed_waiting_outer_basis(read, f, verb, input, active_cut) {
        power.grant_basis = basis;
        power.bound_selection.push(pin);
    } else {
        power.grant_basis = direct_owner_basis(read, f, &power.holders);
    }
    JudgePowerOutcome::Power(power)
}

/// Evaluates `Folded::act_power_at` for `desc` on `f`, constructing `Power::from_act_power`.
#[allow(clippy::too_many_arguments)]
fn eval_act_power(
    read: &ReadState,
    f: &Flight,
    desc: &ActPowerDescriptor,
    holders: &[Holder],
    place: &Place,
    reach: &Reach,
    chain: &ParentChain,
    role_table: &Value,
    active_cut: Option<&run_cut::ActiveCut>,
    bound: Vec<(RowKey, Id)>,
) -> Result<Power, Refusal> {
    let pause_after = judge::pause_after(read, chain)?;
    let machine_reach = match judge::agent_reach_of(read, holders) {
        core_machine::AgentReach::Acts => core_grant::AgentReach::Acts,
        core_machine::AgentReach::Proposes => core_grant::AgentReach::Proposes,
    };
    let for_whom = f.for_whom.unwrap_or_else(|| f.actor.holder());
    let actor_holder = f.actor.holder();
    let run_grants_owned = active_cut.and_then(|c| ceiling_grants_for(c, holders));
    let run_grants = run_grants_owned.as_ref();

    let (route, judged_route) = match &f.origin {
        Origin::Host
            if matches!(&f.actor, ProvedActor::Person(p) if person_stands(read, p))
                && for_whom == actor_holder
                && holders == [actor_holder] =>
        {
            let direct_owner_eligible = matches!(
                &f.actor,
                ProvedActor::Person(p) if judge::live_owner_grade(read, p)
            );
            (
                ActPowerRoute::Direct {
                    direct_owner_eligible,
                    machine_reach,
                    run_grants,
                },
                ActPowerJudgedRoute::Direct {
                    direct_owner_eligible,
                },
            )
        }
        Origin::Nested { carried: None, .. } => {
            let for_self = for_whom == actor_holder
                || matches!(&f.actor, ProvedActor::Carried { first, .. } if for_whom == *first);
            (
                ActPowerRoute::NestedNonForwarded {
                    holders,
                    for_self,
                    machine_reach,
                    run_grants,
                },
                ActPowerJudgedRoute::NestedNonForwarded { for_self },
            )
        }
        Origin::Nested {
            carried: Some(_), ..
        } => (
            ActPowerRoute::Forwarded {
                holders,
                machine_reach,
                run_grants,
            },
            ActPowerJudgedRoute::Forwarded,
        ),
        _ => (
            ActPowerRoute::CarriedOrForAnother {
                holders,
                machine_reach,
                run_grants,
            },
            ActPowerJudgedRoute::CarriedOrForAnother,
        ),
    };

    let query = ActPowerQuery {
        descriptor: desc,
        holder: actor_holder,
        reach,
        chain,
        route,
        context: ActPowerContext::Live {
            authority_now: read.times.authority,
            recording_now: read.times.recording,
            pause_after: &pause_after,
            last_use_of: &|id| core_grant::access::last_use_of(&read.snapshot, id),
        },
        role_presets: Some(read.verbs.role_presets()),
    };

    let act_allowed = match read.folded.act_power_at(&query) {
        ActPowerJudgement::Allowed(a) => a,
        ActPowerJudgement::Missing(r) => return Err(r),
    };
    let basis = act_allowed
        .primary()
        .map(grant_basis_of_source)
        .unwrap_or(GrantBasis::None);
    Ok(Power::from_act_power(
        desc.branch_power().clone(),
        holders.to_vec(),
        *place,
        *reach,
        chain.clone(),
        role_table.clone(),
        act_allowed.under,
        judge::agent_reach_of(read, holders),
        act_allowed.proposal_only,
        basis,
        judged_route,
        bound,
    ))
}

fn ceiling_grants_for(
    active: &run_cut::ActiveCut,
    holders: &[Holder],
) -> Option<BTreeSet<GrantId>> {
    let mut allowed: Option<BTreeSet<GrantId>> = None;
    for layer in &active.record.ceilings {
        let mut layer_ids = BTreeSet::new();
        for h in holders {
            if let Some(hc) = layer.holders.iter().find(|hc| hc.holder == *h) {
                for cell in &hc.cells {
                    layer_ids.insert(GrantId(cell.base_grant));
                }
            }
        }
        allowed = Some(match allowed {
            None => layer_ids,
            Some(prev) => prev.intersection(&layer_ids).copied().collect(),
        });
    }
    allowed
}

/// Preserves legacy named-reader Setting evidence at the caller's existing scope for a read verb
/// whose pack declares an owned risky text Setting listing hex person IDs, keeping the decision in
/// the Gate rather than as a Setting exception inside a pack body.
#[allow(clippy::too_many_arguments)]
fn named_readers_setting_power(
    read: &ReadState,
    f: &Flight,
    verb: &VerbDecl,
    desc: &ActPowerDescriptor,
    setting_key: &Name,
    holders: &[Holder],
    place: &Place,
    reach: &Reach,
    chain: &ParentChain,
    role_table: &Value,
    bound: Vec<(RowKey, Id)>,
) -> Option<Power> {
    if !matches!(verb.access, Access::Read) {
        return None;
    }
    if read.tables.keys.owner_of(setting_key) != Some(&f.row.owner) {
        return None;
    }
    let key_decl = read.tables.keys.get(setting_key)?;
    if key_decl.set_by != SetBy::Risky || key_decl.value_type != ValueType::Text {
        return None;
    }
    let actor = f.actor.holder();
    let actor_person = holder_person(&actor)?;
    if !read.folded.people.is_in(&actor_person) {
        return None;
    }
    let at = core_setting::ReadAt {
        chain: chain.clone(),
        person: Some(actor_person.0),
        machine: None,
        item: None,
        row: None,
    };
    let in_force =
        core_setting::value_in_force(&read.snapshot, &read.tables.keys, setting_key, &at).ok()?;
    let text = in_force.value.as_text()?;
    let actor_hex = core_base::hex::encode(&actor.id.to_stored());
    if !text.split(' ').any(|id| id == actor_hex) {
        return None;
    }
    // Caller must still hold the ordinary read verb power at this scope.
    let ord = core_grant::judge_all(
        holders,
        desc.ordinary_power(),
        reach,
        &read.folded.grant,
        role_table,
        &read.folded.people,
        chain,
        read.times.authority,
    )
    .into_result()
    .ok()?;
    let mut power = Power::from_act_power(
        desc.ordinary_power().clone(),
        holders.to_vec(),
        *place,
        *reach,
        chain.clone(),
        role_table.clone(),
        ord,
        judge::agent_reach_of(read, holders),
        false,
        GrantBasis::LegacyOpening {
            grant: GrantId::of(&[setting_key.as_str().as_bytes(), &actor.id.to_stored()]),
            giver: None,
        },
        ActPowerJudgedRoute::Direct {
            direct_owner_eligible: false,
        },
        bound,
    );
    // Keep ordinary re-judgement at write (reads never write anyway).
    power.act_power_route = None;
    Some(power)
}

/// Direct structural Owner basis when a live Owner acts directly for themself on an ordinary verb
/// (used by direct-Owner-only checks such as `people.rename`, `checkin.answer`, `grant.who_may`,
/// `tools.question.*`, `fed.accept`, `fed.end`).
fn direct_owner_basis(read: &ReadState, f: &Flight, holders: &[Holder]) -> GrantBasis {
    direct_owner_basis_for(read, &f.origin, &f.actor, f.for_whom, holders)
}

/// Direct structural Owner basis evaluated purely over a [`ReadState`] without a [`Flight`].
pub(super) fn direct_owner_basis_for(
    read: &ReadState,
    origin: &Origin,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    holders: &[Holder],
) -> GrantBasis {
    if !matches!(origin, Origin::Host) {
        return GrantBasis::None;
    }
    let ProvedActor::Person(proved) = actor else {
        return GrantBasis::None;
    };
    let holder = Holder::person(proved.person);
    if !judge::live_owner_grade(read, proved)
        || for_whom.is_some_and(|w| w != holder)
        || holders != [holder]
        || !person_stands(read, proved)
    {
        return GrantBasis::None;
    }
    read.folded
        .grant
        .standing_of(&holder)
        .into_iter()
        .find(|g| is_owner_grant(g))
        .map(|g| GrantBasis::Owner { grant: g.id })
        .unwrap_or(GrantBasis::None)
}

/// Re-evaluates the durable `gate.waiting` outer verb's live act power for a resumed held inner
/// continuation (such as `train.pin_dispatch` / `train.mark_discarding`).
fn resumed_waiting_outer_basis(
    read: &ReadState,
    f: &Flight,
    _verb: &VerbDecl,
    _input: &InputRead,
    active_cut: Option<&run_cut::ActiveCut>,
) -> Option<(GrantBasis, (RowKey, Id))> {
    let (held, _) = f.resumed.as_ref()?;
    let waiting_key = super::waiting::waiting_key(&held.id);
    let waiting_row = read.snapshot.get(&waiting_key)?;
    let waiting: super::waiting::WaitingAct = waiting_row.read()?;
    if waiting.inner != held.id {
        return None;
    }
    let desc = read
        .folded
        .act_power_descriptor(&read.tables, &waiting.verb)?;
    let actor = waiting.actor.thaw();
    let origin = waiting.origin.thaw();
    let holder = actor.holder();
    let for_whom = waiting.for_whom.unwrap_or(holder);
    let holders = judge::holders_of(&actor, waiting.for_whom);
    let chain = judge::parent_chain_of(read, &waiting.at).ok()?;
    let pause_after = judge::pause_after(read, &chain).ok()?;
    let machine_reach = match judge::agent_reach_of(read, &holders) {
        core_machine::AgentReach::Acts => core_grant::AgentReach::Acts,
        core_machine::AgentReach::Proposes => core_grant::AgentReach::Proposes,
    };
    let run_grants_owned = active_cut.and_then(|c| ceiling_grants_for(c, &holders));
    let route = match origin {
        Origin::Host
            if matches!(&actor, ProvedActor::Person(p) if person_stands(read, p))
                && for_whom == holder
                && holders == [holder] =>
        {
            let direct_owner_eligible = matches!(
                &actor,
                ProvedActor::Person(p) if judge::live_owner_grade(read, p)
            );
            ActPowerRoute::Direct {
                direct_owner_eligible,
                machine_reach,
                run_grants: run_grants_owned.as_ref(),
            }
        }
        Origin::Nested { carried: None, .. } => ActPowerRoute::NestedNonForwarded {
            holders: &holders,
            for_self: for_whom == holder,
            machine_reach,
            run_grants: run_grants_owned.as_ref(),
        },
        _ => return None,
    };
    let reach = Reach::At(waiting.at);
    let query = ActPowerQuery {
        descriptor: &desc,
        holder,
        reach: &reach,
        chain: &chain,
        route,
        context: ActPowerContext::Live {
            authority_now: read.times.authority,
            recording_now: read.times.recording,
            pause_after: &pause_after,
            last_use_of: &|id| core_grant::access::last_use_of(&read.snapshot, id),
        },
        role_presets: Some(read.verbs.role_presets()),
    };
    let basis = match read.folded.act_power_at(&query) {
        ActPowerJudgement::Allowed(a) if !a.proposal_only => a
            .primary()
            .map(grant_basis_of_source)
            .unwrap_or(GrantBasis::None),
        _ => GrantBasis::None,
    };
    Some((basis, (waiting_key, waiting_row.version())))
}

/// Pure pre-judgement power selector for all 22 core act-power verbs.
fn select_core_power(
    gate: &dyn super::Authority,
    read: &ReadState,
    f: &Flight,
    cx: &ActContext,
    view: &NarrowedView,
    verb: &VerbDecl,
) -> Result<PowerRequirement, Refusal> {
    let name = &verb.name;
    let parent_fields = gate.parent_fields(read);
    let facts = CoreFacts {
        folded: &read.folded,
        tables: &read.tables,
        machine: read.machine,
        copy: read.copy,
        times: read.times,
        signer: gate.acting_key(read, &f.actor),
        large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
        children_in_vault: &|key, field| core_memory::children_of(&read.snapshot, key, field),
        live_held_of: &|row| core_pack::catalogue::live_held(&read.snapshot, row),
        called_by: f.from_outer.by_pack.as_ref(),
        parent_fields: &parent_fields,
        grant_basis: GrantBasis::None,
        heard_rows: None,
        person_labels_of: &|person| crate::types::person_labels_of(&read.snapshot, person),
    };
    if name.as_str().starts_with("scope.") {
        return crate::core_body::part_a::scope::select_scope_power(
            name, cx, view, &f.input, &facts,
        );
    }
    match name.as_str() {
        "vault.receipts" => Ok(PowerRequirement::optional_act_power()),
        "memory.owner_access" => {
            let frame = core_pack_api::read_input(verb, &cx.place, &f.input)?;
            let _: Option<RowKey> = postcard::from_bytes(&frame.args).map_err(|_| {
                Refusal::new(
                    crate::core_body::part_a::words::INPUT_UNREADABLE,
                    "memory.owner_access: unreadable arguments",
                )
            })?;
            Ok(PowerRequirement::optional_act_power())
        }
        "checkin.erase_entries" | "grant.hosted_guests" | "grant.pact_scoped" => {
            Ok(PowerRequirement::optional_act_power())
        }
        "grant.resume" => {
            let frame = core_pack_api::read_input(verb, &cx.place, &f.input)?;
            let grant_id: GrantId = postcard::from_bytes(&frame.args).map_err(|_| {
                Refusal::new(
                    crate::core_body::part_b::words::INPUT_UNREADABLE,
                    "grant.resume: expected GrantId",
                )
            })?;
            if holder_person(&cx.actor).is_none() {
                return Err(Refusal::new(
                    crate::core_body::part_b::words::ACTOR_NOT_A_PERSON,
                    "this verb is a person's act, and the actor is a machine or a pack",
                ));
            }
            let target_reach = read
                .folded
                .grant
                .grant(&grant_id)
                .map_or(Reach::Vault, |(g, _)| g.reach);
            Ok(PowerRequirement::act_power_at(target_reach, Vec::new()))
        }
        "machine.set_name" => {
            if !read.folded.rooted {
                return Err(Refusal::new(
                    crate::core_body::part_b::words::NEEDS_ROOT,
                    "machine.set_name is a signed act of the authority log, and this vault has no root yet",
                ));
            }
            if holder_person(&cx.actor).is_none() {
                return Err(Refusal::new(
                    crate::core_body::part_b::words::ACTOR_NOT_A_PERSON,
                    "this verb is a person's act, and the actor is a machine or a pack",
                ));
            }
            let frame = core_pack_api::read_input(verb, &cx.place, &f.input)?;
            let _: crate::core_body::part_b::machine::NameArgs = postcard::from_bytes(&frame.args)
                .map_err(|_| {
                    Refusal::new(
                        crate::core_body::part_b::words::INPUT_UNREADABLE,
                        "machine.set_name: unreadable arguments",
                    )
                })?;
            Ok(PowerRequirement::act_power_at(Reach::Vault, Vec::new()))
        }
        "people.let_back_in" => {
            let frame = core_pack_api::read_input(verb, &cx.place, &f.input)?;
            let _: crate::core_body::part_b::people::LetBackInArgs =
                postcard::from_bytes(&frame.args).map_err(|_| {
                    Refusal::new(
                        crate::core_body::part_b::words::INPUT_UNREADABLE,
                        "people.let_back_in: unreadable arguments",
                    )
                })?;
            if holder_person(&cx.actor).is_none() {
                return Err(Refusal::new(
                    crate::core_body::part_b::words::ACTOR_NOT_A_PERSON,
                    "this verb is a person's act, and the actor is a machine or a pack",
                ));
            }
            if f.from_outer.by_pack.is_some() || cx.actor != cx.for_whom {
                return Err(Refusal::new(
                    core_people::words::NOT_AN_OWNER_KEY,
                    "a person is let back in only by an Owner",
                ));
            }
            Ok(PowerRequirement::act_power_at(Reach::Vault, Vec::new()))
        }
        "pack.accept_upgrade" => {
            let frame = core_pack_api::read_input(verb, &cx.place, &f.input)?;
            let decl = core_pack_api::Declaration::decode(&frame.args)?;
            if f.from_outer.by_pack.is_some() {
                return Err(Refusal::new(
                    core_pack::words::UPGRADE_WAITS,
                    format!(
                        "the changed declaration of the pack {} waits for the Owner: only the Owner's own pack.accept_upgrade takes it",
                        decl.name
                    ),
                ));
            }
            Ok(PowerRequirement::act_power_at(Reach::Vault, Vec::new()))
        }
        "pack.accept_non_widening_upgrades" => {
            let frame = core_pack_api::read_input(verb, &cx.place, &f.input)?;
            let _: crate::core_body::part_a::pack::AcceptNonWideningUpgradesArgs =
                postcard::take_from_bytes(&frame.args)
                    .ok()
                    .and_then(|(v, rest)| rest.is_empty().then_some(v))
                    .ok_or_else(|| {
                        Refusal::new(
                            crate::core_body::part_a::words::INPUT_UNREADABLE,
                            "pack.accept_non_widening_upgrades: unreadable arguments",
                        )
                    })?;
            if f.from_outer.by_pack.is_some() {
                return Err(Refusal::new(
                    core_pack::words::UPGRADE_WAITS,
                    "changed declarations of packs wait for the Owner: only the Owner's own pack.accept_non_widening_upgrades takes them",
                ));
            }
            Ok(PowerRequirement::act_power_at(Reach::Vault, Vec::new()))
        }
        "grant.pact_disconnect" | "grant.pact_resign" => {
            if holder_person(&cx.actor).is_none() {
                return Err(Refusal::new(
                    crate::core_body::part_b::words::ACTOR_NOT_A_PERSON,
                    "this verb is a person's act, and the actor is a machine or a pack",
                ));
            }
            if cx.actor != cx.for_whom || f.from_outer.by_pack.is_some() {
                return Err(Refusal::new(
                    crate::core_body::part_b::words::OWNERS_ONLY,
                    "only a vault Owner acting directly for themself may decide a pact or guest change",
                ));
            }
            Ok(PowerRequirement::act_power_at(Reach::Vault, Vec::new()))
        }
        _ => Ok(PowerRequirement::act_power()),
    }
}

/// Routes a missing-power [`PowerShortfall`] directly into `held::power::hold_for_power` (for
/// direct self-person calls) or `nested::opening::try_hold_program_power` (for sole-Owner
/// caller-program calls), or refuses when the route cannot wait.
pub(crate) fn handle_shortfall(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    shortfall: PowerShortfall,
    times: Times,
) -> CallAnswer {
    if f.went_on_before() {
        return super::refuse(gate, f, None, shortfall.refusal, super::Stage::Write, times);
    }
    if gate.pending_session_evidence.is_some() {
        return super::refuse(
            gate,
            f,
            None,
            Refusal::new(
                super::words::VALUE_NEVER_HELD,
                "a nested act under a secret-bearing or piecewise import.session is never held",
            ),
            super::Stage::Judging,
            times,
        );
    }
    if f.from_outer.program_opening.is_some()
        && let Some(held_ans) =
            nested::opening::try_hold_program_power(gate, read, f, &shortfall, times)
    {
        return held_ans;
    }
    if matches!(
        f.origin,
        Origin::Nested {
            carried: Some(_),
            ..
        }
    ) {
        return super::refuse(
            gate,
            f,
            None,
            Refusal::new(
                core_gate_read::carry::words::CARRY_WOULD_HOLD,
                "a forward that would wait for a missing-power ask is refused",
            ),
            super::Stage::Judging,
            times,
        );
    }
    if !matches!(f.origin, Origin::Host) {
        return super::refuse(
            gate,
            f,
            None,
            shortfall.refusal,
            super::Stage::Judging,
            times,
        );
    }
    let ProvedActor::Person(proved) = &f.actor else {
        return super::refuse(
            gate,
            f,
            None,
            shortfall.refusal,
            super::Stage::Judging,
            times,
        );
    };
    let holder = Holder::person(proved.person);
    if f.for_whom.is_some_and(|w| w != holder) || !person_stands(read, proved) {
        return super::refuse(
            gate,
            f,
            None,
            shortfall.refusal,
            super::Stage::Judging,
            times,
        );
    }

    let cause = if shortfall.descriptor.is_risky() {
        RiskCause::RiskyPower
    } else {
        RiskCause::MissingPower
    };
    let hold = held::power::PowerHold {
        requester: proved.person,
        power: shortfall.descriptor.branch_power().clone(),
        cause,
        legacy_key: None,
        reach: normalize_reach(shortfall.reach),
        effective_place: shortfall.effective_place,
        reason: None,
        source: OpeningSource::Direct,
        attached: f.row.entry.decl.is_write(),
        independent_wait: false,
        wrap_opening_outcome: false,
        program_meta: None,
        reaches: f.row.entry.decl.effects.iter().cloned().collect(),
        under: Vec::new(),
        seq: read.snapshot.seq(),
        plan_and_ladder: None,
        caller_view: None,
        callee_view: None,
        bound_selection: shortfall.bound,
    };
    held::power::hold_for_power(gate, read, f, &hold, times)
}

/// Commit-time GA-2 revalidation for regular calls, act-power calls, and resumed `ApproveOnce`
/// holds. Returns `(allowed, under, pins, optional_once_spend)`.
pub(crate) fn judge_again_for_commit(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    used_once: Option<core_checkin::AskId>,
) -> Result<(Allowed, Vec<Id>, Batch, Option<Batch>), Refusal> {
    if let Some((held_row, _)) = &f.resumed
        && opening::resume::program_opening_meta(read, held_row).is_some()
        && let Some(ask_id) = used_once
    {
        return opening::resume::verify_program_once_commit(read, f, judged, held_row, ask_id);
    }
    if let Some((held_row, _)) = &f.resumed
        && held::power::is_direct_once_power_resume(read, held_row)
        && used_once == Some(held_row.ask)
    {
        let (allowed, under, mut pins, spend) =
            held::power::verify_once_commit_basis(read, f, judged, held_row)?;
        for (key, version) in &judged.power.bound_selection {
            pins = pins.expect(key.clone(), Expected::Version(*version));
        }
        return Ok((allowed, under, pins, Some(spend)));
    }
    let allowed = judge::judge_again(read, judged)?;
    let under: Vec<Id> = allowed
        .under
        .iter()
        .filter_map(|u| u.basis.grant())
        .map(|g| g.0)
        .collect();
    let mut pins = Batch::new();
    for (key, version) in &judged.power.bound_selection {
        pins = pins.expect(key.clone(), Expected::Version(*version));
    }
    // Pin any relied-on Grant rows (including owner/giver parent Grant for explicit/role basis).
    for id in &under {
        let key = RowKey::by_id(core_grant::rows::TABLE_GRANT, *id);
        if let Some(row) = read.snapshot.get(&key) {
            pins = pins.expect(key, Expected::Version(row.version()));
        }
    }
    Ok((allowed, under, pins, None))
}

/// Verifies on a repeat of a kept call that if the original receipt relied on a registered act
/// power, that authority still stands for this caller now.
pub(crate) fn kept_basis_stands(
    gate: &Gate,
    read: &ReadState,
    kept: &KeptCall,
    f: &Flight,
) -> Result<Option<Judged>, AnswerNotAtHand> {
    let Some(receipt) = commit::read_receipt(&read.snapshot, &kept.receipt) else {
        return Err(AnswerNotAtHand::Withheld);
    };
    if !receipt_head_made_by_act_power(read, &receipt) {
        return Ok(None);
    }
    if f.row.entry.decl.name == REQUEST_OPENING && receipt.verb != REQUEST_OPENING {
        let ProvedActor::Person(proved) = &f.actor else {
            return Err(AnswerNotAtHand::Withheld);
        };
        if !matches!(f.origin, Origin::Host) || !person_stands(read, proved) {
            return Err(AnswerNotAtHand::Withheld);
        }
        let (outer_frame, outer_rest) = postcard::take_from_bytes::<ActInput>(&f.input)
            .map_err(|_| AnswerNotAtHand::Withheld)?;
        if !outer_rest.is_empty() || outer_frame.encode() != f.input {
            return Err(AnswerNotAtHand::Withheld);
        }
        let (request, req_rest) =
            postcard::take_from_bytes::<core_gate_read::opening::OpeningRequest>(&outer_frame.args)
                .map_err(|_| AnswerNotAtHand::Withheld)?;
        if !req_rest.is_empty()
            || postcard::to_allocvec(&request).ok().as_deref() != Some(outer_frame.args.as_slice())
        {
            return Err(AnswerNotAtHand::Withheld);
        }
        let Some(target) = request.target else {
            return Err(AnswerNotAtHand::Withheld);
        };
        if target.verb != receipt.verb {
            return Err(AnswerNotAtHand::Withheld);
        }
        let Some(target_row) = read.verbs.get(&receipt.verb) else {
            return Err(AnswerNotAtHand::Withheld);
        };
        let target_flight = Flight {
            call: f.call,
            row: target_row.clone(),
            origin: f.origin.clone(),
            actor: f.actor.clone(),
            request: f.request,
            input: target.frame,
            place: receipt.place,
            for_whom: f.for_whom,
            resumed: None,
            hold: None,
            clear: Vec::new(),
            waited: None,
            notes: f.notes.clone(),
            from_outer: f.from_outer.clone(),
            heard: None,
            hooks_floor: f.hooks_floor.clone(),
        };
        let target_judged = super::judge_flight(gate, read, &target_flight, false)
            .map_err(|_| AnswerNotAtHand::Withheld)?;
        if !target_judged.power.grant_basis.is_granted() {
            return Err(AnswerNotAtHand::Withheld);
        }
        return Ok(Some(target_judged));
    }
    let judged =
        super::judge_flight(gate, read, f, false).map_err(|_| AnswerNotAtHand::Withheld)?;
    if !judged.power.grant_basis.is_granted() {
        return Err(AnswerNotAtHand::Withheld);
    }
    Ok(None)
}

/// Narrow read-back predicate for whether a making receipt head recorded an act-power-authorized
/// call (new `x.power.y` Owner/Role/Explicit/LegacyOpening/Once receipts AND historical
/// `owner_open` receipts), exposing no other field of the receipt.
pub(crate) fn receipt_head_made_by_act_power(read: &ReadState, receipt: &Receipt) -> bool {
    receipt_head_made_by_act_power_parts(&read.snapshot, &read.tables, &read.folded, receipt)
}

pub(crate) fn receipt_head_made_by_act_power_parts(
    view: &dyn View,
    tables: &core_pack::Tables,
    folded: &core_gate_read::folded::Folded,
    receipt: &Receipt,
) -> bool {
    if !matches!(receipt.end, ReceiptEnd::Applied | ReceiptEnd::IntentWritten)
        || receipt.carried.is_some()
        || receipt.actor != receipt.for_whom
        || receipt.actor.kind != HolderKind::Person
    {
        return false;
    }
    let Some(desc) = folded.act_power_descriptor(tables, &receipt.verb) else {
        return false;
    };
    let grants = &folded.grant;
    let branch_power = desc.branch_power();
    let legacy_key = desc
        .legacy_key()
        .cloned()
        .or_else(|| owner_open_key(receipt.verb.as_str()));
    let sk_power = legacy_key.as_ref().and_then(setting_key_power);

    // 1. Historical `owner_open_setting_basis` receipt decoding.
    if let Some(ref key) = legacy_key
        && receipt.under.last() == Some(&owner_open_setting_basis(key))
    {
        return true;
    }

    // 2. Grant-backed receipts: Owner, Explicit (`x.power.y` or historical `setting.key.<K>`),
    //    Role (membership Grant in a role that holds or shipped `x.power.y`), or LegacyOpening.
    for id in &receipt.under {
        let gid = GrantId(*id);
        if grants
            .legacy_opening(&gid)
            .is_some_and(|(leg, _)| leg.branch_power == *branch_power)
        {
            return true;
        }
        let Some((g, _)) = grants.grant(&gid) else {
            continue;
        };
        if g.holder != receipt.actor {
            continue;
        }
        if is_owner_grant(g) {
            return true;
        }
        if g.powers.contains(branch_power) {
            return true;
        }
        if let Some(ref sk) = sk_power
            && g.powers.contains(sk)
            && g.parent.is_some_and(|pid| {
                grants
                    .grant(&pid)
                    .is_some_and(|(own, _)| is_owner_grant(own))
            })
        {
            return true;
        }
        if let Some(ref role) = g.role {
            if desc.role_defaults().contains(role) {
                return true;
            }
            if grants
                .role_power_rows()
                .into_iter()
                .any(|row| row.cell.role == *role && row.cell.power == *branch_power)
            {
                return true;
            }
        }
    }

    // 3. Verified local `ApproveOnce` spend matching this call's held id and exact act power.
    let held_id = judge::held_of(receipt.call).0;
    view.scan(&core_checkin::TABLE_ASK, b"")
        .into_iter()
        .filter_map(|(_, row)| row.read::<core_checkin::AskRow>())
        .any(|ask| {
            ask.act.held_act == held_id
                && ask.state == core_checkin::AskState::Spent
                && ask.missing_power() == Some(branch_power)
        })
}

fn core_verb_requires_vault_reach(verb: &Name, owner: &Name) -> bool {
    *owner == CORE
        && matches!(
            verb.as_str(),
            "vault.receipts"
                | "memory.owner_access"
                | "checkin.erase_entries"
                | "grant.hosted_guests"
                | "grant.pact_scoped"
        )
}

fn holder_person(h: &Holder) -> Option<core_people::PersonId> {
    (h.kind == core_decls::grant::HolderKind::Person).then_some(core_people::PersonId(h.id))
}

fn person_stands(read: &ReadState, proved: &core_people::Proved) -> bool {
    if let ProofKind::Key { key, .. } = proved.kind
        && read.folded.people.person_of_key(&key) != Some(proved.person)
    {
        return false;
    }
    read.folded.people.is_in(&proved.person)
}

// ---------------------------------------------------------------------------------------------
// Pure read-only `PowerSelect` implementation
// ---------------------------------------------------------------------------------------------

struct PurePowerSelect<'a> {
    read: &'a ReadState,
    f: &'a Flight,
    chain: &'a ParentChain,
    role_table: &'a Value,
    active_cut: Option<&'a run_cut::ActiveCut>,
    person: Option<Id>,
    memory: crate::memory_door::ActMemory<'a>,
}

impl PowerSelect for PurePowerSelect<'_> {
    fn called_by_a_body(&self) -> bool {
        matches!(self.f.origin, Origin::Nested { .. })
    }

    fn writer(&self) -> Option<Writer> {
        self.memory.writer()
    }

    fn agent_run(&self) -> Option<core_pack_api::body::AgentRun> {
        run_cut::agent_run_of(self.read, self.f, self.active_cut)
    }

    fn actor_in_lineage_of(&self, person: Id) -> bool {
        if judge::holders_of(&self.f.actor, self.f.for_whom)
            .iter()
            .any(|h| h.kind == HolderKind::Person && h.id == person)
        {
            return true;
        }
        if self
            .active_cut
            .is_some_and(|cut| cut.record.in_actor_lineage(person))
        {
            return true;
        }
        let Some(actor_person) = holder_person(&self.f.actor.holder()) else {
            return false;
        };
        let (lineage, _, _) = opening::run_lineage_and_forks(
            &self.read.snapshot,
            &self.read.folded.people,
            actor_person,
        );
        lineage.contains(&person)
    }

    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        self.memory.read_row(view, key)
    }

    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        self.memory.read_rows(view, table, filter, limit)
    }

    fn sources_of(&self, view: &dyn View, key: &RowKey) -> Option<core_rows::memory::SourcesOf> {
        self.memory.sources_of(view, key)
    }

    fn read_document(
        &self,
        view: &dyn View,
        entity: core_rows::memory::EntityId,
    ) -> Option<String> {
        self.memory.read_document(view, entity)
    }

    fn memory(&self) -> Option<&dyn MemoryCalls> {
        Some(&self.memory)
    }

    fn person_is_live_agent(&self, agent: Id) -> bool {
        if !self
            .f
            .row
            .entry
            .marks
            .contains(&core_pack_api::VerbMark::AsksLiveAgent)
        {
            return false;
        }
        let pid = core_people::PersonId(agent);
        self.read.folded.people.is_in(&pid)
            && self.read.folded.people.kind(&pid) == Some(core_people::PersonKind::Agent)
    }

    fn setting_at_row(&self, key: &Name, row: &RowKey) -> Result<Value, Refusal> {
        let view = self.memory.act_view();
        let kind = view
            .get(row)
            .map(|r| r.kind)
            .unwrap_or_else(|| row.table.clone());
        let machine = self.read.machine;
        let actor = self.f.actor.holder().id;
        let for_whom = self.f.for_whom.map_or(actor, |h| h.id);
        let place = self.f.place;
        let fits = |row_place: &core_setting::RowPlace, slot: &core_setting::SettingPlace| {
            let act = core_setting::ActAt {
                place: &place,
                actor,
                for_whom,
                machine,
                row: Some(row_place),
            };
            if core_setting::slot_fits(&act, slot) {
                Ok(())
            } else {
                Err(Refusal::new(
                    crate::core_body::part_a::words::OUTSIDE_THE_PLACE,
                    "a person's own value at a row is read by that person, or by an act made for them, at the row's own place",
                ))
            }
        };
        judge::setting_at_row(
            view,
            machine,
            &self.f.row.owner,
            key,
            &kind,
            row,
            self.person,
            &fits,
        )
    }

    fn version_made_by_owner_access(&self, view: &dyn View, row: &RowKey, version: Id) -> bool {
        let Some(shown) = view.get(row).filter(|r| r.version() == version) else {
            return false;
        };
        let Some(receipt) = commit::read_receipt(
            &self.read.snapshot,
            &crate::types::ReceiptId(shown.stamp.basis),
        ) else {
            return false;
        };
        receipt_head_made_by_act_power(self.read, &receipt)
    }

    fn read_declared_fact(
        &self,
        verb: &Name,
        args: &[u8],
    ) -> Option<Result<(Vec<u8>, Vec<(RowKey, Id)>), Refusal>> {
        let target = self.read.verbs.get(verb)?;
        if target.entry.decl.access != Access::Read
            || !target.entry.decl.effects.is_empty()
            || !target.entry.decl.ports.is_empty()
        {
            return None;
        }
        let VerbBody::Pack(body) = &target.body else {
            return None;
        };
        let holders = judge::holders_of(&self.f.actor, self.f.for_whom);
        let reach = Reach::At(self.f.place);
        if core_grant::judge_all(
            &holders,
            &target.entry.decl.power,
            &reach,
            &self.read.folded.grant,
            self.role_table,
            &self.read.folded.people,
            self.chain,
            self.read.times.authority,
        )
        .into_result()
        .is_err()
        {
            return None;
        }
        let for_whom = self.f.for_whom.unwrap_or_else(|| self.f.actor.holder());
        let readers: Vec<_> = holders
            .iter()
            .map(|h| judge::scope_of(self.read, h, self.role_table))
            .collect();
        let run_sight = self.active_cut.map(run_cut::ActiveCut::run_sight);
        if target
            .entry
            .marks
            .contains(&core_pack_api::VerbMark::RequiresReadSight)
            && !judge::effective_readers_cover_place_under_sight(
                &readers,
                &[],
                run_sight.as_ref(),
                &self.f.place,
            )
        {
            return None;
        }
        let target_view = make_selector_view(
            self.read,
            BodyOf::Pack(target.owner.clone()),
            &self.f.actor,
            &holders,
            readers.clone(),
            self.f.place,
            self.active_cut,
        );
        let settings =
            judge::settings_in_force(self.read, &target.owner, self.chain, self.person).ok()?;
        let scope = judge::scope_now(self.read, &for_whom, &self.f.place)
            .unwrap_or_else(|| ScopeValue::nothing(for_whom.id, self.read.times.recording));
        let cx = ActContext {
            actor: self.f.actor.holder(),
            for_whom,
            place: self.f.place,
            settings,
            at: self.read.times.recording,
            act: self.f.call.0,
            scope,
        };
        let frame = ActInput {
            args: args.to_vec(),
            ..ActInput::default()
        }
        .encode();
        let ro_core = ReadOnlyFactCore {
            read: self.read,
            memory: ReadOnlyMemory {
                inner: target_view.memory(),
            },
            readers,
            run_sight,
        };
        let recording = RecordingView {
            inner: &target_view,
            observed: RefCell::new(BTreeMap::new()),
        };
        let res = body.call(verb, &cx, &recording, &frame, &ro_core);
        let bound: Vec<(RowKey, Id)> = recording.observed.into_inner().into_iter().collect();
        Some(res.map(|ans| (ans.output, bound)))
    }
}

struct RecordingView<'a> {
    inner: &'a dyn View,
    observed: RefCell<BTreeMap<RowKey, Id>>,
}

impl View for RecordingView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let row = self.inner.get(key)?;
        self.observed
            .borrow_mut()
            .entry(key.clone())
            .or_insert_with(|| row.version());
        Some(row)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let rows = self.inner.scan(table, prefix);
        let mut obs = self.observed.borrow_mut();
        for (k, row) in &rows {
            obs.entry(RowKey::new(table.clone(), k.clone()))
                .or_insert_with(|| row.version());
        }
        rows
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }
}

struct ReadOnlyMemory<'a> {
    inner: crate::memory_door::ActMemory<'a>,
}

impl MemoryCalls for ReadOnlyMemory<'_> {
    fn put_record(
        &self,
        _: &dyn View,
        _: &core_rows::store::KindDecl,
        _: &core_rows::memory::WriteContext,
        _: core_rows::memory::NewRecord,
    ) -> Result<(core_rows::memory::RecordId, Batch), Refusal> {
        Err(Refusal::new(
            crate::words::READ_WROTE,
            "read-only selector cannot write",
        ))
    }
    fn archive(
        &self,
        _: &dyn View,
        _: &core_rows::memory::WriteContext,
        _: &RowKey,
    ) -> Result<Batch, Refusal> {
        Err(Refusal::new(
            crate::words::READ_WROTE,
            "read-only selector cannot write",
        ))
    }
    fn writer(&self) -> Option<Writer> {
        self.inner.writer()
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        self.inner.read_row(view, key)
    }
    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        self.inner.read_rows(view, table, filter, limit)
    }
    fn read_rows_after(
        &self,
        view: &dyn View,
        table: &Name,
        filter: &Filter,
        prefix: &[u8],
        after: Option<&[u8]>,
        limit: usize,
    ) -> Vec<Seen> {
        self.inner
            .read_rows_after(view, table, filter, prefix, after, limit)
    }
    fn read_entities_about(
        &self,
        view: &dyn View,
        about: Id,
        filter: &Filter,
        limit: usize,
    ) -> Option<Vec<Seen>> {
        self.inner.read_entities_about(view, about, filter, limit)
    }
    fn read_document(
        &self,
        view: &dyn View,
        entity: core_rows::memory::EntityId,
    ) -> Option<String> {
        self.inner.read_document(view, entity)
    }
    fn sources_seen(&self, view: &dyn View, row: &RowKey) -> Option<SourcesSeen> {
        self.inner.sources_seen(view, row)
    }
    fn erase_recorded(&self, view: &dyn View, key: &RowKey, stood_at: Option<Place>) -> bool {
        self.inner.erase_recorded(view, key, stood_at)
    }
    fn sources_of(&self, view: &dyn View, row: &RowKey) -> Option<core_rows::memory::SourcesOf> {
        self.inner.sources_of(view, row)
    }
    fn newest(
        &self,
        view: &dyn View,
        at: &core_rows::memory::Newest,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Option<(Vec<Seen>, Option<Vec<u8>>)> {
        self.inner.newest(view, at, after, limit)
    }
    fn newest_entries(
        &self,
        view: &dyn View,
        at: &core_rows::memory::Newest,
        after: Option<&[u8]>,
        limit: usize,
        place_admits: &dyn Fn(&core_rows::scope::Place) -> bool,
    ) -> Option<(Vec<core_rows::memory::NewestEntry>, Option<Vec<u8>>)> {
        self.inner
            .newest_entries(view, at, after, limit, place_admits)
    }
    fn read_by_clocks(
        &self,
        view: &dyn View,
        table: &Name,
        filter: &Filter,
        by: &core_rows::memory::ByClocks,
        limit: usize,
    ) -> Vec<Seen> {
        self.inner.read_by_clocks(view, table, filter, by, limit)
    }
    fn plain_search(
        &self,
        view: &dyn View,
        query: &core_rows::memory::Query,
    ) -> Vec<core_rows::memory::Found> {
        self.inner.plain_search(view, query)
    }
    fn read_archived_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        self.inner.read_archived_row(view, key)
    }
    fn read_archived_document(
        &self,
        view: &dyn View,
        entity: core_rows::memory::EntityId,
    ) -> Option<String> {
        self.inner.read_archived_document(view, entity)
    }
    fn rows_written_from(&self, view: &dyn View, source: &RowKey) -> Vec<RowKey> {
        self.inner.rows_written_from(view, source)
    }
    fn read_at(
        &self,
        view: &dyn View,
        document: core_rows::document::DocumentId,
        at: Option<&core_rows::document::Version>,
    ) -> Option<core_rows::document::DocumentRead> {
        self.inner.read_at(view, document, at)
    }
    fn document_edited(
        &self,
        view: &dyn View,
        entity: core_rows::memory::EntityId,
    ) -> Option<(core_rows::scope::Moment, Id)> {
        self.inner.document_edited(view, entity)
    }
    fn cursor_offset(
        &self,
        view: &dyn View,
        document: core_rows::document::DocumentId,
        at: Option<&core_rows::document::Version>,
        cursor: &core_rows::document::TextCursor,
    ) -> Option<usize> {
        self.inner.cursor_offset(view, document, at, cursor)
    }
    fn layout_now(
        &self,
        view: &dyn View,
        kind: &core_rows::store::KindDecl,
        document: core_rows::document::DocumentId,
    ) -> Result<Option<core_rows::document::Version>, Refusal> {
        self.inner.layout_now(view, kind, document)
    }
    fn read_layout(
        &self,
        view: &dyn View,
        kind: &core_rows::store::KindDecl,
        document: core_rows::document::DocumentId,
        at: Option<&core_rows::document::Version>,
        text_at: Option<&core_rows::document::Version>,
    ) -> Result<core_rows::layout::LayoutRead, Refusal> {
        self.inner.read_layout(view, kind, document, at, text_at)
    }
    fn shipped_text(
        &self,
        which: core_rows::shipped::ShippedRef<'_>,
    ) -> Result<Option<core_rows::shipped::ShippedText>, Refusal> {
        self.inner.shipped_text(which)
    }
}

struct ReadOnlyFactCore<'a> {
    read: &'a ReadState,
    memory: ReadOnlyMemory<'a>,
    readers: Vec<crate::view::Reader>,
    run_sight: Option<crate::view::run_sight::RunSight>,
}

impl CoreCalls for ReadOnlyFactCore<'_> {
    fn call_verb(&self, _: &Name, _: &[u8]) -> core_pack_api::InnerCall {
        core_pack_api::InnerCall::Refused(Refusal::new(
            crate::words::READ_WROTE,
            "read-only selector forbids nested verb execution",
        ))
    }
    fn call_port(
        &self,
        _: &core_pack_api::PortCall,
        _: &[u8],
        _: Option<&core_pack_api::BoundEnvelope>,
    ) -> core_pack_api::PortAnswer {
        core_pack_api::PortAnswer::Refused(Refusal::new(
            crate::words::READ_WROTE,
            "read-only selector forbids port calls",
        ))
    }
    fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
        None
    }
    fn stage_blob(&self, _: &[u8]) -> Result<core_rows::store::BlobHash, Refusal> {
        Err(Refusal::new(
            crate::words::READ_WROTE,
            "read-only selector forbids staging blobs",
        ))
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &core_rows::store::BlobHash,
        _: core_rows::store::ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(
            crate::words::READ_WROTE,
            "read-only selector forbids reading blobs",
        ))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &self.memory
    }
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Ok(
            core_grant::owners(&self.read.folded.grant, &self.read.folded.people)
                .into_iter()
                .map(|p| p.0)
                .collect(),
        )
    }
    fn readers_cover_place(&self, place: &Place) -> bool {
        judge::effective_readers_cover_place_under_sight(
            &self.readers,
            &[],
            self.run_sight.as_ref(),
            place,
        )
    }
}

fn make_selector_view(
    read: &ReadState,
    body: BodyOf,
    actor: &ProvedActor,
    holders: &[Holder],
    readers: Vec<crate::view::Reader>,
    place: Place,
    active_cut: Option<&run_cut::ActiveCut>,
) -> NarrowedView {
    let mut it = readers.into_iter();
    let caller = it.next().unwrap_or_else(|| {
        crate::view::Reader::Value(ScopeValue::nothing(actor.holder().id, read.times.authority))
    });
    let others: Vec<_> = it.collect();
    let writer_actor = actor.holder();
    let class =
        match holder_person(&writer_actor).and_then(|person| read.folded.people.kind(&person)) {
            Some(core_people::PersonKind::Human) => core_rows::memory::WriterClass::Human,
            Some(core_people::PersonKind::Agent) => core_rows::memory::WriterClass::Agent,
            None => core_rows::memory::WriterClass::Outside,
        };
    let writer = Writer {
        id: writer_actor.id,
        class,
    };
    let judges: Vec<bool> = holders.iter().map(|h| h.kind != HolderKind::Pack).collect();
    let packs: Vec<bool> = holders.iter().map(|h| h.kind == HolderKind::Pack).collect();
    let view = NarrowedView::new(read, body.clone(), caller, others)
        .written_by(writer)
        .judging_writes_by(&judges)
        .with_packs_on_the_way(&packs);
    let view = if matches!(body, BodyOf::Pack(_)) {
        view.kept_rows_from(place)
    } else {
        view
    };
    run_cut::apply_sight(view, active_cut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::FromOuter;
    use crate::call::held::{FrozenActor, FrozenOrigin, HeldAct};
    use crate::call::waiting::{WaitingAct, waiting_key};
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::types::{CallId, HeldId, Ports};
    use core_base::fingerprint::Purpose;
    use core_checkin::AskId;
    use core_people::{KeyClass, Proved, Strength};
    use core_rows::scope::Moment;
    use core_rows::store::{Change, Draft, Stamp};
    use core_secret::Keystore;

    fn flight_for(gate: &Gate, verb: &Name, actor: ProvedActor) -> Flight {
        let row = gate.verbs.get(verb).expect("verb registered").clone();
        Flight {
            call: CallId::of(&[verb.as_str().as_bytes()]),
            row,
            origin: Origin::Host,
            actor,
            request: Id::of(Purpose::new("test.required_power"), &[b"req"]),
            input: ActInput::default().encode(),
            place: vault_place(),
            for_whom: None,
            resumed: None,
            hold: None,
            clear: Vec::new(),
            waited: None,
            notes: Vec::new(),
            from_outer: FromOuter::default(),
            heard: None,
            hooks_floor: None,
        }
    }

    #[test]
    fn direct_owner_paths_enforce_owner_grade() {
        let t0 = Times {
            recording: Moment(1_000),
            authority: Moment(1_000),
        };
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: t0,
        })
        .expect("rooted gate opens");
        let owner = gate.first_person().expect("first owner");
        let owner_key = gate.folded.people.keys_of(&owner)[0];
        let owner_holder = Holder::person(owner);

        // Build two Proved values for the same Owner: one at owner grade, one not.
        let at_grade = ProvedActor::Person(Proved {
            person: owner,
            kind: ProofKind::Key {
                key: owner_key,
                class: KeyClass::Device,
            },
            strength: Strength::Key,
            owner_grade: true,
        });
        let non_grade = ProvedActor::Person(Proved {
            person: owner,
            kind: ProofKind::Key {
                key: owner_key,
                class: KeyClass::Device,
            },
            strength: Strength::Key,
            owner_grade: false,
        });

        let read = gate.read_state(t0);
        let receipts_verb = crate::core_body::part_b::vault::RECEIPTS;
        let who_may_verb = crate::core_body::part_b::act_switch::WHO_MAY;
        let place = vault_place();
        let reach = Reach::At(place);
        let chain = judge::parent_chain_of(&read, &place).expect("chain");
        let role_table = judge::role_table_in_force(&read, &chain).expect("role table");
        let desc = read
            .folded
            .act_power_descriptor(&read.tables, &receipts_verb)
            .expect("vault.receipts has act power");

        // 1. direct_owner_basis requires owner_grade.
        let f_ok = flight_for(&gate, &who_may_verb, at_grade.clone());
        let f_no = flight_for(&gate, &who_may_verb, non_grade.clone());
        assert!(direct_owner_basis(&read, &f_ok, &[owner_holder]).is_direct_owner());
        assert_eq!(
            direct_owner_basis(&read, &f_no, &[owner_holder]),
            GrantBasis::None
        );

        // 2. eval_act_power requires owner_grade.
        let f_act_ok = flight_for(&gate, &receipts_verb, at_grade.clone());
        let f_act_no = flight_for(&gate, &receipts_verb, non_grade.clone());
        let p_ok = eval_act_power(
            &read,
            &f_act_ok,
            &desc,
            &[owner_holder],
            &place,
            &reach,
            &chain,
            &role_table,
            None,
            Vec::new(),
        )
        .expect("owner-grade key gets act power");
        assert!(p_ok.grant_basis.is_direct_owner());
        assert_eq!(
            p_ok.act_power_route,
            Some(ActPowerJudgedRoute::Direct {
                direct_owner_eligible: true
            })
        );
        let err = eval_act_power(
            &read,
            &f_act_no,
            &desc,
            &[owner_holder],
            &place,
            &reach,
            &chain,
            &role_table,
            None,
            Vec::new(),
        )
        .expect_err("non-owner-grade key must not receive direct Owner act power");
        assert_eq!(err.word, core_grant::words::MISSING_POWER);

        // 3. resumed_waiting_outer_basis requires owner_grade.
        let inner_decl = gate.verbs.get(&who_may_verb).unwrap().entry.decl.clone();
        let input_read = InputRead {
            place,
            audience: Vec::new(),
            money: None,
            args: Vec::new(),
            recipients: Vec::new(),
        };
        for (tag, actor, expect_owner) in [
            (b"wait-ok".as_slice(), at_grade, true),
            (b"wait-no".as_slice(), non_grade, false),
        ] {
            let inner_id = HeldId(Id::of(Purpose::new("test.required_power"), &[tag]));
            let waiting = WaitingAct {
                call: CallId::of(&[tag]),
                verb: receipts_verb.clone(),
                input: ActInput::default().encode(),
                place,
                at: place,
                actor: FrozenActor::freeze(&actor),
                for_whom: None,
                origin: FrozenOrigin::Host,
                request: Id::of(Purpose::new("test.required_power"), &[b"wreq", tag]),
                inner: inner_id,
                inner_dropped: None,
                handed: None,
                random: None,
            };
            let draft = Draft::of(
                waiting_key(&inner_id),
                crate::kinds::KIND_WAITING,
                place,
                &waiting,
            );
            let stamp = Stamp {
                who: owner.0,
                when: t0.recording,
                basis: Id::of(Purpose::new("test.required_power"), &[b"stamp", tag]),
                machine: gate.machine,
            };
            gate.writer
                .handle
                .apply(Change::from_batch(Batch::new().put(draft), &stamp))
                .expect("waiting row written");
            let read_w = gate.read_state(t0);
            let held = HeldAct {
                id: inner_id,
                call: CallId::of(&[b"inner", tag]),
                verb: who_may_verb.clone(),
                input: ActInput::default().encode(),
                place,
                actor: FrozenActor::freeze(&actor),
                for_whom: None,
                origin: FrozenOrigin::Host,
                request: Id::of(Purpose::new("test.required_power"), &[b"ireq", tag]),
                effect: Id::of(Purpose::new("test.required_power"), &[b"eff", tag]),
                ask: AskId(Id::of(Purpose::new("test.required_power"), &[b"ask", tag])),
                under: Vec::new(),
                reaches: Vec::new(),
                seq: read_w.snapshot.seq(),
            };
            let mut f_resumed = flight_for(&gate, &who_may_verb, actor);
            f_resumed.resumed = Some((held, inner_id.0));
            let (basis, _) =
                resumed_waiting_outer_basis(&read_w, &f_resumed, &inner_decl, &input_read, None)
                    .expect("waiting outer evaluated");
            assert_eq!(basis.is_direct_owner(), expect_owner);
        }
    }

    #[test]
    fn vault_wide_core_verbs_require_vault_reach_and_recompute_chain() {
        use crate::core_body::part_a::memory::OWNER_ACCESS;
        use crate::core_body::part_a::pack::AcceptNonWideningUpgradesArgs;
        use crate::core_body::part_b::checkin::ERASE_ENTRIES;
        use crate::core_body::part_b::grant::{GIVE, Give, RESUME};
        const HOSTED_GUESTS: Name = Name::new("grant.hosted_guests");
        const PACT_SCOPED: Name = Name::new("grant.pact_scoped");
        const PACT_DISCONNECT: Name = Name::new("grant.pact_disconnect");
        const PACT_RESIGN: Name = Name::new("grant.pact_resign");
        use crate::core_body::part_b::machine::{NameArgs, SET_NAME};
        use crate::core_body::part_b::people::{
            ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited, LET_BACK_IN, LetBackInArgs,
        };
        use crate::core_body::part_b::vault::RECEIPTS;
        use crate::types::CallReq;
        use core_decls::grant::{GrantKind, powers, roles};
        use core_pack::verbs::{ACCEPT_NON_WIDENING_UPGRADES, ACCEPT_UPGRADE};
        use core_pack_api::{Declaration, Version};
        use core_people::{PersonId, PersonKind};
        use core_project::{InForce, KIND_IN_FORCE, ProjectId, ProjectState, Seats, Slice};
        use core_rows::scope::Axis;

        let at = |ms: u64| Times {
            recording: Moment(ms),
            authority: Moment(ms),
        };
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("rooted gate opens");
        let owner = gate.first_person().expect("first owner");

        let owner_call = |gate: &mut Gate, tag: &str, verb: Name, args: Vec<u8>, ms: u64| {
            let call = CallId::of(&[tag.as_bytes()]);
            let t = at(ms);
            let presented = gate.present_signing_key(call, t).expect("owner key");
            match gate.call(
                CallReq {
                    call,
                    verb,
                    input: ActInput {
                        args,
                        ..ActInput::default()
                    }
                    .encode(),
                    presented,
                    for_whom: None,
                    place: vault_place(),
                },
                t,
            ) {
                CallAnswer::Done { output, receipt } => (output, receipt),
                other => panic!("{tag} expected Done, got {other:?}"),
            }
        };

        let invite_and_accept = |gate: &mut Gate, label: &str, base_ms: u64| -> PersonId {
            let (out, _) = owner_call(
                gate,
                &format!("invite-{label}"),
                INVITE,
                postcard::to_allocvec(&InviteArgs {
                    kind: PersonKind::Human,
                    label: label.into(),
                    lasts: 86_400_000,
                    by_link: false,
                    asks_account: false,
                })
                .unwrap(),
                base_ms,
            );
            let inv: Invited = postcard::from_bytes(&out).expect("invited");
            let _ = owner_call(
                gate,
                &format!("accept-{label}"),
                ACCEPT,
                postcard::to_allocvec(&InvitationArgs {
                    invitation: inv.invitation,
                })
                .unwrap(),
                base_ms + 1,
            );
            inv.person
        };

        let deputy = invite_and_accept(&mut gate, "Deputy", 1_010);
        let vault_deputy = invite_and_accept(&mut gate, "VaultDeputy", 1_015);
        let worker = invite_and_accept(&mut gate, "Worker", 1_020);
        let parent_deputy = invite_and_accept(&mut gate, "ParentDeputy", 1_025);

        let purpose = Purpose::new("test.required_power.vault_reach");
        let world_id = Id::of(purpose, &[b"world"]);
        let parent_proj = ProjectId(Id::of(purpose, &[b"parent-proj"]));
        let sub_proj = ProjectId(Id::of(purpose, &[b"sub-proj"]));
        let other_proj = ProjectId(Id::of(purpose, &[b"other-proj"]));

        let parent_place = Place {
            project: Axis::One(parent_proj.0),
            ..Place::whole_world(world_id)
        };
        let sub_place = Place {
            project: Axis::One(sub_proj.0),
            ..Place::whole_world(world_id)
        };
        let other_place = Place {
            project: Axis::One(other_proj.0),
            ..Place::whole_world(world_id)
        };

        let all_twelve = [
            RECEIPTS,
            OWNER_ACCESS,
            ERASE_ENTRIES,
            HOSTED_GUESTS,
            PACT_SCOPED,
            RESUME,
            SET_NAME,
            LET_BACK_IN,
            PACT_DISCONNECT,
            PACT_RESIGN,
            ACCEPT_UPGRADE,
            ACCEPT_NON_WIDENING_UPGRADES,
        ];
        let mut sub_powers = BTreeSet::new();
        let read0 = gate.read_state(at(1_035));
        for verb in &all_twelve {
            let decl = &gate.verbs.get(verb).expect("core verb").entry.decl;
            sub_powers.insert(decl.power.clone());
            let desc = read0
                .folded
                .act_power_descriptor(&read0.tables, verb)
                .expect("act power descriptor");
            sub_powers.insert(desc.branch_power().clone());
        }
        let receipts_power = read0
            .folded
            .act_power_descriptor(&read0.tables, &RECEIPTS)
            .unwrap()
            .branch_power()
            .clone();
        let set_name_power = read0
            .folded
            .act_power_descriptor(&read0.tables, &SET_NAME)
            .unwrap()
            .branch_power()
            .clone();
        let resume_decl_power = gate
            .verbs
            .get(&RESUME)
            .expect("core verb")
            .entry
            .decl
            .power
            .clone();
        let resume_branch_power = read0
            .folded
            .act_power_descriptor(&read0.tables, &RESUME)
            .expect("act power descriptor")
            .branch_power()
            .clone();
        let parent_deputy_powers = BTreeSet::from([resume_decl_power, resume_branch_power]);
        drop(read0);

        // Give Deputy every act power and ordinary power ONLY at `Reach::At(sub_place)`.
        let _ = owner_call(
            &mut gate,
            "give-deputy-sub",
            GIVE,
            postcard::to_allocvec(&Give::new(
                Holder::person(deputy),
                None,
                sub_powers,
                Reach::At(sub_place),
                GrantKind::Ordinary,
            ))
            .unwrap(),
            1_040,
        );
        // Give VaultDeputy vault-wide act power at `Reach::Vault` for positive control.
        let _ = owner_call(
            &mut gate,
            "give-vault-deputy",
            GIVE,
            postcard::to_allocvec(&Give::new(
                Holder::person(vault_deputy),
                None,
                BTreeSet::from([receipts_power, set_name_power]),
                Reach::Vault,
                GrantKind::Ordinary,
            ))
            .unwrap(),
            1_041,
        );
        // Give Worker one grant at `other_place` and one at `sub_place`.
        let _ = owner_call(
            &mut gate,
            "give-worker-other",
            GIVE,
            postcard::to_allocvec(&Give::new(
                Holder::person(worker),
                None,
                BTreeSet::from([powers::READ]),
                Reach::At(other_place),
                GrantKind::Ordinary,
            ))
            .unwrap(),
            1_042,
        );
        let _ = owner_call(
            &mut gate,
            "give-worker-sub",
            GIVE,
            postcard::to_allocvec(&Give::new(
                Holder::person(worker),
                None,
                BTreeSet::from([powers::READ]),
                Reach::At(sub_place),
                GrantKind::Ordinary,
            ))
            .unwrap(),
            1_043,
        );
        // Give ParentDeputy `grant.resume` powers ONLY at `Reach::At(parent_place)`.
        let _ = owner_call(
            &mut gate,
            "give-parent-deputy",
            GIVE,
            postcard::to_allocvec(&Give::new(
                Holder::person(parent_deputy),
                None,
                parent_deputy_powers,
                Reach::At(parent_place),
                GrantKind::Ordinary,
            ))
            .unwrap(),
            1_044,
        );
        // Give Worker a grant at `parent_place`.
        let _ = owner_call(
            &mut gate,
            "give-worker-parent",
            GIVE,
            postcard::to_allocvec(&Give::new(
                Holder::person(worker),
                None,
                BTreeSet::from([powers::READ]),
                Reach::At(parent_place),
                GrantKind::Ordinary,
            ))
            .unwrap(),
            1_045,
        );

        let worker_grants = gate.folded.grant.standing_of(&Holder::person(worker));
        let other_grant = worker_grants
            .iter()
            .find(|g| g.reach == Reach::At(other_place))
            .expect("worker other grant")
            .id;
        let same_grant = worker_grants
            .iter()
            .find(|g| g.reach == Reach::At(sub_place))
            .expect("worker sub grant")
            .id;
        let parent_grant = worker_grants
            .iter()
            .find(|g| g.reach == Reach::At(parent_place))
            .expect("worker parent grant")
            .id;

        // Install project link records after all `gate.call` setup commits so `parent_chain_of`
        // resolves real project hierarchies without mutating `gate.folded`.
        let empty_folded = core_project::revision::folded_digest(&BTreeSet::new());
        let mut proj_batch = Batch::new();
        for (proj, place, parents) in [
            (parent_proj, parent_place, Vec::new()),
            (sub_proj, sub_place, vec![parent_proj]),
            (other_proj, other_place, Vec::new()),
        ] {
            let row = InForce {
                project: proj,
                state: ProjectState::Started,
                head: None,
                seats: Seats {
                    lead: Some(owner),
                    board: Vec::new(),
                    members: vec![deputy, vault_deputy, parent_deputy, worker],
                    parents,
                },
                goal: None,
                home_room: Id::of(purpose, &[b"room", &proj.0.to_stored()]),
                place,
                slice: Slice::whole(),
                fork: None,
                folded: empty_folded,
                quarantined: Vec::new(),
                held_aside: Vec::new(),
            };
            proj_batch = proj_batch.put(Draft::of(
                core_project::read::in_force_key(proj),
                KIND_IN_FORCE,
                place,
                &row,
            ));
        }
        let stamp = Stamp {
            who: owner.0,
            when: Moment(1_046),
            basis: Id::of(purpose, &[b"proj-stamp"]),
            machine: gate.machine,
        };
        gate.writer
            .handle
            .apply(Change::from_batch(proj_batch, &stamp))
            .expect("project rows written");

        let deputy_actor = ProvedActor::Person(Proved {
            person: deputy,
            kind: ProofKind::OneMachine,
            strength: Strength::Key,
            owner_grade: false,
        });
        let vault_deputy_actor = ProvedActor::Person(Proved {
            person: vault_deputy,
            kind: ProofKind::OneMachine,
            strength: Strength::Key,
            owner_grade: false,
        });
        let parent_deputy_actor = ProvedActor::Person(Proved {
            person: parent_deputy,
            kind: ProofKind::OneMachine,
            strength: Strength::Key,
            owner_grade: false,
        });

        let judge_for_at = |gate: &Gate,
                            read: &ReadState,
                            actor: &ProvedActor,
                            input_place: Place,
                            verb: &Name,
                            args: Vec<u8>| {
            let decl = gate.verbs.get(verb).unwrap().entry.decl.clone();
            let frame_place =
                matches!(decl.place, core_pack_api::PlaceFrom::Input).then_some(input_place);
            let mut f = flight_for(gate, verb, actor.clone());
            f.place = input_place;
            f.input = ActInput {
                place: frame_place,
                args: args.clone(),
                ..ActInput::default()
            }
            .encode();
            let input_read = InputRead {
                place: input_place,
                audience: Vec::new(),
                money: None,
                args,
                recipients: Vec::new(),
            };
            judge_power_for_flight(gate, read, &f, &decl, &input_read, None)
        };
        let judge_for_at_sub =
            |gate: &Gate, read: &ReadState, actor: &ProvedActor, verb: &Name, args: Vec<u8>| {
                judge_for_at(gate, read, actor, sub_place, verb, args)
            };
        let judge_at_sub = |gate: &Gate, read: &ReadState, verb: &Name, args: Vec<u8>| {
            judge_for_at_sub(gate, read, &deputy_actor, verb, args)
        };

        let read = gate.read_state(at(1_050));

        // 1. OptionalActPower vault-wide verbs must fall back to `GrantBasis::None` (never
        //    authorizing vault-wide act power from a `Reach::At(sub_place)` grant).
        for (verb, args) in [
            (RECEIPTS, Vec::new()),
            (
                OWNER_ACCESS,
                postcard::to_allocvec(&Option::<RowKey>::None).unwrap(),
            ),
            (ERASE_ENTRIES, Vec::new()),
            (HOSTED_GUESTS, Vec::new()),
            (PACT_SCOPED, Vec::new()),
        ] {
            match judge_at_sub(&gate, &read, &verb, args) {
                JudgePowerOutcome::Power(p) => assert_eq!(
                    p.grant_basis,
                    GrantBasis::None,
                    "{verb} must not grant vault-wide act power at Reach::At(sub_place)"
                ),
                JudgePowerOutcome::Shortfall(sf) => {
                    panic!("{verb} expected masked fallback Power(None), got Shortfall({sf:?})")
                }
                JudgePowerOutcome::Refused(r) => {
                    panic!("{verb} expected masked fallback Power(None), got Refused({r:?})")
                }
            }
        }

        // 2. ActPower vault-wide verbs must fail with a shortfall requiring `Reach::Vault`.
        let sample_decl = Declaration::new(Name::new("sample"), Version::new(0, 1, 0)).encode();
        for (verb, args) in [
            (
                SET_NAME,
                postcard::to_allocvec(&NameArgs {
                    machine: core_machine::MachineId(gate.machine),
                    name: "renamed".into(),
                })
                .unwrap(),
            ),
            (
                LET_BACK_IN,
                postcard::to_allocvec(&LetBackInArgs {
                    person: worker,
                    role: roles::MEMBER,
                })
                .unwrap(),
            ),
            (PACT_DISCONNECT, Vec::new()),
            (PACT_RESIGN, Vec::new()),
            (ACCEPT_UPGRADE, sample_decl),
            (
                ACCEPT_NON_WIDENING_UPGRADES,
                postcard::to_allocvec(&AcceptNonWideningUpgradesArgs {
                    upgrades: Vec::new(),
                })
                .unwrap(),
            ),
        ] {
            match judge_at_sub(&gate, &read, &verb, args) {
                JudgePowerOutcome::Shortfall(sf) => assert_eq!(
                    sf.reach,
                    Reach::Vault,
                    "{verb} shortfall must require Reach::Vault"
                ),
                JudgePowerOutcome::Power(p) => panic!(
                    "{verb} expected Shortfall(Reach::Vault), got Power(basis={:?}, reach={:?})",
                    p.grant_basis, p.reach
                ),
                JudgePowerOutcome::Refused(r) => {
                    panic!("{verb} expected Shortfall(Reach::Vault), got Refused({r:?})")
                }
            }
        }

        // 3. `grant.resume` must resolve the target grant's exact reach AND recompute
        //    `effective_chain` instead of reusing `input.place` (`sub_place`)'s chain.
        match judge_at_sub(
            &gate,
            &read,
            &RESUME,
            postcard::to_allocvec(&other_grant).unwrap(),
        ) {
            JudgePowerOutcome::Shortfall(sf) => assert_eq!(
                sf.reach,
                Reach::At(other_place),
                "grant.resume on other_project grant must require Reach::At(other_place)"
            ),
            JudgePowerOutcome::Power(p) => panic!(
                "grant.resume on other_project grant expected Shortfall, got Power(reach={:?})",
                p.reach
            ),
            JudgePowerOutcome::Refused(r) => {
                panic!("grant.resume on other_project grant expected Shortfall, got Refused({r:?})")
            }
        }
        let unknown_grant = GrantId::of(&[b"no-such-grant"]);
        match judge_at_sub(
            &gate,
            &read,
            &RESUME,
            postcard::to_allocvec(&unknown_grant).unwrap(),
        ) {
            JudgePowerOutcome::Shortfall(sf) => assert_eq!(
                sf.reach,
                Reach::Vault,
                "grant.resume on unknown grant must default to Reach::Vault"
            ),
            JudgePowerOutcome::Power(p) => panic!(
                "grant.resume on unknown grant expected Shortfall, got Power(reach={:?})",
                p.reach
            ),
            JudgePowerOutcome::Refused(r) => {
                panic!("grant.resume on unknown grant expected Shortfall, got Refused({r:?})")
            }
        }
        // Control: resuming `same_grant` at `sub_place` still succeeds for Deputy.
        match judge_at_sub(
            &gate,
            &read,
            &RESUME,
            postcard::to_allocvec(&same_grant).unwrap(),
        ) {
            JudgePowerOutcome::Power(p) => {
                assert!(p.grant_basis.is_granted());
                assert_eq!(p.reach, Reach::At(sub_place));
            }
            JudgePowerOutcome::Shortfall(sf) => {
                panic!("grant.resume on sub_place grant expected Power, got Shortfall({sf:?})")
            }
            JudgePowerOutcome::Refused(r) => {
                panic!("grant.resume on sub_place grant expected Power, got Refused({r:?})")
            }
        }
        // 4. Positive control: granting vault-wide act power at `Reach::Vault` authorizes
        //    `vault.receipts` and `machine.set_name` even when invoked at `input.place = sub_place`,
        //    and recomputes `effective_chain` to `ParentChain::default()`.
        match judge_for_at_sub(&gate, &read, &vault_deputy_actor, &RECEIPTS, Vec::new()) {
            JudgePowerOutcome::Power(p) => {
                assert!(p.grant_basis.is_granted());
                assert_eq!(p.reach, Reach::Vault);
                assert_eq!(p.chain, ParentChain::default());
            }
            JudgePowerOutcome::Shortfall(sf) => panic!(
                "vault.receipts with Reach::Vault grant expected Power, got Shortfall({sf:?})"
            ),
            JudgePowerOutcome::Refused(r) => {
                panic!("vault.receipts with Reach::Vault grant expected Power, got Refused({r:?})")
            }
        }
        match judge_for_at_sub(
            &gate,
            &read,
            &vault_deputy_actor,
            &SET_NAME,
            postcard::to_allocvec(&NameArgs {
                machine: core_machine::MachineId(gate.machine),
                name: "renamed".into(),
            })
            .unwrap(),
        ) {
            JudgePowerOutcome::Power(p) => {
                assert!(p.grant_basis.is_granted());
                assert_eq!(p.reach, Reach::Vault);
                assert_eq!(p.chain, ParentChain::default());
            }
            JudgePowerOutcome::Shortfall(sf) => {
                panic!(
                    "machine.set_name with Reach::Vault grant expected Power, got Shortfall({sf:?})"
                )
            }
            JudgePowerOutcome::Refused(r) => {
                panic!(
                    "machine.set_name with Reach::Vault grant expected Power, got Refused({r:?})"
                )
            }
        }

        // 5. Cross-place `Reach::At(p)` (`p != input.place`) must recompute `effective_chain`
        //    for `p` instead of reusing `input.place`'s chain (`required_power.rs:182`).
        let sub_chain = judge::parent_chain_of(&read, &sub_place).expect("sub_place chain");
        let parent_chain =
            judge::parent_chain_of(&read, &parent_place).expect("parent_place chain");
        let other_chain = judge::parent_chain_of(&read, &other_place).expect("other_place chain");
        assert_ne!(
            sub_chain, parent_chain,
            "sub_place chain must include parent_proj and differ from parent_place chain"
        );
        assert_ne!(
            sub_chain, other_chain,
            "sub_place chain must differ from unrelated other_place chain"
        );

        // Negative security case: `parent_deputy` (granted `grant.resume` ONLY at `parent_place`)
        // invoking `grant.resume(other_grant)` with `input.place = sub_place` MUST get
        // `Shortfall(Reach::At(other_place))`, proving `effective_chain` did NOT reuse
        // `sub_place`'s parent chain containing `parent_place`.
        match judge_for_at(
            &gate,
            &read,
            &parent_deputy_actor,
            sub_place,
            &RESUME,
            postcard::to_allocvec(&other_grant).unwrap(),
        ) {
            JudgePowerOutcome::Shortfall(sf) => assert_eq!(
                sf.reach,
                Reach::At(other_place),
                "grant.resume(other_grant) by parent_deputy from sub_place must require Reach::At(other_place)"
            ),
            JudgePowerOutcome::Power(p) => panic!(
                "grant.resume(other_grant) by parent_deputy from sub_place expected Shortfall, got Power(reach={:?}, chain={:?})",
                p.reach, p.chain
            ),
            JudgePowerOutcome::Refused(r) => panic!(
                "grant.resume(other_grant) by parent_deputy from sub_place expected Shortfall, got Refused({r:?})"
            ),
        }

        // Positive cross-place recomputation case (sub -> parent): `parent_deputy` invoking
        // `grant.resume(parent_grant)` with `input.place = sub_place` succeeds with
        // `parent_place`'s recomputed chain, differing from `sub_place`'s chain.
        match judge_for_at(
            &gate,
            &read,
            &parent_deputy_actor,
            sub_place,
            &RESUME,
            postcard::to_allocvec(&parent_grant).unwrap(),
        ) {
            JudgePowerOutcome::Power(p) => {
                assert!(p.grant_basis.is_granted());
                assert_eq!(p.reach, Reach::At(parent_place));
                assert_eq!(p.chain, parent_chain);
                assert_ne!(p.chain, sub_chain);
            }
            JudgePowerOutcome::Shortfall(sf) => panic!(
                "grant.resume(parent_grant) by parent_deputy from sub_place expected Power, got Shortfall({sf:?})"
            ),
            JudgePowerOutcome::Refused(r) => panic!(
                "grant.resume(parent_grant) by parent_deputy from sub_place expected Power, got Refused({r:?})"
            ),
        }

        // Positive cross-place recomputation case (other -> sub): `parent_deputy` invoking
        // `grant.resume(same_grant)` (at `sub_place`) with `input.place = other_place` succeeds
        // with `sub_place`'s recomputed chain, proving `parent_place` inheritance is resolved from
        // `sub_place`'s chain rather than `other_place`'s empty chain.
        match judge_for_at(
            &gate,
            &read,
            &parent_deputy_actor,
            other_place,
            &RESUME,
            postcard::to_allocvec(&same_grant).unwrap(),
        ) {
            JudgePowerOutcome::Power(p) => {
                assert!(p.grant_basis.is_granted());
                assert_eq!(p.reach, Reach::At(sub_place));
                assert_eq!(p.chain, sub_chain);
                assert_ne!(p.chain, other_chain);
            }
            JudgePowerOutcome::Shortfall(sf) => panic!(
                "grant.resume(same_grant) by parent_deputy from other_place expected Power, got Shortfall({sf:?})"
            ),
            JudgePowerOutcome::Refused(r) => panic!(
                "grant.resume(same_grant) by parent_deputy from other_place expected Power, got Refused({r:?})"
            ),
        }
    }
}
