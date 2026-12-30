// PORTED FROM crates/oneiron-setting-contract/src/decide.rs @ fc850abbb26
// PORTED FROM crates/oneiron-setting-contract/src/value.rs @ fc850abbb26
// PORTED FROM crates/oneiron-setting-contract/src/lib.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/setting/read.rs @ fc850abbb26
//! The ONE function that gives the value in force (DESIGN.md 3.8; ARCH-0086 1.2 "Reading: one
//! walk" and 1.5 "The read"): from the rows at each place along a chain of parents handed in, and
//! the key's own compare rule.

mod member;

use crate::compare::meet_many;
use core_decls::setting::{KeyDecl, PlaceKind, SetBy};
use crate::key::KeyTable;
use crate::mark::{MarkRow, RelaxedRisky, mark_row_key, relaxation};
use crate::row::{
    DefaultRead, RowPlace, SettingPlace, SlotId, SlotRead, read_default, read_pin_slot, read_slot,
};
use crate::slot::{SettingPart, SlotStanding};
use crate::{SuppliedOrder, Value};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Axis, Place};
use core_scope::acts::Rosters;
use core_scope::log::RoomStatus;
use core_scope::room::RoomRoster;
use crate::{CircleRecord, Combination, SubjectRole, no_wider_of};
use core_scope::ParentChain;
use core_rows::store::View;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Where a value is read: the chain of the project's parents (handed in by the Gate, made from
/// Project's links), the person and the machine the act is for, and the item of a family of keys (a line) it is about.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ReadAt {
    pub chain: ParentChain,
    pub person: Option<Id>,
    pub machine: Option<Id>,
    /// The item of a family of keys the read is for (cards T28, T30): one value per item.
    pub item: Option<Id>,
    /// The row of a pack's declared kind the read is for (need G80: the account, the room), handed in only while
    /// the row stands ([`crate::row_place`]). A key that names the row's kind reads its value there, and with
    /// `person` that person's own value at the row.
    pub row: Option<RowPlace>,
}

impl ReadAt {
    /// A read at the vault alone.
    pub fn vault() -> ReadAt {
        ReadAt::default()
    }
    /// A read for one item of a family of keys (a line), at the vault.
    pub fn item(item: Id) -> ReadAt {
        ReadAt { item: Some(item), ..ReadAt::default() }
    }
}

/// A visibility admission alone never discloses a source.
pub const CIRCLE_VISIBILITY: Name = Name::new("grant.circle.visibility");

#[derive(Clone, Copy, Default)]
pub struct CircleAccess {
    pub visibility: bool,
    pub inspect: bool,
}

impl CircleAccess {
    /// Both decisions are the Gate's, on this reader and this area.
    pub fn admitted(admits: impl Fn(&Name) -> bool) -> Self {
        Self {
            visibility: admits(&CIRCLE_VISIBILITY),
            inspect: admits(&core_decls::grant::powers::READ),
        }
    }

    pub fn may_identify(self) -> bool {
        self.visibility && self.inspect
    }
}

/// The Gate supplies the verified act, Scope's folded rosters, and, for replay,
/// the signed ancestry. None of these come from the arguments of setting.set/read.
pub struct ReadContext<'a> {
    pub(crate) area: Place,
    pub(crate) actor: Option<Id>,
    vault: Option<Id>,
    scope: &'a Rosters,
    ancestors: Option<&'a BTreeSet<Id>>,
    audience: Option<Id>,
    contributor: Option<Id>,
    /// Reserved for a proved governing Grant. Not an authority to edit a setting.
    pub governor: Option<Id>,
    pub access: CircleAccess,
}

impl<'a> ReadContext<'a> {
    pub fn new(vault: Option<Id>, area: Place, actor: Option<Id>, scope: &'a Rosters) -> Self {
        Self {
            vault,
            area,
            actor,
            scope,
            ancestors: None,
            audience: None,
            contributor: None,
            governor: None,
            access: CircleAccess::default(),
        }
    }

    pub fn among(mut self, ancestors: &'a BTreeSet<Id>) -> Self {
        self.ancestors = Some(ancestors);
        self
    }

    /// The holder proved as the audience, not a list of names in the request.
    pub fn for_audience(mut self, holder: &core_decls::grant::Holder) -> Self {
        self.audience = holder.person_id();
        self
    }

    /// A contributor is a stored row's stamped writer, never its body's claim.
    pub fn contributed_by(mut self, row: &core_rows::store::Row) -> Self {
        self.contributor = Some(row.stamp.who);
        self
    }

    fn subject(&self, decl: &KeyDecl, at: &ReadAt) -> Option<Id> {
        match decl.subject {
            None => at.person,
            Some(SubjectRole::Acting) => self.actor,
            Some(SubjectRole::Audience) => self.audience,
            Some(SubjectRole::Contributor) => self.contributor,
        }
    }

    /// Consult only the roster lines the signer had seen. A room created beside
    /// the act cannot confer standing, nor can a later archive change its past.
    fn active(&self, room: &RoomRoster, member: Option<Id>) -> bool {
        let historical;
        let roster = if let Some(ancestors) = self.ancestors {
            let known: Vec<_> = self
                .scope
                .carried
                .iter()
                .filter(|(act, line)| line.roster == room.room() && ancestors.contains(*act))
                .map(|(_, line)| line.line)
                .collect();
            historical = room.as_known_by(&known);
            &historical
        } else {
            room
        };
        !roster.log().is_empty()
            && roster.status() != Some(RoomStatus::Archived)
            && member.is_none_or(|who| roster.roster().member(&who).is_some())
    }

    /// Validate shared and personal references against the actual source, not the
    /// claimed slot or a display name. Editing still requires ordinary Setting authority.
    pub fn circle_fits(&self, slot: &SettingPlace) -> bool {
        let (Some(vault), Some(actor)) = (self.vault, self.actor) else {
            return false;
        };
        self.scope.rooms.values().any(|room| {
            *room.place() == self.area
                && [None, Some(actor)]
                    .into_iter()
                    .any(|personal| CircleRecord::of(vault, room, personal).place() == *slot)
                && self.active(room, None)
        })
    }

    fn redact(&self, source: Source) -> Source {
        if self.access.may_identify() {
            return source;
        }
        match source {
            Source::Row(SettingPlace::Circle(_)) | Source::Pin(SettingPlace::Circle(_)) => {
                Source::HiddenCircle
            }
            Source::Unreadable(Some(SettingPlace::Circle(_))) => Source::Unreadable(None),
            other => other,
        }
    }
}

/// Neither peer is singled out. These are possible targets, not edit permissions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreferenceConflict {
    pub for_person: Option<SettingPlace>,
    pub for_scope: Option<SettingPlace>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Explanation {
    pub effective: InForce,
    pub area: Place,
    pub sources: Vec<Source>,
    pub conflict: Option<PreferenceConflict>,
    /// The settled switch that selected a different combiner, if any.
    pub alternative: Option<Name>,
}

/// What decided the value in force is a form of the seam (a pack reads it in the answer of `setting.read`): defined once there.
pub use core_decls::setting::Source;

/// The value in force, with what decided it and the standing of the deciding row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InForce {
    pub value: Value,
    pub source: Source,
    pub standing: SlotStanding,
}

/// One rank on the walk, narrowest first. Projects at one distance share a rank, as do
/// circles of the same scope.
type Rank = u32;

// TRIAL[setting-3]: the design gives no order between an item, a machine, a person and a project; built narrowest first: item, machine, person, projects by distance, vault.
// CHOICE[G80]: a row's value stands before all of them and a person's value at the row before the row's: the row is one thing, while a machine's or a person's value covers every row; the project the row lies in is wider than each.
fn places_along(decl: &KeyDecl, at: &ReadAt) -> Vec<(Rank, SettingPlace)> {
    let mut out = Vec::new();
    if let Some(row) = &at.row {
        // A key that did not declare the row's kind has no slot there: the read walks on.
        out.extend(at.person.and_then(|p| row.slot(decl, Some(p)).ok()).map(|place| (0, place)));
        out.extend(row.slot(decl, None).ok().map(|place| (1, place)));
    }
    if let (true, Some(i)) = (decl.admits(PlaceKind::Item), at.item) {
        out.push((2, SettingPlace::Item(i)));
    }
    if let (true, Some(m)) = (decl.admits(PlaceKind::Machine), at.machine) {
        out.push((3, SettingPlace::Machine(m)));
    }
    if let (true, Some(p)) = (decl.admits(PlaceKind::Person), at.person) {
        out.push((4, SettingPlace::Person(p)));
    }
    if decl.admits(PlaceKind::Project) {
        // TRIAL[setting-4]: a ParentChain holds four-axis Places; a Setting reads only the project axis of each ancestor.
        let mut nearest: BTreeMap<Id, u32> = BTreeMap::new();
        for (distance, place) in &at.chain.ancestors {
            if let Axis::One(project) = place.project {
                let d = nearest.entry(project).or_insert(*distance);
                *d = (*d).min(*distance);
            }
        }
        let mut projects: Vec<(Rank, SettingPlace)> =
            nearest.into_iter().map(|(p, d)| (5u32.saturating_add(d), SettingPlace::Project(p))).collect();
        projects.sort();
        out.extend(projects);
    }
    out
}

/// Full scope rank including Vault strictly wider than every `below` rank (including circles).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ScopeRank {
    Below(Rank),
    Vault,
}

/// The value in force of `key` for a reader `at`, from one view (one moment, SG-3).
///
/// - Any key with an order (`decl.values_meet()`, regardless of `SetBy::Normal` vs `SetBy::Risky`):
///   strict ordered ceilings apply across all scopes (`ARCH-0086` `#the-read` and `#the-rule`).
///   When no Pin stands on the scope chain, `start` (the vault's row, else the accepted default)
///   meets every value row below the vault. When one or more Pins stand on the chain, the narrowest
///   Pin rank `R_pin` sets `start` (meeting tying Pins at `R_pin`), releasing all value rows
///   strictly wider than `R_pin`, and meets `start` with every value row at rank `<= R_pin`.
/// - A key with no order (`!decl.values_meet()`): narrowest Pin wins over wider rows and over a
///   value row at equal rank, else narrowest value row, else vault/default.
/// - Any unreadable Pin on the chain, or any unreadable participating value row (or vault/default
///   when unpinned), fails closed to `strictest` with `Source::Unreadable(...)` and
///   `SlotStanding::Unreadable` (`SG-2`).
pub fn value_in_force(view: &dyn View, keys: &KeyTable, key: &Name, at: &ReadAt) -> Result<InForce, Refusal> {
    at.value_in_force(view, keys, key, &[], &[])
}

/// The ONE read of the value in force along `at`, evaluated strictly from folded signed acts in
/// `part` plus the immutable accepted `default` (never scanning raw store rows).
///
/// Matches [`value_in_force`] across Vault defaults, Vault values, per-place overrides, Pin
/// releases, cleared value/Pin slots, `DefaultRead::Lost`, `DefaultRead::Unreadable`, and
/// unreadable value/Pin slots (`SG-2` fail-closed to `decl.strictest`).
pub fn value_in_force_in_part(
    part: &SettingPart,
    default: DefaultRead,
    keys: &KeyTable,
    key: &Name,
    at: &ReadAt,
) -> Result<InForce, Refusal> {
    let decl = keys.require(key)?;
    let vault_empty = match &default {
        DefaultRead::Accepted(d) => SlotRead::Value(d.clone()),
        DefaultRead::Lost | DefaultRead::Unreadable => SlotRead::Unreadable,
    };
    let slot = |place: &SettingPlace| {
        let id = SlotId {
            key: key.clone(),
            place: *place,
        };
        match part.read(&id, keys, &SlotRead::NoRow) {
            Some((SlotRead::NoRow, standing)) => (SlotRead::NoRow, standing),
            Some(_) if *place == SettingPlace::Vault => part
                .read(&id, keys, &vault_empty)
                .unwrap_or((SlotRead::NoRow, SlotStanding::Empty)),
            Some(read) => read,
            None => (SlotRead::NoRow, SlotStanding::Empty),
        }
    };
    let pin_slot = |place: &SettingPlace| {
        let id = SlotId {
            key: key.clone(),
            place: *place,
        };
        part.read_pin(&id, keys)
            .unwrap_or((SlotRead::NoRow, SlotStanding::Empty))
    };
    let scopes: [&[Id]; 2] = [&[], &[]];
    // A bare ReadAt supplies neither an audience nor a contributing row.
    if matches!(
        decl.subject,
        Some(SubjectRole::Audience | SubjectRole::Contributor)
    ) {
        let at = ReadAt {
            person: None,
            ..at.clone()
        };
        return Ok(walk(decl, &at, &[], slot, pin_slot, default));
    }
    Ok(walk(decl, at, &scopes, slot, pin_slot, default))
}

impl ReadAt {
    /// The internal walk on already partitioned ranks. Gate reads use `ReadContext`,
    /// never externally supplied membership ids.
    pub(crate) fn value_in_force(
        &self,
        view: &dyn View,
        keys: &KeyTable,
        key: &Name,
        area_circles: &[Id],
        general_circles: &[Id],
    ) -> Result<InForce, Refusal> {
        let decl = keys.require(key)?;
        let slot = |place: &SettingPlace| read_slot(view, decl, place);
        let pin = |place: &SettingPlace| read_pin_slot(view, decl, place);
        let scopes = [area_circles, general_circles];
        // A bare ReadAt supplies neither an audience nor a contributing row.
        if matches!(decl.subject, Some(SubjectRole::Audience | SubjectRole::Contributor)) {
            let at = ReadAt { person: None, ..self.clone() };
            return Ok(walk(decl, &at, &[], slot, pin, read_default(view, decl)));
        }
        Ok(walk(decl, self, &scopes, slot, pin, read_default(view, decl)))
    }
}

type Candidate = (Rank, SettingPlace, SlotRead, SlotStanding);

fn first_unreadable_pin(
    pins_below: &[Candidate],
    vault_pin: &(SlotRead, SlotStanding),
) -> Option<SettingPlace> {
    pins_below
        .iter()
        .find(|(_, _, read, _)| *read == SlotRead::Unreadable)
        .map(|(_, place, _, _)| *place)
        .or_else(|| (vault_pin.0 == SlotRead::Unreadable).then_some(SettingPlace::Vault))
}

fn narrowest_pin_rank(
    pins_below: &[Candidate],
    vault_pin: &(SlotRead, SlotStanding),
) -> Option<ScopeRank> {
    pins_below
        .iter()
        .filter(|(_, _, read, _)| *read != SlotRead::NoRow)
        .map(|(rank, ..)| ScopeRank::Below(*rank))
        .min()
        .or_else(|| (vault_pin.0 != SlotRead::NoRow).then_some(ScopeRank::Vault))
}

impl ReadContext<'_> {
    /// Filter by area and by actual roster membership before even reading a slot.
    /// Personal peers, shared peers and ancestors are separate ranks. A wider area
    /// can constrain a bound, but is never a peer of the current area.
    fn circles(&self, at: &ReadAt) -> Vec<(Rank, SettingPlace)> {
        let (Some(vault), Some(person)) = (self.vault, at.person) else {
            return Vec::new();
        };
        let mut places = Vec::new();
        for room in self.scope.rooms.values() {
            let area = room.place();
            let here = *area == self.area;
            let ancestor = area.world == self.area.world
                && (self.area.is_inside(area)
                    || at
                        .chain
                        .ancestors
                        .iter()
                        .any(|(d, p)| *d > 0 && p.is_inside(area)));
            if !(here || ancestor) || !self.active(room, Some(person)) {
                continue;
            }
            let shared = CircleRecord::of(vault, room, None);
            if here {
                let own = CircleRecord {
                    personal: Some(person),
                    ..shared
                };
                places.push((Rank::MAX - 2, own.place()));
            }
            places.push((if here { Rank::MAX - 1 } else { Rank::MAX }, shared.place()));
        }
        places.sort();
        places
    }

    pub fn value_in_force(
        &self,
        view: &dyn View,
        keys: &KeyTable,
        key: &Name,
        at: &ReadAt,
    ) -> Result<InForce, Refusal> {
        let decl = keys.require(key)?;
        if decl.subject.is_none() && !decl.admits(PlaceKind::Circle) && decl.combination.is_none() {
            return value_in_force(view, keys, key, at);
        }
        Ok(self.explain(view, keys, key, at)?.effective)
    }

    /// The explanation is made from the deciding walk itself, before releasing
    /// either the contributing rows or the single deciding source to the reader.
    pub fn explain(
        &self,
        view: &dyn View,
        keys: &KeyTable,
        key: &Name,
        at: &ReadAt,
    ) -> Result<Explanation, Refusal> {
        let decl = keys.require(key)?;
        let at = ReadAt {
            person: self.subject(decl, at),
            ..at.clone()
        };
        let mut places = places_along(decl, &at);
        if decl.admits(PlaceKind::Circle) {
            places.extend(self.circles(&at));
        }
        let mut rows: Vec<Candidate> = places
            .iter()
            .filter_map(|&(rank, place)| {
                let (read, standing) = read_slot(view, decl, &place);
                (read != SlotRead::NoRow).then_some((rank, place, read, standing))
            })
            .collect();
        let pin_rows: Vec<Candidate> = places
            .iter()
            .filter_map(|&(rank, place)| {
                let (read, standing) = read_pin_slot(view, decl, &place);
                (read != SlotRead::NoRow).then_some((rank, place, read, standing))
            })
            .collect();
        let vault = if decl.admits(PlaceKind::Vault) {
            read_slot(view, decl, &SettingPlace::Vault)
        } else {
            (SlotRead::NoRow, SlotStanding::Empty)
        };
        let vault_pin = if decl.admits(PlaceKind::Vault) {
            read_pin_slot(view, decl, &SettingPlace::Vault)
        } else {
            (SlotRead::NoRow, SlotStanding::Empty)
        };
        let default = read_default(view, decl);
        let bounded = decl.values_meet();

        // SG-2: any unreadable Pin on the scope chain fails closed immediately.
        if let Some(place) = first_unreadable_pin(&pin_rows, &vault_pin) {
            let src = self.redact(Source::Unreadable(Some(place)));
            return Ok(Explanation {
                effective: InForce {
                    value: decl.strictest.clone(),
                    source: src,
                    standing: SlotStanding::Unreadable,
                },
                area: self.area,
                sources: vec![src],
                conflict: None,
                alternative: active_combiner(view, keys, decl),
            });
        }

        let r_pin = narrowest_pin_rank(&pin_rows, &vault_pin);
        let mut sources = Vec::new();
        let effective_vault = if bounded {
            if let Some(rp) = r_pin {
                rows.retain(|r| ScopeRank::Below(r.0) <= rp);
                match rp {
                    ScopeRank::Below(rank) => {
                        for (_, place, _, _) in pin_rows.iter().filter(|r| r.0 == rank) {
                            sources.push(self.redact(Source::Pin(*place)));
                        }
                    }
                    ScopeRank::Vault => {
                        sources.push(self.redact(Source::Pin(SettingPlace::Vault)));
                    }
                }
                for (_, place, read, _) in &rows {
                    sources.push(self.redact(if *read == SlotRead::Unreadable {
                        Source::Unreadable(Some(*place))
                    } else {
                        Source::Row(*place)
                    }));
                }
                if rp == ScopeRank::Vault {
                    if vault.0 != SlotRead::NoRow {
                        sources.push(self.redact(if vault.0 == SlotRead::Unreadable {
                            Source::Unreadable(Some(SettingPlace::Vault))
                        } else {
                            Source::Row(SettingPlace::Vault)
                        }));
                    }
                    vault
                } else {
                    (SlotRead::NoRow, SlotStanding::Empty)
                }
            } else {
                for (_, place, read, _) in &rows {
                    sources.push(self.redact(if *read == SlotRead::Unreadable {
                        Source::Unreadable(Some(*place))
                    } else {
                        Source::Row(*place)
                    }));
                }
                sources.push(
                    resolve(
                        decl,
                        &[],
                        vault.clone(),
                        &[],
                        (SlotRead::NoRow, SlotStanding::Empty),
                        default.clone(),
                    )
                    .source,
                );
                vault
            }
        } else {
            let min_val = rows
                .first()
                .map(|r| ScopeRank::Below(r.0))
                .or_else(|| (vault.0 != SlotRead::NoRow).then_some(ScopeRank::Vault));
            if let Some(rp) = r_pin
                && min_val.is_none_or(|rv| rp <= rv)
            {
                match rp {
                    ScopeRank::Below(rank) => {
                        for (_, place, _, _) in pin_rows.iter().filter(|r| r.0 == rank) {
                            sources.push(self.redact(Source::Pin(*place)));
                        }
                    }
                    ScopeRank::Vault => {
                        sources.push(self.redact(Source::Pin(SettingPlace::Vault)));
                    }
                }
            } else {
                if let Some((first, ..)) = rows.first().cloned() {
                    rows.retain(|r| r.0 == first);
                }
                for (_, place, read, _) in &rows {
                    sources.push(self.redact(if *read == SlotRead::Unreadable {
                        Source::Unreadable(Some(*place))
                    } else {
                        Source::Row(*place)
                    }));
                }
                if rows.is_empty() {
                    sources.push(
                        resolve(
                            decl,
                            &[],
                            vault.clone(),
                            &[],
                            (SlotRead::NoRow, SlotStanding::Empty),
                            default.clone(),
                        )
                        .source,
                    );
                }
            }
            vault
        };

        let alternative = active_combiner(view, keys, decl);
        let mut effective = if bounded {
            resolve_bounds(
                decl,
                &mut rows,
                &pin_rows,
                effective_vault,
                vault_pin,
                default,
                alternative.is_some(),
            )
        } else {
            resolve(decl, &rows, effective_vault, &pin_rows, vault_pin, default)
        };
        effective.source = if effective.standing == SlotStanding::Conflict {
            Source::Conflict
        } else {
            self.redact(effective.source)
        };
        let conflict = (effective.standing == SlotStanding::Conflict && !bounded).then(|| {
            let conflict_rank = match r_pin {
                Some(ScopeRank::Below(rank))
                    if rows.first().is_none_or(|r| rank <= r.0) =>
                {
                    Some(rank)
                }
                Some(ScopeRank::Vault) if rows.is_empty() => None,
                _ => rows.first().map(|r| r.0),
            };
            let for_scope = match (conflict_rank, self.area.project) {
                (None | Some(5..), Axis::One(project)) if decl.admits(PlaceKind::Project) => {
                    Some(SettingPlace::Project(project))
                }
                (None, _) if decl.admits(PlaceKind::Vault) => Some(SettingPlace::Vault),
                _ => None,
            };
            PreferenceConflict {
                for_person: at
                    .person
                    .filter(|_| {
                        decl.admits(PlaceKind::Person)
                            && conflict_rank.is_none_or(|rank| rank >= 4)
                    })
                    .map(SettingPlace::Person),
                for_scope,
            }
        });
        Ok(Explanation {
            effective,
            area: self.area,
            sources,
            conflict,
            alternative,
        })
    }
}

fn active_combiner(view: &dyn View, keys: &KeyTable, decl: &KeyDecl) -> Option<Name> {
    let Combination::GovernedAlternative { switch } = decl.combination.as_ref()? else {
        return None;
    };
    let policy = keys.get(switch)?;
    let admitted = read_mark(view, policy) == SetBy::Risky
        && read_slot(view, policy, &SettingPlace::Vault)
            == (SlotRead::Value(Value::Bool(true)), SlotStanding::Settled);
    admitted.then(|| switch.clone())
}

/// A governed alternative picks a least restrictive *existing* peer, never an
/// arbitrary winner among incomparable peers. Then the strict ordered walk
/// imposes all ceilings (respecting active Pins). An unreadable row never opts out.
fn resolve_bounds(
    decl: &KeyDecl,
    rows: &mut [Candidate],
    pins_below: &[Candidate],
    vault: (SlotRead, SlotStanding),
    vault_pin: (SlotRead, SlotStanding),
    default: DefaultRead,
    alternative: bool,
) -> InForce {
    let non_merge = matches!(decl.combination, Some(Combination::OrderedNeverMerged));
    for group in rows.chunk_by_mut(|a, b| a.0 == b.0) {
        if group.len() < 2 || group.iter().any(|r| r.2 == SlotRead::Unreadable) {
            continue;
        }
        let peers = matches!(group[0].1, SettingPlace::Circle(_)) && group[0].0 < Rank::MAX;
        if alternative && peers && group.iter().all(|r| r.3 == SlotStanding::Settled) {
            let widest = group
                .iter()
                .find(|candidate| {
                    group.iter().all(|row| {
                        matches!((&row.2, &candidate.2), (SlotRead::Value(a), SlotRead::Value(b))
                    if no_wider_of(decl, a, b))
                    })
                })
                .map(|r| r.1);
            if let Some(winner) = widest {
                for row in group {
                    if row.1 != winner {
                        row.2 = SlotRead::NoRow;
                    }
                }
                continue;
            }
        } else if !non_merge || group.iter().all(|r| r.2 == group[0].2) {
            continue;
        }
        return InForce {
            value: decl.strictest.clone(),
            source: Source::Conflict,
            standing: SlotStanding::Conflict,
        };
    }
    resolve(decl, rows, vault, pins_below, vault_pin, default)
}

fn walk(
    decl: &KeyDecl,
    at: &ReadAt,
    circle_scopes: &[&[Id]],
    slot: impl Fn(&SettingPlace) -> (SlotRead, SlotStanding),
    pin_slot: impl Fn(&SettingPlace) -> (SlotRead, SlotStanding),
    default: DefaultRead,
) -> InForce {
    let places = places_along(decl, at);
    let mut below: Vec<Candidate> = places
        .iter()
        .map(|&(rank, place)| {
            let (read, standing) = slot(&place);
            (rank, place, read, standing)
        })
        .collect();
    let mut pins_below: Vec<Candidate> = places
        .iter()
        .filter_map(|&(rank, place)| {
            let (read, standing) = pin_slot(&place);
            (read != SlotRead::NoRow).then_some((rank, place, read, standing))
        })
        .collect();
    if circle_scopes.iter().any(|ids| !ids.is_empty())
        && decl.admits(PlaceKind::Circle)
        && (decl.values_meet()
            || (below.iter().all(|r| r.2 == SlotRead::NoRow) && pins_below.is_empty()))
    {
        let before_v = below.len();
        let before_p = pins_below.len();
        for scope in circle_scopes {
            // Stable evidence even when memberships arrive in another order or overlap.
            for id in scope.iter().copied().collect::<BTreeSet<_>>() {
                let place = SettingPlace::Circle(id);
                let (read, standing) = slot(&place);
                if read != SlotRead::NoRow {
                    below.push((Rank::MAX, place, read, standing));
                }
                let (pread, pstanding) = pin_slot(&place);
                if pread != SlotRead::NoRow {
                    pins_below.push((Rank::MAX, place, pread, pstanding));
                }
            }
            if below.len() != before_v || pins_below.len() != before_p {
                break;
            }
        }
    }
    let (vault, vault_pin) = if decl.admits(PlaceKind::Vault) {
        (slot(&SettingPlace::Vault), pin_slot(&SettingPlace::Vault))
    } else {
        (
            (SlotRead::NoRow, SlotStanding::Empty),
            (SlotRead::NoRow, SlotStanding::Empty),
        )
    };
    resolve(decl, &below, vault, &pins_below, vault_pin, default)
}

/// The pure walk behind [`value_in_force`]: value rows below the vault narrowest first, the
/// vault's value row, Pin rows below the vault narrowest first, the vault's Pin row, and the
/// accepted default. Ordered keys enforce strict ordered ceilings regardless of `SetBy`.
pub(crate) fn resolve(
    decl: &KeyDecl,
    below: &[Candidate],
    vault: (SlotRead, SlotStanding),
    pins_below: &[Candidate],
    vault_pin: (SlotRead, SlotStanding),
    default: DefaultRead,
) -> InForce {
    let strictest = || decl.strictest.clone();
    let as_value = |read: &SlotRead| read.as_value(decl);

    // SG-2: any unreadable Pin row on the scope chain fails closed immediately.
    if let Some(place) = first_unreadable_pin(pins_below, &vault_pin) {
        return InForce {
            value: strictest(),
            source: Source::Unreadable(Some(place)),
            standing: SlotStanding::Unreadable,
        };
    }

    if decl.values_meet() {
        if let Some(r_pin) = narrowest_pin_rank(pins_below, &vault_pin) {
            // Collect all Pins tying at narrowest Pin rank `r_pin`.
            let tying_pins: Vec<(SettingPlace, &SlotRead, SlotStanding)> = match r_pin {
                ScopeRank::Below(rank) => pins_below
                    .iter()
                    .filter(|(r, _, read, _)| *r == rank && *read != SlotRead::NoRow)
                    .map(|(_, place, read, standing)| (*place, read, *standing))
                    .collect(),
                ScopeRank::Vault => vec![(SettingPlace::Vault, &vault_pin.0, vault_pin.1)],
            };
            let start = meet_many(
                decl,
                tying_pins.iter().filter_map(|(_, read, _)| as_value(read)),
                &strictest(),
            )
            .unwrap_or_else(strictest);
            let start_standing = tying_pins
                .iter()
                .fold(SlotStanding::Empty, |w, r| w.worse(r.2));
            let pin_decider = tying_pins
                .iter()
                .find(|(_, read, _)| {
                    as_value(read).is_some_and(|v| {
                        crate::compare::direction_under(decl, None, &v, &start)
                            == crate::Direction::Same
                    })
                })
                .map_or(tying_pins[0].0, |r| r.0);
            let start_source = Source::Pin(pin_decider);

            // Participating Value rows: at rank <= r_pin (narrowest first, including same scope).
            let mut participating: Vec<(SettingPlace, &SlotRead, SlotStanding)> = below
                .iter()
                .filter(|(rank, _, read, _)| {
                    *read != SlotRead::NoRow && ScopeRank::Below(*rank) <= r_pin
                })
                .map(|(_, place, read, standing)| (*place, read, *standing))
                .collect();
            if r_pin == ScopeRank::Vault && vault.0 != SlotRead::NoRow {
                participating.push((SettingPlace::Vault, &vault.0, vault.1));
            }
            if let Some((place, _, _)) = participating
                .iter()
                .find(|(_, read, _)| **read == SlotRead::Unreadable)
            {
                return InForce {
                    value: strictest(),
                    source: Source::Unreadable(Some(*place)),
                    standing: SlotStanding::Unreadable,
                };
            }
            let part_vals = participating.iter().filter_map(|(_, read, _)| as_value(read));
            let value = meet_many(
                decl,
                std::iter::once(start.clone()).chain(part_vals),
                &strictest(),
            )
            .unwrap_or_else(strictest);
            let standing = participating
                .iter()
                .fold(start_standing, |w, (_, _, s)| w.worse(*s));
            let narrowed = crate::compare::direction_under(decl, None, &start, &value)
                != crate::Direction::Same;
            let source = if narrowed {
                let exact = participating.iter().find(|(_, read, _)| {
                    as_value(read).is_some_and(|v| {
                        crate::compare::direction_under(decl, None, &v, &value)
                            == crate::Direction::Same
                    })
                });
                let narrowed_by = exact.or_else(|| {
                    participating.iter().find(|(_, read, _)| {
                        as_value(read).is_some_and(|v| {
                            let met = crate::compare::meet_of(decl, &start, &v)
                                .unwrap_or_else(strictest);
                            crate::compare::direction_under(decl, None, &start, &met)
                                != crate::Direction::Same
                        })
                    })
                });
                narrowed_by
                    .or_else(|| participating.first())
                    .map_or(start_source, |(place, _, _)| Source::Row(*place))
            } else {
                start_source
            };
            return InForce {
                value,
                source,
                standing,
            };
        }

        // Unpinned ordered key: Vault Value row (else accepted Default) meets every Value row
        // below Vault, regardless of SetBy::Normal vs SetBy::Risky.
        let first_unreadable = below
            .iter()
            .map(|(_, place, read, _)| (Some(*place), read))
            .chain(std::iter::once((Some(SettingPlace::Vault), &vault.0)))
            .find(|(_, read)| **read == SlotRead::Unreadable)
            .map(|(place, _)| place)
            .or_else(|| {
                (vault.0 == SlotRead::NoRow && default == DefaultRead::Unreadable).then_some(None)
            });
        if let Some(place) = first_unreadable {
            return InForce {
                value: strictest(),
                source: Source::Unreadable(place),
                standing: SlotStanding::Unreadable,
            };
        }
        let (start, start_source, start_standing) = match (&vault.0, &default) {
            (SlotRead::Value(v), _) => (v.clone(), Source::Row(SettingPlace::Vault), vault.1),
            (SlotRead::NoRow, DefaultRead::Accepted(d)) => {
                (d.clone(), Source::Default, SlotStanding::Settled)
            }
            (SlotRead::NoRow, DefaultRead::Lost) => {
                (strictest(), Source::DefaultLost, SlotStanding::Settled)
            }
            (SlotRead::Unreadable, _) | (SlotRead::NoRow, DefaultRead::Unreadable) => {
                unreachable!("unreadable vault/default handled above")
            }
        };
        let rows_below = below.iter().filter_map(|(_, _, read, _)| as_value(read));
        let value = meet_many(decl, std::iter::once(start.clone()).chain(rows_below), &strictest())
            .unwrap_or_else(strictest);
        let standing = below
            .iter()
            .filter(|r| r.2 != SlotRead::NoRow)
            .fold(start_standing, |w, r| w.worse(r.3));
        let decider = below.iter().find(|(_, _, read, _)| {
            as_value(read).is_some_and(|v| {
                crate::compare::direction_under(decl, None, &v, &value) == crate::Direction::Same
            })
        });
        let source = decider.map_or(start_source, |(_, place, _, _)| Source::Row(*place));
        return InForce {
            value,
            source,
            standing,
        };
    }

    // Unordered key (`!decl.values_meet()`): narrowest Pin wins over wider rows (and over a Value
    // row at equal rank; disagreeing Pins at equal rank yield Conflict / strictest), else narrowest
    // Value row, else Vault / Default.
    let mut pin_ranks: BTreeMap<ScopeRank, Vec<(SettingPlace, &SlotRead, SlotStanding)>> =
        BTreeMap::new();
    for (rank, place, read, standing) in pins_below {
        if *read != SlotRead::NoRow {
            pin_ranks
                .entry(ScopeRank::Below(*rank))
                .or_default()
                .push((*place, read, *standing));
        }
    }
    if vault_pin.0 != SlotRead::NoRow {
        pin_ranks
            .entry(ScopeRank::Vault)
            .or_default()
            .push((SettingPlace::Vault, &vault_pin.0, vault_pin.1));
    }

    let mut val_ranks: BTreeMap<ScopeRank, Vec<(SettingPlace, &SlotRead, SlotStanding)>> =
        BTreeMap::new();
    for (rank, place, read, standing) in below {
        if *read != SlotRead::NoRow {
            val_ranks
                .entry(ScopeRank::Below(*rank))
                .or_default()
                .push((*place, read, *standing));
        }
    }
    if vault.0 != SlotRead::NoRow {
        val_ranks
            .entry(ScopeRank::Vault)
            .or_default()
            .push((SettingPlace::Vault, &vault.0, vault.1));
    }

    let first_pin = pin_ranks.into_iter().next();
    let first_val = val_ranks.into_iter().next();

    if let Some((rp, rows)) = first_pin
        && first_val.as_ref().is_none_or(|(rv, _)| rp <= *rv)
    {
        let (place, read, _) = rows[0];
        let standing = rows.iter().fold(SlotStanding::Empty, |w, r| w.worse(r.2));
        if rows.iter().any(|(_, other, _)| *other != read) {
            return InForce {
                value: strictest(),
                source: Source::Conflict,
                standing: SlotStanding::Conflict,
            };
        }
        return InForce {
            value: as_value(read).unwrap_or_else(strictest),
            source: Source::Pin(place),
            standing,
        };
    }

    if let Some((_, rows)) = first_val {
        let (place, read, _) = rows[0];
        if let Some((place, _, _)) = rows.iter().find(|(_, r, _)| **r == SlotRead::Unreadable) {
            return InForce {
                value: strictest(),
                source: Source::Unreadable(Some(*place)),
                standing: SlotStanding::Unreadable,
            };
        }
        let standing = rows.iter().fold(SlotStanding::Empty, |w, r| w.worse(r.2));
        if rows.iter().any(|(_, other, _)| *other != read) {
            return InForce {
                value: strictest(),
                source: Source::Conflict,
                standing: SlotStanding::Conflict,
            };
        }
        return InForce {
            value: as_value(read).unwrap_or_else(strictest),
            source: Source::Row(place),
            standing,
        };
    }

    match default {
        DefaultRead::Accepted(d) => InForce {
            value: d,
            source: Source::Default,
            standing: SlotStanding::Settled,
        },
        DefaultRead::Lost => InForce {
            value: strictest(),
            source: Source::DefaultLost,
            standing: SlotStanding::Settled,
        },
        DefaultRead::Unreadable => InForce {
            value: strictest(),
            source: Source::Unreadable(None),
            standing: SlotStanding::Unreadable,
        },
    }
}

/// The places whose own value (or Pin) gives `in_force`, narrowest first and vault last.
pub(crate) fn places_that_decide(view: &dyn View, decl: &KeyDecl, at: &ReadAt, in_force: &InForce) -> Vec<SettingPlace> {
    let vault_entry = decl
        .admits(PlaceKind::Vault)
        .then_some((ScopeRank::Vault, SettingPlace::Vault));
    let chain = || {
        places_along(decl, at)
            .into_iter()
            .map(|(r, p)| (ScopeRank::Below(r), p))
            .chain(vault_entry)
    };
    let gives = |read: &SlotRead| {
        read.as_value(decl).is_some_and(|value| {
            crate::compare::direction_under(decl, None, &value, &in_force.value)
                == crate::Direction::Same
        })
    };
    match in_force.source {
        Source::Pin(decided) => {
            let pins: Vec<(ScopeRank, SettingPlace, SlotRead)> = chain()
                .map(|(rank, place)| (rank, place, read_pin_slot(view, decl, &place).0))
                .filter(|(_, _, read)| *read != SlotRead::NoRow)
                .collect();
            let rank = pins
                .iter()
                .find(|(_, place, _)| *place == decided)
                .map(|(rank, _, _)| *rank);
            let at_rank: Vec<_> = pins
                .iter()
                .filter(|(own, _, _)| Some(*own) == rank)
                .collect();
            let deciding: Vec<SettingPlace> = at_rank
                .iter()
                .filter(|(_, _, read)| gives(read))
                .map(|(_, place, _)| *place)
                .collect();
            if deciding.is_empty() {
                let fallback: Vec<SettingPlace> =
                    at_rank.into_iter().map(|(_, place, _)| *place).collect();
                if fallback.is_empty() { vec![decided] } else { fallback }
            } else {
                deciding
            }
        }
        Source::Unreadable(Some(decided))
            if read_pin_slot(view, decl, &decided).0 == SlotRead::Unreadable =>
        {
            vec![decided]
        }
        Source::Row(decided) | Source::Unreadable(Some(decided)) => {
            let r_pin = chain()
                .filter(|(_, place)| read_pin_slot(view, decl, place).0 != SlotRead::NoRow)
                .map(|(rank, _)| rank)
                .min();
            let along: Vec<(ScopeRank, SettingPlace, SlotRead)> = chain()
                .filter(|(rank, _)| !decl.values_meet() || r_pin.is_none_or(|rp| *rank <= rp))
                .map(|(rank, place)| (rank, place, read_slot(view, decl, &place).0))
                .filter(|(_, _, read)| *read != SlotRead::NoRow)
                .collect();
            let rank = along
                .iter()
                .find(|(_, place, _)| *place == decided)
                .map(|(rank, _, _)| *rank);
            let strictest_wins = decl.values_meet();
            let deciding: Vec<SettingPlace> = along
                .iter()
                .filter(|(own, _, read)| {
                    if strictest_wins {
                        gives(read)
                    } else {
                        Some(*own) == rank
                    }
                })
                .map(|(_, place, _)| *place)
                .collect();
            if deciding.is_empty() {
                along.into_iter().map(|(_, place, _)| place).collect()
            } else {
                deciding
            }
        }
        _ => Vec::new(),
    }
}

/// The mark in force of a key: the Owner's last move, else the declared mark. A row that cannot be read reads
/// `Risky`, the stricter of the two, as an unreadable value reads its strictest (SG-2).
pub fn mark_in_force(view: &dyn View, keys: &KeyTable, key: &Name) -> Result<SetBy, Refusal> {
    let decl = keys.require(key)?;
    Ok(read_mark(view, decl))
}

pub(crate) fn read_mark(view: &dyn View, decl: &KeyDecl) -> SetBy {
    match view.get(&mark_row_key(&decl.name)) {
        None => decl.set_by,
        Some(row) => match row.read_in_form::<MarkRow>() {
            Ok(body) if body.key == decl.name => body.set_by,
            _ => SetBy::Risky,
        },
    }
}

/// The risky Settings now relaxed, read from one view: for every key declared risky, its mark in force and its value
/// in force at the vault, classified by [`relaxation`]. The taint line (the vault's status, every receipt and every
/// report) reads this list; a normal key's change is a row in the list of changes and nothing more.
pub fn relaxed_risky(view: &dyn View, keys: &KeyTable) -> Vec<RelaxedRisky> {
    keys.iter()
        .filter(|decl| decl.set_by == SetBy::Risky)
        .filter_map(|decl| {
            let in_force = value_in_force(view, keys, &decl.name, &ReadAt::vault()).ok()?;
            relaxation(decl, keys.supplied(&decl.name), read_mark(view, decl), &in_force.value)
        })
        .collect()
}

/// An observed amount past the value in force of a key (SG14).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crossing {
    pub key: Name,
    pub bound: Value,
    pub observed: Value,
    /// True only for a key whose default refuses work and names its carrier (DESIGN.md 3.8 and part 5); every other
    /// key is advisory: its crossing is reported and delays or refuses nothing.
    pub refuses: bool,
}

/// A crossing for a key with a built-in order. For a key with a supplied order use
/// [`crossing_under`] with [`KeyTable::supplied`].
pub fn crossing(decl: &KeyDecl, bound: &Value, observed: &Value) -> Option<Crossing> {
    crossing_under(decl, None, bound, observed)
}

/// Whether `observed` crosses `bound` by the key's own order. The Gate reports an advisory
/// crossing and goes on, and refuses only where `refuses` is true.
pub fn crossing_under(
    decl: &KeyDecl,
    supplied: Option<&SuppliedOrder>,
    bound: &Value,
    observed: &Value,
) -> Option<Crossing> {
    crate::compare::direction_under(decl, supplied, bound, observed)
        .is_loose()
        .then(|| Crossing {
            key: decl.name.clone(),
            bound: bound.clone(),
            observed: observed.clone(),
            refuses: decl.refuses_work.as_ref().is_some_and(|r| r.carrier.is_some()),
        })
}

#[cfg(test)]
mod max_hops_folded_setting_part_tests {
    use super::{ReadAt, Source, value_in_force, value_in_force_in_part};
    use crate::row::{
        DefaultRead, DefaultRow, SettingPlace, SlotId, default_row_key, first_commit, read_default,
    };
    use crate::slot::{
        ACT_SET, ActProofs, CountsBy, Doubt, SettingAct, SettingActPayload, SettingPart,
        SlotStanding, SlotWrite, Written, fold_act_per_key, projection,
    };
    use crate::{Actor, KIND_DEFAULT, KeyTable, Kin, Value};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::Name;
    use core_decls::setting::{ChangeSigner, CompareRule, KeyDecl, PlaceKind, SubjectRole};
    use core_rows::scope::{Axis, Moment, Place};
    use core_rows::store::{Batch, Change, Draft, Stamp};
    use core_scope::ParentChain;
    use core_store::Store;
    use std::collections::BTreeSet;

    const TEST_P: Purpose = Purpose::new("test.setting.value_in_force_in_part");

    fn tid(label: &str) -> Id {
        Id::of(TEST_P, &[label.as_bytes()])
    }

    fn owner_proofs() -> ActProofs {
        ActProofs {
            decider: Some(Actor::Person(tid("owner"))),
            power_live: true,
            doubt: Doubt::None,
            kin: Kin::default(),
        }
    }

    fn fold_write(part: &mut SettingPart, keys: &KeyTable, tag: &str, write: SlotWrite) {
        let payload = SettingActPayload {
            writes: vec![write],
        }
        .encode();
        let by_proofs = |_: &Name, place: &SettingPlace| {
            if place.row().is_some() {
                CountsBy::NotHeld
            } else {
                CountsBy::Proofs
            }
        };
        fold_act_per_key(
            part,
            &SettingAct {
                id: tid(tag),
                kind: &ACT_SET,
                payload: &payload,
                line: None,
                asks: None,
            },
            keys,
            &by_proofs,
            &owner_proofs(),
            ChangeSigner::Owner,
            &BTreeSet::new(),
            false,
        )
        .expect("fold write into SettingPart");
    }

    #[test]
    fn max_hops_folded_setting_part_value_in_force_in_part_parity_and_sg2() {
        let max_hops = Name::new("grant.delegation.max_hops");
        let aud_key = Name::new("test.audience_cap");
        let decl = KeyDecl::new(
            max_hops.clone(),
            Value::Int(8),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project]);
        let aud_decl = KeyDecl::new(
            aud_key.clone(),
            Value::Int(5),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Person])
        .subject(SubjectRole::Audience);
        let keys = KeyTable::build(vec![
            (Name::new("grant"), decl.clone()),
            (Name::new("core"), aud_decl),
        ])
        .expect("keys build");

        let (store, mut write) = Store::open_in_memory();
        let mut apply = |batch: Batch, tag: &str| {
            write
                .apply(Change::from_batch(
                    batch,
                    &Stamp {
                        who: tid("owner"),
                        when: Moment(1),
                        basis: tid(tag),
                        machine: tid("this-machine"),
                    },
                ))
                .expect("apply batch");
        };
        apply(first_commit(&keys), "first-commit");

        let whole = Place::whole_world(tid("world"));
        let parent_pid = tid("proj-parent");
        let child_pid = tid("proj-child");
        let parent_place = Place {
            project: Axis::One(parent_pid),
            ..whole
        };
        let child_place = Place {
            project: Axis::One(child_pid),
            ..whole
        };

        let at_vault = ReadAt::vault();
        let at_parent = ReadAt {
            chain: ParentChain::alone(parent_place),
            ..ReadAt::vault()
        };
        let at_child = ReadAt {
            chain: ParentChain {
                ancestors: vec![(0, child_place), (1, parent_place)],
            },
            ..ReadAt::vault()
        };

        let mut part = SettingPart::new();

        let assert_all_parity = |store: &Store,
                                 part: &SettingPart,
                                 expect_vault: i64,
                                 expect_parent: i64,
                                 expect_child: i64,
                                 stage: &str| {
            let snap = store.snapshot();
            let def = read_default(&snap, &decl);
            for (at, expect, label) in [
                (&at_vault, expect_vault, "vault"),
                (&at_parent, expect_parent, "parent"),
                (&at_child, expect_child, "child"),
            ] {
                let from_store = value_in_force(&snap, &keys, &max_hops, at).expect("from_store");
                let from_part = value_in_force_in_part(part, def.clone(), &keys, &max_hops, at)
                    .expect("from_part");
                assert_eq!(
                    from_part, from_store,
                    "{stage} ({label}): value_in_force_in_part must match value_in_force"
                );
                assert_eq!(
                    from_part.value,
                    Value::Int(expect),
                    "{stage} ({label}): unexpected value"
                );
            }
        };

        // 1. Accepted default (8).
        assert_all_parity(&store, &part, 8, 8, 8, "accepted default");

        // 2. Vault tightening (8 -> 1).
        let vault_slot = SlotId {
            key: max_hops.clone(),
            place: SettingPlace::Vault,
        };
        fold_write(
            &mut part,
            &keys,
            "vault-1",
            SlotWrite::set(max_hops.clone(), SettingPlace::Vault, &Value::Int(1), vec![]),
        );
        apply(projection(&store.snapshot(), &part, &keys), "proj-vault-1");
        assert_all_parity(&store, &part, 1, 1, 1, "vault tighten=1");

        // 3. Per-project stricter override (parent = 0).
        let parent_slot = SlotId {
            key: max_hops.clone(),
            place: SettingPlace::Project(parent_pid),
        };
        fold_write(
            &mut part,
            &keys,
            "parent-0",
            SlotWrite::set(
                max_hops.clone(),
                SettingPlace::Project(parent_pid),
                &Value::Int(0),
                vec![],
            ),
        );
        apply(projection(&store.snapshot(), &part, &keys), "proj-parent-0");
        assert_all_parity(&store, &part, 1, 0, 0, "parent override=0");

        // 4. Child-project Pin releasing wider ceiling (child pin = 2).
        let child_slot = SlotId {
            key: max_hops.clone(),
            place: SettingPlace::Project(child_pid),
        };
        fold_write(
            &mut part,
            &keys,
            "child-pin-2",
            SlotWrite::pin_set(
                max_hops.clone(),
                SettingPlace::Project(child_pid),
                &Value::Int(2),
                vec![],
            ),
        );
        apply(
            projection(&store.snapshot(), &part, &keys),
            "proj-child-pin-2",
        );
        assert_all_parity(&store, &part, 1, 0, 2, "child pin=2");

        // 5. Cleared Pin slot restores parent override (0) at child.
        let child_pin_heads = part.pin_heads(&child_slot);
        fold_write(
            &mut part,
            &keys,
            "child-pin-clear",
            SlotWrite::pin_clear(
                max_hops.clone(),
                SettingPlace::Project(child_pid),
                child_pin_heads,
            ),
        );
        apply(
            projection(&store.snapshot(), &part, &keys),
            "proj-child-pin-clear",
        );
        assert_all_parity(&store, &part, 1, 0, 0, "cleared child pin");

        // 6. Cleared parent + vault value slots fall back to accepted default (8).
        let parent_heads = part.heads(&parent_slot);
        fold_write(
            &mut part,
            &keys,
            "parent-clear",
            SlotWrite::clear(
                max_hops.clone(),
                SettingPlace::Project(parent_pid),
                parent_heads,
            ),
        );
        let vault_heads = part.heads(&vault_slot);
        fold_write(
            &mut part,
            &keys,
            "vault-clear",
            SlotWrite::clear(max_hops.clone(), SettingPlace::Vault, vault_heads),
        );
        apply(
            projection(&store.snapshot(), &part, &keys),
            "proj-clear-values",
        );
        assert_all_parity(&store, &part, 8, 8, 8, "cleared value slots");

        // 7. DefaultRead::Lost fails closed to strictest (0) with Source::DefaultLost.
        let def_key = default_row_key(&max_hops);
        apply(Batch::new().delete(def_key.clone()), "delete-default");
        assert_eq!(read_default(&store.snapshot(), &decl), DefaultRead::Lost);
        assert_all_parity(&store, &part, 0, 0, 0, "default lost");
        let lost_res =
            value_in_force_in_part(&part, DefaultRead::Lost, &keys, &max_hops, &at_child)
                .expect("lost");
        assert_eq!(lost_res.source, Source::DefaultLost);

        // 8. DefaultRead::Unreadable fails closed to strictest (0) with Source::Unreadable(None).
        apply(
            Batch::new().put(Draft {
                key: def_key.clone(),
                kind: KIND_DEFAULT,
                place: whole,
                body: b"corrupt-default-bytes".to_vec(),
                readers: None,
            }),
            "corrupt-default",
        );
        assert_eq!(
            read_default(&store.snapshot(), &decl),
            DefaultRead::Unreadable
        );
        assert_all_parity(&store, &part, 0, 0, 0, "default unreadable");
        let unread_def =
            value_in_force_in_part(&part, DefaultRead::Unreadable, &keys, &max_hops, &at_child)
                .expect("unreadable default");
        assert_eq!(unread_def.source, Source::Unreadable(None));
        assert_eq!(unread_def.standing, SlotStanding::Unreadable);

        // Restore valid accepted default (8) before testing unreadable value and Pin slots.
        apply(
            Batch::new().put(Draft::of(
                def_key,
                KIND_DEFAULT,
                whole,
                &DefaultRow {
                    key: max_hops.clone(),
                    value: Value::Int(8),
                },
            )),
            "restore-default",
        );
        assert_all_parity(&store, &part, 8, 8, 8, "restored default");

        // 9. Unreadable value slot at parent fails closed to 0 at parent & child (SG-2).
        let parent_heads = part.heads(&parent_slot);
        fold_write(
            &mut part,
            &keys,
            "parent-unreadable",
            SlotWrite {
                key: max_hops.clone(),
                place: SettingPlace::Project(parent_pid),
                value: Written::Set(b"not-a-valid-value".to_vec()),
                seen: parent_heads,
            },
        );
        apply(
            projection(&store.snapshot(), &part, &keys),
            "proj-parent-unreadable",
        );
        assert_all_parity(&store, &part, 8, 0, 0, "unreadable parent value slot");
        let unread_val = value_in_force_in_part(
            &part,
            read_default(&store.snapshot(), &decl),
            &keys,
            &max_hops,
            &at_child,
        )
        .expect("unreadable value");
        assert_eq!(
            unread_val.source,
            Source::Unreadable(Some(SettingPlace::Project(parent_pid)))
        );
        assert_eq!(unread_val.standing, SlotStanding::Unreadable);

        // Clear unreadable parent value slot.
        let parent_heads = part.heads(&parent_slot);
        fold_write(
            &mut part,
            &keys,
            "parent-clear-bad",
            SlotWrite::clear(
                max_hops.clone(),
                SettingPlace::Project(parent_pid),
                parent_heads,
            ),
        );
        apply(
            projection(&store.snapshot(), &part, &keys),
            "proj-parent-clear-bad",
        );
        assert_all_parity(&store, &part, 8, 8, 8, "cleared unreadable value slot");

        // 10. Unreadable Pin slot at child fails closed to 0 at child (SG-2).
        let child_pin_heads = part.pin_heads(&child_slot);
        fold_write(
            &mut part,
            &keys,
            "child-pin-unreadable",
            SlotWrite {
                key: max_hops.clone(),
                place: SettingPlace::Project(child_pid),
                value: Written::PinSet(b"not-a-valid-pin".to_vec()),
                seen: child_pin_heads,
            },
        );
        apply(
            projection(&store.snapshot(), &part, &keys),
            "proj-child-pin-unreadable",
        );
        assert_all_parity(&store, &part, 8, 8, 0, "unreadable child pin slot");
        let unread_pin = value_in_force_in_part(
            &part,
            read_default(&store.snapshot(), &decl),
            &keys,
            &max_hops,
            &at_child,
        )
        .expect("unreadable pin");
        assert_eq!(
            unread_pin.source,
            Source::Unreadable(Some(SettingPlace::Project(child_pid)))
        );
        assert_eq!(unread_pin.standing, SlotStanding::Unreadable);

        // 11. SubjectRole::Audience strips bare ReadAt.person identically to value_in_force,
        //     and unknown keys refuse identically.
        let person_id = tid("alice");
        fold_write(
            &mut part,
            &keys,
            "aud-person-1",
            SlotWrite::set(
                aud_key.clone(),
                SettingPlace::Person(person_id),
                &Value::Int(1),
                vec![],
            ),
        );
        apply(
            projection(&store.snapshot(), &part, &keys),
            "proj-aud-person-1",
        );
        let at_person = ReadAt {
            person: Some(person_id),
            ..ReadAt::vault()
        };
        let snap = store.snapshot();
        let aud_from_store =
            value_in_force(&snap, &keys, &aud_key, &at_person).expect("aud from store");
        let aud_from_part = value_in_force_in_part(
            &part,
            read_default(&snap, keys.require(&aud_key).unwrap()),
            &keys,
            &aud_key,
            &at_person,
        )
        .expect("aud from part");
        assert_eq!(aud_from_part, aud_from_store);
        assert_eq!(aud_from_part.value, Value::Int(5));

        let unknown = Name::new("test.undeclared_key");
        assert_eq!(
            value_in_force_in_part(&part, DefaultRead::Lost, &keys, &unknown, &at_vault)
                .unwrap_err()
                .word,
            value_in_force(&snap, &keys, &unknown, &at_vault)
                .unwrap_err()
                .word
        );
    }
}
