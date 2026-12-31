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
    ActPowerSource, AgentReach, Giver, Grant, GrantPart, GrantState, HolderPerson, ReachRule,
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

// ---------------------------------------------------------------------------------------------
// `grant.who_may`
// ---------------------------------------------------------------------------------------------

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

fn selected_descriptors(
    facts: &CoreFacts<'_>,
    verb: Option<&Name>,
) -> Result<Vec<ActPowerDescriptor>, Refusal> {
    if let Some(verb) = verb {
        let desc = facts.act_power_descriptor(verb).ok_or_else(|| {
            Refusal::new(
                core_grant::words::MISSING_POWER,
                format!("{verb} is not an active registered act power"),
            )
        })?;
        return Ok(vec![desc]);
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

fn pause_after_in_force(view: &dyn View, tables: &Tables, chain: &ParentChain) -> Value {
    super::super::pause_after_in_force(view, tables, chain)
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

// ---------------------------------------------------------------------------------------------
// `grant.set_power`
// ---------------------------------------------------------------------------------------------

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
    let desc = facts.act_power_descriptor(&a.verb).ok_or_else(|| {
        Refusal::new(
            core_grant::words::MISSING_POWER,
            format!("{} is not an active registered act power", a.verb),
        )
    })?;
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
    match planned {
        PlannedMove::NoOp => {
            let answer = build_set_power_answer(
                facts.folded,
                view,
                facts,
                desc,
                a,
                &chain,
                false,
                &BTreeSet::new(),
            );
            Ok(CoreAnswer {
                output: output(&answer),
                batch: Batch::new(),
                acts: Vec::new(),
            })
        }
        PlannedMove::Acts(acts_to_do) => {
            let (sim_grant, newly_given_sim, one_machine_batch) =
                simulate_and_apply_acts(cx, view, facts, by, &acts_to_do)?;
            if facts.folded.rooted {
                let mut drafts = Vec::with_capacity(acts_to_do.len());
                for (kind, bytes, reach) in &acts_to_do {
                    let part =
                        grant::grant_act(cx, view, facts, kind.clone(), bytes.clone(), reach)?;
                    drafts.extend(part.acts);
                }
                let mut sim_folded = facts.folded.clone();
                sim_folded.grant = sim_grant.into();
                let answer = build_set_power_answer(
                    &sim_folded,
                    view,
                    facts,
                    desc,
                    a,
                    &chain,
                    true,
                    &newly_given_sim,
                );
                Ok(CoreAnswer {
                    output: output(&answer),
                    batch: Batch::new(),
                    acts: drafts,
                })
            } else {
                let mut next_folded = facts.folded.clone();
                next_folded.grant = sim_grant.into();
                let answer = build_set_power_answer(
                    &next_folded,
                    view,
                    facts,
                    desc,
                    a,
                    &chain,
                    true,
                    &newly_given_sim,
                );
                Ok(CoreAnswer {
                    output: output(&answer),
                    batch: one_machine_batch,
                    acts: Vec::new(),
                })
            }
        }
    }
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
    if steps.is_empty() || steps.iter().any(|s| s.outcome != FoldOutcome::Counted) {
        return Ok(fallback_output);
    }
    let next_folded = &steps[steps.len() - 1].next;
    let a: SetPowerArgs = args(&SET_POWER, input)?;
    let desc = facts.act_power_descriptor(&a.verb).ok_or_else(|| {
        Refusal::new(
            core_grant::words::MISSING_POWER,
            format!("{} is not an active registered act power", a.verb),
        )
    })?;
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
            let give = Give {
                holder,
                role: None,
                powers: BTreeSet::from([desc.branch_power().clone()]),
                reach: a.reach,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            };
            let give = Give {
                kind: grant::kind_at_give(cx, view, facts, &give)?,
                ..give
            };
            // Always verify caller authority before any idempotent no-op.
            dry_run_one(
                cx,
                view,
                facts,
                by,
                &act_kinds::GIVE,
                &payload(&give),
                chain,
            )?;

            if holder
                .as_person()
                .is_some_and(|p| is_owner(p, &facts.folded.grant, &facts.folded.people))
            {
                return Ok(PlannedMove::NoOp);
            }

            let pause_after = pause_after_in_force(view, facts.tables, chain);
            let last_use = |id: &GrantId| core_grant::access::last_use_of(view, id);
            let presets = active_role_presets(facts.folded, facts.tables);
            let presets_ref = (!presets.is_empty()).then_some(&presets);
            let already_named_at_exact_reach = holder_reasons_with_machine_reach(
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
                presets_ref,
            )
            .iter()
            .any(|r| {
                matches!(
                    r,
                    PowerReason::Named {
                        reach,
                        vault_wide_migrated: false,
                        ..
                    } if *reach == a.reach
                )
            });
            if already_named_at_exact_reach {
                return Ok(PlannedMove::NoOp);
            }

            Ok(PlannedMove::Acts(vec![(
                act_kinds::GIVE,
                payload(&give),
                a.reach,
            )]))
        }
        DesiredPower::Off => {
            if a.observed.is_empty() {
                let pause_after = pause_after_in_force(view, facts.tables, chain);
                let last_use = |id: &GrantId| core_grant::access::last_use_of(view, id);
                let presets = active_role_presets(facts.folded, facts.tables);
                let presets_ref = (!presets.is_empty()).then_some(&presets);
                let has_named = holder_reasons_with_machine_reach(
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
                    presets_ref,
                )
                .iter()
                .any(|r| {
                    matches!(
                        r,
                        PowerReason::Named {
                            vault_wide_migrated: false,
                            ..
                        }
                    )
                });
                if has_named {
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
                verify_holder_off_authority(
                    facts.folded,
                    &facts.tables.keys,
                    by,
                    holder,
                    &a.reach,
                    chain,
                    facts.times.authority,
                )?;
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
                verify_grant_restrict_authority(
                    facts.folded,
                    &facts.tables.keys,
                    by,
                    g,
                    &grant_chain,
                    facts.times.authority,
                )?;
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
    let table = base_role_table(facts.folded);
    let may = is_owner(by, &facts.folded.grant, &facts.folded.people)
        || legacy.giver == Giver::Person(by)
        || matches!(
            core_gate_read::judge::judge_with_table_max_hops_folded(
                facts.folded,
                &facts.tables.keys,
                &Holder::person(by),
                &powers::TAKE_BACK,
                &Reach::Vault,
                table.as_ref().copied(),
                &ParentChain::alone(super::vault_place()),
                facts.times.authority,
            ),
            Verdict::Yes(_)
        );
    if !may {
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

fn verify_holder_off_authority(
    folded: &Folded,
    keys: &core_setting::KeyTable,
    by: PersonId,
    holder: Holder,
    reach: &Reach,
    chain: &ParentChain,
    at: Moment,
) -> Result<(), Refusal> {
    let who = Holder::person(by);
    if holder == who || is_owner(by, &folded.grant, &folded.people) {
        return Ok(());
    }
    let table = base_role_table(folded);
    if matches!(
        core_gate_read::judge::judge_with_table_max_hops_folded(
            folded,
            keys,
            &who,
            &powers::TAKE_BACK,
            reach,
            table.as_ref().copied(),
            chain,
            at,
        ),
        Verdict::Yes(_)
    ) {
        Ok(())
    } else {
        Err(Refusal::new(
            core_grant::words::NOT_YOURS_TO_TAKE_BACK,
            "only the giver, the holder or a holder of grant.take_back may remove this power",
        ))
    }
}

fn verify_grant_restrict_authority(
    folded: &Folded,
    keys: &core_setting::KeyTable,
    by: PersonId,
    grant: &Grant,
    grant_chain: &ParentChain,
    at: Moment,
) -> Result<(), Refusal> {
    let who = Holder::person(by);
    if grant.holder == who
        || grant.giver == Giver::Person(by)
        || is_owner(by, &folded.grant, &folded.people)
    {
        return Ok(());
    }
    let table = base_role_table(folded);
    if matches!(
        core_gate_read::judge::judge_with_table_max_hops_folded(
            folded,
            keys,
            &who,
            &powers::TAKE_BACK,
            &grant.reach,
            table.as_ref().copied(),
            grant_chain,
            at,
        ),
        Verdict::Yes(_)
    ) {
        Ok(())
    } else {
        Err(Refusal::new(
            core_grant::words::NOT_YOURS_TO_TAKE_BACK,
            "only the giver, the holder or a holder of the power over it takes this Grant back",
        ))
    }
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

    match &a.target {
        SwitchTarget::Role(role) => {
            let role_membership = role_membership_at(folded, desc, role, &a.reach, chain);
            let effective = role_membership.is_some();
            SetPowerAnswer {
                verb: a.verb.clone(),
                power: desc.branch_power().clone(),
                target: a.target.clone(),
                reach: a.reach,
                desired: a.desired,
                changed,
                role_membership,
                resulting_reasons: Vec::new(),
                effective,
            }
        }
        SwitchTarget::Holder(holder) => {
            let resulting_reasons = holder_reasons_at(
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
            );
            let effective = !resulting_reasons.is_empty();
            SetPowerAnswer {
                verb: a.verb.clone(),
                power: desc.branch_power().clone(),
                target: a.target.clone(),
                reach: a.reach,
                desired: a.desired,
                changed,
                role_membership: None,
                resulting_reasons,
                effective,
            }
        }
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
            let effective = !resulting_reasons.is_empty();
            SetPowerAnswer {
                verb: a.verb.clone(),
                power: desc.branch_power().clone(),
                target: a.target.clone(),
                reach: a.reach,
                desired: a.desired,
                changed,
                role_membership: None,
                resulting_reasons,
                effective,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use core_base::register::Name;
    use core_decls::grant::owner_open_key;
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
    use core_grant::LegacyOpeningGrant;
    use core_people::PersonKind;
    use core_project::fold::InForce;
    use core_project::revision::folded_digest;
    use core_project::{ProjectId, ProjectState, Seats, Slice};
    use core_rows::store::{Batch, Draft};

    const TEST_VERB: Name = Name::new("vault.receipts");

    fn test_bed_with_registered_verb() -> Bed {
        let mut bed = Bed::with_owner("ann");
        let mut core = declaration();
        core.keys = core_machine::settings::setting_keys();
        core.keys.push(core_decls::setting::KeyDecl::new(
            core_grant::KEY_ROLE_TABLE,
            core_grant::default_role_table(),
            Value::Map(BTreeMap::new()),
            CompareRule::SubsetPerEntryIsStricter,
        ));
        core.keys.extend(core_grant::access::setting_keys());
        let key = owner_open_key(TEST_VERB.as_str()).expect("owner open key");
        core.keys.push(
            KeyDecl::new(
                key,
                Value::Bool(false),
                Value::Bool(false),
                CompareRule::FalseIsStricter,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        bed.tables = crate::core_body::part_a::testing::put_together(&core, &[]).expect("tables");
        let mut defaults_batch = Batch::new();
        for key_decl in &core.keys {
            let row = core_setting::DefaultRow {
                key: key_decl.name.clone(),
                value: key_decl.default.clone(),
            };
            defaults_batch = defaults_batch.put(Draft::of(
                core_setting::default_row_key(&key_decl.name),
                core_setting::TABLE_DEFAULT,
                super::super::vault_place(),
                &row,
            ));
        }
        bed.apply(defaults_batch);
        bed.folded
            .refresh_role_table(&bed.store.snapshot(), &bed.tables.keys);
        bed.folded
            .refresh_active_catalogue(&bed.store.snapshot(), &bed.tables);
        bed
    }

    fn add_project(bed: &mut Bed, label: &str, parents: Vec<ProjectId>) -> (ProjectId, Place) {
        let pid = ProjectId(id(label));
        let proj_place = core_project::revision::place_of(pid, super::super::vault_place().world);
        let in_force = InForce {
            project: pid,
            state: ProjectState::Started,
            head: None,
            seats: Seats {
                lead: None,
                board: vec![person("ann")],
                members: Vec::new(),
                parents,
            },
            goal: None,
            home_room: id(&format!("room-{label}")),
            place: proj_place,
            slice: Slice::default(),
            fork: None,
            folded: folded_digest(&BTreeSet::new()),
            quarantined: Vec::new(),
            held_aside: Vec::new(),
        };
        let draft = Draft::of(
            core_rows::store::RowKey::by_id(core_project::TABLE_IN_FORCE, pid.0),
            core_project::TABLE_IN_FORCE,
            proj_place,
            &in_force,
        );
        bed.apply(Batch::new().put(draft));
        (pid, proj_place)
    }

    fn apply_grant_batch(bed: &mut Bed, batch: Batch) {
        if !batch.is_empty() {
            bed.apply(batch);
            let (part, _) = core_grant::rows::part_from_rows(&bed.store.snapshot());
            bed.folded.grant = part.into();
            bed.folded
                .grant
                .import_role_table(&core_grant::default_role_table());
            bed.folded
                .refresh_active_catalogue(&bed.store.snapshot(), &bed.tables);
        }
    }

    fn run_at<T: Serialize>(
        bed: &Bed,
        verb_name: &str,
        actor: PersonId,
        act: &str,
        at_place: Place,
        a: &T,
    ) -> Result<CoreAnswer, Refusal> {
        let v = verb(verb_name);
        let snapshot = bed.store.snapshot();
        let facts = CoreFacts {
            grant_basis: bed.grant_basis(actor),
            ..bed.facts()
        };
        let mut cx = bed.cx(actor, act);
        cx.place = at_place;
        (v.run)(&cx, &snapshot, &frame(a), &facts)
    }

    fn give_grant(bed: &mut Bed, actor: PersonId, act: &str, g: Give) -> GrantId {
        let ans = run_at(
            bed,
            "grant.give",
            actor,
            act,
            super::super::vault_place(),
            &g,
        )
        .expect("give");
        apply_grant_batch(bed, ans.batch);
        GrantId::of(&[&id(act).to_stored()])
    }

    #[test]
    fn stale_and_repeated_writes_and_canonical_ordering() {
        let mut bed = test_bed_with_registered_verb();
        let ann = person("ann");
        let bob = person("bob");
        let carol = person("carol");
        bed.folded.people.admit(bob, PersonKind::Human);
        bed.folded.people.admit(carol, PersonKind::Human);
        let (_, proj_p) = add_project(&mut bed, "proj-p", Vec::new());

        // Role switch works even when the role is empty.
        let on_empty = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::STEWARD),
            reach: Reach::At(proj_p),
            desired: DesiredPower::On,
            observed: Vec::new(),
        };
        let r1 = run_at(
            &bed,
            "grant.set_power",
            ann,
            "on-steward",
            proj_p,
            &on_empty,
        )
        .expect("switch on empty role");
        let a1: SetPowerAnswer = postcard::from_bytes(&r1.output).expect("decode");
        assert!(a1.changed && a1.effective && a1.role_membership.is_some());
        apply_grant_batch(&mut bed, r1.batch);

        // Repeat of desired On does not toggle or duplicate.
        let r_rep = run_at(
            &bed,
            "grant.set_power",
            ann,
            "on-steward-2",
            proj_p,
            &on_empty,
        )
        .expect("repeat on");
        let a_rep: SetPowerAnswer = postcard::from_bytes(&r_rep.output).expect("decode");
        assert!(
            !a_rep.changed && a_rep.effective && r_rep.batch.is_empty() && r_rep.acts.is_empty()
        );

        // `grant.who_may` shows empty role membership sorted by role name and no former keys.
        let who_raw = run_at(
            &bed,
            "grant.who_may",
            ann,
            "who-1",
            proj_p,
            &WhoMayArgs { verb: None },
        )
        .expect("who_may");
        assert!(
            !who_raw
                .output
                .windows(b"owner_open".len())
                .any(|w| w == b"owner_open")
        );
        let who: WhoMayAnswer = postcard::from_bytes(&who_raw.output).expect("decode");
        assert_eq!(who.acts.len(), 1);
        assert_eq!(who.acts[0].roles.len(), 1);
        assert_eq!(who.acts[0].roles[0].role, roles::STEWARD);
        assert_eq!(who.acts[0].holders.len(), 1);

        // Removing an active role without observed source ref fails closed.
        let blind_off = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::STEWARD),
            reach: Reach::At(proj_p),
            desired: DesiredPower::Off,
            observed: Vec::new(),
        };
        assert_eq!(
            word(run_at(
                &bed,
                "grant.set_power",
                ann,
                "blind-off",
                proj_p,
                &blind_off
            )),
            core_grant::words::PAYLOAD_UNREADABLE
        );

        // Removing with a stale/wrong observed reach fails closed.
        let stale_reach_off = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::STEWARD),
            reach: Reach::At(proj_p),
            desired: DesiredPower::Off,
            observed: vec![SourceRef::Role {
                role: roles::STEWARD,
                reach: Reach::Vault,
                observed_heads: Vec::new(),
            }],
        };
        assert_eq!(
            word(run_at(
                &bed,
                "grant.set_power",
                ann,
                "stale-reach",
                proj_p,
                &stale_reach_off
            )),
            core_grant::words::CONCURRENT_TAKE_BACK
        );

        // Removing with a stale revision head fails closed.
        let stale_head_off = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::STEWARD),
            reach: Reach::At(proj_p),
            desired: DesiredPower::Off,
            observed: vec![SourceRef::Role {
                role: roles::STEWARD,
                reach: Reach::At(proj_p),
                observed_heads: vec![ActId(id("old-head"))],
            }],
        };
        assert_eq!(
            word(run_at(
                &bed,
                "grant.set_power",
                ann,
                "stale-head",
                proj_p,
                &stale_head_off
            )),
            core_grant::words::CONCURRENT_TAKE_BACK
        );

        // Exact observed ref switches off cleanly, and repeating off is a no-op.
        let exact_off = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::STEWARD),
            reach: Reach::At(proj_p),
            desired: DesiredPower::Off,
            observed: vec![who.acts[0].roles[0].switch.source_ref.clone()],
        };
        let r_off = run_at(
            &bed,
            "grant.set_power",
            ann,
            "off-steward",
            proj_p,
            &exact_off,
        )
        .expect("off");
        let a_off: SetPowerAnswer = postcard::from_bytes(&r_off.output).expect("decode");
        assert!(a_off.changed && !a_off.effective && a_off.role_membership.is_none());
        apply_grant_batch(&mut bed, r_off.batch);

        let r_off2 = run_at(
            &bed,
            "grant.set_power",
            ann,
            "off-steward-2",
            proj_p,
            &exact_off,
        )
        .expect("repeat off");
        let a_off2: SetPowerAnswer = postcard::from_bytes(&r_off2.output).expect("decode");
        assert!(!a_off2.changed && !a_off2.effective && r_off2.batch.is_empty());

        // Holder ordering: stable Holder id, source kind Owner < Role < Named.
        let m_bob = give_grant(
            &mut bed,
            ann,
            "bob-member",
            Give::new(
                Holder::person(bob),
                Some(roles::MEMBER),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            ),
        );
        let on_member = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::Vault,
            desired: DesiredPower::On,
            observed: Vec::new(),
        };
        let rm = run_at(
            &bed,
            "grant.set_power",
            ann,
            "on-member",
            proj_p,
            &on_member,
        )
        .unwrap();
        apply_grant_batch(&mut bed, rm.batch);
        let on_bob = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Holder(Holder::person(bob)),
            reach: Reach::At(proj_p),
            desired: DesiredPower::On,
            observed: Vec::new(),
        };
        let rb = run_at(&bed, "grant.set_power", ann, "on-bob", proj_p, &on_bob).unwrap();
        let ab: SetPowerAnswer = postcard::from_bytes(&rb.output).unwrap();
        assert!(ab.changed && ab.effective);
        assert_eq!(ab.resulting_reasons.len(), 2);
        assert!(matches!(
            ab.resulting_reasons[0],
            PowerReason::Role {
                membership_grant,
                ..
            } if membership_grant == m_bob
        ));
        assert!(matches!(ab.resulting_reasons[1], PowerReason::Named { .. }));
        apply_grant_batch(&mut bed, rb.batch);

        // Repeat Holder On does not duplicate.
        let rb2 = run_at(&bed, "grant.set_power", ann, "on-bob-2", proj_p, &on_bob).unwrap();
        let ab2: SetPowerAnswer = postcard::from_bytes(&rb2.output).unwrap();
        assert!(!ab2.changed && rb2.batch.is_empty());
    }

    /// A non-Owner who holds `grant.give` over the whole vault (given by an Owner) sees every holder in
    /// `grant.who_may`, as an Owner does; one who holds only the act power sees only its own reasons.
    #[test]
    fn a_holder_of_grant_give_sees_every_holder_in_who_may() {
        let mut bed = test_bed_with_registered_verb();
        let ann = person("ann");
        let bob = person("bob");
        let dana = person("dana");
        bed.folded.people.admit(bob, PersonKind::Human);
        bed.folded.people.admit(dana, PersonKind::Agent);
        let (_, proj_p) = add_project(&mut bed, "proj-p", Vec::new());
        let bp = core_grant::act_power_name(TEST_VERB.as_str()).unwrap();
        give_grant(
            &mut bed,
            ann,
            "bob-bp",
            Give::new(
                Holder::person(bob),
                None,
                [bp.clone(), powers::READ].into(),
                Reach::At(proj_p),
                GrantKind::Ordinary,
            ),
        );
        give_grant(
            &mut bed,
            ann,
            "dana-give",
            Give::new(
                Holder::person(dana),
                None,
                [powers::GIVE, powers::READ].into(),
                Reach::Vault,
                GrantKind::Ordinary,
            ),
        );
        let who = |bed: &Bed, by: PersonId, act: &str| -> WhoMayAnswer {
            let raw = run_at(
                bed,
                "grant.who_may",
                by,
                act,
                proj_p,
                &WhoMayArgs {
                    verb: Some(TEST_VERB),
                },
            )
            .expect("who_may reads");
            postcard::from_bytes(&raw.output).unwrap()
        };
        let bob_sees = who(&bed, bob, "bob-who");
        assert_eq!(bob_sees.acts[0].holders.len(), 1);
        assert_eq!(bob_sees.acts[0].holders[0].holder, Holder::person(bob));
        let dana_sees = who(&bed, dana, "dana-who");
        let holders: BTreeSet<Holder> =
            dana_sees.acts[0].holders.iter().map(|h| h.holder).collect();
        assert!(
            holders.contains(&Holder::person(bob)) && holders.contains(&Holder::person(ann)),
            "the holder of grant.give sees the Owner and bob: {holders:?}"
        );
    }

    #[test]
    fn unauthorized_changes_owner_preservation_and_non_owner_read_masking() {
        let mut bed = test_bed_with_registered_verb();
        let ann = person("ann");
        let bob = person("bob");
        let carol = person("carol");
        bed.folded.people.admit(bob, PersonKind::Human);
        bed.folded.people.admit(carol, PersonKind::Human);
        let (_, proj_p) = add_project(&mut bed, "proj-p", Vec::new());

        // Give Bob the act power itself — holding an act is NOT the right to distribute it.
        let bp = core_grant::act_power_name(TEST_VERB.as_str()).unwrap();
        let bob_act = give_grant(
            &mut bed,
            ann,
            "bob-bp",
            Give::new(
                Holder::person(bob),
                None,
                [bp.clone(), powers::READ].into(),
                Reach::At(proj_p),
                GrantKind::Ordinary,
            ),
        );
        let bob_dist = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Holder(Holder::person(carol)),
            reach: Reach::At(proj_p),
            desired: DesiredPower::On,
            observed: Vec::new(),
        };
        assert_eq!(
            word(run_at(
                &bed,
                "grant.set_power",
                bob,
                "bob-gives-carol",
                proj_p,
                &bob_dist
            )),
            core_grant::words::GIVER_LACKS_POWER
        );

        // Non-Owner cannot inspect others via `grant.who_may`: sees only self (not Owner or others).
        let bob_who_raw = run_at(
            &bed,
            "grant.who_may",
            bob,
            "bob-who",
            proj_p,
            &WhoMayArgs {
                verb: Some(TEST_VERB),
            },
        )
        .expect("bob reads own standing");
        let bob_who: WhoMayAnswer = postcard::from_bytes(&bob_who_raw.output).unwrap();
        assert_eq!(bob_who.acts[0].holders.len(), 1);
        assert_eq!(bob_who.acts[0].holders[0].holder, Holder::person(bob));

        // Admin without the act power cannot distribute it.
        give_grant(
            &mut bed,
            ann,
            "carol-admin",
            Give::new(
                Holder::person(carol),
                Some(roles::ADMIN),
                BTreeSet::new(),
                Reach::At(proj_p),
                GrantKind::Ordinary,
            ),
        );
        let admin_role_on = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::At(proj_p),
            desired: DesiredPower::On,
            observed: Vec::new(),
        };
        assert_eq!(
            word(run_at(
                &bed,
                "grant.set_power",
                carol,
                "carol-role-on",
                proj_p,
                &admin_role_on
            )),
            core_grant::words::GIVER_LACKS_POWER
        );

        // Owner role and Owner structural Grant cannot be edited or switched off.
        let owner_role = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::OWNER),
            reach: Reach::Vault,
            desired: DesiredPower::Off,
            observed: Vec::new(),
        };
        assert_eq!(
            word(run_at(
                &bed,
                "grant.set_power",
                ann,
                "owner-role",
                proj_p,
                &owner_role
            )),
            core_grant::words::OWNER_BY_STRUCTURE
        );
        let ann_grant = bed.folded.grant.standing_of(&Holder::person(ann))[0].id;
        let owner_off = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Holder(Holder::person(ann)),
            reach: Reach::Vault,
            desired: DesiredPower::Off,
            observed: vec![SourceRef::Grant(ann_grant)],
        };
        assert_eq!(
            word(run_at(
                &bed,
                "grant.set_power",
                ann,
                "owner-off",
                proj_p,
                &owner_off
            )),
            core_grant::words::OWNER_BY_STRUCTURE
        );

        // Self-widening is refused (GR-4).
        let self_on = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Holder(Holder::person(ann)),
            reach: Reach::Vault,
            desired: DesiredPower::On,
            observed: Vec::new(),
        };
        assert_eq!(
            word(run_at(
                &bed,
                "grant.set_power",
                ann,
                "self-on",
                proj_p,
                &self_on
            )),
            core_grant::words::OWN_WIDENING
        );

        // Unrelated Grant ID belongs to another holder -> refused.
        let wrong_holder = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Holder(Holder::person(carol)),
            reach: Reach::At(proj_p),
            desired: DesiredPower::Off,
            observed: vec![SourceRef::Grant(bob_act)],
        };
        assert_eq!(
            word(run_at(
                &bed,
                "grant.set_power",
                ann,
                "wrong-holder",
                proj_p,
                &wrong_holder
            )),
            core_grant::words::UNKNOWN_GRANT
        );
    }

    #[test]
    fn compound_narrowing_personal_always_migrated_vault_and_remaining_reasons() {
        let mut bed = test_bed_with_registered_verb();
        let ann = person("ann");
        let bob = person("bob");
        bed.folded.people.admit(bob, PersonKind::Human);
        let (_, proj_p) = add_project(&mut bed, "proj-p", Vec::new());
        let (_, proj_q) = add_project(&mut bed, "proj-q", Vec::new());
        let bp = core_grant::act_power_name(TEST_VERB.as_str()).unwrap();
        let sk = setting_key_power(&owner_open_key(TEST_VERB.as_str()).unwrap()).unwrap();

        // Compound Grant { READ, bp } at Vault: removing bp at P narrows only bp at P, preserving READ and Q.
        let g_comp = give_grant(
            &mut bed,
            ann,
            "bob-comp",
            Give::new(
                Holder::person(bob),
                None,
                [powers::READ, bp.clone()].into(),
                Reach::Vault,
                GrantKind::Ordinary,
            ),
        );
        // Independent personal Always Grant { sk } at P.
        let g_always = give_grant(
            &mut bed,
            ann,
            "bob-always",
            Give::new(
                Holder::person(bob),
                None,
                [sk.clone()].into(),
                Reach::At(proj_p),
                GrantKind::Ordinary,
            ),
        );

        // Remove compound Grant at P only: narrows bp at P, keeps READ, returns still-effective g_always!
        let off_comp_p = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Holder(Holder::person(bob)),
            reach: Reach::At(proj_p),
            desired: DesiredPower::Off,
            observed: vec![SourceRef::Grant(g_comp)],
        };
        let r = run_at(
            &bed,
            "grant.set_power",
            ann,
            "narrow-comp-p",
            proj_p,
            &off_comp_p,
        )
        .unwrap();
        let a: SetPowerAnswer = postcard::from_bytes(&r.output).unwrap();
        assert!(a.changed && a.effective);
        assert_eq!(a.resulting_reasons.len(), 1);
        assert!(matches!(
            a.resulting_reasons[0],
            PowerReason::Named {
                grant,
                migrated: true,
                vault_wide_migrated: false,
                ..
            } if grant == g_always
        ));
        apply_grant_batch(&mut bed, r.batch);

        // g_comp is STILL Standing, STILL gives READ at P, and STILL gives bp at sibling Q!
        let (comp_after, comp_state) = bed.folded.grant.grant(&g_comp).unwrap();
        assert_eq!(comp_state, GrantState::Standing);
        assert!(comp_after.powers.contains(&powers::READ));
        let who_q: WhoMayAnswer = postcard::from_bytes(
            &run_at(
                &bed,
                "grant.who_may",
                ann,
                "who-q",
                proj_q,
                &WhoMayArgs {
                    verb: Some(TEST_VERB),
                },
            )
            .unwrap()
            .output,
        )
        .unwrap();
        assert!(
            who_q.acts[0]
                .holders
                .iter()
                .any(|h| h.holder == Holder::person(bob))
        );

        // One off on personal Always by id ends g_always cleanly.
        let off_always = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Holder(Holder::person(bob)),
            reach: Reach::At(proj_p),
            desired: DesiredPower::Off,
            observed: vec![SourceRef::Grant(g_always)],
        };
        let r2 = run_at(
            &bed,
            "grant.set_power",
            ann,
            "off-always",
            proj_p,
            &off_always,
        )
        .unwrap();
        let a2: SetPowerAnswer = postcard::from_bytes(&r2.output).unwrap();
        assert!(a2.changed && !a2.effective && a2.resulting_reasons.is_empty());
        apply_grant_batch(&mut bed, r2.batch);
        assert_eq!(
            bed.folded.grant.grant(&g_always).unwrap().1,
            GrantState::Ended
        );

        // Translated vault-wide LegacyOpeningGrant: visible in who_may and consumed in one off.
        let legacy_id = core_grant::legacy_opening_grant_id(None, &TEST_VERB, &bp, &[id("slot-1")]);
        bed.folded
            .grant
            .sync_legacy_openings(vec![LegacyOpeningGrant {
                id: legacy_id,
                verb: TEST_VERB,
                ordinary_power: powers::READ,
                branch_power: bp.clone(),
                legacy_key: owner_open_key(TEST_VERB.as_str()).unwrap(),
                giver: Giver::Person(ann),
                parent: None,
                source_ids: vec![id("slot-1")],
                state: GrantState::Standing,
            }]);
        let who_leg: WhoMayAnswer = postcard::from_bytes(
            &run_at(
                &bed,
                "grant.who_may",
                ann,
                "who-leg",
                proj_p,
                &WhoMayArgs {
                    verb: Some(TEST_VERB),
                },
            )
            .unwrap()
            .output,
        )
        .unwrap();
        let bob_leg = who_leg.acts[0]
            .holders
            .iter()
            .find(|h| h.holder == Holder::person(bob))
            .expect("bob eligible through legacy vault opening");
        assert!(bob_leg.reasons.iter().any(|r| matches!(
            r,
            PowerReason::Named {
                grant,
                migrated: true,
                vault_wide_migrated: true,
                ..
            } if *grant == legacy_id
        )));

        let off_leg = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::MigratedVault(legacy_id),
            reach: Reach::Vault,
            desired: DesiredPower::Off,
            observed: vec![SourceRef::Grant(legacy_id)],
        };
        let r3 = run_at(
            &bed,
            "grant.set_power",
            ann,
            "off-legacy",
            super::super::vault_place(),
            &off_leg,
        )
        .unwrap();
        let a3: SetPowerAnswer = postcard::from_bytes(&r3.output).unwrap();
        assert!(a3.changed && !a3.effective && a3.resulting_reasons.is_empty());
        apply_grant_batch(&mut bed, r3.batch);
        assert!(
            bed.folded
                .grant
                .is_legacy_opening_closed_for_verb(&TEST_VERB)
        );
    }

    #[test]
    fn parent_vs_sibling_containment_and_invalid_project_rejection() {
        let mut bed = test_bed_with_registered_verb();
        let ann = person("ann");
        let bob = person("bob");
        bed.folded.people.admit(bob, PersonKind::Human);
        let (parent_id, parent_place) = add_project(&mut bed, "parent", Vec::new());
        let (_, child_place) = add_project(&mut bed, "child", vec![parent_id]);
        let (_, sibling_place) = add_project(&mut bed, "sibling", Vec::new());

        give_grant(
            &mut bed,
            ann,
            "bob-member",
            Give::new(
                Holder::person(bob),
                Some(roles::MEMBER),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            ),
        );

        // Turn Member ON at Parent: reaches Parent and Child, NOT Sibling.
        let on_parent = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::At(parent_place),
            desired: DesiredPower::On,
            observed: Vec::new(),
        };
        let r = run_at(
            &bed,
            "grant.set_power",
            ann,
            "on-parent",
            parent_place,
            &on_parent,
        )
        .unwrap();
        apply_grant_batch(&mut bed, r.batch);

        let who_child: WhoMayAnswer = postcard::from_bytes(
            &run_at(
                &bed,
                "grant.who_may",
                ann,
                "who-child",
                child_place,
                &WhoMayArgs {
                    verb: Some(TEST_VERB),
                },
            )
            .unwrap()
            .output,
        )
        .unwrap();
        assert!(
            who_child.acts[0]
                .holders
                .iter()
                .any(|h| h.holder == Holder::person(bob))
        );
        let inherited_ref = who_child.acts[0].roles[0].switch.source_ref.clone();

        let who_sib: WhoMayAnswer = postcard::from_bytes(
            &run_at(
                &bed,
                "grant.who_may",
                ann,
                "who-sib",
                sibling_place,
                &WhoMayArgs {
                    verb: Some(TEST_VERB),
                },
            )
            .unwrap()
            .output,
        )
        .unwrap();
        assert!(
            !who_sib.acts[0]
                .holders
                .iter()
                .any(|h| h.holder == Holder::person(bob))
        );

        // Override Member OFF at Child alone using observed Parent ref: Child off, Parent still on!
        let off_child = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::At(child_place),
            desired: DesiredPower::Off,
            observed: vec![inherited_ref],
        };
        let r_off = run_at(
            &bed,
            "grant.set_power",
            ann,
            "off-child",
            child_place,
            &off_child,
        )
        .unwrap();
        apply_grant_batch(&mut bed, r_off.batch);

        let who_child2: WhoMayAnswer = postcard::from_bytes(
            &run_at(
                &bed,
                "grant.who_may",
                ann,
                "who-child-2",
                child_place,
                &WhoMayArgs {
                    verb: Some(TEST_VERB),
                },
            )
            .unwrap()
            .output,
        )
        .unwrap();
        assert!(
            !who_child2.acts[0]
                .holders
                .iter()
                .any(|h| h.holder == Holder::person(bob))
        );

        let who_parent: WhoMayAnswer = postcard::from_bytes(
            &run_at(
                &bed,
                "grant.who_may",
                ann,
                "who-parent",
                parent_place,
                &WhoMayArgs {
                    verb: Some(TEST_VERB),
                },
            )
            .unwrap()
            .output,
        )
        .unwrap();
        assert!(
            who_parent.acts[0]
                .holders
                .iter()
                .any(|h| h.holder == Holder::person(bob))
        );

        // Unknown / bogus Project ID is refused.
        let fake_place = core_project::revision::place_of(
            ProjectId(id("fake")),
            super::super::vault_place().world,
        );
        let on_fake = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::At(fake_place),
            desired: DesiredPower::On,
            observed: Vec::new(),
        };
        assert_eq!(
            word(run_at(
                &bed,
                "grant.set_power",
                ann,
                "on-fake",
                parent_place,
                &on_fake
            )),
            core_project::words::UNKNOWN_PROJECT
        );

        // Facet inside a Project is refused as a Project switch reach.
        let facet_place = Place {
            facet: Axis::One(id("facet-1")),
            ..parent_place
        };
        let on_facet = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::At(facet_place),
            desired: DesiredPower::On,
            observed: Vec::new(),
        };
        assert_eq!(
            word(run_at(
                &bed,
                "grant.set_power",
                ann,
                "on-facet",
                parent_place,
                &on_facet
            )),
            core_grant::words::PAYLOAD_UNREADABLE
        );
    }

    #[test]
    fn proposals_expired_paused_and_closed_shipped_defaults_after_rejoin_and_replay() {
        let mut bed = test_bed_with_registered_verb();
        let ann = person("ann");
        let agent = person("agent");
        let bob = person("bob");
        bed.folded.people.admit(agent, PersonKind::Agent);
        bed.folded.people.admit(bob, PersonKind::Human);
        let bp = core_grant::act_power_name(TEST_VERB.as_str()).unwrap();
        let vp = super::super::vault_place();

        // Proposal Grant is NEVER presented as permission.
        give_grant(
            &mut bed,
            ann,
            "agent-prop",
            Give::new(
                Holder::person(agent),
                None,
                [bp.clone()].into(),
                Reach::Vault,
                GrantKind::Proposal {
                    end: core_decls::grant::EndChoice::Never,
                },
            ),
        );
        // Expired Grant is NEVER presented as permission.
        let exp_at = Moment(bed.at + 5);
        give_grant(
            &mut bed,
            ann,
            "bob-exp",
            Give::new(
                Holder::person(bob),
                None,
                [bp.clone()].into(),
                Reach::Vault,
                GrantKind::OrdinaryEnding {
                    end: core_decls::grant::EndChoice::At(exp_at),
                },
            ),
        );
        bed.at += 20;
        let who: WhoMayAnswer = postcard::from_bytes(
            &run_at(
                &bed,
                "grant.who_may",
                ann,
                "who-none",
                vp,
                &WhoMayArgs {
                    verb: Some(TEST_VERB),
                },
            )
            .unwrap()
            .output,
        )
        .unwrap();
        assert_eq!(who.acts[0].holders.len(), 1);
        assert_eq!(who.acts[0].holders[0].holder, Holder::person(ann));

        // Paused agent Grant is NEVER presented as permission; ordinary eligibility is separate.
        let agent_bp = give_grant(
            &mut bed,
            ann,
            "agent-bp-active",
            Give::new(
                Holder::person(agent),
                None,
                [bp.clone()].into(),
                Reach::Vault,
                GrantKind::Ordinary,
            ),
        );
        let desc_now = bed.facts().act_power_descriptor(&TEST_VERB).unwrap();
        let chain_vp = ParentChain::alone(vp);
        let paused_reasons = holder_reasons_at(
            &bed.folded,
            &bed.tables.keys,
            &desc_now,
            Holder::person(agent),
            &Reach::At(vp),
            &chain_vp,
            bed.machine,
            Times {
                recording: Moment(200),
                authority: Moment(200),
            },
            &Value::Int(50),
            &|id| (*id == agent_bp).then_some(Moment(100)),
            None,
        );
        assert!(
            paused_reasons.is_empty(),
            "paused agent grant must not appear"
        );
        let active_reasons = holder_reasons_at(
            &bed.folded,
            &bed.tables.keys,
            &desc_now,
            Holder::person(agent),
            &Reach::At(vp),
            &chain_vp,
            bed.machine,
            Times {
                recording: Moment(120),
                authority: Moment(120),
            },
            &Value::Int(50),
            &|id| (*id == agent_bp).then_some(Moment(100)),
            None,
        );
        assert_eq!(active_reasons.len(), 1);
        // Agent holds branch_power but NOT ordinary_power (grant.read) -> ordinary_eligible is false.
        let who_sep: WhoMayAnswer = postcard::from_bytes(
            &run_at(
                &bed,
                "grant.who_may",
                ann,
                "who-sep",
                vp,
                &WhoMayArgs {
                    verb: Some(TEST_VERB),
                },
            )
            .unwrap()
            .output,
        )
        .unwrap();
        let agent_row = who_sep.acts[0]
            .holders
            .iter()
            .find(|h| h.holder == Holder::person(agent))
            .expect("agent holds branch power");
        assert!(!agent_row.ordinary_eligible);
        assert_eq!(who_sep.acts[0].ordinary_power, powers::READ);

        // Shipped role default turned Off stays closed after member put-out + rejoin + replay from rows.
        let desc_with_default = bed
            .facts()
            .act_power_descriptor(&TEST_VERB)
            .unwrap()
            .with_role_defaults([roles::MEMBER].into())
            .unwrap();
        give_grant(
            &mut bed,
            ann,
            "bob-mem-1",
            Give::new(
                Holder::person(bob),
                Some(roles::MEMBER),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            ),
        );
        let snap1 = bed.store.snapshot();
        let facts1 = CoreFacts {
            grant_basis: bed.grant_basis(ann),
            ..bed.facts()
        };
        let mut cx = bed.cx(ann, "who-def");
        cx.place = vp;
        let chain = ParentChain::alone(vp);
        let before = build_who_may_answer(
            &cx,
            &snap1,
            &facts1,
            &chain,
            std::slice::from_ref(&desc_with_default),
        );
        assert_eq!(before.acts[0].roles.len(), 1);
        assert!(before.acts[0].roles[0].from_default);
        assert!(
            before.acts[0]
                .holders
                .iter()
                .any(|h| h.holder == Holder::person(bob))
        );

        // Switch off the shipped default using its observed ref.
        let off_def = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::Vault,
            desired: DesiredPower::Off,
            observed: vec![before.acts[0].roles[0].switch.source_ref.clone()],
        };
        let off_ans =
            set_power_for_descriptor(&cx, &snap1, &facts1, ann, &desc_with_default, &off_def)
                .unwrap();
        apply_grant_batch(&mut bed, off_ans.batch);

        // Simulate member put-out + rejoin + fresh role membership + replay from stored rows.
        bed.folded.people.put_out(&bob);
        bed.folded.people.admit(bob, PersonKind::Human);
        give_grant(
            &mut bed,
            ann,
            "bob-mem-rejoin",
            Give::new(
                Holder::person(bob),
                Some(roles::MEMBER),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            ),
        );
        let (replayed, _) = core_grant::rows::part_from_rows(&bed.store.snapshot());
        bed.folded.grant = replayed.into();
        bed.folded
            .grant
            .import_role_table(&core_grant::default_role_table());
        let snap2 = bed.store.snapshot();
        let facts2 = CoreFacts {
            grant_basis: bed.grant_basis(ann),
            ..bed.facts()
        };
        let after = build_who_may_answer(
            &cx,
            &snap2,
            &facts2,
            &chain,
            std::slice::from_ref(&desc_with_default),
        );
        assert!(after.acts[0].roles.is_empty());
        assert!(
            !after.acts[0]
                .holders
                .iter()
                .any(|h| h.holder == Holder::person(bob))
        );
    }

    #[test]
    fn authority_clock_governs_expiring_take_back_on_mutating_and_noop_off_paths() {
        let mut bed = test_bed_with_registered_verb();
        let ann = person("ann");
        let bob = person("bob");
        let carol = person("carol");
        let dave = person("dave");
        bed.folded.people.admit(bob, PersonKind::Human);
        bed.folded.people.admit(carol, PersonKind::Human);
        bed.folded.people.admit(dave, PersonKind::Human);
        let (parent_id, parent_place) = add_project(&mut bed, "clock-parent", Vec::new());
        let (_, child_place) = add_project(&mut bed, "clock-child", vec![parent_id]);
        let bp = core_grant::act_power_name(TEST_VERB.as_str()).unwrap();

        let g_live = give_grant(
            &mut bed,
            ann,
            "bob-live",
            Give::new(
                Holder::person(bob),
                None,
                [bp.clone()].into(),
                Reach::At(child_place),
                GrantKind::Ordinary,
            ),
        );
        let g_ended = give_grant(
            &mut bed,
            ann,
            "bob-ended",
            Give::new(
                Holder::person(bob),
                None,
                [bp].into(),
                Reach::At(child_place),
                GrantKind::Ordinary,
            ),
        );
        let tb_ended = run_at(
            &bed,
            "grant.take_back",
            ann,
            "end-bob-ended",
            child_place,
            &TakeBack { grant: g_ended },
        )
        .expect("end g_ended");
        apply_grant_batch(&mut bed, tb_ended.batch);

        let expiry = Moment(bed.at + 50);
        let before_expiry = Moment(expiry.0 - 10);
        let after_expiry = Moment(expiry.0 + 10);
        give_grant(
            &mut bed,
            ann,
            "carol-expiring-take-back",
            Give::new(
                Holder::person(carol),
                None,
                [powers::TAKE_BACK, powers::ASSIGN_ROLE].into(),
                Reach::At(parent_place),
                GrantKind::OrdinaryEnding {
                    end: core_decls::grant::EndChoice::At(expiry),
                },
            ),
        );

        let run_with_clocks =
            |bed: &Bed, act: &str, recording: Moment, authority: Moment, a: &SetPowerArgs| {
                let v = verb("grant.set_power");
                let snapshot = bed.store.snapshot();
                let facts = CoreFacts {
                    times: Times {
                        recording,
                        authority,
                    },
                    grant_basis: bed.grant_basis(carol),
                    ..bed.facts()
                };
                let mut cx = bed.cx(carol, act);
                cx.place = parent_place;
                cx.at = recording;
                (v.run)(&cx, &snapshot, &frame(a), &facts)
            };

        let noop_empty = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Holder(Holder::person(dave)),
            reach: Reach::At(parent_place),
            desired: DesiredPower::Off,
            observed: Vec::new(),
        };
        let noop_ended = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Holder(Holder::person(bob)),
            reach: Reach::At(parent_place),
            desired: DesiredPower::Off,
            observed: vec![SourceRef::Grant(g_ended)],
        };
        let mutating_live = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Holder(Holder::person(bob)),
            reach: Reach::At(parent_place),
            desired: DesiredPower::Off,
            observed: vec![SourceRef::Grant(g_live)],
        };
        let noop_role = SetPowerArgs {
            verb: TEST_VERB,
            target: SwitchTarget::Role(roles::MEMBER),
            reach: Reach::At(parent_place),
            desired: DesiredPower::Off,
            observed: Vec::new(),
        };

        // Recording clock before expiry, authority clock after expiry: all paths MUST refuse.
        assert_eq!(
            word(run_with_clocks(
                &bed,
                "exp-noop-empty",
                before_expiry,
                after_expiry,
                &noop_empty
            )),
            core_grant::words::NOT_YOURS_TO_TAKE_BACK
        );
        assert_eq!(
            word(run_with_clocks(
                &bed,
                "exp-noop-ended",
                before_expiry,
                after_expiry,
                &noop_ended
            )),
            core_grant::words::NOT_YOURS_TO_TAKE_BACK
        );
        assert_eq!(
            word(run_with_clocks(
                &bed,
                "exp-mut-live",
                before_expiry,
                after_expiry,
                &mutating_live
            )),
            core_grant::words::NOT_YOURS_TO_TAKE_BACK
        );
        assert_eq!(
            word(run_with_clocks(
                &bed,
                "exp-noop-role",
                before_expiry,
                after_expiry,
                &noop_role
            )),
            core_grant::words::GIVER_LACKS_POWER
        );
        assert_eq!(
            bed.folded.grant.grant(&g_live).unwrap().1,
            GrantState::Standing
        );

        // Recording clock after expiry, authority clock before expiry: all paths MUST succeed.
        let r_empty = run_with_clocks(
            &bed,
            "ok-noop-empty",
            after_expiry,
            before_expiry,
            &noop_empty,
        )
        .expect("NoOp empty observed succeeds on authority clock");
        let a_empty: SetPowerAnswer = postcard::from_bytes(&r_empty.output).unwrap();
        assert!(!a_empty.changed && r_empty.batch.is_empty());

        let r_ended = run_with_clocks(
            &bed,
            "ok-noop-ended",
            after_expiry,
            before_expiry,
            &noop_ended,
        )
        .expect("NoOp ended Grant succeeds on authority clock");
        let a_ended: SetPowerAnswer = postcard::from_bytes(&r_ended.output).unwrap();
        assert!(!a_ended.changed && r_ended.batch.is_empty());

        let r_role = run_with_clocks(
            &bed,
            "ok-noop-role",
            after_expiry,
            before_expiry,
            &noop_role,
        )
        .expect("NoOp role Off succeeds on authority clock");
        let a_role: SetPowerAnswer = postcard::from_bytes(&r_role.output).unwrap();
        assert!(!a_role.changed && r_role.batch.is_empty());

        let r_live = run_with_clocks(
            &bed,
            "ok-mut-live",
            after_expiry,
            before_expiry,
            &mutating_live,
        )
        .expect("mutating child TakeBack from parent reach succeeds on authority clock");
        let a_live: SetPowerAnswer = postcard::from_bytes(&r_live.output).unwrap();
        assert!(a_live.changed && !a_live.effective);
        apply_grant_batch(&mut bed, r_live.batch);
        assert_eq!(
            bed.folded.grant.grant(&g_live).unwrap().1,
            GrantState::Ended
        );
    }
}
