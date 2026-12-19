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
use core_checkin::mode::{
    Mode, ModeRow, ModeRows, mode_in_force, mode_in_force_under_standing_grant,
    shipped_role_defaults,
};
use core_checkin::{GuardedEffect, guards_off_in};
use core_decls::grant::{Holder, OwnerAccess, owner_open_key};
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
        let pause_vault = pause_setting_at(read, &ParentChain::default())?;
        let mut target_holders = vec![starter];
        if agent != starter {
            target_holders.push(agent);
        }
        let mut holders = Vec::with_capacity(target_holders.len());
        for holder in &target_holders {
            holders.push(freeze_holder(read, *holder, &role_places, &pause_vault)?);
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
                if let Some(cell) = freeze_grant_cell(read, grant, &role_places, &pause_vault)? {
                    cells.push(cell);
                }
            }
            pack_cells.insert(pin.name.clone(), cells);
        }
        let machine = read.machine;
        let mh = Holder::machine(machine);
        let mut machine_cells = Vec::new();
        for grant in read.folded.grant.standing_of(&mh) {
            if let Some(cell) = freeze_grant_cell(read, grant, &role_places, &pause_vault)? {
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
        let mut mode = if facts.standing_grant {
            mode_in_force_under_standing_grant(
                &mode_rows,
                &defaults,
                &facts.act,
                &frozen_actor,
                &frozen_chain,
            )
        } else {
            mode_in_force(
                &mode_rows,
                &defaults,
                &facts.act,
                &frozen_actor,
                &frozen_chain,
            )
        };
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
                let off = self.guards_off_at(&power.place, &frozen_chain);
                if effects.iter().any(|g| !off.contains(g)) {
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
        let guarded = facts.act.guarded(frozen_actor.kind);
        if !guarded.is_empty() && !frozen_actor.is_owner {
            let off = self.guards_off_at(&power.place, &frozen_chain);
            for g in guarded {
                if !off.contains(&g) && !facts.granted.contains(&g) {
                    return Err(narrowed());
                }
            }
        }
        Ok(())
    }

    /// Checks that any `OwnerAccess::SettingOpen` used by the act was already open at launch.
    pub(crate) fn admit_owner_open(
        &self,
        verb: &Name,
        used: Option<OwnerAccess>,
    ) -> Result<(), Refusal> {
        if used == Some(OwnerAccess::SettingOpen) && !self.owner_open_allowed.contains(verb) {
            return Err(narrowed());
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
                let live_ok = core_grant::judge::judge_under(
                    gid,
                    holder,
                    check_power,
                    check_reach,
                    &read.folded.grant,
                    live_table.as_ref(),
                    &read.folded.people,
                    &power.chain,
                    read.times.authority,
                )
                .is_yes();
                if !live_ok {
                    continue;
                }
                if let Some((g, _)) = read.folded.grant.grant(&gid)
                    && core_grant::access::paused(
                        g,
                        core_grant::access::last_use_of(&read.snapshot, &gid),
                        &pause_live,
                        &read.folded.people,
                        read.times.recording,
                    )
                    .is_err()
                {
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

impl PowerCell {
    fn covers(
        &self,
        power: &Name,
        target: &Reach,
        project_ancestors: &BTreeMap<Id, Vec<Place>>,
    ) -> bool {
        let has_power = self.is_owner
            || self.powers.contains(power)
            || self.role_added_at.iter().any(|(at, added)| {
                added.contains(power) && reach_covers(&Reach::At(*at), target, project_ancestors)
            });
        if !has_power {
            return false;
        }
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
        if self.role_removed_at.iter().any(|(at, removed)| {
            removed.contains(power) && reach_covers(&Reach::At(*at), target, project_ancestors)
        }) {
            return false;
        }
        true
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
            if let Some(cell) = freeze_grant_cell(read, grant, role_places, pause_vault)? {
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

    for g in &chain_grants {
        reaches.push(g.reach.clone());
        for n in &g.narrowings {
            narrowings.push((n.at.clone(), n.removes.clone()));
        }
        if is_owner_grant(g) {
            continue;
        }
        all_owner = false;
        let (gp, removed, added) = grant_powers_at_launch(read, g, role_places)?;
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
        role_added_at = added;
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

fn grant_powers_at_launch(
    read: &ReadState,
    g: &Grant,
    role_places: &[Place],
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
    let base_val = role_table_at(read, &base_chain)?;
    let base_role_powers = RoleTable::read(&base_val)
        .ok()
        .and_then(|t| t.powers_of(role).cloned())
        .unwrap_or_default();
    powers.extend(base_role_powers.iter().cloned());

    for place in role_places {
        let inside = match &g.reach {
            Reach::Vault => true,
            Reach::At(outer) => place.is_inside(outer),
        };
        if !inside {
            continue;
        }
        let Ok(sub_chain) = judge::parent_chain_of(read, place) else {
            continue;
        };
        let sub_val = role_table_at(read, &sub_chain)?;
        let sub_powers = RoleTable::read(&sub_val)
            .ok()
            .and_then(|t| t.powers_of(role).cloned())
            .unwrap_or_default();
        let removed: BTreeSet<Name> = base_role_powers
            .difference(&sub_powers)
            .filter(|p| !g.powers.contains(*p))
            .cloned()
            .collect();
        if !removed.is_empty() {
            role_removed_at.push((*place, removed));
        }
        let added: BTreeSet<Name> = sub_powers
            .difference(&base_role_powers)
            .filter(|p| !g.powers.contains(*p))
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
        .map(|f| core_grant::with_presets(f.value, read.verbs.role_presets()))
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
        if let Some(p) = place_of_setting_place(read, vr.place) {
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

fn freeze_owner_open(read: &ReadState) -> BTreeSet<Name> {
    let mut open = BTreeSet::new();
    let at = ReadAt::vault();
    for row in read.verbs.iter() {
        let verb = &row.entry.decl.name;
        let Some(key) = owner_open_key(verb.as_str()) else {
            continue;
        };
        if read.tables.keys.get(&key).is_none() {
            continue;
        }
        if value_in_force(&read.snapshot, &read.tables.keys, &key, &at)
            .is_ok_and(|f| f.value == Value::Bool(true))
        {
            open.insert(verb.clone());
        }
    }
    open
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
        let sights = room.sights_of(holder);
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
