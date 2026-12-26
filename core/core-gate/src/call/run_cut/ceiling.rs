//! Frozen launch-time ceiling for narrowed agent runs (not authorization).
//!
//! At each launch layer, freezes the launch-time effective grants of starter and agent at their
//! actual reaches (allowed power/reach cells from installed catalogue with eligible base grants,
//! narrower exceptions, line maxima, and reader restrictions), together with launch-time project
//! ancestry, installed pack pins, agent machine reach, Check-in mode/guard settings, and
//! owner-open settings. No content materialization and no Cartesian product of independent verb
//! and place unions.
//!
//! Coverage must hold BOTH at launch (via this frozen ceiling) AND live now (via ordinary Grant
//! and Check-in judgement): post-launch widenings are refused `gate.run_narrowed`, while a later
//! loss fails live judgement immediately with its ordinary reason (such as `grant.missing_power`).

use crate::judge;
use crate::types::{Origin, ReadState};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::mode::{Mode, ModeRow, ModeRows, shipped_role_defaults};
use core_checkin::{GuardedEffect, guards_off_in};
use core_decls::grant::Holder;
use core_decls::setting::Value;
use core_gate_read::carry::RUN_NARROWED_WHY;
use core_gate_read::carry::words::RUN_NARROWED;
use core_gate_read::view::run_sight::FrozenReader;
use core_grant::judge::is_owner_grant;
use core_grant::{AgentReach, Allowed, Grant, GrantPart, KEY_ROLE_TABLE, Reach, RoleTable};
use core_machine::MachineId;
use core_machine::naming::agent_reach;
use core_pack_api::{Pin, VerbDecl};
use core_project::ProjectId;
use core_rows::scope::{Axis, Moment, Place, Sight};
use core_rows::store::View;
use core_scope::ParentChain;
use core_setting::{ReadAt, SettingPlace, ValueRow, value_in_force};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn narrowed() -> Refusal {
    Refusal::new(RUN_NARROWED, RUN_NARROWED_WHY)
}

/// One frozen launch-time layer ceiling.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LaunchCeiling {
    /// Installed pack pins in force at launch (`pack_name -> Pin`).
    pub(crate) pins: BTreeMap<Name, Pin>,
    /// Launch-time project ancestry (`project_id -> ancestor places`, from `core_project::parent_chain`).
    pub(crate) project_ancestors: BTreeMap<Id, Vec<Place>>,
    /// Per-holder frozen grant ceilings (starter and agent, deduplicated).
    pub(crate) holders: Vec<HolderCeiling>,
    /// Launch-time GR-8 machine agent reach on this machine for starter/agent (`Acts` vs `Proposes`).
    pub(crate) agent_reach: AgentReach,
    /// Launch-time authority moment.
    pub(crate) frozen_at: Moment,
    /// Installed verbs whose `owner_open_key` was `true` in force at launch.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) owner_open_allowed: BTreeSet<Name>,
    /// Launch-time Check-in mode rows (small policy metadata, never content).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) mode_rows: Vec<ModeRow>,
    #[serde(default)]
    pub(crate) mode_unreadable: usize,
    /// Guarded effects whose switch setting was turned OFF at vault level at launch.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) guards_off_vault: BTreeSet<GuardedEffect>,
    /// Place-specific guard switch overrides at launch (`(place, effect, is_off)`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) guard_overrides: Vec<(Place, GuardedEffect, bool)>,
    /// Frozen grant cells of every pack installed at launch (never added to `RunSight` readers).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) pack_cells: BTreeMap<Name, Vec<PowerCell>>,
    /// This machine's id at launch and its frozen grant cells (never added to `RunSight` readers).
    pub(crate) machine: Id,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) machine_cells: Vec<PowerCell>,
}

/// Frozen grant cells and reader scope for one holder at launch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HolderCeiling {
    pub(crate) holder: Holder,
    /// Standing grants of this holder at launch, each frozen with its exact reach chain, resolved
    /// powers (from grant + launch-time role table + role presets), narrower exceptions, base
    /// grant ids, and line maxima.
    pub(crate) cells: Vec<PowerCell>,
    /// Launch-time standing roles of this holder (used to prevent post-launch role Check-in widening).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) roles: BTreeSet<Name>,
    /// True when this holder stood as Owner at launch.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) is_owner: bool,
    /// Launch-time frozen reader scope + room/thread roster sights.
    pub(crate) reader: FrozenReader,
}

/// One effective standing grant (possibly a delegate chain) frozen at launch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PowerCell {
    /// Eligible base grant id (the leaf standing grant id that live `Allowed` cites).
    pub(crate) base_grant: Id,
    /// Every reach along the grant (and its delegate ancestors) that must reach the target place
    /// under launch-time `project_ancestors`.
    pub(crate) reaches: Vec<Reach>,
    /// True if this cell comes from a standing Owner grant (covers every launch-time power).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) is_owner: bool,
    /// True if this cell comes from a `GrantKind::Proposal` grant (cannot cover a non-proposal write).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) is_proposal: bool,
    /// Exact powers allowed by this cell at launch (empty when `is_owner` is true).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) powers: BTreeSet<Name>,
    /// Narrower exceptions `(at, removed_powers)` from this grant and its delegate ancestors.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) narrowings: Vec<(Reach, BTreeSet<Name>)>,
    /// Line spending maxima frozen from this grant at launch.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) line_maxima: BTreeMap<Id, u64>,
    /// Narrower place-specific role-table overrides where a power in `powers` was NOT in the role.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) role_removed_at: Vec<(Place, BTreeSet<Name>)>,
    /// Launch-time place-specific role-table overrides where a power was added at a sub-place only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) role_added_at: Vec<(Place, BTreeSet<Name>)>,
}

impl LaunchCeiling {
    /// Freezes the launch-time ceiling for `starter` and `agent` from `read`.
    pub(crate) fn freeze(
        read: &ReadState,
        starter: Holder,
        agent: Holder,
        pack: Option<&Name>,
    ) -> Result<LaunchCeiling, Refusal> {
        let pins = read
            .tables
            .pins
            .iter()
            .map(|p| (p.name.clone(), p.clone()))
            .collect();
        let project_ancestors = freeze_project_ancestors(read);
        let role_places = role_override_places(read);
        let descriptors: Vec<core_grant::ActPowerDescriptor> = read
            .folded
            .active_act_power_descriptors(&read.tables)
            .collect();
        let pause_vault = pause_setting_at(read, &ParentChain::default())?;
        let mut target_holders = vec![starter];
        if agent != starter {
            target_holders.push(agent);
        }
        let mut holders = Vec::with_capacity(target_holders.len());
        for holder in &target_holders {
            holders.push(freeze_holder(
                read,
                *holder,
                &role_places,
                &descriptors,
                &project_ancestors,
                &pause_vault,
            )?);
        }
        let _ = pack;
        let mut pack_cells = BTreeMap::new();
        for pin in &read.tables.pins {
            if pin.name == core_pack::CORE {
                continue;
            }
            let ph = core_decls::grant::pack_holder(&pin.name);
            let mut cells = Vec::new();
            for grant in read.folded.grant.standing_of(&ph) {
                if let Some(cell) = freeze_grant_cell(
                    read,
                    grant,
                    &role_places,
                    &descriptors,
                    &project_ancestors,
                    &pause_vault,
                )? {
                    cells.push(cell);
                }
            }
            pack_cells.insert(pin.name.clone(), cells);
        }
        let machine = read.machine;
        let mh = Holder::machine(machine);
        let mut machine_cells = Vec::new();
        for grant in read.folded.grant.standing_of(&mh) {
            if let Some(cell) = freeze_grant_cell(
                read,
                grant,
                &role_places,
                &descriptors,
                &project_ancestors,
                &pause_vault,
            )? {
                machine_cells.push(cell);
            }
        }
        let agent_reach = freeze_agent_reach(read, &target_holders);
        let owner_open_allowed = freeze_owner_open(read);
        let modes = core_checkin::read_mode_rows(&read.snapshot);
        let (guards_off_vault, guard_overrides) = freeze_guard_switches(read);
        Ok(LaunchCeiling {
            pins,
            project_ancestors,
            holders,
            agent_reach,
            frozen_at: read.times.authority,
            owner_open_allowed,
            mode_rows: modes.rows,
            mode_unreadable: modes.unreadable,
            guards_off_vault,
            guard_overrides,
            pack_cells,
            machine,
            machine_cells,
        })
    }

    /// Returns all frozen readers in this launch layer (for `RunSight`).
    pub(crate) fn frozen_readers(&self) -> Vec<FrozenReader> {
        self.holders.iter().map(|h| h.reader.clone()).collect()
    }

    /// Checks that an already-live-allowed act (its pack pin, holder power/reach/base-grant,
    /// fill on-the-way power/reach, machine naming, and line maxima) was ALSO covered at launch.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn admit_act(
        &self,
        read: &ReadState,
        owner: &Name,
        verb: &VerbDecl,
        origin: &Origin,
        power: &judge::Power,
        allowed: &Allowed,
        money: &judge::Money,
    ) -> Result<(), Refusal> {
        self.check_pack_pin(read, owner)?;
        if let Origin::Nested {
            fills: Some(fill), ..
        } = origin
        {
            self.check_pack_pin(read, &fill.by_pack)?;
        }
        if verb.is_write()
            && self.agent_reach == AgentReach::Proposes
            && power.agent == core_machine::AgentReach::Acts
        {
            return Err(narrowed());
        }
        let require_non_proposal = verb.is_write() && !power.is_proposal_grant();
        self.check_holders_power(read, origin, power, allowed, money, require_non_proposal)
    }

    /// Checks that a write allowed to proceed without asking (`Waits::Go`) was NOT opened solely
    /// by post-launch wider Check-in mode rows, roles, Owner standing, or guard-switch settings.
    pub(crate) fn admit_wait(
        &self,
        facts: &judge::WaitFacts,
        power: &judge::Power,
        wait: &judge::Waits,
    ) -> Result<(), Refusal> {
        let judge::Waits::Go(basis) = wait else {
            return Ok(());
        };
        if facts.act.reads_only {
            return Ok(());
        }
        let actor_holder = Holder::person(facts.actor.person);
        let mut frozen_actor = facts.actor.clone();
        if let Some(hc) = self.holders.iter().find(|h| h.holder == actor_holder) {
            frozen_actor.role = facts
                .actor
                .role
                .as_ref()
                .filter(|r| hc.roles.contains(*r))
                .cloned();
            frozen_actor.is_owner = facts.actor.is_owner && hc.is_owner;
        }
        let frozen_chain = self.chain_for(&power.place);
        let mode_rows = ModeRows {
            rows: self.mode_rows.clone(),
            unreadable: self.mode_unreadable,
        };
        let defaults = shipped_role_defaults();
        let guarded = facts.act.guarded(frozen_actor.kind);
        let frozen_off =
            if !guarded.is_empty() || matches!(basis, core_checkin::GoBasis::GuardOff(_)) {
                self.guards_off_at(&power.place, &frozen_chain)
            } else {
                BTreeSet::new()
            };
        let mut mode = facts.mode_in_force_with_guards_off(
            &mode_rows,
            &defaults,
            &frozen_actor,
            &frozen_chain,
            &frozen_off,
        );
        if self.agent_reach == AgentReach::Proposes {
            mode.mode = Mode::AlwaysAsk;
        }
        match basis {
            core_checkin::GoBasis::Read
            | core_checkin::GoBasis::ItsOwnData
            | core_checkin::GoBasis::OwnDataYes => {}
            core_checkin::GoBasis::StandingRow(row_id) => {
                if self.agent_reach == AgentReach::Proposes
                    || !self.mode_rows.iter().any(|r| r.id == *row_id)
                {
                    return Err(narrowed());
                }
            }
            core_checkin::GoBasis::ModelSure => {
                if mode.mode == Mode::AlwaysAsk {
                    return Err(narrowed());
                }
            }
            core_checkin::GoBasis::OwnerOwnAct(_) => {
                if !frozen_actor.is_owner {
                    return Err(narrowed());
                }
            }
            core_checkin::GoBasis::GuardOff(effects) => {
                if effects.iter().any(|g| !frozen_off.contains(g)) {
                    return Err(narrowed());
                }
            }
            core_checkin::GoBasis::NeverAskByRow(row_ids) => {
                if mode.mode != Mode::NeverAsk
                    || row_ids
                        .iter()
                        .any(|id| !self.mode_rows.iter().any(|r| r.id == *id))
                {
                    return Err(narrowed());
                }
            }
            core_checkin::GoBasis::GuardGranted(_) => {
                if mode.mode != Mode::NeverAsk {
                    return Err(narrowed());
                }
            }
            core_checkin::GoBasis::NeverAsk { .. } | core_checkin::GoBasis::StandingGrant => {
                if mode.mode != Mode::NeverAsk {
                    return Err(narrowed());
                }
            }
        }
        if !guarded.is_empty() && !frozen_actor.is_owner {
            for g in guarded {
                if !frozen_off.contains(&g) && !facts.granted.contains(&g) {
                    return Err(narrowed());
                }
            }
        }
        Ok(())
    }

    fn check_pack_pin(&self, read: &ReadState, pack: &Name) -> Result<(), Refusal> {
        if *pack == core_pack::CORE {
            return Ok(());
        }
        let Some(frozen_pin) = self.pins.get(pack) else {
            return Err(narrowed());
        };
        let live_pin = read.tables.pins.iter().find(|p| p.name == *pack);
        if live_pin != Some(frozen_pin) {
            return Err(narrowed());
        }
        Ok(())
    }

    fn cells_for(&self, holder: &Holder) -> Option<&[PowerCell]> {
        if let Some(h) = self.holders.iter().find(|h| h.holder == *holder) {
            return Some(h.cells.as_slice());
        }
        if let Some((_, c)) = self
            .pack_cells
            .iter()
            .find(|(pname, _)| core_decls::grant::pack_holder(pname) == *holder)
        {
            return Some(c.as_slice());
        }
        if *holder == Holder::machine(self.machine) {
            return Some(self.machine_cells.as_slice());
        }
        None
    }

    fn check_holders_power(
        &self,
        read: &ReadState,
        origin: &Origin,
        power: &judge::Power,
        allowed: &Allowed,
        money: &judge::Money,
        require_non_proposal: bool,
    ) -> Result<(), Refusal> {
        // Always check the primary asked holders (all callers for normal acts; filler pack for fills).
        self.check_asked_against(
            read,
            &power.asked,
            &power.power,
            &power.reach,
            power,
            allowed,
            money,
            require_non_proposal,
        )?;
        // For fills, ALSO check every on-the-way holder's on-the-way power/reach AND packs-on-the-way reach.
        if let Origin::Nested {
            fills: Some(fill), ..
        } = origin
        {
            let way = power.on_the_way.as_ref().unwrap_or(&fill.on_the_way);
            self.check_asked_against(
                read,
                &way.asked,
                &way.power,
                &way.reach,
                power,
                allowed,
                money,
                require_non_proposal,
            )?;
            let filler = power.asked.first();
            for pack in power
                .holders
                .iter()
                .filter(|h| h.kind == core_decls::grant::HolderKind::Pack && Some(*h) != filler)
            {
                let Some(cells) = self.cells_for(pack) else {
                    return Err(narrowed());
                };
                if !cells.is_empty()
                    && !cells.iter().any(|c| {
                        c.reaches
                            .iter()
                            .all(|r| reach_covers(r, &power.reach, &self.project_ancestors))
                    })
                {
                    return Err(narrowed());
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn check_asked_against(
        &self,
        read: &ReadState,
        asked: &[Holder],
        check_power: &Name,
        check_reach: &Reach,
        power: &judge::Power,
        allowed: &Allowed,
        money: &judge::Money,
        require_non_proposal: bool,
    ) -> Result<(), Refusal> {
        let live_table = RoleTable::read(&power.role_table);
        let act_desc = judge::act_power_descriptor_for_power(read, check_power);
        let pause_live = pause_setting_at(read, &power.chain).unwrap_or(Value::Absent);
        for holder in asked {
            let Some(cells) = self.cells_for(holder) else {
                return Err(narrowed());
            };
            if allowed
                .under
                .iter()
                .any(|u| u.holder == *holder && matches!(u.basis, core_grant::Basis::Itself))
            {
                continue;
            }
            let cited: BTreeSet<Id> = allowed
                .under
                .iter()
                .filter(|u| u.holder == *holder)
                .filter_map(|u| u.basis.grant().map(|g| g.0))
                .collect();
            let mut matched = false;
            for cell in cells {
                if (require_non_proposal && cell.is_proposal)
                    || !cell.covers(check_power, check_reach, &self.project_ancestors)
                {
                    continue;
                }
                if check_line_maxima(cell, money).is_err() {
                    continue;
                }
                if cited.contains(&cell.base_grant) {
                    matched = true;
                    break;
                }
                // Live `holds_at` returns the first matching Grant in `GrantId` order; if a newer
                // post-launch Grant sorted before this launch-time Grant, prove this launch-time
                // Grant ALSO still stands, is unpaused, and covers `(check_power, check_reach)` live!
                let gid = core_grant::GrantId(cell.base_grant);
                let direct_owner_eligible = matches!(
                    power.act_power_route,
                    Some(crate::judge::ActPowerJudgedRoute::Direct {
                        direct_owner_eligible: true,
                    })
                );
                let live_ok = live_grant_covers(
                    read,
                    gid,
                    holder,
                    check_power,
                    check_reach,
                    &power.chain,
                    act_desc.as_ref(),
                    live_table.as_ref(),
                    &pause_live,
                    require_non_proposal,
                    direct_owner_eligible,
                );
                if !live_ok {
                    continue;
                }
                matched = true;
                break;
            }
            if !matched {
                return Err(narrowed());
            }
        }
        Ok(())
    }

    fn chain_for(&self, place: &Place) -> ParentChain {
        let mut ancestors = Vec::new();
        if let Axis::One(proj) = place.project
            && let Some(places) = self.project_ancestors.get(&proj)
        {
            for (idx, p) in places.iter().enumerate() {
                ancestors.push((idx as u32, *p));
            }
        }
        ParentChain { ancestors }
    }

    fn guards_off_at(&self, place: &Place, chain: &ParentChain) -> BTreeSet<GuardedEffect> {
        let mut off = self.guards_off_vault.clone();
        // Walk from farthest ancestor to nearest place so more specific launch overrides win.
        let mut ordered: Vec<Place> = chain.ancestors.iter().rev().map(|(_, p)| *p).collect();
        if !ordered.contains(place) {
            ordered.push(*place);
        }
        for step in &ordered {
            for (at, eff, is_off) in &self.guard_overrides {
                if step.is_inside(at) {
                    if *is_off {
                        off.insert(*eff);
                    } else {
                        off.remove(eff);
                    }
                }
            }
        }
        off
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn live_grant_covers(
    read: &ReadState,
    gid: core_grant::GrantId,
    holder: &Holder,
    check_power: &Name,
    check_reach: &Reach,
    chain: &ParentChain,
    act_desc: Option<&core_grant::ActPowerDescriptor>,
    live_table: Result<&RoleTable, &Refusal>,
    pause_live: &Value,
    require_non_proposal: bool,
    direct_owner_eligible: bool,
) -> bool {
    if let Some(desc) = act_desc {
        let single = BTreeSet::from([gid]);
        let query = core_grant::ActPowerQuery {
            descriptor: desc,
            holder: *holder,
            reach: check_reach,
            chain,
            route: core_grant::ActPowerRoute::Direct {
                direct_owner_eligible,
                machine_reach: core_grant::AgentReach::Acts,
                run_grants: Some(&single),
            },
            context: core_grant::ActPowerContext::Live {
                authority_now: read.times.authority,
                recording_now: read.times.recording,
                pause_after: pause_live,
                last_use_of: &|id| core_grant::access::last_use_of(&read.snapshot, id),
            },
            role_presets: Some(read.verbs.role_presets()),
        };
        match read.folded.act_power_at(&query) {
            core_grant::ActPowerJudgement::Allowed(a) => !require_non_proposal || !a.proposal_only,
            core_grant::ActPowerJudgement::Missing(_) => false,
        }
    } else {
        let ok = core_grant::judge::judge_under(
            gid,
            holder,
            check_power,
            check_reach,
            &read.folded.grant,
            live_table,
            &read.folded.people,
            chain,
            read.times.authority,
        )
        .is_yes();
        ok && read.folded.grant.grant(&gid).is_none_or(|(g, _)| {
            core_grant::access::paused(
                g,
                core_grant::access::last_use_of(&read.snapshot, &gid),
                pause_live,
                &read.folded.people,
                read.times.recording,
            )
            .is_ok()
        })
    }
}

impl PowerCell {
    pub(super) fn covers(
        &self,
        power: &Name,
        target: &Reach,
        project_ancestors: &BTreeMap<Id, Vec<Place>>,
    ) -> bool {
        if !self
            .reaches
            .iter()
            .all(|r| reach_covers(r, target, project_ancestors))
        {
            return false;
        }
        if self.narrowings.iter().any(|(at, removed)| {
            removed.contains(power) && reach_covers(at, target, project_ancestors)
        }) {
            return false;
        }
        let base_has = self.is_owner || self.powers.contains(power);
        let add_places: Vec<Place> = self
            .role_added_at
            .iter()
            .filter(|(at, added)| {
                added.contains(power) && reach_covers(&Reach::At(*at), target, project_ancestors)
            })
            .map(|(at, _)| *at)
            .collect();
        let rem_places: Vec<Place> = self
            .role_removed_at
            .iter()
            .filter(|(at, removed)| {
                removed.contains(power) && reach_covers(&Reach::At(*at), target, project_ancestors)
            })
            .map(|(at, _)| *at)
            .collect();
        if add_places.is_empty() && rem_places.is_empty() {
            return base_has;
        }
        // Fail closed: any matching removal blocks unless strictly superseded by a more specific
        // matching addition (never at the same place).
        if rem_places.iter().any(|rem| {
            !add_places.iter().any(|add| {
                add != rem && reach_covers(&Reach::At(*rem), &Reach::At(*add), project_ancestors)
            })
        }) {
            return false;
        }
        base_has || !add_places.is_empty()
    }
}

fn reach_covers(
    outer: &Reach,
    target: &Reach,
    project_ancestors: &BTreeMap<Id, Vec<Place>>,
) -> bool {
    match (outer, target) {
        (Reach::Vault, _) => true,
        (Reach::At(_), Reach::Vault) => false,
        (Reach::At(outer_place), Reach::At(target_place)) => {
            if target_place.is_inside(outer_place) {
                return true;
            }
            if let Axis::One(proj) = target_place.project
                && let Some(ancestors) = project_ancestors.get(&proj)
            {
                return ancestors.iter().any(|a| a.is_inside(outer_place));
            }
            false
        }
    }
}

fn check_line_maxima(cell: &PowerCell, money: &judge::Money) -> Result<(), Refusal> {
    if let judge::Money::Hold { line, amount, .. } = money
        && let Some(max) = cell.line_maxima.get(&line.line.0)
        && amount > max
    {
        return Err(narrowed());
    }
    Ok(())
}

fn freeze_project_ancestors(read: &ReadState) -> BTreeMap<Id, Vec<Place>> {
    let mut out = BTreeMap::new();
    for project in core_project::read::links(&read.snapshot).keys() {
        if let Ok(chain) = core_project::parent_chain(&read.snapshot, *project) {
            let places = chain.ancestors.into_iter().map(|(_, p)| p).collect();
            out.insert(project.0, places);
        }
    }
    out
}

fn freeze_agent_reach(read: &ReadState, holders: &[Holder]) -> AgentReach {
    let rooting = judge::rooting_of(&read.folded.vault);
    let here = MachineId(read.machine);
    let proposes = holders.iter().filter_map(|h| h.person_id()).any(|p| {
        agent_reach(
            &read.folded.machine,
            &read.folded.people,
            &rooting,
            &core_people::PersonId(p),
            Some(here),
        ) == core_machine::AgentReach::Proposes
    });
    if proposes {
        AgentReach::Proposes
    } else {
        AgentReach::Acts
    }
}

fn freeze_holder(
    read: &ReadState,
    holder: Holder,
    role_places: &[Place],
    descriptors: &[core_grant::ActPowerDescriptor],
    project_ancestors: &BTreeMap<Id, Vec<Place>>,
    pause_vault: &Value,
) -> Result<HolderCeiling, Refusal> {
    let vault_role = role_table_at(read, &ParentChain::default())?;
    let mut cells = Vec::new();
    let mut roles = BTreeSet::new();
    let mut is_owner = false;
    let standing = if let Some(pid) = holder.person_id() {
        read.folded.people.is_in(&core_people::PersonId(pid))
    } else {
        true
    };
    if standing {
        for grant in read.folded.grant.standing_of(&holder) {
            if let Some(cell) = freeze_grant_cell(
                read,
                grant,
                role_places,
                descriptors,
                project_ancestors,
                pause_vault,
            )? {
                if cell.is_owner {
                    is_owner = true;
                }
                if let Some(role) = &grant.role {
                    roles.insert(role.clone());
                }
                cells.push(cell);
            }
        }
    }
    let live_reader = judge::scope_of(read, &holder, &vault_role);
    let roster_sights = freeze_roster_sights(read, &holder.id);
    let reader = FrozenReader::from_reader(&live_reader, roster_sights);
    Ok(HolderCeiling {
        holder,
        cells,
        roles,
        is_owner,
        reader,
    })
}

fn freeze_grant_cell(
    read: &ReadState,
    grant: &Grant,
    role_places: &[Place],
    descriptors: &[core_grant::ActPowerDescriptor],
    project_ancestors: &BTreeMap<Id, Vec<Place>>,
    pause_vault: &Value,
) -> Result<Option<PowerCell>, Refusal> {
    let now = read.times.authority;
    let grant_part = &read.folded.grant;
    let Some(chain_grants) = collect_delegate_chain(grant_part, grant, read, now, pause_vault)?
    else {
        return Ok(None);
    };
    let mut reaches = Vec::new();
    let mut narrowings = Vec::new();
    let mut all_owner = true;
    let mut powers_opt: Option<BTreeSet<Name>> = None;
    let mut role_removed_at = Vec::new();
    let mut role_added_at: Vec<(Place, BTreeSet<Name>)> = Vec::new();
    let mut added_opt: Option<Vec<(Place, BTreeSet<Name>)>> = None;
    let mut per_grant: Vec<(
        BTreeSet<Name>,
        Vec<(Place, BTreeSet<Name>)>,
        Vec<(Place, BTreeSet<Name>)>,
    )> = Vec::new();

    for g in &chain_grants {
        reaches.push(g.reach.clone());
        for n in &g.narrowings {
            narrowings.push((n.at.clone(), n.removes.clone()));
        }
        if is_owner_grant(g) {
            continue;
        }
        all_owner = false;
        let (gp, removed, added) =
            grant_powers_at_launch(read, g, role_places, descriptors, project_ancestors)?;
        per_grant.push((gp.clone(), removed.clone(), added.clone()));
        role_removed_at.extend(removed);
        added_opt = Some(match added_opt {
            None => added,
            Some(prev) => intersect_place_powers(&prev, &added, &gp, powers_opt.as_ref()),
        });
        powers_opt = Some(match powers_opt {
            None => gp,
            Some(prev) => prev.intersection(&gp).cloned().collect(),
        });
    }
    if let Some(added) = added_opt {
        if per_grant.len() <= 1 {
            role_added_at = added;
        } else {
            // For delegate chains, keep a place-added power only if every non-Owner grant in the
            // chain independently allows that power at that place.
            for (place, set) in added {
                let kept: BTreeSet<Name> = set
                    .into_iter()
                    .filter(|pow| {
                        per_grant.iter().all(|(gp, rem, add)| {
                            let probe = PowerCell {
                                base_grant: Id::of(
                                    core_base::fingerprint::Purpose::new("gate.run_cut.probe"),
                                    &[],
                                ),
                                reaches: vec![Reach::Vault],
                                is_owner: false,
                                is_proposal: false,
                                powers: gp.clone(),
                                narrowings: Vec::new(),
                                line_maxima: BTreeMap::new(),
                                role_removed_at: rem.clone(),
                                role_added_at: add.clone(),
                            };
                            probe.covers(pow, &Reach::At(place), project_ancestors)
                        })
                    })
                    .collect();
                if !kept.is_empty() {
                    role_added_at.push((place, kept));
                }
            }
        }
    }
    let powers = powers_opt.unwrap_or_default();
    if !all_owner && powers.is_empty() && role_added_at.is_empty() {
        return Ok(None);
    }
    Ok(Some(PowerCell {
        base_grant: grant.id.0,
        reaches,
        is_owner: all_owner,
        is_proposal: grant.kind.is_proposal(),
        powers,
        narrowings,
        line_maxima: grant.line_maxima.clone(),
        role_removed_at,
        role_added_at,
    }))
}

fn collect_delegate_chain<'a>(
    part: &'a GrantPart,
    leaf: &'a Grant,
    read: &ReadState,
    now: Moment,
    pause_vault: &Value,
) -> Result<Option<Vec<&'a Grant>>, Refusal> {
    let mut chain = Vec::new();
    let mut cur = Some(leaf);
    for _ in 0..8 {
        let Some(g) = cur else { break };
        if g.kind.ends().is_some_and(|ends| now >= ends) {
            return Ok(None);
        }
        if let Some(pid) = g.holder.person_id()
            && !read.folded.people.is_in(&core_people::PersonId(pid))
        {
            return Ok(None);
        }
        if grant_is_paused_at_launch(read, g, pause_vault)? {
            return Ok(None);
        }
        if !chain.is_empty() && g.kind.is_proposal() {
            return Ok(None);
        }
        chain.push(g);
        if g.kind.is_delegate() {
            cur = g.parent.and_then(|pid| part.grant(&pid)).map(|(p, _)| p);
            if cur.is_none() {
                return Ok(None);
            }
        } else {
            return Ok(Some(chain));
        }
    }
    Ok(None)
}

fn grant_is_paused_at_launch(
    read: &ReadState,
    g: &Grant,
    pause_vault: &Value,
) -> Result<bool, Refusal> {
    let pause_after = match &g.reach {
        Reach::Vault => pause_vault.clone(),
        Reach::At(p) => match judge::parent_chain_of(read, p) {
            Ok(chain) => pause_setting_at(read, &chain)?,
            Err(_) => return Ok(true),
        },
    };
    let last_use = core_grant::access::last_use_of(&read.snapshot, &g.id);
    Ok(core_grant::access::paused(
        g,
        last_use,
        &pause_after,
        &read.folded.people,
        read.times.recording,
    )
    .is_err())
}

fn intersect_place_powers(
    prev_added: &[(Place, BTreeSet<Name>)],
    cur_added: &[(Place, BTreeSet<Name>)],
    cur_base: &BTreeSet<Name>,
    prev_base: Option<&BTreeSet<Name>>,
) -> Vec<(Place, BTreeSet<Name>)> {
    let mut out = Vec::new();
    for (p, set) in prev_added {
        let kept: BTreeSet<Name> = set.intersection(cur_base).cloned().collect();
        if !kept.is_empty() {
            out.push((*p, kept));
        }
    }
    if let Some(pb) = prev_base {
        for (p, set) in cur_added {
            let kept: BTreeSet<Name> = set.intersection(pb).cloned().collect();
            if !kept.is_empty() {
                out.push((*p, kept));
            }
        }
    }
    for (p1, s1) in prev_added {
        for (p2, s2) in cur_added {
            if let Some(inter) = p1.stricter(p2) {
                let kept: BTreeSet<Name> = s1.intersection(s2).cloned().collect();
                if !kept.is_empty() {
                    out.push((inter, kept));
                }
            }
        }
    }
    out
}

fn effective_role_powers_at(
    read: &ReadState,
    role: &Name,
    reach: &Reach,
    chain: &ParentChain,
    descriptors: &[core_grant::ActPowerDescriptor],
) -> Result<BTreeSet<Name>, Refusal> {
    let val = role_table_at(read, chain)?;
    let table = RoleTable::read(&val);
    let mut out = table
        .as_ref()
        .ok()
        .and_then(|t| t.powers_of(role).cloned())
        .unwrap_or_default();
    // Strip act powers from the ordinary RoleTable and consult GrantPart::role_power_state so
    // shipped defaults and Grant-owned RolePowerChange edits (On and Off) govern launch ceilings.
    out.retain(|p| core_grant::verb_of_act_power(p).is_none());
    if *role != core_grant::roles::OWNER {
        for desc in descriptors {
            if matches!(
                read.folded.grant.role_power_state(
                    role,
                    desc.branch_power(),
                    reach,
                    chain,
                    table.as_ref(),
                    desc.role_defaults(),
                    None,
                ),
                Ok(Some(core_grant::RoleCellEffective::On { .. }))
            ) {
                out.insert(desc.branch_power().clone());
            }
        }
    }
    Ok(out)
}

fn grant_powers_at_launch(
    read: &ReadState,
    g: &Grant,
    role_places: &[Place],
    descriptors: &[core_grant::ActPowerDescriptor],
    project_ancestors: &BTreeMap<Id, Vec<Place>>,
) -> Result<
    (
        BTreeSet<Name>,
        Vec<(Place, BTreeSet<Name>)>,
        Vec<(Place, BTreeSet<Name>)>,
    ),
    Refusal,
> {
    let mut powers = g.powers.clone();
    let mut role_removed_at = Vec::new();
    let mut role_added_at = Vec::new();
    let Some(role) = &g.role else {
        return Ok((powers, role_removed_at, role_added_at));
    };
    let base_chain = match &g.reach {
        Reach::Vault => ParentChain::default(),
        Reach::At(p) => match judge::parent_chain_of(read, p) {
            Ok(c) => c,
            Err(_) => return Ok((powers, role_removed_at, role_added_at)),
        },
    };
    let base_role_powers =
        effective_role_powers_at(read, role, &g.reach, &base_chain, descriptors)?;
    powers.extend(base_role_powers.iter().cloned());

    let mut sub_entries: Vec<(Place, BTreeSet<Name>)> = Vec::new();
    let mut all_role_powers = base_role_powers.clone();
    for place in role_places {
        let inside = reach_covers(&g.reach, &Reach::At(*place), project_ancestors);
        if !inside {
            continue;
        }
        let Ok(sub_chain) = judge::parent_chain_of(read, place) else {
            continue;
        };
        let sub_powers =
            effective_role_powers_at(read, role, &Reach::At(*place), &sub_chain, descriptors)?;
        all_role_powers.extend(sub_powers.iter().cloned());
        sub_entries.push((*place, sub_powers));
    }

    for (place, sub_powers) in &sub_entries {
        let removed: BTreeSet<Name> = all_role_powers
            .difference(sub_powers)
            .filter(|p| {
                !g.powers.contains(*p)
                    && (base_role_powers.contains(*p)
                        || sub_entries.iter().any(|(anc, anc_powers)| {
                            anc != place
                                && reach_covers(
                                    &Reach::At(*anc),
                                    &Reach::At(*place),
                                    project_ancestors,
                                )
                                && anc_powers.contains(*p)
                        }))
            })
            .cloned()
            .collect();
        if !removed.is_empty() {
            role_removed_at.push((*place, removed));
        }
        let added: BTreeSet<Name> = sub_powers
            .iter()
            .filter(|p| {
                !g.powers.contains(*p)
                    && (!base_role_powers.contains(*p)
                        || sub_entries.iter().any(|(anc, anc_powers)| {
                            anc != place
                                && reach_covers(
                                    &Reach::At(*anc),
                                    &Reach::At(*place),
                                    project_ancestors,
                                )
                                && !anc_powers.contains(*p)
                        }))
            })
            .cloned()
            .collect();
        if !added.is_empty() {
            role_added_at.push((*place, added));
        }
    }
    Ok((powers, role_removed_at, role_added_at))
}

fn role_table_at(read: &ReadState, chain: &ParentChain) -> Result<Value, Refusal> {
    let at = ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    value_in_force(&read.snapshot, &read.tables.keys, &KEY_ROLE_TABLE, &at)
        .map(|f| core_grant::with_presets_ordinary(f.value, read.verbs.ordinary_role_presets()))
}

fn pause_setting_at(read: &ReadState, chain: &ParentChain) -> Result<Value, Refusal> {
    let key = core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    if read.tables.keys.get(&key).is_none() {
        return Ok(Value::Absent);
    }
    let at = ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    let val = value_in_force(&read.snapshot, &read.tables.keys, &key, &at)?.value;
    Ok(val)
}

fn role_override_places(read: &ReadState) -> Vec<Place> {
    let mut places = Vec::new();
    for (_, row) in read.snapshot.scan(&core_setting::TABLE_VALUE, &[]) {
        let Some(vr) = row.read::<ValueRow>() else {
            continue;
        };
        if vr.key != KEY_ROLE_TABLE {
            continue;
        }
        if let Some(p) = place_of_setting_place(read, vr.place)
            && !places.contains(&p)
        {
            places.push(p);
        }
    }
    for p in read.folded.grant.role_power_places() {
        if !places.contains(&p) {
            places.push(p);
        }
    }
    places
}

fn place_of_setting_place(read: &ReadState, sp: SettingPlace) -> Option<Place> {
    match sp {
        SettingPlace::Project(p) => {
            core_project::read_in_force(&read.snapshot, ProjectId(p)).map(|f| f.place)
        }
        _ => None,
    }
}

fn freeze_owner_open(_read: &ReadState) -> BTreeSet<Name> {
    // Live `owner_open` Setting keys are retired; field kept empty for old LaunchCeiling row decoding.
    BTreeSet::new()
}

fn freeze_guard_switches(
    read: &ReadState,
) -> (BTreeSet<GuardedEffect>, Vec<(Place, GuardedEffect, bool)>) {
    let switch_keys: Vec<Name> = GuardedEffect::ALL
        .iter()
        .filter_map(|g| g.switch_key())
        .collect();
    let vault_map = eval_switches(read, &switch_keys, &ParentChain::default());
    let vault_off = guards_off_in(&vault_map);
    let mut override_places = BTreeSet::new();
    for (_, row) in read.snapshot.scan(&core_setting::TABLE_VALUE, &[]) {
        let Some(vr) = row.read::<ValueRow>() else {
            continue;
        };
        if switch_keys.contains(&vr.key)
            && let Some(p) = place_of_setting_place(read, vr.place)
        {
            override_places.insert(p);
        }
    }
    let mut overrides = Vec::new();
    for p in override_places {
        if let Ok(chain) = judge::parent_chain_of(read, &p) {
            let off = guards_off_in(&eval_switches(read, &switch_keys, &chain));
            for eff in GuardedEffect::ALL {
                let is_off = off.contains(&eff);
                if is_off != vault_off.contains(&eff) {
                    overrides.push((p, eff, is_off));
                }
            }
        }
    }
    (vault_off, overrides)
}

fn eval_switches(read: &ReadState, keys: &[Name], chain: &ParentChain) -> BTreeMap<Name, Value> {
    let at = ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    keys.iter()
        .filter_map(|k| {
            value_in_force(&read.snapshot, &read.tables.keys, k, &at)
                .ok()
                .map(|f| (k.clone(), f.value))
        })
        .collect()
}

fn freeze_roster_sights(read: &ReadState, holder: &Id) -> Vec<(Id, Place, Vec<Sight>)> {
    let mut out = Vec::new();
    for (k, row) in read.snapshot.scan(&core_scope::TABLE_ROOM, b"") {
        let (Some(id), Ok(room)) = (
            Id::from_stored(&k),
            core_scope::room::RoomRoster::from_bytes(&row.body),
        ) else {
            continue;
        };
        let implicit =
            core_gate_read::folded::is_house_room_agent(room.place(), *holder, &read.folded.people);
        let sights = room.sights_of_with_implicit(holder, implicit);
        if !sights.is_empty() {
            out.push((id, row.place, sights));
        }
    }
    for (k, row) in read.snapshot.scan(&core_scope::TABLE_THREAD, b"") {
        let (Some(id), Ok(thread)) = (
            Id::from_stored(&k),
            core_scope::thread::PrivateThread::from_bytes(&row.body),
        ) else {
            continue;
        };
        let sights = thread.sights_of(holder);
        if !sights.is_empty() {
            out.push((id, row.place, sights));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Gate;
    use crate::core_body::part_b::act_switch::{
        DesiredPower, SET_POWER, SetPowerArgs, SwitchTarget, WHO_MAY, WhoMayAnswer, WhoMayArgs,
    };
    use crate::core_body::part_b::grant::{GIVE, GIVE_ROLE, Give, RoleArgs};
    use crate::core_body::part_b::people::{ACCEPT, INVITE, InvitationArgs, InviteArgs, Invited};
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::tick::TickBudget;
    use crate::types::{CallAnswer, CallId, CallReq, Ports, Times};
    use core_base::fingerprint::{Id, Purpose};
    use core_decls::grant::{GrantKind, act_power_name, roles};
    use core_decls::setting::Loss;
    use core_pack_api::{
        ActContext, ActInput, ActPowerDecl, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
        EffectDecl, HookOutcome, HookPoint, Pin, PlaceFrom, RolePreset, Undo, VerbDecl, Version,
        Words,
    };
    use core_people::{PersonKind, Presented};
    use core_rows::scope::{Moment, Place};
    use core_rows::store::View;
    use core_secret::{KeyHandle, Keystore};
    use serde::Serialize;
    use std::sync::Arc;

    const P: Purpose = Purpose::new("test.gate.ceiling.act_power");
    const PACK: Name = Name::new("ceilact");
    const VERB_SHIPPED: Name = Name::new("ceilact.shipped");
    const VERB_SHUT: Name = Name::new("ceilact.shut");
    const EFFECT_ROWS: Name = Name::new("ceilact.rows");

    fn tid(label: &str) -> Id {
        Id::of(P, &[label.as_bytes()])
    }

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    struct CeilActBody {
        pin: Pin,
    }

    impl CompiledBody for CeilActBody {
        fn pin(&self) -> Pin {
            self.pin.clone()
        }

        fn call(
            &self,
            _name: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Ok(Answer::default())
        }

        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    fn ceil_pack_decl() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: EFFECT_ROWS,
            guarded: false,
        }];
        d.verbs = vec![
            VerbDecl::write(
                VERB_SHIPPED,
                Name::new("ceilact.none"),
                Name::new("ceilact.none"),
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[EFFECT_ROWS],
            ),
            VerbDecl::write(
                VERB_SHUT,
                Name::new("ceilact.none"),
                Name::new("ceilact.none"),
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[EFFECT_ROWS],
            ),
        ];
        d.act_powers = vec![
            ActPowerDecl::open(VERB_SHIPPED),
            ActPowerDecl::shut(VERB_SHUT, Loss::SecretLeaving),
        ];
        d.words = Words {
            role_presets: vec![RolePreset {
                role: roles::MEMBER,
                powers: [
                    VERB_SHIPPED,
                    act_power_name(VERB_SHIPPED.as_str()).expect("shipped act power"),
                ]
                .into_iter()
                .collect(),
            }],
            ..Words::default()
        };
        d
    }

    fn call_owner<T: Serialize>(
        gate: &mut Gate,
        owner: KeyHandle,
        seq: &mut u64,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        *seq += 10;
        let t = at(*seq);
        let call = CallId::of(&[verb.as_str().as_bytes(), &seq.to_le_bytes()]);
        let msg = gate.challenge_for(call, t).message();
        let presented = Presented::Key {
            key: gate.keystore.public(&owner).expect("pub"),
            signature: gate
                .keystore
                .sign(&owner, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                .expect("sig"),
        };
        let from_input = gate
            .tables
            .verbs
            .get(&verb)
            .is_some_and(|e| e.decl.place == PlaceFrom::Input);
        let input = ActInput {
            place: from_input.then_some(place),
            args: postcard::to_allocvec(args).expect("args"),
            ..ActInput::default()
        }
        .encode();
        let req = CallReq {
            call,
            verb,
            input,
            presented,
            for_whom: None,
            place,
        };
        gate.call(req, t)
    }

    fn set_role_power(
        gate: &mut Gate,
        owner: KeyHandle,
        seq: &mut u64,
        verb: Name,
        role: Name,
        reach: Reach,
        on: bool,
    ) {
        let place = match reach {
            Reach::Vault => vault_place(),
            Reach::At(p) => p,
        };
        let ans = call_owner(
            gate,
            owner,
            seq,
            WHO_MAY,
            &WhoMayArgs {
                verb: Some(verb.clone()),
            },
            place,
        );
        let CallAnswer::Done { output, .. } = ans else {
            panic!("who_may failed: {ans:?}");
        };
        let who: WhoMayAnswer = postcard::from_bytes(&output).expect("who_may");
        let observed = who
            .acts
            .iter()
            .find(|a| a.verb == verb)
            .and_then(|a| a.roles.iter().find(|r| r.role == role))
            .map(|r| vec![r.switch.source_ref.clone()])
            .unwrap_or_default();
        let set_ans = call_owner(
            gate,
            owner,
            seq,
            SET_POWER,
            &SetPowerArgs {
                verb,
                target: SwitchTarget::Role(role),
                reach,
                desired: if on {
                    DesiredPower::On
                } else {
                    DesiredPower::Off
                },
                observed,
            },
            place,
        );
        assert!(
            matches!(set_ans, CallAnswer::Done { .. }),
            "set_power failed: {set_ans:?}"
        );
    }

    #[test]
    fn launch_ceiling_tracks_role_power_changes_and_live_act_power_fallback() {
        let decl = ceil_pack_decl();
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(CeilActBody { pin: decl.pin() });
        let folder = tempfile::tempdir().expect("tempdir");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(folder.path().join("vault")),
            keystore: Keystore::open(&folder.path().join("keys")).expect("keystore"),
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: at(1_000),
        })
        .expect("gate opens");
        let owner = gate.signing_key.expect("owner key");
        let mut seq = 2_000u64;

        // Install pack.
        seq += 10;
        let t = at(seq);
        let install_call = CallId::of(&[b"install"]);
        let msg = gate.challenge_for(install_call, t).message();
        let install_req = CallReq {
            call: install_call,
            verb: core_pack::verbs::INSTALL,
            input: ActInput {
                place: None,
                args: decl.encode(),
                ..ActInput::default()
            }
            .encode(),
            presented: Presented::Key {
                key: gate.keystore.public(&owner).expect("pub"),
                signature: gate
                    .keystore
                    .sign(&owner, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                    .expect("sig"),
            },
            for_whom: None,
            place: vault_place(),
        };
        assert!(matches!(gate.call(install_req, t), CallAnswer::Done { .. }));
        seq += 10;
        let _ = gate.tick(at(seq), TickBudget::default());

        // Admit Alice with `member` role.
        let CallAnswer::Done { output, .. } = call_owner(
            &mut gate,
            owner,
            &mut seq,
            INVITE,
            &InviteArgs {
                kind: PersonKind::Human,
                label: "Alice".into(),
                lasts: 60_000,
                by_link: false,
                asks_account: false,
            },
            vault_place(),
        ) else {
            panic!("invite failed");
        };
        let invited: Invited = postcard::from_bytes(&output).expect("invited");
        let alice = invited.person;
        let alice_holder = Holder::person(alice);
        assert!(matches!(
            call_owner(
                &mut gate,
                owner,
                &mut seq,
                ACCEPT,
                &InvitationArgs {
                    invitation: invited.invitation,
                },
                vault_place(),
            ),
            CallAnswer::Done { .. }
        ));
        assert!(matches!(
            call_owner(
                &mut gate,
                owner,
                &mut seq,
                GIVE_ROLE,
                &RoleArgs {
                    holder: alice_holder,
                    role: roles::MEMBER,
                    reach: Reach::Vault,
                },
                vault_place(),
            ),
            CallAnswer::Done { .. }
        ));

        let owner_person = gate.folded.owners()[0];
        let owner_holder = Holder::person(owner_person);
        let place = Place::whole_world(tid("work-world"));
        let shipped_power = act_power_name(VERB_SHIPPED.as_str()).expect("shipped power");
        let shut_power = act_power_name(VERB_SHUT.as_str()).expect("shut power");

        let make_power = |read: &ReadState, power_name: Name, cited_grant: core_grant::GrantId| {
            let chain = judge::parent_chain_of(read, &place).expect("chain");
            let role_table = judge::role_table_in_force(read, &chain).expect("role_table");
            let allowed = Allowed {
                under: vec![core_grant::Under {
                    holder: alice_holder,
                    basis: core_grant::Basis::Grant(cited_grant),
                }],
                line_maxima: BTreeMap::new(),
            };
            let power = judge::Power::from_act_power(
                power_name,
                vec![alice_holder],
                place,
                Reach::At(place),
                chain,
                role_table,
                allowed.clone(),
                core_machine::AgentReach::Acts,
                false,
                core_decls::grant::GrantBasis::Role {
                    role: roles::MEMBER,
                    membership_grant: cited_grant,
                    giver: None,
                    from_default: true,
                },
                judge::ActPowerJudgedRoute::Direct {
                    direct_owner_eligible: false,
                },
                Vec::new(),
            );
            (power, allowed)
        };

        let alice_member_grant = gate
            .folded
            .grant
            .standing_of(&alice_holder)
            .into_iter()
            .find(|g| g.role == Some(roles::MEMBER))
            .expect("alice member grant")
            .id;

        // --- Case (a): shipped act power turned OFF pre-launch + widened post-launch -> RUN_NARROWED ---
        set_role_power(
            &mut gate,
            owner,
            &mut seq,
            VERB_SHIPPED,
            roles::MEMBER,
            Reach::Vault,
            false,
        );
        seq += 10;
        let read_a = gate.read_state(at(seq));
        let ceiling_a =
            LaunchCeiling::freeze(&read_a, owner_holder, alice_holder, None).expect("freeze a");
        // Widen post-launch by turning shipped act power back ON for member.
        set_role_power(
            &mut gate,
            owner,
            &mut seq,
            VERB_SHIPPED,
            roles::MEMBER,
            Reach::Vault,
            true,
        );
        seq += 10;
        let read_a_after = gate.read_state(at(seq));
        let verb_shipped_decl = read_a_after
            .verbs
            .get(&VERB_SHIPPED)
            .expect("verb shipped")
            .entry
            .decl
            .clone();
        let (pow_a, allowed_a) =
            make_power(&read_a_after, shipped_power.clone(), alice_member_grant);
        let err_a = ceiling_a
            .admit_act(
                &read_a_after,
                &PACK,
                &verb_shipped_decl,
                &Origin::Host,
                &pow_a,
                &allowed_a,
                &judge::Money::None,
            )
            .expect_err(
                "post-launch widening of pre-launch turned-off act power must fail RUN_NARROWED",
            );
        assert_eq!(err_a.word, RUN_NARROWED);

        // --- Case (b): shut act power turned ON pre-launch via grant.set_power -> allowed in-run ---
        set_role_power(
            &mut gate,
            owner,
            &mut seq,
            VERB_SHUT,
            roles::MEMBER,
            Reach::Vault,
            true,
        );
        seq += 10;
        let read_b = gate.read_state(at(seq));
        let ceiling_b =
            LaunchCeiling::freeze(&read_b, owner_holder, alice_holder, None).expect("freeze b");
        let verb_shut_decl = read_b
            .verbs
            .get(&VERB_SHUT)
            .expect("verb shut")
            .entry
            .decl
            .clone();
        let (pow_b, allowed_b) = make_power(&read_b, shut_power.clone(), alice_member_grant);
        ceiling_b
            .admit_act(
                &read_b,
                &PACK,
                &verb_shut_decl,
                &Origin::Host,
                &pow_b,
                &allowed_b,
                &judge::Money::None,
            )
            .expect("pre-launch RolePowerChange ON must be included in LaunchCeiling");

        // --- Case (c): newer post-launch Grant sorting ahead of launch-time role Grant -> live fallback succeeds ---
        // Grant Alice a new explicit Grant after launch, and cite ONLY that newer Grant in `allowed`
        // so `check_asked_against` falls through to the live fallback for `alice_member_grant`.
        assert!(matches!(
            call_owner(
                &mut gate,
                owner,
                &mut seq,
                GIVE,
                &Give::new(
                    alice_holder,
                    None,
                    [shipped_power.clone(), shut_power.clone()]
                        .into_iter()
                        .collect(),
                    Reach::Vault,
                    GrantKind::Ordinary,
                ),
                vault_place(),
            ),
            CallAnswer::Done { .. }
        ));
        let newer_grant = gate
            .folded
            .grant
            .standing_of(&alice_holder)
            .into_iter()
            .find(|g| g.id != alice_member_grant && g.powers.contains(&shipped_power))
            .expect("newer explicit grant")
            .id;
        seq += 10;
        let read_c = gate.read_state(at(seq));
        let (pow_c_shipped, allowed_c_shipped) =
            make_power(&read_c, shipped_power.clone(), newer_grant);
        ceiling_b
            .admit_act(
                &read_c,
                &PACK,
                &verb_shipped_decl,
                &Origin::Host,
                &pow_c_shipped,
                &allowed_c_shipped,
                &judge::Money::None,
            )
            .expect("live fallback must evaluate shipped act power with full role defaults");
        let (pow_c_shut, allowed_c_shut) = make_power(&read_c, shut_power.clone(), newer_grant);
        ceiling_b
            .admit_act(
                &read_c,
                &PACK,
                &verb_shut_decl,
                &Origin::Host,
                &pow_c_shut,
                &allowed_c_shut,
                &judge::Money::None,
            )
            .expect("live fallback must evaluate RolePowerChange-enabled act power");

        // Turning the shut role power OFF live makes the launch-time role Grant fail the live
        // fallback even though the post-launch explicit Grant still stands!
        set_role_power(
            &mut gate,
            owner,
            &mut seq,
            VERB_SHUT,
            roles::MEMBER,
            Reach::Vault,
            false,
        );
        seq += 10;
        let read_c_off = gate.read_state(at(seq));
        let (pow_c_off, allowed_c_off) = make_power(&read_c_off, shut_power, newer_grant);
        let err_c_off = ceiling_b
            .admit_act(
                &read_c_off,
                &PACK,
                &verb_shut_decl,
                &Origin::Host,
                &pow_c_off,
                &allowed_c_off,
                &judge::Money::None,
            )
            .expect_err("turning off launch role power live must fail the live fallback");
        assert_eq!(err_c_off.word, RUN_NARROWED);
    }
}
