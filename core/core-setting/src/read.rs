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
use crate::row::{DefaultRead, RowPlace, SettingPlace, SlotRead, read_default, read_slot};
use crate::slot::SlotStanding;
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
            Source::Row(SettingPlace::Circle(_)) => Source::HiddenCircle,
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

/// The value in force of `key` for a reader `at`, from one view (one moment, SG-3).
///
/// - A risky key (`mark_in_force == SetBy::Risky`) with an order: the strictest wins. The start is
///   the vault's row, else the accepted default; every row below the vault meets it, along every
///   parent line.
/// - An ordinary key (`mark_in_force == SetBy::Normal`), or a key with no order: the narrowest
///   rank that holds a row decides, else the vault's row, else the accepted default.
/// - A missing row below the vault is no bound of its own; at the vault it reads as the accepted
///   default; a lost or unreadable default reads as the strictest; a row that cannot be read
///   counts as the strictest value (SG-2), never as "no limit".
pub fn value_in_force(view: &dyn View, keys: &KeyTable, key: &Name, at: &ReadAt) -> Result<InForce, Refusal> {
    at.value_in_force(view, keys, key, &[], &[])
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
        let mark = read_mark(view, decl);
        let slot = |place: &SettingPlace| read_slot(view, decl, place);
        let scopes = [area_circles, general_circles];
        // A bare ReadAt supplies neither an audience nor a contributing row.
        if matches!(decl.subject, Some(SubjectRole::Audience | SubjectRole::Contributor)) {
            let at = ReadAt { person: None, ..self.clone() };
            return Ok(walk(decl, mark, &at, &[], slot, read_default(view, decl)));
        }
        Ok(walk(decl, mark, self, &scopes, slot, read_default(view, decl)))
    }
}

type Candidate = (Rank, SettingPlace, SlotRead, SlotStanding);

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
        let mark = read_mark(view, decl);
        let mut places = places_along(decl, &at);
        if decl.admits(PlaceKind::Circle) {
            places.extend(self.circles(&at));
        }
        let mut rows: Vec<Candidate> = places
            .into_iter()
            .filter_map(|(rank, place)| {
                let (read, standing) = read_slot(view, decl, &place);
                (read != SlotRead::NoRow).then_some((rank, place, read, standing))
            })
            .collect();
        let vault = if decl.admits(PlaceKind::Vault) {
            read_slot(view, decl, &SettingPlace::Vault)
        } else {
            (SlotRead::NoRow, SlotStanding::Empty)
        };
        let bounded = decl.values_meet()
            && (mark == SetBy::Risky
                || decl.admits(PlaceKind::Circle)
                || decl.combination.is_some());
        if !bounded && let Some((first, ..)) = rows.first().cloned() {
            // SG-2: wider unreadable bounds still decide an ordered preference.
            rows.retain(|r| r.0 == first || decl.values_meet() && r.2 == SlotRead::Unreadable);
        }
        let mut sources: Vec<_> = rows
            .iter()
            .map(|(_, place, read, _)| {
                self.redact(if *read == SlotRead::Unreadable {
                    Source::Unreadable(Some(*place))
                } else {
                    Source::Row(*place)
                })
            })
            .collect();
        let default = read_default(view, decl);
        let use_start = rows.is_empty()
            || bounded && (vault.0 != SlotRead::NoRow || mark == SetBy::Risky)
            || decl.values_meet() && vault.0 == SlotRead::Unreadable;
        if use_start {
            sources.push(resolve(decl, mark, &[], vault.clone(), default.clone()).source);
        }
        let alternative = active_combiner(view, keys, decl);
        let mut effective = if bounded {
            resolve_bounds(
                decl,
                &mut rows,
                vault,
                default,
                use_start,
                alternative.is_some(),
            )
        } else {
            resolve(decl, mark, &rows, vault, default)
        };
        effective.source = if effective.standing == SlotStanding::Conflict {
            Source::Conflict
        } else {
            self.redact(effective.source)
        };
        let conflict = (effective.standing == SlotStanding::Conflict && !bounded).then(|| {
            let conflict_rank = rows.first().map(|r| r.0);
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
/// arbitrary winner among incomparable peers. Then the ordinary strict walk
/// imposes all ceilings, even on a normal key. An unreadable row never opts out.
fn resolve_bounds(
    decl: &KeyDecl,
    rows: &mut [Candidate],
    vault: (SlotRead, SlotStanding),
    default: DefaultRead,
    use_start: bool,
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
    if use_start {
        return resolve(decl, SetBy::Risky, rows, vault, default);
    }
    // A normal key's unanswered default is a fallback, not an ancestor row.
    let seed = rows
        .iter()
        .find_map(|r| r.2.as_value(decl))
        .expect("a deciding row");
    resolve(decl, SetBy::Risky, rows, vault, DefaultRead::Accepted(seed))
}

fn walk(
    decl: &KeyDecl,
    mark: SetBy,
    at: &ReadAt,
    circle_scopes: &[&[Id]],
    slot: impl Fn(&SettingPlace) -> (SlotRead, SlotStanding),
    default: DefaultRead,
) -> InForce {
    let mut below: Vec<(Rank, SettingPlace, SlotRead, SlotStanding)> = places_along(decl, at)
        .into_iter()
        .map(|(rank, place)| {
            let (read, standing) = slot(&place);
            (rank, place, read, standing)
        })
        .collect();
    // A nearer preference already decides. Risky bounds still meet along the entire walk.
    if circle_scopes.iter().any(|ids| !ids.is_empty())
        && decl.admits(PlaceKind::Circle)
        && ((mark == SetBy::Risky && decl.values_meet())
            || below.iter().all(|r| r.2 == SlotRead::NoRow))
    {
        let before = below.len();
        for scope in circle_scopes {
            // Stable evidence even when memberships arrive in another order or overlap.
            for id in scope.iter().copied().collect::<BTreeSet<_>>() {
                let place = SettingPlace::Circle(id);
                let (read, standing) = slot(&place);
                if read != SlotRead::NoRow {
                    below.push((Rank::MAX, place, read, standing));
                }
            }
            if below.len() != before {
                break;
            }
        }
    }
    let vault = if decl.admits(PlaceKind::Vault) {
        slot(&SettingPlace::Vault)
    } else {
        (SlotRead::NoRow, SlotStanding::Empty)
    };
    resolve(decl, mark, &below, vault, default)
}

/// The pure walk behind [`value_in_force`]: rows below the vault narrowest first, the vault's
/// row, the accepted default, and the key's mark in force.
pub(crate) fn resolve(
    decl: &KeyDecl,
    mark: SetBy,
    below: &[(Rank, SettingPlace, SlotRead, SlotStanding)],
    vault: (SlotRead, SlotStanding),
    default: DefaultRead,
) -> InForce {
    let strictest = || decl.strictest.clone();
    // A row that cannot be read counts as the strictest value (SG-2).
    let as_value = |read: &SlotRead| read.as_value(decl);
    let first_unreadable = below
        .iter()
        .map(|(_, place, read, _)| (Some(*place), read))
        .chain(std::iter::once((Some(SettingPlace::Vault), &vault.0)))
        .find(|(_, read)| **read == SlotRead::Unreadable)
        .map(|(place, _)| place);

    // The start: the vault's row, else the accepted default.
    let (start, start_source, start_standing) = match (&vault.0, &default) {
        (SlotRead::Value(v), _) => (v.clone(), Source::Row(SettingPlace::Vault), vault.1),
        (SlotRead::Unreadable, _) => {
            (strictest(), Source::Unreadable(Some(SettingPlace::Vault)), SlotStanding::Unreadable)
        }
        (SlotRead::NoRow, DefaultRead::Accepted(d)) => (d.clone(), Source::Default, SlotStanding::Settled),
        (SlotRead::NoRow, DefaultRead::Lost) => (strictest(), Source::DefaultLost, SlotStanding::Settled),
        (SlotRead::NoRow, DefaultRead::Unreadable) => (strictest(), Source::Unreadable(None), SlotStanding::Unreadable),
    };

    if mark == SetBy::Risky && decl.values_meet() {
        let rows_below = below.iter().filter_map(|(_, _, read, _)| as_value(read));
        let value = meet_many(decl, std::iter::once(start.clone()).chain(rows_below), &strictest())
            .unwrap_or_else(strictest);
        if let Some(place) = first_unreadable {
            return InForce { value, source: Source::Unreadable(place), standing: SlotStanding::Unreadable };
        }
        // Every row takes part in the meet: the read's standing is the worst of them.
        let standing = below.iter().filter(|r| r.2 != SlotRead::NoRow).fold(start_standing, |w, r| w.worse(r.3));
        // The narrowest row that gives the value decides; else the start.
        let decider = below.iter().find(|(_, _, read, _)| {
            as_value(read).is_some_and(|v| crate::compare::direction_under(decl, None, &v, &value) == crate::Direction::Same)
        });
        let source = decider.map_or(start_source, |(_, place, _, _)| Source::Row(*place));
        return InForce { value, source, standing };
    }

    // Nearest wins among readable preferences, not over an unreadable bound.
    // Without a meet, only an unreadable row of the deciding rank counts.
    if decl.values_meet() && let Some(place) = first_unreadable {
        return InForce { value: strictest(), source: Source::Unreadable(place), standing: SlotStanding::Unreadable };
    }

    // Ordinary key, or a key with no order: the narrowest rank that holds a row decides.
    let mut ranks: BTreeMap<Rank, Vec<(SettingPlace, &SlotRead, SlotStanding)>> = BTreeMap::new();
    for (rank, place, read, standing) in below {
        if *read != SlotRead::NoRow {
            ranks.entry(*rank).or_default().push((*place, read, *standing));
        }
    }
    let Some((_, rows)) = ranks.into_iter().next() else {
        return InForce { value: start, source: start_source, standing: start_standing };
    };
    let (place, read, _) = rows[0];
    if let Some((place, _, _)) = rows.iter().find(|(_, r, _)| **r == SlotRead::Unreadable) {
        return InForce { value: strictest(), source: Source::Unreadable(Some(*place)), standing: SlotStanding::Unreadable };
    }
    // The rows of the deciding rank take part: the read's standing is the worst of them.
    let standing = rows.iter().fold(SlotStanding::Empty, |w, r| w.worse(r.2));
    // Ordinary bounds meet only among the circles of the deciding scope, not with the
    // vault or default. A composite meet names the first contributor if none gives it alone.
    if matches!(place, SettingPlace::Circle(_)) && decl.values_meet() {
        let values = rows.iter().filter_map(|(_, read, _)| as_value(read));
        let value = meet_many(decl, values, &decl.strictest).unwrap_or_else(strictest);
        let decider = rows.iter().find(|(_, read, _)| {
            matches!(read, SlotRead::Value(v) if crate::direction_under(decl, None, v, &value)
                == crate::Direction::Same)
        });
        let source = Source::Row(decider.map_or(place, |row| row.0));
        return InForce { value, source, standing };
    }
    // Disagreeing parents, or circles with unordered preferences, stay a conflict.
    if rows.iter().any(|(_, other, _)| *other != read) {
        return InForce { value: strictest(), source: Source::Conflict, standing: SlotStanding::Conflict };
    }
    InForce { value: as_value(read).unwrap_or_else(strictest), source: Source::Row(place), standing }
}

/// The places whose own value gives `in_force`, the narrowest first and the vault last: where the strictest wins, every
/// place that gives it; else those of the rank that decided. Where no single place gives
/// it (two sets that meet in a third), every place with a value. Empty where no stored value decided.
pub(crate) fn places_that_decide(view: &dyn View, decl: &KeyDecl, at: &ReadAt, in_force: &InForce) -> Vec<SettingPlace> {
    let decided = match in_force.source {
        Source::Row(place) | Source::Unreadable(Some(place)) => place,
        _ => return Vec::new(),
    };
    let vault = decl.admits(PlaceKind::Vault).then_some((Rank::MAX, SettingPlace::Vault));
    let along: Vec<(Rank, SettingPlace, SlotRead)> =
        places_along(decl, at)
            .into_iter()
            .chain(vault)
            .map(|(rank, place)| (rank, place, read_slot(view, decl, &place).0))
            .filter(|(_, _, read)| *read != SlotRead::NoRow)
            .collect();
    let rank = along.iter().find(|(_, place, _)| *place == decided).map(|(rank, _, _)| *rank);
    let gives = |read: &SlotRead| {
        read.as_value(decl).is_some_and(|value| {
            crate::compare::direction_under(decl, None, &value, &in_force.value)
                == crate::Direction::Same
        })
    };
    let strictest_wins = read_mark(view, decl) == SetBy::Risky && decl.values_meet();
    let deciding = along.iter().filter(|(own, _, read)| {
        if strictest_wins {
            gives(read)
        } else {
            Some(*own) == rank
        }
    });
    let deciding: Vec<SettingPlace> = deciding.map(|(_, place, _)| *place).collect();
    if deciding.is_empty() { along.into_iter().map(|(_, place, _)| place).collect() } else { deciding }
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
