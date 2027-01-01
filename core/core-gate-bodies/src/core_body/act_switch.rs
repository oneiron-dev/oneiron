//! Place-aware effective act-power inspection (`grant.who_may`) and single desired-state switch
//! (`grant.set_power`) over Grant's unified `Folded::act_power_at` judgement and `RolePowerChange`.
//!
//! `grant.who_may` reads the effective frame place from one snapshot through the active catalogue
//! (never every linked pack), separates ordinary eligibility from the risky act power and its
//! independent effect checks, lists effective role memberships even when empty, and shows all
//! current authorizing Grant reasons without exposing Settings, former keys, raw target data, or
//! secrets.
//!
//! `grant.set_power` dispatches one atomic desired-state change to Grant's own operations
//! (`RolePowerChange`, `Give`, `TakeBack`, `Narrow`) without writing any Setting row or sweeping up
//! waiting work, returning resulting source(s) or any still-effective reasons for the target.

use super::super::pause_after_in_force;
use super::{args, effects, grant, output, person_of, read, write};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb, ReadState, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{classes, effects as guarded};
use core_decls::grant::{
    GrantId, GrantKind, Holder, HolderKind, Reach, pack_holder, powers, roles,
};
use core_decls::setting::{Loss, Value};
use core_gate_read::fold::{FoldOutcome, fold_run};
use core_gate_read::folded::Folded;
use core_grant::fold::{Give, Narrow, TakeBack, act_kinds, payload};
use core_grant::judge::{is_owner, is_owner_grant, setting_key_power};
use core_grant::{
    ActPowerContext, ActPowerDescriptor, ActPowerJudgement, ActPowerQuery, ActPowerRoute,
    ActPowerSource, AgentReach, Giver, GrantPart, GrantState, HolderPerson, ReachRule,
    RoleCellEffective, RolePowerCell, RolePowerChange, RoleTable, Verdict,
};
use core_machine::MachineId;
use core_pack::Tables;
use core_pack_api::{Access, ActContext, Undo};
use core_people::PersonId;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Batch, View};
use core_scope::ParentChain;
use core_vault::{ActId, SignedAct};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const WHO_MAY: Name = Name::new("grant.who_may");
pub const SET_POWER: Name = Name::new("grant.set_power");

/// Input of `grant.who_may`: inspects the effective frame place (`ActContext::place`), optionally
/// narrowed to one active registered verb (otherwise all active risky acts).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhoMayArgs {
    pub verb: Option<Name>,
}

/// Beneficiary (or translated vault-wide source) targeted by `grant.set_power`.
/// A Project is a place (`Reach::At(P)`), never a holder or target.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SwitchTarget {
    /// Whole role on the Grant side of the role table (never `Owner`, which is structural).
    Role(Name),
    /// One concrete holder (person, machine, or active pack).
    Holder(Holder),
    /// One translated vault-wide legacy opening source (revocable off only).
    MigratedVault(GrantId),
}

/// Revocable source reference observed from `grant.who_may` or `grant.set_power`, passed in
/// `SetPowerArgs::observed` when removing so stale writes fail closed.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SourceRef {
    /// One role-power cell `(role, reach)` and its canonical observed causal heads
    /// (empty for an unedited shipped default).
    Role {
        role: Name,
        reach: Reach,
        observed_heads: Vec<ActId>,
    },
    /// One concrete Grant id (explicit act power, compound Grant, personal Always, or
    /// translated vault-wide legacy opening Grant).
    Grant(GrantId),
}

/// Switch coordinates for revoking one source through `grant.set_power`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SwitchAction {
    pub target: SwitchTarget,
    pub reach: Reach,
    pub source_ref: SourceRef,
}

/// Independent effect checks declared on the verb, separate from Grant power eligibility
/// (read from the active declaration without running any candidate body).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectChecks {
    /// Check-in act class for write verbs (`None` for read verbs).
    pub class: Option<Name>,
    /// Guarded effects declared on the verb (evaluated independently by Check-in).
    pub guarded_effects: Vec<Name>,
}

/// Effective membership of one non-Owner role in an act power at the queried place,
/// present even when the role currently has zero members.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolePowerMembership {
    pub role: Name,
    pub reach: Reach,
    pub giver: Giver,
    pub from_default: bool,
    pub switch: SwitchAction,
}

/// One current authorizing Grant reason for a holder's effective act power.
/// Ordered: `Owner`, `Role`, `Named`. Carries no Setting key, former key, raw target data, or secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerReason {
    /// Structural Owner Grant (non-revocable through the power switch).
    Owner { grant: GrantId },
    /// Role-level act power paired with the holder's standing role membership Grant.
    Role {
        role: Name,
        membership_grant: GrantId,
        role_reach: Reach,
        giver: Giver,
        from_default: bool,
        switch: SwitchAction,
    },
    /// Named Grant giving the exact act power (direct, migrated personal Always, or migrated vault-wide).
    Named {
        grant: GrantId,
        giver: Giver,
        reach: Reach,
        migrated: bool,
        vault_wide_migrated: bool,
        switch: SwitchAction,
    },
}

/// One eligible holder with all current reasons for an act power at the queried place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HolderStanding {
    pub holder: Holder,
    /// Separate from the risky act power: true when `holder` also holds the verb's ordinary power
    /// here without proposal-only, expiry, or pause limits.
    pub ordinary_eligible: bool,
    /// All current authorizing reasons for the act power (Owner, Role, Named), canonically ordered.
    pub reasons: Vec<PowerReason>,
}

/// Effective authority report for one active registered verb at the queried place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActWhoMay {
    pub verb: Name,
    pub power: Name,
    pub ordinary_power: Name,
    pub risky: bool,
    pub loss: Option<Loss>,
    pub effect_checks: EffectChecks,
    /// Effective role memberships of `power` here (sorted by role name), even when empty.
    pub roles: Vec<RolePowerMembership>,
    /// Eligible holders with all current reasons (sorted by stable `Holder`).
    pub holders: Vec<HolderStanding>,
}

/// Output of `grant.who_may`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhoMayAnswer {
    /// Effective frame place at which the read was evaluated.
    pub place: Place,
    /// Effective switch reach for this place (`Reach::Vault` at the vault place, `Reach::At(P)` at a Project).
    pub scope: Reach,
    /// Active registered acts inspected, ordered by `verb`.
    pub acts: Vec<ActWhoMay>,
}

/// Desired state for `grant.set_power`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DesiredPower {
    On,
    Off,
}

/// Input of `grant.set_power`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetPowerArgs {
    pub verb: Name,
    pub target: SwitchTarget,
    pub reach: Reach,
    pub desired: DesiredPower,
    /// Observed source reference(s) when removing (`DesiredPower::Off`), or optional concurrency guard on `On`.
    #[serde(default)]
    pub observed: Vec<SourceRef>,
}

/// Output of `grant.set_power`: reports whether a Grant change occurred, the resulting role
/// membership (for role targets), and all still-effective reasons for the target at `reach`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetPowerAnswer {
    pub verb: Name,
    pub power: Name,
    pub target: SwitchTarget,
    pub reach: Reach,
    pub desired: DesiredPower,
    /// True when this call emitted a Grant change; false on an idempotent repeat.
    pub changed: bool,
    /// Resulting role membership at `reach` when `target` is `SwitchTarget::Role`, if still active.
    pub role_membership: Option<RolePowerMembership>,
    /// Resulting current authorizing reason(s) for `target` at `reach` after the switch
    /// (for `Holder`: all still-effective reasons so partial removal never suggests all access ended).
    pub resulting_reasons: Vec<PowerReason>,
    /// True when the target still effectively holds `power` at `reach` after the switch.
    pub effective: bool,
}

grant_group!(
    [
        CoreVerb {
            decl: read(
                WHO_MAY,
                "grant.who_may_args",
                "grant.who_may_answer",
                powers::READ,
            ),
            run: who_may,
        },
        CoreVerb {
            decl: write(
                SET_POWER,
                "grant.set_power_args",
                "grant.set_power_answer",
                classes::WIDEN_OTHERS_GRANT,
                Undo::ByVerb { verb: SET_POWER },
                &[effects::GRANTS, guarded::WORLD_WIDENING],
                &[Loss::SecretLeaving],
                powers::GIVE,
            ),
            run: set_power,
        },
    ],
    [
        "grant.who_may_args" => WhoMayArgs,
        "grant.who_may_answer" => WhoMayAnswer,
        "grant.set_power_args" => SetPowerArgs,
        "grant.set_power_answer" => SetPowerAnswer,
    ]
);

/// Project parent chain for `place` under normal Project containment (reused by tests and callers).
pub fn parent_chain_at(view: &dyn View, place: &Place) -> Result<ParentChain, Refusal> {
    crate::core_body::chain_at(view, place)
}

fn who_may(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: WhoMayArgs = args(&WHO_MAY, input)?;
    let chain = crate::core_body::chain_at(view, &cx.place)?;
    let descriptors = selected_descriptors(facts, a.verb.as_ref())?;
    let answer = build_who_may_answer(cx, view, facts, &chain, &descriptors);
    Ok(CoreAnswer {
        output: output(&answer),
        batch: Batch::new(),
        acts: Vec::new(),
    })
}

fn descriptor(facts: &CoreFacts<'_>, verb: &Name) -> Result<ActPowerDescriptor, Refusal> {
    facts.act_power_descriptor(verb).ok_or_else(|| {
        Refusal::new(
            core_grant::words::MISSING_POWER,
            format!("{verb} is not an active registered act power"),
        )
    })
}

fn selected_descriptors(
    facts: &CoreFacts<'_>,
    verb: Option<&Name>,
) -> Result<Vec<ActPowerDescriptor>, Refusal> {
    if let Some(verb) = verb {
        return Ok(vec![descriptor(facts, verb)?]);
    }
    let mut all: Vec<ActPowerDescriptor> = facts
        .active_act_power_descriptors()
        .filter(ActPowerDescriptor::is_risky)
        .collect();
    all.sort_by(|a, b| a.verb().cmp(b.verb()));
    all.dedup_by(|a, b| a.verb() == b.verb());
    Ok(all)
}

fn build_who_may_answer(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    chain: &ParentChain,
    descriptors: &[ActPowerDescriptor],
) -> WhoMayAnswer {
    let full_owner_view = sees_every_holder(cx, view, facts);
    let read_reach =
        (!full_owner_view).then(|| crate::core_body::within_reach(cx, view, facts, powers::READ));
    let candidates = candidate_holders(facts.folded, full_owner_view, cx, facts);
    let presets = active_role_presets(facts.folded, facts.tables);
    let presets_ref = (!presets.is_empty()).then_some(&presets);
    let pause_after = pause_after_in_force(view, facts.tables, chain);
    let last_use = |id: &GrantId| core_grant::access::last_use_of(view, id);
    let query_reach = Reach::At(cx.place);
    let nested_or_delegated = cx.actor != cx.for_whom || facts.called_by.is_some();

    let mut acts = Vec::with_capacity(descriptors.len());
    for desc in descriptors {
        let mut roles = if full_owner_view {
            effective_role_memberships(facts.folded, desc, &query_reach, chain)
        } else if nested_or_delegated {
            Vec::new()
        } else {
            effective_role_memberships(facts.folded, desc, &query_reach, chain)
                .into_iter()
                .filter(|m| {
                    read_reach
                        .as_ref()
                        .is_some_and(|r| r.covers_reach(&m.reach))
                })
                .collect()
        };
        roles.sort_by(|a, b| a.role.cmp(&b.role).then_with(|| a.reach.cmp(&b.reach)));

        let mut holders = Vec::new();
        for &holder in &candidates {
            let reasons = holder_reasons_at(
                facts.folded,
                &facts.tables.keys,
                desc,
                holder,
                &query_reach,
                chain,
                facts.machine,
                facts.times,
                &pause_after,
                &last_use,
                presets_ref,
            );
            if reasons.is_empty() {
                continue;
            }
            let ordinary_eligible = is_ordinary_eligible(
                facts.folded,
                &facts.tables.keys,
                desc,
                &holder,
                &query_reach,
                chain,
                facts.times,
                &pause_after,
                &last_use,
                presets_ref,
            );
            holders.push(HolderStanding {
                holder,
                ordinary_eligible,
                reasons,
            });
        }
        holders.sort_by_key(|h| h.holder);

        acts.push(ActWhoMay {
            verb: desc.verb().clone(),
            power: desc.branch_power().clone(),
            ordinary_power: desc.ordinary_power().clone(),
            risky: desc.is_risky(),
            loss: desc.loss(),
            effect_checks: effect_checks_of(facts.tables, desc.verb()),
            roles,
            holders,
        });
    }
    acts.sort_by(|a, b| a.verb.cmp(&b.verb));

    WhoMayAnswer {
        place: cx.place,
        scope: switch_scope_of(&cx.place),
        acts,
    }
}

fn switch_scope_of(place: &Place) -> Reach {
    if *place == super::vault_place() {
        Reach::Vault
    } else if let Axis::One(project) = place.project {
        Reach::At(Place {
            project: Axis::One(project),
            ..Place::whole_world(place.world)
        })
    } else {
        Reach::At(*place)
    }
}

/// True when the caller sees every holder of every act power, not only its own reasons: a direct call for oneself by
/// an Owner acting directly, or by anyone who holds `grant.give` over the whole vault (who may give a power may see who
/// holds it). An Owner gives `grant.give` like any other power; the Admin and Deputy roles hold it by default.
fn sees_every_holder(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>) -> bool {
    if cx.actor != cx.for_whom || facts.called_by.is_some() {
        return false;
    }
    let direct_owner = facts.grant_basis().is_direct_owner()
        && cx
            .actor
            .as_person()
            .is_some_and(|p| is_owner(p, &facts.folded.grant, &facts.folded.people));
    direct_owner || super::super::caller_holds_power(cx, view, facts, &powers::GIVE, &Reach::Vault)
}

fn candidate_holders(
    folded: &Folded,
    full_owner_view: bool,
    cx: &ActContext,
    facts: &CoreFacts<'_>,
) -> Vec<Holder> {
    if !full_owner_view {
        return if cx.actor == cx.for_whom && facts.called_by.is_none() {
            vec![cx.actor]
        } else {
            Vec::new()
        };
    }
    let mut set: BTreeSet<Holder> = folded
        .people
        .everyone_in()
        .into_iter()
        .map(Holder::person)
        .collect();
    let active_packs: BTreeSet<Holder> = folded
        .active_in_force_pins()
        .keys()
        .map(pack_holder)
        .collect();
    for (g, state) in folded.grant.all() {
        if state != GrantState::Standing {
            continue;
        }
        match g.holder.kind {
            HolderKind::Person => {}
            HolderKind::Machine => {
                if folded.machine.is_in(&MachineId(g.holder.id)) {
                    set.insert(g.holder);
                }
            }
            HolderKind::Pack => {
                if active_packs.contains(&g.holder) {
                    set.insert(g.holder);
                }
            }
        }
    }
    set.into_iter().collect()
}

fn active_role_presets(folded: &Folded, tables: &Tables) -> BTreeMap<Name, BTreeSet<Name>> {
    let active_pins = folded.active_in_force_pins();
    let active_owner = |owner: &Name| {
        if active_pins.is_empty() {
            *owner == core_pack::CORE
        } else {
            active_pins.contains_key(owner)
        }
    };
    tables
        .role_presets
        .iter()
        .map(|(role, powers)| {
            let filtered: BTreeSet<Name> = powers
                .iter()
                .filter(|p| {
                    tables
                        .verbs
                        .iter()
                        .any(|d| active_owner(&d.owner) && d.what.decl.power == **p)
                })
                .cloned()
                .collect();
            (role.clone(), filtered)
        })
        .filter(|(_, ps)| !ps.is_empty())
        .collect()
}

fn effect_checks_of(tables: &Tables, verb: &Name) -> EffectChecks {
    let Some(entry) = tables.verbs.get(verb) else {
        return EffectChecks {
            class: None,
            guarded_effects: Vec::new(),
        };
    };
    let class = match &entry.decl.access {
        Access::Write { class, .. } => Some(class.clone()),
        Access::Read => None,
    };
    let mut guarded_effects: Vec<Name> = entry
        .decl
        .effects
        .iter()
        .filter(|e| tables.effects.get(e).is_some_and(|decl| decl.guarded))
        .cloned()
        .collect();
    guarded_effects.sort();
    guarded_effects.dedup();
    EffectChecks {
        class,
        guarded_effects,
    }
}

fn base_role_table(folded: &Folded) -> Result<&RoleTable, Refusal> {
    if let Some(t) = folded.grant.effective_role_table() {
        return Ok(t);
    }
    folded.role_table().map_err(Clone::clone)
}

fn role_membership_at(
    folded: &Folded,
    desc: &ActPowerDescriptor,
    role: &Name,
    reach: &Reach,
    chain: &ParentChain,
) -> Option<RolePowerMembership> {
    let table = base_role_table(folded).ok()?;
    let Ok(Some(RoleCellEffective::On {
        role_reach,
        from_default,
        giver,
        ..
    })) = folded.grant.role_power_state(
        role,
        desc.branch_power(),
        reach,
        chain,
        Ok(table),
        desc.role_defaults(),
        None,
    )
    else {
        return None;
    };
    let observed_heads = RolePowerCell::new(role.clone(), desc.branch_power().clone(), role_reach)
        .map(|cell| folded.grant.role_power_heads(&cell, None))
        .unwrap_or_default();
    Some(RolePowerMembership {
        role: role.clone(),
        reach: role_reach,
        giver,
        from_default,
        switch: SwitchAction {
            target: SwitchTarget::Role(role.clone()),
            reach: role_reach,
            source_ref: SourceRef::Role {
                role: role.clone(),
                reach: role_reach,
                observed_heads,
            },
        },
    })
}

fn effective_role_memberships(
    folded: &Folded,
    desc: &ActPowerDescriptor,
    reach: &Reach,
    chain: &ParentChain,
) -> Vec<RolePowerMembership> {
    let Ok(table) = base_role_table(folded) else {
        return Vec::new();
    };
    let mut out: Vec<RolePowerMembership> = table
        .roles()
        .filter(|r| **r != roles::OWNER)
        .filter_map(|role| role_membership_at(folded, desc, role, reach, chain))
        .collect();
    out.sort_by(|a, b| a.role.cmp(&b.role).then_with(|| a.reach.cmp(&b.reach)));
    out
}

#[allow(clippy::too_many_arguments)]
fn holder_reasons_at(
    folded: &Folded,
    keys: &core_setting::KeyTable,
    desc: &ActPowerDescriptor,
    holder: Holder,
    reach: &Reach,
    chain: &ParentChain,
    machine: Id,
    times: Times,
    pause_after: &Value,
    last_use_of: &dyn Fn(&GrantId) -> Option<Moment>,
    role_presets: Option<&BTreeMap<Name, BTreeSet<Name>>>,
) -> Vec<PowerReason> {
    let machine_reach = match holder.as_person() {
        Some(p) => match core_machine::agent_reach(
            &folded.machine,
            &folded.people,
            &folded.rooting(),
            core_machine::agent_reach_default(&folded.setting),
            &p,
            Some(MachineId(machine)),
        ) {
            core_machine::AgentReach::Acts => AgentReach::Acts,
            core_machine::AgentReach::Proposes => AgentReach::Proposes,
        },
        None => AgentReach::Acts,
    };
    holder_reasons_with_machine_reach(
        folded,
        keys,
        desc,
        holder,
        reach,
        chain,
        machine_reach,
        times,
        pause_after,
        last_use_of,
        role_presets,
    )
}

#[allow(clippy::too_many_arguments)]
fn holder_reasons_with_machine_reach(
    folded: &Folded,
    keys: &core_setting::KeyTable,
    desc: &ActPowerDescriptor,
    holder: Holder,
    reach: &Reach,
    chain: &ParentChain,
    machine_reach: AgentReach,
    times: Times,
    pause_after: &Value,
    last_use_of: &dyn Fn(&GrantId) -> Option<Moment>,
    role_presets: Option<&BTreeMap<Name, BTreeSet<Name>>>,
) -> Vec<PowerReason> {
    let run_query = |direct_owner_eligible: bool| {
        let query = ActPowerQuery {
            descriptor: desc,
            holder,
            reach,
            chain,
            route: ActPowerRoute::Direct {
                direct_owner_eligible,
                machine_reach,
                run_grants: None,
            },
            context: ActPowerContext::Live {
                authority_now: times.authority,
                recording_now: times.recording,
                pause_after,
                last_use_of,
            },
            role_presets,
        };
        core_gate_read::judge::judge_act_power_with_max_hops_folded(folded, keys, chain, &query)
    };

    let ActPowerJudgement::Allowed(primary) = run_query(true) else {
        return Vec::new();
    };
    if primary.proposal_only {
        return Vec::new();
    }
    let has_owner = primary
        .sources
        .iter()
        .any(|s| matches!(s, ActPowerSource::Owner { .. }));
    let mut reasons = Vec::new();
    for src in primary.sources {
        if let Some(reason) = source_to_reason(folded, desc, holder, src) {
            reasons.push(reason);
        }
    }
    if has_owner
        && let ActPowerJudgement::Allowed(extra) = run_query(false)
        && !extra.proposal_only
    {
        for src in extra.sources {
            if let Some(reason) = source_to_reason(folded, desc, holder, src) {
                reasons.push(reason);
            }
        }
    }
    sort_and_dedup_reasons(&mut reasons);
    reasons
}

fn source_to_reason(
    folded: &Folded,
    desc: &ActPowerDescriptor,
    holder: Holder,
    source: ActPowerSource,
) -> Option<PowerReason> {
    match source {
        ActPowerSource::Owner { grant } => Some(PowerReason::Owner { grant }),
        ActPowerSource::Role {
            role,
            membership_grant,
            role_reach,
            from_default,
            giver,
            ..
        } => {
            let observed_heads =
                RolePowerCell::new(role.clone(), desc.branch_power().clone(), role_reach)
                    .map(|cell| folded.grant.role_power_heads(&cell, None))
                    .unwrap_or_default();
            Some(PowerReason::Role {
                role: role.clone(),
                membership_grant,
                role_reach,
                giver,
                from_default,
                switch: SwitchAction {
                    target: SwitchTarget::Role(role.clone()),
                    reach: role_reach,
                    source_ref: SourceRef::Role {
                        role,
                        reach: role_reach,
                        observed_heads,
                    },
                },
            })
        }
        ActPowerSource::Explicit {
            grant,
            giver,
            reach,
            translated_from,
            proposal_only,
            ..
        } => {
            if proposal_only {
                return None;
            }
            Some(PowerReason::Named {
                grant,
                giver,
                reach,
                migrated: translated_from.is_some(),
                vault_wide_migrated: false,
                switch: SwitchAction {
                    target: SwitchTarget::Holder(holder),
                    reach,
                    source_ref: SourceRef::Grant(grant),
                },
            })
        }
        ActPowerSource::LegacyVaultOpening {
            grant,
            giver,
            reach,
            ..
        } => Some(PowerReason::Named {
            grant,
            giver,
            reach,
            migrated: true,
            vault_wide_migrated: true,
            switch: SwitchAction {
                target: SwitchTarget::MigratedVault(grant),
                reach: Reach::Vault,
                source_ref: SourceRef::Grant(grant),
            },
        }),
    }
}

fn reason_sort_key(reason: &PowerReason) -> (u8, &str, Id, Reach) {
    match reason {
        PowerReason::Owner { grant } => (0, "", grant.0, Reach::Vault),
        PowerReason::Role {
            role,
            membership_grant,
            role_reach,
            ..
        } => (1, role.as_str(), membership_grant.0, *role_reach),
        PowerReason::Named { grant, reach, .. } => (2, "", grant.0, *reach),
    }
}

fn sort_and_dedup_reasons(reasons: &mut Vec<PowerReason>) {
    reasons.sort_by(|a, b| reason_sort_key(a).cmp(&reason_sort_key(b)));
    reasons.dedup();
}

#[allow(clippy::too_many_arguments)]
fn is_ordinary_eligible(
    folded: &Folded,
    keys: &core_setting::KeyTable,
    desc: &ActPowerDescriptor,
    holder: &Holder,
    reach: &Reach,
    chain: &ParentChain,
    times: Times,
    pause_after: &Value,
    last_use_of: &dyn Fn(&GrantId) -> Option<Moment>,
    role_presets: Option<&BTreeMap<Name, BTreeSet<Name>>>,
) -> bool {
    if let Some(p) = holder.as_person() {
        if !folded.people.is_in(&p) {
            return false;
        }
        if is_owner(p, &folded.grant, &folded.people) {
            return true;
        }
    }
    let table_owned = effective_ordinary_table(folded, role_presets);
    let Some(t) = table_owned.as_ref() else {
        return false;
    };
    let ordinary = desc.ordinary_power();
    if let Verdict::Yes(allowed) = core_gate_read::judge::judge_with_table_max_hops_folded(
        folded,
        keys,
        holder,
        ordinary,
        reach,
        Ok(t),
        chain,
        times.authority,
    ) {
        let clean = allowed.under.iter().all(|u| match u.basis {
            core_grant::Basis::Owner(_)
            | core_grant::Basis::Itself
            | core_grant::Basis::OwnData(_) => true,
            core_grant::Basis::Grant(id) => folded.grant.grant(&id).is_some_and(|(g, _)| {
                !g.kind.is_proposal()
                    && core_grant::access::paused(
                        g,
                        last_use_of(&id),
                        pause_after,
                        &folded.people,
                        times.recording,
                    )
                    .is_ok()
            }),
        });
        if clean {
            return true;
        }
    }
    folded.grant.standing_of(holder).into_iter().any(|g| {
        if g.kind.is_proposal()
            || g.kind.ends().is_some_and(|e| times.authority >= e)
            || !g.reach.reaches(reach, chain)
            || g.narrowings
                .iter()
                .any(|n| n.removes.contains(ordinary) && n.at.reaches(reach, chain))
            || core_grant::access::paused(
                g,
                last_use_of(&g.id),
                pause_after,
                &folded.people,
                times.recording,
            )
            .is_err()
        {
            return false;
        }
        let named = g.powers.contains(ordinary)
            || g.role
                .as_ref()
                .and_then(|r| t.powers_of(r))
                .is_some_and(|ps| ps.contains(ordinary));
        if !named {
            return false;
        }
        if !g.kind.is_delegate() {
            return true;
        }
        let max_hops = folded.max_hops_in_force(keys, chain);
        let mut hops = 0usize;
        let mut cur = g;
        let mut visited = BTreeSet::new();
        while cur.kind.is_delegate() {
            hops += 1;
            if hops > max_hops || !visited.insert(cur.id) {
                return false;
            }
            let Some(pid) = cur.parent else {
                return false;
            };
            let Some((parent, state)) = folded.grant.grant(&pid) else {
                return false;
            };
            if state != GrantState::Standing {
                return false;
            }
            cur = parent;
        }
        g.parent
            .and_then(|pid| folded.grant.grant(&pid))
            .is_some_and(|(parent, state)| {
                state == GrantState::Standing
                    && matches!(
                        core_gate_read::judge::judge_with_table_max_hops_folded(
                            folded,
                            keys,
                            &parent.holder,
                            ordinary,
                            reach,
                            Ok(t),
                            chain,
                            times.authority,
                        ),
                        Verdict::Yes(_)
                    )
            })
    })
}

fn effective_ordinary_table(
    folded: &Folded,
    role_presets: Option<&BTreeMap<Name, BTreeSet<Name>>>,
) -> Option<RoleTable> {
    let base = base_role_table(folded).ok()?;
    let mut table = base.clone();
    table.strip_act_powers();
    if let Some(presets) = role_presets {
        let filtered: BTreeMap<Name, BTreeSet<Name>> = presets
            .iter()
            .map(|(r, ps)| {
                (
                    r.clone(),
                    ps.iter()
                        .filter(|p| core_grant::verb_of_act_power(p).is_none())
                        .cloned()
                        .collect(),
                )
            })
            .collect();
        table = table.with_presets(&filtered);
    }
    Some(table)
}

enum PlannedMove {
    NoOp,
    Acts(Vec<(Name, Vec<u8>, Reach)>),
}

fn set_power(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: SetPowerArgs = args(&SET_POWER, input)?;
    let by = person_of(cx)?;
    let desc = descriptor(facts, &a.verb)?;
    set_power_for_descriptor(cx, view, facts, by, &desc, &a)
}

fn set_power_for_descriptor(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    by: PersonId,
    desc: &ActPowerDescriptor,
    a: &SetPowerArgs,
) -> Result<CoreAnswer, Refusal> {
    let chain = validate_switch_reach(view, &a.target, &a.reach)?;
    let planned = plan_set_power(cx, view, facts, by, desc, a, &chain)?;
    let (next, newly_given, batch, acts) = match planned {
        PlannedMove::NoOp => (None, BTreeSet::new(), Batch::new(), Vec::new()),
        PlannedMove::Acts(steps) => {
            let (grant, newly_given, rows) = simulate_and_apply_acts(cx, view, facts, by, &steps)?;
            let (batch, acts) = if facts.folded.rooted {
                let mut drafts = Vec::with_capacity(steps.len());
                for (kind, bytes, reach) in steps {
                    let part = grant::grant_act(cx, view, facts, kind, bytes, &reach)?;
                    drafts.extend(part.acts);
                }
                (Batch::new(), drafts)
            } else {
                (rows, Vec::new())
            };
            let mut next = facts.folded.clone();
            next.grant = grant.into();
            (Some(next), newly_given, batch, acts)
        }
    };
    let answer = build_set_power_answer(
        next.as_ref().unwrap_or(facts.folded),
        view,
        facts,
        desc,
        a,
        &chain,
        next.is_some(),
        &newly_given,
    );
    Ok(CoreAnswer {
        output: output(&answer),
        batch,
        acts,
    })
}

/// Computes the exact post-signing `SetPowerAnswer` on a rooted vault after the Gate signs
/// `grant.set_power`'s act draft(s), using the same `fold_run` engine as commit so newly created
/// `GrantId`s and `RolePowerChange` `ActId` heads match the committed log bit-for-bit.
pub fn answer_after_signing(
    read: &ReadState,
    _cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
    signed: &[SignedAct],
    fallback_output: Vec<u8>,
) -> Result<Vec<u8>, Refusal> {
    if signed.is_empty() {
        return Ok(fallback_output);
    }
    let steps = fold_run(read, signed)?;
    let Some(last) = steps.last() else {
        return Ok(fallback_output);
    };
    if steps.iter().any(|s| s.outcome != FoldOutcome::Counted) {
        return Ok(fallback_output);
    }
    let next_folded = &last.next;
    let a: SetPowerArgs = args(&SET_POWER, input)?;
    let desc = descriptor(facts, &a.verb)?;
    let chain = validate_switch_reach(view, &a.target, &a.reach)?;
    let newly_given: BTreeSet<GrantId> = signed
        .iter()
        .filter(|act| act.body.kind == act_kinds::GIVE)
        .map(|act| GrantId::of(&[&act.id().0.to_stored()]))
        .collect();
    let answer = build_set_power_answer(
        next_folded,
        view,
        facts,
        &desc,
        &a,
        &chain,
        true,
        &newly_given,
    );
    Ok(output(&answer))
}

fn validate_switch_reach(
    view: &dyn View,
    target: &SwitchTarget,
    reach: &Reach,
) -> Result<ParentChain, Refusal> {
    match reach {
        Reach::Vault => Ok(ParentChain::alone(super::vault_place())),
        Reach::At(place) => {
            if matches!(target, SwitchTarget::MigratedVault(_)) {
                return Err(Refusal::new(
                    core_grant::words::PAYLOAD_UNREADABLE,
                    "a translated vault-wide source is scoped to Reach::Vault",
                ));
            }
            match place.project {
                Axis::One(project_id) => {
                    if place.facet != Axis::Whole || place.relationship != Axis::Whole {
                        return Err(Refusal::new(
                            core_grant::words::PAYLOAD_UNREADABLE,
                            "a Project switch reach must name the Project place itself, not a facet or relationship",
                        ));
                    }
                    let pid = core_project::ProjectId(project_id);
                    let in_force = core_project::read_in_force(view, pid).ok_or_else(|| {
                        Refusal::new(
                            core_project::words::UNKNOWN_PROJECT,
                            "no such Project exists in this vault",
                        )
                    })?;
                    if in_force.place != *place {
                        return Err(Refusal::new(
                            core_grant::words::PAYLOAD_UNREADABLE,
                            "the reach place does not match the Project's own place",
                        ));
                    }
                    core_project::parent_chain(view, pid)
                }
                Axis::Whole => {
                    if matches!(target, SwitchTarget::Role(_)) {
                        return Err(Refusal::new(
                            core_grant::words::PAYLOAD_UNREADABLE,
                            "a role power change applies only at Reach::Vault or a Project reach",
                        ));
                    }
                    Ok(ParentChain::alone(*place))
                }
            }
        }
    }
}

fn plan_set_power(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    by: PersonId,
    desc: &ActPowerDescriptor,
    a: &SetPowerArgs,
    chain: &ParentChain,
) -> Result<PlannedMove, Refusal> {
    match &a.target {
        SwitchTarget::Role(role) => plan_role_switch(cx, view, facts, by, desc, role, a, chain),
        SwitchTarget::Holder(holder) => {
            plan_holder_switch(cx, view, facts, by, desc, *holder, a, chain)
        }
        SwitchTarget::MigratedVault(gid) => plan_migrated_vault_switch(facts, by, desc, *gid, a),
    }
}

fn observed_role(observed: &[SourceRef]) -> Result<(&Name, &Reach, &[ActId]), Refusal> {
    let [
        SourceRef::Role {
            role,
            reach,
            observed_heads,
        },
    ] = observed
    else {
        return Err(Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "observed source for a role switch must be a single SourceRef::Role",
        ));
    };
    Ok((role, reach, observed_heads))
}

#[allow(clippy::too_many_arguments)]
fn plan_role_switch(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    by: PersonId,
    desc: &ActPowerDescriptor,
    role: &Name,
    a: &SetPowerArgs,
    chain: &ParentChain,
) -> Result<PlannedMove, Refusal> {
    if *role == roles::OWNER {
        return Err(Refusal::new(
            core_grant::words::OWNER_BY_STRUCTURE,
            "Owner holds every power by structure and cannot be edited by grant.set_power",
        ));
    }
    let table = base_role_table(facts.folded)?;
    if table.powers_of(role).is_none() {
        return Err(Refusal::new(
            core_grant::words::UNKNOWN_ROLE,
            format!("the role table has no row {role}"),
        ));
    }
    let cell = RolePowerCell::new(role.clone(), desc.branch_power().clone(), a.reach)?;
    let current_heads = facts.folded.grant.role_power_heads(&cell, None);
    let effective_state = facts.folded.grant.role_power_state(
        role,
        desc.branch_power(),
        &a.reach,
        chain,
        Ok(table),
        desc.role_defaults(),
        None,
    )?;

    // Verify caller authorization BEFORE any idempotent no-op.
    let auth_probe = RolePowerChange::new(
        role.clone(),
        desc.branch_power().clone(),
        a.reach,
        a.desired == DesiredPower::On,
        Vec::new(),
    )?;
    dry_run_one(
        cx,
        view,
        facts,
        by,
        &act_kinds::ROLE_POWER_CHANGE,
        &payload(&auth_probe),
        chain,
    )?;

    match a.desired {
        DesiredPower::On => {
            if !a.observed.is_empty() {
                let (obs_role, obs_reach, observed_heads) = observed_role(&a.observed)?;
                if obs_role != role || *obs_reach != a.reach {
                    return Err(Refusal::new(
                        core_grant::words::PAYLOAD_UNREADABLE,
                        "observed role source does not match target role and reach",
                    ));
                }
                if normalize_heads(observed_heads) != current_heads {
                    return Err(Refusal::new(
                        core_grant::words::CONCURRENT_TAKE_BACK,
                        "stale role source reference: role power revision changed since read",
                    ));
                }
            }
            if matches!(
                effective_state,
                Some(RoleCellEffective::On { role_reach, .. }) if role_reach == a.reach
            ) {
                return Ok(PlannedMove::NoOp);
            }
            let change = RolePowerChange::give(
                role.clone(),
                desc.branch_power().clone(),
                a.reach,
                current_heads,
            )?;
            Ok(PlannedMove::Acts(vec![(
                act_kinds::ROLE_POWER_CHANGE,
                payload(&change),
                a.reach,
            )]))
        }
        DesiredPower::Off => match effective_state {
            Some(RoleCellEffective::On { role_reach, .. }) => {
                if a.observed.is_empty() {
                    return Err(Refusal::new(
                        core_grant::words::PAYLOAD_UNREADABLE,
                        "removing an active role power requires its observed source reference",
                    ));
                }
                let (obs_role, obs_reach, observed_heads) = observed_role(&a.observed)?;
                if obs_role != role {
                    return Err(Refusal::new(
                        core_grant::words::PAYLOAD_UNREADABLE,
                        "observed role source names a different role",
                    ));
                }
                if *obs_reach != role_reach {
                    return Err(Refusal::new(
                        core_grant::words::CONCURRENT_TAKE_BACK,
                        "stale role source reference: observed reach no longer governs this place",
                    ));
                }
                let obs_cell =
                    RolePowerCell::new(role.clone(), desc.branch_power().clone(), role_reach)?;
                let expected_heads = facts.folded.grant.role_power_heads(&obs_cell, None);
                if normalize_heads(observed_heads) != expected_heads {
                    return Err(Refusal::new(
                        core_grant::words::CONCURRENT_TAKE_BACK,
                        "stale role source reference: role power revision changed since read",
                    ));
                }
                let change = RolePowerChange::take(
                    role.clone(),
                    desc.branch_power().clone(),
                    a.reach,
                    current_heads,
                )?;
                Ok(PlannedMove::Acts(vec![(
                    act_kinds::ROLE_POWER_CHANGE,
                    payload(&change),
                    a.reach,
                )]))
            }
            Some(RoleCellEffective::ExplicitOff) | None => {
                if !a.observed.is_empty() {
                    let (obs_role, obs_reach, observed_heads) = observed_role(&a.observed)?;
                    if obs_role != role
                        || (*obs_reach != a.reach && !obs_reach.reaches(&a.reach, chain))
                    {
                        return Err(Refusal::new(
                            core_grant::words::PAYLOAD_UNREADABLE,
                            "observed role source does not match target role and reach",
                        ));
                    }
                    if facts.folded.rooted
                        && observed_heads
                            .iter()
                            .any(|id| !facts.folded.order().contains(id))
                    {
                        return Err(Refusal::new(
                            core_grant::words::PAYLOAD_UNREADABLE,
                            "observed role source names an unknown act",
                        ));
                    }
                }
                Ok(PlannedMove::NoOp)
            }
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn plan_holder_switch(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    by: PersonId,
    desc: &ActPowerDescriptor,
    holder: Holder,
    a: &SetPowerArgs,
    chain: &ParentChain,
) -> Result<PlannedMove, Refusal> {
    let named_reaches = || {
        let pause_after = pause_after_in_force(view, facts.tables, chain);
        let last_use = |id: &GrantId| core_grant::access::last_use_of(view, id);
        let presets = active_role_presets(facts.folded, facts.tables);
        holder_reasons_with_machine_reach(
            facts.folded,
            &facts.tables.keys,
            desc,
            holder,
            &a.reach,
            chain,
            AgentReach::Acts,
            facts.times,
            &pause_after,
            &last_use,
            (!presets.is_empty()).then_some(&presets),
        )
        .into_iter()
        .filter_map(|reason| match reason {
            PowerReason::Named {
                reach,
                vault_wide_migrated: false,
                ..
            } => Some(reach),
            _ => None,
        })
    };
    match a.desired {
        DesiredPower::On => {
            if !a.observed.is_empty() {
                return Err(Refusal::new(
                    core_grant::words::PAYLOAD_UNREADABLE,
                    "observed source references are not accepted when granting to a holder",
                ));
            }
            ensure_holder_in_vault(facts.folded, holder)?;
            if holder == Holder::person(by) {
                return Err(Refusal::new(
                    core_grant::words::OWN_WIDENING,
                    "nobody gives to themselves: nobody widens their own Grant",
                ));
            }
            let give = Give::new(
                holder,
                None,
                BTreeSet::from([desc.branch_power().clone()]),
                a.reach,
                GrantKind::Ordinary,
            );
            let give = payload(&grant::prepare_give(cx, view, facts, give)?);
            // Always verify caller authority before any idempotent no-op.
            dry_run_one(
                cx,
                view,
                facts,
                by,
                &act_kinds::GIVE,
                &give,
                chain,
            )?;

            if holder
                .as_person()
                .is_some_and(|p| is_owner(p, &facts.folded.grant, &facts.folded.people))
            {
                return Ok(PlannedMove::NoOp);
            }

            if named_reaches().any(|reach| reach == a.reach) {
                return Ok(PlannedMove::NoOp);
            }

            Ok(PlannedMove::Acts(vec![(
                act_kinds::GIVE,
                give,
                a.reach,
            )]))
        }
        DesiredPower::Off => {
            if a.observed.is_empty() {
                if named_reaches().next().is_some() {
                    return Err(Refusal::new(
                        core_grant::words::PAYLOAD_UNREADABLE,
                        "removing a holder's Grant source requires observed Grant id(s)",
                    ));
                }
                if holder
                    .as_person()
                    .is_some_and(|p| is_owner(p, &facts.folded.grant, &facts.folded.people))
                {
                    return Err(Refusal::new(
                        core_grant::words::OWNER_BY_STRUCTURE,
                        "Owner holds every power by structure and cannot be switched off",
                    ));
                }
                if holder != Holder::person(by) && !can_take_back(facts, by, &a.reach, chain) {
                    return Err(Refusal::new(
                        core_grant::words::NOT_YOURS_TO_TAKE_BACK,
                        "only the giver, the holder or a holder of grant.take_back may remove this power",
                    ));
                }
                return Ok(PlannedMove::NoOp);
            }

            let mut grant_ids = Vec::with_capacity(a.observed.len());
            for obs in &a.observed {
                let SourceRef::Grant(gid) = obs else {
                    return Err(Refusal::new(
                        core_grant::words::PAYLOAD_UNREADABLE,
                        "observed source for a holder switch must be SourceRef::Grant",
                    ));
                };
                if !grant_ids.contains(gid) {
                    grant_ids.push(*gid);
                }
            }

            let bp = desc.branch_power();
            let sk = desc.legacy_key().and_then(setting_key_power);
            let mut acts = Vec::new();
            for gid in grant_ids {
                if facts.folded.grant.legacy_opening(&gid).is_some() {
                    return Err(Refusal::new(
                        core_grant::words::PAYLOAD_UNREADABLE,
                        "use SwitchTarget::MigratedVault to switch off a translated vault-wide source",
                    ));
                }
                let (g, state) = facts.folded.grant.grant(&gid).ok_or_else(|| {
                    Refusal::new(core_grant::words::UNKNOWN_GRANT, "no such Grant")
                })?;
                if g.holder != holder {
                    return Err(Refusal::new(
                        core_grant::words::UNKNOWN_GRANT,
                        "observed Grant belongs to a different holder",
                    ));
                }
                if is_owner_grant(g) {
                    return Err(Refusal::new(
                        core_grant::words::OWNER_BY_STRUCTURE,
                        "Owner holds every power by structure and cannot be switched off",
                    ));
                }
                let mut to_remove = BTreeSet::new();
                if g.powers.contains(bp) {
                    to_remove.insert(bp.clone());
                }
                if let Some(ref sk_power) = sk
                    && g.powers.contains(sk_power)
                {
                    to_remove.insert(sk_power.clone());
                }
                if to_remove.is_empty() {
                    return Err(Refusal::new(
                        core_grant::words::MISSING_POWER,
                        "observed Grant does not carry this verb's act power",
                    ));
                }
                let grant_chain = chain_for_reach(view, &g.reach);
                let covers_whole_grant = a.reach.reaches(&g.reach, &grant_chain);
                let grant_covers_reach = g.reach.reaches(&a.reach, chain);
                if !covers_whole_grant && !grant_covers_reach {
                    return Err(Refusal::new(
                        core_grant::words::PAYLOAD_UNREADABLE,
                        "observed Grant does not cover this reach",
                    ));
                }
                if g.holder != Holder::person(by)
                    && g.giver != Giver::Person(by)
                    && !can_take_back(facts, by, &g.reach, &grant_chain)
                {
                    return Err(Refusal::new(
                        core_grant::words::NOT_YOURS_TO_TAKE_BACK,
                        "only the giver, the holder or a holder of the power over it takes this Grant back",
                    ));
                }
                if state == GrantState::Ended {
                    continue;
                }
                let (effective_reach, effective_chain) = if grant_covers_reach {
                    (a.reach, chain)
                } else {
                    (g.reach, &grant_chain)
                };
                let already_narrowed = to_remove.iter().all(|p| {
                    g.narrowings.iter().any(|n| {
                        n.removes.contains(p) && n.at.reaches(&effective_reach, effective_chain)
                    })
                });
                if already_narrowed {
                    continue;
                }
                let is_compound =
                    g.role.is_some() || g.powers.iter().any(|p| !to_remove.contains(p));
                if !is_compound && covers_whole_grant {
                    acts.push((
                        act_kinds::TAKE_BACK,
                        payload(&TakeBack { grant: gid }),
                        g.reach,
                    ));
                } else {
                    let narrow = Narrow {
                        grant: gid,
                        at: effective_reach,
                        removes: to_remove,
                        lower_maxima: BTreeMap::new(),
                    };
                    acts.push((act_kinds::NARROW, payload(&narrow), effective_reach));
                }
            }
            if acts.is_empty() {
                Ok(PlannedMove::NoOp)
            } else {
                Ok(PlannedMove::Acts(acts))
            }
        }
    }
}

fn plan_migrated_vault_switch(
    facts: &CoreFacts<'_>,
    by: PersonId,
    desc: &ActPowerDescriptor,
    gid: GrantId,
    a: &SetPowerArgs,
) -> Result<PlannedMove, Refusal> {
    if a.desired != DesiredPower::Off {
        return Err(Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "cannot switch on a translated vault-wide source; switch a role or holder instead",
        ));
    }
    if a.reach != Reach::Vault {
        return Err(Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "a translated vault-wide source is scoped to Reach::Vault",
        ));
    }
    let [SourceRef::Grant(obs_gid)] = a.observed.as_slice() else {
        return Err(Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "removing a translated vault-wide source requires its exact SourceRef::Grant",
        ));
    };
    if *obs_gid != gid {
        return Err(Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "observed Grant id does not match target migrated vault source",
        ));
    }
    let (legacy, state) = facts.folded.grant.legacy_opening(&gid).ok_or_else(|| {
        Refusal::new(
            core_grant::words::UNKNOWN_GRANT,
            "no such translated vault-wide opening source",
        )
    })?;
    if legacy.verb != a.verb || legacy.branch_power != *desc.branch_power() {
        return Err(Refusal::new(
            core_grant::words::MISSING_POWER,
            "observed migrated vault source belongs to a different verb",
        ));
    }
    if legacy.giver != Giver::Person(by)
        && !can_take_back(
            facts,
            by,
            &Reach::Vault,
            &ParentChain::alone(super::vault_place()),
        )
    {
        return Err(Refusal::new(
            core_grant::words::NOT_YOURS_TO_TAKE_BACK,
            "only the giver, an Owner, or a holder of grant.take_back takes this Grant back",
        ));
    }
    if state == GrantState::Ended {
        return Ok(PlannedMove::NoOp);
    }
    Ok(PlannedMove::Acts(vec![(
        act_kinds::TAKE_BACK,
        payload(&TakeBack { grant: gid }),
        Reach::Vault,
    )]))
}

fn ensure_holder_in_vault(folded: &Folded, holder: Holder) -> Result<(), Refusal> {
    let ok = match holder.kind {
        HolderKind::Person => folded.people.is_in(&PersonId(holder.id)),
        HolderKind::Machine => folded.machine.is_in(&MachineId(holder.id)),
        HolderKind::Pack => {
            let active = folded.active_in_force_pins();
            active.is_empty() || active.keys().any(|name| pack_holder(name) == holder)
        }
    };
    if !ok {
        return Err(Refusal::new(
            core_grant::words::NOT_STANDING,
            "the target holder is not in the vault",
        ));
    }
    Ok(())
}

// Givers and holders are checked at the call site because those exceptions differ
// between named grants, migrated vault openings and no-op switches.
fn can_take_back(facts: &CoreFacts<'_>, by: PersonId, reach: &Reach, chain: &ParentChain) -> bool {
    let folded = facts.folded;
    if is_owner(by, &folded.grant, &folded.people) {
        return true;
    }
    let table = base_role_table(folded);
    core_gate_read::judge::judge_with_table_max_hops_folded(
        folded,
        &facts.tables.keys,
        &Holder::person(by),
        &powers::TAKE_BACK,
        reach,
        table.as_ref().copied(),
        chain,
        facts.times.authority,
    )
    .is_yes()
}

fn chain_for_reach(view: &dyn View, reach: &Reach) -> ParentChain {
    match reach {
        Reach::Vault => ParentChain::alone(super::vault_place()),
        Reach::At(place) => {
            crate::core_body::chain_at(view, place).unwrap_or_else(|_| ParentChain::alone(*place))
        }
    }
}

fn normalize_heads(heads: &[ActId]) -> Vec<ActId> {
    let mut out = heads.to_vec();
    out.sort();
    out.dedup();
    out
}

fn dry_run_one(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    by: PersonId,
    kind: &Name,
    bytes: &[u8],
    chain: &ParentChain,
) -> Result<GrantPart, Refusal> {
    let (next, _) = core_grant::rows::apply_on_one_machine_with_authority(
        view,
        &facts.folded.grant,
        Some(by),
        kind,
        bytes,
        super::act_id(cx),
        facts.times.authority,
        facts.times.authority,
        &facts.folded.people,
        &grant::role_table(cx),
        chain,
        &super::vault_place(),
    )?;
    Ok(next)
}

fn simulate_and_apply_acts(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    by: PersonId,
    acts: &[(Name, Vec<u8>, Reach)],
) -> Result<(GrantPart, BTreeSet<GrantId>, Batch), Refusal> {
    let mut current = core_grant::GrantPart::clone(&facts.folded.grant);
    let mut newly_given = BTreeSet::new();
    let mut last_use_batch = Batch::new();
    let role_table = grant::role_table(cx);
    let vp = super::vault_place();
    for (idx, (kind, bytes, reach)) in acts.iter().enumerate() {
        let seed = if idx == 0 {
            super::act_id(cx)
        } else {
            Id::of(
                core_base::fingerprint::Purpose::new("grant.set_power_step"),
                &[&super::act_id(cx).to_stored(), &(idx as u64).to_le_bytes()],
            )
        };
        let step_chain = chain_for_reach(view, reach);
        let (next, _) = core_grant::rows::apply_on_one_machine_with_authority(
            view,
            &current,
            Some(by),
            kind,
            bytes,
            seed,
            facts.times.authority,
            facts.times.authority,
            &facts.folded.people,
            &role_table,
            &step_chain,
            &vp,
        )?;
        if *kind == act_kinds::GIVE {
            let id = GrantId::of(&[&seed.to_stored()]);
            newly_given.insert(id);
            if let Some((g, _)) = next.grant(&id)
                && core_grant::access::is_app_or_agent(&g.holder, &facts.folded.people)
            {
                last_use_batch = last_use_batch.put(core_grant::access::last_use_row(
                    id,
                    facts.times.recording,
                    &vp,
                ));
            }
        }
        current = next;
    }
    let batch = core_grant::rows::rewrite_rows(view, &current, &vp).and(last_use_batch);
    Ok((current, newly_given, batch))
}

#[allow(clippy::too_many_arguments)]
fn build_set_power_answer(
    folded: &Folded,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    desc: &ActPowerDescriptor,
    a: &SetPowerArgs,
    chain: &ParentChain,
    changed: bool,
    newly_given: &BTreeSet<GrantId>,
) -> SetPowerAnswer {
    let pause_after = pause_after_in_force(view, facts.tables, chain);
    let last_use = |id: &GrantId| {
        if newly_given.contains(id) {
            Some(facts.times.recording)
        } else {
            core_grant::access::last_use_of(view, id)
        }
    };
    let presets = active_role_presets(folded, facts.tables);
    let presets_ref = (!presets.is_empty()).then_some(&presets);

    let (role_membership, resulting_reasons) = match &a.target {
        SwitchTarget::Role(role) => (
            role_membership_at(folded, desc, role, &a.reach, chain),
            Vec::new(),
        ),
        SwitchTarget::Holder(holder) => (
            None,
            holder_reasons_at(
                folded,
                &facts.tables.keys,
                desc,
                *holder,
                &a.reach,
                chain,
                facts.machine,
                facts.times,
                &pause_after,
                &last_use,
                presets_ref,
            ),
        ),
        SwitchTarget::MigratedVault(gid) => {
            let resulting_reasons = match folded.grant.legacy_opening(gid) {
                Some((legacy, GrantState::Standing)) => vec![PowerReason::Named {
                    grant: *gid,
                    giver: legacy.giver,
                    reach: Reach::Vault,
                    migrated: true,
                    vault_wide_migrated: true,
                    switch: SwitchAction {
                        target: SwitchTarget::MigratedVault(*gid),
                        reach: Reach::Vault,
                        source_ref: SourceRef::Grant(*gid),
                    },
                }],
                _ => Vec::new(),
            };
            (None, resulting_reasons)
        }
    };
    SetPowerAnswer {
        verb: a.verb.clone(),
        power: desc.branch_power().clone(),
        target: a.target.clone(),
        reach: a.reach,
        desired: a.desired,
        changed,
        effective: role_membership.is_some() || !resulting_reasons.is_empty(),
        role_membership,
        resulting_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::super::vault_place;
    use super::*;
    use SourceRef::Grant;
    use SwitchTarget::{MigratedVault, Role};
    use core_decls::grant::{EndChoice, owner_open_key};
    use core_decls::setting::{CompareRule, KeyDecl};
    use core_grant::{LegacyOpeningGrant, words};
    use core_people::PersonKind;
    use core_project::fold::InForce;
    use core_project::revision::folded_digest;
    use core_project::{ProjectId, ProjectState, Seats, Slice};
    use core_rows::store::{Draft, RowKey};

    const RECEIPTS: Name = Name::new("vault.receipts");

    fn power() -> Name {
        core_grant::act_power_name(RECEIPTS.as_str()).unwrap()
    }

    fn catalogue(shipped_to: Option<Name>) -> Bed {
        let mut bed = Bed::with_owner("ann");
        let mut core = declaration();
        core.keys = core_machine::settings::setting_keys();
        core.keys.extend(core_grant::access::setting_keys());
        let mut table = core_grant::default_role_table();
        if let Some(role) = shipped_to {
            core.act_powers
                .push(core_pack_api::ActPowerDecl::open(RECEIPTS));
            let Value::Map(ref mut roles) = table else {
                unreachable!()
            };
            for (name, row) in roles {
                let Value::List(powers) = row else {
                    unreachable!()
                };
                powers.retain(|p| *p != Value::Name(power()));
                if name == role.as_str() {
                    powers.push(Value::Name(power()));
                }
            }
        } else {
            core.keys.push(legacy_switch(RECEIPTS.as_str()));
        }
        core.keys.push(KeyDecl::new(
            core_grant::KEY_ROLE_TABLE,
            table,
            Value::Map(BTreeMap::new()),
            CompareRule::SubsetPerEntryIsStricter,
        ));
        bed.tables = crate::core_body::part_a::testing::put_together(&core, &[]).unwrap();
        bed.apply(core_setting::first_commit(&bed.tables.keys));
        let view = bed.store.snapshot();
        bed.folded.refresh_role_table(&view, &bed.tables.keys);
        bed.folded.refresh_active_catalogue(&view, &bed.tables);
        bed
    }

    fn project(bed: &mut Bed, label: &str, parents: Vec<ProjectId>) -> (ProjectId, Place) {
        let project = ProjectId(id(label));
        let place = core_project::revision::place_of(project, vault_place().world);
        let state = InForce {
            project,
            state: ProjectState::Started,
            head: None,
            seats: Seats {
                lead: None,
                board: vec![person("ann")],
                members: vec![],
                parents,
            },
            goal: None,
            home_room: id(&format!("room-{label}")),
            place,
            slice: Slice::default(),
            fork: None,
            folded: folded_digest(&BTreeSet::new()),
            quarantined: vec![],
            held_aside: vec![],
        };
        let table = core_project::TABLE_IN_FORCE;
        let row = Draft::of(
            RowKey::by_id(table.clone(), project.0),
            table,
            place,
            &state,
        );
        bed.apply(Batch::new().put(row));
        (project, place)
    }

    fn apply(bed: &mut Bed, batch: Batch) {
        bed.apply_grants(batch);
        let view = bed.store.snapshot();
        bed.folded
            .grant
            .import_role_table(&core_grant::default_role_table());
        bed.folded.refresh_active_catalogue(&view, &bed.tables);
    }

    fn at(
        bed: &Bed,
        name: Name,
        actor: PersonId,
        label: &str,
        place: Place,
        args: &impl Serialize,
    ) -> Result<CoreAnswer, Refusal> {
        let mut cx = bed.cx(actor, label);
        cx.place = place;
        let facts = CoreFacts {
            grant_basis: bed.grant_basis(actor),
            ..bed.facts()
        };
        (verb(name.as_str()).run)(&cx, &bed.store.snapshot(), &frame(args), &facts)
    }

    fn give(bed: &mut Bed, label: &str, g: Give) -> GrantId {
        let answer = at(bed, grant::GIVE, person("ann"), label, vault_place(), &g).unwrap();
        apply(bed, answer.batch);
        GrantId::of(&[&id(label).to_stored()])
    }

    fn member(who: PersonId) -> Give {
        Give::new(
            Holder::person(who),
            Some(roles::MEMBER),
            BTreeSet::new(),
            Reach::Vault,
            GrantKind::Ordinary,
        )
    }

    fn named(who: PersonId, reach: Reach, powers: impl IntoIterator<Item = Name>) -> Give {
        Give::new(
            Holder::person(who),
            None,
            powers.into_iter().collect(),
            reach,
            GrantKind::Ordinary,
        )
    }

    fn who(bed: &Bed, actor: PersonId, place: Place) -> ActWhoMay {
        let ask = WhoMayArgs {
            verb: Some(RECEIPTS),
        };
        let raw = at(bed, WHO_MAY, actor, "who", place, &ask).unwrap();
        assert!(raw.batch.is_empty() && raw.acts.is_empty());
        let result: WhoMayAnswer = postcard::from_bytes(&raw.output).unwrap();
        assert_eq!(result.place, place);
        let [act]: [ActWhoMay; 1] = result.acts.try_into().unwrap();
        act
    }

    fn holder(who: PersonId) -> SwitchTarget {
        SwitchTarget::Holder(Holder::person(who))
    }

    fn on(target: SwitchTarget, reach: Reach) -> SetPowerArgs {
        SetPowerArgs {
            verb: RECEIPTS,
            target,
            reach,
            desired: DesiredPower::On,
            observed: vec![],
        }
    }

    fn off(target: SwitchTarget, reach: Reach, observed: Vec<SourceRef>) -> SetPowerArgs {
        SetPowerArgs {
            verb: RECEIPTS,
            target,
            reach,
            desired: DesiredPower::Off,
            observed,
        }
    }

    fn set(bed: &mut Bed, label: &str, place: Place, request: &SetPowerArgs) -> SetPowerAnswer {
        let raw = at(bed, SET_POWER, person("ann"), label, place, request).unwrap();
        let answer: SetPowerAnswer = postcard::from_bytes(&raw.output).unwrap();
        assert_eq!(answer.target, request.target);
        assert_eq!(answer.desired, request.desired);
        assert_eq!(answer.changed, !raw.batch.is_empty());
        assert!(raw.acts.is_empty());
        if answer.changed {
            apply(bed, raw.batch);
        }
        answer
    }

    #[test]
    fn stale_and_repeated_writes_and_canonical_ordering() {
        let mut bed = catalogue(None);
        let ann = person("ann");
        let bob = person("bob");
        bed.folded.people.admit(bob, PersonKind::Human);
        let (_, p) = project(&mut bed, "p", vec![]);
        let reach = Reach::At(p);
        let steward = Role(roles::STEWARD);
        let start = on(steward.clone(), reach);
        let first = set(&mut bed, "on", p, &start);
        assert!(first.changed && first.effective && first.role_membership.is_some());
        let repeated = set(&mut bed, "on-again", p, &start);
        assert!(!repeated.changed && repeated.effective);

        let raw = at(&bed, WHO_MAY, ann, "all", p, &WhoMayArgs::default()).unwrap();
        assert!(
            !raw.output
                .windows(b"owner_open".len())
                .any(|w| w == b"owner_open")
        );
        let all: WhoMayAnswer = postcard::from_bytes(&raw.output).unwrap();
        let [act]: [ActWhoMay; 1] = all.acts.try_into().unwrap();
        assert_eq!(act.roles.len(), 1);
        assert_eq!(act.roles[0].role, roles::STEWARD);
        assert_eq!(act.holders.len(), 1);
        let old = |reach, observed_heads| {
            vec![SourceRef::Role {
                role: roles::STEWARD,
                reach,
                observed_heads,
            }]
        };
        for (label, observed, expected) in [
            ("blind", vec![], words::PAYLOAD_UNREADABLE),
            (
                "reach",
                old(Reach::Vault, vec![]),
                words::CONCURRENT_TAKE_BACK,
            ),
            (
                "head",
                old(reach, vec![ActId(id("old"))]),
                words::CONCURRENT_TAKE_BACK,
            ),
        ] {
            let stale = off(steward.clone(), reach, observed);
            assert_eq!(word(at(&bed, SET_POWER, ann, label, p, &stale)), expected);
        }
        let exact = off(steward, reach, vec![act.roles[0].switch.source_ref.clone()]);
        for (label, changed) in [("off", true), ("off-again", false)] {
            let answer = set(&mut bed, label, p, &exact);
            assert_eq!(answer.changed, changed);
            assert!(!answer.effective && answer.role_membership.is_none());
        }
        let membership = give(&mut bed, "bob-member", member(bob));
        set(
            &mut bed,
            "member",
            p,
            &on(Role(roles::MEMBER), Reach::Vault),
        );
        let direct = on(holder(bob), reach);
        let answer = set(&mut bed, "bob", p, &direct);
        assert!(answer.changed && answer.effective);
        assert!(matches!(answer.resulting_reasons.as_slice(),
        [PowerReason::Role { membership_grant, .. }, PowerReason::Named { .. }] if *membership_grant == membership));
        assert!(!set(&mut bed, "bob-again", p, &direct).changed);
    }

    #[test]
    fn who_may_masks_other_holders_without_give_and_protects_owner_authority() {
        let mut bed = catalogue(None);
        let (ann, bob, carol, dana) = (
            person("ann"),
            person("bob"),
            person("carol"),
            person("dana"),
        );
        bed.folded.people.admit(bob, PersonKind::Human);
        bed.folded.people.admit(carol, PersonKind::Human);
        bed.folded.people.admit(dana, PersonKind::Agent);
        let (_, p) = project(&mut bed, "p", vec![]);
        let reach = Reach::At(p);
        let grant = give(&mut bed, "bob", named(bob, reach, [power(), powers::READ]));
        let grantor = named(dana, Reach::Vault, [powers::GIVE, powers::READ]);
        give(&mut bed, "dana", grantor);
        let seen = |actor| {
            who(&bed, actor, p)
                .holders
                .into_iter()
                .map(|h| h.holder)
                .collect::<Vec<_>>()
        };
        assert_eq!(seen(bob), vec![Holder::person(bob)]);
        let mut all = vec![Holder::person(ann), Holder::person(bob)];
        all.sort();
        assert_eq!(seen(dana), all);
        give(
            &mut bed,
            "admin",
            Give::new(
                Holder::person(carol),
                Some(roles::ADMIN),
                BTreeSet::new(),
                reach,
                GrantKind::Ordinary,
            ),
        );
        let owner = bed.grant_basis(ann).grant().unwrap();
        for (label, actor, request, expected) in [
            (
                "redistribute",
                bob,
                on(holder(carol), reach),
                words::GIVER_LACKS_POWER,
            ),
            (
                "admin",
                carol,
                on(Role(roles::MEMBER), reach),
                words::GIVER_LACKS_POWER,
            ),
            (
                "owner-role",
                ann,
                off(Role(roles::OWNER), Reach::Vault, vec![]),
                words::OWNER_BY_STRUCTURE,
            ),
            (
                "owner-off",
                ann,
                off(holder(ann), Reach::Vault, vec![Grant(owner)]),
                words::OWNER_BY_STRUCTURE,
            ),
            (
                "self",
                ann,
                on(holder(ann), Reach::Vault),
                words::OWN_WIDENING,
            ),
            (
                "mismatch",
                ann,
                off(holder(carol), reach, vec![Grant(grant)]),
                words::UNKNOWN_GRANT,
            ),
        ] {
            assert_eq!(
                word(at(&bed, SET_POWER, actor, label, p, &request)),
                expected
            );
        }
    }

    #[test]
    fn narrowing_a_compound_grant_preserves_siblings_and_separates_migrated_reasons() {
        let mut bed = catalogue(None);
        let ann = person("ann");
        let bob = person("bob");
        bed.folded.people.admit(bob, PersonKind::Human);
        let (_, p) = project(&mut bed, "p", vec![]);
        let (_, q) = project(&mut bed, "q", vec![]);
        let legacy = owner_open_key(RECEIPTS.as_str()).unwrap();
        let comp = give(
            &mut bed,
            "compound",
            named(bob, Reach::Vault, [powers::READ, power()]),
        );
        let personal = give(
            &mut bed,
            "always",
            named(bob, Reach::At(p), [setting_key_power(&legacy).unwrap()]),
        );
        let narrow = |grant| off(holder(bob), Reach::At(p), vec![Grant(grant)]);
        let result = set(&mut bed, "narrow", p, &narrow(comp));
        assert!(result.changed && result.effective);
        assert!(matches!(result.resulting_reasons.as_slice(),
        [PowerReason::Named { grant, migrated: true, vault_wide_migrated: false, .. }] if *grant == personal));
        let (grant, state) = bed.folded.grant.grant(&comp).unwrap();
        assert_eq!(state, GrantState::Standing);
        assert!(grant.powers.contains(&powers::READ));
        assert!(
            who(&bed, ann, q)
                .holders
                .iter()
                .any(|h| h.holder == Holder::person(bob))
        );
        let removed = |answer: SetPowerAnswer| {
            assert!(answer.changed && !answer.effective && answer.resulting_reasons.is_empty())
        };
        removed(set(&mut bed, "end-always", p, &narrow(personal)));
        assert_eq!(
            bed.folded.grant.grant(&personal).unwrap().1,
            GrantState::Ended
        );

        let sources = vec![id("slot")];
        let opening = core_grant::legacy_opening_grant_id(None, &RECEIPTS, &power(), &sources);
        bed.folded
            .grant
            .sync_legacy_openings(vec![LegacyOpeningGrant {
                id: opening,
                verb: RECEIPTS,
                ordinary_power: powers::READ,
                branch_power: power(),
                legacy_key: legacy,
                giver: Giver::Person(ann),
                parent: None,
                source_ids: sources,
                state: GrantState::Standing,
            }]);
        let eligible = who(&bed, ann, p)
            .holders
            .into_iter()
            .find(|h| h.holder == Holder::person(bob))
            .unwrap();
        assert!(eligible.reasons.iter().any(|r| matches!(r,
        PowerReason::Named { grant, migrated: true, vault_wide_migrated: true, .. } if *grant == opening)));
        let close = off(MigratedVault(opening), Reach::Vault, vec![Grant(opening)]);
        removed(set(&mut bed, "close", vault_place(), &close));
        assert!(
            bed.folded
                .grant
                .is_legacy_opening_closed_for_verb(&RECEIPTS)
        );
    }

    #[test]
    fn parent_grants_reach_children_and_child_overrides_leave_siblings_unchanged() {
        let mut bed = catalogue(None);
        let ann = person("ann");
        let bob = person("bob");
        bed.folded.people.admit(bob, PersonKind::Human);
        let (pid, parent) = project(&mut bed, "parent", vec![]);
        let (_, child) = project(&mut bed, "child", vec![pid]);
        let (_, sibling) = project(&mut bed, "unrelated", vec![]);
        give(&mut bed, "member", member(bob));
        let enable = |place| on(Role(roles::MEMBER), Reach::At(place));
        set(&mut bed, "parent-on", parent, &enable(parent));
        let sees_bob =
            |act: &ActWhoMay| act.holders.iter().any(|h| h.holder == Holder::person(bob));
        let inherited = who(&bed, ann, child);
        assert!(sees_bob(&inherited));
        assert!(!sees_bob(&who(&bed, ann, sibling)));
        let source = inherited.roles[0].switch.source_ref.clone();
        let remove = off(Role(roles::MEMBER), Reach::At(child), vec![source]);
        set(&mut bed, "child-off", child, &remove);
        assert!(!sees_bob(&who(&bed, ann, child)));
        assert!(sees_bob(&who(&bed, ann, parent)));
        let unknown =
            core_project::revision::place_of(ProjectId(id("unknown")), vault_place().world);
        let facet = Place {
            facet: Axis::One(id("facet")),
            ..parent
        };
        for (place, expected) in [
            (unknown, core_project::words::UNKNOWN_PROJECT),
            (facet, words::PAYLOAD_UNREADABLE),
        ] {
            assert_eq!(
                word(at(&bed, SET_POWER, ann, "invalid", parent, &enable(place))),
                expected
            );
        }
    }

    #[test]
    fn proposals_expired_and_paused_grants_do_not_count_for_who_may() {
        use core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
        let mut bed = catalogue(None);
        let ann = person("ann");
        let agent = person("agent");
        let bob = person("bob");
        bed.folded.people.admit(agent, PersonKind::Agent);
        bed.folded.people.admit(bob, PersonKind::Human);
        let mut proposal = named(agent, Reach::Vault, [power()]);
        proposal.kind = GrantKind::Proposal {
            end: EndChoice::Never,
        };
        give(&mut bed, "proposal", proposal);
        let mut expired = named(bob, Reach::Vault, [power()]);
        expired.kind = GrantKind::OrdinaryEnding {
            end: EndChoice::At(Moment(bed.at + 5)),
        };
        give(&mut bed, "expired", expired);
        bed.at += 20;
        let vault = vault_place();
        let owner_only = |bed: &Bed| {
            let holders = who(bed, ann, vault).holders;
            assert_eq!(holders.len(), 1);
            assert_eq!(holders[0].holder, Holder::person(ann));
        };
        owner_only(&bed);
        let grant = give(&mut bed, "active", named(agent, Reach::Vault, [power()]));
        let interval = bed.owner_setting(&AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS, Value::Int(50));
        let used = bed.at;
        bed.apply(interval.put(core_grant::access::last_use_row(
            grant,
            Moment(used),
            &vault,
        )));
        bed.at = used + 20;
        let current = who(&bed, ann, vault);
        assert_eq!(current.ordinary_power, powers::READ);
        let active = current
            .holders
            .iter()
            .find(|h| h.holder == Holder::person(agent))
            .unwrap();
        assert!(!active.ordinary_eligible);
        assert_eq!(active.reasons.len(), 1);
        for time in [used + 50, used + 100] {
            bed.at = time;
            owner_only(&bed);
        }
    }

    #[test]
    fn a_closed_role_default_stays_closed_across_rejoin_and_replay() {
        let mut bed = catalogue(Some(roles::MEMBER));
        let ann = person("ann");
        let bob = person("bob");
        bed.folded.people.admit(bob, PersonKind::Human);
        give(&mut bed, "join", member(bob));
        let vault = vault_place();
        let before = who(&bed, ann, vault);
        assert_eq!(before.roles.len(), 1);
        assert!(before.roles[0].from_default);
        assert!(
            before
                .holders
                .iter()
                .any(|h| h.holder == Holder::person(bob))
        );
        let source = before.roles[0].switch.source_ref.clone();
        let close = off(Role(roles::MEMBER), Reach::Vault, vec![source]);
        assert!(set(&mut bed, "close", vault, &close).changed);
        bed.folded.people.put_out(&bob);
        bed.folded.people.admit(bob, PersonKind::Human);
        give(&mut bed, "rejoin", member(bob));
        let after = who(&bed, ann, vault);
        assert!(after.roles.is_empty());
        assert!(
            !after
                .holders
                .iter()
                .any(|h| h.holder == Holder::person(bob))
        );
    }

    #[test]
    fn authority_clock_governs_expiring_take_back_on_mutating_and_noop_off_paths() {
        use core_grant::words::{GIVER_LACKS_POWER, NOT_YOURS_TO_TAKE_BACK};
        let mut bed = catalogue(None);
        let (bob, carol, dave) = (person("bob"), person("carol"), person("dave"));
        for human in [bob, carol, dave] {
            bed.folded.people.admit(human, PersonKind::Human);
        }
        let (pid, parent) = project(&mut bed, "parent", vec![]);
        let (_, child) = project(&mut bed, "child", vec![pid]);
        let grant = named(bob, Reach::At(child), [power()]);
        let live = give(&mut bed, "live", grant.clone());
        let ended = give(&mut bed, "ended", grant);
        let end = at(
            &bed,
            grant::TAKE_BACK,
            person("ann"),
            "end",
            child,
            &TakeBack { grant: ended },
        )
        .unwrap();
        apply(&mut bed, end.batch);

        let expiry = Moment(bed.at + 50);
        let before = Moment(expiry.0 - 10);
        let after = Moment(expiry.0 + 10);
        let reach = Reach::At(parent);
        let mut rights = named(carol, reach, [powers::TAKE_BACK, powers::ASSIGN_ROLE]);
        rights.kind = GrantKind::OrdinaryEnding {
            end: EndChoice::At(expiry),
        };
        give(&mut bed, "expiring", rights);
        for (request, refusal, changes) in [
            (
                off(holder(dave), reach, vec![]),
                NOT_YOURS_TO_TAKE_BACK,
                false,
            ),
            (
                off(holder(bob), reach, vec![Grant(ended)]),
                NOT_YOURS_TO_TAKE_BACK,
                false,
            ),
            (
                off(Role(roles::MEMBER), reach, vec![]),
                GIVER_LACKS_POWER,
                false,
            ),
            (
                off(holder(bob), reach, vec![Grant(live)]),
                NOT_YOURS_TO_TAKE_BACK,
                true,
            ),
        ] {
            let run = |recording, authority| {
                let mut cx = bed.cx(carol, &format!("{request:?}-{authority:?}"));
                cx.at = recording;
                cx.place = parent;
                let facts = CoreFacts {
                    times: Times {
                        recording,
                        authority,
                    },
                    grant_basis: bed.grant_basis(carol),
                    ..bed.facts()
                };
                (verb(SET_POWER.as_str()).run)(&cx, &bed.store.snapshot(), &frame(&request), &facts)
            };
            for now in [expiry, after] {
                assert_eq!(word(run(before, now)), refusal, "{request:?}");
                assert_eq!(
                    bed.folded.grant.grant(&live).unwrap().1,
                    GrantState::Standing
                );
            }
            let reply = run(after, before).unwrap();
            let answer: SetPowerAnswer = postcard::from_bytes(&reply.output).unwrap();
            assert_eq!(answer.changed, changes);
            assert_eq!(reply.batch.is_empty(), !changes);
            if changes {
                assert!(!answer.effective);
                apply(&mut bed, reply.batch);
            }
        }
        assert_eq!(bed.folded.grant.grant(&live).unwrap().1, GrantState::Ended);
    }
}
