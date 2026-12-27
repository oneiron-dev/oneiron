//! Act powers (`x.power.y`), Grant-owned role power changes ([`RolePowerChange`]), translated
//! legacy openings ([`LegacyOpeningGrant`], [`TranslatedGrantPower`]), and the unified Grant
//! judgement ([`judge_act_power`]).
//!
//! Laws held by types:
//! - [`ActPower`] and [`ActPowerDescriptor`] validate the `x.power.y` identity so a pre-existing
//!   ordinary power `x.y` or free string can never become a privileged act power.
//! - [`RolePowerCell`] restricts role-level power edits to [`Reach::Vault`] or a Project reach
//!   (`place.project != Axis::Whole`), never an arbitrary world/facet reach.
//! - [`RolePowerHistory`] folds concurrent edits to distinct cells independently and retains GR-3
//!   grant/end semantics on the same cell (an unseen off/take dominates a concurrent on/give in
//!   every arrival order).

use crate::ends::{ActAt, Ends, stands_for};
use crate::fold::{GrantPart, merge_min, saw};
use crate::judge::owner_access::{strict_owner_giver, strict_owner_giver_at};
use crate::judge::{
    Allowed, AtParents, Basis, Under, candidates, grant_gives, owner_grant_at, setting_key_power,
    version_of,
};
use crate::role_table::{RoleTable, roles};
use crate::types::{
    AgentReach, Giver, Grant, GrantId, GrantState, Holder, HolderKind, HolderPerson, Reach,
    ReachRule,
};
use crate::words;
use core_base::fingerprint::{Fingerprinter, Id};
use core_base::register::{Name, Refusal};
use core_decls::grant::owner_open_key;
use core_decls::setting::{Loss, Value};
use core_people::{PeoplePart, PersonKind};
use core_rows::scope::{Axis, Moment, Place};
use core_scope::ParentChain;
use core_vault::{ActId, VaultId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const LEGACY_OPENING_DOMAIN: &[u8] = b"legacy_opening.v1";

// ---------------------------------------------------------------------------------------------
// Validated power identity (`x.y` <-> `x.power.y`)
// ---------------------------------------------------------------------------------------------

pub use core_decls::grant::{act_power_name, verb_of_act_power};

/// Inverse of [`owner_open_key`]: returns the verb `x.y` for a valid `x.owner_open.y` Setting key.
pub fn verb_of_owner_open_key(key: &Name) -> Option<Name> {
    let (first, tail) = key.as_str().split_once('.')?;
    let rest = tail.strip_prefix("owner_open.")?;
    let verb = Name::parse(&format!("{first}.{rest}")).ok()?;
    (owner_open_key(verb.as_str()).as_ref() == Some(key)).then_some(verb)
}

/// Maps a historical `x.owner_open.y` key to its validated `x.power.y` act power.
pub fn act_power_of_owner_open_key(key: &Name) -> Option<Name> {
    verb_of_owner_open_key(key).and_then(|v| act_power_name(v.as_str()))
}

/// Maps a validated `x.power.y` act power to its historical `x.owner_open.y` key.
pub fn owner_open_key_of_act_power(power: &Name) -> Option<Name> {
    verb_of_act_power(power).and_then(|v| owner_open_key(v.as_str()))
}

/// A validated exact act power (`x.power.y`). Cannot hold an ordinary power `x.y` or free string.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ActPower(Name);

impl ActPower {
    /// Parses a validated `x.power.y` power name.
    pub fn parse(power: Name) -> Option<Self> {
        verb_of_act_power(&power)?;
        Some(Self(power))
    }

    /// Constructs the validated `x.power.y` power for verb `x.y`.
    pub fn for_verb(verb: &Name) -> Option<Self> {
        act_power_name(verb.as_str()).map(Self)
    }

    pub fn as_name(&self) -> &Name {
        &self.0
    }

    pub fn into_name(self) -> Name {
        self.0
    }

    pub fn verb(&self) -> Name {
        verb_of_act_power(&self.0).expect("ActPower invariant guarantees a valid verb")
    }
}

// ---------------------------------------------------------------------------------------------
// Registered act power descriptor
// ---------------------------------------------------------------------------------------------

/// Registered descriptor for a verb's privileged act power (`x.power.y`).
///
/// Always validated at construction so `branch_power == x.power.y`, `ordinary_power != branch_power`,
/// and any `legacy_key` matches `owner_open_key(verb)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActPowerDescriptor {
    owner: Name,
    pin_hash: Option<[u8; 32]>,
    verb: Name,
    ordinary_power: Name,
    branch_power: Name,
    legacy_key: Option<Name>,
    role_defaults: BTreeSet<Name>,
    risky: bool,
    loss: Option<Loss>,
}

impl ActPowerDescriptor {
    /// Constructs a validated descriptor for `verb`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        owner: Name,
        pin_hash: Option<[u8; 32]>,
        verb: Name,
        ordinary_power: Name,
        branch_power: Name,
        legacy_key: Option<Name>,
        role_defaults: BTreeSet<Name>,
        risky: bool,
        loss: Option<Loss>,
    ) -> Result<Self, Refusal> {
        if act_power_name(verb.as_str()).as_ref() != Some(&branch_power) {
            return Err(Refusal::new(
                words::PAYLOAD_UNREADABLE,
                format!("act power {branch_power} does not match verb {verb}"),
            ));
        }
        if ordinary_power == branch_power {
            return Err(Refusal::new(
                words::PAYLOAD_UNREADABLE,
                format!(
                    "ordinary power {ordinary_power} cannot equal privileged act power {branch_power}"
                ),
            ));
        }
        if let Some(ref key) = legacy_key
            && owner_open_key(verb.as_str()).as_ref() != Some(key)
        {
            return Err(Refusal::new(
                words::PAYLOAD_UNREADABLE,
                format!("legacy key {key} does not match verb {verb}"),
            ));
        }
        if role_defaults.contains(&roles::OWNER) {
            return Err(Refusal::new(
                words::OWNER_BY_STRUCTURE,
                "Owner holds every power by structure and is never listed as a role default",
            ));
        }
        Ok(Self {
            owner,
            pin_hash,
            verb,
            ordinary_power,
            branch_power,
            legacy_key,
            role_defaults,
            risky,
            loss,
        })
    }

    /// Constructs a legacy-registered descriptor (empty `role_defaults`, `risky = true`).
    pub fn from_legacy_registration(
        owner: Name,
        pin_hash: Option<[u8; 32]>,
        verb: Name,
        ordinary_power: Name,
        legacy_key: Name,
        loss: Option<Loss>,
    ) -> Result<Self, Refusal> {
        let branch_power = act_power_name(verb.as_str()).ok_or_else(|| {
            Refusal::new(
                words::PAYLOAD_UNREADABLE,
                format!("verb {verb} does not yield a valid act power name"),
            )
        })?;
        Self::new(
            owner,
            pin_hash,
            verb,
            ordinary_power,
            branch_power,
            Some(legacy_key),
            BTreeSet::new(),
            true,
            loss,
        )
    }

    /// Returns a copy with additional shipped role defaults (for declaration-row consumers and tests).
    pub fn with_role_defaults(mut self, role_defaults: BTreeSet<Name>) -> Result<Self, Refusal> {
        if role_defaults.contains(&roles::OWNER) {
            return Err(Refusal::new(
                words::OWNER_BY_STRUCTURE,
                "Owner holds every power by structure and is never listed as a role default",
            ));
        }
        self.role_defaults = role_defaults;
        Ok(self)
    }

    pub fn owner(&self) -> &Name {
        &self.owner
    }
    pub fn pin_hash(&self) -> Option<[u8; 32]> {
        self.pin_hash
    }
    pub fn verb(&self) -> &Name {
        &self.verb
    }
    pub fn ordinary_power(&self) -> &Name {
        &self.ordinary_power
    }
    pub fn branch_power(&self) -> &Name {
        &self.branch_power
    }
    pub fn legacy_key(&self) -> Option<&Name> {
        self.legacy_key.as_ref()
    }
    pub fn role_defaults(&self) -> &BTreeSet<Name> {
        &self.role_defaults
    }
    pub fn is_risky(&self) -> bool {
        self.risky
    }
    pub fn loss(&self) -> Option<Loss> {
        self.loss
    }
}

// ---------------------------------------------------------------------------------------------
// Grant-owned role power table & RolePowerChange
// ---------------------------------------------------------------------------------------------

/// True when `reach` is a valid reach for a role-power cell: either [`Reach::Vault`] or a Project
/// (`Reach::At(place)` with `place.project != Axis::Whole`).
pub fn is_valid_role_power_reach(reach: &Reach) -> bool {
    match reach {
        Reach::Vault => true,
        Reach::At(place) => place.project != Axis::Whole,
    }
}

/// One cell of Grant's effective role-power table: `(role, exact act power, Vault or Project)`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RolePowerCell {
    pub role: Name,
    pub power: Name,
    pub reach: Reach,
}

impl RolePowerCell {
    pub fn new(role: Name, power: Name, reach: Reach) -> Result<Self, Refusal> {
        if role == roles::OWNER {
            return Err(Refusal::new(
                words::OWNER_BY_STRUCTURE,
                "an Owner holds every power by structure and is not edited by role power changes",
            ));
        }
        if verb_of_act_power(&power).is_none() {
            return Err(Refusal::new(
                words::PAYLOAD_UNREADABLE,
                format!("{power} is not a validated act power (expected x.power.y)"),
            ));
        }
        if !is_valid_role_power_reach(&reach) {
            return Err(Refusal::new(
                words::PAYLOAD_UNREADABLE,
                "a role power change applies only at Reach::Vault or a Project reach",
            ));
        }
        Ok(Self { role, power, reach })
    }
}

/// One signed Grant operation over `(role, exact act power, reach, desired membership, observed
/// basis)` (`act_kinds::ROLE_POWER_CHANGE`), with a row-only equivalent on one machine.
///
/// - `member = true`: grants `power` to `role` at `reach` (including future members). A Project
///   `reach` grants to the role at that Project alone, without changing Vault membership.
/// - `member = false`: takes `power` off `role` at `reach` (explicit off even after shipped preset
///   expansion, including future members).
/// - Concurrent edits to distinct `(role, power, reach)` cells fold independently.
/// - On the same cell, GR-3 grant/end semantics hold: an off (`member = false`) dominates any
///   concurrent on (`member = true`) that did not know of it, in every fold order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolePowerChange {
    pub role: Name,
    pub power: Name,
    pub reach: Reach,
    pub member: bool,
    pub observed_basis: Vec<ActId>,
}

impl RolePowerChange {
    pub fn new(
        role: Name,
        power: Name,
        reach: Reach,
        member: bool,
        mut observed_basis: Vec<ActId>,
    ) -> Result<Self, Refusal> {
        let cell = RolePowerCell::new(role, power, reach)?;
        observed_basis.sort();
        observed_basis.dedup();
        Ok(Self {
            role: cell.role,
            power: cell.power,
            reach: cell.reach,
            member,
            observed_basis,
        })
    }

    pub fn give(
        role: Name,
        power: Name,
        reach: Reach,
        observed_basis: Vec<ActId>,
    ) -> Result<Self, Refusal> {
        Self::new(role, power, reach, true, observed_basis)
    }

    pub fn take(
        role: Name,
        power: Name,
        reach: Reach,
        observed_basis: Vec<ActId>,
    ) -> Result<Self, Refusal> {
        Self::new(role, power, reach, false, observed_basis)
    }

    pub fn cell(&self) -> Result<RolePowerCell, Refusal> {
        RolePowerCell::new(self.role.clone(), self.power.clone(), self.reach)
    }
}

/// One accepted entry in a cell's causal history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RolePowerRecord {
    pub(crate) act: Option<ActId>,
    pub(crate) member: bool,
    pub(crate) giver: Giver,
    pub(crate) parent: Option<GrantId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) observed_basis: Vec<ActId>,
    /// Earlier entries on this same cell that were in the act's causal history when folded.
    /// Captures causal dominance on a single cell so live evaluation needs no external `Ancestry`.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) seen_cell_acts: BTreeSet<ActId>,
    /// Grants that authorized a `member == true` change (`ASSIGN_ROLE` + `cell.power`, or Owner
    /// Grant), tracked so a concurrent unseen take-back voids the change in both arrival orders.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) auth_grants: BTreeSet<GrantId>,
    /// Concurrent unseen take-back acts that reached one of `auth_grants` (GR-3 / Card T2).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) voided_by: BTreeSet<ActId>,
}

/// Materialized row projection of one role-power cell in `grant.grant`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolePowerRow {
    pub cell: RolePowerCell,
    pub member: bool,
    pub giver: Giver,
    pub parent: Option<GrantId>,
    pub act: Option<ActId>,
}

/// Effective decision of a single `(role, power, reach)` cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoleCellDecision {
    On {
        act: Option<ActId>,
        giver: Giver,
        parent: Option<GrantId>,
    },
    ExplicitOff,
}

/// Effective state of `(role, power)` at a target `(reach, chain)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoleCellEffective {
    On {
        role_reach: Reach,
        role_change_act: Option<ActId>,
        from_default: bool,
        giver: Giver,
    },
    ExplicitOff,
}

/// Per-cell causal history for Grant's effective role-power table.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) struct RolePowerHistory {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) entries: BTreeMap<ActId, RolePowerRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) linear: Option<RolePowerRecord>,
}

impl RolePowerHistory {
    pub(crate) fn apply_rooted(&mut self, act: ActId, record: RolePowerRecord) {
        self.entries.insert(act, record);
    }

    pub(crate) fn apply_linear(&mut self, record: RolePowerRecord) {
        self.linear = Some(record);
    }

    /// True when `on_id` (`member == true`) is voided by a folded or proved concurrent take-back
    /// reaching one of its authorizing Grants (GR-3 / Card T2).
    fn is_record_voided_at(
        on_id: &ActId,
        rec: &RolePowerRecord,
        part: &GrantPart,
        act: &ActAt<'_>,
    ) -> bool {
        if !rec.voided_by.is_empty() {
            return true;
        }
        if !rec.member || rec.auth_grants.is_empty() {
            return false;
        }
        for end in act.ends {
            let Ends::Grant(ended) = &end.ends else {
                continue;
            };
            if *on_id == end.act
                || act.ancestry.is_ancestor(on_id, &end.act)
                || act.ancestry.is_ancestor(&end.act, on_id)
            {
                continue;
            }
            if rec.auth_grants.contains(ended) {
                return true;
            }
            let reached = crate::ends::reached_by(
                part,
                *ended,
                |y| act.ancestry.is_ancestor(y, &end.act),
                |y| act.ancestry.is_ancestor(&end.act, y),
            );
            if rec.auth_grants.iter().any(|g| reached.contains(g)) {
                return true;
            }
        }
        false
    }

    /// Evaluates the live state of this cell (order-independent GR-3 grant/end law):
    /// a `member == true` entry survives iff it is not voided and saw EVERY `member == false`
    /// entry on this cell.
    pub(crate) fn evaluate_live(&self) -> Option<RoleCellDecision> {
        if !self.entries.is_empty() {
            let active: Vec<(&ActId, &RolePowerRecord)> = self
                .entries
                .iter()
                .filter(|(_, r)| r.voided_by.is_empty())
                .collect();
            if active.is_empty() {
                return None;
            }
            let offs: Vec<ActId> = active
                .iter()
                .filter(|(_, r)| !r.member)
                .map(|(id, _)| **id)
                .collect();
            let surviving = active
                .iter()
                .find(|(_, r)| r.member && offs.iter().all(|off| r.seen_cell_acts.contains(off)));
            return match surviving {
                Some((id, r)) => Some(RoleCellDecision::On {
                    act: Some(**id),
                    giver: r.giver,
                    parent: r.parent,
                }),
                None => Some(RoleCellDecision::ExplicitOff),
            };
        }
        self.linear.as_ref().map(|r| {
            if r.member {
                RoleCellDecision::On {
                    act: r.act,
                    giver: r.giver,
                    parent: r.parent,
                }
            } else {
                RoleCellDecision::ExplicitOff
            }
        })
    }

    /// Evaluates this cell historically at an act's parents with Card T2 proved ends.
    pub(crate) fn evaluate_at(
        &self,
        part: &GrantPart,
        cell: &RolePowerCell,
        act: &ActAt<'_>,
    ) -> Option<RoleCellDecision> {
        if !self.entries.is_empty() {
            // Every off/end that reaches `act` (did NOT see `act`), whether folded or proved.
            let mut reaching_offs: BTreeSet<ActId> = self
                .entries
                .iter()
                .filter(|(id, r)| !r.member && r.voided_by.is_empty() && act.reaches_by(id))
                .map(|(id, _)| *id)
                .collect();
            for end in act.ends {
                if let Ends::RolePower { role, power, reach } = &end.ends
                    && *role == cell.role
                    && *power == cell.power
                    && *reach == cell.reach
                    && act.reaches_by(&end.act)
                {
                    reaching_offs.insert(end.act);
                }
            }
            // Non-voided entries visible at `act`'s parents.
            let visible_ons: Vec<(&ActId, &RolePowerRecord)> = self
                .entries
                .iter()
                .filter(|(id, r)| {
                    r.member
                        && saw(act.parents, act.ancestry, id)
                        && !Self::is_record_voided_at(id, r, part, act)
                })
                .collect();
            let surviving = visible_ons.into_iter().find(|(on_id, r)| {
                reaching_offs.iter().all(|off_id| {
                    r.seen_cell_acts.contains(off_id) || act.ancestry.is_ancestor(off_id, on_id)
                })
            });
            return match surviving {
                Some((id, r)) => Some(RoleCellDecision::On {
                    act: Some(*id),
                    giver: r.giver,
                    parent: r.parent,
                }),
                None if !reaching_offs.is_empty() => Some(RoleCellDecision::ExplicitOff),
                None => None,
            };
        }
        // Check if a proved end not yet folded reaches `act`.
        let proved_off = act.ends.iter().any(|end| {
            matches!(
                &end.ends,
                Ends::RolePower { role, power, reach }
                    if *role == cell.role && *power == cell.power && *reach == cell.reach
            ) && act.reaches_by(&end.act)
        });
        if proved_off {
            return Some(RoleCellDecision::ExplicitOff);
        }
        self.linear.as_ref().map(|r| {
            if r.member {
                RoleCellDecision::On {
                    act: r.act,
                    giver: r.giver,
                    parent: r.parent,
                }
            } else {
                RoleCellDecision::ExplicitOff
            }
        })
    }

    /// Canonical sorted maximal heads of this cell (live or at `act`'s parents).
    pub(crate) fn heads_at(&self, part: &GrantPart, act: Option<&ActAt<'_>>) -> Vec<ActId> {
        let visible: BTreeMap<ActId, &RolePowerRecord> = match act {
            Some(a) => self
                .entries
                .iter()
                .filter(|(id, r)| {
                    saw(a.parents, a.ancestry, id) && !Self::is_record_voided_at(id, r, part, a)
                })
                .map(|(id, r)| (*id, r))
                .collect(),
            None => self
                .entries
                .iter()
                .filter(|(_, r)| r.voided_by.is_empty())
                .map(|(id, r)| (*id, r))
                .collect(),
        };
        let mut seen_by_other = BTreeSet::new();
        for r in visible.values() {
            seen_by_other.extend(r.seen_cell_acts.iter().copied());
            seen_by_other.extend(r.observed_basis.iter().copied());
        }
        visible
            .keys()
            .filter(|id| !seen_by_other.contains(id))
            .copied()
            .collect()
    }

    pub(crate) fn as_known(&self, known: &BTreeSet<ActId>) -> Option<Self> {
        if !self.entries.is_empty() {
            let entries: BTreeMap<ActId, RolePowerRecord> = self
                .entries
                .iter()
                .filter(|(id, _)| known.contains(id))
                .map(|(id, r)| {
                    let mut rec = r.clone();
                    rec.voided_by.retain(|v| known.contains(v));
                    (*id, rec)
                })
                .collect();
            return (!entries.is_empty()).then_some(Self {
                entries,
                linear: None,
            });
        }
        self.linear.clone().map(|linear| Self {
            entries: BTreeMap::new(),
            linear: Some(linear),
        })
    }

    pub(crate) fn to_row(&self, cell: &RolePowerCell) -> Option<RolePowerRow> {
        match self.evaluate_live()? {
            RoleCellDecision::On { act, giver, parent } => Some(RolePowerRow {
                cell: cell.clone(),
                member: true,
                giver,
                parent,
                act,
            }),
            RoleCellDecision::ExplicitOff => {
                let off_rec = self
                    .entries
                    .iter()
                    .rev()
                    .find(|(_, r)| !r.member && r.voided_by.is_empty())
                    .map(|(id, r)| (Some(*id), r.giver, r.parent))
                    .or_else(|| self.linear.as_ref().map(|r| (r.act, r.giver, r.parent)))?;
                Some(RolePowerRow {
                    cell: cell.clone(),
                    member: false,
                    giver: off_rec.1,
                    parent: off_rec.2,
                    act: off_rec.0,
                })
            }
        }
    }

    pub(crate) fn from_row(row: RolePowerRow) -> (RolePowerCell, Self) {
        let rec = RolePowerRecord {
            act: row.act,
            member: row.member,
            giver: row.giver,
            parent: row.parent,
            observed_basis: Vec::new(),
            seen_cell_acts: BTreeSet::new(),
            auth_grants: BTreeSet::new(),
            voided_by: BTreeSet::new(),
        };
        (
            row.cell,
            Self {
                entries: BTreeMap::new(),
                linear: Some(rec),
            },
        )
    }
}

// ---------------------------------------------------------------------------------------------
// Translated legacy vault openings and translated setting.key.<K> Grant powers
// ---------------------------------------------------------------------------------------------

/// Derives the stable, deterministic `GrantId` for a revocable vault Grant translated from a
/// settled `true` historical risky Setting slot (`vault + registered act + canonical source ids`).
pub fn legacy_opening_grant_id(
    vault: Option<VaultId>,
    verb: &Name,
    branch_power: &Name,
    source_ids: &[Id],
) -> GrantId {
    let mut sorted = source_ids.to_vec();
    sorted.sort();
    sorted.dedup();
    let mut fp = Fingerprinter::new(GrantId::PURPOSE);
    fp.part(LEGACY_OPENING_DOMAIN);
    fp.flag(vault.is_some());
    if let Some(v) = vault {
        fp.part(&v.0.to_stored());
    }
    fp.part(verb.as_str().as_bytes());
    fp.part(branch_power.as_str().as_bytes());
    fp.u64(sorted.len() as u64);
    for sid in &sorted {
        fp.part(&sid.to_stored());
    }
    GrantId(fp.finish())
}

/// One revocable vault-level Grant source deterministically derived from a standing settled `true`
/// historical risky `<first>.owner_open.<rest>` Setting slot.
///
/// This is a derived Grant role for holders of `ordinary_power` (including future eligible holders),
/// never a grant of `ordinary_power` to everyone and never expanded to a list of current people.
/// Once closed/taken back, it stays consumed and cannot spring back on reopen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyOpeningGrant {
    pub id: GrantId,
    pub verb: Name,
    pub ordinary_power: Name,
    pub branch_power: Name,
    pub legacy_key: Name,
    pub giver: Giver,
    pub parent: Option<GrantId>,
    pub source_ids: Vec<Id>,
    pub state: GrantState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LegacyOpeningEntry {
    pub(crate) grant: LegacyOpeningGrant,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ended_by: Option<ActId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) cause: Option<crate::ends::EndCause>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) ends: BTreeMap<ActId, crate::ends::EndCause>,
}

impl LegacyOpeningEntry {
    pub(crate) fn record_end(&mut self, by: Option<ActId>, cause: crate::ends::EndCause) {
        self.grant.state = GrantState::Ended;
        match by {
            Some(act) => {
                self.ends.insert(act, cause);
                let (first, how) = self
                    .ends
                    .first_key_value()
                    .map(|(a, c)| (*a, *c))
                    .expect("end recorded");
                (self.ended_by, self.cause) = (Some(first), Some(how));
            }
            None => {
                self.ended_by = self.ended_by.or(by);
                self.cause = self.cause.or(Some(cause));
            }
        }
    }
}

/// Permanent record of a consumed/taken-back legacy vault opening so it cannot revive on reopen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LegacyEndRecord {
    pub(crate) snapshot: LegacyOpeningGrant,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ended_by: Option<ActId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) cause: Option<crate::ends::EndCause>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) ends: BTreeMap<ActId, crate::ends::EndCause>,
}

impl LegacyEndRecord {
    pub(crate) fn from_entry(e: &LegacyOpeningEntry) -> Self {
        let mut snapshot = e.grant.clone();
        snapshot.state = GrantState::Ended;
        Self {
            snapshot,
            ended_by: e.ended_by,
            cause: e.cause,
            ends: e.ends.clone(),
        }
    }

    pub(crate) fn into_entry(&self) -> LegacyOpeningEntry {
        LegacyOpeningEntry {
            grant: self.snapshot.clone(),
            ended_by: self.ended_by,
            cause: self.cause,
            ends: self.ends.clone(),
        }
    }
}

/// Translated act power carried on an existing Grant that holds a live Owner-parented
/// `setting.key.<K>` opening power. Keeps the original Grant's id, holder, giver, Owner parent,
/// base-power condition, reach, bounds, expiry, narrowings, pause/last-use, ends, and unrelated
/// powers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslatedGrantPower {
    pub verb: Name,
    pub ordinary_power: Name,
    pub branch_power: Name,
    pub legacy_key: Name,
}

// ---------------------------------------------------------------------------------------------
// Authenticated binding for new power-backed signed effects
// ---------------------------------------------------------------------------------------------

/// Issuer basis bound by a new power-backed signed effect at its parents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActPowerBasis {
    Owner {
        grant: GrantId,
    },
    Role {
        role: Name,
        membership_grant: GrantId,
        role_reach: Reach,
    },
    Explicit {
        grant: GrantId,
    },
    LegacyOpening {
        grant: GrantId,
    },
}

/// Authenticated authority binding for a new power-backed signed effect: binds exact act power,
/// reach, issuer basis, applicable declaration pin, and observed role revision at the act's parents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActPowerBinding {
    pub power: Name,
    pub reach: Reach,
    pub basis: ActPowerBasis,
    pub declaration_pin: [u8; 32],
    pub role_revision: Vec<ActId>,
}

// ---------------------------------------------------------------------------------------------
// Unified Grant act-power judgement (`Folded::act_power_at` hand-off surface)
// ---------------------------------------------------------------------------------------------

/// Proved route of a call or historical signed act.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActPowerRoute<'a> {
    /// Direct call by `holder` acting for self (`Origin::Host`, `for_whom == holder`).
    Direct {
        direct_owner_eligible: bool,
        machine_reach: AgentReach,
        run_grants: Option<&'a BTreeSet<GrantId>>,
    },
    /// Non-forwarded nested call (`Origin::Nested { carried: None, .. }`) preserving every-holder
    /// checks across `holders`.
    NestedNonForwarded {
        holders: &'a [Holder],
        for_self: bool,
        machine_reach: AgentReach,
        run_grants: Option<&'a BTreeSet<GrantId>>,
    },
    /// Forwarded / carried call (`Origin::Nested { carried: Some(_), .. }`): never direct Owner,
    /// never legacy opening.
    Forwarded {
        holders: &'a [Holder],
        machine_reach: AgentReach,
        run_grants: Option<&'a BTreeSet<GrantId>>,
    },
    /// Acting for another holder, or pack job / work / outcome.
    CarriedOrForAnother {
        holders: &'a [Holder],
        machine_reach: AgentReach,
        run_grants: Option<&'a BTreeSet<GrantId>>,
    },
    /// Historical signed-act replay at the act's parents (preserving signer exclusion).
    Historical {
        direct_owner_eligible: bool,
        signer_excluded: bool,
    },
}

/// Live clock/use context or historical signed-act context for [`ActPowerQuery`].
pub enum ActPowerContext<'a> {
    Live {
        authority_now: Moment,
        recording_now: Moment,
        pause_after: &'a Value,
        last_use_of: &'a dyn Fn(&GrantId) -> Option<Moment>,
    },
    Historical {
        act_moment: Moment,
        act: &'a ActAt<'a>,
    },
}

/// Complete inputs to `Folded::act_power_at` / [`judge_act_power`].
pub struct ActPowerQuery<'a> {
    pub descriptor: &'a ActPowerDescriptor,
    pub holder: Holder,
    pub reach: &'a Reach,
    pub chain: &'a ParentChain,
    pub route: ActPowerRoute<'a>,
    pub context: ActPowerContext<'a>,
    /// Optional pack role presets in force (joined to ordinary role rows when checking ordinary power).
    pub role_presets: Option<&'a BTreeMap<Name, BTreeSet<Name>>>,
}

/// One concrete Grant source authorizing an act power (never `SettingOpen`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActPowerSource {
    /// Structural Owner Grant.
    Owner { grant: GrantId },
    /// Role power cell + holder's standing membership Grant in that role.
    Role {
        role: Name,
        membership_grant: GrantId,
        role_reach: Reach,
        role_change_act: Option<ActId>,
        from_default: bool,
        giver: Giver,
    },
    /// Explicit Grant giving `branch_power` (directly or translated from a live Owner-parented
    /// `setting.key.<K>` on that same Grant).
    Explicit {
        grant: GrantId,
        giver: Giver,
        reach: Reach,
        translated_from: Option<Name>,
        base_power_grant: Option<GrantId>,
        proposal_only: bool,
    },
    /// Single revocable vault-level Grant source derived from a standing settled `true`
    /// historical risky `<first>.owner_open.<rest>` Setting slot.
    LegacyVaultOpening {
        grant: GrantId,
        giver: Giver,
        reach: Reach,
        legacy_key: Name,
        source_ids: Vec<Id>,
        ordinary_grants: Vec<GrantId>,
    },
}

impl ActPowerSource {
    /// Primary `GrantId` of this authorizing source.
    pub fn grant_id(&self) -> GrantId {
        match self {
            ActPowerSource::Owner { grant }
            | ActPowerSource::Role {
                membership_grant: grant,
                ..
            }
            | ActPowerSource::Explicit { grant, .. }
            | ActPowerSource::LegacyVaultOpening { grant, .. } => *grant,
        }
    }
}

/// Affirmative Grant judgement for an act power.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActPowerAllowed {
    pub power: Name,
    pub sources: Vec<ActPowerSource>,
    pub under: Allowed,
    pub proposal_only: bool,
}

impl ActPowerAllowed {
    pub fn primary(&self) -> Option<&ActPowerSource> {
        self.sources.first()
    }
}

/// Effective Grant judgement for a registered act power.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActPowerJudgement {
    Allowed(ActPowerAllowed),
    Missing(Refusal),
}

impl ActPowerJudgement {
    pub fn is_allowed(&self) -> bool {
        matches!(self, ActPowerJudgement::Allowed(_))
    }

    pub fn allowed(&self) -> Option<&ActPowerAllowed> {
        match self {
            ActPowerJudgement::Allowed(a) => Some(a),
            ActPowerJudgement::Missing(_) => None,
        }
    }

    pub fn into_result(self) -> Result<ActPowerAllowed, Refusal> {
        match self {
            ActPowerJudgement::Allowed(a) => Ok(a),
            ActPowerJudgement::Missing(r) => Err(r),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Role-power cell evaluation helpers on GrantPart
// ---------------------------------------------------------------------------------------------

fn distance_for_project_cell(
    cell_place: &Place,
    target: &Place,
    chain: &ParentChain,
) -> Option<u32> {
    if !Reach::At(*cell_place).reaches(&Reach::At(*target), chain) {
        return None;
    }
    let mut best: Option<u32> = None;
    if target.is_inside(cell_place) {
        best = Some(0);
    }
    for (dist, anc) in &chain.ancestors {
        if anc.is_inside(cell_place) {
            best = Some(best.map_or(*dist, |b| b.min(*dist)));
        }
    }
    best
}

impl GrantPart {
    /// Imports existing `grant.role_scope` contents into Grant's own effective role table,
    /// retaining custom rows and removals while stripping any privileged `x.power.y` act powers
    /// so a live Setting cannot vote on act powers.
    pub fn import_role_table(&mut self, value: &Value) {
        self.imported_role_table = RoleTable::import_from_setting(value).ok();
    }

    /// Clears the imported role table (when `grant.role_scope` is undeclared).
    pub fn clear_imported_role_table(&mut self) {
        self.imported_role_table = None;
    }

    /// The imported base role table held by Grant, if present.
    pub fn effective_role_table(&self) -> Option<&RoleTable> {
        self.imported_role_table.as_ref()
    }

    /// Evaluates Grant's effective role table for `(role, power)` at `(reach, chain)`.
    ///
    /// Rules:
    /// - A role absent from `base_table` holds nothing (even if `defaults` names it).
    /// - Nearest matching Project cell along `chain` decides (multi-parent tie: strictest/Off wins).
    /// - Otherwise, the `Reach::Vault` cell decides (explicit Off overrides `defaults`).
    /// - Otherwise, `defaults.contains(role)` decides at `Reach::Vault`.
    #[allow(clippy::too_many_arguments)]
    pub fn role_power_state(
        &self,
        role: &Name,
        power: &Name,
        reach: &Reach,
        chain: &ParentChain,
        base_table: Result<&RoleTable, &Refusal>,
        defaults: &BTreeSet<Name>,
        at: Option<&ActAt<'_>>,
    ) -> Result<Option<RoleCellEffective>, Refusal> {
        if *role == roles::OWNER {
            return Ok(None);
        }
        let table = base_table.map_err(Clone::clone)?;
        if table.powers_of(role).is_none() {
            return Ok(None);
        }
        // 1. Project-scoped cells reaching `reach`.
        if let Reach::At(target_place) = reach
            && let Some(eff) = self.project_role_power_state(role, power, target_place, chain, at)
        {
            return Ok(Some(eff));
        }
        // 2. Vault-level cell (explicit On or explicit Off overriding defaults).
        let vault_cell = RolePowerCell {
            role: role.clone(),
            power: power.clone(),
            reach: Reach::Vault,
        };
        if let Some(hist) = self.role_powers.get(&vault_cell) {
            let dec = match at {
                Some(act_at) => hist.evaluate_at(self, &vault_cell, act_at),
                None => hist.evaluate_live(),
            };
            match dec {
                Some(RoleCellDecision::On { act, giver, .. }) => {
                    return Ok(Some(RoleCellEffective::On {
                        role_reach: Reach::Vault,
                        role_change_act: act,
                        from_default: false,
                        giver,
                    }));
                }
                Some(RoleCellDecision::ExplicitOff) => {
                    return Ok(Some(RoleCellEffective::ExplicitOff));
                }
                None => {}
            }
        }
        // Check proved ends for an unseen Vault off even if `role_powers` had no folded entry yet.
        if let Some(act_at) = at
            && act_at.ends.iter().any(|end| {
                matches!(
                    &end.ends,
                    Ends::RolePower { role: r, power: p, reach: Reach::Vault }
                        if r == role && p == power
                ) && act_at.reaches_by(&end.act)
            })
        {
            return Ok(Some(RoleCellEffective::ExplicitOff));
        }
        // 3. Shipped descriptor role defaults (never for a removed role).
        if defaults.contains(role) {
            return Ok(Some(RoleCellEffective::On {
                role_reach: Reach::Vault,
                role_change_act: None,
                from_default: true,
                giver: Giver::Root,
            }));
        }
        Ok(None)
    }

    fn project_role_power_state(
        &self,
        role: &Name,
        power: &Name,
        target_place: &Place,
        chain: &ParentChain,
        at: Option<&ActAt<'_>>,
    ) -> Option<RoleCellEffective> {
        let mut nearest_dist: Option<u32> = None;
        let mut nearest_matches: Vec<(Reach, RoleCellDecision)> = Vec::new();
        let mut push_match = |dist: u32, cell_reach: Reach, dec: RoleCellDecision| {
            if nearest_dist.is_none_or(|d| dist < d) {
                nearest_dist = Some(dist);
                nearest_matches.clear();
            }
            if nearest_dist == Some(dist) {
                nearest_matches.push((cell_reach, dec));
            }
        };
        for (cell, hist) in &self.role_powers {
            let Reach::At(cell_place) = cell.reach else {
                continue;
            };
            if &cell.role != role || &cell.power != power {
                continue;
            }
            let Some(dist) = distance_for_project_cell(&cell_place, target_place, chain) else {
                continue;
            };
            let dec = match at {
                Some(act_at) => hist.evaluate_at(self, cell, act_at),
                None => hist.evaluate_live(),
            };
            if let Some(dec) = dec {
                push_match(dist, cell.reach, dec);
            }
        }
        // Check proved ends for an unseen Project-scoped off not yet folded into `role_powers`.
        if let Some(act_at) = at {
            for (dist, cell_reach) in
                self.unfolded_proved_project_offs(role, power, target_place, chain, act_at)
            {
                push_match(dist, cell_reach, RoleCellDecision::ExplicitOff);
            }
        }
        if nearest_matches
            .iter()
            .any(|(_, d)| matches!(d, RoleCellDecision::ExplicitOff))
        {
            return Some(RoleCellEffective::ExplicitOff);
        }
        let (role_reach, RoleCellDecision::On { act, giver, .. }) =
            nearest_matches.into_iter().next()?
        else {
            return None;
        };
        Some(RoleCellEffective::On {
            role_reach,
            role_change_act: act,
            from_default: false,
            giver,
        })
    }

    fn unfolded_proved_project_offs(
        &self,
        role: &Name,
        power: &Name,
        target_place: &Place,
        chain: &ParentChain,
        act_at: &ActAt<'_>,
    ) -> Vec<(u32, Reach)> {
        let mut out = Vec::new();
        for end in act_at.ends {
            let Ends::RolePower {
                role: r,
                power: p,
                reach: cell_reach @ Reach::At(cell_place),
            } = &end.ends
            else {
                continue;
            };
            if r != role || p != power || !act_at.reaches_by(&end.act) {
                continue;
            }
            let cell = RolePowerCell {
                role: r.clone(),
                power: p.clone(),
                reach: *cell_reach,
            };
            if self.role_powers.contains_key(&cell) {
                continue;
            }
            if let Some(dist) = distance_for_project_cell(cell_place, target_place, chain) {
                out.push((dist, *cell_reach));
            }
        }
        out
    }

    /// Keep descriptor defaults through every sponsor. Outside a registered
    /// act-power judgement the role table alone supplies the defaults.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn role_power_allows_at(
        &self,
        role: &Name,
        power: &Name,
        reach: &Reach,
        chain: &ParentChain,
        table: Result<&RoleTable, &Refusal>,
        at_parents: Option<AtParents<'_>>,
        shipped: Option<&BTreeSet<Name>>,
    ) -> Result<bool, Refusal> {
        let effective = match &self.imported_role_table {
            Some(t) => Ok(t),
            None => table,
        };
        let act_at = at_parents.and_then(|a| a.act);
        let mut defaults = BTreeSet::new();
        if let Ok(t) = effective
            && t.powers_of(role).is_some_and(|s| s.contains(power))
        {
            defaults.insert(role.clone());
        }
        Ok(matches!(
            self.role_power_state(
                role,
                power,
                reach,
                chain,
                effective,
                shipped.unwrap_or(&defaults),
                act_at.as_ref()
            )?,
            Some(RoleCellEffective::On { .. })
        ))
    }

    /// Every act power currently enabled for `role` at `reach` via Grant's `role_powers`
    /// (used by `give` so a non-Owner assigning a role must also hold every act power that role
    /// carries there).
    pub(crate) fn active_role_powers_for(
        &self,
        role: &Name,
        reach: &Reach,
        chain: &ParentChain,
        table: Result<&RoleTable, &Refusal>,
    ) -> BTreeSet<Name> {
        let mut candidates: BTreeSet<Name> = BTreeSet::new();
        for cell in self.role_powers.keys() {
            if &cell.role == role {
                candidates.insert(cell.power.clone());
            }
        }
        let empty = BTreeSet::new();
        candidates
            .into_iter()
            .filter(|power| {
                matches!(
                    self.role_power_state(role, power, reach, chain, table, &empty, None),
                    Ok(Some(RoleCellEffective::On { .. }))
                )
            })
            .collect()
    }

    /// Distinct Project places that have at least one folded `RolePowerChange` cell.
    pub fn role_power_places(&self) -> Vec<Place> {
        let mut places = Vec::new();
        for cell in self.role_powers.keys() {
            if let Reach::At(place) = cell.reach
                && !places.contains(&place)
            {
                places.push(place);
            }
        }
        places
    }

    /// Canonical sorted revision heads of one role-power cell (live or at `act`'s parents).
    pub fn role_power_heads(&self, cell: &RolePowerCell, act: Option<&ActAt<'_>>) -> Vec<ActId> {
        self.role_powers
            .get(cell)
            .map(|h| h.heads_at(self, act))
            .unwrap_or_default()
    }

    /// True when a folded `RolePowerChange` act was voided by a concurrent unseen take-back
    /// reaching one of its authorizing Grants (GR-3 / Card T2).
    pub fn is_role_power_change_voided(&self, act: &ActId) -> bool {
        self.role_powers.values().any(|hist| {
            hist.entries
                .get(act)
                .is_some_and(|rec| !rec.voided_by.is_empty())
        })
    }

    /// Preserves a proved legacy vault opening from the take-back's own branch when a concurrent
    /// Setting act cleared, falsified, or unmarked the slot before this proved take-back landed in
    /// pass 2 so `TAKE_BACK(id)` always records `id` in `legacy_take_backs` in every arrival order.
    pub fn ensure_legacy_opening_from(&mut self, proved_at: &GrantPart, id: &GrantId) {
        if self.legacy_openings.contains_key(id) || self.legacy_take_backs.contains_key(id) {
            return;
        }
        if let Some(entry) = proved_at.legacy_openings.get(id) {
            let mut restored = entry.clone();
            restored.grant.state = GrantState::Standing;
            restored.ended_by = None;
            restored.cause = None;
            restored.ends.clear();
            self.legacy_openings.insert(*id, restored);
        }
    }

    /// Materialized role-power cell rows held by this part.
    pub fn role_power_rows(&self) -> Vec<RolePowerRow> {
        self.role_powers
            .iter()
            .filter_map(|(cell, hist)| hist.to_row(cell))
            .collect()
    }

    /// A translated legacy vault opening Grant and its standing.
    pub fn legacy_opening(&self, id: &GrantId) -> Option<(&LegacyOpeningGrant, GrantState)> {
        self.legacy_openings
            .get(id)
            .map(|e| (&e.grant, e.grant.state))
    }

    /// Every translated legacy vault opening Grant held in this part.
    pub fn legacy_openings(&self) -> impl Iterator<Item = (&LegacyOpeningGrant, GrantState)> {
        self.legacy_openings
            .values()
            .map(|e| (&e.grant, e.grant.state))
    }

    /// The standing translated legacy vault opening Grant for `verb`, if any.
    pub fn legacy_opening_for_verb(&self, verb: &Name) -> Option<&LegacyOpeningGrant> {
        self.legacy_openings
            .values()
            .find(|e| e.grant.verb == *verb && e.grant.state == GrantState::Standing)
            .map(|e| &e.grant)
    }

    /// True when a translated legacy opening for `key` was explicitly closed/consumed (taken back)
    /// and no standing legacy opening exists for `key`.
    pub fn is_legacy_opening_closed_for_key(&self, key: &Name) -> bool {
        let has_standing = self
            .legacy_openings
            .values()
            .any(|e| e.grant.legacy_key == *key && e.grant.state == GrantState::Standing);
        if has_standing {
            return false;
        }
        self.legacy_take_backs
            .values()
            .any(|r| r.snapshot.legacy_key == *key)
            || self
                .legacy_openings
                .values()
                .any(|e| e.grant.legacy_key == *key && e.grant.state == GrantState::Ended)
    }

    /// True when a translated legacy opening for `verb` was explicitly closed/consumed (taken back)
    /// and no standing legacy opening exists for `verb`.
    pub fn is_legacy_opening_closed_for_verb(&self, verb: &Name) -> bool {
        let has_standing = self
            .legacy_openings
            .values()
            .any(|e| e.grant.verb == *verb && e.grant.state == GrantState::Standing);
        if has_standing {
            return false;
        }
        self.legacy_take_backs
            .values()
            .any(|r| r.snapshot.verb == *verb)
            || self
                .legacy_openings
                .values()
                .any(|e| e.grant.verb == *verb && e.grant.state == GrantState::Ended)
    }

    /// True when a specific legacy opening `id` was ended by an end that reaches `act` (Card T2).
    pub fn is_legacy_opening_ended_for_act(&self, id: &GrantId, act: &ActAt<'_>) -> bool {
        if let Some(rec) = self.legacy_take_backs.get(id) {
            if rec.ends.is_empty() {
                // One-machine linear end: always ended.
                return true;
            }
            if rec.ends.keys().any(|end| act.reaches_by(end)) {
                return true;
            }
        }
        if let Some(entry) = self.legacy_openings.get(id)
            && entry.grant.state == GrantState::Ended
        {
            if entry.ends.is_empty() {
                return true;
            }
            if entry.ends.keys().any(|end| act.reaches_by(end)) {
                return true;
            }
        }
        act.ends
            .iter()
            .any(|end| matches!(end.ends, Ends::Grant(g) if g == *id) && act.reaches_by(&end.act))
    }

    /// Deterministically synchronizes `legacy_openings` from the currently settled-true registered
    /// legacy Setting slots.
    ///
    /// - Any `source_id` previously closed/taken back (`legacy_take_backs`) stays `Ended` forever
    ///   and can never spring back on reopen or refold.
    /// - Any active slot not in `legacy_take_backs` stands as `GrantState::Standing`.
    /// - Any non-taken-back slot that is no longer settled `true` is dropped.
    pub fn sync_legacy_openings(&mut self, active_slots: Vec<LegacyOpeningGrant>) {
        let mut next: BTreeMap<GrantId, LegacyOpeningEntry> = BTreeMap::new();
        for (id, rec) in &self.legacy_take_backs {
            next.insert(*id, rec.into_entry());
        }
        for mut grant in active_slots {
            if let Some(rec) = self.legacy_take_backs.get(&grant.id) {
                next.insert(grant.id, rec.into_entry());
            } else {
                grant.state = GrantState::Standing;
                next.insert(
                    grant.id,
                    LegacyOpeningEntry {
                        grant,
                        ended_by: None,
                        cause: None,
                        ends: BTreeMap::new(),
                    },
                );
            }
        }
        self.legacy_openings = next;
    }

    /// Deterministically synchronizes translated act powers (`setting.key.<K>` -> `x.power.y`) on
    /// existing standing Grants with strict live Owner provenance.
    pub fn sync_translated_grants(
        &mut self,
        descriptors: &[ActPowerDescriptor],
        people: &PeoplePart,
    ) {
        let mut next: BTreeMap<GrantId, BTreeMap<Name, TranslatedGrantPower>> = BTreeMap::new();
        if descriptors.is_empty() {
            self.translated_grants = next;
            return;
        }
        // Precompute registered `(setting_key_power, descriptor)` table.
        let mut by_setting_power: BTreeMap<Name, &ActPowerDescriptor> = BTreeMap::new();
        for desc in descriptors {
            if let Some(key) = desc.legacy_key()
                && let Some(sk_power) = setting_key_power(key)
            {
                by_setting_power.insert(sk_power, desc);
            }
        }
        if by_setting_power.is_empty() {
            self.translated_grants = next;
            return;
        }
        for (id, entry) in &self.grants {
            if entry.state != GrantState::Standing {
                continue;
            }
            let Some(person) = entry.grant.holder.as_person() else {
                continue;
            };
            if !people.is_in(&person) {
                continue;
            }
            if strict_owner_giver(&entry.grant, person, self, people).is_none() {
                continue;
            }
            let mut translated = BTreeMap::new();
            for p in &entry.grant.powers {
                if let Some(desc) = by_setting_power.get(p) {
                    let Some(key) = desc.legacy_key() else {
                        continue;
                    };
                    translated.insert(
                        desc.branch_power().clone(),
                        TranslatedGrantPower {
                            verb: desc.verb().clone(),
                            ordinary_power: desc.ordinary_power().clone(),
                            branch_power: desc.branch_power().clone(),
                            legacy_key: key.clone(),
                        },
                    );
                }
            }
            if !translated.is_empty() {
                next.insert(*id, translated);
            }
        }
        self.translated_grants = next;
    }

    /// Returns the translated act powers on Grant `id`, if any.
    pub fn translated_act_powers(
        &self,
        id: &GrantId,
    ) -> Option<&BTreeMap<Name, TranslatedGrantPower>> {
        self.translated_grants.get(id)
    }
}

// ---------------------------------------------------------------------------------------------
// Unified judgement (`judge_act_power`)
// ---------------------------------------------------------------------------------------------

struct JudgeCtx<'a> {
    part: &'a GrantPart,
    people: &'a PeoplePart,
    query: &'a ActPowerQuery<'a>,
    effective_table: Result<&'a RoleTable, &'a Refusal>,
    defaults: &'a BTreeSet<Name>,
    at_parents: Option<AtParents<'a>>,
    at_act: Option<ActAt<'a>>,
    now: Moment,
    pause_ctx: Option<(Moment, &'a Value, &'a dyn Fn(&GrantId) -> Option<Moment>)>,
    run_grants: Option<&'a BTreeSet<GrantId>>,
    historical_legacy: Option<&'a LegacyOpeningGrant>,
}

impl<'a> JudgeCtx<'a> {
    fn in_ceiling(&self, id: GrantId) -> bool {
        self.run_grants.is_none_or(|set| set.contains(&id))
    }

    fn check_paused(&self, g: &Grant) -> Result<(), Refusal> {
        match self.pause_ctx {
            Some((rec_now, pause_after, last_use_of))
                if pause_after.as_int().is_some()
                    && crate::access::is_app_or_agent(&g.holder, self.people) =>
            {
                crate::access::paused(g, last_use_of(&g.id), pause_after, self.people, rec_now)
            }
            _ => Ok(()),
        }
    }

    fn sponsor(&self, g: &Grant) -> Option<GrantId> {
        if g.kind.is_delegate() {
            g.parent
        } else {
            self.part.bound_parent(g.id)
        }
    }

    fn check_delegate_parents_paused(&self, ver: &Grant) -> Result<(), Refusal> {
        self.check_sponsors_paused(self.sponsor(ver))
    }

    fn check_sponsors_paused(&self, mut cur: Option<GrantId>) -> Result<(), Refusal> {
        if !matches!(self.pause_ctx, Some((_, pause_after, _)) if pause_after.as_int().is_some()) {
            return Ok(());
        }
        let mut walk = crate::judge::Walk::new(self.part);
        while let Some(id) = cur {
            if !walk.step(id) {
                break;
            }
            let Some(g) = version_of(self.part, &id, self.at_parents) else {
                break;
            };
            self.check_paused(&g)?;
            cur = self.sponsor(&g);
        }
        Ok(())
    }

    fn enforce_machine_reach(
        &self,
        machine_reach: AgentReach,
        allowed: ActPowerAllowed,
    ) -> ActPowerJudgement {
        let is_agent = self
            .query
            .holder
            .as_person()
            .is_some_and(|p| self.people.kind(&p) == Some(PersonKind::Agent));
        if is_agent && machine_reach == AgentReach::Proposes {
            ActPowerJudgement::Missing(Refusal::new(
                words::MACHINE_NOT_NAMED,
                "this machine is not named for the agent: its writes wait as proposals, and a holder taps",
            ))
        } else {
            ActPowerJudgement::Allowed(allowed)
        }
    }

    fn eval_ordinary(&self, h: Holder) -> Result<(Basis, BTreeMap<Id, u64>, bool), Refusal> {
        let desc = self.query.descriptor;
        if let Some(p) = h.as_person() {
            if !self.people.is_in(&p) {
                return Err(Refusal::new(
                    words::NOT_STANDING,
                    "the actor is not in the vault",
                ));
            }
            if let Some(owner_grant) = owner_grant_at(p, self.part, self.people, self.at_parents)
                && self.in_ceiling(owner_grant)
            {
                return Ok((Basis::Owner(owner_grant), BTreeMap::new(), false));
            }
        }
        let mut proposal: Option<(Basis, BTreeMap<Id, u64>)> = None;
        let mut first_err: Option<Refusal> = None;
        for g in candidates(self.part, &h, self.at_parents) {
            if !self.in_ceiling(g.id) {
                continue;
            }
            let Some(ver) = version_of(self.part, &g.id, self.at_parents) else {
                continue;
            };
            if let Err(r) = self
                .check_paused(&ver)
                .and_then(|()| self.check_delegate_parents_paused(&ver))
            {
                first_err.get_or_insert(r);
                continue;
            }
            match grant_gives(
                self.part,
                g.id,
                desc.ordinary_power(),
                self.query.reach,
                self.effective_table,
                self.people,
                self.query.chain,
                self.now,
                false,
                0,
                Some(crate::judge::GrantContext {
                    at: self.at_parents,
                    defaults: Some(self.defaults),
                }),
            ) {
                Ok(Some((false, maxima))) => return Ok((Basis::Grant(g.id), maxima, false)),
                Ok(Some((true, maxima))) => {
                    proposal.get_or_insert((Basis::Grant(g.id), maxima));
                }
                Ok(None) => {}
                Err(r) => first_err = Some(r),
            }
        }
        if let Some((basis, maxima)) = proposal {
            return Ok((basis, maxima, true));
        }
        Err(first_err.unwrap_or_else(|| {
            Refusal::new(
                words::MISSING_POWER,
                format!(
                    "no standing Grant gives ordinary power {} here",
                    desc.ordinary_power()
                ),
            )
        }))
    }

    fn delegate_parent_ok(&self, ver: &Grant, power: &Name) -> bool {
        let Some(parent) = self.sponsor(ver) else {
            return !ver.kind.is_delegate();
        };
        self.check_sponsors_paused(Some(parent)).is_ok()
            && matches!(
                grant_gives(
                    self.part,
                    parent,
                    power,
                    self.query.reach,
                    self.effective_table,
                    self.people,
                    self.query.chain,
                    self.now,
                    false,
                    1,
                    Some(crate::judge::GrantContext {
                        at: self.at_parents,
                        defaults: Some(self.defaults),
                    })
                ),
                Ok(Some((false, _)))
            )
    }

    fn conditional_sources(&self, holder: Holder, power: &Name, dst: &mut SourceAcc) {
        for c in self
            .part
            .conditional(holder, true, power, self.now, self.at_parents)
        {
            if !self.in_ceiling(c.id)
                || self
                    .check_sponsors_paused(Some(c.give.authored_under))
                    .is_err()
            {
                continue;
            }
            if let Ok(Some((false, maxima))) = grant_gives(
                self.part,
                c.id,
                power,
                self.query.reach,
                self.effective_table,
                self.people,
                self.query.chain,
                self.now,
                false,
                0,
                Some(crate::judge::GrantContext {
                    at: self.at_parents,
                    defaults: Some(self.defaults),
                }),
            ) {
                let src = ActPowerSource::Explicit {
                    grant: c.id,
                    giver: c.giver,
                    reach: c.give.reach,
                    translated_from: None,
                    base_power_grant: None,
                    proposal_only: false,
                };
                dst.push(holder, Basis::Grant(c.id), src, maxima);
            }
        }
    }

    fn eval_direct_or_role(
        &self,
        h: Holder,
        allow_owner_in_chain: bool,
    ) -> Result<(Vec<ActPowerSource>, Allowed, bool), Refusal> {
        let branch_power = self.query.descriptor.branch_power();
        if let Some(p) = h.as_person() {
            if !self.people.is_in(&p) {
                return Err(Refusal::new(
                    words::NOT_STANDING,
                    "the actor is not in the vault",
                ));
            }
            if allow_owner_in_chain
                && let Some(owner_grant) =
                    owner_grant_at(p, self.part, self.people, self.at_parents)
                && self.in_ceiling(owner_grant)
            {
                return Ok((
                    vec![ActPowerSource::Owner { grant: owner_grant }],
                    Allowed {
                        under: vec![Under {
                            holder: h,
                            basis: Basis::Owner(owner_grant),
                        }],
                        line_maxima: BTreeMap::new(),
                    },
                    false,
                ));
            }
        }
        let mut ord = SourceAcc::default();
        let mut prop = SourceAcc::default();
        let mut first_err: Option<Refusal> = None;

        for g in candidates(self.part, &h, self.at_parents) {
            if !self.in_ceiling(g.id) {
                continue;
            }
            let Some(ver) = version_of(self.part, &g.id, self.at_parents) else {
                continue;
            };
            if !self.grant_reaches_unexpired(&ver, branch_power) {
                continue;
            }
            if let Err(r) = self.check_paused(&ver) {
                first_err.get_or_insert(r);
                continue;
            }
            if !self.delegate_parent_ok(&ver, branch_power) {
                continue;
            }
            if ver.powers.contains(branch_power) {
                let src = ActPowerSource::Explicit {
                    grant: ver.id,
                    giver: ver.giver,
                    reach: ver.reach,
                    translated_from: None,
                    base_power_grant: None,
                    proposal_only: ver.kind.is_proposal(),
                };
                let dst = if ver.kind.is_proposal() {
                    &mut prop
                } else {
                    &mut ord
                };
                dst.push(h, Basis::Grant(ver.id), src, ver.line_maxima.clone());
                continue;
            }
            if let Some(ref role) = ver.role
                && *role != roles::OWNER
            {
                match self.part.role_power_state(
                    role,
                    branch_power,
                    self.query.reach,
                    self.query.chain,
                    self.effective_table,
                    self.defaults,
                    self.at_act.as_ref(),
                ) {
                    Ok(Some(RoleCellEffective::On {
                        role_reach,
                        role_change_act,
                        from_default,
                        giver,
                    })) => {
                        let dst = if ver.kind.is_proposal() {
                            &mut prop
                        } else {
                            &mut ord
                        };
                        dst.push(
                            h,
                            Basis::Grant(ver.id),
                            ActPowerSource::Role {
                                role: role.clone(),
                                membership_grant: ver.id,
                                role_reach,
                                role_change_act,
                                from_default,
                                giver,
                            },
                            ver.line_maxima.clone(),
                        );
                    }
                    Ok(_) => {}
                    Err(r) => first_err = Some(r),
                }
            }
        }
        self.conditional_sources(h, branch_power, &mut ord);
        ord.finish_or(prop, first_err, branch_power)
    }

    fn grant_reaches_unexpired(&self, ver: &Grant, branch_power: &Name) -> bool {
        if ver.kind.ends().is_some_and(|ends| self.now >= ends) {
            return false;
        }
        if !ver.reach.reaches(self.query.reach, self.query.chain) {
            return false;
        }
        !ver.narrowings.iter().any(|n| {
            n.removes.contains(branch_power) && n.at.reaches(self.query.reach, self.query.chain)
        })
    }

    fn collect_translated_grants(
        &self,
        base_basis: Basis,
        base_maxima: &BTreeMap<Id, u64>,
        base_is_proposal: bool,
        ord: &mut SourceAcc,
        prop: &mut SourceAcc,
        first_err: &mut Option<Refusal>,
    ) {
        let desc = self.query.descriptor;
        let branch_power = desc.branch_power();
        let Some(person) = self.query.holder.as_person() else {
            return;
        };
        let Some(legacy_key) = desc.legacy_key() else {
            return;
        };
        let Some(sk_power) = setting_key_power(legacy_key) else {
            return;
        };
        for g in candidates(self.part, &self.query.holder, self.at_parents) {
            if !self.in_ceiling(g.id) {
                continue;
            }
            let Some(ver) = version_of(self.part, &g.id, self.at_parents) else {
                continue;
            };
            if ver.holder != Holder::person(person)
                || !ver.powers.contains(&sk_power)
                || !self.delegate_parent_ok(&ver, &sk_power)
                || ver.kind.ends().is_some_and(|ends| self.now >= ends)
                || !ver.reach.reaches(self.query.reach, self.query.chain)
            {
                continue;
            }
            let narrowed = ver.narrowings.iter().any(|n| {
                (n.removes.contains(&sk_power) || n.removes.contains(branch_power))
                    && n.at.reaches(self.query.reach, self.query.chain)
            });
            if narrowed {
                continue;
            }
            if let Err(r) = self.check_paused(&ver) {
                first_err.get_or_insert(r);
                continue;
            }
            let giver = match self.at_parents {
                Some(_) => {
                    strict_owner_giver_at(&ver, person, self.part, self.people, self.at_parents)
                }
                None => strict_owner_giver(&ver, person, self.part, self.people),
            };
            let Some(giver_person) = giver else {
                continue;
            };
            let is_prop = ver.kind.is_proposal() || base_is_proposal;
            let src = ActPowerSource::Explicit {
                grant: ver.id,
                giver: Giver::Person(giver_person),
                reach: ver.reach,
                translated_from: Some(legacy_key.clone()),
                base_power_grant: base_basis.grant(),
                proposal_only: is_prop,
            };
            let mut merged_maxima = base_maxima.clone();
            merge_min(&mut merged_maxima, ver.line_maxima.clone());
            let leg = Allowed {
                under: vec![
                    Under {
                        holder: self.query.holder,
                        basis: base_basis,
                    },
                    Under {
                        holder: self.query.holder,
                        basis: Basis::Grant(ver.id),
                    },
                ],
                line_maxima: merged_maxima,
            };
            let dst = if is_prop { &mut *prop } else { &mut *ord };
            dst.push_allowed(src, leg);
        }
    }

    fn eval_multi_holder(
        &self,
        holders: &[Holder],
        legacy_vault_eligible: bool,
        machine_reach: AgentReach,
    ) -> ActPowerJudgement {
        let desc = self.query.descriptor;
        let branch_power = desc.branch_power();
        if holders.is_empty() {
            return ActPowerJudgement::Missing(Refusal::new(
                words::MISSING_POWER,
                "no holder to judge under",
            ));
        }
        let allow_owner_in_chain = matches!(
            self.query.route,
            ActPowerRoute::NestedNonForwarded { for_self: true, .. }
        );
        let mut all_sources = Vec::new();
        let mut chain_sources = Vec::new();
        let mut all_under = Allowed {
            under: Vec::new(),
            line_maxima: BTreeMap::new(),
        };
        let mut any_proposal = false;
        let mut multi_err: Option<Refusal> = None;
        for &h in holders {
            match self.eval_direct_or_role(h, allow_owner_in_chain) {
                Ok((srcs, allowed, prop)) => {
                    if h == self.query.holder {
                        all_sources.extend(
                            srcs.into_iter()
                                .filter(|s| !matches!(s, ActPowerSource::Owner { .. })),
                        );
                    } else {
                        chain_sources.extend(srcs);
                    }
                    all_under = all_under.merged_with(allowed);
                    any_proposal |= prop;
                }
                Err(r) => {
                    multi_err = Some(r);
                    break;
                }
            }
        }
        if all_sources.is_empty() && allow_owner_in_chain {
            all_sources = chain_sources;
        }
        if multi_err.is_none() && !all_sources.is_empty() {
            return self.enforce_machine_reach(
                machine_reach,
                ActPowerAllowed {
                    power: branch_power.clone(),
                    sources: all_sources,
                    under: all_under,
                    proposal_only: any_proposal,
                },
            );
        }
        if legacy_vault_eligible
            && self.query.holder.kind == HolderKind::Person
            && let Some(allowed) = self.eval_multi_legacy_opening(holders)
        {
            return self.enforce_machine_reach(machine_reach, allowed);
        }
        ActPowerJudgement::Missing(multi_err.unwrap_or_else(|| {
            Refusal::new(
                words::MISSING_POWER,
                format!("no standing Grant gives {branch_power} across all holders here"),
            )
        }))
    }

    fn eval_multi_legacy_opening(&self, holders: &[Holder]) -> Option<ActPowerAllowed> {
        let desc = self.query.descriptor;
        let legacy = find_legacy_opening(
            self.part,
            desc,
            self.at_act.as_ref(),
            self.historical_legacy,
        )?;
        if !self.in_ceiling(legacy.id) {
            return None;
        }
        let mut ord_grants = Vec::new();
        let mut ord_under = Allowed {
            under: Vec::new(),
            line_maxima: BTreeMap::new(),
        };
        let mut ord_proposal = false;
        for &h in holders {
            let (basis, maxima, prop) = self.eval_ordinary(h).ok()?;
            if let Some(gid) = basis.grant() {
                ord_grants.push(gid);
            }
            ord_under = ord_under.merged_with(Allowed {
                under: vec![Under { holder: h, basis }],
                line_maxima: maxima,
            });
            ord_proposal |= prop;
        }
        ord_under.under.push(Under {
            holder: self.query.holder,
            basis: Basis::Grant(legacy.id),
        });
        Some(ActPowerAllowed {
            power: desc.branch_power().clone(),
            sources: vec![ActPowerSource::LegacyVaultOpening {
                grant: legacy.id,
                giver: legacy.giver,
                reach: Reach::Vault,
                legacy_key: legacy.legacy_key.clone(),
                source_ids: legacy.source_ids.clone(),
                ordinary_grants: ord_grants,
            }],
            under: ord_under,
            proposal_only: ord_proposal,
        })
    }
}

#[derive(Default)]
struct SourceAcc {
    sources: Vec<ActPowerSource>,
    under: Vec<Under>,
    line_maxima: BTreeMap<Id, u64>,
}

impl SourceAcc {
    fn push(
        &mut self,
        holder: Holder,
        basis: Basis,
        source: ActPowerSource,
        maxima: BTreeMap<Id, u64>,
    ) {
        self.sources.push(source);
        let u = Under { holder, basis };
        if !self.under.contains(&u) {
            self.under.push(u);
        }
        merge_min(&mut self.line_maxima, maxima);
    }

    fn push_allowed(&mut self, source: ActPowerSource, allowed: Allowed) {
        self.sources.push(source);
        for u in allowed.under {
            if !self.under.contains(&u) {
                self.under.push(u);
            }
        }
        merge_min(&mut self.line_maxima, allowed.line_maxima);
    }

    fn extend(&mut self, sources: Vec<ActPowerSource>, allowed: Allowed) {
        self.sources.extend(sources);
        for u in allowed.under {
            if !self.under.contains(&u) {
                self.under.push(u);
            }
        }
        merge_min(&mut self.line_maxima, allowed.line_maxima);
    }

    fn finish_or(
        self,
        prop: SourceAcc,
        first_err: Option<Refusal>,
        branch_power: &Name,
    ) -> Result<(Vec<ActPowerSource>, Allowed, bool), Refusal> {
        if !self.sources.is_empty() {
            return Ok((
                self.sources,
                Allowed {
                    under: self.under,
                    line_maxima: self.line_maxima,
                },
                false,
            ));
        }
        if !prop.sources.is_empty() {
            return Ok((
                prop.sources,
                Allowed {
                    under: prop.under,
                    line_maxima: prop.line_maxima,
                },
                true,
            ));
        }
        Err(first_err.unwrap_or_else(|| {
            Refusal::new(
                words::MISSING_POWER,
                format!("no standing Grant gives {branch_power} here"),
            )
        }))
    }
}

fn build_effective_table(
    part: &GrantPart,
    role_table: Result<&RoleTable, &Refusal>,
    role_presets: Option<&BTreeMap<Name, BTreeSet<Name>>>,
) -> Option<RoleTable> {
    let base = part.imported_role_table.as_ref().or(role_table.ok())?;
    let mut t = base.clone();
    t.strip_act_powers();
    if let Some(presets) = role_presets {
        let filtered: BTreeMap<Name, BTreeSet<Name>> = presets
            .iter()
            .map(|(r, ps)| {
                (
                    r.clone(),
                    ps.iter()
                        .filter(|p| verb_of_act_power(p).is_none())
                        .cloned()
                        .collect(),
                )
            })
            .collect();
        t = t.with_presets(&filtered);
    }
    Some(t)
}

/// Single unified Grant judgement for a registered act power (`x.power.y`), reused by
/// `Folded::act_power_at`, Gate fold entries, and downstream call/switch rows.
#[allow(clippy::too_many_arguments)]
pub fn judge_act_power(
    part: &GrantPart,
    people: &PeoplePart,
    role_table: Result<&RoleTable, &Refusal>,
    query: &ActPowerQuery<'_>,
    allow_role_defaults: bool,
    historical_legacy_opening: Option<&LegacyOpeningGrant>,
) -> ActPowerJudgement {
    if let Some(p) = query.holder.as_person()
        && !people.is_in(&p)
    {
        return ActPowerJudgement::Missing(Refusal::new(
            words::NOT_STANDING,
            "the actor is not in the vault",
        ));
    }

    let (at_parents, at_act, now, pause_ctx) = match &query.context {
        ActPowerContext::Live {
            authority_now,
            recording_now,
            pause_after,
            last_use_of,
        } => (
            None,
            None,
            *authority_now,
            Some((*recording_now, *pause_after, *last_use_of)),
        ),
        ActPowerContext::Historical { act_moment, act } => {
            (Some(AtParents::of_act(act)), Some(**act), *act_moment, None)
        }
    };

    let base_table_owned = build_effective_table(part, role_table, query.role_presets);
    let default_missing_table =
        Refusal::new(words::ROLE_TABLE_MISSING, "no role table is in force");
    let effective_table: Result<&RoleTable, &Refusal> = match &base_table_owned {
        Some(t) => Ok(t),
        None => Err(role_table.err().unwrap_or(&default_missing_table)),
    };
    let empty_defaults = BTreeSet::new();
    let defaults = if allow_role_defaults {
        query.descriptor.role_defaults()
    } else {
        &empty_defaults
    };

    let (direct_owner, legacy_named, legacy_vault, machine_reach, run_grants, multi_holders) =
        match &query.route {
            ActPowerRoute::Direct {
                direct_owner_eligible,
                machine_reach,
                run_grants,
            } => (
                *direct_owner_eligible,
                true,
                true,
                *machine_reach,
                *run_grants,
                None,
            ),
            ActPowerRoute::NestedNonForwarded {
                holders,
                for_self,
                machine_reach,
                run_grants,
            } => (
                false,
                false,
                *for_self,
                *machine_reach,
                *run_grants,
                Some(*holders),
            ),
            ActPowerRoute::Forwarded {
                holders,
                machine_reach,
                run_grants,
            }
            | ActPowerRoute::CarriedOrForAnother {
                holders,
                machine_reach,
                run_grants,
            } => (
                false,
                false,
                false,
                *machine_reach,
                *run_grants,
                Some(*holders),
            ),
            ActPowerRoute::Historical {
                direct_owner_eligible,
                signer_excluded,
            } => (
                *direct_owner_eligible && !*signer_excluded,
                !*signer_excluded,
                !*signer_excluded,
                AgentReach::Acts,
                None,
                None,
            ),
        };

    let ctx = JudgeCtx {
        part,
        people,
        query,
        effective_table,
        defaults,
        at_parents,
        at_act,
        now,
        pause_ctx,
        run_grants,
        historical_legacy: historical_legacy_opening,
    };

    // A principal restriction applies across the union, including a legacy
    // opening, a role or a structural Owner, and to every carried holder.
    let limited = |h: &Holder| {
        [
            query.descriptor.branch_power(),
            query.descriptor.ordinary_power(),
        ]
        .into_iter()
        .any(|p| part.suppressed(*h, p, query.reach, query.chain, now, at_parents))
    };
    if limited(&query.holder) || multi_holders.is_some_and(|hs| hs.iter().any(limited)) {
        return ActPowerJudgement::Missing(Refusal::new(
            words::MISSING_POWER,
            "a principal restriction applies here",
        ));
    }

    // 1. Structural Owner.
    if direct_owner
        && let Some(person) = query.holder.as_person()
        && let Some(owner_grant) = owner_grant_at(person, part, people, at_parents)
        && ctx.in_ceiling(owner_grant)
    {
        return ctx.enforce_machine_reach(
            machine_reach,
            ActPowerAllowed {
                power: query.descriptor.branch_power().clone(),
                sources: vec![ActPowerSource::Owner { grant: owner_grant }],
                under: Allowed {
                    under: vec![Under {
                        holder: query.holder,
                        basis: Basis::Owner(owner_grant),
                    }],
                    line_maxima: BTreeMap::new(),
                },
                proposal_only: false,
            },
        );
    }

    // 2. Multi-holder routes.
    if let Some(holders) = multi_holders {
        return ctx.eval_multi_holder(holders, legacy_vault, machine_reach);
    }

    // 3. Direct / Historical single-holder route.
    let mut ord = SourceAcc::default();
    let mut prop = SourceAcc::default();
    let mut first_err: Option<Refusal> = None;

    match ctx.eval_direct_or_role(query.holder, false) {
        Ok((srcs, allowed, false)) => ord.extend(srcs, allowed),
        Ok((srcs, allowed, true)) => prop.extend(srcs, allowed),
        Err(r) if r.word != words::MISSING_POWER => {
            first_err.get_or_insert(r);
        }
        Err(_) => {}
    }

    let ordinary_res = (legacy_named || legacy_vault).then(|| ctx.eval_ordinary(query.holder));
    if let Some(Ok((base_basis, ref base_maxima, base_is_proposal))) = ordinary_res {
        if legacy_named {
            ctx.collect_translated_grants(
                base_basis,
                base_maxima,
                base_is_proposal,
                &mut ord,
                &mut prop,
                &mut first_err,
            );
        }
        if legacy_vault
            && query.holder.kind == HolderKind::Person
            && let Some(legacy) = find_legacy_opening(
                part,
                query.descriptor,
                at_act.as_ref(),
                historical_legacy_opening,
            )
            && ctx.in_ceiling(legacy.id)
        {
            let src = ActPowerSource::LegacyVaultOpening {
                grant: legacy.id,
                giver: legacy.giver,
                reach: Reach::Vault,
                legacy_key: legacy.legacy_key.clone(),
                source_ids: legacy.source_ids.clone(),
                ordinary_grants: base_basis.grant().into_iter().collect(),
            };
            let leg = Allowed {
                under: vec![
                    Under {
                        holder: query.holder,
                        basis: base_basis,
                    },
                    Under {
                        holder: query.holder,
                        basis: Basis::Grant(legacy.id),
                    },
                ],
                line_maxima: base_maxima.clone(),
            };
            let dst = if base_is_proposal {
                &mut prop
            } else {
                &mut ord
            };
            dst.push_allowed(src, leg);
        }
    }

    match ord.finish_or(prop, first_err, query.descriptor.branch_power()) {
        Ok((sources, under, proposal_only)) => ctx.enforce_machine_reach(
            machine_reach,
            ActPowerAllowed {
                power: query.descriptor.branch_power().clone(),
                sources,
                under,
                proposal_only,
            },
        ),
        Err(r) => ActPowerJudgement::Missing(r),
    }
}

fn find_legacy_opening<'a>(
    part: &'a GrantPart,
    desc: &ActPowerDescriptor,
    at_act: Option<&ActAt<'_>>,
    historical_override: Option<&'a LegacyOpeningGrant>,
) -> Option<&'a LegacyOpeningGrant> {
    let legacy_key = desc.legacy_key()?;
    if let Some(act) = at_act {
        if let Some(hist) = historical_override
            && hist.verb == *desc.verb()
            && hist.branch_power == *desc.branch_power()
            && hist.legacy_key == *legacy_key
            && !part.is_legacy_opening_ended_for_act(&hist.id, act)
        {
            return Some(hist);
        }
        return part
            .legacy_openings
            .values()
            .find(|e| {
                e.grant.verb == *desc.verb()
                    && e.grant.branch_power == *desc.branch_power()
                    && e.grant.legacy_key == *legacy_key
                    && e.grant
                        .source_ids
                        .iter()
                        .all(|sid| saw(act.parents, act.ancestry, &ActId(*sid)))
                    && !part.is_legacy_opening_ended_for_act(&e.grant.id, act)
            })
            .map(|e| &e.grant);
    }
    part.legacy_openings
        .values()
        .find(|e| {
            e.grant.verb == *desc.verb()
                && e.grant.branch_power == *desc.branch_power()
                && e.grant.legacy_key == *legacy_key
                && e.grant.state == GrantState::Standing
        })
        .map(|e| &e.grant)
}

/// Helper used by `owner_access` when judging a translated opening Grant's historical standing.
pub(crate) fn stands_for_legacy_opening(part: &GrantPart, id: &GrantId, at: &ActAt<'_>) -> bool {
    if part.is_legacy_opening_ended_for_act(id, at) {
        return false;
    }
    let Some(entry) = part.legacy_openings.get(id) else {
        return false;
    };
    entry
        .grant
        .source_ids
        .iter()
        .all(|sid| saw(at.parents, at.ancestry, &ActId(*sid)))
        && stands_for_legacy_ends(entry, at)
}

fn stands_for_legacy_ends(entry: &LegacyOpeningEntry, at: &ActAt<'_>) -> bool {
    if entry.grant.state == GrantState::Ended {
        if entry.ends.is_empty() {
            return false;
        }
        return entry.ends.keys().all(|end| !at.reaches_by(end));
    }
    true
}

// Keep `stands_for` imported & checked cleanly for future callers.
#[allow(dead_code)]
pub(crate) fn grant_stands_for_act(part: &GrantPart, grant: &GrantId, at: &ActAt<'_>) -> bool {
    stands_for(part, grant, at) || stands_for_legacy_opening(part, grant, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold::{FirstGrants, Give, Narrow, TakeBack, act_kinds, fold_act, payload};
    use crate::role_table::{default_role_table, powers};
    use crate::rows::{apply_on_one_machine, part_from_rows};
    use crate::types::GrantKind;
    use core_base::fingerprint::{Id, Purpose};
    use core_decls::grant::EndChoice;
    use core_people::PersonId;
    use core_rows::scope::{Axis, Moment, Place};
    use core_rows::store::{Change, Stamp};
    use core_secret::{KeyHandle, Keystore};
    use core_store::Store;
    use core_vault::{ActBody, ActId, Ancestry, SignedAct, VaultId};

    const P: Purpose = Purpose::new("test.grant.act_power");

    fn tid(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    fn world(s: &str) -> Place {
        Place::whole_world(tid(s))
    }

    fn project_place(world_name: &str, proj_name: &str) -> Place {
        Place {
            world: tid(world_name),
            facet: Axis::Whole,
            relationship: Axis::Whole,
            project: Axis::One(tid(proj_name)),
        }
    }

    fn set_name_desc() -> ActPowerDescriptor {
        ActPowerDescriptor::from_legacy_registration(
            Name::new("core"),
            Some([7u8; 32]),
            Name::new("machine.set_name"),
            Name::new("machine.set_name"),
            Name::new("machine.owner_open.set_name"),
            None,
        )
        .expect("valid descriptor")
    }

    struct Env {
        ks: Keystore,
        keys: BTreeMap<&'static str, (PersonId, KeyHandle)>,
        people: PeoplePart,
        part: GrantPart,
        table: Value,
        ancestry: Ancestry,
        history: BTreeSet<ActId>,
        seq: u64,
    }

    impl Env {
        fn new(humans: &[&'static str], agents: &[&'static str]) -> Self {
            let mut ks = Keystore::in_memory();
            let mut people = PeoplePart::default();
            let mut keys = BTreeMap::new();
            for name in humans {
                let p = PersonId::of(&[name.as_bytes()]);
                let h = ks.generate();
                people.admit(p, PersonKind::Human);
                people.bind_key(p, ks.public(&h).expect("pub"));
                keys.insert(*name, (p, h));
            }
            for name in agents {
                let p = PersonId::of(&[name.as_bytes()]);
                let h = ks.generate();
                people.admit(p, PersonKind::Agent);
                people.bind_key(p, ks.public(&h).expect("pub"));
                keys.insert(*name, (p, h));
            }
            let table = default_role_table();
            let mut env = Self {
                ks,
                keys,
                people,
                part: GrantPart::default(),
                table: table.clone(),
                ancestry: Ancestry::new(),
                history: BTreeSet::new(),
                seq: 0,
            };
            env.part.import_role_table(&table);
            let first = env.person(humans[0]);
            let fg = FirstGrants::of_build(first, vec![]);
            let act = env.sign(humans[0], act_kinds::FIRST_GRANTS, payload(&fg), vec![], 10);
            env.fold_with_parents(&act, &ParentChain::default())
                .expect("first");
            env
        }

        fn person(&self, n: &str) -> PersonId {
            self.keys[n].0
        }

        fn holder(&self, n: &str) -> Holder {
            Holder::person(self.person(n))
        }

        fn sign(
            &mut self,
            by: &str,
            kind: Name,
            bytes: Vec<u8>,
            mut parents: Vec<ActId>,
            at: u64,
        ) -> SignedAct {
            self.seq += 1;
            parents.sort();
            let h = self.keys[by].1;
            let body = ActBody {
                vault: None,
                kind,
                payload: bytes,
                signer: self.ks.public(&h).expect("pub"),
                seq: self.seq,
                parents,
                at: Moment(at),
                actor: None,
            };
            SignedAct::sign(body, &self.ks, &h).expect("sign")
        }

        fn sign_tip(&mut self, by: &str, kind: Name, bytes: Vec<u8>, at: u64) -> SignedAct {
            let parents: Vec<ActId> = self.history.iter().copied().collect();
            self.sign(by, kind, bytes, parents, at)
        }

        fn fold_with_parents(
            &mut self,
            act: &SignedAct,
            chain: &ParentChain,
        ) -> Result<(), Refusal> {
            let mut next_anc = self.ancestry.clone();
            next_anc.add(act);
            let known = next_anc.ancestors(&act.id());
            fold_act(
                &mut self.part,
                act,
                &self.people,
                &self.table,
                chain,
                &known,
            )?;
            self.ancestry = next_anc;
            self.history.insert(act.id());
            Ok(())
        }
    }

    #[test]
    fn act_power_identity_and_validation_reject_ordinary_and_malformed_names() {
        let verb = Name::new("machine.set_name");
        let power = act_power_name(verb.as_str()).expect("machine.power.set_name");
        assert_eq!(power, Name::new("machine.power.set_name"));
        assert_eq!(verb_of_act_power(&power), Some(verb.clone()));
        assert_eq!(
            verb_of_act_power(&verb),
            None,
            "ordinary x.y never becomes privileged"
        );
        assert_eq!(
            act_power_name(power.as_str()),
            None,
            "no double power wrapping"
        );
        assert_eq!(act_power_name("machine.owner_open.set_name"), None);
        assert_eq!(act_power_name("nodot"), None);
        assert_eq!(
            act_power_of_owner_open_key(&Name::new("machine.owner_open.set_name")),
            Some(power.clone())
        );
        assert_eq!(
            owner_open_key_of_act_power(&power),
            Some(Name::new("machine.owner_open.set_name"))
        );

        let nested = Name::new("demo.read.secret");
        let nested_power = ActPower::for_verb(&nested).expect("demo.power.read.secret");
        assert_eq!(nested_power.as_name(), &Name::new("demo.power.read.secret"));
        assert_eq!(nested_power.verb(), nested);
        assert!(ActPower::parse(verb.clone()).is_none());

        // RolePowerCell rejects Owner role, ordinary power x.y, and non-project Reach::At.
        assert_eq!(
            RolePowerCell::new(roles::OWNER, power.clone(), Reach::Vault)
                .unwrap_err()
                .word,
            words::OWNER_BY_STRUCTURE
        );
        assert_eq!(
            RolePowerCell::new(roles::MEMBER, verb, Reach::Vault)
                .unwrap_err()
                .word,
            words::PAYLOAD_UNREADABLE
        );
        assert_eq!(
            RolePowerCell::new(roles::MEMBER, power.clone(), Reach::At(world("w")))
                .unwrap_err()
                .word,
            words::PAYLOAD_UNREADABLE
        );
        assert!(
            RolePowerCell::new(roles::MEMBER, power, Reach::At(project_place("w", "p"))).is_ok()
        );
    }

    #[test]
    fn role_power_change_explicit_off_project_scope_future_members_and_row_round_trip() {
        let mut env = Env::new(&["owner", "alice", "bob", "future_member", "admin"], &[]);
        let power = Name::new("machine.power.set_name");
        let proj_a = project_place("w", "proj-a");
        let proj_a_child = project_place("w", "proj-a-child");
        let proj_b = project_place("w", "proj-b");
        let chain_child = ParentChain {
            ancestors: vec![(0, proj_a_child), (1, proj_a)],
        };
        let chain_a = ParentChain::alone(proj_a);
        let chain_b = ParentChain::alone(proj_b);

        // Give alice & admin roles.
        let give_alice = env.sign_tip(
            "owner",
            act_kinds::GIVE,
            payload(&Give::new(
                env.holder("alice"),
                Some(roles::MEMBER),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            20,
        );
        env.fold_with_parents(&give_alice, &ParentChain::default())
            .unwrap();

        let give_admin = env.sign_tip(
            "owner",
            act_kinds::GIVE,
            payload(&Give::new(
                env.holder("admin"),
                Some(roles::ADMIN),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            21,
        );
        env.fold_with_parents(&give_admin, &ParentChain::default())
            .unwrap();

        // Descriptor with shipped default on `member` (testing explicit off after shipped preset).
        let desc_with_default = set_name_desc()
            .with_role_defaults([roles::MEMBER].into())
            .unwrap();
        let pause = Value::Absent;
        let judge_vault = |env: &Env, who: &str| {
            let chain = ParentChain::default();
            let q = ActPowerQuery {
                descriptor: &desc_with_default,
                holder: env.holder(who),
                reach: &Reach::Vault,
                chain: &chain,
                route: ActPowerRoute::Direct {
                    direct_owner_eligible: true,
                    machine_reach: AgentReach::Acts,
                    run_grants: None,
                },
                context: ActPowerContext::Live {
                    authority_now: Moment(100),
                    recording_now: Moment(100),
                    pause_after: &pause,
                    last_use_of: &|_| None,
                },
                role_presets: None,
            };
            judge_act_power(
                &env.part,
                &env.people,
                RoleTable::read(&env.table).as_ref(),
                &q,
                true,
                None,
            )
        };

        // Shipped default gives member the power initially.
        let j = judge_vault(&env, "alice");
        assert!(matches!(
            j.allowed().and_then(|a| a.primary()),
            Some(ActPowerSource::Role {
                from_default: true,
                ..
            })
        ));

        // Admin cannot enable or disable a privileged act power they do not hold.
        let admin_try = env.sign_tip(
            "admin",
            act_kinds::ROLE_POWER_CHANGE,
            payload(
                &RolePowerChange::give(roles::MEMBER, power.clone(), Reach::Vault, vec![]).unwrap(),
            ),
            22,
        );
        assert_eq!(
            env.fold_with_parents(&admin_try, &ParentChain::default())
                .unwrap_err()
                .word,
            words::GIVER_LACKS_POWER
        );

        // Owner explicitly turns OFF `(member, power, Vault)` -> overrides shipped preset!
        let off_vault = env.sign_tip(
            "owner",
            act_kinds::ROLE_POWER_CHANGE,
            payload(
                &RolePowerChange::take(roles::MEMBER, power.clone(), Reach::Vault, vec![]).unwrap(),
            ),
            25,
        );
        env.fold_with_parents(&off_vault, &ParentChain::default())
            .unwrap();

        // Add a FUTURE member after explicit off -> also stays OFF!
        let give_future = env.sign_tip(
            "owner",
            act_kinds::GIVE,
            payload(&Give::new(
                env.holder("future_member"),
                Some(roles::MEMBER),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            26,
        );
        env.fold_with_parents(&give_future, &ParentChain::default())
            .unwrap();
        assert!(!judge_vault(&env, "alice").is_allowed());
        assert!(!judge_vault(&env, "future_member").is_allowed());

        // Owner enables `(member, power, Reach::At(proj_a))` -> Project on is a Grant to the role
        // at proj_a (and its sub-projects), NOT a vault membership change!
        let on_proj_a = env.sign_tip(
            "owner",
            act_kinds::ROLE_POWER_CHANGE,
            payload(
                &RolePowerChange::give(roles::MEMBER, power.clone(), Reach::At(proj_a), vec![])
                    .unwrap(),
            ),
            30,
        );
        env.fold_with_parents(&on_proj_a, &chain_a).unwrap();

        let reach_a = Reach::At(proj_a);
        let reach_child = Reach::At(proj_a_child);
        let reach_b = Reach::At(proj_b);
        let check_live = |who: &str, reach: &Reach, chain: &ParentChain| {
            judge_act_power(
                &env.part,
                &env.people,
                RoleTable::read(&env.table).as_ref(),
                &ActPowerQuery {
                    descriptor: &desc_with_default,
                    holder: env.holder(who),
                    reach,
                    chain,
                    route: ActPowerRoute::Direct {
                        direct_owner_eligible: true,
                        machine_reach: AgentReach::Acts,
                        run_grants: None,
                    },
                    context: ActPowerContext::Live {
                        authority_now: Moment(100),
                        recording_now: Moment(100),
                        pause_after: &pause,
                        last_use_of: &|_| None,
                    },
                    role_presets: None,
                },
                true,
                None,
            )
        };
        assert!(!check_live("alice", &Reach::Vault, &ParentChain::default()).is_allowed());
        assert!(!check_live("alice", &reach_b, &chain_b).is_allowed());
        assert!(matches!(
            check_live("alice", &reach_a, &chain_a).allowed().and_then(|a| a.primary()),
            Some(ActPowerSource::Role { role, role_reach, from_default: false, .. })
                if *role == roles::MEMBER && *role_reach == reach_a
        ));
        assert!(check_live("future_member", &reach_child, &chain_child).is_allowed());
        // Admin (non-member role) still does NOT inherit member's power (a role is not a rank!).
        assert!(!check_live("admin", &reach_a, &chain_a).is_allowed());

        // Row-only equivalent on one machine round-trips explicit OFF and Project ON via TABLE_GRANT.
        let (store, mut write) = Store::open_in_memory();
        let vp = world("vault");
        let (part0, b0) = crate::rows::first_commit(
            env.person("owner"),
            vec![],
            [1; 32],
            &vp,
            tid("rcpt0"),
            &env.people,
        )
        .unwrap();
        let stamp = Stamp {
            who: env.person("owner").0,
            when: Moment(1),
            basis: tid("s1"),
            machine: tid("m1"),
        };
        write.apply(Change::from_batch(b0, &stamp)).unwrap();
        let (part1, b1) = apply_on_one_machine(
            &store.snapshot(),
            &part0,
            Some(env.person("owner")),
            &act_kinds::ROLE_POWER_CHANGE,
            &payload(
                &RolePowerChange::take(roles::MEMBER, power.clone(), Reach::Vault, vec![]).unwrap(),
            ),
            tid("rcpt1"),
            Moment(2),
            &env.people,
            &env.table,
            &ParentChain::default(),
            &vp,
        )
        .unwrap();
        write.apply(Change::from_batch(b1, &stamp)).unwrap();
        let (part2, b2) = apply_on_one_machine(
            &store.snapshot(),
            &part1,
            Some(env.person("owner")),
            &act_kinds::ROLE_POWER_CHANGE,
            &payload(
                &RolePowerChange::give(roles::MEMBER, power.clone(), Reach::At(proj_a), vec![])
                    .unwrap(),
            ),
            tid("rcpt2"),
            Moment(3),
            &env.people,
            &env.table,
            &chain_a,
            &vp,
        )
        .unwrap();
        write.apply(Change::from_batch(b2, &stamp)).unwrap();

        let (mut rebuilt, unreadable) = part_from_rows(&store.snapshot());
        assert!(unreadable.is_empty());
        rebuilt.import_role_table(&env.table);
        let rt = RoleTable::read(&env.table);
        assert_eq!(
            rebuilt
                .role_power_state(
                    &roles::MEMBER,
                    &power,
                    &Reach::Vault,
                    &ParentChain::default(),
                    rt.as_ref(),
                    &[roles::MEMBER].into(),
                    None
                )
                .unwrap(),
            Some(RoleCellEffective::ExplicitOff)
        );
        assert!(matches!(
            rebuilt
                .role_power_state(&roles::MEMBER, &power, &reach_a, &chain_a, rt.as_ref(), &[roles::MEMBER].into(), None)
                .unwrap(),
            Some(RoleCellEffective::On { role_reach, .. }) if role_reach == reach_a
        ));
        assert_eq!(rebuilt.role_power_rows(), part2.role_power_rows());
    }

    #[test]
    fn concurrent_role_power_edits_distinct_cells_independent_same_cell_off_dominates_all_orders() {
        let base = Env::new(&["owner"], &[]);
        let power = Name::new("machine.power.set_name");
        let root_id = *base.history.iter().next().unwrap();

        // Re-use base's exact keystore/people by building acts on a clone of base.
        let mut s = base;
        let on_member = s.sign(
            "owner",
            act_kinds::ROLE_POWER_CHANGE,
            payload(
                &RolePowerChange::give(roles::MEMBER, power.clone(), Reach::Vault, vec![]).unwrap(),
            ),
            vec![root_id],
            20,
        );
        let off_member = s.sign(
            "owner",
            act_kinds::ROLE_POWER_CHANGE,
            payload(
                &RolePowerChange::take(roles::MEMBER, power.clone(), Reach::Vault, vec![]).unwrap(),
            ),
            vec![root_id],
            21,
        );
        let on_steward = s.sign(
            "owner",
            act_kinds::ROLE_POWER_CHANGE,
            payload(
                &RolePowerChange::give(roles::STEWARD, power.clone(), Reach::Vault, vec![])
                    .unwrap(),
            ),
            vec![root_id],
            22,
        );

        let acts = [on_member.clone(), off_member.clone(), on_steward.clone()];
        let perms = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        let mut results = Vec::new();
        let rt = RoleTable::read(&s.table);
        for perm in perms {
            let mut copy = Env {
                ks: Keystore::in_memory(),
                keys: BTreeMap::new(),
                people: s.people.clone(),
                part: s.part.clone(),
                table: s.table.clone(),
                ancestry: s.ancestry.clone(),
                history: s.history.clone(),
                seq: s.seq,
            };
            for idx in perm {
                copy.fold_with_parents(&acts[idx], &ParentChain::default())
                    .unwrap();
            }
            // Same cell (member): concurrent off dominates on in ALL 6 permutations (GR-3).
            assert_eq!(
                copy.part
                    .role_power_state(
                        &roles::MEMBER,
                        &power,
                        &Reach::Vault,
                        &ParentChain::default(),
                        rt.as_ref(),
                        &BTreeSet::new(),
                        None
                    )
                    .unwrap(),
                Some(RoleCellEffective::ExplicitOff)
            );
            // Distinct cell (steward): independent, stays ON in ALL 6 permutations.
            assert!(matches!(
                copy.part
                    .role_power_state(
                        &roles::STEWARD,
                        &power,
                        &Reach::Vault,
                        &ParentChain::default(),
                        rt.as_ref(),
                        &BTreeSet::new(),
                        None
                    )
                    .unwrap(),
                Some(RoleCellEffective::On { .. })
            ));
            results.push(copy.part.role_powers.clone());
        }
        for w in results.windows(2) {
            assert_eq!(
                w[0], w[1],
                "role_powers must be identical across all arrival orders"
            );
        }
    }

    #[test]
    fn translated_setting_key_and_legacy_opening_enforce_provenance_base_power_narrowing_expiry_pause_and_close()
     {
        let mut env = Env::new(&["owner", "alice", "bob", "non_owner_giver"], &["scout"]);
        let desc = set_name_desc();
        let legacy_key = desc.legacy_key().unwrap().clone();
        let sk_power = setting_key_power(&legacy_key).unwrap();
        let ord_power = desc.ordinary_power().clone();
        let branch_power = desc.branch_power().clone();
        let pause = Value::Int(50);

        // Give alice & scout ordinary `machine.set_name`; bob has NO ordinary power.
        for who in ["alice", "scout"] {
            let g = env.sign_tip(
                "owner",
                act_kinds::GIVE,
                payload(&Give::new(
                    env.holder(who),
                    None,
                    [ord_power.clone()].into(),
                    Reach::Vault,
                    GrantKind::Ordinary,
                )),
                20,
            );
            env.fold_with_parents(&g, &ParentChain::default()).unwrap();
        }
        // Give alice an Owner-parented `setting.key.machine.owner_open.set_name` Grant ending at 500.
        let g_alice_open = env.sign_tip(
            "owner",
            act_kinds::GIVE,
            payload(&Give::new(
                env.holder("alice"),
                None,
                [sk_power.clone()].into(),
                Reach::Vault,
                GrantKind::OrdinaryEnding {
                    end: EndChoice::At(Moment(500)),
                },
            )),
            25,
        );
        env.fold_with_parents(&g_alice_open, &ParentChain::default())
            .unwrap();
        let alice_open_id = GrantId::of(&[&g_alice_open.id().0.to_stored()]);

        // Give bob an Owner-parented `setting.key.*` Grant WITHOUT ordinary power -> base-power condition blocks!
        let g_bob_open = env.sign_tip(
            "owner",
            act_kinds::GIVE,
            payload(&Give::new(
                env.holder("bob"),
                None,
                [sk_power.clone()].into(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            26,
        );
        env.fold_with_parents(&g_bob_open, &ParentChain::default())
            .unwrap();

        // Give scout a Proposal Grant for `branch_power` -> proposal_only = true, and unnamed machine refuses MACHINE_NOT_NAMED.
        let g_scout_prop = env.sign_tip(
            "owner",
            act_kinds::GIVE,
            payload(&Give::new(
                env.holder("scout"),
                None,
                [branch_power.clone()].into(),
                Reach::Vault,
                GrantKind::Proposal {
                    end: EndChoice::At(Moment(500)),
                },
            )),
            27,
        );
        env.fold_with_parents(&g_scout_prop, &ParentChain::default())
            .unwrap();
        let scout_prop_id = GrantId::of(&[&g_scout_prop.id().0.to_stored()]);

        env.part
            .sync_translated_grants(&[desc.clone()], &env.people);
        assert!(
            env.part
                .translated_act_powers(&alice_open_id)
                .is_some_and(|m| m.contains_key(&branch_power))
        );

        let eval = |env: &Env,
                    who: &str,
                    auth_now: u64,
                    rec_now: u64,
                    last_use: Option<Moment>,
                    mreach: AgentReach| {
            judge_act_power(
                &env.part,
                &env.people,
                RoleTable::read(&env.table).as_ref(),
                &ActPowerQuery {
                    descriptor: &desc,
                    holder: env.holder(who),
                    reach: &Reach::Vault,
                    chain: &ParentChain::default(),
                    route: ActPowerRoute::Direct {
                        direct_owner_eligible: true,
                        machine_reach: mreach,
                        run_grants: None,
                    },
                    context: ActPowerContext::Live {
                        authority_now: Moment(auth_now),
                        recording_now: Moment(rec_now),
                        pause_after: &pause,
                        last_use_of: &|_| last_use,
                    },
                    role_presets: None,
                },
                false,
                None,
            )
        };

        // Alice succeeds under the SAME GrantId `alice_open_id`.
        let a_ok = eval(&env, "alice", 100, 100, None, AgentReach::Acts);
        assert!(matches!(
            a_ok.allowed().and_then(|a| a.primary()),
            Some(ActPowerSource::Explicit { grant, translated_from: Some(k), .. })
                if *grant == alice_open_id && *k == legacy_key
        ));
        // Expired at 500 -> Missing!
        assert!(!eval(&env, "alice", 500, 100, None, AgentReach::Acts).is_allowed());
        // Bob lacks ordinary power -> Missing!
        assert!(!eval(&env, "bob", 100, 100, None, AgentReach::Acts).is_allowed());
        // Scout proposal grant on named machine -> Allowed with proposal_only = true.
        let s_prop = eval(&env, "scout", 100, 100, Some(Moment(80)), AgentReach::Acts);
        assert_eq!(s_prop.allowed().map(|a| a.proposal_only), Some(true));
        // Scout paused (150 - 80 = 70 >= 50) -> Missing(PAUSED).
        assert_eq!(
            eval(&env, "scout", 100, 150, Some(Moment(80)), AgentReach::Acts)
                .into_result()
                .unwrap_err()
                .word,
            words::PAUSED
        );
        // Scout on unnamed machine -> Missing(MACHINE_NOT_NAMED).
        assert_eq!(
            eval(
                &env,
                "scout",
                100,
                100,
                Some(Moment(80)),
                AgentReach::Proposes
            )
            .into_result()
            .unwrap_err()
            .word,
            words::MACHINE_NOT_NAMED
        );
        // Narrowing `setting.key.<K>` on alice's Grant removes translated `branch_power` too!
        let narrow = env.sign_tip(
            "owner",
            act_kinds::NARROW,
            payload(&Narrow {
                grant: alice_open_id,
                at: Reach::Vault,
                removes: [sk_power.clone()].into(),
                lower_maxima: BTreeMap::new(),
            }),
            30,
        );
        env.fold_with_parents(&narrow, &ParentChain::default())
            .unwrap();
        assert!(!eval(&env, "alice", 100, 100, None, AgentReach::Acts).is_allowed());

        // LegacyOpeningGrant: close consumes source and cannot revive on re-sync!
        let setting_act = env.sign_tip("owner", Name::new("setting.act.set"), vec![], 35);
        env.ancestry.add(&setting_act);
        env.history.insert(setting_act.id());
        let legacy_id = legacy_opening_grant_id(
            Some(VaultId(tid("vault"))),
            desc.verb(),
            &branch_power,
            &[setting_act.id().0],
        );
        let legacy = LegacyOpeningGrant {
            id: legacy_id,
            verb: desc.verb().clone(),
            ordinary_power: ord_power,
            branch_power: branch_power.clone(),
            legacy_key,
            giver: Giver::Person(env.person("owner")),
            parent: None,
            source_ids: vec![setting_act.id().0],
            state: GrantState::Standing,
        };
        env.part.sync_legacy_openings(vec![legacy.clone()]);
        let a_legacy = eval(&env, "alice", 100, 100, None, AgentReach::Acts);
        assert!(matches!(
            a_legacy.allowed().and_then(|a| a.primary()),
            Some(ActPowerSource::LegacyVaultOpening { grant, .. }) if *grant == legacy_id
        ));
        let tb = env.sign_tip(
            "owner",
            act_kinds::TAKE_BACK,
            payload(&TakeBack { grant: legacy_id }),
            40,
        );
        env.fold_with_parents(&tb, &ParentChain::default()).unwrap();
        assert!(!eval(&env, "alice", 100, 100, None, AgentReach::Acts).is_allowed());
        // Re-syncing the same settled-true slot CANNOT revive the consumed source!
        env.part.sync_legacy_openings(vec![legacy]);
        assert_eq!(
            env.part.legacy_opening(&legacy_id).map(|(_, s)| s),
            Some(GrantState::Ended)
        );
        assert!(!eval(&env, "alice", 100, 100, None, AgentReach::Acts).is_allowed());
        let _ = (scout_prop_id, powers::READ);
    }

    #[test]
    fn proposal_role_membership_grant_is_judged_proposal_only() {
        let mut env = Env::new(&["owner"], &["scout"]);
        let desc = set_name_desc()
            .with_role_defaults([roles::MEMBER].into())
            .expect("defaults");
        let branch_power = desc.branch_power().clone();

        // Also enable `branch_power` explicitly on `roles::MEMBER` via `RolePowerChange`.
        let enable = env.sign_tip(
            "owner",
            act_kinds::ROLE_POWER_CHANGE,
            payload(
                &RolePowerChange::give(roles::MEMBER, branch_power.clone(), Reach::Vault, vec![])
                    .unwrap(),
            ),
            20,
        );
        env.fold_with_parents(&enable, &ParentChain::default())
            .unwrap();

        // Insert a `GrantKind::Proposal` role membership Grant (e.g. from stored rows) for `scout`.
        let prop_role_id = GrantId::of(&[b"scout-proposal-member"]);
        let prop_role_grant = Grant {
            id: prop_role_id,
            holder: env.holder("scout"),
            role: Some(roles::MEMBER),
            powers: BTreeSet::new(),
            reach: Reach::Vault,
            giver: Giver::Person(env.person("owner")),
            parent: None,
            kind: GrantKind::Proposal {
                end: EndChoice::Never,
            },
            line_maxima: BTreeMap::new(),
            narrowings: Vec::new(),
        };
        env.part.insert(prop_role_grant, GrantState::Standing, None);

        let rt = RoleTable::read(&env.table);
        let pause = Value::Absent;
        let direct = judge_act_power(
            &env.part,
            &env.people,
            rt.as_ref(),
            &ActPowerQuery {
                descriptor: &desc,
                holder: env.holder("scout"),
                reach: &Reach::Vault,
                chain: &ParentChain::default(),
                route: ActPowerRoute::Direct {
                    direct_owner_eligible: false,
                    machine_reach: AgentReach::Acts,
                    run_grants: None,
                },
                context: ActPowerContext::Live {
                    authority_now: Moment(100),
                    recording_now: Moment(100),
                    pause_after: &pause,
                    last_use_of: &|_| None,
                },
                role_presets: None,
            },
            true,
            None,
        );
        let allowed = direct
            .allowed()
            .expect("proposal role grant yields Allowed");
        assert!(
            allowed.proposal_only,
            "GrantKind::Proposal role membership Grant must be judged proposal_only: true"
        );
        assert!(matches!(
            allowed.primary(),
            Some(ActPowerSource::Role { membership_grant, .. }) if *membership_grant == prop_role_id
        ));

        // Same under Historical replay and multi-holder routes.
        let dummy = env.sign_tip("scout", Name::new("machine.name_set"), vec![], 101);
        let mut anc = env.ancestry.clone();
        anc.add(&dummy);
        let at = ActAt {
            act: dummy.id(),
            parents: &dummy.body.parents,
            ancestry: &anc,
            ends: &[],
        };
        let hist = judge_act_power(
            &env.part,
            &env.people,
            rt.as_ref(),
            &ActPowerQuery {
                descriptor: &desc,
                holder: env.holder("scout"),
                reach: &Reach::Vault,
                chain: &ParentChain::default(),
                route: ActPowerRoute::Historical {
                    direct_owner_eligible: false,
                    signer_excluded: false,
                },
                context: ActPowerContext::Historical {
                    act_moment: Moment(101),
                    act: &at,
                },
                role_presets: None,
            },
            false,
            None,
        );
        assert_eq!(
            hist.allowed().map(|a| a.proposal_only),
            Some(true),
            "historical replay must keep proposal_only: true for GrantKind::Proposal role Grants"
        );
    }

    #[test]
    fn role_power_state_respects_unfolded_proved_project_off_in_both_orders() {
        let mut env = Env::new(&["owner", "alice"], &[]);
        let desc = set_name_desc()
            .with_role_defaults([roles::MEMBER].into())
            .expect("defaults");
        let power = desc.branch_power().clone();
        let proj_p = project_place("w", "proj-parent");
        let proj_c = project_place("w", "proj-child");
        let chain_p = ParentChain::alone(proj_p);
        let chain_c = ParentChain {
            ancestors: vec![(0, proj_c), (1, proj_p)],
        };

        // Enable `power` on `member` at Vault and give `alice` `member`.
        let vault_on = env.sign_tip(
            "owner",
            act_kinds::ROLE_POWER_CHANGE,
            payload(
                &RolePowerChange::give(roles::MEMBER, power.clone(), Reach::Vault, vec![]).unwrap(),
            ),
            20,
        );
        env.fold_with_parents(&vault_on, &ParentChain::default())
            .unwrap();
        let give_alice = env.sign_tip(
            "owner",
            act_kinds::GIVE,
            payload(&Give::new(
                env.holder("alice"),
                Some(roles::MEMBER),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            21,
        );
        env.fold_with_parents(&give_alice, &ParentChain::default())
            .unwrap();

        let branch_parents: Vec<ActId> = env.history.iter().copied().collect();
        // Concurrent proved Project-scoped off at `proj_p` (no prior entry for `proj_p` in `role_powers`).
        let proj_off = env.sign(
            "owner",
            act_kinds::ROLE_POWER_CHANGE,
            payload(
                &RolePowerChange::take(roles::MEMBER, power.clone(), Reach::At(proj_p), vec![])
                    .unwrap(),
            ),
            branch_parents.clone(),
            30,
        );
        let alice_act = env.sign(
            "alice",
            Name::new("machine.name_set"),
            vec![],
            branch_parents,
            30,
        );

        let mut anc = env.ancestry.clone();
        anc.add(&proj_off);
        anc.add(&alice_act);
        let proved = vec![crate::ends::ProvedEnd {
            act: proj_off.id(),
            ends: Ends::RolePower {
                role: roles::MEMBER,
                power: power.clone(),
                reach: Reach::At(proj_p),
            },
        }];
        let at = ActAt {
            act: alice_act.id(),
            parents: &alice_act.body.parents,
            ancestry: &anc,
            ends: &proved,
        };
        let rt = RoleTable::read(&env.table);

        // Order A (`alice_act` evaluated BEFORE `proj_off` is folded into `role_powers`):
        for (reach, chain) in [(Reach::At(proj_p), &chain_p), (Reach::At(proj_c), &chain_c)] {
            assert_eq!(
                env.part
                    .role_power_state(
                        &roles::MEMBER,
                        &power,
                        &reach,
                        chain,
                        rt.as_ref(),
                        desc.role_defaults(),
                        Some(&at),
                    )
                    .unwrap(),
                Some(RoleCellEffective::ExplicitOff),
                "unfolded proved Project off must override Vault On / defaults at {reach:?}"
            );
            let j = judge_act_power(
                &env.part,
                &env.people,
                rt.as_ref(),
                &ActPowerQuery {
                    descriptor: &desc,
                    holder: env.holder("alice"),
                    reach: &reach,
                    chain,
                    route: ActPowerRoute::Historical {
                        direct_owner_eligible: false,
                        signer_excluded: false,
                    },
                    context: ActPowerContext::Historical {
                        act_moment: Moment(30),
                        act: &at,
                    },
                    role_presets: None,
                },
                true,
                None,
            );
            assert!(
                !j.is_allowed(),
                "unfolded proved Project off must refuse act at {reach:?}"
            );
        }

        // Order B (`proj_off` folded BEFORE `alice_act` is evaluated):
        env.fold_with_parents(&proj_off, &chain_p).unwrap();
        for (reach, chain) in [(Reach::At(proj_p), &chain_p), (Reach::At(proj_c), &chain_c)] {
            assert_eq!(
                env.part
                    .role_power_state(
                        &roles::MEMBER,
                        &power,
                        &reach,
                        chain,
                        rt.as_ref(),
                        desc.role_defaults(),
                        Some(&at),
                    )
                    .unwrap(),
                Some(RoleCellEffective::ExplicitOff),
                "folded proved Project off must match unfolded order at {reach:?}"
            );
        }

        // Re-enabling AFTER `proj_off` still works (proved `proj_off` in `ends` must not clobber a
        // subsequent `On` that saw `proj_off`).
        let proj_re_on = env.sign(
            "owner",
            act_kinds::ROLE_POWER_CHANGE,
            payload(
                &RolePowerChange::give(
                    roles::MEMBER,
                    power.clone(),
                    Reach::At(proj_p),
                    vec![proj_off.id()],
                )
                .unwrap(),
            ),
            vec![proj_off.id()],
            40,
        );
        env.fold_with_parents(&proj_re_on, &chain_p).unwrap();
        let after_act = env.sign(
            "alice",
            Name::new("machine.name_set"),
            vec![],
            vec![proj_re_on.id()],
            45,
        );
        let mut anc2 = env.ancestry.clone();
        anc2.add(&after_act);
        let at2 = ActAt {
            act: after_act.id(),
            parents: &after_act.body.parents,
            ancestry: &anc2,
            ends: &proved,
        };
        assert!(matches!(
            env.part
                .role_power_state(
                    &roles::MEMBER,
                    &power,
                    &Reach::At(proj_c),
                    &chain_c,
                    rt.as_ref(),
                    desc.role_defaults(),
                    Some(&at2),
                )
                .unwrap(),
            Some(RoleCellEffective::On { role_reach, .. }) if role_reach == Reach::At(proj_p)
        ));
    }

    #[test]
    fn as_known_hides_unseen_legacy_openings_and_refuses_unseen_take_back() {
        let mut env = Env::new(&["owner"], &[]);
        let desc = set_name_desc();
        let before_setting = env.history.clone();

        // Simulate a legacy Setting write after `before_setting`.
        let setting_act = env.sign_tip("owner", Name::new("setting.act.set"), vec![], 25);
        env.ancestry.add(&setting_act);
        env.history.insert(setting_act.id());

        let legacy_id = legacy_opening_grant_id(
            Some(VaultId(tid("vault"))),
            desc.verb(),
            desc.branch_power(),
            &[setting_act.id().0],
        );
        let legacy = LegacyOpeningGrant {
            id: legacy_id,
            verb: desc.verb().clone(),
            ordinary_power: desc.ordinary_power().clone(),
            branch_power: desc.branch_power().clone(),
            legacy_key: desc.legacy_key().unwrap().clone(),
            giver: Giver::Person(env.person("owner")),
            parent: None,
            source_ids: vec![setting_act.id().0],
            state: GrantState::Standing,
        };
        env.part.sync_legacy_openings(vec![legacy]);

        // An act whose parents did NOT see `setting_act` must NOT observe `legacy_id` via `as_known`.
        let unseen_view = env.part.as_known(&before_setting);
        assert!(
            unseen_view.legacy_opening(&legacy_id).is_none(),
            "as_known must hide legacy openings whose source_ids are absent from known"
        );
        // An act whose parents DID see `setting_act` observes `legacy_id`.
        let seen_view = env.part.as_known(&env.history);
        assert_eq!(
            seen_view.legacy_opening(&legacy_id).map(|(_, s)| s),
            Some(GrantState::Standing)
        );

        // A TAKE_BACK(L) whose parents did not see `setting_act` is refused with UNKNOWN_GRANT,
        // both before and after a valid TAKE_BACK(L) has landed.
        let unseen_tb = env.sign(
            "owner",
            act_kinds::TAKE_BACK,
            payload(&TakeBack { grant: legacy_id }),
            before_setting.iter().copied().collect(),
            26,
        );
        assert_eq!(
            fold_act(
                &mut env.part.clone(),
                &unseen_tb,
                &env.people,
                &env.table,
                &ParentChain::default(),
                &before_setting,
            )
            .unwrap_err()
            .word,
            words::UNKNOWN_GRANT
        );

        let seen_tb = env.sign_tip(
            "owner",
            act_kinds::TAKE_BACK,
            payload(&TakeBack { grant: legacy_id }),
            30,
        );
        env.fold_with_parents(&seen_tb, &ParentChain::default())
            .unwrap();
        assert_eq!(
            env.part.legacy_opening(&legacy_id).map(|(_, s)| s),
            Some(GrantState::Ended)
        );
        // Even after `seen_tb` populates `legacy_take_backs`, `unseen_tb` is STILL refused!
        assert_eq!(
            fold_act(
                &mut env.part.clone(),
                &unseen_tb,
                &env.people,
                &env.table,
                &ParentChain::default(),
                &before_setting,
            )
            .unwrap_err()
            .word,
            words::UNKNOWN_GRANT
        );
    }

    #[test]
    fn concurrent_non_owner_role_power_change_voided_by_take_back_in_both_orders() {
        let desc = set_name_desc();
        let power = desc.branch_power().clone();

        for take_assign in [true, false] {
            let mut env = Env::new(&["owner", "deputy", "alice"], &[]);
            // Give deputy TWO separate Grants: `ASSIGN_ROLE` and `branch_power`.
            let give_assign = env.sign_tip(
                "owner",
                act_kinds::GIVE,
                payload(&Give::new(
                    env.holder("deputy"),
                    None,
                    [powers::ASSIGN_ROLE].into(),
                    Reach::Vault,
                    GrantKind::Ordinary,
                )),
                20,
            );
            env.fold_with_parents(&give_assign, &ParentChain::default())
                .unwrap();
            let assign_grant = GrantId::of(&[&give_assign.id().0.to_stored()]);

            let give_power = env.sign_tip(
                "owner",
                act_kinds::GIVE,
                payload(&Give::new(
                    env.holder("deputy"),
                    None,
                    [power.clone()].into(),
                    Reach::Vault,
                    GrantKind::Ordinary,
                )),
                21,
            );
            env.fold_with_parents(&give_power, &ParentChain::default())
                .unwrap();
            let power_grant = GrantId::of(&[&give_power.id().0.to_stored()]);

            let give_alice = env.sign_tip(
                "owner",
                act_kinds::GIVE,
                payload(&Give::new(
                    env.holder("alice"),
                    Some(roles::MEMBER),
                    BTreeSet::new(),
                    Reach::Vault,
                    GrantKind::Ordinary,
                )),
                22,
            );
            env.fold_with_parents(&give_alice, &ParentChain::default())
                .unwrap();

            let base_parents: Vec<ActId> = env.history.iter().copied().collect();
            let base_known = env.history.clone();

            let taken_grant = if take_assign {
                assign_grant
            } else {
                power_grant
            };
            let tb = env.sign(
                "owner",
                act_kinds::TAKE_BACK,
                payload(&TakeBack { grant: taken_grant }),
                base_parents.clone(),
                30,
            );
            let rpc = env.sign(
                "deputy",
                act_kinds::ROLE_POWER_CHANGE,
                payload(
                    &RolePowerChange::give(roles::MEMBER, power.clone(), Reach::Vault, vec![])
                        .unwrap(),
                ),
                base_parents,
                30,
            );
            // A descendant act by `alice` written after `rpc` (unaware of `tb`).
            let alice_after_rpc = env.sign(
                "alice",
                Name::new("machine.name_set"),
                vec![],
                vec![rpc.id()],
                35,
            );

            // Order 1: `tb` first, then `rpc`.
            let mut p1 = env.part.clone();
            fold_act(
                &mut p1,
                &tb,
                &env.people,
                &env.table,
                &ParentChain::default(),
                &base_known,
            )
            .unwrap();
            fold_act(
                &mut p1,
                &rpc,
                &env.people,
                &env.table,
                &ParentChain::default(),
                &base_known,
            )
            .unwrap();

            // Order 2: `rpc` first, then check unfolded proved `tb`, then fold `tb`.
            let mut p2 = env.part.clone();
            fold_act(
                &mut p2,
                &rpc,
                &env.people,
                &env.table,
                &ParentChain::default(),
                &base_known,
            )
            .unwrap();
            let mut anc = env.ancestry.clone();
            anc.add(&tb);
            anc.add(&rpc);
            anc.add(&alice_after_rpc);
            let proved = vec![crate::ends::ProvedEnd {
                act: tb.id(),
                ends: Ends::Grant(taken_grant),
            }];
            let at = ActAt {
                act: alice_after_rpc.id(),
                parents: &alice_after_rpc.body.parents,
                ancestry: &anc,
                ends: &proved,
            };
            let rt = RoleTable::read(&env.table);
            // Even BEFORE `tb` lands in Order 2, proved `tb` in `at.ends` prevents `rpc` from authorizing `alice_after_rpc`!
            assert_eq!(
                p2.role_power_state(
                    &roles::MEMBER,
                    &power,
                    &Reach::Vault,
                    &ParentChain::default(),
                    rt.as_ref(),
                    &BTreeSet::new(),
                    Some(&at),
                )
                .unwrap(),
                None,
                "unfolded proved TAKE_BACK must void concurrent RolePowerChange during pass-2 replay (take_assign={take_assign})"
            );

            fold_act(
                &mut p2,
                &tb,
                &env.people,
                &env.table,
                &ParentChain::default(),
                &base_known,
            )
            .unwrap();

            assert_eq!(
                p1, p2,
                "GrantPart must be identical in both arrival orders (take_assign={take_assign})"
            );
            assert!(p1.is_role_power_change_voided(&rpc.id()));
            assert!(p1.role_power_rows().is_empty());
            assert_eq!(
                p1.role_power_state(
                    &roles::MEMBER,
                    &power,
                    &Reach::Vault,
                    &ParentChain::default(),
                    rt.as_ref(),
                    &BTreeSet::new(),
                    None,
                )
                .unwrap(),
                None,
                "voided non-Owner RolePowerChange must not stand (take_assign={take_assign})"
            );
            let pause = Value::Absent;
            let live_j = judge_act_power(
                &p1,
                &env.people,
                rt.as_ref(),
                &ActPowerQuery {
                    descriptor: &desc,
                    holder: env.holder("alice"),
                    reach: &Reach::Vault,
                    chain: &ParentChain::default(),
                    route: ActPowerRoute::Direct {
                        direct_owner_eligible: false,
                        machine_reach: AgentReach::Acts,
                        run_grants: None,
                    },
                    context: ActPowerContext::Live {
                        authority_now: Moment(100),
                        recording_now: Moment(100),
                        pause_after: &pause,
                        last_use_of: &|_| None,
                    },
                    role_presets: None,
                },
                false,
                None,
            );
            assert!(
                !live_j.is_allowed(),
                "alice must not gain act power from voided non-Owner RolePowerChange (take_assign={take_assign})"
            );
        }
    }

    #[test]
    fn concurrent_grant_lapse_does_not_void_pre_expiry_role_power_change_in_either_order() {
        let desc = set_name_desc();
        let power = desc.branch_power().clone();

        for lapse_assign in [true, false] {
            let mut env = Env::new(&["owner", "deputy", "alice"], &[]);
            let assign_kind = if lapse_assign {
                GrantKind::OrdinaryEnding {
                    end: EndChoice::At(Moment(100)),
                }
            } else {
                GrantKind::Ordinary
            };
            let power_kind = if lapse_assign {
                GrantKind::Ordinary
            } else {
                GrantKind::OrdinaryEnding {
                    end: EndChoice::At(Moment(100)),
                }
            };
            let give_assign = env.sign_tip(
                "owner",
                act_kinds::GIVE,
                payload(&Give::new(
                    env.holder("deputy"),
                    None,
                    [powers::ASSIGN_ROLE].into(),
                    Reach::Vault,
                    assign_kind,
                )),
                20,
            );
            env.fold_with_parents(&give_assign, &ParentChain::default())
                .unwrap();
            let assign_grant = GrantId::of(&[&give_assign.id().0.to_stored()]);

            let give_power = env.sign_tip(
                "owner",
                act_kinds::GIVE,
                payload(&Give::new(
                    env.holder("deputy"),
                    None,
                    [power.clone()].into(),
                    Reach::Vault,
                    power_kind,
                )),
                21,
            );
            env.fold_with_parents(&give_power, &ParentChain::default())
                .unwrap();
            let power_grant = GrantId::of(&[&give_power.id().0.to_stored()]);

            let give_alice = env.sign_tip(
                "owner",
                act_kinds::GIVE,
                payload(&Give::new(
                    env.holder("alice"),
                    Some(roles::MEMBER),
                    BTreeSet::new(),
                    Reach::Vault,
                    GrantKind::Ordinary,
                )),
                22,
            );
            env.fold_with_parents(&give_alice, &ParentChain::default())
                .unwrap();

            let base_parents: Vec<ActId> = env.history.iter().copied().collect();
            let base_known = env.history.clone();

            let lapsed_grant = if lapse_assign {
                assign_grant
            } else {
                power_grant
            };
            let lapse = env.sign(
                "owner",
                act_kinds::LAPSE,
                payload(&crate::fold::Lapse {
                    grant: lapsed_grant,
                }),
                base_parents.clone(),
                100,
            );
            let rpc = env.sign(
                "deputy",
                act_kinds::ROLE_POWER_CHANGE,
                payload(
                    &RolePowerChange::give(roles::MEMBER, power.clone(), Reach::Vault, vec![])
                        .unwrap(),
                ),
                base_parents,
                60,
            );
            let alice_after_rpc = env.sign(
                "alice",
                Name::new("machine.name_set"),
                vec![],
                vec![rpc.id()],
                65,
            );

            let lapse_end = crate::ends::ends_of(&lapse.body.kind, &lapse.body.payload)
                .expect("lapse produces a proved end");
            assert_eq!(lapse_end, Ends::GrantLapse(lapsed_grant));
            assert_eq!(lapse_end.standing(), crate::rule::standing::GRANT);

            let mut anc = env.ancestry.clone();
            anc.add(&lapse);
            anc.add(&rpc);
            anc.add(&alice_after_rpc);
            let proved = vec![crate::ends::ProvedEnd {
                act: lapse.id(),
                ends: lapse_end,
            }];
            let at = ActAt {
                act: alice_after_rpc.id(),
                parents: &alice_after_rpc.body.parents,
                ancestry: &anc,
                ends: &proved,
            };
            let rt = RoleTable::read(&env.table);
            let cell = RolePowerCell::new(roles::MEMBER, power.clone(), Reach::Vault).unwrap();

            // Order A (`alice_after_rpc` judged BEFORE `lapse` is folded into `part.grants`):
            let mut p_before = env.part.clone();
            fold_act(
                &mut p_before,
                &rpc,
                &env.people,
                &env.table,
                &ParentChain::default(),
                &base_known,
            )
            .unwrap();
            assert!(
                !stands_for(&p_before, &lapsed_grant, &at),
                "unfolded GrantLapse must still end the lapsed Grant itself in stands_for"
            );
            assert!(matches!(
                p_before
                    .role_power_state(
                        &roles::MEMBER,
                        &power,
                        &Reach::Vault,
                        &ParentChain::default(),
                        rt.as_ref(),
                        &BTreeSet::new(),
                        Some(&at),
                    )
                    .unwrap(),
                Some(RoleCellEffective::On {
                    role_change_act: Some(act),
                    ..
                }) if act == rpc.id()
            ));
            assert_eq!(p_before.role_power_heads(&cell, Some(&at)), vec![rpc.id()]);
            let j_before = judge_act_power(
                &p_before,
                &env.people,
                rt.as_ref(),
                &ActPowerQuery {
                    descriptor: &desc,
                    holder: env.holder("alice"),
                    reach: &Reach::Vault,
                    chain: &ParentChain::default(),
                    route: ActPowerRoute::Historical {
                        direct_owner_eligible: false,
                        signer_excluded: false,
                    },
                    context: ActPowerContext::Historical {
                        act_moment: Moment(65),
                        act: &at,
                    },
                    role_presets: None,
                },
                false,
                None,
            );
            assert!(
                j_before.is_allowed(),
                "unfolded proved grant.act.lapse must NOT void pre-expiry RolePowerChange (lapse_assign={lapse_assign})"
            );
            fold_act(
                &mut p_before,
                &lapse,
                &env.people,
                &env.table,
                &ParentChain::default(),
                &base_known,
            )
            .unwrap();

            // Order B (`lapse` folded BEFORE `rpc` and `alice_after_rpc`):
            let mut p_after = env.part.clone();
            fold_act(
                &mut p_after,
                &lapse,
                &env.people,
                &env.table,
                &ParentChain::default(),
                &base_known,
            )
            .unwrap();
            fold_act(
                &mut p_after,
                &rpc,
                &env.people,
                &env.table,
                &ParentChain::default(),
                &base_known,
            )
            .unwrap();
            assert!(
                !stands_for(&p_after, &lapsed_grant, &at),
                "folded GrantLapse must end the lapsed Grant itself in stands_for"
            );
            let j_after = judge_act_power(
                &p_after,
                &env.people,
                rt.as_ref(),
                &ActPowerQuery {
                    descriptor: &desc,
                    holder: env.holder("alice"),
                    reach: &Reach::Vault,
                    chain: &ParentChain::default(),
                    route: ActPowerRoute::Historical {
                        direct_owner_eligible: false,
                        signer_excluded: false,
                    },
                    context: ActPowerContext::Historical {
                        act_moment: Moment(65),
                        act: &at,
                    },
                    role_presets: None,
                },
                false,
                None,
            );
            assert!(
                j_after.is_allowed(),
                "folded grant.act.lapse must keep pre-expiry RolePowerChange active (lapse_assign={lapse_assign})"
            );
            assert_eq!(j_before, j_after);
            assert_eq!(p_before, p_after);
            assert!(!p_after.is_role_power_change_voided(&rpc.id()));
            assert_eq!(
                p_after.end_of(&lapsed_grant).map(|e| e.cause),
                Some(crate::ends::EndCause::RanOut)
            );
        }
    }

    #[test]
    fn undone_mutual_owner_take_back_clears_role_power_voided_by_in_all_orders() {
        let mut env = Env::new(&["owner1", "owner2", "alice"], &[]);
        let desc = set_name_desc();
        let power = desc.branch_power().clone();
        let owner1 = env.person("owner1");
        let owner1_grant = env.part.standing_of(&env.holder("owner1"))[0].id;

        let give_owner2 = env.sign_tip(
            "owner1",
            act_kinds::GIVE,
            payload(&Give::new(
                env.holder("owner2"),
                Some(roles::OWNER),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            20,
        );
        env.fold_with_parents(&give_owner2, &ParentChain::default())
            .unwrap();
        let owner2_grant = GrantId::of(&[&give_owner2.id().0.to_stored()]);

        let give_alice = env.sign_tip(
            "owner1",
            act_kinds::GIVE,
            payload(&Give::new(
                env.holder("alice"),
                Some(roles::MEMBER),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            21,
        );
        env.fold_with_parents(&give_alice, &ParentChain::default())
            .unwrap();

        let base_parents: Vec<ActId> = env.history.iter().copied().collect();
        let base_known = env.history.clone();

        // `tb1` removes owner2 (does not touch root holder owner1 -> wins under `keep_an_owner`).
        let tb1 = env.sign(
            "owner1",
            act_kinds::TAKE_BACK,
            payload(&TakeBack {
                grant: owner2_grant,
            }),
            base_parents.clone(),
            30,
        );
        // `tb2` removes owner1 (root holder -> loses / undone by `keep_an_owner`).
        let tb2 = env.sign(
            "owner2",
            act_kinds::TAKE_BACK,
            payload(&TakeBack {
                grant: owner1_grant,
            }),
            base_parents.clone(),
            30,
        );
        // Concurrent `RolePowerChange { member: true }` under surviving owner1's Grant.
        let rpc = env.sign(
            "owner1",
            act_kinds::ROLE_POWER_CHANGE,
            payload(
                &RolePowerChange::give(roles::MEMBER, power.clone(), Reach::Vault, vec![]).unwrap(),
            ),
            base_parents,
            30,
        );

        let acts = [&tb1, &tb2, &rpc];
        let perms = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        let rt = RoleTable::read(&env.table);
        let pause = Value::Absent;
        let mut results = Vec::new();
        for perm in perms {
            let mut part = env.part.clone();
            for &idx in &perm {
                let act = acts[idx];
                let actor = env.people.person_of_key(&act.body.signer).unwrap();
                let proves = crate::fold::SignerProves::Person {
                    actor,
                    by: crate::fold::ProvedBy::OwnKey,
                    owner_grade: true,
                };
                let handed = crate::fold::Handed {
                    people: &env.people,
                    role_table: &env.table,
                    chain: &ParentChain::default(),
                    history: &base_known,
                    rooting: core_people::Rooting::None,
                };
                let _ = crate::fold::fold_act_proved_rooted(
                    &mut part,
                    act,
                    &proves,
                    &handed,
                    Some(owner1),
                );
            }
            assert_eq!(crate::judge::owners(&part, &env.people), vec![owner1]);
            assert!(
                !part.is_role_power_change_voided(&rpc.id()),
                "undone tb2 must not leave rpc voided (perm={perm:?})"
            );
            assert!(part.has_take_back(&tb1.id()));
            assert!(!part.has_take_back(&tb2.id()));
            assert!(matches!(
                part.role_power_state(
                    &roles::MEMBER,
                    &power,
                    &Reach::Vault,
                    &ParentChain::default(),
                    rt.as_ref(),
                    &BTreeSet::new(),
                    None,
                )
                .unwrap(),
                Some(RoleCellEffective::On {
                    role_change_act: Some(act),
                    ..
                }) if act == rpc.id()
            ));
            let live_j = judge_act_power(
                &part,
                &env.people,
                rt.as_ref(),
                &ActPowerQuery {
                    descriptor: &desc,
                    holder: env.holder("alice"),
                    reach: &Reach::Vault,
                    chain: &ParentChain::default(),
                    route: ActPowerRoute::Direct {
                        direct_owner_eligible: false,
                        machine_reach: AgentReach::Acts,
                        run_grants: None,
                    },
                    context: ActPowerContext::Live {
                        authority_now: Moment(100),
                        recording_now: Moment(100),
                        pause_after: &pause,
                        last_use_of: &|_| None,
                    },
                    role_presets: None,
                },
                false,
                None,
            );
            assert!(
                live_j.is_allowed(),
                "alice must hold role power from non-voided rpc (perm={perm:?})"
            );
            results.push(part);
        }
        for (i, part) in results.iter().enumerate().skip(1) {
            assert_eq!(
                part, &results[0],
                "GrantPart must be identical across all 6 arrival orders (perm index {i})"
            );
        }
    }

    #[test]
    fn delegate_parent_removed_person_revokes_explicit_and_role_act_power() {
        let mut env = Env::new(
            &[
                "owner",
                "parent_explicit",
                "parent_role",
                "child_explicit",
                "child_role",
            ],
            &[],
        );
        let desc = ActPowerDescriptor::new(
            Name::new("demo"),
            Some([9u8; 32]),
            Name::new("demo.act"),
            Name::new("demo.act"),
            Name::new("demo.power.act"),
            None,
            [roles::MEMBER].into_iter().collect(),
            true,
            None,
        )
        .expect("valid descriptor");
        let power = desc.branch_power().clone();
        let rt = RoleTable::read(&env.table);
        let pause = Value::Absent;

        // 1. Explicit parent grant -> delegate grant to child_explicit.
        let p_exp_id = GrantId(tid("g-parent-explicit"));
        env.part.insert(
            Grant {
                id: p_exp_id,
                holder: env.holder("parent_explicit"),
                role: None,
                powers: [power.clone()].into_iter().collect(),
                reach: Reach::Vault,
                giver: Giver::Person(env.person("owner")),
                parent: None,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                narrowings: Vec::new(),
            },
            GrantState::Standing,
            None,
        );
        env.part.insert(
            Grant {
                id: GrantId(tid("g-child-explicit")),
                holder: env.holder("child_explicit"),
                role: None,
                powers: [power.clone()].into_iter().collect(),
                reach: Reach::Vault,
                giver: Giver::Person(env.person("parent_explicit")),
                parent: Some(p_exp_id),
                kind: GrantKind::Delegate {
                    ends: Moment(10_000),
                },
                line_maxima: BTreeMap::new(),
                narrowings: Vec::new(),
            },
            GrantState::Standing,
            None,
        );

        // 2. Role parent grant (member, which has demo.power.act via shipped role default) -> delegate grant to child_role.
        let p_role_id = GrantId(tid("g-parent-role"));
        env.part.insert(
            Grant {
                id: p_role_id,
                holder: env.holder("parent_role"),
                role: Some(roles::MEMBER),
                powers: BTreeSet::new(),
                reach: Reach::Vault,
                giver: Giver::Person(env.person("owner")),
                parent: None,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                narrowings: Vec::new(),
            },
            GrantState::Standing,
            None,
        );
        env.part.insert(
            Grant {
                id: GrantId(tid("g-child-role")),
                holder: env.holder("child_role"),
                role: None,
                powers: [power.clone()].into_iter().collect(),
                reach: Reach::Vault,
                giver: Giver::Person(env.person("parent_role")),
                parent: Some(p_role_id),
                kind: GrantKind::Delegate {
                    ends: Moment(10_000),
                },
                line_maxima: BTreeMap::new(),
                narrowings: Vec::new(),
            },
            GrantState::Standing,
            None,
        );

        let check = |env: &Env, who: &str| {
            judge_act_power(
                &env.part,
                &env.people,
                rt.as_ref(),
                &ActPowerQuery {
                    descriptor: &desc,
                    holder: env.holder(who),
                    reach: &Reach::Vault,
                    chain: &ParentChain::default(),
                    route: ActPowerRoute::Direct {
                        direct_owner_eligible: false,
                        machine_reach: AgentReach::Acts,
                        run_grants: None,
                    },
                    context: ActPowerContext::Live {
                        authority_now: Moment(100),
                        recording_now: Moment(100),
                        pause_after: &pause,
                        last_use_of: &|_| None,
                    },
                    role_presets: None,
                },
                true,
                None,
            )
            .is_allowed()
        };

        assert!(
            check(&env, "child_explicit"),
            "explicit delegate stands while parent is in"
        );
        assert!(
            check(&env, "child_role"),
            "role delegate stands while parent is in"
        );

        // Removing parent_explicit from PeoplePart immediately revokes child_explicit even though
        // the parent Grant row remains GrantState::Standing.
        let pe = env.person("parent_explicit");
        env.people.put_out(&pe);
        assert!(
            !check(&env, "child_explicit"),
            "removed parent must revoke explicit delegate"
        );
        assert!(
            check(&env, "child_role"),
            "unrelated role delegate remains unaffected"
        );

        // Removing parent_role from PeoplePart immediately revokes child_role.
        let pr = env.person("parent_role");
        env.people.put_out(&pr);
        assert!(
            !check(&env, "child_role"),
            "removed parent must revoke role delegate"
        );
    }

    #[test]
    fn delegate_multihop_chain_revocation_narrowing_expiry_and_depth() {
        let mut env = Env::new(&["owner", "p0", "p1", "p2"], &[]);
        let desc = ActPowerDescriptor::new(
            Name::new("demo"),
            Some([11u8; 32]),
            Name::new("demo.hop"),
            Name::new("demo.hop"),
            Name::new("demo.power.hop"),
            None,
            [roles::MEMBER].into_iter().collect(),
            true,
            None,
        )
        .expect("valid descriptor");
        let power = desc.branch_power().clone();
        let rt = RoleTable::read(&env.table);
        let pause = Value::Absent;

        let g0_id = GrantId(tid("g0-root"));
        let g1_id = GrantId(tid("g1-mid"));
        let g2_id = GrantId(tid("g2-leaf"));

        env.part.insert(
            Grant {
                id: g0_id,
                holder: env.holder("p0"),
                role: Some(roles::MEMBER),
                powers: BTreeSet::new(),
                reach: Reach::Vault,
                giver: Giver::Person(env.person("owner")),
                parent: None,
                kind: GrantKind::OrdinaryEnding {
                    end: EndChoice::At(Moment(500)),
                },
                line_maxima: BTreeMap::new(),
                narrowings: Vec::new(),
            },
            GrantState::Standing,
            None,
        );
        env.part.insert(
            Grant {
                id: g1_id,
                holder: env.holder("p1"),
                role: None,
                powers: [power.clone()].into_iter().collect(),
                reach: Reach::Vault,
                giver: Giver::Person(env.person("p0")),
                parent: Some(g0_id),
                kind: GrantKind::Delegate {
                    ends: Moment(1_000),
                },
                line_maxima: BTreeMap::new(),
                narrowings: Vec::new(),
            },
            GrantState::Standing,
            None,
        );
        env.part.insert(
            Grant {
                id: g2_id,
                holder: env.holder("p2"),
                role: None,
                powers: [power.clone()].into_iter().collect(),
                reach: Reach::Vault,
                giver: Giver::Person(env.person("p1")),
                parent: Some(g1_id),
                kind: GrantKind::Delegate {
                    ends: Moment(1_000),
                },
                line_maxima: BTreeMap::new(),
                narrowings: Vec::new(),
            },
            GrantState::Standing,
            None,
        );

        let check_at = |part: &GrantPart, people: &PeoplePart, who: Holder, now: u64| {
            judge_act_power(
                part,
                people,
                rt.as_ref(),
                &ActPowerQuery {
                    descriptor: &desc,
                    holder: who,
                    reach: &Reach::Vault,
                    chain: &ParentChain::default(),
                    route: ActPowerRoute::Direct {
                        direct_owner_eligible: false,
                        machine_reach: AgentReach::Acts,
                        run_grants: None,
                    },
                    context: ActPowerContext::Live {
                        authority_now: Moment(now),
                        recording_now: Moment(now),
                        pause_after: &pause,
                        last_use_of: &|_| None,
                    },
                    role_presets: None,
                },
                true,
                None,
            )
            .is_allowed()
        };

        assert!(
            check_at(&env.part, &env.people, env.holder("p2"), 100),
            "G0 -> G1 -> G2 stands initially"
        );

        // (a) Expiring grandparent G0 revokes G2 even though G1 and G2 have not expired.
        assert!(
            !check_at(&env.part, &env.people, env.holder("p2"), 500),
            "expired grandparent G0 must revoke G2"
        );

        // (b) Removing grandparent holder p0 revokes G2.
        let mut people_removed = env.people.clone();
        people_removed.put_out(&env.person("p0"));
        assert!(
            !check_at(&env.part, &people_removed, env.holder("p2"), 100),
            "removed grandparent holder must revoke G2"
        );

        // (c) Narrowing grandparent G0 revokes G2.
        let mut env_narrow = Env::new(&["owner", "p0", "p1", "p2"], &[]);
        env_narrow.part = env.part.clone();
        let narrow_act = env_narrow.sign_tip(
            "owner",
            act_kinds::NARROW,
            payload(&Narrow {
                grant: g0_id,
                at: Reach::Vault,
                removes: [power.clone()].into_iter().collect(),
                lower_maxima: BTreeMap::new(),
            }),
            120,
        );
        env_narrow
            .fold_with_parents(&narrow_act, &ParentChain::default())
            .expect("narrow g0");
        assert!(
            !check_at(
                &env_narrow.part,
                &env_narrow.people,
                env_narrow.holder("p2"),
                150
            ),
            "narrowed grandparent G0 must revoke G2"
        );

        // (d) Revoking grandparent G0 via TakeBack revokes G2.
        let mut env_revoked = Env::new(&["owner", "p0", "p1", "p2"], &[]);
        env_revoked.part = env.part.clone();
        let tb_act = env_revoked.sign_tip(
            "owner",
            act_kinds::TAKE_BACK,
            payload(&TakeBack { grant: g0_id }),
            120,
        );
        env_revoked
            .fold_with_parents(&tb_act, &ParentChain::default())
            .expect("take back g0");
        assert!(
            !check_at(
                &env_revoked.part,
                &env_revoked.people,
                env_revoked.holder("p2"),
                150
            ),
            "revoked grandparent G0 must revoke G2"
        );

        // (e) Depth limit matches GrantPart::stands_with_parents (8 delegate hops allowed, 9 rejected).
        let mut part_depth = env.part.clone();
        let mut people_depth = env.people.clone();
        let mut prev_id = g0_id;
        let mut prev_person = env.person("p0");
        let mut hop_holders = Vec::new();
        for hop in 1u8..=9 {
            let p = PersonId::of(&[b"hop-person", &[hop]]);
            people_depth.admit(p, PersonKind::Human);
            let h = Holder::person(p);
            let gid = GrantId(Id::of(P, &[b"hop-grant", &[hop]]));
            part_depth.insert(
                Grant {
                    id: gid,
                    holder: h,
                    role: None,
                    powers: [power.clone()].into_iter().collect(),
                    reach: Reach::Vault,
                    giver: Giver::Person(prev_person),
                    parent: Some(prev_id),
                    kind: GrantKind::Delegate {
                        ends: Moment(1_000),
                    },
                    line_maxima: BTreeMap::new(),
                    narrowings: Vec::new(),
                },
                GrantState::Standing,
                None,
            );
            hop_holders.push(h);
            prev_id = gid;
            prev_person = p;
        }
        assert!(
            check_at(&part_depth, &people_depth, hop_holders[7], 100),
            "8 delegate hops allowed"
        );
        assert!(
            !check_at(&part_depth, &people_depth, hop_holders[8], 100),
            "9 delegate hops exceed depth 8 limit"
        );
    }

    #[test]
    fn delegate_parent_paused_revokes_act_power() {
        let mut env = Env::new(&["owner", "child"], &["parent_agent"]);
        let verb = Name::new("fed.offer.make");
        let power = act_power_name(verb.as_str()).unwrap();
        let desc = ActPowerDescriptor::new(
            Name::new("fed"),
            Some([7u8; 32]),
            verb.clone(),
            verb,
            power.clone(),
            None,
            BTreeSet::new(),
            true,
            Some(Loss::SecretLeaving),
        )
        .unwrap();

        let parent_grant = GrantId(Id::of(P, &[b"paused-parent-grant"]));
        let child_grant = GrantId(Id::of(P, &[b"paused-child-grant"]));
        env.part.insert(
            Grant {
                id: parent_grant,
                holder: env.holder("parent_agent"),
                role: None,
                powers: [power.clone(), powers::GIVE].into_iter().collect(),
                reach: Reach::Vault,
                giver: Giver::Person(env.person("owner")),
                parent: None,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                narrowings: Vec::new(),
            },
            GrantState::Standing,
            None,
        );
        env.part.insert(
            Grant {
                id: child_grant,
                holder: env.holder("child"),
                role: None,
                powers: [power].into_iter().collect(),
                reach: Reach::Vault,
                giver: Giver::Person(env.person("parent_agent")),
                parent: Some(parent_grant),
                kind: GrantKind::Delegate {
                    ends: Moment(1_000),
                },
                line_maxima: BTreeMap::new(),
                narrowings: Vec::new(),
            },
            GrantState::Standing,
            None,
        );

        let table = RoleTable::read(&default_role_table());
        let chain = ParentChain::default();
        let pause_after = Value::Int(50);

        let judge_at = |rec_now: u64| {
            judge_act_power(
                &env.part,
                &env.people,
                table.as_ref(),
                &ActPowerQuery {
                    descriptor: &desc,
                    holder: env.holder("child"),
                    reach: &Reach::Vault,
                    chain: &chain,
                    route: ActPowerRoute::Direct {
                        direct_owner_eligible: false,
                        machine_reach: AgentReach::Acts,
                        run_grants: None,
                    },
                    context: ActPowerContext::Live {
                        authority_now: Moment(100),
                        recording_now: Moment(rec_now),
                        pause_after: &pause_after,
                        last_use_of: &|gid| (*gid == parent_grant).then_some(Moment(10)),
                    },
                    role_presets: None,
                },
                true,
                None,
            )
            .is_allowed()
        };

        assert!(
            judge_at(50),
            "unpaused agent parent keeps child delegate active"
        );
        assert!(
            !judge_at(60),
            "paused agent parent must immediately revoke child delegate act power"
        );
    }
}
